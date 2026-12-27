use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::mods;
use crate::save::arena::{
    Save, TAG_BOOL, TAG_F32, TAG_F64, TAG_I32, TAG_I64, TAG_OBJ, TAG_STR, Value,
};
use crate::save::names::Names;

use super::data::{ModRules, StaticData};
use super::util::{
    DELIVERY_LOG_SIZE, DEPOT_VAN, DRIVER_DAY_HOURS, FACTORY_TRUCK, FURNITURE_DELIVERY_FEE,
    HOUSE_RULES, HQ_WEEK_HOURS, INSTALL_FEE_PER_M2, MARKETING_TYPES, PALLET_SHELF,
    PALLET_SHELF_BOXES, PLAN_HQ, WORK_COMPUTER_FLAG, address_of, building_row, days_per_year,
    find_markdown_links, hood_key, is_office_type, is_retail_type, item_instances, jb, jf, jf_raw,
    ji, js, money_json, open_hours, placed_items, py_round, site_key, station_groups,
};

const PLAN_KINDS: [&str; 4] = ["retail", "office", "cinema", "theater"];
const FLOOR_PLAN_KINDS: [&str; 5] = ["retail", "office", "warehouse", "cinema", "theater"];
const LOAN_MINIMUM: i64 = 500;
const TUTORIAL_LOAN_FLOOR: i64 = 15500;
const TUTORIAL_LOAN_OBJECTIVE: &str = "tutorial_quest_establish_first_business_objective_1";
const PLAN_SATISFACTION: i64 = 95;
const PRICE_ACCEPTANCE: [f64; 3] = [1.2, 1.4, 1.7];
const OWN_PROFIT_DAYS: usize = 14;
const RAMP: [f64; 5] = [0.55, 0.92, 0.94, 0.97, 0.99];
const RAMP_DAYS: i64 = 5;
const SALES_DAYS: usize = 7;
const MUSIC_FLAG: i64 = 1024;
const SEATING_FLAG: i64 = 4096;
const SINK_FLAG: i64 = 16_777_216;
const TOILET_FLAG: i64 = 33_554_432;
const WORKOUT_VARIETY: usize = 5;
const CAPPED_INITIAL_BUILD: i64 = 2847;
const OFFICE_ALWAYS_ON: i64 = 3;
const OFFICE_FULL_DOOR: i64 = 50;
const OFFICE_DAY: [i64; 2] = [8, 22];
const OFFICE_WEEKEND: [i64; 2] = [6, 0];
const GLOBAL_HOOD: &str = "ba:neighborhood_global";
const CLEANING_STATION: &str = "ba:itemname_cleaningstation";
const SECURITY_LOCKER: &str = "ba:itemname_securityguardlocker";
const SECURITY_CAMERAS: [&str; 2] = [
    "ba:itemname_securitycamera",
    "ba:itemname_securitycameraroof",
];
const VEHICLE_DEALER: (&str, &str, &str) = (
    "General US Trucks",
    "ba:street_seventhavenue#1",
    "ba:neighborhood_industrycity",
);

const LAYOUT_SLOTS: [(&str, (i64, i64, i64)); 13] = [
    ("A1", (121, 75, 61)),
    ("A2", (176, 120, 74)),
    ("B1", (102, 54, 49)),
    ("C1", (290, 225, 84)),
    ("C2", (306, 225, 114)),
    ("D2", (416, 345, 95)),
    ("F1", (158, 96, 82)),
    ("J1", (444, 360, 107)),
    ("K1", (789, 660, 183)),
    ("L1", (294, 204, 114)),
    ("M1", (1296, 1131, 212)),
    ("R1", (2575, 1947, 1019)),
    ("S1", (2356, 1821, 943)),
];

const BANK_PLACES: [(&str, &str, (&str, i64)); 2] = [
    (
        "VantanderBankSettings",
        "Vantander Bank",
        ("ba:street_secondavenue", 6),
    ),
    (
        "JensenCapitalSettings",
        "Jensen Capital",
        ("ba:street_fourthavenue", 17),
    ),
];

#[derive(Clone, Copy, Debug)]
enum PyNum {
    Int(i64),
    Float(f64),
}

impl PyNum {
    fn as_f64(self) -> f64 {
        match self {
            PyNum::Int(i) => i as f64,
            PyNum::Float(f) => f,
        }
    }

    fn to_json(self) -> JsonValue {
        match self {
            PyNum::Int(i) => ji(i),
            PyNum::Float(f) => jf_raw(f),
        }
    }

    fn round_json(self, ndigits: i32) -> JsonValue {
        match self {
            PyNum::Int(i) => ji(i),
            PyNum::Float(f) => jf_raw(py_round(f, ndigits)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum SaveKey {
    Str(String),
    Int(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum OutfitWhy {
    Str(String),
    List(Vec<String>),
}

impl OutfitWhy {
    fn to_json(&self) -> JsonValue {
        match self {
            OutfitWhy::Str(s) => js(s),
            OutfitWhy::List(items) => JsonValue::Array(items.iter().map(js).collect()),
        }
    }
}

#[derive(Clone, Debug)]
struct OutfitLine {
    item: String,
    qty: i64,
    group: &'static str,
    why: OutfitWhy,
}

fn plan_office_wage(skill: &str) -> i64 {
    match skill {
        "ba:skill_lawyer" => 50,
        "ba:skill_programmer" => 36,
        "ba:skill_graphicdesigner" => 35,
        "ba:skill_eventplanner" => 33,
        "ba:skill_travelagent" => 31,
        _ => 0,
    }
}

fn boat_price(kind: i64) -> f64 {
    match kind {
        0 => 3_200_000.0,
        1 => 2_500_000.0,
        2 => 90_000_000.0,
        _ => 0.0,
    }
}

fn bank_place(bank: &str) -> Option<(&'static str, (&'static str, i64))> {
    BANK_PLACES
        .iter()
        .find(|(id, _, _)| *id == bank)
        .map(|(_, name, addr)| (*name, *addr))
}

fn bank_id_by_site(key: &str) -> Option<&'static str> {
    BANK_PLACES.iter().find_map(|(id, _, (st, num))| {
        if format!("{st}#{num}") == key {
            Some(*id)
        } else {
            None
        }
    })
}

fn py_money_json(x: f64) -> JsonValue {
    money_json(if x == 0.0 { 0.0 } else { x })
}

fn val_truthy(save: &Save, v: Value) -> bool {
    match v.tag {
        TAG_BOOL => v.payload != 0,
        TAG_I32 => (v.payload as i32) != 0,
        TAG_I64 => save.big_ints[v.payload as usize] != 0,
        TAG_F32 => f32::from_bits(v.payload) != 0.0,
        TAG_F64 => save.f64s[v.payload as usize] != 0.0,
        TAG_STR => !save.get_str_bytes(v.payload).is_empty(),
        TAG_OBJ => true,
        _ => false,
    }
}

fn json_truthy(v: Option<&JsonValue>) -> bool {
    match v {
        None | Some(JsonValue::Null) => false,
        Some(JsonValue::Bool(b)) => *b,
        Some(JsonValue::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(JsonValue::Array(a)) => !a.is_empty(),
        Some(JsonValue::Object(m)) => !m.is_empty(),
    }
}

fn json_or_zero_int(v: Option<&JsonValue>) -> JsonValue {
    if json_truthy(v) {
        v.cloned().unwrap_or_else(|| ji(0))
    } else {
        ji(0)
    }
}

fn json_round(v: &JsonValue, ndigits: i32) -> JsonValue {
    if let Some(i) = v.as_i64() {
        ji(i)
    } else if let Some(f) = v.as_f64() {
        jf_raw(py_round(f, ndigits))
    } else {
        v.clone()
    }
}

fn json_num_eq(a: Option<&JsonValue>, b: Option<&JsonValue>) -> bool {
    match (a, b) {
        (None | Some(JsonValue::Null), None | Some(JsonValue::Null)) => true,
        (Some(JsonValue::Number(x)), Some(JsonValue::Number(y))) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

fn save_scalar_key(save: &Save, v: Value) -> Option<SaveKey> {
    match v.tag {
        TAG_STR => {
            let s = save.value_as_str(v)?;
            if s.is_empty() {
                None
            } else {
                Some(SaveKey::Str(s.to_string()))
            }
        }
        TAG_I32 | TAG_I64 => {
            let i = save.value_as_i64(v)?;
            if i == 0 { None } else { Some(SaveKey::Int(i)) }
        }
        _ => None,
    }
}

fn save_any_key(save: &Save, v: Value) -> Option<SaveKey> {
    match v.tag {
        TAG_STR => save.value_as_str(v).map(|s| SaveKey::Str(s.to_string())),
        TAG_I32 | TAG_I64 => save.value_as_i64(v).map(SaveKey::Int),
        _ => None,
    }
}

fn save_num(save: &Save, v: Value) -> Option<PyNum> {
    match v.tag {
        TAG_I32 | TAG_I64 => save.value_as_i64(v).map(PyNum::Int),
        TAG_F32 | TAG_F64 => save.value_as_f64(v).map(PyNum::Float),
        _ => None,
    }
}

fn configured_price_num(save: &Save, v: Value) -> Option<PyNum> {
    let num = save_num(save, v)?;
    let f = num.as_f64();
    if !f.is_finite() || f < 0.0 {
        return None;
    }
    Some(match num {
        PyNum::Int(i) => PyNum::Int(i),
        PyNum::Float(fl) => PyNum::Float(py_round(fl, 2)),
    })
}

fn gv_rule_round(save: &Save, gv: Option<u32>, key: &str, ndigits: i32) -> JsonValue {
    let normal = HOUSE_RULES
        .iter()
        .find(|r| r.0 == key)
        .map(|r| r.3)
        .unwrap_or(1.0);
    if let Some(v) = gv.and_then(|g| save.prop_deref(g, key))
        && let Some(num) = save_num(save, v)
        && num.as_f64() != 0.0
    {
        return num.round_json(ndigits);
    }
    jf_raw(py_round(normal, ndigits))
}

fn gv_prop_round_or_float(
    save: &Save,
    gv: Option<u32>,
    key: &str,
    default: f64,
    ndigits: i32,
) -> JsonValue {
    if let Some(v) = gv.and_then(|g| save.prop_deref(g, key))
        && let Some(num) = save_num(save, v)
        && num.as_f64() != 0.0
    {
        return num.round_json(ndigits);
    }
    jf_raw(py_round(default, ndigits))
}

fn gv_prop_or_zero(save: &Save, gv: Option<u32>, key: &str) -> JsonValue {
    if let Some(v) = gv.and_then(|g| save.prop_deref(g, key))
        && let Some(num) = save_num(save, v)
        && num.as_f64() != 0.0
    {
        return num.to_json();
    }
    ji(0)
}

fn layout_of(row: &JsonValue) -> Option<String> {
    if row.get("layoutKnown") == Some(&JsonValue::Bool(false)) {
        return None;
    }
    let t = row.get("t").and_then(|v| v.as_str())?;
    if !FLOOR_PLAN_KINDS.contains(&t) {
        return None;
    }
    let v = row.get("v")?;
    if v.is_null() {
        return None;
    }
    let z = row.get("z").and_then(|x| x.as_str()).unwrap_or("");
    let v_str = if let Some(i) = v.as_i64() {
        i.to_string()
    } else if let Some(s) = v.as_str() {
        s.to_string()
    } else {
        v.to_string()
    };
    Some(format!("{z}{v_str}"))
}

fn vehicle_type(save: &Save, vehicle_obj: u32) -> Option<String> {
    save.prop_str(vehicle_obj, "vehicleTypeName")
        .map(str::to_string)
}

fn item_price(name: &str, paid: Option<f64>, prices: &JsonValue) -> f64 {
    if let Some(p) = paid
        && p != 0.0
    {
        return p;
    }
    prices
        .get("items")
        .and_then(|t| t.get(name))
        .and_then(|r| r.get("p"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
}

fn setup_cost_furniture_fee(
    lines: &[OutfitLine],
    sqm: f64,
    prices: &JsonValue,
) -> (JsonValue, JsonValue) {
    let mut furniture = 0.0;
    for line in lines {
        let p = item_price(&line.item, None, prices);
        for _ in 0..line.qty {
            furniture += p;
        }
    }
    let fee = (INSTALL_FEE_PER_M2 as f64) * sqm;
    (py_money_json(furniture), py_money_json(fee))
}

fn initial_customers(
    build_at_start: Option<i64>,
    size_cap: Option<&JsonValue>,
    type_slug: &str,
    sqm: f64,
    products: &[String],
    demand_curves: &JsonValue,
) -> PyNum {
    if build_at_start.unwrap_or(0) >= CAPPED_INITIAL_BUILD {
        if let Some(cap_val) = size_cap {
            if let Some(i) = cap_val.as_i64()
                && i > 0
            {
                return PyNum::Int(i);
            }
            if let Some(f) = cap_val.as_f64()
                && f > 0.0
            {
                return PyNum::Float(f);
            }
        }
        return PyNum::Int(0);
    }
    let Some(curve) = demand_curves.get("types").and_then(|t| t.get(type_slug)) else {
        return PyNum::Int(0);
    };
    let ratios = demand_curves.get("items");
    let primary: HashSet<&str> = curve
        .get("p")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
        .unwrap_or_default();
    let mut best = 0.0f64;
    for name in products {
        if primary.contains(name.as_str()) {
            let r = ratios
                .and_then(|m| m.get(name.as_str()))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            if r > best {
                best = r;
            }
        }
    }
    PyNum::Float(best * sqm)
}

fn plan_initial(
    build_at_start: Option<i64>,
    model: Option<&str>,
    size_cap: Option<&JsonValue>,
    type_slug: &str,
    sqm: f64,
    products: &[String],
    demand_curves: &JsonValue,
) -> PyNum {
    let build = if model == Some("office") {
        Some(CAPPED_INITIAL_BUILD)
    } else {
        build_at_start
    };
    initial_customers(build, size_cap, type_slug, sqm, products, demand_curves)
}

pub fn optimal_providers(default_price: f64) -> i64 {
    if default_price == 0.0 {
        return 7;
    }
    ((1300.0 / default_price).sqrt().ceil() as i64).min(7)
}

fn cheapest_material(materials: &JsonValue, kind: i64) -> Option<(f64, JsonValue, String)> {
    let obj = materials.as_object()?;
    let mut best: Option<(f64, JsonValue, String)> = None;
    for (uuid, m) in obj {
        if m.get("t").and_then(|v| v.as_i64()) != Some(kind) || !json_truthy(m.get("b")) {
            continue;
        }
        let Some(p_val) = m.get("p") else {
            continue;
        };
        let Some(p) = p_val.as_f64() else {
            continue;
        };
        if p <= 0.0 {
            continue;
        }
        let better = match &best {
            None => true,
            Some((bp, _, bu)) => p
                .total_cmp(bp)
                .then_with(|| uuid.as_str().cmp(bu.as_str()))
                .is_lt(),
        };
        if better {
            best = Some((p, p_val.clone(), uuid.clone()));
        }
    }
    best
}

pub fn decor_route(
    elements: i64,
    floor_slots: i64,
    wall_slots: i64,
    materials: &JsonValue,
    target: i64,
) -> Option<JsonValue> {
    if elements == 0 || (floor_slots == 0 && wall_slots == 0) {
        return None;
    }
    if target <= 0 {
        let mut m = Map::new();
        m.insert("floors".to_string(), ji(0));
        m.insert("walls".to_string(), ji(0));
        m.insert("floor".to_string(), JsonValue::Null);
        m.insert("wall".to_string(), JsonValue::Null);
        m.insert("cost".to_string(), ji(0));
        m.insert("score".to_string(), ji(0));
        return Some(JsonValue::Object(m));
    }
    let floor = cheapest_material(materials, 1);
    let wall = cheapest_material(materials, 2);
    let mut kinds: Vec<(f64, i64, bool)> = Vec::new();
    if let Some((p, _, _)) = &floor {
        kinds.push((*p, floor_slots, true));
    }
    if let Some((p, _, _)) = &wall {
        kinds.push((*p, wall_slots, false));
    }
    kinds.sort_by(|a, b| a.0.total_cmp(&b.0));
    let slots = floor_slots + wall_slots;
    let mut painted_floor = 0i64;
    let mut painted_wall = 0i64;
    let mut spend = 0.0f64;
    for (price, room, is_floor) in kinds {
        for _ in 0..room {
            let cur_score = (((spend / (elements as f64)).min(100.0)
                + (100 * (painted_floor + painted_wall)) as f64 / (slots as f64))
                / 2.0)
                .floor() as i64;
            if cur_score >= target {
                break;
            }
            if is_floor {
                painted_floor += 1;
            } else {
                painted_wall += 1;
            }
            spend += price;
        }
    }
    let score = (((spend / (elements as f64)).min(100.0)
        + (100 * (painted_floor + painted_wall)) as f64 / (slots as f64))
        / 2.0)
        .floor() as i64;
    if score < target {
        return None;
    }
    let mut m = Map::new();
    m.insert("floors".to_string(), ji(painted_floor));
    m.insert("walls".to_string(), ji(painted_wall));
    m.insert(
        "floor".to_string(),
        if painted_floor > 0 {
            floor.as_ref().map(|x| js(&x.2)).unwrap_or(JsonValue::Null)
        } else {
            JsonValue::Null
        },
    );
    m.insert(
        "wall".to_string(),
        if painted_wall > 0 {
            wall.as_ref().map(|x| js(&x.2)).unwrap_or(JsonValue::Null)
        } else {
            JsonValue::Null
        },
    );
    m.insert(
        "floorPrice".to_string(),
        floor
            .as_ref()
            .map(|x| x.1.clone())
            .unwrap_or(JsonValue::Null),
    );
    m.insert(
        "wallPrice".to_string(),
        wall.as_ref()
            .map(|x| x.1.clone())
            .unwrap_or(JsonValue::Null),
    );
    m.insert("cost".to_string(), py_money_json(spend));
    m.insert("score".to_string(), ji(score));
    Some(JsonValue::Object(m))
}

fn decor_routes(
    elements: i64,
    floor_slots: i64,
    wall_slots: i64,
    materials: &JsonValue,
) -> Map<String, JsonValue> {
    let mut routes = Map::new();
    if elements == 0 || (floor_slots == 0 && wall_slots == 0) {
        return routes;
    }
    let floor = cheapest_material(materials, 1);
    let wall = cheapest_material(materials, 2);
    let mut kinds: Vec<(f64, i64, bool)> = Vec::new();
    if let Some((p, _, _)) = &floor {
        kinds.push((*p, floor_slots, true));
    }
    if let Some((p, _, _)) = &wall {
        kinds.push((*p, wall_slots, false));
    }
    kinds.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total = floor_slots + wall_slots;
    let mut painted_floor = 0i64;
    let mut painted_wall = 0i64;
    let mut spend = 0.0f64;
    let mut last = 0i64;
    for (price, room, is_floor) in kinds {
        for _ in 0..room {
            if is_floor {
                painted_floor += 1;
            } else {
                painted_wall += 1;
            }
            spend += price;
            let score = (((spend / (elements as f64)).min(100.0)
                + (100 * (painted_floor + painted_wall)) as f64 / (total as f64))
                / 2.0)
                .floor() as i64;
            if score > last {
                let mut m = Map::new();
                m.insert("floors".to_string(), ji(painted_floor));
                m.insert("walls".to_string(), ji(painted_wall));
                m.insert(
                    "floor".to_string(),
                    if painted_floor > 0 {
                        floor.as_ref().map(|x| js(&x.2)).unwrap_or(JsonValue::Null)
                    } else {
                        JsonValue::Null
                    },
                );
                m.insert(
                    "wall".to_string(),
                    if painted_wall > 0 {
                        wall.as_ref().map(|x| js(&x.2)).unwrap_or(JsonValue::Null)
                    } else {
                        JsonValue::Null
                    },
                );
                m.insert(
                    "floorPrice".to_string(),
                    floor
                        .as_ref()
                        .map(|x| x.1.clone())
                        .unwrap_or(JsonValue::Null),
                );
                m.insert(
                    "wallPrice".to_string(),
                    wall.as_ref()
                        .map(|x| x.1.clone())
                        .unwrap_or(JsonValue::Null),
                );
                m.insert("cost".to_string(), py_money_json(spend));
                m.insert("score".to_string(), ji(score));
                routes.insert(score.to_string(), JsonValue::Object(m));
                last = score;
            }
            if score >= 100 {
                return routes;
            }
        }
    }
    routes
}

pub fn works_in(facts: Option<&JsonValue>, kind: &str) -> bool {
    if kind.is_empty() {
        return true;
    }
    let Some(f) = facts else {
        return true;
    };
    let only_ok = match f.get("o").and_then(|v| v.as_array()) {
        Some(arr) if !arr.is_empty() => arr.iter().any(|v| v.as_str() == Some(kind)),
        _ => true,
    };
    let no_ok = match f.get("no").and_then(|v| v.as_array()) {
        Some(arr) => !arr.iter().any(|v| v.as_str() == Some(kind)),
        None => true,
    };
    only_ok && no_ok
}

struct OutfitTypeCache {
    kind: String,
    sold_cache: HashMap<(String, bool), bool>,
    mount_cache: HashMap<String, Vec<String>>,
    cost_cache: HashMap<String, f64>,
}

struct OutfitCatalogue<'a> {
    furniture: Option<&'a Map<String, JsonValue>>,
    table: Option<&'a Map<String, JsonValue>>,
    flag_items: HashMap<i64, Vec<String>>,
    displays: HashMap<String, Vec<String>>,
    flag_queries: HashMap<i64, Vec<String>>,
    types: HashMap<String, OutfitTypeCache>,
}

impl<'a> OutfitCatalogue<'a> {
    fn new(rules: &'a JsonValue, prices: &'a JsonValue) -> Self {
        let furniture = rules.get("furniture").and_then(|v| v.as_object());
        let table = prices.get("items").and_then(|v| v.as_object());
        let mut flag_items: HashMap<i64, Vec<String>> = HashMap::new();
        let mut displays: HashMap<String, Vec<String>> = HashMap::new();
        if let Some(tbl) = table {
            for (name, row) in tbl {
                let mut bits = row.get("t").and_then(|v| v.as_i64()).unwrap_or(0);
                while bits > 0 {
                    let bit = bits.isolate_lowest_one();
                    flag_items.entry(bit).or_default().push(name.clone());
                    bits -= bit;
                }
            }
        }
        if let Some(furn) = furniture {
            for (name, facts) in furn {
                if facts.get("c").and_then(|v| v.as_f64()).unwrap_or(0.0) > 0.0
                    && let Some(arr) = facts.get("h").and_then(|v| v.as_array())
                {
                    let mut seen = HashSet::new();
                    for pv in arr {
                        if let Some(product) = pv.as_str()
                            && seen.insert(product)
                        {
                            displays
                                .entry(product.to_string())
                                .or_default()
                                .push(name.clone());
                        }
                    }
                }
            }
        }
        Self {
            furniture,
            table,
            flag_items,
            displays,
            flag_queries: HashMap::new(),
            types: HashMap::new(),
        }
    }

    fn flagged(&mut self, mask: i64) -> Vec<String> {
        if mask > 0 && (mask & (mask - 1)) == 0 {
            return self.flag_items.get(&mask).cloned().unwrap_or_default();
        }
        if let Some(cached) = self.flag_queries.get(&mask) {
            return cached.clone();
        }
        let mut out = Vec::new();
        if let Some(tbl) = self.table {
            for (n, row) in tbl {
                if (row.get("t").and_then(|v| v.as_i64()).unwrap_or(0) & mask) != 0 {
                    out.push(n.clone());
                }
            }
        }
        self.flag_queries.insert(mask, out.clone());
        out
    }

    fn ensure_type(&mut self, slug: &str) {
        if !self.types.contains_key(slug) {
            let kind = slug.strip_prefix("ba:businesstype_").unwrap_or(slug);
            self.types.insert(
                slug.to_string(),
                OutfitTypeCache {
                    kind: kind.to_string(),
                    sold_cache: HashMap::new(),
                    mount_cache: HashMap::new(),
                    cost_cache: HashMap::new(),
                },
            );
        }
    }

    fn price(&self, name: &str) -> f64 {
        self.table
            .and_then(|t| t.get(name))
            .and_then(|r| r.get("p"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
    }

    fn flags(&self, name: &str) -> i64 {
        self.table
            .and_then(|t| t.get(name))
            .and_then(|r| r.get("t"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
    }

    fn facts(&self, name: &str) -> Option<&'a JsonValue> {
        self.furniture.and_then(|f| f.get(name))
    }

    fn sold(&mut self, slug: &str, name: &str, typed: bool) -> bool {
        self.ensure_type(slug);
        let key = (name.to_string(), typed);
        if let Some(&res) = self.types[slug].sold_cache.get(&key) {
            return res;
        }
        let kind = self.types[slug].kind.clone();
        let facts = self.facts(name);
        let has_vendors = facts
            .and_then(|f| f.get("v"))
            .and_then(|v| v.as_array())
            .is_some_and(|a| !a.is_empty());
        let fits = facts.and_then(|f| f.get("bt")).and_then(|v| v.as_array());
        let fits_ok = !typed
            || fits.is_none_or(|a| a.is_empty())
            || fits.is_some_and(|a| a.iter().any(|v| v.as_str() == Some(kind.as_str())));
        let result = self.price(name) > 0.0 && has_vendors && works_in(facts, &kind) && fits_ok;
        self.types
            .get_mut(slug)
            .unwrap()
            .sold_cache
            .insert(key, result);
        result
    }

    fn mounts(&mut self, slug: &str, name: &str) -> Vec<String> {
        self.ensure_type(slug);
        if let Some(cached) = self.types[slug].mount_cache.get(name) {
            return cached.clone();
        }
        let kind = self.types[slug].kind.clone();
        let facts = self.facts(name);
        let groups_vec: Vec<Vec<String>> =
            match facts.and_then(|f| f.get("m")).and_then(|v| v.as_array()) {
                Some(arr) if !arr.is_empty() => {
                    if arr[0].is_array() {
                        arr.iter()
                            .map(|g| {
                                g.as_array()
                                    .map(|ga| {
                                        ga.iter()
                                            .filter_map(|x| x.as_str().map(str::to_string))
                                            .collect()
                                    })
                                    .unwrap_or_default()
                            })
                            .collect()
                    } else {
                        vec![
                            arr.iter()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect(),
                        ]
                    }
                }
                _ => Vec::new(),
            };
        let stores: HashSet<String> = facts
            .and_then(|f| f.get("v"))
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let mut out = Vec::new();
        for group in groups_vec {
            let mut under: Vec<String> = Vec::new();
            for m in group {
                if self.sold(slug, &m, true) {
                    under.push(m);
                }
            }
            let by_bt: Vec<String> = under
                .iter()
                .filter(|m| {
                    self.facts(m)
                        .and_then(|f| f.get("bt"))
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(kind.as_str())))
                })
                .cloned()
                .collect();
            let chosen = if !by_bt.is_empty() {
                by_bt
            } else {
                let by_store: Vec<String> = under
                    .iter()
                    .filter(|m| {
                        self.facts(m)
                            .and_then(|f| f.get("v"))
                            .and_then(|v| v.as_array())
                            .is_some_and(|a| {
                                a.iter()
                                    .filter_map(|x| x.as_str())
                                    .any(|s| stores.contains(s))
                            })
                    })
                    .cloned()
                    .collect();
                if !by_store.is_empty() {
                    by_store
                } else {
                    under
                }
            };
            if let Some(best) = chosen.into_iter().min_by(|a, b| {
                self.price(a)
                    .total_cmp(&self.price(b))
                    .then_with(|| a.cmp(b))
            }) {
                out.push(best);
            }
        }
        self.types
            .get_mut(slug)
            .unwrap()
            .mount_cache
            .insert(name.to_string(), out.clone());
        out
    }

    fn unit_cost(&mut self, slug: &str, name: &str) -> f64 {
        self.ensure_type(slug);
        if let Some(&c) = self.types[slug].cost_cache.get(name) {
            return c;
        }
        let under = self.mounts(slug, name);
        let cost = self.price(name) + under.iter().map(|u| self.price(u)).sum::<f64>();
        self.types
            .get_mut(slug)
            .unwrap()
            .cost_cache
            .insert(name.to_string(), cost);
        cost
    }

    fn cheapest(&mut self, slug: &str, names: &[String], typed: bool) -> Option<String> {
        let mut best: Option<(f64, String)> = None;
        for n in names {
            if !self.sold(slug, n, typed) {
                continue;
            }
            let c = self.unit_cost(slug, n);
            let better = match &best {
                None => true,
                Some((bc, bn)) => c.total_cmp(bc).then_with(|| n.cmp(bn)).is_lt(),
            };
            if better {
                best = Some((c, n.clone()));
            }
        }
        best.map(|(_, n)| n)
    }

    fn sized(
        &mut self,
        slug: &str,
        names: &[String],
        cap: i64,
        typed: bool,
    ) -> (Option<String>, i64) {
        let unique: BTreeSet<&String> = names.iter().collect();
        let mut best: Option<((f64, f64, String), String, i64)> = None;
        for n in unique {
            if !self.sold(slug, n, typed) {
                continue;
            }
            let rate = self
                .facts(n)
                .and_then(|f| f.get("c"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let qty = if rate != 0.0 && cap != 0 {
                (((cap as f64) / rate).ceil() as i64).max(1)
            } else {
                1
            };
            let cost = (qty as f64) * self.unit_cost(slug, n);
            let key = (cost, -rate, n.clone());
            let better = match &best {
                None => true,
                Some((bk, _, _)) => key
                    .0
                    .total_cmp(&bk.0)
                    .then_with(|| key.1.total_cmp(&bk.1))
                    .then_with(|| key.2.cmp(&bk.2))
                    .is_lt(),
            };
            if better {
                best = Some((key, n.clone(), qty));
            }
        }
        match best {
            Some((_, n, q)) => (Some(n), q),
            None => (None, 0),
        }
    }
}

fn facts_x_has(facts: Option<&JsonValue>, tag: &str) -> bool {
    facts
        .and_then(|f| f.get("x"))
        .and_then(|v| v.as_array())
        .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(tag)))
}

fn cheapest_cover(need: i64, pieces: &BTreeMap<String, (i64, f64)>) -> Vec<(String, i64)> {
    if need <= 0 || pieces.is_empty() {
        return Vec::new();
    }
    let max_places = pieces.values().map(|(p, _)| *p).max().unwrap_or(0);
    let top = (need + max_places) as usize;
    let mut best: Vec<(f64, Option<String>)> = vec![(f64::INFINITY, None); top + 1];
    best[0] = (0.0, None);
    for total in 1..=top {
        for (name, &(places, price)) in pieces {
            let pl = places as usize;
            if pl <= total && best[total - pl].0 + price < best[total].0 {
                best[total] = (best[total - pl].0 + price, Some(name.clone()));
            }
        }
    }
    let mut best_total = need as usize;
    for n in (need as usize)..=top {
        if best[n].0 < best[best_total].0 {
            best_total = n;
        }
    }
    let mut counts: BTreeMap<String, i64> = BTreeMap::new();
    let mut cur = best_total;
    while cur > 0 {
        let Some(ref name) = best[cur].1 else {
            break;
        };
        *counts.entry(name.clone()).or_insert(0) += 1;
        cur -= pieces[name].0 as usize;
    }
    counts.into_iter().collect()
}

fn outfit_lines_inner(
    type_slug: &str,
    rules: &JsonValue,
    cap: i64,
    sqm: f64,
    copied: Option<&[(String, i64, Vec<String>)]>,
    catalogue: &mut OutfitCatalogue<'_>,
) -> Vec<OutfitLine> {
    let t = rules.get("types").and_then(|m| m.get(type_slug));
    let furniture = rules.get("furniture").and_then(|m| m.as_object());
    let products = rules.get("products").and_then(|m| m.as_object());
    catalogue.ensure_type(type_slug);
    let kind = catalogue.types[type_slug].kind.clone();

    let mut lines: Vec<OutfitLine> = Vec::new();

    let add_line = |lines: &mut Vec<OutfitLine>,
                    catalogue: &mut OutfitCatalogue<'_>,
                    item: Option<String>,
                    qty: i64,
                    group: &'static str,
                    why: OutfitWhy| {
        let Some(item) = item else {
            return;
        };
        if item.is_empty() || qty <= 0 {
            return;
        }
        lines.push(OutfitLine {
            item: item.clone(),
            qty,
            group,
            why,
        });
        for under in catalogue.mounts(type_slug, &item) {
            lines.push(OutfitLine {
                item: under,
                qty,
                group,
                why: OutfitWhy::Str("mount".to_string()),
            });
        }
    };

    let mut shelf_products: Vec<String> = Vec::new();
    if type_slug == PLAN_HQ {
        let flagged = catalogue.flagged(WORK_COMPUTER_FLAG);
        let comp = catalogue.cheapest(type_slug, &flagged, true);
        let sk_len = t
            .and_then(|x| x.get("sk"))
            .and_then(|v| v.as_array())
            .map(|a| a.len() as i64)
            .unwrap_or(0);
        add_line(
            &mut lines,
            catalogue,
            comp,
            sk_len,
            "staff",
            OutfitWhy::Str("workcomputer".to_string()),
        );
    }

    if let Some(reqs) = t.and_then(|x| x.get("rq")).and_then(|v| v.as_array()) {
        for req in reqs {
            if json_truthy(req.get("any")) || json_truthy(req.get("lic")) {
                continue;
            }
            let names: Vec<String> = if let Some(arr) = req.get("i").and_then(|v| v.as_array())
                && !arr.is_empty()
            {
                let furn_names: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .filter(|n| furniture.is_some_and(|f| f.contains_key(*n)))
                    .map(str::to_string)
                    .collect();
                if furn_names.is_empty() {
                    for v in arr {
                        if let Some(n) = v.as_str()
                            && products.is_some_and(|p| p.contains_key(n))
                        {
                            shelf_products.push(n.to_string());
                        }
                    }
                    continue;
                }
                furn_names
            } else if let Some(mask) = req.get("t").and_then(|v| v.as_i64())
                && mask != 0
            {
                catalogue
                    .flagged(mask)
                    .into_iter()
                    .filter(|n| furniture.is_some_and(|f| f.contains_key(n)))
                    .collect()
            } else {
                continue;
            };
            let name = req
                .get("n")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if let Some(sq) = req.get("sq").and_then(|v| v.as_f64())
                && sq != 0.0
            {
                let item = catalogue.cheapest(type_slug, &names, true);
                let mx = req
                    .get("mx")
                    .and_then(|v| v.as_i64())
                    .filter(|&v| v != 0)
                    .unwrap_or(1);
                let qty = if sqm != 0.0 {
                    ((sqm / sq).ceil() as i64).min(mx)
                } else {
                    1
                };
                add_line(
                    &mut lines,
                    catalogue,
                    item,
                    qty.max(1),
                    "req",
                    OutfitWhy::Str(name),
                );
                continue;
            }
            let (item, qty) = catalogue.sized(type_slug, &names, cap, true);
            add_line(
                &mut lines,
                catalogue,
                item.clone(),
                1,
                "req",
                OutfitWhy::Str(name.clone()),
            );
            if qty > 1 {
                add_line(
                    &mut lines,
                    catalogue,
                    item,
                    qty - 1,
                    "cap",
                    OutfitWhy::Str(name),
                );
            }
        }
    }

    let demands: Vec<String> = t
        .and_then(|x| x.get("dm"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|pair| {
                    let pa = pair.as_array()?;
                    let d = pa.first()?.as_str()?;
                    let w = pa.get(1)?.as_f64()?;
                    if w > 0.0 { Some(d.to_string()) } else { None }
                })
                .collect()
        })
        .unwrap_or_default();

    for demand in &demands {
        if demand == "music" {
            if !lines
                .iter()
                .any(|l| (catalogue.flags(&l.item) & MUSIC_FLAG) != 0)
            {
                let pool: Vec<String> = catalogue
                    .flagged(MUSIC_FLAG)
                    .into_iter()
                    .filter(|n| furniture.is_some_and(|f| f.contains_key(n)))
                    .collect();
                let item = catalogue.cheapest(type_slug, &pool, false);
                add_line(
                    &mut lines,
                    catalogue,
                    item,
                    1,
                    "dem",
                    OutfitWhy::Str(demand.clone()),
                );
            }
        } else if demand == "seating" {
            if !lines
                .iter()
                .any(|l| (catalogue.flags(&l.item) & SEATING_FLAG) != 0)
            {
                let pool: Vec<String> = catalogue
                    .flagged(SEATING_FLAG)
                    .into_iter()
                    .filter(|n| furniture.is_some_and(|f| f.contains_key(n)))
                    .collect();
                let item = catalogue.cheapest(type_slug, &pool, false);
                add_line(
                    &mut lines,
                    catalogue,
                    item,
                    1,
                    "dem",
                    OutfitWhy::Str(demand.clone()),
                );
            }
        } else if demand == "sink" {
            if !lines
                .iter()
                .any(|l| (catalogue.flags(&l.item) & SINK_FLAG) != 0)
            {
                let pool: Vec<String> = catalogue
                    .flagged(SINK_FLAG)
                    .into_iter()
                    .filter(|n| furniture.is_some_and(|f| f.contains_key(n)))
                    .collect();
                let item = catalogue.cheapest(type_slug, &pool, false);
                add_line(
                    &mut lines,
                    catalogue,
                    item,
                    1,
                    "dem",
                    OutfitWhy::Str(demand.clone()),
                );
            }
        } else if demand == "employeeuniforms" {
            if !lines
                .iter()
                .any(|l| facts_x_has(catalogue.facts(&l.item), "uniform"))
            {
                let pool: Vec<String> = furniture
                    .map(|f| {
                        f.iter()
                            .filter(|(_, fv)| facts_x_has(Some(*fv), "uniform"))
                            .map(|(k, _)| k.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                let item = catalogue.cheapest(type_slug, &pool, false);
                add_line(
                    &mut lines,
                    catalogue,
                    item,
                    1,
                    "dem",
                    OutfitWhy::Str(demand.clone()),
                );
            }
        } else if demand == "toilet" || demand == "toiletprivacy" {
            if !lines
                .iter()
                .any(|l| (catalogue.flags(&l.item) & TOILET_FLAG) != 0)
            {
                let private = demands.iter().any(|d| d == "toiletprivacy");
                let pool: Vec<String> = catalogue
                    .flagged(TOILET_FLAG)
                    .into_iter()
                    .filter(|n| {
                        furniture.is_some_and(|f| f.contains_key(n))
                            && (!private || facts_x_has(catalogue.facts(n), "privacy"))
                    })
                    .collect();
                let why = if private && demands.iter().any(|d| d == "toilet") {
                    "toilet+privacy".to_string()
                } else {
                    demand.clone()
                };
                let item = catalogue.cheapest(type_slug, &pool, false);
                add_line(&mut lines, catalogue, item, 1, "dem", OutfitWhy::Str(why));
            }
        } else if demand == "workoutvariety" {
            let trained: HashSet<i64> = lines
                .iter()
                .filter_map(|l| {
                    catalogue
                        .facts(&l.item)
                        .and_then(|f| f.get("wt"))
                        .and_then(|v| v.as_i64())
                })
                .collect();
            let wt_items: BTreeSet<String> = furniture
                .map(|f| {
                    f.iter()
                        .filter(|(_, fv)| fv.get("wt").is_some_and(|v| !v.is_null()))
                        .map(|(k, _)| k.clone())
                        .collect()
                })
                .unwrap_or_default();
            let mut offer: HashMap<i64, ((f64, String), String)> = HashMap::new();
            for n in wt_items {
                if !catalogue.sold(type_slug, &n, true) {
                    continue;
                }
                let Some(wt) = catalogue
                    .facts(&n)
                    .and_then(|f| f.get("wt"))
                    .and_then(|v| v.as_i64())
                else {
                    continue;
                };
                if trained.contains(&wt) {
                    continue;
                }
                let key = (catalogue.unit_cost(type_slug, &n), n.clone());
                let replace = match offer.get(&wt) {
                    None => true,
                    Some((cur, _)) => key
                        .0
                        .total_cmp(&cur.0)
                        .then_with(|| key.1.cmp(&cur.1))
                        .is_lt(),
                };
                if replace {
                    offer.insert(wt, (key, n));
                }
            }
            let mut ranked: Vec<((f64, String), String)> = offer.into_values().collect();
            ranked.sort_by(|a, b| {
                a.0.0
                    .total_cmp(&b.0.0)
                    .then_with(|| a.0.1.cmp(&b.0.1))
                    .then_with(|| a.1.cmp(&b.1))
            });
            let need = WORKOUT_VARIETY.saturating_sub(trained.len());
            for (_, n) in ranked.into_iter().take(need) {
                add_line(
                    &mut lines,
                    catalogue,
                    Some(n),
                    1,
                    "dem",
                    OutfitWhy::Str(demand.clone()),
                );
            }
        }
    }

    let b_kind = t.and_then(|x| x.get("b")).and_then(|v| v.as_str());
    if matches!(b_kind, Some("cinema" | "theater")) && cap != 0 {
        let mut seats: Vec<String> = Vec::new();
        if let Some(furn) = furniture {
            for (n, fv) in furn {
                let st = fv.get("st").and_then(|v| v.as_i64()).unwrap_or(0);
                let bt_has = fv
                    .get("bt")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(kind.as_str())));
                if st > 0 && bt_has && catalogue.sold(type_slug, n, true) {
                    seats.push(n.clone());
                }
            }
        }
        if !seats.is_empty() {
            let screen_sum: i64 = lines
                .iter()
                .filter(|l| l.why == OutfitWhy::Str("cinemascreen".to_string()))
                .map(|l| l.qty)
                .sum();
            let screens = if screen_sum == 0 { 1 } else { screen_sum };
            let mut pieces: BTreeMap<String, (i64, f64)> = BTreeMap::new();
            for n in seats {
                let st = catalogue
                    .facts(&n)
                    .and_then(|f| f.get("st"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let uc = catalogue.unit_cost(type_slug, &n);
                pieces.insert(n, (st, uc));
            }
            let need_per_screen = ((cap as f64) / (screens as f64)).ceil() as i64;
            for (seat, qty) in cheapest_cover(need_per_screen, &pieces) {
                add_line(
                    &mut lines,
                    catalogue,
                    Some(seat),
                    screens * qty,
                    "cap",
                    OutfitWhy::Str("seats".to_string()),
                );
            }
        }
    }

    let mut covered: HashSet<String> = HashSet::new();
    if let Some(copied_rows) = copied {
        for (item, qty, held_products) in copied_rows {
            let why = if held_products.is_empty() {
                OutfitWhy::Str("storage".to_string())
            } else {
                OutfitWhy::List(held_products.clone())
            };
            add_line(
                &mut lines,
                catalogue,
                Some(item.clone()),
                *qty,
                "shelf",
                why,
            );
            for p in held_products {
                covered.insert(p.clone());
            }
        }
    }

    let mut main_order: Vec<String> = Vec::new();
    let mut main_map: HashMap<String, f64> = HashMap::new();
    if let Some(items_arr) = t.and_then(|x| x.get("i")).and_then(|v| v.as_array()) {
        for pair in items_arr {
            if let Some(pa) = pair.as_array()
                && let Some(p) = pa.first().and_then(|v| v.as_str())
            {
                let imp = pa.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0);
                if !main_map.contains_key(p) {
                    main_order.push(p.to_string());
                }
                main_map.insert(p.to_string(), imp);
            }
        }
    }
    let fee_slug = t.and_then(|x| x.get("f")).and_then(|v| v.as_str());
    let fee_wk_slug = t.and_then(|x| x.get("fw")).and_then(|v| v.as_str());
    let shelf_product_set: HashSet<&str> = shelf_products.iter().map(String::as_str).collect();

    let mut shelves: Vec<(String, i64, Vec<String>)> = Vec::new();
    let mut shelf_idx: HashMap<String, usize> = HashMap::new();
    for p in main_order.iter().chain(shelf_products.iter()) {
        let row = products.and_then(|m| m.get(p));
        if covered.contains(p)
            || json_truthy(row.and_then(|r| r.get("s")))
            || json_truthy(row.and_then(|r| r.get("k")))
            || fee_slug == Some(p.as_str())
            || fee_wk_slug == Some(p.as_str())
        {
            continue;
        }
        let shows = catalogue.displays.get(p).cloned().unwrap_or_default();
        let (mut item, mut qty) = catalogue.sized(type_slug, &shows, cap, true);
        if item.is_none()
            && (main_map.get(p).copied().unwrap_or(0.0) >= 1.0
                || shelf_product_set.contains(p.as_str()))
        {
            (item, qty) = catalogue.sized(type_slug, &shows, cap, false);
        }
        let Some(item_name) = item else {
            continue;
        };
        if let Some(&idx) = shelf_idx.get(&item_name) {
            shelves[idx].1 += qty;
            shelves[idx].2.push(p.clone());
        } else {
            shelf_idx.insert(item_name.clone(), shelves.len());
            shelves.push((item_name, qty, vec![p.clone()]));
        }
    }
    for (item, qty, held_products) in shelves {
        add_line(
            &mut lines,
            catalogue,
            Some(item),
            qty,
            "shelf",
            OutfitWhy::List(held_products),
        );
    }

    let has_scale = lines
        .iter()
        .any(|l| facts_x_has(catalogue.facts(&l.item), "scale"));
    let has_weighted = lines.iter().any(|l| {
        l.group == "shelf"
            && match &l.why {
                OutfitWhy::List(ps) => ps.iter().any(|p| {
                    json_truthy(products.and_then(|m| m.get(p)).and_then(|r| r.get("wg")))
                }),
                OutfitWhy::Str(_) => false,
            }
    });
    if json_truthy(t.and_then(|x| x.get("ss"))) && !has_scale && has_weighted {
        let pool: Vec<String> = furniture
            .map(|f| {
                f.iter()
                    .filter(|(_, fv)| facts_x_has(Some(*fv), "scale"))
                    .map(|(k, _)| k.clone())
                    .collect()
            })
            .unwrap_or_default();
        let item = catalogue.cheapest(type_slug, &pool, false);
        add_line(
            &mut lines,
            catalogue,
            item,
            1,
            "req",
            OutfitWhy::Str("scale".to_string()),
        );
    }

    lines
}

pub fn outfit_lines(
    type_slug: &str,
    rules: &JsonValue,
    prices: &JsonValue,
    cap: i64,
    sqm: f64,
    copied: Option<&[(String, i64, Vec<String>)]>,
) -> Vec<JsonValue> {
    let mut catalogue = OutfitCatalogue::new(rules, prices);
    outfit_lines_inner(type_slug, rules, cap, sqm, copied, &mut catalogue)
        .into_iter()
        .map(|l| {
            let mut m = Map::new();
            m.insert("item".to_string(), js(l.item));
            m.insert("qty".to_string(), ji(l.qty));
            m.insert("group".to_string(), js(l.group));
            m.insert("why".to_string(), l.why.to_json());
            JsonValue::Object(m)
        })
        .collect()
}

fn expansion_displays_inner(
    type_slug: &str,
    rules: &JsonValue,
    catalogue: &mut OutfitCatalogue<'_>,
) -> Map<String, JsonValue> {
    catalogue.ensure_type(type_slug);
    let t = rules.get("types").and_then(|m| m.get(type_slug));
    let products = rules.get("products").and_then(|m| m.as_object());
    let fee_slug = t.and_then(|x| x.get("f")).and_then(|v| v.as_str());
    let fee_wk_slug = t.and_then(|x| x.get("fw")).and_then(|v| v.as_str());
    let has_ss = json_truthy(t.and_then(|x| x.get("ss")));

    let kit = |catalogue: &mut OutfitCatalogue<'_>, item: &str| -> Vec<JsonValue> {
        let mut out = vec![JsonValue::Array(vec![js(item), ji(1)])];
        for m in catalogue.mounts(type_slug, item) {
            out.push(JsonValue::Array(vec![js(m), ji(1)]));
        }
        out
    };

    let mut out = Map::new();
    let Some(items_arr) = t.and_then(|x| x.get("i")).and_then(|v| v.as_array()) else {
        return out;
    };
    for pair in items_arr {
        let Some(pa) = pair.as_array() else {
            continue;
        };
        let Some(product) = pa.first().and_then(|v| v.as_str()) else {
            continue;
        };
        let impact = pa.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let row = products.and_then(|m| m.get(product));
        if impact <= 0.0
            || json_truthy(row.and_then(|r| r.get("s")))
            || json_truthy(row.and_then(|r| r.get("k")))
            || fee_slug == Some(product)
            || fee_wk_slug == Some(product)
        {
            continue;
        }
        let mut extra: Vec<JsonValue> = Vec::new();
        if has_ss && json_truthy(row.and_then(|r| r.get("wg"))) {
            let candidates: Vec<String> = catalogue
                .furniture
                .map(|f| {
                    f.iter()
                        .filter(|(_, fv)| facts_x_has(Some(*fv), "scale"))
                        .map(|(k, _)| k.clone())
                        .collect()
                })
                .unwrap_or_default();
            let best_scale = catalogue.cheapest(type_slug, &candidates, false);
            let Some(scale_item) = best_scale else {
                continue;
            };
            extra = kit(catalogue, &scale_item);
        }
        let mut shows = catalogue.displays.get(product).cloned().unwrap_or_default();
        shows.sort();
        let mut options = Vec::new();
        for item in shows {
            if catalogue.sold(type_slug, &item, false) {
                let cap_val = catalogue
                    .facts(&item)
                    .and_then(|f| f.get("c"))
                    .cloned()
                    .unwrap_or(JsonValue::Null);
                let mut opt = Map::new();
                opt.insert("capacity".to_string(), cap_val);
                opt.insert("lines".to_string(), JsonValue::Array(kit(catalogue, &item)));
                opt.insert("extra".to_string(), JsonValue::Array(extra.clone()));
                options.push(JsonValue::Object(opt));
            }
        }
        if !options.is_empty() {
            out.insert(product.to_string(), JsonValue::Array(options));
        }
    }
    out
}

fn plan_extra(kind: &str, taken: &HashSet<String>, rules: &JsonValue) -> Vec<(String, f64)> {
    let Some(listed) = rules
        .get("types")
        .and_then(|t| t.get(kind))
        .and_then(|t| t.get("i"))
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };
    let mut extra: Vec<(String, f64)> = Vec::new();
    for pair in listed {
        if let Some(pa) = pair.as_array()
            && let Some(slug) = pa.first().and_then(|v| v.as_str())
            && let Some(w_val) = pa.get(1)
            && !w_val.is_boolean()
            && let Some(weight) = w_val.as_f64()
            && weight > 0.0
            && weight < 1.0
            && !taken.contains(slug)
        {
            extra.push((slug.to_string(), weight));
        }
    }
    extra.sort_by(|a, b| b.1.total_cmp(&a.1));
    extra
}

fn outfit_optional_inner(
    type_slug: &str,
    rules: &JsonValue,
    lines: &[OutfitLine],
    catalogue: &mut OutfitCatalogue<'_>,
) -> Vec<OutfitLine> {
    catalogue.ensure_type(type_slug);
    let held: HashSet<String> = lines.iter().map(|l| l.item.clone()).collect();
    let mut out: Vec<OutfitLine> = Vec::new();

    let add_opt = |out: &mut Vec<OutfitLine>,
                   catalogue: &mut OutfitCatalogue<'_>,
                   item: String,
                   qty: i64,
                   why: OutfitWhy| {
        out.push(OutfitLine {
            item: item.clone(),
            qty,
            group: "opt",
            why,
        });
        for under in catalogue.mounts(type_slug, &item) {
            out.push(OutfitLine {
                item: under,
                qty,
                group: "opt",
                why: OutfitWhy::Str("mount".to_string()),
            });
        }
    };

    if catalogue.sold(type_slug, CLEANING_STATION, true) && !held.contains(CLEANING_STATION) {
        add_opt(
            &mut out,
            catalogue,
            CLEANING_STATION.to_string(),
            1,
            OutfitWhy::Str("cleaning".to_string()),
        );
    }
    if catalogue.sold(type_slug, SECURITY_LOCKER, true) {
        if !held.contains(SECURITY_LOCKER) {
            add_opt(
                &mut out,
                catalogue,
                SECURITY_LOCKER.to_string(),
                1,
                OutfitWhy::Str("security".to_string()),
            );
        }
        let cam_list: Vec<String> = SECURITY_CAMERAS.iter().map(|s| (*s).to_string()).collect();
        let has_cam = SECURITY_CAMERAS.iter().any(|c| held.contains(*c));
        if !has_cam && let Some(cam) = catalogue.cheapest(type_slug, &cam_list, true) {
            add_opt(
                &mut out,
                catalogue,
                cam,
                1,
                OutfitWhy::Str("security".to_string()),
            );
        }
    }

    let products = rules.get("products").and_then(|m| m.as_object());
    let mut shelved: HashSet<String> = HashSet::new();
    for line in lines {
        if let OutfitWhy::List(ps) = &line.why {
            for p in ps {
                shelved.insert(p.clone());
            }
        }
    }
    let mut shelves: Vec<(String, Vec<String>)> = Vec::new();
    let mut shelf_idx: HashMap<String, usize> = HashMap::new();
    for (product, _) in plan_extra(type_slug, &shelved, rules) {
        let row = products.and_then(|m| m.get(&product));
        if json_truthy(row.and_then(|r| r.get("s"))) || json_truthy(row.and_then(|r| r.get("k"))) {
            continue;
        }
        let shows = catalogue
            .displays
            .get(&product)
            .cloned()
            .unwrap_or_default();
        if let Some(best) = catalogue.cheapest(type_slug, &shows, false) {
            if let Some(&idx) = shelf_idx.get(&best) {
                shelves[idx].1.push(product);
            } else {
                shelf_idx.insert(best.clone(), shelves.len());
                shelves.push((best, vec![product]));
            }
        }
    }
    for (item, held_products) in shelves {
        let qty = held_products.len() as i64;
        add_opt(
            &mut out,
            catalogue,
            item,
            qty,
            OutfitWhy::List(held_products),
        );
    }
    out
}

pub fn plan_layout(row: &JsonValue, static_data: &StaticData) -> Option<String> {
    if row.get("layoutKnown") == Some(&JsonValue::Bool(false)) {
        return None;
    }
    if row.get("layout").is_some() || row.get("size").is_some() {
        if let Some(layout) = row.get("layout").and_then(|v| v.as_str())
            && !layout.is_empty()
        {
            return Some(layout.to_string());
        }
        let key_str = row.get("key").and_then(|v| v.as_str()).unwrap_or("");
        if let Some((street, number)) = key_str.split_once('#')
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
            && let Ok(num) = number.parse::<i64>()
            && let Some(found) = static_data.buildings.get(&(street.to_string(), num))
        {
            return plan_layout(found, static_data);
        }
        return row
            .get("size")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    let z = row
        .get("z")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    let v = row.get("v").filter(|x| !x.is_null());
    let base = layout_of(row);
    if let (Some(zs), Some(vv)) = (z, v)
        && base.is_none()
    {
        let vs = if let Some(i) = vv.as_i64() {
            i.to_string()
        } else if let Some(s) = vv.as_str() {
            s.to_string()
        } else {
            vv.to_string()
        };
        return Some(format!("{zs}{vs}"));
    }
    base.or_else(|| z.map(str::to_string))
}

fn layout_slots(
    save: &Save,
    regs_list: &[u32],
    prices: &JsonValue,
    mod_rules: &ModRules,
) -> HashMap<String, (i64, i64, i64)> {
    let materials = prices.get("materials").and_then(|m| m.as_object());
    let mut out: HashMap<String, (i64, i64, i64)> = LAYOUT_SLOTS
        .iter()
        .map(|&(k, v)| (k.to_string(), v))
        .collect();
    for &reg in regs_list {
        let Some(row) = building_row(save, reg, mod_rules) else {
            continue;
        };
        let Some(layout) = layout_of(row) else {
            continue;
        };
        let designs = save.prop_items(reg, "interiorDesigns");
        let mut floors = 0i64;
        let mut walls = 0i64;
        for design in &designs {
            if design.tag != TAG_OBJ {
                continue;
            }
            for slot in save.prop_items(design.payload, "materials") {
                if slot.tag != TAG_OBJ {
                    continue;
                }
                let kind = save
                    .prop_str(slot.payload, "MaterialID")
                    .and_then(|id| materials.and_then(|m| m.get(id)))
                    .and_then(|m| m.get("t"))
                    .and_then(|v| v.as_i64());
                if kind == Some(1) {
                    floors += 1;
                } else if kind == Some(2) {
                    walls += 1;
                }
            }
        }
        if !designs.is_empty() && floors > 0 {
            out.insert(layout, (designs.len() as i64, floors, walls));
        }
    }
    out
}

fn copied_shelving(
    save: &Save,
    reg_obj: u32,
    type_slug: &str,
    rules: &JsonValue,
) -> Vec<(String, i64, Vec<String>)> {
    let furniture = rules.get("furniture").and_then(|m| m.as_object());
    let sells: HashSet<&str> = rules
        .get("types")
        .and_then(|t| t.get(type_slug))
        .and_then(|t| t.get("i"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|pair| pair.as_array()?.first()?.as_str())
                .collect()
        })
        .unwrap_or_default();
    let counts = placed_items(save, reg_obj);
    let mut keys: Vec<&String> = counts.keys().collect();
    keys.sort();
    let mut out = Vec::new();
    for name in keys {
        let facts = furniture.and_then(|f| f.get(name));
        let mut holds: Vec<String> = facts
            .and_then(|f| f.get("h"))
            .and_then(|v| v.as_array())
            .map(|arr| {
                let mut set: BTreeSet<String> = BTreeSet::new();
                for v in arr {
                    if let Some(p) = v.as_str()
                        && sells.contains(p)
                    {
                        set.insert(p.to_string());
                    }
                }
                set.into_iter().collect()
            })
            .unwrap_or_default();
        holds.sort();
        if !holds.is_empty() || facts_x_has(facts, "storage") {
            out.push((name.clone(), counts[name], holds));
        }
    }
    out
}

pub fn required_placed(
    placed: &HashMap<String, i64>,
    type_slug: &str,
    rules: &JsonValue,
    prices: &JsonValue,
    sqm: Option<f64>,
    available: Option<&HashSet<String>>,
    stocked: Option<&HashSet<String>>,
) -> Vec<JsonValue> {
    let t = rules.get("types").and_then(|m| m.get(type_slug));
    let furniture = rules.get("furniture").and_then(|m| m.as_object());
    let table = prices.get("items").and_then(|m| m.as_object());
    let sells: HashSet<String> = t
        .and_then(|x| x.get("i"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|pair| pair.as_array()?.first()?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let kind = type_slug
        .strip_prefix("ba:businesstype_")
        .unwrap_or(type_slug);

    let holding = |prods: &HashSet<String>| -> i64 {
        placed
            .iter()
            .filter(|(name, _)| {
                furniture
                    .and_then(|f| f.get(name.as_str()))
                    .and_then(|fv| fv.get("h"))
                    .and_then(|v| v.as_array())
                    .is_some_and(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str())
                            .any(|p| prods.contains(p))
                    })
            })
            .map(|(_, &n)| n)
            .sum()
    };

    let mut out: Vec<JsonValue> = Vec::new();
    let mut seen_scale = false;
    if let Some(reqs) = t.and_then(|x| x.get("rq")).and_then(|v| v.as_array()) {
        for req in reqs {
            if json_truthy(req.get("lic")) {
                continue;
            }
            let req_name = req.get("n").and_then(|v| v.as_str()).unwrap_or("");
            if req_name == "scale" {
                seen_scale = true;
            }
            if json_truthy(req.get("any")) {
                let mut have = holding(&sells);
                if have == 0 && available.is_some_and(|av| sells.iter().any(|p| av.contains(p))) {
                    have = 1;
                }
                out.push(JsonValue::Array(vec![js(req_name), ji(1), ji(have)]));
                continue;
            }
            if let Some(arr) = req.get("i").and_then(|v| v.as_array())
                && !arr.is_empty()
                && arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .any(|n| furniture.is_none_or(|f| !f.contains_key(n)))
            {
                let req_prods: HashSet<&str> = arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .filter(|n| furniture.is_none_or(|f| !f.contains_key(*n)))
                    .collect();
                let mut have: i64 = arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .filter(|n| furniture.is_some_and(|f| f.contains_key(*n)))
                    .filter_map(|n| placed.get(n))
                    .sum();
                if have == 0
                    && req_prods.iter().any(|&p| {
                        available.is_some_and(|av| av.contains(p))
                            || stocked.is_some_and(|st| st.contains(p))
                    })
                {
                    have = 1;
                }
                out.push(JsonValue::Array(vec![js(req_name), ji(1), ji(have)]));
                continue;
            }
            let names: HashSet<String> = if let Some(arr) = req.get("i").and_then(|v| v.as_array())
                && !arr.is_empty()
            {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            } else if let Some(mask) = req.get("t").and_then(|v| v.as_i64())
                && mask != 0
            {
                placed
                    .keys()
                    .filter(|n| {
                        let bits = table
                            .and_then(|tb| tb.get(n.as_str()))
                            .and_then(|r| r.get("t"))
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0);
                        (bits & mask) != 0
                    })
                    .cloned()
                    .collect()
            } else {
                continue;
            };
            let mut need = 1i64;
            if let Some(sq) = req.get("sq").and_then(|v| v.as_f64())
                && sq != 0.0
            {
                need = match sqm {
                    Some(m) if m != 0.0 => ((m / sq).ceil() as i64).max(1),
                    _ => 1,
                };
                if let Some(mx) = req.get("mx").and_then(|v| v.as_i64())
                    && mx != 0
                {
                    need = need.min(mx);
                }
            }
            let have: i64 = names
                .iter()
                .filter_map(|n| {
                    let count = placed.get(n)?;
                    if works_in(furniture.and_then(|f| f.get(n.as_str())), kind) {
                        Some(*count)
                    } else {
                        None
                    }
                })
                .sum();
            out.push(JsonValue::Array(vec![js(req_name), ji(need), ji(have)]));
        }
    }

    let produce: HashSet<String> = rules
        .get("products")
        .and_then(|m| m.as_object())
        .map(|pm| {
            pm.iter()
                .filter(|(_, row)| json_truthy(row.get("wg")))
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();
    if json_truthy(t.and_then(|x| x.get("ss"))) && !seen_scale {
        let sells_produce: HashSet<String> = sells.intersection(&produce).cloned().collect();
        let any_held = holding(&sells_produce) != 0;
        let any_avail = sells_produce.iter().any(|p| {
            available.is_some_and(|av| av.contains(p)) || stocked.is_some_and(|st| st.contains(p))
        });
        if any_held || any_avail {
            let have: i64 = placed
                .iter()
                .filter(|(name, _)| {
                    facts_x_has(furniture.and_then(|f| f.get(name.as_str())), "scale")
                })
                .map(|(_, &n)| n)
                .sum();
            out.push(JsonValue::Array(vec![js("scale"), ji(1), ji(have)]));
        }
    }
    out
}

fn stocked_products(save: &Save, reg_obj: u32, furniture: &JsonValue) -> HashSet<String> {
    let mut out = HashSet::new();
    let furn = furniture.as_object();
    for item_obj in item_instances(save, reg_obj) {
        let shows: HashSet<&str> = save
            .prop_str(item_obj, "itemName")
            .and_then(|n| furn.and_then(|f| f.get(n)))
            .and_then(|fv| fv.get("h"))
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();
        if shows.is_empty() {
            continue;
        }
        for cargo in save.prop_items(item_obj, "cargoInstances") {
            if cargo.tag != TAG_OBJ {
                continue;
            }
            if let Some(cname) = save.prop_str(cargo.payload, "itemName")
                && shows.contains(cname)
                && save.prop_f64(cargo.payload, "amount").unwrap_or(0.0) > 0.0
            {
                out.insert(cname.to_string());
            }
        }
    }
    out
}

fn opened_stores(
    save: &Save,
    regs: &HashMap<String, u32>,
    businesses: &[JsonValue],
    types: &Map<String, JsonValue>,
    rules: &JsonValue,
    prices: &JsonValue,
    mod_rules: &ModRules,
) -> Map<String, JsonValue> {
    let mut out = Map::new();
    let table = prices.get("items").and_then(|m| m.as_object());
    let empty_obj = JsonValue::Object(Map::new());
    let furniture = rules.get("furniture").unwrap_or(&empty_obj);
    for b in businesses {
        let Some(bkey) = b.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(&reg) = regs.get(bkey) else {
            continue;
        };
        let Some(type_slug) = b.get("typeSlug").and_then(|v| v.as_str()) else {
            continue;
        };
        if !types.contains_key(type_slug)
            || b.get("status").and_then(|v| v.as_str()) == Some("vacant")
        {
            continue;
        }
        let placed = placed_items(save, reg);
        let available: HashSet<String> = save
            .prop_items(reg, "cachedAvailableProducts")
            .into_iter()
            .filter_map(|v| save.value_as_str(v).map(str::to_string))
            .collect();
        let stocked = stocked_products(save, reg, furniture);
        let sqm = building_row(save, reg, mod_rules)
            .and_then(|r| r.get("m"))
            .and_then(|v| v.as_f64());
        let seating = placed.keys().any(|n| {
            let bits = table
                .and_then(|tb| tb.get(n.as_str()))
                .and_then(|r| r.get("t"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            (bits & SEATING_FLAG) != 0
        });
        let mut sells_sorted: Vec<String> = available.iter().cloned().collect();
        sells_sorted.sort();
        let mut entry = Map::new();
        entry.insert("placed".to_string(), ji(placed.values().sum()));
        entry.insert(
            "req".to_string(),
            JsonValue::Array(required_placed(
                &placed,
                type_slug,
                rules,
                prices,
                sqm,
                Some(&available),
                Some(&stocked),
            )),
        );
        entry.insert("seating".to_string(), jb(seating));
        entry.insert(
            "sells".to_string(),
            JsonValue::Array(sells_sorted.into_iter().map(js).collect()),
        );
        out.insert(bkey.to_string(), JsonValue::Object(entry));
    }
    out
}

fn store_market(
    save: &Save,
    rules: &JsonValue,
    items: &HashSet<String>,
    mpm: f64,
    agent: i64,
    mod_rules: &ModRules,
) -> Map<String, JsonValue> {
    let products = rules.get("products").and_then(|m| m.as_object());
    let mut idx: HashMap<String, f64> = HashMap::new();
    let mut sellers: HashMap<(String, String), i64> = HashMap::new();
    let mut last_sold: HashMap<(String, String), Option<i64>> = HashMap::new();
    for entry in save.root_items("productMarketEntries") {
        if entry.tag != TAG_OBJ {
            continue;
        }
        let Some(name) = save.prop_str(entry.payload, "itemName") else {
            continue;
        };
        if !items.contains(name) {
            continue;
        }
        let imp_idx = save
            .prop_f64(entry.payload, "importPriceIndex")
            .filter(|&x| x != 0.0)
            .unwrap_or(1.0);
        idx.insert(name.to_string(), imp_idx);
        for val in save.prop_items(entry.payload, "demandValues") {
            if val.tag != TAG_OBJ {
                continue;
            }
            let Some(hood) = save.prop_str(val.payload, "neighborhood") else {
                continue;
            };
            if hood.is_empty() || hood == GLOBAL_HOOD {
                continue;
            }
            let prov = save.prop_f64(val.payload, "providers").unwrap_or(0.0) as i64;
            sellers.insert((name.to_string(), hood.to_string()), prov);
            let last = save.prop_deref(val.payload, "lastDaySold").and_then(|v| {
                if matches!(v.tag, TAG_I32 | TAG_I64 | TAG_F32 | TAG_F64) {
                    save.value_as_f64(v).map(|f| f as i64)
                } else {
                    None
                }
            });
            last_sold.insert((name.to_string(), hood.to_string()), last);
        }
    }

    let mut rival_sells: HashSet<(String, String)> = HashSet::new();
    let mut lowest: HashMap<(String, String), PyNum> = HashMap::new();
    for reg_val in save.root_items("BuildingRegistrations") {
        if reg_val.tag != TAG_OBJ {
            continue;
        }
        let reg = reg_val.payload;
        if save.prop_str(reg, "BusinessName").is_none_or(str::is_empty)
            || save
                .prop_deref(reg, "temporarilyClosed")
                .is_some_and(|v| val_truthy(save, v))
        {
            continue;
        }
        let Some(hood) = hood_key(building_row(save, reg, mod_rules)) else {
            continue;
        };
        let stocked: HashSet<String> = save
            .prop_items(reg, "cachedAvailableProducts")
            .into_iter()
            .filter_map(|v| save.value_as_str(v).map(str::to_string))
            .filter(|n| items.contains(n))
            .collect();
        let rented = save
            .prop_deref(reg, "RentedByPlayer")
            .is_some_and(|v| val_truthy(save, v));
        for line in save.prop_items(reg, "retailPrices") {
            if line.tag != TAG_OBJ {
                continue;
            }
            let Some(name) = save.prop_str(line.payload, "itemName") else {
                continue;
            };
            if !stocked.contains(name) && !(rented && items.contains(name)) {
                continue;
            }
            if let Some(pv) = save.prop_deref(line.payload, "price")
                && let Some(price) = configured_price_num(save, pv)
                && price.as_f64() != 0.0
            {
                let key = (name.to_string(), hood.clone());
                match lowest.get(&key) {
                    Some(existing) if price.as_f64() >= existing.as_f64() => {}
                    _ => {
                        lowest.insert(key, price);
                    }
                }
            }
        }
        if save
            .prop_deref(reg, "businessOwnerRivalId")
            .is_some_and(|v| val_truthy(save, v))
        {
            for name in stocked {
                rival_sells.insert((name, hood.clone()));
            }
        }
    }

    let discount = 1.0 - 0.25 * (agent.clamp(0, 100) as f64) / 100.0;
    let today = save.root_day().unwrap_or(0);
    let mut hoods_set: BTreeSet<String> = BTreeSet::new();
    for (_, h) in sellers.keys() {
        hoods_set.insert(h.clone());
    }
    for (_, h) in lowest.keys() {
        hoods_set.insert(h.clone());
    }
    let hoods: Vec<String> = hoods_set.into_iter().collect();

    let mut ordered_items: Vec<&String> = items.iter().collect();
    ordered_items.sort();
    let mut out = Map::new();
    for name in ordered_items {
        let row = products.and_then(|m| m.get(name));
        let p_val = json_or_zero_int(row.and_then(|r| r.get("p")));
        let p_f64 = p_val.as_f64().unwrap_or(0.0);
        let r_factor = mods::factor(name, mod_rules.seasons_cal.as_ref(), today);
        let r_json = if r_factor == 1.0 {
            json_or_zero_int(row.and_then(|r| r.get("r")))
        } else {
            let base = row
                .and_then(|r| r.get("r"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let eff = if base == 0.0 { 1.0 } else { base };
            jf_raw(py_round(eff * r_factor, 6))
        };
        let w_f64 = row
            .and_then(|r| r.get("w"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let cost = py_round(
            w_f64 * idx.get(name).copied().unwrap_or(1.0) * mpm * discount,
            4,
        );
        let mut hood_map = Map::new();
        for hood in &hoods {
            let k = (name.clone(), hood.clone());
            let prov = sellers.get(&k).copied().unwrap_or(0);
            let rival = i64::from(rival_sells.contains(&k));
            let low = lowest
                .get(&k)
                .map(|n| n.to_json())
                .unwrap_or(JsonValue::Null);
            let ls = last_sold
                .get(&k)
                .copied()
                .flatten()
                .map(ji)
                .unwrap_or(JsonValue::Null);
            hood_map.insert(
                hood.clone(),
                JsonValue::Array(vec![ji(prov), ji(rival), low, ls]),
            );
        }
        let mut m = Map::new();
        m.insert("p".to_string(), p_val);
        m.insert("r".to_string(), r_json);
        m.insert(
            "d".to_string(),
            json_or_zero_int(row.and_then(|r| r.get("d"))),
        );
        m.insert(
            "s".to_string(),
            json_or_zero_int(row.and_then(|r| r.get("s"))),
        );
        m.insert("opt".to_string(), ji(optimal_providers(p_f64)));
        m.insert("cost".to_string(), jf_raw(cost));
        if let Some(only) = row.and_then(|r| r.get("l"))
            && json_truthy(Some(only))
        {
            m.insert("only".to_string(), only.clone());
        }
        m.insert("hoods".to_string(), JsonValue::Object(hood_map));
        out.insert(name.clone(), JsonValue::Object(m));
    }
    out
}

fn size_cap_json(row: &JsonValue, caps: &JsonValue) -> Option<JsonValue> {
    if let Some(lc) = row.get("layoutCapacity") {
        return Some(lc.clone());
    }
    let t = row.get("t").and_then(|v| v.as_str())?;
    let kind = caps.get(t)?.as_object()?;
    let z = row
        .get("z")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    let v = row.get("v").filter(|x| !x.is_null());
    if let (Some(zs), Some(vv)) = (z, v) {
        let code = if let Some(i) = vv.as_i64() {
            format!("{zs}{i}")
        } else if let Some(s) = vv.as_str() {
            format!("{zs}{s}")
        } else {
            format!("{zs}{vv}")
        };
        if let Some(exact) = kind.get(&code)
            && !exact.is_null()
        {
            return Some(exact.clone());
        }
    }
    z.and_then(|zs| kind.get(zs)).cloned()
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn own_shops(
    save: &Save,
    regs: &HashMap<String, u32>,
    businesses: &[JsonValue],
    grids: &[JsonValue],
    stmt_history: &[(i64, HashMap<(String, i64), u32>)],
    market: &Map<String, JsonValue>,
    caps: &JsonValue,
    day: i64,
    models: &HashMap<String, Option<&'static str>>,
    static_data: &StaticData,
    mod_rules: &ModRules,
) -> Map<String, JsonValue> {
    let mut hours: HashMap<&str, &JsonValue> = HashMap::new();
    let mut staffed: HashMap<&str, &JsonValue> = HashMap::new();
    for g in grids {
        if let Some(k) = g.get("key").and_then(|v| v.as_str()) {
            if let Some(op) = g.get("open") {
                hours.insert(k, op);
            }
            if json_truthy(g.get("office"))
                && let Some(st) = g.get("staffed")
            {
                staffed.insert(k, st);
            }
        }
    }
    let build_at_start = save.root_i64("buildNumberAtStart");
    let empty_obj = JsonValue::Object(Map::new());
    let mut grouped_order: Vec<String> = Vec::new();
    let mut grouped: HashMap<String, Vec<JsonValue>> = HashMap::new();

    for b in businesses {
        let Some(bkey) = b.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        let status = b.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let Some(&reg) = regs.get(bkey) else {
            continue;
        };
        if status != "retail" && status != "office" {
            continue;
        }
        let Some(slug) = b.get("typeSlug").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(addr) = address_of(save, reg) else {
            continue;
        };
        let row = mod_rules.buildings.get(&addr).unwrap_or(&empty_obj);
        let opened = b.get("opened").and_then(|v| v.as_i64()).unwrap_or(0);
        let mut orders: HashMap<i64, u32> = HashMap::new();
        for e in save.prop_items(reg, "orderHistory") {
            if e.tag == TAG_OBJ
                && let Some(dn) = save.prop_i64(e.payload, "dayNumber")
            {
                orders.insert(dn, e.payload);
            }
        }
        let mut sold_on: Vec<i64> = Vec::new();
        for (d, by) in stmt_history {
            if *d >= opened
                && let Some(&st_obj) = by.get(&addr)
                && save.prop_f64(st_obj, "TotalSales").unwrap_or(0.0) > 0.0
            {
                sold_on.push(*d);
            }
        }
        for (&d, &ord_obj) in &orders {
            if d >= opened
                && save.prop_items(ord_obj, "itemSales").into_iter().any(|s| {
                    s.tag == TAG_OBJ && save.prop_f64(s.payload, "amountSold").unwrap_or(0.0) > 0.0
                })
            {
                sold_on.push(d);
            }
        }
        let first = sold_on.into_iter().min().unwrap_or(opened + 1);
        let mut by_day: HashMap<i64, u32> = HashMap::new();
        for (d, by) in stmt_history {
            if *d > first
                && *d < day
                && let Some(&st_obj) = by.get(&addr)
            {
                by_day.insert(*d, st_obj);
            }
        }
        let mut days: Vec<i64> = by_day
            .keys()
            .copied()
            .filter(|d| orders.contains_key(d))
            .collect();
        days.sort_unstable();
        if days.len() > OWN_PROFIT_DAYS {
            days = days[days.len() - OWN_PROFIT_DAYS..].to_vec();
        }
        if days.len() < 3 {
            continue;
        }
        let mut cost = 0.0f64;
        for &d in &days {
            let ord_obj = orders[&d];
            for sale in save.prop_items(ord_obj, "itemSales") {
                if sale.tag != TAG_OBJ {
                    continue;
                }
                let amt = save.prop_f64(sale.payload, "amountSold").unwrap_or(0.0);
                let item_cost = save
                    .prop_str(sale.payload, "itemName")
                    .and_then(|n| market.get(n))
                    .and_then(|m| m.get("cost"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                cost += amt * item_cost;
            }
        }
        let n = days.len() as f64;
        let mut total = 0.0f64;
        let mut marketing_sum = 0.0f64;
        for &d in &days {
            let st_obj = by_day[&d];
            let mkt = save.prop_f64(st_obj, "MarketingExpenses").unwrap_or(0.0);
            marketing_sum += mkt;
            total += save.prop_f64(st_obj, "TotalSales").unwrap_or(0.0)
                - save.prop_f64(st_obj, "SalaryExpenses").unwrap_or(0.0)
                - save.prop_f64(st_obj, "RentExpenses").unwrap_or(0.0)
                - mkt
                - save.prop_f64(st_obj, "LicensingFees").unwrap_or(0.0);
        }
        let door = size_cap_json(row, caps);
        let model = models.get(slug).copied().flatten();
        let avail_products: Vec<String> = save
            .prop_items(reg, "cachedAvailableProducts")
            .into_iter()
            .filter_map(|v| save.value_as_str(v).map(str::to_string))
            .collect();
        let sqm = row.get("m").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let initial = plan_initial(
            build_at_start,
            model,
            door.as_ref(),
            slug,
            sqm,
            &avail_products,
            &static_data.demand_curves,
        );
        let mut rec = Map::new();
        rec.insert("key".to_string(), js(bkey));
        rec.insert(
            "hood".to_string(),
            b.get("neighbourhood").cloned().unwrap_or(JsonValue::Null),
        );
        rec.insert(
            "layout".to_string(),
            plan_layout(row, static_data)
                .map(js)
                .unwrap_or(JsonValue::Null),
        );
        rec.insert(
            "m2".to_string(),
            row.get("m").cloned().unwrap_or(JsonValue::Null),
        );
        rec.insert("cap".to_string(), door.unwrap_or(JsonValue::Null));
        rec.insert("initial".to_string(), initial.round_json(4));
        rec.insert("promo".to_string(), json_or_zero_int(b.get("promotion")));
        rec.insert("marketing".to_string(), py_money_json(marketing_sum / n));
        rec.insert(
            "open".to_string(),
            hours.get(bkey).copied().cloned().unwrap_or(JsonValue::Null),
        );
        rec.insert(
            "sat".to_string(),
            b.get("satisfaction")
                .and_then(|s| s.get("overall"))
                .cloned()
                .unwrap_or(JsonValue::Null),
        );
        rec.insert("actual".to_string(), py_money_json((total - cost) / n));
        rec.insert("days".to_string(), ji(days.len() as i64));
        if days[0] - first < RAMP_DAYS {
            rec.insert(
                "k".to_string(),
                JsonValue::Array(days.iter().map(|&d| ji(d - first)).collect()),
            );
        }
        if model == Some("office")
            && let Some(&st_val) = staffed.get(bkey)
            && json_truthy(Some(st_val))
        {
            rec.insert("staffed".to_string(), st_val.clone());
        }
        if !grouped.contains_key(slug) {
            grouped_order.push(slug.to_string());
        }
        grouped
            .entry(slug.to_string())
            .or_default()
            .push(JsonValue::Object(rec));
    }

    let mut out = Map::new();
    for slug in grouped_order {
        let mut rows = grouped.remove(&slug).unwrap_or_default();
        rows.sort_by(|a, b| {
            let ka = a.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let kb = b.get("key").and_then(|v| v.as_str()).unwrap_or("");
            ka.cmp(kb)
        });
        out.insert(slug, JsonValue::Array(rows));
    }
    out
}

fn own_sales(
    save: &Save,
    regs: &HashMap<String, u32>,
    businesses: &[JsonValue],
    market: &Map<String, JsonValue>,
    day: i64,
) -> Map<String, JsonValue> {
    let mut by_hood: BTreeMap<String, Map<String, JsonValue>> = BTreeMap::new();
    for b in businesses {
        let Some(bkey) = b.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(&reg) = regs.get(bkey) else {
            continue;
        };
        let Some(hood) = b
            .get("neighbourhood")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if b.get("status").and_then(|v| v.as_str()) != Some("retail") {
            continue;
        }
        let all_recent: Vec<u32> = save
            .prop_items(reg, "orderHistory")
            .into_iter()
            .filter_map(|e| {
                if e.tag != TAG_OBJ {
                    return None;
                }
                let dn = save.prop_i64(e.payload, "dayNumber").unwrap_or(day);
                if dn < day { Some(e.payload) } else { None }
            })
            .collect();
        let start = all_recent.len().saturating_sub(SALES_DAYS);
        let recent = &all_recent[start..];
        if recent.is_empty() {
            continue;
        }
        let mut units: BTreeMap<String, f64> = BTreeMap::new();
        let mut takings: HashMap<String, f64> = HashMap::new();
        for &entry in recent {
            for sale in save.prop_items(entry, "itemSales") {
                if sale.tag != TAG_OBJ {
                    continue;
                }
                if let Some(name) = save.prop_str(sale.payload, "itemName")
                    && market.contains_key(name)
                {
                    *units.entry(name.to_string()).or_insert(0.0) +=
                        save.prop_f64(sale.payload, "amountSold").unwrap_or(0.0);
                    *takings.entry(name.to_string()).or_insert(0.0) +=
                        save.prop_f64(sale.payload, "totalPrice").unwrap_or(0.0);
                }
            }
        }
        let recent_len = recent.len() as f64;
        for (name, u) in units {
            if u <= 0.0 {
                continue;
            }
            let t = takings.get(&name).copied().unwrap_or(0.0);
            let mcost = market
                .get(&name)
                .and_then(|m| m.get("cost"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let per_unit = t / u - mcost;
            let row = JsonValue::Array(vec![
                js(bkey),
                jf_raw(py_round(u / recent_len, 2)),
                jf_raw(py_round(per_unit, 2)),
            ]);
            let hood_map = by_hood.entry(hood.to_string()).or_default();
            let list = hood_map
                .entry(name)
                .or_insert_with(|| JsonValue::Array(Vec::new()));
            if let Some(arr) = list.as_array_mut() {
                arr.push(row);
            }
        }
    }
    let mut out = Map::new();
    for (hood, items) in by_hood {
        out.insert(hood, JsonValue::Object(items));
    }
    out
}

fn finance_facts(
    save: &Save,
    daily: &[JsonValue],
    rules: &JsonValue,
    mod_rules: &ModRules,
) -> JsonValue {
    let gv = save.root_obj("gameVariables");
    let mut funds = 0.0f64;
    for fund in save.root_items("investmentFunds") {
        if fund.tag != TAG_OBJ {
            continue;
        }
        let f = fund.payload;
        funds += save.prop_f64(f, "initialDeposit").unwrap_or(0.0)
            + save.prop_f64(f, "additionalInvestment").unwrap_or(0.0)
            - save.prop_f64(f, "withdrawal").unwrap_or(0.0)
            + save.prop_f64(f, "interestPayment").unwrap_or(0.0);
    }
    let mut property = 0.0f64;
    for e in save.root_items("realEstate") {
        if e.tag == TAG_OBJ {
            property += save.prop_f64(e.payload, "purchasePrice").unwrap_or(0.0);
        }
    }
    let mut motor_prices: BTreeMap<String, f64> = BTreeMap::new();
    if let Some(vmap) = rules.get("vehicles").and_then(|v| v.as_object()) {
        for (k, v) in vmap {
            if let Some(f) = v.as_f64() {
                motor_prices.insert(k.clone(), f);
            }
        }
    }
    let non_motor: Vec<String> = rules
        .get("nonMotorVehicles")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let (prices, price_model) = mod_rules.vehicle_prices(save, &motor_prices, &non_motor);

    let mut owned_types: Vec<Option<String>> = Vec::new();
    for v in save.root_items("VehicleInstances") {
        let kind = if v.tag == TAG_OBJ {
            save.prop_str(v.payload, "vehicleTypeName")
                .map(str::to_string)
        } else {
            None
        };
        owned_types.push(kind);
    }
    let mut unknown_set: BTreeSet<String> = BTreeSet::new();
    let mut vehicles = 0.0f64;
    for kind in &owned_types {
        if let Some(k) = kind
            && let Some(&p) = prices.get(k)
        {
            vehicles += p;
        } else {
            let label = kind
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("unknown");
            unknown_set.insert(label.to_string());
        }
    }
    let unknown_vehicles: Vec<String> = unknown_set.into_iter().collect();
    let complete_wealth = unknown_vehicles.is_empty() && (price_model || owned_types.is_empty());

    let mut boats = 0.0f64;
    for b in save.root_items("playerBoats") {
        if b.tag == TAG_OBJ
            && let Some(bt) = save.prop_i64(b.payload, "type")
        {
            boats += boat_price(bt);
        }
    }
    let tutorial_done = save
        .root_items("CompletedQuestEntries")
        .into_iter()
        .any(|v| save.value_as_str(v) == Some(TUTORIAL_LOAN_OBJECTIVE));
    let tutorial = gv
        .and_then(|g| save.prop_deref(g, "tutorialEnabled"))
        .is_some_and(|v| val_truthy(save, v))
        && !tutorial_done;

    let mut owed: HashMap<Option<String>, f64> = HashMap::new();
    for loan in save.root_items("Loans") {
        if loan.tag != TAG_OBJ {
            continue;
        }
        let bank_id = save
            .get_prop_by_name(loan.payload, "bankAddress")
            .and_then(|v| save.address(v))
            .and_then(|a| bank_id_by_site(&site_key(Some(&a))).map(str::to_string));
        let rem = save
            .prop_f64(loan.payload, "remainingAmount")
            .unwrap_or(0.0);
        *owed.entry(bank_id).or_insert(0.0) += rem;
    }

    let last_start = daily.len().saturating_sub(7);
    let last = &daily[last_start..];
    let per_year = days_per_year(save, gv);

    let mut banks: Vec<JsonValue> = Vec::new();
    if let Some(bmap) = rules.get("banks").and_then(|v| v.as_object()) {
        let mut sorted_banks: Vec<(&String, &JsonValue)> = bmap.iter().collect();
        sorted_banks.sort_by_key(|(k, _)| *k);
        for (bank, terms) in sorted_banks {
            let (name, key_val) = match bank_place(bank) {
                Some((n, (st, num))) => (n.to_string(), js(format!("{st}#{num}"))),
                None => (bank.clone(), JsonValue::Null),
            };
            let years_val = json_or_zero_int(terms.get("y"));
            let term_val = if let Some(yi) = years_val.as_i64() {
                ji(per_year * yi)
            } else {
                jf_raw((per_year as f64) * years_val.as_f64().unwrap_or(0.0))
            };
            let mut bm = Map::new();
            bm.insert("id".to_string(), js(bank));
            bm.insert("name".to_string(), js(name));
            bm.insert("key".to_string(), key_val);
            bm.insert("rate".to_string(), json_or_zero_int(terms.get("r")));
            bm.insert("years".to_string(), years_val);
            bm.insert("max".to_string(), json_or_zero_int(terms.get("x")));
            bm.insert("term".to_string(), term_val);
            bm.insert(
                "owed".to_string(),
                py_money_json(owed.get(&Some(bank.clone())).copied().unwrap_or(0.0)),
            );
            banks.push(JsonValue::Object(bm));
        }
    }

    let mut finance_unavailable: Option<&'static str> = None;
    let owner = mod_rules.data("rlo", "bankTerms");
    let native = mod_rules.native_economy(save, "banks");
    if let Some(ow) = owner
        && (ow.get("additionalCreditIncluded") == Some(&JsonValue::Bool(true))
            || ow.get("principalIsExpense") == Some(&JsonValue::Bool(true)))
    {
        banks.clear();
        finance_unavailable = Some(
            if ow.get("additionalCreditIncluded") == Some(&JsonValue::Bool(true)) {
                "additional-credit-eligibility"
            } else {
                "principal-expense-basis"
            },
        );
    } else if let Some(ow) = owner {
        banks.clear();
        if let Some(rows) = ow.get("banks").and_then(|v| v.as_array()) {
            for row in rows {
                let bank_id = row.get("bankId").and_then(|v| v.as_str()).unwrap_or("");
                let name = bank_place(bank_id).map(|(n, _)| n).unwrap_or(bank_id);
                let addr_key = site_key(ModRules::address(row).as_ref());
                let rate = row
                    .get("annualRatePercent")
                    .and_then(|v| ModRules::amount(v).ok())
                    .unwrap_or(0.0);
                let term_days = row.get("termDays").and_then(|v| v.as_i64()).unwrap_or(0);
                let cap_cents = row.get("capCents").and_then(|v| v.as_i64()).unwrap_or(0);
                let debt_cents = row
                    .get("nativeDebtAtBankCents")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let share = row
                    .get("incomeTermShareThousandths")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let floor_cents = row
                    .get("tutorialMinimumCents")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let mut bm = Map::new();
                bm.insert("id".to_string(), js(bank_id));
                bm.insert("name".to_string(), js(name));
                bm.insert("key".to_string(), js(addr_key));
                bm.insert("rate".to_string(), jf_raw(rate));
                bm.insert("interestMultiplier".to_string(), ji(1));
                bm.insert(
                    "years".to_string(),
                    jf_raw((term_days as f64) / (per_year as f64)),
                );
                bm.insert("term".to_string(), ji(term_days));
                bm.insert("max".to_string(), jf_raw((cap_cents as f64) / 100.0));
                bm.insert("owed".to_string(), jf_raw((debt_cents as f64) / 100.0));
                bm.insert("incomeShare".to_string(), jf_raw((share as f64) / 1000.0));
                bm.insert("floor".to_string(), jf_raw((floor_cents as f64) / 100.0));
                if row.get("securedAccountRulesApply") == Some(&JsonValue::Bool(true))
                    && row.get("securedCapTreatment").and_then(|v| v.as_str())
                        != Some("included-in-effective-cap")
                {
                    bm.insert("unavailable".to_string(), js("secured-bank-eligibility"));
                }
                banks.push(JsonValue::Object(bm));
            }
        }
    } else if let Some(rows) = native {
        banks.clear();
        for row in rows {
            let addr_key = site_key(ModRules::address(row).as_ref());
            let im = row
                .get("interestMultiplier")
                .and_then(|v| ModRules::amount(v).ok())
                .unwrap_or(0.0);
            let cap_amt = row
                .get("capAmount")
                .and_then(|v| ModRules::amount(v).ok())
                .unwrap_or(0.0);
            let bank_slot = bank_id_by_site(&addr_key).map(str::to_string);
            let owed_amt = owed.get(&bank_slot).copied().unwrap_or(0.0);
            let mut bm = Map::new();
            bm.insert("id".to_string(), js(&addr_key));
            bm.insert(
                "name".to_string(),
                row.get("name").cloned().unwrap_or(JsonValue::Null),
            );
            bm.insert("key".to_string(), js(&addr_key));
            bm.insert(
                "rate".to_string(),
                row.get("annualRatePercent")
                    .cloned()
                    .unwrap_or(JsonValue::Null),
            );
            bm.insert("interestMultiplier".to_string(), jf_raw(im));
            bm.insert(
                "years".to_string(),
                row.get("yearsToPayLoan")
                    .cloned()
                    .unwrap_or(JsonValue::Null),
            );
            bm.insert(
                "term".to_string(),
                row.get("paybackDays").cloned().unwrap_or(JsonValue::Null),
            );
            bm.insert("max".to_string(), jf_raw(cap_amt));
            bm.insert("owed".to_string(), py_money_json(owed_amt));
            if row.get("securedAccountRules").and_then(|v| v.as_str()) != Some("none") {
                bm.insert("unavailable".to_string(), js("secured-bank-eligibility"));
            }
            banks.push(JsonValue::Object(bm));
        }
    } else if (mod_rules.report("rlo").is_some()
        && mod_rules.module_status("rlo", "bankTerms") != "disabled")
        || save
            .facts
            .as_ref()
            .and_then(|f| f.as_object())
            .is_some_and(|o| o.contains_key("nativeEconomy"))
    {
        banks.clear();
        finance_unavailable = Some("native-bank-terms");
    }

    let cash_raw = save.root_f64("Money").unwrap_or(0.0);
    let mut out = Map::new();
    out.insert("cash".to_string(), py_money_json(cash_raw));
    out.insert(
        "wealth".to_string(),
        if complete_wealth {
            py_money_json(cash_raw + funds + vehicles + boats + property)
        } else {
            JsonValue::Null
        },
    );
    if !complete_wealth {
        out.insert("unavailable".to_string(), js("vehiclePrices"));
        out.insert(
            "unknownVehicles".to_string(),
            JsonValue::Array(unknown_vehicles.into_iter().map(js).collect()),
        );
    }
    if let Some(unavail) = finance_unavailable {
        out.insert("unavailable".to_string(), js(unavail));
    }
    out.insert(
        "floor".to_string(),
        ji(if tutorial { TUTORIAL_LOAN_FLOOR } else { 0 }),
    );
    out.insert(
        "profit7".to_string(),
        if last.is_empty() {
            ji(0)
        } else {
            let s: f64 = last
                .iter()
                .map(|d| d.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0))
                .sum();
            py_money_json(s / 7.0)
        },
    );
    out.insert("owed".to_string(), py_money_json(owed.values().sum()));
    out.insert(
        "multiplier".to_string(),
        gv_rule_round(save, gv, "bankInterestMultiplier", 4),
    );
    out.insert("year".to_string(), ji(per_year));
    out.insert("minimum".to_string(), ji(LOAN_MINIMUM));
    out.insert("banks".to_string(), JsonValue::Array(banks));
    JsonValue::Object(out)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn open_store(
    save: &Save,
    _names: &Names,
    static_data: &StaticData,
    regs_list: &[u32],
    businesses: &[JsonValue],
    premises: &JsonValue,
    grids: &[JsonValue],
    stmt_history: &[(i64, HashMap<(String, i64), u32>)],
    daily: &[JsonValue],
    staff: &[JsonValue],
    mod_rules: &ModRules,
) -> JsonValue {
    if !json_truthy(static_data.store_rules.get("types")) {
        return JsonValue::Object(Map::new());
    }
    let (rules, prices) =
        mod_rules.tables(save, &static_data.store_rules, &static_data.item_prices);
    let mut catalogue = OutfitCatalogue::new(&rules, &prices);
    let day = save.root_day().unwrap_or(0);
    let gv = save.root_obj("gameVariables");
    let mpm = gv
        .and_then(|g| save.prop_f64(g, "marketPriceMultiplier"))
        .filter(|&x| x != 0.0)
        .unwrap_or(1.0);

    let agent_levels: Vec<f64> = staff
        .iter()
        .filter(|p| p.get("skill").and_then(|v| v.as_str()) == Some("ba:skill_purchasingagent"))
        .map(|p| p.get("level").and_then(|v| v.as_f64()).unwrap_or(0.0))
        .collect();
    let agent = if agent_levels.is_empty() {
        100
    } else {
        agent_levels.into_iter().fold(f64::NEG_INFINITY, f64::max) as i64
    };

    let mut regs: HashMap<String, u32> = HashMap::new();
    for &r in regs_list {
        if let Some(addr) = address_of(save, r) {
            regs.insert(site_key(Some(&addr)), r);
        }
    }
    let empty_obj = JsonValue::Object(Map::new());
    let caps = premises.get("caps").unwrap_or(&empty_obj);
    let empty_arr: Vec<JsonValue> = Vec::new();
    let buildings = premises
        .get("buildings")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty_arr);

    let mut types: Map<String, JsonValue> = Map::new();
    let mut items_used: HashSet<String> = HashSet::new();
    let mut product_items: HashSet<String> = HashSet::new();
    let mut models: HashMap<String, Option<&'static str>> = HashMap::new();
    let slots = layout_slots(save, regs_list, &prices, mod_rules);
    let build_at_start = save.root_i64("buildNumberAtStart");

    let mut offered: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut by_layout: HashMap<(String, String), Vec<&JsonValue>> = HashMap::new();
    for b in buildings {
        let Some(layout) = plan_layout(b, static_data) else {
            continue;
        };
        let btype = b.get("type").and_then(|v| v.as_str()).unwrap_or("");
        by_layout
            .entry((btype.to_string(), layout.clone()))
            .or_default()
            .push(b);
        if matches!(
            b.get("status").and_then(|v| v.as_str()),
            Some("vacant" | "rival" | "mine")
        ) {
            offered.entry(btype.to_string()).or_default().insert(layout);
        }
    }

    type OutfitKey = (String, i64, u64, Vec<(String, i64, Vec<String>)>);
    type OutfitVal = (
        Vec<OutfitLine>,
        JsonValue,
        JsonValue,
        Vec<OutfitLine>,
        JsonValue,
    );
    let mut outfits: HashMap<OutfitKey, OutfitVal> = HashMap::new();

    let mut rule_types: Vec<(&String, &JsonValue)> = rules
        .get("types")
        .and_then(|v| v.as_object())
        .map(|m| m.iter().collect())
        .unwrap_or_default();
    rule_types.sort_by_key(|(k, _)| *k);

    for (slug, t) in rule_types {
        let Some(cat) = t.get("b").and_then(|v| v.as_str()) else {
            continue;
        };
        if !json_truthy(t.get("c"))
            || !(is_retail_type(slug) || is_office_type(slug) || slug == PLAN_HQ)
            || !PLAN_KINDS.contains(&cat)
        {
            continue;
        }
        let model = if slug == PLAN_HQ || cat == "cinema" || cat == "theater" {
            None
        } else if is_office_type(slug) {
            Some("office")
        } else {
            Some("retail")
        };
        models.insert(slug.clone(), model);

        let mut sells_json: Vec<JsonValue> = Vec::new();
        let mut sell_slugs: Vec<String> = Vec::new();
        if let Some(arr) = t.get("i").and_then(|v| v.as_array()) {
            for pair in arr {
                if let Some(pa) = pair.as_array()
                    && let Some(p) = pa.first().and_then(|v| v.as_str())
                    && let Some(imp) = pa.get(1)
                {
                    sell_slugs.push(p.to_string());
                    sells_json.push(JsonValue::Array(vec![js(p), json_round(imp, 4)]));
                }
            }
        }
        let own: Vec<&JsonValue> = businesses
            .iter()
            .filter(|b| {
                b.get("typeSlug").and_then(|v| v.as_str()) == Some(slug.as_str())
                    && b.get("status").and_then(|v| v.as_str()) != Some("vacant")
            })
            .collect();

        let mut layouts_map = Map::new();
        let mut initial_map = Map::new();
        if let Some(cat_layouts) = offered.get(cat) {
            for layout in cat_layouts {
                let same_layout = &by_layout[&(cat.to_string(), layout.clone())];
                let sample = same_layout[0];
                let mut source: Option<&JsonValue> = None;
                if slug != PLAN_HQ {
                    let mut best_key: Option<(f64, &str)> = None;
                    for &b in &own {
                        let Some(bkey) = b.get("key").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        let Some(&reg_obj) = regs.get(bkey) else {
                            continue;
                        };
                        let brow = building_row(save, reg_obj, mod_rules).unwrap_or(&empty_obj);
                        if plan_layout(brow, static_data).as_deref() != Some(layout.as_str()) {
                            continue;
                        }
                        let series = b.get("series").and_then(|v| v.as_array());
                        let profit_sum: f64 = series
                            .map(|arr| {
                                let start = arr.len().saturating_sub(7);
                                arr[start..]
                                    .iter()
                                    .map(|s| {
                                        s.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0)
                                    })
                                    .sum()
                            })
                            .unwrap_or(0.0);
                        let better = match best_key {
                            None => true,
                            Some((bp, bk)) => {
                                profit_sum.total_cmp(&bp).then_with(|| bkey.cmp(bk)).is_gt()
                            }
                        };
                        if better {
                            best_key = Some((profit_sum, bkey));
                            source = Some(b);
                        }
                    }
                }
                let copied = source.and_then(|s| {
                    let sk = s.get("key").and_then(|v| v.as_str())?;
                    let &r = regs.get(sk)?;
                    Some(copied_shelving(save, r, slug, &rules))
                });
                let source_key = source.and_then(|s| s.get("key").and_then(|v| v.as_str()));

                let mut build_entry =
                    |cap_val: Option<&JsonValue>, m2_val: Option<&JsonValue>| -> JsonValue {
                        let cap_i = cap_val.and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
                        let m2_f = m2_val.and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let m2_norm = if m2_f == 0.0 { 0.0 } else { m2_f };
                        let okey: OutfitKey = (
                            slug.clone(),
                            cap_i,
                            m2_norm.to_bits(),
                            copied.clone().unwrap_or_default(),
                        );
                        if !outfits.contains_key(&okey) {
                            let lines = outfit_lines_inner(
                                slug,
                                &rules,
                                cap_i,
                                m2_f,
                                copied.as_deref(),
                                &mut catalogue,
                            );
                            let opt = outfit_optional_inner(slug, &rules, &lines, &mut catalogue);
                            let (furn, fee) = setup_cost_furniture_fee(&lines, m2_f, &prices);
                            let (opt_furn, _) = setup_cost_furniture_fee(&opt, 0.0, &prices);
                            outfits.insert(okey.clone(), (lines, furn, fee, opt, opt_furn));
                        }
                        let (lines, furn, fee, opt, opt_furn) = &outfits[&okey];
                        for line in lines.iter().chain(opt.iter()) {
                            items_used.insert(line.item.clone());
                        }
                        let encode_rows = |rows: &[OutfitLine]| -> JsonValue {
                            JsonValue::Array(
                                rows.iter()
                                    .map(|l| {
                                        JsonValue::Array(vec![
                                            js(&l.item),
                                            ji(l.qty),
                                            js(l.group),
                                            l.why.to_json(),
                                        ])
                                    })
                                    .collect(),
                            )
                        };
                        let mut em = Map::new();
                        em.insert("lines".to_string(), encode_rows(lines));
                        em.insert("furniture".to_string(), furn.clone());
                        em.insert("fee".to_string(), fee.clone());
                        em.insert(
                            "from".to_string(),
                            source_key.map(js).unwrap_or(JsonValue::Null),
                        );
                        if !opt.is_empty() {
                            em.insert("opt".to_string(), encode_rows(opt));
                            em.insert("optFurniture".to_string(), opt_furn.clone());
                        }
                        JsonValue::Object(em)
                    };

                let cap = sample.get("cap");
                let sample_m2 = sample.get("m2");
                layouts_map.insert(layout.clone(), build_entry(cap, sample_m2));
                initial_map.insert(
                    layout.clone(),
                    plan_initial(
                        build_at_start,
                        model,
                        cap,
                        slug,
                        sample_m2.and_then(|v| v.as_f64()).unwrap_or(0.0),
                        &sell_slugs,
                        &static_data.demand_curves,
                    )
                    .round_json(4),
                );
                for &candidate in same_layout {
                    let c_cap = candidate.get("cap");
                    let c_m2 = candidate.get("m2");
                    if json_num_eq(c_cap, cap) && json_num_eq(c_m2, sample_m2) {
                        continue;
                    }
                    if let Some(ckey) = candidate.get("key").and_then(|v| v.as_str()) {
                        layouts_map.insert(ckey.to_string(), build_entry(c_cap, c_m2));
                        initial_map.insert(
                            ckey.to_string(),
                            plan_initial(
                                build_at_start,
                                model,
                                c_cap,
                                slug,
                                c_m2.and_then(|v| v.as_f64()).unwrap_or(0.0),
                                &sell_slugs,
                                &static_data.demand_curves,
                            )
                            .round_json(4),
                        );
                    }
                }
            }
        }
        if layouts_map.is_empty() {
            continue;
        }
        for p in &sell_slugs {
            product_items.insert(p.clone());
        }
        for fk in ["f", "fw"] {
            if let Some(fp) = t.get(fk).and_then(|v| v.as_str())
                && !fp.is_empty()
            {
                product_items.insert(fp.to_string());
            }
        }
        let curve = static_data
            .demand_curves
            .get("types")
            .and_then(|m| m.get(slug));
        let displays = if model == Some("retail") {
            expansion_displays_inner(slug, &rules, &mut catalogue)
        } else {
            Map::new()
        };
        for options in displays.values() {
            if let Some(arr) = options.as_array() {
                for option in arr {
                    for field in ["lines", "extra"] {
                        if let Some(pairs) = option.get(field).and_then(|v| v.as_array()) {
                            for pair in pairs {
                                if let Some(item) = pair
                                    .as_array()
                                    .and_then(|a| a.first())
                                    .and_then(|v| v.as_str())
                                {
                                    items_used.insert(item.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut tm = Map::new();
        if !displays.is_empty() {
            tm.insert("expansionDisplays".to_string(), JsonValue::Object(displays));
        }
        tm.insert("cat".to_string(), js(cat));
        tm.insert(
            "model".to_string(),
            model.map(js).unwrap_or(JsonValue::Null),
        );
        tm.insert("products".to_string(), JsonValue::Array(sells_json));
        tm.insert(
            "fee".to_string(),
            t.get("f").cloned().unwrap_or(JsonValue::Null),
        );
        tm.insert(
            "feeWeekend".to_string(),
            t.get("fw").cloned().unwrap_or(JsonValue::Null),
        );
        tm.insert(
            "amt".to_string(),
            if json_truthy(t.get("a")) {
                t.get("a").cloned().unwrap_or_else(|| ji(1))
            } else {
                ji(1)
            },
        );
        tm.insert("noOrder".to_string(), jb(json_truthy(t.get("n"))));
        tm.insert(
            "days".to_string(),
            if json_truthy(curve.and_then(|c| c.get("d"))) {
                curve.and_then(|c| c.get("d")).cloned().unwrap()
            } else {
                JsonValue::Array((0..7).map(|_| jf_raw(1.0)).collect())
            },
        );
        tm.insert(
            "hours".to_string(),
            if json_truthy(curve.and_then(|c| c.get("h"))) {
                curve.and_then(|c| c.get("h")).cloned().unwrap()
            } else {
                JsonValue::Array((0..24).map(|_| jf_raw(1.0)).collect())
            },
        );
        let demands_json: Vec<JsonValue> = t
            .get("dm")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|pair| {
                        let pa = pair.as_array()?;
                        Some(JsonValue::Array(vec![
                            pa.first()?.clone(),
                            pa.get(1)?.clone(),
                        ]))
                    })
                    .collect()
            })
            .unwrap_or_default();
        tm.insert("demands".to_string(), JsonValue::Array(demands_json));
        tm.insert("run".to_string(), ji(own.len() as i64));
        tm.insert("layouts".to_string(), JsonValue::Object(layouts_map));
        tm.insert("initial".to_string(), JsonValue::Object(initial_map));
        if slug == PLAN_HQ {
            let skills: Vec<JsonValue> = t
                .get("sk")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            tm.insert("staffSkills".to_string(), JsonValue::Array(skills));
        }
        if model == Some("office") {
            let wage = t
                .get("sk")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str())
                        .map(plan_office_wage)
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            tm.insert("wage".to_string(), ji(wage));
        }
        types.insert(slug.clone(), JsonValue::Object(tm));
    }

    let market = store_market(save, &rules, &product_items, mpm, agent, mod_rules);
    let mut decor = Map::new();
    let materials = prices.get("materials").unwrap_or(&empty_obj);
    let mut targets_set: BTreeSet<i64> = BTreeSet::new();
    if let Some(hmap) = rules.get("hoods").and_then(|v| v.as_object()) {
        for h in hmap.values() {
            let mi = h.get("mi").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
            if mi != 0 {
                targets_set.insert(mi);
            }
        }
    }
    let targets: Vec<i64> = targets_set.into_iter().collect();
    let mod_interiors = mod_rules.data("rlo", "interiors").is_some();

    let mut all_layouts: BTreeSet<String> = BTreeSet::new();
    for t in types.values() {
        if let Some(lm) = t.get("layouts").and_then(|v| v.as_object()) {
            for k in lm.keys() {
                all_layouts.insert(k.clone());
            }
        }
    }
    let mut sorted_slot_keys: Vec<&String> = slots.keys().collect();
    sorted_slot_keys.sort();
    for layout in all_layouts {
        let near: Option<&String> = if slots.contains_key(&layout) {
            Some(&layout)
        } else {
            let first_ch = layout.chars().next();
            sorted_slot_keys
                .iter()
                .copied()
                .find(|k| k.chars().next() == first_ch)
        };
        if mod_interiors {
            let mut routes = match near {
                Some(nk) => {
                    let (el, fl, wl) = slots[nk];
                    decor_routes(el, fl, wl, materials)
                }
                None => Map::new(),
            };
            let distinct: Vec<JsonValue> = routes.values().cloned().collect();
            for &target in &targets {
                if let Some(first) = distinct
                    .iter()
                    .find(|r| r.get("score").and_then(|v| v.as_i64()).unwrap_or(0) >= target)
                {
                    routes.insert(target.to_string(), first.clone());
                }
            }
            if !routes.is_empty() {
                let mut lmap = Map::new();
                for (score, route) in routes {
                    let mut r_obj = route.as_object().cloned().unwrap_or_default();
                    if let Some(nk) = near
                        && nk != &layout
                    {
                        r_obj.insert("like".to_string(), js(nk));
                    }
                    lmap.insert(score, JsonValue::Object(r_obj));
                }
                decor.insert(layout, JsonValue::Object(lmap));
            }
            continue;
        }
        let mut lmap = Map::new();
        for &target in &targets {
            let route = near.and_then(|nk| {
                let (el, fl, wl) = slots[nk];
                decor_route(el, fl, wl, materials, target)
            });
            if let Some(r) = route {
                let mut r_obj = r.as_object().cloned().unwrap_or_default();
                if let Some(nk) = near
                    && nk != &layout
                {
                    r_obj.insert("like".to_string(), js(nk));
                }
                lmap.insert(target.to_string(), JsonValue::Object(r_obj));
            }
        }
        if !lmap.is_empty() {
            decor.insert(layout, JsonValue::Object(lmap));
        }
    }

    let mut hoods = Map::new();
    if let Some(hmap) = rules.get("hoods").and_then(|v| v.as_object()) {
        let mut sorted_hoods: Vec<(&String, &JsonValue)> = hmap.iter().collect();
        sorted_hoods.sort_by_key(|(k, _)| *k);
        for (hood, h) in sorted_hoods {
            let w = h.get("w").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let m_share = h.get("m").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let u = h.get("u").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let sum_shares = w + m_share + u;
            let total = if sum_shares == 0.0 { 1.0 } else { sum_shares };
            let idx_val =
                (PRICE_ACCEPTANCE[0] * w + PRICE_ACCEPTANCE[1] * m_share + PRICE_ACCEPTANCE[2] * u)
                    / total;
            let mut hm = Map::new();
            hm.insert("idx".to_string(), jf_raw(py_round(idx_val, 4)));
            hm.insert("strength".to_string(), json_or_zero_int(h.get("ms")));
            hm.insert("demands".to_string(), json_or_zero_int(h.get("cw")));
            hm.insert("interior".to_string(), json_or_zero_int(h.get("mi")));
            hoods.insert(hood.clone(), JsonValue::Object(hm));
        }
    }

    let furniture = rules.get("furniture").and_then(|v| v.as_object());
    let table = prices.get("items").and_then(|v| v.as_object());
    let vendors_rule = rules.get("vendors").and_then(|v| v.as_object());
    let mut used_vendors: BTreeSet<String> = BTreeSet::new();
    for item in &items_used {
        if let Some(arr) = furniture
            .and_then(|f| f.get(item))
            .and_then(|fv| fv.get("v"))
            .and_then(|v| v.as_array())
        {
            for v in arr {
                if let Some(vs) = v.as_str() {
                    used_vendors.insert(vs.to_string());
                }
            }
        }
    }

    let mut items_map = Map::new();
    let mut ordered_items: Vec<&String> = items_used.iter().collect();
    ordered_items.sort();
    for item in ordered_items {
        let p = table
            .and_then(|t| t.get(item))
            .and_then(|r| r.get("p"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let v_arr = furniture
            .and_then(|f| f.get(item))
            .and_then(|fv| fv.get("v"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut im = Map::new();
        im.insert("p".to_string(), jf(p));
        im.insert("v".to_string(), JsonValue::Array(v_arr));
        items_map.insert(item.clone(), JsonValue::Object(im));
    }

    let mut vendors_map = Map::new();
    if let Some(vm) = vendors_rule {
        for key in used_vendors {
            if let Some(val) = vm.get(&key) {
                vendors_map.insert(key, val.clone());
            }
        }
    }

    let campaigns: Vec<JsonValue> = if let Some(mtypes) = save
        .facts
        .as_ref()
        .and_then(|f| f.get("marketingTypes"))
        .and_then(|v| v.as_array())
        && !mtypes.is_empty()
    {
        mtypes
            .iter()
            .map(|r| {
                let name = r
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_lowercase();
                JsonValue::Array(vec![
                    js(name),
                    r.get("price").cloned().unwrap_or(JsonValue::Null),
                    r.get("reach").cloned().unwrap_or(JsonValue::Null),
                ])
            })
            .collect()
    } else {
        MARKETING_TYPES
            .iter()
            .map(|(name, price, reach)| {
                JsonValue::Array(vec![js(name.to_lowercase()), ji(*price), ji(*reach)])
            })
            .collect()
    };

    let mut venues = Map::new();
    for b in buildings {
        if matches!(
            b.get("type").and_then(|v| v.as_str()),
            Some("cinema" | "theater")
        ) && let Some(layout) = plan_layout(b, static_data)
            && let Some(bkey) = b.get("key").and_then(|v| v.as_str())
        {
            venues.insert(
                bkey.to_string(),
                JsonValue::Array(vec![
                    js(layout),
                    b.get("cap").cloned().unwrap_or(JsonValue::Null),
                ]),
            );
        }
    }

    let mut wage_base = Map::new();
    wage_base.insert("cashier".to_string(), ji(16));
    wage_base.insert("cleaner".to_string(), ji(12));
    wage_base.insert("guard".to_string(), ji(15));
    wage_base.insert("perCashier".to_string(), ji(30));

    let mut office_cfg = Map::new();
    office_cfg.insert("always".to_string(), ji(OFFICE_ALWAYS_ON));
    office_cfg.insert("fullDoor".to_string(), ji(OFFICE_FULL_DOOR));
    office_cfg.insert(
        "day".to_string(),
        JsonValue::Array(OFFICE_DAY.iter().map(|&x| ji(x)).collect()),
    );
    office_cfg.insert(
        "weekend".to_string(),
        JsonValue::Array(OFFICE_WEEKEND.iter().map(|&x| ji(x)).collect()),
    );

    let mut game = Map::new();
    game.insert(
        "promo".to_string(),
        gv_rule_round(save, gv, "baseCustomerPromotionMultiplier", 4),
    );
    game.insert(
        "prices".to_string(),
        gv_prop_round_or_float(save, gv, "marketPriceMultiplier", 1.0, 4),
    );
    game.insert(
        "wages".to_string(),
        gv_rule_round(save, gv, "employeeHourlySalaryMultiplier", 4),
    );
    game.insert(
        "tax".to_string(),
        gv_prop_or_zero(save, gv, "taxPercentage"),
    );
    game.insert(
        "capInitial".to_string(),
        jb(build_at_start.unwrap_or(0) >= CAPPED_INITIAL_BUILD),
    );
    game.insert("agent".to_string(), ji(agent));
    game.insert("installFee".to_string(), ji(INSTALL_FEE_PER_M2));
    game.insert("delivery".to_string(), ji(FURNITURE_DELIVERY_FEE));
    game.insert("satisfaction".to_string(), ji(PLAN_SATISFACTION));
    game.insert("wageBase".to_string(), JsonValue::Object(wage_base));
    game.insert(
        "ramp".to_string(),
        JsonValue::Array(RAMP.iter().map(|&x| jf_raw(x)).collect()),
    );
    game.insert("office".to_string(), JsonValue::Object(office_cfg));

    let mut query_ids: Vec<String> = items_used.iter().cloned().collect();
    for p in &product_items {
        query_ids.push(p.clone());
    }
    let missing_prices = mod_rules.price_unavailable(save, &query_ids);

    let own = own_shops(
        save,
        &regs,
        businesses,
        grids,
        stmt_history,
        &market,
        caps,
        day,
        &models,
        static_data,
        mod_rules,
    );
    let sales = own_sales(save, &regs, businesses, &market, day);
    let built = opened_stores(save, &regs, businesses, &types, &rules, &prices, mod_rules);
    let finance = finance_facts(save, daily, &rules, mod_rules);

    let compatibility = mod_rules.capabilities();
    let planner = mod_rules.planner(save);
    let occupancy = mod_rules.occupancy();

    let mut out = Map::new();
    if json_truthy(Some(compatibility)) {
        out.insert("compatibility".to_string(), compatibility.clone());
    }
    if let Some(p) = planner
        && json_truthy(Some(&p))
    {
        out.insert("modEconomy".to_string(), p);
    }
    if let Some(occ) = occupancy
        && json_truthy(Some(occ))
    {
        out.insert("economyExpansion".to_string(), occ.clone());
    }
    out.insert("game".to_string(), JsonValue::Object(game));
    out.insert("types".to_string(), JsonValue::Object(types));
    if !missing_prices.is_empty() {
        out.insert(
            "priceUnavailable".to_string(),
            JsonValue::Array(missing_prices.into_iter().map(js).collect()),
        );
    }
    out.insert("market".to_string(), JsonValue::Object(market));
    out.insert("hoods".to_string(), JsonValue::Object(hoods));
    out.insert("decor".to_string(), JsonValue::Object(decor));
    out.insert("items".to_string(), JsonValue::Object(items_map));
    out.insert("vendors".to_string(), JsonValue::Object(vendors_map));
    out.insert("own".to_string(), JsonValue::Object(own));
    out.insert("sales".to_string(), JsonValue::Object(sales));
    out.insert("built".to_string(), JsonValue::Object(built));
    out.insert("campaigns".to_string(), JsonValue::Array(campaigns));
    out.insert("venues".to_string(), JsonValue::Object(venues));
    out.insert("finance".to_string(), finance);
    JsonValue::Object(out)
}

fn factory_kits(names: &Names, prices: &JsonValue) -> Map<String, JsonValue> {
    let table = prices.get("items").and_then(|v| v.as_object());
    let mut sorted_keys: Vec<(&String, &String)> = names.locale.iter().collect();
    sorted_keys.sort_by_key(|(k, _)| *k);
    let mut out = Map::new();
    for (key, text) in sorted_keys {
        let Some(rest) = key.strip_prefix("help_factory_workstation_") else {
            continue;
        };
        let Some(ws) = rest.strip_suffix("_content") else {
            continue;
        };
        if ws.is_empty()
            || !ws
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            continue;
        }
        let (machines, rest_s) = match text.split_once("To an Assembly Machine") {
            Some((a, b)) => (a, b),
            None => (text.as_str(), ""),
        };
        let assembly = match rest_s.split_once("can be used to create") {
            Some((a, _)) => a,
            None => rest_s,
        };
        let mut kit: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (_, slug) in find_markdown_links(assembly, "furniture-")
            .into_iter()
            .chain(find_markdown_links(machines, "furniture-"))
        {
            let full = format!("ba:itemname_{slug}");
            if seen.insert(full.clone()) {
                kit.push(full);
            }
        }
        let rows: Vec<JsonValue> = kit
            .into_iter()
            .map(|item| {
                let p = table
                    .and_then(|t| t.get(&item))
                    .and_then(|r| r.get("p"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                JsonValue::Array(vec![js(item), jf(p)])
            })
            .collect();
        out.insert(ws.to_string(), JsonValue::Array(rows));
    }
    out
}

fn factory_days(save: &Save, reg_obj: u32) -> Map<String, JsonValue> {
    let today = save.root_day().unwrap_or(0);
    let mut log: Vec<(u32, i64)> = Vec::new();
    for t in save.prop_items(reg_obj, "deliveryTransactions") {
        if t.tag == TAG_OBJ
            && let Some(d) = save.prop_i64(t.payload, "dayOfDelivery")
        {
            log.push((t.payload, d));
        }
    }
    if log.is_empty() {
        return Map::new();
    }
    let mut shipped: BTreeMap<String, HashMap<i64, f64>> = BTreeMap::new();
    for &(tx, day_of_delivery) in &log {
        for e in save.prop_items(tx, "deliveryItems") {
            if e.tag != TAG_OBJ {
                continue;
            }
            let amount = save.prop_f64(e.payload, "amountDelivered").unwrap_or(0.0);
            if amount < 0.0
                && let Some(name) = save.prop_str(e.payload, "itemName")
            {
                *shipped
                    .entry(name.to_string())
                    .or_default()
                    .entry(day_of_delivery)
                    .or_insert(0.0) -= amount;
            }
        }
    }
    let mut sold: BTreeMap<String, HashMap<i64, f64>> = BTreeMap::new();
    let mut covered: HashSet<i64> = HashSet::new();
    for e in save.prop_items(reg_obj, "orderHistory") {
        if e.tag != TAG_OBJ {
            continue;
        }
        let Some(dn) = save.prop_i64(e.payload, "dayNumber") else {
            continue;
        };
        covered.insert(dn);
        for s in save.prop_items(e.payload, "itemSales") {
            if s.tag != TAG_OBJ {
                continue;
            }
            if let Some(name) = save.prop_str(s.payload, "itemName") {
                let amt = save.prop_f64(s.payload, "amountSold").unwrap_or(0.0);
                if amt != 0.0 {
                    *sold
                        .entry(name.to_string())
                        .or_default()
                        .entry(dn)
                        .or_insert(0.0) += amt;
                }
            }
        }
    }
    let min_day = log.iter().map(|&(_, d)| d).min().unwrap_or(0);
    let first = min_day + i64::from(log.len() >= DELIVERY_LOG_SIZE);
    if first >= today {
        return Map::new();
    }
    let days: Vec<i64> = (first..today).collect();
    let mut out_map = Map::new();
    for (item, by_day) in shipped {
        let series: Vec<JsonValue> = days
            .iter()
            .map(|d| ji(by_day.get(d).copied().unwrap_or(0.0) as i64))
            .collect();
        out_map.insert(item, JsonValue::Array(series));
    }
    let mut sold_map = Map::new();
    for (item, by_day) in sold {
        let series: Vec<JsonValue> = days
            .iter()
            .map(|d| {
                if covered.contains(d) {
                    ji(by_day.get(d).copied().unwrap_or(0.0) as i64)
                } else {
                    JsonValue::Null
                }
            })
            .collect();
        sold_map.insert(item, JsonValue::Array(series));
    }
    let mut res = Map::new();
    res.insert("first".to_string(), ji(first));
    res.insert(
        "covered".to_string(),
        JsonValue::Array(
            days.iter()
                .map(|d| ji(i64::from(covered.contains(d))))
                .collect(),
        ),
    );
    res.insert("out".to_string(), JsonValue::Object(out_map));
    res.insert("sold".to_string(), JsonValue::Object(sold_map));
    res
}

fn open_hours_json(save: &Save, reg_obj: u32) -> JsonValue {
    JsonValue::Array(
        open_hours(save, reg_obj)
            .into_iter()
            .map(|day_slots| {
                JsonValue::Array(
                    day_slots
                        .into_iter()
                        .map(|[s, e]| JsonValue::Array(vec![ji(s), ji(e)]))
                        .collect(),
                )
            })
            .collect(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn open_factory(
    save: &Save,
    names: &Names,
    static_data: &StaticData,
    regs_list: &[u32],
    businesses: &[JsonValue],
    recipes: &Map<String, JsonValue>,
    staff: &[JsonValue],
    mod_rules: &ModRules,
) -> JsonValue {
    if !json_truthy(static_data.store_rules.get("products")) {
        return JsonValue::Object(Map::new());
    }
    let (rules, prices) =
        mod_rules.tables(save, &static_data.store_rules, &static_data.item_prices);
    let products = rules.get("products").and_then(|v| v.as_object());
    let gv = save.root_obj("gameVariables");

    let mut agents: Vec<(f64, String)> = staff
        .iter()
        .filter(|p| p.get("skill").and_then(|v| v.as_str()) == Some("ba:skill_purchasingagent"))
        .map(|p| {
            let lvl = p.get("level").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let name = p
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            (lvl, name)
        })
        .collect();
    agents.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let agent = agents.first().map(|a| a.0 as i64).unwrap_or(100);

    let mut by_label: HashMap<&str, Vec<&str>> = HashMap::new();
    for (slug, label) in &names.locale {
        if slug.starts_with("ba:itemname_")
            && products.is_some_and(|p| p.contains_key(slug.as_str()))
        {
            by_label
                .entry(label.as_str())
                .or_default()
                .push(slug.as_str());
        }
    }
    for list in by_label.values_mut() {
        list.sort_unstable();
    }

    let mut index: HashMap<String, PyNum> = HashMap::new();
    for entry in save.root_items("productMarketEntries") {
        if entry.tag != TAG_OBJ {
            continue;
        }
        if let Some(name) = save.prop_str(entry.payload, "itemName") {
            let idx_val = save
                .prop_deref(entry.payload, "importPriceIndex")
                .and_then(|v| save_num(save, v))
                .filter(|n| n.as_f64() != 0.0)
                .unwrap_or(PyNum::Float(1.0));
            index.insert(name.to_string(), idx_val);
        }
    }

    let known = |slug: &str, label: &str| -> String {
        if products.is_some_and(|p| p.contains_key(slug)) {
            return slug.to_string();
        }
        by_label
            .get(label)
            .and_then(|v| v.first())
            .map(|s| (*s).to_string())
            .unwrap_or_else(|| slug.to_string())
    };

    let mut wanted: BTreeMap<String, String> = BTreeMap::new();
    for rec in recipes.values() {
        if let (Some(slug), Some(item)) = (
            rec.get("slug").and_then(|v| v.as_str()),
            rec.get("item").and_then(|v| v.as_str()),
        ) {
            wanted
                .entry(slug.to_string())
                .or_insert_with(|| item.to_string());
        }
        if let Some(ings) = rec.get("ingredients").and_then(|v| v.as_array()) {
            for ing in ings {
                if let (Some(slug), Some(item)) = (
                    ing.get("slug").and_then(|v| v.as_str()),
                    ing.get("item").and_then(|v| v.as_str()),
                ) {
                    wanted
                        .entry(slug.to_string())
                        .or_insert_with(|| item.to_string());
                }
            }
        }
    }

    let mut facts_map = Map::new();
    let mut product_identities: HashMap<String, String> = HashMap::new();
    for (slug, label) in wanted {
        let base = known(&slug, &label);
        let row = products.and_then(|m| m.get(&base));
        let idx_val = index.get(&base).copied().unwrap_or(PyNum::Float(1.0));
        let mut fm = Map::new();
        fm.insert(
            "w".to_string(),
            json_or_zero_int(row.and_then(|r| r.get("w"))),
        );
        fm.insert("i".to_string(), idx_val.round_json(4));
        fm.insert(
            "bx".to_string(),
            json_or_zero_int(row.and_then(|r| r.get("bx"))),
        );
        fm.insert(
            "mo".to_string(),
            json_or_zero_int(row.and_then(|r| r.get("mo"))),
        );
        facts_map.insert(slug.clone(), JsonValue::Object(fm));
        product_identities.insert(slug, base);
    }

    let kits = factory_kits(names, &prices);
    let furniture = rules.get("furniture").and_then(|v| v.as_object());
    let table = prices.get("items").and_then(|v| v.as_object());
    let mut used: HashSet<String> = HashSet::new();
    used.insert(PALLET_SHELF.to_string());
    for kit in kits.values() {
        if let Some(arr) = kit.as_array() {
            for pair in arr {
                if let Some(item) = pair
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                {
                    used.insert(item.to_string());
                }
            }
        }
    }

    let item_entry = |item: &str| -> JsonValue {
        let p = table
            .and_then(|t| t.get(item))
            .and_then(|r| r.get("p"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let v_arr = furniture
            .and_then(|f| f.get(item))
            .and_then(|fv| fv.get("v"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut im = Map::new();
        im.insert("p".to_string(), jf(p));
        im.insert("v".to_string(), JsonValue::Array(v_arr));
        JsonValue::Object(im)
    };

    let mut ordered_used: Vec<&String> = used.iter().collect();
    ordered_used.sort();
    let mut items_map = Map::new();
    let mut sold_by: BTreeSet<String> = BTreeSet::new();
    for item in ordered_used {
        let entry = item_entry(item);
        if let Some(arr) = entry.get("v").and_then(|v| v.as_array()) {
            for v in arr {
                if let Some(s) = v.as_str() {
                    sold_by.insert(s.to_string());
                }
            }
        }
        items_map.insert(item.clone(), entry);
    }
    let vendors_rule = rules.get("vendors").and_then(|v| v.as_object());
    let vehicle_prices = rules.get("vehicles").and_then(|v| v.as_object());

    let mut instances: HashMap<SaveKey, u32> = HashMap::new();
    for v in save.root_items("VehicleInstances") {
        if v.tag == TAG_OBJ
            && let Some(id_val) = save.prop_deref(v.payload, "id")
            && let Some(k) = save_any_key(save, id_val)
        {
            instances.insert(k, v.payload);
        }
    }
    let mut regs: HashMap<String, u32> = HashMap::new();
    for &r in regs_list {
        if let Some(addr) = address_of(save, r) {
            regs.insert(site_key(Some(&addr)), r);
        }
    }
    let mut contracts: HashMap<String, BTreeMap<String, bool>> = HashMap::new();
    let partnerships = save.root_items("importPartnerships");
    for partnership in &partnerships {
        if partnership.tag != TAG_OBJ {
            continue;
        }
        let active = save
            .prop_deref(partnership.payload, "isActive")
            .is_some_and(|v| val_truthy(save, v));
        for product in save.prop_items(partnership.payload, "products") {
            if product.tag != TAG_OBJ {
                continue;
            }
            let where_key = save
                .get_prop_by_name(product.payload, "assignedWarehouse")
                .and_then(|v| save.address(v))
                .map(|a| site_key(Some(&a)))
                .unwrap_or_default();
            if !where_key.is_empty()
                && let Some(slug) = save.prop_str(product.payload, "itemName")
            {
                let slot = contracts
                    .entry(where_key)
                    .or_default()
                    .entry(slug.to_string())
                    .or_insert(false);
                *slot = *slot || active;
            }
        }
    }

    let planner = mod_rules.planner(save);
    let has_planner = planner.as_ref().is_some_and(|p| json_truthy(Some(p)));

    let build_site_obj = |reg_obj: u32, b: &JsonValue, bkey: &str| -> JsonValue {
        let mut obj = building_row(save, reg_obj, mod_rules)
            .and_then(|r| r.as_object())
            .cloned()
            .unwrap_or_default();
        let m2 = obj.get("m").cloned().unwrap_or(JsonValue::Null);
        obj.insert("key".to_string(), js(bkey));
        obj.insert(
            "hood".to_string(),
            b.get("neighbourhood").cloned().unwrap_or(JsonValue::Null),
        );
        obj.insert("m2".to_string(), m2);
        JsonValue::Object(obj)
    };

    let mut sites = Map::new();
    for b in businesses {
        let kind = match b.get("typeSlug").and_then(|v| v.as_str()) {
            Some("ba:businesstype_factory") => "factory",
            Some("ba:businesstype_warehouse") => "depot",
            _ => continue,
        };
        let Some(bkey) = b.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(&reg) = regs.get(bkey) else {
            continue;
        };
        let mut vehicles_arr = Vec::new();
        for slot in save.prop_items(reg, "vehicleSlots") {
            if slot.tag != TAG_OBJ {
                continue;
            }
            if let Some(vid_val) = save.prop_deref(slot.payload, "vehicleInstanceId")
                && let Some(vk) = save_scalar_key(save, vid_val)
                && let Some(&vobj) = instances.get(&vk)
            {
                let vtype = vehicle_type(save, vobj).map(js).unwrap_or(JsonValue::Null);
                let has_driver = save
                    .prop_deref(slot.payload, "employeeDriverId")
                    .is_some_and(|v| val_truthy(save, v));
                vehicles_arr.push(JsonValue::Array(vec![vtype, jb(has_driver)]));
            }
        }
        let placed = placed_items(save, reg);
        let shelves = placed.get(PALLET_SHELF).copied().unwrap_or(0);
        let imports: Vec<JsonValue> = contracts
            .get(bkey)
            .map(|cm| {
                cm.iter()
                    .map(|(slug, &active)| JsonValue::Array(vec![js(slug), jb(active)]))
                    .collect()
            })
            .unwrap_or_default();
        let mut sm = Map::new();
        sm.insert("kind".to_string(), js(kind));
        sm.insert("shelves".to_string(), ji(shelves));
        if has_planner {
            sm.insert("open".to_string(), open_hours_json(save, reg));
            sm.insert("building".to_string(), build_site_obj(reg, b, bkey));
        }
        sm.insert("imports".to_string(), JsonValue::Array(imports));
        sm.insert("vehicles".to_string(), JsonValue::Array(vehicles_arr));
        if kind == "factory" {
            sm.insert(
                "days".to_string(),
                JsonValue::Object(factory_days(save, reg)),
            );
        }
        sites.insert(bkey.to_string(), JsonValue::Object(sm));
    }

    let mut roles: HashMap<&str, i64> = HashMap::new();
    for p in staff {
        if let Some(sk) = p.get("skill").and_then(|v| v.as_str()) {
            *roles.entry(sk).or_insert(0) += 1;
        }
    }

    let mut hq_support = Map::new();
    if has_planner {
        let headquarters: Vec<(&JsonValue, &str, u32)> = businesses
            .iter()
            .filter_map(|b| {
                if b.get("typeSlug").and_then(|v| v.as_str()) != Some(PLAN_HQ) {
                    return None;
                }
                let bkey = b.get("key").and_then(|v| v.as_str())?;
                let &r = regs.get(bkey)?;
                Some((b, bkey, r))
            })
            .collect();
        if headquarters.len() == 1 {
            let (hq, hq_key, hq_reg) = headquarters[0];
            hq_support.insert("site".to_string(), build_site_obj(hq_reg, hq, hq_key));
            hq_support.insert("open".to_string(), open_hours_json(save, hq_reg));
        }
        let mut catalogue = OutfitCatalogue::new(&rules, &prices);
        let computers: Vec<String> = catalogue
            .flagged(WORK_COMPUTER_FLAG)
            .into_iter()
            .filter(|item| table.is_some_and(|t| t.contains_key(item)))
            .collect();
        let computer = computers.iter().min_by(|a, b| {
            let pa = table
                .and_then(|t| t.get(*a))
                .and_then(|r| r.get("p"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let pb = table
                .and_then(|t| t.get(*b))
                .and_then(|r| r.get("p"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            pa.total_cmp(&pb).then_with(|| a.cmp(b))
        });
        let mut ws_items: Vec<String> = Vec::new();
        let ws_lines: Vec<JsonValue> = if let Some(comp) = computer {
            ws_items.push(comp.clone());
            let mut out = vec![JsonValue::Array(vec![js(comp), ji(1)])];
            for mount in catalogue.mounts(PLAN_HQ, comp) {
                ws_items.push(mount.clone());
                out.push(JsonValue::Array(vec![js(mount), ji(1)]));
            }
            out
        } else {
            Vec::new()
        };
        hq_support.insert("workstationLines".to_string(), JsonValue::Array(ws_lines));

        if headquarters.len() == 1 {
            let (_, _, hq_reg) = headquarters[0];
            let groups = station_groups(save, hq_reg);
            let mut occupied: HashSet<Option<String>> = HashSet::new();
            for day_val in save.prop_items(hq_reg, "scheduleDays") {
                if day_val.tag != TAG_OBJ {
                    continue;
                }
                for shift in save.prop_items(day_val.payload, "workShifts") {
                    if shift.tag == TAG_OBJ
                        && save
                            .prop_deref(shift.payload, "employeeId")
                            .is_some_and(|v| val_truthy(save, v))
                    {
                        occupied.insert(
                            save.prop_str(shift.payload, "itemInstanceId")
                                .map(str::to_string),
                        );
                    }
                }
            }
            let comp_set: HashSet<&str> = computers.iter().map(String::as_str).collect();
            let mut spares = 0i64;
            for item_obj in item_instances(save, hq_reg) {
                let Some(slug) = save.prop_str(item_obj, "itemName") else {
                    continue;
                };
                let identity = save.prop_str(item_obj, "id").map(str::to_string);
                if !comp_set.contains(slug) || occupied.contains(&identity) {
                    continue;
                }
                let mount_groups: Vec<Vec<&str>> = match furniture
                    .and_then(|f| f.get(slug))
                    .and_then(|fv| fv.get("m"))
                    .and_then(|v| v.as_array())
                {
                    Some(arr) if !arr.is_empty() => {
                        if arr[0].is_array() {
                            arr.iter()
                                .map(|g| {
                                    g.as_array()
                                        .map(|ga| ga.iter().filter_map(|x| x.as_str()).collect())
                                        .unwrap_or_default()
                                })
                                .collect()
                        } else {
                            vec![arr.iter().filter_map(|x| x.as_str()).collect()]
                        }
                    }
                    _ => Vec::new(),
                };
                let empty_set = HashSet::new();
                let group_set = identity
                    .as_deref()
                    .and_then(|id| groups.get(id))
                    .unwrap_or(&empty_set);
                if mount_groups
                    .iter()
                    .all(|opts| opts.iter().any(|&o| group_set.contains(o)))
                {
                    spares += 1;
                }
            }
            hq_support.insert("spareWorkstations".to_string(), ji(spares));
            hq_support.insert(
                "spareWorkstationsBasis".to_string(),
                js("unassigned-complete-furniture-groups"),
            );
        }

        for item in ws_items {
            used.insert(item.clone());
            let entry = item_entry(&item);
            if let Some(arr) = entry.get("v").and_then(|v| v.as_array()) {
                for v in arr {
                    if let Some(s) = v.as_str() {
                        sold_by.insert(s.to_string());
                    }
                }
            }
            items_map.insert(item, entry);
        }
    }

    let mut query_ids: Vec<String> = used.iter().cloned().collect();
    for id in product_identities.values() {
        query_ids.push(id.clone());
    }
    let raw_missing: HashSet<String> = mod_rules
        .price_unavailable(save, &query_ids)
        .into_iter()
        .collect();
    let mut missing_set: BTreeSet<String> = BTreeSet::new();
    for u in &used {
        if raw_missing.contains(u) {
            missing_set.insert(u.clone());
        }
    }
    for (slug, identity) in &product_identities {
        if raw_missing.contains(identity) {
            missing_set.insert(slug.clone());
        }
    }
    let missing_prices: Vec<String> = missing_set.into_iter().collect();

    let mut game = Map::new();
    game.insert(
        "prices".to_string(),
        gv_prop_round_or_float(save, gv, "marketPriceMultiplier", 1.0, 4),
    );
    game.insert(
        "export".to_string(),
        gv_rule_round(save, gv, "exportMultiplier", 4),
    );
    game.insert(
        "wages".to_string(),
        gv_rule_round(save, gv, "employeeHourlySalaryMultiplier", 4),
    );
    game.insert("agent".to_string(), ji(agent));
    game.insert(
        "agentName".to_string(),
        agents.first().map(|a| js(&a.1)).unwrap_or(JsonValue::Null),
    );
    game.insert("installFee".to_string(), ji(INSTALL_FEE_PER_M2));
    game.insert("delivery".to_string(), ji(FURNITURE_DELIVERY_FEE));
    game.insert("driverHours".to_string(), jf_raw(DRIVER_DAY_HOURS));
    game.insert("hqHours".to_string(), ji(HQ_WEEK_HOURS));

    let mut skills_map = Map::new();
    if let Some(smap) = rules.get("skills").and_then(|v| v.as_object()) {
        let mut sorted_skills: Vec<(&String, &JsonValue)> = smap.iter().collect();
        sorted_skills.sort_by_key(|(k, _)| *k);
        for (skill, wage) in sorted_skills {
            if matches!(
                skill.as_str(),
                "ba:skill_factoryworker"
                    | "ba:skill_deliverydriver"
                    | "ba:skill_purchasingagent"
                    | "ba:skill_logisticsmanager"
            ) {
                skills_map.insert(skill.clone(), wage.clone());
            }
        }
    }

    let mut shelf_obj = Map::new();
    shelf_obj.insert("item".to_string(), js(PALLET_SHELF));
    shelf_obj.insert(
        "p".to_string(),
        items_map
            .get(PALLET_SHELF)
            .and_then(|x| x.get("p"))
            .cloned()
            .unwrap_or_else(|| jf(0.0)),
    );
    let shelf_cc = furniture
        .and_then(|f| f.get(PALLET_SHELF))
        .and_then(|fv| fv.get("cc"));
    shelf_obj.insert(
        "cc".to_string(),
        if json_truthy(shelf_cc) {
            shelf_cc.cloned().unwrap()
        } else {
            ji(PALLET_SHELF_BOXES)
        },
    );

    let mut vehicles_map = Map::new();
    for (role, kind) in [("truck", FACTORY_TRUCK), ("van", DEPOT_VAN)] {
        let vp = vehicle_prices
            .and_then(|m| m.get(kind))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let mut vm = Map::new();
        vm.insert("type".to_string(), js(kind));
        vm.insert("p".to_string(), jf(vp));
        vm.insert("name".to_string(), js(names.label(Some(kind), "-")));
        vm.insert("dealer".to_string(), js(VEHICLE_DEALER.0));
        vm.insert("at".to_string(), js(VEHICLE_DEALER.1));
        vm.insert("hood".to_string(), js(VEHICLE_DEALER.2));
        vehicles_map.insert(role.to_string(), JsonValue::Object(vm));
    }

    let mut vendors_map = Map::new();
    if let Some(vm) = vendors_rule {
        for key in sold_by {
            if let Some(val) = vm.get(&key) {
                vendors_map.insert(key, val.clone());
            }
        }
    }

    hq_support.insert(
        "agents".to_string(),
        ji(roles.get("ba:skill_purchasingagent").copied().unwrap_or(0)),
    );
    hq_support.insert("contracts".to_string(), ji(partnerships.len() as i64));
    hq_support.insert(
        "managers".to_string(),
        ji(roles.get("ba:skill_logisticsmanager").copied().unwrap_or(0)),
    );
    hq_support.insert("managed".to_string(), ji(sites.len() as i64));

    let compatibility = mod_rules.capabilities();
    let occupancy = mod_rules.occupancy();

    let mut out = Map::new();
    if json_truthy(Some(compatibility)) {
        out.insert("compatibility".to_string(), compatibility.clone());
    }
    if let Some(p) = planner
        && json_truthy(Some(&p))
    {
        out.insert("modEconomy".to_string(), p);
    }
    if let Some(occ) = occupancy
        && json_truthy(Some(occ))
    {
        out.insert("economyExpansion".to_string(), occ.clone());
    }
    out.insert("game".to_string(), JsonValue::Object(game));
    out.insert("skills".to_string(), JsonValue::Object(skills_map));
    out.insert("products".to_string(), JsonValue::Object(facts_map));
    if !missing_prices.is_empty() {
        out.insert(
            "priceUnavailable".to_string(),
            JsonValue::Array(missing_prices.into_iter().map(js).collect()),
        );
    }
    out.insert("kits".to_string(), JsonValue::Object(kits));
    out.insert("shelf".to_string(), JsonValue::Object(shelf_obj));
    out.insert("vehicles".to_string(), JsonValue::Object(vehicles_map));
    out.insert("items".to_string(), JsonValue::Object(items_map));
    out.insert("vendors".to_string(), JsonValue::Object(vendors_map));
    out.insert("sites".to_string(), JsonValue::Object(sites));
    out.insert("hq".to_string(), JsonValue::Object(hq_support));
    JsonValue::Object(out)
}
