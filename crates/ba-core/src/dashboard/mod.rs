pub mod business;
pub mod data;
pub mod expansion;
pub mod history;
pub mod hourly;
pub mod market_finance;
pub mod premises_estate;
pub mod staffing;
pub mod supply;
pub mod util;

use std::collections::{HashMap, HashSet};
use std::fmt;

use serde_json::{Map, Value as JsonValue};

use crate::alerts;
use crate::msg::wire_msgs_json;
use crate::save::arena::{Save, TAG_I32, TAG_I64, TAG_OBJ};
use crate::save::names::Names;
use crate::street_food;

use data::{ModRules, StaticData};
use history::History;
use hourly::HireMap;
use staffing::{FactoryPosts, PlanWorld};
use util::{
    HOUSE_RULES, MATERIAL_FLOOR, MATERIAL_SHARE, MIN_BUILD, PAYLOAD_KEYS, VERIFIED_BUILD,
    address_of, all_station_skills_sorted, city_date, difficulty, game_names, jb, jf_raw, ji, js,
    money, money_json, net_worth, office_posts, py_round, recipes, service_stations, site_key,
};

pub const SECTION_ORDER: [&str; 13] = [
    "streetFood",
    "staffing",
    "officeStaffing",
    "factoryStaffing",
    "hiring",
    "premises",
    "products",
    "wholesale",
    "openStore",
    "openFactory",
    "realEstate",
    "goals",
    "rivalIntel",
];

pub fn section_keys(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "streetFood" => Some(&["streetFood"]),
        "staffing" => Some(&["staffing"]),
        "officeStaffing" => Some(&["officeStaffing"]),
        "factoryStaffing" => Some(&["factoryStaffing"]),
        "hiring" => Some(&["hiring", "candidates"]),
        "premises" => Some(&["premises"]),
        "products" => Some(&["products"]),
        "wholesale" => Some(&["wholesale"]),
        "openStore" => Some(&["openStore"]),
        "openFactory" => Some(&["openFactory"]),
        "realEstate" => Some(&["realEstate"]),
        "goals" => Some(&["goals"]),
        "rivalIntel" => Some(&["rivalIntel"]),
        _ => None,
    }
}

pub fn section_needs(name: &str) -> &'static [&'static str] {
    match name {
        "officeStaffing" => &["staffing"],
        "factoryStaffing" => &["officeStaffing"],
        "hiring" => &["factoryStaffing"],
        "openStore" => &["premises"],
        _ => &[],
    }
}

pub fn section_chain(name: &str) -> HashSet<&'static str> {
    let mut out = HashSet::new();
    fn visit(n: &str, out: &mut HashSet<&'static str>) {
        if let Some(&canonical) = SECTION_ORDER.iter().find(|&&s| s == n)
            && out.insert(canonical)
        {
            for &need in section_needs(canonical) {
                visit(need, out);
            }
        }
    }
    visit(name, &mut out);
    out
}

pub fn section_metadata() -> JsonValue {
    let mut out = Map::new();
    for &name in &SECTION_ORDER {
        let keys = section_keys(name).unwrap_or(&[]);
        let needs = section_needs(name);
        let mut entry = Map::new();
        entry.insert(
            "keys".to_string(),
            JsonValue::Array(keys.iter().map(|&k| js(k)).collect()),
        );
        entry.insert(
            "needs".to_string(),
            JsonValue::Array(needs.iter().map(|&n| js(n)).collect()),
        );
        out.insert(name.to_string(), JsonValue::Object(entry));
    }
    JsonValue::Object(out)
}

#[derive(Clone, Debug)]
pub struct SaveShapeError(pub String);

impl fmt::Display for SaveShapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SaveShapeError {}

#[derive(Clone, Debug)]
pub struct StaleBuild(pub String);

impl fmt::Display for StaleBuild {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StaleBuild {}

#[derive(Clone, Debug)]
pub struct BuildMeta {
    pub source: String,
    pub generated: String,
    pub saved: String,
}

impl Default for BuildMeta {
    fn default() -> Self {
        Self {
            source: "save.hsg".to_string(),
            generated: "01 Jan 1970, 00:00".to_string(),
            saved: "01 Jan 1970, 00:00".to_string(),
        }
    }
}

fn py_sum_f64<I: IntoIterator<Item = f64>>(iter: I) -> f64 {
    let mut sum = 0.0_f64;
    let mut comp = 0.0_f64;
    for x in iter {
        let t = sum + x;
        if sum.abs() >= x.abs() {
            comp += (sum - t) + x;
        } else {
            comp += (x - t) + sum;
        }
        sum = t;
    }
    sum + comp
}

fn check_build_version(save: &Save) -> Result<Option<i64>, SaveShapeError> {
    let build_num = save.root_i64("buildNumberAtLastSave");
    if let Some(b) = build_num
        && b < MIN_BUILD
    {
        return Err(SaveShapeError(format!(
            "this save is from game build {b}; the board understands saves from build {MIN_BUILD} onward. Load the game and save again to bring it up to date"
        )));
    }
    Ok(build_num)
}

fn shape_err(build_num: Option<i64>, kind: &str, detail: &str) -> SaveShapeError {
    let build_str = match build_num {
        Some(b) => b.to_string(),
        None => "None".to_string(),
    };
    let newer = build_num.is_some_and(|b| b > VERIFIED_BUILD);
    SaveShapeError(format!(
        "the save does not have the shape this board expects ({kind}: {detail}). Game build {build_str}, board checked on build {VERIFIED_BUILD}{}",
        if newer {
            ": the game has probably changed its save format"
        } else {
            ""
        }
    ))
}

pub type StmtDayMap = HashMap<(String, i64), u32>;
pub type StmtHistory = Vec<(i64, StmtDayMap)>;
pub type ProgressCb<'a> = Option<&'a mut dyn FnMut(&str, &str)>;

pub struct Build {
    pub save: Save,
    pub names: Names,
    pub static_data: StaticData,
    pub generation: Option<i64>,
    pub core: Map<String, JsonValue>,
    pub sections: HashMap<String, Map<String, JsonValue>>,
    pub mod_rules: ModRules,
    pub businesses: Vec<JsonValue>,
    pub factories: JsonValue,
    pub staff: Vec<JsonValue>,
    pub buildings: Vec<u32>,
    pub all_grids: Vec<JsonValue>,
    pub stmt_history: StmtHistory,
    pub daily: Vec<JsonValue>,
    pub market: JsonValue,
    pub recipes: Map<String, JsonValue>,
    pub estate: Option<JsonValue>,
    pub base_promotion: f64,
    pub product_businesses: Vec<JsonValue>,
    pub posts: FactoryPosts,
    pub hires: HireMap,
    pub base_world: Option<PlanWorld>,
    pub planning_worlds: HashMap<String, PlanWorld>,
}

impl Build {
    fn planning_world(&mut self, previous: Option<&str>) -> PlanWorld {
        match previous {
            None => {
                if self.base_world.is_none() {
                    self.base_world = Some(staffing::plan_world(&self.save, &self.staff));
                }
                self.base_world.as_ref().unwrap().clone_world()
            }
            Some(prev) => self
                .planning_worlds
                .get(prev)
                .expect("missing prerequisite planning world")
                .clone_world(),
        }
    }

    pub fn section(
        &mut self,
        name: &str,
        mut progress: ProgressCb<'_>,
    ) -> Result<&Map<String, JsonValue>, SaveShapeError> {
        check_build_version(&self.save)?;
        if section_keys(name).is_none() {
            return Err(SaveShapeError(format!("no section '{name}'")));
        }
        self.ensure_section(name, &mut progress)?;
        Ok(self.sections.get(name).unwrap())
    }

    fn ensure_section(
        &mut self,
        name: &str,
        progress: &mut ProgressCb<'_>,
    ) -> Result<(), SaveShapeError> {
        if self.sections.contains_key(name) {
            return Ok(());
        }
        for &need in section_needs(name) {
            self.ensure_section(need, progress)?;
        }
        if let Some(cb) = progress.as_deref_mut() {
            cb("build", name);
        }
        let mut raw = Map::new();
        match name {
            "streetFood" => {
                let sf = street_food::planner(
                    &self.save,
                    &self.names,
                    &self.mod_rules.buildings,
                    &self.static_data.street_food_rules,
                    &self.static_data.street_food_stops,
                );
                raw.insert("streetFood".to_string(), sf);
            }
            "staffing" => {
                let mut world = self.planning_world(None);
                let mut rows = staffing::staffing(
                    &self.save,
                    &self.names,
                    &self.static_data,
                    &self.businesses,
                    &self.all_grids,
                    &self.staff,
                    self.base_promotion,
                    &mut world,
                    &self.mod_rules,
                );
                hourly::take_hires(&mut rows, "staffing", &mut self.hires);
                self.planning_worlds.insert("staffing".to_string(), world);
                raw.insert("staffing".to_string(), JsonValue::Array(rows));
            }
            "officeStaffing" => {
                let mut world = self.planning_world(Some("staffing"));
                let mut rows = staffing::office_staffing(
                    &self.save,
                    &self.names,
                    &self.static_data,
                    &self.businesses,
                    &self.all_grids,
                    &self.staff,
                    &mut world,
                    &self.mod_rules,
                );
                hourly::take_hires(&mut rows, "office", &mut self.hires);
                self.planning_worlds
                    .insert("officeStaffing".to_string(), world);
                raw.insert("officeStaffing".to_string(), JsonValue::Array(rows));
            }
            "factoryStaffing" => {
                let mut world = self.planning_world(Some("officeStaffing"));
                let mut factory = staffing::factory_staffing(
                    &self.save,
                    &self.names,
                    &self.businesses,
                    &self.factories,
                    &self.staff,
                    &mut world,
                    &self.posts,
                    &self.mod_rules,
                );
                if let Some(obj) = factory.as_object_mut() {
                    for mode in ["cap", "dem"] {
                        if let Some(arr) = obj.get_mut(mode).and_then(|v| v.as_array_mut()) {
                            hourly::take_hires(arr, &format!("factory:{mode}"), &mut self.hires);
                        }
                    }
                }
                self.planning_worlds
                    .insert("factoryStaffing".to_string(), world);
                raw.insert("factoryStaffing".to_string(), factory);
            }
            "hiring" => {
                let staffing_rows = self
                    .sections
                    .get("staffing")
                    .and_then(|m| m.get("staffing"))
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let factory_val = self
                    .sections
                    .get("factoryStaffing")
                    .and_then(|m| m.get("factoryStaffing"))
                    .cloned()
                    .unwrap_or_else(|| JsonValue::Object(Map::new()));
                let office_rows = self
                    .sections
                    .get("officeStaffing")
                    .and_then(|m| m.get("officeStaffing"))
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let hiring = hourly::hiring(
                    &self.save,
                    &self.businesses,
                    &staffing_rows,
                    &factory_val,
                    &office_rows,
                    &self.hires,
                );
                let cands = business::candidates(&self.save, &self.mod_rules);
                raw.insert("hiring".to_string(), hiring);
                raw.insert("candidates".to_string(), JsonValue::Array(cands));
            }
            "premises" => {
                let val = premises_estate::premises(
                    &self.save,
                    &self.names,
                    &self.static_data,
                    &self.market,
                    self.estate.as_ref(),
                    &self.mod_rules,
                );
                raw.insert("premises".to_string(), val);
            }
            "products" => {
                for &b_obj in &self.buildings {
                    for o in self.save.prop_items(b_obj, "orderHistory") {
                        if o.tag == TAG_OBJ {
                            for isale in self.save.prop_items(o.payload, "itemSales") {
                                if isale.tag == TAG_OBJ
                                    && !self.save.prop_exists(isale.payload, "itemName")
                                {
                                    return Err(shape_err(
                                        self.save.root_i64("buildNumberAtLastSave"),
                                        "KeyError",
                                        "'itemName'",
                                    ));
                                }
                            }
                        }
                    }
                }
                let mut prods = business::products(&self.product_businesses);
                let rhythm = business::product_rhythm(&self.save, &self.buildings);
                for entry in &mut prods {
                    if let Some(obj) = entry.as_object_mut() {
                        let slug = obj
                            .get("slug")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        if let Some(beat) = rhythm.get(&slug) {
                            obj.insert(
                                "peak".to_string(),
                                beat.get("peak").cloned().unwrap_or(JsonValue::Null),
                            );
                            obj.insert(
                                "swing".to_string(),
                                beat.get("swing").cloned().unwrap_or_else(|| ji(0)),
                            );
                            obj.insert(
                                "weeks".to_string(),
                                beat.get("weeks").cloned().unwrap_or_else(|| ji(0)),
                            );
                        } else {
                            obj.insert("peak".to_string(), JsonValue::Null);
                            obj.insert("swing".to_string(), ji(0));
                            obj.insert("weeks".to_string(), ji(0));
                        }
                    }
                }
                raw.insert("products".to_string(), JsonValue::Array(prods));
            }
            "wholesale" => {
                let val = supply::wholesale_shopping_with_rules(
                    &self.save,
                    &self.names,
                    &self.businesses,
                    &self.static_data.store_rules,
                );
                raw.insert("wholesale".to_string(), val);
            }
            "openStore" => {
                let premises_val = self
                    .sections
                    .get("premises")
                    .and_then(|m| m.get("premises"))
                    .cloned()
                    .unwrap_or_else(|| JsonValue::Object(Map::new()));
                let val = expansion::open_store(
                    &self.save,
                    &self.names,
                    &self.static_data,
                    &self.buildings,
                    &self.businesses,
                    &premises_val,
                    &self.all_grids,
                    &self.stmt_history,
                    &self.daily,
                    &self.staff,
                    &self.mod_rules,
                );
                raw.insert("openStore".to_string(), val);
            }
            "openFactory" => {
                let val = expansion::open_factory(
                    &self.save,
                    &self.names,
                    &self.static_data,
                    &self.buildings,
                    &self.businesses,
                    &self.recipes,
                    &self.staff,
                    &self.mod_rules,
                );
                raw.insert("openFactory".to_string(), val);
            }
            "realEstate" => {
                if self.estate.is_none() {
                    self.estate =
                        premises_estate::estate_owned(&self.save, &self.names, &self.mod_rules);
                }
                let val = if let Some(ref mut est) = self.estate {
                    premises_estate::real_estate(&self.save, &self.names, est, &self.mod_rules)
                } else {
                    JsonValue::Object(Map::new())
                };
                raw.insert("realEstate".to_string(), val);
            }
            "goals" => {
                let build_num = self.save.root_i64("buildNumberAtLastSave");
                if self.save.root_prop("PlayerDiplomas").is_none() {
                    return Err(shape_err(build_num, "KeyError", "'PlayerDiplomas'"));
                }
                if self.save.root_prop("completedPersonalGoals").is_none() {
                    return Err(shape_err(build_num, "KeyError", "'completedPersonalGoals'"));
                }
                let val =
                    business::goals(&self.save, &self.names, &self.businesses, &self.mod_rules);
                raw.insert("goals".to_string(), val);
            }
            "rivalIntel" => {
                let val =
                    premises_estate::rival_intel(&self.save, &self.static_data, &self.mod_rules);
                raw.insert("rivalIntel".to_string(), val);
            }
            _ => return Err(SaveShapeError(format!("no section '{name}'"))),
        }

        let wired = wire_msgs_json(JsonValue::Object(raw));
        let wired_map = match wired {
            JsonValue::Object(m) => m,
            _ => Map::new(),
        };
        self.sections.insert(name.to_string(), wired_map);
        Ok(())
    }

    pub fn materialize_all(
        &mut self,
        mut progress: ProgressCb<'_>,
    ) -> Result<JsonValue, SaveShapeError> {
        for &name in &SECTION_ORDER {
            self.ensure_section(name, &mut progress)?;
        }
        let mut values = self.core.clone();
        for &name in &SECTION_ORDER {
            if let Some(sec) = self.sections.get(name) {
                for (k, v) in sec {
                    values.insert(k.clone(), v.clone());
                }
            }
        }
        let mut out = Map::new();
        for &key in &PAYLOAD_KEYS {
            if let Some(val) = values.shift_remove(key) {
                out.insert(key.to_string(), val);
            }
        }
        Ok(JsonValue::Object(out))
    }

    pub fn browser_section_json(
        &mut self,
        name: &str,
        generation: Option<i64>,
        have: Option<&[String]>,
        progress: ProgressCb<'_>,
    ) -> Result<String, Result<StaleBuild, SaveShapeError>> {
        if self.generation != generation {
            let g = generation
                .map(|n| n.to_string())
                .unwrap_or_else(|| "None".to_string());
            return Err(Ok(StaleBuild(format!("build {g} is no longer held"))));
        }
        if section_keys(name).is_none() {
            return Err(Err(SaveShapeError(format!("no section '{name}'"))));
        }
        self.section(name, progress).map_err(Err)?;
        let have_set: HashSet<&str> = have
            .map(|h| h.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default();
        let mut chain = section_chain(name);
        chain.retain(|&n| !have_set.contains(n));
        if let Some(&canonical) = SECTION_ORDER.iter().find(|&&s| s == name) {
            chain.insert(canonical);
        }
        let mut sent = Map::new();
        for &done in &SECTION_ORDER {
            if chain.contains(done)
                && let Some(sec) = self.sections.get(done)
            {
                sent.insert(done.to_string(), JsonValue::Object(sec.clone()));
            }
        }
        let mut envelope = Map::new();
        envelope.insert(
            "generation".to_string(),
            generation.map(ji).unwrap_or(JsonValue::Null),
        );
        envelope.insert("sections".to_string(), JsonValue::Object(sent));
        serde_json::to_string(&JsonValue::Object(envelope))
            .map_err(|e| Err(SaveShapeError(e.to_string())))
    }
}

fn require_key(
    save: &Save,
    obj_id: u32,
    key: &str,
    build_num: Option<i64>,
) -> Result<(), SaveShapeError> {
    if save.prop_exists(obj_id, key) {
        Ok(())
    } else {
        Err(shape_err(build_num, "KeyError", &format!("'{key}'")))
    }
}

fn validate_core_shape(
    save: &Save,
    build_num: Option<i64>,
    day: i64,
    buildings: &[u32],
    residential: &HashSet<(String, i64)>,
    stmt_history: &[(i64, StmtDayMap)],
) -> Result<(), SaveShapeError> {
    for key in [
        "Loans",
        "logisticsManagerPlans",
        "importPartnerships",
        "marketEvents",
        "productMarketEntries",
    ] {
        if save.root_prop(key).is_none() {
            return Err(shape_err(build_num, "KeyError", &format!("'{key}'")));
        }
    }

    for &b_obj in buildings {
        let Some(addr) = address_of(save, b_obj) else {
            continue;
        };
        if residential.contains(&addr) {
            continue;
        }
        require_key(save, b_obj, "itemInstances", build_num)?;
        for entry in save.prop_items(b_obj, "itemInstances") {
            let inst = if entry.tag == TAG_OBJ {
                save.prop_obj(entry.payload, "$v").unwrap_or(entry.payload)
            } else {
                continue;
            };
            for ci in save.prop_items(inst, "cargoInstances") {
                if ci.tag == TAG_OBJ {
                    require_key(save, ci.payload, "itemName", build_num)?;
                }
            }
        }
        require_key(save, b_obj, "orderHistory", build_num)?;
        for o in save.prop_items(b_obj, "orderHistory") {
            if o.tag == TAG_OBJ {
                require_key(save, o.payload, "dayNumber", build_num)?;
            }
        }
        require_key(save, b_obj, "retailPrices", build_num)?;
        for rp in save.prop_items(b_obj, "retailPrices") {
            if rp.tag == TAG_OBJ {
                require_key(save, rp.payload, "itemName", build_num)?;
                require_key(save, rp.payload, "price", build_num)?;
            }
        }
        for sd in save.prop_items(b_obj, "scheduleDays") {
            if sd.tag == TAG_OBJ {
                require_key(save, sd.payload, "day", build_num)?;
                for ws in save.prop_items(sd.payload, "workShifts") {
                    if ws.tag == TAG_OBJ {
                        require_key(save, ws.payload, "startingHour", build_num)?;
                        require_key(save, ws.payload, "endingHour", build_num)?;
                    }
                }
            }
        }
        for (_, day_map) in stmt_history {
            if let Some(&stmt) = day_map.get(&addr) {
                require_key(save, stmt, "TotalSales", build_num)?;
            }
        }
    }

    for plan in save.root_items("logisticsManagerPlans") {
        if plan.tag != TAG_OBJ {
            continue;
        }
        require_key(save, plan.payload, "targetAddress", build_num)?;
        require_key(save, plan.payload, "destinations", build_num)?;
        for dest in save.prop_items(plan.payload, "destinations") {
            if dest.tag != TAG_OBJ {
                continue;
            }
            require_key(save, dest.payload, "deliveryTargetAddress", build_num)?;
            require_key(save, dest.payload, "stockTargets", build_num)?;
            for st in save.prop_items(dest.payload, "stockTargets") {
                if st.tag != TAG_OBJ {
                    continue;
                }
                require_key(save, st.payload, "itemName", build_num)?;
                require_key(save, st.payload, "targetAmount", build_num)?;
            }
        }
    }

    for partner in save.root_items("importPartnerships") {
        if partner.tag != TAG_OBJ {
            continue;
        }
        require_key(save, partner.payload, "products", build_num)?;
        for prod in save.prop_items(partner.payload, "products") {
            if prod.tag != TAG_OBJ {
                continue;
            }
            require_key(save, prod.payload, "itemName", build_num)?;
            require_key(save, prod.payload, "assignedWarehouse", build_num)?;
        }
    }

    for loan in save.root_items("Loans") {
        if loan.tag != TAG_OBJ {
            return Err(shape_err(
                build_num,
                "AttributeError",
                "'Loans' element is not an object",
            ));
        }
    }

    for ev in save.root_items("marketEvents") {
        if ev.tag != TAG_OBJ {
            return Err(shape_err(
                build_num,
                "AttributeError",
                "'marketEvents' element is not an object",
            ));
        }
        let stopped = save.prop_bool(ev.payload, "stopped").unwrap_or(false);
        let start = save.prop_i64(ev.payload, "startDay").unwrap_or(0);
        let span = save.prop_i64(ev.payload, "durationInDays").unwrap_or(0);
        if !stopped && day >= start && day < start.saturating_add(span) {
            require_key(save, ev.payload, "type", build_num)?;
        }
    }

    for pe in save.root_items("productMarketEntries") {
        if pe.tag != TAG_OBJ {
            continue;
        }
        require_key(save, pe.payload, "itemName", build_num)?;
        require_key(save, pe.payload, "demandValues", build_num)?;
        for dv in save.prop_items(pe.payload, "demandValues") {
            if dv.tag != TAG_OBJ {
                continue;
            }
            require_key(save, dv.payload, "neighborhood", build_num)?;
            require_key(save, dv.payload, "demand", build_num)?;
            require_key(save, dv.payload, "providers", build_num)?;
            require_key(save, dv.payload, "hasPlayerMonopoly", build_num)?;
        }
    }

    Ok(())
}

pub fn build_core(
    save: Save,
    names: Names,
    static_data: StaticData,
    history: &mut History,
    meta: BuildMeta,
    generation: Option<i64>,
) -> Result<Build, SaveShapeError> {
    let build_num = check_build_version(&save)?;

    let day = save
        .root_i64("Day")
        .ok_or_else(|| shape_err(build_num, "KeyError", "'Day'"))?;
    let hour_val = save
        .root_prop("Hour")
        .map(|v| save.deref(v))
        .ok_or_else(|| shape_err(build_num, "KeyError", "'Hour'"))?;
    let hour_num = save
        .value_as_f64(hour_val)
        .filter(|v| v.is_finite())
        .ok_or_else(|| shape_err(build_num, "TypeError", "'Hour' must be a finite number"))?;
    let _ = hour_num;
    let minute_f = save
        .root_f64("Minute")
        .filter(|v| v.is_finite())
        .ok_or_else(|| shape_err(build_num, "ValueError", "'Minute' must be a finite number"))?;
    let money_val = save
        .root_f64("Money")
        .filter(|v| v.is_finite())
        .ok_or_else(|| shape_err(build_num, "ValueError", "'Money' must be a finite number"))?;
    if save.root_prop("BuildingRegistrations").is_none() {
        return Err(shape_err(build_num, "KeyError", "'BuildingRegistrations'"));
    }
    if save.root_prop("financialSummaries").is_none() {
        return Err(shape_err(build_num, "KeyError", "'financialSummaries'"));
    }
    if save.root_prop("EmployeeInstances").is_none() {
        return Err(shape_err(build_num, "KeyError", "'EmployeeInstances'"));
    }

    let mod_rules = ModRules::new(&save, &static_data);

    let mut buildings: Vec<u32> = Vec::new();
    for v in save.root_items("BuildingRegistrations") {
        if v.tag != TAG_OBJ {
            return Err(shape_err(
                build_num,
                "TypeError",
                "'BuildingRegistrations' element is not an object",
            ));
        }
        if save.prop_bool(v.payload, "RentedByPlayer") == Some(true) {
            buildings.push(v.payload);
        }
    }

    let mut summaries: Vec<u32> = Vec::new();
    for v in save.root_items("financialSummaries") {
        if v.tag != TAG_OBJ {
            return Err(shape_err(
                build_num,
                "TypeError",
                "'financialSummaries' element is not an object",
            ));
        }
        if save.prop_i64(v.payload, "dayNumber").is_none() {
            return Err(shape_err(build_num, "KeyError", "'dayNumber'"));
        }
        require_key(&save, v.payload, "businessIncomeStatements", build_num)?;
        summaries.push(v.payload);
    }
    summaries.sort_by_key(|&id| save.prop_i64(id, "dayNumber").unwrap_or(0));

    let stations = service_stations(&names);
    let rec_map = recipes(&names);
    let (staff_by_addr, staff) = business::staff(&save, &names, &mod_rules);

    let mut crew_skill: HashMap<String, Vec<String>> = HashMap::new();
    for p in &staff {
        let Some(pid) = p.get("id").and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        }) else {
            continue;
        };
        let mut skills = Vec::new();
        let top = p.get("skill").and_then(|v| v.as_str()).map(str::to_string);
        if let Some(ref t) = top {
            skills.push(t.clone());
        }
        if let Some(arr) = p.get("skills").and_then(|v| v.as_array()) {
            for sv in arr {
                if let Some(s) = sv.as_str()
                    && top.as_deref() != Some(s)
                {
                    skills.push(s.to_string());
                }
            }
        }
        crew_skill.insert(pid, skills);
    }

    let residential = business::residential_addresses(&save, &summaries, &buildings, &mod_rules);
    let stmt_history = business::statement_history(&save, &summaries);
    let empty_latest: HashMap<(String, i64), u32> = HashMap::new();
    let latest = stmt_history.last().map(|(_, m)| m).unwrap_or(&empty_latest);
    validate_core_shape(
        &save,
        build_num,
        day,
        &buildings,
        &residential,
        &stmt_history,
    )?;

    let agencies = business::marketing_agencies(&save, &names);
    let has_rlo = mod_rules.report("rlo").is_some();

    let mut businesses: Vec<JsonValue> = Vec::new();
    let mut building_addrs: HashSet<(String, i64)> = HashSet::new();
    for &b_obj in &buildings {
        let Some(addr) = address_of(&save, b_obj) else {
            return Err(shape_err(
                build_num,
                "KeyError",
                "'StreetName'/'StreetNumber'",
            ));
        };
        building_addrs.insert(addr.clone());
        if residential.contains(&addr) {
            continue;
        }
        let mut row = business::business(
            &save,
            &names,
            b_obj,
            &addr,
            latest,
            &stmt_history,
            &staff_by_addr,
            day,
            &agencies,
            &mod_rules,
        );
        if let Some(obj) = row.as_object_mut() {
            let closed = save.prop_bool(b_obj, "temporarilyClosed").unwrap_or(false);
            obj.insert("closed".to_string(), jb(closed));
            if has_rlo {
                let accounting = mod_rules
                    .outside(Some((&addr.0, addr.1)))
                    .unwrap_or_else(|| {
                        let mut m = Map::new();
                        m.insert("coverage".to_string(), js("unavailable"));
                        m.insert(
                            "knownOmittedCategories".to_string(),
                            JsonValue::Array(Vec::new()),
                        );
                        m.insert("rows".to_string(), JsonValue::Array(Vec::new()));
                        m.insert("statementAdjustment".to_string(), js("none"));
                        m.insert("balancesAreSeparate".to_string(), jb(true));
                        JsonValue::Object(m)
                    });
                obj.insert("modAccounting".to_string(), accounting);
                if let Some(closures) = mod_rules.closures((&addr.0, addr.1))
                    && !closures.is_empty()
                {
                    obj.insert("modClosures".to_string(), JsonValue::Array(closures));
                }
            }
        }
        businesses.push(row);
    }
    businesses.sort_by(|a, b| {
        let pa = a.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let pb = b.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0);
        pb.total_cmp(&pa)
    });

    let sites_gone = business::sites_gone(&save, &names, latest, &building_addrs, &residential);
    let unmet_by_id = business::job_demands(&save, &names, &mut businesses, &mod_rules);
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for (idx, b) in businesses.iter().enumerate() {
        if let Some(k) = b.get("key").and_then(|v| v.as_str()) {
            by_key.insert(k.to_string(), idx);
        }
    }
    for (addr_opt, crew) in &staff_by_addr {
        let key = site_key(addr_opt.as_ref());
        if let Some(&idx) = by_key.get(&key)
            && let Some(obj) = businesses[idx].as_object_mut()
        {
            obj.insert(
                "people".to_string(),
                JsonValue::Array(business::people(crew, &unmet_by_id)),
            );
        }
    }

    let mut daily = business::daily_series_with_rules(&save, &summaries, &mod_rules);
    let loans = business::loans(&save, &names);

    let product_businesses: Vec<JsonValue> = businesses
        .iter()
        .map(|b| {
            let lines = b
                .get("lines")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut m = Map::new();
            m.insert("lines".to_string(), JsonValue::Array(lines));
            JsonValue::Object(m)
        })
        .collect();

    for b in &mut businesses {
        if let Some(lines) = b.get_mut("lines").and_then(|v| v.as_array_mut()) {
            for line in lines {
                if let Some(lobj) = line.as_object_mut() {
                    lobj.shift_remove("_sold");
                    lobj.shift_remove("_takings");
                }
            }
        }
    }

    let character = save
        .root_str("characterId")
        .filter(|s| !s.is_empty())
        .unwrap_or("default")
        .to_string();

    let rhythm = business::chain_rhythm(&save, &buildings, &daily, day);
    let mut supply_val = supply::supply(
        &save,
        &names,
        &businesses,
        day,
        &rhythm,
        &rec_map,
        history,
        &character,
    );
    let roles = supply::supply_roles(&save, &names, &businesses, supply_val.get("factories"));
    if let Some(sobj) = supply_val.as_object_mut() {
        sobj.insert("roles".to_string(), roles);
    }
    alerts::order_says(&businesses, &mut supply_val);

    let mut market_val = market_finance::market(
        &save,
        &names,
        &static_data,
        &businesses,
        day,
        history,
        &character,
    );

    let profits: Vec<f64> = daily
        .iter()
        .map(|d| d.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0))
        .collect();
    let profits_empty = profits.is_empty();
    let last7: &[f64] = if profits_empty {
        &[0.0]
    } else {
        &profits[profits.len().saturating_sub(7)..]
    };
    let prev7: &[f64] = if profits.len() > 7 {
        &profits[profits.len().saturating_sub(14)..profits.len() - 7]
    } else {
        last7
    };
    let profit_sum7 = py_sum_f64(last7.iter().copied());
    let profit_avg7 = profit_sum7 / (last7.len() as f64);
    let profit_prev7 = py_sum_f64(prev7.iter().copied()) / (prev7.len() as f64);

    let active_count = businesses
        .iter()
        .filter(|b| b.get("status").and_then(|v| v.as_str()) != Some("vacant"))
        .count();
    let rent_total = py_sum_f64(
        businesses
            .iter()
            .map(|b| b.get("rent").and_then(|v| v.as_f64()).unwrap_or(0.0)),
    );
    let wage_total = py_sum_f64(
        businesses
            .iter()
            .map(|b| b.get("wages").and_then(|v| v.as_f64()).unwrap_or(0.0)),
    );

    for (i, day_row) in daily.iter_mut().enumerate() {
        let start = i.saturating_sub(6);
        let window_sum = py_sum_f64((start..=i).map(|j| profits[j]));
        let avg = window_sum / ((i - start + 1) as f64);
        if let Some(dobj) = day_row.as_object_mut() {
            dobj.insert("profit7".to_string(), money_json(avg));
        }
    }

    let trends = market_finance::site_trends(&businesses, day);
    let chains = market_finance::chains(&save, &businesses, &trends);
    let payback = market_finance::payback(
        &save,
        &names,
        &static_data,
        &buildings,
        &businesses,
        &chains,
        &stmt_history,
        history,
        &character,
        &mod_rules,
    );
    let hype = market_finance::hype_exposure(&businesses, &market_val);

    let mut all_grids = hourly::hourly(
        &save,
        &static_data,
        &buildings,
        &businesses,
        &stations,
        &office_posts(&names),
        &crew_skill,
        &names,
        &mod_rules,
    );
    hourly::counts_only(&mut all_grids);

    let grids: Vec<JsonValue> = all_grids
        .iter()
        .filter(|g| g.get("reported").and_then(|v| v.as_bool()) == Some(true))
        .map(|g| {
            let mut m = g.as_object().cloned().unwrap_or_default();
            m.shift_remove("countsOnly");
            JsonValue::Object(m)
        })
        .collect();
    let statuses: HashMap<String, String> = businesses
        .iter()
        .filter_map(|b| {
            let k = b.get("key")?.as_str()?.to_string();
            let s = b.get("status")?.as_str()?.to_string();
            Some((k, s))
        })
        .collect();
    let service_wage = hourly::service_wages(&staff, &statuses);
    let reported_with_counts: Vec<JsonValue> = all_grids
        .iter()
        .filter(|g| g.get("reported").and_then(|v| v.as_bool()) == Some(true))
        .cloned()
        .collect();
    let hour_findings = hourly::hour_findings(&reported_with_counts, &businesses, &service_wage);

    let catalogue = market_val
        .as_object_mut()
        .and_then(|m| m.shift_remove("catalogue"))
        .unwrap_or_else(|| JsonValue::Object(Map::new()));
    let ing_prices = market_finance::ingredient_prices(&save, &names, &supply_val, &businesses);
    let plan = market_finance::plan(
        &save,
        &names,
        &static_data,
        &businesses,
        &catalogue,
        &rec_map,
        &stations,
        &ing_prices,
        &rhythm,
    );

    let (nw_val, nw_as_of) = net_worth(&save, history, &character, day);
    let mut entry = Map::new();
    entry.insert("hour".to_string(), save.value_to_json(hour_val));
    entry.insert("cash".to_string(), money_json(money_val));
    entry.insert(
        "profit".to_string(),
        if profits_empty {
            ji(0)
        } else {
            daily
                .last()
                .and_then(|d| d.get("profit"))
                .cloned()
                .unwrap_or_else(|| ji(0))
        },
    );
    if let Some(live_nw) = save.root_f64("NetWorth") {
        entry.insert("netWorth".to_string(), money_json(live_nw));
    }
    let ledger = history.ledger(&character, day, entry);
    let rivalry = premises_estate::rivalry(&save, &summaries, history, &character, day, &mod_rules);
    history.write();

    let gate = (profit_avg7 * MATERIAL_SHARE).max(MATERIAL_FLOOR);
    let posts = supply_val
        .get_mut("factories")
        .map(supply::take_posts)
        .unwrap_or_default();
    let factories_snapshot = supply_val
        .get("factories")
        .cloned()
        .unwrap_or_else(|| JsonValue::Object(Map::new()));

    let mut estate = premises_estate::estate_owned(&save, &names, &mod_rules);
    if let Some(ref mut est) = estate
        && premises_estate::tax_period(&save, &mod_rules)
            .get("left")
            .and_then(|v| v.as_i64())
            == Some(1)
    {
        premises_estate::real_estate(&save, &names, est, &mod_rules);
    }
    let estate_counts = estate
        .as_ref()
        .map(premises_estate::estate_counts)
        .unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert("owned".to_string(), ji(0));
            m.insert("flagged".to_string(), ji(0));
            m.insert("gain".to_string(), jf_raw(0.0));
            m.insert("taxEve".to_string(), jb(false));
            JsonValue::Object(m)
        });

    let (alerts_cap, alerts_dem) = alerts::alerts(
        &mut businesses,
        &supply_val,
        &chains,
        &trends,
        &hype,
        &hour_findings,
        &grids,
        day,
        gate,
        &["cap", "dem"],
        &agencies,
        estate.as_ref(),
    );

    let diff_obj = difficulty(&save);
    let diff_label = diff_obj
        .get("label")
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown")
        .to_string();

    let mut meta_map = Map::new();
    meta_map.insert("character".to_string(), js(character.clone()));
    meta_map.insert(
        "save".to_string(),
        js(save
            .root_str("SaveGameName")
            .filter(|s| !s.is_empty())
            .unwrap_or("Save")),
    );
    meta_map.insert("day".to_string(), ji(day));
    meta_map.insert("hour".to_string(), save.value_to_json(hour_val));
    meta_map.insert("minute".to_string(), ji(minute_f as i64));
    meta_map.insert("cityDate".to_string(), js(city_date(&save, day)));
    meta_map.insert(
        "build".to_string(),
        build_num.map(ji).unwrap_or(JsonValue::Null),
    );
    meta_map.insert("verifiedBuild".to_string(), ji(VERIFIED_BUILD));
    meta_map.insert(
        "locale".to_string(),
        jb(names.locale.keys().any(|k| k.starts_with("help_"))),
    );
    meta_map.insert("difficulty".to_string(), js(diff_label));
    meta_map.insert("houseRules".to_string(), diff_obj);
    meta_map.insert("generated".to_string(), js(meta.generated));
    meta_map.insert("source".to_string(), js(meta.source));
    meta_map.insert("saved".to_string(), js(meta.saved));

    let debt_val = if loans.is_empty() {
        ji(0)
    } else {
        let any_float = loans
            .iter()
            .any(|l| l.get("remaining").is_some_and(|v| v.is_f64()));
        let total = py_sum_f64(
            loans
                .iter()
                .map(|l| l.get("remaining").and_then(|v| v.as_f64()).unwrap_or(0.0)),
        );
        if any_float {
            jf_raw(total)
        } else {
            ji(total as i64)
        }
    };
    let wage_bill_val = if businesses.is_empty() {
        ji(0)
    } else {
        let any_float = businesses
            .iter()
            .any(|b| b.get("wages").is_some_and(|v| v.is_f64()));
        if any_float {
            jf_raw(wage_total)
        } else {
            ji(wage_total as i64)
        }
    };
    let rent_bill_val = if businesses.is_empty() {
        ji(0)
    } else {
        let any_float = businesses
            .iter()
            .any(|b| b.get("rent").is_some_and(|v| v.is_f64()));
        if any_float {
            jf_raw(rent_total)
        } else {
            ji(rent_total as i64)
        }
    };
    let customers_total: i64 = businesses
        .iter()
        .map(|b| b.get("customers").and_then(|v| v.as_i64()).unwrap_or(0))
        .sum();

    let mut kpi_map = Map::new();
    kpi_map.insert("cash".to_string(), money_json(money_val));
    kpi_map.insert(
        "netWorth".to_string(),
        nw_val.map(jf_raw).unwrap_or(JsonValue::Null),
    );
    kpi_map.insert(
        "netWorthAsOf".to_string(),
        nw_as_of.map(ji).unwrap_or(JsonValue::Null),
    );
    kpi_map.insert("debt".to_string(), debt_val);
    kpi_map.insert(
        "profitYesterday".to_string(),
        if profits_empty {
            ji(0)
        } else {
            daily
                .last()
                .and_then(|d| d.get("profit"))
                .cloned()
                .unwrap_or_else(|| ji(0))
        },
    );
    kpi_map.insert("profitAvg7".to_string(), jf_raw(profit_avg7));
    kpi_map.insert("profitPrev7".to_string(), jf_raw(profit_prev7));
    kpi_map.insert(
        "profitSum7".to_string(),
        if profits_empty {
            ji(0)
        } else {
            jf_raw(profit_sum7)
        },
    );
    kpi_map.insert("materiality".to_string(), jf_raw(py_round(gate, 2)));
    kpi_map.insert(
        "revenue".to_string(),
        if daily.is_empty() {
            ji(0)
        } else {
            daily
                .last()
                .and_then(|d| d.get("revenue"))
                .cloned()
                .unwrap_or_else(|| ji(0))
        },
    );
    kpi_map.insert("businesses".to_string(), ji(active_count as i64));
    kpi_map.insert(
        "vacant".to_string(),
        ji((businesses.len() - active_count) as i64),
    );
    kpi_map.insert("employees".to_string(), ji(staff.len() as i64));
    kpi_map.insert("wageBill".to_string(), wage_bill_val);
    kpi_map.insert("rentBill".to_string(), rent_bill_val);
    if mod_rules.occupancy_records.is_some() {
        let ee_total = py_sum_f64(businesses.iter().map(|b| {
            b.get("economyExpansion")
                .and_then(|e| e.get("cost"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
        }));
        kpi_map.insert("economyExpansionBill".to_string(), jf_raw(money(ee_total)));
    }
    kpi_map.insert("customers".to_string(), ji(customers_total));

    let mut skill_names = Map::new();
    for skill in all_station_skills_sorted() {
        skill_names.insert(skill.to_string(), js(names.label(Some(skill), "-")));
    }

    let mut alerts_dem_out = Map::new();
    alerts_dem_out.insert(
        "lines".to_string(),
        alerts_dem
            .get("lines")
            .cloned()
            .unwrap_or_else(|| JsonValue::Array(Vec::new())),
    );
    alerts_dem_out.insert(
        "minor".to_string(),
        alerts_dem
            .get("minor")
            .cloned()
            .unwrap_or_else(|| JsonValue::Array(Vec::new())),
    );

    let mut raw_core = Map::new();
    raw_core.insert("meta".to_string(), JsonValue::Object(meta_map));
    raw_core.insert("kpi".to_string(), JsonValue::Object(kpi_map));
    raw_core.insert("daily".to_string(), JsonValue::Array(daily.clone()));
    raw_core.insert(
        "businesses".to_string(),
        JsonValue::Array(businesses.clone()),
    );
    raw_core.insert("sitesGone".to_string(), JsonValue::Array(sites_gone));
    raw_core.insert(
        "ownedBuildings".to_string(),
        JsonValue::Array(business::owned_buildings(&save, &names)),
    );
    raw_core.insert(
        "homes".to_string(),
        JsonValue::Array(business::homes(
            &buildings,
            &residential,
            &names,
            &save,
            &mod_rules,
        )),
    );
    raw_core.insert(
        "staff".to_string(),
        business::staff_summary(&staff, &businesses),
    );
    raw_core.insert("loans".to_string(), JsonValue::Array(loans));
    raw_core.insert("supply".to_string(), supply_val);
    raw_core.insert("rhythm".to_string(), rhythm);
    raw_core.insert("market".to_string(), market_val.clone());
    raw_core.insert("chains".to_string(), JsonValue::Array(chains));
    raw_core.insert("payback".to_string(), payback);
    raw_core.insert("trends".to_string(), JsonValue::Array(trends));
    raw_core.insert("hypeExposure".to_string(), JsonValue::Array(hype));
    raw_core.insert("hours".to_string(), JsonValue::Array(grids));
    raw_core.insert("hourFindings".to_string(), JsonValue::Array(hour_findings));
    raw_core.insert("plan".to_string(), plan);
    raw_core.insert("names".to_string(), JsonValue::Object(game_names(&names)));
    raw_core.insert("skillNames".to_string(), JsonValue::Object(skill_names));
    raw_core.insert("marketingAgencies".to_string(), JsonValue::Array(agencies));
    raw_core.insert(
        "cashFlow".to_string(),
        market_finance::cash_flow(&ledger, &daily, day).unwrap_or(JsonValue::Null),
    );
    raw_core.insert("ledgerDays".to_string(), ji(ledger.len() as i64));
    raw_core.insert("rivalry".to_string(), rivalry);
    raw_core.insert(
        "alerts".to_string(),
        alerts_cap
            .get("lines")
            .cloned()
            .unwrap_or_else(|| JsonValue::Array(Vec::new())),
    );
    raw_core.insert(
        "minor".to_string(),
        alerts_cap
            .get("minor")
            .cloned()
            .unwrap_or_else(|| JsonValue::Array(Vec::new())),
    );
    raw_core.insert(
        "alertsDemand".to_string(),
        JsonValue::Object(alerts_dem_out),
    );
    raw_core.insert("realEstateCounts".to_string(), estate_counts);

    let wired_core = wire_msgs_json(JsonValue::Object(raw_core));
    let mut wired_map = match wired_core {
        JsonValue::Object(m) => m,
        _ => Map::new(),
    };
    let mods_val = mod_rules.detect();
    if mods_val.as_object().is_some_and(|m| !m.is_empty()) {
        wired_map.insert("mods".to_string(), mods_val.clone());
    }

    let mut ordered_core = Map::new();
    for &key in &PAYLOAD_KEYS {
        if let Some(val) = wired_map.shift_remove(key) {
            ordered_core.insert(key.to_string(), val);
        }
    }

    let default_base_promo = HOUSE_RULES
        .iter()
        .find(|r| r.0 == "baseCustomerPromotionMultiplier")
        .map(|r| r.3)
        .unwrap_or(0.55);
    let base_promotion = save
        .root_obj("gameVariables")
        .and_then(|gv| save.prop_deref(gv, "baseCustomerPromotionMultiplier"))
        .and_then(|v| {
            if matches!(v.tag, TAG_I32 | TAG_I64) {
                save.value_as_i64(v).map(|n| n as f64)
            } else {
                save.value_as_f64(v)
            }
        })
        .unwrap_or(default_base_promo);

    Ok(Build {
        save,
        names,
        static_data,
        generation,
        core: ordered_core,
        sections: HashMap::new(),
        mod_rules,
        businesses,
        factories: factories_snapshot,
        staff,
        buildings,
        all_grids,
        stmt_history,
        daily,
        market: market_val,
        recipes: rec_map,
        estate,
        base_promotion,
        product_businesses,
        posts,
        hires: HashMap::new(),
        base_world: None,
        planning_worlds: HashMap::new(),
    })
}

pub fn extract(
    save: Save,
    names: Names,
    static_data: StaticData,
    history: &mut History,
    meta: BuildMeta,
) -> Result<JsonValue, SaveShapeError> {
    let mut build = build_core(save, names, static_data, history, meta, None)?;
    build.materialize_all(None)
}
