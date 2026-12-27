use std::collections::HashSet;

use serde_json::{Map, Number, Value as JsonValue};

use crate::companion::{
    self, MAX_INT, MAX_ROWS, STATES, ValidatorFn, boolean, integer, json_strict_int, rows, text,
};
use crate::save::arena::Save;

pub const KEY: &str = "hartmodpack:companion";
pub const MARKER: &str = "bigcopilot:hart-snapshot.v1";
pub const CAPABILITIES: [&str; 5] = [
    "runtime",
    "rent",
    "runningCosts",
    "factoryPurchases",
    "retailDemand",
];

fn as_object(value: &JsonValue) -> Result<&Map<String, JsonValue>, String> {
    value
        .as_object()
        .ok_or_else(|| "Invalid HART record".to_string())
}

fn enum_str<'a>(value: &'a JsonValue, choices: &[&str]) -> Result<&'a str, String> {
    let Some(s) = value.as_str() else {
        return Err("Unsupported HART value".to_string());
    };
    if choices.contains(&s) {
        Ok(s)
    } else {
        Err("Unsupported HART value".to_string())
    }
}

fn const_str(data: &Map<String, JsonValue>, key: &str, expected: &str) -> Result<(), String> {
    if data.get(key).and_then(|v| v.as_str()) == Some(expected) {
        Ok(())
    } else {
        Err("Unsupported HART model".to_string())
    }
}

fn const_int(data: &Map<String, JsonValue>, key: &str, expected: i64) -> Result<(), String> {
    if data.get(key).and_then(json_strict_int) == Some(expected) {
        Ok(())
    } else {
        Err("Unsupported HART model".to_string())
    }
}

fn nullable_text(value: Option<&JsonValue>) -> Result<JsonValue, String> {
    match value {
        None | Some(JsonValue::Null) => Ok(JsonValue::Null),
        Some(v) => Ok(JsonValue::String(text(v)?.to_string())),
    }
}

fn feature(value: Option<&JsonValue>) -> Result<JsonValue, String> {
    let obj = as_object(value.ok_or_else(|| "Invalid HART record".to_string())?)?;
    let requested = boolean(obj.get("requested").ok_or("Missing requested")?)?;
    let eff_val = obj.get("effective").ok_or("Missing effective")?;
    let effective = if eff_val.is_null() {
        None
    } else {
        Some(boolean(eff_val)?)
    };
    if effective == Some(true) && !requested {
        return Err("Inconsistent HART effective state".to_string());
    }
    let state = text(obj.get("state").ok_or("Missing state")?)?.to_string();
    let reason = nullable_text(Some(obj.get("reason").ok_or("Missing reason")?))?;
    let mut out = Map::new();
    out.insert("requested".to_string(), JsonValue::Bool(requested));
    out.insert(
        "effective".to_string(),
        effective.map(JsonValue::Bool).unwrap_or(JsonValue::Null),
    );
    out.insert("state".to_string(), JsonValue::String(state));
    out.insert("reason".to_string(), reason);
    Ok(JsonValue::Object(out))
}

fn address(row: &Map<String, JsonValue>) -> Result<(String, i64), String> {
    let addr = as_object(row.get("address").ok_or("Missing address")?)?;
    let street = text(addr.get("street").ok_or("Missing street")?)?.to_string();
    let num = integer(addr.get("number").ok_or("Missing number")?, 0, MAX_INT)?;
    Ok((street, num))
}

fn strings(value: Option<&JsonValue>) -> Result<Vec<String>, String> {
    let Some(arr) = value.and_then(|v| v.as_array()) else {
        return Err("Invalid HART identities".to_string());
    };
    if arr.len() > MAX_ROWS {
        return Err("Invalid HART identities".to_string());
    }
    let mut out = Vec::with_capacity(arr.len());
    let mut seen: HashSet<&str> = HashSet::with_capacity(arr.len());
    for item in arr {
        let s = text(item)?;
        if !seen.insert(s) {
            return Err("Duplicate HART identity".to_string());
        }
        out.push(s.to_string());
    }
    Ok(out)
}

fn nested(
    value: Option<&JsonValue>,
    validate: fn(&JsonValue) -> Result<JsonValue, String>,
) -> JsonValue {
    let res: Result<Map<String, JsonValue>, String> = (|| {
        let obj = as_object(value.ok_or("Invalid HART record")?)?;
        const_int(obj, "version", 1)?;
        let status = enum_str(obj.get("status").ok_or("Missing status")?, &STATES)?;
        let reason = nullable_text(obj.get("reason"))?;
        let data_val = obj.get("data").ok_or("Missing data")?;
        let data = if status == "ready" {
            validate(data_val)?
        } else {
            if !data_val.is_null() {
                return Err("Nonready HART data".to_string());
            }
            JsonValue::Null
        };
        let mut out = Map::new();
        out.insert("version".to_string(), JsonValue::Number(Number::from(1)));
        out.insert("status".to_string(), JsonValue::String(status.to_string()));
        out.insert("reason".to_string(), reason);
        out.insert("data".to_string(), data);
        Ok(out)
    })();
    match res {
        Ok(m) => JsonValue::Object(m),
        Err(_) => {
            let mut m = Map::new();
            m.insert("version".to_string(), JsonValue::Number(Number::from(1)));
            m.insert(
                "status".to_string(),
                JsonValue::String("unavailable".to_string()),
            );
            m.insert(
                "reason".to_string(),
                JsonValue::String("invalid-module".to_string()),
            );
            m.insert("data".to_string(), JsonValue::Null);
            JsonValue::Object(m)
        }
    }
}

fn validate_runtime(data: &JsonValue) -> Result<JsonValue, String> {
    let obj = as_object(data)?;
    let active = boolean(obj.get("gameplayActive").ok_or("Missing gameplayActive")?)?;
    let blocked = boolean(
        obj.get("blockedByLegacy")
            .ok_or("Missing blockedByLegacy")?,
    )?;
    if active && blocked {
        return Err("Inconsistent HART owner".to_string());
    }
    let rules_obj = as_object(obj.get("rules").ok_or("Missing rules")?)?;
    let mut rules = Map::new();
    let mut any_effective = false;
    for (k, v) in rules_obj {
        companion::text_str(k)?;
        let f = feature(Some(v))?;
        if f.get("effective") == Some(&JsonValue::Bool(true)) {
            any_effective = true;
        }
        rules.insert(k.clone(), f);
    }
    if (!active || blocked) && any_effective {
        return Err("Inactive HART owner has effective rules".to_string());
    }
    let raw_targets = rows(obj.get("targets").ok_or("Missing targets")?, |r| {
        Ok(text(r.get("id").ok_or("Missing id")?)?.to_string())
    })?;
    let mut targets = Vec::with_capacity(raw_targets.len());
    for row in raw_targets {
        let robj = row.as_object().unwrap();
        let mut t = Map::new();
        t.insert("id".to_string(), robj["id"].clone());
        t.insert(
            "assemblyName".to_string(),
            JsonValue::String(
                text(robj.get("assemblyName").ok_or("Missing assemblyName")?)?.to_string(),
            ),
        );
        let st = enum_str(
            robj.get("state").ok_or("Missing state")?,
            &[
                "missing",
                "verified",
                "compatible",
                "refused",
                "incompatible",
            ],
        )?;
        t.insert("state".to_string(), JsonValue::String(st.to_string()));
        targets.push(JsonValue::Object(t));
    }
    let rlo_review = enum_str(
        obj.get("rloReview").ok_or("Missing rloReview")?,
        &["accepted", "refused", "undecided", "absent"],
    )?;
    let mut out = Map::new();
    out.insert("gameplayActive".to_string(), JsonValue::Bool(active));
    out.insert("blockedByLegacy".to_string(), JsonValue::Bool(blocked));
    out.insert(
        "rloReview".to_string(),
        JsonValue::String(rlo_review.to_string()),
    );
    out.insert("rules".to_string(), JsonValue::Object(rules));
    out.insert("targets".to_string(), JsonValue::Array(targets));
    Ok(JsonValue::Object(out))
}

fn validate_rent(data: &JsonValue) -> Result<JsonValue, String> {
    let obj = as_object(data)?;
    const_str(obj, "model", "hart-rent-v1")?;
    const_str(obj, "rounding", "ceil-whole-money")?;
    const_str(obj, "appliesTo", "new-lease-market-rent")?;
    const_str(obj, "signedLeases", "unchanged")?;
    let mut out = Map::new();
    for k in ["model", "rounding", "appliesTo", "signedLeases"] {
        out.insert(k.to_string(), obj[k].clone());
    }
    out.insert("state".to_string(), feature(obj.get("state"))?);
    out.insert(
        "residentialTypeId".to_string(),
        JsonValue::String(
            text(
                obj.get("residentialTypeId")
                    .ok_or("Missing residentialTypeId")?,
            )?
            .to_string(),
        ),
    );
    for k in [
        "residentialMultiplierThousandths",
        "otherMultiplierThousandths",
    ] {
        let v = integer(obj.get(k).ok_or("Missing multiplier")?, 1, MAX_INT)?;
        out.insert(k.to_string(), JsonValue::Number(Number::from(v)));
    }
    Ok(JsonValue::Object(out))
}

fn validate_costs(data: &JsonValue) -> Result<JsonValue, String> {
    let obj = as_object(data)?;
    const_str(obj, "model", "hart-running-costs-v1")?;
    const_int(obj, "referenceHours", 12)?;
    const_int(obj, "closedShareThousandths", 250)?;
    const_int(obj, "priceLevelMin", 500)?;
    const_int(obj, "priceLevelMax", 4000)?;
    const_int(obj, "seatMonthCentsAtBasePrice", 15000)?;

    let mut out = Map::new();
    out.insert(
        "model".to_string(),
        JsonValue::String("hart-running-costs-v1".to_string()),
    );
    out.insert(
        "referenceHours".to_string(),
        JsonValue::Number(Number::from(12)),
    );
    out.insert(
        "closedShareThousandths".to_string(),
        JsonValue::Number(Number::from(250)),
    );
    out.insert(
        "priceLevelMin".to_string(),
        JsonValue::Number(Number::from(500)),
    );
    out.insert(
        "priceLevelMax".to_string(),
        JsonValue::Number(Number::from(4000)),
    );
    out.insert(
        "seatMonthCentsAtBasePrice".to_string(),
        JsonValue::Number(Number::from(15000)),
    );
    out.insert("equipment".to_string(), feature(obj.get("equipment"))?);
    out.insert("officeIt".to_string(), feature(obj.get("officeIt"))?);
    out.insert(
        "officeTypeIds".to_string(),
        JsonValue::Array(
            strings(obj.get("officeTypeIds"))?
                .into_iter()
                .map(JsonValue::String)
                .collect(),
        ),
    );

    let load_keys = ["openWatts", "alwaysWatts", "litresPerOpenHour"];
    let raw_items = rows(obj.get("items").ok_or("Missing items")?, |r| {
        Ok(text(r.get("itemId").ok_or("Missing itemId")?)?.to_string())
    })?;
    let mut items = Vec::with_capacity(raw_items.len());
    for row in raw_items {
        let robj = row.as_object().unwrap();
        let mut item = Map::new();
        item.insert("itemId".to_string(), robj["itemId"].clone());
        item.insert(
            "officeSeat".to_string(),
            JsonValue::Bool(boolean(
                robj.get("officeSeat").ok_or("Missing officeSeat")?,
            )?),
        );
        for k in load_keys {
            let v = integer(robj.get(k).ok_or("Missing load")?, 0, MAX_INT)?;
            item.insert(k.to_string(), JsonValue::Number(Number::from(v)));
        }
        items.push(JsonValue::Object(item));
    }
    out.insert("items".to_string(), JsonValue::Array(items));

    let raw_sites = rows(
        obj.get("currentSites").ok_or("Missing currentSites")?,
        address,
    )?;
    let mut sites = Vec::with_capacity(raw_sites.len());
    for row in raw_sites {
        let robj = row.as_object().unwrap();
        let (street, number) = address(robj)?;
        const_str(robj, "itBasis", "included-in-rlo-internet-accrual")?;
        let status = enum_str(
            robj.get("itStatus").ok_or("Missing itStatus")?,
            &["ready", "unavailable"],
        )?;
        let cents_val = robj.get("itSeatDayCents").ok_or("Missing itSeatDayCents")?;
        let cents = if status == "ready" {
            JsonValue::Number(Number::from(integer(cents_val, 0, MAX_INT)?))
        } else {
            if !cents_val.is_null() {
                return Err("Unknown HART IT cost must be null".to_string());
            }
            JsonValue::Null
        };
        let eq_val = robj
            .get("equipmentApplies")
            .ok_or("Missing equipmentApplies")?;
        let eq_applies = if eq_val.is_null() {
            JsonValue::Null
        } else {
            JsonValue::Bool(boolean(eq_val)?)
        };
        let input_basis = enum_str(
            robj.get("inputBasis").ok_or("Missing inputBasis")?,
            &["billing-cache", "current-items"],
        )?;
        let office_seats = integer(
            robj.get("officeSeats").ok_or("Missing officeSeats")?,
            0,
            MAX_INT,
        )?;
        let it_day = integer(robj.get("itDay").ok_or("Missing itDay")?, 0, MAX_INT)?;

        let mut addr_m = Map::new();
        addr_m.insert("street".to_string(), JsonValue::String(street));
        addr_m.insert(
            "number".to_string(),
            JsonValue::Number(Number::from(number)),
        );
        let mut s = Map::new();
        s.insert("address".to_string(), JsonValue::Object(addr_m));
        s.insert("equipmentApplies".to_string(), eq_applies);
        s.insert(
            "inputBasis".to_string(),
            JsonValue::String(input_basis.to_string()),
        );
        s.insert(
            "officeSeats".to_string(),
            JsonValue::Number(Number::from(office_seats)),
        );
        s.insert("itSeatDayCents".to_string(), cents);
        s.insert(
            "itStatus".to_string(),
            JsonValue::String(status.to_string()),
        );
        s.insert("itDay".to_string(), JsonValue::Number(Number::from(it_day)));
        s.insert(
            "itBasis".to_string(),
            JsonValue::String("included-in-rlo-internet-accrual".to_string()),
        );
        for k in load_keys {
            let v = integer(robj.get(k).ok_or("Missing load")?, 0, MAX_INT)?;
            s.insert(k.to_string(), JsonValue::Number(Number::from(v)));
        }
        sites.push(JsonValue::Object(s));
    }
    out.insert("currentSites".to_string(), JsonValue::Array(sites));
    Ok(JsonValue::Object(out))
}

fn validate_held(data: &JsonValue) -> Result<JsonValue, String> {
    let Some(arr) = data.as_array() else {
        return Err("Invalid HART held records".to_string());
    };
    if arr.len() > MAX_ROWS {
        return Err("Invalid HART held records".to_string());
    }
    let mut out = Vec::with_capacity(arr.len());
    for row in arr {
        let robj = as_object(row)?;
        let course_id = integer(robj.get("courseId").ok_or("Missing courseId")?, 0, MAX_INT)?;
        let parsed: Result<Map<String, JsonValue>, String> = (|| {
            let kind = enum_str(
                robj.get("kind").ok_or("Missing kind")?,
                &["enrollment", "result"],
            )?;
            let stage = integer(robj.get("stage").ok_or("Missing stage")?, 0, 6)?;
            let held_since = integer(
                robj.get("heldSinceDay").ok_or("Missing heldSinceDay")?,
                0,
                MAX_INT,
            )?;
            let mut m = Map::new();
            m.insert(
                "courseId".to_string(),
                JsonValue::Number(Number::from(course_id)),
            );
            m.insert("kind".to_string(), JsonValue::String(kind.to_string()));
            m.insert("stage".to_string(), JsonValue::Number(Number::from(stage)));
            m.insert(
                "heldSinceDay".to_string(),
                JsonValue::Number(Number::from(held_since)),
            );
            Ok(m)
        })();
        match parsed {
            Ok(m) => out.push(JsonValue::Object(m)),
            Err(_) => {
                let mut m = Map::new();
                m.insert(
                    "courseId".to_string(),
                    JsonValue::Number(Number::from(course_id)),
                );
                m.insert(
                    "status".to_string(),
                    JsonValue::String("unavailable".to_string()),
                );
                m.insert(
                    "reason".to_string(),
                    JsonValue::String("held-course-unavailable".to_string()),
                );
                out.push(JsonValue::Object(m));
            }
        }
    }
    Ok(JsonValue::Array(out))
}

fn validate_factory(data: &JsonValue) -> Result<JsonValue, String> {
    let obj = as_object(data)?;
    const_str(obj, "model", "hart-factory-purchase-gate-v1")?;
    const_str(obj, "restriction", "purchase-only")?;
    let edu = as_object(obj.get("education").ok_or("Missing education")?)?;
    const_str(edu, "provider", "rlo")?;
    const_str(edu, "module", "education")?;
    const_int(edu, "minimumVersion", 1)?;

    let raw_courses = rows(obj.get("courses").ok_or("Missing courses")?, |r| {
        integer(r.get("courseId").ok_or("Missing courseId")?, 0, MAX_INT)
    })?;
    let mut courses = Vec::with_capacity(raw_courses.len());
    let mut all_items: HashSet<String> = HashSet::new();
    for row in raw_courses {
        let robj = row.as_object().unwrap();
        let course_id = integer(robj.get("courseId").ok_or("Missing courseId")?, 0, MAX_INT)?;
        let item_ids = strings(robj.get("itemIds"))?;
        for id in &item_ids {
            if !all_items.insert(id.clone()) {
                return Err("Duplicate HART course mapping".to_string());
            }
        }
        let item_ids_json: Vec<JsonValue> = item_ids
            .iter()
            .map(|s| JsonValue::String(s.clone()))
            .collect();
        let parsed: Result<Map<String, JsonValue>, String> = (|| {
            let mut c = Map::new();
            c.insert(
                "courseId".to_string(),
                JsonValue::Number(Number::from(course_id)),
            );
            c.insert(
                "courseKey".to_string(),
                JsonValue::String(
                    text(robj.get("courseKey").ok_or("Missing courseKey")?)?.to_string(),
                ),
            );
            c.insert(
                "itemIds".to_string(),
                JsonValue::Array(item_ids_json.clone()),
            );
            let campus = enum_str(robj.get("campus").ok_or("Missing campus")?, &["school"])?;
            c.insert("campus".to_string(), JsonValue::String(campus.to_string()));
            c.insert(
                "distanceAllowed".to_string(),
                JsonValue::Bool(boolean(
                    robj.get("distanceAllowed")
                        .ok_or("Missing distanceAllowed")?,
                )?),
            );
            c.insert(
                "needsDegree".to_string(),
                JsonValue::Bool(boolean(
                    robj.get("needsDegree").ok_or("Missing needsDegree")?,
                )?),
            );
            for k in ["baseFeeCents", "sessions", "homeworkPieces"] {
                let v = integer(robj.get(k).ok_or("Missing field")?, 0, MAX_INT)?;
                c.insert(k.to_string(), JsonValue::Number(Number::from(v)));
            }
            for (k, low, high) in [
                ("hoursPerSession", 1, 24),
                ("fullTimeStartHour", 0, 23),
                ("fullTimeWeekdayMask", 0, 127),
            ] {
                let v = integer(robj.get(k).ok_or("Missing field")?, low, high)?;
                c.insert(k.to_string(), JsonValue::Number(Number::from(v)));
            }
            let Some(needs_arr) = robj.get("needsAnyCourseIds").and_then(|v| v.as_array()) else {
                return Err("Invalid HART prerequisites".to_string());
            };
            if needs_arr.len() > MAX_ROWS {
                return Err("Invalid HART prerequisites".to_string());
            }
            let mut needs_out = Vec::with_capacity(needs_arr.len());
            let mut seen_needs: HashSet<i64> = HashSet::with_capacity(needs_arr.len());
            for v in needs_arr {
                let id = integer(v, 0, MAX_INT)?;
                if !seen_needs.insert(id) {
                    return Err("Duplicate HART prerequisite".to_string());
                }
                needs_out.push(JsonValue::Number(Number::from(id)));
            }
            c.insert("needsAnyCourseIds".to_string(), JsonValue::Array(needs_out));
            Ok(c)
        })();
        match parsed {
            Ok(m) => courses.push(JsonValue::Object(m)),
            Err(_) => {
                let mut m = Map::new();
                m.insert(
                    "courseId".to_string(),
                    JsonValue::Number(Number::from(course_id)),
                );
                m.insert("itemIds".to_string(), JsonValue::Array(item_ids_json));
                m.insert(
                    "status".to_string(),
                    JsonValue::String("unavailable".to_string()),
                );
                m.insert(
                    "reason".to_string(),
                    JsonValue::String("factory-course-unavailable".to_string()),
                );
                courses.push(JsonValue::Object(m));
            }
        }
    }

    let mut edu_out = Map::new();
    for k in ["provider", "module", "minimumVersion"] {
        edu_out.insert(k.to_string(), edu[k].clone());
    }
    let mut out = Map::new();
    out.insert(
        "model".to_string(),
        JsonValue::String("hart-factory-purchase-gate-v1".to_string()),
    );
    out.insert(
        "restriction".to_string(),
        JsonValue::String("purchase-only".to_string()),
    );
    out.insert("gate".to_string(), feature(obj.get("gate"))?);
    out.insert("education".to_string(), JsonValue::Object(edu_out));
    out.insert("courses".to_string(), JsonValue::Array(courses));
    out.insert(
        "heldRecords".to_string(),
        nested(obj.get("heldRecords"), validate_held),
    );
    Ok(JsonValue::Object(out))
}

fn validate_cafe(data: &JsonValue) -> Result<JsonValue, String> {
    let obj = as_object(data)?;
    const_str(obj, "model", "hart-cafe-stations-v1")?;
    const_int(obj, "sessionsPerStationPerHour", 2)?;
    let raw_sites = rows(
        obj.get("currentSites").ok_or("Missing currentSites")?,
        address,
    )?;
    let mut sites = Vec::with_capacity(raw_sites.len());
    for row in raw_sites {
        let robj = row.as_object().unwrap();
        let (street, number) = address(robj)?;
        let status = enum_str(
            robj.get("status").ok_or("Missing status")?,
            &["ready", "unavailable"],
        )?;
        let st_val = robj.get("usableStations").ok_or("Missing usableStations")?;
        let stations = if status == "ready" {
            JsonValue::Number(Number::from(integer(st_val, 0, MAX_INT)?))
        } else {
            if !st_val.is_null() {
                return Err("Unknown HART cafe stations must be null".to_string());
            }
            JsonValue::Null
        };
        let reason = nullable_text(Some(robj.get("reason").ok_or("Missing reason")?))?;
        let mut addr_m = Map::new();
        addr_m.insert("street".to_string(), JsonValue::String(street));
        addr_m.insert(
            "number".to_string(),
            JsonValue::Number(Number::from(number)),
        );
        let mut s = Map::new();
        s.insert("address".to_string(), JsonValue::Object(addr_m));
        s.insert("status".to_string(), JsonValue::String(status.to_string()));
        s.insert("reason".to_string(), reason);
        s.insert("usableStations".to_string(), stations);
        sites.push(JsonValue::Object(s));
    }
    let mut out = Map::new();
    out.insert(
        "model".to_string(),
        JsonValue::String("hart-cafe-stations-v1".to_string()),
    );
    out.insert(
        "sessionsPerStationPerHour".to_string(),
        JsonValue::Number(Number::from(2)),
    );
    out.insert("state".to_string(), feature(obj.get("state"))?);
    out.insert("currentSites".to_string(), JsonValue::Array(sites));
    Ok(JsonValue::Object(out))
}

fn validate_ambience(_data: &JsonValue) -> Result<JsonValue, String> {
    Err("HART ambience model inputs unavailable".to_string())
}

fn validate_retail(data: &JsonValue) -> Result<JsonValue, String> {
    let obj = as_object(data)?;
    const_str(obj, "ambienceModel", "hart-ambience-demand-v1")?;
    const_str(obj, "officeAmbience", "unchanged")?;
    let mut out = Map::new();
    out.insert(
        "ambienceModel".to_string(),
        JsonValue::String("hart-ambience-demand-v1".to_string()),
    );
    out.insert(
        "officeAmbience".to_string(),
        JsonValue::String("unchanged".to_string()),
    );
    out.insert("cafe".to_string(), nested(obj.get("cafe"), validate_cafe));
    out.insert(
        "ambience".to_string(),
        nested(obj.get("ambience"), validate_ambience),
    );
    Ok(JsonValue::Object(out))
}

const VALIDATORS: &[(&str, ValidatorFn)] = &[
    ("runtime", validate_runtime),
    ("rent", validate_rent),
    ("runningCosts", validate_costs),
    ("factoryPurchases", validate_factory),
    ("retailDemand", validate_retail),
];

pub fn read(save: &Save) -> Option<JsonValue> {
    companion::read(
        save,
        "hart-mod-pack",
        KEY,
        MARKER,
        VALIDATORS,
        &CAPABILITIES,
        &["hartmodpack:", "hardmodepatch:"],
    )
}

pub fn module(save: &Save, name: &str) -> Option<JsonValue> {
    let report = read(save)?;
    let val = report.get("modules")?.get(name)?;
    if val.get("status").and_then(|v| v.as_str()) == Some("ready") {
        val.get("data").cloned()
    } else {
        None
    }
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
    if let Some(mods) = robj.get("modules").and_then(|v| v.as_object()) {
        for (k, v) in mods {
            caps.insert(
                k.clone(),
                v.get("status").cloned().unwrap_or(JsonValue::Null),
            );
        }
    }
    out.insert("capabilities".to_string(), JsonValue::Object(caps));
    if let Some(rt) = robj
        .get("modules")
        .and_then(|m| m.get("runtime"))
        .filter(|m| m.get("status").and_then(|s| s.as_str()) == Some("ready"))
        .and_then(|m| m.get("data"))
        .and_then(|d| d.as_object())
    {
        for k in ["gameplayActive", "blockedByLegacy", "rloReview"] {
            if let Some(v) = rt.get(k) {
                out.insert(k.to_string(), v.clone());
            }
        }
    }
    Some(JsonValue::Object(out))
}
