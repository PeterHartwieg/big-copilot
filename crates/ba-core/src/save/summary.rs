use super::arena::{
    ArrayRange, Prop, Save, TAG_BOOL, TAG_F32, TAG_F64, TAG_I32, TAG_I64, TAG_NULL, TAG_OBJ,
    TAG_RAW, TAG_REF, TAG_STR, Value,
};

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

#[derive(Default)]
struct WalkStats {
    objects: u64,
    arrays: u64,
    properties: u64,
    strings: u64,
    ints: u64,
    floats: u64,
    bools: u64,
    nulls: u64,
    ref_links: u64,
    packed_bytes_chunks: u64,
    max_depth: u64,
}

#[inline(always)]
fn fnv_u8(h: u64, b: u8) -> u64 {
    (h ^ (b as u64)).wrapping_mul(FNV_PRIME)
}

#[inline(always)]
fn fnv_u32(mut h: u64, n: u32) -> u64 {
    let w = n as u64;
    h = (h ^ (w & 0xFF)).wrapping_mul(FNV_PRIME);
    h = (h ^ ((w >> 8) & 0xFF)).wrapping_mul(FNV_PRIME);
    h = (h ^ ((w >> 16) & 0xFF)).wrapping_mul(FNV_PRIME);
    (h ^ (w >> 24)).wrapping_mul(FNV_PRIME)
}

#[inline(always)]
fn fnv_u64_le(mut h: u64, w: u64) -> u64 {
    h = (h ^ (w & 0xFF)).wrapping_mul(FNV_PRIME);
    h = (h ^ ((w >> 8) & 0xFF)).wrapping_mul(FNV_PRIME);
    h = (h ^ ((w >> 16) & 0xFF)).wrapping_mul(FNV_PRIME);
    h = (h ^ ((w >> 24) & 0xFF)).wrapping_mul(FNV_PRIME);
    h = (h ^ ((w >> 32) & 0xFF)).wrapping_mul(FNV_PRIME);
    h = (h ^ ((w >> 40) & 0xFF)).wrapping_mul(FNV_PRIME);
    h = (h ^ ((w >> 48) & 0xFF)).wrapping_mul(FNV_PRIME);
    (h ^ (w >> 56)).wrapping_mul(FNV_PRIME)
}

#[inline(always)]
fn fnv_i64(h: u64, n: i64) -> u64 {
    fnv_u64_le(h, n as u64)
}

#[inline(always)]
fn fnv_f64(h: u64, x: f64) -> u64 {
    let bits = if x.is_nan() {
        0x7FF8_0000_0000_0000u64
    } else if x == 0.0 {
        0.0f64.to_bits()
    } else {
        x.to_bits()
    };
    fnv_u64_le(h, bits)
}

#[inline(always)]
fn fnv_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    let (chunks, rem) = bytes.as_chunks::<8>();
    for c in chunks {
        let w = u64::from_le_bytes(*c);
        h = fnv_u64_le(h, w);
    }
    let mut i = 0;
    if rem.len() >= 4 {
        let w = u32::from_le_bytes([rem[0], rem[1], rem[2], rem[3]]);
        h = fnv_u32(h, w);
        i = 4;
    }
    while i < rem.len() {
        h = (h ^ (rem[i] as u64)).wrapping_mul(FNV_PRIME);
        i += 1;
    }
    h
}

#[inline(always)]
fn fnv_str(h: u64, s: &[u8]) -> u64 {
    let h = fnv_u32(h, s.len() as u32);
    fnv_bytes(h, s)
}

fn build_key_ranks(save: &Save) -> Vec<u32> {
    let n = save.num_keys();
    let mut order: Vec<u32> = (0..n as u32).collect();
    order.sort_unstable_by(|&a, &b| save.get_key_bytes(a).cmp(save.get_key_bytes(b)));
    let mut rank = vec![0u32; n];
    for (r, &kid) in order.iter().enumerate() {
        rank[kid as usize] = r as u32;
    }
    rank
}

struct Walker<'a> {
    save: &'a Save,
    key_rank: &'a [u32],
    stats: WalkStats,
}

impl<'a> Walker<'a> {
    fn walk_array(&mut self, mut h: u64, range: ArrayRange, depth: u64) -> u64 {
        self.stats.arrays += 1;
        if depth > self.stats.max_depth {
            self.stats.max_depth = depth;
        }
        h = fnv_u8(h, 0x07);
        h = fnv_u32(h, range.len);
        let start = range.start as usize;
        let end = start + range.len as usize;
        let next_depth = depth + 1;
        let tags = &self.save.elem_tags[start..end];
        let vals = &self.save.elem_vals[start..end];
        for i in 0..tags.len() {
            h = self.walk_value(
                h,
                Value {
                    tag: tags[i],
                    payload: vals[i],
                },
                next_depth,
            );
        }
        h
    }

    #[inline(always)]
    fn walk_value(&mut self, mut h: u64, val: Value, depth: u64) -> u64 {
        match val.tag {
            TAG_I32 => {
                self.stats.ints += 1;
                h = fnv_u8(h, 0x02);
                fnv_i64(h, val.payload as i32 as i64)
            }
            TAG_OBJ => self.walk_object(h, val.payload, depth),
            TAG_F32 => {
                self.stats.floats += 1;
                h = fnv_u8(h, 0x03);
                fnv_f64(h, f32::from_bits(val.payload) as f64)
            }
            TAG_STR => {
                self.stats.strings += 1;
                h = fnv_u8(h, 0x04);
                fnv_str(h, self.save.get_str_bytes(val.payload))
            }
            TAG_BOOL => {
                self.stats.bools += 1;
                h = fnv_u8(h, 0x01);
                fnv_u8(h, if val.payload != 0 { 1 } else { 0 })
            }
            TAG_NULL => {
                self.stats.nulls += 1;
                fnv_u8(h, 0x00)
            }
            TAG_REF => {
                self.stats.ref_links += 1;
                h = fnv_u8(h, 0x05);
                fnv_i64(h, val.payload as i32 as i64)
            }
            TAG_I64 => {
                self.stats.ints += 1;
                h = fnv_u8(h, 0x02);
                fnv_i64(h, self.save.big_ints[val.payload as usize])
            }
            TAG_F64 => {
                self.stats.floats += 1;
                h = fnv_u8(h, 0x03);
                fnv_f64(h, self.save.f64s[val.payload as usize])
            }
            TAG_RAW => {
                self.stats.packed_bytes_chunks += 1;
                h = fnv_u8(h, 0x06);
                let b = self.save.get_raw_bytes(val.payload);
                h = fnv_u32(h, b.len() as u32);
                fnv_bytes(h, b)
            }
            _ => h,
        }
    }

    #[inline(always)]
    fn walk_prop(&mut self, mut h: u64, prop: Prop, next_depth: u64) -> u64 {
        h = fnv_str(h, self.save.get_key_bytes(prop.key_id()));
        self.walk_value(h, prop.value(), next_depth)
    }

    fn walk_object(&mut self, mut h: u64, obj_id: u32, depth: u64) -> u64 {
        self.stats.objects += 1;
        if depth > self.stats.max_depth {
            self.stats.max_depth = depth;
        }
        let save = self.save;
        let obj = save.objects[obj_id as usize];
        h = fnv_u8(h, 0x08);
        if let Some(tid) = save.obj_type_id(obj_id, obj) {
            h = fnv_u8(h, 1);
            h = fnv_str(h, save.get_type_bytes(tid));
        } else {
            h = fnv_u8(h, 0);
        }
        if obj.has_ref_id() {
            h = fnv_u8(h, 1);
            h = fnv_i64(h, obj.ref_id as i64);
        } else {
            h = fnv_u8(h, 0);
        }

        let start = obj.prop_start as usize;
        let len = save.obj_prop_len(obj_id, obj);
        let props = &save.props[start..start + len];
        let next_depth = depth + 1;

        if !save.has_synthetic_key {
            self.stats.properties += len as u64;
            h = fnv_u32(h, len as u32);
            match len {
                0 => {}
                1 => {
                    h = self.walk_prop(h, props[0], next_depth);
                }
                2 => {
                    let (p0, p1) = (props[0], props[1]);
                    if self.key_rank[p0.key_id() as usize] <= self.key_rank[p1.key_id() as usize] {
                        h = self.walk_prop(h, p0, next_depth);
                        h = self.walk_prop(h, p1, next_depth);
                    } else {
                        h = self.walk_prop(h, p1, next_depth);
                        h = self.walk_prop(h, p0, next_depth);
                    }
                }
                3 => {
                    let mut p0 = props[0];
                    let mut p1 = props[1];
                    let mut p2 = props[2];
                    let mut r0 = self.key_rank[p0.key_id() as usize];
                    let mut r1 = self.key_rank[p1.key_id() as usize];
                    let r2 = self.key_rank[p2.key_id() as usize];
                    if r0 > r1 {
                        core::mem::swap(&mut p0, &mut p1);
                        core::mem::swap(&mut r0, &mut r1);
                    }
                    if r1 > r2 {
                        core::mem::swap(&mut p1, &mut p2);
                        if r0 > r2 {
                            core::mem::swap(&mut p0, &mut p1);
                        }
                    }
                    h = self.walk_prop(h, p0, next_depth);
                    h = self.walk_prop(h, p1, next_depth);
                    h = self.walk_prop(h, p2, next_depth);
                }
                4..=16 => {
                    let mut buf = [props[0]; 16];
                    buf[..len].copy_from_slice(props);
                    let kr = self.key_rank;
                    for i in 1..len {
                        let cur = buf[i];
                        let cur_r = kr[cur.key_id() as usize];
                        let mut j = i;
                        while j > 0 && kr[buf[j - 1].key_id() as usize] > cur_r {
                            buf[j] = buf[j - 1];
                            j -= 1;
                        }
                        buf[j] = cur;
                    }
                    for &p in &buf[..len] {
                        h = self.walk_prop(h, p, next_depth);
                    }
                }
                _ => {
                    h = self.walk_many_props(h, props, next_depth);
                }
            }
        } else {
            h = self.walk_props_filtered(h, props, next_depth);
        }

        if let Some(items_range) = save.obj_items_range(obj) {
            h = fnv_u8(h, 1);
            h = self.walk_array(h, items_range, next_depth);
        } else {
            h = fnv_u8(h, 0);
        }

        if let Some(vals_range) = save.obj_vals_range(obj) {
            h = fnv_u8(h, 1);
            h = self.walk_array(h, vals_range, next_depth);
        } else {
            h = fnv_u8(h, 0);
        }

        h
    }

    #[cold]
    fn walk_many_props(&mut self, mut h: u64, props: &[Prop], next_depth: u64) -> u64 {
        let mut sorted: Vec<Prop> = props.to_vec();
        let kr = self.key_rank;
        sorted.sort_unstable_by_key(|p| kr[p.key_id() as usize]);
        for p in sorted {
            h = self.walk_prop(h, p, next_depth);
        }
        h
    }

    #[cold]
    fn walk_props_filtered(&mut self, mut h: u64, props: &[Prop], next_depth: u64) -> u64 {
        let mut filtered: Vec<Prop> = Vec::with_capacity(props.len());
        for &p in props {
            if !self.save.is_synthetic_key(p.key_id()) {
                filtered.push(p);
            }
        }
        let kr = self.key_rank;
        filtered.sort_unstable_by_key(|p| kr[p.key_id() as usize]);
        self.stats.properties += filtered.len() as u64;
        h = fnv_u32(h, filtered.len() as u32);
        for p in filtered {
            h = self.walk_prop(h, p, next_depth);
        }
        h
    }
}

pub fn summarize_to_json(save: &Save) -> String {
    let key_rank = build_key_ranks(save);
    let root_id = save.root;
    let (checksum, stats) = {
        let mut walker = Walker {
            save,
            key_rank: &key_rank,
            stats: WalkStats::default(),
        };
        let h = walker.walk_object(FNV_OFFSET, root_id, 1);
        (h, walker.stats)
    };

    let root_obj = save.objects[root_id as usize];
    let r_start = root_obj.prop_start as usize;
    let r_end = r_start + save.obj_prop_len(root_id, root_obj);

    let mut root_keys: Vec<u32> = Vec::with_capacity(r_end - r_start);
    for &p in &save.props[r_start..r_end] {
        if !save.is_synthetic_key(p.key_id()) {
            root_keys.push(p.key_id());
        }
    }
    root_keys.sort_unstable_by_key(|&kid| key_rank[kid as usize]);

    let get_root = |name: &[u8]| -> Option<Value> {
        let kid = save.find_key_id(name)?;
        save.get_prop(root_id, kid)
    };

    let save_game_name = get_root(b"SaveGameName");
    let day = get_root(b"Day");
    let build = get_root(b"buildNumberAtLastSave");
    let character_id = get_root(b"characterId");
    let money_rounded = get_root(b"Money").and_then(|v| round_python_number(save, v));
    let net_worth_rounded = get_root(b"NetWorth").and_then(|v| round_python_number(save, v));

    let k_rented = save.find_key_id(b"RentedByPlayer");
    let k_address = save.find_key_id(b"Address");
    let k_street_name = save.find_key_id(b"streetName");
    let k_street_num = save.find_key_id(b"streetNumber");

    let mut building_count = 0usize;
    let mut rented_buildings = 0usize;
    let mut addrs: Vec<(String, i64)> = Vec::new();

    if let Some(bregs_val) = get_root(b"BuildingRegistrations") {
        let bregs_obj = save.deref(bregs_val);
        if bregs_obj.tag == TAG_OBJ
            && let Some(range) = save.obj_items_range(save.objects[bregs_obj.payload as usize])
        {
            building_count = range.len as usize;
            let s = range.start as usize;
            let e = s + range.len as usize;
            for i in s..e {
                let elem = save.deref(Value {
                    tag: save.elem_tags[i],
                    payload: save.elem_vals[i],
                });
                if elem.tag != TAG_OBJ {
                    continue;
                }
                let is_rented = k_rented
                    .and_then(|k| save.get_prop(elem.payload, k))
                    .is_some_and(|v| v.tag == TAG_BOOL && v.payload != 0);
                if !is_rented {
                    continue;
                }
                rented_buildings += 1;
                if let (Some(ka), Some(ksn)) = (k_address, k_street_name)
                    && let Some(av) = save.get_prop(elem.payload, ka)
                {
                    let ad = save.deref(av);
                    if ad.tag == TAG_OBJ
                        && let Some(sn_val) = save.get_prop(ad.payload, ksn)
                        && sn_val.tag == TAG_STR
                    {
                        let sn = String::from_utf8_lossy(save.get_str_bytes(sn_val.payload))
                            .into_owned();
                        let snum = k_street_num
                            .and_then(|k| save.get_prop(ad.payload, k))
                            .and_then(|v| save.value_as_i64(v))
                            .unwrap_or(0);
                        addrs.push((sn, snum));
                    }
                }
            }
        }
    }
    addrs.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    addrs.truncate(5);

    let k_day_num = save.find_key_id(b"dayNumber");
    let mut fin_count = 0usize;
    let mut fin_min = i64::MAX;
    let mut fin_max = i64::MIN;
    if let Some(fin_val) = get_root(b"financialSummaries") {
        let fin_obj = save.deref(fin_val);
        if fin_obj.tag == TAG_OBJ
            && let Some(range) = save.obj_items_range(save.objects[fin_obj.payload as usize])
        {
            let s = range.start as usize;
            let e = s + range.len as usize;
            for i in s..e {
                let elem = save.deref(Value {
                    tag: save.elem_tags[i],
                    payload: save.elem_vals[i],
                });
                if elem.tag != TAG_OBJ {
                    continue;
                }
                if let Some(d) = k_day_num
                    .and_then(|k| save.get_prop(elem.payload, k))
                    .and_then(|v| save.value_as_i64(v))
                {
                    fin_count += 1;
                    if d < fin_min {
                        fin_min = d;
                    }
                    if d > fin_max {
                        fin_max = d;
                    }
                }
            }
        }
    }

    let mut out = String::with_capacity(4096);
    out.push('{');
    out.push_str("\"build\":");
    push_json_opt_value(&mut out, save, build);
    out.push_str(",\"characterId\":");
    push_json_opt_value(&mut out, save, character_id);
    out.push_str(",\"checksum\":\"");
    push_hex_u64(&mut out, checksum);
    out.push('"');
    out.push_str(",\"day\":");
    push_json_opt_value(&mut out, save, day);
    out.push_str(",\"decompressedBytes\":");
    push_u64(&mut out, save.decompressed_bytes as u64);

    out.push_str(",\"derefCheck\":{");
    out.push_str("\"buildingAddressesSample\":[");
    for (idx, (sn, num)) in addrs.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('[');
        push_json_str(&mut out, sn);
        out.push(',');
        push_i64(&mut out, *num);
        out.push(']');
    }
    out.push_str("],\"buildingCount\":");
    push_u64(&mut out, building_count as u64);
    out.push_str(",\"financialDayRange\":");
    if fin_count > 0 {
        out.push('[');
        push_i64(&mut out, fin_min);
        out.push(',');
        push_i64(&mut out, fin_max);
        out.push(']');
    } else {
        out.push_str("null");
    }
    out.push_str(",\"financialSummaryCount\":");
    push_u64(&mut out, fin_count as u64);
    out.push_str(",\"rentedBuildings\":");
    push_u64(&mut out, rented_buildings as u64);
    out.push_str(",\"rootKeys\":[");
    for (idx, &kid) in root_keys.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let s = std::str::from_utf8(save.get_key_bytes(kid)).unwrap_or("");
        push_json_str(&mut out, s);
    }
    out.push_str("]}");

    out.push_str(",\"externalRefs\":");
    push_u64(&mut out, save.external_refs as u64);
    out.push_str(",\"moneyRounded\":");
    match money_rounded {
        Some(v) => push_i64(&mut out, v),
        None => out.push_str("null"),
    }
    out.push_str(",\"netWorthRounded\":");
    match net_worth_rounded {
        Some(v) => push_i64(&mut out, v),
        None => out.push_str("null"),
    }
    out.push_str(",\"refCount\":");
    push_u64(&mut out, save.refs.len() as u64);
    out.push_str(",\"saveGameName\":");
    push_json_opt_value(&mut out, save, save_game_name);

    out.push_str(",\"stats\":{");
    out.push_str("\"arrays\":");
    push_u64(&mut out, stats.arrays);
    out.push_str(",\"bools\":");
    push_u64(&mut out, stats.bools);
    out.push_str(",\"floats\":");
    push_u64(&mut out, stats.floats);
    out.push_str(",\"ints\":");
    push_u64(&mut out, stats.ints);
    out.push_str(",\"maxDepth\":");
    push_u64(&mut out, stats.max_depth);
    out.push_str(",\"nulls\":");
    push_u64(&mut out, stats.nulls);
    out.push_str(",\"objects\":");
    push_u64(&mut out, stats.objects);
    out.push_str(",\"packedBytesChunks\":");
    push_u64(&mut out, stats.packed_bytes_chunks);
    out.push_str(",\"properties\":");
    push_u64(&mut out, stats.properties);
    out.push_str(",\"refLinks\":");
    push_u64(&mut out, stats.ref_links);
    out.push_str(",\"strings\":");
    push_u64(&mut out, stats.strings);
    out.push('}');

    out.push_str(",\"typeSlotCount\":");
    push_u64(&mut out, save.type_slot_count as u64);
    out.push('}');
    out
}

#[inline]
fn round_python_number(save: &Save, v: Value) -> Option<i64> {
    let x = save.value_as_f64(v)?;
    if !x.is_finite() {
        return None;
    }
    Some(x.round_ties_even() as i64)
}

fn push_json_opt_value(out: &mut String, save: &Save, val: Option<Value>) {
    let Some(v) = val else {
        out.push_str("null");
        return;
    };
    match v.tag {
        TAG_NULL => out.push_str("null"),
        TAG_BOOL => out.push_str(if v.payload != 0 { "true" } else { "false" }),
        TAG_I32 => push_i64(out, v.payload as i32 as i64),
        TAG_I64 => push_i64(out, save.big_ints[v.payload as usize]),
        TAG_F32 => push_i64(
            out,
            (f32::from_bits(v.payload) as f64).round_ties_even() as i64,
        ),
        TAG_F64 => push_i64(out, save.f64s[v.payload as usize].round_ties_even() as i64),
        TAG_STR => {
            let s = std::str::from_utf8(save.get_str_bytes(v.payload)).unwrap_or("");
            push_json_str(out, s);
        }
        _ => out.push_str("null"),
    }
}

fn push_json_str(out: &mut String, s: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let code = c as u32;
                let esc = [
                    b'\\',
                    b'u',
                    b'0',
                    b'0',
                    HEX[((code >> 4) & 0xF) as usize],
                    HEX[(code & 0xF) as usize],
                ];
                if let Ok(t) = std::str::from_utf8(&esc) {
                    out.push_str(t);
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_u64(out: &mut String, mut n: u64) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = 20;
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    if let Ok(s) = std::str::from_utf8(&buf[i..]) {
        out.push_str(s);
    }
}

fn push_i64(out: &mut String, n: i64) {
    if n < 0 {
        out.push('-');
        push_u64(out, n.unsigned_abs());
    } else {
        push_u64(out, n as u64);
    }
}

fn push_hex_u64(out: &mut String, v: u64) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut buf = [0u8; 16];
    let mut x = v;
    for i in (0..16).rev() {
        buf[i] = HEX[(x & 0xF) as usize];
        x >>= 4;
    }
    if let Ok(s) = std::str::from_utf8(&buf) {
        out.push_str(s);
    }
}
