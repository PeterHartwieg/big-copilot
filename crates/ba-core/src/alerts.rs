use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value as JsonValue};

use crate::dashboard::util::{
    FIT_FLOOR, FIT_NOISE, LASTS_CAP, NEW_SITE_DAYS, PROMOTION_CAP, PROMOTION_GAP, SIZING_MODES,
    STAFF_CRITICAL, STAFF_HOURS, TREND_MOVE, hood_label, jf, jf_raw, ji, js, money, py_round,
    py_round_int,
};
use crate::msg::{MsgVal, Template, WEEKDAYS, json_text, msg, msg_s, msg_to_sentinel, plain, tok};

const HYPE_TIGHT: f64 = 0.90;
const PHRASE_SHAPES: usize = 2;
const IDLE_PARTS: usize = 2;
const CONDENSE_AT: usize = 3;
const TAX_EVE_SHARE: f64 = 0.01;
const TAX_EVE_FLOOR: f64 = 10_000.0;

fn sha1_hex_10(data: &[u8]) -> String {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg_buf = Vec::with_capacity(data.len() + 72);
    msg_buf.extend_from_slice(data);
    msg_buf.push(0x80);
    while msg_buf.len() % 64 != 56 {
        msg_buf.push(0);
    }
    msg_buf.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in msg_buf.as_chunks::<64>().0 {
        for (i, slot) in w.iter_mut().enumerate().take(16) {
            let j = i * 4;
            *slot = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let mut a = h0;
        let mut b = h1;
        let mut c = h2;
        let mut d = h3;
        let mut e = h4;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = if i < 20 {
                ((b & c) | ((!b) & d), 0x5A82_7999u32)
            } else if i < 40 {
                (b ^ c ^ d, 0x6ED9_EBA1u32)
            } else if i < 60 {
                ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC_u32)
            } else {
                (b ^ c ^ d, 0xCA62_C1D6u32)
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

    let b0 = h0.to_be_bytes();
    let b1 = h1.to_be_bytes();
    let bytes = [b0[0], b0[1], b0[2], b0[3], b1[0]];
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(10);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    out
}

fn alert_id(parts: &[&str]) -> String {
    sha1_hex_10(parts.join(":").as_bytes())
}

fn alert_unit(group: &str) -> JsonValue {
    match group {
        "notrading" | "vacant" | "rentprice" => msg_s("f.unit.rent", "/day rent", vec![]),
        "loss" => msg_s("f.unit.loss", "/day loss", vec![]),
        "hype" | "trend" => msg_s("f.unit.revenue", "/day revenue", vec![]),
        "atcap" => msg_s("f.unit.trade", "/day trade", vec![]),
        "idlestaff" => msg_s("f.unit.wages", "/day wages", vec![]),
        "dead" => msg_s("f.unit.tied", "/day tied up", vec![]),
        "target" => msg_s("f.unit.excess", "/day excess", vec![]),
        _ => js(""),
    }
}

fn amenity_demand(slug: &str) -> Option<(&'static str, JsonValue)> {
    match slug {
        "ba:customerdemand_toilet" => Some((
            "bathroom",
            msg_s("f.amenity.bathroom", "No customer bathroom here", vec![]),
        )),
        "ba:customerdemand_toiletprivacy" => Some((
            "toiletprivacy",
            msg_s(
                "f.amenity.toiletprivacy",
                "Customer bathroom has no privacy: no stall or door",
                vec![],
            ),
        )),
        "ba:customerdemand_sink" => Some((
            "sink",
            msg_s("f.amenity.sink", "No sink for customers to wash up", vec![]),
        )),
        "ba:customerdemand_music" => Some((
            "music",
            msg_s("f.amenity.music", "No music playing for customers", vec![]),
        )),
        "ba:customerdemand_interiordesign" => Some((
            "interior",
            msg_s(
                "f.amenity.interior",
                "Interior design falls short of what customers expect here",
                vec![],
            ),
        )),
        _ => None,
    }
}

fn is_insurance_demand(slug: &str) -> bool {
    matches!(
        slug,
        "ba:jobdemand_bronzehealthinsurance"
            | "ba:jobdemand_silverhealthinsurance"
            | "ba:jobdemand_goldhealthinsurance"
    )
}

fn mv_s(key: &str, en: &str, params: Vec<(&str, MsgVal)>) -> MsgVal {
    let owned = params
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    match msg(key, Template::Single(en), owned) {
        Ok(m) => MsgVal::Msg(Box::new(m)),
        Err(_) => MsgVal::Str(String::new()),
    }
}

fn mv_p(key: &str, one: &str, other: &str, params: Vec<(&str, MsgVal)>) -> MsgVal {
    let owned = params
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    match msg(key, Template::Plural { one, other }, owned) {
        Ok(m) => MsgVal::Msg(Box::new(m)),
        Err(_) => MsgVal::Str(String::new()),
    }
}

fn mv_to_json(v: MsgVal) -> JsonValue {
    match v {
        MsgVal::Msg(m) => msg_to_sentinel(&m),
        MsgVal::Str(s) => JsonValue::String(s),
        MsgVal::Int(i) => ji(i),
        MsgVal::Float(f) => jf_raw(f),
        MsgVal::Bool(b) => JsonValue::Bool(b),
        MsgVal::Null => JsonValue::Null,
        MsgVal::List(items) => JsonValue::Array(items.into_iter().map(mv_to_json).collect()),
    }
}

fn ryu_digits_exp(ax: f64) -> (Vec<u8>, i32) {
    let mut buf = ryu::Buffer::new();
    let s = buf.format_finite(ax);
    let bytes = s.as_bytes();
    let (mant, exp_part) = match bytes.iter().position(|&b| b == b'e' || b == b'E') {
        Some(pos) => (&bytes[..pos], &bytes[pos + 1..]),
        None => (bytes, &b""[..]),
    };
    let explicit_exp: i32 = if exp_part.is_empty() {
        0
    } else {
        std::str::from_utf8(exp_part)
            .ok()
            .and_then(|t| t.parse::<i32>().ok())
            .unwrap_or(0)
    };
    let mut digits = Vec::with_capacity(20);
    let mut dot_pos: Option<usize> = None;
    for &b in mant {
        if b == b'.' {
            dot_pos = Some(digits.len());
        } else if b.is_ascii_digit() {
            digits.push(b - b'0');
        }
    }
    let int_digits = dot_pos.unwrap_or(digits.len()) as i32;
    let first_nz = digits.iter().position(|&d| d != 0);
    let Some(first_nz) = first_nz else {
        return (vec![0], 0);
    };
    let mut trimmed = digits[first_nz..].to_vec();
    while trimmed.len() > 1 && *trimmed.last().unwrap() == 0 {
        trimmed.pop();
    }
    let exp10 = explicit_exp + int_digits - 1 - (first_nz as i32);
    (trimmed, exp10)
}

fn shown_f64(v: f64, places: usize) -> JsonValue {
    if !v.is_finite() {
        return jf_raw(v);
    }
    let neg = v.is_sign_negative();
    let ax = v.abs();
    if ax == 0.0 {
        return ji(0);
    }
    let (digits, exp10) = ryu_digits_exp(ax);
    let keep = exp10 + 1 + (places as i32);
    let mut kept: Vec<u8>;
    if keep < 0 {
        kept = vec![0u8; places + 1];
    } else if keep == 0 {
        let round_up = digits.first().copied().unwrap_or(0) >= 5;
        kept = vec![0u8; places + 1];
        if round_up {
            kept[places] = 1;
        }
    } else {
        let k = keep as usize;
        let round_up = digits.get(k).copied().unwrap_or(0) >= 5;
        kept = Vec::with_capacity(k + 1);
        for i in 0..k {
            kept.push(digits.get(i).copied().unwrap_or(0));
        }
        if round_up {
            let mut carry = 1u8;
            for d in kept.iter_mut().rev() {
                let s = *d + carry;
                if s >= 10 {
                    *d = s - 10;
                    carry = 1;
                } else {
                    *d = s;
                    carry = 0;
                    break;
                }
            }
            if carry > 0 {
                kept.insert(0, 1);
            }
        }
    }

    let total_len = kept.len();
    let (int_str, frac_str) = if places == 0 {
        let s: String = kept.iter().map(|&d| (b'0' + d) as char).collect();
        (s, String::new())
    } else if total_len <= places {
        let mut f = String::with_capacity(places);
        for _ in 0..(places - total_len) {
            f.push('0');
        }
        for &d in &kept {
            f.push((b'0' + d) as char);
        }
        ("0".to_string(), f)
    } else {
        let split = total_len - places;
        let int_s: String = kept[..split].iter().map(|&d| (b'0' + d) as char).collect();
        let frac_s: String = kept[split..].iter().map(|&d| (b'0' + d) as char).collect();
        (int_s, frac_s)
    };

    let all_zero_frac = frac_str.bytes().all(|b| b == b'0');
    let all_zero_int = int_str.bytes().all(|b| b == b'0');
    if all_zero_int && all_zero_frac {
        return ji(0);
    }
    if places == 0 || all_zero_frac {
        let signed = if neg { format!("-{int_str}") } else { int_str };
        if let Ok(iv) = signed.parse::<i64>() {
            return ji(iv);
        }
        return jf_raw(signed.parse::<f64>().unwrap_or(v));
    }
    let dec = if neg {
        format!("-{int_str}.{frac_str}")
    } else {
        format!("{int_str}.{frac_str}")
    };
    jf_raw(dec.parse::<f64>().unwrap_or(v))
}

fn shown_json(v: &JsonValue, places: usize) -> JsonValue {
    if let Some(i) = v.as_i64() {
        return ji(i);
    }
    shown_f64(v.as_f64().unwrap_or(0.0), places)
}

fn amt_val(
    n: JsonValue,
    unit: &str,
    of: Option<JsonValue>,
    sign: &str,
    places: usize,
) -> JsonValue {
    let mut out = Map::new();
    let shown_n = if places > 0 {
        shown_json(&n, places)
    } else {
        n
    };
    out.insert("n".to_string(), shown_n);
    out.insert("unit".to_string(), js(unit));
    if let Some(o) = of {
        out.insert("of".to_string(), o);
    }
    if !sign.is_empty() {
        out.insert("sign".to_string(), js(sign));
    }
    if places > 0 {
        out.insert("dp".to_string(), ji(places as i64));
    }
    JsonValue::Object(out)
}

fn is_truthy(v: Option<&JsonValue>) -> bool {
    let Some(val) = v else {
        return false;
    };
    if let Some(s) = json_text(val) {
        return !s.is_empty();
    }
    match val {
        JsonValue::Null => false,
        JsonValue::Bool(b) => *b,
        JsonValue::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        JsonValue::String(s) => !s.is_empty(),
        JsonValue::Array(a) => !a.is_empty(),
        JsonValue::Object(m) => !m.is_empty(),
    }
}

fn str_field(v: Option<&JsonValue>) -> &str {
    v.and_then(json_text).unwrap_or("")
}

fn opt_f64(v: Option<&JsonValue>) -> Option<f64> {
    v.and_then(|x| x.as_f64())
}

fn f64_or0(v: Option<&JsonValue>) -> f64 {
    opt_f64(v).unwrap_or(0.0)
}

fn i64_or0(v: Option<&JsonValue>) -> i64 {
    v.and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)))
        .unwrap_or(0)
}

fn opt_usize(v: Option<&JsonValue>) -> Option<usize> {
    let i = v?.as_i64()?;
    if i >= 0 { Some(i as usize) } else { None }
}

fn mv_from_opt(v: Option<&JsonValue>) -> MsgVal {
    match v {
        Some(x) => MsgVal::from_json(x),
        None => MsgVal::Null,
    }
}

fn mv_or_zero(v: Option<&JsonValue>) -> MsgVal {
    match v {
        Some(x) if !x.is_null() => MsgVal::from_json(x),
        _ => MsgVal::Int(0),
    }
}

fn mv_or_zero_truthy(v: Option<&JsonValue>) -> MsgVal {
    if is_truthy(v) {
        MsgVal::from_json(v.unwrap())
    } else {
        MsgVal::Int(0)
    }
}

fn neumaier_add(sum: &mut f64, comp: &mut f64, x: f64) {
    let t = *sum + x;
    if sum.abs() >= x.abs() {
        *comp += (*sum - t) + x;
    } else {
        *comp += (x - t) + *sum;
    }
    *sum = t;
}

fn sum_nums<'a>(iter: impl IntoIterator<Item = Option<&'a JsonValue>>) -> (MsgVal, f64) {
    let mut all_int = true;
    let mut sum_i: i64 = 0;
    let mut sum_f: f64 = 0.0;
    let mut comp_f: f64 = 0.0;
    for item in iter {
        let Some(v) = item else {
            continue;
        };
        if let Some(i) = v.as_i64() {
            sum_i += i;
            neumaier_add(&mut sum_f, &mut comp_f, i as f64);
        } else if let Some(f) = v.as_f64() {
            all_int = false;
            neumaier_add(&mut sum_f, &mut comp_f, f);
        }
    }
    if all_int {
        (MsgVal::Int(sum_i), sum_i as f64)
    } else {
        let total = sum_f + comp_f;
        (MsgVal::Float(total), total)
    }
}

fn add_two_nums(a: Option<&JsonValue>, b: Option<&JsonValue>) -> MsgVal {
    let ai = a.and_then(|v| v.as_i64());
    let bi = b.and_then(|v| v.as_i64());
    let a_absent_or_int = a.is_none() || ai.is_some();
    let b_absent_or_int = b.is_none() || bi.is_some();
    if a_absent_or_int && b_absent_or_int {
        MsgVal::Int(ai.unwrap_or(0) + bi.unwrap_or(0))
    } else {
        MsgVal::Float(f64_or0(a) + f64_or0(b))
    }
}

fn sub_two_nums(a: Option<&JsonValue>, b: Option<&JsonValue>) -> (MsgVal, JsonValue, f64) {
    let ai = a.and_then(|v| v.as_i64());
    let bi = b.and_then(|v| v.as_i64());
    let a_absent_or_int = a.is_none() || ai.is_some();
    let b_absent_or_int = b.is_none() || bi.is_some();
    if a_absent_or_int && b_absent_or_int {
        let d = ai.unwrap_or(0) - bi.unwrap_or(0);
        (MsgVal::Int(d), ji(d), d as f64)
    } else {
        let d = f64_or0(a) - f64_or0(b);
        (MsgVal::Float(d), jf_raw(d), d)
    }
}

fn abs_num(v: Option<&JsonValue>) -> (MsgVal, f64) {
    if let Some(i) = v.and_then(|x| x.as_i64()) {
        let a = i.abs();
        (MsgVal::Int(a), a as f64)
    } else {
        let a = f64_or0(v).abs();
        (MsgVal::Float(a), a)
    }
}

fn weekday_index(day: &str) -> Option<usize> {
    WEEKDAYS.iter().position(|&d| d == day)
}

fn in_order(map: &Map<String, JsonValue>) -> Vec<&str> {
    let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

fn below(have: f64, figure: f64) -> bool {
    figure != 0.0 && (figure - have) > (figure * FIT_NOISE).max(FIT_FLOOR)
}

fn supply_fact(
    facts: &Map<String, JsonValue>,
    s: usize,
    slug: &str,
    mode: &str,
) -> Option<Map<String, JsonValue>> {
    let site_map = facts.get(&s.to_string())?.as_object()?;
    let fact = site_map.get(slug)?.as_object()?;
    if mode == "dem"
        && let Some(dem) = fact.get("dem").and_then(|v| v.as_object())
        && !dem.is_empty()
    {
        let mut merged = Map::with_capacity(fact.len() + dem.len());
        for (k, v) in fact {
            if k != "dem" {
                merged.insert(k.clone(), v.clone());
            }
        }
        for (k, v) in dem {
            merged.insert(k.clone(), v.clone());
        }
        return Some(merged);
    }
    Some(fact.clone())
}

fn plural(label: &str) -> String {
    if label.ends_with('s') {
        return label.to_string();
    }
    if let Some(stem) = label.strip_suffix('y')
        && let Some(prev) = stem.chars().next_back()
        && !matches!(prev.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u')
    {
        return format!("{stem}ies");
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

fn msg_list(items: Vec<MsgVal>) -> MsgVal {
    fn rec(slice: &[MsgVal]) -> MsgVal {
        match slice.len() {
            0 => MsgVal::Str(String::new()),
            1 => slice[0].clone(),
            2 => mv_s(
                "f.list.last",
                "{a}, {b}",
                vec![("a", slice[0].clone()), ("b", slice[1].clone())],
            ),
            _ => mv_s(
                "f.list",
                "{a}, {b}",
                vec![("a", slice[0].clone()), ("b", rec(&slice[1..]))],
            ),
        }
    }
    rec(&items)
}

fn sp_list(items: Vec<MsgVal>, sep: &str) -> MsgVal {
    fn rec(slice: &[MsgVal], sep: &str) -> MsgVal {
        match slice.len() {
            0 => MsgVal::Str(String::new()),
            1 => slice[0].clone(),
            _ => {
                let rest = rec(&slice[1..], sep);
                let (key, tpl) = match sep {
                    ", " => ("sp.py.list.comma", "{a}, {b}"),
                    "; " => ("sp.py.list.semi", "{a}; {b}"),
                    " and " => ("sp.py.list.and", "{a} and {b}"),
                    _ => ("sp.py.list.comma", "{a}, {b}"),
                };
                mv_s(key, tpl, vec![("a", slice[0].clone()), ("b", rest)])
            }
        }
    }
    rec(&items, sep)
}

fn sp_weekday(wd: usize) -> MsgVal {
    match wd {
        0 => mv_s("sp.py.wd.0", "Sun", vec![]),
        1 => mv_s("sp.py.wd.1", "Mon", vec![]),
        2 => mv_s("sp.py.wd.2", "Tue", vec![]),
        3 => mv_s("sp.py.wd.3", "Wed", vec![]),
        4 => mv_s("sp.py.wd.4", "Thu", vec![]),
        5 => mv_s("sp.py.wd.5", "Fri", vec![]),
        _ => mv_s("sp.py.wd.6", "Sat", vec![]),
    }
}

fn sp_hours(start: i64, end: i64) -> MsgVal {
    if end - start > 1 {
        mv_s(
            "sp.py.when.hours",
            "{a}-{b}",
            vec![("a", MsgVal::Int(start)), ("b", MsgVal::Int(end))],
        )
    } else {
        mv_s("sp.py.when.hour", "{h}", vec![("h", MsgVal::Int(start))])
    }
}

fn sp_days(first: usize, last: usize) -> MsgVal {
    mv_s(
        "sp.py.when.days",
        "{a}-{b}",
        vec![("a", sp_weekday(first)), ("b", sp_weekday(last))],
    )
}

fn sp_counters(office: bool) -> MsgVal {
    if office {
        mv_s("sp.py.workstations", "workstations", vec![])
    } else {
        mv_s("sp.py.counters", "counters", vec![])
    }
}

fn msg_val_text(v: &MsgVal) -> &str {
    match v {
        MsgVal::Msg(m) => &m.text,
        MsgVal::Str(s) => s,
        _ => "",
    }
}

fn cap_first(text: MsgVal) -> MsgVal {
    let raw = msg_val_text(&text);
    let Some(first) = raw.chars().next() else {
        return text;
    };
    let upper: String = first.to_uppercase().collect();
    if upper.len() == first.len_utf8() && raw.starts_with(&upper) {
        return text;
    }
    if let MsgVal::Msg(ref m) = text
        && let Some(key) = m.key.as_deref()
    {
        match key {
            "sp.py.list.and" | "sp.py.list.comma" | "sp.py.list.semi" => {
                let tpl = match key {
                    "sp.py.list.and" => "{a} and {b}",
                    "sp.py.list.comma" => "{a}, {b}",
                    _ => "{a}; {b}",
                };
                if let Some((_, a_val)) = m.p.iter().find(|(k, _)| k == "a") {
                    let mut params: Vec<(String, MsgVal)> = Vec::with_capacity(m.p.len());
                    params.push(("a".to_string(), cap_first(a_val.clone())));
                    for (k, v) in &m.p {
                        if k != "a" {
                            params.push((k.clone(), v.clone()));
                        }
                    }
                    if let Ok(rebuilt) = msg(key, Template::Single(tpl), params) {
                        return MsgVal::Msg(Box::new(rebuilt));
                    }
                }
            }
            "sp.py.limit.staffing" => {
                return mv_s("sp.py.limit.staffing.first", "Staffing", vec![]);
            }
            "sp.py.limit.registers" => {
                return mv_s("sp.py.limit.registers.first", "Registers", vec![]);
            }
            "sp.py.workstations" => {
                return mv_s("sp.py.workstations.first", "Workstations", vec![]);
            }
            "sp.py.limit.station" => {
                if let (Some((_, st)), Some((_, sn))) = (
                    m.p.iter().find(|(k, _)| k == "stations"),
                    m.p.iter().find(|(k, _)| k == "station_name"),
                ) {
                    return mv_s(
                        "sp.py.limit.station.first",
                        "{stations}",
                        vec![
                            ("stations", cap_first(st.clone())),
                            ("station_name", sn.clone()),
                        ],
                    );
                }
            }
            "sp.py.limit.station.staff" => {
                if let (Some((_, st)), Some((_, sn))) = (
                    m.p.iter().find(|(k, _)| k == "station"),
                    m.p.iter().find(|(k, _)| k == "station_name"),
                ) {
                    return mv_s(
                        "sp.py.limit.station.staff.first",
                        "{station} staffing",
                        vec![
                            ("station", cap_first(st.clone())),
                            ("station_name", sn.clone()),
                        ],
                    );
                }
            }
            _ => {}
        }
    }
    let mut out = upper;
    out.push_str(&raw[first.len_utf8()..]);
    MsgVal::Str(out)
}

fn hour_phrase(hours_by_day: &[(usize, HashSet<i64>)], sep: &str) -> MsgVal {
    fn runs(hours: &HashSet<i64>) -> (Vec<String>, Vec<MsgVal>) {
        let mut keys = Vec::new();
        let mut vals = Vec::new();
        let mut start: Option<i64> = None;
        for h in 0..=24 {
            if hours.contains(&h) && start.is_none() {
                start = Some(h);
            } else if !hours.contains(&h)
                && let Some(s) = start.take()
            {
                let v = sp_hours(s, h);
                keys.push(msg_val_text(&v).to_string());
                vals.push(v);
            }
        }
        (keys, vals)
    }

    let mut shapes: Vec<(Vec<String>, Vec<MsgVal>, Vec<usize>)> = Vec::new();
    let mut shape_idx: HashMap<Vec<String>, usize> = HashMap::new();
    for (wd, hours) in hours_by_day {
        let (k, v) = runs(hours);
        if let Some(&idx) = shape_idx.get(&k) {
            shapes[idx].2.push(*wd);
        } else {
            shape_idx.insert(k.clone(), shapes.len());
            shapes.push((k, v, vec![*wd]));
        }
    }
    shapes.sort_by(|a, b| {
        b.2.len()
            .cmp(&a.2.len())
            .then_with(|| b.1.len().cmp(&a.1.len()))
    });

    const ORDER: [usize; 7] = [1, 2, 3, 4, 5, 6, 0];
    let order_pos = |d: usize| ORDER.iter().position(|&x| x == d).unwrap_or(7);

    let mut parts: Vec<MsgVal> = Vec::new();
    let mut spare: i64 = 0;
    for (_, shape_vals, days) in shapes {
        let mut picked = days;
        picked.sort_by_key(|&d| order_pos(d));
        if parts.len() >= PHRASE_SHAPES {
            for (d, h) in hours_by_day {
                if picked.contains(d) {
                    spare += h.len() as i64;
                }
            }
            continue;
        }
        let label = if picked.len() == 7 {
            mv_s("sp.py.when.everyday", "every day", vec![])
        } else if picked.len() > 2 && {
            let start = order_pos(picked[0]);
            picked
                .iter()
                .enumerate()
                .all(|(i, &d)| order_pos(d) == start + i)
        } {
            sp_days(picked[0], *picked.last().unwrap())
        } else {
            sp_list(picked.iter().map(|&d| sp_weekday(d)).collect(), ", ")
        };
        parts.push(mv_s(
            "sp.py.when.part",
            "{days} {hours}",
            vec![("days", label), ("hours", sp_list(shape_vals, ", "))],
        ));
    }
    let phrase = sp_list(parts, sep);
    if spare != 0 {
        mv_p(
            "sp.py.when.scattered",
            "{when} and {n} scattered hour",
            "{when} and {n} scattered hours",
            vec![("when", phrase), ("n", MsgVal::Int(spare))],
        )
    } else {
        phrase
    }
}

fn idle_parts(parts: &[JsonValue], default: &MsgVal) -> MsgVal {
    let mut ranked: Vec<usize> = (0..parts.len()).collect();
    ranked.sort_by(|&a, &b| {
        let sa = f64_or0(parts[a].get("spare"));
        let sb = f64_or0(parts[b].get("spare"));
        (-sa).total_cmp(&(-sb)).then_with(|| a.cmp(&b))
    });
    let mut named: Vec<usize> = ranked.into_iter().take(IDLE_PARTS).collect();
    named.sort_unstable();
    let items: Vec<MsgVal> = named
        .iter()
        .map(|&i| {
            let p = &parts[i];
            let noun = if is_truthy(p.get("noun")) {
                MsgVal::from_json(p.get("noun").unwrap())
            } else {
                default.clone()
            };
            mv_p(
                "sp.py.idle.part",
                "{n} {noun} {when}",
                "{n} {noun} {when}",
                vec![
                    ("n", mv_from_opt(p.get("staff"))),
                    ("noun", noun),
                    ("when", mv_from_opt(p.get("when"))),
                ],
            )
        })
        .collect();
    let said = sp_list(items, "; ");
    let more = parts.len().saturating_sub(named.len());
    if more > 0 {
        mv_p(
            "sp.py.idle.more",
            "{parts} (and {n} more)",
            "{parts} (and {n} more)",
            vec![("parts", said), ("n", MsgVal::Int(more as i64))],
        )
    } else {
        said
    }
}

fn smart_words(
    level: MsgVal,
    level_f: f64,
    plain_after: MsgVal,
    plain_after_f: f64,
    plain_before: MsgVal,
    plain_before_f: f64,
) -> MsgVal {
    let said = || {
        vec![
            ("level", level.clone()),
            ("before", plain_before.clone()),
            ("after", plain_after.clone()),
        ]
    };
    if plain_before_f != 0.0 && plain_before_f > level_f {
        if plain_after_f != 0.0 {
            return mv_s(
                "f.smart.passes.plus",
                "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already passes the {level:,} level, plus {after:,} a week on top",
                said(),
            );
        }
        return mv_s(
            "f.smart.passes",
            "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already passes the {level:,} level",
            said(),
        );
    }
    if plain_before_f != 0.0 && plain_before_f == level_f {
        if plain_after_f != 0.0 {
            return mv_s(
                "f.smart.reaches.plus",
                "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already reaches the {level:,} level, plus {after:,} a week on top",
                said(),
            );
        }
        return mv_s(
            "f.smart.reaches",
            "Smart Delivery keeps {level:,} in stock, but the {before:,} a week delivered before it already reaches the {level:,} level",
            said(),
        );
    }
    if plain_before_f != 0.0 {
        if plain_after_f != 0.0 {
            return mv_s(
                "f.smart.counting.plus",
                "Smart Delivery keeps {level:,} in stock, counting the {before:,} a week delivered before it, plus {after:,} a week on top",
                said(),
            );
        }
        return mv_s(
            "f.smart.counting",
            "Smart Delivery keeps {level:,} in stock, counting the {before:,} a week delivered before it",
            said(),
        );
    }
    if plain_after_f != 0.0 {
        return mv_s(
            "f.smart.plus",
            "Smart Delivery keeps {level:,} in stock, plus {after:,} a week on top",
            said(),
        );
    }
    mv_s("f.smart", "Smart Delivery keeps {level:,} in stock", said())
}

fn smart_words_from_entry(entry: Option<&Map<String, JsonValue>>) -> MsgVal {
    let Some(e) = entry else {
        return MsgVal::Str(String::new());
    };
    if !is_truthy(e.get("smart")) {
        return MsgVal::Str(String::new());
    }
    let level_mv = mv_or_zero_truthy(e.get("target"));
    let level_f = if is_truthy(e.get("target")) {
        f64_or0(e.get("target"))
    } else {
        0.0
    };
    let after_mv = mv_or_zero(e.get("plainAfter"));
    let after_f = f64_or0(e.get("plainAfter"));
    let before_mv = mv_or_zero(e.get("plainBefore"));
    let before_f = f64_or0(e.get("plainBefore"));
    smart_words(level_mv, level_f, after_mv, after_f, before_mv, before_f)
}

fn worked_over(d: &JsonValue) -> Option<MsgVal> {
    let w = d.get("workedOver")?;
    if !is_truthy(Some(w)) {
        return None;
    }
    let w_count = i64_or0(w.get("count"));
    let d_count = i64_or0(d.get("count"));
    let unit = str_field(w.get("unit"));
    let max_v = mv_from_opt(w.get("max"));
    if w_count == d_count {
        if unit == "days" {
            return Some(mv_s(
                "f.jobdemand.over.days",
                "worked over {max} days this week",
                vec![("max", max_v)],
            ));
        }
        return Some(mv_s(
            "f.jobdemand.over.hours",
            "worked over {max} hours this week",
            vec![("max", max_v)],
        ));
    }
    let n_v = mv_from_opt(w.get("count"));
    if unit == "days" {
        return Some(mv_p(
            "f.jobdemand.over.days.some",
            "{n} worked over {max} days this week",
            "{n} worked over {max} days this week",
            vec![("n", n_v), ("max", max_v)],
        ));
    }
    Some(mv_p(
        "f.jobdemand.over.hours.some",
        "{n} worked over {max} hours this week",
        "{n} worked over {max} hours this week",
        vec![("n", n_v), ("max", max_v)],
    ))
}

fn demand_priority(priority: i64) -> MsgVal {
    if priority == 2 {
        mv_s("f.jobdemand.critical", "critical", vec![])
    } else if priority == 1 {
        mv_s("f.jobdemand.important", "important", vec![])
    } else {
        mv_s("f.jobdemand.nice", "nice to have", vec![])
    }
}

#[derive(Clone)]
struct Finding {
    level: &'static str,
    site: JsonValue,
    group: &'static str,
    text: JsonValue,
    rank: f64,
    named: JsonValue,
    worth: Option<f64>,
    unit: JsonValue,
    id: String,
    site_key: Option<String>,
    always: bool,
    ev: Option<JsonValue>,
    amt: Option<JsonValue>,
}

fn level_str(s: &str) -> &'static str {
    match s {
        "critical" => "critical",
        "warn" => "warn",
        _ => "info",
    }
}

#[allow(clippy::too_many_arguments)]
fn make_finding(
    level: &'static str,
    site: JsonValue,
    group: &'static str,
    text: JsonValue,
    key: Option<String>,
    rank: f64,
    subject: String,
    worth: Option<f64>,
    always: bool,
    ev: Option<JsonValue>,
    named: Option<JsonValue>,
    amt: Option<JsonValue>,
) -> Finding {
    let where_part = match key.as_deref() {
        Some(k) if !k.is_empty() => k,
        _ => json_text(&site).unwrap_or(""),
    };
    let id = alert_id(&[group, where_part, &subject]);
    let named_val = named.unwrap_or_else(|| js(subject.clone()));
    let ev_clean = ev.filter(|v| v.as_object().is_some_and(|m| !m.is_empty()));
    let amt_clean = amt.filter(|v| v.as_object().is_some_and(|m| !m.is_empty()));
    Finding {
        level,
        site,
        group,
        text,
        rank,
        named: named_val,
        worth,
        unit: alert_unit(group),
        id,
        site_key: key,
        always,
        ev: ev_clean,
        amt: amt_clean,
    }
}

fn tax_eve(tax: Option<&JsonValue>) -> bool {
    let Some(t) = tax.filter(|v| v.is_object()) else {
        return false;
    };
    if i64_or0(t.get("left")) != 1 || f64_or0(t.get("spend")) <= 0.0 {
        return false;
    }
    let cash = f64_or0(t.get("cash")).max(0.0);
    f64_or0(t.get("saves")) >= (TAX_EVE_SHARE * cash).min(TAX_EVE_FLOOR)
}

fn estate_notes(estate: Option<&JsonValue>) -> Vec<Finding> {
    let Some(est) = estate.filter(|v| is_truthy(Some(*v))) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let empty_rows: Vec<JsonValue> = Vec::new();
    let rows = est
        .get("rows")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty_rows);
    let flagged: Vec<&JsonValue> = rows.iter().filter(|r| is_truthy(r.get("flag"))).collect();
    if !flagged.is_empty() {
        let (gain_mv, gain_f) = sum_nums(flagged.iter().map(|r| r.get("gain")));
        let mut top = flagged.clone();
        top.sort_by(|a, b| {
            let ga = f64_or0(a.get("gain"));
            let gb = f64_or0(b.get("gain"));
            (-ga)
                .total_cmp(&(-gb))
                .then_with(|| str_field(a.get("key")).cmp(str_field(b.get("key"))))
        });
        top.truncate(3);
        let text = if gain_f > 0.0 {
            mv_p(
                "f.rentprice",
                "{n} building priced off its best rent · +{w:$}/day",
                "{n} buildings priced off their best rent · +{w:$}/day",
                vec![("n", MsgVal::Int(flagged.len() as i64)), ("w", gain_mv)],
            )
        } else {
            mv_p(
                "f.rentprice.risk",
                "{n} building priced off its best rent · {w:$}/day",
                "{n} buildings priced off their best rent · {w:$}/day",
                vec![("n", MsgVal::Int(flagged.len() as i64)), ("w", gain_mv)],
            )
        };
        let (_, now_sum) = sum_nums(rows.iter().map(|r| r.get("now")));
        let (_, full_sum) = sum_nums(rows.iter().map(|r| r.get("full")));
        let top_json: Vec<JsonValue> = top
            .into_iter()
            .map(|r| {
                let mut m = Map::new();
                m.insert(
                    "key".to_string(),
                    r.get("key").cloned().unwrap_or(JsonValue::Null),
                );
                m.insert(
                    "address".to_string(),
                    r.get("address").cloned().unwrap_or(JsonValue::Null),
                );
                m.insert(
                    "hood".to_string(),
                    r.get("hood").cloned().unwrap_or(JsonValue::Null),
                );
                let price = match r.get("pending") {
                    Some(p) if !p.is_null() => p.clone(),
                    _ => r.get("price").cloned().unwrap_or(JsonValue::Null),
                };
                m.insert("price".to_string(), price);
                m.insert(
                    "best".to_string(),
                    r.get("best").cloned().unwrap_or(JsonValue::Null),
                );
                m.insert(
                    "gain".to_string(),
                    r.get("gain").cloned().unwrap_or(JsonValue::Null),
                );
                JsonValue::Object(m)
            })
            .collect();
        let mut ev = Map::new();
        ev.insert("now".to_string(), jf(money(now_sum)));
        ev.insert("full".to_string(), jf(money(full_sum)));
        ev.insert("n".to_string(), ji(flagged.len() as i64));
        ev.insert("top".to_string(), JsonValue::Array(top_json));
        out.push(make_finding(
            "info",
            msg_s("f.site.estate", "Real estate", vec![]),
            "rentprice",
            mv_to_json(text),
            None,
            0.0,
            String::new(),
            Some(gain_f),
            false,
            Some(JsonValue::Object(ev)),
            None,
            None,
        ));
    }
    let tax = est.get("tax");
    if tax_eve(tax)
        && let Some(t) = tax
    {
        let n = t.get("pick").and_then(|v| v.as_array()).map_or(0, Vec::len) as i64;
        let text = mv_p(
            "f.taxeve",
            "Tax day tomorrow: buy {n} building for {spend:$}, tax \u{2212}{saves:$}. Cash {cash:$}, {after:$} left after",
            "Tax day tomorrow: buy {n} buildings for {spend:$}, tax \u{2212}{saves:$}. Cash {cash:$}, {after:$} left after",
            vec![
                ("n", MsgVal::Int(n)),
                ("spend", mv_from_opt(t.get("spend"))),
                ("saves", mv_from_opt(t.get("saves"))),
                ("cash", mv_from_opt(t.get("cash"))),
                ("after", mv_from_opt(t.get("after"))),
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
        out.push(make_finding(
            "warn",
            msg_s("f.site.buy", "Buy a building", vec![]),
            "taxeve",
            mv_to_json(text),
            None,
            0.0,
            String::new(),
            None,
            true,
            Some(JsonValue::Object(ev)),
            None,
            None,
        ));
    }
    out
}

fn not_trading_notes(
    businesses: &mut [JsonValue],
    supply: &JsonValue,
    day: i64,
) -> (Vec<Finding>, HashSet<String>) {
    let mut found = Vec::new();
    let mut planned: HashSet<String> = HashSet::new();
    if let Some(links) = supply
        .get("graph")
        .and_then(|g| g.get("links"))
        .and_then(|l| l.as_array())
    {
        for link in links {
            if let Some(to) = link.get("to").and_then(|v| v.as_str()) {
                planned.insert(to.to_string());
            }
        }
    }
    if let Some(ws) = supply.get("wholesaleShops").and_then(|v| v.as_array()) {
        for sv in ws {
            if let Some(s) = opt_usize(Some(sv))
                && s < businesses.len()
                && let Some(k) = businesses[s].get("key").and_then(|v| v.as_str())
            {
                planned.insert(k.to_string());
            }
        }
    }

    let mut silent: HashSet<String> = HashSet::new();
    for b in businesses.iter_mut() {
        let status = str_field(b.get("status")).to_string();
        let type_slug = str_field(b.get("typeSlug")).to_string();
        let closed = is_truthy(b.get("closed"));
        let ee_forced = b
            .get("economyExpansion")
            .and_then(|e| e.get("connectivityForcedClosed"))
            .is_some_and(|v| is_truthy(Some(v)));
        let key = str_field(b.get("key")).to_string();
        let name = str_field(b.get("name")).to_string();
        let rent_val = b.get("rent").cloned().unwrap_or(ji(0));
        let rent_f = f64_or0(Some(&rent_val));

        if (status == "office" || type_slug == "ba:businesstype_headquarters")
            && closed
            && ee_forced
        {
            silent.insert(key.clone());
            if let Some(obj) = b.as_object_mut() {
                obj.insert(
                    "notTrading".to_string(),
                    JsonValue::Array(vec![js("closed")]),
                );
            }
            let text = mv_s(
                "f.ee.internet",
                "{site} is closed by Economy Expansion: no internet plan; choose an internet plan to reopen it.",
                vec![("site", MsgVal::Str(name.clone()))],
            );
            found.push(make_finding(
                "critical",
                js(name),
                "notrading",
                mv_to_json(text),
                Some(key),
                0.0,
                String::new(),
                Some(rent_f),
                true,
                None,
                None,
                None,
            ));
            continue;
        }

        let revenue_nonzero = is_truthy(b.get("revenue"));
        let opened = i64_or0(b.get("opened"));
        if !matches!(status.as_str(), "retail" | "office")
            || revenue_nonzero
            || day - opened > NEW_SITE_DAYS
        {
            continue;
        }
        let office = status == "office";
        silent.insert(key.clone());

        let mut priced_count = 0usize;
        let mut shelved_count = 0usize;
        let mut stocked_count = 0usize;
        if let Some(lines) = b.get("lines").and_then(|v| v.as_array()) {
            for l in lines {
                if f64_or0(l.get("price")) > 0.0 {
                    priced_count += 1;
                    if !is_truthy(l.get("issued")) {
                        shelved_count += 1;
                        if f64_or0(l.get("units")) > 0.0 {
                            stocked_count += 1;
                        }
                    }
                }
            }
        }
        let mut failed: Vec<JsonValue> = Vec::new();
        let mut reasons: Vec<MsgVal> = Vec::new();
        if closed {
            failed.push(js("closed"));
            reasons.push(mv_s("f.notrading.closed", "temporarily closed", vec![]));
        }
        if i64_or0(b.get("staff")) == 0 {
            failed.push(js("staff"));
            reasons.push(mv_s("f.notrading.staff", "no staff", vec![]));
        }
        if priced_count == 0 {
            failed.push(js("prices"));
            reasons.push(mv_s("f.notrading.prices", "no prices set", vec![]));
        } else if !office && shelved_count > 0 && stocked_count == 0 {
            failed.push(js("stock"));
            reasons.push(mv_s("f.notrading.stock", "no stock", vec![]));
        } else if !office && stocked_count * 2 < shelved_count {
            failed.push(js("shelves"));
            reasons.push(mv_s(
                "f.notrading.shelves",
                "{n} of {of} shelves bare",
                vec![
                    ("n", MsgVal::Int((shelved_count - stocked_count) as i64)),
                    ("of", MsgVal::Int(shelved_count as i64)),
                ],
            ));
        }
        if !office && (shelved_count > 0 || priced_count == 0) && !planned.contains(&key) {
            failed.push(js("plan"));
            reasons.push(mv_s("f.notrading.plan", "no delivery plan", vec![]));
        }
        if let Some(obj) = b.as_object_mut() {
            obj.insert("notTrading".to_string(), JsonValue::Array(failed));
        }
        if reasons.is_empty() {
            reasons.push(if office || shelved_count == 0 {
                mv_s(
                    "f.notrading.ready.office",
                    "staffed and priced, no trading day booked yet",
                    vec![],
                )
            } else {
                mv_s(
                    "f.notrading.ready",
                    "staffed and stocked, no trading day booked yet",
                    vec![],
                )
            });
        }
        let opened_mv = mv_from_opt(b.get("opened"));
        let text = mv_s(
            "f.notrading",
            "{site} opened day {day}, not trading yet: {reasons}, ${rent:,.0f}/day rent",
            vec![
                ("site", MsgVal::Str(name.clone())),
                ("day", opened_mv),
                ("reasons", msg_list(reasons)),
                ("rent", MsgVal::from_json(&rent_val)),
            ],
        );
        found.push(make_finding(
            "critical",
            js(name),
            "notrading",
            mv_to_json(text),
            Some(key),
            0.0,
            String::new(),
            Some(rent_f),
            true,
            None,
            None,
            None,
        ));
    }
    (found, silent)
}

fn site_notes(businesses: &[JsonValue], silent: &HashSet<String>) -> Vec<Finding> {
    let mut found = Vec::new();
    let vacant: Vec<&JsonValue> = businesses
        .iter()
        .filter(|b| str_field(b.get("status")) == "vacant")
        .collect();
    if !vacant.is_empty() {
        let (rent_mv, rent_f) = sum_nums(vacant.iter().map(|b| b.get("rent")));
        let n = vacant.len() as i64;
        let site = mv_p(
            "f.site.leases",
            "{n} lease",
            "{n} leases",
            vec![("n", MsgVal::Int(n))],
        );
        let text = mv_p(
            "f.vacant",
            "{n} vacant lease costing ${rent:,.0f}/day in rent",
            "{n} vacant leases costing ${rent:,.0f}/day in rent",
            vec![("n", MsgVal::Int(n)), ("rent", rent_mv)],
        );
        found.push(make_finding(
            "warn",
            mv_to_json(site),
            "vacant",
            mv_to_json(text),
            None,
            0.0,
            String::new(),
            Some(rent_f),
            false,
            None,
            None,
            None,
        ));
    }

    for b in businesses {
        let status = str_field(b.get("status"));
        let key = str_field(b.get("key"));
        if status == "vacant" || silent.contains(key) {
            continue;
        }
        let name = str_field(b.get("name"));
        let profit = f64_or0(b.get("profit"));
        if profit < 0.0 && !is_truthy(b.get("costCentre")) {
            let (w_mv, w_f) = abs_num(b.get("profit"));
            let text = mv_s("f.loss", "Lost {w:$} yesterday", vec![("w", w_mv)]);
            found.push(make_finding(
                if profit < -1000.0 { "critical" } else { "warn" },
                js(name),
                "loss",
                mv_to_json(text),
                Some(key.to_string()),
                0.0,
                String::new(),
                Some(w_f),
                false,
                None,
                None,
                None,
            ));
        }
        if matches!(status, "retail" | "office") && i64_or0(b.get("staff")) == 0 {
            found.push(make_finding(
                "critical",
                js(name),
                "staff",
                msg_s("f.staff.none", "No staff assigned", vec![]),
                Some(key.to_string()),
                0.0,
                String::new(),
                None,
                true,
                None,
                None,
                None,
            ));
        }
        if let Some(sat) = b.get("satisfaction").and_then(|s| s.get("overall"))
            && !sat.is_null()
            && is_truthy(b.get("customers"))
            && f64_or0(Some(sat)) < 80.0
        {
            let text = mv_s(
                "f.satisfaction",
                "Customer satisfaction at {n}%",
                vec![("n", MsgVal::from_json(sat))],
            );
            found.push(make_finding(
                "warn",
                js(name),
                "satisfaction",
                mv_to_json(text),
                Some(key.to_string()),
                0.0,
                String::new(),
                None,
                false,
                None,
                None,
                Some(amt_val(sat.clone(), "satisfied", None, "%", 0)),
            ));
        }
        if is_truthy(b.get("missingUniformLocker")) {
            found.push(make_finding(
                "warn",
                js(name),
                "uniform",
                msg_s(
                    "f.uniform.locker",
                    "No uniform locker installed; add one to manage employee uniforms",
                    vec![],
                ),
                Some(key.to_string()),
                0.0,
                String::new(),
                None,
                true,
                None,
                None,
                None,
            ));
        } else if let Some(gaps) = b.get("uniformGaps").and_then(|v| v.as_array())
            && !gaps.is_empty()
        {
            let empty_skills: Vec<JsonValue> = Vec::new();
            let skills = b
                .get("uniformGapSkills")
                .and_then(|v| v.as_array())
                .unwrap_or(&empty_skills);
            let role_items: Vec<MsgVal> = gaps
                .iter()
                .enumerate()
                .map(|(i, role)| {
                    let skill = skills.get(i).and_then(|v| v.as_str());
                    MsgVal::Str(tok(skill, role.as_str()))
                })
                .collect();
            let text = mv_s(
                "f.uniform.gaps",
                "No uniform set for {roles}; customers judge every role staffed at a station here",
                vec![("roles", msg_list(role_items))],
            );
            found.push(make_finding(
                "warn",
                js(name),
                "uniform",
                mv_to_json(text),
                Some(key.to_string()),
                0.0,
                String::new(),
                None,
                true,
                None,
                None,
                None,
            ));
        }
        if let Some(amenities) = b.get("missingAmenities").and_then(|v| v.as_array()) {
            for slug_v in amenities {
                if let Some(slug) = slug_v.as_str()
                    && let Some((group, text)) = amenity_demand(slug)
                {
                    found.push(make_finding(
                        "warn",
                        js(name),
                        group,
                        text,
                        Some(key.to_string()),
                        0.0,
                        String::new(),
                        None,
                        true,
                        None,
                        None,
                        None,
                    ));
                }
            }
        }
    }
    found
}

fn job_demand_notes(businesses: &[JsonValue]) -> Vec<Finding> {
    let mut found = Vec::new();
    let empty: Vec<JsonValue> = Vec::new();
    for b in businesses {
        if str_field(b.get("status")) == "vacant" {
            continue;
        }
        let demands = b
            .get("staffDemands")
            .and_then(|v| v.as_array())
            .unwrap_or(&empty);
        let wants: Vec<&JsonValue> = demands
            .iter()
            .filter(|d| !is_truthy(d.get("company")))
            .collect();
        let quitting = i64_or0(b.get("quitWarnings"));
        let (count_val, shown): (JsonValue, Vec<&JsonValue>) =
            if quitting != 0 && !demands.is_empty() {
                (
                    b.get("staffLackingAny").cloned().unwrap_or(ji(0)),
                    demands.iter().collect(),
                )
            } else if !wants.is_empty() {
                (b.get("staffLacking").cloned().unwrap_or(ji(0)), wants)
            } else {
                continue;
            };
        let mut items = Vec::with_capacity(shown.len());
        for d in shown {
            let mut why = if is_truthy(d.get("company")) {
                mv_s("f.jobdemand.company", "company-wide", vec![])
            } else {
                demand_priority(i64_or0(d.get("priority")))
            };
            if let Some(over) = worked_over(d) {
                why = mv_s(
                    "f.jobdemand.why",
                    "{priority}, {over}",
                    vec![("priority", why), ("over", over)],
                );
            }
            items.push(mv_s(
                "f.jobdemand.item",
                "{demand} for {n} ({why})",
                vec![
                    (
                        "demand",
                        MsgVal::Str(tok(
                            d.get("slug").and_then(|v| v.as_str()),
                            d.get("demand").and_then(|v| v.as_str()),
                        )),
                    ),
                    ("n", mv_from_opt(d.get("count"))),
                    ("why", why),
                ],
            ));
        }
        let text = if quitting != 0 {
            mv_p(
                "f.jobdemand.quit",
                "{count} staff with unmet demands: {demands}; {n} of them has warned they will quit",
                "{count} staff with unmet demands: {demands}; {n} of them have warned they will quit",
                vec![
                    ("count", MsgVal::from_json(&count_val)),
                    ("demands", msg_list(items)),
                    ("n", MsgVal::Int(quitting)),
                ],
            )
        } else {
            mv_p(
                "f.jobdemand",
                "{n} staff member with unmet demands: {demands}",
                "{n} staff with unmet demands: {demands}",
                vec![
                    ("n", MsgVal::from_json(&count_val)),
                    ("demands", msg_list(items)),
                ],
            )
        };
        found.push(make_finding(
            if quitting != 0 { "critical" } else { "warn" },
            js(str_field(b.get("name"))),
            "jobdemand",
            mv_to_json(text),
            Some(str_field(b.get("key")).to_string()),
            0.0,
            String::new(),
            None,
            true,
            None,
            None,
            Some(amt_val(count_val, "staff", None, "", 0)),
        ));
    }
    found
}

fn company_demand_notes(businesses: &[JsonValue]) -> Vec<Finding> {
    struct CoDemand {
        slug: String,
        demand: String,
        priority: i64,
        count: i64,
    }
    let mut found = Vec::new();
    let mut company: Vec<CoDemand> = Vec::new();
    let mut by_slug: HashMap<String, usize> = HashMap::new();
    let mut lacking: i64 = 0;

    for b in businesses {
        if str_field(b.get("status")) == "vacant" {
            continue;
        }
        lacking += i64_or0(b.get("staffLackingCompany"));
        if let Some(demands) = b.get("staffDemands").and_then(|v| v.as_array()) {
            for d in demands {
                if is_truthy(d.get("company")) {
                    let slug = str_field(d.get("slug")).to_string();
                    let count = i64_or0(d.get("count"));
                    if let Some(&idx) = by_slug.get(&slug) {
                        company[idx].count += count;
                    } else {
                        by_slug.insert(slug.clone(), company.len());
                        company.push(CoDemand {
                            slug,
                            demand: str_field(d.get("demand")).to_string(),
                            priority: i64_or0(d.get("priority")),
                            count,
                        });
                    }
                }
            }
        }
    }

    if !company.is_empty() {
        company.sort_by(|a, b| {
            (-a.priority)
                .cmp(&(-b.priority))
                .then_with(|| (-a.count).cmp(&(-b.count)))
                .then_with(|| a.demand.cmp(&b.demand))
        });
        let insured = company.iter().any(|d| is_insurance_demand(&d.slug));
        let demands = msg_list(
            company
                .iter()
                .map(|d| {
                    mv_s(
                        "f.companydemand.item",
                        "{demand} for {n}",
                        vec![
                            (
                                "demand",
                                MsgVal::Str(tok(
                                    if d.slug.is_empty() {
                                        None
                                    } else {
                                        Some(d.slug.as_str())
                                    },
                                    Some(d.demand.as_str()),
                                )),
                            ),
                            ("n", MsgVal::Int(d.count)),
                        ],
                    )
                })
                .collect(),
        );
        let text = if insured {
            mv_p(
                "f.companydemand.insurance",
                "{n} staff member with unmet demands: {demands}. Health insurance comes through an HR manager's plan",
                "{n} staff with unmet demands: {demands}. Health insurance comes through an HR manager's plan",
                vec![("n", MsgVal::Int(lacking)), ("demands", demands)],
            )
        } else {
            mv_p(
                "f.companydemand",
                "{n} staff member with unmet demands: {demands}",
                "{n} staff with unmet demands: {demands}",
                vec![("n", MsgVal::Int(lacking)), ("demands", demands)],
            )
        };
        found.push(make_finding(
            "warn",
            msg_s("f.site.company", "Company", vec![]),
            "companydemand",
            mv_to_json(text),
            None,
            0.0,
            String::new(),
            None,
            true,
            None,
            None,
            Some(amt_val(ji(lacking), "staff", None, "", 0)),
        ));
    }
    found
}

fn json_set_key(v: &JsonValue) -> String {
    match v {
        JsonValue::String(s) => format!("s:{s}"),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                format!("i:{i}")
            } else {
                format!("f:{}", n.as_f64().unwrap_or(0.0).to_bits())
            }
        }
        JsonValue::Bool(b) => format!("b:{b}"),
        JsonValue::Null => "null".to_string(),
        other => other.to_string(),
    }
}

fn promotion_notes(
    businesses: &[JsonValue],
    silent: &HashSet<String>,
    agencies: &[JsonValue],
) -> Vec<Finding> {
    let mut found = Vec::new();
    let mut raised: Vec<&JsonValue> = Vec::new();
    let mut saved: Vec<&JsonValue> = Vec::new();
    let mut unplanned: Vec<&JsonValue> = Vec::new();
    let mut capped: Vec<&JsonValue> = Vec::new();

    let gain = |b: &JsonValue| -> f64 {
        let p = b.get("marketingPlan").unwrap();
        f64_or0(p.get("promotionPlan")) - f64_or0(p.get("promotionNow"))
    };

    for b in businesses {
        let status = str_field(b.get("status"));
        let key = str_field(b.get("key"));
        let Some(p) = b.get("marketingPlan").filter(|v| is_truthy(Some(*v))) else {
            continue;
        };
        if !matches!(status, "retail" | "office") || silent.contains(key) {
            continue;
        }
        match p.get("on") {
            None | Some(JsonValue::Null) => {
                if is_truthy(p.get("visit"))
                    && f64_or0(p.get("promotionNow")) < (PROMOTION_CAP as f64)
                {
                    unplanned.push(b);
                }
            }
            Some(on_v) => {
                let on_set: HashSet<String> = on_v
                    .as_array()
                    .map(|a| a.iter().map(json_set_key).collect())
                    .unwrap_or_default();
                let was_set: HashSet<String> = p
                    .get("was")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().map(json_set_key).collect())
                    .unwrap_or_default();
                if on_set != was_set {
                    if gain(b) > 0.0 || f64_or0(p.get("costPlan")) > f64_or0(p.get("costNow")) {
                        raised.push(b);
                    } else {
                        saved.push(b);
                    }
                } else if is_truthy(p.get("visitRaises"))
                    && f64_or0(p.get("promotionPlan")) < (PROMOTION_CAP as f64)
                    && f64_or0(p.get("promotionNow")) < (PROMOTION_CAP as f64)
                {
                    capped.push(b);
                }
            }
        }
    }

    let sites_of = |count: usize| -> JsonValue {
        mv_to_json(mv_p(
            "f.site.sites",
            "{n} site",
            "{n} sites",
            vec![("n", MsgVal::Int(count as i64))],
        ))
    };

    if !raised.is_empty() {
        raised.sort_by(|a, b| {
            (-gain(a))
                .total_cmp(&(-gain(b)))
                .then_with(|| str_field(a.get("name")).cmp(str_field(b.get("name"))))
        });
        let (extra_mv, extra_f) = {
            let mut all_int = true;
            let mut sum_i = 0i64;
            let mut sum_f = 0.0f64;
            let mut comp_f = 0.0f64;
            for b in &raised {
                let p = b.get("marketingPlan").unwrap();
                let (_, _, df) = sub_two_nums(p.get("costPlan"), p.get("costNow"));
                if let (Some(a), Some(c)) = (
                    p.get("costPlan").and_then(|v| v.as_i64()),
                    p.get("costNow").and_then(|v| v.as_i64()),
                ) {
                    sum_i += a - c;
                } else {
                    all_int = false;
                }
                neumaier_add(&mut sum_f, &mut comp_f, df);
            }
            if all_int {
                (MsgVal::Int(sum_i), sum_i as f64)
            } else {
                let total = sum_f + comp_f;
                (MsgVal::Float(total), total)
            }
        };
        let n = raised.len();
        let site = str_field(raised[0].get("name"));
        let top_val = raised[0]
            .get("marketingPlan")
            .and_then(|p| p.get("promotionPlan"))
            .cloned()
            .unwrap_or(ji(0));
        let top_mv = MsgVal::from_json(&top_val);

        let site_items: Vec<MsgVal> = raised
            .iter()
            .map(|b| {
                let p = b.get("marketingPlan").unwrap();
                let bname = str_field(b.get("name")).to_string();
                if gain(b) > 0.0 {
                    mv_s(
                        "f.promotion.item.gain",
                        "{site} {a}% \u{2192} {b}%",
                        vec![
                            ("site", MsgVal::Str(bname)),
                            ("a", mv_from_opt(p.get("promotionNow"))),
                            ("b", mv_from_opt(p.get("promotionPlan"))),
                        ],
                    )
                } else {
                    mv_s(
                        "f.promotion.item.save",
                        "{site} {a:$} \u{2192} {b:$}/day",
                        vec![
                            ("site", MsgVal::Str(bname)),
                            ("a", mv_from_opt(p.get("costNow"))),
                            ("b", mv_from_opt(p.get("costPlan"))),
                        ],
                    )
                }
            })
            .collect();
        let sites = msg_list(site_items);
        let text = if n == 1 {
            if extra_f < 0.0 {
                mv_s(
                    "f.promotion.reach.less.one",
                    "{site} can reach {p}% promotion for less",
                    vec![("site", MsgVal::Str(site.to_string())), ("p", top_mv)],
                )
            } else if extra_f > 0.0 {
                mv_s(
                    "f.promotion.reach.more.one",
                    "{site} can reach {p}% promotion for {w:$}/day more",
                    vec![
                        ("site", MsgVal::Str(site.to_string())),
                        ("p", top_mv),
                        ("w", extra_mv),
                    ],
                )
            } else {
                mv_s(
                    "f.promotion.reach.one",
                    "{site} can reach {p}% promotion",
                    vec![("site", MsgVal::Str(site.to_string())), ("p", top_mv)],
                )
            }
        } else if raised.iter().all(|b| {
            f64_or0(b.get("marketingPlan").and_then(|p| p.get("promotionPlan")))
                >= (PROMOTION_CAP as f64)
        }) {
            if extra_f < 0.0 {
                mv_s(
                    "f.promotion.reach.less.many",
                    "{n} sites can reach 100% promotion for less: {sites}",
                    vec![("n", MsgVal::Int(n as i64)), ("sites", sites)],
                )
            } else if extra_f > 0.0 {
                mv_s(
                    "f.promotion.reach.more.many",
                    "{n} sites can reach 100% promotion for {w:$}/day more: {sites}",
                    vec![
                        ("n", MsgVal::Int(n as i64)),
                        ("w", extra_mv),
                        ("sites", sites),
                    ],
                )
            } else {
                mv_s(
                    "f.promotion.reach.many",
                    "{n} sites can reach 100% promotion: {sites}",
                    vec![("n", MsgVal::Int(n as i64)), ("sites", sites)],
                )
            }
        } else if extra_f < 0.0 {
            mv_s(
                "f.promotion.gain.less.many",
                "{n} sites can gain promotion for less: {sites}",
                vec![("n", MsgVal::Int(n as i64)), ("sites", sites)],
            )
        } else if extra_f > 0.0 {
            mv_s(
                "f.promotion.gain.more.many",
                "{n} sites can gain promotion for {w:$}/day more: {sites}",
                vec![
                    ("n", MsgVal::Int(n as i64)),
                    ("w", extra_mv),
                    ("sites", sites),
                ],
            )
        } else {
            mv_s(
                "f.promotion.gain.many",
                "{n} sites can gain promotion: {sites}",
                vec![("n", MsgVal::Int(n as i64)), ("sites", sites)],
            )
        };
        let max_gain = raised
            .iter()
            .map(|b| gain(b))
            .fold(f64::NEG_INFINITY, f64::max);
        let level = if raised.iter().any(|b| gain(b) >= (PROMOTION_GAP as f64)) {
            "warn"
        } else {
            "info"
        };
        found.push(make_finding(
            level,
            if n == 1 { js(site) } else { sites_of(n) },
            "promotion",
            mv_to_json(text),
            if n == 1 {
                Some(str_field(raised[0].get("key")).to_string())
            } else {
                None
            },
            -max_gain,
            "mix-raise".to_string(),
            None,
            true,
            None,
            None,
            Some(amt_val(top_val, "promotion", None, "%", 0)),
        ));
    }

    if !saved.is_empty() {
        saved.sort_by(|a, b| {
            let da = {
                let p = a.get("marketingPlan").unwrap();
                f64_or0(p.get("costPlan")) - f64_or0(p.get("costNow"))
            };
            let db = {
                let p = b.get("marketingPlan").unwrap();
                f64_or0(p.get("costPlan")) - f64_or0(p.get("costNow"))
            };
            da.total_cmp(&db)
                .then_with(|| str_field(a.get("name")).cmp(str_field(b.get("name"))))
        });
        let (w_mv, w_f) = {
            let mut all_int = true;
            let mut sum_i = 0i64;
            let mut sum_f = 0.0f64;
            let mut comp_f = 0.0f64;
            for b in &saved {
                let p = b.get("marketingPlan").unwrap();
                let (_, _, df) = sub_two_nums(p.get("costNow"), p.get("costPlan"));
                if let (Some(a), Some(c)) = (
                    p.get("costNow").and_then(|v| v.as_i64()),
                    p.get("costPlan").and_then(|v| v.as_i64()),
                ) {
                    sum_i += a - c;
                } else {
                    all_int = false;
                }
                neumaier_add(&mut sum_f, &mut comp_f, df);
            }
            if all_int {
                (MsgVal::Int(sum_i), sum_i as f64)
            } else {
                let total = sum_f + comp_f;
                (MsgVal::Float(total), total)
            }
        };
        let one = saved.len() == 1;
        let text = if one {
            mv_s(
                "f.promotion.save.one",
                "{site} can save {w:$}/day at the same promotion",
                vec![
                    (
                        "site",
                        MsgVal::Str(str_field(saved[0].get("name")).to_string()),
                    ),
                    ("w", w_mv),
                ],
            )
        } else {
            let items: Vec<MsgVal> = saved
                .iter()
                .map(|b| {
                    let p = b.get("marketingPlan").unwrap();
                    mv_s(
                        "f.promotion.item.save",
                        "{site} {a:$} \u{2192} {b:$}/day",
                        vec![
                            ("site", MsgVal::Str(str_field(b.get("name")).to_string())),
                            ("a", mv_from_opt(p.get("costNow"))),
                            ("b", mv_from_opt(p.get("costPlan"))),
                        ],
                    )
                })
                .collect();
            mv_s(
                "f.promotion.save.many",
                "{n} sites can save {w:$}/day at the same promotion: {sites}",
                vec![
                    ("n", MsgVal::Int(saved.len() as i64)),
                    ("w", w_mv),
                    ("sites", msg_list(items)),
                ],
            )
        };
        found.push(make_finding(
            "info",
            if one {
                js(str_field(saved[0].get("name")))
            } else {
                sites_of(saved.len())
            },
            "promotion",
            mv_to_json(text),
            if one {
                Some(str_field(saved[0].get("key")).to_string())
            } else {
                None
            },
            0.0,
            "mix-save".to_string(),
            None,
            true,
            None,
            None,
            Some(amt_val(shown_f64(w_f, 0), "/day", None, "$", 0)),
        ));
    }

    let mut by_key: HashMap<&str, &str> = HashMap::new();
    for a in agencies {
        if let Some(k) = a.get("key").and_then(|v| v.as_str()) {
            by_key.insert(k, str_field(a.get("name")));
        }
    }
    let agencies_of = |group: &[&JsonValue]| -> MsgVal {
        let mut keys: BTreeSet<&str> = BTreeSet::new();
        for b in group {
            if let Some(visit) = b
                .get("marketingPlan")
                .and_then(|p| p.get("visit"))
                .and_then(|v| v.as_array())
            {
                for k in visit {
                    if let Some(ks) = k.as_str() {
                        keys.insert(ks);
                    }
                }
            }
        }
        msg_list(
            keys.into_iter()
                .map(|k| {
                    let name = by_key.get(k).copied().unwrap_or("");
                    MsgVal::Str(if name.is_empty() {
                        k.to_string()
                    } else {
                        name.to_string()
                    })
                })
                .collect(),
        )
    };

    if !unplanned.is_empty() {
        let one = unplanned.len() == 1;
        let text = mv_s(
            "f.promotion.visit",
            "Visit {agencies} once: no campaign can be set at {sites} before that",
            vec![
                ("agencies", agencies_of(&unplanned)),
                (
                    "sites",
                    msg_list(
                        unplanned
                            .iter()
                            .map(|b| MsgVal::Str(str_field(b.get("name")).to_string()))
                            .collect(),
                    ),
                ),
            ],
        );
        found.push(make_finding(
            "info",
            if one {
                js(str_field(unplanned[0].get("name")))
            } else {
                sites_of(unplanned.len())
            },
            "promotion",
            mv_to_json(text),
            if one {
                Some(str_field(unplanned[0].get("key")).to_string())
            } else {
                None
            },
            0.0,
            "visit-first".to_string(),
            None,
            true,
            None,
            None,
            None,
        ));
    }

    if !capped.is_empty() {
        let one = capped.len() == 1;
        let text = mv_s(
            "f.promotion.visit.more",
            "Visit {agencies} once to raise promotion at {sites}",
            vec![
                ("agencies", agencies_of(&capped)),
                (
                    "sites",
                    msg_list(
                        capped
                            .iter()
                            .map(|b| MsgVal::Str(str_field(b.get("name")).to_string()))
                            .collect(),
                    ),
                ),
            ],
        );
        found.push(make_finding(
            "info",
            if one {
                js(str_field(capped[0].get("name")))
            } else {
                sites_of(capped.len())
            },
            "promotion",
            mv_to_json(text),
            if one {
                Some(str_field(capped[0].get("key")).to_string())
            } else {
                None
            },
            0.0,
            "visit-more".to_string(),
            None,
            true,
            None,
            None,
            None,
        ));
    }
    found
}

fn hype_notes(hype: &[JsonValue], grids: &[JsonValue]) -> Vec<Finding> {
    let mut found = Vec::new();
    let mut grid_of: HashMap<&str, &JsonValue> = HashMap::new();
    for g in grids {
        if let Some(k) = g.get("key").and_then(|v| v.as_str()) {
            grid_of.insert(k, g);
        }
    }

    let full_hours = |key: &str| -> i64 {
        let Some(grid) = grid_of.get(key) else {
            return 0;
        };
        let Some(thin) = grid.get("thin").and_then(|v| v.as_array()) else {
            return 0;
        };
        let Some(customers) = grid.get("customers").and_then(|v| v.as_array()) else {
            return 0;
        };
        let Some(effective) = grid.get("effective").and_then(|v| v.as_array()) else {
            return 0;
        };
        let mut count = 0i64;
        for wd in 0..7 {
            if thin.get(wd).is_some_and(|v| is_truthy(Some(v))) {
                continue;
            }
            let Some(c_row) = customers.get(wd).and_then(|v| v.as_array()) else {
                continue;
            };
            let Some(e_row) = effective.get(wd).and_then(|v| v.as_array()) else {
                continue;
            };
            for hour in 0..24 {
                let Some(c) = c_row.get(hour).and_then(|v| v.as_f64()) else {
                    continue;
                };
                let e = f64_or0(e_row.get(hour));
                if e != 0.0 && c >= e * HYPE_TIGHT {
                    count += 1;
                }
            }
        }
        count
    };

    let mut by_top: Vec<(&JsonValue, Vec<&JsonValue>)> = Vec::new();
    let mut top_idx: HashMap<String, usize> = HashMap::new();
    for wave in hype {
        let Some(sites) = wave.get("sites").and_then(|v| v.as_array()) else {
            continue;
        };
        if sites.is_empty() {
            continue;
        }
        let mut best_site = &sites[0];
        let mut best_rev = f64_or0(best_site.get("revenue"));
        for s in &sites[1..] {
            let rev = f64_or0(s.get("revenue"));
            if rev > best_rev {
                best_rev = rev;
                best_site = s;
            }
        }
        let k = str_field(best_site.get("key")).to_string();
        if let Some(&idx) = top_idx.get(&k) {
            by_top[idx].1.push(wave);
        } else {
            top_idx.insert(k, by_top.len());
            by_top.push((best_site, vec![wave]));
        }
    }

    for (top, mut waves) in by_top {
        waves.sort_by_key(|w| i64_or0(w.get("daysLeft")));
        let soonest = i64_or0(waves[0].get("daysLeft"));
        let lines = if waves.len() == 1 {
            let left = i64_or0(waves[0].get("daysLeft"));
            let n = i64_or0(waves[0].get("count"));
            if left <= 0 {
                mv_p(
                    "f.hype.lines.today",
                    "{n} line ends today",
                    "{n} lines ends today",
                    vec![("n", MsgVal::Int(n))],
                )
            } else if left == 1 {
                mv_p(
                    "f.hype.lines.tomorrow",
                    "{n} line ends tomorrow",
                    "{n} lines ends tomorrow",
                    vec![("n", MsgVal::Int(n))],
                )
            } else {
                mv_p(
                    "f.hype.lines.left",
                    "{n} line has {days} days left",
                    "{n} lines has {days} days left",
                    vec![("n", MsgVal::Int(n)), ("days", MsgVal::Int(left))],
                )
            }
        } else {
            let mut parts = Vec::with_capacity(waves.len());
            let mut total_count = 0i64;
            for (i, wave) in waves.iter().enumerate() {
                let left = i64_or0(wave.get("daysLeft"));
                let n = i64_or0(wave.get("count"));
                total_count += n;
                if left <= 0 {
                    parts.push(mv_p(
                        "f.hype.part.today",
                        "{n} ends today",
                        "{n} end today",
                        vec![("n", MsgVal::Int(n))],
                    ));
                } else if left == 1 {
                    parts.push(mv_p(
                        "f.hype.part.tomorrow",
                        "{n} ends tomorrow",
                        "{n} end tomorrow",
                        vec![("n", MsgVal::Int(n))],
                    ));
                } else if i == 0 {
                    parts.push(mv_p(
                        "f.hype.part.first",
                        "{n} ends in {days} days",
                        "{n} end in {days} days",
                        vec![("n", MsgVal::Int(n)), ("days", MsgVal::Int(left))],
                    ));
                } else {
                    parts.push(mv_p(
                        "f.hype.part.later",
                        "{n} in {days} days",
                        "{n} in {days} days",
                        vec![("n", MsgVal::Int(n)), ("days", MsgVal::Int(left))],
                    ));
                }
            }
            mv_s(
                "f.hype.lines.waves",
                "{n} lines ({waves})",
                vec![("n", MsgVal::Int(total_count)), ("waves", msg_list(parts))],
            )
        };

        let one = waves.len() == 1;
        let hood_slug = waves[0].get("hood").and_then(|v| v.as_str());
        let hood_lbl = hood_label(hood_slug, "");
        let hood = MsgVal::Str(tok(hood_slug, Some(hood_lbl.as_str())));
        let top_key = str_field(top.get("key"));
        let top_name = str_field(top.get("name"));
        let full = full_hours(top_key);

        let mut earliest_wave = waves[0];
        let mut earliest_day = i64_or0(earliest_wave.get("startDay"));
        for w in &waves[1..] {
            let sd = i64_or0(w.get("startDay"));
            if sd < earliest_day {
                earliest_day = sd;
                earliest_wave = w;
            }
        }
        let base = earliest_wave
            .get("baseline")
            .filter(|v| is_truthy(Some(*v)));
        if let Some(base_obj) = base {
            let (diff_mv, _, diff_f) = sub_two_nums(top.get("revenue"), base_obj.get("revenue"));
            let (drop_mv, drop_f) = if diff_f < 0.0 {
                (MsgVal::Int(0), 0.0)
            } else {
                (diff_mv, diff_f)
            };
            let said_tail = vec![
                ("hood", hood),
                ("lines", lines),
                ("site", MsgVal::Str(top_name.to_string())),
                ("revenue", mv_from_opt(top.get("revenue"))),
                ("base", mv_from_opt(base_obj.get("revenue"))),
                ("basis", mv_from_opt(base_obj.get("basis"))),
                ("drop", drop_mv),
            ];
            let text = if full != 0 && one {
                let mut params = Vec::with_capacity(8);
                params.push(("n", MsgVal::Int(full)));
                params.extend(said_tail);
                mv_p(
                    "f.hype.wave.full",
                    "{hood} hype on {lines}; {site} does ${revenue:,.0f}/day under it against ${base:,.0f} for {basis}; about ${drop:,.0f}/day of revenue rides on the wave. It already runs within 10% of capacity for {n} hour of a normal week, so the door is turning part of the wave away.",
                    "{hood} hype on {lines}; {site} does ${revenue:,.0f}/day under it against ${base:,.0f} for {basis}; about ${drop:,.0f}/day of revenue rides on the wave. It already runs within 10% of capacity for {n} hours of a normal week, so the door is turning part of the wave away.",
                    params,
                )
            } else if full != 0 {
                let mut params = Vec::with_capacity(8);
                params.push(("n", MsgVal::Int(full)));
                params.extend(said_tail);
                mv_p(
                    "f.hype.waves.full",
                    "{hood} hype on {lines}; {site} does ${revenue:,.0f}/day under it against ${base:,.0f} for {basis}; about ${drop:,.0f}/day of revenue rides on the waves. It already runs within 10% of capacity for {n} hour of a normal week, so the door is turning part of the waves away.",
                    "{hood} hype on {lines}; {site} does ${revenue:,.0f}/day under it against ${base:,.0f} for {basis}; about ${drop:,.0f}/day of revenue rides on the waves. It already runs within 10% of capacity for {n} hours of a normal week, so the door is turning part of the waves away.",
                    params,
                )
            } else if one {
                mv_s(
                    "f.hype.wave",
                    "{hood} hype on {lines}; {site} does ${revenue:,.0f}/day under it against ${base:,.0f} for {basis}; about ${drop:,.0f}/day of revenue rides on the wave.",
                    said_tail,
                )
            } else {
                mv_s(
                    "f.hype.waves",
                    "{hood} hype on {lines}; {site} does ${revenue:,.0f}/day under it against ${base:,.0f} for {basis}; about ${drop:,.0f}/day of revenue rides on the waves.",
                    said_tail,
                )
            };
            found.push(make_finding(
                if soonest <= 2 { "critical" } else { "warn" },
                js(top_name),
                "hype",
                mv_to_json(text),
                Some(top_key.to_string()),
                0.0,
                String::new(),
                Some(drop_f),
                false,
                None,
                None,
                None,
            ));
        } else {
            let said = vec![
                ("hood", hood),
                ("lines", lines),
                ("site", MsgVal::Str(top_name.to_string())),
                ("revenue", mv_from_opt(top.get("revenue"))),
            ];
            let text = if one {
                mv_s(
                    "f.hype.nobase",
                    "{hood} hype on {lines}; {site} does ${revenue:,.0f}/day under it. There is no shop of the same kind trading without a wave and no trading days before this one started, so there is no baseline to say what the drop will be",
                    said,
                )
            } else {
                mv_s(
                    "f.hype.nobase.waves",
                    "{hood} hype on {lines}; {site} does ${revenue:,.0f}/day under it. There is no shop of the same kind trading without a wave and no trading days before the first of them started, so there is no baseline to say what the drop will be",
                    said,
                )
            };
            found.push(make_finding(
                "warn",
                js(top_name),
                "hype",
                mv_to_json(text),
                Some(top_key.to_string()),
                0.0,
                String::new(),
                None,
                true,
                None,
                None,
                Some(amt_val(
                    shown_f64(f64_or0(top.get("revenue")), 0),
                    "/day under hype",
                    None,
                    "$",
                    0,
                )),
            ));
        }
    }
    found
}

fn trend_notes(
    businesses: &[JsonValue],
    trends: &[JsonValue],
    hype: &[JsonValue],
    day: i64,
) -> Vec<Finding> {
    let mut found = Vec::new();
    let riding: HashSet<&str> = hype
        .iter()
        .filter_map(|w| w.get("top").and_then(|v| v.as_str()))
        .collect();
    for row in trends {
        if !is_truthy(row.get("ready")) {
            continue;
        }
        let Some(change) = opt_f64(row.get("change")) else {
            continue;
        };
        if change.abs() < TREND_MOVE {
            continue;
        }
        let Some(s) = opt_usize(row.get("s")) else {
            continue;
        };
        let Some(b) = businesses.get(s) else {
            continue;
        };
        if !matches!(str_field(b.get("status")), "retail" | "office") {
            continue;
        }
        let key = str_field(b.get("key"));
        if change > 0.0 && riding.contains(key) {
            continue;
        }
        let said = vec![
            ("pct", MsgVal::Float(change.abs() * 100.0)),
            ("now", mv_from_opt(row.get("last7"))),
            ("start", MsgVal::Int(day - 7)),
            ("end", MsgVal::Int(day - 1)),
            ("before", mv_from_opt(row.get("prev7"))),
        ];
        let text = if change > 0.0 {
            mv_s(
                "f.trend.up",
                "Revenue up {pct:.0f}% week on week: ${now:,.0f} over days {start}-{end} against ${before:,.0f} the week before",
                said,
            )
        } else {
            mv_s(
                "f.trend.down",
                "Revenue down {pct:.0f}% week on week: ${now:,.0f} over days {start}-{end} against ${before:,.0f} the week before",
                said,
            )
        };
        let worth = (f64_or0(row.get("last7")) - f64_or0(row.get("prev7"))).abs() / 7.0;
        found.push(make_finding(
            if change < 0.0 { "warn" } else { "info" },
            js(str_field(b.get("name"))),
            "trend",
            mv_to_json(text),
            Some(key.to_string()),
            0.0,
            String::new(),
            Some(worth),
            false,
            None,
            None,
            None,
        ));
    }
    found
}

fn f64_eq_bits(v: f64) -> u64 {
    if v == 0.0 {
        0.0f64.to_bits()
    } else {
        v.to_bits()
    }
}

fn atcap_notes(hours: &[JsonValue], silent: &HashSet<String>) -> Vec<Finding> {
    #[derive(Clone, PartialEq, Eq, Hash)]
    struct CapKey {
        office: bool,
        limit: String,
        cap_bits: u64,
        top_bits: u64,
        when: String,
        per_week: i64,
        noun: Option<String>,
        fix: Option<String>,
    }

    let mut found = Vec::new();
    let mut groups: Vec<(CapKey, Vec<&JsonValue>)> = Vec::new();
    let mut idx_map: HashMap<CapKey, usize> = HashMap::new();

    for finding in hours {
        if str_field(finding.get("kind")) != "cap" {
            continue;
        }
        let key = str_field(finding.get("key"));
        if silent.contains(key) {
            continue;
        }
        let held_door = finding
            .get("heldBy")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_str())
            == Some("door");
        if held_door {
            continue;
        }
        let cap_f = f64_or0(finding.get("cap"));
        let top_f = opt_f64(finding.get("capTop")).unwrap_or(cap_f);
        let ck = CapKey {
            office: is_truthy(finding.get("office")),
            limit: str_field(finding.get("limit")).to_string(),
            cap_bits: f64_eq_bits(cap_f),
            top_bits: f64_eq_bits(top_f),
            when: str_field(finding.get("when")).to_string(),
            per_week: i64_or0(finding.get("hours")),
            noun: finding
                .get("noun")
                .filter(|v| !v.is_null())
                .map(|v| json_text(v).unwrap_or("").to_string()),
            fix: finding
                .get("fix")
                .filter(|v| !v.is_null())
                .map(|v| json_text(v).unwrap_or("").to_string()),
        };
        if let Some(&idx) = idx_map.get(&ck) {
            groups[idx].1.push(finding);
        } else {
            idx_map.insert(ck.clone(), groups.len());
            groups.push((ck, vec![finding]));
        }
    }

    for (ck, group) in groups {
        let first = group[0];
        let (worth_mv, worth_f) = sum_nums(group.iter().map(|f| f.get("throughput")));
        let where_mv = if group.len() == 1 {
            MsgVal::Str(str_field(first.get("site")).to_string())
        } else if ck.office {
            mv_p(
                "f.site.offices",
                "{n} office",
                "{n} offices",
                vec![("n", MsgVal::Int(group.len() as i64))],
            )
        } else {
            mv_p(
                "f.site.shops",
                "{n} shop",
                "{n} shops",
                vec![("n", MsgVal::Int(group.len() as i64))],
            )
        };
        let cap_v = first.get("cap");
        let top_v = first.get("capTop").or(cap_v);
        let rate = if ck.cap_bits == ck.top_bits {
            mv_s("f.atcap.rate", "{n}/h", vec![("n", mv_from_opt(cap_v))])
        } else {
            mv_s(
                "f.atcap.range",
                "{low}-{high}/h",
                vec![("low", mv_from_opt(cap_v)), ("high", mv_from_opt(top_v))],
            )
        };
        let noun = if is_truthy(first.get("noun")) {
            MsgVal::from_json(first.get("noun").unwrap())
        } else {
            sp_counters(ck.office)
        };
        let limit_raw = first.get("limit").cloned().unwrap_or(js(""));
        let limit_cap = cap_first(MsgVal::from_json(&limit_raw));
        let several = first.get("limits").and_then(|v| v.as_i64()).unwrap_or(1) > 1;

        let said_base = vec![
            ("where", where_mv.clone()),
            ("when", mv_from_opt(first.get("when"))),
            ("n", MsgVal::Int(ck.per_week)),
            ("worth", worth_mv),
            ("fix", mv_from_opt(first.get("fix"))),
            ("rate", rate),
            ("noun", noun),
            ("limit", limit_cap),
        ];

        let text = if group.len() == 1 {
            if several {
                mv_p(
                    "f.atcap.limits",
                    "{where} fills the {noun} {when}, {n} hour a week at {rate} and ${worth:,.0f}/day of sales in those hours. {limit} are the limit; the fix is {fix}",
                    "{where} fills the {noun} {when}, {n} hours a week at {rate} and ${worth:,.0f}/day of sales in those hours. {limit} are the limit; the fix is {fix}",
                    said_base,
                )
            } else {
                mv_p(
                    "f.atcap",
                    "{where} fills the {noun} {when}, {n} hour a week at {rate} and ${worth:,.0f}/day of sales in those hours. {limit} is the limit; the fix is {fix}",
                    "{where} fills the {noun} {when}, {n} hours a week at {rate} and ${worth:,.0f}/day of sales in those hours. {limit} is the limit; the fix is {fix}",
                    said_base,
                )
            }
        } else {
            let sites = msg_list(
                group
                    .iter()
                    .map(|f| MsgVal::Str(str_field(f.get("site")).to_string()))
                    .collect(),
            );
            let mut params = Vec::with_capacity(9);
            params.push(("sites", sites));
            params.extend(said_base);
            if several {
                mv_p(
                    "f.atcap.sites.limits",
                    "{where} fill the {noun} {when}, {n} hour a week at {rate} and ${worth:,.0f}/day of sales in those hours. {limit} are the limit; the fix is {fix}: {sites}",
                    "{where} fill the {noun} {when}, {n} hours a week at {rate} and ${worth:,.0f}/day of sales in those hours. {limit} are the limit; the fix is {fix}: {sites}",
                    params,
                )
            } else {
                mv_p(
                    "f.atcap.sites",
                    "{where} fill the {noun} {when}, {n} hour a week at {rate} and ${worth:,.0f}/day of sales in those hours. {limit} is the limit; the fix is {fix}: {sites}",
                    "{where} fill the {noun} {when}, {n} hours a week at {rate} and ${worth:,.0f}/day of sales in those hours. {limit} is the limit; the fix is {fix}: {sites}",
                    params,
                )
            }
        };

        let subject = plain(json_text(&limit_raw).unwrap_or(""));
        found.push(make_finding(
            "warn",
            mv_to_json(where_mv),
            "atcap",
            mv_to_json(text),
            if group.len() == 1 {
                Some(str_field(first.get("key")).to_string())
            } else {
                None
            },
            0.0,
            subject,
            Some(worth_f),
            false,
            None,
            Some(limit_raw),
            None,
        ));
    }
    found
}

fn idlestaff_notes(hours: &[JsonValue], silent: &HashSet<String>) -> Vec<Finding> {
    let mut found = Vec::new();
    for finding in hours {
        let key = str_field(finding.get("key"));
        if silent.contains(key) || str_field(finding.get("kind")) != "idle" {
            continue;
        }
        let site = str_field(finding.get("site"));
        let default = sp_counters(is_truthy(finding.get("office")));
        let fallback_week;
        let week = if let Some(w) = finding.get("week").filter(|v| is_truthy(Some(*v))) {
            w
        } else {
            let wd = weekday_index(str_field(finding.get("day"))).unwrap_or(0);
            let from_h = i64_or0(finding.get("from"));
            let to_h = i64_or0(finding.get("to"));
            let hset: HashSet<i64> = (from_h..to_h).collect();
            let when = mv_to_json(hour_phrase(&[(wd, hset)], "; "));
            let mut part = Map::new();
            part.insert(
                "noun".to_string(),
                finding.get("noun").cloned().unwrap_or(JsonValue::Null),
            );
            part.insert(
                "staff".to_string(),
                finding.get("staff").cloned().unwrap_or(ji(0)),
            );
            part.insert("when".to_string(), when);
            let mut w = Map::new();
            w.insert(
                "spare".to_string(),
                finding.get("spare").cloned().unwrap_or(ji(0)),
            );
            w.insert(
                "worth".to_string(),
                finding.get("worth").cloned().unwrap_or(jf(0.0)),
            );
            w.insert(
                "seen".to_string(),
                finding.get("seen").cloned().unwrap_or(ji(0)),
            );
            w.insert(
                "parts".to_string(),
                JsonValue::Array(vec![JsonValue::Object(part)]),
            );
            fallback_week = JsonValue::Object(w);
            &fallback_week
        };
        let empty_parts: Vec<JsonValue> = Vec::new();
        let parts = week
            .get("parts")
            .and_then(|v| v.as_array())
            .unwrap_or(&empty_parts);
        let runs = idle_parts(parts, &default);
        let text = mv_p(
            "f.idlestaff",
            "{site} has {n} staffed hour a week more than its customers need: {runs}, at {seen} customers an hour",
            "{site} has {n} staffed hours a week more than its customers need: {runs}, at {seen} customers an hour",
            vec![
                ("site", MsgVal::Str(site.to_string())),
                ("n", mv_from_opt(week.get("spare"))),
                ("runs", runs),
                ("seen", mv_from_opt(week.get("seen"))),
            ],
        );
        found.push(make_finding(
            "info",
            js(site),
            "idlestaff",
            mv_to_json(text),
            Some(key.to_string()),
            0.0,
            String::new(),
            opt_f64(week.get("worth")),
            false,
            None,
            None,
            None,
        ));
    }
    found
}

fn fact_labels(businesses: &[JsonValue], supply: &JsonValue) -> HashMap<(usize, String), String> {
    let mut labels: HashMap<(usize, String), String> = HashMap::new();
    let mut by_slug: HashMap<String, String> = HashMap::new();
    for (i, b) in businesses.iter().enumerate() {
        if let Some(lines) = b.get("lines").and_then(|v| v.as_array()) {
            for line in lines {
                let slug = str_field(line.get("slug")).to_string();
                let item = str_field(line.get("item")).to_string();
                labels
                    .entry((i, slug.clone()))
                    .or_insert_with(|| item.clone());
                by_slug.entry(slug).or_insert(item);
            }
        }
    }
    if let Some(imports) = supply.get("imports").and_then(|v| v.as_array()) {
        for row in imports {
            if let Some(s) = opt_usize(row.get("s")) {
                let slug = str_field(row.get("slug")).to_string();
                let item = str_field(row.get("item")).to_string();
                labels.entry((s, slug)).or_insert(item);
            }
        }
    }
    if let Some(sites) = supply
        .get("factories")
        .and_then(|f| f.get("sites"))
        .and_then(|v| v.as_array())
    {
        for site in sites {
            let site_s = opt_usize(site.get("s"));
            if let Some(needs) = site.get("needs").and_then(|v| v.as_array()) {
                for row in needs {
                    let slug = str_field(row.get("slug")).to_string();
                    let item = str_field(row.get("item")).to_string();
                    if let Some(s) = site_s {
                        labels
                            .entry((s, slug.clone()))
                            .or_insert_with(|| item.clone());
                    }
                    if let Some(isite) = opt_usize(row.get("importSite")) {
                        labels.entry((isite, slug)).or_insert(item);
                    }
                }
            }
        }
    }
    if let Some(facts) = supply.get("facts").and_then(|v| v.as_object()) {
        for (s_key, items_v) in facts {
            if let (Ok(s), Some(items)) = (s_key.parse::<usize>(), items_v.as_object()) {
                for slug in items.keys() {
                    if let Some(lbl) = by_slug.get(slug) {
                        labels
                            .entry((s, slug.clone()))
                            .or_insert_with(|| lbl.clone());
                    }
                }
            }
        }
    }
    labels
}

fn lasts_msg_with_n(days_v: Option<&JsonValue>) -> (MsgVal, i64) {
    let days = f64_or0(days_v);
    let cap_i = LASTS_CAP as i64;
    if days > LASTS_CAP {
        (
            mv_s(
                "f.lasts.over",
                "over {n:,} days",
                vec![("n", MsgVal::Int(cap_i))],
            ),
            cap_i,
        )
    } else {
        let n = py_round_int(days).max(1);
        (
            mv_p(
                "f.lasts.about",
                "about {n:,} day",
                "about {n:,} days",
                vec![("n", MsgVal::Int(n))],
            ),
            n,
        )
    }
}

fn unsourced_note(
    businesses: &[JsonValue],
    b: &JsonValue,
    s: usize,
    mut found: Vec<(String, Map<String, JsonValue>)>,
    labels: &HashMap<(usize, String), String>,
) -> Finding {
    found.sort_by(|a, b| {
        let a_not_src = str_field(a.1.get("why")) != "source";
        let b_not_src = str_field(b.1.get("why")) != "source";
        let a_have = f64_or0(a.1.get("have"));
        let b_have = f64_or0(b.1.get("have"));
        a_not_src
            .cmp(&b_not_src)
            .then_with(|| (-a_have).total_cmp(&(-b_have)))
            .then_with(|| a.0.cmp(&b.0))
    });
    let level = if found
        .iter()
        .any(|(_, f)| str_field(f.get("lvl")) == "critical")
    {
        "critical"
    } else {
        "warn"
    };
    let (slug, fact) = &found[0];
    let label = labels
        .get(&(s, slug.clone()))
        .cloned()
        .unwrap_or_else(|| slug.clone());
    let named = tok(Some(slug.as_str()), Some(label.as_str()));
    let source = opt_usize(fact.get("from"));
    let b_name = str_field(b.get("name"));

    let text = if found.len() > 1 {
        let items: Vec<MsgVal> = found
            .iter()
            .map(|(sl, _)| {
                let lbl = labels
                    .get(&(s, sl.clone()))
                    .map(String::as_str)
                    .unwrap_or(sl.as_str());
                MsgVal::Str(tok(Some(sl.as_str()), Some(lbl)))
            })
            .collect();
        mv_s(
            "f.unsourced.list",
            "Nothing upstream supplies {n} goods {site} is topped up with or prices: {items}; add them to an import, or to a route from a factory that makes them",
            vec![
                ("n", MsgVal::Int(found.len() as i64)),
                ("site", MsgVal::Str(b_name.to_string())),
                ("items", msg_list(items)),
            ],
        )
    } else if str_field(fact.get("why")) == "source"
        && let Some(src) = source
        && src < businesses.len()
    {
        mv_s(
            "f.unsourced",
            "{item} is topped up to {have:,} from {source}, but nothing brings it to {source}: no stock, import, factory line or route; add it to an import there, or to a route from a factory that makes it",
            vec![
                ("item", MsgVal::Str(named.clone())),
                ("have", mv_from_opt(fact.get("have"))),
                (
                    "source",
                    MsgVal::Str(str_field(businesses[src].get("name")).to_string()),
                ),
            ],
        )
    } else {
        mv_s(
            "f.unsourced.priced",
            "{item} is priced here but nothing brings it: no top-up, wholesale delivery or import; add it to a route from a depot or factory",
            vec![("item", MsgVal::Str(named.clone()))],
        )
    };

    let mut ev = Map::new();
    ev.insert("slug".to_string(), js(slug.clone()));
    make_finding(
        level,
        js(b_name),
        "unsourced",
        mv_to_json(text),
        Some(str_field(b.get("key")).to_string()),
        -(found.len() as f64),
        label,
        None,
        false,
        Some(JsonValue::Object(ev)),
        Some(js(named)),
        None,
    )
}

fn shelf_notes(
    businesses: &[JsonValue],
    supply: &JsonValue,
    silent: &HashSet<String>,
    mode: &str,
) -> Vec<Finding> {
    let Some(facts) = supply.get("facts").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let mut rows: HashMap<(usize, String), &JsonValue> = HashMap::new();
    if let Some(shops) = supply.get("shops").and_then(|v| v.as_array()) {
        for r in shops {
            if let Some(s) = opt_usize(r.get("s")) {
                rows.insert((s, str_field(r.get("slug")).to_string()), r);
            }
        }
    }
    let labels = fact_labels(businesses, supply);
    let mut notes = Vec::new();

    for s_key in in_order(facts) {
        let Ok(s) = s_key.parse::<usize>() else {
            continue;
        };
        let Some(b) = businesses.get(s) else {
            continue;
        };
        let b_key = str_field(b.get("key"));
        if silent.contains(b_key) || is_truthy(b.get("closed")) {
            continue;
        }
        let Some(site_facts) = facts.get(s_key).and_then(|v| v.as_object()) else {
            continue;
        };
        let slugs = in_order(site_facts);
        let mut unsourced = Vec::new();
        for &slug in &slugs {
            let Some(fact) = supply_fact(facts, s, slug, mode) else {
                continue;
            };
            if str_field(fact.get("role")) == "shelf"
                && str_field(fact.get("st")) == "noplan"
                && matches!(str_field(fact.get("why")), "source" | "priced")
                && str_field(fact.get("lvl")) != "info"
            {
                unsourced.push((slug.to_string(), fact));
            }
        }
        if !unsourced.is_empty() {
            notes.push(unsourced_note(businesses, b, s, unsourced, &labels));
        }

        let b_name = str_field(b.get("name"));
        for &slug in &slugs {
            let Some(fact) = supply_fact(facts, s, slug, mode) else {
                continue;
            };
            if str_field(fact.get("role")) != "shelf" {
                continue;
            }
            let st = str_field(fact.get("st"));
            let why = str_field(fact.get("why"));
            if st == "noplan" && matches!(why, "source" | "priced") {
                continue;
            }
            let line = b
                .get("lines")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.iter().find(|l| str_field(l.get("slug")) == slug));
            let Some(line) = line else {
                continue;
            };
            let line_item = str_field(line.get("item"));
            let item = tok(Some(slug), Some(line_item));
            let mut ev = Map::new();
            ev.insert("slug".to_string(), js(slug));

            if st == "noplan"
                && matches!(str_field(fact.get("lvl")), "warn" | "critical")
                && fact.get("via").is_none_or(JsonValue::is_null)
            {
                let rate =
                    py_round_int(f64_or0(line.get("tradeRate").or_else(|| line.get("rate"))));
                let text = mv_s(
                    "f.unplanned",
                    "{item} is on no distribution plan: {units:,} left at {rate:,}/day",
                    vec![
                        ("item", MsgVal::Str(item.clone())),
                        ("units", mv_from_opt(line.get("units"))),
                        ("rate", MsgVal::Int(rate)),
                    ],
                );
                notes.push(make_finding(
                    level_str(str_field(fact.get("lvl"))),
                    js(b_name),
                    "unplanned",
                    mv_to_json(text),
                    Some(b_key.to_string()),
                    -f64_or0(line.get("units")),
                    line_item.to_string(),
                    None,
                    false,
                    Some(JsonValue::Object(ev)),
                    Some(js(item)),
                    Some(amt_val(ji(rate), "/day", None, "", 0)),
                ));
            } else if st == "short" && str_field(fact.get("cad")) == "weekly" {
                let rate =
                    py_round_int(f64_or0(line.get("tradeRate").or_else(|| line.get("rate"))));
                let row = rows.get(&(s, slug.to_string())).copied();
                let day_raw = if is_truthy(fact.get("day")) {
                    fact.get("day")
                } else {
                    row.and_then(|r| r.get("wholesaleDay"))
                };
                let day_mv = if let Some(ds) = day_raw.and_then(|v| v.as_str())
                    && let Some(wd) = weekday_index(ds)
                {
                    mv_s(
                        "f.wholesale.day",
                        "{d:day}",
                        vec![("d", MsgVal::Int(wd as i64))],
                    )
                } else if is_truthy(day_raw) {
                    MsgVal::from_json(day_raw.unwrap())
                } else {
                    mv_s("f.wholesale.next", "the next", vec![])
                };
                let have_f = f64_or0(fact.get("have"));
                let use_f = f64_or0(fact.get("use"));
                let also_short = below(have_f, use_f);
                let text = if why == "shortfall" && also_short {
                    if is_truthy(fact.get("setTo")) {
                        mv_s(
                            "f.wholesale.both.raise",
                            "{item} runs out before {day}'s wholesale delivery, and the delivery brings {have:,} a week against the {use:,} it sells; raise the contract to {set:,}",
                            vec![
                                ("set", mv_from_opt(fact.get("setTo"))),
                                ("item", MsgVal::Str(item.clone())),
                                ("day", day_mv),
                                ("have", mv_from_opt(fact.get("have"))),
                                ("use", mv_from_opt(fact.get("use"))),
                            ],
                        )
                    } else {
                        mv_s(
                            "f.wholesale.both",
                            "{item} runs out before {day}'s wholesale delivery, and the delivery brings {have:,} a week against the {use:,} it sells",
                            vec![
                                ("item", MsgVal::Str(item.clone())),
                                ("day", day_mv),
                                ("have", mv_from_opt(fact.get("have"))),
                                ("use", mv_from_opt(fact.get("use"))),
                            ],
                        )
                    }
                } else if why == "shortfall" {
                    mv_s(
                        "f.wholesale.shortfall",
                        "{item} runs out before {day}'s wholesale delivery: {units:,} left at {rate:,}/day",
                        vec![
                            ("item", MsgVal::Str(item.clone())),
                            ("day", day_mv),
                            ("units", mv_from_opt(line.get("units"))),
                            ("rate", MsgVal::Int(rate)),
                        ],
                    )
                } else {
                    mv_s(
                        "f.wholesale.order",
                        "{item}'s wholesale delivery brings {have:,} a week against the {use:,} it sells",
                        vec![
                            ("item", MsgVal::Str(item.clone())),
                            ("day", day_mv),
                            ("have", mv_from_opt(fact.get("have"))),
                            ("use", mv_from_opt(fact.get("use"))),
                        ],
                    )
                };
                let ratio = if use_f != 0.0 {
                    py_round(have_f / use_f, 2)
                } else {
                    0.0
                };
                let rank = if why == "shortfall" {
                    ratio - 10.0
                } else {
                    ratio
                };
                let amt = if why == "shortfall" && !also_short {
                    amt_val(
                        line.get("units").cloned().unwrap_or(ji(0)),
                        "left",
                        None,
                        "",
                        0,
                    )
                } else {
                    amt_val(
                        fact.get("use").cloned().unwrap_or(ji(0)),
                        "/week used",
                        None,
                        "",
                        0,
                    )
                };
                notes.push(make_finding(
                    level_str(str_field(fact.get("lvl"))),
                    js(b_name),
                    "wholesale",
                    mv_to_json(text),
                    Some(b_key.to_string()),
                    rank,
                    line_item.to_string(),
                    None,
                    false,
                    Some(JsonValue::Object(ev)),
                    Some(js(item)),
                    Some(amt),
                ));
            } else if st == "short" && why == "target" {
                let peak = rows
                    .get(&(s, slug.to_string()))
                    .and_then(|r| r.get("peakDay"))
                    .and_then(|v| v.as_str());
                let text = if let Some(pk) = peak
                    && let Some(wd) = weekday_index(pk)
                {
                    mv_s(
                        "f.outruns.day",
                        "{item} sells {use:,} on a {d:day} against a {have:,} top-up; empties before the next drop",
                        vec![
                            ("item", MsgVal::Str(item.clone())),
                            ("use", mv_from_opt(fact.get("use"))),
                            ("have", mv_from_opt(fact.get("have"))),
                            ("d", MsgVal::Int(wd as i64)),
                        ],
                    )
                } else {
                    mv_s(
                        "f.outruns",
                        "{item} sells {use:,} on its busiest day against a {have:,} top-up; empties before the next drop",
                        vec![
                            ("item", MsgVal::Str(item.clone())),
                            ("use", mv_from_opt(fact.get("use"))),
                            ("have", mv_from_opt(fact.get("have"))),
                        ],
                    )
                };
                let have_f = f64_or0(fact.get("have"));
                let use_f = f64_or0(fact.get("use"));
                let rank = if have_f != 0.0 {
                    -(py_round_int(use_f / have_f * 100.0) as f64)
                } else {
                    0.0
                };
                notes.push(make_finding(
                    "critical",
                    js(b_name),
                    "outruns",
                    mv_to_json(text),
                    Some(b_key.to_string()),
                    rank,
                    line_item.to_string(),
                    None,
                    false,
                    Some(JsonValue::Object(ev)),
                    Some(js(item)),
                    None,
                ));
            }
        }
    }
    notes
}

fn runs_dry_when(row: &JsonValue) -> MsgVal {
    if is_truthy(row.get("runsOut")) {
        let wd = weekday_index(str_field(row.get("runsOut"))).unwrap_or(0);
        mv_s(
            "f.dry.on",
            "on {d:day}",
            vec![("d", MsgVal::Int(wd as i64))],
        )
    } else {
        mv_p(
            "f.dry.in",
            "in {n} days",
            "in {n} days",
            vec![("n", mv_from_opt(row.get("cover")))],
        )
    }
}

fn shortfall_note(
    row: &JsonValue,
    item: &str,
    site: &str,
    key: &str,
    businesses: Option<&[JsonValue]>,
) -> Finding {
    let slug = str_field(row.get("slug"));
    let named = tok(Some(slug), Some(item));
    let rate_v = row.get("importPerDay").or_else(|| row.get("perDay"));
    let mut said: Vec<(&str, MsgVal)> = vec![
        ("item", MsgVal::Str(named.clone())),
        ("when", runs_dry_when(row)),
        ("routed", mv_from_opt(row.get("routed"))),
        ("rate", mv_from_opt(rate_v)),
    ];
    let covered = is_truthy(row.get("covered"));
    let tops_up_pair = row.get("topsUp").and_then(|v| v.as_array()).and_then(|a| {
        if a.len() >= 2 {
            let idx = opt_usize(a.first())?;
            let biz = businesses?;
            if idx < biz.len() {
                return Some((idx, &a[1]));
            }
        }
        None
    });

    let (text, amt) = if covered {
        let t = if is_truthy(row.get("paused")) {
            mv_s(
                "f.shortfall.route.paused",
                "{item} runs dry {when}, before the route's next round; a route brings the week's draw ({routed:,}/day) but a busy day outruns the shelf; the import is paused",
                said,
            )
        } else {
            mv_s(
                "f.shortfall.route",
                "{item} runs dry {when}, before the route's next round; a route brings the week's draw ({routed:,}/day) but a busy day outruns the shelf",
                said,
            )
        };
        let a = amt_val(
            row.get("routed").cloned().unwrap_or(JsonValue::Null),
            "/day",
            None,
            "",
            0,
        );
        (t, a)
    } else if let Some((idx, target_v)) = tops_up_pair {
        let arrives_v = row.get("coverageUntil").or_else(|| row.get("arrives"));
        said.push(("by", mv_from_opt(row.get("shortBy"))));
        said.push(("arrives", mv_from_opt(arrives_v)));
        said.push((
            "site",
            MsgVal::Str(str_field(businesses.unwrap()[idx].get("name")).to_string()),
        ));
        said.push(("target", MsgVal::from_json(target_v)));
        let t = mv_s(
            "f.shortfall.topup",
            "{item} runs dry {when}, {by:.1f} days before {arrives:day}'s import: the morning rounds top {site} up to {target:,} before its own import lands",
            said,
        );
        let a = amt_val(
            row.get("shortBy").cloned().unwrap_or(jf(0.0)),
            "days early",
            None,
            "",
            1,
        );
        (t, a)
    } else {
        let arrives_v = row.get("coverageUntil").or_else(|| row.get("arrives"));
        said.push(("by", mv_from_opt(row.get("shortBy"))));
        said.push(("arrives", mv_from_opt(arrives_v)));
        let t = if is_truthy(row.get("routed")) {
            mv_s(
                "f.shortfall.routed",
                "{item} runs dry {when}, {by:.1f} days before {arrives:day}'s import ({rate:,}/day beyond the {routed:,}/day a route brings)",
                said,
            )
        } else {
            let mut params = Vec::with_capacity(said.len() + 1);
            params.push(("peak", mv_from_opt(row.get("peakPerDay"))));
            params.extend(said);
            mv_s(
                "f.shortfall",
                "{item} runs dry {when}, {by:.1f} days before {arrives:day}'s import ({rate:,}/day, {peak:,} at peak)",
                params,
            )
        };
        let a = amt_val(
            row.get("shortBy").cloned().unwrap_or(jf(0.0)),
            "days early",
            None,
            "",
            1,
        );
        (t, a)
    };

    let mut ev = Map::new();
    ev.insert("slug".to_string(), js(slug));
    make_finding(
        "critical",
        js(site),
        "shortfall",
        mv_to_json(text),
        Some(key.to_string()),
        f64_or0(row.get("cover")),
        item.to_string(),
        None,
        false,
        Some(JsonValue::Object(ev)),
        Some(js(named)),
        Some(amt),
    )
}

fn order_text(
    businesses: &[JsonValue],
    fact: &Map<String, JsonValue>,
    entry: Option<&Map<String, JsonValue>>,
    row: Option<&JsonValue>,
    named: &str,
) -> (MsgVal, JsonValue) {
    let smart = smart_words_from_entry(entry);
    let is_smart = entry.is_some_and(|e| is_truthy(e.get("smart")));
    let brought_v = entry.and_then(|e| e.get("weekly"));
    let brought_mv = mv_or_zero(brought_v);
    let (short_mv, short_json, _) = sub_two_nums(fact.get("use"), brought_v);
    let mut said: Vec<(&str, MsgVal)> = vec![
        ("item", MsgVal::Str(named.to_string())),
        ("smart", smart),
        ("brought", brought_mv),
        ("use", mv_from_opt(fact.get("use"))),
        ("short", short_mv),
    ];

    let text = if let Some(r) = row
        && str_field(r.get("coverFit")) == "short"
    {
        let arrives_v = r.get("coverageUntil").or_else(|| r.get("arrives"));
        said.push(("when", runs_dry_when(r)));
        said.push(("by", mv_from_opt(r.get("shortBy"))));
        said.push(("arrives", mv_from_opt(arrives_v)));
        if is_smart {
            mv_s(
                "f.order.smart.dry",
                "{item}: {smart} against a {use:,} week of use, {short:,} short; already runs dry {when}, {by:.1f} days before {arrives:day}'s import",
                said,
            )
        } else {
            mv_s(
                "f.order.dry",
                "{item} orders {brought:,} a week against a {use:,} week of use, {short:,} short; already runs dry {when}, {by:.1f} days before {arrives:day}'s import",
                said,
            )
        }
    } else if let Some(passes) = opt_usize(fact.get("passes"))
        && passes < businesses.len()
    {
        let (lasts_mv, _) = lasts_msg_with_n(fact.get("lasts"));
        said.push((
            "sender",
            MsgVal::Str(str_field(businesses[passes].get("name")).to_string()),
        ));
        said.push(("lasts", lasts_mv));
        if is_smart {
            mv_s(
                "f.order.smart.passes",
                "{item}: {smart} against a {use:,} week of use, {short:,} short; the route from {sender} only passes on what it holds, {lasts} of it",
                said,
            )
        } else {
            mv_s(
                "f.order.passes",
                "{item} orders {brought:,} a week against a {use:,} week of use, {short:,} short; the route from {sender} only passes on what it holds, {lasts} of it",
                said,
            )
        }
    } else if str_field(fact.get("lvl")) == "warn"
        && fact.get("lasts").is_some_and(|v| !v.is_null())
    {
        let (lasts_mv, _) = lasts_msg_with_n(fact.get("lasts"));
        said.push(("lasts", lasts_mv));
        if is_smart {
            mv_s(
                "f.order.smart.lasts",
                "{item}: {smart} against a {use:,} week of use, {short:,} short; what is held here lasts {lasts}",
                said,
            )
        } else {
            mv_s(
                "f.order.lasts",
                "{item} orders {brought:,} a week against a {use:,} week of use, {short:,} short; what is held here lasts {lasts}",
                said,
            )
        }
    } else if is_smart {
        mv_s(
            "f.order.smart",
            "{item}: {smart} against a {use:,} week of use, {short:,} short",
            said,
        )
    } else {
        mv_s(
            "f.order",
            "{item} orders {brought:,} a week against a {use:,} week of use, {short:,} short",
            said,
        )
    };
    (text, short_json)
}

fn import_rows_map<'a>(
    supply: &'a JsonValue,
    mode: &str,
) -> HashMap<(usize, String), &'a JsonValue> {
    let arr = if mode == "dem" {
        supply
            .get("importsDem")
            .or_else(|| supply.get("imports"))
            .and_then(|v| v.as_array())
    } else {
        supply.get("imports").and_then(|v| v.as_array())
    };
    let mut map = HashMap::new();
    if let Some(list) = arr {
        for r in list {
            if let Some(s) = opt_usize(r.get("s")) {
                map.insert((s, str_field(r.get("slug")).to_string()), r);
            }
        }
    }
    map
}

fn depot_entry<'a>(
    depots: Option<&'a Map<String, JsonValue>>,
    s: usize,
    slug: &str,
) -> Option<&'a Map<String, JsonValue>> {
    depots?
        .get(&s.to_string())?
        .as_object()?
        .get(slug)?
        .as_object()
}

fn import_notes(
    businesses: &[JsonValue],
    supply: &JsonValue,
    silent: &HashSet<String>,
    mode: &str,
) -> Vec<Finding> {
    let Some(facts) = supply.get("facts").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let rows = import_rows_map(supply, mode);
    let depots = supply
        .get("factories")
        .and_then(|f| f.get("depots"))
        .and_then(|d| d.as_object());
    let labels = fact_labels(businesses, supply);
    let mut notes = Vec::new();

    for s_key in in_order(facts) {
        let Ok(s) = s_key.parse::<usize>() else {
            continue;
        };
        let Some(b) = businesses.get(s) else {
            continue;
        };
        let b_key = str_field(b.get("key"));
        if silent.contains(b_key) {
            continue;
        }
        let Some(site_facts) = facts.get(s_key).and_then(|v| v.as_object()) else {
            continue;
        };
        let b_name = str_field(b.get("name"));

        for slug in in_order(site_facts) {
            let Some(whole) = supply_fact(facts, s, slug, mode) else {
                continue;
            };
            let nested_import = whole
                .get("import")
                .and_then(|v| v.as_object())
                .filter(|m| !m.is_empty());
            let has_nested = nested_import.is_some();
            let fact = nested_import.unwrap_or(&whole);

            let role = str_field(fact.get("role"));
            let cad = str_field(fact.get("cad"));
            let st = str_field(fact.get("st"));
            let why = str_field(fact.get("why"));

            if role == "depot" && cad == "daily" {
                if st == "short" && why == "target" {
                    let item = labels
                        .get(&(s, slug.to_string()))
                        .map(String::as_str)
                        .unwrap_or(slug);
                    let named = tok(Some(slug), Some(item));
                    let raise_arr = fact
                        .get("raise")
                        .and_then(|v| v.as_array())
                        .filter(|a| !a.is_empty());
                    let text = if let Some(raises) = raise_arr {
                        let mut plans: Vec<MsgVal> = Vec::new();
                        if let Some(fidx) = opt_usize(fact.get("from"))
                            && fidx < businesses.len()
                        {
                            plans.push(MsgVal::Str(
                                str_field(businesses[fidx].get("name")).to_string(),
                            ));
                        }
                        for r in raises {
                            if let Some(ridx) = r.as_array().and_then(|a| opt_usize(a.first()))
                                && ridx < businesses.len()
                            {
                                plans.push(MsgVal::Str(
                                    str_field(businesses[ridx].get("name")).to_string(),
                                ));
                            }
                        }
                        mv_s(
                            "f.topup.several",
                            "{item} is topped up to {have:,} a day against the {use:,} its busiest day sends on; raise the top-ups on the plans of {sites} to {set:,}",
                            vec![
                                ("item", MsgVal::Str(named.clone())),
                                ("have", mv_from_opt(fact.get("have"))),
                                ("use", mv_from_opt(fact.get("use"))),
                                ("set", mv_from_opt(fact.get("setTo"))),
                                ("sites", msg_list(plans)),
                            ],
                        )
                    } else {
                        mv_s(
                            "f.topup",
                            "{item} is topped up to {have:,} a day against the {use:,} its busiest day sends on; raise the top-up to {set:,}",
                            vec![
                                ("item", MsgVal::Str(named.clone())),
                                ("have", mv_from_opt(fact.get("have"))),
                                ("use", mv_from_opt(fact.get("use"))),
                                ("set", mv_from_opt(fact.get("setTo"))),
                            ],
                        )
                    };
                    let have_f = f64_or0(fact.get("have"));
                    let use_f = f64_or0(fact.get("use"));
                    let rank = if use_f != 0.0 {
                        py_round(have_f / use_f, 2)
                    } else {
                        0.0
                    };
                    let mut ev = Map::new();
                    ev.insert("slug".to_string(), js(slug));
                    notes.push(make_finding(
                        "critical",
                        js(b_name),
                        "topup",
                        mv_to_json(text),
                        Some(b_key.to_string()),
                        rank,
                        item.to_string(),
                        None,
                        false,
                        Some(JsonValue::Object(ev)),
                        Some(js(named)),
                        None,
                    ));
                }
                continue;
            }

            if cad != "weekly" || !matches!(role, "depot" | "input") {
                continue;
            }
            if st == "paused" && has_nested {
                continue;
            }
            let lvl = str_field(fact.get("lvl"));
            if !(st == "paused"
                || (st == "short" && matches!(why, "order" | "shortfall"))
                || (st == "noplan" && lvl != "info"))
            {
                continue;
            }

            let item = labels
                .get(&(s, slug.to_string()))
                .map(String::as_str)
                .unwrap_or(slug);
            let named = tok(Some(slug), Some(item));
            let row = rows.get(&(s, slug.to_string())).copied();
            let entry = depot_entry(depots, s, slug);
            let parts = fact.get("parts").and_then(|v| v.as_object());
            let mut ev = Map::new();
            ev.insert("slug".to_string(), js(slug));

            if st == "short"
                && why == "shortfall"
                && let Some(r) = row
            {
                notes.push(shortfall_note(r, item, b_name, b_key, Some(businesses)));
                continue;
            }

            if st == "short" && role == "depot" && is_truthy(fact.get("wholesale")) {
                let route_v = parts.and_then(|p| p.get("route"));
                let set_v = fact.get("setTo");
                let said = vec![
                    ("item", MsgVal::Str(named.clone())),
                    ("have", mv_from_opt(fact.get("have"))),
                    ("use", mv_from_opt(fact.get("use"))),
                    ("route", mv_from_opt(route_v)),
                    ("set", mv_from_opt(set_v)),
                ];
                let has_route = is_truthy(route_v);
                let has_set = is_truthy(set_v);
                let text = if has_route && has_set {
                    mv_s(
                        "f.depot.wholesale.route.raise",
                        "{item}'s wholesale delivery brings {have:,} a week against {use:,} used beyond the {route:,} a week a route brings; raise the contract to {set:,}",
                        said,
                    )
                } else if has_route {
                    mv_s(
                        "f.depot.wholesale.route",
                        "{item}'s wholesale delivery brings {have:,} a week against {use:,} used beyond the {route:,} a week a route brings",
                        said,
                    )
                } else if has_set {
                    mv_s(
                        "f.depot.wholesale.raise",
                        "{item}'s wholesale delivery brings {have:,} a week against {use:,} used; raise the contract to {set:,}",
                        said,
                    )
                } else {
                    mv_s(
                        "f.depot.wholesale",
                        "{item}'s wholesale delivery brings {have:,} a week against {use:,} used",
                        said,
                    )
                };
                let have_f = f64_or0(fact.get("have"));
                let use_f = f64_or0(fact.get("use"));
                let rank = if use_f != 0.0 {
                    py_round(have_f / use_f, 2)
                } else {
                    0.0
                };
                notes.push(make_finding(
                    level_str(lvl),
                    js(b_name),
                    "wholesale",
                    mv_to_json(text),
                    Some(b_key.to_string()),
                    rank,
                    item.to_string(),
                    None,
                    false,
                    Some(JsonValue::Object(ev)),
                    Some(js(named)),
                    Some(amt_val(
                        fact.get("use").cloned().unwrap_or(ji(0)),
                        "/week used",
                        None,
                        "",
                        0,
                    )),
                ));
                continue;
            }

            let smart = smart_words_from_entry(entry);
            let is_smart = entry.is_some_and(|e| is_truthy(e.get("smart")));
            if parts.is_some_and(|p| is_truthy(p.get("lines"))) || role == "input" {
                let mut amt = None;
                let text = if st == "paused" {
                    mv_s(
                        "f.import.paused.resume",
                        "{item} import is paused; resume the contract supplying {site}",
                        vec![
                            ("item", MsgVal::Str(named.clone())),
                            ("site", MsgVal::Str(b_name.to_string())),
                        ],
                    )
                } else if st == "noplan" {
                    let stock_v = b
                        .get("lines")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| arr.iter().find(|l| str_field(l.get("slug")) == slug))
                        .and_then(|l| l.get("units"));
                    let stock_f = f64_or0(stock_v);
                    let use_f = f64_or0(fact.get("use"));
                    let (weeks_mv, weeks_json) = if use_f != 0.0 {
                        let w = stock_f / use_f;
                        (MsgVal::Float(w), jf_raw(w))
                    } else {
                        (MsgVal::Int(0), ji(0))
                    };
                    let route_v = parts.and_then(|p| p.get("route"));
                    let said = vec![
                        ("item", MsgVal::Str(named.clone())),
                        ("site", MsgVal::Str(b_name.to_string())),
                        ("stock", mv_or_zero(stock_v)),
                        ("use", mv_from_opt(fact.get("use"))),
                        ("route", mv_from_opt(route_v)),
                        ("weeks", weeks_mv),
                    ];
                    amt = Some(amt_val(weeks_json, "weeks", None, "", 1));
                    let has_sites = parts.is_some_and(|p| is_truthy(p.get("sites")));
                    let has_route = is_truthy(route_v);
                    if !has_sites && has_route {
                        mv_s(
                            "f.import.noplan.route",
                            "{item} has no standing import; {site} holds {stock:,}, {weeks:.1f} weeks of the {use:,} a week the factories eat beyond the {route:,} a week a route brings",
                            said,
                        )
                    } else if !has_sites {
                        mv_s(
                            "f.import.noplan",
                            "{item} has no standing import; {site} holds {stock:,}, {weeks:.1f} weeks of the {use:,} a week the factories eat",
                            said,
                        )
                    } else if has_route {
                        mv_s(
                            "f.import.noplan.sites.route",
                            "{item} has no standing import; {site} holds {stock:,}, {weeks:.1f} weeks of the {use:,} a week the factories and other sites draw beyond the {route:,} a week a route brings",
                            said,
                        )
                    } else {
                        mv_s(
                            "f.import.noplan.sites",
                            "{item} has no standing import; {site} holds {stock:,}, {weeks:.1f} weeks of the {use:,} a week the factories and other sites draw",
                            said,
                        )
                    }
                } else if is_smart {
                    let level_name = entry.and_then(|e| e.get("levelName"));
                    let set_v = fact.get("setTo");
                    let said = vec![
                        ("item", MsgVal::Str(named.clone())),
                        ("use", mv_from_opt(fact.get("use"))),
                        ("smart", smart),
                        ("at", mv_from_opt(level_name)),
                        ("set", mv_from_opt(set_v)),
                    ];
                    let has_at = is_truthy(level_name);
                    let has_set = is_truthy(set_v);
                    if has_at && has_set {
                        mv_s(
                            "f.import.smart.at.raise",
                            "{item}: this import needs to cover {use:,} a week and {smart}; raise the Smart Delivery stock at {at} to {set:,}",
                            said,
                        )
                    } else if has_at {
                        mv_s(
                            "f.import.smart.at",
                            "{item}: this import needs to cover {use:,} a week and {smart}; raise the Smart Delivery stock at {at}",
                            said,
                        )
                    } else if has_set {
                        mv_s(
                            "f.import.smart.raise",
                            "{item}: this import needs to cover {use:,} a week and {smart}; raise the Smart Delivery stock to {set:,}",
                            said,
                        )
                    } else {
                        mv_s(
                            "f.import.smart",
                            "{item}: this import needs to cover {use:,} a week and {smart}; raise the Smart Delivery stock",
                            said,
                        )
                    }
                } else if is_truthy(fact.get("setTo")) {
                    mv_s(
                        "f.import.order.raise",
                        "{item}: this import needs to cover {use:,} a week and the import order is {order:,}; raise it to {set:,}",
                        vec![
                            ("item", MsgVal::Str(named.clone())),
                            ("use", mv_from_opt(fact.get("use"))),
                            ("order", mv_or_zero(entry.and_then(|e| e.get("weekly")))),
                            ("set", mv_from_opt(fact.get("setTo"))),
                        ],
                    )
                } else {
                    mv_s(
                        "f.import.order",
                        "{item}: this import needs to cover {use:,} a week and the import order is {order:,}",
                        vec![
                            ("item", MsgVal::Str(named.clone())),
                            ("use", mv_from_opt(fact.get("use"))),
                            ("order", mv_or_zero(entry.and_then(|e| e.get("weekly")))),
                        ],
                    )
                };
                let use_f = f64_or0(fact.get("use"));
                notes.push(make_finding(
                    level_str(lvl),
                    js(b_name),
                    "feed",
                    mv_to_json(text),
                    Some(b_key.to_string()),
                    -(py_round_int(use_f / 7.0) as f64),
                    item.to_string(),
                    None,
                    false,
                    Some(JsonValue::Object(ev)),
                    Some(js(named)),
                    amt,
                ));
                continue;
            }

            if st == "noplan" {
                let passes = opt_usize(fact.get("passes"));
                let route_v = parts.and_then(|p| p.get("route"));
                let route_mv = mv_or_zero(route_v);
                let total_mv = add_two_nums(fact.get("use"), route_v);
                let set_mv = mv_or_zero_truthy(fact.get("setTo"));
                let (lasts_mv, lasts_n) = lasts_msg_with_n(fact.get("lasts"));
                let sender = passes
                    .and_then(|p| businesses.get(p))
                    .map(|biz| str_field(biz.get("name")).to_string())
                    .unwrap_or_default();
                let said = vec![
                    ("item", MsgVal::Str(named.clone())),
                    ("site", MsgVal::Str(b_name.to_string())),
                    ("use", mv_from_opt(fact.get("use"))),
                    ("route", route_mv),
                    ("total", total_mv),
                    ("set", set_mv),
                    ("lasts", lasts_mv),
                    ("sender", MsgVal::Str(sender)),
                ];
                let (group, text) = if passes.is_some() {
                    (
                        "unsourced",
                        mv_s(
                            "f.depot.noplan.passes",
                            "{item}: no standing supply brings it to {site}; the route from {sender} only passes on what it holds, {lasts} of the {use:,} a week {site} sends on; import {set:,} a week",
                            said,
                        ),
                    )
                } else if is_truthy(route_v) {
                    (
                        "order",
                        mv_s(
                            "f.depot.noplan.route",
                            "{item}: the routes into {site} bring {route:,} a week of the {total:,} a week it sends on, and no standing import brings the rest; import {set:,} a week",
                            said,
                        ),
                    )
                } else {
                    (
                        "unsourced",
                        mv_s(
                            "f.depot.noplan",
                            "{item}: nothing brings it to {site}, which sends on {use:,} a week; import {set:,} a week",
                            said,
                        ),
                    )
                };
                let use_f = f64_or0(fact.get("use"));
                let amt = if passes.is_some() {
                    Some(amt_val(ji(lasts_n), "days", None, "", 0))
                } else {
                    None
                };
                notes.push(make_finding(
                    level_str(lvl),
                    js(b_name),
                    group,
                    mv_to_json(text),
                    Some(b_key.to_string()),
                    -(py_round_int(use_f / 7.0) as f64),
                    item.to_string(),
                    None,
                    false,
                    Some(JsonValue::Object(ev)),
                    Some(js(named)),
                    amt,
                ));
                continue;
            }

            let cover = row.map_or(0.0, |r| f64_or0(r.get("cover")));
            if st == "paused" {
                let (text, amt) = if let Some(r) = row {
                    let rate_v = r.get("importPerDay").or_else(|| r.get("perDay"));
                    let t = mv_p(
                        "f.paused",
                        "{item} import is paused: {n} day left at {rate:,}/day",
                        "{item} import is paused: {n} days left at {rate:,}/day",
                        vec![
                            ("item", MsgVal::Str(named.clone())),
                            ("n", MsgVal::Int(py_round_int(cover))),
                            ("rate", mv_from_opt(rate_v)),
                        ],
                    );
                    let a = amt_val(rate_v.cloned().unwrap_or(ji(0)), "/day", None, "", 0);
                    (t, Some(a))
                } else {
                    (
                        mv_s(
                            "f.paused.bare",
                            "{item} import is paused",
                            vec![("item", MsgVal::Str(named.clone()))],
                        ),
                        None,
                    )
                };
                notes.push(make_finding(
                    level_str(lvl),
                    js(b_name),
                    "paused",
                    mv_to_json(text),
                    Some(b_key.to_string()),
                    cover,
                    item.to_string(),
                    None,
                    false,
                    Some(JsonValue::Object(ev)),
                    Some(js(named)),
                    amt,
                ));
                continue;
            }

            let (text, short_json) = order_text(businesses, fact, entry, row, &named);
            notes.push(make_finding(
                level_str(lvl),
                js(b_name),
                "order",
                mv_to_json(text),
                Some(b_key.to_string()),
                cover,
                item.to_string(),
                None,
                false,
                Some(JsonValue::Object(ev)),
                Some(js(named)),
                Some(amt_val(short_json, "units short", None, "", 0)),
            ));
        }
    }
    notes
}

struct OrderSaysUpdate {
    s_key: String,
    slug: String,
    said_cap: Option<JsonValue>,
    dem_differs: bool,
    said_dem: Option<JsonValue>,
}

pub fn order_says(businesses: &[JsonValue], supply: &mut JsonValue) {
    let mut updates: Vec<OrderSaysUpdate> = Vec::new();
    {
        let Some(facts) = supply.get("facts").and_then(|v| v.as_object()) else {
            return;
        };
        let depots = supply
            .get("factories")
            .and_then(|f| f.get("depots"))
            .and_then(|d| d.as_object());
        let labels = fact_labels(businesses, supply);
        let rows_cap = import_rows_map(supply, "cap");
        let rows_dem = import_rows_map(supply, "dem");

        for s_key in in_order(facts) {
            let Ok(s) = s_key.parse::<usize>() else {
                continue;
            };
            let Some(site_facts) = facts.get(s_key).and_then(|v| v.as_object()) else {
                continue;
            };
            for slug in in_order(site_facts) {
                let entry = depot_entry(depots, s, slug).filter(|m| !m.is_empty());
                let mut said_cap: Option<JsonValue> = None;
                let mut said_dem: Option<JsonValue> = None;
                for &mode in &SIZING_MODES {
                    let Some(fact) = supply_fact(facts, s, slug, mode) else {
                        continue;
                    };
                    let row = if mode == "dem" {
                        rows_dem.get(&(s, slug.to_string())).copied()
                    } else {
                        rows_cap.get(&(s, slug.to_string())).copied()
                    };
                    let ok = str_field(fact.get("role")) == "depot"
                        && str_field(fact.get("cad")) == "weekly"
                        && str_field(fact.get("st")) == "short"
                        && str_field(fact.get("why")) == "order"
                        && entry.is_some()
                        && !row.is_some_and(|r| str_field(r.get("coverFit")) == "short")
                        && (fact.get("passes").is_some_and(|v| !v.is_null())
                            || (str_field(fact.get("lvl")) == "warn"
                                && fact.get("lasts").is_some_and(|v| !v.is_null())));
                    if !ok {
                        continue;
                    }
                    let lbl = labels
                        .get(&(s, slug.to_string()))
                        .map(String::as_str)
                        .unwrap_or(slug);
                    let named = tok(Some(slug), Some(lbl));
                    let (t, _) = order_text(businesses, &fact, entry, row, &named);
                    let tj = mv_to_json(t);
                    if mode == "dem" {
                        said_dem = Some(tj);
                    } else {
                        said_cap = Some(tj);
                    }
                }
                let cap_text = said_cap.as_ref().and_then(json_text);
                let dem_text = said_dem.as_ref().and_then(json_text);
                let dem_differs = cap_text != dem_text;
                if said_cap.is_some() || dem_differs {
                    updates.push(OrderSaysUpdate {
                        s_key: s_key.to_string(),
                        slug: slug.to_string(),
                        said_cap,
                        dem_differs,
                        said_dem,
                    });
                }
            }
        }
    }

    if let Some(facts) = supply.get_mut("facts").and_then(|v| v.as_object_mut()) {
        for upd in updates {
            if let Some(base) = facts
                .get_mut(&upd.s_key)
                .and_then(|v| v.as_object_mut())
                .and_then(|m| m.get_mut(&upd.slug))
                .and_then(|v| v.as_object_mut())
            {
                if let Some(cap_v) = upd.said_cap {
                    base.insert("says".to_string(), cap_v);
                }
                if upd.dem_differs {
                    let dem_entry = base
                        .entry("dem".to_string())
                        .or_insert_with(|| JsonValue::Object(Map::new()));
                    if !dem_entry.is_object() {
                        *dem_entry = JsonValue::Object(Map::new());
                    }
                    if let Some(dem_obj) = dem_entry.as_object_mut() {
                        dem_obj.insert("says".to_string(), upd.said_dem.unwrap_or(JsonValue::Null));
                    }
                }
            }
        }
    }
}

fn unnamed_notes(
    businesses: &[JsonValue],
    sites: &[&JsonValue],
    silent: &HashSet<String>,
) -> Vec<Finding> {
    let mut notes = Vec::new();
    for site in sites {
        let Some(s) = opt_usize(site.get("s")) else {
            continue;
        };
        let Some(business) = businesses.get(s) else {
            continue;
        };
        let b_key = str_field(business.get("key"));
        if silent.contains(b_key) {
            continue;
        }
        let b_name = str_field(business.get("name"));
        let empty: Vec<JsonValue> = Vec::new();
        let unnamed = site
            .get("unnamed")
            .and_then(|v| v.as_array())
            .unwrap_or(&empty);
        for (is_idle, group, level) in [(true, "unset", "critical"), (false, "unnamed", "warn")] {
            let rows: Vec<&JsonValue> = unnamed
                .iter()
                .filter(|u| is_truthy(u.get("idle")) == is_idle)
                .collect();
            let machines: i64 = rows.iter().map(|u| i64_or0(u.get("machines"))).sum();
            if machines == 0 {
                continue;
            }
            let mut spots: BTreeMap<String, MsgVal> = BTreeMap::new();
            for u in &rows {
                let ws = str_field(u.get("workstation"));
                let ws_key = u.get("workstationKey").and_then(|v| v.as_str());
                if let Some(slots) = u.get("slots").and_then(|v| v.as_array()) {
                    for slot in slots {
                        let slot_s = match slot.as_i64() {
                            Some(i) => i.to_string(),
                            None => slot.to_string(),
                        };
                        let label = format!("{ws} #{slot_s}");
                        let spot = mv_s(
                            "f.unnamed.spot",
                            "{station} #{slot}",
                            vec![
                                ("station", MsgVal::Str(tok(ws_key, Some(ws)))),
                                ("slot", MsgVal::from_json(slot)),
                            ],
                        );
                        spots.insert(label, spot);
                    }
                }
            }
            let where_s = spots.keys().cloned().collect::<Vec<_>>().join(", ");
            let shown = if spots.is_empty() {
                MsgVal::Str(String::new())
            } else {
                msg_list(spots.into_values().collect())
            };
            let text = if is_idle {
                mv_p(
                    "f.unset",
                    "{n} machine at {spots} has no recipe set: staffed and rented, making nothing",
                    "{n} machines at {spots} have no recipe set: staffed and rented, making nothing",
                    vec![("n", MsgVal::Int(machines)), ("spots", shown.clone())],
                )
            } else {
                mv_p(
                    "f.unnamed",
                    "{n} machine at {spots} runs a recipe without usable details. Its inputs are missing from the totals; name unknown recipes or load matching game text to include them",
                    "{n} machines at {spots} run a recipe without usable details. Its inputs are missing from the totals; name unknown recipes or load matching game text to include them",
                    vec![("n", MsgVal::Int(machines)), ("spots", shown.clone())],
                )
            };
            notes.push(make_finding(
                level,
                js(b_name),
                group,
                mv_to_json(text),
                Some(b_key.to_string()),
                -(machines as f64),
                where_s,
                None,
                false,
                None,
                Some(mv_to_json(shown)),
                Some(amt_val(
                    ji(machines),
                    if machines == 1 { "machine" } else { "machines" },
                    None,
                    "",
                    0,
                )),
            ));
        }
    }
    notes
}

fn staff_notes(
    businesses: &[JsonValue],
    sites: &[&JsonValue],
    silent: &HashSet<String>,
    mode: &str,
) -> Vec<Finding> {
    let mut notes = Vec::new();
    let staff_hours_i = STAFF_HOURS as i64;
    let empty: Vec<JsonValue> = Vec::new();

    for site in sites {
        let Some(s) = opt_usize(site.get("s")) else {
            continue;
        };
        let Some(business) = businesses.get(s) else {
            continue;
        };
        let b_key = str_field(business.get("key"));
        if silent.contains(b_key) {
            continue;
        }
        let b_name = str_field(business.get("name"));
        let lines_iter = site
            .get("lines")
            .and_then(|v| v.as_array())
            .unwrap_or(&empty)
            .iter()
            .chain(
                site.get("unnamed")
                    .and_then(|v| v.as_array())
                    .unwrap_or(&empty)
                    .iter(),
            );
        for line in lines_iter {
            if mode == "dem" && is_truthy(line.get("demandApproximate")) {
                continue;
            }
            let has_item = is_truthy(line.get("item"));
            let name = if has_item {
                str_field(line.get("item"))
            } else {
                str_field(line.get("workstation"))
            };
            let named = if has_item {
                tok(
                    line.get("slug").and_then(|v| v.as_str()),
                    line.get("item").and_then(|v| v.as_str()),
                )
            } else {
                tok(
                    line.get("workstationKey").and_then(|v| v.as_str()),
                    line.get("workstation").and_then(|v| v.as_str()),
                )
            };
            let week = if mode == "dem"
                && let Some(nh) = line.get("needHours").filter(|v| is_truthy(Some(*v)))
            {
                i64_or0(nh.get("dem")) * 7
            } else {
                staff_hours_i
            };
            let Some(gaps) = line.get("gaps").and_then(|v| v.as_array()) else {
                continue;
            };
            let rate = f64_or0(line.get("rate"));
            for machine in gaps {
                let hours = i64_or0(machine.get("hours"));
                if hours >= week {
                    continue;
                }
                let share = (hours as f64) / (week as f64);
                let lost = py_round_int(((week - hours) as f64) / 7.0 * rate);
                let slot_v = machine.get("slot").cloned().unwrap_or(ji(0));
                let slot_s = match slot_v.as_i64() {
                    Some(i) => i.to_string(),
                    None => slot_v.to_string(),
                };
                let subject = format!("{name} at position {slot_s}");
                let said = vec![
                    ("item", MsgVal::Str(named.clone())),
                    ("slot", MsgVal::from_json(&slot_v)),
                    ("hours", mv_from_opt(machine.get("hours"))),
                    ("week", MsgVal::Int(week)),
                    ("off", mv_from_opt(machine.get("off"))),
                ];
                let text = if week < staff_hours_i {
                    if lost != 0 {
                        let mut params = Vec::with_capacity(6);
                        params.push(("lost", MsgVal::Int(lost)));
                        params.extend(said);
                        mv_s(
                            "sp.py.staff.needed.lost",
                            "{item} machine at list position {slot} is staffed {hours} of {week} hours needed; nobody on it {off}; {lost:,} a day not made",
                            params,
                        )
                    } else {
                        mv_s(
                            "sp.py.staff.needed",
                            "{item} machine at list position {slot} is staffed {hours} of {week} hours needed; nobody on it {off}",
                            said,
                        )
                    }
                } else if lost != 0 {
                    let mut params = Vec::with_capacity(6);
                    params.push(("lost", MsgVal::Int(lost)));
                    params.extend(said);
                    mv_s(
                        "sp.py.staff.lost",
                        "{item} machine at list position {slot} is staffed {hours} of {week} hours; nobody on it {off}; {lost:,} a day not made",
                        params,
                    )
                } else {
                    mv_s(
                        "sp.py.staff",
                        "{item} machine at list position {slot} is staffed {hours} of {week} hours; nobody on it {off}",
                        said,
                    )
                };
                let named_msg = mv_s(
                    "sp.py.staff.named",
                    "{item} at position {slot}",
                    vec![
                        ("item", MsgVal::Str(named.clone())),
                        ("slot", MsgVal::from_json(&slot_v)),
                    ],
                );
                let mut ev = Map::new();
                ev.insert("slot".to_string(), slot_v);
                ev.insert(
                    "slug".to_string(),
                    line.get("slug").cloned().unwrap_or(JsonValue::Null),
                );
                notes.push(make_finding(
                    if share < STAFF_CRITICAL {
                        "critical"
                    } else {
                        "warn"
                    },
                    js(b_name),
                    "staff",
                    mv_to_json(text),
                    Some(b_key.to_string()),
                    hours as f64,
                    subject,
                    None,
                    false,
                    Some(JsonValue::Object(ev)),
                    Some(mv_to_json(named_msg)),
                    Some(amt_val(
                        machine.get("hours").cloned().unwrap_or(ji(0)),
                        "hours staffed",
                        Some(ji(week)),
                        "",
                        0,
                    )),
                ));
            }
        }
    }
    notes
}

fn feed_target_text(raise_it: bool, stalled: bool, own: bool, said: Vec<(&str, MsgVal)>) -> MsgVal {
    if raise_it && stalled && own {
        return mv_p(
            "f.feed.target.raise.stalled.resume",
            "{item} top-up of {target:,} covers {n} hour of a {per:,}/day line; raise it to {set:,}; and none arrived last week though {depot} holds {stock:,}; or resume the paused {item} import to {site}",
            "{item} top-up of {target:,} covers {n} hours of a {per:,}/day line; raise it to {set:,}; and none arrived last week though {depot} holds {stock:,}; or resume the paused {item} import to {site}",
            said,
        );
    }
    if raise_it && stalled {
        return mv_p(
            "f.feed.target.raise.stalled",
            "{item} top-up of {target:,} covers {n} hour of a {per:,}/day line; raise it to {set:,}; and none arrived last week though {depot} holds {stock:,}",
            "{item} top-up of {target:,} covers {n} hours of a {per:,}/day line; raise it to {set:,}; and none arrived last week though {depot} holds {stock:,}",
            said,
        );
    }
    if raise_it && own {
        return mv_p(
            "f.feed.target.raise.resume",
            "{item} top-up of {target:,} covers {n} hour of a {per:,}/day line; raise it to {set:,}; or resume the paused {item} import to {site}",
            "{item} top-up of {target:,} covers {n} hours of a {per:,}/day line; raise it to {set:,}; or resume the paused {item} import to {site}",
            said,
        );
    }
    if raise_it {
        return mv_p(
            "f.feed.target.raise",
            "{item} top-up of {target:,} covers {n} hour of a {per:,}/day line; raise it to {set:,}",
            "{item} top-up of {target:,} covers {n} hours of a {per:,}/day line; raise it to {set:,}",
            said,
        );
    }
    if stalled && own {
        return mv_p(
            "f.feed.target.stalled.resume",
            "{item} top-up of {target:,} covers {n} hour of a {per:,}/day line; and none arrived last week though {depot} holds {stock:,}; or resume the paused {item} import to {site}",
            "{item} top-up of {target:,} covers {n} hours of a {per:,}/day line; and none arrived last week though {depot} holds {stock:,}; or resume the paused {item} import to {site}",
            said,
        );
    }
    if stalled {
        return mv_p(
            "f.feed.target.stalled",
            "{item} top-up of {target:,} covers {n} hour of a {per:,}/day line; and none arrived last week though {depot} holds {stock:,}",
            "{item} top-up of {target:,} covers {n} hours of a {per:,}/day line; and none arrived last week though {depot} holds {stock:,}",
            said,
        );
    }
    if own {
        return mv_p(
            "f.feed.target.resume",
            "{item} top-up of {target:,} covers {n} hour of a {per:,}/day line; or resume the paused {item} import to {site}",
            "{item} top-up of {target:,} covers {n} hours of a {per:,}/day line; or resume the paused {item} import to {site}",
            said,
        );
    }
    mv_p(
        "f.feed.target",
        "{item} top-up of {target:,} covers {n} hour of a {per:,}/day line",
        "{item} top-up of {target:,} covers {n} hours of a {per:,}/day line",
        said,
    )
}

fn overlay_dem(base: &Map<String, JsonValue>, mode: &str) -> Map<String, JsonValue> {
    let mut out = base.clone();
    if mode == "dem"
        && let Some(dem) = base.get("dem").and_then(|v| v.as_object())
        && !dem.is_empty()
    {
        for (k, v) in dem {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

fn feed_notes(
    businesses: &[JsonValue],
    sites: &[&JsonValue],
    silent: &HashSet<String>,
    mode: &str,
) -> Vec<Finding> {
    let mut notes = Vec::new();
    for site in sites {
        let Some(s) = opt_usize(site.get("s")) else {
            continue;
        };
        let Some(business) = businesses.get(s) else {
            continue;
        };
        let b_key = str_field(business.get("key"));
        if silent.contains(b_key) {
            continue;
        }
        let b_name = str_field(business.get("name"));
        let Some(needs) = site.get("needs").and_then(|v| v.as_array()) else {
            continue;
        };
        for base_v in needs {
            let Some(base) = base_v.as_object() else {
                continue;
            };
            if is_truthy(base.get("directImport")) {
                continue;
            }
            let row = overlay_dem(base, mode);
            let status = str_field(row.get("status"));
            let why = str_field(row.get("why"));
            let per_day_v = row.get("use").or_else(|| base.get("perDay"));
            let per_day_f = f64_or0(per_day_v);
            let depot = if let Some(fidx) = opt_usize(row.get("from"))
                && fidx < businesses.len()
            {
                MsgVal::Str(str_field(businesses[fidx].get("name")).to_string())
            } else {
                mv_s("f.feed.depot", "the depot", vec![])
            };
            let empty_arr: Vec<JsonValue> = Vec::new();
            let slugs = row
                .get("lineSlugs")
                .and_then(|v| v.as_array())
                .unwrap_or(&empty_arr);
            let lines_arr = row
                .get("lines")
                .and_then(|v| v.as_array())
                .unwrap_or(&empty_arr);
            let lines: Vec<MsgVal> = lines_arr
                .iter()
                .take(3)
                .enumerate()
                .map(|(i, l)| {
                    let sl = slugs.get(i).and_then(|v| v.as_str());
                    MsgVal::Str(tok(sl, l.as_str()))
                })
                .collect();
            let row_item = str_field(row.get("item"));
            let item = tok(row.get("slug").and_then(|v| v.as_str()), Some(row_item));
            if status == "noplan" && row.get("via").is_some_and(|v| !v.is_null()) {
                continue;
            }
            let own = is_truthy(row.get("ownPaused"));
            let mut said: Vec<(&str, MsgVal)> = vec![
                ("item", MsgVal::Str(item.clone())),
                ("per", mv_from_opt(per_day_v)),
                ("depot", depot),
                ("site", MsgVal::Str(b_name.to_string())),
            ];
            let mut amt = amt_val(
                per_day_v.cloned().unwrap_or(ji(0)),
                "/day needed",
                None,
                "",
                0,
            );

            let text = if status == "noplan" {
                amt = amt_val(per_day_v.cloned().unwrap_or(ji(0)), "/day", None, "", 0);
                said.push((
                    "lines",
                    if lines.is_empty() {
                        MsgVal::Str(String::new())
                    } else {
                        msg_list(lines)
                    },
                ));
                if own {
                    mv_s(
                        "f.feed.noplan.resume",
                        "{item} feeds {lines} at {per:,}/day but no depot tops it up; or resume the paused {item} import to {site}",
                        said,
                    )
                } else {
                    mv_s(
                        "f.feed.noplan",
                        "{item} feeds {lines} at {per:,}/day but no depot tops it up",
                        said,
                    )
                }
            } else if status == "short" && why == "target" {
                let raise_to = if row.contains_key("setTo") {
                    row.get("setTo")
                } else {
                    base.get("raiseTarget")
                };
                let hours_n = if per_day_f != 0.0 {
                    py_round_int(f64_or0(row.get("target")) / per_day_f * 24.0)
                } else {
                    0
                };
                said.push(("target", mv_from_opt(row.get("target"))));
                said.push(("n", MsgVal::Int(hours_n)));
                said.push(("set", mv_from_opt(raise_to)));
                let stalled = is_truthy(row.get("stalled"));
                if stalled {
                    said.push(("stock", mv_from_opt(row.get("depotStock"))));
                }
                amt = amt_val(ji(hours_n), "hours covered", None, "", 0);
                feed_target_text(is_truthy(raise_to), stalled, own, said)
            } else if status == "short" && why == "dry" {
                said.push(("arrives", mv_from_opt(row.get("arrives"))));
                said.push(("stock", mv_from_opt(row.get("depotStock"))));
                if own {
                    mv_s(
                        "f.feed.dry.resume",
                        "{item} arrives at {arrives:,}/day against {per:,} needed and {depot} holds {stock:,}; the import is not keeping up; or resume the paused {item} import to {site}",
                        said,
                    )
                } else {
                    mv_s(
                        "f.feed.dry",
                        "{item} arrives at {arrives:,}/day against {per:,} needed and {depot} holds {stock:,}; the import is not keeping up",
                        said,
                    )
                }
            } else if status == "stalled" && why == "notDrawn" {
                said.push(("arrives", mv_from_opt(row.get("arrives"))));
                said.push(("stock", mv_from_opt(row.get("depotStock"))));
                if own {
                    mv_s(
                        "f.feed.notdrawn.resume",
                        "{item} arrives at {arrives:,}/day against {per:,} needed while {depot} holds {stock:,}; it isn't reaching the factory; or resume the paused {item} import to {site}",
                        said,
                    )
                } else {
                    mv_s(
                        "f.feed.notdrawn",
                        "{item} arrives at {arrives:,}/day against {per:,} needed while {depot} holds {stock:,}; it isn't reaching the factory",
                        said,
                    )
                }
            } else {
                continue;
            };

            let mut ev = Map::new();
            ev.insert(
                "slug".to_string(),
                row.get("slug").cloned().unwrap_or(JsonValue::Null),
            );
            notes.push(make_finding(
                level_str(str_field(row.get("level"))),
                js(b_name),
                "feed",
                mv_to_json(text),
                Some(b_key.to_string()),
                -f64_or0(base.get("perDay")),
                row_item.to_string(),
                None,
                false,
                Some(JsonValue::Object(ev)),
                Some(js(item)),
                Some(amt),
            ));
        }
    }
    notes
}

fn notrouted_text(one: bool, needs: bool, held: bool, said: Vec<(&str, MsgVal)>) -> MsgVal {
    if one && needs && held {
        return mv_s(
            "f.notrouted.one.needs.held",
            "{site} holds {stock:,} {item} no plan sends on; {who} needs {per:,}/day and holds {days}",
            said,
        );
    }
    if one && needs {
        return mv_s(
            "f.notrouted.one.needs",
            "{site} holds {stock:,} {item} no plan sends on; {who} needs {per:,}/day",
            said,
        );
    }
    if one && held {
        return mv_s(
            "f.notrouted.one.sells.held",
            "{site} holds {stock:,} {item} no plan sends on; {who} sells {per:,}/day and holds {days}",
            said,
        );
    }
    if one {
        return mv_s(
            "f.notrouted.one.sells",
            "{site} holds {stock:,} {item} no plan sends on; {who} sells {per:,}/day",
            said,
        );
    }
    if needs && held {
        return mv_s(
            "f.notrouted.need.held",
            "{site} holds {stock:,} {item} no plan sends on; {who} need {per:,}/day and hold {days}",
            said,
        );
    }
    if needs {
        return mv_s(
            "f.notrouted.need",
            "{site} holds {stock:,} {item} no plan sends on; {who} need {per:,}/day",
            said,
        );
    }
    if held {
        return mv_s(
            "f.notrouted.sell.held",
            "{site} holds {stock:,} {item} no plan sends on; {who} sell {per:,}/day and hold {days}",
            said,
        );
    }
    mv_s(
        "f.notrouted.sell",
        "{site} holds {stock:,} {item} no plan sends on; {who} sell {per:,}/day",
        said,
    )
}

fn idle_why(row: &Map<String, JsonValue>) -> Option<&str> {
    if let Some(w) = row.get("why").and_then(|v| v.as_str())
        && !w.is_empty()
    {
        return Some(w);
    }
    if is_truthy(row.get("dead")) {
        Some("notMoving")
    } else {
        None
    }
}

fn idle_notes(
    businesses: &[JsonValue],
    idle: &[JsonValue],
    silent: &HashSet<String>,
    mode: &str,
) -> Vec<Finding> {
    let mut rows: Vec<Map<String, JsonValue>> = Vec::new();
    for row_v in idle {
        let Some(row) = row_v.as_object() else {
            continue;
        };
        let in_mode = match row.get("modes").and_then(|v| v.as_array()) {
            Some(arr) => arr.iter().any(|m| m.as_str() == Some(mode)),
            None => mode == "cap",
        };
        if !in_mode {
            continue;
        }
        rows.push(overlay_dem(row, mode));
    }
    let live: Vec<&Map<String, JsonValue>> = rows
        .iter()
        .filter(|r| {
            opt_usize(r.get("s"))
                .and_then(|s| businesses.get(s))
                .is_some_and(|b| !silent.contains(str_field(b.get("key"))))
        })
        .collect();

    let worth_of = |row: &Map<String, JsonValue>| -> Option<f64> {
        if !is_truthy(row.get("price")) {
            return None;
        }
        let weeks = if is_truthy(row.get("weeks")) {
            f64_or0(row.get("weeks"))
        } else {
            f64_or0(row.get("stock")) / f64_or0(row.get("perWeek")).max(1.0)
        };
        Some(f64_or0(row.get("value")) / (weeks * 7.0).max(1.0))
    };

    let mut notes = Vec::new();
    for &row in &live {
        let why = idle_why(row);
        if matches!(why, None | Some("targetHigh")) {
            continue;
        }
        let s = opt_usize(row.get("s")).unwrap();
        let biz = &businesses[s];
        let name = str_field(biz.get("name"));
        let key = str_field(biz.get("key"));
        let slug = str_field(row.get("slug"));
        let row_item = str_field(row.get("item"));
        let mut ev = Map::new();
        ev.insert("slug".to_string(), js(slug));
        let item = tok(Some(slug), Some(row_item));

        if why == Some("notRouted") {
            let empty_arr: Vec<JsonValue> = Vec::new();
            let unfed = row
                .get("unfed")
                .and_then(|v| v.as_array())
                .unwrap_or(&empty_arr);
            let sites: Vec<&JsonValue> = unfed
                .iter()
                .filter_map(|u| {
                    u.as_array()
                        .and_then(|a| opt_usize(a.first()))
                        .and_then(|idx| businesses.get(idx))
                })
                .collect();
            let types: HashSet<&str> = sites.iter().map(|b| str_field(b.get("type"))).collect();
            let who = if sites.len() == 1 {
                MsgVal::Str(str_field(sites[0].get("name")).to_string())
            } else if types.len() == 1 {
                let t = *types.iter().next().unwrap();
                let pl = plural(t).to_lowercase();
                mv_p(
                    "f.notrouted.type",
                    "{n} {type}",
                    "{n} {type}",
                    vec![
                        ("n", MsgVal::Int(sites.len() as i64)),
                        (
                            "type",
                            MsgVal::Str(tok(
                                sites[0].get("typeSlug").and_then(|v| v.as_str()),
                                Some(pl.as_str()),
                            )),
                        ),
                    ],
                )
            } else {
                mv_p(
                    "f.notrouted.sites",
                    "{n} sites",
                    "{n} sites",
                    vec![("n", MsgVal::Int(sites.len() as i64))],
                )
            };
            let days: Vec<f64> = unfed
                .iter()
                .filter_map(|u| u.as_array().and_then(|a| a.get(2)).and_then(|v| v.as_f64()))
                .collect();
            let (per_mv, _) = sum_nums(unfed.iter().map(|u| u.as_array().and_then(|a| a.get(1))));
            let per_json = mv_to_json(per_mv.clone());
            let days_mv = if !days.is_empty() {
                let avg = days.iter().sum::<f64>() / (days.len() as f64);
                mv_p(
                    "f.notrouted.days",
                    "~{n:,} day",
                    "~{n:,} days",
                    vec![("n", MsgVal::Int(py_round_int(avg)))],
                )
            } else {
                MsgVal::Str(String::new())
            };
            let said = vec![
                ("site", MsgVal::Str(name.to_string())),
                ("stock", mv_from_opt(row.get("stock"))),
                ("item", MsgVal::Str(item.clone())),
                ("who", who),
                ("per", per_mv),
                ("days", days_mv),
            ];
            let text = notrouted_text(
                sites.len() == 1,
                sites.iter().all(|b| str_field(b.get("status")) != "retail"),
                !days.is_empty(),
                said,
            );
            notes.push(make_finding(
                "warn",
                js(name),
                "notrouted",
                mv_to_json(text),
                Some(key.to_string()),
                -f64_or0(row.get("stock")),
                row_item.to_string(),
                None,
                false,
                Some(JsonValue::Object(ev)),
                Some(js(item)),
                Some(amt_val(per_json, "/day", None, "", 0)),
            ));
        } else if why == Some("notMoving") {
            let text = if let Some(rf) = opt_usize(row.get("routedFrom"))
                && rf < businesses.len()
            {
                mv_s(
                    "f.dead.route",
                    "{stock:,} {item} held with nothing moving out; {src} tops it up to {target:,} here and no plan sends it on: add a plan to the shops that should get it, or stop the top-up",
                    vec![
                        ("stock", mv_from_opt(row.get("stock"))),
                        ("item", MsgVal::Str(item.clone())),
                        ("target", mv_from_opt(row.get("target"))),
                        (
                            "src",
                            MsgVal::Str(str_field(businesses[rf].get("name")).to_string()),
                        ),
                    ],
                )
            } else {
                mv_s(
                    "f.dead",
                    "{stock:,} {item} held with nothing moving out",
                    vec![
                        ("stock", mv_from_opt(row.get("stock"))),
                        ("item", MsgVal::Str(item.clone())),
                    ],
                )
            };
            notes.push(make_finding(
                "info",
                js(name),
                "dead",
                mv_to_json(text),
                Some(key.to_string()),
                -f64_or0(row.get("stock")),
                row_item.to_string(),
                worth_of(row),
                false,
                Some(JsonValue::Object(ev)),
                Some(js(item)),
                None,
            ));
        } else if why == Some("importHigh") {
            let level_mv = mv_or_zero_truthy(row.get("importLevel"));
            let level_f = if is_truthy(row.get("importLevel")) {
                f64_or0(row.get("importLevel"))
            } else {
                0.0
            };
            let of_val = level_f / f64_or0(row.get("perWeek")).max(1.0);
            let said = vec![
                ("stock", mv_from_opt(row.get("stock"))),
                ("item", MsgVal::Str(item.clone())),
                ("weeks", mv_from_opt(row.get("weeks"))),
                ("level", level_mv),
                ("of", MsgVal::Float(of_val)),
            ];
            let text = if is_truthy(row.get("smart")) {
                mv_s(
                    "f.dead.import.smart",
                    "{stock:,} {item} is {weeks:.0f} weeks of what it feeds; Smart Delivery keeps {level:,} in stock, {of:.0f} weeks of it, so lower the import",
                    said,
                )
            } else {
                mv_s(
                    "f.dead.import",
                    "{stock:,} {item} is {weeks:.0f} weeks of what it feeds; the import brings {level:,} a week, {of:.0f} weeks of it, so lower the import",
                    said,
                )
            };
            notes.push(make_finding(
                "info",
                js(name),
                "dead",
                mv_to_json(text),
                Some(key.to_string()),
                -f64_or0(row.get("stock")),
                row_item.to_string(),
                worth_of(row),
                false,
                Some(JsonValue::Object(ev)),
                Some(js(item)),
                Some(amt_val(
                    shown_f64(f64_or0(row.get("weeks")), 0),
                    "weeks",
                    None,
                    "",
                    0,
                )),
            ));
        } else {
            let text = mv_s(
                "f.dead.weeks",
                "{stock:,} {item} is {weeks:.0f} weeks of what leaves",
                vec![
                    ("stock", mv_from_opt(row.get("stock"))),
                    ("item", MsgVal::Str(item.clone())),
                    ("weeks", mv_from_opt(row.get("weeks"))),
                ],
            );
            notes.push(make_finding(
                "info",
                js(name),
                "dead",
                mv_to_json(text),
                Some(key.to_string()),
                -f64_or0(row.get("stock")),
                row_item.to_string(),
                worth_of(row),
                false,
                Some(JsonValue::Object(ev)),
                Some(js(item)),
                Some(amt_val(
                    shown_f64(f64_or0(row.get("weeks")), 0),
                    "weeks",
                    None,
                    "",
                    0,
                )),
            ));
        }
    }

    struct TargetBucket<'a> {
        target_mv: MsgVal,
        target_f: f64,
        rows: Vec<&'a Map<String, JsonValue>>,
    }
    let mut by_target: Vec<TargetBucket<'_>> = Vec::new();
    let mut target_idx: HashMap<u64, usize> = HashMap::new();
    for &row in &live {
        let why = idle_why(row);
        if matches!(why, None | Some("targetHigh")) {
            let t_mv = mv_or_zero_truthy(row.get("target"));
            let t_f = if is_truthy(row.get("target")) {
                f64_or0(row.get("target"))
            } else {
                0.0
            };
            let bits = f64_eq_bits(t_f);
            if let Some(&idx) = target_idx.get(&bits) {
                by_target[idx].rows.push(row);
            } else {
                target_idx.insert(bits, by_target.len());
                by_target.push(TargetBucket {
                    target_mv: t_mv,
                    target_f: t_f,
                    rows: vec![row],
                });
            }
        }
    }

    for TargetBucket {
        target_mv,
        target_f,
        rows,
    } in by_target
    {
        let mut item_set: BTreeSet<&str> = BTreeSet::new();
        let mut slug_of: HashMap<&str, &str> = HashMap::new();
        let mut site_set: HashSet<usize> = HashSet::new();
        let mut sum_per_week = 0.0f64;
        let mut worth_sum = 0.0f64;
        for r in &rows {
            let it = str_field(r.get("item"));
            let sl = str_field(r.get("slug"));
            item_set.insert(it);
            slug_of.insert(it, sl);
            if let Some(s) = opt_usize(r.get("s")) {
                site_set.insert(s);
            }
            sum_per_week += f64_or0(r.get("perWeek"));
            if is_truthy(r.get("price")) {
                worth_sum += f64_or0(r.get("value")) / (f64_or0(r.get("weeks")) * 7.0).max(1.0);
            }
        }
        let items: Vec<&str> = item_set.into_iter().collect();
        let shown = msg_list(
            items
                .iter()
                .map(|&i| MsgVal::Str(tok(slug_of.get(i).copied(), Some(i))))
                .collect(),
        );
        let sites_count = site_set.len();
        let daily = sum_per_week / 7.0 / (rows.len() as f64);
        let (stock_mv, stock_f) = sum_nums(rows.iter().map(|r| r.get("stock")));
        let stock_json = mv_to_json(stock_mv.clone());
        let worth = if worth_sum != 0.0 {
            Some(worth_sum)
        } else {
            None
        };

        let (text, amt) = if target_f != 0.0 && daily != 0.0 {
            let x = target_f / daily;
            let a = amt_val(shown_f64(x, 0), "daily sales", None, "x", 0);
            let t = mv_p(
                "f.target",
                "{items} top-up target of {target:,} is {x:.0f}x daily sales in {n} shop; lower the target",
                "{items} top-up target of {target:,} is {x:.0f}x daily sales in {n} shops; lower the target",
                vec![
                    ("items", shown),
                    ("target", target_mv),
                    ("x", MsgVal::Float(x)),
                    ("n", MsgVal::Int(sites_count as i64)),
                ],
            );
            (t, a)
        } else {
            let weeks = stock_f / sum_per_week.max(1.0);
            let t = mv_p(
                "f.target.units",
                "{units:,} units of {items} across {n} site is {weeks:.0f} weeks of supply",
                "{units:,} units of {items} across {n} sites is {weeks:.0f} weeks of supply",
                vec![
                    ("units", stock_mv),
                    ("items", shown),
                    ("n", MsgVal::Int(sites_count as i64)),
                    ("weeks", MsgVal::Float(weeks)),
                ],
            );
            let a = amt_val(stock_json, "units", None, "", 0);
            (t, a)
        };

        let one = if sites_count == 1 {
            opt_usize(rows[0].get("s")).and_then(|s| businesses.get(s))
        } else {
            None
        };
        let site = if let Some(b) = one {
            js(str_field(b.get("name")))
        } else {
            mv_to_json(mv_p(
                "f.target.site",
                "{n} shop",
                "{n} shops",
                vec![("n", MsgVal::Int(sites_count as i64))],
            ))
        };
        let first_item = items[0];
        let mut ev = Map::new();
        if one.is_some() {
            let first_slug = rows
                .iter()
                .find(|r| str_field(r.get("item")) == first_item)
                .map(|r| str_field(r.get("slug")))
                .unwrap_or("");
            ev.insert("slug".to_string(), js(first_slug));
        } else {
            ev.insert(
                "slug".to_string(),
                js(slug_of.get(first_item).copied().unwrap_or("")),
            );
            let mut best_s = 0i64;
            let mut best_key: Option<(f64, i64)> = None;
            for r in &rows {
                if str_field(r.get("item")) != first_item {
                    continue;
                }
                let rk = (f64_or0(r.get("stock")), -i64_or0(r.get("s")));
                let better = match best_key {
                    None => true,
                    Some((bs, bneg)) => rk.0 > bs || (rk.0 == bs && rk.1 > bneg),
                };
                if better {
                    best_key = Some(rk);
                    best_s = i64_or0(r.get("s"));
                }
            }
            ev.insert("s".to_string(), ji(best_s));
        }

        notes.push(make_finding(
            "info",
            site,
            "target",
            mv_to_json(text),
            one.map(|b| str_field(b.get("key")).to_string()),
            -stock_f,
            first_item.to_string(),
            worth,
            false,
            Some(JsonValue::Object(ev)),
            Some(js(tok(slug_of.get(first_item).copied(), Some(first_item)))),
            Some(amt),
        ));
    }
    notes
}

fn summary_msg(group: &str, n: usize, subject: MsgVal) -> Option<MsgVal> {
    let params = vec![("n", MsgVal::Int(n as i64)), ("subject", subject)];
    match group {
        "shortfall" => Some(mv_p(
            "f.sum.shortfall",
            "{n} item runs dry before its next delivery; soonest {subject}",
            "{n} items run dry before their next delivery; soonest {subject}",
            params,
        )),
        "order" => Some(mv_p(
            "f.sum.order",
            "{n} weekly order cannot cover its own week; worst {subject}",
            "{n} weekly orders cannot cover their own week; worst {subject}",
            params,
        )),
        "paused" => Some(mv_p(
            "f.sum.paused",
            "{n} import is paused; soonest to run out is {subject}",
            "{n} imports are paused; soonest to run out is {subject}",
            params,
        )),
        "outruns" => Some(mv_p(
            "f.sum.outruns",
            "{n} product outsells its daily top-up; worst {subject}",
            "{n} products outsell their daily top-up; worst {subject}",
            params,
        )),
        "topup" => Some(mv_p(
            "f.sum.topup",
            "{n} product outruns the depot's daily top-up; worst {subject}",
            "{n} products outrun the depot's daily top-up; worst {subject}",
            params,
        )),
        "wholesale" => Some(mv_p(
            "f.sum.wholesale",
            "{n} product's wholesale deliveries fall short or arrive too late; worst {subject}",
            "{n} products' wholesale deliveries fall short or arrive too late; worst {subject}",
            params,
        )),
        "unsourced" => Some(mv_p(
            "f.sum.unsourced",
            "{n} product nothing upstream supplies; largest {subject}",
            "{n} products nothing upstream supplies; largest {subject}",
            params,
        )),
        "unplanned" => Some(mv_p(
            "f.sum.unplanned",
            "{n} stocked product is on no distribution plan; largest {subject}",
            "{n} stocked products are on no distribution plan; largest {subject}",
            params,
        )),
        "dead" => Some(mv_p(
            "f.sum.dead",
            "{n} product sits idle; largest {subject}",
            "{n} products sit idle; largest {subject}",
            params,
        )),
        "notrouted" => Some(mv_p(
            "f.sum.notrouted",
            "{n} product is held where no plan sends it on; largest {subject}",
            "{n} products are held where no plan sends them on; largest {subject}",
            params,
        )),
        "feed" => Some(mv_p(
            "f.sum.feed",
            "{n} factory input is not fed as the machines need; largest {subject}",
            "{n} factory inputs are not fed as the machines need; largest {subject}",
            params,
        )),
        "staff" => Some(mv_p(
            "f.sum.staff",
            "{n} factory machine is not staffed round the clock; worst {subject}",
            "{n} factory machines are not staffed round the clock; worst {subject}",
            params,
        )),
        "unnamed" => Some(mv_p(
            "f.sum.unnamed",
            "{n} factory machine runs a recipe the board cannot name; {subject} the largest",
            "{n} factory machines run recipes the board cannot name; {subject} the largest",
            params,
        )),
        "unset" => Some(mv_p(
            "f.sum.unset",
            "{n} factory machine has no recipe set; {subject} the largest",
            "{n} factory machines have no recipe set; {subject} the largest",
            params,
        )),
        "target" => Some(mv_p(
            "f.sum.target",
            "{n} top-up target is set far above what sells; {subject} the deepest",
            "{n} top-up targets are set far above what sells; {subject} the deepest",
            params,
        )),
        _ => None,
    }
}

fn has_summary(group: &str) -> bool {
    matches!(
        group,
        "shortfall"
            | "order"
            | "paused"
            | "outruns"
            | "topup"
            | "wholesale"
            | "unsourced"
            | "unplanned"
            | "dead"
            | "notrouted"
            | "feed"
            | "staff"
            | "unnamed"
            | "unset"
            | "target"
    )
}

fn level_order(level: &str) -> u8 {
    match level {
        "critical" => 0,
        "warn" => 1,
        "info" => 2,
        _ => 3,
    }
}

enum OutRow {
    Single(Finding),
    Summary {
        level: &'static str,
        site: JsonValue,
        site_key: Option<String>,
        group: &'static str,
        text: JsonValue,
        detail: JsonValue,
        worth: Option<f64>,
        unit: JsonValue,
        amt: JsonValue,
        id: String,
        always: bool,
        ev: Option<JsonValue>,
    },
}

impl OutRow {
    fn level(&self) -> &'static str {
        match self {
            OutRow::Single(f) => f.level,
            OutRow::Summary { level, .. } => level,
        }
    }

    fn always(&self) -> bool {
        match self {
            OutRow::Single(f) => f.always,
            OutRow::Summary { always, .. } => *always,
        }
    }

    fn worth(&self) -> Option<f64> {
        match self {
            OutRow::Single(f) => f.worth,
            OutRow::Summary { worth, .. } => *worth,
        }
    }

    fn into_json(self, rounded_worth: Option<f64>) -> JsonValue {
        let worth_v = rounded_worth.map(jf).unwrap_or(JsonValue::Null);
        let mut m = Map::new();
        match self {
            OutRow::Single(f) => {
                m.insert("level".to_string(), js(f.level));
                m.insert("site".to_string(), f.site);
                m.insert("group".to_string(), js(f.group));
                m.insert("text".to_string(), f.text);
                m.insert("worth".to_string(), worth_v);
                m.insert("unit".to_string(), f.unit);
                m.insert("id".to_string(), js(f.id));
                m.insert(
                    "siteKey".to_string(),
                    f.site_key.map(js).unwrap_or(JsonValue::Null),
                );
                if let Some(ev) = f.ev {
                    m.insert("ev".to_string(), ev);
                }
                if let Some(amt) = f.amt {
                    m.insert("amt".to_string(), amt);
                }
            }
            OutRow::Summary {
                level,
                site,
                site_key,
                group,
                text,
                detail,
                unit,
                amt,
                id,
                ev,
                ..
            } => {
                m.insert("level".to_string(), js(level));
                m.insert("site".to_string(), site);
                m.insert(
                    "siteKey".to_string(),
                    site_key.map(js).unwrap_or(JsonValue::Null),
                );
                m.insert("group".to_string(), js(group));
                m.insert("text".to_string(), text);
                m.insert("detail".to_string(), detail);
                m.insert("worth".to_string(), worth_v);
                m.insert("unit".to_string(), unit);
                m.insert("amt".to_string(), amt);
                m.insert("id".to_string(), js(id));
                if let Some(ev) = ev {
                    m.insert("ev".to_string(), ev);
                }
            }
        }
        JsonValue::Object(m)
    }
}

fn condense(found: Vec<Finding>, gate: f64) -> JsonValue {
    let mut buckets: Vec<((String, &'static str), Vec<Finding>)> = Vec::new();
    let mut bucket_idx: HashMap<(String, &'static str), usize> = HashMap::new();
    for item in found {
        let where_s = match item.site_key.as_deref() {
            Some(k) if !k.is_empty() => k.to_string(),
            _ => json_text(&item.site).unwrap_or("").to_string(),
        };
        let bk = (where_s, item.group);
        if let Some(&idx) = bucket_idx.get(&bk) {
            buckets[idx].1.push(item);
        } else {
            bucket_idx.insert(bk.clone(), buckets.len());
            buckets.push((bk, vec![item]));
        }
    }

    let mut out: Vec<OutRow> = Vec::new();
    for ((where_s, group), mut rows) in buckets {
        if rows.len() < CONDENSE_AT || !has_summary(group) {
            for r in rows {
                out.push(OutRow::Single(r));
            }
            continue;
        }
        if group == "wholesale" {
            rows.sort_by(|a, b| {
                level_order(a.level)
                    .cmp(&level_order(b.level))
                    .then_with(|| a.rank.total_cmp(&b.rank))
            });
        } else {
            rows.sort_by(|a, b| a.rank.total_cmp(&b.rank));
        }
        let count = rows.len();
        let always = rows.iter().any(|r| r.always);
        let mut worth_sum = 0.0f64;
        let mut has_worth = false;
        for r in &rows {
            if let Some(w) = r.worth {
                worth_sum += w;
                has_worth = true;
            }
        }
        let worst = rows.into_iter().next().unwrap();
        let summary = summary_msg(group, count, MsgVal::from_json(&worst.named)).unwrap();
        out.push(OutRow::Summary {
            level: worst.level,
            site: worst.site,
            site_key: worst.site_key,
            group,
            text: mv_to_json(summary),
            detail: worst.text,
            worth: if has_worth { Some(worth_sum) } else { None },
            unit: alert_unit(group),
            amt: amt_val(
                ji(count as i64),
                if group == "order" {
                    "orders"
                } else {
                    "findings"
                },
                None,
                "",
                0,
            ),
            id: alert_id(&["summary", group, &where_s]),
            always,
            ev: worst.ev,
        });
    }

    let mut lines: Vec<(u8, JsonValue)> = Vec::new();
    let mut minor: Vec<(f64, JsonValue)> = Vec::new();
    for row in out {
        let raw_worth = row.worth();
        let small = !row.always() && raw_worth.is_some_and(|w| w.abs() < gate);
        let rounded = raw_worth.map(money);
        let lvl = level_order(row.level());
        let json = row.into_json(rounded);
        if small {
            minor.push((rounded.unwrap_or(0.0), json));
        } else {
            lines.push((lvl, json));
        }
    }

    lines.sort_by_key(|(lvl, _)| *lvl);
    minor.sort_by(|(wa, _), (wb, _)| (-*wa).total_cmp(&(-*wb)));

    let minor_worth: f64 = minor.iter().map(|(w, _)| *w).sum();
    let minor_count = minor.len() as i64;
    let minor_rows: Vec<JsonValue> = minor.into_iter().map(|(_, j)| j).collect();
    let line_rows: Vec<JsonValue> = lines.into_iter().map(|(_, j)| j).collect();

    let mut minor_obj = Map::new();
    minor_obj.insert("count".to_string(), ji(minor_count));
    minor_obj.insert("gate".to_string(), jf(py_round(gate, 2)));
    minor_obj.insert("worth".to_string(), jf(money(minor_worth)));
    minor_obj.insert("rows".to_string(), JsonValue::Array(minor_rows));

    let mut res = Map::new();
    res.insert("lines".to_string(), JsonValue::Array(line_rows));
    res.insert("minor".to_string(), JsonValue::Object(minor_obj));
    JsonValue::Object(res)
}

#[allow(clippy::too_many_arguments)]
pub fn alerts_modes(
    businesses: &mut [JsonValue],
    supply: &JsonValue,
    _chains: &[JsonValue],
    trends: &[JsonValue],
    hype: &[JsonValue],
    hour_findings: &[JsonValue],
    grids: &[JsonValue],
    day: i64,
    gate: f64,
    modes: &[&str],
    agencies: &[JsonValue],
    estate: Option<&JsonValue>,
) -> Vec<JsonValue> {
    let mut head = estate_notes(estate);
    let (trading, silent) = not_trading_notes(businesses, supply, day);
    head.extend(trading);
    head.extend(site_notes(businesses, &silent));
    head.extend(job_demand_notes(businesses));
    head.extend(company_demand_notes(businesses));
    head.extend(promotion_notes(businesses, &silent, agencies));
    head.extend(hype_notes(hype, grids));
    head.extend(trend_notes(businesses, trends, hype, day));

    let mut middle = atcap_notes(hour_findings, &silent);
    middle.extend(idlestaff_notes(hour_findings, &silent));

    let restricted = is_truthy(supply.get("streetFoodRestricted"));
    let empty_sites: Vec<JsonValue> = Vec::new();
    let all_sites = supply
        .get("factories")
        .and_then(|f| f.get("sites"))
        .and_then(|v| v.as_array())
        .unwrap_or(&empty_sites);
    let factory_sites: Vec<&JsonValue> = if restricted {
        all_sites
            .iter()
            .filter(|site| !is_truthy(site.get("streetFoodRestricted")))
            .collect()
    } else {
        all_sites.iter().collect()
    };

    let empty_idle: Vec<JsonValue> = Vec::new();
    let idle = supply
        .get("idle")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty_idle);

    let mut results = Vec::with_capacity(modes.len());
    for &mode in modes {
        let mut rows = head.clone();
        rows.extend(shelf_notes(businesses, supply, &silent, mode));
        rows.extend(import_notes(businesses, supply, &silent, mode));
        rows.extend(middle.clone());
        rows.extend(idle_notes(businesses, idle, &silent, mode));
        rows.extend(feed_notes(businesses, &factory_sites, &silent, mode));
        rows.extend(staff_notes(businesses, &factory_sites, &silent, mode));
        rows.extend(unnamed_notes(businesses, &factory_sites, &silent));
        results.push(condense(rows, gate));
    }
    results
}

#[allow(clippy::too_many_arguments)]
pub fn alerts_one(
    businesses: &mut [JsonValue],
    supply: &JsonValue,
    chains: &[JsonValue],
    trends: &[JsonValue],
    hype: &[JsonValue],
    hour_findings: &[JsonValue],
    grids: &[JsonValue],
    day: i64,
    gate: f64,
    mode: &str,
    agencies: &[JsonValue],
    estate: Option<&JsonValue>,
) -> JsonValue {
    alerts_modes(
        businesses,
        supply,
        chains,
        trends,
        hype,
        hour_findings,
        grids,
        day,
        gate,
        &[mode],
        agencies,
        estate,
    )
    .into_iter()
    .next()
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
pub fn alerts(
    businesses: &mut [JsonValue],
    supply: &JsonValue,
    chains: &[JsonValue],
    trends: &[JsonValue],
    hype: &[JsonValue],
    hour_findings: &[JsonValue],
    grids: &[JsonValue],
    day: i64,
    gate: f64,
    modes: &[&str],
    agencies: &[JsonValue],
    estate: Option<&JsonValue>,
) -> (JsonValue, JsonValue) {
    let m0 = modes.first().copied().unwrap_or("cap");
    let m1 = modes.get(1).copied().unwrap_or("dem");
    let mut out = alerts_modes(
        businesses,
        supply,
        chains,
        trends,
        hype,
        hour_findings,
        grids,
        day,
        gate,
        &[m0, m1],
        agencies,
        estate,
    )
    .into_iter();
    (out.next().unwrap(), out.next().unwrap())
}
