#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use ba_core::companion::{self, MAX_INT, integer};
use ba_core::economy::{EconomyContext, promotion_with_row};
use ba_core::facts;
use ba_core::hart;
use ba_core::mods;
use ba_core::msg::{MsgVal, Template, WireNode, msg, plain, tok};
use ba_core::rlo;
use ba_core::rlo_planning;
use ba_core::save::arena::Save;
use ba_core::save::names::{Names, english_text, house_number_json};
use ba_core::save::stream::decompress_gzip;
use ba_core::street_food;
use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::{Map, Value as JsonValue, json};
use sha2::{Digest, Sha256};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn gz(data: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    let mut s = String::with_capacity(64);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for b in d {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0F) as usize] as char);
    }
    s
}

#[test]
fn gzip_boundaries_match_python() {
    let mut multi = gz(b"a".repeat(50).as_slice());
    multi.extend_from_slice(&gz(b"b".repeat(50).as_slice()));
    multi.extend_from_slice(&[0u8; 8]);
    let out = decompress_gzip(&multi, 100).unwrap();
    assert_eq!(out.len(), 100);
    assert!(decompress_gzip(&multi, 99).is_err());

    let raw = gz(b"example");
    let mut trailing = raw.clone();
    trailing.extend_from_slice(b"garbage");
    assert!(decompress_gzip(&trailing, 100).is_err());
    assert!(decompress_gzip(&raw[..raw.len() - 1], 100).is_err());
    assert!(decompress_gzip(&raw[..raw.len() - 8], 100).is_err());
    let mut bad_crc = raw.clone();
    let idx = bad_crc.len() - 8;
    bad_crc[idx] ^= 1;
    assert!(decompress_gzip(&bad_crc, 100).is_err());
    assert!(decompress_gzip(b"not gzip", 100).is_err());
}

#[test]
fn msg_formatting_tokens_and_wiring() {
    let m = msg(
        "f.loss",
        Template::Single("Lost {w:$} yesterday"),
        vec![("w".to_string(), MsgVal::Float(1234.5))],
    )
    .unwrap();
    assert_eq!(m.text, "Lost $1,235 yesterday");
    assert_eq!(
        msg(
            "f.x",
            Template::Single("{w:$c}"),
            vec![("w".to_string(), MsgVal::Int(1_125_000))],
        )
        .unwrap()
        .text,
        "$1.13M"
    );
    assert_eq!(
        msg(
            "f.x",
            Template::Single("{w:$c}"),
            vec![("w".to_string(), MsgVal::Int(12_345_678))],
        )
        .unwrap()
        .text,
        "$12.3M"
    );
    assert_eq!(
        msg(
            "f.x",
            Template::Single("{x:,.2f}"),
            vec![("x".to_string(), MsgVal::Float(2.675))],
        )
        .unwrap()
        .text,
        "2.68"
    );
    assert_eq!(
        msg(
            "f.x",
            Template::Single("{x:,}"),
            vec![("x".to_string(), MsgVal::Float(1e21))],
        )
        .unwrap()
        .text,
        "1e+21"
    );
    let coffee = tok(Some("ba:itemname_coffee"), Some("Coffee"));
    assert_eq!(plain(&coffee), "Coffee");

    let wired = WireNode::Object(vec![("text".to_string(), WireNode::Msg(m))]).into_wired_json();
    assert_eq!(wired["text"], "Lost $1,235 yesterday");
    assert_eq!(wired["i18n"]["text"][0], "f.loss");
}

#[test]
fn companion_strict_json_and_bounds() {
    assert!(companion::object_json(r#"{"a":1,"a":2}"#).is_err());
    assert!(companion::object_json(r#"{"a":NaN}"#).is_err());
    assert!(companion::object_json("[]").is_err());
    assert!(companion::bounded(&json!(1.25), 0).is_err());
    assert!(companion::bounded(&json!(MAX_INT + 1), 0).is_err());
    assert!(companion::bounded(&json!(MAX_INT), 0).is_ok());

    fn val_fixture(data: &JsonValue) -> Result<JsonValue, String> {
        let obj = data.as_object().ok_or("not obj")?;
        let v = integer(obj.get("value").unwrap_or(&JsonValue::Null), 0, MAX_INT)?;
        Ok(json!({"value": v}))
    }

    let cap = json!({
        "schemaVersion": 1, "provider": "fixture", "modVersion": "1",
        "captured": {"character": "p1", "day": 12, "hour": 8, "minute": 30},
        "modules": {
            "first": {"version": 1, "status": "ready", "data": {"value": 4}},
            "second": {"version": 1, "status": "ready", "data": {"value": 5}}
        }
    });
    let raw = cap.to_string();
    let marker = json!({"status": "fresh", "sha256": sha256_hex(raw.as_bytes())}).to_string();
    let root = json!({
        "characterId": "p1", "Day": 12, "Hour": 8, "Minute": 30.75,
        "modData": {"$items": [{"$k": "fixture:report", "$v": raw}, {"$k": "fixture:live", "$v": marker}]}
    });
    let save = Save::from_json_tree(&root, None);
    let rep = companion::read(
        &save,
        "fixture",
        "fixture:report",
        "fixture:live",
        &[("first", val_fixture), ("second", val_fixture)],
        &["first", "second"],
        &["fixture:"],
    )
    .unwrap();
    assert_eq!(rep["status"], "ready");
    assert_eq!(rep["source"], "link");
}

#[test]
fn hart_and_rlo_contract_fixtures() {
    let root = repo_root();
    for name in [
        "ready",
        "inactive",
        "blocked",
        "partial",
        "missing-building",
    ] {
        let raw =
            fs::read_to_string(root.join("contracts/hart").join(format!("{name}.json"))).unwrap();
        let tree = json!({
            "characterId": "synthetic-companion", "Day": 9, "Hour": 12, "Minute": 17.75,
            "modData": {"$items": [{"$k": hart::KEY, "$v": raw}]}
        });
        let save = Save::from_json_tree(&tree, None);
        let res = hart::read(&save).unwrap();
        let expected_status = if name == "partial" {
            "partial"
        } else {
            "ready"
        };
        assert_eq!(res["status"], expected_status, "hart {name}");
    }

    for name in ["ready", "partial"] {
        let raw =
            fs::read_to_string(root.join("contracts/rlo").join(format!("{name}.json"))).unwrap();
        let tree = json!({
            "characterId": "fixture-player", "Day": 12, "Hour": 8, "Minute": 30,
            "modData": {"$items": [{"$k": rlo::KEY, "$v": raw}]}
        });
        let save = Save::from_json_tree(&tree, None);
        let res = rlo::read(&save).unwrap();
        assert_eq!(res["status"], name, "rlo {name}");
    }
}

#[test]
fn economy_planning_vectors_match_exactly() {
    let path = repo_root().join("contracts/rlo/planning-vectors.json");
    let vectors: JsonValue = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let quiet = vectors["adjustmentQuiet"].as_i64().unwrap();
    for row in vectors["cityAdjust"].as_array().unwrap() {
        let mut reps = Map::new();
        reps.insert(
            "rlo".to_string(),
            json!({
                "status": "ready", "source": "save",
                "modules": {"prices": {"status": "ready", "data": {
                    "costFactorThousandths": row["factor"],
                    "adjustmentQuiet": quiet
                }}}
            }),
        );
        let ctx = EconomyContext::from_reports(reps);
        let amount: f64 = row["amount"].as_str().unwrap().parse().unwrap();
        let native = (amount as f32) as f64;
        let expected = native + row["expectedAdjustmentMoney"].as_f64().unwrap();
        assert_eq!(ctx.city_amount(amount, false), Some(expected));
    }

    let promo_values = json!({"terms": vectors["promotionTerms"]});
    for row in vectors["promotions"].as_array().unwrap() {
        let current = json!({
            "status": "ready",
            "issuePercent": row["issue"],
            "ambientPercent": row["ambient"],
            "interiorPercent": row["interior"],
            "baseMultiplier": row["baseMultiplier"],
        });
        let got = promotion_with_row(&current, &promo_values, row["own"].as_i64().unwrap());
        assert_eq!(got, Some(row["expected"].as_i64().unwrap()));
    }
}

#[test]
fn rlo_planning_decimal_bounds() {
    let base = json!({
        "model": "rlo-prices-v1",
        "wholesaleBasis": "item-field-before-market-index-and-multiplier",
        "defaultMarketBasis": "item-field-before-market-index-and-multiplier",
        "defaultMarketSource": "live-registered-item",
        "levelThousandths": 1000,
        "quietBand": 1,
        "adjustmentQuiet": 1,
        "costFactorThousandths": 1000,
        "takingsFactorThousandths": 1000,
        "items": [{
            "itemId": "x", "ownAmount": "0.000125", "effectiveAmount": "0.000125",
            "kind": 1, "factorThousandths": 1000, "exchangeFactor": null,
            "provenance": "registered-current", "defaultMarketAmount": "1"
        }],
        "livingTransactionTypes": [],
        "livingExcludesWholesalePurchases": false,
        "adjustmentRounding": "half",
        "statementAdjustment": "already-included",
        "depositAdjustment": null,
        "depositAdjustmentBasis": "none",
        "depositRefundAdjustment": "none",
        "carriedDebtInSiteForecast": false
    });
    assert!(rlo_planning::validate("prices", &base).is_ok());
    for bad in [
        "1e-9999",
        "1e9999",
        "-1",
        "9007199254740992",
        "9007199254740991.1",
        "NaN",
    ] {
        let mut mutated = base.clone();
        mutated["items"][0]["ownAmount"] = json!(bad);
        assert!(
            rlo_planning::validate("prices", &mutated).is_err(),
            "expected err for {bad}"
        );
    }
}

#[test]
fn street_food_names_and_mods_basics() {
    assert_eq!(street_food::address_number("hells-kitchen"), -715_930_767);
    let mut loc = std::collections::HashMap::new();
    loc.insert(
        "menu_options_others_language".to_string(),
        "Language".to_string(),
    );
    assert!(english_text(&loc));
    let names = Names::new(loc);
    assert_eq!(
        names.street(Some("ba:street_twentyfirststreet")),
        "21st Street"
    );
    assert_eq!(names.street(Some("ba:street_oceancrest")), "Ocean Crest");
    assert_eq!(
        names.label(Some("ba:itemname_smartphone1"), "-"),
        "Smartphone 1"
    );
    assert_eq!(house_number_json(&json!(19.0)), "19");
    assert_eq!(house_number_json(&json!(true)), "-");

    let cal = mods::calendar("ACS5|15|1|1|1|0|1|1|1|1|1|1|1|1").unwrap();
    assert_eq!(mods::season_of(&cal, 1), 0);
    assert_eq!(mods::day_of_season(&cal, 15), 15);
    assert_eq!(mods::season_of(&cal, 16), 1);
    assert_eq!(mods::day_of_season(&cal, 16), 1);
    assert_eq!(mods::season_of(&cal, 61), 0);
    assert!(mods::calendar("ACS5|\u{00a0}15|1|1|1|0|1|1|1|1|1|1|1|1").is_none());

    let save = Save::from_json_tree(&json!({"Day": 10}), None);
    let mut base = BTreeMap::new();
    base.insert("motor".to_string(), 10000.0);
    let (vp, ok) = mods::vehicle_prices(&save, &base, &["scooter".to_string()]);
    assert!(ok);
    assert_eq!(vp.get("scooter"), Some(&0.0));
    assert_eq!(vp.get("roadster:vehicletype_roadster"), Some(&250000.0));

    assert!(facts::catalogue_amount(&json!("0.012345679")).is_ok());
    assert!(facts::catalogue_amount(&json!("1e99")).is_err());
}

#[test]
fn calendar_and_packed_memory_bounds_do_not_trap() {
    let save = Save::from_json_tree(
        &json!({
            "Day": i64::MAX,
            "gameVariables": { "daysPerYear": -1 },
            "financialSummaries": []
        }),
        None,
    );
    let label = ba_core::dashboard::util::city_date(&save, i64::MAX);
    assert!(label.starts_with("Year "));
    let mut raw = vec![2, 0x2e, 3, 1, 1, 0, 0, 0, 65, 0, 0x2e, 8];
    raw.extend_from_slice(&600_000i32.to_le_bytes());
    raw.extend_from_slice(&1i32.to_le_bytes());
    raw.resize(raw.len() + 600_000, 0);
    raw.extend_from_slice(&[5, 5]);
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut enc, &raw).unwrap();
    let gz = enc.finish().unwrap();
    let err = ba_core::decode_save(&gz, ba_core::DEFAULT_MAX_DECOMPRESSED_BYTES)
        .err()
        .expect("expected decoded memory budget error");
    assert!(err.as_str().contains("decoded memory budget"), "got: {err}");

    let unnamed = vec![2, 0x2e, 0x2e, 0x2e, 0x2e, 0x2e, 0x2e, 0x2e, 0x2e, 0x2e, 5];
    let mut enc2 = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut enc2, &unnamed).unwrap();
    let gz2 = enc2.finish().unwrap();
    let err2 = ba_core::save::decode_save_with_element_limit(
        &gz2,
        ba_core::DEFAULT_MAX_DECOMPRESSED_BYTES,
        4,
    )
    .err()
    .expect("expected unnamed values to respect element budget");
    assert!(
        err2.as_str().contains("decoded memory budget"),
        "got: {err2}"
    );
}
