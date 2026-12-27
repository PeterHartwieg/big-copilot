use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Number, Value as JsonValue};

use crate::mods;
use crate::msg::{WEEKDAYS, tok};
use crate::save::arena::{Save, TAG_F32, TAG_F64, TAG_I32, TAG_I64, TAG_OBJ};
use crate::save::names::{Names, plain_slug_text};

use super::data::ModRules;

pub const VERIFIED_BUILD: i64 = 3682;
pub const MIN_BUILD: i64 = 3540;
pub const HOOD_PREFIX: &str = "ba:neighborhood_";
pub const PIER_STREET: &str = "ba:street_pier";
pub const IMPORTER_TEXT: &str = "importertypename_";
pub const IMPORTER_HEAD: &str = "ba:importertypename_";
pub const EMPTY_TYPE: &str = "ba:businesstype_empty";
pub const PAPER_BAG: &str = "ba:itemname_paperbag";
pub const SERVICE_SKILL: &str = "ba:skill_customerservice";
pub const CLEANING_SKILL: &str = "ba:skill_cleaning";
pub const CLEANING_SHIFT: i64 = 0;
pub const STATION_SHIFT: i64 = 1;
pub const OFFICE_POST_RATE: i64 = 1;
pub const COMPUTER_GROUP_HELP: &str = "help_ba:itemname_computergroup_content";
pub const STOCK_COVER_DAYS: i64 = 7;
pub const UNIFORM_DEMAND: &str = "ba:customerdemand_employeeuniforms";
pub const IDLE_WEEKS: f64 = 4.0;
pub const IDLE_UNITS: i64 = 500;
pub const DEAD_UNITS: i64 = 1000;
pub const MATERIAL_SHARE: f64 = 0.005;
pub const MATERIAL_FLOOR: f64 = 500.0;
pub const NEW_SITE_DAYS: i64 = 7;
pub const MIN_TRADE_DAYS: usize = 5;
pub const GRAPH_MIN_STOCK: f64 = 100.0;
pub const HYPE_BASELINE_DAYS: usize = 3;
pub const TREND_MIN_DAYS: i64 = 14;
pub const TREND_MOVE: f64 = 0.15;
pub const PROMOTION_CAP: i64 = 100;
pub const PROMOTION_GAP: i64 = 10;
pub const RHYTHM_MIN_DAYS: usize = 10;
pub const RHYTHM_MIN_WEEKS: usize = 2;
pub const RHYTHM_MAX_STEP: f64 = 1.6;
pub const RHYTHM_RECENT_DAYS: i64 = 28;
pub const FIT_NOISE: f64 = 0.01;
pub const FIT_TIGHT: f64 = 0.05;
pub const FIT_FLOOR: f64 = 5.0;
pub const COVER_NOISE_DAYS: f64 = 0.5;
pub const SHIPPED_WINDOW: i64 = 7;
pub const DELIVERY_LOG_SIZE: usize = 60;
pub const PRICE_DAYS: usize = 7;
pub const SHIPPED_MIN_DAYS: usize = 3;
pub const LINE_STARVED: f64 = 0.75;
pub const FEED_SETTLED: f64 = 0.7;
pub const FEED_SLACK: f64 = 0.02;
pub const LIMIT_SLACK: f64 = 0.25;
pub const PILE_DAYS: f64 = 3.0;
pub const STAFF_HOURS: f64 = 168.0;
pub const STAFF_CRITICAL: f64 = 0.5;
pub const WS_PREFIX: &str = "ba:factoryworkstationtype_";
pub const SUPPLY_MARGIN: f64 = 0.15;
pub const SUPPLY_ROUND_TO: i64 = 10;
pub const WHOLESALE_HOUR: i64 = 8;
pub const LASTS_WEEK: f64 = 7.0;
pub const LASTS_CAP: f64 = 60.0;
pub const RENT_TRAFFIC_OFFSET: f64 = 30.0;
pub const RENT_OFFICE_FACTOR: f64 = 1.033;
pub const DEPOSIT_ROUNDING: f64 = 10.0;
pub const DEPOSIT_MIN_FACTOR: f64 = 30.0;
pub const DEPOSIT_MAX_FACTOR: f64 = 300.0;
pub const DEPOSIT_TRANSACTION: &str = "ba:transaction_deposit";
pub const DAYS_PER_YEAR: i64 = 60;
pub const SIZING_MODES: [&str; 2] = ["cap", "dem"];
pub const INSTALL_FEE_PER_M2: i64 = 586;
pub const PLAN_HQ: &str = "ba:businesstype_headquarters";
pub const WORK_COMPUTER_FLAG: i64 = 8_388_608;
pub const FURNITURE_DELIVERY_FEE: i64 = 250;
pub const FACTORY_TRUCK: &str = "ba:vehicletype_freighttruckt1";
pub const DEPOT_VAN: &str = "ba:vehicletype_deliverytruck";
pub const PALLET_SHELF: &str = "ba:itemname_palletshelf";
pub const PALLET_SHELF_BOXES: i64 = 60;
pub const DRIVER_DAY_HOURS: f64 = 5.7;
pub const HQ_WEEK_HOURS: i64 = 40;

pub const PAYLOAD_KEYS: [&str; 44] = [
    "meta",
    "mods",
    "kpi",
    "daily",
    "businesses",
    "ownedBuildings",
    "homes",
    "products",
    "staff",
    "loans",
    "supply",
    "rhythm",
    "market",
    "premises",
    "chains",
    "payback",
    "openStore",
    "openFactory",
    "trends",
    "hypeExposure",
    "hours",
    "hourFindings",
    "staffing",
    "factoryStaffing",
    "officeStaffing",
    "candidates",
    "hiring",
    "plan",
    "names",
    "skillNames",
    "marketingAgencies",
    "cashFlow",
    "ledgerDays",
    "alerts",
    "minor",
    "alertsDemand",
    "goals",
    "rivalry",
    "rivalIntel",
    "realEstateCounts",
    "realEstate",
    "sitesGone",
    "wholesale",
    "streetFood",
];

pub const HOOD_LABELS: [(&str, &str); 7] = [
    ("ba:neighborhood_midtown", "Midtown"),
    ("ba:neighborhood_hellskitchen", "Hell's Kitchen"),
    ("ba:neighborhood_murrayhill", "Murray Hill"),
    ("ba:neighborhood_lowermanhattan", "Lower Manhattan"),
    ("ba:neighborhood_garmentdistrict", "Garment District"),
    ("ba:neighborhood_industrycity", "Industry City"),
    ("ba:neighborhood_thehamptons", "The Hamptons"),
];

pub const IMPORTERS: [(i64, &str, &str); 8] = [
    (1, "jetcargo", "Jet Cargo Imports"),
    (2, "seaside", "Seaside Internationals"),
    (3, "unitedocean", "United Ocean Import"),
    (4, "bluestone", "Bluestone Imports"),
    (6, "lunartide", "Lunar Tide Shipments"),
    (7, "maritimefreight", "Maritime Freight Line"),
    (8, "aquaticbay", "Aquatic Bay Cargo"),
    (9, "globalharvest", "Global Harvest Traders"),
];

pub const RETAIL_TYPES: [&str; 16] = [
    "ba:businesstype_bookstore",
    "ba:businesstype_cinema",
    "ba:businesstype_clothingstore",
    "ba:businesstype_coffeeshop",
    "ba:businesstype_electronicsstore",
    "ba:businesstype_fastfoodrestaurant",
    "ba:businesstype_florist",
    "ba:businesstype_fruitandvegetablestore",
    "ba:businesstype_giftshop",
    "ba:businesstype_gym",
    "ba:businesstype_hairdresser",
    "ba:businesstype_jewelrystore",
    "ba:businesstype_liquorstore",
    "ba:businesstype_nightclub",
    "ba:businesstype_supermarket",
    "ba:businesstype_theater",
];

pub const ISSUED_ITEMS: [&str; 2] = ["ba:itemname_cinematicket", "ba:itemname_theaterticket"];

pub const OFFICE_TYPES: [&str; 5] = [
    "ba:businesstype_eventplanningagency",
    "ba:businesstype_graphicdesigner",
    "ba:businesstype_lawfirm",
    "ba:businesstype_travelagency",
    "ba:businesstype_webdevelopmentagency",
];

pub const OVERHEAD_TYPES: [&str; 3] = [
    "ba:businesstype_headquarters",
    "ba:businesstype_warehouse",
    "ba:businesstype_distributioncenter",
];

pub const COST_CENTRE_TYPES: [&str; 6] = [
    "ba:businesstype_headquarters",
    "ba:businesstype_warehouse",
    "ba:businesstype_distributioncenter",
    "ba:businesstype_factory",
    "ba:businesstype_foodfactory",
    "ba:businesstype_electronicsfactory",
];

pub const OFFICE_SKILLS: [&str; 10] = [
    "ba:skill_lawyer",
    "ba:skill_purchasingagent",
    "ba:skill_logisticsmanager",
    "ba:skill_programmer",
    "ba:skill_hrmanager",
    "ba:skill_graphicdesigner",
    "ba:skill_headhunter",
    "ba:skill_travelagent",
    "ba:skill_eventplanner",
    "ba:skill_pricingmanager",
];

pub const MARKETING_TYPES: [(&str, i64, i64); 6] = [
    ("SmallInternet", 100, 20),
    ("MediumInternet", 250, 40),
    ("LargeInternet", 500, 60),
    ("SmallBillboard", 500, 100),
    ("MediumBillboard", 2500, 250),
    ("LargeBillboard", 6000, 600),
];

pub const RECIPE_ITEMS: [(&str, &str); 62] = [
    ("Vqbpzomo9k67pEjqY+aXag==", "ba:itemname_apple"),
    ("AKSV3auI1UySifPRajzUhQ==", "ba:itemname_banana"),
    ("LScSWfyqVU+2BYQazKeF6g==", "ba:itemname_beer"),
    ("N70Uz8bJ+0aByOA4lGaf6w==", "ba:itemname_bottleofwine"),
    ("sicETTel+UWhOqmjeOsvg==", "ba:itemname_burger"),
    ("GlhBaNljg0Oq4xtZhGXgWw==", "ba:itemname_carrot"),
    ("zaHExU1rEqMKnESC27yhw==", "ba:itemname_cheapflower"),
    ("w5GONqSNk63hwRC+mcKKw==", "ba:itemname_cheapgift"),
    ("HwB9e2WlA0C40se8zQehSw==", "ba:itemname_cheapjewelry"),
    ("2ovCFgDUpUaXYWlwGNBA9w==", "ba:itemname_cheeseplatter"),
    ("spcAv9c2SU2D88vyBHT0iA==", "ba:itemname_cigar"),
    ("SAgLVvhYkUaeLryoFEtneQ==", "ba:itemname_cigarette"),
    (
        "vVvk67SwE0uGGv5fIFdfwQ==",
        "ba:itemname_classiccheapfemaleclothing",
    ),
    (
        "adOIn3ReSUaZtmeMVOJg1A==",
        "ba:itemname_classiccheapmaleclothing",
    ),
    (
        "xKnvtsotTE6OgAYki+7pKA==",
        "ba:itemname_classicexpensivefemaleclothing",
    ),
    (
        "dUXBvSJiU0KNFDdrLVMpg==",
        "ba:itemname_classicexpensivemaleclothing",
    ),
    ("UnFkOENySk2hnZTdhlEPpg==", "ba:itemname_cottoncandy"),
    ("P+91dxSpz0OKelineyYEuA==", "ba:itemname_croissant"),
    ("Rvh1C8xMXESQqWKUQSCWOQ==", "ba:itemname_cupcake"),
    ("3yNOkxHO9E27pHTF0YMy8g==", "ba:itemname_cupofcoffee"),
    ("W9bsOTPSikSpfETFfpNH0A==", "ba:itemname_cupoftea"),
    ("vgwf6RZdUkW9MLRrCJ2hkA==", "ba:itemname_donut"),
    ("IQ4tC7CP9k+Wopyn0nbSA==", "ba:itemname_earbuds01"),
    ("+jtEirIs2kOlRwbuagYx8A==", "ba:itemname_energydrink"),
    ("0qFyC0Rp1U60SX2LwuGkPg==", "ba:itemname_expensiveflower"),
    ("YgXlaycnnUSE4szw6I9qiA==", "ba:itemname_expensivegift"),
    ("RioodCXVJ0uweKLPcaRqCg==", "ba:itemname_expensivejewelry"),
    ("nhhtNIgicEqvIvXIhAQrRA==", "ba:itemname_frenchfries"),
    ("5l2skel6LEiY8GGwB3of5Q==", "ba:itemname_freshfood"),
    ("LoeDjBhY9UuQEPZMEV6Kg==", "ba:itemname_frozenfood"),
    ("tF96CwCLMUSHXzvmsiQfKA==", "ba:itemname_haircareproduct"),
    ("buvcJRWqukKvDtwZVXyR6g==", "ba:itemname_headphones01"),
    ("74dgjcxcn0OR0ow3QJK17g==", "ba:itemname_hotdog"),
    ("tKUNVlztSEKQc9xc8sAB2Q==", "ba:itemname_icecream"),
    ("La6MjfmikuX09StO8lrJA==", "ba:itemname_kabob"),
    ("7+PPDCxINEWrWZm45OX14w==", "ba:itemname_lettuce"),
    ("iCfnLPkwnkiYKcatlxDfw==", "ba:itemname_limitededitionbook"),
    ("teJUZQgihU2Lw5eFGL8bYQ==", "ba:itemname_margarita"),
    ("XMndnWD5o0SgWbgdUecVw==", "ba:itemname_martini"),
    (
        "i7Bt1uozD0KhiKPIVvYYJw==",
        "ba:itemname_moderncheapfemaleclothing",
    ),
    (
        "PqztEZTuVEyfrK5vDJJJ1w==",
        "ba:itemname_moderncheapmaleclothing",
    ),
    (
        "GITZ2ncOGUaNEesypJrLcA==",
        "ba:itemname_modernexpensivefemaleclothing",
    ),
    (
        "+YCYRm8Ct0eqxFBFD1+2g==",
        "ba:itemname_modernexpensivemaleclothing",
    ),
    ("T4wN5+QR6ESpDVZRWvHdBg==", "ba:itemname_motivationalbook"),
    ("3ItGMbz99kiYApVBzNOx5Q==", "ba:itemname_novel"),
    ("bP2tJxM8mkO+wCyz0qvJQ==", "ba:itemname_paperbag"),
    ("1gihrgudU2ONQuPlFWdiw==", "ba:itemname_pear"),
    ("JRzqjt5DnE6AqblYhUZs+g==", "ba:itemname_picturebook"),
    ("W7mF6tcfU28s1cul1SyQA==", "ba:itemname_pizza"),
    ("6YfCHfTegUOawi8oiLevkw==", "ba:itemname_popcorn"),
    ("cz8s5vseE+IgGDln04aA==", "ba:itemname_salad"),
    ("Rp2iltH7ykyu6MuGVL1sEw==", "ba:itemname_slushi"),
    ("D6O7ZfRxEalvxUZn9oRKg==", "ba:itemname_smartphone1"),
    ("Ed0LZCclVUuWAFXFCbHPww==", "ba:itemname_smartphone2"),
    ("GDEE2bJ1wUW1bjVasjoUqA==", "ba:itemname_smartwatch1"),
    ("mFpiOPcgFUKtjFu2TYBUCg==", "ba:itemname_smartwatch2"),
    ("0VvgxdL5d0u9CVp4UM9S8g==", "ba:itemname_sodacan"),
    ("bUTw1MMrkkGI+pMiomsfWw==", "ba:itemname_technicalmanual"),
    ("qBJy9M6lzUOH1e5CE9F9oA==", "ba:itemname_tomato"),
    ("19B3VRBISkCOnEKtMQf7w==", "ba:itemname_umbrella"),
    ("6FwXLAY4S0qEWikfkkX5iQ==", "ba:itemname_whisky"),
    ("kg12iT+IjUKGsAvUFMFlCg==", "ba:itemname_youngnovel"),
];

pub const HOUSE_RULES: [(&str, &str, &str, f64, bool, &str); 10] = [
    (
        "marketPriceMultiplier",
        "Public prices",
        "×",
        0.7,
        true,
        "cost of wholesale and imported goods, hospital fees and the like",
    ),
    (
        "employeeHourlySalaryMultiplier",
        "Employee hourly salary",
        "×",
        0.7,
        true,
        "what staff cost an hour",
    ),
    (
        "bankInterestMultiplier",
        "Bank interest",
        "×",
        0.7,
        true,
        "interest on loans and investments",
    ),
    (
        "rivalsDifficultyMultiplier",
        "Rival attacks",
        "×",
        1.0,
        true,
        "severity of rival attacks; 0 switches them off entirely",
    ),
    (
        "baseCustomerPromotionMultiplier",
        "Base customer promotion",
        "×",
        0.55,
        false,
        "base level of customers without traffic or marketing",
    ),
    (
        "exportMultiplier",
        "Export price",
        "×",
        0.65,
        false,
        "what exporters pay for factory-made goods",
    ),
    (
        "sellingMultiplier",
        "Resale value",
        "×",
        0.75,
        false,
        "share of an item's or vehicle's value received when selling it",
    ),
    (
        "wholesaleUrgentFeeMultiplier",
        "Wholesale urgent fee",
        "×",
        0.2,
        true,
        "surcharge for rushing a wholesale order",
    ),
    (
        "importerUrgentFeeMultiplier",
        "Importer urgent fee",
        "×",
        0.75,
        true,
        "surcharge for rushing an import",
    ),
    (
        "taxPercentage",
        "Tax rate",
        "%",
        5.0,
        true,
        "annual rate from the IRS",
    ),
];

pub fn recipe_item_by_id(rid: &str) -> Option<&'static str> {
    RECIPE_ITEMS
        .iter()
        .find(|(k, _)| *k == rid)
        .map(|(_, v)| *v)
}

pub fn is_retail_type(slug: &str) -> bool {
    RETAIL_TYPES.contains(&slug)
}

pub fn is_office_type(slug: &str) -> bool {
    OFFICE_TYPES.contains(&slug)
}

pub fn is_overhead_type(slug: &str) -> bool {
    OVERHEAD_TYPES.contains(&slug)
}

pub fn is_cost_centre_type(slug: &str) -> bool {
    COST_CENTRE_TYPES.contains(&slug)
}

pub fn is_venue_type(slug: &str) -> Option<&'static str> {
    match slug {
        "ba:businesstype_cinema" => Some("cinema"),
        "ba:businesstype_theater" => Some("theater"),
        _ => None,
    }
}

pub fn station_skills(item: &str) -> Option<&'static [&'static str]> {
    match item {
        "ba:itemname_automatedbakingmachine"
        | "ba:itemname_bottlingmachine"
        | "ba:itemname_consumergoodsassemblymachine"
        | "ba:itemname_foodassemblymachine"
        | "ba:itemname_hydroponicplanter"
        | "ba:itemname_industrialblendingmachine"
        | "ba:itemname_industrialsewingmachine"
        | "ba:itemname_kilnmachine"
        | "ba:itemname_lasercuttingmachine"
        | "ba:itemname_polishingmachine" => Some(&["ba:skill_factoryworker"]),
        "ba:itemname_boothcostume" | "ba:itemname_boothlighting" | "ba:itemname_boothsound" => {
            Some(&["ba:skill_stagecrew"])
        }
        "ba:itemname_boothprojection" => Some(&["ba:skill_projectionist"]),
        "ba:itemname_boothticket"
        | "ba:itemname_cashregister"
        | "ba:itemname_checkoutcounterleft"
        | "ba:itemname_checkoutcounterright"
        | "ba:itemname_coatcheckleft"
        | "ba:itemname_coatcheckright"
        | "ba:itemname_concessionsstandregister" => Some(&["ba:skill_customerservice"]),
        "ba:itemname_cleaningstation" => Some(&["ba:skill_cleaning"]),
        "ba:itemname_computer"
        | "ba:itemname_desktopcomputer"
        | "ba:itemname_gamingcomputer"
        | "ba:itemname_laptop" => Some(&OFFICE_SKILLS),
        "ba:itemname_djbooth" => Some(&["ba:skill_dj"]),
        "ba:itemname_dressingroom" => Some(&["ba:skill_actor"]),
        "ba:itemname_fitnessplanningboard" => Some(&["ba:skill_gymtrainer"]),
        "ba:itemname_hairdresserchair"
        | "ba:itemname_hairdresserchairmodern"
        | "ba:itemname_hairdresserheadwash" => Some(&["ba:skill_hairstylist"]),
        "ba:itemname_securityguardlocker" => Some(&["ba:skill_securityguard"]),
        _ => None,
    }
}

pub fn all_station_skills_sorted() -> Vec<&'static str> {
    let mut set: BTreeSet<&'static str> = BTreeSet::new();
    for s in OFFICE_SKILLS {
        set.insert(s);
    }
    for s in [
        "ba:skill_factoryworker",
        "ba:skill_stagecrew",
        "ba:skill_projectionist",
        "ba:skill_customerservice",
        "ba:skill_cleaning",
        "ba:skill_dj",
        "ba:skill_actor",
        "ba:skill_gymtrainer",
        "ba:skill_hairstylist",
        "ba:skill_securityguard",
    ] {
        set.insert(s);
    }
    set.into_iter().collect()
}

#[inline]
pub fn ji(v: i64) -> JsonValue {
    JsonValue::Number(Number::from(v))
}

#[inline]
pub fn jf(v: f64) -> JsonValue {
    Number::from_f64(if v == 0.0 { 0.0 } else { v })
        .map(JsonValue::Number)
        .unwrap_or(JsonValue::Null)
}

#[inline]
pub fn jf_raw(v: f64) -> JsonValue {
    Number::from_f64(v)
        .map(JsonValue::Number)
        .unwrap_or(JsonValue::Null)
}

#[inline]
pub fn js(v: impl Into<String>) -> JsonValue {
    JsonValue::String(v.into())
}

#[inline]
pub fn jb(v: bool) -> JsonValue {
    JsonValue::Bool(v)
}

#[inline]
pub fn f32_val(x: f64) -> f64 {
    (x as f32) as f64
}

#[inline]
pub fn py_round_int(x: f64) -> i64 {
    if !x.is_finite() {
        return 0;
    }
    let r = x.round_ties_even();
    if r == 0.0 { 0 } else { r as i64 }
}

pub fn py_round(x: f64, ndigits: i32) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    if ndigits == 0 {
        return x.round_ties_even();
    }
    if ndigits < 0 {
        let scale = 10_f64.powi(-ndigits);
        return (x / scale).round_ties_even() * scale;
    }
    let neg = x.is_sign_negative();
    let ax = x.abs();
    let bits = ax.to_bits();
    let exp_bits = ((bits >> 52) & 0x7FF) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let (m, e): (u64, i32) = if exp_bits == 0 {
        (frac, 1 - 1023 - 52)
    } else {
        ((1u64 << 52) | frac, exp_bits - 1023 - 52)
    };
    if e >= 0 {
        return x;
    }
    let shift = (-e) as u32;
    if ndigits <= 15 {
        if shift >= 128 {
            return if neg { -0.0 } else { 0.0 };
        }
        let scale = 10u128.pow(ndigits as u32);
        let num = (m as u128) * scale;
        let quot = num >> shift;
        let mask = (1u128 << shift) - 1;
        let rem = num & mask;
        let half = 1u128 << (shift - 1);
        let rounded = if rem > half || (rem == half && (quot & 1) == 1) {
            quot + 1
        } else {
            quot
        };
        if rounded == 0 {
            return if neg { -0.0 } else { 0.0 };
        }
        let val = if rounded <= (1u128 << 53) {
            (rounded as f64) / 10_f64.powi(ndigits)
        } else {
            let s = rounded.to_string();
            let nd = ndigits as usize;
            let dec = if s.len() <= nd {
                format!("0.{}{}", "0".repeat(nd - s.len()), s)
            } else {
                let split = s.len() - nd;
                format!("{}.{}", &s[..split], &s[split..])
            };
            dec.parse::<f64>().unwrap_or(ax)
        };
        return if neg { -val } else { val };
    }
    let scale = 10_f64.powi(ndigits);
    let r = (ax * scale).round_ties_even() / scale;
    if neg { -r } else { r }
}

#[inline]
pub fn money(x: f64) -> f64 {
    let r = py_round(x, 2);
    if r == 0.0 { 0.0 } else { r }
}

#[inline]
pub fn money_json(x: f64) -> JsonValue {
    jf_raw(py_round(x, 2))
}

pub fn configured_price(save: &Save, v: crate::save::Value) -> Option<f64> {
    if !matches!(v.tag, TAG_I32 | TAG_I64 | TAG_F32 | TAG_F64) {
        return None;
    }
    let f = save.value_as_f64(v)?;
    if f.is_finite() && f >= 0.0 {
        Some(py_round(f, 2))
    } else {
        None
    }
}

pub fn site_key(address: Option<&(String, i64)>) -> String {
    match address {
        Some((street, num)) => format!("{street}#{num}"),
        None => String::new(),
    }
}

pub fn site_key_ref(street: &str, num: i64) -> String {
    format!("{street}#{num}")
}

pub fn address_of(save: &Save, building_obj: u32) -> Option<(String, i64)> {
    let street = save.prop_str(building_obj, "StreetName")?;
    let num = save.prop_i64(building_obj, "StreetNumber")?;
    Some((street.to_string(), num))
}

pub fn weekday(day: i64) -> &'static str {
    WEEKDAYS[day.rem_euclid(7) as usize]
}

pub fn hood_key(row: Option<&JsonValue>) -> Option<String> {
    let h = row?.get("h")?.as_str()?;
    if h.is_empty() {
        None
    } else {
        Some(format!("{HOOD_PREFIX}{h}"))
    }
}

pub fn hood_label(key: Option<&str>, default: &str) -> String {
    let Some(k) = key else {
        return default.to_string();
    };
    if k.is_empty() {
        return default.to_string();
    }
    for (hk, label) in HOOD_LABELS {
        if hk == k {
            return label.to_string();
        }
    }
    plain_slug_text(k.strip_prefix(HOOD_PREFIX).unwrap_or(k))
}

pub fn importer_key(address: Option<&(String, i64)>) -> Option<String> {
    let (street, num) = address?;
    if street != PIER_STREET {
        return None;
    }
    IMPORTERS
        .iter()
        .find(|(n, _, _)| *n == *num)
        .map(|(_, ident, _)| format!("{IMPORTER_HEAD}{ident}"))
}

pub fn importer_name(names: &Names, address: Option<&(String, i64)>) -> String {
    if let Some(key) = importer_key(address) {
        let num = address.map(|(_, n)| *n).unwrap_or(0);
        let fallback = IMPORTERS
            .iter()
            .find(|(n, _, _)| *n == num)
            .map(|(_, _, label)| *label)
            .unwrap_or("");
        let english = names
            .locale
            .get(&key[3..])
            .filter(|s| !s.is_empty())
            .map(|s| s.as_str())
            .unwrap_or(fallback);
        return tok(Some(&key), Some(english));
    }
    names.addr(address.map(|(s, n)| (s.as_str(), *n)))
}

const NAME_PREFIXES: [&str; 6] = [
    "ba:itemname_",
    "ba:businesstype_",
    "ba:neighborhood_",
    "ba:factoryworkstationtype_",
    "ba:skill_",
    "ba:jobdemand_",
];

pub fn name_text(locale: &HashMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (k, v) in locale {
        if v.is_empty() {
            continue;
        }
        if NAME_PREFIXES.iter().any(|p| k.starts_with(p)) && !k.ends_with("_description") {
            out.insert(k.clone(), v.clone());
        } else if k.starts_with(IMPORTER_TEXT) {
            out.insert(format!("ba:{k}"), v.clone());
        }
    }
    out
}

pub fn game_names(names: &Names) -> Map<String, JsonValue> {
    let mut out = name_text(&names.locale);
    for (key, label) in HOOD_LABELS {
        out.entry(key.to_string())
            .or_insert_with(|| label.to_string());
    }
    for (_, ident, label) in IMPORTERS {
        out.entry(format!("{IMPORTER_HEAD}{ident}"))
            .or_insert_with(|| label.to_string());
    }
    let mut map = Map::new();
    for (k, v) in out {
        map.insert(k, JsonValue::String(v));
    }
    map
}

fn is_slug_char(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
}

fn parse_comma_int(s: &str) -> Option<i64> {
    let cleaned: String = s.chars().filter(|&c| c != ',').collect();
    cleaned.parse::<i64>().ok()
}

pub fn find_markdown_links(text: &str, prefix: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let needle = format!("]({prefix}");
    let mut pos = 0;
    while let Some(rel) = text[pos..].find(&needle) {
        let close_bracket = pos + rel;
        let slug_start = close_bracket + needle.len();
        let mut slug_end = slug_start;
        while slug_end < bytes.len() && is_slug_char(bytes[slug_end]) {
            slug_end += 1;
        }
        if slug_end > slug_start && slug_end < bytes.len() && bytes[slug_end] == b')' {
            if let Some(open_bracket) = text[..close_bracket].rfind('[') {
                let label = &text[open_bracket + 1..close_bracket];
                if !label.is_empty() && !label.contains(']') {
                    out.push((label.to_string(), text[slug_start..slug_end].to_string()));
                }
            }
            pos = slug_end + 1;
        } else {
            pos = slug_start;
        }
    }
    out
}

pub fn service_stations(names: &Names) -> HashMap<String, (String, i64)> {
    let mut out = HashMap::new();
    const STATION_MARKER: &str = "special *employee station* that requires employees with [";
    const CAP_MARKER: &str = "**Customer Capacity:**";
    for (key, text) in &names.locale {
        let Some(rest) = key.strip_prefix("help_") else {
            continue;
        };
        let Some(item_slug) = rest.strip_suffix("_content") else {
            continue;
        };
        let Some(after_item) = item_slug.strip_prefix("ba:itemname_") else {
            continue;
        };
        if after_item.is_empty() || !after_item.bytes().all(is_slug_char) {
            continue;
        }
        let Some(st_pos) = text.find(STATION_MARKER) else {
            continue;
        };
        let after_st = &text[st_pos + STATION_MARKER.len()..];
        let Some(mid) = after_st.find("](skill-") else {
            continue;
        };
        if after_st[..mid].contains(']') {
            continue;
        }
        let skill_tail = &after_st[mid + "](skill-".len()..];
        let skill_len = skill_tail.bytes().take_while(|&b| is_slug_char(b)).count();
        if skill_len == 0 || skill_tail.as_bytes().get(skill_len) != Some(&b')') {
            continue;
        }
        let skill = format!("ba:skill_{}", &skill_tail[..skill_len]);

        let Some(cap_pos) = text.find(CAP_MARKER) else {
            continue;
        };
        let after_cap = text[cap_pos + CAP_MARKER.len()..].trim_start();
        let cap_len = after_cap
            .bytes()
            .take_while(|&b| b.is_ascii_digit() || b == b',')
            .count();
        if cap_len == 0 {
            continue;
        }
        if let Some(cap) = parse_comma_int(&after_cap[..cap_len]) {
            out.insert(item_slug.to_string(), (skill, cap));
        }
    }
    out
}

pub fn station_roles(
    stations: &HashMap<String, (String, i64)>,
    names: Option<&Names>,
) -> HashMap<String, String> {
    let Some(names) = names else {
        return stations
            .iter()
            .map(|(slug, (skill, _))| (slug.clone(), skill.clone()))
            .collect();
    };
    let mut work: HashMap<String, HashMap<BTreeSet<String>, Vec<String>>> = HashMap::new();
    for (slug, (skill, _)) in stations {
        let text = names
            .locale
            .get(&format!("help_{slug}_content"))
            .map(|s| s.as_str())
            .unwrap_or("");
        let head = text.split("purchased from").next().unwrap_or("");
        let mut fees = BTreeSet::new();
        let needle = "](fees-";
        let bytes = head.as_bytes();
        let mut pos = 0;
        while let Some(rel) = head[pos..].find(needle) {
            let start = pos + rel + needle.len();
            let mut end = start;
            while end < bytes.len() && is_slug_char(bytes[end]) {
                end += 1;
            }
            if end > start && end < bytes.len() && bytes[end] == b')' {
                fees.insert(head[start..end].to_string());
                pos = end + 1;
            } else {
                pos = start;
            }
        }
        work.entry(skill.clone())
            .or_default()
            .entry(fees)
            .or_default()
            .push(slug.clone());
    }
    let mut out = HashMap::new();
    for (skill, groups) in work {
        let mut lists: Vec<Vec<String>> = groups.into_values().collect();
        for l in &mut lists {
            l.sort();
        }
        lists.sort_by(|a, b| a.first().cmp(&b.first()));
        for (rank, slugs) in lists.into_iter().enumerate() {
            let first = slugs[0].clone();
            for slug in slugs {
                if rank == 0 {
                    out.insert(slug, skill.clone());
                } else {
                    out.insert(slug, format!("{skill}|{first}"));
                }
            }
        }
    }
    out
}

pub fn requirement_roles(
    type_slug: Option<&str>,
    stations: &HashMap<String, (String, i64)>,
    store_rules: &JsonValue,
) -> HashMap<String, String> {
    let Some(ts) = type_slug else {
        return HashMap::new();
    };
    if is_venue_type(ts).is_none() {
        return HashMap::new();
    }
    let rules = store_rules
        .get("types")
        .and_then(|t| t.get(ts))
        .and_then(|t| t.get("rq"))
        .and_then(|r| r.as_array());
    let Some(rules) = rules else {
        return HashMap::new();
    };
    let mut groups: HashMap<String, BTreeSet<Vec<String>>> = HashMap::new();
    for req in rules {
        let mut by_skill: HashMap<String, Vec<String>> = HashMap::new();
        if let Some(items) = req.get("i").and_then(|v| v.as_array()) {
            for iv in items {
                if let Some(slug) = iv.as_str()
                    && let Some((skill, _)) = stations.get(slug)
                {
                    by_skill
                        .entry(skill.clone())
                        .or_default()
                        .push(slug.to_string());
                }
            }
        }
        for (skill, mut slugs) in by_skill {
            slugs.sort();
            groups.entry(skill).or_default().insert(slugs);
        }
    }
    let mut out = HashMap::new();
    for (skill, sets) in groups {
        for (rank, slugs) in sets.into_iter().enumerate() {
            let first = slugs[0].clone();
            for slug in slugs {
                out.entry(slug).or_insert_with(|| {
                    if rank == 0 {
                        skill.clone()
                    } else {
                        format!("{skill}|{first}")
                    }
                });
            }
        }
    }
    out
}

pub fn office_posts(names: &Names) -> HashSet<String> {
    let text = names
        .locale
        .get(COMPUTER_GROUP_HELP)
        .map(|s| s.as_str())
        .unwrap_or("");
    let options = match text.split_once("Options include:") {
        Some((_, right)) => right,
        None => "",
    };
    find_markdown_links(options, "furniture-")
        .into_iter()
        .map(|(_, slug)| format!("ba:itemname_{slug}"))
        .collect()
}

pub fn recipes(names: &Names) -> Map<String, JsonValue> {
    let mut out = Map::new();
    for key in &names.locale_order {
        let Some(text) = names.locale.get(key) else {
            continue;
        };
        if !(key.starts_with("help_recipes_") && key.ends_with("_content")) {
            continue;
        }
        let (head, tail) = match text.split_once("**Max Production Rate Per Hour:**") {
            Some((h, t)) => (h, t),
            None => (text.as_str(), ""),
        };
        let mut made: Option<(i64, String, String)> = None;
        for line in tail.lines() {
            let trimmed = match line.strip_prefix('*') {
                Some(rest) => rest.trim_start(),
                None => continue,
            };
            let num_len = trimmed
                .bytes()
                .take_while(|&b| b.is_ascii_digit() || b == b',')
                .count();
            if num_len == 0 {
                continue;
            }
            let after_num = trimmed[num_len..].trim_start();
            if !after_num.starts_with('[') {
                continue;
            }
            let links = find_markdown_links(after_num, "products-");
            if let Some((label, slug)) = links.into_iter().next()
                && after_num.starts_with(&format!("[{label}](products-{slug})"))
                && let Some(rate) = parse_comma_int(&trimmed[..num_len])
            {
                made = Some((rate, label, slug));
                break;
            }
        }
        let Some((rate, label, slug)) = made else {
            continue;
        };
        let workstation = find_markdown_links(head, "furniture-")
            .into_iter()
            .find_map(|(_, s)| s.strip_suffix("workstation").map(str::to_string));

        let mut ingredients = Vec::new();
        for line in head.lines() {
            let trimmed = match line.strip_prefix('*') {
                Some(rest) => rest.trim_start(),
                None => continue,
            };
            let num_len = trimmed
                .bytes()
                .take_while(|&b| b.is_ascii_digit() || b == b',')
                .count();
            if num_len == 0 {
                continue;
            }
            let after_num = trimmed[num_len..].trim_start();
            let after_x = match after_num
                .strip_prefix('X')
                .or_else(|| after_num.strip_prefix('x'))
            {
                Some(r) => r.trim_start(),
                None => continue,
            };
            if !after_x.starts_with('[') {
                continue;
            }
            let links = find_markdown_links(after_x, "products-");
            if let Some((iname, islug)) = links.into_iter().next()
                && after_x.starts_with(&format!("[{iname}](products-{islug})"))
                && let Some(amount) = parse_comma_int(&trimmed[..num_len])
            {
                let mut im = Map::new();
                im.insert("slug".to_string(), js(format!("ba:itemname_{islug}")));
                im.insert("item".to_string(), js(iname));
                im.insert("per".to_string(), ji(amount));
                ingredients.push(JsonValue::Object(im));
            }
        }

        let full_slug = format!("ba:itemname_{slug}");
        let mut rm = Map::new();
        rm.insert("slug".to_string(), js(full_slug.clone()));
        rm.insert("item".to_string(), js(label));
        rm.insert("out".to_string(), ji(rate));
        rm.insert(
            "workstation".to_string(),
            workstation.map(js).unwrap_or(JsonValue::Null),
        );
        rm.insert("ingredients".to_string(), JsonValue::Array(ingredients));
        out.insert(full_slug, JsonValue::Object(rm));
    }
    out
}

pub fn find_sells_header(text: &str) -> Option<(usize, usize)> {
    const A: &str = "Businesses of this type primarily sell:";
    const B: &str = "Businesses of this type can sell:";
    match (text.find(A), text.find(B)) {
        (Some(i), Some(j)) => {
            if i <= j {
                Some((i, i + A.len()))
            } else {
                Some((j, j + B.len()))
            }
        }
        (Some(i), None) => Some((i, i + A.len())),
        (None, Some(j)) => Some((j, j + B.len())),
        (None, None) => None,
    }
}

pub fn find_sold_links(block: &str) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    let bytes = block.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        let next_p = block[pos..].find("](products-").map(|d| (pos + d, true));
        let next_f = block[pos..].find("](fees-").map(|d| (pos + d, false));
        let next = match (next_p, next_f) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        };
        let Some((close_bracket, is_prod)) = next else {
            break;
        };
        let prefix_len = if is_prod {
            "](products-".len()
        } else {
            "](fees-".len()
        };
        let slug_start = close_bracket + prefix_len;
        let mut slug_end = slug_start;
        while slug_end < bytes.len() && is_slug_char(bytes[slug_end]) {
            slug_end += 1;
        }
        if slug_end > slug_start && slug_end < bytes.len() && bytes[slug_end] == b')' {
            if let Some(open_bracket) = block[..close_bracket].rfind('[') {
                let label = &block[open_bracket + 1..close_bracket];
                if !label.is_empty() && !label.contains(']') {
                    out.push((
                        label.to_string(),
                        block[slug_start..slug_end].to_string(),
                        is_prod,
                    ));
                }
            }
            pos = slug_end + 1;
        } else {
            pos = slug_start;
        }
    }
    out
}

pub fn type_catalogue_from_help(names: &Names) -> BTreeMap<String, BTreeSet<String>> {
    let mut out = BTreeMap::new();
    for (key, text) in &names.locale {
        let Some(rest) = key.strip_prefix("help_") else {
            continue;
        };
        let Some(btype) = rest.strip_suffix("_content") else {
            continue;
        };
        let Some(after) = btype.strip_prefix("ba:businesstype_") else {
            continue;
        };
        if after.is_empty() || !after.bytes().all(is_slug_char) {
            continue;
        }
        let Some((_, end)) = find_sells_header(text) else {
            continue;
        };
        let after_h = text[end..].trim_start_matches('\n');
        let block = after_h.split("\n\n").next().unwrap_or("");
        let items: BTreeSet<String> = find_sold_links(block)
            .into_iter()
            .map(|(_, slug, _)| format!("ba:itemname_{slug}"))
            .collect();
        if !items.is_empty() {
            out.insert(btype.to_string(), items);
        }
    }
    out
}

pub fn type_ranges(names: &Names) -> (BTreeMap<String, BTreeSet<String>>, BTreeSet<String>) {
    let mut ranges = BTreeMap::new();
    let mut goods = BTreeSet::new();
    for (key, text) in &names.locale {
        let Some(rest) = key.strip_prefix("help_") else {
            continue;
        };
        let Some(btype) = rest.strip_suffix("_content") else {
            continue;
        };
        let Some(after) = btype.strip_prefix("ba:businesstype_") else {
            continue;
        };
        if after.is_empty() || !after.bytes().all(is_slug_char) {
            continue;
        }
        let Some((_, end)) = find_sells_header(text) else {
            continue;
        };
        let after_h = text[end..].trim_start_matches('\n');
        let mut block = after_h.split("\n\n").next().unwrap_or("").to_string();
        const EXTRA: &str = "can additionally sell:";
        if let Some(rel) = text[end..].find(EXTRA) {
            let ex_start = end + rel + EXTRA.len();
            let ex_block = text[ex_start..]
                .trim_start_matches('\n')
                .split("\n\n")
                .next()
                .unwrap_or("");
            block.push('\n');
            block.push_str(ex_block);
        }
        let mut found = BTreeSet::new();
        let bytes = block.as_bytes();
        let mut pos = 0;
        while pos < bytes.len() {
            let next_p = block[pos..].find("](products-").map(|d| (pos + d, true));
            let next_f = block[pos..].find("](fees-").map(|d| (pos + d, false));
            let next = match (next_p, next_f) {
                (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
                (a, b) => a.or(b),
            };
            let Some((close_b, is_prod)) = next else {
                break;
            };
            let start = close_b
                + if is_prod {
                    "](products-".len()
                } else {
                    "](fees-".len()
                };
            let mut slug_end = start;
            while slug_end < bytes.len() && is_slug_char(bytes[slug_end]) {
                slug_end += 1;
            }
            if slug_end > start && slug_end < bytes.len() && bytes[slug_end] == b')' {
                let item = format!("ba:itemname_{}", &block[start..slug_end]);
                found.insert(item.clone());
                if is_prod {
                    goods.insert(item);
                }
                pos = slug_end + 1;
            } else {
                pos = start;
            }
        }
        if !found.is_empty() {
            ranges.insert(btype.to_string(), found);
        }
    }
    (ranges, goods)
}

fn title_case_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_alpha = false;
    for ch in s.chars() {
        if ch.is_alphabetic() {
            if !prev_alpha {
                for up in ch.to_uppercase() {
                    out.push(up);
                }
            } else {
                for lo in ch.to_lowercase() {
                    out.push(lo);
                }
            }
            prev_alpha = true;
        } else {
            out.push(ch);
            prev_alpha = false;
        }
    }
    out
}

pub fn workstations(names: &Names) -> Map<String, JsonValue> {
    let mut sorted_keys: Vec<(&String, &String)> = names.locale.iter().collect();
    sorted_keys.sort_by_key(|(k, _)| *k);
    let mut out = Map::new();
    for (key, text) in sorted_keys {
        let Some(rest) = key.strip_prefix("help_factory_workstation_") else {
            continue;
        };
        let Some(ws) = rest.strip_suffix("_content") else {
            continue;
        };
        if ws.is_empty()
            || !ws
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            continue;
        }
        let (machines_s, rest_s) = match text.split_once("To an Assembly Machine") {
            Some((a, b)) => (a, b),
            None => (text.as_str(), ""),
        };
        let (assembly_s, makes_s) = match rest_s.split_once("can be used to create") {
            Some((a, b)) => (a, b),
            None => (rest_s, ""),
        };
        let machines: Vec<JsonValue> = find_markdown_links(machines_s, "furniture-")
            .into_iter()
            .map(|(n, _)| js(n))
            .collect();
        let assembly: Vec<JsonValue> = find_markdown_links(assembly_s, "furniture-")
            .into_iter()
            .map(|(n, _)| js(n))
            .collect();
        let makes: Vec<JsonValue> = find_markdown_links(makes_s, "recipes-")
            .into_iter()
            .map(|(n, _)| js(n))
            .collect();
        let mut m = Map::new();
        m.insert("slug".to_string(), js(ws));
        m.insert(
            "name".to_string(),
            js(format!("{} Workstation", title_case_ascii(ws))),
        );
        m.insert("machines".to_string(), JsonValue::Array(machines));
        m.insert("assembly".to_string(), JsonValue::Array(assembly));
        m.insert("makes".to_string(), JsonValue::Array(makes));
        out.insert(ws.to_string(), JsonValue::Object(m));
    }
    out
}

pub fn fit(need: f64, provision: f64) -> &'static str {
    if need == 0.0 || provision == 0.0 {
        return "ok";
    }
    let gap = need - provision;
    if gap <= (need * FIT_NOISE).max(FIT_FLOOR) {
        return "ok";
    }
    if gap <= need * FIT_TIGHT {
        "tight"
    } else {
        "short"
    }
}

pub fn weekday_profile(
    points: &[(i64, f64)],
    last: Option<i64>,
    end: Option<i64>,
) -> Option<Vec<JsonValue>> {
    let mut values: BTreeMap<i64, f64> = BTreeMap::new();
    for &(day, value) in points {
        values.insert(day, value);
    }
    if values.len() < RHYTHM_MIN_DAYS {
        return None;
    }

    let mut baselines: BTreeMap<i64, f64> = BTreeMap::new();
    for &day in values.keys() {
        let mut sum = 0.0;
        let mut count = 0usize;
        for d in (day - 3)..=(day + 3) {
            if let Some(&v) = values.get(&d) {
                sum += v;
                count += 1;
            }
        }
        if count >= 5 {
            let baseline = sum / (count as f64);
            if baseline > 0.0 {
                baselines.insert(day, baseline);
            }
        }
    }

    let mut ordered: Vec<i64> = baselines.keys().copied().collect();
    if let Some(last_n) = last
        && last_n > 0
    {
        let anchor = end.unwrap_or_else(|| *values.keys().next_back().unwrap());
        ordered.retain(|&day| anchor - last_n <= day && day < anchor);
        let filtered: BTreeMap<i64, f64> = ordered
            .iter()
            .filter_map(|&d| baselines.get(&d).map(|&b| (d, b)))
            .collect();
        baselines = filtered;
    }
    for pair in ordered.windows(2) {
        let step = baselines[&pair[1]] / baselines[&pair[0]];
        if step > RHYTHM_MAX_STEP || step < 1.0 / RHYTHM_MAX_STEP {
            return None;
        }
    }

    let mut indexed: [Vec<f64>; 7] = Default::default();
    for (&day, &baseline) in &baselines {
        let wd = day.rem_euclid(7) as usize;
        indexed[wd].push(values[&day] / baseline);
    }
    let non_empty = indexed.iter().filter(|v| !v.is_empty()).count();
    let total_pts: usize = indexed.iter().map(|v| v.len()).sum();
    let thinnest = indexed.iter().map(|v| v.len()).min().unwrap_or(0);
    if non_empty < 7 || total_pts < RHYTHM_MIN_DAYS || thinnest < RHYTHM_MIN_WEEKS {
        return None;
    }

    let mut means = [0.0f64; 7];
    let mut min_mean = f64::INFINITY;
    let mut max_mean = f64::NEG_INFINITY;
    for wd in 0..7 {
        let m = indexed[wd].iter().sum::<f64>() / (indexed[wd].len() as f64);
        means[wd] = m;
        if m < min_mean {
            min_mean = m;
        }
        if m > max_mean {
            max_mean = m;
        }
    }
    let signal = max_mean - min_mean;
    let mut errors = Vec::new();
    for wd in 0..7 {
        let n = indexed[wd].len();
        if n > 1 {
            let var = indexed[wd]
                .iter()
                .map(|&x| (x - means[wd]).powi(2))
                .sum::<f64>()
                / ((n - 1) as f64);
            errors.push(var.sqrt() / (n as f64).sqrt());
        }
    }
    let noise = if errors.is_empty() {
        0.0
    } else {
        errors.iter().sum::<f64>() / (errors.len() as f64)
    };
    let t95 = match thinnest {
        2 => 12.71,
        3 => 4.30,
        4 => 3.18,
        5 => 2.78,
        6 => 2.57,
        7 => 2.45,
        8 => 2.36,
        9 => 2.31,
        _ => 2.26,
    };
    if signal <= t95 * noise {
        return None;
    }
    let mut out = Vec::with_capacity(7);
    for wd in [1usize, 2, 3, 4, 5, 6, 0] {
        let avg = indexed[wd].iter().sum::<f64>() / (indexed[wd].len() as f64);
        let mut row = Map::new();
        row.insert("day".to_string(), js(WEEKDAYS[wd]));
        row.insert("short".to_string(), js(&WEEKDAYS[wd][..3]));
        row.insert("index".to_string(), ji(py_round_int(avg * 100.0)));
        row.insert("n".to_string(), ji(indexed[wd].len() as i64));
        out.push(JsonValue::Object(row));
    }
    Some(out)
}

pub fn profile_weeks(profile: Option<&[JsonValue]>) -> i64 {
    let Some(p) = profile else {
        return 0;
    };
    p.iter()
        .filter_map(|row| row.get("n").and_then(|v| v.as_i64()))
        .min()
        .unwrap_or(0)
}

pub fn profile_swing(profile: Option<&[JsonValue]>) -> i64 {
    let Some(p) = profile else {
        return 0;
    };
    if p.is_empty() {
        return 0;
    }
    let hi = p
        .iter()
        .filter_map(|row| row.get("index").and_then(|v| v.as_i64()))
        .max()
        .unwrap_or(0);
    let lo = p
        .iter()
        .filter_map(|row| row.get("index").and_then(|v| v.as_i64()))
        .min()
        .unwrap_or(0);
    hi - lo
}

pub fn profile_peak_day(profile: Option<&[JsonValue]>) -> Option<String> {
    let p = profile?;
    if p.is_empty() {
        return None;
    }
    let mut best_idx = 0;
    let mut best_val = i64::MIN;
    for (i, row) in p.iter().enumerate() {
        let idx = row
            .get("index")
            .and_then(|v| v.as_i64())
            .unwrap_or(i64::MIN);
        if idx > best_val {
            best_val = idx;
            best_idx = i;
        }
    }
    p[best_idx]
        .get("day")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

pub fn door_caps(names: &Names) -> HashMap<String, BTreeMap<String, i64>> {
    let mut found: HashMap<String, BTreeMap<String, BTreeMap<String, i64>>> = HashMap::new();
    let text = names
        .locale
        .get("help_building_types_content")
        .map(|s| s.as_str())
        .unwrap_or("");
    let mut section: Option<String> = None;
    for raw_line in text.split('\n') {
        let line = raw_line.trim();
        if line.starts_with("**") && line.ends_with("**") && line.len() > 4 {
            let inner = &line[2..line.len() - 2];
            if inner.starts_with(|c: char| c.is_ascii_alphabetic())
                && inner
                    .chars()
                    .all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '/')
            {
                section = Some(inner.trim().to_ascii_lowercase());
                continue;
            }
        }
        if let Some(ref sec) = section
            && matches!(sec.as_str(), "retail" | "office" | "cinema" | "theater")
            && let Some(after_star) = line.strip_prefix('*')
        {
            let trimmed = after_star.trim_start();
            if let Some(after_bold) = trimmed.strip_prefix("**")
                && let Some(end_bold) = after_bold.find("**:")
            {
                let code_raw = &after_bold[..end_bold];
                let letter_len = code_raw
                    .bytes()
                    .take_while(|b| b.is_ascii_uppercase())
                    .count();
                let digits_part = &code_raw[letter_len..];
                if letter_len > 0
                    && !digits_part.is_empty()
                    && digits_part.bytes().all(|b| b.is_ascii_digit())
                {
                    let rest = &after_bold[end_bold + 3..];
                    let lower = rest.to_ascii_lowercase();
                    if let Some(cap_idx) = lower.find("customer capacity") {
                        let before = rest[..cap_idx].trim_end();
                        if let Some(slash) = before.rfind('/') {
                            let num_str = before[slash + 1..].trim();
                            if !num_str.is_empty()
                                && num_str.bytes().all(|b| b.is_ascii_digit() || b == b',')
                                && let Some(cap) = parse_comma_int(num_str)
                            {
                                let letter = code_raw[..letter_len].to_string();
                                let code = code_raw.to_string();
                                found
                                    .entry(sec.clone())
                                    .or_default()
                                    .entry(letter)
                                    .or_default()
                                    .insert(code, cap);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut caps: HashMap<String, BTreeMap<String, i64>> = HashMap::new();
    caps.insert(
        "retail".to_string(),
        [("A", 15), ("C", 30), ("D", 40), ("M", 75)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    );
    caps.insert(
        "office".to_string(),
        [("A", 4), ("C", 8), ("D", 10), ("J", 10), ("K", 50)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    );
    caps.insert(
        "cinema".to_string(),
        [("S1", 150), ("S2", 125), ("S3", 100)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    );
    caps.insert(
        "theater".to_string(),
        [("R1", 200), ("R2", 175), ("R3", 150)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    );

    for (kind, letters) in found {
        let mut sizes = BTreeMap::new();
        for (letter, codes) in letters {
            let unique: HashSet<i64> = codes.values().copied().collect();
            if unique.len() == 1 {
                sizes.insert(letter, *unique.iter().next().unwrap());
            } else {
                for (code, cap) in codes {
                    sizes.insert(code, cap);
                }
            }
        }
        caps.insert(kind, sizes);
    }
    caps
}

pub fn size_cap(row: &JsonValue, caps: &HashMap<String, BTreeMap<String, i64>>) -> Option<i64> {
    if let Some(lc) = row.get("layoutCapacity") {
        return lc.as_i64();
    }
    let t = row.get("t").and_then(|v| v.as_str())?;
    let kind = caps.get(t)?;
    let z = row.get("z").and_then(|v| v.as_str());
    let v = row.get("v");
    if let (Some(zs), Some(vv)) = (z, v)
        && !zs.is_empty()
        && !vv.is_null()
    {
        let code = if let Some(vi) = vv.as_i64() {
            format!("{zs}{vi}")
        } else if let Some(vs) = vv.as_str() {
            format!("{zs}{vs}")
        } else {
            format!("{zs}{vv}")
        };
        if let Some(&exact) = kind.get(&code) {
            return Some(exact);
        }
    }
    z.and_then(|zs| kind.get(zs).copied())
}

pub fn rent_rate(hood: &str) -> Option<f64> {
    match hood {
        "Midtown" => Some(0.02482),
        "Hell's Kitchen" => Some(0.01468),
        "Murray Hill" => Some(0.01020),
        "Garment District" => Some(0.00734),
        "Lower Manhattan" => Some(0.00621),
        "The Hamptons" => Some(0.00568),
        "Industry City" => Some(0.00566),
        _ => None,
    }
}

pub fn rent_estimate(row: &JsonValue, occupancy: Option<&JsonValue>, owned: bool) -> Option<i64> {
    if occupancy.is_some() && owned {
        return Some(0);
    }
    let hk = hood_key(Some(row));
    let label = hk
        .as_deref()
        .and_then(|k| HOOD_LABELS.iter().find(|(lk, _)| *lk == k).map(|(_, l)| *l))?;
    let rate = rent_rate(label)?;
    let m = row.get("m").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if m == 0.0 || row.get("t").and_then(|v| v.as_str()) == Some("residential") {
        return None;
    }
    let x = row.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let mut rent = m * (RENT_TRAFFIC_OFFSET + x) * rate;
    if row.get("t").and_then(|v| v.as_str()) == Some("office") {
        rent *= RENT_OFFICE_FACTOR;
    }
    let vanilla = py_round_int(rent);
    if let Some(occ) = occupancy {
        mods::ee_rent(Some(vanilla as f64), row, occ, owned).map(|v| v as i64)
    } else {
        Some(vanilla)
    }
}

pub fn deposit_estimate(
    row: &JsonValue,
    rent: Option<i64>,
    occupancy: Option<&JsonValue>,
    owned: bool,
) -> Option<i64> {
    if occupancy.is_some() && owned {
        return Some(0);
    }
    if let (Some(occ), Some(r)) = (occupancy, rent)
        && occ
            .get("rent")
            .and_then(|v| v.get("rebalance"))
            .and_then(|v| v.as_bool())
            == Some(true)
    {
        let days = occ
            .get("depositDays")
            .and_then(|v| v.as_i64())
            .unwrap_or(15);
        return Some(r * days);
    }
    let r = rent.filter(|&v| v != 0)?;
    let factor = if row.get("t").and_then(|v| v.as_str()) == Some("warehouse") {
        93.61
    } else {
        62.84
    };
    Some(py_round_int((r as f64) * factor / DEPOSIT_ROUNDING) * (DEPOSIT_ROUNDING as i64))
}

pub fn marketing_building(type_slug: &str) -> Option<&'static str> {
    match type_slug {
        "retail" => Some("retail"),
        "office" => Some("office"),
        "cinema" | "ba:businesstype_cinema" => Some("cinema"),
        "theater" | "ba:businesstype_theater" => Some("theater"),
        s if is_retail_type(s) => Some("retail"),
        s if is_office_type(s) || s == "ba:businesstype_headquarters" => Some("office"),
        _ => None,
    }
}

pub fn marketing_strength(neighbourhood: &str) -> Option<f64> {
    match neighbourhood {
        "ba:neighborhood_midtown" => Some(0.5),
        "ba:neighborhood_hellskitchen" => Some(0.7),
        "ba:neighborhood_murrayhill" => Some(0.8),
        "ba:neighborhood_garmentdistrict" => Some(0.9),
        "ba:neighborhood_industrycity"
        | "ba:neighborhood_lowermanhattan"
        | "ba:neighborhood_thehamptons" => Some(1.0),
        _ => None,
    }
}

pub fn marketing_score(
    traffic: f64,
    on_ids: &[usize],
    sqm: f64,
    type_slug: &str,
    neighbourhood: &str,
    rules: Option<&JsonValue>,
) -> Option<(i64, i64)> {
    let building = marketing_building(type_slug);
    if building.is_none() && rules.is_none() {
        return None;
    }
    let strength = f32_val(if let Some(r) = rules {
        r.get("strength").and_then(|v| v.as_f64())?
    } else {
        marketing_strength(neighbourhood)?
    });
    let mut seen = [false; 6];
    let mut reach = 0.0f64;
    if let Some(r) = rules {
        let types = r.get("types").and_then(|v| v.as_array())?;
        for &i in on_ids {
            if i < types.len() && (i >= 6 || !seen[i]) {
                if i < 6 {
                    seen[i] = true;
                }
                reach += types[i]
                    .get("reach")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
            }
        }
    } else {
        for &i in on_ids {
            if i < 6 && !seen[i] {
                seen[i] = true;
                reach += MARKETING_TYPES[i].2 as f64;
            }
        }
    }
    let multiplier = if let Some(r) = rules {
        r.get("reachMultiplier").and_then(|v| v.as_f64())?
    } else {
        match building? {
            "cinema" | "theater" => 2.0,
            _ => 1.0,
        }
    };
    let share = if sqm != 0.0 {
        f32_val(f32_val(reach * f32_val(multiplier)) / sqm)
    } else {
        0.0
    };
    let marketing = py_round_int(f32_val(share.min(1.0) * 100.0));
    let total = PROMOTION_CAP.min(py_round_int(f32_val(
        traffic + f32_val((marketing as f64) * strength),
    )));
    Some((marketing, total))
}

#[allow(clippy::too_many_arguments)]
pub fn marketing_plan<FP, FC>(
    traffic: f64,
    was_ids: &[usize],
    sqm: f64,
    type_slug: &str,
    neighbourhood: &str,
    free_ids: Option<&[usize]>,
    rules: Option<&JsonValue>,
    promotion_fn: Option<FP>,
    cost_fn: Option<FC>,
) -> Option<JsonValue>
where
    FP: Fn(i64) -> i64,
    FC: Fn(f64) -> f64,
{
    let prices: Vec<f64> = if let Some(r) = rules {
        r.get("types")
            .and_then(|v| v.as_array())?
            .iter()
            .map(|t| t.get("price").and_then(|v| v.as_f64()).unwrap_or(0.0))
            .collect()
    } else {
        MARKETING_TYPES.iter().map(|t| t.1 as f64).collect()
    };
    let mut was_mask = 0u32;
    for &i in was_ids {
        if i < 6 {
            was_mask |= 1u32 << i;
        }
    }
    let free_mask: u32 = match free_ids {
        None => 0b111111,
        Some(ids) => {
            let mut m = 0u32;
            for &i in ids {
                if i < 6 {
                    m |= 1u32 << i;
                }
            }
            m
        }
    };
    let fixed_mask = was_mask & !free_mask;

    let mut mixes: Vec<(u32, f64, i64, i64)> = Vec::new();
    for mask in 0u32..64u32 {
        if (mask & !free_mask) != fixed_mask {
            continue;
        }
        let on: Vec<usize> = (0..6).filter(|&i| (mask >> i) & 1 != 0).collect();
        let (marketing, raw_total) =
            marketing_score(traffic, &on, sqm, type_slug, neighbourhood, rules)?;
        let total = match &promotion_fn {
            Some(f) => f(raw_total),
            None => raw_total,
        };
        let raw_cost: f64 = on.iter().map(|&i| prices[i]).sum();
        let cost = match &cost_fn {
            Some(f) => f(raw_cost),
            None => raw_cost,
        };
        mixes.push((mask, cost, marketing, total));
    }
    let mut full: Vec<(u32, f64, i64, i64)> = mixes
        .iter()
        .copied()
        .filter(|m| m.3 >= PROMOTION_CAP)
        .collect();
    if full.is_empty() {
        let use_total = promotion_fn.is_some();
        let best = mixes
            .iter()
            .map(|m| if use_total { m.3 } else { m.2 })
            .max()
            .unwrap_or(0);
        full = mixes
            .into_iter()
            .filter(|m| (if use_total { m.3 } else { m.2 }) >= best)
            .collect();
    }
    full.sort_by(|a, b| {
        a.1.total_cmp(&b.1)
            .then_with(|| a.0.count_ones().cmp(&b.0.count_ones()))
            .then_with(|| (a.0 != was_mask).cmp(&(b.0 != was_mask)))
            .then_with(|| a.0.cmp(&b.0))
    });
    let (best_mask, cost, marketing, total) = full[0];
    let was_vec: Vec<usize> = (0..6).filter(|&i| (was_mask >> i) & 1 != 0).collect();
    let (now_marketing, raw_now_total) =
        marketing_score(traffic, &was_vec, sqm, type_slug, neighbourhood, rules)?;
    let now_total = match &promotion_fn {
        Some(f) => f(raw_now_total),
        None => raw_now_total,
    };
    let raw_cost_now: f64 = was_vec.iter().map(|&i| prices[i]).sum();
    let cost_now = match &cost_fn {
        Some(f) => f(raw_cost_now),
        None => raw_cost_now,
    };
    let has_cost_fn = cost_fn.is_some();
    let rules_has_float_price = rules.is_some_and(|r| {
        r.get("types")
            .and_then(|t| t.as_array())
            .is_some_and(|a| a.iter().any(|x| x.get("price").is_some_and(|p| p.is_f64())))
    });
    let format_cost = |c: f64| {
        if !has_cost_fn && !rules_has_float_price && c.fract() == 0.0 {
            ji(c as i64)
        } else {
            jf_raw(c)
        }
    };
    let on_arr: Vec<JsonValue> = (0..6)
        .filter(|&i| (best_mask >> i) & 1 != 0)
        .map(|i| ji(i as i64))
        .collect();
    let mut out = Map::new();
    out.insert("on".to_string(), JsonValue::Array(on_arr));
    out.insert("cost".to_string(), format_cost(cost));
    out.insert("marketing".to_string(), ji(marketing));
    out.insert("promotion".to_string(), ji(total));
    out.insert(
        "target".to_string(),
        js(if total >= PROMOTION_CAP {
            "promotion"
        } else {
            "marketing"
        }),
    );
    out.insert("costNow".to_string(), format_cost(cost_now));
    out.insert(
        "modelNow".to_string(),
        JsonValue::Array(vec![ji(now_marketing), ji(now_total)]),
    );
    Some(JsonValue::Object(out))
}

pub fn open_hours(save: &Save, reg_obj: u32) -> Vec<Vec<[i64; 2]>> {
    let arr = save.open_hours(reg_obj);
    arr.into_iter().collect()
}

pub fn open_at(hours: &[Vec<[i64; 2]>], closed: bool, day: i64, hour: i64) -> bool {
    if closed {
        return false;
    }
    let wd = day.rem_euclid(7) as usize;
    hours
        .get(wd)
        .is_some_and(|slots| slots.iter().any(|&[s, e]| s <= hour && hour < e))
}

pub fn next_open(hours: &[Vec<[i64; 2]>], closed: bool, day: i64, hour: i64) -> Option<JsonValue> {
    if closed {
        return None;
    }
    for step in 0..(8 * 24) {
        let total = hour + step;
        let d = day + total.div_euclid(24);
        let h = total.rem_euclid(24);
        if open_at(hours, false, d, h) {
            let mut m = Map::new();
            m.insert("day".to_string(), ji(d));
            m.insert("hour".to_string(), ji(h));
            return Some(JsonValue::Object(m));
        }
    }
    None
}

pub fn item_instances(save: &Save, reg_obj: u32) -> Vec<u32> {
    let mut out = Vec::new();
    for holder in save.prop_items(reg_obj, "itemInstances") {
        if holder.tag == TAG_OBJ
            && let Some(item_obj) = save.prop_obj(holder.payload, "$v")
        {
            out.push(item_obj);
        }
    }
    out
}

pub fn items_by_name(save: &Save, reg_obj: u32) -> HashMap<String, Vec<u32>> {
    let mut held: HashMap<String, Vec<u32>> = HashMap::new();
    for item_obj in item_instances(save, reg_obj) {
        if let Some(name) = save.prop_str(item_obj, "itemName")
            && !name.is_empty()
        {
            held.entry(name.to_string()).or_default().push(item_obj);
        }
    }
    held
}

pub fn placed_items(save: &Save, reg_obj: u32) -> HashMap<String, i64> {
    let mut placed: HashMap<String, i64> = HashMap::new();
    for item_obj in item_instances(save, reg_obj) {
        if let Some(name) = save.prop_str(item_obj, "itemName")
            && !name.is_empty()
        {
            *placed.entry(name.to_string()).or_insert(0) += 1;
        }
    }
    placed
}

pub fn cleanliness(save: &Save, reg_obj: u32) -> f64 {
    let spots = save.prop_items(reg_obj, "dirtSpots");
    if spots.is_empty() {
        return 100.0;
    }
    let mut sum = 0.0;
    let mut visible = 0.0;
    let mut count = 0usize;
    for spot in spots {
        if spot.tag == TAG_OBJ {
            let d = save.prop_f64(spot.payload, "dirtiness").unwrap_or(0.0);
            sum += d;
            if d >= 5.0 {
                visible += d;
            }
            count += 1;
        }
    }
    if count == 0 || visible == 0.0 {
        return 100.0;
    }
    let score = (100.0 - sum / (count as f64) - visible / (count as f64)) as i64;
    (score.max(0)) as f64
}

pub fn station_groups(save: &Save, reg_obj: u32) -> HashMap<String, HashSet<String>> {
    let mut by_id: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for item_obj in item_instances(save, reg_obj) {
        let Some(id) = save.prop_str(item_obj, "id") else {
            continue;
        };
        let parent = save.prop_str(item_obj, "parentId").map(str::to_string);
        let name = save.prop_str(item_obj, "itemName").map(str::to_string);
        let id_s = id.to_string();
        if !by_id.contains_key(&id_s) {
            order.push(id_s.clone());
        }
        by_id.insert(id_s, (parent, name));
    }
    let mut kids: HashMap<String, Vec<String>> = HashMap::new();
    for id in &order {
        if let Some((Some(pid), _)) = by_id.get(id)
            && by_id.contains_key(pid)
        {
            kids.entry(pid.clone()).or_default().push(id.clone());
        }
    }

    let find_root = |start: &str| -> String {
        let mut cur = start.to_string();
        let mut seen = HashSet::new();
        while seen.insert(cur.clone()) {
            if let Some((Some(pid), _)) = by_id.get(&cur)
                && by_id.contains_key(pid)
            {
                cur = pid.clone();
                continue;
            }
            break;
        }
        cur
    };

    fn collect_names(
        id: &str,
        by_id: &HashMap<String, (Option<String>, Option<String>)>,
        kids: &HashMap<String, Vec<String>>,
        seen: &mut HashSet<String>,
        out: &mut HashSet<String>,
    ) {
        if !seen.insert(id.to_string()) {
            return;
        }
        if let Some((_, Some(name))) = by_id.get(id) {
            out.insert(name.clone());
        }
        if let Some(children) = kids.get(id) {
            for kid in children {
                collect_names(kid, by_id, kids, seen, out);
            }
        }
    }

    let mut groups: HashMap<String, HashSet<String>> = HashMap::new();
    let mut out = HashMap::new();
    for id in &order {
        let top = find_root(id);
        let set = groups.entry(top.clone()).or_insert_with(|| {
            let mut s = HashSet::new();
            let mut seen = HashSet::new();
            collect_names(&top, &by_id, &kids, &mut seen, &mut s);
            s
        });
        out.insert(id.clone(), set.clone());
    }
    out
}

pub fn house_rule(save: &Save, gv_obj: Option<u32>, key: &str) -> f64 {
    let normal = HOUSE_RULES
        .iter()
        .find(|r| r.0 == key)
        .map(|r| r.3)
        .unwrap_or(1.0);
    let val = gv_obj.and_then(|g| save.prop_f64(g, key));
    match val {
        Some(v) if v != 0.0 => v,
        _ => normal,
    }
}

pub fn days_per_year(save: &Save, gv_obj: Option<u32>) -> i64 {
    match gv_obj.and_then(|g| save.prop_i64(g, "daysPerYear")) {
        Some(v) if v > 0 => v,
        _ => DAYS_PER_YEAR,
    }
}

pub fn city_date(save: &Save, day: i64) -> String {
    let gv = save.root_obj("gameVariables");
    let per_year = days_per_year(save, gv);
    let zero_based = day.saturating_sub(1);
    let year = zero_based.div_euclid(per_year).saturating_add(1);
    let d = zero_based.rem_euclid(per_year).saturating_add(1);
    format!("Year {year}, day {d} of {per_year}")
}

pub fn difficulty(save: &Save) -> JsonValue {
    let gv = save.root_obj("gameVariables");
    let mut rules = Vec::new();
    let mut harder_count = 0i64;
    let mut easier_count = 0i64;
    for (key, name, unit, normal, harder_up, what) in HOUSE_RULES {
        let Some(raw_val) = gv.and_then(|g| save.prop_deref(g, key)) else {
            continue;
        };
        let is_int = matches!(raw_val.tag, TAG_I32 | TAG_I64);
        let Some(fval) = save.value_as_f64(raw_val) else {
            continue;
        };
        let rounded = py_round(fval, 3);
        if rounded == 0.0 && key != "rivalsDifficultyMultiplier" && key != "taxPercentage" {
            continue;
        }
        let lean = if rounded == normal {
            "level"
        } else {
            let up = rounded > normal;
            if up == harder_up {
                harder_count += 1;
                "harder"
            } else {
                easier_count += 1;
                "easier"
            }
        };
        let mut r = Map::new();
        r.insert("name".to_string(), js(name));
        r.insert(
            "value".to_string(),
            if is_int {
                ji(rounded as i64)
            } else {
                jf_raw(rounded)
            },
        );
        r.insert(
            "normal".to_string(),
            if key == "taxPercentage" {
                ji(normal as i64)
            } else {
                jf_raw(normal)
            },
        );
        r.insert("unit".to_string(), js(unit));
        r.insert("lean".to_string(), js(lean));
        r.insert("what".to_string(), js(what));
        rules.push(JsonValue::Object(r));
    }
    let slot = gv.and_then(|g| save.prop_i64(g, "difficulty"));
    let label = match slot {
        Some(0) => "Custom",
        Some(1) => "Easy",
        Some(2) => "Normal",
        Some(3) => "Hard",
        _ => "Unknown",
    };
    let starting_money = gv
        .and_then(|g| save.prop_deref(g, "startingMoney"))
        .map(|v| save.value_to_json(v))
        .unwrap_or(JsonValue::Null);
    let mut out = Map::new();
    out.insert("label".to_string(), js(label));
    out.insert("slot".to_string(), slot.map(ji).unwrap_or(JsonValue::Null));
    out.insert("harder".to_string(), ji(harder_count));
    out.insert("easier".to_string(), ji(easier_count));
    out.insert("startingMoney".to_string(), starting_money);
    out.insert("rules".to_string(), JsonValue::Array(rules));
    JsonValue::Object(out)
}

pub fn net_worth(
    save: &Save,
    history: &mut super::history::History,
    character: &str,
    day: i64,
) -> (Option<f64>, Option<i64>) {
    if let Some(live) = save.root_f64("NetWorth") {
        return (Some(money(live)), None);
    }
    let entries = history.ledger_entries(character);
    for entry in entries.into_iter().rev() {
        let eday = entry
            .get("day")
            .and_then(|v| v.as_i64())
            .unwrap_or(i64::MAX);
        if eday <= day
            && let Some(nw) = entry.get("netWorth").and_then(|v| v.as_f64())
            && nw != 0.0
        {
            return (Some(money(nw)), Some(eday));
        }
    }
    (None, None)
}

pub fn building_row<'a>(
    save: &Save,
    reg_obj: u32,
    mod_rules: &'a ModRules,
) -> Option<&'a JsonValue> {
    let addr = address_of(save, reg_obj)?;
    mod_rules.buildings.get(&addr)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ratio {
    pub num: i128,
    pub den: i128,
}

fn gcd_i128(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
}

impl Ratio {
    pub const ZERO: Self = Self { num: 0, den: 1 };

    pub fn new(num: i128, den: i128) -> Self {
        if num == 0 {
            return Self::ZERO;
        }
        let (n, d) = if den < 0 { (-num, -den) } else { (num, den) };
        let g = gcd_i128(n, d);
        Self {
            num: n / g,
            den: d / g,
        }
    }

    pub fn as_f64(self) -> f64 {
        (self.num as f64) / (self.den as f64)
    }
}

impl std::ops::Add for Ratio {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(
            self.num * other.den + other.num * self.den,
            self.den * other.den,
        )
    }
}

impl std::ops::AddAssign for Ratio {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}
