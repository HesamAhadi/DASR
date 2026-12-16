//! DASR-Table v0.5 (DSRT v5):
//! - Zero-per-row-String-alloc `FlatStr` pipeline across Dict, CrossFD, PrefixRans & SplitToken
//! - 2-Level Recursive Multi-Delimiter `StrSplitToken` with Common Affix Stripping
//! - 4-Way ILP FlatRans + Branchless Fast BitPack + Predictive Scientific Float64
//! - Deterministic Multi-Threaded Row Groups (`std::thread::scope`) + Min/Max Zone Maps

use dasr_core::{
    crc32c, decode_bitpack_i64, decode_bitpack_u32, decode_float_sci, decode_int_stream,
    decode_str_lz_rans, decode_str_prefix_rans, decode_u32_stream, encode_bitpack_i64,
    encode_bitpack_u32, encode_float_sci_best, encode_int_stream_best, encode_str_compressed_dict, decode_str_compressed_dict, encode_str_lz_rans,
    encode_str_prefix_rans, encode_u32_stream_best,
    read_svarint, read_uvarint, try_lift_float_decimal, unlift_float_decimal, write_svarint,
    write_uvarint, zigzag_decode, Column, ColumnData, FlatStr, LogicalType, Table,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
struct FxHasher(u64);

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

type FxBuild = BuildHasherDefault<FxHasher>;
type FxHashMap<K, V> = HashMap<K, V, FxBuild>;

struct IntKeyIndex {
    keys: Vec<i64>,
    ids: Vec<u16>,
}

struct StrKeyIndex {
    dict: FlatStr,
    ids: Vec<u16>,
}

fn build_int_key_index(vals: &[i64]) -> Option<IntKeyIndex> {
    let n = vals.len();
    if n < 32 { return None; }
    let (mut mn, mut mx) = (vals[0], vals[0]);
    for &v in &vals[1..] {
        if v < mn { mn = v; }
        if v > mx { mx = v; }
    }
    if mn == mx { return None; }
    let span = (mx as u64).wrapping_sub(mn as u64);
    let min_u = mn as u64;
    if span < 8192 {
        let mut seen = vec![u16::MAX; (span as usize) + 1];
        let mut uniq = 0usize;
        for &v in vals {
            let off = (v as u64).wrapping_sub(min_u) as usize;
            if seen[off] == u16::MAX {
                uniq += 1;
                if uniq > 2048 { return None; }
                seen[off] = 0;
            }
        }
        if uniq < 2 { return None; }
        let mut keys = Vec::with_capacity(uniq);
        for (off, slot) in seen.iter_mut().enumerate() {
            if *slot != u16::MAX {
                *slot = keys.len() as u16;
                keys.push(min_u.wrapping_add(off as u64) as i64);
            }
        }
        let ids: Vec<u16> = vals.iter().map(|&v| seen[(v as u64).wrapping_sub(min_u) as usize]).collect();
        return Some(IntKeyIndex { keys, ids });
    }
    let mut map: FxHashMap<i64, u16> = FxHashMap::with_capacity_and_hasher(256, FxBuild::default());
    for &v in vals {
        if !map.contains_key(&v) {
            if map.len() >= 2048 { return None; }
            map.insert(v, 0);
        }
    }
    if map.len() < 2 { return None; }
    let mut keys: Vec<i64> = map.keys().copied().collect();
    keys.sort_unstable();
    for (idx, &k) in keys.iter().enumerate() {
        map.insert(k, idx as u16);
    }
    let ids: Vec<u16> = vals.iter().map(|v| map[v]).collect();
    Some(IntKeyIndex { keys, ids })
}

fn build_str_key_index(vals: &FlatStr) -> Option<StrKeyIndex> {
    let n = vals.len();
    if n < 32 { return None; }
    let mut map: FxHashMap<&[u8], u16> = FxHashMap::with_capacity_and_hasher(128, FxBuild::default());
    let mut dict = FlatStr::new();
    let mut ids = Vec::with_capacity(n);
    for i in 0..n {
        let sb = vals.get_bytes(i);
        let id = if let Some(&ex) = map.get(sb) {
            ex
        } else {
            if dict.len() >= 2048 { return None; }
            let nid = dict.len() as u16;
            dict.bytes.extend_from_slice(sb);
            dict.offsets.push(dict.bytes.len() as i32);
            map.insert(sb, nid);
            nid
        };
        ids.push(id);
    }
    if dict.len() < 2 { return None; }
    Some(StrKeyIndex { dict, ids })
}
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

pub const MAGIC: &[u8; 4] = b"DSRT";
pub const VERSION: u8 = 9;
pub const DEFAULT_ROW_GROUP_SIZE: usize = 65_536;
const MAX_DAG_DEPTH: usize = 2;

type EncodedGroup = (usize, Vec<ZoneStat>, Vec<u8>);
type IndexedEncodedGroup = (usize, usize, Vec<ZoneStat>, Vec<u8>);
type DecodedGroup = (Vec<Option<Column>>, Vec<ColumnStats>);
type IndexedDecodedGroup = (usize, Vec<Option<Column>>, Vec<ColumnStats>);
type BaseColResult = (usize, Option<u8>, Option<Vec<i64>>, (ChartId, Vec<u8>));
type LayerColResult = (usize, Column, Option<Vec<i64>>, ColumnStats);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ChartId {
    IntStream = 0,
    DeltaStream = 1,
    AffineStream = 2,
    CrossLinear = 3,
    CrossLinear2 = 4,
    CrossMul = 5,
    CrossLookupIntToInt = 7,
    CrossLookupStrToInt = 8,
    DictStream = 10,
    CrossLookupStr = 11,
    StrPrefixRans = 12,
    StrSplitToken = 13,
    StrLzRans = 14,
    CrossLookupIntToStr = 15,
    FloatSci = 20,
    StrCompressedDict = 21,
}

impl ChartId {
    pub fn name(self) -> &'static str {
        match self {
            Self::IntStream => "IntStream(MDL)",
            Self::DeltaStream => "Delta+MDL",
            Self::AffineStream => "Affine+MDL",
            Self::CrossLinear => "CrossLin(aA+r)",
            Self::CrossLinear2 => "CrossLin2(aA+bB+r)",
            Self::CrossMul => "CrossMul(A*B+r)",
            Self::CrossLookupIntToInt => "CrossFD(I->I)",
            Self::CrossLookupStrToInt => "CrossFD(S->I)",
            Self::DictStream => "Dict+MDL",
            Self::CrossLookupStr => "CrossFD(Key->Val)",
            Self::StrPrefixRans => "StrPrefix+rANS",
            Self::StrSplitToken => "StrSplitToken",
            Self::StrLzRans => "StrLZ+rANS",
            Self::StrCompressedDict => "StrCDict+MDL",
            Self::CrossLookupIntToStr => "CrossFD(I->S)",
            Self::FloatSci => "FloatSci(Pred2)",
        }
    }

    pub fn from_u8(v: u8) -> Result<Self, String> {
        match v {
            0 => Ok(Self::IntStream),
            1 => Ok(Self::DeltaStream),
            2 => Ok(Self::AffineStream),
            3 => Ok(Self::CrossLinear),
            4 => Ok(Self::CrossLinear2),
            5 => Ok(Self::CrossMul),
            7 => Ok(Self::CrossLookupIntToInt),
            8 => Ok(Self::CrossLookupStrToInt),
            10 => Ok(Self::DictStream),
            11 => Ok(Self::CrossLookupStr),
            12 => Ok(Self::StrPrefixRans),
            13 => Ok(Self::StrSplitToken),
            14 => Ok(Self::StrLzRans),
            15 => Ok(Self::CrossLookupIntToStr),
            20 => Ok(Self::FloatSci),
            21 => Ok(Self::StrCompressedDict),
            _ => Err(format!("unknown chart id: {v}")),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EncodeOptions {
    pub row_group_size: usize,
    pub order_agnostic: bool,
    pub threads: usize,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self { row_group_size: DEFAULT_ROW_GROUP_SIZE, order_agnostic: false, threads: 0 }
    }
}

#[derive(Clone, Debug)]
pub enum ZoneBounds {
    None,
    Int64(i64, i64),
    Float64(u64, u64),
    Str(String, String),
}

#[derive(Clone, Debug)]
pub struct ZoneStat {
    pub null_count: u32,
    pub bounds: ZoneBounds,
}

#[derive(Clone, Debug)]
pub enum Predicate {
    IntRange { col: String, min: i64, max: i64 },
    FloatRange { col: String, min: f64, max: f64 },
    StrEq { col: String, value: String },
}

#[derive(Clone, Copy, Debug)]
pub struct FilterStats {
    pub total_groups: usize,
    pub skipped_groups: usize,
    pub scanned_groups: usize,
    pub matched_rows: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaField {
    pub name: String,
    pub type_tag: u8,
    pub logical_type: LogicalType,
    pub tz: String,
}

#[derive(Clone, Copy, Debug)]
pub struct DiskReadStats {
    pub file_size: u64,
    pub bytes_read: u64,
    pub total_groups: usize,
    pub skipped_groups: usize,
    pub cols_read: usize,
    pub total_cols: usize,
}

#[derive(Clone, Debug)]
pub struct ColumnStats {
    pub name: String,
    pub chart: ChartId,
    pub bytes: usize,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct InspectReport {
    pub num_rows: usize,
    pub num_groups: usize,
    pub order_agnostic: bool,
    pub total_bytes: usize,
    pub first_group_cols: Vec<ColumnStats>,
}

fn compute_zone_stat(col: &Column) -> ZoneStat {
    let n = col.data.len();
    let null_count = col.nulls.as_ref().map(|nm| nm.iter().filter(|&&b| b).count() as u32).unwrap_or(0);
    if null_count as usize == n {
        return ZoneStat { null_count, bounds: ZoneBounds::None };
    }
    let bounds = match &col.data {
        ColumnData::Int64(v) => {
            let (mut mn, mut mx) = (i64::MAX, i64::MIN);
            for (i, &x) in v.iter().enumerate() {
                if col.nulls.as_ref().is_some_and(|nm| nm[i]) { continue; }
                if x < mn { mn = x; }
                if x > mx { mx = x; }
            }
            ZoneBounds::Int64(mn, mx)
        }
        ColumnData::Float64(v) => {
            let (mut mn, mut mx, mut has_nan) = (f64::INFINITY, f64::NEG_INFINITY, false);
            for (i, &b) in v.iter().enumerate() {
                if col.nulls.as_ref().is_some_and(|nm| nm[i]) { continue; }
                let f = f64::from_bits(b);
                if f.is_nan() { has_nan = true; break; }
                if f < mn { mn = f; }
                if f > mx { mx = f; }
            }
            if has_nan { ZoneBounds::None } else { ZoneBounds::Float64(mn.to_bits(), mx.to_bits()) }
        }
        ColumnData::Str(fs) => {
            let (mut mn, mut mx): (Option<&[u8]>, Option<&[u8]>) = (None, None);
            for i in 0..fs.len() {
                if col.nulls.as_ref().is_some_and(|nm| nm[i]) { continue; }
                let st = fs.get_bytes(i);
                if mn.is_none_or(|m| st < m) { mn = Some(st); }
                if mx.is_none_or(|m| st > m) { mx = Some(st); }
            }
            match (mn, mx) {
                (Some(a), Some(b)) if a.len() <= 64 && b.len() <= 64 => ZoneBounds::Str(
                    std::str::from_utf8(a).unwrap_or("").to_string(),
                    std::str::from_utf8(b).unwrap_or("").to_string(),
                ),
                _ => ZoneBounds::None,
            }
        }
    };
    ZoneStat { null_count, bounds }
}

// ============================================================================
// Zero-Alloc FlatStr Dictionary Helpers
// ============================================================================
fn write_flat_dict(dict: &FlatStr, out: &mut Vec<u8>) {
    write_uvarint(out, dict.len() as u64);
    for i in 0..dict.len() {
        let b = dict.get_bytes(i);
        write_uvarint(out, b.len() as u64);
        out.extend_from_slice(b);
    }
}

fn read_flat_dict(inp: &[u8], pos: &mut usize) -> Result<FlatStr, String> {
    let n = read_uvarint(inp, pos)? as usize;
    let mut dict = FlatStr::with_capacity(n, n * 8);
    for _ in 0..n {
        let slen = read_uvarint(inp, pos)? as usize;
        if *pos + slen > inp.len() { return Err("unexpected EOF in str dict".into()); }
        dict.bytes.extend_from_slice(&inp[*pos..*pos + slen]);
        dict.offsets.push(dict.bytes.len() as i32);
        *pos += slen;
    }
    std::str::from_utf8(&dict.bytes).map_err(|e| e.to_string())?;
    Ok(dict)
}

fn build_flat_dict(vals: &FlatStr) -> (FlatStr, Vec<u32>) {
    let n = vals.len();
    let mut map: FxHashMap<&[u8], u32> = FxHashMap::default();
    let mut dict = FlatStr::new();
    let mut ids: Vec<u32> = Vec::with_capacity(n);
    for i in 0..n {
        let sb = vals.get_bytes(i);
        let id = if let Some(&ex) = map.get(sb) {
            ex
        } else {
            let nid = dict.len() as u32;
            dict.bytes.extend_from_slice(sb);
            dict.offsets.push(dict.bytes.len() as i32);
            map.insert(sb, nid);
            nid
        };
        ids.push(id);
    }
    (dict, ids)
}

fn encode_dict_only(vals: &FlatStr) -> Vec<u8> {
    let (dict, ids) = build_flat_dict(vals);
    let mut b = Vec::new();
    write_flat_dict(&dict, &mut b);
    let _ = encode_u32_stream_best(&ids, &mut b);
    b
}

fn decode_dict_to_flatstr(dict: &FlatStr, ids: &[u32]) -> Result<FlatStr, String> {
    let dlen = dict.len();
    let avg = (dict.bytes.len() / dlen.max(1)).max(4);
    let mut out = FlatStr::with_capacity(ids.len(), ids.len() * avg);
    for &id in ids {
        let idx = id as usize;
        if idx >= dlen { return Err("dict id out of bounds".into()); }
        out.bytes.extend_from_slice(dict.get_bytes(idx));
        out.offsets.push(out.bytes.len() as i32);
    }
    Ok(out)
}

#[inline]
fn push_i64_ascii(val: i64, pad_w: usize, out: &mut Vec<u8>) {
    let mut buf = [0u8; 24];
    let mut pos = buf.len();
    let neg = val < 0;
    let mut u = val.unsigned_abs();
    loop {
        pos -= 1;
        buf[pos] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 { break; }
    }
    if pad_w > 0 && !neg {
        let digits = buf.len() - pos;
        for _ in digits..pad_w {
            out.push(b'0');
        }
    } else if neg {
        pos -= 1;
        buf[pos] = b'-';
    }
    out.extend_from_slice(&buf[pos..]);
}

// ============================================================================
// Integer Base Encoders / Decoders
// ============================================================================
fn encode_int_base(vals: &[i64]) -> (ChartId, Vec<u8>) {
    let n = vals.len();
    let mut best_id = ChartId::IntStream;
    let mut best = Vec::new();
    encode_int_stream_best(vals, &mut best);

    if n >= 2 {
        let mut deltas = Vec::with_capacity(n - 1);
        let mut ok = true;
        for i in 1..n {
            if let Some(d) = vals[i].checked_sub(vals[i - 1]) { deltas.push(d); } else { ok = false; break; }
        }
        if ok {
            let mut b = Vec::new();
            write_svarint(&mut b, vals[0]);
            encode_int_stream_best(&deltas, &mut b);
            if b.len() < best.len() { best_id = ChartId::DeltaStream; best = b; }
        }
    }

    if n >= 4 {
        let slope = ((i128::from(vals[n - 1]) - i128::from(vals[0])) / (n as i128 - 1)) as i64;
        if slope != 0 {
            let mut res = Vec::with_capacity(n);
            let mut ok = true;
            for (i, &v) in vals.iter().enumerate() {
                let pred = i128::from(vals[0]) + i128::from(slope) * (i as i128);
                if let Ok(r) = i64::try_from(i128::from(v) - pred) { res.push(r); } else { ok = false; break; }
            }
            if ok {
                let mut b = Vec::new();
                write_svarint(&mut b, vals[0]);
                write_svarint(&mut b, slope);
                encode_int_stream_best(&res, &mut b);
                if b.len() < best.len() { best_id = ChartId::AffineStream; best = b; }
            }
        }
    }
    (best_id, best)
}

fn decode_int_base_tagged(cid: ChartId, inp: &[u8], pos: &mut usize, nrows: usize) -> Result<Vec<i64>, String> {
    match cid {
        ChartId::IntStream => decode_int_stream(inp, pos, nrows),
        ChartId::DeltaStream => {
            let first = read_svarint(inp, pos)?;
            let deltas = decode_int_stream(inp, pos, nrows - 1)?;
            let mut v = Vec::with_capacity(nrows);
            v.push(first);
            let mut cur = first;
            for d in deltas { cur += d; v.push(cur); }
            Ok(v)
        }
        ChartId::AffineStream => {
            let x0 = read_svarint(inp, pos)?;
            let slope = read_svarint(inp, pos)?;
            let res = decode_int_stream(inp, pos, nrows)?;
            Ok(res.into_iter().enumerate().map(|(i, r)| {
                (i128::from(x0) + i128::from(slope) * (i as i128) + i128::from(r)) as i64
            }).collect())
        }
        _ => Err("unexpected base int chart".into()),
    }
}

// ============================================================================
// 2-Level Recursive Multi-Delimiter StrSplitToken with Common Affix Stripping
// Sub-column tags:
//   0: ConstStr
//   1: DictStream
//   2: StrPrefixRans
//   3: ExactInt (zero-alloc stack digit formatting)
//   4: Nested StrSplitToken (depth < 2)
// ============================================================================
fn common_affix_bytes(vals: &FlatStr) -> (&[u8], &[u8]) {
    let n = vals.len();
    if n == 0 { return (&[], &[]); }
    let first = vals.get_bytes(0);
    let mut pref = first.len();
    for i in 1..n {
        let s = vals.get_bytes(i);
        pref = pref.min(s.len());
        let mut k = 0;
        while k < pref && first[k] == s[k] { k += 1; }
        pref = k;
        if pref == 0 { break; }
    }
    // Never split a UTF-8 multi-byte character
    while pref > 0 && (first[pref] & 0xC0) == 0x80 { pref -= 1; }

    let mut suff = first.len() - pref;
    for i in 1..n {
        let s = vals.get_bytes(i);
        let avail = s.len() - pref;
        suff = suff.min(avail);
        let mut k = 0;
        while k < suff && first[first.len() - 1 - k] == s[s.len() - 1 - k] { k += 1; }
        suff = k;
        if suff == 0 { break; }
    }
    while suff > 0 && (first[first.len() - suff] & 0xC0) == 0x80 { suff -= 1; }

    (&first[..pref], &first[first.len() - suff..])
}

fn try_parse_flat_int(col: &FlatStr) -> Option<(u8, Vec<i64>)> {
    let n = col.len();
    if n == 0 { return None; }
    let b0 = col.get_bytes(0);
    let first_len = b0.len();
    if (2..=18).contains(&first_len) && b0.iter().all(u8::is_ascii_digit) {
        let mut out = Vec::with_capacity(n);
        let mut ok = true;
        for i in 0..n {
            let b = col.get_bytes(i);
            if b.len() != first_len { ok = false; break; }
            let mut v = 0i64;
            for &ch in b {
                if !ch.is_ascii_digit() { ok = false; break; }
                v = v * 10 + i64::from(ch - b'0');
            }
            if !ok { break; }
            out.push(v);
        }
        if ok { return Some((first_len as u8, out)); }
    }

    // Canonical exact i64 (no leading zeros except "0")
    let parse_canon = |b: &[u8]| -> Option<i64> {
        if b.is_empty() || b.len() > 19 { return None; }
        let (neg, digits) = if b[0] == b'-' { (true, &b[1..]) } else { (false, b) };
        if digits.is_empty() || (digits.len() > 1 && digits[0] == b'0') { return None; }
        if neg && digits == b"0" { return None; }
        if !digits.iter().all(u8::is_ascii_digit) { return None; }
        std::str::from_utf8(b).ok()?.parse::<i64>().ok()
    };

    if (0..n.min(64)).all(|i| parse_canon(col.get_bytes(i)).is_some()) {
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            out.push(parse_canon(col.get_bytes(i))?);
        }
        return Some((0, out));
    }
    None
}

fn try_encode_str_split_token(vals: &FlatStr, current_best_len: usize, depth: u8) -> Option<Vec<u8>> {
    let n = vals.len();
    if n < 32 { return None; }

    // Strip common prefix & suffix first (exposes clean numeric & delimited cores like ISO-TS & URLs!)
    let (cpref, csuff) = common_affix_bytes(vals);
    let has_affix = !cpref.is_empty() || !csuff.is_empty();
    let core_owned;
    let work: &FlatStr = if has_affix {
        let mut stripped = FlatStr::with_capacity(n, vals.bytes.len().saturating_sub(n * (cpref.len() + csuff.len())));
        for i in 0..n {
            let b = vals.get_bytes(i);
            stripped.bytes.extend_from_slice(&b[cpref.len()..b.len() - csuff.len()]);
            stripped.offsets.push(stripped.bytes.len() as i32);
        }
        core_owned = stripped;
        &core_owned
    } else {
        vals
    };

    let sample = n.min(128);
    let delims = *b"/-:@._ T";
    let mut cand_delims: Vec<(usize, u8, usize)> = Vec::new();
    for &d in &delims {
        let mut k_counts: BTreeMap<usize, usize> = BTreeMap::new();
        let mut non_empty = 0usize;
        for i in 0..sample {
            let sb = work.get_bytes(i);
            if sb.is_empty() { continue; }
            non_empty += 1;
            let k = sb.iter().filter(|&&b| b == d).count() + 1;
            if (2..=12).contains(&k) { *k_counts.entry(k).or_insert(0) += 1; }
        }
        if non_empty < 16 { continue; }
        if let Some((&best_k, &cnt)) = k_counts.iter().max_by_key(|&(_, &c)| c) {
            if cnt * 10 >= non_empty * 9 {
                cand_delims.push((best_k * cnt, d, best_k));
            }
        }
    }

    let mut best_buf: Option<Vec<u8>> = None;
    let mut best_sz = current_best_len;

    // Special fast case: pure common affix around an ExactInt (e.g. "user_001234.json" or "456Z")
    if has_affix {
        if let Some((pad_w, ivals)) = try_parse_flat_int(work) {
            let (icid, ibuf) = encode_int_base(&ivals);
            let mut out = Vec::new();
            write_uvarint(&mut out, cpref.len() as u64);
            out.extend_from_slice(cpref);
            write_uvarint(&mut out, csuff.len() as u64);
            out.extend_from_slice(csuff);
            out.push(0); // delim unused for k=1
            out.push(1); // k=1
            out.push(3); // ExactInt
            out.push(pad_w);
            out.push(icid as u8);
            write_uvarint(&mut out, ibuf.len() as u64);
            out.extend_from_slice(&ibuf);
            write_uvarint(&mut out, 0); // 0 exceptions
            if out.len() < best_sz {
                best_sz = out.len();
                best_buf = Some(out);
            }
        }
    }

    if cand_delims.is_empty() {
        return best_buf;
    }
    cand_delims.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));

    for &(_, delim, k) in cand_delims.iter().take(2) {
        let mut first_valid: Option<Vec<Vec<u8>>> = None;
        for i in 0..sample {
            let sb = work.get_bytes(i);
            if sb.iter().filter(|&&b| b == delim).count() + 1 == k {
                first_valid = Some(sb.split(|&b| b == delim).map(|s| s.to_vec()).collect());
                break;
            }
        }
        let Some(tmpl) = first_valid else { continue };

        let mut parts: Vec<FlatStr> = (0..k).map(|_| FlatStr::with_capacity(n, n * 4)).collect();
        let mut exc_pos: Vec<i64> = Vec::new();
        let mut exc_val = FlatStr::new();
        let mut too_many_exc = false;

        for i in 0..n {
            let sb = work.get_bytes(i);
            if sb.iter().filter(|&&b| b == delim).count() + 1 == k {
                for (p_idx, tok) in sb.split(|&b| b == delim).enumerate() {
                    let p = &mut parts[p_idx];
                    p.bytes.extend_from_slice(tok);
                    p.offsets.push(p.bytes.len() as i32);
                }
            } else {
                exc_pos.push(i as i64);
                exc_val.bytes.extend_from_slice(sb);
                exc_val.offsets.push(exc_val.bytes.len() as i32);
                for (p_idx, t) in tmpl.iter().enumerate() {
                    let p = &mut parts[p_idx];
                    p.bytes.extend_from_slice(t);
                    p.offsets.push(p.bytes.len() as i32);
                }
                if exc_pos.len() * 8 >= n { too_many_exc = true; break; }
            }
        }
        if too_many_exc { continue; }

        let mut out = Vec::new();
        write_uvarint(&mut out, cpref.len() as u64);
        out.extend_from_slice(cpref);
        write_uvarint(&mut out, csuff.len() as u64);
        out.extend_from_slice(csuff);
        out.push(delim);
        out.push(k as u8);

        for pcol in &parts {
            let b0 = pcol.get_bytes(0);
            if (1..n).all(|i| pcol.get_bytes(i) == b0) {
                out.push(0); // ConstStr
                write_uvarint(&mut out, b0.len() as u64);
                out.extend_from_slice(b0);
                continue;
            }
            if let Some((pad_w, ivals)) = try_parse_flat_int(pcol) {
                let (icid, ibuf) = encode_int_base(&ivals);
                out.push(3); // ExactInt
                out.push(pad_w);
                out.push(icid as u8);
                write_uvarint(&mut out, ibuf.len() as u64);
                out.extend_from_slice(&ibuf);
                continue;
            }
            let mut sub_tag = 2u8;
            let mut sub_buf = Vec::new();
            encode_str_prefix_rans(pcol, &mut sub_buf);

            let uniq_est: HashSet<&[u8]> = (0..n.min(256)).map(|i| pcol.get_bytes(i)).collect();
            if uniq_est.len() < 192 {
                let db = encode_dict_only(pcol);
                if db.len() < sub_buf.len() {
                    sub_tag = 1;
                    sub_buf = db;
                }
            }
            // Recursive 2nd level StrSplitToken (crushes ISO-TS "23.456", URLs, emails, etc.)!
            if depth < 1 && uniq_est.len() > 8 {
                if let Some(nested) = try_encode_str_split_token(pcol, sub_buf.len(), depth + 1) {
                    sub_tag = 4;
                    sub_buf = nested;
                }
            }

            out.push(sub_tag);
            write_uvarint(&mut out, sub_buf.len() as u64);
            out.extend_from_slice(&sub_buf);
        }

        write_uvarint(&mut out, exc_pos.len() as u64);
        if !exc_pos.is_empty() {
            let mut pd = Vec::with_capacity(exc_pos.len());
            pd.push(exc_pos[0]);
            for j in 1..exc_pos.len() { pd.push(exc_pos[j] - exc_pos[j - 1]); }
            encode_bitpack_i64(&pd, &mut out);
            encode_str_prefix_rans(&exc_val, &mut out);
        }

        if out.len() < best_sz {
            best_sz = out.len();
            best_buf = Some(out);
        }
    }

    best_buf
}

enum DecodedTokenPart {
    Const(Vec<u8>),
    Flat(FlatStr),
    Int { pad_w: usize, vals: Vec<i64> },
}

fn decode_str_split_token(inp: &[u8], pos: &mut usize, nrows: usize) -> Result<(FlatStr, String), String> {
    let plen = read_uvarint(inp, pos)? as usize;
    let cpref = &inp[*pos..*pos + plen];
    *pos += plen;
    let slen = read_uvarint(inp, pos)? as usize;
    let csuff = &inp[*pos..*pos + slen];
    *pos += slen;
    if *pos + 2 > inp.len() { return Err("truncated StrSplitToken".into()); }
    let delim = inp[*pos];
    let k = usize::from(inp[*pos + 1]);
    *pos += 2;

    let mut parts: Vec<DecodedTokenPart> = Vec::with_capacity(k);
    for _ in 0..k {
        let tag = inp[*pos];
        *pos += 1;
        let part = match tag {
            0 => {
                let l = read_uvarint(inp, pos)? as usize;
                let v = inp[*pos..*pos + l].to_vec();
                *pos += l;
                DecodedTokenPart::Const(v)
            }
            1 => {
                let clen = read_uvarint(inp, pos)? as usize;
                let sl = &inp[*pos..*pos + clen];
                *pos += clen;
                let mut sp = 0usize;
                let dict = read_flat_dict(sl, &mut sp)?;
                let ids = decode_u32_stream(sl, &mut sp, nrows)?;
                DecodedTokenPart::Flat(decode_dict_to_flatstr(&dict, &ids)?)
            }
            2 => {
                let clen = read_uvarint(inp, pos)? as usize;
                let sl = &inp[*pos..*pos + clen];
                *pos += clen;
                let mut sp = 0usize;
                DecodedTokenPart::Flat(decode_str_prefix_rans(sl, &mut sp, nrows)?)
            }
            3 => {
                let pad_w = usize::from(inp[*pos]);
                let icid = ChartId::from_u8(inp[*pos + 1])?;
                *pos += 2;
                let clen = read_uvarint(inp, pos)? as usize;
                let sl = &inp[*pos..*pos + clen];
                *pos += clen;
                let mut sp = 0usize;
                let vals = decode_int_base_tagged(icid, sl, &mut sp, nrows)?;
                DecodedTokenPart::Int { pad_w, vals }
            }
            4 => {
                let clen = read_uvarint(inp, pos)? as usize;
                let sl = &inp[*pos..*pos + clen];
                *pos += clen;
                let mut sp = 0usize;
                let (fs, _) = decode_str_split_token(sl, &mut sp, nrows)?;
                DecodedTokenPart::Flat(fs)
            }
            _ => return Err(format!("unknown StrSplitToken sub-tag: {tag}")),
        };
        parts.push(part);
    }

    let nexc = read_uvarint(inp, pos)? as usize;
    let exc_map: HashMap<usize, usize>;
    let exc_vals: FlatStr;
    if nexc > 0 {
        let pd = decode_bitpack_i64(inp, pos, nexc)?;
        exc_vals = decode_str_prefix_rans(inp, pos, nexc)?;
        let mut m = HashMap::with_capacity(nexc);
        let mut idx = 0i64;
        for (ei, d) in pd.into_iter().enumerate() {
            idx += d;
            m.insert(idx as usize, ei);
        }
        exc_map = m;
    } else {
        exc_map = HashMap::new();
        exc_vals = FlatStr::new();
    }

    let est_row_len = cpref.len() + csuff.len() + k * 6;
    let mut out = FlatStr::with_capacity(nrows, nrows * est_row_len);
    for r in 0..nrows {
        if !cpref.is_empty() { out.bytes.extend_from_slice(cpref); }
        if let Some(&ei) = exc_map.get(&r) {
            out.bytes.extend_from_slice(exc_vals.get_bytes(ei));
        } else {
            for (p_idx, part) in parts.iter().enumerate() {
                if p_idx > 0 { out.bytes.push(delim); }
                match part {
                    DecodedTokenPart::Const(b) => out.bytes.extend_from_slice(b),
                    DecodedTokenPart::Flat(fs) => out.bytes.extend_from_slice(fs.get_bytes(r)),
                    DecodedTokenPart::Int { pad_w, vals } => push_i64_ascii(vals[r], *pad_w, &mut out.bytes),
                }
            }
        }
        if !csuff.is_empty() { out.bytes.extend_from_slice(csuff); }
        out.offsets.push(out.bytes.len() as i32);
    }
    let dch = if k > 1 { delim as char } else { '*' };
    Ok((out, format!("delim='{dch}',k={k},affix={}+{},exc={nexc}", cpref.len(), csuff.len())))
}

fn encode_str_base(vals: &FlatStr) -> (ChartId, Vec<u8>) {
    let n = vals.len();
    let sample = n.min(256);
    let uniq_sample: HashSet<&[u8]> = (0..sample).map(|i| vals.get_bytes(i)).collect();

    let mut best_id = ChartId::StrPrefixRans;
    let mut best = Vec::new();
    encode_str_prefix_rans(vals, &mut best);

    if uniq_sample.len() < sample.saturating_mul(3) / 4 + 16 {
        let db = encode_dict_only(vals);
        if db.len() < best.len() {
            best_id = ChartId::DictStream;
            best = db;
        }
    }

    if uniq_sample.len() > 8 {
        if let Some(sb) = try_encode_str_split_token(vals, best.len(), 0) {
            best_id = ChartId::StrSplitToken;
            best = sb;
        }
    }

    // High-Cardinality Compressed Dictionary (<= 32,768 unique strings, lex Front-Coding/LZ77 + RankU32)
    let mut cdict_k: Option<usize> = None;
    if n >= 64 && best.len() > 256 {
        let mut cb = Vec::new();
        if let Ok(k) = encode_str_compressed_dict(vals, &mut cb) {
            cdict_k = Some(k);
            if cb.len() < best.len() {
                best_id = ChartId::StrCompressedDict;
                best = cb;
            }
        }
    }

    // Try Zstd-style LZ77 + 4-way FlatRans only when dictionary did not achieve >= 3x deduplication
    if cdict_k.is_none_or(|k| k * 3 > n) && n >= 32 && best.len() > 1024 && vals.bytes.len() >= n * 8 {
        let mut lzb = Vec::new();
        if encode_str_lz_rans(vals, &mut lzb).is_ok() && lzb.len() < best.len() {
            best_id = ChartId::StrLzRans;
            best = lzb;
        }
    }

    (best_id, best)
}

// ============================================================================
// Multi-Candidate Depth-<=2 DAG Resolution
// ============================================================================
struct CrossCandidate {
    target: usize,
    bases: Vec<usize>,
    chart: ChartId,
    buf: Vec<u8>,
    gain: usize,
}

fn dag_valid_depth(m: usize, deps: &[Vec<usize>], max_depth: usize) -> Option<Vec<usize>> {
    let mut indeg = vec![0usize; m];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); m];
    for (u, ds) in deps.iter().enumerate() {
        indeg[u] = ds.len();
        for &d in ds { adj[d].push(u); }
    }
    let mut depth = vec![0usize; m];
    let mut queue: Vec<usize> = (0..m).filter(|&i| indeg[i] == 0).collect();
    let mut order = Vec::with_capacity(m);
    let mut head = 0usize;
    while head < queue.len() {
        let u = queue[head];
        head += 1;
        order.push(u);
        for &v in &adj[u] {
            depth[v] = depth[v].max(depth[u] + 1);
            if depth[v] > max_depth { return None; }
            indeg[v] -= 1;
            if indeg[v] == 0 { queue.push(v); }
        }
    }
    if order.len() == m { Some(order) } else { None }
}

fn encode_single_base_col(ci: usize, col: &Column, n: usize) -> BaseColResult {
    match &col.data {
        ColumnData::Int64(v) => {
            let clean = if let Some(nm) = &col.nulls {
                let mut c = Vec::with_capacity(n);
                let mut prev = 0i64;
                for (&val, &is_null) in v.iter().zip(nm) {
                    if is_null { c.push(prev); } else { prev = val; c.push(val); }
                }
                c
            } else {
                v.clone()
            };
            let enc = encode_int_base(&clean);
            (ci, None, Some(clean), enc)
        }
        ColumnData::Float64(bits) => {
            if let Some((sc, lifted)) = try_lift_float_decimal(bits, col.nulls.as_deref()) {
                let enc = encode_int_base(&lifted);
                (ci, Some(sc), Some(lifted), enc)
            } else {
                let mut b = Vec::new();
                if let Some(nm) = &col.nulls {
                    let first_valid = bits.iter().zip(nm).find(|&(_, &is_n)| !is_n).map(|(&x, _)| x).unwrap_or(0);
                    let mut filled = Vec::with_capacity(n);
                    let mut prev = first_valid;
                    for (&x, &is_n) in bits.iter().zip(nm) {
                        if is_n { filled.push(prev); } else { prev = x; filled.push(x); }
                    }
                    let _ = encode_float_sci_best(&filled, &mut b);
                } else {
                    let _ = encode_float_sci_best(bits, &mut b);
                }
                (ci, None, None, (ChartId::FloatSci, b))
            }
        }
        ColumnData::Str(fs) => (ci, None, None, encode_str_base(fs)),
    }
}

#[allow(clippy::needless_range_loop)]
fn encode_row_group_mt(sub: &Table, col_threads: usize) -> Vec<u8> {
    let n = sub.num_rows;
    let m = sub.columns.len();

    let mut float_scales: Vec<Option<u8>> = vec![None; m];
    let mut int_views: Vec<Option<Vec<i64>>> = vec![None; m];
    let mut base_enc: Vec<(ChartId, Vec<u8>)> = vec![(ChartId::IntStream, Vec::new()); m];

    let nt = col_threads.min(m);
    if nt <= 1 || m <= 2 {
        for (ci, col) in sub.columns.iter().enumerate() {
            let (_, sc, iv, enc) = encode_single_base_col(ci, col, n);
            float_scales[ci] = sc;
            int_views[ci] = iv;
            base_enc[ci] = enc;
        }
    } else {
        let next_c = AtomicUsize::new(0);
        let cols_ref = &sub.columns;
        let mut buckets: Vec<Vec<BaseColResult>> = (0..nt).map(|_| Vec::new()).collect();
        std::thread::scope(|scope| {
            for bucket in &mut buckets {
                let nr = &next_c;
                scope.spawn(move || {
                    loop {
                        let ci = nr.fetch_add(1, Ordering::Relaxed);
                        if ci >= m { break; }
                        bucket.push(encode_single_base_col(ci, &cols_ref[ci], n));
                    }
                });
            }
        });
        for bucket in buckets {
            for (ci, sc, iv, enc) in bucket {
                float_scales[ci] = sc;
                int_views[ci] = iv;
                base_enc[ci] = enc;
            }
        }
    }

    let mut cands: Vec<CrossCandidate> = Vec::new();
    let sample = n.min(128);

    let int_cols: Vec<(usize, &[i64])> = int_views.iter().enumerate().filter_map(|(i, opt)| {
        opt.as_deref().map(|sl| (i, sl))
    }).collect();

    let str_cols: Vec<(usize, &FlatStr)> = sub.columns.iter().enumerate().filter_map(|(i, c)| match &c.data {
        ColumnData::Str(fs) => Some((i, fs)),
        _ => None,
    }).collect();

    let int_kidx: Vec<Option<IntKeyIndex>> = if col_threads <= 1 || int_cols.len() <= 2 {
        int_cols.iter().map(|&(_, bv)| build_int_key_index(bv)).collect()
    } else {
        let nt = col_threads.min(int_cols.len());
        let chunk_sz = int_cols.len().div_ceil(nt);
        let mut out: Vec<Option<IntKeyIndex>> = (0..int_cols.len()).map(|_| None).collect();
        let ic_ref = &int_cols;
        std::thread::scope(|scope| {
            for (blk, slice) in out.chunks_mut(chunk_sz).enumerate() {
                let start = blk * chunk_sz;
                scope.spawn(move || {
                    for (off, slot) in slice.iter_mut().enumerate() {
                        *slot = build_int_key_index(ic_ref[start + off].1);
                    }
                });
            }
        });
        out
    };
    let str_kidx: Vec<Option<StrKeyIndex>> = str_cols.iter().map(|&(_, bv)| build_str_key_index(bv)).collect();

    let eval_int_target = |idx: usize| -> Vec<CrossCandidate> {
        let mut cands: Vec<CrossCandidate> = Vec::new();
        let mut first_seen_i: Vec<(i64, u32)> = vec![(0i64, 0u32); 2048];
        let mut fs_epoch_i: u32 = 0;
        for &(ti, tv) in &int_cols[idx..=idx] {
        let base_sz = base_enc[ti].1.len();
        if base_sz <= 16 { continue; }
        let (mut tmin, mut tmax) = (i128::MAX, i128::MIN);
        for &v in tv.iter().take(sample) {
            let vi = i128::from(v);
            tmin = tmin.min(vi); tmax = tmax.max(vi);
        }
        let tspan = (tmax - tmin).unsigned_abs();
        let base_bits_est = if tspan == 0 { 0u32 } else { 128 - tspan.leading_zeros() };

        for &(bi, bv) in &int_cols {
            if bi == ti { continue; }
            let mx: i128 = bv[..sample].iter().map(|&v| i128::from(v)).sum::<i128>() / (sample.max(1) as i128);
            let my: i128 = tv[..sample].iter().map(|&v| i128::from(v)).sum::<i128>() / (sample.max(1) as i128);
            let (mut num, mut den) = (0i128, 0i128);
            for i in 0..sample {
                let dx = i128::from(bv[i]) - mx;
                let dy = i128::from(tv[i]) - my;
                num += dx * dy;
                den += dx * dx;
            }
            let mut slopes = Vec::new();
            if den > 0 {
                let a_est = (num + if num >= 0 { den / 2 } else { -den / 2 }) / den;
                if let Ok(ai) = i64::try_from(a_est) { if ai != 0 { slopes.push(ai); } }
            }
            for s in [1i64, -1i64] { if !slopes.contains(&s) { slopes.push(s); } }

            let mut best_pair: Option<Vec<u8>> = None;
            let mut best_len = base_sz;
            for a in slopes {
                let (mut rmin, mut rmax) = (i128::MAX, i128::MIN);
                for i in 0..sample {
                    let r = i128::from(tv[i]) - i128::from(a) * i128::from(bv[i]);
                    rmin = rmin.min(r); rmax = rmax.max(r);
                }
                let rspan = (rmax - rmin).unsigned_abs();
                let rbits = if rspan == 0 { 0u32 } else { 128 - rspan.leading_zeros() };
                // Fast early prune: only materialize full residual if sample bit-width actually shrinks
                if rbits >= base_bits_est { continue; }

                let mut res = Vec::with_capacity(n);
                let mut ok = true;
                for i in 0..n {
                    if let Ok(r) = i64::try_from(i128::from(tv[i]) - i128::from(a) * i128::from(bv[i])) {
                        res.push(r);
                    } else { ok = false; break; }
                }
                if ok {
                    let mut b = Vec::new();
                    write_svarint(&mut b, a);
                    encode_int_stream_best(&res, &mut b);
                    if b.len() + 2 < best_len {
                        best_len = b.len() + 2;
                        best_pair = Some(b);
                    }
                }
            }
            if let Some(buf) = best_pair {
                cands.push(CrossCandidate { target: ti, bases: vec![bi], chart: ChartId::CrossLinear, gain: base_sz - best_len, buf });
            }
        }

        // Fast O(1) 8-row strict bit-reduction gate + Top-K base selection (no constant +16/+1024 leaks!)
        let fast8 = sample.min(8);
        if base_bits_est >= 3 {
            let pair_i1_list: Vec<usize> = if int_cols.len() <= 10 {
                (0..int_cols.len()).collect()
            } else {
                let mut scored: Vec<(u128, usize)> = int_cols.iter().enumerate()
                    .filter(|&(_, &(bi, _))| bi != ti)
                    .map(|(idx, &(_, bv))| {
                        let (mut mn, mut mx) = (i128::MAX, i128::MIN);
                        for i in 0..fast8 {
                            let d = i128::from(tv[i]) - i128::from(bv[i]);
                            mn = mn.min(d); mx = mx.max(d);
                        }
                        ((mx - mn).unsigned_abs(), idx)
                    })
                    .collect();
                scored.sort_unstable();
                scored.into_iter().take(4).map(|(_, idx)| idx).collect()
            };

            for &i1 in &pair_i1_list {
                let (b1, x1) = int_cols[i1];
                if b1 == ti { continue; }
                for i2 in 0..int_cols.len() {
                    if i2 == i1 || (int_cols.len() <= 10 && i2 < i1) { continue; }
                    let (b2, x2) = int_cols[i2];
                    if b2 == ti { continue; }

                    for &(a, b_coef) in &[(1i64, 1i64), (1, -1), (-1, 1)] {
                        let (mut rmin, mut rmax) = (i128::MAX, i128::MIN);
                        for i in 0..fast8 {
                            let r = i128::from(tv[i]) - i128::from(a) * i128::from(x1[i]) - i128::from(b_coef) * i128::from(x2[i]);
                            rmin = rmin.min(r); rmax = rmax.max(r);
                        }
                        let rspan8 = (rmax - rmin).unsigned_abs();
                        let rbits8 = if rspan8 == 0 { 0u32 } else { 128 - rspan8.leading_zeros() };
                        if rspan8 != 0 && rbits8 + 1 >= base_bits_est { continue; }

                        for i in fast8..sample {
                            let r = i128::from(tv[i]) - i128::from(a) * i128::from(x1[i]) - i128::from(b_coef) * i128::from(x2[i]);
                            rmin = rmin.min(r); rmax = rmax.max(r);
                        }
                        let rspan = (rmax - rmin).unsigned_abs();
                        let rbits = if rspan == 0 { 0u32 } else { 128 - rspan.leading_zeros() };
                        if rspan != 0 && rbits + 1 >= base_bits_est { continue; }

                        let mut res = Vec::with_capacity(n);
                        let mut ok = true;
                        for i in 0..n {
                            let r128 = i128::from(tv[i]) - i128::from(a) * i128::from(x1[i]) - i128::from(b_coef) * i128::from(x2[i]);
                            if let Ok(r) = i64::try_from(r128) { res.push(r); } else { ok = false; break; }
                        }
                        if ok {
                            let mut b = Vec::new();
                            write_svarint(&mut b, a);
                            write_svarint(&mut b, b_coef);
                            encode_int_stream_best(&res, &mut b);
                            if b.len() + 3 < base_sz {
                                cands.push(CrossCandidate { target: ti, bases: vec![b1, b2], chart: ChartId::CrossLinear2, gain: base_sz - (b.len() + 3), buf: b });
                            }
                        }
                    }

                    // CrossMul: strict residual bit-width reduction (eliminates +1024 false-positive flood!)
                    let (mut mmin, mut mmax) = (i128::MAX, i128::MIN);
                    for i in 0..fast8 {
                        let r = i128::from(tv[i]) - i128::from(x1[i]) * i128::from(x2[i]);
                        mmin = mmin.min(r); mmax = mmax.max(r);
                    }
                    let mspan8 = (mmax - mmin).unsigned_abs();
                    let mbits8 = if mspan8 == 0 { 0u32 } else { 128 - mspan8.leading_zeros() };
                    if mspan8 == 0 || mbits8 + 2 < base_bits_est {
                        for i in fast8..sample.min(64) {
                            let r = i128::from(tv[i]) - i128::from(x1[i]) * i128::from(x2[i]);
                            mmin = mmin.min(r); mmax = mmax.max(r);
                        }
                        let mspan = (mmax - mmin).unsigned_abs();
                        let mbits = if mspan == 0 { 0u32 } else { 128 - mspan.leading_zeros() };
                        if mspan == 0 || mbits + 2 < base_bits_est {
                            let mut res = Vec::with_capacity(n);
                            let mut ok = true;
                            for i in 0..n {
                                let r128 = i128::from(tv[i]) - i128::from(x1[i]) * i128::from(x2[i]);
                                if let Ok(r) = i64::try_from(r128) { res.push(r); } else { ok = false; break; }
                            }
                            if ok {
                                let mut b = Vec::new();
                                encode_int_stream_best(&res, &mut b);
                                if b.len() + 3 < base_sz {
                                    cands.push(CrossCandidate { target: ti, bases: vec![b1, b2], chart: ChartId::CrossMul, gain: base_sz - (b.len() + 3), buf: b });
                                }
                            }
                        }
                    }
                }
            }
        }

        // Fast O(n) Cross-Type FD: compute unconditioned target mode-miss rate once on 512-row sample
        let fd_step = (n / 512).max(1);
        let mut t_cnt: FxHashMap<i64, usize> = FxHashMap::with_capacity_and_hasher(64, FxBuild::default());
        let mut t_samp = 0usize;
        for i in (0..n).step_by(fd_step).take(512) {
            *t_cnt.entry(tv[i]).or_insert(0) += 1;
            t_samp += 1;
        }
        let t_mode_c = t_cnt.into_values().max().unwrap_or(0);
        let t_miss_rate = t_samp.saturating_sub(t_mode_c); // misses per t_samp rows if predicting constant

        for (b_pos, &(bi, _)) in int_cols.iter().enumerate() {
            if bi == ti { continue; }
            let Some(kidx) = &int_kidx[b_pos] else { continue; };
            let k = kidx.keys.len();
            if k * 2 >= base_sz { continue; }

            fs_epoch_i = fs_epoch_i.wrapping_add(1);
            if fs_epoch_i == 0 { first_seen_i.fill((0, 0)); fs_epoch_i = 1; }
            let (mut repeats, mut matches) = (0usize, 0usize);
            for i in (0..n).step_by(fd_step).take(512) {
                let kid = usize::from(kidx.ids[i]);
                let (fv, ep) = first_seen_i[kid];
                if ep != fs_epoch_i {
                    first_seen_i[kid] = (tv[i], fs_epoch_i);
                } else {
                    repeats += 1;
                    if fv == tv[i] { matches += 1; }
                }
            }
            if repeats < 16 || matches * 10 < repeats * 8 { continue; }
            // Must genuinely reduce miss rate by >= 25% vs predicting constant mode!
            let fd_miss = repeats - matches;
            if t_miss_rate == 0 || fd_miss * t_samp * 4 > t_miss_rate * repeats * 3 { continue; }

            let mut cand = vec![0i64; k];
            let mut cnt = vec![0u32; k];
            for (&kid_u16, &v) in kidx.ids.iter().zip(tv) {
                let kid = usize::from(kid_u16);
                if cnt[kid] == 0 {
                    cand[kid] = v;
                    cnt[kid] = 1;
                } else if cand[kid] == v {
                    cnt[kid] += 1;
                } else {
                    cnt[kid] -= 1;
                }
            }
            let mut exc_pos = Vec::new();
            let mut exc_val = Vec::new();
            for (i, (&kid_u16, &v)) in kidx.ids.iter().zip(tv).enumerate() {
                if cand[usize::from(kid_u16)] != v {
                    exc_pos.push(i as i64);
                    exc_val.push(v);
                    if exc_pos.len() * 4 >= n { break; }
                }
            }
            if exc_pos.len() * 4 < n && (k * 2 + exc_pos.len() * 2) < base_sz {
                let mut b = Vec::new();
                write_uvarint(&mut b, k as u64);
                encode_int_stream_best(&kidx.keys, &mut b);
                encode_int_stream_best(&cand, &mut b);
                write_uvarint(&mut b, exc_pos.len() as u64);
                if !exc_pos.is_empty() {
                    let mut pd = Vec::with_capacity(exc_pos.len());
                    pd.push(exc_pos[0]);
                    for j in 1..exc_pos.len() { pd.push(exc_pos[j] - exc_pos[j - 1]); }
                    encode_int_stream_best(&pd, &mut b);
                    encode_int_stream_best(&exc_val, &mut b);
                }
                if b.len() + 2 < base_sz {
                    cands.push(CrossCandidate { target: ti, bases: vec![bi], chart: ChartId::CrossLookupIntToInt, gain: base_sz - (b.len() + 2), buf: b });
                }
            }
        }

        // Fast O(n) Cross-Type FD: Str -> Int64
        for (b_pos, &(bi, _)) in str_cols.iter().enumerate() {
            let Some(kidx) = &str_kidx[b_pos] else { continue; };
            let k = kidx.dict.len();
            if k * 2 >= base_sz { continue; }

            fs_epoch_i = fs_epoch_i.wrapping_add(1);
            if fs_epoch_i == 0 { first_seen_i.fill((0, 0)); fs_epoch_i = 1; }
            let (mut repeats, mut matches) = (0usize, 0usize);
            for i in (0..n).step_by(fd_step).take(512) {
                let kid = usize::from(kidx.ids[i]);
                let (fv, ep) = first_seen_i[kid];
                if ep != fs_epoch_i {
                    first_seen_i[kid] = (tv[i], fs_epoch_i);
                } else {
                    repeats += 1;
                    if fv == tv[i] { matches += 1; }
                }
            }
            if repeats < 16 || matches * 10 < repeats * 8 { continue; }
            let fd_miss = repeats - matches;
            if t_miss_rate == 0 || fd_miss * t_samp * 4 > t_miss_rate * repeats * 3 { continue; }

            let mut cand = vec![0i64; k];
            let mut cnt = vec![0u32; k];
            for (&kid_u16, &v) in kidx.ids.iter().zip(tv) {
                let kid = usize::from(kid_u16);
                if cnt[kid] == 0 {
                    cand[kid] = v;
                    cnt[kid] = 1;
                } else if cand[kid] == v {
                    cnt[kid] += 1;
                } else {
                    cnt[kid] -= 1;
                }
            }
            let mut exc_pos = Vec::new();
            let mut exc_val = Vec::new();
            for (i, (&kid_u16, &v)) in kidx.ids.iter().zip(tv).enumerate() {
                if cand[usize::from(kid_u16)] != v {
                    exc_pos.push(i as i64);
                    exc_val.push(v);
                    if exc_pos.len() * 4 >= n { break; }
                }
            }
            if exc_pos.len() * 4 < n && (k * 2 + exc_pos.len() * 2) < base_sz {
                let mut b = Vec::new();
                write_flat_dict(&kidx.dict, &mut b);
                encode_int_stream_best(&cand, &mut b);
                write_uvarint(&mut b, exc_pos.len() as u64);
                if !exc_pos.is_empty() {
                    let mut pd = Vec::with_capacity(exc_pos.len());
                    pd.push(exc_pos[0]);
                    for j in 1..exc_pos.len() { pd.push(exc_pos[j] - exc_pos[j - 1]); }
                    encode_int_stream_best(&pd, &mut b);
                    encode_int_stream_best(&exc_val, &mut b);
                }
                if b.len() + 2 < base_sz {
                    cands.push(CrossCandidate { target: ti, bases: vec![bi], chart: ChartId::CrossLookupStrToInt, gain: base_sz - (b.len() + 2), buf: b });
                }
            }
        }
            }
        cands
    };

    if col_threads <= 1 || int_cols.len() <= 1 {
        for idx in 0..int_cols.len() {
            cands.extend(eval_int_target(idx));
        }
    } else {
        let n_int = int_cols.len();
        let nt = col_threads.min(n_int);
        let next_i = AtomicUsize::new(0);
        let eval_ref = &eval_int_target;
        let mut per_t: Vec<Vec<(usize, Vec<CrossCandidate>)>> = (0..nt).map(|_| Vec::new()).collect();
        std::thread::scope(|scope| {
            for bucket in &mut per_t {
                let nr = &next_i;
                scope.spawn(move || {
                    loop {
                        let idx = nr.fetch_add(1, Ordering::Relaxed);
                        if idx >= n_int { break; }
                        bucket.push((idx, eval_ref(idx)));
                    }
                });
            }
        });
        let mut ordered: Vec<Vec<CrossCandidate>> = (0..n_int).map(|_| Vec::new()).collect();
        for bucket in per_t {
            for (idx, v) in bucket { ordered[idx] = v; }
        }
        for v in ordered { cands.extend(v); }
    }

    let fd_step_s = (n / 512).max(1);
    let eval_str_target = |t_pos: usize| -> Vec<CrossCandidate> {
        let mut cands: Vec<CrossCandidate> = Vec::new();
        for &(ti, _) in &str_cols[t_pos..=t_pos] {
        let base_sz = base_enc[ti].1.len();
        if base_sz <= 32 { continue; }
        let Some(tidx) = &str_kidx[t_pos] else { continue; };
        if tidx.dict.len() > 256 { continue; }

        // Fast O(n) Str -> Str FD
        for (b_pos, &(bi, _)) in str_cols.iter().enumerate() {
            if bi == ti { continue; }
            let Some(kidx) = &str_kidx[b_pos] else { continue; };
            let k = kidx.dict.len();

            let mut first_seen = vec![(0u16, false); k];
            let (mut repeats, mut matches) = (0usize, 0usize);
            for i in (0..n).step_by(fd_step_s).take(512) {
                let kid = usize::from(kidx.ids[i]);
                let (fv, seen) = first_seen[kid];
                if !seen {
                    first_seen[kid] = (tidx.ids[i], true);
                } else {
                    repeats += 1;
                    if fv == tidx.ids[i] { matches += 1; }
                }
            }
            if repeats < 16 || matches * 10 < repeats * 8 { continue; }

            let mut cand = vec![0u16; k];
            let mut cnt = vec![0u32; k];
            for (&kid_u16, &vid) in kidx.ids.iter().zip(&tidx.ids) {
                let kid = usize::from(kid_u16);
                if cnt[kid] == 0 {
                    cand[kid] = vid;
                    cnt[kid] = 1;
                } else if cand[kid] == vid {
                    cnt[kid] += 1;
                } else {
                    cnt[kid] -= 1;
                }
            }
            let mut exc_pos = Vec::new();
            let mut exc_val = Vec::new();
            for (i, (&kid_u16, &vid)) in kidx.ids.iter().zip(&tidx.ids).enumerate() {
                if cand[usize::from(kid_u16)] != vid {
                    exc_pos.push(i as i64);
                    exc_val.push(u32::from(vid));
                    if exc_pos.len() * 4 >= n { break; }
                }
            }
            if exc_pos.len() * 4 < n {
                let mut b = Vec::new();
                write_flat_dict(&tidx.dict, &mut b);
                write_uvarint(&mut b, k as u64);
                for (ki, &vid) in cand.iter().enumerate() {
                    let kb = kidx.dict.get_bytes(ki);
                    write_uvarint(&mut b, kb.len() as u64);
                    b.extend_from_slice(kb);
                    write_uvarint(&mut b, u64::from(vid));
                }
                write_uvarint(&mut b, exc_pos.len() as u64);
                if !exc_pos.is_empty() {
                    let mut pd = Vec::with_capacity(exc_pos.len());
                    pd.push(exc_pos[0]);
                    for j in 1..exc_pos.len() { pd.push(exc_pos[j] - exc_pos[j - 1]); }
                    encode_bitpack_i64(&pd, &mut b);
                    encode_bitpack_u32(&exc_val, &mut b);
                }
                if b.len() + 2 < base_sz {
                    cands.push(CrossCandidate { target: ti, bases: vec![bi], chart: ChartId::CrossLookupStr, gain: base_sz - (b.len() + 2), buf: b });
                }
            }
        }

        // Fast O(n) Int64 -> Str FD
        for (b_pos, &(bi, _)) in int_cols.iter().enumerate() {
            let Some(kidx) = &int_kidx[b_pos] else { continue; };
            let k = kidx.keys.len();
            if k * 2 >= base_sz { continue; }

            let mut first_seen = vec![(0u16, false); k];
            let (mut repeats, mut matches) = (0usize, 0usize);
            for i in (0..n).step_by(fd_step_s).take(512) {
                let kid = usize::from(kidx.ids[i]);
                let (fv, seen) = first_seen[kid];
                if !seen {
                    first_seen[kid] = (tidx.ids[i], true);
                } else {
                    repeats += 1;
                    if fv == tidx.ids[i] { matches += 1; }
                }
            }
            if repeats < 16 || matches * 10 < repeats * 8 { continue; }

            let mut cand = vec![0u32; k];
            let mut cnt = vec![0u32; k];
            for (&kid_u16, &vid_u16) in kidx.ids.iter().zip(&tidx.ids) {
                let kid = usize::from(kid_u16);
                let vid = u32::from(vid_u16);
                if cnt[kid] == 0 {
                    cand[kid] = vid;
                    cnt[kid] = 1;
                } else if cand[kid] == vid {
                    cnt[kid] += 1;
                } else {
                    cnt[kid] -= 1;
                }
            }
            let mut exc_pos = Vec::new();
            let mut exc_val = Vec::new();
            for (i, (&kid_u16, &vid_u16)) in kidx.ids.iter().zip(&tidx.ids).enumerate() {
                let vid = u32::from(vid_u16);
                if cand[usize::from(kid_u16)] != vid {
                    exc_pos.push(i as i64);
                    exc_val.push(vid);
                    if exc_pos.len() * 4 >= n { break; }
                }
            }
            if exc_pos.len() * 4 < n && (k * 2 + exc_pos.len() * 2) < base_sz {
                let mut b = Vec::new();
                write_flat_dict(&tidx.dict, &mut b);
                write_uvarint(&mut b, k as u64);
                encode_int_stream_best(&kidx.keys, &mut b);
                encode_bitpack_u32(&cand, &mut b);
                write_uvarint(&mut b, exc_pos.len() as u64);
                if !exc_pos.is_empty() {
                    let mut pd = Vec::with_capacity(exc_pos.len());
                    pd.push(exc_pos[0]);
                    for j in 1..exc_pos.len() { pd.push(exc_pos[j] - exc_pos[j - 1]); }
                    encode_int_stream_best(&pd, &mut b);
                    encode_bitpack_u32(&exc_val, &mut b);
                }
                if b.len() + 2 < base_sz {
                    cands.push(CrossCandidate { target: ti, bases: vec![bi], chart: ChartId::CrossLookupIntToStr, gain: base_sz - (b.len() + 2), buf: b });
                }
            }
        }
            }
        cands
    };

    if col_threads <= 1 || str_cols.len() <= 1 {
        for t_pos in 0..str_cols.len() {
            cands.extend(eval_str_target(t_pos));
        }
    } else {
        let n_str = str_cols.len();
        let nt = col_threads.min(n_str);
        let next_s = AtomicUsize::new(0);
        let eval_ref = &eval_str_target;
        let mut per_t: Vec<Vec<(usize, Vec<CrossCandidate>)>> = (0..nt).map(|_| Vec::new()).collect();
        std::thread::scope(|scope| {
            for bucket in &mut per_t {
                let nr = &next_s;
                scope.spawn(move || {
                    loop {
                        let t_pos = nr.fetch_add(1, Ordering::Relaxed);
                        if t_pos >= n_str { break; }
                        bucket.push((t_pos, eval_ref(t_pos)));
                    }
                });
            }
        });
        let mut ordered: Vec<Vec<CrossCandidate>> = (0..n_str).map(|_| Vec::new()).collect();
        for bucket in per_t {
            for (t_pos, v) in bucket { ordered[t_pos] = v; }
        }
        for v in ordered { cands.extend(v); }
    }

    cands.sort_by(|a, b| b.gain.cmp(&a.gain).then_with(|| a.target.cmp(&b.target)));
    let mut deps: Vec<Vec<usize>> = vec![Vec::new(); m];
    let mut chosen: Vec<Option<(ChartId, Vec<u8>)>> = vec![None; m];

    for c in cands {
        if chosen[c.target].is_some() { continue; }
        deps[c.target] = c.bases;
        if dag_valid_depth(m, &deps, MAX_DAG_DEPTH).is_some() {
            chosen[c.target] = Some((c.chart, c.buf));
        } else {
            deps[c.target].clear();
        }
    }
    let emit_order = dag_valid_depth(m, &deps, MAX_DAG_DEPTH).unwrap();

    let mut col_payloads = Vec::with_capacity(m);
    for ci in emit_order {
        let (cid, raw_buf) = if let Some((id, buf)) = chosen[ci].take() {
            (id, buf)
        } else {
            let (id, buf) = &base_enc[ci];
            (*id, buf.clone())
        };
        let has_nulls = sub.columns[ci].nulls.is_some();
        let scale_nibble = float_scales[ci].map(|s| s + 1).unwrap_or(0);
        let meta_flags = u8::from(has_nulls) | (scale_nibble << 1);

        let full_buf = if let Some(nm) = &sub.columns[ci].nulls {
            let mut b = Vec::new();
            let bits: Vec<u32> = nm.iter().map(|&is_n| u32::from(is_n)).collect();
            let _ = encode_u32_stream_best(&bits, &mut b);
            b.extend_from_slice(&raw_buf);
            b
        } else {
            raw_buf
        };
        col_payloads.push((ci, cid, meta_flags, deps[ci].clone(), full_buf));
    }

    let mut gbuf = Vec::new();
    write_uvarint(&mut gbuf, n as u64);
    for (ci, cid, meta_flags, dlist, buf) in &col_payloads {
        write_uvarint(&mut gbuf, *ci as u64);
        gbuf.push(*cid as u8);
        gbuf.push(*meta_flags);
        gbuf.push(dlist.len() as u8);
        for &d in dlist { write_uvarint(&mut gbuf, d as u64); }
        write_uvarint(&mut gbuf, buf.len() as u64);
        gbuf.extend_from_slice(&crc32c(buf).to_le_bytes());
    }
    for (_, _, _, _, buf) in &col_payloads {
        gbuf.extend_from_slice(buf);
    }
    let crc = crc32c(&gbuf);
    gbuf.extend_from_slice(&crc.to_le_bytes());
    gbuf
}

fn build_stratified_probe(table: &Table, target_rows: usize) -> Table {
    let n = table.num_rows;
    if n <= target_rows {
        return table.clone();
    }
    let chunks = 4usize;
    let per_chunk = (target_rows / chunks).max(1);
    let mut indices = Vec::with_capacity(chunks * per_chunk);
    let max_start = n - per_chunk;
    for c in 0..chunks {
        let start = (c * max_start) / (chunks - 1);
        for i in start..(start + per_chunk) {
            indices.push(i);
        }
    }
    table.permute_rows(&indices)
}

fn choose_mdl_canonical_order(table: &Table, rg_size: usize, threads: usize) -> Option<Vec<usize>> {
    let n = table.num_rows;
    if n <= 16 || table.columns.is_empty() { return None; }
    let avail = if threads == 0 {
        std::thread::available_parallelism().map(|t| t.get()).unwrap_or(1)
    } else {
        threads.max(1)
    };
    let probe_n = n.min(rg_size.min(8_192));
    let probe_orig = build_stratified_probe(table, probe_n);
    let orig_bytes = encode_row_group_mt(&probe_orig, avail).len();

    let sample = probe_orig.num_rows.min(2048);
    let mut low_cards: Vec<(usize, usize)> = Vec::new();
    let mut high_int: Option<usize> = None;
    let mut best_high_card = 0usize;

    for (ci, col) in probe_orig.columns.iter().enumerate() {
        let card = match &col.data {
            ColumnData::Int64(v) => v[..sample].iter().copied().collect::<HashSet<_>>().len(),
            ColumnData::Str(fs) => (0..sample).map(|i| fs.get_bytes(i)).collect::<HashSet<_>>().len(),
            ColumnData::Float64(v) => v[..sample].iter().copied().collect::<HashSet<_>>().len(),
        };
        if (2..=256).contains(&card) { low_cards.push((card, ci)); }
        if matches!(col.data, ColumnData::Int64(_)) && card > best_high_card {
            best_high_card = card;
            high_int = Some(ci);
        }
    }
    low_cards.sort_unstable();

    let mut key_sets: Vec<Vec<usize>> = Vec::new();
    if let Some(&(_, ci)) = low_cards.first() {
        key_sets.push(vec![ci]);
        if let Some(hi) = high_int { key_sets.push(vec![ci, hi]); }
    }
    if let Some(&(_, ci2)) = low_cards.get(1) {
        key_sets.push(vec![ci2]);
    }
    if let Some(hi) = high_int { key_sets.push(vec![hi]); }

    let make_order = |tab: &Table, keys: &[usize]| -> Vec<usize> {
        let mut ord: Vec<usize> = (0..tab.num_rows).collect();
        ord.sort_by(|&a, &b| {
            for &ci in keys {
                let o = match &tab.columns[ci].data {
                    ColumnData::Int64(v) => v[a].cmp(&v[b]),
                    ColumnData::Str(fs) => fs.get_bytes(a).cmp(fs.get_bytes(b)),
                    ColumnData::Float64(v) => v[a].cmp(&v[b]),
                };
                if o != std::cmp::Ordering::Equal { return o; }
            }
            a.cmp(&b)
        });
        ord
    };

    let mut best_bytes = orig_bytes;
    let mut best_keys: Option<Vec<usize>> = None;
    for ks in key_sets {
        let p_ord = make_order(&probe_orig, &ks);
        let p_tab = probe_orig.permute_rows(&p_ord);
        let sz = encode_row_group_mt(&p_tab, avail).len();
        if sz * 100 < best_bytes * 98 {
            best_bytes = sz;
            best_keys = Some(ks);
        }
    }
    best_keys.map(|ks| make_order(table, &ks))
}

pub fn encode_table(table: &Table, opts: EncodeOptions) -> Result<Vec<u8>, String> {
    let rg_size = opts.row_group_size.max(1);
    let working = if opts.order_agnostic {
        if let Some(ord) = choose_mdl_canonical_order(table, rg_size, opts.threads) {
            table.permute_rows(&ord)
        } else {
            table.clone()
        }
    } else {
        table.clone()
    };

    let num_groups = if working.num_rows == 0 { 0 } else { working.num_rows.div_ceil(rg_size) };
    let avail_threads = if opts.threads == 0 {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
    } else {
        opts.threads.max(1)
    };
    let n_threads = avail_threads.min(num_groups.max(1));
    let col_threads = (avail_threads / n_threads.max(1)).clamp(1, 4);

    let mut results: Vec<Option<EncodedGroup>> = vec![None; num_groups];
    if n_threads <= 1 {
        for (g, slot) in results.iter_mut().enumerate() {
            let start = g * rg_size;
            let end = (start + rg_size).min(working.num_rows);
            let sub = working.slice_rows(start, end);
            let zones: Vec<ZoneStat> = sub.columns.iter().map(compute_zone_stat).collect();
            let blob = encode_row_group_mt(&sub, col_threads);
            *slot = Some((sub.num_rows, zones, blob));
        }
    } else {
        let next_idx = AtomicUsize::new(0);
        let work_ref = &working;
        let mut per_thread: Vec<Vec<IndexedEncodedGroup>> = (0..n_threads).map(|_| Vec::new()).collect();
        std::thread::scope(|scope| {
            for bucket in &mut per_thread {
                let next_ref = &next_idx;
                scope.spawn(move || {
                    loop {
                        let g = next_ref.fetch_add(1, Ordering::Relaxed);
                        if g >= num_groups { break; }
                        let start = g * rg_size;
                        let end = (start + rg_size).min(work_ref.num_rows);
                        let sub = work_ref.slice_rows(start, end);
                        let zones: Vec<ZoneStat> = sub.columns.iter().map(compute_zone_stat).collect();
                        let blob = encode_row_group_mt(&sub, col_threads);
                        bucket.push((g, sub.num_rows, zones, blob));
                    }
                });
            }
        });
        for bucket in per_thread {
            for (g, nrows, zones, blob) in bucket {
                results[g] = Some((nrows, zones, blob));
            }
        }
    }

    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.push(u8::from(opts.order_agnostic));
    write_uvarint(&mut out, working.num_rows as u64);
    write_uvarint(&mut out, working.columns.len() as u64);
    for col in &working.columns {
        out.push(col.data.type_tag());
        out.push(col.logical_type as u8);
        write_uvarint(&mut out, col.tz.len() as u64);
        out.extend_from_slice(col.tz.as_bytes());
        write_uvarint(&mut out, col.name.len() as u64);
        out.extend_from_slice(col.name.as_bytes());
    }
    write_uvarint(&mut out, num_groups as u64);

    for item in &results {
        let (nrows, zones, blob) = item.as_ref().unwrap();
        write_uvarint(&mut out, *nrows as u64);
        write_uvarint(&mut out, blob.len() as u64);
        for z in zones {
            write_uvarint(&mut out, u64::from(z.null_count));
            match &z.bounds {
                ZoneBounds::None => out.push(0),
                ZoneBounds::Int64(mn, mx) => {
                    out.push(1);
                    write_svarint(&mut out, *mn);
                    write_svarint(&mut out, *mx);
                }
                ZoneBounds::Float64(mn, mx) => {
                    out.push(1);
                    out.extend_from_slice(&mn.to_le_bytes());
                    out.extend_from_slice(&mx.to_le_bytes());
                }
                ZoneBounds::Str(mn, mx) => {
                    out.push(1);
                    write_uvarint(&mut out, mn.len() as u64);
                    out.extend_from_slice(mn.as_bytes());
                    write_uvarint(&mut out, mx.len() as u64);
                    out.extend_from_slice(mx.as_bytes());
                }
            }
        }
    }
    for item in results {
        let (_, _, blob) = item.unwrap();
        out.extend_from_slice(&blob);
    }
    Ok(out)
}

struct DirEntry {
    ci: usize,
    cid: ChartId,
    has_nulls: bool,
    float_scale: Option<u8>,
    deps: Vec<usize>,
    offset: usize,
    len: usize,
    col_crc: u32,
}

#[allow(clippy::too_many_arguments)]
fn decode_single_entry(
    e: &DirEntry,
    cslice: &[u8],
    nrows: usize,
    schema: &[SchemaField],
    decoded_cols: &[Option<Column>],
    int_views: &[Option<Vec<i64>>],
    keep_int_view: bool,
    verify_col_crc: bool,
) -> Result<LayerColResult, String> {
    if verify_col_crc && crc32c(cslice) != e.col_crc {
        return Err(format!("column '{}' CRC-32C mismatch", schema[e.ci].name));
    }
    let mut cpos = 0usize;

    let nulls: Option<Vec<bool>> = if e.has_nulls {
        let bits = decode_u32_stream(cslice, &mut cpos, nrows)?;
        Some(bits.into_iter().map(|b| b != 0).collect())
    } else {
        None
    };

    let mut out_int_view: Option<Vec<i64>> = None;
    let (data, detail) = match e.cid {
        ChartId::IntStream | ChartId::DeltaStream | ChartId::AffineStream
        | ChartId::CrossLinear | ChartId::CrossLinear2 | ChartId::CrossMul
        | ChartId::CrossLookupIntToInt | ChartId::CrossLookupStrToInt => {
            let (iv, det) = match e.cid {
                ChartId::IntStream | ChartId::DeltaStream | ChartId::AffineStream => {
                    let v = decode_int_base_tagged(e.cid, cslice, &mut cpos, nrows)?;
                    let d = match e.cid {
                        ChartId::IntStream => "stream",
                        ChartId::DeltaStream => "delta1",
                        _ => "affine",
                    };
                    (v, d.to_string())
                }
                ChartId::CrossLinear => {
                    let bi = e.deps[0];
                    let a = read_svarint(cslice, &mut cpos)?;
                    let mut res = decode_int_stream(cslice, &mut cpos, nrows)?;
                    let bx = int_views[bi].as_ref().ok_or("missing base int view")?;
                    for (slot, &bval) in res.iter_mut().zip(bx) {
                        *slot = a.wrapping_mul(bval).wrapping_add(*slot);
                    }
                    (res, format!("{a}*{}", schema[bi].name))
                }
                ChartId::CrossLinear2 => {
                    let (b1, b2) = (e.deps[0], e.deps[1]);
                    let a = read_svarint(cslice, &mut cpos)?;
                    let b = read_svarint(cslice, &mut cpos)?;
                    let mut res = decode_int_stream(cslice, &mut cpos, nrows)?;
                    let x1 = int_views[b1].as_ref().ok_or("missing base1")?;
                    let x2 = int_views[b2].as_ref().ok_or("missing base2")?;
                    for ((slot, &v1), &v2) in res.iter_mut().zip(x1).zip(x2) {
                        *slot = a.wrapping_mul(v1).wrapping_add(b.wrapping_mul(v2)).wrapping_add(*slot);
                    }
                    (res, format!("{a}*{} + {b}*{}", schema[b1].name, schema[b2].name))
                }
                ChartId::CrossMul => {
                    let (b1, b2) = (e.deps[0], e.deps[1]);
                    let mut res = decode_int_stream(cslice, &mut cpos, nrows)?;
                    let x1 = int_views[b1].as_ref().ok_or("missing base1")?;
                    let x2 = int_views[b2].as_ref().ok_or("missing base2")?;
                    for ((slot, &v1), &v2) in res.iter_mut().zip(x1).zip(x2) {
                        *slot = v1.wrapping_mul(v2).wrapping_add(*slot);
                    }
                    (res, format!("{}*{}", schema[b1].name, schema[b2].name))
                }
                ChartId::CrossLookupIntToInt => {
                    let bi = e.deps[0];
                    let klen = read_uvarint(cslice, &mut cpos)? as usize;
                    let keys = decode_int_stream(cslice, &mut cpos, klen)?;
                    let mvals = decode_int_stream(cslice, &mut cpos, klen)?;
                    let nexc = read_uvarint(cslice, &mut cpos)? as usize;
                    let bx = int_views[bi].as_ref().ok_or("missing base int view")?;
                    let mut out = Vec::with_capacity(nrows);
                    let (kmin, kmax) = keys.iter().fold((i64::MAX, i64::MIN), |(mn, mx), &k| (mn.min(k), mx.max(k)));
                    let span = (kmax as u64).wrapping_sub(kmin as u64);
                    if klen > 0 && span < 16_384 {
                        let mut lut = vec![0i64; (span as usize) + 1];
                        let min_u = kmin as u64;
                        for (k, v) in keys.into_iter().zip(mvals) {
                            lut[(k as u64).wrapping_sub(min_u) as usize] = v;
                        }
                        for &k in bx {
                            let off = (k as u64).wrapping_sub(min_u) as usize;
                            out.push(*lut.get(off).ok_or("FD key out of LUT bounds")?);
                        }
                    } else {
                        let mut map: FxHashMap<i64, i64> = FxHashMap::with_capacity_and_hasher(klen, FxBuild::default());
                        for (k, v) in keys.into_iter().zip(mvals) { map.insert(k, v); }
                        for &k in bx { out.push(map[&k]); }
                    }
                    if nexc > 0 {
                        let deltas = decode_int_stream(cslice, &mut cpos, nexc)?;
                        let evals = decode_int_stream(cslice, &mut cpos, nexc)?;
                        let mut idx = 0i64;
                        for (d, ev) in deltas.into_iter().zip(evals) { idx += d; out[idx as usize] = ev; }
                    }
                    (out, format!("{}->FD(I->I,exc={nexc})", schema[bi].name))
                }
                ChartId::CrossLookupStrToInt => {
                    let bi = e.deps[0];
                    let kdict = read_flat_dict(cslice, &mut cpos)?;
                    let klen = kdict.len();
                    let mvals = decode_int_stream(cslice, &mut cpos, klen)?;
                    let mut map: FxHashMap<&[u8], i64> = FxHashMap::with_capacity_and_hasher(klen, FxBuild::default());
                    for (i, v) in mvals.into_iter().enumerate() { map.insert(kdict.get_bytes(i), v); }
                    let nexc = read_uvarint(cslice, &mut cpos)? as usize;
                    let base_col = decoded_cols[bi].as_ref().ok_or("missing base str col")?;
                    let ColumnData::Str(bx) = &base_col.data else { return Err("base not Str".into()); };
                    let mut out = Vec::with_capacity(nrows);
                    for i in 0..nrows { out.push(map[bx.get_bytes(i)]); }
                    if nexc > 0 {
                        let deltas = decode_int_stream(cslice, &mut cpos, nexc)?;
                        let evals = decode_int_stream(cslice, &mut cpos, nexc)?;
                        let mut idx = 0i64;
                        for (d, ev) in deltas.into_iter().zip(evals) { idx += d; out[idx as usize] = ev; }
                    }
                    (out, format!("{}->FD(S->I,exc={nexc})", schema[bi].name))
                }
                _ => unreachable!(),
            };
            if let Some(sc) = e.float_scale {
                let fbits = unlift_float_decimal(&iv, sc, nulls.as_deref());
                if keep_int_view { out_int_view = Some(iv); }
                (ColumnData::Float64(fbits), format!("f64(1e-{sc}):{det}"))
            } else {
                if keep_int_view { out_int_view = Some(iv.clone()); }
                (ColumnData::Int64(iv), det)
            }
        }
        ChartId::FloatSci => {
            let mode_tag = cslice.get(cpos).copied().unwrap_or(0);
            let fbits = decode_float_sci(cslice, &mut cpos, nrows)?;
            let mname = match mode_tag {
                0 => "raw-planes", 1 => "xor-planes", 2 => "sort-d1", 3 => "sort-d2", _ => "f64-pred2"
            };
            (ColumnData::Float64(fbits), mname.into())
        }
        ChartId::DictStream => {
            let dict = read_flat_dict(cslice, &mut cpos)?;
            let ids = decode_u32_stream(cslice, &mut cpos, nrows)?;
            let fs = decode_dict_to_flatstr(&dict, &ids)?;
            (ColumnData::Str(fs), format!("dict={}", dict.len()))
        }
        ChartId::StrPrefixRans => {
            let fs = decode_str_prefix_rans(cslice, &mut cpos, nrows)?;
            (ColumnData::Str(fs), "prefix+rans".into())
        }
        ChartId::StrSplitToken => {
            let (fs, det) = decode_str_split_token(cslice, &mut cpos, nrows)?;
            (ColumnData::Str(fs), det)
        }
        ChartId::StrLzRans => {
            let fs = decode_str_lz_rans(cslice, &mut cpos, nrows)?;
            (ColumnData::Str(fs), "lz77+4way-rans".into())
        }
        ChartId::StrCompressedDict => {
            let (fs, k) = decode_str_compressed_dict(cslice, &mut cpos, nrows)?;
            (ColumnData::Str(fs), format!("cdict={k}"))
        }
        ChartId::CrossLookupIntToStr => {
            let bi = e.deps[0];
            let dict = read_flat_dict(cslice, &mut cpos)?;
            let klen = read_uvarint(cslice, &mut cpos)? as usize;
            let keys = decode_int_stream(cslice, &mut cpos, klen)?;
            let vids = decode_bitpack_u32(cslice, &mut cpos, klen)?;
            let nexc = read_uvarint(cslice, &mut cpos)? as usize;
            let bx = int_views[bi].as_ref().ok_or("missing base int view")?;
            let mut ids = Vec::with_capacity(nrows);
            let (kmin, kmax) = keys.iter().fold((i64::MAX, i64::MIN), |(mn, mx), &k| (mn.min(k), mx.max(k)));
            let span = (kmax as u64).wrapping_sub(kmin as u64);
            if klen > 0 && span < 16_384 {
                let mut lut = vec![0u32; (span as usize) + 1];
                let min_u = kmin as u64;
                for (k, v) in keys.into_iter().zip(vids) {
                    lut[(k as u64).wrapping_sub(min_u) as usize] = v;
                }
                for &k in bx {
                    let off = (k as u64).wrapping_sub(min_u) as usize;
                    ids.push(*lut.get(off).ok_or("FD str key out of LUT bounds")?);
                }
            } else {
                let mut map: FxHashMap<i64, u32> = FxHashMap::with_capacity_and_hasher(klen, FxBuild::default());
                for (k, v) in keys.into_iter().zip(vids) { map.insert(k, v); }
                for &k in bx { ids.push(map[&k]); }
            }
            if nexc > 0 {
                let deltas = decode_int_stream(cslice, &mut cpos, nexc)?;
                let evals = decode_bitpack_u32(cslice, &mut cpos, nexc)?;
                let mut idx = 0i64;
                for (d, ev) in deltas.into_iter().zip(evals) { idx += d; ids[idx as usize] = ev; }
            }
            let fs = decode_dict_to_flatstr(&dict, &ids)?;
            (ColumnData::Str(fs), format!("{}->FD(I->S,exc={nexc})", schema[bi].name))
        }
        ChartId::CrossLookupStr => {
            let bi = e.deps[0];
            let dict = read_flat_dict(cslice, &mut cpos)?;
            let map_len = read_uvarint(cslice, &mut cpos)? as usize;
            let mut map: FxHashMap<&[u8], u32> = FxHashMap::with_capacity_and_hasher(map_len, FxBuild::default());
            for _ in 0..map_len {
                let klen = read_uvarint(cslice, &mut cpos)? as usize;
                let k = &cslice[cpos..cpos + klen];
                cpos += klen;
                let vid = read_uvarint(cslice, &mut cpos)? as u32;
                map.insert(k, vid);
            }
            let nexc = read_uvarint(cslice, &mut cpos)? as usize;
            let base_col = decoded_cols[bi].as_ref().ok_or("missing base str col")?;
            let ColumnData::Str(bx) = &base_col.data else { return Err("base not Str".into()); };
            let mut ids: Vec<u32> = Vec::with_capacity(nrows);
            for i in 0..nrows { ids.push(map[bx.get_bytes(i)]); }
            if nexc > 0 {
                let deltas = decode_bitpack_i64(cslice, &mut cpos, nexc)?;
                let evals = decode_bitpack_u32(cslice, &mut cpos, nexc)?;
                let mut idx = 0i64;
                for (d, ev) in deltas.into_iter().zip(evals) { idx += d; ids[idx as usize] = ev; }
            }
            let fs = decode_dict_to_flatstr(&dict, &ids)?;
            (ColumnData::Str(fs), format!("{}->FD(exc={nexc})", schema[bi].name))
        }
    };

    let f = &schema[e.ci];
    let st = ColumnStats { name: f.name.clone(), chart: e.cid, bytes: e.len, detail };
    Ok((e.ci, Column::new(f.name.clone(), data, nulls).with_logical(f.logical_type, f.tz.clone()), out_int_view, st))
}

fn decode_group_projected_mt(
    gbuf: &[u8],
    schema: &[SchemaField],
    needed_set: Option<&HashSet<usize>>,
    col_threads: usize,
) -> Result<DecodedGroup, String> {
    if gbuf.len() < 4 { return Err("truncated row group".into()); }
    let payload = &gbuf[..gbuf.len() - 4];
    let verify_col_crc = needed_set.is_some();
    if !verify_col_crc {
        let expected_crc = u32::from_le_bytes(gbuf[gbuf.len() - 4..].try_into().unwrap());
        if crc32c(payload) != expected_crc { return Err("row group CRC-32C mismatch".into()); }
    }

    let mut pos = 0usize;
    let nrows = read_uvarint(payload, &mut pos)? as usize;
    let m = schema.len();

    let mut entries = Vec::with_capacity(m);
    for _ in 0..m {
        let ci = read_uvarint(payload, &mut pos)? as usize;
        let cid = ChartId::from_u8(payload[pos])?;
        pos += 1;
        let meta = payload[pos];
        pos += 1;
        let has_nulls = (meta & 1) != 0;
        let sn = (meta >> 1) & 0x0F;
        let float_scale = if sn > 0 { Some(sn - 1) } else { None };
        let nd = usize::from(payload[pos]);
        pos += 1;
        let mut deps = Vec::with_capacity(nd);
        for _ in 0..nd { deps.push(read_uvarint(payload, &mut pos)? as usize); }
        let len = read_uvarint(payload, &mut pos)? as usize;
        if pos + 4 > payload.len() { return Err("truncated column CRC".into()); }
        let col_crc = u32::from_le_bytes(payload[pos..pos + 4].try_into().unwrap());
        pos += 4;
        entries.push(DirEntry { ci, cid, has_nulls, float_scale, deps, offset: 0, len, col_crc });
    }
    let mut cur_off = pos;
    for e in &mut entries {
        e.offset = cur_off;
        cur_off += e.len;
    }
    if cur_off > payload.len() { return Err("group payload truncated".into()); }

    let mut active = vec![false; m];
    if let Some(req) = needed_set {
        let mut stack: Vec<usize> = req.iter().copied().collect();
        let dep_map: HashMap<usize, &[usize]> = entries.iter().map(|e| (e.ci, e.deps.as_slice())).collect();
        while let Some(u) = stack.pop() {
            if u < m && !active[u] {
                active[u] = true;
                if let Some(ds) = dep_map.get(&u) {
                    for &d in *ds { stack.push(d); }
                }
            }
        }
    } else {
        active.fill(true);
    }

    // Track which columns are actually referenced as DAG bases -> eliminates unnecessary iv.clone()!
    let mut is_needed_as_dep = vec![false; m];
    for e in &entries {
        if active[e.ci] {
            for &d in &e.deps {
                if d < m { is_needed_as_dep[d] = true; }
            }
        }
    }

    let mut decoded_cols: Vec<Option<Column>> = vec![None; m];
    let mut int_views: Vec<Option<Vec<i64>>> = vec![None; m];
    let mut stats: Vec<Option<ColumnStats>> = vec![None; m];

    if col_threads <= 1 {
        for e in &entries {
            if !active[e.ci] { continue; }
            let (ci, col, iv, st) = decode_single_entry(e, &payload[e.offset..e.offset + e.len], nrows, schema, &decoded_cols, &int_views, is_needed_as_dep[e.ci], verify_col_crc)?;
            decoded_cols[ci] = Some(col);
            int_views[ci] = iv;
            stats[ci] = Some(st);
        }
    } else {
        // Partition active columns by DAG topological depth (0, 1, 2) and decode each layer in parallel!
        let mut depth = vec![0usize; m];
        let mut layers: [Vec<usize>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for (ei, e) in entries.iter().enumerate() {
            if !active[e.ci] { continue; }
            let d = e.deps.iter().map(|&dep| depth[dep] + 1).max().unwrap_or(0);
            depth[e.ci] = d;
            layers[d.min(2)].push(ei);
        }
        for layer in &layers {
            if layer.is_empty() { continue; }
            if layer.len() == 1 {
                let e = &entries[layer[0]];
                let (ci, col, iv, st) = decode_single_entry(e, &payload[e.offset..e.offset + e.len], nrows, schema, &decoded_cols, &int_views, is_needed_as_dep[e.ci], verify_col_crc)?;
                decoded_cols[ci] = Some(col);
                int_views[ci] = iv;
                stats[ci] = Some(st);
                continue;
            }
            let nt = col_threads.min(layer.len());
            let next_i = AtomicUsize::new(0);
            let entries_ref = &entries;
            let dc_ref = &decoded_cols;
            let iv_ref = &int_views;
            let dep_ref = &is_needed_as_dep;
            let mut per_t: Vec<Result<Vec<LayerColResult>, String>> = (0..nt).map(|_| Ok(Vec::new())).collect();
            std::thread::scope(|scope| {
                for slot in &mut per_t {
                    let nr = &next_i;
                    scope.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let idx = nr.fetch_add(1, Ordering::Relaxed);
                            if idx >= layer.len() { break; }
                            let e = &entries_ref[layer[idx]];
                            match decode_single_entry(e, &payload[e.offset..e.offset + e.len], nrows, schema, dc_ref, iv_ref, dep_ref[e.ci], verify_col_crc) {
                                Ok(r) => local.push(r),
                                Err(err) => { *slot = Err(err); return; }
                            }
                        }
                        *slot = Ok(local);
                    });
                }
            });
            for res in per_t {
                for (ci, col, iv, st) in res? {
                    decoded_cols[ci] = Some(col);
                    int_views[ci] = iv;
                    stats[ci] = Some(st);
                }
            }
        }
    }

    let st: Vec<ColumnStats> = stats.into_iter().flatten().collect();
    Ok((decoded_cols, st))
}

struct GroupMeta {
    nrows: usize,
    offset: u64,
    len: usize,
    zones: Vec<ZoneStat>,
}

struct ParsedHeader {
    order_agnostic: bool,
    total_rows: usize,
    schema: Vec<SchemaField>,
    groups: Vec<GroupMeta>,
}

fn parse_header(inp: &[u8]) -> Result<ParsedHeader, String> {
    if inp.len() < 6 || &inp[0..4] != MAGIC { return Err("invalid DSRT magic".into()); }
    if inp[4] != VERSION { return Err(format!("unsupported DSRT version: {} (expected {VERSION})", inp[4])); }
    let order_agnostic = (inp[5] & 1) != 0;
    let mut pos = 6usize;
    let total_rows = read_uvarint(inp, &mut pos)? as usize;
    let num_cols = read_uvarint(inp, &mut pos)? as usize;
    let mut schema = Vec::with_capacity(num_cols);
    for _ in 0..num_cols {
        let type_tag = inp[pos];
        let logical_type = LogicalType::from_u8(inp[pos + 1])?;
        pos += 2;
        let tz_len = read_uvarint(inp, &mut pos)? as usize;
        let tz = std::str::from_utf8(&inp[pos..pos + tz_len]).map_err(|e| e.to_string())?.to_string();
        pos += tz_len;
        let nlen = read_uvarint(inp, &mut pos)? as usize;
        let name = std::str::from_utf8(&inp[pos..pos + nlen]).map_err(|e| e.to_string())?.to_string();
        pos += nlen;
        schema.push(SchemaField { name, type_tag, logical_type, tz });
    }
    let num_groups = read_uvarint(inp, &mut pos)? as usize;
    let mut groups = Vec::with_capacity(num_groups);
    for _ in 0..num_groups {
        let nrows = read_uvarint(inp, &mut pos)? as usize;
        let len = read_uvarint(inp, &mut pos)? as usize;
        let mut zones = Vec::with_capacity(num_cols);
        for f in &schema {
            let null_count = read_uvarint(inp, &mut pos)? as u32;
            let has_b = inp[pos];
            pos += 1;
            let bounds = if has_b == 0 {
                ZoneBounds::None
            } else {
                match f.type_tag {
                    0 => ZoneBounds::Int64(read_svarint(inp, &mut pos)?, read_svarint(inp, &mut pos)?),
                    2 => {
                        let mn = u64::from_le_bytes(inp[pos..pos + 8].try_into().unwrap());
                        let mx = u64::from_le_bytes(inp[pos + 8..pos + 16].try_into().unwrap());
                        pos += 16;
                        ZoneBounds::Float64(mn, mx)
                    }
                    _ => {
                        let l1 = read_uvarint(inp, &mut pos)? as usize;
                        let s1 = std::str::from_utf8(&inp[pos..pos + l1]).map_err(|e| e.to_string())?.to_string();
                        pos += l1;
                        let l2 = read_uvarint(inp, &mut pos)? as usize;
                        let s2 = std::str::from_utf8(&inp[pos..pos + l2]).map_err(|e| e.to_string())?.to_string();
                        pos += l2;
                        ZoneBounds::Str(s1, s2)
                    }
                }
            };
            zones.push(ZoneStat { null_count, bounds });
        }
        groups.push(GroupMeta { nrows, offset: 0, len, zones });
    }
    for gm in &mut groups {
        if pos + gm.len > inp.len() { return Err("truncated group blob".into()); }
        gm.offset = pos as u64;
        pos += gm.len;
    }
    Ok(ParsedHeader { order_agnostic, total_rows, schema, groups })
}

fn decode_groups_parallel(
    inp: &[u8],
    schema: &[SchemaField],
    group_slices: &[(usize, usize)],
    needed_set: Option<&HashSet<usize>>,
    threads: usize,
) -> Result<Vec<DecodedGroup>, String> {
    let ng = group_slices.len();
    let avail = if threads == 0 {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
    } else {
        threads.max(1)
    };
    let nt = avail.min(ng.max(1));
    let col_threads = (avail / nt.max(1)).clamp(1, 4);

    if nt <= 1 {
        let mut out = Vec::with_capacity(ng);
        for &(off, len) in group_slices {
            out.push(decode_group_projected_mt(&inp[off..off + len], schema, needed_set, col_threads)?);
        }
        return Ok(out);
    }

    let next_idx = AtomicUsize::new(0);
    let mut per_thread: Vec<Result<Vec<IndexedDecodedGroup>, String>> = (0..nt).map(|_| Ok(Vec::new())).collect();
    std::thread::scope(|scope| {
        for slot in &mut per_thread {
            let next_ref = &next_idx;
            scope.spawn(move || {
                let mut local = Vec::new();
                loop {
                    let gi = next_ref.fetch_add(1, Ordering::Relaxed);
                    if gi >= ng { break; }
                    let (off, len) = group_slices[gi];
                    match decode_group_projected_mt(&inp[off..off + len], schema, needed_set, col_threads) {
                        Ok((cols, st)) => local.push((gi, cols, st)),
                        Err(e) => { *slot = Err(e); return; }
                    }
                }
                *slot = Ok(local);
            });
        }
    });

    let mut ordered: Vec<Option<DecodedGroup>> = vec![None; ng];
    for res in per_thread {
        for (gi, cols, st) in res? { ordered[gi] = Some((cols, st)); }
    }
    Ok(ordered.into_iter().map(|x| x.unwrap()).collect())
}

fn concat_group_cols(
    schema: &[SchemaField],
    req_indices: &[usize],
    mut decoded_groups: Vec<DecodedGroup>,
) -> Result<(Table, Vec<ColumnStats>), String> {
    if decoded_groups.len() == 1 {
        let (mut gcols, gstats) = decoded_groups.pop().unwrap();
        let mut out_cols = Vec::with_capacity(req_indices.len());
        for &ci in req_indices {
            out_cols.push(gcols[ci].take().ok_or("missing decoded col")?);
        }
        return Ok((Table::new(out_cols)?, gstats));
    }

    let mut total_rows = 0usize;
    let mut str_bytes = vec![0usize; req_indices.len()];
    for (gcols, _) in &decoded_groups {
        if let Some(&first_ci) = req_indices.first() {
            if let Some(c) = gcols[first_ci].as_ref() { total_rows += c.data.len(); }
        }
        for (k, &ci) in req_indices.iter().enumerate() {
            if let Some(c) = gcols[ci].as_ref() {
                if let ColumnData::Str(fs) = &c.data { str_bytes[k] += fs.bytes.len(); }
            }
        }
    }

    let mut out_cols: Vec<Column> = req_indices.iter().enumerate().map(|(k, &ci)| {
        let f = &schema[ci];
        Column {
            name: f.name.clone(),
            data: match f.type_tag {
                0 => ColumnData::Int64(Vec::with_capacity(total_rows)),
                1 => ColumnData::Str(FlatStr::with_capacity(total_rows, str_bytes[k])),
                _ => ColumnData::Float64(Vec::with_capacity(total_rows)),
            },
            nulls: None,
            logical_type: f.logical_type,
            tz: f.tz.clone(),
        }
    }).collect();

    let mut rows_so_far = 0usize;
    let mut first_stats = Vec::new();
    for (gi, (mut gcols, gstats)) in decoded_groups.into_iter().enumerate() {
        if gi == 0 { first_stats = gstats; }
        let g_rows = req_indices.first().and_then(|&ci| gcols[ci].as_ref()).map(|c| c.data.len()).unwrap_or(0);
        for (dst, &ci) in out_cols.iter_mut().zip(req_indices) {
            let src = gcols[ci].take().ok_or("missing decoded col")?;
            match (&mut dst.data, src.data) {
                (ColumnData::Int64(d), ColumnData::Int64(s)) => d.extend_from_slice(&s),
                (ColumnData::Str(d), ColumnData::Str(s)) => d.extend_from(&s),
                (ColumnData::Float64(d), ColumnData::Float64(s)) => d.extend_from_slice(&s),
                _ => return Err("column type mismatch".into()),
            }
            match (&mut dst.nulls, src.nulls) {
                (Some(dn), Some(sn)) => dn.extend_from_slice(&sn),
                (Some(dn), None) => dn.extend(std::iter::repeat_n(false, g_rows)),
                (None, Some(sn)) => {
                    let mut dn = Vec::with_capacity(total_rows);
                    dn.resize(rows_so_far, false);
                    dn.extend_from_slice(&sn);
                    dst.nulls = Some(dn);
                }
                (None, None) => {}
            }
        }
        rows_so_far += g_rows;
    }
    Ok((Table::new(out_cols)?, first_stats))
}

fn zone_can_skip(gm: &GroupMeta, pred_ci: usize, pred: &Predicate) -> bool {
    let z = &gm.zones[pred_ci];
    if z.null_count as usize == gm.nrows {
        return true;
    }
    match (pred, &z.bounds) {
        (Predicate::IntRange { min, max, .. }, ZoneBounds::Int64(zmin, zmax)) => zmax < min || zmin > max,
        (Predicate::FloatRange { min, max, .. }, ZoneBounds::Float64(zmin_b, zmax_b)) => {
            f64::from_bits(*zmax_b) < *min || f64::from_bits(*zmin_b) > *max
        }
        (Predicate::StrEq { value, .. }, ZoneBounds::Str(zmin, zmax)) => value < zmin || value > zmax,
        _ => false,
    }
}

fn apply_row_filter(
    scanned_tab: Table,
    all_req: &[usize],
    req_indices: &[usize],
    pred_ci: usize,
    pred: &Predicate,
) -> Result<(Table, usize), String> {
    let pcol_pos = all_req.iter().position(|&i| i == pred_ci).unwrap();
    let pcol = &scanned_tab.columns[pcol_pos];
    let mut keep_rows = Vec::new();
    for r in 0..scanned_tab.num_rows {
        if pcol.nulls.as_ref().is_some_and(|nm| nm[r]) { continue; }
        let hit = match (pred, &pcol.data) {
            (Predicate::IntRange { min, max, .. }, ColumnData::Int64(v)) => v[r] >= *min && v[r] <= *max,
            (Predicate::FloatRange { min, max, .. }, ColumnData::Float64(v)) => {
                let f = f64::from_bits(v[r]);
                f >= *min && f <= *max
            }
            (Predicate::StrEq { value, .. }, ColumnData::Str(fs)) => fs.get_bytes(r) == value.as_bytes(),
            _ => return Err("predicate type mismatch".into()),
        };
        if hit { keep_rows.push(r); }
    }
    let matched_rows = keep_rows.len();
    let out_cols = req_indices.iter().map(|&ci| {
        let src_pos = all_req.iter().position(|&i| i == ci).unwrap();
        let src = &scanned_tab.columns[src_pos];
        let data = match &src.data {
            ColumnData::Int64(v) => ColumnData::Int64(keep_rows.iter().map(|&r| v[r]).collect()),
            ColumnData::Str(fs) => ColumnData::Str(fs.permute_rows(&keep_rows)),
            ColumnData::Float64(v) => ColumnData::Float64(keep_rows.iter().map(|&r| v[r]).collect()),
        };
        let nulls = src.nulls.as_ref().map(|nm| keep_rows.iter().map(|&r| nm[r]).collect());
        Column::new(src.name.clone(), data, nulls).with_logical(src.logical_type, src.tz.clone())
    }).collect();
    Ok((Table::new(out_cols)?, matched_rows))
}

fn empty_projected_table(schema: &[SchemaField], req_indices: &[usize]) -> Result<Table, String> {
    let cols = req_indices.iter().map(|&ci| {
        let f = &schema[ci];
        let data = match f.type_tag {
            0 => ColumnData::Int64(Vec::new()),
            1 => ColumnData::Str(FlatStr::new()),
            _ => ColumnData::Float64(Vec::new()),
        };
        Column::new(f.name.clone(), data, None).with_logical(f.logical_type, f.tz.clone())
    }).collect();
    Table::new(cols)
}

pub fn decode_table(inp: &[u8]) -> Result<(Table, InspectReport), String> {
    decode_table_mt(inp, 0)
}

pub fn decode_table_mt(inp: &[u8], threads: usize) -> Result<(Table, InspectReport), String> {
    let hdr = parse_header(inp)?;
    let slices: Vec<(usize, usize)> = hdr.groups.iter().map(|g| (g.offset as usize, g.len)).collect();
    let req: Vec<usize> = (0..hdr.schema.len()).collect();
    let dec = decode_groups_parallel(inp, &hdr.schema, &slices, None, threads)?;
    let (table, first_stats) = concat_group_cols(&hdr.schema, &req, dec)?;
    let report = InspectReport {
        num_rows: hdr.total_rows,
        num_groups: hdr.groups.len(),
        order_agnostic: hdr.order_agnostic,
        total_bytes: inp.len(),
        first_group_cols: first_stats,
    };
    Ok((table, report))
}

fn groups_to_tables(
    schema: &[SchemaField],
    req_indices: &[usize],
    decoded_groups: Vec<DecodedGroup>,
) -> Result<(Vec<Table>, Vec<ColumnStats>), String> {
    if decoded_groups.is_empty() {
        return Ok((vec![empty_projected_table(schema, req_indices)?], Vec::new()));
    }
    let mut first_stats = Vec::new();
    let mut tables = Vec::with_capacity(decoded_groups.len());
    for (gi, (mut gcols, gstats)) in decoded_groups.into_iter().enumerate() {
        if gi == 0 { first_stats = gstats; }
        let mut out_cols = Vec::with_capacity(req_indices.len());
        for &ci in req_indices {
            out_cols.push(gcols[ci].take().ok_or("missing decoded col")?);
        }
        tables.push(Table::new(out_cols)?);
    }
    Ok((tables, first_stats))
}

pub fn decode_table_chunks_mt(inp: &[u8], threads: usize) -> Result<(Vec<Table>, InspectReport), String> {
    let hdr = parse_header(inp)?;
    let slices: Vec<(usize, usize)> = hdr.groups.iter().map(|g| (g.offset as usize, g.len)).collect();
    let req: Vec<usize> = (0..hdr.schema.len()).collect();
    let dec = decode_groups_parallel(inp, &hdr.schema, &slices, None, threads)?;
    let (tables, first_stats) = groups_to_tables(&hdr.schema, &req, dec)?;
    let report = InspectReport {
        num_rows: hdr.total_rows,
        num_groups: hdr.groups.len(),
        order_agnostic: hdr.order_agnostic,
        total_bytes: inp.len(),
        first_group_cols: first_stats,
    };
    Ok((tables, report))
}

pub fn decode_projected_chunks_mt(
    inp: &[u8],
    col_names: &[&str],
    only_group: Option<usize>,
    threads: usize,
) -> Result<Vec<Table>, String> {
    let hdr = parse_header(inp)?;
    let mut req_indices = Vec::new();
    let mut req_set = HashSet::new();
    for &cname in col_names {
        let idx = hdr.schema.iter().position(|f| f.name == cname)
            .ok_or_else(|| format!("column not found: {cname}"))?;
        req_indices.push(idx);
        req_set.insert(idx);
    }
    let slices: Vec<(usize, usize)> = if let Some(gi) = only_group {
        if gi >= hdr.groups.len() { return Err("group index out of range".into()); }
        vec![(hdr.groups[gi].offset as usize, hdr.groups[gi].len)]
    } else {
        hdr.groups.iter().map(|g| (g.offset as usize, g.len)).collect()
    };
    let dec = decode_groups_parallel(inp, &hdr.schema, &slices, Some(&req_set), threads)?;
    let (tables, _) = groups_to_tables(&hdr.schema, &req_indices, dec)?;
    Ok(tables)
}

pub fn decode_projected_mt(
    inp: &[u8],
    col_names: &[&str],
    only_group: Option<usize>,
    threads: usize,
) -> Result<Table, String> {
    let hdr = parse_header(inp)?;
    let mut req_indices = Vec::new();
    let mut req_set = HashSet::new();
    for &cname in col_names {
        let idx = hdr.schema.iter().position(|f| f.name == cname)
            .ok_or_else(|| format!("column not found: {cname}"))?;
        req_indices.push(idx);
        req_set.insert(idx);
    }
    let slices: Vec<(usize, usize)> = if let Some(gi) = only_group {
        if gi >= hdr.groups.len() { return Err("group index out of range".into()); }
        vec![(hdr.groups[gi].offset as usize, hdr.groups[gi].len)]
    } else {
        hdr.groups.iter().map(|g| (g.offset as usize, g.len)).collect()
    };
    let dec = decode_groups_parallel(inp, &hdr.schema, &slices, Some(&req_set), threads)?;
    let (tab, _) = concat_group_cols(&hdr.schema, &req_indices, dec)?;
    Ok(tab)
}

pub fn decode_filtered_mt(
    inp: &[u8],
    col_names: &[&str],
    pred: &Predicate,
    threads: usize,
) -> Result<(Table, FilterStats), String> {
    let hdr = parse_header(inp)?;
    let pred_col_name = match pred {
        Predicate::IntRange { col, .. } | Predicate::FloatRange { col, .. } | Predicate::StrEq { col, .. } => col.as_str(),
    };
    let pred_ci = hdr.schema.iter().position(|f| f.name == pred_col_name)
        .ok_or_else(|| format!("predicate column not found: {pred_col_name}"))?;

    let mut req_indices = Vec::new();
    let mut needed_set = HashSet::new();
    needed_set.insert(pred_ci);
    for &cname in col_names {
        let idx = hdr.schema.iter().position(|f| f.name == cname)
            .ok_or_else(|| format!("column not found: {cname}"))?;
        req_indices.push(idx);
        needed_set.insert(idx);
    }

    let mut active_slices = Vec::new();
    let mut skipped_groups = 0usize;
    for gm in &hdr.groups {
        if zone_can_skip(gm, pred_ci, pred) { skipped_groups += 1; }
        else { active_slices.push((gm.offset as usize, gm.len)); }
    }

    let total_groups = hdr.groups.len();
    let scanned_groups = active_slices.len();
    if active_slices.is_empty() {
        return Ok((
            empty_projected_table(&hdr.schema, &req_indices)?,
            FilterStats { total_groups, skipped_groups, scanned_groups: 0, matched_rows: 0 },
        ));
    }

    let dec = decode_groups_parallel(inp, &hdr.schema, &active_slices, Some(&needed_set), threads)?;
    let mut all_req: Vec<usize> = req_indices.clone();
    if !all_req.contains(&pred_ci) { all_req.push(pred_ci); }
    let (scanned_tab, _) = concat_group_cols(&hdr.schema, &all_req, dec)?;
    let (out_tab, matched_rows) = apply_row_filter(scanned_tab, &all_req, &req_indices, pred_ci, pred)?;
    Ok((out_tab, FilterStats { total_groups, skipped_groups, scanned_groups, matched_rows }))
}

// ============================================================================
// True Disk-Based File::seek Reader (Zero Full-File RAM Loading!)
// ============================================================================
fn read_u8_io<R: Read>(r: &mut R) -> Result<u8, String> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(b[0])
}

fn read_uvarint_io<R: Read>(r: &mut R) -> Result<u64, String> {
    let mut res = 0u64;
    let mut shift = 0u32;
    loop {
        let b = read_u8_io(r)?;
        res |= u64::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 { return Ok(res); }
        shift += 7;
        if shift >= 64 { return Err("uvarint overflow".into()); }
    }
}

fn read_svarint_io<R: Read>(r: &mut R) -> Result<i64, String> {
    Ok(zigzag_decode(read_uvarint_io(r)?))
}

fn read_str_io<R: Read>(r: &mut R) -> Result<String, String> {
    let len = read_uvarint_io(r)? as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    String::from_utf8(buf).map_err(|e| e.to_string())
}

fn parse_header_io(r: &mut BufReader<File>, file_size: u64) -> Result<(ParsedHeader, u64), String> {
    let mut fixed = [0u8; 6];
    r.read_exact(&mut fixed).map_err(|e| e.to_string())?;
    if &fixed[0..4] != MAGIC { return Err("invalid DSRT magic".into()); }
    if fixed[4] != VERSION { return Err(format!("unsupported DSRT version: {} (expected {VERSION})", fixed[4])); }
    let order_agnostic = (fixed[5] & 1) != 0;

    let total_rows = read_uvarint_io(r)? as usize;
    let num_cols = read_uvarint_io(r)? as usize;
    let mut schema = Vec::with_capacity(num_cols);
    for _ in 0..num_cols {
        let type_tag = read_u8_io(r)?;
        let logical_type = LogicalType::from_u8(read_u8_io(r)?)?;
        let tz = read_str_io(r)?;
        let name = read_str_io(r)?;
        schema.push(SchemaField { name, type_tag, logical_type, tz });
    }
    let num_groups = read_uvarint_io(r)? as usize;
    let mut groups = Vec::with_capacity(num_groups);
    for _ in 0..num_groups {
        let nrows = read_uvarint_io(r)? as usize;
        let len = read_uvarint_io(r)? as usize;
        let mut zones = Vec::with_capacity(num_cols);
        for f in &schema {
            let null_count = read_uvarint_io(r)? as u32;
            let has_b = read_u8_io(r)?;
            let bounds = if has_b == 0 {
                ZoneBounds::None
            } else {
                match f.type_tag {
                    0 => ZoneBounds::Int64(read_svarint_io(r)?, read_svarint_io(r)?),
                    2 => {
                        let mut b16 = [0u8; 16];
                        r.read_exact(&mut b16).map_err(|e| e.to_string())?;
                        ZoneBounds::Float64(
                            u64::from_le_bytes(b16[0..8].try_into().unwrap()),
                            u64::from_le_bytes(b16[8..16].try_into().unwrap()),
                        )
                    }
                    _ => ZoneBounds::Str(read_str_io(r)?, read_str_io(r)?),
                }
            };
            zones.push(ZoneStat { null_count, bounds });
        }
        groups.push(GroupMeta { nrows, offset: 0, len, zones });
    }

    let header_end = r.stream_position().map_err(|e| e.to_string())?;
    let mut cur_off = header_end;
    for gm in &mut groups {
        if cur_off + (gm.len as u64) > file_size {
            return Err("truncated group blob in file".into());
        }
        gm.offset = cur_off;
        cur_off += gm.len as u64;
    }
    Ok((ParsedHeader { order_agnostic, total_rows, schema, groups }, header_end))
}

fn decode_group_from_disk(
    path: &Path,
    gm_offset: u64,
    gm_len: usize,
    schema: &[SchemaField],
    needed_set: Option<&HashSet<usize>>,
    col_threads: usize,
) -> Result<(DecodedGroup, u64, usize), String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(gm_offset)).map_err(|e| e.to_string())?;

    // Full-group read: read contiguous group once & verify whole-group CRC
    if needed_set.is_none() {
        let mut gbuf = vec![0u8; gm_len];
        file.read_exact(&mut gbuf).map_err(|e| e.to_string())?;
        let res = decode_group_projected_mt(&gbuf, schema, None, col_threads)?;
        return Ok((res, gm_len as u64, schema.len()));
    }

    // Projected disk read: read ONLY the compact Column Directory, then File::seek to active columns!
    let m = schema.len();
    let mut br = BufReader::with_capacity(4096, file);
    let nrows = read_uvarint_io(&mut br)? as usize;
    let mut entries = Vec::with_capacity(m);
    for _ in 0..m {
        let ci = read_uvarint_io(&mut br)? as usize;
        let cid = ChartId::from_u8(read_u8_io(&mut br)?)?;
        let meta = read_u8_io(&mut br)?;
        let has_nulls = (meta & 1) != 0;
        let sn = (meta >> 1) & 0x0F;
        let float_scale = if sn > 0 { Some(sn - 1) } else { None };
        let nd = usize::from(read_u8_io(&mut br)?);
        let mut deps = Vec::with_capacity(nd);
        for _ in 0..nd { deps.push(read_uvarint_io(&mut br)? as usize); }
        let len = read_uvarint_io(&mut br)? as usize;
        let mut crc_b = [0u8; 4];
        br.read_exact(&mut crc_b).map_err(|e| e.to_string())?;
        let col_crc = u32::from_le_bytes(crc_b);
        entries.push(DirEntry { ci, cid, has_nulls, float_scale, deps, offset: 0, len, col_crc });
    }
    let dir_end = br.stream_position().map_err(|e| e.to_string())?;
    let dir_bytes = dir_end - gm_offset;
    let mut cur_off = dir_bytes as usize;
    for e in &mut entries {
        e.offset = cur_off;
        cur_off += e.len;
    }

    // Transitive DAG closure for Column Pruning
    let req = needed_set.unwrap();
    let mut active = vec![false; m];
    let mut stack: Vec<usize> = req.iter().copied().collect();
    let dep_map: HashMap<usize, &[usize]> = entries.iter().map(|e| (e.ci, e.deps.as_slice())).collect();
    while let Some(u) = stack.pop() {
        if u < m && !active[u] {
            active[u] = true;
            if let Some(ds) = dep_map.get(&u) {
                for &d in *ds { stack.push(d); }
            }
        }
    }
    let mut is_needed_as_dep = vec![false; m];
    for e in &entries {
        if active[e.ci] {
            for &d in &e.deps { if d < m { is_needed_as_dep[d] = true; } }
        }
    }

    // Seek directly to ONLY active column byte ranges on disk!
    let mut raw_file = br.into_inner();
    let mut col_bufs: Vec<Option<Vec<u8>>> = vec![None; m];
    let mut bytes_read = dir_bytes;
    let mut cols_read = 0usize;
    for e in &entries {
        if !active[e.ci] { continue; }
        let abs_off = gm_offset + (e.offset as u64);
        raw_file.seek(SeekFrom::Start(abs_off)).map_err(|err| err.to_string())?;
        let mut buf = vec![0u8; e.len];
        raw_file.read_exact(&mut buf).map_err(|err| err.to_string())?;
        bytes_read += e.len as u64;
        cols_read += 1;
        col_bufs[e.ci] = Some(buf);
    }

    // Decode active columns (each verified against its per-column CRC-32C)
    let mut decoded_cols: Vec<Option<Column>> = vec![None; m];
    let mut int_views: Vec<Option<Vec<i64>>> = vec![None; m];
    let mut stats: Vec<Option<ColumnStats>> = vec![None; m];
    for e in &entries {
        if !active[e.ci] { continue; }
        let cslice = col_bufs[e.ci].as_deref().unwrap();
        let (ci, col, iv, st) = decode_single_entry(e, cslice, nrows, schema, &decoded_cols, &int_views, is_needed_as_dep[e.ci], true)?;
        decoded_cols[ci] = Some(col);
        int_views[ci] = iv;
        stats[ci] = Some(st);
    }
    let st: Vec<ColumnStats> = stats.into_iter().flatten().collect();
    Ok(((decoded_cols, st), bytes_read, cols_read))
}

/// True Disk-Based Reader for DSRT v8 files using `File::seek` (never loads entire file into RAM).
pub struct DasrFileReader {
    path: PathBuf,
    file_size: u64,
    header_bytes: u64,
    hdr: ParsedHeader,
}

impl DasrFileReader {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let p = path.as_ref().to_path_buf();
        let file = File::open(&p).map_err(|e| e.to_string())?;
        let file_size = file.metadata().map_err(|e| e.to_string())?.len();
        let mut br = BufReader::with_capacity(64 * 1024, file);
        let (hdr, header_bytes) = parse_header_io(&mut br, file_size)?;
        Ok(Self { path: p, file_size, header_bytes, hdr })
    }

    pub fn schema(&self) -> &[SchemaField] { &self.hdr.schema }
    pub fn num_rows(&self) -> usize { self.hdr.total_rows }
    pub fn num_groups(&self) -> usize { self.hdr.groups.len() }
    pub fn file_size(&self) -> u64 { self.file_size }

    fn decode_selected_groups_disk(
        &self,
        group_indices: &[usize],
        needed_set: Option<&HashSet<usize>>,
        threads: usize,
    ) -> Result<(Vec<DecodedGroup>, u64, usize), String> {
        let ng = group_indices.len();
        let avail = if threads == 0 {
            std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
        } else {
            threads.max(1)
        };
        let nt = avail.min(ng.max(1));
        let col_threads = (avail / nt.max(1)).clamp(1, 4);

        if nt <= 1 {
            let mut out = Vec::with_capacity(ng);
            let mut total_b = self.header_bytes;
            let mut total_c = 0usize;
            for &gi in group_indices {
                let gm = &self.hdr.groups[gi];
                let (dg, b, c) = decode_group_from_disk(&self.path, gm.offset, gm.len, &self.hdr.schema, needed_set, col_threads)?;
                out.push(dg);
                total_b += b;
                total_c += c;
            }
            return Ok((out, total_b, total_c));
        }

        let next_idx = AtomicUsize::new(0);
        let path_ref = &self.path;
        let schema_ref = &self.hdr.schema;
        let groups_ref = &self.hdr.groups;
        type DiskWorkerItem = (usize, DecodedGroup, u64, usize);
        let mut per_thread: Vec<Result<Vec<DiskWorkerItem>, String>> = (0..nt).map(|_| Ok(Vec::new())).collect();
        std::thread::scope(|scope| {
            for slot in &mut per_thread {
                let nr = &next_idx;
                scope.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let idx = nr.fetch_add(1, Ordering::Relaxed);
                        if idx >= ng { break; }
                        let gm = &groups_ref[group_indices[idx]];
                        match decode_group_from_disk(path_ref, gm.offset, gm.len, schema_ref, needed_set, col_threads) {
                            Ok((dg, b, c)) => local.push((idx, dg, b, c)),
                            Err(e) => { *slot = Err(e); return; }
                        }
                    }
                    *slot = Ok(local);
                });
            }
        });

        let mut ordered: Vec<Option<DecodedGroup>> = vec![None; ng];
        let mut total_b = self.header_bytes;
        let mut total_c = 0usize;
        for res in per_thread {
            for (idx, dg, b, c) in res? {
                ordered[idx] = Some(dg);
                total_b += b;
                total_c += c;
            }
        }
        Ok((ordered.into_iter().map(|x| x.unwrap()).collect(), total_b, total_c))
    }

    pub fn read_all(&self, threads: usize) -> Result<(Table, InspectReport, DiskReadStats), String> {
        let gidx: Vec<usize> = (0..self.hdr.groups.len()).collect();
        let req: Vec<usize> = (0..self.hdr.schema.len()).collect();
        let (dec, bytes_read, cols_read) = self.decode_selected_groups_disk(&gidx, None, threads)?;
        let (tab, first_stats) = concat_group_cols(&self.hdr.schema, &req, dec)?;
        let rep = InspectReport {
            num_rows: self.hdr.total_rows,
            num_groups: self.hdr.groups.len(),
            order_agnostic: self.hdr.order_agnostic,
            total_bytes: self.file_size as usize,
            first_group_cols: first_stats,
        };
        let dstat = DiskReadStats {
            file_size: self.file_size,
            bytes_read,
            total_groups: self.hdr.groups.len(),
            skipped_groups: 0,
            cols_read,
            total_cols: self.hdr.schema.len() * self.hdr.groups.len(),
        };
        Ok((tab, rep, dstat))
    }

    pub fn read_projected(
        &self,
        col_names: &[&str],
        only_group: Option<usize>,
        threads: usize,
    ) -> Result<(Table, DiskReadStats), String> {
        let mut req_indices = Vec::new();
        let mut req_set = HashSet::new();
        for &cname in col_names {
            let idx = self.hdr.schema.iter().position(|f| f.name == cname)
                .ok_or_else(|| format!("column not found: {cname}"))?;
            req_indices.push(idx);
            req_set.insert(idx);
        }
        let gidx: Vec<usize> = if let Some(gi) = only_group {
            if gi >= self.hdr.groups.len() { return Err("group index out of range".into()); }
            vec![gi]
        } else {
            (0..self.hdr.groups.len()).collect()
        };
        let skipped = self.hdr.groups.len() - gidx.len();
        let (dec, bytes_read, cols_read) = self.decode_selected_groups_disk(&gidx, Some(&req_set), threads)?;
        let (tab, _) = concat_group_cols(&self.hdr.schema, &req_indices, dec)?;
        let dstat = DiskReadStats {
            file_size: self.file_size,
            bytes_read,
            total_groups: self.hdr.groups.len(),
            skipped_groups: skipped,
            cols_read,
            total_cols: self.hdr.schema.len() * self.hdr.groups.len(),
        };
        Ok((tab, dstat))
    }

    pub fn read_all_chunks(&self, threads: usize) -> Result<(Vec<Table>, InspectReport, DiskReadStats), String> {
        let gidx: Vec<usize> = (0..self.hdr.groups.len()).collect();
        let req: Vec<usize> = (0..self.hdr.schema.len()).collect();
        let (dec, bytes_read, cols_read) = self.decode_selected_groups_disk(&gidx, None, threads)?;
        let (tables, first_stats) = groups_to_tables(&self.hdr.schema, &req, dec)?;
        let rep = InspectReport {
            num_rows: self.hdr.total_rows,
            num_groups: self.hdr.groups.len(),
            order_agnostic: self.hdr.order_agnostic,
            total_bytes: self.file_size as usize,
            first_group_cols: first_stats,
        };
        let dstat = DiskReadStats {
            file_size: self.file_size,
            bytes_read,
            total_groups: self.hdr.groups.len(),
            skipped_groups: 0,
            cols_read,
            total_cols: self.hdr.schema.len() * self.hdr.groups.len(),
        };
        Ok((tables, rep, dstat))
    }

    pub fn read_projected_chunks(
        &self,
        col_names: &[&str],
        only_group: Option<usize>,
        threads: usize,
    ) -> Result<(Vec<Table>, DiskReadStats), String> {
        let mut req_indices = Vec::new();
        let mut req_set = HashSet::new();
        for &cname in col_names {
            let idx = self.hdr.schema.iter().position(|f| f.name == cname)
                .ok_or_else(|| format!("column not found: {cname}"))?;
            req_indices.push(idx);
            req_set.insert(idx);
        }
        let gidx: Vec<usize> = if let Some(gi) = only_group {
            if gi >= self.hdr.groups.len() { return Err("group index out of range".into()); }
            vec![gi]
        } else {
            (0..self.hdr.groups.len()).collect()
        };
        let skipped = self.hdr.groups.len() - gidx.len();
        let (dec, bytes_read, cols_read) = self.decode_selected_groups_disk(&gidx, Some(&req_set), threads)?;
        let (tables, _) = groups_to_tables(&self.hdr.schema, &req_indices, dec)?;
        let dstat = DiskReadStats {
            file_size: self.file_size,
            bytes_read,
            total_groups: self.hdr.groups.len(),
            skipped_groups: skipped,
            cols_read,
            total_cols: self.hdr.schema.len() * self.hdr.groups.len(),
        };
        Ok((tables, dstat))
    }

    pub fn read_filtered(
        &self,
        col_names: &[&str],
        pred: &Predicate,
        threads: usize,
    ) -> Result<(Table, FilterStats, DiskReadStats), String> {
        let pred_col_name = match pred {
            Predicate::IntRange { col, .. } | Predicate::FloatRange { col, .. } | Predicate::StrEq { col, .. } => col.as_str(),
        };
        let pred_ci = self.hdr.schema.iter().position(|f| f.name == pred_col_name)
            .ok_or_else(|| format!("predicate column not found: {pred_col_name}"))?;

        let mut req_indices = Vec::new();
        let mut needed_set = HashSet::new();
        needed_set.insert(pred_ci);
        for &cname in col_names {
            let idx = self.hdr.schema.iter().position(|f| f.name == cname)
                .ok_or_else(|| format!("column not found: {cname}"))?;
            req_indices.push(idx);
            needed_set.insert(idx);
        }

        let mut active_gidx = Vec::new();
        let mut skipped_groups = 0usize;
        for (gi, gm) in self.hdr.groups.iter().enumerate() {
            if zone_can_skip(gm, pred_ci, pred) { skipped_groups += 1; }
            else { active_gidx.push(gi); }
        }

        let total_groups = self.hdr.groups.len();
        if active_gidx.is_empty() {
            return Ok((
                empty_projected_table(&self.hdr.schema, &req_indices)?,
                FilterStats { total_groups, skipped_groups, scanned_groups: 0, matched_rows: 0 },
                DiskReadStats {
                    file_size: self.file_size,
                    bytes_read: self.header_bytes,
                    total_groups,
                    skipped_groups,
                    cols_read: 0,
                    total_cols: self.hdr.schema.len() * total_groups,
                },
            ));
        }

        let (dec, bytes_read, cols_read) = self.decode_selected_groups_disk(&active_gidx, Some(&needed_set), threads)?;
        let mut all_req: Vec<usize> = req_indices.clone();
        if !all_req.contains(&pred_ci) { all_req.push(pred_ci); }
        let (scanned_tab, _) = concat_group_cols(&self.hdr.schema, &all_req, dec)?;
        let (out_tab, matched_rows) = apply_row_filter(scanned_tab, &all_req, &req_indices, pred_ci, pred)?;
        let fstat = FilterStats { total_groups, skipped_groups, scanned_groups: active_gidx.len(), matched_rows };
        let dstat = DiskReadStats {
            file_size: self.file_size,
            bytes_read,
            total_groups,
            skipped_groups,
            cols_read,
            total_cols: self.hdr.schema.len() * total_groups,
        };
        Ok((out_tab, fstat, dstat))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_v5_recursive_iso_ts_and_mt_determinism() {
        let n = 2000usize;
        let mut isos = FlatStr::new();
        let mut urls = FlatStr::new();
        for i in 0..n {
            let hh = (i / 3600) % 24;
            let mm = (i / 60) % 60;
            let ss = i % 60;
            let ms = (i * 137) % 1000;
            isos.push_str(&format!("2026-05-12T{hh:02}:{mm:02}:{ss:02}.{ms:03}Z"));
            urls.push_str(&format!("https://api.dasr.io/v2/users/{:06}/detail", 100000 + i));
        }
        let tab = Table::new(vec![
            Column::new("iso_ts".into(), ColumnData::Str(isos), None),
            Column::new("url".into(), ColumnData::Str(urls), None),
        ]).unwrap();

        let b1 = encode_table(&tab, EncodeOptions { row_group_size: 1000, order_agnostic: false, threads: 1 }).unwrap();
        let b4 = encode_table(&tab, EncodeOptions { row_group_size: 1000, order_agnostic: false, threads: 4 }).unwrap();
        assert_eq!(b1, b4);

        let (dec, rep) = decode_table_mt(&b4, 4).unwrap();
        assert_eq!(dec, tab);
        assert_eq!(rep.first_group_cols[0].chart, ChartId::StrSplitToken);
        assert_eq!(rep.first_group_cols[1].chart, ChartId::StrSplitToken);
    }

    #[test]
    fn test_v8_logical_types_and_file_seek_partial_io() {
        let n = 4000usize;
        let ts: Vec<i64> = (0..n).map(|i| 1_700_000_000_000_000 + (i as i64) * 1_000_000).collect();
        let flags: Vec<i64> = (0..n).map(|i| i64::from(i % 3 == 0)).collect();
        let mut s1 = 0x1234_5678_9ABC_DEF0u64;
        let mut s2 = 0xCAFE_BABE_DEAD_BEEFu64;
        let next_u16 = |st: &mut u64| -> i64 {
            *st ^= *st << 13; *st ^= *st >> 7; *st ^= *st << 17;
            (*st & 0xFFFF) as i64
        };
        let noise1: Vec<i64> = (0..n).map(|_| next_u16(&mut s1)).collect();
        let noise2: Vec<i64> = (0..n).map(|_| next_u16(&mut s2)).collect();
        let f32_as_f64: Vec<u64> = (0..n).map(|i| ((i as f32 * 0.25) as f64).to_bits()).collect();

        let tab = Table::new(vec![
            Column::new("ts_us".into(), ColumnData::Int64(ts), None).with_logical(LogicalType::TimestampUs, "UTC".into()),
            Column::new("is_ok".into(), ColumnData::Int64(flags), None).with_logical(LogicalType::Bool, String::new()),
            Column::new("noise1".into(), ColumnData::Int64(noise1), None).with_logical(LogicalType::Int32, String::new()),
            Column::new("noise2".into(), ColumnData::Int64(noise2), None).with_logical(LogicalType::Date32, String::new()),
            Column::new("score".into(), ColumnData::Float64(f32_as_f64), None).with_logical(LogicalType::Float32, String::new()),
        ]).unwrap();

        let bytes = encode_table(&tab, EncodeOptions { row_group_size: 500, order_agnostic: false, threads: 0 }).unwrap();
        let tmp = std::env::temp_dir().join("dasr_v8_seek_test.dsr");
        std::fs::write(&tmp, &bytes).unwrap();

        let reader = DasrFileReader::open(&tmp).unwrap();
        assert_eq!(reader.num_groups(), 8);
        assert_eq!(reader.schema()[0].logical_type, LogicalType::TimestampUs);
        assert_eq!(reader.schema()[0].tz, "UTC");
        assert_eq!(reader.schema()[1].logical_type, LogicalType::Bool);
        assert_eq!(reader.schema()[4].logical_type, LogicalType::Float32);

        // Zone-Map Pushdown + File::seek Column Pruning: query 1 group & 2 of 5 columns (skipping heavy noise1/noise2!)
        let q_min = 1_700_003_600_000_000i64;
        let q_max = 1_700_003_700_000_000i64;
        let (flt, fstat, dstat) = reader.read_filtered(
            &["ts_us", "score"],
            &Predicate::IntRange { col: "ts_us".into(), min: q_min, max: q_max },
            0,
        ).unwrap();
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(fstat.skipped_groups, 7);
        assert_eq!(fstat.matched_rows, 101);
        assert_eq!(flt.columns[0].logical_type, LogicalType::TimestampUs);
        assert_eq!(flt.columns[0].tz, "UTC");
        assert_eq!(flt.columns[1].logical_type, LogicalType::Float32);
        // Proof that File::seek read far less than the full file (< 15% of file bytes)!
        assert!(dstat.bytes_read * 7 < dstat.file_size, "expected <15% I/O, read {} / {}", dstat.bytes_read, dstat.file_size);
    }
}
