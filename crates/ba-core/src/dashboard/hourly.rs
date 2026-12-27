use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::economy;
use crate::msg::{MsgVal, WEEKDAYS, json_text, msg_p, msg_s, tok};
use crate::save::arena::{
    Save, TAG_BOOL, TAG_F32, TAG_F64, TAG_I32, TAG_I64, TAG_NULL, TAG_OBJ, TAG_STR, Value,
};
use crate::save::names::Names;
use crate::street_food;

use super::data::{ModRules, StaticData};
use super::util::{
    CLEANING_SKILL, EMPTY_TYPE, OFFICE_POST_RATE, OVERHEAD_TYPES, SERVICE_SKILL, SIZING_MODES,
    STATION_SHIFT, address_of, cleanliness, door_caps, item_instances, items_by_name, jb, jf, ji,
    js, money, open_hours, py_round, py_round_int, requirement_roles, site_key, site_key_ref,
    size_cap, station_groups, station_roles,
};

pub const ALL_DAY_OPEN: [[[i64; 2]; 1]; 7] = [[[0, 24]]; 7];
pub const HOUR_WEEKS_THIN: i64 = 2;
pub const AT_CAP: f64 = 0.95;
pub const IDLE_RATIO: f64 = 2.0;
pub const IDLE_RUN: usize = 3;
pub const IDLE_STAFF: i64 = 2;
pub const PHRASE_SHAPES: usize = 2;
pub const UNSTAFFED_MIN_HOURS: i64 = 8;
pub const IDLE_PARTS: usize = 2;
pub const DISPLAY_ITEMS: [&str; 1] = ["ba:itemname_industrialcoffeemachine"];

pub type HireMap = HashMap<(String, usize, String), JsonValue>;
pub type ServiceWages = HashMap<String, HashMap<Option<String>, f64>>;

const SHOP_SKILLS: &[&str] = &[
    "ba:skill_customerservice",
    "ba:skill_securityguard",
    CLEANING_SKILL,
];

const FACTORY_TYPES: [&str; 3] = [
    "ba:businesstype_factory",
    "ba:businesstype_foodfactory",
    "ba:businesstype_electronicsfactory",
];

#[derive(Clone, Copy)]
enum DemandSetting {
    Schedule,
    Items(&'static [&'static str]),
    Threshold(i64),
}

const JOB_DEMANDS: &[(&str, &str, DemandSetting)] = &[
    (
        "ba:jobdemand_bronzehealthinsurance",
        "insurance",
        DemandSetting::Threshold(0),
    ),
    (
        "ba:jobdemand_cleanworkplace",
        "clean",
        DemandSetting::Threshold(80),
    ),
    (
        "ba:jobdemand_coffeemachine",
        "building",
        DemandSetting::Items(&["cheapcoffeemachine", "industrialcoffeemachine"]),
    ),
    ("ba:jobdemand_fivedaysweek", "days", DemandSetting::Schedule),
    ("ba:jobdemand_fourdaysweek", "days", DemandSetting::Schedule),
    (
        "ba:jobdemand_freeweekends",
        "daysoff",
        DemandSetting::Schedule,
    ),
    ("ba:jobdemand_fulltime", "hours", DemandSetting::Schedule),
    (
        "ba:jobdemand_goldhealthinsurance",
        "insurance",
        DemandSetting::Threshold(2),
    ),
    (
        "ba:jobdemand_hascalculator",
        "desk",
        DemandSetting::Items(&["calculator"]),
    ),
    (
        "ba:jobdemand_hascomputermonitor",
        "desk",
        DemandSetting::Items(&["computermonitor"]),
    ),
    (
        "ba:jobdemand_hasdeskcalendar",
        "desk",
        DemandSetting::Items(&["deskcalendar"]),
    ),
    (
        "ba:jobdemand_hasdeskglobe",
        "desk",
        DemandSetting::Items(&["deskglobe"]),
    ),
    (
        "ba:jobdemand_hasgraphictablet",
        "desk",
        DemandSetting::Items(&["graphictablet", "graphictabletwithscreen"]),
    ),
    (
        "ba:jobdemand_hasgraphictabletwithscreen",
        "desk",
        DemandSetting::Items(&["graphictabletwithscreen"]),
    ),
    (
        "ba:jobdemand_hasmousepad",
        "desk",
        DemandSetting::Items(&["mousepad"]),
    ),
    (
        "ba:jobdemand_hasofficephone",
        "desk",
        DemandSetting::Items(&["officephone"]),
    ),
    (
        "ba:jobdemand_hasphone",
        "desk",
        DemandSetting::Items(&["officephone", "classicphone"]),
    ),
    (
        "ba:jobdemand_hasprinter",
        "building",
        DemandSetting::Items(&["printer", "printertable"]),
    ),
    (
        "ba:jobdemand_largemeetingtable",
        "building",
        DemandSetting::Items(&["largemeetingtable"]),
    ),
    (
        "ba:jobdemand_noafternoons",
        "noshift",
        DemandSetting::Schedule,
    ),
    (
        "ba:jobdemand_nocleaning",
        "nocleaning",
        DemandSetting::Schedule,
    ),
    (
        "ba:jobdemand_noevenings",
        "noshift",
        DemandSetting::Schedule,
    ),
    (
        "ba:jobdemand_nomornings",
        "noshift",
        DemandSetting::Schedule,
    ),
    ("ba:jobdemand_nonights", "noshift", DemandSetting::Schedule),
    ("ba:jobdemand_parttime", "hours", DemandSetting::Schedule),
    (
        "ba:jobdemand_peacefulworkenvironment",
        "happiness",
        DemandSetting::Threshold(50),
    ),
    (
        "ba:jobdemand_seatedatmultipurposechair",
        "desk",
        DemandSetting::Items(&["multipurposechair", "officechair2", "eameschair"]),
    ),
    (
        "ba:jobdemand_seatedatofficechair",
        "desk",
        DemandSetting::Items(&[
            "officechair",
            "multipurposechair",
            "officechair2",
            "eameschair",
        ]),
    ),
    (
        "ba:jobdemand_seatedatofficechair2",
        "desk",
        DemandSetting::Items(&["officechair2", "eameschair"]),
    ),
    (
        "ba:jobdemand_seatedatofficedesk1",
        "desk",
        DemandSetting::Items(&["officedesk1", "officedesk2left", "officedesk2right"]),
    ),
    (
        "ba:jobdemand_seatedatofficedesk2",
        "desk",
        DemandSetting::Items(&["officedesk2left", "officedesk2right"]),
    ),
    (
        "ba:jobdemand_silverhealthinsurance",
        "insurance",
        DemandSetting::Threshold(1),
    ),
    (
        "ba:jobdemand_sofa",
        "building",
        DemandSetting::Items(&[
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
    ),
    (
        "ba:jobdemand_standardfridge",
        "building",
        DemandSetting::Items(&["standardfridge", "luxuryfridge"]),
    ),
    (
        "ba:jobdemand_watercooler",
        "building",
        DemandSetting::Items(&["watercooler", "waterfountain"]),
    ),
];

pub fn demand_scope(kind: &str) -> Option<&'static str> {
    match kind {
        "hours" | "days" | "daysoff" | "noshift" | "nocleaning" => Some("schedule"),
        "desk" => Some("station"),
        "building" | "clean" => Some("site"),
        "insurance" | "happiness" => Some("company"),
        _ => None,
    }
}

pub fn assign_skills(type_slug: &str) -> Option<&'static [&'static str]> {
    match type_slug {
        "ba:businesstype_bookstore"
        | "ba:businesstype_clothingstore"
        | "ba:businesstype_electronicsstore"
        | "ba:businesstype_florist"
        | "ba:businesstype_fruitandvegetablestore"
        | "ba:businesstype_giftshop"
        | "ba:businesstype_jewelrystore"
        | "ba:businesstype_liquorstore"
        | "ba:businesstype_supermarket" => Some(SHOP_SKILLS),
        "ba:businesstype_coffeeshop" | "ba:businesstype_fastfoodrestaurant" => {
            Some(&["ba:skill_customerservice", CLEANING_SKILL])
        }
        "ba:businesstype_gym" => Some(&[
            "ba:skill_gymtrainer",
            "ba:skill_securityguard",
            CLEANING_SKILL,
        ]),
        "ba:businesstype_hairdresser" => Some(&[
            "ba:skill_hairstylist",
            "ba:skill_customerservice",
            "ba:skill_securityguard",
            CLEANING_SKILL,
        ]),
        "ba:businesstype_nightclub" => {
            Some(&["ba:skill_dj", "ba:skill_customerservice", CLEANING_SKILL])
        }
        "ba:businesstype_cinema" => Some(&[
            "ba:skill_projectionist",
            "ba:skill_customerservice",
            CLEANING_SKILL,
        ]),
        "ba:businesstype_theater" => Some(&[
            "ba:skill_actor",
            "ba:skill_stagecrew",
            "ba:skill_customerservice",
            CLEANING_SKILL,
        ]),
        "ba:businesstype_eventplanningagency" => Some(&["ba:skill_eventplanner", CLEANING_SKILL]),
        "ba:businesstype_graphicdesigner" => Some(&["ba:skill_graphicdesigner", CLEANING_SKILL]),
        "ba:businesstype_lawfirm" => Some(&["ba:skill_lawyer", CLEANING_SKILL]),
        "ba:businesstype_travelagency" => Some(&["ba:skill_travelagent", CLEANING_SKILL]),
        "ba:businesstype_webdevelopmentagency" => Some(&["ba:skill_programmer", CLEANING_SKILL]),
        "ba:businesstype_headquarters" => Some(&[
            "ba:skill_purchasingagent",
            "ba:skill_logisticsmanager",
            "ba:skill_hrmanager",
            "ba:skill_headhunter",
            "ba:skill_pricingmanager",
            CLEANING_SKILL,
        ]),
        "ba:businesstype_warehouse" => Some(&["ba:skill_deliverydriver"]),
        "ba:businesstype_factory" => Some(&["ba:skill_deliverydriver", "ba:skill_factoryworker"]),
        _ => None,
    }
}

pub fn business_kind(business: &JsonValue) -> Option<&'static str> {
    let slug = business.get("typeSlug").and_then(|v| v.as_str());
    let status = business.get("status").and_then(|v| v.as_str());
    if status == Some("vacant") || slug == Some(EMPTY_TYPE) {
        return None;
    }
    if status == Some("retail") {
        return Some("shop");
    }
    if status == Some("office") {
        return Some("office");
    }
    if let Some(s) = slug {
        if FACTORY_TYPES.contains(&s) {
            return Some("factory");
        }
        if s == "ba:businesstype_headquarters" {
            return Some("hq");
        }
        if OVERHEAD_TYPES.contains(&s) {
            return Some("warehouse");
        }
    }
    None
}

pub fn works_in(facts: &JsonValue, kind: &str) -> bool {
    if kind.is_empty() {
        return true;
    }
    let only_ok = match facts.get("o").and_then(|v| v.as_array()) {
        None => true,
        Some(arr) if arr.is_empty() => true,
        Some(arr) => arr.iter().any(|v| v.as_str() == Some(kind)),
    };
    let not_blocked = match facts.get("no").and_then(|v| v.as_array()) {
        None => true,
        Some(arr) => !arr.iter().any(|v| v.as_str() == Some(kind)),
    };
    only_ok && not_blocked
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum IdKey {
    Str(String),
    Int(i64),
    Null,
}

impl IdKey {
    fn from_save_prop(save: &Save, obj_id: u32, name: &str) -> Self {
        let Some(v) = save.prop_deref(obj_id, name) else {
            return IdKey::Null;
        };
        match v.tag {
            TAG_STR => save
                .value_as_str(v)
                .map(|s| IdKey::Str(s.to_string()))
                .unwrap_or(IdKey::Null),
            TAG_I32 | TAG_I64 => save.value_as_i64(v).map(IdKey::Int).unwrap_or(IdKey::Null),
            _ => IdKey::Null,
        }
    }

    fn from_save_prop_non_null(save: &Save, obj_id: u32, name: &str) -> Option<Self> {
        match Self::from_save_prop(save, obj_id, name) {
            IdKey::Null => None,
            other => Some(other),
        }
    }

    fn from_json(v: &JsonValue) -> Self {
        match v {
            JsonValue::String(s) => IdKey::Str(s.clone()),
            JsonValue::Number(n) => match n.as_i64() {
                Some(i) => IdKey::Int(i),
                None => IdKey::Str(n.to_string()),
            },
            JsonValue::Null => IdKey::Null,
            other => IdKey::Str(other.to_string()),
        }
    }

    fn from_json_non_null(v: &JsonValue) -> Option<Self> {
        match Self::from_json(v) {
            IdKey::Null => None,
            other => Some(other),
        }
    }

    fn is_null(&self) -> bool {
        matches!(self, IdKey::Null)
    }

    fn is_truthy(&self) -> bool {
        match self {
            IdKey::Str(s) => !s.is_empty(),
            IdKey::Int(i) => *i != 0,
            IdKey::Null => false,
        }
    }

    fn py_str(&self) -> String {
        match self {
            IdKey::Str(s) => s.clone(),
            IdKey::Int(i) => i.to_string(),
            IdKey::Null => "None".to_string(),
        }
    }

    fn to_json(&self) -> JsonValue {
        match self {
            IdKey::Str(s) => js(s),
            IdKey::Int(i) => ji(*i),
            IdKey::Null => JsonValue::Null,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            IdKey::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

fn cmp_id_in_order(a: &IdKey, b: &IdKey) -> Ordering {
    a.is_null()
        .cmp(&b.is_null())
        .then_with(|| a.py_str().cmp(&b.py_str()))
}

fn cmp_opt_in_order(a: &Option<String>, b: &Option<String>) -> Ordering {
    a.is_none().cmp(&b.is_none()).then_with(|| {
        a.as_deref()
            .unwrap_or("None")
            .cmp(b.as_deref().unwrap_or("None"))
    })
}

fn json_truthy(v: Option<&JsonValue>) -> bool {
    match v {
        None | Some(JsonValue::Null) => false,
        Some(JsonValue::Bool(b)) => *b,
        Some(JsonValue::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(JsonValue::Array(a)) => !a.is_empty(),
        Some(JsonValue::Object(m)) => !m.is_empty(),
    }
}

fn save_val_truthy(save: &Save, v: Value) -> bool {
    match v.tag {
        TAG_NULL => false,
        TAG_BOOL => v.payload != 0,
        TAG_I32 => (v.payload as i32) != 0,
        TAG_I64 => save.big_ints[v.payload as usize] != 0,
        TAG_F32 => f32::from_bits(v.payload) != 0.0,
        TAG_F64 => save.f64s[v.payload as usize] != 0.0,
        TAG_STR => !save.get_str_bytes(v.payload).is_empty(),
        TAG_OBJ => {
            let obj = save.objects[v.payload as usize];
            save.obj_prop_len(v.payload, obj) > 0
                || obj.has_items()
                || obj.has_vals()
                || obj.has_ref_id()
                || save.obj_type_id(v.payload, obj).is_some()
        }
        _ => true,
    }
}

fn prop_i64_or_f64(save: &Save, obj_id: u32, name: &str) -> i64 {
    if let Some(i) = save.prop_i64(obj_id, name) {
        return i;
    }
    if let Some(f) = save.prop_f64(obj_id, name) {
        return f as i64;
    }
    0
}

fn extract_addr_key(val: Option<&JsonValue>) -> Option<String> {
    let v = val?;
    match v {
        JsonValue::Array(arr) if arr.len() == 2 => {
            let st = arr[0].as_str()?;
            let num = arr[1].as_i64()?;
            Some(site_key_ref(st, num))
        }
        JsonValue::Object(m) => {
            let st = m
                .get("street")
                .or_else(|| m.get("streetName"))
                .and_then(|x| x.as_str())?;
            let num = m
                .get("number")
                .or_else(|| m.get("streetNumber"))
                .and_then(|x| x.as_i64())?;
            Some(site_key_ref(st, num))
        }
        JsonValue::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

pub fn take_hires(rows: &mut [JsonValue], kind: &str, out: &mut HireMap) {
    for (i, row) in rows.iter_mut().enumerate() {
        let Some(map) = row.as_object_mut() else {
            continue;
        };
        if let Some(h) = map.shift_remove("_hire") {
            out.insert((kind.to_string(), i, "root".to_string()), h);
        }
        for part in ["fullCover", "openCover"] {
            if let Some(pm) = map.get_mut(part).and_then(|v| v.as_object_mut())
                && let Some(h) = pm.shift_remove("_hire")
            {
                out.insert((kind.to_string(), i, part.to_string()), h);
            }
        }
    }
}

pub fn serves(status: Option<&str>, skills: Option<&[String]>, needed: Option<&str>) -> bool {
    let held = skills.unwrap_or(&[]);
    if status == Some("office") {
        let top = held.first().map(|s| s.as_str()).filter(|s| !s.is_empty());
        return top.is_some_and(|t| t != CLEANING_SKILL);
    }
    match needed {
        Some(n) => held.iter().any(|s| s == n),
        None => false,
    }
}

pub fn service_wages(staff: &[JsonValue], statuses: &HashMap<String, String>) -> ServiceWages {
    let mut wages: ServiceWages = HashMap::new();
    let mut unknown: HashSet<(String, Option<String>)> = HashSet::new();
    for person in staff {
        let Some(key) = extract_addr_key(person.get("addr")) else {
            continue;
        };
        let mut skill = person
            .get("skill")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        if statuses.get(&key).map(|s| s.as_str()) == Some("office") {
            if skill
                .as_deref()
                .is_none_or(|s| s.is_empty() || s == CLEANING_SKILL)
            {
                continue;
            }
            skill = None;
        }
        if json_truthy(person.get("wageUnavailable")) {
            unknown.insert((key, skill));
            continue;
        }
        let wage = person.get("wage").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let entry = wages.entry(key).or_default().entry(skill).or_insert(0.0);
        if wage > *entry {
            *entry = wage;
        }
    }
    let mut out: ServiceWages = HashMap::with_capacity(wages.len());
    for (key, values) in wages {
        let filtered: HashMap<Option<String>, f64> = values
            .into_iter()
            .filter(|(skill, _)| !unknown.contains(&(key.clone(), skill.clone())))
            .collect();
        out.insert(key, filtered);
    }
    out
}

fn cinema_capacity(
    save: &Save,
    static_data: &StaticData,
    building: u32,
    caps: &HashMap<String, BTreeMap<String, i64>>,
    mod_rules: &ModRules,
) -> Option<JsonValue> {
    if save.prop_str(building, "businessTypeName") != Some("ba:businesstype_cinema") {
        return None;
    }
    let addr = address_of(save, building)?;
    let row = mod_rules.buildings.get(&addr)?;
    if row.get("t").and_then(|v| v.as_str()) != Some("cinema") {
        return None;
    }
    let ceiling = size_cap(row, caps)?;
    let current = prop_i64_or_f64(save, building, "customerCapacity");
    if ceiling <= 0 || current <= 0 || current >= ceiling {
        return None;
    }
    let items = item_instances(save, building);
    let mut counts: HashMap<String, i64> = HashMap::new();
    for &item in &items {
        if let Some(name) = save.prop_str(item, "itemName") {
            *counts.entry(name.to_string()).or_insert(0) += 1;
        }
    }
    let furniture = static_data
        .store_rules
        .get("furniture")
        .and_then(|v| v.as_object());
    let groups: [(&str, &str); 4] = [
        ("kiosk", "ba:itemname_ticketkiosk"),
        ("screen", "ba:itemname_screencinema"),
        ("projection", "ba:itemname_boothprojection"),
        ("concessions", "ba:itemname_concessionsstandregister"),
    ];
    let requirements = static_data
        .store_rules
        .get("types")
        .and_then(|t| t.get("ba:businesstype_cinema"))
        .and_then(|t| t.get("rq"))
        .and_then(|r| r.as_array());
    let mut required: HashSet<String> = HashSet::new();
    if let Some(reqs) = requirements {
        for req in reqs {
            if let Some(arr) = req.get("i").and_then(|v| v.as_array()) {
                for iv in arr {
                    if let Some(slug) = iv.as_str()
                        && furniture
                            .and_then(|f| f.get(slug))
                            .and_then(|f| f.get("c"))
                            .and_then(|c| c.as_i64())
                            .unwrap_or(0)
                            != 0
                    {
                        required.insert(slug.to_string());
                    }
                }
            }
        }
    }
    let group_slugs: HashSet<String> = groups.iter().map(|(_, s)| (*s).to_string()).collect();
    if required != group_slugs {
        return None;
    }
    let mut by_id: HashMap<IdKey, u32> = HashMap::new();
    for &item in &items {
        if let Some(id) = IdKey::from_save_prop_non_null(save, item, "id") {
            by_id.insert(id, item);
        }
    }
    for &item in &items {
        let Some(name) = save.prop_str(item, "itemName") else {
            continue;
        };
        if !required.contains(name) {
            continue;
        }
        let Some(facts) = furniture.and_then(|f| f.get(name)) else {
            continue;
        };
        let parent_name = IdKey::from_save_prop_non_null(save, item, "parentId")
            .and_then(|pid| by_id.get(&pid).copied())
            .and_then(|pobj| save.prop_str(pobj, "itemName"));
        if let Some(m_arr) = facts.get("m").and_then(|v| v.as_array()) {
            for group in m_arr {
                let matched = match (parent_name, group.as_array()) {
                    (Some(pn), Some(ga)) => ga.iter().any(|x| x.as_str() == Some(pn)),
                    _ => false,
                };
                if !matched {
                    return None;
                }
            }
        }
    }
    let available: HashSet<String> = save
        .prop_items(building, "cachedAvailableProducts")
        .into_iter()
        .filter_map(|v| save.value_as_str(v).map(str::to_string))
        .collect();
    let mut displays: HashMap<String, i64> = HashMap::new();
    for &item in &items {
        let Some(name) = save.prop_str(item, "itemName") else {
            continue;
        };
        if required.contains(name) {
            continue;
        }
        let Some(facts) = furniture.and_then(|f| f.get(name)) else {
            continue;
        };
        let has_shelf = facts
            .get("x")
            .and_then(|v| v.as_array())
            .is_some_and(|a| a.iter().any(|s| s.as_str() == Some("shelf")));
        if !has_shelf {
            continue;
        }
        let cargo = save.prop_items(item, "cargoInstances");
        let product = if cargo.len() == 1 && cargo[0].tag == TAG_OBJ {
            save.prop_str(cargo[0].payload, "itemName")
        } else {
            None
        };
        let cap = facts.get("c").and_then(|v| v.as_i64()).unwrap_or(0);
        if let Some(prod) = product
            && available.contains(prod)
            && cap != 0
        {
            *displays.entry(prod.to_string()).or_insert(0) += cap;
        }
    }
    if displays.values().any(|&cap| cap <= current) {
        return None;
    }
    let capacities: Vec<(&str, i64)> = groups
        .iter()
        .map(|&(key, slug)| {
            let count = counts.get(slug).copied().unwrap_or(0);
            let unit = furniture
                .and_then(|f| f.get(slug))
                .and_then(|f| f.get("c"))
                .and_then(|c| c.as_i64())
                .unwrap_or(0);
            (key, count * unit)
        })
        .collect();
    if capacities.iter().any(|&(_, cap)| cap == 0) {
        return None;
    }
    let min_cap = capacities.iter().map(|&(_, cap)| cap).min()?;
    if min_cap != current {
        return None;
    }
    let limits: Vec<JsonValue> = capacities
        .into_iter()
        .filter(|&(_, cap)| cap == current)
        .map(|(key, _)| js(key))
        .collect();
    let mut out = Map::new();
    out.insert("building".to_string(), ji(ceiling));
    out.insert("limits".to_string(), JsonValue::Array(limits));
    Some(JsonValue::Object(out))
}

#[allow(clippy::too_many_arguments)]
pub fn hourly(
    save: &Save,
    static_data: &StaticData,
    buildings: &[u32],
    businesses: &[JsonValue],
    stations: &HashMap<String, (String, i64)>,
    office_posts: &HashSet<String>,
    crew_skill: &HashMap<String, Vec<String>>,
    names: &Names,
    mod_rules: &ModRules,
) -> Vec<JsonValue> {
    let mut by_key: HashMap<&str, &JsonValue> = HashMap::with_capacity(businesses.len());
    for b in businesses {
        if let Some(k) = b.get("key").and_then(|v| v.as_str()) {
            by_key.insert(k, b);
        }
    }
    let role_of = station_roles(stations, Some(names));
    let caps = door_caps(names);
    let furniture = static_data.store_rules.get("furniture");
    let empty_obj = JsonValue::Object(Map::new());
    let mut out = Vec::new();

    for &b in buildings {
        let Some(addr) = address_of(save, b) else {
            continue;
        };
        let key = site_key(Some(&addr));
        let Some(&business) = by_key.get(key.as_str()) else {
            continue;
        };
        let status = business
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if status != "retail" && status != "office" {
            continue;
        }
        let office = status == "office";
        let posts: HashMap<&str, (Option<&str>, i64)> = if office {
            office_posts
                .iter()
                .map(|slug| (slug.as_str(), (None, OFFICE_POST_RATE)))
                .collect()
        } else {
            stations
                .iter()
                .map(|(slug, (skill, rate))| (slug.as_str(), (Some(skill.as_str()), *rate)))
                .collect()
        };

        let mut seen: Vec<Vec<Vec<f64>>> = vec![vec![Vec::new(); 24]; 7];
        for entry in save.prop_items(b, "orderHistory") {
            if entry.tag != TAG_OBJ {
                continue;
            }
            let Some(day_num) = save.prop_i64(entry.payload, "dayNumber") else {
                continue;
            };
            let wd = day_num.rem_euclid(7) as usize;
            for report in save.prop_items(entry.payload, "hourReports") {
                if report.tag != TAG_OBJ {
                    continue;
                }
                if let Some(hour) = save.prop_i64(report.payload, "hour")
                    && (0..24).contains(&hour)
                {
                    let cust = save.prop_f64(report.payload, "customers").unwrap_or(0.0);
                    seen[wd][hour as usize].push(cust);
                }
            }
        }
        let weeks: Vec<i64> = seen
            .iter()
            .map(|row| row.iter().map(|h| h.len() as i64).max().unwrap_or(0))
            .collect();
        let mut customers_num: Vec<Vec<Option<f64>>> = Vec::with_capacity(7);
        let mut customers_json: Vec<JsonValue> = Vec::with_capacity(7);
        let mut peak_val: Option<f64> = None;
        for row in &seen {
            let mut r_num = Vec::with_capacity(24);
            let mut r_json = Vec::with_capacity(24);
            for h in row {
                if h.is_empty() {
                    r_num.push(None);
                    r_json.push(JsonValue::Null);
                } else {
                    let avg = py_round(h.iter().sum::<f64>() / (h.len() as f64), 1);
                    let avg = if avg == 0.0 { 0.0 } else { avg };
                    peak_val = Some(match peak_val {
                        Some(p) if p >= avg => p,
                        _ => avg,
                    });
                    r_num.push(Some(avg));
                    r_json.push(jf(avg));
                }
            }
            customers_num.push(r_num);
            customers_json.push(JsonValue::Array(r_json));
        }

        let type_slug = business.get("typeSlug").and_then(|v| v.as_str());
        let kind = type_slug
            .unwrap_or("")
            .strip_prefix("ba:businesstype_")
            .unwrap_or(type_slug.unwrap_or(""));
        let accepts = if office {
            None
        } else {
            type_slug.and_then(assign_skills)
        };
        let venue_roles = if office {
            HashMap::new()
        } else {
            requirement_roles(type_slug, stations, &static_data.store_rules)
        };

        let mut stray: HashMap<String, i64> = HashMap::new();
        let mut here: HashMap<IdKey, (Option<String>, i64)> = HashMap::new();
        let mut labels: HashMap<IdKey, String> = HashMap::new();
        let mut slugs: HashMap<IdKey, String> = HashMap::new();
        let mut keys: HashMap<IdKey, Option<String>> = HashMap::new();

        for item_obj in item_instances(save, b) {
            let Some(item_name) = save.prop_str(item_obj, "itemName") else {
                continue;
            };
            let Some(&(post_skill, post_rate)) = posts.get(item_name) else {
                continue;
            };
            let facts = furniture
                .and_then(|f| f.get(item_name))
                .unwrap_or(&empty_obj);
            if !works_in(facts, kind) {
                continue;
            }
            if let Some(acc) = accepts
                && !post_skill.is_some_and(|s| acc.contains(&s))
            {
                *stray.entry(item_name.to_string()).or_insert(0) += 1;
                continue;
            }
            if !venue_roles.is_empty() && !venue_roles.contains_key(item_name) {
                continue;
            }
            let post_id = IdKey::from_save_prop(save, item_obj, "id");
            let rk = if office {
                None
            } else {
                venue_roles
                    .get(item_name)
                    .cloned()
                    .or_else(|| role_of.get(item_name).cloned())
                    .or_else(|| post_skill.map(str::to_string))
            };
            here.insert(post_id.clone(), (post_skill.map(str::to_string), post_rate));
            slugs.insert(post_id.clone(), item_name.to_string());
            labels.insert(post_id.clone(), names.label(Some(item_name), ""));
            keys.insert(post_id, rk);
        }

        let mut by_role: HashMap<Option<String>, HashMap<IdKey, i64>> = HashMap::new();
        let mut skill_of: HashMap<Option<String>, Option<String>> = HashMap::new();
        for (post, (skill, rate)) in &here {
            let rk = keys[post].clone();
            by_role
                .entry(rk.clone())
                .or_default()
                .insert(post.clone(), *rate);
            skill_of.insert(rk, skill.clone());
        }

        let mut role_keys: Vec<Option<String>> = by_role.keys().cloned().collect();
        role_keys.sort_by(cmp_opt_in_order);

        struct RoleState {
            key: Option<String>,
            skill: Option<String>,
            label: Option<String>,
            station: String,
            station_key: String,
            counters: i64,
            station_count: usize,
            staffed: [[i64; 24]; 7],
            on_shift: [[i64; 24]; 7],
            posts: [[i64; 24]; 7],
            noun: Option<String>,
            one: String,
            many: String,
            shared: bool,
        }

        let mut roles: Vec<RoleState> = Vec::with_capacity(role_keys.len());
        for role_key in role_keys {
            let skill = skill_of.get(&role_key).cloned().flatten();
            let posts_map = &by_role[&role_key];
            let mut rates: HashMap<String, i64> = HashMap::new();
            for (post, &rate) in posts_map {
                let lbl = &labels[post];
                let cur = rates.entry(lbl.clone()).or_insert(0);
                if rate > *cur {
                    *cur = rate;
                }
            }
            let mut rate_labels: Vec<String> = rates.keys().cloned().collect();
            rate_labels.sort();
            let mut biggest = rate_labels[0].clone();
            let mut biggest_rate = rates[&biggest];
            for lbl in &rate_labels[1..] {
                let r = rates[lbl];
                if r > biggest_rate {
                    biggest_rate = r;
                    biggest = lbl.clone();
                }
            }
            let station_key = posts_map
                .keys()
                .filter(|p| labels[*p] == biggest)
                .map(|p| slugs[p].as_str())
                .min()
                .unwrap_or("")
                .to_string();
            let counters: i64 = posts_map.values().sum();
            let station_count = posts_map.len();
            let label = match skill.as_deref() {
                Some(s) if !s.is_empty() => Some(names.label(Some(s), "")),
                other => other.map(str::to_string),
            };
            let one = lower_first(&biggest);
            let many = plural(&one);
            let noun = if office || (skill.as_deref() == Some(SERVICE_SKILL)) {
                None
            } else {
                Some(plural(&lower_first(&biggest)))
            };
            roles.push(RoleState {
                key: role_key,
                skill,
                label,
                station: biggest,
                station_key,
                counters,
                station_count,
                staffed: [[0; 24]; 7],
                on_shift: [[0; 24]; 7],
                posts: [[0; 24]; 7],
                noun,
                one,
                many,
                shared: false,
            });
        }
        let skill_counts: HashMap<Option<String>, usize> = {
            let mut m = HashMap::new();
            for r in &roles {
                *m.entry(r.skill.clone()).or_insert(0) += 1;
            }
            m
        };
        for r in &mut roles {
            if skill_counts.get(&r.skill).copied().unwrap_or(0) > 1 {
                r.shared = true;
                r.noun = if office {
                    None
                } else {
                    Some(plural(&lower_first(&r.station)))
                };
            }
        }

        let open_h = open_hours(save, b);
        let mut staffed = [[0i64; 24]; 7];
        let mut on_shift = [[0i64; 24]; 7];
        if !by_role.is_empty() {
            for scheduled in save.prop_items(b, "scheduleDays") {
                if scheduled.tag != TAG_OBJ {
                    continue;
                }
                let Some(day) = save.prop_i64(scheduled.payload, "day") else {
                    continue;
                };
                let wd = day.rem_euclid(7) as usize;
                let mut manned: HashMap<Option<String>, Vec<HashSet<IdKey>>> = by_role
                    .keys()
                    .map(|k| (k.clone(), vec![HashSet::new(); 24]))
                    .collect();
                let mut on: HashMap<Option<String>, [i64; 24]> =
                    by_role.keys().map(|k| (k.clone(), [0i64; 24])).collect();

                for shift in save.prop_items(scheduled.payload, "workShifts") {
                    if shift.tag != TAG_OBJ {
                        continue;
                    }
                    if save.prop_i64(shift.payload, "type") != Some(STATION_SHIFT) {
                        continue;
                    }
                    let post = IdKey::from_save_prop(save, shift.payload, "itemInstanceId");
                    let Some((needed, _)) = here.get(&post) else {
                        continue;
                    };
                    let emp_id = IdKey::from_save_prop(save, shift.payload, "employeeId");
                    let emp_skills = match &emp_id {
                        IdKey::Str(s) => crew_skill.get(s).map(|v| v.as_slice()),
                        IdKey::Int(i) => crew_skill.get(&i.to_string()).map(|v| v.as_slice()),
                        IdKey::Null => None,
                    };
                    if !serves(Some(status), emp_skills, needed.as_deref()) {
                        continue;
                    }
                    let start = save
                        .prop_i64(shift.payload, "startingHour")
                        .unwrap_or(0)
                        .max(0);
                    let end = save
                        .prop_i64(shift.payload, "endingHour")
                        .unwrap_or(0)
                        .min(24);
                    if end > start {
                        let rk = &keys[&post];
                        let m_slots = manned.get_mut(rk).unwrap();
                        let o_slots = on.get_mut(rk).unwrap();
                        for hour in (start as usize)..(end as usize) {
                            m_slots[hour].insert(post.clone());
                            o_slots[hour] += 1;
                        }
                    }
                }
                for role in &mut roles {
                    let posts_here = &by_role[&role.key];
                    let m_slots = &manned[&role.key];
                    let o_slots = &on[&role.key];
                    for hour in 0..24 {
                        let mut sum_rate = 0i64;
                        let mut post_count = 0i64;
                        for (post, &rate) in posts_here {
                            if m_slots[hour].contains(post) {
                                sum_rate += rate;
                                post_count += 1;
                            }
                        }
                        role.staffed[wd][hour] = sum_rate;
                        role.on_shift[wd][hour] = o_slots[hour];
                        role.posts[wd][hour] = post_count;
                    }
                }
                for hour in 0..24 {
                    staffed[wd][hour] =
                        roles.iter().map(|r| r.staffed[wd][hour]).min().unwrap_or(0);
                    on_shift[wd][hour] = roles
                        .iter()
                        .map(|r| r.on_shift[wd][hour])
                        .min()
                        .unwrap_or(0);
                }
            }
        }

        let door = prop_i64_or_f64(save, b, "customerCapacity");
        let mut effective = [[0i64; 24]; 7];
        for wd in 0..7 {
            for h in 0..24 {
                effective[wd][h] = if door != 0 {
                    staffed[wd][h].min(door)
                } else {
                    staffed[wd][h]
                };
            }
        }

        let grid_to_json = |g: &[[i64; 24]; 7]| -> JsonValue {
            JsonValue::Array(
                g.iter()
                    .map(|row| JsonValue::Array(row.iter().map(|&v| ji(v)).collect()))
                    .collect(),
            )
        };

        let counters_min = roles.iter().map(|r| r.counters).min().unwrap_or(0);
        let roles_json: Vec<JsonValue> = roles
            .into_iter()
            .map(|r| {
                let mut m = Map::new();
                m.insert("key".to_string(), r.key.map(js).unwrap_or(JsonValue::Null));
                m.insert(
                    "skill".to_string(),
                    r.skill.map(js).unwrap_or(JsonValue::Null),
                );
                m.insert(
                    "label".to_string(),
                    r.label.map(js).unwrap_or(JsonValue::Null),
                );
                m.insert("station".to_string(), js(r.station));
                m.insert("stationKey".to_string(), js(r.station_key));
                m.insert("counters".to_string(), ji(r.counters));
                m.insert("stationCount".to_string(), ji(r.station_count as i64));
                m.insert("staffed".to_string(), grid_to_json(&r.staffed));
                m.insert("onShift".to_string(), grid_to_json(&r.on_shift));
                m.insert("posts".to_string(), grid_to_json(&r.posts));
                m.insert(
                    "noun".to_string(),
                    r.noun.map(js).unwrap_or(JsonValue::Null),
                );
                m.insert("one".to_string(), js(r.one));
                m.insert("many".to_string(), js(r.many));
                if r.shared {
                    m.insert("shared".to_string(), jb(true));
                }
                JsonValue::Object(m)
            })
            .collect();

        let mut station_list: Vec<(&IdKey, &(Option<String>, i64))> = here.iter().collect();
        station_list.sort_by(|(id_a, (sk_a, rate_a)), (id_b, (sk_b, rate_b))| {
            sk_a.as_deref()
                .unwrap_or("")
                .cmp(sk_b.as_deref().unwrap_or(""))
                .then_with(|| rate_b.cmp(rate_a))
                .then_with(|| labels[*id_a].cmp(&labels[*id_b]))
                .then_with(|| id_a.py_str().cmp(&id_b.py_str()))
        });
        let stations_json: Vec<JsonValue> = station_list
            .into_iter()
            .map(|(post, (skill, rate))| {
                let mut m = Map::new();
                m.insert("id".to_string(), post.to_json());
                m.insert("slug".to_string(), js(&slugs[post]));
                m.insert("name".to_string(), js(&labels[post]));
                m.insert(
                    "skill".to_string(),
                    skill.as_ref().map(js).unwrap_or(JsonValue::Null),
                );
                m.insert("rate".to_string(), ji(*rate));
                if keys[post] != *skill {
                    m.insert(
                        "role".to_string(),
                        keys[post].as_ref().map(js).unwrap_or(JsonValue::Null),
                    );
                }
                JsonValue::Object(m)
            })
            .collect();

        let open_json = JsonValue::Array(
            open_h
                .into_iter()
                .map(|day| {
                    JsonValue::Array(
                        day.into_iter()
                            .map(|[s, e]| JsonValue::Array(vec![ji(s), ji(e)]))
                            .collect(),
                    )
                })
                .collect(),
        );

        let mut cap_count = 0i64;
        for wd in 0..7 {
            if weeks[wd] < HOUR_WEEKS_THIN {
                continue;
            }
            for h in 0..24 {
                if let Some(c) = customers_num[wd][h]
                    && effective[wd][h] != 0
                    && c >= (effective[wd][h] as f64) * AT_CAP
                {
                    cap_count += 1;
                }
            }
        }

        let mut entry = Map::new();
        entry.insert("key".to_string(), js(key));
        entry.insert(
            "name".to_string(),
            business.get("name").cloned().unwrap_or(JsonValue::Null),
        );
        entry.insert("office".to_string(), jb(office));
        entry.insert("reported".to_string(), jb(weeks.iter().any(|&w| w != 0)));
        entry.insert(
            "postRate".to_string(),
            if office {
                ji(OFFICE_POST_RATE)
            } else {
                JsonValue::Null
            },
        );
        entry.insert("customers".to_string(), JsonValue::Array(customers_json));
        entry.insert(
            "weeks".to_string(),
            JsonValue::Array(weeks.iter().map(|&w| ji(w)).collect()),
        );
        entry.insert(
            "thin".to_string(),
            JsonValue::Array(weeks.iter().map(|&w| jb(w < HOUR_WEEKS_THIN)).collect()),
        );
        entry.insert("staffed".to_string(), grid_to_json(&staffed));
        entry.insert("onShift".to_string(), grid_to_json(&on_shift));
        entry.insert("effective".to_string(), grid_to_json(&effective));
        entry.insert("door".to_string(), ji(door));
        entry.insert("cap".to_string(), ji(door));
        entry.insert("counters".to_string(), ji(counters_min));
        entry.insert("stationCount".to_string(), ji(here.len() as i64));
        entry.insert("roles".to_string(), JsonValue::Array(roles_json));
        entry.insert("stations".to_string(), JsonValue::Array(stations_json));
        entry.insert("open".to_string(), open_json);
        entry.insert(
            "basket".to_string(),
            business.get("basket").cloned().unwrap_or(JsonValue::Null),
        );
        entry.insert(
            "peak".to_string(),
            match peak_val {
                Some(v) => jf(v),
                None => ji(0),
            },
        );
        if let Some(cc) = cinema_capacity(save, static_data, b, &caps, mod_rules) {
            entry.insert("cinemaCapacity".to_string(), cc);
        }
        entry.insert("capHours".to_string(), ji(cap_count));
        if !stray.is_empty() {
            let stray_skills: HashMap<String, String> = stray
                .keys()
                .filter_map(|slug| {
                    posts
                        .get(slug.as_str())
                        .and_then(|(sk, _)| sk.map(|s| (slug.clone(), s.to_string())))
                })
                .collect();
            entry.insert(
                "unstaffable".to_string(),
                JsonValue::Array(unstaffable_rows(&stray, &stray_skills, Some(names))),
            );
        }
        out.push(JsonValue::Object(entry));
    }
    out
}

pub fn unstaffable_rows(
    counts: &HashMap<String, i64>,
    skills: &HashMap<String, String>,
    names: Option<&Names>,
) -> Vec<JsonValue> {
    let label_of = |key: &str| -> String {
        match names {
            Some(n) if !key.is_empty() => n.label(Some(key), ""),
            _ => key.to_string(),
        }
    };
    let mut rows: Vec<(String, String, JsonValue)> = counts
        .iter()
        .map(|(slug, &n)| {
            let station = label_of(slug);
            let skill = skills.get(slug).map(|s| s.as_str()).unwrap_or("");
            let role = label_of(skill);
            let mut m = Map::new();
            m.insert("slug".to_string(), js(slug));
            m.insert("station".to_string(), js(&station));
            m.insert(
                "skill".to_string(),
                if skills.contains_key(slug) {
                    js(skill)
                } else {
                    JsonValue::Null
                },
            );
            m.insert(
                "role".to_string(),
                if skills.contains_key(slug) {
                    js(&role)
                } else {
                    JsonValue::Null
                },
            );
            m.insert("n".to_string(), ji(n));
            (station, slug.clone(), JsonValue::Object(m))
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    rows.into_iter().map(|(_, _, v)| v).collect()
}

pub fn capped_cells(grid: &JsonValue) -> BTreeSet<(usize, usize)> {
    let mut out = BTreeSet::new();
    let Some(thin) = grid.get("thin").and_then(|v| v.as_array()) else {
        return out;
    };
    let Some(customers) = grid.get("customers").and_then(|v| v.as_array()) else {
        return out;
    };
    let Some(effective) = grid.get("effective").and_then(|v| v.as_array()) else {
        return out;
    };
    for wd in 0..7 {
        if thin.get(wd).and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let Some(c_row) = customers.get(wd).and_then(|v| v.as_array()) else {
            continue;
        };
        let Some(e_row) = effective.get(wd).and_then(|v| v.as_array()) else {
            continue;
        };
        for hour in 0..24 {
            let Some(seen) = c_row.get(hour).and_then(|v| v.as_f64()) else {
                continue;
            };
            let eff = e_row.get(hour).and_then(|v| v.as_f64()).unwrap_or(0.0);
            if eff != 0.0 && seen >= eff * AT_CAP {
                out.insert((wd, hour));
            }
        }
    }
    out
}

pub fn counts_only(grids: &mut [JsonValue]) {
    for grid in grids {
        let Some(map) = grid.as_object_mut() else {
            continue;
        };
        map.insert("capHours".to_string(), ji(0));
        map.insert("countsOnly".to_string(), jb(true));
        let is_office = map.get("office").and_then(|v| v.as_bool()).unwrap_or(false);
        let has_open = map
            .get("open")
            .and_then(|v| v.as_array())
            .is_some_and(|days| {
                days.iter()
                    .any(|day| day.as_array().is_some_and(|slots| !slots.is_empty()))
            });
        if is_office && !has_open {
            let all_day = JsonValue::Array(
                ALL_DAY_OPEN
                    .iter()
                    .map(|day| {
                        JsonValue::Array(
                            day.iter()
                                .map(|&[s, e]| JsonValue::Array(vec![ji(s), ji(e)]))
                                .collect(),
                        )
                    })
                    .collect(),
            );
            map.insert("open".to_string(), all_day);
        }
    }
}

struct UnstaffedNow {
    role_of: HashMap<usize, Option<String>>,
    station_skills: Vec<Option<String>>,
    now: HashMap<(Option<String>, Option<i64>, i64), i64>,
    working: HashSet<IdKey>,
}

impl UnstaffedNow {
    fn skill(&self, s: Option<usize>) -> Option<String> {
        let idx = s?;
        if let Some(rk) = self.role_of.get(&idx) {
            return rk.clone();
        }
        self.station_skills.get(idx).cloned().flatten()
    }
}

fn unstaffed_now(row: &JsonValue) -> UnstaffedNow {
    let stations = row
        .get("stations")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[]);
    let people = row
        .get("people")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[]);

    let person_id = |p: Option<i64>| -> Option<IdKey> {
        let idx = usize::try_from(p?).ok()?;
        let entry = people.get(idx)?;
        entry.get("id").and_then(IdKey::from_json_non_null)
    };

    let mut role_of: HashMap<usize, Option<String>> = HashMap::new();
    if let Some(roles) = row.get("roles").and_then(|v| v.as_array()) {
        for entry in roles {
            let rk = if entry.as_object().is_some_and(|m| m.contains_key("key")) {
                entry
                    .get("key")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            } else {
                entry
                    .get("skill")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            };
            if let Some(idxs) = entry.get("stations").and_then(|v| v.as_array()) {
                for iv in idxs {
                    if let Some(i) = iv.as_u64() {
                        role_of.insert(i as usize, rk.clone());
                    }
                }
            }
        }
    }

    let station_skills: Vec<Option<String>> = stations
        .iter()
        .map(|s| s.get("skill").and_then(|v| v.as_str()).map(str::to_string))
        .collect();

    let mut state = UnstaffedNow {
        role_of,
        station_skills,
        now: HashMap::new(),
        working: HashSet::new(),
    };

    if let Some(list) = row
        .get("current")
        .and_then(|c| c.get("list"))
        .and_then(|v| v.as_array())
    {
        for entry in list {
            let s_idx = entry
                .get("s")
                .and_then(|v| v.as_i64())
                .and_then(|i| usize::try_from(i).ok());
            let role = state.skill(s_idx);
            let day = entry.get("d").and_then(|v| v.as_i64());
            let f = entry.get("f").and_then(|v| v.as_i64()).unwrap_or(0);
            let t = entry.get("t").and_then(|v| v.as_i64()).unwrap_or(0);
            for hour in f..t {
                *state.now.entry((role.clone(), day, hour)).or_insert(0) += 1;
            }
            if t > f
                && let Some(pid) = person_id(entry.get("p").and_then(|v| v.as_i64()))
                && pid.is_truthy()
            {
                state.working.insert(pid);
            }
        }
    }
    state
}

fn unstaffed(
    row: &JsonValue,
    shifts: &[JsonValue],
    own: &HashSet<IdKey>,
    training: &HashSet<IdKey>,
    read: &UnstaffedNow,
) -> Option<JsonValue> {
    let stations = row
        .get("stations")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[]);
    let people = row
        .get("people")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[]);

    let person_id = |p: Option<i64>| -> Option<IdKey> {
        let idx = usize::try_from(p?).ok()?;
        let entry = people.get(idx)?;
        entry.get("id").and_then(IdKey::from_json_non_null)
    };

    let mut named: HashMap<Option<String>, Option<String>> = HashMap::new();
    for (index, station) in stations.iter().enumerate() {
        let sk = read.skill(Some(index));
        named.entry(sk).or_insert_with(|| {
            station
                .get("skill")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });
    }

    type CellMap = HashMap<(Option<String>, IdKey), HashSet<(Option<i64>, i64)>>;
    let mut want: HashMap<(Option<String>, Option<i64>, i64), i64> = HashMap::new();
    let mut cells: CellMap = HashMap::new();
    for entry in shifts {
        let Some(pid) = person_id(entry.get("p").and_then(|v| v.as_i64())) else {
            continue;
        };
        if !own.contains(&pid) {
            continue;
        }
        let s_idx = entry
            .get("s")
            .and_then(|v| v.as_i64())
            .and_then(|i| usize::try_from(i).ok());
        let role = read.skill(s_idx);
        let day = entry.get("d").and_then(|v| v.as_i64());
        let f = entry.get("f").and_then(|v| v.as_i64()).unwrap_or(0);
        let t = entry.get("t").and_then(|v| v.as_i64()).unwrap_or(0);
        let mine = cells.entry((role.clone(), pid)).or_default();
        for hour in f..t {
            *want.entry((role.clone(), day, hour)).or_insert(0) += 1;
            mine.insert((day, hour));
        }
    }

    let mut gap: HashMap<Option<String>, i64> = HashMap::new();
    for ((role, day, hour), &n) in &want {
        let cur = read
            .now
            .get(&(role.clone(), *day, *hour))
            .copied()
            .unwrap_or(0);
        let diff = (n - cur).max(0);
        *gap.entry(role.clone()).or_insert(0) += diff;
    }

    let mut idle: HashMap<Option<String>, HashSet<IdKey>> = HashMap::new();
    for ((role, pid), hours) in &cells {
        if !read.working.contains(pid)
            && !training.contains(pid)
            && hours.iter().any(|&(d, h)| {
                let w = want.get(&(role.clone(), d, h)).copied().unwrap_or(0);
                let cur = read.now.get(&(role.clone(), d, h)).copied().unwrap_or(0);
                w > cur
            })
        {
            idle.entry(role.clone()).or_default().insert(pid.clone());
        }
    }

    let mut hours_of: HashMap<Option<String>, i64> = HashMap::new();
    let mut idle_of: HashMap<Option<String>, HashSet<IdKey>> = HashMap::new();
    for (role, &g) in &gap {
        if g > 0
            && let Some(idle_set) = idle.get(role)
            && !idle_set.is_empty()
        {
            let name = match named.get(role) {
                Some(v) => v.clone(),
                None => role.clone(),
            };
            *hours_of.entry(name.clone()).or_insert(0) += g;
            idle_of
                .entry(name)
                .or_default()
                .extend(idle_set.iter().cloned());
        }
    }

    let mut ordered_names: Vec<Option<String>> = hours_of.keys().cloned().collect();
    ordered_names.sort_by(cmp_opt_in_order);
    let mut total = 0i64;
    let mut roles_json = Vec::with_capacity(ordered_names.len());
    for name in ordered_names {
        let hrs = hours_of[&name];
        let idle_n = idle_of.get(&name).map(|s| s.len() as i64).unwrap_or(0);
        total += hrs;
        let mut m = Map::new();
        m.insert("skill".to_string(), name.map(js).unwrap_or(JsonValue::Null));
        m.insert("hours".to_string(), ji(hrs));
        m.insert("idle".to_string(), ji(idle_n));
        roles_json.push(JsonValue::Object(m));
    }
    if total < UNSTAFFED_MIN_HOURS {
        return None;
    }
    let mut out = Map::new();
    out.insert("hours".to_string(), ji(total));
    out.insert("roles".to_string(), JsonValue::Array(roles_json));
    Some(JsonValue::Object(out))
}

pub fn holds_demanded_item(
    save: &Save,
    here: &HashMap<String, Vec<u32>>,
    setting: &[&str],
) -> bool {
    for &slug in setting {
        let full = format!("ba:itemname_{slug}");
        if let Some(items) = here.get(&full) {
            let is_display = DISPLAY_ITEMS.contains(&full.as_str());
            for &item_obj in items {
                if !is_display {
                    return true;
                }
                for cargo in save.prop_items(item_obj, "cargoInstances") {
                    if cargo.tag == TAG_OBJ
                        && save
                            .prop_str(cargo.payload, "itemName")
                            .is_some_and(|s| !s.is_empty())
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

fn station_roots_ids(save: &Save, reg_obj: u32) -> Vec<IdKey> {
    let mut items: Vec<(IdKey, Option<IdKey>)> = Vec::new();
    let mut ids: HashSet<IdKey> = HashSet::new();
    for item_obj in item_instances(save, reg_obj) {
        if let Some(id) = IdKey::from_save_prop_non_null(save, item_obj, "id") {
            let pid = IdKey::from_save_prop_non_null(save, item_obj, "parentId");
            ids.insert(id.clone());
            items.push((id, pid));
        }
    }
    items
        .into_iter()
        .filter(|(_, pid)| pid.as_ref().is_none_or(|p| !ids.contains(p)))
        .map(|(id, _)| id)
        .collect()
}

fn station_facts_ids(save: &Save, reg_obj: u32, stations: &[IdKey]) -> Map<String, JsonValue> {
    let groups = station_groups(save, reg_obj);
    let desk: Vec<(&str, &[&str])> = JOB_DEMANDS
        .iter()
        .filter_map(|&(slug, kind, setting)| match (kind, setting) {
            ("desk", DemandSetting::Items(items)) => Some((slug, items)),
            _ => None,
        })
        .collect();
    let mut unique: Vec<IdKey> = Vec::new();
    let mut seen: HashSet<IdKey> = HashSet::new();
    for s in stations {
        if !s.is_null() && seen.insert(s.clone()) {
            unique.push(s.clone());
        }
    }
    unique.sort_by_key(|a| a.py_str());
    let mut out = Map::new();
    for sid in unique {
        let sid_str = sid.py_str();
        let Some(held) = groups.get(&sid_str) else {
            continue;
        };
        let mut met = Vec::new();
        for &(slug, setting) in &desk {
            if setting
                .iter()
                .any(|name| held.contains(&format!("ba:itemname_{name}")))
            {
                met.push(js(slug));
            }
        }
        if !met.is_empty() {
            out.insert(sid_str, JsonValue::Array(met));
        }
    }
    out
}

pub fn station_facts(save: &Save, reg_obj: u32, stations: &[JsonValue]) -> Map<String, JsonValue> {
    let ids: Vec<IdKey> = stations
        .iter()
        .filter_map(IdKey::from_json_non_null)
        .collect();
    station_facts_ids(save, reg_obj, &ids)
}

pub fn site_facts(save: &Save, reg_obj: u32) -> Map<String, JsonValue> {
    let here = items_by_name(save, reg_obj);
    let mut clean: Option<f64> = None;
    let mut out = Map::new();
    for &(slug, kind, setting) in JOB_DEMANDS {
        if demand_scope(kind) != Some("site") {
            continue;
        }
        match (kind, setting) {
            ("clean", DemandSetting::Threshold(t)) => {
                let c = *clean.get_or_insert_with(|| cleanliness(save, reg_obj));
                out.insert(slug.to_string(), jb(c >= (t as f64)));
            }
            ("building", DemandSetting::Items(items)) => {
                out.insert(
                    slug.to_string(),
                    jb(holds_demanded_item(save, &here, items)),
                );
            }
            _ => {}
        }
    }
    out
}

pub fn company_facts(save: &Save) -> Map<String, JsonValue> {
    let mut by_id: HashMap<IdKey, u32> = HashMap::new();
    for e in save.root_items("EmployeeInstances") {
        if e.tag == TAG_OBJ {
            let id = IdKey::from_save_prop(save, e.payload, "id");
            by_id.insert(id, e.payload);
        }
    }
    let mut best: i64 = -1;
    for plan in save.root_items("hrManagerPlans") {
        if plan.tag != TAG_OBJ {
            continue;
        }
        let cover_val = save.prop_deref(plan.payload, "healthInsurancePlan");
        let cover_obj = cover_val
            .filter(|&v| v.tag == TAG_OBJ && save_val_truthy(save, v))
            .map(|v| v.payload);
        let mgr_id = IdKey::from_save_prop(save, plan.payload, "assignedEmployeeId");
        let mgr_obj = by_id
            .get(&mgr_id)
            .copied()
            .filter(|&o| save_val_truthy(save, Value::obj_id(o)));
        if let (Some(cobj), Some(mobj)) = (cover_obj, mgr_obj)
            && !save.prop_bool(mobj, "isBeingReplaced").unwrap_or(false)
        {
            let ptype = prop_i64_or_f64(save, cobj, "planType");
            if ptype > best {
                best = ptype;
            }
        }
    }
    let happiness = save.root_f64("Happiness").unwrap_or(0.0);
    let mut out = Map::new();
    for &(slug, kind, setting) in JOB_DEMANDS {
        match (kind, setting) {
            ("insurance", DemandSetting::Threshold(t)) => {
                out.insert(
                    slug.to_string(),
                    if best >= t { js("plan") } else { jb(false) },
                );
            }
            ("happiness", DemandSetting::Threshold(t)) => {
                out.insert(slug.to_string(), jb(happiness >= (t as f64)));
            }
            _ => {}
        }
    }
    out
}

pub fn recruiting(save: &Save) -> Map<String, JsonValue> {
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    for plan in save.root_items("headhunterPlans") {
        if plan.tag != TAG_OBJ {
            continue;
        }
        let has_emp = save
            .prop_deref(plan.payload, "assignedEmployeeId")
            .is_some_and(|v| save_val_truthy(save, v));
        let is_rec = save
            .prop_deref(plan.payload, "isRecruiting")
            .is_some_and(|v| save_val_truthy(save, v));
        if has_emp
            && is_rec
            && let Some(skill) = save.prop_str(plan.payload, "skillRecruiting")
        {
            *counts.entry(skill.to_string()).or_insert(0) += 1;
        }
    }
    let mut out = Map::new();
    for (skill, n) in counts {
        out.insert(skill, ji(n));
    }
    out
}

struct CharInfo {
    name: Option<String>,
    skills: Vec<(Option<String>, f64)>,
}

fn read_character(save: &Save, emp_obj: u32) -> CharInfo {
    let source = save.prop_obj(emp_obj, "characterData").unwrap_or(emp_obj);
    let name = save.prop_str(source, "name").map(str::to_string);
    let mut skills = Vec::new();
    for s in save.prop_items(source, "skills") {
        if s.tag != TAG_OBJ {
            continue;
        }
        let sname = save.prop_str(s.payload, "name").map(str::to_string);
        let level = save.prop_f64(s.payload, "value").unwrap_or(0.0);
        skills.push((sname, level));
    }
    CharInfo { name, skills }
}

fn skill_rows(char_info: &CharInfo) -> Vec<JsonValue> {
    let mut indexed: Vec<(usize, &(Option<String>, f64))> =
        char_info.skills.iter().enumerate().collect();
    indexed.sort_by(|(ia, (_, la)), (ib, (_, lb))| lb.total_cmp(la).then_with(|| ia.cmp(ib)));
    indexed
        .into_iter()
        .map(|(_, (sname, level))| {
            let mut m = Map::new();
            m.insert(
                "skill".to_string(),
                sname.as_ref().map(js).unwrap_or(JsonValue::Null),
            );
            m.insert("level".to_string(), ji(py_round_int(*level)));
            JsonValue::Object(m)
        })
        .collect()
}

fn insert_wage_basis(map: &mut Map<String, JsonValue>, has_rlo: bool, complete: bool) {
    if !complete {
        map.insert("wageUnavailable".to_string(), jb(true));
        map.insert("wageBasis".to_string(), js("native-base-only"));
    } else if has_rlo {
        map.insert("wageBasis".to_string(), js("ordinary-hourly"));
    }
}

fn lookup_hire<'a>(
    hires: &'a HireMap,
    section_kind: &str,
    row_idx: usize,
    part_name: &str,
    part_val: Option<&'a JsonValue>,
) -> Option<&'a JsonValue> {
    if let Some(v) = hires.get(&(section_kind.to_string(), row_idx, part_name.to_string())) {
        return Some(v);
    }
    part_val
        .and_then(|v| v.get("_hire"))
        .filter(|v| !v.is_null())
}

pub fn hiring(
    save: &Save,
    businesses: &[JsonValue],
    staffing: &[JsonValue],
    factory_staffing: &JsonValue,
    office_staffing: &[JsonValue],
    hires: &HireMap,
) -> JsonValue {
    let econ = economy::context(save);
    let has_rlo = econ.report("rlo").is_some();
    let sf_data = street_food::read(save);

    let mut regs: HashMap<String, u32> = HashMap::new();
    for b in save.root_items("BuildingRegistrations") {
        if b.tag != TAG_OBJ {
            continue;
        }
        if save.prop_bool(b.payload, "RentedByPlayer") != Some(true) {
            continue;
        }
        let key = match address_of(save, b.payload) {
            Some(addr) => site_key(Some(&addr)),
            None => {
                let st = save.prop_str(b.payload, "StreetName").unwrap_or("None");
                let num = save
                    .prop_i64(b.payload, "StreetNumber")
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "None".to_string());
                format!("{st}#{num}")
            }
        };
        regs.insert(key, b.payload);
    }

    let mut shops: HashMap<&str, (usize, &JsonValue)> = HashMap::new();
    for (i, row) in staffing.iter().enumerate() {
        if let Some(k) = row.get("key").and_then(|v| v.as_str()) {
            shops.insert(k, (i, row));
        }
    }
    let mut factories: HashMap<&str, BTreeMap<String, (usize, &JsonValue)>> = HashMap::new();
    for mode in SIZING_MODES {
        if let Some(rows) = factory_staffing.get(mode).and_then(|v| v.as_array()) {
            for (i, row) in rows.iter().enumerate() {
                if let Some(k) = row.get("key").and_then(|v| v.as_str()) {
                    factories
                        .entry(k)
                        .or_default()
                        .insert(mode.to_string(), (i, row));
                }
            }
        }
    }
    let mut offices: HashMap<&str, (usize, &JsonValue)> = HashMap::new();
    for (i, row) in office_staffing.iter().enumerate() {
        if let Some(k) = row.get("key").and_then(|v| v.as_str()) {
            offices.insert(k, (i, row));
        }
    }

    let employees: Vec<u32> = save
        .root_items("EmployeeInstances")
        .into_iter()
        .filter_map(|v| {
            if v.tag == TAG_OBJ {
                Some(v.payload)
            } else {
                None
            }
        })
        .collect();

    let mut own: HashMap<String, HashSet<IdKey>> = HashMap::new();
    let mut training: HashSet<IdKey> = HashSet::new();
    for &emp_obj in &employees {
        let eid = IdKey::from_save_prop(save, emp_obj, "id");
        if let Some(addr) = save
            .prop_deref(emp_obj, "assignedAddress")
            .and_then(|v| save.address(v))
        {
            own.entry(site_key(Some(&addr)))
                .or_default()
                .insert(eid.clone());
        }
        if save
            .prop_deref(emp_obj, "trainingSession")
            .is_some_and(|v| save_val_truthy(save, v))
        {
            training.insert(eid);
        }
    }

    let empty_own: HashSet<IdKey> = HashSet::new();
    let empty_shifts: &[JsonValue] = &[];
    let mut sites: Vec<JsonValue> = Vec::new();
    let mut named: HashSet<IdKey> = HashSet::new();

    for business in businesses {
        let Some(kind) = business_kind(business) else {
            continue;
        };
        let Some(bkey) = business.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(&reg_obj) = regs.get(bkey) else {
            continue;
        };

        let mut plans: BTreeMap<String, JsonValue> = BTreeMap::new();
        let mut no_hours = false;

        if kind == "shop" {
            if let Some(&(idx, row)) = shops.get(bkey) {
                let demand = lookup_hire(hires, "staffing", idx, "root", Some(row));
                let full_part = row.get("fullCover");
                let open_part = row.get("openCover");
                let full = lookup_hire(hires, "staffing", idx, "fullCover", full_part);
                let opened = lookup_hire(hires, "staffing", idx, "openCover", open_part);
                let failed = json_truthy(row.get("failed"));
                if !failed && let Some(dem) = demand {
                    let has_open = row
                        .get("open")
                        .and_then(|v| v.as_array())
                        .is_some_and(|days| days.iter().any(|d| json_truthy(Some(d))));
                    if !has_open {
                        no_hours = true;
                    } else if let Some(op) = opened
                        && !json_truthy(open_part.and_then(|o| o.get("complete")))
                    {
                        plans.insert("open".to_string(), op.clone());
                    } else {
                        plans.insert("demand".to_string(), dem.clone());
                        if let Some(op) = opened {
                            plans.insert("open".to_string(), op.clone());
                        }
                    }
                }
                if !failed && let Some(fl) = full {
                    plans.insert("full".to_string(), fl.clone());
                }
            }
        } else if kind == "factory" {
            if let Some(modes) = factories.get(bkey) {
                for (mode, &(idx, row)) in modes {
                    let sk = format!("factory:{mode}");
                    if let Some(found) = lookup_hire(hires, &sk, idx, "root", Some(row)) {
                        plans.insert(mode.clone(), found.clone());
                    }
                }
            }
        } else if kind == "office"
            && let Some(&(idx, row)) = offices.get(bkey)
        {
            if let Some(found) = lookup_hire(hires, "office", idx, "root", Some(row)) {
                plans.insert("office".to_string(), found.clone());
            }
            let open_part = row.get("openCover");
            if let Some(opened) = lookup_hire(hires, "office", idx, "openCover", open_part) {
                plans.insert("open".to_string(), opened.clone());
            }
        }

        let mut unstaffed_map = Map::new();
        let base = if kind == "shop" {
            shops.get(bkey).map(|&(_, r)| r)
        } else if kind == "office" {
            offices.get(bkey).map(|&(_, r)| r)
        } else {
            None
        };
        if let Some(base_row) = base
            && !json_truthy(base_row.get("failed"))
        {
            let pairs: Vec<(&str, Option<&[JsonValue]>)> = if kind == "shop" {
                vec![
                    (
                        "demand",
                        base_row
                            .get("shifts")
                            .and_then(|v| v.as_array())
                            .map(|a| a.as_slice()),
                    ),
                    (
                        "full",
                        base_row
                            .get("fullCover")
                            .and_then(|v| v.get("shifts"))
                            .and_then(|v| v.as_array())
                            .map(|a| a.as_slice()),
                    ),
                    (
                        "open",
                        base_row
                            .get("openCover")
                            .and_then(|v| v.get("shifts"))
                            .and_then(|v| v.as_array())
                            .map(|a| a.as_slice()),
                    ),
                ]
            } else {
                vec![
                    (
                        "office",
                        base_row
                            .get("shifts")
                            .and_then(|v| v.as_array())
                            .map(|a| a.as_slice()),
                    ),
                    (
                        "open",
                        base_row
                            .get("openCover")
                            .and_then(|v| v.get("shifts"))
                            .and_then(|v| v.as_array())
                            .map(|a| a.as_slice()),
                    ),
                ]
            };
            let own_here = own.get(bkey).unwrap_or(&empty_own);
            let now = unstaffed_now(base_row);
            let mut done: Vec<(&[JsonValue], Option<JsonValue>)> = Vec::new();
            for (mode, shifts_opt) in pairs {
                if kind == "office" && mode == "open" {
                    if let Some(opened) = base_row.get("openCover").filter(|v| json_truthy(Some(v)))
                    {
                        let op_now = unstaffed_now(opened);
                        if let Some(gap) = unstaffed(
                            opened,
                            shifts_opt.unwrap_or(empty_shifts),
                            own_here,
                            &training,
                            &op_now,
                        ) {
                            unstaffed_map.insert(mode.to_string(), gap);
                        }
                    }
                    continue;
                }
                let shifts_slice = shifts_opt.unwrap_or(empty_shifts);
                let cached = done
                    .iter()
                    .find(|(other, _)| *other == shifts_slice)
                    .map(|(_, found)| found.clone());
                let gap = match cached {
                    Some(g) => g,
                    None => unstaffed(base_row, shifts_slice, own_here, &training, &now),
                };
                done.push((shifts_slice, gap.clone()));
                if let Some(g) = gap {
                    unstaffed_map.insert(mode.to_string(), g);
                }
            }
        }

        for plan in plans.values() {
            if let Some(arr) = plan.get("spare").and_then(|v| v.as_array()) {
                for v in arr {
                    named.insert(IdKey::from_json(v));
                }
            }
            if let Some(arr) = plan.get("bench").and_then(|v| v.as_array()) {
                for v in arr {
                    named.insert(IdKey::from_json(v));
                }
            }
        }

        let mut station_ids: Vec<IdKey> = Vec::new();
        let rows_here: Vec<&JsonValue> = match kind {
            "shop" => shops.get(bkey).map(|&(_, r)| vec![r]).unwrap_or_default(),
            "factory" => factories
                .get(bkey)
                .map(|m| m.values().map(|&(_, r)| r).collect())
                .unwrap_or_default(),
            "office" => offices.get(bkey).map(|&(_, r)| vec![r]).unwrap_or_default(),
            _ => Vec::new(),
        };
        for r in rows_here {
            if let Some(sts) = r.get("stations").and_then(|v| v.as_array()) {
                for st in sts {
                    if let Some(id_val) = st.get("id") {
                        station_ids.push(IdKey::from_json(id_val));
                    }
                }
            }
        }
        if station_ids.is_empty() {
            station_ids = station_roots_ids(save, reg_obj);
        }

        let mut addr_map = Map::new();
        addr_map.insert(
            "street".to_string(),
            save.prop_str(reg_obj, "StreetName")
                .map(js)
                .unwrap_or(JsonValue::Null),
        );
        addr_map.insert(
            "number".to_string(),
            save.prop_i64(reg_obj, "StreetNumber")
                .map(ji)
                .unwrap_or(JsonValue::Null),
        );

        let accepts_json: Vec<JsonValue> = business
            .get("typeSlug")
            .and_then(|v| v.as_str())
            .and_then(assign_skills)
            .unwrap_or(&[])
            .iter()
            .map(|&s| js(s))
            .collect();

        let mut plans_map = Map::new();
        for (mode, pval) in plans {
            plans_map.insert(mode, pval);
        }

        let mut site_obj = Map::new();
        site_obj.insert("key".to_string(), js(bkey));
        site_obj.insert(
            "name".to_string(),
            business.get("name").cloned().unwrap_or(JsonValue::Null),
        );
        site_obj.insert("kind".to_string(), js(kind));
        site_obj.insert("address".to_string(), JsonValue::Object(addr_map));
        site_obj.insert(
            "planned".to_string(),
            jb(matches!(kind, "shop" | "office" | "factory")),
        );
        if no_hours {
            site_obj.insert("noHours".to_string(), jb(true));
        }
        if !unstaffed_map.is_empty() {
            site_obj.insert("unstaffed".to_string(), JsonValue::Object(unstaffed_map));
        }
        site_obj.insert("new".to_string(), jb(!json_truthy(business.get("staff"))));
        site_obj.insert("accepts".to_string(), JsonValue::Array(accepts_json));
        site_obj.insert("plans".to_string(), JsonValue::Object(plans_map));
        site_obj.insert(
            "facts".to_string(),
            JsonValue::Object(site_facts(save, reg_obj)),
        );
        site_obj.insert(
            "stations".to_string(),
            JsonValue::Object(station_facts_ids(save, reg_obj, &station_ids)),
        );
        sites.push(JsonValue::Object(site_obj));
    }

    let mut bench_set: HashSet<IdKey> = HashSet::new();
    for &emp_obj in &employees {
        let addr = save
            .prop_deref(emp_obj, "assignedAddress")
            .and_then(|v| save.address(v));
        if addr.is_some() {
            continue;
        }
        let eid = IdKey::from_save_prop(save, emp_obj, "id");
        let is_sf_reserved = match &sf_data {
            None => false,
            Some(data) => {
                if data.status != "ready" {
                    true
                } else {
                    eid.as_str().is_some_and(|id| data.crew.contains(id))
                }
            }
        };
        if !is_sf_reserved {
            bench_set.insert(eid);
        }
    }
    let mut bench: Vec<IdKey> = bench_set.into_iter().collect();
    bench.sort_by(cmp_id_in_order);
    for b_id in &bench {
        named.insert(b_id.clone());
    }

    let mut display_ids: HashSet<IdKey> = HashSet::new();
    let collect_people = |row: &JsonValue, set: &mut HashSet<IdKey>| {
        for plan in [Some(row), row.get("fullCover"), row.get("openCover")] {
            if let Some(ppl) = plan
                .and_then(|p| p.get("people"))
                .and_then(|v| v.as_array())
            {
                for p in ppl {
                    if let Some(id) = p.get("id").and_then(IdKey::from_json_non_null) {
                        set.insert(id);
                    }
                }
            }
        }
    };
    for row in staffing {
        collect_people(row, &mut display_ids);
    }
    if let Some(fmap) = factory_staffing.as_object() {
        for rows_val in fmap.values() {
            if let Some(rows) = rows_val.as_array() {
                for row in rows {
                    collect_people(row, &mut display_ids);
                }
            }
        }
    }
    for row in office_staffing {
        collect_people(row, &mut display_ids);
    }

    let mut people_map: HashMap<IdKey, JsonValue> = HashMap::new();
    let mut display_people_map: HashMap<IdKey, JsonValue> = HashMap::new();
    for &emp_obj in &employees {
        let pid = IdKey::from_save_prop(save, emp_obj, "id");
        let in_named = named.contains(&pid);
        let in_display = display_ids.contains(&pid);
        if !in_named && !in_display {
            continue;
        }
        let char_info = read_character(save, emp_obj);
        let native_hourly = save.prop_f64(emp_obj, "hourlyWage").unwrap_or(0.0);
        let (hourly_wage, wage_complete) = econ.hourly(&pid.py_str(), native_hourly);
        let skills_json = JsonValue::Array(skill_rows(&char_info));
        let wage_json = jf(money(hourly_wage));

        let mut display = Map::new();
        display.insert("skills".to_string(), skills_json.clone());
        display.insert("wage".to_string(), wage_json.clone());
        insert_wage_basis(&mut display, has_rlo, wage_complete);

        if in_display {
            display_people_map.insert(pid.clone(), JsonValue::Object(display.clone()));
        }
        if !in_named {
            continue;
        }
        let addr = save
            .prop_deref(emp_obj, "assignedAddress")
            .and_then(|v| save.address(v));
        let hours_json = match save.prop_deref(emp_obj, "assignedWeeklyHours") {
            Some(v) if matches!(v.tag, TAG_I32 | TAG_I64) => ji(save.value_as_i64(v).unwrap_or(0)),
            Some(v) if matches!(v.tag, TAG_F32 | TAG_F64) => {
                let f = save.value_as_f64(v).unwrap_or(0.0);
                if f == 0.0 { ji(0) } else { jf(f) }
            }
            _ => ji(0),
        };
        let mut demands_set: BTreeSet<String> = BTreeSet::new();
        for d in save.prop_items(emp_obj, "demands") {
            if let Some(ds) = save.value_as_str(d) {
                demands_set.insert(ds.to_string());
            }
        }
        let is_training = save
            .prop_deref(emp_obj, "trainingSession")
            .is_some_and(|v| save_val_truthy(save, v));

        let mut p_obj = Map::new();
        p_obj.insert(
            "name".to_string(),
            char_info.name.map(js).unwrap_or(JsonValue::Null),
        );
        for (dk, dv) in display {
            p_obj.insert(dk, dv);
        }
        p_obj.insert(
            "site".to_string(),
            addr.as_ref()
                .map(|a| js(site_key(Some(a))))
                .unwrap_or(JsonValue::Null),
        );
        p_obj.insert("hours".to_string(), hours_json);
        p_obj.insert(
            "demands".to_string(),
            JsonValue::Array(demands_set.into_iter().map(js).collect()),
        );
        p_obj.insert("training".to_string(), jb(is_training));
        people_map.insert(pid, JsonValue::Object(p_obj));
    }

    let mut people_keys: Vec<IdKey> = people_map.keys().cloned().collect();
    people_keys.sort_by(cmp_id_in_order);
    let mut people_out = Map::new();
    for pid in people_keys {
        if let Some(v) = people_map.remove(&pid) {
            people_out.insert(pid.py_str(), v);
        }
    }

    let mut display_keys: Vec<IdKey> = display_people_map.keys().cloned().collect();
    display_keys.sort_by(cmp_id_in_order);
    let mut display_out = Map::new();
    for pid in display_keys {
        if let Some(v) = display_people_map.remove(&pid) {
            display_out.insert(pid.py_str(), v);
        }
    }

    let mut demand_kinds = Map::new();
    for &(slug, kind, _) in JOB_DEMANDS {
        if let Some(scope) = demand_scope(kind) {
            demand_kinds.insert(slug.to_string(), js(scope));
        }
    }

    let mut out = Map::new();
    out.insert("sites".to_string(), JsonValue::Array(sites));
    out.insert(
        "bench".to_string(),
        JsonValue::Array(bench.into_iter().map(|id| id.to_json()).collect()),
    );
    out.insert("people".to_string(), JsonValue::Object(people_out));
    out.insert("displayPeople".to_string(), JsonValue::Object(display_out));
    out.insert("demandKinds".to_string(), JsonValue::Object(demand_kinds));
    out.insert(
        "company".to_string(),
        JsonValue::Object(company_facts(save)),
    );
    out.insert(
        "recruiting".to_string(),
        JsonValue::Object(recruiting(save)),
    );
    JsonValue::Object(out)
}

pub fn lower_first(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            let mut has_cased = false;
            let mut all_upper = true;
            for ch in word.chars() {
                if ch.is_lowercase() {
                    has_cased = true;
                    all_upper = false;
                    break;
                } else if ch.is_uppercase() {
                    has_cased = true;
                }
            }
            if has_cased && all_upper && word.chars().count() > 1 {
                word.to_string()
            } else {
                word.to_lowercase()
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

pub fn plural(label: &str) -> String {
    if label.ends_with('s') {
        return label.to_string();
    }
    let chars: Vec<char> = label.chars().collect();
    if chars.len() > 1 && chars[chars.len() - 1] == 'y' {
        let prev = chars[chars.len() - 2].to_ascii_lowercase();
        if !matches!(prev, 'a' | 'e' | 'i' | 'o' | 'u') {
            let prefix: String = chars[..chars.len() - 1].iter().collect();
            return format!("{prefix}ies");
        }
    }
    if label.ends_with("sh")
        || label.ends_with("ch")
        || label.ends_with('x')
        || label.ends_with('z')
    {
        return format!("{label}es");
    }
    format!("{label}s")
}

pub fn sp_list(items: &[JsonValue], sep: &str) -> JsonValue {
    if items.is_empty() {
        return js("");
    }
    if items.len() == 1 {
        return items[0].clone();
    }
    let rest = sp_list(&items[1..], sep);
    let params = vec![
        ("a", MsgVal::from_json(&items[0])),
        ("b", MsgVal::from_json(&rest)),
    ];
    match sep {
        ", " => msg_s("sp.py.list.comma", "{a}, {b}", params),
        "; " => msg_s("sp.py.list.semi", "{a}; {b}", params),
        " and " => msg_s("sp.py.list.and", "{a} and {b}", params),
        _ => js(""),
    }
}

fn sp_weekday(wd: usize) -> JsonValue {
    match wd {
        0 => msg_s("sp.py.wd.0", "Sun", vec![]),
        1 => msg_s("sp.py.wd.1", "Mon", vec![]),
        2 => msg_s("sp.py.wd.2", "Tue", vec![]),
        3 => msg_s("sp.py.wd.3", "Wed", vec![]),
        4 => msg_s("sp.py.wd.4", "Thu", vec![]),
        5 => msg_s("sp.py.wd.5", "Fri", vec![]),
        _ => msg_s("sp.py.wd.6", "Sat", vec![]),
    }
}

fn sp_hours(start: i64, end: i64) -> JsonValue {
    if end - start > 1 {
        msg_s(
            "sp.py.when.hours",
            "{a}-{b}",
            vec![("a", MsgVal::Int(start)), ("b", MsgVal::Int(end))],
        )
    } else {
        msg_s("sp.py.when.hour", "{h}", vec![("h", MsgVal::Int(start))])
    }
}

fn sp_days(first: usize, last: usize) -> JsonValue {
    let a = sp_weekday(first);
    let b = sp_weekday(last);
    msg_s(
        "sp.py.when.days",
        "{a}-{b}",
        vec![("a", MsgVal::from_json(&a)), ("b", MsgVal::from_json(&b))],
    )
}

pub fn sp_counters(office: bool) -> JsonValue {
    if office {
        msg_s("sp.py.workstations", "workstations", vec![])
    } else {
        msg_s("sp.py.counters", "counters", vec![])
    }
}

pub fn sp_station_noun(noun: Option<&str>, station_name: Option<&str>) -> JsonValue {
    let Some(stations) = noun.filter(|s| !s.is_empty()) else {
        return JsonValue::Null;
    };
    msg_s(
        "sp.py.noun.station",
        "{stations}",
        vec![
            ("stations", MsgVal::Str(stations.to_string())),
            (
                "station_name",
                MsgVal::Str(station_name.unwrap_or("").to_string()),
            ),
        ],
    )
}

pub fn hour_phrase(hours_by_day: &[(usize, BTreeSet<usize>)], sep: &str) -> JsonValue {
    type ShapeEntry = (Vec<(usize, usize)>, Vec<usize>);
    let mut shapes: Vec<ShapeEntry> = Vec::new();
    for (wd, hours) in hours_by_day {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut start: Option<usize> = None;
        for h in 0..=24 {
            let present = hours.contains(&h);
            if present && start.is_none() {
                start = Some(h);
            } else if !present && let Some(s) = start.take() {
                runs.push((s, h));
            }
        }
        if let Some((_, days)) = shapes.iter_mut().find(|(sh, _)| *sh == runs) {
            days.push(*wd);
        } else {
            shapes.push((runs, vec![*wd]));
        }
    }
    shapes.sort_by(|a, b| {
        b.1.len()
            .cmp(&a.1.len())
            .then_with(|| b.0.len().cmp(&a.0.len()))
    });

    let order_idx = |wd: usize| -> usize { if wd == 0 { 6 } else { wd - 1 } };

    let mut parts: Vec<JsonValue> = Vec::new();
    let mut spare: usize = 0;
    for (shape, days) in shapes {
        let mut picked = days;
        picked.sort_by_key(|&d| order_idx(d));
        if parts.len() >= PHRASE_SHAPES {
            for (d, h) in hours_by_day {
                if picked.contains(d) {
                    spare += h.len();
                }
            }
            continue;
        }
        let label = if picked.len() == 7 {
            msg_s("sp.py.when.everyday", "every day", vec![])
        } else if picked.len() > 2
            && picked
                .iter()
                .enumerate()
                .all(|(i, &d)| order_idx(d) == order_idx(picked[0]) + i)
        {
            sp_days(picked[0], picked[picked.len() - 1])
        } else {
            let wd_msgs: Vec<JsonValue> = picked.iter().map(|&d| sp_weekday(d)).collect();
            sp_list(&wd_msgs, ", ")
        };
        let shape_msgs: Vec<JsonValue> = shape
            .iter()
            .map(|&(s, e)| sp_hours(s as i64, e as i64))
            .collect();
        let hours_msg = sp_list(&shape_msgs, ", ");
        parts.push(msg_s(
            "sp.py.when.part",
            "{days} {hours}",
            vec![
                ("days", MsgVal::from_json(&label)),
                ("hours", MsgVal::from_json(&hours_msg)),
            ],
        ));
    }
    let phrase = sp_list(&parts, sep);
    if spare > 0 {
        msg_p(
            "sp.py.when.scattered",
            "{when} and {n} scattered hour",
            "{when} and {n} scattered hours",
            vec![
                ("when", MsgVal::from_json(&phrase)),
                ("n", MsgVal::Int(spare as i64)),
            ],
        )
    } else {
        phrase
    }
}

struct RoleWords {
    noun: Option<String>,
    station_name: Option<String>,
    staffing: (JsonValue, JsonValue),
    posts: (JsonValue, JsonValue),
}

fn role_words_for(role: &JsonValue, office: bool) -> RoleWords {
    if office {
        return RoleWords {
            noun: None,
            station_name: None,
            staffing: (
                msg_s("sp.py.limit.staffing", "staffing", vec![]),
                msg_s(
                    "sp.py.fix.office.staff",
                    "more staff at the computers on those hours",
                    vec![],
                ),
            ),
            posts: (
                msg_s("sp.py.workstations", "workstations", vec![]),
                msg_s(
                    "sp.py.fix.office.post",
                    "another computer workstation",
                    vec![],
                ),
            ),
        };
    }
    let skill = role.get("skill").and_then(|v| v.as_str());
    let shared = json_truthy(role.get("shared"));
    if skill == Some(SERVICE_SKILL) && !shared {
        return RoleWords {
            noun: None,
            station_name: None,
            staffing: (
                msg_s("sp.py.limit.staffing", "staffing", vec![]),
                msg_s(
                    "sp.py.fix.service.staff",
                    "more service staff on those hours",
                    vec![],
                ),
            ),
            posts: (
                msg_s("sp.py.limit.registers", "registers", vec![]),
                msg_s("sp.py.fix.service.post", "another counter", vec![]),
            ),
        };
    }
    let raw_station = role.get("station").and_then(|v| v.as_str()).unwrap_or("");
    let station = lower_first(raw_station);
    let label = role.get("label").and_then(|v| v.as_str());
    let station_key = role.get("stationKey").and_then(|v| v.as_str());
    let role_name = tok(skill, label);
    let station_name = tok(station_key, Some(raw_station));
    let staffing = if shared {
        (
            msg_s(
                "sp.py.limit.station.staff",
                "{station} staffing",
                vec![
                    ("station", MsgVal::Str(station.clone())),
                    ("station_name", MsgVal::Str(station_name.clone())),
                ],
            ),
            msg_s(
                "sp.py.fix.station.staff",
                "another {role} at the {station}",
                vec![
                    ("role", MsgVal::Str(role_name)),
                    ("station", MsgVal::Str(station.clone())),
                    ("station_name", MsgVal::Str(station_name.clone())),
                ],
            ),
        )
    } else {
        (
            msg_s(
                "sp.py.limit.role",
                "{role} staffing",
                vec![("role", MsgVal::Str(role_name.clone()))],
            ),
            msg_s(
                "sp.py.fix.role.staff",
                "another {role} on those hours",
                vec![("role", MsgVal::Str(role_name))],
            ),
        )
    };
    let stations_plural = plural(&station);
    RoleWords {
        noun: Some(stations_plural.clone()),
        station_name: Some(station_name.clone()),
        staffing,
        posts: (
            msg_s(
                "sp.py.limit.station",
                "{stations}",
                vec![
                    ("stations", MsgVal::Str(stations_plural)),
                    ("station_name", MsgVal::Str(station_name.clone())),
                ],
            ),
            msg_s(
                "sp.py.fix.role.post",
                "another {station}",
                vec![
                    ("station", MsgVal::Str(station)),
                    ("station_name", MsgVal::Str(station_name)),
                ],
            ),
        ),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum LimitKind {
    TheBuilding = 0,
    CinemaFurniture = 1,
    Staffing = 2,
    Registers = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LimitEntry {
    kind: LimitKind,
    skill: Option<String>,
}

impl Ord for LimitEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.kind
            .cmp(&other.kind)
            .then_with(|| cmp_opt_in_order(&self.skill, &other.skill))
    }
}

impl PartialOrd for LimitEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn role_key_of(role: &JsonValue) -> Option<String> {
    if role.as_object().is_some_and(|m| m.contains_key("key")) {
        role.get("key").and_then(|v| v.as_str()).map(str::to_string)
    } else {
        role.get("skill")
            .and_then(|v| v.as_str())
            .map(str::to_string)
    }
}

fn grid_cell_f64(grid: &JsonValue, field: &str, wd: usize, hour: usize) -> Option<f64> {
    grid.get(field)?.get(wd)?.get(hour)?.as_f64()
}

fn grid_cell_i64(grid: &JsonValue, field: &str, wd: usize, hour: usize) -> i64 {
    grid.get(field)
        .and_then(|v| v.get(wd))
        .and_then(|v| v.get(hour))
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
}

struct IdleRun {
    noun: JsonValue,
    wd: usize,
    hours: Vec<usize>,
    staff: i64,
    seen: Vec<f64>,
    spare: i64,
    worth: f64,
}

fn idle_week(runs: &[IdleRun]) -> JsonValue {
    struct PartAccum {
        key_text: Option<String>,
        noun: JsonValue,
        staff: i64,
        spare: i64,
        hours: Vec<(usize, BTreeSet<usize>)>,
    }

    let mut parts: Vec<PartAccum> = Vec::new();
    let mut seen: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut total_spare = 0i64;
    let mut total_worth = 0.0f64;

    for run in runs {
        total_spare += run.spare;
        total_worth += run.worth;
        let noun_text = json_text(&run.noun).map(str::to_string);
        let part = if let Some(pos) = parts
            .iter()
            .position(|p| p.key_text == noun_text && p.staff == run.staff)
        {
            &mut parts[pos]
        } else {
            parts.push(PartAccum {
                key_text: noun_text,
                noun: run.noun.clone(),
                staff: run.staff,
                spare: 0,
                hours: Vec::new(),
            });
            parts.last_mut().unwrap()
        };
        part.spare += run.spare;
        if let Some((_, set)) = part.hours.iter_mut().find(|(d, _)| *d == run.wd) {
            for &h in &run.hours {
                set.insert(h);
            }
        } else {
            let set: BTreeSet<usize> = run.hours.iter().copied().collect();
            part.hours.push((run.wd, set));
        }
        for (&hour, &customers) in run.hours.iter().zip(run.seen.iter()) {
            seen.insert((run.wd, hour), customers);
        }
    }

    let seen_avg = if seen.is_empty() {
        0
    } else {
        py_round_int(seen.values().sum::<f64>() / (seen.len() as f64))
    };
    let cells: Vec<JsonValue> = seen
        .keys()
        .map(|&(wd, h)| JsonValue::Array(vec![ji(wd as i64), ji(h as i64)]))
        .collect();
    let parts_json: Vec<JsonValue> = parts
        .into_iter()
        .map(|p| {
            let mut m = Map::new();
            m.insert("noun".to_string(), p.noun);
            m.insert("staff".to_string(), ji(p.staff));
            m.insert("spare".to_string(), ji(p.spare));
            m.insert("when".to_string(), hour_phrase(&p.hours, " and "));
            JsonValue::Object(m)
        })
        .collect();

    let mut out = Map::new();
    out.insert("spare".to_string(), ji(total_spare));
    out.insert("worth".to_string(), jf(money(total_worth)));
    out.insert("seen".to_string(), ji(seen_avg));
    out.insert("cells".to_string(), JsonValue::Array(cells));
    out.insert("parts".to_string(), JsonValue::Array(parts_json));
    JsonValue::Object(out)
}

pub fn hour_findings(
    grids: &[JsonValue],
    _businesses: &[JsonValue],
    service_wage: &ServiceWages,
) -> Vec<JsonValue> {
    let mut out = Vec::new();
    for grid in grids {
        let uncertain = json_truthy(grid.get("countsOnly"));
        let cinema_cap = grid.get("cinemaCapacity").filter(|v| json_truthy(Some(v)));
        if uncertain && cinema_cap.is_none() {
            continue;
        }
        let (basket_json, basket_f) = match grid.get("basket") {
            Some(v) if v.as_f64().is_some_and(|f| f != 0.0) => {
                (v.clone(), v.as_f64().unwrap_or(0.0))
            }
            _ => (ji(0), 0.0),
        };
        let door = grid.get("door").and_then(|v| v.as_i64()).unwrap_or(0);
        let door_f = grid.get("door").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let office = grid
            .get("office")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let empty_roles: &[JsonValue] = &[];
        let role_slice = grid
            .get("roles")
            .and_then(|v| v.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(empty_roles);
        let mut roles_map: HashMap<Option<String>, &JsonValue> = HashMap::new();
        for role in role_slice {
            roles_map.insert(role_key_of(role), role);
        }

        let mut by_limit: BTreeMap<Vec<LimitEntry>, BTreeMap<usize, BTreeSet<usize>>> =
            BTreeMap::new();
        if uncertain {
            if let Some(customers) = grid.get("customers").and_then(|v| v.as_array()) {
                for (wd, hours_val) in customers.iter().enumerate() {
                    if let Some(hours) = hours_val.as_array() {
                        for (hour, seen_val) in hours.iter().enumerate() {
                            if door_f != 0.0
                                && let Some(seen) = seen_val.as_f64()
                                && seen >= door_f * AT_CAP
                            {
                                let key = vec![LimitEntry {
                                    kind: LimitKind::CinemaFurniture,
                                    skill: None,
                                }];
                                by_limit
                                    .entry(key)
                                    .or_default()
                                    .entry(wd)
                                    .or_default()
                                    .insert(hour);
                            }
                        }
                    }
                }
            }
        } else {
            for (wd, hour) in capped_cells(grid) {
                let site_staffed = grid_cell_i64(grid, "staffed", wd, hour);
                if door != 0 && door <= site_staffed {
                    let limit = if cinema_cap.is_some() {
                        LimitKind::CinemaFurniture
                    } else {
                        LimitKind::TheBuilding
                    };
                    let mut tied = vec![LimitEntry {
                        kind: limit,
                        skill: None,
                    }];
                    if limit == LimitKind::CinemaFurniture && door == site_staffed {
                        for r in roles_map.values() {
                            let r_staffed = grid_cell_i64(r, "staffed", wd, hour);
                            let r_counters =
                                r.get("counters").and_then(|v| v.as_i64()).unwrap_or(0);
                            if r_staffed == door && door < r_counters {
                                tied.push(LimitEntry {
                                    kind: LimitKind::Staffing,
                                    skill: role_key_of(r),
                                });
                            }
                        }
                    }
                    tied.sort();
                    by_limit
                        .entry(tied)
                        .or_default()
                        .entry(wd)
                        .or_default()
                        .insert(hour);
                    continue;
                }
                let mut here: Vec<LimitEntry> = Vec::new();
                for r in roles_map.values() {
                    let r_staffed = grid_cell_i64(r, "staffed", wd, hour);
                    if r_staffed == site_staffed {
                        let r_counters = r.get("counters").and_then(|v| v.as_i64()).unwrap_or(0);
                        let kind = if r_staffed < r_counters {
                            LimitKind::Staffing
                        } else {
                            LimitKind::Registers
                        };
                        here.push(LimitEntry {
                            kind,
                            skill: role_key_of(r),
                        });
                    }
                }
                here.sort();
                if !here.is_empty() {
                    by_limit
                        .entry(here)
                        .or_default()
                        .entry(wd)
                        .or_default()
                        .insert(hour);
                }
            }
        }

        for (limits, capped) in by_limit {
            let capped_vec: Vec<(usize, BTreeSet<usize>)> = capped
                .iter()
                .map(|(&wd, hours)| (wd, hours.clone()))
                .collect();
            let cells: Vec<(usize, usize)> = capped
                .iter()
                .flat_map(|(&wd, hours)| hours.iter().map(move |&h| (wd, h)))
                .collect();
            let mut min_cap = i64::MAX;
            let mut max_cap = i64::MIN;
            let mut cust_sum = 0.0f64;
            for &(wd, h) in &cells {
                let c = if uncertain {
                    door
                } else {
                    grid_cell_i64(grid, "effective", wd, h)
                };
                if c < min_cap {
                    min_cap = c;
                }
                if c > max_cap {
                    max_cap = c;
                }
                cust_sum += grid_cell_f64(grid, "customers", wd, h).unwrap_or(0.0);
            }
            let held_by: Vec<JsonValue> = limits
                .iter()
                .map(|entry| match entry.kind {
                    LimitKind::TheBuilding => JsonValue::Array(vec![js("door")]),
                    LimitKind::CinemaFurniture => JsonValue::Array(vec![js("furniture")]),
                    LimitKind::Staffing => JsonValue::Array(vec![
                        js("staff"),
                        entry.skill.as_ref().map(js).unwrap_or(JsonValue::Null),
                    ]),
                    LimitKind::Registers => JsonValue::Array(vec![
                        js("post"),
                        entry.skill.as_ref().map(js).unwrap_or(JsonValue::Null),
                    ]),
                })
                .collect();

            let mut finding = Map::new();
            finding.insert("kind".to_string(), js("cap"));
            finding.insert(
                "key".to_string(),
                grid.get("key").cloned().unwrap_or(JsonValue::Null),
            );
            finding.insert(
                "site".to_string(),
                grid.get("name").cloned().unwrap_or(JsonValue::Null),
            );
            finding.insert("office".to_string(), jb(office));
            finding.insert("hours".to_string(), ji(cells.len() as i64));
            finding.insert("when".to_string(), hour_phrase(&capped_vec, "; "));
            finding.insert("cap".to_string(), ji(min_cap));
            finding.insert("capTop".to_string(), ji(max_cap));
            finding.insert("basket".to_string(), basket_json.clone());
            finding.insert(
                "throughput".to_string(),
                jf(money(cust_sum * basket_f / 7.0)),
            );
            finding.insert("heldBy".to_string(), JsonValue::Array(held_by));

            match limits[0].kind {
                LimitKind::CinemaFurniture => {
                    let cinema_word = |k: &str| -> JsonValue {
                        match k {
                            "kiosk" => msg_s("sp.py.cinema.kiosks", "ticket kiosks", vec![]),
                            "screen" => msg_s("sp.py.cinema.screens", "cinema screens", vec![]),
                            "projection" => {
                                msg_s("sp.py.cinema.booths", "projection booths", vec![])
                            }
                            "concessions" => msg_s(
                                "sp.py.cinema.registers",
                                "concessions stand registers",
                                vec![],
                            ),
                            other => js(other),
                        }
                    };
                    let items: Vec<JsonValue> = cinema_cap
                        .and_then(|c| c.get("limits"))
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(cinema_word))
                                .collect()
                        })
                        .unwrap_or_default();
                    let items_list = sp_list(&items, " and ");
                    let mut limit_msg = msg_s(
                        "sp.py.cinema.limit",
                        "capacity of the {items}",
                        vec![("items", MsgVal::from_json(&items_list))],
                    );
                    let mut fix_msg = msg_s(
                        "sp.py.cinema.more",
                        "more {items}, with the employee stations staffed",
                        vec![("items", MsgVal::from_json(&items_list))],
                    );
                    let mut limits_n: i64 = 1;
                    let noun_msg =
                        msg_s("sp.py.cinema.capacity", "available cinema capacity", vec![]);
                    let staff_words: Vec<(JsonValue, JsonValue)> = limits
                        .iter()
                        .filter(|e| e.kind == LimitKind::Staffing)
                        .filter_map(|e| {
                            roles_map
                                .get(&e.skill)
                                .map(|r| role_words_for(r, office).staffing)
                        })
                        .collect();
                    if !staff_words.is_empty() {
                        let mut lim_parts = Vec::with_capacity(1 + staff_words.len());
                        lim_parts.push(limit_msg);
                        let mut fix_parts = Vec::with_capacity(1 + staff_words.len());
                        fix_parts.push(fix_msg);
                        for (lw, fw) in staff_words {
                            lim_parts.push(lw);
                            fix_parts.push(fw);
                            limits_n += 1;
                        }
                        limit_msg = sp_list(&lim_parts, " and ");
                        fix_msg = sp_list(&fix_parts, " and ");
                    }
                    finding.insert("limit".to_string(), limit_msg);
                    finding.insert("fix".to_string(), fix_msg);
                    finding.insert("limits".to_string(), ji(limits_n));
                    finding.insert("noun".to_string(), noun_msg);
                }
                LimitKind::TheBuilding => {
                    finding.insert(
                        "limit".to_string(),
                        msg_s("sp.py.limit.building", "the building", vec![]),
                    );
                    finding.insert("fix".to_string(), js(""));
                }
                LimitKind::Staffing | LimitKind::Registers => {
                    let said: Vec<(RoleWords, bool)> = limits
                        .iter()
                        .filter_map(|e| {
                            roles_map
                                .get(&e.skill)
                                .map(|r| (role_words_for(r, office), e.kind == LimitKind::Staffing))
                        })
                        .collect();
                    let lim_items: Vec<JsonValue> = said
                        .iter()
                        .map(|(w, is_staff)| {
                            if *is_staff {
                                w.staffing.0.clone()
                            } else {
                                w.posts.0.clone()
                            }
                        })
                        .collect();
                    let fix_items: Vec<JsonValue> = said
                        .iter()
                        .map(|(w, is_staff)| {
                            if *is_staff {
                                w.staffing.1.clone()
                            } else {
                                w.posts.1.clone()
                            }
                        })
                        .collect();
                    let noun_msg = if said.len() == 1 {
                        sp_station_noun(
                            said[0].0.noun.as_deref(),
                            said[0].0.station_name.as_deref(),
                        )
                    } else {
                        let nouns: Vec<JsonValue> = said
                            .iter()
                            .map(|(w, _)| {
                                let n =
                                    sp_station_noun(w.noun.as_deref(), w.station_name.as_deref());
                                if n.is_null() { sp_counters(office) } else { n }
                            })
                            .collect();
                        sp_list(&nouns, " and ")
                    };
                    finding.insert("limit".to_string(), sp_list(&lim_items, " and "));
                    finding.insert("fix".to_string(), sp_list(&fix_items, " and "));
                    finding.insert("limits".to_string(), ji(said.len() as i64));
                    finding.insert("noun".to_string(), noun_msg);
                }
            }
            out.push(JsonValue::Object(finding));
        }

        if uncertain {
            continue;
        }

        let grid_key = grid.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let wages_here = service_wage.get(grid_key);

        struct BestIdle<'a> {
            wd: usize,
            from: usize,
            to: usize,
            spare: i64,
            staff: i64,
            seen: i64,
            role: &'a JsonValue,
            wage: f64,
        }

        let mut best: Option<BestIdle<'_>> = None;
        let mut runs_here: Vec<IdleRun> = Vec::new();
        let thin_arr = grid.get("thin").and_then(|v| v.as_array());

        for role in role_slice {
            let role_skill = role
                .get("skill")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let role_wage = wages_here
                .and_then(|m| m.get(&role_skill))
                .copied()
                .filter(|&w| w != 0.0);

            for wd in 0..7 {
                if thin_arr
                    .and_then(|a| a.get(wd))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    continue;
                }
                let mut run: Vec<(usize, i64, f64, i64)> = Vec::new();
                for hour in 0..=24 {
                    let seen_opt = if hour < 24 {
                        grid_cell_f64(grid, "customers", wd, hour)
                    } else {
                        None
                    };
                    let on = if hour < 24 {
                        grid_cell_i64(role, "onShift", wd, hour)
                    } else {
                        0
                    };
                    let cap = if hour < 24 {
                        grid_cell_i64(role, "staffed", wd, hour)
                    } else {
                        0
                    };
                    let slack = seen_opt.is_some_and(|seen| {
                        on >= IDLE_STAFF && (cap as f64) > seen.max(0.5) * IDLE_RATIO
                    });
                    if slack {
                        let seen = seen_opt.unwrap();
                        let per_post = if on != 0 {
                            (cap as f64) / (on as f64)
                        } else {
                            0.0
                        };
                        let needed = if per_post != 0.0 {
                            1i64.max((seen / per_post).ceil() as i64)
                        } else {
                            1
                        };
                        run.push((hour, on - needed, seen, on));
                        continue;
                    }
                    if run.len() >= IDLE_RUN
                        && let Some(rwage) = role_wage
                    {
                        let mut idx = 0;
                        while idx < run.len() {
                            let staff_n = run[idx].3;
                            let start_idx = idx;
                            while idx < run.len() && run[idx].3 == staff_n {
                                idx += 1;
                            }
                            let piece = &run[start_idx..idx];
                            let spare: i64 = piece.iter().map(|r| r.1).sum();
                            let words = role_words_for(role, office);
                            let noun = sp_station_noun(
                                words.noun.as_deref(),
                                words.station_name.as_deref(),
                            );
                            runs_here.push(IdleRun {
                                noun,
                                wd,
                                hours: piece.iter().map(|r| r.0).collect(),
                                staff: staff_n,
                                seen: piece.iter().map(|r| r.2).collect(),
                                spare,
                                worth: (spare as f64) * rwage / 7.0,
                            });
                            if best.as_ref().is_none_or(|b| spare > b.spare) {
                                let avg_seen = py_round_int(
                                    piece.iter().map(|r| r.2).sum::<f64>() / (piece.len() as f64),
                                );
                                best = Some(BestIdle {
                                    wd,
                                    from: piece[0].0,
                                    to: piece[piece.len() - 1].0 + 1,
                                    spare,
                                    staff: staff_n,
                                    seen: avg_seen,
                                    role,
                                    wage: rwage,
                                });
                            }
                        }
                    }
                    run.clear();
                }
            }
        }

        if let Some(b) = best {
            let words = role_words_for(b.role, office);
            let noun = sp_station_noun(words.noun.as_deref(), words.station_name.as_deref());
            let mut m = Map::new();
            m.insert("kind".to_string(), js("idle"));
            m.insert(
                "key".to_string(),
                grid.get("key").cloned().unwrap_or(JsonValue::Null),
            );
            m.insert(
                "site".to_string(),
                grid.get("name").cloned().unwrap_or(JsonValue::Null),
            );
            m.insert("office".to_string(), jb(office));
            m.insert("noun".to_string(), noun);
            m.insert("day".to_string(), js(WEEKDAYS[b.wd]));
            m.insert("from".to_string(), ji(b.from as i64));
            m.insert("to".to_string(), ji(b.to as i64));
            m.insert("staff".to_string(), ji(b.staff));
            m.insert("seen".to_string(), ji(b.seen));
            m.insert("spare".to_string(), ji(b.spare));
            m.insert(
                "worth".to_string(),
                jf(money((b.spare as f64) * b.wage / 7.0)),
            );
            m.insert("week".to_string(), idle_week(&runs_here));
            out.push(JsonValue::Object(m));
        }
    }
    out
}

pub fn idle_parts(parts: &[JsonValue], default: &JsonValue) -> JsonValue {
    let mut ranked: Vec<usize> = (0..parts.len()).collect();
    ranked.sort_by(|&a, &b| {
        let sa = parts[a].get("spare").and_then(|v| v.as_i64()).unwrap_or(0);
        let sb = parts[b].get("spare").and_then(|v| v.as_i64()).unwrap_or(0);
        sb.cmp(&sa).then_with(|| a.cmp(&b))
    });
    let mut named: Vec<usize> = ranked.into_iter().take(IDLE_PARTS).collect();
    named.sort_unstable();
    let items: Vec<JsonValue> = named
        .iter()
        .map(|&i| {
            let n = parts[i].get("staff").and_then(|v| v.as_i64()).unwrap_or(0);
            let noun_val = parts[i]
                .get("noun")
                .filter(|v| json_truthy(Some(v)))
                .unwrap_or(default);
            let when_val = parts[i].get("when").unwrap_or(&JsonValue::Null);
            msg_p(
                "sp.py.idle.part",
                "{n} {noun} {when}",
                "{n} {noun} {when}",
                vec![
                    ("n", MsgVal::Int(n)),
                    ("noun", MsgVal::from_json(noun_val)),
                    ("when", MsgVal::from_json(when_val)),
                ],
            )
        })
        .collect();
    let said = sp_list(&items, "; ");
    let more = parts.len().saturating_sub(named.len());
    if more > 0 {
        msg_p(
            "sp.py.idle.more",
            "{parts} (and {n} more)",
            "{parts} (and {n} more)",
            vec![
                ("parts", MsgVal::from_json(&said)),
                ("n", MsgVal::Int(more as i64)),
            ],
        )
    } else {
        said
    }
}
