#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process;

use ba_core::companion::{self, MAX_INT, integer};
use ba_core::dashboard::{self, BuildMeta, data::StaticData, history::History};
use ba_core::economy::{self, EconomyContext, promotion_with_row};
use ba_core::facts;
use ba_core::hart;
use ba_core::mods;
use ba_core::msg::{self, Msg, MsgVal, Template, WireNode};
use ba_core::rlo;
use ba_core::rlo_planning;
use ba_core::save::arena::{Save, TAG_OBJ};
use ba_core::save::names::{Names, english_text, house_number_json, parse_locale_json};
use ba_core::street_food;
use ba_core::{
    DEFAULT_MAX_DECOMPRESSED_BYTES, decode_reader_and_summarize, decode_save, load_save_bytes,
    summarize_to_json,
};
use serde_json::{Map, Number, Value as JsonValue};

struct BatchCache {
    buildings: HashMap<String, BTreeMap<(String, i64), JsonValue>>,
    json_files: HashMap<String, JsonValue>,
    locales: HashMap<String, HashMap<String, String>>,
}

impl BatchCache {
    fn new() -> Self {
        Self {
            buildings: HashMap::new(),
            json_files: HashMap::new(),
            locales: HashMap::new(),
        }
    }

    fn load_buildings(&mut self, path: &str) -> Result<BTreeMap<(String, i64), JsonValue>, String> {
        if let Some(b) = self.buildings.get(path) {
            return Ok(b.clone());
        }
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let arr: Vec<JsonValue> = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let mut map = BTreeMap::new();
        for row in arr {
            if let (Some(s), Some(n)) = (
                row.get("s").and_then(|v| v.as_str()),
                row.get("n").and_then(|v| v.as_i64()),
            ) {
                map.insert((s.to_string(), n), row);
            }
        }
        self.buildings.insert(path.to_string(), map.clone());
        Ok(map)
    }

    fn load_json(&mut self, path: &str) -> Result<JsonValue, String> {
        if let Some(v) = self.json_files.get(path) {
            return Ok(v.clone());
        }
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let v: JsonValue = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        self.json_files.insert(path.to_string(), v.clone());
        Ok(v)
    }

    fn load_locale(&mut self, path: &str) -> HashMap<String, String> {
        if let Some(l) = self.locales.get(path) {
            return l.clone();
        }
        let map = fs::read_to_string(path)
            .ok()
            .map(|raw| parse_locale_json(&raw))
            .unwrap_or_default();
        self.locales.insert(path.to_string(), map.clone());
        map
    }
}

fn parse_msg_val(v: &JsonValue) -> Result<MsgVal, String> {
    let Some(obj) = v.as_object() else {
        return Ok(MsgVal::from_json(v));
    };
    let Some(tag) = obj.get("$t").and_then(|x| x.as_str()) else {
        return Ok(MsgVal::from_json(v));
    };
    match tag {
        "int" => Ok(MsgVal::Int(
            obj.get("v").and_then(|x| x.as_i64()).ok_or("bad int")?,
        )),
        "float" => Ok(MsgVal::Float(
            obj.get("v").and_then(|x| x.as_f64()).ok_or("bad float")?,
        )),
        "bool" => Ok(MsgVal::Bool(
            obj.get("v").and_then(|x| x.as_bool()).ok_or("bad bool")?,
        )),
        "null" => Ok(MsgVal::Null),
        "str" => Ok(MsgVal::Str(
            obj.get("v")
                .and_then(|x| x.as_str())
                .ok_or("bad str")?
                .to_string(),
        )),
        "list" => {
            let arr = obj.get("v").and_then(|x| x.as_array()).ok_or("bad list")?;
            let mut items = Vec::with_capacity(arr.len());
            for el in arr {
                items.push(parse_msg_val(el)?);
            }
            Ok(MsgVal::List(items))
        }
        "msg" => Ok(MsgVal::Msg(Box::new(build_msg_from_json(obj)?))),
        _ => Err("unknown msg val tag".to_string()),
    }
}

fn build_msg_from_json(obj: &Map<String, JsonValue>) -> Result<Msg, String> {
    let key = obj
        .get("key")
        .and_then(|v| v.as_str())
        .ok_or("missing key")?;
    let mut params = Vec::new();
    if let Some(pmap) = obj.get("p").and_then(|v| v.as_object()) {
        for (k, v) in pmap {
            params.push((k.clone(), parse_msg_val(v)?));
        }
    }
    let en = obj.get("en").ok_or("missing en")?;
    let tpl = if let Some(s) = en.as_str() {
        Template::Single(s)
    } else if let Some(eobj) = en.as_object() {
        Template::Plural {
            one: eobj.get("one").and_then(|v| v.as_str()).ok_or("bad one")?,
            other: eobj
                .get("other")
                .and_then(|v| v.as_str())
                .ok_or("bad other")?,
        }
    } else {
        return Err("bad template".to_string());
    };
    msg::msg(key, tpl, params).map_err(|e| e.to_string())
}

fn parse_wire_node(v: &JsonValue) -> Result<WireNode, String> {
    match v {
        JsonValue::Object(obj) => {
            if obj.get("$t").and_then(|x| x.as_str()) == Some("msg") {
                return Ok(WireNode::Msg(build_msg_from_json(obj)?));
            }
            let mut entries = Vec::with_capacity(obj.len());
            for (k, val) in obj {
                entries.push((k.clone(), parse_wire_node(val)?));
            }
            Ok(WireNode::Object(entries))
        }
        JsonValue::Array(arr) => {
            let mut items = Vec::with_capacity(arr.len());
            for el in arr {
                items.push(parse_wire_node(el)?);
            }
            Ok(WireNode::Array(items))
        }
        other => Ok(WireNode::Json(other.clone())),
    }
}

fn save_from_req(req: &Map<String, JsonValue>) -> Save {
    let empty = JsonValue::Object(Map::new());
    let root = req.get("root").unwrap_or(&empty);
    let refs = req.get("refs");
    let mut save = Save::from_json_tree(root, refs);
    if let Some(f) = req.get("facts")
        && !f.is_null()
    {
        save.facts = Some(f.clone());
    }
    if let Some(live) = req.get("live_source").and_then(|v| v.as_bool()) {
        save.live_source = live;
    }
    save
}

fn parse_baseline(val: &JsonValue) -> BTreeMap<(String, i64), JsonValue> {
    let mut map = BTreeMap::new();
    if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(pair) = item.as_array()
                && pair.len() == 2
                && let Some(k) = pair[0].as_array()
                && k.len() == 2
                && let (Some(st), Some(n)) = (k[0].as_str(), k[1].as_i64())
            {
                map.insert((st.to_string(), n), pair[1].clone());
            }
        }
    }
    map
}

fn serialize_buildings_map(map: &BTreeMap<(String, i64), JsonValue>) -> JsonValue {
    let mut out = Map::new();
    for ((st, n), row) in map {
        out.insert(format!("{st}#{n}"), row.clone());
    }
    JsonValue::Object(out)
}

fn validate_fixture_companion(data: &JsonValue) -> Result<JsonValue, String> {
    let Some(obj) = data.as_object() else {
        return Err("Expected an object".to_string());
    };
    let v = integer(obj.get("value").unwrap_or(&JsonValue::Null), 0, MAX_INT)?;
    let mut m = Map::new();
    m.insert("value".to_string(), JsonValue::Number(Number::from(v)));
    Ok(JsonValue::Object(m))
}

fn handle_request(
    req: &Map<String, JsonValue>,
    cache: &mut BatchCache,
) -> Result<JsonValue, String> {
    let op = req.get("op").and_then(|v| v.as_str()).ok_or("missing op")?;
    match op {
        "msg_tok" => {
            let key = req.get("key").and_then(|v| v.as_str());
            let en = req.get("english").and_then(|v| v.as_str());
            Ok(JsonValue::String(msg::tok(key, en)))
        }
        "msg_plain" => {
            let text = req.get("text").and_then(|v| v.as_str()).unwrap_or("");
            Ok(JsonValue::String(msg::plain(text)))
        }
        "msg_format" => {
            let m = build_msg_from_json(req)?;
            let mut out = Map::new();
            out.insert("text".to_string(), JsonValue::String(m.text.clone()));
            out.insert("plain".to_string(), JsonValue::String(msg::plain(&m.text)));
            out.insert("wire".to_string(), m.wire());
            Ok(JsonValue::Object(out))
        }
        "msg_wire" => {
            let node = parse_wire_node(req.get("payload").ok_or("missing payload")?)?;
            Ok(node.into_wired_json())
        }
        "names" => {
            let mut locale = HashMap::new();
            if let Some(lobj) = req.get("locale").and_then(|v| v.as_object()) {
                for (k, v) in lobj {
                    if let Some(s) = v.as_str() {
                        locale.insert(k.clone(), s.to_string());
                    }
                }
            }
            let names = Names::new(locale.clone());
            let sub = req.get("fn").and_then(|v| v.as_str()).unwrap_or("");
            match sub {
                "label" => {
                    let slug = req.get("slug").and_then(|v| v.as_str());
                    let default = req.get("default").and_then(|v| v.as_str()).unwrap_or("-");
                    Ok(JsonValue::String(names.label(slug, default)))
                }
                "street" => {
                    let slug = req.get("slug").and_then(|v| v.as_str());
                    Ok(JsonValue::String(names.street(slug)))
                }
                "addr" => {
                    let st = req.get("street").and_then(|v| v.as_str());
                    let num = req.get("number").unwrap_or(&JsonValue::Null);
                    Ok(JsonValue::String(names.addr_json(st, num)))
                }
                "house_number" => Ok(JsonValue::String(house_number_json(
                    req.get("value").unwrap_or(&JsonValue::Null),
                ))),
                "english_text" => Ok(JsonValue::Bool(english_text(&locale))),
                _ => Err("unknown names fn".to_string()),
            }
        }
        "facts_validate" => {
            let f = req.get("facts").ok_or("missing facts")?;
            let raw_bytes = req
                .get("raw_hex")
                .and_then(|v| v.as_str())
                .map(decode_hex)
                .transpose()?;
            let stamp = req.get("stamp").and_then(|v| v.as_str());
            let character = req.get("character").and_then(|v| v.as_str());
            let validated = facts::validate(f, raw_bytes.as_deref(), stamp, character)?;
            let mut out = Map::new();
            out.insert(
                "marketingSupported".to_string(),
                JsonValue::Bool(facts::marketing_supported(Some(&validated))),
            );
            out.insert(
                "vehiclePrices".to_string(),
                facts::vehicle_prices(Some(&validated))
                    .map(JsonValue::Object)
                    .unwrap_or(JsonValue::Null),
            );
            out.insert(
                "nativeItemPrices".to_string(),
                facts::native_economy(Some(&validated), "itemPrices")
                    .cloned()
                    .map(JsonValue::Array)
                    .unwrap_or(JsonValue::Null),
            );
            out.insert(
                "nativeBanks".to_string(),
                facts::native_economy(Some(&validated), "banks")
                    .cloned()
                    .map(JsonValue::Array)
                    .unwrap_or(JsonValue::Null),
            );
            Ok(JsonValue::Object(out))
        }
        "facts_catalogue_amount" => {
            let val = req.get("value").unwrap_or(&JsonValue::Null);
            let amt = facts::catalogue_amount(val)?;
            Ok(Number::from_f64(amt)
                .map(JsonValue::Number)
                .unwrap_or(JsonValue::Null))
        }
        "facts_alcware" => {
            let val = req
                .get("value")
                .and_then(|v| v.as_str())
                .ok_or("Invalid renovation data")?;
            let rows = facts::alcware(val)?;
            Ok(JsonValue::Array(
                rows.into_iter()
                    .map(|(st, num, sz, ver, area)| {
                        JsonValue::Array(vec![
                            JsonValue::String(st),
                            JsonValue::Number(Number::from(num)),
                            JsonValue::String(sz),
                            JsonValue::Number(Number::from(ver)),
                            JsonValue::Number(Number::from(area)),
                        ])
                    })
                    .collect(),
            ))
        }
        "facts_resolve" => {
            let save = save_from_req(req);
            let baseline = parse_baseline(req.get("baseline").ok_or("missing baseline")?);
            let resolved = facts::resolve(&save, &baseline);
            Ok(serialize_buildings_map(&resolved))
        }
        "companion_fixture" => {
            let save = save_from_req(req);
            let validators: &[(&str, companion::ValidatorFn)] = &[
                ("first", validate_fixture_companion),
                ("second", validate_fixture_companion),
                ("optional", validate_fixture_companion),
            ];
            let res = companion::read(
                &save,
                "fixture",
                "fixture:report",
                "fixture:live",
                validators,
                &["first", "second"],
                &["fixture:"],
            );
            Ok(res.unwrap_or(JsonValue::Null))
        }
        "hart" => {
            let save = save_from_req(req);
            let mut out = Map::new();
            out.insert(
                "read".to_string(),
                hart::read(&save).unwrap_or(JsonValue::Null),
            );
            out.insert(
                "metadata".to_string(),
                hart::metadata(&save).unwrap_or(JsonValue::Null),
            );
            Ok(JsonValue::Object(out))
        }
        "rlo_planning_validate" => {
            let name = req
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or("missing name")?;
            let data = req.get("data").ok_or("missing data")?;
            rlo_planning::validate(name, data)
        }
        "rlo" => {
            let save = save_from_req(req);
            let mut out = Map::new();
            out.insert(
                "read".to_string(),
                rlo::read(&save).unwrap_or(JsonValue::Null),
            );
            out.insert(
                "metadata".to_string(),
                rlo::metadata(&save).unwrap_or(JsonValue::Null),
            );
            Ok(JsonValue::Object(out))
        }
        "economy" => {
            let save = save_from_req(req);
            let ctx = if let Some(reports) = req.get("reports").and_then(|v| v.as_object()) {
                EconomyContext::from_reports(reports.clone())
            } else {
                economy::context(&save)
            };
            let sub = req.get("fn").and_then(|v| v.as_str()).unwrap_or("");
            match sub {
                "reports" => Ok(JsonValue::Object(ctx.reports)),
                "planner" => Ok(ctx.planner(&save).unwrap_or(JsonValue::Null)),
                "footfall" => {
                    let mut m = Map::new();
                    for ((st, n), row) in ctx.footfall(&save) {
                        m.insert(format!("{st}#{n}"), row);
                    }
                    Ok(JsonValue::Object(m))
                }
                "catalogue" => Ok(match ctx.catalogue(&save) {
                    None => JsonValue::Null,
                    Some(cat) => {
                        let mut m = Map::new();
                        for (k, (p, w)) in cat {
                            let mut row = Map::new();
                            row.insert(
                                "p".to_string(),
                                Number::from_f64(p)
                                    .map(JsonValue::Number)
                                    .unwrap_or(JsonValue::Null),
                            );
                            row.insert(
                                "w".to_string(),
                                Number::from_f64(w)
                                    .map(JsonValue::Number)
                                    .unwrap_or(JsonValue::Null),
                            );
                            m.insert(k, JsonValue::Object(row));
                        }
                        JsonValue::Object(m)
                    }
                }),
                "price_unavailable" => {
                    let ids: Vec<String> = req
                        .get("identifiers")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    Ok(JsonValue::Array(
                        ctx.price_unavailable(&save, &ids)
                            .into_iter()
                            .map(JsonValue::String)
                            .collect(),
                    ))
                }
                "tables" => {
                    let rules = req.get("rules").ok_or("missing rules")?;
                    let prices = req.get("prices").ok_or("missing prices")?;
                    let (nr, np) = ctx.tables(&save, rules, prices);
                    Ok(JsonValue::Array(vec![nr, np]))
                }
                "hourly" => {
                    let eid = req
                        .get("employee_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let native = req
                        .get("native_hourly")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let (v, ok) = ctx.hourly(eid, native);
                    Ok(JsonValue::Array(vec![
                        Number::from_f64(v)
                            .map(JsonValue::Number)
                            .unwrap_or(JsonValue::Null),
                        JsonValue::Bool(ok),
                    ]))
                }
                "candidate_hourly" => {
                    let native = req
                        .get("native_hourly")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(f64::NAN);
                    let (v, ok) = ctx.candidate_hourly(native);
                    Ok(JsonValue::Array(vec![
                        Number::from_f64(v)
                            .map(JsonValue::Number)
                            .unwrap_or(JsonValue::Null),
                        JsonValue::Bool(ok),
                    ]))
                }
                "staffing_issues" => {
                    let st = req.get("street").and_then(|v| v.as_str()).unwrap_or("");
                    let num = req.get("number").and_then(|v| v.as_i64()).unwrap_or(0);
                    let opening: Option<Vec<Vec<[i64; 2]>>> = req
                        .get("opening")
                        .filter(|v| !v.is_null())
                        .and_then(|v| v.as_array())
                        .map(|days| {
                            days.iter()
                                .map(|d| {
                                    d.as_array()
                                        .map(|slots| {
                                            slots
                                                .iter()
                                                .filter_map(|s| {
                                                    let a = s.as_array()?;
                                                    Some([
                                                        a.first()?.as_i64()?,
                                                        a.get(1)?.as_i64()?,
                                                    ])
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default()
                                })
                                .collect()
                        });
                    Ok(JsonValue::Array(
                        ctx.staffing_issues((st, num), opening.as_deref())
                            .into_iter()
                            .map(JsonValue::String)
                            .collect(),
                    ))
                }
                "deduction" => {
                    let label = req.get("label").and_then(|v| v.as_str()).unwrap_or("");
                    Ok(ctx
                        .deduction(label)
                        .map(JsonValue::String)
                        .unwrap_or(JsonValue::Null))
                }
                "outside" => {
                    let addr = match (
                        req.get("street").and_then(|v| v.as_str()),
                        req.get("number").and_then(|v| v.as_i64()),
                    ) {
                        (Some(s), Some(n)) => Some((s, n)),
                        _ => None,
                    };
                    Ok(ctx.outside(addr).unwrap_or(JsonValue::Null))
                }
                "promotion_vector" => {
                    let current = req.get("current").ok_or("missing current")?;
                    let values = req.get("values").ok_or("missing values")?;
                    let own = req.get("own").and_then(|v| v.as_i64()).unwrap_or(0);
                    Ok(promotion_with_row(current, values, own)
                        .map(|n| JsonValue::Number(Number::from(n)))
                        .unwrap_or(JsonValue::Null))
                }
                "city_amount" => {
                    let amt = req.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let rev = req
                        .get("revenue")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    Ok(ctx
                        .city_amount(amt, rev)
                        .and_then(Number::from_f64)
                        .map(JsonValue::Number)
                        .unwrap_or(JsonValue::Null))
                }
                _ => Err("unknown economy fn".to_string()),
            }
        }
        "street_food" => {
            let save = save_from_req(req);
            let sub = req.get("fn").and_then(|v| v.as_str()).unwrap_or("");
            match sub {
                "read_meta" => {
                    let mut out = Map::new();
                    out.insert(
                        "read".to_string(),
                        street_food::read(&save)
                            .map(|d| d.to_json())
                            .unwrap_or(JsonValue::Null),
                    );
                    out.insert(
                        "metadata".to_string(),
                        street_food::metadata(&save).unwrap_or(JsonValue::Null),
                    );
                    Ok(JsonValue::Object(out))
                }
                "address_number" => {
                    let id = req.get("identity").and_then(|v| v.as_str()).unwrap_or("");
                    Ok(JsonValue::Number(Number::from(
                        street_food::address_number(id),
                    )))
                }
                "reserved" => {
                    let eid = req.get("employee_id").and_then(|v| v.as_str());
                    let assigned = req
                        .get("has_assigned_address")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    Ok(JsonValue::Bool(street_food::reserved(&save, eid, assigned)))
                }
                "statement" => {
                    let summary = req.get("summary").ok_or("missing summary")?;
                    Ok(street_food::statement(&save, summary).unwrap_or(JsonValue::Null))
                }
                "protected_sites" => Ok(JsonValue::Array(
                    street_food::protected_sites(&save)
                        .into_iter()
                        .map(|(st, n)| {
                            JsonValue::Array(vec![
                                JsonValue::String(st),
                                JsonValue::Number(Number::from(n)),
                            ])
                        })
                        .collect(),
                )),
                "restrict_supply" => {
                    let businesses = req
                        .get("businesses")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let mut supply = req.get("supply").cloned().ok_or("missing supply")?;
                    street_food::restrict_supply(&save, &businesses, &mut supply);
                    Ok(supply)
                }
                "planner" => {
                    let b_path = req
                        .get("buildings_path")
                        .and_then(|v| v.as_str())
                        .ok_or("missing buildings_path")?;
                    let r_path = req
                        .get("rules_path")
                        .and_then(|v| v.as_str())
                        .ok_or("missing rules_path")?;
                    let s_path = req
                        .get("stops_path")
                        .and_then(|v| v.as_str())
                        .ok_or("missing stops_path")?;
                    let baseline = cache.load_buildings(b_path)?;
                    let buildings = facts::resolve(&save, &baseline);
                    let rules = cache.load_json(r_path)?;
                    let stops = cache.load_json(s_path)?;
                    let mut locale = HashMap::new();
                    if let Some(lobj) = req.get("locale").and_then(|v| v.as_object()) {
                        for (k, v) in lobj {
                            if let Some(s) = v.as_str() {
                                locale.insert(k.clone(), s.to_string());
                            }
                        }
                    }
                    let names = Names::new(locale);
                    Ok(street_food::planner(
                        &save, &names, &buildings, &rules, &stops,
                    ))
                }
                _ => Err("unknown street_food fn".to_string()),
            }
        }
        "mods" => {
            let sub = req.get("fn").and_then(|v| v.as_str()).unwrap_or("");
            match sub {
                "calendar" => {
                    let raw = req.get("value").and_then(|v| v.as_str());
                    let cal = raw.and_then(mods::calendar);
                    let mut out = Map::new();
                    out.insert(
                        "calendar".to_string(),
                        cal.as_ref().map(|c| c.to_json()).unwrap_or(JsonValue::Null),
                    );
                    if let (Some(c), Some(day)) = (&cal, req.get("day").and_then(|v| v.as_i64())) {
                        out.insert(
                            "phase".to_string(),
                            Number::from_f64(mods::phase(c, day))
                                .map(JsonValue::Number)
                                .unwrap_or(JsonValue::Null),
                        );
                        out.insert(
                            "season".to_string(),
                            JsonValue::Number(Number::from(mods::season_of(c, day) as u64)),
                        );
                        out.insert(
                            "dayOfSeason".to_string(),
                            JsonValue::Number(Number::from(mods::day_of_season(c, day))),
                        );
                        if let Some(item) = req.get("item").and_then(|v| v.as_str()) {
                            let f = mods::factor(item, Some(c), day);
                            out.insert(
                                "factor".to_string(),
                                Number::from_f64(f)
                                    .map(JsonValue::Number)
                                    .unwrap_or(JsonValue::Null),
                            );
                            if let Some(base) = req.get("base").and_then(|v| v.as_f64()) {
                                out.insert(
                                    "salesRatio".to_string(),
                                    Number::from_f64(mods::sales_ratio(base, item, Some(c), day))
                                        .map(JsonValue::Number)
                                        .unwrap_or(JsonValue::Null),
                                );
                            }
                        }
                    }
                    Ok(JsonValue::Object(out))
                }
                "detect_caps" => {
                    let save = save_from_req(req);
                    let mut out = Map::new();
                    out.insert("detect".to_string(), mods::detect(&save));
                    out.insert("capabilities".to_string(), mods::capabilities(&save));
                    Ok(JsonValue::Object(out))
                }
                "vehicle_prices" => {
                    let save = save_from_req(req);
                    let mut baseline = BTreeMap::new();
                    if let Some(bobj) = req.get("baseline").and_then(|v| v.as_object()) {
                        for (k, v) in bobj {
                            if let Some(f) = v.as_f64() {
                                baseline.insert(k.clone(), f);
                            }
                        }
                    }
                    let non_motor: Vec<String> = req
                        .get("non_motor")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    let (prices, ok) = mods::vehicle_prices(&save, &baseline, &non_motor);
                    let mut pm = Map::new();
                    for (k, v) in prices {
                        pm.insert(
                            k,
                            Number::from_f64(v)
                                .map(JsonValue::Number)
                                .unwrap_or(JsonValue::Null),
                        );
                    }
                    Ok(JsonValue::Array(vec![
                        JsonValue::Object(pm),
                        JsonValue::Bool(ok),
                    ]))
                }
                "ee_technology" => {
                    let slug = req.get("slug").and_then(|v| v.as_str()).unwrap_or("");
                    Ok(match mods::ee_technology(slug) {
                        None => JsonValue::Null,
                        Some((k, t)) => JsonValue::Array(vec![
                            JsonValue::String(k),
                            JsonValue::Number(Number::from(t)),
                        ]),
                    })
                }
                "ee_office" => {
                    let save = save_from_req(req);
                    let st = req.get("street").and_then(|v| v.as_str()).unwrap_or("");
                    let num = req.get("number").and_then(|v| v.as_i64()).unwrap_or(0);
                    let btype = req
                        .get("business_type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let cap = req.get("capacity").and_then(|v| v.as_i64()).unwrap_or(0);
                    let mut out = Map::new();
                    out.insert(
                        "office".to_string(),
                        mods::ee_office(&save, (st, num), btype).unwrap_or(JsonValue::Null),
                    );
                    out.insert(
                        "capacity".to_string(),
                        JsonValue::Number(Number::from(mods::ee_office_capacity(
                            &save,
                            (st, num),
                            btype,
                            cap,
                        ))),
                    );
                    Ok(JsonValue::Object(out))
                }
                "ee_rent" => {
                    let vanilla = req.get("vanilla").and_then(|v| v.as_f64());
                    let row = req.get("row").ok_or("missing row")?;
                    let inputs = req.get("inputs").ok_or("missing inputs")?;
                    let owned = req.get("owned").and_then(|v| v.as_bool()).unwrap_or(false);
                    Ok(mods::ee_rent(vanilla, row, inputs, owned)
                        .and_then(Number::from_f64)
                        .map(JsonValue::Number)
                        .unwrap_or(JsonValue::Null))
                }
                _ => Err("unknown mods fn".to_string()),
            }
        }
        "save_file" => {
            let path = req
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("missing path")?;
            let max_bytes = req
                .get("max_bytes")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(DEFAULT_MAX_DECOMPRESSED_BYTES);
            let data = fs::read(path).map_err(|e| e.to_string())?;
            let sep_facts = match req.get("facts_path").and_then(|v| v.as_str()) {
                Some(fp) => Some(fs::read(fp).map_err(|e| e.to_string())?),
                None => None,
            };
            let mut save = load_save_bytes(&data, sep_facts.as_deref(), max_bytes)
                .map_err(|e| e.to_string())?;
            if req.get("live_source").and_then(|v| v.as_bool()) == Some(true) {
                save.live_source = true;
            }
            let summary_val: JsonValue =
                serde_json::from_str(&summarize_to_json(&save)).map_err(|e| e.to_string())?;
            let detect = mods::detect(&save);
            let caps = mods::capabilities(&save);
            let rlo_read = rlo::read(&save).unwrap_or(JsonValue::Null);
            let hart_read = hart::read(&save).unwrap_or(JsonValue::Null);
            let econ = economy::context(&save);
            let econ_planner = econ.planner(&save).unwrap_or(JsonValue::Null);
            let sf_read = street_food::read(&save)
                .map(|d| d.to_json())
                .unwrap_or(JsonValue::Null);
            let sf_protected: Vec<JsonValue> = street_food::protected_sites(&save)
                .into_iter()
                .map(|(st, n)| {
                    JsonValue::Array(vec![
                        JsonValue::String(st),
                        JsonValue::Number(Number::from(n)),
                    ])
                })
                .collect();

            let mut out = Map::new();
            out.insert("summary".to_string(), summary_val);
            out.insert("detect".to_string(), detect.clone());
            out.insert("capabilities".to_string(), caps);
            out.insert("rlo".to_string(), rlo_read);
            out.insert("hart".to_string(), hart_read);
            out.insert("economyPlanner".to_string(), econ_planner);
            out.insert("streetFood".to_string(), sf_read);
            out.insert(
                "streetFoodProtected".to_string(),
                JsonValue::Array(sf_protected),
            );

            if let Some(b_path) = req.get("buildings_path").and_then(|v| v.as_str()) {
                let baseline = cache.load_buildings(b_path)?;
                let resolved = facts::resolve(&save, &baseline);
                let mut diff_rows = Map::new();
                for (k, v) in &resolved {
                    if baseline.get(k) != Some(v) {
                        diff_rows.insert(format!("{}#{}", k.0, k.1), v.clone());
                    }
                }
                out.insert(
                    "resolvedBuildingCount".to_string(),
                    JsonValue::Number(Number::from(resolved.len() as u64)),
                );
                out.insert(
                    "resolvedBuildingDiffs".to_string(),
                    JsonValue::Object(diff_rows),
                );

                if detect.get("economyExpansion").is_some() {
                    let ee_inp = mods::ee_inputs(&save, &resolved, |row| {
                        let m = row.get("m").and_then(|v| v.as_f64())?;
                        let x = row.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let t = row.get("t").and_then(|v| v.as_str()).unwrap_or("");
                        if m <= 0.0 || t == "residential" {
                            None
                        } else {
                            Some(m * (1.0 + x / 100.0))
                        }
                    });
                    out.insert("eeInputs".to_string(), ee_inp.unwrap_or(JsonValue::Null));
                }

                if let (Some(r_path), Some(s_path)) = (
                    req.get("sf_rules_path").and_then(|v| v.as_str()),
                    req.get("sf_stops_path").and_then(|v| v.as_str()),
                ) {
                    let rules = cache.load_json(r_path)?;
                    let stops = cache.load_json(s_path)?;
                    let locale = req
                        .get("locale_path")
                        .and_then(|v| v.as_str())
                        .map(|lp| cache.load_locale(lp))
                        .unwrap_or_default();
                    let names = Names::new(locale);
                    let sf_plan = street_food::planner(&save, &names, &resolved, &rules, &stops);
                    out.insert("streetFoodPlanner".to_string(), sf_plan);

                    let mut addr_labels = Vec::new();
                    if let Some(bregs) = save.root_prop("BuildingRegistrations") {
                        for reg in save.items(bregs) {
                            if reg.tag != TAG_OBJ {
                                continue;
                            }
                            if let Some(addr) = save
                                .get_prop_by_name(reg.payload, "Address")
                                .and_then(|v| save.address(v))
                            {
                                let btype = save
                                    .get_prop_by_name(reg.payload, "businessTypeName")
                                    .and_then(|v| save.value_as_str(v));
                                addr_labels.push((
                                    names.addr(Some((addr.0.as_str(), addr.1))),
                                    names.label(btype, "-"),
                                ));
                            }
                        }
                    }
                    addr_labels.sort();
                    addr_labels.truncate(15);
                    out.insert(
                        "namesSample".to_string(),
                        JsonValue::Array(
                            addr_labels
                                .into_iter()
                                .map(|(a, l)| {
                                    JsonValue::Array(vec![
                                        JsonValue::String(a),
                                        JsonValue::String(l),
                                    ])
                                })
                                .collect(),
                        ),
                    );
                }
            }

            Ok(JsonValue::Object(out))
        }
        _ => Err(format!("unknown op: {op}")),
    }
}

fn decode_hex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err("odd hex".to_string());
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let b = s.as_bytes();
    for i in (0..b.len()).step_by(2) {
        let hi = hex_nibble(b[i])?;
        let lo = hex_nibble(b[i + 1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err("bad hex".to_string()),
    }
}

fn run_batch() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut cache = BatchCache::new();
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<JsonValue>(trimmed) {
            Ok(JsonValue::Object(req)) => match handle_request(&req, &mut cache) {
                Ok(res) => {
                    let mut m = Map::new();
                    m.insert("ok".to_string(), JsonValue::Bool(true));
                    m.insert("result".to_string(), res);
                    JsonValue::Object(m)
                }
                Err(err) => {
                    let mut m = Map::new();
                    m.insert("ok".to_string(), JsonValue::Bool(false));
                    m.insert("error".to_string(), JsonValue::String(err));
                    JsonValue::Object(m)
                }
            },
            _ => {
                let mut m = Map::new();
                m.insert("ok".to_string(), JsonValue::Bool(false));
                m.insert(
                    "error".to_string(),
                    JsonValue::String("invalid request json".to_string()),
                );
                JsonValue::Object(m)
            }
        };
        let _ = writeln!(out, "{resp}");
        let _ = out.flush();
    }
    0
}

fn run_extract_one(
    save_path: &str,
    data_dir: &Path,
    static_data: &StaticData,
    locale_path: Option<&str>,
    history_path: Option<&str>,
    facts_path: Option<&str>,
    locale_cache: &mut HashMap<String, Names>,
) -> Result<JsonValue, String> {
    let raw = fs::read(save_path).map_err(|e| format!("cannot read {save_path}: {e}"))?;
    let facts_bytes = match facts_path {
        Some(fp) => Some(fs::read(fp).map_err(|e| format!("cannot read {fp}: {e}"))?),
        None => None,
    };
    let save = load_save_bytes(&raw, facts_bytes.as_deref(), DEFAULT_MAX_DECOMPRESSED_BYTES)
        .map_err(|e| e.to_string())?;
    let names = if let Some(lp) = locale_path {
        if let Some(cached) = locale_cache.get(lp) {
            cached.clone()
        } else {
            let txt = fs::read_to_string(lp).map_err(|e| format!("cannot read {lp}: {e}"))?;
            let parsed = Names::from_locale_json(&txt);
            locale_cache.insert(lp.to_string(), parsed.clone());
            parsed
        }
    } else {
        let bundled = data_dir.join("web").join("py").join("gametext.json");
        let key = bundled.to_string_lossy().to_string();
        if let Some(cached) = locale_cache.get(&key) {
            cached.clone()
        } else if let Ok(txt) = fs::read_to_string(&bundled) {
            let parsed = Names::from_locale_json(&txt);
            locale_cache.insert(key, parsed.clone());
            parsed
        } else {
            Names::default()
        }
    };
    let mut history = History::from_path(history_path.map(Path::new));
    let source = Path::new(save_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("save.hsg")
        .to_string();
    let generated = format_system_time(std::time::SystemTime::now());
    let saved = fs::metadata(save_path)
        .and_then(|m| m.modified())
        .map(format_system_time)
        .unwrap_or_else(|_| generated.clone());
    let meta = BuildMeta {
        source,
        generated,
        saved,
    };
    dashboard::extract(save, names, static_data.clone(), &mut history, meta)
        .map_err(|e| e.to_string())
}

fn format_system_time(t: std::time::SystemTime) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let secs = t
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let hour = tod / 3600;
    let minute = (tod % 3600) / 60;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let mon = MONTHS[(m as usize).saturating_sub(1).min(11)];
    format!("{d:02} {mon} {year:04}, {hour:02}:{minute:02}")
}

fn run_phase2_batch(data_dir: &Path) -> i32 {
    let static_data = StaticData::from_dir(data_dir);
    let mut locale_cache: HashMap<String, Names> = HashMap::new();
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<JsonValue>(trimmed) {
            Err(e) => {
                let mut m = Map::new();
                m.insert("ok".to_string(), JsonValue::Bool(false));
                m.insert("error".to_string(), JsonValue::String(e.to_string()));
                JsonValue::Object(m)
            }
            Ok(req) => {
                let path = req.get("path").and_then(|v| v.as_str()).unwrap_or("");
                let locale_path = req.get("localePath").and_then(|v| v.as_str());
                let history_path = req.get("historyPath").and_then(|v| v.as_str());
                let facts_path = req.get("factsPath").and_then(|v| v.as_str());
                match run_extract_one(
                    path,
                    data_dir,
                    &static_data,
                    locale_path,
                    history_path,
                    facts_path,
                    &mut locale_cache,
                ) {
                    Ok(payload) => {
                        let mut m = Map::new();
                        m.insert("ok".to_string(), JsonValue::Bool(true));
                        m.insert("payload".to_string(), payload);
                        JsonValue::Object(m)
                    }
                    Err(e) => {
                        let mut m = Map::new();
                        m.insert("ok".to_string(), JsonValue::Bool(false));
                        m.insert("error".to_string(), JsonValue::String(e));
                        JsonValue::Object(m)
                    }
                }
            }
        };
        let serialized = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".to_string());
        if out.write_all(serialized.as_bytes()).is_err()
            || out.write_all(b"\n").is_err()
            || out.flush().is_err()
        {
            break;
        }
    }
    0
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!(
            "usage: ba-cli [--phase1-batch | --phase2-batch | --extract <path> | <save.hsg> [--summary|--decode-only] [--max-bytes N]]"
        );
        process::exit(2);
    }
    if args[0] == "--phase1-batch" {
        process::exit(run_batch());
    }
    if args[0] == "--phase2-batch" {
        let mut data_dir = ".".to_string();
        let mut i = 1;
        while i < args.len() {
            if args[i] == "--data-dir" && i + 1 < args.len() {
                data_dir = args[i + 1].clone();
                i += 2;
            } else {
                i += 1;
            }
        }
        process::exit(run_phase2_batch(Path::new(&data_dir)));
    }
    if args[0] == "--extract" {
        let mut save_path: Option<String> = None;
        let mut data_dir = ".".to_string();
        let mut locale_path: Option<String> = None;
        let mut history_path: Option<String> = None;
        let mut facts_path: Option<String> = None;
        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--data-dir" if i + 1 < args.len() => {
                    data_dir = args[i + 1].clone();
                    i += 2;
                }
                "--locale" if i + 1 < args.len() => {
                    locale_path = Some(args[i + 1].clone());
                    i += 2;
                }
                "--history" if i + 1 < args.len() => {
                    history_path = Some(args[i + 1].clone());
                    i += 2;
                }
                "--facts" if i + 1 < args.len() => {
                    facts_path = Some(args[i + 1].clone());
                    i += 2;
                }
                other if !other.starts_with("--") && save_path.is_none() => {
                    save_path = Some(other.to_string());
                    i += 1;
                }
                other => {
                    eprintln!("unexpected argument: {other}");
                    process::exit(2);
                }
            }
        }
        let Some(sp) = save_path else {
            eprintln!("missing save path for --extract");
            process::exit(2);
        };
        let dd = Path::new(&data_dir);
        let static_data = StaticData::from_dir(dd);
        let mut cache = HashMap::new();
        match run_extract_one(
            &sp,
            dd,
            &static_data,
            locale_path.as_deref(),
            history_path.as_deref(),
            facts_path.as_deref(),
            &mut cache,
        ) {
            Ok(payload) => {
                let s = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
                let stdout = io::stdout();
                let mut lock = stdout.lock();
                if lock.write_all(s.as_bytes()).is_err() || lock.write_all(b"\n").is_err() {
                    process::exit(1);
                }
            }
            Err(e) => {
                eprintln!("{e}");
                process::exit(1);
            }
        }
        return;
    }

    let mut path: Option<String> = None;
    let mut decode_only = false;
    let mut limit: usize = DEFAULT_MAX_DECOMPRESSED_BYTES;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--summary" => decode_only = false,
            "--decode-only" => decode_only = true,
            "--max-bytes" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("--max-bytes requires a value");
                    process::exit(2);
                }
                limit = match args[i].parse::<usize>() {
                    Ok(n) if n > 0 => n,
                    _ => {
                        eprintln!("--max-bytes must be a positive integer");
                        process::exit(2);
                    }
                };
            }
            arg if arg.starts_with("--") => {
                eprintln!("unknown flag: {arg}");
                process::exit(2);
            }
            arg => {
                if path.is_some() {
                    eprintln!("unexpected argument: {arg}");
                    process::exit(2);
                }
                path = Some(arg.to_string());
            }
        }
        i += 1;
    }

    let Some(path) = path else {
        eprintln!("missing input path");
        process::exit(2);
    };

    if decode_only {
        let raw = match fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("cannot read {path}: {e}");
                process::exit(1);
            }
        };
        match decode_save(&raw, limit) {
            Ok(save) => {
                println!(
                    "ok objects={} refs={} decompressed={}",
                    save.objects.len(),
                    save.refs.len(),
                    save.decompressed_bytes
                );
            }
            Err(e) => {
                eprintln!("{e}");
                process::exit(1);
            }
        }
        return;
    }

    let file = match File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("cannot open {path}: {e}");
            process::exit(1);
        }
    };
    let est_hint = file
        .metadata()
        .ok()
        .map(|m| (m.len() as usize).saturating_mul(12).min(limit));
    let reader = BufReader::with_capacity(64 * 1024, file);
    match decode_reader_and_summarize(reader, limit, est_hint) {
        Ok(json) => {
            let stdout = io::stdout();
            let mut lock = stdout.lock();
            if lock.write_all(json.as_bytes()).is_err() || lock.write_all(b"\n").is_err() {
                process::exit(1);
            }
        }
        Err(e) => {
            eprintln!("{e}");
            process::exit(1);
        }
    }
}
