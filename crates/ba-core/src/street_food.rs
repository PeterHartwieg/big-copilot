use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Number, Value as JsonValue};

use crate::companion::{json_strict_int, mod_data};
use crate::save::arena::{Save, TAG_OBJ};
use crate::save::names::Names;

pub const KEY: &str = "foodtrucks:state";
pub const SNAPSHOT_KEY: &str = "bigcopilot:street-food-snapshot.v1";
pub const VEHICLE_FOODCART: &str = "foodtrucks:vehicletype_foodcart";
pub const VEHICLE_FOODTRUCK: &str = "foodtrucks:vehicletype_foodtruck";
pub const PARKING_STREET: &str = "ba:street_parking";
pub const COMMISSARY_EXPENSE: &str = "foodtrucks:transaction_commissary_label";
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_ROWS: usize = 10_000;
pub const MAX_CENTS: i64 = (1i64 << 53) - 1;

fn is_sf_vehicle(kind: &str) -> bool {
    kind == VEHICLE_FOODCART || kind == VEHICLE_FOODTRUCK
}

fn sf_int(value: &JsonValue, signed: bool) -> Result<i64, String> {
    let Some(i) = json_strict_int(value) else {
        return Err("Invalid Street Food integer".to_string());
    };
    let low = if signed { -MAX_CENTS } else { 0 };
    if i < low || i > MAX_CENTS {
        return Err("Invalid Street Food integer".to_string());
    }
    Ok(i)
}

fn sf_rows(value: &JsonValue) -> Result<&Vec<JsonValue>, String> {
    let Some(arr) = value.as_array() else {
        return Err("Invalid Street Food records".to_string());
    };
    if arr.len() > MAX_ROWS || arr.iter().any(|r| !r.is_object()) {
        return Err("Invalid Street Food records".to_string());
    }
    Ok(arr)
}

fn sf_ids(rows: &[JsonValue], key: &str) -> Result<(), String> {
    let mut seen: HashSet<&str> = HashSet::with_capacity(rows.len());
    for r in rows {
        let Some(v) = r.get(key).and_then(|x| x.as_str()) else {
            return Err("Invalid Street Food identities".to_string());
        };
        if v.is_empty() || v.chars().count() > 512 || !seen.insert(v) {
            return Err("Invalid Street Food identities".to_string());
        }
    }
    Ok(())
}

fn sf_object(raw: &str) -> Result<Map<String, JsonValue>, String> {
    if raw.chars().count() > MAX_BYTES {
        return Err("Invalid Street Food data".to_string());
    }
    let parsed: JsonValue =
        serde_json::from_str(raw).map_err(|_| "Invalid Street Food data".to_string())?;
    match parsed {
        JsonValue::Object(m) => Ok(m),
        _ => Err("Invalid Street Food object".to_string()),
    }
}

#[derive(Clone, Debug)]
pub struct StreetFoodData {
    pub status: String,
    pub live: bool,
    pub fresh: Option<bool>,
    pub vehicles: usize,
    pub state: Option<JsonValue>,
    pub snapshot: Option<JsonValue>,
    pub version: Option<String>,
    pub crew: BTreeSet<String>,
    pub commissaries: BTreeMap<i64, String>,
    pub prices: BTreeMap<String, f64>,
}

impl StreetFoodData {
    pub fn to_json(&self) -> JsonValue {
        let mut m = Map::new();
        m.insert("status".to_string(), JsonValue::String(self.status.clone()));
        m.insert("live".to_string(), JsonValue::Bool(self.live));
        if let Some(f) = self.fresh {
            m.insert("fresh".to_string(), JsonValue::Bool(f));
        }
        m.insert(
            "vehicles".to_string(),
            JsonValue::Number(Number::from(self.vehicles as u64)),
        );
        m.insert(
            "state".to_string(),
            self.state.clone().unwrap_or(JsonValue::Null),
        );
        if self.state.is_some() {
            m.insert(
                "snapshot".to_string(),
                self.snapshot.clone().unwrap_or(JsonValue::Null),
            );
            m.insert(
                "version".to_string(),
                self.version
                    .clone()
                    .map(JsonValue::String)
                    .unwrap_or(JsonValue::Null),
            );
        }
        m.insert(
            "crew".to_string(),
            JsonValue::Array(
                self.crew
                    .iter()
                    .map(|s| JsonValue::String(s.clone()))
                    .collect(),
            ),
        );
        let mut comm = Map::new();
        for (k, v) in &self.commissaries {
            comm.insert(k.to_string(), JsonValue::String(v.clone()));
        }
        m.insert("commissaries".to_string(), JsonValue::Object(comm));
        let mut prices = Map::new();
        for (k, &v) in &self.prices {
            prices.insert(
                k.clone(),
                if v.fract() == 0.0 && v >= 0.0 && v <= (i64::MAX as f64) {
                    JsonValue::Number(Number::from(v as i64))
                } else {
                    Number::from_f64(v)
                        .map(JsonValue::Number)
                        .unwrap_or(JsonValue::Null)
                },
            );
        }
        m.insert("prices".to_string(), JsonValue::Object(prices));
        JsonValue::Object(m)
    }
}

pub fn address_number(identity: &str) -> i64 {
    let mut value: u32 = 2_166_136_261;
    for cu in identity.encode_utf16() {
        value = (value ^ (cu as u32)).wrapping_mul(16_777_619);
    }
    -1i64 - ((value & 0x3fff_ffff) as i64)
}

pub fn is_commissary(address: Option<(&str, i64)>) -> bool {
    matches!(address, Some((PARKING_STREET, n)) if n < 0)
}

pub fn read(save: &Save) -> Option<StreetFoodData> {
    let data = mod_data(save);
    let mut physical: HashSet<String> = HashSet::new();
    for field in ["VehicleInstances", "privateDriverVehicleInstances"] {
        if let Some(fv) = save.root_prop(field) {
            for v in save.items(fv) {
                if v.tag != TAG_OBJ {
                    continue;
                }
                let kind = save
                    .get_prop_by_name(v.payload, "vehicleTypeName")
                    .and_then(|x| save.value_as_str(x));
                if kind.is_some_and(is_sf_vehicle)
                    && let Some(id) = save
                        .get_prop_by_name(v.payload, "id")
                        .and_then(|x| save.value_as_str(x))
                {
                    physical.insert(id.to_string());
                }
            }
        }
    }
    if !data.contains_key(KEY) && !data.contains_key(SNAPSHOT_KEY) && physical.is_empty() {
        return None;
    }

    let mut default_prices = BTreeMap::new();
    default_prices.insert(VEHICLE_FOODCART.to_string(), 1200.0);
    default_prices.insert(VEHICLE_FOODTRUCK.to_string(), 15000.0);

    let mut result = StreetFoodData {
        status: "unavailable".to_string(),
        live: false,
        fresh: None,
        vehicles: physical.len(),
        state: None,
        snapshot: None,
        version: None,
        crew: BTreeSet::new(),
        commissaries: BTreeMap::new(),
        prices: default_prices,
    };

    let _: Result<(), String> = (|| {
        let mut snapshot = if let Some(&snap_val) = data.get(SNAPSHOT_KEY) {
            let snap_str = save
                .value_as_str(snap_val)
                .ok_or_else(|| "Invalid Street Food data".to_string())?;
            Some(sf_object(snap_str)?)
        } else {
            None
        };
        if snapshot.is_none() && (save.live_source || save.facts.is_some()) {
            let mut m = Map::new();
            m.insert(
                "status".to_string(),
                JsonValue::String("unavailable".to_string()),
            );
            snapshot = Some(m);
        }
        if let Some(ref snap) = snapshot {
            result.live = true;
            result.fresh = Some(snap.get("status").and_then(|v| v.as_str()) == Some("fresh"));
        }

        let state_val = data
            .get(KEY)
            .copied()
            .ok_or_else(|| "Invalid Street Food data".to_string())?;
        let state_str = save
            .value_as_str(state_val)
            .ok_or_else(|| "Invalid Street Food data".to_string())?;
        let state = sf_object(state_str)?;
        let sv = state
            .get("schemaVersion")
            .and_then(json_strict_int)
            .ok_or_else(|| "Unsupported Street Food schema".to_string())?;
        if sv != 1 && sv != 2 {
            return Err("Unsupported Street Food schema".to_string());
        }

        let empty_arr = JsonValue::Array(Vec::new());
        let fleet = sf_rows(state.get("vehicles").unwrap_or(&empty_arr))?;
        sf_ids(fleet, "vehicleId")?;
        let mut crew = BTreeSet::new();
        for vehicle in fleet {
            let ids_val = vehicle.get("crew").unwrap_or(&empty_arr);
            let Some(ids) = ids_val.as_array() else {
                return Err("Invalid Street Food crew".to_string());
            };
            if ids.len() > MAX_ROWS {
                return Err("Invalid Street Food crew".to_string());
            }
            let vid = vehicle
                .get("vehicleId")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let is_phys = physical.contains(vid);
            for item in ids {
                let Some(s) = item.as_str() else {
                    return Err("Invalid Street Food crew".to_string());
                };
                if s.is_empty() {
                    return Err("Invalid Street Food crew".to_string());
                }
                if is_phys {
                    crew.insert(s.to_string());
                }
            }
        }

        let days_rows = sf_rows(state.get("dailySales").unwrap_or(&empty_arr))?;
        let mut seen_days: HashSet<i64> = HashSet::with_capacity(days_rows.len());
        let zero = JsonValue::Number(Number::from(0));
        for day in days_rows {
            let number = sf_int(day.get("day").unwrap_or(&JsonValue::Null), false)?;
            if !seen_days.insert(number) {
                return Err("Duplicate Street Food day".to_string());
            }
            for k in [
                "revenueCents",
                "costCents",
                "licenceCents",
                "eventPlacesCents",
                "deliveryFeesCents",
            ] {
                sf_int(
                    day.get(k).unwrap_or(&zero),
                    k == "eventPlacesCents" || k == "deliveryFeesCents",
                )?;
            }
            if let Some(sc) = day.get("summaryCents")
                && !sc.is_null()
            {
                sf_int(sc, true)?;
            }
            if let Some(ins) = day.get("inSummary")
                && !ins.is_boolean()
            {
                return Err("Invalid summary flag".to_string());
            }
            let entries = sf_rows(day.get("byVehicle").unwrap_or(&empty_arr))?;
            sf_ids(entries, "vehicleId")?;
            for entry in entries {
                for k in [
                    "salesCents",
                    "cateringCents",
                    "stockCents",
                    "wagesCents",
                    "parkingCents",
                    "permitCents",
                    "commissaryRentCents",
                    "overnightFineCents",
                ] {
                    sf_int(entry.get(k).unwrap_or(&zero), false)?;
                }
            }
        }

        let empty_obj = JsonValue::Object(Map::new());
        let Some(commissary) = state.get("commissary").unwrap_or(&empty_obj).as_object() else {
            return Err("Invalid commissaries".to_string());
        };
        let mut sites: BTreeSet<String> = BTreeSet::new();
        for row in sf_rows(commissary.get("spaces").unwrap_or(&empty_arr))? {
            let Some(cid) = row.get("commissaryId").and_then(|v| v.as_str()) else {
                return Err("Invalid commissary identity".to_string());
            };
            if cid.is_empty() {
                return Err("Invalid commissary identity".to_string());
            }
            sites.insert(cid.to_string());
        }
        for key in ["stock", "bays"] {
            let Some(table) = commissary.get(key).unwrap_or(&empty_obj).as_object() else {
                return Err("Invalid commissary table".to_string());
            };
            for tk in table.keys() {
                if tk.is_empty() || tk.chars().count() > 512 {
                    return Err("Invalid commissary identity".to_string());
                }
                sites.insert(tk.clone());
            }
        }
        let mut mapped: BTreeMap<i64, String> = BTreeMap::new();
        for s in &sites {
            let num = address_number(s);
            if mapped.insert(num, s.clone()).is_some() {
                return Err("Commissary address collision".to_string());
            }
        }

        let version = state
            .get("writtenByModVersion")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        result.status = if snapshot.is_some() && result.fresh != Some(true) {
            "stale".to_string()
        } else {
            "ready".to_string()
        };
        result.crew = crew;
        result.commissaries = mapped;
        result.version = version;
        if let Some(ref snap) = snapshot
            && let Some(vp) = snap.get("vehiclePrices").and_then(|v| v.as_object())
        {
            for (kind, price_val) in vp {
                if is_sf_vehicle(kind)
                    && let Some(p) = price_val.as_f64()
                    && p.is_finite()
                    && (0.0..=1e9).contains(&p)
                {
                    result.prices.insert(kind.clone(), p);
                }
            }
        }
        result.snapshot = snapshot.map(JsonValue::Object);
        result.state = Some(JsonValue::Object(state));
        Ok(())
    })();

    Some(result)
}

pub fn metadata(save: &Save) -> Option<JsonValue> {
    let data = read(save)?;
    let mut out = Map::new();
    out.insert("status".to_string(), JsonValue::String(data.status));
    out.insert(
        "vehicles".to_string(),
        JsonValue::Number(Number::from(data.vehicles as u64)),
    );
    out.insert("live".to_string(), JsonValue::Bool(data.live));
    if data.state.is_some() {
        out.insert(
            "version".to_string(),
            data.version
                .map(JsonValue::String)
                .unwrap_or(JsonValue::Null),
        );
    }
    Some(JsonValue::Object(out))
}

pub fn reserved(save: &Save, employee_id: Option<&str>, has_assigned_address: bool) -> bool {
    let Some(data) = read(save) else {
        return false;
    };
    if data.status != "ready" {
        return !has_assigned_address;
    }
    employee_id.is_some_and(|id| data.crew.contains(id)) && !has_assigned_address
}

pub fn commissary_name(save: &Save, address: (&str, i64)) -> Option<String> {
    let data = read(save)?;
    data.commissaries.get(&address.1).cloned()
}

pub fn days(save: &Save) -> Vec<JsonValue> {
    let Some(data) = read(save) else {
        return Vec::new();
    };
    let Some(state) = data.state else {
        return Vec::new();
    };
    state
        .get("dailySales")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

pub fn statement(save: &Save, summary: &JsonValue) -> Option<JsonValue> {
    let day_num = summary.get("dayNumber").and_then(json_strict_int)?;
    let day = days(save).into_iter().find(|d| {
        d.get("day").and_then(json_strict_int) == Some(day_num)
            && d.get("inSummary").and_then(|v| v.as_bool()) == Some(true)
    })?;
    let empty = Vec::new();
    let entries = day
        .get("byVehicle")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let mut wages: i64 = entries
        .iter()
        .map(|v| v.get("wagesCents").and_then(json_strict_int).unwrap_or(0))
        .sum();
    let mut parking: i64 = entries
        .iter()
        .map(|v| v.get("parkingCents").and_then(json_strict_int).unwrap_or(0))
        .sum();
    let raw_game_wages = summary
        .get("totalUnassignedStaffWages")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let raw_game_parking = summary
        .get("parkingFees")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let game_wages = (raw_game_wages.abs() * 100.0).round_ties_even() as i64;
    let game_parking = (raw_game_parking.abs() * 100.0).round_ties_even() as i64;
    wages = if game_wages > 0 && wages <= game_wages + 5 {
        wages
    } else {
        0
    };
    parking = if game_parking > 0 && parking <= game_parking + 5 {
        parking
    } else {
        0
    };
    let revenue = day
        .get("revenueCents")
        .and_then(json_strict_int)
        .unwrap_or(0);
    let stock = day.get("costCents").and_then(json_strict_int).unwrap_or(0);
    let added = day
        .get("summaryCents")
        .and_then(json_strict_int)
        .unwrap_or(revenue - stock);
    let mut costs = day
        .get("licenceCents")
        .and_then(json_strict_int)
        .unwrap_or(0)
        + day
            .get("eventPlacesCents")
            .and_then(json_strict_int)
            .unwrap_or(0)
        + day
            .get("deliveryFeesCents")
            .and_then(json_strict_int)
            .unwrap_or(0);
    for v in entries {
        costs += v.get("permitCents").and_then(json_strict_int).unwrap_or(0)
            + v.get("commissaryRentCents")
                .and_then(json_strict_int)
                .unwrap_or(0)
            + v.get("overnightFineCents")
                .and_then(json_strict_int)
                .unwrap_or(0);
    }
    let to_money = |cents: i64| -> JsonValue {
        let f = (cents as f64) / 100.0;
        Number::from_f64(f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null)
    };
    let mut out = Map::new();
    out.insert("revenue".to_string(), to_money(revenue));
    out.insert("cogs".to_string(), to_money(stock));
    out.insert("wages".to_string(), to_money(wages));
    out.insert("parking".to_string(), to_money(parking));
    out.insert("otherCosts".to_string(), to_money(costs));
    out.insert(
        "adjustment".to_string(),
        to_money(added - (revenue - stock - costs)),
    );
    out.insert("profit".to_string(), to_money(added - wages - parking));
    Some(JsonValue::Object(out))
}

pub fn protected_sites(save: &Save) -> BTreeSet<(String, i64)> {
    let mut edges: Vec<((String, i64), (String, i64))> = Vec::new();
    let mut protected: BTreeSet<(String, i64)> = BTreeSet::new();
    if let Some(plans_val) = save.root_prop("logisticsManagerPlans") {
        for plan in save.items(plans_val) {
            if plan.tag != TAG_OBJ {
                continue;
            }
            let source = save
                .get_prop_by_name(plan.payload, "targetAddress")
                .and_then(|v| save.address(v));
            let Some(dests_val) = save.get_prop_by_name(plan.payload, "destinations") else {
                continue;
            };
            for dest in save.items(dests_val) {
                if dest.tag != TAG_OBJ {
                    continue;
                }
                let address = save
                    .get_prop_by_name(dest.payload, "deliveryTargetAddress")
                    .and_then(|v| save.address(v));
                if let (Some(src), Some(dst)) = (&source, address) {
                    if is_commissary(Some((dst.0.as_str(), dst.1))) {
                        protected.insert(src.clone());
                    }
                    edges.push((src.clone(), dst));
                }
            }
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for (source, dest) in &edges {
            if protected.contains(dest) && !protected.contains(source) {
                protected.insert(source.clone());
                changed = true;
            }
        }
    }
    protected
}

fn mark_fact_unknown(fact: &mut JsonValue) {
    let Some(obj) = fact.as_object_mut() else {
        return;
    };
    obj.insert("st".to_string(), JsonValue::String("new".to_string()));
    obj.insert(
        "why".to_string(),
        JsonValue::String("streetFood".to_string()),
    );
    obj.insert("lvl".to_string(), JsonValue::String("info".to_string()));
    obj.insert("use".to_string(), JsonValue::Null);
    obj.insert("need".to_string(), JsonValue::Null);
    obj.insert("setTo".to_string(), JsonValue::Null);
    obj.insert("lower".to_string(), JsonValue::Null);
    obj.insert("imp".to_string(), JsonValue::Bool(false));
    for key in ["dem", "import"] {
        if let Some(sub) = obj.get_mut(key) {
            mark_fact_unknown(sub);
        }
    }
}

pub fn restrict_supply(save: &Save, businesses: &[JsonValue], supply: &mut JsonValue) {
    let keys: HashSet<String> = protected_sites(save)
        .into_iter()
        .map(|(st, n)| format!("{st}#{n}"))
        .collect();
    let affected: BTreeSet<usize> = businesses
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let k = b.get("key").and_then(|v| v.as_str())?;
            if keys.contains(k) { Some(i) } else { None }
        })
        .collect();
    if affected.is_empty() {
        return;
    }
    let Some(sobj) = supply.as_object_mut() else {
        return;
    };
    sobj.insert(
        "streetFoodRestricted".to_string(),
        JsonValue::Array(
            affected
                .iter()
                .map(|&i| JsonValue::Number(Number::from(i as u64)))
                .collect(),
        ),
    );
    if let Some(facts) = sobj.get_mut("facts").and_then(|v| v.as_object_mut()) {
        for &index in &affected {
            if let Some(site_facts) = facts
                .get_mut(&index.to_string())
                .and_then(|v| v.as_object_mut())
            {
                for fact in site_facts.values_mut() {
                    mark_fact_unknown(fact);
                }
            }
        }
    }
    for key in ["imports", "importsDem", "idle"] {
        if let Some(arr) = sobj.get_mut(key).and_then(|v| v.as_array_mut()) {
            arr.retain(|row| {
                row.get("s")
                    .and_then(json_strict_int)
                    .and_then(|s| usize::try_from(s).ok())
                    .is_none_or(|idx| !affected.contains(&idx))
            });
        }
    }
    if let Some(sites) = sobj
        .get_mut("factories")
        .and_then(|v| v.as_object_mut())
        .and_then(|f| f.get_mut("sites"))
        .and_then(|v| v.as_array_mut())
    {
        for site in sites.iter_mut() {
            let matched = site
                .get("s")
                .and_then(json_strict_int)
                .and_then(|s| usize::try_from(s).ok())
                .is_some_and(|idx| affected.contains(&idx));
            if matched && let Some(obj) = site.as_object_mut() {
                obj.insert("streetFoodRestricted".to_string(), JsonValue::Bool(true));
            }
        }
    }
}

fn extract_point_json(value: &JsonValue) -> Option<Map<String, JsonValue>> {
    let obj = value.as_object()?;
    let x = obj.get("x")?;
    let z = obj.get("z")?;
    let xf = x.as_f64()?;
    let zf = z.as_f64()?;
    if !xf.is_finite() || !zf.is_finite() || xf.abs() > 1e6 || zf.abs() > 1e6 {
        return None;
    }
    let mut out = Map::new();
    out.insert("x".to_string(), x.clone());
    out.insert("z".to_string(), z.clone());
    Some(out)
}

fn extract_point_save(
    save: &Save,
    val: crate::save::arena::Value,
) -> Option<Map<String, JsonValue>> {
    let d = save.deref(val);
    if d.tag != TAG_OBJ {
        return None;
    }
    let xv = save.get_prop_by_name(d.payload, "x")?;
    let zv = save.get_prop_by_name(d.payload, "z")?;
    let xf = save.value_as_f64(xv)?;
    let zf = save.value_as_f64(zv)?;
    if !xf.is_finite() || !zf.is_finite() || xf.abs() > 1e6 || zf.abs() > 1e6 {
        return None;
    }
    let mut out = Map::new();
    out.insert("x".to_string(), save.value_to_json(xv));
    out.insert("z".to_string(), save.value_to_json(zv));
    Some(out)
}

fn parse_week(value: &JsonValue) -> Option<i64> {
    const DAYS: [&str; 7] = [
        "sunday",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
    ];
    let n = if let Some(s) = value.as_str() {
        let lower = s.to_lowercase();
        DAYS.iter().position(|&d| d == lower)? as i64
    } else {
        json_strict_int(value)?
    };
    if (0..=6).contains(&n) {
        Some((n + 6) % 7)
    } else {
        None
    }
}

fn parse_schedule(value: &JsonValue) -> Result<Option<JsonValue>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let Some(obj) = value.as_object() else {
        return Err("Invalid route".to_string());
    };
    let mut closed: HashSet<i64> = HashSet::new();
    if let Some(closed_val) = obj.get("closed") {
        let Some(arr) = closed_val.as_array() else {
            return Err("Invalid route".to_string());
        };
        for v in arr {
            if let Some(d) = parse_week(v) {
                closed.insert(d);
            }
        }
    }
    let empty_arr = JsonValue::Array(Vec::new());
    let mut stops: Vec<JsonValue> = Vec::new();
    let mut stop_days: BTreeSet<i64> = BTreeSet::new();
    for (index, row) in sf_rows(obj.get("stops").unwrap_or(&empty_arr))?
        .iter()
        .enumerate()
    {
        let Some(point) = extract_point_json(row) else {
            return Err("Invalid route stop".to_string());
        };
        let Some(open_at) = row.get("openAt").and_then(json_strict_int) else {
            return Err("Invalid route stop".to_string());
        };
        let Some(close_at) = row.get("closeAt").and_then(json_strict_int) else {
            return Err("Invalid route stop".to_string());
        };
        let days_vec: Vec<Option<i64>> = if let Some(d) = row.get("day") {
            vec![parse_week(d)]
        } else if let Some(darr) = obj
            .get("days")
            .and_then(|v| v.as_array())
            .filter(|a| !a.is_empty())
        {
            darr.iter().map(parse_week).collect()
        } else {
            (0..7i64).map(|d| Some((d + 6) % 7)).collect()
        };
        for day_opt in days_vec {
            let Some(day) = day_opt else {
                return Err("Invalid route weekday".to_string());
            };
            stop_days.insert(day);
            let mut s = Map::new();
            s.insert(
                "id".to_string(),
                JsonValue::String(format!("{day}:{index}")),
            );
            let spot_key = row.get("spotKey").cloned().unwrap_or(JsonValue::Null);
            let spot_name = match &spot_key {
                JsonValue::String(t) => t.clone(),
                JsonValue::Null => String::new(),
                other => other.to_string(),
            };
            s.insert("name".to_string(), JsonValue::String(spot_name));
            s.insert("key".to_string(), spot_key);
            s.insert("day".to_string(), JsonValue::Number(Number::from(day)));
            for (pk, pv) in &point {
                s.insert(pk.clone(), pv.clone());
            }
            s.insert("open".to_string(), JsonValue::Number(Number::from(open_at)));
            s.insert(
                "close".to_string(),
                JsonValue::Number(Number::from(close_at)),
            );
            for k in ["y", "heading"] {
                if let Some(kv) = row.get(k)
                    && kv.as_f64().is_some_and(f64::is_finite)
                {
                    s.insert(k.to_string(), kv.clone());
                }
            }
            stops.push(JsonValue::Object(s));
        }
    }

    let mut crew_hours: Vec<JsonValue> = Vec::new();
    for row in sf_rows(obj.get("crewShifts").unwrap_or(&empty_arr))? {
        let Some(day) = row.get("day").and_then(parse_week) else {
            return Err("Invalid crew hours".to_string());
        };
        let Some(eid) = row.get("employeeId").and_then(|v| v.as_str()) else {
            return Err("Invalid crew hours".to_string());
        };
        let Some(start) = row.get("start").and_then(json_strict_int) else {
            return Err("Invalid crew hours".to_string());
        };
        let Some(end) = row.get("end").and_then(json_strict_int) else {
            return Err("Invalid crew hours".to_string());
        };
        let mut c = Map::new();
        c.insert("id".to_string(), JsonValue::String(eid.to_string()));
        c.insert("day".to_string(), JsonValue::Number(Number::from(day)));
        c.insert(
            "start".to_string(),
            JsonValue::Number(Number::from(start * 60)),
        );
        c.insert("end".to_string(), JsonValue::Number(Number::from(end * 60)));
        crew_hours.push(JsonValue::Object(c));
    }

    let open_days: Vec<JsonValue> = stop_days
        .into_iter()
        .filter(|d| !closed.contains(d))
        .map(|d| JsonValue::Number(Number::from(d)))
        .collect();
    let mut out = Map::new();
    out.insert("days".to_string(), JsonValue::Array(open_days));
    out.insert("stops".to_string(), JsonValue::Array(stops));
    out.insert("crewHours".to_string(), JsonValue::Array(crew_hours));
    Ok(Some(JsonValue::Object(out)))
}

pub fn normalize_stop_locations(raw: Option<&JsonValue>) -> JsonValue {
    if let Some(JsonValue::Object(obj)) = raw
        && obj.get("version").and_then(json_strict_int) == Some(1)
        && obj
            .get("spots")
            .and_then(|v| v.as_array())
            .is_some_and(|a| !a.is_empty())
    {
        let mut out = obj.clone();
        out.insert("status".to_string(), JsonValue::String("ready".to_string()));
        return JsonValue::Object(out);
    }
    let mut out = Map::new();
    out.insert("version".to_string(), JsonValue::Number(Number::from(1)));
    out.insert(
        "status".to_string(),
        JsonValue::String("unavailable".to_string()),
    );
    out.insert("spots".to_string(), JsonValue::Array(Vec::new()));
    JsonValue::Object(out)
}

pub fn planner(
    save: &Save,
    names: &Names,
    buildings: &BTreeMap<(String, i64), JsonValue>,
    published: &JsonValue,
    stops: &JsonValue,
) -> JsonValue {
    let data = read(save);
    let state = data.as_ref().and_then(|d| d.state.as_ref());
    let snapshot = data
        .as_ref()
        .and_then(|d| d.snapshot.as_ref())
        .and_then(|v| v.as_object());
    let today = save
        .root_prop("Day")
        .and_then(|v| save.value_as_i64(v))
        .unwrap_or(1);
    let hour = save
        .root_prop("Hour")
        .and_then(|v| save.value_as_f64(v))
        .unwrap_or(0.0);
    let minute = save
        .root_prop("Minute")
        .and_then(|v| save.value_as_f64(v))
        .unwrap_or(0.0);

    let mut game_speed = JsonValue::Number(Number::from(1));
    let mut travel_basis = "default";
    if let Some(spd) = snapshot.and_then(|s| s.get("gameSpeed"))
        && let Some(f) = spd.as_f64()
        && f.is_finite()
        && f > 0.0
    {
        game_speed = spd.clone();
        travel_basis = "live";
    }

    let empty_map = Map::new();
    let classifier = published
        .get("classifier")
        .and_then(|v| v.as_object())
        .unwrap_or(&empty_map);
    let bus_types = classifier
        .get("businessTypes")
        .and_then(|v| v.as_object())
        .unwrap_or(&empty_map);
    let bld_types = classifier
        .get("buildingTypes")
        .and_then(|v| v.as_object())
        .unwrap_or(&empty_map);

    let mut opportunities: Vec<JsonValue> = Vec::new();
    let mut by_address: HashMap<String, (String, String)> = HashMap::new();

    if let Some(bregs) = save.root_prop("BuildingRegistrations") {
        for reg in save.items(bregs) {
            if reg.tag != TAG_OBJ {
                continue;
            }
            let addr = save
                .get_prop_by_name(reg.payload, "address")
                .and_then(|v| save.address(v))
                .or_else(|| {
                    let st = save
                        .get_prop_by_name(reg.payload, "StreetName")
                        .and_then(|v| save.value_as_str(v))?;
                    let num = save
                        .get_prop_by_name(reg.payload, "StreetNumber")
                        .and_then(|v| save.value_as_i64(v))?;
                    Some((st.to_string(), num))
                });
            let Some(address) = addr else {
                continue;
            };
            let Some(row) = buildings.get(&address) else {
                continue;
            };
            let row_t = row.get("t").and_then(|v| v.as_str()).unwrap_or("");
            let row_h = row.get("h").and_then(|v| v.as_str()).unwrap_or("");
            let key = format!("{}#{}", address.0, address.1);
            let kind = save
                .get_prop_by_name(reg.payload, "businessTypeName")
                .and_then(|v| save.value_as_str(v))
                .unwrap_or("");
            let bt_key = format!("ba:buildingtype_{row_t}");
            let raw_cats = bus_types
                .get(kind)
                .or_else(|| bld_types.get(&bt_key))
                .and_then(|v| v.as_array());
            let mut categories: Vec<String> = raw_cats
                .map(|arr| {
                    arr.iter()
                        .filter_map(|c| c.as_str())
                        .filter(|&c| c != "transit")
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            if kind == "ba:businesstype_cinema"
                || kind == "ba:businesstype_theater"
                || row_t == "cinema"
                || row_t == "theater"
            {
                categories.retain(|c| c != "nightlife");
                categories.push("shows".to_string());
            }
            let hours_json = if save.get_prop_by_name(reg.payload, "scheduleDays").is_some() {
                let hrs = save.open_hours(reg.payload);
                let mut rotated = Vec::with_capacity(7);
                for i in 0..7 {
                    let day_slots = &hrs[(i + 1) % 7];
                    rotated.push(JsonValue::Array(
                        day_slots
                            .iter()
                            .map(|&[a, b]| {
                                JsonValue::Array(vec![
                                    JsonValue::Number(Number::from(a * 60)),
                                    JsonValue::Number(Number::from(b * 60)),
                                ])
                            })
                            .collect(),
                    ));
                }
                JsonValue::Array(rotated)
            } else {
                JsonValue::Null
            };
            let addr_str = names.addr(Some((address.0.as_str(), address.1)));
            let bname = save
                .get_prop_by_name(reg.payload, "BusinessName")
                .and_then(|v| save.value_as_str(v))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| addr_str.clone());
            let type_label = if !kind.is_empty() {
                names.label(Some(kind), "")
            } else {
                row_t.to_string()
            };
            let closed = save
                .get_prop_by_name(reg.payload, "temporarilyClosed")
                .and_then(|v| save.value_as_bool(v))
                .unwrap_or(false);

            let mut item = Map::new();
            item.insert("key".to_string(), JsonValue::String(key.clone()));
            item.insert("address".to_string(), JsonValue::String(addr_str.clone()));
            item.insert("name".to_string(), JsonValue::String(bname));
            item.insert("type".to_string(), JsonValue::String(type_label));
            item.insert("typeSlug".to_string(), JsonValue::String(kind.to_string()));
            item.insert("hood".to_string(), JsonValue::String(row_h.to_string()));
            item.insert(
                "kind".to_string(),
                JsonValue::String("building".to_string()),
            );
            item.insert(
                "categories".to_string(),
                JsonValue::Array(categories.into_iter().map(JsonValue::String).collect()),
            );
            item.insert("hours".to_string(), hours_json);
            item.insert("closed".to_string(), JsonValue::Bool(closed));
            item.insert("x".to_string(), JsonValue::Null);
            item.insert("z".to_string(), JsonValue::Null);
            by_address.insert(key, (addr_str, row_h.to_string()));
            opportunities.push(JsonValue::Object(item));
        }
    }

    let make_place = |row: &JsonValue, kind: &str, extra: Map<String, JsonValue>| -> JsonValue {
        let r_addr = row.get("address").and_then(|v| v.as_str()).unwrap_or("");
        let r_id = row.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let r_name = row.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let (base_addr, base_hood) = by_address
            .get(r_addr)
            .cloned()
            .unwrap_or_else(|| (r_addr.to_string(), String::new()));
        let mut out = Map::new();
        out.insert(
            "key".to_string(),
            JsonValue::String(format!("{kind}:{r_id}")),
        );
        out.insert(
            "buildingKey".to_string(),
            JsonValue::String(r_addr.to_string()),
        );
        out.insert("address".to_string(), JsonValue::String(base_addr));
        out.insert("name".to_string(), JsonValue::String(r_name.to_string()));
        out.insert("type".to_string(), JsonValue::String(String::new()));
        out.insert("hood".to_string(), JsonValue::String(base_hood));
        out.insert("kind".to_string(), JsonValue::String(kind.to_string()));
        out.insert(
            "categories".to_string(),
            row.get("categories")
                .cloned()
                .unwrap_or_else(|| JsonValue::Array(Vec::new())),
        );
        out.insert("hours".to_string(), JsonValue::Null);
        out.insert("closed".to_string(), JsonValue::Bool(false));
        out.insert("x".to_string(), JsonValue::Null);
        out.insert("z".to_string(), JsonValue::Null);
        for (ek, ev) in extra {
            out.insert(ek, ev);
        }
        JsonValue::Object(out)
    };

    if let Some(pitches) = published.get("pitches").and_then(|v| v.as_array()) {
        for row in pitches {
            opportunities.push(make_place(row, "pitch", Map::new()));
        }
    }

    let bays = state
        .and_then(|s| s.get("commissary"))
        .and_then(|c| c.get("bays"))
        .and_then(|b| b.as_object());
    let mut homes: HashMap<String, Option<JsonValue>> = HashMap::new();
    if let Some(commissaries) = published.get("commissaries").and_then(|v| v.as_array()) {
        for row in commissaries {
            let cid = row.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let cname = row.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let saved_pt = bays
                .and_then(|b| b.get(cid))
                .and_then(|s| s.get("points"))
                .and_then(|p| p.as_array())
                .and_then(|pts| pts.iter().find_map(extract_point_json));
            let point = saved_pt.or_else(|| row.get("bay").and_then(extract_point_json));
            let home = point.as_ref().map(|pt| {
                let mut h = pt.clone();
                h.insert("name".to_string(), JsonValue::String(cname.to_string()));
                JsonValue::Object(h)
            });
            homes.insert(cid.to_string(), home);
            opportunities.push(make_place(row, "commissary", point.unwrap_or_default()));
        }
    }

    let mut out_vehicles: Vec<JsonValue> = Vec::new();
    if let Some(state_val) = state {
        let mut places_by_id: HashMap<&str, &JsonValue> = HashMap::new();
        if let Some(eps) = published.get("eventPlaces").and_then(|v| v.as_array()) {
            for r in eps {
                if let Some(id) = r.get("id").and_then(|v| v.as_str()) {
                    places_by_id.insert(id, r);
                }
            }
        }
        let event_kinds = published.get("eventKinds").and_then(|v| v.as_object());
        if let Some(events) = state_val
            .get("events")
            .and_then(|e| e.get("events"))
            .and_then(|e| e.as_array())
        {
            for ev in events {
                let Some(eobj) = ev.as_object() else {
                    continue;
                };
                let (Some(ann), Some(eday), Some(estart), Some(eend)) = (
                    eobj.get("announcedDay").and_then(json_strict_int),
                    eobj.get("day").and_then(json_strict_int),
                    eobj.get("start").and_then(json_strict_int),
                    eobj.get("end").and_then(json_strict_int),
                ) else {
                    continue;
                };
                let Some(loc) = eobj
                    .get("placeId")
                    .and_then(|v| v.as_str())
                    .and_then(|pid| places_by_id.get(pid).copied())
                else {
                    continue;
                };
                let Some(ekind) = eobj
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .and_then(|k| event_kinds.and_then(|m| m.get(k)))
                else {
                    continue;
                };
                if ann > today || eday < today {
                    continue;
                }
                let mut hours_arr: Vec<JsonValue> =
                    (0..7).map(|_| JsonValue::Array(Vec::new())).collect();
                let slot = JsonValue::Array(vec![
                    JsonValue::Number(Number::from(estart)),
                    JsonValue::Number(Number::from(eend)),
                ]);
                hours_arr[(eday - 1).rem_euclid(7) as usize] = JsonValue::Array(vec![slot]);
                let mut synthetic_row = loc.as_object().cloned().unwrap_or_default();
                let eid_str = match eobj.get("id") {
                    Some(JsonValue::String(s)) => s.clone(),
                    Some(JsonValue::Number(n)) => n.to_string(),
                    Some(JsonValue::Bool(b)) => if *b { "True" } else { "False" }.to_string(),
                    _ => "None".to_string(),
                };
                synthetic_row.insert("id".to_string(), JsonValue::String(eid_str));
                if let Some(kn) = ekind.get("name") {
                    synthetic_row.insert("name".to_string(), kn.clone());
                }
                if let Some(kc) = ekind.get("categories") {
                    synthetic_row.insert("categories".to_string(), kc.clone());
                }
                let mut extra = Map::new();
                extra.insert("hours".to_string(), JsonValue::Array(hours_arr));
                extra.insert(
                    "eventDay".to_string(),
                    JsonValue::Number(Number::from(eday)),
                );
                extra.insert(
                    "booked".to_string(),
                    eobj.get("booked")
                        .cloned()
                        .unwrap_or_else(|| JsonValue::Number(Number::from(0))),
                );
                opportunities.push(make_place(
                    &JsonValue::Object(synthetic_row),
                    "event",
                    extra,
                ));
            }
        }

        let mut employees: HashMap<String, u32> = HashMap::new();
        if let Some(emps) = save.root_prop("EmployeeInstances") {
            for p in save.items(emps) {
                if p.tag == TAG_OBJ
                    && let Some(id) = save
                        .get_prop_by_name(p.payload, "id")
                        .and_then(|v| save.value_as_str(v))
                {
                    employees.insert(id.to_string(), p.payload);
                }
            }
        }
        let mut vehicles: HashMap<String, (u32, String)> = HashMap::new();
        for field in ["VehicleInstances", "privateDriverVehicleInstances"] {
            if let Some(fv) = save.root_prop(field) {
                for p in save.items(fv) {
                    if p.tag == TAG_OBJ
                        && let Some(id) = save
                            .get_prop_by_name(p.payload, "id")
                            .and_then(|v| save.value_as_str(v))
                    {
                        let vtype = save
                            .get_prop_by_name(p.payload, "vehicleTypeName")
                            .and_then(|v| save.value_as_str(v))
                            .unwrap_or("")
                            .to_string();
                        vehicles.insert(id.to_string(), (p.payload, vtype));
                    }
                }
            }
        }
        let mut spaces: HashMap<String, String> = HashMap::new();
        if let Some(sp) = state_val
            .get("commissary")
            .and_then(|c| c.get("spaces"))
            .and_then(|s| s.as_array())
        {
            for p in sp {
                if let (Some(vid), Some(cid)) = (
                    p.get("vehicleId").and_then(|v| v.as_str()),
                    p.get("commissaryId").and_then(|v| v.as_str()),
                ) {
                    spaces.insert(vid.to_string(), cid.to_string());
                }
            }
        }
        let revisions = snapshot
            .and_then(|s| s.get("routeRevisions"))
            .and_then(|r| r.as_object());
        let numbers = state_val.get("vehicleNumbers").and_then(|v| v.as_array());
        if let Some(sv_rows) = state_val.get("vehicles").and_then(|v| v.as_array()) {
            for row in sv_rows {
                let Some(ident) = row.get("vehicleId").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(&(phys_obj, ref vtype)) = vehicles.get(ident) else {
                    continue;
                };
                if !is_sf_vehicle(vtype) {
                    continue;
                }
                let kind = if vtype.ends_with("foodtruck") {
                    "truck"
                } else {
                    "cart"
                };
                let (schedule, route_status) =
                    match parse_schedule(row.get("schedule").unwrap_or(&JsonValue::Null)) {
                        Ok(s) => (s.unwrap_or(JsonValue::Null), "ready"),
                        Err(_) => (JsonValue::Null, "unavailable"),
                    };
                let kind_title = if kind == "truck" { "Truck" } else { "Cart" };
                let mut label = names.label(Some(vtype.as_str()), kind_title);
                let number = numbers.and_then(|arr| {
                    arr.iter().find_map(|n| {
                        let nobj = n.as_object()?;
                        if nobj.get("id").and_then(|v| v.as_str()) == Some(ident)
                            && nobj.get("kind").and_then(|v| v.as_str()) == Some(vtype.as_str())
                        {
                            let num = nobj.get("number").and_then(json_strict_int)?;
                            if num > 0 { Some(num) } else { None }
                        } else {
                            None
                        }
                    })
                });
                let of_kind = vehicles.values().filter(|(_, vt)| vt == vtype).count();
                if let Some(num) = number
                    && of_kind > 1
                {
                    label = format!("{label} {num}");
                }
                let position = save
                    .get_prop_by_name(phys_obj, "position")
                    .and_then(|v| extract_point_save(save, v))
                    .map(JsonValue::Object)
                    .unwrap_or(JsonValue::Null);
                let home = spaces
                    .get(ident)
                    .and_then(|cid| homes.get(cid))
                    .and_then(|h| h.clone())
                    .unwrap_or(JsonValue::Null);
                let mut crew_list = Vec::new();
                if let Some(crew_ids) = row.get("crew").and_then(|v| v.as_array()) {
                    for e in crew_ids {
                        let Some(eid) = e.as_str() else {
                            continue;
                        };
                        let (cname, exists) = if let Some(&emp_obj) = employees.get(eid) {
                            let n = save
                                .get_prop_by_name(emp_obj, "characterData")
                                .map(|v| save.deref(v))
                                .filter(|v| v.tag == TAG_OBJ)
                                .and_then(|v| save.get_prop_by_name(v.payload, "name"))
                                .and_then(|v| save.value_as_str(v))
                                .unwrap_or(eid);
                            (n.to_string(), true)
                        } else {
                            (eid.to_string(), false)
                        };
                        let mut cm = Map::new();
                        cm.insert("id".to_string(), JsonValue::String(eid.to_string()));
                        cm.insert("name".to_string(), JsonValue::String(cname));
                        cm.insert("exists".to_string(), JsonValue::Bool(exists));
                        crew_list.push(JsonValue::Object(cm));
                    }
                }
                let rev = revisions
                    .and_then(|r| r.get(ident))
                    .and_then(|v| v.as_str())
                    .map(|s| JsonValue::String(s.to_string()))
                    .unwrap_or(JsonValue::Null);
                let mut vout = Map::new();
                vout.insert("id".to_string(), JsonValue::String(ident.to_string()));
                vout.insert("name".to_string(), JsonValue::String(label));
                vout.insert("kind".to_string(), JsonValue::String(kind.to_string()));
                vout.insert("position".to_string(), position);
                vout.insert("home".to_string(), home);
                vout.insert("crew".to_string(), JsonValue::Array(crew_list));
                vout.insert("schedule".to_string(), schedule);
                vout.insert(
                    "routeStatus".to_string(),
                    JsonValue::String(route_status.to_string()),
                );
                vout.insert("routeRevision".to_string(), rev);
                out_vehicles.push(JsonValue::Object(vout));
            }
        }
    }

    opportunities.sort_by(|a, b| {
        let ka = a.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let kb = b.get("key").and_then(|v| v.as_str()).unwrap_or("");
        ka.cmp(kb)
    });
    out_vehicles.sort_by(|a, b| {
        let ia = a.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let ib = b.get("id").and_then(|v| v.as_str()).unwrap_or("");
        ia.cmp(ib)
    });

    let mut output = Map::new();
    output.insert(
        "status".to_string(),
        JsonValue::String(
            data.as_ref()
                .map(|d| d.status.clone())
                .unwrap_or_else(|| "absent".to_string()),
        ),
    );
    output.insert(
        "version".to_string(),
        data.as_ref()
            .and_then(|d| d.version.clone())
            .map(JsonValue::String)
            .unwrap_or(JsonValue::Null),
    );
    output.insert(
        "schemaVersion".to_string(),
        state
            .and_then(|s| s.get("schemaVersion"))
            .cloned()
            .unwrap_or(JsonValue::Null),
    );
    output.insert("day".to_string(), JsonValue::Number(Number::from(today)));
    output.insert(
        "weekday".to_string(),
        JsonValue::Number(Number::from((today - 1).rem_euclid(7))),
    );
    output.insert(
        "minute".to_string(),
        JsonValue::Number(Number::from((hour * 60.0 + minute) as i64)),
    );
    output.insert("gameSpeed".to_string(), game_speed);
    output.insert(
        "travelBasis".to_string(),
        JsonValue::String(travel_basis.to_string()),
    );
    output.insert(
        "rules".to_string(),
        published.get("rules").cloned().unwrap_or(JsonValue::Null),
    );
    output.insert("vehicles".to_string(), JsonValue::Array(out_vehicles));
    output.insert("opportunities".to_string(), JsonValue::Array(opportunities));
    output.insert(
        "stopLocations".to_string(),
        normalize_stop_locations(Some(stops)),
    );
    JsonValue::Object(output)
}
