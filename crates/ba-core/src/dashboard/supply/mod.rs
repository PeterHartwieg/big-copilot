pub mod common;
pub mod factories;
pub mod facts;
pub mod flow;
pub mod imports;
pub mod rows;

use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::msg::WEEKDAYS;
use crate::save::arena::{Save, TAG_OBJ};
use crate::save::names::Names;
use crate::street_food;

use super::history::History;
use super::util::{
    DELIVERY_LOG_SIZE, IDLE_WEEKS, NEW_SITE_DAYS, SHIPPED_MIN_DAYS, SHIPPED_WINDOW, SIZING_MODES,
    SUPPLY_MARGIN, SUPPLY_ROUND_TO, address_of, item_instances, jb, jf, ji, js, py_round,
    recipe_item_by_id, site_key, type_ranges, weekday,
};

pub use common::{
    cap_first, ceil_ten, hour_phrase, off_hours, sp_counters, sp_days, sp_hours, sp_list,
    sp_station_noun, sp_weekday, station_name, switched_off,
};
pub use factories::take_posts;
pub use facts::supply_fact;
pub use imports::{import_drop, smart_words, wholesale_shopping_with_rules};
pub use rows::supply_roles;

use common::{
    EatsByMode, FLAT_WEEK, IdleFactsMap, NULL_ITEM, OrderedMap, Pair, RoutedCallback, TargetMap,
    is_null_item, item_to_json, json_bool, json_f64, json_i64, json_str, line_trade_rate,
    week_sold,
};
use factories::{FactoryWalkArgs, FactoryWalkResult};
use facts::{FactsContext, supply_facts};
use flow::{DemandEnds, DemandSizing, EdgesMap, WalkMap, supply_walk};
use imports::{
    ContractRec, DropSpec, ImportSupply, SupplyImportsResult, WholesaleDeal, coming_week,
    supply_imports, supply_wholesale,
};
use rows::{supply_depot_rows, supply_graph, supply_idle, supply_shop_rows};

pub struct DeliveryLog {
    pub day: i64,
    pub shipped: HashMap<String, HashMap<String, f64>>,
    pub received: HashMap<String, HashMap<String, f64>>,
    pub by_day: HashMap<String, HashMap<String, HashMap<i64, f64>>>,
    pub out_by_day: HashMap<String, HashMap<String, HashMap<i64, f64>>>,
    pub in_by_day: HashMap<String, HashMap<String, HashMap<i64, f64>>>,
    pub round_days: HashMap<String, HashSet<i64>>,
    pub inbound_days: HashMap<String, HashSet<i64>>,
    pub first_logged: HashMap<String, i64>,
    pub first_seen: HashMap<(String, String), i64>,
    pub log_full: HashSet<String>,
    pub rounds_today: HashSet<(String, String)>,
}

impl DeliveryLog {
    pub fn new(save: &Save, day: i64) -> Self {
        let mut shipped: HashMap<String, HashMap<String, f64>> = HashMap::new();
        let mut received: HashMap<String, HashMap<String, f64>> = HashMap::new();
        let mut by_day: HashMap<String, HashMap<String, HashMap<i64, f64>>> = HashMap::new();
        let mut out_by_day: HashMap<String, HashMap<String, HashMap<i64, f64>>> = HashMap::new();
        let mut in_by_day: HashMap<String, HashMap<String, HashMap<i64, f64>>> = HashMap::new();
        let mut round_days: HashMap<String, HashSet<i64>> = HashMap::new();
        let mut inbound_days: HashMap<String, HashSet<i64>> = HashMap::new();
        let mut first_logged: HashMap<String, i64> = HashMap::new();
        let mut first_seen: HashMap<(String, String), i64> = HashMap::new();
        let mut log_full: HashSet<String> = HashSet::new();
        let mut rounds_today: HashSet<(String, String)> = HashSet::new();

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
            let txs = save.prop_items(bobj, "deliveryTransactions");
            if txs.len() >= DELIVERY_LOG_SIZE {
                log_full.insert(key.clone());
            }
            for transaction in txs {
                if transaction.tag != TAG_OBJ {
                    continue;
                }
                let tobj = transaction.payload;
                let when = save.prop_i64(tobj, "dayOfDelivery");
                let items = save.prop_items(tobj, "deliveryItems");
                if let Some(w) = when {
                    first_logged
                        .entry(key.clone())
                        .and_modify(|prev| {
                            if w < *prev {
                                *prev = w;
                            }
                        })
                        .or_insert(w);
                    for entry in &items {
                        if entry.tag != TAG_OBJ {
                            continue;
                        }
                        let eobj = entry.payload;
                        if let Some(iname) =
                            save.prop_str(eobj, "itemName").filter(|s| !s.is_empty())
                            && save.prop_f64(eobj, "amountDelivered").unwrap_or(0.0) != 0.0
                        {
                            first_seen
                                .entry((key.clone(), iname.to_string()))
                                .and_modify(|prev| {
                                    if w < *prev {
                                        *prev = w;
                                    }
                                })
                                .or_insert(w);
                        }
                    }
                }
                if when == Some(day) {
                    for entry in &items {
                        if entry.tag != TAG_OBJ {
                            continue;
                        }
                        let eobj = entry.payload;
                        if let Some(iname) =
                            save.prop_str(eobj, "itemName").filter(|s| !s.is_empty())
                            && save.prop_f64(eobj, "amountDelivered").unwrap_or(0.0) < 0.0
                        {
                            rounds_today.insert((key.clone(), iname.to_string()));
                        }
                    }
                }
                let Some(w) = when else {
                    continue;
                };
                if w >= day || w < day - SHIPPED_WINDOW {
                    continue;
                }
                for entry in &items {
                    if entry.tag != TAG_OBJ {
                        continue;
                    }
                    let eobj = entry.payload;
                    let Some(iname) = save.prop_str(eobj, "itemName").filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let amount = save.prop_f64(eobj, "amountDelivered").unwrap_or(0.0);
                    if amount < 0.0 {
                        *shipped
                            .entry(key.clone())
                            .or_default()
                            .entry(iname.to_string())
                            .or_insert(0.0) -= amount;
                        *out_by_day
                            .entry(key.clone())
                            .or_default()
                            .entry(iname.to_string())
                            .or_default()
                            .entry(w)
                            .or_insert(0.0) -= amount;
                        round_days.entry(key.clone()).or_default().insert(w);
                    } else if amount > 0.0 {
                        *received
                            .entry(key.clone())
                            .or_default()
                            .entry(iname.to_string())
                            .or_insert(0.0) += amount;
                        *in_by_day
                            .entry(key.clone())
                            .or_default()
                            .entry(iname.to_string())
                            .or_default()
                            .entry(w)
                            .or_insert(0.0) += amount;
                        inbound_days.entry(key.clone()).or_default().insert(w);
                    }
                    *by_day
                        .entry(key.clone())
                        .or_default()
                        .entry(iname.to_string())
                        .or_default()
                        .entry(w)
                        .or_insert(0.0) += amount;
                }
            }
        }

        Self {
            day,
            shipped,
            received,
            by_day,
            out_by_day,
            in_by_day,
            round_days,
            inbound_days,
            first_logged,
            first_seen,
            log_full,
            rounds_today,
        }
    }

    pub fn in_by_day_at(&self, key: &str, item: &str) -> Option<&HashMap<i64, f64>> {
        self.in_by_day.get(key).and_then(|m| m.get(item))
    }

    pub fn out_by_day_at(&self, key: &str, item: &str) -> Option<&HashMap<i64, f64>> {
        self.out_by_day.get(key).and_then(|m| m.get(item))
    }

    pub fn first_fill(&self, dest: &str, item: &str) -> (Option<i64>, f64) {
        let Some(&first) = self.first_seen.get(&(dest.to_string(), item.to_string())) else {
            return (None, 0.0);
        };
        if first < self.day - SHIPPED_WINDOW || first >= self.day {
            return (None, 0.0);
        }
        if self.log_full.contains(dest)
            && self.first_logged.get(dest).copied().unwrap_or(first) >= first
        {
            return (None, 0.0);
        }
        let arrived = self.in_by_day_at(dest, item);
        let later = arrived
            .map(|m| {
                m.iter()
                    .filter(|&(&d, _)| d > first)
                    .map(|(_, &u)| u)
                    .fold(0.0f64, f64::max)
            })
            .unwrap_or(0.0);
        let at_first = arrived.and_then(|m| m.get(&first).copied()).unwrap_or(0.0);
        (Some(first), (at_first - later).max(0.0))
    }

    pub fn shipped_per_day(&self, key: &str, item: &str, edges: &EdgesMap) -> Option<f64> {
        let days = self.round_days.get(key)?;
        if days.len() < SHIPPED_MIN_DAYS {
            return None;
        }
        let mut total = self
            .shipped
            .get(key)
            .and_then(|m| m.get(item))
            .copied()
            .unwrap_or(0.0);
        if let Some(legs) = edges.get(key) {
            let dests: HashSet<&str> = legs
                .iter()
                .filter(|(d, i, _)| i == item && d != key)
                .map(|(d, _, _)| d.as_str())
                .collect();
            for dest in dests {
                let (when, units) = self.first_fill(dest, item);
                if let Some(w) = when {
                    let out_w = self
                        .out_by_day_at(key, item)
                        .and_then(|m| m.get(&w).copied())
                        .unwrap_or(0.0);
                    total -= units.min(out_w);
                }
            }
        }
        Some(total.max(0.0) / (days.len() as f64))
    }

    pub fn received_per_day(&self, key: &str, item: &str) -> Option<f64> {
        let days = self.inbound_days.get(key)?;
        if days.len() < SHIPPED_MIN_DAYS {
            return None;
        }
        let total = self
            .received
            .get(key)
            .and_then(|m| m.get(item))
            .copied()
            .unwrap_or(0.0);
        Some(total / (days.len() as f64))
    }

    pub fn forwarded_per_day(&self, key: &str, item: &str) -> f64 {
        let Some(days) = self.inbound_days.get(key) else {
            return 0.0;
        };
        if days.is_empty() {
            return 0.0;
        }
        let total = self
            .shipped
            .get(key)
            .and_then(|m| m.get(item))
            .copied()
            .unwrap_or(0.0);
        total / (days.len() as f64)
    }

    pub fn round_gap(&self, key: &str) -> i64 {
        let Some(days) = self.round_days.get(key) else {
            return 1;
        };
        let mut weekdays: Vec<i64> = days
            .iter()
            .map(|&d| d.rem_euclid(7))
            .collect::<BTreeSet<i64>>()
            .into_iter()
            .collect();
        if weekdays.len() < SHIPPED_MIN_DAYS {
            return 1;
        }
        weekdays.sort_unstable();
        let n = weekdays.len();
        let mut max_gap = 1i64;
        for i in 0..n {
            let a = weekdays[i];
            let b = weekdays[(i + 1) % n];
            let diff = (b - a).rem_euclid(7);
            let gap = if diff == 0 { 7 } else { diff };
            if gap > max_gap {
                max_gap = gap;
            }
        }
        max_gap
    }
}

pub fn supply_plans(save: &Save, businesses: &[JsonValue]) -> (EdgesMap, TargetMap) {
    let mut edges: EdgesMap = OrderedMap::new();
    let mut offers_map: OrderedMap<(String, String), Vec<(i64, String)>> = OrderedMap::new();
    for plan in save.root_items("logisticsManagerPlans") {
        if plan.tag != TAG_OBJ {
            continue;
        }
        let pobj = plan.payload;
        let src_addr = save
            .get_prop_by_name(pobj, "targetAddress")
            .and_then(|v| save.address(v));
        let source = site_key(src_addr.as_ref());
        for dest in save.prop_items(pobj, "destinations") {
            if dest.tag != TAG_OBJ {
                continue;
            }
            let dobj = dest.payload;
            let dst_addr = save
                .get_prop_by_name(dobj, "deliveryTargetAddress")
                .and_then(|v| save.address(v));
            let dest_key = site_key(dst_addr.as_ref());
            for target in save.prop_items(dobj, "stockTargets") {
                if target.tag != TAG_OBJ {
                    continue;
                }
                let tobj = target.payload;
                let item = save
                    .prop_str(tobj, "itemName")
                    .unwrap_or(NULL_ITEM)
                    .to_string();
                let amount = save.prop_i64(tobj, "targetAmount").unwrap_or(0);
                edges.entry_or_insert_with(source.clone(), Vec::new).push((
                    dest_key.clone(),
                    item.clone(),
                    amount,
                ));
                offers_map
                    .entry_or_insert_with((dest_key.clone(), item), Vec::new)
                    .push((amount, source.clone()));
            }
        }
    }

    let mut imported: HashSet<(String, String)> = HashSet::new();
    for partnership in save.root_items("importPartnerships") {
        if partnership.tag != TAG_OBJ {
            continue;
        }
        let pobj = partnership.payload;
        if !save.prop_bool(pobj, "isActive").unwrap_or(false) {
            continue;
        }
        for product in save.prop_items(pobj, "products") {
            if product.tag != TAG_OBJ {
                continue;
            }
            let pr_obj = product.payload;
            if save.prop_i64(pr_obj, "amount").unwrap_or(0) != 0 {
                let wh_addr = save
                    .get_prop_by_name(pr_obj, "assignedWarehouse")
                    .and_then(|v| save.address(v));
                let item = save.prop_str(pr_obj, "itemName").unwrap_or("").to_string();
                imported.insert((site_key(wh_addr.as_ref()), item));
            }
        }
    }
    let mut routed_to: HashSet<(String, String)> = HashSet::new();
    for (_, legs) in edges.iter() {
        for (d, i, _) in legs {
            routed_to.insert((d.clone(), i.clone()));
        }
    }
    let mut held_here: HashSet<(String, String)> = HashSet::new();
    for b in businesses {
        let bkey = json_str(b.get("key")).to_string();
        if let Some(lines) = b.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                if json_i64(line.get("units")) > 0 {
                    held_here.insert((bkey.clone(), json_str(line.get("slug")).to_string()));
                }
            }
        }
    }
    let mut makes_here: HashSet<(String, String)> = HashSet::new();
    for building in save.root_items("BuildingRegistrations") {
        if building.tag != TAG_OBJ {
            continue;
        }
        let bobj = building.payload;
        if !save.prop_bool(bobj, "RentedByPlayer").unwrap_or(false) {
            continue;
        }
        let bkey = site_key(address_of(save, bobj).as_ref());
        for machine in item_instances(save, bobj) {
            if save
                .prop_str(machine, "workstationType")
                .is_some_and(|s| !s.is_empty())
                && let Some(rid) = save.prop_str(machine, "selectedRecipeId")
                && let Some(slug) = recipe_item_by_id(rid)
                && !switched_off(save, machine)
            {
                makes_here.insert((bkey.clone(), slug.to_string()));
            }
        }
    }

    let has_it = |source: &str, item: &str| -> bool {
        let k = (source.to_string(), item.to_string());
        imported.contains(&k)
            || routed_to.contains(&k)
            || held_here.contains(&k)
            || makes_here.contains(&k)
    };

    let mut target_at: HashMap<(String, String), (i64, String)> = HashMap::new();
    for (line, offers) in offers_map {
        let able: Vec<&(i64, String)> = offers.iter().filter(|o| has_it(&o.1, &line.1)).collect();
        let pool: Vec<&(i64, String)> = if able.is_empty() {
            offers.iter().collect()
        } else {
            able
        };
        if let Some(&first) = pool.first() {
            let mut best = first;
            for &cand in &pool[1..] {
                if (cand.0, cand.1.as_str()) > (best.0, best.1.as_str()) {
                    best = cand;
                }
            }
            target_at.insert(line, best.clone());
        }
    }
    (edges, target_at)
}

pub fn supply_leaves(
    businesses: &[JsonValue],
    index: &HashMap<String, usize>,
    sold_week: &HashMap<String, HashMap<String, f64>>,
    target_at: &HashMap<(String, String), (i64, String)>,
) -> HashMap<(String, String), (f64, f64)> {
    let mut leaves: HashMap<(String, String), (f64, f64)> = HashMap::new();
    for business in businesses {
        if json_str(business.get("status")) != "retail" || json_bool(business.get("closed")) {
            continue;
        }
        let key = json_str(business.get("key")).to_string();
        if let Some(rates) = sold_week.get(&key) {
            for (slug, &per_day) in rates {
                if per_day > 0.0 {
                    leaves.insert(
                        (key.clone(), slug.clone()),
                        (per_day, per_day * (1.0 + SUPPLY_MARGIN)),
                    );
                }
            }
        }
    }
    let mut stocked: HashSet<(String, String)> = HashSet::new();
    let mut retired: HashSet<(String, String)> = HashSet::new();
    for b in businesses {
        let bkey = json_str(b.get("key")).to_string();
        if let Some(lines) = b.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                let slug = json_str(line.get("slug")).to_string();
                if json_i64(line.get("units")) > 0 || json_f64(line.get("weekSold")) > 0.0 {
                    stocked.insert((bkey.clone(), slug.clone()));
                }
                if json_bool(line.get("retired")) {
                    retired.insert((bkey.clone(), slug));
                }
            }
        }
    }
    for ((dest, item), &(amount, _)) in target_at {
        let pair = (dest.clone(), item.clone());
        if !index.contains_key(dest)
            || amount <= 0
            || leaves.contains_key(&pair)
            || retired.contains(&pair)
        {
            continue;
        }
        let shop = &businesses[index[dest]];
        if json_str(shop.get("status")) != "retail" || json_bool(shop.get("closed")) {
            continue;
        }
        if json_i64(shop.get("tradeDays")) < NEW_SITE_DAYS || !stocked.contains(&pair) {
            let a = amount as f64;
            leaves.insert(pair, (a, a));
        }
    }
    leaves
}

pub fn customer_driven(
    businesses: &[JsonValue],
    index: &HashMap<String, usize>,
    edges: &EdgesMap,
    key: &str,
    item: &str,
    seen: &HashSet<String>,
) -> bool {
    let Some(&s) = index.get(key) else {
        return false;
    };
    if seen.contains(key) {
        return false;
    }
    if json_str(businesses[s].get("status")) == "retail" {
        return true;
    }
    let Some(legs) = edges.get(key) else {
        return false;
    };
    let mut next_seen = seen.clone();
    next_seen.insert(key.to_string());
    legs.iter().any(|(dest_key, dest_item, _)| {
        dest_item == item && customer_driven(businesses, index, edges, dest_key, item, &next_seen)
    })
}

fn demand_ends(
    businesses: &[JsonValue],
    day: i64,
    sold: &HashMap<String, HashMap<String, f64>>,
    sold_week: &HashMap<String, HashMap<String, f64>>,
    leaves: &HashMap<(String, String), (f64, f64)>,
) -> DemandEnds {
    let mut sold_dem: HashMap<String, HashMap<String, f64>> = HashMap::new();
    let mut sold_measured: HashMap<String, HashMap<String, f64>> = HashMap::new();
    let mut sold_sales: HashMap<String, HashMap<String, f64>> = HashMap::new();
    let mut ramping: HashSet<String> = HashSet::new();

    for business in businesses {
        let key = json_str(business.get("key")).to_string();
        let status = json_str(business.get("status"));
        if status != "retail" || json_bool(business.get("closed")) {
            continue;
        }
        let opened = business
            .get("opened")
            .and_then(|v| v.as_i64())
            .unwrap_or(day);
        let young = status == "retail" && day - opened < NEW_SITE_DAYS;
        let mut rates = if young { sold } else { sold_week }
            .get(&key)
            .cloned()
            .unwrap_or_default();
        sold_measured.insert(key.clone(), rates.clone());
        if let Some(lines) = business.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                let slug = json_str(line.get("slug"));
                if young && rates.get(slug).copied().unwrap_or(0.0) > 0.0 {
                    ramping.insert(key.clone());
                    let pts: Vec<(f64, f64)> = line
                        .get("soldDays")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|p| {
                                    let pa = p.as_array()?;
                                    if pa.len() >= 2 {
                                        Some((json_f64(pa.first()), json_f64(pa.get(1))))
                                    } else {
                                        None
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(ahead) = coming_week(&pts, day) {
                        rates.insert(slug.to_string(), ahead);
                    }
                }
            }
        }
        sold_sales.insert(key.clone(), rates.clone());
        if status == "retail" {
            for ((dest, item), &(use_v, _need)) in leaves {
                if dest == &key && rates.get(item).copied().unwrap_or(0.0) == 0.0 {
                    rates.insert(item.clone(), use_v);
                }
            }
        }
        sold_dem.insert(key, rates);
    }

    DemandEnds {
        sold_dem,
        sold_measured,
        ramping,
        sold_sales,
    }
}

struct DrawCache<'a> {
    index: &'a HashMap<String, usize>,
    edges: &'a EdgesMap,
    leaves: &'a HashMap<(String, String), (f64, f64)>,
    drawn: HashMap<(String, String), f64>,
}

impl<'a> DrawCache<'a> {
    fn draw(&mut self, key: &str, item: &str, seen: &HashSet<String>) -> f64 {
        if !self.index.contains_key(key) || seen.contains(key) {
            return 0.0;
        }
        let pair = (key.to_string(), item.to_string());
        if let Some(&cached) = self.drawn.get(&pair) {
            return cached;
        }
        let mut total = self.leaves.get(&pair).map(|x| x.0).unwrap_or(0.0);
        if let Some(legs) = self.edges.get(key) {
            let mut next_seen = seen.clone();
            next_seen.insert(key.to_string());
            let dests: Vec<String> = legs
                .iter()
                .filter(|(_, di, _)| di == item)
                .map(|(dk, _, _)| dk.clone())
                .collect();
            for dest_key in dests {
                total += self.draw(&dest_key, item, &next_seen);
            }
        }
        self.drawn.insert(pair, total);
        total
    }
}

struct FactoryFlowOutput {
    factories: JsonValue,
    ramp_at: HashMap<(String, String), BTreeSet<usize>>,
    approximate: HashSet<(String, String)>,
    walked: HashMap<&'static str, WalkMap>,
    made_day: HashMap<(String, String), f64>,
    unread: HashSet<(String, String)>,
    made_now: HashMap<&'static str, HashMap<(String, String), f64>>,
    weekly_use: HashMap<(String, String), f64>,
    import_rows: Vec<JsonValue>,
    import_rows_dem: Vec<JsonValue>,
}

#[allow(clippy::too_many_arguments)]
fn supply_factory_flow(
    save: &Save,
    names: &Names,
    businesses: &[JsonValue],
    index: &HashMap<String, usize>,
    edges: &EdgesMap,
    leaves: &HashMap<(String, String), (f64, f64)>,
    held: &HashMap<String, HashMap<String, i64>>,
    sold: &HashMap<String, HashMap<String, f64>>,
    sold_week: &HashMap<String, HashMap<String, f64>>,
    target_at: &HashMap<(String, String), (i64, String)>,
    imports: &OrderedMap<(String, String), ImportSupply>,
    configured: &OrderedMap<(String, String), Vec<ContractRec>>,
    wholesale: &OrderedMap<(String, String), WholesaleDeal>,
    log: &DeliveryLog,
    day: i64,
    left_today: f64,
    beat: &dyn Fn(&JsonValue) -> [f64; 7],
    peak_of: &dyn Fn(&JsonValue) -> (f64, Option<String>),
    recipes: &Map<String, JsonValue>,
    history: &mut History,
    character: &str,
) -> FactoryFlowOutput {
    let mut import_rows: Vec<JsonValue> = Vec::new();
    let mut import_rows_dem: Vec<JsonValue> = Vec::new();
    let mut weekly_use: HashMap<(String, String), f64> = HashMap::new();
    let mut walked: HashMap<&'static str, WalkMap> = HashMap::new();
    let mut made_day: HashMap<(String, String), f64> = HashMap::new();
    let mut unread: HashSet<(String, String)> = HashSet::new();
    let mut eats_now: EatsByMode = HashMap::new();
    let mut made_now: HashMap<&'static str, HashMap<Pair, f64>> = HashMap::new();

    let mut steady: HashMap<(String, String), f64> = HashMap::new();
    for (line, deal) in wholesale.iter() {
        *steady.entry(line.clone()).or_insert(0.0) += (deal.weekly as f64) / 7.0;
    }
    let mut drops: HashMap<(String, String), Vec<DropSpec>> = HashMap::new();
    for (line, supply) in imports.iter() {
        if supply.weekly != 0 {
            drops.insert(line.clone(), supply.drops_active.clone());
        }
    }

    let ends = demand_ends(businesses, day, sold, sold_week, leaves);
    let mut sizing = DemandSizing::new(index, edges, leaves, imports, wholesale, &drops, ends);

    let fac_out = factories::factories(
        save,
        names,
        businesses,
        recipes,
        index,
        held,
        target_at,
        imports,
        configured,
        edges,
        log,
        day,
        &mut sizing,
        history,
        character,
        |args: FactoryWalkArgs, sz: &DemandSizing<'_>| -> FactoryWalkResult {
            if let Some(mcap) = args.makes.get("cap") {
                for (k, &v) in mcap {
                    made_day.insert(k.clone(), v);
                }
            }
            for (&m, map) in &args.makes {
                made_now.insert(m, map.clone());
            }
            unread.extend(args.unknown.iter().cloned());
            for (&m, map) in &args.eats {
                eats_now.insert(m, map.clone());
            }
            let walk_edges = if !sz.graph_edges.is_empty() {
                &sz.graph_edges
            } else {
                edges
            };
            let empty_eats: HashMap<(String, String), (f64, f64)> = HashMap::new();
            let empty_made: HashMap<(String, String), f64> = HashMap::new();
            for mode in SIZING_MODES {
                let mut grown = steady.clone();
                if let Some(mm) = args.makes.get(mode) {
                    for (line, &per_day) in mm {
                        *grown.entry(line.clone()).or_insert(0.0) += per_day;
                    }
                }
                let e_ref = args.eats.get(mode).unwrap_or(&empty_eats);
                let walk_split_cb = |site: &str, item: &str| sz.walk_split(site, item);
                let routed_cb: Option<RoutedCallback<'_>> = if mode == "dem" {
                    Some(&walk_split_cb)
                } else {
                    None
                };
                let w = supply_walk(
                    index,
                    walk_edges,
                    leaves,
                    e_ref,
                    &grown,
                    &drops,
                    &args.unknown,
                    routed_cb,
                );
                walked.insert(mode, w);
            }
            let (rows_cap, use_cap) = supply_depot_rows(
                &walked["cap"],
                eats_now.get("cap").unwrap_or(&empty_eats),
                made_now.get("cap").unwrap_or(&empty_made),
                businesses,
                index,
                edges,
                held,
                imports,
                &drops,
                &log.rounds_today,
                day,
                left_today,
                beat,
                peak_of,
            );
            import_rows = rows_cap;
            weekly_use.extend(use_cap);
            let (rows_dem, _) = supply_depot_rows(
                &walked["dem"],
                eats_now.get("dem").unwrap_or(&empty_eats),
                made_now.get("dem").unwrap_or(&empty_made),
                businesses,
                index,
                edges,
                held,
                imports,
                &drops,
                &log.rounds_today,
                day,
                left_today,
                beat,
                peak_of,
            );
            import_rows_dem = rows_dem;

            let mut routed_in: HashMap<(String, String), (f64, bool, f64)> = HashMap::new();
            let mut route_only: HashMap<(String, String), (f64, bool, f64)> = HashMap::new();
            let cap_eats = args.eats.get("cap").unwrap_or(&empty_eats);
            for (pair, node) in walked["cap"].iter() {
                let Some(&s_idx) = index.get(&pair.0) else {
                    continue;
                };
                let status = json_str(businesses[s_idx].get("status"));
                if (status != "overhead" && status != "support") || cap_eats.contains_key(pair) {
                    continue;
                }
                let figures = (node.credit * 7.0, node.covered, node.use_val * 7.0);
                if imports.contains_key(pair) {
                    if node.credit != 0.0 {
                        routed_in.insert(pair.clone(), figures);
                    }
                } else if node.inbound && node.use_val != 0.0 {
                    route_only.insert(pair.clone(), figures);
                }
            }
            FactoryWalkResult {
                routed: routed_in,
                route_only,
            }
        },
    );

    FactoryFlowOutput {
        factories: fac_out.json,
        ramp_at: fac_out.ramp_at,
        approximate: fac_out.approximate,
        walked,
        made_day,
        unread,
        made_now,
        weekly_use,
        import_rows,
        import_rows_dem,
    }
}

#[allow(clippy::too_many_arguments)]
fn supply_reconcile(
    names: &Names,
    businesses: &[JsonValue],
    index: &HashMap<String, usize>,
    factories: &mut JsonValue,
    ramp_at: &HashMap<(String, String), BTreeSet<usize>>,
    approximate: &HashSet<(String, String)>,
    target_at: &HashMap<(String, String), (i64, String)>,
    import_rows: &[JsonValue],
    import_rows_dem: &[JsonValue],
    peak_of: &dyn Fn(&JsonValue) -> (f64, Option<String>),
    wholesale: &OrderedMap<(String, String), WholesaleDeal>,
    idle_facts: &IdleFactsMap,
    extra: &HashMap<(String, String), Map<String, JsonValue>>,
    log: &DeliveryLog,
    walked: &HashMap<&'static str, WalkMap>,
    made_now: &HashMap<&'static str, HashMap<(String, String), f64>>,
    held: &HashMap<String, HashMap<String, i64>>,
    edges: &EdgesMap,
    imports: &OrderedMap<(String, String), ImportSupply>,
    made_day: &HashMap<(String, String), f64>,
    made_at: &HashSet<(String, String)>,
    unread: &HashSet<(String, String)>,
    shop_rows: &mut Vec<JsonValue>,
) -> JsonValue {
    let sourced = |key: &str, item: &str| -> bool {
        if !index.contains_key(key) {
            return true;
        }
        let pair = (key.to_string(), item.to_string());
        let inbound = walked
            .get("cap")
            .and_then(|w| w.get(&pair))
            .is_some_and(|n| n.inbound);
        held.get(key)
            .and_then(|m| m.get(item))
            .copied()
            .unwrap_or(0)
            > 0
            || imports.contains_key(&pair)
            || wholesale.contains_key(&pair)
            || made_day.get(&pair).copied().unwrap_or(0.0) != 0.0
            || made_at.contains(&pair)
            || unread.contains(&pair)
            || inbound
    };
    let catalogue = type_ranges(names);
    let round_gap_cb = |k: &str| log.round_gap(k);
    let fctx = FactsContext {
        businesses,
        index,
        factories,
        ramp_at,
        approximate,
        targets: target_at,
        import_rows,
        import_rows_dem,
        peak: peak_of,
        wholesale,
        idle: idle_facts,
        extra,
        round_gap: &round_gap_cb,
        walk: walked,
        made: made_now,
        sourced: &sourced,
        held,
        names,
        edges,
        catalogue: &catalogue,
    };
    let facts = supply_facts(&fctx);

    let mut have_row: HashSet<(usize, String)> = shop_rows
        .iter()
        .map(|r| {
            (
                json_i64(r.get("s")) as usize,
                json_str(r.get("slug")).to_string(),
            )
        })
        .collect();
    if let Some(fmap) = facts.as_object() {
        for (s_key, items_val) in fmap {
            let Ok(s_idx) = s_key.parse::<usize>() else {
                continue;
            };
            let Some(items) = items_val.as_object() else {
                continue;
            };
            for (slug, fact) in items {
                let role = json_str(fact.get("role"));
                let st = json_str(fact.get("st"));
                let why = json_str(fact.get("why"));
                if role != "shelf"
                    || st != "noplan"
                    || (why != "source" && why != "priced")
                    || have_row.contains(&(s_idx, slug.clone()))
                {
                    continue;
                }
                let business = &businesses[s_idx];
                let bkey = json_str(business.get("key")).to_string();
                let line = business
                    .get("lines")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| arr.iter().find(|l| json_str(l.get("slug")) == slug));
                let (target, source) = match target_at.get(&(bkey, slug.clone())) {
                    Some((t, src)) => (*t, Some(src.as_str())),
                    None => (0, None),
                };
                let from_val = match fact.get("from") {
                    Some(v) => v.clone(),
                    None => source
                        .and_then(|src| index.get(src))
                        .map(|&i| ji(i as i64))
                        .unwrap_or(JsonValue::Null),
                };
                let mut rm = Map::new();
                rm.insert("s".to_string(), ji(s_idx as i64));
                rm.insert(
                    "item".to_string(),
                    js(line
                        .map(|l| json_str(l.get("item")).to_string())
                        .unwrap_or_else(|| names.label(Some(slug), "-"))),
                );
                rm.insert("slug".to_string(), js(slug.clone()));
                rm.insert("sold".to_string(), ji(0));
                rm.insert("peakSold".to_string(), ji(0));
                rm.insert("peakDay".to_string(), JsonValue::Null);
                rm.insert("target".to_string(), ji(target));
                rm.insert("pressure".to_string(), JsonValue::Null);
                rm.insert(
                    "stock".to_string(),
                    ji(line.map(|l| json_i64(l.get("units"))).unwrap_or(0)),
                );
                rm.insert("from".to_string(), from_val);
                rm.insert(
                    "level".to_string(),
                    js(if json_str(fact.get("lvl")) == "critical" {
                        "critical"
                    } else {
                        "warn"
                    }),
                );
                shop_rows.push(JsonValue::Object(rm));
                have_row.insert((s_idx, slug.clone()));
            }
        }
    }

    let own_paused = |own: Option<&JsonValue>| -> bool {
        own.is_some_and(|o| {
            o.is_object() && json_str(o.get("st")) == "paused" && json_str(o.get("lvl")) != "info"
        })
    };

    if let Some(sites) = factories
        .as_object_mut()
        .and_then(|f| f.get_mut("sites"))
        .and_then(|v| v.as_array_mut())
    {
        for site in sites.iter_mut() {
            let Some(sobj) = site.as_object_mut() else {
                continue;
            };
            let site_s = json_i64(sobj.get("s"));
            let Some(needs) = sobj.get_mut("needs").and_then(|v| v.as_array_mut()) else {
                continue;
            };
            for row in needs.iter_mut() {
                let Some(robj) = row.as_object_mut() else {
                    continue;
                };
                let rslug = json_str(robj.get("slug")).to_string();
                let Some(fact) = facts.get(site_s.to_string()).and_then(|m| m.get(&rslug)) else {
                    continue;
                };
                robj.insert(
                    "status".to_string(),
                    fact.get("st").cloned().unwrap_or(JsonValue::Null),
                );
                robj.insert(
                    "why".to_string(),
                    fact.get("why").cloned().unwrap_or(JsonValue::Null),
                );
                robj.insert(
                    "level".to_string(),
                    fact.get("lvl").cloned().unwrap_or(JsonValue::Null),
                );
                if let Some(via) = fact.get("via")
                    && !via.is_null()
                {
                    robj.insert("via".to_string(), via.clone());
                }
                let raise_target =
                    if json_i64(robj.get("target")) != 0 && json_str(fact.get("cad")) == "daily" {
                        fact.get("setTo").cloned().unwrap_or(JsonValue::Null)
                    } else {
                        JsonValue::Null
                    };
                robj.insert("raiseTarget".to_string(), raise_target);
                let paused_cap = own_paused(fact.get("import"));
                let dem_imp = match fact.get("dem").and_then(|d| d.as_object()) {
                    Some(dm) if dm.contains_key("import") => dm.get("import"),
                    _ => fact.get("import"),
                };
                let paused_dem = own_paused(dem_imp);
                if paused_cap {
                    robj.insert("ownPaused".to_string(), jb(true));
                }
                let at = robj
                    .get("importSite")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(site_s);
                let upstream_fact = facts.get(at.to_string()).and_then(|m| m.get(&rslug));
                let raise_import =
                    if upstream_fact.is_some_and(|uf| json_str(uf.get("cad")) == "weekly") {
                        upstream_fact
                            .and_then(|uf| uf.get("setTo"))
                            .cloned()
                            .unwrap_or(JsonValue::Null)
                    } else {
                        JsonValue::Null
                    };
                robj.insert("raiseImport".to_string(), raise_import);
                if let Some(dem) = fact.get("dem").and_then(|v| v.as_object())
                    && !dem.is_empty()
                {
                    let mut dmap = Map::new();
                    for (field, name) in [
                        ("st", "status"),
                        ("why", "why"),
                        ("lvl", "level"),
                        ("use", "use"),
                        ("setTo", "setTo"),
                    ] {
                        if let Some(v) = dem.get(field) {
                            dmap.insert(name.to_string(), v.clone());
                        }
                    }
                    robj.insert("dem".to_string(), JsonValue::Object(dmap));
                }
                if paused_dem != paused_cap {
                    if !robj.get("dem").is_some_and(|v| v.is_object()) {
                        robj.insert("dem".to_string(), JsonValue::Object(Map::new()));
                    }
                    if let Some(dm) = robj.get_mut("dem").and_then(|v| v.as_object_mut()) {
                        dm.insert("ownPaused".to_string(), jb(paused_dem));
                    }
                }
            }
        }
    }

    facts
}

#[allow(clippy::too_many_arguments)]
pub fn supply(
    save: &Save,
    names: &Names,
    businesses: &[JsonValue],
    day: i64,
    rhythm: &JsonValue,
    recipes: &Map<String, JsonValue>,
    history: &mut History,
    character: &str,
) -> JsonValue {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut sold: HashMap<String, HashMap<String, f64>> = HashMap::new();
    let mut held: HashMap<String, HashMap<String, i64>> = HashMap::new();
    let mut sold_week: HashMap<String, HashMap<String, f64>> = HashMap::new();
    for (i, b) in businesses.iter().enumerate() {
        let key = json_str(b.get("key")).to_string();
        index.insert(key.clone(), i);
        let mut s_map = HashMap::new();
        let mut h_map = HashMap::new();
        let mut sw_map = HashMap::new();
        if let Some(lines) = b.get("lines").and_then(|v| v.as_array()) {
            for l in lines {
                let slug = json_str(l.get("slug")).to_string();
                h_map.insert(slug.clone(), json_i64(l.get("units")));
                if !json_bool(l.get("retired")) {
                    s_map.insert(slug.clone(), line_trade_rate(l));
                    sw_map.insert(slug, week_sold(b, l) / 7.0);
                }
            }
        }
        sold.insert(key.clone(), s_map);
        held.insert(key.clone(), h_map);
        sold_week.insert(key, sw_map);
    }

    let hour = save.root_f64("Hour").unwrap_or(0.0);
    let minute = save.root_f64("Minute").unwrap_or(0.0) as i64;
    let left_today = ((24.0 - hour - (minute as f64) / 60.0) / 24.0).max(0.0);
    let spent_today = 1.0 - left_today;

    let chain_beat: Option<&Vec<JsonValue>> = rhythm
        .get("customers")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .or_else(|| {
            rhythm
                .get("revenue")
                .and_then(|v| v.as_array())
                .filter(|a| !a.is_empty())
        });

    let beat = |business: &JsonValue| -> [f64; 7] {
        let profile = business
            .get("rhythm")
            .and_then(|v| v.as_array())
            .filter(|a| !a.is_empty())
            .or(chain_beat);
        let Some(prof) = profile else {
            return FLAT_WEEK;
        };
        let mut by_name: HashMap<&str, f64> = HashMap::new();
        for p in prof {
            if let Some(d) = p.get("day").and_then(|v| v.as_str()) {
                by_name.insert(d, json_f64(p.get("index")) / 100.0);
            }
        }
        let mut out = [1.0; 7];
        for wd in 0..7 {
            out[wd] = by_name.get(WEEKDAYS[wd]).copied().unwrap_or(1.0);
        }
        out
    };

    let peak_of = |business: &JsonValue| -> (f64, Option<String>) {
        let profile = business
            .get("rhythm")
            .and_then(|v| v.as_array())
            .filter(|a| !a.is_empty())
            .or(chain_beat);
        let Some(prof) = profile else {
            return (1.0, None);
        };
        let mut best_idx = 0usize;
        let mut best_val = f64::NEG_INFINITY;
        for (i, p) in prof.iter().enumerate() {
            let v = json_f64(p.get("index"));
            if v > best_val {
                best_val = v;
                best_idx = i;
            }
        }
        let top = &prof[best_idx];
        (
            json_f64(top.get("index")) / 100.0,
            top.get("day").and_then(|v| v.as_str()).map(str::to_string),
        )
    };

    let (edges, target_at) = supply_plans(save, businesses);
    let wholesale = supply_wholesale(save, &index, day, spent_today);
    let leaves = supply_leaves(businesses, &index, &sold_week, &target_at);

    let log = DeliveryLog::new(save, day);
    let SupplyImportsResult {
        imports,
        configured,
        next_day,
    } = supply_imports(save, names, day);

    let days_to_import = next_day.map(|nd| nd - day);
    let hours_to_import = days_to_import.map(|d| ((d as f64) - spent_today).max(0.0));

    let mut shop_rows = supply_shop_rows(businesses, &index, &target_at, &wholesale, &peak_of);

    let mut sized = supply_factory_flow(
        save,
        names,
        businesses,
        &index,
        &edges,
        &leaves,
        &held,
        &sold,
        &sold_week,
        &target_at,
        &imports,
        &configured,
        &wholesale,
        &log,
        day,
        left_today,
        &beat,
        &peak_of,
        recipes,
        history,
        character,
    );

    let idle = supply_idle(
        businesses,
        &index,
        &sized.factories,
        &sized.approximate,
        &edges,
        &target_at,
        &wholesale,
        &imports,
        &held,
        &sold,
        &sold_week,
        &log,
        &peak_of,
    );
    let import_rows: Vec<JsonValue> = sized
        .import_rows
        .into_iter()
        .filter(|r| {
            !idle.still.contains(&(
                json_i64(r.get("s")) as usize,
                json_str(r.get("slug")).to_string(),
            ))
        })
        .collect();
    let import_rows_dem: Vec<JsonValue> = sized
        .import_rows_dem
        .into_iter()
        .filter(|r| {
            !idle.still.contains(&(
                json_i64(r.get("s")) as usize,
                json_str(r.get("slug")).to_string(),
            ))
        })
        .collect();

    let facts = supply_reconcile(
        names,
        businesses,
        &index,
        &mut sized.factories,
        &sized.ramp_at,
        &sized.approximate,
        &target_at,
        &import_rows,
        &import_rows_dem,
        &peak_of,
        &wholesale,
        &idle.facts,
        &idle.extra,
        &log,
        &sized.walked,
        &sized.made_now,
        &held,
        &edges,
        &imports,
        &sized.made_day,
        &idle.made_at,
        &sized.unread,
        &mut shop_rows,
    );

    let mut draw_cache = DrawCache {
        index: &index,
        edges: &edges,
        leaves: &leaves,
        drawn: HashMap::new(),
    };
    let mut draw_cb = |k: &str, it: &str| draw_cache.draw(k, it, &HashSet::new());
    let graph = supply_graph(
        save,
        names,
        businesses,
        &index,
        &edges,
        &target_at,
        &imports,
        &wholesale,
        &sized.walked,
        &sized.weekly_use,
        &shop_rows,
        &import_rows,
        &import_rows_dem,
        &sized.factories,
        &facts,
        day,
        spent_today,
        &peak_of,
        &mut draw_cb,
    );

    let mut ws_shops: Vec<usize> = wholesale
        .keys()
        .filter_map(|(shop, _)| index.get(shop).copied())
        .collect::<BTreeSet<usize>>()
        .into_iter()
        .collect();
    ws_shops.sort_unstable();

    let mut routed_set: HashSet<(usize, String)> = HashSet::new();
    for ((shop, item), &(amount, _)) in &target_at {
        if amount > 0
            && let Some(&s) = index.get(shop)
        {
            routed_set.insert((s, item.clone()));
        }
    }
    for (shop, item) in wholesale.keys() {
        if let Some(&s) = index.get(shop) {
            routed_set.insert((s, item.clone()));
        }
    }
    let mut routed_list: Vec<(usize, String)> = routed_set.into_iter().collect();
    routed_list.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| is_null_item(&a.1).cmp(&is_null_item(&b.1)))
            .then_with(|| {
                let sa = if is_null_item(&a.1) { "" } else { a.1.as_str() };
                let sb = if is_null_item(&b.1) { "" } else { b.1.as_str() };
                sa.cmp(sb)
            })
    });

    let mut out = Map::new();
    out.insert("day".to_string(), ji(day));
    out.insert("today".to_string(), js(weekday(day)));
    out.insert("graph".to_string(), graph);
    out.insert(
        "nextImportDay".to_string(),
        next_day.map(ji).unwrap_or(JsonValue::Null),
    );
    out.insert(
        "nextImportWeekday".to_string(),
        next_day
            .filter(|&d| d != 0)
            .map(|d| js(weekday(d)))
            .unwrap_or(JsonValue::Null),
    );
    out.insert(
        "daysToImport".to_string(),
        days_to_import.map(ji).unwrap_or(JsonValue::Null),
    );
    out.insert(
        "hoursToImport".to_string(),
        hours_to_import
            .map(|h| jf(py_round(h, 2)))
            .unwrap_or(JsonValue::Null),
    );
    out.insert("leftToday".to_string(), jf(py_round(left_today, 3)));
    out.insert("shops".to_string(), JsonValue::Array(shop_rows));
    out.insert(
        "wholesaleShops".to_string(),
        JsonValue::Array(ws_shops.into_iter().map(|s| ji(s as i64)).collect()),
    );
    out.insert(
        "routed".to_string(),
        JsonValue::Array(
            routed_list
                .into_iter()
                .map(|(s, item)| JsonValue::Array(vec![ji(s as i64), item_to_json(&item)]))
                .collect(),
        ),
    );
    out.insert("imports".to_string(), JsonValue::Array(import_rows));
    out.insert("importsDem".to_string(), JsonValue::Array(import_rows_dem));
    out.insert("idle".to_string(), JsonValue::Array(idle.rows));
    out.insert("idleWeeks".to_string(), jf(IDLE_WEEKS));
    out.insert("factories".to_string(), sized.factories);
    out.insert("facts".to_string(), facts);
    out.insert("margin".to_string(), jf(SUPPLY_MARGIN));
    out.insert("roundTo".to_string(), ji(SUPPLY_ROUND_TO));

    let mut result = JsonValue::Object(out);
    street_food::restrict_supply(save, businesses, &mut result);
    result
}
