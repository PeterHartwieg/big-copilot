use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Number, Value as JsonValue};

use crate::companion::json_strict_int;
use crate::economy::promotion_with_row;
use crate::mods::{self, EeRecords};
use crate::msg::{MsgVal, json_text, msg_s, py_float_str};
use crate::save::arena::{
    Save, TAG_BOOL, TAG_F32, TAG_F64, TAG_I32, TAG_I64, TAG_NULL, TAG_OBJ, TAG_STR, Value,
};
use crate::save::names::{Names, house_number_i64, plain_slug_text};
use crate::street_food;

use super::data::ModRules;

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
use super::util::{
    CLEANING_SHIFT, ISSUED_ITEMS, MARKETING_TYPES, NEW_SITE_DAYS, PAPER_BAG, RHYTHM_RECENT_DAYS,
    STATION_SHIFT, STOCK_COVER_DAYS, UNIFORM_DEMAND, address_of, cleanliness, hood_key,
    is_cost_centre_type, is_office_type, is_overhead_type, is_retail_type, item_instances,
    items_by_name, jb, jf, ji, js, marketing_plan, marketing_score, marketing_strength, money,
    next_open, open_at, open_hours, profile_peak_day, profile_swing, profile_weeks, py_round,
    py_round_int, site_key, station_skills, weekday, weekday_profile,
};

pub const AMENITY_DEMANDS: [(&str, &str, &str, &str); 5] = [
    (
        "ba:customerdemand_toilet",
        "bathroom",
        "f.amenity.bathroom",
        "No customer bathroom here",
    ),
    (
        "ba:customerdemand_toiletprivacy",
        "toiletprivacy",
        "f.amenity.toiletprivacy",
        "Customer bathroom has no privacy: no stall or door",
    ),
    (
        "ba:customerdemand_sink",
        "sink",
        "f.amenity.sink",
        "No sink for customers to wash up",
    ),
    (
        "ba:customerdemand_music",
        "music",
        "f.amenity.music",
        "No music playing for customers",
    ),
    (
        "ba:customerdemand_interiordesign",
        "interior",
        "f.amenity.interior",
        "Interior design falls short of what customers expect here",
    ),
];

pub const DISPLAY_ITEMS: [&str; 1] = ["ba:itemname_industrialcoffeemachine"];

const EE_COMPONENTS: [&str; 8] = [
    "electricity",
    "water",
    "waste",
    "utilities",
    "internet",
    "datacenter",
    "software",
    "maintenance",
];

const HOOD_TAGS: [(&str, &str); 7] = [
    ("MT", "ba:neighborhood_midtown"),
    ("HK", "ba:neighborhood_hellskitchen"),
    ("MH", "ba:neighborhood_murrayhill"),
    ("LM", "ba:neighborhood_lowermanhattan"),
    ("GD", "ba:neighborhood_garmentdistrict"),
    ("IC", "ba:neighborhood_industrycity"),
    ("HA", "ba:neighborhood_thehamptons"),
];

pub fn amenity_demand_msg(slug: &str) -> Option<JsonValue> {
    AMENITY_DEMANDS
        .iter()
        .find(|(s, _, _, _)| *s == slug)
        .map(|(_, _, key, en)| msg_s(key, en, Vec::new()))
}

pub fn demands_not_made(btype: &str) -> &'static [&'static str] {
    match btype {
        "ba:businesstype_hairdresser" => &["ba:customerdemand_employeeuniforms"],
        "ba:businesstype_florist" | "ba:businesstype_theater" => &["ba:customerdemand_music"],
        _ => &[],
    }
}

pub fn neighbourhood_for_tag(tag: &str) -> Option<&'static str> {
    HOOD_TAGS
        .iter()
        .find(|(t, _)| *t == tag)
        .map(|(_, hood)| *hood)
}

pub fn hood_tag(hood: &str) -> Option<&'static str> {
    HOOD_TAGS
        .iter()
        .find(|(_, h)| *h == hood)
        .map(|(tag, _)| *tag)
}

pub fn marketing_id(name: &str) -> Option<usize> {
    MARKETING_TYPES.iter().position(|(n, _, _)| *n == name)
}

fn marketing_reach(kind: &str) -> Option<f64> {
    match kind {
        "retail" | "office" => Some(1.0),
        "cinema" | "theater" => Some(2.0),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub enum DemandRuleKind {
    Hours(i64, i64),
    Days(i64),
    DaysOff(&'static [i64]),
    NoShift(&'static [(i64, i64)]),
    NoCleaning,
    Desk(&'static [&'static str]),
    Building(&'static [&'static str]),
    Insurance(i64),
    Happiness(i64),
    Clean(i64),
    Technology(String, i64),
}

impl DemandRuleKind {
    pub fn kind_name(&self) -> &'static str {
        match self {
            DemandRuleKind::Hours(_, _) => "hours",
            DemandRuleKind::Days(_) => "days",
            DemandRuleKind::DaysOff(_) => "daysoff",
            DemandRuleKind::NoShift(_) => "noshift",
            DemandRuleKind::NoCleaning => "nocleaning",
            DemandRuleKind::Desk(_) => "desk",
            DemandRuleKind::Building(_) => "building",
            DemandRuleKind::Insurance(_) => "insurance",
            DemandRuleKind::Happiness(_) => "happiness",
            DemandRuleKind::Clean(_) => "clean",
            DemandRuleKind::Technology(_, _) => "technology",
        }
    }

    pub fn scope(&self) -> &'static str {
        demand_scope(self.kind_name())
    }

    pub fn is_company(&self) -> bool {
        matches!(
            self,
            DemandRuleKind::Insurance(_) | DemandRuleKind::Happiness(_)
        )
    }
}

pub fn demand_scope(kind: &str) -> &'static str {
    match kind {
        "hours" | "days" | "daysoff" | "noshift" | "nocleaning" => "schedule",
        "desk" => "station",
        "building" | "clean" => "site",
        "insurance" | "happiness" => "company",
        _ => "site",
    }
}

pub fn static_job_demand(slug: &str) -> Option<(DemandRuleKind, i64)> {
    match slug {
        "ba:jobdemand_fulltime" => Some((DemandRuleKind::Hours(30, 50), 2)),
        "ba:jobdemand_parttime" => Some((DemandRuleKind::Hours(10, 30), 2)),
        "ba:jobdemand_fourdaysweek" => Some((DemandRuleKind::Days(4), 1)),
        "ba:jobdemand_fivedaysweek" => Some((DemandRuleKind::Days(5), 1)),
        "ba:jobdemand_freeweekends" => Some((DemandRuleKind::DaysOff(&[6, 7]), 1)),
        "ba:jobdemand_nomornings" => Some((DemandRuleKind::NoShift(&[(6, 10)]), 0)),
        "ba:jobdemand_noafternoons" => Some((DemandRuleKind::NoShift(&[(14, 16)]), 0)),
        "ba:jobdemand_noevenings" => Some((DemandRuleKind::NoShift(&[(18, 22)]), 0)),
        "ba:jobdemand_nonights" => Some((DemandRuleKind::NoShift(&[(22, 24), (0, 4)]), 0)),
        "ba:jobdemand_nocleaning" => Some((DemandRuleKind::NoCleaning, 0)),
        "ba:jobdemand_hascalculator" => Some((DemandRuleKind::Desk(&["calculator"]), 0)),
        "ba:jobdemand_hascomputermonitor" => Some((DemandRuleKind::Desk(&["computermonitor"]), 1)),
        "ba:jobdemand_hasdeskcalendar" => Some((DemandRuleKind::Desk(&["deskcalendar"]), 1)),
        "ba:jobdemand_hasdeskglobe" => Some((DemandRuleKind::Desk(&["deskglobe"]), 1)),
        "ba:jobdemand_hasgraphictablet" => Some((
            DemandRuleKind::Desk(&["graphictablet", "graphictabletwithscreen"]),
            1,
        )),
        "ba:jobdemand_hasgraphictabletwithscreen" => {
            Some((DemandRuleKind::Desk(&["graphictabletwithscreen"]), 1))
        }
        "ba:jobdemand_hasmousepad" => Some((DemandRuleKind::Desk(&["mousepad"]), 0)),
        "ba:jobdemand_hasofficephone" => Some((DemandRuleKind::Desk(&["officephone"]), 1)),
        "ba:jobdemand_hasphone" => {
            Some((DemandRuleKind::Desk(&["officephone", "classicphone"]), 1))
        }
        "ba:jobdemand_seatedatmultipurposechair" => Some((
            DemandRuleKind::Desk(&["multipurposechair", "officechair2", "eameschair"]),
            1,
        )),
        "ba:jobdemand_seatedatofficechair" => Some((
            DemandRuleKind::Desk(&[
                "officechair",
                "multipurposechair",
                "officechair2",
                "eameschair",
            ]),
            1,
        )),
        "ba:jobdemand_seatedatofficechair2" => {
            Some((DemandRuleKind::Desk(&["officechair2", "eameschair"]), 1))
        }
        "ba:jobdemand_seatedatofficedesk1" => Some((
            DemandRuleKind::Desk(&["officedesk1", "officedesk2left", "officedesk2right"]),
            1,
        )),
        "ba:jobdemand_seatedatofficedesk2" => Some((
            DemandRuleKind::Desk(&["officedesk2left", "officedesk2right"]),
            1,
        )),
        "ba:jobdemand_coffeemachine" => Some((
            DemandRuleKind::Building(&["cheapcoffeemachine", "industrialcoffeemachine"]),
            1,
        )),
        "ba:jobdemand_hasprinter" => {
            Some((DemandRuleKind::Building(&["printer", "printertable"]), 2))
        }
        "ba:jobdemand_largemeetingtable" => {
            Some((DemandRuleKind::Building(&["largemeetingtable"]), 1))
        }
        "ba:jobdemand_sofa" => Some((
            DemandRuleKind::Building(&[
                "modularsofa1l",
                "modularsofa1r",
                "modularsofa1m",
                "cornersofa01",
                "cornersofa02right",
                "cornersofa02left",
                "sofaluxury",
                "sofaluxurymodular",
                "sofaluxurymodularcornerleft",
                "sofaluxurymodularcornerleftpillow",
                "sofaluxurymodularcornerright",
                "sofaluxurymodularcornerrightpillow",
                "sofaluxurymodularpillow",
                "sofawithblanket",
            ]),
            1,
        )),
        "ba:jobdemand_standardfridge" => Some((
            DemandRuleKind::Building(&["standardfridge", "luxuryfridge"]),
            1,
        )),
        "ba:jobdemand_watercooler" => Some((
            DemandRuleKind::Building(&["watercooler", "waterfountain"]),
            0,
        )),
        "ba:jobdemand_bronzehealthinsurance" => Some((DemandRuleKind::Insurance(0), 1)),
        "ba:jobdemand_silverhealthinsurance" => Some((DemandRuleKind::Insurance(1), 1)),
        "ba:jobdemand_goldhealthinsurance" => Some((DemandRuleKind::Insurance(2), 1)),
        "ba:jobdemand_peacefulworkenvironment" => Some((DemandRuleKind::Happiness(50), 0)),
        "ba:jobdemand_cleanworkplace" => Some((DemandRuleKind::Clean(80), 1)),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum IdKey {
    Null,
    Str(String),
    Int(i64),
}

fn id_key_from_value(save: &Save, val: Option<Value>) -> IdKey {
    let Some(v) = val.map(|x| save.deref(x)) else {
        return IdKey::Null;
    };
    match v.tag {
        TAG_NULL => IdKey::Null,
        TAG_STR => save
            .value_as_str(v)
            .map(|s| IdKey::Str(s.to_string()))
            .unwrap_or(IdKey::Null),
        TAG_I32 | TAG_I64 => save.value_as_i64(v).map(IdKey::Int).unwrap_or(IdKey::Null),
        _ => IdKey::Null,
    }
}

fn id_key_prop(save: &Save, obj_id: u32, name: &str) -> IdKey {
    id_key_from_value(save, save.get_prop_by_name(obj_id, name))
}

fn is_nonempty_obj(save: &Save, obj_id: u32) -> bool {
    let obj = save.objects[obj_id as usize];
    save.obj_prop_len(obj_id, obj) > 0
        || save.obj_type_id(obj_id, obj).is_some()
        || obj.has_ref_id()
        || obj.has_items()
        || obj.has_vals()
}

fn val_truthy(save: &Save, v: Value) -> bool {
    let d = save.deref(v);
    match d.tag {
        TAG_NULL => false,
        TAG_BOOL => d.payload != 0,
        TAG_I32 | TAG_I64 => save.value_as_i64(d).unwrap_or(0) != 0,
        TAG_F32 | TAG_F64 => save.value_as_f64(d).unwrap_or(0.0) != 0.0,
        TAG_STR => !save.get_str_bytes(d.payload).is_empty(),
        TAG_OBJ => is_nonempty_obj(save, d.payload),
        _ => true,
    }
}

fn val_truthy_prop(save: &Save, obj_id: u32, name: &str) -> bool {
    save.get_prop_by_name(obj_id, name)
        .is_some_and(|v| val_truthy(save, v))
}

fn json_truthy(v: Option<&JsonValue>) -> bool {
    match v {
        None | Some(JsonValue::Null) => false,
        Some(JsonValue::Bool(b)) => *b,
        Some(JsonValue::Number(n)) => n.as_f64().unwrap_or(0.0) != 0.0,
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(JsonValue::Array(a)) => !a.is_empty(),
        Some(JsonValue::Object(o)) => !o.is_empty(),
    }
}

fn prop_json_or_zero(save: &Save, obj_opt: Option<u32>, name: &str) -> JsonValue {
    obj_opt
        .and_then(|o| save.prop_deref(o, name))
        .map(|v| save.value_to_json(v))
        .unwrap_or_else(|| ji(0))
}

fn py_str_json(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => "None".to_string(),
        JsonValue::Bool(b) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else {
                py_float_str(n.as_f64().unwrap_or(0.0), false)
            }
        }
        JsonValue::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn addr_in_order_key(addr: &(String, i64)) -> String {
    format!("('{}', {})", addr.0, addr.1)
}

fn configured_price_json(save: &Save, v: Option<Value>) -> JsonValue {
    let Some(val) = v else {
        return JsonValue::Null;
    };
    match val.tag {
        TAG_I32 | TAG_I64 => match save.value_as_i64(val) {
            Some(i) if i >= 0 => ji(i),
            _ => JsonValue::Null,
        },
        TAG_F32 | TAG_F64 => match save.value_as_f64(val) {
            Some(f) if f.is_finite() && f >= 0.0 => jf(py_round(f, 2)),
            _ => JsonValue::Null,
        },
        _ => JsonValue::Null,
    }
}

fn ee_plan_tier(provider: &str, plan: &str) -> i64 {
    match (provider, plan) {
        ("multisoft", "essentials") => 1,
        ("multisoft", "business") => 2,
        ("multisoft", "enterprise") => 3,
        ("voogle", "starter") => 1,
        ("voogle", "teams") => 2,
        ("voogle", "complete") => 3,
        ("natodesk", "essential") => 1,
        ("natodesk", "custom" | "ultimate") => 3,
        ("sanvas", "creator") => 1,
        ("sanvas", "studio") => 2,
        ("sanvas", "pro") => 3,
        ("byteforge", "core") => 1,
        ("byteforge", "studio") => 2,
        ("byteforge", "forge") => 3,
        ("lexi", "case") => 1,
        ("lexi", "practice") => 2,
        ("lexi", "counsel") => 3,
        ("neuraworks", "assist") => 1,
        ("neuraworks", "accelerate") => 2,
        ("neuraworks", "apex") => 3,
        _ => 0,
    }
}

struct EeOfficeInfo {
    internet: i64,
    workspace: i64,
    software: i64,
    required: bool,
    forced_closed: bool,
}

fn ee_office_from_records(
    records: &EeRecords,
    addr: &(String, i64),
    business_type: &str,
) -> Option<EeOfficeInfo> {
    let location = records.locations.get(addr)?;
    let plans = records.contracts.get(addr);
    let tier = |provider: &str| -> i64 {
        plans
            .and_then(|p| p.get(provider))
            .map(|plan| ee_plan_tier(provider, plan))
            .unwrap_or(0)
    };
    let identity = business_type.to_lowercase();
    let providers: &[&str] = if identity.contains("lawfirm") {
        &["lexi"]
    } else if identity.contains("webdevelopment") {
        &["byteforge"]
    } else if identity.contains("eventplanning") || identity.contains("marketing") {
        &["sanvas"]
    } else if identity.contains("architecture")
        || identity.contains("architect")
        || identity.contains("interiordesign")
    {
        &["natodesk"]
    } else if identity.contains("graphicdesigner") || identity.contains("graphicdesign") {
        &["natodesk", "sanvas"]
    } else {
        &[]
    };
    let internet_raw = location
        .get("InternetPlan")
        .and_then(|v| v.as_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| "none".to_string());
    let internet = match internet_raw.as_str() {
        "business" | "basic" => 1,
        "fast" => 2,
        "fiber" => 3,
        _ => 0,
    };
    let workspace = tier("multisoft").max(tier("voogle"));
    let software = providers.iter().map(|&p| tier(p)).max().unwrap_or(0);
    let forced_closed = location.get("ConnectivityForcedClosed") == Some(&JsonValue::Bool(true));
    Some(EeOfficeInfo {
        internet,
        workspace,
        software,
        required: !providers.is_empty(),
        forced_closed,
    })
}

struct SkillEntry {
    skill: Option<String>,
    level: f64,
    is_float: bool,
}

struct CharacterData {
    name: Option<String>,
    age_days: Option<Value>,
    skills: Vec<SkillEntry>,
}

fn character(save: &Save, instance: u32) -> CharacterData {
    let source = save.prop_obj(instance, "characterData").unwrap_or(instance);
    let name = save.prop_str(source, "name").map(str::to_string);
    let age_days = save
        .prop_deref(source, "ageInDays")
        .filter(|v| v.tag != TAG_NULL);
    let mut skills = Vec::new();
    for s in save.prop_items(source, "skills") {
        if s.tag != TAG_OBJ {
            continue;
        }
        let skill = save.prop_str(s.payload, "name").map(str::to_string);
        let (level, is_float) = match save.prop_deref(s.payload, "value") {
            Some(v) if matches!(v.tag, TAG_F32 | TAG_F64) => {
                let f = save.value_as_f64(v).unwrap_or(0.0);
                if f == 0.0 { (0.0, false) } else { (f, true) }
            }
            Some(v) if matches!(v.tag, TAG_I32 | TAG_I64) => {
                (save.value_as_i64(v).unwrap_or(0) as f64, false)
            }
            _ => (0.0, false),
        };
        skills.push(SkillEntry {
            skill,
            level,
            is_float,
        });
    }
    CharacterData {
        name,
        age_days,
        skills,
    }
}

fn insert_wage_basis(out: &mut Map<String, JsonValue>, mod_rules: &ModRules, complete: bool) {
    if !complete {
        out.insert("wageUnavailable".to_string(), jb(true));
        out.insert("wageBasis".to_string(), js("native-base-only"));
    } else if mod_rules.report("rlo").is_some() {
        out.insert("wageBasis".to_string(), js("ordinary-hourly"));
    }
}

pub fn staff_addr(rec: &JsonValue) -> Option<(String, i64)> {
    let arr = rec.get("addr")?.as_array()?;
    if arr.len() != 2 {
        return None;
    }
    Some((arr[0].as_str()?.to_string(), arr[1].as_i64()?))
}

pub fn residential_addresses(
    save: &Save,
    summaries: &[u32],
    buildings: &[u32],
    mod_rules: &ModRules,
) -> HashSet<(String, i64)> {
    let mut out = HashSet::new();
    if !buildings.is_empty() {
        for &b in buildings {
            if let Some(addr) = address_of(save, b)
                && mod_rules
                    .buildings
                    .get(&addr)
                    .and_then(|r| r.get("t"))
                    .and_then(|v| v.as_str())
                    == Some("residential")
            {
                out.insert(addr);
            }
        }
    }
    let start = summaries.len().saturating_sub(5);
    for &s in &summaries[start..] {
        for r in save.prop_items(s, "residentialStatements") {
            if r.tag == TAG_OBJ
                && let Some(addr_val) = save.get_prop_by_name(r.payload, "Address")
                && let Some(addr) = save.address(addr_val)
            {
                out.insert(addr);
            }
        }
    }
    out
}

#[allow(clippy::type_complexity)]
pub fn statement_history(
    save: &Save,
    summaries: &[u32],
) -> Vec<(i64, HashMap<(String, i64), u32>)> {
    let mut history = Vec::with_capacity(summaries.len());
    for &s in summaries {
        let day_num = save.prop_i64(s, "dayNumber").unwrap_or(0);
        let mut by_addr = HashMap::new();
        for st in save.prop_items(s, "businessIncomeStatements") {
            if st.tag == TAG_OBJ
                && let Some(addr_val) = save.get_prop_by_name(st.payload, "Address")
                && let Some(addr) = save.address(addr_val)
            {
                by_addr.insert(addr, st.payload);
            }
        }
        history.push((day_num, by_addr));
    }
    history
}

#[allow(clippy::type_complexity)]
pub fn staff(
    save: &Save,
    names: &Names,
    mod_rules: &ModRules,
) -> (
    HashMap<Option<(String, i64)>, Vec<JsonValue>>,
    Vec<JsonValue>,
) {
    let mut by_addr: HashMap<Option<(String, i64)>, Vec<JsonValue>> = HashMap::new();
    let mut out = Vec::new();
    for e_val in save.root_items("EmployeeInstances") {
        if e_val.tag != TAG_OBJ {
            continue;
        }
        let e = e_val.payload;
        let ch = character(save, e);
        let mut top: Option<&SkillEntry> = None;
        for s in &ch.skills {
            if top.is_none_or(|best| s.level > best.level) {
                top = Some(s);
            }
        }
        let emp_id_val = save.prop_deref(e, "id");
        let emp_id_str = emp_id_val.and_then(|v| save.value_as_str(v));
        let native_hourly = save.prop_f64(e, "hourlyWage").unwrap_or(0.0);
        let (hourly, wage_complete) = if emp_id_str.is_none()
            && mod_rules.report("rlo").is_some()
            && mod_rules.module_status("rlo", "employment") != "disabled"
        {
            (native_hourly, false)
        } else {
            mod_rules
                .economy
                .hourly(emp_id_str.unwrap_or(""), native_hourly)
        };
        let wage = money(hourly);
        let hours_json = prop_json_or_zero(save, Some(e), "assignedWeeklyHours");
        let hours_f64 = save.prop_f64(e, "assignedWeeklyHours").unwrap_or(0.0);
        let addr = save
            .get_prop_by_name(e, "assignedAddress")
            .and_then(|v| save.address(v));
        let complaining = save
            .prop_obj(e, "complaintData")
            .is_some_and(|cd| val_truthy_prop(save, cd, "isComplaining"));
        let is_sf = if let Some(ref data) = mod_rules.street_food_val {
            if data.status != "ready" {
                addr.is_none()
            } else {
                emp_id_str.is_some_and(|id| data.crew.contains(id)) && addr.is_none()
            }
        } else {
            false
        };

        let mut rec = Map::new();
        rec.insert(
            "id".to_string(),
            emp_id_val
                .map(|v| save.value_to_json(v))
                .unwrap_or(JsonValue::Null),
        );
        rec.insert(
            "name".to_string(),
            js(ch.name.unwrap_or_else(|| "?".to_string())),
        );
        rec.insert(
            "role".to_string(),
            js(match top {
                Some(t) => names.label(t.skill.as_deref(), "-"),
                None => "-".to_string(),
            }),
        );
        rec.insert(
            "skill".to_string(),
            top.and_then(|t| t.skill.as_deref())
                .map(js)
                .unwrap_or(JsonValue::Null),
        );
        rec.insert(
            "skills".to_string(),
            JsonValue::Array(
                ch.skills
                    .iter()
                    .map(|s| s.skill.as_deref().map(js).unwrap_or(JsonValue::Null))
                    .collect(),
            ),
        );
        rec.insert(
            "level".to_string(),
            match top {
                Some(t) if t.is_float => jf(py_round(t.level, 0)),
                Some(t) => ji(py_round_int(t.level)),
                None => ji(0),
            },
        );
        rec.insert("wage".to_string(), jf(wage));
        insert_wage_basis(&mut rec, mod_rules, wage_complete);
        rec.insert("hours".to_string(), hours_json);
        rec.insert(
            "satisfaction".to_string(),
            ji(py_round_int(
                save.prop_f64(e, "satisfaction").unwrap_or(0.0),
            )),
        );
        rec.insert(
            "hired".to_string(),
            prop_json_or_zero(save, Some(e), "dayHired"),
        );
        rec.insert(
            "addr".to_string(),
            match &addr {
                Some((st, num)) => JsonValue::Array(vec![js(st.clone()), ji(*num)]),
                None => JsonValue::Null,
            },
        );
        rec.insert(
            "absent".to_string(),
            jb(val_truthy_prop(save, e, "isAbsent")),
        );
        rec.insert("complaining".to_string(), jb(complaining));
        rec.insert("daily".to_string(), jf(wage * hours_f64 / 7.0));
        if is_sf {
            rec.insert("streetFood".to_string(), jb(true));
        }

        let rec_val = JsonValue::Object(rec);
        by_addr.entry(addr).or_default().push(rec_val.clone());
        out.push(rec_val);
    }
    (by_addr, out)
}

fn candidate_source(save: &Save, info_opt: Option<u32>) -> &'static str {
    let Some(info) = info_opt else {
        return "other";
    };
    if val_truthy_prop(save, info, "sourceHeadhunterId") {
        return "headhunter";
    }
    if val_truthy_prop(save, info, "fromJobBoard") {
        return "jobboard";
    }
    if save
        .get_prop_by_name(info, "sourceAddress")
        .and_then(|v| save.address(v))
        .is_some()
    {
        return "agency";
    }
    "other"
}

pub fn candidates(save: &Save, mod_rules: &ModRules) -> Vec<JsonValue> {
    let per_year_val = save
        .root_obj("gameVariables")
        .and_then(|g| save.prop_deref(g, "daysPerYear"));
    let mut rows: Vec<(i64, f64, String, JsonValue)> = Vec::new();
    for c_val in save.root_items("CandidateEmployeeInstances") {
        if c_val.tag != TAG_OBJ {
            continue;
        }
        let c = c_val.payload;
        if val_truthy_prop(save, c, "hired") || val_truthy_prop(save, c, "declined") {
            continue;
        }
        let ch = character(save, c);
        let mut indexed: Vec<(usize, &SkillEntry)> = ch.skills.iter().enumerate().collect();
        indexed.sort_by(|(ai, a), (bi, b)| b.level.total_cmp(&a.level).then_with(|| ai.cmp(bi)));
        let skill_rows: Vec<(Option<String>, i64)> = indexed
            .into_iter()
            .map(|(_, s)| (s.skill.clone(), py_round_int(s.level)))
            .collect();
        let info_obj = save.prop_obj(c, "candidateInfo");
        let age_json = match (ch.age_days, per_year_val) {
            (Some(av), Some(pv)) => {
                let pf = save.value_as_f64(pv).unwrap_or(0.0);
                if pf != 0.0 {
                    if matches!(av.tag, TAG_I32 | TAG_I64) && matches!(pv.tag, TAG_I32 | TAG_I64) {
                        let ai = save.value_as_i64(av).unwrap_or(0);
                        let pi = save.value_as_i64(pv).unwrap_or(1);
                        let q = if pi > 0 {
                            ai.div_euclid(pi)
                        } else if let (Some(na), Some(np)) = (ai.checked_neg(), pi.checked_neg()) {
                            na.div_euclid(np)
                        } else {
                            (ai as f64 / pi as f64).floor() as i64
                        };
                        ji(q)
                    } else if let Some(af) = save.value_as_f64(av) {
                        ji((af / pf).floor() as i64)
                    } else {
                        JsonValue::Null
                    }
                } else {
                    JsonValue::Null
                }
            }
            _ => JsonValue::Null,
        };
        let native_hourly = save.prop_f64(c, "hourlyWage").unwrap_or(0.0);
        let (hourly, wage_complete) = mod_rules.economy.candidate_hourly(native_hourly);
        let wage = money(hourly);
        let mut demands_set: BTreeSet<String> = BTreeSet::new();
        for d in save.prop_items(c, "demands") {
            if let Some(s) = save.value_as_str(d) {
                demands_set.insert(s.to_string());
            }
        }
        let id_json = save
            .prop_deref(c, "id")
            .map(|v| save.value_to_json(v))
            .unwrap_or(JsonValue::Null);
        let id_str = py_str_json(&id_json);
        let top_skill = skill_rows
            .first()
            .and_then(|(s, _)| s.clone())
            .map(js)
            .unwrap_or(JsonValue::Null);
        let top_level = skill_rows.first().map(|(_, l)| *l).unwrap_or(0);
        let skills_json: Vec<JsonValue> = skill_rows
            .into_iter()
            .map(|(s, l)| {
                let mut m = Map::new();
                m.insert("skill".to_string(), s.map(js).unwrap_or(JsonValue::Null));
                m.insert("level".to_string(), ji(l));
                JsonValue::Object(m)
            })
            .collect();
        let hours_left = info_obj
            .and_then(|i| save.prop_deref(i, "hoursUntilExpiring"))
            .map(|v| save.value_to_json(v))
            .unwrap_or(JsonValue::Null);

        let mut rec = Map::new();
        rec.insert("id".to_string(), id_json);
        rec.insert(
            "name".to_string(),
            ch.name.map(js).unwrap_or(JsonValue::Null),
        );
        rec.insert("age".to_string(), age_json);
        rec.insert("skill".to_string(), top_skill);
        rec.insert("level".to_string(), ji(top_level));
        rec.insert("skills".to_string(), JsonValue::Array(skills_json));
        rec.insert("wage".to_string(), jf(wage));
        insert_wage_basis(&mut rec, mod_rules, wage_complete);
        rec.insert(
            "demands".to_string(),
            JsonValue::Array(demands_set.into_iter().map(js).collect()),
        );
        rec.insert("hoursLeft".to_string(), hours_left);
        rec.insert("source".to_string(), js(candidate_source(save, info_obj)));
        rows.push((top_level, wage, id_str, JsonValue::Object(rec)));
    }
    rows.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.total_cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    rows.into_iter().map(|(_, _, _, r)| r).collect()
}

fn holds_demanded_item(save: &Save, here: &HashMap<String, Vec<u32>>, setting: &[&str]) -> bool {
    for &slug in setting {
        let full = format!("ba:itemname_{slug}");
        if let Some(items) = here.get(&full) {
            for &item_obj in items {
                let item_name = save.prop_str(item_obj, "itemName").unwrap_or("");
                if !DISPLAY_ITEMS.contains(&item_name) {
                    return true;
                }
                for cargo in save.prop_items(item_obj, "cargoInstances") {
                    if cargo.tag == TAG_OBJ
                        && val_truthy_prop(save, cargo.payload, "itemName")
                        && save.prop_f64(cargo.payload, "amount").unwrap_or(0.0) > 0.0
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn ee_demand_label(slug: &str) -> JsonValue {
    let (category, tier) = mods::ee_technology(slug).unwrap_or_else(|| ("software".to_string(), 0));
    match category.as_str() {
        "internet" => msg_s(
            "co.ee.demand.internet",
            "Internet plan, tier {tier}",
            vec![("tier", MsgVal::Int(tier))],
        ),
        "workspace" => msg_s(
            "co.ee.demand.workspace",
            "Workspace software, tier {tier}",
            vec![("tier", MsgVal::Int(tier))],
        ),
        _ => msg_s(
            "co.ee.demand.software",
            "Specialist software, tier {tier}",
            vec![("tier", MsgVal::Int(tier))],
        ),
    }
}

pub fn job_demands(
    save: &Save,
    names: &Names,
    businesses: &mut [JsonValue],
    mod_rules: &ModRules,
) -> HashMap<String, Vec<JsonValue>> {
    let mut by_key: HashMap<String, (String, String)> = HashMap::new();
    for b in businesses.iter() {
        if let Some(k) = b.get("key").and_then(|v| v.as_str()) {
            let status = b
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let type_slug = b
                .get("typeSlug")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            by_key.insert(k.to_string(), (status, type_slug));
        }
    }

    let mut regs: HashMap<String, u32> = HashMap::new();
    for r_val in save.root_items("BuildingRegistrations") {
        if r_val.tag == TAG_OBJ
            && val_truthy_prop(save, r_val.payload, "RentedByPlayer")
            && let Some(addr) = address_of(save, r_val.payload)
        {
            regs.insert(site_key(Some(&addr)), r_val.payload);
        }
    }

    let employees: Vec<u32> = save
        .root_items("EmployeeInstances")
        .into_iter()
        .filter(|v| v.tag == TAG_OBJ)
        .map(|v| v.payload)
        .collect();

    let mut by_id: HashMap<IdKey, u32> = HashMap::new();
    for &e in &employees {
        by_id.insert(id_key_prop(save, e, "id"), e);
    }

    let mut plans: HashMap<IdKey, u32> = HashMap::new();
    for p_val in save.root_items("hrManagerPlans") {
        if p_val.tag == TAG_OBJ {
            plans.insert(id_key_prop(save, p_val.payload, "id"), p_val.payload);
        }
    }

    let happiness = save.root_f64("Happiness").unwrap_or(0.0);
    let mut held: HashMap<String, HashMap<String, Vec<u32>>> = HashMap::new();
    let mut clean: HashMap<String, f64> = HashMap::new();

    let mut tech_rules: HashMap<String, (DemandRuleKind, i64)> = HashMap::new();
    if mod_rules.occupancy_records.is_some() {
        for &e in &employees {
            for slug_val in save.prop_items(e, "demands") {
                if let Some(slug) = save.value_as_str(slug_val)
                    && let Some((cat, tier)) = mods::ee_technology(slug)
                {
                    tech_rules.insert(
                        slug.to_string(),
                        (DemandRuleKind::Technology(cat, tier), tier - 1),
                    );
                }
            }
        }
    }

    let mut unmet_order: HashMap<String, Vec<String>> = HashMap::new();
    let mut unmet_counts: HashMap<String, HashMap<String, i64>> = HashMap::new();
    let mut worked_counts: HashMap<String, HashMap<String, i64>> = HashMap::new();
    let mut people_site: HashMap<String, i64> = HashMap::new();
    let mut people_company: HashMap<String, i64> = HashMap::new();
    let mut people_any: HashMap<String, i64> = HashMap::new();
    let mut people_quitting: HashMap<String, i64> = HashMap::new();
    let mut idle: HashMap<String, Vec<JsonValue>> = HashMap::new();
    let mut unmet_by_id: HashMap<String, Vec<JsonValue>> = HashMap::new();

    let rostered = |e: u32, kind: &DemandRuleKind| -> bool {
        match kind {
            DemandRuleKind::Hours(low, high) => {
                let hrs = save.prop_f64(e, "assignedWeeklyHours").unwrap_or(0.0);
                (*low as f64) <= hrs && hrs <= (*high as f64)
            }
            DemandRuleKind::Days(setting) => {
                save.prop_items(e, "assignedWeeklyDays").len() as i64 == *setting
            }
            _ => false,
        }
    };

    let worked_over = |e: u32, kind: &DemandRuleKind| -> bool {
        match kind {
            DemandRuleKind::Hours(_, high) => {
                save.prop_f64(e, "workedHoursThisWeek").unwrap_or(0.0) > (*high as f64)
            }
            DemandRuleKind::Days(setting) => {
                save.prop_f64(e, "workedDays").unwrap_or(0.0) > (*setting as f64)
            }
            _ => false,
        }
    };

    for &e in &employees {
        let addr = save
            .get_prop_by_name(e, "assignedAddress")
            .and_then(|v| save.address(v));
        let key = site_key(addr.as_ref());
        if !by_key.contains_key(&key) || !regs.contains_key(&key) {
            continue;
        }
        let assigned_hours = save.prop_f64(e, "assignedWeeklyHours").unwrap_or(0.0);
        if assigned_hours <= 0.0 {
            let id_json = save
                .prop_deref(e, "id")
                .map(|v| save.value_to_json(v))
                .unwrap_or(JsonValue::Null);
            idle.entry(key).or_default().push(id_json);
            continue;
        }

        let reg_obj = regs[&key];
        let emp_id_key = id_key_prop(save, e, "id");
        let emp_id_str = save.prop_str(e, "id").map(str::to_string);

        let mut seen_slugs: HashSet<String> = HashSet::new();
        let mut lacks_site = false;
        let mut lacks_company = false;

        for slug_val in save.prop_items(e, "demands") {
            let Some(slug) = save.value_as_str(slug_val) else {
                continue;
            };
            if !seen_slugs.insert(slug.to_string()) {
                continue;
            }
            let rule = tech_rules
                .get(slug)
                .cloned()
                .or_else(|| static_job_demand(slug));
            let Some((kind, _priority)) = rule else {
                continue;
            };
            let is_met = match &kind {
                DemandRuleKind::Hours(_, _) | DemandRuleKind::Days(_) => {
                    rostered(e, &kind) && !worked_over(e, &kind)
                }
                DemandRuleKind::DaysOff(days) => {
                    let mut conflict = false;
                    for d_val in save.prop_items(e, "assignedWeeklyDays") {
                        if let Some(d_i) = save.value_as_i64(d_val)
                            && days.contains(&d_i)
                        {
                            conflict = true;
                            break;
                        }
                    }
                    !conflict
                }
                DemandRuleKind::NoShift(windows) => {
                    let mut conflict = false;
                    'outer: for day_val in save.prop_items(reg_obj, "scheduleDays") {
                        if day_val.tag != TAG_OBJ
                            || !val_truthy_prop(save, day_val.payload, "isOpen")
                        {
                            continue;
                        }
                        for shift_val in save.prop_items(day_val.payload, "workShifts") {
                            if shift_val.tag != TAG_OBJ {
                                continue;
                            }
                            if id_key_prop(save, shift_val.payload, "employeeId") != emp_id_key {
                                continue;
                            }
                            let start = save
                                .prop_f64(shift_val.payload, "startingHour")
                                .unwrap_or(0.0);
                            let end = save
                                .prop_f64(shift_val.payload, "endingHour")
                                .unwrap_or(0.0);
                            for &(low, high) in *windows {
                                if (low as f64) < end && start < (high as f64) {
                                    conflict = true;
                                    break 'outer;
                                }
                            }
                        }
                    }
                    !conflict
                }
                DemandRuleKind::NoCleaning => {
                    if val_truthy_prop(save, reg_obj, "temporarilyClosed") {
                        true
                    } else {
                        let mut has_cleaning = false;
                        'clean_outer: for day_val in save.prop_items(reg_obj, "scheduleDays") {
                            if day_val.tag != TAG_OBJ
                                || !val_truthy_prop(save, day_val.payload, "isOpen")
                            {
                                continue;
                            }
                            for shift_val in save.prop_items(day_val.payload, "workShifts") {
                                if shift_val.tag != TAG_OBJ {
                                    continue;
                                }
                                if id_key_prop(save, shift_val.payload, "employeeId") != emp_id_key
                                {
                                    continue;
                                }
                                if save.prop_f64(shift_val.payload, "type")
                                    == Some(CLEANING_SHIFT as f64)
                                {
                                    has_cleaning = true;
                                    break 'clean_outer;
                                }
                            }
                        }
                        !has_cleaning
                    }
                }
                DemandRuleKind::Desk(items) => {
                    let desk: HashSet<&str> = save
                        .prop_items(e, "assignedWorkStationItems")
                        .into_iter()
                        .filter_map(|v| save.value_as_str(v))
                        .collect();
                    items
                        .iter()
                        .any(|s| desk.contains(format!("ba:itemname_{s}").as_str()))
                }
                DemandRuleKind::Building(items) => {
                    let here = held
                        .entry(key.clone())
                        .or_insert_with(|| items_by_name(save, reg_obj));
                    holds_demanded_item(save, here, items)
                }
                DemandRuleKind::Insurance(min_plan) => {
                    let plan_key = id_key_prop(save, e, "assignedHrManagerPlanId");
                    let plan_opt = plans
                        .get(&plan_key)
                        .copied()
                        .filter(|&o| is_nonempty_obj(save, o));
                    if let Some(plan_obj) = plan_opt {
                        let cover_opt = save
                            .prop_obj(plan_obj, "healthInsurancePlan")
                            .filter(|&o| is_nonempty_obj(save, o));
                        let mgr_key = id_key_prop(save, plan_obj, "assignedEmployeeId");
                        let mgr_opt = by_id
                            .get(&mgr_key)
                            .copied()
                            .filter(|&o| is_nonempty_obj(save, o));
                        match (cover_opt, mgr_opt) {
                            (Some(cover_obj), Some(mgr_obj)) => {
                                save.prop_f64(cover_obj, "planType").unwrap_or(0.0)
                                    >= (*min_plan as f64)
                                    && !val_truthy_prop(save, mgr_obj, "isBeingReplaced")
                            }
                            _ => false,
                        }
                    } else {
                        false
                    }
                }
                DemandRuleKind::Happiness(min_h) => happiness >= (*min_h as f64),
                DemandRuleKind::Clean(min_c) => {
                    let score = *clean
                        .entry(key.clone())
                        .or_insert_with(|| cleanliness(save, reg_obj));
                    score >= (*min_c as f64)
                }
                DemandRuleKind::Technology(cat, tier) => {
                    let (b_status, b_type_slug) = &by_key[&key];
                    if b_status != "office" && b_type_slug != "ba:businesstype_headquarters" {
                        true
                    } else if let Some(ref records) = mod_rules.occupancy_records
                        && let Some(reg_addr) = address_of(save, reg_obj)
                    {
                        let reg_btype = save.prop_str(reg_obj, "businessTypeName").unwrap_or("");
                        match ee_office_from_records(records, &reg_addr, reg_btype) {
                            None => true,
                            Some(office) => {
                                let level = match cat.as_str() {
                                    "internet" => office.internet,
                                    "workspace" => office.workspace,
                                    _ => office.software,
                                };
                                (cat == "software" && !office.required) || level >= *tier
                            }
                        }
                    } else {
                        true
                    }
                }
            };

            if !is_met {
                let site_unmet = unmet_counts.entry(key.clone()).or_default();
                if !site_unmet.contains_key(slug) {
                    unmet_order
                        .entry(key.clone())
                        .or_default()
                        .push(slug.to_string());
                }
                *site_unmet.entry(slug.to_string()).or_insert(0) += 1;

                let label = if matches!(kind, DemandRuleKind::Technology(_, _)) {
                    ee_demand_label(slug)
                } else {
                    js(names.label(Some(slug), "-"))
                };
                let mut demand = Map::new();
                demand.insert("slug".to_string(), js(slug));
                demand.insert("demand".to_string(), label);
                demand.insert("scope".to_string(), js(kind.scope()));

                if matches!(kind, DemandRuleKind::Hours(_, _) | DemandRuleKind::Days(_))
                    && rostered(e, &kind)
                {
                    *worked_counts
                        .entry(key.clone())
                        .or_default()
                        .entry(slug.to_string())
                        .or_insert(0) += 1;
                    let max_val = match kind {
                        DemandRuleKind::Hours(_, high) => high,
                        DemandRuleKind::Days(d) => d,
                        _ => 0,
                    };
                    let mut wo = Map::new();
                    wo.insert("count".to_string(), ji(1));
                    wo.insert("max".to_string(), ji(max_val));
                    wo.insert("unit".to_string(), js(kind.kind_name()));
                    demand.insert("workedOver".to_string(), JsonValue::Object(wo));
                }

                if let Some(ref eid) = emp_id_str {
                    unmet_by_id
                        .entry(eid.clone())
                        .or_default()
                        .push(JsonValue::Object(demand));
                }

                if kind.is_company() {
                    lacks_company = true;
                } else {
                    lacks_site = true;
                }
            }
        }

        if lacks_site {
            *people_site.entry(key.clone()).or_insert(0) += 1;
        }
        if lacks_company {
            *people_company.entry(key.clone()).or_insert(0) += 1;
        }
        if lacks_site || lacks_company {
            *people_any.entry(key.clone()).or_insert(0) += 1;
            if val_truthy_prop(save, e, "hasSendQuitWarning") {
                *people_quitting.entry(key.clone()).or_insert(0) += 1;
            }
        }
    }

    for b in businesses.iter_mut() {
        let Some(b_obj) = b.as_object_mut() else {
            continue;
        };
        let key = b_obj
            .get("key")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mut rows: Vec<(i64, i64, String, JsonValue)> = Vec::new();
        if let Some(slugs) = unmet_order.get(&key) {
            let site_unmet = &unmet_counts[&key];
            let site_worked = worked_counts.get(&key);
            for slug in slugs {
                let count = site_unmet[slug];
                let (kind, priority) = tech_rules
                    .get(slug)
                    .cloned()
                    .or_else(|| static_job_demand(slug))
                    .unwrap();
                let label = if matches!(kind, DemandRuleKind::Technology(_, _)) {
                    ee_demand_label(slug)
                } else {
                    js(names.label(Some(slug), "-"))
                };
                let label_sort = json_text(&label).unwrap_or("").to_string();
                let mut row = Map::new();
                row.insert("slug".to_string(), js(slug.clone()));
                row.insert("demand".to_string(), label);
                row.insert("count".to_string(), ji(count));
                row.insert("priority".to_string(), ji(priority));
                row.insert("company".to_string(), jb(kind.is_company()));
                if let Some(w) = site_worked.and_then(|m| m.get(slug)).copied()
                    && w > 0
                {
                    let max_val = match kind {
                        DemandRuleKind::Hours(_, high) => high,
                        DemandRuleKind::Days(d) => d,
                        _ => 0,
                    };
                    let mut wo = Map::new();
                    wo.insert("count".to_string(), ji(w));
                    wo.insert("max".to_string(), ji(max_val));
                    wo.insert("unit".to_string(), js(kind.kind_name()));
                    row.insert("workedOver".to_string(), JsonValue::Object(wo));
                }
                rows.push((priority, count, label_sort, JsonValue::Object(row)));
            }
        }
        rows.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        let staff_demands: Vec<JsonValue> = rows.into_iter().map(|(_, _, _, r)| r).collect();
        let mut site_idle = idle.remove(&key).unwrap_or_default();
        site_idle.sort_by_key(py_str_json);

        b_obj.insert("staffDemands".to_string(), JsonValue::Array(staff_demands));
        b_obj.insert(
            "staffLacking".to_string(),
            ji(people_site.get(&key).copied().unwrap_or(0)),
        );
        b_obj.insert(
            "staffLackingCompany".to_string(),
            ji(people_company.get(&key).copied().unwrap_or(0)),
        );
        b_obj.insert(
            "staffLackingAny".to_string(),
            ji(people_any.get(&key).copied().unwrap_or(0)),
        );
        b_obj.insert(
            "quitWarnings".to_string(),
            ji(people_quitting.get(&key).copied().unwrap_or(0)),
        );
        b_obj.insert("staffIdle".to_string(), JsonValue::Array(site_idle));
    }

    unmet_by_id
}

fn station_shifts<'a>(
    save: &Save,
    reg_obj: u32,
    crew: &'a [JsonValue],
) -> Vec<(u32, &'a JsonValue)> {
    let mut by_id: HashMap<&str, &'a JsonValue> = HashMap::new();
    for p in crew {
        if let Some(id) = p.get("id").and_then(|v| v.as_str()) {
            by_id.insert(id, p);
        }
    }
    let mut out = Vec::new();
    for day_val in save.prop_items(reg_obj, "scheduleDays") {
        if day_val.tag != TAG_OBJ || !val_truthy_prop(save, day_val.payload, "isOpen") {
            continue;
        }
        for shift_val in save.prop_items(day_val.payload, "workShifts") {
            if shift_val.tag != TAG_OBJ {
                continue;
            }
            if save.prop_f64(shift_val.payload, "type") != Some(STATION_SHIFT as f64) {
                continue;
            }
            if let Some(eid) = save.prop_str(shift_val.payload, "employeeId")
                && let Some(&person) = by_id.get(eid)
            {
                out.push((shift_val.payload, person));
            }
        }
    }
    out
}

fn uniform_gaps(save: &Save, reg_obj: u32, crew: &[JsonValue]) -> Vec<String> {
    if crew.is_empty() {
        return Vec::new();
    }
    let mut uniforms: HashSet<String> = HashSet::new();
    for entry in save.prop_items(reg_obj, "uniformsBySkill") {
        if entry.tag == TAG_OBJ
            && let Some(k) = save.prop_str(entry.payload, "$k")
        {
            uniforms.insert(k.to_string());
        }
    }
    let mut stations: HashMap<String, String> = HashMap::new();
    for holder in save.prop_items(reg_obj, "itemInstances") {
        if holder.tag == TAG_OBJ
            && let Some(item_obj) = save.prop_obj(holder.payload, "$v")
            && is_nonempty_obj(save, item_obj)
            && let Some(k) = save.prop_str(holder.payload, "$k")
            && let Some(item_name) = save.prop_str(item_obj, "itemName")
        {
            stations.insert(k.to_string(), item_name.to_string());
        }
    }
    let mut gaps: BTreeSet<String> = BTreeSet::new();
    for (shift_obj, person) in station_shifts(save, reg_obj, crew) {
        let held: HashSet<&str> = person
            .get("skills")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let Some(station_id) = save.prop_str(shift_obj, "itemInstanceId") else {
            continue;
        };
        let Some(item_name) = stations.get(station_id) else {
            continue;
        };
        let Some(skills) = station_skills(item_name) else {
            continue;
        };
        for &skill in skills {
            if held.contains(skill) {
                if !uniforms.contains(skill) {
                    gaps.insert(skill.to_string());
                }
                break;
            }
        }
    }
    gaps.into_iter().collect()
}

pub fn schedule_entries(save: &Save, reg_obj: u32) -> Vec<(i64, i64, i64, String, String, i64)> {
    let mut out = Vec::new();
    for scheduled in save.prop_items(reg_obj, "scheduleDays") {
        if scheduled.tag != TAG_OBJ {
            continue;
        }
        let day = (save.prop_f64(scheduled.payload, "day").unwrap_or(0.0) as i64).rem_euclid(7);
        for shift in save.prop_items(scheduled.payload, "workShifts") {
            if shift.tag != TAG_OBJ {
                continue;
            }
            let start = save.prop_f64(shift.payload, "startingHour").unwrap_or(0.0) as i64;
            let end = save.prop_f64(shift.payload, "endingHour").unwrap_or(0.0) as i64;
            let emp = save
                .prop_str(shift.payload, "employeeId")
                .unwrap_or("")
                .to_string();
            let station = save
                .prop_str(shift.payload, "itemInstanceId")
                .unwrap_or("")
                .to_string();
            let kind = save.prop_f64(shift.payload, "type").unwrap_or(0.0) as i64;
            out.push((day, start, end, emp, station, kind));
        }
    }
    out
}

pub fn shift_print_entries(entries: &[(i64, i64, i64, String, String, i64)]) -> String {
    let mut lines: Vec<String> = entries
        .iter()
        .map(|(d, f, t, e, s, k)| format!("{d}|{f}|{t}|{e}|{s}|{k}"))
        .collect();
    lines.sort();
    let joined = lines.join("\n");
    let mut value: u32 = 0x811C_9DC5;
    for &byte in joined.as_bytes() {
        value = (value ^ (byte as u32)).wrapping_mul(0x0100_0193);
    }
    format!("{value:08x}")
}

pub fn shift_print(save: &Save, reg_obj: u32) -> String {
    shift_print_entries(&schedule_entries(save, reg_obj))
}

pub fn marketing_agencies(save: &Save, names: &Names) -> Vec<JsonValue> {
    let mut contacts: HashSet<(String, i64)> = HashSet::new();
    for c_val in save.root_items("Contacts") {
        if c_val.tag == TAG_OBJ
            && let (Some(st), Some(num)) = (
                save.prop_str(c_val.payload, "streetName"),
                save.prop_i64(c_val.payload, "streetNumber"),
            )
        {
            contacts.insert((st.to_string(), num));
        }
    }

    let mut regs: HashMap<(String, i64), u32> = HashMap::new();
    for r_val in save.root_items("BuildingRegistrations") {
        if r_val.tag == TAG_OBJ
            && let Some(addr) = address_of(save, r_val.payload)
        {
            regs.insert(addr, r_val.payload);
        }
    }

    let day = save.root_i64("Day").unwrap_or(0);
    let hour = save.root_f64("Hour").unwrap_or(0.0) as i64;

    let sources: Vec<((String, i64), String, Vec<String>)> = if let Some(arr) = save
        .facts
        .as_ref()
        .filter(|f| json_truthy(Some(f)))
        .and_then(|f| f.get("agencies"))
        .and_then(|v| v.as_array())
    {
        arr.iter()
            .filter_map(|a| {
                let st = a.get("street")?.as_str()?.to_string();
                let num = a.get("number")?.as_i64()?;
                let types = a
                    .get("types")?
                    .as_array()?
                    .iter()
                    .filter_map(|t| t.as_str().map(str::to_string))
                    .collect();
                Some(((st, num), String::new(), types))
            })
            .collect()
    } else {
        vec![
            (
                ("ba:street_thirdavenue".to_string(), 17),
                "McCain's eMarketing".to_string(),
                vec![
                    MARKETING_TYPES[0].0.to_string(),
                    MARKETING_TYPES[1].0.to_string(),
                    MARKETING_TYPES[2].0.to_string(),
                ],
            ),
            (
                ("ba:street_secondavenue".to_string(), 5),
                "CityAds".to_string(),
                vec![
                    MARKETING_TYPES[3].0.to_string(),
                    MARKETING_TYPES[4].0.to_string(),
                    MARKETING_TYPES[5].0.to_string(),
                ],
            ),
        ]
    };

    let mut out = Vec::with_capacity(sources.len());
    for (addr, default_name, kinds) in sources {
        let reg_opt = regs.get(&addr).copied();
        let hours = match reg_opt {
            Some(r) => open_hours(save, r),
            None => vec![Vec::new(); 7],
        };
        let closed = reg_opt.is_some_and(|r| val_truthy_prop(save, r, "temporarilyClosed"));
        let name = reg_opt
            .and_then(|r| save.prop_str(r, "BusinessName"))
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or(if default_name.is_empty() {
                None
            } else {
                Some(default_name)
            })
            .unwrap_or_else(|| {
                let stripped = addr.0.strip_prefix("ba:street_").unwrap_or(&addr.0);
                format!("{} {}", house_number_i64(addr.1), plain_slug_text(stripped))
            });
        let address = format!(
            "{} {}",
            house_number_i64(addr.1),
            names.street(Some(&addr.0))
        );
        let hours_json = JsonValue::Array(
            hours
                .iter()
                .map(|day_slots| {
                    JsonValue::Array(
                        day_slots
                            .iter()
                            .map(|&[s, e]| JsonValue::Array(vec![ji(s), ji(e)]))
                            .collect(),
                    )
                })
                .collect(),
        );
        let mut row = Map::new();
        row.insert("key".to_string(), js(site_key(Some(&addr))));
        row.insert("name".to_string(), js(name));
        row.insert("address".to_string(), js(address));
        row.insert("contact".to_string(), jb(contacts.contains(&addr)));
        row.insert(
            "types".to_string(),
            JsonValue::Array(kinds.into_iter().map(js).collect()),
        );
        row.insert("hours".to_string(), hours_json);
        row.insert("closed".to_string(), jb(closed));
        row.insert("open".to_string(), jb(open_at(&hours, closed, day, hour)));
        row.insert(
            "opens".to_string(),
            next_open(&hours, closed, day, hour).unwrap_or(JsonValue::Null),
        );
        out.push(JsonValue::Object(row));
    }
    out
}

fn unavailable_marketing() -> JsonValue {
    let mut m = Map::new();
    m.insert("unavailable".to_string(), jb(true));
    m.insert("on".to_string(), JsonValue::Null);
    m.insert("needsSetup".to_string(), jb(false));
    m.insert("visit".to_string(), JsonValue::Array(Vec::new()));
    m.insert("costPlan".to_string(), JsonValue::Null);
    m.insert("costNow".to_string(), JsonValue::Null);
    JsonValue::Object(m)
}

#[allow(clippy::too_many_arguments)]
fn marketing_for_business(
    save: &Save,
    reg_obj: u32,
    addr: &(String, i64),
    building: Option<&JsonValue>,
    status: &str,
    neighbourhood: Option<&str>,
    promo_traffic: &JsonValue,
    promo_marketing: &JsonValue,
    promo_total: &JsonValue,
    agencies: &[JsonValue],
    mod_rules: &ModRules,
) -> (Vec<JsonValue>, JsonValue) {
    let mut campaigns = Vec::new();
    let mut campaign_entries: Vec<(String, bool)> = Vec::new();
    let mut unknown_campaign = false;

    let campaign_names: HashMap<i64, String> = if let Some(types) = save
        .facts
        .as_ref()
        .and_then(|f| f.get("marketingTypes"))
        .and_then(|v| v.as_array())
    {
        types
            .iter()
            .filter_map(|row| {
                let id = row.get("id").and_then(json_strict_int)?;
                let name = row.get("name")?.as_str()?.to_string();
                Some((id, name))
            })
            .collect()
    } else {
        MARKETING_TYPES
            .iter()
            .enumerate()
            .map(|(i, (name, _, _))| (i as i64, (*name).to_string()))
            .collect()
    };

    for c_val in save.prop_items(reg_obj, "marketingCampaigns") {
        if c_val.tag != TAG_OBJ {
            unknown_campaign = true;
            continue;
        }
        let kind_val = save.prop_deref(c_val.payload, "marketingTypeName");
        let kind_int = kind_val
            .filter(|v| matches!(v.tag, TAG_I32 | TAG_I64))
            .and_then(|v| save.value_as_i64(v));
        let Some(cname) = kind_int.and_then(|k| campaign_names.get(&k)) else {
            unknown_campaign = true;
            continue;
        };
        if marketing_id(cname).is_none() {
            unknown_campaign = true;
        }
        let agency_addr = save
            .get_prop_by_name(c_val.payload, "agencyAddress")
            .and_then(|v| save.address(v));
        let enabled = val_truthy_prop(save, c_val.payload, "enabled");
        let mut cm = Map::new();
        cm.insert("type".to_string(), js(cname.clone()));
        cm.insert("agency".to_string(), js(site_key(agency_addr.as_ref())));
        cm.insert("enabled".to_string(), jb(enabled));
        campaigns.push(JsonValue::Object(cm));
        campaign_entries.push((cname.clone(), enabled));
    }

    let Some(b_row) = building.filter(|b| json_truthy(Some(b))) else {
        return (campaigns, JsonValue::Null);
    };
    if status != "retail" && status != "office" {
        return (campaigns, JsonValue::Null);
    }
    if unknown_campaign
        || json_truthy(b_row.get("marketingUnavailable"))
        || json_truthy(mod_rules.capabilities().get("marketing"))
    {
        return (campaigns, unavailable_marketing());
    }

    let sqm = b_row.get("m").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let kind = b_row.get("t").and_then(|v| v.as_str()).unwrap_or("");
    let rules = b_row.get("marketingRules").filter(|v| json_truthy(Some(v)));
    let hood_str = neighbourhood.unwrap_or("");
    if sqm == 0.0
        || (rules.is_none()
            && (marketing_reach(kind).is_none() || marketing_strength(hood_str).is_none()))
    {
        return (
            campaigns,
            if json_truthy(b_row.get("factsUnavailable")) {
                unavailable_marketing()
            } else {
                JsonValue::Null
            },
        );
    }

    let mut was: BTreeSet<usize> = BTreeSet::new();
    let mut entered: BTreeSet<usize> = BTreeSet::new();
    for (cname, enabled) in &campaign_entries {
        if let Some(id) = marketing_id(cname) {
            entered.insert(id);
            if *enabled {
                was.insert(id);
            }
        }
    }

    let mut contact: HashSet<&str> = HashSet::new();
    let mut seller: HashMap<usize, String> = HashMap::new();
    for a in agencies {
        let key = a.get("key").and_then(|v| v.as_str()).unwrap_or("");
        if json_truthy(a.get("contact")) {
            contact.insert(key);
        }
        if let Some(types) = a.get("types").and_then(|v| v.as_array()) {
            for t in types {
                if let Some(ts) = t.as_str()
                    && let Some(id) = marketing_id(ts)
                {
                    seller.entry(id).or_insert_with(|| key.to_string());
                }
            }
        }
    }
    let new_ok: BTreeSet<usize> = seller
        .iter()
        .filter(|(_, a)| contact.contains(a.as_str()))
        .map(|(&t, _)| t)
        .collect();
    let free: BTreeSet<usize> = entered.union(&new_ok).copied().collect();
    let traffic = promo_traffic.as_f64().unwrap_or(0.0);

    let was_vec: Vec<usize> = was.iter().copied().collect();
    let free_vec: Vec<usize> = free.iter().copied().collect();

    let mut use_promo_fn = false;
    let mut ff_pair: Option<(&JsonValue, &JsonValue)> = None;
    let mut use_cost_fn = false;

    if mod_rules.report("rlo").is_some() {
        let ff_status = mod_rules.module_status("rlo", "footfall");
        if ff_status != "disabled" {
            let current = mod_rules.footfall_map.get(addr);
            let ff_data = mod_rules.data("rlo", "footfall");
            let ready =
                current.is_some_and(|c| c.get("status").and_then(|v| v.as_str()) == Some("ready"));
            let promo0 = match (current, ff_data) {
                (Some(c), Some(d)) if ready => promotion_with_row(c, d, 0),
                _ => None,
            };
            if promo0.is_none() {
                return (campaigns, unavailable_marketing());
            }
            let Some((_, native_own)) =
                marketing_score(traffic, &was_vec, sqm, kind, hood_str, rules)
            else {
                return (campaigns, unavailable_marketing());
            };
            let current_own = current
                .and_then(|c| c.get("ownPromotion"))
                .and_then(|v| v.as_f64());
            if current_own != Some(native_own as f64) {
                return (campaigns, unavailable_marketing());
            }
            use_promo_fn = true;
            ff_pair = Some((current.unwrap(), ff_data.unwrap()));
        }
        let price_status = mod_rules.module_status("rlo", "prices");
        if price_status != "disabled" && price_status != "ready" {
            return (campaigns, unavailable_marketing());
        }
        if price_status == "ready"
            && mod_rules
                .data("rlo", "prices")
                .and_then(|d| d.get("livingTransactionTypes"))
                .and_then(|v| v.as_array())
                .is_some_and(|arr| {
                    arr.iter()
                        .any(|x| x.as_str() == Some("ba:transaction_marketing"))
                })
        {
            use_cost_fn = true;
        }
    }

    let promo_closure = |own: i64| -> i64 {
        if let Some((c, d)) = ff_pair {
            promotion_with_row(c, d, own).unwrap_or(own)
        } else {
            own
        }
    };
    let cost_closure = |cost: f64| -> f64 { mod_rules.city_amount(cost).unwrap_or(cost) };

    let promo_fn: Option<&dyn Fn(i64) -> i64> = if use_promo_fn {
        Some(&promo_closure)
    } else {
        None
    };
    let cost_fn: Option<&dyn Fn(f64) -> f64> = if use_cost_fn {
        Some(&cost_closure)
    } else {
        None
    };

    let Some(best) = marketing_plan(
        traffic, &was_vec, sqm, kind, hood_str, None, rules, promo_fn, cost_fn,
    ) else {
        return (campaigns, unavailable_marketing());
    };
    let mut plan = marketing_plan(
        traffic,
        &was_vec,
        sqm,
        kind,
        hood_str,
        Some(&free_vec),
        rules,
        promo_fn,
        cost_fn,
    );

    let model_now_matches = best
        .get("modelNow")
        .and_then(|v| v.as_array())
        .is_some_and(|arr| {
            arr.len() == 2
                && arr[0].as_f64().is_some()
                && arr[1].as_f64().is_some()
                && promo_marketing.as_f64() == arr[0].as_f64()
                && promo_total.as_f64() == arr[1].as_f64()
        });
    let rules_names_mismatch = rules.is_some_and(|r| {
        let Some(types) = r.get("types").and_then(|v| v.as_array()) else {
            return true;
        };
        if types.len() != MARKETING_TYPES.len() {
            return true;
        }
        types
            .iter()
            .zip(MARKETING_TYPES.iter())
            .any(|(row, (expected, _, _))| {
                row.get("name").and_then(|v| v.as_str()) != Some(*expected)
            })
    });
    let unavailable = unknown_campaign
        || json_truthy(b_row.get("factsUnavailable"))
        || !model_now_matches
        || rules_names_mismatch;

    let best_on: BTreeSet<usize> = best
        .get("on")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_u64().map(|n| n as usize))
                .collect()
        })
        .unwrap_or_default();
    if free.is_empty() && best_on != was {
        plan = None;
    }

    let best_promo = best.get("promotion").and_then(|v| v.as_i64()).unwrap_or(0);
    let best_cost = best.get("cost").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let better = match &plan {
        None => true,
        Some(p) => {
            let p_promo = p.get("promotion").and_then(|v| v.as_i64()).unwrap_or(0);
            let p_cost = p.get("cost").and_then(|v| v.as_f64()).unwrap_or(0.0);
            best_promo > p_promo || (best_promo == p_promo && best_cost < p_cost)
        }
    };
    let mut visit: Vec<String> = if better {
        let set: BTreeSet<String> = best_on
            .difference(&free)
            .filter_map(|t| seller.get(t).cloned())
            .collect();
        set.into_iter().collect()
    } else {
        Vec::new()
    };
    let mut setup: BTreeSet<usize> = new_ok.difference(&entered).copied().collect();
    if unavailable {
        plan = None;
        visit.clear();
        setup.clear();
    }

    let plan_on: Option<BTreeSet<usize>> = plan.as_ref().map(|p| {
        p.get("on")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_u64().map(|n| n as usize))
                    .collect()
            })
            .unwrap_or_default()
    });
    let fresh: BTreeSet<usize> = match &plan_on {
        Some(pon) => pon.difference(&entered).copied().collect(),
        None => BTreeSet::new(),
    };

    let names_of = |ids: &BTreeSet<usize>| -> Vec<JsonValue> {
        ids.iter().map(|&i| js(MARKETING_TYPES[i].0)).collect()
    };
    let setup_agencies: Vec<JsonValue> = setup
        .iter()
        .filter_map(|t| seller.get(t).cloned())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .map(js)
        .collect();
    let fresh_agencies: Vec<JsonValue> = fresh
        .iter()
        .filter_map(|t| seller.get(t).cloned())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .map(js)
        .collect();
    let visit_raises = !visit.is_empty()
        && match &plan {
            None => true,
            Some(p) => best_promo > p.get("promotion").and_then(|v| v.as_i64()).unwrap_or(0),
        };

    let mut out = Map::new();
    if unavailable {
        out.insert("unavailable".to_string(), jb(true));
    }
    out.insert(
        "on".to_string(),
        match &plan_on {
            Some(pon) => JsonValue::Array(names_of(pon)),
            None => JsonValue::Null,
        },
    );
    out.insert("was".to_string(), JsonValue::Array(names_of(&was)));
    out.insert(
        "costNow".to_string(),
        best.get("costNow").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert(
        "costPlan".to_string(),
        plan.as_ref()
            .and_then(|p| p.get("cost"))
            .cloned()
            .unwrap_or(JsonValue::Null),
    );
    out.insert("marketingNow".to_string(), promo_marketing.clone());
    out.insert(
        "marketingPlan".to_string(),
        plan.as_ref()
            .and_then(|p| p.get("marketing"))
            .cloned()
            .unwrap_or(JsonValue::Null),
    );
    out.insert("promotionNow".to_string(), promo_total.clone());
    out.insert(
        "promotionPlan".to_string(),
        plan.as_ref()
            .and_then(|p| p.get("promotion"))
            .cloned()
            .unwrap_or(JsonValue::Null),
    );
    out.insert(
        "target".to_string(),
        plan.as_ref()
            .and_then(|p| p.get("target"))
            .cloned()
            .unwrap_or(JsonValue::Null),
    );
    out.insert("needsSetup".to_string(), jb(!setup.is_empty()));
    out.insert("setupTypes".to_string(), JsonValue::Array(names_of(&setup)));
    out.insert(
        "setupAgencies".to_string(),
        JsonValue::Array(setup_agencies),
    );
    out.insert("agencies".to_string(), JsonValue::Array(fresh_agencies));
    out.insert(
        "visit".to_string(),
        JsonValue::Array(visit.into_iter().map(js).collect()),
    );
    out.insert("visitRaises".to_string(), jb(visit_raises));
    (campaigns, JsonValue::Object(out))
}

fn crew_summary(crew: &[JsonValue]) -> Vec<JsonValue> {
    let mut ordered: Vec<&JsonValue> = crew.iter().collect();
    ordered.sort_by(|a, b| {
        let ar = a.get("role").and_then(|v| v.as_str()).unwrap_or("");
        let br = b.get("role").and_then(|v| v.as_str()).unwrap_or("");
        let al = a.get("level").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let bl = b.get("level").and_then(|v| v.as_f64()).unwrap_or(0.0);
        ar.cmp(br).then_with(|| bl.total_cmp(&al))
    });

    struct RoleAcc {
        role: String,
        count: i64,
        daily: f64,
        skill_num: f64,
        skill_json: JsonValue,
        absent: i64,
        wage_unavailable: bool,
        wage_basis: Option<String>,
    }

    let mut roles: Vec<RoleAcc> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for person in ordered {
        let role = person
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let idx = if let Some(&i) = index.get(&role) {
            i
        } else {
            let i = roles.len();
            index.insert(role.clone(), i);
            roles.push(RoleAcc {
                role,
                count: 0,
                daily: 0.0,
                skill_num: 0.0,
                skill_json: ji(0),
                absent: 0,
                wage_unavailable: false,
                wage_basis: None,
            });
            i
        };
        let entry = &mut roles[idx];
        entry.count += 1;
        if json_truthy(person.get("absent")) {
            entry.absent += 1;
        }
        entry.daily += person.get("daily").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if json_truthy(person.get("wageUnavailable")) {
            entry.wage_unavailable = true;
        }
        if let Some(wb) = person.get("wageBasis").and_then(|v| v.as_str())
            && !wb.is_empty()
        {
            entry.wage_basis = Some(wb.to_string());
        }
        let lvl = person.get("level").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if lvl > entry.skill_num {
            entry.skill_num = lvl;
            entry.skill_json = person.get("level").cloned().unwrap_or_else(|| ji(0));
        }
    }

    roles.sort_by_key(|a| std::cmp::Reverse(a.count));
    roles
        .into_iter()
        .map(|entry| {
            let mut m = Map::new();
            m.insert("role".to_string(), js(entry.role));
            m.insert("count".to_string(), ji(entry.count));
            m.insert("daily".to_string(), jf(money(entry.daily)));
            m.insert("skill".to_string(), entry.skill_json);
            m.insert("absent".to_string(), ji(entry.absent));
            if entry.wage_unavailable {
                m.insert("wageUnavailable".to_string(), jb(true));
            }
            if let Some(wb) = entry.wage_basis {
                m.insert("wageBasis".to_string(), js(wb));
            }
            JsonValue::Object(m)
        })
        .collect()
}

pub fn people(crew: &[JsonValue], unmet_by_id: &HashMap<String, Vec<JsonValue>>) -> Vec<JsonValue> {
    let mut ordered: Vec<&JsonValue> = crew.iter().collect();
    ordered.sort_by(|a, b| {
        let ar = a.get("role").and_then(|v| v.as_str()).unwrap_or("");
        let br = b.get("role").and_then(|v| v.as_str()).unwrap_or("");
        let an = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let bn = b.get("name").and_then(|v| v.as_str()).unwrap_or("");
        ar.cmp(br).then_with(|| an.cmp(bn))
    });

    let mut seen: HashMap<String, i64> = HashMap::new();
    let mut out = Vec::with_capacity(ordered.len());
    for person in ordered {
        let role = person.get("role").and_then(|v| v.as_str()).unwrap_or("");
        let count = {
            let c = seen.entry(role.to_string()).or_insert(0);
            *c += 1;
            *c
        };
        let raw_name = person.get("name").and_then(|v| v.as_str()).unwrap_or("?");
        let name = if raw_name == "?" {
            format!("{role} {count}")
        } else {
            raw_name.to_string()
        };
        let daily = person.get("daily").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let mut row = Map::new();
        row.insert("name".to_string(), js(name));
        row.insert("role".to_string(), js(role));
        row.insert("absent".to_string(), jb(json_truthy(person.get("absent"))));
        row.insert("daily".to_string(), jf(money(daily)));
        if let Some(wb) = person.get("wageBasis").and_then(|v| v.as_str())
            && !wb.is_empty()
        {
            row.insert("wageBasis".to_string(), js(wb));
        }
        if json_truthy(person.get("wageUnavailable")) {
            row.insert("wageUnavailable".to_string(), jb(true));
        }
        if let Some(pid) = person.get("id").and_then(|v| v.as_str())
            && let Some(demands) = unmet_by_id.get(pid)
            && !demands.is_empty()
        {
            row.insert(
                "unmetDemands".to_string(),
                JsonValue::Array(demands.clone()),
            );
        }
        out.push(JsonValue::Object(row));
    }
    out
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn business(
    save: &Save,
    names: &Names,
    reg_obj: u32,
    addr: &(String, i64),
    latest: &HashMap<(String, i64), u32>,
    stmt_history: &[(i64, HashMap<(String, i64), u32>)],
    staff_by_addr: &HashMap<Option<(String, i64)>, Vec<JsonValue>>,
    day: i64,
    agencies: &[JsonValue],
    mod_rules: &ModRules,
) -> JsonValue {
    let since = save.prop_i64(reg_obj, "creationDay").unwrap_or(0);
    let booked = latest.get(addr).copied();
    let st_is_booked = stmt_history.is_empty() || stmt_history.last().unwrap().0 >= since;
    let st = if st_is_booked { booked } else { None };

    let name_opt = save
        .prop_str(reg_obj, "BusinessName")
        .filter(|s| !s.is_empty());
    let tag = match name_opt {
        Some(n) if n.starts_with('[') => match n.find(']') {
            Some(idx) => &n[1..idx],
            None => "",
        },
        _ => "",
    };

    let building = mod_rules.buildings.get(addr);
    let neighbourhood: Option<String> = if let Some(b_row) = building
        && json_truthy(Some(b_row))
    {
        hood_key(Some(b_row))
    } else {
        Some(neighbourhood_for_tag(tag).unwrap_or("").to_string())
    };
    let code = if !tag.is_empty() {
        tag
    } else {
        neighbourhood.as_deref().and_then(hood_tag).unwrap_or("")
    };

    let orders: Vec<u32> = save
        .prop_items(reg_obj, "orderHistory")
        .into_iter()
        .filter(|v| v.tag == TAG_OBJ)
        .map(|v| v.payload)
        .collect();

    let mut customer_by_day: HashMap<i64, i64> = HashMap::new();
    for &entry in &orders {
        let dno = save.prop_i64(entry, "dayNumber").unwrap_or(0);
        let cust = save.prop_i64(entry, "totalCustomers").unwrap_or(0);
        customer_by_day.insert(dno, cust);
    }
    let customer_days: Vec<(i64, f64)> = customer_by_day
        .iter()
        .filter(|&(_, &seen)| seen != 0)
        .map(|(&d, &seen)| (d, seen as f64))
        .collect();
    let revenue_days: Vec<(i64, f64)> = stmt_history
        .iter()
        .filter_map(|(dayno, by_addr)| {
            let &s_obj = by_addr.get(addr)?;
            let sales = save.prop_f64(s_obj, "TotalSales").unwrap_or(0.0);
            if sales > 0.0 {
                Some((*dayno, sales))
            } else {
                None
            }
        })
        .collect();
    let rhythm = weekday_profile(&revenue_days, None, None);
    let customer_rhythm = weekday_profile(&customer_days, None, None);

    let recent_start = orders.len().saturating_sub(STOCK_COVER_DAYS as usize);
    let recent = &orders[recent_start..];
    let customers = recent
        .last()
        .map(|&e| save.prop_i64(e, "totalCustomers").unwrap_or(0))
        .unwrap_or(0);

    let free_for_sale = |sale_obj: u32| -> f64 {
        let mut total = 0.0;
        for p in save.prop_items(sale_obj, "itemSoldBreakdownEntries") {
            if p.tag == TAG_OBJ && save.prop_f64(p.payload, "price").unwrap_or(0.0) == 0.0 {
                total += save.prop_f64(p.payload, "amount").unwrap_or(0.0);
            }
        }
        total
    };

    let mut units_sold: HashMap<Option<String>, f64> = HashMap::new();
    let mut revenue_by_item: HashMap<Option<String>, f64> = HashMap::new();
    let mut free_sold: HashMap<Option<String>, f64> = HashMap::new();
    for &entry in recent {
        for sale_val in save.prop_items(entry, "itemSales") {
            if sale_val.tag != TAG_OBJ {
                continue;
            }
            let key = save
                .prop_str(sale_val.payload, "itemName")
                .map(str::to_string);
            *units_sold.entry(key.clone()).or_insert(0.0) +=
                save.prop_f64(sale_val.payload, "amountSold").unwrap_or(0.0);
            *revenue_by_item.entry(key.clone()).or_insert(0.0) +=
                save.prop_f64(sale_val.payload, "totalPrice").unwrap_or(0.0);
            *free_sold.entry(key).or_insert(0.0) += free_for_sale(sale_val.payload);
        }
    }
    let span = recent.len().max(1) as f64;

    let opened = since;
    let trading: Vec<u32> = orders
        .iter()
        .copied()
        .filter(|&e| {
            let dno = save.prop_i64(e, "dayNumber").unwrap_or(0);
            let tc = save.prop_i64(e, "totalCustomers").unwrap_or(0);
            opened < dno && dno < day && tc >= 1
        })
        .collect();
    let trade_start = trading.len().saturating_sub(STOCK_COVER_DAYS as usize);
    let trade_window = &trading[trade_start..];
    let week_trading = trading
        .iter()
        .filter(|&&e| save.prop_i64(e, "dayNumber").unwrap_or(0) >= day - 7)
        .count();
    let first_trade = trading
        .first()
        .map(|&e| save.prop_i64(e, "dayNumber").unwrap_or(day - 7))
        .unwrap_or(day - 7);
    let open_days = (day - first_trade).clamp(1, 7);

    let mut trade_sold: HashMap<Option<String>, f64> = HashMap::new();
    let mut trade_free: HashMap<Option<String>, f64> = HashMap::new();
    for &entry in trade_window {
        for sale_val in save.prop_items(entry, "itemSales") {
            if sale_val.tag != TAG_OBJ {
                continue;
            }
            let key = save
                .prop_str(sale_val.payload, "itemName")
                .map(str::to_string);
            *trade_sold.entry(key.clone()).or_insert(0.0) +=
                save.prop_f64(sale_val.payload, "amountSold").unwrap_or(0.0);
            *trade_free.entry(key).or_insert(0.0) += free_for_sale(sale_val.payload);
        }
    }

    let young = day - opened < NEW_SITE_DAYS;
    let mut sold_days: HashMap<Option<String>, Vec<[i64; 2]>> = HashMap::new();
    if young {
        for &entry in &trading {
            let dno = save.prop_i64(entry, "dayNumber").unwrap_or(0);
            let mut by_item: HashMap<Option<String>, i64> = HashMap::new();
            for sale_val in save.prop_items(entry, "itemSales") {
                if sale_val.tag != TAG_OBJ {
                    continue;
                }
                let key = save
                    .prop_str(sale_val.payload, "itemName")
                    .map(str::to_string);
                *by_item.entry(key).or_insert(0) +=
                    save.prop_i64(sale_val.payload, "amountSold").unwrap_or(0);
            }
            for (item, units) in by_item {
                sold_days.entry(item).or_default().push([dno, units]);
            }
        }
    }

    let mut stock: HashMap<Option<String>, i64> = HashMap::new();
    let mut has_uniform_locker = false;
    for item_obj in item_instances(save, reg_obj) {
        if save.prop_str(item_obj, "itemName") == Some("ba:itemname_uniformlocker") {
            has_uniform_locker = true;
        }
        for cargo_val in save.prop_items(item_obj, "cargoInstances") {
            if cargo_val.tag != TAG_OBJ {
                continue;
            }
            let key = save
                .prop_str(cargo_val.payload, "itemName")
                .map(str::to_string);
            *stock.entry(key).or_insert(0) +=
                save.prop_i64(cargo_val.payload, "amount").unwrap_or(0);
        }
    }

    let mut prices: HashMap<Option<String>, Value> = HashMap::new();
    for p_val in save.prop_items(reg_obj, "retailPrices") {
        if p_val.tag != TAG_OBJ || !is_nonempty_obj(save, p_val.payload) {
            continue;
        }
        if let Some(pv) = save.prop_deref(p_val.payload, "price") {
            let key = save.prop_str(p_val.payload, "itemName").map(str::to_string);
            prices.insert(key, pv);
        }
    }

    let mut offered: HashSet<String> = save
        .prop_items(reg_obj, "cachedAvailableProducts")
        .into_iter()
        .filter_map(|v| save.value_as_str(v).map(str::to_string))
        .collect();
    if !offered.is_empty() {
        offered.insert(PAPER_BAG.to_string());
        for &iss in &ISSUED_ITEMS {
            offered.insert(iss.to_string());
        }
    }

    let mut all_items_set: HashSet<Option<String>> = HashSet::new();
    all_items_set.extend(stock.keys().cloned());
    all_items_set.extend(units_sold.keys().cloned());
    all_items_set.extend(prices.keys().cloned());
    let mut all_items: Vec<Option<String>> = all_items_set.into_iter().collect();
    all_items.sort_by(|a, b| {
        a.is_none().cmp(&b.is_none()).then_with(|| {
            a.as_deref()
                .unwrap_or("None")
                .cmp(b.as_deref().unwrap_or("None"))
        })
    });

    let mut lines_with_key: Vec<(bool, f64, JsonValue)> = Vec::with_capacity(all_items.len());
    for item in all_items {
        let u_sold = units_sold.get(&item).copied().unwrap_or(0.0);
        let rev_item = revenue_by_item.get(&item).copied().unwrap_or(0.0);
        let f_sold = free_sold.get(&item).copied().unwrap_or(0.0);
        let t_sold = trade_sold.get(&item).copied().unwrap_or(0.0);
        let t_free = trade_free.get(&item).copied().unwrap_or(0.0);
        let stk = stock.get(&item).copied().unwrap_or(0);

        let rate = u_sold / span;
        let trade_rate = if !trade_window.is_empty() {
            t_sold / (trade_window.len() as f64)
        } else {
            rate
        };
        let week_sold = if !trade_window.is_empty() {
            trade_rate * (week_trading as f64) * 7.0 / (open_days as f64)
        } else {
            rate * 7.0
        };
        let week_free = if !trade_window.is_empty() {
            t_free / (trade_window.len() as f64) * (week_trading as f64) * 7.0 / (open_days as f64)
        } else {
            f_sold / span * 7.0
        };
        let cover_opt = if rate > 0.5 {
            Some(py_round((stk as f64) / rate, 1))
        } else {
            None
        };
        let price_val = prices.get(&item).copied();
        let price_f64 = price_val.and_then(|v| save.value_as_f64(v)).unwrap_or(0.0);

        let mut line = Map::new();
        line.insert("item".to_string(), js(names.label(item.as_deref(), "-")));
        line.insert(
            "slug".to_string(),
            item.clone().map(js).unwrap_or(JsonValue::Null),
        );
        line.insert("units".to_string(), ji(stk));
        line.insert("rate".to_string(), jf(py_round(rate, 1)));
        line.insert("tradeRate".to_string(), jf(py_round(trade_rate, 1)));
        line.insert("weekSold".to_string(), jf(py_round(week_sold, 1)));
        if week_free != 0.0 {
            line.insert("weekFree".to_string(), jf(py_round(week_free, 1)));
        }
        if let Some(days) = sold_days.get(&item)
            && !days.is_empty()
        {
            line.insert(
                "soldDays".to_string(),
                JsonValue::Array(
                    days.iter()
                        .map(|&[d, u]| JsonValue::Array(vec![ji(d), ji(u)]))
                        .collect(),
                ),
            );
        }
        line.insert(
            "cover".to_string(),
            cover_opt.map(jf).unwrap_or(JsonValue::Null),
        );
        line.insert("price".to_string(), jf(money(price_f64)));
        line.insert(
            "configuredPrice".to_string(),
            configured_price_json(save, price_val),
        );
        line.insert("revenue".to_string(), jf(money(rev_item / span)));
        line.insert(
            "soldPrice".to_string(),
            if u_sold > 0.0 {
                jf(py_round(rev_item / u_sold, 2))
            } else {
                JsonValue::Null
            },
        );
        line.insert("soldPerDay".to_string(), ji(py_round_int(u_sold / span)));
        line.insert(
            "soldPerWeek".to_string(),
            ji(py_round_int(u_sold / span * 7.0)),
        );
        if item.as_deref().is_some_and(|s| ISSUED_ITEMS.contains(&s)) {
            line.insert("issued".to_string(), jb(true));
        }
        if !offered.is_empty() && item.as_deref().is_none_or(|s| !offered.contains(s)) {
            line.insert("retired".to_string(), jb(true));
        }
        line.insert("_sold".to_string(), jf(u_sold / span));
        line.insert("_takings".to_string(), jf(rev_item / span));

        let sort_cover = cover_opt.filter(|&c| c != 0.0).unwrap_or(0.0);
        lines_with_key.push((cover_opt.is_none(), sort_cover, JsonValue::Object(line)));
    }
    lines_with_key.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    let lines: Vec<JsonValue> = lines_with_key.into_iter().map(|(_, _, l)| l).collect();

    let series_start = stmt_history.len().saturating_sub(30);
    let mut series = Vec::new();
    for (dayno, by_addr) in &stmt_history[series_start..] {
        if let Some(&s_obj) = by_addr.get(addr)
            && is_nonempty_obj(save, s_obj)
        {
            let mut row = Map::new();
            row.insert("day".to_string(), ji(*dayno));
            row.insert(
                "profit".to_string(),
                jf(money(save.prop_f64(s_obj, "TotalProfit").unwrap_or(0.0))),
            );
            row.insert(
                "revenue".to_string(),
                jf(money(save.prop_f64(s_obj, "TotalSales").unwrap_or(0.0))),
            );
            row.insert(
                "customers".to_string(),
                customer_by_day
                    .get(dayno)
                    .map(|&c| ji(c))
                    .unwrap_or(JsonValue::Null),
            );
            series.push(JsonValue::Object(row));
        }
    }

    let crew: &[JsonValue] = staff_by_addr
        .get(&Some(addr.clone()))
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let sat_obj = save.prop_obj(reg_obj, "satisfaction");
    let promo_obj = save.prop_obj(reg_obj, "promotion");
    let reported_promotion = mod_rules.footfall_map.get(addr);
    let reported_ready = reported_promotion
        .and_then(|rp| rp.get("status"))
        .and_then(|v| v.as_str())
        == Some("ready");

    let promo_total = if reported_ready {
        reported_promotion
            .and_then(|rp| rp.get("writtenPromotion"))
            .cloned()
            .unwrap_or_else(|| ji(0))
    } else {
        prop_json_or_zero(save, promo_obj, "total")
    };
    let promo_traffic = prop_json_or_zero(save, promo_obj, "trafficIndex");
    let promo_marketing = prop_json_or_zero(save, promo_obj, "marketing");

    let btype = save.prop_str(reg_obj, "businessTypeName").unwrap_or("");
    let st_f64 = |field: &str| -> f64 { st.and_then(|o| save.prop_f64(o, field)).unwrap_or(0.0) };
    let revenue = money(st_f64("TotalSales"));
    let profit = money(st_f64("TotalProfit"));

    let status = if name_opt.is_none() {
        "vacant"
    } else if is_retail_type(btype) {
        "retail"
    } else if is_office_type(btype) {
        "office"
    } else if is_overhead_type(btype) {
        "overhead"
    } else {
        "support"
    };

    let demands: HashSet<&str> = save
        .prop_items(reg_obj, "cachedFulfilledCustomerDemands")
        .into_iter()
        .filter_map(|v| save.value_as_str(v))
        .collect();
    let not_made = demands_not_made(btype);
    let missing_amenities: Vec<JsonValue> = if status == "retail" {
        AMENITY_DEMANDS
            .iter()
            .filter(|(slug, _, _, _)| !demands.contains(*slug) && !not_made.contains(slug))
            .map(|(slug, _, _, _)| js(*slug))
            .collect()
    } else {
        Vec::new()
    };
    let amenities_json = if status == "retail" {
        let mut am = Map::new();
        for &(slug, group, _, _) in &AMENITY_DEMANDS {
            if !not_made.contains(&slug) {
                am.insert(group.to_string(), jb(demands.contains(slug)));
            }
        }
        JsonValue::Object(am)
    } else {
        JsonValue::Null
    };

    let wants_uniforms = status == "retail" && !not_made.contains(&UNIFORM_DEMAND);
    let u_gaps = if wants_uniforms {
        uniform_gaps(save, reg_obj, crew)
    } else {
        Vec::new()
    };

    let (campaigns, marketing) = marketing_for_business(
        save,
        reg_obj,
        addr,
        building,
        status,
        neighbourhood.as_deref(),
        &promo_traffic,
        &promo_marketing,
        &promo_total,
        agencies,
        mod_rules,
    );

    let ee_json = if let Some(ref occupancy) = mod_rules.occupancy_records {
        let recorded_day = stmt_history.last().map(|(d, _)| *d).unwrap_or(day - 1);
        let empty_charges: HashMap<String, f64> = HashMap::new();
        let components = if st_is_booked {
            occupancy
                .charges
                .get(&(addr.clone(), recorded_day))
                .unwrap_or(&empty_charges)
        } else {
            &empty_charges
        };
        let office = if status == "office" || btype == "ba:businesstype_headquarters" {
            ee_office_from_records(occupancy, addr, btype)
        } else {
            None
        };
        let mut comp_map = Map::new();
        let mut comp_sum = 0.0;
        for &k in &EE_COMPONENTS {
            if let Some(&v) = components.get(k) {
                comp_sum += v;
                comp_map.insert(k.to_string(), jf(money(v)));
            }
        }
        let installation = if st_is_booked {
            let install_sum: f64 = occupancy
                .setup
                .get(addr)
                .map(|rows| {
                    rows.iter()
                        .filter(|&&(stamp, _, deducted)| deducted && stamp == recorded_day)
                        .map(|&(_, amount, _)| amount)
                        .sum()
                })
                .unwrap_or(0.0);
            jf(money(install_sum))
        } else {
            ji(0)
        };
        let mut ee_m = Map::new();
        ee_m.insert("cost".to_string(), jf(money(comp_sum)));
        ee_m.insert("components".to_string(), JsonValue::Object(comp_map));
        ee_m.insert("installation".to_string(), installation);
        ee_m.insert(
            "connectivityForcedClosed".to_string(),
            jb(office.is_some_and(|o| o.forced_closed)),
        );
        Some(JsonValue::Object(ee_m))
    } else {
        None
    };

    let profit_before = money(if st_is_booked {
        0.0
    } else {
        booked
            .and_then(|o| save.prop_f64(o, "TotalProfit"))
            .unwrap_or(0.0)
    });

    let mut sat_map = Map::new();
    sat_map.insert(
        "overall".to_string(),
        if status == "retail" || status == "office" {
            prop_json_or_zero(save, sat_obj, "overall")
        } else {
            JsonValue::Null
        },
    );
    sat_map.insert(
        "service".to_string(),
        prop_json_or_zero(save, sat_obj, "customerService"),
    );
    sat_map.insert(
        "pricing".to_string(),
        prop_json_or_zero(save, sat_obj, "pricing"),
    );
    sat_map.insert(
        "cleanliness".to_string(),
        prop_json_or_zero(save, sat_obj, "cleanliness"),
    );
    sat_map.insert(
        "facility".to_string(),
        prop_json_or_zero(save, sat_obj, "facility"),
    );

    let has_traded = revenue > 0.0
        || stmt_history.iter().any(|(dayno, by_addr)| {
            *dayno >= since
                && by_addr
                    .get(addr)
                    .and_then(|&s_obj| save.prop_f64(s_obj, "TotalSales"))
                    .unwrap_or(0.0)
                    > 0.0
        });

    let staff_cost = if crew.is_empty() {
        ji(0)
    } else {
        jf(py_sum_f64(crew.iter().map(|c| {
            c.get("daily").and_then(|v| v.as_f64()).unwrap_or(0.0)
        })))
    };
    let has_ordinary_wage = crew
        .iter()
        .any(|c| c.get("wageBasis").and_then(|v| v.as_str()) == Some("ordinary-hourly"));
    let has_wage_unavail = crew.iter().any(|c| json_truthy(c.get("wageUnavailable")));
    let ref_rhythm = rhythm.as_deref().or(customer_rhythm.as_deref());
    let creation_or_day = save.prop_i64(reg_obj, "creationDay").unwrap_or(day);

    let mut out = Map::new();
    out.insert("name".to_string(), js(name_opt.unwrap_or("Vacant lease")));
    out.insert("tag".to_string(), js(tag));
    out.insert(
        "neighbourhood".to_string(),
        neighbourhood.map(js).unwrap_or(JsonValue::Null),
    );
    out.insert("code".to_string(), js(code));
    out.insert("type".to_string(), js(names.label(Some(btype), "Empty")));
    out.insert("typeSlug".to_string(), js(btype));
    out.insert("status".to_string(), js(status));
    out.insert("costCentre".to_string(), jb(is_cost_centre_type(btype)));
    out.insert("key".to_string(), js(site_key(Some(addr))));
    out.insert(
        "address".to_string(),
        js(format!(
            "{} {}",
            house_number_i64(addr.1),
            names.street(Some(&addr.0))
        )),
    );
    out.insert("opened".to_string(), ji(since));
    out.insert(
        "rent".to_string(),
        jf(money(save.prop_f64(reg_obj, "RentPerDay").unwrap_or(0.0))),
    );
    out.insert(
        "capacity".to_string(),
        prop_json_or_zero(save, Some(reg_obj), "customerCapacity"),
    );
    out.insert("revenue".to_string(), jf(revenue));
    out.insert("cogs".to_string(), jf(money(st_f64("TotalResources"))));
    out.insert("wages".to_string(), jf(money(st_f64("SalaryExpenses"))));
    out.insert(
        "marketing".to_string(),
        jf(money(st_f64("MarketingExpenses"))),
    );
    out.insert("theft".to_string(), jf(money(st_f64("Theft"))));
    out.insert("licensing".to_string(), jf(money(st_f64("LicensingFees"))));
    if let Some(ee) = ee_json {
        out.insert("economyExpansion".to_string(), ee);
    }
    out.insert("profit".to_string(), jf(profit));
    out.insert("profitBefore".to_string(), jf(profit_before));
    out.insert(
        "margin".to_string(),
        if revenue != 0.0 {
            jf(py_round(profit / revenue * 100.0, 1))
        } else {
            JsonValue::Null
        },
    );
    out.insert("satisfaction".to_string(), JsonValue::Object(sat_map));
    out.insert("promotion".to_string(), promo_total);
    if mod_rules.report("rlo").is_some()
        && mod_rules.module_status("rlo", "footfall") != "disabled"
        && !reported_ready
    {
        out.insert("promotionUnavailable".to_string(), jb(true));
    }
    out.insert("traffic".to_string(), promo_traffic);
    out.insert("marketingIndex".to_string(), promo_marketing);
    out.insert("campaigns".to_string(), JsonValue::Array(campaigns));
    out.insert("marketingPlan".to_string(), marketing);
    out.insert(
        "missingAmenities".to_string(),
        JsonValue::Array(missing_amenities),
    );
    out.insert("amenities".to_string(), amenities_json);
    out.insert(
        "uniformGaps".to_string(),
        JsonValue::Array(
            u_gaps
                .iter()
                .map(|s| js(names.label(Some(s), "-")))
                .collect(),
        ),
    );
    out.insert(
        "uniformGapSkills".to_string(),
        JsonValue::Array(u_gaps.into_iter().map(js).collect()),
    );
    out.insert("shiftPrint".to_string(), js(shift_print(save, reg_obj)));
    out.insert(
        "missingUniformLocker".to_string(),
        jb(wants_uniforms && !has_uniform_locker),
    );
    out.insert(
        "stationShifts".to_string(),
        ji(station_shifts(save, reg_obj, crew).len() as i64),
    );
    out.insert("hasTraded".to_string(), jb(has_traded));
    out.insert("staff".to_string(), ji(crew.len() as i64));
    out.insert("staffCost".to_string(), staff_cost);
    if has_ordinary_wage {
        out.insert("wageBasis".to_string(), js("ordinary-hourly"));
    }
    if has_wage_unavail {
        out.insert("wageUnavailable".to_string(), jb(true));
        out.insert("staffCostUnavailable".to_string(), jb(true));
    }
    out.insert("crew".to_string(), JsonValue::Array(crew_summary(crew)));
    out.insert(
        "people".to_string(),
        JsonValue::Array(people(crew, &HashMap::new())),
    );
    out.insert(
        "rhythm".to_string(),
        rhythm
            .as_ref()
            .cloned()
            .map(JsonValue::Array)
            .unwrap_or(JsonValue::Null),
    );
    out.insert(
        "customerRhythm".to_string(),
        customer_rhythm
            .as_ref()
            .cloned()
            .map(JsonValue::Array)
            .unwrap_or(JsonValue::Null),
    );
    out.insert("swing".to_string(), ji(profile_swing(ref_rhythm)));
    out.insert(
        "peakDay".to_string(),
        profile_peak_day(ref_rhythm)
            .map(js)
            .unwrap_or(JsonValue::Null),
    );
    out.insert("customers".to_string(), ji(customers));
    out.insert(
        "basket".to_string(),
        if customers != 0 {
            jf(py_round(revenue / (customers as f64), 2))
        } else {
            JsonValue::Null
        },
    );
    out.insert(
        "security".to_string(),
        ji(py_round_int(
            save.prop_f64(reg_obj, "securityLevelPercentage")
                .unwrap_or(0.0),
        )),
    );
    out.insert("lines".to_string(), JsonValue::Array(lines));
    out.insert("series".to_string(), JsonValue::Array(series));
    out.insert("daysOpen".to_string(), ji((day - creation_or_day).max(1)));
    out.insert("tradeDays".to_string(), ji(trading.len() as i64));
    JsonValue::Object(out)
}

pub fn chain_rhythm(save: &Save, buildings: &[u32], daily: &[JsonValue], day: i64) -> JsonValue {
    let mut customers: BTreeMap<i64, f64> = BTreeMap::new();
    for &b in buildings {
        for entry in save.prop_items(b, "orderHistory") {
            if entry.tag != TAG_OBJ {
                continue;
            }
            let dno = save.prop_i64(entry.payload, "dayNumber").unwrap_or(0);
            let tc = save
                .prop_f64(entry.payload, "totalCustomers")
                .unwrap_or(0.0);
            *customers.entry(dno).or_insert(0.0) += tc;
        }
    }

    let rev_pts: Vec<(i64, f64)> = daily
        .iter()
        .map(|d| {
            (
                d.get("day").and_then(|v| v.as_i64()).unwrap_or(0),
                d.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0),
            )
        })
        .collect();
    let prof_pts: Vec<(i64, f64)> = daily
        .iter()
        .filter_map(|d| {
            let p = d.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if p > 0.0 {
                Some((d.get("day").and_then(|v| v.as_i64()).unwrap_or(0), p))
            } else {
                None
            }
        })
        .collect();
    let cust_pts: Vec<(i64, f64)> = customers.into_iter().collect();

    let rev_prof = weekday_profile(&rev_pts, None, None);
    let prof_prof = weekday_profile(&prof_pts, None, None);
    let cust_prof = weekday_profile(&cust_pts, None, None);

    let reference = cust_prof.as_ref().or(rev_prof.as_ref());
    let mut by_name: HashMap<&str, JsonValue> = HashMap::new();
    if let Some(rows) = reference {
        for p in rows {
            if let Some(d) = p.get("day").and_then(|v| v.as_str()) {
                by_name.insert(d, p.get("index").cloned().unwrap_or(JsonValue::Null));
            }
        }
    }
    let today_name = weekday(day);
    let yesterday_name = weekday(day - 1);
    let mut today_m = Map::new();
    today_m.insert("day".to_string(), js(today_name));
    today_m.insert(
        "index".to_string(),
        by_name.get(today_name).cloned().unwrap_or(JsonValue::Null),
    );
    let mut yest_m = Map::new();
    yest_m.insert("day".to_string(), js(yesterday_name));
    yest_m.insert(
        "index".to_string(),
        by_name
            .get(yesterday_name)
            .cloned()
            .unwrap_or(JsonValue::Null),
    );

    let end = daily
        .last()
        .and_then(|d| d.get("day"))
        .and_then(|v| v.as_i64());
    let mut recent = Map::new();
    recent.insert("days".to_string(), ji(RHYTHM_RECENT_DAYS));
    recent.insert(
        "revenue".to_string(),
        weekday_profile(&rev_pts, Some(RHYTHM_RECENT_DAYS), end)
            .map(JsonValue::Array)
            .unwrap_or(JsonValue::Null),
    );
    recent.insert(
        "profit".to_string(),
        weekday_profile(&prof_pts, Some(RHYTHM_RECENT_DAYS), end)
            .map(JsonValue::Array)
            .unwrap_or(JsonValue::Null),
    );
    recent.insert(
        "customers".to_string(),
        weekday_profile(&cust_pts, Some(RHYTHM_RECENT_DAYS), end)
            .map(JsonValue::Array)
            .unwrap_or(JsonValue::Null),
    );

    let basis = if cust_prof.is_some() {
        "customers"
    } else {
        "revenue"
    };

    let mut out = Map::new();
    out.insert(
        "revenue".to_string(),
        rev_prof.map(JsonValue::Array).unwrap_or(JsonValue::Null),
    );
    out.insert(
        "profit".to_string(),
        prof_prof.map(JsonValue::Array).unwrap_or(JsonValue::Null),
    );
    out.insert(
        "customers".to_string(),
        cust_prof.map(JsonValue::Array).unwrap_or(JsonValue::Null),
    );
    out.insert("today".to_string(), JsonValue::Object(today_m));
    out.insert("yesterday".to_string(), JsonValue::Object(yest_m));
    out.insert("basis".to_string(), js(basis));
    out.insert("recent".to_string(), JsonValue::Object(recent));
    JsonValue::Object(out)
}

pub fn product_rhythm(save: &Save, buildings: &[u32]) -> HashMap<String, JsonValue> {
    let mut units: HashMap<String, BTreeMap<i64, f64>> = HashMap::new();
    for &b in buildings {
        for entry in save.prop_items(b, "orderHistory") {
            if entry.tag != TAG_OBJ {
                continue;
            }
            let dno = save.prop_i64(entry.payload, "dayNumber").unwrap_or(0);
            for sale in save.prop_items(entry.payload, "itemSales") {
                if sale.tag != TAG_OBJ {
                    continue;
                }
                let Some(iname) = save.prop_str(sale.payload, "itemName") else {
                    continue;
                };
                let amt = save.prop_f64(sale.payload, "amountSold").unwrap_or(0.0);
                *units
                    .entry(iname.to_string())
                    .or_default()
                    .entry(dno)
                    .or_insert(0.0) += amt;
            }
        }
    }

    let mut out = HashMap::new();
    for (item, by_day) in units {
        let pts: Vec<(i64, f64)> = by_day.into_iter().collect();
        if let Some(profile) = weekday_profile(&pts, None, None) {
            let peak = profile_peak_day(Some(&profile))
                .map(js)
                .unwrap_or(JsonValue::Null);
            let swing = profile_swing(Some(&profile));
            let weeks = profile_weeks(Some(&profile));
            let mut m = Map::new();
            m.insert("profile".to_string(), JsonValue::Array(profile));
            m.insert("peak".to_string(), peak);
            m.insert("swing".to_string(), ji(swing));
            m.insert("weeks".to_string(), ji(weeks));
            out.insert(item, JsonValue::Object(m));
        }
    }
    out
}

pub fn sites_gone(
    save: &Save,
    names: &Names,
    latest: &HashMap<(String, i64), u32>,
    current: &HashSet<(String, i64)>,
    residential: &HashSet<(String, i64)>,
) -> Vec<JsonValue> {
    let mut regs: HashMap<(String, i64), u32> = HashMap::new();
    for b_val in save.root_items("BuildingRegistrations") {
        if b_val.tag == TAG_OBJ
            && let Some(addr) = address_of(save, b_val.payload)
            && !addr.0.is_empty()
            && addr.1 != 0
        {
            regs.insert(addr, b_val.payload);
        }
    }
    let mut addrs: Vec<&(String, i64)> = latest
        .keys()
        .filter(|a| !current.contains(*a) && !residential.contains(*a))
        .collect();
    addrs.sort_by_key(|a| addr_in_order_key(a));

    let mut out = Vec::new();
    for addr in addrs {
        let profit = money(save.prop_f64(latest[addr], "TotalProfit").unwrap_or(0.0));
        if profit == 0.0 {
            continue;
        }
        let name = regs
            .get(addr)
            .and_then(|&r| save.prop_str(r, "BusinessName"))
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| names.addr(Some((addr.0.as_str(), addr.1))));
        let mut row = Map::new();
        row.insert("name".to_string(), js(name));
        row.insert("profit".to_string(), jf(profit));
        out.push(JsonValue::Object(row));
    }
    out
}

fn street_food_statement_for_day(save: &Save, summary_obj: u32, day: &JsonValue) -> JsonValue {
    let empty = Vec::new();
    let entries = day
        .get("byVehicle")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let mut wages: i64 = entries
        .iter()
        .map(|v| v.get("wagesCents").and_then(json_strict_int).unwrap_or(0))
        .sum();
    let mut parking: i64 = entries
        .iter()
        .map(|v| v.get("parkingCents").and_then(json_strict_int).unwrap_or(0))
        .sum();
    let raw_game_wages = save
        .prop_f64(summary_obj, "totalUnassignedStaffWages")
        .unwrap_or(0.0);
    let raw_game_parking = save.prop_f64(summary_obj, "parkingFees").unwrap_or(0.0);
    let game_wages = (raw_game_wages.abs() * 100.0).round_ties_even() as i64;
    let game_parking = (raw_game_parking.abs() * 100.0).round_ties_even() as i64;
    wages = if game_wages > 0 && wages <= game_wages + 5 {
        wages
    } else {
        0
    };
    parking = if game_parking > 0 && parking <= game_parking + 5 {
        parking
    } else {
        0
    };
    let revenue = day
        .get("revenueCents")
        .and_then(json_strict_int)
        .unwrap_or(0);
    let stock = day.get("costCents").and_then(json_strict_int).unwrap_or(0);
    let added = day
        .get("summaryCents")
        .and_then(json_strict_int)
        .unwrap_or(revenue - stock);
    let mut costs = day
        .get("licenceCents")
        .and_then(json_strict_int)
        .unwrap_or(0)
        + day
            .get("eventPlacesCents")
            .and_then(json_strict_int)
            .unwrap_or(0)
        + day
            .get("deliveryFeesCents")
            .and_then(json_strict_int)
            .unwrap_or(0);
    for v in entries {
        costs += v.get("permitCents").and_then(json_strict_int).unwrap_or(0)
            + v.get("commissaryRentCents")
                .and_then(json_strict_int)
                .unwrap_or(0)
            + v.get("overnightFineCents")
                .and_then(json_strict_int)
                .unwrap_or(0);
    }
    let to_money = |cents: i64| -> JsonValue {
        let f = (cents as f64) / 100.0;
        Number::from_f64(f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null)
    };
    let mut out = Map::new();
    out.insert("revenue".to_string(), to_money(revenue));
    out.insert("cogs".to_string(), to_money(stock));
    out.insert("wages".to_string(), to_money(wages));
    out.insert("parking".to_string(), to_money(parking));
    out.insert("otherCosts".to_string(), to_money(costs));
    out.insert(
        "adjustment".to_string(),
        to_money(added - (revenue - stock - costs)),
    );
    out.insert("profit".to_string(), to_money(added - wages - parking));
    JsonValue::Object(out)
}

fn daily_series_impl(
    save: &Save,
    summaries: &[u32],
    occupancy: Option<&EeRecords>,
    sf_days: &[JsonValue],
) -> Vec<JsonValue> {
    let mut sf_by_day: HashMap<i64, &JsonValue> = HashMap::new();
    for d in sf_days {
        if d.get("inSummary").and_then(|v| v.as_bool()) == Some(true)
            && let Some(day_num) = d.get("day").and_then(json_strict_int)
        {
            sf_by_day.entry(day_num).or_insert(d);
        }
    }

    let mut out = Vec::with_capacity(summaries.len());
    for &s in summaries {
        let mut revenue = 0.0;
        let mut cogs = 0.0;
        let mut wages = 0.0;
        let mut rent = 0.0;
        let mut marketing = 0.0;
        let mut theft = 0.0;
        let mut business_addresses: HashSet<Option<(String, i64)>> = HashSet::new();

        for st in save.prop_items(s, "businessIncomeStatements") {
            if st.tag != TAG_OBJ {
                continue;
            }
            let addr = save
                .get_prop_by_name(st.payload, "Address")
                .and_then(|v| save.address(v));
            business_addresses.insert(addr);
            revenue += save.prop_f64(st.payload, "TotalSales").unwrap_or(0.0);
            cogs += save.prop_f64(st.payload, "TotalResources").unwrap_or(0.0);
            wages += save.prop_f64(st.payload, "SalaryExpenses").unwrap_or(0.0);
            rent += save.prop_f64(st.payload, "RentExpenses").unwrap_or(0.0);
            marketing += save
                .prop_f64(st.payload, "MarketingExpenses")
                .unwrap_or(0.0);
            theft += save.prop_f64(st.payload, "Theft").unwrap_or(0.0);
        }

        let day_num = save.prop_i64(s, "dayNumber").unwrap_or(0);
        let mut rev_m = money(revenue);
        let mut cogs_m = money(cogs);
        let mut wages_m = money(wages);
        let mut parking_m = money(-save.prop_f64(s, "parkingFees").unwrap_or(0.0));

        let mut row = Map::new();
        row.insert("day".to_string(), ji(day_num));
        row.insert(
            "profit".to_string(),
            jf(money(save.prop_f64(s, "totalProfit").unwrap_or(0.0))),
        );
        row.insert(
            "business".to_string(),
            jf(money(
                save.prop_f64(s, "totalBusinessProfit").unwrap_or(0.0),
            )),
        );
        row.insert("revenue".to_string(), jf(rev_m));
        row.insert("cogs".to_string(), jf(cogs_m));
        row.insert("wages".to_string(), jf(wages_m));
        row.insert("rent".to_string(), jf(money(rent)));
        row.insert("marketing".to_string(), jf(money(marketing)));
        row.insert("theft".to_string(), jf(money(theft)));
        row.insert(
            "loans".to_string(),
            jf(money(-save.prop_f64(s, "totalLoanExpenses").unwrap_or(0.0))),
        );
        row.insert(
            "insurance".to_string(),
            jf(money(
                -save
                    .prop_f64(s, "totalHealthInsuranceExpenses")
                    .unwrap_or(0.0),
            )),
        );
        row.insert(
            "homes".to_string(),
            jf(money(
                save.prop_f64(s, "totalResidentialExpenses").unwrap_or(0.0),
            )),
        );
        row.insert("parking".to_string(), jf(parking_m));
        row.insert(
            "realEstate".to_string(),
            jf(money(save.prop_f64(s, "totalRealEstate").unwrap_or(0.0))),
        );
        row.insert(
            "salary".to_string(),
            jf(money(save.prop_f64(s, "salaryIncome").unwrap_or(0.0))),
        );

        let food = sf_by_day
            .get(&day_num)
            .map(|sf_day| street_food_statement_for_day(save, s, sf_day));

        if let Some(occ) = occupancy {
            let mut ordered: Vec<Option<(String, i64)>> = business_addresses.into_iter().collect();
            ordered.sort_by_key(|a| {
                (
                    a.is_none(),
                    a.as_ref()
                        .map(addr_in_order_key)
                        .unwrap_or_else(|| "None".to_string()),
                )
            });
            let mut ee_bill = 0.0;
            for addr_opt in ordered {
                if let Some(addr) = addr_opt
                    && let Some(comps) = occ.charges.get(&(addr, day_num))
                {
                    let mut site_sum = 0.0;
                    for &k in &EE_COMPONENTS {
                        if let Some(&v) = comps.get(k) {
                            site_sum += v;
                        }
                    }
                    ee_bill += site_sum;
                }
            }
            row.insert("economyExpansionBill".to_string(), jf(money(ee_bill)));
        }

        if let Some(food_val) = food {
            let f_rev = food_val
                .get("revenue")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let f_cogs = food_val.get("cogs").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let f_wages = food_val
                .get("wages")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let f_park = food_val
                .get("parking")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            rev_m = money(rev_m + f_rev);
            cogs_m = money(cogs_m + f_cogs);
            wages_m = money(wages_m + f_wages);
            parking_m = money(parking_m - f_park);
            row.insert("streetFood".to_string(), food_val);
            row.insert("revenue".to_string(), jf(rev_m));
            row.insert("cogs".to_string(), jf(cogs_m));
            row.insert("wages".to_string(), jf(wages_m));
            row.insert("parking".to_string(), jf(parking_m));
        }

        out.push(JsonValue::Object(row));
    }
    out
}

pub fn daily_series(save: &Save, summaries: &[u32]) -> Vec<JsonValue> {
    let occupancy = mods::ee_records(save);
    let sf_days = street_food::days(save);
    daily_series_impl(save, summaries, occupancy.as_ref(), &sf_days)
}

pub fn daily_series_with_rules(
    save: &Save,
    summaries: &[u32],
    mod_rules: &ModRules,
) -> Vec<JsonValue> {
    daily_series_impl(
        save,
        summaries,
        mod_rules.occupancy_records.as_ref(),
        &mod_rules.street_food_days_val,
    )
}

pub fn loans(save: &Save, names: &Names) -> Vec<JsonValue> {
    let mut rows: Vec<(f64, JsonValue)> = Vec::new();
    for l_val in save.root_items("Loans") {
        if l_val.tag != TAG_OBJ {
            continue;
        }
        let l = l_val.payload;
        let remaining = money(save.prop_f64(l, "remainingAmount").unwrap_or(0.0));
        let total = money(save.prop_f64(l, "totalAmount").unwrap_or(0.0));
        let bank = save
            .get_prop_by_name(l, "bankAddress")
            .and_then(|v| save.address(v));
        let repaid = if total != 0.0 {
            jf(py_round((1.0 - remaining / total) * 100.0, 1))
        } else {
            ji(0)
        };
        let mut row = Map::new();
        row.insert(
            "bank".to_string(),
            js(names.addr(bank.as_ref().map(|(s, n)| (s.as_str(), *n)))),
        );
        row.insert("key".to_string(), js(site_key(bank.as_ref())));
        row.insert("total".to_string(), jf(total));
        row.insert("remaining".to_string(), jf(remaining));
        row.insert("repaid".to_string(), repaid);
        row.insert(
            "dailyPayment".to_string(),
            jf(money(save.prop_f64(l, "dailyPayment").unwrap_or(0.0))),
        );
        row.insert(
            "dailyInterest".to_string(),
            jf(money(save.prop_f64(l, "dailyInterest").unwrap_or(0.0))),
        );
        rows.push((remaining, JsonValue::Object(row)));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    rows.into_iter().map(|(_, r)| r).collect()
}

pub fn products(product_businesses: &[JsonValue]) -> Vec<JsonValue> {
    struct ProdAgg {
        slug: String,
        item: String,
        revenue: f64,
        units: f64,
        week: i64,
        stock: i64,
        stores: i64,
    }

    let mut agg: Vec<ProdAgg> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for b in product_businesses {
        let Some(lines) = b.get("lines").and_then(|v| v.as_array()) else {
            continue;
        };
        for line in lines {
            let line_rev = line.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let line_units = line.get("units").and_then(|v| v.as_i64()).unwrap_or(0);
            if line_rev == 0.0 && line_units == 0 {
                continue;
            }
            let slug = line
                .get("slug")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let item = line
                .get("item")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let sold = line.get("_sold").and_then(|v| v.as_f64());
            let takings = line.get("_takings").and_then(|v| v.as_f64());
            let rate_or_spd = line
                .get("rate")
                .and_then(|v| v.as_f64())
                .unwrap_or_else(|| {
                    line.get("soldPerDay")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0)
                });
            let spw = line
                .get("soldPerWeek")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);

            let idx = if let Some(&i) = index.get(&slug) {
                i
            } else {
                let i = agg.len();
                index.insert(slug.clone(), i);
                agg.push(ProdAgg {
                    slug,
                    item: String::new(),
                    revenue: 0.0,
                    units: 0.0,
                    week: 0,
                    stock: 0,
                    stores: 0,
                });
                i
            };
            let rec = &mut agg[idx];
            rec.item = item;
            rec.revenue += takings.unwrap_or(line_rev);
            rec.units += sold.unwrap_or(rate_or_spd);
            rec.week += spw;
            rec.stock += line_units;
            if line_rev != 0.0 {
                rec.stores += 1;
            }
        }
    }

    let mut out: Vec<(f64, JsonValue)> = Vec::with_capacity(agg.len());
    for rec in agg {
        let price = if rec.units != 0.0 {
            jf(py_round(rec.revenue / rec.units, 2))
        } else {
            ji(0)
        };
        let rounded_rev = money(rec.revenue);
        let mut m = Map::new();
        m.insert("item".to_string(), js(rec.item));
        m.insert("slug".to_string(), js(rec.slug));
        m.insert("revenue".to_string(), jf(rounded_rev));
        m.insert("units".to_string(), ji(py_round_int(rec.units)));
        m.insert("week".to_string(), ji(rec.week));
        m.insert("stock".to_string(), ji(rec.stock));
        m.insert("stores".to_string(), ji(rec.stores));
        m.insert("price".to_string(), price);
        out.push((rounded_rev, JsonValue::Object(m)));
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|(_, v)| v).collect()
}

pub fn staff_summary(staff: &[JsonValue], businesses: &[JsonValue]) -> JsonValue {
    struct RoleSummary {
        role: String,
        count: i64,
        cost: f64,
        wage_unavailable: bool,
    }

    let mut roles: Vec<RoleSummary> = Vec::new();
    let mut role_idx: HashMap<String, usize> = HashMap::new();
    let daily_cost_sum = py_sum_f64(
        staff
            .iter()
            .map(|s| s.get("daily").and_then(|v| v.as_f64()).unwrap_or(0.0)),
    );
    let mut sat_sum = 0.0;
    let mut unhappy = 0i64;
    let mut absent = 0i64;
    let mut complaining = 0i64;
    let mut has_ordinary = false;
    let mut any_wage_unavail = false;

    for s in staff {
        let role = s
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let daily = s.get("daily").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let sat = s
            .get("satisfaction")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let w_unavail = json_truthy(s.get("wageUnavailable"));

        sat_sum += sat;
        if sat < 70.0 {
            unhappy += 1;
        }
        if json_truthy(s.get("absent")) {
            absent += 1;
        }
        if json_truthy(s.get("complaining")) {
            complaining += 1;
        }
        if s.get("wageBasis").and_then(|v| v.as_str()) == Some("ordinary-hourly") {
            has_ordinary = true;
        }
        if w_unavail {
            any_wage_unavail = true;
        }

        let idx = if let Some(&i) = role_idx.get(&role) {
            i
        } else {
            let i = roles.len();
            role_idx.insert(role.clone(), i);
            roles.push(RoleSummary {
                role,
                count: 0,
                cost: 0.0,
                wage_unavailable: false,
            });
            i
        };
        let entry = &mut roles[idx];
        entry.count += 1;
        entry.cost += daily;
        if w_unavail {
            entry.wage_unavailable = true;
        }
    }

    struct SiteSummary {
        key: String,
        site: String,
        count: i64,
    }

    let mut sites: Vec<SiteSummary> = Vec::new();
    let mut site_idx: HashMap<String, usize> = HashMap::new();
    for b in businesses {
        let key = b
            .get("key")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let name = b
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let count = b.get("staff").and_then(|v| v.as_i64()).unwrap_or(0);
        let idx = if let Some(&i) = site_idx.get(&key) {
            i
        } else {
            let i = sites.len();
            site_idx.insert(key.clone(), i);
            sites.push(SiteSummary {
                key,
                site: String::new(),
                count: 0,
            });
            i
        };
        sites[idx].count += count;
        sites[idx].site = name;
    }

    roles.sort_by_key(|a| std::cmp::Reverse(a.count));
    let roles_json: Vec<JsonValue> = roles
        .into_iter()
        .map(|r| {
            let mut m = Map::new();
            m.insert("role".to_string(), js(r.role));
            m.insert("count".to_string(), ji(r.count));
            m.insert("cost".to_string(), ji(py_round_int(r.cost)));
            if r.wage_unavailable {
                m.insert("wageUnavailable".to_string(), jb(true));
            }
            JsonValue::Object(m)
        })
        .collect();

    sites.retain(|s| s.count != 0);
    sites.sort_by_key(|a| std::cmp::Reverse(a.count));
    let sites_json: Vec<JsonValue> = sites
        .into_iter()
        .map(|s| {
            let mut m = Map::new();
            m.insert("site".to_string(), js(s.site));
            m.insert("key".to_string(), js(s.key));
            m.insert("count".to_string(), ji(s.count));
            JsonValue::Object(m)
        })
        .collect();

    let mut out = Map::new();
    out.insert("total".to_string(), ji(staff.len() as i64));
    out.insert(
        "dailyCost".to_string(),
        if staff.is_empty() {
            ji(0)
        } else {
            jf(daily_cost_sum)
        },
    );
    if has_ordinary {
        out.insert("wageBasis".to_string(), js("ordinary-hourly"));
    }
    if any_wage_unavail {
        out.insert("wageUnavailable".to_string(), jb(true));
    }
    out.insert(
        "avgSatisfaction".to_string(),
        if staff.is_empty() {
            ji(0)
        } else {
            jf(py_round(sat_sum / (staff.len() as f64), 1))
        },
    );
    out.insert("unhappy".to_string(), ji(unhappy));
    out.insert("absent".to_string(), ji(absent));
    out.insert("complaining".to_string(), ji(complaining));
    out.insert("roles".to_string(), JsonValue::Array(roles_json));
    out.insert("sites".to_string(), JsonValue::Array(sites_json));
    JsonValue::Object(out)
}

pub fn openable_types(names: &Names) -> Vec<String> {
    let mut found: BTreeSet<String> = BTreeSet::new();
    for key in names.locale.keys() {
        let Some(rest) = key.strip_prefix("help_") else {
            continue;
        };
        let Some(btype) = rest.strip_suffix("_content") else {
            continue;
        };
        let Some(tail) = btype.strip_prefix("ba:businesstype_") else {
            continue;
        };
        if !tail.is_empty()
            && tail
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            found.insert(btype.to_string());
        }
    }
    found.into_iter().collect()
}

pub fn owned_buildings(save: &Save, names: &Names) -> Vec<JsonValue> {
    let mut out = Vec::new();
    for entry in save.root_items("realEstate") {
        if entry.tag != TAG_OBJ {
            continue;
        }
        let Some(addr) = save
            .get_prop_by_name(entry.payload, "address")
            .and_then(|v| save.address(v))
        else {
            continue;
        };
        let purchase_day = save
            .prop_deref(entry.payload, "purchaseDay")
            .map(|v| save.value_to_json(v))
            .unwrap_or(JsonValue::Null);
        let purchase_price = save
            .prop_deref(entry.payload, "purchasePrice")
            .filter(|v| v.tag != TAG_NULL)
            .and_then(|v| save.value_as_f64(v))
            .map(|f| jf(money(f)))
            .unwrap_or(JsonValue::Null);
        let mut row = Map::new();
        row.insert("key".to_string(), js(site_key(Some(&addr))));
        row.insert(
            "address".to_string(),
            js(names.addr(Some((addr.0.as_str(), addr.1)))),
        );
        row.insert("purchaseDay".to_string(), purchase_day);
        row.insert("purchasePrice".to_string(), purchase_price);
        out.push(JsonValue::Object(row));
    }
    out
}

pub fn homes(
    buildings: &[u32],
    residential: &HashSet<(String, i64)>,
    names: &Names,
    save: &Save,
    mod_rules: &ModRules,
) -> Vec<JsonValue> {
    let mut out = Vec::new();
    for &b in buildings {
        let Some(addr) = address_of(save, b) else {
            continue;
        };
        if !residential.contains(&addr) {
            continue;
        }
        let row = mod_rules.buildings.get(&addr);
        let m_val = row
            .and_then(|r| r.get("m"))
            .filter(|v| json_truthy(Some(v)))
            .cloned()
            .unwrap_or(JsonValue::Null);
        let mut entry = Map::new();
        entry.insert("key".to_string(), js(site_key(Some(&addr))));
        entry.insert(
            "address".to_string(),
            js(format!(
                "{} {}",
                house_number_i64(addr.1),
                names.street(Some(&addr.0))
            )),
        );
        entry.insert(
            "rent".to_string(),
            jf(money(save.prop_f64(b, "RentPerDay").unwrap_or(0.0))),
        );
        entry.insert("m".to_string(), m_val);
        entry.insert(
            "hood".to_string(),
            hood_key(row).map(js).unwrap_or(JsonValue::Null),
        );
        out.push(JsonValue::Object(entry));
    }
    out
}

pub fn goals(
    save: &Save,
    names: &Names,
    businesses: &[JsonValue],
    mod_rules: &ModRules,
) -> JsonValue {
    let ach = save.root_obj("achievementsData");
    let diplomas = save.root_items("PlayerDiplomas");
    let rivals = save.root_items("specialRivalStates");
    let goals_done = save.root_items("completedPersonalGoals");

    let diplomas_done = diplomas
        .iter()
        .filter(|d| d.tag == TAG_OBJ && val_truthy_prop(save, d.payload, "completed"))
        .count() as i64;
    let rivals_defeated = rivals
        .iter()
        .filter(|r| r.tag == TAG_OBJ && val_truthy_prop(save, r.payload, "isDefeated"))
        .count() as i64;
    let types_run: HashSet<&str> = businesses
        .iter()
        .filter(|b| {
            matches!(
                b.get("status").and_then(|v| v.as_str()),
                Some("retail" | "office")
            )
        })
        .filter_map(|b| b.get("typeSlug").and_then(|v| v.as_str()))
        .collect();

    let mut out = Map::new();
    out.insert("completed".to_string(), ji(goals_done.len() as i64));
    out.insert("diplomas".to_string(), ji(diplomas_done));
    out.insert("diplomasTotal".to_string(), ji(diplomas.len() as i64));
    out.insert("rivalsDefeated".to_string(), ji(rivals_defeated));
    out.insert("rivalsTotal".to_string(), ji(rivals.len() as i64));
    out.insert(
        "goodsProduced".to_string(),
        prop_json_or_zero(save, ach, "goodsProducedInFactories"),
    );
    out.insert(
        "taxesPaid".to_string(),
        jf(money(
            ach.and_then(|a| save.prop_f64(a, "taxesPaid"))
                .unwrap_or(0.0),
        )),
    );
    out.insert("typesRun".to_string(), ji(types_run.len() as i64));
    out.insert(
        "typesTotal".to_string(),
        ji(openable_types(names).len() as i64),
    );
    out.insert(
        "buildingsOwned".to_string(),
        ji(save.root_items("realEstate").len() as i64),
    );
    out.insert(
        "buildingsTotal".to_string(),
        ji(mod_rules.buildings.len() as i64),
    );
    out.insert("goalsDone".to_string(), ji(goals_done.len() as i64));
    out.insert("goalsTotal".to_string(), JsonValue::Null);
    JsonValue::Object(out)
}
