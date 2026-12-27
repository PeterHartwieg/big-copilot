use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{Map, Number, Value as JsonValue};

pub const HISTORY_DAYS: usize = 60;
pub const TREND_WINDOW: i64 = 7;
pub const BROWSER_HISTORY_DAYS: usize = 14;
pub const BROWSER_HISTORY_CHARACTERS: usize = 8;

pub fn prune_days(store: &mut Map<String, JsonValue>, keep: usize, day: Option<i64>) {
    let mut keys: Vec<(i64, String)> = store
        .keys()
        .filter_map(|k| k.parse::<i64>().ok().map(|n| (n, k.clone())))
        .collect();
    keys.sort_by_key(|(n, _)| *n);
    let drop: Vec<String> = match day {
        None => {
            if keys.len() > keep {
                keys[..keys.len() - keep]
                    .iter()
                    .map(|(_, k)| k.clone())
                    .collect()
            } else {
                Vec::new()
            }
        }
        Some(d) => {
            let before: Vec<&String> = keys
                .iter()
                .filter(|(n, _)| *n <= d)
                .map(|(_, k)| k)
                .collect();
            let after: Vec<&String> = keys
                .iter()
                .filter(|(n, _)| *n > d)
                .map(|(_, k)| k)
                .collect();
            let mut out = Vec::new();
            if before.len() > keep {
                out.extend(before[..before.len() - keep].iter().map(|s| (*s).clone()));
            }
            if after.len() > keep {
                out.extend(after[..after.len() - keep].iter().map(|s| (*s).clone()));
            }
            out
        }
    };
    for old in drop {
        store.shift_remove(&old);
    }
}

fn validate_book(raw: &str) -> Result<Map<String, JsonValue>, String> {
    let whole: JsonValue = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let Some(obj) = whole.as_object() else {
        return Err("no characters table".to_string());
    };
    let book = match obj.get("characters") {
        None => Map::new(),
        Some(JsonValue::Object(b)) => b.clone(),
        Some(_) => return Err("no characters table".to_string()),
    };
    for record in book.values() {
        let Some(rec) = record.as_object() else {
            return Err("invalid character record".to_string());
        };
        for name in ["days", "ledger", "rivalry", "recipes", "lineNames"] {
            if let Some(table_val) = rec.get(name) {
                let Some(table) = table_val.as_object() else {
                    return Err(format!("invalid {name} table"));
                };
                if matches!(name, "days" | "ledger" | "rivalry") {
                    for (day_str, entry) in table {
                        day_str
                            .parse::<i64>()
                            .map_err(|_| format!("invalid {name} day"))?;
                        if !entry.is_object() {
                            return Err(format!("invalid {name} day record"));
                        }
                    }
                }
            }
        }
    }
    Ok(book)
}

#[derive(Clone, Debug)]
enum HistoryBackend {
    None,
    File(PathBuf),
    Memory(Option<String>),
}

#[derive(Clone, Debug)]
pub struct History {
    backend: HistoryBackend,
    pub writable: bool,
    pub set_aside_bad: bool,
    pub book: Map<String, JsonValue>,
    touched: HashSet<(String, String)>,
    retention: Option<(String, usize, usize, Option<i64>)>,
    last_written: Option<String>,
}

impl History {
    pub fn none() -> Self {
        Self {
            backend: HistoryBackend::None,
            writable: true,
            set_aside_bad: false,
            book: Map::new(),
            touched: HashSet::new(),
            retention: None,
            last_written: None,
        }
    }

    pub fn from_path(path: Option<&Path>) -> Self {
        let mut h = Self {
            backend: match path {
                Some(p) => HistoryBackend::File(p.to_path_buf()),
                None => HistoryBackend::None,
            },
            writable: true,
            set_aside_bad: false,
            book: Map::new(),
            touched: HashSet::new(),
            retention: None,
            last_written: None,
        };
        h.book = h.load();
        h
    }

    pub fn from_memory(initial: Option<String>) -> Self {
        let mut h = Self {
            backend: HistoryBackend::Memory(initial.filter(|s| !s.is_empty())),
            writable: true,
            set_aside_bad: false,
            book: Map::new(),
            touched: HashSet::new(),
            retention: None,
            last_written: None,
        };
        h.book = h.load();
        h
    }

    fn load(&mut self) -> Map<String, JsonValue> {
        match &self.backend {
            HistoryBackend::None => Map::new(),
            HistoryBackend::File(path) => {
                if !path.exists() {
                    return Map::new();
                }
                match std::fs::read_to_string(path) {
                    Ok(raw) => match validate_book(&raw) {
                        Ok(book) => book,
                        Err(_) => {
                            self.writable = false;
                            self.set_aside_bad = true;
                            let mut bad = path.as_os_str().to_os_string();
                            bad.push(".bad");
                            let _ = std::fs::rename(path, PathBuf::from(bad));
                            Map::new()
                        }
                    },
                    Err(_) => {
                        self.writable = false;
                        Map::new()
                    }
                }
            }
            HistoryBackend::Memory(opt) => {
                let Some(raw) = opt.as_deref() else {
                    return Map::new();
                };
                match validate_book(raw) {
                    Ok(book) => book,
                    Err(_) => {
                        self.writable = false;
                        self.set_aside_bad = true;
                        Map::new()
                    }
                }
            }
        }
    }

    fn record_mut(&mut self, character: &str) -> &mut Map<String, JsonValue> {
        if !self.book.contains_key(character) || !self.book[character].is_object() {
            self.book
                .insert(character.to_string(), JsonValue::Object(Map::new()));
        }
        self.book
            .get_mut(character)
            .and_then(|v| v.as_object_mut())
            .unwrap()
    }

    pub fn demand(&mut self, character: &str, day: i64, snapshot: JsonValue) -> JsonValue {
        let rec = self.record_mut(character);
        if !rec.get("days").is_some_and(|v| v.is_object()) {
            rec.insert("days".to_string(), JsonValue::Object(Map::new()));
        }
        let store = rec.get_mut("days").and_then(|v| v.as_object_mut()).unwrap();
        store.insert(day.to_string(), snapshot);
        prune_days(store, HISTORY_DAYS, Some(day));

        let mut earlier: Vec<(i64, String)> = store
            .keys()
            .filter_map(|k| k.parse::<i64>().ok().map(|n| (n, k.clone())))
            .filter(|(n, _)| *n < day)
            .collect();
        earlier.sort_by_key(|(n, _)| *n);

        let mut out = Map::new();
        if earlier.is_empty() {
            out.insert("was".to_string(), JsonValue::Object(Map::new()));
            out.insert("span".to_string(), JsonValue::Number(Number::from(0)));
            out.insert(
                "days".to_string(),
                JsonValue::Number(Number::from(store.len() as u64)),
            );
            return JsonValue::Object(out);
        }
        let target = day - TREND_WINDOW;
        let (ref_day, ref_key) = earlier
            .iter()
            .min_by_key(|(n, _)| (n - target).abs())
            .unwrap();
        out.insert(
            "was".to_string(),
            store
                .get(ref_key)
                .cloned()
                .unwrap_or_else(|| JsonValue::Object(Map::new())),
        );
        out.insert(
            "span".to_string(),
            JsonValue::Number(Number::from(day - ref_day)),
        );
        out.insert(
            "days".to_string(),
            JsonValue::Number(Number::from(store.len() as u64)),
        );
        JsonValue::Object(out)
    }

    pub fn ledger_entries(&mut self, character: &str) -> Vec<JsonValue> {
        let rec = self.record_mut(character);
        let Some(store) = rec.get("ledger").and_then(|v| v.as_object()) else {
            return Vec::new();
        };
        let mut keys: Vec<(i64, &String)> = store
            .keys()
            .filter_map(|k| k.parse::<i64>().ok().map(|n| (n, k)))
            .collect();
        keys.sort_by_key(|(n, _)| *n);
        keys.into_iter()
            .map(|(n, k)| {
                let mut entry = store
                    .get(k)
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                entry.insert("day".to_string(), JsonValue::Number(Number::from(n)));
                JsonValue::Object(entry)
            })
            .collect()
    }

    pub fn ledger(
        &mut self,
        character: &str,
        day: i64,
        entry: Map<String, JsonValue>,
    ) -> Vec<JsonValue> {
        let rec = self.record_mut(character);
        if !rec.get("ledger").is_some_and(|v| v.is_object()) {
            rec.insert("ledger".to_string(), JsonValue::Object(Map::new()));
        }
        let store = rec
            .get_mut("ledger")
            .and_then(|v| v.as_object_mut())
            .unwrap();
        let mut merged = store
            .get(&day.to_string())
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        for (k, v) in entry {
            merged.insert(k, v);
        }
        store.insert(day.to_string(), JsonValue::Object(merged));
        prune_days(store, HISTORY_DAYS, Some(day));

        let mut keys: Vec<(i64, String)> = store
            .keys()
            .filter_map(|k| k.parse::<i64>().ok().map(|n| (n, k.clone())))
            .filter(|(n, _)| *n <= day)
            .collect();
        keys.sort_by_key(|(n, _)| *n);
        keys.into_iter()
            .map(|(n, k)| {
                let mut row = store
                    .get(&k)
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                row.insert("day".to_string(), JsonValue::Number(Number::from(n)));
                JsonValue::Object(row)
            })
            .collect()
    }

    pub fn rivalry(
        &mut self,
        character: &str,
        day: i64,
        today: JsonValue,
        earlier: &[(i64, JsonValue)],
    ) -> Vec<JsonValue> {
        let rec = self.record_mut(character);
        if !rec.get("rivalry").is_some_and(|v| v.is_object()) {
            rec.insert("rivalry".to_string(), JsonValue::Object(Map::new()));
        }
        let store = rec
            .get_mut("rivalry")
            .and_then(|v| v.as_object_mut())
            .unwrap();
        for (past, record) in earlier {
            let k = past.to_string();
            if !store.contains_key(&k) {
                store.insert(k, record.clone());
            }
        }
        store.insert(day.to_string(), today);
        prune_days(store, HISTORY_DAYS, Some(day));

        let mut keys: Vec<(i64, String)> = store
            .keys()
            .filter_map(|k| k.parse::<i64>().ok().map(|n| (n, k.clone())))
            .filter(|(n, _)| *n <= day)
            .collect();
        keys.sort_by_key(|(n, _)| *n);
        keys.into_iter()
            .map(|(n, k)| {
                let mut row = store
                    .get(&k)
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                row.insert("day".to_string(), JsonValue::Number(Number::from(n)));
                JsonValue::Object(row)
            })
            .collect()
    }

    pub fn payback_mut(&mut self, character: &str) -> &mut Map<String, JsonValue> {
        let rec = self.record_mut(character);
        if !rec.get("payback").is_some_and(|v| v.is_object()) {
            rec.insert("payback".to_string(), JsonValue::Object(Map::new()));
        }
        let store = rec
            .get_mut("payback")
            .and_then(|v| v.as_object_mut())
            .unwrap();
        for part in ["sites", "chains", "vehicleFees"] {
            if !store.get(part).is_some_and(|v| v.is_object()) {
                store.insert(part.to_string(), JsonValue::Object(Map::new()));
            }
        }
        store
    }

    pub fn named(
        &mut self,
        character: &str,
        updates: Option<&[(String, Option<String>)]>,
    ) -> Map<String, JsonValue> {
        let rec = self.record_mut(character);
        if !rec.get("lineNames").is_some_and(|v| v.is_object()) {
            rec.insert("lineNames".to_string(), JsonValue::Object(Map::new()));
        }
        if let Some(ups) = updates {
            for (rid, slug) in ups {
                self.touched.insert((character.to_string(), rid.clone()));
                let store = self
                    .book
                    .get_mut(character)
                    .and_then(|v| v.as_object_mut())
                    .and_then(|r| r.get_mut("lineNames"))
                    .and_then(|v| v.as_object_mut())
                    .unwrap();
                match slug {
                    Some(s) if !s.is_empty() => {
                        store.insert(rid.clone(), JsonValue::String(s.clone()));
                    }
                    _ => {
                        store.shift_remove(rid);
                    }
                }
            }
        }
        self.book
            .get(character)
            .and_then(|v| v.as_object())
            .and_then(|r| r.get("lineNames"))
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default()
    }

    pub fn keep_recent(
        &mut self,
        character: &str,
        days: usize,
        characters: usize,
        day: Option<i64>,
    ) {
        self.retention = Some((character.to_string(), days, characters, day));
        if let Some(val) = self.book.shift_remove(character) {
            self.book.insert(character.to_string(), val);
        }
        let keys: Vec<String> = self.book.keys().cloned().collect();
        if keys.len() > characters {
            for old in &keys[..keys.len() - characters] {
                self.book.shift_remove(old);
            }
        }
        for (name, record) in self.book.iter_mut() {
            if let Some(obj) = record.as_object_mut()
                && let Some(days_map) = obj.get_mut("days").and_then(|v| v.as_object_mut())
            {
                let anchor = if name == character { day } else { None };
                prune_days(days_map, days, anchor);
            }
        }
    }

    pub fn write(&mut self) -> bool {
        if matches!(self.backend, HistoryBackend::None) {
            return true;
        }
        if !self.writable {
            return false;
        }
        let disk = self.load();
        if !self.writable {
            return false;
        }
        let has_retention = self.retention.is_some();
        for (character, record) in &disk {
            if has_retention {
                let existing = self
                    .book
                    .shift_remove(character)
                    .unwrap_or_else(|| record.clone());
                self.book.insert(character.clone(), existing);
            } else if !self.book.contains_key(character) {
                self.book.insert(character.clone(), record.clone());
            }
        }
        if let Some((ref ch, days, chars, day)) = self.retention.clone() {
            self.keep_recent(ch, days, chars, day);
        }
        for (character, ours_val) in self.book.iter_mut() {
            let Some(ours) = ours_val.as_object_mut() else {
                continue;
            };
            let empty_map = Map::new();
            let theirs = disk
                .get(character)
                .and_then(|v| v.as_object())
                .unwrap_or(&empty_map);
            ours.shift_remove("staffingEvidence");
            let mut names = theirs
                .get("lineNames")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            let mine = ours
                .get("lineNames")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            let mut all_rids: Vec<String> = names.keys().cloned().collect();
            for k in mine.keys() {
                if !names.contains_key(k) {
                    all_rids.push(k.clone());
                }
            }
            for rid in all_rids {
                if self.touched.contains(&(character.clone(), rid.clone())) {
                    if let Some(v) = mine.get(&rid) {
                        names.insert(rid, v.clone());
                    } else {
                        names.shift_remove(&rid);
                    }
                }
            }
            ours.insert("lineNames".to_string(), JsonValue::Object(names));

            let mut learnt = theirs
                .get("recipes")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            if let Some(ours_rec) = ours.get("recipes").and_then(|v| v.as_object()) {
                for (k, v) in ours_rec {
                    learnt.insert(k.clone(), v.clone());
                }
            }
            ours.insert("recipes".to_string(), JsonValue::Object(learnt));
        }

        let mut root = Map::new();
        root.insert(
            "characters".to_string(),
            JsonValue::Object(self.book.clone()),
        );
        let serialized = match serde_json::to_string(&JsonValue::Object(root)) {
            Ok(s) => s,
            Err(_) => return false,
        };
        match &self.backend {
            HistoryBackend::None => true,
            HistoryBackend::Memory(_) => {
                self.last_written = Some(serialized.clone());
                self.backend = HistoryBackend::Memory(Some(serialized));
                true
            }
            HistoryBackend::File(path) => {
                let mut tmp = path.as_os_str().to_os_string();
                tmp.push(".tmp");
                let tmp_path = PathBuf::from(tmp);
                if std::fs::write(&tmp_path, serialized.as_bytes()).is_err() {
                    let _ = std::fs::remove_file(&tmp_path);
                    return false;
                }
                if std::fs::rename(&tmp_path, path).is_err() {
                    let _ = std::fs::remove_file(&tmp_path);
                    return false;
                }
                self.last_written = Some(serialized);
                true
            }
        }
    }

    pub fn serialized(&self) -> Option<&str> {
        self.last_written.as_deref()
    }
}
