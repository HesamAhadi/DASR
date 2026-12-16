"""Direct Zero-Copy Chunked PyArrow / Parquet bridge for DASR-Table v0.9.0 (`dasr.dll`).
Preserves full Arrow logical schema and returns 1 zero-copy Arrow chunk per Row-Group.
"""
import ctypes
import pathlib
import pyarrow as pa
import pyarrow.parquet as pq

_DEFAULT_DLL = pathlib.Path(__file__).resolve().parent.parent / "target" / "release" / "dasr.dll"

LOGICAL_DEFAULT    = 0
LOGICAL_BOOL       = 1
LOGICAL_INT8       = 2
LOGICAL_INT16      = 3
LOGICAL_INT32      = 4
LOGICAL_UINT8      = 5
LOGICAL_UINT16     = 6
LOGICAL_UINT32     = 7
LOGICAL_FLOAT32    = 8
LOGICAL_DATE32     = 9
LOGICAL_DATE64     = 10
LOGICAL_TS_SEC     = 11
LOGICAL_TS_MS      = 12
LOGICAL_TS_US      = 13
LOGICAL_TS_NS      = 14
LOGICAL_LARGE_STR  = 15

_TS_UNIT_TO_CODE = {"s": LOGICAL_TS_SEC, "ms": LOGICAL_TS_MS, "us": LOGICAL_TS_US, "ns": LOGICAL_TS_NS}
_CODE_TO_TS_UNIT = {v: k for k, v in _TS_UNIT_TO_CODE.items()}


class _DasrHandleOwner:
    __slots__ = ("_lib", "_handle")

    def __init__(self, lib, handle):
        self._lib = lib
        self._handle = handle

    def __del__(self):
        h = self._handle
        if h:
            self._handle = None
            try:
                self._lib.dasr_table_free(h)
            except Exception:
                pass


class _DasrChunkedOwner:
    __slots__ = ("_lib", "_handle")

    def __init__(self, lib, handle):
        self._lib = lib
        self._handle = handle

    def __del__(self):
        h = self._handle
        if h:
            self._handle = None
            try:
                self._lib.dasr_chunked_free(h)
            except Exception:
                pass


class DasrCodec:
    def __init__(self, dll_path: pathlib.Path | str = _DEFAULT_DLL):
        self.lib = ctypes.CDLL(str(dll_path))
        L = self.lib
        L.dasr_abi_version.restype = ctypes.c_uint32
        L.dasr_version_string.restype = ctypes.c_char_p
        L.dasr_builder_new.argtypes = [ctypes.c_size_t]
        L.dasr_builder_new.restype = ctypes.c_void_p
        L.dasr_builder_add_i64.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_void_p]
        L.dasr_builder_add_i64.restype = ctypes.c_int32
        L.dasr_builder_add_f64.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_void_p]
        L.dasr_builder_add_f64.restype = ctypes.c_int32
        L.dasr_builder_add_str.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
        L.dasr_builder_add_str.restype = ctypes.c_int32
        L.dasr_builder_set_last_logical.argtypes = [ctypes.c_void_p, ctypes.c_uint8, ctypes.c_char_p, ctypes.c_size_t]
        L.dasr_builder_set_last_logical.restype = ctypes.c_int32
        L.dasr_builder_encode.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint8, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_size_t)]
        L.dasr_builder_encode.restype = ctypes.c_int32
        L.dasr_builder_free.argtypes = [ctypes.c_void_p]
        L.dasr_free_bytes.argtypes = [ctypes.c_void_p, ctypes.c_size_t]

        L.dasr_decode.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p)]
        L.dasr_decode.restype = ctypes.c_int32
        L.dasr_decode_projected.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int32, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p)]
        L.dasr_decode_projected.restype = ctypes.c_int32
        L.dasr_decode_filter_i64_range.argtypes = [
            ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t,
            ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int64, ctypes.c_int64,
            ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_uint32), ctypes.POINTER(ctypes.c_uint32),
        ]
        L.dasr_decode_filter_i64_range.restype = ctypes.c_int32

        L.dasr_decode_chunked.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p)]
        L.dasr_decode_chunked.restype = ctypes.c_int32
        L.dasr_decode_projected_chunked.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int32, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p)]
        L.dasr_decode_projected_chunked.restype = ctypes.c_int32

        L.dasr_file_read_all.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_uint64), ctypes.POINTER(ctypes.c_uint64)]
        L.dasr_file_read_all.restype = ctypes.c_int32
        L.dasr_file_read_projected.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int32, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_uint64), ctypes.POINTER(ctypes.c_uint64)]
        L.dasr_file_read_projected.restype = ctypes.c_int32
        L.dasr_file_read_all_chunked.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_uint64), ctypes.POINTER(ctypes.c_uint64)]
        L.dasr_file_read_all_chunked.restype = ctypes.c_int32
        L.dasr_file_read_projected_chunked.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int32, ctypes.c_uint32, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_uint64), ctypes.POINTER(ctypes.c_uint64)]
        L.dasr_file_read_projected_chunked.restype = ctypes.c_int32
        L.dasr_file_read_filter_i64_range.argtypes = [
            ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t,
            ctypes.c_char_p, ctypes.c_size_t, ctypes.c_int64, ctypes.c_int64, ctypes.c_uint32,
            ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_uint32), ctypes.POINTER(ctypes.c_uint32),
            ctypes.POINTER(ctypes.c_uint64), ctypes.POINTER(ctypes.c_uint64),
        ]
        L.dasr_file_read_filter_i64_range.restype = ctypes.c_int32

        L.dasr_chunked_num_chunks.argtypes = [ctypes.c_void_p]
        L.dasr_chunked_num_chunks.restype = ctypes.c_size_t
        L.dasr_chunked_get_chunk.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
        L.dasr_chunked_get_chunk.restype = ctypes.c_void_p
        L.dasr_chunked_free.argtypes = [ctypes.c_void_p]

        L.dasr_table_num_rows.argtypes = [ctypes.c_void_p]
        L.dasr_table_num_rows.restype = ctypes.c_size_t
        L.dasr_table_num_cols.argtypes = [ctypes.c_void_p]
        L.dasr_table_num_cols.restype = ctypes.c_size_t
        L.dasr_table_col_info.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_size_t), ctypes.POINTER(ctypes.c_uint8), ctypes.POINTER(ctypes.c_uint8)]
        L.dasr_table_col_info.restype = ctypes.c_int32
        L.dasr_table_col_logical.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_uint8), ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_size_t)]
        L.dasr_table_col_logical.restype = ctypes.c_int32
        L.dasr_table_col_i64.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_void_p)]
        L.dasr_table_col_i64.restype = ctypes.c_int32
        L.dasr_table_col_f64.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_void_p)]
        L.dasr_table_col_f64.restype = ctypes.c_int32
        L.dasr_table_col_str.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_size_t), ctypes.POINTER(ctypes.c_void_p)]
        L.dasr_table_col_str.restype = ctypes.c_int32
        L.dasr_table_free.argtypes = [ctypes.c_void_p]

    @property
    def version(self) -> str:
        return self.lib.dasr_version_string().decode("ascii")

    @staticmethod
    def _arrow_to_physical(arr: pa.Array):
        t = arr.type
        logical = LOGICAL_DEFAULT
        tz_bytes = b""
        if pa.types.is_boolean(t):
            logical = LOGICAL_BOOL
            arr = arr.cast(pa.int64())
        elif pa.types.is_int8(t):
            logical = LOGICAL_INT8
            arr = arr.cast(pa.int64())
        elif pa.types.is_int16(t):
            logical = LOGICAL_INT16
            arr = arr.cast(pa.int64())
        elif pa.types.is_int32(t):
            logical = LOGICAL_INT32
            arr = arr.cast(pa.int64())
        elif pa.types.is_uint8(t):
            logical = LOGICAL_UINT8
            arr = arr.cast(pa.int64())
        elif pa.types.is_uint16(t):
            logical = LOGICAL_UINT16
            arr = arr.cast(pa.int64())
        elif pa.types.is_uint32(t):
            logical = LOGICAL_UINT32
            arr = arr.cast(pa.int64())
        elif pa.types.is_int64(t):
            pass
        elif pa.types.is_float32(t):
            logical = LOGICAL_FLOAT32
            arr = arr.cast(pa.float64())
        elif pa.types.is_float64(t):
            pass
        elif pa.types.is_date32(t):
            logical = LOGICAL_DATE32
            arr = arr.cast(pa.int32()).cast(pa.int64())
        elif pa.types.is_date64(t):
            logical = LOGICAL_DATE64
            arr = arr.cast(pa.int64())
        elif pa.types.is_timestamp(t):
            logical = _TS_UNIT_TO_CODE[t.unit]
            tz_bytes = t.tz.encode("utf-8") if t.tz else b""
            arr = arr.cast(pa.int64())
        elif pa.types.is_large_string(t):
            logical = LOGICAL_LARGE_STR
            arr = arr.cast(pa.string())
        elif pa.types.is_string(t):
            pass
        else:
            arr = arr.cast(pa.string())
        if arr.offset != 0:
            arr = pa.array(arr.to_pylist(), type=arr.type)
        return arr, logical, tz_bytes

    @staticmethod
    def _restore_logical(arr: pa.Array, logical: int, tz: str | None) -> pa.Array:
        if logical == LOGICAL_DEFAULT:
            return arr
        if logical == LOGICAL_BOOL:
            return arr.cast(pa.bool_())
        if logical == LOGICAL_INT8:
            return arr.cast(pa.int8())
        if logical == LOGICAL_INT16:
            return arr.cast(pa.int16())
        if logical == LOGICAL_INT32:
            return arr.cast(pa.int32())
        if logical == LOGICAL_UINT8:
            return arr.cast(pa.uint8())
        if logical == LOGICAL_UINT16:
            return arr.cast(pa.uint16())
        if logical == LOGICAL_UINT32:
            return arr.cast(pa.uint32())
        if logical == LOGICAL_FLOAT32:
            return arr.cast(pa.float32(), safe=False)
        if logical == LOGICAL_DATE32:
            return arr.cast(pa.int32()).cast(pa.date32())
        if logical == LOGICAL_DATE64:
            return arr.cast(pa.date64())
        if logical in _CODE_TO_TS_UNIT:
            return arr.cast(pa.timestamp(_CODE_TO_TS_UNIT[logical], tz=tz or None))
        if logical == LOGICAL_LARGE_STR:
            return arr.cast(pa.large_string())
        return arr

    def encode_arrow(self, table: pa.Table, row_group_size: int = 65536, order_agnostic: bool = False, threads: int = 0) -> bytes:
        n = table.num_rows
        b = self.lib.dasr_builder_new(n)
        try:
            for name, col in zip(table.column_names, table.columns):
                arr, logical, tz_bytes = self._arrow_to_physical(col.combine_chunks())
                nb = name.encode("utf-8")
                bufs = arr.buffers()
                vptr = bufs[0].address if (bufs[0] is not None and arr.null_count > 0) else None
                if pa.types.is_int64(arr.type):
                    rc = self.lib.dasr_builder_add_i64(b, nb, len(nb), bufs[1].address if n > 0 else None, vptr)
                elif pa.types.is_float64(arr.type):
                    rc = self.lib.dasr_builder_add_f64(b, nb, len(nb), bufs[1].address if n > 0 else None, vptr)
                else:
                    rc = self.lib.dasr_builder_add_str(b, nb, len(nb), bufs[1].address, bufs[2].address if bufs[2] is not None else None, vptr)
                if rc != 0:
                    raise RuntimeError(f"dasr_builder_add failed for {name}: rc={rc}")
                if logical != LOGICAL_DEFAULT or tz_bytes:
                    rc2 = self.lib.dasr_builder_set_last_logical(b, logical, tz_bytes if tz_bytes else None, len(tz_bytes))
                    if rc2 != 0:
                        raise RuntimeError(f"dasr_builder_set_last_logical failed for {name}: rc={rc2}")

            out_ptr = ctypes.c_void_p()
            out_len = ctypes.c_size_t()
            rc = self.lib.dasr_builder_encode(b, row_group_size, int(order_agnostic), threads, ctypes.byref(out_ptr), ctypes.byref(out_len))
            if rc != 0:
                raise RuntimeError(f"dasr_builder_encode failed: rc={rc}")
            try:
                return ctypes.string_at(out_ptr.value, out_len.value)
            finally:
                self.lib.dasr_free_bytes(out_ptr, out_len)
        finally:
            self.lib.dasr_builder_free(b)

    def _handle_to_arrays(self, h: ctypes.c_void_p, owner) -> tuple[list[str], list[pa.Array]]:
        L = self.lib
        nrows = L.dasr_table_num_rows(h)
        ncols = L.dasr_table_num_cols(h)
        names, arrays = [], []
        vbytes_len = (nrows + 7) // 8
        nptr, nlen, ttag, hnull = ctypes.c_void_p(), ctypes.c_size_t(), ctypes.c_uint8(), ctypes.c_uint8()
        ltype, tzptr, tzlen = ctypes.c_uint8(), ctypes.c_void_p(), ctypes.c_size_t()
        dptr, vptr, optr, bptr, blen = ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_size_t()

        for ci in range(ncols):
            L.dasr_table_col_info(h, ci, ctypes.byref(nptr), ctypes.byref(nlen), ctypes.byref(ttag), ctypes.byref(hnull))
            names.append(ctypes.string_at(nptr.value, nlen.value).decode("utf-8"))

            L.dasr_table_col_logical(h, ci, ctypes.byref(ltype), ctypes.byref(tzptr), ctypes.byref(tzlen))
            lt = ltype.value
            tz = ctypes.string_at(tzptr.value, tzlen.value).decode("utf-8") if (tzptr.value and tzlen.value > 0) else None

            tag = ttag.value
            if tag == 0:
                L.dasr_table_col_i64(h, ci, ctypes.byref(dptr), ctypes.byref(vptr))
                vbuf = pa.foreign_buffer(vptr.value, vbytes_len, base=owner) if (vptr.value and nrows > 0) else None
                dbuf = pa.foreign_buffer(dptr.value, nrows * 8, base=owner) if nrows > 0 else pa.py_buffer(b"")
                if lt in _CODE_TO_TS_UNIT:
                    arr = pa.Array.from_buffers(pa.timestamp(_CODE_TO_TS_UNIT[lt], tz=tz or None), nrows, [vbuf, dbuf])
                elif lt == LOGICAL_DATE64:
                    arr = pa.Array.from_buffers(pa.date64(), nrows, [vbuf, dbuf])
                else:
                    arr = self._restore_logical(pa.Array.from_buffers(pa.int64(), nrows, [vbuf, dbuf]), lt, tz)
            elif tag == 2:
                L.dasr_table_col_f64(h, ci, ctypes.byref(dptr), ctypes.byref(vptr))
                vbuf = pa.foreign_buffer(vptr.value, vbytes_len, base=owner) if (vptr.value and nrows > 0) else None
                dbuf = pa.foreign_buffer(dptr.value, nrows * 8, base=owner) if nrows > 0 else pa.py_buffer(b"")
                arr = self._restore_logical(pa.Array.from_buffers(pa.float64(), nrows, [vbuf, dbuf]), lt, tz)
            else:
                L.dasr_table_col_str(h, ci, ctypes.byref(optr), ctypes.byref(bptr), ctypes.byref(blen), ctypes.byref(vptr))
                vbuf = pa.foreign_buffer(vptr.value, vbytes_len, base=owner) if (vptr.value and nrows > 0) else None
                obuf = pa.foreign_buffer(optr.value, (nrows + 1) * 4, base=owner)
                bbuf = pa.foreign_buffer(bptr.value, blen.value, base=owner) if blen.value > 0 else pa.py_buffer(b"")
                arr = self._restore_logical(pa.Array.from_buffers(pa.string(), nrows, [vbuf, obuf, bbuf]), lt, tz)
            arrays.append(arr)
        return names, arrays

    def _handle_to_arrow(self, h: ctypes.c_void_p) -> pa.Table:
        owner = _DasrHandleOwner(self.lib, h)
        names, arrays = self._handle_to_arrays(h, owner)
        return pa.Table.from_arrays(arrays, names=names)

    def _chunked_to_arrow(self, ch: ctypes.c_void_p) -> pa.Table:
        owner = _DasrChunkedOwner(self.lib, ch)
        nchunks = self.lib.dasr_chunked_num_chunks(ch)
        if nchunks == 1:
            names, arrays = self._handle_to_arrays(self.lib.dasr_chunked_get_chunk(ch, 0), owner)
            return pa.Table.from_arrays(arrays, names=names)
        names = None
        per_col = None
        for k in range(nchunks):
            c_names, c_arrs = self._handle_to_arrays(self.lib.dasr_chunked_get_chunk(ch, k), owner)
            if names is None:
                names = c_names
                per_col = [[a] for a in c_arrs]
            else:
                for ci, a in enumerate(c_arrs):
                    per_col[ci].append(a)
        return pa.Table.from_arrays([pa.chunked_array(cc) for cc in per_col], names=names)

    def decode_arrow(self, data: bytes, columns: list[str] | None = None, group_idx: int = -1, threads: int = 0) -> pa.Table:
        ch = ctypes.c_void_p()
        if columns is None:
            rc = self.lib.dasr_decode_chunked(data, len(data), threads, ctypes.byref(ch))
        else:
            csv = ",".join(columns).encode("utf-8")
            rc = self.lib.dasr_decode_projected_chunked(data, len(data), csv, len(csv), group_idx, threads, ctypes.byref(ch))
        if rc != 0:
            raise RuntimeError(f"dasr_decode_chunked failed: rc={rc}")
        return self._chunked_to_arrow(ch)

    def filter_i64_arrow(self, data: bytes, columns: list[str], filter_col: str, min_v: int, max_v: int, threads: int = 0):
        h = ctypes.c_void_p()
        skipped, total = ctypes.c_uint32(), ctypes.c_uint32()
        csv = ",".join(columns).encode("utf-8")
        fc = filter_col.encode("utf-8")
        rc = self.lib.dasr_decode_filter_i64_range(
            data, len(data), csv, len(csv), fc, len(fc), min_v, max_v, threads,
            ctypes.byref(h), ctypes.byref(skipped), ctypes.byref(total),
        )
        if rc != 0:
            raise RuntimeError(f"dasr_decode_filter_i64_range failed: rc={rc}")
        return self._handle_to_arrow(h), {"skipped_groups": skipped.value, "total_groups": total.value}

    def read_file_arrow(self, path: str | pathlib.Path, columns: list[str] | None = None, group_idx: int = -1, threads: int = 0):
        pb = str(path).encode("utf-8")
        ch = ctypes.c_void_p()
        bread, fsz = ctypes.c_uint64(), ctypes.c_uint64()
        if columns is None:
            rc = self.lib.dasr_file_read_all_chunked(pb, len(pb), threads, ctypes.byref(ch), ctypes.byref(bread), ctypes.byref(fsz))
        else:
            csv = ",".join(columns).encode("utf-8")
            rc = self.lib.dasr_file_read_projected_chunked(pb, len(pb), csv, len(csv), group_idx, threads, ctypes.byref(ch), ctypes.byref(bread), ctypes.byref(fsz))
        if rc != 0:
            raise RuntimeError(f"dasr_file_read_chunked failed: rc={rc}")
        return self._chunked_to_arrow(ch), {
            "bytes_read": bread.value,
            "file_size": fsz.value,
            "io_pct": bread.value * 100.0 / max(1, fsz.value),
        }

    def filter_file_i64_arrow(self, path: str | pathlib.Path, columns: list[str], filter_col: str, min_v: int, max_v: int, threads: int = 0):
        pb = str(path).encode("utf-8")
        csv = ",".join(columns).encode("utf-8")
        fc = filter_col.encode("utf-8")
        h = ctypes.c_void_p()
        skipped, total = ctypes.c_uint32(), ctypes.c_uint32()
        bread, fsz = ctypes.c_uint64(), ctypes.c_uint64()
        rc = self.lib.dasr_file_read_filter_i64_range(
            pb, len(pb), csv, len(csv), fc, len(fc), min_v, max_v, threads,
            ctypes.byref(h), ctypes.byref(skipped), ctypes.byref(total), ctypes.byref(bread), ctypes.byref(fsz),
        )
        if rc != 0:
            raise RuntimeError(f"dasr_file_read_filter_i64_range failed: rc={rc}")
        return self._handle_to_arrow(h), {
            "skipped_groups": skipped.value,
            "total_groups": total.value,
            "bytes_read": bread.value,
            "file_size": fsz.value,
            "io_pct": bread.value * 100.0 / max(1, fsz.value),
        }

    def parquet_to_dasr(self, pq_path: str | pathlib.Path, dsr_path: str | pathlib.Path, **kwargs) -> int:
        blob = self.encode_arrow(pq.read_table(pq_path), **kwargs)
        pathlib.Path(dsr_path).write_bytes(blob)
        return len(blob)

    def dasr_to_parquet(self, dsr_path: str | pathlib.Path, pq_path: str | pathlib.Path, threads: int = 0) -> None:
        tab, _ = self.read_file_arrow(dsr_path, threads=threads)
        pq.write_table(tab, pq_path, compression="zstd")
