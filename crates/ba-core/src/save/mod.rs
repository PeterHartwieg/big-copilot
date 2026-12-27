pub mod arena;
pub mod decoder;
pub mod names;
pub mod stream;
pub mod summary;

use std::fmt;

use serde_json::Value as JsonValue;

use crate::facts;

pub const DEFAULT_MAX_DECOMPRESSED_BYTES: usize = 512 * 1024 * 1024;
pub const MAX_DEPTH: usize = 128;

#[derive(Debug)]
pub enum DecodeError {
    InvalidLimit(&'static str),
    LimitExceeded,
    Gzip(&'static str),
    Format(&'static str),
    Facts(String),
}

impl DecodeError {
    pub fn as_str(&self) -> &str {
        match self {
            DecodeError::InvalidLimit(s) => s,
            DecodeError::LimitExceeded => "Save exceeds the decompressed safety limit",
            DecodeError::Gzip(s) => s,
            DecodeError::Format(s) => s,
            DecodeError::Facts(s) => s.as_str(),
        }
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for DecodeError {}

pub use arena::{Save, Value};
pub use decoder::{decode_save, decode_save_reader, decode_save_with_element_limit};
pub use names::{Names, english_text, house_number_i64, house_number_json, parse_locale_json};
pub use stream::decompress_gzip;
pub use summary::summarize_to_json;

pub fn decode_and_summarize(compressed: &[u8], limit: usize) -> Result<String, DecodeError> {
    let save = decode_save(compressed, limit)?;
    Ok(summarize_to_json(&save))
}

pub fn decode_reader_and_summarize<R: std::io::BufRead>(
    reader: R,
    limit: usize,
    est_raw_hint: Option<usize>,
) -> Result<String, DecodeError> {
    let save = decode_save_reader(reader, limit, est_raw_hint)?;
    Ok(summarize_to_json(&save))
}

pub fn load_save_bytes(
    data: &[u8],
    separate_facts: Option<&[u8]>,
    limit: usize,
) -> Result<Save, DecodeError> {
    let (raw_owned, mut facts_opt) = facts::unpack(data).map_err(DecodeError::Facts)?;
    if let Some(facts_bytes) = separate_facts {
        if facts_opt.is_some() {
            return Err(DecodeError::Facts(
                "Building facts were supplied twice".to_string(),
            ));
        }
        if facts_bytes.len() > facts::MAX_FACTS {
            return Err(DecodeError::Facts(
                "Building facts are too large".to_string(),
            ));
        }
        let parsed: JsonValue = serde_json::from_slice(facts_bytes)
            .map_err(|_| DecodeError::Facts("Invalid building facts".to_string()))?;
        let validated =
            facts::validate(&parsed, Some(&raw_owned), None, None).map_err(DecodeError::Facts)?;
        facts_opt = Some(validated);
    }
    let mut save = decode_save(&raw_owned, limit)?;
    if let Some(ref f) = facts_opt {
        let fact_char = f.get("character").and_then(|v| v.as_str());
        let root_char = save
            .root_prop("characterId")
            .and_then(|v| save.value_as_str(v));
        if fact_char != root_char {
            return Err(DecodeError::Facts(
                "Building facts belong to a different character".to_string(),
            ));
        }
        let fact_build = f.get("build").and_then(|v| v.as_i64());
        let root_build = save
            .root_prop("buildNumberAtLastSave")
            .and_then(|v| save.value_as_i64(v));
        if fact_build != root_build {
            return Err(DecodeError::Facts(
                "Building facts belong to a different game build".to_string(),
            ));
        }
        save.facts = facts_opt;
    }
    Ok(save)
}
