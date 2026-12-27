#![allow(clippy::missing_safety_doc)]

use std::alloc::{Layout, alloc, dealloc};
use std::cell::{Cell, RefCell};

use ba_core::dashboard::data::StaticData;
use ba_core::dashboard::history::{BROWSER_HISTORY_CHARACTERS, BROWSER_HISTORY_DAYS, History};
use ba_core::dashboard::{self, Build, BuildMeta};
use ba_core::save::names::{Names, english_text, parse_locale_ordered};
use ba_core::{
    DEFAULT_MAX_DECOMPRESSED_BYTES, decode_and_summarize, decode_save, load_save_bytes, mods,
};
use serde_json::{Map, Value as JsonValue};

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn report_progress(
        stage_ptr: *const u8,
        stage_len: usize,
        detail_ptr: *const u8,
        detail_len: usize,
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn emit_progress(_stage: &str, _detail: &str) {}

#[cfg(target_arch = "wasm32")]
fn emit_progress(stage: &str, detail: &str) {
    unsafe {
        report_progress(stage.as_ptr(), stage.len(), detail.as_ptr(), detail.len());
    }
}

type LocaleOverlay = (std::collections::HashMap<String, String>, Vec<String>);

thread_local! {
    static RESULT_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static HISTORY_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static HISTORY_STATUS: Cell<i32> = const { Cell::new(0) };
    static MAX_DECOMPRESSED: Cell<usize> = const { Cell::new(DEFAULT_MAX_DECOMPRESSED_BYTES) };
    static STATIC_DATA: RefCell<StaticData> = RefCell::new(StaticData::default());
    static BASE_NAMES: RefCell<Names> = RefCell::new(Names::default());
    static USER_LOCALE: RefCell<Option<LocaleOverlay>> = const { RefCell::new(None) };
    static HELD_BUILD: RefCell<Option<Build>> = const { RefCell::new(None) };
    static LAST_CHARACTER: RefCell<String> = const { RefCell::new(String::new()) };
}

fn set_result(bytes: Vec<u8>) {
    RESULT_BUF.with(|cell| {
        *cell.borrow_mut() = bytes;
    });
}

fn set_history(status: i32, bytes: Vec<u8>) {
    HISTORY_STATUS.with(|c| c.set(status));
    HISTORY_BUF.with(|cell| {
        *cell.borrow_mut() = bytes;
    });
}

unsafe fn slice_from_raw<'a>(ptr: *const u8, len: usize) -> Result<&'a [u8], &'static str> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err("null input pointer");
    }
    Ok(unsafe { core::slice::from_raw_parts(ptr, len) })
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return core::ptr::NonNull::<u8>::dangling().as_ptr();
    }
    let Ok(layout) = Layout::from_size_align(len, 1) else {
        return core::ptr::null_mut();
    };
    unsafe { alloc(layout) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_free(ptr: *mut u8, len: usize) {
    if len == 0 || ptr.is_null() {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(len, 1) {
        unsafe { dealloc(ptr, layout) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_result_ptr() -> *const u8 {
    RESULT_BUF.with(|cell| cell.borrow().as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_result_len() -> usize {
    RESULT_BUF.with(|cell| cell.borrow().len())
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_history_ptr() -> *const u8 {
    HISTORY_BUF.with(|cell| cell.borrow().as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_history_len() -> usize {
    HISTORY_BUF.with(|cell| cell.borrow().len())
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_history_status() -> i32 {
    HISTORY_STATUS.with(Cell::get)
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_has_build() -> u32 {
    HELD_BUILD.with(|cell| u32::from(cell.borrow().is_some()))
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_character_ptr() -> *const u8 {
    LAST_CHARACTER.with(|cell| cell.borrow().as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_character_len() -> usize {
    LAST_CHARACTER.with(|cell| cell.borrow().len())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_set_character(ptr: *const u8, len: usize) -> i32 {
    let bytes = match unsafe { slice_from_raw(ptr, len) } {
        Ok(b) => b,
        Err(e) => {
            set_result(e.as_bytes().to_vec());
            return -1;
        }
    };
    let text = match core::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => {
            set_result(e.to_string().into_bytes());
            return -1;
        }
    };
    LAST_CHARACTER.with(|cell| *cell.borrow_mut() = text.to_string());
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn wasm_set_max_decompressed(limit: f64) -> i32 {
    if !limit.is_finite() || limit < 1.0 || limit.fract() != 0.0 || limit > (usize::MAX as f64) {
        return -1;
    }
    MAX_DECOMPRESSED.with(|c| c.set(limit as usize));
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_init_data(ptr: *const u8, len: usize) -> i32 {
    let bytes = match unsafe { slice_from_raw(ptr, len) } {
        Ok(b) => b,
        Err(e) => {
            set_result(e.as_bytes().to_vec());
            return -1;
        }
    };
    let text = match core::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => {
            set_result(e.to_string().into_bytes());
            return -1;
        }
    };
    let parsed: JsonValue = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => {
            set_result(e.to_string().into_bytes());
            return -1;
        }
    };
    let get_str = |key: &str| parsed.get(key).and_then(|v| v.as_str());
    let base_names = match get_str("gametext.json") {
        Some(gt) => Names::from_locale_json(gt),
        None => Names::default(),
    };
    let sd = StaticData::from_json_strs(
        get_str("ba_buildings.json"),
        get_str("ba_demand_curves.json"),
        get_str("ba_item_prices.json"),
        get_str("ba_store_rules.json"),
        get_str("ba_street_food_rules.json"),
        get_str("ba_street_food_stops.json"),
    );
    BASE_NAMES.with(|cell| *cell.borrow_mut() = base_names);
    STATIC_DATA.with(|cell| *cell.borrow_mut() = sd);
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_set_locale(ptr: *const u8, len: usize) -> i32 {
    if len == 0 {
        USER_LOCALE.with(|cell| *cell.borrow_mut() = None);
        return 0;
    }
    let bytes = match unsafe { slice_from_raw(ptr, len) } {
        Ok(b) => b,
        Err(e) => {
            set_result(e.as_bytes().to_vec());
            return -1;
        }
    };
    let Ok(text) = core::str::from_utf8(bytes) else {
        USER_LOCALE.with(|cell| *cell.borrow_mut() = None);
        return 0;
    };
    let (map, order) = parse_locale_ordered(text);
    if english_text(&map) {
        USER_LOCALE.with(|cell| *cell.borrow_mut() = Some((map, order)));
    } else {
        USER_LOCALE.with(|cell| *cell.borrow_mut() = None);
    }
    0
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn wasm_browser_build(
    save_ptr: *const u8,
    save_len: usize,
    facts_ptr: *const u8,
    facts_len: usize,
    hist_ptr: *const u8,
    hist_len: usize,
    meta_ptr: *const u8,
    meta_len: usize,
    generation: f64,
    live_source: u32,
) -> i32 {
    HELD_BUILD.with(|cell| {
        *cell.borrow_mut() = None;
    });
    set_history(0, Vec::new());

    let save_bytes = match unsafe { slice_from_raw(save_ptr, save_len) } {
        Ok(b) => b,
        Err(e) => {
            set_result(e.as_bytes().to_vec());
            return -1;
        }
    };
    let facts_bytes = match unsafe { slice_from_raw(facts_ptr, facts_len) } {
        Ok(b) if !b.is_empty() => Some(b),
        Ok(_) => None,
        Err(e) => {
            set_result(e.as_bytes().to_vec());
            return -1;
        }
    };
    let hist_opt = match unsafe { slice_from_raw(hist_ptr, hist_len) } {
        Ok(b) if !b.is_empty() => core::str::from_utf8(b).ok().map(str::to_string),
        Ok(_) => None,
        Err(e) => {
            set_result(e.as_bytes().to_vec());
            return -1;
        }
    };
    let meta = match unsafe { slice_from_raw(meta_ptr, meta_len) } {
        Ok(b) if !b.is_empty() => core::str::from_utf8(b)
            .ok()
            .and_then(|s| serde_json::from_str::<JsonValue>(s).ok())
            .map(|v| BuildMeta {
                source: v
                    .get("source")
                    .and_then(|x| x.as_str())
                    .unwrap_or("save.hsg")
                    .to_string(),
                generated: v
                    .get("generated")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                saved: v
                    .get("saved")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
            })
            .unwrap_or_default(),
        _ => BuildMeta::default(),
    };

    let limit = MAX_DECOMPRESSED.with(Cell::get);
    let mut save = match load_save_bytes(save_bytes, facts_bytes, limit) {
        Ok(s) => s,
        Err(e) => {
            let msg = format!(
                "SaveFormatError: {} is not a Big Ambitions save this board can read ({e})",
                meta.source
            );
            set_result(msg.into_bytes());
            return -1;
        }
    };
    save.live_source = live_source != 0;

    let mut names = BASE_NAMES.with(|cell| cell.borrow().clone());
    USER_LOCALE.with(|cell| {
        if let Some((ref map, ref order)) = *cell.borrow() {
            names.update_from_ordered(map.clone(), order.clone());
        }
    });
    let static_data = STATIC_DATA.with(|cell| cell.borrow().clone());
    let gen_opt = if generation.is_finite() {
        Some(generation as i64)
    } else {
        None
    };

    let mut history = History::from_memory(hist_opt);
    let build = match dashboard::build_core(save, names, static_data, &mut history, meta, gen_opt) {
        Ok(b) => b,
        Err(e) => {
            set_result(format!("SaveShapeError: {e}").into_bytes());
            return -1;
        }
    };

    let character = build
        .save
        .root_str("characterId")
        .filter(|s| !s.is_empty())
        .unwrap_or("default")
        .to_string();
    let day = build.save.root_i64("Day");
    LAST_CHARACTER.with(|cell| *cell.borrow_mut() = character.clone());

    if history.set_aside_bad {
        set_history(-1, Vec::new());
    } else if history.writable {
        history.keep_recent(
            &character,
            BROWSER_HISTORY_DAYS,
            BROWSER_HISTORY_CHARACTERS,
            day,
        );
        if history.write()
            && let Some(s) = history.serialized()
        {
            set_history(1, s.as_bytes().to_vec());
        }
    }

    let core_json = match serde_json::to_string(&JsonValue::Object(build.core.clone())) {
        Ok(s) => s,
        Err(e) => {
            set_result(e.to_string().into_bytes());
            return -1;
        }
    };
    HELD_BUILD.with(|cell| *cell.borrow_mut() = Some(build));
    set_result(core_json.into_bytes());
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_browser_section(
    name_ptr: *const u8,
    name_len: usize,
    have_ptr: *const u8,
    have_len: usize,
    generation: f64,
) -> i32 {
    let name_bytes = match unsafe { slice_from_raw(name_ptr, name_len) } {
        Ok(b) => b,
        Err(e) => {
            set_result(e.as_bytes().to_vec());
            return -1;
        }
    };
    let name = match core::str::from_utf8(name_bytes) {
        Ok(s) => s,
        Err(e) => {
            set_result(e.to_string().into_bytes());
            return -1;
        }
    };
    let have: Option<Vec<String>> = match unsafe { slice_from_raw(have_ptr, have_len) } {
        Ok(b) if !b.is_empty() => core::str::from_utf8(b)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok()),
        _ => None,
    };
    let gen_opt = if generation.is_finite() {
        Some(generation as i64)
    } else {
        None
    };

    let Some(mut build) = HELD_BUILD.with(|cell| cell.borrow_mut().take()) else {
        let g = gen_opt
            .map(|n| n.to_string())
            .unwrap_or_else(|| "None".to_string());
        set_result(format!("build {g} is no longer held").into_bytes());
        return -2;
    };
    let mut cb = |stage: &str, detail: &str| emit_progress(stage, detail);
    let outcome = build.browser_section_json(name, gen_opt, have.as_deref(), Some(&mut cb));
    HELD_BUILD.with(|cell| *cell.borrow_mut() = Some(build));
    match outcome {
        Ok(json) => {
            set_result(json.into_bytes());
            0
        }
        Err(Ok(stale)) => {
            set_result(stale.to_string().into_bytes());
            -2
        }
        Err(Err(err)) => {
            set_result(format!("SaveShapeError: {err}").into_bytes());
            -1
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_browser_name(
    hist_ptr: *const u8,
    hist_len: usize,
    rid_ptr: *const u8,
    rid_len: usize,
    slug_ptr: *const u8,
    slug_len: usize,
    has_slug: u32,
) -> i32 {
    set_history(0, Vec::new());
    let hist_opt = match unsafe { slice_from_raw(hist_ptr, hist_len) } {
        Ok(b) if !b.is_empty() => core::str::from_utf8(b).ok().map(str::to_string),
        Ok(_) => None,
        Err(e) => {
            set_result(e.as_bytes().to_vec());
            return -1;
        }
    };
    let rid = match unsafe { slice_from_raw(rid_ptr, rid_len) }
        .ok()
        .and_then(|b| core::str::from_utf8(b).ok())
    {
        Some(s) => s.to_string(),
        None => {
            set_result(b"invalid recipe id".to_vec());
            return -1;
        }
    };
    let slug_opt = if has_slug != 0 {
        unsafe { slice_from_raw(slug_ptr, slug_len) }
            .ok()
            .and_then(|b| core::str::from_utf8(b).ok())
            .map(str::to_string)
    } else {
        None
    };

    let character = LAST_CHARACTER.with(|cell| {
        let s = cell.borrow();
        if s.is_empty() {
            "default".to_string()
        } else {
            s.clone()
        }
    });
    let mut history = History::from_memory(hist_opt);
    history.named(&character, Some(&[(rid, slug_opt)]));
    if history.write()
        && let Some(s) = history.serialized()
    {
        set_history(1, s.as_bytes().to_vec());
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_read_build_number(
    save_ptr: *const u8,
    save_len: usize,
    facts_ptr: *const u8,
    facts_len: usize,
) -> f64 {
    let Ok(save_bytes) = (unsafe { slice_from_raw(save_ptr, save_len) }) else {
        return -1.0;
    };
    let facts_bytes = match unsafe { slice_from_raw(facts_ptr, facts_len) } {
        Ok(b) if !b.is_empty() => Some(b),
        Ok(_) => None,
        Err(_) => return -1.0,
    };
    let limit = MAX_DECOMPRESSED.with(Cell::get);
    let Ok(save) = load_save_bytes(save_bytes, facts_bytes, limit) else {
        return -1.0;
    };
    match save.root_i64("buildNumberAtLastSave") {
        Some(b) => b as f64,
        None => -1.0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wasm_decode(ptr: *const u8, len: usize, max_bytes: f64, mode: u32) -> f64 {
    if !max_bytes.is_finite()
        || max_bytes < 1.0
        || max_bytes.fract() != 0.0
        || max_bytes > (usize::MAX as f64)
    {
        set_result(b"maxBytes must be a positive integer".to_vec());
        return -1.0;
    }
    let limit = max_bytes as usize;
    let input = match unsafe { slice_from_raw(ptr, len) } {
        Ok(b) => b,
        Err(e) => {
            set_result(e.as_bytes().to_vec());
            return -1.0;
        }
    };

    if mode == 1 {
        match decode_and_summarize(input, limit) {
            Ok(json) => {
                let out_len = json.len() as f64;
                set_result(json.into_bytes());
                out_len
            }
            Err(e) => {
                set_result(e.as_str().as_bytes().to_vec());
                -1.0
            }
        }
    } else if mode == 2 {
        match load_save_bytes(input, None, limit) {
            Ok(save) => {
                let mut payload = Map::new();
                payload.insert("mods".to_string(), mods::detect(&save));
                payload.insert("capabilities".to_string(), mods::capabilities(&save));
                let json = JsonValue::Object(payload).to_string();
                let out_len = json.len() as f64;
                set_result(json.into_bytes());
                out_len
            }
            Err(e) => {
                set_result(e.as_str().as_bytes().to_vec());
                -1.0
            }
        }
    } else {
        match decode_save(input, limit) {
            Ok(save) => {
                let n = save.decompressed_bytes as f64;
                core::hint::black_box((save.refs.len(), save.objects.len(), save.root_day()));
                drop(save);
                n
            }
            Err(e) => {
                set_result(e.as_str().as_bytes().to_vec());
                -1.0
            }
        }
    }
}
