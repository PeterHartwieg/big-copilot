use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::{Map, Value as JsonValue};

use crate::economy::{self, EconomyContext};
use crate::facts;
use crate::mods::{self, Calendar, EeRecords};
use crate::save::Save;
use crate::street_food::{self, StreetFoodData};

use super::util::rent_estimate;

#[derive(Clone, Debug, Default)]
pub struct StaticData {
    pub buildings: BTreeMap<(String, i64), JsonValue>,
    pub demand_curves: JsonValue,
    pub item_prices: JsonValue,
    pub store_rules: JsonValue,
    pub street_food_rules: JsonValue,
    pub street_food_stops: JsonValue,
}

impl StaticData {
    pub fn from_dir(dir: &Path) -> Self {
        let read_str = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        Self::from_json_strs(
            read_str("ba_buildings.json").as_deref(),
            read_str("ba_demand_curves.json").as_deref(),
            read_str("ba_item_prices.json").as_deref(),
            read_str("ba_store_rules.json").as_deref(),
            read_str("ba_street_food_rules.json").as_deref(),
            read_str("ba_street_food_stops.json").as_deref(),
        )
    }

    pub fn from_json_strs(
        buildings_raw: Option<&str>,
        demand_curves_raw: Option<&str>,
        item_prices_raw: Option<&str>,
        store_rules_raw: Option<&str>,
        sf_rules_raw: Option<&str>,
        sf_stops_raw: Option<&str>,
    ) -> Self {
        let mut buildings = BTreeMap::new();
        if let Some(raw) = buildings_raw
            && let Ok(JsonValue::Array(rows)) = serde_json::from_str::<JsonValue>(raw)
        {
            for r in rows {
                if let (Some(s), Some(n)) = (
                    r.get("s").and_then(|v| v.as_str()),
                    r.get("n").and_then(|v| v.as_i64()),
                ) {
                    buildings.insert((s.to_string(), n), r);
                }
            }
        }

        let demand_curves = demand_curves_raw
            .and_then(|raw| serde_json::from_str::<JsonValue>(raw).ok())
            .map(|loaded| {
                let mut m = Map::new();
                m.insert(
                    "types".to_string(),
                    loaded
                        .get("types")
                        .filter(|v| v.is_object())
                        .cloned()
                        .unwrap_or_else(|| JsonValue::Object(Map::new())),
                );
                m.insert(
                    "items".to_string(),
                    loaded
                        .get("items")
                        .filter(|v| v.is_object())
                        .cloned()
                        .unwrap_or_else(|| JsonValue::Object(Map::new())),
                );
                JsonValue::Object(m)
            })
            .unwrap_or_else(|| {
                let mut m = Map::new();
                m.insert("types".to_string(), JsonValue::Object(Map::new()));
                m.insert("items".to_string(), JsonValue::Object(Map::new()));
                JsonValue::Object(m)
            });

        let item_prices = item_prices_raw
            .and_then(|raw| serde_json::from_str::<JsonValue>(raw).ok())
            .map(|loaded| {
                let mut m = Map::new();
                for k in ["items", "materials", "takeover"] {
                    m.insert(
                        k.to_string(),
                        loaded
                            .get(k)
                            .filter(|v| v.is_object())
                            .cloned()
                            .unwrap_or_else(|| JsonValue::Object(Map::new())),
                    );
                }
                JsonValue::Object(m)
            })
            .unwrap_or_else(|| {
                let mut m = Map::new();
                for k in ["items", "materials", "takeover"] {
                    m.insert(k.to_string(), JsonValue::Object(Map::new()));
                }
                JsonValue::Object(m)
            });

        let store_rules = store_rules_raw
            .and_then(|raw| serde_json::from_str::<JsonValue>(raw).ok())
            .filter(|v| v.is_object())
            .unwrap_or_else(|| JsonValue::Object(Map::new()));

        let street_food_rules = sf_rules_raw
            .and_then(|raw| serde_json::from_str::<JsonValue>(raw).ok())
            .filter(|v| v.is_object())
            .unwrap_or_else(|| JsonValue::Object(Map::new()));

        let street_food_stops = sf_stops_raw
            .and_then(|raw| serde_json::from_str::<JsonValue>(raw).ok())
            .filter(|v| v.is_object())
            .unwrap_or_else(|| JsonValue::Object(Map::new()));

        Self {
            buildings,
            demand_curves,
            item_prices,
            store_rules,
            street_food_rules,
            street_food_stops,
        }
    }

    pub fn resolved_buildings(&self, save: &Save) -> BTreeMap<(String, i64), JsonValue> {
        facts::resolve(save, &self.buildings)
    }
}

pub struct ModRules {
    pub detected: JsonValue,
    pub economy: EconomyContext,
    pub capabilities_val: JsonValue,
    pub buildings: BTreeMap<(String, i64), JsonValue>,
    pub occupancy_val: Option<JsonValue>,
    pub occupancy_records: Option<EeRecords>,
    pub seasons_cal: Option<Calendar>,
    pub street_food_val: Option<StreetFoodData>,
    pub street_food_days_val: Vec<JsonValue>,
    pub footfall_map: HashMap<(String, i64), JsonValue>,
}

impl ModRules {
    pub fn new(save: &Save, static_data: &StaticData) -> Self {
        let detected = mods::detect(save);
        let economy = economy::context(save);
        let capabilities_val = mods::capabilities_with_context(save, &economy);
        let buildings = static_data.resolved_buildings(save);
        let occupancy_val = if detected.get("economyExpansion").is_some() {
            mods::ee_inputs(save, &buildings, |row| {
                rent_estimate(row, None, false).map(|v| v as f64)
            })
        } else {
            None
        };
        let occupancy_records = mods::ee_records(save);
        let seasons_cal = mods::seasons(save);
        let street_food_val = street_food::read(save);
        let street_food_days_val = street_food::days(save);
        let footfall_map = economy.footfall(save).into_iter().collect();
        Self {
            detected,
            economy,
            capabilities_val,
            buildings,
            occupancy_val,
            occupancy_records,
            seasons_cal,
            street_food_val,
            street_food_days_val,
            footfall_map,
        }
    }

    pub fn detect(&self) -> &JsonValue {
        &self.detected
    }

    pub fn capabilities(&self) -> &JsonValue {
        &self.capabilities_val
    }

    pub fn occupancy(&self) -> Option<&JsonValue> {
        self.occupancy_val.as_ref()
    }

    pub fn office_capacity(
        &self,
        save: &Save,
        addr: (&str, i64),
        business_type: &str,
        capacity: i64,
    ) -> i64 {
        mods::ee_office_capacity(save, addr, business_type, capacity)
    }

    pub fn vehicle_prices(
        &self,
        save: &Save,
        motor: &BTreeMap<String, f64>,
        non_motor: &[String],
    ) -> (BTreeMap<String, f64>, bool) {
        mods::vehicle_prices(save, motor, non_motor)
    }

    pub fn sales_ratio(&self, ratio: f64, item: &str, day: i64) -> f64 {
        if let Some(ref cal) = self.seasons_cal {
            mods::sales_ratio(ratio, item, Some(cal), day)
        } else {
            ratio
        }
    }

    pub fn is_commissary_expense(&self, key: &str) -> bool {
        key == street_food::COMMISSARY_EXPENSE
    }

    pub fn report(&self, provider: &str) -> Option<&JsonValue> {
        self.economy.report(provider)
    }

    pub fn module_status(&self, provider: &str, name: &str) -> &str {
        self.economy.module_status(provider, name)
    }

    pub fn data(&self, provider: &str, name: &str) -> Option<&JsonValue> {
        self.economy.data(provider, name)
    }

    pub fn planner(&self, save: &Save) -> Option<JsonValue> {
        self.economy.planner(save)
    }

    pub fn tables(
        &self,
        save: &Save,
        rules: &JsonValue,
        prices: &JsonValue,
    ) -> (JsonValue, JsonValue) {
        self.economy.tables(save, rules, prices)
    }

    pub fn price_unavailable(&self, save: &Save, identifiers: &[String]) -> Vec<String> {
        self.economy.price_unavailable(save, identifiers)
    }

    pub fn deduction(&self, label: &str) -> Option<String> {
        self.economy.deduction(label)
    }

    pub fn promotion(&self, save: &Save, addr: (&str, i64), own: i64) -> Option<i64> {
        self.economy.promotion(save, addr, own)
    }

    pub fn city_amount(&self, amount: f64) -> Option<f64> {
        self.economy.city_amount(amount, false)
    }

    pub fn outside(&self, addr: Option<(&str, i64)>) -> Option<JsonValue> {
        self.economy.outside(addr)
    }

    pub fn closures(&self, addr: (&str, i64)) -> Option<Vec<JsonValue>> {
        self.economy.closures(addr)
    }

    pub fn native_economy<'a>(&self, save: &'a Save, name: &str) -> Option<&'a Vec<JsonValue>> {
        facts::native_economy(save.facts.as_ref(), name)
    }

    pub fn address(row: &JsonValue) -> Option<(String, i64)> {
        let addr = row.get("address")?.as_object()?;
        let st = addr.get("street")?.as_str()?.to_string();
        let num = addr.get("number")?.as_i64()?;
        Some((st, num))
    }

    pub fn amount(value: &JsonValue) -> Result<f64, String> {
        facts::catalogue_amount(value)
    }
}
