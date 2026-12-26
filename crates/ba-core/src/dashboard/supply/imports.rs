use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

use serde_json::{Map, Value as JsonValue};

use crate::msg::{MsgVal, WEEKDAYS, msg_s};
use crate::save::arena::{Save, TAG_NULL, TAG_OBJ};
use crate::save::names::Names;

use super::super::util::{
    MIN_TRADE_DAYS, SUPPLY_MARGIN, SUPPLY_ROUND_TO, importer_name, jb, jf, ji, js, open_hours,
    py_round, site_key,
};
use super::common::{
    OrderedMap, address_of_opt, ceil_ten, in_order_str, json_bool, json_f64, json_i64, json_str,
    prop_json_or_null, prop_num_f64, prop_strict_int, week_sold_typed,
};
use super::supply_plans;

#[derive(Clone, Debug)]
pub struct DropSpec {
    pub day: i64,
    pub amount: i64,
    pub smart: bool,
    pub rank: (usize, usize),
    pub importer: String,
    pub id: JsonValue,
}

#[derive(Clone, Debug)]
pub struct ContractRec {
    pub order: usize,
    pub group: usize,
    pub product: usize,
    pub rank: (usize, usize),
    pub id: JsonValue,
    pub importer: String,
    pub smart: bool,
    pub amount: i64,
    pub last_week: i64,
    pub active: bool,
    pub repeating: bool,
    pub agent: bool,
}

impl ContractRec {
    pub fn to_json(&self) -> JsonValue {
        let mut m = Map::new();
        m.insert("order".to_string(), ji(self.order as i64));
        m.insert("group".to_string(), ji(self.group as i64));
        m.insert("product".to_string(), ji(self.product as i64));
        m.insert("id".to_string(), self.id.clone());
        m.insert("importer".to_string(), js(self.importer.clone()));
        m.insert("smart".to_string(), jb(self.smart));
        m.insert("amount".to_string(), ji(self.amount));
        m.insert("lastWeek".to_string(), ji(self.last_week));
        m.insert("active".to_string(), jb(self.active));
        m.insert("repeating".to_string(), jb(self.repeating));
        m.insert("agent".to_string(), jb(self.agent));
        JsonValue::Object(m)
    }
}

#[derive(Clone, Debug)]
pub struct ImportSupply {
    pub weekly: i64,
    pub last_week: i64,
    pub arrived: i64,
    pub arrives: i64,
    pub active: bool,
    pub from: String,
    pub suppliers_active: Vec<String>,
    pub suppliers_paused: Vec<String>,
    pub suppliers_zero: Vec<String>,
    pub history_active: i64,
    pub history_paused: i64,
    pub history_zero: i64,
    pub paused_weekly: i64,
    pub deliveries: Vec<DropSpec>,
    pub drops_active: Vec<DropSpec>,
    pub drops_paused: Vec<DropSpec>,
    pub drops_zero: Vec<DropSpec>,
    pub smart: bool,
    pub target: Option<i64>,
    pub plain_after: i64,
    pub plain_before: i64,
    pub pass: Vec<DropSpec>,
    pub level_at: Option<usize>,
    pub level_importer: Option<String>,
    pub level_id: Option<JsonValue>,
    pub plain: i64,
    pub contracts: Vec<ContractRec>,
    pub level_name: JsonValue,
}

#[derive(Clone, Debug)]
pub struct WholesaleDeal {
    pub weekly: i64,
    pub day: Option<String>,
    pub days: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct ScheduledGap {
    pub until: i64,
    pub cover: f64,
    pub runs_out: Option<i64>,
    pub catch_up: i64,
}

pub fn steady_on(steady: Option<(f64, f64)>, ahead: i64, before_drop: bool) -> f64 {
    if !before_drop {
        return 0.0;
    }
    match steady {
        Some((rate, share0)) => rate * if ahead == 0 { share0 } else { 1.0 },
        None => 0.0,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn deepest_use(
    per_day: f64,
    weekly: &[f64; 7],
    day: i64,
    until: i64,
    left_today: f64,
    rounds: bool,
    extra: Option<&HashMap<i64, f64>>,
    steady: Option<(f64, f64)>,
    drop: bool,
) -> f64 {
    let mut used = 0.0f64;
    let mut deepest = 0.0f64;
    let span = (until - day + if rounds { 1 } else { 0 }).max(0);
    for ahead in 0..span {
        let share = if ahead == 0 { left_today } else { 1.0 };
        let wd = (day + ahead).rem_euclid(7) as usize;
        let add = extra.and_then(|e| e.get(&(day + ahead)).copied()).unwrap_or(0.0);
        used += (per_day * weekly[wd] + add) * share;
        used += steady_on(steady, ahead, day + ahead < until || !drop);
        if used > deepest {
            deepest = used;
        }
    }
    deepest
}

#[allow(clippy::too_many_arguments)]
pub fn import_catch_up(
    stock: f64,
    per_day: f64,
    weekly: &[f64; 7],
    day: i64,
    arrives: i64,
    left_today: f64,
    rounds: bool,
    extra: Option<&HashMap<i64, f64>>,
    steady: Option<(f64, f64)>,
    drop: bool,
) -> i64 {
    let d = deepest_use(per_day, weekly, day, arrives, left_today, rounds, extra, steady, drop);
    ((d - stock).ceil() as i64).max(0)
}

pub fn import_setting(supply: &ImportSupply) -> Map<String, JsonValue> {
    let mut m = Map::new();
    m.insert("smart".to_string(), jb(supply.smart));
    m.insert(
        "target".to_string(),
        supply.target.map(ji).unwrap_or(JsonValue::Null),
    );
    m.insert("plain".to_string(), ji(supply.plain));
    m.insert("plainAfter".to_string(), ji(supply.plain_after));
    m.insert("plainBefore".to_string(), ji(supply.plain_before));
    m.insert(
        "levelImporter".to_string(),
        supply
            .level_importer
            .as_ref()
            .map(|s| js(s.clone()))
            .unwrap_or(JsonValue::Null),
    );
    m.insert("levelName".to_string(), supply.level_name.clone());
    m.insert(
        "levelId".to_string(),
        supply.level_id.clone().unwrap_or(JsonValue::Null),
    );
    m.insert(
        "levelAt".to_string(),
        supply
            .level_at
            .map(|a| ji(a as i64))
            .unwrap_or(JsonValue::Null),
    );
    m.insert(
        "pass".to_string(),
        JsonValue::Array(
            supply
                .pass
                .iter()
                .map(|d| {
                    let mut dm = Map::new();
                    dm.insert("amount".to_string(), ji(d.amount));
                    dm.insert("smart".to_string(), jb(d.smart));
                    JsonValue::Object(dm)
                })
                .collect(),
        ),
    );
    m.insert("arrivedLastWeek".to_string(), ji(supply.arrived));
    m.insert(
        "contracts".to_string(),
        JsonValue::Array(supply.contracts.iter().map(ContractRec::to_json).collect()),
    );
    m
}

pub fn import_ranks(save: &Save, partnerships: &[crate::save::arena::Value]) -> Vec<(usize, usize)> {
    let mut first_of: HashMap<Option<(String, i64)>, usize> = HashMap::new();
    let mut addrs = Vec::with_capacity(partnerships.len());
    for (order, p) in partnerships.iter().enumerate() {
        let addr = if p.tag == TAG_OBJ {
            save.get_prop_by_name(p.payload, "importAddress")
                .and_then(|v| save.address(v))
        } else {
            None
        };
        first_of.entry(addr.clone()).or_insert(order);
        addrs.push(addr);
    }
    addrs
        .into_iter()
        .enumerate()
        .map(|(order, addr)| (first_of[&addr], order))
        .collect()
}

pub fn contract_list(mut contracts: Vec<ContractRec>) -> Vec<ContractRec> {
    contracts.sort_by_key(|c| c.rank);
    contracts
}

pub struct ImportLevel {
    pub smart: bool,
    pub level: Option<i64>,
    pub at: Option<usize>,
    pub plain_before: i64,
    pub plain_after: i64,
}

pub fn import_level(drops: &[DropSpec]) -> ImportLevel {
    let mut stock: i64 = 0;
    let mut holds: Option<usize> = None;
    let mut last: Option<usize> = None;
    for (i, drop) in drops.iter().enumerate() {
        let brought = if drop.smart {
            last = Some(i);
            let b = (drop.amount - stock.max(0)).max(0);
            if b > 0 {
                holds = Some(i);
            }
            b
        } else {
            drop.amount
        };
        stock += brought;
    }
    let Some(last_i) = last else {
        return ImportLevel {
            smart: false,
            level: None,
            at: None,
            plain_before: 0,
            plain_after: 0,
        };
    };
    let at = holds.unwrap_or(last_i);
    let plain_before: i64 = drops[..at]
        .iter()
        .filter(|d| !d.smart)
        .map(|d| d.amount)
        .sum();
    let plain_after: i64 = drops[at + 1..]
        .iter()
        .filter(|d| !d.smart)
        .map(|d| d.amount)
        .sum();
    ImportLevel {
        smart: true,
        level: Some(drops[at].amount),
        at: Some(at),
        plain_before,
        plain_after,
    }
}

pub fn import_drop_i64(stock: i64, drops: &[DropSpec]) -> i64 {
    let mut brought: i64 = 0;
    for drop in drops {
        if drop.smart {
            brought += (drop.amount - (stock + brought).max(0)).max(0);
        } else {
            brought += drop.amount;
        }
    }
    brought
}

pub fn import_drop_f64(stock: f64, drops: &[DropSpec]) -> f64 {
    let mut brought = 0.0f64;
    for drop in drops {
        if drop.smart {
            brought += (drop.amount as f64 - (stock + brought).max(0.0)).max(0.0);
        } else {
            brought += drop.amount as f64;
        }
    }
    brought
}

pub fn import_drop(stock: f64, drops: &[(i64, bool)]) -> f64 {
    let mut brought = 0.0f64;
    for &(amount, smart) in drops {
        if smart {
            brought += (amount as f64 - (stock + brought).max(0.0)).max(0.0);
        } else {
            brought += amount as f64;
        }
    }
    brought
}

pub fn import_pass_pairs(drops: &[(i64, bool)], at: usize, level: i64) -> i64 {
    let mut brought: i64 = 0;
    for (i, &(amount, smart)) in drops.iter().enumerate() {
        let amt = if i == at { level } else { amount };
        if smart {
            brought += (amt - brought.max(0)).max(0);
        } else {
            brought += amt;
        }
    }
    brought
}

pub fn level_for_pairs(drops: &[(i64, bool)], at: usize, need: f64) -> i64 {
    let step = SUPPLY_ROUND_TO;
    let mut lo: i64 = 0;
    let mut hi: i64 = (need.max(0.0) / (step as f64)).ceil() as i64;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if (import_pass_pairs(drops, at, mid * step) as f64) >= need {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo * step
}

pub fn raise_import_supply(supply: &ImportSupply, need: f64) -> i64 {
    if supply.smart
        && !supply.pass.is_empty()
        && let Some(at) = supply.level_at
    {
        let pairs: Vec<(i64, bool)> = supply.pass.iter().map(|d| (d.amount, d.smart)).collect();
        return level_for_pairs(&pairs, at, need);
    }
    if supply.smart {
        return ceil_ten((need - supply.plain_after as f64).max(0.0));
    }
    ceil_ten(need)
}

pub fn raise_import_json(entry: &JsonValue, need: f64) -> i64 {
    let smart = json_bool(entry.get("smart"));
    if smart
        && let Some(pass) = entry.get("pass").and_then(|v| v.as_array())
        && !pass.is_empty()
        && let Some(at) = entry.get("levelAt").and_then(|v| v.as_i64())
        && at >= 0
        && (at as usize) < pass.len()
    {
        let pairs: Vec<(i64, bool)> = pass
            .iter()
            .map(|d| (json_i64(d.get("amount")), json_bool(d.get("smart"))))
            .collect();
        return level_for_pairs(&pairs, at as usize, need);
    }
    if smart {
        let plain_after = json_f64(entry.get("plainAfter"));
        return ceil_ten((need - plain_after).max(0.0));
    }
    ceil_ten(need)
}

pub fn ordinal_msg(n: i64) -> JsonValue {
    let rem100 = n.rem_euclid(100);
    if (10..=20).contains(&rem100) {
        return msg_s("sb.py.ord.th", "{n}th", vec![("n", MsgVal::Int(n))]);
    }
    match n.rem_euclid(10) {
        1 => msg_s("sb.py.ord.st", "{n}st", vec![("n", MsgVal::Int(n))]),
        2 => msg_s("sb.py.ord.nd", "{n}nd", vec![("n", MsgVal::Int(n))]),
        3 => msg_s("sb.py.ord.rd", "{n}rd", vec![("n", MsgVal::Int(n))]),
        _ => msg_s("sb.py.ord.th", "{n}th", vec![("n", MsgVal::Int(n))]),
    }
}

pub fn level_name(
    contracts: &[ContractRec],
    importer: Option<&str>,
    order: Option<usize>,
) -> JsonValue {
    let Some(imp) = importer else {
        return JsonValue::Null;
    };
    let own: Vec<usize> = contracts
        .iter()
        .filter(|c| c.importer == imp)
        .map(|c| c.order)
        .collect();
    if own.len() < 2 {
        return js(imp);
    }
    let Some(ord) = order else {
        return js(imp);
    };
    let Some(pos) = own.iter().position(|&o| o == ord) else {
        return js(imp);
    };
    let nth = ordinal_msg((pos + 1) as i64);
    msg_s(
        "sb.py.levelName",
        "{importer}, its {nth} of {n} contracts here",
        vec![
            ("importer", MsgVal::Str(imp.to_string())),
            ("nth", MsgVal::from_json(&nth)),
            ("n", MsgVal::Int(own.len() as i64)),
        ],
    )
}

pub fn smart_words(level: i64, plain_after: i64, plain_before: i64) -> JsonValue {
    let params = || {
        vec![
            ("level", MsgVal::Int(level)),
            ("before", MsgVal::Int(plain_before)),
            ("after", MsgVal::Int(plain_after)),
        ]
    };
    if plain_before != 0 && plain_before > level {
        if plain_after != 0 {
            return msg_s(
                "f.smart.passes.plus",
                "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already passes the {level:,} level, plus {after:,} a week on top",
                params(),
            );
        }
        return msg_s(
            "f.smart.passes",
            "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already passes the {level:,} level",
            params(),
        );
    }
    if plain_before != 0 && plain_before == level {
        if plain_after != 0 {
            return msg_s(
                "f.smart.reaches.plus",
                "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already reaches the {level:,} level, plus {after:,} a week on top",
                params(),
            );
        }
        return msg_s(
            "f.smart.reaches",
            "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already reaches the {level:,} level",
            params(),
        );
    }
    if plain_before != 0 {
        if plain_after != 0 {
            return msg_s(
                "f.smart.counting.plus",
                "Smart Delivery keeps {level:,} in stock, counting the {before:,} a week delivered before it, plus {after:,} a week on top",
                params(),
            );
        }
        return msg_s(
            "f.smart.counting",
            "Smart Delivery keeps {level:,} in stock, counting the {before:,} a week delivered before it",
            params(),
        );
    }
    if plain_after != 0 {
        return msg_s(
            "f.smart.plus",
            "Smart Delivery keeps {level:,} in stock, plus {after:,} a week on top",
            params(),
        );
    }
    msg_s(
        "f.smart",
        "Smart Delivery keeps {level:,} in stock",
        params(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn scheduled_import_gap(
    stock: f64,
    per_day: f64,
    weekly: &[f64; 7],
    day: i64,
    deliveries: &[DropSpec],
    left_today: f64,
    rounds: bool,
    added: Option<&HashMap<i64, f64>>,
    steady: Option<(f64, f64)>,
) -> Option<ScheduledGap> {
    let mut drops: HashMap<i64, Vec<DropSpec>> = HashMap::new();
    for delivery in deliveries {
        if delivery.day >= day {
            drops.entry(delivery.day).or_default().push(delivery.clone());
        }
    }
    if drops.len() < 2 {
        return None;
    }
    for same_day in drops.values_mut() {
        same_day.sort_by_key(|d| d.rank);
    }
    let until = *drops.keys().max().unwrap();
    let last = until + if rounds { 1 } else { 0 };

    let walk = |extra: f64| -> (f64, Option<i64>, f64) {
        let mut remaining = stock + extra;
        let mut elapsed = 0.0f64;
        let mut low = 0.0f64;
        let mut cover: Option<f64> = None;
        let mut runs_out: Option<i64> = None;
        for when in day..last {
            if !rounds
                && let Some(same) = drops.get(&when)
            {
                remaining += import_drop_f64(remaining, same);
            }
            let share = if when == day { left_today } else { 1.0 };
            let add = added.and_then(|a| a.get(&when).copied()).unwrap_or(0.0);
            let mut use_v = (per_day * weekly[when.rem_euclid(7) as usize] + add) * share;
            let mut eat = steady_on(steady, when - day, when < until);
            if !rounds {
                use_v += eat;
                eat = 0.0;
            }
            if use_v > remaining && cover.is_none() {
                cover = Some(if use_v != 0.0 {
                    elapsed + share * remaining.max(0.0) / use_v
                } else {
                    elapsed
                });
                runs_out = Some(when);
            }
            remaining -= use_v;
            if remaining < low {
                low = remaining;
            }
            if rounds
                && let Some(same) = drops.get(&when)
            {
                remaining += import_drop_f64(remaining, same);
            }
            if eat != 0.0 {
                if eat > remaining && cover.is_none() {
                    cover = Some(elapsed + share * remaining.max(0.0) / eat);
                    runs_out = Some(when);
                }
                remaining -= eat;
                if remaining < low {
                    low = remaining;
                }
            }
            elapsed += share;
        }
        (cover.unwrap_or(elapsed), runs_out, -low)
    };

    let (cover, runs_out, deficit) = walk(0.0);
    let mut catch_up = deficit.ceil() as i64;
    if deficit > 0.0 && drops.values().any(|v| v.iter().any(|d| d.smart)) {
        let hi_sum: f64 = (day..last)
            .map(|when| {
                let share = if when == day { left_today } else { 1.0 };
                let add = added.and_then(|a| a.get(&when).copied()).unwrap_or(0.0);
                ((per_day * weekly[when.rem_euclid(7) as usize] + add) * share).max(0.0)
                    + steady_on(steady, when - day, when < until)
            })
            .sum();
        let mut lo: i64 = 0;
        let mut hi: i64 = hi_sum.ceil() as i64;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if walk(mid as f64).1.is_none() {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        catch_up = lo;
    }
    Some(ScheduledGap {
        until,
        cover,
        runs_out,
        catch_up,
    })
}

pub fn coming_week(points: &[(f64, f64)], day: i64) -> Option<f64> {
    if points.len() < 2 {
        return None;
    }
    let n = points.len() as f64;
    let mx = points.iter().map(|p| p.0).sum::<f64>() / n;
    let my = points.iter().map(|p| p.1).sum::<f64>() / n;
    let spread: f64 = points.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let slope = if spread != 0.0 {
        points
            .iter()
            .map(|p| (p.0 - mx) * (p.1 - my))
            .sum::<f64>()
            / spread
    } else {
        0.0
    };
    Some((my + slope * ((day + 3) as f64 - mx)).max(0.0))
}

pub struct SupplyImportsResult {
    pub imports: OrderedMap<(String, String), ImportSupply>,
    pub configured: OrderedMap<(String, String), Vec<ContractRec>>,
    pub next_day: Option<i64>,
}

type WholesaleContractDeals = HashMap<(String, String), Vec<(Option<f64>, i64, bool)>>;

pub fn supply_imports(save: &Save, names: &Names, day: i64) -> SupplyImportsResult {
    let mut imports: OrderedMap<(String, String), ImportSupply> = OrderedMap::new();
    let mut contracts_at: OrderedMap<(String, String), Vec<ContractRec>> = OrderedMap::new();
    let mut next_day: Option<i64> = None;
    let partnerships = save.root_items("importPartnerships");
    let ranks = import_ranks(save, &partnerships);
    for (order, partnership) in partnerships.iter().enumerate() {
        if partnership.tag != TAG_OBJ {
            continue;
        }
        let pobj = partnership.payload;
        let arrives = save.prop_i64(pobj, "nextDeliveryDay").unwrap_or(0);
        let active = save.prop_bool(pobj, "isActive").unwrap_or(false);
        let smart = save.prop_bool(pobj, "isTarget").unwrap_or(false);
        let importer = save
            .get_prop_by_name(pobj, "importAddress")
            .and_then(|v| save.address(v));
        let rank = ranks[order];
        let who = importer_name(names, importer.as_ref());
        if active && arrives >= day {
            next_day = Some(match next_day {
                None => arrives,
                Some(prev) => prev.min(arrives),
            });
        }
        let pid = prop_json_or_null(save, pobj, "id");
        let repeating = save.prop_bool(pobj, "isRepeatingOrder").unwrap_or(false);
        let agent = save
            .prop_deref(pobj, "employeeInstanceId")
            .is_some_and(|v| v.tag != TAG_NULL);
        for (place, product) in save.prop_items(pobj, "products").into_iter().enumerate() {
            if product.tag != TAG_OBJ {
                continue;
            }
            let pr_obj = product.payload;
            let wh_addr = save
                .get_prop_by_name(pr_obj, "assignedWarehouse")
                .and_then(|v| save.address(v));
            let warehouse = site_key(wh_addr.as_ref());
            if warehouse.is_empty() {
                continue;
            }
            let item_name = save
                .prop_str(pr_obj, "itemName")
                .unwrap_or("")
                .to_string();
            let ordered = save.prop_i64(pr_obj, "amountOrderedLastWeek").unwrap_or(0);
            let amount = save.prop_i64(pr_obj, "amount").unwrap_or(0);
            let line = (warehouse, item_name);
            contracts_at
                .entry_or_insert_with(line.clone(), Vec::new)
                .push(ContractRec {
                    order,
                    group: rank.0,
                    product: place,
                    rank,
                    id: pid.clone(),
                    importer: who.clone(),
                    smart,
                    amount,
                    last_week: ordered,
                    active,
                    repeating,
                    agent,
                });
            if amount == 0 && ordered == 0 {
                continue;
            }
            let supply = imports.entry_or_insert_with(line, || ImportSupply {
                weekly: 0,
                last_week: 0,
                arrived: 0,
                arrives,
                active: false,
                from: String::new(),
                suppliers_active: Vec::new(),
                suppliers_paused: Vec::new(),
                suppliers_zero: Vec::new(),
                history_active: 0,
                history_paused: 0,
                history_zero: 0,
                paused_weekly: 0,
                deliveries: Vec::new(),
                drops_active: Vec::new(),
                drops_paused: Vec::new(),
                drops_zero: Vec::new(),
                smart: false,
                target: None,
                plain_after: 0,
                plain_before: 0,
                pass: Vec::new(),
                level_at: None,
                level_importer: None,
                level_id: None,
                plain: 0,
                contracts: Vec::new(),
                level_name: JsonValue::Null,
            });
            let supplying = active && amount > 0;
            let drop = DropSpec {
                day: arrives,
                amount,
                smart,
                rank,
                importer: who.clone(),
                id: pid.clone(),
            };
            if supplying {
                supply.arrives = if supply.deliveries.is_empty() {
                    arrives
                } else {
                    supply.arrives.min(arrives)
                };
                supply.deliveries.push(drop.clone());
                supply.drops_active.push(drop);
                supply.history_active += ordered;
                if !supply.suppliers_active.contains(&who) {
                    supply.suppliers_active.push(who.clone());
                }
            } else if !active {
                supply.drops_paused.push(drop);
                supply.history_paused += ordered;
                if !supply.suppliers_paused.contains(&who) {
                    supply.suppliers_paused.push(who.clone());
                }
            } else {
                supply.drops_zero.push(drop);
                supply.history_zero += ordered;
                if !supply.suppliers_zero.contains(&who) {
                    supply.suppliers_zero.push(who.clone());
                }
            }
            supply.active = supply.active || active;
            supply.arrived += ordered;
        }
    }

    for (line, supply) in imports.iter_mut() {
        supply.drops_active.sort_by_key(|d| d.rank);
        supply.drops_paused.sort_by_key(|d| d.rank);
        supply.drops_zero.sort_by_key(|d| d.rank);
        supply.deliveries.sort_by_key(|d| d.rank);
        supply.weekly = import_drop_i64(0, &supply.drops_active);
        supply.paused_weekly = import_drop_i64(0, &supply.drops_paused);
        let group = if supply.weekly != 0 {
            0
        } else if supply.paused_weekly != 0 {
            1
        } else {
            2
        };
        supply.last_week = match group {
            0 => supply.history_active,
            1 => supply.history_paused,
            _ => supply.history_zero,
        };
        supply.from = match group {
            0 => supply.suppliers_active.join(", "),
            1 => supply.suppliers_paused.join(", "),
            _ => supply.suppliers_zero.join(", "),
        };
        if group == 1 {
            supply.active = false;
        }
        let lead = match group {
            0 => supply.drops_active.clone(),
            1 => supply.drops_paused.clone(),
            _ => supply.drops_zero.clone(),
        };
        let holds = import_level(&lead);
        supply.smart = holds.smart;
        supply.target = holds.level;
        supply.plain_after = holds.plain_after;
        supply.plain_before = holds.plain_before;
        supply.level_at = holds.at;
        let named = if holds.smart {
            holds.at.and_then(|i| lead.get(i)).cloned()
        } else {
            None
        };
        supply.level_importer = named.as_ref().map(|d| d.importer.clone());
        supply.level_id = named.as_ref().map(|d| d.id.clone());
        supply.plain = lead.iter().filter(|d| !d.smart).map(|d| d.amount).sum();
        supply.pass = lead;
        let contracts = contracts_at
            .get(line)
            .cloned()
            .map(contract_list)
            .unwrap_or_default();
        supply.level_name = level_name(
            &contracts,
            named.as_ref().map(|d| d.importer.as_str()),
            named.as_ref().map(|d| d.rank.1),
        );
        supply.contracts = contracts;
    }

    let mut configured = OrderedMap::new();
    for (line, contracts) in contracts_at {
        if !imports.contains_key(&line) {
            configured.insert(line, contract_list(contracts));
        }
    }
    SupplyImportsResult {
        imports,
        configured,
        next_day,
    }
}

pub fn supply_wholesale(
    save: &Save,
    index: &HashMap<String, usize>,
    day: i64,
    spent_today: f64,
) -> OrderedMap<(String, String), WholesaleDeal> {
    let mut wholesale: OrderedMap<(String, String), WholesaleDeal> = OrderedMap::new();
    for contract in save.root_items("DeliveryContracts") {
        if contract.tag != TAG_OBJ {
            continue;
        }
        let cobj = contract.payload;
        if !save.prop_bool(cobj, "enabled").unwrap_or(false)
            || !save.prop_bool(cobj, "repeatingOrder").unwrap_or(false)
            || save.prop_bool(cobj, "isUrgentOrder").unwrap_or(false)
        {
            continue;
        }
        let shop_addr = save
            .get_prop_by_name(cobj, "businessAddress")
            .and_then(|v| save.address(v));
        let shop = site_key(shop_addr.as_ref());
        if !index.contains_key(&shop) {
            continue;
        }
        let due = prop_strict_int(save, cobj, "nextDeliveryDay");
        for entry in save.prop_items(cobj, "items") {
            if entry.tag != TAG_OBJ {
                continue;
            }
            let eobj = entry.payload;
            let Some(item) = save.prop_str(eobj, "itemName") else {
                continue;
            };
            if item.is_empty() {
                continue;
            }
            let amount = save.prop_i64(eobj, "amount").unwrap_or(0);
            if amount <= 0 {
                continue;
            }
            let deal = wholesale.entry_or_insert_with(
                (shop.clone(), item.to_string()),
                || WholesaleDeal {
                    weekly: 0,
                    day: None,
                    days: None,
                },
            );
            deal.weekly += amount;
            if let Some(d) = due {
                let raw_days = (d - day) as f64 - spent_today;
                if deal.days.is_none_or(|prev| raw_days < prev) {
                    deal.day = Some(WEEKDAYS[d.rem_euclid(7) as usize].to_string());
                    deal.days = Some(py_round(raw_days.max(0.0), 2));
                }
            }
        }
    }
    wholesale
}

pub fn wholesale_buy(need: f64, stock: f64, deliveries: &[(f64, i64)]) -> f64 {
    let mut sorted: Vec<(f64, i64)> = deliveries.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut received = 0.0f64;
    let mut extra = 0.0f64;
    for (days, amount) in sorted {
        let gap = need * days / 7.0 - stock - received;
        if gap > extra {
            extra = gap;
        }
        received += amount as f64;
    }
    extra.max(need - stock - received).max(0.0)
}

fn wholesale_contract_list(
    save: &Save,
    names: &Names,
    businesses: &[JsonValue],
    suppliers: &[JsonValue],
    products: &Map<String, JsonValue>,
) -> Vec<JsonValue> {
    let index: HashMap<String, usize> = businesses
        .iter()
        .enumerate()
        .filter_map(|(s, b)| Some((b.get("key")?.as_str()?.to_string(), s)))
        .collect();
    let named: HashMap<String, &JsonValue> = suppliers
        .iter()
        .filter_map(|s| Some((s.get("key")?.as_str()?.to_string(), s)))
        .collect();
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    let mut out = Vec::new();
    for contract in save.root_items("DeliveryContracts") {
        if contract.tag != TAG_OBJ {
            continue;
        }
        let cobj = contract.payload;
        let Some(shop_addr) = save
            .get_prop_by_name(cobj, "businessAddress")
            .and_then(|v| save.address(v))
        else {
            continue;
        };
        let Some(sup_addr) = save
            .get_prop_by_name(cobj, "wholesaleAddress")
            .and_then(|v| save.address(v))
        else {
            continue;
        };
        let shop = site_key(Some(&shop_addr));
        let supplier = site_key(Some(&sup_addr));
        let mut items = Vec::new();
        for entry in save.prop_items(cobj, "items") {
            if entry.tag != TAG_OBJ {
                continue;
            }
            let eobj = entry.payload;
            let Some(slug) = save.prop_str(eobj, "itemName").filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(amt_f) = prop_num_f64(save, eobj, "amount") else {
                continue;
            };
            if amt_f <= 0.0 {
                continue;
            }
            let price = products
                .get(slug)
                .and_then(|p| p.get("w"))
                .filter(|v| v.is_number())
                .cloned()
                .unwrap_or(JsonValue::Null);
            let mut im = Map::new();
            im.insert("slug".to_string(), js(slug));
            im.insert("item".to_string(), js(names.label(Some(slug), "-")));
            im.insert("amount".to_string(), ji(amt_f as i64));
            im.insert("price".to_string(), price);
            items.push(JsonValue::Object(im));
        }
        if items.is_empty() {
            continue;
        }
        let urgent = save.prop_bool(cobj, "isUrgentOrder").unwrap_or(false);
        let repeating = save.prop_bool(cobj, "repeatingOrder").unwrap_or(false);
        let due = prop_strict_int(save, cobj, "nextDeliveryDay");
        let n = *seen.entry((shop.clone(), supplier.clone())).or_insert(0);
        *seen.get_mut(&(shop.clone(), supplier.clone())).unwrap() += 1;
        let vendor = named.get(&supplier).copied();
        let fee_raw = save
            .prop_deref(cobj, "deliveryFee")
            .filter(|&v| super::common::val_is_num(v))
            .map(|v| save.value_to_json(v))
            .or_else(|| vendor.and_then(|v| v.get("fee").filter(|f| f.is_number()).cloned()))
            .unwrap_or(JsonValue::Null);
        let supplier_name = vendor
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| names.addr(Some((sup_addr.0.as_str(), sup_addr.1))));
        let mut cm = Map::new();
        cm.insert("id".to_string(), js(format!("w:{shop}|{supplier}|{n}")));
        cm.insert("shop".to_string(), js(shop.clone()));
        cm.insert(
            "s".to_string(),
            index
                .get(&shop)
                .map(|&i| ji(i as i64))
                .unwrap_or(JsonValue::Null),
        );
        cm.insert("supplier".to_string(), js(supplier));
        cm.insert("supplierName".to_string(), js(supplier_name));
        cm.insert(
            "mode".to_string(),
            js(if urgent {
                "urgent"
            } else if repeating {
                "weekly"
            } else {
                "once"
            }),
        );
        cm.insert(
            "enabled".to_string(),
            jb(save.prop_bool(cobj, "enabled").unwrap_or(false)),
        );
        cm.insert("next".to_string(), due.map(ji).unwrap_or(JsonValue::Null));
        cm.insert("fee".to_string(), fee_raw);
        cm.insert("items".to_string(), JsonValue::Array(items));
        out.push(JsonValue::Object(cm));
    }
    out
}

static DEFAULT_STORE_RULES: OnceLock<JsonValue> = OnceLock::new();

fn default_store_rules() -> &'static JsonValue {
    DEFAULT_STORE_RULES.get_or_init(|| {
        let candidates = [
            Path::new("ba_store_rules.json").to_path_buf(),
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ba_store_rules.json"),
        ];
        for path in candidates {
            if let Ok(raw) = std::fs::read_to_string(&path)
                && let Ok(parsed) = serde_json::from_str::<JsonValue>(&raw)
                && parsed.is_object()
            {
                return parsed;
            }
        }
        JsonValue::Object(Map::new())
    })
}

pub fn wholesale_shopping(save: &Save, names: &Names, businesses: &[JsonValue]) -> JsonValue {
    wholesale_shopping_with_rules(save, names, businesses, default_store_rules())
}

pub fn wholesale_shopping_with_rules(
    save: &Save,
    names: &Names,
    businesses: &[JsonValue],
    store_rules: &JsonValue,
) -> JsonValue {
    let empty_map = Map::new();
    let products = store_rules
        .get("products")
        .and_then(|v| v.as_object())
        .unwrap_or(&empty_map);
    let mut contacts: HashSet<(Option<String>, Option<i64>)> = HashSet::new();
    for c in save.root_items("Contacts") {
        if c.tag == TAG_OBJ {
            contacts.insert((
                save.prop_str(c.payload, "streetName").map(str::to_string),
                save.prop_i64(c.payload, "streetNumber"),
            ));
        }
    }
    let mut live_suppliers: HashMap<(Option<String>, Option<i64>), &JsonValue> = HashMap::new();
    if let Some(ws) = save
        .facts
        .as_ref()
        .and_then(|f| f.get("wholesalers"))
        .and_then(|v| v.as_array())
    {
        for s in ws {
            let st = s.get("street").and_then(|v| v.as_str()).map(str::to_string);
            let num = s.get("number").and_then(|v| v.as_i64());
            live_suppliers.insert((st, num), s);
        }
    }
    let mut suppliers = Vec::new();
    for reg in save.root_items("BuildingRegistrations") {
        if reg.tag != TAG_OBJ {
            continue;
        }
        let robj = reg.payload;
        if save.prop_str(robj, "businessTypeName") != Some("ba:businesstype_wholesalestore") {
            continue;
        }
        let addr_opt = address_of_opt(save, robj);
        let addr_pair = match (&addr_opt.0, addr_opt.1) {
            (Some(st), Some(n)) => Some((st.clone(), n)),
            _ => None,
        };
        let bname = save
            .prop_str(robj, "BusinessName")
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| names.street(addr_opt.0.as_deref()));
        let hours_vec = open_hours(save, robj);
        let hours_json = JsonValue::Array(
            hours_vec
                .into_iter()
                .map(|day_slots| {
                    JsonValue::Array(
                        day_slots
                            .into_iter()
                            .map(|[a, b]| JsonValue::Array(vec![ji(a), ji(b)]))
                            .collect(),
                    )
                })
                .collect(),
        );
        let live = live_suppliers.get(&addr_opt).copied();
        let mut prods: Vec<String> = live
            .and_then(|l| l.get("products"))
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        prods.sort();
        let fee = live
            .and_then(|l| l.get("fee"))
            .cloned()
            .unwrap_or(JsonValue::Null);
        let mut sm = Map::new();
        sm.insert(
            "key".to_string(),
            js(match addr_pair {
                Some(ref p) => site_key(Some(p)),
                None => format!(
                    "{}#{}",
                    addr_opt.0.as_deref().unwrap_or("None"),
                    addr_opt
                        .1
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "None".to_string())
                ),
            }),
        );
        sm.insert("name".to_string(), js(bname));
        sm.insert("contact".to_string(), jb(contacts.contains(&addr_opt)));
        sm.insert("hours".to_string(), hours_json);
        sm.insert(
            "closed".to_string(),
            jb(save.prop_bool(robj, "temporarilyClosed").unwrap_or(false)),
        );
        sm.insert(
            "products".to_string(),
            JsonValue::Array(prods.into_iter().map(js).collect()),
        );
        sm.insert("fee".to_string(), fee);
        suppliers.push(JsonValue::Object(sm));
    }

    let contracts_list = wholesale_contract_list(save, names, businesses, &suppliers, products);
    let mut rows = Vec::new();
    if !products.is_empty() {
        let (_edges, targets) = supply_plans(save, businesses);
        let day = save.root_i64("Day").unwrap_or(0);
        let hour = save.root_f64("Hour").unwrap_or(0.0);
        let minute = save.root_f64("Minute").unwrap_or(0.0) as i64;
        let now = (day as f64) + (hour + (minute as f64) / 60.0) / 24.0;
        let mut contracts: WholesaleContractDeals = HashMap::new();
        for contract in save.root_items("DeliveryContracts") {
            if contract.tag != TAG_OBJ {
                continue;
            }
            let cobj = contract.payload;
            if !save.prop_bool(cobj, "enabled").unwrap_or(false) {
                continue;
            }
            let addr = save
                .get_prop_by_name(cobj, "businessAddress")
                .and_then(|v| save.address(v));
            let key = site_key(addr.as_ref());
            let due = prop_num_f64(save, cobj, "nextDeliveryDay").filter(|d| d.is_finite());
            let recurring = save.prop_bool(cobj, "repeatingOrder").unwrap_or(false);
            let days = due.map(|d| d + (super::super::util::WHOLESALE_HOUR as f64) / 24.0 - now);
            for entry in save.prop_items(cobj, "items") {
                if entry.tag != TAG_OBJ {
                    continue;
                }
                let eobj = entry.payload;
                let Some(slug) = save.prop_str(eobj, "itemName").filter(|s| !s.is_empty()) else {
                    continue;
                };
                let amount = save.prop_i64(eobj, "amount").unwrap_or(0);
                if amount > 0 {
                    contracts
                        .entry((key.clone(), slug.to_string()))
                        .or_default()
                        .push((days, amount, recurring));
                }
            }
        }
        let SupplyImportsResult { imports, .. } = supply_imports(save, names, day);
        let care = "ba:itemname_haircareproduct";
        for (s, business) in businesses.iter().enumerate() {
            if json_str(business.get("status")) != "retail" || json_bool(business.get("closed")) {
                continue;
            }
            let mut lines: HashMap<String, JsonValue> = HashMap::new();
            if let Some(arr) = business.get("lines").and_then(|v| v.as_array()) {
                for line in arr {
                    let slug = json_str(line.get("slug"));
                    if !slug.is_empty() {
                        lines.insert(slug.to_string(), line.clone());
                    }
                }
            }
            let (service_use, service_use_is_int) =
                if json_str(business.get("typeSlug")) == "ba:businesstype_hairdresser" {
                    let mut sum = 0.0f64;
                    let mut all_int = true;
                    for (slug, line) in &lines {
                        if products
                            .get(slug.as_str())
                            .is_some_and(|p| json_bool(p.get("s")))
                            && !json_bool(line.get("retired"))
                        {
                            let (v, is_i) = week_sold_typed(business, line);
                            sum += v;
                            all_int = all_int && is_i;
                        }
                    }
                    (sum, all_int)
                } else {
                    (0.0, true)
                };
            if service_use != 0.0 && !lines.contains_key(care) {
                let mut cm = Map::new();
                cm.insert("slug".to_string(), js(care));
                cm.insert("item".to_string(), js(names.label(Some(care), "-")));
                cm.insert("units".to_string(), ji(0));
                cm.insert("rate".to_string(), ji(0));
                lines.insert(care.to_string(), JsonValue::Object(cm));
            }
            let bkey = json_str(business.get("key")).to_string();
            for slug in in_order_str(lines.keys().cloned()) {
                let line = &lines[&slug];
                let Some(product) = products.get(&slug) else {
                    continue;
                };
                if json_bool(product.get("s"))
                    || json_bool(product.get("k"))
                    || json_bool(line.get("issued"))
                    || json_bool(line.get("retired"))
                {
                    continue;
                }
                let stock = json_i64(line.get("units")).max(0);
                let (raw_week, raw_week_int) = week_sold_typed(business, line);
                let mut week_is_int = raw_week > 0.0 && raw_week_int;
                let mut week = raw_week.max(0.0);
                if slug == care && service_use != 0.0 {
                    let wf_val = line.get("weekFree");
                    let wf = json_f64(wf_val);
                    let wf_is_int = wf_val.is_none_or(|v| v.is_i64());
                    let min_v = wf.min(service_use);
                    let min_is_int = if wf <= service_use {
                        wf_is_int
                    } else {
                        service_use_is_int
                    };
                    let diff = week - min_v;
                    let diff_is_int = diff > 0.0 && week_is_int && min_is_int;
                    week = diff.max(0.0) + service_use;
                    week_is_int = diff_is_int && service_use_is_int;
                }
                let deals = contracts
                    .get(&(bkey.clone(), slug.clone()))
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]);
                let managed = if targets
                    .get(&(bkey.clone(), slug.clone()))
                    .is_some_and(|(a, _)| *a > 0)
                {
                    Some("route")
                } else if imports
                    .get(&(bkey.clone(), slug.clone()))
                    .is_some_and(|imp| imp.active)
                {
                    Some("import")
                } else {
                    None
                };
                let unknown = deals.iter().any(|(d, _, _)| d.is_none_or(|x| x <= 0.0));
                let mut arrivals: Vec<(f64, i64)> = deals
                    .iter()
                    .filter_map(|&(d, amt, _)| {
                        let days = d?;
                        if days > 0.0 && days < 7.0 {
                            Some((days, amt))
                        } else {
                            None
                        }
                    })
                    .collect();
                let young = json_i64(business.get("tradeDays")) < (MIN_TRADE_DAYS as i64);
                let reason = managed.or(if young {
                    Some("new")
                } else if week == 0.0 {
                    Some("no-sales")
                } else {
                    None
                });
                let need = week * (1.0 + SUPPLY_MARGIN);
                let weekly = if reason.is_none() {
                    Some(ceil_ten(need))
                } else {
                    None
                };
                let buy = if reason.is_none() && !unknown {
                    Some(wholesale_buy(need, stock as f64, &arrivals))
                } else {
                    None
                };
                let box_sz = product
                    .get("bx")
                    .and_then(|v| v.as_i64())
                    .filter(|&b| b > 0);
                let boxes = match (buy, box_sz) {
                    (Some(b), Some(bx)) => Some(py_round(b / (bx as f64), 9).ceil() as i64),
                    _ => None,
                };
                let buy_out = match (boxes, box_sz, buy) {
                    (Some(bx_cnt), Some(bx), _) => Some(bx_cnt * bx),
                    (_, _, Some(b)) => Some(b.ceil() as i64),
                    _ => None,
                };
                let scheduled: i64 = arrivals.iter().map(|&(_, amt)| amt).sum();
                arrivals.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                let current: i64 = deals
                    .iter()
                    .filter(|&&(_, _, rec)| rec)
                    .map(|&(_, amt, _)| amt)
                    .sum();
                let mut rm = Map::new();
                rm.insert("s".to_string(), ji(s as i64));
                rm.insert("slug".to_string(), js(slug));
                rm.insert("item".to_string(), js(json_str(line.get("item"))));
                rm.insert("stock".to_string(), ji(stock));
                rm.insert(
                    "week".to_string(),
                    if week_is_int {
                        ji(week as i64)
                    } else {
                        jf(py_round(week, 1))
                    },
                );
                rm.insert("box".to_string(), box_sz.map(ji).unwrap_or(JsonValue::Null));
                rm.insert(
                    "weekly".to_string(),
                    weekly.map(ji).unwrap_or(JsonValue::Null),
                );
                rm.insert("buy".to_string(), buy_out.map(ji).unwrap_or(JsonValue::Null));
                rm.insert("boxes".to_string(), boxes.map(ji).unwrap_or(JsonValue::Null));
                rm.insert("scheduled".to_string(), ji(scheduled));
                rm.insert(
                    "deliveries".to_string(),
                    JsonValue::Array(
                        arrivals
                            .into_iter()
                            .map(|(d, a)| JsonValue::Array(vec![jf(py_round(d, 3)), ji(a)]))
                            .collect(),
                    ),
                );
                rm.insert("current".to_string(), ji(current));
                rm.insert(
                    "reason".to_string(),
                    reason.map(js).unwrap_or(JsonValue::Null),
                );
                rm.insert("deliveryUnknown".to_string(), jb(unknown));
                rows.push(JsonValue::Object(rm));
            }
        }
    }

    let mut out = Map::new();
    out.insert("rows".to_string(), JsonValue::Array(rows));
    out.insert("margin".to_string(), jf(SUPPLY_MARGIN));
    out.insert("available".to_string(), jb(!products.is_empty()));
    out.insert("suppliers".to_string(), JsonValue::Array(suppliers));
    out.insert("contracts".to_string(), JsonValue::Array(contracts_list));
    JsonValue::Object(out)
}
