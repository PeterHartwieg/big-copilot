use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Number, Value as JsonValue};

use crate::companion::{json_strict_int, mod_data};
use crate::economy;
use crate::facts;
use crate::hart;
use crate::rlo;
use crate::save::arena::{Save, TAG_I32, TAG_I64, TAG_OBJ};
use crate::street_food;

pub const ECONOMY_KEY: &str = "OcupancyCosts.State";
pub const SEASONS_KEY: &str = "AlcwareSeasons.calendar.v1";
pub const RETAIL_KEY: &str = "RetailCapacityUpgrades.renovations.v2";
pub const VANILLA_RIVALS: usize = 19;
pub const SETTLEMENT_SLACK: i64 = 2;
pub const ECONOMY_RENT_FACTOR: i64 = 5;
pub const EE_DEPOSIT_DAYS: i64 = 15;
pub const EE_DEFAULT_RENT: f64 = 0.3;
pub const EE_DEFAULT_UTILITY: i64 = 1;
pub const SEASONS_MOD_VERSION: &str = "0.4.1";
pub const SEASONS: [&str; 4] = ["spring", "summer", "autumn", "winter"];
pub const ECONOMY_MODEL: &str = "economy-capabilities-v1";
pub const ECONOMY_CAPABILITIES: [&str; 4] = [
    "storeProfit",
    "officeProfit",
    "factoryRunning",
    "factoryOpening",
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

fn is_ee_setup(kind: &str) -> bool {
    matches!(
        kind,
        "oc:tx_internet_installation" | "oc:tx_software_setup" | "oc:tx_datacenter_setup"
    )
}

fn ee_plan_tier(provider: &str, plan: &str) -> i64 {
    match (provider, plan) {
        ("multisoft", "essentials") => 1,
        ("multisoft", "business") => 2,
        ("multisoft", "enterprise") => 3,
        ("voogle", "starter") => 1,
        ("voogle", "teams") => 2,
        ("voogle", "complete") => 3,
        ("natodesk", "essential") => 1,
        ("natodesk", "custom" | "ultimate") => 3,
        ("sanvas", "creator") => 1,
        ("sanvas", "studio") => 2,
        ("sanvas", "pro") => 3,
        ("byteforge", "core") => 1,
        ("byteforge", "studio") => 2,
        ("byteforge", "forge") => 3,
        ("lexi", "case") => 1,
        ("lexi", "practice") => 2,
        ("lexi", "counsel") => 3,
        ("neuraworks", "assist") => 1,
        ("neuraworks", "accelerate") => 2,
        ("neuraworks", "apex") => 3,
        _ => 0,
    }
}

fn parse_ee_address(key: &str) -> Option<(String, i64)> {
    let lower = key.to_ascii_lowercase();
    if !lower.starts_with("ba:street_") {
        return None;
    }
    let bytes = key.as_bytes();
    let mut i = "ba:street_".len();
    let st_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == st_start {
        return None;
    }
    let street = key[..i].to_string();
    let sep_start = i;
    let rest = &key[i..];
    let mut sep_bytes = 0usize;
    for ch in rest.chars() {
        if ch.is_whitespace() || matches!(ch, '_' | '#' | ',' | ':' | ';' | '-') {
            sep_bytes += ch.len_utf8();
        } else {
            break;
        }
    }
    if sep_bytes == 0 {
        return None;
    }
    i = sep_start + sep_bytes;
    let num_str = &key[i..];
    if num_str.is_empty() || !num_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num: i64 = num_str.parse().ok()?;
    Some((street, num))
}

pub type EeSetupMap = HashMap<(String, i64), Vec<(i64, f64, bool)>>;

#[derive(Clone, Debug)]
pub struct EeRecords {
    pub locations: HashMap<(String, i64), JsonValue>,
    pub contracts: HashMap<(String, i64), HashMap<String, String>>,
    pub charges: HashMap<((String, i64), i64), HashMap<String, f64>>,
    pub setup: EeSetupMap,
}

pub fn ee_records(save: &Save) -> Option<EeRecords> {
    let detected = detect(save);
    detected.get("economyExpansion")?;
    let md = mod_data(save);
    let raw = md.get(ECONOMY_KEY).and_then(|&v| save.value_as_str(v))?;
    let state: JsonValue = serde_json::from_str(raw).ok()?;
    let mut locations: HashMap<(String, i64), JsonValue> = HashMap::new();
    if let Some(arr) = state.get("Locations").and_then(|v| v.as_array()) {
        for r in arr {
            if r.is_object()
                && let Some(addr) = r
                    .get("AddressKey")
                    .and_then(|v| v.as_str())
                    .and_then(parse_ee_address)
            {
                locations.insert(addr, r.clone());
            }
        }
    }
    let mut contracts: HashMap<(String, i64), HashMap<String, String>> = HashMap::new();
    if let Some(arr) = state.get("SoftwareContracts").and_then(|v| v.as_array()) {
        for r in arr {
            if let Some(robj) = r.as_object()
                && let (Some(addr), Some(prov), Some(plan)) = (
                    robj.get("AddressKey")
                        .and_then(|v| v.as_str())
                        .and_then(parse_ee_address),
                    robj.get("ProviderId").and_then(|v| v.as_str()),
                    robj.get("ActivePlanId").and_then(|v| v.as_str()),
                )
            {
                contracts
                    .entry(addr)
                    .or_default()
                    .insert(prov.to_lowercase(), plan.to_lowercase());
            }
        }
    }
    let mut charges: HashMap<((String, i64), i64), HashMap<String, f64>> = HashMap::new();
    let mut raw_setup: EeSetupMap = HashMap::new();
    if let Some(txs) = save.root_prop("Transactions") {
        for tx in save.items(txs) {
            if tx.tag != TAG_OBJ {
                continue;
            }
            let Some(addr) = save
                .get_prop_by_name(tx.payload, "address")
                .and_then(|v| save.address(v))
            else {
                continue;
            };
            let day = save
                .get_prop_by_name(tx.payload, "timestamp")
                .map(|v| save.deref(v))
                .filter(|v| v.tag == TAG_OBJ)
                .and_then(|v| save.get_prop_by_name(v.payload, "Day"))
                .filter(|v| matches!(v.tag, TAG_I32 | TAG_I64))
                .and_then(|v| save.value_as_i64(v));
            let Some(day) = day else {
                continue;
            };
            let amount = save
                .get_prop_by_name(tx.payload, "amount")
                .and_then(|v| save.value_as_f64(v));
            let Some(amount) = amount else {
                continue;
            };
            if !amount.is_finite() || amount >= 0.0 {
                continue;
            }
            let mut tx_data: HashMap<String, String> = HashMap::new();
            if let Some(td) = save.get_prop_by_name(tx.payload, "transactionData") {
                for r in save.items(td) {
                    if r.tag == TAG_OBJ
                        && let Some(k) = save
                            .get_prop_by_name(r.payload, "$k")
                            .and_then(|v| save.value_as_str(v))
                        && let Some(v) = save
                            .get_prop_by_name(r.payload, "$v")
                            .map(|v| save.deref(v))
                            .and_then(|v| save.value_as_str(v))
                    {
                        tx_data.insert(k.to_string(), v.to_string());
                    }
                }
            }
            let kind = save
                .get_prop_by_name(tx.payload, "transactionType")
                .and_then(|v| save.value_as_str(v))
                .unwrap_or("");
            if is_ee_setup(kind) {
                raw_setup.entry(addr).or_default().push((
                    day,
                    -amount,
                    kind == "oc:tx_internet_installation",
                ));
            } else if let Some(comp) = tx_data.get("occupancyComponent")
                && EE_COMPONENTS.contains(&comp.as_str())
            {
                *charges
                    .entry((addr, day))
                    .or_default()
                    .entry(comp.clone())
                    .or_insert(0.0) += -amount;
            }
        }
    }
    let mut setup: EeSetupMap = HashMap::new();
    for (addr, rows) in raw_setup {
        let resolved: Vec<(i64, f64, bool)> = rows
            .into_iter()
            .map(|(day, amt, ded)| {
                let has_charge = charges
                    .get(&(addr.clone(), day))
                    .is_some_and(|c| !c.is_empty());
                (day, amt, ded && has_charge)
            })
            .collect();
        setup.insert(addr, resolved);
    }
    Some(EeRecords {
        locations,
        contracts,
        charges,
        setup,
    })
}

pub fn ee_technology(slug: &str) -> Option<(String, i64)> {
    let lower = slug.to_ascii_lowercase();
    let rest = lower.strip_prefix("oc:jobdemand_technology_")?;
    let (kind, tier_str) = rest.rsplit_once("_t")?;
    if !matches!(kind, "internet" | "workspace" | "software") {
        return None;
    }
    if tier_str.len() == 1 && matches!(tier_str.as_bytes()[0], b'1'..=b'3') {
        let tier = (tier_str.as_bytes()[0] - b'0') as i64;
        Some((kind.to_string(), tier))
    } else {
        None
    }
}

pub fn ee_office(save: &Save, addr: (&str, i64), business_type: &str) -> Option<JsonValue> {
    let records = ee_records(save)?;
    let key = (addr.0.to_string(), addr.1);
    let location = records.locations.get(&key)?;
    let plans = records.contracts.get(&key);
    let tier = |provider: &str| -> i64 {
        plans
            .and_then(|p| p.get(provider))
            .map(|plan| ee_plan_tier(provider, plan))
            .unwrap_or(0)
    };
    let identity = business_type.to_lowercase();
    let providers: &[&str] = if identity.contains("lawfirm") {
        &["lexi"]
    } else if identity.contains("webdevelopment") {
        &["byteforge"]
    } else if identity.contains("eventplanning") || identity.contains("marketing") {
        &["sanvas"]
    } else if identity.contains("architecture")
        || identity.contains("architect")
        || identity.contains("interiordesign")
    {
        &["natodesk"]
    } else if identity.contains("graphicdesigner") || identity.contains("graphicdesign") {
        &["natodesk", "sanvas"]
    } else {
        &[]
    };
    let internet_raw = location
        .get("InternetPlan")
        .and_then(|v| v.as_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| "none".to_string());
    let internet = match internet_raw.as_str() {
        "business" | "basic" => 1i64,
        "fast" => 2,
        "fiber" => 3,
        _ => 0,
    };
    let workspace = tier("multisoft").max(tier("voogle"));
    let software = providers.iter().map(|&p| tier(p)).max().unwrap_or(0);
    let cloud = plans
        .and_then(|p| p.get("cloudharbor"))
        .cloned()
        .unwrap_or_default();
    let forced_closed = location.get("ConnectivityForcedClosed") == Some(&JsonValue::Bool(true));

    let mut out = Map::new();
    out.insert(
        "internet".to_string(),
        JsonValue::Number(Number::from(internet)),
    );
    out.insert(
        "workspace".to_string(),
        JsonValue::Number(Number::from(workspace)),
    );
    out.insert(
        "software".to_string(),
        JsonValue::Number(Number::from(software)),
    );
    out.insert(
        "required".to_string(),
        JsonValue::Bool(!providers.is_empty()),
    );
    out.insert("cloud".to_string(), JsonValue::String(cloud));
    out.insert("forcedClosed".to_string(), JsonValue::Bool(forced_closed));
    Some(JsonValue::Object(out))
}

pub fn ee_office_capacity(
    save: &Save,
    addr: (&str, i64),
    business_type: &str,
    capacity: i64,
) -> i64 {
    let Some(office) = ee_office(save, addr, business_type) else {
        return capacity;
    };
    let forced = office.get("forcedClosed") == Some(&JsonValue::Bool(true));
    let internet = office
        .get("internet")
        .and_then(json_strict_int)
        .unwrap_or(0);
    if forced || internet == 0 {
        return 0;
    }
    let required = office.get("required") == Some(&JsonValue::Bool(true));
    let sw = office
        .get("software")
        .and_then(json_strict_int)
        .unwrap_or(0);
    let ws = office
        .get("workspace")
        .and_then(json_strict_int)
        .unwrap_or(0);
    let cloud = office.get("cloud").and_then(|v| v.as_str()).unwrap_or("");
    let software_ok = !required || sw > 0;
    let factor = (1.0_f64
        - if cloud.is_empty() { 0.5 } else { 0.0 }
        - if ws == 0 { 0.15 } else { 0.0 }
        - if !software_ok { 0.1 } else { 0.0 })
    .max(0.25);
    let mut result = if capacity != 0 {
        (((capacity as f64) * factor + 0.5).floor() as i64).max(1)
    } else {
        0
    };
    if !cloud.is_empty() && ws != 0 && software_ok {
        let points = if sw == 2 {
            5.0
        } else if sw >= 3 {
            10.0
        } else {
            0.0
        };
        let scale = if capacity >= 50 {
            1.0
        } else if capacity >= 8 {
            0.2857
        } else if capacity >= 4 {
            0.2142
        } else {
            0.0
        };
        let cloud_mult: f64 = match cloud {
            "dedicated" => 0.8,
            "resilient" => 1.4,
            _ => 0.0,
        };
        result += (cloud_mult * points * scale + 0.5_f64).floor() as i64;
    }
    result
}

pub fn ee_multiplier(row: &JsonValue) -> f64 {
    let t = row.get("t").and_then(|v| v.as_str()).unwrap_or("");
    let h = row.get("h").and_then(|v| v.as_str()).unwrap_or("");
    let base = match t {
        "retail" => 59.85,
        "office" => 22.4,
        "warehouse" => 39.7,
        "residential" => 25.3,
        "cinema" => 14.5,
        "theater" => 15.5,
        _ => 25.3,
    };
    let dist = match (h, t) {
        ("garmentdistrict", "residential") => 0.555556,
        ("garmentdistrict", "retail") => 0.588235,
        ("garmentdistrict", "office") => 1.428571,
        ("murrayhill", "residential") => 0.833333,
        ("murrayhill", "retail") => 0.5,
        ("murrayhill", "office") => 2.0,
        ("lowermanhattan", "retail") => 0.833333,
        ("lowermanhattan", "office") => 2.0,
        ("midtown", "residential") => 0.769231,
        ("midtown", "retail") => 0.285714,
        ("hellskitchen", "residential") => 0.392157,
        ("hellskitchen", "retail") => 0.769231,
        ("industrycity" | "industrialdistrict", "residential") => 0.382353,
        ("industrycity" | "industrialdistrict", "retail") => 0.666667,
        _ => 1.0,
    };
    base * dist
}

pub fn ee_rent(
    vanilla: Option<f64>,
    row: &JsonValue,
    inputs: &JsonValue,
    owned: bool,
) -> Option<f64> {
    if owned {
        return Some(0.0);
    }
    let vanilla = vanilla?;
    let rent = inputs.get("rent")?;
    if rent.get("rebalance") != Some(&JsonValue::Bool(true)) {
        return Some(vanilla);
    }
    let factor = rent.get("factor").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let val = ((vanilla * ee_multiplier(row) * factor).max(1.0) + 0.5).floor();
    Some(val)
}

pub fn ee_inputs<F>(
    save: &Save,
    table: &BTreeMap<(String, i64), JsonValue>,
    vanilla_rent: F,
) -> Option<JsonValue>
where
    F: Fn(&JsonValue) -> Option<f64>,
{
    detect(save).get("economyExpansion")?;
    let mut owned: HashSet<(String, i64)> = HashSet::new();
    if let Some(re_val) = save.root_prop("realEstate") {
        for x in save.items(re_val) {
            if x.tag == TAG_OBJ
                && let Some(addr) = save
                    .get_prop_by_name(x.payload, "address")
                    .and_then(|v| save.address(v))
            {
                owned.insert(addr);
            }
        }
    }
    let data = mod_data(save);
    let renovated: HashSet<(String, i64)> = if let Some(&v) = data.get(RETAIL_KEY) {
        match save.value_as_str(v).map(facts::alcware) {
            Some(Ok(rows)) => rows.into_iter().map(|r| (r.0, r.1 as i64)).collect(),
            _ => table.keys().cloned().collect(),
        }
    } else {
        HashSet::new()
    };

    let mut regs: HashMap<(String, i64), u32> = HashMap::new();
    if let Some(bregs) = save.root_prop("BuildingRegistrations") {
        for r in save.items(bregs) {
            if r.tag == TAG_OBJ
                && let (Some(st), Some(num)) = (
                    save.get_prop_by_name(r.payload, "StreetName")
                        .and_then(|v| save.value_as_str(v)),
                    save.get_prop_by_name(r.payload, "StreetNumber")
                        .and_then(|v| save.value_as_i64(v)),
                )
            {
                regs.insert((st.to_string(), num), r.payload);
            }
        }
    }

    let mut votes: HashMap<(bool, i64), usize> = HashMap::new();
    let mut lease_keys: Vec<(String, i64)> = Vec::new();
    let mut eligible: HashMap<(String, i64), &JsonValue> = HashMap::new();
    for (addr, &reg_id) in &regs {
        let Some(row) = table.get(addr) else {
            continue;
        };
        let is_res = row.get("t").and_then(|v| v.as_str()) == Some("residential");
        let b_owned = save
            .get_prop_by_name(reg_id, "BuildingOwnedByPlayer")
            .and_then(|v| save.value_as_bool(v))
            .unwrap_or(false);
        let b_rented = save
            .get_prop_by_name(reg_id, "RentedByPlayer")
            .and_then(|v| save.value_as_bool(v))
            .unwrap_or(false);
        if is_res || owned.contains(addr) || b_owned || !b_rented {
            continue;
        }
        eligible.insert(addr.clone(), row);
        let base = vanilla_rent(row);
        let paid = save
            .get_prop_by_name(reg_id, "RentPerDay")
            .and_then(|v| save.value_as_f64(v));
        let is_alc = row.get("factsSource").and_then(|v| v.as_str()) == Some("alcware");
        let (Some(base), Some(paid)) = (base, paid) else {
            continue;
        };
        if renovated.contains(addr) || is_alc || base == 0.0 || paid < 0.0 {
            continue;
        }
        if (paid - base).abs() <= (base * 0.01).max(1.0) {
            *votes.entry((false, 10)).or_insert(0) += 1;
            lease_keys.push(addr.clone());
        } else {
            let scaled = base * ee_multiplier(row);
            let factor_tenths = (paid / scaled * 10.0 + 0.5).floor() as i64;
            let factor = (factor_tenths as f64) / 10.0;
            if (0.0..=2.0).contains(&factor) {
                let estimate = ((scaled * factor).max(1.0) + 0.5).floor();
                if (paid - estimate).abs() > (paid * 0.01).max(1.0) {
                    continue;
                }
                *votes.entry((true, factor_tenths)).or_insert(0) += 1;
                lease_keys.push(addr.clone());
            }
        }
    }
    lease_keys.sort();

    let (win_rebalance, win_factor, support) = if votes.is_empty() {
        (true, EE_DEFAULT_RENT, 0usize)
    } else {
        let mut best: Option<((bool, i64), usize)> = None;
        for (&k, &cnt) in &votes {
            let better = match best {
                None => true,
                Some((bk, bcnt)) => cnt > bcnt || (cnt == bcnt && k < bk),
            };
            if better {
                best = Some((k, cnt));
            }
        }
        let ((reb, f_tenths), cnt) = best.unwrap();
        (reb, (f_tenths as f64) / 10.0, cnt)
    };
    let total_votes: usize = votes.values().sum();

    let mut rent_m = Map::new();
    rent_m.insert("rebalance".to_string(), JsonValue::Bool(win_rebalance));
    rent_m.insert(
        "factor".to_string(),
        Number::from_f64(win_factor)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
    );
    rent_m.insert(
        "source".to_string(),
        JsonValue::String(
            if votes.is_empty() {
                "preference"
            } else {
                "leases"
            }
            .to_string(),
        ),
    );
    rent_m.insert(
        "leases".to_string(),
        JsonValue::Number(Number::from(total_votes as u64)),
    );
    rent_m.insert(
        "support".to_string(),
        JsonValue::Number(Number::from(support as u64)),
    );
    rent_m.insert(
        "leaseKeys".to_string(),
        JsonValue::Array(
            lease_keys
                .into_iter()
                .map(|(st, num)| {
                    JsonValue::Array(vec![
                        JsonValue::String(st),
                        JsonValue::Number(Number::from(num)),
                    ])
                })
                .collect(),
        ),
    );

    let today = save
        .root_prop("Day")
        .and_then(|v| save.value_as_i64(v))
        .unwrap_or(0);
    let mut charges: HashMap<((String, i64), i64), f64> = HashMap::new();
    if let Some(txs) = save.root_prop("Transactions") {
        for tx in save.items(txs) {
            if tx.tag != TAG_OBJ {
                continue;
            }
            let mut comp: Option<String> = None;
            if let Some(td) = save.get_prop_by_name(tx.payload, "transactionData") {
                for p in save.items(td) {
                    if p.tag == TAG_OBJ
                        && save
                            .get_prop_by_name(p.payload, "$k")
                            .and_then(|v| save.value_as_str(v))
                            == Some("occupancyComponent")
                    {
                        comp = save
                            .get_prop_by_name(p.payload, "$v")
                            .map(|v| save.deref(v))
                            .and_then(|v| save.value_as_str(v))
                            .map(str::to_string);
                    }
                }
            }
            if !matches!(comp.as_deref(), Some("electricity" | "water" | "waste")) {
                continue;
            }
            let Some(addr) = save
                .get_prop_by_name(tx.payload, "address")
                .and_then(|v| save.address(v))
            else {
                continue;
            };
            let day = save
                .get_prop_by_name(tx.payload, "timestamp")
                .map(|v| save.deref(v))
                .filter(|v| v.tag == TAG_OBJ)
                .and_then(|v| save.get_prop_by_name(v.payload, "Day"))
                .filter(|v| matches!(v.tag, TAG_I32 | TAG_I64))
                .and_then(|v| save.value_as_i64(v));
            let Some(day) = day else {
                continue;
            };
            if !eligible.contains_key(&addr) || day >= today {
                continue;
            }
            if let Some(amount) = save
                .get_prop_by_name(tx.payload, "amount")
                .and_then(|v| save.value_as_f64(v))
                && amount.is_finite()
                && amount <= 0.0
            {
                *charges.entry((addr, day)).or_insert(0.0) += amount.abs();
            }
        }
    }

    let mut observations = Map::new();
    for kind in ["cinema", "office", "retail", "theater", "warehouse"] {
        let mut day_set: BTreeSet<i64> = BTreeSet::new();
        for (addr, day) in charges.keys() {
            if eligible
                .get(addr)
                .and_then(|r| r.get("t"))
                .and_then(|v| v.as_str())
                == Some(kind)
            {
                day_set.insert(*day);
            }
        }
        let all_days: Vec<i64> = day_set.into_iter().collect();
        let last7: HashSet<i64> = all_days.iter().rev().take(7).copied().collect();
        let mut total_amt = 0.0f64;
        let mut total_area = 0.0f64;
        let mut sites: HashSet<(String, i64)> = HashSet::new();
        for ((addr, day), &amt) in &charges {
            if let Some(row) = eligible.get(addr)
                && row.get("t").and_then(|v| v.as_str()) == Some(kind)
                && last7.contains(day)
                && let Some(m) = row.get("m").and_then(|v| v.as_f64())
                && m != 0.0
            {
                total_amt += amt;
                total_area += m;
                sites.insert(addr.clone());
            }
        }
        if total_area != 0.0 {
            let mut obs = Map::new();
            obs.insert(
                "perM2".to_string(),
                Number::from_f64(total_amt / total_area)
                    .map(JsonValue::Number)
                    .unwrap_or(JsonValue::Null),
            );
            obs.insert(
                "source".to_string(),
                JsonValue::String("charges".to_string()),
            );
            obs.insert(
                "sites".to_string(),
                JsonValue::Number(Number::from(sites.len() as u64)),
            );
            obs.insert(
                "days".to_string(),
                JsonValue::Number(Number::from(last7.len() as u64)),
            );
            observations.insert(kind.to_string(), JsonValue::Object(obs));
        }
    }

    let quotes = serde_json::json!({
        "retail": [[75, 10.18], [225, 8.27], [285, 7.63], [1000, 6.14]],
        "office": [[75, 20.37], [225, 14.41], [285, 12.03], [660, 14.92]],
        "warehouse": [[690, 101.35], [1292, 116.82], [2184, 133.47], [2610, 142.91]],
        "cinema": [[1, 9.68]],
        "theater": [[1, 5.57]]
    });
    let internet = serde_json::json!({
        "business": [120, 8, 12, 2000],
        "fast": [220, 20, 7, 5000],
        "fiber": [380, 45, 4, 20000]
    });
    let cloud = serde_json::json!([183.5, 40, 8.4, 485]);
    let cloud_demand = serde_json::json!({
        "business": {
            "lawfirm": 5, "webdevelopment": 2, "headquarter": 3,
            "graphicdesigner": 1.25, "marketingagency": 1.25,
            "eventplanning": 1.15, "travel": 1.15
        },
        "office": 1,
        "voogle": 0.9
    });
    let software = serde_json::json!({
        "workspace": [97, 18],
        "lawfirm": [1197, 113],
        "webdevelopmentagency": [719, 63],
        "graphicdesigner": [379, 23],
        "eventplanningagency": [379, 23],
        "marketingagency": [379, 23]
    });

    let mut out = Map::new();
    out.insert(
        "source".to_string(),
        JsonValue::String("EE Workshop 2026-10-14, DLL sha256 4b29fe1d3e293d06".to_string()),
    );
    out.insert("rent".to_string(), JsonValue::Object(rent_m));
    out.insert(
        "utilityFactor".to_string(),
        JsonValue::Number(Number::from(EE_DEFAULT_UTILITY)),
    );
    out.insert(
        "utilitySource".to_string(),
        JsonValue::String("preference".to_string()),
    );
    out.insert("utilities".to_string(), JsonValue::Object(observations));
    out.insert("quotes".to_string(), quotes);
    out.insert(
        "depositDays".to_string(),
        JsonValue::Number(Number::from(EE_DEPOSIT_DAYS)),
    );
    out.insert("internet".to_string(), internet);
    out.insert("cloud".to_string(), cloud);
    out.insert("cloudDemand".to_string(), cloud_demand);
    out.insert("software".to_string(), software);
    Some(JsonValue::Object(out))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Calendar {
    pub length: i64,
    pub demand: bool,
    pub anchor_day: i64,
    pub anchor_phase: f64,
}

impl Calendar {
    pub fn to_json(&self) -> JsonValue {
        let mut m = Map::new();
        m.insert(
            "length".to_string(),
            JsonValue::Number(Number::from(self.length)),
        );
        m.insert("demand".to_string(), JsonValue::Bool(self.demand));
        m.insert(
            "anchorDay".to_string(),
            JsonValue::Number(Number::from(self.anchor_day)),
        );
        m.insert(
            "anchorPhase".to_string(),
            Number::from_f64(self.anchor_phase)
                .map(JsonValue::Number)
                .unwrap_or(JsonValue::Null),
        );
        JsonValue::Object(m)
    }
}

fn is_ascii_cal_int(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && matches!(b[i], 0x09..=0x0D | b' ') {
        i += 1;
    }
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return false;
    }
    while i < b.len() && matches!(b[i], 0x09..=0x0D | b' ') {
        i += 1;
    }
    i == b.len()
}

pub fn calendar(value: &str) -> Option<Calendar> {
    if value.chars().count() > 1000 {
        return None;
    }
    let parts: Vec<&str> = value.split('|').collect();
    let expected_len = match parts.first().copied()? {
        "ACS1" => 6,
        "ACS2" => 7,
        "ACS3" => 8,
        "ACS4" => 11,
        "ACS5" => 14,
        _ => return None,
    };
    if parts.len() != expected_len {
        return None;
    }
    for idx in [2usize, 3, 6, 7, 8, 9, 11, 12] {
        if idx < parts.len() && parts[idx] != "0" && parts[idx] != "1" {
            return None;
        }
    }
    for idx in [1usize, 4, 10, 13] {
        if idx < parts.len() && !is_ascii_cal_int(parts[idx]) {
            return None;
        }
    }
    if parts[5].contains('_') {
        return None;
    }
    for idx in [10usize, 13] {
        if idx < parts.len() {
            let v: i64 = parts[idx].trim().parse().ok()?;
            if !(0..=2).contains(&v) {
                return None;
            }
        }
    }
    let length: i64 = parts[1].trim().parse().ok()?;
    let anchor_day: i64 = parts[4].trim().parse().ok()?;
    let anchor_phase: f64 = parts[5].trim().parse().ok()?;
    if length < 1 || !anchor_phase.is_finite() || !(0.0..4.0).contains(&anchor_phase) {
        return None;
    }
    Some(Calendar {
        length,
        demand: parts[2] == "1",
        anchor_day,
        anchor_phase,
    })
}

pub fn phase(cal: &Calendar, day: i64) -> f64 {
    let p = cal.anchor_phase + ((day - cal.anchor_day) as f64) / (cal.length as f64);
    ((p % 4.0) + 4.0) % 4.0
}

pub fn season_of(cal: &Calendar, day: i64) -> usize {
    (phase(cal, day) as usize).min(3)
}

pub fn day_of_season(cal: &Calendar, day: i64) -> i64 {
    let frac = phase(cal, day) % 1.0;
    let d = (frac * (cal.length as f64) + 1e-5).floor() as i64 + 1;
    d.min(cal.length)
}

fn season_factors_for(item: &str) -> Option<[f64; 4]> {
    let name = item.strip_prefix("ba:itemname_")?;
    match name {
        "cupofcoffee" | "cupoftea" => Some([1.0, 0.85, 1.05, 1.1]),
        "icecream" => Some([1.0, 1.25, 0.95, 0.8]),
        "sodacan" | "salad" => Some([1.0, 1.15, 1.0, 0.85]),
        "cheapgift" | "expensivegift" => Some([0.95, 0.95, 0.95, 1.15]),
        "cheapflower" | "expensiveflower" => Some([1.2, 1.0, 0.95, 0.85]),
        "cheapjewelry" | "expensivejewelry" | "bottleofwine" => Some([1.0, 1.0, 1.0, 1.15]),
        "beer" => Some([1.0, 1.15, 1.0, 1.0]),
        "classiccheapfemaleclothing"
        | "classiccheapmaleclothing"
        | "classicexpensivefemaleclothing"
        | "classicexpensivemaleclothing"
        | "moderncheapfemaleclothing"
        | "moderncheapmaleclothing"
        | "modernexpensivefemaleclothing"
        | "modernexpensivemaleclothing" => Some([1.0, 1.0, 1.1, 1.0]),
        "smartphone1" | "smartphone2" | "smartwatch1" | "smartwatch2" | "headphones01"
        | "earbuds01" => Some([1.1, 1.0, 1.0, 1.0]),
        _ => None,
    }
}

pub fn factor(item: &str, cal: Option<&Calendar>, day: i64) -> f64 {
    let Some(c) = cal else {
        return 1.0;
    };
    if !c.demand {
        return 1.0;
    }
    match season_factors_for(item) {
        Some(row) => row[season_of(c, day)],
        None => 1.0,
    }
}

pub fn sales_ratio(base: f64, item: &str, cal: Option<&Calendar>, day: i64) -> f64 {
    let f = factor(item, cal, day);
    if f == 1.0 {
        return base;
    }
    let effective_base = if base == 0.0 { 1.0 } else { base };
    ((effective_base * f) * 1_000_000.0).round_ties_even() / 1_000_000.0
}

pub fn seasons(save: &Save) -> Option<Calendar> {
    let md = mod_data(save);
    let val = md.get(SEASONS_KEY)?;
    let s = save.value_as_str(*val)?;
    calendar(s)
}

pub fn detect(save: &Save) -> JsonValue {
    let data = mod_data(save);
    let day = save
        .root_prop("Day")
        .and_then(|v| save.value_as_i64(v))
        .unwrap_or(0);
    let mut out = Map::new();

    if let Some(&econ_val) = data.get(ECONOMY_KEY)
        && let Some(econ_str) = save.value_as_str(econ_val)
        && let Ok(JsonValue::Object(obj)) = serde_json::from_str::<JsonValue>(econ_str)
        && let Some(settled) = obj.get("LastSettlementDay").and_then(json_strict_int)
        && settled >= day - SETTLEMENT_SLACK
        && settled <= day
    {
        let mut ee = Map::new();
        ee.insert(
            "settled".to_string(),
            JsonValue::Number(Number::from(settled)),
        );
        out.insert("economyExpansion".to_string(), JsonValue::Object(ee));
    }

    if let Some(&cal_val) = data.get(SEASONS_KEY)
        && let Some(cal_str) = save.value_as_str(cal_val)
        && let Some(cal) = calendar(cal_str)
    {
        let at = day_of_season(&cal, day);
        let mut s = Map::new();
        s.insert(
            "season".to_string(),
            JsonValue::String(SEASONS[season_of(&cal, day)].to_string()),
        );
        s.insert("day".to_string(), JsonValue::Number(Number::from(at)));
        s.insert(
            "length".to_string(),
            JsonValue::Number(Number::from(cal.length)),
        );
        s.insert(
            "left".to_string(),
            JsonValue::Number(Number::from(cal.length - at)),
        );
        s.insert("demand".to_string(), JsonValue::Bool(cal.demand));
        out.insert("seasons".to_string(), JsonValue::Object(s));
    }

    let rivals = save
        .root_prop("rivalStates")
        .map(|v| save.items(v).len())
        .unwrap_or(0);
    if rivals > VANILLA_RIVALS {
        out.insert(
            "rivals".to_string(),
            JsonValue::Number(Number::from(rivals as u64)),
        );
    }

    if let Some(&retail_val) = data.get(RETAIL_KEY) {
        let renovated = save
            .value_as_str(retail_val)
            .and_then(|s| facts::alcware(s).ok())
            .map(|r| JsonValue::Number(Number::from(r.len() as u64)))
            .unwrap_or(JsonValue::Null);
        let mut re_m = Map::new();
        re_m.insert("renovated".to_string(), renovated);
        out.insert("retailExpansion".to_string(), JsonValue::Object(re_m));
    }

    if let Some(r) = rlo::metadata(save) {
        out.insert("rlo".to_string(), r);
    }
    if let Some(h) = hart::metadata(save) {
        out.insert("hart".to_string(), h);
    }
    if let Some(sf) = street_food::metadata(save) {
        out.insert("streetFood".to_string(), sf);
    }
    JsonValue::Object(out)
}

fn rule_affected(rule: &str) -> Option<&'static [&'static str]> {
    match rule {
        "equipmentUtilities" => Some(&["storeProfit", "officeProfit", "factoryRunning"]),
        "officeIt" => Some(&["officeProfit", "factoryRunning"]),
        "factoryDiplomas" => Some(&["factoryOpening"]),
        "operatingCosts" => Some(&["storeProfit", "officeProfit", "factoryRunning"]),
        _ => None,
    }
}

pub fn capabilities(save: &Save) -> JsonValue {
    let ctx = economy::context(save);
    capabilities_with_context(save, &ctx)
}

pub fn capabilities_with_context(save: &Save, ctx: &economy::EconomyContext) -> JsonValue {
    let mut out: Map<String, JsonValue> = Map::new();
    let scoped = |provider: &str| -> bool {
        ctx.report(provider)
            .and_then(|r| r.get("status"))
            .and_then(|s| s.as_str())
            .is_some_and(|s| s == "ready" || s == "partial")
    };
    let disable = |out: &mut Map<String, JsonValue>, keys: &[&str], reason: &str| {
        for &key in keys {
            let entry = out
                .entry(key.to_string())
                .or_insert_with(|| JsonValue::Array(Vec::new()));
            if let Some(arr) = entry.as_array_mut()
                && !arr.iter().any(|v| v.as_str() == Some(reason))
            {
                arr.push(JsonValue::String(reason.to_string()));
            }
        }
    };

    let economy_opt = save.facts.as_ref().and_then(|f| f.get("economy"));
    match economy_opt {
        None | Some(JsonValue::Null) => {
            let md = mod_data(save);
            let has_rlo = md.contains_key("reallife:careers");
            let has_hart = md.contains_key("hardmodepatch:factory_diplomas_held")
                || md.contains_key("HardModePatch.IndebtedStart")
                || md.contains_key("HardModePatch.HardcoreNoFunds");
            if (has_rlo && !scoped("rlo")) || (has_hart && !scoped("hart")) {
                disable(&mut out, &ECONOMY_CAPABILITIES, "economyUnknown");
            }
        }
        Some(econ) => {
            let valid_env = econ.get("schemaVersion").and_then(json_strict_int) == Some(1)
                && econ.get("model").and_then(|v| v.as_str()) == Some(ECONOMY_MODEL);
            if !valid_env {
                disable(&mut out, &ECONOMY_CAPABILITIES, "economyUnknown");
            } else if let Some(providers) = econ.get("providers").and_then(|v| v.as_array()) {
                for provider in providers {
                    if provider.get("status").and_then(|v| v.as_str()) != Some("observed") {
                        disable(&mut out, &ECONOMY_CAPABILITIES, "economyUnknown");
                        continue;
                    }
                    let identity = provider.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    if !matches!(
                        identity,
                        "hard-mode-patch" | "hart-mod-pack" | "real-life-overhaul"
                    ) {
                        disable(&mut out, &ECONOMY_CAPABILITIES, "economyUnknown");
                        continue;
                    }
                    if scoped(if identity == "real-life-overhaul" {
                        "rlo"
                    } else {
                        "hart"
                    }) {
                        continue;
                    }
                    let empty = Map::new();
                    let rules = provider
                        .get("rules")
                        .and_then(|v| v.as_object())
                        .unwrap_or(&empty);
                    let expected: &[&str] = if identity == "real-life-overhaul" {
                        &["operatingCosts"]
                    } else {
                        &["equipmentUtilities", "officeIt", "factoryDiplomas"]
                    };
                    for rule in [
                        "equipmentUtilities",
                        "officeIt",
                        "factoryDiplomas",
                        "operatingCosts",
                    ] {
                        if !expected.contains(&rule) && !rules.contains_key(rule) {
                            continue;
                        }
                        let val = rules.get(rule);
                        if val != Some(&JsonValue::Bool(false))
                            && let Some(affected) = rule_affected(rule)
                        {
                            let reason = if val == Some(&JsonValue::Bool(true)) {
                                rule
                            } else {
                                "economyUnknown"
                            };
                            disable(&mut out, affected, reason);
                        }
                    }
                    let has_unknown_rule = rules.iter().any(|(rk, rv)| {
                        rule_affected(rk).is_none() && rv != &JsonValue::Bool(false)
                    });
                    if has_unknown_rule {
                        disable(&mut out, &ECONOMY_CAPABILITIES, "economyUnknown");
                    }
                }
            }
        }
    }

    if !facts::marketing_supported(save.facts.as_ref()) {
        disable(
            &mut out,
            &["marketing", "storeProfit", "officeProfit"],
            "marketingUnknown",
        );
    }
    JsonValue::Object(out)
}

pub fn vehicle_prices(
    save: &Save,
    baseline: &BTreeMap<String, f64>,
    non_motor: &[String],
) -> (BTreeMap<String, f64>, bool) {
    if save
        .facts
        .as_ref()
        .and_then(|f| f.as_object())
        .is_some_and(|o| o.contains_key("vehiclePrices"))
    {
        if let Some(runtime) = facts::vehicle_prices(save.facts.as_ref()) {
            let mut out = BTreeMap::new();
            for (k, v) in runtime {
                if let Some(f) = v.as_f64() {
                    out.insert(k, f);
                }
            }
            return (out, true);
        }
        return (BTreeMap::new(), false);
    }
    let mut prices: BTreeMap<String, f64> = BTreeMap::new();
    for nm in non_motor {
        prices.insert(nm.clone(), 0.0);
    }
    for (k, &v) in baseline {
        prices.insert(k.clone(), v);
    }
    prices.insert("roadster:vehicletype_roadster".to_string(), 250_000.0);
    if let Some(sf) = street_food::read(save) {
        for (k, v) in sf.prices {
            prices.insert(k, v);
        }
    }
    (prices, true)
}
