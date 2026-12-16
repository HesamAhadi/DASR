//! C-ABI bindings for **DASR-Table v0.9.0** (`dasr.dll` / `libdasr.so`).
//! Supports full Apache Arrow logical types and true disk `File::seek` partial I/O.

use dasr_codec::{
    decode_filtered_mt, decode_projected_chunks_mt, decode_projected_mt, decode_table_chunks_mt,
    decode_table_mt, encode_table, DasrFileReader,
    EncodeOptions, Predicate,
};
use dasr_core::{Column, ColumnData, FlatStr, LogicalType, Table};
use std::ffi::c_char;
use std::panic::catch_unwind;

pub const DASR_ABI_VERSION: u32 = 2;
static VERSION_CSTR: &[u8] = b"0.9.0\0";

pub const DASR_OK: i32 = 0;
pub const DASR_ERR_NULL: i32 = -1;
pub const DASR_ERR_ARG: i32 = -2;
pub const DASR_ERR_CODEC: i32 = -3;
pub const DASR_ERR_PANIC: i32 = -99;

pub struct DasrTableBuilder {
    num_rows: usize,
    columns: Vec<Column>,
}

enum FlatCol {
    Int64(Vec<i64>),
    Float64(Vec<u64>),
    Str { offsets: Vec<i32>, bytes: Vec<u8> },
}

struct MaterializedCol {
    name: Vec<u8>,
    type_tag: u8,
    logical_type: u8,
    tz: Vec<u8>,
    valid_bitmap: Vec<u8>,
    data: FlatCol,
}

pub struct DasrTableHandle {
    num_rows: usize,
    cols: Vec<MaterializedCol>,
}

pub struct DasrChunkedHandle {
    total_rows: usize,
    schema_cols: usize,
    chunks: Vec<DasrTableHandle>,
}

fn arrow_valid_bitmap_to_nulls(bitmap: *const u8, n: usize) -> Option<Vec<bool>> {
    if bitmap.is_null() || n == 0 { return None; }
    let nbytes = n.div_ceil(8);
    let slice = unsafe { std::slice::from_raw_parts(bitmap, nbytes) };
    let mut nulls = vec![false; n];
    let mut any_null = false;
    for (i, slot) in nulls.iter_mut().enumerate() {
        let valid = (slice[i >> 3] >> (i & 7)) & 1;
        if valid == 0 {
            *slot = true;
            any_null = true;
        }
    }
    if any_null { Some(nulls) } else { None }
}

fn nulls_to_arrow_valid_bitmap(nulls: Option<&[bool]>) -> Vec<u8> {
    let Some(nm) = nulls else { return Vec::new(); };
    let mut bm = vec![0u8; nm.len().div_ceil(8)];
    for (i, &is_null) in nm.iter().enumerate() {
        if !is_null { bm[i >> 3] |= 1u8 << (i & 7); }
    }
    bm
}

fn table_to_handle(tab: Table) -> DasrTableHandle {
    let num_rows = tab.num_rows;
    let cols = tab.columns.into_iter().map(|c| {
        let type_tag = c.data.type_tag();
        let logical_type = c.logical_type as u8;
        let tz = c.tz.into_bytes();
        let valid_bitmap = nulls_to_arrow_valid_bitmap(c.nulls.as_deref());
        let data = match c.data {
            ColumnData::Int64(v) => FlatCol::Int64(v),
            ColumnData::Float64(v) => FlatCol::Float64(v),
            ColumnData::Str(fs) => FlatCol::Str { offsets: fs.offsets, bytes: fs.bytes },
        };
        MaterializedCol { name: c.name.into_bytes(), type_tag, logical_type, tz, valid_bitmap, data }
    }).collect();
    DasrTableHandle { num_rows, cols }
}

fn tables_to_chunked_handle(tables: Vec<Table>, threads: usize) -> DasrChunkedHandle {
    let total_rows: usize = tables.iter().map(|t| t.num_rows).sum();
    let schema_cols = tables.first().map(|t| t.columns.len()).unwrap_or(0);
    let nc = tables.len();
    let avail = if threads == 0 {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
    } else {
        threads.max(1)
    };
    let chunks: Vec<DasrTableHandle> = if nc <= 1 || avail <= 1 {
        tables.into_iter().map(table_to_handle).collect()
    } else {
        let nt = avail.min(nc);
        let chunk_sz = nc.div_ceil(nt);
        let mut pairs: Vec<(Option<Table>, Option<DasrTableHandle>)> =
            tables.into_iter().map(|t| (Some(t), None)).collect();
        std::thread::scope(|scope| {
            for slice in pairs.chunks_mut(chunk_sz) {
                scope.spawn(move || {
                    for (t_opt, h_opt) in slice.iter_mut() {
                        *h_opt = Some(table_to_handle(t_opt.take().unwrap()));
                    }
                });
            }
        });
        pairs.into_iter().map(|(_, h)| h.unwrap()).collect()
    };
    DasrChunkedHandle { total_rows, schema_cols, chunks }
}

#[no_mangle]
pub extern "C" fn dasr_abi_version() -> u32 { DASR_ABI_VERSION }

#[no_mangle]
pub extern "C" fn dasr_version_string() -> *const c_char { VERSION_CSTR.as_ptr() as *const c_char }

#[no_mangle]
pub extern "C" fn dasr_builder_new(num_rows: usize) -> *mut DasrTableBuilder {
    Box::into_raw(Box::new(DasrTableBuilder { num_rows, columns: Vec::new() }))
}

/// # Safety
/// `b` must be a valid builder handle, `name_ptr` valid UTF-8, `data_ptr` length `num_rows`.
#[no_mangle]
pub unsafe extern "C" fn dasr_builder_add_i64(
    b: *mut DasrTableBuilder,
    name_ptr: *const u8,
    name_len: usize,
    data_ptr: *const i64,
    valid_bitmap_ptr: *const u8,
) -> i32 {
    catch_unwind(|| {
        if b.is_null() || name_ptr.is_null() || (data_ptr.is_null() && unsafe { (*b).num_rows > 0 }) {
            return DASR_ERR_NULL;
        }
        let builder = unsafe { &mut *b };
        let Ok(name) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(name_ptr, name_len) }) else {
            return DASR_ERR_ARG;
        };
        let vals = if builder.num_rows == 0 { Vec::new() } else {
            unsafe { std::slice::from_raw_parts(data_ptr, builder.num_rows) }.to_vec()
        };
        let nulls = arrow_valid_bitmap_to_nulls(valid_bitmap_ptr, builder.num_rows);
        builder.columns.push(Column::new(name.to_string(), ColumnData::Int64(vals), nulls));
        DASR_OK
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// `b` must be a valid builder handle, `name_ptr` valid UTF-8, `data_ptr` length `num_rows`.
#[no_mangle]
pub unsafe extern "C" fn dasr_builder_add_f64(
    b: *mut DasrTableBuilder,
    name_ptr: *const u8,
    name_len: usize,
    data_ptr: *const f64,
    valid_bitmap_ptr: *const u8,
) -> i32 {
    catch_unwind(|| {
        if b.is_null() || name_ptr.is_null() || (data_ptr.is_null() && unsafe { (*b).num_rows > 0 }) {
            return DASR_ERR_NULL;
        }
        let builder = unsafe { &mut *b };
        let Ok(name) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(name_ptr, name_len) }) else {
            return DASR_ERR_ARG;
        };
        let vals = if builder.num_rows == 0 { Vec::new() } else {
            unsafe { std::slice::from_raw_parts(data_ptr as *const u64, builder.num_rows) }.to_vec()
        };
        let nulls = arrow_valid_bitmap_to_nulls(valid_bitmap_ptr, builder.num_rows);
        builder.columns.push(Column::new(name.to_string(), ColumnData::Float64(vals), nulls));
        DASR_OK
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// `offsets_ptr` must have `num_rows + 1` Arrow `i32` byte offsets into `bytes_ptr`.
#[no_mangle]
pub unsafe extern "C" fn dasr_builder_add_str(
    b: *mut DasrTableBuilder,
    name_ptr: *const u8,
    name_len: usize,
    offsets_ptr: *const i32,
    bytes_ptr: *const u8,
    valid_bitmap_ptr: *const u8,
) -> i32 {
    catch_unwind(|| {
        if b.is_null() || name_ptr.is_null() || offsets_ptr.is_null() { return DASR_ERR_NULL; }
        let builder = unsafe { &mut *b };
        let Ok(name) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(name_ptr, name_len) }) else {
            return DASR_ERR_ARG;
        };
        let n = builder.num_rows;
        let offs = unsafe { std::slice::from_raw_parts(offsets_ptr, n + 1) };
        let total_bytes = offs[n] as usize;
        let raw = if total_bytes == 0 {
            &[][..]
        } else if bytes_ptr.is_null() {
            return DASR_ERR_NULL;
        } else {
            unsafe { std::slice::from_raw_parts(bytes_ptr, total_bytes) }
        };
        let nulls = arrow_valid_bitmap_to_nulls(valid_bitmap_ptr, n);
        let Ok(fs) = FlatStr::from_raw(offs.to_vec(), raw.to_vec()) else { return DASR_ERR_ARG; };
        builder.columns.push(Column::new(name.to_string(), ColumnData::Str(fs), nulls));
        DASR_OK
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// Tags the most recently added column with its Arrow `LogicalType` and optional timezone UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn dasr_builder_set_last_logical(
    b: *mut DasrTableBuilder,
    logical_type: u8,
    tz_ptr: *const u8,
    tz_len: usize,
) -> i32 {
    catch_unwind(|| {
        if b.is_null() { return DASR_ERR_NULL; }
        let builder = unsafe { &mut *b };
        let Some(col) = builder.columns.last_mut() else { return DASR_ERR_ARG; };
        let Ok(lt) = LogicalType::from_u8(logical_type) else { return DASR_ERR_ARG; };
        let tz = if tz_ptr.is_null() || tz_len == 0 {
            String::new()
        } else {
            let Ok(s) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(tz_ptr, tz_len) }) else {
                return DASR_ERR_ARG;
            };
            s.to_string()
        };
        col.logical_type = lt;
        col.tz = tz;
        DASR_OK
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// `b`, `out_ptr`, `out_len` must be valid non-null pointers. Free returned bytes with `dasr_free_bytes`.
#[no_mangle]
pub unsafe extern "C" fn dasr_builder_encode(
    b: *const DasrTableBuilder,
    row_group_size: u32,
    order_agnostic: u8,
    threads: u32,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    catch_unwind(|| {
        if b.is_null() || out_ptr.is_null() || out_len.is_null() { return DASR_ERR_NULL; }
        let builder = unsafe { &*b };
        let Ok(tab) = Table::new(builder.columns.clone()) else { return DASR_ERR_ARG; };
        let rg = if row_group_size == 0 { dasr_codec::DEFAULT_ROW_GROUP_SIZE } else { row_group_size as usize };
        let opts = EncodeOptions { row_group_size: rg, order_agnostic: order_agnostic != 0, threads: threads as usize };
        match encode_table(&tab, opts) {
            Ok(bytes) => {
                let boxed = bytes.into_boxed_slice();
                unsafe {
                    *out_len = boxed.len();
                    *out_ptr = Box::into_raw(boxed) as *mut u8;
                }
                DASR_OK
            }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// `b` must be a handle returned by `dasr_builder_new`.
#[no_mangle]
pub unsafe extern "C" fn dasr_builder_free(b: *mut DasrTableBuilder) {
    if !b.is_null() { drop(unsafe { Box::from_raw(b) }); }
}

/// # Safety
/// `ptr` and `len` must match the exact allocation returned by `dasr_builder_encode`.
#[no_mangle]
pub unsafe extern "C" fn dasr_free_bytes(ptr: *mut u8, len: usize) {
    if !ptr.is_null() && len > 0 {
        let _ = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) };
    }
}

/// # Safety
/// In-memory full decode.
#[no_mangle]
pub unsafe extern "C" fn dasr_decode(
    data_ptr: *const u8,
    data_len: usize,
    threads: u32,
    out_handle: *mut *mut DasrTableHandle,
) -> i32 {
    catch_unwind(|| {
        if data_ptr.is_null() || out_handle.is_null() { return DASR_ERR_NULL; }
        let inp = unsafe { std::slice::from_raw_parts(data_ptr, data_len) };
        match decode_table_mt(inp, threads as usize) {
            Ok((tab, _)) => { unsafe { *out_handle = Box::into_raw(Box::new(table_to_handle(tab))); } DASR_OK }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// In-memory column-pruned decode.
#[no_mangle]
pub unsafe extern "C" fn dasr_decode_projected(
    data_ptr: *const u8,
    data_len: usize,
    cols_csv_ptr: *const u8,
    cols_csv_len: usize,
    group_idx: i32,
    threads: u32,
    out_handle: *mut *mut DasrTableHandle,
) -> i32 {
    catch_unwind(|| {
        if data_ptr.is_null() || cols_csv_ptr.is_null() || out_handle.is_null() { return DASR_ERR_NULL; }
        let inp = unsafe { std::slice::from_raw_parts(data_ptr, data_len) };
        let Ok(csv) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(cols_csv_ptr, cols_csv_len) }) else {
            return DASR_ERR_ARG;
        };
        let cols: Vec<&str> = csv.split(',').filter(|s| !s.is_empty()).collect();
        let grp = if group_idx < 0 { None } else { Some(group_idx as usize) };
        match decode_projected_mt(inp, &cols, grp, threads as usize) {
            Ok(tab) => { unsafe { *out_handle = Box::into_raw(Box::new(table_to_handle(tab))); } DASR_OK }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// In-memory O(1) Zone-Map Predicate Pushdown on an `Int64` (or Timestamp/Date) range `[min_v, max_v]`.
#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn dasr_decode_filter_i64_range(
    data_ptr: *const u8,
    data_len: usize,
    cols_csv_ptr: *const u8,
    cols_csv_len: usize,
    filter_col_ptr: *const u8,
    filter_col_len: usize,
    min_v: i64,
    max_v: i64,
    threads: u32,
    out_handle: *mut *mut DasrTableHandle,
    out_skipped_groups: *mut u32,
    out_total_groups: *mut u32,
) -> i32 {
    catch_unwind(|| {
        if data_ptr.is_null() || cols_csv_ptr.is_null() || filter_col_ptr.is_null() || out_handle.is_null() {
            return DASR_ERR_NULL;
        }
        let inp = unsafe { std::slice::from_raw_parts(data_ptr, data_len) };
        let Ok(csv) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(cols_csv_ptr, cols_csv_len) }) else { return DASR_ERR_ARG; };
        let Ok(fcol) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(filter_col_ptr, filter_col_len) }) else { return DASR_ERR_ARG; };
        let cols: Vec<&str> = csv.split(',').filter(|s| !s.is_empty()).collect();
        let pred = Predicate::IntRange { col: fcol.to_string(), min: min_v, max: max_v };
        match decode_filtered_mt(inp, &cols, &pred, threads as usize) {
            Ok((tab, st)) => {
                unsafe {
                    *out_handle = Box::into_raw(Box::new(table_to_handle(tab)));
                    if !out_skipped_groups.is_null() { *out_skipped_groups = st.skipped_groups as u32; }
                    if !out_total_groups.is_null() { *out_total_groups = st.total_groups as u32; }
                }
                DASR_OK
            }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// True Disk `File::seek` full-table read directly from a UTF-8 file path.
#[no_mangle]
pub unsafe extern "C" fn dasr_file_read_all(
    path_ptr: *const u8,
    path_len: usize,
    threads: u32,
    out_handle: *mut *mut DasrTableHandle,
    out_bytes_read: *mut u64,
    out_file_size: *mut u64,
) -> i32 {
    catch_unwind(|| {
        if path_ptr.is_null() || out_handle.is_null() { return DASR_ERR_NULL; }
        let Ok(path) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(path_ptr, path_len) }) else { return DASR_ERR_ARG; };
        let Ok(reader) = DasrFileReader::open(path) else { return DASR_ERR_CODEC; };
        match reader.read_all(threads as usize) {
            Ok((tab, _, ds)) => {
                unsafe {
                    *out_handle = Box::into_raw(Box::new(table_to_handle(tab)));
                    if !out_bytes_read.is_null() { *out_bytes_read = ds.bytes_read; }
                    if !out_file_size.is_null() { *out_file_size = ds.file_size; }
                }
                DASR_OK
            }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// True Disk `File::seek` Column Pruning directly from path (reads ONLY needed columns & DAG bases).
#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn dasr_file_read_projected(
    path_ptr: *const u8,
    path_len: usize,
    cols_csv_ptr: *const u8,
    cols_csv_len: usize,
    group_idx: i32,
    threads: u32,
    out_handle: *mut *mut DasrTableHandle,
    out_bytes_read: *mut u64,
    out_file_size: *mut u64,
) -> i32 {
    catch_unwind(|| {
        if path_ptr.is_null() || cols_csv_ptr.is_null() || out_handle.is_null() { return DASR_ERR_NULL; }
        let Ok(path) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(path_ptr, path_len) }) else { return DASR_ERR_ARG; };
        let Ok(csv) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(cols_csv_ptr, cols_csv_len) }) else { return DASR_ERR_ARG; };
        let cols: Vec<&str> = csv.split(',').filter(|s| !s.is_empty()).collect();
        let grp = if group_idx < 0 { None } else { Some(group_idx as usize) };
        let Ok(reader) = DasrFileReader::open(path) else { return DASR_ERR_CODEC; };
        match reader.read_projected(&cols, grp, threads as usize) {
            Ok((tab, ds)) => {
                unsafe {
                    *out_handle = Box::into_raw(Box::new(table_to_handle(tab)));
                    if !out_bytes_read.is_null() { *out_bytes_read = ds.bytes_read; }
                    if !out_file_size.is_null() { *out_file_size = ds.file_size; }
                }
                DASR_OK
            }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// True Disk `File::seek` Zone-Map Predicate Pushdown + Column Pruning without loading file into RAM.
#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn dasr_file_read_filter_i64_range(
    path_ptr: *const u8,
    path_len: usize,
    cols_csv_ptr: *const u8,
    cols_csv_len: usize,
    filter_col_ptr: *const u8,
    filter_col_len: usize,
    min_v: i64,
    max_v: i64,
    threads: u32,
    out_handle: *mut *mut DasrTableHandle,
    out_skipped_groups: *mut u32,
    out_total_groups: *mut u32,
    out_bytes_read: *mut u64,
    out_file_size: *mut u64,
) -> i32 {
    catch_unwind(|| {
        if path_ptr.is_null() || cols_csv_ptr.is_null() || filter_col_ptr.is_null() || out_handle.is_null() {
            return DASR_ERR_NULL;
        }
        let Ok(path) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(path_ptr, path_len) }) else { return DASR_ERR_ARG; };
        let Ok(csv) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(cols_csv_ptr, cols_csv_len) }) else { return DASR_ERR_ARG; };
        let Ok(fcol) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(filter_col_ptr, filter_col_len) }) else { return DASR_ERR_ARG; };
        let cols: Vec<&str> = csv.split(',').filter(|s| !s.is_empty()).collect();
        let pred = Predicate::IntRange { col: fcol.to_string(), min: min_v, max: max_v };
        let Ok(reader) = DasrFileReader::open(path) else { return DASR_ERR_CODEC; };
        match reader.read_filtered(&cols, &pred, threads as usize) {
            Ok((tab, st, ds)) => {
                unsafe {
                    *out_handle = Box::into_raw(Box::new(table_to_handle(tab)));
                    if !out_skipped_groups.is_null() { *out_skipped_groups = st.skipped_groups as u32; }
                    if !out_total_groups.is_null() { *out_total_groups = st.total_groups as u32; }
                    if !out_bytes_read.is_null() { *out_bytes_read = ds.bytes_read; }
                    if !out_file_size.is_null() { *out_file_size = ds.file_size; }
                }
                DASR_OK
            }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// `h` must be a valid handle returned by `dasr_decode*` or `dasr_file_read*`.
#[no_mangle]
pub unsafe extern "C" fn dasr_table_num_rows(h: *const DasrTableHandle) -> usize {
    if h.is_null() { 0 } else { unsafe { (*h).num_rows } }
}

/// # Safety
/// `h` must be a valid handle returned by `dasr_decode*` or `dasr_file_read*`.
#[no_mangle]
pub unsafe extern "C" fn dasr_table_num_cols(h: *const DasrTableHandle) -> usize {
    if h.is_null() { 0 } else { unsafe { (*h).cols.len() } }
}

/// # Safety
/// Reads column physical metadata (`type_tag`: 0=Int64, 1=Str, 2=Float64).
#[no_mangle]
pub unsafe extern "C" fn dasr_table_col_info(
    h: *const DasrTableHandle,
    col_idx: usize,
    out_name_ptr: *mut *const u8,
    out_name_len: *mut usize,
    out_type_tag: *mut u8,
    out_has_nulls: *mut u8,
) -> i32 {
    if h.is_null() { return DASR_ERR_NULL; }
    let handle = unsafe { &*h };
    let Some(c) = handle.cols.get(col_idx) else { return DASR_ERR_ARG; };
    unsafe {
        if !out_name_ptr.is_null() { *out_name_ptr = c.name.as_ptr(); }
        if !out_name_len.is_null() { *out_name_len = c.name.len(); }
        if !out_type_tag.is_null() { *out_type_tag = c.type_tag; }
        if !out_has_nulls.is_null() { *out_has_nulls = u8::from(!c.valid_bitmap.is_empty()); }
    }
    DASR_OK
}

/// # Safety
/// Reads column Arrow `LogicalType` tag (0..=15) and optional timezone UTF-8 slice.
#[no_mangle]
pub unsafe extern "C" fn dasr_table_col_logical(
    h: *const DasrTableHandle,
    col_idx: usize,
    out_logical_type: *mut u8,
    out_tz_ptr: *mut *const u8,
    out_tz_len: *mut usize,
) -> i32 {
    if h.is_null() { return DASR_ERR_NULL; }
    let handle = unsafe { &*h };
    let Some(c) = handle.cols.get(col_idx) else { return DASR_ERR_ARG; };
    unsafe {
        if !out_logical_type.is_null() { *out_logical_type = c.logical_type; }
        if !out_tz_ptr.is_null() { *out_tz_ptr = if c.tz.is_empty() { std::ptr::null() } else { c.tz.as_ptr() }; }
        if !out_tz_len.is_null() { *out_tz_len = c.tz.len(); }
    }
    DASR_OK
}

/// # Safety
/// Returns borrowed pointers valid until `dasr_table_free(h)`.
#[no_mangle]
pub unsafe extern "C" fn dasr_table_col_i64(
    h: *const DasrTableHandle,
    col_idx: usize,
    out_data_ptr: *mut *const i64,
    out_valid_bitmap_ptr: *mut *const u8,
) -> i32 {
    if h.is_null() || out_data_ptr.is_null() { return DASR_ERR_NULL; }
    let handle = unsafe { &*h };
    let Some(c) = handle.cols.get(col_idx) else { return DASR_ERR_ARG; };
    let FlatCol::Int64(ref v) = c.data else { return DASR_ERR_ARG; };
    unsafe {
        *out_data_ptr = v.as_ptr();
        if !out_valid_bitmap_ptr.is_null() {
            *out_valid_bitmap_ptr = if c.valid_bitmap.is_empty() { std::ptr::null() } else { c.valid_bitmap.as_ptr() };
        }
    }
    DASR_OK
}

/// # Safety
/// Returns borrowed pointers valid until `dasr_table_free(h)`.
#[no_mangle]
pub unsafe extern "C" fn dasr_table_col_f64(
    h: *const DasrTableHandle,
    col_idx: usize,
    out_data_ptr: *mut *const f64,
    out_valid_bitmap_ptr: *mut *const u8,
) -> i32 {
    if h.is_null() || out_data_ptr.is_null() { return DASR_ERR_NULL; }
    let handle = unsafe { &*h };
    let Some(c) = handle.cols.get(col_idx) else { return DASR_ERR_ARG; };
    let FlatCol::Float64(ref v) = c.data else { return DASR_ERR_ARG; };
    unsafe {
        *out_data_ptr = v.as_ptr() as *const f64;
        if !out_valid_bitmap_ptr.is_null() {
            *out_valid_bitmap_ptr = if c.valid_bitmap.is_empty() { std::ptr::null() } else { c.valid_bitmap.as_ptr() };
        }
    }
    DASR_OK
}

/// # Safety
/// Returns Arrow-compatible `i32` offsets (`num_rows + 1`) and contiguous UTF-8 byte buffer.
#[no_mangle]
pub unsafe extern "C" fn dasr_table_col_str(
    h: *const DasrTableHandle,
    col_idx: usize,
    out_offsets_ptr: *mut *const i32,
    out_bytes_ptr: *mut *const u8,
    out_bytes_len: *mut usize,
    out_valid_bitmap_ptr: *mut *const u8,
) -> i32 {
    if h.is_null() || out_offsets_ptr.is_null() || out_bytes_ptr.is_null() || out_bytes_len.is_null() {
        return DASR_ERR_NULL;
    }
    let handle = unsafe { &*h };
    let Some(c) = handle.cols.get(col_idx) else { return DASR_ERR_ARG; };
    let FlatCol::Str { ref offsets, ref bytes } = c.data else { return DASR_ERR_ARG; };
    unsafe {
        *out_offsets_ptr = offsets.as_ptr();
        *out_bytes_ptr = bytes.as_ptr();
        *out_bytes_len = bytes.len();
        if !out_valid_bitmap_ptr.is_null() {
            *out_valid_bitmap_ptr = if c.valid_bitmap.is_empty() { std::ptr::null() } else { c.valid_bitmap.as_ptr() };
        }
    }
    DASR_OK
}

/// # Safety
/// `h` must be a valid handle returned by `dasr_decode*` or `dasr_file_read*`.
#[no_mangle]
pub unsafe extern "C" fn dasr_table_free(h: *mut DasrTableHandle) {
    if !h.is_null() { drop(unsafe { Box::from_raw(h) }); }
}


/// # Safety
/// Zero-copy Chunked in-memory full decode (1 chunk per Row-Group, zero concat copy).
#[no_mangle]
pub unsafe extern "C" fn dasr_decode_chunked(
    data_ptr: *const u8,
    data_len: usize,
    threads: u32,
    out_chunked: *mut *mut DasrChunkedHandle,
) -> i32 {
    catch_unwind(|| {
        if data_ptr.is_null() || out_chunked.is_null() { return DASR_ERR_NULL; }
        let inp = unsafe { std::slice::from_raw_parts(data_ptr, data_len) };
        match decode_table_chunks_mt(inp, threads as usize) {
            Ok((tabs, _)) => {
                unsafe { *out_chunked = Box::into_raw(Box::new(tables_to_chunked_handle(tabs, threads as usize))); }
                DASR_OK
            }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// Zero-copy Chunked in-memory projected decode.
#[no_mangle]
pub unsafe extern "C" fn dasr_decode_projected_chunked(
    data_ptr: *const u8,
    data_len: usize,
    cols_csv_ptr: *const u8,
    cols_csv_len: usize,
    group_idx: i32,
    threads: u32,
    out_chunked: *mut *mut DasrChunkedHandle,
) -> i32 {
    catch_unwind(|| {
        if data_ptr.is_null() || cols_csv_ptr.is_null() || out_chunked.is_null() { return DASR_ERR_NULL; }
        let inp = unsafe { std::slice::from_raw_parts(data_ptr, data_len) };
        let Ok(csv) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(cols_csv_ptr, cols_csv_len) }) else {
            return DASR_ERR_ARG;
        };
        let cols: Vec<&str> = csv.split(',').filter(|s| !s.is_empty()).collect();
        let grp = if group_idx < 0 { None } else { Some(group_idx as usize) };
        match decode_projected_chunks_mt(inp, &cols, grp, threads as usize) {
            Ok(tabs) => {
                unsafe { *out_chunked = Box::into_raw(Box::new(tables_to_chunked_handle(tabs, threads as usize))); }
                DASR_OK
            }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// Zero-copy Chunked Disk `File::seek` full-table read (1 chunk per Row-Group, zero concat copy).
#[no_mangle]
pub unsafe extern "C" fn dasr_file_read_all_chunked(
    path_ptr: *const u8,
    path_len: usize,
    threads: u32,
    out_chunked: *mut *mut DasrChunkedHandle,
    out_bytes_read: *mut u64,
    out_file_size: *mut u64,
) -> i32 {
    catch_unwind(|| {
        if path_ptr.is_null() || out_chunked.is_null() { return DASR_ERR_NULL; }
        let Ok(path) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(path_ptr, path_len) }) else { return DASR_ERR_ARG; };
        let Ok(reader) = DasrFileReader::open(path) else { return DASR_ERR_CODEC; };
        match reader.read_all_chunks(threads as usize) {
            Ok((tabs, _, ds)) => {
                unsafe {
                    *out_chunked = Box::into_raw(Box::new(tables_to_chunked_handle(tabs, threads as usize)));
                    if !out_bytes_read.is_null() { *out_bytes_read = ds.bytes_read; }
                    if !out_file_size.is_null() { *out_file_size = ds.file_size; }
                }
                DASR_OK
            }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// Zero-copy Chunked Disk `File::seek` Column Pruning read.
#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn dasr_file_read_projected_chunked(
    path_ptr: *const u8,
    path_len: usize,
    cols_csv_ptr: *const u8,
    cols_csv_len: usize,
    group_idx: i32,
    threads: u32,
    out_chunked: *mut *mut DasrChunkedHandle,
    out_bytes_read: *mut u64,
    out_file_size: *mut u64,
) -> i32 {
    catch_unwind(|| {
        if path_ptr.is_null() || cols_csv_ptr.is_null() || out_chunked.is_null() { return DASR_ERR_NULL; }
        let Ok(path) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(path_ptr, path_len) }) else { return DASR_ERR_ARG; };
        let Ok(csv) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(cols_csv_ptr, cols_csv_len) }) else { return DASR_ERR_ARG; };
        let cols: Vec<&str> = csv.split(',').filter(|s| !s.is_empty()).collect();
        let grp = if group_idx < 0 { None } else { Some(group_idx as usize) };
        let Ok(reader) = DasrFileReader::open(path) else { return DASR_ERR_CODEC; };
        match reader.read_projected_chunks(&cols, grp, threads as usize) {
            Ok((tabs, ds)) => {
                unsafe {
                    *out_chunked = Box::into_raw(Box::new(tables_to_chunked_handle(tabs, threads as usize)));
                    if !out_bytes_read.is_null() { *out_bytes_read = ds.bytes_read; }
                    if !out_file_size.is_null() { *out_file_size = ds.file_size; }
                }
                DASR_OK
            }
            Err(_) => DASR_ERR_CODEC,
        }
    }).unwrap_or(DASR_ERR_PANIC)
}

/// # Safety
/// Returns number of Row-Group chunks inside `h`.
#[no_mangle]
pub unsafe extern "C" fn dasr_chunked_num_chunks(h: *const DasrChunkedHandle) -> usize {
    if h.is_null() { 0 } else { unsafe { (*h).chunks.len() } }
}

/// # Safety
/// Returns total rows across all chunks inside `h`.
#[no_mangle]
pub unsafe extern "C" fn dasr_chunked_num_rows(h: *const DasrChunkedHandle) -> usize {
    if h.is_null() { 0 } else { unsafe { (*h).total_rows } }
}

/// # Safety
/// Returns column count of schema inside `h`.
#[no_mangle]
pub unsafe extern "C" fn dasr_chunked_num_cols(h: *const DasrChunkedHandle) -> usize {
    if h.is_null() { 0 } else { unsafe { (*h).schema_cols } }
}

/// # Safety
/// Returns borrowed pointer to chunk `chunk_idx`, valid until `dasr_chunked_free(h)`.
#[no_mangle]
pub unsafe extern "C" fn dasr_chunked_get_chunk(h: *const DasrChunkedHandle, chunk_idx: usize) -> *const DasrTableHandle {
    if h.is_null() { return std::ptr::null(); }
    let handle = unsafe { &*h };
    match handle.chunks.get(chunk_idx) {
        Some(c) => c as *const DasrTableHandle,
        None => std::ptr::null(),
    }
}

/// # Safety
/// Frees a `DasrChunkedHandle` and all its chunks.
#[no_mangle]
pub unsafe extern "C" fn dasr_chunked_free(h: *mut DasrChunkedHandle) {
    if !h.is_null() { drop(unsafe { Box::from_raw(h) }); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ffi_v8_logical_and_disk_seek() {
        unsafe {
            assert_eq!(dasr_abi_version(), 2);
            let b = dasr_builder_new(4);
            let vals = [10i64, 20, 30, 40];
            assert_eq!(dasr_builder_add_i64(b, b"ts".as_ptr(), 2, vals.as_ptr(), std::ptr::null()), DASR_OK);
            assert_eq!(dasr_builder_set_last_logical(b, LogicalType::TimestampUs as u8, b"UTC".as_ptr(), 3), DASR_OK);
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut len: usize = 0;
            assert_eq!(dasr_builder_encode(b, 2, 0, 0, &mut ptr, &mut len), DASR_OK);
            dasr_builder_free(b);

            let tmp = std::env::temp_dir().join("dasr_ffi_v8_test.dsr");
            std::fs::write(&tmp, std::slice::from_raw_parts(ptr, len)).unwrap();
            dasr_free_bytes(ptr, len);

            let p_str = tmp.to_string_lossy().into_owned();
            let mut h: *mut DasrTableHandle = std::ptr::null_mut();
            let (mut skipped, mut total, mut bread, mut fsz) = (0u32, 0u32, 0u64, 0u64);
            assert_eq!(
                dasr_file_read_filter_i64_range(
                    p_str.as_ptr(), p_str.len(), b"ts".as_ptr(), 2, b"ts".as_ptr(), 2, 25, 45, 0,
                    &mut h, &mut skipped, &mut total, &mut bread, &mut fsz
                ),
                DASR_OK
            );
            let _ = std::fs::remove_file(&tmp);
            assert_eq!(total, 2);
            assert_eq!(skipped, 1);
            assert!(bread < fsz);
            let (mut lt, mut tzp, mut tzl) = (0u8, std::ptr::null(), 0usize);
            assert_eq!(dasr_table_col_logical(h, 0, &mut lt, &mut tzp, &mut tzl), DASR_OK);
            assert_eq!(lt, LogicalType::TimestampUs as u8);
            assert_eq!(std::slice::from_raw_parts(tzp, tzl), b"UTC");
            dasr_table_free(h);

            // Also verify zero-copy chunked disk read
            let tmp2 = std::env::temp_dir().join("dasr_ffi_v81_chunked.dsr");
            let b2 = dasr_builder_new(4);
            assert_eq!(dasr_builder_add_i64(b2, b"ts".as_ptr(), 2, vals.as_ptr(), std::ptr::null()), DASR_OK);
            let (mut p2, mut l2) = (std::ptr::null_mut(), 0usize);
            assert_eq!(dasr_builder_encode(b2, 2, 0, 0, &mut p2, &mut l2), DASR_OK);
            dasr_builder_free(b2);
            std::fs::write(&tmp2, std::slice::from_raw_parts(p2, l2)).unwrap();
            dasr_free_bytes(p2, l2);

            let ps2 = tmp2.to_string_lossy().into_owned();
            let mut ch: *mut DasrChunkedHandle = std::ptr::null_mut();
            let (mut br2, mut fs2) = (0u64, 0u64);
            assert_eq!(dasr_file_read_all_chunked(ps2.as_ptr(), ps2.len(), 0, &mut ch, &mut br2, &mut fs2), DASR_OK);
            let _ = std::fs::remove_file(&tmp2);
            assert_eq!(dasr_chunked_num_chunks(ch), 2);
            assert_eq!(dasr_chunked_num_rows(ch), 4);
            assert_eq!(dasr_chunked_num_cols(ch), 1);
            assert_eq!(dasr_table_num_rows(dasr_chunked_get_chunk(ch, 0)), 2);
            assert_eq!(dasr_table_num_rows(dasr_chunked_get_chunk(ch, 1)), 2);
            dasr_chunked_free(ch);
        }
    }
}
