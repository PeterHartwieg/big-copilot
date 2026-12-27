use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::save::names::Names;

use super::super::util::{
    LASTS_CAP, LASTS_WEEK, LINE_STARVED, MIN_TRADE_DAYS, SIZING_MODES, SUPPLY_MARGIN, jb, jf, ji,
    js, py_round, py_round_int,
};
use super::common::{
    IdleFactsMap, NULL_ITEM, OrderedMap, below, ceil_ten, in_order_opt_pairs, in_order_str,
    is_null_item, is_set_word, json_bool, json_f64, json_i64, json_str, line_trade_rate,
    mode_changes, week_sold,
};
use super::flow::{EdgesMap, WalkMap, WalkNode};
use super::imports::{WholesaleDeal, raise_import_json};

#[derive(Clone, Debug, Default)]
pub struct StatusPred {
    pub made: bool,
    pub paused: bool,
    pub cover: f64,
    pub noplan: Option<String>,
    pub noplan_lvl: Option<String>,
    pub young: Option<String>,
    pub short: Vec<String>,
    pub short_lvl: Option<String>,
    pub stalled: Option<String>,
    pub idle: Option<String>,
    pub idle_lvl: Option<String>,
    pub tight: Option<String>,
    pub covered: Option<String>,
}

pub fn supply_status(p: &StatusPred) -> (&'static str, Option<String>, String) {
    if p.made {
        return ("made", None, "ok".to_string());
    }
    if p.paused {
        return (
            "paused",
            Some("order".to_string()),
            if p.cover >= 7.0 { "warn" } else { "critical" }.to_string(),
        );
    }
    if let Some(ref np) = p.noplan {
        return (
            "noplan",
            Some(np.clone()),
            p.noplan_lvl
                .clone()
                .unwrap_or_else(|| "critical".to_string()),
        );
    }
    if let Some(ref y) = p.young {
        return ("new", Some(y.clone()), "info".to_string());
    }
    if !p.short.is_empty() {
        return (
            "short",
            Some(p.short[0].clone()),
            p.short_lvl
                .clone()
                .unwrap_or_else(|| "critical".to_string()),
        );
    }
    if let Some(ref st) = p.stalled {
        return (
            "stalled",
            Some(st.clone()),
            if st == "waiting" { "info" } else { "warn" }.to_string(),
        );
    }
    if let Some(ref idl) = p.idle {
        return (
            "idle",
            Some(idl.clone()),
            p.idle_lvl.clone().unwrap_or_else(|| "info".to_string()),
        );
    }
    if let Some(ref tg) = p.tight {
        return ("tight", Some(tg.clone()), "warn".to_string());
    }
    ("covered", p.covered.clone(), "ok".to_string())
}

pub fn supply_fact(facts: &JsonValue, s: usize, slug: &str, mode: &str) -> Option<JsonValue> {
    let fact = facts.get(s.to_string())?.get(slug)?;
    if mode == "dem"
        && let Some(dem) = fact.get("dem").and_then(|v| v.as_object())
        && let Some(base) = fact.as_object()
    {
        let mut merged = Map::new();
        for (k, v) in base {
            if k != "dem" {
                merged.insert(k.clone(), v.clone());
            }
        }
        for (k, v) in dem {
            merged.insert(k.clone(), v.clone());
        }
        return Some(JsonValue::Object(merged));
    }
    Some(fact.clone())
}

pub struct FactsContext<'a> {
    pub businesses: &'a [JsonValue],
    pub index: &'a HashMap<String, usize>,
    pub factories: &'a JsonValue,
    pub ramp_at: &'a HashMap<(String, String), BTreeSet<usize>>,
    pub approximate: &'a HashSet<(String, String)>,
    pub targets: &'a HashMap<(String, String), (i64, String)>,
    pub import_rows: &'a [JsonValue],
    pub import_rows_dem: &'a [JsonValue],
    pub peak: &'a dyn Fn(&JsonValue) -> (f64, Option<String>),
    pub wholesale: &'a OrderedMap<(String, String), WholesaleDeal>,
    pub idle: &'a IdleFactsMap,
    pub extra: &'a HashMap<(String, String), Map<String, JsonValue>>,
    pub round_gap: &'a dyn Fn(&str) -> i64,
    pub walk: &'a HashMap<&'static str, WalkMap>,
    pub made: &'a HashMap<&'static str, HashMap<(String, String), f64>>,
    pub sourced: &'a dyn Fn(&str, &str) -> bool,
    pub held: &'a HashMap<String, HashMap<String, i64>>,
    pub names: &'a Names,
    pub edges: &'a EdgesMap,
    pub catalogue: &'a (BTreeMap<String, BTreeSet<String>>, BTreeSet<String>),
}

pub fn supply_facts(ctx: &FactsContext<'_>) -> JsonValue {
    let businesses = ctx.businesses;
    let index = ctx.index;
    let factories = ctx.factories;
    let target_at = ctx.targets;
    let (catalogue, goods) = ctx.catalogue;

    let mut top_ups: HashMap<(String, String), Vec<(String, i64)>> = HashMap::new();
    for (source, legs) in ctx.edges.iter() {
        for (dest, item, amount) in legs {
            if index.contains_key(source) && dest != source {
                top_ups
                    .entry((dest.clone(), item.clone()))
                    .or_default()
                    .push((source.clone(), *amount));
            }
        }
    }

    let depots = factories.get("depots").and_then(|v| v.as_object());
    let route_only = factories.get("depotRoutes").and_then(|v| v.as_object());

    let depot_entry = |s: usize, slug: &str| -> Option<&JsonValue> {
        depots
            .and_then(|d| d.get(&s.to_string()))
            .and_then(|m| m.get(slug))
    };

    let mut import_rows_cap: HashMap<(usize, String), &JsonValue> = HashMap::new();
    for r in ctx.import_rows {
        import_rows_cap.insert(
            (
                json_i64(r.get("s")) as usize,
                json_str(r.get("slug")).to_string(),
            ),
            r,
        );
    }
    let mut import_rows_dem: HashMap<(usize, String), &JsonValue> = HashMap::new();
    for r in ctx.import_rows_dem {
        import_rows_dem.insert(
            (
                json_i64(r.get("s")) as usize,
                json_str(r.get("slug")).to_string(),
            ),
            r,
        );
    }

    let mut inputs: HashMap<(String, String), &JsonValue> = HashMap::new();
    let mut outputs: HashMap<(String, String), &JsonValue> = HashMap::new();
    if let Some(sites) = factories.get("sites").and_then(|v| v.as_array()) {
        for site in sites {
            let s = json_i64(site.get("s")) as usize;
            let key = json_str(businesses[s].get("key")).to_string();
            if let Some(needs) = site.get("needs").and_then(|v| v.as_array()) {
                for row in needs {
                    inputs.insert((key.clone(), json_str(row.get("slug")).to_string()), row);
                }
            }
            if let Some(lines) = site.get("lines").and_then(|v| v.as_array()) {
                for line in lines {
                    outputs.insert((key.clone(), json_str(line.get("slug")).to_string()), line);
                }
            }
        }
    }

    let behind =
        |node: Option<&WalkNode>, slug: &str, stock: i64, per_day: f64| -> (f64, Option<String>) {
            let mut passing = Vec::new();
            if let Some(n) = node {
                for sender in &n.passing {
                    if ctx
                        .held
                        .get(sender)
                        .and_then(|m| m.get(slug))
                        .copied()
                        .unwrap_or(0)
                        > 0
                    {
                        passing.push(sender.clone());
                    }
                }
            }
            let held_here: i64 = stock
                + passing
                    .iter()
                    .map(|sender| ctx.held[sender][slug])
                    .sum::<i64>();
            let days = if per_day > 0.0 {
                (held_here as f64) / per_day
            } else {
                999.0
            };
            (days, passing.into_iter().next())
        };

    let graded = |days: f64| -> String {
        if days < LASTS_WEEK {
            "critical"
        } else {
            "warn"
        }
        .to_string()
    };

    let said_downstream = |node: Option<&WalkNode>, slug: &str, use_v: f64| -> bool {
        let Some(n) = node else {
            return use_v <= 0.5;
        };
        let passed: f64 = n
            .asked
            .iter()
            .filter(|(dest, _)| {
                let has_weekly = index
                    .get(dest.as_str())
                    .and_then(|&ds| depot_entry(ds, slug))
                    .is_some_and(|e| json_i64(e.get("weekly")) != 0);
                let is_non_retail_depot = index.get(dest.as_str()).is_some_and(|&ds| {
                    !inputs.contains_key(&(dest.to_string(), slug.to_string()))
                        && json_str(businesses[ds].get("status")) != "retail"
                });
                has_weekly || is_non_retail_depot
            })
            .map(|(_, asked)| asked.0)
            .sum();
        use_v - 7.0 * passed <= 0.5
    };

    fn upstream_asks(
        ctx: &FactsContext<'_>,
        depots: Option<&Map<String, JsonValue>>,
        sender: &str,
        slug: &str,
        mode: &str,
        seen: &HashSet<String>,
    ) -> bool {
        if seen.contains(sender) {
            return false;
        }
        let Some(&s) = ctx.index.get(sender) else {
            return false;
        };
        if depots
            .and_then(|d| d.get(&s.to_string()))
            .and_then(|m| m.get(slug))
            .is_some_and(|e| json_i64(e.get("weekly")) != 0)
        {
            return true;
        }
        let Some(node) = ctx
            .walk
            .get(mode)
            .and_then(|w| w.get(&(sender.to_string(), slug.to_string())))
        else {
            return false;
        };
        let able: Vec<&String> = node
            .senders
            .iter()
            .filter(|x| !node.passing.contains(*x))
            .collect();
        if able.is_empty() {
            return false;
        }
        let mut next_seen = seen.clone();
        next_seen.insert(sender.to_string());
        able.into_iter()
            .all(|x| upstream_asks(ctx, depots, x, slug, mode, &next_seen))
    }

    fn upstream_root(
        ctx: &FactsContext<'_>,
        depots: Option<&Map<String, JsonValue>>,
        sender: &str,
        slug: &str,
        mode: &str,
        seen: &HashSet<String>,
    ) -> String {
        if seen.contains(sender) {
            return sender.to_string();
        }
        let Some(&s) = ctx.index.get(sender) else {
            return sender.to_string();
        };
        if depots
            .and_then(|d| d.get(&s.to_string()))
            .and_then(|m| m.get(slug))
            .is_some_and(|e| json_i64(e.get("weekly")) != 0)
        {
            return sender.to_string();
        }
        let Some(node) = ctx
            .walk
            .get(mode)
            .and_then(|w| w.get(&(sender.to_string(), slug.to_string())))
        else {
            return sender.to_string();
        };
        let able: Vec<&String> = node
            .senders
            .iter()
            .filter(|x| !node.passing.contains(*x))
            .collect();
        if let Some(first) = able.first() {
            let mut next_seen = seen.clone();
            next_seen.insert(sender.to_string());
            upstream_root(ctx, depots, first, slug, mode, &next_seen)
        } else {
            sender.to_string()
        }
    }

    let multi_route = |key: &str,
                       _slug: &str,
                       node: &WalkNode,
                       use_day: f64,
                       need_day: f64|
     -> Option<(StatusPred, Map<String, JsonValue>, &'static str)> {
        let (factor, _) = (ctx.peak)(&businesses[index[key]]);
        let use_v = py_round_int(use_day * factor);
        let need_v = py_round_int(need_day * factor);
        let targets = &node.route_targets;
        let room = &node.room;
        let capable: Vec<String> = in_order_str(targets.keys().cloned())
            .into_iter()
            .filter(|s| room.get(s).and_then(|v| *v).is_none_or(|r| r > 0.0))
            .collect();
        let cap: HashMap<String, f64> = capable
            .iter()
            .map(|s| {
                let c = room.get(s).and_then(|v| *v).unwrap_or(f64::INFINITY);
                (s.clone(), c)
            })
            .collect();
        let cap_sum: f64 = cap.values().copied().sum();
        let enough = !below(cap_sum, use_day);

        let replay = |levels: &HashMap<String, i64>| -> f64 {
            if capable.is_empty() {
                return 0.0;
            }
            let mut fwd = 0.0f64;
            for sender in &capable {
                fwd = fwd.max((levels[sender] as f64).min(fwd + cap[sender]));
            }
            let mut rev = 0.0f64;
            for sender in capable.iter().rev() {
                rev = rev.max((levels[sender] as f64).min(rev + cap[sender]));
            }
            fwd.min(rev)
        };

        let top = capable.iter().map(|s| targets[s]).max().unwrap_or(0);
        let held_lv = replay(targets);
        let short =
            use_v != 0 && (below(top as f64, use_v as f64) || (enough && below(held_lv, use_day)));
        let tight = !short
            && need_v != 0
            && (below(top as f64, need_v as f64) || (enough && below(held_lv, need_day)));
        if short || tight {
            let level = ceil_ten(need_v as f64);
            let mut sorted_cap = capable.clone();
            sorted_cap.sort_by(|a, b| {
                (-cap[a])
                    .total_cmp(&(-cap[b]))
                    .then_with(|| (-targets[a]).cmp(&(-targets[b])))
                    .then_with(|| a.cmp(b))
            });
            let mut chosen = Vec::new();
            let mut room_sum = 0.0f64;
            for sender in sorted_cap {
                if !chosen.is_empty() && !below(room_sum, need_day) {
                    break;
                }
                room_sum += cap[&sender];
                chosen.push(sender);
            }
            let raise_: Vec<String> = chosen.into_iter().filter(|s| targets[s] < level).collect();
            if !raise_.is_empty() {
                let mut p = StatusPred::default();
                if short {
                    p.short.push("target".to_string());
                } else {
                    p.tight = Some("target".to_string());
                }
                let first = &raise_[0];
                let mut fields = Map::new();
                fields.insert("use".to_string(), ji(use_v));
                fields.insert("need".to_string(), ji(need_v));
                fields.insert("have".to_string(), ji(targets[first]));
                fields.insert("setTo".to_string(), ji(level));
                fields.insert("imp".to_string(), jb(false));
                fields.insert(
                    "from".to_string(),
                    index
                        .get(first)
                        .map(|&i| ji(i as i64))
                        .unwrap_or(JsonValue::Null),
                );
                if raise_.len() > 1 {
                    fields.insert(
                        "raise".to_string(),
                        JsonValue::Array(
                            raise_[1..]
                                .iter()
                                .map(|sender| {
                                    JsonValue::Array(vec![
                                        index
                                            .get(sender)
                                            .map(|&i| ji(i as i64))
                                            .unwrap_or(JsonValue::Null),
                                        ji(targets[sender]),
                                        ji(level),
                                    ])
                                })
                                .collect(),
                        ),
                    );
                }
                return Some((p, fields, "daily"));
            }
        }
        if !enough {
            return None;
        }
        let mut biggest: Option<&String> = None;
        for s in &capable {
            let take = match biggest {
                None => true,
                Some(b) => match cap[s].total_cmp(&cap[b]) {
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Equal => match targets[s].cmp(&targets[b]) {
                        std::cmp::Ordering::Greater => true,
                        std::cmp::Ordering::Equal => s > b,
                        std::cmp::Ordering::Less => false,
                    },
                    std::cmp::Ordering::Less => false,
                },
            };
            if take {
                biggest = Some(s);
            }
        }
        let max_t = targets.values().copied().max().unwrap_or(0) as f64;
        let p = StatusPred {
            covered: Some("route".to_string()),
            ..Default::default()
        };
        let mut fields = Map::new();
        fields.insert("use".to_string(), ji(use_v));
        fields.insert("need".to_string(), ji(need_v));
        fields.insert("have".to_string(), ji(py_round_int(held_lv.min(max_t))));
        fields.insert("setTo".to_string(), JsonValue::Null);
        fields.insert("imp".to_string(), jb(false));
        fields.insert(
            "from".to_string(),
            biggest
                .and_then(|s| index.get(s))
                .map(|&i| ji(i as i64))
                .unwrap_or(JsonValue::Null),
        );
        Some((p, fields, "daily"))
    };

    let route_short = |key: &str, slug: &str, node: &WalkNode, mode: &str| -> bool {
        let use_day = node.use_val;
        if use_day == 0.0 {
            return false;
        }
        if node.route_targets.len() > 1 {
            return multi_route(key, slug, node, use_day, node.need).is_none();
        }
        let made = ctx
            .made
            .get(mode)
            .and_then(|m| m.get(&(key.to_string(), slug.to_string())))
            .copied()
            .unwrap_or(0.0);
        below(node.supplied + made, use_day)
    };

    let asks_itself = |dest: &str, slug: &str, mode: &str| -> bool {
        let Some(&s) = index.get(dest) else {
            return false;
        };
        let entry = depot_entry(s, slug);
        if entry
            .is_some_and(|e| json_i64(e.get("weekly")) != 0 || json_i64(e.get("pausedWeekly")) != 0)
            || ctx
                .wholesale
                .contains_key(&(dest.to_string(), slug.to_string()))
        {
            return false;
        }
        let Some(node) = ctx
            .walk
            .get(mode)
            .and_then(|w| w.get(&(dest.to_string(), slug.to_string())))
        else {
            return false;
        };
        if !node.inbound || !route_short(dest, slug, node, mode) {
            return false;
        }
        let able: Vec<&String> = node
            .senders
            .iter()
            .filter(|x| !node.passing.contains(*x))
            .collect();
        !(!able.is_empty()
            && able
                .iter()
                .all(|x| upstream_asks(ctx, depots, x, slug, mode, &HashSet::new())))
    };

    let daily_route = |key: &str,
                       slug: &str,
                       node: &WalkNode,
                       use_day: f64,
                       need_day: f64|
     -> (StatusPred, Map<String, JsonValue>, &'static str) {
        let (factor, _) = (ctx.peak)(&businesses[index[key]]);
        let use_v = py_round_int(use_day * factor);
        let need_v = py_round_int(need_day * factor);
        let pair = (key.to_string(), slug.to_string());
        let (t_amt, source) = target_at
            .get(&pair)
            .map(|(a, src)| (*a, Some(src.as_str())))
            .unwrap_or((0, None));
        let top = if node.targets != 0 {
            node.targets
        } else if node.reach != 0 {
            node.reach
        } else {
            t_amt
        };
        let mut p = StatusPred::default();
        if use_v != 0 && below(top as f64, use_v as f64) {
            p.short.push("target".to_string());
        } else if need_v != 0 && below(top as f64, need_v as f64) {
            p.tight = Some("target".to_string());
        } else {
            p.covered = Some("route".to_string());
        }
        let set_to = if need_v != 0 && below(top as f64, need_v as f64) {
            Some(ceil_ten(need_v as f64))
        } else {
            None
        };
        let mut fields = Map::new();
        fields.insert("use".to_string(), ji(use_v));
        fields.insert("need".to_string(), ji(need_v));
        fields.insert("have".to_string(), ji(top));
        fields.insert(
            "setTo".to_string(),
            set_to.map(ji).unwrap_or(JsonValue::Null),
        );
        fields.insert("imp".to_string(), jb(false));
        fields.insert(
            "from".to_string(),
            source
                .and_then(|src| index.get(src))
                .map(|&i| ji(i as i64))
                .unwrap_or(JsonValue::Null),
        );
        (p, fields, "daily")
    };

    let route_fed = |key: &str,
                     slug: &str,
                     node: &WalkNode,
                     entry: Option<&JsonValue>,
                     stock: i64,
                     lines: bool,
                     mode: &str|
     -> (StatusPred, Map<String, JsonValue>, &'static str) {
        let use_day = node.use_val;
        let need_day = node.need;
        let several = node.route_targets.len() > 1;
        if several && let Some(got) = multi_route(key, slug, node, use_day, need_day) {
            return got;
        }
        if route_short(key, slug, node, mode) {
            let made = ctx
                .made
                .get(mode)
                .and_then(|m| m.get(&(key.to_string(), slug.to_string())))
                .copied()
                .unwrap_or(0.0);
            let credit = node.credit + made;
            let lines_use = 7.0 * node.lines.0;
            let use_v = py_round_int((use_day - credit).max(0.0) * 7.0);
            let need_v = py_round_int((need_day - credit).max(0.0) * 7.0);
            let (days, passes) = behind(Some(node), slug, stock, (use_v as f64) / 7.0);
            let able: Vec<&String> = node
                .senders
                .iter()
                .filter(|x| !node.passing.contains(*x))
                .collect();
            if !able.is_empty()
                && able
                    .iter()
                    .all(|x| upstream_asks(ctx, depots, x, slug, mode, &HashSet::new()))
            {
                if several {
                    let (factor, _) = (ctx.peak)(&businesses[index[key]]);
                    let mut biggest = able[0];
                    for &cand in &able[1..] {
                        let rc = node.room.get(cand).and_then(|v| *v).unwrap_or(0.0);
                        let rb = node.room.get(biggest).and_then(|v| *v).unwrap_or(0.0);
                        let better = match rc.total_cmp(&rb) {
                            std::cmp::Ordering::Greater => true,
                            std::cmp::Ordering::Equal => cand > biggest,
                            std::cmp::Ordering::Less => false,
                        };
                        if better {
                            biggest = cand;
                        }
                    }
                    let root = upstream_root(ctx, depots, biggest, slug, mode, &HashSet::new());
                    let max_rt = node.route_targets.values().copied().max().unwrap_or(0);
                    let p = StatusPred {
                        noplan: Some("upstream".to_string()),
                        noplan_lvl: Some("info".to_string()),
                        ..Default::default()
                    };
                    let mut fields = Map::new();
                    fields.insert("use".to_string(), ji(py_round_int(use_day * factor)));
                    fields.insert("need".to_string(), ji(py_round_int(need_day * factor)));
                    fields.insert("have".to_string(), ji(max_rt));
                    fields.insert("setTo".to_string(), JsonValue::Null);
                    fields.insert("imp".to_string(), jb(false));
                    fields.insert(
                        "from".to_string(),
                        index
                            .get(&root)
                            .map(|&i| ji(i as i64))
                            .unwrap_or(JsonValue::Null),
                    );
                    return (p, fields, "daily");
                }
                let (mut p, mut fields, cad) = daily_route(key, slug, node, use_day, need_day);
                if p.short.is_empty() && p.tight.is_none() {
                    p = StatusPred {
                        noplan: Some("upstream".to_string()),
                        noplan_lvl: Some("info".to_string()),
                        ..Default::default()
                    };
                    let root = upstream_root(ctx, depots, able[0], slug, mode, &HashSet::new());
                    fields.insert(
                        "from".to_string(),
                        index
                            .get(&root)
                            .map(|&i| ji(i as i64))
                            .unwrap_or(JsonValue::Null),
                    );
                }
                return (p, fields, cad);
            }
            let p = StatusPred {
                noplan: Some("order".to_string()),
                noplan_lvl: Some(if said_downstream(Some(node), slug, use_v as f64) {
                    "info".to_string()
                } else {
                    graded(days)
                }),
                ..Default::default()
            };
            let set_to = if need_v != 0 {
                Some(match entry {
                    Some(e) => raise_import_json(e, need_v as f64),
                    None => ceil_ten(need_v as f64),
                })
            } else {
                None
            };
            let have = match entry {
                Some(e) => {
                    if json_bool(e.get("smart")) {
                        e.get("target").cloned().unwrap_or(JsonValue::Null)
                    } else {
                        ji(0)
                    }
                }
                None => JsonValue::Null,
            };
            let mut parts = Map::new();
            parts.insert("lines".to_string(), ji(py_round_int(lines_use)));
            parts.insert(
                "sites".to_string(),
                ji(py_round_int(7.0 * use_day - lines_use)),
            );
            parts.insert("route".to_string(), ji(py_round_int(7.0 * credit)));
            let mut fields = Map::new();
            fields.insert("use".to_string(), ji(use_v));
            fields.insert("need".to_string(), ji(need_v));
            fields.insert(
                "setTo".to_string(),
                set_to.map(ji).unwrap_or(JsonValue::Null),
            );
            fields.insert("have".to_string(), have);
            fields.insert("parts".to_string(), JsonValue::Object(parts));
            fields.insert(
                "imp".to_string(),
                jb(entry.is_some() || lines || !said_downstream(Some(node), slug, use_v as f64)),
            );
            fields.insert("lasts".to_string(), jf(py_round(days, 1)));
            if let Some(ref ps) = passes {
                fields.insert(
                    "passes".to_string(),
                    index
                        .get(ps)
                        .map(|&i| ji(i as i64))
                        .unwrap_or(JsonValue::Null),
                );
            }
            return (p, fields, "weekly");
        }
        daily_route(key, slug, node, use_day, need_day)
    };

    let weekly = |key: &str,
                  slug: &str,
                  mode: &str,
                  stock: i64|
     -> (StatusPred, Map<String, JsonValue>, &'static str) {
        let s = index[key];
        let entry = depot_entry(s, slug);
        let pair = (key.to_string(), slug.to_string());
        let node = ctx.walk.get(mode).and_then(|w| w.get(&pair));
        let (mut lines_use, mut lines_need) = node
            .map(|n| (7.0 * n.lines.0, 7.0 * n.lines.1))
            .unwrap_or((0.0, 0.0));
        let (mut sites_use, mut sites_need) = node
            .map(|n| (7.0 * n.sites.0, 7.0 * n.sites.1))
            .unwrap_or((0.0, 0.0));
        let entry_has_weekly = entry.is_some_and(|e| json_i64(e.get("weekly")) != 0);
        if let Some(n) = node
            && entry_has_weekly
        {
            for (dest, &(asked_use, asked_need)) in n.asked.iter() {
                if asks_itself(dest, slug, mode) {
                    let dnode = ctx
                        .walk
                        .get(mode)
                        .and_then(|w| w.get(&(dest.clone(), slug.to_string())));
                    let now = dnode
                        .and_then(|dn| dn.brings.get(key).copied())
                        .unwrap_or(0.0);
                    let (dlu, dln) = dnode.map(|dn| dn.lines).unwrap_or((0.0, 0.0));
                    let (dsu, dsn) = dnode.map(|dn| dn.sites).unwrap_or((0.0, 0.0));
                    let off_use = 7.0 * (asked_use - now).max(0.0);
                    let off_need = 7.0 * (asked_need - now).max(0.0);
                    let share_use = if dlu + dsu > 0.0 {
                        dlu / (dlu + dsu)
                    } else {
                        0.0
                    };
                    let share_need = if dln + dsn > 0.0 {
                        dln / (dln + dsn)
                    } else {
                        0.0
                    };
                    lines_use -= off_use * share_use;
                    sites_use -= off_use * (1.0 - share_use);
                    lines_need -= off_need * share_need;
                    sites_need -= off_need * (1.0 - share_need);
                }
            }
        }
        lines_use = lines_use.max(0.0);
        lines_need = lines_need.max(0.0);
        sites_use = sites_use.max(0.0);
        sites_need = sites_need.max(0.0);
        let gross = lines_use + sites_use;
        let gross_need = lines_need + sites_need;
        let row = if mode == "dem" {
            import_rows_dem.get(&(s, slug.to_string())).copied()
        } else {
            import_rows_cap.get(&(s, slug.to_string())).copied()
        };
        let mut routed = 7.0 * node.map(|n| n.credit).unwrap_or(0.0);
        let able: Vec<&String> = node
            .map(|n| {
                n.senders
                    .iter()
                    .filter(|x| !n.passing.contains(*x))
                    .collect()
            })
            .unwrap_or_default();
        let upstream = !able.is_empty()
            && able
                .iter()
                .all(|x| upstream_asks(ctx, depots, x, slug, mode, &HashSet::new()));
        let mut routed_use = routed;
        if upstream && let Some(n) = node {
            let ask_use: f64 = able
                .iter()
                .map(|x| n.demand.get(x.as_str()).map(|a| a.0).unwrap_or(0.0))
                .sum();
            let ask_need: f64 = able
                .iter()
                .map(|x| n.demand.get(x.as_str()).map(|a| a.1).unwrap_or(0.0))
                .sum();
            let tgt = n.targets as f64;
            routed = routed.max(7.0 * tgt.min(ask_need));
            routed_use = routed_use.max(7.0 * tgt.min(ask_use));
        }
        let made = 7.0
            * ctx
                .made
                .get(mode)
                .and_then(|m| m.get(&pair))
                .copied()
                .unwrap_or(0.0);
        let covered = node.is_some_and(|n| n.covered);
        let brought = entry.map(|e| json_i64(e.get("weekly"))).unwrap_or(0);
        let paused_weekly = entry.map(|e| json_i64(e.get("pausedWeekly"))).unwrap_or(0);
        let paused = entry.is_some() && brought == 0 && paused_weekly != 0;
        let live = entry.is_some() && (brought != 0 || paused_weekly != 0);
        let inbound = node.is_some_and(|n| n.inbound);
        let deal = ctx.wholesale.get(&pair);
        if inbound && !live && deal.is_none() {
            return route_fed(
                key,
                slug,
                node.unwrap(),
                entry,
                stock,
                lines_use != 0.0,
                mode,
            );
        }
        let use_v = py_round_int((gross - routed_use - made).max(0.0));
        let need_v = py_round_int((gross_need - routed - made).max(0.0));
        let mut parts = Map::new();
        parts.insert("lines".to_string(), ji(py_round_int(lines_use)));
        parts.insert("sites".to_string(), ji(py_round_int(sites_use)));
        parts.insert("route".to_string(), ji(py_round_int(routed)));

        if let Some(d) = deal
            && !live
        {
            let brings = d.weekly;
            let mut p = StatusPred::default();
            if use_v != 0 && !covered && below(brings as f64, use_v as f64) {
                p.short.push("order".to_string());
            }
            if need_v != 0 && !covered && below(brings as f64, need_v as f64) {
                p.tight = Some("order".to_string());
            }
            if covered {
                p.covered = Some("route".to_string());
            }
            let set_to = if need_v != 0 && !covered && below(brings as f64, need_v as f64) {
                Some(ceil_ten(need_v as f64))
            } else {
                None
            };
            let mut fields = Map::new();
            fields.insert("use".to_string(), ji(use_v));
            fields.insert("need".to_string(), ji(need_v));
            fields.insert("have".to_string(), ji(brings));
            fields.insert(
                "setTo".to_string(),
                set_to.map(ji).unwrap_or(JsonValue::Null),
            );
            fields.insert("parts".to_string(), JsonValue::Object(parts));
            fields.insert("imp".to_string(), jb(false));
            fields.insert("wholesale".to_string(), jb(true));
            fields.insert(
                "day".to_string(),
                d.day
                    .as_ref()
                    .map(|x| js(x.clone()))
                    .unwrap_or(JsonValue::Null),
            );
            return (p, fields, "weekly");
        }

        let mut p = StatusPred::default();
        let mut lasts = 0.0f64;
        let mut passes: Option<String> = None;
        if paused && use_v != 0 && !covered {
            p.paused = true;
            p.cover = match row {
                Some(r) => json_f64(r.get("cover")),
                None => {
                    if use_v != 0 {
                        (stock as f64) / ((use_v as f64) / 7.0)
                    } else {
                        LASTS_CAP
                    }
                }
            };
        } else if entry.is_none() && use_v != 0 && !covered {
            let any_dest_stock = node.is_some_and(|n| {
                n.asked.keys().any(|dest| {
                    ctx.held
                        .get(dest)
                        .and_then(|m| m.get(slug))
                        .copied()
                        .unwrap_or(0)
                        > 0
                })
            });
            let shelves_say = lines_use == 0.0 && !(ctx.sourced)(key, slug) && !any_dest_stock;
            let said = shelves_say || said_downstream(node, slug, use_v as f64);
            let (days, _) = behind(node, slug, stock, (use_v as f64) / 7.0);
            p.noplan = Some("order".to_string());
            p.noplan_lvl = Some(if said {
                "info".to_string()
            } else {
                graded(days)
            });
            lasts = days;
        }
        if entry.is_some()
            && !paused
            && use_v != 0
            && !covered
            && below(brought as f64, use_v as f64)
        {
            p.short.push("order".to_string());
            let (l, ps) = behind(node, slug, stock, ((use_v - brought) as f64) / 7.0);
            lasts = l;
            passes = ps;
            p.short_lvl = Some(graded(lasts));
        }
        if let Some(r) = row
            && json_str(r.get("coverFit")) == "short"
        {
            p.short.push("shortfall".to_string());
            p.short_lvl = Some("critical".to_string());
        }
        if entry.is_some() && !paused && !covered && below(brought as f64, need_v as f64) {
            p.tight = Some("order".to_string());
        } else if let Some(r) = row
            && json_str(r.get("coverFit")) == "tight"
        {
            p.tight = Some("shortfall".to_string());
        }
        if covered {
            p.covered = Some("route".to_string());
        }
        let need_raise = match entry {
            Some(_) => below(brought as f64, need_v as f64),
            None => p.noplan.is_some(),
        };
        let set_to = if !paused && need_v != 0 && !covered && need_raise {
            Some(match entry {
                Some(e) => raise_import_json(e, need_v as f64),
                None => ceil_ten(need_v as f64),
            })
        } else {
            None
        };
        let have = match entry {
            Some(e) => {
                if json_bool(e.get("smart")) {
                    e.get("target").cloned().unwrap_or(JsonValue::Null)
                } else if paused {
                    ji(paused_weekly)
                } else {
                    ji(brought)
                }
            }
            None => JsonValue::Null,
        };
        let mut fields = Map::new();
        fields.insert("use".to_string(), ji(use_v));
        fields.insert("need".to_string(), ji(need_v));
        fields.insert("have".to_string(), have);
        fields.insert(
            "setTo".to_string(),
            set_to.map(ji).unwrap_or(JsonValue::Null),
        );
        fields.insert("parts".to_string(), JsonValue::Object(parts));
        fields.insert(
            "imp".to_string(),
            jb(entry.is_some()
                || lines_use > 0.0
                || (p.noplan.is_some() && !said_downstream(node, slug, use_v as f64))),
        );
        if p.noplan.is_some() || p.short.iter().any(|x| x == "order") {
            fields.insert("lasts".to_string(), jf(py_round(lasts, 1)));
            if let Some(ref ps) = passes {
                fields.insert(
                    "passes".to_string(),
                    index
                        .get(ps)
                        .map(|&i| ji(i as i64))
                        .unwrap_or(JsonValue::Null),
                );
            }
        }
        if let Some(e) = entry
            && !json_bool(e.get("smart"))
            && !paused
            && need_v != 0
            && !covered
            && (brought as f64) > (need_v as f64) * 1.5
            && !below(brought as f64, need_v as f64)
        {
            fields.insert("lower".to_string(), ji(ceil_ten(need_v as f64)));
        }
        (p, fields, "weekly")
    };

    let daily_input =
        |key: &str, row: &JsonValue, mode: &str| -> (StatusPred, Map<String, JsonValue>) {
            let cap_day = json_f64(row.get("perDay"));
            let use_day = if mode == "cap" {
                cap_day
            } else {
                row.get("demDay")
                    .map(|v| json_f64(Some(v)))
                    .unwrap_or(cap_day)
            };
            let need_day = if mode == "cap" {
                use_day
            } else {
                (use_day * (1.0 + SUPPLY_MARGIN)).min(cap_day)
            };
            let use_v = py_round_int(use_day);
            let need_v = py_round_int(need_day);
            let target = json_i64(row.get("target"));
            let mut p = StatusPred::default();
            let has_made_here = row
                .get("madeAt")
                .and_then(|v| v.as_array())
                .is_some_and(|a| a.iter().any(|x| x.as_i64() == Some(index[key] as i64)));
            if target == 0 {
                if has_made_here {
                    p.made = true;
                } else {
                    p.noplan = Some("target".to_string());
                    p.noplan_lvl = Some("critical".to_string());
                }
            } else if below(target as f64, use_v as f64) {
                p.short.push("target".to_string());
            }
            let young = json_bool(row.get("firstFill"));
            if target != 0 && young && p.short.is_empty() {
                p.young = Some("firstFill".to_string());
            }
            let arrives_v = json_f64(row.get("arrives"));
            if target != 0
                && !young
                && json_bool(row.get("known"))
                && arrives_v < use_day * LINE_STARVED
            {
                let staffed_share = row
                    .get("staffedShare")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0);
                let staffed = use_day * staffed_share;
                let has_waiting = row
                    .get("waitingOn")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| !a.is_empty());
                if has_waiting {
                    p.stalled = Some("waiting".to_string());
                } else if arrives_v >= staffed * 0.85 {
                    p.covered = Some("staffing".to_string());
                } else if json_f64(row.get("depotStock")) < use_day {
                    p.short.push("dry".to_string());
                } else if json_bool(row.get("limited")) {
                    p.covered = Some("limit".to_string());
                } else {
                    p.stalled = Some("notDrawn".to_string());
                }
            }
            if target != 0 && below(target as f64, need_v as f64) {
                p.tight = Some("target".to_string());
            }
            let set_to =
                if need_v != 0 && (target == 0 || below(target as f64, need_v as f64)) && !p.made {
                    Some(ceil_ten(need_v as f64))
                } else {
                    None
                };
            let mut fields = Map::new();
            fields.insert("use".to_string(), ji(use_v));
            fields.insert("need".to_string(), ji(need_v));
            fields.insert("have".to_string(), ji(target));
            fields.insert(
                "setTo".to_string(),
                set_to.map(ji).unwrap_or(JsonValue::Null),
            );
            fields.insert("imp".to_string(), jb(false));
            (p, fields)
        };

    let shelf = |business: &JsonValue,
                 line: &JsonValue|
     -> Option<(StatusPred, Map<String, JsonValue>, &'static str)> {
        if json_bool(line.get("retired")) {
            return None;
        }
        let key = json_str(business.get("key")).to_string();
        let slug = line
            .get("slug")
            .and_then(|v| v.as_str())
            .unwrap_or(NULL_ITEM)
            .to_string();
        let rate = line_trade_rate(line);
        let pair = (key.clone(), slug.clone());
        let target = target_at.get(&pair).map(|x| x.0).unwrap_or(0);
        let trade_days = business
            .get("tradeDays")
            .and_then(|v| v.as_i64())
            .unwrap_or(MIN_TRADE_DAYS as i64);
        let young = rate > 0.0 && trade_days < (MIN_TRADE_DAYS as i64);
        let deal = ctx.wholesale.get(&pair);
        let units = json_i64(line.get("units"));

        if let Some(d) = deal
            && target == 0
        {
            let week = week_sold(business, line).max(0.0);
            let use_v = py_round_int(week);
            let need_v = py_round_int(week * (1.0 + SUPPLY_MARGIN));
            let have = d.weekly;
            let mut p = StatusPred::default();
            if rate > 0.0
                && let Some(days) = d.days
                && days != 0.0
                && below(units as f64, rate * days)
            {
                p.short.push("shortfall".to_string());
            }
            if use_v != 0 && below(have as f64, use_v as f64) {
                p.short.push("order".to_string());
            }
            if young && p.short.is_empty() {
                p.young = Some("young".to_string());
            }
            let has_sf = p.short.iter().any(|x| x == "shortfall");
            p.short_lvl = Some(if has_sf { "critical" } else { "warn" }.to_string());
            if need_v != 0 && below(have as f64, need_v as f64) {
                p.tight = Some("order".to_string());
            }
            let set_to = if need_v != 0 && below(have as f64, need_v as f64) {
                Some(ceil_ten(need_v as f64))
            } else {
                None
            };
            let mut parts = Map::new();
            parts.insert("lines".to_string(), ji(0));
            parts.insert("sites".to_string(), ji(use_v));
            parts.insert("route".to_string(), ji(0));
            let mut fields = Map::new();
            fields.insert("use".to_string(), ji(use_v));
            fields.insert("need".to_string(), ji(need_v));
            fields.insert("have".to_string(), ji(have));
            fields.insert(
                "setTo".to_string(),
                set_to.map(ji).unwrap_or(JsonValue::Null),
            );
            fields.insert("parts".to_string(), JsonValue::Object(parts));
            fields.insert("imp".to_string(), jb(false));
            fields.insert("wholesale".to_string(), jb(true));
            fields.insert(
                "day".to_string(),
                d.day
                    .as_ref()
                    .map(|x| js(x.clone()))
                    .unwrap_or(JsonValue::Null),
            );
            if has_sf {
                let cu = (rate * d.days.unwrap_or(0.0) - (units as f64)).ceil() as i64;
                fields.insert("catchUp".to_string(), ji(cu));
            }
            return Some((p, fields, "weekly"));
        }

        let (factor, _) = (ctx.peak)(business);
        let peak = if rate > 0.0 { rate * factor } else { 0.0 };
        let use_v = py_round_int(peak);
        let need_v = py_round_int(peak * (1.0 + SUPPLY_MARGIN));
        let mut p = StatusPred::default();
        let mut extra_fields = Map::new();
        let mut srcs = top_ups.get(&pair).cloned().unwrap_or_default();
        srcs.sort_by(|a, b| (-a.1).cmp(&(-b.1)).then_with(|| a.0.cmp(&b.0)));
        let sources: Vec<String> = srcs.into_iter().map(|(s, _)| s).collect();
        let stockable = line
            .get("slug")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty() && !is_null_item(s))
            && !json_bool(line.get("issued"))
            && deal.is_none();
        let own_range = business
            .get("typeSlug")
            .and_then(|v| v.as_str())
            .and_then(|ts| catalogue.get(ts));
        let added =
            own_range.is_some_and(|r| !r.is_empty() && !r.contains(&slug)) && goods.contains(&slug);
        let priced = if let Some(cp) = line.get("configuredPrice") {
            !cp.is_null()
        } else {
            json_f64(line.get("price")) != 0.0
        };
        if stockable
            && target != 0
            && !sources.is_empty()
            && units == 0
            && !sources.iter().any(|src| (ctx.sourced)(src, &slug))
        {
            p.noplan = Some("source".to_string());
            p.noplan_lvl = Some(if peak != 0.0 { "critical" } else { "warn" }.to_string());
            extra_fields.insert(
                "from".to_string(),
                index
                    .get(&sources[0])
                    .map(|&i| ji(i as i64))
                    .unwrap_or(JsonValue::Null),
            );
        } else if stockable && target == 0 && added && priced && units == 0 {
            p.noplan = Some("priced".to_string());
            p.noplan_lvl = Some(if peak != 0.0 { "critical" } else { "warn" }.to_string());
        } else if peak != 0.0 && target == 0 {
            if units == 0 {
                return None;
            }
            let cover = (units as f64) / peak;
            p.noplan = Some("target".to_string());
            p.noplan_lvl = Some(
                if cover < 1.0 {
                    "critical"
                } else if cover < 2.0 {
                    "warn"
                } else {
                    "info"
                }
                .to_string(),
            );
        }
        if target != 0 && peak != 0.0 && below(target as f64, use_v as f64) {
            p.short.push("target".to_string());
        }
        if target != 0 && below(target as f64, need_v as f64) {
            p.tight = Some("target".to_string());
        }
        if peak != 0.0 && young && p.short.is_empty() {
            p.young = Some("young".to_string());
        }
        let noplan_no_set = matches!(p.noplan.as_deref(), Some("source") | Some("priced"));
        let set_to = if need_v != 0
            && (target == 0 || below(target as f64, need_v as f64))
            && !noplan_no_set
        {
            Some(ceil_ten(need_v as f64))
        } else {
            None
        };
        let mut fields = Map::new();
        fields.insert("use".to_string(), ji(use_v));
        fields.insert("need".to_string(), ji(need_v));
        fields.insert(
            "have".to_string(),
            ji(if target != 0 { target } else { units }),
        );
        fields.insert(
            "setTo".to_string(),
            set_to.map(ji).unwrap_or(JsonValue::Null),
        );
        fields.insert("imp".to_string(), jb(false));
        for (k, v) in extra_fields {
            fields.insert(k, v);
        }
        Some((p, fields, "daily"))
    };

    let lower_target = |business: &JsonValue,
                        line: &JsonValue,
                        key: &str,
                        slug: &str,
                        fields: &Map<String, JsonValue>|
     -> Option<i64> {
        let rate = line_trade_rate(line);
        let (target, source) = match target_at.get(&(key.to_string(), slug.to_string())) {
            Some((t, src)) => (*t, Some(src.as_str())),
            None => (0, None),
        };
        if target == 0 || rate <= 0.0 {
            return None;
        }
        let (factor, _) = (ctx.peak)(business);
        let days = source.map(|s| (ctx.round_gap)(s)).unwrap_or(1);
        let need_f = json_f64(fields.get("need"));
        let lowered =
            ceil_ten(rate * factor * (days as f64) * (1.0 + SUPPLY_MARGIN)).max(ceil_ten(need_f));
        if lowered > 0 && lowered < target {
            Some(lowered)
        } else {
            None
        }
    };

    let mut held_lines: HashMap<(String, Option<String>), JsonValue> = HashMap::new();
    let mut keys: HashSet<(String, Option<String>)> = HashSet::new();
    for business in businesses {
        if json_str(business.get("status")) == "vacant" {
            continue;
        }
        let bkey = json_str(business.get("key")).to_string();
        if let Some(lines) = business.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                let slug_opt = line
                    .get("slug")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                let pair = (bkey.clone(), slug_opt);
                keys.insert(pair.clone());
                held_lines.insert(pair, line.clone());
            }
        }
    }
    for tbl in [depots, route_only].into_iter().flatten() {
        for (s_str, items_val) in tbl {
            if let Ok(s) = s_str.parse::<usize>()
                && s < businesses.len()
                && let Some(items) = items_val.as_object()
            {
                let bkey = json_str(businesses[s].get("key")).to_string();
                for slug in items.keys() {
                    keys.insert((bkey.clone(), Some(slug.clone())));
                }
            }
        }
    }
    if let Some(wcap) = ctx.walk.get("cap") {
        for (k, node) in wcap.iter() {
            if let Some(&s) = index.get(&k.0)
                && node.use_val > 0.0
                && json_str(businesses[s].get("status")) != "retail"
            {
                let sl = if is_null_item(&k.1) {
                    None
                } else {
                    Some(k.1.clone())
                };
                keys.insert((k.0.clone(), sl));
            }
        }
    }
    for k in inputs.keys() {
        keys.insert((k.0.clone(), Some(k.1.clone())));
    }
    for ((key, slug), (amount, _source)) in target_at {
        let slug_opt = if is_null_item(slug) {
            None
        } else {
            Some(slug.clone())
        };
        let opt_pair = (key.clone(), slug_opt.clone());
        if *amount != 0
            && let Some(&s) = index.get(key)
            && !held_lines.contains_key(&opt_pair)
            && json_str(businesses[s].get("status")) == "retail"
        {
            keys.insert(opt_pair.clone());
            let mut synth = Map::new();
            synth.insert(
                "slug".to_string(),
                slug_opt
                    .as_ref()
                    .map(|x| js(x.clone()))
                    .unwrap_or(JsonValue::Null),
            );
            synth.insert(
                "item".to_string(),
                js(ctx.names.label(slug_opt.as_deref(), "-")),
            );
            synth.insert("units".to_string(), ji(0));
            synth.insert("rate".to_string(), jf(0.0));
            synth.insert("tradeRate".to_string(), jf(0.0));
            synth.insert("weekSold".to_string(), jf(0.0));
            synth.insert("price".to_string(), ji(0));
            synth.insert("configuredPrice".to_string(), JsonValue::Null);
            held_lines.insert(opt_pair, JsonValue::Object(synth));
        }
    }

    let mut facts: HashMap<String, Map<String, JsonValue>> = HashMap::new();
    for (key, slug_opt) in in_order_opt_pairs(keys) {
        let s_idx = index[&key];
        let business = &businesses[s_idx];
        let status = json_str(business.get("status"));
        if status == "vacant"
            || status == "office"
            || (status == "retail" && json_bool(business.get("closed")))
        {
            continue;
        }
        let slug = slug_opt.clone().unwrap_or_else(|| NULL_ITEM.to_string());
        let slug_out_key = slug_opt.clone().unwrap_or_else(|| "null".to_string());
        let opt_pair = (key.clone(), slug_opt.clone());
        let pair = (key.clone(), slug.clone());
        let line = held_lines.get(&opt_pair);
        let stock = line.map(|l| json_i64(l.get("units"))).unwrap_or(0);
        let made_line = slug_opt.as_ref().and_then(|_| outputs.get(&pair).copied());
        let entry = slug_opt.as_ref().and_then(|s| depot_entry(s_idx, s));

        let mut by_mode: HashMap<&'static str, Map<String, JsonValue>> = HashMap::new();
        for mode in SIZING_MODES {
            let (mut p, mut fields, role, cad) = if status == "retail" {
                let Some(ln) = line else {
                    break;
                };
                let Some((p, f, c)) = shelf(business, ln) else {
                    break;
                };
                (p, f, "shelf", c)
            } else if slug_opt.is_some()
                && let Some(&inp) = inputs.get(&pair)
                && !json_bool(inp.get("directImport"))
            {
                let (p, f) = daily_input(&key, inp, mode);
                let c = if p.made { "made" } else { "daily" };
                (p, f, "input", c)
            } else if slug_opt.is_some() && inputs.contains_key(&pair) {
                let (p, f, c) = weekly(&key, &slug, mode, stock);
                (p, f, "input", c)
            } else if made_line.is_some() && !entry.is_some_and(|e| json_i64(e.get("weekly")) != 0)
            {
                let p = StatusPred {
                    made: true,
                    ..Default::default()
                };
                let mut f = Map::new();
                f.insert("use".to_string(), ji(0));
                f.insert("need".to_string(), ji(0));
                f.insert("have".to_string(), ji(stock));
                f.insert("setTo".to_string(), JsonValue::Null);
                f.insert("imp".to_string(), jb(false));
                (p, f, "output", "made")
            } else {
                let (p, f, c) = weekly(&key, &slug, mode, stock);
                (p, f, "depot", c)
            };

            if let Some((iw, il)) = ctx.idle.get(&pair).and_then(|m| m.get(mode)) {
                p.idle = Some(iw.clone());
                p.idle_lvl = Some(il.clone());
            }
            let (st, why, lvl) = supply_status(&p);
            if !is_set_word(st) {
                fields.insert("setTo".to_string(), JsonValue::Null);
            }
            let mut fact = Map::new();
            fact.insert("st".to_string(), js(st));
            fact.insert(
                "why".to_string(),
                why.as_ref()
                    .map(|w| js(w.clone()))
                    .unwrap_or(JsonValue::Null),
            );
            fact.insert("lvl".to_string(), js(lvl));
            fact.insert("role".to_string(), js(role));
            fact.insert("cad".to_string(), js(cad));
            for (k, v) in fields {
                fact.insert(k, v);
            }
            if role == "shelf"
                && st == "idle"
                && why.as_deref() == Some("targetHigh")
                && cad == "daily"
                && let Some(ln) = line
                && let Some(lowered) = lower_target(business, ln, &key, &slug, &fact)
            {
                fact.insert("setTo".to_string(), ji(lowered));
                fact.insert("lowers".to_string(), jb(true));
            }
            if st != "short" {
                fact.shift_remove("catchUp");
            }
            if let Some(ex) = ctx.extra.get(&pair) {
                for (k, v) in ex {
                    fact.insert(k.clone(), v.clone());
                }
            }

            if role == "input"
                && cad != "weekly"
                && let Some(&row) = inputs.get(&pair)
                && row.get("factoryImportSite").is_some_and(|v| !v.is_null())
                && let Some(e) = entry
            {
                let (ip, mut ifields, _icad) = weekly(&key, &slug, mode, stock);
                let (mut ist, mut iwhy, mut ilvl) = supply_status(&ip);
                ifields.shift_remove("imp");
                if json_i64(e.get("weekly")) == 0 && json_i64(e.get("pausedWeekly")) != 0 {
                    if matches!(st, "short" | "noplan")
                        || (st == "stalled" && why.as_deref() == Some("notDrawn"))
                    {
                        let pd = json_f64(row.get("perDay"));
                        let cov = if pd != 0.0 {
                            (stock as f64) / pd
                        } else {
                            LASTS_CAP
                        };
                        ist = "paused";
                        iwhy = Some("order".to_string());
                        ilvl = if cov >= 7.0 { "warn" } else { "critical" }.to_string();
                    } else {
                        ist = "paused";
                        iwhy = Some("topup".to_string());
                        ilvl = "info".to_string();
                    }
                    ifields.insert(
                        "from".to_string(),
                        row.get("from").cloned().unwrap_or(JsonValue::Null),
                    );
                }
                if !is_set_word(ist) {
                    ifields.insert("setTo".to_string(), JsonValue::Null);
                }
                let mut imp_obj = Map::new();
                imp_obj.insert("st".to_string(), js(ist));
                imp_obj.insert("why".to_string(), iwhy.map(js).unwrap_or(JsonValue::Null));
                imp_obj.insert("lvl".to_string(), js(ilvl));
                imp_obj.insert("role".to_string(), js("input"));
                imp_obj.insert("cad".to_string(), js("weekly"));
                for (k, v) in ifields {
                    imp_obj.insert(k, v);
                }
                fact.insert("import".to_string(), JsonValue::Object(imp_obj));
                fact.insert("imp".to_string(), jb(true));
            }

            if mode == "dem"
                && matches!(role, "input" | "depot")
                && let Some(ramp) = ctx.ramp_at.get(&pair)
                && !ramp.is_empty()
            {
                fact.insert(
                    "ramp".to_string(),
                    JsonValue::Array(ramp.iter().map(|&r| ji(r as i64)).collect()),
                );
            }

            if mode == "dem" && ctx.approximate.contains(&pair) {
                let withhold = |f: &mut Map<String, JsonValue>| {
                    f.insert("st".to_string(), js("new"));
                    f.insert("why".to_string(), js("demandApproximate"));
                    f.insert("lvl".to_string(), js("info"));
                    f.insert("demandApproximate".to_string(), jb(true));
                    f.insert("setTo".to_string(), JsonValue::Null);
                    f.insert("lower".to_string(), JsonValue::Null);
                    for field in ["raise", "catchUp", "lowers"] {
                        if f.contains_key(field) {
                            f.insert(field.to_string(), JsonValue::Null);
                        }
                    }
                };
                withhold(&mut fact);
                if let Some(imp) = fact.get_mut("import").and_then(|v| v.as_object_mut()) {
                    withhold(imp);
                }
            }

            by_mode.insert(mode, fact);
        }
        if by_mode.is_empty() {
            continue;
        }
        let mut base = by_mode.remove("cap").unwrap();
        if let Some(dem_map) = by_mode.remove("dem") {
            let dem = mode_changes(&base, &dem_map);
            if !dem.is_empty() {
                base.insert("dem".to_string(), JsonValue::Object(dem));
            }
        }
        facts
            .entry(s_idx.to_string())
            .or_default()
            .insert(slug_out_key, JsonValue::Object(base));
    }

    let mut out = Map::new();
    for s_key in in_order_str(facts.keys().cloned()) {
        if let Some(m) = facts.remove(&s_key) {
            out.insert(s_key, JsonValue::Object(m));
        }
    }
    JsonValue::Object(out)
}
