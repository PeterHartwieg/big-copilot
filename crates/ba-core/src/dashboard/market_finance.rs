use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::msg::{MsgVal, json_text, msg_s, tok};
use crate::save::arena::{Save, TAG_BOOL, TAG_NULL, TAG_OBJ, TAG_STR, Value};
use crate::save::names::Names;

use super::data::{ModRules, StaticData};
use super::history::{History, TREND_WINDOW};
use super::util::{
    DELIVERY_LOG_SIZE, HYPE_BASELINE_DAYS, INSTALL_FEE_PER_M2, ISSUED_ITEMS, PRICE_DAYS, Ratio,
    SUPPLY_ROUND_TO, TREND_MIN_DAYS, address_of, configured_price, find_markdown_links,
    find_sells_header, hood_key, importer_name, is_office_type, item_instances, jb, jf, jf_raw, ji,
    js, money, money_json, py_round, py_round_int, site_key, type_catalogue_from_help,
    workstations,
};

pub const GLOBAL_HOOD: &str = "ba:neighborhood_global";
pub const HYPE_EVENT: i64 = 2;
pub const PAYBACK_RECENT_DAYS: usize = 14;
pub const STATEMENT_WINDOW: usize = 61;
pub const PAYBACK_REMEMBER_SLACK: f64 = 0.01;
pub const PAYBACK_TRAIL_DAYS: usize = 180;
pub const PAYBACK_TRAIL_AFTER: i64 = 30;

pub const COST_KEYS: [&str; 6] = ["cogs", "wages", "rent", "marketing", "theft", "licensing"];

const ENDS_A_CHAIN: [&str; 2] = ["retail", "office"];

const MAKES_GOODS: [&str; 3] = [
    "ba:businesstype_factory",
    "ba:businesstype_foodfactory",
    "ba:businesstype_electronicsfactory",
];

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

const ORDINAL_WORDS: [(&str, &str); 20] = [
    ("first", "1st"),
    ("second", "2nd"),
    ("third", "3rd"),
    ("fourth", "4th"),
    ("fifth", "5th"),
    ("sixth", "6th"),
    ("seventh", "7th"),
    ("eighth", "8th"),
    ("ninth", "9th"),
    ("tenth", "10th"),
    ("eleventh", "11th"),
    ("twelfth", "12th"),
    ("thirteenth", "13th"),
    ("fourteenth", "14th"),
    ("fifteenth", "15th"),
    ("sixteenth", "16th"),
    ("seventeenth", "17th"),
    ("eighteenth", "18th"),
    ("nineteenth", "19th"),
    ("twentieth", "20th"),
];

#[inline]
fn py_money_json(x: f64) -> JsonValue {
    if x == 0.0 { jf(0.0) } else { money_json(x) }
}

fn py_sum_f64(iter: impl IntoIterator<Item = f64>) -> f64 {
    let mut s = 0.0f64;
    let mut c = 0.0f64;
    for x in iter {
        let t = s + x;
        if s.abs() >= x.abs() {
            c += (s - t) + x;
        } else {
            c += (x - t) + s;
        }
        s = t;
    }
    let res = s + c;
    if res.is_finite() { res } else { s }
}

fn supplier_event_kind(event_type: i64) -> Option<&'static str> {
    match event_type {
        3 => Some("Product shortage"),
        4 => Some("Supplier strain"),
        5 => Some("Backorder"),
        6 => Some("Supplier strain"),
        _ => None,
    }
}

fn is_slug_char(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
}

fn gcd_i128(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
}

fn cmp_ratio(a: Ratio, b: Ratio) -> std::cmp::Ordering {
    let g = gcd_i128(a.den, b.den);
    let lhs = a.num.checked_mul(b.den / g);
    let rhs = b.num.checked_mul(a.den / g);
    match (lhs, rhs) {
        (Some(l), Some(r)) => l.cmp(&r),
        _ => a.as_f64().total_cmp(&b.as_f64()),
    }
}

pub fn ceil_ten(value: f64) -> i64 {
    ((value / (SUPPLY_ROUND_TO as f64)).ceil() as i64) * SUPPLY_ROUND_TO
}

pub fn import_ranks(save: &Save, partnerships: &[Value]) -> Vec<(usize, usize)> {
    let mut first_of: HashMap<Option<(String, i64)>, usize> = HashMap::new();
    let addrs: Vec<Option<(String, i64)>> = partnerships
        .iter()
        .enumerate()
        .map(|(order, p)| {
            let addr = if p.tag == TAG_OBJ {
                save.get_prop_by_name(p.payload, "importAddress")
                    .and_then(|v| save.address(v))
            } else {
                None
            };
            first_of.entry(addr.clone()).or_insert(order);
            addr
        })
        .collect();
    addrs
        .into_iter()
        .enumerate()
        .map(|(order, addr)| (first_of[&addr], order))
        .collect()
}

pub fn contract_list(contracts: &[JsonValue]) -> Vec<JsonValue> {
    let mut indexed: Vec<(usize, (i64, i64), &JsonValue)> = contracts
        .iter()
        .enumerate()
        .map(|(idx, c)| {
            let r = c.get("rank").and_then(|v| v.as_array());
            let k = match r {
                Some(arr) if arr.len() >= 2 => {
                    (arr[0].as_i64().unwrap_or(0), arr[1].as_i64().unwrap_or(0))
                }
                _ => (0, 0),
            };
            (idx, k, c)
        })
        .collect();
    indexed.sort_by_key(|&(idx, k, _)| (k, idx));
    indexed
        .into_iter()
        .map(|(_, _, c)| {
            let mut m = Map::new();
            if let Some(obj) = c.as_object() {
                for (k, v) in obj {
                    if k != "rank" {
                        m.insert(k.clone(), v.clone());
                    }
                }
            }
            JsonValue::Object(m)
        })
        .collect()
}

pub fn import_drop(stock: f64, drops: &[JsonValue]) -> f64 {
    let mut brought = 0.0;
    for drop in drops {
        let amount = drop.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if drop.get("smart").and_then(|v| v.as_bool()).unwrap_or(false) {
            let add = amount - (stock + brought).max(0.0);
            if add > 0.0 {
                brought += add;
            }
        } else {
            brought += amount;
        }
    }
    brought
}

pub fn import_level(drops: &[JsonValue]) -> JsonValue {
    let mut stock = 0.0f64;
    let mut holds: Option<usize> = None;
    let mut last: Option<usize> = None;
    let all_int = drops
        .iter()
        .all(|d| d.get("amount").is_some_and(|v| v.is_i64() || v.is_u64()));
    for (i, drop) in drops.iter().enumerate() {
        let amount = drop.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let brought = if drop.get("smart").and_then(|v| v.as_bool()).unwrap_or(false) {
            last = Some(i);
            let b = (amount - stock.max(0.0)).max(0.0);
            if b > 0.0 {
                holds = Some(i);
            }
            b
        } else {
            amount
        };
        stock += brought;
    }
    let mut out = Map::new();
    let Some(last_i) = last else {
        out.insert("smart".to_string(), jb(false));
        out.insert("level".to_string(), JsonValue::Null);
        out.insert("at".to_string(), JsonValue::Null);
        out.insert("plainBefore".to_string(), ji(0));
        out.insert("plainAfter".to_string(), ji(0));
        return JsonValue::Object(out);
    };
    let at = holds.unwrap_or(last_i);
    let plain = |part: &[JsonValue]| -> f64 {
        part.iter()
            .filter(|d| !d.get("smart").and_then(|v| v.as_bool()).unwrap_or(false))
            .map(|d| d.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0))
            .sum()
    };
    let pb = plain(&drops[..at]);
    let pa = plain(&drops[at + 1..]);
    out.insert("smart".to_string(), jb(true));
    out.insert(
        "level".to_string(),
        drops[at].get("amount").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert("at".to_string(), ji(at as i64));
    out.insert(
        "plainBefore".to_string(),
        if all_int { ji(pb as i64) } else { jf(pb) },
    );
    out.insert(
        "plainAfter".to_string(),
        if all_int { ji(pa as i64) } else { jf(pa) },
    );
    JsonValue::Object(out)
}

pub fn import_pass(drops: &[JsonValue], at: usize, level: f64) -> f64 {
    let mut brought: f64 = 0.0;
    for (i, drop) in drops.iter().enumerate() {
        let amount = if i == at {
            level
        } else {
            drop.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0)
        };
        if drop.get("smart").and_then(|v| v.as_bool()).unwrap_or(false) {
            let add = amount - brought.max(0.0);
            if add > 0.0 {
                brought += add;
            }
        } else {
            brought += amount;
        }
    }
    brought
}

pub fn level_for(drops: &[JsonValue], at: usize, need: f64) -> i64 {
    let step = SUPPLY_ROUND_TO;
    let mut lo: i64 = 0;
    let mut hi: i64 = (need.max(0.0) / (step as f64)).ceil() as i64;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if import_pass(drops, at, (mid * step) as f64) >= need {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo * step
}

pub fn raise_import(supply: &JsonValue, need: f64) -> i64 {
    let smart = supply
        .get("smart")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if smart
        && let Some(pass) = supply.get("pass").and_then(|v| v.as_array())
        && !pass.is_empty()
        && let Some(at) = supply.get("levelAt").and_then(|v| v.as_u64())
    {
        return level_for(pass, at as usize, need);
    }
    if smart {
        let pa = supply
            .get("plainAfter")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        return ceil_ten((need - pa).max(0.0));
    }
    ceil_ten(need)
}

pub fn ordinal_msg(n: i64) -> JsonValue {
    let m100 = n.rem_euclid(100);
    if (10..=20).contains(&m100) {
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
    contracts: &[JsonValue],
    importer: Option<&str>,
    order: Option<i64>,
) -> JsonValue {
    let Some(imp) = importer else {
        return JsonValue::Null;
    };
    let own: Vec<i64> = contracts
        .iter()
        .filter(|c| c.get("importer").and_then(|v| v.as_str()) == Some(imp))
        .filter_map(|c| c.get("order").and_then(|v| v.as_i64()))
        .collect();
    let Some(ord) = order else {
        return js(imp);
    };
    let Some(pos) = own.iter().position(|&o| o == ord) else {
        return js(imp);
    };
    if own.len() < 2 {
        return js(imp);
    }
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
    let params = vec![
        ("level", MsgVal::Int(level)),
        ("before", MsgVal::Int(plain_before)),
        ("after", MsgVal::Int(plain_after)),
    ];
    if plain_before != 0 && plain_before > level {
        if plain_after != 0 {
            return msg_s(
                "f.smart.passes.plus",
                "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already passes the {level:,} level, plus {after:,} a week on top",
                params,
            );
        }
        return msg_s(
            "f.smart.passes",
            "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already passes the {level:,} level",
            params,
        );
    }
    if plain_before != 0 && plain_before == level {
        if plain_after != 0 {
            return msg_s(
                "f.smart.reaches.plus",
                "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already reaches the {level:,} level, plus {after:,} a week on top",
                params,
            );
        }
        return msg_s(
            "f.smart.reaches",
            "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already reaches the {level:,} level",
            params,
        );
    }
    if plain_before != 0 {
        if plain_after != 0 {
            return msg_s(
                "f.smart.counting.plus",
                "Smart Delivery keeps {level:,} in stock, counting the {before:,} a week delivered before it, plus {after:,} a week on top",
                params,
            );
        }
        return msg_s(
            "f.smart.counting",
            "Smart Delivery keeps {level:,} in stock, counting the {before:,} a week delivered before it",
            params,
        );
    }
    if plain_after != 0 {
        return msg_s(
            "f.smart.plus",
            "Smart Delivery keeps {level:,} in stock, plus {after:,} a week on top",
            params,
        );
    }
    msg_s("f.smart", "Smart Delivery keeps {level:,} in stock", params)
}

pub fn market_event_timing(save: &Save, event_obj: u32) -> Result<(f64, f64), &'static str> {
    let read_num = |key: &str| -> Result<f64, &'static str> {
        let Some(v) = save.prop_deref(event_obj, key) else {
            return Ok(0.0);
        };
        match v.tag {
            TAG_NULL => Ok(0.0),
            TAG_BOOL => Ok(if v.payload != 0 { 1.0 } else { 0.0 }),
            TAG_STR => {
                if save.value_as_str(v).is_some_and(|s| s.is_empty()) {
                    Ok(0.0)
                } else {
                    Err("market event timing must be numeric")
                }
            }
            _ => match save.value_as_f64(v) {
                Some(n) => Ok(n),
                None => Err("market event timing must be numeric"),
            },
        }
    };
    Ok((read_num("startDay")?, read_num("durationInDays")?))
}

pub fn market_event_active(save: &Save, event_obj: u32, day: i64) -> bool {
    if save.prop_bool(event_obj, "stopped").unwrap_or(false) {
        return false;
    }
    let Ok((start, duration)) = market_event_timing(save, event_obj) else {
        return false;
    };
    let d = day as f64;
    start <= d && d < start + duration
}

type WikiMarketPrices = (
    HashMap<(String, String), f64>,
    HashMap<String, &'static str>,
);
type SiteItem = (String, Option<String>);
type EndsMap = HashMap<SiteItem, BTreeSet<SiteItem>>;
type MineProducts = (Vec<String>, HashMap<String, Vec<f64>>);
pub type StatementDay = (i64, HashMap<(String, i64), u32>);

fn wiki_market_prices(
    save: &Save,
    buildings: &BTreeMap<(String, i64), JsonValue>,
    day: i64,
) -> WikiMarketPrices {
    let mut blocked: HashMap<String, &'static str> = HashMap::new();
    for ev in save.root_items("marketEvents") {
        if ev.tag != TAG_OBJ {
            continue;
        }
        let Some(item) = save
            .prop_str(ev.payload, "itemName")
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let ev_type = save.prop_i64(ev.payload, "type").unwrap_or(0);
        if matches!(ev_type, 3 | 4) && market_event_active(save, ev.payload, day) {
            blocked.insert(item.to_string(), "Supply-event pricing unavailable");
        }
    }
    let mut prices: HashMap<(String, String), f64> = HashMap::new();
    for b in save.root_items("BuildingRegistrations") {
        if b.tag != TAG_OBJ {
            continue;
        }
        if save
            .prop_bool(b.payload, "temporarilyClosed")
            .unwrap_or(false)
        {
            continue;
        }
        if save
            .prop_str(b.payload, "BusinessName")
            .is_none_or(|s| s.is_empty())
        {
            continue;
        }
        let building = address_of(save, b.payload).and_then(|a| buildings.get(&a));
        let hood = hood_key(building);
        for line in save.prop_items(b.payload, "retailPrices") {
            if line.tag != TAG_OBJ {
                continue;
            }
            let Some(item) = save
                .prop_str(line.payload, "itemName")
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(raw_val) = save.prop_deref(line.payload, "price") else {
                continue;
            };
            let Some(price) = configured_price(save, raw_val) else {
                continue;
            };
            if save.value_as_f64(raw_val).unwrap_or(0.0) <= 0.0 {
                continue;
            }
            let Some(ref h) = hood else {
                blocked.insert(item.to_string(), "Seller location unavailable");
                continue;
            };
            let key = (item.to_string(), h.clone());
            prices
                .entry(key)
                .and_modify(|cur| {
                    if price < *cur {
                        *cur = price;
                    }
                })
                .or_insert(price);
        }
    }
    (prices, blocked)
}

#[derive(Clone)]
struct MarketCell {
    hood: String,
    demand: i64,
    providers: i64,
    monopoly: bool,
    sell: bool,
    hype: Option<i64>,
    market_price: Option<f64>,
    market_price_note: Option<&'static str>,
    delta: Option<i64>,
}

impl MarketCell {
    fn to_json(&self) -> JsonValue {
        let mut m = Map::new();
        m.insert("hood".to_string(), js(&self.hood));
        m.insert("demand".to_string(), ji(self.demand));
        m.insert("providers".to_string(), ji(self.providers));
        m.insert("monopoly".to_string(), jb(self.monopoly));
        m.insert("sell".to_string(), jb(self.sell));
        m.insert(
            "hype".to_string(),
            self.hype.map(ji).unwrap_or(JsonValue::Null),
        );
        m.insert(
            "marketPrice".to_string(),
            self.market_price.map(jf).unwrap_or(JsonValue::Null),
        );
        if let Some(note) = self.market_price_note {
            m.insert("marketPriceNote".to_string(), js(note));
        }
        m.insert(
            "delta".to_string(),
            self.delta.map(ji).unwrap_or(JsonValue::Null),
        );
        JsonValue::Object(m)
    }
}

struct MarketRow {
    item: String,
    slug: String,
    sell: bool,
    make: bool,
    cells: Vec<Option<MarketCell>>,
    peak: i64,
    rising: i64,
    hyped: bool,
    gap: Option<(String, i64, i64)>,
    office: bool,
}

impl MarketRow {
    fn to_json(&self) -> JsonValue {
        let mut m = Map::new();
        m.insert("item".to_string(), js(&self.item));
        m.insert("slug".to_string(), js(&self.slug));
        m.insert("sell".to_string(), jb(self.sell));
        m.insert("make".to_string(), jb(self.make));
        m.insert(
            "cells".to_string(),
            JsonValue::Array(
                self.cells
                    .iter()
                    .map(|c| {
                        c.as_ref()
                            .map(MarketCell::to_json)
                            .unwrap_or(JsonValue::Null)
                    })
                    .collect(),
            ),
        );
        m.insert("peak".to_string(), ji(self.peak));
        m.insert("rising".to_string(), ji(self.rising));
        m.insert("hyped".to_string(), jb(self.hyped));
        m.insert(
            "gap".to_string(),
            match &self.gap {
                Some((h, d, p)) => {
                    let mut gm = Map::new();
                    gm.insert("hood".to_string(), js(h));
                    gm.insert("demand".to_string(), ji(*d));
                    gm.insert("providers".to_string(), ji(*p));
                    JsonValue::Object(gm)
                }
                None => JsonValue::Null,
            },
        );
        m.insert("office".to_string(), jb(self.office));
        JsonValue::Object(m)
    }
}

fn type_catalogue(
    names: &Names,
    tradeable: &HashSet<String>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut catalogue = BTreeMap::new();
    for (kind, items) in type_catalogue_from_help(names) {
        let kept: BTreeSet<String> = items
            .into_iter()
            .filter(|i| tradeable.contains(i))
            .collect();
        if !kept.is_empty() {
            catalogue.insert(kind, kept);
        }
    }
    catalogue
}

fn family_of(
    catalogue: &BTreeMap<String, BTreeSet<String>>,
    names: &Names,
    mine: &HashSet<String>,
) -> HashMap<String, String> {
    let mut best: HashMap<String, String> = HashMap::new();
    let mut ordered: Vec<(&String, &BTreeSet<String>)> = catalogue.iter().collect();
    ordered.sort_by_key(|&(k, items)| (!mine.contains(k), items.len()));
    for (kind, items) in ordered {
        let label = names.label(Some(kind), "-");
        for item in items {
            best.entry(item.clone()).or_insert_with(|| label.clone());
        }
    }
    best
}

struct SingleMover {
    item: String,
    slug: String,
    hood: String,
    demand: i64,
    delta: i64,
    sell: bool,
}

fn group_movers(
    mut singles: Vec<SingleMover>,
    family: &HashMap<String, String>,
    opened_in: &HashMap<(String, String), Vec<(String, i64)>>,
) -> Vec<JsonValue> {
    singles.sort_by_key(|m| (!m.sell, -m.delta.abs()));
    struct Bucket {
        hood: String,
        family: String,
        up: bool,
        items: Vec<String>,
        deltas: Vec<i64>,
        demand: i64,
        sell: bool,
    }
    let mut buckets: Vec<Bucket> = Vec::new();
    let mut index: HashMap<(String, bool, String), usize> = HashMap::new();
    for row in singles {
        let fam = family
            .get(&row.slug)
            .cloned()
            .unwrap_or_else(|| row.item.clone());
        let up = row.delta > 0;
        let key = (row.hood.clone(), up, fam.clone());
        let bidx = match index.get(&key) {
            Some(&i) => i,
            None => {
                let i = buckets.len();
                index.insert(key, i);
                buckets.push(Bucket {
                    hood: row.hood,
                    family: fam,
                    up,
                    items: Vec::new(),
                    deltas: Vec::new(),
                    demand: 0,
                    sell: false,
                });
                i
            }
        };
        let b = &mut buckets[bidx];
        b.items.push(row.item);
        b.deltas.push(row.delta);
        b.demand = row.demand;
        b.sell = b.sell || row.sell;
    }

    let mut out: Vec<(bool, i64, JsonValue)> = Vec::with_capacity(buckets.len());
    for bucket in buckets {
        let count = bucket.deltas.len() as i64;
        let sum_d: i64 = bucket.deltas.iter().sum();
        let avg_delta = py_round_int((sum_d as f64) / (count as f64));
        let worst = if bucket.up {
            *bucket.deltas.iter().max().unwrap_or(&0)
        } else {
            *bucket.deltas.iter().min().unwrap_or(&0)
        };
        let blame = if !bucket.up {
            opened_in
                .get(&(bucket.hood.clone(), bucket.family.clone()))
                .and_then(|v| v.first())
        } else {
            None
        };
        let mut m = Map::new();
        m.insert("hood".to_string(), js(&bucket.hood));
        m.insert("family".to_string(), js(&bucket.family));
        m.insert("up".to_string(), jb(bucket.up));
        m.insert("count".to_string(), ji(count));
        m.insert(
            "items".to_string(),
            JsonValue::Array(bucket.items.into_iter().take(3).map(js).collect()),
        );
        m.insert("delta".to_string(), ji(avg_delta));
        m.insert("worst".to_string(), ji(worst));
        m.insert("demand".to_string(), ji(bucket.demand));
        m.insert("sell".to_string(), jb(bucket.sell));
        m.insert(
            "openedHere".to_string(),
            blame.map(|(n, _)| js(n)).unwrap_or(JsonValue::Null),
        );
        m.insert(
            "openedDay".to_string(),
            blame.map(|(_, d)| ji(*d)).unwrap_or(JsonValue::Null),
        );
        out.push((!bucket.sell, -avg_delta.abs() * count, JsonValue::Object(m)));
    }
    out.sort_by_key(|&(ns, score, _)| (ns, score));
    out.into_iter().take(6).map(|(_, _, v)| v).collect()
}

fn type_demand(
    catalogue: &BTreeMap<String, BTreeSet<String>>,
    by_item_hood: &HashMap<(String, String), MarketCell>,
    hoods: &[String],
    names: &Names,
    mine: &HashSet<String>,
    stores: &HashSet<(String, String)>,
) -> Vec<JsonValue> {
    let mut rows: Vec<(i64, String, JsonValue)> = Vec::new();
    for (kind, items) in catalogue {
        let mut cells: Vec<JsonValue> = Vec::with_capacity(hoods.len());
        let mut peak: Option<i64> = None;
        for hood in hoods {
            let scores: Vec<&MarketCell> = items
                .iter()
                .filter_map(|item| by_item_hood.get(&(item.clone(), hood.clone())))
                .collect();
            if scores.is_empty() {
                cells.push(JsonValue::Null);
                continue;
            }
            let n = scores.len() as f64;
            let dem = py_round_int(scores.iter().map(|c| c.demand as f64).sum::<f64>() / n);
            let prov = py_round_int(scores.iter().map(|c| c.providers as f64).sum::<f64>() / n);
            let sell_cnt = scores.iter().filter(|c| c.sell).count() as i64;
            peak = Some(match peak {
                Some(p) => p.max(dem),
                None => dem,
            });
            let mut cm = Map::new();
            cm.insert("hood".to_string(), js(hood));
            cm.insert("demand".to_string(), ji(dem));
            cm.insert("count".to_string(), ji(scores.len() as i64));
            cm.insert("providers".to_string(), ji(prov));
            cm.insert("sell".to_string(), ji(sell_cnt));
            cm.insert(
                "here".to_string(),
                jb(stores.contains(&(kind.clone(), hood.clone()))),
            );
            cells.push(JsonValue::Object(cm));
        }
        let Some(pk) = peak else {
            continue;
        };
        let label = names.label(Some(kind), "-");
        let mut rm = Map::new();
        rm.insert("type".to_string(), js(&label));
        rm.insert("slug".to_string(), js(kind));
        rm.insert("products".to_string(), ji(items.len() as i64));
        rm.insert("mine".to_string(), jb(mine.contains(kind)));
        rm.insert("cells".to_string(), JsonValue::Array(cells));
        rm.insert("peak".to_string(), ji(pk));
        rows.push((-pk, label, JsonValue::Object(rm)));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    rows.into_iter().map(|(_, _, v)| v).collect()
}

fn office_demand(
    catalogue: &BTreeMap<String, BTreeSet<String>>,
    by_item_hood: &HashMap<(String, String), MarketCell>,
    hoods: &[String],
    names: &Names,
    mine: &HashSet<String>,
    stores: &HashSet<(String, String)>,
) -> Vec<JsonValue> {
    let mut rows: Vec<(i64, String, JsonValue)> = Vec::new();
    for (kind, fees) in catalogue {
        let mut cells: Vec<JsonValue> = Vec::with_capacity(hoods.len());
        let mut peak: Option<i64> = None;
        for hood in hoods {
            let scores: Vec<&MarketCell> = fees
                .iter()
                .filter_map(|fee| by_item_hood.get(&(fee.clone(), hood.clone())))
                .collect();
            if scores.is_empty() {
                cells.push(JsonValue::Null);
                continue;
            }
            let n = scores.len() as f64;
            let dem = py_round_int(scores.iter().map(|c| c.demand as f64).sum::<f64>() / n);
            let prov = py_round_int(scores.iter().map(|c| c.providers as f64).sum::<f64>() / n);
            let max_hype = scores
                .iter()
                .map(|c| c.hype.unwrap_or(0))
                .max()
                .unwrap_or(0);
            let deltas: Vec<i64> = scores.iter().filter_map(|c| c.delta).collect();
            let avg_delta = if deltas.is_empty() {
                None
            } else {
                Some(py_round_int(
                    (deltas.iter().sum::<i64>() as f64) / (deltas.len() as f64),
                ))
            };
            peak = Some(match peak {
                Some(p) => p.max(dem),
                None => dem,
            });
            let mut cm = Map::new();
            cm.insert("hood".to_string(), js(hood));
            cm.insert("demand".to_string(), ji(dem));
            cm.insert("providers".to_string(), ji(prov));
            cm.insert(
                "hype".to_string(),
                if max_hype != 0 {
                    ji(max_hype)
                } else {
                    JsonValue::Null
                },
            );
            cm.insert(
                "delta".to_string(),
                avg_delta.map(ji).unwrap_or(JsonValue::Null),
            );
            cm.insert(
                "here".to_string(),
                jb(stores.contains(&(kind.clone(), hood.clone()))),
            );
            cells.push(JsonValue::Object(cm));
        }
        let Some(pk) = peak else {
            continue;
        };
        let label = names.label(Some(kind), "-");
        let fee_slugs: Vec<String> = fees.iter().cloned().collect();
        let fee_labels: Vec<JsonValue> = fee_slugs
            .iter()
            .map(|f| js(names.label(Some(f), "-")))
            .collect();
        let mut rm = Map::new();
        rm.insert("type".to_string(), js(&label));
        rm.insert("slug".to_string(), js(kind));
        rm.insert("fees".to_string(), JsonValue::Array(fee_labels));
        rm.insert(
            "feeSlugs".to_string(),
            JsonValue::Array(fee_slugs.into_iter().map(js).collect()),
        );
        rm.insert("mine".to_string(), jb(mine.contains(kind)));
        rm.insert("cells".to_string(), JsonValue::Array(cells));
        rm.insert("peak".to_string(), ji(pk));
        rows.push((-pk, label, JsonValue::Object(rm)));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    rows.into_iter().map(|(_, _, v)| v).collect()
}

fn group_hype(
    hype_order: &[(String, String)],
    hype: &HashMap<(String, String), i64>,
    starts: &HashMap<(String, String), i64>,
    names: &Names,
    sells: &HashMap<String, HashSet<String>>,
    makes: &HashSet<String>,
) -> Vec<JsonValue> {
    let mut waves_order: Vec<(String, i64)> = Vec::new();
    let mut waves: HashMap<(String, i64), Vec<String>> = HashMap::new();
    for (item, hood) in hype_order {
        let left = hype[&(item.clone(), hood.clone())];
        let key = (hood.clone(), left);
        if !waves.contains_key(&key) {
            waves_order.push(key.clone());
        }
        waves.entry(key).or_default().push(item.clone());
    }
    let mut out: Vec<(bool, i64, JsonValue)> = Vec::with_capacity(waves_order.len());
    for (hood, left) in waves_order {
        let mut items = waves.remove(&(hood.clone(), left)).unwrap_or_default();
        let began = items
            .iter()
            .map(|i| starts.get(&(i.clone(), hood.clone())).copied().unwrap_or(0))
            .min()
            .unwrap_or(0);
        items.sort();
        let mine = items
            .iter()
            .any(|i| sells.contains_key(i) || makes.contains(i));
        let sell_here = items
            .iter()
            .any(|i| sells.get(i).is_some_and(|hs| hs.contains(&hood)));
        let labels: Vec<JsonValue> = items
            .iter()
            .map(|i| js(names.label(Some(i), "-")))
            .collect();
        let count = items.len() as i64;
        let slugs: Vec<JsonValue> = items.into_iter().map(js).collect();
        let mut wm = Map::new();
        wm.insert("hood".to_string(), js(&hood));
        wm.insert("daysLeft".to_string(), ji(left));
        wm.insert("startDay".to_string(), ji(began));
        wm.insert("items".to_string(), JsonValue::Array(labels));
        wm.insert("slugs".to_string(), JsonValue::Array(slugs));
        wm.insert("count".to_string(), ji(count));
        wm.insert("mine".to_string(), jb(mine));
        wm.insert("sellHere".to_string(), jb(sell_here));
        out.push((!mine, -left, JsonValue::Object(wm)));
    }
    out.sort_by_key(|&(nm, neg_left, _)| (nm, neg_left));
    out.into_iter().map(|(_, _, v)| v).collect()
}

fn group_shortages(shortages: Vec<Map<String, JsonValue>>) -> Vec<JsonValue> {
    let mut order: Vec<(String, String)> = Vec::new();
    let mut grouped: HashMap<(String, String), Map<String, JsonValue>> = HashMap::new();
    for mut row in shortages {
        let slug = row
            .get("slug")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let kind = row
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let key = (slug, kind);
        if let Some(existing) = grouped.get_mut(&key) {
            let cnt = existing.get("count").and_then(|v| v.as_i64()).unwrap_or(0) + 1;
            let cur_dl = existing
                .get("daysLeft")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let row_dl = row.get("daysLeft").and_then(|v| v.as_i64()).unwrap_or(0);
            existing.insert("count".to_string(), ji(cnt));
            existing.insert("daysLeft".to_string(), ji(cur_dl.max(row_dl)));
        } else {
            row.insert("count".to_string(), ji(1));
            order.push(key.clone());
            grouped.insert(key, row);
        }
    }
    let mut out: Vec<(bool, i64, JsonValue)> = order
        .into_iter()
        .filter_map(|k| grouped.remove(&k))
        .map(|m| {
            let mine = m.get("mine").and_then(|v| v.as_bool()).unwrap_or(false);
            let dl = m.get("daysLeft").and_then(|v| v.as_i64()).unwrap_or(0);
            (!mine, -dl, JsonValue::Object(m))
        })
        .collect();
    out.sort_by_key(|&(nm, neg_dl, _)| (nm, neg_dl));
    out.into_iter().map(|(_, _, v)| v).collect()
}

pub fn market(
    save: &Save,
    names: &Names,
    static_data: &StaticData,
    businesses: &[JsonValue],
    day: i64,
    history: &mut History,
    character: &str,
) -> JsonValue {
    let trading: Vec<&JsonValue> = businesses
        .iter()
        .filter(|b| {
            let hood = b
                .get("neighbourhood")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let st = b.get("status").and_then(|v| v.as_str()).unwrap_or("");
            !hood.is_empty() && matches!(st, "retail" | "office")
        })
        .collect();

    let mut sells: HashMap<String, HashSet<String>> = HashMap::new();
    for b in &trading {
        let hood = b
            .get("neighbourhood")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if let Some(lines) = b.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                let price = line.get("price").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let retired = line
                    .get("retired")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if price != 0.0
                    && !retired
                    && let Some(slug) = line.get("slug").and_then(|v| v.as_str())
                {
                    sells
                        .entry(slug.to_string())
                        .or_default()
                        .insert(hood.clone());
                }
            }
        }
    }

    let mut makes: HashSet<String> = HashSet::new();
    for plan in save.root_items("logisticsManagerPlans") {
        if plan.tag != TAG_OBJ || !save.prop_bool(plan.payload, "isFactory").unwrap_or(false) {
            continue;
        }
        for dest in save.prop_items(plan.payload, "destinations") {
            if dest.tag != TAG_OBJ {
                continue;
            }
            for target in save.prop_items(dest.payload, "stockTargets") {
                if target.tag == TAG_OBJ
                    && let Some(item) = save.prop_str(target.payload, "itemName")
                {
                    makes.insert(item.to_string());
                }
            }
        }
    }

    let mut hype_order: Vec<(String, String)> = Vec::new();
    let mut hype: HashMap<(String, String), i64> = HashMap::new();
    let mut starts: HashMap<(String, String), i64> = HashMap::new();
    let mut shortages: Vec<Map<String, JsonValue>> = Vec::new();
    for event in save.root_items("marketEvents") {
        if event.tag != TAG_OBJ {
            continue;
        }
        let (start_f, span_f) = market_event_timing(save, event.payload).unwrap_or((0.0, 0.0));
        let start = start_f as i64;
        let span = span_f as i64;
        let left = start + span - day;
        if !market_event_active(save, event.payload, day) {
            continue;
        }
        let Some(item) = save
            .prop_str(event.payload, "itemName")
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let ev_type = save.prop_i64(event.payload, "type").unwrap_or(0);
        if ev_type == HYPE_EVENT {
            let hood = save
                .prop_str(event.payload, "neighbourhood")
                .unwrap_or("")
                .to_string();
            let key = (item.to_string(), hood);
            if !hype.contains_key(&key) {
                hype_order.push(key.clone());
            }
            hype.insert(key.clone(), left);
            starts.insert(key, start);
        } else if let Some(kind) = supplier_event_kind(ev_type) {
            let has_addr = save
                .prop_obj(event.payload, "address")
                .is_some_and(|o| save.obj_prop_len(o, save.objects[o as usize]) > 0);
            let addr = save
                .get_prop_by_name(event.payload, "address")
                .and_then(|v| save.address(v));
            let ev_hood = save.prop_str(event.payload, "neighbourhood");
            let where_s = if has_addr {
                importer_name(names, addr.as_ref())
            } else {
                names.label(ev_hood, "-")
            };
            let hood_val = if has_addr {
                JsonValue::Null
            } else {
                ev_hood
                    .filter(|s| !s.is_empty())
                    .map(js)
                    .unwrap_or(JsonValue::Null)
            };
            let sk_val = if has_addr {
                let sk = site_key(addr.as_ref());
                if sk.is_empty() {
                    JsonValue::Null
                } else {
                    js(sk)
                }
            } else {
                JsonValue::Null
            };
            let mine = sells.contains_key(item) || makes.contains(item);
            let mut sm = Map::new();
            sm.insert("item".to_string(), js(names.label(Some(item), "-")));
            sm.insert("slug".to_string(), js(item));
            sm.insert("kind".to_string(), js(kind));
            sm.insert("where".to_string(), js(where_s));
            sm.insert("hood".to_string(), hood_val);
            sm.insert("siteKey".to_string(), sk_val);
            sm.insert("daysLeft".to_string(), ji(left));
            sm.insert("mine".to_string(), jb(mine));
            shortages.push(sm);
        }
    }
    shortages.sort_by_key(|s| {
        let mine = s.get("mine").and_then(|v| v.as_bool()).unwrap_or(false);
        let dl = s.get("daysLeft").and_then(|v| v.as_i64()).unwrap_or(0);
        (!mine, dl)
    });

    let buildings = static_data.resolved_buildings(save);
    let (market_prices, price_gaps) = wiki_market_prices(save, &buildings, day);
    let mut hoods: Vec<String> = Vec::new();
    let mut hoods_seen: HashSet<String> = HashSet::new();
    let mut today_snapshot = Map::new();
    let mut raw_rows: Vec<(String, String, bool, bool, Vec<MarketCell>)> = Vec::new();

    for entry in save.root_items("productMarketEntries") {
        if entry.tag != TAG_OBJ {
            continue;
        }
        let Some(item) = save.prop_str(entry.payload, "itemName") else {
            continue;
        };
        let mut cells: Vec<MarketCell> = Vec::new();
        for val in save.prop_items(entry.payload, "demandValues") {
            if val.tag != TAG_OBJ {
                continue;
            }
            let Some(hood) = save.prop_str(val.payload, "neighborhood") else {
                continue;
            };
            if hood == GLOBAL_HOOD {
                continue;
            }
            if hoods_seen.insert(hood.to_string()) {
                hoods.push(hood.to_string());
            }
            let demand = save.prop_i64(val.payload, "demand").unwrap_or(0);
            let providers = save.prop_i64(val.payload, "providers").unwrap_or(0);
            let monopoly = save
                .prop_bool(val.payload, "hasPlayerMonopoly")
                .unwrap_or(false);
            today_snapshot.insert(
                format!("{item}|{}", names.label(Some(hood), "-")),
                ji(demand),
            );
            let market_price = if price_gaps.contains_key(item) {
                None
            } else {
                market_prices
                    .get(&(item.to_string(), hood.to_string()))
                    .copied()
            };
            let price_note = price_gaps.get(item).copied().or_else(|| {
                if market_price.is_none() {
                    Some("No eligible seller; game fallback unavailable")
                } else {
                    None
                }
            });
            let sell_here = sells.get(item).is_some_and(|hs| hs.contains(hood));
            let cell_hype = hype.get(&(item.to_string(), hood.to_string())).copied();
            cells.push(MarketCell {
                hood: hood.to_string(),
                demand,
                providers,
                monopoly,
                sell: sell_here,
                hype: cell_hype,
                market_price,
                market_price_note: price_note,
                delta: None,
            });
        }
        if !cells.is_empty() {
            raw_rows.push((
                names.label(Some(item), "-"),
                item.to_string(),
                sells.get(item).is_some_and(|hs| !hs.is_empty()),
                makes.contains(item),
                cells,
            ));
        }
    }

    let tradeable: HashSet<String> = raw_rows.iter().map(|r| r.1.clone()).collect();
    let catalogue = type_catalogue(names, &tradeable);
    let mine_types: HashSet<String> = businesses
        .iter()
        .filter(|b| {
            matches!(
                b.get("status").and_then(|v| v.as_str()).unwrap_or(""),
                "retail" | "office"
            )
        })
        .filter_map(|b| {
            b.get("typeSlug")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .collect();

    let seen = history.demand(character, day, JsonValue::Object(today_snapshot));
    let span = seen.get("span").and_then(|v| v.as_i64()).unwrap_or(0);
    let tracked_days = seen.get("days").and_then(|v| v.as_i64()).unwrap_or(0);
    let empty_was = Map::new();
    let was_map = seen
        .get("was")
        .and_then(|v| v.as_object())
        .unwrap_or(&empty_was);

    let mut by_item_hood: HashMap<(String, String), MarketCell> = HashMap::new();
    for (_, slug, _, _, cells) in &mut raw_rows {
        for cell in cells.iter_mut() {
            let snap_key = format!("{slug}|{}", names.label(Some(&cell.hood), "-"));
            cell.delta = was_map
                .get(&snap_key)
                .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
                .map(|was| cell.demand - was);
            by_item_hood.insert((slug.clone(), cell.hood.clone()), cell.clone());
        }
    }

    hoods.sort_by_cached_key(|h| names.label(Some(h), "-"));

    let mut rows: Vec<MarketRow> = Vec::with_capacity(raw_rows.len());
    for (item, slug, sell, make, cells) in raw_rows {
        let mut by_hood: HashMap<String, MarketCell> = HashMap::with_capacity(cells.len());
        for c in cells {
            by_hood.insert(c.hood.clone(), c);
        }
        let ordered_cells: Vec<Option<MarketCell>> =
            hoods.iter().map(|h| by_hood.remove(h)).collect();
        let live: Vec<&MarketCell> = ordered_cells.iter().filter_map(|c| c.as_ref()).collect();
        let peak = live.iter().map(|c| c.demand).max().unwrap_or(0);
        let rising = live.iter().map(|c| c.delta.unwrap_or(0)).max().unwrap_or(0);
        let hyped = live.iter().any(|c| c.hype.is_some_and(|h| h != 0));
        let mut best: Option<&MarketCell> = None;
        for c in live.iter().copied().filter(|c| !c.sell) {
            let key = (c.demand, -c.providers);
            let better = match best {
                None => true,
                Some(b) => key > (b.demand, -b.providers),
            };
            if better {
                best = Some(c);
            }
        }
        let gap = best.map(|b| (b.hood.clone(), b.demand, b.providers));
        rows.push(MarketRow {
            item,
            slug,
            sell,
            make,
            cells: ordered_cells,
            peak,
            rising,
            hyped,
            gap,
            office: false,
        });
    }
    rows.sort_by_key(|r| (!(r.sell || r.make), -r.peak));

    let mut gaps: Vec<(i64, i64, JsonValue)> = Vec::new();
    for row in &rows {
        for cell in row.cells.iter().flatten() {
            if cell.sell || cell.demand < 50 {
                continue;
            }
            let mut gm = Map::new();
            gm.insert("item".to_string(), js(&row.item));
            gm.insert("slug".to_string(), js(&row.slug));
            gm.insert("hood".to_string(), js(&cell.hood));
            gm.insert("demand".to_string(), ji(cell.demand));
            gm.insert("providers".to_string(), ji(cell.providers));
            gm.insert("make".to_string(), jb(row.make));
            gm.insert(
                "hype".to_string(),
                cell.hype.map(ji).unwrap_or(JsonValue::Null),
            );
            gaps.push((cell.providers, -cell.demand, JsonValue::Object(gm)));
        }
    }
    gaps.sort_by_key(|&(prov, neg_dem, _)| (prov, neg_dem));
    let top_gaps: Vec<JsonValue> = gaps.into_iter().take(20).map(|(_, _, v)| v).collect();

    let mut singles: Vec<SingleMover> = Vec::new();
    if span != 0 {
        for row in &rows {
            for cell in row.cells.iter().flatten() {
                if let Some(d) = cell.delta
                    && d.abs() >= 5
                {
                    singles.push(SingleMover {
                        item: row.item.clone(),
                        slug: row.slug.clone(),
                        hood: cell.hood.clone(),
                        demand: cell.demand,
                        delta: d,
                        sell: cell.sell,
                    });
                }
            }
        }
    }
    let mut opened_in: HashMap<(String, String), Vec<(String, i64)>> = HashMap::new();
    if span != 0 {
        for b in &trading {
            let opened = b.get("opened").and_then(|v| v.as_i64()).unwrap_or(0);
            if day - opened <= span {
                let hood = b
                    .get("neighbourhood")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let btype = b
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let name = b
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                opened_in
                    .entry((hood, btype))
                    .or_default()
                    .push((name, opened));
            }
        }
    }
    let fam = family_of(&catalogue, names, &mine_types);
    let movers = group_movers(singles, &fam, &opened_in);

    let stores: HashSet<(String, String)> = trading
        .iter()
        .filter_map(|b| {
            let ts = b.get("typeSlug").and_then(|v| v.as_str())?;
            let h = b.get("neighbourhood").and_then(|v| v.as_str())?;
            Some((ts.to_string(), h.to_string()))
        })
        .collect();
    let shops: BTreeMap<String, BTreeSet<String>> = catalogue
        .iter()
        .filter(|(k, _)| !is_office_type(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let offices: BTreeMap<String, BTreeSet<String>> = catalogue
        .iter()
        .filter(|(k, _)| is_office_type(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let fees: HashSet<String> = offices.values().flat_map(|s| s.iter().cloned()).collect();
    for row in &mut rows {
        row.office = fees.contains(&row.slug);
    }

    let types_out = type_demand(&shops, &by_item_hood, &hoods, names, &mine_types, &stores);
    let offices_out = office_demand(&offices, &by_item_hood, &hoods, names, &mine_types, &stores);
    let office_hoods: HashSet<Option<String>> = buildings
        .values()
        .filter(|r| r.get("t").and_then(|v| v.as_str()) == Some("office"))
        .map(|r| hood_key(Some(r)))
        .collect();
    let no_offices: Vec<JsonValue> = if !office_hoods.is_empty() {
        hoods
            .iter()
            .filter(|h| !office_hoods.contains(&Some((*h).clone())))
            .map(js)
            .collect()
    } else {
        Vec::new()
    };

    let mut cat_map = Map::new();
    for (kind, items) in &catalogue {
        cat_map.insert(
            kind.clone(),
            JsonValue::Array(items.iter().map(js).collect()),
        );
    }

    let mut out = Map::new();
    out.insert(
        "hoods".to_string(),
        JsonValue::Array(hoods.iter().map(js).collect()),
    );
    out.insert(
        "rows".to_string(),
        JsonValue::Array(rows.iter().map(MarketRow::to_json).collect()),
    );
    out.insert("catalogue".to_string(), JsonValue::Object(cat_map));
    out.insert("types".to_string(), JsonValue::Array(types_out));
    out.insert("offices".to_string(), JsonValue::Array(offices_out));
    out.insert("noOffices".to_string(), JsonValue::Array(no_offices));
    out.insert("movers".to_string(), JsonValue::Array(movers));
    out.insert(
        "hype".to_string(),
        JsonValue::Array(group_hype(
            &hype_order,
            &hype,
            &starts,
            names,
            &sells,
            &makes,
        )),
    );
    out.insert(
        "shortages".to_string(),
        JsonValue::Array(group_shortages(shortages)),
    );
    out.insert("gaps".to_string(), JsonValue::Array(top_gaps));
    out.insert("trendDays".to_string(), ji(span));
    out.insert("trackedDays".to_string(), ji(tracked_days));
    JsonValue::Object(out)
}

pub fn cash_flow(ledger: &[JsonValue], daily: &[JsonValue], day: i64) -> Option<JsonValue> {
    if ledger.len() < 2 {
        return None;
    }
    let latest = ledger.last()?;
    let earlier: Vec<&JsonValue> = ledger
        .iter()
        .filter(|e| {
            e.get("day")
                .and_then(|v| v.as_i64())
                .is_some_and(|d| d < day)
        })
        .collect();
    if earlier.is_empty() {
        return None;
    }
    let target = day - TREND_WINDOW;
    let mut ref_entry = earlier[0];
    let mut best_dist = (ref_entry.get("day").and_then(|v| v.as_i64()).unwrap_or(0) - target).abs();
    for &e in &earlier[1..] {
        let dist = (e.get("day").and_then(|v| v.as_i64()).unwrap_or(0) - target).abs();
        if dist < best_dist {
            best_dist = dist;
            ref_entry = e;
        }
    }
    let ref_day = ref_entry.get("day").and_then(|v| v.as_i64()).unwrap_or(0);
    let booked = py_sum_f64(
        daily
            .iter()
            .filter(|d| {
                d.get("day")
                    .and_then(|v| v.as_i64())
                    .is_some_and(|dd| ref_day <= dd && dd < day)
            })
            .map(|d| d.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0)),
    );
    let cash_from = ref_entry
        .get("cash")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let cash_to = latest.get("cash").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let change = cash_to - cash_from;
    let mut flow = Map::new();
    flow.insert("days".to_string(), ji(day - ref_day));
    flow.insert("fromDay".to_string(), ji(ref_day));
    flow.insert(
        "cashFrom".to_string(),
        ref_entry.get("cash").cloned().unwrap_or(jf(0.0)),
    );
    flow.insert(
        "cashTo".to_string(),
        latest.get("cash").cloned().unwrap_or(jf(0.0)),
    );
    flow.insert("cashChange".to_string(), py_money_json(change));
    flow.insert("profit".to_string(), py_money_json(booked));
    flow.insert("reinvested".to_string(), py_money_json(booked - change));
    let ref_nw = ref_entry.get("netWorth").filter(|v| !v.is_null());
    let lat_nw = latest.get("netWorth").filter(|v| !v.is_null());
    if let (Some(rn), Some(ln)) = (ref_nw, lat_nw) {
        let diff = ln.as_f64().unwrap_or(0.0) - rn.as_f64().unwrap_or(0.0);
        flow.insert("netWorthFrom".to_string(), rn.clone());
        flow.insert("netWorthTo".to_string(), ln.clone());
        flow.insert("netWorthChange".to_string(), py_money_json(diff));
    } else {
        flow.insert("netWorthFrom".to_string(), JsonValue::Null);
        flow.insert("netWorthTo".to_string(), JsonValue::Null);
        flow.insert("netWorthChange".to_string(), JsonValue::Null);
    }
    Some(JsonValue::Object(flow))
}

pub fn site_trends(businesses: &[JsonValue], day: i64) -> Vec<JsonValue> {
    let mut out = Vec::new();
    for (i, b) in businesses.iter().enumerate() {
        if b.get("status").and_then(|v| v.as_str()) == Some("vacant") {
            continue;
        }
        let mut series: HashMap<i64, f64> = HashMap::new();
        if let Some(arr) = b.get("series").and_then(|v| v.as_array()) {
            for s in arr {
                if let Some(d) = s.get("day").and_then(|v| v.as_i64()) {
                    let rev = s.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    series.insert(d, rev);
                }
            }
        }
        let last: Vec<f64> = ((day - 7)..day)
            .filter_map(|d| series.get(&d).copied())
            .collect();
        let prev: Vec<f64> = ((day - 14)..(day - 7))
            .filter_map(|d| series.get(&d).copied())
            .collect();
        let opened = b.get("opened").and_then(|v| v.as_i64()).unwrap_or(0);
        let ready = day - opened >= TREND_MIN_DAYS && last.len() == 7 && prev.len() == 7;
        let last7_raw = py_sum_f64(last.iter().copied());
        let prev7_raw = py_sum_f64(prev.iter().copied());
        let last7 = money(last7_raw);
        let prev7 = money(prev7_raw);
        let change = if ready && prev7 != 0.0 {
            jf_raw(py_round((last7 - prev7) / prev7, 4))
        } else {
            JsonValue::Null
        };
        let mut row = Map::new();
        row.insert("s".to_string(), ji(i as i64));
        row.insert(
            "key".to_string(),
            b.get("key").cloned().unwrap_or_else(|| js("")),
        );
        row.insert("ready".to_string(), jb(ready));
        row.insert("last7".to_string(), py_money_json(last7_raw));
        row.insert("prev7".to_string(), py_money_json(prev7_raw));
        row.insert("change".to_string(), change);
        out.push(JsonValue::Object(row));
    }
    out
}

pub fn plural(label: &str) -> String {
    if label.ends_with('s') {
        return label.to_string();
    }
    let chars: Vec<char> = label.chars().collect();
    if chars.len() > 1
        && chars[chars.len() - 1] == 'y'
        && !matches!(
            chars[chars.len() - 2].to_ascii_lowercase(),
            'a' | 'e' | 'i' | 'o' | 'u'
        )
    {
        let prefix: String = chars[..chars.len() - 1].iter().collect();
        return format!("{prefix}ies");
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

fn build_chain_row(
    name: JsonValue,
    members: &[&JsonValue],
    fed_by: &HashMap<String, String>,
    by_key: &HashMap<String, &JsonValue>,
    by_trend: &HashMap<String, &JsonValue>,
) -> JsonValue {
    let index: HashSet<&str> = members
        .iter()
        .filter_map(|b| b.get("key").and_then(|v| v.as_str()))
        .collect();
    let revenue = py_sum_f64(
        members
            .iter()
            .map(|b| b.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0)),
    );
    let cost = py_sum_f64(members.iter().map(|b| {
        let base = py_sum_f64(
            COST_KEYS
                .iter()
                .map(|k| b.get(*k).and_then(|v| v.as_f64()).unwrap_or(0.0)),
        );
        let ee = b.get("economyExpansion");
        let ee_cost = ee
            .and_then(|e| e.get("cost"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let ee_inst = ee
            .and_then(|e| e.get("installation"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        base + ee_cost + ee_inst
    }));
    let profit = py_sum_f64(
        members
            .iter()
            .map(|b| b.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0)),
    );
    let external = py_sum_f64(
        members
            .iter()
            .filter(|b| {
                !ENDS_A_CHAIN.contains(&b.get("status").and_then(|v| v.as_str()).unwrap_or(""))
            })
            .map(|b| b.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0)),
    );

    let mut outside: HashSet<&str> = HashSet::new();
    for b in members {
        if let Some(k) = b.get("key").and_then(|v| v.as_str())
            && let Some(src) = fed_by.get(k)
            && !index.contains(src.as_str())
        {
            outside.insert(src.as_str());
        }
    }
    let mut supplied_by: Vec<String> = outside
        .into_iter()
        .filter_map(|k| {
            by_key
                .get(k)
                .and_then(|b| b.get("name"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .collect();
    supplied_by.sort();

    let earners: Vec<&JsonValue> = members
        .iter()
        .copied()
        .filter(|b| b.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0) > 0.0)
        .collect();
    let trend_rows: Vec<&JsonValue> = earners
        .iter()
        .filter_map(|b| {
            b.get("key")
                .and_then(|v| v.as_str())
                .and_then(|k| by_trend.get(k).copied())
        })
        .collect();
    let ready = !trend_rows.is_empty()
        && trend_rows.len() == earners.len()
        && trend_rows
            .iter()
            .all(|r| r.get("ready").and_then(|v| v.as_bool()).unwrap_or(false));
    let last7_raw: Option<f64> = if ready {
        Some(py_sum_f64(trend_rows.iter().map(|r| {
            r.get("last7").and_then(|v| v.as_f64()).unwrap_or(0.0)
        })))
    } else {
        None
    };
    let prev7_raw: Option<f64> = if ready {
        Some(py_sum_f64(trend_rows.iter().map(|r| {
            r.get("prev7").and_then(|v| v.as_f64()).unwrap_or(0.0)
        })))
    } else {
        None
    };
    let last7_val = last7_raw.map(money);
    let prev7_val = prev7_raw.map(money);
    let change = match (last7_val, prev7_val) {
        (Some(l7), Some(p7)) if ready && p7 != 0.0 => jf_raw(py_round((l7 - p7) / p7, 4)),
        _ => JsonValue::Null,
    };

    let staff_sum: i64 = members
        .iter()
        .map(|b| b.get("staff").and_then(|v| v.as_i64()).unwrap_or(0))
        .sum();

    let mut out = Map::new();
    out.insert("name".to_string(), name);
    out.insert(
        "sites".to_string(),
        JsonValue::Array(
            members
                .iter()
                .map(|b| b.get("key").cloned().unwrap_or_else(|| js("")))
                .collect(),
        ),
    );
    out.insert("count".to_string(), ji(members.len() as i64));
    out.insert("revenue".to_string(), py_money_json(revenue));
    out.insert(
        "retailRevenue".to_string(),
        py_money_json(revenue - external),
    );
    out.insert("external".to_string(), py_money_json(external));
    out.insert("cost".to_string(), py_money_json(cost));
    out.insert("profit".to_string(), py_money_json(profit));
    out.insert(
        "margin".to_string(),
        if revenue != 0.0 {
            jf_raw(py_round(profit / revenue * 100.0, 1))
        } else {
            JsonValue::Null
        },
    );
    out.insert(
        "last7".to_string(),
        last7_raw.map(py_money_json).unwrap_or(JsonValue::Null),
    );
    out.insert(
        "prev7".to_string(),
        prev7_raw.map(py_money_json).unwrap_or(JsonValue::Null),
    );
    out.insert("change".to_string(), change);
    out.insert("staff".to_string(), ji(staff_sum));
    out.insert(
        "suppliedBy".to_string(),
        JsonValue::Array(supplied_by.into_iter().map(js).collect()),
    );
    for k in COST_KEYS {
        let sum_k = py_sum_f64(
            members
                .iter()
                .map(|b| b.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0)),
        );
        out.insert(k.to_string(), py_money_json(sum_k));
    }
    if members.iter().any(|b| {
        b.as_object()
            .is_some_and(|m| m.contains_key("economyExpansion"))
    }) {
        let ee_cost = py_sum_f64(members.iter().map(|b| {
            b.get("economyExpansion")
                .and_then(|e| e.get("cost"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
        }));
        let ee_inst = py_sum_f64(members.iter().map(|b| {
            b.get("economyExpansion")
                .and_then(|e| e.get("installation"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
        }));
        let mut comps = Map::new();
        for component in EE_COMPONENTS {
            let present = members.iter().any(|b| {
                b.get("economyExpansion")
                    .and_then(|e| e.get("components"))
                    .and_then(|c| c.as_object())
                    .is_some_and(|m| m.contains_key(component))
            });
            if present {
                let sum_c = py_sum_f64(members.iter().map(|b| {
                    b.get("economyExpansion")
                        .and_then(|e| e.get("components"))
                        .and_then(|c| c.get(component))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0)
                }));
                comps.insert(component.to_string(), py_money_json(sum_c));
            }
        }
        let mut ee_map = Map::new();
        ee_map.insert("cost".to_string(), py_money_json(ee_cost));
        ee_map.insert("installation".to_string(), py_money_json(ee_inst));
        ee_map.insert("components".to_string(), JsonValue::Object(comps));
        out.insert("economyExpansion".to_string(), JsonValue::Object(ee_map));
    }
    JsonValue::Object(out)
}

pub fn chains(save: &Save, businesses: &[JsonValue], trends: &[JsonValue]) -> Vec<JsonValue> {
    let by_key: HashMap<String, &JsonValue> = businesses
        .iter()
        .filter_map(|b| {
            b.get("key")
                .and_then(|v| v.as_str())
                .map(|k| (k.to_string(), b))
        })
        .collect();

    let mut line_sources: Vec<String> = Vec::new();
    let mut lines: HashMap<String, Vec<(String, Option<String>)>> = HashMap::new();
    let mut lines_seen: HashMap<String, HashSet<(String, Option<String>)>> = HashMap::new();
    let mut arriving: HashMap<String, Vec<Option<String>>> = HashMap::new();
    let mut arriving_seen: HashMap<String, HashSet<Option<String>>> = HashMap::new();
    let mut fed_by: HashMap<String, String> = HashMap::new();
    let mut makers: HashSet<String> = businesses
        .iter()
        .filter(|b| {
            b.get("typeSlug")
                .and_then(|v| v.as_str())
                .is_some_and(|ts| MAKES_GOODS.contains(&ts))
        })
        .filter_map(|b| b.get("key").and_then(|v| v.as_str()).map(str::to_string))
        .collect();

    for plan in save.root_items("logisticsManagerPlans") {
        if plan.tag != TAG_OBJ {
            continue;
        }
        let source = site_key(
            save.get_prop_by_name(plan.payload, "targetAddress")
                .and_then(|v| save.address(v))
                .as_ref(),
        );
        if !by_key.contains_key(&source) {
            continue;
        }
        if save.prop_bool(plan.payload, "isFactory").unwrap_or(false) {
            makers.insert(source.clone());
        }
        for dest in save.prop_items(plan.payload, "destinations") {
            if dest.tag != TAG_OBJ {
                continue;
            }
            let target = site_key(
                save.get_prop_by_name(dest.payload, "deliveryTargetAddress")
                    .and_then(|v| save.address(v))
                    .as_ref(),
            );
            if !by_key.contains_key(&target) || target == source {
                continue;
            }
            for stock in save.prop_items(dest.payload, "stockTargets") {
                fed_by
                    .entry(target.clone())
                    .or_insert_with(|| source.clone());
                let item = if stock.tag == TAG_OBJ {
                    save.prop_str(stock.payload, "itemName").map(str::to_string)
                } else {
                    None
                };
                if !lines.contains_key(&source) {
                    line_sources.push(source.clone());
                }
                let pair = (target.clone(), item.clone());
                if lines_seen
                    .entry(source.clone())
                    .or_default()
                    .insert(pair.clone())
                {
                    lines.entry(source.clone()).or_default().push(pair);
                }
                if arriving_seen
                    .entry(target.clone())
                    .or_default()
                    .insert(item.clone())
                {
                    arriving.entry(target.clone()).or_default().push(item);
                }
            }
        }
    }

    let ships: HashMap<String, HashSet<Option<String>>> = lines
        .iter()
        .map(|(k, shipped)| (k.clone(), shipped.iter().map(|(_, i)| i.clone()).collect()))
        .collect();

    let is_end = |key: &str| -> bool {
        by_key
            .get(key)
            .and_then(|b| b.get("status"))
            .and_then(|v| v.as_str())
            .is_some_and(|s| ENDS_A_CHAIN.contains(&s))
    };

    let mut carries: HashSet<(String, Option<String>)> = HashSet::new();
    let mut settling = true;
    while settling {
        settling = false;
        for source in &line_sources {
            if is_end(source) {
                continue;
            }
            let Some(shipped) = lines.get(source) else {
                continue;
            };
            let Some(arr_items) = arriving.get(source) else {
                continue;
            };
            for item in arr_items {
                let skey = (source.clone(), item.clone());
                if carries.contains(&skey) {
                    continue;
                }
                let reaches = shipped.iter().any(|(t, i)| {
                    if i != item {
                        return false;
                    }
                    if is_end(t) {
                        return true;
                    }
                    if makers.contains(t) && !ships.get(t).is_some_and(|s| s.contains(i)) {
                        return true;
                    }
                    carries.contains(&(t.clone(), i.clone()))
                });
                if reaches {
                    carries.insert(skey);
                    settling = true;
                }
            }
        }
    }

    let mut ends: EndsMap = HashMap::new();
    let mut made: HashMap<String, BTreeSet<SiteItem>> = HashMap::new();

    let carried_set =
        |target: &str, item: &Option<String>, known: &EndsMap| -> BTreeSet<SiteItem> {
            if is_end(target) {
                let mut s = BTreeSet::new();
                s.insert((target.to_string(), item.clone()));
                return s;
            }
            known
                .get(&(target.to_string(), item.clone()))
                .cloned()
                .unwrap_or_default()
        };

    let readings: usize = arriving.values().map(|v| v.len()).sum();
    let mut passes = readings + 2;
    settling = true;
    while settling && passes > 0 {
        settling = false;
        passes -= 1;
        for source in &line_sources {
            if is_end(source) {
                continue;
            }
            let Some(shipped) = lines.get(source) else {
                continue;
            };
            if makers.contains(source) {
                let mut everything: BTreeSet<(String, Option<String>)> = BTreeSet::new();
                for (t, i) in shipped {
                    if !carries.contains(&(source.clone(), i.clone())) {
                        everything.extend(carried_set(t, i, &ends));
                    }
                }
                let changed = made.get(source).is_none_or(|cur| *cur != everything);
                if changed {
                    made.insert(source.clone(), everything);
                    settling = true;
                }
            }
            if let Some(arr_items) = arriving.get(source) {
                for item in arr_items {
                    let mut onward: BTreeSet<(String, Option<String>)> = BTreeSet::new();
                    for (t, i) in shipped {
                        if i == item {
                            onward.extend(carried_set(t, i, &ends));
                        }
                    }
                    let skey = (source.clone(), item.clone());
                    let found = if !carries.contains(&skey) && makers.contains(source) {
                        made.get(source).cloned().unwrap_or_default()
                    } else {
                        onward
                    };
                    let changed = ends.get(&skey).is_none_or(|cur| *cur != found);
                    if changed {
                        ends.insert(skey, found);
                        settling = true;
                    }
                }
            }
        }
    }

    let winner = |site: &str| -> Option<Option<String>> {
        let shipped = lines.get(site)?;
        let mut cast: HashMap<Option<String>, Ratio> = HashMap::new();
        for (target, item) in shipped {
            let found = carried_set(target, item, &ends);
            if found.is_empty() {
                continue;
            }
            let mut kinds: HashMap<Option<String>, i128> = HashMap::new();
            for (shop, _) in &found {
                let slug = by_key
                    .get(shop)
                    .and_then(|b| b.get("typeSlug"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                *kinds.entry(slug).or_insert(0) += 1;
            }
            let reach: i128 = kinds.values().sum();
            for (slug, count) in kinds {
                let r = Ratio::new(count, reach);
                cast.entry(slug).and_modify(|cur| *cur += r).or_insert(r);
            }
        }
        if cast.is_empty() {
            return None;
        }
        let mut best: Option<(Option<String>, Ratio)> = None;
        for (slug, ratio) in cast {
            let better = match &best {
                None => true,
                Some((bslug, bratio)) => match cmp_ratio(ratio, *bratio) {
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Less => false,
                    std::cmp::Ordering::Equal => {
                        let s_str = slug.as_deref().unwrap_or("None");
                        let b_str = bslug.as_deref().unwrap_or("None");
                        s_str < b_str
                    }
                },
            };
            if better {
                best = Some((slug, ratio));
            }
        }
        best.map(|(s, _)| s)
    };

    let mut group_order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<&JsonValue>> = HashMap::new();
    for b in businesses {
        let status = b.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let gkey = if status == "vacant" {
            "\0vacant".to_string()
        } else if ENDS_A_CHAIN.contains(&status) {
            b.get("typeSlug")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        } else {
            let bk = b.get("key").and_then(|v| v.as_str()).unwrap_or("");
            match winner(bk).flatten() {
                Some(s) if !s.is_empty() => s,
                _ => "\0support".to_string(),
            }
        };
        if !groups.contains_key(&gkey) {
            group_order.push(gkey.clone());
        }
        groups.entry(gkey).or_default().push(b);
    }

    let by_trend: HashMap<String, &JsonValue> = trends
        .iter()
        .filter_map(|t| {
            t.get("key")
                .and_then(|v| v.as_str())
                .map(|k| (k.to_string(), t))
        })
        .collect();

    let mut out: Vec<JsonValue> = Vec::with_capacity(group_order.len());
    for gkey in group_order {
        let Some(members) = groups.get(&gkey) else {
            continue;
        };
        let shops: Vec<&JsonValue> = members
            .iter()
            .copied()
            .filter(|b| {
                ENDS_A_CHAIN.contains(&b.get("status").and_then(|v| v.as_str()).unwrap_or(""))
            })
            .collect();
        let name = if gkey == "\0vacant" {
            msg_s("co.chain.name.vacant", "Vacant leases", vec![])
        } else if gkey == "\0support" {
            msg_s("co.chain.name.support", "Head office and support", vec![])
        } else {
            let lead = shops.first().copied().unwrap_or(members[0]);
            let b_type = lead.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let b_slug = lead.get("typeSlug").and_then(|v| v.as_str());
            let chain_label = if !shops.is_empty() {
                plural(b_type)
            } else {
                b_type.to_string()
            };
            msg_s(
                "co.chain.name.type",
                "{chain}",
                vec![
                    ("chain", MsgVal::Str(chain_label)),
                    ("type", MsgVal::Str(tok(b_slug, Some(b_type)))),
                ],
            )
        };
        out.push(build_chain_row(name, members, &fed_by, &by_key, &by_trend));
    }

    out.sort_by(|a, b| {
        let pa = a.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let pb = b.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0);
        pb.total_cmp(&pa)
    });
    out
}

pub fn address_words(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in lower.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            cur.push(ch);
        } else if !cur.is_empty() {
            let mapped = ORDINAL_WORDS
                .iter()
                .find(|(w, _)| *w == cur.as_str())
                .map(|(_, o)| (*o).to_string())
                .unwrap_or_else(|| cur.clone());
            words.push(mapped);
            cur.clear();
        }
    }
    if !cur.is_empty() {
        let mapped = ORDINAL_WORDS
            .iter()
            .find(|(w, _)| *w == cur.as_str())
            .map(|(_, o)| (*o).to_string())
            .unwrap_or(cur);
        words.push(mapped);
    }
    words.join(" ")
}

pub fn item_price(slug: &str, prices: &JsonValue) -> Option<f64> {
    prices
        .get("items")
        .and_then(|t| t.get(slug))
        .and_then(|row| row.get("p"))
        .and_then(|v| v.as_f64())
}

pub fn item_cost(name: &str, paid: Option<f64>, prices: &JsonValue) -> f64 {
    if let Some(p) = paid
        && p != 0.0
    {
        return p;
    }
    item_price(name, prices).unwrap_or(0.0)
}

pub fn setup_cost(
    items: &[(&str, Option<f64>)],
    materials: &[&str],
    square_metres: f64,
    deposit: f64,
    prices: &JsonValue,
    vehicles: f64,
    occupancy_setup: f64,
) -> JsonValue {
    let furniture = py_sum_f64(
        items
            .iter()
            .map(|&(name, paid)| item_cost(name, paid, prices)),
    );
    let mat_table = prices.get("materials");
    let walls = py_sum_f64(materials.iter().map(|&m| {
        mat_table
            .and_then(|t| t.get(m))
            .and_then(|row| row.get("p"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
    }));
    let fee = (INSTALL_FEE_PER_M2 as f64) * square_metres;
    let mut out = Map::new();
    out.insert("furniture".to_string(), py_money_json(furniture));
    out.insert("materials".to_string(), py_money_json(walls));
    out.insert("fee".to_string(), py_money_json(fee));
    out.insert("deposit".to_string(), py_money_json(deposit));
    out.insert("vehicles".to_string(), py_money_json(vehicles));
    out.insert(
        "firm".to_string(),
        py_money_json(furniture + fee + deposit + vehicles + occupancy_setup),
    );
    out.insert(
        "self".to_string(),
        py_money_json(furniture + walls + deposit + vehicles + occupancy_setup),
    );
    if occupancy_setup != 0.0 {
        out.insert(
            "economyExpansion".to_string(),
            py_money_json(occupancy_setup),
        );
    }
    JsonValue::Object(out)
}

pub fn vehicle_type(save: &Save, vehicle_obj: u32) -> Option<String> {
    save.prop_str(vehicle_obj, "vehicleTypeName")
        .map(str::to_string)
}

fn vehicle_deliveries(save: &Save, table: &Map<String, JsonValue>) -> HashMap<String, f64> {
    let mut bought: HashMap<String, Vec<f64>> = HashMap::new();
    for t in save.root_items("Transactions") {
        if t.tag != TAG_OBJ {
            continue;
        }
        if save.prop_str(t.payload, "transactionType") != Some("ba:transaction_vehiclebought") {
            continue;
        }
        let mut kind: Option<String> = None;
        for e in save.prop_items(t.payload, "transactionData") {
            if e.tag == TAG_OBJ && save.prop_str(e.payload, "$k") == Some("vehicleName") {
                kind = save.prop_str(e.payload, "$v").map(str::to_string);
            }
        }
        if let Some(k) = kind
            && let Some(base_val) = table.get(&k)
        {
            let amt = save.prop_f64(t.payload, "amount").unwrap_or(0.0);
            let base = base_val.as_f64().unwrap_or(0.0);
            bought.entry(k).or_default().push(-amt - base);
        }
    }
    let mut by_type: HashMap<String, Vec<String>> = HashMap::new();
    for v in save.root_items("VehicleInstances") {
        if v.tag != TAG_OBJ {
            continue;
        }
        let Some(vid) = save.prop_str(v.payload, "id").filter(|s| !s.is_empty()) else {
            continue;
        };
        if let Some(vt) = vehicle_type(save, v.payload)
            && bought.contains_key(&vt)
        {
            by_type.entry(vt).or_default().push(vid.to_string());
        }
    }
    let mut out: HashMap<String, f64> = HashMap::new();
    for (kind, fees) in bought {
        let ids_all = by_type.get(&kind).map(|v| v.as_slice()).unwrap_or(&[]);
        let ids_start = ids_all.len().saturating_sub(fees.len());
        let ids = &ids_all[ids_start..];
        let fees_start = fees.len().saturating_sub(ids.len());
        for (vid, &fee) in ids.iter().zip(&fees[fees_start..]) {
            if fee > 0.0 {
                out.insert(vid.clone(), money(fee));
            }
        }
    }
    out
}

fn site_vehicles(
    save: &Save,
    reg_obj: u32,
    instances: &HashMap<String, u32>,
    table: &Map<String, JsonValue>,
) -> HashMap<String, f64> {
    let mut out: HashMap<String, f64> = HashMap::new();
    for slot in save.prop_items(reg_obj, "vehicleSlots") {
        if slot.tag != TAG_OBJ {
            continue;
        }
        let Some(vid) = save
            .prop_str(slot.payload, "vehicleInstanceId")
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if let Some(&vobj) = instances.get(vid) {
            let price = vehicle_type(save, vobj)
                .and_then(|vt| table.get(&vt))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            out.insert(vid.to_string(), price);
        }
    }
    out
}

fn site_setup(
    save: &Save,
    reg_obj: u32,
    addr: &(String, i64),
    buildings: &BTreeMap<(String, i64), JsonValue>,
    prices: &JsonValue,
    vehicles: f64,
) -> JsonValue {
    let mut items_owned: Vec<(String, Option<f64>)> = Vec::new();
    for item_obj in item_instances(save, reg_obj) {
        if let Some(name) = save
            .prop_str(item_obj, "itemName")
            .filter(|s| !s.is_empty())
        {
            let paid = save.prop_f64(item_obj, "priceOnPurchase");
            items_owned.push((name.to_string(), paid));
        }
    }
    let mut materials_owned: Vec<String> = Vec::new();
    for design in save.prop_items(reg_obj, "interiorDesigns") {
        if design.tag != TAG_OBJ {
            continue;
        }
        for slot in save.prop_items(design.payload, "materials") {
            if slot.tag == TAG_OBJ
                && let Some(mid) = save
                    .prop_str(slot.payload, "MaterialID")
                    .filter(|s| !s.is_empty())
            {
                materials_owned.push(mid.to_string());
            }
        }
    }
    let items_ref: Vec<(&str, Option<f64>)> =
        items_owned.iter().map(|(n, p)| (n.as_str(), *p)).collect();
    let mats_ref: Vec<&str> = materials_owned.iter().map(String::as_str).collect();
    let m2 = buildings
        .get(addr)
        .and_then(|b| b.get("m"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let deposit = save.prop_f64(reg_obj, "lastDeposit").unwrap_or(0.0);
    setup_cost(&items_ref, &mats_ref, m2, deposit, prices, vehicles, 0.0)
}

fn install_bills(
    save: &Save,
    names: &Names,
    addresses: &HashMap<String, (String, i64)>,
) -> HashMap<String, Vec<(Option<i64>, f64)>> {
    let mut by_words: HashMap<String, String> = HashMap::new();
    let mut by_addr: HashMap<(String, i64), String> = HashMap::new();
    for (key, addr) in addresses {
        let w = address_words(&names.addr(Some((&addr.0, addr.1))));
        by_words.insert(w, key.clone());
        by_addr.insert(addr.clone(), key.clone());
    }
    let mut out: HashMap<String, Vec<(Option<i64>, f64)>> = HashMap::new();
    for t in save.root_items("Transactions") {
        if t.tag != TAG_OBJ {
            continue;
        }
        if save.prop_str(t.payload, "transactionType")
            != Some("ba:transaction_interiorinstallation")
        {
            continue;
        }
        let mut key = save
            .get_prop_by_name(t.payload, "address")
            .and_then(|v| save.address(v))
            .and_then(|a| by_addr.get(&a).cloned());
        if key.is_none() {
            let mut addr_str: Option<String> = None;
            for e in save.prop_items(t.payload, "transactionData") {
                if e.tag == TAG_OBJ && save.prop_str(e.payload, "$k") == Some("address") {
                    addr_str = save.prop_str(e.payload, "$v").map(str::to_string);
                }
            }
            if let Some(s) = addr_str {
                key = by_words.get(&address_words(&s)).cloned();
            }
        }
        let Some(k) = key else {
            continue;
        };
        let day = save
            .prop_obj(t.payload, "timestamp")
            .and_then(|ts| save.prop_i64(ts, "Day"));
        let amt = -save.prop_f64(t.payload, "amount").unwrap_or(0.0);
        out.entry(k).or_default().push((day, amt));
    }
    out
}

pub fn payback_outcome(
    investment: f64,
    days: &[(i64, f64)],
    exact: bool,
    opened: i64,
    rate: Option<f64>,
    not_before: Option<i64>,
) -> JsonValue {
    let mut total = 0.0;
    for &(day, profit) in days {
        total += profit;
        if total >= investment && not_before.is_none_or(|nb| day >= nb) {
            let mut m = Map::new();
            if exact {
                m.insert("state".to_string(), js("reached"));
                m.insert("day".to_string(), ji(day));
                m.insert("after".to_string(), ji(day - opened));
            } else {
                m.insert("state".to_string(), js("latest"));
                m.insert("day".to_string(), ji(day));
            }
            return JsonValue::Object(m);
        }
    }
    let mut m = Map::new();
    if !exact {
        if let Some(r) = rate
            && r > 0.0
        {
            let d = ((investment / r).ceil() as i64).max(1);
            m.insert("state".to_string(), js("window"));
            m.insert("days".to_string(), ji(d));
            m.insert("day".to_string(), ji(opened + d));
            return JsonValue::Object(m);
        }
        m.insert("state".to_string(), js("window"));
        return JsonValue::Object(m);
    }
    let Some(r) = rate else {
        m.insert("state".to_string(), js("unknown"));
        return JsonValue::Object(m);
    };
    if r <= 0.0 {
        m.insert("state".to_string(), js("never"));
        return JsonValue::Object(m);
    }
    let d = (((investment - total) / r).ceil() as i64).max(1);
    m.insert("state".to_string(), js("togo"));
    m.insert("days".to_string(), ji(d));
    JsonValue::Object(m)
}

fn payback_rate(days: &[(i64, f64, f64)], opened: i64) -> Option<f64> {
    let first_sale = days
        .iter()
        .position(|&(day, _, sales)| day > opened && sales > 0.0)?;
    let mut recent: Vec<f64> = days[first_sale..]
        .iter()
        .filter(|&&(day, _, _)| day > opened)
        .map(|&(_, p, _)| p)
        .collect();
    if recent.len() > PAYBACK_RECENT_DAYS {
        recent = recent.split_off(recent.len() - PAYBACK_RECENT_DAYS);
    }
    if recent.is_empty() {
        None
    } else {
        Some(py_sum_f64(recent.iter().copied()) / (recent.len() as f64))
    }
}

pub fn chain_window_day(members: &[(i64, Option<f64>, f64)]) -> Option<i64> {
    if members.is_empty() {
        return None;
    }
    let newest = members.iter().map(|&(o, _, _)| o).max()?;
    let invested = py_sum_f64(members.iter().map(|&(_, _, inv)| inv));
    let accrued = py_sum_f64(
        members
            .iter()
            .map(|&(opened, rate, _)| rate.unwrap_or(0.0) * ((newest - opened) as f64)),
    );
    if accrued >= invested {
        return Some(newest);
    }
    let slope = py_sum_f64(members.iter().map(|&(_, rate, _)| rate.unwrap_or(0.0)));
    if slope <= 0.0 {
        return None;
    }
    let need = invested
        + py_sum_f64(
            members
                .iter()
                .map(|&(opened, rate, _)| rate.unwrap_or(0.0) * (opened as f64)),
        );
    Some(newest.max((need / slope - 1e-9).ceil() as i64))
}

fn member_rate(days: &[(i64, f64, f64)], opened: i64) -> Option<f64> {
    let mut recent: Vec<f64> = days
        .iter()
        .filter(|&&(day, _, _)| day > opened)
        .map(|&(_, p, _)| p)
        .collect();
    if recent.len() > PAYBACK_RECENT_DAYS {
        recent = recent.split_off(recent.len() - PAYBACK_RECENT_DAYS);
    }
    if recent.is_empty() {
        None
    } else {
        Some(py_sum_f64(recent.iter().copied()) / (recent.len() as f64))
    }
}

type TrailData = (Vec<(i64, f64, f64)>, f64, Option<i64>);

fn payback_trail(
    days: &[(i64, f64, f64)],
    exact: bool,
    opened: i64,
    memory: &mut Map<String, JsonValue>,
    invest: f64,
    last_day: Option<i64>,
) -> (Option<TrailData>, bool) {
    let (full, before, since): TrailData = if exact {
        let f: Vec<(i64, f64, f64)> = days
            .iter()
            .filter(|&&(d, _, _)| d >= opened)
            .map(|&(d, p, s)| (d, money(p), money(s)))
            .collect();
        let b = money(py_sum_f64(
            days.iter()
                .filter(|&&(d, _, _)| d < opened)
                .map(|&(_, p, _)| p),
        ));
        let s = days.first().map(|&(d, _, _)| d);
        memory.shift_remove("rolled");
        (f, b, s)
    } else {
        if memory
            .get("rolled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return (None, true);
        }
        let mut kept: Vec<(i64, f64, f64)> = Vec::new();
        if let Some(arr) = memory.get("trail").and_then(|v| v.as_array()) {
            let mut valid = true;
            for item in arr {
                if let Some(row) = item.as_array()
                    && row.len() == 3
                    && let (Some(d), Some(p), Some(s)) =
                        (row[0].as_i64(), row[1].as_f64(), row[2].as_f64())
                {
                    kept.push((d, p, s));
                } else {
                    valid = false;
                    break;
                }
            }
            if !valid {
                kept.clear();
            }
        }
        if let Some(ld) = last_day {
            kept.retain(|&(d, _, _)| d <= ld);
        }
        if kept.is_empty() {
            return (None, false);
        }
        let last_kept_day = kept.last().unwrap().0;
        if let Some(&(first_d, _, _)) = days.first()
            && first_d > last_kept_day + 1
        {
            memory.shift_remove("trail");
            memory.shift_remove("before");
            memory.shift_remove("since");
            memory.insert("rolled".to_string(), jb(true));
            return (None, true);
        }
        let mut f = kept;
        for &(d, p, s) in days {
            if d > last_kept_day {
                f.push((d, money(p), money(s)));
            }
        }
        let b = money(memory.get("before").and_then(|v| v.as_f64()).unwrap_or(0.0));
        let s = memory.get("since").and_then(|v| v.as_i64());
        (f, b, s)
    };

    let mut capped: Vec<JsonValue> = Vec::new();
    let mut reached: Option<i64> = None;
    let mut total = before;
    for &(d, p, s) in &full {
        total += p;
        if reached.is_none() && total >= invest {
            reached = Some(d);
        }
        if capped.len() >= PAYBACK_TRAIL_DAYS
            || reached.is_some_and(|r| d > r + PAYBACK_TRAIL_AFTER)
        {
            break;
        }
        capped.push(JsonValue::Array(vec![
            ji(d),
            py_money_json(p),
            py_money_json(s),
        ]));
    }
    memory.insert("trail".to_string(), JsonValue::Array(capped));
    memory.insert("before".to_string(), py_money_json(before));
    memory.insert(
        "since".to_string(),
        since.map(ji).unwrap_or(JsonValue::Null),
    );
    (Some((full, before, since)), false)
}

fn payback_row(
    days: &[(i64, f64, f64)],
    cost: &Map<String, JsonValue>,
    exact: bool,
    opened: i64,
    memory: &mut Map<String, JsonValue>,
    last_day: Option<i64>,
    not_before: Option<i64>,
) -> Map<String, JsonValue> {
    let rate = payback_rate(days, opened);
    let mut row = Map::new();
    row.insert(
        "since".to_string(),
        days.first()
            .map(|&(d, _, _)| ji(d))
            .unwrap_or(JsonValue::Null),
    );
    row.insert("exact".to_string(), jb(exact));
    row.insert("opened".to_string(), ji(opened));
    let prof = py_sum_f64(days.iter().map(|&(_, p, _)| p));
    row.insert("profit".to_string(), py_money_json(prof));
    row.insert(
        "rate".to_string(),
        rate.map(py_money_json).unwrap_or(JsonValue::Null),
    );
    let pairs: Vec<(i64, f64)> = days.iter().map(|&(d, p, _)| (d, p)).collect();
    for mode in ["firm", "self"] {
        let inv = cost.get(mode).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let mut outcome = payback_outcome(inv, &pairs, exact, opened, rate, not_before);
        let state = outcome.get("state").and_then(|v| v.as_str()).unwrap_or("");
        if state == "reached" {
            let rday = outcome.get("day").and_then(|v| v.as_i64()).unwrap_or(0);
            memory.insert(
                mode.to_string(),
                JsonValue::Array(vec![ji(rday), cost.get(mode).cloned().unwrap_or(jf(0.0))]),
            );
        } else if let Some(kept) = memory.get(mode).and_then(|v| v.as_array())
            && kept.len() == 2
            && let (Some(kday), Some(kcost), Some(ld)) =
                (kept[0].as_i64(), kept[1].as_f64(), last_day)
            && kday <= ld
            && not_before.is_none_or(|nb| kday >= nb)
            && (kcost - inv).abs() <= PAYBACK_REMEMBER_SLACK * inv.max(1.0)
        {
            let mut m = Map::new();
            m.insert("state".to_string(), js("reached"));
            m.insert("day".to_string(), ji(kday));
            m.insert("after".to_string(), ji(kday - opened));
            m.insert("kept".to_string(), jb(true));
            outcome = JsonValue::Object(m);
        }
        row.insert(mode.to_string(), outcome);
    }
    row
}

fn default_mod_accounting() -> JsonValue {
    let mut m = Map::new();
    m.insert("coverage".to_string(), js("unavailable"));
    m.insert(
        "knownOmittedCategories".to_string(),
        JsonValue::Array(Vec::new()),
    );
    m.insert("rows".to_string(), JsonValue::Array(Vec::new()));
    m.insert("statementAdjustment".to_string(), js("none"));
    m.insert("balancesAreSeparate".to_string(), jb(true));
    JsonValue::Object(m)
}

#[allow(clippy::too_many_arguments)]
pub fn payback(
    save: &Save,
    names: &Names,
    static_data: &StaticData,
    buildings: &[u32],
    businesses: &[JsonValue],
    chains: &[JsonValue],
    stmt_history: &[StatementDay],
    history: &mut History,
    character: &str,
    mod_rules: &ModRules,
) -> JsonValue {
    let prices = &static_data.item_prices;
    let mut regs: HashMap<String, u32> = HashMap::new();
    let mut addresses: HashMap<String, (String, i64)> = HashMap::new();
    for &b_obj in buildings {
        if let Some(addr) = address_of(save, b_obj) {
            let key = site_key(Some(&addr));
            regs.insert(key.clone(), b_obj);
            addresses.insert(key, addr);
        }
    }
    let bills = install_bills(save, names, &addresses);
    let occupancy = mod_rules.occupancy_records.as_ref();
    let empty_vehicles = Map::new();
    let vehicle_prices = static_data
        .store_rules
        .get("vehicles")
        .and_then(|v| v.as_object())
        .unwrap_or(&empty_vehicles);
    let deliveries = vehicle_deliveries(save, vehicle_prices);

    let mut vehicle_instances: HashMap<String, u32> = HashMap::new();
    let mut existing_ids: Vec<String> = Vec::new();
    let mut existing_seen: HashSet<String> = HashSet::new();
    for v in save.root_items("VehicleInstances") {
        if v.tag == TAG_OBJ
            && let Some(vid) = save.prop_str(v.payload, "id").filter(|s| !s.is_empty())
        {
            let vid_s = vid.to_string();
            vehicle_instances.insert(vid_s.clone(), v.payload);
            if existing_seen.insert(vid_s.clone()) {
                existing_ids.push(vid_s);
            }
        }
    }

    let start = stmt_history.first().map(|(d, _)| *d);
    let last_day = stmt_history.last().map(|(d, _)| *d);
    let whole = stmt_history.len() < STATEMENT_WINDOW;
    let today = save.root_i64("Day");
    let now = last_day.or_else(|| today.map(|t| t - 1));

    let mut cloned_store: Option<Map<String, JsonValue>> = None;
    {
        let live_store = history.payback_mut(character);
        let kept_day = live_store.get("day").and_then(|v| v.as_i64());
        let older = kept_day.is_some_and(|kd| now.is_none_or(|n| n < kd));
        if older {
            cloned_store = Some(live_store.clone());
        } else if let Some(n) = now {
            live_store.insert("day".to_string(), ji(n));
        }
    }
    let store: &mut Map<String, JsonValue> = match cloned_store {
        Some(ref mut c) => c,
        None => history.payback_mut(character),
    };

    let mut kept_sites = store
        .get("sites")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let mut kept_chains = store
        .get("chains")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let kept_fees = store
        .get("vehicleFees")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    let mut vehicle_fees: HashMap<String, f64> = HashMap::new();
    let mut new_kept_fees = Map::new();
    for vid in &existing_ids {
        let fee = deliveries
            .get(vid)
            .copied()
            .or_else(|| kept_fees.get(vid).and_then(|v| v.as_f64()));
        if let Some(f) = fee
            && f > 0.0
        {
            vehicle_fees.insert(vid.clone(), f);
            new_kept_fees.insert(vid.clone(), py_money_json(f));
        }
    }
    store.insert("vehicleFees".to_string(), JsonValue::Object(new_kept_fees));

    let has_rlo = mod_rules.report("rlo").is_some();
    let mut sites = Map::new();
    let mut site_opened: HashMap<String, i64> = HashMap::new();
    let mut site_cost_centre: HashMap<String, bool> = HashMap::new();
    let mut site_exact: HashMap<String, bool> = HashMap::new();
    let mut site_rate: HashMap<String, Option<f64>> = HashMap::new();
    let mut series: HashMap<String, Vec<(i64, f64, f64)>> = HashMap::new();
    let mut window_exact: HashMap<String, bool> = HashMap::new();
    let mut runs: HashMap<String, Vec<(i64, f64, f64)>> = HashMap::new();

    for b in businesses {
        let key = b
            .get("key")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if b.get("status").and_then(|v| v.as_str()) == Some("vacant") || !regs.contains_key(&key) {
            continue;
        }
        let addr = &addresses[&key];
        let mut days: Vec<(i64, f64, f64)> = stmt_history
            .iter()
            .filter_map(|(day, by)| {
                by.get(addr).map(|&stmt_obj| {
                    let p = save.prop_f64(stmt_obj, "TotalProfit").unwrap_or(0.0);
                    let s = save.prop_f64(stmt_obj, "TotalSales").unwrap_or(0.0);
                    (*day, p, s)
                })
            })
            .collect();
        let opened = b.get("opened").and_then(|v| v.as_i64()).unwrap_or(0);
        let mut exact =
            days.is_empty() || whole || start.is_none_or(|st| days[0].0 > st || opened > st);
        if let Some(last_prior) = days
            .iter()
            .enumerate()
            .rev()
            .find(|&(_, &(d, _, s))| d < opened && s > 0.0)
            .map(|(i, _)| i)
        {
            days = days[last_prior + 1..].to_vec();
            exact = true;
        }
        let first = days.first().map(|&(d, _, _)| d);
        let mut memory = match kept_sites.get(&key).and_then(|v| v.as_object()) {
            Some(m) if m.get("opened").and_then(|v| v.as_i64()) == Some(opened) => m.clone(),
            _ => {
                let mut m = Map::new();
                m.insert("opened".to_string(), ji(opened));
                m
            }
        };

        let held = site_vehicles(save, regs[&key], &vehicle_instances, vehicle_prices);
        let veh_total = py_sum_f64(held.values().copied())
            + py_sum_f64(
                held.keys()
                    .map(|vid| vehicle_fees.get(vid).copied().unwrap_or(0.0)),
            );
        let mut cost = match site_setup(
            save,
            regs[&key],
            addr,
            &mod_rules.buildings,
            prices,
            veh_total,
        ) {
            JsonValue::Object(m) => m,
            _ => Map::new(),
        };

        let lease = match first {
            Some(f) => opened.min(f),
            None => opened,
        };
        let selling = days.iter().find(|&&(_, _, s)| s > 0.0).map(|&(d, _, _)| d);
        let billed_now: f64 = if exact {
            bills
                .get(&key)
                .map(|list| {
                    py_sum_f64(
                        list.iter()
                            .filter(|&&(bday, _)| {
                                bday.is_none_or(|d| d >= lease && selling.is_none_or(|s| d <= s))
                            })
                            .map(|&(_, amt)| amt),
                    )
                })
                .unwrap_or(0.0)
        } else {
            0.0
        };
        if billed_now != 0.0 {
            memory.insert("bill".to_string(), py_money_json(billed_now));
        }
        let billed = memory.get("bill").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if billed != 0.0 {
            cost.insert("billed".to_string(), py_money_json(billed));
            let dep = cost.get("deposit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let veh = cost.get("vehicles").and_then(|v| v.as_f64()).unwrap_or(0.0);
            cost.insert("firm".to_string(), py_money_json(dep + billed + veh));
        }

        if let Some(occ) = occupancy
            && let Some(today_day) = today
        {
            let mut fees: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
            if let Some(arr) = memory.get("eeSetup").and_then(|v| v.as_array()) {
                for entry in arr {
                    if let Some(row) = entry.as_array()
                        && row.len() == 3
                        && let (Some(stamp), Some(amt), Some(ded)) =
                            (row[0].as_i64(), row[1].as_f64(), row[2].as_f64())
                        && stamp <= today_day
                    {
                        fees.insert(stamp, (amt, ded));
                    }
                }
            }
            let mut observed: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
            if let Some(rows) = occ.setup.get(addr) {
                for &(stamp, amt, deducted) in rows {
                    if stamp >= lease && stamp <= today_day {
                        let e = observed.entry(stamp).or_insert((0.0, 0.0));
                        e.0 += amt;
                        if deducted {
                            e.1 += amt;
                        }
                    }
                }
            }
            for (stamp, vals) in observed {
                fees.insert(stamp, vals);
            }
            if !fees.is_empty() {
                let ee_list: Vec<JsonValue> = fees
                    .iter()
                    .map(|(&stamp, &(amt, ded))| {
                        JsonValue::Array(vec![ji(stamp), jf(amt), jf(ded)])
                    })
                    .collect();
                memory.insert("eeSetup".to_string(), JsonValue::Array(ee_list));
                let sum_amt = py_sum_f64(fees.values().map(|&(a, _)| a));
                let setup = setup_cost(&[], &[], 0.0, 0.0, prices, 0.0, sum_amt);
                if let Some(ee_val) = setup.get("economyExpansion") {
                    cost.insert("economyExpansion".to_string(), ee_val.clone());
                }
                for mode in ["firm", "self"] {
                    let cur = cost.get(mode).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let add = setup.get(mode).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    cost.insert(mode.to_string(), py_money_json(cur + add));
                }
                days = days
                    .into_iter()
                    .map(|(stamp, profit, sales)| {
                        let add = fees.get(&stamp).map(|&(_, d)| d).unwrap_or(0.0);
                        (stamp, profit + add, sales)
                    })
                    .collect();
            }
        }

        let is_cc = b
            .get("costCentre")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let mut row = Map::new();
        row.insert("costCentre".to_string(), jb(is_cc));
        row.insert("cost".to_string(), JsonValue::Object(cost.clone()));

        let mut row_rate: Option<f64> = None;
        if is_cc {
            row.insert(
                "since".to_string(),
                first.map(ji).unwrap_or(JsonValue::Null),
            );
            row.insert("exact".to_string(), jb(exact));
            row.insert("opened".to_string(), ji(opened));
            let prof = py_sum_f64(days.iter().map(|&(_, p, _)| p));
            row.insert("profit".to_string(), py_money_json(prof));
            if exact {
                runs.insert(key.clone(), days.clone());
            }
        } else {
            window_exact.insert(key.clone(), exact);
            let max_inv = cost
                .get("firm")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
                .max(cost.get("self").and_then(|v| v.as_f64()).unwrap_or(0.0));
            let (full_opt, rolled) =
                payback_trail(&days, exact, opened, &mut memory, max_inv, last_day);
            if let Some((trail, before, since)) = full_opt {
                let mut run: Vec<(i64, f64, f64)> = Vec::with_capacity(trail.len() + 1);
                if let Some(s) = since
                    && s < opened
                {
                    run.push((s, before, 0.0));
                }
                run.extend_from_slice(&trail);
                let mut pr = payback_row(&run, &cost, true, opened, &mut memory, last_day, None);
                row_rate = pr.get("rate").and_then(|v| v.as_f64());
                if let Some(s) = since {
                    pr.insert("since".to_string(), ji(s));
                }
                for (k, v) in pr {
                    row.insert(k, v);
                }
                row.insert(
                    "days".to_string(),
                    JsonValue::Array(
                        trail
                            .iter()
                            .map(|&(d, p, s)| {
                                JsonValue::Array(vec![ji(d), py_money_json(p), py_money_json(s)])
                            })
                            .collect(),
                    ),
                );
                row.insert("before".to_string(), py_money_json(before));
                runs.insert(key.clone(), run);
            } else {
                let pr = payback_row(&days, &cost, exact, opened, &mut memory, last_day, None);
                row_rate = pr.get("rate").and_then(|v| v.as_f64());
                for (k, v) in pr {
                    row.insert(k, v);
                }
                if rolled {
                    row.insert("rolled".to_string(), jb(true));
                }
            }
        }

        if has_rlo {
            row.insert("basis".to_string(), js("statement-profit"));
            let accounting = mod_rules
                .outside(Some((&addr.0, addr.1)))
                .unwrap_or_else(default_mod_accounting);
            row.insert("modAccounting".to_string(), accounting);
        }

        kept_sites.insert(key.clone(), JsonValue::Object(memory));
        series.insert(key.clone(), days);
        site_opened.insert(key.clone(), opened);
        site_cost_centre.insert(key.clone(), is_cc);
        site_exact.insert(
            key.clone(),
            row.get("exact").and_then(|v| v.as_bool()).unwrap_or(exact),
        );
        site_rate.insert(key.clone(), row_rate);
        sites.insert(key, JsonValue::Object(row));
    }

    let stale_sites: Vec<String> = kept_sites
        .keys()
        .filter(|k| !sites.contains_key(*k))
        .cloned()
        .collect();
    for k in stale_sites {
        kept_sites.shift_remove(&k);
    }

    let mut out_chains = Map::new();
    let mut live_chain_names: HashSet<String> = HashSet::new();
    for chain in chains {
        let cname = chain
            .get("name")
            .and_then(json_text)
            .unwrap_or("")
            .to_string();
        live_chain_names.insert(cname.clone());
        let chain_sites: Vec<String> = chain
            .get("sites")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let members: Vec<String> = chain_sites
            .iter()
            .filter(|k| sites.contains_key(*k))
            .cloned()
            .collect();
        if members.is_empty() {
            continue;
        }
        let all_cc = members
            .iter()
            .all(|k| site_cost_centre.get(k).copied().unwrap_or(false));
        let any_sales = members.iter().any(|k| {
            series
                .get(k)
                .is_some_and(|days| days.iter().any(|&(_, _, s)| s > 0.0))
        });
        if all_cc && !any_sales {
            continue;
        }

        let mut cost = Map::new();
        for field in [
            "furniture",
            "materials",
            "fee",
            "deposit",
            "vehicles",
            "billed",
            "firm",
            "self",
        ] {
            let sum_f = py_sum_f64(members.iter().map(|k| {
                sites
                    .get(k)
                    .and_then(|s| s.get("cost"))
                    .and_then(|c| c.get(field))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
            }));
            cost.insert(field.to_string(), py_money_json(sum_f));
        }
        if members.iter().any(|k| {
            sites
                .get(k)
                .and_then(|s| s.get("cost"))
                .and_then(|c| c.as_object())
                .is_some_and(|m| m.contains_key("economyExpansion"))
        }) {
            let sum_ee = py_sum_f64(members.iter().map(|k| {
                sites
                    .get(k)
                    .and_then(|s| s.get("cost"))
                    .and_then(|c| c.get("economyExpansion"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
            }));
            cost.insert("economyExpansion".to_string(), py_money_json(sum_ee));
        }

        let all_runs = members.iter().all(|k| runs.contains_key(k));
        let mut by_day: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
        for k in &members {
            let src = if all_runs { &runs[k] } else { &series[k] };
            for &(d, p, s) in src {
                let e = by_day.entry(d).or_insert((0.0, 0.0));
                e.0 += p;
                e.1 += s;
            }
        }
        let days: Vec<(i64, f64, f64)> = by_day.into_iter().map(|(d, (p, s))| (d, p, s)).collect();
        let opened = members
            .iter()
            .filter_map(|k| site_opened.get(k).copied())
            .min()
            .unwrap_or(0);
        let newest = members
            .iter()
            .filter_map(|k| site_opened.get(k).copied())
            .max()
            .unwrap_or(0);
        let exact = all_runs
            || members.iter().all(|k| {
                window_exact
                    .get(k)
                    .copied()
                    .unwrap_or_else(|| site_exact.get(k).copied().unwrap_or(false))
            });
        let mut memory = match kept_chains.get(&cname).and_then(|v| v.as_object()) {
            Some(m) if m.get("opened").and_then(|v| v.as_i64()) == Some(opened) => m.clone(),
            _ => {
                let mut m = Map::new();
                m.insert("opened".to_string(), ji(opened));
                m
            }
        };

        let mut pr = payback_row(
            &days,
            &cost,
            exact,
            opened,
            &mut memory,
            last_day,
            Some(newest),
        );
        for mode in ["firm", "self"] {
            if pr
                .get(mode)
                .and_then(|v| v.get("state"))
                .and_then(|v| v.as_str())
                == Some("window")
            {
                let rates: Vec<(i64, Option<f64>, f64)> = members
                    .iter()
                    .map(|k| {
                        let op = site_opened.get(k).copied().unwrap_or(0);
                        let rt = site_rate
                            .get(k)
                            .copied()
                            .flatten()
                            .or_else(|| member_rate(&series[k], op));
                        let inv = sites
                            .get(k)
                            .and_then(|s| s.get("cost"))
                            .and_then(|c| c.get(mode))
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0);
                        (op, rt, inv)
                    })
                    .collect();
                let mut wm = Map::new();
                wm.insert("state".to_string(), js("window"));
                if let Some(day_val) = chain_window_day(&rates) {
                    wm.insert("day".to_string(), ji(day_val));
                }
                pr.insert(mode.to_string(), JsonValue::Object(wm));
            }
        }
        kept_chains.insert(cname, JsonValue::Object(memory));

        let mut row = Map::new();
        row.insert(
            "sites".to_string(),
            JsonValue::Array(members.iter().map(js).collect()),
        );
        row.insert("cost".to_string(), JsonValue::Object(cost));
        for (k, v) in pr {
            row.insert(k, v);
        }
        if has_rlo {
            row.insert("basis".to_string(), js("statement-profit"));
            let observations: Vec<&JsonValue> = members
                .iter()
                .filter_map(|k| sites.get(k).and_then(|s| s.get("modAccounting")))
                .collect();
            let coverage = if observations
                .iter()
                .all(|x| x.get("coverage").and_then(|v| v.as_str()) == Some("unavailable"))
            {
                "unavailable"
            } else if observations
                .iter()
                .all(|x| x.get("coverage").and_then(|v| v.as_str()) == Some("complete"))
            {
                "complete"
            } else {
                "partial"
            };
            let mut omitted: BTreeSet<String> = BTreeSet::new();
            let mut obs_rows: Vec<JsonValue> = Vec::new();
            for obs in observations {
                if let Some(arr) = obs.get("knownOmittedCategories").and_then(|v| v.as_array()) {
                    for c in arr {
                        if let Some(s) = c.as_str() {
                            omitted.insert(s.to_string());
                        }
                    }
                }
                if let Some(arr) = obs.get("rows").and_then(|v| v.as_array()) {
                    obs_rows.extend(arr.iter().cloned());
                }
            }
            let mut ma = Map::new();
            ma.insert("coverage".to_string(), js(coverage));
            ma.insert(
                "knownOmittedCategories".to_string(),
                JsonValue::Array(omitted.into_iter().map(js).collect()),
            );
            ma.insert("rows".to_string(), JsonValue::Array(obs_rows));
            ma.insert("statementAdjustment".to_string(), js("none"));
            ma.insert("balancesAreSeparate".to_string(), jb(true));
            row.insert("modAccounting".to_string(), JsonValue::Object(ma));
        }

        if let Some(first_site) = chain_sites.first() {
            out_chains.insert(first_site.clone(), JsonValue::Object(row));
        }
    }

    let stale_chains: Vec<String> = kept_chains
        .keys()
        .filter(|n| !live_chain_names.contains(*n))
        .cloned()
        .collect();
    for n in stale_chains {
        kept_chains.shift_remove(&n);
    }

    store.insert("sites".to_string(), JsonValue::Object(kept_sites));
    store.insert("chains".to_string(), JsonValue::Object(kept_chains));

    let mut result = Map::new();
    result.insert("sites".to_string(), JsonValue::Object(sites));
    result.insert("chains".to_string(), JsonValue::Object(out_chains));
    result.insert("recentDays".to_string(), ji(PAYBACK_RECENT_DAYS as i64));
    JsonValue::Object(result)
}

pub fn hype_exposure(businesses: &[JsonValue], market: &JsonValue) -> Vec<JsonValue> {
    let retail: Vec<&JsonValue> = businesses
        .iter()
        .filter(|b| {
            b.get("status").and_then(|v| v.as_str()) == Some("retail")
                && b.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0) > 0.0
        })
        .collect();
    let hype_waves = market
        .get("hype")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[]);
    let hyped_hoods: HashSet<&str> = hype_waves
        .iter()
        .filter_map(|w| w.get("hood").and_then(|v| v.as_str()))
        .collect();

    let mut out: Vec<(i64, JsonValue)> = Vec::new();
    for wave in hype_waves {
        let wave_hood = wave.get("hood").and_then(|v| v.as_str()).unwrap_or("");
        let slugs: HashSet<&str> = wave
            .get("slugs")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();

        let mut sites: Vec<(String, String, f64, f64, JsonValue)> = Vec::new();
        for &b in &retail {
            if b.get("neighbourhood")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                != wave_hood
            {
                continue;
            }
            let lines = b
                .get("lines")
                .and_then(|v| v.as_array())
                .map(|a| a.as_slice())
                .unwrap_or(&[]);
            let hyped = py_sum_f64(
                lines
                    .iter()
                    .filter(|l| {
                        l.get("slug")
                            .and_then(|v| v.as_str())
                            .is_some_and(|s| slugs.contains(s))
                    })
                    .map(|l| l.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0)),
            );
            let whole_sum = py_sum_f64(
                lines
                    .iter()
                    .map(|l| l.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0)),
            );
            let whole = if whole_sum != 0.0 { whole_sum } else { 1.0 };
            if hyped <= 0.0 {
                continue;
            }
            let b_key = b
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let b_type = b
                .get("typeSlug")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let b_rev = b.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let b_prof = b.get("profit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let mut sm = Map::new();
            sm.insert("key".to_string(), js(&b_key));
            sm.insert(
                "name".to_string(),
                b.get("name").cloned().unwrap_or_else(|| js("")),
            );
            sm.insert("type".to_string(), js(&b_type));
            sm.insert(
                "revenue".to_string(),
                b.get("revenue").cloned().unwrap_or(jf(0.0)),
            );
            sm.insert(
                "profit".to_string(),
                b.get("profit").cloned().unwrap_or(jf(0.0)),
            );
            sm.insert("share".to_string(), ji(py_round_int(hyped / whole * 100.0)));
            sites.push((b_key, b_type, b_rev, b_prof, JsonValue::Object(sm)));
        }
        if sites.is_empty() {
            continue;
        }
        let mut top_idx = 0usize;
        for i in 1..sites.len() {
            if sites[i].2 > sites[top_idx].2 {
                top_idx = i;
            }
        }
        let top_key = sites[top_idx].0.clone();
        let best = retail
            .iter()
            .copied()
            .find(|b| b.get("key").and_then(|v| v.as_str()) == Some(top_key.as_str()));

        let start_day = wave.get("startDay").and_then(|v| v.as_i64()).unwrap_or(0);
        let mut before: Vec<f64> = best
            .and_then(|b| b.get("series"))
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| {
                        let d = s.get("day").and_then(|v| v.as_i64())?;
                        let r = s.get("revenue").and_then(|v| v.as_f64())?;
                        if d < start_day && r > 0.0 {
                            Some(r)
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        if before.len() > 7 {
            before = before.split_off(before.len() - 7);
        }

        let baseline = if before.len() >= HYPE_BASELINE_DAYS
            && let Some(best_b) = best
        {
            let avg = py_sum_f64(before.iter().copied()) / (before.len() as f64);
            let mut bm = Map::new();
            bm.insert(
                "name".to_string(),
                best_b.get("name").cloned().unwrap_or_else(|| js("")),
            );
            bm.insert(
                "hood".to_string(),
                best_b
                    .get("neighbourhood")
                    .cloned()
                    .unwrap_or_else(|| js("")),
            );
            bm.insert("revenue".to_string(), py_money_json(avg));
            bm.insert(
                "basis".to_string(),
                msg_s(
                    "f.hype.basis.own",
                    "its own {n} days before day {day}",
                    vec![
                        ("n", MsgVal::Int(before.len() as i64)),
                        ("day", MsgVal::Int(start_day)),
                    ],
                ),
            );
            JsonValue::Object(bm)
        } else {
            let site_types: HashSet<&str> = sites.iter().map(|s| s.1.as_str()).collect();
            let mut other: Option<&JsonValue> = None;
            let mut other_rev = f64::NEG_INFINITY;
            for &b in &retail {
                let ts = b.get("typeSlug").and_then(|v| v.as_str()).unwrap_or("");
                let h = b
                    .get("neighbourhood")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if site_types.contains(ts) && !hyped_hoods.contains(h) {
                    let rev = b.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    if other.is_none() || rev > other_rev {
                        other = Some(b);
                        other_rev = rev;
                    }
                }
            }
            if let Some(o) = other {
                let o_name = o.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let mut bm = Map::new();
                bm.insert("name".to_string(), js(o_name));
                bm.insert(
                    "hood".to_string(),
                    o.get("neighbourhood").cloned().unwrap_or_else(|| js("")),
                );
                bm.insert(
                    "revenue".to_string(),
                    o.get("revenue").cloned().unwrap_or(jf(0.0)),
                );
                bm.insert(
                    "basis".to_string(),
                    msg_s(
                        "f.hype.basis.other",
                        "the no-hype {site}",
                        vec![("site", MsgVal::Str(o_name.to_string()))],
                    ),
                );
                JsonValue::Object(bm)
            } else {
                JsonValue::Null
            }
        };

        let rev_sum = py_sum_f64(sites.iter().map(|s| s.2));
        let prof_sum = py_sum_f64(sites.iter().map(|s| s.3));
        let days_left = wave.get("daysLeft").and_then(|v| v.as_i64()).unwrap_or(0);
        let mut wm = Map::new();
        wm.insert("hood".to_string(), js(wave_hood));
        wm.insert("daysLeft".to_string(), ji(days_left));
        wm.insert("startDay".to_string(), ji(start_day));
        wm.insert(
            "count".to_string(),
            wave.get("count").cloned().unwrap_or(ji(0)),
        );
        wm.insert(
            "items".to_string(),
            wave.get("items")
                .cloned()
                .unwrap_or_else(|| JsonValue::Array(Vec::new())),
        );
        wm.insert(
            "sites".to_string(),
            JsonValue::Array(sites.into_iter().map(|s| s.4).collect()),
        );
        wm.insert("top".to_string(), js(top_key));
        wm.insert("revenue".to_string(), py_money_json(rev_sum));
        wm.insert("profit".to_string(), py_money_json(prof_sum));
        wm.insert("baseline".to_string(), baseline);
        out.push((days_left, JsonValue::Object(wm)));
    }
    out.sort_by_key(|&(dl, _)| dl);
    out.into_iter().map(|(_, v)| v).collect()
}

pub fn ingredient_prices(
    save: &Save,
    _names: &Names,
    supply: &JsonValue,
    _businesses: &[JsonValue],
) -> JsonValue {
    let mut summaries: Vec<(i64, u32)> = save
        .root_items("financialSummaries")
        .into_iter()
        .filter(|v| v.tag == TAG_OBJ)
        .map(|v| {
            (
                save.prop_i64(v.payload, "dayNumber").unwrap_or(0),
                v.payload,
            )
        })
        .collect();
    summaries.sort_by_key(|&(d, _)| d);
    if summaries.is_empty() {
        let mut out = Map::new();
        out.insert("unit".to_string(), JsonValue::Object(Map::new()));
        out.insert("day".to_string(), JsonValue::Null);
        out.insert("from".to_string(), JsonValue::Null);
        return JsonValue::Object(out);
    }

    let start_idx = summaries.len().saturating_sub(PRICE_DAYS);
    let recent = &summaries[start_idx..];
    let window: HashSet<i64> = recent.iter().map(|&(d, _)| d).collect();
    let mut spend: HashMap<(String, String), HashMap<i64, f64>> = HashMap::new();
    for &(day_num, sum_obj) in recent {
        for stmt in save.prop_items(sum_obj, "businessIncomeStatements") {
            if stmt.tag != TAG_OBJ {
                continue;
            }
            let key = site_key(
                save.get_prop_by_name(stmt.payload, "Address")
                    .and_then(|v| save.address(v))
                    .as_ref(),
            );
            for line in save.prop_items(stmt.payload, "Resources") {
                if line.tag != TAG_OBJ {
                    continue;
                }
                let Some(item) = save
                    .prop_str(line.payload, "ItemName")
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let amt = save.prop_f64(line.payload, "Amount").unwrap_or(0.0);
                if amt != 0.0 {
                    *spend
                        .entry((key.clone(), item.to_string()))
                        .or_default()
                        .entry(day_num)
                        .or_insert(0.0) += amt;
                }
            }
        }
    }

    let today = save.root_i64("Day");
    let mut arrived: HashMap<(String, String), HashMap<i64, f64>> = HashMap::new();
    let mut covered: HashMap<String, HashSet<i64>> = HashMap::new();
    for b in save.root_items("BuildingRegistrations") {
        if b.tag != TAG_OBJ || !save.prop_bool(b.payload, "RentedByPlayer").unwrap_or(false) {
            continue;
        }
        let key = site_key(address_of(save, b.payload).as_ref());
        let log = save.prop_items(b.payload, "deliveryTransactions");
        let days: HashSet<i64> = log
            .iter()
            .filter(|t| t.tag == TAG_OBJ)
            .filter_map(|t| save.prop_i64(t.payload, "dayOfDelivery"))
            .collect();
        let Some(&min_day) = days.iter().min() else {
            continue;
        };
        let reach = if log.len() >= DELIVERY_LOG_SIZE {
            min_day + 1
        } else {
            min_day
        };
        let cov: HashSet<i64> = window
            .iter()
            .copied()
            .filter(|&d| {
                d + 1 >= reach && (today != Some(d + 1) || today.is_some_and(|t| days.contains(&t)))
            })
            .collect();
        for tx in log {
            if tx.tag != TAG_OBJ {
                continue;
            }
            let Some(when) = save.prop_i64(tx.payload, "dayOfDelivery") else {
                continue;
            };
            if !cov.contains(&(when - 1)) {
                continue;
            }
            for entry in save.prop_items(tx.payload, "deliveryItems") {
                if entry.tag != TAG_OBJ {
                    continue;
                }
                let Some(item) = save
                    .prop_str(entry.payload, "itemName")
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let amt = save
                    .prop_f64(entry.payload, "amountDelivered")
                    .unwrap_or(0.0);
                if amt > 0.0 {
                    *arrived
                        .entry((key.clone(), item.to_string()))
                        .or_default()
                        .entry(when)
                        .or_insert(0.0) += amt;
                }
            }
        }
        covered.insert(key, cov);
    }

    let mut made: HashSet<String> = HashSet::new();
    if let Some(sites) = supply
        .get("factories")
        .and_then(|f| f.get("sites"))
        .and_then(|s| s.as_array())
    {
        for site in sites {
            if let Some(lines) = site.get("lines").and_then(|l| l.as_array()) {
                for line in lines {
                    if let Some(slug) = line.get("slug").and_then(|v| v.as_str()) {
                        made.insert(slug.to_string());
                    }
                }
            }
        }
    }

    let mut paid: HashMap<String, f64> = HashMap::new();
    let mut units: HashMap<String, f64> = HashMap::new();
    for ((key, slug), by_day) in spend {
        if made.contains(&slug) {
            continue;
        }
        let Some(cov_days) = covered.get(&key) else {
            continue;
        };
        let arr_map = arrived.get(&(key, slug.clone()));
        let got = py_sum_f64(cov_days.iter().map(|&d| {
            arr_map
                .and_then(|m| m.get(&(d + 1)))
                .copied()
                .unwrap_or(0.0)
        }));
        if got <= 0.0 {
            continue;
        }
        let p_sum = py_sum_f64(
            cov_days
                .iter()
                .map(|d| by_day.get(d).copied().unwrap_or(0.0)),
        );
        *paid.entry(slug.clone()).or_insert(0.0) += p_sum;
        *units.entry(slug).or_insert(0.0) += got;
    }

    let mut sorted_slugs: Vec<String> = units.keys().cloned().collect();
    sorted_slugs.sort();
    let mut unit_map = Map::new();
    for slug in sorted_slugs {
        let p = paid.get(&slug).copied().unwrap_or(0.0);
        if p > 0.0 {
            let u = units[&slug];
            unit_map.insert(slug, jf_raw(py_round(p / u, 4)));
        }
    }

    let last_day_num = summaries.last().map(|&(d, _)| d);
    let min_win = window.iter().copied().min();
    let mut out = Map::new();
    out.insert("unit".to_string(), JsonValue::Object(unit_map));
    out.insert(
        "day".to_string(),
        last_day_num.map(ji).unwrap_or(JsonValue::Null),
    );
    out.insert(
        "from".to_string(),
        min_win.map(ji).unwrap_or(JsonValue::Null),
    );
    JsonValue::Object(out)
}

pub fn plan_extra(kind: &str, taken: &HashSet<String>, rules: &JsonValue) -> Vec<JsonValue> {
    let listed = rules
        .get("types")
        .and_then(|t| t.get(kind))
        .and_then(|k| k.get("i"))
        .and_then(|v| v.as_array());
    let Some(listed) = listed else {
        return Vec::new();
    };
    let mut extra: Vec<(f64, JsonValue)> = Vec::new();
    for pair in listed {
        if let Some(arr) = pair.as_array()
            && arr.len() >= 2
            && let Some(slug) = arr[0].as_str()
            && arr[1].is_number()
            && let Some(w) = arr[1].as_f64()
            && w > 0.0
            && w < 1.0
            && !taken.contains(slug)
        {
            extra.push((w, JsonValue::Array(vec![js(slug), arr[1].clone()])));
        }
    }
    extra.sort_by(|a, b| b.0.total_cmp(&a.0));
    extra.into_iter().map(|(_, v)| v).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn plan(
    save: &Save,
    names: &Names,
    static_data: &StaticData,
    businesses: &[JsonValue],
    catalogue: &JsonValue,
    recipes: &Map<String, JsonValue>,
    stations: &HashMap<String, (String, i64)>,
    prices: &JsonValue,
    rhythm: &JsonValue,
) -> JsonValue {
    let mut services: HashSet<String> = ISSUED_ITEMS.iter().map(|s| (*s).to_string()).collect();
    let mut pages: HashMap<String, &str> = HashMap::new();
    for (key, text) in &names.locale {
        if let Some(rest) = key.strip_prefix("help_")
            && let Some(btype) = rest.strip_suffix("_content")
            && let Some(after) = btype.strip_prefix("ba:businesstype_")
            && !after.is_empty()
            && after.bytes().all(is_slug_char)
        {
            pages.insert(btype.to_string(), text.as_str());
            for (_, slug) in find_markdown_links(text, "fees-") {
                services.insert(format!("ba:itemname_{slug}"));
            }
        }
    }

    let mut catalogue_out = Map::new();
    let mut cat_products: HashMap<String, HashSet<String>> = HashMap::new();
    let mut cat_planable: HashMap<String, HashSet<String>> = HashMap::new();
    if let Some(cat_obj) = catalogue.as_object() {
        for (kind, items_val) in cat_obj {
            let sold: BTreeSet<String> = items_val
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let text = pages.get(kind).copied();
            let header = text.and_then(find_sells_header);
            let sells = match (text, header) {
                (Some(t), Some((_, end))) => t[end..]
                    .trim_start_matches('\n')
                    .split("\n\n")
                    .next()
                    .unwrap_or(""),
                _ => "",
            };
            let before = match (text, header) {
                (Some(t), Some((start, _))) => &t[..start],
                (Some(t), None) => t,
                (None, _) => "",
            };
            let mut kind_services_set: BTreeSet<String> = BTreeSet::new();
            for (_, s) in find_markdown_links(sells, "fees-") {
                kind_services_set.insert(format!("ba:itemname_{s}"));
            }
            for item in &sold {
                if services.contains(item) {
                    kind_services_set.insert(item.clone());
                }
            }
            let kind_services: Vec<String> = kind_services_set.iter().cloned().collect();
            let mut physical: BTreeSet<String> = sold
                .iter()
                .filter(|item| !services.contains(*item))
                .cloned()
                .collect();
            if !kind_services.is_empty() {
                for (_, s) in find_markdown_links(before, "products-") {
                    physical.insert(format!("ba:itemname_{s}"));
                }
            }
            let has_issued = ISSUED_ITEMS.iter().any(|it| sold.contains(*it));
            if has_issued && let (Some(t), Some((_, end))) = (text, header) {
                const EXTRAS: &str = "can additionally sell:";
                if let Some(rel) = t[end..].find(EXTRAS) {
                    let ex_start = end + rel + EXTRAS.len();
                    let block = t[ex_start..]
                        .trim_start_matches('\n')
                        .split("\n\n")
                        .next()
                        .unwrap_or("");
                    for (_, s) in find_markdown_links(block, "products-") {
                        physical.insert(format!("ba:itemname_{s}"));
                    }
                }
            }
            let mut taken: HashSet<String> = services.clone();
            for s in &physical {
                taken.insert(s.clone());
            }
            for s in &kind_services {
                taken.insert(s.clone());
            }
            let extra = plan_extra(kind, &taken, &static_data.store_rules);
            let prod_set: HashSet<String> = physical.iter().cloned().collect();
            let mut plan_set: HashSet<String> = prod_set.clone();
            for ex in &extra {
                if let Some(s) = ex
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                {
                    plan_set.insert(s.to_string());
                }
            }
            cat_products.insert(kind.clone(), prod_set);
            cat_planable.insert(kind.clone(), plan_set);

            let mut entry = Map::new();
            entry.insert("type".to_string(), js(names.label(Some(kind), "-")));
            entry.insert(
                "products".to_string(),
                JsonValue::Array(physical.into_iter().map(js).collect()),
            );
            entry.insert(
                "services".to_string(),
                JsonValue::Array(kind_services.into_iter().map(js).collect()),
            );
            entry.insert("extra".to_string(), JsonValue::Array(extra));
            catalogue_out.insert(kind.clone(), JsonValue::Object(entry));
        }
    }

    let mut mine_order: Vec<String> = Vec::new();
    let mut mine: HashMap<String, MineProducts> = HashMap::new();
    let mut site_counts: HashMap<String, i64> = HashMap::new();
    for b in businesses {
        if b.get("status").and_then(|v| v.as_str()) != Some("retail")
            || b.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0) == 0.0
        {
            continue;
        }
        let kind = b
            .get("typeSlug")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        *site_counts.entry(kind.clone()).or_insert(0) += 1;
        if let Some(lines) = b.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                let price = line.get("price").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let rate = line.get("rate").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let retired = line
                    .get("retired")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if price != 0.0
                    && rate > 0.0
                    && !retired
                    && let Some(slug) = line.get("slug").and_then(|v| v.as_str())
                {
                    if !mine.contains_key(&kind) {
                        mine_order.push(kind.clone());
                    }
                    let (prod_ord, prod_map) = mine
                        .entry(kind.clone())
                        .or_insert_with(|| (Vec::new(), HashMap::new()));
                    if !prod_map.contains_key(slug) {
                        prod_ord.push(slug.to_string());
                    }
                    prod_map.entry(slug.to_string()).or_default().push(rate);
                }
            }
        }
    }

    let empty_set: HashSet<String> = HashSet::new();
    let mut own = Map::new();
    for kind in mine_order {
        let Some((prod_ord, prod_map)) = mine.get(&kind) else {
            continue;
        };
        let planable = cat_planable.get(&kind).unwrap_or(&empty_set);
        let products_set = cat_products.get(&kind).unwrap_or(&empty_set);
        let cnt = site_counts.get(&kind).copied().unwrap_or(0);
        let mut per_day = Map::new();
        let mut sellers = Map::new();
        let mut stocked = Map::new();
        for s in prod_ord {
            let v = &prod_map[s];
            if planable.contains(s) {
                let avg = py_sum_f64(v.iter().copied()) / (v.len() as f64);
                per_day.insert(s.clone(), jf_raw(py_round(avg, 1)));
                if !products_set.contains(s) {
                    sellers.insert(s.clone(), ji(v.len() as i64));
                }
            }
            if products_set.contains(s) {
                stocked.insert(s.clone(), ji(v.len() as i64));
            }
        }
        let mut om = Map::new();
        om.insert("sites".to_string(), ji(cnt));
        om.insert("shops".to_string(), ji(cnt));
        om.insert("perDay".to_string(), JsonValue::Object(per_day));
        om.insert("sellers".to_string(), JsonValue::Object(sellers));
        om.insert("stocked".to_string(), JsonValue::Object(stocked));
        own.insert(kind, JsonValue::Object(om));
    }

    let mut labels = Map::new();
    for recipe in recipes.values() {
        if let (Some(slug), Some(item)) = (
            recipe.get("slug").and_then(|v| v.as_str()),
            recipe.get("item").and_then(|v| v.as_str()),
        ) {
            labels.insert(slug.to_string(), js(item));
        }
        if let Some(ings) = recipe.get("ingredients").and_then(|v| v.as_array()) {
            for ing in ings {
                if let (Some(slug), Some(item)) = (
                    ing.get("slug").and_then(|v| v.as_str()),
                    ing.get("item").and_then(|v| v.as_str()),
                ) {
                    labels.insert(slug.to_string(), js(item));
                }
            }
        }
    }
    for entry in catalogue_out.values() {
        for field in ["products", "services"] {
            if let Some(arr) = entry.get(field).and_then(|v| v.as_array()) {
                for sv in arr {
                    if let Some(slug) = sv.as_str()
                        && !labels.contains_key(slug)
                    {
                        labels.insert(slug.to_string(), js(names.label(Some(slug), "-")));
                    }
                }
            }
        }
        if let Some(arr) = entry.get("extra").and_then(|v| v.as_array()) {
            for pair in arr {
                if let Some(slug) = pair
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                    && !labels.contains_key(slug)
                {
                    labels.insert(slug.to_string(), js(names.label(Some(slug), "-")));
                }
            }
        }
    }

    let partnerships = save.root_items("importPartnerships");
    let ranks = import_ranks(save, &partnerships);
    struct SourceState {
        ordered: i64,
        paused: i64,
        active: bool,
        contracts: Vec<JsonValue>,
        froms: Vec<String>,
        warehouses: Vec<String>,
    }
    struct DropGroup {
        active: Vec<JsonValue>,
        paused: Vec<JsonValue>,
    }
    let mut source_order: Vec<String> = Vec::new();
    let mut sources_map: HashMap<String, SourceState> = HashMap::new();
    let mut drop_order: Vec<(String, Option<(String, i64)>)> = Vec::new();
    let mut drops_map: HashMap<(String, Option<(String, i64)>), DropGroup> = HashMap::new();

    for (order, partnership) in partnerships.iter().enumerate() {
        if partnership.tag != TAG_OBJ {
            continue;
        }
        let imp_addr = save
            .get_prop_by_name(partnership.payload, "importAddress")
            .and_then(|v| save.address(v));
        let who = importer_name(names, imp_addr.as_ref());
        let active = save
            .prop_bool(partnership.payload, "isActive")
            .unwrap_or(false);
        let smart = save
            .prop_bool(partnership.payload, "isTarget")
            .unwrap_or(false);
        let rank = ranks[order];
        for product in save.prop_items(partnership.payload, "products") {
            if product.tag != TAG_OBJ {
                continue;
            }
            let Some(item_name) = save.prop_str(product.payload, "itemName") else {
                continue;
            };
            let item_s = item_name.to_string();
            let warehouse = save
                .get_prop_by_name(product.payload, "assignedWarehouse")
                .and_then(|v| save.address(v));
            let wh_label = names.addr(warehouse.as_ref().map(|(s, n)| (s.as_str(), *n)));
            let amount = save
                .prop_i64(product.payload, "amount")
                .or_else(|| save.prop_f64(product.payload, "amount").map(|f| f as i64))
                .unwrap_or(0);

            if !sources_map.contains_key(&item_s) {
                source_order.push(item_s.clone());
                sources_map.insert(
                    item_s.clone(),
                    SourceState {
                        ordered: 0,
                        paused: 0,
                        active: false,
                        contracts: Vec::new(),
                        froms: Vec::new(),
                        warehouses: Vec::new(),
                    },
                );
            }
            let row = sources_map.get_mut(&item_s).unwrap();
            let mut cm = Map::new();
            cm.insert("from".to_string(), js(&who));
            cm.insert("warehouse".to_string(), js(&wh_label));
            cm.insert("ordered".to_string(), ji(amount));
            cm.insert("active".to_string(), jb(active));
            cm.insert("smart".to_string(), jb(smart));
            row.contracts.push(JsonValue::Object(cm));
            if !row.froms.contains(&who) {
                row.froms.push(who.clone());
            }
            if !row.warehouses.contains(&wh_label) {
                row.warehouses.push(wh_label);
            }
            row.active = row.active || active;

            let dkey = (item_s, warehouse);
            if !drops_map.contains_key(&dkey) {
                drop_order.push(dkey.clone());
                drops_map.insert(
                    dkey.clone(),
                    DropGroup {
                        active: Vec::new(),
                        paused: Vec::new(),
                    },
                );
            }
            let mut dm = Map::new();
            dm.insert("amount".to_string(), ji(amount));
            dm.insert("smart".to_string(), jb(smart));
            dm.insert(
                "rank".to_string(),
                JsonValue::Array(vec![ji(rank.0 as i64), ji(rank.1 as i64)]),
            );
            dm.insert("importer".to_string(), js(&who));
            let grp = drops_map.get_mut(&dkey).unwrap();
            if active {
                grp.active.push(JsonValue::Object(dm));
            } else {
                grp.paused.push(JsonValue::Object(dm));
            }
        }
    }

    let rank_key = |d: &JsonValue| -> (i64, i64) {
        let r = d.get("rank").and_then(|v| v.as_array());
        match r {
            Some(a) if a.len() >= 2 => (a[0].as_i64().unwrap_or(0), a[1].as_i64().unwrap_or(0)),
            _ => (0, 0),
        }
    };

    for dkey in &drop_order {
        let grp = drops_map.get_mut(dkey).unwrap();
        grp.active.sort_by_key(&rank_key);
        grp.paused.sort_by_key(&rank_key);
        if let Some(row) = sources_map.get_mut(&dkey.0) {
            row.ordered += import_drop(0.0, &grp.active) as i64;
            row.paused += import_drop(0.0, &grp.paused) as i64;
        }
    }

    let mut sources_out = Map::new();
    for item in source_order {
        let Some(row) = sources_map.remove(&item) else {
            continue;
        };
        let mut depots: Vec<JsonValue> = Vec::new();
        let mut any_smart = false;
        for dkey in &drop_order {
            if dkey.0 != item {
                continue;
            }
            let grp = &drops_map[dkey];
            let lead = if row.active { &grp.active } else { &grp.paused };
            let counted: Vec<JsonValue> = lead
                .iter()
                .filter(|d| d.get("amount").and_then(|v| v.as_i64()).unwrap_or(0) != 0)
                .cloned()
                .collect();
            if counted.is_empty() {
                continue;
            }
            let held = import_level(&counted);
            let is_smart = held.get("smart").and_then(|v| v.as_bool()).unwrap_or(false);
            if is_smart {
                any_smart = true;
            }
            let at_idx = held.get("at").and_then(|v| v.as_u64()).map(|u| u as usize);
            let (imp_val, name_val) = if is_smart && let Some(ai) = at_idx {
                let imp_str = counted[ai]
                    .get("importer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let ord = rank_key(&counted[ai]).1;
                let mut combined: Vec<&JsonValue> =
                    grp.active.iter().chain(grp.paused.iter()).collect();
                combined.sort_by_key(|d| rank_key(d));
                let contract_refs: Vec<JsonValue> = combined
                    .into_iter()
                    .map(|d| {
                        let mut cm = Map::new();
                        cm.insert(
                            "importer".to_string(),
                            d.get("importer").cloned().unwrap_or(JsonValue::Null),
                        );
                        cm.insert("order".to_string(), ji(rank_key(d).1));
                        JsonValue::Object(cm)
                    })
                    .collect();
                (
                    js(imp_str),
                    level_name(&contract_refs, Some(imp_str), Some(ord)),
                )
            } else {
                (JsonValue::Null, JsonValue::Null)
            };
            let wh_label = names.addr(dkey.1.as_ref().map(|(s, n)| (s.as_str(), *n)));
            let weekly = import_drop(0.0, &counted) as i64;
            let mut dep = Map::new();
            dep.insert("warehouse".to_string(), js(wh_label));
            dep.insert("smart".to_string(), jb(is_smart));
            dep.insert(
                "level".to_string(),
                held.get("level").cloned().unwrap_or(JsonValue::Null),
            );
            dep.insert("importer".to_string(), imp_val);
            dep.insert("name".to_string(), name_val);
            dep.insert(
                "plainBefore".to_string(),
                held.get("plainBefore").cloned().unwrap_or(ji(0)),
            );
            dep.insert(
                "plainAfter".to_string(),
                held.get("plainAfter").cloned().unwrap_or(ji(0)),
            );
            dep.insert("weekly".to_string(), ji(weekly));
            depots.push(JsonValue::Object(dep));
        }

        let mut sm = Map::new();
        sm.insert("ordered".to_string(), ji(row.ordered));
        sm.insert("paused".to_string(), ji(row.paused));
        sm.insert("active".to_string(), jb(row.active));
        sm.insert("contracts".to_string(), JsonValue::Array(row.contracts));
        sm.insert("depots".to_string(), JsonValue::Array(depots));
        sm.insert("smart".to_string(), jb(any_smart));
        sm.insert("from".to_string(), js(row.froms.join(", ")));
        sm.insert("warehouse".to_string(), js(row.warehouses.join(", ")));
        sources_out.insert(item, JsonValue::Object(sm));
    }

    let beat = rhythm
        .get("customers")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .or_else(|| {
            rhythm
                .get("revenue")
                .and_then(|v| v.as_array())
                .filter(|a| !a.is_empty())
        });
    let uplift = match beat {
        Some(arr) => {
            let max_idx = arr
                .iter()
                .filter_map(|p| p.get("index").and_then(|v| v.as_f64()))
                .fold(f64::NEG_INFINITY, f64::max);
            if max_idx.is_finite() {
                max_idx / 100.0
            } else {
                1.0
            }
        }
        None => 1.0,
    };

    let unit_prices = prices
        .get("unit")
        .cloned()
        .unwrap_or_else(|| JsonValue::Object(Map::new()));
    let price_count = unit_prices.as_object().map(|m| m.len() as i64).unwrap_or(0);

    let mut station_keys: Vec<&String> = stations.keys().collect();
    station_keys.sort();
    let mut stations_out = Map::new();
    for s in station_keys {
        stations_out.insert(s.clone(), ji(stations[s].1));
    }

    let mut out = Map::new();
    out.insert("sources".to_string(), JsonValue::Object(sources_out));
    out.insert(
        "recipes".to_string(),
        JsonValue::Array(recipes.values().cloned().collect()),
    );
    out.insert(
        "workstations".to_string(),
        JsonValue::Object(workstations(names)),
    );
    out.insert("catalogue".to_string(), JsonValue::Object(catalogue_out));
    out.insert("items".to_string(), JsonValue::Object(labels));
    out.insert("own".to_string(), JsonValue::Object(own));
    out.insert("prices".to_string(), unit_prices);
    out.insert(
        "priceDay".to_string(),
        prices.get("day").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert(
        "priceFrom".to_string(),
        prices.get("from").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert("priceCount".to_string(), ji(price_count));
    out.insert("peak".to_string(), jf_raw(py_round(uplift, 3)));
    out.insert("stations".to_string(), JsonValue::Object(stations_out));
    JsonValue::Object(out)
}
