//! DASR-Table v0.5 Core:
//! - Arrow-compatible `FlatStr` (zero per-row String heap allocations)
//! - Branchless `u64` Fast BitPack (exact two's-complement arithmetic)
//! - 4-Way ILP 12-bit FlatRans with L1-resident packed LUT
//! - Predictive Scientific Float64 (`f64-pred2` / `sort-d2`) & `StrPrefixRans`

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
pub struct FxHasher(u64);

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.0 = h;
    }
    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.0 = (self.0.rotate_left(5) ^ (i as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.0 = (self.0.rotate_left(5) ^ (i as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

pub type FxBuild = BuildHasherDefault<FxHasher>;
pub type FxHashMap<K, V> = HashMap<K, V, FxBuild>;

/// Apache Arrow-compatible flat UTF-8 string column (`offsets.len() == num_rows + 1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatStr {
    pub offsets: Vec<i32>,
    pub bytes: Vec<u8>,
}

impl Default for FlatStr {
    fn default() -> Self {
        Self::new()
    }
}

impl FlatStr {
    pub fn new() -> Self {
        Self { offsets: vec![0], bytes: Vec::new() }
    }

    pub fn with_capacity(rows: usize, byte_cap: usize) -> Self {
        let mut offsets = Vec::with_capacity(rows + 1);
        offsets.push(0);
        Self { offsets, bytes: Vec::with_capacity(byte_cap) }
    }

    pub fn from_raw(offsets: Vec<i32>, bytes: Vec<u8>) -> Result<Self, String> {
        if offsets.is_empty() || offsets[0] != 0 {
            return Err("invalid FlatStr offsets".into());
        }
        let end = *offsets.last().unwrap() as usize;
        if end != bytes.len() {
            return Err("FlatStr final offset != bytes.len()".into());
        }
        std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
        Ok(Self { offsets, bytes })
    }

    pub fn from_strs(vals: &[&str]) -> Self {
        let total: usize = vals.iter().map(|s| s.len()).sum();
        let mut out = Self::with_capacity(vals.len(), total);
        for s in vals {
            out.push_str(s);
        }
        out
    }

    pub fn from_strings(vals: &[String]) -> Self {
        let total: usize = vals.iter().map(String::len).sum();
        let mut out = Self::with_capacity(vals.len(), total);
        for s in vals {
            out.push_str(s);
        }
        out
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn push_str(&mut self, s: &str) {
        self.bytes.extend_from_slice(s.as_bytes());
        self.offsets.push(self.bytes.len() as i32);
    }

    #[inline]
    pub fn push_empty(&mut self) {
        self.offsets.push(self.bytes.len() as i32);
    }

    #[inline]
    pub fn get_bytes(&self, idx: usize) -> &[u8] {
        let s = self.offsets[idx] as usize;
        let e = self.offsets[idx + 1] as usize;
        &self.bytes[s..e]
    }

    #[inline]
    pub fn get(&self, idx: usize) -> &str {
        std::str::from_utf8(self.get_bytes(idx)).unwrap()
    }

    pub fn slice_rows(&self, start: usize, end: usize) -> Self {
        if start >= end {
            return Self::new();
        }
        let b0 = self.offsets[start];
        let b1 = self.offsets[end];
        let mut offsets = Vec::with_capacity(end - start + 1);
        for &o in &self.offsets[start..=end] {
            offsets.push(o - b0);
        }
        let bytes = self.bytes[b0 as usize..b1 as usize].to_vec();
        Self { offsets, bytes }
    }

    pub fn permute_rows(&self, order: &[usize]) -> Self {
        let mut total = 0usize;
        for &i in order {
            total += (self.offsets[i + 1] - self.offsets[i]) as usize;
        }
        let mut out = Self::with_capacity(order.len(), total);
        for &i in order {
            out.bytes.extend_from_slice(self.get_bytes(i));
            out.offsets.push(out.bytes.len() as i32);
        }
        out
    }

    pub fn extend_from(&mut self, other: &FlatStr) {
        let base = self.bytes.len() as i32;
        self.bytes.extend_from_slice(&other.bytes);
        self.offsets.reserve(other.len());
        for &o in other.offsets.iter().skip(1) {
            self.offsets.push(base + o);
        }
    }

    pub fn clear_null_slots(&mut self, nulls: &[bool]) {
        let needs_rebuild = nulls.iter().enumerate().any(|(i, &is_n)| is_n && self.offsets[i] != self.offsets[i + 1]);
        if !needs_rebuild {
            return;
        }
        let mut clean = Self::with_capacity(self.len(), self.bytes.len());
        for (i, &is_n) in nulls.iter().enumerate() {
            if is_n {
                clean.push_empty();
            } else {
                clean.bytes.extend_from_slice(self.get_bytes(i));
                clean.offsets.push(clean.bytes.len() as i32);
            }
        }
        *self = clean;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnData {
    Int64(Vec<i64>),
    Str(FlatStr),
    Float64(Vec<u64>),
}

impl ColumnData {
    pub fn len(&self) -> usize {
        match self {
            Self::Int64(v) => v.len(),
            Self::Str(v) => v.len(),
            Self::Float64(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn type_tag(&self) -> u8 {
        match self {
            Self::Int64(_) => 0,
            Self::Str(_) => 1,
            Self::Float64(_) => 2,
        }
    }
}

/// Logical Apache Arrow type preserved losslessly in the DSRT v8 schema header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum LogicalType {
    #[default]
    Default = 0,
    Bool = 1,
    Int8 = 2,
    Int16 = 3,
    Int32 = 4,
    UInt8 = 5,
    UInt16 = 6,
    UInt32 = 7,
    Float32 = 8,
    Date32 = 9,
    Date64 = 10,
    TimestampSec = 11,
    TimestampMs = 12,
    TimestampUs = 13,
    TimestampNs = 14,
    LargeStr = 15,
}

impl LogicalType {
    pub fn from_u8(v: u8) -> Result<Self, String> {
        match v {
            0 => Ok(Self::Default),
            1 => Ok(Self::Bool),
            2 => Ok(Self::Int8),
            3 => Ok(Self::Int16),
            4 => Ok(Self::Int32),
            5 => Ok(Self::UInt8),
            6 => Ok(Self::UInt16),
            7 => Ok(Self::UInt32),
            8 => Ok(Self::Float32),
            9 => Ok(Self::Date32),
            10 => Ok(Self::Date64),
            11 => Ok(Self::TimestampSec),
            12 => Ok(Self::TimestampMs),
            13 => Ok(Self::TimestampUs),
            14 => Ok(Self::TimestampNs),
            15 => Ok(Self::LargeStr),
            _ => Err(format!("unknown logical type tag: {v}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub data: ColumnData,
    pub nulls: Option<Vec<bool>>,
    pub logical_type: LogicalType,
    pub tz: String,
}

impl Column {
    pub fn new(name: String, mut data: ColumnData, nulls: Option<Vec<bool>>) -> Self {
        let norm_nulls = match nulls {
            Some(v) if v.iter().any(|&b| b) => Some(v),
            _ => None,
        };
        if let Some(nm) = &norm_nulls {
            match &mut data {
                ColumnData::Int64(v) => {
                    for (x, &is_n) in v.iter_mut().zip(nm) { if is_n { *x = 0; } }
                }
                ColumnData::Float64(v) => {
                    for (x, &is_n) in v.iter_mut().zip(nm) { if is_n { *x = 0; } }
                }
                ColumnData::Str(fs) => fs.clear_null_slots(nm),
            }
        }
        Self { name, data, nulls: norm_nulls, logical_type: LogicalType::Default, tz: String::new() }
    }

    pub fn with_logical(mut self, logical_type: LogicalType, tz: String) -> Self {
        self.logical_type = logical_type;
        self.tz = tz;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<Column>,
    pub num_rows: usize,
}

impl Table {
    pub fn new(columns: Vec<Column>) -> Result<Self, String> {
        let num_rows = columns.first().map(|c| c.data.len()).unwrap_or(0);
        for c in &columns {
            if c.data.len() != num_rows {
                return Err(format!("column '{}' length mismatch: {} vs {}", c.name, c.data.len(), num_rows));
            }
            if let Some(nm) = &c.nulls {
                if nm.len() != num_rows {
                    return Err(format!("column '{}' null mask length mismatch", c.name));
                }
            }
        }
        Ok(Self { columns, num_rows })
    }

    pub fn slice_rows(&self, start: usize, end: usize) -> Self {
        let cols = self.columns.iter().map(|c| {
            let data = match &c.data {
                ColumnData::Int64(v) => ColumnData::Int64(v[start..end].to_vec()),
                ColumnData::Str(v) => ColumnData::Str(v.slice_rows(start, end)),
                ColumnData::Float64(v) => ColumnData::Float64(v[start..end].to_vec()),
            };
            let nulls = c.nulls.as_ref().map(|nm| nm[start..end].to_vec());
            Column::new(c.name.clone(), data, nulls).with_logical(c.logical_type, c.tz.clone())
        }).collect();
        Self { columns: cols, num_rows: end - start }
    }

    pub fn permute_rows(&self, order: &[usize]) -> Self {
        let cols = self.columns.iter().map(|c| {
            let data = match &c.data {
                ColumnData::Int64(v) => ColumnData::Int64(order.iter().map(|&i| v[i]).collect()),
                ColumnData::Str(v) => ColumnData::Str(v.permute_rows(order)),
                ColumnData::Float64(v) => ColumnData::Float64(order.iter().map(|&i| v[i]).collect()),
            };
            let nulls = c.nulls.as_ref().map(|nm| order.iter().map(|&i| nm[i]).collect());
            Column::new(c.name.clone(), data, nulls).with_logical(c.logical_type, c.tz.clone())
        }).collect();
        Self { columns: cols, num_rows: order.len() }
    }
}

pub const POW10_F64: [f64; 7] = [1.0, 10.0, 100.0, 1_000.0, 10_000.0, 100_000.0, 1_000_000.0];

pub fn try_lift_float_decimal(bits: &[u64], nulls: Option<&[bool]>) -> Option<(u8, Vec<i64>)> {
    let n = bits.len();
    if n == 0 { return Some((0, Vec::new())); }
    let sample = n.min(64);
    for (s_idx, &scale) in POW10_F64.iter().enumerate() {
        let mut ok_sample = true;
        for i in 0..sample {
            if nulls.is_some_and(|nm| nm[i]) { continue; }
            let f = f64::from_bits(bits[i]);
            if !f.is_finite() || f.abs() > 4.0e15 / scale { ok_sample = false; break; }
            let k = (f * scale).round() as i64;
            if ((k as f64) / scale).to_bits() != bits[i] { ok_sample = false; break; }
        }
        if !ok_sample { continue; }
        let mut out = Vec::with_capacity(n);
        let mut ok_all = true;
        let mut prev_k = 0i64;
        for (i, &b) in bits.iter().enumerate() {
            if nulls.is_some_and(|nm| nm[i]) { out.push(prev_k); continue; }
            let f = f64::from_bits(b);
            if !f.is_finite() || f.abs() > 4.0e15 / scale { ok_all = false; break; }
            let k = (f * scale).round() as i64;
            if ((k as f64) / scale).to_bits() != b { ok_all = false; break; }
            prev_k = k;
            out.push(k);
        }
        if ok_all { return Some((s_idx as u8, out)); }
    }
    None
}

#[inline]
pub fn unlift_float_decimal(vals: &[i64], scale_idx: u8, nulls: Option<&[bool]>) -> Vec<u64> {
    let scale = POW10_F64[usize::from(scale_idx)];
    if scale_idx == 0 {
        return if let Some(nm) = nulls {
            vals.iter().zip(nm).map(|(&k, &is_n)| if is_n { 0u64 } else { (k as f64).to_bits() }).collect()
        } else {
            vals.iter().map(|&k| (k as f64).to_bits()).collect()
        };
    }
    if let Some(nm) = nulls {
        vals.iter().zip(nm).map(|(&k, &is_n)| if is_n { 0u64 } else { ((k as f64) / scale).to_bits() }).collect()
    } else {
        vals.iter().map(|&k| ((k as f64) / scale).to_bits()).collect()
    }
}

#[inline]
pub fn f64_bits_to_sortable(b: u64) -> i64 {
    if (b >> 63) == 0 { b as i64 } else { !((b & 0x7FFF_FFFF_FFFF_FFFF) as i64) }
}

#[inline]
pub fn sortable_to_f64_bits(v: i64) -> u64 {
    if v >= 0 { v as u64 } else { ((!v) as u64) | 0x8000_0000_0000_0000 }
}

#[inline]
pub fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

#[inline]
pub fn zigzag_encode(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

#[inline]
pub fn zigzag_decode(v: u64) -> i64 {
    ((v >> 1) as i64) ^ (-((v & 1) as i64))
}

#[inline]
pub fn write_uvarint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(((v as u8) & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

#[inline]
pub fn read_uvarint(inp: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut res = 0u64;
    let mut shift = 0u32;
    loop {
        if *pos >= inp.len() { return Err("unexpected EOF in uvarint".into()); }
        let b = inp[*pos];
        *pos += 1;
        res |= u64::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 { return Ok(res); }
        shift += 7;
        if shift >= 64 { return Err("uvarint overflow".into()); }
    }
}

#[inline]
pub fn write_svarint(out: &mut Vec<u8>, v: i64) {
    write_uvarint(out, zigzag_encode(v));
}

#[inline]
pub fn read_svarint(inp: &[u8], pos: &mut usize) -> Result<i64, String> {
    Ok(zigzag_decode(read_uvarint(inp, pos)?))
}

// ============================================================================
// Fast Branchless BitPack (exact u64 two's-complement math, zero u128 for bw<=57)
// ============================================================================
pub fn encode_bitpack_i64(values: &[i64], out: &mut Vec<u8>) {
    if values.is_empty() { return; }
    let mut min_v = values[0];
    let mut max_v = values[0];
    for &v in &values[1..] {
        if v < min_v { min_v = v; }
        if v > max_v { max_v = v; }
    }
    let span = (max_v as u64).wrapping_sub(min_v as u64);
    let bits: u8 = if span == 0 { 0 } else { (64 - span.leading_zeros()) as u8 };
    write_svarint(out, min_v);
    out.push(bits);
    if bits == 0 { return; }
    let min_u = min_v as u64;
    if bits == 64 {
        out.reserve(values.len() * 8);
        for &v in values {
            out.extend_from_slice(&(v as u64).wrapping_sub(min_u).to_le_bytes());
        }
        return;
    }
    let total_bytes = (values.len() * usize::from(bits)).div_ceil(8);
    out.reserve(total_bytes);
    let bw = u32::from(bits);
    if bits <= 56 {
        let mut acc: u64 = 0;
        let mut acc_bits: u32 = 0;
        for &v in values {
            let off = (v as u64).wrapping_sub(min_u);
            acc |= off << acc_bits;
            acc_bits += bw;
            while acc_bits >= 8 {
                out.push((acc & 0xFF) as u8);
                acc >>= 8;
                acc_bits -= 8;
            }
        }
        if acc_bits > 0 { out.push((acc & 0xFF) as u8); }
    } else {
        let mut acc: u128 = 0;
        let mut acc_bits: u32 = 0;
        for &v in values {
            let off = u128::from((v as u64).wrapping_sub(min_u));
            acc |= off << acc_bits;
            acc_bits += bw;
            while acc_bits >= 8 {
                out.push((acc & 0xFF) as u8);
                acc >>= 8;
                acc_bits -= 8;
            }
        }
        if acc_bits > 0 { out.push((acc & 0xFF) as u8); }
    }
}

pub fn decode_bitpack_i64(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<i64>, String> {
    if count == 0 { return Ok(Vec::new()); }
    let min_v = read_svarint(inp, pos)?;
    if *pos >= inp.len() { return Err("unexpected EOF in bitpack width".into()); }
    let bits = inp[*pos];
    *pos += 1;
    if bits == 0 { return Ok(vec![min_v; count]); }
    if bits > 64 { return Err(format!("invalid bitpack width: {bits}")); }
    let min_u = min_v as u64;
    if bits == 64 {
        let total = count * 8;
        if *pos + total > inp.len() { return Err("unexpected EOF in 64-bit bitpack".into()); }
        let slice = &inp[*pos..*pos + total];
        *pos += total;
        let mut res = Vec::with_capacity(count);
        for chunk in slice.as_chunks::<8>().0 {
            let off = u64::from_le_bytes(*chunk);
            res.push(min_u.wrapping_add(off) as i64);
        }
        return Ok(res);
    }
    let total_bytes = (count * usize::from(bits)).div_ceil(8);
    if *pos + total_bytes > inp.len() { return Err("unexpected EOF in bitpack stream".into()); }
    let slice = &inp[*pos..*pos + total_bytes];
    *pos += total_bytes;
    let mut res = Vec::with_capacity(count);
    let bw = usize::from(bits);

    if bits <= 57 {
        let mask = (1u64 << bits) - 1;
        let mut bit_pos = 0usize;
        let mut i = 0usize;
        while i < count {
            let byte_off = bit_pos >> 3;
            if byte_off + 8 > total_bytes { break; }
            let word = u64::from_le_bytes(slice[byte_off..byte_off + 8].try_into().unwrap());
            let off = (word >> (bit_pos & 7)) & mask;
            res.push(min_u.wrapping_add(off) as i64);
            bit_pos += bw;
            i += 1;
        }
        while i < count {
            let byte_off = bit_pos >> 3;
            let mut tmp = [0u8; 8];
            let rem = total_bytes - byte_off;
            tmp[..rem].copy_from_slice(&slice[byte_off..]);
            let word = u64::from_le_bytes(tmp);
            let off = (word >> (bit_pos & 7)) & mask;
            res.push(min_u.wrapping_add(off) as i64);
            bit_pos += bw;
            i += 1;
        }
        return Ok(res);
    }

    let bw32 = u32::from(bits);
    let mask = (1u128 << bw32) - 1;
    let mut acc: u128 = 0;
    let mut acc_bits: u32 = 0;
    let mut byte_idx = 0usize;
    for _ in 0..count {
        while acc_bits < bw32 {
            acc |= u128::from(slice[byte_idx]) << acc_bits;
            byte_idx += 1;
            acc_bits += 8;
        }
        let off = (acc & mask) as u64;
        acc >>= bw32;
        acc_bits -= bw32;
        res.push(min_u.wrapping_add(off) as i64);
    }
    Ok(res)
}

pub fn encode_bitpack_u32(values: &[u32], out: &mut Vec<u8>) {
    if values.is_empty() { return; }
    let max_v = values.iter().copied().max().unwrap_or(0);
    let bits: u8 = if max_v == 0 { 0 } else { (32 - max_v.leading_zeros()) as u8 };
    out.push(bits);
    if bits == 0 { return; }
    let total_bytes = (values.len() * usize::from(bits)).div_ceil(8);
    out.reserve(total_bytes);
    let bw = u32::from(bits);
    let mut acc: u64 = 0;
    let mut acc_bits: u32 = 0;
    for &v in values {
        acc |= u64::from(v) << acc_bits;
        acc_bits += bw;
        while acc_bits >= 8 {
            out.push((acc & 0xFF) as u8);
            acc >>= 8;
            acc_bits -= 8;
        }
    }
    if acc_bits > 0 { out.push((acc & 0xFF) as u8); }
}

pub fn decode_bitpack_u32(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<u32>, String> {
    if count == 0 { return Ok(Vec::new()); }
    if *pos >= inp.len() { return Err("unexpected EOF in u32 bitpack".into()); }
    let bits = inp[*pos];
    *pos += 1;
    if bits == 0 { return Ok(vec![0u32; count]); }
    if bits > 32 { return Err(format!("invalid u32 bitpack width: {bits}")); }
    let total_bytes = (count * usize::from(bits)).div_ceil(8);
    if *pos + total_bytes > inp.len() { return Err("unexpected EOF in u32 bitpack stream".into()); }
    let slice = &inp[*pos..*pos + total_bytes];
    *pos += total_bytes;

    let bw = usize::from(bits);
    let mask = if bits == 32 { u64::from(u32::MAX) } else { (1u64 << bits) - 1 };
    let mut res = Vec::with_capacity(count);
    let mut bit_pos = 0usize;
    let mut i = 0usize;
    while i < count {
        let byte_off = bit_pos >> 3;
        if byte_off + 8 > total_bytes { break; }
        let word = u64::from_le_bytes(slice[byte_off..byte_off + 8].try_into().unwrap());
        res.push(((word >> (bit_pos & 7)) & mask) as u32);
        bit_pos += bw;
        i += 1;
    }
    while i < count {
        let byte_off = bit_pos >> 3;
        let mut tmp = [0u8; 8];
        let rem = total_bytes - byte_off;
        tmp[..rem].copy_from_slice(&slice[byte_off..]);
        let word = u64::from_le_bytes(tmp);
        res.push(((word >> (bit_pos & 7)) & mask) as u32);
        bit_pos += bw;
        i += 1;
    }
    Ok(res)
}

// ============================================================================
// Exact Zero-Float 4-Way ILP 12-bit FlatRans (Alphabet <= 256)
// ============================================================================
const RANS_SCALE_BITS: u32 = 12;
const RANS_M: u32 = 1 << RANS_SCALE_BITS;
const RANS_L: u32 = 1 << 16;

#[derive(Clone, Copy)]
struct RansLutEntry {
    freq: u16,
    bias: u16,
    sym: u8,
}

pub fn encode_rans_syms(syms: &[u8], alphabet_len: usize, out: &mut Vec<u8>) -> Result<(), String> {
    if !(2..=256).contains(&alphabet_len) || syms.is_empty() {
        return Err("invalid rANS alphabet or empty input".into());
    }
    let mut counts = vec![0u64; alphabet_len];
    for &s in syms { counts[usize::from(s)] += 1; }
    let n = syms.len() as u128;
    let mut freqs = vec![0u32; alphabet_len];
    let mut sum: u32 = 0;
    for i in 0..alphabet_len {
        if counts[i] > 0 {
            let f = ((u128::from(counts[i]) * u128::from(RANS_M) + n / 2) / n).max(1) as u32;
            freqs[i] = f;
            sum += f;
        }
    }
    while sum < RANS_M {
        let best = (0..alphabet_len).max_by_key(|&i| (counts[i], usize::MAX - i)).unwrap();
        freqs[best] += RANS_M - sum;
        sum = RANS_M;
    }
    while sum > RANS_M {
        let best = (0..alphabet_len)
            .filter(|&i| freqs[i] > 1)
            .max_by_key(|&i| (freqs[i], usize::MAX - i))
            .ok_or("cannot normalize rANS freqs")?;
        freqs[best] -= 1;
        sum -= 1;
    }
    let mut starts = vec![0u32; alphabet_len];
    let mut cum = 0u32;
    for i in 0..alphabet_len {
        starts[i] = cum;
        cum += freqs[i];
    }

    // 4-way interleaved encoding in reverse index order -> exact FIFO pops in forward 4-way decode!
    let mut states = [RANS_L; 4];
    let mut words: Vec<u16> = Vec::with_capacity(syms.len() / 2);
    for (i, &s) in syms.iter().enumerate().rev() {
        let lane = i & 3;
        let f = freqs[usize::from(s)];
        let st = starts[usize::from(s)];
        let x_max = ((u64::from(RANS_L) >> RANS_SCALE_BITS) << 16) * u64::from(f);
        let mut cur = states[lane];
        while u64::from(cur) >= x_max {
            words.push((cur & 0xFFFF) as u16);
            cur >>= 16;
        }
        states[lane] = ((cur / f) << RANS_SCALE_BITS) + (cur % f) + st;
    }

    write_uvarint(out, alphabet_len as u64);
    for &f in &freqs { write_uvarint(out, u64::from(f)); }
    for st in states { out.extend_from_slice(&st.to_le_bytes()); }
    write_uvarint(out, words.len() as u64);
    out.reserve(words.len() * 2);
    for &w in words.iter().rev() { out.extend_from_slice(&w.to_le_bytes()); }
    Ok(())
}

pub fn decode_rans_syms(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<u8>, String> {
    let k = read_uvarint(inp, pos)? as usize;
    if !(2..=256).contains(&k) { return Err(format!("invalid rANS alphabet len: {k}")); }
    let mut lut = [RansLutEntry { freq: 0, bias: 0, sym: 0 }; RANS_M as usize];
    let mut cum = 0u32;
    for i in 0..k {
        let f = read_uvarint(inp, pos)? as u32;
        if cum + f > RANS_M { return Err("rANS frequency sum overflow".into()); }
        let sym = i as u8;
        let f16 = f as u16;
        for b in 0..f {
            lut[(cum + b) as usize] = RansLutEntry { freq: f16, bias: b as u16, sym };
        }
        cum += f;
    }
    if cum != RANS_M { return Err(format!("rANS frequency sum != {RANS_M}: {cum}")); }
    if *pos + 16 > inp.len() { return Err("unexpected EOF in 4-way rANS states".into()); }
    let mut s0 = u32::from_le_bytes(inp[*pos..*pos + 4].try_into().unwrap());
    let mut s1 = u32::from_le_bytes(inp[*pos + 4..*pos + 8].try_into().unwrap());
    let mut s2 = u32::from_le_bytes(inp[*pos + 8..*pos + 12].try_into().unwrap());
    let mut s3 = u32::from_le_bytes(inp[*pos + 12..*pos + 16].try_into().unwrap());
    *pos += 16;

    let nwords = read_uvarint(inp, pos)? as usize;
    if *pos + nwords * 2 > inp.len() { return Err("unexpected EOF in rANS words".into()); }
    let wslice = &inp[*pos..*pos + nwords * 2];
    *pos += nwords * 2;
    let mut wpos = 0usize;
    let wend = nwords * 2;

    let mut out = vec![0u8; count];
    let mask = (RANS_M - 1) as usize;
    let quads = count / 4;

    for q in 0..quads {
        let e0 = lut[(s0 as usize) & mask];
        let e1 = lut[(s1 as usize) & mask];
        let e2 = lut[(s2 as usize) & mask];
        let e3 = lut[(s3 as usize) & mask];

        let base = q * 4;
        out[base] = e0.sym;
        out[base + 1] = e1.sym;
        out[base + 2] = e2.sym;
        out[base + 3] = e3.sym;

        s0 = u32::from(e0.freq) * (s0 >> RANS_SCALE_BITS) + u32::from(e0.bias);
        s1 = u32::from(e1.freq) * (s1 >> RANS_SCALE_BITS) + u32::from(e1.bias);
        s2 = u32::from(e2.freq) * (s2 >> RANS_SCALE_BITS) + u32::from(e2.bias);
        s3 = u32::from(e3.freq) * (s3 >> RANS_SCALE_BITS) + u32::from(e3.bias);

        if s0 < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            s0 = (s0 << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
        if s1 < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            s1 = (s1 << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
        if s2 < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            s2 = (s2 << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
        if s3 < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            s3 = (s3 << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
    }

    let mut rem_states = [s0, s1, s2, s3];
    for (lane, slot_out) in out.iter_mut().skip(quads * 4).enumerate() {
        let st = &mut rem_states[lane];
        let e = lut[(*st as usize) & mask];
        *slot_out = e.sym;
        *st = u32::from(e.freq) * (*st >> RANS_SCALE_BITS) + u32::from(e.bias);
        if *st < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            *st = (*st << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
    }
    Ok(out)
}

#[derive(Clone, Copy)]
struct RansLutEntryU16 {
    freq: u16,
    bias: u16,
    sym: u16,
}

/// Exact Zero-Float 4-Way ILP 12-bit FlatRans over up to 2048 symbols (`u16`).
pub fn encode_rans_syms_u16(syms: &[u16], alphabet_len: usize, out: &mut Vec<u8>) -> Result<(), String> {
    if !(2..=2048).contains(&alphabet_len) || syms.is_empty() {
        return Err("invalid u16 rANS alphabet or empty input".into());
    }
    let mut counts = vec![0u64; alphabet_len];
    for &s in syms { counts[usize::from(s)] += 1; }
    let n = syms.len() as u128;
    let mut freqs = vec![0u32; alphabet_len];
    let mut sum: u32 = 0;
    for (f, &c) in freqs.iter_mut().zip(&counts) {
        if c > 0 {
            let fv = ((u128::from(c) * u128::from(RANS_M) + n / 2) / n).max(1) as u32;
            *f = fv;
            sum += fv;
        }
    }
    while sum < RANS_M {
        let best = (0..alphabet_len).max_by_key(|&i| (counts[i], usize::MAX - i)).unwrap();
        freqs[best] += RANS_M - sum;
        sum = RANS_M;
    }
    while sum > RANS_M {
        let best = (0..alphabet_len)
            .filter(|&i| freqs[i] > 1)
            .max_by_key(|&i| (freqs[i], usize::MAX - i))
            .ok_or("cannot normalize u16 rANS freqs")?;
        freqs[best] -= 1;
        sum -= 1;
    }
    let mut starts = vec![0u32; alphabet_len];
    let mut cum = 0u32;
    for (st, &f) in starts.iter_mut().zip(&freqs) {
        *st = cum;
        cum += f;
    }

    let mut states = [RANS_L; 4];
    let mut words: Vec<u16> = Vec::with_capacity(syms.len() / 2);
    for (i, &s) in syms.iter().enumerate().rev() {
        let lane = i & 3;
        let idx = usize::from(s);
        let f = freqs[idx];
        let st = starts[idx];
        let x_max = ((u64::from(RANS_L) >> RANS_SCALE_BITS) << 16) * u64::from(f);
        let mut cur = states[lane];
        while u64::from(cur) >= x_max {
            words.push((cur & 0xFFFF) as u16);
            cur >>= 16;
        }
        states[lane] = ((cur / f) << RANS_SCALE_BITS) + (cur % f) + st;
    }

    write_uvarint(out, alphabet_len as u64);
    for &f in &freqs { write_uvarint(out, u64::from(f)); }
    for st in states { out.extend_from_slice(&st.to_le_bytes()); }
    write_uvarint(out, words.len() as u64);
    out.reserve(words.len() * 2);
    for &w in words.iter().rev() { out.extend_from_slice(&w.to_le_bytes()); }
    Ok(())
}

/// Fused 4-way ILP rANS decoder writing directly into `Vec<i64>` via `table` (zero intermediate buffer).
fn decode_rans_i64_table(inp: &[u8], pos: &mut usize, count: usize, table: &[i64], max_k: usize) -> Result<Vec<i64>, String> {
    let k = read_uvarint(inp, pos)? as usize;
    if !(2..=max_k).contains(&k) || k > table.len() {
        return Err(format!("invalid rANS table alphabet len: {k}"));
    }
    let mut lut = [RansLutEntryU16 { freq: 0, bias: 0, sym: 0 }; RANS_M as usize];
    let mut cum = 0u32;
    for i in 0..k {
        let f = read_uvarint(inp, pos)? as u32;
        if cum + f > RANS_M { return Err("rANS frequency sum overflow".into()); }
        let sym = i as u16;
        let f16 = f as u16;
        for b in 0..f {
            lut[(cum + b) as usize] = RansLutEntryU16 { freq: f16, bias: b as u16, sym };
        }
        cum += f;
    }
    if cum != RANS_M { return Err(format!("rANS frequency sum != {RANS_M}: {cum}")); }
    if *pos + 16 > inp.len() { return Err("unexpected EOF in 4-way rANS states".into()); }
    let mut s0 = u32::from_le_bytes(inp[*pos..*pos + 4].try_into().unwrap());
    let mut s1 = u32::from_le_bytes(inp[*pos + 4..*pos + 8].try_into().unwrap());
    let mut s2 = u32::from_le_bytes(inp[*pos + 8..*pos + 12].try_into().unwrap());
    let mut s3 = u32::from_le_bytes(inp[*pos + 12..*pos + 16].try_into().unwrap());
    *pos += 16;

    let nwords = read_uvarint(inp, pos)? as usize;
    if *pos + nwords * 2 > inp.len() { return Err("unexpected EOF in rANS words".into()); }
    let wslice = &inp[*pos..*pos + nwords * 2];
    *pos += nwords * 2;
    let mut wpos = 0usize;
    let wend = nwords * 2;

    let mut out = vec![0i64; count];
    let mask = (RANS_M - 1) as usize;
    let quads = count / 4;

    for q in 0..quads {
        let e0 = lut[(s0 as usize) & mask];
        let e1 = lut[(s1 as usize) & mask];
        let e2 = lut[(s2 as usize) & mask];
        let e3 = lut[(s3 as usize) & mask];

        let base = q * 4;
        out[base]     = table[usize::from(e0.sym)];
        out[base + 1] = table[usize::from(e1.sym)];
        out[base + 2] = table[usize::from(e2.sym)];
        out[base + 3] = table[usize::from(e3.sym)];

        s0 = u32::from(e0.freq) * (s0 >> RANS_SCALE_BITS) + u32::from(e0.bias);
        s1 = u32::from(e1.freq) * (s1 >> RANS_SCALE_BITS) + u32::from(e1.bias);
        s2 = u32::from(e2.freq) * (s2 >> RANS_SCALE_BITS) + u32::from(e2.bias);
        s3 = u32::from(e3.freq) * (s3 >> RANS_SCALE_BITS) + u32::from(e3.bias);

        if s0 < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            s0 = (s0 << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
        if s1 < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            s1 = (s1 << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
        if s2 < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            s2 = (s2 << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
        if s3 < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            s3 = (s3 << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
    }

    let mut rem_states = [s0, s1, s2, s3];
    for (lane, slot_out) in out.iter_mut().skip(quads * 4).enumerate() {
        let st = &mut rem_states[lane];
        let e = lut[(*st as usize) & mask];
        *slot_out = table[usize::from(e.sym)];
        *st = u32::from(e.freq) * (*st >> RANS_SCALE_BITS) + u32::from(e.bias);
        if *st < RANS_L {
            if wpos + 2 > wend { return Err("rANS underflow".into()); }
            *st = (*st << 16) | u32::from(u16::from_le_bytes([wslice[wpos], wslice[wpos + 1]]));
            wpos += 2;
        }
    }
    Ok(out)
}

// ============================================================================
// Scientific Float64 Bit-Exact Predictive Codec (5 Modes under Real-Bit MDL)
// ============================================================================
fn encode_u64_planes(src: &[u64]) -> Vec<u8> {
    let n = src.len();
    let mut buf = Vec::new();
    let mut plane = vec![0u32; n];
    for shift in (0..64).step_by(8) {
        for (dst, &v) in plane.iter_mut().zip(src) {
            *dst = ((v >> shift) & 0xFF) as u32;
        }
        let _ = encode_u32_stream_best(&plane, &mut buf);
    }
    buf
}

fn decode_u64_planes(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<u64>, String> {
    let mut out = vec![0u64; count];
    for shift in (0..64).step_by(8) {
        let plane = decode_u32_stream(inp, pos, count)?;
        for (dst, p) in out.iter_mut().zip(plane) {
            *dst |= u64::from(p) << shift;
        }
    }
    Ok(out)
}

#[inline]
fn f64_order2_pred_bits(b1: u64, b2: u64) -> u64 {
    let f1 = f64::from_bits(b1);
    let f2 = f64::from_bits(b2);
    if f1.is_finite() && f2.is_finite() {
        let p = 2.0 * f1 - f2;
        if p.is_finite() { p.to_bits() } else { b1 }
    } else {
        b1
    }
}

pub fn encode_float_sci_best(bits: &[u64], out: &mut Vec<u8>) -> &'static str {
    let n = bits.len();
    if n == 0 { out.push(0); return "empty"; }

    let build_mode = |src: &[u64], mode: u8| -> Vec<u64> {
        let m = src.len();
        let mut v = Vec::with_capacity(m);
        match mode {
            0 => v.extend_from_slice(src),
            1 => {
                v.push(src[0]);
                for i in 1..m { v.push(src[i] ^ src[i - 1]); }
            }
            2 => {
                let s0 = f64_bits_to_sortable(src[0]);
                v.push(zigzag_encode(s0));
                let mut prev = s0;
                for &b in &src[1..] {
                    let cur = f64_bits_to_sortable(b);
                    v.push(zigzag_encode(cur.wrapping_sub(prev)));
                    prev = cur;
                }
            }
            3 => {
                let s0 = f64_bits_to_sortable(src[0]);
                v.push(zigzag_encode(s0));
                if m > 1 {
                    let s1 = f64_bits_to_sortable(src[1]);
                    v.push(zigzag_encode(s1.wrapping_sub(s0)));
                    let (mut p2, mut p1) = (s0, s1);
                    for &b in &src[2..] {
                        let cur = f64_bits_to_sortable(b);
                        let pred = p1.wrapping_mul(2).wrapping_sub(p2);
                        v.push(zigzag_encode(cur.wrapping_sub(pred)));
                        p2 = p1; p1 = cur;
                    }
                }
            }
            _ => {
                v.push(zigzag_encode(f64_bits_to_sortable(src[0])));
                if m > 1 {
                    let s0 = f64_bits_to_sortable(src[0]);
                    let s1 = f64_bits_to_sortable(src[1]);
                    v.push(zigzag_encode(s1.wrapping_sub(s0)));
                    for i in 2..m {
                        let pred_b = f64_order2_pred_bits(src[i - 1], src[i - 2]);
                        let res = f64_bits_to_sortable(src[i]).wrapping_sub(f64_bits_to_sortable(pred_b));
                        v.push(zigzag_encode(res));
                    }
                }
            }
        }
        v
    };

    let probe_len = n.min(512);
    let mut ranked: Vec<(usize, u8)> = (0u8..=4u8).map(|m| {
        (encode_u64_planes(&build_mode(&bits[..probe_len], m)).len(), m)
    }).collect();
    ranked.sort_unstable();

    let best_mode = ranked[0].1;
    let best_buf = encode_u64_planes(&build_mode(bits, best_mode));
    out.push(best_mode);
    out.extend_from_slice(&best_buf);
    match best_mode {
        0 => "raw-planes", 1 => "xor-planes", 2 => "sort-d1", 3 => "sort-d2", _ => "f64-pred2",
    }
}

pub fn decode_float_sci(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<u64>, String> {
    if count == 0 {
        if *pos < inp.len() { *pos += 1; }
        return Ok(Vec::new());
    }
    if *pos >= inp.len() { return Err("unexpected EOF in float sci mode".into()); }
    let mode = inp[*pos];
    *pos += 1;
    let mut vals = decode_u64_planes(inp, pos, count)?;
    match mode {
        0 => Ok(vals),
        1 => {
            for i in 1..count { vals[i] ^= vals[i - 1]; }
            Ok(vals)
        }
        2 => {
            let mut prev = zigzag_decode(vals[0]);
            vals[0] = sortable_to_f64_bits(prev);
            for slot in vals.iter_mut().skip(1) {
                prev = prev.wrapping_add(zigzag_decode(*slot));
                *slot = sortable_to_f64_bits(prev);
            }
            Ok(vals)
        }
        3 => {
            let mut p2 = zigzag_decode(vals[0]);
            vals[0] = sortable_to_f64_bits(p2);
            if count > 1 {
                let mut p1 = p2.wrapping_add(zigzag_decode(vals[1]));
                vals[1] = sortable_to_f64_bits(p1);
                for slot in vals.iter_mut().skip(2) {
                    let pred = p1.wrapping_mul(2).wrapping_sub(p2);
                    let cur = pred.wrapping_add(zigzag_decode(*slot));
                    *slot = sortable_to_f64_bits(cur);
                    p2 = p1; p1 = cur;
                }
            }
            Ok(vals)
        }
        4 => {
            let s0 = zigzag_decode(vals[0]);
            vals[0] = sortable_to_f64_bits(s0);
            if count > 1 {
                let s1 = s0.wrapping_add(zigzag_decode(vals[1]));
                vals[1] = sortable_to_f64_bits(s1);
                for i in 2..count {
                    let pred_b = f64_order2_pred_bits(vals[i - 1], vals[i - 2]);
                    let cur = f64_bits_to_sortable(pred_b).wrapping_add(zigzag_decode(vals[i]));
                    vals[i] = sortable_to_f64_bits(cur);
                }
            }
            Ok(vals)
        }
        _ => Err(format!("unknown float sci mode: {mode}")),
    }
}

// ============================================================================
// High-Cardinality FlatStr Prefix + Byte-4Way-rANS (Zero per-row String alloc!)
// ============================================================================
pub fn encode_str_prefix_rans(vals: &FlatStr, out: &mut Vec<u8>) {
    let n = vals.len();
    if n == 0 { return; }
    let mut lcps = Vec::with_capacity(n);
    let mut slens = Vec::with_capacity(n);
    let mut suffix_bytes: Vec<u8> = Vec::with_capacity(vals.bytes.len() / 2 + 16);
    let mut prev: &[u8] = &[];
    for i in 0..n {
        let sb = vals.get_bytes(i);
        let lcp = prev.iter().zip(sb).take_while(|(a, b)| a == b).count();
        lcps.push(lcp as u32);
        slens.push((sb.len() - lcp) as u32);
        suffix_bytes.extend_from_slice(&sb[lcp..]);
        prev = sb;
    }
    let _ = encode_u32_stream_best(&lcps, out);
    let _ = encode_u32_stream_best(&slens, out);
    write_uvarint(out, suffix_bytes.len() as u64);
    if suffix_bytes.len() >= 64 {
        let mut rbuf = Vec::new();
        if encode_rans_syms(&suffix_bytes, 256, &mut rbuf).is_ok() && rbuf.len() < suffix_bytes.len() {
            out.push(1);
            out.extend_from_slice(&rbuf);
            return;
        }
    }
    out.push(0);
    out.extend_from_slice(&suffix_bytes);
}

pub fn decode_str_prefix_rans(inp: &[u8], pos: &mut usize, count: usize) -> Result<FlatStr, String> {
    if count == 0 { return Ok(FlatStr::new()); }
    let lcps = decode_u32_stream(inp, pos, count)?;
    let slens = decode_u32_stream(inp, pos, count)?;
    let total_sbytes = read_uvarint(inp, pos)? as usize;
    if *pos >= inp.len() { return Err("unexpected EOF in str prefix tag".into()); }
    let is_rans = inp[*pos] != 0;
    *pos += 1;
    let sbytes = if is_rans {
        decode_rans_syms(inp, pos, total_sbytes)?
    } else {
        if *pos + total_sbytes > inp.len() { return Err("unexpected EOF in str suffix bytes".into()); }
        let v = inp[*pos..*pos + total_sbytes].to_vec();
        *pos += total_sbytes;
        v
    };

    let mut out = FlatStr::with_capacity(count, total_sbytes * 2);
    let mut prev_start = 0usize;
    let mut prev_len = 0usize;
    let mut s_off = 0usize;
    for (lcp, slen) in lcps.into_iter().zip(slens) {
        let lcp_u = lcp as usize;
        let slen_u = slen as usize;
        if lcp_u > prev_len || s_off + slen_u > sbytes.len() {
            return Err("corrupt prefix string stream".into());
        }
        let cur_start = out.bytes.len();
        if lcp_u > 0 {
            out.bytes.extend_from_within(prev_start..prev_start + lcp_u);
        }
        out.bytes.extend_from_slice(&sbytes[s_off..s_off + slen_u]);
        s_off += slen_u;
        prev_start = cur_start;
        prev_len = lcp_u + slen_u;
        out.offsets.push(out.bytes.len() as i32);
    }
    std::str::from_utf8(&out.bytes).map_err(|e| e.to_string())?;
    Ok(out)
}

// ============================================================================
// Unified MDL Integer & u32 Stream Codecs
// ============================================================================
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IntStreamTag {
    Const = 0,
    BitPack = 1,
    GcdBitPack = 2,
    RansTable = 3,
    SparseMode = 4,
    BitClassRans = 5,
    MiniBlockBitPack = 6,
    RansTableU16 = 7,
    IntDict = 8,
}

/// FSE-style bit-class rANS encoder: handles outliers, Zipf >256 unique, and regime shifts.
/// For each v: u = ZigZag(v - base); class c in 0..=64 coded via 4-way FlatRans; (c-1) raw extra bits.
pub fn encode_bitclass_rans_i64(vals: &[i64], out: &mut Vec<u8>) -> Result<(), String> {
    let n = vals.len();
    if n < 32 { return Err("too short".into()); }
    let mut samp: Vec<i64> = vals.iter().take(256).copied().collect();
    samp.sort_unstable();
    let base = samp[samp.len() / 2];

    let mut classes = Vec::with_capacity(n);
    let mut extra_bytes = Vec::with_capacity(n);
    let mut acc: u128 = 0;
    let mut acc_bits: u32 = 0;
    let mut max_cls = 0u8;

    for &v in vals {
        let u = zigzag_encode(v.wrapping_sub(base));
        if u == 0 {
            classes.push(0);
        } else {
            let c = (64 - u.leading_zeros()) as u8; // 1..=64
            if c > max_cls { max_cls = c; }
            classes.push(c);
            let eb = u32::from(c - 1);
            if eb > 0 {
                let mask = (1u64 << eb) - 1;
                acc |= u128::from(u & mask) << acc_bits;
                acc_bits += eb;
                while acc_bits >= 8 {
                    extra_bytes.push((acc & 0xFF) as u8);
                    acc >>= 8;
                    acc_bits -= 8;
                }
            }
        }
    }
    if acc_bits > 0 { extra_bytes.push((acc & 0xFF) as u8); }
    if max_cls == 0 { return Err("constant".into()); }

    write_svarint(out, base);
    encode_rans_syms(&classes, usize::from(max_cls) + 1, out)?;
    write_uvarint(out, extra_bytes.len() as u64);
    out.extend_from_slice(&extra_bytes);
    Ok(())
}

pub fn decode_bitclass_rans_i64(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<i64>, String> {
    let base = read_svarint(inp, pos)?;
    let classes = decode_rans_syms(inp, pos, count)?;
    let elen = read_uvarint(inp, pos)? as usize;
    if *pos + elen > inp.len() { return Err("unexpected EOF in bitclass extra bits".into()); }
    let slice = &inp[*pos..*pos + elen];
    *pos += elen;

    let mut out = Vec::with_capacity(count);
    let mut bit_pos = 0usize;
    let max_c = classes.iter().copied().max().unwrap_or(0);
    if max_c <= 58 {
        for c in classes {
            let u = if c <= 1 {
                u64::from(c)
            } else {
                let eb = usize::from(c - 1);
                let byte_off = bit_pos >> 3;
                let word = if byte_off + 8 <= elen {
                    u64::from_le_bytes(slice[byte_off..byte_off + 8].try_into().unwrap())
                } else {
                    let mut tmp = [0u8; 8];
                    let rem = elen.saturating_sub(byte_off);
                    if rem > 0 { tmp[..rem].copy_from_slice(&slice[byte_off..byte_off + rem]); }
                    u64::from_le_bytes(tmp)
                };
                let extra = (word >> (bit_pos & 7)) & ((1u64 << eb) - 1);
                bit_pos += eb;
                (1u64 << eb) | extra
            };
            out.push(base.wrapping_add(zigzag_decode(u)));
        }
    } else {
        for c in classes {
            let u = if c <= 1 {
                u64::from(c)
            } else {
                let eb = usize::from(c - 1);
                let byte_off = bit_pos >> 3;
                let bit_off = bit_pos & 7;
                let mut acc = 0u128;
                let need = (bit_off + eb).div_ceil(8);
                for k in 0..need {
                    if byte_off + k < elen {
                        acc |= u128::from(slice[byte_off + k]) << (k * 8);
                    }
                }
                let extra = ((acc >> bit_off) & ((1u128 << eb) - 1)) as u64;
                bit_pos += eb;
                (1u64 << eb) | extra
            };
            out.push(base.wrapping_add(zigzag_decode(u)));
        }
    }
    Ok(out)
}

const MINI_BLOCK: usize = 1024;

pub fn encode_miniblock_bitpack_i64(vals: &[i64], out: &mut Vec<u8>) {
    for chunk in vals.chunks(MINI_BLOCK) {
        encode_bitpack_i64(chunk, out);
    }
}

pub fn decode_miniblock_bitpack_i64(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<i64>, String> {
    let mut out = Vec::with_capacity(count);
    let mut rem = count;
    while rem > 0 {
        let take = rem.min(MINI_BLOCK);
        out.extend(decode_bitpack_i64(inp, pos, take)?);
        rem -= take;
    }
    Ok(out)
}

// ============================================================================
// Fast Zstd-style LZ77 + 4-Way ILP FlatRans on FlatStr (Free text / JSON / UA)
// ============================================================================
const LZ_HASH_BITS: usize = 14;
const LZ_HASH_SIZE: usize = 1 << LZ_HASH_BITS;
const LZ_MAX_DIST: usize = 65_535;

#[inline]
fn lz_hash4(src: &[u8], pos: usize) -> usize {
    let v = u32::from_le_bytes(src[pos..pos + 4].try_into().unwrap());
    ((v.wrapping_mul(0x9E37_79B1)) >> (32 - LZ_HASH_BITS)) as usize
}

pub fn encode_str_lz_rans(vals: &FlatStr, out: &mut Vec<u8>) -> Result<(), String> {
    let n = vals.len();
    let src = &vals.bytes;
    let total_bytes = src.len();
    if n == 0 || total_bytes < 64 {
        return Err("too small for LZ-rANS".into());
    }

    let mut lens = Vec::with_capacity(n);
    for i in 0..n {
        lens.push((vals.offsets[i + 1] - vals.offsets[i]) as u32);
    }

    // 2-slot hash bucket for strong match finding on JSON / User-Agents / Logs
    let mut h0 = vec![u32::MAX; LZ_HASH_SIZE];
    let mut h1 = vec![u32::MAX; LZ_HASH_SIZE];

    let mut lit_lens_b: Vec<u8> = Vec::new();
    let mut lit_lens_ov: Vec<u64> = Vec::new();
    let mut mat_lens_b: Vec<u8> = Vec::new();
    let mut mat_lens_ov: Vec<u64> = Vec::new();
    let mut match_offs: Vec<i64> = Vec::new();
    let mut literals: Vec<u8> = Vec::with_capacity(total_bytes / 2);

    let mut ip = 0usize;
    let mut anchor = 0usize;
    let limit = total_bytes.saturating_sub(4);

    while ip < limit {
        let h = lz_hash4(src, ip);
        let c0 = h0[h];
        let c1 = h1[h];
        h1[h] = c0;
        h0[h] = ip as u32;

        let mut best_len = 3usize;
        let mut best_off = 0usize;
        for cand in [c0, c1] {
            if cand == u32::MAX { continue; }
            let ci = cand as usize;
            let dist = ip - ci;
            if dist == 0 || dist > LZ_MAX_DIST { continue; }
            if src[ci..ci + 4] != src[ip..ip + 4] { continue; }
            let mut mlen = 4usize;
            let max_m = total_bytes - ip;
            while mlen + 8 <= max_m && src[ci + mlen..ci + mlen + 8] == src[ip + mlen..ip + mlen + 8] {
                mlen += 8;
            }
            while mlen < max_m && src[ci + mlen] == src[ip + mlen] {
                mlen += 1;
            }
            if mlen > best_len {
                best_len = mlen;
                best_off = dist;
            }
        }

        if best_len >= 4 {
            let ll = ip - anchor;
            literals.extend_from_slice(&src[anchor..ip]);
            if ll < 255 {
                lit_lens_b.push(ll as u8);
            } else {
                lit_lens_b.push(255);
                lit_lens_ov.push((ll - 255) as u64);
            }
            let ml_code = best_len - 4;
            if ml_code < 255 {
                mat_lens_b.push(ml_code as u8);
            } else {
                mat_lens_b.push(255);
                mat_lens_ov.push((ml_code - 255) as u64);
            }
            match_offs.push(best_off as i64);

            // Insert a couple of interior positions to preserve match density across long matches
            let end_m = ip + best_len;
            if ip + 2 < limit {
                let h_mid = lz_hash4(src, ip + 2);
                h1[h_mid] = h0[h_mid];
                h0[h_mid] = (ip + 2) as u32;
            }
            if end_m > 2 && end_m - 2 < limit {
                let h_end = lz_hash4(src, end_m - 2);
                h1[h_end] = h0[h_end];
                h0[h_end] = (end_m - 2) as u32;
            }
            ip = end_m;
            anchor = ip;
        } else {
            ip += 1;
        }
    }
    literals.extend_from_slice(&src[anchor..total_bytes]);

    let n_seqs = match_offs.len();
    if n_seqs < 16 {
        return Err("insufficient LZ matches".into());
    }

    let _ = encode_u32_stream_best(&lens, out);
    write_uvarint(out, total_bytes as u64);
    write_uvarint(out, n_seqs as u64);
    write_uvarint(out, literals.len() as u64);

    let write_u8_stream = |data: &[u8], dst: &mut Vec<u8>| {
        if data.len() >= 64 {
            let max_s = usize::from(data.iter().copied().max().unwrap_or(0)) + 1;
            if max_s >= 2 {
                let mut rbuf = Vec::new();
                if encode_rans_syms(data, max_s, &mut rbuf).is_ok() && rbuf.len() < data.len() {
                    dst.push(1);
                    dst.extend_from_slice(&rbuf);
                    return;
                }
            }
        }
        dst.push(0);
        dst.extend_from_slice(data);
    };

    write_u8_stream(&lit_lens_b, out);
    write_uvarint(out, lit_lens_ov.len() as u64);
    for &ov in &lit_lens_ov { write_uvarint(out, ov); }

    write_u8_stream(&mat_lens_b, out);
    write_uvarint(out, mat_lens_ov.len() as u64);
    for &ov in &mat_lens_ov { write_uvarint(out, ov); }

    encode_int_stream_best(&match_offs, out);
    write_u8_stream(&literals, out);
    Ok(())
}

pub fn decode_str_lz_rans(inp: &[u8], pos: &mut usize, count: usize) -> Result<FlatStr, String> {
    let lens = decode_u32_stream(inp, pos, count)?;
    let total_bytes = read_uvarint(inp, pos)? as usize;
    let n_seqs = read_uvarint(inp, pos)? as usize;
    let lit_total = read_uvarint(inp, pos)? as usize;

    let read_u8_stream = |buf: &[u8], p: &mut usize, len: usize| -> Result<Vec<u8>, String> {
        if *p >= buf.len() { return Err("unexpected EOF in LZ u8 tag".into()); }
        let is_rans = buf[*p] != 0;
        *p += 1;
        if is_rans {
            decode_rans_syms(buf, p, len)
        } else {
            if *p + len > buf.len() { return Err("unexpected EOF in LZ raw u8".into()); }
            let v = buf[*p..*p + len].to_vec();
            *p += len;
            Ok(v)
        }
    };

    let lit_lens_b = read_u8_stream(inp, pos, n_seqs)?;
    let n_ll_ov = read_uvarint(inp, pos)? as usize;
    let mut ll_ov = Vec::with_capacity(n_ll_ov);
    for _ in 0..n_ll_ov { ll_ov.push(read_uvarint(inp, pos)? as usize); }

    let mat_lens_b = read_u8_stream(inp, pos, n_seqs)?;
    let n_ml_ov = read_uvarint(inp, pos)? as usize;
    let mut ml_ov = Vec::with_capacity(n_ml_ov);
    for _ in 0..n_ml_ov { ml_ov.push(read_uvarint(inp, pos)? as usize); }

    let match_offs = decode_int_stream(inp, pos, n_seqs)?;
    let literals = read_u8_stream(inp, pos, lit_total)?;

    let mut raw = Vec::with_capacity(total_bytes);
    let mut lit_p = 0usize;
    let mut ll_i = 0usize;
    let mut ml_i = 0usize;

    for s in 0..n_seqs {
        let ll = if lit_lens_b[s] == 255 {
            let v = 255 + ll_ov[ll_i];
            ll_i += 1;
            v
        } else {
            usize::from(lit_lens_b[s])
        };
        if lit_p + ll > literals.len() { return Err("LZ literal overflow".into()); }
        raw.extend_from_slice(&literals[lit_p..lit_p + ll]);
        lit_p += ll;

        let ml = if mat_lens_b[s] == 255 {
            let v = 259 + ml_ov[ml_i];
            ml_i += 1;
            v
        } else {
            usize::from(mat_lens_b[s]) + 4
        };
        let off = match_offs[s] as usize;
        if off == 0 || off > raw.len() { return Err("LZ invalid match offset".into()); }
        let start = raw.len() - off;
        if ml <= off {
            raw.extend_from_within(start..start + ml);
        } else {
            for _ in 0..ml {
                let b = raw[raw.len() - off];
                raw.push(b);
            }
        }
    }
    if lit_p < literals.len() {
        raw.extend_from_slice(&literals[lit_p..]);
    }
    if raw.len() != total_bytes {
        return Err(format!("LZ decoded size mismatch: {} vs {total_bytes}", raw.len()));
    }

    let mut offsets = Vec::with_capacity(count + 1);
    offsets.push(0i32);
    let mut cur = 0i32;
    for l in lens {
        cur += l as i32;
        offsets.push(cur);
    }
    FlatStr::from_raw(offsets, raw)
}

/// Unsigned base-0 BitClassRans for skewed non-negative ranks (`0..k-1`, zero sign-bit waste).
fn encode_bitclass_rans_u32(vals: &[u32], out: &mut Vec<u8>) -> Result<(), String> {
    let n = vals.len();
    if n == 0 {
        return Err("empty u32 bitclass".into());
    }
    let mut classes = Vec::with_capacity(n);
    let mut extra_bytes = Vec::with_capacity(n / 2);
    let mut acc = 0u64;
    let mut acc_bits = 0u32;
    let mut max_c = 0u8;
    let mut seen_mask = 0u64;

    for &v in vals {
        let c = if v <= 1 {
            v as u8
        } else {
            let bits = (32 - v.leading_zeros()) as u8;
            let eb = u32::from(bits - 1);
            let extra = u64::from(v & ((1u32 << eb) - 1));
            acc |= extra << acc_bits;
            acc_bits += eb;
            while acc_bits >= 8 {
                extra_bytes.push((acc & 0xFF) as u8);
                acc >>= 8;
                acc_bits -= 8;
            }
            bits
        };
        if c > max_c { max_c = c; }
        seen_mask |= 1u64 << c;
        classes.push(c);
    }
    if acc_bits > 0 {
        extra_bytes.push((acc & 0xFF) as u8);
    }
    if seen_mask.count_ones() < 2 {
        return Err("single class".into());
    }
    encode_rans_syms(&classes, usize::from(max_c) + 1, out)?;
    write_uvarint(out, extra_bytes.len() as u64);
    out.extend_from_slice(&extra_bytes);
    Ok(())
}

fn decode_bitclass_rans_u32(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<u32>, String> {
    let classes = decode_rans_syms(inp, pos, count)?;
    let elen = read_uvarint(inp, pos)? as usize;
    if *pos + elen > inp.len() {
        return Err("unexpected EOF in u32 bitclass extra bits".into());
    }
    let slice = &inp[*pos..*pos + elen];
    *pos += elen;

    let mut out = Vec::with_capacity(count);
    let mut bit_pos = 0usize;
    for c in classes {
        let v = if c <= 1 {
            u32::from(c)
        } else {
            let eb = usize::from(c - 1);
            let byte_off = bit_pos >> 3;
            let word = if byte_off + 8 <= elen {
                u64::from_le_bytes(slice[byte_off..byte_off + 8].try_into().unwrap())
            } else {
                let mut tmp = [0u8; 8];
                let rem = elen.saturating_sub(byte_off);
                if rem > 0 { tmp[..rem].copy_from_slice(&slice[byte_off..byte_off + rem]); }
                u64::from_le_bytes(tmp)
            };
            let extra = ((word >> (bit_pos & 7)) & ((1u64 << eb) - 1)) as u32;
            bit_pos += eb;
            (1u32 << eb) | extra
        };
        out.push(v);
    }
    Ok(out)
}

/// MDL encoder for non-negative frequency-ranked dictionary IDs & LCP lengths (`BitPack` vs `BitClassRansU32` vs `RLE`).
pub fn encode_rank_u32_stream(vals: &[u32], out: &mut Vec<u8>) {
    encode_rank_u32_inner(vals, true, out);
}

fn encode_rank_u32_inner(vals: &[u32], allow_rle: bool, out: &mut Vec<u8>) {
    let n = vals.len();
    if n == 0 {
        out.push(0);
        return;
    }
    let first = vals[0];
    let (mut mn, mut mx) = (first, first);
    for &v in &vals[1..] {
        if v < mn { mn = v; }
        if v > mx { mx = v; }
    }
    if mn == mx {
        out.push(0);
        write_uvarint(out, u64::from(first));
        return;
    }

    // Mode 1: Branchless BitPackU32
    let mut best_tag = 1u8;
    let mut best = Vec::new();
    encode_bitpack_u32(vals, &mut best);

    // Mode 2: Unsigned BitClassRansU32 (optimal for Zipf-skewed dictionary ranks)
    if n >= 64 && (mx - mn) >= 7 {
        let mut b = Vec::new();
        if encode_bitclass_rans_u32(vals, &mut b).is_ok() && b.len() * 100 < best.len() * 98 {
            best_tag = 2;
            best = b;
        }
    }

    // Mode 3: RLE + RankU32 (crushes session-clustered IDs such as ClickBench UserID/URL/Title!)
    if allow_rle && n >= 64 {
        let step = (n / 512).max(1);
        let (mut checks, mut eqs) = (0usize, 0usize);
        let mut i = 1usize;
        while i < n && checks < 512 {
            if vals[i] == vals[i - 1] { eqs += 1; }
            checks += 1;
            i += step;
        }
        if checks > 0 && eqs * 5 >= checks {
            let mut rvals = Vec::with_capacity(n / 2);
            let mut rlens = Vec::with_capacity(n / 2);
            let mut cur = vals[0];
            let mut rlen = 1u32;
            for &v in &vals[1..] {
                if v == cur {
                    rlen += 1;
                } else {
                    rvals.push(cur);
                    rlens.push(rlen - 1);
                    cur = v;
                    rlen = 1;
                }
            }
            rvals.push(cur);
            rlens.push(rlen - 1);
            if rvals.len() * 5 < n * 4 {
                let mut b = Vec::new();
                write_uvarint(&mut b, rvals.len() as u64);
                encode_rank_u32_inner(&rvals, false, &mut b);
                encode_rank_u32_inner(&rlens, false, &mut b);
                if b.len() < best.len() {
                    best_tag = 3;
                    best = b;
                }
            }
        }
    }

    out.push(best_tag);
    out.extend_from_slice(&best);
}

pub fn decode_rank_u32_stream(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<u32>, String> {
    if *pos >= inp.len() {
        return Err("unexpected EOF in rank_u32 tag".into());
    }
    let tag = inp[*pos];
    *pos += 1;
    if count == 0 {
        return Ok(Vec::new());
    }
    match tag {
        0 => Ok(vec![read_uvarint(inp, pos)? as u32; count]),
        1 => decode_bitpack_u32(inp, pos, count),
        2 => decode_bitclass_rans_u32(inp, pos, count),
        3 => {
            let nruns = read_uvarint(inp, pos)? as usize;
            let rvals = decode_rank_u32_stream(inp, pos, nruns)?;
            let rlens = decode_rank_u32_stream(inp, pos, nruns)?;
            let mut out = Vec::with_capacity(count);
            for (v, lm1) in rvals.into_iter().zip(rlens) {
                out.extend(std::iter::repeat_n(v, (lm1 as usize) + 1));
            }
            if out.len() != count {
                return Err(format!("rank_u32 RLE length mismatch: {} != {count}", out.len()));
            }
            Ok(out)
        }
        _ => Err(format!("unknown rank_u32 tag: {tag}")),
    }
}

pub fn encode_int_stream_best(vals: &[i64], out: &mut Vec<u8>) {
    encode_int_stream_inner(vals, true, true, out);
}

fn encode_int_stream_inner(vals: &[i64], allow_gcd: bool, allow_dict: bool, out: &mut Vec<u8>) {
    let n = vals.len();
    if n == 0 { out.push(IntStreamTag::Const as u8); return; }
    let first = vals[0];
    let mut min_v = first;
    let mut max_v = first;
    for &v in &vals[1..] {
        if v < min_v { min_v = v; }
        if v > max_v { max_v = v; }
    }
    if min_v == max_v {
        out.push(IntStreamTag::Const as u8);
        write_svarint(out, first);
        return;
    }

    let bp_span = (max_v as u64).wrapping_sub(min_v as u64);
    let bp_bits: u8 = (64 - bp_span.leading_zeros()) as u8;

    // Candidate 1: Branchless BitPack
    let mut best_tag = IntStreamTag::BitPack;
    let mut best = Vec::new();
    encode_bitpack_i64(vals, &mut best);

    // Candidate 2: GCD-reduced recursive MDL Stream (crushes microsecond timestamps with outliers!)
    let mut gcd_found = false;
    if allow_gcd {
        let mut g: u64 = 0;
        for &v in &vals[1..] {
            let diff = (i128::from(v) - i128::from(first)).unsigned_abs();
            if diff > u64::MAX as u128 { g = 1; break; }
            g = gcd_u64(g, diff as u64);
            if g == 1 { break; }
        }
        if g > 1 && g <= i64::MAX as u64 {
            let gi = g as i128;
            let mut z = Vec::with_capacity(n);
            let mut ok = true;
            for &v in vals {
                if let Ok(qi) = i64::try_from((i128::from(v) - i128::from(first)) / gi) {
                    z.push(qi);
                } else { ok = false; break; }
            }
            if ok {
                let mut b = Vec::new();
                write_svarint(&mut b, first);
                write_uvarint(&mut b, g);
                encode_int_stream_inner(&z, false, allow_dict, &mut b);
                if b.len() < best.len() {
                    best_tag = IntStreamTag::GcdBitPack;
                    best = b;
                    gcd_found = true;
                }
            }
        }
    }

    // If GCD already scaled the stream down and recursively tried all backends on z,
    // unscaled RansTable/BitClass/MiniBlock cannot beat scaled z!
    if gcd_found {
        out.push(best_tag as u8);
        out.extend_from_slice(&best);
        return;
    }

    // Candidate 3: Fast RansTable (u8 <= 256, u16 <= 2048) via dense-span LUT or HashMap
    if n >= 32 {
        let mut too_many = false;
        if bp_span < 8192 {
            let mut seen = vec![u16::MAX; (bp_span as usize) + 1];
            let mut uniq_count = 0usize;
            let min_u = min_v as u64;
            for &v in vals {
                let off = (v as u64).wrapping_sub(min_u) as usize;
                if seen[off] == u16::MAX {
                    uniq_count += 1;
                    if uniq_count > 2048 { too_many = true; break; }
                    seen[off] = 0;
                }
            }
            if !too_many && uniq_count >= 2 {
                let mut table = Vec::with_capacity(uniq_count);
                for (off, slot) in seen.iter_mut().enumerate() {
                    if *slot != u16::MAX {
                        *slot = table.len() as u16;
                        table.push(min_u.wrapping_add(off as u64) as i64);
                    }
                }
                let mut b = Vec::new();
                write_uvarint(&mut b, table.len() as u64);
                write_svarint(&mut b, table[0]);
                for i in 1..table.len() {
                    write_uvarint(&mut b, (table[i] as u64).wrapping_sub(table[i - 1] as u64));
                }
                if table.len() <= 256 {
                    let syms: Vec<u8> = vals.iter().map(|&v| seen[(v as u64).wrapping_sub(min_u) as usize] as u8).collect();
                    if encode_rans_syms(&syms, table.len(), &mut b).is_ok() && b.len() < best.len() {
                        best_tag = IntStreamTag::RansTable;
                        best = b;
                    }
                } else {
                    let syms: Vec<u16> = vals.iter().map(|&v| seen[(v as u64).wrapping_sub(min_u) as usize]).collect();
                    if encode_rans_syms_u16(&syms, table.len(), &mut b).is_ok() && b.len() < best.len() {
                        best_tag = IntStreamTag::RansTableU16;
                        best = b;
                    }
                }
            }
        } else {
            let mut map: HashMap<i64, u16> = HashMap::with_capacity(256);
            for &v in vals {
                if !map.contains_key(&v) {
                    if map.len() >= 2048 { too_many = true; break; }
                    map.insert(v, 0);
                }
            }
            if !too_many && map.len() >= 2 {
                let mut table: Vec<i64> = map.keys().copied().collect();
                table.sort_unstable();
                for (idx, &val) in table.iter().enumerate() {
                    map.insert(val, idx as u16);
                }
                let mut b = Vec::new();
                write_uvarint(&mut b, table.len() as u64);
                write_svarint(&mut b, table[0]);
                for i in 1..table.len() {
                    write_uvarint(&mut b, (table[i] as u64).wrapping_sub(table[i - 1] as u64));
                }
                if table.len() <= 256 {
                    let syms: Vec<u8> = vals.iter().map(|v| map[v] as u8).collect();
                    if encode_rans_syms(&syms, table.len(), &mut b).is_ok() && b.len() < best.len() {
                        best_tag = IntStreamTag::RansTable;
                        best = b;
                    }
                } else {
                    let syms: Vec<u16> = vals.iter().map(|v| map[v]).collect();
                    if encode_rans_syms_u16(&syms, table.len(), &mut b).is_ok() && b.len() < best.len() {
                        best_tag = IntStreamTag::RansTableU16;
                        best = b;
                    }
                }
            }
        }
    }

    // Candidate 4: SparseMode with fast 256-sample mode frequency gate (>= 66%)
    if n >= 32 {
        let step = (n / 256).max(1);
        let mut sample_cnt: HashMap<i64, usize> = HashMap::with_capacity(64);
        let mut scount = 0usize;
        for &v in vals.iter().step_by(step).take(256) {
            *sample_cnt.entry(v).or_insert(0) += 1;
            scount += 1;
        }
        if let Some((mode_v, max_c)) = sample_cnt.into_iter().max_by_key(|&(_, c)| c) {
            if max_c * 3 >= scount * 2 {
                let mut exc_pos: Vec<i64> = Vec::new();
                let mut exc_val: Vec<i64> = Vec::new();
                for (i, &v) in vals.iter().enumerate() {
                    if v != mode_v {
                        exc_pos.push(i as i64);
                        exc_val.push(v);
                        if exc_pos.len() * 4 >= n { break; }
                    }
                }
                if !exc_pos.is_empty() && exc_pos.len() * 4 < n {
                    let mut pos_deltas = Vec::with_capacity(exc_pos.len());
                    pos_deltas.push(exc_pos[0]);
                    for i in 1..exc_pos.len() { pos_deltas.push(exc_pos[i] - exc_pos[i - 1]); }
                    let mut b = Vec::new();
                    write_svarint(&mut b, mode_v);
                    write_uvarint(&mut b, exc_pos.len() as u64);
                    encode_bitpack_i64(&pos_deltas, &mut b);
                    encode_bitpack_i64(&exc_val, &mut b);
                    if b.len() < best.len() { best_tag = IntStreamTag::SparseMode; best = b; }
                }
            }
        }
    }

    // Candidate 5: FSE-style BitClassRans with fast stratified 256-sample gate + >=3% gain threshold
    if n >= 64 && bp_bits >= 4 {
        let step = (n / 256).max(1);
        let mut samp: Vec<i64> = vals.iter().step_by(step).take(256).copied().collect();
        samp.sort_unstable();
        let med = samp[samp.len() / 2];
        let mut bit_sum = 0u64;
        for &v in &samp {
            let u = zigzag_encode(v.wrapping_sub(med));
            let c = if u == 0 { 0u64 } else { u64::from(64 - u.leading_zeros()) };
            bit_sum += c.saturating_sub(1);
        }
        let est_bits_x10 = (bit_sum * 10) / (samp.len() as u64) + 22;
        if est_bits_x10 < u64::from(bp_bits) * 10 {
            let mut b = Vec::new();
            if encode_bitclass_rans_i64(vals, &mut b).is_ok() && b.len() * 100 < best.len() * 97 {
                best_tag = IntStreamTag::BitClassRans;
                best = b;
            }
        }
    }

    // Candidate 6: Adaptive 1024-row MiniBlockBitPack with fast 8-block stride gate
    if n >= MINI_BLOCK * 2 && bp_bits >= 5 {
        let num_blocks = n.div_ceil(MINI_BLOCK);
        let b_step = (num_blocks / 8).max(1);
        let mut local_bits_sum = 0u64;
        let mut checked = 0u64;
        let mut bi = 0usize;
        while bi < num_blocks {
            let s = bi * MINI_BLOCK;
            let e = (s + MINI_BLOCK).min(n);
            let mut mn = vals[s];
            let mut mx = vals[s];
            for &v in &vals[s + 1..e] {
                if v < mn { mn = v; }
                if v > mx { mx = v; }
            }
            let sp = (mx as u64).wrapping_sub(mn as u64);
            let lb = if sp == 0 { 0u64 } else { u64::from(64 - sp.leading_zeros()) };
            local_bits_sum += lb;
            checked += 1;
            bi += b_step;
        }
        if local_bits_sum * 10 + 12 * checked < u64::from(bp_bits) * 10 * checked {
            let mut b = Vec::new();
            encode_miniblock_bitpack_i64(vals, &mut b);
            if b.len() * 100 < best.len() * 98 {
                best_tag = IntStreamTag::MiniBlockBitPack;
                best = b;
            }
        }
    }

    // Candidate 7: High-Cardinality IntDict (<= 32,768 unique keys, frequency-ranked)
    // Crushes 64-bit hashes/IDs with 2k..32k cardinality (e.g., ClickBench UserID/URLHash/RefererHash).
    if allow_dict && n >= 128 && bp_bits >= 12 {
        let max_dict = (n * 3 / 5).min(32_768);
        let mut counts: FxHashMap<i64, u32> = FxHashMap::with_capacity_and_hasher(1024, FxBuild::default());
        let mut dict_ok = true;
        for &v in vals {
            if let Some(c) = counts.get_mut(&v) {
                *c += 1;
            } else {
                if counts.len() >= max_dict {
                    dict_ok = false;
                    break;
                }
                counts.insert(v, 1);
            }
        }
        let k = counts.len();
        if dict_ok && k >= 2 && (k > 2048 || bp_bits >= 32) {
            let mut pairs: Vec<(i64, u32)> = counts.iter().map(|(&val, &cnt)| (val, cnt)).collect();
            pairs.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let mut keys = Vec::with_capacity(k);
            for (rank, (val, _)) in pairs.into_iter().enumerate() {
                keys.push(val);
                counts.insert(val, rank as u32);
            }
            let ids: Vec<u32> = vals.iter().map(|v| counts[v]).collect();
            let mut b = Vec::new();
            write_uvarint(&mut b, k as u64);
            encode_int_stream_inner(&keys, false, false, &mut b);
            encode_rank_u32_stream(&ids, &mut b);
            if b.len() < best.len() {
                best_tag = IntStreamTag::IntDict;
                best = b;
            }
        }
    }

    out.push(best_tag as u8);
    out.extend_from_slice(&best);
}

fn read_sorted_i64_table(inp: &[u8], pos: &mut usize) -> Result<Vec<i64>, String> {
    let k = read_uvarint(inp, pos)? as usize;
    let mut table = Vec::with_capacity(k);
    let mut cur = read_svarint(inp, pos)?;
    table.push(cur);
    for _ in 1..k {
        let d = read_uvarint(inp, pos)?;
        cur = (cur as u64).wrapping_add(d) as i64;
        table.push(cur);
    }
    Ok(table)
}

pub fn decode_int_stream(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<i64>, String> {
    if *pos >= inp.len() { return Err("unexpected EOF in int stream tag".into()); }
    let tag = inp[*pos];
    *pos += 1;
    if count == 0 { return Ok(Vec::new()); }
    match tag {
        0 => Ok(vec![read_svarint(inp, pos)?; count]),
        1 => decode_bitpack_i64(inp, pos, count),
        2 => {
            let x0 = read_svarint(inp, pos)?;
            let g = read_uvarint(inp, pos)? as i64;
            let mut z = decode_int_stream(inp, pos, count)?;
            for slot in &mut z {
                *slot = x0.wrapping_add(g.wrapping_mul(*slot));
            }
            Ok(z)
        }
        3 => {
            let table = read_sorted_i64_table(inp, pos)?;
            decode_rans_i64_table(inp, pos, count, &table, 256)
        }
        4 => {
            let mode_v = read_svarint(inp, pos)?;
            let nexc = read_uvarint(inp, pos)? as usize;
            let mut out = vec![mode_v; count];
            let deltas = decode_bitpack_i64(inp, pos, nexc)?;
            let evals = decode_bitpack_i64(inp, pos, nexc)?;
            let mut idx = 0i64;
            for (d, ev) in deltas.into_iter().zip(evals) {
                idx += d;
                out[idx as usize] = ev;
            }
            Ok(out)
        }
        5 => decode_bitclass_rans_i64(inp, pos, count),
        6 => decode_miniblock_bitpack_i64(inp, pos, count),
        7 => {
            let table = read_sorted_i64_table(inp, pos)?;
            decode_rans_i64_table(inp, pos, count, &table, 2048)
        }
        8 => {
            let k = read_uvarint(inp, pos)? as usize;
            let keys = decode_int_stream(inp, pos, k)?;
            let ids = decode_rank_u32_stream(inp, pos, count)?;
            let mut out = Vec::with_capacity(count);
            for id in ids {
                out.push(*keys.get(id as usize).ok_or("IntDict id out of bounds")?);
            }
            Ok(out)
        }
        _ => Err(format!("unknown int stream tag: {tag}")),
    }
}

pub fn encode_u32_stream_best(vals: &[u32], out: &mut Vec<u8>) -> &'static str {
    let n = vals.len();
    if n == 0 { out.push(0); return "empty"; }
    let mut best_tag = 0u8;
    let mut best_name = "bp";
    let mut best = Vec::new();
    encode_bitpack_u32(vals, &mut best);

    let mut rvals = Vec::new();
    let mut rlens = Vec::new();
    let mut cur = vals[0];
    let mut rl = 1i64;
    for &v in &vals[1..] {
        if v == cur { rl += 1; } else {
            rvals.push(cur); rlens.push(rl); cur = v; rl = 1;
        }
    }
    rvals.push(cur); rlens.push(rl);
    if rvals.len() * 2 < n {
        let mut b = Vec::new();
        write_uvarint(&mut b, rvals.len() as u64);
        encode_bitpack_u32(&rvals, &mut b);
        encode_int_stream_best(&rlens, &mut b);
        if b.len() < best.len() { best_tag = 1; best_name = "rle"; best = b; }
    }

    if n >= 32 {
        let sample = n.min(256);
        let mut cand_p: Option<usize> = None;
        for p in 2..=32 {
            if p * 2 >= sample { break; }
            let matches = (p..sample).filter(|&i| vals[i] == vals[i - p]).count();
            if matches * 10 >= (sample - p) * 8 { cand_p = Some(p); break; }
        }
        if let Some(p) = cand_p {
            let mut pat = vec![0u32; p];
            for (r, slot) in pat.iter_mut().enumerate().take(p) {
                let mut cnt: BTreeMap<u32, usize> = BTreeMap::new();
                let mut idx = r;
                while idx < sample { *cnt.entry(vals[idx]).or_insert(0) += 1; idx += p; }
                *slot = cnt.into_iter().max_by_key(|&(_, c)| c).map(|(v, _)| v).unwrap_or(0);
            }
            let mut exc_pos = Vec::new();
            let mut exc_val = Vec::new();
            for (i, &v) in vals.iter().enumerate() {
                if v != pat[i % p] {
                    exc_pos.push(i as i64); exc_val.push(v);
                    if exc_pos.len() * 4 >= n { break; }
                }
            }
            if exc_pos.len() * 4 < n {
                let mut b = Vec::new();
                write_uvarint(&mut b, p as u64);
                encode_bitpack_u32(&pat, &mut b);
                write_uvarint(&mut b, exc_pos.len() as u64);
                if !exc_pos.is_empty() {
                    let mut pd = Vec::with_capacity(exc_pos.len());
                    pd.push(exc_pos[0]);
                    for i in 1..exc_pos.len() { pd.push(exc_pos[i] - exc_pos[i - 1]); }
                    encode_bitpack_i64(&pd, &mut b);
                    encode_bitpack_u32(&exc_val, &mut b);
                }
                if b.len() < best.len() { best_tag = 2; best_name = "periodic"; best = b; }
            }
        }
    }

    let max_id = vals.iter().copied().max().unwrap_or(0);
    if n >= 32 && (1..256).contains(&max_id) {
        let syms: Vec<u8> = vals.iter().map(|&v| v as u8).collect();
        let mut b = Vec::new();
        if encode_rans_syms(&syms, (max_id + 1) as usize, &mut b).is_ok() && b.len() < best.len() {
            best_tag = 3; best_name = "rans"; best = b;
        }
    }

    out.push(best_tag);
    out.extend_from_slice(&best);
    best_name
}

pub fn decode_u32_stream(inp: &[u8], pos: &mut usize, count: usize) -> Result<Vec<u32>, String> {
    if *pos >= inp.len() { return Err("unexpected EOF in u32 stream tag".into()); }
    let tag = inp[*pos];
    *pos += 1;
    if count == 0 { return Ok(Vec::new()); }
    match tag {
        0 => decode_bitpack_u32(inp, pos, count),
        1 => {
            let nruns = read_uvarint(inp, pos)? as usize;
            let rvals = decode_bitpack_u32(inp, pos, nruns)?;
            let rlens = decode_int_stream(inp, pos, nruns)?;
            let mut out = Vec::with_capacity(count);
            for (rv, rl) in rvals.into_iter().zip(rlens) {
                out.extend(std::iter::repeat_n(rv, rl as usize));
            }
            Ok(out)
        }
        2 => {
            let p = read_uvarint(inp, pos)? as usize;
            let pat = decode_bitpack_u32(inp, pos, p)?;
            let nexc = read_uvarint(inp, pos)? as usize;
            let mut out = Vec::with_capacity(count);
            for i in 0..count { out.push(pat[i % p]); }
            if nexc > 0 {
                let pd = decode_bitpack_i64(inp, pos, nexc)?;
                let ev = decode_bitpack_u32(inp, pos, nexc)?;
                let mut idx = 0i64;
                for (d, val) in pd.into_iter().zip(ev) {
                    idx += d;
                    out[idx as usize] = val;
                }
            }
            Ok(out)
        }
        3 => Ok(decode_rans_syms(inp, pos, count)?.into_iter().map(u32::from).collect()),
        _ => Err(format!("unknown u32 stream tag: {tag}")),
    }
}

/// High-Cardinality Compressed String Dictionary (up to 32,768 unique strings):
/// Sorts unique strings lexicographically, compresses the dictionary via MDL between
/// `StrPrefixRans` and `Front-Coding (LCP) + LZ77 + 4-way rANS`, and encodes row IDs
/// via MDL between direct lex IDs and frequency-ranked `RankU32` (with BitClassRans + RLE).
pub fn encode_str_compressed_dict(fs: &FlatStr, out: &mut Vec<u8>) -> Result<usize, String> {
    let n = fs.len();
    if n < 64 {
        return Err("too few rows for compressed dict".into());
    }
    let max_dict = (n * 3 / 5).min(32_768);
    let mut map: FxHashMap<&[u8], u32> = FxHashMap::with_capacity_and_hasher(1024, FxBuild::default());
    let mut uniq_slices: Vec<&[u8]> = Vec::with_capacity(1024);
    let mut freqs: Vec<u32> = Vec::with_capacity(1024);
    let mut raw_ids: Vec<u32> = Vec::with_capacity(n);

    for i in 0..n {
        let sb = fs.get_bytes(i);
        if let Some(&id) = map.get(sb) {
            freqs[id as usize] += 1;
            raw_ids.push(id);
        } else {
            if uniq_slices.len() >= max_dict {
                return Err("cardinality exceeds compressed dict cap".into());
            }
            let id = uniq_slices.len() as u32;
            uniq_slices.push(sb);
            freqs.push(1);
            map.insert(sb, id);
            raw_ids.push(id);
        }
    }
    let k = uniq_slices.len();
    if k < 2 {
        return Err("trivial dictionary".into());
    }

    // Sort unique strings lexicographically for maximum prefix sharing & LZ77 locality
    let mut lex_order: Vec<u32> = (0..k as u32).collect();
    lex_order.sort_unstable_by(|&a, &b| uniq_slices[a as usize].cmp(uniq_slices[b as usize]));

    let total_dict_bytes: usize = uniq_slices.iter().map(|s| s.len()).sum();
    let mut dict_lex = FlatStr::with_capacity(k, total_dict_bytes);
    let mut orig_to_lex = vec![0u32; k];
    for (lex_i, &orig_id) in lex_order.iter().enumerate() {
        orig_to_lex[orig_id as usize] = lex_i as u32;
        dict_lex.bytes.extend_from_slice(uniq_slices[orig_id as usize]);
        dict_lex.offsets.push(dict_lex.bytes.len() as i32);
    }

    // Dictionary Compression Candidate 0: StrPrefixRans on sorted dict_lex
    let mut dict_mode = 0u8;
    let mut best_dbuf = Vec::new();
    encode_str_prefix_rans(&dict_lex, &mut best_dbuf);

    // Dictionary Compression Candidate 1: Front-Coding (LCP) + LZ77 + 4-way rANS on suffixes
    if total_dict_bytes >= 256 {
        let mut lcps = Vec::with_capacity(k);
        let mut suffix_fs = FlatStr::with_capacity(k, total_dict_bytes);
        lcps.push(0u32);
        let first_s = dict_lex.get_bytes(0);
        suffix_fs.bytes.extend_from_slice(first_s);
        suffix_fs.offsets.push(suffix_fs.bytes.len() as i32);
        for i in 1..k {
            let prev = dict_lex.get_bytes(i - 1);
            let cur = dict_lex.get_bytes(i);
            let mut l = prev.iter().zip(cur).take_while(|(a, b)| a == b).count();
            while l > 0 && l < cur.len() && (cur[l] & 0xC0) == 0x80 {
                l -= 1;
            }
            lcps.push(l as u32);
            suffix_fs.bytes.extend_from_slice(&cur[l..]);
            suffix_fs.offsets.push(suffix_fs.bytes.len() as i32);
        }
        let mut b1 = Vec::new();
        encode_rank_u32_stream(&lcps, &mut b1);
        if encode_str_lz_rans(&suffix_fs, &mut b1).is_ok() && b1.len() < best_dbuf.len() {
            dict_mode = 1;
            best_dbuf = b1;
        }
    }

    // Row-ID Compression: MDL between direct lex IDs (mode 0) vs freq-ranked IDs + perm (mode 1)
    let ids_lex: Vec<u32> = raw_ids.iter().map(|&id| orig_to_lex[id as usize]).collect();
    let mut id_mode = 0u8;
    let mut best_ibuf = Vec::new();
    encode_rank_u32_stream(&ids_lex, &mut best_ibuf);

    let mut rank_to_lex: Vec<u32> = (0..k as u32).collect();
    rank_to_lex.sort_unstable_by(|&a, &b| {
        freqs[lex_order[b as usize] as usize]
            .cmp(&freqs[lex_order[a as usize] as usize])
            .then_with(|| a.cmp(&b))
    });
    let mut lex_to_rank = vec![0u32; k];
    for (r, &li) in rank_to_lex.iter().enumerate() {
        lex_to_rank[li as usize] = r as u32;
    }
    let ids_freq: Vec<u32> = ids_lex.iter().map(|&li| lex_to_rank[li as usize]).collect();
    let mut ibuf_freq = Vec::new();
    encode_bitpack_u32(&rank_to_lex, &mut ibuf_freq);
    encode_rank_u32_stream(&ids_freq, &mut ibuf_freq);
    if ibuf_freq.len() < best_ibuf.len() {
        id_mode = 1;
        best_ibuf = ibuf_freq;
    }

    write_uvarint(out, k as u64);
    out.push(dict_mode);
    out.extend_from_slice(&best_dbuf);
    out.push(id_mode);
    out.extend_from_slice(&best_ibuf);
    Ok(k)
}

pub fn decode_str_compressed_dict(inp: &[u8], pos: &mut usize, count: usize) -> Result<(FlatStr, usize), String> {
    let k = read_uvarint(inp, pos)? as usize;
    if k == 0 || *pos >= inp.len() {
        return Err("invalid StrCompressedDict header".into());
    }
    let dict_mode = inp[*pos];
    *pos += 1;

    let dict_lex = match dict_mode {
        0 => decode_str_prefix_rans(inp, pos, k)?,
        1 => {
            let lcps = decode_rank_u32_stream(inp, pos, k)?;
            let suffix_fs = decode_str_lz_rans(inp, pos, k)?;
            let est_bytes = suffix_fs.bytes.len() + lcps.iter().map(|&l| l as usize).sum::<usize>();
            let mut d = FlatStr::with_capacity(k, est_bytes);
            let mut prev_start = 0usize;
            for (i, &lcp_u32) in lcps.iter().enumerate() {
                let lcp = lcp_u32 as usize;
                let cur_start = d.bytes.len();
                if lcp > 0 {
                    if i == 0 || prev_start + lcp > cur_start {
                        return Err("invalid front-coding LCP in StrCompressedDict".into());
                    }
                    d.bytes.extend_from_within(prev_start..prev_start + lcp);
                }
                d.bytes.extend_from_slice(suffix_fs.get_bytes(i));
                d.offsets.push(d.bytes.len() as i32);
                prev_start = cur_start;
            }
            d
        }
        _ => return Err(format!("unknown StrCompressedDict dict_mode: {dict_mode}")),
    };

    if *pos >= inp.len() {
        return Err("unexpected EOF before StrCompressedDict id_mode".into());
    }
    let id_mode = inp[*pos];
    *pos += 1;

    let ids: Vec<u32> = match id_mode {
        0 => decode_rank_u32_stream(inp, pos, count)?,
        1 => {
            let rank_to_lex = decode_bitpack_u32(inp, pos, k)?;
            let freq_ids = decode_rank_u32_stream(inp, pos, count)?;
            let mut mapped = Vec::with_capacity(count);
            for r in freq_ids {
                mapped.push(*rank_to_lex.get(r as usize).ok_or("StrCompressedDict rank OOB")?);
            }
            mapped
        }
        _ => return Err(format!("unknown StrCompressedDict id_mode: {id_mode}")),
    };

    let mut total_b = 0usize;
    for &id in &ids {
        let idx = id as usize;
        if idx >= k {
            return Err("StrCompressedDict lex id OOB".into());
        }
        total_b += (dict_lex.offsets[idx + 1] - dict_lex.offsets[idx]) as usize;
    }
    let mut out_fs = FlatStr::with_capacity(count, total_b);
    for &id in &ids {
        out_fs.bytes.extend_from_slice(dict_lex.get_bytes(id as usize));
        out_fs.offsets.push(out_fs.bytes.len() as i32);
    }
    Ok((out_fs, k))
}

fn crc32c_tables() -> &'static [[u32; 256]; 8] {
    static TABLES: std::sync::OnceLock<[[u32; 256]; 8]> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        let mut t = [[0u32; 256]; 8];
        for (i, slot) in t[0].iter_mut().enumerate() {
            let mut crc = i as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0x82F6_3B78 & mask);
            }
            *slot = crc;
        }
        for i in 0..256 {
            let mut c = t[0][i];
            for k in 1..8 {
                c = t[0][(c & 0xFF) as usize] ^ (c >> 8);
                t[k][i] = c;
            }
        }
        t
    })
}

/// Hardware-friendly Slicing-by-8 Castagnoli CRC-32C (0x82F6_3B78).
pub fn crc32c(data: &[u8]) -> u32 {
    let t = crc32c_tables();
    let mut crc = !0u32;
    let (chunks, rem) = data.as_chunks::<8>();
    for chunk in chunks {
        let lo = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) ^ crc;
        let hi = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        crc = t[7][(lo & 0xFF) as usize]
            ^ t[6][((lo >> 8) & 0xFF) as usize]
            ^ t[5][((lo >> 16) & 0xFF) as usize]
            ^ t[4][(lo >> 24) as usize]
            ^ t[3][(hi & 0xFF) as usize]
            ^ t[2][((hi >> 8) & 0xFF) as usize]
            ^ t[1][((hi >> 16) & 0xFF) as usize]
            ^ t[0][(hi >> 24) as usize];
    }
    for &b in rem {
        crc = t[0][((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fast_bitpack_extremes_and_4way_rans() {
        let extreme = vec![i64::MIN, -123456789, 0, 42, i64::MAX, -1, 1000];
        let mut b = Vec::new();
        encode_bitpack_i64(&extreme, &mut b);
        let mut p = 0;
        assert_eq!(decode_bitpack_i64(&b, &mut p, extreme.len()).unwrap(), extreme);

        for bw_max in [1i64, 15, 255, 65535, 1_000_000_000] {
            let vals: Vec<i64> = (0..1003).map(|i| (i * 37) % (bw_max + 1) - bw_max / 2).collect();
            let mut buf = Vec::new();
            encode_bitpack_i64(&vals, &mut buf);
            let mut pos = 0;
            assert_eq!(decode_bitpack_i64(&buf, &mut pos, vals.len()).unwrap(), vals);
            assert_eq!(pos, buf.len());
        }

        // Test 4-way ILP rANS across tail remainders 0, 1, 2, 3
        for n in [1000usize, 1001, 1002, 1003] {
            let syms: Vec<u8> = (0..n).map(|i| if i % 10 == 0 { 3 } else if i % 3 == 0 { 1 } else { 0 }).collect();
            let mut buf = Vec::new();
            encode_rans_syms(&syms, 4, &mut buf).unwrap();
            let mut pos = 0;
            assert_eq!(decode_rans_syms(&buf, &mut pos, n).unwrap(), syms);
            assert_eq!(pos, buf.len());
        }
    }

    #[test]
    fn test_flatstr_prefix_rans_and_slice() {
        let mut fs = FlatStr::new();
        for i in 0..1000 { fs.push_str(&format!("https://api.dasr.io/v2/users/{i:06}/events")); }
        let sl = fs.slice_rows(100, 300);
        assert_eq!(sl.len(), 200);
        assert_eq!(sl.get(0), "https://api.dasr.io/v2/users/000100/events");

        let mut buf = Vec::new();
        encode_str_prefix_rans(&fs, &mut buf);
        assert!(buf.len() < 4000);
        let mut pos = 0;
        let dec = decode_str_prefix_rans(&buf, &mut pos, fs.len()).unwrap();
        assert_eq!(dec, fs);
    }

    #[test]
    fn test_v6_bitclass_miniblock_and_lz_rans() {
        // 1. Outlier + Zipf (>256 unique) -> BitClassRans beats raw BitPack
        let mut zipf = Vec::with_capacity(4096);
        for i in 0..4096usize {
            let v = if i % 500 == 0 { 999_999_999i64 } else { ((i * 17) % 300) as i64 };
            zipf.push(v);
        }
        let mut b1 = Vec::new();
        encode_int_stream_best(&zipf, &mut b1);
        assert!(b1.len() < 5500, "BitClassRans should crush outliers+300 unique, got {}", b1.len());
        let mut p1 = 0;
        assert_eq!(decode_int_stream(&b1, &mut p1, zipf.len()).unwrap(), zipf);

        // 2. Sharp Regime Shift -> MiniBlock / BitClass beats uniform BitPack
        let regime: Vec<i64> = (0..4096).map(|i| if i < 2048 { (i % 7) as i64 - 3 } else { (i as i64 * 19) % 50000 }).collect();
        let mut b2 = Vec::new();
        encode_int_stream_best(&regime, &mut b2);
        assert!(b2.len() < 6000, "Regime shift should compress well, got {}", b2.len());
        let mut p2 = 0;
        assert_eq!(decode_int_stream(&b2, &mut p2, regime.len()).unwrap(), regime);

        // 3. StrLzRans on mixed User-Agents + overlapping RLE
        let uas = [
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Safari/605.1.15",
            "curl/8.9.1 aaaaaaaaaaaaaaaa",
        ];
        let mut fs = FlatStr::new();
        for i in 0..2000 { fs.push_str(&format!("{} build/{}", uas[i % uas.len()], 100 + (i * 13) % 900)); }
        let mut lz_b = Vec::new();
        encode_str_lz_rans(&fs, &mut lz_b).unwrap();
        assert!(lz_b.len() < 8000, "StrLzRans should crush 130KB of User-Agents to <8KB, got {}", lz_b.len());
        let mut p3 = 0;
        assert_eq!(decode_str_lz_rans(&lz_b, &mut p3, fs.len()).unwrap(), fs);
    }

    #[test]
    fn test_v7_rans_u16_and_gcd_stream_outliers() {
        // 1. 400 unique skewed symbols (>256, <=2048) -> triggers RansTableU16 (tag 7)
        let mut syms_400 = Vec::with_capacity(8192);
        for i in 0..8192usize {
            let v = if i % 2 == 0 { (i % 10) as i64 } else { (i % 400) as i64 };
            syms_400.push(v * 5 + 100);
        }
        let mut b = Vec::new();
        encode_int_stream_best(&syms_400, &mut b);
        let mut p = 0;
        assert_eq!(decode_int_stream(&b, &mut p, syms_400.len()).unwrap(), syms_400);
        assert!(b.len() < 7000, "RansTableU16 should beat 9-bit BitPack (9.2KB), got {}", b.len());

        // 2. Microsecond deltas (gcd = 1_000_000) with rare huge jump -> GcdStream(BitClassRans)
        let mut us_deltas: Vec<i64> = (0..4096).map(|i| if i % 500 == 0 { 3600 * 1_000_000 } else { ((i % 4) as i64) * 1_000_000 }).collect();
        us_deltas[10] = -2_000_000;
        let mut b2 = Vec::new();
        encode_int_stream_best(&us_deltas, &mut b2);
        let mut p2 = 0;
        assert_eq!(decode_int_stream(&b2, &mut p2, us_deltas.len()).unwrap(), us_deltas);
        assert!(b2.len() < 2500, "GcdStream should crush microsecond deltas with outliers, got {}", b2.len());
    }

    #[test]
    fn test_slicing_by_8_crc32c_exact() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        let ref_crc = |data: &[u8]| -> u32 {
            let mut c = !0u32;
            for &b in data {
                c ^= u32::from(b);
                for _ in 0..8 { c = (c >> 1) ^ (0x82F6_3B78 & (c & 1).wrapping_neg()); }
            }
            !c
        };
        let payload: Vec<u8> = (0..73u8).map(|i| i.wrapping_mul(37).wrapping_add(11)).collect();
        for len in 0..=payload.len() {
            assert_eq!(crc32c(&payload[..len]), ref_crc(&payload[..len]));
        }
    }

    #[test]
    fn test_v9_intdict_and_str_compressed_dict() {
        // 1. Simulated ClickBench UserID: 5,000 unique 64-bit hashes across 32,768 rows (skewed + clustered)
        let mut hashes = Vec::with_capacity(5000);
        let mut st = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..5000 {
            st ^= st << 13; st ^= st >> 7; st ^= st << 17;
            hashes.push(st as i64);
        }
        let mut uids = Vec::with_capacity(32768);
        for i in 0..32768usize {
            let idx = if i % 3 == 0 { (i / 4) % 40 } else { (i * 17) % 5000 };
            uids.push(hashes[idx]);
        }
        let mut b = Vec::new();
        encode_int_stream_best(&uids, &mut b);
        let mut p = 0;
        assert_eq!(decode_int_stream(&b, &mut p, uids.len()).unwrap(), uids);
        // Raw 64-bit BitPack is 262,144 B; IntDict should crush it under 100 KB!
        assert!(b.len() < 100_000, "IntDict should beat 64-bit BitPack (262KB), got {}", b.len());

        // 2. Simulated ClickBench URLs: 4,000 unique URLs across 32,768 rows
        let unique_urls: Vec<String> = (0..4000usize)
            .map(|i| format!("https://shop.example-analytics.org/catalog/category_{:02}/item_{:05}?ref=home&utm_source=search", i % 25, i))
            .collect();
        let rows: Vec<String> = (0..32768usize)
            .map(|i| {
                let idx = if i % 2 == 0 { (i / 3) % 80 } else { ((i / 2) * 13) % 4000 };
                unique_urls[idx].clone()
            })
            .collect();
        let fs = FlatStr::from_strings(&rows);
        let mut sb = Vec::new();
        let k = encode_str_compressed_dict(&fs, &mut sb).unwrap();
        assert_eq!(k, 4000);
        let mut sp = 0;
        let (dec_fs, dk) = decode_str_compressed_dict(&sb, &mut sp, fs.len()).unwrap();
        assert_eq!(dk, 4000);
        assert_eq!(dec_fs, fs);
        // Raw text is ~3.0 MB; StrCompressedDict should crush it well under 120 KB!
        assert!(sb.len() < 120_000, "StrCompressedDict should crush 3MB URLs <120KB, got {}", sb.len());

        // 3. Multi-byte UTF-8 (Cyrillic / Emoji) sharing leading UTF-8 bytes (0xD0/0xD1)
        let cyr_uniq: Vec<String> = (0..120usize)
            .map(|i| format!("??????? ?????? ? ?????? {} / ?????? ?{:03} ??", char::from_u32(0x0410 + (i % 32) as u32).unwrap(), i))
            .collect();
        let cyr_rows: Vec<String> = (0..4096usize).map(|i| cyr_uniq[i % cyr_uniq.len()].clone()).collect();
        let cfs = FlatStr::from_strings(&cyr_rows);
        let mut cb = Vec::new();
        encode_str_compressed_dict(&cfs, &mut cb).unwrap();
        let mut cp = 0;
        let (cdec, _) = decode_str_compressed_dict(&cb, &mut cp, cfs.len()).unwrap();
        assert_eq!(cdec, cfs);
    }
}
