use std::collections::{BTreeMap, HashMap, HashSet};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Number, Value as JsonValue};
use sha2::{Digest, Sha256};

use crate::companion::{MAX_INT, json_strict_int, mod_data};
use crate::save::arena::Save;

pub const MODEL: &str = "building-values-v1";
pub const MAX_FACTS: usize = 8 * 1024 * 1024;
pub const MAX_ROWS: usize = 10_000;
pub const MARKETING_MODEL: &str = "marketing-six-v1";
pub const VEHICLE_MODEL: &str = "registered-vehicle-wealth-v1";
pub const ECONOMY_MODEL: &str = "economy-capabilities-v1";
pub const NATIVE_ECONOMY_MODEL: &str = "native-economy-v1";
pub const CAMPAIGNS: [&str; 6] = [
    "SmallInternet",
    "MediumInternet",
    "LargeInternet",
    "SmallBillboard",
    "MediumBillboard",
    "LargeBillboard",
];

pub fn number(value: &JsonValue, minimum: f64) -> bool {
    let JsonValue::Number(n) = value else {
        return false;
    };
    let Some(f) = n.as_f64() else {
        return false;
    };
    f.is_finite() && f >= minimum && f <= 1e12
}

fn is_catalogue_amount_syntax(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || b.len() > 64 {
        return false;
    }
    let mut i = 0;
    if b[i] == b'0' {
        i += 1;
    } else if matches!(b[i], b'1'..=b'9') {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    } else {
        return false;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == frac_start {
            return false;
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return false;
        }
    }
    i == b.len()
}

pub fn catalogue_amount(value: &JsonValue) -> Result<f64, String> {
    let Some(s) = value.as_str() else {
        return Err("Invalid native catalogue amount".to_string());
    };
    if !is_catalogue_amount_syntax(s) {
        return Err("Invalid native catalogue amount".to_string());
    }
    let amount: f64 = s
        .parse()
        .map_err(|_| "Invalid native catalogue amount".to_string())?;
    if !amount.is_finite() || !(0.0..=1e12).contains(&amount) {
        return Err("Invalid native catalogue amount".to_string());
    }
    Ok(amount)
}

fn validate_native_economy(block: &JsonValue) -> Result<(), String> {
    let Some(obj) = block.as_object() else {
        return Err("Invalid native economy metadata".to_string());
    };
    let Some(version) = obj.get("version").and_then(json_strict_int) else {
        return Err("Invalid native economy metadata".to_string());
    };
    if version < 1 {
        return Err("Invalid native economy metadata".to_string());
    }
    let Some(model) = obj.get("model").and_then(|v| v.as_str()) else {
        return Err("Invalid native economy metadata".to_string());
    };
    if model.is_empty() {
        return Err("Invalid native economy metadata".to_string());
    }
    if version != 1 || model != NATIVE_ECONOMY_MODEL {
        return Ok(());
    }
    for name in ["itemPrices", "banks"] {
        let Some(module) = obj.get(name).and_then(|v| v.as_object()) else {
            return Err("Invalid native economy status".to_string());
        };
        let Some(status) = module.get("status").and_then(|v| v.as_str()) else {
            return Err("Invalid native economy status".to_string());
        };
        if status != "ready" && status != "unavailable" {
            return Err("Invalid native economy status".to_string());
        }
        if status != "ready" {
            if module.get("data").is_some_and(|v| !v.is_null()) {
                return Err("Unavailable native economy has data".to_string());
            }
            continue;
        }
        let Some(rows) = module.get("data").and_then(|v| v.as_array()) else {
            return Err("Invalid native economy rows".to_string());
        };
        if rows.len() > MAX_ROWS {
            return Err("Invalid native economy rows".to_string());
        }
        if name == "itemPrices"
            && (module.get("basis").and_then(|v| v.as_str())
                != Some("registered-catalogue-before-transaction-multipliers")
                || module.get("gameMarketMultiplierIncluded") != Some(&JsonValue::Bool(false))
                || module.get("importMultiplierIncluded") != Some(&JsonValue::Bool(false)))
        {
            return Err("Unsupported native catalogue basis".to_string());
        }
        if name == "itemPrices" {
            let mut seen = HashSet::with_capacity(rows.len());
            for row in rows {
                let Some(robj) = row.as_object() else {
                    return Err("Invalid native economy row".to_string());
                };
                let Some(key) = robj.get("itemId").and_then(|v| v.as_str()) else {
                    return Err("Invalid native item identity".to_string());
                };
                if key.is_empty() {
                    return Err("Invalid native item identity".to_string());
                }
                for field in ["wholesaleAmount", "defaultMarketAmount"] {
                    catalogue_amount(robj.get(field).unwrap_or(&JsonValue::Null))?;
                }
                if !seen.insert(key.to_string()) {
                    return Err("Duplicate native economy identity".to_string());
                }
            }
        } else {
            let mut seen = HashSet::with_capacity(rows.len());
            for row in rows {
                let Some(robj) = row.as_object() else {
                    return Err("Invalid native economy row".to_string());
                };
                let Some(addr) = robj.get("address").and_then(|v| v.as_object()) else {
                    return Err("Invalid native bank address".to_string());
                };
                let Some(street) = addr.get("street").and_then(|v| v.as_str()) else {
                    return Err("Invalid native bank address".to_string());
                };
                let Some(num) = addr.get("number").and_then(json_strict_int) else {
                    return Err("Invalid native bank address".to_string());
                };
                if street.is_empty() || num < 0 {
                    return Err("Invalid native bank address".to_string());
                }
                let Some(bname) = robj.get("name").and_then(|v| v.as_str()) else {
                    return Err("Invalid native bank name".to_string());
                };
                if bname.is_empty() {
                    return Err("Invalid native bank name".to_string());
                }
                for field in ["capAmount", "interestMultiplier"] {
                    catalogue_amount(robj.get(field).unwrap_or(&JsonValue::Null))?;
                }
                for field in ["annualRatePercent", "yearsToPayLoan", "paybackDays"] {
                    let Some(v) = robj.get(field).and_then(json_strict_int) else {
                        return Err("Invalid native bank terms".to_string());
                    };
                    if !(0..=(i32::MAX as i64)).contains(&v) {
                        return Err("Invalid native bank terms".to_string());
                    }
                }
                if robj.get("eligibilityBasis").and_then(|v| v.as_str())
                    != Some("native-statements-and-wealth")
                    || !matches!(
                        robj.get("securedAccountRules").and_then(|v| v.as_str()),
                        Some("provider-owned" | "none")
                    )
                {
                    return Err("Unsupported native bank eligibility".to_string());
                }
                if !seen.insert((street.to_string(), num)) {
                    return Err("Duplicate native economy identity".to_string());
                }
            }
        }
    }
    Ok(())
}

pub fn native_economy<'a>(facts: Option<&'a JsonValue>, name: &str) -> Option<&'a Vec<JsonValue>> {
    let block = facts?.get("nativeEconomy")?.as_object()?;
    if block.get("version").and_then(json_strict_int) == Some(1)
        && block.get("model").and_then(|v| v.as_str()) == Some(NATIVE_ECONOMY_MODEL)
    {
        let module = block.get(name)?.as_object()?;
        if module.get("status").and_then(|v| v.as_str()) == Some("ready") {
            return module.get("data")?.as_array();
        }
    }
    None
}

pub fn lease_quote(row: &JsonValue) -> Option<&JsonValue> {
    let quote = row.get("newLease")?.as_object()?;
    if quote.get("version").and_then(json_strict_int) == Some(1)
        && quote.get("status").and_then(|v| v.as_str()) == Some("ready")
    {
        return quote.get("data");
    }
    None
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

pub fn validate(
    facts: &JsonValue,
    raw: Option<&[u8]>,
    stamp: Option<&str>,
    character: Option<&str>,
) -> Result<JsonValue, String> {
    let Some(obj) = facts.as_object() else {
        return Err("Unsupported building facts schema or calculation model".to_string());
    };
    if obj.get("schemaVersion").and_then(json_strict_int) != Some(1)
        || obj.get("model").and_then(|v| v.as_str()) != Some(MODEL)
    {
        return Err("Unsupported building facts schema or calculation model".to_string());
    }
    let serialized = serde_json::to_string(facts)
        .map_err(|_| "Building facts are too large".to_string())?;
    if serialized.len() > MAX_FACTS {
        return Err("Building facts are too large".to_string());
    }
    let Some(f_char) = obj.get("character").and_then(|v| v.as_str()) else {
        return Err("Building facts have no character".to_string());
    };
    if f_char.is_empty() {
        return Err("Building facts have no character".to_string());
    }
    let Some(f_stamp) = obj.get("stamp").and_then(|v| v.as_str()) else {
        return Err("Building facts have no snapshot stamp".to_string());
    };
    if f_stamp.is_empty() {
        return Err("Building facts have no snapshot stamp".to_string());
    }
    let Some(f_build) = obj.get("build").and_then(json_strict_int) else {
        return Err("Invalid building facts game build".to_string());
    };
    if f_build < 0 {
        return Err("Invalid building facts game build".to_string());
    }
    let Some(save_sha) = obj.get("saveSha256").and_then(|v| v.as_str()) else {
        return Err("Building facts have no save hash".to_string());
    };
    if save_sha.len() != 64
        || !save_sha
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("Building facts have no save hash".to_string());
    }
    if let Some(raw_bytes) = raw
        && sha256_hex(raw_bytes) != save_sha
    {
        return Err("Building facts belong to a different save".to_string());
    }
    if let Some(st) = stamp
        && st != f_stamp
    {
        return Err("Building facts belong to a different refresh".to_string());
    }
    if let Some(ch) = character
        && ch != f_char
    {
        return Err("Building facts belong to a different character".to_string());
    }
    let Some(rows) = obj.get("buildings").and_then(|v| v.as_array()) else {
        return Err("Invalid building facts list".to_string());
    };
    if rows.len() > MAX_ROWS {
        return Err("Invalid building facts list".to_string());
    }
    let mut seen_buildings: HashSet<(String, i64)> = HashSet::with_capacity(rows.len());
    for row in rows {
        let Some(robj) = row.as_object() else {
            return Err("Invalid building address".to_string());
        };
        let Some(street) = robj.get("street").and_then(|v| v.as_str()) else {
            return Err("Invalid building address".to_string());
        };
        if street.is_empty() {
            return Err("Invalid building address".to_string());
        }
        let Some(num) = robj.get("number").and_then(json_strict_int) else {
            return Err("Invalid building number".to_string());
        };
        if num < 0 {
            return Err("Invalid building number".to_string());
        }
        if !seen_buildings.insert((street.to_string(), num)) {
            return Err("Duplicate building facts".to_string());
        }
        for field in ["type", "size", "neighbourhood"] {
            let Some(s) = robj.get(field).and_then(|v| v.as_str()) else {
                return Err("Incomplete building identity".to_string());
            };
            if s.is_empty() {
                return Err("Incomplete building identity".to_string());
            }
        }
        let Some(ver) = robj.get("version").and_then(json_strict_int) else {
            return Err("Invalid building version".to_string());
        };
        if ver < -1 {
            return Err("Invalid building version".to_string());
        }
        for field in ["area", "propertyArea", "traffic"] {
            if !number(robj.get(field).unwrap_or(&JsonValue::Null), 0.0) {
                return Err(format!("Invalid building {field}"));
            }
        }
        if let Some(dep) = robj.get("signedDepositCents") {
            let Some(i) = json_strict_int(dep) else {
                return Err("Invalid signed lease deposit".to_string());
            };
            if !(0..=MAX_INT).contains(&i) {
                return Err("Invalid signed lease deposit".to_string());
            }
        }
        if let Some(quote) = robj.get("newLease") {
            let Some(qobj) = quote.as_object() else {
                return Err("Invalid new lease quote version".to_string());
            };
            let Some(qver) = qobj.get("version").and_then(json_strict_int) else {
                return Err("Invalid new lease quote version".to_string());
            };
            if qver < 1 {
                return Err("Invalid new lease quote version".to_string());
            }
            if qver == 1 {
                let Some(status) = qobj.get("status").and_then(|v| v.as_str()) else {
                    return Err("Invalid new lease quote status".to_string());
                };
                if status != "ready" && status != "unavailable" {
                    return Err("Invalid new lease quote status".to_string());
                }
                let qdata = qobj.get("data");
                if status == "unavailable" {
                    if qdata.is_some_and(|v| !v.is_null()) {
                        return Err("Unavailable new lease quote has data".to_string());
                    }
                } else {
                    let Some(vobj) = qdata.and_then(|v| v.as_object()) else {
                        return Err("Invalid new lease quote".to_string());
                    };
                    let basis = vobj.get("basis").and_then(|v| v.as_str());
                    let dep_basis = vobj.get("depositBasis").and_then(|v| v.as_str());
                    let valid_pair = matches!(
                        (basis, dep_basis),
                        (
                            Some("native-live-quote"),
                            Some("native-rent-times-deposit-days")
                        ) | (Some("owned-no-lease"), Some("owned-no-lease"))
                    );
                    if !valid_pair {
                        return Err("Invalid new lease quote".to_string());
                    }
                    let rent_cents = vobj.get("rentCents").and_then(json_strict_int);
                    let dep_cents = vobj.get("depositCents").and_then(json_strict_int);
                    let (Some(rc), Some(dc)) = (rent_cents, dep_cents) else {
                        return Err("Invalid new lease quote".to_string());
                    };
                    if !(0..=MAX_INT).contains(&rc) || !(0..=MAX_INT).contains(&dc) {
                        return Err("Invalid new lease quote".to_string());
                    }
                    if basis == Some("owned-no-lease") && (rc != 0 || dc != 0) {
                        return Err("Invalid new lease quote".to_string());
                    }
                }
            }
        }
        let Some(cap) = robj.get("capacity") else {
            return Err("Invalid building capacity".to_string());
        };
        if !cap.is_null() && !number(cap, -1.0) {
            return Err("Invalid building capacity".to_string());
        }
        if let Some(mkt) = robj.get("marketing")
            && !mkt.is_null()
        {
            let Some(mobj) = mkt.as_object() else {
                return Err("Invalid marketing multipliers".to_string());
            };
            if !number(
                mobj.get("reachMultiplier").unwrap_or(&JsonValue::Null),
                0.0,
            ) || !number(mobj.get("strength").unwrap_or(&JsonValue::Null), 0.0)
            {
                return Err("Invalid marketing multipliers".to_string());
            }
        }
    }

    let mut campaign_names: HashSet<String> = CAMPAIGNS.iter().map(|s| (*s).to_string()).collect();
    if let Some(types) = obj.get("marketingTypes")
        && !types.is_null()
    {
        let Some(tarr) = types.as_array() else {
            return Err("Invalid marketing campaign catalogue".to_string());
        };
        if tarr.is_empty() || tarr.len() > MAX_ROWS {
            return Err("Invalid marketing campaign catalogue".to_string());
        }
        let mut ids: HashSet<i64> = HashSet::with_capacity(tarr.len());
        campaign_names.clear();
        for row in tarr {
            let Some(robj) = row.as_object() else {
                return Err("Invalid marketing campaign identity".to_string());
            };
            let Some(id) = robj.get("id").and_then(json_strict_int) else {
                return Err("Invalid marketing campaign identity".to_string());
            };
            if id < 0 {
                return Err("Invalid marketing campaign identity".to_string());
            }
            let Some(cname) = robj.get("name").and_then(|v| v.as_str()) else {
                return Err("Invalid marketing campaign identity".to_string());
            };
            if cname.is_empty() || ids.contains(&id) || campaign_names.contains(cname) {
                return Err("Invalid marketing campaign identity".to_string());
            }
            ids.insert(id);
            campaign_names.insert(cname.to_string());
            if !number(robj.get("price").unwrap_or(&JsonValue::Null), 0.0)
                || !number(robj.get("reach").unwrap_or(&JsonValue::Null), 0.0)
            {
                return Err("Invalid marketing campaign values".to_string());
            }
        }
    }

    if let Some(mm) = obj.get("marketingModel") {
        let Some(s) = mm.as_str() else {
            return Err("Invalid marketing calculation model".to_string());
        };
        if s.is_empty() {
            return Err("Invalid marketing calculation model".to_string());
        }
    }

    let Some(agencies) = obj.get("agencies").and_then(|v| v.as_array()) else {
        return Err("Invalid marketing agencies".to_string());
    };
    if agencies.len() > MAX_ROWS {
        return Err("Invalid marketing agencies".to_string());
    }
    let mut seen_agencies: HashSet<(String, i64)> = HashSet::with_capacity(agencies.len());
    for row in agencies {
        let Some(robj) = row.as_object() else {
            return Err("Invalid marketing agency".to_string());
        };
        let Some(street) = robj.get("street").and_then(|v| v.as_str()) else {
            return Err("Invalid marketing agency".to_string());
        };
        if street.is_empty() {
            return Err("Invalid marketing agency".to_string());
        }
        let Some(num) = robj.get("number").and_then(json_strict_int) else {
            return Err("Invalid marketing agency".to_string());
        };
        if num < 0 {
            return Err("Invalid marketing agency".to_string());
        }
        let Some(tarr) = robj.get("types").and_then(|v| v.as_array()) else {
            return Err("Invalid marketing agency".to_string());
        };
        let mut seen_types: HashSet<&str> = HashSet::with_capacity(tarr.len());
        for t in tarr {
            let Some(ts) = t.as_str() else {
                return Err("Invalid marketing agency".to_string());
            };
            if !campaign_names.contains(ts) || !seen_types.insert(ts) {
                return Err("Invalid marketing agency".to_string());
            }
        }
        if !seen_agencies.insert((street.to_string(), num)) {
            return Err("Duplicate marketing agency".to_string());
        }
    }

    if let Some(wholesalers_val) = obj.get("wholesalers") {
        let Some(wholesalers) = wholesalers_val.as_array() else {
            return Err("Invalid wholesalers".to_string());
        };
        if wholesalers.len() > MAX_ROWS {
            return Err("Invalid wholesalers".to_string());
        }
        let mut seen_wh: HashSet<(String, i64)> = HashSet::with_capacity(wholesalers.len());
        for row in wholesalers {
            let Some(robj) = row.as_object() else {
                return Err("Invalid wholesaler address".to_string());
            };
            let Some(street) = robj.get("street").and_then(|v| v.as_str()) else {
                return Err("Invalid wholesaler address".to_string());
            };
            let Some(num) = robj.get("number").and_then(json_strict_int) else {
                return Err("Invalid wholesaler address".to_string());
            };
            if street.is_empty() || num < 0 {
                return Err("Invalid wholesaler address".to_string());
            }
            if !seen_wh.insert((street.to_string(), num)) {
                return Err("Duplicate wholesaler".to_string());
            }
            let fee_ok = robj
                .get("fee")
                .and_then(|v| v.as_f64())
                .is_some_and(|f| f.is_finite() && f >= 0.0);
            if !fee_ok {
                return Err("Invalid wholesale delivery fee".to_string());
            }
            let Some(products) = robj.get("products").and_then(|v| v.as_array()) else {
                return Err("Invalid wholesale products".to_string());
            };
            if products.len() > MAX_ROWS {
                return Err("Invalid wholesale products".to_string());
            }
            let mut seen_p: HashSet<&str> = HashSet::with_capacity(products.len());
            for p in products {
                let Some(ps) = p.as_str() else {
                    return Err("Invalid wholesale products".to_string());
                };
                if ps.is_empty() || !seen_p.insert(ps) {
                    return Err("Invalid wholesale products".to_string());
                }
            }
        }
    }

    if let Some(vehicles) = obj.get("vehiclePrices") {
        let Some(vobj) = vehicles.as_object() else {
            return Err("Invalid vehicle price catalogue metadata".to_string());
        };
        let Some(sv) = vobj.get("schemaVersion").and_then(json_strict_int) else {
            return Err("Invalid vehicle price catalogue metadata".to_string());
        };
        if sv < 1 {
            return Err("Invalid vehicle price catalogue metadata".to_string());
        }
        let Some(vmodel) = vobj.get("model").and_then(|v| v.as_str()) else {
            return Err("Invalid vehicle price catalogue metadata".to_string());
        };
        if vmodel.is_empty() {
            return Err("Invalid vehicle price catalogue metadata".to_string());
        }
        if sv == 1 && vmodel == VEHICLE_MODEL {
            let Some(prices) = vobj.get("prices").and_then(|v| v.as_object()) else {
                return Err("Invalid vehicle price catalogue".to_string());
            };
            if prices.len() > MAX_ROWS {
                return Err("Invalid vehicle price catalogue".to_string());
            }
            for (k, v) in prices {
                if k.is_empty() || !number(v, 0.0) {
                    return Err("Invalid vehicle price catalogue".to_string());
                }
            }
        }
    }

    if let Some(economy) = obj.get("economy") {
        let Some(eobj) = economy.as_object() else {
            return Err("Invalid economy capability metadata".to_string());
        };
        let Some(sv) = eobj.get("schemaVersion").and_then(json_strict_int) else {
            return Err("Invalid economy capability metadata".to_string());
        };
        if sv < 1 {
            return Err("Invalid economy capability metadata".to_string());
        }
        let Some(emodel) = eobj.get("model").and_then(|v| v.as_str()) else {
            return Err("Invalid economy capability metadata".to_string());
        };
        if emodel.is_empty() {
            return Err("Invalid economy capability metadata".to_string());
        }
        if sv == 1 && emodel == ECONOMY_MODEL {
            let Some(providers) = eobj.get("providers").and_then(|v| v.as_array()) else {
                return Err("Invalid economy providers".to_string());
            };
            if providers.len() > MAX_ROWS {
                return Err("Invalid economy providers".to_string());
            }
            let mut seen_p: HashSet<&str> = HashSet::with_capacity(providers.len());
            for provider in providers {
                let Some(pobj) = provider.as_object() else {
                    return Err("Invalid economy provider identity".to_string());
                };
                let Some(pid) = pobj.get("id").and_then(|v| v.as_str()) else {
                    return Err("Invalid economy provider identity".to_string());
                };
                let Some(pver) = pobj.get("version").and_then(|v| v.as_str()) else {
                    return Err("Invalid economy provider identity".to_string());
                };
                let Some(pstat) = pobj.get("status").and_then(|v| v.as_str()) else {
                    return Err("Invalid economy provider identity".to_string());
                };
                if pid.is_empty()
                    || pver.is_empty()
                    || (pstat != "observed" && pstat != "unavailable")
                    || !seen_p.insert(pid)
                {
                    return Err("Invalid economy provider identity".to_string());
                }
                let Some(rules) = pobj.get("rules").and_then(|v| v.as_object()) else {
                    return Err("Invalid economy provider observations".to_string());
                };
                if rules.len() > MAX_ROWS {
                    return Err("Invalid economy provider observations".to_string());
                }
                for (rk, rv) in rules {
                    if rk.is_empty() || (!rv.is_null() && !rv.is_boolean()) {
                        return Err("Invalid economy provider observations".to_string());
                    }
                }
                if let Some(rca) = pobj.get("runningCostsAvailable")
                    && !rca.is_null()
                    && !rca.is_boolean()
                {
                    return Err("Invalid economy provider observations".to_string());
                }
            }
        }
    }

    if let Some(ne) = obj.get("nativeEconomy") {
        validate_native_economy(ne)?;
    }
    Ok(facts.clone())
}

pub fn marketing_supported(facts: Option<&JsonValue>) -> bool {
    let Some(f) = facts else {
        return true;
    };
    let Some(obj) = f.as_object() else {
        return true;
    };
    if obj.is_empty() {
        return true;
    }
    let model = obj
        .get("marketingModel")
        .and_then(|v| v.as_str())
        .unwrap_or(MARKETING_MODEL);
    if model != MARKETING_MODEL {
        return false;
    }
    let Some(types) = obj.get("marketingTypes").and_then(|v| v.as_array()) else {
        return false;
    };
    if types.len() != CAMPAIGNS.len() {
        return false;
    }
    for (i, (row, expected_name)) in types.iter().zip(CAMPAIGNS.iter()).enumerate() {
        let Some(robj) = row.as_object() else {
            return false;
        };
        if robj.get("id").and_then(json_strict_int) != Some(i as i64)
            || robj.get("name").and_then(|v| v.as_str()) != Some(*expected_name)
        {
            return false;
        }
    }
    true
}

pub fn vehicle_prices(facts: Option<&JsonValue>) -> Option<Map<String, JsonValue>> {
    let block = facts?.get("vehiclePrices")?.as_object()?;
    if block.get("schemaVersion").and_then(json_strict_int) == Some(1)
        && block.get("model").and_then(|v| v.as_str()) == Some(VEHICLE_MODEL)
    {
        return block.get("prices")?.as_object().cloned();
    }
    None
}

pub fn pack(raw: &[u8], facts: &JsonValue) -> Result<Vec<u8>, String> {
    validate(facts, Some(raw), None, None)?;
    let mut obj = Map::new();
    obj.insert(
        "format".to_string(),
        JsonValue::String("big-copilot-save".to_string()),
    );
    obj.insert("version".to_string(), JsonValue::Number(Number::from(1)));
    obj.insert(
        "save".to_string(),
        JsonValue::String(STANDARD.encode(raw)),
    );
    obj.insert("facts".to_string(), facts.clone());
    serde_json::to_vec(&JsonValue::Object(obj)).map_err(|_| "Failed to pack save".to_string())
}

pub fn unpack(data: &[u8]) -> Result<(Vec<u8>, Option<JsonValue>), String> {
    let trimmed = data
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|i| &data[i..])
        .unwrap_or(&[]);
    if !trimmed.starts_with(b"{") {
        return Ok((data.to_vec(), None));
    }
    let parsed: JsonValue =
        serde_json::from_slice(data).map_err(|_| "Invalid portable save".to_string())?;
    let Some(obj) = parsed.as_object() else {
        return Err("Invalid portable save".to_string());
    };
    if obj.get("format").and_then(|v| v.as_str()) != Some("big-copilot-save")
        || obj.get("version").and_then(json_strict_int) != Some(1)
    {
        return Err("Unsupported portable save format".to_string());
    }
    let Some(save_b64) = obj.get("save").and_then(|v| v.as_str()) else {
        return Err("Invalid portable save".to_string());
    };
    let raw = STANDARD
        .decode(save_b64)
        .map_err(|_| "Invalid portable save".to_string())?;
    let Some(facts_val) = obj.get("facts") else {
        return Err("Invalid portable save".to_string());
    };
    let validated = validate(facts_val, Some(&raw), None, None)?;
    Ok((raw, Some(validated)))
}

fn clean_size(value: &str) -> String {
    value
        .strip_prefix("ba:buildingsize_")
        .unwrap_or(value)
        .to_uppercase()
}

pub type AlcwareRecord = (String, i32, String, i32, i32);

pub fn alcware(value: &str) -> Result<Vec<AlcwareRecord>, String> {
    if value.chars().count() > MAX_FACTS {
        return Err("Invalid renovation data".to_string());
    }
    if !(value.starts_with("RCR3:") || value.starts_with("RCR4:") || value.starts_with("RCR5:")) {
        return Err("Unsupported renovation data".to_string());
    }
    let bytes = STANDARD
        .decode(&value[5..])
        .map_err(|_| "Invalid renovation data".to_string())?;
    let mut pos = 0usize;

    let read_u8 = |p: &mut usize| -> Result<u8, String> {
        if *p >= bytes.len() {
            return Err("Truncated renovation data".to_string());
        }
        let b = bytes[*p];
        *p += 1;
        Ok(b)
    };
    let read_i32 = |p: &mut usize| -> Result<i32, String> {
        if *p + 4 > bytes.len() {
            return Err("Truncated renovation data".to_string());
        }
        let arr: [u8; 4] = bytes[*p..*p + 4].try_into().unwrap();
        *p += 4;
        Ok(i32::from_le_bytes(arr))
    };
    let read_f32 = |p: &mut usize| -> Result<f32, String> {
        if *p + 4 > bytes.len() {
            return Err("Truncated renovation data".to_string());
        }
        let arr: [u8; 4] = bytes[*p..*p + 4].try_into().unwrap();
        *p += 4;
        Ok(f32::from_le_bytes(arr))
    };
    let read_count = |p: &mut usize| -> Result<usize, String> {
        let n = read_i32(p)?;
        if n < 0 || (n as usize) > MAX_ROWS {
            return Err("Invalid renovation count".to_string());
        }
        Ok(n as usize)
    };
    let read_string = |p: &mut usize| -> Result<String, String> {
        let mut n: usize = 0;
        let mut shift = 0u32;
        while shift < 35 {
            let b = read_u8(p)?;
            n |= ((b & 127) as usize) << shift;
            if b < 128 {
                if n > MAX_FACTS {
                    return Err("Invalid renovation string".to_string());
                }
                if *p + n > bytes.len() {
                    return Err("Truncated renovation string".to_string());
                }
                let raw = &bytes[*p..*p + n];
                *p += n;
                let s = std::str::from_utf8(raw)
                    .map_err(|_| "Invalid renovation string".to_string())?;
                return Ok(s.to_string());
            }
            shift += 7;
        }
        Err("Invalid renovation string length".to_string())
    };

    let version = read_i32(&mut pos)?;
    if value.get(..5) != Some(format!("RCR{version}:").as_str())
        || !matches!(version, 3..=5)
    {
        return Err("Unsupported renovation version".to_string());
    }
    let _ = read_i32(&mut pos)?;
    let _ = read_i32(&mut pos)?;
    if version == 4 {
        let _ = read_i32(&mut pos)?;
    } else if version == 5 {
        let _ = read_u8(&mut pos)?;
    }
    let skip_n = read_count(&mut pos)?;
    for _ in 0..skip_n {
        let _ = read_i32(&mut pos)?;
        let _ = read_i32(&mut pos)?;
    }
    let rec_n = read_count(&mut pos)?;
    let mut rows = Vec::with_capacity(rec_n);
    let mut seen: HashSet<(String, i32)> = HashSet::with_capacity(rec_n);
    for _ in 0..rec_n {
        if read_i32(&mut pos)? != 1 {
            return Err("Unsupported renovation record".to_string());
        }
        let street = read_string(&mut pos)?;
        let number_ = read_i32(&mut pos)?;
        let _ = read_string(&mut pos)?;
        let _ = read_i32(&mut pos)?;
        let original_area = read_i32(&mut pos)?;
        let size = read_string(&mut pos)?;
        let version_ = read_i32(&mut pos)?;
        let _ = read_i32(&mut pos)?;
        let _ = read_string(&mut pos)?;
        if version >= 4 {
            let _ = read_u8(&mut pos)?;
            let _ = read_f32(&mut pos)?;
        }
        if street.is_empty()
            || number_ < 0
            || version_ < 0
            || size.is_empty()
            || original_area < 0
        {
            return Err("Invalid renovation record".to_string());
        }
        if !seen.insert((street.clone(), number_)) {
            return Err("Duplicate renovation record".to_string());
        }
        rows.push((street, number_, clean_size(&size), version_, original_area));
    }
    if pos < bytes.len() {
        return Err("Trailing renovation data".to_string());
    }
    Ok(rows)
}

pub fn resolve(
    save: &Save,
    baseline: &BTreeMap<(String, i64), JsonValue>,
) -> BTreeMap<(String, i64), JsonValue> {
    let mut table: BTreeMap<(String, i64), JsonValue> = baseline.clone();
    let mut layouts: HashSet<(Option<String>, Option<String>, Option<i64>)> = HashSet::new();
    for r in baseline.values() {
        let t = r.get("t").and_then(|v| v.as_str()).map(str::to_string);
        let z = r.get("z").and_then(|v| v.as_str()).map(str::to_string);
        let v = r.get("v").and_then(json_strict_int);
        layouts.insert((t, z, v));
    }

    let md = mod_data(save);
    if let Some(&val) = md.get("RetailCapacityUpgrades.renovations.v2") {
        let records = match save.value_as_str(val).map(alcware) {
            Some(Ok(r)) => r,
            _ => {
                for row in table.values_mut() {
                    if let Some(obj) = row.as_object_mut() {
                        obj.insert("factsUnavailable".to_string(), JsonValue::Bool(true));
                        obj.insert("layoutKnown".to_string(), JsonValue::Bool(false));
                        obj.insert("layoutCapacity".to_string(), JsonValue::Null);
                        obj.insert("m".to_string(), JsonValue::Null);
                    }
                }
                Vec::new()
            }
        };
        let mut areas_of: HashMap<(Option<String>, String), Vec<JsonValue>> = HashMap::new();
        for (street, n, size, version, area) in records {
            let key = (street, n as i64);
            let Some(row) = table.get_mut(&key) else {
                continue;
            };
            let Some(robj) = row.as_object_mut() else {
                continue;
            };
            let rt = robj.get("t").and_then(|v| v.as_str()).map(str::to_string);
            let group = (rt.clone(), size.clone());
            let areas = areas_of.entry(group.clone()).or_insert_with(|| {
                let mut distinct: Vec<JsonValue> = Vec::new();
                for br in baseline.values() {
                    let bt = br.get("t").and_then(|v| v.as_str()).map(str::to_string);
                    let bz = br.get("z").and_then(|v| v.as_str());
                    if bt == group.0
                        && bz == Some(group.1.as_str())
                        && let Some(m) = br.get("m")
                        && !distinct.iter().any(|existing| existing == m)
                    {
                        distinct.push(m.clone());
                    }
                }
                distinct
            });
            let known = layouts.contains(&(rt, Some(size.clone()), Some(version as i64)))
                && areas.len() == 1;
            robj.insert("z".to_string(), JsonValue::String(size));
            robj.insert("v".to_string(), JsonValue::Number(Number::from(version)));
            robj.insert(
                "m".to_string(),
                if known {
                    areas[0].clone()
                } else {
                    JsonValue::Null
                },
            );
            robj.insert(
                "propertyArea".to_string(),
                JsonValue::Number(Number::from(area)),
            );
            robj.insert(
                "factsSource".to_string(),
                JsonValue::String("alcware".to_string()),
            );
            robj.insert("layoutKnown".to_string(), JsonValue::Bool(known));
            if !known {
                robj.insert("layoutCapacity".to_string(), JsonValue::Null);
                robj.insert("factsUnavailable".to_string(), JsonValue::Bool(true));
            }
        }
    }

    if let Some(ref facts) = save.facts
        && let Some(fobj) = facts.as_object()
        && !fobj.is_empty()
    {
        let types = if marketing_supported(Some(facts)) {
            fobj.get("marketingTypes").cloned()
        } else {
            None
        };
        let empty = Vec::new();
        let buildings = fobj
            .get("buildings")
            .and_then(|v| v.as_array())
            .unwrap_or(&empty);
        let mut present: HashSet<(String, i64)> = HashSet::with_capacity(buildings.len());
        for item in buildings {
            if let (Some(st), Some(num)) = (
                item.get("street").and_then(|v| v.as_str()),
                item.get("number").and_then(json_strict_int),
            ) {
                present.insert((st.to_string(), num));
            }
        }
        for (key, row) in table.iter_mut() {
            if !present.contains(key)
                && let Some(obj) = row.as_object_mut()
            {
                obj.insert("factsUnavailable".to_string(), JsonValue::Bool(true));
                obj.insert("layoutKnown".to_string(), JsonValue::Bool(false));
                obj.insert("layoutCapacity".to_string(), JsonValue::Null);
                obj.insert("m".to_string(), JsonValue::Null);
            }
        }
        for item in buildings {
            let Some(iobj) = item.as_object() else {
                continue;
            };
            let Some(st) = iobj.get("street").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(num) = iobj.get("number").and_then(json_strict_int) else {
                continue;
            };
            let key = (st.to_string(), num);
            let entry = table.entry(key.clone()).or_insert_with(|| {
                let mut m = Map::new();
                m.insert("s".to_string(), JsonValue::String(key.0.clone()));
                m.insert("n".to_string(), JsonValue::Number(Number::from(key.1)));
                JsonValue::Object(m)
            });
            let Some(robj) = entry.as_object_mut() else {
                continue;
            };
            let kind = iobj
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .strip_prefix("ba:buildingtype_")
                .unwrap_or(iobj.get("type").and_then(|v| v.as_str()).unwrap_or(""))
                .to_string();
            let size = clean_size(iobj.get("size").and_then(|v| v.as_str()).unwrap_or(""));
            let ver = iobj.get("version").and_then(json_strict_int).unwrap_or(-1);
            let hood = iobj
                .get("neighbourhood")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .strip_prefix("ba:neighborhood_")
                .unwrap_or(
                    iobj.get("neighbourhood")
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                )
                .to_string();
            let cap_val = iobj.get("capacity").unwrap_or(&JsonValue::Null);
            let layout_cap = if !cap_val.is_null()
                && cap_val.as_f64().is_some_and(|c| c >= 0.0)
            {
                cap_val.clone()
            } else {
                JsonValue::Null
            };
            let cap_is_zero = cap_val.as_f64() == Some(0.0);

            robj.insert("t".to_string(), JsonValue::String(kind.clone()));
            robj.insert("z".to_string(), JsonValue::String(size.clone()));
            robj.insert("v".to_string(), JsonValue::Number(Number::from(ver)));
            robj.insert(
                "m".to_string(),
                iobj.get("area").cloned().unwrap_or(JsonValue::Null),
            );
            robj.insert("h".to_string(), JsonValue::String(hood));
            robj.insert(
                "x".to_string(),
                iobj.get("traffic").cloned().unwrap_or(JsonValue::Null),
            );
            robj.insert("layoutCapacity".to_string(), layout_cap);
            robj.insert(
                "propertyArea".to_string(),
                iobj.get("propertyArea").cloned().unwrap_or(JsonValue::Null),
            );
            robj.insert(
                "factsSource".to_string(),
                JsonValue::String("game".to_string()),
            );
            robj.insert(
                "layoutKnown".to_string(),
                JsonValue::Bool(layouts.contains(&(Some(kind), Some(size), Some(ver)))),
            );
            robj.remove("factsUnavailable");
            for field in ["newLease", "signedDepositCents"] {
                if let Some(fv) = iobj.get(field) {
                    robj.insert(field.to_string(), fv.clone());
                }
            }
            if let (Some(mkt), Some(ts)) = (iobj.get("marketing").filter(|v| !v.is_null()), &types)
                && let Some(mobj) = mkt.as_object()
            {
                let mut rules = mobj.clone();
                rules.insert("types".to_string(), ts.clone());
                if cap_is_zero {
                    rules.insert("reachMultiplier".to_string(), JsonValue::Number(Number::from(0)));
                }
                robj.insert("marketingRules".to_string(), JsonValue::Object(rules));
            } else {
                robj.insert("marketingUnavailable".to_string(), JsonValue::Bool(true));
                robj.remove("marketingRules");
            }
        }
    }

    table
}
