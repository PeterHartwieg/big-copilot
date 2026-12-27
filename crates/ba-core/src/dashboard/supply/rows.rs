use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::msg::{MsgVal, WEEKDAYS, msg_s};
use crate::save::arena::{Save, TAG_OBJ};
use crate::save::names::Names;
use crate::street_food;

use super::super::util::{
    COVER_NOISE_DAYS, DEAD_UNITS, FEED_SLACK, FIT_TIGHT, GRAPH_MIN_STOCK, IDLE_UNITS, IDLE_WEEKS,
    LASTS_CAP, MIN_TRADE_DAYS, PIER_STREET, SIZING_MODES, address_of, fit, importer_key,
    importer_name, jb, jf, ji, js, money, py_round, py_round_int, site_key,
};
use super::common::{
    FLAT_WEEK, IdleFactsMap, LOGISTICS_SKILL, OrderedMap, PURCHASING_SKILL, Pair, fit_rank,
    in_order_items, in_order_str, item_to_json, json_bool, json_f64, json_i64, json_str,
    line_trade_rate, mode_changes, node_fit, prop_json_or_null, prop_strict_int, py_sum_f64,
    vehicle_destinations,
};
use super::facts::supply_fact;
use super::flow::{EdgesMap, WalkMap};
use super::imports::{
    DropSpec, ImportSupply, WholesaleDeal, deepest_use, import_catch_up, import_drop_f64,
    import_setting, scheduled_import_gap,
};
use super::{DeliveryLog, customer_driven};

#[allow(clippy::too_many_arguments)]
pub fn supply_depot_rows(
    walked: &WalkMap,
    eats: &HashMap<(String, String), (f64, f64)>,
    made: &HashMap<(String, String), f64>,
    businesses: &[JsonValue],
    index: &HashMap<String, usize>,
    edges: &EdgesMap,
    held: &HashMap<String, HashMap<String, i64>>,
    imports: &OrderedMap<(String, String), ImportSupply>,
    drops: &HashMap<(String, String), Vec<DropSpec>>,
    rounds_today: &HashSet<(String, String)>,
    day: i64,
    left_today: f64,
    beat: &dyn Fn(&JsonValue) -> [f64; 7],
    peak_of: &dyn Fn(&JsonValue) -> (f64, Option<String>),
) -> (Vec<JsonValue>, HashMap<(String, String), f64>) {
    let mut rows: Vec<JsonValue> = Vec::new();
    let mut weekly_use: HashMap<(String, String), f64> = HashMap::new();

    for business in businesses {
        let status = json_str(business.get("status"));
        if status != "overhead" && status != "support" {
            continue;
        }
        let bkey = json_str(business.get("key")).to_string();
        let Some(lines_arr) = business.get("lines").and_then(|v| v.as_array()) else {
            continue;
        };
        for line in lines_arr {
            let item = json_str(line.get("slug")).to_string();
            let pair = (bkey.clone(), item.clone());
            let Some(supply) = imports.get(&pair) else {
                continue;
            };
            let node = walked.get(&pair);
            let mut per_day = node.map(|n| n.use_val).unwrap_or(0.0);
            let eaten = eats.get(&pair).map(|x| x.0).unwrap_or(0.0).min(per_day);
            let onward = per_day - eaten;
            if per_day <= 0.0 {
                continue;
            }
            let driven = customer_driven(businesses, index, edges, &bkey, &item, &HashSet::new());
            let mut off = 0.0f64;
            let mut before: HashMap<i64, f64> = HashMap::new();
            let mut replayed: Vec<(String, f64, f64, f64, f64, i64)> = Vec::new();
            if let Some(n) = node {
                for (dest, &(asked_use, _asked_need)) in n.asked.iter() {
                    let dp = (dest.clone(), item.clone());
                    let dnode = walked.get(&dp);
                    let plain: f64 = drops
                        .get(&dp)
                        .map(|ds| {
                            ds.iter()
                                .filter(|d| !d.smart)
                                .map(|d| d.amount as f64)
                                .sum::<f64>()
                                / 7.0
                        })
                        .unwrap_or(0.0);
                    let routes_use: f64 = dnode
                        .map(|dn| dn.demand.values().map(|x| x.0).sum())
                        .unwrap_or(0.0);
                    let there = imports.get(&dp);
                    if plain <= 0.0 || routes_use <= 0.0 || there.is_none_or(|t| !t.active) {
                        continue;
                    }
                    let dest_use = dnode.map(|dn| dn.use_val).unwrap_or(0.0);
                    let left = (dest_use - plain).max(0.0);
                    let reduced = asked_use * (1.0 - left / routes_use).max(0.0);
                    off += reduced;
                    replayed.push((
                        dest.clone(),
                        asked_use,
                        reduced,
                        routes_use,
                        dest_use,
                        there.unwrap().arrives,
                    ));
                }
            }
            let replayed_sum: f64 = replayed.iter().map(|r| r.1).sum();
            let serves_more = per_day - replayed_sum > 0.5;
            let mut tops_up: HashMap<String, (f64, i64)> = HashMap::new();
            for (dest, asked_use, reduced, routes_use, dest_use, arrives) in replayed {
                let mut dest_stock = held
                    .get(&dest)
                    .and_then(|m| m.get(&item))
                    .copied()
                    .unwrap_or(0) as f64;
                let dest_week =
                    if customer_driven(businesses, index, edges, &dest, &item, &HashSet::new()) {
                        beat(&businesses[index[&dest]])
                    } else {
                        FLAT_WEEK
                    };
                let target = edges
                    .get(&bkey)
                    .map(|legs| {
                        legs.iter()
                            .filter(|(d, i, _)| d == &dest && i == &item)
                            .map(|(_, _, a)| *a)
                            .max()
                            .unwrap_or(0)
                    })
                    .unwrap_or(0);
                let mut charged = 0.0f64;
                let last = if serves_more {
                    arrives.saturating_add(1)
                } else {
                    arrives
                }
                .min(day.saturating_add(36_500));
                for when in day..day.max(last) {
                    let draw = dest_use * dest_week[when.rem_euclid(7) as usize];
                    let fill = if serves_more {
                        let f = if target != 0 {
                            ((target as f64) - dest_stock).max(0.0)
                        } else {
                            (draw - dest_stock).max(0.0)
                        };
                        dest_stock = (dest_stock + f - draw).max(0.0);
                        f
                    } else {
                        let f = (draw - dest_stock).max(0.0);
                        dest_stock = (dest_stock - draw).max(0.0);
                        f
                    };
                    let part = fill * asked_use / routes_use;
                    charged += part;
                    *before.entry(when).or_insert(0.0) += part - (asked_use - reduced);
                }
                if charged > 0.0 {
                    tops_up.insert(dest, (charged, target));
                }
            }
            let physical = if onward > 0.0 {
                (1.0 - off / onward).max(0.0)
            } else {
                1.0
            };

            let mut weekly = if driven { beat(business) } else { FLAT_WEEK };
            let (factor, peak_day) = if driven {
                peak_of(business)
            } else {
                (1.0, None)
            };

            let gross = per_day;
            let routed = (node.map(|n| n.credit).unwrap_or(0.0)
                + made.get(&pair).copied().unwrap_or(0.0))
            .min(gross);
            let week_draw: f64 = py_sum_f64((0..7).map(|wd| onward * weekly[wd])) + 7.0 * eaten;
            let covered = node.is_some_and(|n| n.covered);
            let import_avg = if routed != 0.0 {
                if covered {
                    0.0
                } else {
                    (week_draw / 7.0 - routed).max(0.0)
                }
            } else {
                gross
            };
            weekly_use.insert(pair.clone(), import_avg * 7.0);

            let to_drop = if supply.active {
                (supply.arrives - day).max(1)
            } else {
                7
            };
            let held_behind: f64 = node
                .map(|n| {
                    n.senders
                        .iter()
                        .map(|sender| {
                            held.get(sender)
                                .and_then(|m| m.get(&item))
                                .copied()
                                .unwrap_or(0) as f64
                        })
                        .sum()
                })
                .unwrap_or(0.0);
            let mut walk_routed = if let Some(n) = node
                && n.inbound
            {
                gross
                    .min(n.reach as f64)
                    .min(n.potential + held_behind / (to_drop as f64))
            } else {
                0.0
            };
            walk_routed = walk_routed.max(routed);

            let mut walk_weekly = weekly;
            let mut walk_per_day = onward * physical;
            if walk_routed != 0.0 {
                for wd in 0..7 {
                    walk_weekly[wd] = onward * physical * weekly[wd] - walk_routed;
                    weekly[wd] = onward * weekly[wd] - walk_routed;
                }
                walk_per_day = 1.0;
                per_day = 1.0;
            } else {
                per_day = onward;
            }

            let rounds = edges
                .get(&bkey)
                .is_some_and(|legs| legs.iter().any(|(d, i, _)| i == &item && d != &bkey));
            let today = if rounds {
                if rounds_today.contains(&pair) {
                    0.0
                } else {
                    1.0
                }
            } else {
                left_today
            };
            let steady = if eaten != 0.0 {
                Some((eaten, left_today))
            } else {
                None
            };
            let landing = if supply.active && rounds {
                Some(supply.arrives)
            } else {
                None
            };
            let units = json_i64(line.get("units"));

            let cover_walk = |extra: &HashMap<i64, f64>| -> (f64, Option<i64>) {
                let mut remaining = units as f64;
                let mut cover = 0.0f64;
                let mut runs_out: Option<i64> = None;
                let mut broke = false;
                for ahead in 0..(LASTS_CAP as i64) {
                    let share = if ahead == 0 { today } else { 1.0 };
                    let wd = (day + ahead).rem_euclid(7) as usize;
                    let add = extra.get(&(day + ahead)).copied().unwrap_or(0.0);
                    let today_use = (walk_per_day * walk_weekly[wd] + add) * share
                        + super::imports::steady_on(steady, ahead, landing != Some(day + ahead));
                    if today_use <= 0.0 {
                        remaining -= today_use;
                        cover += share;
                        continue;
                    }
                    if remaining <= today_use {
                        cover += share * remaining / today_use;
                        runs_out = Some(day + ahead);
                        broke = true;
                        break;
                    }
                    remaining -= today_use;
                    cover += share;
                }
                if !broke {
                    cover = LASTS_CAP;
                }
                (cover, runs_out)
            };

            let (mut cover, mut runs_out) = cover_walk(&before);
            let until_drop = |when: i64| -> f64 {
                ((when - day - 1) as f64 + today + if rounds { 1.0 } else { 0.0 }).max(0.0)
            };

            let start = if supply.active { supply.arrives } else { day };
            let week_need = if routed != 0.0 {
                import_avg * 7.0
            } else if walk_routed != 0.0 {
                week_draw
            } else {
                py_sum_f64(
                    (0..7).map(|ahead| per_day * weekly[(start + ahead).rem_euclid(7) as usize]),
                ) + 7.0 * eaten
            };

            let mut due = if supply.active {
                Some(until_drop(supply.arrives))
            } else {
                None
            };
            let horizon = covered && due.is_none();
            let week_on = day + if rounds { 6 } else { 7 };
            if horizon {
                due = Some(until_drop(week_on));
            }

            let order_fit = if week_need != 0.0 && supply.weekly == 0 {
                "short"
            } else {
                fit(week_need, supply.weekly as f64)
            };

            let slack = COVER_NOISE_DAYS.max(if import_avg != 0.0 {
                FIT_TIGHT * week_need / import_avg
            } else {
                0.0
            });
            let mut short_by = due.map(|d| (d - cover).max(0.0)).unwrap_or(0.0);
            let mut cover_fit = if short_by > slack {
                "short"
            } else if short_by > 0.0 {
                "tight"
            } else {
                "ok"
            };
            let mut catch_up = if supply.active || horizon {
                Some(import_catch_up(
                    units as f64,
                    walk_per_day,
                    &walk_weekly,
                    day,
                    if horizon { week_on } else { supply.arrives },
                    today,
                    rounds,
                    Some(&before),
                    steady,
                    supply.active,
                ))
            } else {
                None
            };
            let schedule = scheduled_import_gap(
                units as f64,
                walk_per_day,
                &walk_weekly,
                day,
                &supply.deliveries,
                today,
                rounds,
                Some(&before),
                steady,
            );
            let stock_cover = cover;
            let until = if let Some(ref sched) = schedule {
                cover = sched.cover;
                runs_out = sched.runs_out;
                let d = until_drop(sched.until);
                due = Some(d);
                short_by = (d - cover).max(0.0);
                cover_fit = if short_by > slack {
                    "short"
                } else if short_by > 0.0 {
                    "tight"
                } else {
                    "ok"
                };
                catch_up = Some(sched.catch_up);
                sched.until
            } else if horizon {
                week_on
            } else {
                supply.arrives
            };

            let (level, reason): (&str, Option<&str>) = if covered && cover_fit == "ok" {
                ("ok", None)
            } else if covered {
                (
                    if cover_fit == "short" {
                        "critical"
                    } else {
                        "warn"
                    },
                    Some("shortfall"),
                )
            } else if !supply.active {
                (
                    if cover < 7.0 { "critical" } else { "warn" },
                    Some("paused"),
                )
            } else if order_fit == "short" {
                ("critical", Some("order"))
            } else if cover_fit == "short" {
                ("critical", Some("shortfall"))
            } else if order_fit == "tight" {
                ("warn", Some("order"))
            } else if cover_fit == "tight" {
                ("warn", Some("shortfall"))
            } else {
                ("ok", None)
            };

            let empty_extra = HashMap::new();
            let tops = if reason == Some("shortfall")
                && !tops_up.is_empty()
                && let Some(d) = due
                && cover_walk(&empty_extra).0 >= d
            {
                let mut best: Option<(&String, (f64, i64))> = None;
                for (dk, &dv) in &tops_up {
                    let take = match best {
                        None => true,
                        Some((bk, bv)) => match dv.0.total_cmp(&bv.0) {
                            std::cmp::Ordering::Greater => true,
                            std::cmp::Ordering::Equal => dk > bk,
                            std::cmp::Ordering::Less => false,
                        },
                    };
                    if take {
                        best = Some((dk, dv));
                    }
                }
                best.map(|(dk, (_, tgt))| vec![ji(index[dk] as i64), ji(tgt)])
            } else {
                None
            };

            let due_need = deepest_use(
                walk_per_day,
                &walk_weekly,
                day,
                if supply.active {
                    supply.arrives
                } else {
                    week_on
                },
                today,
                rounds,
                Some(&before),
                steady,
                supply.active,
            );
            let carry = if walk_routed != 0.0 {
                let d_until = if horizon {
                    week_on
                } else if supply.active {
                    supply.arrives
                } else {
                    until
                };
                let deep = deepest_use(
                    walk_per_day,
                    &walk_weekly,
                    day,
                    d_until,
                    today,
                    rounds,
                    Some(&before),
                    steady,
                    supply.active,
                );
                let alt = match catch_up {
                    Some(c) if c != 0 => (units + c) as f64,
                    _ => 0.0,
                };
                Some(py_round_int(deep.max(alt)))
            } else {
                None
            };

            let mut rm = Map::new();
            rm.insert("s".to_string(), ji(index[&bkey] as i64));
            rm.insert("item".to_string(), js(json_str(line.get("item"))));
            rm.insert("slug".to_string(), js(item));
            rm.insert("stock".to_string(), ji(units));
            if let Some(t) = tops {
                rm.insert("topsUp".to_string(), JsonValue::Array(t));
            }
            rm.insert("perDay".to_string(), ji(py_round_int(gross)));
            if eaten != 0.0 {
                rm.insert("eats".to_string(), ji(py_round_int(eaten)));
            }
            rm.insert("routed".to_string(), ji(py_round_int(routed)));
            rm.insert("importPerDay".to_string(), ji(py_round_int(import_avg)));
            rm.insert("covered".to_string(), jb(covered));
            rm.insert("basis".to_string(), js("sales"));
            rm.insert(
                "peakDay".to_string(),
                peak_day.map(js).unwrap_or(JsonValue::Null),
            );
            rm.insert(
                "peakPerDay".to_string(),
                ji(py_round_int(onward * factor + eaten)),
            );
            rm.insert("cover".to_string(), jf(py_round(cover, 1)));
            rm.insert("stockCover".to_string(), jf(py_round(stock_cover, 1)));
            rm.insert(
                "daysOnHand".to_string(),
                jf(py_round((units as f64) / gross, 1)),
            );
            rm.insert(
                "runsOut".to_string(),
                runs_out
                    .map(|r| js(WEEKDAYS[r.rem_euclid(7) as usize]))
                    .unwrap_or(JsonValue::Null),
            );
            rm.insert("weekly".to_string(), ji(supply.weekly));
            rm.insert("lastWeek".to_string(), ji(supply.last_week));
            for (k, v) in import_setting(supply) {
                rm.insert(k, v);
            }
            rm.insert("weekNeed".to_string(), ji(py_round_int(week_need)));
            rm.insert("dueNeed".to_string(), ji(py_round_int(due_need)));
            rm.insert("rounds".to_string(), jb(rounds));
            rm.insert("orderFit".to_string(), js(order_fit));
            rm.insert("coverFit".to_string(), js(cover_fit));
            rm.insert(
                "due".to_string(),
                due.map(|d| jf(py_round(d, 2))).unwrap_or(JsonValue::Null),
            );
            rm.insert("shortBy".to_string(), jf(py_round(short_by, 2)));
            rm.insert(
                "catchUp".to_string(),
                catch_up.map(ji).unwrap_or(JsonValue::Null),
            );
            rm.insert("coverageUntil".to_string(), ji(until));
            rm.insert(
                "carry".to_string(),
                carry.map(ji).unwrap_or(JsonValue::Null),
            );
            rm.insert("paused".to_string(), jb(!supply.active));
            rm.insert("arrives".to_string(), ji(supply.arrives));
            rm.insert("from".to_string(), js(supply.from.clone()));
            rm.insert("level".to_string(), js(level));
            rm.insert(
                "reason".to_string(),
                reason.map(js).unwrap_or(JsonValue::Null),
            );
            rows.push(JsonValue::Object(rm));
        }
    }

    rows.sort_by(|a, b| json_f64(a.get("stockCover")).total_cmp(&json_f64(b.get("stockCover"))));
    (rows, weekly_use)
}

pub fn supply_shop_rows(
    businesses: &[JsonValue],
    index: &HashMap<String, usize>,
    target_at: &HashMap<(String, String), (i64, String)>,
    wholesale: &OrderedMap<(String, String), WholesaleDeal>,
    peak_of: &dyn Fn(&JsonValue) -> (f64, Option<String>),
) -> Vec<JsonValue> {
    let mut shop_rows = Vec::new();
    for business in businesses {
        if json_str(business.get("status")) != "retail" || json_bool(business.get("closed")) {
            continue;
        }
        let bkey = json_str(business.get("key")).to_string();
        let Some(lines) = business.get("lines").and_then(|v| v.as_array()) else {
            continue;
        };
        for line in lines {
            let item = json_str(line.get("slug")).to_string();
            let rate = line_trade_rate(line);
            if rate <= 0.0 || json_bool(line.get("retired")) {
                continue;
            }
            let (target, source) = match target_at.get(&(bkey.clone(), item.clone())) {
                Some((t, src)) => (*t, Some(src.clone())),
                None => (0, None),
            };
            let (factor, peak_day) = peak_of(business);
            let peak_rate = rate * factor;
            let units = json_i64(line.get("units"));
            let pair = (bkey.clone(), item.clone());
            let (pressure, level): (Option<f64>, &str) = if target != 0 {
                let p = peak_rate / (target as f64);
                let f = fit(peak_rate, target as f64);
                let lvl = if f == "short" {
                    "critical"
                } else if f == "tight" || p >= 0.85 {
                    "warn"
                } else {
                    "ok"
                };
                (Some(p), lvl)
            } else if let Some(deal) = wholesale.get(&pair) {
                let lvl = if let Some(d) = deal.days
                    && (units as f64) < rate * d
                {
                    "critical"
                } else {
                    "ok"
                };
                (None, lvl)
            } else if units == 0 {
                continue;
            } else {
                let cover = (units as f64) / peak_rate;
                let lvl = if cover < 1.0 {
                    "critical"
                } else if cover < 2.0 {
                    "warn"
                } else {
                    "ok"
                };
                (None, lvl)
            };

            let mut rm = Map::new();
            rm.insert("s".to_string(), ji(index[&bkey] as i64));
            rm.insert("item".to_string(), js(json_str(line.get("item"))));
            rm.insert("slug".to_string(), js(item));
            rm.insert("sold".to_string(), ji(py_round_int(rate)));
            rm.insert("peakSold".to_string(), ji(py_round_int(peak_rate)));
            rm.insert(
                "peakDay".to_string(),
                peak_day.map(js).unwrap_or(JsonValue::Null),
            );
            rm.insert("target".to_string(), ji(target));
            rm.insert(
                "pressure".to_string(),
                pressure
                    .map(|p| ji(py_round_int(p * 100.0)))
                    .unwrap_or(JsonValue::Null),
            );
            rm.insert("stock".to_string(), ji(units));
            rm.insert(
                "from".to_string(),
                source
                    .as_ref()
                    .and_then(|src| index.get(src))
                    .map(|&i| ji(i as i64))
                    .unwrap_or(JsonValue::Null),
            );
            rm.insert("level".to_string(), js(level));
            if let Some(deal) = wholesale.get(&pair) {
                rm.insert("wholesale".to_string(), ji(deal.weekly));
                rm.insert(
                    "wholesaleDay".to_string(),
                    deal.day
                        .as_ref()
                        .map(|d| js(d.clone()))
                        .unwrap_or(JsonValue::Null),
                );
            }
            shop_rows.push(JsonValue::Object(rm));
        }
    }

    shop_rows.sort_by(|a, b| {
        let pa = a.get("pressure").and_then(|v| v.as_i64()).unwrap_or(999);
        let pb = b.get("pressure").and_then(|v| v.as_i64()).unwrap_or(999);
        pb.cmp(&pa)
    });
    shop_rows
}

#[allow(clippy::too_many_arguments)]
pub fn supply_graph(
    save: &Save,
    names: &Names,
    businesses: &[JsonValue],
    index: &HashMap<String, usize>,
    edges: &EdgesMap,
    target_at: &HashMap<(String, String), (i64, String)>,
    imports: &OrderedMap<(String, String), ImportSupply>,
    wholesale: &OrderedMap<(String, String), WholesaleDeal>,
    walked: &HashMap<&'static str, WalkMap>,
    weekly_use: &HashMap<(String, String), f64>,
    shop_rows: &[JsonValue],
    import_rows: &[JsonValue],
    import_rows_dem: &[JsonValue],
    factories: &JsonValue,
    facts: &JsonValue,
    day: i64,
    spent_today: f64,
    peak_of: &dyn Fn(&JsonValue) -> (f64, Option<String>),
    draw: &mut dyn FnMut(&str, &str) -> f64,
) -> JsonValue {
    let col_of = |kind: &str| -> i64 {
        match kind {
            "import" => 0,
            "factory" => 1,
            "depot" => 2,
            _ => 3,
        }
    };
    let mut nodes: OrderedMap<String, Map<String, JsonValue>> = OrderedMap::new();
    let mut links: Vec<JsonValue> = Vec::new();

    let ensure_node = |nodes: &mut OrderedMap<String, Map<String, JsonValue>>,
                       key: &str,
                       name: String,
                       kind: &str,
                       tag: &str,
                       hood: &str,
                       sub: &str| {
        if !nodes.contains_key(key) {
            let mut nm = Map::new();
            nm.insert("id".to_string(), js(key));
            nm.insert("name".to_string(), js(name));
            nm.insert("kind".to_string(), js(kind));
            nm.insert("col".to_string(), ji(col_of(kind)));
            nm.insert("tag".to_string(), js(tag));
            nm.insert("hood".to_string(), js(hood));
            nm.insert("sub".to_string(), js(sub));
            nm.insert("items".to_string(), JsonValue::Array(Vec::new()));
            nm.insert(
                "site".to_string(),
                index
                    .get(key)
                    .map(|&i| ji(i as i64))
                    .unwrap_or(JsonValue::Null),
            );
            nodes.insert(key.to_string(), nm);
        }
    };

    for business in businesses {
        let status = json_str(business.get("status"));
        if status == "vacant" {
            continue;
        }
        let kind = if status == "retail" {
            "shop"
        } else if json_str(business.get("typeSlug")).contains("factory") {
            "factory"
        } else {
            "depot"
        };
        ensure_node(
            &mut nodes,
            json_str(business.get("key")),
            json_str(business.get("name")).to_string(),
            kind,
            json_str(business.get("code")),
            json_str(business.get("neighbourhood")),
            json_str(business.get("type")),
        );
    }

    let mut expected: HashMap<(usize, (String, String)), f64> = HashMap::new();
    for (line, supply) in imports.iter() {
        let use_v = weekly_use
            .get(line)
            .copied()
            .unwrap_or(supply.arrived as f64);
        for drops in [&supply.drops_active, &supply.drops_paused] {
            let mut stock = (import_drop_f64(0.0, drops) - use_v).max(0.0);
            for drop in drops {
                let brought = import_drop_f64(stock, std::slice::from_ref(drop));
                expected.insert((drop.rank.1, line.clone()), brought);
                stock += brought;
            }
        }
    }

    for (order, partnership) in save
        .root_items("importPartnerships")
        .into_iter()
        .enumerate()
    {
        if partnership.tag != TAG_OBJ {
            continue;
        }
        let pobj = partnership.payload;
        let Some(source) = save
            .get_prop_by_name(pobj, "importAddress")
            .and_then(|v| save.address(v))
        else {
            continue;
        };
        let source_key = format!("import:{}", site_key(Some(&source)));
        let arrives = save.prop_i64(pobj, "nextDeliveryDay").unwrap_or(0);
        let active = save.prop_bool(pobj, "isActive").unwrap_or(false);
        ensure_node(
            &mut nodes,
            &source_key,
            importer_name(names, Some(&source)),
            "import",
            "",
            "",
            if active {
                "Weekly import"
            } else {
                "Import paused"
            },
        );
        let mut moved: OrderedMap<String, (f64, i64, HashSet<String>)> = OrderedMap::new();
        for product in save.prop_items(pobj, "products") {
            if product.tag != TAG_OBJ {
                continue;
            }
            let pr_obj = product.payload;
            let wh_addr = save
                .get_prop_by_name(pr_obj, "assignedWarehouse")
                .and_then(|v| save.address(v));
            let warehouse = site_key(wh_addr.as_ref());
            let amount = save.prop_i64(pr_obj, "amount").unwrap_or(0);
            if !nodes.contains_key(&warehouse) || amount == 0 {
                continue;
            }
            let item_name = save.prop_str(pr_obj, "itemName").unwrap_or("").to_string();
            let add = expected
                .get(&(order, (warehouse.clone(), item_name.clone())))
                .copied()
                .unwrap_or(amount as f64);
            let entry = moved.entry_or_insert_with(warehouse, || (0.0, 0, HashSet::new()));
            entry.0 += add;
            entry.1 += 1;
            entry.2.insert(item_name);
        }
        for (warehouse, (amount, count, slugs)) in moved {
            let mut lm = Map::new();
            lm.insert("from".to_string(), js(source_key.clone()));
            lm.insert("to".to_string(), js(warehouse));
            lm.insert("perDay".to_string(), ji(py_round_int(amount / 7.0)));
            lm.insert("items".to_string(), ji(count));
            lm.insert(
                "slugs".to_string(),
                JsonValue::Array(
                    in_order_items(slugs)
                        .into_iter()
                        .map(|s| item_to_json(&s))
                        .collect(),
                ),
            );
            lm.insert("cadence".to_string(), js("weekly"));
            lm.insert("paused".to_string(), jb(!active));
            lm.insert("arrives".to_string(), ji(arrives));
            links.push(JsonValue::Object(lm));
        }
    }

    for (source, destinations) in edges.iter() {
        if !nodes.contains_key(source) {
            continue;
        }
        let mut moved: OrderedMap<String, (f64, i64, HashSet<String>)> = OrderedMap::new();
        for (dest_key, item, _target) in destinations {
            if !nodes.contains_key(dest_key) {
                continue;
            }
            let dval = draw(dest_key, item);
            let entry = moved.entry_or_insert_with(dest_key.clone(), || (0.0, 0, HashSet::new()));
            entry.0 += dval;
            entry.1 += 1;
            entry.2.insert(item.clone());
        }
        for (dest_key, (per_day, count, slugs)) in moved {
            let mut lm = Map::new();
            lm.insert("from".to_string(), js(source.clone()));
            lm.insert("to".to_string(), js(dest_key));
            lm.insert("perDay".to_string(), ji(py_round_int(per_day)));
            lm.insert("items".to_string(), ji(count));
            lm.insert(
                "slugs".to_string(),
                JsonValue::Array(
                    in_order_items(slugs)
                        .into_iter()
                        .map(|s| item_to_json(&s))
                        .collect(),
                ),
            );
            lm.insert("cadence".to_string(), js("daily"));
            lm.insert("paused".to_string(), jb(false));
            lm.insert("arrives".to_string(), JsonValue::Null);
            links.push(JsonValue::Object(lm));
        }
    }

    let mut shop_need: HashMap<String, HashMap<String, &JsonValue>> = HashMap::new();
    for row in shop_rows {
        let s = json_i64(row.get("s")) as usize;
        let bkey = json_str(businesses[s].get("key")).to_string();
        let item = json_str(row.get("item")).to_string();
        shop_need.entry(bkey).or_default().insert(item, row);
    }
    let mut depot_need: HashMap<String, HashMap<String, &JsonValue>> = HashMap::new();
    let mut depot_need_dem: HashMap<String, HashMap<String, &JsonValue>> = HashMap::new();
    for row in import_rows {
        let s = json_i64(row.get("s")) as usize;
        let bkey = json_str(businesses[s].get("key")).to_string();
        let item = json_str(row.get("item")).to_string();
        depot_need.entry(bkey).or_default().insert(item, row);
    }
    for row in import_rows_dem {
        let s = json_i64(row.get("s")) as usize;
        let bkey = json_str(businesses[s].get("key")).to_string();
        let item = json_str(row.get("item")).to_string();
        depot_need_dem.entry(bkey).or_default().insert(item, row);
    }

    let mut feed_need: HashMap<(String, String), &JsonValue> = HashMap::new();
    let mut made_here: HashSet<(String, String)> = HashSet::new();
    if let Some(sites) = factories.get("sites").and_then(|v| v.as_array()) {
        for site in sites {
            let s = json_i64(site.get("s")) as usize;
            let key = json_str(businesses[s].get("key")).to_string();
            if let Some(lines) = site.get("lines").and_then(|v| v.as_array()) {
                for line in lines {
                    made_here.insert((key.clone(), json_str(line.get("slug")).to_string()));
                }
            }
            if let Some(needs) = site.get("needs").and_then(|v| v.as_array()) {
                for row in needs {
                    feed_need.insert((key.clone(), json_str(row.get("slug")).to_string()), row);
                }
            }
        }
    }

    for business in businesses {
        let bkey = json_str(business.get("key")).to_string();
        if !nodes.contains_key(&bkey) {
            continue;
        }
        let (factor, _) = peak_of(business);
        let mut items_out: Vec<Map<String, JsonValue>> = Vec::new();
        if let Some(lines) = business.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                if json_bool(line.get("issued")) {
                    continue;
                }
                let litem = json_str(line.get("item"));
                let lslug_raw = line.get("slug").cloned().unwrap_or(JsonValue::Null);
                let lslug_fact_key = lslug_raw
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| "null".to_string());
                let lslug = json_str(line.get("slug")).to_string();
                let lunits = json_i64(line.get("units"));
                let shop = shop_need.get(&bkey).and_then(|m| m.get(litem)).copied();
                let mut depot = depot_need
                    .get(&bkey)
                    .and_then(|m| m.get(litem))
                    .copied()
                    .cloned();
                let mut depot_dem = depot_need_dem
                    .get(&bkey)
                    .and_then(|m| m.get(litem))
                    .copied()
                    .cloned();
                let own = (bkey.clone(), lslug.clone());
                let mut feed = feed_need.get(&own).copied();
                if let Some(f) = feed {
                    let has_made_here = f
                        .get("madeAt")
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| a.iter().any(|x| x.as_i64() == Some(index[&bkey] as i64)));
                    if json_i64(f.get("target")) == 0
                        && !json_bool(f.get("directImport"))
                        && has_made_here
                    {
                        feed = None;
                    }
                }
                let ordered = imports.get(&own).map(|s| s.weekly).unwrap_or(0);
                if made_here.contains(&own) && ordered == 0 && feed.is_none() {
                    depot = None;
                    depot_dem = None;
                }
                let made = feed.is_none()
                    && shop.is_none()
                    && depot.is_none()
                    && ordered == 0
                    && made_here.contains(&own);

                let mut sized = |dep_opt: Option<&JsonValue>,
                                 mode: &'static str|
                 -> Option<Map<String, JsonValue>> {
                    let mut fit_val: Option<&'static str> = None;
                    let mut why: Option<&'static str> = None;
                    let mut backed = false;
                    let mut keeps = false;
                    let machines_v: i64 = match feed {
                        Some(f) => {
                            if mode == "cap" {
                                json_i64(f.get("perDay"))
                            } else {
                                f.get("demDay")
                                    .map(|v| json_i64(Some(v)))
                                    .unwrap_or_else(|| json_i64(f.get("perDay")))
                            }
                        }
                        None => 0,
                    };
                    let (need, provision, cycle_need, cadence): (i64, i64, i64, &'static str) =
                        if let Some(sh) = shop
                            && json_i64(sh.get("wholesale")) != 0
                            && json_i64(sh.get("target")) == 0
                        {
                            let deal = wholesale.get(&own).unwrap();
                            let sold = json_f64(sh.get("sold"));
                            let n = py_round_int(sold * deal.days.unwrap_or(0.0));
                            (n, deal.weekly, py_round_int(sold * 7.0), "weekly")
                        } else if let Some(sh) = shop {
                            let n = json_i64(sh.get("peakSold"));
                            (n, json_i64(sh.get("target")), n, "daily")
                        } else if let Some(f) = feed
                            && json_i64(f.get("target")) != 0
                            && !json_bool(f.get("directImport"))
                        {
                            let day_need = if mode == "cap" {
                                json_f64(f.get("dailyNeed"))
                            } else {
                                machines_v as f64
                            };
                            let prov = json_i64(f.get("target"));
                            fit_val = Some(if (prov as f64) < day_need * (1.0 - FEED_SLACK) {
                                "short"
                            } else {
                                "ok"
                            });
                            (machines_v, prov, machines_v, "daily")
                        } else if let Some(f) = feed
                            && json_bool(f.get("directImport"))
                        {
                            let supply = imports.get(&own);
                            let raw_due = match supply {
                                Some(sup) if sup.weekly != 0 => {
                                    ((sup.arrives - day) as f64 - spent_today).max(0.0)
                                }
                                _ => 0.0,
                            };
                            let due = if raw_due != 0.0 { raw_due } else { 7.0 };
                            let onward = match dep_opt {
                                Some(d) => json_f64(d.get("perDay")) - json_f64(d.get("eats")),
                                None => 0.0,
                            };
                            let per_day = if mode == "cap" {
                                (json_f64(f.get("depotNeed")) / 7.0)
                                    .max((machines_v as f64) + onward)
                            } else {
                                (machines_v as f64) + onward
                            };
                            let n = py_round_int(per_day * due);
                            let prov = json_i64(f.get("directWeekly"));
                            let cn = py_round_int(per_day * 7.0);
                            let ft = json_i64(f.get("target"));
                            backed = ft != 0 && (ft as f64) >= per_day * (1.0 - FEED_SLACK);
                            if json_bool(f.get("importPaused")) {
                                fit_val = Some("short");
                                why = Some("paused");
                            } else {
                                let f1 = if mode == "cap" {
                                    f.get("importFit").and_then(|v| v.as_str()).unwrap_or("ok")
                                } else {
                                    "ok"
                                };
                                let f2 = fit(cn as f64, prov as f64);
                                fit_val = Some(if fit_rank(f2) > fit_rank(f1) {
                                    f2
                                } else {
                                    match f1 {
                                        "short" => "short",
                                        "tight" => "tight",
                                        _ => "ok",
                                    }
                                });
                            }
                            (n, prov, cn, "weekly")
                        } else if feed.is_some() {
                            fit_val = Some("short");
                            why = Some("unplanned");
                            (machines_v, 0, machines_v, "daily")
                        } else if let Some(d) = dep_opt {
                            let n = if json_i64(d.get("routed")) != 0 {
                                json_i64(d.get("carry"))
                            } else {
                                json_i64(d.get("dueNeed"))
                            };
                            keeps = json_bool(d.get("smart"));
                            let cn = py_round_int(json_f64(d.get("importPerDay")) * 7.0);
                            (n, json_i64(d.get("weekly")), cn, "weekly")
                        } else if made {
                            (0, 0, 0, "made")
                        } else if ordered != 0 && made_here.contains(&own) {
                            (0, ordered, 0, "weekly")
                        } else {
                            let walk_node = walked.get(mode).and_then(|w| w.get(&own));
                            let out_v = match walk_node {
                                Some(wn) => wn.use_val,
                                None => draw(&bkey, &lslug),
                            };
                            if out_v <= 0.0 && lunits <= 0 && mode == "cap" {
                                return None;
                            }
                            let target = target_at.get(&own).map(|x| x.0).unwrap_or(0);
                            let n = py_round_int(out_v * factor);
                            (n, target, n, "daily")
                        };

                    let mut final_fit = match fit_val {
                        Some(f) => f,
                        None => match dep_opt {
                            Some(d) => match json_str(d.get("orderFit")) {
                                "short" => "short",
                                "tight" => "tight",
                                _ => "ok",
                            },
                            None => fit(cycle_need as f64, provision as f64),
                        },
                    };
                    let fact = supply_fact(facts, index[&bkey], &lslug_fact_key, mode);
                    let st_val = fact
                        .as_ref()
                        .and_then(|f| f.get("st"))
                        .cloned()
                        .unwrap_or(JsonValue::Null);
                    let dem_approx = fact
                        .as_ref()
                        .is_some_and(|f| json_bool(f.get("demandApproximate")));
                    if let Some(ref f) = fact {
                        final_fit = node_fit(json_str(f.get("st")));
                    }
                    let mut out = Map::new();
                    out.insert("st".to_string(), st_val);
                    if dem_approx {
                        out.insert("demandApproximate".to_string(), jb(true));
                    }
                    out.insert("need".to_string(), ji(need));
                    out.insert("cycleNeed".to_string(), ji(cycle_need));
                    out.insert("provision".to_string(), ji(provision));
                    out.insert("cadence".to_string(), js(cadence));
                    out.insert("keeps".to_string(), jb(keeps));
                    out.insert("why".to_string(), why.map(js).unwrap_or(JsonValue::Null));
                    out.insert("fit".to_string(), js(final_fit));
                    out.insert("short".to_string(), jb(final_fit == "short"));
                    out.insert(
                        "low".to_string(),
                        jb(cadence == "weekly" && need != 0 && lunits < need && !backed),
                    );
                    Some(out)
                };

                let Some(figures) = sized(depot.as_ref(), "cap") else {
                    continue;
                };
                if json_i64(figures.get("need")) == 0
                    && lunits == 0
                    && json_i64(figures.get("provision")) == 0
                {
                    continue;
                }
                let mut item_obj = Map::new();
                item_obj.insert("item".to_string(), js(litem));
                item_obj.insert("slug".to_string(), lslug_raw.clone());
                item_obj.insert("stock".to_string(), ji(lunits));
                item_obj.insert("made".to_string(), jb(made));
                for (k, v) in &figures {
                    item_obj.insert(k.clone(), v.clone());
                }
                if let Some(ref dep) = depot
                    && depot_dem.is_none()
                {
                    let mut synth = dep.as_object().cloned().unwrap_or_default();
                    synth.insert("dueNeed".to_string(), ji(0));
                    synth.insert("carry".to_string(), ji(0));
                    synth.insert("importPerDay".to_string(), ji(0));
                    synth.insert("perDay".to_string(), ji(0));
                    synth.insert("eats".to_string(), ji(0));
                    synth.insert("orderFit".to_string(), js("ok"));
                    depot_dem = Some(JsonValue::Object(synth));
                } else if depot.is_none() {
                    depot_dem = None;
                }
                if let Some(dem) = sized(depot_dem.as_ref(), "dem") {
                    let changed = mode_changes(&figures, &dem);
                    if !changed.is_empty() {
                        item_obj.insert("dem".to_string(), JsonValue::Object(changed));
                    }
                }
                items_out.push(item_obj);
            }
        }

        let r_fit = |f: &str| -> usize {
            match f {
                "short" => 0,
                "tight" => 1,
                _ => 2,
            }
        };
        items_out.sort_by(|a, b| {
            r_fit(json_str(a.get("fit")))
                .cmp(&r_fit(json_str(b.get("fit"))))
                .then_with(|| (!json_bool(a.get("low"))).cmp(&(!json_bool(b.get("low")))))
                .then_with(|| json_i64(b.get("need")).cmp(&json_i64(a.get("need"))))
        });
        let short_cnt = items_out
            .iter()
            .filter(|i| json_str(i.get("fit")) == "short")
            .count() as i64;
        let tight_cnt = items_out
            .iter()
            .filter(|i| json_str(i.get("fit")) == "tight")
            .count() as i64;
        let low_cnt = items_out.iter().filter(|i| json_bool(i.get("low"))).count() as i64;
        let stock_sum: i64 = items_out.iter().map(|i| json_i64(i.get("stock"))).sum();

        let entry = nodes.get_mut(&bkey).unwrap();
        entry.insert(
            "items".to_string(),
            JsonValue::Array(items_out.into_iter().map(JsonValue::Object).collect()),
        );
        entry.insert("short".to_string(), ji(short_cnt));
        entry.insert("tight".to_string(), ji(tight_cnt));
        entry.insert("low".to_string(), ji(low_cnt));
        entry.insert("stock".to_string(), ji(stock_sum));
    }

    for (_, entry) in nodes.iter_mut() {
        entry.entry("tight".to_string()).or_insert_with(|| ji(0));
        entry.entry("short".to_string()).or_insert_with(|| ji(0));
        entry.entry("low".to_string()).or_insert_with(|| ji(0));
        entry.entry("stock".to_string()).or_insert_with(|| ji(0));
    }

    let mut reached: HashSet<String> = HashSet::new();
    for l in &links {
        reached.insert(json_str(l.get("from")).to_string());
        reached.insert(json_str(l.get("to")).to_string());
    }
    let filtered_nodes: Vec<JsonValue> = nodes
        .into_iter()
        .filter(|(id, n)| {
            reached.contains(id) || (json_i64(n.get("stock")) as f64) >= GRAPH_MIN_STOCK
        })
        .map(|(_, n)| JsonValue::Object(n))
        .collect();

    let mut g = Map::new();
    g.insert("nodes".to_string(), JsonValue::Array(filtered_nodes));
    g.insert("links".to_string(), JsonValue::Array(links));
    JsonValue::Object(g)
}

pub struct IdleOutput {
    pub rows: Vec<JsonValue>,
    pub facts: IdleFactsMap,
    pub extra: HashMap<Pair, Map<String, JsonValue>>,
    pub still: HashSet<(usize, String)>,
    pub made_at: HashSet<Pair>,
}

#[allow(clippy::too_many_arguments)]
pub fn supply_idle(
    businesses: &[JsonValue],
    index: &HashMap<String, usize>,
    factories: &JsonValue,
    approximate: &HashSet<(String, String)>,
    edges: &EdgesMap,
    target_at: &HashMap<(String, String), (i64, String)>,
    wholesale: &OrderedMap<(String, String), WholesaleDeal>,
    imports: &OrderedMap<(String, String), ImportSupply>,
    held: &HashMap<String, HashMap<String, i64>>,
    sold: &HashMap<String, HashMap<String, f64>>,
    sold_week: &HashMap<String, HashMap<String, f64>>,
    log: &DeliveryLog,
    peak_of: &dyn Fn(&JsonValue) -> (f64, Option<String>),
) -> IdleOutput {
    let mut need_rows: OrderedMap<(String, String), &JsonValue> = OrderedMap::new();
    let mut made_at: HashSet<(String, String)> = HashSet::new();
    let mut unread_sites: HashSet<String> = HashSet::new();
    if let Some(sites) = factories.get("sites").and_then(|v| v.as_array()) {
        for site in sites {
            let s = json_i64(site.get("s")) as usize;
            let key = json_str(businesses[s].get("key")).to_string();
            if let Some(lines) = site.get("lines").and_then(|v| v.as_array()) {
                for line in lines {
                    made_at.insert((key.clone(), json_str(line.get("slug")).to_string()));
                }
            }
            if let Some(needs) = site.get("needs").and_then(|v| v.as_array()) {
                for row in needs {
                    need_rows.insert((key.clone(), json_str(row.get("slug")).to_string()), row);
                }
            }
            if site
                .get("unnamed")
                .and_then(|v| v.as_array())
                .is_some_and(|a| !a.is_empty())
            {
                unread_sites.insert(key);
            }
        }
    }

    let line_need = |row: &JsonValue, mode: &str| -> f64 {
        if mode == "cap" {
            json_f64(row.get("perDay"))
        } else {
            row.get("demDay")
                .map(|v| json_f64(Some(v)))
                .unwrap_or_else(|| json_f64(row.get("perDay")))
        }
    };

    let young_shop = |key: &str| -> bool {
        let b = &businesses[index[key]];
        if json_str(b.get("status")) != "retail" {
            return false;
        }
        let td = b
            .get("tradeDays")
            .and_then(|v| v.as_i64())
            .unwrap_or(MIN_TRADE_DAYS as i64);
        td < (MIN_TRADE_DAYS as i64)
    };

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum WaitState {
        None,
        Young,
        Fresh,
    }

    #[allow(clippy::too_many_arguments)]
    fn plan_draw(
        businesses: &[JsonValue],
        index: &HashMap<String, usize>,
        edges: &EdgesMap,
        sold: &HashMap<String, HashMap<String, f64>>,
        sold_week: &HashMap<String, HashMap<String, f64>>,
        need_rows: &OrderedMap<(String, String), &JsonValue>,
        key: &str,
        item: &str,
        mode: &str,
        seen: &HashSet<String>,
    ) -> (f64, WaitState) {
        let mut total = 0.0f64;
        let mut waits = WaitState::None;
        let Some(legs) = edges.get(key) else {
            return (0.0, WaitState::None);
        };
        let mut next_seen = seen.clone();
        next_seen.insert(key.to_string());
        for (dest, dest_item, _amount) in legs {
            if dest_item != item || !index.contains_key(dest) || seen.contains(dest) || dest == key
            {
                continue;
            }
            let b = &businesses[index[dest]];
            if json_str(b.get("status")) == "retail" {
                let td = b
                    .get("tradeDays")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(MIN_TRADE_DAYS as i64);
                let young = td < (MIN_TRADE_DAYS as i64);
                let src_map = if young { sold } else { sold_week };
                total += src_map
                    .get(dest)
                    .and_then(|m| m.get(item))
                    .copied()
                    .unwrap_or(0.0);
                if young && waits == WaitState::None {
                    waits = WaitState::Young;
                }
                continue;
            }
            if let Some(row) = need_rows.get(&(dest.clone(), item.to_string())) {
                let ln = if mode == "cap" {
                    json_f64(row.get("perDay"))
                } else {
                    row.get("demDay")
                        .map(|v| json_f64(Some(v)))
                        .unwrap_or_else(|| json_f64(row.get("perDay")))
                };
                total += ln;
                if json_bool(row.get("firstFill")) {
                    waits = WaitState::Fresh;
                }
            }
            let (onward, later) = plan_draw(
                businesses, index, edges, sold, sold_week, need_rows, dest, item, mode, &next_seen,
            );
            total += onward;
            waits = if waits == WaitState::Fresh || later == WaitState::Fresh {
                WaitState::Fresh
            } else if waits == WaitState::Young || later == WaitState::Young {
                WaitState::Young
            } else {
                WaitState::None
            };
        }
        (total, waits)
    }

    let mut unfed_by_item: HashMap<String, Vec<(usize, i64, f64)>> = HashMap::new();
    for business in businesses {
        let key = json_str(business.get("key")).to_string();
        if let Some(lines) = business.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                let item = json_str(line.get("slug")).to_string();
                let pair = (key.clone(), item.clone());
                if target_at.contains_key(&pair)
                    || wholesale.contains_key(&pair)
                    || json_bool(line.get("retired"))
                {
                    continue;
                }
                if json_str(business.get("status")) == "retail" {
                    let rate = sold
                        .get(&key)
                        .and_then(|m| m.get(&item))
                        .copied()
                        .unwrap_or(0.0);
                    let units = json_i64(line.get("units"));
                    if rate > 0.0 && units != 0 {
                        unfed_by_item.entry(item).or_default().push((
                            index[&key],
                            py_round_int(rate),
                            py_round((units as f64) / rate, 1),
                        ));
                    }
                }
            }
        }
    }
    for ((key, item), row) in need_rows.iter() {
        let pair = (key.clone(), item.clone());
        let has_made_here = row
            .get("madeAt")
            .and_then(|v| v.as_array())
            .is_some_and(|a| a.iter().any(|x| x.as_i64() == Some(index[key] as i64)));
        let pd = json_f64(row.get("perDay"));
        if json_i64(row.get("target")) != 0
            || imports.contains_key(&pair)
            || has_made_here
            || wholesale.contains_key(&pair)
            || pd == 0.0
        {
            continue;
        }
        let units = held
            .get(key)
            .and_then(|m| m.get(item))
            .copied()
            .unwrap_or(0);
        unfed_by_item.entry(item.clone()).or_default().push((
            index[key],
            py_round_int(pd),
            py_round((units as f64) / pd, 1),
        ));
    }
    for (key, outs) in edges.iter() {
        if !index.contains_key(key)
            || unread_sites.contains(key)
            || matches!(
                json_str(businesses[index[key]].get("status")),
                "vacant" | "retail"
            )
        {
            continue;
        }
        let items_set: HashSet<String> = outs.iter().map(|(_, i, _)| i.clone()).collect();
        for item in in_order_str(items_set) {
            let pair = (key.clone(), item.clone());
            if target_at.contains_key(&pair)
                || imports.contains_key(&pair)
                || made_at.contains(&pair)
                || wholesale.contains_key(&pair)
            {
                continue;
            }
            let (per_day, _) = plan_draw(
                businesses,
                index,
                edges,
                sold,
                sold_week,
                &need_rows,
                key,
                &item,
                "cap",
                &HashSet::new(),
            );
            if per_day <= 0.0 {
                continue;
            }
            let units = held
                .get(key)
                .and_then(|m| m.get(&item))
                .copied()
                .unwrap_or(0);
            unfed_by_item.entry(item).or_default().push((
                index[key],
                py_round_int(per_day),
                py_round((units as f64) / per_day, 1),
            ));
        }
    }

    type ModeEntryMap = HashMap<&'static str, Map<String, JsonValue>>;
    let mut idle_by: OrderedMap<Pair, ModeEntryMap> = OrderedMap::new();

    for business in businesses {
        let status = json_str(business.get("status"));
        if status == "vacant" {
            continue;
        }
        let key = json_str(business.get("key")).to_string();
        let (factor, _) = peak_of(business);
        let Some(lines) = business.get("lines").and_then(|v| v.as_array()) else {
            continue;
        };
        for line in lines {
            let item = json_str(line.get("slug")).to_string();
            let units = json_i64(line.get("units"));
            let pair = (key.clone(), item.clone());
            if units < IDLE_UNITS
                || json_bool(line.get("retired"))
                || (made_at.contains(&pair) && !need_rows.contains_key(&pair))
            {
                continue;
            }
            let (target, source) = match target_at.get(&pair) {
                Some((t, src)) => (*t, Some(src.clone())),
                None => (0, None),
            };
            let supply = imports.get(&pair);

            for mode in SIZING_MODES {
                if mode == "dem" && approximate.contains(&pair) {
                    continue;
                }
                let row = need_rows.get(&pair).copied();
                let (per_day, busiest) = if status == "retail" {
                    if young_shop(&key) {
                        continue;
                    }
                    let pd = sold_week
                        .get(&key)
                        .and_then(|m| m.get(&item))
                        .copied()
                        .unwrap_or(0.0);
                    let busy = sold
                        .get(&key)
                        .and_then(|m| m.get(&item))
                        .copied()
                        .unwrap_or(0.0)
                        * factor;
                    (pd, busy)
                } else if let Some(r) = row {
                    if json_bool(r.get("firstFill")) {
                        continue;
                    }
                    let mut pd = line_need(r, mode);
                    let (onward, _) = plan_draw(
                        businesses,
                        index,
                        edges,
                        sold,
                        sold_week,
                        &need_rows,
                        &key,
                        &item,
                        mode,
                        &HashSet::new(),
                    );
                    pd += onward;
                    (pd, pd)
                } else if unread_sites.contains(&key)
                    && !edges
                        .get(&key)
                        .is_some_and(|legs| legs.iter().any(|(_, i, _)| i == &item))
                {
                    let pd = log.received_per_day(&key, &item).unwrap_or(0.0);
                    (pd, pd)
                } else {
                    let (mut pd, waits) = plan_draw(
                        businesses,
                        index,
                        edges,
                        sold,
                        sold_week,
                        &need_rows,
                        &key,
                        &item,
                        mode,
                        &HashSet::new(),
                    );
                    pd += sold_week
                        .get(&key)
                        .and_then(|m| m.get(&item))
                        .copied()
                        .unwrap_or(0.0);
                    if waits == WaitState::Fresh {
                        continue;
                    }
                    if pd == 0.0 {
                        if waits != WaitState::None {
                            continue;
                        }
                        pd = log.shipped_per_day(&key, &item, edges).unwrap_or(0.0);
                    }
                    (pd, pd)
                };

                let mut entry = Map::new();
                entry.insert("target".to_string(), ji(target));
                entry.insert("perWeek".to_string(), ji(py_round_int(per_day * 7.0)));
                if per_day <= 0.0 {
                    if units < DEAD_UNITS {
                        continue;
                    }
                    let unfed: Vec<JsonValue> = unfed_by_item
                        .get(&item)
                        .map(|list| {
                            list.iter()
                                .filter(|u| u.0 != index[&key])
                                .map(|&(s, r, d)| {
                                    JsonValue::Array(vec![ji(s as i64), ji(r), jf(d)])
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    entry.insert("weeks".to_string(), JsonValue::Null);
                    entry.insert("dead".to_string(), jb(true));
                    entry.insert("level".to_string(), js("warn"));
                    entry.insert(
                        "why".to_string(),
                        js(if !unfed.is_empty() {
                            "notRouted"
                        } else {
                            "notMoving"
                        }),
                    );
                    if !unfed.is_empty() {
                        entry.insert("unfed".to_string(), JsonValue::Array(unfed));
                    } else if target != 0
                        && let Some(ref src) = source
                        && let Some(&src_idx) = index.get(src)
                        && !need_rows.contains_key(&pair)
                        && !edges
                            .get(&key)
                            .is_some_and(|legs| legs.iter().any(|(_, i, _)| i == &item))
                    {
                        entry.insert("routedFrom".to_string(), ji(src_idx as i64));
                    }
                } else {
                    let weeks = (units as f64) / (per_day * 7.0);
                    if weeks < IDLE_WEEKS {
                        continue;
                    }
                    entry.insert("weeks".to_string(), jf(py_round(weeks, 1)));
                    entry.insert("dead".to_string(), jb(false));
                    entry.insert(
                        "level".to_string(),
                        js(if weeks >= IDLE_WEEKS * 2.0 {
                            "warn"
                        } else {
                            "info"
                        }),
                    );
                    let brings = match supply {
                        Some(sup) if sup.smart => sup.target.unwrap_or(0),
                        Some(sup) => sup.weekly,
                        None => 0,
                    };
                    if brings != 0 && (brings as f64) >= IDLE_WEEKS * per_day * 7.0 {
                        entry.insert("why".to_string(), js("importHigh"));
                        entry.insert("importLevel".to_string(), ji(brings));
                        entry.insert("smart".to_string(), jb(supply.is_some_and(|s| s.smart)));
                    } else if target != 0
                        && ((target as f64) >= IDLE_WEEKS * 7.0 * busiest
                            || (status == "retail" && target >= units))
                    {
                        entry.insert("why".to_string(), js("targetHigh"));
                    } else {
                        entry.insert("why".to_string(), js("overstock"));
                    }
                }
                idle_by
                    .entry_or_insert_with(pair.clone(), HashMap::new)
                    .insert(mode, entry);
            }
        }
    }

    let mut idle_rows: Vec<JsonValue> = Vec::new();
    let mut still: HashSet<(usize, String)> = HashSet::new();
    let mut idle_facts: IdleFactsMap = HashMap::new();
    let mut extra: HashMap<(String, String), Map<String, JsonValue>> = HashMap::new();
    let mut via: HashMap<(usize, String), (i64, usize)> = HashMap::new();

    for ((key, item), by_mode) in idle_by.iter() {
        let s_idx = index[key];
        let line = businesses[s_idx]
            .get("lines")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.iter().find(|l| json_str(l.get("slug")) == item))
            .unwrap();
        let base = by_mode.get("cap").unwrap_or_else(|| &by_mode["dem"]);
        let units = json_i64(line.get("units"));
        let price_val = line.get("price").cloned().unwrap_or(ji(0));
        let price_f = json_f64(Some(&price_val));
        let mut row = Map::new();
        row.insert("s".to_string(), ji(s_idx as i64));
        row.insert("item".to_string(), js(json_str(line.get("item"))));
        row.insert("slug".to_string(), js(item.clone()));
        row.insert("stock".to_string(), ji(units));
        row.insert("price".to_string(), price_val);
        row.insert("value".to_string(), jf(money((units as f64) * price_f)));
        for (k, v) in base {
            row.insert(k.clone(), v.clone());
        }
        let modes: Vec<JsonValue> = SIZING_MODES
            .iter()
            .filter(|m| by_mode.contains_key(*m))
            .map(|&m| js(m))
            .collect();
        row.insert("modes".to_string(), JsonValue::Array(modes));
        if let Some(dem) = by_mode.get("dem")
            && by_mode.contains_key("cap")
        {
            let changed = mode_changes(base, dem);
            if !changed.is_empty() {
                row.insert("dem".to_string(), JsonValue::Object(changed));
            }
        }
        idle_rows.push(JsonValue::Object(row));

        if by_mode.get("cap").is_some_and(|c| json_bool(c.get("dead"))) {
            still.insert((s_idx, item.clone()));
        }
        let fm = idle_facts.entry((key.clone(), item.clone())).or_default();
        for (&mode, entry) in by_mode {
            fm.insert(
                mode,
                (
                    json_str(entry.get("why")).to_string(),
                    json_str(entry.get("level")).to_string(),
                ),
            );
        }
        if let Some(unfed) = base.get("unfed").and_then(|v| v.as_array())
            && !unfed.is_empty()
        {
            extra
                .entry((key.clone(), item.clone()))
                .or_default()
                .insert("unfed".to_string(), JsonValue::Array(unfed.clone()));
            let u_here = held[key][item];
            for entry in unfed {
                if let Some(target_s) = entry
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_i64())
                {
                    let k = (target_s as usize, item.clone());
                    let replace = match via.get(&k) {
                        None => true,
                        Some(&(best_u, _)) => u_here > best_u,
                    };
                    if replace {
                        via.insert(k, (u_here, s_idx));
                    }
                }
            }
        }
    }

    for ((s, item), (_units, depot)) in via {
        let bkey = json_str(businesses[s].get("key")).to_string();
        extra
            .entry((bkey, item))
            .or_default()
            .insert("via".to_string(), ji(depot as i64));
    }

    idle_rows.sort_by(|a, b| {
        let wa = a.get("weeks").and_then(|v| v.as_f64()).unwrap_or(999.0);
        let wb = b.get("weeks").and_then(|v| v.as_f64()).unwrap_or(999.0);
        (-wa)
            .total_cmp(&(-wb))
            .then_with(|| json_i64(a.get("s")).cmp(&json_i64(b.get("s"))))
            .then_with(|| json_str(a.get("slug")).cmp(json_str(b.get("slug"))))
    });

    IdleOutput {
        rows: idle_rows,
        facts: idle_facts,
        extra,
        still,
        made_at,
    }
}

struct PersonInfo {
    name: String,
    skills: HashMap<String, f64>,
    top: Option<String>,
    gone: bool,
}

fn read_character_skills(
    save: &Save,
    emp_obj: u32,
) -> (Option<String>, Vec<(Option<String>, f64)>) {
    let source = save.prop_obj(emp_obj, "characterData").unwrap_or(emp_obj);
    let name = save.prop_str(source, "name").map(str::to_string);
    let mut skills = Vec::new();
    for sk in save.prop_items(source, "skills") {
        if sk.tag == TAG_OBJ {
            let sname = save.prop_str(sk.payload, "name").map(str::to_string);
            let slevel = save.prop_f64(sk.payload, "value").unwrap_or(0.0);
            skills.push((sname, slevel));
        }
    }
    (name, skills)
}

pub fn supply_roles(
    save: &Save,
    names: &Names,
    businesses: &[JsonValue],
    factories: Option<&JsonValue>,
) -> JsonValue {
    let index: HashMap<String, usize> = businesses
        .iter()
        .enumerate()
        .filter_map(|(s, b)| Some((b.get("key")?.as_str()?.to_string(), s)))
        .collect();

    let mut people: OrderedMap<String, PersonInfo> = OrderedMap::new();
    for e in save.root_items("EmployeeInstances") {
        if e.tag != TAG_OBJ {
            continue;
        }
        let eobj = e.payload;
        let Some(eid) = save.prop_str(eobj, "id") else {
            continue;
        };
        let (name_opt, skills_vec) = read_character_skills(save, eobj);
        let mut skills_map: HashMap<String, f64> = HashMap::new();
        let mut best_skill: Option<String> = None;
        let mut best_lvl = f64::NEG_INFINITY;
        for (sname, lvl) in skills_vec {
            if let Some(ref sn) = sname {
                skills_map.insert(sn.clone(), lvl);
            }
            if lvl > best_lvl {
                best_lvl = lvl;
                best_skill = sname;
            }
        }
        let gone = save.prop_bool(eobj, "isBeingReplaced").unwrap_or(false)
            || save.prop_bool(eobj, "isReplaced").unwrap_or(false);
        people.insert(
            eid.to_string(),
            PersonInfo {
                name: name_opt.unwrap_or_else(|| "?".to_string()),
                skills: skills_map,
                top: best_skill,
                gone,
            },
        );
    }

    let person = |pid: Option<&str>,
                  skill: &str,
                  replaced_counts: bool|
     -> (Option<String>, Option<String>, Option<i64>) {
        let Some(id) = pid else {
            return (None, None, None);
        };
        let Some(p) = people.get(id) else {
            return (None, None, None);
        };
        if replaced_counts && p.gone {
            return (None, None, None);
        }
        let lvl = p.skills.get(skill).map(|&v| py_round_int(v));
        (Some(p.name.clone()), Some(id.to_string()), lvl)
    };

    let mut regs: HashMap<String, u32> = HashMap::new();
    for reg in save.root_items("BuildingRegistrations") {
        if reg.tag == TAG_OBJ
            && save
                .prop_bool(reg.payload, "RentedByPlayer")
                .unwrap_or(false)
        {
            let addr = address_of(save, reg.payload);
            regs.insert(site_key(addr.as_ref()), reg.payload);
        }
    }
    let mut instances: HashMap<String, u32> = HashMap::new();
    for v in save.root_items("VehicleInstances") {
        if v.tag == TAG_OBJ
            && let Some(vid) = save.prop_str(v.payload, "id")
        {
            instances.insert(vid.to_string(), v.payload);
        }
    }

    let vehicles_at = |key: &str| -> (Vec<JsonValue>, i64) {
        let mut out = Vec::new();
        let mut sum_reach = 0i64;
        let Some(&robj) = regs.get(key) else {
            return (out, 0);
        };
        for slot in save.prop_items(robj, "vehicleSlots") {
            if slot.tag != TAG_OBJ {
                continue;
            }
            let sobj = slot.payload;
            let Some(vid) = save
                .prop_str(sobj, "vehicleInstanceId")
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(&vobj) = instances.get(vid) else {
                continue;
            };
            let kind = save.prop_str(vobj, "vehicleTypeName");
            let did = save.prop_str(sobj, "employeeDriverId");
            let driver = did.and_then(|d| people.get(d));
            let reach = if driver.is_some() {
                kind.map(vehicle_destinations).unwrap_or(0)
            } else {
                0
            };
            sum_reach += reach;
            let mut vm = Map::new();
            vm.insert("type".to_string(), kind.map(js).unwrap_or(JsonValue::Null));
            vm.insert(
                "name".to_string(),
                js(match kind {
                    Some(k) if !k.is_empty() => names.label(Some(k), "-"),
                    _ => "?".to_string(),
                }),
            );
            vm.insert(
                "driver".to_string(),
                driver
                    .map(|d| js(d.name.clone()))
                    .unwrap_or(JsonValue::Null),
            );
            vm.insert("reach".to_string(), ji(reach));
            out.push(JsonValue::Object(vm));
        }
        (out, sum_reach)
    };

    let kind_of = |addr: Option<&(String, i64)>, key: &str| -> &'static str {
        if street_food::is_commissary(addr.map(|(s, n)| (s.as_str(), *n))) {
            return "commissary";
        }
        if let Some(&s) = index.get(key) {
            return match businesses[s].get("typeSlug").and_then(|v| v.as_str()) {
                Some("ba:businesstype_warehouse") => "wh",
                Some("ba:businesstype_factory") => "fac",
                _ => "shop",
            };
        }
        if addr.is_some_and(|(st, _)| st == PIER_STREET) {
            "pier"
        } else {
            "other"
        }
    };

    let mut managers: Vec<JsonValue> = Vec::new();
    let mut planned: HashSet<String> = HashSet::new();
    let mut sources: HashSet<String> = HashSet::new();

    for plan in save.root_items("logisticsManagerPlans") {
        if plan.tag != TAG_OBJ {
            continue;
        }
        let pobj = plan.payload;
        let (who, pid, skill) = person(
            save.prop_str(pobj, "assignedEmployeeId"),
            LOGISTICS_SKILL,
            false,
        );
        if let Some(ref id) = pid {
            planned.insert(id.clone());
        }
        let src = save
            .get_prop_by_name(pobj, "targetAddress")
            .and_then(|v| save.address(v));
        let dest_items = save.prop_items(pobj, "destinations");
        if src.is_none() && dest_items.is_empty() {
            if let Some(id) = pid {
                let mut mm = Map::new();
                mm.insert("plan".to_string(), prop_json_or_null(save, pobj, "id"));
                mm.insert("who".to_string(), who.map(js).unwrap_or(JsonValue::Null));
                mm.insert("id".to_string(), js(id));
                mm.insert(
                    "skill".to_string(),
                    skill.map(ji).unwrap_or(JsonValue::Null),
                );
                mm.insert("idle".to_string(), jb(true));
                managers.push(JsonValue::Object(mm));
            }
            continue;
        }
        let key = site_key(src.as_ref());
        sources.insert(key.clone());
        let mut dests = Vec::new();
        for dest in dest_items {
            if dest.tag != TAG_OBJ {
                continue;
            }
            let dobj = dest.payload;
            let where_addr = save
                .get_prop_by_name(dobj, "deliveryTargetAddress")
                .and_then(|v| save.address(v));
            let dkey = site_key(where_addr.as_ref());
            let kind = kind_of(where_addr.as_ref(), &dkey);
            let name_val = if kind == "pier" {
                js(importer_name(names, where_addr.as_ref()))
            } else if kind == "commissary" {
                let ident = where_addr
                    .as_ref()
                    .and_then(|(s, n)| street_food::commissary_name(save, (s.as_str(), *n)));
                match ident {
                    Some(id) if !id.is_empty() => msg_s(
                        "sb.roles.commissary.name",
                        "Commissary: {name}",
                        vec![("name", MsgVal::Str(id))],
                    ),
                    _ => msg_s(
                        "sb.roles.commissary.unknown",
                        "Street Food commissary",
                        vec![],
                    ),
                }
            } else if let Some(&si) = index.get(&dkey) {
                js(json_str(businesses[si].get("name")))
            } else {
                js(names.addr(where_addr.as_ref().map(|(s, n)| (s.as_str(), *n))))
            };
            let mut targets_arr = Vec::new();
            for t in save.prop_items(dobj, "stockTargets") {
                if t.tag != TAG_OBJ {
                    continue;
                }
                let tobj = t.payload;
                let iname = save.prop_str(tobj, "itemName");
                let mut tm = Map::new();
                tm.insert("slug".to_string(), iname.map(js).unwrap_or(JsonValue::Null));
                tm.insert("item".to_string(), js(names.label(iname, "-")));
                tm.insert(
                    "amount".to_string(),
                    ji(save.prop_i64(tobj, "targetAmount").unwrap_or(0)),
                );
                targets_arr.push(JsonValue::Object(tm));
            }
            let mut row = Map::new();
            row.insert(
                "s".to_string(),
                index
                    .get(&dkey)
                    .map(|&i| ji(i as i64))
                    .unwrap_or(JsonValue::Null),
            );
            row.insert("key".to_string(), js(dkey));
            row.insert("kind".to_string(), js(kind));
            row.insert("name".to_string(), name_val);
            row.insert("targets".to_string(), JsonValue::Array(targets_arr));
            if kind == "pier" {
                row.insert(
                    "pier".to_string(),
                    js(names.addr(where_addr.as_ref().map(|(s, n)| (s.as_str(), *n)))),
                );
            }
            dests.push(JsonValue::Object(row));
        }
        let (vehicles, sum_reach) = vehicles_at(&key);
        let mut mm = Map::new();
        mm.insert("plan".to_string(), prop_json_or_null(save, pobj, "id"));
        mm.insert("who".to_string(), who.map(js).unwrap_or(JsonValue::Null));
        mm.insert("id".to_string(), pid.map(js).unwrap_or(JsonValue::Null));
        mm.insert(
            "skill".to_string(),
            skill.map(ji).unwrap_or(JsonValue::Null),
        );
        mm.insert(
            "s".to_string(),
            index
                .get(&key)
                .map(|&i| ji(i as i64))
                .unwrap_or(JsonValue::Null),
        );
        mm.insert("key".to_string(), js(key));
        mm.insert(
            "where".to_string(),
            src.as_ref()
                .map(|(s, n)| js(names.addr(Some((s.as_str(), *n)))))
                .unwrap_or(JsonValue::Null),
        );
        mm.insert(
            "factory".to_string(),
            jb(save.prop_bool(pobj, "isFactory").unwrap_or(false)),
        );
        mm.insert("vehicles".to_string(), JsonValue::Array(vehicles));
        mm.insert("reach".to_string(), ji(2 * sum_reach));
        mm.insert("dests".to_string(), JsonValue::Array(dests));
        managers.push(JsonValue::Object(mm));
    }

    let mut held_sites: HashMap<String, HashSet<usize>> = HashMap::new();
    for (s, b) in businesses.iter().enumerate() {
        if let Some(lines) = b.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                let slug = json_str(line.get("slug"));
                if !slug.is_empty() {
                    held_sites.entry(slug.to_string()).or_default().insert(s);
                }
            }
        }
    }
    let mut makes_sites: HashMap<usize, HashSet<String>> = HashMap::new();
    if let Some(sites) = factories
        .and_then(|f| f.get("sites"))
        .and_then(|v| v.as_array())
    {
        for site in sites {
            let Some(s) = site.get("s").and_then(|v| v.as_i64()) else {
                continue;
            };
            if let Some(lines) = site.get("lines").and_then(|v| v.as_array()) {
                for line in lines {
                    let slug = json_str(line.get("slug"));
                    if !slug.is_empty() {
                        makes_sites
                            .entry(s as usize)
                            .or_default()
                            .insert(slug.to_string());
                    }
                }
            }
        }
    }
    for (s, b) in businesses.iter().enumerate() {
        let bkey = json_str(b.get("key"));
        if sources.contains(bkey) {
            continue;
        }
        let tslug = b.get("typeSlug").and_then(|v| v.as_str());
        if tslug == Some("ba:businesstype_factory") {
            let wanted: Vec<String> = in_order_str(
                makes_sites
                    .get(&s)
                    .map(|set| set.iter().cloned().collect::<Vec<_>>())
                    .unwrap_or_default(),
            )
            .into_iter()
            .filter(|slug| {
                held_sites
                    .get(slug)
                    .is_some_and(|set| set.iter().any(|&other| other != s))
            })
            .collect();
            if !wanted.is_empty() {
                let mut mm = Map::new();
                mm.insert("who".to_string(), JsonValue::Null);
                mm.insert("id".to_string(), JsonValue::Null);
                mm.insert("skill".to_string(), JsonValue::Null);
                mm.insert("s".to_string(), ji(s as i64));
                mm.insert("key".to_string(), js(bkey));
                mm.insert("factory".to_string(), jb(true));
                mm.insert("gap".to_string(), js("factory"));
                mm.insert(
                    "needed".to_string(),
                    JsonValue::Array(wanted.into_iter().map(js).collect()),
                );
                managers.push(JsonValue::Object(mm));
            }
        } else if tslug == Some("ba:businesstype_warehouse") {
            let units: i64 = b
                .get("lines")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().map(|l| json_i64(l.get("units"))).sum())
                .unwrap_or(0);
            if units > 0 {
                let mut mm = Map::new();
                mm.insert("who".to_string(), JsonValue::Null);
                mm.insert("id".to_string(), JsonValue::Null);
                mm.insert("skill".to_string(), JsonValue::Null);
                mm.insert("s".to_string(), ji(s as i64));
                mm.insert("key".to_string(), js(bkey));
                mm.insert("factory".to_string(), jb(false));
                mm.insert("gap".to_string(), js("warehouse"));
                mm.insert("holds".to_string(), ji(units));
                managers.push(JsonValue::Object(mm));
            }
        }
    }

    let mut agents: Vec<JsonValue> = Vec::new();
    let mut contracted: HashSet<String> = HashSet::new();
    for partnership in save.root_items("importPartnerships") {
        if partnership.tag != TAG_OBJ {
            continue;
        }
        let pobj = partnership.payload;
        let (who, pid, skill) = person(
            save.prop_str(pobj, "employeeInstanceId"),
            PURCHASING_SKILL,
            true,
        );
        if let Some(ref id) = pid {
            contracted.insert(id.clone());
        }
        let pier = save
            .get_prop_by_name(pobj, "importAddress")
            .and_then(|v| save.address(v));
        let mut products = Vec::new();
        for product in save.prop_items(pobj, "products") {
            if product.tag != TAG_OBJ {
                continue;
            }
            let pr_obj = product.payload;
            let where_addr = save
                .get_prop_by_name(pr_obj, "assignedWarehouse")
                .and_then(|v| save.address(v));
            let wkey = site_key(where_addr.as_ref());
            let iname = save.prop_str(pr_obj, "itemName");
            let mut pm = Map::new();
            pm.insert("slug".to_string(), iname.map(js).unwrap_or(JsonValue::Null));
            pm.insert("item".to_string(), js(names.label(iname, "-")));
            pm.insert(
                "s".to_string(),
                if !wkey.is_empty() {
                    index
                        .get(&wkey)
                        .map(|&i| ji(i as i64))
                        .unwrap_or(JsonValue::Null)
                } else {
                    JsonValue::Null
                },
            );
            pm.insert(
                "key".to_string(),
                if !wkey.is_empty() {
                    js(wkey.clone())
                } else {
                    JsonValue::Null
                },
            );
            pm.insert(
                "where".to_string(),
                if !wkey.is_empty() {
                    js(names.addr(where_addr.as_ref().map(|(s, n)| (s.as_str(), *n))))
                } else {
                    JsonValue::Null
                },
            );
            pm.insert(
                "amount".to_string(),
                ji(save.prop_i64(pr_obj, "amount").unwrap_or(0)),
            );
            pm.insert(
                "last".to_string(),
                ji(save.prop_i64(pr_obj, "amountOrderedLastWeek").unwrap_or(0)),
            );
            products.push(JsonValue::Object(pm));
        }
        let due = prop_strict_int(save, pobj, "nextDeliveryDay");
        let mut am = Map::new();
        am.insert("contract".to_string(), prop_json_or_null(save, pobj, "id"));
        am.insert("who".to_string(), who.map(js).unwrap_or(JsonValue::Null));
        am.insert("id".to_string(), pid.map(js).unwrap_or(JsonValue::Null));
        am.insert(
            "skill".to_string(),
            skill.map(ji).unwrap_or(JsonValue::Null),
        );
        am.insert(
            "importer".to_string(),
            js(importer_name(names, pier.as_ref())),
        );
        am.insert(
            "importerKey".to_string(),
            importer_key(pier.as_ref())
                .map(js)
                .unwrap_or(JsonValue::Null),
        );
        am.insert(
            "pier".to_string(),
            js(names.addr(pier.as_ref().map(|(s, n)| (s.as_str(), *n)))),
        );
        am.insert("pierKey".to_string(), js(site_key(pier.as_ref())));
        am.insert(
            "smart".to_string(),
            jb(save.prop_bool(pobj, "isTarget").unwrap_or(false)),
        );
        am.insert(
            "repeating".to_string(),
            jb(save.prop_bool(pobj, "isRepeatingOrder").unwrap_or(false)),
        );
        am.insert(
            "urgent".to_string(),
            jb(save.prop_bool(pobj, "isUrgentOrder").unwrap_or(false)),
        );
        am.insert(
            "active".to_string(),
            jb(save.prop_bool(pobj, "isActive").unwrap_or(false)),
        );
        am.insert("next".to_string(), due.map(ji).unwrap_or(JsonValue::Null));
        am.insert("products".to_string(), JsonValue::Array(products));
        agents.push(JsonValue::Object(am));
    }

    for (pid, p) in people.iter() {
        if p.gone {
            continue;
        }
        if p.top.as_deref() == Some(LOGISTICS_SKILL) && !planned.contains(pid) {
            let mut mm = Map::new();
            mm.insert("who".to_string(), js(p.name.clone()));
            mm.insert("id".to_string(), js(pid.clone()));
            mm.insert(
                "skill".to_string(),
                ji(py_round_int(
                    p.skills.get(LOGISTICS_SKILL).copied().unwrap_or(0.0),
                )),
            );
            mm.insert("idle".to_string(), jb(true));
            managers.push(JsonValue::Object(mm));
        }
        if p.top.as_deref() == Some(PURCHASING_SKILL) && !contracted.contains(pid) {
            let mut am = Map::new();
            am.insert("who".to_string(), js(p.name.clone()));
            am.insert("id".to_string(), js(pid.clone()));
            am.insert(
                "skill".to_string(),
                ji(py_round_int(
                    p.skills.get(PURCHASING_SKILL).copied().unwrap_or(0.0),
                )),
            );
            am.insert("idle".to_string(), jb(true));
            agents.push(JsonValue::Object(am));
        }
    }

    let mut out = Map::new();
    out.insert("managers".to_string(), JsonValue::Array(managers));
    out.insert("agents".to_string(), JsonValue::Array(agents));
    JsonValue::Object(out)
}
