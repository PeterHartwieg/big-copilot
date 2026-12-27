use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::sync::{Mutex, OnceLock};

use serde_json::{Map, Value as JsonValue};

use super::super::util::{FIT_TIGHT, SUPPLY_MARGIN, py_round};
use super::common::{
    CHAIN_DRAW_PASSES, CHAIN_DRAW_PASSES_LARGE, HAND_ON_PASSES, LEAST_LOAD_STEPS,
    MERGE_SHARE_SLACK, OrderedMap, POLISH_ROUNDS, Pair, ROUTE_POLISH_SITES, RoutedCallback,
    in_order_pairs, in_order_str, json_f64, json_str, py_pair_key,
};
use super::imports::{DropSpec, ImportSupply, WholesaleDeal, import_drop_f64};

pub type EdgesMap = OrderedMap<String, Vec<(String, String, i64)>>;

pub fn plan_dag<FS, FU, FSur>(
    edges: &EdgesMap,
    index: &HashMap<String, usize>,
    supplied: FS,
    uses: FU,
    surplus: FSur,
) -> EdgesMap
where
    FS: Fn(&str, &str) -> bool,
    FU: Fn(&str, &str) -> bool,
    FSur: Fn(&str, &str) -> f64,
{
    let mut by_item: HashMap<String, HashMap<String, HashSet<String>>> = HashMap::new();
    for (source, legs) in edges.iter() {
        if !index.contains_key(source) {
            continue;
        }
        for (dest, item, _target) in legs {
            if index.contains_key(dest) && dest != source {
                by_item
                    .entry(item.clone())
                    .or_default()
                    .entry(source.clone())
                    .or_default()
                    .insert(dest.clone());
            }
        }
    }

    let mut dropped: HashSet<(String, String, String)> = HashSet::new();
    for item in in_order_str(by_item.keys().cloned()) {
        let graph = &by_item[&item];
        let mut order: HashMap<String, usize> = HashMap::new();
        let mut low: HashMap<String, usize> = HashMap::new();
        let mut on: HashSet<String> = HashSet::new();
        let mut stack: Vec<String> = Vec::new();
        let mut comps: Vec<Vec<String>> = Vec::new();
        let mut counter: usize = 0;

        let mut node_set: HashSet<String> = HashSet::new();
        for (s, ds) in graph {
            node_set.insert(s.clone());
            for d in ds {
                node_set.insert(d.clone());
            }
        }
        let nodes = in_order_str(node_set);
        let mut adj_sorted: HashMap<String, Vec<String>> = HashMap::new();
        for (s, ds) in graph {
            adj_sorted.insert(s.clone(), in_order_str(ds.iter().cloned()));
        }

        for root in nodes {
            if order.contains_key(&root) {
                continue;
            }
            let mut work: Vec<(String, usize)> = vec![(root.clone(), 0)];
            order.insert(root.clone(), counter);
            low.insert(root.clone(), counter);
            counter += 1;
            stack.push(root.clone());
            on.insert(root);

            while let Some((node, idx)) = work.last_mut() {
                let node_s = node.clone();
                let neighbors = adj_sorted.get(&node_s).map(|v| v.as_slice()).unwrap_or(&[]);
                let mut advanced = false;
                while *idx < neighbors.len() {
                    let nxt = &neighbors[*idx];
                    *idx += 1;
                    if !order.contains_key(nxt) {
                        order.insert(nxt.clone(), counter);
                        low.insert(nxt.clone(), counter);
                        counter += 1;
                        stack.push(nxt.clone());
                        on.insert(nxt.clone());
                        work.push((nxt.clone(), 0));
                        advanced = true;
                        break;
                    } else if on.contains(nxt) {
                        let o_nxt = order[nxt];
                        let l_node = low.get_mut(&node_s).unwrap();
                        if o_nxt < *l_node {
                            *l_node = o_nxt;
                        }
                    }
                }
                if advanced {
                    continue;
                }
                work.pop();
                let l_node = low[&node_s];
                if let Some((parent, _)) = work.last() {
                    let l_parent = low.get_mut(parent).unwrap();
                    if l_node < *l_parent {
                        *l_parent = l_node;
                    }
                }
                if l_node == order[&node_s] {
                    let mut comp = Vec::new();
                    loop {
                        let top = stack.pop().unwrap();
                        on.remove(&top);
                        let done = top == node_s;
                        comp.push(top);
                        if done {
                            break;
                        }
                    }
                    comps.push(comp);
                }
            }
        }

        for comp in comps {
            if comp.len() < 2 {
                continue;
            }
            let members: HashSet<String> = comp.iter().cloned().collect();
            let mut hops: HashMap<String, usize> = HashMap::new();
            for m in &members {
                if supplied(m, &item) {
                    hops.insert(m.clone(), 0);
                }
            }
            let mut frontier = in_order_str(hops.keys().cloned());
            while !frontier.is_empty() {
                let mut nxt_frontier = Vec::new();
                for m in &frontier {
                    let hm = hops[m];
                    if let Some(ds) = adj_sorted.get(m) {
                        for d in ds {
                            if members.contains(d) && !hops.contains_key(d) {
                                hops.insert(d.clone(), hm + 1);
                                nxt_frontier.push(d.clone());
                            }
                        }
                    }
                }
                frontier = nxt_frontier;
            }

            let mut back: HashMap<String, HashSet<String>> = HashMap::new();
            for m in &members {
                if let Some(ds) = graph.get(m) {
                    for d in ds {
                        if members.contains(d) {
                            back.entry(d.clone()).or_default().insert(m.clone());
                        }
                    }
                }
            }
            let mut dist: HashMap<String, usize> = HashMap::new();
            for m in &members {
                let leaves_comp = graph
                    .get(m)
                    .is_some_and(|ds| ds.iter().any(|d| !members.contains(d)));
                if uses(m, &item) || leaves_comp {
                    dist.insert(m.clone(), 0);
                }
            }
            let mut frontier = in_order_str(dist.keys().cloned());
            while !frontier.is_empty() {
                let mut nxt_frontier = Vec::new();
                for m in &frontier {
                    let dm = dist[m];
                    if let Some(bs) = back.get(m) {
                        for b in in_order_str(bs.iter().cloned()) {
                            if !dist.contains_key(&b) {
                                dist.insert(b.clone(), dm + 1);
                                nxt_frontier.push(b);
                            }
                        }
                    }
                }
                frontier = nxt_frontier;
            }

            let mut rank: HashMap<String, (u8, f64, usize, i64, String)> = HashMap::new();
            for m in &members {
                let r0 = if supplied(m, &item) { 0u8 } else { 1u8 };
                let r1 = -py_round(surplus(m, &item), 6);
                let r2 = hops.get(m).copied().unwrap_or(members.len());
                let r3 = -(dist.get(m).map(|&d| d as i64).unwrap_or(-1));
                rank.insert(m.clone(), (r0, r1, r2, r3, m.clone()));
            }
            let cmp_rank = |a: &(u8, f64, usize, i64, String),
                            b: &(u8, f64, usize, i64, String)|
             -> std::cmp::Ordering {
                a.0.cmp(&b.0)
                    .then_with(|| a.1.total_cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
                    .then_with(|| a.3.cmp(&b.3))
                    .then_with(|| a.4.cmp(&b.4))
            };
            for m in &members {
                if let Some(ds) = graph.get(m) {
                    for d in ds {
                        if members.contains(d)
                            && cmp_rank(&rank[m], &rank[d]) != std::cmp::Ordering::Less
                        {
                            dropped.insert((m.clone(), d.clone(), item.clone()));
                        }
                    }
                }
            }
        }
    }

    if dropped.is_empty() {
        return edges.clone();
    }
    let mut out = OrderedMap::new();
    for (source, legs) in edges.iter() {
        let filtered: Vec<(String, String, i64)> = legs
            .iter()
            .filter(|(d, i, _t)| !dropped.contains(&(source.clone(), d.clone(), i.clone())))
            .cloned()
            .collect();
        out.insert(source.clone(), filtered);
    }
    out
}

pub fn share_out<K: Eq + Hash + Clone>(
    total: f64,
    weights: &OrderedMap<K, f64>,
    caps: &HashMap<K, f64>,
) -> OrderedMap<K, f64> {
    let mut parts: OrderedMap<K, f64> = OrderedMap::new();
    let mut left = total;
    let mut active: OrderedMap<K, f64> = OrderedMap::new();
    for (s, &w) in weights.iter() {
        if w > 0.0 {
            active.insert(s.clone(), w);
        }
    }
    while !active.is_empty() && left > 1e-9 {
        let whole: f64 = active.values().copied().sum();
        let mut over: Vec<K> = Vec::new();
        for (s, &w) in active.iter() {
            if let Some(&cap) = caps.get(s) {
                let already = parts.get(s).copied().unwrap_or(0.0);
                if left * w / whole > cap - already {
                    over.push(s.clone());
                }
            }
        }
        if over.is_empty() {
            for (s, &w) in active.iter() {
                let entry = parts.entry_or_insert_with(s.clone(), || 0.0);
                *entry += left * w / whole;
            }
            break;
        }
        for s in over {
            let already = parts.get(&s).copied().unwrap_or(0.0);
            let room = (caps[&s] - already).max(0.0);
            let entry = parts.entry_or_insert_with(s.clone(), || 0.0);
            *entry += room;
            left -= room;
            active.remove(&s);
        }
    }
    parts
}

pub fn share_with_room<K: Eq + Hash + Clone>(
    total: f64,
    weights: &OrderedMap<K, f64>,
    caps: &HashMap<K, f64>,
    own: f64,
) -> OrderedMap<K, f64> {
    let mut parts = share_out(total, weights, caps);
    let allocated: f64 = parts.values().copied().sum();
    let left = (total - allocated - own).max(0.0);
    let whole: f64 = weights.values().copied().filter(|&w| w > 0.0).sum();
    if left > 1e-9 && whole != 0.0 {
        for (sender, &w) in weights.iter() {
            if w > 0.0 {
                let entry = parts.entry_or_insert_with(sender.clone(), || 0.0);
                *entry += left * w / whole;
            }
        }
    }
    parts
}

pub fn pooled_level(room: f64, wants: &[(f64, f64)]) -> Option<f64> {
    let sum_desired: f64 = wants.iter().map(|&(_, d)| d).sum();
    if sum_desired <= room {
        return None;
    }
    let mut left = room.max(0.0);
    let mut level = 0.0f64;
    let mut open_sites: Vec<(f64, f64, f64)> = wants
        .iter()
        .filter(|&&(share, _)| share > 0.0)
        .map(|&(share, desired)| (desired / share, share, desired))
        .collect();
    open_sites.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.total_cmp(&b.1))
            .then_with(|| a.2.total_cmp(&b.2))
    });
    let mut weight: f64 = open_sites.iter().map(|&(_, s, _)| s).sum();
    for (stop, share, _desired) in open_sites {
        if weight <= 0.0 || left <= stop * weight - level * weight {
            break;
        }
        left -= (stop - level) * weight;
        level = stop;
        weight -= share;
    }
    Some(level + if weight > 0.0 { left / weight } else { 0.0 })
}

pub fn held_levels<S, K, FO>(
    sites: &OrderedMap<S, (f64, OrderedMap<K, f64>, f64)>,
    limits: &HashMap<K, Option<f64>>,
    fixed: &HashMap<K, f64>,
    route_caps: &HashMap<(K, S), f64>,
    order_key: FO,
) -> HashMap<K, f64>
where
    S: Eq + Hash + Clone,
    K: Eq + Hash + Clone,
    FO: Fn(&K) -> String,
{
    let mut shared: OrderedMap<S, (f64, OrderedMap<K, f64>)> = OrderedMap::new();
    for (site, (residual, weights, own)) in sites.iter() {
        let pos_count = weights.values().filter(|&&w| w > 0.0).count();
        if *residual > 0.0 && (*own > 0.0 || pos_count > 1) {
            let mut pos_w = OrderedMap::new();
            for (s, &w) in weights.iter() {
                if w > 0.0 {
                    pos_w.insert(s.clone(), w);
                }
            }
            shared.insert(site.clone(), (*residual, pos_w));
        }
    }
    let mut by_sender: OrderedMap<K, Vec<S>> = OrderedMap::new();
    for (site, (_residual, weights)) in shared.iter() {
        for sender in weights.keys() {
            if limits.get(sender).and_then(|v| *v).is_some() {
                by_sender
                    .entry_or_insert_with(sender.clone(), Vec::new)
                    .push(site.clone());
            }
        }
    }
    let mut ordered_senders: Vec<K> = by_sender.keys().cloned().collect();
    ordered_senders.sort_by_cached_key(&order_key);

    let mut levels: HashMap<K, f64> = HashMap::new();
    for _pass in 0..HAND_ON_PASSES {
        let mut moved = false;
        for sender in &ordered_senders {
            let mut wants = Vec::new();
            for site in &by_sender.get(sender).unwrap()[..] {
                let (residual, weights) = shared.get(site).unwrap();
                let whole: f64 = weights.values().copied().sum();
                let mut caps: HashMap<K, f64> = HashMap::new();
                for (s, &w) in weights.iter() {
                    if s != sender
                        && let Some(&lvl) = levels.get(s)
                    {
                        caps.insert(s.clone(), lvl * residual * w / whole);
                    }
                }
                let mut desired = share_with_room(*residual, weights, &caps, 0.0)
                    .get(sender)
                    .copied()
                    .unwrap_or(0.0);
                if let Some(&rcap) = route_caps.get(&(sender.clone(), site.clone())) {
                    desired = desired.min(rcap);
                }
                wants.push((
                    residual * weights.get(sender).copied().unwrap_or(0.0) / whole,
                    desired,
                ));
            }
            let lim = limits.get(sender).and_then(|v| *v).unwrap_or(0.0);
            let fix = fixed.get(sender).copied().unwrap_or(0.0);
            let level = pooled_level(lim - fix, &wants);
            let was = levels.get(sender).copied();
            match level {
                None => {
                    if was.is_some() {
                        levels.remove(sender);
                        moved = true;
                    }
                }
                Some(lv) => {
                    if was.is_none_or(|w| (lv - w).abs() > 1e-6 * w.max(1.0)) {
                        levels.insert(sender.clone(), lv);
                        moved = true;
                    }
                }
            }
        }
        if !moved {
            break;
        }
    }
    levels
}

pub fn solve_linear(mut rows: Vec<Vec<f64>>, mut rhs: Vec<f64>) -> Vec<f64> {
    let n = rhs.len();
    for col in 0..n {
        let mut pivot = col;
        let mut best_abs = rows[col][col].abs();
        for (r, row) in rows.iter().enumerate().skip(col + 1) {
            let av = row[col].abs();
            if av > best_abs {
                best_abs = av;
                pivot = r;
            }
        }
        if pivot != col {
            rows.swap(col, pivot);
            rhs.swap(col, pivot);
        }
        let head = rows[col][col];
        if head == 0.0 {
            continue;
        }
        for r in (col + 1)..n {
            let factor = rows[r][col] / head;
            if factor != 0.0 {
                let (top_half, bot_half) = rows.split_at_mut(r);
                let top = &top_half[col];
                let row = &mut bot_half[0];
                for c in col..n {
                    row[c] -= factor * top[c];
                }
                rhs[r] -= factor * rhs[col];
            }
        }
    }
    let mut out = vec![0.0; n];
    for col in (0..n).rev() {
        let head = rows[col][col];
        if head != 0.0 {
            let mut sum = 0.0;
            for c in (col + 1)..n {
                sum += rows[col][c] * out[c];
            }
            out[col] = (rhs[col] - sum) / head;
        }
    }
    out
}

pub fn agree_slice(new: &[f64], old: &[f64], rel: f64) -> bool {
    new.iter()
        .zip(old.iter())
        .all(|(&a, &b)| (a - b).abs() <= rel * b.abs().max(1.0))
}

pub fn agree_map(new: &HashMap<String, f64>, old: &HashMap<String, f64>, rel: f64) -> bool {
    old.iter()
        .all(|(k, &b)| (new.get(k).copied().unwrap_or(0.0) - b).abs() <= rel * b.abs().max(1.0))
}

static SAID_ONCE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

pub fn said_once(text: &str) {
    let lock = SAID_ONCE.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = lock.lock()
        && guard.insert(text.to_string())
    {
        eprintln!("{text}");
    }
}

#[derive(Clone, Copy)]
struct FlowEdge {
    a: i32,
    b: usize,
    curve: f64,
    cost: f64,
    up: f64,
}

#[derive(Clone, Copy)]
enum EdgeOwner {
    Made(usize),
    Route(usize),
    None,
}

pub fn least_load_flow(
    draws: &OrderedMap<String, f64>,
    producers: &[(String, f64)],
    routes: &[(String, String, Option<f64>, f64)],
    reach: &OrderedMap<String, f64>,
) -> Option<(Vec<f64>, Vec<f64>)> {
    let total: f64 = draws.values().copied().sum();
    if total <= 0.0 {
        return Some((vec![0.0; producers.len()], vec![0.0; routes.len()]));
    }
    if producers.is_empty() {
        return None;
    }
    let mut at: HashMap<String, usize> = HashMap::new();
    for (i, (site, _)) in draws.iter().enumerate() {
        at.insert(site.clone(), i);
    }
    let mut count = at.len();
    let mut inner: HashMap<String, usize> = HashMap::new();
    for (site, _) in reach.iter() {
        inner.insert(site.clone(), count);
        count += 1;
    }
    let min_cap = producers
        .iter()
        .map(|(_, c)| *c)
        .fold(f64::INFINITY, f64::min);
    let max_cap = producers
        .iter()
        .map(|(_, c)| *c)
        .fold(f64::NEG_INFINITY, f64::max);
    let least = min_cap / total;
    let tie = 1e-5 * total / max_cap;
    let penalty = 4.0 / least + 1.0;

    let mut edges: Vec<FlowEdge> = Vec::new();
    let mut owner: Vec<EdgeOwner> = Vec::new();
    let mut routes_at: HashSet<usize> = HashSet::new();

    for (k, (site, capacity)) in producers.iter().enumerate() {
        edges.push(FlowEdge {
            a: -1,
            b: at[site],
            curve: total / *capacity,
            cost: 0.0,
            up: f64::INFINITY,
        });
        owner.push(EdgeOwner::Made(k));
    }
    for (r, (sender, site, most, weight)) in routes.iter().enumerate() {
        let head = inner.get(site).copied().unwrap_or(at[site]);
        let curve = tie / weight.max(1e-3);
        routes_at.insert(edges.len());
        edges.push(FlowEdge {
            a: at[sender] as i32,
            b: head,
            curve,
            cost: 0.0,
            up: match most {
                None => f64::INFINITY,
                Some(m) => m / total,
            },
        });
        owner.push(EdgeOwner::Route(r));
        if most.is_some() {
            routes_at.insert(edges.len());
            edges.push(FlowEdge {
                a: at[sender] as i32,
                b: head,
                curve,
                cost: penalty,
                up: f64::INFINITY,
            });
            owner.push(EdgeOwner::Route(r));
        }
    }
    for (site, &most) in reach.iter() {
        let i0 = edges.len();
        routes_at.insert(i0);
        routes_at.insert(i0 + 1);
        edges.push(FlowEdge {
            a: inner[site] as i32,
            b: at[site],
            curve: tie,
            cost: 0.0,
            up: most / total,
        });
        edges.push(FlowEdge {
            a: inner[site] as i32,
            b: at[site],
            curve: tie,
            cost: penalty,
            up: f64::INFINITY,
        });
        owner.push(EdgeOwner::None);
        owner.push(EdgeOwner::None);
    }

    let mut need = vec![0.0; count];
    for (site, &drawn) in draws.iter() {
        need[at[site]] = drawn / total;
    }
    let whole: f64 = producers.iter().map(|(_, c)| *c).sum::<f64>() / total;
    let mut price = vec![2.0 / whole; count];

    let point = |pr: &[f64]| -> Vec<f64> {
        edges
            .iter()
            .map(|e| {
                let pa = if e.a < 0 { 0.0 } else { pr[e.a as usize] };
                let pb = pr[e.b];
                (pb - pa - e.cost) / (2.0 * e.curve)
            })
            .collect()
    };
    let flow_at = |z: &[f64]| -> Vec<f64> {
        z.iter()
            .zip(edges.iter())
            .map(|(&v, e)| v.max(0.0).min(e.up))
            .collect()
    };
    let balance = |x: &[f64]| -> Vec<f64> {
        let mut gap = need.clone();
        for (e, &f) in edges.iter().zip(x.iter()) {
            gap[e.b] -= f;
            if e.a >= 0 {
                gap[e.a as usize] += f;
            }
        }
        gap
    };

    let mut converged = false;
    for _step in 0..LEAST_LOAD_STEPS {
        let z = point(&price);
        let x = flow_at(&z);
        let gap = balance(&x);
        let max_gap = gap.iter().map(|g| g.abs()).fold(0.0f64, f64::max);
        if max_gap <= 1e-8 {
            converged = true;
            break;
        }
        let mut rows = vec![vec![0.0; count]; count];
        for (e, &v) in edges.iter().zip(z.iter()) {
            if 0.0 <= v && v <= e.up {
                let k = 1.0 / (2.0 * e.curve);
                rows[e.b][e.b] += k;
                if e.a >= 0 {
                    let au = e.a as usize;
                    rows[au][au] += k;
                    rows[au][e.b] -= k;
                    rows[e.b][au] -= k;
                }
            }
        }
        let max_diag = (0..count)
            .map(|i| rows[i][i])
            .fold(f64::NEG_INFINITY, f64::max);
        let ridge = if max_diag != 0.0 && max_diag.is_finite() {
            1e-12 * max_diag
        } else {
            1e-12
        };
        for (i, row) in rows.iter_mut().enumerate() {
            row[i] += ridge;
        }
        let step = solve_linear(rows, gap);
        let rate: Vec<f64> = edges
            .iter()
            .map(|e| (step[e.b] - if e.a < 0 { 0.0 } else { step[e.a as usize] }) / (2.0 * e.curve))
            .collect();
        let through: Vec<f64> = edges
            .iter()
            .map(|e| step[e.b] - if e.a < 0 { 0.0 } else { step[e.a as usize] })
            .collect();
        let base: f64 = need.iter().zip(step.iter()).map(|(&n, &s)| n * s).sum();

        let slope = |t: f64| -> f64 {
            base - through
                .iter()
                .zip(z.iter())
                .zip(rate.iter())
                .zip(edges.iter())
                .map(|(((&s, &v), &r), e)| s * (v + t * r).max(0.0).min(e.up))
                .sum::<f64>()
        };

        let mut stops: Vec<f64> = Vec::new();
        for ((&v, &r), e) in z.iter().zip(rate.iter()).zip(edges.iter()) {
            if r != 0.0 {
                let t1 = -v / r;
                if t1 > 1e-15 {
                    stops.push(t1);
                }
                if e.up < f64::INFINITY {
                    let t2 = (e.up - v) / r;
                    if t2 > 1e-15 {
                        stops.push(t2);
                    }
                }
            }
        }
        stops.sort_by(f64::total_cmp);
        stops.dedup();
        let mut last_t = 0.0f64;
        let mut last = slope(0.0);
        let mut t_best: Option<f64> = None;
        for t in stops {
            let now = slope(t);
            if now <= 0.0 {
                t_best = Some(if last > now {
                    last_t + last * (t - last_t) / (last - now)
                } else {
                    t
                });
                break;
            }
            last_t = t;
            last = now;
        }
        let tb = match t_best {
            Some(v) => v,
            None => {
                let fall: f64 = through
                    .iter()
                    .zip(z.iter())
                    .zip(rate.iter())
                    .zip(edges.iter())
                    .filter(|&(((_, &v), &r), e)| {
                        let nxt = v + (last_t + 1.0) * r;
                        0.0 < nxt && nxt < e.up
                    })
                    .map(|(((&s, _), &r), _)| s * r)
                    .sum();
                if fall > 0.0 {
                    last_t + last / fall
                } else {
                    last_t.max(1.0)
                }
            }
        };
        for (p, &s) in price.iter_mut().zip(step.iter()) {
            *p += tb * s;
        }
    }
    if !converged {
        return None;
    }

    let mut x = polished(&edges, &need, count, &point(&price), &routes_at, None)?;
    if draws.len() <= ROUTE_POLISH_SITES {
        let mut made_at: OrderedMap<usize, f64> = OrderedMap::new();
        for (e, tag) in owner.iter().enumerate() {
            if matches!(tag, EdgeOwner::Made(_)) {
                made_at.insert(e, x[e]);
            }
        }
        let on_bounds: Vec<f64> = x
            .iter()
            .zip(edges.iter())
            .map(|(&f, e)| {
                if f <= 0.0 {
                    -1.0
                } else if f >= e.up {
                    e.up + 1.0
                } else {
                    f
                }
            })
            .collect();
        let empty_weak = HashSet::new();
        if let Some(routed) = polished(
            &edges,
            &need,
            count,
            &on_bounds,
            &empty_weak,
            Some(&made_at),
        ) {
            let max_g = balance(&routed)
                .into_iter()
                .map(f64::abs)
                .fold(0.0f64, f64::max);
            if max_g <= 1e-9 {
                x = routed;
            }
        }
    }

    let mut made = vec![0.0; producers.len()];
    let mut routed = vec![0.0; routes.len()];
    for (tag, &f) in owner.iter().zip(x.iter()) {
        match tag {
            EdgeOwner::Made(k) => made[*k] += f * total,
            EdgeOwner::Route(r) => routed[*r] += f * total,
            EdgeOwner::None => {}
        }
    }
    Some((made, routed))
}

fn polished(
    edges: &[FlowEdge],
    need: &[f64],
    count: usize,
    z: &[f64],
    weak: &HashSet<usize>,
    pinned: Option<&OrderedMap<usize, f64>>,
) -> Option<Vec<f64>> {
    let mut fixed: OrderedMap<usize, f64> = match pinned {
        Some(p) => p.clone(),
        None => OrderedMap::new(),
    };
    for (e, (edge, &v)) in edges.iter().zip(z.iter()).enumerate() {
        if fixed.contains_key(&e) {
            continue;
        }
        if v < 0.0 {
            fixed.insert(e, 0.0);
        } else if v > edge.up {
            fixed.insert(e, edge.up);
        }
    }
    let has_pinned = pinned.is_some_and(|p| !p.is_empty());
    let give = if let Some(p) = pinned
        && !p.is_empty()
    {
        let max_c = (0..edges.len())
            .filter(|e| !p.contains_key(e))
            .map(|e| 2.0 * edges[e].curve)
            .fold(None, |acc: Option<f64>, v| {
                Some(match acc {
                    None => v,
                    Some(m) => m.max(v),
                })
            })
            .unwrap_or(1.0);
        1e-9 / max_c
    } else {
        0.0
    };

    for _round in 0..POLISH_ROUNDS {
        let free: Vec<usize> = (0..edges.len())
            .filter(|e| !fixed.contains_key(e))
            .collect();
        let n_free = free.len();
        let mut at = HashMap::with_capacity(n_free);
        for (i, &e) in free.iter().enumerate() {
            at.insert(e, i);
        }
        let size = n_free + count;
        let mut rows = vec![vec![0.0; size]; size];
        let mut rhs = vec![0.0; size];
        for &e in &free {
            let edge = edges[e];
            let i = at[&e];
            rows[i][i] = 2.0 * edge.curve * if weak.contains(&e) { 1e-7 } else { 1.0 };
            rows[i][n_free + edge.b] -= 1.0;
            if edge.a >= 0 {
                rows[i][n_free + edge.a as usize] += 1.0;
            }
            rhs[i] = -edge.cost;
        }
        rhs[n_free..(count + n_free)].copy_from_slice(&need[..count]);
        for &e in &free {
            let edge = edges[e];
            let i = at[&e];
            rows[n_free + edge.b][i] += 1.0;
            if edge.a >= 0 {
                rows[n_free + edge.a as usize][i] -= 1.0;
            }
        }
        for (&e, &f) in fixed.iter() {
            let edge = edges[e];
            rhs[n_free + edge.b] -= f;
            if edge.a >= 0 {
                rhs[n_free + edge.a as usize] += f;
            }
        }
        for n in 0..count {
            rows[n_free + n][n_free + n] -= give;
        }
        let mut out = solve_linear(rows.clone(), rhs.clone());
        if give != 0.0 {
            for _refine in 0..3 {
                let mut left: Vec<f64> = rows
                    .iter()
                    .zip(rhs.iter())
                    .map(|(row, &r)| {
                        r - row
                            .iter()
                            .zip(out.iter())
                            .map(|(&c, &v)| c * v)
                            .sum::<f64>()
                    })
                    .collect();
                for n in 0..count {
                    left[n_free + n] -= give * out[n_free + n];
                }
                let delta = solve_linear(rows.clone(), left);
                for (v, d) in out.iter_mut().zip(delta) {
                    *v += d;
                }
            }
        }
        let price = &out[n_free..];
        let mut worst = 1e-9f64;
        let mut mv: Option<(usize, Option<f64>)> = None;
        for &e in &free {
            let f = out[at[&e]];
            let up = edges[e].up;
            if -f > worst {
                worst = -f;
                mv = Some((e, Some(0.0)));
            }
            if f - up > worst {
                worst = f - up;
                mv = Some((e, Some(up)));
            }
        }
        for (&e, &f) in fixed.iter() {
            if let Some(p) = pinned
                && p.contains_key(&e)
            {
                continue;
            }
            let edge = edges[e];
            let curve = edge.curve * if weak.contains(&e) { 1e-7 } else { 1.0 };
            let mut gain = price[edge.b]
                - (if edge.a >= 0 {
                    price[edge.a as usize]
                } else {
                    0.0
                })
                - edge.cost
                - 2.0 * curve * f;
            if has_pinned {
                gain /= 2.0 * curve;
            }
            let test = if f == 0.0 { gain } else { -gain };
            if test > worst {
                worst = gain.abs();
                mv = Some((e, None));
            }
        }
        let Some((e, bound)) = mv else {
            let mut flows = vec![0.0; edges.len()];
            for &e in &free {
                flows[e] = out[at[&e]].max(0.0).min(edges[e].up);
            }
            for (&e, &f) in fixed.iter() {
                flows[e] = f;
            }
            return Some(flows);
        };
        match bound {
            None => {
                fixed.remove(&e);
            }
            Some(b) => {
                fixed.insert(e, b);
            }
        }
    }
    None
}

pub fn max_flow(caps: &OrderedMap<(usize, usize), f64>, source: usize, sink: usize) -> f64 {
    let mut left: HashMap<usize, OrderedMap<usize, f64>> = HashMap::new();
    for (&(a, b), &most) in caps.iter() {
        *left.entry(a).or_default().entry_or_insert_with(b, || 0.0) += most;
        *left.entry(b).or_default().entry_or_insert_with(a, || 0.0) += 0.0;
    }
    let mut total = 0.0f64;
    loop {
        let mut back: HashMap<usize, Option<usize>> = HashMap::new();
        back.insert(source, None);
        let mut queue = VecDeque::new();
        queue.push_back(source);
        while let Some(here) = queue.pop_front() {
            if back.contains_key(&sink) {
                break;
            }
            if let Some(adj) = left.get(&here) {
                for (&there, &room) in adj.iter() {
                    if room > 1e-9 && !back.contains_key(&there) {
                        back.insert(there, Some(here));
                        queue.push_back(there);
                    }
                }
            }
        }
        if !back.contains_key(&sink) {
            return total;
        }
        let mut path = Vec::new();
        let mut node = sink;
        while let Some(prev) = back[&node] {
            path.push((prev, node));
            node = prev;
        }
        let push = path
            .iter()
            .map(|&(a, b)| left[&a].get(&b).copied().unwrap_or(0.0))
            .fold(f64::INFINITY, f64::min);
        if push.is_infinite() {
            return f64::INFINITY;
        }
        for (a, b) in path {
            *left.get_mut(&a).unwrap().get_mut(&b).unwrap() -= push;
            *left.get_mut(&b).unwrap().get_mut(&a).unwrap() += push;
        }
        total += push;
    }
}

#[derive(Clone, Debug)]
pub struct WalkNode {
    pub use_val: f64,
    pub need: f64,
    pub lines: (f64, f64),
    pub sites: (f64, f64),
    pub own: f64,
    pub credit: f64,
    pub supplied: f64,
    pub room: OrderedMap<String, Option<f64>>,
    pub potential: f64,
    pub covered: bool,
    pub inbound: bool,
    pub targets: i64,
    pub reach: i64,
    pub route_targets: HashMap<String, i64>,
    pub senders: Vec<String>,
    pub passing: Vec<String>,
    pub demand: HashMap<String, (f64, f64)>,
    pub brings: HashMap<String, f64>,
    pub asked: OrderedMap<String, (f64, f64)>,
}

pub type WalkMap = OrderedMap<(String, String), WalkNode>;

#[allow(clippy::too_many_arguments)]
pub fn supply_walk(
    index: &HashMap<String, usize>,
    edges_in: &EdgesMap,
    leaves: &HashMap<(String, String), (f64, f64)>,
    eats: &HashMap<(String, String), (f64, f64)>,
    steady: &HashMap<(String, String), f64>,
    drops: &HashMap<(String, String), Vec<DropSpec>>,
    unknown: &HashSet<(String, String)>,
    routed: Option<RoutedCallback<'_>>,
) -> WalkMap {
    let supplied = |site: &str, item: &str| -> bool {
        let n = (site.to_string(), item.to_string());
        drops.get(&n).is_some_and(|v| !v.is_empty())
            || steady.get(&n).copied().unwrap_or(0.0) != 0.0
            || unknown.contains(&n)
    };
    let surplus = |site: &str, item: &str| -> f64 {
        let n = (site.to_string(), item.to_string());
        let brought = drops
            .get(&n)
            .filter(|v| !v.is_empty())
            .map(|v| import_drop_f64(0.0, v) / 7.0)
            .unwrap_or(0.0);
        brought + steady.get(&n).copied().unwrap_or(0.0)
            - eats.get(&n).map(|x| x.1).unwrap_or(0.0)
            - leaves.get(&n).map(|x| x.1).unwrap_or(0.0)
    };
    let edges = plan_dag(
        edges_in,
        index,
        supplied,
        |site, item| {
            let n = (site.to_string(), item.to_string());
            leaves.contains_key(&n) || eats.contains_key(&n)
        },
        surplus,
    );

    let mut senders: HashMap<(String, String), Vec<(String, i64)>> = HashMap::new();
    for (source, legs) in edges.iter() {
        if !index.contains_key(source) {
            continue;
        }
        for (dest, item, target) in legs {
            if index.contains_key(dest) && dest != source {
                senders
                    .entry((dest.clone(), item.clone()))
                    .or_default()
                    .push((source.clone(), *target));
            }
        }
    }

    let mut node_set: HashSet<(String, String)> = HashSet::new();
    node_set.extend(leaves.keys().cloned());
    node_set.extend(eats.keys().cloned());
    node_set.extend(steady.keys().cloned());
    node_set.extend(drops.keys().cloned());
    node_set.extend(senders.keys().cloned());
    for ((_, item), legs) in &senders {
        for (s, _) in legs {
            node_set.insert((s.clone(), item.clone()));
        }
    }
    let ordered_nodes = in_order_pairs(node_set);

    let capable = |sender: &str, item: &str| -> bool {
        supplied(sender, item)
            || senders
                .get(&(sender.to_string(), item.to_string()))
                .is_some_and(|v| !v.is_empty())
    };
    let reach = |n: &(String, String)| -> i64 {
        senders
            .get(n)
            .map(|legs| {
                legs.iter()
                    .filter(|(s, _)| capable(s, &n.1))
                    .map(|(_, t)| *t)
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    };
    let own = |n: &(String, String)| -> f64 {
        let brought = drops
            .get(n)
            .filter(|v| !v.is_empty())
            .map(|v| import_drop_f64(reach(n) as f64, v) / 7.0)
            .unwrap_or(0.0);
        brought + steady.get(n).copied().unwrap_or(0.0)
    };
    let shares = |n: &(String, String)| -> OrderedMap<String, f64> {
        let Some(legs) = senders.get(n) else {
            return OrderedMap::new();
        };
        let able: Vec<&(String, i64)> = legs.iter().filter(|(s, _)| capable(s, &n.1)).collect();
        let chosen: Vec<&(String, i64)> = if able.is_empty() {
            legs.iter().collect()
        } else {
            able
        };
        let total: i64 = chosen.iter().map(|(_, t)| *t).sum();
        let len = chosen.len() as f64;
        let mut weight: OrderedMap<String, f64> = OrderedMap::new();
        for (s, t) in chosen {
            let add = if total != 0 {
                (*t as f64) / (total as f64)
            } else {
                1.0 / len
            };
            *weight.entry_or_insert_with(s.clone(), || 0.0) += add;
        }
        weight
    };

    let mut route_cap: HashMap<(String, String, String), i64> = HashMap::new();
    for (source, legs) in edges.iter() {
        for (dest, item, target) in legs {
            let k = (source.clone(), dest.clone(), item.clone());
            let prev = route_cap.get(&k).copied().unwrap_or(0);
            if *target > prev {
                route_cap.insert(k, *target);
            } else {
                route_cap.entry(k).or_insert(0);
            }
        }
    }

    struct WalkCtx<'a> {
        index: &'a HashMap<String, usize>,
        edges: &'a EdgesMap,
        leaves: &'a HashMap<(String, String), (f64, f64)>,
        eats: &'a HashMap<(String, String), (f64, f64)>,
        senders: &'a HashMap<(String, String), Vec<(String, i64)>>,
        drops: &'a HashMap<(String, String), Vec<DropSpec>>,
        steady: &'a HashMap<(String, String), f64>,
        unknown: &'a HashSet<(String, String)>,
        route_cap: &'a HashMap<(String, String, String), i64>,
        routed: Option<RoutedCallback<'a>>,
        scale: HashMap<(String, String), f64>,
        need_memo: HashMap<(String, String), (f64, f64, f64, f64)>,
        asked: HashMap<(String, String), OrderedMap<String, (f64, f64)>>,
        asked_raw: HashMap<(String, String), HashMap<String, f64>>,
        portions: HashMap<(String, String), HashMap<String, f64>>,
        residual_at: OrderedMap<(String, String), f64>,
        solved_at: HashSet<(String, String)>,
    }

    impl<'a> WalkCtx<'a> {
        fn supplied(&self, site: &str, item: &str) -> bool {
            let n = (site.to_string(), item.to_string());
            self.drops.get(&n).is_some_and(|v| !v.is_empty())
                || self.steady.get(&n).copied().unwrap_or(0.0) != 0.0
                || self.unknown.contains(&n)
        }

        fn capable(&self, sender: &str, item: &str) -> bool {
            self.supplied(sender, item)
                || self
                    .senders
                    .get(&(sender.to_string(), item.to_string()))
                    .is_some_and(|v| !v.is_empty())
        }

        fn reach(&self, n: &(String, String)) -> i64 {
            self.senders
                .get(n)
                .map(|legs| {
                    legs.iter()
                        .filter(|(s, _)| self.capable(s, &n.1))
                        .map(|(_, t)| *t)
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0)
        }

        fn own(&self, n: &(String, String)) -> f64 {
            let brought = self
                .drops
                .get(n)
                .filter(|v| !v.is_empty())
                .map(|v| import_drop_f64(self.reach(n) as f64, v) / 7.0)
                .unwrap_or(0.0);
            brought + self.steady.get(n).copied().unwrap_or(0.0)
        }

        fn shares(&self, n: &(String, String)) -> OrderedMap<String, f64> {
            let Some(legs) = self.senders.get(n) else {
                return OrderedMap::new();
            };
            let able: Vec<&(String, i64)> =
                legs.iter().filter(|(s, _)| self.capable(s, &n.1)).collect();
            let chosen: Vec<&(String, i64)> = if able.is_empty() {
                legs.iter().collect()
            } else {
                able
            };
            let total: i64 = chosen.iter().map(|(_, t)| *t).sum();
            let len = chosen.len() as f64;
            let mut weight: OrderedMap<String, f64> = OrderedMap::new();
            for (s, t) in chosen {
                let add = if total != 0 {
                    (*t as f64) / (total as f64)
                } else {
                    1.0 / len
                };
                *weight.entry_or_insert_with(s.clone(), || 0.0) += add;
            }
            weight
        }

        fn portion(&self, d: &(String, String), need: f64) -> HashMap<String, f64> {
            if let Some(rfn) = self.routed
                && let Some(solved) = rfn(&d.0, &d.1)
            {
                return solved;
            }
            let weights = self.shares(d);
            if need <= 0.0 {
                return weights.into_iter().collect();
            }
            let mut caps: HashMap<String, f64> = HashMap::new();
            for (s, &w) in weights.iter() {
                if let Some(&sc) = self.scale.get(&(s.clone(), d.1.clone())) {
                    caps.insert(s.clone(), sc * need * w);
                }
            }
            let parts = share_with_room(need, &weights, &caps, self.own(d));
            parts
                .into_iter()
                .map(|(s, part)| (s, part / need))
                .collect()
        }

        fn total(
            &mut self,
            n: &(String, String),
            seen: &HashSet<(String, String)>,
        ) -> (f64, f64, f64, f64) {
            if let Some(&res) = self.need_memo.get(n) {
                return res;
            }
            if seen.contains(n) {
                return (0.0, 0.0, 0.0, 0.0);
            }
            let (key, item) = n;
            let (mut lu, mut ln) = self.eats.get(n).copied().unwrap_or((0.0, 0.0));
            let (mut su, mut sn) = self.leaves.get(n).copied().unwrap_or((0.0, 0.0));
            let dests: Vec<String> = {
                let set: HashSet<String> = self
                    .edges
                    .get(key)
                    .map(|legs| {
                        legs.iter()
                            .filter(|(_, it, _)| it == item)
                            .map(|(d, _, _)| d.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                in_order_str(set)
            };
            let mut next_seen = seen.clone();
            next_seen.insert(n.clone());
            for dest in dests {
                if &dest == key || !self.index.contains_key(&dest) || !self.index.contains_key(key)
                {
                    continue;
                }
                let d = (dest.clone(), item.clone());
                let (dlu, dln, dsu, dsn) = self.total(&d, &next_seen);
                let dneed = dln + dsn;
                if dneed <= 0.0 {
                    continue;
                }
                if !self.portions.contains_key(&d) {
                    self.residual_at.insert(d.clone(), dneed);
                    let p = self.portion(&d, dneed);
                    self.portions.insert(d.clone(), p);
                    if let Some(rfn) = self.routed
                        && rfn(&d.0, &d.1).is_some()
                    {
                        self.solved_at.insert(d.clone());
                    }
                }
                let mut f = self.portions[&d].get(key).copied().unwrap_or(0.0);
                self.asked_raw
                    .entry(n.clone())
                    .or_default()
                    .insert(dest.clone(), dneed * f);
                let cap = self
                    .route_cap
                    .get(&(key.clone(), dest.clone(), item.clone()))
                    .copied()
                    .unwrap_or(0);
                if cap > 0 && dneed * f > (cap as f64) && self.supplied(&dest, item) {
                    f *= (cap as f64) / (dneed * f);
                }
                self.asked
                    .entry(n.clone())
                    .or_default()
                    .insert(dest, ((dlu + dsu) * f, dneed * f));
                lu += dlu * f;
                ln += dln * f;
                su += dsu * f;
                sn += dsn * f;
            }
            let res = (lu, ln, su, sn);
            self.need_memo.insert(n.clone(), res);
            res
        }

        fn alone(&self, d: &(String, String)) -> bool {
            self.own(d) <= 0.0 && self.shares(d).values().filter(|&&w| w > 0.0).count() <= 1
        }

        fn has(
            &self,
            sender_node: &(String, String),
            memo: &mut HashMap<(String, String), Option<f64>>,
            seen: &HashSet<(String, String)>,
        ) -> Option<f64> {
            if let Some(&res) = memo.get(sender_node) {
                return res;
            }
            if self.unknown.contains(sender_node) || seen.contains(sender_node) {
                return None;
            }
            let (key, item) = sender_node;
            let own_need = self.eats.get(sender_node).map(|x| x.1).unwrap_or(0.0)
                + self.leaves.get(sender_node).map(|x| x.1).unwrap_or(0.0);
            let mut inbound = 0.0f64;
            let sources: Vec<String> = {
                let set: HashSet<String> = self
                    .senders
                    .get(sender_node)
                    .map(|legs| legs.iter().map(|(s, _)| s.clone()).collect())
                    .unwrap_or_default();
                in_order_str(set)
            };
            let mut next_seen = seen.clone();
            next_seen.insert(sender_node.clone());
            for source in sources {
                if !self.capable(&source, item) {
                    continue;
                }
                let src_node = (source.clone(), item.clone());
                let Some(there) = self.has(&src_node, memo, &next_seen) else {
                    memo.insert(sender_node.clone(), None);
                    return None;
                };
                let mut first: HashMap<String, f64> = HashMap::new();
                if let Some(a_map) = self.asked.get(&src_node) {
                    for (dest, &(_, need)) in a_map.iter() {
                        if self.alone(&(dest.clone(), item.clone())) {
                            first.insert(dest.clone(), need);
                        }
                    }
                }
                let other: f64 = first
                    .iter()
                    .filter(|(dest, _)| *dest != key)
                    .map(|(_, &need)| need)
                    .sum();
                let mine = first.get(key).copied().unwrap_or(0.0);
                let mut bring = if first.contains_key(key) && other + mine > there && there > 0.0 {
                    there * mine / (other + mine)
                } else {
                    let mut b = (there - other).max(0.0);
                    if self.solved_at.contains(sender_node) {
                        let asked_need = self
                            .asked
                            .get(&src_node)
                            .and_then(|m| m.get(key))
                            .map(|x| x.1)
                            .unwrap_or(0.0);
                        b = b.min(asked_need);
                    } else if !first.contains_key(key)
                        && let Some(&sc) = self.scale.get(&src_node)
                        && let Some(&res) = self.residual_at.get(sender_node)
                    {
                        let sh = self
                            .shares(sender_node)
                            .get(&source)
                            .copied()
                            .unwrap_or(0.0);
                        b = b.min(sc * res * sh);
                    }
                    b
                };
                let target = self
                    .route_cap
                    .get(&(source.clone(), key.clone(), item.clone()))
                    .copied()
                    .unwrap_or(0);
                if target > 0 {
                    bring = bring.min(target as f64);
                }
                inbound += bring;
            }
            if self.senders.get(sender_node).is_some_and(|v| !v.is_empty()) {
                inbound = inbound.min(self.reach(sender_node) as f64);
            }
            let val = (self.own(sender_node) + inbound - own_need).max(0.0);
            memo.insert(sender_node.clone(), Some(val));
            Some(val)
        }
    }

    let mut ctx = WalkCtx {
        index,
        edges: &edges,
        leaves,
        eats,
        senders: &senders,
        drops,
        steady,
        unknown,
        route_cap: &route_cap,
        routed,
        scale: HashMap::new(),
        need_memo: HashMap::new(),
        asked: HashMap::new(),
        asked_raw: HashMap::new(),
        portions: HashMap::new(),
        residual_at: OrderedMap::new(),
        solved_at: HashSet::new(),
    };

    let empty_seen: HashSet<(String, String)> = HashSet::new();
    let mut last_limits: HashMap<(String, String), f64> = HashMap::new();
    for _pass in 0..HAND_ON_PASSES {
        for n in &ordered_nodes {
            ctx.total(n, &empty_seen);
        }
        let mut sites: OrderedMap<Pair, (f64, OrderedMap<Pair, f64>, f64)> = OrderedMap::new();
        let mut limits: HashMap<Pair, Option<f64>> = HashMap::new();
        let mut fixed: HashMap<Pair, f64> = HashMap::new();
        let mut caps_at: HashMap<(Pair, Pair), f64> = HashMap::new();
        let mut through: HashMap<Pair, Option<f64>> = HashMap::new();

        for (d, &need) in ctx.residual_at.iter() {
            if !ctx.solved_at.contains(d) {
                let sh = ctx.shares(d);
                let mut wmap: OrderedMap<(String, String), f64> = OrderedMap::new();
                for (s, &w) in sh.iter() {
                    wmap.insert((s.clone(), d.1.clone()), w);
                }
                sites.insert(d.clone(), (need, wmap, ctx.own(d)));
            }
        }

        let asked_keys = in_order_pairs(ctx.asked.keys().cloned());
        for n in &asked_keys {
            let mut lim = ctx.has(n, &mut through, &empty_seen);
            if ctx.senders.get(n).is_some_and(|v| !v.is_empty())
                && let (Some(v), Some(&prev)) = (lim, last_limits.get(n))
            {
                lim = Some((v + prev) / 2.0);
            }
            limits.insert(n.clone(), lim);
            if let Some(a_map) = ctx.asked.get(n) {
                for (dest, &(_use, need)) in a_map.iter() {
                    let d = (dest.clone(), n.1.clone());
                    if ctx.solved_at.contains(&d) {
                        *fixed.entry(n.clone()).or_insert(0.0) += need;
                    } else if ctx.own(&d) > 0.0
                        || ctx.shares(&d).values().filter(|&&w| w > 0.0).count() > 1
                    {
                        let cap = ctx
                            .route_cap
                            .get(&(n.0.clone(), dest.clone(), n.1.clone()))
                            .copied()
                            .unwrap_or(0);
                        if cap > 0 && ctx.supplied(dest, &n.1) {
                            caps_at.insert((n.clone(), d), cap as f64);
                        }
                    } else {
                        *fixed.entry(n.clone()).or_insert(0.0) += need;
                    }
                }
            }
        }
        let levels = held_levels(&sites, &limits, &fixed, &caps_at, |(a, b)| {
            py_pair_key(a, b)
        });
        let moved = limits.iter().any(|(n, v)| {
            v.is_some_and(|val| {
                ctx.senders.get(n).is_some_and(|s| !s.is_empty())
                    && last_limits
                        .get(n)
                        .is_some_and(|&prev| (val - prev).abs() > 1e-6 * val.max(1.0))
            })
        });
        last_limits = limits
            .into_iter()
            .filter_map(|(n, v)| v.map(|val| (n, val)))
            .collect();
        let keys_diff =
            levels.len() != ctx.scale.len() || levels.keys().any(|k| !ctx.scale.contains_key(k));
        let vals_diff = !keys_diff
            && levels
                .iter()
                .any(|(n, &lv)| (lv - ctx.scale[n]).abs() > 1e-6 * ctx.scale[n].max(1.0));
        let changed = moved || keys_diff || vals_diff;
        ctx.scale = levels;
        if !changed {
            break;
        }
        ctx.need_memo.clear();
        ctx.asked.clear();
        ctx.asked_raw.clear();
        ctx.portions.clear();
    }

    for n in &ordered_nodes {
        ctx.total(n, &empty_seen);
    }

    type AskedByNode = HashMap<Pair, OrderedMap<String, (f64, f64)>>;
    type SharesFn<'a> = &'a dyn Fn(&Pair) -> OrderedMap<String, f64>;
    type OutMemoMap = HashMap<Pair, HashMap<String, (f64, f64, f64)>>;

    struct SpareCtx<'a> {
        index: &'a HashMap<String, usize>,
        edges: &'a EdgesMap,
        leaves: &'a HashMap<Pair, (f64, f64)>,
        eats: &'a HashMap<Pair, (f64, f64)>,
        senders: &'a HashMap<Pair, Vec<(String, i64)>>,
        unknown: &'a HashSet<Pair>,
        asked: &'a AskedByNode,
        asked_raw: &'a HashMap<Pair, HashMap<String, f64>>,
        portions: &'a HashMap<Pair, HashMap<String, f64>>,
        need_memo: &'a HashMap<Pair, (f64, f64, f64, f64)>,
        own_fn: &'a dyn Fn(&Pair) -> f64,
        reach_fn: &'a dyn Fn(&Pair) -> i64,
        shares_fn: SharesFn<'a>,
        spare_memo: HashMap<Pair, Option<f64>>,
        out_memo: OutMemoMap,
    }

    impl<'a> SpareCtx<'a> {
        fn spare(&mut self, n: &(String, String), seen: &HashSet<(String, String)>) -> Option<f64> {
            if let Some(&res) = self.spare_memo.get(n) {
                return res;
            }
            if seen.contains(n) {
                return Some(0.0);
            }
            let (key, item) = n;
            let mut next_seen = seen.clone();
            next_seen.insert(n.clone());
            let srcs: Vec<String> = {
                let set: HashSet<String> = self
                    .senders
                    .get(n)
                    .map(|legs| legs.iter().map(|(s, _)| s.clone()).collect())
                    .unwrap_or_default();
                in_order_str(set)
            };
            let mut in_sum = 0.0f64;
            for s in srcs {
                let sent = self.sends(&s, item, &next_seen);
                in_sum += sent.get(key).map(|x| x.0).unwrap_or(0.0);
            }
            let inbound = ((self.reach_fn)(n) as f64).min(in_sum);
            let (_, ln) = self.eats.get(n).copied().unwrap_or((0.0, 0.0));
            let (_, sn) = self.leaves.get(n).copied().unwrap_or((0.0, 0.0));
            let own_v = (self.own_fn)(n);
            let res = if self.unknown.contains(n) && own_v == 0.0 && inbound == 0.0 {
                None
            } else {
                Some(own_v + inbound - ln - sn)
            };
            self.spare_memo.insert(n.clone(), res);
            res
        }

        fn sends(
            &mut self,
            source: &str,
            item: &str,
            seen: &HashSet<(String, String)>,
        ) -> HashMap<String, (f64, f64, f64)> {
            let s_node = (source.to_string(), item.to_string());
            if let Some(res) = self.out_memo.get(&s_node) {
                return res.clone();
            }
            let mut legs: OrderedMap<String, i64> = OrderedMap::new();
            if let Some(edge_list) = self.edges.get(source) {
                for (dest, it, target) in edge_list {
                    if it == item && self.index.contains_key(dest) && dest != source {
                        let prev = legs.get(dest).copied().unwrap_or(0);
                        legs.insert(dest.clone(), prev.max(*target));
                    }
                }
            }
            let mut want: HashMap<String, f64> = HashMap::new();
            let mut raw: HashMap<String, f64> = HashMap::new();
            let mut whole: HashMap<String, f64> = HashMap::new();
            for (d, _) in legs.iter() {
                want.insert(
                    d.clone(),
                    self.asked
                        .get(&s_node)
                        .and_then(|m| m.get(d))
                        .map(|x| x.1)
                        .unwrap_or(0.0),
                );
                raw.insert(
                    d.clone(),
                    self.asked_raw
                        .get(&s_node)
                        .and_then(|m| m.get(d))
                        .copied()
                        .unwrap_or(0.0),
                );
                let dn = (d.clone(), item.to_string());
                let t_dn = self
                    .need_memo
                    .get(&dn)
                    .copied()
                    .unwrap_or((0.0, 0.0, 0.0, 0.0));
                let share_f = match self.portions.get(&dn) {
                    Some(p) => p.get(source).copied().unwrap_or(0.0),
                    None => (self.shares_fn)(&dn).get(source).copied().unwrap_or(0.0),
                };
                whole.insert(d.clone(), (t_dn.1 + t_dn.3) * share_f);
            }
            let have_opt = self.spare(&s_node, seen);
            let mut result: HashMap<String, (f64, f64, f64)> = HashMap::new();
            match have_opt {
                None => {
                    for (d, &target) in legs.iter() {
                        let t = target as f64;
                        result.insert(d.clone(), (t.min(want[d]), raw[d], t.min(whole[d])));
                    }
                }
                Some(h) => {
                    let have = h.max(0.0);
                    let asks: f64 = legs.keys().map(|d| want[d]).sum();
                    let ratio = if asks <= 0.0 {
                        1.0
                    } else {
                        (have / asks).min(1.0)
                    };
                    let mut credit: HashMap<String, f64> = HashMap::new();
                    for (d, &target) in legs.iter() {
                        credit.insert(d.clone(), (target as f64).min(want[d] * ratio));
                    }
                    let credit_sum: f64 = legs.keys().map(|d| credit[d]).sum();
                    let left = (have - credit_sum).max(0.0);
                    let mut lack: HashMap<String, f64> = HashMap::new();
                    for (d, &target) in legs.iter() {
                        lack.insert(
                            d.clone(),
                            ((target as f64).min(whole[d]) - credit[d]).max(0.0),
                        );
                    }
                    let lacking: f64 = legs.keys().map(|d| lack[d]).sum();
                    let extra = if lacking <= 0.0 {
                        1.0
                    } else {
                        (left / lacking).min(1.0)
                    };
                    let raws: f64 = legs.keys().map(|d| raw[d]).sum();
                    let could = if raws <= 0.0 {
                        1.0
                    } else {
                        (have / raws).min(1.0)
                    };
                    for d in legs.keys() {
                        result.insert(
                            d.clone(),
                            (credit[d], raw[d] * could, credit[d] + lack[d] * extra),
                        );
                    }
                }
            }
            if seen.is_empty() || !seen.contains(&s_node) {
                self.out_memo.insert(s_node, result.clone());
            }
            result
        }
    }

    let mut sctx = SpareCtx {
        index,
        edges: &edges,
        leaves,
        eats,
        senders: &senders,
        unknown,
        asked: &ctx.asked,
        asked_raw: &ctx.asked_raw,
        portions: &ctx.portions,
        need_memo: &ctx.need_memo,
        own_fn: &own,
        reach_fn: &reach,
        shares_fn: &shares,
        spare_memo: HashMap::new(),
        out_memo: HashMap::new(),
    };

    let mut out = OrderedMap::new();
    for n in &ordered_nodes {
        let (lu, ln, su, sn) = ctx
            .need_memo
            .get(n)
            .copied()
            .unwrap_or((0.0, 0.0, 0.0, 0.0));
        let legs = senders.get(n).map(|v| v.as_slice()).unwrap_or(&[]);
        let unique_senders =
            in_order_str(legs.iter().map(|(s, _)| s.clone()).collect::<HashSet<_>>());
        let mut from_each: OrderedMap<String, (f64, f64, f64)> = OrderedMap::new();
        for s in &unique_senders {
            let sent = sctx.sends(s, &n.1, &empty_seen);
            let g = sent.get(&n.0).copied().unwrap_or((0.0, 0.0, 0.0));
            from_each.insert(s.clone(), g);
        }
        let use_val = lu + su;
        let top = reach(n);
        let pot_sum: f64 = from_each.values().map(|g| g.2).sum();
        let potential = (top as f64).min(pot_sum);
        let covered = !legs.is_empty() && use_val > 0.0 && potential >= use_val * (1.0 - FIT_TIGHT);
        let br_sum: f64 = from_each.values().map(|g| g.0).sum();
        let mut brings_total = (top as f64).min(br_sum);
        if covered {
            brings_total = brings_total.max(potential.min(ln + sn));
        }
        let supplied_sum: f64 = from_each.values().map(|g| g.1).sum();
        let mut room: OrderedMap<String, Option<f64>> = OrderedMap::new();
        for s in &unique_senders {
            let sp_node = (s.clone(), n.1.clone());
            let sp = sctx.spare(&sp_node, &empty_seen);
            let r = sp.map(|v| {
                let other_asks: f64 = ctx
                    .asked
                    .get(&sp_node)
                    .map(|m| m.iter().filter(|(d, _)| *d != &n.0).map(|(_, a)| a.1).sum())
                    .unwrap_or(0.0);
                (v - other_asks).max(0.0)
            });
            room.insert(s.clone(), r);
        }
        let mut route_targets: HashMap<String, i64> = HashMap::new();
        for (s, t) in legs {
            let e = route_targets.entry(s.clone()).or_insert(0);
            if *t > *e {
                *e = *t;
            }
        }
        let passing = in_order_str(
            legs.iter()
                .filter(|(s, _)| !capable(s, &n.1))
                .map(|(s, _)| s.clone())
                .collect::<HashSet<_>>(),
        );
        let mut demand_map: HashMap<String, (f64, f64)> = HashMap::new();
        for (s, _) in legs {
            let sp_node = (s.clone(), n.1.clone());
            let a = ctx
                .asked
                .get(&sp_node)
                .and_then(|m| m.get(&n.0))
                .copied()
                .unwrap_or((0.0, 0.0));
            demand_map.insert(s.clone(), a);
        }
        let brings_map: HashMap<String, f64> =
            from_each.iter().map(|(s, g)| (s.clone(), g.0)).collect();
        let asked_map = ctx.asked.get(n).cloned().unwrap_or_default();
        let reach_all = legs.iter().map(|(_, t)| *t).max().unwrap_or(0);
        out.insert(
            n.clone(),
            WalkNode {
                use_val,
                need: ln + sn,
                lines: (lu, ln),
                sites: (su, sn),
                own: own(n),
                credit: brings_total,
                supplied: supplied_sum,
                room,
                potential,
                covered,
                inbound: !legs.is_empty(),
                targets: top,
                reach: reach_all,
                route_targets,
                senders: unique_senders,
                passing,
                demand: demand_map,
                brings: brings_map,
                asked: asked_map,
            },
        );
    }
    out
}

pub struct DemEats<'a> {
    pub recipes: &'a Map<String, JsonValue>,
    pub specs: &'a HashMap<String, Vec<(String, i64)>>,
    pub capacity_at: &'a HashMap<String, HashMap<String, f64>>,
    pub resolve: &'a dyn Fn(&JsonValue) -> String,
    pub dem_made: HashMap<(String, String, bool), Option<f64>>,
}

impl<'a> DemEats<'a> {
    pub fn lines_share(&mut self, sizing: &mut DemandSizing<'_>, key: &str, slug: &str) -> f64 {
        sizing.made_share(key, slug, Some(self)).unwrap_or(1.0)
    }

    pub fn dem_output(
        &mut self,
        sizing: &mut DemandSizing<'_>,
        key: &str,
        slug: &str,
        selling: bool,
    ) -> f64 {
        let cap = self
            .capacity_at
            .get(key)
            .and_then(|m| m.get(slug))
            .copied()
            .unwrap_or(0.0);
        let idle = if selling { 0.0 } else { cap };
        let memo_key = (key.to_string(), slug.to_string(), selling);
        if let Some(&got) = self.dem_made.get(&memo_key) {
            return got.unwrap_or(idle);
        }
        self.dem_made.insert(memo_key.clone(), None);
        let shelves = if selling { "sales" } else { "dem" };
        let (d, _) = sizing.demand(key, slug, &HashSet::new(), Some(self), true, shelves);
        let sh = self.lines_share(sizing, key, slug);
        let wanted = d * sh;
        let val = if wanted > 0.0 { cap.min(wanted) } else { idle };
        self.dem_made.insert(memo_key, Some(val));
        val
    }

    pub fn eval(
        &mut self,
        sizing: &mut DemandSizing<'_>,
        site: &str,
        item: &str,
        selling: bool,
    ) -> f64 {
        let mut total = 0.0f64;
        let Some(site_specs) = self.specs.get(site) else {
            return 0.0;
        };
        let specs_copy: Vec<(String, i64)> = site_specs.clone();
        for (slug, n) in specs_copy {
            let per: f64 = self
                .recipes
                .get(&slug)
                .and_then(|r| r.get("ingredients"))
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter(|ing| (self.resolve)(ing) == item)
                        .map(|ing| json_f64(ing.get("per")))
                        .sum()
                })
                .unwrap_or(0.0);
            let cap_site = self
                .capacity_at
                .get(site)
                .and_then(|m| m.get(&slug))
                .copied()
                .unwrap_or(0.0);
            if per != 0.0 && cap_site != 0.0 {
                let out_v = self.dem_output(sizing, site, &slug, selling);
                total += (n as f64) * per * 24.0 * out_v / cap_site;
            }
        }
        total
    }
}

pub struct DemandEnds {
    pub sold_dem: HashMap<String, HashMap<String, f64>>,
    pub sold_measured: HashMap<String, HashMap<String, f64>>,
    pub ramping: HashSet<String>,
    pub sold_sales: HashMap<String, HashMap<String, f64>>,
}

type DrawnKey = (String, String, bool, bool, &'static str);
type SplitMap = HashMap<String, Option<f64>>;
type SplitPassSnap = (HashMap<String, f64>, Vec<f64>, HashMap<String, f64>);

pub struct DemandSizing<'a> {
    pub index: &'a HashMap<String, usize>,
    pub raw_edges: &'a EdgesMap,
    pub leaves: &'a HashMap<Pair, (f64, f64)>,
    pub imports: &'a OrderedMap<Pair, ImportSupply>,
    pub wholesale: &'a OrderedMap<Pair, WholesaleDeal>,
    pub drops: &'a HashMap<Pair, Vec<DropSpec>>,
    pub sold_dem: HashMap<String, HashMap<String, f64>>,
    pub sold_measured: HashMap<String, HashMap<String, f64>>,
    pub ramping: HashSet<String>,
    pub sold_sales: HashMap<String, HashMap<String, f64>>,
    pub graph_edges: EdgesMap,
    pub graph_share: OrderedMap<Pair, OrderedMap<String, f64>>,
    pub made_cap: HashMap<Pair, f64>,
    pub unread_pairs: HashSet<Pair>,
    pub looped: HashSet<String>,
    pub drawn: HashMap<DrawnKey, (f64, BTreeSet<usize>)>,
    pub levels_at: HashMap<(String, bool), HashMap<String, f64>>,
    pub split_at: HashMap<(String, bool), Option<SplitMap>>,
    pub chain_at: HashMap<(String, String, bool), (Vec<String>, f64)>,
    pub group_at: HashMap<(String, String, bool), BTreeSet<String>>,
    pub routed_at: HashMap<(String, String, bool), HashMap<String, f64>>,
    pub sent_at: HashMap<(String, String, bool), HashMap<String, f64>>,
    pub unsettled: HashSet<(String, bool)>,
}

impl<'a> DemandSizing<'a> {
    pub fn new(
        index: &'a HashMap<String, usize>,
        raw_edges: &'a EdgesMap,
        leaves: &'a HashMap<(String, String), (f64, f64)>,
        imports: &'a OrderedMap<(String, String), ImportSupply>,
        wholesale: &'a OrderedMap<(String, String), WholesaleDeal>,
        drops: &'a HashMap<(String, String), Vec<DropSpec>>,
        ends: DemandEnds,
    ) -> Self {
        let mut s = Self {
            index,
            raw_edges,
            leaves,
            imports,
            wholesale,
            drops,
            sold_dem: ends.sold_dem,
            sold_measured: ends.sold_measured,
            ramping: ends.ramping,
            sold_sales: ends.sold_sales,
            graph_edges: OrderedMap::new(),
            graph_share: OrderedMap::new(),
            made_cap: HashMap::new(),
            unread_pairs: HashSet::new(),
            looped: HashSet::new(),
            drawn: HashMap::new(),
            levels_at: HashMap::new(),
            split_at: HashMap::new(),
            chain_at: HashMap::new(),
            group_at: HashMap::new(),
            routed_at: HashMap::new(),
            sent_at: HashMap::new(),
            unsettled: HashSet::new(),
        };
        s.set_made(HashMap::new(), HashSet::new(), HashSet::new());
        s
    }

    pub fn is_made(&self, site: &str, item: &str) -> bool {
        let n = (site.to_string(), item.to_string());
        self.made_cap.get(&n).copied().unwrap_or(0.0) > 0.0 || self.unread_pairs.contains(&n)
    }

    pub fn makes_amt(&self, site: &str, item: &str) -> f64 {
        self.made_cap
            .get(&(site.to_string(), item.to_string()))
            .copied()
            .unwrap_or(0.0)
    }

    pub fn own_supply(&self, site: &str, item: &str) -> Option<f64> {
        let n = (site.to_string(), item.to_string());
        let brought = self
            .imports
            .get(&n)
            .map(|s| s.weekly as f64 / 7.0)
            .unwrap_or(0.0)
            + self
                .wholesale
                .get(&n)
                .map(|w| w.weekly as f64 / 7.0)
                .unwrap_or(0.0);
        if self.is_made(site, item) {
            let making = self.makes_amt(site, item);
            if making != 0.0 {
                Some(making + brought)
            } else {
                None
            }
        } else if self.imports.contains_key(&n) || self.wholesale.contains_key(&n) {
            Some(brought)
        } else {
            None
        }
    }

    pub fn set_made(
        &mut self,
        made_cap: HashMap<(String, String), f64>,
        unread_pairs: HashSet<(String, String)>,
        looped: HashSet<String>,
    ) {
        self.made_cap = made_cap;
        self.unread_pairs = unread_pairs;
        self.looped = looped;

        let supplied = |site: &str, item: &str| -> bool {
            let n = (site.to_string(), item.to_string());
            self.drops.contains_key(&n)
                || self.wholesale.contains_key(&n)
                || self.is_made(site, item)
        };
        let surplus = |site: &str, item: &str| -> f64 {
            let n = (site.to_string(), item.to_string());
            let own = self
                .imports
                .get(&n)
                .map(|s| s.weekly as f64 / 7.0)
                .unwrap_or(0.0)
                + self
                    .wholesale
                    .get(&n)
                    .map(|w| w.weekly as f64 / 7.0)
                    .unwrap_or(0.0)
                + self.makes_amt(site, item);
            own - self.leaves.get(&n).map(|x| x.1).unwrap_or(0.0)
        };
        let cut = plan_dag(
            self.raw_edges,
            self.index,
            supplied,
            |site, item| {
                self.leaves
                    .contains_key(&(site.to_string(), item.to_string()))
            },
            surplus,
        );
        let mut senders: OrderedMap<(String, String), Vec<(String, i64)>> = OrderedMap::new();
        for (source, legs) in cut.iter() {
            if !self.index.contains_key(source) {
                continue;
            }
            for (dest, item, amount) in legs {
                if self.index.contains_key(dest) && dest != source {
                    senders
                        .entry_or_insert_with((dest.clone(), item.clone()), Vec::new)
                        .push((source.clone(), *amount));
                }
            }
        }
        let mut share: OrderedMap<(String, String), OrderedMap<String, f64>> = OrderedMap::new();
        for (line, legs) in senders.iter() {
            let able: Vec<&(String, i64)> = legs
                .iter()
                .filter(|(s, _)| {
                    supplied(s, &line.1)
                        || senders
                            .get(&(s.clone(), line.1.clone()))
                            .is_some_and(|v| !v.is_empty())
                })
                .collect();
            let chosen: Vec<&(String, i64)> = if able.is_empty() {
                legs.iter().collect()
            } else {
                able
            };
            let whole: i64 = chosen.iter().map(|(_, t)| *t).sum();
            let len = chosen.len() as f64;
            let mut smap = OrderedMap::new();
            for (s, t) in chosen {
                let add = if whole != 0 {
                    (*t as f64) / (whole as f64)
                } else {
                    1.0 / len
                };
                *smap.entry_or_insert_with(s.clone(), || 0.0) += add;
            }
            share.insert(line.clone(), smap);
        }
        self.graph_edges = cut;
        self.graph_share = share;
        self.drawn.clear();
        self.levels_at.clear();
        self.split_at.clear();
        self.chain_at.clear();
        self.group_at.clear();
        self.routed_at.clear();
        self.sent_at.clear();
        self.unsettled.clear();
    }

    pub fn brought(&self, site: &str, item: &str) -> f64 {
        let n = (site.to_string(), item.to_string());
        let reach = if let Some(able) = self.graph_share.get(&n) {
            let mut m = 0i64;
            for (source, legs) in self.graph_edges.iter() {
                if able.contains_key(source) {
                    for (d, i, a) in legs {
                        if d == site && i == item && *a > m {
                            m = *a;
                        }
                    }
                }
            }
            m
        } else {
            0
        };
        let imp = self
            .drops
            .get(&n)
            .filter(|v| !v.is_empty())
            .map(|v| import_drop_f64(reach as f64, v) / 7.0)
            .unwrap_or(0.0);
        let ws = self
            .wholesale
            .get(&n)
            .map(|w| w.weekly as f64 / 7.0)
            .unwrap_or(0.0);
        imp + ws
    }

    pub fn own(&self, site: &str, item: &str) -> f64 {
        self.brought(site, item) / (1.0 + SUPPLY_MARGIN)
    }

    pub fn has_own(&self, site: &str, item: &str) -> bool {
        let n = (site.to_string(), item.to_string());
        self.drops.get(&n).is_some_and(|v| !v.is_empty())
            || self.wholesale.contains_key(&n)
            || self.is_made(site, item)
    }

    fn max_edge_target(&self, source: &str, dest: &str, item: &str) -> i64 {
        self.graph_edges
            .get(source)
            .map(|legs| {
                legs.iter()
                    .filter(|(d, i, _)| d == dest && i == item)
                    .map(|(_, _, a)| *a)
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    }

    pub fn levels(
        &mut self,
        item: &str,
        mut eats: Option<&mut DemEats<'_>>,
    ) -> HashMap<String, f64> {
        let flag = eats.is_some();
        let memo = (item.to_string(), flag);
        if let Some(cached) = self.levels_at.get(&memo) {
            return cached.clone();
        }
        self.levels_at.insert(memo.clone(), HashMap::new());

        let share_items: Vec<(String, OrderedMap<String, f64>)> = self
            .graph_share
            .iter()
            .filter(|((dest, it), _)| it == item && self.index.contains_key(dest))
            .map(|((dest, _), w)| (dest.clone(), w.clone()))
            .collect();

        let mut sites: OrderedMap<String, (f64, OrderedMap<String, f64>, f64)> = OrderedMap::new();
        let mut solved: OrderedMap<String, HashMap<String, f64>> = OrderedMap::new();
        for (dest, weights) in share_items {
            let has_split = self
                .routed_split(&dest, item, eats.as_deref_mut())
                .is_some();
            if has_split
                && let Some(flows) = self.sent_at.get(&(dest.clone(), item.to_string(), flag))
            {
                solved.insert(dest, flows.clone());
                continue;
            }
            let (more, _) = self.demand(
                &dest,
                item,
                &HashSet::new(),
                eats.as_deref_mut(),
                false,
                "dem",
            );
            let rshare = self.routed_share(&dest, item, eats.as_deref_mut());
            let own_d = self.own(&dest, item);
            sites.insert(dest, (more * rshare, weights, own_d));
        }

        let mut own_use: HashMap<String, f64> = HashMap::new();
        let mut all_needed_sites: Vec<String> = Vec::new();
        for (_dest, flows) in solved.iter() {
            for s in flows.keys() {
                all_needed_sites.push(s.clone());
            }
        }
        for (_dest, (_, weights, _)) in sites.iter() {
            for s in weights.keys() {
                all_needed_sites.push(s.clone());
            }
        }
        let mut to_visit: VecDeque<String> = all_needed_sites.into_iter().collect();
        let mut visited_use: HashSet<String> = HashSet::new();
        while let Some(st) = to_visit.pop_front() {
            if !visited_use.insert(st.clone()) {
                continue;
            }
            let base = self
                .sold_dem
                .get(&st)
                .and_then(|m| m.get(item))
                .copied()
                .unwrap_or(0.0);
            let e_val = match eats.as_deref_mut() {
                Some(ev) => ev.eval(self, &st, item, false),
                None => 0.0,
            };
            own_use.insert(st.clone(), base + e_val);
            if let Some(legs) = self.graph_share.get(&(st, item.to_string())) {
                let mut srcs = Vec::new();
                for (s, &w) in legs.iter() {
                    if w > 0.0 {
                        srcs.push(s.clone());
                    }
                }
                for s in in_order_str(srcs) {
                    if !visited_use.contains(&s) {
                        to_visit.push_back(s);
                    }
                }
            }
        }

        let mut allotted: HashMap<(String, String), f64> = HashMap::new();
        let mut levels: HashMap<String, f64> = HashMap::new();
        let mut last_levels: HashMap<String, f64> = HashMap::new();
        let mut last_limits: HashMap<String, Option<f64>> = HashMap::new();

        for pass in 0..HAND_ON_PASSES {
            let mut through_at: HashMap<String, Option<f64>> = HashMap::new();
            let mut limits: HashMap<String, Option<f64>> = HashMap::new();
            let mut fixed: HashMap<String, f64> = HashMap::new();
            let mut caps_at: HashMap<(String, String), f64> = HashMap::new();

            let compute_through = |start: &str,
                                   through_at: &mut HashMap<String, Option<f64>>|
             -> Option<f64> {
                #[allow(clippy::too_many_arguments)]
                fn rec(
                    s: &DemandSizing<'_>,
                    site: &str,
                    item: &str,
                    sites: &OrderedMap<String, (f64, OrderedMap<String, f64>, f64)>,
                    solved: &OrderedMap<String, HashMap<String, f64>>,
                    own_use: &HashMap<String, f64>,
                    allotted: &HashMap<(String, String), f64>,
                    through_at: &mut HashMap<String, Option<f64>>,
                    seen: &HashSet<String>,
                ) -> Option<f64> {
                    if let Some(&cached) = through_at.get(site) {
                        return cached;
                    }
                    if seen.contains(site) {
                        return None;
                    }
                    let own_here = s.own_supply(site, item);
                    let mut legs: Vec<String> = Vec::new();
                    if let Some(sh) = s.graph_share.get(&(site.to_string(), item.to_string())) {
                        for (src, &w) in sh.iter() {
                            if w > 0.0 {
                                legs.push(src.clone());
                            }
                        }
                    }
                    if legs.is_empty() {
                        through_at.insert(site.to_string(), own_here);
                        return own_here;
                    }
                    if own_here.is_none() && s.is_made(site, item) {
                        through_at.insert(site.to_string(), None);
                        return None;
                    }
                    let mut next_seen = seen.clone();
                    next_seen.insert(site.to_string());
                    let mut inbound = 0.0f64;
                    let mut reach = 0i64;
                    for source in in_order_str(legs) {
                        let Some(there) = rec(
                            s, &source, item, sites, solved, own_use, allotted, through_at,
                            &next_seen,
                        ) else {
                            through_at.insert(site.to_string(), None);
                            return None;
                        };
                        let mut first: HashMap<String, f64> = HashMap::new();
                        for (dest, (more, weights, own_d)) in sites.iter() {
                            if weights.get(&source).copied().unwrap_or(0.0) != 0.0
                                && *own_d <= 0.0
                                && weights.values().filter(|&&w| w > 0.0).count() <= 1
                            {
                                first.insert(dest.clone(), *more);
                            }
                        }
                        let src_used = own_use.get(&source).copied().unwrap_or(0.0);
                        let other_first: f64 = first
                            .iter()
                            .filter(|(d, _)| d.as_str() != site)
                            .map(|(_, &v)| v)
                            .sum();
                        let other = (src_used + other_first) * (1.0 + SUPPLY_MARGIN);
                        let mine = first.get(site).copied().unwrap_or(0.0) * (1.0 + SUPPLY_MARGIN);
                        let target = s.max_edge_target(&source, site, item);
                        if target > reach {
                            reach = target;
                        }
                        let mut bring =
                            if first.contains_key(site) && other + mine > there && there > 0.0 {
                                there * mine / (other + mine)
                            } else {
                                let mut b = (there - other).max(0.0);
                                if let Some(s_flows) = solved.get(site) {
                                    let sf = s_flows.get(&source).copied().unwrap_or(0.0);
                                    b = b.min(sf * (1.0 + SUPPLY_MARGIN));
                                } else if !first.contains_key(site)
                                    && let Some(&al) =
                                        allotted.get(&(site.to_string(), source.clone()))
                                {
                                    b = b.min(al * (1.0 + SUPPLY_MARGIN));
                                }
                                b
                            };
                        if target != 0 {
                            bring = bring.min(target as f64);
                        }
                        inbound += bring;
                    }
                    let val = own_here.unwrap_or(0.0)
                        + if reach != 0 {
                            inbound.min(reach as f64)
                        } else {
                            inbound
                        };
                    through_at.insert(site.to_string(), Some(val));
                    Some(val)
                }
                rec(
                    self,
                    start,
                    item,
                    &sites,
                    &solved,
                    &own_use,
                    &allotted,
                    through_at,
                    &HashSet::new(),
                )
            };

            for (_dest, flows) in solved.iter() {
                for (sender, &part) in flows {
                    if !limits.contains_key(sender) {
                        let cap = compute_through(sender, &mut through_at);
                        limits.insert(sender.clone(), cap.map(|c| c / (1.0 + SUPPLY_MARGIN)));
                        *fixed.entry(sender.clone()).or_insert(0.0) +=
                            own_use.get(sender).copied().unwrap_or(0.0);
                    }
                    *fixed.entry(sender.clone()).or_insert(0.0) += part;
                }
            }
            for (dest, (residual, weights, own_here)) in sites.iter() {
                let whole: f64 = weights.values().copied().sum();
                let several = *own_here > 0.0 || weights.values().filter(|&&w| w > 0.0).count() > 1;
                for (sender, &w) in weights.iter() {
                    if !limits.contains_key(sender) {
                        let cap = compute_through(sender, &mut through_at);
                        limits.insert(sender.clone(), cap.map(|c| c / (1.0 + SUPPLY_MARGIN)));
                        *fixed.entry(sender.clone()).or_insert(0.0) +=
                            own_use.get(sender).copied().unwrap_or(0.0);
                    }
                    if !several {
                        let add = if whole != 0.0 {
                            residual * w / whole
                        } else {
                            0.0
                        };
                        *fixed.entry(sender.clone()).or_insert(0.0) += add;
                    } else if self.has_own(dest, item) {
                        let target = self.max_edge_target(sender, dest, item);
                        if target != 0 {
                            caps_at.insert(
                                (sender.clone(), dest.clone()),
                                (target as f64) / (1.0 + SUPPLY_MARGIN),
                            );
                        }
                    }
                }
            }

            levels = held_levels(&sites, &limits, &fixed, &caps_at, |s| s.clone());
            let mut parts: HashMap<(String, String), f64> = HashMap::new();
            for (dest, (residual, weights, own_here)) in sites.iter() {
                let whole: f64 = weights.values().copied().sum();
                let mut caps: HashMap<String, f64> = HashMap::new();
                for (sender, &w) in weights.iter() {
                    if let Some(&lv) = levels.get(sender) {
                        caps.insert(sender.clone(), lv * residual * w / whole);
                    }
                }
                for (sender, part) in share_with_room(*residual, weights, &caps, *own_here) {
                    let capped = match caps.get(&sender) {
                        Some(&c) => part.min(c),
                        None => part,
                    };
                    parts.insert((dest.clone(), sender), capped);
                }
            }
            let same = levels.len() == last_levels.len()
                && levels.iter().all(|(k, &lv)| {
                    last_levels
                        .get(k)
                        .is_some_and(|&prev| (lv - prev).abs() <= 1e-6 * lv.max(1.0))
                })
                && limits.iter().all(|(k, v)| {
                    let cur = v.unwrap_or(0.0);
                    let prev = last_limits.get(k).and_then(|x| *x).unwrap_or(0.0);
                    (cur - prev).abs() <= 1e-6 * cur.max(1.0)
                });
            if pass > 0 && same {
                break;
            }
            last_levels = levels.clone();
            last_limits = limits;
            allotted = parts;
        }
        self.levels_at.insert(memo, levels.clone());
        levels
    }

    pub fn made_share(
        &mut self,
        site: &str,
        item: &str,
        eats: Option<&mut DemEats<'_>>,
    ) -> Option<f64> {
        if !self.is_made(site, item) {
            return Some(0.0);
        }
        let n = (site.to_string(), item.to_string());
        let routed_in = self
            .graph_share
            .get(&n)
            .is_some_and(|w| w.values().any(|&v| v > 0.0));
        if !routed_in && !self.imports.contains_key(&n) && !self.wholesale.contains_key(&n) {
            return Some(1.0);
        }
        let splits = if self.looped.contains(item) {
            None
        } else {
            self.splits(item, eats)
        };
        match splits {
            None => {
                if routed_in {
                    None
                } else {
                    Some(1.0)
                }
            }
            Some(map) => match map.get(site) {
                Some(&opt) => opt,
                None => Some(1.0),
            },
        }
    }

    pub fn group(
        &mut self,
        site: &str,
        item: &str,
        eats: Option<&mut DemEats<'_>>,
    ) -> Option<BTreeSet<String>> {
        let flag = eats.is_some();
        self.made_share(site, item, eats);
        self.group_at
            .get(&(site.to_string(), item.to_string(), flag))
            .cloned()
    }

    fn splits(
        &mut self,
        item: &str,
        mut eats: Option<&mut DemEats<'_>>,
    ) -> Option<HashMap<String, Option<f64>>> {
        let flag = eats.is_some();
        let memo = (item.to_string(), flag);
        if let Some(cached) = self.split_at.get(&memo) {
            return cached.clone();
        }
        self.split_at.insert(memo.clone(), None);

        let mut senders: OrderedMap<String, OrderedMap<String, f64>> = OrderedMap::new();
        let mut sends: HashMap<String, OrderedMap<String, f64>> = HashMap::new();
        let mut target: HashMap<(String, String), i64> = HashMap::new();
        let mut reach: HashMap<String, i64> = HashMap::new();

        for (dest, it) in in_order_pairs(self.graph_share.keys().cloned()) {
            if it != item || !self.index.contains_key(&dest) {
                continue;
            }
            let weights = self.graph_share.get(&(dest.clone(), it)).unwrap();
            let whole: f64 = weights.values().copied().filter(|&w| w > 0.0).sum();
            let mut legs: OrderedMap<String, f64> = OrderedMap::new();
            for s in in_order_str(weights.keys().cloned()) {
                let w = weights.get(&s).copied().unwrap_or(0.0);
                if w > 0.0 && self.index.contains_key(&s) && s != dest {
                    legs.insert(s, w / whole);
                }
            }
            if legs.is_empty() {
                continue;
            }
            let mut max_r = 0i64;
            for (s, &w) in legs.iter() {
                sends.entry(s.clone()).or_default().insert(dest.clone(), w);
                let t = self.max_edge_target(s, &dest, item);
                target.insert((s.clone(), dest.clone()), t);
                if t > max_r {
                    max_r = t;
                }
            }
            reach.insert(dest.clone(), max_r);
            senders.insert(dest, legs);
        }

        fn behind(
            s: &DemandSizing<'_>,
            item: &str,
            senders: &OrderedMap<String, OrderedMap<String, f64>>,
            site: &str,
            seen: &HashSet<String>,
        ) -> Option<HashSet<String>> {
            let mut out = HashSet::new();
            let mut next_seen = seen.clone();
            next_seen.insert(site.to_string());
            if let Some(legs) = senders.get(site) {
                for up in legs.keys() {
                    if seen.contains(up) {
                        continue;
                    }
                    if senders.contains_key(up) {
                        if s.is_made(up, item) && s.makes_amt(up, item) == 0.0 {
                            return None;
                        }
                        let further = behind(s, item, senders, up, &next_seen)?;
                        out.extend(further);
                        out.insert(up.clone());
                    } else if s.own_supply(up, item).is_none_or(|v| v == 0.0) {
                        return None;
                    } else {
                        out.insert(up.clone());
                    }
                }
            }
            Some(out)
        }

        let mut shares: HashMap<String, Option<f64>> = HashMap::new();
        let mut chain: HashSet<String> = HashSet::new();
        for site in in_order_str(senders.keys().cloned()) {
            if self.is_made(&site, item) {
                let ups = if self.makes_amt(&site, item) != 0.0 {
                    behind(self, item, &senders, &site, &HashSet::new())
                } else {
                    None
                };
                match ups {
                    None => {
                        shares.insert(site, None);
                    }
                    Some(u) => {
                        shares.insert(site.clone(), Some(1.0));
                        chain.extend(u);
                        chain.insert(site);
                    }
                }
            }
        }
        if chain.is_empty() {
            self.split_at.insert(memo, Some(shares.clone()));
            return Some(shares);
        }

        let mut use_at: HashMap<String, f64> = HashMap::new();
        let mut ext: HashMap<String, f64> = HashMap::new();

        fn eval_use(
            s: &mut DemandSizing<'_>,
            item: &str,
            site: &str,
            eats: &mut Option<&mut DemEats<'_>>,
            use_at: &mut HashMap<String, f64>,
        ) -> f64 {
            if let Some(&v) = use_at.get(site) {
                return v;
            }
            let base = s
                .sold_dem
                .get(site)
                .and_then(|m| m.get(item))
                .copied()
                .unwrap_or(0.0);
            let ev = match eats.as_deref_mut() {
                Some(e) => e.eval(s, site, item, false),
                None => 0.0,
            };
            let v = base + ev;
            use_at.insert(site.to_string(), v);
            v
        }

        #[allow(clippy::too_many_arguments)]
        fn eval_drawn(
            s: &mut DemandSizing<'_>,
            item: &str,
            site: &str,
            sends: &HashMap<String, OrderedMap<String, f64>>,
            eats: &mut Option<&mut DemEats<'_>>,
            use_at: &mut HashMap<String, f64>,
            ext: &mut HashMap<String, f64>,
            seen: &HashSet<String>,
        ) -> f64 {
            if let Some(&v) = ext.get(site) {
                return v;
            }
            let u = eval_use(s, item, site, eats, use_at);
            let mut sum = 0.0;
            let mut next_seen = seen.clone();
            next_seen.insert(site.to_string());
            if let Some(dests) = sends.get(site) {
                let pairs: Vec<(String, f64)> =
                    dests.iter().map(|(d, &w)| (d.clone(), w)).collect();
                for (dest, w) in pairs {
                    if !seen.contains(&dest) {
                        sum += w * eval_drawn(s, item, &dest, sends, eats, use_at, ext, &next_seen);
                    }
                }
            }
            let val = u + sum;
            ext.insert(site.to_string(), val);
            val
        }

        let order = in_order_str(chain.iter().cloned());
        let mut draws: OrderedMap<String, f64> = OrderedMap::new();
        for site in &order {
            let u = eval_use(self, item, site, &mut eats, &mut use_at);
            let mut sum = 0.0;
            if let Some(dests) = sends.get(site) {
                let mut seen0 = HashSet::new();
                seen0.insert(site.clone());
                let pairs: Vec<(String, f64)> =
                    dests.iter().map(|(d, &w)| (d.clone(), w)).collect();
                for (dest, w) in pairs {
                    if !chain.contains(&dest) {
                        sum += w * eval_drawn(
                            self,
                            item,
                            &dest,
                            &sends,
                            &mut eats,
                            &mut use_at,
                            &mut ext,
                            &seen0,
                        );
                    }
                }
            }
            draws.insert(site.clone(), u + sum);
        }

        let mut producers: Vec<(String, f64, bool)> = Vec::new();
        for site in &order {
            if self.is_made(site, item) {
                producers.push((site.clone(), self.makes_amt(site, item), true));
            }
            let br = self.brought(site, item);
            if br > 0.0 {
                producers.push((site.clone(), br, false));
            }
        }
        let mut routes: Vec<(String, String, Option<f64>, f64)> = Vec::new();
        for site in &order {
            if let Some(legs) = senders.get(site) {
                for (up, &w) in legs.iter() {
                    let t = target[&(up.clone(), site.clone())];
                    let most = if t != 0 {
                        Some((t as f64) / (1.0 + SUPPLY_MARGIN))
                    } else {
                        None
                    };
                    routes.push((up.clone(), site.clone(), most, w));
                }
            }
        }
        let mut most: OrderedMap<String, f64> = OrderedMap::new();
        for site in &order {
            if let Some(legs) = senders.get(site)
                && legs.len() > 1
            {
                let r = reach[site];
                if r != 0 {
                    most.insert(site.clone(), (r as f64) / (1.0 + SUPPLY_MARGIN));
                }
            }
        }

        let mut part_of: HashMap<String, BTreeSet<String>> = HashMap::new();
        for site in &order {
            let mut s = BTreeSet::new();
            s.insert(site.clone());
            part_of.insert(site.clone(), s);
        }
        for site in &order {
            if let Some(legs) = senders.get(site) {
                for up in legs.keys() {
                    if part_of.contains_key(up) && part_of[up] != part_of[site] {
                        let mut joined = part_of[up].clone();
                        joined.extend(part_of[site].iter().cloned());
                        for member in joined.iter() {
                            part_of.insert(member.clone(), joined.clone());
                        }
                    }
                }
            }
        }

        let before = self.levels_at.get(&memo).cloned();
        let start = shares.clone();
        let mut last: Option<SplitPassSnap> = None;
        let cap_passes = if order.len() <= ROUTE_POLISH_SITES {
            CHAIN_DRAW_PASSES
        } else {
            CHAIN_DRAW_PASSES_LARGE
        };
        let prod_arg: Vec<(String, f64)> =
            producers.iter().map(|(s, c, _)| (s.clone(), *c)).collect();

        let mut settled = false;
        for _pass in 0..cap_passes {
            self.forget(item, flag);
            let solved = least_load_flow(&draws, &prod_arg, &routes, &most);
            let Some(solved) = solved else {
                self.unsettled.insert(memo.clone());
                said_once(&format!(
                    "could not split {item} between the factories of a chain of {} sites: the solve did not settle, so each line is asked for all it sends, as before",
                    order.len()
                ));
                self.forget(item, flag);
                self.split_at.insert(memo.clone(), None);
                self.restore_levels(&memo, before);
                return None;
            };
            shares = start.clone();
            self.publish(
                item,
                flag,
                &order,
                &senders,
                &target,
                &reach,
                &producers,
                &routes,
                &solved,
                &draws,
                &part_of,
                &mut shares,
            );
            self.split_at.insert(memo.clone(), Some(shares.clone()));
            self.levels_at.remove(&memo);

            let mut asked_ord: OrderedMap<String, f64> = OrderedMap::new();
            let mut asked_map: HashMap<String, f64> = HashMap::new();
            for site in &order {
                let u = eval_use(self, item, site, &mut eats, &mut use_at);
                let mut sum = 0.0;
                if let Some(dests) = sends.get(site) {
                    let mut seen0 = HashSet::new();
                    seen0.insert(site.clone());
                    for dest in in_order_str(dests.keys().cloned()) {
                        if !chain.contains(&dest) {
                            sum += self
                                .sent(site, &dest, item, &seen0, eats.as_deref_mut(), true, "dem")
                                .0;
                        }
                    }
                }
                asked_ord.insert(site.clone(), u + sum);
                asked_map.insert(site.clone(), u + sum);
            }
            let mut loads: HashMap<String, f64> = HashMap::new();
            for (site, _, is_line) in &producers {
                if *is_line && let Some(Some(sh)) = shares.get(site).copied() {
                    let (d, _) = self.demand(
                        site,
                        item,
                        &HashSet::new(),
                        eats.as_deref_mut(),
                        true,
                        "dem",
                    );
                    loads.insert(site.clone(), d * sh);
                }
            }
            let mut made_here: HashMap<String, f64> = HashMap::new();
            for ((site, _, is_line), &f) in producers.iter().zip(solved.0.iter()) {
                if *is_line {
                    made_here.insert(site.clone(), f);
                }
            }
            let draws_map: HashMap<String, f64> =
                draws.iter().map(|(k, &v)| (k.clone(), v)).collect();
            let now = (asked_map.clone(), solved.1.clone(), loads.clone());
            let ok = agree_map(&asked_map, &draws_map, 1e-7)
                && agree_map(&made_here, &loads, 1e-7)
                && match &last {
                    None => true,
                    Some((la, lr, ll)) => {
                        agree_map(&now.0, la, 1e-7)
                            && agree_slice(&now.1, lr, 1e-7)
                            && agree_map(&now.2, ll, 1e-7)
                    }
                };
            if ok {
                settled = true;
                break;
            }
            last = Some(now);
            draws = asked_ord;
        }
        if !settled {
            self.unsettled.insert(memo.clone());
            said_once(&format!(
                "the draw on a chain of {} sites making {item} did not settle in {cap_passes} passes: the last split stands",
                order.len()
            ));
        }
        self.drawn.retain(|k, _| !(k.1 == item && k.2 == flag));
        self.restore_levels(&memo, before);
        Some(shares)
    }

    fn forget(&mut self, item: &str, flag: bool) {
        self.routed_at.retain(|k, _| !(k.1 == item && k.2 == flag));
        self.sent_at.retain(|k, _| !(k.1 == item && k.2 == flag));
        self.group_at.retain(|k, _| !(k.1 == item && k.2 == flag));
        self.chain_at.retain(|k, _| !(k.1 == item && k.2 == flag));
        self.drawn.retain(|k, _| !(k.1 == item && k.2 == flag));
    }

    fn restore_levels(&mut self, memo: &(String, bool), before: Option<HashMap<String, f64>>) {
        match before {
            None => {
                self.levels_at.remove(memo);
            }
            Some(b) => {
                self.levels_at.insert(memo.clone(), b);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn publish(
        &mut self,
        item: &str,
        flag: bool,
        order: &[String],
        senders: &OrderedMap<String, OrderedMap<String, f64>>,
        target: &HashMap<(String, String), i64>,
        reach: &HashMap<String, i64>,
        producers: &[(String, f64, bool)],
        routes: &[(String, String, Option<f64>, f64)],
        solved: &(Vec<f64>, Vec<f64>),
        draws: &OrderedMap<String, f64>,
        part_of: &HashMap<String, BTreeSet<String>>,
        shares: &mut HashMap<String, Option<f64>>,
    ) {
        let output: Vec<f64> = solved.0.iter().map(|&f| py_round(f, 9)).collect();
        let flow: Vec<f64> = solved.1.iter().map(|&f| py_round(f, 9)).collect();
        let mut lines_make: HashMap<String, f64> = HashMap::new();
        for ((site, _, is_line), &f) in producers.iter().zip(output.iter()) {
            if *is_line {
                lines_make.insert(site.clone(), f);
            }
        }
        let mut handed: HashMap<String, f64> = draws.iter().map(|(k, &v)| (k.clone(), v)).collect();
        let mut inflow: HashMap<String, f64> = HashMap::new();
        let mut imported: HashMap<String, f64> = HashMap::new();
        for ((up, there, _, _), &f) in routes.iter().zip(flow.iter()) {
            *handed.entry(up.clone()).or_insert(0.0) += f;
            *inflow.entry(there.clone()).or_insert(0.0) += f;
        }
        for ((site, _, is_line), &f) in producers.iter().zip(output.iter()) {
            if !*is_line {
                *imported.entry(site.clone()).or_insert(0.0) += f;
            }
        }
        for site in order {
            let has_share = shares.get(site).and_then(|v| *v).is_some();
            if has_share
                || (!senders.contains_key(site)
                    && self.is_made(site, item)
                    && self.brought(site, item) > 0.0)
            {
                let h = handed.get(site).copied().unwrap_or(0.0);
                let val = if h > 1e-9 {
                    py_round(lines_make.get(site).copied().unwrap_or(0.0) / h, 12)
                } else {
                    1.0
                };
                shares.insert(site.clone(), Some(val));
            }
            if self.is_made(site, item) {
                self.group_at.insert(
                    (site.clone(), item.to_string(), flag),
                    part_of[site].clone(),
                );
            }
            let whole = inflow.get(site).copied().unwrap_or(0.0)
                + imported.get(site).copied().unwrap_or(0.0);
            if senders.contains_key(site) {
                let mut rmap = HashMap::new();
                let mut smap = HashMap::new();
                for ((up, there, _, _), &f) in routes.iter().zip(flow.iter()) {
                    if there == site {
                        rmap.insert(up.clone(), if whole > 1e-9 { f / whole } else { 0.0 });
                        smap.insert(up.clone(), f);
                    }
                }
                self.routed_at
                    .insert((site.clone(), item.to_string(), flag), rmap);
                self.sent_at
                    .insert((site.clone(), item.to_string(), flag), smap);
            }
        }
        for site in order {
            if senders.contains_key(site) && self.is_made(site, item) {
                let carried = Self::carried(
                    site, senders, producers, routes, &flow, &handed, target, reach,
                );
                self.chain_at.insert(
                    (site.clone(), item.to_string(), flag),
                    (
                        in_order_str(senders.get(site).unwrap().keys().cloned()),
                        py_round(self.makes_amt(site, item) + carried, 6),
                    ),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn carried(
        site: &str,
        senders: &OrderedMap<String, OrderedMap<String, f64>>,
        producers: &[(String, f64, bool)],
        routes: &[(String, String, Option<f64>, f64)],
        flow: &[f64],
        handed: &HashMap<String, f64>,
        target: &HashMap<(String, String), i64>,
        reach: &HashMap<String, i64>,
    ) -> f64 {
        let mut out: HashMap<String, Vec<(String, f64)>> = HashMap::new();
        for ((up, there, _, _), &f) in routes.iter().zip(flow.iter()) {
            out.entry(up.clone()).or_default().push((there.clone(), f));
        }
        let mut toward: HashMap<String, f64> = HashMap::new();
        toward.insert(site.to_string(), 1.0);

        fn part(
            here: &str,
            out: &HashMap<String, Vec<(String, f64)>>,
            handed: &HashMap<String, f64>,
            toward: &mut HashMap<String, f64>,
        ) -> f64 {
            if let Some(&v) = toward.get(here) {
                return v;
            }
            toward.insert(here.to_string(), 0.0);
            let h = handed.get(here).copied().unwrap_or(0.0);
            let val = if h > 1e-9 {
                out.get(here)
                    .map(|list| {
                        list.iter()
                            .map(|(there, f)| (f / h) * part(there, out, handed, toward))
                            .sum()
                    })
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            toward.insert(here.to_string(), val);
            val
        }

        let joint = |there: &str| -> bool {
            senders.get(there).is_some_and(|m| m.len() > 1)
                && reach.get(there).copied().unwrap_or(0) != 0
        };

        let mut id_map: HashMap<(u8, String), usize> = HashMap::new();
        let mut next_id = 1usize;
        let start_id = 0usize;
        let mut intern = |kind: u8, name: &str| -> usize {
            let k = (kind, name.to_string());
            if let Some(&id) = id_map.get(&k) {
                id
            } else {
                let id = next_id;
                next_id += 1;
                id_map.insert(k, id);
                id
            }
        };

        let mut own = 0.0f64;
        let mut caps: OrderedMap<(usize, usize), f64> = OrderedMap::new();
        for (here, capacity, is_line) in producers {
            if here == site {
                if !*is_line {
                    own += *capacity;
                }
            } else {
                let p = part(here, &out, handed, &mut toward);
                if p > 0.0 {
                    let h_id = intern(0, here);
                    *caps.entry_or_insert_with((start_id, h_id), || 0.0) += capacity * p;
                }
            }
        }
        for (up, there, _, _) in routes {
            let p = part(there, &out, handed, &mut toward);
            if p > 0.0 {
                let up_id = intern(0, up);
                let there_id = intern(0, there);
                let is_j = joint(there);
                let into_id = if is_j { intern(1, there) } else { there_id };
                let t = target
                    .get(&(up.clone(), there.clone()))
                    .copied()
                    .unwrap_or(0);
                let cap_add = if t != 0 {
                    (t as f64) * p
                } else {
                    f64::INFINITY
                };
                *caps.entry_or_insert_with((up_id, into_id), || 0.0) += cap_add;
                if is_j {
                    caps.insert((into_id, there_id), (reach[there] as f64) * p);
                }
            }
        }
        let sink_id = intern(0, site);
        own + max_flow(&caps, start_id, sink_id)
    }

    pub fn merges(
        &mut self,
        site: &str,
        item: &str,
        mut eats: Option<&mut DemEats<'_>>,
    ) -> Vec<(String, Vec<String>, f64)> {
        let flag = eats.is_some();
        let mut seen: HashSet<String> = HashSet::new();
        seen.insert(site.to_string());
        let mut ring: Vec<String> = vec![site.to_string()];
        while !ring.is_empty() {
            let mut out = Vec::new();
            for here in &ring {
                let share = self.made_share(here, item, eats.as_deref_mut());
                if let Some(sh) = share
                    && MERGE_SHARE_SLACK < sh
                    && sh < 1.0 - MERGE_SHARE_SLACK
                    && let Some((via, brings)) =
                        self.chain_at.get(&(here.clone(), item.to_string(), flag))
                {
                    out.push((here.clone(), via.clone(), *brings));
                }
            }
            if !out.is_empty() {
                return out;
            }
            let mut ahead: HashSet<String> = HashSet::new();
            for here in &ring {
                if let Some(legs) = self.graph_edges.get(here) {
                    for (d, i, _) in legs {
                        if i == item
                            && d != here
                            && !seen.contains(d)
                            && self
                                .graph_share
                                .get(&(d.clone(), item.to_string()))
                                .and_then(|m| m.get(here))
                                .copied()
                                .unwrap_or(0.0)
                                != 0.0
                        {
                            ahead.insert(d.clone());
                        }
                    }
                }
            }
            seen.extend(ahead.iter().cloned());
            ring = in_order_str(ahead);
        }
        Vec::new()
    }

    pub fn routed_split(
        &mut self,
        site: &str,
        item: &str,
        eats: Option<&mut DemEats<'_>>,
    ) -> Option<HashMap<String, f64>> {
        if self.looped.contains(item) {
            return None;
        }
        let flag = eats.is_some();
        self.splits(item, eats);
        self.routed_at
            .get(&(site.to_string(), item.to_string(), flag))
            .cloned()
    }

    pub fn walk_split(&self, site: &str, item: &str) -> Option<HashMap<String, f64>> {
        if self.looped.contains(item) {
            return None;
        }
        let split = self
            .routed_at
            .get(&(site.to_string(), item.to_string(), true))?;
        let shares = self
            .split_at
            .get(&(item.to_string(), true))
            .and_then(|v| v.as_ref())?;
        let made = if self.is_made(site, item) {
            shares.get(site).copied().flatten()?
        } else {
            0.0
        };
        Some(
            split
                .iter()
                .map(|(sender, &part)| (sender.clone(), (1.0 - made) * part))
                .collect(),
        )
    }

    pub fn routed_share(&mut self, site: &str, item: &str, eats: Option<&mut DemEats<'_>>) -> f64 {
        let made = self.made_share(site, item, eats);
        1.0 - made.unwrap_or(0.0)
    }

    pub fn demand(
        &mut self,
        key: &str,
        item: &str,
        seen: &HashSet<String>,
        mut eats: Option<&mut DemEats<'_>>,
        held_down: bool,
        shelves: &'static str,
    ) -> (f64, BTreeSet<usize>) {
        if !self.index.contains_key(key) || seen.contains(key) {
            return (0.0, BTreeSet::new());
        }
        let flag = eats.is_some();
        let memo = (key.to_string(), item.to_string(), flag, held_down, shelves);
        if let Some(cached) = self.drawn.get(&memo) {
            return cached.clone();
        }
        let drawn_map = match shelves {
            "measured" => &self.sold_measured,
            "sales" => &self.sold_sales,
            _ => &self.sold_dem,
        };
        let mut total = drawn_map
            .get(key)
            .and_then(|m| m.get(item))
            .copied()
            .unwrap_or(0.0);
        let mut ramp = BTreeSet::new();
        if self.ramping.contains(key) && total > 0.0 {
            ramp.insert(self.index[key]);
        }
        if let Some(ev) = eats.as_deref_mut()
            && shelves != "measured"
        {
            total += ev.eval(self, key, item, shelves == "sales");
        }
        let dest_keys: Vec<String> = {
            let set: HashSet<String> = self
                .graph_edges
                .get(key)
                .map(|legs| {
                    legs.iter()
                        .filter(|(d, i, _)| i == item && d != key)
                        .map(|(d, _, _)| d.clone())
                        .collect()
                })
                .unwrap_or_default();
            in_order_str(set)
        };
        for dest_key in dest_keys {
            let (part, behind) = self.sent(
                key,
                &dest_key,
                item,
                seen,
                eats.as_deref_mut(),
                held_down,
                shelves,
            );
            total += part;
            ramp.extend(behind);
        }
        let res = (total, ramp);
        self.drawn.insert(memo, res.clone());
        res
    }

    #[allow(clippy::too_many_arguments)]
    fn sent(
        &mut self,
        key: &str,
        dest_key: &str,
        item: &str,
        seen: &HashSet<String>,
        mut eats: Option<&mut DemEats<'_>>,
        held_down: bool,
        shelves: &'static str,
    ) -> (f64, BTreeSet<usize>) {
        let Some(weights) = self
            .graph_share
            .get(&(dest_key.to_string(), item.to_string()))
            .cloned()
        else {
            return (0.0, BTreeSet::new());
        };
        if weights.get(key).copied().unwrap_or(0.0) == 0.0 {
            return (0.0, BTreeSet::new());
        }
        let mut next_seen = seen.clone();
        next_seen.insert(key.to_string());
        let (more, behind) = self.demand(
            dest_key,
            item,
            &next_seen,
            eats.as_deref_mut(),
            held_down,
            shelves,
        );
        let residual = more * self.routed_share(dest_key, item, eats.as_deref_mut());
        if let Some(solved) = self.routed_split(dest_key, item, eats.as_deref_mut()) {
            let mut part = residual * solved.get(key).copied().unwrap_or(0.0);
            if self.has_own(dest_key, item) {
                let target = self.max_edge_target(key, dest_key, item);
                if target != 0 {
                    part = part.min((target as f64) / (1.0 + SUPPLY_MARGIN));
                }
            }
            return (part, behind);
        }
        let whole: f64 = weights.values().copied().sum();
        if held_down {
            let levels = self.levels(item, eats);
            let mut caps: HashMap<String, f64> = HashMap::new();
            for (sender, &w) in weights.iter() {
                if let Some(&lv) = levels.get(sender) {
                    caps.insert(sender.clone(), lv * residual * w / whole);
                }
            }
            let own_here = self.own(dest_key, item);
            let mut targets: HashMap<String, f64> = HashMap::new();
            if self.has_own(dest_key, item) {
                for sender in weights.keys() {
                    let target = self.max_edge_target(sender, dest_key, item);
                    if target != 0 {
                        let tval = (target as f64) / (1.0 + SUPPLY_MARGIN);
                        targets.insert(sender.clone(), tval);
                        let prev = caps.get(sender).copied().unwrap_or(tval);
                        caps.insert(sender.clone(), prev.min(tval));
                    }
                }
            }
            let part = share_with_room(residual, &weights, &caps, own_here)
                .get(key)
                .copied()
                .unwrap_or(0.0);
            let out = match targets.get(key) {
                Some(&t) => part.min(t),
                None => part,
            };
            return (out, behind);
        }
        (
            residual * weights.get(key).copied().unwrap_or(0.0) / whole,
            behind,
        )
    }
}

pub fn ingredient_slug_of(ing: &JsonValue) -> String {
    json_str(ing.get("slug")).to_string()
}
