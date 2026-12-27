use std::collections::HashMap;

use serde_json::Value as JsonValue;

pub const LANGUAGE_KEY: &str = "menu_options_others_language";
pub const ENGLISH_WORD: &str = "Language";

const STREET_WORDS: &[&str] = &[
    "twentyfirst",
    "twentysecond",
    "twentythird",
    "twentyfourth",
    "twentyfifth",
    "twentysixth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
    "twentieth",
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "broadway",
    "hamptons",
    "hovgaard",
    "oceancrest",
    "oldmerchant",
    "easthamptons",
    "legacy",
    "airport",
    "cottage",
    "harbor",
    "avenue",
    "street",
    "road",
    "lane",
    "turnpike",
    "way",
    "pier",
];

fn street_fix(part: &str) -> &str {
    match part {
        "Oceancrest" => "Ocean Crest",
        "Oldmerchant" => "Old Merchant",
        "Easthamptons" => "East Hamptons",
        "Twentyfirst" => "21st",
        "Twentysecond" => "22nd",
        "Twentythird" => "23rd",
        "Twentyfourth" => "24th",
        "Twentyfifth" => "25th",
        "Twentysixth" => "26th",
        _ => part,
    }
}

pub fn english_text(table: &HashMap<String, String>) -> bool {
    match table.get(LANGUAGE_KEY) {
        None => true,
        Some(word) => word.trim().to_lowercase() == ENGLISH_WORD.to_lowercase(),
    }
}

pub fn parse_locale_ordered(raw: &str) -> (HashMap<String, String>, Vec<String>) {
    let Ok(JsonValue::Object(map)) = serde_json::from_str::<JsonValue>(raw) else {
        return (HashMap::new(), Vec::new());
    };
    let mut out = HashMap::with_capacity(map.len());
    let mut order = Vec::with_capacity(map.len());
    for (k, v) in map {
        if let JsonValue::String(s) = v {
            if !out.contains_key(&k) {
                order.push(k.clone());
            }
            out.insert(k, s);
        }
    }
    (out, order)
}

pub fn parse_locale_json(raw: &str) -> HashMap<String, String> {
    parse_locale_ordered(raw).0
}

pub fn plain_slug_text(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '\'' | '.' | '&' | '-'))
        .collect()
}

fn capitalize_py(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(s.len());
    for c in first.to_uppercase() {
        out.push(c);
    }
    for rest in chars {
        for c in rest.to_lowercase() {
            out.push(c);
        }
    }
    out
}

fn title_py(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_cased = false;
    for ch in s.chars() {
        let is_cased = ch.is_lowercase() || ch.is_uppercase();
        if is_cased {
            if prev_cased {
                for c in ch.to_lowercase() {
                    out.push(c);
                }
            } else {
                for c in ch.to_uppercase() {
                    out.push(c);
                }
            }
            prev_cased = true;
        } else {
            out.push(ch);
            prev_cased = false;
        }
    }
    out
}

pub fn house_number_i64(value: i64) -> String {
    value.to_string()
}

pub fn house_number_json(value: &JsonValue) -> String {
    match value {
        JsonValue::Bool(_) => "-".to_string(),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else if let Some(f) = n.as_f64() {
                if f.is_finite() && f.fract() == 0.0 {
                    format!("{f:.0}")
                } else {
                    digits_only(&f.to_string())
                }
            } else {
                "-".to_string()
            }
        }
        JsonValue::Null => "-".to_string(),
        JsonValue::String(s) => digits_only(s),
        other => digits_only(&other.to_string()),
    }
}

fn digits_only(s: &str) -> String {
    let out: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if out.is_empty() { "-".to_string() } else { out }
}

#[derive(Clone, Debug, Default)]
pub struct Names {
    pub locale: HashMap<String, String>,
    pub locale_order: Vec<String>,
}

impl Names {
    pub fn new(locale: HashMap<String, String>) -> Self {
        let mut locale_order: Vec<String> = locale.keys().cloned().collect();
        locale_order.sort();
        Self {
            locale,
            locale_order,
        }
    }

    pub fn from_ordered(locale: HashMap<String, String>, locale_order: Vec<String>) -> Self {
        Self {
            locale,
            locale_order,
        }
    }

    pub fn from_locale_json(raw: &str) -> Self {
        let (locale, locale_order) = parse_locale_ordered(raw);
        Self {
            locale,
            locale_order,
        }
    }

    pub fn update_from_ordered(
        &mut self,
        other: HashMap<String, String>,
        other_order: Vec<String>,
    ) {
        for k in other_order {
            if let Some(v) = other.get(&k) {
                if !self.locale.contains_key(&k) {
                    self.locale_order.push(k.clone());
                }
                self.locale.insert(k, v.clone());
            }
        }
    }

    pub fn label(&self, slug: Option<&str>, default: &str) -> String {
        let Some(slug) = slug else {
            return default.to_string();
        };
        if slug.is_empty() {
            return default.to_string();
        }
        if let Some(text) = self.locale.get(slug)
            && !text.is_empty()
        {
            return text.clone();
        }
        let tail = match slug.split_once('_') {
            Some((_, after)) => after.to_string(),
            None => slug.replace("ba:", ""),
        };
        let spaced = tail.replace(['-', '_'], " ");
        let mut separated = String::with_capacity(spaced.len() + 4);
        let chars: Vec<char> = spaced.chars().collect();
        for (i, &ch) in chars.iter().enumerate() {
            if i > 0 && chars[i - 1].is_ascii_lowercase() && ch.is_ascii_digit() {
                separated.push(' ');
            }
            separated.push(ch);
        }
        plain_slug_text(&title_py(&separated))
    }

    pub fn street(&self, slug: Option<&str>) -> String {
        let Some(slug) = slug else {
            return "-".to_string();
        };
        if slug.is_empty() {
            return "-".to_string();
        }
        let tail = slug.replace("ba:street_", "");
        let mut parts: Vec<String> = Vec::new();
        let mut rest = tail.as_str();
        while !rest.is_empty() {
            let mut matched = false;
            for &w in STREET_WORDS {
                if let Some(after) = rest.strip_prefix(w) {
                    parts.push(capitalize_py(w));
                    rest = after;
                    matched = true;
                    break;
                }
            }
            if !matched {
                parts.push(capitalize_py(rest));
                break;
            }
        }
        let joined: Vec<&str> = parts.iter().map(|p| street_fix(p.as_str())).collect();
        plain_slug_text(&joined.join(" "))
    }

    pub fn addr(&self, address: Option<(&str, i64)>) -> String {
        let Some((street, num)) = address else {
            return "-".to_string();
        };
        format!("{} {}", house_number_i64(num), self.street(Some(street)))
    }

    pub fn addr_json(&self, street: Option<&str>, number: &JsonValue) -> String {
        let Some(street) = street else {
            return "-".to_string();
        };
        format!(
            "{} {}",
            house_number_json(number),
            self.street(Some(street))
        )
    }
}
