use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Number, Value as JsonValue};

use crate::companion::json_strict_int;
use crate::facts;
use crate::hart;
use crate::rlo;
use crate::save::arena::{Save, TAG_F32, TAG_F64, TAG_I32, TAG_I64, TAG_OBJ};

#[derive(Clone, Debug, Default)]
pub struct EconomyContext {
    pub reports: Map<String, JsonValue>,
}

pub fn context(save: &Save) -> EconomyContext {
    let mut reports = Map::new();
    if let Some(r) = rlo::read(save) {
        reports.insert("rlo".to_string(), r);
    }
    if let Some(h) = hart::read(save) {
        reports.insert("hart".to_string(), h);
    }
    if let Some(observed) = save
        .facts
        .as_ref()
        .and_then(|f| f.get("economy"))
        .and_then(|v| v.as_object())
        && observed.get("schemaVersion").and_then(json_strict_int) == Some(1)
        && observed.get("model").and_then(|v| v.as_str()) == Some("economy-capabilities-v1")
    {
        let providers: HashSet<&str> = observed
            .get("providers")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| p.get("id").and_then(|id| id.as_str()))
                    .collect()
            })
            .unwrap_or_default();
        if !providers.contains("real-life-overhaul") {
            reports.remove("rlo");
        }
        if !providers.contains("hart-mod-pack") && !providers.contains("hard-mode-patch") {
            reports.remove("hart");
        }
    }
    EconomyContext { reports }
}

impl EconomyContext {
    pub fn from_reports(reports: Map<String, JsonValue>) -> Self {
        Self { reports }
    }

    pub fn report(&self, provider: &str) -> Option<&JsonValue> {
        self.reports.get(provider)
    }

    pub fn module_status(&self, provider: &str, name: &str) -> &str {
        match self.report(provider) {
            None => "disabled",
            Some(rep) => rep
                .get("modules")
                .and_then(|m| m.get(name))
                .and_then(|m| m.get("status"))
                .and_then(|s| s.as_str())
                .unwrap_or("unavailable"),
        }
    }

    pub fn data(&self, provider: &str, name: &str) -> Option<&JsonValue> {
        let rep = self.report(provider)?;
        let m = rep.get("modules")?.get(name)?;
        if m.get("status").and_then(|s| s.as_str()) == Some("ready") {
            m.get("data")
        } else {
            None
        }
    }

    pub fn footfall(&self, save: &Save) -> Vec<((String, i64), JsonValue)> {
        let mut regs: HashMap<(String, i64), u32> = HashMap::new();
        if let Some(bregs) = save.root_prop("BuildingRegistrations") {
            for r in save.items(bregs) {
                if r.tag != TAG_OBJ {
                    continue;
                }
                if let (Some(st), Some(num)) = (
                    save.get_prop_by_name(r.payload, "StreetName")
                        .and_then(|v| save.value_as_str(v)),
                    save.get_prop_by_name(r.payload, "StreetNumber")
                        .and_then(|v| save.value_as_i64(v)),
                ) {
                    regs.insert((st.to_string(), num), r.payload);
                }
            }
        }
        let mut out: Vec<((String, i64), JsonValue)> = Vec::new();
        let mut index_pos: HashMap<(String, i64), usize> = HashMap::new();
        let Some(sites) = self
            .data("rlo", "footfall")
            .and_then(|d| d.get("sites"))
            .and_then(|v| v.as_array())
        else {
            return out;
        };
        for row in sites {
            let Some(addr) = row_address(row) else {
                continue;
            };
            let native = regs.get(&addr).and_then(|&reg_id| {
                let promo = save.get_prop_by_name(reg_id, "promotion")?;
                let d = save.deref(promo);
                if d.tag != TAG_OBJ {
                    return None;
                }
                let tv = save.get_prop_by_name(d.payload, "total")?;
                if matches!(tv.tag, TAG_I32 | TAG_I64 | TAG_F32 | TAG_F64) {
                    save.value_as_f64(tv)
                } else {
                    None
                }
            });
            let captured_fields = [
                "ownPromotion",
                "writtenPromotion",
                "registrationPromotionAtCapture",
                "issuePercent",
                "ambientPercent",
                "interiorPercent",
                "baseMultiplier",
            ];
            let all_present = captured_fields
                .iter()
                .all(|k| row.get(k).is_some_and(|v| !v.is_null()));
            let reg_promo = row
                .get("registrationPromotionAtCapture")
                .and_then(|v| v.as_f64());
            let ready = row.get("status").and_then(|v| v.as_str()) == Some("ready")
                && all_present
                && native.is_some()
                && native == reg_promo;
            let val = if ready {
                row.clone()
            } else {
                let mut m = row.as_object().cloned().unwrap_or_default();
                m.insert(
                    "status".to_string(),
                    JsonValue::String("unavailable".to_string()),
                );
                JsonValue::Object(m)
            };
            if let Some(&pos) = index_pos.get(&addr) {
                out[pos] = (addr, val);
            } else {
                index_pos.insert(addr.clone(), out.len());
                out.push((addr, val));
            }
        }
        out
    }

    pub fn planner(&self, save: &Save) -> Option<JsonValue> {
        if self.reports.is_empty() {
            return None;
        }
        let rlo_needed = [
            "prices",
            "utilities",
            "company",
            "requirements",
            "footfall",
            "interiors",
            "closures",
            "education",
        ];
        let hart_needed = [
            "runtime",
            "rent",
            "runningCosts",
            "factoryPurchases",
            "retailDemand",
        ];
        let mut payload = Map::new();
        payload.insert("version".to_string(), JsonValue::Number(Number::from(1)));
        let day = save
            .root_prop("Day")
            .and_then(|v| save.value_as_i64(v))
            .unwrap_or(0);
        payload.insert("day".to_string(), JsonValue::Number(Number::from(day)));

        for (provider, value) in &self.reports {
            let needed: &[&str] = if provider == "rlo" {
                &rlo_needed
            } else if provider == "hart" {
                &hart_needed
            } else {
                &[]
            };
            let mut p_mods = Map::new();
            if let Some(mods) = value.get("modules").and_then(|m| m.as_object()) {
                for (name, mval) in mods {
                    if needed.contains(&name.as_str()) {
                        p_mods.insert(name.clone(), mval.clone());
                    }
                }
            }
            let mut p_out = Map::new();
            p_out.insert(
                "status".to_string(),
                value.get("status").cloned().unwrap_or(JsonValue::Null),
            );
            p_out.insert(
                "source".to_string(),
                value.get("source").cloned().unwrap_or(JsonValue::Null),
            );
            p_out.insert("modules".to_string(), JsonValue::Object(p_mods));
            payload.insert(provider.clone(), JsonValue::Object(p_out));
        }

        if let Some(ff_data) = self.data("rlo", "footfall")
            && let Some(rlo_mods) = payload
                .get_mut("rlo")
                .and_then(|r| r.get_mut("modules"))
                .and_then(|m| m.as_object_mut())
        {
            let mut ff_obj = ff_data.as_object().cloned().unwrap_or_default();
            let paired_sites: Vec<JsonValue> = self
                .footfall(save)
                .into_iter()
                .map(|(_, v)| v)
                .collect();
            ff_obj.insert("sites".to_string(), JsonValue::Array(paired_sites));
            let mut ff_mod = Map::new();
            ff_mod.insert("status".to_string(), JsonValue::String("ready".to_string()));
            ff_mod.insert("data".to_string(), JsonValue::Object(ff_obj));
            rlo_mods.insert("footfall".to_string(), JsonValue::Object(ff_mod));
        }

        if let Some(prices_mod) = payload
            .get_mut("rlo")
            .and_then(|r| r.get_mut("modules"))
            .and_then(|m| m.get_mut("prices"))
            .and_then(|p| p.as_object_mut())
            && prices_mod.get("status").and_then(|s| s.as_str()) == Some("ready")
            && let Some(pdata) = prices_mod.get_mut("data").and_then(|d| d.as_object_mut())
        {
            pdata.remove("items");
        }

        Some(JsonValue::Object(payload))
    }

    pub fn catalogue(&self, save: &Save) -> Option<BTreeMap<String, (f64, f64)>> {
        if let Some(rows) = facts::native_economy(save.facts.as_ref(), "itemPrices") {
            let mut out = BTreeMap::new();
            for row in rows {
                if let (Some(id), Ok(p), Ok(w)) = (
                    row.get("itemId").and_then(|v| v.as_str()),
                    facts::catalogue_amount(row.get("defaultMarketAmount").unwrap_or(&JsonValue::Null)),
                    facts::catalogue_amount(row.get("wholesaleAmount").unwrap_or(&JsonValue::Null)),
                ) {
                    out.insert(id.to_string(), (p, w));
                }
            }
            return Some(out);
        }
        let prices = self.data("rlo", "prices")?;
        let items = prices.get("items")?.as_array()?;
        let mut out = BTreeMap::new();
        for row in items {
            if let (Some(id), Ok(p), Ok(w)) = (
                row.get("itemId").and_then(|v| v.as_str()),
                facts::catalogue_amount(row.get("defaultMarketAmount").unwrap_or(&JsonValue::Null)),
                facts::catalogue_amount(row.get("effectiveAmount").unwrap_or(&JsonValue::Null)),
            ) {
                out.insert(id.to_string(), (p, w));
            }
        }
        Some(out)
    }

    pub fn price_unavailable(&self, save: &Save, identifiers: &[String]) -> Vec<String> {
        let has_native = save
            .facts
            .as_ref()
            .and_then(|f| f.as_object())
            .is_some_and(|o| o.contains_key("nativeEconomy"));
        if !has_native && self.report("rlo").is_none() {
            return Vec::new();
        }
        if !has_native && self.module_status("rlo", "prices") == "disabled" {
            return Vec::new();
        }
        let current = self.catalogue(save);
        let mut missing: BTreeSet<String> = BTreeSet::new();
        for id in identifiers {
            if current.as_ref().is_none_or(|c| !c.contains_key(id)) {
                missing.insert(id.clone());
            }
        }
        missing.into_iter().collect()
    }

    pub fn tables(
        &self,
        save: &Save,
        rules: &JsonValue,
        prices: &JsonValue,
    ) -> (JsonValue, JsonValue) {
        let Some(current) = self.catalogue(save) else {
            return (rules.clone(), prices.clone());
        };
        let mut new_rules = rules.as_object().cloned().unwrap_or_default();
        let mut products = Map::new();
        if let Some(prods) = rules.get("products").and_then(|v| v.as_object()) {
            for (k, row) in prods {
                let mut m = row.as_object().cloned().unwrap_or_default();
                if let Some(&(p, w)) = current.get(k) {
                    if let Some(pn) = Number::from_f64(p) {
                        m.insert("p".to_string(), JsonValue::Number(pn));
                    }
                    if let Some(wn) = Number::from_f64(w) {
                        m.insert("w".to_string(), JsonValue::Number(wn));
                    }
                }
                products.insert(k.clone(), JsonValue::Object(m));
            }
        }
        new_rules.insert("products".to_string(), JsonValue::Object(products));

        let mut new_prices = prices.as_object().cloned().unwrap_or_default();
        let mut items = Map::new();
        if let Some(its) = prices.get("items").and_then(|v| v.as_object()) {
            for (k, row) in its {
                let mut m = row.as_object().cloned().unwrap_or_default();
                if let Some(&(p, _)) = current.get(k)
                    && let Some(pn) = Number::from_f64(p)
                {
                    m.insert("p".to_string(), JsonValue::Number(pn));
                }
                items.insert(k.clone(), JsonValue::Object(m));
            }
        }
        new_prices.insert("items".to_string(), JsonValue::Object(items));
        (JsonValue::Object(new_rules), JsonValue::Object(new_prices))
    }

    pub fn hourly(&self, employee_id: &str, native_hourly: f64) -> (f64, bool) {
        if self.report("rlo").is_none() {
            return (native_hourly, true);
        }
        if self.module_status("rlo", "employment") == "disabled" {
            let p_status = self.module_status("rlo", "prices");
            if p_status == "disabled" {
                return (native_hourly, true);
            }
            let values = self.data("rlo", "prices");
            let no_adj = values.is_some_and(|v| {
                let level = v.get("levelThousandths").and_then(json_strict_int);
                let cost = v.get("costFactorThousandths").and_then(json_strict_int);
                let quiet = v.get("adjustmentQuiet").and_then(json_strict_int);
                match (level, cost, quiet) {
                    (Some(1000), Some(c), Some(q)) => c == 1000 || (c - 1000).abs() < q,
                    _ => false,
                }
            });
            return (native_hourly, no_adj);
        }
        if let Some(emp_rows) = self.data("rlo", "employment").and_then(|v| v.as_array()) {
            for row in emp_rows {
                if row.get("employeeId").and_then(|v| v.as_str()) == Some(employee_id)
                    && let Some(cents) = row.get("ordinaryHourlyCents").and_then(json_strict_int)
                {
                    return ((cents as f64) / 100.0, true);
                }
            }
        }
        (native_hourly, false)
    }

    pub fn candidate_hourly(&self, native_hourly: f64) -> (f64, bool) {
        if !native_hourly.is_finite() {
            return (native_hourly, false);
        }
        if self.report("rlo").is_none() {
            return (native_hourly, true);
        }
        let factor = if let Some(company) = self.data("rlo", "company") {
            match company
                .get("newHireWageFactorThousandths")
                .and_then(json_strict_int)
            {
                Some(f) => f,
                None => return (native_hourly, false),
            }
        } else if self.module_status("rlo", "company") == "disabled" {
            if let Some(prices) = self.data("rlo", "prices") {
                match prices.get("levelThousandths").and_then(json_strict_int) {
                    Some(f) => f,
                    None => return (native_hourly, false),
                }
            } else if self.module_status("rlo", "prices") == "disabled" {
                return (native_hourly, true);
            } else {
                return (native_hourly, false);
            }
        } else {
            return (native_hourly, false);
        };
        let n32 = native_hourly as f32;
        if !n32.is_finite() {
            return (native_hourly, false);
        }
        let prod32 = ((n32 as f64) * 100.0) as f32;
        if !prod32.is_finite() {
            return (native_hourly, false);
        }
        let cents = (prod32 as f64).round_ties_even() as i128;
        let scaled = cents * (factor as i128);
        let sign = if scaled < 0 { -1i128 } else { 1i128 };
        let rounded = ((scaled.abs() + 500) / 1000) * sign;
        let clamped = rounded.clamp(-1_073_741_824, 1_073_741_823);
        ((clamped as f64) / 100.0, true)
    }

    pub fn closures(&self, addr: (&str, i64)) -> Option<Vec<JsonValue>> {
        let value = self.data("rlo", "closures")?;
        let rows = value.get("rows")?.as_array()?;
        let mut out = Vec::new();
        for row in rows {
            if let Some((st, num)) = row_address(row)
                && st == addr.0
                && num == addr.1
            {
                out.push(row.clone());
            }
        }
        Some(out)
    }

    pub fn staffing_issues(
        &self,
        addr: (&str, i64),
        opening: Option<&[Vec<[i64; 2]>]>,
    ) -> Vec<String> {
        if self.report("rlo").is_none() {
            return Vec::new();
        }
        let mut reasons: Vec<String> = Vec::new();
        let ownership = self
            .data("rlo", "ownership")
            .and_then(|d| d.get("targets"))
            .and_then(|v| v.as_array())
            .and_then(|arr| {
                arr.iter()
                    .rev()
                    .find(|row| row_address(row).is_some_and(|(s, n)| s == addr.0 && n == addr.1))
            });
        if let Some(own) = ownership {
            if let Some(dec) = own.get("operations").and_then(|o| o.get("schedule"))
                && dec.get("decision").and_then(|v| v.as_str()) != Some("allowed")
            {
                let dec_reasons = dec.get("reasons").and_then(|v| v.as_array());
                if let Some(arr) = dec_reasons.filter(|a| !a.is_empty()) {
                    for r in arr {
                        if let Some(s) = r.as_str() {
                            reasons.push(s.to_string());
                        }
                    }
                } else {
                    reasons.push("ownership-unknown".to_string());
                }
            }
        } else {
            let managers_disabled = self
                .data("rlo", "features")
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter()
                        .rev()
                        .find(|r| r.get("id").and_then(|v| v.as_str()) == Some("managers"))
                })
                .and_then(|r| r.get("enabled"))
                == Some(&JsonValue::Bool(false));
            if !managers_disabled {
                reasons.push("ownership-unknown".to_string());
            }
        }

        let held = self.closures(addr);
        if held.as_ref().is_some_and(|v| !v.is_empty()) {
            reasons.push("active-mod-closure".to_string());
        } else if held.is_none() && self.module_status("rlo", "closures") != "disabled" {
            reasons.push("closure-observations-unavailable".to_string());
        }

        if let Some(opening_days) = opening {
            if let Some(requirements) = self.data("rlo", "requirements") {
                let state = self
                    .data("rlo", "company")
                    .and_then(|c| c.get("partStates"))
                    .and_then(|p| p.get("licences"))
                    .and_then(|s| s.as_str());
                if state == Some("disabled") {
                    return dedup_order(reasons);
                }
                if state != Some("ready") {
                    reasons.push("company-licences-unavailable".to_string());
                    return dedup_order(reasons);
                }
                if let Some(late) = requirements.get("lateOpeningHours") {
                    let before = late.get("before").and_then(json_strict_int).unwrap_or(0);
                    let after = late.get("after").and_then(json_strict_int).unwrap_or(24);
                    let permit_kind = late.get("permitKind").and_then(json_strict_int);
                    let is_late = opening_days.iter().any(|slots| {
                        slots
                            .iter()
                            .any(|&[start, end]| end > start && (start < before || end > after))
                    });
                    if is_late {
                        let site = self
                            .data("rlo", "company")
                            .and_then(|c| c.get("sites"))
                            .and_then(|v| v.as_array())
                            .and_then(|arr| {
                                arr.iter().rev().find(|row| {
                                    row_address(row)
                                        .is_some_and(|(s, n)| s == addr.0 && n == addr.1)
                                })
                            });
                        let valid = site
                            .and_then(|s| s.get("licences"))
                            .and_then(|l| l.as_array())
                            .is_some_and(|lics| {
                                lics.iter().any(|p| {
                                    p.get("kind").and_then(json_strict_int) == permit_kind
                                        && p.get("valid") == Some(&JsonValue::Bool(true))
                                })
                            });
                        if !valid {
                            reasons.push("late-opening-permit-missing".to_string());
                        }
                    }
                }
            } else if self.module_status("rlo", "requirements") != "disabled" {
                reasons.push("opening-requirements-unknown".to_string());
            }
        }
        dedup_order(reasons)
    }

    pub fn deduction(&self, label: &str) -> Option<String> {
        let rows = self.data("rlo", "outsideStatements")?;
        let mut labels: HashMap<&str, &str> = HashMap::new();
        if let Some(rec) = rows
            .get("recurringDeductionLabels")
            .and_then(|v| v.as_array())
        {
            for r in rec {
                if let (Some(l), Some(k)) = (
                    r.get("label").and_then(|v| v.as_str()),
                    r.get("kind").and_then(|v| v.as_str()),
                ) {
                    labels.insert(l, k);
                }
            }
        }
        if let Some(unc) = rows
            .get("unclassifiedDeductionLabels")
            .and_then(|v| v.as_array())
        {
            for l in unc {
                if let Some(s) = l.as_str() {
                    labels.insert(s, "unknown");
                }
            }
        }
        labels.get(label).map(|s| (*s).to_string())
    }

    pub fn outside(&self, addr: Option<(&str, i64)>) -> Option<JsonValue> {
        let value = self.data("rlo", "outsideStatements")?;
        let all_rows = value.get("rows")?.as_array()?;
        let rows_out: Vec<JsonValue> = match addr {
            None => all_rows.clone(),
            Some((st, num)) => all_rows
                .iter()
                .filter(|r| {
                    r.get("scope").and_then(|v| v.as_str()) == Some("place")
                        && row_address(r).is_some_and(|(s, n)| s == st && n == num)
                })
                .cloned()
                .collect(),
        };
        let mut out = Map::new();
        out.insert(
            "coverage".to_string(),
            value.get("coverage").cloned().unwrap_or(JsonValue::Null),
        );
        out.insert(
            "knownOmittedCategories".to_string(),
            value
                .get("knownOmittedCategories")
                .cloned()
                .unwrap_or_else(|| JsonValue::Array(Vec::new())),
        );
        out.insert("rows".to_string(), JsonValue::Array(rows_out));
        out.insert(
            "statementAdjustment".to_string(),
            JsonValue::String("none".to_string()),
        );
        out.insert("balancesAreSeparate".to_string(), JsonValue::Bool(true));
        Some(JsonValue::Object(out))
    }

    pub fn promotion(&self, save: &Save, addr: (&str, i64), own: i64) -> Option<i64> {
        let paired = self.footfall(save);
        let current = paired
            .iter()
            .find(|((s, n), _)| s == addr.0 && *n == addr.1)
            .map(|(_, v)| v)?;
        let values = self.data("rlo", "footfall")?;
        promotion_with_row(current, values, own)
    }

    pub fn city_amount(&self, amount: f64, revenue: bool) -> Option<f64> {
        let Some(values) = self.data("rlo", "prices") else {
            return if self.module_status("rlo", "prices") == "disabled" {
                Some(amount)
            } else {
                None
            };
        };
        let key = if revenue {
            "takingsFactorThousandths"
        } else {
            "costFactorThousandths"
        };
        let factor = values.get(key).and_then(json_strict_int)?;
        let quiet = values.get("adjustmentQuiet").and_then(json_strict_int)?;
        let native = f32_round(amount);
        if native <= 0.0 || (factor - 1000).abs() < quiet {
            return Some(native);
        }
        let change = native * ((factor - 1000) as f64) / 1000.0;
        let sign = if change < 0.0 { -1.0 } else { 1.0 };
        let rounded = ((change.abs() + 0.5).floor() * sign) as i64;
        let clamped = rounded.clamp(-1_073_741_824, 1_073_741_823);
        Some(native + (clamped as f64))
    }
}

#[inline]
fn f32_round(x: f64) -> f64 {
    (x as f32) as f64
}

pub fn promotion_with_row(current: &JsonValue, values: &JsonValue, own: i64) -> Option<i64> {
    if current.get("status").and_then(|v| v.as_str()) != Some("ready") {
        return None;
    }
    let issue = current.get("issuePercent").and_then(json_strict_int)?;
    let ambient = current.get("ambientPercent").and_then(json_strict_int)?;
    let interior = current.get("interiorPercent").and_then(json_strict_int)?;
    if issue == 0 && ambient == 0 && interior == 0 {
        return Some(own);
    }
    let terms = values.get("terms")?;
    let coeff_str = terms.get("promotionCoefficient").and_then(|v| v.as_str())?;
    let base_str = current.get("baseMultiplier").and_then(|v| v.as_str())?;
    let coefficient = f32_round(coeff_str.parse::<f64>().ok()?);
    let base = f32_round(base_str.parse::<f64>().ok()?);
    if coefficient <= 0.0 {
        return None;
    }
    let issue_min = terms.get("issueMin").and_then(json_strict_int)?;
    let issue_max = terms.get("issueMax").and_then(json_strict_int)?;
    let ambient_min = terms.get("ambientMin").and_then(json_strict_int)?;
    let ambient_max = terms.get("ambientMax").and_then(json_strict_int)?;
    let interior_min = terms.get("interiorMin").and_then(json_strict_int)?;
    let interior_max = terms.get("interiorMax").and_then(json_strict_int)?;
    let promo_min = terms.get("promotionMin").and_then(json_strict_int)?;
    let promo_max = terms.get("promotionMax").and_then(json_strict_int)?;

    let delta = issue.clamp(issue_min, issue_max)
        + ambient.clamp(ambient_min, ambient_max)
        + interior.clamp(interior_min, interior_max);
    let multiplier = f32_round(base + f32_round(f32_round(coefficient * (own as f64)) / 100.0));
    let wanted = f32_round(multiplier * f32_round(1.0 + f32_round((delta as f64) / 100.0)));
    let value = f32_round(f32_round(f32_round(wanted - base) / coefficient) * 100.0);
    let rounded = f32_round(value + 0.5) as i64;
    Some(rounded.clamp(promo_min, promo_max))
}

fn row_address(row: &JsonValue) -> Option<(String, i64)> {
    let addr = row.get("address")?.as_object()?;
    let st = addr.get("street")?.as_str()?.to_string();
    let num = addr.get("number").and_then(json_strict_int)?;
    Some((st, num))
}

fn dedup_order(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}
