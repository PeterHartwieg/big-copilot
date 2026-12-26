#![allow(clippy::missing_safety_doc)]

use std::alloc::{Layout, alloc, dealloc};
use std::cell::RefCell;

use ba_core::{decode_and_summarize, decode_save, load_save_bytes, mods};

thread_local! {
    static RESULT_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn set_result(bytes: Vec<u8>) {
    RESULT_BUF.with(|cell| {
        *cell.borrow_mut() = bytes;
    });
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
    let input: &[u8] = if len == 0 {
        &[]
    } else if ptr.is_null() {
        set_result(b"null input pointer".to_vec());
        return -1.0;
    } else {
        unsafe { core::slice::from_raw_parts(ptr, len) }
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
                let mut payload = serde_json::Map::new();
                payload.insert("mods".to_string(), mods::detect(&save));
                payload.insert("capabilities".to_string(), mods::capabilities(&save));
                let json = serde_json::Value::Object(payload).to_string();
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
