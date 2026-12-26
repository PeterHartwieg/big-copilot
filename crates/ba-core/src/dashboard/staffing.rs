use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::mods;
use crate::msg::{MsgVal, json_text, msg_s, plain, tok};
use crate::save::arena::{
    Save, TAG_BOOL, TAG_F32, TAG_F64, TAG_I32, TAG_I64, TAG_NULL, TAG_OBJ, TAG_RAW, TAG_STR, Value,
};
use crate::save::names::Names;

use super::data::{ModRules, StaticData};
use super::util::{
    CLEANING_SHIFT, CLEANING_SKILL, EMPTY_TYPE, OFFICE_POST_RATE, SERVICE_SKILL, SIZING_MODES,
    address_of, door_caps, is_cost_centre_type, is_office_type, is_overhead_type, is_retail_type,
    item_instances, jb, jf, ji, js, money, open_hours, py_round, site_key, size_cap,
};

pub const AT_CAP: f64 = 0.95;
pub const HOUR_WEEKS_THIN: i64 = 2;
pub const CAPPED_INITIAL_BUILD: i64 = 2847;
pub const SHIFT_CAP: i64 = 12;
pub const SLACK_SHARE: f64 = 0.10;
pub const MIN_SPLIT: i64 = 4;
pub const FULL_TIME: (i64, i64) = (30, 50);
pub const PART_TIME_FLOOR: i64 = 10;
pub const SECURITY_SKILL: &str = "ba:skill_securityguard";
pub const HIRE_ID: &str = "hire:";
pub const FACTORY_SKILL: &str = "ba:skill_factoryworker";
pub const FACTORY_RUN_START: i64 = 6;
pub const STEP_DOWN_MISSES: usize = 3;
pub const DEMAND_RUN_DAYS: i64 = 9;
pub const OFFICE_ALWAYS_ON: i64 = 3;
pub const OFFICE_FULL_DOOR: i64 = 50;
pub const OFFICE_DAY: (i64, i64) = (8, 22);
pub const OFFICE_CUT_GAP: i64 = 2;

const SHOP_SKILLS: &[&str] = &[
    "ba:skill_customerservice",
    "ba:skill_securityguard",
    CLEANING_SKILL,
];

pub type FactoryPosts = HashMap<String, Vec<JsonValue>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JobDemand {
    Hours(i64, i64),
    Days(usize),
    DaysOff,
    NoShift(&'static [(i64, i64)]),
    NoCleaning,
    Desk(&'static [&'static str]),
    Building,
    Insurance,
    Happiness,
    Clean,
}

fn job_demand(slug: &str) -> Option<JobDemand> {
    match slug {
        "ba:jobdemand_fulltime" => Some(JobDemand::Hours(30, 50)),
        "ba:jobdemand_parttime" => Some(JobDemand::Hours(10, 30)),
        "ba:jobdemand_fourdaysweek" => Some(JobDemand::Days(4)),
        "ba:jobdemand_fivedaysweek" => Some(JobDemand::Days(5)),
        "ba:jobdemand_freeweekends" => Some(JobDemand::DaysOff),
        "ba:jobdemand_nomornings" => Some(JobDemand::NoShift(&[(6, 10)])),
        "ba:jobdemand_noafternoons" => Some(JobDemand::NoShift(&[(14, 16)])),
        "ba:jobdemand_noevenings" => Some(JobDemand::NoShift(&[(18, 22)])),
        "ba:jobdemand_nonights" => Some(JobDemand::NoShift(&[(22, 24), (0, 4)])),
        "ba:jobdemand_nocleaning" => Some(JobDemand::NoCleaning),
        "ba:jobdemand_hascalculator" => Some(JobDemand::Desk(&["calculator"])),
        "ba:jobdemand_hascomputermonitor" => Some(JobDemand::Desk(&["computermonitor"])),
        "ba:jobdemand_hasdeskcalendar" => Some(JobDemand::Desk(&["deskcalendar"])),
        "ba:jobdemand_hasdeskglobe" => Some(JobDemand::Desk(&["deskglobe"])),
        "ba:jobdemand_hasgraphictablet" => {
            Some(JobDemand::Desk(&["graphictablet", "graphictabletwithscreen"]))
        }
        "ba:jobdemand_hasgraphictabletwithscreen" => {
            Some(JobDemand::Desk(&["graphictabletwithscreen"]))
        }
        "ba:jobdemand_hasmousepad" => Some(JobDemand::Desk(&["mousepad"])),
        "ba:jobdemand_hasofficephone" => Some(JobDemand::Desk(&["officephone"])),
        "ba:jobdemand_hasphone" => Some(JobDemand::Desk(&["officephone", "classicphone"])),
        "ba:jobdemand_seatedatmultipurposechair" => Some(JobDemand::Desk(&[
            "multipurposechair",
            "officechair2",
            "eameschair",
        ])),
        "ba:jobdemand_seatedatofficechair" => Some(JobDemand::Desk(&[
            "officechair",
            "multipurposechair",
            "officechair2",
            "eameschair",
        ])),
        "ba:jobdemand_seatedatofficechair2" => {
            Some(JobDemand::Desk(&["officechair2", "eameschair"]))
        }
        "ba:jobdemand_seatedatofficedesk1" => Some(JobDemand::Desk(&[
            "officedesk1",
            "officedesk2left",
            "officedesk2right",
        ])),
        "ba:jobdemand_seatedatofficedesk2" => {
            Some(JobDemand::Desk(&["officedesk2left", "officedesk2right"]))
        }
        "ba:jobdemand_coffeemachine"
        | "ba:jobdemand_hasprinter"
        | "ba:jobdemand_largemeetingtable"
        | "ba:jobdemand_sofa"
        | "ba:jobdemand_standardfridge"
        | "ba:jobdemand_watercooler" => Some(JobDemand::Building),
        "ba:jobdemand_bronzehealthinsurance"
        | "ba:jobdemand_silverhealthinsurance"
        | "ba:jobdemand_goldhealthinsurance" => Some(JobDemand::Insurance),
        "ba:jobdemand_peacefulworkenvironment" => Some(JobDemand::Happiness),
        "ba:jobdemand_cleanworkplace" => Some(JobDemand::Clean),
        _ => None,
    }
}

fn is_schedule_demand(slug: &str) -> bool {
    matches!(
        job_demand(slug),
        Some(
            JobDemand::Hours(_, _)
                | JobDemand::Days(_)
                | JobDemand::DaysOff
                | JobDemand::NoShift(_)
                | JobDemand::NoCleaning
        )
    )
}

fn is_driving_demand(slug: &str) -> bool {
    matches!(
        job_demand(slug),
        Some(JobDemand::NoShift(_) | JobDemand::DaysOff | JobDemand::Days(_))
    )
}

fn cover_station(slug: &str) -> Option<(&'static str, &'static str)> {
    match slug {
        "ba:itemname_cleaningstation" => Some(("clean", CLEANING_SKILL)),
        "ba:itemname_securityguardlocker" => Some(("security", SECURITY_SKILL)),
        _ => None,
    }
}

fn assign_skills(type_slug: &str) -> Option<&'static [&'static str]> {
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
        "ba:businesstype_gym" => {
            Some(&["ba:skill_gymtrainer", "ba:skill_securityguard", CLEANING_SKILL])
        }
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
        "ba:businesstype_eventplanningagency" => {
            Some(&["ba:skill_eventplanner", CLEANING_SKILL])
        }
        "ba:businesstype_graphicdesigner" => {
            Some(&["ba:skill_graphicdesigner", CLEANING_SKILL])
        }
        "ba:businesstype_lawfirm" => Some(&["ba:skill_lawyer", CLEANING_SKILL]),
        "ba:businesstype_travelagency" => Some(&["ba:skill_travelagent", CLEANING_SKILL]),
        "ba:businesstype_webdevelopmentagency" => {
            Some(&["ba:skill_programmer", CLEANING_SKILL])
        }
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

fn is_factory_type(slug: &str) -> bool {
    is_cost_centre_type(slug) && !is_overhead_type(slug)
}

pub fn business_kind(type_slug: &str) -> &'static str {
    if type_slug == EMPTY_TYPE || type_slug.is_empty() {
        return "";
    }
    if is_retail_type(type_slug) {
        return "shop";
    }
    if is_office_type(type_slug) {
        return "office";
    }
    if is_factory_type(type_slug) {
        return "factory";
    }
    if type_slug == "ba:businesstype_headquarters" {
        return "hq";
    }
    if is_overhead_type(type_slug) {
        return "warehouse";
    }
    ""
}

pub fn business_kind_of(business: &JsonValue) -> Option<&'static str> {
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
        if is_factory_type(s) {
            return Some("factory");
        }
        if s == "ba:businesstype_headquarters" {
            return Some("hq");
        }
        if is_overhead_type(s) {
            return Some("warehouse");
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum IdVal {
    Null,
    Int(i64),
    Str(String),
}

impl IdVal {
    fn from_json(v: &JsonValue) -> Self {
        match v {
            JsonValue::Null => IdVal::Null,
            JsonValue::Number(n) => {
                if let Some(i) = n.as_i64() {
                    IdVal::Int(i)
                } else {
                    IdVal::Str(n.to_string())
                }
            }
            JsonValue::String(s) => IdVal::Str(s.clone()),
            other => IdVal::Str(other.to_string()),
        }
    }

    fn from_save(save: &Save, v: Value) -> Self {
        let d = save.deref(v);
        match d.tag {
            TAG_NULL => IdVal::Null,
            TAG_I32 | TAG_I64 => save
                .value_as_i64(d)
                .map(IdVal::Int)
                .unwrap_or(IdVal::Null),
            TAG_STR => save
                .value_as_str(d)
                .map(|s| IdVal::Str(s.to_string()))
                .unwrap_or(IdVal::Null),
            _ => IdVal::from_json(&save.value_to_json(d)),
        }
    }

    fn to_json(&self) -> JsonValue {
        match self {
            IdVal::Null => JsonValue::Null,
            IdVal::Int(i) => ji(*i),
            IdVal::Str(s) => js(s.clone()),
        }
    }

    fn py_str(&self) -> String {
        match self {
            IdVal::Null => "None".to_string(),
            IdVal::Int(i) => i.to_string(),
            IdVal::Str(s) => s.clone(),
        }
    }

    fn is_null(&self) -> bool {
        matches!(self, IdVal::Null)
    }

    fn in_order_key(&self) -> (bool, String) {
        (self.is_null(), self.py_str())
    }
}

#[inline]
fn cmp_f64(a: f64, b: f64) -> Ordering {
    if a == b {
        Ordering::Equal
    } else {
        a.total_cmp(&b)
    }
}

fn py_sum_f64(iter: impl IntoIterator<Item = f64>) -> f64 {
    let mut hi = 0.0f64;
    let mut lo = 0.0f64;
    for x in iter {
        let t = hi + x;
        if hi.abs() >= x.abs() {
            lo += (hi - t) + x;
        } else {
            lo += (x - t) + hi;
        }
        hi = t;
    }
    hi + lo
}

#[inline]
fn range_mask(start: i64, end: i64) -> u32 {
    let s = start.clamp(0, 24) as u32;
    let e = end.clamp(0, 24) as u32;
    if e <= s {
        0
    } else {
        let len = e - s;
        let bits = if len >= 32 { u32::MAX } else { (1u32 << len) - 1 };
        bits << s
    }
}

#[inline]
fn ceil_div(a: i64, b: i64) -> i64 {
    if a <= 0 {
        0
    } else {
        (a + b - 1) / b
    }
}

#[inline]
fn is_weekend(wd: usize) -> bool {
    wd == 6 || wd == 0
}

fn opt_str_in_order_key(k: &Option<String>) -> (bool, &str) {
    match k {
        Some(s) => (false, s.as_str()),
        None => (true, "None"),
    }
}

fn in_order_opt_strings<'a>(iter: impl IntoIterator<Item = &'a Option<String>>) -> Vec<Option<String>> {
    let mut v: Vec<Option<String>> = iter.into_iter().cloned().collect();
    v.sort_by(|a, b| opt_str_in_order_key(a).cmp(&opt_str_in_order_key(b)));
    v
}

fn in_order_ids<'a>(iter: impl IntoIterator<Item = &'a IdVal>) -> Vec<IdVal> {
    let mut v: Vec<IdVal> = iter.into_iter().cloned().collect();
    v.sort_by_key(|a| a.in_order_key());
    v
}

fn opt_id_py_str(id: &Option<IdVal>) -> String {
    match id {
        Some(v) => v.py_str(),
        None => "None".to_string(),
    }
}

fn label_str(names: &Names, key: &str) -> String {
    if key.is_empty() {
        String::new()
    } else {
        names.label(Some(key), "")
    }
}

fn label_opt(names: &Names, key: Option<&str>) -> JsonValue {
    match key {
        None => JsonValue::Null,
        Some("") => js(""),
        Some(k) => js(names.label(Some(k), "")),
    }
}

fn json_truthy(v: Option<&JsonValue>) -> bool {
    match v {
        None | Some(JsonValue::Null) => false,
        Some(JsonValue::Bool(b)) => *b,
        Some(JsonValue::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(JsonValue::Array(a)) => !a.is_empty(),
        Some(JsonValue::Object(o)) => !o.is_empty(),
    }
}

fn save_value_truthy(save: &Save, v: Value) -> bool {
    let d = save.deref(v);
    match d.tag {
        TAG_NULL => false,
        TAG_BOOL => d.payload != 0,
        TAG_I32 => (d.payload as i32) != 0,
        TAG_I64 => save.big_ints[d.payload as usize] != 0,
        TAG_F32 => f32::from_bits(d.payload) != 0.0,
        TAG_F64 => save.f64s[d.payload as usize] != 0.0,
        TAG_STR => !save.get_str_bytes(d.payload).is_empty(),
        TAG_OBJ => {
            let obj = save.objects[d.payload as usize];
            save.obj_type_id(d.payload, obj).is_some()
                || obj.has_ref_id()
                || save.obj_prop_len(d.payload, obj) > 0
                || obj.has_items()
                || obj.has_vals()
        }
        TAG_RAW => !save.get_raw_bytes(d.payload).is_empty(),
        _ => false,
    }
}

fn staff_addr(entry: &JsonValue) -> Option<(String, i64)> {
    let arr = entry.get("addr")?.as_array()?;
    if arr.len() < 2 {
        return None;
    }
    let street = arr[0].as_str()?;
    let num = arr[1].as_i64()?;
    Some((street.to_string(), num))
}

fn all_day_open() -> Vec<Vec<[i64; 2]>> {
    vec![vec![[0, 24]]; 7]
}

fn role_key_json(role: &JsonValue) -> Option<String> {
    match role.get("key") {
        Some(v) => v.as_str().map(str::to_string),
        None => role.get("skill").and_then(|v| v.as_str()).map(str::to_string),
    }
}

fn station_role_json(station: &JsonValue) -> Option<String> {
    match station.get("role") {
        Some(v) => v.as_str().map(str::to_string),
        None => station
            .get("skill")
            .and_then(|v| v.as_str())
            .map(str::to_string),
    }
}

fn unstaffable_rows(
    counts: &HashMap<String, i64>,
    skills: &HashMap<String, String>,
    names: &Names,
) -> Vec<JsonValue> {
    let mut rows: Vec<(String, String, JsonValue)> = counts
        .iter()
        .map(|(slug, &n)| {
            let station = label_str(names, slug);
            let skill = skills.get(slug).cloned().unwrap_or_default();
            let role = label_str(names, &skill);
            let mut m = Map::new();
            m.insert("slug".to_string(), js(slug.clone()));
            m.insert("station".to_string(), js(station.clone()));
            m.insert("skill".to_string(), js(skill));
            m.insert("role".to_string(), js(role));
            m.insert("n".to_string(), ji(n));
            (station, slug.clone(), JsonValue::Object(m))
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    rows.into_iter().map(|(_, _, v)| v).collect()
}

fn capped_cells(grid: &GridData) -> HashSet<(usize, usize)> {
    let mut out = HashSet::new();
    for wd in 0..7 {
        if grid.thin[wd] {
            continue;
        }
        for hour in 0..24 {
            if let Some(c) = grid.customers[wd][hour] {
                let eff = grid.effective[wd][hour];
                if eff != 0.0 && c >= eff * AT_CAP {
                    out.insert((wd, hour));
                }
            }
        }
    }
    out
}

fn initial_customers(
    build_at_start: Option<i64>,
    size_cap_val: Option<i64>,
    type_slug: &str,
    sqm: f64,
    products: &[String],
    demand_curves: &JsonValue,
) -> f64 {
    if build_at_start.unwrap_or(0) >= CAPPED_INITIAL_BUILD {
        return match size_cap_val {
            Some(c) if c > 0 => c as f64,
            _ => 0.0,
        };
    }
    let Some(curve) = demand_curves
        .get("types")
        .and_then(|t| t.get(type_slug))
        .filter(|v| v.is_object())
    else {
        return 0.0;
    };
    let ratios = demand_curves.get("items");
    let primary: HashSet<&str> = curve
        .get("p")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
        .unwrap_or_default();
    let mut best: Option<f64> = None;
    for name in products {
        if primary.contains(name.as_str()) {
            let r = ratios
                .and_then(|m| m.get(name))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            best = Some(match best {
                None => r,
                Some(b) => b.max(r),
            });
        }
    }
    best.unwrap_or(0.0) * sqm
}

fn arrival_ceiling(
    type_slug: &str,
    initial: f64,
    promotion: f64,
    base_promotion: f64,
    door: i64,
    demand_curves: &JsonValue,
) -> Option<Vec<Vec<i64>>> {
    let curve = demand_curves
        .get("types")
        .and_then(|t| t.get(type_slug))
        .filter(|v| v.is_object())?;
    if initial <= 0.0 {
        return None;
    }
    let day = curve.get("d")?.as_array()?;
    let hour = curve.get("h")?.as_array()?;
    if day.len() < 7 || hour.len() < 24 {
        return None;
    }
    let promo = base_promotion + 0.75 * promotion / 100.0;
    let mut out = Vec::with_capacity(7);
    for d_val in day.iter().take(7) {
        let dv = d_val.as_f64().unwrap_or(0.0);
        let mut row = Vec::with_capacity(24);
        for h_val in hour.iter().take(24) {
            let hv = h_val.as_f64().unwrap_or(0.0);
            let reach = initial * promo * dv * hv;
            let capped = if door != 0 {
                reach.min(door as f64)
            } else {
                reach
            };
            row.push(capped.ceil() as i64);
        }
        out.push(row);
    }
    Some(out)
}

fn fill_stations(demand: f64, rates: &[f64]) -> i64 {
    if demand <= 0.0 {
        return 0;
    }
    let mut sorted = rates.to_vec();
    sorted.sort_by(|a, b| cmp_f64(*b, *a));
    let mut served = 0.0;
    let mut count = 0i64;
    for rate in sorted {
        if served >= demand {
            break;
        }
        served += rate;
        count += 1;
    }
    count
}

#[derive(Clone, Debug)]
struct GridRole {
    key: Option<String>,
    skill: Option<String>,
    label: JsonValue,
    counters: f64,
    station_count: usize,
}

#[derive(Clone, Debug)]
struct GridStation {
    id: IdVal,
    slug: Option<String>,
    name: JsonValue,
    skill: Option<String>,
    role: Option<String>,
    rate: f64,
    rate_json: JsonValue,
}

#[derive(Clone, Debug)]
struct GridData {
    key: String,
    customers: [[Option<f64>; 24]; 7],
    weeks: [i64; 7],
    thin: [bool; 7],
    effective: [[f64; 24]; 7],
    door: i64,
    roles: Vec<GridRole>,
    stations: Vec<GridStation>,
    open: Vec<Vec<[i64; 2]>>,
    unstaffable: Vec<JsonValue>,
}

impl GridData {
    fn from_json(v: &JsonValue) -> Self {
        let key = v
            .get("key")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let mut customers = [[None; 24]; 7];
        if let Some(rows) = v.get("customers").and_then(|x| x.as_array()) {
            for (wd, row) in rows.iter().take(7).enumerate() {
                if let Some(cols) = row.as_array() {
                    for (h, cell) in cols.iter().take(24).enumerate() {
                        customers[wd][h] = cell.as_f64();
                    }
                }
            }
        }
        let mut weeks = [0i64; 7];
        if let Some(ws) = v.get("weeks").and_then(|x| x.as_array()) {
            for (wd, w) in ws.iter().take(7).enumerate() {
                weeks[wd] = w.as_i64().unwrap_or(0);
            }
        }
        let mut thin = [false; 7];
        if let Some(ts) = v.get("thin").and_then(|x| x.as_array()) {
            for (wd, t) in ts.iter().take(7).enumerate() {
                thin[wd] = t.as_bool().unwrap_or(false);
            }
        }
        let mut effective = [[0.0f64; 24]; 7];
        if let Some(rows) = v.get("effective").and_then(|x| x.as_array()) {
            for (wd, row) in rows.iter().take(7).enumerate() {
                if let Some(cols) = row.as_array() {
                    for (h, cell) in cols.iter().take(24).enumerate() {
                        effective[wd][h] = cell.as_f64().unwrap_or(0.0);
                    }
                }
            }
        }
        let door = v.get("door").and_then(|x| x.as_i64()).unwrap_or(0);
        let mut roles = Vec::new();
        if let Some(arr) = v.get("roles").and_then(|x| x.as_array()) {
            for r in arr {
                let key_opt = role_key_json(r);
                let skill = r.get("skill").and_then(|x| x.as_str()).map(str::to_string);
                let label = r.get("label").cloned().unwrap_or(JsonValue::Null);
                let counters = r.get("counters").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let station_count = r
                    .get("stationCount")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0) as usize;
                roles.push(GridRole {
                    key: key_opt,
                    skill,
                    label,
                    counters,
                    station_count,
                });
            }
        }
        let mut stations = Vec::new();
        if let Some(arr) = v.get("stations").and_then(|x| x.as_array()) {
            for s in arr {
                let id = IdVal::from_json(s.get("id").unwrap_or(&JsonValue::Null));
                let slug = s.get("slug").and_then(|x| x.as_str()).map(str::to_string);
                let name = s.get("name").cloned().unwrap_or(JsonValue::Null);
                let skill = s.get("skill").and_then(|x| x.as_str()).map(str::to_string);
                let role = station_role_json(s);
                let rate_json = s.get("rate").cloned().unwrap_or(JsonValue::Null);
                let rate = rate_json.as_f64().unwrap_or(0.0);
                stations.push(GridStation {
                    id,
                    slug,
                    name,
                    skill,
                    role,
                    rate,
                    rate_json,
                });
            }
        }
        let mut open = vec![Vec::new(); 7];
        if let Some(arr) = v.get("open").and_then(|x| x.as_array()) {
            for (wd, day) in arr.iter().take(7).enumerate() {
                if let Some(slots) = day.as_array() {
                    for sl in slots {
                        if let Some(pair) = sl.as_array()
                            && pair.len() >= 2
                        {
                            let a = pair[0].as_i64().unwrap_or(0);
                            let b = pair[1].as_i64().unwrap_or(0);
                            open[wd].push([a, b]);
                        }
                    }
                }
            }
        }
        let unstaffable = v
            .get("unstaffable")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        GridData {
            key,
            customers,
            weeks,
            thin,
            effective,
            door,
            roles,
            stations,
            open,
            unstaffable,
        }
    }
}

#[derive(Clone, Debug)]
struct CoverPost {
    id: IdVal,
    slug: String,
    name: JsonValue,
}

#[derive(Clone, Debug)]
struct NeedEntry {
    need: [[i64; 24]; 7],
    basis: [[&'static str; 24]; 7],
    stations: Option<BTreeMap<usize, [u32; 7]>>,
}

fn role_rates(role: &GridRole, rates: Option<&HashMap<Option<String>, Vec<f64>>>) -> Vec<f64> {
    if let Some(map) = rates
        && let Some(r) = map.get(&role.key)
    {
        return r.clone();
    }
    if role.station_count == 0 {
        return Vec::new();
    }
    vec![role.counters / (role.station_count as f64); role.station_count]
}

fn need_curve(
    grid: &GridData,
    day: Option<&[f64]>,
    ceiling: Option<&[Vec<i64>]>,
    rates: Option<&HashMap<Option<String>, Vec<f64>>>,
) -> HashMap<Option<String>, NeedEntry> {
    let capped = capped_cells(grid);
    let mut measured_days: Vec<usize> = Vec::new();
    for wd in 0..7 {
        if !grid.thin[wd] && grid.customers[wd].iter().any(|c| c.is_some()) {
            measured_days.push(wd);
        }
    }
    let source = measured_days
        .iter()
        .copied()
        .min_by_key(|&wd| (-grid.weeks[wd], wd));

    let mut out = HashMap::new();
    for role in &grid.roles {
        let station_rates = role_rates(role, rates);
        let installed: f64 = py_sum_f64(station_rates.iter().copied());
        let step = station_rates
            .iter()
            .copied()
            .fold(0.0_f64, |acc, v| if v > acc { v } else { acc });

        let cell = |wd: usize, hour: usize| -> (f64, Option<&'static str>) {
            let Some(seen) = grid.customers[wd][hour] else {
                return (0.0, None);
            };
            if grid.thin[wd] {
                return (0.0, None);
            }
            if !capped.contains(&(wd, hour)) {
                return (seen, Some("measured"));
            }
            let served = grid.effective[wd][hour];
            let mut min_bound = served + step;
            if installed != 0.0 {
                min_bound = min_bound.min(installed);
            }
            if grid.door != 0 {
                min_bound = min_bound.min(grid.door as f64);
            }
            if let Some(ceil) = ceiling {
                min_bound = min_bound.min(ceil[wd][hour] as f64);
            }
            (seen.max(min_bound), Some("censored"))
        };

        let mut demand = [[0.0f64; 24]; 7];
        let mut basis = [["none"; 24]; 7];
        for wd in 0..7 {
            for hour in 0..24 {
                let (value, case) = cell(wd, hour);
                if let Some(c) = case {
                    demand[wd][hour] = value;
                    basis[wd][hour] = c;
                } else if let Some(src) = source
                    && let Some(d) = day
                    && d.len() >= 7
                    && d[src] != 0.0
                {
                    let (from_value, from_case) = cell(src, hour);
                    if from_case.is_some() {
                        demand[wd][hour] = from_value * d[wd] / d[src];
                        basis[wd][hour] = "scaled";
                    }
                }
            }
        }
        let mut need = [[0i64; 24]; 7];
        for wd in 0..7 {
            for hour in 0..24 {
                need[wd][hour] = fill_stations(demand[wd][hour], &station_rates);
            }
        }
        out.insert(
            role.key.clone(),
            NeedEntry {
                need,
                basis,
                stations: None,
            },
        );
    }
    out
}

fn cut_run(start: i64, end: i64) -> Vec<(i64, i64)> {
    let length = end - start;
    if length <= 0 {
        return Vec::new();
    }
    let pieces = ceil_div(length, SHIFT_CAP);
    let base = length / pieces;
    let extra = length % pieces;
    let mut out = Vec::with_capacity(pieces as usize);
    let mut at = start;
    for index in 0..pieces {
        let span = base + if index < extra { 1 } else { 0 };
        out.push((at, at + span));
        at += span;
    }
    out
}

fn cut_at(start: i64, end: i64, points: Option<&HashSet<i64>>, snap: bool) -> Vec<(i64, i64)> {
    let mut inner: Vec<i64> = Vec::new();
    let mut candidates: BTreeSet<i64> = BTreeSet::new();
    if let Some(pts) = points {
        for &p in pts {
            if start < p && p < end {
                let adjusted = if snap {
                    p.max(start + MIN_SPLIT).min(end - MIN_SPLIT)
                } else {
                    p
                };
                candidates.insert(adjusted);
            }
        }
    }
    for point in candidates {
        let prev = inner.last().copied().unwrap_or(start);
        if point - prev >= MIN_SPLIT && end - point >= MIN_SPLIT {
            inner.push(point);
        }
    }
    let mut out = Vec::new();
    let mut at = start;
    for point in inner.into_iter().chain(std::iter::once(end)) {
        out.extend(cut_run(at, point));
        at = point;
    }
    out
}

fn runs_from_mask(mask: u32) -> Vec<(i64, i64)> {
    let mut out: Vec<(i64, i64)> = Vec::new();
    let mut start: Option<i64> = None;
    for hour in 0..24i64 {
        let on = (mask & (1u32 << (hour as u32))) != 0;
        match (on, start) {
            (true, None) => start = Some(hour),
            (false, Some(s)) => {
                out.push((s, hour));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, 24));
    }
    out
}

#[derive(Clone, Debug)]
struct WeekState {
    hours: f64,
    busy: [u32; 7],
    days: u8,
    stations: HashSet<(IdVal, usize)>,
}

impl WeekState {
    fn fresh() -> Self {
        Self {
            hours: 0.0,
            busy: [0; 7],
            days: 0,
            stations: HashSet::new(),
        }
    }

    #[inline]
    fn has_day(&self, wd: usize) -> bool {
        (self.days & (1u8 << wd)) != 0
    }

    #[inline]
    fn add_day(&mut self, wd: usize) {
        self.days |= 1u8 << wd;
    }

    #[inline]
    fn discard_day(&mut self, wd: usize) {
        self.days &= !(1u8 << wd);
    }

    #[inline]
    fn day_count(&self) -> usize {
        self.days.count_ones() as usize
    }
}

#[derive(Clone, Debug)]
struct Person {
    id: IdVal,
    name: Option<String>,
    skills: HashSet<String>,
    skill: Option<String>,
    wage: f64,
    wage_basis: Option<String>,
    wage_unavailable: bool,
    addr: Option<(String, i64)>,
    demands: Vec<String>,
    band: Option<(i64, i64)>,
    days: Option<usize>,
    weekends_off: bool,
    blackouts: Vec<(i64, i64)>,
    nocleaning: bool,
    training: bool,
    now: f64,
    now_json: JsonValue,
    home: HashSet<IdVal>,
    desks: Vec<Vec<String>>,
    site: Option<String>,
    hire: bool,
}

#[derive(Clone, Debug)]
pub struct PlanWorld {
    people: HashMap<IdVal, Person>,
    state: HashMap<IdVal, WeekState>,
    bench: Vec<IdVal>,
}

impl PlanWorld {
    pub fn clone_world(&self) -> Self {
        Self {
            people: self.people.clone(),
            state: self.state.clone(),
            bench: self.bench.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SlotShape {
    skill: Option<String>,
    kind: String,
    wd: usize,
    from: i64,
    to: i64,
}

#[derive(Clone, Debug)]
struct Slot {
    wd: usize,
    station: IdVal,
    skill: Option<String>,
    from: i64,
    to: i64,
    kind: String,
}

impl Slot {
    fn shape(&self) -> SlotShape {
        SlotShape {
            skill: self.skill.clone(),
            kind: self.kind.clone(),
            wd: self.wd,
            from: self.from,
            to: self.to,
        }
    }
}

#[derive(Clone, Debug)]
struct Shift {
    uid: u64,
    wd: usize,
    station: IdVal,
    skill: Option<String>,
    from: i64,
    to: i64,
    employee: Option<IdVal>,
    name: Option<String>,
    hours: i64,
    kind: String,
    from_bench: bool,
}

impl Shift {
    fn as_slot(&self) -> Slot {
        Slot {
            wd: self.wd,
            station: self.station.clone(),
            skill: self.skill.clone(),
            from: self.from,
            to: self.to,
            kind: self.kind.clone(),
        }
    }

    fn shape(&self) -> SlotShape {
        SlotShape {
            skill: self.skill.clone(),
            kind: self.kind.clone(),
            wd: self.wd,
            from: self.from,
            to: self.to,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CurrentShift {
    wd: usize,
    station: IdVal,
    from: i64,
    to: i64,
    employee: Option<IdVal>,
    kind: String,
}

#[derive(Clone, Debug)]
struct CurrentRoster {
    shifts: usize,
    fragments: usize,
    cover_fragments: usize,
    cleaning: usize,
    security: usize,
    list: Vec<CurrentShift>,
}

struct UidGen(u64);

impl UidGen {
    fn new() -> Self {
        Self(1)
    }

    fn next(&mut self) -> u64 {
        let v = self.0;
        self.0 += 1;
        v
    }
}

struct HereCtx {
    groups: HashMap<IdVal, HashSet<String>>,
    rostered: HashSet<IdVal>,
    flex: HashMap<IdVal, usize>,
}

fn plan_people(save: &Save, staff: &[JsonValue]) -> HashMap<IdVal, Person> {
    let mut demands: HashMap<IdVal, Vec<String>> = HashMap::new();
    let mut training: HashSet<IdVal> = HashSet::new();
    let mut home: HashMap<IdVal, HashSet<IdVal>> = HashMap::new();

    for reg in save.root_items("BuildingRegistrations") {
        if reg.tag != TAG_OBJ {
            continue;
        }
        for day in save.prop_items(reg.payload, "scheduleDays") {
            if day.tag != TAG_OBJ {
                continue;
            }
            for shift in save.prop_items(day.payload, "workShifts") {
                if shift.tag != TAG_OBJ {
                    continue;
                }
                if let Some(ev) = save.prop_deref(shift.payload, "employeeId")
                    && ev.tag != TAG_NULL
                {
                    let emp_id = IdVal::from_save(save, ev);
                    let post_id = save
                        .prop_deref(shift.payload, "itemInstanceId")
                        .map(|v| IdVal::from_save(save, v))
                        .unwrap_or(IdVal::Null);
                    home.entry(emp_id).or_default().insert(post_id);
                }
            }
        }
    }

    for emp in save.root_items("EmployeeInstances") {
        if emp.tag != TAG_OBJ {
            continue;
        }
        let eid = save
            .prop_deref(emp.payload, "id")
            .map(|v| IdVal::from_save(save, v))
            .unwrap_or(IdVal::Null);
        if let Some(ts) = save.get_prop_by_name(emp.payload, "trainingSession")
            && save_value_truthy(save, ts)
        {
            training.insert(eid.clone());
        }
        let mut seen = HashSet::new();
        let mut held = Vec::new();
        for d in save.prop_items(emp.payload, "demands") {
            if let Some(slug) = save.value_as_str(d)
                && job_demand(slug).is_some()
                && seen.insert(slug.to_string())
            {
                held.push(slug.to_string());
            }
        }
        demands.insert(eid, held);
    }

    let mut out = HashMap::new();
    for person in staff {
        if json_truthy(person.get("streetFood")) {
            continue;
        }
        let pid = IdVal::from_json(person.get("id").unwrap_or(&JsonValue::Null));
        let held = demands.get(&pid).cloned().unwrap_or_default();
        let rules: Vec<JobDemand> = held.iter().filter_map(|s| job_demand(s)).collect();
        let skill = person
            .get("skill")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut skills = HashSet::new();
        if let Some(ref sk) = skill {
            skills.insert(sk.clone());
        }
        let wage = person.get("wage").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let wage_basis = person
            .get("wageBasis")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let wage_unavailable = json_truthy(person.get("wageUnavailable"));
        let addr = staff_addr(person);
        let site = addr.as_ref().map(|a| site_key(Some(a)));
        let band = rules.iter().find_map(|r| match *r {
            JobDemand::Hours(lo, hi) => Some((lo, hi)),
            _ => None,
        });
        let days = rules.iter().find_map(|r| match *r {
            JobDemand::Days(d) => Some(d),
            _ => None,
        });
        let weekends_off = rules.iter().any(|r| matches!(r, JobDemand::DaysOff));
        let mut blackouts: Vec<(i64, i64)> = rules
            .iter()
            .filter_map(|r| match *r {
                JobDemand::NoShift(ws) => Some(ws),
                _ => None,
            })
            .flat_map(|ws| ws.iter().copied())
            .collect();
        blackouts.sort();
        let nocleaning = rules.iter().any(|r| matches!(r, JobDemand::NoCleaning));
        let desks: Vec<Vec<String>> = rules
            .iter()
            .filter_map(|r| match *r {
                JobDemand::Desk(names) => Some(
                    names
                        .iter()
                        .map(|n| format!("ba:itemname_{n}"))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .collect();
        let name = person
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let (now, now_json) = match person.get("hours") {
            Some(v) if json_truthy(Some(v)) => (v.as_f64().unwrap_or(0.0), v.clone()),
            _ => (0.0, ji(0)),
        };
        let is_training = training.contains(&pid);
        let emp_home = home.get(&pid).cloned().unwrap_or_default();
        out.insert(
            pid.clone(),
            Person {
                id: pid,
                name,
                skills,
                skill,
                wage,
                wage_basis,
                wage_unavailable,
                addr,
                demands: held,
                band,
                days,
                weekends_off,
                blackouts,
                nocleaning,
                training: is_training,
                now,
                now_json,
                home: emp_home,
                desks,
                site,
                hire: false,
            },
        );
    }
    out
}

pub fn plan_world(save: &Save, staff: &[JsonValue]) -> PlanWorld {
    let people = plan_people(save, staff);
    let state: HashMap<IdVal, WeekState> = people
        .keys()
        .map(|pid| (pid.clone(), WeekState::fresh()))
        .collect();
    let bench: Vec<IdVal> = in_order_ids(people.keys())
        .into_iter()
        .filter(|pid| {
            let p = &people[pid];
            p.addr.is_none() && !p.training && !p.wage_unavailable
        })
        .collect();
    PlanWorld {
        people,
        state,
        bench,
    }
}

fn week_without(entry: &WeekState, shift: &Shift) -> WeekState {
    let wd = shift.wd;
    let mut busy = entry.busy;
    busy[wd] &= !range_mask(shift.from, shift.to);
    let mut days = entry.days;
    if busy[wd] == 0 {
        days &= !(1u8 << wd);
    }
    WeekState {
        hours: entry.hours - (shift.to - shift.from) as f64,
        busy,
        days,
        stations: entry.stations.clone(),
    }
}

fn usable(person: &Person, skill: Option<&str>, kind: &str) -> bool {
    if let Some(sk) = skill.filter(|s| !s.is_empty())
        && !person.skills.contains(sk)
    {
        return false;
    }
    !(kind == "clean" && (person.nocleaning || person.skills.contains(SERVICE_SKILL)))
}

fn may_take(person: &Person, slot: &Slot) -> bool {
    if !usable(person, slot.skill.as_deref(), &slot.kind) {
        return false;
    }
    if person.weekends_off && is_weekend(slot.wd) {
        return false;
    }
    !person
        .blackouts
        .iter()
        .any(|&(low, high)| low < slot.to && slot.from < high)
}

fn has_room(person: &Person, state: &WeekState, slot: &Slot) -> bool {
    let hours = slot.to - slot.from;
    let busy = state.busy[slot.wd];
    if (busy.count_ones() as i64) + hours > SHIFT_CAP {
        return false;
    }
    if (busy & range_mask(slot.from, slot.to)) != 0 {
        return false;
    }
    let max_h = person.band.map(|b| b.1).unwrap_or(FULL_TIME.1) as f64;
    if state.hours + (hours as f64) > max_h {
        return false;
    }
    if let Some(max_days) = person.days
        && !state.has_day(slot.wd)
        && state.day_count() >= max_days
    {
        return false;
    }
    true
}

fn can_work(person: &Person, state: &WeekState, slot: &Slot) -> bool {
    may_take(person, slot) && has_room(person, state, slot)
}

fn desk_fits(person: &Person, slot: &Slot, here: &HereCtx) -> bool {
    if person.desks.is_empty() || here.groups.is_empty() {
        return true;
    }
    let Some(held) = here.groups.get(&slot.station) else {
        return false;
    };
    person
        .desks
        .iter()
        .all(|names| names.iter().any(|n| held.contains(n)))
}

#[derive(Clone, Debug)]
struct PlacementRank {
    is_hire: u8,
    not_rostered: u8,
    not_desk_resident: u8,
    not_short: u8,
    short_hours: f64,
    flex: usize,
    neg_rem: f64,
    not_wants_day: u8,
    not_fits: u8,
    not_home: u8,
    not_adjacent: u8,
    not_addr: u8,
    wage: f64,
    id_str: String,
}

impl PlacementRank {
    fn cmp_rank(&self, other: &Self) -> Ordering {
        self.is_hire
            .cmp(&other.is_hire)
            .then_with(|| self.not_rostered.cmp(&other.not_rostered))
            .then_with(|| self.not_desk_resident.cmp(&other.not_desk_resident))
            .then_with(|| self.not_short.cmp(&other.not_short))
            .then_with(|| cmp_f64(self.short_hours, other.short_hours))
            .then_with(|| self.flex.cmp(&other.flex))
            .then_with(|| cmp_f64(self.neg_rem, other.neg_rem))
            .then_with(|| self.not_wants_day.cmp(&other.not_wants_day))
            .then_with(|| self.not_fits.cmp(&other.not_fits))
            .then_with(|| self.not_home.cmp(&other.not_home))
            .then_with(|| self.not_adjacent.cmp(&other.not_adjacent))
            .then_with(|| self.not_addr.cmp(&other.not_addr))
            .then_with(|| cmp_f64(self.wage, other.wage))
            .then_with(|| self.id_str.cmp(&other.id_str))
    }
}

fn placement_rank(person: &Person, state: &WeekState, slot: &Slot, here: &HereCtx) -> PlacementRank {
    let floor = person.band.map(|b| b.0 as f64).unwrap_or(0.0);
    let wants_day = person.days.is_some_and(|d| !state.has_day(slot.wd) && state.day_count() < d);
    let prev_wd = (slot.wd + 6) % 7;
    let next_wd = (slot.wd + 1) % 7;
    let adjacent = state.stations.contains(&(slot.station.clone(), prev_wd))
        || state.stations.contains(&(slot.station.clone(), next_wd));
    let fits = if !person.desks.is_empty() && !here.groups.is_empty() {
        desk_fits(person, slot, here)
    } else {
        true
    };
    let short = state.hours < floor;
    let on_roster = here.rostered.contains(&person.id);
    let max_h = person.band.map(|b| b.1).unwrap_or(FULL_TIME.1) as f64;
    PlacementRank {
        is_hire: if person.hire { 1 } else { 0 },
        not_rostered: if on_roster { 0 } else { 1 },
        not_desk_resident: if !here.groups.is_empty()
            && person.addr.is_some()
            && !person.desks.is_empty()
            && fits
        {
            0
        } else {
            1
        },
        not_short: if on_roster {
            if short { 0 } else { 1 }
        } else {
            0
        },
        short_hours: if on_roster && short { state.hours } else { 0.0 },
        flex: if on_roster {
            0
        } else {
            here.flex.get(&person.id).copied().unwrap_or(0)
        },
        neg_rem: if on_roster {
            0.0
        } else {
            -(max_h - state.hours)
        },
        not_wants_day: if wants_day { 0 } else { 1 },
        not_fits: if fits { 0 } else { 1 },
        not_home: if person.home.contains(&slot.station) {
            0
        } else {
            1
        },
        not_adjacent: if adjacent { 0 } else { 1 },
        not_addr: if person.addr.is_some() { 0 } else { 1 },
        wage: person.wage,
        id_str: person.id.py_str(),
    }
}

fn cover_runs(need: &[[i64; 24]; 7], count: usize, open_hours: &[u32; 7]) -> BTreeMap<usize, [u32; 7]> {
    let mut out = BTreeMap::new();
    for index in 0..count {
        let mut wanted = [0u32; 7];
        for wd in 0..7 {
            let mask = open_hours[wd];
            for (hour, &n) in need[wd].iter().enumerate() {
                if (mask & (1u32 << hour)) != 0 && n > (index as i64) {
                    wanted[wd] |= 1u32 << hour;
                }
            }
        }
        out.insert(index, wanted);
    }
    out
}

fn bridge_troughs(
    wanted: &mut HashMap<Option<String>, BTreeMap<usize, [u32; 7]>>,
    wages: &HashMap<Option<String>, f64>,
    budget: f64,
    slots: &[Vec<[i64; 2]>],
) -> (f64, f64) {
    let order = in_order_opt_strings(wanted.keys());
    let mut gaps: Vec<(f64, usize, i64, usize, usize, i64)> = Vec::new();
    for (rank, skill) in order.iter().enumerate() {
        let wage = wages.get(skill).copied().unwrap_or(0.0);
        if let Some(by_idx) = wanted.get(skill) {
            for (&index, days) in by_idx {
                for wd in 0..7 {
                    let runs = runs_from_mask(days[wd]);
                    for pair in runs.windows(2) {
                        let start = pair[0].1;
                        let end = pair[1].0;
                        if !slots[wd].iter().any(|&[low, high]| low <= start && end <= high) {
                            continue;
                        }
                        gaps.push(((end - start) as f64 * wage, wd, start, rank, index, end));
                    }
                }
            }
        }
    }
    gaps.sort_by(|a, b| {
        cmp_f64(a.0, b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
            .then_with(|| a.4.cmp(&b.4))
            .then_with(|| a.5.cmp(&b.5))
    });
    let mut spent = 0.0;
    let mut cost = 0.0;
    for (price, wd, start, rank, index, end) in gaps {
        let hours = (end - start) as f64;
        if spent + hours > budget {
            continue;
        }
        if let Some(by_idx) = wanted.get_mut(&order[rank])
            && let Some(days) = by_idx.get_mut(&index)
        {
            days[wd] |= range_mask(start, end);
        }
        spent += hours;
        cost += price;
    }
    (spent, cost)
}

fn placeholder_id(skill: &Option<String>, n: usize) -> IdVal {
    let sk = skill.as_deref().unwrap_or("None");
    IdVal::Str(format!("{HIRE_ID}{sk}:{n}"))
}

fn placeholder(skill: Option<String>, n: usize) -> Person {
    let id = placeholder_id(&skill, n);
    let mut skills = HashSet::new();
    if let Some(ref sk) = skill
        && !sk.is_empty()
    {
        skills.insert(sk.clone());
    }
    Person {
        id,
        name: None,
        skills,
        skill,
        wage: 0.0,
        wage_basis: None,
        wage_unavailable: false,
        addr: None,
        demands: Vec::new(),
        band: Some(FULL_TIME),
        days: None,
        weekends_off: false,
        blackouts: Vec::new(),
        nocleaning: false,
        training: false,
        now: 0.0,
        now_json: ji(0),
        home: HashSet::new(),
        desks: Vec::new(),
        site: None,
        hire: true,
    }
}

fn hire_bound(lines: &[&Shift], people: &[&Person]) -> usize {
    let hours: i64 = lines.iter().map(|s| s.to - s.from).sum();
    let held: i64 = people
        .iter()
        .map(|p| p.band.map(|b| b.1).unwrap_or(FULL_TIME.1))
        .sum();
    let mut bound = ceil_div((hours - held).max(0), FULL_TIME.1);
    let helpers = people.len() as i64;
    for wd in 0..7 {
        let day: Vec<&Shift> = lines.iter().copied().filter(|s| s.wd == wd).collect();
        if day.is_empty() {
            continue;
        }
        let day_hours: i64 = day.iter().map(|s| s.to - s.from).sum();
        bound = bound.max(ceil_div(day_hours, SHIFT_CAP) - helpers);
        let mut running = [0i64; 24];
        for s in day {
            for hour in s.from.max(0)..s.to.min(24) {
                running[hour as usize] += 1;
            }
        }
        let peak = running.into_iter().max().unwrap_or(0);
        bound = bound.max(peak - helpers);
    }
    bound.max(0) as usize
}

fn fill_hole(
    row: &mut Shift,
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
) -> bool {
    let slot = row.as_slot();
    let Some(person) = best_for(&slot, pool, state, here, None) else {
        return false;
    };
    here.rostered.insert(person.id.clone());
    take_over(row, person, state);
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum HireOrder {
    Clock,
    LongestFirst,
    WeekendFirst,
}

type Packing = (HireOrder, bool);

const HIRE_PACKINGS: [Packing; 4] = [
    (HireOrder::Clock, false),
    (HireOrder::LongestFirst, false),
    (HireOrder::Clock, true),
    (HireOrder::LongestFirst, true),
];

const WEEKEND_FIRST: Packing = (HireOrder::WeekendFirst, false);

fn cmp_shift_order(a: &Shift, b: &Shift, order: HireOrder) -> Ordering {
    match order {
        HireOrder::Clock => a
            .wd
            .cmp(&b.wd)
            .then_with(|| a.from.cmp(&b.from))
            .then_with(|| a.to.cmp(&b.to))
            .then_with(|| a.station.py_str().cmp(&b.station.py_str())),
        HireOrder::LongestFirst => a
            .wd
            .cmp(&b.wd)
            .then_with(|| (-(a.to - a.from)).cmp(&(-(b.to - b.from))))
            .then_with(|| a.from.cmp(&b.from))
            .then_with(|| a.station.py_str().cmp(&b.station.py_str())),
        HireOrder::WeekendFirst => (!is_weekend(a.wd))
            .cmp(&(!is_weekend(b.wd)))
            .then_with(|| a.wd.cmp(&b.wd))
            .then_with(|| a.from.cmp(&b.from))
            .then_with(|| a.to.cmp(&b.to))
            .then_with(|| a.station.py_str().cmp(&b.station.py_str())),
    }
}

#[allow(clippy::too_many_arguments)]
fn deal_hires_indices(
    rows: &mut [Shift],
    indices: &[usize],
    hires: &[Person],
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
    order: HireOrder,
    balanced: bool,
    allowed: &mut HashMap<SlotShape, bool>,
    ordered: bool,
) {
    let mut by_skill: HashMap<Option<String>, Vec<usize>> = HashMap::new();
    for (hi, hire) in hires.iter().enumerate() {
        by_skill.entry(hire.skill.clone()).or_default().push(hi);
    }
    let ceiling = FULL_TIME.1 as f64;
    let mut shortest: HashMap<Option<String>, i64> = HashMap::new();
    for &idx in indices {
        let row = &rows[idx];
        if row.employee.is_none() {
            let e = shortest.entry(row.skill.clone()).or_insert(24);
            *e = (*e).min(row.to - row.from);
        }
    }
    let work_indices: Vec<usize> = if ordered {
        indices.to_vec()
    } else {
        let mut v = indices.to_vec();
        v.sort_by(|&a, &b| cmp_shift_order(&rows[a], &rows[b], order));
        v
    };
    for idx in work_indices {
        if rows[idx].employee.is_some() {
            continue;
        }
        let skill = rows[idx].skill.clone();
        let Some(mine) = by_skill.get_mut(&skill) else {
            continue;
        };
        if mine.is_empty() {
            continue;
        }
        let shape = rows[idx].shape();
        let slot = rows[idx].as_slot();
        let ok = *allowed
            .entry(shape)
            .or_insert_with(|| may_take(&hires[mine[0]], &slot));
        if !ok {
            continue;
        }
        let start = rows[idx].from;
        let end = rows[idx].to;
        let wd = rows[idx].wd;
        let hours = end - start;
        let span = range_mask(start, end);
        let picked: Option<usize> = if balanced {
            let mut best_hi: Option<usize> = None;
            let mut best_h = f64::INFINITY;
            for &hi in mine.iter() {
                let week = &state[&hires[hi].id];
                if week.hours + (hours as f64) <= ceiling
                    && (week.busy[wd].count_ones() as i64) + hours <= SHIFT_CAP
                    && (week.busy[wd] & span) == 0
                    && (best_hi.is_none() || cmp_f64(week.hours, best_h) == Ordering::Less)
                {
                    best_hi = Some(hi);
                    best_h = week.hours;
                }
            }
            best_hi
        } else {
            mine.iter()
                .copied()
                .find(|&hi| {
                    let week = &state[&hires[hi].id];
                    week.hours + (hours as f64) <= ceiling
                        && (week.busy[wd].count_ones() as i64) + hours <= SHIFT_CAP
                        && (week.busy[wd] & span) == 0
                })
        };
        let Some(hi) = picked else {
            continue;
        };
        let hire = &hires[hi];
        here.rostered.insert(hire.id.clone());
        take_over(&mut rows[idx], hire, state);
        let min_len = shortest.get(&skill).copied().unwrap_or(24) as f64;
        if state[&hire.id].hours + min_len > ceiling {
            mine.retain(|&x| x != hi);
        }
    }
}

fn may_split(rows: &[Shift], hires: &[Person], state: &HashMap<IdVal, WeekState>) -> bool {
    let mut room: HashMap<Option<String>, f64> = HashMap::new();
    for hire in hires {
        let r = (FULL_TIME.1 as f64 - state[&hire.id].hours).max(0.0);
        *room.entry(hire.skill.clone()).or_insert(0.0) += r;
    }
    let mut owed: HashMap<Option<String>, i64> = HashMap::new();
    for row in rows {
        if row.employee.is_none() {
            let r = room.get(&row.skill).copied().unwrap_or(0.0);
            if row.to - row.from < 2 * MIN_SPLIT || r == 0.0 {
                return false;
            }
            *owed.entry(row.skill.clone()).or_insert(0) += row.to - row.from;
        }
    }
    !owed.is_empty()
        && owed
            .iter()
            .all(|(skill, &hours)| (hours as f64) <= room.get(skill).copied().unwrap_or(0.0))
}

fn short_of_demands(person: &Person, entry: &WeekState, before: (f64, usize)) -> bool {
    let hours = entry.hours - before.0;
    if hours == 0.0 {
        return false;
    }
    if let Some((lo, _)) = person.band
        && hours < lo as f64
    {
        return true;
    }
    if let Some(d) = person.days {
        return (entry.day_count() as isize - before.1 as isize) != (d as isize);
    }
    false
}

fn cut_for_pool(
    row_idx: usize,
    rows: &mut Vec<Shift>,
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
    at_opt: Option<i64>,
    uids: &mut UidGen,
) -> Option<(IdVal, IdVal)> {
    let start = rows[row_idx].from;
    let end = rows[row_idx].to;
    let mut points: Vec<i64> = ((start + MIN_SPLIT)..=(end - MIN_SPLIT)).collect();
    points.sort_by_key(|&cut| ((2 * cut - start - end).abs(), cut));
    if let Some(a) = at_opt {
        if points.contains(&a) {
            points = vec![a];
        } else {
            points.clear();
        }
    }
    for cut in points {
        let mut head = rows[row_idx].as_slot();
        head.to = cut;
        let mut tail_slot = rows[row_idx].as_slot();
        tail_slot.from = cut;
        let head_pool: Vec<&Person> = pool
            .iter()
            .copied()
            .filter(|p| may_take(p, &head))
            .collect();
        let Some(first) = best_for(&head, &head_pool, state, here, None) else {
            continue;
        };
        let tail_pool: Vec<&Person> = pool
            .iter()
            .copied()
            .filter(|p| p.id != first.id && may_take(p, &tail_slot))
            .collect();
        let Some(second) = best_for(&tail_slot, &tail_pool, state, here, None) else {
            continue;
        };
        let mut tail = rows[row_idx].clone();
        tail.uid = uids.next();
        tail.from = cut;
        rows[row_idx].to = cut;
        here.rostered.insert(first.id.clone());
        take_over(&mut rows[row_idx], first, state);
        here.rostered.insert(second.id.clone());
        take_over(&mut tail, second, state);
        rows.push(tail);
        return Some((first.id.clone(), second.id.clone()));
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn cut_role(
    indices: &[usize],
    rows: &mut Vec<Shift>,
    pool: &[&Person],
    by_id: &HashMap<IdVal, &Person>,
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
    before: &HashMap<IdVal, (f64, usize)>,
    uids: &mut UidGen,
) {
    let snap_rows = rows.clone();
    let snap_state: HashMap<IdVal, WeekState> = pool
        .iter()
        .map(|p| (p.id.clone(), state[&p.id].clone()))
        .collect();
    let snap_rostered = here.rostered.clone();

    let restore = |rows: &mut Vec<Shift>,
                   state: &mut HashMap<IdVal, WeekState>,
                   here: &mut HereCtx| {
        *rows = snap_rows.clone();
        for (pid, entry) in &snap_state {
            state.insert(pid.clone(), entry.clone());
        }
        here.rostered = snap_rostered.clone();
    };

    let run = |at_opt: Option<i64>,
               rows: &mut Vec<Shift>,
               state: &mut HashMap<IdVal, WeekState>,
               here: &mut HereCtx,
               uids: &mut UidGen|
     -> Option<usize> {
        let mut failed: HashSet<SlotShape> = HashSet::new();
        let mut took: HashSet<IdVal> = HashSet::new();
        let mut covered = 0usize;
        for &index in indices {
            let shape = rows[index].shape();
            if failed.contains(&shape) {
                continue;
            }
            if let Some((a, b)) = cut_for_pool(index, rows, pool, state, here, at_opt, uids) {
                took.insert(a);
                took.insert(b);
                covered += 1;
            } else {
                failed.insert(shape);
            }
        }
        for pid in &took {
            let bef = before.get(pid).copied().unwrap_or((0.0, 0));
            if short_of_demands(by_id[pid], &state[pid], bef)
                && !short_of_demands(by_id[pid], &snap_state[pid], bef)
            {
                return None;
            }
        }
        Some(covered)
    };

    let mut best = (run(None, rows, state, here, uids), None);
    if best.0 != Some(indices.len()) {
        let sum_bounds: i64 = indices
            .iter()
            .map(|&i| snap_rows[i].from + snap_rows[i].to)
            .sum();
        let middle = (sum_bounds as f64) / (2.0 * (indices.len() as f64));
        let mut pts: BTreeSet<i64> = BTreeSet::new();
        for &i in indices {
            let line = &snap_rows[i];
            for at in (line.from + MIN_SPLIT)..=(line.to - MIN_SPLIT) {
                pts.insert(at);
            }
        }
        let mut points: Vec<i64> = pts.into_iter().collect();
        points.sort_by(|&a, &b| {
            cmp_f64((a as f64 - middle).abs(), (b as f64 - middle).abs()).then_with(|| a.cmp(&b))
        });
        points.truncate(8);
        for at in points {
            restore(rows, state, here);
            let covered = run(Some(at), rows, state, here, uids);
            if let Some(c) = covered
                && best.0.is_none_or(|b| c > b)
            {
                best = (Some(c), Some(at));
            }
        }
        restore(rows, state, here);
        if best.0.is_some_and(|c| c > 0) {
            run(best.1, rows, state, here, uids);
        }
    }
}

fn split_for(
    row: &Shift,
    mine: &[&Person],
    state: &HashMap<IdVal, WeekState>,
    start: i64,
    end: i64,
) -> Option<(usize, usize, i64, bool)> {
    for (fi, first) in mine.iter().enumerate() {
        let week = &state[&first.id];
        let most = (FULL_TIME.1 as f64 - week.hours)
            .min((SHIFT_CAP - week.busy[row.wd].count_ones() as i64) as f64)
            .min((end - start - MIN_SPLIT) as f64) as i64;
        for piece in (MIN_SPLIT..=most).rev() {
            for head_first in [true, false] {
                let at = if head_first {
                    start + piece
                } else {
                    end - piece
                };
                let mut mine_piece = row.as_slot();
                if head_first {
                    mine_piece.to = at;
                } else {
                    mine_piece.from = at;
                }
                if !has_room(first, week, &mine_piece) {
                    continue;
                }
                let mut other = row.as_slot();
                if head_first {
                    other.from = at;
                } else {
                    other.to = at;
                }
                if let Some((si, _)) = mine
                    .iter()
                    .enumerate()
                    .find(|&(si, h)| si != fi && has_room(h, &state[&h.id], &other))
                {
                    return Some((fi, si, at, head_first));
                }
            }
        }
    }
    None
}

fn split_open(
    rows: &mut Vec<Shift>,
    hires: &[Person],
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
    uids: &mut UidGen,
) {
    let mut open_indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.employee.is_none())
        .map(|(i, _)| i)
        .collect();
    open_indices.sort_by(|&a, &b| cmp_shift_order(&rows[a], &rows[b], HireOrder::Clock));
    for idx in open_indices {
        let mine: Vec<&Person> = hires
            .iter()
            .filter(|h| h.skill == rows[idx].skill)
            .collect();
        if mine.is_empty() || !may_take(mine[0], &rows[idx].as_slot()) {
            continue;
        }
        let start = rows[idx].from;
        let end = rows[idx].to;
        let Some((fi, si, at, head_first)) = split_for(&rows[idx], &mine, state, start, end) else {
            continue;
        };
        let first = mine[fi];
        let second = mine[si];
        let mut tail = rows[idx].clone();
        tail.uid = uids.next();
        tail.from = at;
        rows[idx].to = at;
        if head_first {
            take_over(&mut rows[idx], first, state);
            take_over(&mut tail, second, state);
        } else {
            take_over(&mut rows[idx], second, state);
            take_over(&mut tail, first, state);
        }
        rows.push(tail);
        here.rostered.insert(first.id.clone());
        here.rostered.insert(second.id.clone());
    }
}

fn open_crowded(residue: &[&Shift], limit: usize) -> bool {
    let lim = limit as i64;
    let mut at = [[0i64; 24]; 7];
    let mut day = [0i64; 7];
    for s in residue {
        day[s.wd] += s.to - s.from;
        for hour in s.from.max(0)..s.to.min(24) {
            at[s.wd][hour as usize] += 1;
        }
    }
    for wd in 0..7 {
        for &c in &at[wd] {
            if c > 0 && (c > lim || day[wd] > lim * SHIFT_CAP) {
                return true;
            }
        }
    }
    false
}

fn spread_open(
    mut residue: Vec<usize>,
    shifts: &mut [Shift],
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    before: &HashMap<IdVal, (f64, usize)>,
    limit: usize,
) {
    if residue.is_empty() {
        return;
    }
    let lim = limit as i64;
    let skill = shifts[residue[0]].skill.clone();
    let by_id: HashMap<IdVal, &Person> = pool.iter().map(|&p| (p.id.clone(), p)).collect();
    let mut stuck: HashSet<(usize, usize)> = HashSet::new();

    for _ in 0..(4 * shifts.len() + 1) {
        let mut at = [[0i64; 24]; 7];
        let mut day = [0i64; 7];
        for &idx in &residue {
            let s = &shifts[idx];
            day[s.wd] += s.to - s.from;
            for hour in s.from.max(0)..s.to.min(24) {
                at[s.wd][hour as usize] += 1;
            }
        }
        let mut crowded: Vec<(i64, usize, usize)> = Vec::new();
        for wd in 0..7 {
            for (hour, &c) in at[wd].iter().enumerate() {
                if c > 0 && (c > lim || day[wd] > lim * SHIFT_CAP) && !stuck.contains(&(wd, hour)) {
                    crowded.push((-c, wd, hour));
                }
            }
        }
        if crowded.is_empty() {
            break;
        }
        crowded.sort();
        let (_, wd, hour) = crowded[0];
        let h64 = hour as i64;

        let mut rows: Vec<usize> = residue
            .iter()
            .copied()
            .filter(|&i| shifts[i].wd == wd && shifts[i].from <= h64 && h64 < shifts[i].to)
            .collect();
        rows.sort_by(|&a, &b| {
            shifts[a]
                .from
                .cmp(&shifts[b].from)
                .then_with(|| shifts[a].to.cmp(&shifts[b].to))
                .then_with(|| shifts[a].station.py_str().cmp(&shifts[b].station.py_str()))
        });
        let mut free: Vec<IdVal> = by_id
            .keys()
            .filter(|pid| state[*pid].busy[wd] == 0)
            .cloned()
            .collect();
        free.sort_by_key(|a| a.py_str());

        let mut theirs: HashMap<IdVal, Vec<usize>> = HashMap::new();
        for (si, s) in shifts.iter().enumerate() {
            if s.skill == skill
                && s.wd != wd
                && let Some(ref emp) = s.employee
                && by_id.contains_key(emp)
            {
                theirs.entry(emp.clone()).or_default().push(si);
            }
        }
        for mine_list in theirs.values_mut() {
            mine_list.sort_by_key(|&si| (shifts[si].wd, shifts[si].from));
        }

        let mut found: Option<(usize, IdVal, usize)> = None;
        'outer: for &open_idx in &rows {
            let open_row = &shifts[open_idx];
            let open_slot = open_row.as_slot();
            for pid in &free {
                let person = by_id[pid];
                if !usable(person, skill.as_deref(), &open_row.kind) {
                    continue;
                }
                let Some(mine_list) = theirs.get(pid) else {
                    continue;
                };
                for &mine_idx in mine_list {
                    let mine = &shifts[mine_idx];
                    if (mine.from.max(0)..mine.to.min(24))
                        .any(|h| at[mine.wd][h as usize] + 1 > lim)
                    {
                        continue;
                    }
                    if day[mine.wd] + (mine.to - mine.from) > lim * SHIFT_CAP {
                        continue;
                    }
                    let bef = before[pid];
                    let here_h = state[pid].hours - bef.0;
                    let after = here_h - (mine.to - mine.from) as f64
                        + (open_row.to - open_row.from) as f64;
                    let floor = person.band.map(|b| b.0 as f64).unwrap_or(0.0);
                    if after < floor.min(here_h) {
                        continue;
                    }
                    let mut trial = state[pid].clone();
                    week_take(&mut trial, mine.wd, mine.from, mine.to, true);
                    if !can_work(person, &trial, &open_slot) {
                        continue;
                    }
                    let days_after = ((trial.days | (1u8 << wd)).count_ones() as isize)
                        - (bef.1 as isize);
                    if let Some(want_days) = person.days {
                        let cur_days = (state[pid].day_count() as isize) - (bef.1 as isize);
                        if days_after < (want_days as isize).min(cur_days) {
                            continue;
                        }
                    }
                    found = Some((open_idx, pid.clone(), mine_idx));
                    break 'outer;
                }
            }
        }

        let Some((open_idx, pid, mine_idx)) = found else {
            stuck.insert((wd, hour));
            continue;
        };
        let person = by_id[&pid];
        week_off(mine_idx, person, state, shifts);
        take_over(&mut shifts[open_idx], person, state);
        if let Some(pos) = residue.iter().position(|&x| x == open_idx) {
            residue.remove(pos);
        }
        residue.push(mine_idx);
    }
}

fn hire_band(hours: i64) -> &'static str {
    if hours >= FULL_TIME.0 {
        "full"
    } else if hours >= PART_TIME_FLOOR {
        "part"
    } else {
        "short"
    }
}

fn working_here<'a>(
    rows: &[Shift],
    pool: &[&'a Person],
    hires: &'a [Person],
    leave: &[&IdVal],
) -> Vec<&'a Person> {
    let working: HashSet<&IdVal> = rows
        .iter()
        .filter_map(|r| r.employee.as_ref())
        .collect();
    pool.iter()
        .copied()
        .chain(hires.iter())
        .filter(|p| working.contains(&p.id) && !leave.contains(&&p.id))
        .collect()
}

fn absorb_scraps(
    rows: &mut [Shift],
    hires: &[Person],
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
) {
    let mut ordered_hires: Vec<&Person> = hires.iter().collect();
    ordered_hires.sort_by(|a, b| {
        cmp_f64(state[&a.id].hours, state[&b.id].hours)
            .then_with(|| a.id.py_str().cmp(&b.id.py_str()))
    });
    for hire in ordered_hires {
        let mut mine: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.employee.as_ref() == Some(&hire.id))
            .map(|(i, _)| i)
            .collect();
        mine.sort_by(|&a, &b| cmp_shift_order(&rows[a], &rows[b], HireOrder::Clock));
        if mine.is_empty() || state[&hire.id].hours >= PART_TIME_FLOOR as f64 {
            continue;
        }
        let others = working_here(rows, pool, hires, &[&hire.id]);
        let saved: HashMap<IdVal, WeekState> = pool
            .iter()
            .copied()
            .chain(hires.iter())
            .map(|p| (p.id.clone(), state[&p.id].clone()))
            .collect();
        let rostered = here.rostered.clone();
        let mut moved = 0usize;
        for &idx in &mine {
            week_off(idx, hire, state, rows);
            let slot = rows[idx].as_slot();
            let able: Vec<&Person> = others
                .iter()
                .copied()
                .filter(|p| may_take(p, &slot))
                .collect();
            let Some(taker) = best_for(&slot, &able, state, here, None) else {
                break;
            };
            here.rostered.insert(taker.id.clone());
            take_over(&mut rows[idx], taker, state);
            moved += 1;
        }
        if moved < mine.len() {
            for &idx in &mine {
                rows[idx].employee = Some(hire.id.clone());
                rows[idx].name = None;
                rows[idx].from_bench = true;
            }
            for (pid, ws) in saved {
                state.insert(pid, ws);
            }
            here.rostered = rostered;
        }
    }
}

struct LiftSnapshot {
    rows: Vec<Shift>,
    state: HashMap<IdVal, WeekState>,
    rostered: HashSet<IdVal>,
}

fn take_lift_snapshot(
    rows: &[Shift],
    pool: &[&Person],
    hires: &[Person],
    state: &HashMap<IdVal, WeekState>,
    here: &HereCtx,
) -> LiftSnapshot {
    LiftSnapshot {
        rows: rows.to_vec(),
        state: pool
            .iter()
            .copied()
            .chain(hires.iter())
            .map(|p| (p.id.clone(), state[&p.id].clone()))
            .collect(),
        rostered: here.rostered.clone(),
    }
}

fn restore_lift_snapshot(
    snap: LiftSnapshot,
    rows: &mut Vec<Shift>,
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
) {
    *rows = snap.rows;
    for (pid, ws) in snap.state {
        state.insert(pid, ws);
    }
    here.rostered = snap.rostered;
}

#[allow(clippy::too_many_arguments)]
fn lift_short_hires(
    rows: &mut Vec<Shift>,
    hires: &[Person],
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
    before: &HashMap<IdVal, (f64, usize)>,
    entry: &HashMap<IdVal, f64>,
    uids: &mut UidGen,
) {
    let floor = FULL_TIME.0;
    let by_id: HashMap<IdVal, &Person> = pool.iter().map(|&p| (p.id.clone(), p)).collect();
    let givers_for = |hire: &Person| -> HashMap<IdVal, &Person> {
        pool.iter()
            .copied()
            .chain(hires.iter())
            .filter(|p| p.id != hire.id)
            .map(|p| (p.id.clone(), p))
            .collect()
    };

    let mut ordered_hires: Vec<&Person> = hires.iter().collect();
    ordered_hires.sort_by(|a, b| {
        cmp_f64(state[&a.id].hours, state[&b.id].hours)
            .then_with(|| a.id.py_str().cmp(&b.id.py_str()))
    });
    for &hire in &ordered_hires {
        let hours = state[&hire.id].hours;
        if !(hours > 0.0 && hours < floor as f64) {
            continue;
        }
        let saved = take_lift_snapshot(rows, pool, hires, state, here);
        let givers = givers_for(hire);
        if lift_hire(hire, rows, &givers, state, before, floor, true, uids) {
            continue;
        }
        restore_lift_snapshot(saved, rows, state, here);
        if stand_one_down(
            hire, rows, pool, hires, &by_id, state, here, before, floor, &givers, None, None, uids,
        ) {
            continue;
        }
        let saved = take_lift_snapshot(rows, pool, hires, state, here);
        if !lift_hire(hire, rows, &givers, state, before, floor, false, uids) {
            restore_lift_snapshot(saved, rows, state, here);
        }
    }

    let cut: HashSet<IdVal> = by_id
        .keys()
        .filter(|pid| state[*pid].hours < entry.get(*pid).copied().unwrap_or(0.0))
        .cloned()
        .collect();
    if !cut.is_empty() {
        let mut ordered2: Vec<&Person> = hires.iter().collect();
        ordered2.sort_by(|a, b| {
            cmp_f64(state[&a.id].hours, state[&b.id].hours)
                .then_with(|| a.id.py_str().cmp(&b.id.py_str()))
        });
        for hire in ordered2 {
            if state[&hire.id].hours >= floor as f64 {
                let givers = givers_for(hire);
                stand_one_down(
                    hire,
                    rows,
                    pool,
                    hires,
                    &by_id,
                    state,
                    here,
                    before,
                    floor,
                    &givers,
                    Some(floor),
                    Some(&cut),
                    uids,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stand_one_down(
    hire: &Person,
    rows: &mut Vec<Shift>,
    pool: &[&Person],
    hires: &[Person],
    by_id: &HashMap<IdVal, &Person>,
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
    before: &HashMap<IdVal, (f64, usize)>,
    floor: i64,
    givers: &HashMap<IdVal, &Person>,
    below: Option<i64>,
    among: Option<&HashSet<IdVal>>,
    uids: &mut UidGen,
) -> bool {
    let mut own: HashMap<IdVal, Vec<usize>> = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        if let Some(ref emp) = row.employee
            && by_id.contains_key(emp)
        {
            own.entry(emp.clone()).or_default().push(i);
        }
    }
    let mut spares: Vec<IdVal> = own
        .iter()
        .filter(|(pid, mine)| {
            let bef_h = before.get(*pid).map(|b| b.0).unwrap_or(0.0);
            let h_here = state[*pid].hours - bef_h;
            let row_sum: i64 = mine.iter().map(|&i| rows[i].to - rows[i].from).sum();
            mine.iter().any(|&i| rows[i].skill == hire.skill)
                && h_here == row_sum as f64
                && below.is_none_or(|b| h_here < b as f64)
                && among.is_none_or(|a| a.contains(*pid))
        })
        .map(|(pid, _)| pid.clone())
        .collect();
    spares.sort_by(|a, b| {
        (if by_id[a].addr.is_none() { 0u8 } else { 1u8 })
            .cmp(&(if by_id[b].addr.is_none() { 0u8 } else { 1u8 }))
            .then_with(|| cmp_f64(state[a].hours, state[b].hours))
            .then_with(|| a.py_str().cmp(&b.py_str()))
    });
    for pid in spares {
        let saved = take_lift_snapshot(rows, pool, hires, state, here);
        let person = by_id[&pid];
        let mut moved = true;
        let others = working_here(rows, pool, hires, &[&pid, &hire.id]);
        let mut mine = own[&pid].clone();
        mine.sort_by(|&a, &b| cmp_shift_order(&rows[a], &rows[b], HireOrder::Clock));
        for &idx in &mine {
            week_off(idx, person, state, rows);
            let slot = rows[idx].as_slot();
            let taker = if may_take(hire, &slot) && has_room(hire, &state[&hire.id], &slot) {
                Some(hire)
            } else {
                let able: Vec<&Person> = others
                    .iter()
                    .copied()
                    .filter(|p| may_take(p, &slot))
                    .collect();
                best_for(&slot, &able, state, here, None)
            };
            let Some(t) = taker else {
                moved = false;
                break;
            };
            take_over(&mut rows[idx], t, state);
        }
        if moved {
            let mut sub_givers = givers.clone();
            sub_givers.remove(&pid);
            if state[&hire.id].hours >= floor as f64
                || lift_hire(hire, rows, &sub_givers, state, before, floor, true, uids)
            {
                here.rostered.remove(&pid);
                return true;
            }
        }
        restore_lift_snapshot(saved, rows, state, here);
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn lift_hire(
    hire: &Person,
    rows: &mut Vec<Shift>,
    givers: &HashMap<IdVal, &Person>,
    state: &mut HashMap<IdVal, WeekState>,
    before: &HashMap<IdVal, (f64, usize)>,
    floor: i64,
    full: bool,
    uids: &mut UidGen,
) -> bool {
    while state[&hire.id].hours < floor as f64 {
        let need = floor as f64 - state[&hire.id].hours;
        let mut donor_set: HashSet<IdVal> = HashSet::new();
        for row in rows.iter() {
            if let Some(ref emp) = row.employee
                && givers.contains_key(emp)
                && row.skill == hire.skill
            {
                donor_set.insert(emp.clone());
            }
        }
        let mut donors: Vec<IdVal> = donor_set.into_iter().collect();
        donors.sort_by(|a, b| {
            cmp_f64(-state[a].hours, -state[b].hours).then_with(|| a.py_str().cmp(&b.py_str()))
        });
        let mut moved = false;
        for pid in donors {
            let giver = givers[&pid];
            let here_hours = state[&pid].hours - before.get(&pid).map(|b| b.0).unwrap_or(0.0);
            let mut keep = giver.band.map(|b| b.0).unwrap_or(0);
            if full {
                keep = keep.max(FULL_TIME.0);
            }
            let spare = here_hours - keep as f64;
            if spare < 1.0 {
                continue;
            }
            let mut lines: Vec<usize> = rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r.employee.as_ref() == Some(&pid) && r.skill == hire.skill)
                .map(|(i, _)| i)
                .collect();
            lines.sort_by(|&a, &b| cmp_shift_order(&rows[a], &rows[b], HireOrder::Clock));
            for idx in lines {
                let length = rows[idx].to - rows[idx].from;
                let whole_day =
                    state[&pid].busy[rows[idx].wd] == range_mask(rows[idx].from, rows[idx].to);
                let keeps_days = giver.days.is_none() || !whole_day;
                let slot = rows[idx].as_slot();
                if (length as f64) <= spare
                    && keeps_days
                    && may_take(hire, &slot)
                    && has_room(hire, &state[&hire.id], &slot)
                {
                    hand_over(idx, giver, hire, state, rows);
                    moved = true;
                    break;
                }
                let take = need
                    .max(MIN_SPLIT as f64)
                    .min(spare)
                    .min((length - MIN_SPLIT) as f64) as i64;
                if take < MIN_SPLIT {
                    continue;
                }
                let mut piece = rows[idx].as_slot();
                piece.from = rows[idx].to - take;
                if may_take(hire, &piece) && has_room(hire, &state[&hire.id], &piece) {
                    piece_over(idx, giver, hire, state, rows, take, uids);
                    moved = true;
                    break;
                }
            }
            if moved {
                break;
            }
        }
        if !moved {
            return false;
        }
    }
    true
}

fn week_take(week: &mut WeekState, wd: usize, start: i64, end: i64, drop_day: bool) {
    week.hours -= (end - start) as f64;
    week.busy[wd] &= !range_mask(start, end);
    if drop_day && week.busy[wd] == 0 {
        week.discard_day(wd);
    }
}

fn week_off(
    row_idx: usize,
    person: &Person,
    state: &mut HashMap<IdVal, WeekState>,
    rows: &mut [Shift],
) {
    let wd = rows[row_idx].wd;
    let from = rows[row_idx].from;
    let to = rows[row_idx].to;
    let station = rows[row_idx].station.clone();
    let mine = state.get_mut(&person.id).unwrap();
    week_take(mine, wd, from, to, true);
    let still_at_station = rows.iter().enumerate().any(|(i, other)| {
        i != row_idx
            && other.employee.as_ref() == Some(&person.id)
            && other.station == station
            && other.wd == wd
    });
    if !still_at_station {
        mine.stations.remove(&(station, wd));
    }
    rows[row_idx].employee = None;
    rows[row_idx].name = None;
    rows[row_idx].from_bench = false;
}

#[derive(Clone, Debug)]
struct HireWeek {
    hours: i64,
    padded: bool,
    slots: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum SettleMode {
    None,
    Swaps,
    Full,
}

#[derive(Clone, Debug)]
struct SwappedSnapshot {
    rows: Vec<Shift>,
    state: HashMap<IdVal, WeekState>,
    rostered: HashSet<IdVal>,
}

struct SwapCache {
    asked: HashMap<(IdVal, SlotShape), bool>,
    allowed: HashMap<(Vec<IdVal>, SlotShape), Vec<usize>>,
}

impl SwapCache {
    fn new() -> Self {
        Self {
            asked: HashMap::new(),
            allowed: HashMap::new(),
        }
    }
}

type CountKey = Vec<(Option<String>, usize)>;

type SkillSet = BTreeSet<Option<String>>;
type KnownKey = ((CountKey, Packing, bool, bool), SettleMode);
type SameDealKey = (CountKey, bool, bool, Vec<(usize, IdVal)>);
type SameDealVal = (SkillSet, bool, Option<SwappedSnapshot>);
type ShareKey = (Option<String>, usize, Packing, Option<CountKey>, bool);
type FoundMode = (Packing, bool, bool, SettleMode);

struct PlaceHiresCtx<'a> {
    pool: &'a [&'a Person],
    first: Vec<Shift>,
    saved: HashMap<IdVal, WeekState>,
    saved_rostered: HashSet<IdVal>,
    before: &'a HashMap<IdVal, (f64, usize)>,
    count: HashMap<Option<String>, usize>,
    spreads_done: HashMap<CountKey, (Vec<Shift>, HashMap<IdVal, WeekState>)>,
    hire_may: HashMap<SlotShape, bool>,
    known: HashMap<KnownKey, (SkillSet, bool)>,
    swapped: HashMap<(CountKey, Packing, bool, bool), SwappedSnapshot>,
    swap_may: SwapCache,
    dealt: HashMap<(CountKey, Packing, bool), Vec<(usize, IdVal)>>,
    same_deal: HashMap<SameDealKey, SameDealVal>,
    sorted_at: HashMap<(Option<CountKey>, bool, HireOrder), Vec<usize>>,
    shares: HashMap<ShareKey, Vec<(usize, IdVal)>>,
    moot: HashMap<CountKey, bool>,
}

impl<'a> PlaceHiresCtx<'a> {
    fn counted(&self) -> CountKey {
        let mut items: Vec<(Option<String>, usize)> = self
            .count
            .iter()
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        items.sort_by(|a, b| {
            a.0.as_deref()
                .unwrap_or("None")
                .cmp(b.0.as_deref().unwrap_or("None"))
        });
        items
    }

    fn same_packing(&self, packing: Packing) -> Packing {
        if packing.1 && self.count.values().all(|&n| n <= 1) {
            (packing.0, false)
        } else {
            packing
        }
    }

    fn spread_moot(&mut self) -> bool {
        let key = self.counted();
        if let Some(&v) = self.moot.get(&key) {
            return v;
        }
        let skills = in_order_opt_strings(self.count.keys());
        let any_crowded = skills.iter().any(|skill| {
            let residue: Vec<&Shift> = self
                .first
                .iter()
                .filter(|r| r.employee.is_none() && &r.skill == skill)
                .collect();
            open_crowded(&residue, self.count[skill])
        });
        let val = !any_crowded;
        self.moot.insert(key, val);
        val
    }

    fn distinct(&mut self, tries: &[(Packing, bool)]) -> Vec<(Packing, bool)> {
        let moot = self.spread_moot();
        let among: Vec<(Packing, bool)> = if moot {
            tries.iter().copied().filter(|&(_, sp)| !sp).collect()
        } else {
            tries.to_vec()
        };
        if self.count.values().any(|&v| v > 0) {
            return among;
        }
        let mut seen = HashSet::new();
        among
            .into_iter()
            .filter(|&(_, sp)| seen.insert(sp))
            .collect()
    }

    fn dealt_again(
        &self,
        packing: Packing,
        spread: bool,
    ) -> Option<(BTreeSet<Option<String>>, bool)> {
        let at = self.counted();
        let sp = self.same_packing(packing);
        let memo = self.dealt.get(&(at.clone(), sp, spread))?;
        let source = if !spread {
            &self.first
        } else {
            &self.spreads_done.get(&at)?.0
        };
        let open_rows: Vec<&Shift> = source.iter().filter(|r| r.employee.is_none()).collect();
        let mut worked: HashMap<IdVal, i64> = HashMap::new();
        let mut taken: HashSet<usize> = HashSet::new();
        for (index, hid) in memo {
            let r = open_rows[*index];
            *worked.entry(hid.clone()).or_insert(0) += r.to - r.from;
            taken.insert(*index);
        }
        let left_rows: Vec<&Shift> = open_rows
            .iter()
            .enumerate()
            .filter(|(i, _)| !taken.contains(i))
            .map(|(_, &r)| r)
            .collect();
        let left: BTreeSet<Option<String>> = left_rows.iter().map(|r| r.skill.clone()).collect();
        let mut room: HashMap<Option<String>, i64> = HashMap::new();
        for skill in in_order_opt_strings(self.count.keys()) {
            for n in 0..self.count[&skill] {
                let hid = placeholder_id(&skill, n);
                let w = worked.get(&hid).copied().unwrap_or(0);
                *room.entry(skill.clone()).or_insert(0) += (FULL_TIME.1 - w).max(0);
            }
        }
        let mut owed: HashMap<Option<String>, i64> = HashMap::new();
        let mut near = !left.is_empty();
        for row in &left_rows {
            let r = room.get(&row.skill).copied().unwrap_or(0);
            if row.to - row.from < 2 * MIN_SPLIT || r == 0 {
                near = false;
                break;
            }
            *owed.entry(row.skill.clone()).or_insert(0) += row.to - row.from;
        }
        near = near
            && !owed.is_empty()
            && owed
                .iter()
                .all(|(skill, &hours)| hours <= room.get(skill).copied().unwrap_or(0));
        Some((left, near))
    }

    fn may_split_cached(&self, packing: Packing, spread: bool, settle: SettleMode) -> bool {
        let key = ((self.counted(), packing, spread, false), settle);
        self.known.get(&key).is_some_and(|e| e.1)
    }

    #[allow(clippy::too_many_arguments)]
    fn deal(
        &mut self,
        rows: &mut [Shift],
        open_indices: &[usize],
        hires: &[Person],
        key: &CountKey,
        packing: Packing,
        spread: bool,
        state: &mut HashMap<IdVal, WeekState>,
        here: &mut HereCtx,
    ) {
        let sp = self.same_packing(packing);
        let by_id: HashMap<&IdVal, &Person> = hires.iter().map(|h| (&h.id, h)).collect();
        if let Some(memo) = self.dealt.get(&(key.clone(), sp, spread)) {
            for (pos, hid) in memo {
                here.rostered.insert(hid.clone());
                take_over(&mut rows[open_indices[*pos]], by_id[hid], state);
            }
            return;
        }
        let by = (if spread { Some(key.clone()) } else { None }, spread, sp.0);
        if !self.sorted_at.contains_key(&by) {
            let mut order_pos: Vec<usize> = (0..open_indices.len()).collect();
            order_pos.sort_by(|&a, &b| {
                cmp_shift_order(&rows[open_indices[a]], &rows[open_indices[b]], sp.0)
            });
            self.sorted_at.insert(by.clone(), order_pos);
        }
        let sorted_pos = self.sorted_at[&by].clone();
        let skills = in_order_opt_strings(self.count.keys());
        for skill in skills {
            let cnt = self.count[&skill];
            if cnt == 0 {
                continue;
            }
            let own = (sp.0, sp.1 && cnt > 1);
            let part_key = (
                skill.clone(),
                cnt,
                own,
                if spread { Some(key.clone()) } else { None },
                spread,
            );
            if let Some(part) = self.shares.get(&part_key) {
                for (pos, hid) in part {
                    here.rostered.insert(hid.clone());
                    take_over(&mut rows[open_indices[*pos]], by_id[hid], state);
                }
            } else {
                let mine_pos: Vec<usize> = sorted_pos
                    .iter()
                    .copied()
                    .filter(|&pos| rows[open_indices[pos]].skill == skill)
                    .collect();
                let mine_row_idx: Vec<usize> = mine_pos.iter().map(|&p| open_indices[p]).collect();
                let skill_hires: Vec<Person> = hires
                    .iter()
                    .filter(|h| h.skill == skill)
                    .cloned()
                    .collect();
                deal_hires_indices(
                    rows,
                    &mine_row_idx,
                    &skill_hires,
                    state,
                    here,
                    own.0,
                    own.1,
                    &mut self.hire_may,
                    true,
                );
                let saved_part: Vec<(usize, IdVal)> = mine_pos
                    .into_iter()
                    .filter_map(|pos| {
                        rows[open_indices[pos]]
                            .employee
                            .as_ref()
                            .map(|emp| (pos, emp.clone()))
                    })
                    .collect();
                self.shares.insert(part_key, saved_part);
            }
        }
        let memo: Vec<(usize, IdVal)> = open_indices
            .iter()
            .enumerate()
            .filter_map(|(pos, &ri)| rows[ri].employee.as_ref().map(|emp| (pos, emp.clone())))
            .collect();
        self.dealt.insert((key.clone(), sp, spread), memo);
    }

    #[allow(clippy::too_many_arguments)]
    fn attempt_now(
        &mut self,
        packing: Packing,
        spread: bool,
        split: bool,
        settle: SettleMode,
        how: Option<SettleMode>,
        state: &mut HashMap<IdVal, WeekState>,
        here: &mut HereCtx,
        uids: &mut UidGen,
    ) -> (Vec<Person>, Vec<Shift>, BTreeSet<Option<String>>) {
        let skills = in_order_opt_strings(self.count.keys());
        let mut hires: Vec<Person> = Vec::new();
        for skill in &skills {
            for n in 0..self.count[skill] {
                hires.push(placeholder(skill.clone(), n));
            }
        }
        let key = self.counted();
        if split
            && settle == SettleMode::Swaps
            && let Some(kept) = self.swapped.get(&(key.clone(), packing, spread, false))
        {
            let mut rows = kept.rows.clone();
            for (pid, entry) in &kept.state {
                state.insert(pid.clone(), entry.clone());
            }
            here.rostered = kept.rostered.clone();
            split_open(&mut rows, &hires, state, here, uids);
            let left = rows
                .iter()
                .filter(|r| r.employee.is_none())
                .map(|r| r.skill.clone())
                .collect();
            return (hires, rows, left);
        }
        for hire in &hires {
            state.insert(hire.id.clone(), WeekState::fresh());
        }
        here.rostered = self.saved_rostered.clone();
        if settle == SettleMode::None && (!spread || self.spreads_done.contains_key(&key)) {
            let source = if spread {
                &self.spreads_done[&key].0
            } else {
                &self.first
            };
            let mut open_rows: Vec<Shift> = source
                .iter()
                .filter(|r| r.employee.is_none())
                .cloned()
                .collect();
            let open_indices: Vec<usize> = (0..open_rows.len()).collect();
            self.deal(
                &mut open_rows,
                &open_indices,
                &hires,
                &key,
                packing,
                spread,
                state,
                here,
            );
            if split {
                split_open(&mut open_rows, &hires, state, here, uids);
            }
            let left = open_rows
                .iter()
                .filter(|r| r.employee.is_none())
                .map(|r| r.skill.clone())
                .collect();
            return (hires, open_rows, left);
        }
        for (pid, entry) in &self.saved {
            state.insert(pid.clone(), entry.clone());
        }
        let mut rows = self.first.clone();
        if spread {
            if let Some((spread_rows, spread_state)) = self.spreads_done.get(&key) {
                rows = spread_rows.clone();
                for (pid, entry) in spread_state {
                    state.insert(pid.clone(), entry.clone());
                }
            } else {
                for skill in &skills {
                    let residue: Vec<usize> = rows
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.employee.is_none() && &r.skill == skill)
                        .map(|(i, _)| i)
                        .collect();
                    spread_open(
                        residue,
                        &mut rows,
                        self.pool,
                        state,
                        self.before,
                        self.count[skill],
                    );
                }
                let snap_state: HashMap<IdVal, WeekState> = self
                    .saved
                    .keys()
                    .map(|pid| (pid.clone(), state[pid].clone()))
                    .collect();
                let same = rows.len() == self.first.len()
                    && rows
                        .iter()
                        .zip(self.first.iter())
                        .all(|(r, w)| r.employee == w.employee);
                self.spreads_done.insert(key.clone(), (rows.clone(), snap_state));
                if same {
                    self.moot.insert(key.clone(), true);
                }
            }
        }
        let open_indices: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.employee.is_none())
            .map(|(i, _)| i)
            .collect();
        self.deal(
            &mut rows,
            &open_indices,
            &hires,
            &key,
            packing,
            spread,
            state,
            here,
        );
        if settle == SettleMode::None {
            if split {
                split_open(&mut rows, &hires, state, here, uids);
            }
            let left = rows
                .iter()
                .filter(|r| r.employee.is_none())
                .map(|r| r.skill.clone())
                .collect();
            return (hires, rows, left);
        }
        let everyone: Vec<&Person> = self.pool.iter().copied().chain(hires.iter()).collect();
        if settle == SettleMode::Swaps {
            if rows.iter().any(|r| r.employee.is_none()) {
                let count_ref = &self.count;
                let final_fn = |row: &Shift| {
                    row.to - row.from < 2 * MIN_SPLIT
                        || count_ref.get(&row.skill).copied().unwrap_or(0) == 0
                };
                fill_by_exchange(
                    &mut rows,
                    &everyone,
                    state,
                    &here.rostered,
                    Some(&final_fn),
                    Some(&mut self.swap_may),
                );
            }
            if split && rows.iter().any(|r| r.employee.is_none()) {
                split_open(&mut rows, &hires, state, here, uids);
            }
            let left = rows
                .iter()
                .filter(|r| r.employee.is_none())
                .map(|r| r.skill.clone())
                .collect();
            return (hires, rows, left);
        }
        if split && how == Some(SettleMode::None) && rows.iter().any(|r| r.employee.is_none()) {
            split_open(&mut rows, &hires, state, here, uids);
        }
        let mut before_all = self.before.clone();
        let mut only_ids = HashSet::new();
        for hire in &hires {
            before_all.insert(hire.id.clone(), (0.0, 0));
            only_ids.insert(hire.id.clone());
        }
        repair_week(
            &mut rows,
            &everyone,
            state,
            &here.rostered,
            &before_all,
            Some(&only_ids),
            uids,
        );
        if split && rows.iter().any(|r| r.employee.is_none()) {
            split_open(&mut rows, &hires, state, here, uids);
        }
        let left = rows
            .iter()
            .filter(|r| r.employee.is_none())
            .map(|r| r.skill.clone())
            .collect();
        (hires, rows, left)
    }

    #[allow(clippy::too_many_arguments)]
    fn attempt(
        &mut self,
        packing: Packing,
        spread: bool,
        split: bool,
        settle: SettleMode,
        how: Option<SettleMode>,
        state: &mut HashMap<IdVal, WeekState>,
        here: &mut HereCtx,
        uids: &mut UidGen,
    ) -> (Vec<Person>, Option<Vec<Shift>>, BTreeSet<Option<String>>) {
        if settle != SettleMode::Full {
            let key = (self.counted(), packing, spread, split);
            if let Some(cached) = self.known.get(&(key.clone(), settle)) {
                return (Vec::new(), None, cached.0.clone());
            }
            if settle == SettleMode::Swaps
                && let Some(cached) = self.known.get(&(key.clone(), SettleMode::None))
                && cached.0.is_empty()
            {
                return (Vec::new(), None, BTreeSet::new());
            }
            if settle == SettleMode::None
                && !split
                && let Some(read) = self.dealt_again(packing, spread)
            {
                let left = read.0.clone();
                self.known.insert((key, settle), read);
                return (Vec::new(), None, left);
            }
            let sig = if settle == SettleMode::Swaps {
                let sp = self.same_packing(packing);
                self.dealt
                    .get(&(key.0.clone(), sp, spread))
                    .map(|memo| (key.0.clone(), spread, split, memo.clone()))
            } else {
                None
            };
            if let Some(ref s) = sig
                && let Some((left, near, kept)) = self.same_deal.get(s)
            {
                self.known.insert((key.clone(), settle), (left.clone(), *near));
                if let Some(k) = kept {
                    self.swapped.insert(key, k.clone());
                }
                return (Vec::new(), None, left.clone());
            }
            let (hires, rows, left) =
                self.attempt_now(packing, spread, split, settle, None, state, here, uids);
            let near = !left.is_empty() && may_split(&rows, &hires, state);
            self.known.insert((key.clone(), settle), (left.clone(), near));
            if near && settle == SettleMode::Swaps && !split {
                let mut snap_state: HashMap<IdVal, WeekState> = self
                    .saved
                    .keys()
                    .map(|pid| (pid.clone(), state[pid].clone()))
                    .collect();
                for hire in &hires {
                    snap_state.insert(hire.id.clone(), state[&hire.id].clone());
                }
                self.swapped.insert(
                    key.clone(),
                    SwappedSnapshot {
                        rows: rows.clone(),
                        state: snap_state,
                        rostered: here.rostered.clone(),
                    },
                );
            }
            if let Some(s) = sig {
                let kept = self.swapped.get(&key).cloned();
                self.same_deal.insert(s, (left.clone(), near, kept));
            }
            return (hires, Some(rows), left);
        }
        let (hires, rows, left) =
            self.attempt_now(packing, spread, split, settle, how, state, here, uids);
        (hires, Some(rows), left)
    }

    fn run_all(
        &mut self,
        modes: &[(bool, SettleMode)],
        tries: &[(Packing, bool)],
        state: &mut HashMap<IdVal, WeekState>,
        here: &mut HereCtx,
        uids: &mut UidGen,
    ) -> (SkillSet, Option<FoundMode>) {
        let mut covered: BTreeSet<Option<String>> = BTreeSet::new();
        for &(split, settle) in modes {
            let among = self.distinct(tries);
            for (packing, spread) in among {
                if split && !self.may_split_cached(packing, spread, settle) {
                    continue;
                }
                let (hires, _, left) =
                    self.attempt(packing, spread, split, settle, None, state, here, uids);
                for hire in &hires {
                    state.remove(&hire.id);
                }
                for sk in self.count.keys() {
                    if !left.contains(sk) {
                        covered.insert(sk.clone());
                    }
                }
                if left.is_empty() {
                    return (covered, Some((packing, spread, split, settle)));
                }
            }
        }
        (covered, None)
    }

    fn keep(
        &mut self,
        found: (Packing, bool, bool, SettleMode),
        state: &mut HashMap<IdVal, WeekState>,
        here: &mut HereCtx,
        uids: &mut UidGen,
    ) -> (Vec<Person>, Vec<Shift>, BTreeSet<Option<String>>) {
        let (packing, spread, split, how) = found;
        let (hires, rows_opt, left) = self.attempt(
            packing,
            spread,
            split,
            SettleMode::Full,
            Some(how),
            state,
            here,
            uids,
        );
        let rows = rows_opt.unwrap();
        if left.is_empty() {
            return (hires, rows, left);
        }
        let mut first_weeks: HashMap<IdVal, WeekState> = self
            .saved
            .keys()
            .map(|pid| (pid.clone(), state[pid].clone()))
            .collect();
        for hire in &hires {
            first_weeks.insert(hire.id.clone(), state[&hire.id].clone());
        }
        let first_rostered = here.rostered.clone();
        let others: Vec<SettleMode> = if split {
            vec![if how == SettleMode::None {
                SettleMode::Swaps
            } else {
                SettleMode::None
            }]
        } else {
            vec![SettleMode::None, SettleMode::Swaps]
        };
        for other in others {
            let (ag_hires, ag_rows, ag_left) = self.attempt(
                packing,
                spread,
                true,
                SettleMode::Full,
                Some(other),
                state,
                here,
                uids,
            );
            if ag_left.is_empty() {
                return (ag_hires, ag_rows.unwrap(), ag_left);
            }
        }
        for (pid, ws) in first_weeks {
            state.insert(pid, ws);
        }
        here.rostered = first_rostered;
        (hires, rows, left)
    }
}

fn place_hires(
    shifts: Vec<Shift>,
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
    before: &HashMap<IdVal, (f64, usize)>,
    uids: &mut UidGen,
) -> (Vec<Shift>, HashMap<Option<String>, Vec<HireWeek>>) {
    let entry: HashMap<IdVal, f64> = pool
        .iter()
        .map(|p| (p.id.clone(), state[&p.id].hours))
        .collect();
    let mut holes: HashMap<Option<String>, Vec<usize>> = HashMap::new();
    for (i, row) in shifts.iter().enumerate() {
        if row.employee.is_none() {
            holes.entry(row.skill.clone()).or_default().push(i);
        }
    }
    let limit: HashMap<Option<String>, usize> = holes
        .iter()
        .map(|(sk, rows)| (sk.clone(), rows.len()))
        .collect();
    let mut count: HashMap<Option<String>, usize> = HashMap::new();
    for (skill, rows_idx) in &holes {
        let skill_lines: Vec<&Shift> = shifts.iter().filter(|r| &r.skill == skill).collect();
        let first_kind = shifts[rows_idx[0]].kind.as_str();
        let usable_people: Vec<&Person> = pool
            .iter()
            .copied()
            .filter(|p| usable(p, skill.as_deref(), first_kind))
            .collect();
        let bound = hire_bound(&skill_lines, &usable_people);
        count.insert(skill.clone(), bound.min(limit[skill]));
    }

    let mut first = shifts.clone();
    let mut allowed: HashMap<SlotShape, Vec<&Person>> = HashMap::new();
    let mut open_indices: Vec<usize> = first
        .iter()
        .enumerate()
        .filter(|(_, r)| r.employee.is_none())
        .map(|(i, _)| i)
        .collect();
    for &i in &open_indices {
        let shape = first[i].shape();
        let slot = first[i].as_slot();
        allowed.entry(shape).or_insert_with(|| {
            pool.iter()
                .copied()
                .filter(|p| may_take(p, &slot))
                .collect()
        });
    }
    open_indices.sort_by(|&a, &b| cmp_shift_order(&first[a], &first[b], HireOrder::Clock));
    for i in open_indices {
        let shape = first[i].shape();
        fill_hole(&mut first[i], &allowed[&shape], state, here);
    }
    let by_id: HashMap<IdVal, &Person> = pool.iter().map(|&p| (p.id.clone(), p)).collect();
    let mut cut_rows: HashMap<Option<String>, Vec<usize>> = HashMap::new();
    for (index, row) in first.iter().enumerate() {
        if row.employee.is_none()
            && allowed.get(&row.shape()).is_none_or(|v| v.is_empty())
        {
            cut_rows.entry(row.skill.clone()).or_default().push(index);
        }
    }
    for skill in in_order_opt_strings(cut_rows.keys()) {
        let mut idxs = cut_rows[&skill].clone();
        idxs.sort_by(|&a, &b| cmp_shift_order(&first[a], &first[b], HireOrder::Clock));
        cut_role(&idxs, &mut first, pool, &by_id, state, here, before, uids);
    }
    let saved: HashMap<IdVal, WeekState> = pool
        .iter()
        .map(|p| (p.id.clone(), state[&p.id].clone()))
        .collect();
    let saved_rostered = here.rostered.clone();

    let can_spread = holes.values().any(|rows_idx| {
        let r0 = &shifts[rows_idx[0]];
        pool.iter()
            .any(|p| usable(p, r0.skill.as_deref(), &r0.kind))
    });
    let spreads: Vec<bool> = if can_spread {
        vec![false, true]
    } else {
        vec![false]
    };
    let mut tries: Vec<(Packing, bool)> = Vec::new();
    for &spread in &spreads {
        tries.push((WEEKEND_FIRST, spread));
        for &p in &HIRE_PACKINGS {
            tries.push((p, spread));
        }
    }

    let start = count.clone();
    for (skill, rows_idx) in &holes {
        let total_h: i64 = rows_idx
            .iter()
            .map(|&i| shifts[i].to - shifts[i].from)
            .sum();
        let guess = ceil_div(total_h, FULL_TIME.1) as usize;
        let cur = count[skill];
        count.insert(skill.clone(), limit[skill].min(cur.max(guess)));
    }
    let mut failed: HashMap<Option<String>, isize> = count
        .iter()
        .map(|(sk, &c)| (sk.clone(), c as isize - 1))
        .collect();
    let mut enough: HashMap<Option<String>, Option<usize>> = count
        .keys()
        .map(|sk| (sk.clone(), None))
        .collect();
    let mut step: HashMap<Option<String>, usize> =
        count.keys().map(|sk| (sk.clone(), 1usize)).collect();

    let mut ctx = PlaceHiresCtx {
        pool,
        first,
        saved,
        saved_rostered,
        before,
        count,
        spreads_done: HashMap::new(),
        hire_may: HashMap::new(),
        known: HashMap::new(),
        swapped: HashMap::new(),
        swap_may: SwapCache::new(),
        dealt: HashMap::new(),
        same_deal: HashMap::new(),
        sorted_at: HashMap::new(),
        shares: HashMap::new(),
        moot: HashMap::new(),
    };

    let screen_modes = [(false, SettleMode::None), (true, SettleMode::None)];
    let settle_modes = [
        (false, SettleMode::None),
        (false, SettleMode::Swaps),
        (true, SettleMode::None),
        (true, SettleMode::Swaps),
    ];

    loop {
        let skills_all: Vec<Option<String>> = ctx.count.keys().cloned().collect();
        let todo: Vec<Option<String>> = skills_all
            .iter()
            .filter(|sk| match enough[*sk] {
                None => true,
                Some(en) => (en as isize) - failed[*sk] > 1,
            })
            .cloned()
            .collect();
        if todo.is_empty() {
            break;
        }
        let todo_set: HashSet<Option<String>> = todo.iter().cloned().collect();
        for sk in &skills_all {
            if !todo_set.contains(sk) {
                ctx.count.insert(sk.clone(), enough[sk].unwrap());
            } else if let Some(en) = enough[sk] {
                let mid = (failed[sk] + en as isize).div_euclid(2) as usize;
                ctx.count.insert(sk.clone(), mid);
            } else {
                let next_c = (failed[sk] + step[sk] as isize).min(limit[sk] as isize) as usize;
                ctx.count.insert(sk.clone(), next_c);
            }
        }
        let (covered, _) = ctx.run_all(&screen_modes, &tries, state, here, uids);
        for sk in &todo {
            let c = ctx.count[sk];
            if covered.contains(sk) || c >= limit[sk] {
                enough.insert(sk.clone(), Some(c));
            } else {
                failed.insert(sk.clone(), c as isize);
                let st = step[sk];
                step.insert(sk.clone(), if st > 0 { st * 2 } else { 1 });
            }
        }
    }
    for (sk, en) in enough {
        ctx.count.insert(sk, en.unwrap());
    }

    let mut found: Option<(Packing, bool, bool, SettleMode)> = None;
    for skill in in_order_opt_strings(ctx.count.keys()) {
        while ctx.count[&skill] > start[&skill] {
            *ctx.count.get_mut(&skill).unwrap() -= 1;
            let (_, below) = ctx.run_all(&settle_modes, &tries, state, here, uids);
            if below.is_none() {
                *ctx.count.get_mut(&skill).unwrap() += 1;
                break;
            }
            found = below;
        }
    }

    let (hires, mut rows) = loop {
        if found.is_none() {
            let (_, f) = ctx.run_all(&settle_modes, &tries, state, here, uids);
            found = f;
        }
        if let Some(f) = found {
            let (hires, rows, left) = ctx.keep(f, state, here, uids);
            let grow: Vec<Option<String>> = in_order_opt_strings(left.iter())
                .into_iter()
                .filter(|sk| ctx.count[sk] < limit[sk])
                .collect();
            if left.is_empty() || grow.is_empty() {
                break (hires, rows);
            }
            for hire in &hires {
                state.remove(&hire.id);
            }
            for sk in grow {
                *ctx.count.get_mut(&sk).unwrap() += 1;
            }
            found = None;
            continue;
        }
        let (hires, rows_opt, left) = ctx.attempt(
            HIRE_PACKINGS[0],
            false,
            false,
            SettleMode::Full,
            None,
            state,
            here,
            uids,
        );
        let rows = rows_opt.unwrap();
        let grow: Vec<Option<String>> = in_order_opt_strings(left.iter())
            .into_iter()
            .filter(|sk| ctx.count[sk] < limit[sk])
            .collect();
        if left.is_empty() || grow.is_empty() {
            break (hires, rows);
        }
        for hire in &hires {
            state.remove(&hire.id);
        }
        for sk in grow {
            *ctx.count.get_mut(&sk).unwrap() += 1;
        }
    };

    absorb_scraps(&mut rows, &hires, pool, state, here);
    lift_short_hires(&mut rows, &hires, pool, state, here, before, &entry, uids);

    let hire_ids: HashSet<IdVal> = hires.iter().map(|h| h.id.clone()).collect();
    let mut theirs: HashMap<IdVal, Vec<usize>> = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        if let Some(ref emp) = row.employee
            && hire_ids.contains(emp)
        {
            theirs.entry(emp.clone()).or_default().push(i);
        }
    }
    let mut weeks: HashMap<Option<String>, Vec<HireWeek>> = HashMap::new();
    for hire in &hires {
        if let Some(mine) = theirs.get(&hire.id) {
            let hours: i64 = mine.iter().map(|&i| rows[i].to - rows[i].from).sum();
            let slots: Vec<u64> = mine.iter().map(|&i| rows[i].uid).collect();
            weeks.entry(hire.skill.clone()).or_default().push(HireWeek {
                hours,
                padded: false,
                slots,
            });
        }
        state.remove(&hire.id);
        here.rostered.remove(&hire.id);
    }
    for row in &mut rows {
        if let Some(ref emp) = row.employee
            && hire_ids.contains(emp)
        {
            row.employee = None;
            row.name = None;
            row.from_bench = false;
        }
    }
    (rows, weeks)
}

#[derive(Clone, Debug)]
struct NowWeek {
    hours: i64,
    days: u8,
    rows: Vec<CurrentShift>,
}

fn weeks_now(current: &[CurrentShift], pool: &[&Person]) -> HashMap<IdVal, NowWeek> {
    let own: HashSet<&IdVal> = pool
        .iter()
        .filter(|p| p.addr.is_some())
        .map(|p| &p.id)
        .collect();
    let mut out: HashMap<IdVal, NowWeek> = HashMap::new();
    for row in current {
        let Some(ref pid) = row.employee else {
            continue;
        };
        if !own.contains(pid) || row.to <= row.from {
            continue;
        }
        let mine = out.entry(pid.clone()).or_insert_with(|| NowWeek {
            hours: 0,
            days: 0,
            rows: Vec::new(),
        });
        mine.hours += row.to - row.from;
        mine.days |= 1u8 << row.wd;
        mine.rows.push(row.clone());
    }
    out
}

fn worse_off(person: &Person, entry: &WeekState, before: (f64, usize), now: &NowWeek) -> bool {
    let hours = entry.hours - before.0;
    if hours == 0.0 {
        return false;
    }
    let days = (entry.day_count() as isize) - (before.1 as isize);
    if let Some((lo, _)) = person.band
        && hours < lo as f64
        && hours < now.hours as f64
    {
        return true;
    }
    if let Some(want) = person.days {
        let w = want as isize;
        let now_days = now.days.count_ones() as isize;
        return (days - w).abs() > (now_days - w).abs();
    }
    false
}

fn pin_weeks(
    ids: &[IdVal],
    now: &HashMap<IdVal, NowWeek>,
    stations: &HashMap<IdVal, (Option<String>, String)>,
    open_hours: &[u32; 7],
    by_id: &HashMap<IdVal, &Person>,
    base: Option<&HashMap<IdVal, WeekState>>,
    uids: &mut UidGen,
) -> Vec<Shift> {
    let mut taken: HashMap<(IdVal, usize), u32> = HashMap::new();
    let mut out = Vec::new();
    let mut sorted_ids = ids.to_vec();
    sorted_ids.sort_by_key(|a| a.py_str());
    for pid in sorted_ids {
        let person = by_id[&pid];
        let mut week = base
            .and_then(|b| b.get(&pid))
            .cloned()
            .unwrap_or_else(WeekState::fresh);
        let mut rows = now[&pid].rows.clone();
        rows.sort_by(|a, b| {
            a.wd.cmp(&b.wd)
                .then_with(|| a.from.cmp(&b.from))
                .then_with(|| a.to.cmp(&b.to))
                .then_with(|| a.station.py_str().cmp(&b.station.py_str()))
        });
        for row in rows {
            let Some((skill, kind)) = stations.get(&row.station) else {
                continue;
            };
            let wd = row.wd;
            let row_mask = range_mask(row.from, row.to);
            let used = taken.get(&(row.station.clone(), wd)).copied().unwrap_or(0);
            let free_mask = row_mask & open_hours[wd] & !used;
            for (start, end) in runs_from_mask(free_mask) {
                for (low, high) in cut_run(start, end) {
                    let piece = Slot {
                        wd,
                        station: row.station.clone(),
                        skill: skill.clone(),
                        from: low,
                        to: high,
                        kind: kind.clone(),
                    };
                    if !can_work(person, &week, &piece) {
                        continue;
                    }
                    week.hours += (high - low) as f64;
                    week.busy[wd] |= range_mask(low, high);
                    week.add_day(wd);
                    *taken.entry((row.station.clone(), wd)).or_insert(0) |= range_mask(low, high);
                    out.push(Shift {
                        uid: uids.next(),
                        wd,
                        station: row.station.clone(),
                        skill: skill.clone(),
                        from: low,
                        to: high,
                        employee: Some(pid.clone()),
                        name: person.name.clone(),
                        hours: high - low,
                        kind: kind.clone(),
                        from_bench: false,
                    });
                }
            }
        }
    }
    out
}

fn without_pins(slots: &[Slot], pins: &[Shift]) -> Vec<Slot> {
    let mut held: HashMap<(IdVal, usize), u32> = HashMap::new();
    for row in pins {
        *held.entry((row.station.clone(), row.wd)).or_insert(0) |= range_mask(row.from, row.to);
    }
    let mut out = Vec::new();
    for slot in slots {
        let slot_mask = range_mask(slot.from, slot.to);
        let h_mask = held
            .get(&(slot.station.clone(), slot.wd))
            .copied()
            .unwrap_or(0);
        if h_mask == 0 || (h_mask & slot_mask) == 0 {
            out.push(slot.clone());
            continue;
        }
        let rem = slot_mask & !h_mask;
        for (start, end) in runs_from_mask(rem) {
            for (low, high) in cut_run(start, end) {
                let mut piece = slot.clone();
                piece.from = low;
                piece.to = high;
                out.push(piece);
            }
        }
    }
    out
}

type RoleKeyTag = (String, Option<String>);

fn waiting_drops(
    shifts: &[Shift],
    standing: &[CurrentShift],
    role_keys: &HashMap<IdVal, RoleKeyTag>,
) -> (Vec<CurrentShift>, i64) {
    if !shifts.iter().any(|s| s.employee.is_none() || s.from_bench) {
        return (Vec::new(), 0);
    }
    let mut planned: HashMap<(Option<RoleKeyTag>, usize, i64), i64> = HashMap::new();
    let mut here: HashMap<(Option<RoleKeyTag>, usize, i64), i64> = HashMap::new();
    let mut now: HashMap<(Option<RoleKeyTag>, usize, i64), i64> = HashMap::new();
    for s in shifts {
        let role = role_keys.get(&s.station).cloned();
        for hour in s.from..s.to {
            let key = (role.clone(), s.wd, hour);
            *planned.entry(key.clone()).or_insert(0) += 1;
            if s.employee.is_some() && !s.from_bench {
                *here.entry(key).or_insert(0) += 1;
            }
        }
    }
    for row in standing {
        let role = role_keys.get(&row.station).cloned();
        for hour in row.from..row.to {
            *now.entry((role.clone(), row.wd, hour)).or_insert(0) += 1;
        }
    }
    let mut short: HashMap<(Option<RoleKeyTag>, usize, i64), i64> = HashMap::new();
    let mut missing = 0i64;
    for (key, count) in now {
        let p = planned.get(&key).copied().unwrap_or(0);
        let h = here.get(&key).copied().unwrap_or(0);
        let cap = count.min(p);
        if h < cap {
            short.insert(key, cap - h);
            missing += cap - h;
        }
    }
    let dropped: Vec<CurrentShift> = standing
        .iter()
        .filter(|row| {
            let role = role_keys.get(&row.station).cloned();
            (row.from..row.to).any(|hour| short.contains_key(&(role.clone(), row.wd, hour)))
        })
        .cloned()
        .collect();
    (dropped, missing)
}

#[allow(clippy::too_many_arguments)]
fn hold_rows(
    rows: &[CurrentShift],
    slots: &[Slot],
    role_keys: &HashMap<IdVal, RoleKeyTag>,
    by_id: &HashMap<IdVal, &Person>,
    base: Option<&HashMap<IdVal, WeekState>>,
    taken: &[Shift],
    uids: &mut UidGen,
) -> Vec<Shift> {
    let mut wanted: HashMap<(IdVal, usize), u32> = HashMap::new();
    let mut shape: HashMap<IdVal, (Option<String>, String)> = HashMap::new();
    let mut shape_order: Vec<IdVal> = Vec::new();
    for slot in slots {
        *wanted.entry((slot.station.clone(), slot.wd)).or_insert(0) |=
            range_mask(slot.from, slot.to);
        if !shape.contains_key(&slot.station) {
            shape_order.push(slot.station.clone());
        }
        shape.insert(slot.station.clone(), (slot.skill.clone(), slot.kind.clone()));
    }
    for row in taken {
        if let Some(m) = wanted.get_mut(&(row.station.clone(), row.wd)) {
            *m &= !range_mask(row.from, row.to);
        }
    }
    let mut by_role: HashMap<Option<RoleKeyTag>, Vec<IdVal>> = HashMap::new();
    for station in shape_order {
        by_role
            .entry(role_keys.get(&station).cloned())
            .or_default()
            .push(station);
    }
    let mut weeks: HashMap<IdVal, WeekState> = HashMap::new();
    let mut out: Vec<Shift> = Vec::new();

    #[allow(clippy::too_many_arguments)]
    fn hold_place(
        person: &Person,
        station: &IdVal,
        wd: usize,
        hours_mask: u32,
        shape: &HashMap<IdVal, (Option<String>, String)>,
        base: Option<&HashMap<IdVal, WeekState>>,
        weeks: &mut HashMap<IdVal, WeekState>,
        wanted: &mut HashMap<(IdVal, usize), u32>,
        out: &mut Vec<Shift>,
        uids: &mut UidGen,
    ) -> u32 {
        let week = weeks.entry(person.id.clone()).or_insert_with(|| {
            base.and_then(|b| b.get(&person.id))
                .cloned()
                .unwrap_or_else(WeekState::fresh)
        });
        let mut left = hours_mask;
        for (start, end) in runs_from_mask(hours_mask) {
            for (low, high) in cut_run(start, end) {
                let (skill, kind) = &shape[station];
                let piece = Slot {
                    wd,
                    station: station.clone(),
                    skill: skill.clone(),
                    from: low,
                    to: high,
                    kind: kind.clone(),
                };
                if !can_work(person, week, &piece) {
                    continue;
                }
                let m = range_mask(low, high);
                week.hours += (high - low) as f64;
                week.busy[wd] |= m;
                week.add_day(wd);
                if let Some(wm) = wanted.get_mut(&(station.clone(), wd)) {
                    *wm &= !m;
                }
                left &= !m;
                out.push(Shift {
                    uid: uids.next(),
                    wd,
                    station: station.clone(),
                    skill: skill.clone(),
                    from: low,
                    to: high,
                    employee: Some(person.id.clone()),
                    name: person.name.clone(),
                    hours: high - low,
                    kind: kind.clone(),
                    from_bench: false,
                });
            }
        }
        left
    }

    let mut order = rows.to_vec();
    order.sort_by(|a, b| {
        opt_id_py_str(&a.employee)
            .cmp(&opt_id_py_str(&b.employee))
            .then_with(|| a.wd.cmp(&b.wd))
            .then_with(|| a.from.cmp(&b.from))
            .then_with(|| a.to.cmp(&b.to))
            .then_with(|| a.station.py_str().cmp(&b.station.py_str()))
    });

    let mut rest: Vec<(CurrentShift, &Person, u32)> = Vec::new();
    for row in order {
        let Some(ref emp) = row.employee else {
            continue;
        };
        let Some(&person) = by_id.get(emp) else {
            continue;
        };
        let row_mask = range_mask(row.from, row.to);
        let w_mask = wanted
            .get(&(row.station.clone(), row.wd))
            .copied()
            .unwrap_or(0);
        let hours_mask = row_mask & w_mask;
        let mut left = if hours_mask != 0 {
            hold_place(
                person,
                &row.station,
                row.wd,
                hours_mask,
                &shape,
                base,
                &mut weeks,
                &mut wanted,
                &mut out,
                uids,
            )
        } else {
            0
        };
        left |= row_mask & !hours_mask;
        if left != 0 {
            rest.push((row, person, left));
        }
    }
    for (row, person, left) in rest {
        for (start, end) in runs_from_mask(left) {
            let run_mask = range_mask(start, end);
            let rk = role_keys.get(&row.station).cloned();
            if let Some(candidates) = by_role.get(&rk) {
                for station in candidates {
                    let wm = wanted
                        .get(&(station.clone(), row.wd))
                        .copied()
                        .unwrap_or(0);
                    if station != &row.station && (run_mask & wm) == run_mask {
                        hold_place(
                            person,
                            station,
                            row.wd,
                            run_mask,
                            &shape,
                            base,
                            &mut weeks,
                            &mut wanted,
                            &mut out,
                            uids,
                        );
                        break;
                    }
                }
            }
        }
    }
    out
}

fn current_roster(
    save: &Save,
    building_obj: u32,
    station_slugs: &HashMap<IdVal, Option<String>>,
) -> CurrentRoster {
    let mut rows: Vec<CurrentShift> = Vec::new();
    let mut fragments = 0usize;
    for scheduled in save.prop_items(building_obj, "scheduleDays") {
        if scheduled.tag != TAG_OBJ {
            continue;
        }
        let Some(day) = save.prop_i64(scheduled.payload, "day") else {
            continue;
        };
        let wd = day.rem_euclid(7) as usize;
        for shift in save.prop_items(scheduled.payload, "workShifts") {
            if shift.tag != TAG_OBJ {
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
            if end <= start {
                continue;
            }
            let post = save
                .prop_deref(shift.payload, "itemInstanceId")
                .map(|v| IdVal::from_save(save, v))
                .unwrap_or(IdVal::Null);
            let shift_type = save.prop_i64(shift.payload, "type");
            let kind = if shift_type == Some(CLEANING_SHIFT) {
                "clean"
            } else if let Some(Some(slug)) = station_slugs.get(&post)
                && let Some((k, _)) = cover_station(slug)
            {
                k
            } else {
                "serve"
            };
            let employee = save.prop_deref(shift.payload, "employeeId").and_then(|v| {
                if v.tag == TAG_NULL {
                    None
                } else {
                    Some(IdVal::from_save(save, v))
                }
            });
            rows.push(CurrentShift {
                wd,
                station: post,
                from: start,
                to: end,
                employee,
                kind: kind.to_string(),
            });
            if end - start <= 2 {
                fragments += 1;
            }
        }
    }
    rows.sort_by(|a, b| {
        a.wd.cmp(&b.wd)
            .then_with(|| a.from.cmp(&b.from))
            .then_with(|| a.to.cmp(&b.to))
            .then_with(|| a.station.py_str().cmp(&b.station.py_str()))
            .then_with(|| opt_id_py_str(&a.employee).cmp(&opt_id_py_str(&b.employee)))
    });
    let cover_fragments = rows
        .iter()
        .filter(|r| r.kind != "serve" && r.to - r.from <= 2)
        .count();
    let cleaning = rows.iter().filter(|r| r.kind == "clean").count();
    let security = rows.iter().filter(|r| r.kind == "security").count();
    CurrentRoster {
        shifts: rows.len(),
        fragments,
        cover_fragments,
        cleaning,
        security,
        list: rows,
    }
}

fn first_skill(person: &Person) -> Option<String> {
    let mut skills: Vec<&String> = person.skills.iter().collect();
    skills.sort();
    skills.first().map(|s| (*s).clone())
}

fn site_pool<'a>(
    people: &'a HashMap<IdVal, Person>,
    business_key: &str,
    bench: &[IdVal],
) -> Vec<&'a Person> {
    let here_ids: Vec<IdVal> = in_order_ids(
        people
            .iter()
            .filter(|(_, p)| p.addr.is_some() && p.site.as_deref() == Some(business_key))
            .map(|(pid, _)| pid),
    );
    let mut out: Vec<&Person> = here_ids.iter().map(|pid| &people[pid]).collect();
    for pid in bench {
        if let Some(p) = people.get(pid) {
            out.push(p);
        }
    }
    out
}

fn role_wage(pool: &[&Person], skill: Option<&str>) -> f64 {
    let wages: Vec<f64> = pool
        .iter()
        .filter(|p| match skill.filter(|s| !s.is_empty()) {
            None => true,
            Some(sk) => p.skills.contains(sk),
        })
        .map(|p| p.wage)
        .collect();
    if wages.is_empty() {
        0.0
    } else {
        py_sum_f64(wages.iter().copied()) / (wages.len() as f64)
    }
}

fn cover_posts(save: &Save, building_obj: u32, names: &Names) -> Vec<CoverPost> {
    let mut out = Vec::new();
    for item_obj in item_instances(save, building_obj) {
        if let Some(name) = save.prop_str(item_obj, "itemName")
            && cover_station(name).is_some()
        {
            let id = save
                .prop_deref(item_obj, "id")
                .map(|v| IdVal::from_save(save, v))
                .unwrap_or(IdVal::Null);
            out.push(CoverPost {
                id,
                slug: name.to_string(),
                name: js(label_str(names, name)),
            });
        }
    }
    out.sort_by(|a, b| {
        a.slug
            .cmp(&b.slug)
            .then_with(|| a.id.py_str().cmp(&b.id.py_str()))
    });
    out
}

fn by_fewest_eligible<'a>(
    slots: &'a [Slot],
    allowed: &HashMap<SlotShape, Vec<&Person>>,
    state: &HashMap<IdVal, WeekState>,
    layers: Option<&HashMap<IdVal, usize>>,
) -> Vec<&'a Slot> {
    let mut eligible: HashMap<SlotShape, usize> = HashMap::new();
    for slot in slots {
        let shape = slot.shape();
        eligible.entry(shape.clone()).or_insert_with(|| {
            allowed
                .get(&shape)
                .map(|people| {
                    people
                        .iter()
                        .filter(|p| has_room(p, &state[&p.id], slot))
                        .count()
                })
                .unwrap_or(0)
        });
    }
    let mut counted: Vec<(usize, usize, usize, i64, i64, String, &Slot)> = slots
        .iter()
        .map(|slot| {
            let l = layers
                .and_then(|m| m.get(&slot.station).copied())
                .unwrap_or(0);
            let e = eligible[&slot.shape()];
            (l, e, slot.wd, slot.from, slot.to, slot.station.py_str(), slot)
        })
        .collect();
    counted.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
            .then_with(|| a.4.cmp(&b.4))
            .then_with(|| a.5.cmp(&b.5))
    });
    counted.into_iter().map(|r| r.6).collect()
}

fn best_for<'a>(
    slot: &Slot,
    pool: &[&'a Person],
    state: &HashMap<IdVal, WeekState>,
    here: &HereCtx,
    mut room: Option<&mut HashMap<SlotShape, HashMap<IdVal, bool>>>,
) -> Option<&'a Person> {
    let rostered = &here.rostered;
    let shape = slot.shape();
    let mut tier0: Vec<&Person> = Vec::new();
    let mut tier1: Vec<&Person> = Vec::new();
    let mut tier2: Vec<&Person> = Vec::new();
    for &person in pool {
        if person.hire {
            tier2.push(person);
        } else if rostered.contains(&person.id) {
            tier0.push(person);
        } else {
            tier1.push(person);
        }
    }
    for tier in [&tier0, &tier1] {
        let mut best: Option<(&Person, PlacementRank)> = None;
        for &person in tier {
            let fits = if let Some(ref mut rm) = room {
                let answers = rm.entry(shape.clone()).or_default();
                if let Some(&cached) = answers.get(&person.id) {
                    cached
                } else {
                    let f = has_room(person, &state[&person.id], slot);
                    answers.insert(person.id.clone(), f);
                    f
                }
            } else {
                has_room(person, &state[&person.id], slot)
            };
            if !fits {
                continue;
            }
            let r = placement_rank(person, &state[&person.id], slot, here);
            let better = match &best {
                None => true,
                Some((_, br)) => r.cmp_rank(br) == Ordering::Less,
            };
            if better {
                best = Some((person, r));
            }
        }
        if let Some((p, _)) = best {
            return Some(p);
        }
    }
    tier2
        .into_iter()
        .find(|hire| has_room(hire, &state[&hire.id], slot))
}

fn take_slot(
    slot: &Slot,
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    shifts: &mut Vec<Shift>,
    here: &mut HereCtx,
    mut room: Option<&mut HashMap<SlotShape, HashMap<IdVal, bool>>>,
    uids: &mut UidGen,
) -> bool {
    let Some(person) = best_for(slot, pool, state, here, room.as_deref_mut()) else {
        return false;
    };
    here.rostered.insert(person.id.clone());
    let mine = state.get_mut(&person.id).unwrap();
    mine.hours += (slot.to - slot.from) as f64;
    mine.busy[slot.wd] |= range_mask(slot.from, slot.to);
    mine.add_day(slot.wd);
    mine.stations.insert((slot.station.clone(), slot.wd));
    if let Some(rm) = room {
        for answers in rm.values_mut() {
            answers.remove(&person.id);
        }
    }
    shifts.push(Shift {
        uid: uids.next(),
        wd: slot.wd,
        station: slot.station.clone(),
        skill: slot.skill.clone(),
        from: slot.from,
        to: slot.to,
        employee: Some(person.id.clone()),
        name: person.name.clone(),
        hours: slot.to - slot.from,
        kind: slot.kind.clone(),
        from_bench: person.addr.is_none(),
    });
    true
}

fn take_over(shift: &mut Shift, taker: &Person, state: &mut HashMap<IdVal, WeekState>) {
    let theirs = state.get_mut(&taker.id).unwrap();
    theirs.hours += (shift.to - shift.from) as f64;
    theirs.busy[shift.wd] |= range_mask(shift.from, shift.to);
    theirs.add_day(shift.wd);
    theirs.stations.insert((shift.station.clone(), shift.wd));
    shift.employee = Some(taker.id.clone());
    shift.name = taker.name.clone();
    shift.hours = shift.to - shift.from;
    shift.from_bench = taker.addr.is_none();
}

fn hand_over(
    shift_idx: usize,
    donor: &Person,
    taker: &Person,
    state: &mut HashMap<IdVal, WeekState>,
    shifts: &mut [Shift],
) {
    week_off(shift_idx, donor, state, shifts);
    take_over(&mut shifts[shift_idx], taker, state);
}

fn piece_over(
    shift_idx: usize,
    donor: &Person,
    taker: &Person,
    state: &mut HashMap<IdVal, WeekState>,
    shifts: &mut Vec<Shift>,
    take: i64,
    uids: &mut UidGen,
) {
    let wd = shifts[shift_idx].wd;
    let old_to = shifts[shift_idx].to;
    let start = old_to - take;
    week_take(state.get_mut(&donor.id).unwrap(), wd, start, old_to, false);
    shifts[shift_idx].to = start;
    shifts[shift_idx].hours = shifts[shift_idx].to - shifts[shift_idx].from;
    let mut piece = shifts[shift_idx].clone();
    piece.uid = uids.next();
    piece.from = start;
    piece.to = start + take;
    take_over(&mut piece, taker, state);
    shifts.push(piece);
}

fn keeps_floors(person: &Person, before: &WeekState, without: &WeekState, gained: &Shift) -> bool {
    let hours = without.hours + (gained.to - gained.from) as f64;
    let days = (without.days | (1u8 << gained.wd)).count_ones() as usize;
    let floor = person.band.map(|b| b.0 as f64).unwrap_or(0.0);
    if hours < before.hours.min(floor) {
        return false;
    }
    match person.days {
        None => true,
        Some(want) => days >= before.day_count().min(want),
    }
}

fn broken(
    pool: &[&Person],
    state: &HashMap<IdVal, WeekState>,
    before: &HashMap<IdVal, (f64, usize)>,
    shifts: &[Shift],
) -> HashSet<(IdVal, &'static str)> {
    let worked: HashSet<&IdVal> = shifts.iter().filter_map(|s| s.employee.as_ref()).collect();
    let mut out = HashSet::new();
    for person in pool {
        if !(person.addr.is_some() || worked.contains(&person.id)) {
            continue;
        }
        let mine = &state[&person.id];
        let (hours0, days0) = before[&person.id];
        if let Some((lo, _)) = person.band
            && mine.hours - hours0 < lo as f64
        {
            out.insert((person.id.clone(), "hours"));
        }
        if let Some(want) = person.days
            && (mine.day_count() as isize) - (days0 as isize) < want as isize
        {
            out.insert((person.id.clone(), "days"));
        }
    }
    out
}

fn fill_by_exchange(
    shifts: &mut [Shift],
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    rostered: &HashSet<IdVal>,
    final_fn: Option<&dyn Fn(&Shift) -> bool>,
    answers_opt: Option<&mut SwapCache>,
) -> usize {
    let mut placed_count = 0usize;
    let by_id: HashMap<IdVal, &Person> = pool.iter().map(|&p| (p.id.clone(), p)).collect();
    let mut sorted_rostered: Vec<IdVal> = rostered
        .iter()
        .filter(|pid| by_id.contains_key(*pid))
        .cloned()
        .collect();
    sorted_rostered.sort_by_key(|a| a.py_str());
    let people: Vec<&Person> = sorted_rostered.iter().map(|pid| by_id[pid]).collect();
    let people_key: Vec<IdVal> = people.iter().map(|p| p.id.clone()).collect();

    let order: HashMap<u64, (usize, i64, i64, String, usize)> = shifts
        .iter()
        .enumerate()
        .map(|(i, s)| (s.uid, (s.wd, s.from, s.to, s.station.py_str(), i)))
        .collect();

    let mut local_cache = SwapCache::new();
    let cache = match answers_opt {
        Some(c) => c,
        None => &mut local_cache,
    };

    type ByPersonMap = HashMap<Option<IdVal>, Vec<(usize, SlotShape)>>;
    let mut takers: HashMap<SlotShape, Vec<usize>> = HashMap::new();
    let mut by_person: Option<ByPersonMap> = None;

    let mut hole_indices: Vec<usize> = shifts
        .iter()
        .enumerate()
        .filter(|(_, s)| s.employee.is_none())
        .map(|(i, _)| i)
        .collect();
    hole_indices.sort_by(|&a, &b| cmp_shift_order(&shifts[a], &shifts[b], HireOrder::Clock));

    let mut failed: HashSet<SlotShape> = HashSet::new();
    for hole_idx in hole_indices {
        let hole_shape = shifts[hole_idx].shape();
        if failed.contains(&hole_shape) {
            continue;
        }
        if by_person.is_none() {
            let mut bp: HashMap<Option<IdVal>, Vec<(usize, SlotShape)>> = HashMap::new();
            for (i, s) in shifts.iter().enumerate() {
                bp.entry(s.employee.clone()).or_default().push((i, s.shape()));
            }
            for entries in bp.values_mut() {
                entries.sort_by(|&(a, _), &(b, _)| {
                    cmp_shift_order(&shifts[a], &shifts[b], HireOrder::Clock)
                });
            }
            by_person = Some(bp);
        }
        let hole_slot = shifts[hole_idx].as_slot();
        let hole_wd = shifts[hole_idx].wd;
        let hole_from = shifts[hole_idx].from;
        let hole_to = shifts[hole_idx].to;
        let span_len = hole_to - hole_from;
        let span_mask = range_mask(hole_from, hole_to);

        let hole_key = (people_key.clone(), hole_shape.clone());
        let givers: Vec<usize> = if let Some(list) = cache.allowed.get(&hole_key) {
            list.clone()
        } else {
            let list: Vec<usize> = people
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    *cache
                        .asked
                        .entry((p.id.clone(), hole_shape.clone()))
                        .or_insert_with(|| may_take(p, &hole_slot))
                })
                .map(|(pi, _)| pi)
                .collect();
            cache.allowed.insert(hole_key, list.clone());
            list
        };

        let mut placed = false;
        for giver_pi in givers {
            let giver = people[giver_pi];
            let week_hours = state[&giver.id].hours;
            let busy = state[&giver.id].busy[hole_wd];
            let day_full =
                (busy.count_ones() as i64) + span_len > SHIFT_CAP || (busy & span_mask) != 0;
            let ceiling = giver.band.map(|b| b.1).unwrap_or(FULL_TIME.1) as f64;
            let keep = week_hours.min(giver.band.map(|b| b.0 as f64).unwrap_or(0.0));
            let giver_shifts: Vec<(usize, SlotShape)> = by_person
                .as_ref()
                .unwrap()
                .get(&Some(giver.id.clone()))
                .cloned()
                .unwrap_or_default();
            for (given_idx, shape) in giver_shifts {
                if day_full && shifts[given_idx].wd != hole_wd {
                    continue;
                }
                let given_len = shifts[given_idx].to - shifts[given_idx].from;
                let after = week_hours - (given_len as f64) + (span_len as f64);
                if after > ceiling || after < keep {
                    continue;
                }
                if !takers.contains_key(&shape) {
                    let given_slot = shifts[given_idx].as_slot();
                    let gkey = (people_key.clone(), shape.clone());
                    let eligible_for_given: Vec<usize> =
                        if let Some(list) = cache.allowed.get(&gkey) {
                            list.clone()
                        } else {
                            let list: Vec<usize> = people
                                .iter()
                                .enumerate()
                                .filter(|(_, p)| {
                                    *cache
                                        .asked
                                        .entry((p.id.clone(), shape.clone()))
                                        .or_insert_with(|| may_take(p, &given_slot))
                                })
                                .map(|(pi, _)| pi)
                                .collect();
                            cache.allowed.insert(gkey, list.clone());
                            list
                        };
                    let mut two: Vec<usize> = Vec::with_capacity(2);
                    for pi in eligible_for_given {
                        let q = people[pi];
                        if has_room(q, &state[&q.id], &given_slot) {
                            two.push(pi);
                            if two.len() == 2 {
                                break;
                            }
                        }
                    }
                    takers.insert(shape.clone(), two);
                }
                let Some(&taker_pi) = takers[&shape].iter().find(|&&pi| people[pi].id != giver.id)
                else {
                    continue;
                };
                let taker = people[taker_pi];
                let trial = week_without(&state[&giver.id], &shifts[given_idx]);
                if !has_room(giver, &trial, &hole_slot) {
                    continue;
                }
                if !keeps_floors(giver, &state[&giver.id], &trial, &shifts[hole_idx]) {
                    continue;
                }
                hand_over(given_idx, giver, taker, state, shifts);
                take_over(&mut shifts[hole_idx], giver, state);
                let bp = by_person.as_mut().unwrap();
                let mine = bp.entry(Some(giver.id.clone())).or_default();
                if let Some(pos) = mine
                    .iter()
                    .position(|(si, sh)| *si == given_idx && *sh == shape)
                {
                    mine.remove(pos);
                }
                mine.push((hole_idx, hole_shape.clone()));
                mine.sort_by(|a, b| order[&shifts[a.0].uid].cmp(&order[&shifts[b.0].uid]));
                let theirs = bp.entry(Some(taker.id.clone())).or_default();
                theirs.push((given_idx, shape.clone()));
                theirs.sort_by(|a, b| order[&shifts[a.0].uid].cmp(&order[&shifts[b.0].uid]));
                takers.clear();
                failed.clear();
                placed = true;
                placed_count += 1;
                break;
            }
            if placed {
                break;
            }
        }
        if !placed {
            failed.insert(hole_shape);
            if let Some(f) = final_fn
                && f(&shifts[hole_idx])
            {
                return placed_count;
            }
        }
    }
    placed_count
}

fn top_up_short(
    shifts: &mut Vec<Shift>,
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    rostered: &HashSet<IdVal>,
    only: Option<&HashSet<IdVal>>,
    uids: &mut UidGen,
) {
    let by_id: HashMap<IdVal, &Person> = pool.iter().map(|&p| (p.id.clone(), p)).collect();
    let floor_of: HashMap<IdVal, f64> = by_id
        .iter()
        .map(|(pid, p)| (pid.clone(), p.band.map(|b| b.0 as f64).unwrap_or(0.0)))
        .collect();
    let mut roster: Vec<IdVal> = rostered
        .iter()
        .filter(|pid| by_id.contains_key(*pid))
        .cloned()
        .collect();
    roster.sort_by_key(|a| a.py_str());

    let settle = |taker: &Person,
                  goal_opt: Option<f64>,
                  roster: &[IdVal],
                  shifts: &mut Vec<Shift>,
                  state: &mut HashMap<IdVal, WeekState>,
                  uids: &mut UidGen|
     -> bool {
        let pid = &taker.id;
        let keep: HashMap<IdVal, f64> = if !taker.hire {
            floor_of.clone()
        } else {
            by_id
                .iter()
                .map(|(other, p)| {
                    let v = if p.band.is_some() || p.hire {
                        floor_of[other]
                    } else {
                        FULL_TIME.0 as f64
                    };
                    (other.clone(), v)
                })
                .collect()
        };
        let mut weeks: HashMap<IdVal, WeekState> = HashMap::new();
        weeks.insert(pid.clone(), state[pid].clone());
        let mut on_roster: HashSet<IdVal> = roster.iter().cloned().collect();
        on_roster.insert(pid.clone());
        let mut rows: Vec<Shift> = shifts.clone();
        let mut moves: Vec<(usize, IdVal, i64, bool)> = Vec::new();
        let mut static_ok: HashMap<SlotShape, bool> = HashMap::new();

        let goal = goal_opt.unwrap_or(floor_of[pid]);
        while weeks[pid].hours < goal {
            let gap = goal - weeks[pid].hours;
            let spare_ok: HashMap<&IdVal, bool> = on_roster
                .iter()
                .filter(|other| *other != pid)
                .map(|other| {
                    let h = weeks
                        .get(other)
                        .map(|w| w.hours)
                        .unwrap_or_else(|| state[other].hours);
                    (other, h - keep[other] >= 1.0)
                })
                .collect();
            let mut donors_now: Vec<usize> = rows
                .iter()
                .enumerate()
                .filter(|(_, row)| {
                    row.employee
                        .as_ref()
                        .and_then(|e| spare_ok.get(e).copied())
                        .unwrap_or(false)
                })
                .map(|(i, _)| i)
                .collect();
            donors_now.sort_by(|&a, &b| {
                let ea = rows[a].employee.as_ref().unwrap();
                let eb = rows[b].employee.as_ref().unwrap();
                let ha = weeks.get(ea).unwrap_or(&state[ea]).hours;
                let hb = weeks.get(eb).unwrap_or(&state[eb]).hours;
                cmp_f64(-ha, -hb)
                    .then_with(|| rows[a].wd.cmp(&rows[b].wd))
                    .then_with(|| rows[a].from.cmp(&rows[b].from))
                    .then_with(|| rows[a].to.cmp(&rows[b].to))
                    .then_with(|| rows[a].station.py_str().cmp(&rows[b].station.py_str()))
            });

            let mut allowed_fn = |row: &Shift, start: i64, stop: i64, taker_week: &WeekState| {
                let shape = SlotShape {
                    skill: row.skill.clone(),
                    kind: row.kind.clone(),
                    wd: row.wd,
                    from: start,
                    to: stop,
                };
                if let Some(&false) = static_ok.get(&shape) {
                    return false;
                }
                let slot = Slot {
                    wd: row.wd,
                    station: row.station.clone(),
                    skill: row.skill.clone(),
                    from: start,
                    to: stop,
                    kind: row.kind.clone(),
                };
                let ok = *static_ok
                    .entry(shape)
                    .or_insert_with(|| may_take(taker, &slot));
                ok && has_room(taker, taker_week, &slot)
            };

            let mut picked: Option<(usize, i64)> = None;
            for &index in &donors_now {
                let row = &rows[index];
                let length = row.to - row.from;
                let giver_id = row.employee.as_ref().unwrap();
                let giver = by_id[giver_id];
                let giver_week = weeks.get(giver_id).unwrap_or(&state[giver_id]);
                let spare = giver_week.hours - keep[giver_id];
                if spare < length as f64 {
                    continue;
                }
                if giver.days.is_some()
                    && giver_week.busy[row.wd] == range_mask(row.from, row.to)
                {
                    continue;
                }
                if allowed_fn(row, row.from, row.to, &weeks[pid]) {
                    picked = Some((index, length));
                    break;
                }
            }
            if picked.is_none() {
                for &index in &donors_now {
                    let row = &rows[index];
                    let giver_id = row.employee.as_ref().unwrap();
                    let giver_week = weeks.get(giver_id).unwrap_or(&state[giver_id]);
                    let spare = giver_week.hours - keep[giver_id];
                    let room = spare.min((row.to - row.from - MIN_SPLIT) as f64);
                    for want in [gap.max(MIN_SPLIT as f64), gap] {
                        let take = room.min(want) as i64;
                        if take >= 1 && allowed_fn(row, row.to - take, row.to, &weeks[pid]) {
                            picked = Some((index, take));
                            break;
                        }
                    }
                    if picked.is_some() {
                        break;
                    }
                }
            }
            let Some((index, take)) = picked else {
                return false;
            };
            let row_wd = rows[index].wd;
            let row_from = rows[index].from;
            let row_to = rows[index].to;
            let giver_id = rows[index].employee.clone().unwrap();
            let start = row_to - take;
            let giver_week = weeks
                .entry(giver_id.clone())
                .or_insert_with(|| state[&giver_id].clone());
            week_take(giver_week, row_wd, start, row_to, false);
            let theirs = weeks.get_mut(pid).unwrap();
            theirs.hours += take as f64;
            theirs.busy[row_wd] |= range_mask(start, row_to);
            theirs.add_day(row_wd);
            let entire = take == row_to - row_from;
            moves.push((index, giver_id, take, entire));
            if entire {
                rows[index].employee = Some(pid.clone());
            } else {
                let mut piece = rows[index].clone();
                piece.from = start;
                piece.employee = Some(pid.clone());
                rows[index].to = start;
                rows.push(piece);
            }
        }

        for (index, giver_id, take, entire) in moves {
            if entire {
                hand_over(index, by_id[&giver_id], taker, state, shifts);
            } else {
                piece_over(index, by_id[&giver_id], taker, state, shifts, take, uids);
            }
        }
        true
    };

    let settle_everybody = |roster: &[IdVal],
                            shifts: &mut Vec<Shift>,
                            state: &mut HashMap<IdVal, WeekState>,
                            uids: &mut UidGen| {
        let mut tried: HashSet<IdVal> = HashSet::new();
        loop {
            let mut short: Vec<(f64, String, IdVal)> = roster
                .iter()
                .filter(|pid| {
                    state[*pid].hours < floor_of[*pid]
                        && !tried.contains(*pid)
                        && only.is_none_or(|o| o.contains(*pid))
                })
                .map(|pid| (state[pid].hours - floor_of[pid], pid.py_str(), pid.clone()))
                .collect();
            if short.is_empty() {
                break;
            }
            short.sort_by(|a, b| cmp_f64(a.0, b.0).then_with(|| a.1.cmp(&b.1)));
            let pid = short[0].2.clone();
            tried.insert(pid.clone());
            let taker = by_id[&pid];
            if !settle(taker, None, roster, shifts, state, uids)
                && taker.hire
                && state[&pid].hours < PART_TIME_FLOOR as f64
            {
                settle(taker, Some(PART_TIME_FLOOR as f64), roster, shifts, state, uids);
            }
        }
    };

    settle_everybody(&roster, shifts, state, uids);

    let would_suit = |taker: &Person, indices: &[usize], shifts: &[Shift]| -> bool {
        let Some((low, high)) = taker.band else {
            return false;
        };
        let total: i64 = indices.iter().map(|&i| shifts[i].to - shifts[i].from).sum();
        if !(low <= total && total <= high) {
            return false;
        }
        let mut sorted = indices.to_vec();
        sorted.sort_by_key(|&i| (shifts[i].wd, shifts[i].from));
        let mut week = WeekState::fresh();
        for i in sorted {
            let slot = shifts[i].as_slot();
            if !can_work(taker, &week, &slot) {
                return false;
            }
            week.hours += (slot.to - slot.from) as f64;
            week.busy[slot.wd] |= range_mask(slot.from, slot.to);
            week.add_day(slot.wd);
        }
        taker.days.is_none() || week.day_count() == taker.days.unwrap()
    };

    if only.is_none() {
        let idle_takers: Vec<&Person> = pool
            .iter()
            .copied()
            .filter(|p| p.band.is_some() && p.addr.is_some() && state[&p.id].hours == 0.0)
            .collect();
        for taker in idle_takers {
            let unbanded: Vec<IdVal> = roster
                .iter()
                .filter(|pid| by_id[*pid].band.is_none())
                .cloned()
                .collect();
            for giver_id in unbanded {
                let mine: Vec<usize> = shifts
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.employee.as_ref() == Some(&giver_id))
                    .map(|(i, _)| i)
                    .collect();
                if mine.is_empty() || !would_suit(taker, &mine, shifts) {
                    continue;
                }
                for idx in mine {
                    hand_over(idx, by_id[&giver_id], taker, state, shifts);
                }
                roster.push(taker.id.clone());
                if let Some(pos) = roster.iter().position(|id| id == &giver_id) {
                    roster.remove(pos);
                }
                break;
            }
        }
    }

    let ceiling_of = |p: &Person| p.band.map(|b| b.1).unwrap_or(FULL_TIME.1) as f64;
    let keeps_promises = |p: &Person, week: &WeekState| {
        week.hours >= floor_of[&p.id]
            && week.hours <= ceiling_of(p)
            && p.days.is_none_or(|d| week.day_count() <= d)
    };
    let can_land = |taker: &Person, shift: &Shift, take: i64, state: &HashMap<IdVal, WeekState>| {
        let mut slot = shift.as_slot();
        slot.from = shift.to - take;
        let mut zero_week = state[&taker.id].clone();
        zero_week.hours = 0.0;
        can_work(taker, &zero_week, &slot)
    };
    let leg = |weeks: &mut HashMap<IdVal, WeekState>,
               giver: &Person,
               taker: &Person,
               shift: &Shift,
               take: i64|
     -> bool {
        let start = shift.to - take;
        let mut slot = shift.as_slot();
        slot.from = start;
        let mut zero_week = weeks[&taker.id].clone();
        zero_week.hours = 0.0;
        if !can_work(taker, &zero_week, &slot) {
            return false;
        }
        week_take(weeks.get_mut(&giver.id).unwrap(), shift.wd, start, shift.to, false);
        let theirs = weeks.get_mut(&taker.id).unwrap();
        theirs.hours += take as f64;
        theirs.busy[shift.wd] |= range_mask(start, shift.to);
        theirs.add_day(shift.wd);
        true
    };

    let share = |taker: &Person,
                 want: usize,
                 roster: &[IdVal],
                 shifts: &mut Vec<Shift>,
                 state: &mut HashMap<IdVal, WeekState>,
                 uids: &mut UidGen|
     -> bool {
        let mut donors: Vec<(f64, usize, i64, i64, String, usize, &Person)> = Vec::new();
        for (si, shift) in shifts.iter().enumerate() {
            let Some(ref emp) = shift.employee else {
                continue;
            };
            let Some(&donor) = by_id.get(emp) else {
                continue;
            };
            if donor.id == taker.id {
                continue;
            }
            donors.push((
                -state[&donor.id].hours,
                shift.wd,
                shift.from,
                shift.to,
                shift.station.py_str(),
                si,
                donor,
            ));
        }
        donors.sort_by(|a, b| {
            cmp_f64(a.0, b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.3.cmp(&b.3))
                .then_with(|| a.4.cmp(&b.4))
        });

        for (_, _, _, _, _, shift_idx, donor) in donors {
            if shifts[shift_idx].wd != want {
                continue;
            }
            let length = shifts[shift_idx].to - shifts[shift_idx].from;
            let take = (length - MIN_SPLIT).min(MIN_SPLIT.max(length / 2));
            if take < MIN_SPLIT {
                continue;
            }
            let slack_donor = state[&donor.id].hours - floor_of[&donor.id];
            let owed = ((take as f64) - (ceiling_of(taker) - state[&taker.id].hours))
                .max((take as f64) - slack_donor);
            let offers: Vec<Option<(usize, i64, IdVal)>> = if owed > 0.0 {
                let mut mines: Vec<usize> = shifts
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.employee.as_ref() == Some(&taker.id) && s.wd != want)
                    .map(|(i, _)| i)
                    .collect();
                mines.sort_by(|&a, &b| {
                    (-(shifts[a].to - shifts[a].from))
                        .cmp(&(-(shifts[b].to - shifts[b].from)))
                        .then_with(|| shifts[a].wd.cmp(&shifts[b].wd))
                        .then_with(|| shifts[a].from.cmp(&shifts[b].from))
                        .then_with(|| shifts[a].station.py_str().cmp(&shifts[b].station.py_str()))
                });
                let mut pids: Vec<IdVal> = vec![donor.id.clone()];
                for other in roster {
                    if other != &donor.id
                        && other != &taker.id
                        && state[other].hours > 0.0
                        && !by_id[other]
                            .days
                            .is_some_and(|d| state[other].day_count() < d)
                    {
                        pids.push(other.clone());
                    }
                }
                let mut list = Vec::new();
                for mine_idx in mines {
                    let give = owed
                        .max(MIN_SPLIT as f64)
                        .min(((shifts[mine_idx].to - shifts[mine_idx].from) - MIN_SPLIT) as f64)
                        as i64;
                    if give >= MIN_SPLIT {
                        for pid in &pids {
                            list.push(Some((mine_idx, give, pid.clone())));
                        }
                    }
                }
                list
            } else {
                vec![None]
            };
            if !can_land(taker, &shifts[shift_idx], take, state) {
                continue;
            }
            for offer in offers {
                if let Some((mine_idx, give, ref offer_pid)) = offer
                    && !can_land(by_id[offer_pid], &shifts[mine_idx], give, state)
                {
                    continue;
                }
                let mut weeks: HashMap<IdVal, WeekState> = HashMap::new();
                weeks.insert(taker.id.clone(), state[&taker.id].clone());
                weeks.insert(donor.id.clone(), state[&donor.id].clone());
                if let Some((_, _, ref offer_pid)) = offer {
                    weeks.insert(offer_pid.clone(), state[offer_pid].clone());
                }
                if let Some((mine_idx, give, ref offer_pid)) = offer
                    && !leg(&mut weeks, taker, by_id[offer_pid], &shifts[mine_idx], give)
                {
                    continue;
                }
                if !leg(&mut weeks, donor, taker, &shifts[shift_idx], take) {
                    continue;
                }
                if !weeks
                    .iter()
                    .all(|(pid, week)| keeps_promises(by_id[pid], week))
                {
                    continue;
                }
                if let Some((mine_idx, give, ref offer_pid)) = offer {
                    piece_over(mine_idx, taker, by_id[offer_pid], state, shifts, give, uids);
                }
                piece_over(shift_idx, donor, taker, state, shifts, take, uids);
                return true;
            }
        }
        false
    };

    let mut moved = true;
    while moved {
        moved = false;
        let mut short_days: Vec<(isize, String, IdVal)> = roster
            .iter()
            .filter(|pid| {
                by_id[*pid]
                    .days
                    .is_some_and(|d| state[*pid].day_count() < d)
                    && only.is_none_or(|o| o.contains(*pid))
            })
            .map(|pid| {
                (
                    state[pid].day_count() as isize - by_id[pid].days.unwrap() as isize,
                    pid.py_str(),
                    pid.clone(),
                )
            })
            .collect();
        short_days.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, _, pid) in short_days {
            for want in 0..7 {
                if state[&pid].has_day(want) {
                    continue;
                }
                if share(by_id[&pid], want, &roster, shifts, state, uids) {
                    moved = true;
                    break;
                }
            }
            if moved {
                break;
            }
        }
    }

    settle_everybody(&roster, shifts, state, uids);
}

fn repair_week(
    shifts: &mut Vec<Shift>,
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    rostered: &HashSet<IdVal>,
    before: &HashMap<IdVal, (f64, usize)>,
    only: Option<&HashSet<IdVal>>,
    uids: &mut UidGen,
) {
    if !shifts.iter().any(|s| s.employee.is_none()) {
        top_up_short(shifts, pool, state, rostered, only, uids);
        return;
    }
    let mut plain_shifts = shifts.clone();
    let unswapped: HashMap<IdVal, WeekState> = rostered
        .iter()
        .filter_map(|pid| state.get(pid).map(|ws| (pid.clone(), ws.clone())))
        .collect();
    let swapped = fill_by_exchange(shifts, pool, state, rostered, None, None);
    let mut plain_state: Option<HashMap<IdVal, WeekState>> = if swapped > 0 {
        Some(
            pool.iter()
                .map(|p| {
                    let ws = unswapped
                        .get(&p.id)
                        .cloned()
                        .unwrap_or_else(|| state[&p.id].clone());
                    (p.id.clone(), ws)
                })
                .collect(),
        )
    } else {
        None
    };
    top_up_short(shifts, pool, state, rostered, only, uids);
    if let Some(ref mut ps) = plain_state {
        top_up_short(&mut plain_shifts, pool, ps, rostered, only, uids);
        let b_cur = broken(pool, state, before, shifts);
        let b_plain = broken(pool, ps, before, &plain_shifts);
        if !b_cur.is_subset(&b_plain) {
            *shifts = plain_shifts;
            for (pid, ws) in ps.drain() {
                state.insert(pid, ws);
            }
        }
    }
}

fn open_slot(slot: &Slot, uids: &mut UidGen) -> Shift {
    Shift {
        uid: uids.next(),
        wd: slot.wd,
        station: slot.station.clone(),
        skill: slot.skill.clone(),
        from: slot.from,
        to: slot.to,
        employee: None,
        name: None,
        hours: slot.to - slot.from,
        kind: slot.kind.clone(),
        from_bench: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_week<'a>(
    slots: &[Slot],
    cover_slots: &[Slot],
    pool: &[&'a Person],
    state: &mut HashMap<IdVal, WeekState>,
    here: &mut HereCtx,
    pins: &[Shift],
    allowed: &mut HashMap<SlotShape, Vec<&'a Person>>,
    layers: Option<&HashMap<IdVal, usize>>,
    uids: &mut UidGen,
) -> Vec<Shift> {
    let by_id: HashMap<IdVal, &Person> = pool.iter().map(|&p| (p.id.clone(), p)).collect();
    for row in pins {
        if let Some(ref emp) = row.employee {
            here.rostered.insert(emp.clone());
            let mut copy = row.clone();
            take_over(&mut copy, by_id[emp], state);
        }
    }
    let (eff_slots, eff_cover): (Vec<Slot>, Vec<Slot>) = if !pins.is_empty() {
        (without_pins(slots, pins), without_pins(cover_slots, pins))
    } else {
        (slots.to_vec(), cover_slots.to_vec())
    };
    for slot in eff_slots.iter().chain(eff_cover.iter()) {
        let shape = slot.shape();
        allowed.entry(shape).or_insert_with(|| {
            pool.iter()
                .copied()
                .filter(|p| may_take(p, slot))
                .collect()
        });
    }
    let mut shifts: Vec<Shift> = Vec::new();
    let mut room: HashMap<SlotShape, HashMap<IdVal, bool>> = HashMap::new();
    for group in [&eff_slots, &eff_cover] {
        for slot in by_fewest_eligible(group, allowed, state, layers) {
            let shape = slot.shape();
            if !take_slot(
                slot,
                &allowed[&shape],
                state,
                &mut shifts,
                here,
                Some(&mut room),
                uids,
            ) {
                shifts.push(open_slot(slot, uids));
            }
        }
    }
    shifts
}

#[derive(Clone, Debug)]
struct PlacedRow {
    employee: IdVal,
    demand: String,
    wd: usize,
    from: i64,
    to: i64,
}

fn demand_driven(shifts: &[Shift], pool: &[&Person]) -> Vec<PlacedRow> {
    let mut wanted: HashMap<IdVal, (&Person, String)> = HashMap::new();
    for &person in pool {
        if let Some(driving) = person.demands.iter().find(|s| is_driving_demand(s)) {
            wanted.insert(person.id.clone(), (person, driving.clone()));
        }
    }
    let mut out = Vec::new();
    for shift in shifts {
        let Some(ref emp) = shift.employee else {
            continue;
        };
        let Some((person, demand)) = wanted.get(emp) else {
            continue;
        };
        out.push(PlacedRow {
            employee: person.id.clone(),
            demand: demand.clone(),
            wd: shift.wd,
            from: shift.from,
            to: shift.to,
        });
    }
    out
}

fn schedule_demands(person: Option<&Person>) -> Vec<JsonValue> {
    let Some(p) = person else {
        return Vec::new();
    };
    p.demands
        .iter()
        .filter(|slug| is_schedule_demand(slug))
        .map(|s| js(s.clone()))
        .collect()
}

struct TablePost {
    id: IdVal,
    name: JsonValue,
    skill: Option<String>,
    slug: Option<String>,
    rate: JsonValue,
}

struct IndexTable {
    stations: Vec<JsonValue>,
    station: HashMap<IdVal, usize>,
    people: Vec<JsonValue>,
    person: HashMap<IdVal, usize>,
}

fn index_table(
    posts: &[TablePost],
    station_ids: &[IdVal],
    person_ids: &[IdVal],
    people: &HashMap<IdVal, Person>,
) -> IndexTable {
    let mut stations: Vec<JsonValue> = Vec::new();
    let mut station_index: HashMap<IdVal, usize> = HashMap::new();

    let mut add_station = |post_id: &IdVal, name: JsonValue, skill: Option<String>, rate: JsonValue| {
        if !station_index.contains_key(post_id) {
            let idx = stations.len();
            station_index.insert(post_id.clone(), idx);
            let mut m = Map::new();
            m.insert("id".to_string(), post_id.to_json());
            m.insert("name".to_string(), name);
            m.insert(
                "skill".to_string(),
                skill.map(js).unwrap_or(JsonValue::Null),
            );
            m.insert("rate".to_string(), rate);
            stations.push(JsonValue::Object(m));
        }
    };

    for post in posts {
        let skill = post
            .skill
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                post.slug
                    .as_deref()
                    .and_then(cover_station)
                    .map(|(_, sk)| sk.to_string())
            });
        add_station(&post.id, post.name.clone(), skill, post.rate.clone());
    }
    for sid in station_ids {
        add_station(sid, JsonValue::Null, None, JsonValue::Null);
    }

    let mut seen_set: HashSet<IdVal> = HashSet::new();
    let mut order: Vec<IdVal> = Vec::new();
    for pid in person_ids {
        if seen_set.insert(pid.clone()) {
            order.push(pid.clone());
        }
    }
    order.sort_by(|a, b| {
        let na = people.get(a).and_then(|p| p.name.as_deref()).unwrap_or("");
        let nb = people.get(b).and_then(|p| p.name.as_deref()).unwrap_or("");
        na.cmp(nb).then_with(|| a.py_str().cmp(&b.py_str()))
    });
    let mut person_index: HashMap<IdVal, usize> = HashMap::new();
    let mut people_out: Vec<JsonValue> = Vec::with_capacity(order.len());
    for (idx, pid) in order.into_iter().enumerate() {
        person_index.insert(pid.clone(), idx);
        let p_opt = people.get(&pid);
        let mut m = Map::new();
        m.insert("id".to_string(), pid.to_json());
        m.insert(
            "name".to_string(),
            p_opt
                .and_then(|p| p.name.clone())
                .map(js)
                .unwrap_or(JsonValue::Null),
        );
        let held = schedule_demands(p_opt);
        if !held.is_empty() {
            m.insert("demands".to_string(), JsonValue::Array(held));
        }
        people_out.push(JsonValue::Object(m));
    }

    IndexTable {
        stations,
        station: station_index,
        people: people_out,
        person: person_index,
    }
}

fn shift_row_json(
    wd: usize,
    station: &IdVal,
    from: i64,
    to: i64,
    employee: Option<&IdVal>,
    kind: &str,
    table: &IndexTable,
) -> JsonValue {
    let mut m = Map::new();
    m.insert("d".to_string(), ji(wd as i64));
    m.insert("s".to_string(), ji(table.station[station] as i64));
    m.insert("f".to_string(), ji(from));
    m.insert("t".to_string(), ji(to));
    m.insert(
        "p".to_string(),
        employee
            .and_then(|e| table.person.get(e))
            .map(|&i| ji(i as i64))
            .unwrap_or(JsonValue::Null),
    );
    if kind != "serve" {
        m.insert("k".to_string(), js(kind));
    }
    JsonValue::Object(m)
}

fn current_cost(list: &[CurrentShift], wage_of: &HashMap<IdVal, f64>) -> f64 {
    py_sum_f64(list.iter().map(|row| {
        let w = row
            .employee
            .as_ref()
            .and_then(|e| wage_of.get(e).copied())
            .unwrap_or(0.0);
        ((row.to - row.from) as f64) * w
    }))
}

fn station_groups_id(save: &Save, reg_obj: u32) -> HashMap<IdVal, HashSet<String>> {
    let mut by_id: HashMap<IdVal, (Option<IdVal>, Option<String>)> = HashMap::new();
    let mut order: Vec<IdVal> = Vec::new();
    for item_obj in item_instances(save, reg_obj) {
        let Some(id_val) = save.prop_deref(item_obj, "id") else {
            continue;
        };
        if id_val.tag == TAG_NULL {
            continue;
        }
        let id = IdVal::from_save(save, id_val);
        let parent = save.prop_deref(item_obj, "parentId").and_then(|v| {
            if v.tag == TAG_NULL {
                None
            } else {
                Some(IdVal::from_save(save, v))
            }
        });
        let name = save.prop_str(item_obj, "itemName").map(str::to_string);
        if !by_id.contains_key(&id) {
            order.push(id.clone());
        }
        by_id.insert(id, (parent, name));
    }
    let mut kids: HashMap<IdVal, Vec<IdVal>> = HashMap::new();
    for id in &order {
        if let Some((Some(pid), _)) = by_id.get(id)
            && by_id.contains_key(pid)
        {
            kids.entry(pid.clone()).or_default().push(id.clone());
        }
    }
    let find_root = |start: &IdVal| -> IdVal {
        let mut cur = start.clone();
        let mut seen = HashSet::new();
        while seen.insert(cur.clone()) {
            if let Some((Some(pid), _)) = by_id.get(&cur)
                && by_id.contains_key(pid)
            {
                cur = pid.clone();
                continue;
            }
            break;
        }
        cur
    };
    fn collect_names(
        id: &IdVal,
        by_id: &HashMap<IdVal, (Option<IdVal>, Option<String>)>,
        kids: &HashMap<IdVal, Vec<IdVal>>,
        seen: &mut HashSet<IdVal>,
        out: &mut HashSet<String>,
    ) {
        if !seen.insert(id.clone()) {
            return;
        }
        if let Some((_, Some(name))) = by_id.get(id) {
            out.insert(name.clone());
        }
        if let Some(children) = kids.get(id) {
            for kid in children {
                collect_names(kid, by_id, kids, seen, out);
            }
        }
    }
    let mut groups: HashMap<IdVal, HashSet<String>> = HashMap::new();
    let mut out = HashMap::new();
    for id in &order {
        let top = find_root(id);
        let set = groups.entry(top.clone()).or_insert_with(|| {
            let mut s = HashSet::new();
            let mut seen = HashSet::new();
            collect_names(&top, &by_id, &kids, &mut seen, &mut s);
            s
        });
        out.insert(id.clone(), set.clone());
    }
    out
}

fn mod_staffing_issues(
    save: &Save,
    business: &JsonValue,
    building_obj: Option<u32>,
    staff: &[JsonValue],
    opening: Option<&[Vec<[i64; 2]>]>,
    mod_rules: &ModRules,
) -> Vec<String> {
    if mod_rules.report("rlo").is_none() {
        return Vec::new();
    }
    let addr = building_obj.and_then(|b| address_of(save, b));
    let mut issues = match &addr {
        Some((st, num)) => mod_rules.economy.staffing_issues((st.as_str(), *num), opening),
        None => mod_rules.economy.staffing_issues(("", i64::MIN), opening),
    };
    if let Some(ref target) = addr
        && staff
            .iter()
            .any(|p| json_truthy(p.get("wageUnavailable")) && staff_addr(p).as_ref() == Some(target))
    {
        issues.push("ordinary-wage-unavailable".to_string());
    }
    let status = business.get("status").and_then(|v| v.as_str());
    if json_truthy(business.get("promotionUnavailable"))
        && matches!(status, Some("retail" | "office"))
    {
        issues.push("promotion-observation-unavailable".to_string());
    }
    let mut seen = HashSet::new();
    issues.retain(|x| seen.insert(x.clone()));
    issues
}

fn mod_staffing_blocked(business: &JsonValue, issues: &[String]) -> JsonValue {
    let mut m = Map::new();
    m.insert(
        "key".to_string(),
        business.get("key").cloned().unwrap_or(JsonValue::Null),
    );
    m.insert(
        "name".to_string(),
        business.get("name").cloned().unwrap_or(JsonValue::Null),
    );
    m.insert(
        "typeSlug".to_string(),
        business
            .get("typeSlug")
            .cloned()
            .unwrap_or(JsonValue::Null),
    );
    m.insert("failed".to_string(), jb(true));
    m.insert("unavailable".to_string(), js("modCompatibility"));
    m.insert(
        "modReasons".to_string(),
        JsonValue::Array(issues.iter().map(|s| js(s.clone())).collect()),
    );
    JsonValue::Object(m)
}

fn open_all_hours(slots: &[Vec<[i64; 2]>]) -> bool {
    let all_mask: u32 = (1u32 << 24) - 1;
    (0..7).all(|wd| {
        let mut mask = 0u32;
        if let Some(day) = slots.get(wd) {
            for &[start, end] in day {
                mask |= range_mask(start.max(0), end.min(24));
            }
        }
        mask == all_mask
    })
}

fn full_cover_in_game(
    current: &[CurrentShift],
    stations: &[GridStation],
    slots: &[Vec<[i64; 2]>],
) -> bool {
    let mut opened = [0u32; 7];
    let mut any_open = false;
    for (wd, opened_day) in opened.iter_mut().enumerate() {
        if let Some(day) = slots.get(wd) {
            for &[start, end] in day {
                let m = range_mask(start.max(0), end.min(24));
                if m != 0 {
                    *opened_day |= m;
                    any_open = true;
                }
            }
        }
    }
    if stations.is_empty() || !any_open {
        return false;
    }
    let mut covered: HashMap<IdVal, [u32; 7]> = stations
        .iter()
        .map(|s| (s.id.clone(), [0u32; 7]))
        .collect();
    for row in current {
        if row.kind == "serve"
            && let Some(days) = covered.get_mut(&row.station)
        {
            days[row.wd] |= range_mask(row.from, row.to);
        }
    }
    covered
        .values()
        .all(|days| (0..7).all(|wd| (opened[wd] & days[wd]) == opened[wd]))
}

fn serving_hours(shifts: &[Shift]) -> i64 {
    shifts
        .iter()
        .filter(|s| s.kind == "serve")
        .map(|s| s.to - s.from)
        .sum()
}

fn own_full_hours(grid: &GridData) -> i64 {
    let mut opened = 0i64;
    for wd in 0..7 {
        let mut mask = 0u32;
        if let Some(day) = grid.open.get(wd) {
            for &[start, end] in day {
                mask |= range_mask(start.max(0), end.min(24));
            }
        }
        opened += mask.count_ones() as i64;
    }
    opened * (grid.stations.len() as i64)
}

fn demand_data_complete(run: i64, week: &WeekResult, grid: &GridData, in_game: bool) -> bool {
    if !in_game || run < DEMAND_RUN_DAYS {
        return false;
    }
    serving_hours(&week.shifts) < own_full_hours(grid)
}

fn days_open(save: &Save, building_obj: u32) -> i64 {
    let today = save.root_i64("Day");
    let mut served: Vec<i64> = Vec::new();
    let mut held: Vec<i64> = Vec::new();
    for entry in save.prop_items(building_obj, "orderHistory") {
        if entry.tag != TAG_OBJ {
            continue;
        }
        let Some(number) = save.prop_i64(entry.payload, "dayNumber") else {
            continue;
        };
        if today.is_some_and(|t| number >= t) {
            continue;
        }
        held.push(number);
        if !save.prop_items(entry.payload, "hourReports").is_empty() {
            served.push(number);
        }
    }
    if held.is_empty() {
        return 0;
    }
    let end = today.unwrap_or_else(|| *held.iter().max().unwrap() + 1);
    match served.iter().min() {
        Some(&first) => end - first,
        None => 0,
    }
}

fn open_day_average(save: &Save, building_obj: u32, slots: &[Vec<[i64; 2]>]) -> [[f64; 24]; 7] {
    let today = save.root_i64("Day");
    let mut entries: Vec<(i64, Vec<Value>)> = Vec::new();
    for entry in save.prop_items(building_obj, "orderHistory") {
        if entry.tag != TAG_OBJ {
            continue;
        }
        let Some(number) = save.prop_i64(entry.payload, "dayNumber") else {
            continue;
        };
        if today.is_some_and(|t| number >= t) {
            continue;
        }
        let reports = save.prop_items(entry.payload, "hourReports");
        entries.push((number, reports));
    }
    let min_served = entries
        .iter()
        .filter(|(_, reports)| !reports.is_empty())
        .map(|(n, _)| *n)
        .min();
    let mut sums = [[0.0f64; 24]; 7];
    let mut days = [0i64; 7];
    for (number, reports) in entries {
        let wd = number.rem_euclid(7) as usize;
        if min_served.is_none_or(|ms| number < ms)
            || slots.get(wd).is_none_or(|d| d.is_empty())
        {
            continue;
        }
        days[wd] += 1;
        for report in reports {
            if report.tag != TAG_OBJ {
                continue;
            }
            if let Some(hour) = save.prop_i64(report.payload, "hour")
                && (0..24).contains(&hour)
            {
                let c = save.prop_f64(report.payload, "customers").unwrap_or(0.0);
                sums[wd][hour as usize] += c;
            }
        }
    }
    let mut out = [[0.0f64; 24]; 7];
    for wd in 0..7 {
        if days[wd] > 0 {
            for h in 0..24 {
                out[wd][h] = py_round(sums[wd][h] / (days[wd] as f64), 1);
            }
        }
    }
    out
}

fn run_measured(grid: &GridData, run: i64, daily: Option<&[[f64; 24]; 7]>) -> GridData {
    if run < DEMAND_RUN_DAYS {
        return grid.clone();
    }
    let mut out = grid.clone();
    out.thin = [false; 7];
    for wd in 0..7 {
        for h in 0..24 {
            out.customers[wd][h] = match daily {
                Some(d) => Some(d[wd][h]),
                None => Some(grid.customers[wd][h].unwrap_or(0.0)),
            };
        }
    }
    out
}

fn unmeasured(grid: &GridData, run: i64) -> Vec<Vec<i64>> {
    if run < DEMAND_RUN_DAYS {
        return vec![Vec::new(); 7];
    }
    let mut out = Vec::with_capacity(7);
    for wd in 0..7 {
        let mut set: BTreeSet<i64> = BTreeSet::new();
        if let Some(day) = grid.open.get(wd) {
            for &[start, end] in day {
                for hour in start.max(0)..end.min(24) {
                    if grid.customers[wd][hour as usize].is_none() {
                        set.insert(hour);
                    }
                }
            }
        }
        out.push(set.into_iter().collect());
    }
    out
}

fn full_need(grid: &GridData) -> HashMap<Option<String>, NeedEntry> {
    let mut out = HashMap::new();
    for role in &grid.roles {
        let count = grid
            .stations
            .iter()
            .filter(|s| s.role == role.key)
            .count() as i64;
        out.insert(
            role.key.clone(),
            NeedEntry {
                need: [[count; 24]; 7],
                basis: [["full"; 24]; 7],
                stations: None,
            },
        );
    }
    out
}

fn open_floor(
    need: &HashMap<Option<String>, NeedEntry>,
    grid: &GridData,
) -> HashMap<Option<String>, NeedEntry> {
    let mut stations: HashMap<Option<String>, i64> = HashMap::new();
    for s in &grid.stations {
        *stations.entry(s.role.clone()).or_insert(0) += 1;
    }
    let mut out = HashMap::new();
    for (skill, row) in need {
        let count = stations.get(skill).copied().unwrap_or(0);
        let mut cells = row.need;
        let mut basis = row.basis;
        for wd in 0..7 {
            if let Some(day) = grid.open.get(wd) {
                for &[start, end] in day {
                    for hour in start.max(0)..end.min(24) {
                        let h = hour as usize;
                        if count != 0 && basis[wd][h] == "none" {
                            cells[wd][h] = count;
                            basis[wd][h] = "open";
                        }
                    }
                }
            }
        }
        out.insert(
            skill.clone(),
            NeedEntry {
                need: cells,
                basis,
                stations: row.stations.clone(),
            },
        );
    }
    out
}

fn open_need(site: &PlannedSite) -> HashMap<Option<String>, NeedEntry> {
    if site.run >= DEMAND_RUN_DAYS {
        full_need(&site.grid)
    } else {
        open_floor(&site.need, &site.grid)
    }
}

fn station_layers(grid: &GridData, cover_posts: &[CoverPost]) -> HashMap<IdVal, usize> {
    let mut layers: HashMap<IdVal, usize> = HashMap::new();
    let mut seen: HashMap<RoleKeyTag, usize> = HashMap::new();
    for post in &grid.stations {
        let key = ("serve".to_string(), post.role.clone());
        let c = seen.entry(key).or_insert(0);
        layers.insert(post.id.clone(), *c);
        *c += 1;
    }
    for post in cover_posts {
        if let Some((kind, skill)) = cover_station(&post.slug) {
            let key = (kind.to_string(), Some(skill.to_string()));
            let c = seen.entry(key).or_insert(0);
            layers.insert(post.id.clone(), *c);
            *c += 1;
        }
    }
    layers
}

fn opens_first(site: &PlannedSite, business: &JsonValue) -> bool {
    let offered = site.grid.stations.iter().any(|s| s.skill.is_some())
        && site.grid.open.iter().any(|d| !d.is_empty());
    offered && (site.run < DEMAND_RUN_DAYS || !json_truthy(business.get("staff")))
}

fn open_is_full(site: &PlannedSite) -> bool {
    site.run >= DEMAND_RUN_DAYS
        && open_all_hours(&site.grid.open)
        && !station_layers(&site.grid, &site.cover_posts)
            .values()
            .any(|&v| v > 0)
}

#[derive(Clone, Debug)]
struct HeadcountEntry {
    kind: String,
    needed: i64,
    min: i64,
    max: i64,
    have: i64,
    spare: i64,
    hire: i64,
    hire_hours: i64,
    hire_hours_is_float: bool,
}

#[derive(Clone, Debug)]
struct ShortHoursRow {
    employee: IdVal,
    hours: f64,
    min: i64,
    planned: bool,
}

#[derive(Clone, Debug)]
struct ShortDaysRow {
    employee: IdVal,
    days: usize,
    want: usize,
    planned: bool,
}

#[derive(Clone, Debug)]
struct BenchRow {
    employee: IdVal,
    skill: Option<String>,
    skills: Vec<Option<String>>,
}

#[derive(Clone, Debug)]
struct FewerRow {
    employee: IdVal,
    name: Option<String>,
    now_f64: f64,
    now_json: JsonValue,
    hours: f64,
}

#[derive(Clone, Debug)]
struct WeekResult {
    need: HashMap<Option<String>, NeedEntry>,
    shifts: Vec<Shift>,
    headcount: HashMap<Option<String>, HeadcountEntry>,
    short_hours: Vec<ShortHoursRow>,
    short_days: Vec<ShortDaysRow>,
    placed: Vec<PlacedRow>,
    bench: Vec<BenchRow>,
    slack: (f64, f64, f64),
    weekly: f64,
    took: Vec<IdVal>,
    hire_weeks: HashMap<Option<String>, Vec<HireWeek>>,
    spare_ids: Vec<IdVal>,
    spare_skills: HashMap<IdVal, Vec<Option<String>>>,
    fewer: Vec<FewerRow>,
    snap_moved: bool,
}

type RoleCellCounts = HashMap<(Option<String>, String), HashMap<(usize, i64), i64>>;

fn layer_gaps(shifts: &[Shift]) -> HashMap<(Option<String>, String), Vec<i64>> {
    let mut lines: RoleCellCounts = HashMap::new();
    let mut worked: RoleCellCounts = HashMap::new();
    for s in shifts {
        let role = (s.skill.clone(), s.kind.clone());
        let l_map = lines.entry(role.clone()).or_default();
        let w_map = worked.entry(role).or_default();
        for hour in s.from..s.to {
            *l_map.entry((s.wd, hour)).or_insert(0) += 1;
            if s.employee.is_some() {
                *w_map.entry((s.wd, hour)).or_insert(0) += 1;
            }
        }
    }
    let mut out = HashMap::new();
    for (role, wanted) in lines {
        let max_c = wanted.values().copied().max().unwrap_or(0) as usize;
        let mut short = vec![0i64; max_c];
        let w_map = worked.get(&role);
        for (cell, count) in wanted {
            let done = w_map.and_then(|m| m.get(&cell).copied()).unwrap_or(0);
            for slot_val in short.iter_mut().take(count as usize).skip(done as usize) {
                *slot_val += 1;
            }
        }
        out.insert(role, short);
    }
    out
}

fn no_layer_lost(
    week: &HashMap<(Option<String>, String), Vec<i64>>,
    plain: &HashMap<(Option<String>, String), Vec<i64>>,
) -> bool {
    let mut roles: HashSet<&(Option<String>, String)> = week.keys().collect();
    roles.extend(plain.keys());
    for role in roles {
        let mine = week.get(role).map(|v| v.as_slice()).unwrap_or(&[]);
        let theirs = plain.get(role).map(|v| v.as_slice()).unwrap_or(&[]);
        let width = mine.len().max(theirs.len());
        for i in 0..width {
            let a = mine.get(i).copied().unwrap_or(0);
            let b = theirs.get(i).copied().unwrap_or(0);
            if a != b {
                if a > b {
                    return false;
                }
                break;
            }
        }
    }
    true
}

fn lift_layers(
    shifts: &mut [Shift],
    pool: &[&Person],
    state: &mut HashMap<IdVal, WeekState>,
    layers: &HashMap<IdVal, usize>,
) -> usize {
    let by_id: HashMap<IdVal, &Person> = pool.iter().map(|&p| (p.id.clone(), p)).collect();
    let layer_of = |s: &Shift| layers.get(&s.station).copied().unwrap_or(0);
    let mut hole_indices: Vec<usize> = shifts
        .iter()
        .enumerate()
        .filter(|(_, s)| s.employee.is_none())
        .map(|(i, _)| i)
        .collect();
    hole_indices.sort_by(|&a, &b| {
        layer_of(&shifts[a])
            .cmp(&layer_of(&shifts[b]))
            .then_with(|| cmp_shift_order(&shifts[a], &shifts[b], HireOrder::Clock))
    });
    let mut moved = 0usize;
    for hole_idx in hole_indices {
        if shifts[hole_idx].employee.is_some() {
            continue;
        }
        let level = layer_of(&shifts[hole_idx]);
        let hole_skill = shifts[hole_idx].skill.clone();
        let hole_kind = shifts[hole_idx].kind.clone();
        let hole_slot = shifts[hole_idx].as_slot();

        let mut shapes: HashMap<SlotShape, Vec<usize>> = HashMap::new();
        for (i, s) in shifts.iter().enumerate() {
            if let Some(ref emp) = s.employee
                && by_id.contains_key(emp)
                && s.skill == hole_skill
                && s.kind == hole_kind
            {
                shapes.entry(s.shape()).or_default().push(i);
            }
        }
        let mut tops: Vec<usize> = shapes
            .values()
            .filter_map(|rows| {
                let mut best: Option<usize> = None;
                for &i in rows {
                    let better = match best {
                        None => true,
                        Some(bi) => {
                            let c = layer_of(&shifts[i])
                                .cmp(&layer_of(&shifts[bi]))
                                .then_with(|| {
                                    cmp_shift_order(&shifts[i], &shifts[bi], HireOrder::Clock)
                                });
                            c == Ordering::Greater
                        }
                    };
                    if better {
                        best = Some(i);
                    }
                }
                best
            })
            .collect();
        tops.sort_by(|&a, &b| {
            layer_of(&shifts[b])
                .cmp(&layer_of(&shifts[a]))
                .then_with(|| cmp_shift_order(&shifts[a], &shifts[b], HireOrder::Clock))
        });
        for top_idx in tops {
            if layer_of(&shifts[top_idx]) <= level {
                break;
            }
            let top_shape = shifts[top_idx].shape();
            let mut candidates = shapes[&top_shape].clone();
            candidates.sort_by(|&a, &b| {
                layer_of(&shifts[b])
                    .cmp(&layer_of(&shifts[a]))
                    .then_with(|| cmp_shift_order(&shifts[a], &shifts[b], HireOrder::Clock))
            });
            let mut done = false;
            for given_idx in candidates {
                let pid = shifts[given_idx].employee.clone().unwrap();
                let person = by_id[&pid];
                let week = &state[&pid];
                let trial = week_without(week, &shifts[given_idx]);
                if !(may_take(person, &hole_slot)
                    && has_room(person, &trial, &hole_slot)
                    && keeps_floors(person, week, &trial, &shifts[hole_idx]))
                {
                    continue;
                }
                week_off(given_idx, person, state, shifts);
                take_over(&mut shifts[hole_idx], person, state);
                if given_idx != top_idx {
                    let other_id = shifts[top_idx].employee.clone().unwrap();
                    let other = by_id[&other_id];
                    week_off(top_idx, other, state, shifts);
                    take_over(&mut shifts[given_idx], other, state);
                }
                moved += 1;
                done = true;
                break;
            }
            if done {
                break;
            }
        }
    }
    moved
}

struct PlaceWeekOpts<'a> {
    groups: Option<&'a HashMap<IdVal, HashSet<String>>>,
    current: &'a [CurrentShift],
    hires: bool,
    fixed: &'a [CurrentShift],
    keep: bool,
    layered: bool,
}

fn week_rank(week: &WeekResult) -> (i64, i64, usize, usize) {
    let total_hire: i64 = week.headcount.values().map(|e| e.hire).sum();
    let uncovered: i64 = week
        .shifts
        .iter()
        .filter(|s| s.employee.is_none())
        .map(|s| s.to - s.from)
        .sum();
    (
        total_hire,
        uncovered,
        week.short_hours.len() + week.short_days.len(),
        week.shifts.len(),
    )
}

fn blackout_cuts(week: &WeekResult, pool: &[&Person]) -> HashMap<Option<String>, HashSet<i64>> {
    let open_roles: HashSet<(Option<String>, String)> = week
        .shifts
        .iter()
        .filter(|s| s.employee.is_none())
        .map(|s| (s.skill.clone(), s.kind.clone()))
        .collect();
    if open_roles.is_empty() {
        return HashMap::new();
    }
    let mut cuts: HashMap<Option<String>, HashSet<i64>> = HashMap::new();
    for person in pool {
        if person.blackouts.is_empty() {
            continue;
        }
        let matching_skills: HashSet<Option<String>> = open_roles
            .iter()
            .filter(|(sk, kind)| usable(person, sk.as_deref(), kind))
            .map(|(sk, _)| sk.clone())
            .collect();
        for skill in matching_skills {
            let entry = cuts.entry(skill).or_default();
            for &(low, high) in &person.blackouts {
                entry.insert(low);
                entry.insert(high);
            }
        }
    }
    let mut useful: HashMap<Option<String>, HashSet<i64>> = HashMap::new();
    for shift in &week.shifts {
        if let Some(points) = cuts.get_mut(&shift.skill) {
            let inside: Vec<i64> = points
                .iter()
                .copied()
                .filter(|&p| shift.from < p && p < shift.to)
                .collect();
            if !inside.is_empty() {
                for p in &inside {
                    points.remove(p);
                }
                useful.entry(shift.skill.clone()).or_default().extend(inside);
            }
        }
    }
    useful
}

#[allow(clippy::too_many_arguments)]
fn place_week(
    grid: &GridData,
    need: &HashMap<Option<String>, NeedEntry>,
    slots_open: &[Vec<[i64; 2]>],
    cover_posts: &[CoverPost],
    pool: &[&Person],
    people: &HashMap<IdVal, Person>,
    business_key: &str,
    bench: &[IdVal],
    state: &mut HashMap<IdVal, WeekState>,
    opts: &PlaceWeekOpts<'_>,
) -> WeekResult {
    let kept = state.clone();
    let week = place_cut_week(
        grid,
        need,
        slots_open,
        cover_posts,
        pool,
        people,
        business_key,
        bench,
        state,
        opts,
        None,
        true,
    );
    let cuts = blackout_cuts(&week, pool);
    if cuts.is_empty() {
        return week;
    }
    let mut best: Option<(WeekResult, HashMap<IdVal, WeekState>)> = None;
    for snap in [true, false] {
        let mut trial = kept.clone();
        let other = place_cut_week(
            grid,
            need,
            slots_open,
            cover_posts,
            pool,
            people,
            business_key,
            bench,
            &mut trial,
            opts,
            Some(&cuts),
            snap,
        );
        let moved = other.snap_moved;
        let cur_best = best.as_ref().map(|(w, _)| w).unwrap_or(&week);
        if week_rank(&other) < week_rank(cur_best) {
            best = Some((other, trial));
        }
        if !moved {
            break;
        }
    }
    if let Some((best_week, best_state)) = best {
        *state = best_state;
        return best_week;
    }
    week
}

struct CutWeekCtx<'a> {
    grid: &'a GridData,
    need: &'a HashMap<Option<String>, NeedEntry>,
    slots_open: &'a [Vec<[i64; 2]>],
    cover_posts: &'a [CoverPost],
    pool: &'a [&'a Person],
    people: &'a HashMap<IdVal, Person>,
    business_key: &'a str,
    bench: &'a [IdVal],
    groups: HashMap<IdVal, HashSet<String>>,
    current: &'a [CurrentShift],
    hires: bool,
    fixed: &'a [CurrentShift],
    cuts: Option<&'a HashMap<Option<String>, HashSet<i64>>>,
    snap: bool,
    keep: bool,
    layers: Option<HashMap<IdVal, usize>>,
    snap_moved: bool,
    open_hours: [u32; 7],
    wanted: HashMap<Option<String>, BTreeMap<usize, [u32; 7]>>,
    slack: (f64, f64, f64),
    slots: Vec<Slot>,
    cover_slots: Vec<Slot>,
    headcount: HashMap<Option<String>, HeadcountEntry>,
    before: HashMap<IdVal, (f64, usize)>,
    roles_here: Vec<(Option<String>, String)>,
    flex: HashMap<IdVal, usize>,
    now: HashMap<IdVal, NowWeek>,
    protected: Vec<&'a Person>,
    fixed_people: HashSet<IdVal>,
    role_keys: HashMap<IdVal, RoleKeyTag>,
    by_id: HashMap<IdVal, &'a Person>,
    start: Option<HashMap<IdVal, WeekState>>,
    keys: HashSet<IdVal>,
    shifts: Vec<Shift>,
    hire_weeks: HashMap<Option<String>, Vec<HireWeek>>,
}

fn week_cut_piece(
    cuts: Option<&HashMap<Option<String>, HashSet<i64>>>,
    snap: bool,
    snap_moved: &mut bool,
    start: i64,
    end: i64,
    skill: &Option<String>,
) -> Vec<(i64, i64)> {
    let points = cuts.and_then(|c| c.get(skill));
    let pieces = cut_at(start, end, points, snap);
    if points.is_some() && snap && !*snap_moved {
        *snap_moved = pieces != cut_at(start, end, points, false);
    }
    pieces
}

#[allow(clippy::too_many_arguments)]
fn place_cut_week(
    grid: &GridData,
    need: &HashMap<Option<String>, NeedEntry>,
    slots_open: &[Vec<[i64; 2]>],
    cover_posts: &[CoverPost],
    pool: &[&Person],
    people: &HashMap<IdVal, Person>,
    business_key: &str,
    bench: &[IdVal],
    state: &mut HashMap<IdVal, WeekState>,
    opts: &PlaceWeekOpts<'_>,
    cuts: Option<&HashMap<Option<String>, HashSet<i64>>>,
    snap: bool,
) -> WeekResult {
    let mut ctx = CutWeekCtx {
        grid,
        need,
        slots_open,
        cover_posts,
        pool,
        people,
        business_key,
        bench,
        groups: opts.groups.cloned().unwrap_or_default(),
        current: opts.current,
        hires: opts.hires,
        fixed: opts.fixed,
        cuts,
        snap,
        keep: opts.keep,
        layers: if opts.layered {
            Some(station_layers(grid, cover_posts))
        } else {
            None
        },
        snap_moved: false,
        open_hours: [0u32; 7],
        wanted: HashMap::new(),
        slack: (0.0, 0.0, 0.0),
        slots: Vec::new(),
        cover_slots: Vec::new(),
        headcount: HashMap::new(),
        before: HashMap::new(),
        roles_here: Vec::new(),
        flex: HashMap::new(),
        now: HashMap::new(),
        protected: Vec::new(),
        fixed_people: HashSet::new(),
        role_keys: HashMap::new(),
        by_id: HashMap::new(),
        start: None,
        keys: HashSet::new(),
        shifts: Vec::new(),
        hire_weeks: HashMap::new(),
    };
    let mut uids = UidGen::new();
    week_a_cover(&mut ctx);
    week_b_cut(&mut ctx);
    week_f_cover_slots(&mut ctx);
    week_c_headcount(&mut ctx);
    week_d_place(&mut ctx, state, &mut uids);
    week_e_residue(ctx, state)
}

fn week_a_cover(ctx: &mut CutWeekCtx<'_>) {
    let mut open_hours = [0u32; 7];
    for (wd, open_day) in open_hours.iter_mut().enumerate() {
        if let Some(day) = ctx.slots_open.get(wd) {
            for &[start, end] in day {
                *open_day |= range_mask(start, end);
            }
        }
    }
    let mut wanted: HashMap<Option<String>, BTreeMap<usize, [u32; 7]>> = HashMap::new();
    let mut role_wages: HashMap<Option<String>, f64> = HashMap::new();
    let sp = site_pool(ctx.people, ctx.business_key, ctx.bench);
    for role in &ctx.grid.roles {
        let posts_count = ctx
            .grid
            .stations
            .iter()
            .filter(|s| s.role == role.key)
            .count();
        role_wages.insert(role.key.clone(), role_wage(&sp, role.skill.as_deref()));
        let entry = &ctx.need[&role.key];
        let by_idx = match &entry.stations {
            Some(st) if !st.is_empty() => st.clone(),
            _ => cover_runs(&entry.need, posts_count, &open_hours),
        };
        wanted.insert(role.key.clone(), by_idx);
    }
    let required: i64 = wanted
        .values()
        .flat_map(|by_idx| by_idx.values())
        .flat_map(|days| days.iter())
        .map(|&m| m.count_ones() as i64)
        .sum();
    let budget = (required as f64) * SLACK_SHARE;
    let (slack_hours, slack_cost) =
        bridge_troughs(&mut wanted, &role_wages, budget, ctx.slots_open);
    ctx.open_hours = open_hours;
    ctx.wanted = wanted;
    ctx.slack = (slack_hours, slack_cost, budget);
}

fn week_b_cut(ctx: &mut CutWeekCtx<'_>) {
    let mut slots = Vec::new();
    for role in &ctx.grid.roles {
        let posts: Vec<&GridStation> = ctx
            .grid
            .stations
            .iter()
            .filter(|s| s.role == role.key)
            .collect();
        if let Some(by_idx) = ctx.wanted.get(&role.key) {
            for (&index, days) in by_idx {
                let post = posts[index];
                for (wd, &day_mask) in days.iter().enumerate() {
                    for (start, end) in runs_from_mask(day_mask) {
                        for (cut_start, cut_end) in week_cut_piece(
                            ctx.cuts,
                            ctx.snap,
                            &mut ctx.snap_moved,
                            start,
                            end,
                            &role.skill,
                        ) {
                            slots.push(Slot {
                                wd,
                                station: post.id.clone(),
                                skill: role.skill.clone(),
                                from: cut_start,
                                to: cut_end,
                                kind: "serve".to_string(),
                            });
                        }
                    }
                }
            }
        }
    }
    ctx.slots = slots;
}

fn week_f_cover_slots(ctx: &mut CutWeekCtx<'_>) {
    let mut cover_slots = Vec::new();
    for post in ctx.cover_posts {
        let Some((kind, skill)) = cover_station(&post.slug) else {
            continue;
        };
        let sk_opt = Some(skill.to_string());
        for wd in 0..7 {
            for (start, end) in runs_from_mask(ctx.open_hours[wd]) {
                for (cut_start, cut_end) in week_cut_piece(
                    ctx.cuts,
                    ctx.snap,
                    &mut ctx.snap_moved,
                    start,
                    end,
                    &sk_opt,
                ) {
                    cover_slots.push(Slot {
                        wd,
                        station: post.id.clone(),
                        skill: sk_opt.clone(),
                        from: cut_start,
                        to: cut_end,
                        kind: kind.to_string(),
                    });
                }
            }
        }
    }
    ctx.cover_slots = cover_slots;
}

fn week_c_headcount(ctx: &mut CutWeekCtx<'_>) {
    let mut headcount: HashMap<Option<String>, HeadcountEntry> = HashMap::new();
    for slot in ctx.slots.iter().chain(ctx.cover_slots.iter()) {
        let entry = headcount
            .entry(slot.skill.clone())
            .or_insert_with(|| HeadcountEntry {
                kind: slot.kind.clone(),
                needed: 0,
                min: 0,
                max: 0,
                have: 0,
                spare: 0,
                hire: 0,
                hire_hours: 0,
                hire_hours_is_float: false,
            });
        entry.needed += slot.to - slot.from;
    }
    for entry in headcount.values_mut() {
        entry.min = ceil_div(entry.needed, FULL_TIME.1);
        entry.max = entry.needed / FULL_TIME.0;
    }
    ctx.headcount = headcount;
}

fn week_d_who(
    ctx: &CutWeekCtx<'_>,
    shifts: &[Shift],
    hire_weeks: &HashMap<Option<String>, Vec<HireWeek>>,
) -> (HashSet<IdVal>, HashSet<IdVal>, usize) {
    let mut here_ids: HashSet<IdVal> = shifts
        .iter()
        .filter(|s| s.employee.is_some() && !s.from_bench)
        .map(|s| s.employee.clone().unwrap())
        .collect();
    for f in ctx.fixed {
        if let Some(ref emp) = f.employee {
            here_ids.insert(emp.clone());
        }
    }
    let bench_ids: HashSet<IdVal> = shifts
        .iter()
        .filter(|s| s.from_bench)
        .filter_map(|s| s.employee.clone())
        .collect();
    let hired: usize = hire_weeks.values().map(|v| v.len()).sum();
    (here_ids, bench_ids, hired)
}

fn week_d_fill(
    ctx: &CutWeekCtx<'_>,
    held: &[CurrentShift],
    state: &mut HashMap<IdVal, WeekState>,
    uids: &mut UidGen,
) -> (Vec<Shift>, HashMap<Option<String>, Vec<HireWeek>>) {
    let mut pins: Vec<Shift> = Vec::new();
    let mut kept: Vec<IdVal> = Vec::new();
    let mut allowed: HashMap<SlotShape, Vec<&Person>> = HashMap::new();
    let all_slots: Vec<Slot> = ctx
        .slots
        .iter()
        .chain(ctx.cover_slots.iter())
        .cloned()
        .collect();
    if !held.is_empty() {
        pins = hold_rows(
            held,
            &all_slots,
            &ctx.role_keys,
            &ctx.by_id,
            ctx.start.as_ref(),
            &[],
            uids,
        );
    }
    let (mut shifts, mut here) = loop {
        let mut here = HereCtx {
            groups: ctx.groups.clone(),
            rostered: HashSet::new(),
            flex: ctx.flex.clone(),
        };
        let mut shifts = fill_week(
            &ctx.slots,
            &ctx.cover_slots,
            ctx.pool,
            state,
            &mut here,
            &pins,
            &mut allowed,
            ctx.layers.as_ref(),
            uids,
        );
        repair_week(
            &mut shifts,
            ctx.pool,
            state,
            &here.rostered,
            &ctx.before,
            None,
            uids,
        );
        if let Some(ref layers) = ctx.layers {
            lift_layers(&mut shifts, ctx.pool, state, layers);
        }
        let worse: Vec<IdVal> = ctx
            .protected
            .iter()
            .filter(|p| {
                !kept.contains(&p.id)
                    && worse_off(p, &state[&p.id], ctx.before[&p.id], &ctx.now[&p.id])
            })
            .map(|p| p.id.clone())
            .collect();
        if worse.is_empty() {
            break (shifts, here);
        }
        if let Some(ref st) = ctx.start {
            for (pid, entry) in st {
                state.insert(pid.clone(), entry.clone());
            }
        }
        kept.extend(worse);
        let role_of: HashMap<&IdVal, Option<String>> = ctx
            .grid
            .stations
            .iter()
            .map(|s| (&s.id, s.role.clone()))
            .collect();
        let mut staffed_roles: HashSet<Option<String>> = ctx
            .slots
            .iter()
            .map(|slot| role_of.get(&slot.station).cloned().flatten())
            .collect();
        for pid in &kept {
            if ctx.fixed_people.contains(pid) {
                for row in &ctx.now[pid].rows {
                    if let Some(r) = role_of.get(&row.station) {
                        staffed_roles.insert(r.clone());
                    }
                }
            }
        }
        let mut stations_ok: HashMap<IdVal, (Option<String>, String)> = HashMap::new();
        for s in &ctx.grid.stations {
            if staffed_roles.contains(&s.role) {
                stations_ok.insert(s.id.clone(), (s.skill.clone(), "serve".to_string()));
            }
        }
        for slot in &ctx.cover_slots {
            stations_ok.insert(slot.station.clone(), (slot.skill.clone(), slot.kind.clone()));
        }
        pins = pin_weeks(
            &kept,
            &ctx.now,
            &stations_ok,
            &ctx.open_hours,
            &ctx.by_id,
            ctx.start.as_ref(),
            uids,
        );
        if !held.is_empty() {
            let kept_set: HashSet<&IdVal> = kept.iter().collect();
            let rem_held: Vec<CurrentShift> = held
                .iter()
                .filter(|r| r.employee.as_ref().is_none_or(|e| !kept_set.contains(e)))
                .cloned()
                .collect();
            let extra = hold_rows(
                &rem_held,
                &all_slots,
                &ctx.role_keys,
                &ctx.by_id,
                ctx.start.as_ref(),
                &pins,
                uids,
            );
            pins.extend(extra);
        }
    };

    let mut hire_weeks = HashMap::new();
    if ctx.hires && shifts.iter().any(|s| s.employee.is_none()) {
        let (new_shifts, hw) = place_hires(shifts, ctx.pool, state, &mut here, &ctx.before, uids);
        shifts = new_shifts;
        hire_weeks = hw;
    }
    shifts.extend(pins);
    (shifts, hire_weeks)
}

fn week_d_place(
    ctx: &mut CutWeekCtx<'_>,
    state: &mut HashMap<IdVal, WeekState>,
    uids: &mut UidGen,
) {
    ctx.before = ctx
        .pool
        .iter()
        .map(|p| (p.id.clone(), (state[&p.id].hours, state[&p.id].day_count())))
        .collect();
    for row in ctx.fixed {
        if let Some(ref emp) = row.employee
            && let Some(entry) = state.get_mut(emp)
        {
            entry.hours += (row.to - row.from) as f64;
            entry.busy[row.wd] |= range_mask(row.from, row.to);
            entry.add_day(row.wd);
            entry.stations.insert((row.station.clone(), row.wd));
        }
    }
    let mut roles_here: Vec<(Option<String>, String)> = Vec::new();
    let mut seen_roles: HashSet<(Option<String>, String)> = HashSet::new();
    for role in &ctx.grid.roles {
        let pair = (role.skill.clone(), "serve".to_string());
        if seen_roles.insert(pair.clone()) {
            roles_here.push(pair);
        }
    }
    for post in ctx.cover_posts {
        if let Some((kind, skill)) = cover_station(&post.slug) {
            roles_here.push((Some(skill.to_string()), kind.to_string()));
        }
    }
    ctx.flex = ctx
        .pool
        .iter()
        .map(|p| {
            let cnt = roles_here
                .iter()
                .filter(|(sk, kind)| usable(p, sk.as_deref(), kind))
                .count();
            (p.id.clone(), cnt)
        })
        .collect();
    ctx.roles_here = roles_here;

    let mut owned: HashSet<IdVal> = ctx.grid.stations.iter().map(|s| s.id.clone()).collect();
    for post in ctx.cover_posts {
        owned.insert(post.id.clone());
    }
    let mut combined: Vec<CurrentShift> = ctx
        .current
        .iter()
        .filter(|r| owned.contains(&r.station))
        .cloned()
        .collect();
    combined.extend(ctx.fixed.iter().cloned());
    ctx.now = weeks_now(&combined, ctx.pool);

    let planned_roles: HashSet<(Option<String>, String)> = ctx
        .slots
        .iter()
        .chain(ctx.cover_slots.iter())
        .map(|s| (s.skill.clone(), s.kind.clone()))
        .collect();
    ctx.fixed_people = ctx
        .fixed
        .iter()
        .filter_map(|r| r.employee.clone())
        .collect();
    ctx.protected = ctx
        .pool
        .iter()
        .copied()
        .filter(|p| {
            ctx.now.contains_key(&p.id)
                && (p.band.is_some() || p.days.is_some())
                && (ctx.fixed_people.contains(&p.id)
                    || planned_roles
                        .iter()
                        .any(|(sk, kind)| usable(p, sk.as_deref(), kind)))
        })
        .collect();

    let standing: Vec<CurrentShift> = if ctx.keep && ctx.hires {
        ctx.current
            .iter()
            .filter(|row| {
                owned.contains(&row.station)
                    && row.employee.as_ref().is_some_and(|e| ctx.now.contains_key(e))
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    let mut role_keys: HashMap<IdVal, RoleKeyTag> = ctx
        .grid
        .stations
        .iter()
        .map(|s| (s.id.clone(), ("serve".to_string(), s.role.clone())))
        .collect();
    for post in ctx.cover_posts {
        if let Some((kind, skill)) = cover_station(&post.slug) {
            role_keys.insert(post.id.clone(), (kind.to_string(), Some(skill.to_string())));
        }
    }
    ctx.role_keys = role_keys;
    ctx.by_id = ctx.pool.iter().map(|&p| (p.id.clone(), p)).collect();
    ctx.start = if !ctx.protected.is_empty() || !standing.is_empty() {
        Some(
            ctx.before
                .keys()
                .map(|pid| (pid.clone(), state[pid].clone()))
                .collect(),
        )
    } else {
        None
    };
    ctx.keys = state.keys().cloned().collect();

    let (mut shifts, mut hire_weeks) = week_d_fill(ctx, &[], state, uids);
    let (dropped, missing) = if !standing.is_empty() {
        waiting_drops(&shifts, &standing, &ctx.role_keys)
    } else {
        (Vec::new(), 0)
    };
    if !dropped.is_empty() {
        let start_ref = ctx.start.as_ref().unwrap();
        let snap_state = |st: &HashMap<IdVal, WeekState>| -> HashMap<IdVal, WeekState> {
            st.iter()
                .filter(|(pid, _)| start_ref.contains_key(*pid) || !ctx.keys.contains(*pid))
                .map(|(pid, entry)| (pid.clone(), entry.clone()))
                .collect()
        };
        let plain = (shifts.clone(), hire_weeks.clone(), snap_state(state));
        let (here_ids, bench_ids, hired) = week_d_who(ctx, &shifts, &hire_weeks);
        let short_roles: HashSet<Option<RoleKeyTag>> = dropped
            .iter()
            .map(|r| ctx.role_keys.get(&r.station).cloned())
            .collect();
        let try0: Vec<CurrentShift> = standing
            .iter()
            .filter(|r| {
                r.employee.as_ref().is_some_and(|e| here_ids.contains(e))
                    && short_roles.contains(&ctx.role_keys.get(&r.station).cloned())
            })
            .cloned()
            .collect();
        let try1: Vec<CurrentShift> = dropped
            .iter()
            .filter(|r| r.employee.as_ref().is_some_and(|e| here_ids.contains(e)))
            .cloned()
            .collect();
        let tries = [try0, try1];
        type WeekDSnap = (
            Vec<Shift>,
            HashMap<Option<String>, Vec<HireWeek>>,
            HashMap<IdVal, WeekState>,
        );
        let mut kept: Option<WeekDSnap> = None;
        let gaps = ctx.layers.as_ref().map(|_| layer_gaps(&shifts));
        for (index, held) in tries.iter().enumerate() {
            if held.is_empty() || (index > 0 && held == &tries[0]) {
                continue;
            }
            for (pid, entry) in start_ref {
                state.insert(pid.clone(), entry.clone());
            }
            let extra_keys: Vec<IdVal> = state
                .keys()
                .filter(|pid| !ctx.keys.contains(*pid))
                .cloned()
                .collect();
            for pid in extra_keys {
                state.remove(&pid);
            }
            let (cand_shifts, cand_hw) = week_d_fill(ctx, held, state, uids);
            let (now_here, now_bench, now_hired) = week_d_who(ctx, &cand_shifts, &cand_hw);
            let short = waiting_drops(&cand_shifts, &standing, &ctx.role_keys).1;
            if now_here.is_subset(&here_ids)
                && now_bench == bench_ids
                && now_hired <= hired
                && short < missing
                && gaps
                    .as_ref()
                    .is_none_or(|g| no_layer_lost(&layer_gaps(&cand_shifts), g))
            {
                kept = Some((cand_shifts, cand_hw, snap_state(state)));
                break;
            }
        }
        let chosen = kept.unwrap_or(plain);
        let extra_keys: Vec<IdVal> = state
            .keys()
            .filter(|pid| !ctx.keys.contains(*pid))
            .cloned()
            .collect();
        for pid in extra_keys {
            state.remove(&pid);
        }
        for (pid, entry) in chosen.2 {
            state.insert(pid, entry);
        }
        shifts = chosen.0;
        hire_weeks = chosen.1;
    }

    shifts.sort_by(|a, b| {
        a.wd.cmp(&b.wd)
            .then_with(|| a.from.cmp(&b.from))
            .then_with(|| a.to.cmp(&b.to))
            .then_with(|| a.station.py_str().cmp(&b.station.py_str()))
            .then_with(|| opt_id_py_str(&a.employee).cmp(&opt_id_py_str(&b.employee)))
    });
    ctx.shifts = shifts;
    ctx.hire_weeks = hire_weeks;
}

fn week_e_residue(mut ctx: CutWeekCtx<'_>, state: &HashMap<IdVal, WeekState>) -> WeekResult {
    let mut worked: HashSet<IdVal> = ctx
        .shifts
        .iter()
        .filter_map(|s| s.employee.clone())
        .collect();
    for f in ctx.fixed {
        if let Some(ref emp) = f.employee {
            worked.insert(emp.clone());
        }
    }
    let mine_now: HashSet<IdVal> = ctx
        .pool
        .iter()
        .filter(|p| p.addr.is_some() || worked.contains(&p.id))
        .map(|p| p.id.clone())
        .collect();

    for (skill, entry) in &mut ctx.headcount {
        entry.have = ctx
            .pool
            .iter()
            .filter(|p| mine_now.contains(&p.id) && usable(p, skill.as_deref(), &entry.kind))
            .count() as i64;
        entry.hire = (entry.min - entry.have).max(0);
        entry.spare = ctx
            .pool
            .iter()
            .filter(|p| {
                mine_now.contains(&p.id)
                    && usable(p, skill.as_deref(), &entry.kind)
                    && !worked.contains(&p.id)
            })
            .count() as i64;
    }

    for skill in in_order_opt_strings(ctx.hire_weeks.keys()) {
        if let Some(entry) = ctx.headcount.get_mut(&skill) {
            entry.hire = entry.hire.max(ctx.hire_weeks[&skill].len() as i64);
        }
    }
    let hc_skills = in_order_opt_strings(ctx.headcount.keys());
    for skill in &hc_skills {
        let target = ctx.headcount[skill].hire;
        let weeks = ctx.hire_weeks.entry(skill.clone()).or_default();
        while (weeks.len() as i64) < target {
            weeks.push(HireWeek {
                hours: 0,
                padded: true,
                slots: Vec::new(),
            });
        }
    }

    let spare_set: HashSet<IdVal> = ctx
        .pool
        .iter()
        .filter(|p| {
            p.addr.is_some()
                && !worked.contains(&p.id)
                && ctx
                    .headcount
                    .iter()
                    .any(|(sk, e)| usable(p, sk.as_deref(), &e.kind))
        })
        .map(|p| p.id.clone())
        .collect();
    let spare_ids = in_order_ids(spare_set.iter());
    let mut spare_skills: HashMap<IdVal, Vec<Option<String>>> = HashMap::new();
    for pid in &spare_ids {
        let p = ctx.by_id[pid];
        let sks: Vec<Option<String>> = hc_skills
            .iter()
            .filter(|sk| usable(p, sk.as_deref(), &ctx.headcount[*sk].kind))
            .cloned()
            .collect();
        spare_skills.insert(pid.clone(), sks);
    }

    for (skill, entry) in &mut ctx.headcount {
        if let Some(weeks) = ctx.hire_weeks.get(skill) {
            entry.hire_hours = weeks.iter().map(|w| w.hours).sum();
            entry.hire_hours_is_float = weeks.iter().any(|w| w.padded);
        } else {
            entry.hire_hours = 0;
            entry.hire_hours_is_float = false;
        }
    }

    let mut short_hours: Vec<ShortHoursRow> = Vec::new();
    let mut short_days: Vec<ShortDaysRow> = Vec::new();
    for &person in ctx.pool {
        if !mine_now.contains(&person.id) {
            continue;
        }
        let mine = &state[&person.id];
        let hours_here = mine.hours - ctx.before[&person.id].0;
        let mut wd_mask = 0u8;
        for r in &ctx.shifts {
            if r.employee.as_ref() == Some(&person.id) {
                wd_mask |= 1u8 << r.wd;
            }
        }
        for r in ctx.fixed {
            if r.employee.as_ref() == Some(&person.id) {
                wd_mask |= 1u8 << r.wd;
            }
        }
        let days_here = wd_mask.count_ones() as usize;
        let planned = ctx
            .headcount
            .iter()
            .any(|(sk, e)| usable(person, sk.as_deref(), &e.kind));
        if let Some((lo, _)) = person.band
            && hours_here < lo as f64
        {
            short_hours.push(ShortHoursRow {
                employee: person.id.clone(),
                hours: hours_here,
                min: lo,
                planned,
            });
        }
        if let Some(want) = person.days
            && days_here < want
        {
            short_days.push(ShortDaysRow {
                employee: person.id.clone(),
                days: days_here,
                want,
                planned,
            });
        }
    }
    short_hours.sort_by(|a, b| {
        cmp_f64(a.hours - a.min as f64, b.hours - b.min as f64)
            .then_with(|| a.employee.py_str().cmp(&b.employee.py_str()))
    });
    short_days.sort_by(|a, b| {
        (a.days as isize - a.want as isize)
            .cmp(&(b.days as isize - b.want as isize))
            .then_with(|| a.employee.py_str().cmp(&b.employee.py_str()))
    });

    let mut fewer: Vec<FewerRow> = Vec::new();
    for &person in ctx.pool {
        if person.addr.is_some() && worked.contains(&person.id) {
            let h = state[&person.id].hours - ctx.before[&person.id].0;
            if h > 0.0 && h < person.now {
                fewer.push(FewerRow {
                    employee: person.id.clone(),
                    name: person.name.clone(),
                    now_f64: person.now,
                    now_json: person.now_json.clone(),
                    hours: h,
                });
            }
        }
    }
    fewer.sort_by(|a, b| {
        cmp_f64(a.hours - a.now_f64, b.hours - b.now_f64)
            .then_with(|| a.employee.py_str().cmp(&b.employee.py_str()))
    });

    let wage_of: HashMap<&IdVal, f64> = ctx.pool.iter().map(|p| (&p.id, p.wage)).collect();
    let weekly: f64 = py_sum_f64(ctx.shifts.iter().filter_map(|s| {
        s.employee
            .as_ref()
            .map(|emp| (s.hours as f64) * wage_of.get(emp).copied().unwrap_or(0.0))
    }));

    let mut bench_rows: Vec<BenchRow> = Vec::new();
    let mut took: Vec<IdVal> = Vec::new();
    for pid in ctx.bench {
        if !worked.contains(pid) {
            continue;
        }
        took.push(pid.clone());
        let person = &ctx.people[pid];
        let usable_set: HashSet<Option<String>> = ctx
            .roles_here
            .iter()
            .filter(|(sk, kind)| usable(person, sk.as_deref(), kind))
            .map(|(sk, _)| sk.clone())
            .collect();
        let usable_list = in_order_opt_strings(usable_set.iter());
        let primary = usable_list
            .first()
            .cloned()
            .flatten()
            .or_else(|| first_skill(person));
        bench_rows.push(BenchRow {
            employee: pid.clone(),
            skill: primary,
            skills: usable_list,
        });
    }

    let placed = demand_driven(&ctx.shifts, ctx.pool);
    WeekResult {
        need: ctx.need.clone(),
        shifts: ctx.shifts,
        headcount: ctx.headcount,
        short_hours,
        short_days,
        placed,
        bench: bench_rows,
        slack: ctx.slack,
        weekly,
        took,
        hire_weeks: ctx.hire_weeks,
        spare_ids,
        spare_skills,
        fewer,
        snap_moved: ctx.snap_moved,
    }
}

fn add_people(
    week: &WeekResult,
    people: &HashMap<IdVal, Person>,
    names: &Names,
    person_index: Option<&HashMap<IdVal, usize>>,
) -> JsonValue {
    let mut assign: Vec<JsonValue> = Vec::new();
    for row in &week.bench {
        let mut m = Map::new();
        m.insert("id".to_string(), row.employee.to_json());
        m.insert(
            "name".to_string(),
            people
                .get(&row.employee)
                .and_then(|p| p.name.clone())
                .map(js)
                .unwrap_or(JsonValue::Null),
        );
        m.insert(
            "skill".to_string(),
            row.skill.clone().map(js).unwrap_or(JsonValue::Null),
        );
        m.insert("role".to_string(), label_opt(names, row.skill.as_deref()));
        if let Some(pidx) = person_index {
            m.insert("p".to_string(), ji(pidx[&row.employee] as i64));
        }
        assign.push(JsonValue::Object(m));
    }
    let mut hire: Vec<JsonValue> = Vec::new();
    let mut hire_sum = 0i64;
    for skill in in_order_opt_strings(week.headcount.keys()) {
        let count = week.headcount[&skill].hire;
        if count != 0 {
            hire_sum += count;
            let mut m = Map::new();
            m.insert(
                "skill".to_string(),
                skill.clone().map(js).unwrap_or(JsonValue::Null),
            );
            m.insert("role".to_string(), label_opt(names, skill.as_deref()));
            m.insert("people".to_string(), ji(count));
            hire.push(JsonValue::Object(m));
        }
    }
    let hours_uncovered: i64 = week
        .shifts
        .iter()
        .filter(|s| s.employee.is_none() || s.from_bench)
        .map(|s| s.to - s.from)
        .sum();
    let total_people = (assign.len() as i64) + hire_sum;
    let mut out = Map::new();
    out.insert("assign".to_string(), JsonValue::Array(assign));
    out.insert("hire".to_string(), JsonValue::Array(hire));
    out.insert("people".to_string(), ji(total_people));
    out.insert("hoursUncovered".to_string(), ji(hours_uncovered));
    JsonValue::Object(out)
}

fn hire_fields(week: &WeekResult) -> JsonValue {
    let uid_to_idx: HashMap<u64, usize> = week
        .shifts
        .iter()
        .enumerate()
        .map(|(i, s)| (s.uid, i))
        .collect();
    let slot_key = |idx: usize| -> (usize, i64, i64, String) {
        let s = &week.shifts[idx];
        (s.wd, s.from, s.to, s.station.py_str())
    };
    let mut weeks_out: Vec<JsonValue> = Vec::new();
    let mut short_hires: Vec<JsonValue> = Vec::new();
    for skill in in_order_opt_strings(week.hire_weeks.keys()) {
        let mut packed: Vec<(Vec<usize>, i64)> = week.hire_weeks[&skill]
            .iter()
            .map(|hw| {
                let mut idxs: Vec<usize> = hw
                    .slots
                    .iter()
                    .filter_map(|uid| uid_to_idx.get(uid).copied())
                    .collect();
                idxs.sort_by_key(|&i| slot_key(i));
                let hours: i64 = idxs
                    .iter()
                    .map(|&i| week.shifts[i].to - week.shifts[i].from)
                    .sum();
                (idxs, hours)
            })
            .collect();
        packed.sort_by(|a, b| {
            (-a.1).cmp(&(-b.1)).then_with(|| {
                let ka: Vec<_> = a.0.iter().map(|&i| slot_key(i)).collect();
                let kb: Vec<_> = b.0.iter().map(|&i| slot_key(i)).collect();
                ka.cmp(&kb)
            })
        });
        for (idxs, hours) in packed {
            let mut wd_mask = 0u8;
            let mut slots_arr: Vec<JsonValue> = Vec::with_capacity(idxs.len());
            for &idx in &idxs {
                let s = &week.shifts[idx];
                wd_mask |= 1u8 << s.wd;
                let mut sm = Map::new();
                sm.insert("shift".to_string(), ji(idx as i64));
                sm.insert("d".to_string(), ji(s.wd as i64));
                sm.insert("f".to_string(), ji(s.from));
                sm.insert("t".to_string(), ji(s.to));
                sm.insert("station".to_string(), s.station.to_json());
                slots_arr.push(JsonValue::Object(sm));
            }
            let band = hire_band(hours);
            let mut wm = Map::new();
            wm.insert(
                "skill".to_string(),
                skill.clone().map(js).unwrap_or(JsonValue::Null),
            );
            wm.insert("hours".to_string(), ji(hours));
            wm.insert("days".to_string(), ji(wd_mask.count_ones() as i64));
            wm.insert("band".to_string(), js(band));
            wm.insert("slots".to_string(), JsonValue::Array(slots_arr));
            weeks_out.push(JsonValue::Object(wm));
            if band == "short" && !idxs.is_empty() {
                let mut sh = Map::new();
                sh.insert(
                    "skill".to_string(),
                    skill.clone().map(js).unwrap_or(JsonValue::Null),
                );
                sh.insert("hours".to_string(), ji(hours));
                short_hires.push(JsonValue::Object(sh));
            }
        }
    }
    let spare: Vec<JsonValue> = week.spare_ids.iter().map(IdVal::to_json).collect();
    let mut spare_skills = Map::new();
    for pid in &week.spare_ids {
        let sks = week
            .spare_skills
            .get(pid)
            .map(|v| {
                v.iter()
                    .map(|s| s.clone().map(js).unwrap_or(JsonValue::Null))
                    .collect()
            })
            .unwrap_or_default();
        spare_skills.insert(pid.py_str(), JsonValue::Array(sks));
    }
    let bench: Vec<JsonValue> = week.bench.iter().map(|r| r.employee.to_json()).collect();
    let fewer: Vec<JsonValue> = week
        .fewer
        .iter()
        .map(|r| {
            let mut fm = Map::new();
            fm.insert("id".to_string(), r.employee.to_json());
            fm.insert(
                "name".to_string(),
                r.name.clone().map(js).unwrap_or(JsonValue::Null),
            );
            fm.insert("now".to_string(), r.now_json.clone());
            fm.insert("hours".to_string(), jf(r.hours));
            JsonValue::Object(fm)
        })
        .collect();
    let mut out = Map::new();
    out.insert("hireWeeks".to_string(), JsonValue::Array(weeks_out));
    out.insert("shortHires".to_string(), JsonValue::Array(short_hires));
    out.insert("spare".to_string(), JsonValue::Array(spare));
    out.insert("spareSkills".to_string(), JsonValue::Object(spare_skills));
    out.insert("bench".to_string(), JsonValue::Array(bench));
    out.insert("fewer".to_string(), JsonValue::Array(fewer));
    JsonValue::Object(out)
}

fn opt_key_str(k: &Option<String>) -> String {
    match k {
        Some(s) => s.clone(),
        None => "null".to_string(),
    }
}

fn plan_fields(
    week: &WeekResult,
    table: &IndexTable,
    names: &Names,
    people: &HashMap<IdVal, Person>,
    cost_current: f64,
    cost_cover: f64,
) -> Map<String, JsonValue> {
    let mut need_map = Map::new();
    let mut basis_map = Map::new();
    for skill in in_order_opt_strings(week.need.keys()) {
        let entry = &week.need[&skill];
        let need_arr: Vec<JsonValue> = entry
            .need
            .iter()
            .map(|row| JsonValue::Array(row.iter().map(|&v| ji(v)).collect()))
            .collect();
        let basis_arr: Vec<JsonValue> = entry
            .basis
            .iter()
            .map(|row| JsonValue::Array(row.iter().map(|&s| js(s)).collect()))
            .collect();
        let k = opt_key_str(&skill);
        need_map.insert(k.clone(), JsonValue::Array(need_arr));
        basis_map.insert(k, JsonValue::Array(basis_arr));
    }

    let shifts_arr: Vec<JsonValue> = week
        .shifts
        .iter()
        .map(|s| {
            shift_row_json(
                s.wd,
                &s.station,
                s.from,
                s.to,
                s.employee.as_ref(),
                &s.kind,
                table,
            )
        })
        .collect();

    let mut headcount_map = Map::new();
    for skill in in_order_opt_strings(week.headcount.keys()) {
        let e = &week.headcount[&skill];
        let mut hm = Map::new();
        hm.insert("kind".to_string(), js(e.kind.clone()));
        hm.insert("needed".to_string(), ji(e.needed));
        hm.insert("min".to_string(), ji(e.min));
        hm.insert("max".to_string(), ji(e.max));
        hm.insert("have".to_string(), ji(e.have));
        hm.insert("spare".to_string(), ji(e.spare));
        hm.insert("hire".to_string(), ji(e.hire));
        hm.insert(
            "hireHours".to_string(),
            if e.hire_hours_is_float {
                jf(e.hire_hours as f64)
            } else {
                ji(e.hire_hours)
            },
        );
        headcount_map.insert(opt_key_str(&skill), JsonValue::Object(hm));
    }

    let short_hours: Vec<JsonValue> = week
        .short_hours
        .iter()
        .map(|r| {
            let mut m = Map::new();
            m.insert("p".to_string(), ji(table.person[&r.employee] as i64));
            m.insert("hours".to_string(), jf(r.hours));
            m.insert("min".to_string(), ji(r.min));
            m.insert("planned".to_string(), jb(r.planned));
            JsonValue::Object(m)
        })
        .collect();

    let short_days: Vec<JsonValue> = week
        .short_days
        .iter()
        .map(|r| {
            let mut m = Map::new();
            m.insert("p".to_string(), ji(table.person[&r.employee] as i64));
            m.insert("days".to_string(), ji(r.days as i64));
            m.insert("want".to_string(), ji(r.want as i64));
            m.insert("planned".to_string(), jb(r.planned));
            JsonValue::Object(m)
        })
        .collect();

    let placed: Vec<JsonValue> = week
        .placed
        .iter()
        .map(|r| {
            let mut m = Map::new();
            m.insert("p".to_string(), ji(table.person[&r.employee] as i64));
            m.insert("demand".to_string(), js(r.demand.clone()));
            m.insert("label".to_string(), js(label_str(names, &r.demand)));
            m.insert("wd".to_string(), ji(r.wd as i64));
            m.insert("from".to_string(), ji(r.from));
            m.insert("to".to_string(), ji(r.to));
            JsonValue::Object(m)
        })
        .collect();

    let bench: Vec<JsonValue> = week
        .bench
        .iter()
        .map(|r| {
            let mut m = Map::new();
            m.insert("p".to_string(), ji(table.person[&r.employee] as i64));
            m.insert(
                "skill".to_string(),
                r.skill.clone().map(js).unwrap_or(JsonValue::Null),
            );
            m.insert(
                "skills".to_string(),
                JsonValue::Array(
                    r.skills
                        .iter()
                        .map(|s| s.clone().map(js).unwrap_or(JsonValue::Null))
                        .collect(),
                ),
            );
            JsonValue::Object(m)
        })
        .collect();

    let (slack_hours, slack_cost, budget) = week.slack;
    let mut slack_m = Map::new();
    slack_m.insert("hours".to_string(), jf(py_round(slack_hours, 1)));
    slack_m.insert("cost".to_string(), jf(money(slack_cost)));
    slack_m.insert("budget".to_string(), jf(py_round(budget, 1)));

    let mut cost_m = Map::new();
    cost_m.insert("current".to_string(), jf(cost_current));
    cost_m.insert("currentCover".to_string(), jf(cost_cover));
    cost_m.insert("weekly".to_string(), jf(money(week.weekly)));
    if people
        .values()
        .any(|p| p.wage_basis.as_deref() == Some("ordinary-hourly"))
    {
        cost_m.insert("basis".to_string(), js("ordinary-hourly"));
    }

    let add = add_people(week, people, names, Some(&table.person));

    let mut out = Map::new();
    out.insert("need".to_string(), JsonValue::Object(need_map));
    out.insert("basis".to_string(), JsonValue::Object(basis_map));
    out.insert("shifts".to_string(), JsonValue::Array(shifts_arr));
    out.insert("headcount".to_string(), JsonValue::Object(headcount_map));
    out.insert("shortHours".to_string(), JsonValue::Array(short_hours));
    out.insert("shortDays".to_string(), JsonValue::Array(short_days));
    out.insert("placed".to_string(), JsonValue::Array(placed));
    out.insert("bench".to_string(), JsonValue::Array(bench));
    out.insert("slack".to_string(), JsonValue::Object(slack_m));
    out.insert("cost".to_string(), JsonValue::Object(cost_m));
    out.insert("addPeople".to_string(), add);
    out.insert("_hire".to_string(), hire_fields(week));
    out
}

fn open_hours_to_json(slots: &[Vec<[i64; 2]>]) -> JsonValue {
    JsonValue::Array(
        slots
            .iter()
            .map(|day| {
                JsonValue::Array(
                    day.iter()
                        .map(|&[a, b]| JsonValue::Array(vec![ji(a), ji(b)]))
                        .collect(),
                )
            })
            .collect(),
    )
}

struct PlannedSite {
    business: JsonValue,
    building_obj: u32,
    grid: GridData,
    ceiling: Option<Vec<Vec<i64>>>,
    need: HashMap<Option<String>, NeedEntry>,
    cover_posts: Vec<CoverPost>,
    unstaffable: Vec<JsonValue>,
    own: Vec<IdVal>,
    before: HashMap<IdVal, WeekState>,
    week: WeekResult,
    took: Vec<IdVal>,
    wage: HashMap<IdVal, f64>,
    current: CurrentRoster,
    run: i64,
}

#[allow(clippy::too_many_arguments)]
fn plan_site(
    save: &Save,
    names: &Names,
    business: &JsonValue,
    building_obj: u32,
    grid: GridData,
    people: &HashMap<IdVal, Person>,
    bench: &[IdVal],
    state: &mut HashMap<IdVal, WeekState>,
    curves: &JsonValue,
    table: &BTreeMap<(String, i64), JsonValue>,
    base_promotion: f64,
    caps: &HashMap<String, BTreeMap<String, i64>>,
) -> PlannedSite {
    let type_slug = business
        .get("typeSlug")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let curve = curves.get("types").and_then(|t| t.get(type_slug));
    let addr = address_of(save, building_obj);
    let b_row = addr.as_ref().and_then(|a| table.get(a));
    let sc = b_row.and_then(|r| size_cap(r, caps));
    let sqm = b_row
        .and_then(|r| r.get("m"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let products: Vec<String> = save
        .prop_items(building_obj, "cachedAvailableProducts")
        .into_iter()
        .filter_map(|v| save.value_as_str(v).map(str::to_string))
        .collect();
    let initial = initial_customers(
        save.root_i64("buildNumberAtStart"),
        sc,
        type_slug,
        sqm,
        &products,
        curves,
    );
    let promo = business
        .get("promotion")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let ceiling = arrival_ceiling(type_slug, initial, promo, base_promotion, grid.door, curves);
    let mut rates: HashMap<Option<String>, Vec<f64>> = HashMap::new();
    for station in &grid.stations {
        rates
            .entry(station.role.clone())
            .or_default()
            .push(station.rate);
    }
    let run = days_open(save, building_obj);
    let daily = if run >= DEMAND_RUN_DAYS {
        Some(open_day_average(save, building_obj, &grid.open))
    } else {
        None
    };
    let day_weights: Option<Vec<f64>> = curve
        .and_then(|c| c.get("d"))
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect());
    let measured = run_measured(&grid, run, daily.as_ref());
    let need = need_curve(
        &measured,
        day_weights.as_deref(),
        ceiling.as_deref(),
        Some(&rates),
    );

    let accepts = assign_skills(type_slug);
    let mut cposts: Vec<CoverPost> = Vec::new();
    let mut stray: HashMap<String, i64> = HashMap::new();
    let mut stray_skills: HashMap<String, String> = HashMap::new();
    for post in cover_posts(save, building_obj, names) {
        let skill = cover_station(&post.slug).map(|(_, sk)| sk).unwrap_or("");
        if accepts.is_none_or(|a| a.contains(&skill)) {
            cposts.push(post);
        } else {
            *stray.entry(post.slug.clone()).or_insert(0) += 1;
            stray_skills.insert(post.slug.clone(), skill.to_string());
        }
    }
    let mut unstaffable = grid.unstaffable.clone();
    unstaffable.extend(unstaffable_rows(&stray, &stray_skills, names));

    let business_key = business.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let pool = site_pool(people, business_key, bench);
    let before = state.clone();
    let mut station_slugs: HashMap<IdVal, Option<String>> = grid
        .stations
        .iter()
        .map(|s| (s.id.clone(), s.slug.clone()))
        .collect();
    for post in &cposts {
        station_slugs.insert(post.id.clone(), Some(post.slug.clone()));
    }
    let current = current_roster(save, building_obj, &station_slugs);
    let opts = PlaceWeekOpts {
        groups: None,
        current: &current.list,
        hires: true,
        fixed: &[],
        keep: true,
        layered: false,
    };
    let week = place_week(
        &grid,
        &need,
        &grid.open,
        &cposts,
        &pool,
        people,
        business_key,
        bench,
        state,
        &opts,
    );
    let own: Vec<IdVal> = pool
        .iter()
        .filter(|p| p.addr.is_some())
        .map(|p| p.id.clone())
        .collect();
    let wage: HashMap<IdVal, f64> = pool.iter().map(|p| (p.id.clone(), p.wage)).collect();
    let took = week.took.clone();
    PlannedSite {
        business: business.clone(),
        building_obj,
        grid,
        ceiling,
        need,
        cover_posts: cposts,
        unstaffable,
        own,
        before,
        week,
        took,
        wage,
        current,
        run,
    }
}

fn collect_week_people(week: &WeekResult, out: &mut Vec<IdVal>) {
    for s in &week.shifts {
        if let Some(ref e) = s.employee {
            out.push(e.clone());
        }
    }
    for r in &week.short_hours {
        out.push(r.employee.clone());
    }
    for r in &week.short_days {
        out.push(r.employee.clone());
    }
    for r in &week.placed {
        out.push(r.employee.clone());
    }
    for r in &week.bench {
        out.push(r.employee.clone());
    }
}

fn finish_site(
    site: &PlannedSite,
    full: &WeekResult,
    names: &Names,
    people: &HashMap<IdVal, Person>,
    opened: Option<&WeekResult>,
) -> JsonValue {
    let business = &site.business;
    let grid = &site.grid;
    let week = &site.week;
    let current = &site.current;

    let mut posts: Vec<TablePost> = grid
        .stations
        .iter()
        .map(|s| TablePost {
            id: s.id.clone(),
            name: s.name.clone(),
            skill: s.skill.clone(),
            slug: s.slug.clone(),
            rate: s.rate_json.clone(),
        })
        .collect();
    for p in &site.cover_posts {
        posts.push(TablePost {
            id: p.id.clone(),
            name: p.name.clone(),
            skill: None,
            slug: Some(p.slug.clone()),
            rate: JsonValue::Null,
        });
    }

    let mut station_ids: Vec<IdVal> = Vec::new();
    for s in &week.shifts {
        station_ids.push(s.station.clone());
    }
    for s in &full.shifts {
        station_ids.push(s.station.clone());
    }
    for r in &current.list {
        station_ids.push(r.station.clone());
    }
    if let Some(op) = opened {
        for s in &op.shifts {
            station_ids.push(s.station.clone());
        }
    }

    let mut person_ids: Vec<IdVal> = Vec::new();
    for r in &current.list {
        if let Some(ref e) = r.employee {
            person_ids.push(e.clone());
        }
    }
    collect_week_people(week, &mut person_ids);
    collect_week_people(full, &mut person_ids);
    if let Some(op) = opened {
        collect_week_people(op, &mut person_ids);
    }

    let table = index_table(&posts, &station_ids, &person_ids, people);
    let cost_current = money(current_cost(&current.list, &site.wage));
    let cover_current_list: Vec<CurrentShift> = current
        .list
        .iter()
        .filter(|r| r.kind != "serve")
        .cloned()
        .collect();
    let cost_cover = money(current_cost(&cover_current_list, &site.wage));
    let in_game = full_cover_in_game(&current.list, &grid.stations, &grid.open);

    let roles_arr: Vec<JsonValue> = grid
        .roles
        .iter()
        .map(|role| {
            let mut rm = Map::new();
            rm.insert(
                "skill".to_string(),
                role.skill.clone().map(js).unwrap_or(JsonValue::Null),
            );
            if role.key != role.skill {
                rm.insert(
                    "key".to_string(),
                    role.key.clone().map(js).unwrap_or(JsonValue::Null),
                );
            }
            rm.insert("label".to_string(), role.label.clone());
            let sts: Vec<JsonValue> = grid
                .stations
                .iter()
                .filter(|s| s.role == role.key)
                .map(|s| ji(table.station[&s.id] as i64))
                .collect();
            rm.insert("stations".to_string(), JsonValue::Array(sts));
            JsonValue::Object(rm)
        })
        .collect();

    let ceiling_json = match &site.ceiling {
        None => JsonValue::Null,
        Some(rows) => JsonValue::Array(
            rows.iter()
                .map(|r| JsonValue::Array(r.iter().map(|&v| ji(v)).collect()))
                .collect(),
        ),
    };

    let mut full_map = plan_fields(full, &table, names, people, cost_current, cost_cover);
    full_map.shift_remove("need");
    full_map.shift_remove("basis");
    let all_open = all_day_open();
    full_map.insert("open".to_string(), open_hours_to_json(&all_open));
    full_map.insert("openAllHours".to_string(), jb(true));
    full_map.insert("openNow".to_string(), jb(open_all_hours(&grid.open)));
    full_map.insert("inGame".to_string(), jb(in_game));
    full_map.insert("daysMeasured".to_string(), ji(site.run));
    full_map.insert("daysNeeded".to_string(), ji(DEMAND_RUN_DAYS));

    let current_list_json: Vec<JsonValue> = current
        .list
        .iter()
        .map(|r| {
            shift_row_json(
                r.wd,
                &r.station,
                r.from,
                r.to,
                r.employee.as_ref(),
                &r.kind,
                &table,
            )
        })
        .collect();
    let mut cur_map = Map::new();
    cur_map.insert("shifts".to_string(), ji(current.shifts as i64));
    cur_map.insert("fragments".to_string(), ji(current.fragments as i64));
    cur_map.insert(
        "coverFragments".to_string(),
        ji(current.cover_fragments as i64),
    );
    cur_map.insert("cleaning".to_string(), ji(current.cleaning as i64));
    cur_map.insert("security".to_string(), ji(current.security as i64));
    cur_map.insert("list".to_string(), JsonValue::Array(current_list_json));

    let mut measure_map = Map::new();
    measure_map.insert("days".to_string(), ji(grid.weeks.iter().sum()));
    measure_map.insert("need".to_string(), ji(HOUR_WEEKS_THIN));
    measure_map.insert(
        "open".to_string(),
        business
            .get("daysOpen")
            .cloned()
            .unwrap_or(JsonValue::Null),
    );

    let mut out = Map::new();
    out.insert("key".to_string(), js(grid.key.clone()));
    out.insert(
        "name".to_string(),
        business.get("name").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert(
        "typeSlug".to_string(),
        business
            .get("typeSlug")
            .cloned()
            .unwrap_or(JsonValue::Null),
    );
    out.insert("open".to_string(), open_hours_to_json(&grid.open));
    out.insert("stations".to_string(), JsonValue::Array(table.stations.clone()));
    out.insert("people".to_string(), JsonValue::Array(table.people.clone()));
    out.insert("roles".to_string(), JsonValue::Array(roles_arr));
    out.insert("ceiling".to_string(), ceiling_json);
    if !site.unstaffable.is_empty() {
        out.insert(
            "unstaffable".to_string(),
            JsonValue::Array(site.unstaffable.clone()),
        );
    }
    for (k, v) in plan_fields(week, &table, names, people, cost_current, cost_cover) {
        out.insert(k, v);
    }
    out.insert("fullCover".to_string(), JsonValue::Object(full_map));
    if let Some(op) = opened {
        let mut op_map = plan_fields(op, &table, names, people, cost_current, cost_cover);
        op_map.shift_remove("need");
        op_map.shift_remove("basis");
        op_map.insert("open".to_string(), open_hours_to_json(&grid.open));
        op_map.insert("openAllHours".to_string(), jb(false));
        op_map.insert("complete".to_string(), jb(site.run >= DEMAND_RUN_DAYS));
        out.insert("openCover".to_string(), JsonValue::Object(op_map));
    }
    out.insert(
        "demandDataComplete".to_string(),
        jb(demand_data_complete(site.run, week, grid, in_game)),
    );
    out.insert(
        "unmeasured".to_string(),
        JsonValue::Array(
            unmeasured(grid, site.run)
                .into_iter()
                .map(|day| JsonValue::Array(day.into_iter().map(ji).collect()))
                .collect(),
        ),
    );
    out.insert("current".to_string(), JsonValue::Object(cur_map));
    out.insert("measure".to_string(), JsonValue::Object(measure_map));
    JsonValue::Object(out)
}

#[allow(clippy::too_many_arguments)]
pub fn staffing(
    save: &Save,
    names: &Names,
    static_data: &StaticData,
    businesses: &[JsonValue],
    grids: &[JsonValue],
    staff: &[JsonValue],
    base_promotion: f64,
    world: &mut PlanWorld,
    mod_rules: &ModRules,
) -> Vec<JsonValue> {
    let by_key: HashMap<&str, &JsonValue> = businesses
        .iter()
        .filter_map(|b| b.get("key").and_then(|v| v.as_str()).map(|k| (k, b)))
        .collect();
    let mut buildings: HashMap<String, u32> = HashMap::new();
    for reg in save.root_items("BuildingRegistrations") {
        if reg.tag == TAG_OBJ
            && save.prop_bool(reg.payload, "RentedByPlayer") == Some(true)
            && let Some(addr) = address_of(save, reg.payload)
        {
            buildings.insert(site_key(Some(&addr)), reg.payload);
        }
    }
    let people = &world.people;
    let mut bench = world.bench.clone();
    let everyone_on_bench = world.bench.clone();
    let curves = &static_data.demand_curves;
    let table = &mod_rules.buildings;
    let caps = door_caps(names);
    let state = &mut world.state;

    let mut planned: Vec<(&JsonValue, u32, GridData)> = Vec::new();
    for g in grids {
        let Some(key) = g.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(&biz) = by_key.get(key) else {
            continue;
        };
        if biz.get("status").and_then(|v| v.as_str()) != Some("retail") {
            continue;
        }
        let Some(&b_obj) = buildings.get(key) else {
            continue;
        };
        planned.push((biz, b_obj, GridData::from_json(g)));
    }
    planned.sort_by(|a, b| {
        let na = a.0.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let nb = b.0.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let ka = a.0.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let kb = b.0.get("key").and_then(|v| v.as_str()).unwrap_or("");
        na.cmp(nb).then_with(|| ka.cmp(kb))
    });

    let mut sites: Vec<PlannedSite> = Vec::new();
    let mut mod_blocked: Vec<JsonValue> = Vec::new();
    for (business, building_obj, grid) in planned {
        let issues = mod_staffing_issues(
            save,
            business,
            Some(building_obj),
            staff,
            Some(&grid.open),
            mod_rules,
        );
        if !issues.is_empty() {
            mod_blocked.push(mod_staffing_blocked(business, &issues));
            continue;
        }
        let bkey = business.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let mut scratch: HashMap<IdVal, WeekState> = site_pool(people, bkey, &bench)
            .into_iter()
            .map(|p| (p.id.clone(), state[&p.id].clone()))
            .collect();
        let site = plan_site(
            save,
            names,
            business,
            building_obj,
            grid,
            people,
            &bench,
            &mut scratch,
            curves,
            table,
            base_promotion,
            &caps,
        );
        if opens_first(&site, business) {
            for (pid, entry) in scratch {
                if people[&pid].addr.is_some() {
                    state.insert(pid, entry);
                }
            }
        } else {
            for (pid, entry) in scratch {
                state.insert(pid, entry);
            }
            let taken: HashSet<&IdVal> = site.took.iter().collect();
            bench.retain(|pid| !taken.contains(pid));
        }
        sites.push(site);
    }

    let live = |site: &PlannedSite| -> u8 {
        let grid = &site.grid;
        let opens: Vec<usize> = (0..7).filter(|&wd| !grid.open[wd].is_empty()).collect();
        let thin = opens.is_empty()
            || opens
                .iter()
                .map(|&wd| grid.weeks[wd])
                .min()
                .unwrap_or(0)
                < HOUR_WEEKS_THIN;
        if (thin && site.run < DEMAND_RUN_DAYS)
            || (open_all_hours(&grid.open)
                && full_cover_in_game(&site.current.list, &grid.stations, &grid.open))
        {
            0
        } else {
            1
        }
    };

    let mut left = bench;
    let mut shared: HashMap<IdVal, WeekState> = left
        .iter()
        .map(|pid| (pid.clone(), state[pid].clone()))
        .collect();
    let mut out: Vec<JsonValue> = vec![JsonValue::Null; sites.len()];
    let mut order: Vec<usize> = (0..sites.len()).collect();
    order.sort_by_key(|&i| (live(&sites[i]), i));

    let all_open = all_day_open();
    for index in order {
        let site = &sites[index];
        let business = &site.business;
        let bkey = business.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let mine: HashSet<&IdVal> = site.took.iter().collect();
        let free: HashSet<IdVal> = left.iter().cloned().collect();
        let site_bench: Vec<IdVal> = everyone_on_bench
            .iter()
            .filter(|pid| mine.contains(pid) || free.contains(*pid))
            .cloned()
            .collect();
        let mut scratch: HashMap<IdVal, WeekState> = site
            .before
            .iter()
            .filter(|(pid, _)| !free.contains(*pid))
            .map(|(pid, entry)| (pid.clone(), entry.clone()))
            .collect();
        for pid in &free {
            scratch.insert(pid.clone(), shared[pid].clone());
        }
        let mut opened_scratch = scratch.clone();
        let grid = &site.grid;
        let offered = grid.stations.iter().any(|s| s.skill.is_some())
            && grid.open.iter().any(|d| !d.is_empty());
        let site_pool_vec: Vec<&Person> = site
            .own
            .iter()
            .chain(site_bench.iter())
            .map(|pid| &people[pid])
            .collect();

        let full_opts = PlaceWeekOpts {
            groups: None,
            current: &site.current.list,
            hires: true,
            fixed: &[],
            keep: open_all_hours(&grid.open),
            layered: true,
        };
        let fn_need = full_need(grid);
        let full = place_week(
            grid,
            &fn_need,
            &all_open,
            &site.cover_posts,
            &site_pool_vec,
            people,
            bkey,
            &site_bench,
            &mut scratch,
            &full_opts,
        );
        let opened = if !offered {
            None
        } else if open_is_full(site) {
            Some(full.clone())
        } else {
            let op_opts = PlaceWeekOpts {
                groups: None,
                current: &site.current.list,
                hires: true,
                fixed: &[],
                keep: true,
                layered: false,
            };
            let on_need = open_need(site);
            Some(place_week(
                grid,
                &on_need,
                &grid.open,
                &site.cover_posts,
                &site_pool_vec,
                people,
                bkey,
                &site_bench,
                &mut opened_scratch,
                &op_opts,
            ))
        };

        let mut row = finish_site(site, &full, names, people, opened.as_ref());
        let full_issues = match address_of(save, site.building_obj) {
            Some((st, num)) => mod_rules
                .economy
                .staffing_issues((st.as_str(), num), Some(&all_open)),
            None => mod_rules
                .economy
                .staffing_issues(("", i64::MIN), Some(&all_open)),
        };
        if !full_issues.is_empty()
            && let Some(obj) = row.as_object_mut()
        {
            obj.insert(
                "fullCover".to_string(),
                mod_staffing_blocked(business, &full_issues),
            );
        }
        if let Some(ref op) = opened
            && opens_first(site, business)
        {
            let drawn: HashSet<IdVal> = op.took.iter().cloned().collect();
            for pid in drawn.intersection(&free) {
                shared.insert(pid.clone(), opened_scratch[pid].clone());
            }
            left.retain(|pid| !drawn.contains(pid));
        }
        out[index] = row;
    }

    for (pid, entry) in shared {
        state.insert(pid, entry);
    }
    world.bench = left;
    out.extend(mod_blocked);
    out
}

fn factory_run_start(hours: i64, pool: &[&Person]) -> i64 {
    if hours >= 24 {
        return 0;
    }
    let mut best: Option<((i64, i64, i64), i64)> = None;
    for start in 0..=(24 - hours) {
        let mut score = 0i64;
        for (low, high) in cut_run(start, start + hours) {
            for person in pool {
                if !person.blackouts.iter().any(|&(a, b)| a < high && low < b) {
                    score += 1;
                }
            }
        }
        let rank = (-score, (start - FACTORY_RUN_START).abs(), start);
        if best.is_none_or(|(br, _)| rank < br) {
            best = Some((rank, start));
        }
    }
    best.map(|(_, s)| s).unwrap_or(0)
}

fn factory_hours(site: &JsonValue, mode: &str) -> Vec<i64> {
    let mut out = Vec::new();
    if let Some(lines) = site.get("lines").and_then(|v| v.as_array()) {
        for line in lines {
            let h = line
                .get("needHours")
                .and_then(|n| n.get(mode))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            out.push(h);
        }
    }
    if let Some(unnamed) = site.get("unnamed").and_then(|v| v.as_array()) {
        for line in unnamed {
            if line.get("rid").is_none_or(|v| v.is_null()) {
                continue;
            }
            let now = line.get("hoursNow").and_then(|v| v.as_i64()).unwrap_or(0);
            out.push(if mode == "cap" || now == 0 { 24 } else { now });
        }
    }
    out
}

fn fewest_covering<F>(mut place: F, low: usize, high: usize) -> WeekResult
where
    F: FnMut(usize) -> WeekResult,
{
    let mut weeks: HashMap<usize, WeekResult> = HashMap::new();
    let mut covers = |count: usize, weeks: &mut HashMap<usize, WeekResult>| -> bool {
        let w = weeks.entry(count).or_insert_with(|| place(count));
        w.shifts.iter().all(|s| s.employee.is_some())
    };

    let low_i = low as isize;
    let high_i = high as isize;
    let mut missed = low_i - 1;
    let mut best: Option<isize> = None;
    let mut count = low_i;
    let mut stride = 1isize;
    while count < high_i {
        if covers(count as usize, &mut weeks) {
            best = Some(count);
            break;
        }
        missed = count;
        count = high_i.min(count + stride);
        stride *= 2;
    }
    let mut top = best.unwrap_or(high_i);
    while top - missed > 1 {
        let middle = (missed + top).div_euclid(2);
        if covers(middle as usize, &mut weeks) {
            top = middle;
            best = Some(middle);
        } else {
            missed = middle;
        }
    }
    let mut c = top - 1;
    let mut misses = 0usize;
    while c >= low_i && misses < STEP_DOWN_MISSES {
        if covers(c as usize, &mut weeks) {
            best = Some(c);
            misses = 0;
        } else {
            misses += 1;
        }
        c -= 1;
    }
    let pick = match best {
        Some(b) => b as usize,
        None => {
            covers(high, &mut weeks);
            high
        }
    };
    weeks.remove(&pick).unwrap()
}

#[allow(clippy::too_many_arguments)]
fn factory_site_plan(
    save: &Save,
    building_obj: Option<u32>,
    site: &JsonValue,
    business: &JsonValue,
    posts_of: &FactoryPosts,
    pool: &[&Person],
    people: &HashMap<IdVal, Person>,
    mode: &str,
    label: &str,
    names: &Names,
    wage_day: f64,
    state: &HashMap<IdVal, WeekState>,
) -> Option<(JsonValue, Vec<IdVal>)> {
    let s_num = site.get("s").and_then(|v| v.as_i64()).unwrap_or(0);
    let mut stations: Vec<GridStation> = Vec::new();
    let mut runs: BTreeMap<usize, [u32; 7]> = BTreeMap::new();
    let mut lines_out: Vec<JsonValue> = Vec::new();
    let mut idle: Vec<TablePost> = Vec::new();
    let mut unnamed_machines = 0usize;

    struct TodoLine<'a> {
        line: &'a JsonValue,
        posts: Vec<JsonValue>,
        hours: i64,
        item: JsonValue,
        unnamed: bool,
    }
    let mut todo: Vec<TodoLine<'_>> = Vec::new();
    if let Some(lines) = site.get("lines").and_then(|v| v.as_array()) {
        for (i, line) in lines.iter().enumerate() {
            let key = format!("line:{s_num}:{i}");
            let ps = posts_of
                .get(&key)
                .cloned()
                .or_else(|| line.get("_posts").and_then(|v| v.as_array()).cloned())
                .unwrap_or_default();
            let hours = line
                .get("needHours")
                .and_then(|n| n.get(mode))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let item = line.get("item").cloned().unwrap_or_else(|| js(""));
            todo.push(TodoLine {
                line,
                posts: ps,
                hours,
                item,
                unnamed: false,
            });
        }
    }
    if let Some(unnamed) = site.get("unnamed").and_then(|v| v.as_array()) {
        for (i, line) in unnamed.iter().enumerate() {
            if line.get("rid").is_none_or(|v| v.is_null()) {
                continue;
            }
            let key = format!("unnamed:{s_num}:{i}");
            let ps = posts_of
                .get(&key)
                .cloned()
                .or_else(|| line.get("_posts").and_then(|v| v.as_array()).cloned())
                .unwrap_or_default();
            let now = line.get("hoursNow").and_then(|v| v.as_i64()).unwrap_or(0);
            let hours = if mode == "cap" || now == 0 { 24 } else { now };
            let ws_key = line.get("workstationKey").and_then(|v| v.as_str());
            let ws_name = line.get("workstation").and_then(|v| v.as_str());
            let item = msg_s(
                "sp.py.factory.unnamed",
                "{workstation}, recipe not named",
                vec![("workstation", MsgVal::Str(tok(ws_key, ws_name)))],
            );
            todo.push(TodoLine {
                line,
                posts: ps,
                hours,
                item,
                unnamed: true,
            });
        }
    }

    let residents: Vec<&Person> = pool.iter().copied().filter(|p| p.addr.is_some()).collect();
    let start_pool: &[&Person] = if residents.is_empty() {
        pool
    } else {
        &residents
    };

    let mut pieces: Vec<(i64, i64)> = Vec::new();
    for t in todo {
        let slots: Vec<i64> = t
            .line
            .get("slots")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
            .unwrap_or_default();
        let item_text = json_text(&t.item).unwrap_or("");
        if !t.posts.is_empty() && t.hours == 0 {
            for (&position, post) in slots.iter().zip(t.posts.iter()) {
                idle.push(TablePost {
                    id: IdVal::from_json(post),
                    name: js(format!("{item_text}, position {position}")),
                    skill: Some(FACTORY_SKILL.to_string()),
                    slug: None,
                    rate: ji(1),
                });
            }
        }
        if t.posts.is_empty() || t.hours == 0 {
            continue;
        }
        if t.unnamed {
            unnamed_machines += t.posts.len();
        }
        let start = factory_run_start(t.hours, start_pool);
        let mask = range_mask(start, start + t.hours);
        for (&position, post) in slots.iter().zip(t.posts.iter()) {
            runs.insert(stations.len(), [mask; 7]);
            let station_name = msg_s(
                "sp.py.factory.station",
                "{item}, position {slot}",
                vec![
                    ("item", MsgVal::Str(plain(item_text))),
                    ("slot", MsgVal::Int(position)),
                    ("item_name", MsgVal::from_json(&t.item)),
                ],
            );
            stations.push(GridStation {
                id: IdVal::from_json(post),
                slug: None,
                name: station_name,
                skill: Some(FACTORY_SKILL.to_string()),
                role: Some(FACTORY_SKILL.to_string()),
                rate: 1.0,
                rate_json: ji(1),
            });
        }
        let cuts = cut_run(start, start + t.hours);
        pieces.extend(cuts.iter().copied());
        let cuts_json: Vec<JsonValue> = cuts
            .into_iter()
            .map(|(a, b)| JsonValue::Array(vec![ji(a), ji(b)]))
            .collect();
        let mut lm = Map::new();
        lm.insert(
            "slug".to_string(),
            t.line.get("slug").cloned().unwrap_or(JsonValue::Null),
        );
        lm.insert("item".to_string(), t.item);
        lm.insert(
            "machines".to_string(),
            t.line.get("machines").cloned().unwrap_or(JsonValue::Null),
        );
        lm.insert(
            "hoursNow".to_string(),
            t.line.get("hoursNow").cloned().unwrap_or(JsonValue::Null),
        );
        lm.insert("hours".to_string(), ji(t.hours));
        lm.insert("from".to_string(), ji(start));
        lm.insert("to".to_string(), ji(start + t.hours));
        lm.insert("cuts".to_string(), JsonValue::Array(cuts_json));
        if t.unnamed {
            lm.insert("unnamed".to_string(), jb(true));
        }
        lines_out.push(JsonValue::Object(lm));
    }

    let off_key = format!("off:{s_num}");
    let off_posts = posts_of
        .get(&off_key)
        .cloned()
        .or_else(|| site.get("_offPosts").and_then(|v| v.as_array()).cloned())
        .unwrap_or_default();
    for m in off_posts {
        let item_val = m.get("item").cloned().unwrap_or_else(|| js(""));
        let item_text = json_text(&item_val).unwrap_or("");
        let slot_num = m.get("slot").and_then(|v| v.as_i64()).unwrap_or(0);
        let station_name = msg_s(
            "sp.py.factory.station",
            "{item}, position {slot}",
            vec![
                ("item", MsgVal::Str(plain(item_text))),
                ("slot", MsgVal::Int(slot_num)),
                ("item_name", MsgVal::from_json(&item_val)),
            ],
        );
        idle.push(TablePost {
            id: IdVal::from_json(m.get("id").unwrap_or(&JsonValue::Null)),
            name: station_name,
            skill: Some(FACTORY_SKILL.to_string()),
            slug: None,
            rate: ji(1),
        });
    }

    if lines_out.is_empty() {
        return None;
    }

    let grid = GridData {
        key: business
            .get("key")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        customers: [[None; 24]; 7],
        weeks: [0; 7],
        thin: [false; 7],
        effective: [[0.0; 24]; 7],
        door: 0,
        roles: vec![GridRole {
            key: Some(FACTORY_SKILL.to_string()),
            skill: Some(FACTORY_SKILL.to_string()),
            label: js(label),
            counters: stations.len() as f64,
            station_count: stations.len(),
        }],
        stations: stations.clone(),
        open: all_day_open(),
        unstaffable: Vec::new(),
    };

    let mut need_grid = [[0i64; 24]; 7];
    for (wd, row) in need_grid.iter_mut().enumerate() {
        for (h, cell) in row.iter_mut().enumerate() {
            let bit = 1u32 << (h as u32);
            *cell = runs.values().filter(|days| (days[wd] & bit) != 0).count() as i64;
        }
    }
    let mut need: HashMap<Option<String>, NeedEntry> = HashMap::new();
    need.insert(
        Some(FACTORY_SKILL.to_string()),
        NeedEntry {
            need: need_grid,
            basis: [["none"; 24]; 7],
            stations: Some(runs.clone()),
        },
    );

    let mut station_slugs: HashMap<IdVal, Option<String>> = stations
        .iter()
        .map(|s| (s.id.clone(), None))
        .collect();
    for idl in &idle {
        station_slugs.insert(idl.id.clone(), None);
    }
    let current = match building_obj {
        Some(b_obj) => current_roster(save, b_obj, &station_slugs),
        None => CurrentRoster {
            shifts: 0,
            fragments: 0,
            cover_fragments: 0,
            cleaning: 0,
            security: 0,
            list: Vec::new(),
        },
    };

    let mut ranked_entries: Vec<(usize, &Person)> = pool.iter().copied().enumerate().collect();
    ranked_entries.sort_by_key(|&(idx, p)| {
        let conflict: usize = pieces
            .iter()
            .map(|&(low, high)| {
                p.blackouts
                    .iter()
                    .filter(|&&(a, b)| a < high && low < b)
                    .count()
            })
            .sum();
        (
            p.addr.is_none(),
            conflict,
            p.weekends_off,
            p.days.is_some(),
            idx,
        )
    });
    let ranked: Vec<&Person> = ranked_entries.into_iter().map(|(_, p)| p).collect();
    let needed: i64 = runs
        .values()
        .flat_map(|days| days.iter())
        .map(|&m| m.count_ones() as i64)
        .sum();
    let low = (ceil_div(needed, FULL_TIME.1) as usize).min(ranked.len());
    let all_open = all_day_open();
    let bkey = business.get("key").and_then(|v| v.as_str()).unwrap_or("");

    let mut week = fewest_covering(
        |count| {
            let trial = &ranked[..count];
            let mut trial_state: HashMap<IdVal, WeekState> = trial
                .iter()
                .map(|p| {
                    let ws = state
                        .get(&p.id)
                        .cloned()
                        .unwrap_or_else(WeekState::fresh);
                    (p.id.clone(), ws)
                })
                .collect();
            let trial_bench: Vec<IdVal> = trial
                .iter()
                .filter(|p| p.addr.is_none())
                .map(|p| p.id.clone())
                .collect();
            let opts = PlaceWeekOpts {
                groups: None,
                current: &current.list,
                hires: count == ranked.len(),
                fixed: &[],
                keep: false,
                layered: false,
            };
            place_week(
                &grid,
                &need,
                &all_open,
                &[],
                trial,
                people,
                bkey,
                &trial_bench,
                &mut trial_state,
                &opts,
            )
        },
        low,
        ranked.len(),
    );

    let mut table_posts: Vec<TablePost> = stations
        .iter()
        .map(|s| TablePost {
            id: s.id.clone(),
            name: s.name.clone(),
            skill: s.skill.clone(),
            slug: None,
            rate: s.rate_json.clone(),
        })
        .collect();
    table_posts.extend(idle);

    let mut station_ids: Vec<IdVal> = week.shifts.iter().map(|s| s.station.clone()).collect();
    station_ids.extend(current.list.iter().map(|r| r.station.clone()));

    let mut person_ids: Vec<IdVal> = Vec::new();
    for r in &current.list {
        if let Some(ref e) = r.employee {
            person_ids.push(e.clone());
        }
    }
    for s in &week.shifts {
        if let Some(ref e) = s.employee {
            person_ids.push(e.clone());
        }
    }
    for r in &week.short_hours {
        person_ids.push(r.employee.clone());
    }
    for r in &week.placed {
        person_ids.push(r.employee.clone());
    }
    let table = index_table(&table_posts, &station_ids, &person_ids, people);

    let hc_entry = &week.headcount[&Some(FACTORY_SKILL.to_string())];
    let worked: HashSet<IdVal> = week
        .shifts
        .iter()
        .filter_map(|s| s.employee.clone())
        .collect();
    let own: HashSet<IdVal> = pool
        .iter()
        .filter(|p| p.addr.is_some())
        .map(|p| p.id.clone())
        .collect();
    let took: Vec<IdVal> = pool
        .iter()
        .filter(|p| p.addr.is_none() && worked.contains(&p.id))
        .map(|p| p.id.clone())
        .collect();
    let spare_set: HashSet<IdVal> = own.difference(&worked).cloned().collect();
    let spare_count = spare_set.len() as i64;
    let have_count = (own.len() + took.len()) as i64;
    let hire_count = hc_entry.hire;
    let workers_delta = hire_count - spare_count;

    let mut hc_map = Map::new();
    hc_map.insert("needed".to_string(), ji(hc_entry.needed));
    hc_map.insert("min".to_string(), ji(hc_entry.min));
    hc_map.insert("have".to_string(), ji(have_count));
    hc_map.insert("spare".to_string(), ji(spare_count));
    hc_map.insert("hire".to_string(), ji(hire_count));

    week.spare_ids = in_order_ids(spare_set.iter());
    week.spare_skills = week
        .spare_ids
        .iter()
        .map(|pid| (pid.clone(), vec![Some(FACTORY_SKILL.to_string())]))
        .collect();

    let mut delta_map = Map::new();
    delta_map.insert("workers".to_string(), ji(workers_delta));
    delta_map.insert(
        "perDay".to_string(),
        jf(money((workers_delta as f64) * wage_day)),
    );

    let shifts_json: Vec<JsonValue> = week
        .shifts
        .iter()
        .map(|s| {
            shift_row_json(
                s.wd,
                &s.station,
                s.from,
                s.to,
                s.employee.as_ref(),
                &s.kind,
                &table,
            )
        })
        .collect();

    let mut cur_map = Map::new();
    cur_map.insert("shifts".to_string(), ji(current.shifts as i64));
    cur_map.insert("fragments".to_string(), ji(current.fragments as i64));
    cur_map.insert(
        "list".to_string(),
        JsonValue::Array(
            current
                .list
                .iter()
                .map(|r| {
                    shift_row_json(
                        r.wd,
                        &r.station,
                        r.from,
                        r.to,
                        r.employee.as_ref(),
                        &r.kind,
                        &table,
                    )
                })
                .collect(),
        ),
    );

    let placed_json: Vec<JsonValue> = week
        .placed
        .iter()
        .map(|r| {
            let mut m = Map::new();
            m.insert("p".to_string(), ji(table.person[&r.employee] as i64));
            m.insert("demand".to_string(), js(r.demand.clone()));
            m.insert("label".to_string(), js(label_str(names, &r.demand)));
            m.insert("wd".to_string(), ji(r.wd as i64));
            m.insert("from".to_string(), ji(r.from));
            m.insert("to".to_string(), ji(r.to));
            JsonValue::Object(m)
        })
        .collect();

    let short_hours_json: Vec<JsonValue> = week
        .short_hours
        .iter()
        .map(|r| {
            let mut m = Map::new();
            m.insert("p".to_string(), ji(table.person[&r.employee] as i64));
            m.insert("hours".to_string(), jf(r.hours));
            m.insert("min".to_string(), ji(r.min));
            m.insert("planned".to_string(), jb(r.planned));
            JsonValue::Object(m)
        })
        .collect();

    let mut out = Map::new();
    out.insert("key".to_string(), js(bkey));
    out.insert(
        "s".to_string(),
        site.get("s").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert(
        "name".to_string(),
        business.get("name").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert("lines".to_string(), JsonValue::Array(lines_out));
    out.insert("headcount".to_string(), JsonValue::Object(hc_map));
    out.insert("wageDay".to_string(), jf(wage_day));
    out.insert("delta".to_string(), JsonValue::Object(delta_map));
    if unnamed_machines > 0 {
        out.insert("unnamedMachines".to_string(), ji(unnamed_machines as i64));
    }
    out.insert("stations".to_string(), JsonValue::Array(table.stations));
    out.insert("people".to_string(), JsonValue::Array(table.people));
    out.insert("shifts".to_string(), JsonValue::Array(shifts_json));
    out.insert("current".to_string(), JsonValue::Object(cur_map));
    out.insert("placed".to_string(), JsonValue::Array(placed_json));
    out.insert("shortHours".to_string(), JsonValue::Array(short_hours_json));
    out.insert("addPeople".to_string(), add_people(&week, people, names, None));
    out.insert("_hire".to_string(), hire_fields(&week));

    Some((JsonValue::Object(out), took))
}

#[allow(clippy::too_many_arguments)]
pub fn factory_staffing(
    save: &Save,
    names: &Names,
    businesses: &[JsonValue],
    factories: &JsonValue,
    staff: &[JsonValue],
    world: &mut PlanWorld,
    posts: &FactoryPosts,
    mod_rules: &ModRules,
) -> JsonValue {
    let sites = factories
        .get("sites")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[]);
    let label = label_str(names, FACTORY_SKILL);
    let mut buildings: HashMap<String, u32> = HashMap::new();
    for reg in save.root_items("BuildingRegistrations") {
        if reg.tag == TAG_OBJ
            && let Some(addr) = address_of(save, reg.payload)
        {
            buildings.insert(site_key(Some(&addr)), reg.payload);
        }
    }
    let mut out_cap: Vec<JsonValue> = Vec::new();
    let mut out_dem: Vec<JsonValue> = Vec::new();

    for site in sites {
        let s_idx = site.get("s").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let Some(business) = businesses.get(s_idx) else {
            continue;
        };
        if json_truthy(site.get("streetFoodRestricted")) {
            let mut m = Map::new();
            m.insert(
                "key".to_string(),
                business.get("key").cloned().unwrap_or(JsonValue::Null),
            );
            m.insert(
                "name".to_string(),
                business.get("name").cloned().unwrap_or(JsonValue::Null),
            );
            m.insert(
                "typeSlug".to_string(),
                business
                    .get("typeSlug")
                    .cloned()
                    .unwrap_or(JsonValue::Null),
            );
            m.insert("failed".to_string(), jb(true));
            m.insert("unavailable".to_string(), js("streetFood"));
            let row = JsonValue::Object(m);
            out_cap.push(row.clone());
            out_dem.push(row);
            continue;
        }
        let bkey = business.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let building_obj = buildings.get(bkey).copied();
        let opening = building_obj
            .map(|b| open_hours(save, b))
            .unwrap_or_else(|| vec![Vec::new(); 7]);
        let issues = mod_staffing_issues(
            save,
            business,
            building_obj,
            staff,
            Some(&opening),
            mod_rules,
        );
        if !issues.is_empty() {
            let blocked = mod_staffing_blocked(business, &issues);
            out_cap.push(blocked.clone());
            out_dem.push(blocked);
            continue;
        }

        let pool: Vec<&Person> = site_pool(&world.people, bkey, &world.bench)
            .into_iter()
            .filter(|p| usable(p, Some(FACTORY_SKILL), "serve"))
            .collect();
        let workers: Vec<f64> = staff
            .iter()
            .filter(|p| {
                staff_addr(p).is_some_and(|a| site_key(Some(&a)) == bkey)
                    && p.get("skill").and_then(|v| v.as_str()) == Some(FACTORY_SKILL)
            })
            .map(|p| p.get("daily").and_then(|v| v.as_f64()).unwrap_or(0.0))
            .collect();
        let wage_day = if !workers.is_empty() {
            money(py_sum_f64(workers.iter().copied()) / (workers.len() as f64))
        } else {
            0.0
        };

        let mut rows: HashMap<&str, Option<(JsonValue, Vec<IdVal>)>> = HashMap::new();
        for mode in SIZING_MODES {
            if mode == "dem"
                && site
                    .get("lines")
                    .and_then(|v| v.as_array())
                    .is_some_and(|ls| ls.iter().any(|l| json_truthy(l.get("demandApproximate"))))
            {
                let mut m = Map::new();
                m.insert("key".to_string(), js(bkey));
                m.insert(
                    "s".to_string(),
                    site.get("s").cloned().unwrap_or(JsonValue::Null),
                );
                m.insert(
                    "name".to_string(),
                    business.get("name").cloned().unwrap_or(JsonValue::Null),
                );
                m.insert("failed".to_string(), jb(true));
                m.insert("unavailable".to_string(), js("demandApproximate"));
                rows.insert(mode, Some((JsonValue::Object(m), Vec::new())));
                continue;
            }
            let cur_hours = factory_hours(site, mode);
            let twin = SIZING_MODES
                .iter()
                .copied()
                .find(|&other| rows.contains_key(other) && factory_hours(site, other) == cur_hours);
            let res = if let Some(tw) = twin {
                rows[tw].clone()
            } else {
                factory_site_plan(
                    save,
                    building_obj,
                    site,
                    business,
                    posts,
                    &pool,
                    &world.people,
                    mode,
                    &label,
                    names,
                    wage_day,
                    &world.state,
                )
            };
            rows.insert(mode, res);
        }

        let mut drawn: HashSet<IdVal> = HashSet::new();
        for mode in SIZING_MODES {
            if let Some(Some((mut row, took))) = rows.remove(mode) {
                if !json_truthy(row.get("failed"))
                    && let Some(obj) = row.as_object_mut()
                {
                    obj.shift_remove("placed");
                    obj.shift_remove("shortHours");
                }
                drawn.extend(took);
                if mode == "cap" {
                    out_cap.push(row);
                } else {
                    out_dem.push(row);
                }
            }
        }
        world.bench.retain(|pid| !drawn.contains(pid));
    }

    let mut out = Map::new();
    out.insert("cap".to_string(), JsonValue::Array(out_cap));
    out.insert("dem".to_string(), JsonValue::Array(out_dem));
    JsonValue::Object(out)
}

fn office_always_on(computers: usize, door: i64) -> usize {
    let wanted = ((OFFICE_ALWAYS_ON * door) as f64 / (OFFICE_FULL_DOOR as f64) + 0.5).floor() as i64;
    computers.min(wanted.max(1) as usize)
}

fn office_runs(
    computers: usize,
    open_slots: &[Vec<[i64; 2]>],
    door: i64,
) -> (BTreeMap<usize, [u32; 7]>, usize) {
    if computers == 0 {
        return (BTreeMap::new(), 0);
    }
    let always = office_always_on(computers, door);
    let mut opened = [0u32; 7];
    for (wd, open_day) in opened.iter_mut().enumerate() {
        if let Some(day) = open_slots.get(wd) {
            for &[start, end] in day {
                *open_day |= range_mask(start.max(0), end.min(24));
            }
        }
    }
    if opened.iter().all(|&m| m == 0) {
        opened = [(1u32 << 24) - 1; 7];
    }
    let day_mask = range_mask(OFFICE_DAY.0, OFFICE_DAY.1);
    let all_mask = (1u32 << 24) - 1;
    let weekend = computers.div_ceil(2);
    let mut runs = BTreeMap::new();
    for index in 0..computers {
        let mut week = [0u32; 7];
        for wd in 0..7 {
            let hours = if index < always {
                all_mask
            } else if !is_weekend(wd) || index < weekend {
                day_mask
            } else {
                0
            };
            week[wd] = hours & opened[wd];
        }
        if week.iter().any(|&m| m != 0) {
            runs.insert(index, week);
        }
    }
    (runs, always)
}

fn office_recent(save: &Save, building_obj: u32) -> [[Vec<f64>; 24]; 7] {
    let today = save.root_i64("Day");
    let mut recent: [[Vec<f64>; 24]; 7] = std::array::from_fn(|_| std::array::from_fn(|_| Vec::new()));
    let mut days: Vec<(i64, u32)> = Vec::new();
    for entry in save.prop_items(building_obj, "orderHistory") {
        if entry.tag != TAG_OBJ {
            continue;
        }
        if let Some(day_num) = save.prop_i64(entry.payload, "dayNumber")
            && today.is_none_or(|t| day_num < t)
        {
            days.push((day_num, entry.payload));
        }
    }
    days.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (day_num, payload) in days {
        let wd = day_num.rem_euclid(7) as usize;
        for report in save.prop_items(payload, "hourReports") {
            if report.tag != TAG_OBJ {
                continue;
            }
            if let Some(hour) = save.prop_i64(report.payload, "hour")
                && (0..24).contains(&hour)
            {
                let cell = &mut recent[wd][hour as usize];
                if cell.len() < 2 {
                    let c = save.prop_f64(report.payload, "customers").unwrap_or(0.0);
                    cell.push(c);
                }
            }
        }
    }
    recent
}

fn office_need(
    grid: &GridData,
    skill: &str,
    runs: &BTreeMap<usize, [u32; 7]>,
    run: i64,
    daily: Option<&[[f64; 24]; 7]>,
    recent: &[[Vec<f64>; 24]; 7],
) -> (HashMap<Option<String>, NeedEntry>, bool) {
    let sk_opt = Some(skill.to_string());
    let mut patched = grid.clone();
    if let Some(first_role) = patched.roles.first().cloned() {
        patched.roles = vec![GridRole {
            key: sk_opt.clone(),
            skill: sk_opt.clone(),
            label: first_role.label,
            counters: first_role.counters,
            station_count: first_role.station_count,
        }];
    }
    let mut measured = run_measured(&patched, run, daily);
    for wd in 0..7 {
        for h in 0..24 {
            let v = measured.customers[wd][h];
            measured.customers[wd][h] = match (grid.customers[wd][h], v) {
                (Some(_), Some(val)) if val != 0.0 || grid.effective[wd][h] > 0.0 => Some(val),
                _ => None,
            };
        }
    }
    let mut rates_map: HashMap<Option<String>, Vec<f64>> = HashMap::new();
    rates_map.insert(
        sk_opt.clone(),
        vec![OFFICE_POST_RATE as f64; grid.stations.len()],
    );
    let mut need = need_curve(&measured, None, None, Some(&rates_map));
    let entry = need.get_mut(&sk_opt).unwrap();
    let opened = if grid.open.iter().any(|d| !d.is_empty()) {
        grid.open.clone()
    } else {
        all_day_open()
    };
    let mut demand_based = false;
    'chk: for wd in 0..7 {
        for &[a, z] in &opened[wd] {
            for h in a.max(0)..z.min(24) {
                if entry.basis[wd][h as usize] != "none" {
                    demand_based = true;
                    break 'chk;
                }
            }
        }
    }
    let station_cap = grid.stations.len() as i64;
    for wd in 0..7 {
        let mut hours_mask = 0u32;
        for &[a, z] in &opened[wd] {
            hours_mask |= range_mask(a.max(0), z.min(24));
        }
        for h in 0..24 {
            let current = (grid.effective[wd][h] / (OFFICE_POST_RATE as f64)).ceil() as i64;
            if (hours_mask & (1u32 << (h as u32))) == 0 {
                entry.need[wd][h] = 0;
                entry.basis[wd][h] = "closed";
            } else if entry.basis[wd][h] == "none" {
                let bit = 1u32 << (h as u32);
                let default = runs.values().filter(|days| (days[wd] & bit) != 0).count() as i64;
                entry.need[wd][h] = station_cap.min(if demand_based {
                    entry.need[wd][h].max(default).max(current)
                } else {
                    default
                });
                entry.basis[wd][h] = "office";
            } else {
                let latest: Vec<i64> = recent[wd][h]
                    .iter()
                    .map(|&c| (c / (OFFICE_POST_RATE as f64)).ceil() as i64)
                    .collect();
                let max_latest = latest.iter().copied().max().unwrap_or(0);
                let cut = entry.basis[wd][h] == "measured"
                    && latest.len() == 2
                    && max_latest <= current - OFFICE_CUT_GAP
                    && (max_latest as f64) < AT_CAP * ((current - 1) as f64);
                entry.need[wd][h] = station_cap.min(if cut {
                    max_latest + 1
                } else {
                    entry.need[wd][h].max(current)
                });
            }
        }
    }
    if !demand_based {
        entry.stations = Some(runs.clone());
    }
    (need, demand_based)
}

fn unrepresentable(save: &Save, building_obj: u32) -> i64 {
    let mut bad = 0i64;
    for scheduled in save.prop_items(building_obj, "scheduleDays") {
        if scheduled.tag != TAG_OBJ {
            continue;
        }
        for shift in save.prop_items(scheduled.payload, "workShifts") {
            if shift.tag != TAG_OBJ {
                continue;
            }
            let start = save
                .prop_deref(shift.payload, "startingHour")
                .filter(|v| matches!(v.tag, TAG_I32 | TAG_I64 | TAG_BOOL))
                .and_then(|v| {
                    if v.tag == TAG_BOOL {
                        Some(if v.payload != 0 { 1 } else { 0 })
                    } else {
                        save.value_as_i64(v)
                    }
                });
            let end = save
                .prop_deref(shift.payload, "endingHour")
                .filter(|v| matches!(v.tag, TAG_I32 | TAG_I64 | TAG_BOOL))
                .and_then(|v| {
                    if v.tag == TAG_BOOL {
                        Some(if v.payload != 0 { 1 } else { 0 })
                    } else {
                        save.value_as_i64(v)
                    }
                });
            match (start, end) {
                (Some(s), Some(e)) if 0 <= s && s < e && e <= 24 => {}
                _ => bad += 1,
            }
        }
    }
    bad
}

fn mod_office_fallback_issue(
    mod_rules: &ModRules,
    addr: Option<&(String, i64)>,
    need: &HashMap<Option<String>, NeedEntry>,
    skill: &str,
) -> bool {
    if mod_rules.report("rlo").is_none() {
        return false;
    }
    let Some(entry) = need.get(&Some(skill.to_string())) else {
        return false;
    };
    if !entry.basis.iter().any(|day| day.contains(&"office")) {
        return false;
    }
    let status = mod_rules.module_status("rlo", "interiors");
    if status == "disabled" {
        return false;
    }
    if status != "ready" {
        return true;
    }
    let Some((st, num)) = addr else {
        return true;
    };
    let site = mod_rules
        .data("rlo", "interiors")
        .and_then(|d| d.get("sites"))
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .rev()
                .find(|row| ModRules::address(row).is_some_and(|(s, n)| s == *st && n == *num))
        });
    match site {
        None => true,
        Some(s) => s.get("officeBoostThousandths").and_then(|v| v.as_i64()) != Some(0),
    }
}

#[allow(clippy::too_many_arguments)]
fn office_site_plan(
    save: &Save,
    names: &Names,
    business: &JsonValue,
    building_obj: u32,
    grid: &GridData,
    skill: &str,
    pool: &[&Person],
    people: &HashMap<IdVal, Person>,
    bench: &[IdVal],
    state: &mut HashMap<IdVal, WeekState>,
    mod_rules: &ModRules,
    caps: &HashMap<String, BTreeMap<String, i64>>,
    every_open: bool,
) -> (JsonValue, Vec<IdVal>) {
    let label = label_str(names, skill);
    let sk_opt = Some(skill.to_string());
    let stations: Vec<GridStation> = grid
        .stations
        .iter()
        .map(|s| GridStation {
            id: s.id.clone(),
            slug: s.slug.clone(),
            name: s.name.clone(),
            skill: sk_opt.clone(),
            role: sk_opt.clone(),
            rate: OFFICE_POST_RATE as f64,
            rate_json: ji(OFFICE_POST_RATE),
        })
        .collect();
    let type_slug = business
        .get("typeSlug")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let addr = address_of(save, building_obj);
    let office_capacity = if let Some((ref st, num)) = addr
        && mods::ee_office(save, (st.as_str(), num), type_slug).is_some()
    {
        let baseline = mod_rules
            .buildings
            .get(&(st.clone(), num))
            .and_then(|r| size_cap(r, caps));
        Some(mod_rules.office_capacity(
            save,
            (st.as_str(), num),
            type_slug,
            baseline.unwrap_or(grid.door),
        ))
    } else {
        None
    };

    let default_computers = match office_capacity {
        Some(cap) => stations.len().min(cap.max(0) as usize),
        None => stations.len(),
    };
    let (runs, always) = office_runs(
        default_computers,
        &grid.open,
        office_capacity.unwrap_or(grid.door),
    );
    let slots_open = if every_open || grid.open.iter().any(|d| !d.is_empty()) {
        grid.open.clone()
    } else {
        all_day_open()
    };

    let (mut need, demand_based) = if every_open {
        let mut need_grid = [[0i64; 24]; 7];
        let mut basis_grid = [["closed"; 24]; 7];
        for wd in 0..7 {
            for h in 0..24 {
                let h64 = h as i64;
                let is_open = slots_open
                    .get(wd)
                    .is_some_and(|day| day.iter().any(|&[a, z]| a <= h64 && h64 < z));
                if is_open {
                    need_grid[wd][h] = stations.len() as i64;
                    basis_grid[wd][h] = "open";
                }
            }
        }
        let mut map = HashMap::new();
        map.insert(
            sk_opt.clone(),
            NeedEntry {
                need: need_grid,
                basis: basis_grid,
                stations: None,
            },
        );
        (map, false)
    } else {
        let run = days_open(save, building_obj);
        let daily = if run >= DEMAND_RUN_DAYS {
            Some(open_day_average(save, building_obj, &slots_open))
        } else {
            None
        };
        let recent = office_recent(save, building_obj);
        office_need(grid, skill, &runs, run, daily.as_ref(), &recent)
    };

    if !every_open
        && let Some(cap) = office_capacity
        && let Some(entry) = need.get_mut(&sk_opt)
    {
        for day in &mut entry.need {
            for cell in day.iter_mut() {
                *cell = (*cell).min(cap);
            }
        }
        if cap == 0 {
            entry.stations = Some(BTreeMap::new());
        }
    }
    if !every_open && mod_office_fallback_issue(mod_rules, addr.as_ref(), &need, skill) {
        return (
            mod_staffing_blocked(
                business,
                &["office-unread-hours-with-mod-demand".to_string()],
            ),
            Vec::new(),
        );
    }

    let replaces = demand_based || every_open;
    let fake = GridData {
        key: grid.key.clone(),
        customers: [[None; 24]; 7],
        weeks: [0; 7],
        thin: [false; 7],
        effective: [[0.0; 24]; 7],
        door: grid.door,
        roles: vec![GridRole {
            key: sk_opt.clone(),
            skill: sk_opt.clone(),
            label: js(label.clone()),
            counters: (stations.len() as i64 * OFFICE_POST_RATE) as f64,
            station_count: stations.len(),
        }],
        stations: stations.clone(),
        open: slots_open.clone(),
        unstaffable: Vec::new(),
    };
    let usable_bench: Vec<IdVal> = bench
        .iter()
        .filter(|pid| people.get(*pid).is_some_and(|p| usable(p, Some(skill), "serve")))
        .cloned()
        .collect();
    let station_slugs: HashMap<IdVal, Option<String>> = stations
        .iter()
        .map(|s| (s.id.clone(), s.slug.clone()))
        .collect();
    let current = current_roster(save, building_obj, &station_slugs);
    let owned: HashSet<IdVal> = stations.iter().map(|s| s.id.clone()).collect();
    let retained: Vec<CurrentShift> = current
        .list
        .iter()
        .filter(|r| !owned.contains(&r.station) || r.kind != "serve")
        .cloned()
        .collect();
    let place_current: Vec<CurrentShift> = if replaces {
        current
            .list
            .iter()
            .filter(|r| owned.contains(&r.station) && r.kind == "serve")
            .cloned()
            .collect()
    } else {
        current.list.clone()
    };
    let groups = station_groups_id(save, building_obj);
    let bkey = business.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let opts = PlaceWeekOpts {
        groups: Some(&groups),
        current: &place_current,
        hires: true,
        fixed: if replaces { &retained } else { &[] },
        keep: replaces,
        layered: false,
    };
    let mut week = place_week(
        &fake,
        &need,
        &slots_open,
        &[],
        pool,
        people,
        bkey,
        &usable_bench,
        state,
        &opts,
    );
    if replaces {
        let mut worked: HashSet<IdVal> = week
            .shifts
            .iter()
            .filter_map(|s| s.employee.clone())
            .collect();
        for r in &retained {
            if let Some(ref emp) = r.employee {
                worked.insert(emp.clone());
            }
        }
        let spare_ids = in_order_ids(
            pool.iter()
                .filter(|p| p.addr.is_some() && !worked.contains(&p.id))
                .map(|p| &p.id),
        );
        let spare_skills: HashMap<IdVal, Vec<Option<String>>> = spare_ids
            .iter()
            .map(|pid| (pid.clone(), vec![sk_opt.clone()]))
            .collect();
        let spare_len = spare_ids.len() as i64;
        week.spare_ids = spare_ids;
        week.spare_skills = spare_skills;
        let have_addr = pool.iter().filter(|p| p.addr.is_some()).count() as i64;
        let head = week
            .headcount
            .entry(sk_opt.clone())
            .or_insert_with(|| HeadcountEntry {
                kind: "serve".to_string(),
                needed: 0,
                min: 0,
                max: 0,
                have: have_addr,
                spare: 0,
                hire: 0,
                hire_hours: 0,
                hire_hours_is_float: false,
            });
        head.spare = spare_len;
        let all_wages: HashMap<IdVal, f64> = people
            .iter()
            .map(|(pid, p)| (pid.clone(), p.wage))
            .collect();
        week.weekly += current_cost(&retained, &all_wages);
    }

    let bad = unrepresentable(save, building_obj);
    let table_posts: Vec<TablePost> = stations
        .iter()
        .map(|s| TablePost {
            id: s.id.clone(),
            name: s.name.clone(),
            skill: s.skill.clone(),
            slug: s.slug.clone(),
            rate: s.rate_json.clone(),
        })
        .collect();
    let mut station_ids: Vec<IdVal> = week.shifts.iter().map(|s| s.station.clone()).collect();
    station_ids.extend(current.list.iter().map(|r| r.station.clone()));
    let mut person_ids: Vec<IdVal> = Vec::new();
    for r in &current.list {
        if let Some(ref e) = r.employee {
            person_ids.push(e.clone());
        }
    }
    collect_week_people(&week, &mut person_ids);
    let table = index_table(&table_posts, &station_ids, &person_ids, people);

    let wage_of: HashMap<IdVal, f64> = people
        .iter()
        .filter(|(_, p)| p.addr.is_some() && p.site.as_deref() == Some(bkey))
        .map(|(pid, p)| (pid.clone(), p.wage))
        .collect();
    let cost_current = money(current_cost(&current.list, &wage_of));
    let mut fields = plan_fields(&week, &table, names, people, cost_current, 0.0);
    if every_open {
        fields.shift_remove("need");
        fields.shift_remove("basis");
    }
    if !replaces {
        fields.shift_remove("basis");
    }

    let staffed_computers = need
        .get(&sk_opt)
        .and_then(|e| e.need.iter().flat_map(|d| d.iter()).copied().max())
        .unwrap_or(0);

    let mut role_m = Map::new();
    role_m.insert("skill".to_string(), js(skill));
    role_m.insert("label".to_string(), js(label.clone()));
    role_m.insert(
        "stations".to_string(),
        JsonValue::Array(
            stations
                .iter()
                .map(|s| ji(table.station[&s.id] as i64))
                .collect(),
        ),
    );

    let mut cur_map = Map::new();
    cur_map.insert("shifts".to_string(), ji(current.shifts as i64));
    cur_map.insert("fragments".to_string(), ji(current.fragments as i64));
    cur_map.insert(
        "list".to_string(),
        JsonValue::Array(
            current
                .list
                .iter()
                .map(|r| {
                    shift_row_json(
                        r.wd,
                        &r.station,
                        r.from,
                        r.to,
                        r.employee.as_ref(),
                        &r.kind,
                        &table,
                    )
                })
                .collect(),
        ),
    );

    let mut out = Map::new();
    out.insert("key".to_string(), js(bkey));
    out.insert(
        "name".to_string(),
        business.get("name").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert("typeSlug".to_string(), js(type_slug));
    out.insert("skill".to_string(), js(skill));
    out.insert("label".to_string(), js(label));
    out.insert("alwaysOn".to_string(), ji(always as i64));
    if every_open {
        out.insert("variant".to_string(), js("open"));
    } else if demand_based {
        out.insert("demandBased".to_string(), jb(true));
    }
    if bad > 0 {
        out.insert("unrepresentable".to_string(), ji(bad));
    }
    out.insert("computers".to_string(), ji(stations.len() as i64));
    out.insert("staffedComputers".to_string(), ji(staffed_computers));
    out.insert("open".to_string(), open_hours_to_json(&slots_open));
    out.insert("openAllHours".to_string(), jb(false));
    out.insert("stations".to_string(), JsonValue::Array(table.stations));
    out.insert("people".to_string(), JsonValue::Array(table.people));
    out.insert("roles".to_string(), JsonValue::Array(vec![JsonValue::Object(role_m)]));
    for (k, v) in fields {
        out.insert(k, v);
    }
    out.insert("current".to_string(), JsonValue::Object(cur_map));

    (JsonValue::Object(out), week.took)
}

#[allow(clippy::too_many_arguments)]
pub fn office_staffing(
    save: &Save,
    names: &Names,
    _static_data: &StaticData,
    businesses: &[JsonValue],
    grids: &[JsonValue],
    staff: &[JsonValue],
    world: &mut PlanWorld,
    mod_rules: &ModRules,
) -> Vec<JsonValue> {
    let by_key: HashMap<&str, &JsonValue> = businesses
        .iter()
        .filter_map(|b| b.get("key").and_then(|v| v.as_str()).map(|k| (k, b)))
        .collect();
    let mut buildings: HashMap<String, u32> = HashMap::new();
    for reg in save.root_items("BuildingRegistrations") {
        if reg.tag == TAG_OBJ
            && save.prop_bool(reg.payload, "RentedByPlayer") == Some(true)
            && let Some(addr) = address_of(save, reg.payload)
        {
            buildings.insert(site_key(Some(&addr)), reg.payload);
        }
    }
    let people = &world.people;
    let state = &mut world.state;
    let mut bench = world.bench.clone();
    let caps = door_caps(names);

    let mut offices: Vec<(&JsonValue, u32, GridData)> = Vec::new();
    for g in grids {
        let Some(key) = g.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(&biz) = by_key.get(key) else {
            continue;
        };
        if biz.get("status").and_then(|v| v.as_str()) != Some("office") {
            continue;
        }
        let Some(&b_obj) = buildings.get(key) else {
            continue;
        };
        offices.push((biz, b_obj, GridData::from_json(g)));
    }
    offices.sort_by(|a, b| {
        let na = a.0.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let nb = b.0.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let ka = a.0.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let kb = b.0.get("key").and_then(|v| v.as_str()).unwrap_or("");
        na.cmp(nb).then_with(|| ka.cmp(kb))
    });

    let mut out: Vec<JsonValue> = Vec::new();
    for (business, building_obj, grid) in offices {
        let opening = open_hours(save, building_obj);
        let issues = mod_staffing_issues(
            save,
            business,
            Some(building_obj),
            staff,
            Some(&opening),
            mod_rules,
        );
        if !issues.is_empty() {
            out.push(mod_staffing_blocked(business, &issues));
            continue;
        }
        let type_slug = business
            .get("typeSlug")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let Some(skill) = assign_skills(type_slug).and_then(|s| s.first().copied()) else {
            continue;
        };
        if grid.stations.is_empty() {
            continue;
        }
        let bkey = business.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let pool: Vec<&Person> = site_pool(people, bkey, &bench)
            .into_iter()
            .filter(|p| usable(p, Some(skill), "serve"))
            .collect();
        let mut scratch: HashMap<IdVal, WeekState> = pool
            .iter()
            .map(|p| (p.id.clone(), state[&p.id].clone()))
            .collect();
        let (mut row, took) = office_site_plan(
            save,
            names,
            business,
            building_obj,
            &grid,
            skill,
            &pool,
            people,
            &bench,
            &mut scratch,
            mod_rules,
            &caps,
            false,
        );
        if !json_truthy(row.get("failed")) && grid.open.iter().any(|d| !d.is_empty()) {
            let reserved: HashSet<&IdVal> = took.iter().collect();
            let open_pool: Vec<&Person> = pool
                .iter()
                .copied()
                .filter(|p| p.addr.is_some() || reserved.contains(&p.id))
                .collect();
            let mut open_state: HashMap<IdVal, WeekState> = open_pool
                .iter()
                .map(|p| (p.id.clone(), state[&p.id].clone()))
                .collect();
            let open_bench: Vec<IdVal> = bench
                .iter()
                .filter(|pid| reserved.contains(pid))
                .cloned()
                .collect();
            let (open_row, _) = office_site_plan(
                save,
                names,
                business,
                building_obj,
                &grid,
                skill,
                &open_pool,
                people,
                &open_bench,
                &mut open_state,
                mod_rules,
                &caps,
                true,
            );
            if let Some(obj) = row.as_object_mut() {
                obj.insert("openCover".to_string(), open_row);
            }
        }
        for (pid, entry) in scratch {
            state.insert(pid, entry);
        }
        let taken: HashSet<IdVal> = took.into_iter().collect();
        bench.retain(|pid| !taken.contains(pid));
        out.push(row);
    }
    world.bench = bench;
    out
}
