use std::collections::HashSet;
use std::fmt;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value as JsonValue};
use sha2::{Digest, Sha256};

use crate::save::arena::{FxHashMap, Save, TAG_F32, TAG_F64, TAG_I32, TAG_I64, TAG_OBJ, Value};

pub const MAX_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_ROWS: usize = 10_000;
pub const MAX_INT: i64 = (1i64 << 53) - 1;
pub const STATES: [&str; 4] = ["ready", "disabled", "unavailable", "failed"];

pub fn json_strict_int(value: &JsonValue) -> Option<i64> {
    let JsonValue::Number(n) = value else {
        return None;
    };
    if let Some(i) = n.as_i64() {
        Some(i)
    } else if let Some(u) = n.as_u64() {
        i64::try_from(u).ok()
    } else {
        None
    }
}

pub fn integer(value: &JsonValue, low: i64, high: i64) -> Result<i64, String> {
    let Some(i) = json_strict_int(value) else {
        return Err("Invalid companion integer".to_string());
    };
    if i < low || i > high {
        return Err("Invalid companion integer".to_string());
    }
    Ok(i)
}

pub fn text(value: &JsonValue) -> Result<&str, String> {
    let Some(s) = value.as_str() else {
        return Err("Invalid companion text".to_string());
    };
    if s.is_empty() || s.chars().count() > 1024 {
        return Err("Invalid companion text".to_string());
    }
    Ok(s)
}

pub fn text_str(s: &str) -> Result<&str, String> {
    if s.is_empty() || s.chars().count() > 1024 {
        return Err("Invalid companion text".to_string());
    }
    Ok(s)
}

pub fn boolean(value: &JsonValue) -> Result<bool, String> {
    match value {
        JsonValue::Bool(b) => Ok(*b),
        _ => Err("Invalid companion boolean".to_string()),
    }
}

pub fn rows<'a, K, F>(data: &'a JsonValue, mut identity: F) -> Result<&'a Vec<JsonValue>, String>
where
    K: Eq + std::hash::Hash,
    F: FnMut(&'a Map<String, JsonValue>) -> Result<K, String>,
{
    let Some(arr) = data.as_array() else {
        return Err("Invalid companion rows".to_string());
    };
    if arr.len() > MAX_ROWS {
        return Err("Invalid companion rows".to_string());
    }
    let mut seen = HashSet::with_capacity(arr.len());
    for row in arr {
        let Some(obj) = row.as_object() else {
            return Err("Invalid companion record".to_string());
        };
        let key = identity(obj)?;
        if !seen.insert(key) {
            return Err("Duplicate companion identity".to_string());
        }
    }
    Ok(arr)
}

pub fn bounded(value: &JsonValue, depth: usize) -> Result<(), String> {
    if depth > 16 {
        return Err("Companion nesting is too deep".to_string());
    }
    match value {
        JsonValue::Object(map) => {
            if map.len() > MAX_ROWS {
                return Err("Too many companion fields".to_string());
            }
            for (k, item) in map {
                text_str(k)?;
                bounded(item, depth + 1)?;
            }
            Ok(())
        }
        JsonValue::Array(arr) => {
            if arr.len() > MAX_ROWS {
                return Err("Too many companion rows".to_string());
            }
            for item in arr {
                bounded(item, depth + 1)?;
            }
            Ok(())
        }
        JsonValue::String(s) => {
            text_str(s)?;
            Ok(())
        }
        JsonValue::Number(_) => {
            integer(value, -MAX_INT, MAX_INT)?;
            Ok(())
        }
        JsonValue::Null | JsonValue::Bool(_) => Ok(()),
    }
}

struct StrictValue(JsonValue);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StrictVisitor;

        impl<'de> Visitor<'de> for StrictVisitor {
            type Value = StrictValue;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("valid JSON without duplicate keys")
            }

            fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E> {
                Ok(StrictValue(JsonValue::Bool(v)))
            }

            fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
                Ok(StrictValue(JsonValue::Number(Number::from(v))))
            }

            fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
                Ok(StrictValue(JsonValue::Number(Number::from(v))))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                Number::from_f64(v)
                    .map(|n| StrictValue(JsonValue::Number(n)))
                    .ok_or_else(|| de::Error::custom("Non-finite companion number"))
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
                Ok(StrictValue(JsonValue::String(v.to_string())))
            }

            fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
                Ok(StrictValue(JsonValue::String(v)))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(StrictValue(JsonValue::Null))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut vec = Vec::new();
                while let Some(el) = seq.next_element::<StrictValue>()? {
                    vec.push(el.0);
                }
                Ok(StrictValue(JsonValue::Array(vec)))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = Map::new();
                while let Some((k, v)) = map.next_entry::<String, StrictValue>()? {
                    if out.contains_key(&k) {
                        return Err(de::Error::custom("Duplicate companion field"));
                    }
                    out.insert(k, v.0);
                }
                Ok(StrictValue(JsonValue::Object(out)))
            }
        }

        deserializer.deserialize_any(StrictVisitor)
    }
}

pub fn object_json(raw: &str) -> Result<Map<String, JsonValue>, String> {
    if raw.len() > MAX_BYTES || raw.chars().count() > MAX_BYTES {
        return Err("Invalid companion capture".to_string());
    }
    let parsed: StrictValue =
        serde_json::from_str(raw).map_err(|_| "Invalid companion capture".to_string())?;
    match parsed.0 {
        JsonValue::Object(map) => Ok(map),
        _ => Err("Invalid companion object".to_string()),
    }
}

pub fn mod_data(save: &Save) -> FxHashMap<String, Value> {
    let mut out = FxHashMap::default();
    let Some(md_val) = save.root_prop("modData") else {
        return out;
    };
    let k_id = save.find_key_id(b"$k");
    let v_id = save.find_key_id(b"$v");
    let Some(k_id) = k_id else {
        return out;
    };
    for entry in save.items(md_val) {
        if entry.tag != TAG_OBJ {
            continue;
        }
        let Some(key_val) = save.get_prop(entry.payload, k_id) else {
            continue;
        };
        let Some(key_str) = save.value_as_str(key_val) else {
            continue;
        };
        let val = match v_id.and_then(|vid| save.get_prop(entry.payload, vid)) {
            Some(v) => save.deref(v),
            None => Value::NULL,
        };
        out.insert(key_str.to_string(), val);
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn clock_matches(captured: Option<&JsonValue>, save: &Save) -> Result<bool, String> {
    let Some(cap) = captured.and_then(|v| v.as_object()) else {
        return Err("Missing companion capture identity".to_string());
    };
    let cap_char = text(cap.get("character").unwrap_or(&JsonValue::Null))?;
    let cap_day = integer(cap.get("day").unwrap_or(&JsonValue::Null), 0, MAX_INT)?;
    let cap_hour = integer(cap.get("hour").unwrap_or(&JsonValue::Null), 0, 23)?;
    let cap_min = integer(cap.get("minute").unwrap_or(&JsonValue::Null), 0, 59)?;

    let day_val = save.root_prop("Day");
    let hour_val = save.root_prop("Hour");
    let char_val = save.root_prop("characterId");
    let min_val = save.root_prop("Minute");

    let day_ok = day_val
        .filter(|v| matches!(v.tag, TAG_I32 | TAG_I64))
        .and_then(|v| save.value_as_i64(v))
        == Some(cap_day);
    let hour_ok = hour_val
        .filter(|v| matches!(v.tag, TAG_I32 | TAG_I64))
        .and_then(|v| save.value_as_i64(v))
        == Some(cap_hour);
    let char_ok = char_val.and_then(|v| save.value_as_str(v)) == Some(cap_char);
    let min_ok = match min_val {
        Some(v) if matches!(v.tag, TAG_I32 | TAG_I64 | TAG_F32 | TAG_F64) => {
            match save.value_as_f64(v) {
                Some(m) if m.is_finite() && (0.0..60.0).contains(&m) => (m as i64) == cap_min,
                _ => false,
            }
        }
        _ => false,
    };
    Ok(day_ok && hour_ok && char_ok && min_ok)
}

pub type ValidatorFn = fn(&JsonValue) -> Result<JsonValue, String>;

pub fn read(
    save: &Save,
    provider: &str,
    key: &str,
    marker: &str,
    validators: &[(&str, ValidatorFn)],
    required: &[&str],
    evidence: &[&str],
) -> Option<JsonValue> {
    let data = mod_data(save);
    let has_key = data.contains_key(key);
    let has_marker = data.contains_key(marker);
    let has_evidence = data
        .keys()
        .any(|k| evidence.iter().any(|prefix| k.starts_with(prefix)));
    if !has_key && !has_marker && !has_evidence {
        return None;
    }
    let paired = save.live_source || save.facts.is_some() || has_marker;
    let mut result = Map::new();
    result.insert(
        "status".to_string(),
        JsonValue::String(if has_key || paired {
            "unavailable".to_string()
        } else {
            "legacy".to_string()
        }),
    );
    result.insert(
        "source".to_string(),
        JsonValue::String(if paired { "link" } else { "save" }.to_string()),
    );
    result.insert("version".to_string(), JsonValue::Null);
    result.insert("modules".to_string(), JsonValue::Object(Map::new()));

    let outcome: Result<(), String> = (|| {
        let raw_val = data
            .get(key)
            .copied()
            .ok_or_else(|| "Missing companion capture".to_string())?;
        let raw = save
            .value_as_str(raw_val)
            .ok_or_else(|| "Invalid companion capture".to_string())?;
        let report = object_json(raw)?;
        let sv = report
            .get("schemaVersion")
            .and_then(json_strict_int)
            .unwrap_or(-1);
        if sv != 1 || report.get("provider").and_then(|v| v.as_str()) != Some(provider) {
            return Err("Unsupported companion envelope".to_string());
        }
        let ver = text(report.get("modVersion").unwrap_or(&JsonValue::Null))?.to_string();
        result.insert("version".to_string(), JsonValue::String(ver));
        let captured = report.get("captured");
        let mut matches = clock_matches(captured, save)?;
        if paired {
            let marker_val = data
                .get(marker)
                .copied()
                .ok_or_else(|| "Missing companion marker".to_string())?;
            let marker_raw = save
                .value_as_str(marker_val)
                .ok_or_else(|| "Invalid companion marker".to_string())?;
            let binding = object_json(marker_raw)?;
            let expected_hash = sha256_hex(raw.as_bytes());
            matches = matches
                && binding.get("status").and_then(|v| v.as_str()) == Some("fresh")
                && binding.get("sha256").and_then(|v| v.as_str()) == Some(expected_hash.as_str());
        }
        if !matches {
            result.insert("status".to_string(), JsonValue::String("stale".to_string()));
        } else {
            let Some(modules) = report.get("modules").and_then(|v| v.as_object()) else {
                return Err("Missing companion modules".to_string());
            };
            let mut out_modules = Map::new();
            for &(name, validate) in validators {
                let is_required = required.contains(&name);
                if !is_required && !modules.contains_key(name) {
                    continue;
                }
                let module_opt = modules.get(name);
                let out_mod = match (|| -> Result<Map<String, JsonValue>, String> {
                    let module = module_opt.unwrap_or(&JsonValue::Null);
                    bounded(module, 2)?;
                    let Some(mobj) = module.as_object() else {
                        return Err("Unsupported companion module version".to_string());
                    };
                    if mobj.get("version").and_then(json_strict_int) != Some(1) {
                        return Err("Unsupported companion module version".to_string());
                    }
                    let Some(status) = mobj.get("status").and_then(|v| v.as_str()) else {
                        return Err("Invalid companion module status".to_string());
                    };
                    if !STATES.contains(&status) {
                        return Err("Invalid companion module status".to_string());
                    }
                    let mut m_out = Map::new();
                    m_out.insert("status".to_string(), JsonValue::String(status.to_string()));
                    if status == "ready" {
                        let validated = validate(mobj.get("data").unwrap_or(&JsonValue::Null))?;
                        m_out.insert("data".to_string(), validated);
                    } else if !mobj.contains_key("data") || !mobj["data"].is_null() {
                        return Err("Non-ready companion module has data".to_string());
                    }
                    Ok(m_out)
                })() {
                    Ok(m) => JsonValue::Object(m),
                    Err(_) => {
                        let mut m = Map::new();
                        m.insert(
                            "status".to_string(),
                            JsonValue::String("unavailable".to_string()),
                        );
                        JsonValue::Object(m)
                    }
                };
                out_modules.insert(name.to_string(), out_mod);
            }
            let all_ok = out_modules.values().all(|m| {
                matches!(
                    m.get("status").and_then(|s| s.as_str()),
                    Some("ready" | "disabled")
                )
            });
            result.insert("modules".to_string(), JsonValue::Object(out_modules));
            result.insert(
                "status".to_string(),
                JsonValue::String(if all_ok { "ready" } else { "partial" }.to_string()),
            );
            if let Some(cap) = captured {
                result.insert("captured".to_string(), cap.clone());
            }
        }
        Ok(())
    })();

    if outcome.is_err() && paired {
        result.insert(
            "status".to_string(),
            JsonValue::String(if has_key { "stale" } else { "unavailable" }.to_string()),
        );
    }
    Some(JsonValue::Object(result))
}
