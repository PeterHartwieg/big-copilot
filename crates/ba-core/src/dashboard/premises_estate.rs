use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::facts;
use crate::mods;
use crate::msg::{MsgVal, json_text, msg_p, msg_s};
use crate::save::arena::{
    Save, TAG_F32, TAG_F64, TAG_I32, TAG_I64, TAG_NULL, TAG_OBJ, TAG_STR, Value,
};
use crate::save::names::Names;

use super::data::{ModRules, StaticData};
use super::history::History;
use super::util::{
    DAYS_PER_YEAR, DEPOSIT_MAX_FACTOR, DEPOSIT_MIN_FACTOR, DEPOSIT_TRANSACTION, EMPTY_TYPE,
    HOOD_LABELS, ISSUED_ITEMS, PAPER_BAG, RENT_OFFICE_FACTOR, address_of, days_per_year,
    deposit_estimate, door_caps, f32_val, hood_key, is_office_type, is_retail_type, is_venue_type,
    jb, jf_raw, ji, js, money, money_json, py_round, py_round_int, rent_estimate, rent_rate,
    site_key, size_cap,
};

pub const SPECIAL_RIVAL_NAMES: [(&str, &str); 4] = [
    ("yXNH9hTIv0KhI5OI8be0A==", "Huang Guo"),
    ("jTnQhoNwhkuGDTnL6K0Sxw==", "Ingrid Schneider"),
    ("HJFtA8Jq+kOZ6KHWfS8PQ==", "Jessica Johnson"),
    ("ju1yVbREcE2B5ymg6q5tyA==", "Thierry Laurent Moreau"),
];

pub const OPENING_EVENT: i64 = 0;
pub const UNRENTABLE_BUILDINGS: [&str; 2] = ["residential", "special"];
pub const FLOOR_PLAN_KINDS: [&str; 5] = ["retail", "office", "warehouse", "cinema", "theater"];

pub const REAL_ESTATE_BASE: f64 = 20554.0;
pub const REAL_ESTATE_RENT: f64 = 0.00056;
pub const VILLA_SIZE: &str = "T";
pub const PROPERTY_TAX_PER_SQM: f64 = 3.5;
pub const UNLISTED_OFFER: f64 = 1.01;
pub const FILL_STEP: f64 = 0.21 * 4.5;
pub const GAIN_SHARE: f64 = 0.05;
pub const GAIN_FLOOR: f64 = 100.0;
pub const TAX_DEDUCTIBLE_TYPES: [&str; 5] = ["retail", "office", "cinema", "theater", "warehouse"];
pub const TAX_THRESHOLD: i64 = 150_000;
pub const TAX_RECURRING_PREFIXES: [&str; 4] =
    ["tax_", "econoview_", "ba:transaction_", "oc:tax_expense_"];
pub const TAX_ONCE_KEYS: [&str; 1] = ["tax_vehicle"];
pub const TAX_PICK_SLACK: f64 = 0.002;
pub const TAX_PICK_NODES: usize = 20_000;
pub const TAX_EVE_SHARE: f64 = 0.01;
pub const TAX_EVE_FLOOR: f64 = 10_000.0;

pub const RIVAL_BUILDING_TYPES: [&str; 4] = ["retail", "office", "cinema", "theater"];
pub const RIVAL_NULL_TYPES: [&str; 2] = ["retail", "office"];
pub const RIVAL_WINDOW: i64 = 7;
pub const RIVALRY_TIE: f64 = 1.0;
pub const RIVALRY_STRIP: i64 = 15;

fn json_truthy(v: &JsonValue) -> bool {
    match v {
        JsonValue::Null => false,
        JsonValue::Bool(b) => *b,
        JsonValue::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        JsonValue::String(s) => !s.is_empty(),
        JsonValue::Array(a) => !a.is_empty(),
        JsonValue::Object(o) => !o.is_empty(),
    }
}

fn json_scalar_str(v: &JsonValue) -> String {
    if let Some(s) = v.as_str() {
        s.to_string()
    } else if let Some(i) = v.as_i64() {
        i.to_string()
    } else if let Some(u) = v.as_u64() {
        u.to_string()
    } else {
        v.to_string()
    }
}

fn py_money_json(x: f64) -> JsonValue {
    money_json(if x == 0.0 { 0.0 } else { x })
}

fn py_fsum<I: IntoIterator<Item = f64>>(iter: I) -> f64 {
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
    s + c
}

fn try_f32(x: f64) -> Option<f64> {
    if !x.is_finite() {
        return None;
    }
    let f = x as f32;
    if f.is_finite() { Some(f as f64) } else { None }
}

fn is_numeric_val(v: Value) -> bool {
    matches!(v.tag, TAG_I32 | TAG_I64 | TAG_F32 | TAG_F64)
}

fn prop_num_or_zero(save: &Save, obj: u32, name: &str) -> (f64, bool, i64) {
    let Some(v) = save.prop_deref(obj, name) else {
        return (0.0, false, 0);
    };
    match v.tag {
        TAG_I32 | TAG_I64 => {
            let i = save.value_as_i64(v).unwrap_or(0);
            (i as f64, false, i)
        }
        TAG_F32 | TAG_F64 => {
            let f = save.value_as_f64(v).unwrap_or(0.0);
            if f == 0.0 {
                (0.0, false, 0)
            } else {
                (f, true, 0)
            }
        }
        _ => (0.0, false, 0),
    }
}

fn prop_abs_or_zero_json(save: &Save, obj: u32, name: &str) -> JsonValue {
    let (f, is_float, i) = prop_num_or_zero(save, obj, name);
    if is_float {
        jf_raw(f.abs())
    } else {
        ji(i.abs())
    }
}

fn prop_round_or_zero_json(save: &Save, obj: u32, name: &str, ndigits: i32) -> (f64, JsonValue) {
    let (f, is_float, i) = prop_num_or_zero(save, obj, name);
    if is_float {
        (f, jf_raw(py_round(f, ndigits)))
    } else {
        (i as f64, ji(i))
    }
}

fn py_title(s: &str) -> String {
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

fn py_addr_tuple_str(addr: &(String, i64)) -> String {
    if addr.0.contains('\'') && !addr.0.contains('"') {
        format!("(\"{}\", {})", addr.0, addr.1)
    } else {
        format!("('{}', {})", addr.0, addr.1)
    }
}

fn special_rival_name(rival_id: &str) -> Option<&'static str> {
    SPECIAL_RIVAL_NAMES
        .iter()
        .find(|(k, _)| *k == rival_id)
        .map(|(_, v)| *v)
}

fn parse_rival_message_name(key: &str) -> Option<String> {
    let rest = key.strip_prefix("rivals_")?;
    let sep = rest.rfind('_')?;
    let middle = &rest[..sep];
    let suffix = &rest[sep + 1..];
    if middle.is_empty() || middle.contains('\n') || suffix.is_empty() {
        return None;
    }
    if !suffix
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    {
        return None;
    }
    Some(py_title(&middle.replace('_', " ")))
}

fn real_estate_hood(h: &str) -> Option<f64> {
    match h {
        "midtown" => Some(2.2),
        "hellskitchen" => Some(1.3),
        "murrayhill" => Some(0.9),
        "garmentdistrict" => Some(0.65),
        "lowermanhattan" => Some(0.55),
        "industrycity" => Some(0.5),
        "thehamptons" => Some(0.5),
        _ => None,
    }
}

fn real_estate_type(t: &str) -> Option<f64> {
    match t {
        "retail" => Some(1.0),
        "office" => Some(0.75),
        "residential" => Some(1.5),
        "warehouse" => Some(0.5),
        "cinema" => Some(1.0),
        "theater" => Some(1.0),
        "special" => Some(0.0),
        _ => None,
    }
}

fn recurring_deduction(key: Option<&str>) -> bool {
    let s = key.unwrap_or("");
    TAX_RECURRING_PREFIXES.iter().any(|p| s.starts_with(p))
        && !TAX_ONCE_KEYS.iter().any(|p| s.starts_with(p))
}

fn sha1_hex10(input: &[u8]) -> String {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(input.len() + 72);
    padded.extend_from_slice(input);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in padded.as_chunks::<64>().0 {
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let j = i * 4;
            *word = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDCu32),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }
    let hex = format!("{h0:08x}{h1:08x}");
    hex[..10].to_string()
}

fn alert_id(group: &str, place: &str, subject: &str) -> String {
    let joined = format!("{group}:{place}:{subject}");
    sha1_hex10(joined.as_bytes())
}

fn estate_finding(
    level: &str,
    site: JsonValue,
    group: &str,
    text: JsonValue,
    worth: Option<f64>,
    always: bool,
    ev: Option<JsonValue>,
) -> JsonValue {
    let site_text = json_text(&site).unwrap_or("");
    let id = alert_id(group, site_text, "");
    let unit = if group == "rentprice" {
        msg_s("f.unit.rent", "/day rent", vec![])
    } else {
        js("")
    };
    let mut m = Map::new();
    m.insert("level".to_string(), js(level));
    m.insert("site".to_string(), site);
    m.insert("group".to_string(), js(group));
    m.insert("text".to_string(), text);
    m.insert("rank".to_string(), jf_raw(0.0));
    m.insert("subject".to_string(), js(""));
    m.insert("named".to_string(), js(""));
    m.insert(
        "worth".to_string(),
        worth.map(jf_raw).unwrap_or(JsonValue::Null),
    );
    m.insert("unit".to_string(), unit);
    m.insert("id".to_string(), js(id));
    m.insert("siteKey".to_string(), JsonValue::Null);
    m.insert("always".to_string(), jb(always));
    if let Some(ev_val) = ev
        && json_truthy(&ev_val)
    {
        m.insert("ev".to_string(), ev_val);
    }
    JsonValue::Object(m)
}

pub fn deposit_check(save: &Save, mod_rules: &ModRules) -> JsonValue {
    let table = &mod_rules.buildings;
    let occupancy = mod_rules.occupancy();
    let mut worst = 0.0f64;
    let mut paid_count = 0i64;
    let mut owned: HashSet<(String, i64)> = HashSet::new();
    if occupancy.is_some() {
        for e in save.root_items("realEstate") {
            if e.tag == TAG_OBJ
                && let Some(addr) = save
                    .get_prop_by_name(e.payload, "address")
                    .and_then(|v| save.address(v))
            {
                owned.insert(addr);
            }
        }
        for r in save.root_items("BuildingRegistrations") {
            if r.tag == TAG_OBJ
                && save
                    .prop_bool(r.payload, "BuildingOwnedByPlayer")
                    .unwrap_or(false)
                && let Some(addr) = address_of(save, r.payload)
            {
                owned.insert(addr);
            }
        }
    }
    let rebalance = occupancy
        .and_then(|occ| occ.get("rent"))
        .and_then(|r| r.get("rebalance"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let (low, high) = if rebalance {
        (10.0, 20.0)
    } else {
        (DEPOSIT_MIN_FACTOR, DEPOSIT_MAX_FACTOR)
    };
    for tx in save.root_items("Transactions") {
        if tx.tag != TAG_OBJ {
            continue;
        }
        if save.prop_str(tx.payload, "transactionType") != Some(DEPOSIT_TRANSACTION) {
            continue;
        }
        let addr = save
            .get_prop_by_name(tx.payload, "address")
            .and_then(|v| save.address(v));
        if occupancy.is_some() && addr.as_ref().is_some_and(|a| owned.contains(a)) {
            continue;
        }
        let Some(row) = addr.as_ref().and_then(|a| table.get(a)) else {
            continue;
        };
        let rent = rent_estimate(row, occupancy, false);
        let estimate = deposit_estimate(row, rent, occupancy, false);
        let paid = save.prop_f64(tx.payload, "amount").unwrap_or(0.0).abs();
        let (Some(est), Some(r)) = (estimate, rent) else {
            continue;
        };
        if est == 0 || r == 0 || paid == 0.0 {
            continue;
        }
        let ratio = paid / (r as f64);
        if !(low..=high).contains(&ratio) {
            continue;
        }
        paid_count += 1;
        let dev = ((est as f64) - paid).abs() / paid;
        if dev > worst {
            worst = dev;
        }
    }
    let mut out = Map::new();
    out.insert("deposits".to_string(), ji(paid_count));
    out.insert("worst".to_string(), jf_raw(py_round(worst, 4)));
    JsonValue::Object(out)
}

pub fn rival_numbers(save: &Save) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    for (idx, state) in save.root_items("rivalStates").into_iter().enumerate() {
        let number = (idx as i64) + 1;
        if state.tag == TAG_OBJ
            && let Some(rid) = save.prop_str(state.payload, "rivalId")
            && !rid.is_empty()
        {
            out.insert(rid.to_string(), number);
        }
    }
    out
}

fn rival_names_ordered(save: &Save, numbers: &HashMap<String, i64>) -> Vec<(i64, String)> {
    let mut found_order: Vec<String> = Vec::new();
    let mut found: HashMap<String, Option<String>> = HashMap::new();
    for state in save.root_items("specialRivalStates") {
        if state.tag != TAG_OBJ {
            continue;
        }
        let Some(rival) = save
            .prop_str(state.payload, "rivalId")
            .filter(|s| !s.is_empty())
            .map(str::to_string)
        else {
            continue;
        };
        if !found.contains_key(&rival) {
            found_order.push(rival.clone());
        }
        if let Some(name) = special_rival_name(&rival) {
            found.insert(rival, Some(name.to_string()));
            continue;
        }
        let mut matched = None;
        for key_val in save.prop_items(state.payload, "sentMessageKeys") {
            let key = save.value_as_str(key_val).unwrap_or("");
            if let Some(derived) = parse_rival_message_name(key) {
                matched = Some(derived);
                break;
            }
        }
        let resolved = matched.or_else(|| special_rival_name(&rival).map(str::to_string));
        found.insert(rival, resolved);
    }

    let mut registrations: HashMap<(String, i64), u32> = HashMap::new();
    for reg in save.root_items("BuildingRegistrations") {
        if reg.tag == TAG_OBJ
            && let Some(addr) = address_of(save, reg.payload)
        {
            registrations.insert(addr, reg.payload);
        }
    }

    let mut claimed_order: Vec<String> = Vec::new();
    let mut claimed: HashMap<String, HashSet<String>> = HashMap::new();
    for event in save.root_items("marketEvents") {
        if event.tag != TAG_OBJ {
            continue;
        }
        if save.prop_i64(event.payload, "type") != Some(OPENING_EVENT) {
            continue;
        }
        let Some(rival_name) = save
            .prop_str(event.payload, "rivalName")
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(addr) = save
            .get_prop_by_name(event.payload, "address")
            .and_then(|v| save.address(v))
        else {
            continue;
        };
        let Some(&reg) = registrations.get(&addr) else {
            continue;
        };
        let Some(owner_rival) = save
            .prop_str(reg, "businessOwnerRivalId")
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if save.prop_i64(reg, "creationDay") != save.prop_i64(event.payload, "startDay") {
            continue;
        }
        if save.prop_str(reg, "BusinessName") != save.prop_str(event.payload, "businessName") {
            continue;
        }
        if !claimed.contains_key(owner_rival) {
            claimed_order.push(owner_rival.to_string());
        }
        claimed
            .entry(owner_rival.to_string())
            .or_default()
            .insert(rival_name.to_string());
    }
    for rival in claimed_order {
        if let Some(names_seen) = claimed.get(&rival)
            && names_seen.len() == 1
            && !found.contains_key(&rival)
        {
            found_order.push(rival.clone());
            found.insert(rival, names_seen.iter().next().cloned());
        }
    }

    let mut out = Vec::new();
    for rival in found_order {
        if let Some(Some(name)) = found.get(&rival)
            && !name.is_empty()
            && let Some(&num) = numbers.get(&rival)
        {
            out.push((num, name.clone()));
        }
    }
    out
}

pub fn rival_names(save: &Save, numbers: &HashMap<String, i64>) -> HashMap<i64, String> {
    rival_names_ordered(save, numbers).into_iter().collect()
}

fn premises_status(save: &Save, reg: u32, row: &JsonValue) -> &'static str {
    if save.prop_bool(reg, "RentedByPlayer").unwrap_or(false) {
        return "mine";
    }
    let kind = save
        .prop_str(reg, "businessTypeName")
        .filter(|s| !s.is_empty());
    let btype = row.get("t").and_then(|v| v.as_str()).unwrap_or("");
    if let Some(k) = kind
        && k != EMPTY_TYPE
        && btype != "residential"
    {
        return if save
            .prop_str(reg, "businessOwnerRivalId")
            .is_some_and(|s| !s.is_empty())
        {
            "rival"
        } else {
            "service"
        };
    }
    if UNRENTABLE_BUILDINGS.contains(&btype) {
        return "unavailable";
    }
    if save.prop_bool(reg, "AvailableForRent").unwrap_or(false) {
        "vacant"
    } else {
        "unavailable"
    }
}

fn premises_demand(market: &JsonValue) -> JsonValue {
    let hoods: Vec<String> = market
        .get("hoods")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let mut grouped: Vec<(String, Vec<JsonValue>)> =
        hoods.iter().map(|h| (h.clone(), Vec::new())).collect();
    for key in ["types", "offices"] {
        let Some(band) = market.get(key).and_then(|v| v.as_array()) else {
            continue;
        };
        for row in band {
            let Some(slug) = row.get("slug").and_then(|v| v.as_str()) else {
                continue;
            };
            let category = if is_office_type(slug) {
                "office"
            } else {
                is_venue_type(slug).unwrap_or("retail")
            };
            let Some(cells) = row.get("cells").and_then(|v| v.as_array()) else {
                continue;
            };
            let type_val = row.get("type").cloned().unwrap_or(JsonValue::Null);
            for (idx, cell) in cells.iter().enumerate() {
                if idx >= grouped.len() {
                    break;
                }
                if !json_truthy(cell) {
                    continue;
                }
                let mut entry = Map::new();
                entry.insert("slug".to_string(), js(slug));
                entry.insert("type".to_string(), type_val.clone());
                entry.insert(
                    "demand".to_string(),
                    cell.get("demand").cloned().unwrap_or(JsonValue::Null),
                );
                entry.insert(
                    "providers".to_string(),
                    cell.get("providers").cloned().unwrap_or(JsonValue::Null),
                );
                entry.insert(
                    "mine".to_string(),
                    jb(cell.get("here").is_some_and(json_truthy)),
                );
                entry.insert("category".to_string(), js(category));
                grouped[idx].1.push(JsonValue::Object(entry));
            }
        }
    }
    let mut out = Map::new();
    for (hood, rows) in grouped {
        if !rows.is_empty() {
            out.insert(hood, JsonValue::Array(rows));
        }
    }
    JsonValue::Object(out)
}

pub fn layout(row: &JsonValue) -> Option<String> {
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
    let z = row.get("z").and_then(|s| s.as_str())?;
    Some(format!("{z}{}", json_scalar_str(v)))
}

fn takeover_estimate(
    save: &Save,
    reg: u32,
    row: &JsonValue,
    static_data: &StaticData,
) -> Option<f64> {
    if premises_status(save, reg, row) != "rival" {
        return None;
    }
    let takeover = static_data.item_prices.get("takeover")?;
    let btype = row.get("t").and_then(|v| v.as_str())?;
    let types = takeover.get("types")?.as_array()?;
    if !types.iter().any(|t| t.as_str() == Some(btype)) {
        return None;
    }
    let lay = layout(row)?;
    let interior = save.prop_str(reg, "Layout").filter(|s| !s.is_empty())?;
    let bname = save.prop_str(reg, "businessTypeName")?;
    let key = format!("{bname}|{lay}|{}", interior.to_lowercase());
    let furniture_val = takeover.get("layouts")?.get(&key)?;
    if !furniture_val.is_number() {
        return None;
    }
    let furniture = furniture_val.as_f64()?;
    if !furniture.is_finite() || furniture < 0.0 {
        return None;
    }
    let raw_incomes = save.prop_items(reg, "dailyIncomes");
    if raw_incomes.is_empty() {
        return None;
    }
    let mut income_vals = Vec::with_capacity(raw_incomes.len());
    for iv in &raw_incomes {
        if !is_numeric_val(*iv) {
            return None;
        }
        let f = save.value_as_f64(*iv)?;
        if !f.is_finite() {
            return None;
        }
        income_vals.push(f);
    }
    let sum_incomes = py_fsum(income_vals);
    let gv = save.root_obj("gameVariables")?;
    let days_val = save.prop_deref(gv, "daysPerYear")?;
    if !is_numeric_val(days_val) {
        return None;
    }
    let days = save.value_as_f64(days_val)?;
    if !days.is_finite() || days <= 0.0 {
        return None;
    }
    let avg = try_f32(sum_incomes / (raw_incomes.len() as f64))?;
    let d32 = try_f32(days)?;
    let annual = try_f32(avg * d32)?;
    let earnings = try_f32(annual * 3.0)?;
    let value = try_f32(earnings.max(0.0) + furniture)?;
    Some(py_round(value, 2))
}

fn building_marketing_rules(row: &JsonValue) -> Option<JsonValue> {
    let mr = row.get("marketingRules").filter(|v| json_truthy(v))?;
    let mut out = Map::new();
    for k in ["reachMultiplier", "strength"] {
        out.insert(k.to_string(), mr.get(k).cloned().unwrap_or(JsonValue::Null));
    }
    Some(JsonValue::Object(out))
}

pub fn premises(
    save: &Save,
    names: &Names,
    static_data: &StaticData,
    market: &JsonValue,
    estate: Option<&JsonValue>,
    mod_rules: &ModRules,
) -> JsonValue {
    let mult = estate
        .and_then(|e| e.get("mult"))
        .and_then(|m| m.get("value"))
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0);
    let per_year = estate
        .and_then(|e| e.get("perYear"))
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| days_per_year(save, save.root_obj("gameVariables")));
    let rent_paid_map = rent_paid(save);
    let table = &mod_rules.buildings;
    let occupancy = mod_rules.occupancy();
    let mut ee_leases: HashSet<(String, i64)> = HashSet::new();
    if let Some(occ) = occupancy
        && let Some(keys) = occ
            .get("rent")
            .and_then(|r| r.get("leaseKeys"))
            .and_then(|v| v.as_array())
    {
        for item in keys {
            if let Some(arr) = item.as_array()
                && arr.len() == 2
                && let (Some(st), Some(num)) = (arr[0].as_str(), arr[1].as_i64())
            {
                ee_leases.insert((st.to_string(), num));
            }
        }
    }
    let mut ee_deposits: HashMap<(String, i64), Vec<JsonValue>> = HashMap::new();
    if occupancy.is_some() {
        for tx in save.root_items("Transactions") {
            if tx.tag == TAG_OBJ
                && save.prop_str(tx.payload, "transactionType") == Some(DEPOSIT_TRANSACTION)
                && let Some(addr) = save
                    .get_prop_by_name(tx.payload, "address")
                    .and_then(|v| save.address(v))
            {
                ee_deposits
                    .entry(addr)
                    .or_default()
                    .push(prop_abs_or_zero_json(save, tx.payload, "amount"));
            }
        }
    }
    let caps = door_caps(names);
    let rivals = rival_numbers(save);
    let mut bought: HashSet<(String, i64)> = HashSet::new();
    for e in save.root_items("realEstate") {
        if e.tag == TAG_OBJ
            && let Some(addr) = save
                .get_prop_by_name(e.payload, "address")
                .and_then(|v| save.address(v))
        {
            bought.insert(addr);
        }
    }

    let hart_active = mod_rules.report("hart").is_some();
    let hart_blocks_rent = if hart_active {
        let status = mod_rules.module_status("hart", "rent");
        let eff_false = status == "ready"
            && mod_rules
                .data("hart", "rent")
                .and_then(|d| d.get("state"))
                .and_then(|s| s.get("effective"))
                == Some(&JsonValue::Bool(false));
        status != "disabled" && !eff_false
    } else {
        false
    };

    let mut buildings: Vec<JsonValue> = Vec::new();
    let mut deviations: Vec<f64> = Vec::new();
    for reg_val in save.root_items("BuildingRegistrations") {
        if reg_val.tag != TAG_OBJ {
            continue;
        }
        let reg = reg_val.payload;
        let Some(addr) = address_of(save, reg) else {
            continue;
        };
        let Some(row) = table.get(&addr) else {
            continue;
        };
        let has_new_lease = row.get("newLease").is_some();
        let quote = if has_new_lease {
            facts::lease_quote(row)
        } else {
            None
        };
        let mut rent_f64: Option<f64>;
        let mut rent_json: JsonValue;
        let mut deposit_json: JsonValue;
        if has_new_lease {
            if let Some(q) = quote {
                let rc = q.get("rentCents").and_then(|v| v.as_f64()).unwrap_or(0.0) / 100.0;
                let dc = q
                    .get("depositCents")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
                    / 100.0;
                rent_f64 = Some(rc);
                rent_json = jf_raw(rc);
                deposit_json = jf_raw(dc);
            } else {
                rent_f64 = None;
                rent_json = JsonValue::Null;
                deposit_json = JsonValue::Null;
            }
        } else {
            let r = rent_estimate(row, None, false);
            let d = deposit_estimate(row, r, None, false);
            rent_f64 = r.map(|v| v as f64);
            rent_json = r.map(ji).unwrap_or(JsonValue::Null);
            deposit_json = d.map(ji).unwrap_or(JsonValue::Null);
        }
        let b_owned_flag = save
            .prop_bool(reg, "BuildingOwnedByPlayer")
            .unwrap_or(false);
        let is_owned = bought.contains(&addr) || b_owned_flag;
        if let Some(occ) = occupancy {
            let r = rent_estimate(row, Some(occ), is_owned);
            let d = deposit_estimate(row, r, Some(occ), is_owned);
            rent_f64 = r.map(|v| v as f64);
            rent_json = r.map(ji).unwrap_or(JsonValue::Null);
            deposit_json = d.map(ji).unwrap_or(JsonValue::Null);
        }
        if !has_new_lease && hart_blocks_rent {
            rent_f64 = None;
            rent_json = JsonValue::Null;
            deposit_json = JsonValue::Null;
        }

        let status = premises_status(save, reg, row);
        let kind = save
            .prop_str(reg, "businessTypeName")
            .filter(|s| !s.is_empty());
        let occupant = match kind {
            Some(k) if k != EMPTY_TYPE => {
                let mut om = Map::new();
                om.insert(
                    "name".to_string(),
                    js(save.prop_str(reg, "BusinessName").unwrap_or("")),
                );
                om.insert("type".to_string(), js(names.label(Some(k), "")));
                om.insert("typeSlug".to_string(), js(k));
                JsonValue::Object(om)
            }
            _ => JsonValue::Null,
        };
        let landlord = save
            .prop_str(reg, "buildingOwnerRivalId")
            .filter(|s| !s.is_empty());
        let owner = if bought.contains(&addr) {
            "you"
        } else if landlord.is_some() {
            "rival"
        } else {
            "city"
        };
        let cap_val = if let Some(lc) = row.get("layoutCapacity") {
            lc.clone()
        } else {
            size_cap(row, &caps).map(ji).unwrap_or(JsonValue::Null)
        };

        let mut b = Map::new();
        b.insert("key".to_string(), js(site_key(Some(&addr))));
        b.insert(
            "address".to_string(),
            js(format!("{} {}", addr.1, names.street(Some(&addr.0)))),
        );
        b.insert(
            "hood".to_string(),
            hood_key(Some(row)).map(js).unwrap_or(JsonValue::Null),
        );
        b.insert(
            "type".to_string(),
            row.get("t").cloned().unwrap_or(JsonValue::Null),
        );
        b.insert(
            "size".to_string(),
            row.get("z").cloned().unwrap_or(JsonValue::Null),
        );
        b.insert(
            "layout".to_string(),
            layout(row).map(js).unwrap_or(JsonValue::Null),
        );
        if let Some(lk) = row.get("layoutKnown") {
            b.insert("layoutKnown".to_string(), lk.clone());
        }
        b.insert(
            "m2".to_string(),
            row.get("m").cloned().unwrap_or(JsonValue::Null),
        );
        if let Some(fs) = row.get("factsSource") {
            b.insert("factsSource".to_string(), fs.clone());
        }
        if row.get("factsUnavailable").is_some_and(json_truthy) {
            b.insert("factsUnavailable".to_string(), jb(true));
        }
        if row.get("marketingUnavailable").is_some_and(json_truthy) {
            b.insert("marketingUnavailable".to_string(), jb(true));
        }
        if let Some(mr) = building_marketing_rules(row) {
            b.insert("marketingRules".to_string(), mr);
        }
        b.insert(
            "traffic".to_string(),
            row.get("x").cloned().unwrap_or(JsonValue::Null),
        );
        b.insert("cap".to_string(), cap_val);
        b.insert("rent".to_string(), rent_json);
        b.insert("deposit".to_string(), deposit_json);
        if occupancy.is_some() {
            let rented_by_player = save.prop_bool(reg, "RentedByPlayer").unwrap_or(false);
            let paid_rent_json = if rented_by_player {
                save.prop_deref(reg, "RentPerDay")
                    .map(|v| save.value_to_json(v))
                    .unwrap_or(JsonValue::Null)
            } else {
                JsonValue::Null
            };
            let deposits_arr = if !is_owned {
                ee_deposits.get(&addr).cloned().unwrap_or_default()
            } else {
                Vec::new()
            };
            let mut ee = Map::new();
            ee.insert(
                "vanillaRent".to_string(),
                if rent_f64.is_some() {
                    rent_estimate(row, None, false)
                        .map(ji)
                        .unwrap_or(JsonValue::Null)
                } else {
                    JsonValue::Null
                },
            );
            ee.insert("multiplier".to_string(), jf_raw(mods::ee_multiplier(row)));
            ee.insert("owned".to_string(), jb(is_owned));
            ee.insert("checkLease".to_string(), jb(ee_leases.contains(&addr)));
            ee.insert("deposits".to_string(), JsonValue::Array(deposits_arr));
            ee.insert("paidRent".to_string(), paid_rent_json);
            b.insert("ee".to_string(), JsonValue::Object(ee));
        }
        if has_new_lease {
            let basis = quote
                .and_then(|q| q.get("basis"))
                .and_then(|v| v.as_str())
                .unwrap_or("unavailable");
            b.insert("leaseBasis".to_string(), js(basis));
        }
        if let Some(sdc) = row.get("signedDepositCents").and_then(|v| v.as_f64()) {
            b.insert("signedDeposit".to_string(), jf_raw(sdc / 100.0));
        }
        b.insert(
            "takeoverPrice".to_string(),
            takeover_estimate(save, reg, row, static_data)
                .map(jf_raw)
                .unwrap_or(JsonValue::Null),
        );
        b.insert("status".to_string(), js(status));
        b.insert("occupant".to_string(), occupant);
        b.insert("owner".to_string(), js(owner));
        b.insert(
            "ownerRival".to_string(),
            if owner == "rival" {
                landlord
                    .and_then(|id| rivals.get(id))
                    .copied()
                    .map(ji)
                    .unwrap_or(JsonValue::Null)
            } else {
                JsonValue::Null
            },
        );
        b.insert(
            "occupantRival".to_string(),
            save.prop_str(reg, "businessOwnerRivalId")
                .and_then(|id| rivals.get(id))
                .copied()
                .map(ji)
                .unwrap_or(JsonValue::Null),
        );
        buildings.push(JsonValue::Object(b));

        let paid = save.prop_f64(reg, "RentPerDay").unwrap_or(0.0);
        if save.prop_bool(reg, "RentedByPlayer").unwrap_or(false)
            && let Some(rf) = rent_f64
            && rf != 0.0
            && paid > 0.0
            && (occupancy.is_none() || ee_leases.contains(&addr))
        {
            deviations.push((rf - paid).abs() / paid);
        }
    }
    buildings.sort_by(|a, b| {
        a.get("key")
            .and_then(|v| v.as_str())
            .cmp(&b.get("key").and_then(|v| v.as_str()))
    });

    let mut for_sale: Vec<JsonValue> = Vec::new();
    for entry_val in save.root_items("buildingsForSale") {
        if entry_val.tag != TAG_OBJ {
            continue;
        }
        let entry = entry_val.payload;
        let Some(addr) = save
            .get_prop_by_name(entry, "address")
            .and_then(|v| save.address(v))
        else {
            continue;
        };
        let Some(row) = table.get(&addr) else {
            continue;
        };
        let raw_price = save.prop_f64(entry, "buildingPrice").unwrap_or(0.0);
        let q = row.get("q").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let payback = if is_villa(row) || q == 0.0 {
            None
        } else {
            estate_payback(
                Some(raw_price),
                listing_income(row, mult),
                rent_paid_map.get(&addr).copied().unwrap_or(0.0),
                property_tax_day(row, q, per_year),
            )
        };
        let mut s = Map::new();
        s.insert("key".to_string(), js(site_key(Some(&addr))));
        s.insert(
            "address".to_string(),
            js(format!("{} {}", addr.1, names.street(Some(&addr.0)))),
        );
        s.insert(
            "hood".to_string(),
            hood_key(Some(row)).map(js).unwrap_or(JsonValue::Null),
        );
        s.insert(
            "type".to_string(),
            row.get("t").cloned().unwrap_or(JsonValue::Null),
        );
        s.insert(
            "size".to_string(),
            row.get("z").cloned().unwrap_or(JsonValue::Null),
        );
        s.insert(
            "layout".to_string(),
            layout(row).map(js).unwrap_or(JsonValue::Null),
        );
        if let Some(lk) = row.get("layoutKnown") {
            s.insert("layoutKnown".to_string(), lk.clone());
        }
        s.insert(
            "m2".to_string(),
            row.get("m").cloned().unwrap_or(JsonValue::Null),
        );
        if let Some(fs) = row.get("factsSource") {
            s.insert("factsSource".to_string(), fs.clone());
        }
        if row.get("factsUnavailable").is_some_and(json_truthy) {
            s.insert("factsUnavailable".to_string(), jb(true));
        }
        if row.get("marketingUnavailable").is_some_and(json_truthy) {
            s.insert("marketingUnavailable".to_string(), jb(true));
        }
        if let Some(mr) = building_marketing_rules(row) {
            s.insert("marketingRules".to_string(), mr);
        }
        s.insert("price".to_string(), ji(py_round_int(raw_price)));
        s.insert(
            "payback".to_string(),
            payback.map(ji).unwrap_or(JsonValue::Null),
        );
        for_sale.push(JsonValue::Object(s));
    }
    for_sale.sort_by(|a, b| {
        a.get("key")
            .and_then(|v| v.as_str())
            .cmp(&b.get("key").and_then(|v| v.as_str()))
    });

    let mut rival_names_map = Map::new();
    for (num, name) in rival_names_ordered(save, &rivals) {
        rival_names_map.insert(num.to_string(), js(name));
    }

    let mut rates_map = Map::new();
    for (key, label) in HOOD_LABELS {
        if let Some(rate) = rent_rate(label) {
            rates_map.insert(key.to_string(), jf_raw(rate));
        }
    }

    let worst_dev = if deviations.is_empty() {
        ji(0)
    } else {
        let m = deviations.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        jf_raw(py_round(m, 4))
    };
    let mut check_map = Map::new();
    check_map.insert("leases".to_string(), ji(deviations.len() as i64));
    check_map.insert("worst".to_string(), worst_dev);

    let mut deposit_factors = Map::new();
    deposit_factors.insert("lease".to_string(), jf_raw(62.84));
    deposit_factors.insert("warehouse".to_string(), jf_raw(93.61));
    let mut deposit_map = Map::new();
    deposit_map.insert("factors".to_string(), JsonValue::Object(deposit_factors));
    deposit_map.insert("check".to_string(), deposit_check(save, mod_rules));

    let mut rent_map = Map::new();
    if let Some(occ) = occupancy {
        rent_map.insert("economyExpansion".to_string(), occ.clone());
    }
    rent_map.insert("constant".to_string(), ji(30));
    rent_map.insert("rates".to_string(), JsonValue::Object(rates_map));
    rent_map.insert("officeFactor".to_string(), jf_raw(RENT_OFFICE_FACTOR));
    rent_map.insert("check".to_string(), JsonValue::Object(check_map));
    rent_map.insert("deposit".to_string(), JsonValue::Object(deposit_map));

    let mut caps_map = Map::new();
    for kind in ["retail", "office", "cinema", "theater"] {
        if let Some(sizes) = caps.get(kind) {
            let mut sm = Map::new();
            for (k, &v) in sizes {
                sm.insert(k.clone(), ji(v));
            }
            caps_map.insert(kind.to_string(), JsonValue::Object(sm));
        }
    }
    for (kind, sizes) in &caps {
        if !caps_map.contains_key(kind) {
            let mut sm = Map::new();
            for (k, &v) in sizes {
                sm.insert(k.clone(), ji(v));
            }
            caps_map.insert(kind.clone(), JsonValue::Object(sm));
        }
    }

    let mut out = Map::new();
    out.insert("buildings".to_string(), JsonValue::Array(buildings));
    out.insert("rivals".to_string(), ji(rivals.len() as i64));
    out.insert("rivalNames".to_string(), JsonValue::Object(rival_names_map));
    out.insert("forSale".to_string(), JsonValue::Array(for_sale));
    out.insert("demand".to_string(), premises_demand(market));
    out.insert("rent".to_string(), JsonValue::Object(rent_map));
    out.insert("caps".to_string(), JsonValue::Object(caps_map));
    JsonValue::Object(out)
}

fn estate_market(row: &JsonValue) -> Option<f64> {
    let t = row.get("t").and_then(|v| v.as_str())?;
    let kind = real_estate_type(t)?;
    if kind == 0.0 {
        return None;
    }
    let h = row.get("h").and_then(|v| v.as_str())?;
    let hood = real_estate_hood(h)?;
    let traffic = row.get("x").and_then(|v| v.as_f64())?;
    let mut price = f32_val(f32_val(REAL_ESTATE_BASE) * f32_val(kind));
    price = f32_val(price * f32_val(hood));
    if t == "residential" {
        let adj = (traffic - 30.0).min(0.0);
        return Some(f32_val(price - f32_val(price * adj / 100.0)));
    }
    Some(f32_val(price * (f32_val(1.3) - (100.0 - traffic) / 100.0)))
}

fn market_rent(row: &JsonValue) -> Option<f64> {
    let price = estate_market(row)?;
    if price == 0.0 {
        None
    } else {
        Some(f32_val(price * f32_val(REAL_ESTATE_RENT)))
    }
}

fn below_market(price: f64, m_rent: f64) -> bool {
    f32_val(price) < m_rent
}

fn best_price(m_rent: f64) -> f64 {
    let mut cents = (m_rent * 100.0).floor() as i64 + 1;
    while cents > 0 && !below_market((cents as f64) / 100.0, m_rent) {
        cents -= 1;
    }
    (cents as f64) / 100.0
}

fn property_tax_day(row: &JsonValue, sqm: f64, per_year: i64) -> f64 {
    let kind = row
        .get("t")
        .and_then(|v| v.as_str())
        .and_then(real_estate_type)
        .unwrap_or(0.0);
    let hood = row
        .get("h")
        .and_then(|v| v.as_str())
        .and_then(real_estate_hood)
        .unwrap_or(0.0);
    let denom = if per_year != 0 {
        per_year
    } else {
        DAYS_PER_YEAR
    };
    sqm * kind * hood * PROPERTY_TAX_PER_SQM / (denom as f64)
}

fn is_villa(row: &JsonValue) -> bool {
    row.get("h").and_then(|v| v.as_str()) == Some("thehamptons")
        && row.get("z").and_then(|v| v.as_str()) == Some(VILLA_SIZE)
}

fn fill_days(occupancy: f64, ceiling: i64) -> i64 {
    if occupancy >= ceiling as f64 {
        return 0;
    }
    5 * py_round_int(((ceiling as f64) - occupancy) / FILL_STEP / 5.0)
}

fn listing_income(row: &JsonValue, mult: f64) -> f64 {
    let Some(rent) = market_rent(row) else {
        return 0.0;
    };
    let q = row.get("q").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if is_villa(row) || rent == 0.0 || q == 0.0 {
        return 0.0;
    }
    best_price(rent) * q * mult
}

fn estate_payback(price: Option<f64>, income: f64, saves: f64, tax: f64) -> Option<i64> {
    let p = price?;
    let net = income + saves - tax;
    if p != 0.0 && net > 0.0 {
        Some(py_round_int(p / net))
    } else {
        None
    }
}

struct OwnedEntry<'a> {
    entry: u32,
    addr: (String, i64),
    row: &'a JsonValue,
    sqm_f64: f64,
    sqm_json: JsonValue,
    occ: i64,
    ceiling: i64,
}

fn rent_multiplier(
    save: &Save,
    owned: &[OwnedEntry<'_>],
    last: Option<&HashMap<(String, i64), f64>>,
    mod_rules: &ModRules,
) -> (f64, JsonValue) {
    let mut ratios: Vec<f64> = Vec::new();
    for item in owned {
        let paid = last.and_then(|m| m.get(&item.addr)).copied();
        let price = save.prop_f64(item.entry, "pricePerSqm").unwrap_or(0.0);
        let formula = price * item.sqm_f64 * (item.occ as f64) / 100.0;
        if let Some(p) = paid
            && p != 0.0
            && formula > 0.0
        {
            ratios.push(p / formula);
        }
    }
    if !ratios.is_empty() {
        ratios.sort_by(|a, b| a.total_cmp(b));
        let mid = ratios.len() / 2;
        let value = if ratios.len() % 2 == 1 {
            ratios[mid]
        } else {
            (ratios[mid - 1] + ratios[mid]) / 2.0
        };
        let rounded = py_round(value, 3);
        let mut m = Map::new();
        m.insert("value".to_string(), jf_raw(rounded));
        m.insert("source".to_string(), js("measured"));
        m.insert("buildings".to_string(), ji(ratios.len() as i64));
        return (rounded, JsonValue::Object(m));
    }
    if mod_rules
        .detect()
        .get("economyExpansion")
        .is_some_and(json_truthy)
    {
        let value = mods::ECONOMY_RENT_FACTOR as f64;
        let mut m = Map::new();
        m.insert("value".to_string(), jf_raw(value));
        m.insert("source".to_string(), js("mod"));
        m.insert("buildings".to_string(), ji(0));
        return (value, JsonValue::Object(m));
    }
    let mut m = Map::new();
    m.insert("value".to_string(), jf_raw(1.0));
    m.insert("source".to_string(), js("game"));
    m.insert("buildings".to_string(), ji(0));
    (1.0, JsonValue::Object(m))
}

pub fn estate_owned(save: &Save, names: &Names, mod_rules: &ModRules) -> Option<JsonValue> {
    let table = &mod_rules.buildings;
    let per_year = days_per_year(save, save.root_obj("gameVariables"));
    let mut rented: HashSet<(String, i64)> = HashSet::new();
    for r in save.root_items("BuildingRegistrations") {
        if r.tag == TAG_OBJ
            && save.prop_bool(r.payload, "RentedByPlayer").unwrap_or(false)
            && let Some(addr) = address_of(save, r.payload)
        {
            rented.insert(addr);
        }
    }

    let mut summaries: Vec<u32> = save
        .root_items("financialSummaries")
        .into_iter()
        .filter(|v| v.tag == TAG_OBJ)
        .map(|v| v.payload)
        .collect();
    summaries.sort_by_key(|&s| save.prop_i64(s, "dayNumber").unwrap_or(0));

    type DayPayments = (Option<i64>, HashMap<(String, i64), f64>);
    let mut paid_by_day: Vec<DayPayments> = Vec::new();
    for summary in summaries {
        let mut day_paid: HashMap<(String, i64), f64> = HashMap::new();
        for st in save.prop_items(summary, "realEstateStatements") {
            if st.tag == TAG_OBJ
                && let Some(addr) = save
                    .get_prop_by_name(st.payload, "Address")
                    .and_then(|v| save.address(v))
            {
                let amt = save.prop_f64(st.payload, "Amount").unwrap_or(0.0);
                *day_paid.entry(addr).or_insert(0.0) += amt;
            }
        }
        paid_by_day.push((save.prop_i64(summary, "dayNumber"), day_paid));
    }

    let mut owned: Vec<OwnedEntry<'_>> = Vec::new();
    let mut villas = 0i64;
    for entry_val in save.root_items("realEstate") {
        if entry_val.tag != TAG_OBJ {
            continue;
        }
        let entry = entry_val.payload;
        let Some(addr) = save
            .get_prop_by_name(entry, "address")
            .and_then(|v| save.address(v))
        else {
            continue;
        };
        let Some(row) = table.get(&addr) else {
            continue;
        };
        if is_villa(row) {
            villas += 1;
            continue;
        }
        let (sqm_f64, sqm_json) = {
            let (f, is_float, i) = prop_num_or_zero(save, entry, "totalSqm");
            if is_float {
                (f, jf_raw(f))
            } else if i != 0 {
                (i as f64, ji(i))
            } else if let Some(qv) = row.get("q").filter(|v| json_truthy(v)) {
                (qv.as_f64().unwrap_or(0.0), qv.clone())
            } else {
                (0.0, ji(0))
            }
        };
        let unit = row.get("m").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let ceiling = 100
            - if rented.contains(&addr) && sqm_f64 != 0.0 {
                py_round_int(unit / sqm_f64)
            } else {
                0
            };
        let occ = py_round_int(save.prop_f64(entry, "occupancy").unwrap_or(0.0)).min(ceiling);
        owned.push(OwnedEntry {
            entry,
            addr,
            row,
            sqm_f64,
            sqm_json,
            occ,
            ceiling,
        });
    }

    let last = paid_by_day.last().map(|(_, m)| m);
    let (k, mult_json) = rent_multiplier(save, &owned, last, mod_rules);

    let mut rows: Vec<(bool, bool, f64, String, JsonValue)> = Vec::new();
    for item in &owned {
        let (price, price_json) = prop_round_or_zero_json(save, item.entry, "pricePerSqm", 2);
        let days = save
            .prop_i64(item.entry, "daysUntilUpdatingPricePerSqm")
            .unwrap_or(0);
        let (pending_f64, pending_json) = if days > 0 {
            if let Some(pv) = save.prop_deref(item.entry, "pendingPricePerSqm") {
                match pv.tag {
                    TAG_I32 | TAG_I64 => {
                        let i = save.value_as_i64(pv).unwrap_or(0);
                        (Some(i as f64), ji(i))
                    }
                    TAG_F32 | TAG_F64 => {
                        let f = save.value_as_f64(pv).unwrap_or(0.0);
                        (Some(f), jf_raw(py_round(f, 2)))
                    }
                    _ => (None, JsonValue::Null),
                }
            } else {
                (None, JsonValue::Null)
            }
        } else {
            (None, JsonValue::Null)
        };
        let (_, pending_raw_json) =
            prop_round_or_zero_json(save, item.entry, "pendingPricePerSqm", 2);
        let holds = pending_f64.unwrap_or(price);
        let market = market_rent(item.row)?;
        let best = best_price(market);
        let now = price * item.sqm_f64 * (item.occ as f64) / 100.0 * k;
        let at_holds = holds * item.sqm_f64 * (item.occ as f64) / 100.0 * k;
        let full = best * item.sqm_f64 * (item.ceiling as f64) / 100.0 * k;
        let over = !below_market(holds, market);
        let gain = if over {
            full - at_holds
        } else {
            (best - holds) * item.sqm_f64 * (item.ceiling as f64) / 100.0 * k
        };
        let tax = property_tax_day(item.row, item.sqm_f64, per_year);
        let paid = save
            .prop_deref(item.entry, "purchasePrice")
            .filter(|v| is_numeric_val(*v))
            .and_then(|v| save.value_as_f64(v));
        let risk = over && item.occ >= item.ceiling;
        let flag = risk || (gain >= GAIN_FLOOR && gain >= GAIN_SHARE * now);

        let mut hist: Vec<JsonValue> = Vec::with_capacity(paid_by_day.len());
        for (_, day_paid) in &paid_by_day {
            let mut val = JsonValue::Null;
            if let Some(&amount) = day_paid.get(&item.addr)
                && price > 0.0
                && item.sqm_f64 != 0.0
            {
                let denom = price * item.sqm_f64 * k;
                if denom == 0.0 {
                    return None;
                }
                let share = amount / denom * 100.0;
                let rounded = py_round_int(share);
                if (share - (rounded as f64)).abs() < 0.01 && (0..=100).contains(&rounded) {
                    val = ji(rounded);
                }
            }
            hist.push(val);
        }

        let key = site_key(Some(&item.addr));
        let gain_money = money(gain);
        let mut r = Map::new();
        r.insert("key".to_string(), js(key.clone()));
        r.insert(
            "address".to_string(),
            js(names.addr(Some((&item.addr.0, item.addr.1)))),
        );
        r.insert(
            "hood".to_string(),
            hood_key(Some(item.row)).map(js).unwrap_or(JsonValue::Null),
        );
        r.insert(
            "type".to_string(),
            item.row.get("t").cloned().unwrap_or(JsonValue::Null),
        );
        r.insert(
            "size".to_string(),
            item.row.get("z").cloned().unwrap_or(JsonValue::Null),
        );
        r.insert("sqm".to_string(), item.sqm_json.clone());
        r.insert("occ".to_string(), ji(item.occ));
        r.insert("max".to_string(), ji(item.ceiling));
        r.insert("price".to_string(), price_json);
        r.insert("pending".to_string(), pending_json);
        r.insert("pendingRaw".to_string(), pending_raw_json);
        r.insert("under".to_string(), jb(!over));
        r.insert(
            "days".to_string(),
            ji(if pending_f64.is_some() { days } else { 0 }),
        );
        r.insert("market".to_string(), jf_raw(py_round(market, 4)));
        r.insert("best".to_string(), jf_raw(best));
        r.insert("now".to_string(), py_money_json(now));
        r.insert("full".to_string(), py_money_json(full));
        r.insert("gain".to_string(), py_money_json(gain));
        r.insert(
            "payback".to_string(),
            estate_payback(paid, full, 0.0, tax)
                .map(ji)
                .unwrap_or(JsonValue::Null),
        );
        r.insert(
            "paid".to_string(),
            paid.map(py_money_json).unwrap_or(JsonValue::Null),
        );
        r.insert(
            "bought".to_string(),
            save.prop_deref(item.entry, "purchaseDay")
                .map(|v| save.value_to_json(v))
                .unwrap_or(JsonValue::Null),
        );
        r.insert("tax".to_string(), py_money_json(tax));
        r.insert(
            "fill".to_string(),
            ji(fill_days(item.occ as f64, item.ceiling)),
        );
        r.insert("rented".to_string(), jb(rented.contains(&item.addr)));
        r.insert("flag".to_string(), jb(flag));
        r.insert("risk".to_string(), jb(risk));
        r.insert("hist".to_string(), JsonValue::Array(hist));
        rows.push((flag, risk, gain_money, key, JsonValue::Object(r)));
    }
    rows.sort_by(|a, b| {
        (!a.0)
            .cmp(&(!b.0))
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| (-a.2).total_cmp(&(-b.2)))
            .then_with(|| a.3.cmp(&b.3))
    });

    let hist_from = paid_by_day
        .first()
        .and_then(|(d, _)| *d)
        .map(ji)
        .unwrap_or(JsonValue::Null);

    let mut out = Map::new();
    out.insert(
        "rows".to_string(),
        JsonValue::Array(rows.into_iter().map(|x| x.4).collect()),
    );
    out.insert("villas".to_string(), ji(villas));
    out.insert("mult".to_string(), mult_json);
    out.insert("perYear".to_string(), ji(per_year));
    out.insert("histFrom".to_string(), hist_from);
    Some(JsonValue::Object(out))
}

pub fn tax_period(save: &Save, mod_rules: &ModRules) -> JsonValue {
    let gv = save.root_obj("gameVariables");
    let mut per_year = days_per_year(save, gv);
    if per_year < 1 {
        per_year = DAYS_PER_YEAR;
    }
    let mut day = save.root_i64("Day").unwrap_or(0);
    if day < 0 {
        day = 0;
    }
    let tax_day = day
        .div_euclid(per_year)
        .saturating_add(1)
        .saturating_mul(per_year);
    let start = tax_day.saturating_sub(per_year).saturating_add(1);

    let mut sales = 0.0f64;
    let mut held: HashSet<i64> = HashSet::new();
    let mut trading: HashSet<i64> = HashSet::new();
    for summary in save.root_items("financialSummaries") {
        if summary.tag != TAG_OBJ {
            continue;
        }
        let Some(number) = save.prop_i64(summary.payload, "dayNumber") else {
            continue;
        };
        if !(start..=tax_day).contains(&number) {
            continue;
        }
        held.insert(number);
        let statements = save.prop_items(summary.payload, "businessIncomeStatements");
        if !statements.is_empty() {
            trading.insert(number);
        }
        for st in statements {
            if st.tag == TAG_OBJ {
                sales += save.prop_f64(st.payload, "TotalSales").unwrap_or(0.0);
            }
        }
    }

    let (w_f, w_is_float, w_i) = if save.root != crate::save::arena::NONE_U32 {
        prop_num_or_zero(save, save.root, "CurrentTaxPeriodGamblingWinnings")
    } else {
        (0.0, false, 0)
    };
    let (l_f, l_is_float, l_i) = if save.root != crate::save::arena::NONE_U32 {
        prop_num_or_zero(save, save.root, "CurrentTaxPeriodGamblingLosses")
    } else {
        (0.0, false, 0)
    };
    let gambling_is_float = w_is_float || l_is_float;
    let gambling_diff = if gambling_is_float {
        w_f - l_f
    } else {
        (w_i - l_i) as f64
    };
    let gambling_json = if gambling_is_float {
        if gambling_diff >= 0.0 {
            jf_raw(gambling_diff)
        } else {
            ji(0)
        }
    } else {
        ji((w_i - l_i).max(0))
    };

    let food_days = &mod_rules.street_food_days_val;
    let mut food_today = 0.0f64;
    let mut food_rent_cents = 0i64;
    for entry in food_days {
        let Some(eday) = entry.get("day").and_then(|v| v.as_i64()) else {
            continue;
        };
        if (start..=tax_day).contains(&eday) {
            let rev = entry
                .get("revenueCents")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
                / 100.0;
            sales += rev;
            if eday == day {
                food_today += rev;
            }
            if eday < day {
                held.insert(eday);
                trading.insert(eday);
            }
            if let Some(vehicles) = entry.get("byVehicle").and_then(|v| v.as_array()) {
                for v in vehicles {
                    food_rent_cents += v
                        .get("commissaryRentCents")
                        .and_then(|x| x.as_i64())
                        .unwrap_or(0);
                }
            }
        }
    }
    let mut food_rent = (food_rent_cents as f64) / 100.0;

    let mut recurring = 0.0f64;
    let mut once = 0.0f64;
    let mut unclassified_mod_deductions: BTreeSet<String> = BTreeSet::new();
    let has_rlo = mod_rules.report("rlo").is_some();

    for row in save.root_items("currentTaxPeriodDeductibleExpenses") {
        let (amount, label) = if row.tag == TAG_OBJ {
            (
                save.prop_f64(row.payload, "amount").unwrap_or(0.0).abs(),
                save.prop_str(row.payload, "key"),
            )
        } else {
            (0.0, None)
        };
        let semantic = label.and_then(|l| mod_rules.deduction(l));
        if label.is_some_and(|l| mod_rules.is_commissary_expense(l)) {
            let rent = amount.min(food_rent);
            recurring += rent;
            once += amount - rent;
            food_rent -= rent;
        } else if semantic.as_deref() == Some("recurring")
            || (semantic.is_none() && recurring_deduction(label))
        {
            recurring += amount;
        } else {
            once += amount;
            let label_str = label.unwrap_or("");
            if has_rlo
                && amount != 0.0
                && (semantic.as_deref() == Some("unknown")
                    || (semantic.is_none()
                        && !TAX_ONCE_KEYS.iter().any(|p| label_str.starts_with(p))))
            {
                unclassified_mod_deductions.insert(label_str.to_string());
            }
        }
    }

    let fresh = day < start;
    let midnights = day - start + 1;
    let (sales_end, deduct_end) = if fresh {
        (sales, recurring + once)
    } else {
        let days = if let Some(&min_trading) = trading.iter().min() {
            held.iter().filter(|&&n| n >= min_trading).count() as i64
        } else {
            0
        };
        let finished_sales = sales - food_today;
        let se = finished_sales
            + if days != 0 {
                finished_sales / (days as f64) * ((tax_day - day) as f64)
            } else {
                0.0
            };
        let de = once + recurring * (per_year as f64) / (midnights as f64);
        (se, de)
    };

    let rate_json = match gv {
        Some(g) => {
            let (rf, r_is_float, ri) = prop_num_or_zero(save, g, "taxPercentage");
            if r_is_float { jf_raw(rf) } else { ji(ri) }
        }
        None => ji(0),
    };

    let mut result = Map::new();
    result.insert("day".to_string(), ji(day));
    result.insert("taxDay".to_string(), ji(tax_day));
    result.insert("start".to_string(), ji(start));
    result.insert("left".to_string(), ji(tax_day - day));
    result.insert("perYear".to_string(), ji(per_year));
    result.insert("rate".to_string(), rate_json);
    result.insert("sales".to_string(), jf_raw(sales));
    result.insert("salesEnd".to_string(), jf_raw(sales_end));
    result.insert("gambling".to_string(), gambling_json);
    result.insert("deductions".to_string(), jf_raw(recurring + once));
    result.insert("deductionsEnd".to_string(), jf_raw(deduct_end));
    result.insert("fresh".to_string(), jb(fresh));

    if let Some(ref sf) = mod_rules.street_food_val
        && sf.status != "ready"
    {
        result.insert("unavailable".to_string(), js("streetFood"));
    }

    if has_rlo {
        let outside = mod_rules.data("rlo", "outsideStatements");
        let mut reasons: Vec<JsonValue> = Vec::new();
        if !unclassified_mod_deductions.is_empty() {
            reasons.push(js("unclassified-mod-deductions"));
        }
        if outside.is_none() && mod_rules.module_status("rlo", "outsideStatements") != "disabled" {
            reasons.push(js("mod-tax-observations-unavailable"));
        } else if let Some(out_val) = outside
            && let Some(te) = out_val
                .get("taxEffectsOutsideNativeForecast")
                .filter(|v| json_truthy(v))
        {
            result.insert("taxEffects".to_string(), te.clone());
            reasons.push(js("mod-tax-effects-outside-native-forecast"));
        }
        if !reasons.is_empty() {
            result.insert(
                "projectionIncomplete".to_string(),
                JsonValue::Array(reasons),
            );
        }
        if !unclassified_mod_deductions.is_empty() {
            result.insert(
                "unclassifiedDeductions".to_string(),
                JsonValue::Array(unclassified_mod_deductions.into_iter().map(js).collect()),
            );
        }
    }

    JsonValue::Object(result)
}

fn tax_pick(items: &[(String, i64)], target: i64, slack: i64) -> (Vec<String>, i64) {
    if target <= 0 || items.is_empty() || slack >= target {
        return (Vec::new(), 0);
    }
    let mut ordered: Vec<(&str, i64)> = items
        .iter()
        .filter(|(_, price)| *price <= target)
        .map(|(k, p)| (k.as_str(), *p))
        .collect();
    ordered.sort_by(|a, b| (-a.1).cmp(&(-b.1)).then_with(|| a.0.cmp(b.0)));
    let n = ordered.len();
    if n == 0 {
        return (Vec::new(), 0);
    }
    let prices: Vec<i64> = ordered.iter().map(|(_, p)| *p).collect();
    let mut suffix = vec![0i64; n + 1];
    for i in (0..n).rev() {
        suffix[i] = suffix[i + 1] + prices[i];
    }

    if suffix[0] <= target {
        let threshold = suffix[0] - slack;
        let mut total = 0i64;
        let mut keys = Vec::new();
        for &(key, price) in &ordered {
            if total >= threshold {
                break;
            }
            keys.push(key.to_string());
            total += price;
        }
        return (keys, total);
    }

    let mut nodes: Vec<(usize, Option<usize>)> = Vec::new();
    let mut totals = vec![-1i64; n + 1];
    let mut paths: Vec<Option<usize>> = vec![None; n + 1];
    totals[0] = 0;
    totals[1] = prices[0];
    let p0 = nodes.len();
    nodes.push((0, None));
    paths[1] = Some(p0);
    let mut best = prices[0];

    let mut left = 0usize;
    let mut right = n - 1;
    while left < right {
        let total = prices[left] + prices[right];
        if total > target {
            left += 1;
        } else {
            if total > totals[2] {
                totals[2] = total;
                let a = nodes.len();
                nodes.push((left, None));
                let b = nodes.len();
                nodes.push((right, Some(a)));
                paths[2] = Some(b);
                if total > best {
                    best = total;
                }
            }
            right -= 1;
        }
    }

    let mut total = 0i64;
    let mut count = 0usize;
    let mut path: Option<usize> = None;
    for (i, &price) in prices.iter().enumerate() {
        if total + price <= target {
            total += price;
            count += 1;
            let idx = nodes.len();
            nodes.push((i, path));
            path = Some(idx);
            if total > totals[count] {
                totals[count] = total;
                paths[count] = path;
                if total > best {
                    best = total;
                }
            }
        }
    }

    let mut stack: Vec<(usize, i64, usize, Option<usize>)> = vec![(0, 0, 0, None)];
    let mut remaining = if n <= 16 {
        (1usize << (n + 1)).min(TAX_PICK_NODES * 4)
    } else {
        TAX_PICK_NODES
    };
    while let Some((i, cur_total, cur_count, cur_path)) = stack.pop() {
        if remaining == 0 {
            break;
        }
        remaining -= 1;
        if i == n || cur_total + suffix[i] < best - slack {
            continue;
        }
        stack.push((i + 1, cur_total, cur_count, cur_path));
        let added = cur_total + prices[i];
        if added <= target {
            let next_count = cur_count + 1;
            let next_node = nodes.len();
            nodes.push((i, cur_path));
            let next_path = Some(next_node);
            if added > totals[next_count] {
                totals[next_count] = added;
                paths[next_count] = next_path;
                if added > best {
                    best = added;
                }
            }
            stack.push((i + 1, added, next_count, next_path));
        }
    }

    let threshold = best - slack;
    let chosen_count = totals.iter().position(|&t| t >= threshold).unwrap_or(0);
    let mut indices = Vec::new();
    let mut cur = paths[chosen_count];
    while let Some(node_idx) = cur {
        let (item_idx, prev) = nodes[node_idx];
        indices.push(item_idx);
        cur = prev;
    }
    indices.sort_unstable();
    let keys = indices
        .into_iter()
        .map(|i| ordered[i].0.to_string())
        .collect();
    (keys, totals[chosen_count])
}

fn tax_shelter(save: &Save, period: &JsonValue, candidates: &[(String, i64)]) -> JsonValue {
    let cash = save.root_f64("Money").unwrap_or(0.0);
    let sales = period.get("sales").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let sales_end = period
        .get("salesEnd")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let gambling = period
        .get("gambling")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let deductions = period
        .get("deductions")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let deductions_end = period
        .get("deductionsEnd")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let fresh = period
        .get("fresh")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let unavailable = period.get("unavailable").is_some_and(json_truthy);
    let incomplete = period.get("projectionIncomplete").is_some_and(json_truthy);

    let base_now = (sales + gambling - deductions).max(0.0);
    let base = (sales_end + gambling - deductions_end).max(0.0);
    let assessed =
        !unavailable && !incomplete && !fresh && (sales_end + gambling) >= TAX_THRESHOLD as f64;
    let target = if assessed {
        cash.min(base).max(0.0) as i64
    } else {
        0
    };
    let (pick, spend) = if target != 0 {
        tax_pick(
            candidates,
            target,
            ((target as f64) * TAX_PICK_SLACK) as i64,
        )
    } else {
        (Vec::new(), 0)
    };
    let rate_val = period.get("rate").cloned().unwrap_or_else(|| ji(0));
    let rate_f64 = rate_val.as_f64().unwrap_or(0.0);

    let mut result = Map::new();
    result.insert("rate".to_string(), rate_val);
    result.insert(
        "taxDay".to_string(),
        period.get("taxDay").cloned().unwrap_or_else(|| ji(0)),
    );
    result.insert(
        "left".to_string(),
        period.get("left").cloned().unwrap_or_else(|| ji(0)),
    );
    result.insert(
        "perYear".to_string(),
        period.get("perYear").cloned().unwrap_or_else(|| ji(0)),
    );
    result.insert("cash".to_string(), py_money_json(cash));
    result.insert("sales".to_string(), py_money_json(sales));
    result.insert("salesEnd".to_string(), py_money_json(sales_end));
    result.insert("gambling".to_string(), py_money_json(gambling));
    result.insert("deductions".to_string(), py_money_json(deductions));
    result.insert("deductionsEnd".to_string(), py_money_json(deductions_end));
    result.insert("base".to_string(), py_money_json(base_now));
    result.insert("baseEnd".to_string(), py_money_json(base));
    result.insert("threshold".to_string(), ji(TAX_THRESHOLD));
    result.insert("assessed".to_string(), jb(assessed));
    result.insert("target".to_string(), ji(target));
    result.insert(
        "bound".to_string(),
        js(if cash <= base { "cash" } else { "base" }),
    );
    result.insert(
        "pick".to_string(),
        JsonValue::Array(pick.into_iter().map(js).collect()),
    );
    result.insert("spend".to_string(), ji(spend));
    result.insert(
        "saves".to_string(),
        py_money_json((spend as f64) * rate_f64 / 100.0),
    );
    result.insert("after".to_string(), py_money_json(cash - (spend as f64)));

    if unavailable && let Some(u) = period.get("unavailable") {
        result.insert("unavailable".to_string(), u.clone());
    }
    for field in [
        "projectionIncomplete",
        "taxEffects",
        "unclassifiedDeductions",
    ] {
        if let Some(v) = period.get(field) {
            result.insert(field.to_string(), v.clone());
        }
    }
    JsonValue::Object(result)
}

pub fn rent_paid(save: &Save) -> HashMap<(String, i64), f64> {
    let mut rent = HashMap::new();
    for reg in save.root_items("BuildingRegistrations") {
        if reg.tag == TAG_OBJ
            && save
                .prop_bool(reg.payload, "RentedByPlayer")
                .unwrap_or(false)
            && let Some(r) = save.prop_f64(reg.payload, "RentPerDay")
            && r > 0.0
            && let Some(addr) = address_of(save, reg.payload)
        {
            rent.insert(addr, r);
        }
    }
    rent
}

fn estate_buy(
    save: &Save,
    names: &Names,
    estate: &JsonValue,
    mod_rules: &ModRules,
) -> Vec<JsonValue> {
    let table = &mod_rules.buildings;
    let k = estate
        .get("mult")
        .and_then(|m| m.get("value"))
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0);
    let per_year = estate
        .get("perYear")
        .and_then(|v| v.as_i64())
        .unwrap_or(DAYS_PER_YEAR);
    let mut own: HashSet<(String, i64)> = HashSet::new();
    for e in save.root_items("realEstate") {
        if e.tag == TAG_OBJ
            && let Some(addr) = save
                .get_prop_by_name(e.payload, "address")
                .and_then(|v| save.address(v))
        {
            own.insert(addr);
        }
    }
    let rent = rent_paid(save);
    let mut listed: HashMap<(String, i64), f64> = HashMap::new();
    for entry in save.root_items("buildingsForSale") {
        if entry.tag == TAG_OBJ
            && let Some(addr) = save
                .get_prop_by_name(entry.payload, "address")
                .and_then(|v| save.address(v))
            && !own.contains(&addr)
        {
            let price = save.prop_f64(entry.payload, "buildingPrice").unwrap_or(0.0);
            listed.insert(addr, price);
        }
    }

    let mut addr_set: HashSet<(String, i64)> = listed.keys().cloned().collect();
    for addr in rent.keys() {
        if !own.contains(addr) {
            addr_set.insert(addr.clone());
        }
    }
    let mut addrs: Vec<(String, i64)> = addr_set.into_iter().collect();
    addrs.sort_by_key(py_addr_tuple_str);

    let mut rows = Vec::new();
    for addr in addrs {
        let Some(row) = table.get(&addr) else {
            continue;
        };
        let Some(price_sqm) = estate_market(row) else {
            continue;
        };
        let q_val = match row.get("q").filter(|v| json_truthy(v)) {
            Some(v) => v,
            None => continue,
        };
        let sqm = q_val.as_f64().unwrap_or(0.0);
        if price_sqm == 0.0 || sqm == 0.0 {
            continue;
        }
        let villa = is_villa(row);
        let is_listed = listed.contains_key(&addr);
        let price = if let Some(&lp) = listed.get(&addr) {
            lp
        } else {
            sqm * price_sqm * UNLISTED_OFFER
        };
        let income = listing_income(row, k);
        let saves = rent.get(&addr).copied().unwrap_or(0.0);
        let tax = property_tax_day(row, sqm, per_year);
        let btype = row.get("t").and_then(|v| v.as_str()).unwrap_or("");
        let deductible = TAX_DEDUCTIBLE_TYPES.contains(&btype) && !villa;

        let mut r = Map::new();
        r.insert("key".to_string(), js(site_key(Some(&addr))));
        r.insert(
            "address".to_string(),
            js(names.addr(Some((&addr.0, addr.1)))),
        );
        r.insert(
            "hood".to_string(),
            hood_key(Some(row)).map(js).unwrap_or(JsonValue::Null),
        );
        r.insert(
            "type".to_string(),
            row.get("t").cloned().unwrap_or(JsonValue::Null),
        );
        r.insert(
            "size".to_string(),
            row.get("z").cloned().unwrap_or(JsonValue::Null),
        );
        r.insert("sqm".to_string(), q_val.clone());
        r.insert("price".to_string(), ji(py_round_int(price)));
        r.insert("listed".to_string(), jb(is_listed));
        r.insert("income".to_string(), py_money_json(income));
        r.insert("saves".to_string(), py_money_json(saves));
        r.insert("tax".to_string(), py_money_json(tax));
        r.insert(
            "payback".to_string(),
            if villa {
                JsonValue::Null
            } else {
                estate_payback(Some(price), income, saves, tax)
                    .map(ji)
                    .unwrap_or(JsonValue::Null)
            },
        );
        r.insert("deductible".to_string(), jb(deductible));
        r.insert("villa".to_string(), jb(villa));
        rows.push(JsonValue::Object(r));
    }
    rows
}

pub fn tax_eve(tax: Option<&JsonValue>) -> bool {
    let Some(t) = tax.filter(|v| json_truthy(v)) else {
        return false;
    };
    let left = t.get("left").and_then(|v| v.as_i64()).unwrap_or(0);
    let spend = t.get("spend").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if left != 1 || spend <= 0.0 {
        return false;
    }
    let saves = t.get("saves").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let cash = t.get("cash").and_then(|v| v.as_f64()).unwrap_or(0.0);
    saves >= (TAX_EVE_SHARE * cash.max(0.0)).min(TAX_EVE_FLOOR)
}

pub fn estate_counts(estate: &JsonValue) -> JsonValue {
    let empty = Vec::new();
    let rows = estate
        .get("rows")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let flagged: Vec<&JsonValue> = rows
        .iter()
        .filter(|r| r.get("flag").is_some_and(json_truthy))
        .collect();
    let gain_sum = py_fsum(
        flagged
            .iter()
            .map(|r| r.get("gain").and_then(|v| v.as_f64()).unwrap_or(0.0)),
    );
    let mut out = Map::new();
    out.insert("owned".to_string(), ji(rows.len() as i64));
    out.insert("flagged".to_string(), ji(flagged.len() as i64));
    out.insert("gain".to_string(), py_money_json(gain_sum));
    out.insert("taxEve".to_string(), jb(tax_eve(estate.get("tax"))));
    JsonValue::Object(out)
}

pub fn estate_notes(estate: Option<&JsonValue>) -> Vec<JsonValue> {
    let Some(est) = estate.filter(|v| json_truthy(v)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let empty = Vec::new();
    let rows = est.get("rows").and_then(|v| v.as_array()).unwrap_or(&empty);
    let mut flagged: Vec<&JsonValue> = rows
        .iter()
        .filter(|r| r.get("flag").is_some_and(json_truthy))
        .collect();
    if !flagged.is_empty() {
        let gain = py_fsum(
            flagged
                .iter()
                .map(|r| r.get("gain").and_then(|v| v.as_f64()).unwrap_or(0.0)),
        );
        flagged.sort_by(|a, b| {
            let ga = a.get("gain").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let gb = b.get("gain").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let ka = a.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let kb = b.get("key").and_then(|v| v.as_str()).unwrap_or("");
            (-ga).total_cmp(&(-gb)).then_with(|| ka.cmp(kb))
        });
        let n_flagged = flagged.len() as i64;
        let text = if gain > 0.0 {
            msg_p(
                "f.rentprice",
                "{n} building priced off its best rent \u{00b7} +{w:$}/day",
                "{n} buildings priced off their best rent \u{00b7} +{w:$}/day",
                vec![("n", MsgVal::Int(n_flagged)), ("w", MsgVal::Float(gain))],
            )
        } else {
            msg_p(
                "f.rentprice.risk",
                "{n} building priced off its best rent \u{00b7} {w:$}/day",
                "{n} buildings priced off their best rent \u{00b7} {w:$}/day",
                vec![("n", MsgVal::Int(n_flagged)), ("w", MsgVal::Float(gain))],
            )
        };
        let now_sum = py_fsum(
            rows.iter()
                .map(|r| r.get("now").and_then(|v| v.as_f64()).unwrap_or(0.0)),
        );
        let full_sum = py_fsum(
            rows.iter()
                .map(|r| r.get("full").and_then(|v| v.as_f64()).unwrap_or(0.0)),
        );
        let top: Vec<JsonValue> = flagged
            .into_iter()
            .take(3)
            .map(|r| {
                let price = match r.get("pending") {
                    Some(p) if !p.is_null() => p.clone(),
                    _ => r.get("price").cloned().unwrap_or(JsonValue::Null),
                };
                let mut tm = Map::new();
                tm.insert(
                    "key".to_string(),
                    r.get("key").cloned().unwrap_or(JsonValue::Null),
                );
                tm.insert(
                    "address".to_string(),
                    r.get("address").cloned().unwrap_or(JsonValue::Null),
                );
                tm.insert(
                    "hood".to_string(),
                    r.get("hood").cloned().unwrap_or(JsonValue::Null),
                );
                tm.insert("price".to_string(), price);
                tm.insert(
                    "best".to_string(),
                    r.get("best").cloned().unwrap_or(JsonValue::Null),
                );
                tm.insert(
                    "gain".to_string(),
                    r.get("gain").cloned().unwrap_or(JsonValue::Null),
                );
                JsonValue::Object(tm)
            })
            .collect();
        let mut ev = Map::new();
        ev.insert("now".to_string(), py_money_json(now_sum));
        ev.insert("full".to_string(), py_money_json(full_sum));
        ev.insert("n".to_string(), ji(n_flagged));
        ev.insert("top".to_string(), JsonValue::Array(top));
        out.push(estate_finding(
            "info",
            msg_s("f.site.estate", "Real estate", vec![]),
            "rentprice",
            text,
            Some(gain),
            false,
            Some(JsonValue::Object(ev)),
        ));
    }

    let tax = est.get("tax");
    if tax_eve(tax)
        && let Some(t) = tax
    {
        let n = t
            .get("pick")
            .and_then(|v| v.as_array())
            .map(|a| a.len() as i64)
            .unwrap_or(0);
        let spend = t.get("spend").and_then(|v| v.as_i64()).unwrap_or(0);
        let saves = t.get("saves").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let cash = t.get("cash").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let after = t.get("after").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let text = msg_p(
            "f.taxeve",
            "Tax day tomorrow: buy {n} building for {spend:$}, tax \u{2212}{saves:$}. Cash {cash:$}, {after:$} left after",
            "Tax day tomorrow: buy {n} buildings for {spend:$}, tax \u{2212}{saves:$}. Cash {cash:$}, {after:$} left after",
            vec![
                ("n", MsgVal::Int(n)),
                ("spend", MsgVal::Int(spend)),
                ("saves", MsgVal::Float(saves)),
                ("cash", MsgVal::Float(cash)),
                ("after", MsgVal::Float(after)),
            ],
        );
        let mut ev = Map::new();
        ev.insert(
            "bound".to_string(),
            t.get("bound").cloned().unwrap_or(JsonValue::Null),
        );
        ev.insert(
            "day".to_string(),
            t.get("taxDay").cloned().unwrap_or(JsonValue::Null),
        );
        out.push(estate_finding(
            "warn",
            msg_s("f.site.buy", "Buy a building", vec![]),
            "taxeve",
            text,
            None,
            true,
            Some(JsonValue::Object(ev)),
        ));
    }
    out
}

pub fn real_estate(
    save: &Save,
    names: &Names,
    estate: &mut JsonValue,
    mod_rules: &ModRules,
) -> JsonValue {
    let buy = match estate.get("buy") {
        Some(v) if !v.is_null() => v.clone(),
        _ => {
            let built = JsonValue::Array(estate_buy(save, names, estate, mod_rules));
            if let Some(obj) = estate.as_object_mut() {
                obj.insert("buy".to_string(), built.clone());
            }
            built
        }
    };
    let tax = match estate.get("tax") {
        Some(v) if !v.is_null() => v.clone(),
        _ => {
            let mut candidates: Vec<(String, i64)> = Vec::new();
            if let Some(arr) = buy.as_array() {
                for b in arr {
                    if b.get("listed").is_some_and(json_truthy)
                        && b.get("deductible").is_some_and(json_truthy)
                        && let (Some(k), Some(p)) = (
                            b.get("key").and_then(|v| v.as_str()),
                            b.get("price").and_then(|v| v.as_i64()),
                        )
                    {
                        candidates.push((k.to_string(), p));
                    }
                }
            }
            let period = tax_period(save, mod_rules);
            let built = tax_shelter(save, &period, &candidates);
            if let Some(obj) = estate.as_object_mut() {
                obj.insert("tax".to_string(), built.clone());
            }
            built
        }
    };

    let mut out = Map::new();
    out.insert(
        "owned".to_string(),
        estate
            .get("rows")
            .cloned()
            .unwrap_or_else(|| JsonValue::Array(Vec::new())),
    );
    out.insert(
        "villas".to_string(),
        estate.get("villas").cloned().unwrap_or_else(|| ji(0)),
    );
    out.insert(
        "mult".to_string(),
        estate.get("mult").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert(
        "histFrom".to_string(),
        estate.get("histFrom").cloned().unwrap_or(JsonValue::Null),
    );
    out.insert("buy".to_string(), buy);
    out.insert("tax".to_string(), tax);
    JsonValue::Object(out)
}

fn rival_building_type<'a>(
    save: &Save,
    reg: u32,
    table: &'a BTreeMap<(String, i64), JsonValue>,
) -> Option<&'a str> {
    if let Some(addr) = address_of(save, reg)
        && let Some(row) = table.get(&addr)
    {
        return row.get("t").and_then(|v| v.as_str());
    }
    let kind = save.prop_str(reg, "businessTypeName")?;
    if is_office_type(kind) {
        return Some("office");
    }
    if let Some(venue) = is_venue_type(kind) {
        return Some(venue);
    }
    if is_retail_type(kind) {
        Some("retail")
    } else {
        None
    }
}

fn rival_weekly_incomes(
    save: &Save,
    table: &BTreeMap<(String, i64), JsonValue>,
) -> HashMap<String, f64> {
    let mut owned: HashMap<String, Vec<(&str, Option<Value>)>> = HashMap::new();
    for reg_val in save.root_items("BuildingRegistrations") {
        if reg_val.tag != TAG_OBJ {
            continue;
        }
        let reg = reg_val.payload;
        let Some(rival) = save
            .prop_str(reg, "businessOwnerRivalId")
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if save.prop_bool(reg, "RentedByPlayer").unwrap_or(false) {
            continue;
        }
        let Some(kind) = rival_building_type(save, reg, table) else {
            continue;
        };
        if RIVAL_BUILDING_TYPES.contains(&kind) {
            let incomes = save
                .prop_deref(reg, "dailyIncomes")
                .filter(|v| v.tag != TAG_NULL);
            owned
                .entry(rival.to_string())
                .or_default()
                .push((kind, incomes));
        }
    }

    let mut weekly = HashMap::new();
    for state in save.root_items("rivalStates") {
        if state.tag != TAG_OBJ {
            continue;
        }
        let Some(rival) = save
            .prop_str(state.payload, "rivalId")
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let sites = owned.get(rival);
        if let Some(list) = sites
            && list
                .iter()
                .any(|(kind, incomes)| RIVAL_NULL_TYPES.contains(kind) && incomes.is_none())
        {
            weekly.insert(rival.to_string(), 0.0);
            continue;
        }
        let mut site_sums = Vec::new();
        if let Some(list) = sites {
            for (_, incomes_opt) in list {
                let s = if let Some(inc_val) = incomes_opt {
                    let items = save.items(*inc_val);
                    let start = items.len().saturating_sub(RIVAL_WINDOW as usize);
                    py_fsum(
                        items[start..]
                            .iter()
                            .map(|v| save.value_as_f64(*v).unwrap_or(0.0)),
                    )
                } else {
                    0.0
                };
                site_sums.push(s);
            }
        }
        weekly.insert(rival.to_string(), py_fsum(site_sums));
    }
    weekly
}

fn player_weekly_income(profits: &HashMap<i64, f64>, day: i64) -> f64 {
    py_fsum((1..=RIVAL_WINDOW).map(|back| profits.get(&(day - back)).copied().unwrap_or(0.0)))
}

fn trusted_rival_history(save: &Save, state: u32) -> (HashMap<i64, f64>, bool) {
    let mut entries: Vec<(i64, f64)> = Vec::new();
    for entry in save.prop_items(state, "weeklyIncomeHistory") {
        if entry.tag != TAG_OBJ {
            continue;
        }
        let Some(d_val) = save.prop_deref(entry.payload, "m_Item1") else {
            continue;
        };
        let Some(v_val) = save.prop_deref(entry.payload, "m_Item2") else {
            continue;
        };
        if matches!(d_val.tag, TAG_I32 | TAG_I64)
            && is_numeric_val(v_val)
            && let (Some(d), Some(v)) = (save.value_as_i64(d_val), save.value_as_f64(v_val))
        {
            entries.push((d, v));
        }
    }
    let mut filled = 0usize;
    while filled + 1 < entries.len() && entries[filled + 1].0 < entries[filled].0 {
        filled += 1;
    }
    let mut trusted = HashMap::new();
    if filled > 0 {
        if let Some(&(d, v)) = entries.first() {
            trusted.insert(d, v);
        }
        for &(d, v) in &entries[filled + 1..] {
            trusted.insert(d, v);
        }
    } else {
        for &(d, v) in &entries {
            trusted.insert(d, v);
        }
    }
    (trusted, filled > 0)
}

struct Standing {
    rank: i64,
    tied: i64,
    first: bool,
    you: f64,
    top: f64,
    gap: f64,
    best: Option<String>,
}

fn rival_standing(
    you: f64,
    rivals: &HashMap<String, f64>,
    numbers: &HashMap<String, i64>,
) -> Standing {
    let mut above = 0i64;
    let mut tied = 0i64;
    let mut best: Option<(&String, f64, i64)> = None;
    for (r, &v) in rivals {
        if v - you >= RIVALRY_TIE {
            above += 1;
        }
        if (v - you).abs() < RIVALRY_TIE {
            tied += 1;
        }
        let num = numbers.get(r).copied().unwrap_or(0);
        let better = match best {
            None => true,
            Some((br, bv, bnum)) => (-v)
                .total_cmp(&(-bv))
                .then_with(|| num.cmp(&bnum))
                .then_with(|| r.cmp(br))
                .is_lt(),
        };
        if better {
            best = Some((r, v, num));
        }
    }
    let (best_id, top) = match best {
        Some((r, v, _)) => (Some(r.clone()), v),
        None => (None, 0.0),
    };
    Standing {
        rank: 1 + above,
        tied,
        first: above == 0 && tied == 0,
        you: money(you),
        top: money(top),
        gap: money(you - top),
        best: best_id,
    }
}

fn rivalry_record(standing: &Standing, source: &str) -> JsonValue {
    let mut m = Map::new();
    m.insert("rank".to_string(), ji(standing.rank));
    m.insert("tied".to_string(), ji(standing.tied));
    m.insert("first".to_string(), jb(standing.first));
    m.insert("gap".to_string(), py_money_json(standing.gap));
    m.insert("src".to_string(), js(source));
    JsonValue::Object(m)
}

fn rivalry_backfill(
    save: &Save,
    profits: &HashMap<i64, f64>,
    day: i64,
    numbers: &HashMap<String, i64>,
) -> Vec<(i64, Standing)> {
    type RivalHistoryEntry = (String, (HashMap<i64, f64>, bool));
    let mut rivals_seen: Vec<RivalHistoryEntry> = Vec::new();
    for state in save.root_items("rivalStates") {
        if state.tag == TAG_OBJ
            && let Some(rid) = save
                .prop_str(state.payload, "rivalId")
                .filter(|s| !s.is_empty())
        {
            rivals_seen.push((rid.to_string(), trusted_rival_history(save, state.payload)));
        }
    }
    let mut out = Vec::new();
    let start_past = 2.max(day - RIVAL_WINDOW + 1);
    for past in start_past..day {
        let mut rivals: HashMap<String, f64> = HashMap::new();
        let mut known = true;
        for (rival, (trusted, filled)) in &rivals_seen {
            if let Some(&val) = trusted.get(&past) {
                rivals.insert(rival.clone(), val);
            } else if *filled || trusted.keys().min().is_some_and(|&m| m < past) {
                known = false;
                break;
            }
        }
        if known && !rivals.is_empty() {
            out.push((
                past,
                rival_standing(player_weekly_income(profits, past), &rivals, numbers),
            ));
        }
    }
    out
}

pub fn rivalry(
    save: &Save,
    summaries: &[u32],
    history: &mut History,
    character: &str,
    day: i64,
    mod_rules: &ModRules,
) -> JsonValue {
    let weekly = rival_weekly_incomes(save, &mod_rules.buildings);
    if weekly.is_empty() {
        return JsonValue::Null;
    }
    let numbers = rival_numbers(save);
    let mut profits: HashMap<i64, f64> = HashMap::new();
    for &s in summaries {
        if let Some(dn) = save.prop_i64(s, "dayNumber") {
            profits.insert(dn, save.prop_f64(s, "totalProfit").unwrap_or(0.0));
        }
    }
    let today = rival_standing(player_weekly_income(&profits, day), &weekly, &numbers);
    let earlier: Vec<(i64, JsonValue)> = rivalry_backfill(save, &profits, day, &numbers)
        .into_iter()
        .map(|(d, s)| (d, rivalry_record(&s, "save")))
        .collect();
    let history_rows = history.rivalry(character, day, rivalry_record(&today, "live"), &earlier);
    let mut record: HashMap<i64, JsonValue> = HashMap::new();
    for row in history_rows {
        if let Some(d) = row.get("day").and_then(|v| v.as_i64()) {
            record.insert(d, row);
        }
    }

    let mut streak = 0i64;
    let mut at_least = false;
    loop {
        match record.get(&(day - streak)) {
            None => {
                at_least = streak > 0 && day - streak >= 2;
                break;
            }
            Some(rec) => {
                if !rec.get("first").is_some_and(json_truthy) {
                    break;
                }
                streak += 1;
            }
        }
    }

    let number = today.best.as_deref().and_then(|b| numbers.get(b)).copied();
    let names_map = rival_names(save, &numbers);
    let mut rival_obj = Map::new();
    rival_obj.insert(
        "number".to_string(),
        number.map(ji).unwrap_or(JsonValue::Null),
    );
    rival_obj.insert(
        "name".to_string(),
        number
            .and_then(|n| names_map.get(&n))
            .map(js)
            .unwrap_or(JsonValue::Null),
    );

    let strip_start = 1.max(day - RIVALRY_STRIP + 1);
    let mut days = Vec::new();
    for d in strip_start..=day {
        let mut dm = Map::new();
        dm.insert("day".to_string(), ji(d));
        if let Some(rec) = record.get(&d) {
            for k in ["rank", "tied", "first", "gap"] {
                if let Some(v) = rec.get(k) {
                    dm.insert(k.to_string(), v.clone());
                }
            }
        }
        days.push(JsonValue::Object(dm));
    }

    let mut out = Map::new();
    out.insert("rank".to_string(), ji(today.rank));
    out.insert("tied".to_string(), ji(today.tied));
    out.insert("first".to_string(), jb(today.first));
    out.insert("you".to_string(), py_money_json(today.you));
    out.insert("top".to_string(), py_money_json(today.top));
    out.insert("gap".to_string(), py_money_json(today.gap));
    out.insert("of".to_string(), ji((weekly.len() as i64) + 1));
    out.insert("rival".to_string(), JsonValue::Object(rival_obj));
    out.insert("streak".to_string(), ji(streak));
    out.insert("streakAtLeast".to_string(), jb(at_least));
    out.insert("days".to_string(), JsonValue::Array(days));
    JsonValue::Object(out)
}

fn rival_intel_layout<'a>(
    save: &Save,
    reg: u32,
    building: &JsonValue,
    rules: &'a JsonValue,
) -> Option<&'a JsonValue> {
    let size = building
        .get("z")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())?;
    let version = building.get("v").filter(|v| !v.is_null())?;
    let reg_layout = save.prop_str(reg, "Layout").filter(|s| !s.is_empty())?;
    let btype = save.prop_str(reg, "businessTypeName").unwrap_or("");
    let key = format!(
        "{btype}|ba:buildingsize_{}|{}|{}",
        size.to_lowercase(),
        json_scalar_str(version),
        reg_layout.to_lowercase()
    );
    rules.get("layouts")?.get(&key)
}

fn rival_intel_costs(
    save: &Save,
    reg: u32,
    building: &JsonValue,
    layout_val: &JsonValue,
    rules: &JsonValue,
    store_rules: &JsonValue,
) -> Option<(f64, f64)> {
    let btype = building.get("t").and_then(|v| v.as_str()).unwrap_or("");
    let rent_factor = rules
        .get("buildings")
        .and_then(|b| b.get(btype))
        .and_then(|r| r.get("rent"))
        .and_then(|v| v.as_f64())?;
    let z_lower = building
        .get("z")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    let sqm = rules
        .get("sizes")
        .and_then(|s| s.get(format!("ba:buildingsize_{z_lower}")))
        .and_then(|v| v.as_f64())?;
    let per_sqm = market_rent(building)?;
    let rent = f32_val(sqm * per_sqm * f32_val(rent_factor)).ceil();

    let mut hours = 0.0f64;
    for day_val in save.prop_items(reg, "scheduleDays") {
        if day_val.tag == TAG_OBJ && save.prop_bool(day_val.payload, "isOpen").unwrap_or(false) {
            for slot in save.prop_items(day_val.payload, "openingHourSlots") {
                if slot.tag == TAG_OBJ {
                    let end = save.prop_f64(slot.payload, "endingHour").unwrap_or(0.0);
                    let start = save.prop_f64(slot.payload, "startingHour").unwrap_or(0.0);
                    hours += end - start;
                }
            }
        }
    }

    let mut employees: Vec<(Option<String>, Option<f64>)> = Vec::new();
    for emp in save.prop_items(reg, "aiEmployees") {
        if emp.tag == TAG_OBJ {
            employees.push((
                save.prop_str(emp.payload, "primarySkillName")
                    .map(str::to_string),
                save.prop_f64(emp.payload, "primarySkillValue"),
            ));
        } else {
            employees.push((None, None));
        }
    }
    let has_sk = layout_val
        .get("sk")
        .and_then(|v| v.as_array())
        .is_some_and(|a| !a.is_empty());
    if employees.is_empty() && hours != 0.0 && has_sk {
        return None;
    }
    for person in save.prop_items(reg, "poachedEmployees") {
        if person.tag != TAG_OBJ {
            return None;
        }
        let character = save.prop_obj(person.payload, "characterData");
        let skills = character
            .map(|c| save.prop_items(c, "skills"))
            .unwrap_or_default();
        let first = skills.first()?;
        if first.tag == TAG_OBJ {
            employees.push((
                save.prop_str(first.payload, "name").map(str::to_string),
                save.prop_f64(first.payload, "value"),
            ));
        } else {
            employees.push((None, None));
        }
    }

    let variables = save.root_obj("gameVariables");
    let multiplier = f32_val(
        variables
            .and_then(|gv| save.prop_f64(gv, "employeeHourlySalaryMultiplier"))
            .unwrap_or(1.0),
    );
    let skills_table = store_rules.get("skills");
    let mut wages: HashMap<String, Vec<f64>> = HashMap::new();
    for (skill_opt, value_opt) in employees {
        let skill = skill_opt?;
        let base = skills_table?.get(&skill)?.as_f64()?;
        let value = value_opt?;
        if value < 0.0 {
            return None;
        }
        let boost = f32_val(f32_val(f32_val(value).powf(f32_val(1.05))) / 100.0 + 1.0);
        wages
            .entry(skill)
            .or_default()
            .push(f32_val(f32_val(base) * boost * multiplier));
    }

    let mut average: HashMap<String, f64> = HashMap::new();
    for (skill, values) in wages {
        let mut total = 0.0f64;
        for value in &values {
            total = f32_val(total + *value);
        }
        average.insert(skill, f32_val(total / (values.len() as f64)));
    }
    let mut weekly = 0.0f64;
    if let Some(sk_arr) = layout_val.get("sk").and_then(|v| v.as_array()) {
        for sk_v in sk_arr {
            let avg = sk_v
                .as_str()
                .and_then(|s| average.get(s))
                .copied()
                .unwrap_or(0.0);
            weekly = f32_val(weekly + avg * hours);
        }
    }
    Some((rent, weekly))
}

fn rival_intel_available(
    save: &Save,
    reg: u32,
    item: &str,
    hood: &str,
    day: i64,
    rules: &JsonValue,
) -> Option<f64> {
    let mut special: HashSet<&str> = HashSet::new();
    for s in save.root_items("specialRivalStates") {
        if s.tag == TAG_OBJ
            && let Some(rid) = save
                .prop_str(s.payload, "rivalId")
                .filter(|x| !x.is_empty())
        {
            special.insert(rid);
        }
    }
    if let Some(owner) = save.prop_str(reg, "buildingOwnerRivalId")
        && (special.contains(owner) || special_rival_name(owner).is_some())
    {
        return Some(1.0);
    }
    let events: Vec<u32> = save
        .root_items("marketEvents")
        .into_iter()
        .filter(|e| e.tag == TAG_OBJ)
        .map(|e| e.payload)
        .filter(|&e| {
            save.prop_str(e, "itemName") == Some(item)
                && matches!(save.prop_i64(e, "type"), Some(3 | 4))
        })
        .collect();
    if events.is_empty() {
        return Some(1.0);
    }
    let bname = save.prop_str(reg, "BusinessName")?;
    let source = rules.get("sources")?.get(bname)?.as_i64()?;
    let mut days = 0i64;
    for event in events {
        let where_hood = save.prop_str(event, "neighbourhood").unwrap_or("");
        if (source == 1 && !where_hood.is_empty()) || (source == 0 && where_hood != hood) {
            continue;
        }
        let start = save.prop_i64(event, "startDay").unwrap_or(0);
        let ev_type = save.prop_i64(event, "type").unwrap_or(0);
        let delay = if ev_type == 4 {
            1
        } else {
            rules.get("shortageDelay")?.as_i64()?
        };
        let first = start + delay;
        let mut last = start + save.prop_i64(event, "durationInDays").unwrap_or(0) - 1;
        if save.prop_bool(event, "stopped").unwrap_or(false) {
            last = last.min(save.prop_i64(event, "dayStopped").unwrap_or(0));
        }
        if day - 6 <= last {
            days += last + 1 - (day - 6).max(first);
            if day < last {
                days = (days - (last - day)).max(0);
            }
        }
    }
    Some(1.0 - (days as f64) / 7.0)
}

struct ShareItem {
    item: String,
    rev_weight: f64,
    margin_weight: f64,
    fields: Map<String, JsonValue>,
}

fn rival_intel_shares(mut products: Vec<ShareItem>) -> Vec<JsonValue> {
    let revenue = py_fsum(products.iter().map(|p| p.rev_weight));
    let margin = py_fsum(products.iter().map(|p| p.margin_weight));
    products.sort_by(|a, b| {
        (-a.rev_weight)
            .total_cmp(&(-b.rev_weight))
            .then_with(|| a.item.cmp(&b.item))
    });
    products
        .into_iter()
        .map(|mut p| {
            let rev_share = if revenue != 0.0 {
                100.0 * p.rev_weight / revenue
            } else {
                0.0
            };
            let margin_share = if margin != 0.0 {
                100.0 * p.margin_weight / margin
            } else {
                0.0
            };
            p.fields
                .insert("revenueShare".to_string(), jf_raw(rev_share));
            p.fields
                .insert("marginShare".to_string(), jf_raw(margin_share));
            JsonValue::Object(p.fields)
        })
        .collect()
}

fn display_reg_address(save: &Save, reg: u32) -> String {
    let empty_names = Names::default();
    if let Some((street, num)) = address_of(save, reg) {
        return empty_names.addr(Some((&street, num)));
    }
    let street = save.prop_str(reg, "StreetName");
    let num_val = save
        .prop_deref(reg, "StreetNumber")
        .map(|v| save.value_to_json(v))
        .unwrap_or(JsonValue::Null);
    empty_names.addr_json(street, &num_val)
}

#[allow(clippy::too_many_arguments)]
fn rival_intel_site(
    save: &Save,
    reg: u32,
    building: &JsonValue,
    day: i64,
    defended: &HashSet<String>,
    demand: &HashMap<(String, String), f64>,
    indices: &HashMap<String, f64>,
    static_data: &StaticData,
    mod_rules: &ModRules,
) -> JsonValue {
    let incomes = save.prop_items(reg, "dailyIncomes");
    let daily = incomes
        .last()
        .and_then(|&v| save.value_as_f64(v))
        .unwrap_or(0.0);
    let hood = hood_key(Some(building)).unwrap_or_default();
    let btype_str = save.prop_str(reg, "businessTypeName").unwrap_or("");
    let bname_str = save.prop_str(reg, "BusinessName").unwrap_or("");
    let opened = save.prop_i64(reg, "creationDay").unwrap_or(0);

    let mut site = Map::new();
    site.insert("address".to_string(), js(display_reg_address(save, reg)));
    site.insert("hood".to_string(), js(hood.clone()));
    site.insert("type".to_string(), js(btype_str));
    site.insert("name".to_string(), js(bname_str));
    site.insert("opened".to_string(), ji(opened));
    site.insert("daily".to_string(), jf_raw(daily));
    site.insert("products".to_string(), JsonValue::Array(Vec::new()));

    let all_rules = &static_data.store_rules;
    let empty_obj = JsonValue::Object(Map::new());
    let rules = all_rules.get("rival").unwrap_or(&empty_obj);
    let Some(layout_val) = rival_intel_layout(save, reg, building, rules) else {
        return JsonValue::Object(site);
    };
    let Some(kind) = all_rules.get("types").and_then(|t| t.get(btype_str)) else {
        return JsonValue::Object(site);
    };

    let mut impacts: HashMap<String, f64> = HashMap::new();
    if let Some(arr) = kind.get("i").and_then(|v| v.as_array()) {
        for pair in arr {
            if let Some(pa) = pair.as_array()
                && pa.len() >= 2
                && let (Some(k), Some(v)) = (pa[0].as_str(), pa[1].as_f64())
            {
                impacts.insert(k.to_string(), v);
            }
        }
    }
    let primary: HashSet<String> = if let Some(p_arr) = kind.get("p").and_then(|v| v.as_array()) {
        p_arr
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    } else {
        impacts
            .iter()
            .filter(|(_, imp)| **imp >= 1.0)
            .map(|(k, _)| k.clone())
            .collect()
    };
    let maximum = kind.get("a").and_then(|v| v.as_f64()).unwrap_or(1.0);
    let variables = save.root_obj("gameVariables");
    let multiplier = variables
        .and_then(|gv| save.prop_f64(gv, "marketPriceMultiplier"))
        .unwrap_or(1.0);
    let building_t = building.get("t").and_then(|v| v.as_str()).unwrap_or("");
    let physical = rules
        .get("buildings")
        .and_then(|b| b.get(building_t))
        .and_then(|r| r.get("physical"));

    let mut listed: HashMap<Option<String>, usize> = HashMap::new();
    let mut first_order: Vec<(Option<String>, u32)> = Vec::new();
    for price_val in save.prop_items(reg, "retailPrices") {
        if price_val.tag != TAG_OBJ {
            continue;
        }
        let item = save
            .prop_str(price_val.payload, "itemName")
            .map(str::to_string);
        let entry = listed.entry(item.clone()).or_insert(0);
        if *entry == 0 {
            first_order.push((item, price_val.payload));
        }
        *entry += 1;
    }

    let layout_p: HashSet<&str> = layout_val
        .get("p")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();

    struct SiteProductRow {
        item: String,
        retail: f64,
        defended: bool,
        revenue: Option<f64>,
        margin: Option<f64>,
        rev_w: f64,
        mar_w: f64,
    }

    let mut rows: Vec<SiteProductRow> = Vec::new();
    for (item_opt, price_obj) in first_order {
        let Some(item) = item_opt else {
            return JsonValue::Object(site);
        };
        let Some(product) = all_rules
            .get("products")
            .and_then(|p| p.get(&item))
            .filter(|v| json_truthy(v))
        else {
            return JsonValue::Object(site);
        };
        let is_service = product.get("s").is_some_and(json_truthy);
        if !is_service && !layout_p.contains(item.as_str()) {
            continue;
        }
        let available = if is_service {
            Some(1.0)
        } else {
            rival_intel_available(save, reg, &item, &hood, day, rules)
        };
        let has_demand = product.get("d").is_some_and(json_truthy);
        let Some(avail) = available else {
            return JsonValue::Object(site);
        };
        if has_demand && physical.is_none() {
            return JsonValue::Object(site);
        }
        let quantity = if maximum <= 1.0 {
            maximum
        } else if primary.contains(&item) {
            (1.0 + maximum) / 2.0
        } else {
            1.0
        };
        let mut ratio = product.get("r").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if let Some(ref cal) = mod_rules.seasons_cal {
            ratio = mods::sales_ratio(ratio, &item, Some(cal), day);
        }
        let count = listed.get(&Some(item.clone())).copied().unwrap_or(0) as f64;
        let mut factor =
            impacts.get(&item).copied().unwrap_or(0.025) * quantity * ratio * avail * count;
        if has_demand && physical.is_some_and(json_truthy) {
            let dem = demand
                .get(&(item.clone(), hood.clone()))
                .copied()
                .unwrap_or(50.0);
            factor *= dem / 100.0;
        }
        let retail = save.prop_f64(price_obj, "price").unwrap_or(0.0);
        let wholesale = product.get("w").and_then(|v| v.as_f64()).unwrap_or(0.0)
            * indices.get(&item).copied().unwrap_or(1.0)
            * multiplier;
        let rev_w = retail * factor;
        let mar_w = (retail - wholesale) * factor;
        let is_def = defended.contains(&item);
        rows.push(SiteProductRow {
            item,
            retail,
            defended: is_def,
            revenue: None,
            margin: None,
            rev_w,
            mar_w,
        });
    }

    let costs = rival_intel_costs(save, reg, building, layout_val, rules, all_rules);
    let benefit = py_fsum(rows.iter().map(|r| r.mar_w));
    if let Some((rent, wages)) = costs
        && !incomes.is_empty()
        && benefit != 0.0
    {
        let customers = (daily * 7.0 + rent * 7.0 + wages) / benefit;
        if customers >= 0.0 {
            for r in &mut rows {
                r.revenue = Some(r.rev_w * customers / 7.0);
                r.margin = Some(r.mar_w * customers / 7.0);
            }
        }
    }

    let share_items: Vec<ShareItem> = rows
        .into_iter()
        .map(|row| {
            let mut m = Map::new();
            m.insert("item".to_string(), js(row.item.clone()));
            m.insert("price".to_string(), jf_raw(row.retail));
            m.insert("defended".to_string(), jb(row.defended));
            m.insert(
                "revenue".to_string(),
                row.revenue.map(jf_raw).unwrap_or(JsonValue::Null),
            );
            m.insert(
                "margin".to_string(),
                row.margin.map(jf_raw).unwrap_or(JsonValue::Null),
            );
            ShareItem {
                item: row.item,
                rev_weight: row.rev_w,
                margin_weight: row.mar_w,
                fields: m,
            }
        })
        .collect();
    site.insert(
        "products".to_string(),
        JsonValue::Array(rival_intel_shares(share_items)),
    );
    JsonValue::Object(site)
}

fn rival_intel_median(values: &[f64]) -> f64 {
    let mut ordered = values.to_vec();
    ordered.sort_by(|a, b| a.total_cmp(b));
    let mid = ordered.len() / 2;
    (ordered[mid] + ordered[ordered.len() - 1 - mid]) / 2.0
}

pub fn rival_intel(save: &Save, static_data: &StaticData, mod_rules: &ModRules) -> JsonValue {
    let day = save.root_i64("Day").unwrap_or(0);
    let numbers = rival_numbers(save);
    let names_map = rival_names(save, &numbers);
    let table = &mod_rules.buildings;
    let weekly = rival_weekly_incomes(save, table);
    let regs: Vec<u32> = save
        .root_items("BuildingRegistrations")
        .into_iter()
        .filter(|v| v.tag == TAG_OBJ)
        .map(|v| v.payload)
        .collect();

    let mut defenses: HashMap<String, HashSet<String>> = HashMap::new();
    for state in save.root_items("specialRivalStates") {
        if state.tag != TAG_OBJ {
            continue;
        }
        let Some(rid) = save.prop_str(state.payload, "rivalId") else {
            continue;
        };
        for def in save.prop_items(state.payload, "defenseStates") {
            if def.tag == TAG_OBJ && save.prop_i64(def.payload, "defensiveMechanic") == Some(3) {
                let entry = defenses.entry(rid.to_string()).or_default();
                for item in save.prop_items(def.payload, "affectedItems") {
                    if let Some(s) = save.value_as_str(item) {
                        entry.insert(s.to_string());
                    }
                }
            }
        }
    }

    let mut demand: HashMap<(String, String), f64> = HashMap::new();
    let mut indices: HashMap<String, f64> = HashMap::new();
    for entry in save.root_items("productMarketEntries") {
        if entry.tag != TAG_OBJ {
            continue;
        }
        let Some(item) = save.prop_str(entry.payload, "itemName") else {
            continue;
        };
        let idx = save
            .prop_f64(entry.payload, "importPriceIndex")
            .unwrap_or(1.0);
        indices.insert(item.to_string(), idx);
        for val in save.prop_items(entry.payload, "demandValues") {
            if val.tag == TAG_OBJ
                && let Some(hood) = save.prop_str(val.payload, "neighborhood")
            {
                let dem = save.prop_f64(val.payload, "demand").unwrap_or(50.0);
                demand.insert((item.to_string(), hood.to_string()), dem);
            }
        }
    }

    let mut own: HashMap<String, Vec<f64>> = HashMap::new();
    for &reg in &regs {
        if save.prop_bool(reg, "RentedByPlayer").unwrap_or(false)
            && save.prop_str(reg, "businessTypeName") != Some(EMPTY_TYPE)
        {
            let mut offered: HashSet<String> = HashSet::new();
            for v in save.prop_items(reg, "cachedAvailableProducts") {
                if v.tag == TAG_STR
                    && let Some(s) = save.value_as_str(v)
                {
                    offered.insert(s.to_string());
                }
            }
            if !offered.is_empty() {
                offered.insert(PAPER_BAG.to_string());
                for item in ISSUED_ITEMS {
                    offered.insert(item.to_string());
                }
            }
            for price in save.prop_items(reg, "retailPrices") {
                if price.tag != TAG_OBJ {
                    continue;
                }
                let Some(item) = save
                    .prop_str(price.payload, "itemName")
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                if !offered.is_empty() && !offered.contains(item) {
                    continue;
                }
                if let Some(pv) = save.prop_deref(price.payload, "price")
                    && is_numeric_val(pv)
                    && let Some(pf) = save.value_as_f64(pv)
                {
                    own.entry(item.to_string()).or_default().push(pf);
                }
            }
        }
    }

    let empty_obj = JsonValue::Object(Map::new());
    let empty_def: HashSet<String> = HashSet::new();
    let mut ordered_rivals: Vec<(&String, i64, f64)> = numbers
        .iter()
        .map(|(r, &num)| (r, num, weekly.get(r).copied().unwrap_or(0.0)))
        .collect();
    ordered_rivals.sort_by(|a, b| {
        (-a.2)
            .total_cmp(&(-b.2))
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.0.cmp(b.0))
    });

    let mut rivals_out: Vec<JsonValue> = Vec::with_capacity(ordered_rivals.len());
    for (rival, num, w_inc) in ordered_rivals {
        let def_set = defenses.get(rival).unwrap_or(&empty_def);
        let mut sites: Vec<JsonValue> = Vec::new();
        for &reg in &regs {
            if save.prop_str(reg, "businessOwnerRivalId") != Some(rival.as_str()) {
                continue;
            }
            if save.prop_bool(reg, "RentedByPlayer").unwrap_or(false) {
                continue;
            }
            let Some(bt) = save
                .prop_str(reg, "businessTypeName")
                .filter(|s| !s.is_empty() && *s != EMPTY_TYPE)
            else {
                continue;
            };
            let _ = bt;
            let Some(rbt) = rival_building_type(save, reg, table) else {
                continue;
            };
            if !RIVAL_BUILDING_TYPES.contains(&rbt) {
                continue;
            }
            let building = address_of(save, reg)
                .and_then(|a| table.get(&a))
                .unwrap_or(&empty_obj);
            sites.push(rival_intel_site(
                save,
                reg,
                building,
                day,
                def_set,
                &demand,
                &indices,
                static_data,
                mod_rules,
            ));
        }
        sites.sort_by(|a, b| {
            let da = a.get("daily").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let db = b.get("daily").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let aa = a.get("address").and_then(|v| v.as_str()).unwrap_or("");
            let ab = b.get("address").and_then(|v| v.as_str()).unwrap_or("");
            let na = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let nb = b.get("name").and_then(|v| v.as_str()).unwrap_or("");
            (-da)
                .total_cmp(&(-db))
                .then_with(|| aa.cmp(ab))
                .then_with(|| na.cmp(nb))
        });
        for site in &mut sites {
            if let Some(prods) = site.get_mut("products").and_then(|v| v.as_array_mut()) {
                for product in prods {
                    if let Some(pobj) = product.as_object_mut() {
                        let yp = pobj
                            .get("item")
                            .and_then(|v| v.as_str())
                            .and_then(|it| own.get(it))
                            .map(|vals| jf_raw(rival_intel_median(vals)))
                            .unwrap_or(JsonValue::Null);
                        pobj.insert("yourPrice".to_string(), yp);
                    }
                }
            }
        }

        let mut groups: BTreeMap<String, Vec<&JsonValue>> = BTreeMap::new();
        for site in &sites {
            if let Some(prods) = site.get("products").and_then(|v| v.as_array()) {
                for product in prods {
                    if let Some(item) = product.get("item").and_then(|v| v.as_str()) {
                        groups.entry(item.to_string()).or_default().push(product);
                    }
                }
            }
        }
        let known = sites.iter().all(|site| {
            site.get("products")
                .and_then(|v| v.as_array())
                .is_some_and(|ps| {
                    !ps.is_empty()
                        && ps
                            .iter()
                            .all(|p| p.get("revenue").is_some_and(|r| !r.is_null()))
                })
        });

        let mut share_items: Vec<ShareItem> = Vec::new();
        if known || sites.len() == 1 {
            for (item, sold) in groups {
                let (revenue, margin, rev_w, mar_w) = if known {
                    let r_sum = py_fsum(
                        sold.iter()
                            .map(|p| p.get("revenue").and_then(|v| v.as_f64()).unwrap_or(0.0)),
                    );
                    let m_sum = py_fsum(
                        sold.iter()
                            .map(|p| p.get("margin").and_then(|v| v.as_f64()).unwrap_or(0.0)),
                    );
                    (Some(r_sum), Some(m_sum), r_sum, m_sum)
                } else {
                    let rs = sold[0]
                        .get("revenueShare")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let ms = sold[0]
                        .get("marginShare")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    (None, None, rs, ms)
                };
                let prices: Vec<f64> = sold
                    .iter()
                    .map(|p| p.get("price").and_then(|v| v.as_f64()).unwrap_or(0.0))
                    .collect();
                let mut m = Map::new();
                m.insert("item".to_string(), js(item.clone()));
                m.insert(
                    "revenue".to_string(),
                    revenue.map(jf_raw).unwrap_or(JsonValue::Null),
                );
                m.insert(
                    "margin".to_string(),
                    margin.map(jf_raw).unwrap_or(JsonValue::Null),
                );
                m.insert("shops".to_string(), ji(sold.len() as i64));
                m.insert("price".to_string(), jf_raw(rival_intel_median(&prices)));
                m.insert(
                    "yourPrice".to_string(),
                    own.get(&item)
                        .map(|vals| jf_raw(rival_intel_median(vals)))
                        .unwrap_or(JsonValue::Null),
                );
                m.insert(
                    "defended".to_string(),
                    jb(sold
                        .iter()
                        .any(|p| p.get("defended").is_some_and(json_truthy))),
                );
                share_items.push(ShareItem {
                    item,
                    rev_weight: rev_w,
                    margin_weight: mar_w,
                    fields: m,
                });
            }
        }
        let products = rival_intel_shares(share_items);
        let top = products
            .first()
            .and_then(|p| p.get("item"))
            .cloned()
            .unwrap_or(JsonValue::Null);
        let buildings_count = regs
            .iter()
            .filter(|&&reg| save.prop_str(reg, "buildingOwnerRivalId") == Some(rival.as_str()))
            .count() as i64;

        let mut rm = Map::new();
        rm.insert("number".to_string(), ji(num));
        rm.insert(
            "name".to_string(),
            names_map.get(&num).map(js).unwrap_or(JsonValue::Null),
        );
        rm.insert("weekly".to_string(), jf_raw(w_inc));
        rm.insert("shops".to_string(), ji(sites.len() as i64));
        rm.insert("buildings".to_string(), ji(buildings_count));
        rm.insert("top".to_string(), top);
        rm.insert("products".to_string(), JsonValue::Array(products));
        rm.insert("sites".to_string(), JsonValue::Array(sites));
        rivals_out.push(JsonValue::Object(rm));
    }

    let mut by_name: HashMap<String, Vec<i64>> = HashMap::new();
    for (&num, name) in &names_map {
        by_name.entry(name.clone()).or_default().push(num);
    }

    let empty_names = Names::default();
    let mut events: Vec<JsonValue> = Vec::new();
    for event_val in save.root_items("marketEvents") {
        if event_val.tag != TAG_OBJ {
            continue;
        }
        let event = event_val.payload;
        let ev_type = save.prop_i64(event, "type");
        if !matches!(ev_type, Some(0 | 1)) {
            continue;
        }
        let address = save
            .get_prop_by_name(event, "address")
            .and_then(|v| save.address(v));
        let name = save
            .prop_str(event, "rivalName")
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let rival_num = name
            .as_ref()
            .and_then(|n| by_name.get(n))
            .filter(|m| m.len() == 1)
            .map(|m| m[0]);
        let addr_str = match &address {
            Some((st, num)) => empty_names.addr(Some((st.as_str(), *num))),
            None => String::new(),
        };
        let hood = hood_key(address.as_ref().and_then(|a| table.get(a)))
            .or_else(|| {
                save.prop_str(event, "neighbourhood")
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_default();

        let mut em = Map::new();
        em.insert(
            "day".to_string(),
            ji(save.prop_i64(event, "startDay").unwrap_or(0)),
        );
        em.insert(
            "kind".to_string(),
            js(if ev_type == Some(0) {
                "opened"
            } else {
                "closed"
            }),
        );
        em.insert(
            "rival".to_string(),
            rival_num.map(ji).unwrap_or(JsonValue::Null),
        );
        em.insert(
            "rivalName".to_string(),
            name.map(js).unwrap_or(JsonValue::Null),
        );
        em.insert(
            "business".to_string(),
            js(save.prop_str(event, "businessName").unwrap_or("")),
        );
        em.insert(
            "type".to_string(),
            js(save.prop_str(event, "businessTypeName").unwrap_or("")),
        );
        em.insert("address".to_string(), js(addr_str));
        em.insert("hood".to_string(), js(hood));
        events.push(JsonValue::Object(em));
    }
    events.sort_by(|a, b| {
        let da = a.get("day").and_then(|v| v.as_i64()).unwrap_or(0);
        let db = b.get("day").and_then(|v| v.as_i64()).unwrap_or(0);
        let aa = a.get("address").and_then(|v| v.as_str()).unwrap_or("");
        let ab = b.get("address").and_then(|v| v.as_str()).unwrap_or("");
        let ka = a.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let kb = b.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let ba = a.get("business").and_then(|v| v.as_str()).unwrap_or("");
        let bb = b.get("business").and_then(|v| v.as_str()).unwrap_or("");
        let rna = a.get("rivalName").and_then(|v| v.as_str()).unwrap_or("");
        let rnb = b.get("rivalName").and_then(|v| v.as_str()).unwrap_or("");
        let ta = a.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let tb = b.get("type").and_then(|v| v.as_str()).unwrap_or("");
        (-da)
            .cmp(&(-db))
            .then_with(|| aa.cmp(ab))
            .then_with(|| ka.cmp(kb))
            .then_with(|| ba.cmp(bb))
            .then_with(|| rna.cmp(rnb))
            .then_with(|| ta.cmp(tb))
    });
    events.truncate(60);

    let mut out = Map::new();
    out.insert("day".to_string(), ji(day));
    out.insert("rivals".to_string(), JsonValue::Array(rivals_out));
    out.insert("events".to_string(), JsonValue::Array(events));
    JsonValue::Object(out)
}
