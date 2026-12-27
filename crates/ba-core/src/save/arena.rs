use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};

use serde_json::{Map, Number, Value as JsonValue};

pub const NONE_U32: u32 = u32::MAX;

pub const TAG_NULL: u8 = 0;
pub const TAG_BOOL: u8 = 1;
pub const TAG_I32: u8 = 2;
pub const TAG_I64: u8 = 3;
pub const TAG_F32: u8 = 4;
pub const TAG_F64: u8 = 5;
pub const TAG_STR: u8 = 6;
pub const TAG_OBJ: u8 = 7;
pub const TAG_REF: u8 = 8;
pub const TAG_RAW: u8 = 9;

pub const TYPE_BITS_MASK: u32 = (1 << 14) - 1;
pub const TYPE_OVERFLOW_SENTINEL: u32 = TYPE_BITS_MASK;
pub const PROP_LEN_SHIFT: u32 = 14;
pub const PROP_LEN_BITS_MASK: u32 = (1 << 15) - 1;
pub const PROP_LEN_OVERFLOW_SENTINEL: u32 = PROP_LEN_BITS_MASK;
pub const FLAG_HAS_REF_ID: u32 = 1 << 29;
pub const FLAG_HAS_ITEMS: u32 = 1 << 30;
pub const FLAG_HAS_VALS: u32 = 1 << 31;

pub const KEY_ID_MASK: u32 = (1 << 28) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    pub tag: u8,
    pub payload: u32,
}

impl Value {
    pub const NULL: Value = Value {
        tag: TAG_NULL,
        payload: 0,
    };

    #[inline(always)]
    pub const fn bool_val(b: bool) -> Self {
        Self {
            tag: TAG_BOOL,
            payload: b as u32,
        }
    }

    #[inline(always)]
    pub const fn i32_val(v: i32) -> Self {
        Self {
            tag: TAG_I32,
            payload: v as u32,
        }
    }

    #[inline(always)]
    pub const fn f32_bits(bits: u32) -> Self {
        Self {
            tag: TAG_F32,
            payload: bits,
        }
    }

    #[inline(always)]
    pub const fn str_id(id: u32) -> Self {
        Self {
            tag: TAG_STR,
            payload: id,
        }
    }

    #[inline(always)]
    pub const fn obj_id(id: u32) -> Self {
        Self {
            tag: TAG_OBJ,
            payload: id,
        }
    }

    #[inline(always)]
    pub const fn ref_id(id: i32) -> Self {
        Self {
            tag: TAG_REF,
            payload: id as u32,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Prop {
    key_and_tag: u32,
    payload: u32,
}

impl Prop {
    #[inline(always)]
    pub const fn new(key_id: u32, val: Value) -> Self {
        Self {
            key_and_tag: (key_id & KEY_ID_MASK) | ((val.tag as u32) << 28),
            payload: val.payload,
        }
    }

    #[inline(always)]
    pub const fn key_id(self) -> u32 {
        self.key_and_tag & KEY_ID_MASK
    }

    #[inline(always)]
    pub const fn value(self) -> Value {
        Value {
            tag: (self.key_and_tag >> 28) as u8,
            payload: self.payload,
        }
    }
}

#[derive(Clone, Copy)]
pub struct ArrayRange {
    pub start: u32,
    pub len: u32,
}

#[derive(Clone, Copy)]
pub struct Object {
    pub ref_id: i32,
    pub prop_start: u32,
    pub arr_idx: u32,
    pub meta: u32,
}

const _: () = assert!(core::mem::size_of::<Object>() == 16);
const _: () = assert!(core::mem::size_of::<Prop>() == 8);

impl Object {
    #[inline(always)]
    pub const fn has_ref_id(self) -> bool {
        (self.meta & FLAG_HAS_REF_ID) != 0
    }

    #[inline(always)]
    pub const fn has_items(self) -> bool {
        (self.meta & FLAG_HAS_ITEMS) != 0
    }

    #[inline(always)]
    pub const fn has_vals(self) -> bool {
        (self.meta & FLAG_HAS_VALS) != 0
    }

    #[inline(always)]
    pub const fn raw_type_bits(self) -> u32 {
        self.meta & TYPE_BITS_MASK
    }

    #[inline(always)]
    pub const fn raw_prop_len_bits(self) -> u32 {
        (self.meta >> PROP_LEN_SHIFT) & PROP_LEN_BITS_MASK
    }
}

const FX_SEED: u64 = 0x517c_c1b7_2722_0a95;

#[derive(Default, Clone, Copy)]
pub struct FxBuildHasher;

pub struct FxHasher {
    h: u64,
}

impl BuildHasher for FxBuildHasher {
    type Hasher = FxHasher;
    #[inline(always)]
    fn build_hasher(&self) -> Self::Hasher {
        FxHasher { h: 0 }
    }
}

impl Hasher for FxHasher {
    #[inline(always)]
    fn finish(&self) -> u64 {
        self.h ^ (self.h >> 32)
    }

    #[inline(always)]
    fn write(&mut self, bytes: &[u8]) {
        self.h = hash_bytes_fast(self.h, bytes);
    }

    #[inline(always)]
    fn write_u32(&mut self, i: u32) {
        self.h = (self.h.rotate_left(5) ^ (i as u64)).wrapping_mul(FX_SEED);
    }

    #[inline(always)]
    fn write_i32(&mut self, i: i32) {
        self.h = (self.h.rotate_left(5) ^ (i as u32 as u64)).wrapping_mul(FX_SEED);
    }
}

#[inline(always)]
fn hash_bytes_fast(mut h: u64, bytes: &[u8]) -> u64 {
    let (chunks, rem) = bytes.as_chunks::<8>();
    for c in chunks {
        let w = u64::from_le_bytes(*c);
        h = (h.rotate_left(5) ^ w).wrapping_mul(FX_SEED);
    }
    let mut i = 0;
    if rem.len() >= 4 {
        let w = u32::from_le_bytes([rem[0], rem[1], rem[2], rem[3]]) as u64;
        h = (h.rotate_left(5) ^ w).wrapping_mul(FX_SEED);
        i = 4;
    }
    while i < rem.len() {
        h = (h.rotate_left(5) ^ (rem[i] as u64)).wrapping_mul(FX_SEED);
        i += 1;
    }
    h
}

#[inline(always)]
pub fn hash_bytes32(bytes: &[u8]) -> u32 {
    let h = hash_bytes_fast(bytes.len() as u64, bytes).wrapping_mul(FX_SEED);
    (h >> 32) as u32 ^ (h as u32)
}

pub type FxHashMap<K, V> = HashMap<K, V, FxBuildHasher>;

pub struct RefTable {
    pub dense: Vec<u32>,
    sparse: FxHashMap<i32, u32>,
    count: usize,
}

const DENSE_REF_MAX: usize = 16_000_000;
const DENSE_REF_GAP: usize = 8192;

impl RefTable {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            dense: Vec::with_capacity(cap),
            sparse: FxHashMap::default(),
            count: 0,
        }
    }

    #[inline(always)]
    pub fn insert(&mut self, ref_id: i32, obj_id: u32) {
        if ref_id >= 0 {
            let idx = ref_id as usize;
            if idx == self.dense.len() && self.sparse.is_empty() {
                self.dense.push(obj_id);
                self.count += 1;
                return;
            }
            if idx < self.dense.len() {
                if !self.sparse.is_empty() && self.sparse.remove(&ref_id).is_some() {
                    self.count -= 1;
                }
                if self.dense[idx] == NONE_U32 {
                    self.count += 1;
                }
                self.dense[idx] = obj_id;
                return;
            }
            if idx <= self.dense.len().saturating_add(DENSE_REF_GAP) && idx < DENSE_REF_MAX {
                if !self.sparse.is_empty() && self.sparse.remove(&ref_id).is_some() {
                    self.count -= 1;
                }
                self.dense.resize(idx + 1, NONE_U32);
                self.dense[idx] = obj_id;
                self.count += 1;
                return;
            }
        }
        self.insert_sparse(ref_id, obj_id);
    }

    #[cold]
    fn insert_sparse(&mut self, ref_id: i32, obj_id: u32) {
        if self.sparse.insert(ref_id, obj_id).is_none() {
            self.count += 1;
        }
    }

    #[inline(always)]
    pub fn get(&self, ref_id: i32) -> Option<u32> {
        if ref_id >= 0 {
            let idx = ref_id as usize;
            if let Some(&obj_id) = self.dense.get(idx)
                && obj_id != NONE_U32
            {
                return Some(obj_id);
            }
        }
        if !self.sparse.is_empty() {
            self.sparse.get(&ref_id).copied()
        } else {
            None
        }
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.count
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}

pub struct TypeSlots {
    dense: Vec<u32>,
    sparse: FxHashMap<i32, Option<u32>>,
    count: usize,
}

impl Default for TypeSlots {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeSlots {
    pub fn new() -> Self {
        Self {
            dense: Vec::with_capacity(256),
            sparse: FxHashMap::default(),
            count: 0,
        }
    }

    #[inline]
    pub fn insert(&mut self, slot: i32, type_id: Option<u32>) {
        let encoded = match type_id {
            None => 1,
            Some(id) => id.saturating_add(2),
        };
        if slot >= 0 {
            let idx = slot as usize;
            if idx < self.dense.len() {
                if !self.sparse.is_empty() && self.sparse.remove(&slot).is_some() {
                    self.count -= 1;
                }
                if self.dense[idx] == 0 {
                    self.count += 1;
                }
                self.dense[idx] = encoded;
                return;
            }
            if idx < 4096 {
                if !self.sparse.is_empty() && self.sparse.remove(&slot).is_some() {
                    self.count -= 1;
                }
                self.dense.resize(idx + 1, 0);
                self.dense[idx] = encoded;
                self.count += 1;
                return;
            }
        }
        if self.sparse.insert(slot, type_id).is_none() {
            self.count += 1;
        }
    }

    #[inline(always)]
    pub fn get(&self, slot: i32) -> Option<u32> {
        if slot >= 0 {
            let idx = slot as usize;
            if let Some(&v) = self.dense.get(idx)
                && v != 0
            {
                return if v == 1 { None } else { Some(v - 2) };
            }
        }
        if !self.sparse.is_empty() {
            self.sparse.get(&slot).copied().flatten()
        } else {
            None
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.count
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}

pub struct Save {
    pub root: u32,
    pub decompressed_bytes: usize,
    pub external_refs: usize,
    pub type_slot_count: usize,
    pub objects: Vec<Object>,
    pub props: Vec<Prop>,
    pub arrays: Vec<ArrayRange>,
    pub dual_arrays: Vec<(u32, u32)>,
    pub elem_tags: Vec<u8>,
    pub elem_vals: Vec<u32>,
    pub big_ints: Vec<i64>,
    pub f64s: Vec<f64>,
    pub raw_bytes: Vec<u8>,
    pub raw_spans: Vec<(u32, u32)>,
    pub type_bytes: Vec<u8>,
    pub type_offsets: Vec<u32>,
    pub type_overflow: FxHashMap<u32, u32>,
    pub prop_len_overflow: FxHashMap<u32, u32>,
    pub str_bytes: Vec<u8>,
    pub str_offsets: Vec<u32>,
    pub key_bytes: Vec<u8>,
    pub key_offsets: Vec<u32>,
    pub key_index: FxHashMap<Vec<u8>, u32>,
    pub synthetic_key_ids: [u32; 4],
    pub has_synthetic_key: bool,
    pub refs: RefTable,
    pub synthetic_refs: FxHashMap<i32, Value>,
    pub facts: Option<JsonValue>,
    pub live_source: bool,
}

impl Default for Save {
    fn default() -> Self {
        Self::new()
    }
}

impl Save {
    pub fn new() -> Self {
        let mut str_offsets = Vec::with_capacity(256);
        str_offsets.push(0);
        let mut key_offsets = Vec::with_capacity(256);
        key_offsets.push(0);
        let mut type_offsets = Vec::with_capacity(256);
        type_offsets.push(0);
        Self {
            root: NONE_U32,
            decompressed_bytes: 0,
            external_refs: 0,
            type_slot_count: 0,
            objects: Vec::new(),
            props: Vec::new(),
            arrays: Vec::new(),
            dual_arrays: Vec::new(),
            elem_tags: Vec::new(),
            elem_vals: Vec::new(),
            big_ints: Vec::new(),
            f64s: Vec::new(),
            raw_bytes: Vec::new(),
            raw_spans: Vec::new(),
            type_bytes: Vec::with_capacity(4096),
            type_offsets,
            type_overflow: FxHashMap::default(),
            prop_len_overflow: FxHashMap::default(),
            str_bytes: Vec::new(),
            str_offsets,
            key_bytes: Vec::with_capacity(4096),
            key_offsets,
            key_index: FxHashMap::default(),
            synthetic_key_ids: [NONE_U32; 4],
            has_synthetic_key: false,
            refs: RefTable::with_capacity(0),
            synthetic_refs: FxHashMap::default(),
            facts: None,
            live_source: false,
        }
    }

    pub fn reserve_for_estimated_bytes(&mut self, est_raw: usize) {
        if est_raw < 4096 {
            return;
        }
        let est_objs = (est_raw / 105).max(64);
        let est_props = (est_raw / 39).max(128);
        let est_arrs = (est_raw / 340).max(32);
        let est_elems = (est_raw / 135).max(64);
        let est_refs = (est_raw / 138).max(64);
        let est_str_bytes = (est_raw / 64).clamp(1024, 4 * 1024 * 1024);

        self.objects.reserve_exact(est_objs);
        self.props.reserve_exact(est_props);
        self.arrays.reserve_exact(est_arrs);
        self.elem_tags.reserve_exact(est_elems);
        self.elem_vals.reserve_exact(est_elems);
        self.refs.dense.reserve_exact(est_refs);
        self.str_bytes.reserve_exact(est_str_bytes);
        self.str_offsets
            .reserve_exact((est_str_bytes / 20).max(256));
    }

    #[inline(always)]
    pub fn push_i64(&mut self, v: i64) -> Value {
        if v >= i32::MIN as i64 && v <= i32::MAX as i64 {
            Value::i32_val(v as i32)
        } else {
            let idx = self.big_ints.len() as u32;
            self.big_ints.push(v);
            Value {
                tag: TAG_I64,
                payload: idx,
            }
        }
    }

    #[inline(always)]
    pub fn push_f64(&mut self, v: f64) -> Value {
        let idx = self.f64s.len() as u32;
        self.f64s.push(v);
        Value {
            tag: TAG_F64,
            payload: idx,
        }
    }

    #[inline(always)]
    pub fn push_type_bytes(&mut self, utf8: &[u8]) -> u32 {
        let id = (self.type_offsets.len() - 1) as u32;
        self.type_bytes.extend_from_slice(utf8);
        self.type_offsets.push(self.type_bytes.len() as u32);
        id
    }

    #[inline(always)]
    pub fn push_str_bytes(&mut self, utf8: &[u8]) -> u32 {
        let id = (self.str_offsets.len() - 1) as u32;
        self.str_bytes.extend_from_slice(utf8);
        self.str_offsets.push(self.str_bytes.len() as u32);
        id
    }

    #[inline(always)]
    pub fn push_key_bytes(&mut self, utf8: &[u8]) -> u32 {
        let id = (self.key_offsets.len() - 1) as u32;
        self.key_bytes.extend_from_slice(utf8);
        self.key_offsets.push(self.key_bytes.len() as u32);
        self.key_index.entry(utf8.to_vec()).or_insert(id);
        match utf8 {
            b"$type" => {
                self.synthetic_key_ids[0] = id;
                self.has_synthetic_key = true;
            }
            b"$id" => {
                self.synthetic_key_ids[1] = id;
                self.has_synthetic_key = true;
            }
            b"$items" => {
                self.synthetic_key_ids[2] = id;
                self.has_synthetic_key = true;
            }
            b"$vals" => {
                self.synthetic_key_ids[3] = id;
                self.has_synthetic_key = true;
            }
            _ => {}
        }
        id
    }

    #[inline(always)]
    pub fn push_object(
        &mut self,
        type_id: Option<u32>,
        ref_id: Option<i32>,
        prop_start: u32,
        prop_len: u32,
        items_arr: Option<u32>,
        vals_arr: Option<u32>,
    ) -> u32 {
        let obj_id = self.objects.len() as u32;

        let type_bits = match type_id {
            Some(tid) if !self.get_type_bytes(tid).is_empty() => {
                if tid < TYPE_OVERFLOW_SENTINEL - 1 {
                    tid + 1
                } else {
                    self.type_overflow.insert(obj_id, tid);
                    TYPE_OVERFLOW_SENTINEL
                }
            }
            _ => 0,
        };

        let prop_len_bits = if prop_len < PROP_LEN_OVERFLOW_SENTINEL {
            prop_len
        } else {
            self.prop_len_overflow.insert(obj_id, prop_len);
            PROP_LEN_OVERFLOW_SENTINEL
        };

        let mut meta = type_bits | (prop_len_bits << PROP_LEN_SHIFT);
        let rid = match ref_id {
            Some(r) => {
                meta |= FLAG_HAS_REF_ID;
                r
            }
            None => 0,
        };
        let arr_idx = match (items_arr, vals_arr) {
            (None, None) => NONE_U32,
            (Some(i), None) => {
                meta |= FLAG_HAS_ITEMS;
                i
            }
            (None, Some(v)) => {
                meta |= FLAG_HAS_VALS;
                v
            }
            (Some(i), Some(v)) => {
                meta |= FLAG_HAS_ITEMS | FLAG_HAS_VALS;
                let dual_id = self.dual_arrays.len() as u32;
                self.dual_arrays.push((i, v));
                dual_id
            }
        };

        self.objects.push(Object {
            ref_id: rid,
            prop_start,
            arr_idx,
            meta,
        });
        obj_id
    }

    #[inline(always)]
    pub fn obj_type_id(&self, obj_id: u32, obj: Object) -> Option<u32> {
        let tb = obj.raw_type_bits();
        if tb == 0 {
            None
        } else if tb != TYPE_OVERFLOW_SENTINEL {
            Some(tb - 1)
        } else {
            self.type_overflow.get(&obj_id).copied()
        }
    }

    #[inline(always)]
    pub fn obj_prop_len(&self, obj_id: u32, obj: Object) -> usize {
        let pl = obj.raw_prop_len_bits();
        if pl != PROP_LEN_OVERFLOW_SENTINEL {
            pl as usize
        } else {
            self.prop_len_overflow.get(&obj_id).copied().unwrap_or(0) as usize
        }
    }

    #[inline(always)]
    pub fn num_keys(&self) -> usize {
        self.key_offsets.len() - 1
    }

    #[inline(always)]
    pub fn get_type_bytes(&self, id: u32) -> &[u8] {
        let i = id as usize;
        let s = self.type_offsets[i] as usize;
        let e = self.type_offsets[i + 1] as usize;
        &self.type_bytes[s..e]
    }

    #[inline(always)]
    pub fn get_str_bytes(&self, id: u32) -> &[u8] {
        let i = id as usize;
        let s = self.str_offsets[i] as usize;
        let e = self.str_offsets[i + 1] as usize;
        &self.str_bytes[s..e]
    }

    #[inline(always)]
    pub fn get_key_bytes(&self, id: u32) -> &[u8] {
        let i = id as usize;
        let s = self.key_offsets[i] as usize;
        let e = self.key_offsets[i + 1] as usize;
        &self.key_bytes[s..e]
    }

    #[inline(always)]
    pub fn get_raw_bytes(&self, id: u32) -> &[u8] {
        let (s, len) = self.raw_spans[id as usize];
        let start = s as usize;
        &self.raw_bytes[start..start + len as usize]
    }

    #[inline(always)]
    pub fn value_as_bool(&self, v: Value) -> Option<bool> {
        if v.tag == TAG_BOOL {
            Some(v.payload != 0)
        } else {
            None
        }
    }

    #[inline(always)]
    pub fn value_as_i64(&self, v: Value) -> Option<i64> {
        match v.tag {
            TAG_I32 => Some(v.payload as i32 as i64),
            TAG_I64 => Some(self.big_ints[v.payload as usize]),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn value_as_f64(&self, v: Value) -> Option<f64> {
        match v.tag {
            TAG_F32 => Some(f32::from_bits(v.payload) as f64),
            TAG_F64 => Some(self.f64s[v.payload as usize]),
            TAG_I32 => Some((v.payload as i32) as f64),
            TAG_I64 => Some(self.big_ints[v.payload as usize] as f64),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn value_as_str(&self, v: Value) -> Option<&str> {
        if v.tag == TAG_STR {
            std::str::from_utf8(self.get_str_bytes(v.payload)).ok()
        } else {
            None
        }
    }

    #[inline(always)]
    pub fn is_synthetic_key(&self, key_id: u32) -> bool {
        self.has_synthetic_key
            && (key_id == self.synthetic_key_ids[0]
                || key_id == self.synthetic_key_ids[1]
                || key_id == self.synthetic_key_ids[2]
                || key_id == self.synthetic_key_ids[3])
    }

    #[inline]
    pub fn find_key_id(&self, name: &[u8]) -> Option<u32> {
        self.key_index.get(name).copied()
    }

    #[inline]
    pub fn prop_exists(&self, obj_id: u32, name: &str) -> bool {
        self.get_prop_by_name(obj_id, name).is_some()
    }

    #[inline]
    pub fn prop_deref(&self, obj_id: u32, name: &str) -> Option<Value> {
        self.get_prop_by_name(obj_id, name).map(|v| self.deref(v))
    }

    #[inline]
    pub fn prop_obj(&self, obj_id: u32, name: &str) -> Option<u32> {
        let v = self.prop_deref(obj_id, name)?;
        if v.tag == TAG_OBJ {
            Some(v.payload)
        } else {
            None
        }
    }

    #[inline]
    pub fn prop_str(&self, obj_id: u32, name: &str) -> Option<&str> {
        let v = self.prop_deref(obj_id, name)?;
        self.value_as_str(v)
    }

    #[inline]
    pub fn prop_i64(&self, obj_id: u32, name: &str) -> Option<i64> {
        let v = self.prop_deref(obj_id, name)?;
        self.value_as_i64(v)
    }

    #[inline]
    pub fn prop_f64(&self, obj_id: u32, name: &str) -> Option<f64> {
        let v = self.prop_deref(obj_id, name)?;
        self.value_as_f64(v)
    }

    #[inline]
    pub fn prop_bool(&self, obj_id: u32, name: &str) -> Option<bool> {
        let v = self.prop_deref(obj_id, name)?;
        self.value_as_bool(v)
    }

    #[inline]
    pub fn prop_items(&self, obj_id: u32, name: &str) -> Vec<Value> {
        match self.get_prop_by_name(obj_id, name) {
            Some(v) => self.items(v),
            None => Vec::new(),
        }
    }

    #[inline]
    pub fn root_items(&self, name: &str) -> Vec<Value> {
        if self.root == NONE_U32 {
            return Vec::new();
        }
        self.prop_items(self.root, name)
    }

    #[inline]
    pub fn root_obj(&self, name: &str) -> Option<u32> {
        if self.root == NONE_U32 {
            return None;
        }
        self.prop_obj(self.root, name)
    }

    #[inline]
    pub fn root_str(&self, name: &str) -> Option<&str> {
        if self.root == NONE_U32 {
            return None;
        }
        self.prop_str(self.root, name)
    }

    #[inline]
    pub fn root_i64(&self, name: &str) -> Option<i64> {
        if self.root == NONE_U32 {
            return None;
        }
        self.prop_i64(self.root, name)
    }

    #[inline]
    pub fn root_f64(&self, name: &str) -> Option<f64> {
        if self.root == NONE_U32 {
            return None;
        }
        self.prop_f64(self.root, name)
    }

    #[inline]
    pub fn get_prop(&self, obj_id: u32, key_id: u32) -> Option<Value> {
        let obj = self.objects[obj_id as usize];
        let start = obj.prop_start as usize;
        let end = start + self.obj_prop_len(obj_id, obj);
        for &p in &self.props[start..end] {
            if p.key_id() == key_id {
                return Some(p.value());
            }
        }
        None
    }

    #[inline]
    pub fn get_prop_by_name(&self, obj_id: u32, name: &str) -> Option<Value> {
        let kid = self.find_key_id(name.as_bytes())?;
        self.get_prop(obj_id, kid)
    }

    #[inline]
    pub fn root_prop(&self, name: &str) -> Option<Value> {
        if self.root == NONE_U32 {
            return None;
        }
        self.get_prop_by_name(self.root, name)
    }

    #[inline(always)]
    pub fn obj_items_range(&self, obj: Object) -> Option<ArrayRange> {
        if !obj.has_items() {
            return None;
        }
        let arr_idx = if obj.has_vals() {
            self.dual_arrays[obj.arr_idx as usize].0
        } else {
            obj.arr_idx
        };
        Some(self.arrays[arr_idx as usize])
    }

    #[inline(always)]
    pub fn obj_vals_range(&self, obj: Object) -> Option<ArrayRange> {
        if !obj.has_vals() {
            return None;
        }
        let arr_idx = if obj.has_items() {
            self.dual_arrays[obj.arr_idx as usize].1
        } else {
            obj.arr_idx
        };
        Some(self.arrays[arr_idx as usize])
    }

    #[inline]
    pub fn deref(&self, mut val: Value) -> Value {
        let mut seen = 0u32;
        while val.tag == TAG_REF {
            let rid = val.payload as i32;
            if let Some(obj_id) = self.refs.get(rid) {
                val = Value::obj_id(obj_id);
            } else if let Some(&syn) = self.synthetic_refs.get(&rid) {
                val = syn;
            } else {
                return Value::NULL;
            }
            seen += 1;
            if seen > 32 {
                return Value::NULL;
            }
        }
        val
    }

    pub fn items(&self, val: Value) -> Vec<Value> {
        let v = self.deref(val);
        if v.tag != TAG_OBJ {
            return Vec::new();
        }
        let obj = self.objects[v.payload as usize];
        let Some(range) = self.obj_items_range(obj) else {
            return Vec::new();
        };
        let s = range.start as usize;
        let e = s + range.len as usize;
        let mut out = Vec::with_capacity(range.len as usize);
        for i in s..e {
            out.push(self.deref(Value {
                tag: self.elem_tags[i],
                payload: self.elem_vals[i],
            }));
        }
        out
    }

    pub fn address(&self, val: Value) -> Option<(String, i64)> {
        let v = self.deref(val);
        if v.tag != TAG_OBJ {
            return None;
        }
        let street_val = self.get_prop_by_name(v.payload, "streetName")?;
        let street = self.value_as_str(street_val)?.to_string();
        let number = self
            .get_prop_by_name(v.payload, "streetNumber")
            .and_then(|n| self.value_as_i64(n))
            .unwrap_or(0);
        Some((street, number))
    }

    pub fn open_hours(&self, reg_obj_id: u32) -> [Vec<[i64; 2]>; 7] {
        let mut hours: [Vec<[i64; 2]>; 7] = Default::default();
        let Some(sched_val) = self.get_prop_by_name(reg_obj_id, "scheduleDays") else {
            return hours;
        };
        for item in self.items(sched_val) {
            if item.tag != TAG_OBJ {
                continue;
            }
            let is_open = self
                .get_prop_by_name(item.payload, "isOpen")
                .and_then(|v| self.value_as_bool(v))
                .unwrap_or(false);
            if !is_open {
                continue;
            }
            let Some(day) = self
                .get_prop_by_name(item.payload, "day")
                .and_then(|v| self.value_as_i64(v))
            else {
                continue;
            };
            let idx = day.rem_euclid(7) as usize;
            let mut slots = Vec::new();
            if let Some(slots_val) = self.get_prop_by_name(item.payload, "openingHourSlots") {
                for slot in self.items(slots_val) {
                    if slot.tag != TAG_OBJ {
                        continue;
                    }
                    let start = self
                        .get_prop_by_name(slot.payload, "startingHour")
                        .and_then(|v| self.value_as_i64(v))
                        .unwrap_or(0);
                    let end = self
                        .get_prop_by_name(slot.payload, "endingHour")
                        .and_then(|v| self.value_as_i64(v))
                        .unwrap_or(0);
                    if end > start {
                        slots.push([start.max(0), end.min(24)]);
                    }
                }
            }
            slots.sort_unstable();
            hours[idx] = slots;
        }
        hours
    }

    pub fn root_day(&self) -> Option<i64> {
        let key_id = self.find_key_id(b"Day")?;
        let val = self.get_prop(self.root, key_id)?;
        self.value_as_i64(val)
    }

    pub fn value_to_json(&self, val: Value) -> JsonValue {
        self.value_to_json_depth(val, 0)
    }

    fn value_to_json_depth(&self, val: Value, depth: usize) -> JsonValue {
        if depth > 64 {
            return JsonValue::Null;
        }
        match val.tag {
            TAG_NULL => JsonValue::Null,
            TAG_BOOL => JsonValue::Bool(val.payload != 0),
            TAG_I32 => JsonValue::Number(Number::from(val.payload as i32)),
            TAG_I64 => JsonValue::Number(Number::from(self.big_ints[val.payload as usize])),
            TAG_F32 => Number::from_f64(f32::from_bits(val.payload) as f64)
                .map(JsonValue::Number)
                .unwrap_or(JsonValue::Null),
            TAG_F64 => Number::from_f64(self.f64s[val.payload as usize])
                .map(JsonValue::Number)
                .unwrap_or(JsonValue::Null),
            TAG_STR => JsonValue::String(
                String::from_utf8_lossy(self.get_str_bytes(val.payload)).into_owned(),
            ),
            TAG_REF => {
                let mut m = Map::new();
                m.insert(
                    "$ref".to_string(),
                    JsonValue::Number(Number::from(val.payload as i32)),
                );
                JsonValue::Object(m)
            }
            TAG_OBJ => {
                let obj_id = val.payload;
                let obj = self.objects[obj_id as usize];
                let mut map = Map::new();
                if let Some(tid) = self.obj_type_id(obj_id, obj) {
                    map.insert(
                        "$type".to_string(),
                        JsonValue::String(
                            String::from_utf8_lossy(self.get_type_bytes(tid)).into_owned(),
                        ),
                    );
                }
                if obj.has_ref_id() {
                    map.insert(
                        "$id".to_string(),
                        JsonValue::Number(Number::from(obj.ref_id)),
                    );
                }
                let start = obj.prop_start as usize;
                let end = start + self.obj_prop_len(obj_id, obj);
                for &p in &self.props[start..end] {
                    let k = String::from_utf8_lossy(self.get_key_bytes(p.key_id())).into_owned();
                    let v = self.value_to_json_depth(p.value(), depth + 1);
                    map.insert(k, v);
                }
                if let Some(range) = self.obj_items_range(obj) {
                    let s = range.start as usize;
                    let e = s + range.len as usize;
                    let mut arr = Vec::with_capacity(range.len as usize);
                    for i in s..e {
                        arr.push(self.value_to_json_depth(
                            Value {
                                tag: self.elem_tags[i],
                                payload: self.elem_vals[i],
                            },
                            depth + 1,
                        ));
                    }
                    map.insert("$items".to_string(), JsonValue::Array(arr));
                }
                if let Some(range) = self.obj_vals_range(obj) {
                    let s = range.start as usize;
                    let e = s + range.len as usize;
                    let mut arr = Vec::with_capacity(range.len as usize);
                    for i in s..e {
                        arr.push(self.value_to_json_depth(
                            Value {
                                tag: self.elem_tags[i],
                                payload: self.elem_vals[i],
                            },
                            depth + 1,
                        ));
                    }
                    map.insert("$vals".to_string(), JsonValue::Array(arr));
                }
                JsonValue::Object(map)
            }
            TAG_RAW => JsonValue::Array(
                self.get_raw_bytes(val.payload)
                    .iter()
                    .map(|&b| JsonValue::Number(Number::from(b)))
                    .collect(),
            ),
            _ => JsonValue::Null,
        }
    }

    pub fn from_json_tree(root: &JsonValue, refs: Option<&JsonValue>) -> Self {
        let mut save = Save::new();
        let mut key_map: FxHashMap<String, u32> = FxHashMap::default();
        let root_val = save.insert_json_val(root, &mut key_map);
        save.root = if root_val.tag == TAG_OBJ {
            root_val.payload
        } else {
            save.push_object(None, None, 0, 0, None, None)
        };
        if let Some(JsonValue::Object(map)) = refs {
            for (k, v) in map {
                if let Ok(rid) = k.parse::<i32>() {
                    let val = save.insert_json_val(v, &mut key_map);
                    if val.tag == TAG_OBJ {
                        save.refs.insert(rid, val.payload);
                    } else {
                        save.synthetic_refs.insert(rid, val);
                    }
                }
            }
        }
        save
    }

    fn intern_key_str(&mut self, k: &str, key_map: &mut FxHashMap<String, u32>) -> u32 {
        if let Some(&id) = key_map.get(k) {
            id
        } else {
            let id = self.push_key_bytes(k.as_bytes());
            key_map.insert(k.to_string(), id);
            id
        }
    }

    fn insert_json_val(&mut self, v: &JsonValue, key_map: &mut FxHashMap<String, u32>) -> Value {
        match v {
            JsonValue::Null => Value::NULL,
            JsonValue::Bool(b) => Value::bool_val(*b),
            JsonValue::Number(n) => {
                if let Some(i) = n.as_i64() {
                    self.push_i64(i)
                } else if let Some(u) = n.as_u64() {
                    if u <= i64::MAX as u64 {
                        self.push_i64(u as i64)
                    } else {
                        self.push_f64(u as f64)
                    }
                } else {
                    self.push_f64(n.as_f64().unwrap_or(0.0))
                }
            }
            JsonValue::String(s) => {
                let id = self.push_str_bytes(s.as_bytes());
                Value::str_id(id)
            }
            JsonValue::Array(arr) => {
                let items: Vec<Value> = arr
                    .iter()
                    .map(|el| self.insert_json_val(el, key_map))
                    .collect();
                let start = self.elem_tags.len() as u32;
                for item in &items {
                    self.elem_tags.push(item.tag);
                    self.elem_vals.push(item.payload);
                }
                let arr_id = self.arrays.len() as u32;
                self.arrays.push(ArrayRange {
                    start,
                    len: items.len() as u32,
                });
                let obj_id = self.push_object(None, None, 0, 0, Some(arr_id), None);
                Value::obj_id(obj_id)
            }
            JsonValue::Object(map) => {
                if map.len() == 1
                    && let Some(r) = map.get("$ref").and_then(|x| x.as_i64())
                {
                    return Value::ref_id(r as i32);
                }
                let mut type_id = None;
                let mut ref_id = None;
                let mut items_arr = None;
                let mut vals_arr = None;
                let mut collected_props = Vec::new();
                for (k, val) in map {
                    if k == "$type"
                        && let Some(s) = val.as_str()
                    {
                        type_id = Some(self.push_type_bytes(s.as_bytes()));
                        continue;
                    }
                    if k == "$id"
                        && let Some(id) = val.as_i64()
                    {
                        ref_id = Some(id as i32);
                        continue;
                    }
                    if k == "$items"
                        && let Some(arr) = val.as_array()
                    {
                        let items: Vec<Value> = arr
                            .iter()
                            .map(|el| self.insert_json_val(el, key_map))
                            .collect();
                        let start = self.elem_tags.len() as u32;
                        for item in &items {
                            self.elem_tags.push(item.tag);
                            self.elem_vals.push(item.payload);
                        }
                        let arr_id = self.arrays.len() as u32;
                        self.arrays.push(ArrayRange {
                            start,
                            len: items.len() as u32,
                        });
                        items_arr = Some(arr_id);
                        continue;
                    }
                    if k == "$vals"
                        && let Some(arr) = val.as_array()
                    {
                        let items: Vec<Value> = arr
                            .iter()
                            .map(|el| self.insert_json_val(el, key_map))
                            .collect();
                        let start = self.elem_tags.len() as u32;
                        for item in &items {
                            self.elem_tags.push(item.tag);
                            self.elem_vals.push(item.payload);
                        }
                        let arr_id = self.arrays.len() as u32;
                        self.arrays.push(ArrayRange {
                            start,
                            len: items.len() as u32,
                        });
                        vals_arr = Some(arr_id);
                        continue;
                    }
                    let kid = self.intern_key_str(k, key_map);
                    let child = self.insert_json_val(val, key_map);
                    collected_props.push(Prop::new(kid, child));
                }
                let prop_start = self.props.len() as u32;
                let prop_len = collected_props.len() as u32;
                self.props.extend_from_slice(&collected_props);
                let obj_id =
                    self.push_object(type_id, ref_id, prop_start, prop_len, items_arr, vals_arr);
                if let Some(rid) = ref_id {
                    self.refs.insert(rid, obj_id);
                }
                Value::obj_id(obj_id)
            }
        }
    }
}

#[inline]
pub fn decode_utf16le_to_vec(raw: &[u8], out: &mut Vec<u8>) {
    out.reserve(raw.len() / 2);
    let mut i = 0;
    let len = raw.len();
    while i + 8 <= len {
        let w = u64::from_le_bytes([
            raw[i],
            raw[i + 1],
            raw[i + 2],
            raw[i + 3],
            raw[i + 4],
            raw[i + 5],
            raw[i + 6],
            raw[i + 7],
        ]);
        if (w & 0xFF80_FF80_FF80_FF80) != 0 {
            break;
        }
        out.extend_from_slice(&[w as u8, (w >> 16) as u8, (w >> 32) as u8, (w >> 48) as u8]);
        i += 8;
    }
    while i + 2 <= len {
        let cu = u16::from_le_bytes([raw[i], raw[i + 1]]);
        if cu >= 0x80 {
            decode_utf16le_slow(&raw[i..], out);
            return;
        }
        out.push(cu as u8);
        i += 2;
    }
}

#[inline(always)]
pub fn try_decode_utf16le_ascii_stack(raw: &[u8], dst: &mut [u8; 64]) -> Option<usize> {
    let mut i = 0;
    let mut o = 0;
    let len = raw.len();
    while i + 8 <= len {
        let w = u64::from_le_bytes([
            raw[i],
            raw[i + 1],
            raw[i + 2],
            raw[i + 3],
            raw[i + 4],
            raw[i + 5],
            raw[i + 6],
            raw[i + 7],
        ]);
        if (w & 0xFF80_FF80_FF80_FF80) != 0 {
            return None;
        }
        dst[o] = w as u8;
        dst[o + 1] = (w >> 16) as u8;
        dst[o + 2] = (w >> 32) as u8;
        dst[o + 3] = (w >> 48) as u8;
        i += 8;
        o += 4;
    }
    while i + 2 <= len {
        let cu = u16::from_le_bytes([raw[i], raw[i + 1]]);
        if cu >= 0x80 {
            return None;
        }
        dst[o] = cu as u8;
        i += 2;
        o += 1;
    }
    Some(o)
}

#[cold]
fn decode_utf16le_slow(raw: &[u8], out: &mut Vec<u8>) {
    let (pairs, _) = raw.as_chunks::<2>();
    let iter = pairs.iter().map(|c| u16::from_le_bytes(*c));
    let mut buf = [0u8; 4];
    for r in char::decode_utf16(iter) {
        let ch = r.unwrap_or('\u{FFFD}');
        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
    }
}

#[derive(Clone, Copy)]
struct KeySlot {
    hash: u32,
    key_id: u32,
    u16_start: u32,
    u16_len: u32,
}

pub struct KeyInterner {
    slots: Vec<KeySlot>,
    count: usize,
    u16_bytes: Vec<u8>,
    utf8_dedup: FxHashMap<Vec<u8>, u32>,
    tmp_utf8: Vec<u8>,
}

impl Default for KeyInterner {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyInterner {
    pub fn new() -> Self {
        let cap = 2048;
        Self {
            slots: vec![
                KeySlot {
                    hash: 0,
                    key_id: NONE_U32,
                    u16_start: 0,
                    u16_len: 0,
                };
                cap
            ],
            count: 0,
            u16_bytes: Vec::with_capacity(16 * 1024),
            utf8_dedup: FxHashMap::default(),
            tmp_utf8: Vec::with_capacity(128),
        }
    }

    #[inline(always)]
    pub fn intern_utf16le(&mut self, raw_u16: &[u8], save: &mut Save) -> u32 {
        let hash = hash_bytes32(raw_u16);
        let mask = self.slots.len() - 1;
        let mut idx = (hash as usize) & mask;
        let raw_len = raw_u16.len() as u32;
        loop {
            let slot = self.slots[idx];
            if slot.key_id == NONE_U32 {
                break;
            }
            if slot.hash == hash && slot.u16_len == raw_len {
                let s = slot.u16_start as usize;
                if &self.u16_bytes[s..s + raw_len as usize] == raw_u16 {
                    return slot.key_id;
                }
            }
            idx = (idx + 1) & mask;
        }
        self.insert_slow(raw_u16, hash, save)
    }

    #[cold]
    fn insert_slow(&mut self, raw_u16: &[u8], hash: u32, save: &mut Save) -> u32 {
        if (self.count + 1) * 10 >= self.slots.len() * 6 {
            self.grow();
        }
        self.tmp_utf8.clear();
        decode_utf16le_to_vec(raw_u16, &mut self.tmp_utf8);

        let key_id = if let Some(&existing) = self.utf8_dedup.get(&self.tmp_utf8) {
            existing
        } else {
            let id = save.push_key_bytes(&self.tmp_utf8);
            self.utf8_dedup.insert(self.tmp_utf8.clone(), id);
            id
        };

        let u16_start = self.u16_bytes.len() as u32;
        self.u16_bytes.extend_from_slice(raw_u16);

        let mask = self.slots.len() - 1;
        let mut idx = (hash as usize) & mask;
        while self.slots[idx].key_id != NONE_U32 {
            idx = (idx + 1) & mask;
        }
        self.slots[idx] = KeySlot {
            hash,
            key_id,
            u16_start,
            u16_len: raw_u16.len() as u32,
        };
        self.count += 1;
        key_id
    }

    fn grow(&mut self) {
        let new_cap = self.slots.len() * 2;
        let mut new_slots = vec![
            KeySlot {
                hash: 0,
                key_id: NONE_U32,
                u16_start: 0,
                u16_len: 0,
            };
            new_cap
        ];
        let mask = new_cap - 1;
        for &slot in &self.slots {
            if slot.key_id != NONE_U32 {
                let mut idx = (slot.hash as usize) & mask;
                while new_slots[idx].key_id != NONE_U32 {
                    idx = (idx + 1) & mask;
                }
                new_slots[idx] = slot;
            }
        }
        self.slots = new_slots;
    }
}

#[derive(Clone, Copy)]
struct ValSlot {
    hash: u32,
    str_id: u32,
}

pub struct ValInterner {
    slots: Vec<ValSlot>,
    count: usize,
    tmp_utf8: Vec<u8>,
}

impl Default for ValInterner {
    fn default() -> Self {
        Self::new()
    }
}

impl ValInterner {
    pub fn new() -> Self {
        Self {
            slots: vec![
                ValSlot {
                    hash: 0,
                    str_id: NONE_U32,
                };
                1024
            ],
            count: 0,
            tmp_utf8: Vec::with_capacity(256),
        }
    }

    pub fn reserve_for_estimated_bytes(&mut self, est_raw: usize) {
        if est_raw < 64 * 1024 {
            return;
        }
        let target = ((est_raw / 1000).next_power_of_two()).clamp(1024, 262_144);
        if target > self.slots.len() {
            self.slots = vec![
                ValSlot {
                    hash: 0,
                    str_id: NONE_U32,
                };
                target
            ];
        }
    }

    #[inline(always)]
    pub fn intern_utf8(&mut self, utf8: &[u8], save: &mut Save) -> u32 {
        let hash = hash_bytes32(utf8);
        let mask = self.slots.len() - 1;
        let mut idx = (hash as usize) & mask;
        loop {
            let slot = self.slots[idx];
            if slot.str_id == NONE_U32 {
                return self.insert_miss(idx, hash, utf8, save);
            }
            if slot.hash == hash && save.get_str_bytes(slot.str_id) == utf8 {
                return slot.str_id;
            }
            idx = (idx + 1) & mask;
        }
    }

    #[inline]
    fn insert_miss(&mut self, mut idx: usize, hash: u32, utf8: &[u8], save: &mut Save) -> u32 {
        let str_id = save.push_str_bytes(utf8);
        if (self.count + 1) * 10 >= self.slots.len() * 7 {
            self.grow();
            let mask = self.slots.len() - 1;
            idx = (hash as usize) & mask;
            while self.slots[idx].str_id != NONE_U32 {
                idx = (idx + 1) & mask;
            }
        }
        self.slots[idx] = ValSlot { hash, str_id };
        self.count += 1;
        str_id
    }

    #[inline(always)]
    pub fn intern_utf16le_short(&mut self, raw_u16: &[u8], save: &mut Save) -> u32 {
        let mut stack = [0u8; 64];
        if let Some(n) = try_decode_utf16le_ascii_stack(raw_u16, &mut stack) {
            return self.intern_utf8(&stack[..n], save);
        }
        self.intern_utf16le_non_ascii(raw_u16, save)
    }

    #[cold]
    fn intern_utf16le_non_ascii(&mut self, raw_u16: &[u8], save: &mut Save) -> u32 {
        self.tmp_utf8.clear();
        decode_utf16le_to_vec(raw_u16, &mut self.tmp_utf8);
        let hash = hash_bytes32(&self.tmp_utf8);
        let mask = self.slots.len() - 1;
        let mut idx = (hash as usize) & mask;
        loop {
            let slot = self.slots[idx];
            if slot.str_id == NONE_U32 {
                let str_id = save.push_str_bytes(&self.tmp_utf8);
                if (self.count + 1) * 10 >= self.slots.len() * 7 {
                    self.grow();
                    let mask2 = self.slots.len() - 1;
                    idx = (hash as usize) & mask2;
                    while self.slots[idx].str_id != NONE_U32 {
                        idx = (idx + 1) & mask2;
                    }
                }
                self.slots[idx] = ValSlot { hash, str_id };
                self.count += 1;
                return str_id;
            }
            if slot.hash == hash && save.get_str_bytes(slot.str_id) == self.tmp_utf8.as_slice() {
                return slot.str_id;
            }
            idx = (idx + 1) & mask;
        }
    }

    #[cold]
    fn grow(&mut self) {
        let new_cap = self.slots.len() * 2;
        let mut new_slots = vec![
            ValSlot {
                hash: 0,
                str_id: NONE_U32,
            };
            new_cap
        ];
        let mask = new_cap - 1;
        for &slot in &self.slots {
            if slot.str_id != NONE_U32 {
                let mut idx = (slot.hash as usize) & mask;
                while new_slots[idx].str_id != NONE_U32 {
                    idx = (idx + 1) & mask;
                }
                new_slots[idx] = slot;
            }
        }
        self.slots = new_slots;
    }
}
