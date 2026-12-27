use serde_json::{Map, Number, Value as JsonValue};

use crate::companion::{self, MAX_INT, ValidatorFn, boolean, integer, rows, text};
use crate::rlo_planning;
use crate::save::arena::Save;

pub const KEY: &str = "reallife:companion";
pub const MARKER: &str = "bigcopilot:rlo-snapshot.v1";
pub const CAPABILITIES: [&str; 5] = [
    "features",
    "businesses",
    "employment",
    "credit",
    "accounting",
];

fn validate_accounting(data: &JsonValue) -> Result<JsonValue, String> {
    let Some(obj) = data.as_object() else {
        return Err("Unsupported RLO accounting".to_string());
    };
    for (k, v) in [
        ("source", "game.financialSummaries"),
        ("coverage", "statement-backed-only"),
        ("adjustment", "none"),
    ] {
        if obj.get(k).and_then(|x| x.as_str()) != Some(v) {
            return Err("Unsupported RLO accounting".to_string());
        }
    }
    let mut out = Map::new();
    for k in ["source", "coverage", "adjustment"] {
        out.insert(k.to_string(), obj[k].clone());
    }
    Ok(JsonValue::Object(out))
}

fn validate_features(data: &JsonValue) -> Result<JsonValue, String> {
    let arr = rows(data, |r| {
        Ok(text(r.get("id").unwrap_or(&JsonValue::Null))?.to_string())
    })?;
    let mut result = Vec::with_capacity(arr.len());
    for row in arr {
        let obj = row.as_object().unwrap();
        boolean(obj.get("enabled").unwrap_or(&JsonValue::Null))?;
        boolean(obj.get("running").unwrap_or(&JsonValue::Null))?;
        let mut out = Map::new();
        for k in ["id", "enabled", "running"] {
            out.insert(k.to_string(), obj[k].clone());
        }
        result.push(JsonValue::Object(out));
    }
    Ok(JsonValue::Array(result))
}

fn validate_businesses(data: &JsonValue) -> Result<JsonValue, String> {
    let arr = rows(data, |r| {
        let st = text(r.get("street").unwrap_or(&JsonValue::Null))?.to_string();
        let num = integer(r.get("number").unwrap_or(&JsonValue::Null), 0, MAX_INT)?;
        Ok((st, num))
    })?;
    let mut result = Vec::with_capacity(arr.len());
    for row in arr {
        let obj = row.as_object().unwrap();
        text(obj.get("name").unwrap_or(&JsonValue::Null))?;
        text(obj.get("typeId").unwrap_or(&JsonValue::Null))?;
        boolean(obj.get("temporarilyClosed").unwrap_or(&JsonValue::Null))?;
        let mut out = Map::new();
        for k in ["street", "number", "name", "typeId", "temporarilyClosed"] {
            out.insert(k.to_string(), obj[k].clone());
        }
        result.push(JsonValue::Object(out));
    }
    Ok(JsonValue::Array(result))
}

fn validate_employment(data: &JsonValue) -> Result<JsonValue, String> {
    let arr = rows(data, |r| {
        Ok(text(r.get("employeeId").unwrap_or(&JsonValue::Null))?.to_string())
    })?;
    let mut result = Vec::with_capacity(arr.len());
    for row in arr {
        let obj = row.as_object().unwrap();
        let base = integer(
            obj.get("baseHourlyCents").unwrap_or(&JsonValue::Null),
            0,
            MAX_INT,
        )?;
        let city = integer(
            obj.get("cityHourlyCents").unwrap_or(&JsonValue::Null),
            -MAX_INT,
            MAX_INT,
        )?;
        let raise = integer(
            obj.get("raiseHourlyCents").unwrap_or(&JsonValue::Null),
            0,
            MAX_INT,
        )?;
        let ord = integer(
            obj.get("ordinaryHourlyCents").unwrap_or(&JsonValue::Null),
            0,
            MAX_INT,
        )?;
        if (base as i128) + (city as i128) + (raise as i128) != (ord as i128) {
            return Err("RLO hourly wage does not reconcile".to_string());
        }
        let mut out = Map::new();
        for k in [
            "employeeId",
            "baseHourlyCents",
            "cityHourlyCents",
            "raiseHourlyCents",
            "ordinaryHourlyCents",
        ] {
            out.insert(k.to_string(), obj[k].clone());
        }
        result.push(JsonValue::Object(out));
    }
    Ok(JsonValue::Array(result))
}

fn validate_credit(data: &JsonValue) -> Result<JsonValue, String> {
    let arr = rows(data, |r| {
        Ok(text(r.get("id").unwrap_or(&JsonValue::Null))?.to_string())
    })?;
    let mut result = Vec::with_capacity(arr.len());
    for row in arr {
        let obj = row.as_object().unwrap();
        text(obj.get("kind").unwrap_or(&JsonValue::Null))?;
        for k in [
            "balanceCents",
            "paymentTomorrowCents",
            "annualRateBasisPoints",
        ] {
            integer(obj.get(k).unwrap_or(&JsonValue::Null), 0, MAX_INT)?;
        }
        boolean(obj.get("frozen").unwrap_or(&JsonValue::Null))?;
        if obj.get("includedInGameLoans") != Some(&JsonValue::Bool(false)) {
            return Err("Unsupported RLO debt provenance".to_string());
        }
        let mut out = Map::new();
        for k in [
            "id",
            "kind",
            "balanceCents",
            "paymentTomorrowCents",
            "annualRateBasisPoints",
            "frozen",
            "includedInGameLoans",
        ] {
            out.insert(k.to_string(), obj[k].clone());
        }
        result.push(JsonValue::Object(out));
    }
    Ok(JsonValue::Array(result))
}

fn all_validators() -> Vec<(&'static str, ValidatorFn)> {
    let mut v: Vec<(&'static str, ValidatorFn)> = vec![
        ("features", validate_features),
        ("businesses", validate_businesses),
        ("employment", validate_employment),
        ("credit", validate_credit),
        ("accounting", validate_accounting),
    ];
    v.extend_from_slice(rlo_planning::VALIDATORS);
    v
}

pub fn read(save: &Save) -> Option<JsonValue> {
    let validators = all_validators();
    companion::read(
        save,
        "rlo",
        KEY,
        MARKER,
        &validators,
        &CAPABILITIES,
        &["reallife:"],
    )
}

pub fn metadata(save: &Save) -> Option<JsonValue> {
    let report = read(save)?;
    let robj = report.as_object()?;
    let mut out = Map::new();
    for k in ["status", "source", "version"] {
        out.insert(
            k.to_string(),
            robj.get(k).cloned().unwrap_or(JsonValue::Null),
        );
    }
    let mut caps = Map::new();
    let mods = robj.get("modules").and_then(|v| v.as_object());
    if let Some(m) = mods {
        for (k, v) in m {
            caps.insert(
                k.clone(),
                v.get("status").cloned().unwrap_or(JsonValue::Null),
            );
        }
    }
    out.insert("capabilities".to_string(), JsonValue::Object(caps));
    for (name, field) in [
        ("businesses", "businesses"),
        ("employment", "employees"),
        ("credit", "accounts"),
    ] {
        if let Some(m) = mods.and_then(|map| map.get(name))
            && m.get("status").and_then(|s| s.as_str()) == Some("ready")
            && let Some(arr) = m.get("data").and_then(|d| d.as_array())
        {
            out.insert(
                field.to_string(),
                JsonValue::Number(Number::from(arr.len() as u64)),
            );
            if name == "credit" {
                let total: i128 = arr
                    .iter()
                    .map(|row| {
                        row.get("balanceCents")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0) as i128
                    })
                    .sum();
                let bal = if total <= (MAX_INT as i128) {
                    Number::from_f64((total as f64) / 100.0)
                        .map(JsonValue::Number)
                        .unwrap_or(JsonValue::Null)
                } else {
                    JsonValue::Null
                };
                out.insert("creditAccountBalance".to_string(), bal);
            }
        }
    }
    Some(JsonValue::Object(out))
}
