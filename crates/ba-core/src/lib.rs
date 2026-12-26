#![forbid(unsafe_code)]

pub mod alerts;
pub mod companion;
pub mod dashboard;
pub mod economy;
pub mod facts;
pub mod hart;
pub mod mods;
pub mod msg;
pub mod rlo;
pub mod rlo_planning;
pub mod save;
pub mod street_food;

pub use save::{
    DEFAULT_MAX_DECOMPRESSED_BYTES, DecodeError, MAX_DEPTH, Names, Save, decode_and_summarize,
    decode_reader_and_summarize, decode_save, decode_save_reader, load_save_bytes,
    summarize_to_json,
};
