use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::msg::WEEKDAYS;
use crate::save::arena::{Save, TAG_OBJ};
use crate::save::names::Names;

use super::super::history::History;
use super::super::util::{
    FEED_SETTLED, FEED_SLACK, FIT_TIGHT, LIMIT_SLACK, LINE_STARVED, MIN_TRADE_DAYS, PILE_DAYS,
    SHIPPED_WINDOW, SIZING_MODES, STAFF_CRITICAL, STATION_SHIFT, SUPPLY_MARGIN, WS_PREFIX,
    address_of, fit, item_instances, jb, jf, ji, js, py_round, py_round_int, recipe_item_by_id,
    site_key,
};
use super::common::{
    EatsByMode, LINE_FULL_SLACK, OrderedMap, Pair, STAFF_HOURS_INT, ceil_ten, in_order_str,
    json_f64, json_i64, json_str, off_hours, prop_json_or_null, py_casefold, station_name,
    switched_off,
};
use super::flow::{DemEats, DemandSizing, EdgesMap};
use super::imports::{
    ContractRec, ImportSupply, import_setting, level_name, raise_import_supply,
};
use super::DeliveryLog;

pub fn take_posts(factories: &mut JsonValue) -> HashMap<String, Vec<JsonValue>> {
    let mut posts = HashMap::new();
    let Some(sites) = factories
        .as_object_mut()
        .and_then(|f| f.get_mut("sites"))
        .and_then(|v| v.as_array_mut())
    else {
        return posts;
    };
    for site in sites.iter_mut() {
        let Some(site_obj) = site.as_object_mut() else {
            continue;
        };
        let s = site_obj.get("s").and_then(|v| v.as_i64()).unwrap_or(0);
        if let Some(lines) = site_obj.get_mut("lines").and_then(|v| v.as_array_mut()) {
            for (i, line) in lines.iter_mut().enumerate() {
                let popped = line
                    .as_object_mut()
                    .and_then(|o| o.shift_remove("_posts"))
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                posts.insert(format!("line:{s}:{i}"), popped);
            }
        }
        if let Some(unnamed) = site_obj.get_mut("unnamed").and_then(|v| v.as_array_mut()) {
            for (i, line) in unnamed.iter_mut().enumerate() {
                let popped = line
                    .as_object_mut()
                    .and_then(|o| o.shift_remove("_posts"))
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                posts.insert(format!("unnamed:{s}:{i}"), popped);
            }
        }
        let off = site_obj
            .shift_remove("_offPosts")
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        posts.insert(format!("off:{s}"), off);
    }
    posts
}

pub fn depot_routes(
    route_only: &HashMap<(String, String), (f64, bool, f64)>,
    index: &HashMap<String, usize>,
) -> JsonValue {
    let mut items: Vec<(&Pair, &(f64, bool, f64))> = route_only.iter().collect();
    items.sort_by(|a, b| a.0.cmp(b.0));
    let mut out: OrderedMap<usize, Map<String, JsonValue>> = OrderedMap::new();
    for ((key, slug), &(routed_week, covered, draw_week)) in items {
        if let Some(&s) = index.get(key) {
            let mut m = Map::new();
            m.insert("routed".to_string(), ji(py_round_int(routed_week)));
            m.insert("covered".to_string(), jb(covered));
            m.insert("drawWeek".to_string(), ji(py_round_int(draw_week)));
            out.entry_or_insert_with(s, Map::new)
                .insert(slug.clone(), JsonValue::Object(m));
        }
    }
    let mut root = Map::new();
    for (s, m) in out {
        root.insert(s.to_string(), JsonValue::Object(m));
    }
    JsonValue::Object(root)
}

pub fn depot_flow(
    imports: &OrderedMap<(String, String), ImportSupply>,
    configured: &OrderedMap<(String, String), Vec<ContractRec>>,
    routed: &HashMap<(String, String), (f64, bool, f64)>,
    index: &HashMap<String, usize>,
) -> JsonValue {
    let mut depots: OrderedMap<usize, Map<String, JsonValue>> = OrderedMap::new();
    for ((depot, slug), supply) in imports.iter() {
        if let Some(&s) = index.get(depot) {
            let (routed_week, covered, draw_week) = routed
                .get(&(depot.clone(), slug.clone()))
                .copied()
                .unwrap_or((0.0, false, 0.0));
            let mut m = Map::new();
            m.insert("weekly".to_string(), ji(supply.weekly));
            m.insert("pausedWeekly".to_string(), ji(supply.paused_weekly));
            m.insert("routed".to_string(), ji(py_round_int(routed_week)));
            m.insert("covered".to_string(), jb(covered));
            m.insert("drawWeek".to_string(), ji(py_round_int(draw_week)));
            for (k, v) in import_setting(supply) {
                m.insert(k, v);
            }
            depots
                .entry_or_insert_with(s, Map::new)
                .insert(slug.clone(), JsonValue::Object(m));
        }
    }
    for ((depot, slug), contracts) in configured.iter() {
        if let Some(&s) = index.get(depot) {
            let smart_indices: Vec<usize> = contracts
                .iter()
                .enumerate()
                .filter(|(_, c)| c.smart)
                .map(|(i, _)| i)
                .collect();
            let named_idx = smart_indices
                .iter()
                .copied()
                .find(|&i| contracts[i].active)
                .or_else(|| smart_indices.first().copied());
            let named = named_idx.map(|i| &contracts[i]);
            let group_indices: Vec<usize> = match named {
                Some(n) => contracts
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.active == n.active)
                    .map(|(i, _)| i)
                    .collect(),
                None => Vec::new(),
            };
            let level_at = named_idx.and_then(|ni| group_indices.iter().position(|&gi| gi == ni));
            let pass_arr: Vec<JsonValue> = group_indices
                .iter()
                .map(|&gi| {
                    let c = &contracts[gi];
                    let mut pm = Map::new();
                    pm.insert("amount".to_string(), ji(c.amount));
                    pm.insert("smart".to_string(), jb(c.smart));
                    JsonValue::Object(pm)
                })
                .collect();
            let lname = match named {
                Some(n) => level_name(contracts, Some(&n.importer), Some(n.order)),
                None => JsonValue::Null,
            };
            let mut m = Map::new();
            m.insert("weekly".to_string(), ji(0));
            m.insert("pausedWeekly".to_string(), ji(0));
            m.insert("zeroOnly".to_string(), jb(true));
            m.insert("smart".to_string(), jb(named.is_some()));
            m.insert(
                "target".to_string(),
                named.map(|n| ji(n.amount)).unwrap_or(JsonValue::Null),
            );
            m.insert("plain".to_string(), ji(0));
            m.insert("plainAfter".to_string(), ji(0));
            m.insert("plainBefore".to_string(), ji(0));
            m.insert(
                "levelImporter".to_string(),
                named
                    .map(|n| js(n.importer.clone()))
                    .unwrap_or(JsonValue::Null),
            );
            m.insert(
                "levelId".to_string(),
                named.map(|n| n.id.clone()).unwrap_or(JsonValue::Null),
            );
            m.insert("levelName".to_string(), lname);
            m.insert(
                "levelAt".to_string(),
                level_at.map(|a| ji(a as i64)).unwrap_or(JsonValue::Null),
            );
            m.insert("pass".to_string(), JsonValue::Array(pass_arr));
            m.insert("arrivedLastWeek".to_string(), ji(0));
            m.insert(
                "contracts".to_string(),
                JsonValue::Array(contracts.iter().map(ContractRec::to_json).collect()),
            );
            depots
                .entry_or_insert_with(s, Map::new)
                .insert(slug.clone(), JsonValue::Object(m));
        }
    }
    let mut root = Map::new();
    for (s, m) in depots {
        root.insert(s.to_string(), JsonValue::Object(m));
    }
    JsonValue::Object(root)
}

pub fn recipe_identity(
    rid: Option<&str>,
    station: &str,
    recipes: &Map<String, JsonValue>,
    chosen: &Map<String, JsonValue>,
) -> (Option<String>, Option<&'static str>) {
    let Some(rid_s) = rid.filter(|s| !s.is_empty()) else {
        return (None, None);
    };
    let candidates: [(Option<&str>, &'static str); 2] = [
        (recipe_item_by_id(rid_s), "table"),
        (chosen.get(rid_s).and_then(|v| v.as_str()), "you"),
    ];
    for (slug_opt, basis) in candidates {
        if let Some(slug) = slug_opt
            && let Some(rec) = recipes.get(slug)
            && rec.get("workstation").and_then(|v| v.as_str()) == Some(station)
        {
            return (Some(slug.to_string()), Some(basis));
        }
    }
    (None, None)
}

#[derive(Clone, Debug)]
struct PostedMachine {
    slot: i64,
    id: JsonValue,
    id_str: String,
    days: [i64; 7],
    running: bool,
}

fn json_py_str(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => "None".to_string(),
        JsonValue::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        JsonValue::String(s) => s.clone(),
        JsonValue::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn line_hours(
    posted_in: &[PostedMachine],
    machines: i64,
    rate: f64,
    dem_makes: f64,
    basis: &str,
) -> Map<String, JsonValue> {
    let mut posted: Vec<PostedMachine> = posted_in.to_vec();
    posted.sort_by(|a, b| a.slot.cmp(&b.slot).then_with(|| a.id_str.cmp(&b.id_str)));
    let least = posted
        .iter()
        .min_by_key(|m| m.days.iter().sum::<i64>());
    let weekly: i64 = least.map(|m| m.days.iter().sum::<i64>()).unwrap_or(0);
    let now = weekly / 7;
    let thin = least.map(|m| {
        let mut min_v = m.days[0];
        let mut min_i = 0usize;
        for (idx, &d) in m.days.iter().enumerate().skip(1) {
            if d < min_v {
                min_v = d;
                min_i = idx;
            }
        }
        (min_v, min_i)
    });
    let mut dem: i64 = 24;
    if basis == "sales" && rate != 0.0 && machines != 0 {
        let raw = py_round(
            dem_makes * (1.0 + SUPPLY_MARGIN) / (rate * (machines as f64)),
            6,
        );
        dem = 24.min(raw.ceil() as i64);
    }

    let verdict = |need: i64| -> Map<String, JsonValue> {
        let mut vm = Map::new();
        if weekly < need * 7 {
            let level = if (weekly as f64) < ((need * 7) as f64) * STAFF_CRITICAL {
                "critical"
            } else {
                "warn"
            };
            vm.insert("status".to_string(), js("short"));
            vm.insert("why".to_string(), js("hours"));
            vm.insert("level".to_string(), js(level));
        } else {
            vm.insert("status".to_string(), js("covered"));
            vm.insert("why".to_string(), JsonValue::Null);
            vm.insert("level".to_string(), js("ok"));
            if now > need {
                vm.insert("lower".to_string(), ji(need));
            }
        }
        vm
    };

    let mut out = Map::new();
    out.insert("hoursNow".to_string(), ji(now));
    if let Some((min_h, min_wd)) = thin
        && min_h < now
    {
        let mut tm = Map::new();
        tm.insert("day".to_string(), js(&WEEKDAYS[min_wd][..3]));
        tm.insert("hours".to_string(), ji(min_h));
        out.insert("thinDay".to_string(), JsonValue::Object(tm));
    }
    let mut nh = Map::new();
    nh.insert("cap".to_string(), ji(24));
    nh.insert("dem".to_string(), ji(dem));
    out.insert("needHours".to_string(), JsonValue::Object(nh));
    out.insert("demBasis".to_string(), js(basis));
    out.insert(
        "running".to_string(),
        ji(posted.iter().filter(|m| m.running).count() as i64),
    );
    for (k, v) in verdict(24) {
        out.insert(k, v);
    }
    out.insert("dem".to_string(), JsonValue::Object(verdict(dem)));
    out.insert(
        "_posts".to_string(),
        JsonValue::Array(posted.iter().map(|m| m.id.clone()).collect()),
    );
    out
}

pub fn past_capacity(figure: f64, makes: f64) -> bool {
    py_round(figure, 6) > py_round(makes * (1.0 + LINE_FULL_SLACK), 6)
}

fn line_use(
    machines: i64,
    rate: f64,
    makes: f64,
    sold: Option<f64>,
    use_v: Option<f64>,
) -> Map<String, JsonValue> {
    let mut out = Map::new();
    let (Some(s), Some(u)) = (sold, use_v) else {
        out.insert("soldDay".to_string(), JsonValue::Null);
        out.insert("needDay".to_string(), JsonValue::Null);
        out.insert("production".to_string(), JsonValue::Null);
        return out;
    };
    let need = u * (1.0 + SUPPLY_MARGIN);
    out.insert("soldDay".to_string(), ji(py_round_int(py_round(s, 6))));
    out.insert("needDay".to_string(), ji(py_round_int(py_round(need, 6))));
    let each = rate * 24.0;
    let mut prod = Map::new();
    if each != 0.0 && past_capacity(need, makes) {
        let total = (machines + 1).max(py_round(need / each, 6).ceil() as i64);
        prod.insert("status".to_string(), js("short"));
        prod.insert(
            "level".to_string(),
            js(if past_capacity(u, makes) {
                "critical"
            } else {
                "warn"
            }),
        );
        prod.insert("more".to_string(), ji(total - machines));
        prod.insert(
            "makesWith".to_string(),
            ji(py_round_int((total as f64) * each)),
        );
    } else {
        prod.insert("status".to_string(), js("covered"));
        prod.insert("level".to_string(), js("ok"));
    }
    out.insert("production".to_string(), JsonValue::Object(prod));
    out
}

fn arrives(log: &DeliveryLog, key: &str, slug: &str) -> f64 {
    let empty_day: HashMap<i64, f64> = HashMap::new();
    let seen = log.in_by_day_at(key, slug).unwrap_or(&empty_day);
    let drawn: Vec<i64> = seen
        .iter()
        .filter(|&(_, &amt)| amt > 0.0)
        .map(|(&d, _)| d)
        .collect();
    if (drawn.len() as f64) >= (SHIPPED_WINDOW as f64) * FEED_SETTLED {
        return (log.received_per_day(key, slug).unwrap_or(0.0) - log.forwarded_per_day(key, slug))
            .max(0.0);
    }
    let Some(&last) = drawn.iter().max() else {
        return 0.0;
    };
    let out_amt = log
        .out_by_day_at(key, slug)
        .and_then(|m| m.get(&last).copied())
        .unwrap_or(0.0);
    (seen[&last] - out_amt).max(0.0)
}

fn line_limit(set_to: &[Option<i64>]) -> Option<i64> {
    if set_to.is_empty() || set_to.iter().any(|x| x.is_none()) {
        return None;
    }
    set_to.iter().filter_map(|&x| x).max()
}

fn make_ingredient_resolver(
    held: &HashMap<String, HashMap<String, i64>>,
    targets: &HashMap<(String, String), (i64, String)>,
    imports: &OrderedMap<(String, String), ImportSupply>,
    names: &Names,
) -> impl Fn(&JsonValue) -> String {
    let mut seen: HashSet<String> = HashSet::new();
    for lines in held.values() {
        for slug in lines.keys() {
            seen.insert(slug.clone());
        }
    }
    for (_, slug) in targets.keys() {
        seen.insert(slug.clone());
    }
    for (_, slug) in imports.keys() {
        seen.insert(slug.clone());
    }
    let mut by_label: HashMap<String, Vec<String>> = HashMap::new();
    let mut sorted_locale: Vec<(&String, &String)> = names.locale.iter().collect();
    sorted_locale.sort_by_key(|(k, _)| *k);
    for (slug, label) in sorted_locale {
        if slug.starts_with("ba:itemname_") {
            by_label
                .entry(label.clone())
                .or_default()
                .push(slug.clone());
        }
    }
    move |ing: &JsonValue| -> String {
        let slug = json_str(ing.get("slug"));
        if seen.contains(slug) {
            return slug.to_string();
        }
        let item = json_str(ing.get("item"));
        if let Some(alts) = by_label.get(item) {
            for alt in alts {
                if seen.contains(alt) {
                    return alt.clone();
                }
            }
        }
        slug.to_string()
    }
}

fn missing_inputs(
    log: &DeliveryLog,
    held: &HashMap<String, HashMap<String, i64>>,
    recipes: &Map<String, JsonValue>,
    resolve: &dyn Fn(&JsonValue) -> String,
    key: &str,
    slug: &str,
    keys: bool,
) -> Vec<String> {
    if log.received_per_day(key, "").is_none() {
        return Vec::new();
    }
    let Some(ings) = recipes
        .get(slug)
        .and_then(|r| r.get("ingredients"))
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ing in ings {
        let rslug = resolve(ing);
        let h = held
            .get(key)
            .and_then(|m| m.get(&rslug))
            .copied()
            .unwrap_or(0);
        if arrives(log, key, &rslug) == 0.0 && h == 0 {
            if keys {
                out.push(json_str(ing.get("slug")).to_string());
            } else {
                out.push(json_str(ing.get("item")).to_string());
            }
        }
    }
    out
}

fn import_behind(
    imports: &OrderedMap<(String, String), ImportSupply>,
    targets: &HashMap<(String, String), (i64, String)>,
    factory_keys: &HashSet<String>,
    start: &str,
    slug: &str,
) -> String {
    let mut site = start.to_string();
    let mut seen: HashSet<String> = HashSet::new();
    while factory_keys.contains(&site)
        && !imports.contains_key(&(site.clone(), slug.to_string()))
        && !seen.contains(&site)
    {
        seen.insert(site.clone());
        let behind = targets
            .get(&(site.clone(), slug.to_string()))
            .map(|(_, src)| src.clone());
        let Some(b) = behind.filter(|s| !s.is_empty()) else {
            break;
        };
        site = b;
    }
    site
}

fn unnamed_hours(machines_posted: &[PostedMachine]) -> Map<String, JsonValue> {
    let got = line_hours(machines_posted, 1, 1.0, 0.0, "none");
    let mut out = Map::new();
    out.insert(
        "hoursNow".to_string(),
        got.get("hoursNow").cloned().unwrap_or(ji(0)),
    );
    out.insert(
        "_posts".to_string(),
        got.get("_posts")
            .cloned()
            .unwrap_or_else(|| JsonValue::Array(Vec::new())),
    );
    out
}

fn rounded_together(exacts: &[f64]) -> Option<Vec<i64>> {
    let floors: Vec<i64> = exacts
        .iter()
        .map(|&e| py_round(e, 6).floor() as i64)
        .collect();
    let sum_exacts: f64 = exacts.iter().sum();
    let sum_floors: i64 = floors.iter().sum();
    let extra = py_round_int(sum_exacts) - sum_floors;
    let left: Vec<f64> = exacts
        .iter()
        .zip(floors.iter())
        .map(|(&e, &f)| e - (f as f64))
        .collect();
    let mut ranked: Vec<usize> = (0..exacts.len()).collect();
    ranked.sort_by(|&a, &b| left[b].total_cmp(&left[a]));
    if extra > 0
        && (extra as usize) < exacts.len()
        && (left[ranked[extra as usize - 1]] - left[ranked[extra as usize]]).abs() < 1e-4
    {
        return None;
    }
    let mut out = floors;
    let count = extra.max(0) as usize;
    for &i in ranked.iter().take(count) {
        out[i] += 1;
    }
    Some(out)
}

pub struct FactoryWalkArgs {
    pub makes: HashMap<&'static str, HashMap<Pair, f64>>,
    pub eats: EatsByMode,
    pub unknown: HashSet<Pair>,
}

pub struct FactoryWalkResult {
    pub routed: HashMap<(String, String), (f64, bool, f64)>,
    pub route_only: HashMap<(String, String), (f64, bool, f64)>,
}

pub struct FactoryOutput {
    pub json: JsonValue,
    pub ramp_at: HashMap<(String, String), BTreeSet<usize>>,
    pub approximate: HashSet<(String, String)>,
}

struct SwitchedOffRec {
    id: JsonValue,
    slot: i64,
    rid: Option<String>,
    station: String,
}

struct RosterEntry {
    slot: i64,
    hours: i64,
    off: JsonValue,
}

struct NeedWork {
    item: String,
    slug: String,
    per_day: f64,
    lines: Vec<String>,
    line_slugs: Vec<String>,
    staffed_day: f64,
    dem_day_f: f64,
    dem_day: i64,
    ramp: BTreeSet<usize>,
    ship_draw: f64,
    all_limit: bool,
    waiting_on: Vec<String>,
    waiting_on_slugs: Vec<String>,
    limited: bool,
    target: i64,
    source: Option<String>,
    from: Option<usize>,
    direct_import: bool,
    factory_import_site: Option<usize>,
    direct_weekly: Option<i64>,
    direct_need_val: JsonValue,
    warehouse_need_val: JsonValue,
    daily_need: f64,
    import_site: Option<usize>,
    known: bool,
    arrives_n: i64,
    stock: i64,
    depot_stock: i64,
    stalled: bool,
    first_fill: bool,
    json: Option<Map<String, JsonValue>>,
}

#[allow(clippy::too_many_arguments)]
pub fn factories<FW>(
    save: &Save,
    names: &Names,
    businesses: &[JsonValue],
    recipes: &Map<String, JsonValue>,
    index: &HashMap<String, usize>,
    held: &HashMap<String, HashMap<String, i64>>,
    targets: &HashMap<(String, String), (i64, String)>,
    imports: &OrderedMap<(String, String), ImportSupply>,
    configured: &OrderedMap<(String, String), Vec<ContractRec>>,
    edges: &EdgesMap,
    log: &DeliveryLog,
    day: i64,
    sizing: &mut DemandSizing<'_>,
    history: &mut History,
    character: &str,
    mut walk_fn: FW,
) -> FactoryOutput
where
    FW: FnMut(FactoryWalkArgs, &DemandSizing<'_>) -> FactoryWalkResult,
{
    type LineKey = (String, Option<String>);
    let mut machines: OrderedMap<String, OrderedMap<LineKey, i64>> = OrderedMap::new();
    let mut slots: HashMap<String, HashMap<LineKey, Vec<i64>>> = HashMap::new();
    let mut roster: HashMap<String, HashMap<LineKey, Vec<RosterEntry>>> = HashMap::new();
    let mut limits: HashMap<String, HashMap<LineKey, Vec<Option<i64>>>> = HashMap::new();
    let mut posted: HashMap<String, HashMap<LineKey, Vec<PostedMachine>>> = HashMap::new();
    let mut switched_off_map: HashMap<String, Vec<SwitchedOffRec>> = HashMap::new();

    for building in save.root_items("BuildingRegistrations") {
        if building.tag != TAG_OBJ {
            continue;
        }
        let bobj = building.payload;
        if !save.prop_bool(bobj, "RentedByPlayer").unwrap_or(false) {
            continue;
        }
        let addr = address_of(save, bobj);
        let key = site_key(addr.as_ref());
        if !index.contains_key(&key) {
            continue;
        }
        let mut posts: OrderedMap<String, (JsonValue, LineKey, i64)> = OrderedMap::new();
        for item_obj in item_instances(save, bobj) {
            let Some(ws_type) = save
                .prop_str(item_obj, "workstationType")
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let priority = save.prop_i64(item_obj, "priority").unwrap_or(0);
            let slot = priority + 1;
            let rid = save.prop_str(item_obj, "selectedRecipeId").map(str::to_string);
            let id_json = prop_json_or_null(save, item_obj, "id");
            if switched_off(save, item_obj) {
                switched_off_map
                    .entry(key.clone())
                    .or_default()
                    .push(SwitchedOffRec {
                        id: id_json,
                        slot,
                        rid,
                        station: ws_type.to_string(),
                    });
                machines.entry_or_insert_with(key.clone(), OrderedMap::new);
                continue;
            }
            let st_replaced = ws_type.replace(WS_PREFIX, "");
            let station = st_replaced
                .strip_suffix("workstation")
                .unwrap_or(&st_replaced)
                .to_string();
            let line = (station, rid);
            let counter = machines.entry_or_insert_with(key.clone(), OrderedMap::new);
            *counter.entry_or_insert_with(line.clone(), || 0) += 1;
            slots
                .entry(key.clone())
                .or_default()
                .entry(line.clone())
                .or_default()
                .push(slot);
            let lim = if save.prop_bool(item_obj, "produceUpTo").unwrap_or(false) {
                save.prop_i64(item_obj, "produceUpToValue")
            } else {
                None
            };
            limits
                .entry(key.clone())
                .or_default()
                .entry(line.clone())
                .or_default()
                .push(lim);
            let post_key = json_py_str(&id_json);
            posts.insert(post_key, (id_json, line, slot));
        }

        let mut covered: HashMap<String, HashSet<(i64, i64)>> = HashMap::new();
        for scheduled in save.prop_items(bobj, "scheduleDays") {
            if scheduled.tag != TAG_OBJ {
                continue;
            }
            let sobj = scheduled.payload;
            let wd = save.prop_i64(sobj, "day").unwrap_or(0).rem_euclid(7);
            for shift in save.prop_items(sobj, "workShifts") {
                if shift.tag != TAG_OBJ {
                    continue;
                }
                let shobj = shift.payload;
                let post_val = prop_json_or_null(save, shobj, "itemInstanceId");
                let post_key = json_py_str(&post_val);
                if !posts.contains_key(&post_key)
                    || save.prop_i64(shobj, "type") != Some(STATION_SHIFT)
                {
                    continue;
                }
                let sh_start = save.prop_i64(shobj, "startingHour").unwrap_or(0).max(0);
                let sh_end = save.prop_i64(shobj, "endingHour").unwrap_or(0).min(24);
                let cov = covered.entry(post_key).or_default();
                for hour in sh_start..sh_end {
                    cov.insert((wd, hour));
                }
            }
        }

        let empty_cov: HashSet<(i64, i64)> = HashSet::new();
        for (post_key, (id_json, line, slot)) in posts {
            let cov = covered.get(&post_key).unwrap_or(&empty_cov);
            roster
                .entry(key.clone())
                .or_default()
                .entry(line.clone())
                .or_default()
                .push(RosterEntry {
                    slot,
                    hours: cov.len() as i64,
                    off: off_hours(cov),
                });
            let mut days = [0i64; 7];
            for &(w, _) in cov {
                if (0..7).contains(&w) {
                    days[w as usize] += 1;
                }
            }
            let running = line.1.is_some() && !cov.is_empty();
            posted
                .entry(key.clone())
                .or_default()
                .entry(line)
                .or_default()
                .push(PostedMachine {
                    slot,
                    id: id_json,
                    id_str: post_key,
                    days,
                    running,
                });
        }
    }

    if machines.is_empty() || recipes.is_empty() {
        let mut unknown = HashSet::new();
        for key in machines.keys() {
            if let Some(h) = held.get(key) {
                for (item, &units) in h {
                    if units > 0 {
                        unknown.insert((key.clone(), item.clone()));
                    }
                }
            }
        }
        let walk_res = walk_fn(
            FactoryWalkArgs {
                makes: HashMap::new(),
                eats: HashMap::new(),
                unknown,
            },
            sizing,
        );
        let mut out = Map::new();
        out.insert("sites".to_string(), JsonValue::Array(Vec::new()));
        out.insert("machines".to_string(), ji(0));
        out.insert("unnamed".to_string(), ji(0));
        out.insert("character".to_string(), js(character));
        out.insert("aliases".to_string(), JsonValue::Object(Map::new()));
        out.insert(
            "depots".to_string(),
            depot_flow(imports, configured, &walk_res.routed, index),
        );
        out.insert(
            "depotRoutes".to_string(),
            depot_routes(&walk_res.route_only, index),
        );
        return FactoryOutput {
            json: JsonValue::Object(out),
            ramp_at: HashMap::new(),
            approximate: HashSet::new(),
        };
    }

    let mut by_station: HashMap<String, Vec<String>> = HashMap::new();
    for (slug, rec) in recipes {
        if let Some(ws) = rec.get("workstation").and_then(|v| v.as_str()) {
            by_station
                .entry(ws.to_string())
                .or_default()
                .push(slug.clone());
        }
    }

    let hours_today =
        save.root_f64("Hour").unwrap_or(24.0) + save.root_f64("Minute").unwrap_or(0.0) / 60.0;
    let resolve = make_ingredient_resolver(held, targets, imports, names);
    let chosen = history.named(character, None);

    let mut specs: HashMap<String, Vec<(String, i64)>> = HashMap::new();
    let mut capacity_at: HashMap<String, HashMap<String, f64>> = HashMap::new();
    let mut unread_pairs: HashSet<(String, String)> = HashSet::new();
    for (key, counter) in machines.iter() {
        let mut has_unread = false;
        for ((station, rid), &n) in counter.iter() {
            let (named, _) = recipe_identity(rid.as_deref(), station, recipes, &chosen);
            if let Some(slug) = named {
                let rec_out = json_f64(recipes[&slug].get("out"));
                specs
                    .entry(key.clone())
                    .or_default()
                    .push((slug.clone(), n));
                *capacity_at
                    .entry(key.clone())
                    .or_default()
                    .entry(slug)
                    .or_insert(0.0) += (n as f64) * rec_out * 24.0;
            } else if rid.is_some() {
                has_unread = true;
            }
        }
        if has_unread
            && let Some(h) = held.get(key)
        {
            for (item, &units) in h {
                if units > 0 {
                    unread_pairs.insert((key.clone(), item.clone()));
                }
            }
        }
    }

    let mut feeds: HashMap<String, HashSet<String>> = HashMap::new();
    for named_lines in specs.values() {
        for (slug, _) in named_lines {
            if let Some(ings) = recipes[slug].get("ingredients").and_then(|v| v.as_array()) {
                for ing in ings {
                    feeds
                        .entry(resolve(ing))
                        .or_default()
                        .insert(slug.clone());
                }
            }
        }
    }

    let fed_by = |item: &str| -> HashSet<String> {
        let mut seen = HashSet::new();
        let mut stack: Vec<String> = feeds
            .get(item)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default();
        while let Some(here) = stack.pop() {
            if seen.insert(here.clone())
                && let Some(nexts) = feeds.get(&here)
            {
                stack.extend(nexts.iter().cloned());
            }
        }
        seen
    };
    let looped: HashSet<String> = feeds
        .keys()
        .filter(|item| fed_by(item).contains(item.as_str()))
        .cloned()
        .collect();

    let mut made_cap: HashMap<(String, String), f64> = HashMap::new();
    for (site, by_item) in &capacity_at {
        for (item, &cap) in by_item {
            if cap > 0.0 {
                made_cap.insert((site.clone(), item.clone()), cap);
            }
        }
    }
    sizing.set_made(made_cap, unread_pairs.clone(), looped);

    let mut dem_eats = DemEats {
        recipes,
        specs: &specs,
        capacity_at: &capacity_at,
        resolve: &resolve,
        dem_made: HashMap::new(),
    };

    let off_item = |m: &SwitchedOffRec| -> String {
        let st_replaced = m.station.replace(WS_PREFIX, "");
        let station = st_replaced
            .strip_suffix("workstation")
            .unwrap_or(&st_replaced);
        let (slug, _) = recipe_identity(m.rid.as_deref(), station, recipes, &chosen);
        match slug {
            Some(s) => json_str(recipes[&s].get("item")).to_string(),
            None => station_name(names, station),
        }
    };

    let named_by = |site: &str| -> (String, String, String) {
        let name = index
            .get(site)
            .map(|&i| json_str(businesses[i].get("name")))
            .unwrap_or("");
        (py_casefold(name), name.to_string(), site.to_string())
    };

    let factory_keys: HashSet<String> = machines.keys().cloned().collect();
    let mut made_by: HashMap<String, HashSet<String>> = HashMap::new();
    let mut depot_need: HashMap<(String, String), f64> = HashMap::new();
    let mut ramp_at: HashMap<(String, String), BTreeSet<usize>> = HashMap::new();
    let mut dem_out: HashMap<(String, String), f64> = HashMap::new();
    let mut chained_sold: Vec<(usize, usize, String, BTreeSet<String>, f64)> = Vec::new();

    struct SiteWork {
        s: usize,
        key: String,
        machines: i64,
        running: i64,
        lines: Vec<Map<String, JsonValue>>,
        unnamed: Vec<JsonValue>,
        needs: OrderedMap<String, NeedWork>,
        targets: Map<String, JsonValue>,
        known: bool,
        arrivals: Map<String, JsonValue>,
        off_posts: Vec<JsonValue>,
    }

    let mut sites_work: Vec<SiteWork> = Vec::new();

    for (key, counter) in machines.iter() {
        let site_idx = sites_work.len();
        let mut lines: Vec<Map<String, JsonValue>> = Vec::new();
        let mut unnamed: Vec<JsonValue> = Vec::new();
        let mut needs: OrderedMap<String, NeedWork> = OrderedMap::new();

        let mut capacity: HashMap<String, f64> = HashMap::new();
        for ((station, rid), &n) in counter.iter() {
            if let (Some(slug), _) = recipe_identity(rid.as_deref(), station, recipes, &chosen) {
                let rec_out = json_f64(recipes[&slug].get("out"));
                *capacity.entry(slug).or_insert(0.0) += (n as f64) * rec_out * 24.0;
            }
        }

        let mut sorted_lines: Vec<(&(String, Option<String>), i64)> =
            counter.iter().map(|(k, &v)| (k, v)).collect();
        sorted_lines.sort_by_key(|a| std::cmp::Reverse(a.1));

        for (line_key, n) in sorted_lines {
            let (station, rid) = line_key;
            let (slug_opt, basis_opt) = recipe_identity(rid.as_deref(), station, recipes, &chosen);
            let roster_list = roster
                .get(key)
                .and_then(|m| m.get(line_key))
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let hours_week: i64 = roster_list.iter().map(|m| m.hours).sum();
            let full_week: i64 = n * STAFF_HOURS_INT;
            let mut sorted_roster: Vec<&RosterEntry> = roster_list.iter().collect();
            sorted_roster.sort_by_key(|m| m.hours);
            let gaps: Vec<JsonValue> = sorted_roster
                .into_iter()
                .filter(|m| m.hours < STAFF_HOURS_INT)
                .map(|m| {
                    let mut gm = Map::new();
                    gm.insert("slot".to_string(), ji(m.slot));
                    gm.insert("hours".to_string(), ji(m.hours));
                    gm.insert("off".to_string(), m.off.clone());
                    JsonValue::Object(gm)
                })
                .collect();

            let posted_list = posted
                .get(key)
                .and_then(|m| m.get(line_key))
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let mut line_slots = slots
                .get(key)
                .and_then(|m| m.get(line_key))
                .cloned()
                .unwrap_or_default();
            line_slots.sort();
            let line_lims = limits
                .get(key)
                .and_then(|m| m.get(line_key))
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let limit = line_limit(line_lims);

            let Some(slug) = slug_opt else {
                let mut um = Map::new();
                um.insert(
                    "rid".to_string(),
                    rid.as_ref().map(|r| js(r.clone())).unwrap_or(JsonValue::Null),
                );
                um.insert("workstation".to_string(), js(station_name(names, station)));
                um.insert(
                    "workstationKey".to_string(),
                    js(format!("ba:factoryworkstationtype_{station}")),
                );
                um.insert(
                    "slots".to_string(),
                    JsonValue::Array(line_slots.into_iter().map(ji).collect()),
                );
                um.insert("machines".to_string(), ji(n));
                um.insert("idle".to_string(), jb(rid.is_none()));
                um.insert(
                    "limit".to_string(),
                    limit.map(ji).unwrap_or(JsonValue::Null),
                );
                let cands: Vec<JsonValue> = if rid.is_some() {
                    by_station
                        .get(station)
                        .map(|list| {
                            list.iter()
                                .map(|c| {
                                    let mut cm = Map::new();
                                    cm.insert("slug".to_string(), js(c.clone()));
                                    cm.insert(
                                        "item".to_string(),
                                        js(json_str(recipes[c].get("item"))),
                                    );
                                    JsonValue::Object(cm)
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                um.insert("candidates".to_string(), JsonValue::Array(cands));
                um.insert("hoursWeek".to_string(), ji(hours_week));
                um.insert("fullWeek".to_string(), ji(full_week));
                um.insert("gaps".to_string(), JsonValue::Array(gaps));
                if rid.is_some() {
                    for (k, v) in unnamed_hours(posted_list) {
                        um.insert(k, v);
                    }
                }
                unnamed.push(JsonValue::Object(um));
                continue;
            };

            let rec = &recipes[&slug];
            let rec_out_val = rec.get("out").cloned().unwrap_or(ji(0));
            let rec_out = json_f64(Some(&rec_out_val));
            let makes = (n as f64) * rec_out * 24.0;
            let share = if full_week != 0 {
                (hours_week as f64) / (full_week as f64)
            } else {
                0.0
            };
            let ships = log.shipped_per_day(key, &slug, edges).unwrap_or(0.0);
            let stock = held
                .get(key)
                .and_then(|m| m.get(&slug))
                .copied()
                .unwrap_or(0);
            let to_city: i64 = edges
                .get(key)
                .map(|legs| {
                    legs.iter()
                        .filter(|(d, i, _)| i == &slug && index.contains_key(d))
                        .map(|(_, _, a)| *a)
                        .sum()
                })
                .unwrap_or(0);
            let to_pier: i64 = edges
                .get(key)
                .map(|legs| {
                    legs.iter()
                        .filter(|(d, i, _)| i == &slug && !index.contains_key(d))
                        .map(|(_, _, a)| *a)
                        .sum()
                })
                .unwrap_or(0);
            let stopped = missing_inputs(log, held, recipes, &resolve, key, &slug, false);
            let stopped_slugs = missing_inputs(log, held, recipes, &resolve, key, &slug, true);

            let cap_slug = capacity.get(&slug).copied().unwrap_or(0.0);
            let here = dem_eats.lines_share(sizing, key, &slug);
            let (wanted_raw, ramp) =
                sizing.demand(key, &slug, &HashSet::new(), Some(&mut dem_eats), true, "dem");
            let wanted = wanted_raw * here;
            let split = if cap_slug != 0.0 {
                here * makes / cap_slug
            } else {
                0.0
            };
            let sold_val = sizing
                .demand(
                    key,
                    &slug,
                    &HashSet::new(),
                    Some(&mut dem_eats),
                    true,
                    "measured",
                )
                .0
                * split;
            let use_val = sizing
                .demand(
                    key,
                    &slug,
                    &HashSet::new(),
                    Some(&mut dem_eats),
                    true,
                    "sales",
                )
                .0
                * split;
            let group = sizing.group(key, &slug, Some(&mut dem_eats));
            let (dem_makes, dem_basis) = if wanted > 0.0 && cap_slug != 0.0 {
                (makes.min(wanted * makes / cap_slug), "sales")
            } else {
                (makes, "none")
            };

            let mut chain: Option<Map<String, JsonValue>> = None;
            let mut chain_key: Option<String> = None;
            let mut chain_diff: i64 = 0;
            for (at, via, brings) in sizing.merges(key, &slug, Some(&mut dem_eats)) {
                let drawn = sizing
                    .demand(
                        &at,
                        &slug,
                        &HashSet::new(),
                        Some(&mut dem_eats),
                        true,
                        "sales",
                    )
                    .0;
                let mut from_sites: Vec<String> = via
                    .into_iter()
                    .filter(|v| index.contains_key(v))
                    .collect();
                from_sites.sort_by_cached_key(|v| named_by(v));
                let link_makes = py_round_int(py_round(brings, 6));
                let link_need = py_round_int(py_round(drawn * (1.0 + SUPPLY_MARGIN), 6));
                let link_diff = link_makes - link_need;
                let replace = match &chain_key {
                    None => true,
                    Some(ck) => {
                        (chain_diff, named_by(ck)) > (link_diff, named_by(&at))
                    }
                };
                if replace {
                    let mut lm = Map::new();
                    lm.insert("at".to_string(), ji(index[&at] as i64));
                    lm.insert(
                        "from".to_string(),
                        JsonValue::Array(
                            from_sites.iter().map(|v| ji(index[v] as i64)).collect(),
                        ),
                    );
                    lm.insert("makes".to_string(), ji(link_makes));
                    lm.insert("need".to_string(), ji(link_need));
                    chain = Some(lm);
                    chain_key = Some(at);
                    chain_diff = link_diff;
                }
            }

            *dem_out
                .entry((key.clone(), slug.clone()))
                .or_insert(0.0) += makes.min(dem_makes * (1.0 + SUPPLY_MARGIN));

            let make_back = ships
                .min(makes / 24.0 * hours_today)
                .min((limit.unwrap_or(0) as f64) * LIMIT_SLACK);
            let limit_held =
                limit.is_some_and(|l| stock > 0 && (stock as f64) >= (l as f64) - make_back);

            let mut lm = Map::new();
            lm.insert(
                "rid".to_string(),
                rid.as_ref().map(|r| js(r.clone())).unwrap_or(JsonValue::Null),
            );
            lm.insert("item".to_string(), js(json_str(rec.get("item"))));
            lm.insert("slug".to_string(), js(slug.clone()));
            lm.insert(
                "missing".to_string(),
                JsonValue::Array(stopped.into_iter().map(js).collect()),
            );
            lm.insert(
                "missingSlugs".to_string(),
                JsonValue::Array(stopped_slugs.into_iter().map(js).collect()),
            );
            lm.insert("workstation".to_string(), js(station_name(names, station)));
            lm.insert(
                "workstationKey".to_string(),
                js(format!("ba:factoryworkstationtype_{station}")),
            );
            lm.insert(
                "slots".to_string(),
                JsonValue::Array(line_slots.into_iter().map(ji).collect()),
            );
            lm.insert("machines".to_string(), ji(n));
            lm.insert("rate".to_string(), rec_out_val);
            lm.insert("makes".to_string(), ji(py_round_int(makes)));
            lm.insert("ships".to_string(), ji(py_round_int(ships)));
            lm.insert("stock".to_string(), ji(stock));
            lm.insert("toCity".to_string(), ji(to_city));
            lm.insert("toPier".to_string(), ji(to_pier));
            lm.insert("basis".to_string(), js(basis_opt.unwrap_or("")));
            lm.insert(
                "piling".to_string(),
                jb((stock as f64) > makes * PILE_DAYS && ships < makes * share * 0.8),
            );
            lm.insert("limit".to_string(), limit.map(ji).unwrap_or(JsonValue::Null));
            lm.insert("limitHeld".to_string(), jb(limit_held));
            lm.insert("atRoster".to_string(), ji(py_round_int(makes * share)));
            lm.insert("hoursWeek".to_string(), ji(hours_week));
            lm.insert("fullWeek".to_string(), ji(full_week));
            lm.insert("gaps".to_string(), JsonValue::Array(gaps));
            for (k, v) in line_hours(posted_list, n, rec_out, dem_makes, dem_basis) {
                lm.insert(k, v);
            }
            for (k, v) in line_use(n, rec_out, makes, Some(sold_val), Some(use_val)) {
                lm.insert(k, v);
            }
            if let Some(ch) = chain {
                lm.insert("chain".to_string(), JsonValue::Object(ch));
            }
            let line_idx = lines.len();
            lines.push(lm);
            if let Some(grp) = group {
                chained_sold.push((site_idx, line_idx, slug.clone(), grp, sold_val));
            }
            made_by.entry(slug.clone()).or_default().insert(key.clone());

            if let Some(ings) = rec.get("ingredients").and_then(|v| v.as_array()) {
                for ing in ings {
                    let item = resolve(ing);
                    let per = json_f64(ing.get("per"));
                    let rec_item = json_str(rec.get("item")).to_string();
                    let row = needs.entry_or_insert_with(item.clone(), || NeedWork {
                        item: json_str(ing.get("item")).to_string(),
                        slug: item.clone(),
                        per_day: 0.0,
                        lines: Vec::new(),
                        line_slugs: Vec::new(),
                        staffed_day: 0.0,
                        dem_day_f: 0.0,
                        dem_day: 0,
                        ramp: BTreeSet::new(),
                        ship_draw: 0.0,
                        all_limit: true,
                        waiting_on: Vec::new(),
                        waiting_on_slugs: Vec::new(),
                        limited: false,
                        target: 0,
                        source: None,
                        from: None,
                        direct_import: false,
                        factory_import_site: None,
                        direct_weekly: None,
                        direct_need_val: ji(0),
                        warehouse_need_val: ji(0),
                        daily_need: 0.0,
                        import_site: None,
                        known: false,
                        arrives_n: 0,
                        stock: 0,
                        depot_stock: 0,
                        stalled: false,
                        first_fill: false,
                        json: None,
                    });
                    let base_add = (n as f64) * per * 24.0;
                    row.per_day += base_add;
                    let ship_ratio = if makes != 0.0 {
                        makes.min(ships) / makes
                    } else {
                        0.0
                    };
                    row.ship_draw += base_add * ship_ratio;
                    row.all_limit = row.all_limit && limit.is_some();
                    row.staffed_day += base_add * share;
                    row.dem_day_f += base_add * if makes != 0.0 { dem_makes / makes } else { 1.0 };
                    row.ramp.extend(ramp.iter().copied());
                    if !row.line_slugs.contains(&slug) {
                        row.line_slugs.push(slug.clone());
                        row.lines.push(rec_item);
                    }
                }
            }
        }

        let rest_of_day = (24.0 - hours_today).max(0.0) / 24.0;
        let mut on_hand: HashMap<String, bool> = HashMap::new();
        for (slug, row) in needs.iter() {
            let h = held
                .get(key)
                .and_then(|m| m.get(slug))
                .copied()
                .unwrap_or(0) as f64;
            on_hand.insert(slug.clone(), h >= row.per_day * rest_of_day);
        }
        for line in &mut lines {
            if line.get("limitHeld").and_then(|v| v.as_bool()) == Some(true)
                || line.get("limit").is_none_or(|v| v.is_null())
                || line
                    .get("missing")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| !a.is_empty())
            {
                continue;
            }
            let lslug = json_str(line.get("slug"));
            let eats_list: Vec<String> = recipes
                .get(lslug)
                .and_then(|r| r.get("ingredients"))
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().map(&resolve).collect())
                .unwrap_or_default();
            let stock_l = json_i64(line.get("stock"));
            let ships_l = json_f64(line.get("ships"));
            let at_roster_l = json_f64(line.get("atRoster"));
            if !eats_list.is_empty()
                && eats_list
                    .iter()
                    .all(|it| on_hand.get(it).copied().unwrap_or(false))
                && stock_l > 0
                && ships_l < at_roster_l * LINE_STARVED
            {
                line.insert("limitHeld".to_string(), jb(true));
            }
        }

        let mut stopped_lines: HashMap<String, Vec<String>> = HashMap::new();
        let mut stopped_pairs: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut held_lines: HashMap<String, bool> = HashMap::new();
        let mut free_draw: HashMap<String, f64> = HashMap::new();
        for line in &lines {
            let litem = json_str(line.get("item")).to_string();
            let missing: Vec<String> = line
                .get("missing")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().map(|x| json_str(Some(x)).to_string()).collect())
                .unwrap_or_default();
            if !missing.is_empty() {
                let mslugs: Vec<String> = line
                    .get("missingSlugs")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().map(|x| json_str(Some(x)).to_string()).collect())
                    .unwrap_or_default();
                let pairs: Vec<(String, String)> =
                    missing.iter().cloned().zip(mslugs).collect();
                stopped_lines.insert(litem.clone(), missing);
                stopped_pairs.insert(litem.clone(), pairs);
            }
            let lh = line.get("limitHeld").and_then(|v| v.as_bool()).unwrap_or(false);
            let entry = held_lines.entry(litem).or_insert(true);
            *entry = *entry && lh;
            if !lh {
                let lslug = json_str(line.get("slug"));
                let lmach = json_f64(line.get("machines"));
                if let Some(ings) = recipes
                    .get(lslug)
                    .and_then(|r| r.get("ingredients"))
                    .and_then(|v| v.as_array())
                {
                    for ing in ings {
                        let rslug = resolve(ing);
                        *free_draw.entry(rslug).or_insert(0.0) +=
                            lmach * json_f64(ing.get("per")) * 24.0;
                    }
                }
            }
        }

        for (slug, row) in needs.iter_mut() {
            let (target, source_opt) = match targets.get(&(key.clone(), slug.clone())) {
                Some((t, src)) => (*t, Some(src.clone())),
                None => (0, None),
            };
            let own_import = imports.get(&(key.clone(), slug.clone()));
            let direct_weekly = own_import.map(|imp| imp.weekly).unwrap_or(0);
            let mixed = own_import.is_some()
                && target != 0
                && source_opt.as_ref().is_some_and(|s| !s.is_empty());
            let per_week_f = row.per_day * 7.0;
            let (direct_need_f, direct_need_val) = if mixed {
                if (direct_weekly as f64) <= per_week_f {
                    (direct_weekly as f64, ji(direct_weekly))
                } else {
                    (per_week_f, jf(per_week_f))
                }
            } else if own_import.is_some() {
                (per_week_f, jf(per_week_f))
            } else {
                (0.0, ji(0))
            };
            let has_source = source_opt.as_ref().is_some_and(|s| !s.is_empty());
            let (warehouse_need_f, warehouse_need_val) =
                if has_source && (mixed || own_import.is_none()) {
                    let diff = per_week_f - direct_need_f;
                    if diff >= 0.0 {
                        (diff, jf(diff))
                    } else {
                        (0.0, ji(0))
                    }
                } else {
                    (0.0, ji(0))
                };
            let direct = own_import.is_some()
                && warehouse_need_f == 0.0
                && !(mixed && direct_weekly == 0);
            let import_source: Option<String> = if direct {
                Some(key.clone())
            } else if let Some(ref src) = source_opt
                && !src.is_empty()
            {
                Some(import_behind(imports, targets, &factory_keys, src, slug))
            } else {
                None
            };

            let all_stopped = row
                .lines
                .iter()
                .all(|ln| stopped_lines.contains_key(ln));
            let mut waiting: Vec<(String, String)> = if all_stopped {
                let mut set: HashSet<(String, String)> = HashSet::new();
                for ln in &row.lines {
                    if let Some(pairs) = stopped_pairs.get(ln) {
                        for pair in pairs {
                            if pair.0 != row.item {
                                set.insert(pair.clone());
                            }
                        }
                    }
                }
                set.into_iter().collect()
            } else {
                Vec::new()
            };
            waiting.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            row.waiting_on = waiting.iter().map(|(n, _)| n.clone()).collect();
            row.waiting_on_slugs = waiting.iter().map(|(_, s)| s.clone()).collect();

            let h_here = held
                .get(key)
                .and_then(|m| m.get(slug))
                .copied()
                .unwrap_or(0);
            let arr_f = arrives(log, key, slug);
            let all_held = row
                .lines
                .iter()
                .all(|ln| held_lines.get(ln).copied().unwrap_or(true));
            let free_d = free_draw.get(slug).copied().unwrap_or(0.0);
            row.limited = !row.lines.is_empty()
                && h_here > 0
                && (all_held
                    || (row.all_limit
                        && row.ship_draw > 0.0
                        && arr_f >= row.ship_draw * 0.85
                        && (h_here as f64) >= free_d * rest_of_day));
            row.target = target;
            row.source = import_source.clone();
            row.from = if !direct {
                source_opt.as_ref().and_then(|s| index.get(s).copied())
            } else {
                None
            };
            row.direct_import = direct;
            row.factory_import_site = if own_import.is_some() {
                Some(index[key])
            } else {
                None
            };
            row.direct_weekly = if own_import.is_some() {
                Some(direct_weekly)
            } else {
                None
            };
            row.direct_need_val = direct_need_val;
            row.warehouse_need_val = warehouse_need_val;
            row.daily_need = row.per_day;
            row.import_site = import_source.as_ref().and_then(|s| index.get(s).copied());
            row.known = own_import.is_none() && log.received_per_day(key, slug).is_some();
            row.arrives_n = py_round_int(arr_f);
            row.stock = h_here;
            row.depot_stock = if !direct {
                source_opt
                    .as_ref()
                    .and_then(|s| held.get(s))
                    .and_then(|m| m.get(slug))
                    .copied()
                    .unwrap_or(0)
            } else {
                0
            };
            row.stalled = row.known && row.arrives_n == 0 && row.depot_stock > 0;
            if own_import.is_some() {
                *depot_need
                    .entry((key.clone(), slug.clone()))
                    .or_insert(0.0) += direct_need_f;
            }
            if has_source
                && let Some(ref isrc) = import_source
            {
                *depot_need
                    .entry((isrc.clone(), slug.clone()))
                    .or_insert(0.0) += warehouse_need_f;
            }
            if !row.ramp.is_empty() {
                ramp_at
                    .entry((key.clone(), slug.clone()))
                    .or_default()
                    .extend(row.ramp.iter().copied());
                if has_source
                    && let Some(ref isrc) = import_source
                {
                    ramp_at
                        .entry((isrc.clone(), slug.clone()))
                        .or_default()
                        .extend(row.ramp.iter().copied());
                }
            }
            row.dem_day = py_round_int(row.dem_day_f);
            let fed: Vec<i64> = log
                .in_by_day_at(key, slug)
                .map(|m| {
                    m.iter()
                        .filter(|&(_, &amt)| amt > 0.0)
                        .map(|(&d, _)| d)
                        .collect()
                })
                .unwrap_or_default();
            let (first_opt, _) = log.first_fill(key, slug);
            let min_fed = fed.iter().copied().min();
            row.first_fill = !fed.is_empty()
                && first_opt.is_some()
                && first_opt == min_fed
                && first_opt.unwrap() >= day - (MIN_TRADE_DAYS as i64);
        }

        let mut into = Map::new();
        for ((dest, slug), (amount, source)) in targets {
            if dest == key {
                into.insert(
                    slug.clone(),
                    JsonValue::Array(vec![
                        ji(*amount),
                        index
                            .get(source)
                            .map(|&i| ji(i as i64))
                            .unwrap_or(JsonValue::Null),
                    ]),
                );
            }
        }
        let mut watched: HashSet<String> = into.keys().cloned().collect();
        if let Some(h) = held.get(key) {
            watched.extend(h.keys().cloned());
        }
        let mut arrivals_map = Map::new();
        for slug in in_order_str(watched) {
            arrivals_map.insert(slug.clone(), ji(py_round_int(arrives(log, key, &slug))));
        }

        let mut off_list: Vec<&SwitchedOffRec> = switched_off_map
            .get(key)
            .map(|v| v.iter().collect())
            .unwrap_or_default();
        off_list.sort_by_key(|m| m.slot);
        let off_posts: Vec<JsonValue> = off_list
            .iter()
            .map(|m| {
                let mut om = Map::new();
                om.insert("id".to_string(), m.id.clone());
                om.insert("item".to_string(), js(off_item(m)));
                om.insert("slot".to_string(), ji(m.slot));
                JsonValue::Object(om)
            })
            .collect();

        let mach_total: i64 = counter.values().copied().sum::<i64>()
            + switched_off_map
                .get(key)
                .map(|v| v.len() as i64)
                .unwrap_or(0);
        let running_total: i64 = posted
            .get(key)
            .map(|m| {
                m.values()
                    .flat_map(|v| v.iter())
                    .filter(|p| p.running)
                    .count() as i64
            })
            .unwrap_or(0);

        sites_work.push(SiteWork {
            s: index[key],
            key: key.clone(),
            machines: mach_total,
            running: running_total,
            lines,
            unnamed,
            needs,
            targets: into,
            known: log.received_per_day(key, "").is_some(),
            arrivals: arrivals_map,
            off_posts,
        });
    }

    type ChainSoldKey = (String, BTreeSet<String>);
    let mut by_chain: OrderedMap<ChainSoldKey, Vec<(usize, usize, f64)>> = OrderedMap::new();
    for (sidx, lidx, slug, grp, exact) in chained_sold {
        by_chain
            .entry_or_insert_with((slug, grp), Vec::new)
            .push((sidx, lidx, exact));
    }
    for (_, members) in by_chain {
        if members.len() > 1 {
            let exacts: Vec<f64> = members.iter().map(|&(_, _, e)| e).collect();
            if let Some(whole) = rounded_together(&exacts) {
                for ((sidx, lidx, _), n) in members.into_iter().zip(whole) {
                    sites_work[sidx].lines[lidx].insert("soldDay".to_string(), ji(n));
                }
            }
        }
    }

    let mut makes_cap: HashMap<(String, String), f64> = HashMap::new();
    let mut makes_dem: HashMap<(String, String), f64> = HashMap::new();
    let mut eats_cap: HashMap<(String, String), (f64, f64)> = HashMap::new();
    let mut eats_dem: HashMap<(String, String), (f64, f64)> = HashMap::new();
    for site in &sites_work {
        for line in &site.lines {
            let lslug = json_str(line.get("slug")).to_string();
            let lmakes = json_f64(line.get("makes"));
            *makes_cap.entry((site.key.clone(), lslug)).or_insert(0.0) += lmakes;
        }
        for (_, row) in site.needs.iter() {
            let cap_day = row.per_day;
            let dem_day = row.dem_day as f64;
            eats_cap.insert((site.key.clone(), row.slug.clone()), (cap_day, cap_day));
            eats_dem.insert(
                (site.key.clone(), row.slug.clone()),
                (dem_day, (dem_day * (1.0 + SUPPLY_MARGIN)).min(cap_day)),
            );
        }
    }
    for (line, per_day) in dem_out {
        *makes_dem.entry(line).or_insert(0.0) += per_day;
    }
    let mut makes_map = HashMap::new();
    makes_map.insert(SIZING_MODES[0], makes_cap);
    makes_map.insert(SIZING_MODES[1], makes_dem);
    let mut eats_map = HashMap::new();
    eats_map.insert(SIZING_MODES[0], eats_cap);
    eats_map.insert(SIZING_MODES[1], eats_dem);

    let walk_res = walk_fn(
        FactoryWalkArgs {
            makes: makes_map,
            eats: eats_map,
            unknown: unread_pairs,
        },
        sizing,
    );

    let mut sites_json: Vec<Map<String, JsonValue>> = Vec::with_capacity(sites_work.len());
    for site in &mut sites_work {
        let mut needs_vec: Vec<Map<String, JsonValue>> = Vec::with_capacity(site.needs.len());
        for (_, row) in site.needs.iter_mut() {
            let per_day = row.per_day;
            let source_opt = if row.direct_import {
                Some(site.key.clone())
            } else {
                row.source.take()
            };
            let supply = source_opt
                .as_ref()
                .and_then(|src| imports.get(&(src.clone(), row.slug.clone())));
            let mut weekly_need = source_opt
                .as_ref()
                .and_then(|src| depot_need.get(&(src.clone(), row.slug.clone())).copied())
                .unwrap_or(0.0);
            let staffed = row.staffed_day;
            let staffed_share = if per_day != 0.0 {
                py_round(staffed / per_day, 2)
            } else {
                1.0
            };
            let import_smart = supply.is_some_and(|s| s.smart);
            let routes_map = if supply.is_some() {
                &walk_res.routed
            } else {
                &walk_res.route_only
            };
            let (routed_week_f, covered_raw, draw_week_f) = source_opt
                .as_ref()
                .and_then(|src| routes_map.get(&(src.clone(), row.slug.clone())).copied())
                .unwrap_or((0.0, false, 0.0));
            let routed_week = py_round_int(routed_week_f);
            let draw_week = py_round_int(draw_week_f);
            if routed_week != 0 {
                weekly_need = py_round_int(weekly_need) as f64;
            }
            let covered = covered_raw && weekly_need <= (draw_week as f64) * (1.0 + FIT_TIGHT);
            let to_factories =
                ((routed_week as f64) - ((draw_week as f64) - weekly_need).max(0.0)).max(0.0);
            weekly_need = if covered {
                0.0
            } else {
                (weekly_need - to_factories).max(0.0)
            };
            let import_paused = supply
                .is_some_and(|s| s.weekly == 0 && s.paused_weekly != 0 && !covered);
            let import_fit = supply.map(|s| {
                if weekly_need != 0.0 && s.weekly == 0 {
                    "short"
                } else {
                    fit(weekly_need, s.weekly as f64)
                }
            });
            let mut made_at_vec: Vec<usize> = made_by
                .get(&row.slug)
                .map(|set| {
                    set.iter()
                        .filter_map(|k| index.get(k).copied())
                        .collect()
                })
                .unwrap_or_default();
            made_at_vec.sort_unstable();

            let mut raise_target: Option<i64> = None;
            let mut raise_import: Option<i64> = None;
            let (status, level) = if import_paused {
                ("paused", "critical")
            } else if row.direct_import {
                if matches!(import_fit, Some("short") | Some("tight")) {
                    let lvl = if import_fit == Some("short") {
                        if let Some(sup) = supply {
                            raise_import = Some(raise_import_supply(sup, weekly_need));
                        }
                        "critical"
                    } else {
                        "warn"
                    };
                    ("import", lvl)
                } else {
                    ("ok", "ok")
                }
            } else if row.target == 0 {
                ("unplanned", "critical")
            } else if (row.target as f64) < row.daily_need * (1.0 - FEED_SLACK) {
                raise_target = Some(ceil_ten(row.daily_need));
                ("target", "critical")
            } else if row.known && (row.arrives_n as f64) < per_day * LINE_STARVED {
                if !row.waiting_on.is_empty() {
                    ("waiting", "info")
                } else if (row.arrives_n as f64) >= staffed * 0.85 {
                    ("staffing", "warn")
                } else if (row.depot_stock as f64) < per_day {
                    ("dry", "critical")
                } else if row.limited {
                    ("limit", "ok")
                } else {
                    ("idle", "warn")
                }
            } else if let Some(sup) = supply
                && import_fit == Some("short")
            {
                raise_import = Some(raise_import_supply(sup, weekly_need));
                ("import", "critical")
            } else if supply.is_some() && import_fit == Some("tight") {
                ("import", "warn")
            } else if supply.is_none() && !made_at_vec.is_empty() {
                ("made", "ok")
            } else if supply.is_none() && (row.depot_stock as f64) < weekly_need {
                ("noimport", "warn")
            } else {
                ("ok", "ok")
            };

            let mut nm = Map::new();
            nm.insert("item".to_string(), js(row.item.clone()));
            nm.insert("slug".to_string(), js(row.slug.clone()));
            nm.insert("perDay".to_string(), ji(py_round_int(per_day)));
            nm.insert(
                "lines".to_string(),
                JsonValue::Array(row.lines.iter().cloned().map(js).collect()),
            );
            nm.insert(
                "lineSlugs".to_string(),
                JsonValue::Array(row.line_slugs.iter().cloned().map(js).collect()),
            );
            nm.insert("demDay".to_string(), ji(row.dem_day));
            nm.insert(
                "waitingOn".to_string(),
                JsonValue::Array(row.waiting_on.iter().cloned().map(js).collect()),
            );
            nm.insert(
                "waitingOnSlugs".to_string(),
                JsonValue::Array(row.waiting_on_slugs.iter().cloned().map(js).collect()),
            );
            nm.insert("limited".to_string(), jb(row.limited));
            nm.insert("target".to_string(), ji(row.target));
            nm.insert(
                "from".to_string(),
                row.from.map(|i| ji(i as i64)).unwrap_or(JsonValue::Null),
            );
            nm.insert("directImport".to_string(), jb(row.direct_import));
            nm.insert(
                "factoryImportSite".to_string(),
                row.factory_import_site
                    .map(|i| ji(i as i64))
                    .unwrap_or(JsonValue::Null),
            );
            nm.insert(
                "directWeekly".to_string(),
                row.direct_weekly.map(ji).unwrap_or(JsonValue::Null),
            );
            nm.insert("directNeed".to_string(), row.direct_need_val.clone());
            nm.insert("warehouseNeed".to_string(), row.warehouse_need_val.clone());
            nm.insert("dailyNeed".to_string(), jf(row.daily_need));
            nm.insert(
                "importSite".to_string(),
                row.import_site
                    .map(|i| ji(i as i64))
                    .unwrap_or(JsonValue::Null),
            );
            nm.insert("known".to_string(), jb(row.known));
            nm.insert("arrives".to_string(), ji(row.arrives_n));
            nm.insert("stock".to_string(), ji(row.stock));
            nm.insert("depotStock".to_string(), ji(row.depot_stock));
            nm.insert("stalled".to_string(), jb(row.stalled));
            nm.insert("firstFill".to_string(), jb(row.first_fill));
            nm.insert("staffedShare".to_string(), jf(staffed_share));
            nm.insert("perWeek".to_string(), ji(py_round_int(per_day * 7.0)));
            nm.insert(
                "depotNeed".to_string(),
                ji(py_round_int(
                    source_opt
                        .as_ref()
                        .and_then(|src| depot_need.get(&(src.clone(), row.slug.clone())).copied())
                        .unwrap_or(0.0),
                )),
            );
            nm.insert(
                "importWeekly".to_string(),
                supply.map(|s| ji(s.weekly)).unwrap_or(JsonValue::Null),
            );
            nm.insert("importSmart".to_string(), jb(import_smart));
            nm.insert(
                "importTarget".to_string(),
                if import_smart {
                    supply
                        .and_then(|s| s.target)
                        .map(ji)
                        .unwrap_or(JsonValue::Null)
                } else {
                    JsonValue::Null
                },
            );
            nm.insert(
                "importPlainAfter".to_string(),
                ji(if import_smart {
                    supply.map(|s| s.plain_after).unwrap_or(0)
                } else {
                    0
                }),
            );
            nm.insert(
                "importPlainBefore".to_string(),
                ji(if import_smart {
                    supply.map(|s| s.plain_before).unwrap_or(0)
                } else {
                    0
                }),
            );
            nm.insert(
                "importLevelImporter".to_string(),
                if import_smart {
                    supply
                        .and_then(|s| s.level_importer.as_ref())
                        .map(|s| js(s.clone()))
                        .unwrap_or(JsonValue::Null)
                } else {
                    JsonValue::Null
                },
            );
            nm.insert(
                "importLevelName".to_string(),
                if import_smart {
                    supply
                        .map(|s| s.level_name.clone())
                        .unwrap_or(JsonValue::Null)
                } else {
                    JsonValue::Null
                },
            );
            nm.insert("importRouted".to_string(), ji(routed_week));
            nm.insert("importCovered".to_string(), jb(covered));
            nm.insert("importDrawWeek".to_string(), ji(draw_week));
            nm.insert(
                "importRoutedFactories".to_string(),
                ji(py_round_int(to_factories)),
            );
            nm.insert("importNeed".to_string(), ji(py_round_int(weekly_need)));
            nm.insert("importPaused".to_string(), jb(import_paused));
            nm.insert(
                "importFit".to_string(),
                import_fit.map(js).unwrap_or(JsonValue::Null),
            );
            nm.insert(
                "madeAt".to_string(),
                JsonValue::Array(made_at_vec.into_iter().map(|i| ji(i as i64)).collect()),
            );
            nm.insert(
                "raiseTarget".to_string(),
                raise_target.map(ji).unwrap_or(JsonValue::Null),
            );
            nm.insert(
                "raiseImport".to_string(),
                raise_import.map(ji).unwrap_or(JsonValue::Null),
            );
            nm.insert("status".to_string(), js(status));
            nm.insert("level".to_string(), js(level));
            row.json = Some(nm.clone());
            needs_vec.push(nm);
        }
        let lvl_rank = |l: &str| -> usize {
            match l {
                "critical" => 0,
                "warn" => 1,
                "info" => 2,
                _ => 3,
            }
        };
        needs_vec.sort_by(|a, b| {
            let la = lvl_rank(json_str(a.get("level")));
            let lb = lvl_rank(json_str(b.get("level")));
            la.cmp(&lb)
                .then_with(|| json_i64(b.get("perDay")).cmp(&json_i64(a.get("perDay"))))
        });

        let mut sm = Map::new();
        sm.insert("s".to_string(), ji(site.s as i64));
        sm.insert("machines".to_string(), ji(site.machines));
        sm.insert("running".to_string(), ji(site.running));
        sm.insert(
            "lines".to_string(),
            JsonValue::Array(
                site.lines
                    .iter()
                    .cloned()
                    .map(JsonValue::Object)
                    .collect(),
            ),
        );
        sm.insert("unnamed".to_string(), JsonValue::Array(site.unnamed.clone()));
        sm.insert(
            "needs".to_string(),
            JsonValue::Array(needs_vec.into_iter().map(JsonValue::Object).collect()),
        );
        sm.insert(
            "targets".to_string(),
            JsonValue::Object(site.targets.clone()),
        );
        sm.insert("known".to_string(), jb(site.known));
        sm.insert(
            "arrivals".to_string(),
            JsonValue::Object(site.arrivals.clone()),
        );
        sm.insert(
            "_offPosts".to_string(),
            JsonValue::Array(site.off_posts.clone()),
        );
        sites_json.push(sm);
    }

    sites_json.sort_by_key(|a| std::cmp::Reverse(json_i64(a.get("machines"))));

    let depots = depot_flow(imports, configured, &walk_res.routed, index);
    let unsettled_items: HashSet<String> = sizing
        .unsettled
        .iter()
        .map(|(item, _)| item.clone())
        .collect();
    let mut approximate: HashSet<(String, String)> = HashSet::new();
    if !unsettled_items.is_empty() {
        let mut incoming: HashMap<(String, String), Vec<(String, String)>> = HashMap::new();
        for (source, legs) in edges.iter() {
            for (dest, item, amount) in legs {
                if *amount > 0 && source != dest {
                    incoming
                        .entry((dest.clone(), item.clone()))
                        .or_default()
                        .push((source.clone(), item.clone()));
                }
            }
        }
        let mut lines_at: HashMap<(String, String), Vec<(usize, usize)>> = HashMap::new();
        for (si, site) in sites_json.iter().enumerate() {
            let s = json_i64(site.get("s")) as usize;
            let key = json_str(businesses[s].get("key")).to_string();
            if let Some(arr) = site.get("lines").and_then(|v| v.as_array()) {
                for (li, line) in arr.iter().enumerate() {
                    let slug = json_str(line.get("slug")).to_string();
                    lines_at.entry((key.clone(), slug)).or_default().push((si, li));
                }
            }
        }
        let mut stack: Vec<(String, String)> = lines_at
            .keys()
            .filter(|(_, slug)| unsettled_items.contains(slug))
            .cloned()
            .collect();
        while let Some(pair) = stack.pop() {
            if !approximate.insert(pair.clone()) {
                continue;
            }
            if let Some(inc) = incoming.get(&pair) {
                stack.extend(inc.iter().cloned());
            }
            if let Some(locs) = lines_at.get(&pair) {
                for &(si, li) in locs {
                    if let Some(line_obj) = sites_json[si]
                        .get_mut("lines")
                        .and_then(|v| v.as_array_mut())
                        .and_then(|a| a.get_mut(li))
                        .and_then(|v| v.as_object_mut())
                    {
                        line_obj.insert("demandApproximate".to_string(), jb(true));
                        line_obj.insert("production".to_string(), JsonValue::Null);
                        let mut dm = Map::new();
                        dm.insert("status".to_string(), JsonValue::Null);
                        dm.insert("why".to_string(), JsonValue::Null);
                        dm.insert("level".to_string(), js("info"));
                        line_obj.insert("dem".to_string(), JsonValue::Object(dm));
                        let lslug = json_str(line_obj.get("slug"));
                        if let Some(ings) = recipes
                            .get(lslug)
                            .and_then(|r| r.get("ingredients"))
                            .and_then(|v| v.as_array())
                        {
                            for ing in ings {
                                if json_f64(ing.get("per")) > 0.0 {
                                    stack.push((pair.0.clone(), resolve(ing)));
                                }
                            }
                        }
                    }
                }
            }
        }
        for site in &mut sites_json {
            let s = json_i64(site.get("s")) as usize;
            let key = json_str(businesses[s].get("key")).to_string();
            if let Some(needs) = site.get_mut("needs").and_then(|v| v.as_array_mut()) {
                for row in needs.iter_mut() {
                    let slug = json_str(row.get("slug")).to_string();
                    if approximate.contains(&(key.clone(), slug))
                        && let Some(ro) = row.as_object_mut()
                    {
                        ro.insert("demandApproximate".to_string(), jb(true));
                    }
                }
            }
        }
    }

    let total_machines: i64 = sites_json
        .iter()
        .map(|s| json_i64(s.get("machines")))
        .sum();
    let total_unnamed: i64 = sites_json
        .iter()
        .flat_map(|s| s.get("unnamed").and_then(|v| v.as_array()).into_iter().flatten())
        .map(|u| json_i64(u.get("machines")))
        .sum();
    let mut aliases = Map::new();
    for rec in recipes.values() {
        if let Some(ings) = rec.get("ingredients").and_then(|v| v.as_array()) {
            for ing in ings {
                let raw_slug = json_str(ing.get("slug"));
                let resolved = resolve(ing);
                if resolved != raw_slug {
                    aliases.insert(raw_slug.to_string(), js(resolved));
                }
            }
        }
    }

    let mut out = Map::new();
    out.insert(
        "sites".to_string(),
        JsonValue::Array(sites_json.into_iter().map(JsonValue::Object).collect()),
    );
    out.insert("machines".to_string(), ji(total_machines));
    out.insert("unnamed".to_string(), ji(total_unnamed));
    out.insert("character".to_string(), js(character));
    out.insert("aliases".to_string(), JsonValue::Object(aliases));
    out.insert("depots".to_string(), depots);
    out.insert(
        "depotRoutes".to_string(),
        depot_routes(&walk_res.route_only, index),
    );
    FactoryOutput {
        json: JsonValue::Object(out),
        ramp_at,
        approximate,
    }
}
