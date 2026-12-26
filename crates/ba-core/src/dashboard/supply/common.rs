use std::borrow::Borrow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use serde_json::{Map, Value as JsonValue};

use crate::msg::{MsgVal, json_text, msg_from_sentinel, msg_p, msg_s};
use crate::save::arena::{Save, TAG_F32, TAG_F64, TAG_I32, TAG_I64, Value};
use crate::save::names::Names;

use super::super::util::{
    FIT_FLOOR, FIT_NOISE, SUPPLY_ROUND_TO, py_round_int,
};

pub const FIT_ORDER: [&str; 3] = ["ok", "tight", "short"];
pub const FLAT_WEEK: [f64; 7] = [1.0; 7];
pub const HAND_ON_PASSES: usize = 50;
pub const LEAST_LOAD_STEPS: usize = 200;
pub const CHAIN_DRAW_PASSES: usize = 300;
pub const CHAIN_DRAW_PASSES_LARGE: usize = 150;
pub const LINE_FULL_SLACK: f64 = 1e-6;
pub const MERGE_SHARE_SLACK: f64 = 1e-9;
pub const ROUTE_POLISH_SITES: usize = 30;
pub const POLISH_ROUNDS: usize = 50;
pub const PHRASE_SHAPES: usize = 2;
pub const STAFF_HOURS_INT: i64 = 168;
pub const LOGISTICS_SKILL: &str = "ba:skill_logisticsmanager";
pub const PURCHASING_SKILL: &str = "ba:skill_purchasingagent";

pub fn node_fit(st: &str) -> &'static str {
    match st {
        "short" | "paused" | "noplan" => "short",
        "tight" | "stalled" => "tight",
        _ => "ok",
    }
}

pub fn fit_rank(f: &str) -> usize {
    match f {
        "ok" => 0,
        "tight" => 1,
        "short" => 2,
        _ => 0,
    }
}

pub fn is_set_word(st: &str) -> bool {
    matches!(st, "short" | "tight" | "noplan")
}

pub fn vehicle_destinations(kind: &str) -> i64 {
    match kind {
        "ba:vehicletype_freighttruckt1" => 4,
        "ba:vehicletype_deliverytruck" => 3,
        "ba:vehicletype_vordv150"
        | "ba:vehicletype_mersaididash"
        | "ba:vehicletype_umcnunavut"
        | "ba:vehicletype_umcdesert"
        | "ba:vehicletype_umcdesertdeliveryjob" => 2,
        "ba:vehicletype_anselmoaf90"
        | "ba:vehicletype_vordpony"
        | "ba:vehicletype_bima320"
        | "ba:vehicletype_vordtiaravic"
        | "ba:vehicletype_mersaidis500"
        | "ba:vehicletype_missamvillian"
        | "ba:vehicletype_honzamimic"
        | "ba:vehicletype_ferdinand112" => 1,
        _ => 0,
    }
}

#[derive(Clone, Debug)]
pub struct OrderedMap<K, V> {
    entries: Vec<(K, V)>,
    index: HashMap<K, usize>,
}

impl<K: Eq + Hash + Clone, V> Default for OrderedMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash + Clone, V> OrderedMap<K, V> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.index.contains_key(key)
    }

    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }

    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.index.get(key).copied().map(|i| &mut self.entries[i].1)
    }

    pub fn insert(&mut self, key: K, val: V) -> Option<V> {
        if let Some(&i) = self.index.get(&key) {
            return Some(std::mem::replace(&mut self.entries[i].1, val));
        }
        let idx = self.entries.len();
        self.index.insert(key.clone(), idx);
        self.entries.push((key, val));
        None
    }

    pub fn entry_or_insert_with<F: FnOnce() -> V>(&mut self, key: K, f: F) -> &mut V {
        if let Some(&i) = self.index.get(&key) {
            return &mut self.entries[i].1;
        }
        let idx = self.entries.len();
        self.index.insert(key.clone(), idx);
        self.entries.push((key, f()));
        &mut self.entries[idx].1
    }

    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let idx = self.index.remove(key)?;
        let (_, val) = self.entries.remove(idx);
        for (i, (k, _)) in self.entries.iter().enumerate().skip(idx) {
            self.index.insert(k.clone(), i);
        }
        Some(val)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.entries.iter_mut().map(|(k, v)| (&*k, v))
    }

    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.entries.iter().map(|(k, _)| k)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.iter().map(|(_, v)| v)
    }
}

impl<K, V> IntoIterator for OrderedMap<K, V> {
    type Item = (K, V);
    type IntoIter = std::vec::IntoIter<(K, V)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

pub fn py_str_repr(s: &str) -> String {
    let has_single = s.contains('\'');
    let has_double = s.contains('"');
    let quote = if has_single && !has_double { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

pub type Pair = (String, String);
pub type EatsByMode = HashMap<&'static str, HashMap<Pair, (f64, f64)>>;
pub type IdleFactsMap = HashMap<Pair, HashMap<&'static str, (String, String)>>;
pub type TargetMap = HashMap<Pair, (i64, String)>;
pub type RoutedCallback<'a> = &'a dyn Fn(&str, &str) -> Option<HashMap<String, f64>>;

pub fn py_sum_f64<I: IntoIterator<Item = f64>>(iter: I) -> f64 {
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
    if s.is_finite() { s + c } else { s }
}

pub const NULL_ITEM: &str = "\0__null__\0";

pub fn is_null_item(s: &str) -> bool {
    s == NULL_ITEM
}

pub fn item_to_json(s: &str) -> JsonValue {
    if s == NULL_ITEM {
        JsonValue::Null
    } else {
        JsonValue::String(s.to_string())
    }
}

pub fn in_order_items<I: IntoIterator<Item = String>>(keys: I) -> Vec<String> {
    let mut v: Vec<String> = keys.into_iter().collect();
    v.sort_by(|a, b| {
        is_null_item(a)
            .cmp(&is_null_item(b))
            .then_with(|| {
                let sa = if is_null_item(a) { "None" } else { a.as_str() };
                let sb = if is_null_item(b) { "None" } else { b.as_str() };
                sa.cmp(sb)
            })
    });
    v
}

pub fn py_pair_key(a: &str, b: &str) -> String {
    if b == NULL_ITEM {
        format!("({}, None)", py_str_repr(a))
    } else {
        format!("({}, {})", py_str_repr(a), py_str_repr(b))
    }
}

pub fn py_opt_pair_key(a: &str, b: Option<&str>) -> String {
    match b {
        Some(s) => format!("({}, {})", py_str_repr(a), py_str_repr(s)),
        None => format!("({}, None)", py_str_repr(a)),
    }
}

pub fn in_order_str<I: IntoIterator<Item = String>>(keys: I) -> Vec<String> {
    let mut v: Vec<String> = keys.into_iter().collect();
    v.sort();
    v
}

pub fn in_order_pairs<I: IntoIterator<Item = (String, String)>>(keys: I) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = keys.into_iter().collect();
    v.sort_by_cached_key(|(a, b)| py_pair_key(a, b));
    v
}

pub fn in_order_opt_pairs<I: IntoIterator<Item = (String, Option<String>)>>(
    keys: I,
) -> Vec<(String, Option<String>)> {
    let mut v: Vec<(String, Option<String>)> = keys.into_iter().collect();
    v.sort_by_cached_key(|(a, b)| py_opt_pair_key(a, b.as_deref()));
    v
}

pub fn py_casefold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch == 'ß' {
            out.push_str("ss");
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

pub fn py_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_cased = false;
    for ch in s.chars() {
        let is_cased = ch.is_lowercase() || ch.is_uppercase();
        if is_cased {
            if prev_cased {
                for c in ch.to_lowercase() {
                    out.push(c);
                }
            } else {
                for c in ch.to_uppercase() {
                    out.push(c);
                }
            }
            prev_cased = true;
        } else {
            out.push(ch);
            prev_cased = false;
        }
    }
    out
}

pub fn py_json_eq(a: &JsonValue, b: &JsonValue) -> bool {
    match (a, b) {
        (JsonValue::Null, JsonValue::Null) => true,
        (JsonValue::Bool(x), JsonValue::Bool(y)) => x == y,
        (JsonValue::String(x), JsonValue::String(y)) => x == y,
        (JsonValue::Number(x), JsonValue::Number(y)) => {
            if let (Some(xi), Some(yi)) = (x.as_i64(), y.as_i64()) {
                xi == yi
            } else if let (Some(xu), Some(yu)) = (x.as_u64(), y.as_u64()) {
                xu == yu
            } else if let (Some(xf), Some(yf)) = (x.as_f64(), y.as_f64()) {
                xf == yf
            } else {
                x == y
            }
        }
        (JsonValue::Array(x), JsonValue::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(ai, bi)| py_json_eq(ai, bi))
        }
        (JsonValue::Object(x), JsonValue::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|yv| py_json_eq(v, yv)))
        }
        _ => false,
    }
}

pub fn json_f64(v: Option<&JsonValue>) -> f64 {
    v.and_then(|x| x.as_f64()).unwrap_or(0.0)
}

pub fn json_i64(v: Option<&JsonValue>) -> i64 {
    match v {
        Some(JsonValue::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        _ => 0,
    }
}

pub fn json_bool(v: Option<&JsonValue>) -> bool {
    match v {
        Some(JsonValue::Bool(b)) => *b,
        Some(JsonValue::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(JsonValue::Array(a)) => !a.is_empty(),
        Some(JsonValue::Object(m)) => !m.is_empty(),
        _ => false,
    }
}

pub fn json_str(v: Option<&JsonValue>) -> &str {
    v.and_then(|x| x.as_str()).unwrap_or("")
}

pub fn val_is_num(v: Value) -> bool {
    matches!(v.tag, TAG_I32 | TAG_I64 | TAG_F32 | TAG_F64)
}

pub fn val_is_strict_int(v: Value) -> bool {
    matches!(v.tag, TAG_I32 | TAG_I64)
}

pub fn prop_num_f64(save: &Save, obj_id: u32, name: &str) -> Option<f64> {
    let v = save.prop_deref(obj_id, name)?;
    if val_is_num(v) {
        save.value_as_f64(v)
    } else {
        None
    }
}

pub fn prop_strict_int(save: &Save, obj_id: u32, name: &str) -> Option<i64> {
    let v = save.prop_deref(obj_id, name)?;
    if val_is_strict_int(v) {
        save.value_as_i64(v)
    } else {
        None
    }
}

pub fn prop_json_or_null(save: &Save, obj_id: u32, name: &str) -> JsonValue {
    match save.prop_deref(obj_id, name) {
        Some(v) => save.value_to_json(v),
        None => JsonValue::Null,
    }
}

pub fn address_of_opt(save: &Save, reg_obj: u32) -> (Option<String>, Option<i64>) {
    (
        save.prop_str(reg_obj, "StreetName").map(str::to_string),
        save.prop_i64(reg_obj, "StreetNumber"),
    )
}

pub fn ceil_ten(value: f64) -> i64 {
    ((value / (SUPPLY_ROUND_TO as f64)).ceil() as i64) * SUPPLY_ROUND_TO
}

pub fn below(have: f64, figure: f64) -> bool {
    figure != 0.0 && figure - have > (figure * FIT_NOISE).max(FIT_FLOOR)
}

pub fn week_sold_typed(_business: &JsonValue, line: &JsonValue) -> (f64, bool) {
    if let Some(ws) = line.get("weekSold") {
        return (json_f64(Some(ws)), ws.is_i64());
    }
    let rate_val = line.get("tradeRate").or_else(|| line.get("rate"));
    let is_int = rate_val.is_some_and(|v| v.is_i64());
    (json_f64(rate_val) * 7.0, is_int)
}

pub fn week_sold(business: &JsonValue, line: &JsonValue) -> f64 {
    week_sold_typed(business, line).0
}

pub fn line_trade_rate(line: &JsonValue) -> f64 {
    line.get("tradeRate")
        .map(|v| json_f64(Some(v)))
        .unwrap_or_else(|| json_f64(line.get("rate")))
}

pub fn mode_changes(
    base: &Map<String, JsonValue>,
    other: &Map<String, JsonValue>,
) -> Map<String, JsonValue> {
    let mut changed = Map::new();
    for (k, v) in other {
        if base.get(k).is_none_or(|bv| !py_json_eq(bv, v)) {
            changed.insert(k.clone(), v.clone());
        }
    }
    for (k, bv) in base {
        if !other.contains_key(k) && !bv.is_null() {
            changed.insert(k.clone(), JsonValue::Null);
        }
    }
    changed
}

pub fn switched_off(save: &Save, machine_obj: u32) -> bool {
    let produce_up_to = save.prop_bool(machine_obj, "produceUpTo").unwrap_or(false);
    if !produce_up_to {
        return false;
    }
    let val = save
        .prop_deref(machine_obj, "produceUpToValue")
        .and_then(|v| save.value_as_f64(v))
        .unwrap_or(0.0);
    val == 0.0
}

pub fn station_name(names: &Names, slug: &str) -> String {
    let key = format!("help_factory_workstation_{slug}_content");
    if let Some(text) = names.locale.get(&key) {
        let bytes = text.as_bytes();
        let mut pos = 0;
        while pos + 4 <= bytes.len() {
            if bytes[pos] == b'*' && bytes[pos + 1] == b'*' {
                let inner_start = pos + 2;
                let mut end = inner_start;
                while end < bytes.len() && bytes[end] != b'*' {
                    end += 1;
                }
                if end > inner_start
                    && end + 1 < bytes.len()
                    && bytes[end] == b'*'
                    && bytes[end + 1] == b'*'
                {
                    return text[inner_start..end].to_string();
                }
                pos += 1;
            } else {
                pos += 1;
            }
        }
    }
    format!("{} Workstation", py_title(slug))
}

pub fn sp_list(items: &[JsonValue], sep: &str) -> JsonValue {
    if items.is_empty() {
        return JsonValue::String(String::new());
    }
    if items.len() == 1 {
        return items[0].clone();
    }
    let rest = sp_list(&items[1..], sep);
    let a = MsgVal::from_json(&items[0]);
    let b = MsgVal::from_json(&rest);
    match sep {
        ", " => msg_s("sp.py.list.comma", "{a}, {b}", vec![("a", a), ("b", b)]),
        "; " => msg_s("sp.py.list.semi", "{a}; {b}", vec![("a", a), ("b", b)]),
        " and " => msg_s("sp.py.list.and", "{a} and {b}", vec![("a", a), ("b", b)]),
        _ => JsonValue::String(String::new()),
    }
}

pub fn sp_weekday(wd: i64) -> JsonValue {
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

pub fn sp_hours(start: i64, end: i64) -> JsonValue {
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

pub fn sp_days(first: i64, last: i64) -> JsonValue {
    msg_s(
        "sp.py.when.days",
        "{a}-{b}",
        vec![
            ("a", MsgVal::from_json(&sp_weekday(first))),
            ("b", MsgVal::from_json(&sp_weekday(last))),
        ],
    )
}

pub fn sp_counters(office: bool) -> JsonValue {
    if office {
        msg_s("sp.py.workstations", "workstations", vec![])
    } else {
        msg_s("sp.py.counters", "counters", vec![])
    }
}

pub fn sp_station_noun(noun: Option<&str>, station_name: Option<&str>) -> Option<JsonValue> {
    let n = noun.filter(|s| !s.is_empty())?;
    let sn = match station_name {
        Some(s) => MsgVal::Str(s.to_string()),
        None => MsgVal::Null,
    };
    Some(msg_s(
        "sp.py.noun.station",
        "{stations}",
        vec![("stations", MsgVal::Str(n.to_string())), ("station_name", sn)],
    ))
}

fn cap_first_str(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(s.len());
    for u in first.to_uppercase() {
        out.push(u);
    }
    out.push_str(chars.as_str());
    out
}

fn cap_first_msgval(val: &MsgVal) -> MsgVal {
    match val {
        MsgVal::Msg(m) => MsgVal::from_json(&cap_first(&crate::msg::msg_to_sentinel(m))),
        MsgVal::Str(s) => MsgVal::Str(cap_first_str(s)),
        other => other.clone(),
    }
}

pub fn cap_first(value: &JsonValue) -> JsonValue {
    let txt = json_text(value).unwrap_or("");
    if let Some(first) = txt.chars().next() {
        let up: String = first.to_uppercase().collect();
        if up == first.to_string() {
            return value.clone();
        }
    } else {
        return value.clone();
    }
    if let Some(m) = msg_from_sentinel(value) {
        let key = m.key.as_deref().unwrap_or("");
        let find_p = |name: &str| -> MsgVal {
            m.p.iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
                .unwrap_or(MsgVal::Null)
        };
        let rest = || -> Vec<(String, MsgVal)> {
            m.p.iter()
                .filter(|(k, _)| k != "a")
                .cloned()
                .collect()
        };
        match key {
            "sp.py.list.and" => {
                let mut params = vec![("a".to_string(), cap_first_msgval(&find_p("a")))];
                params.extend(rest());
                return crate::msg::msg_json(
                    "sp.py.list.and",
                    crate::msg::Template::Single("{a} and {b}"),
                    params,
                );
            }
            "sp.py.list.comma" => {
                let mut params = vec![("a".to_string(), cap_first_msgval(&find_p("a")))];
                params.extend(rest());
                return crate::msg::msg_json(
                    "sp.py.list.comma",
                    crate::msg::Template::Single("{a}, {b}"),
                    params,
                );
            }
            "sp.py.list.semi" => {
                let mut params = vec![("a".to_string(), cap_first_msgval(&find_p("a")))];
                params.extend(rest());
                return crate::msg::msg_json(
                    "sp.py.list.semi",
                    crate::msg::Template::Single("{a}; {b}"),
                    params,
                );
            }
            "sp.py.limit.staffing" => {
                return msg_s("sp.py.limit.staffing.first", "Staffing", vec![]);
            }
            "sp.py.limit.registers" => {
                return msg_s("sp.py.limit.registers.first", "Registers", vec![]);
            }
            "sp.py.workstations" => {
                return msg_s("sp.py.workstations.first", "Workstations", vec![]);
            }
            "sp.py.limit.station" => {
                return msg_s(
                    "sp.py.limit.station.first",
                    "{stations}",
                    vec![
                        ("stations", cap_first_msgval(&find_p("stations"))),
                        ("station_name", find_p("station_name")),
                    ],
                );
            }
            "sp.py.limit.station.staff" => {
                return msg_s(
                    "sp.py.limit.station.staff.first",
                    "{station} staffing",
                    vec![
                        ("station", cap_first_msgval(&find_p("station"))),
                        ("station_name", find_p("station_name")),
                    ],
                );
            }
            _ => {}
        }
    }
    JsonValue::String(cap_first_str(txt))
}

pub fn hour_phrase(hours_by_day: &BTreeMap<i64, HashSet<i64>>, sep: &str) -> JsonValue {
    let mut shapes: OrderedMap<Vec<String>, (Vec<JsonValue>, Vec<i64>)> = OrderedMap::new();
    for (&wd, hours) in hours_by_day {
        let mut run_msgs = Vec::new();
        let mut run_keys = Vec::new();
        let mut start: Option<i64> = None;
        for h in 0..=24 {
            if hours.contains(&h) && start.is_none() {
                start = Some(h);
            } else if !hours.contains(&h)
                && let Some(st) = start.take()
            {
                let m = sp_hours(st, h);
                run_keys.push(json_text(&m).unwrap_or("").to_string());
                run_msgs.push(m);
            }
        }
        let entry = shapes.entry_or_insert_with(run_keys, || (run_msgs, Vec::new()));
        entry.1.push(wd);
    }
    let mut ranked: Vec<(Vec<JsonValue>, Vec<i64>)> =
        shapes.into_iter().map(|(_, v)| v).collect();
    ranked.sort_by(|a, b| {
        (-(a.1.len() as isize))
            .cmp(&(-(b.1.len() as isize)))
            .then_with(|| (-(a.0.len() as isize)).cmp(&(-(b.0.len() as isize))))
    });
    let order = [1i64, 2, 3, 4, 5, 6, 0];
    let pos_of = |d: i64| -> usize { order.iter().position(|&x| x == d).unwrap_or(0) };
    let mut parts = Vec::new();
    let mut spare: i64 = 0;
    for (shape, days) in ranked {
        let mut picked = days;
        picked.sort_by_key(|&d| pos_of(d));
        if parts.len() >= PHRASE_SHAPES {
            for &d in &picked {
                if let Some(h) = hours_by_day.get(&d) {
                    spare += h.len() as i64;
                }
            }
            continue;
        }
        let label = if picked.len() == 7 {
            msg_s("sp.py.when.everyday", "every day", vec![])
        } else if picked.len() > 2 && {
            let p0 = pos_of(picked[0]);
            picked
                .iter()
                .enumerate()
                .all(|(idx, &d)| pos_of(d) == p0 + idx)
        } {
            sp_days(picked[0], *picked.last().unwrap())
        } else {
            let wds: Vec<JsonValue> = picked.iter().map(|&d| sp_weekday(d)).collect();
            sp_list(&wds, ", ")
        };
        parts.push(msg_s(
            "sp.py.when.part",
            "{days} {hours}",
            vec![
                ("days", MsgVal::from_json(&label)),
                ("hours", MsgVal::from_json(&sp_list(&shape, ", "))),
            ],
        ));
    }
    let phrase = sp_list(&parts, sep);
    if spare > 0 {
        return msg_p(
            "sp.py.when.scattered",
            "{when} and {n} scattered hour",
            "{when} and {n} scattered hours",
            vec![
                ("when", MsgVal::from_json(&phrase)),
                ("n", MsgVal::Int(spare)),
            ],
        );
    }
    phrase
}

pub fn off_hours(covered: &HashSet<(i64, i64)>) -> JsonValue {
    let weekdays = [1i64, 2, 3, 4, 5, 6, 0];
    let mut groups: OrderedMap<String, (Vec<usize>, JsonValue)> = OrderedMap::new();
    for (day, &wd) in weekdays.iter().enumerate() {
        let gaps: Vec<i64> = (0..24)
            .filter(|&h| !covered.contains(&(wd, h)))
            .collect();
        if gaps.is_empty() {
            continue;
        }
        let mut runs = Vec::new();
        let mut start = gaps[0];
        let mut prev = gaps[0];
        for &h in &gaps[1..] {
            if h != prev + 1 {
                runs.push(msg_s(
                    "sp.py.when.hours",
                    "{a}-{b}",
                    vec![("a", MsgVal::Int(start)), ("b", MsgVal::Int(prev + 1))],
                ));
                start = h;
            }
            prev = h;
        }
        runs.push(msg_s(
            "sp.py.when.hours",
            "{a}-{b}",
            vec![("a", MsgVal::Int(start)), ("b", MsgVal::Int(prev + 1))],
        ));
        let hours = sp_list(&runs, ", ");
        let htext = json_text(&hours).unwrap_or("").to_string();
        let entry = groups.entry_or_insert_with(htext, || (Vec::new(), hours));
        entry.0.push(day);
    }
    let mut parts = Vec::new();
    for (_, (days, said)) in groups {
        let mut ranges = Vec::new();
        let mut start = days[0];
        let mut prev = days[0];
        let day_range = |first: usize, last: usize| -> JsonValue {
            let a = weekdays[first];
            let b = weekdays[last];
            if first == last {
                sp_weekday(a)
            } else {
                sp_days(a, b)
            }
        };
        for &d in &days[1..] {
            if d != prev + 1 {
                ranges.push(day_range(start, prev));
                start = d;
            }
            prev = d;
        }
        ranges.push(day_range(start, prev));
        parts.push(msg_s(
            "sp.py.when.part",
            "{days} {hours}",
            vec![
                ("days", MsgVal::from_json(&sp_list(&ranges, ", "))),
                ("hours", MsgVal::from_json(&said)),
            ],
        ));
    }
    sp_list(&parts, "; ")
}

pub fn round_i64(x: f64) -> i64 {
    py_round_int(x)
}
