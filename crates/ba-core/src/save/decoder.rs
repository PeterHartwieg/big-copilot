use std::io::BufRead;

use super::arena::{
    ArrayRange, FxHashMap, KEY_ID_MASK, KeyInterner, Prop, Save, TAG_RAW, TypeSlots, ValInterner,
    Value, decode_utf16le_to_vec,
};
use super::stream::GzipStream;
use super::{DecodeError, MAX_DEPTH};

const END_OBJECT: u8 = 0x05;
const BEGIN_ITEMS: u8 = 0x06;
const END_ITEMS: u8 = 0x07;
const PACKED_ITEMS: u8 = 0x08;
const STRING_CACHE_CHARS: usize = 64;
const MAX_DECODED_ELEMENTS: usize = 16_000_000;
const MAX_RAW_SPANS: usize = 500_000;

const IS_PROP_TAG: [bool; 256] = {
    let mut t = [false; 256];
    let tags = [
        0x01u8, 0x03, 0x09, 0x0B, 0x0D, 0x0F, 0x11, 0x13, 0x15, 0x17, 0x19, 0x1B, 0x1D, 0x1F, 0x21,
        0x23, 0x25, 0x27, 0x29, 0x2B, 0x2D, 0x32,
    ];
    let mut i = 0;
    while i < tags.len() {
        t[tags[i] as usize] = true;
        i += 1;
    }
    t
};

const POW10_F64: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

struct Decoder<R: BufRead> {
    stream: GzipStream<R>,
    save: Save,
    type_slots: TypeSlots,
    key_interner: KeyInterner,
    val_interner: ValInterner,
    scratch_props: Vec<Prop>,
    scratch_elems: Vec<Value>,
    scratch_vals: Vec<Value>,
    tmp_raw: Vec<u8>,
    tmp_utf8: Vec<u8>,
    max_elements: usize,
}

pub fn decode_save(compressed: &[u8], limit: usize) -> Result<Save, DecodeError> {
    decode_save_with_element_limit(compressed, limit, MAX_DECODED_ELEMENTS)
}

pub fn decode_save_with_element_limit(
    compressed: &[u8],
    limit: usize,
    max_elements: usize,
) -> Result<Save, DecodeError> {
    let est_hint = if compressed.len() >= 18 {
        let isize_le = u32::from_le_bytes([
            compressed[compressed.len() - 4],
            compressed[compressed.len() - 3],
            compressed[compressed.len() - 2],
            compressed[compressed.len() - 1],
        ]) as usize;
        Some(isize_le.min(limit).min(compressed.len().saturating_mul(20)))
    } else {
        None
    };
    decode_save_reader_with_element_limit(compressed, limit, est_hint, max_elements)
}

pub fn decode_save_reader<R: BufRead>(
    reader: R,
    limit: usize,
    est_raw_hint: Option<usize>,
) -> Result<Save, DecodeError> {
    decode_save_reader_with_element_limit(reader, limit, est_raw_hint, MAX_DECODED_ELEMENTS)
}

pub fn decode_save_reader_with_element_limit<R: BufRead>(
    reader: R,
    limit: usize,
    est_raw_hint: Option<usize>,
    max_elements: usize,
) -> Result<Save, DecodeError> {
    let mut stream = GzipStream::new(reader, limit)?;
    if stream.buffered_len() == 0 {
        return Err(DecodeError::Format("not an Easy Save 3 stream"));
    }
    let magic = stream.read_u8()?;
    if magic != 0x02 {
        return Err(DecodeError::Format("not an Easy Save 3 stream"));
    }

    let mut save = Save::new();
    let mut val_interner = ValInterner::new();

    if stream.buffered_len() >= 4096
        && let Some(est_raw) = est_raw_hint
    {
        let clamped = est_raw.min(limit);
        if clamped >= 4096 {
            save.reserve_for_estimated_bytes(clamped);
            val_interner.reserve_for_estimated_bytes(clamped);
        }
    }

    let mut dec = Decoder {
        stream,
        save,
        type_slots: TypeSlots::new(),
        key_interner: KeyInterner::new(),
        val_interner,
        scratch_props: Vec::with_capacity(256),
        scratch_elems: Vec::with_capacity(256),
        scratch_vals: Vec::with_capacity(64),
        tmp_raw: Vec::new(),
        tmp_utf8: Vec::new(),
        max_elements,
    };

    let root = dec.read_instance(true, 0)?;
    let Some(root_id) = root else {
        return Err(DecodeError::Format("Easy Save 3 root is not an object"));
    };

    let decompressed_bytes = dec.stream.verify_eof()?;
    dec.save.root = root_id;
    dec.save.decompressed_bytes = decompressed_bytes;
    dec.save.type_slot_count = dec.type_slots.len();
    Ok(dec.save)
}

impl<R: BufRead> Decoder<R> {
    #[inline(always)]
    fn pending_elements(&self) -> usize {
        self.save
            .elem_tags
            .len()
            .saturating_add(self.scratch_elems.len())
            .saturating_add(self.scratch_vals.len())
    }

    #[inline(always)]
    fn read_string_header(&mut self) -> Result<Option<usize>, DecodeError> {
        let marker = self.stream.read_u8()?;
        if marker == 0 {
            return Ok(None);
        }
        if marker != 1 {
            return Err(DecodeError::Format("invalid string marker"));
        }
        let n = self.stream.read_i32()?;
        if n < 0 {
            return Err(DecodeError::Format("string length exceeds stream bounds"));
        }
        let byte_len = (n as usize)
            .checked_mul(2)
            .ok_or(DecodeError::Format("string length overflows"))?;
        if byte_len > self.stream.remaining_limit() {
            return Err(DecodeError::Format("string length exceeds stream bounds"));
        }
        Ok(Some(byte_len))
    }

    #[inline]
    fn read_key_string(&mut self) -> Result<Option<u32>, DecodeError> {
        let Some(byte_len) = self.read_string_header()? else {
            return Ok(None);
        };
        let key_id = if byte_len <= self.stream.max_short_slice() {
            let raw = self.stream.read_short_slice(byte_len)?;
            self.key_interner.intern_utf16le(raw, &mut self.save)
        } else {
            self.stream
                .read_exact_into_vec(byte_len, &mut self.tmp_raw)?;
            self.key_interner
                .intern_utf16le(&self.tmp_raw, &mut self.save)
        };
        if key_id > KEY_ID_MASK {
            return Err(DecodeError::Format("too many unique property keys"));
        }
        Ok(Some(key_id))
    }

    #[inline]
    fn read_type_string(&mut self) -> Result<Option<u32>, DecodeError> {
        let Some(byte_len) = self.read_string_header()? else {
            return Ok(None);
        };
        self.tmp_utf8.clear();
        if byte_len <= self.stream.max_short_slice() {
            let raw = self.stream.read_short_slice(byte_len)?;
            decode_utf16le_to_vec(raw, &mut self.tmp_utf8);
        } else {
            self.stream
                .read_exact_into_vec(byte_len, &mut self.tmp_raw)?;
            decode_utf16le_to_vec(&self.tmp_raw, &mut self.tmp_utf8);
        }
        let tid = self.save.push_type_bytes(&self.tmp_utf8);
        Ok(Some(tid))
    }

    #[inline]
    fn read_val_string(&mut self) -> Result<Option<u32>, DecodeError> {
        let Some(byte_len) = self.read_string_header()? else {
            return Ok(None);
        };
        let char_len = byte_len / 2;
        if char_len <= STRING_CACHE_CHARS && byte_len <= self.stream.max_short_slice() {
            let raw = self.stream.read_short_slice(byte_len)?;
            let str_id = self.val_interner.intern_utf16le_short(raw, &mut self.save);
            return Ok(Some(str_id));
        }
        if byte_len <= self.stream.max_short_slice() {
            let raw = self.stream.read_short_slice(byte_len)?;
            self.tmp_utf8.clear();
            decode_utf16le_to_vec(raw, &mut self.tmp_utf8);
            let str_id = self.save.push_str_bytes(&self.tmp_utf8);
            Ok(Some(str_id))
        } else {
            self.stream
                .read_exact_into_vec(byte_len, &mut self.tmp_raw)?;
            self.tmp_utf8.clear();
            decode_utf16le_to_vec(&self.tmp_raw, &mut self.tmp_utf8);
            let str_id = self.save.push_str_bytes(&self.tmp_utf8);
            Ok(Some(str_id))
        }
    }

    #[cold]
    fn skip_string(&mut self) -> Result<(), DecodeError> {
        let Some(byte_len) = self.read_string_header()? else {
            return Ok(());
        };
        self.stream.skip_exact(byte_len)
    }

    #[inline]
    fn read_instance(
        &mut self,
        mut with_ref_id: bool,
        depth: usize,
    ) -> Result<Option<u32>, DecodeError> {
        let depth = depth + 1;
        if depth > MAX_DEPTH {
            return Err(DecodeError::Format("nesting deeper than 128"));
        }

        let (type_id, ref_id) = {
            let avail = self.stream.buffered();
            if avail.len() >= 9 {
                let head = avail[0];
                match head {
                    0x30 => {
                        let slot = i32::from_le_bytes([avail[1], avail[2], avail[3], avail[4]]);
                        let tid = self.type_slots.get(slot);
                        if with_ref_id {
                            let rid = i32::from_le_bytes([avail[5], avail[6], avail[7], avail[8]]);
                            self.stream.advance(9);
                            (tid, Some(rid))
                        } else {
                            self.stream.advance(5);
                            (tid, None)
                        }
                    }
                    0x2E => {
                        self.stream.advance(1);
                        (None, None)
                    }
                    0x00 | 0x2D => {
                        self.stream.advance(1);
                        return Ok(None);
                    }
                    0x2F => {
                        self.stream.advance(1);
                        let slot = self.stream.read_i32()?;
                        let tid = self.read_type_string()?;
                        self.type_slots.insert(slot, tid);
                        let rid = if with_ref_id {
                            Some(self.stream.read_i32()?)
                        } else {
                            None
                        };
                        (tid, rid)
                    }
                    _ => return Err(DecodeError::Format("invalid instance header")),
                }
            } else {
                let head = self.stream.read_u8()?;
                let tid = match head {
                    0x00 | 0x2D => return Ok(None),
                    0x2F => {
                        let slot = self.stream.read_i32()?;
                        let tid = self.read_type_string()?;
                        self.type_slots.insert(slot, tid);
                        tid
                    }
                    0x30 => {
                        let slot = self.stream.read_i32()?;
                        self.type_slots.get(slot)
                    }
                    0x2E => {
                        with_ref_id = false;
                        None
                    }
                    _ => return Err(DecodeError::Format("invalid instance header")),
                };
                let rid = if with_ref_id {
                    Some(self.stream.read_i32()?)
                } else {
                    None
                };
                (tid, rid)
            }
        };

        let obj_id = self.read_body(type_id, ref_id, depth)?;
        if let Some(rid) = ref_id {
            self.save.refs.insert(rid, obj_id);
        }
        Ok(Some(obj_id))
    }

    #[inline(always)]
    fn push_body_prop(
        scratch_props: &mut Vec<Prop>,
        prop_base: usize,
        seen_mask: &mut u64,
        large_key_map: &mut Option<FxHashMap<u32, usize>>,
        key_id: u32,
        val: Value,
    ) {
        let prop = Prop::new(key_id, val);
        if let Some(map) = large_key_map.as_mut() {
            if let Some(&rel_idx) = map.get(&key_id) {
                scratch_props[prop_base + rel_idx] = prop;
            } else {
                let rel = scratch_props.len() - prop_base;
                map.insert(key_id, rel);
                scratch_props.push(prop);
            }
            return;
        }
        let bit = 1u64 << (key_id & 63);
        if (*seen_mask & bit) == 0 {
            *seen_mask |= bit;
            scratch_props.push(prop);
            if scratch_props.len() - prop_base == 64 {
                Self::promote_large_key_map(scratch_props, prop_base, large_key_map);
            }
            return;
        }
        for p in &mut scratch_props[prop_base..] {
            if p.key_id() == key_id {
                *p = prop;
                return;
            }
        }
        scratch_props.push(prop);
        if scratch_props.len() - prop_base == 64 {
            Self::promote_large_key_map(scratch_props, prop_base, large_key_map);
        }
    }

    #[cold]
    fn promote_large_key_map(
        scratch_props: &[Prop],
        prop_base: usize,
        large_key_map: &mut Option<FxHashMap<u32, usize>>,
    ) {
        let mut map = FxHashMap::default();
        map.reserve(128);
        for (i, p) in scratch_props[prop_base..].iter().enumerate() {
            map.insert(p.key_id(), i);
        }
        *large_key_map = Some(map);
    }

    fn read_body(
        &mut self,
        type_id: Option<u32>,
        ref_id: Option<i32>,
        depth: usize,
    ) -> Result<u32, DecodeError> {
        let depth = depth + 1;
        if depth > MAX_DEPTH {
            return Err(DecodeError::Format("nesting deeper than 128"));
        }
        let prop_base = self.scratch_props.len();
        let val_base = self.scratch_vals.len();
        let mut items_arr: Option<u32> = None;
        let mut has_vals = false;
        let mut seen_mask: u64 = 0;
        let mut large_key_map: Option<FxHashMap<u32, usize>> = None;

        loop {
            if self.pending_elements() >= self.max_elements {
                return Err(DecodeError::Format("save exceeds decoded memory budget"));
            }
            let avail = self.stream.buffered();
            if avail.len() >= 144 {
                let tag = avail[0];
                if tag == END_OBJECT {
                    self.stream.advance(1);
                    return self
                        .finish_body(type_id, ref_id, prop_base, val_base, items_arr, has_vals);
                }
                if IS_PROP_TAG[tag as usize] && avail[1] == 1 {
                    let n = i32::from_le_bytes([avail[2], avail[3], avail[4], avail[5]]);
                    if (n as u32) <= STRING_CACHE_CHARS as u32 {
                        let key_end = 6 + (n as usize) * 2;
                        let key_id = self
                            .key_interner
                            .intern_utf16le(&avail[6..key_end], &mut self.save);
                        if key_id > KEY_ID_MASK {
                            return Err(DecodeError::Format("too many unique property keys"));
                        }
                        let val = match tag {
                            0x17 => {
                                let v = i32::from_le_bytes([
                                    avail[key_end],
                                    avail[key_end + 1],
                                    avail[key_end + 2],
                                    avail[key_end + 3],
                                ]);
                                self.stream.advance(key_end + 4);
                                Value::i32_val(v)
                            }
                            0x1F => {
                                let bits = u32::from_le_bytes([
                                    avail[key_end],
                                    avail[key_end + 1],
                                    avail[key_end + 2],
                                    avail[key_end + 3],
                                ]);
                                self.stream.advance(key_end + 4);
                                Value::f32_bits(bits)
                            }
                            0x2B => {
                                let b = avail[key_end] != 0;
                                self.stream.advance(key_end + 1);
                                Value::bool_val(b)
                            }
                            0x2D => {
                                self.stream.advance(key_end);
                                Value::NULL
                            }
                            0x09 => {
                                let rid = i32::from_le_bytes([
                                    avail[key_end],
                                    avail[key_end + 1],
                                    avail[key_end + 2],
                                    avail[key_end + 3],
                                ]);
                                self.stream.advance(key_end + 4);
                                Value::ref_id(rid)
                            }
                            0x11 => {
                                let v = avail[key_end] as i32;
                                self.stream.advance(key_end + 1);
                                Value::i32_val(v)
                            }
                            0x0F => {
                                let v = avail[key_end] as i8 as i32;
                                self.stream.advance(key_end + 1);
                                Value::i32_val(v)
                            }
                            0x13 => {
                                let v =
                                    i16::from_le_bytes([avail[key_end], avail[key_end + 1]]) as i32;
                                self.stream.advance(key_end + 2);
                                Value::i32_val(v)
                            }
                            0x15 => {
                                let v =
                                    u16::from_le_bytes([avail[key_end], avail[key_end + 1]]) as i32;
                                self.stream.advance(key_end + 2);
                                Value::i32_val(v)
                            }
                            0x19 => {
                                let v = u32::from_le_bytes([
                                    avail[key_end],
                                    avail[key_end + 1],
                                    avail[key_end + 2],
                                    avail[key_end + 3],
                                ]) as i64;
                                self.stream.advance(key_end + 4);
                                self.save.push_i64(v)
                            }
                            0x1D | 0x1B => {
                                let v = i64::from_le_bytes([
                                    avail[key_end],
                                    avail[key_end + 1],
                                    avail[key_end + 2],
                                    avail[key_end + 3],
                                    avail[key_end + 4],
                                    avail[key_end + 5],
                                    avail[key_end + 6],
                                    avail[key_end + 7],
                                ]);
                                self.stream.advance(key_end + 8);
                                self.save.push_i64(v)
                            }
                            0x21 => {
                                let v = f64::from_le_bytes([
                                    avail[key_end],
                                    avail[key_end + 1],
                                    avail[key_end + 2],
                                    avail[key_end + 3],
                                    avail[key_end + 4],
                                    avail[key_end + 5],
                                    avail[key_end + 6],
                                    avail[key_end + 7],
                                ]);
                                self.stream.advance(key_end + 8);
                                self.save.push_f64(v)
                            }
                            0x27 => {
                                let sm = avail[key_end];
                                if sm == 0 {
                                    self.stream.advance(key_end + 1);
                                    Value::NULL
                                } else if sm == 1 {
                                    let vn = i32::from_le_bytes([
                                        avail[key_end + 1],
                                        avail[key_end + 2],
                                        avail[key_end + 3],
                                        avail[key_end + 4],
                                    ]);
                                    if (vn as u32) <= STRING_CACHE_CHARS as u32 {
                                        let v_start = key_end + 5;
                                        let v_end = v_start + (vn as usize) * 2;
                                        if v_end <= avail.len() {
                                            let sid = self.val_interner.intern_utf16le_short(
                                                &avail[v_start..v_end],
                                                &mut self.save,
                                            );
                                            self.stream.advance(v_end);
                                            Value::str_id(sid)
                                        } else {
                                            self.stream.advance(key_end);
                                            match self.read_val_string()? {
                                                Some(id) => Value::str_id(id),
                                                None => Value::NULL,
                                            }
                                        }
                                    } else {
                                        self.stream.advance(key_end);
                                        match self.read_val_string()? {
                                            Some(id) => Value::str_id(id),
                                            None => Value::NULL,
                                        }
                                    }
                                } else {
                                    self.stream.advance(key_end);
                                    match self.read_val_string()? {
                                        Some(id) => Value::str_id(id),
                                        None => Value::NULL,
                                    }
                                }
                            }
                            0x01 => {
                                self.stream.advance(key_end);
                                match self.read_instance(true, depth)? {
                                    Some(id) => Value::obj_id(id),
                                    None => Value::NULL,
                                }
                            }
                            0x03 => {
                                self.stream.advance(key_end);
                                match self.read_instance(false, depth)? {
                                    Some(id) => Value::obj_id(id),
                                    None => Value::NULL,
                                }
                            }
                            _ => {
                                self.stream.advance(key_end);
                                self.read_value(tag, depth)?
                            }
                        };
                        Self::push_body_prop(
                            &mut self.scratch_props,
                            prop_base,
                            &mut seen_mask,
                            &mut large_key_map,
                            key_id,
                            val,
                        );
                        continue;
                    }
                }
            }

            let tag = self.stream.read_u8()?;
            if IS_PROP_TAG[tag as usize] {
                let key_opt = self.read_key_string()?;
                let val = self.read_value(tag, depth)?;
                if let Some(key_id) = key_opt {
                    Self::push_body_prop(
                        &mut self.scratch_props,
                        prop_base,
                        &mut seen_mask,
                        &mut large_key_map,
                        key_id,
                        val,
                    );
                }
                continue;
            }
            if tag == END_OBJECT {
                return self.finish_body(type_id, ref_id, prop_base, val_base, items_arr, has_vals);
            }
            if tag == BEGIN_ITEMS {
                items_arr = Some(self.read_items(depth)?);
            } else if tag == PACKED_ITEMS {
                items_arr = Some(self.read_packed(type_id)?);
            } else if tag > 0 && IS_PROP_TAG[(tag - 1) as usize] {
                let val = self.read_value(tag - 1, depth)?;
                self.scratch_vals.push(val);
                has_vals = true;
            } else {
                return Err(DecodeError::Format("invalid body tag"));
            }
        }
    }

    #[inline(always)]
    fn finish_body(
        &mut self,
        type_id: Option<u32>,
        ref_id: Option<i32>,
        prop_base: usize,
        val_base: usize,
        items_arr: Option<u32>,
        has_vals: bool,
    ) -> Result<u32, DecodeError> {
        let prop_start = self.save.props.len() as u32;
        let prop_len = (self.scratch_props.len() - prop_base) as u32;
        if prop_len > 0 {
            self.save
                .props
                .try_reserve(prop_len as usize)
                .map_err(|_| DecodeError::Format("save exceeds decoded memory budget"))?;
            self.save
                .props
                .extend_from_slice(&self.scratch_props[prop_base..]);
            self.scratch_props.truncate(prop_base);
        }

        let vals_arr = if has_vals {
            let start = self.save.elem_tags.len() as u32;
            let slice = &self.scratch_vals[val_base..];
            let len = slice.len() as u32;
            self.save
                .elem_tags
                .try_reserve(slice.len())
                .map_err(|_| DecodeError::Format("save exceeds decoded memory budget"))?;
            self.save
                .elem_vals
                .try_reserve(slice.len())
                .map_err(|_| DecodeError::Format("save exceeds decoded memory budget"))?;
            for &v in slice {
                self.save.elem_tags.push(v.tag);
                self.save.elem_vals.push(v.payload);
            }
            self.scratch_vals.truncate(val_base);
            let arr_id = self.save.arrays.len() as u32;
            self.save.arrays.push(ArrayRange { start, len });
            Some(arr_id)
        } else {
            None
        };

        let obj_id = self
            .save
            .push_object(type_id, ref_id, prop_start, prop_len, items_arr, vals_arr);
        Ok(obj_id)
    }

    fn read_value(&mut self, tag: u8, depth: usize) -> Result<Value, DecodeError> {
        match tag {
            0x17 => Ok(Value::i32_val(self.stream.read_i32()?)),
            0x01 => Ok(match self.read_instance(true, depth)? {
                Some(id) => Value::obj_id(id),
                None => Value::NULL,
            }),
            0x27 => Ok(match self.read_val_string()? {
                Some(id) => Value::str_id(id),
                None => Value::NULL,
            }),
            0x1F => Ok(Value::f32_bits(self.stream.read_u32()?)),
            0x03 => Ok(match self.read_instance(false, depth)? {
                Some(id) => Value::obj_id(id),
                None => Value::NULL,
            }),
            0x2B => Ok(Value::bool_val(self.stream.read_u8()? != 0)),
            0x2D => Ok(Value::NULL),
            0x1D | 0x1B => {
                let v = self.stream.read_i64()?;
                Ok(self.save.push_i64(v))
            }
            0x11 => Ok(Value::i32_val(self.stream.read_u8()? as i32)),
            0x09 => Ok(Value::ref_id(self.stream.read_i32()?)),
            0x21 => {
                let v = self.stream.read_f64()?;
                Ok(self.save.push_f64(v))
            }
            0x0F => Ok(Value::i32_val(self.stream.read_u8()? as i8 as i32)),
            0x13 => Ok(Value::i32_val(self.stream.read_i16()? as i32)),
            0x15 => Ok(Value::i32_val(self.stream.read_u16()? as i32)),
            0x19 => {
                let v = self.stream.read_u32()? as i64;
                Ok(self.save.push_i64(v))
            }
            0x23 => {
                let raw = self.stream.read_fixed::<16>()?;
                let flags = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
                let hi = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
                let lo = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
                let mid = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
                let v = decode_csharp_decimal(flags, hi, lo, mid);
                Ok(self.save.push_f64(v))
            }
            0x25 => {
                let cu = self.stream.read_u16()?;
                let ch = char::from_u32(cu as u32).unwrap_or('\u{FFFD}');
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                let sid = self.val_interner.intern_utf8(s.as_bytes(), &mut self.save);
                Ok(Value::str_id(sid))
            }
            0x29 => {
                let raw = self.stream.read_fixed::<16>()?;
                let guid = format_guid_le(&raw);
                let sid = self.val_interner.intern_utf8(&guid, &mut self.save);
                Ok(Value::str_id(sid))
            }
            0x0B => {
                let _ = self.stream.read_fixed::<4>()?;
                self.save.external_refs += 1;
                Ok(Value::NULL)
            }
            0x0D => {
                let _ = self.stream.read_fixed::<16>()?;
                self.save.external_refs += 1;
                Ok(Value::NULL)
            }
            0x32 => {
                self.skip_string()?;
                self.save.external_refs += 1;
                Ok(Value::NULL)
            }
            _ => Err(DecodeError::Format("invalid value tag")),
        }
    }

    fn read_items(&mut self, depth: usize) -> Result<u32, DecodeError> {
        let depth = depth + 1;
        if depth > MAX_DEPTH {
            return Err(DecodeError::Format("nesting deeper than 128"));
        }
        let _ = self.stream.read_i64()?;
        let elem_base = self.scratch_elems.len();
        loop {
            if self.pending_elements() >= self.max_elements {
                return Err(DecodeError::Format("save exceeds decoded memory budget"));
            }
            let avail = self.stream.buffered();
            if avail.len() >= 9 {
                let mark = avail[0];
                match mark {
                    END_ITEMS => {
                        self.stream.advance(1);
                        break;
                    }
                    0x18 => {
                        let v = i32::from_le_bytes([avail[1], avail[2], avail[3], avail[4]]);
                        self.stream.advance(5);
                        self.scratch_elems.push(Value::i32_val(v));
                        continue;
                    }
                    0x20 => {
                        let bits = u32::from_le_bytes([avail[1], avail[2], avail[3], avail[4]]);
                        self.stream.advance(5);
                        self.scratch_elems.push(Value::f32_bits(bits));
                        continue;
                    }
                    0x02 => {
                        self.stream.advance(1);
                        let v = match self.read_instance(true, depth)? {
                            Some(id) => Value::obj_id(id),
                            None => Value::NULL,
                        };
                        self.scratch_elems.push(v);
                        continue;
                    }
                    0x04 => {
                        self.stream.advance(1);
                        let v = match self.read_instance(false, depth)? {
                            Some(id) => Value::obj_id(id),
                            None => Value::NULL,
                        };
                        self.scratch_elems.push(v);
                        continue;
                    }
                    0x2C => {
                        let b = avail[1] != 0;
                        self.stream.advance(2);
                        self.scratch_elems.push(Value::bool_val(b));
                        continue;
                    }
                    0x2E => {
                        self.stream.advance(1);
                        self.scratch_elems.push(Value::NULL);
                        continue;
                    }
                    0x0A => {
                        let rid = i32::from_le_bytes([avail[1], avail[2], avail[3], avail[4]]);
                        self.stream.advance(5);
                        self.scratch_elems.push(Value::ref_id(rid));
                        continue;
                    }
                    _ => {}
                }
            }
            let mark = self.stream.read_u8()?;
            if mark == END_ITEMS {
                break;
            }
            if mark == 0 || !IS_PROP_TAG[(mark - 1) as usize] {
                return Err(DecodeError::Format("invalid element marker"));
            }
            let val = self.read_value(mark - 1, depth)?;
            self.scratch_elems.push(val);
        }
        let start = self.save.elem_tags.len() as u32;
        let slice = &self.scratch_elems[elem_base..];
        let len = slice.len() as u32;
        if !slice.is_empty() {
            self.save
                .elem_tags
                .try_reserve(slice.len())
                .map_err(|_| DecodeError::Format("save exceeds decoded memory budget"))?;
            self.save
                .elem_vals
                .try_reserve(slice.len())
                .map_err(|_| DecodeError::Format("save exceeds decoded memory budget"))?;
            for &v in slice {
                self.save.elem_tags.push(v.tag);
                self.save.elem_vals.push(v.payload);
            }
            self.scratch_elems.truncate(elem_base);
        }
        let arr_id = self.save.arrays.len() as u32;
        self.save.arrays.push(ArrayRange { start, len });
        Ok(arr_id)
    }

    #[cold]
    fn read_packed(&mut self, type_id: Option<u32>) -> Result<u32, DecodeError> {
        let count_i = self.stream.read_i32()?;
        let size_i = self.stream.read_i32()?;
        if count_i < 0 || size_i < 1 {
            return Err(DecodeError::Format("invalid packed array dimensions"));
        }
        let count = count_i as usize;
        let size = size_i as usize;
        let total_bytes = (count as u64)
            .checked_mul(size as u64)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(DecodeError::Format("packed array overflows"))?;
        if total_bytes > self.stream.remaining_limit() {
            return Err(DecodeError::Format("packed array exceeds stream bounds"));
        }
        if count > self.max_elements.saturating_sub(self.pending_elements()) {
            return Err(DecodeError::Format("save exceeds decoded memory budget"));
        }

        let start = self.save.elem_tags.len() as u32;
        let elem_kind = match type_id {
            Some(tid) => {
                let bytes = self.save.get_type_bytes(tid);
                let base = match bytes.iter().position(|&b| b == b'[') {
                    Some(p) => &bytes[..p],
                    None => bytes,
                };
                match (base, size) {
                    (b"System.Boolean", 1) => 1u8,
                    (b"System.Int32", 4) => 2u8,
                    (b"System.Int64", 8) => 3u8,
                    (b"System.Single", 4) => 4u8,
                    (b"System.Double", 8) => 5u8,
                    _ => 0u8,
                }
            }
            None => 0u8,
        };

        if elem_kind == 0 && count > MAX_RAW_SPANS.saturating_sub(self.save.raw_spans.len()) {
            return Err(DecodeError::Format("save exceeds decoded memory budget"));
        }

        let init_cap = count.min(4096);
        self.save
            .elem_tags
            .try_reserve(init_cap)
            .map_err(|_| DecodeError::Format("save exceeds decoded memory budget"))?;
        self.save
            .elem_vals
            .try_reserve(init_cap)
            .map_err(|_| DecodeError::Format("save exceeds decoded memory budget"))?;

        match elem_kind {
            1 => {
                for _ in 0..count {
                    let b = self.stream.read_u8()?;
                    let v = Value::bool_val(b != 0);
                    self.save.elem_tags.push(v.tag);
                    self.save.elem_vals.push(v.payload);
                }
            }
            2 => {
                for _ in 0..count {
                    let x = self.stream.read_i32()?;
                    let v = Value::i32_val(x);
                    self.save.elem_tags.push(v.tag);
                    self.save.elem_vals.push(v.payload);
                }
            }
            3 => {
                for _ in 0..count {
                    let x = self.stream.read_i64()?;
                    let v = self.save.push_i64(x);
                    self.save.elem_tags.push(v.tag);
                    self.save.elem_vals.push(v.payload);
                }
            }
            4 => {
                for _ in 0..count {
                    let bits = self.stream.read_u32()?;
                    let v = Value::f32_bits(bits);
                    self.save.elem_tags.push(v.tag);
                    self.save.elem_vals.push(v.payload);
                }
            }
            5 => {
                for _ in 0..count {
                    let x = self.stream.read_f64()?;
                    let v = self.save.push_f64(x);
                    self.save.elem_tags.push(v.tag);
                    self.save.elem_vals.push(v.payload);
                }
            }
            _ => {
                let mut chunk = Vec::new();
                for _ in 0..count {
                    self.stream.read_exact_into_vec(size, &mut chunk)?;
                    let raw_off = self.save.raw_bytes.len() as u32;
                    self.save.raw_bytes.extend_from_slice(&chunk);
                    let raw_id = self.save.raw_spans.len() as u32;
                    self.save.raw_spans.push((raw_off, size as u32));
                    self.save.elem_tags.push(TAG_RAW);
                    self.save.elem_vals.push(raw_id);
                }
            }
        }

        let arr_id = self.save.arrays.len() as u32;
        self.save.arrays.push(ArrayRange {
            start,
            len: count as u32,
        });
        Ok(arr_id)
    }
}

#[inline]
fn decode_csharp_decimal(flags: u32, hi: u32, lo: u32, mid: u32) -> f64 {
    let mantissa: u128 = (lo as u128) | ((mid as u128) << 32) | ((hi as u128) << 64);
    let mut scale = ((flags >> 16) & 0xFF) as usize;
    let mut mag = mantissa as f64;
    while scale >= POW10_F64.len() {
        mag /= 1e22;
        scale -= 22;
    }
    mag /= POW10_F64[scale];
    if (flags & 0x8000_0000) != 0 {
        -mag
    } else {
        mag
    }
}

#[inline]
fn format_guid_le(b: &[u8; 16]) -> [u8; 36] {
    let mut out = [0u8; 36];
    const IDX: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    const POS: [usize; 16] = [0, 2, 4, 6, 9, 11, 14, 16, 19, 21, 24, 26, 28, 30, 32, 34];
    out[8] = b'-';
    out[13] = b'-';
    out[18] = b'-';
    out[23] = b'-';
    let mut i = 0;
    while i < 16 {
        let byte = b[IDX[i]];
        let p = POS[i];
        out[p] = HEX_LOWER[(byte >> 4) as usize];
        out[p + 1] = HEX_LOWER[(byte & 0x0F) as usize];
        i += 1;
    }
    out
}
