use std::fmt;

use serde_json::{Map, Number, Value as JsonValue};

pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub fn tok(key: Option<&str>, english: Option<&str>) -> String {
    let Some(en) = english else {
        return String::new();
    };
    if en.is_empty() {
        return String::new();
    }
    let Some(k) = key else {
        return en.to_string();
    };
    if !k.starts_with("ba:") || en.contains('\u{27e7}') || k.contains('|') {
        return en.to_string();
    }
    format!("\u{27e6}{k}|{en}\u{27e7}")
}

pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('\u{27e6}') {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + '\u{27e6}'.len_utf8()..];
        if let Some(close) = after_open.find('\u{27e7}') {
            let inner = &after_open[..close];
            if let Some(pipe) = inner.find('|') {
                let key = &inner[..pipe];
                let en = &inner[pipe + 1..];
                if key.starts_with("ba:")
                    && key.len() > 3
                    && !key.chars().any(|c| c.is_whitespace() || c == '|')
                {
                    out.push_str(en);
                    rest = &after_open[close + '\u{27e7}'.len_utf8()..];
                    continue;
                }
            }
        }
        out.push('\u{27e6}');
        rest = after_open;
    }
    out.push_str(rest);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum MsgVal {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<MsgVal>),
    Msg(Box<Msg>),
}

impl MsgVal {
    pub fn from_json(v: &JsonValue) -> Self {
        if let Some(m) = msg_from_sentinel(v) {
            return MsgVal::Msg(Box::new(m));
        }
        match v {
            JsonValue::Null => MsgVal::Null,
            JsonValue::Bool(b) => MsgVal::Bool(*b),
            JsonValue::Number(n) => {
                if let Some(i) = n.as_i64() {
                    MsgVal::Int(i)
                } else {
                    MsgVal::Float(n.as_f64().unwrap_or(0.0))
                }
            }
            JsonValue::String(s) => MsgVal::Str(s.clone()),
            JsonValue::Array(arr) => MsgVal::List(arr.iter().map(MsgVal::from_json).collect()),
            JsonValue::Object(_) => MsgVal::Str(v.to_string()),
        }
    }

    pub fn wire(&self) -> JsonValue {
        match self {
            MsgVal::Msg(m) => {
                let mut inner_params = Map::new();
                for (k, v) in &m.p {
                    inner_params.insert(k.clone(), v.wire());
                }
                let mut outer = Map::new();
                outer.insert(
                    "m".to_string(),
                    JsonValue::Array(vec![
                        m.key
                            .as_ref()
                            .map(|k| JsonValue::String(k.clone()))
                            .unwrap_or(JsonValue::Null),
                        JsonValue::Object(inner_params),
                        JsonValue::String(m.text.clone()),
                    ]),
                );
                JsonValue::Object(outer)
            }
            MsgVal::List(items) => JsonValue::Array(items.iter().map(MsgVal::wire).collect()),
            MsgVal::Bool(b) => JsonValue::Bool(*b),
            MsgVal::Null => JsonValue::Null,
            MsgVal::Int(i) => JsonValue::Number(Number::from(*i)),
            MsgVal::Float(f) => Number::from_f64(*f)
                .map(JsonValue::Number)
                .unwrap_or(JsonValue::Null),
            MsgVal::Str(s) => JsonValue::String(s.clone()),
        }
    }

    fn as_f64(&self) -> Result<f64, MsgError> {
        match self {
            MsgVal::Int(i) => Ok(*i as f64),
            MsgVal::Float(f) => Ok(*f),
            MsgVal::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            _ => Err(MsgError::InvalidValue("expected numeric value".to_string())),
        }
    }

    fn as_i64_trunc(&self) -> Result<i64, MsgError> {
        match self {
            MsgVal::Int(i) => Ok(*i),
            MsgVal::Float(f) if f.is_finite() => Ok(*f as i64),
            MsgVal::Bool(b) => Ok(if *b { 1 } else { 0 }),
            _ => Err(MsgError::InvalidValue("expected integer value".to_string())),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Msg {
    pub text: String,
    pub key: Option<String>,
    pub p: Vec<(String, MsgVal)>,
}

impl Msg {
    pub fn new(text: String, key: Option<String>, p: Vec<(String, MsgVal)>) -> Self {
        Self { text, key, p }
    }

    pub fn wire(&self) -> JsonValue {
        let mut params = Map::new();
        for (k, v) in &self.p {
            params.insert(k.clone(), v.wire());
        }
        JsonValue::Array(vec![
            self.key
                .as_ref()
                .map(|k| JsonValue::String(k.clone()))
                .unwrap_or(JsonValue::Null),
            JsonValue::Object(params),
        ])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MsgError {
    MissingParam(String),
    UnknownSpec(String),
    InvalidValue(String),
}

impl fmt::Display for MsgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MsgError::MissingParam(s) => write!(f, "no param {s}"),
            MsgError::UnknownSpec(s) => write!(f, "unknown placeholder spec {s}"),
            MsgError::InvalidValue(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for MsgError {}

pub enum Template<'a> {
    Single(&'a str),
    Plural { one: &'a str, other: &'a str },
}

pub fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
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

fn insert_commas(int_part: &str) -> String {
    let n = int_part.len();
    if n <= 3 {
        return int_part.to_string();
    }
    let mut out = String::with_capacity(n + (n - 1) / 3);
    let rem = n % 3;
    if rem > 0 {
        out.push_str(&int_part[..rem]);
    }
    let mut i = rem;
    while i < n {
        if !out.is_empty() {
            out.push(',');
        }
        out.push_str(&int_part[i..i + 3]);
        i += 3;
    }
    out
}

pub fn py_float_str(x: f64, with_commas: bool) -> String {
    if x.is_nan() {
        return "nan".to_string();
    }
    if x.is_infinite() {
        return if x.is_sign_negative() {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    let neg = x.is_sign_negative();
    let ax = x.abs();
    if ax == 0.0 {
        return if neg { "-0.0" } else { "0.0" }.to_string();
    }
    let (digits, exp10) = ryu_digits_exp(ax);
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if !(-4..16).contains(&exp10) {
        out.push((b'0' + digits[0]) as char);
        if digits.len() > 1 {
            out.push('.');
            for &d in &digits[1..] {
                out.push((b'0' + d) as char);
            }
        }
        out.push('e');
        if exp10 >= 0 {
            out.push('+');
            out.push_str(&format!("{exp10:02}"));
        } else {
            out.push('-');
            let abs_e = exp10.unsigned_abs();
            out.push_str(&format!("{abs_e:02}"));
        }
        return out;
    }
    let mut int_part = String::new();
    let mut frac_part = String::new();
    if exp10 < 0 {
        int_part.push('0');
        for _ in 0..((-exp10 - 1) as usize) {
            frac_part.push('0');
        }
        for &d in &digits {
            frac_part.push((b'0' + d) as char);
        }
    } else {
        let int_len = (exp10 + 1) as usize;
        for i in 0..int_len {
            let d = digits.get(i).copied().unwrap_or(0);
            int_part.push((b'0' + d) as char);
        }
        if int_len < digits.len() {
            for &d in &digits[int_len..] {
                frac_part.push((b'0' + d) as char);
            }
        } else {
            frac_part.push('0');
        }
    }
    if with_commas {
        out.push_str(&insert_commas(&int_part));
    } else {
        out.push_str(&int_part);
    }
    out.push('.');
    out.push_str(&frac_part);
    out
}

fn format_int_commas(i: i64) -> String {
    if i < 0 {
        format!("-{}", insert_commas(&i.unsigned_abs().to_string()))
    } else {
        insert_commas(&i.to_string())
    }
}

fn format_half_away_digits(
    neg: bool,
    digits: &[u8],
    exp10: i32,
    places: usize,
    with_commas: bool,
) -> String {
    let keep = exp10 + 1 + (places as i32);
    let mut kept: Vec<u8>;
    let mut eff_exp = exp10;
    if keep < 0 {
        kept = vec![0u8; places + 1];
        eff_exp = 0;
    } else if keep == 0 {
        let round_up = digits.first().copied().unwrap_or(0) >= 5;
        if round_up {
            kept = vec![0u8; places + 1];
            kept[places] = 1;
            eff_exp = 0;
        } else {
            kept = vec![0u8; places + 1];
            eff_exp = 0;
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
                eff_exp += 1;
            }
        }
    }

    let mut out = String::new();
    if neg {
        out.push('-');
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
        let _ = eff_exp;
        let int_s: String = kept[..split].iter().map(|&d| (b'0' + d) as char).collect();
        let frac_s: String = kept[split..].iter().map(|&d| (b'0' + d) as char).collect();
        (int_s, frac_s)
    };
    if with_commas {
        out.push_str(&insert_commas(&int_str));
    } else {
        out.push_str(&int_str);
    }
    if places > 0 {
        out.push('.');
        out.push_str(&frac_str);
    }
    out
}

fn format_half_away(val: &MsgVal, places: usize, with_commas: bool) -> Result<String, MsgError> {
    match val {
        MsgVal::Int(i) => {
            let neg = *i < 0;
            let abs_s = i.unsigned_abs().to_string();
            let int_str = if with_commas {
                insert_commas(&abs_s)
            } else {
                abs_s
            };
            let mut out = String::new();
            if neg {
                out.push('-');
            }
            out.push_str(&int_str);
            if places > 0 {
                out.push('.');
                for _ in 0..places {
                    out.push('0');
                }
            }
            Ok(out)
        }
        MsgVal::Float(f) => {
            if f.is_nan() {
                return Ok("NaN".to_string());
            }
            if f.is_infinite() {
                return Ok(if f.is_sign_negative() {
                    "-Infinity".to_string()
                } else {
                    "Infinity".to_string()
                });
            }
            let neg = f.is_sign_negative();
            let ax = f.abs();
            if ax == 0.0 {
                let mut out = String::new();
                if neg {
                    out.push('-');
                }
                out.push('0');
                if places > 0 {
                    out.push('.');
                    for _ in 0..places {
                        out.push('0');
                    }
                }
                return Ok(out);
            }
            let (digits, exp10) = ryu_digits_exp(ax);
            Ok(format_half_away_digits(
                neg,
                &digits,
                exp10,
                places,
                with_commas,
            ))
        }
        MsgVal::Bool(b) => format_half_away(&MsgVal::Int(if *b { 1 } else { 0 }), places, with_commas),
        _ => Err(MsgError::InvalidValue("expected numeric value".to_string())),
    }
}

fn big_mul_pow2_to_string(initial: u128, exp2: u32) -> String {
    const BASE: u64 = 1_000_000_000;
    let mut limbs: Vec<u32> = Vec::new();
    let mut n = initial;
    while n > 0 {
        limbs.push((n % (BASE as u128)) as u32);
        n /= BASE as u128;
    }
    if limbs.is_empty() {
        return "0".to_string();
    }
    let mut rem = exp2;
    while rem > 0 {
        let step = rem.min(30);
        let mult = 1u64 << step;
        let mut carry = 0u64;
        for limb in &mut limbs {
            let cur = (*limb as u64) * mult + carry;
            *limb = (cur % BASE) as u32;
            carry = cur / BASE;
        }
        while carry > 0 {
            limbs.push((carry % BASE) as u32);
            carry /= BASE;
        }
        rem -= step;
    }
    let mut out = String::new();
    if let Some(&last) = limbs.last() {
        out.push_str(&last.to_string());
        for &limb in limbs[..limbs.len() - 1].iter().rev() {
            out.push_str(&format!("{limb:09}"));
        }
    }
    out
}

fn format_exact_binary_half_up_ge_one(val: f64, places: usize) -> String {
    let bits = val.to_bits();
    let exp_bits = ((bits >> 52) & 0x7FF) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let m: u64 = (1u64 << 52) | frac;
    let e: i32 = exp_bits - 1023 - 52;
    let scale = 10u128.pow(places as u32);
    let scaled_str = if e < 0 {
        let shift = (-e) as u32;
        let num = (m as u128) * scale;
        let quot = num >> shift;
        let rem = num & ((1u128 << shift) - 1);
        let half = 1u128 << (shift - 1);
        let rounded = if rem >= half { quot + 1 } else { quot };
        rounded.to_string()
    } else {
        big_mul_pow2_to_string((m as u128) * scale, e as u32)
    };
    let len = scaled_str.len();
    if len <= places {
        let mut out = String::from("0.");
        for _ in 0..(places - len) {
            out.push('0');
        }
        out.push_str(&scaled_str);
        out
    } else {
        let split = len - places;
        format!("{}.{}", &scaled_str[..split], &scaled_str[split..])
    }
}

pub fn msg_format(v: &MsgVal, spec: Option<&str>) -> Result<String, MsgError> {
    if let MsgVal::Msg(m) = v {
        return Ok(m.text.clone());
    }
    let Some(spec) = spec else {
        return Ok(match v {
            MsgVal::Null => "None".to_string(),
            MsgVal::Bool(b) => if *b { "True" } else { "False" }.to_string(),
            MsgVal::Int(i) => i.to_string(),
            MsgVal::Float(f) => py_float_str(*f, false),
            MsgVal::Str(s) => s.clone(),
            MsgVal::List(_) => v.wire().to_string(),
            MsgVal::Msg(m) => m.text.clone(),
        });
    };
    if spec == "day" {
        let d = v.as_i64_trunc()?;
        return Ok(WEEKDAYS[d.rem_euclid(7) as usize].to_string());
    }
    if spec == "," {
        return match v {
            MsgVal::Int(i) => Ok(format_int_commas(*i)),
            MsgVal::Float(f) => Ok(py_float_str(*f, true)),
            MsgVal::Bool(b) => Ok(if *b { "1" } else { "0" }.to_string()),
            _ => Err(MsgError::InvalidValue("cannot format with ,".to_string())),
        };
    }
    if spec == "$" {
        let num = v.as_f64()?;
        let sign = if num < 0.0 { "-" } else { "" };
        let abs_val = match v {
            MsgVal::Int(i) => MsgVal::Int(i.abs()),
            MsgVal::Float(f) => MsgVal::Float(f.abs()),
            MsgVal::Bool(b) => MsgVal::Int(if *b { 1 } else { 0 }),
            _ => unreachable!(),
        };
        let body = format_half_away(&abs_val, 0, true)?;
        return Ok(format!("{sign}${body}"));
    }
    if spec == "$c" {
        let num = v.as_f64()?;
        let a = num.abs();
        let s = if num < 0.0 { "-" } else { "" };
        if a >= 1e6 {
            let places = if a >= 1e7 { 1 } else { 2 };
            let formatted = format_exact_binary_half_up_ge_one(a / 1e6, places);
            return Ok(format!("{s}${formatted}M"));
        }
        if a >= 1e3 {
            return Ok(format!("{s}${}k", js_round(a / 1e3)));
        }
        return Ok(format!("{s}${}", js_round(a)));
    }
    let bytes = spec.as_bytes();
    let (with_commas, rest) = if bytes.first() == Some(&b',') {
        (true, &bytes[1..])
    } else {
        (false, bytes)
    };
    if rest.len() == 3 && rest[0] == b'.' && rest[1].is_ascii_digit() && rest[2] == b'f' {
        let places = (rest[1] - b'0') as usize;
        return format_half_away(v, places, with_commas);
    }
    Err(MsgError::UnknownSpec(spec.to_string()))
}

pub fn msg(key: &str, en: Template<'_>, params: Vec<(String, MsgVal)>) -> Result<Msg, MsgError> {
    let tpl = match en {
        Template::Single(s) => s,
        Template::Plural { one, other } => {
            let is_one = params
                .iter()
                .find(|(k, _)| k == "n")
                .is_some_and(|(_, v)| match v {
                    MsgVal::Int(1) => true,
                    MsgVal::Float(f) => *f == 1.0,
                    MsgVal::Bool(true) => true,
                    _ => false,
                });
            if is_one { one } else { other }
        }
    };
    let mut out = String::with_capacity(tpl.len());
    let chars: Vec<char> = tpl.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            let name_start = j;
            while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            if j > name_start && j < chars.len() {
                let name: String = chars[name_start..j].iter().collect();
                let mut spec: Option<String> = None;
                let mut matched = false;
                if chars[j] == '}' {
                    matched = true;
                    j += 1;
                } else if chars[j] == ':' {
                    let spec_start = j + 1;
                    let mut k = spec_start;
                    while k < chars.len() && chars[k] != '{' && chars[k] != '}' {
                        k += 1;
                    }
                    if k > spec_start && k < chars.len() && chars[k] == '}' {
                        spec = Some(chars[spec_start..k].iter().collect());
                        matched = true;
                        j = k + 1;
                    }
                }
                if matched {
                    let val = params
                        .iter()
                        .find(|(k, _)| k == &name)
                        .map(|(_, v)| v)
                        .ok_or_else(|| MsgError::MissingParam(name.clone()))?;
                    let formatted = msg_format(val, spec.as_deref())?;
                    out.push_str(&formatted);
                    i = j;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    Ok(Msg::new(out, Some(key.to_string()), params))
}

#[derive(Clone, Debug)]
pub enum WireNode {
    Json(JsonValue),
    Msg(Msg),
    Array(Vec<WireNode>),
    Object(Vec<(String, WireNode)>),
}

impl WireNode {
    pub fn into_wired_json(self) -> JsonValue {
        match self {
            WireNode::Json(v) => v,
            WireNode::Msg(m) => JsonValue::String(m.text),
            WireNode::Array(items) => {
                JsonValue::Array(items.into_iter().map(WireNode::into_wired_json).collect())
            }
            WireNode::Object(entries) => {
                let mut map = Map::new();
                let mut wires = Map::new();
                for (k, v) in entries {
                    if let WireNode::Msg(ref m) = v
                        && m.key.as_ref().is_some_and(|s| !s.is_empty())
                    {
                        wires.insert(k.clone(), m.wire());
                    }
                    map.insert(k, v.into_wired_json());
                }
                if !wires.is_empty() {
                    match map.get_mut("i18n") {
                        Some(JsonValue::Object(existing)) => {
                            for (k, v) in wires {
                                existing.insert(k, v);
                            }
                        }
                        _ => {
                            map.insert("i18n".to_string(), JsonValue::Object(wires));
                        }
                    }
                }
                JsonValue::Object(map)
            }
        }
    }
}

pub const MSG_SENTINEL: &str = "$__msg__";

pub fn msg_to_sentinel(m: &Msg) -> JsonValue {
    let mut params = Map::new();
    for (k, v) in &m.p {
        params.insert(k.clone(), v.wire());
    }
    let mut out = Map::new();
    out.insert(
        MSG_SENTINEL.to_string(),
        JsonValue::Array(vec![
            m.key
                .as_ref()
                .map(|k| JsonValue::String(k.clone()))
                .unwrap_or(JsonValue::Null),
            JsonValue::Object(params),
            JsonValue::String(m.text.clone()),
        ]),
    );
    JsonValue::Object(out)
}

fn msg_val_from_wire(v: &JsonValue) -> MsgVal {
    if let Some(obj) = v.as_object()
        && obj.len() == 1
        && let Some(arr) = obj.get("m").and_then(|x| x.as_array())
        && arr.len() == 3
    {
        let key = arr[0].as_str().map(str::to_string);
        let p = arr[1]
            .as_object()
            .map(|pm| {
                pm.iter()
                    .map(|(k, pv)| (k.clone(), msg_val_from_wire(pv)))
                    .collect()
            })
            .unwrap_or_default();
        let text = arr[2].as_str().unwrap_or("").to_string();
        return MsgVal::Msg(Box::new(Msg::new(text, key, p)));
    }
    match v {
        JsonValue::Null => MsgVal::Null,
        JsonValue::Bool(b) => MsgVal::Bool(*b),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                MsgVal::Int(i)
            } else {
                MsgVal::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        JsonValue::String(s) => MsgVal::Str(s.clone()),
        JsonValue::Array(arr) => MsgVal::List(arr.iter().map(msg_val_from_wire).collect()),
        JsonValue::Object(_) => MsgVal::Str(v.to_string()),
    }
}

pub fn msg_from_sentinel(v: &JsonValue) -> Option<Msg> {
    let obj = v.as_object()?;
    if obj.len() != 1 {
        return None;
    }
    let arr = obj.get(MSG_SENTINEL)?.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    let key = arr[0].as_str().map(str::to_string);
    let p = arr[1]
        .as_object()
        .map(|pm| {
            pm.iter()
                .map(|(k, pv)| (k.clone(), msg_val_from_wire(pv)))
                .collect()
        })
        .unwrap_or_default();
    let text = arr[2].as_str().unwrap_or("").to_string();
    Some(Msg::new(text, key, p))
}

pub fn msg_json(key: &str, en: Template<'_>, params: Vec<(String, MsgVal)>) -> JsonValue {
    match msg(key, en, params) {
        Ok(m) => msg_to_sentinel(&m),
        Err(_) => JsonValue::String(String::new()),
    }
}

pub fn msg_s(key: &str, en: &str, params: Vec<(&str, MsgVal)>) -> JsonValue {
    let owned = params
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    msg_json(key, Template::Single(en), owned)
}

pub fn msg_p(
    key: &str,
    one: &str,
    other: &str,
    params: Vec<(&str, MsgVal)>,
) -> JsonValue {
    let owned = params
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    msg_json(key, Template::Plural { one, other }, owned)
}

pub fn json_text(v: &JsonValue) -> Option<&str> {
    if let Some(s) = v.as_str() {
        return Some(s);
    }
    let obj = v.as_object()?;
    if obj.len() == 1
        && let Some(arr) = obj.get(MSG_SENTINEL).and_then(|x| x.as_array())
        && arr.len() == 3
    {
        return arr[2].as_str();
    }
    None
}

pub fn wire_msgs_json(val: JsonValue) -> JsonValue {
    match val {
        JsonValue::Array(arr) => {
            JsonValue::Array(arr.into_iter().map(wire_msgs_json).collect())
        }
        JsonValue::Object(map) => {
            if map.len() == 1
                && let Some(arr) = map.get(MSG_SENTINEL).and_then(|x| x.as_array())
                && arr.len() == 3
            {
                return JsonValue::String(arr[2].as_str().unwrap_or("").to_string());
            }
            let mut out = Map::with_capacity(map.len());
            let mut wires = Map::new();
            for (k, v) in map {
                if let Some(obj) = v.as_object()
                    && obj.len() == 1
                    && let Some(arr) = obj.get(MSG_SENTINEL).and_then(|x| x.as_array())
                    && arr.len() == 3
                {
                    if let Some(mkey) = arr[0].as_str()
                        && !mkey.is_empty()
                    {
                        wires.insert(
                            k.clone(),
                            JsonValue::Array(vec![arr[0].clone(), arr[1].clone()]),
                        );
                    }
                    out.insert(
                        k,
                        JsonValue::String(arr[2].as_str().unwrap_or("").to_string()),
                    );
                } else {
                    out.insert(k, wire_msgs_json(v));
                }
            }
            if !wires.is_empty() {
                match out.get_mut("i18n") {
                    Some(JsonValue::Object(existing)) => {
                        for (k, v) in wires {
                            existing.insert(k, v);
                        }
                    }
                    _ => {
                        out.insert("i18n".to_string(), JsonValue::Object(wires));
                    }
                }
            }
            JsonValue::Object(out)
        }
        other => other,
    }
}
