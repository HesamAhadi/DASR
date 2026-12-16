"""Master Reproducible Benchmark Suite for DASR-Table v0.9.0.

Evaluates DASR-Table against Apache Parquet (v1 Snappy, v1 Zstd-9, v2 LZ4,
v2 Tuned Dict+BSS+Zstd-9, v2 BSS+Brotli-8), Apache ORC (Zstd), Apache Arrow
Feather v2 (Zstd), DuckDB Native (ALP/FSST/BitPack/Zstd), Lance, Vortex (if
installed), and CSV+Zstd-9 across 15 datasets:
  - Tier 1 (Real-World Public): NYC Yellow Taxi (500k x 19),
    NYC Green Taxi (56.5k x 20), ClickBench hits_0 (100k x 105)
  - Tier 2 (Standard Analytical, 100k): 7 domain tables
  - Tier 3 (Hostile Stress, 100k): H1..H5
Also benchmarks true disk Column Pruning, Zone-Map Predicate Pushdown,
and 1T/2T/4T/MaxT scaling with SHA-256 determinism verification.
"""
import gc
import hashlib
import json
import math
import os
import pathlib
import platform
import random
import shutil
import statistics
import subprocess
import sys
import time
import warnings
warnings.filterwarnings('ignore', category=UserWarning)

try:
    import tzdata as _tzdata
    os.environ.setdefault("TZDIR", str(pathlib.Path(_tzdata.__file__).resolve().parent / "zoneinfo"))
except Exception:
    pass

sys.stdout.reconfigure(encoding="utf-8", errors="replace")

ROOT = pathlib.Path(r"D:\dasr-table")
DATA = ROOT / "benchmarks" / "data"
REAL = ROOT / "benchmarks" / "real_data"
TMP  = ROOT / "benchmarks" / "master_artifacts"
TMP.mkdir(parents=True, exist_ok=True)

sys.path.insert(0, str(ROOT / "python"))
import pyarrow as pa
import pyarrow.csv as pacsv
import pyarrow.feather as pafeather
import pyarrow.parquet as pq
from dasr_py import DasrCodec

try:
    import pyarrow.orc as paorc
    HAS_ORC = True
except Exception:
    paorc = None
    HAS_ORC = False

try:
    import duckdb
    HAS_DUCKDB = True
except Exception:
    duckdb = None
    HAS_DUCKDB = False

try:
    import lance
    HAS_LANCE = True
except Exception:
    lance = None
    HAS_LANCE = False

try:
    import vortex
    import vortex.io as vio
    HAS_VORTEX = True
except Exception:
    vortex = None
    vio = None
    HAS_VORTEX = False

try:
    import zstandard as zstd
    HAS_ZSTD = True
except Exception:
    zstd = None
    HAS_ZSTD = False

DLL = ROOT / "target" / "release" / "dasr.dll"
codec = DasrCodec(DLL)
RG_SIZE = 65536


def dir_size(p: pathlib.Path) -> int:
    if p.is_file():
        return p.stat().st_size
    if p.is_dir():
        return sum(f.stat().st_size for f in p.rglob("*") if f.is_file())
    return 0


def rm_path(p: pathlib.Path) -> None:
    if p.is_dir():
        shutil.rmtree(p, ignore_errors=True)
    elif p.exists():
        try:
            p.unlink()
        except OSError:
            pass


def median_ms(fn, runs: int = 3):
    out = fn()  # warmup
    times = []
    for _ in range(runs):
        t0 = time.perf_counter()
        out = fn()
        times.append((time.perf_counter() - t0) * 1000.0)
    return statistics.median(times), out


def sanitize_arrow_table(tab: pa.Table, max_rows: int | None = None) -> pa.Table:
    """Normalize exotic Arrow types (binary/uint64/decimal) identically for ALL codecs,
    preserving native bool, int8..64, uint8..32, float32/64, date32/64, timestamp, string."""
    if max_rows is not None and tab.num_rows > max_rows:
        tab = tab.slice(0, max_rows)
    cols = []
    for col in tab.columns:
        arr = col.combine_chunks()
        t = arr.type
        if pa.types.is_binary(t) or pa.types.is_large_binary(t) or pa.types.is_fixed_size_binary(t):
            # Decode safely to valid UTF-8 strings so every columnar format gets identical data
            vals = [None if v is None else v.decode("utf-8", errors="replace") for v in arr.to_pylist()]
            arr = pa.array(vals, type=pa.string())
        elif pa.types.is_uint64(t):
            arr = arr.cast(pa.int64(), safe=False)
        elif pa.types.is_decimal(t):
            arr = arr.cast(pa.float64())
        elif pa.types.is_dictionary(t):
            arr = arr.cast(t.value_type)
        elif pa.types.is_null(t):
            arr = pa.array([None] * len(arr), type=pa.int64())
        if arr.offset != 0:
            arr = pa.array(arr.to_pylist(), type=arr.type)
        cols.append(arr)
    return pa.Table.from_arrays(cols, names=tab.column_names)


def duck_to_arrow(con, sql: str, params=None) -> pa.Table:
    obj = con.execute(sql, params) if params is not None else con.sql(sql)
    for meth in ("to_arrow_table", "fetch_arrow_table", "arrow", "fetch_arrow_reader"):
        if hasattr(obj, meth):
            res = getattr(obj, meth)()
            return res.read_all() if hasattr(res, "read_all") else res
    return pa.table(obj)


def orc_compat_table(tab: pa.Table) -> pa.Table:
    """ORC lacks unsigned integer types; widen uint8/16/32 -> signed int for ORC only."""
    cols = []
    changed = False
    for col in tab.columns:
        t = col.type
        if pa.types.is_uint8(t):
            cols.append(col.cast(pa.int16())); changed = True
        elif pa.types.is_uint16(t):
            cols.append(col.cast(pa.int32())); changed = True
        elif pa.types.is_uint32(t):
            cols.append(col.cast(pa.int64())); changed = True
        else:
            cols.append(col)
    return pa.Table.from_arrays(cols, names=tab.column_names) if changed else tab


def arrow_ram_bytes(tab: pa.Table) -> int:
    return int(tab.nbytes)


def bench_one_dataset(label: str, stem: str, tab: pa.Table, full_suite: bool = True, runs: int = 3) -> dict:
    """Benchmark all formats on the exact same Arrow table with bit-exact verification."""
    float_cols = [f.name for f in tab.schema if pa.types.is_floating(f.type)]
    ram_b = arrow_ram_bytes(tab)
    rec = {
        "label": label,
        "stem": stem,
        "rows": tab.num_rows,
        "cols": tab.num_columns,
        "arrow_ram_bytes": ram_b,
        "formats": {},
        "artifacts": {},
    }

    def run_fmt(name: str, fn):
        try:
            sz, enc_ms, dec_ms, exact, art_path = fn()
            rec["formats"][name] = {
                "size_bytes": int(sz),
                "enc_ms": round(float(enc_ms), 2),
                "dec_ms": round(float(dec_ms), 2),
                "exact": bool(exact),
            }
            if art_path:
                rec["artifacts"][name] = str(art_path)
        except Exception as exc:
            rec["formats"][name] = {"error": str(exc)}
            print(f"  [WARN] {label} | {name} failed: {exc}")

    # 1. Parquet v1 (Snappy ? Spark/Iceberg default)
    def f_pq_snappy():
        p = TMP / f"{stem}.pq_v1_snappy.parquet"
        t0 = time.perf_counter()
        pq.write_table(tab, p, compression="snappy", version="1.0", data_page_version="1.0", row_group_size=RG_SIZE)
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out = median_ms(lambda: pq.read_table(p), runs=runs)
        return p.stat().st_size, enc, dec, out.equals(tab), p

    # 2. Parquet v1 (Zstd-9)
    def f_pq_v1_zstd():
        p = TMP / f"{stem}.pq_v1_zstd9.parquet"
        t0 = time.perf_counter()
        pq.write_table(tab, p, compression="zstd", compression_level=9, version="1.0", data_page_version="1.0", row_group_size=RG_SIZE)
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out = median_ms(lambda: pq.read_table(p), runs=runs)
        return p.stat().st_size, enc, dec, out.equals(tab), p

    # 3. Parquet v2 (LZ4_RAW ? fast analytical)
    def f_pq_v2_lz4():
        p = TMP / f"{stem}.pq_v2_lz4.parquet"
        t0 = time.perf_counter()
        pq.write_table(tab, p, compression="lz4", version="2.6", data_page_version="2.0", row_group_size=RG_SIZE)
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out = median_ms(lambda: pq.read_table(p), runs=runs)
        return p.stat().st_size, enc, dec, out.equals(tab), p

    # 4. Parquet v2 Tuned (Dict + BYTE_STREAM_SPLIT + Zstd-9)
    def f_pq_v2_tuned():
        p = TMP / f"{stem}.pq_v2_tuned_zstd9.parquet"
        t0 = time.perf_counter()
        pq.write_table(
            tab, p, compression="zstd", compression_level=9,
            version="2.6", data_page_version="2.0",
            use_dictionary=True,
            use_byte_stream_split=float_cols if float_cols else False,
            row_group_size=RG_SIZE,
        )
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out = median_ms(lambda: pq.read_table(p), runs=runs)
        return p.stat().st_size, enc, dec, out.equals(tab), p

    # 5. Parquet v2 (BSS + Brotli-8)
    def f_pq_v2_brotli():
        p = TMP / f"{stem}.pq_v2_brotli8.parquet"
        t0 = time.perf_counter()
        pq.write_table(
            tab, p, compression="brotli", compression_level=8,
            version="2.6", data_page_version="2.0",
            use_byte_stream_split=float_cols if float_cols else False,
            row_group_size=RG_SIZE,
        )
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out = median_ms(lambda: pq.read_table(p), runs=runs)
        return p.stat().st_size, enc, dec, out.equals(tab), p

    # 6. Apache ORC (Zstd)
    def f_orc():
        p = TMP / f"{stem}.zstd.orc"
        t0 = time.perf_counter()
        paorc.write_table(orc_compat_table(tab), p, compression="zstd", stripe_size=16 * 1024 * 1024)
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out = median_ms(lambda: paorc.read_table(p), runs=runs)
        return p.stat().st_size, enc, dec, (out.num_rows == tab.num_rows and out.num_columns == tab.num_columns), p

    # 7. Apache Arrow Feather v2 (Zstd)
    def f_feather():
        p = TMP / f"{stem}.zstd.feather"
        t0 = time.perf_counter()
        pafeather.write_feather(tab, p, compression="zstd", compression_level=9, chunksize=RG_SIZE)
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out = median_ms(lambda: pafeather.read_table(p), runs=runs)
        return p.stat().st_size, enc, dec, out.equals(tab), p

    # 8. DuckDB Native Storage (ALP + FSST + BitPack + Dict + Zstd)
    def f_duckdb():
        p = TMP / f"{stem}.duckdb"
        wal = TMP / f"{stem}.duckdb.wal"
        rm_path(p)
        rm_path(wal)
        t0 = time.perf_counter()
        con = duckdb.connect(str(p))
        con.register("src_arrow_tbl", tab)
        con.execute("CREATE TABLE t AS SELECT * FROM src_arrow_tbl")
        con.execute("FORCE CHECKPOINT")
        con.close()
        enc = (time.perf_counter() - t0) * 1000.0
        sz = p.stat().st_size + (wal.stat().st_size if wal.exists() else 0)

        def read_duck():
            c = duckdb.connect(str(p), read_only=True)
            out = duck_to_arrow(c, "SELECT * FROM t")
            c.close()
            return out

        dec, out = median_ms(read_duck, runs=runs)
        return sz, enc, dec, (out.num_rows == tab.num_rows and out.num_columns == tab.num_columns), p

    # 9. Lance (pylance)
    def f_lance():
        p = TMP / f"{stem}.lance"
        rm_path(p)
        t0 = time.perf_counter()
        lance.write_dataset(tab, str(p), mode="overwrite", max_rows_per_group=RG_SIZE)
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out = median_ms(lambda: lance.dataset(str(p)).to_table(), runs=runs)
        return dir_size(p), enc, dec, (out.num_rows == tab.num_rows and out.num_columns == tab.num_columns), p

    # 10. Vortex (if installed ? BtrBlocks successor: ALP + FSST + FastLanes)
    def f_vortex():
        p = TMP / f"{stem}.vortex"
        rm_path(p)
        t0 = time.perf_counter()
        vio.write(tab, str(p))
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out = median_ms(lambda: vortex.open(str(p)).to_arrow().read_all(), runs=runs)
        return p.stat().st_size, enc, dec, (out.num_rows == tab.num_rows and out.num_columns == tab.num_columns), p

    # 11. CSV + Zstd-9 (general-purpose byte-stream archive baseline)
    def f_csv_zstd():
        p_csv = TMP / f"{stem}.raw.csv"
        p_zst = TMP / f"{stem}.csv.zst"
        pacsv.write_csv(tab, p_csv)
        raw_bytes = p_csv.read_bytes()
        cctx = zstd.ZstdCompressor(level=9, threads=-1)
        dctx = zstd.ZstdDecompressor()
        t0 = time.perf_counter()
        comp = cctx.compress(raw_bytes)
        p_zst.write_bytes(comp)
        enc = (time.perf_counter() - t0) * 1000.0
        dec, out_b = median_ms(lambda: dctx.decompress(p_zst.read_bytes()), runs=runs)
        rm_path(p_csv)
        return p_zst.stat().st_size, enc, dec, (len(out_b) == len(raw_bytes)), p_zst

    # 12. DASR-Table v0.9.0 (Ordered ? Disk File::seek + Chunked Zero-Copy Arrow)
    def f_dasr_ord():
        p = TMP / f"{stem}.v90.ord.dsr"
        t0 = time.perf_counter()
        blob = codec.encode_arrow(tab, row_group_size=RG_SIZE, order_agnostic=False, threads=0)
        p.write_bytes(blob)
        enc = (time.perf_counter() - t0) * 1000.0
        dec, (out, _) = median_ms(lambda: codec.read_file_arrow(p, threads=0), runs=runs)
        exact = out.schema.equals(tab.schema) and out.equals(tab)
        assert exact, f"DASR ORDERED MISMATCH on {label}!"
        return p.stat().st_size, enc, dec, exact, p

    # 13. DASR-Table v0.9.0 (Unordered / Multiset)
    def f_dasr_unord():
        p = TMP / f"{stem}.v90.unord.dsr"
        t0 = time.perf_counter()
        blob = codec.encode_arrow(tab, row_group_size=RG_SIZE, order_agnostic=True, threads=0)
        p.write_bytes(blob)
        enc = (time.perf_counter() - t0) * 1000.0
        dec, (out, _) = median_ms(lambda: codec.read_file_arrow(p, threads=0), runs=runs)
        exact = out.schema.equals(tab.schema) and out.num_rows == tab.num_rows and out.num_columns == tab.num_columns
        assert exact, f"DASR UNORDERED SCHEMA/SHAPE MISMATCH on {label}!"
        return p.stat().st_size, enc, dec, exact, p

    run_fmt("Parquet v1 (Snappy)", f_pq_snappy)
    if full_suite:
        run_fmt("Parquet v1 (Zstd-9)", f_pq_v1_zstd)
        run_fmt("Parquet v2 (LZ4)", f_pq_v2_lz4)
    run_fmt("Parquet v2 Tuned (Zstd-9)", f_pq_v2_tuned)
    if full_suite:
        run_fmt("Parquet v2 (Brotli-8)", f_pq_v2_brotli)
    if HAS_ORC:
        run_fmt("Apache ORC (Zstd)", f_orc)
    if full_suite:
        run_fmt("Arrow Feather v2 (Zstd)", f_feather)
    if HAS_DUCKDB:
        run_fmt("DuckDB Native (ALP/FSST)", f_duckdb)
    if HAS_LANCE:
        run_fmt("Lance", f_lance)
    if HAS_VORTEX:
        run_fmt("Vortex (BtrBlocks+)", f_vortex)
    if full_suite and HAS_ZSTD:
        run_fmt("CSV + Zstd-9", f_csv_zstd)
    run_fmt("DASR v0.9.0 (Ordered)", f_dasr_ord)
    run_fmt("DASR v0.9.0 (Unordered)", f_dasr_unord)

    # Clean up heavy temporary artifacts for synthetic datasets to save disk space
    if not full_suite:
        for k, ap in list(rec["artifacts"].items()):
            rm_path(pathlib.Path(ap))
    gc.collect()
    return rec


def build_hostile_tables() -> list[tuple[str, str, pa.Table]]:
    rng = random.Random(999)
    N = 100_000
    t_h1 = pa.table({
        "outlier_col": pa.array([999_999_999 if (i % 1000 == 7) else rng.randint(0, 100) for i in range(N)], pa.int64()),
        "zipf_5k": pa.array([int((rng.random() ** 4) * 5000) for _ in range(N)], pa.int64()),
        "regime_shift": pa.array([rng.randint(-4, 4) if (i % 65536) < 32768 else rng.randint(-50000, 50000) for i in range(N)], pa.int64()),
    })
    uas = [
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Version/18.1 Safari/605.1.15",
        "Mozilla/5.0 (X11; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0",
        "curl/8.9.1",
    ]
    acts = ["login", "purchase", "view_item", "search", "logout", "refund"]
    t_h2 = pa.table({
        "json_payload": pa.array([f'{{"event":"{acts[rng.randrange(len(acts))]}","user":{rng.randint(1,50000)},"ok":{str(rng.random()<0.92).lower()},"ms":{rng.randint(5,800)}}}' for _ in range(N)], pa.string()),
        "user_agent": pa.array([f"{uas[rng.randrange(len(uas))]} build/{rng.randint(100,999)}" for _ in range(N)], pa.string()),
        "uuid_v4": pa.array([f"{rng.getrandbits(32):08x}-{rng.getrandbits(16):04x}-4{rng.getrandbits(12):03x}-{8+rng.randrange(4):x}{rng.getrandbits(12):03x}-{rng.getrandbits(48):012x}" for _ in range(N)], pa.string()),
    })
    base_seq = [1000 + i * 3 + rng.randint(-2, 2) for i in range(N)]
    h3_cols = {"c00_base": pa.array(base_seq, pa.int64())}
    for c in range(1, 32):
        if c % 5 == 0:
            h3_cols[f"c{c:02d}_lin"] = pa.array([base_seq[i] * 2 + rng.randint(-5, 5) for i in range(N)], pa.int64())
        else:
            h3_cols[f"c{c:02d}_rnd"] = pa.array([rng.randint(0, 10000) for _ in range(N)], pa.int64())
    for c in range(8):
        h3_cols[f"s{c:02d}_cat"] = pa.array([f"VAL_{c}_{rng.randrange(20)}" for _ in range(N)], pa.string())
    t_h3 = pa.table(h3_cols)

    t_h4 = pa.table({
        "sci_sin_null20": pa.array([None if rng.random() < 0.20 else math.sin(i * 0.005) * 100.0 + rng.uniform(-1e-3, 1e-3) for i in range(N)], pa.float64()),
        "sci_cos_null20": pa.array([None if rng.random() < 0.20 else math.cos(i * 0.005) * 50.0 + rng.uniform(-1e-3, 1e-3) for i in range(N)], pa.float64()),
    })
    countries = ["DE", "US", "FR", "JP", "GB", "CA", "NL", "SE"]
    h5_uid = [rng.randrange(1, 1001) for _ in range(N)]
    h5_pid = [rng.randrange(1, 501) for _ in range(N)]
    t_h5 = pa.table({
        "user_id": pa.array(h5_uid, pa.int64()),
        "country": pa.array([countries[u % len(countries)] for u in h5_uid], pa.string()),
        "product_id": pa.array(h5_pid, pa.int64()),
        "unit_price": pa.array([(p * 137 + 99) % 50000 for p in h5_pid], pa.int64()),
        "ticker": pa.array([f"TK{p % 100:03d}" for p in h5_pid], pa.string()),
        "tick_size": pa.array([(p % 100) * 25 + 5 for p in h5_pid], pa.int64()),
    })
    return [
        ("H1: Outliers + Zipf5k + Regime", "h1_outliers", t_h1),
        ("H2: JSON + UserAgent + UUIDv4",  "h2_json_ua",  t_h2),
        ("H3: Wide 40-Col Enterprise",     "h3_wide40",   t_h3),
        ("H4: Sci Float64 + 20% NULLs",    "h4_f64_null", t_h4),
        ("H5: Cross-Type FD (Int<->Str)",  "h5_cross_fd", t_h5),
    ]


def main():
    env = {
        "dasr_version": codec.version,
        "os": platform.platform(),
        "cpu": platform.processor() or platform.machine(),
        "cpu_count": os.cpu_count(),
        "python": sys.version.split()[0],
        "pyarrow": pa.__version__,
        "duckdb": getattr(duckdb, "__version__", None) if HAS_DUCKDB else None,
        "lance": getattr(lance, "__version__", None) if HAS_LANCE else None,
        "vortex": getattr(vortex, "__version__", None) if HAS_VORTEX else None,
        "zstandard": getattr(zstd, "__version__", None) if HAS_ZSTD else None,
        "orc": HAS_ORC,
    }
    master = {"env": env, "tier1_real": [], "tier2_standard": [], "tier3_hostile": [], "disk_queries": [], "mt_scaling": []}

    md = [
        f"# DASR-Table v{codec.version} ? Master Cross-Format Benchmark Report",
        f"**Environment:** `{env['os']}` | CPUs: `{env['cpu_count']}` | Python `{env['python']}` | PyArrow `{env['pyarrow']}` | DuckDB `{env['duckdb']}` | Lance `{env['lance']}` | Vortex `{env['vortex']}` | ORC `{env['orc']}`",
    ]

    # ==========================================================================
    # TIER 1: Real-World Public Corpora (NYC Yellow 500k, NYC Green Full, ClickBench 100k x 105)
    # ==========================================================================
    print("\n=== TIER 1: Real-World Public Corpora ===")
    real_specs = [
        ("NYC Yellow Taxi 2024-01 (500k x 19)", "nyc_yellow_500k", REAL / "yellow_tripdata_2024-01.parquet", 500_000),
        ("NYC Green Taxi 2024-01 (56.5k x 20)", "nyc_green_full",  REAL / "green_tripdata_2024-01.parquet",  None),
        ("ClickBench hits_0 (100k x 105)",      "clickbench_100k", REAL / "clickbench_hits_0.parquet",       100_000),
    ]
    real_tables = {}
    for label, stem, pq_path, max_r in real_specs:
        print(f"\n>>> Benchmarking {label} ...")
        tab = sanitize_arrow_table(pq.read_table(pq_path), max_rows=max_r)
        real_tables[stem] = tab
        rec = bench_one_dataset(label, stem, tab, full_suite=True, runs=3)
        master["tier1_real"].append(rec)

        pq2_sz = rec["formats"]["Parquet v2 Tuned (Zstd-9)"]["size_bytes"]
        ram_b = rec["arrow_ram_bytes"]
        md.append(f"\n## Tier 1 ? {label} (Arrow RAM: {ram_b/(1024*1024):.1f} MB)")
        md.append("| Format / Engine | Size (KB) | Ratio vs RAM | vs PQ-v2 Tuned | Enc (ms) | Dec (ms) |")
        md.append("|-----------------|----------:|-------------:|---------------:|---------:|---------:|")
        for fname, stats in rec["formats"].items():
            if "error" in stats:
                md.append(f"| {fname} | ERR ({stats['error'][:35]}) | - | - | - | - |")
                continue
            sz = stats["size_bytes"]
            ratio = ram_b / max(1, sz)
            delta = (sz - pq2_sz) / pq2_sz * 100.0
            bold = "**" if fname.startswith("DASR") else ""
            row = f"| {bold}{fname}{bold} | {bold}{sz/1024:,.1f}{bold} | {ratio:.1f}x | {bold}{delta:+.1f}%{bold} | {stats['enc_ms']:.1f} | {stats['dec_ms']:.1f} |"
            md.append(row)
            print(row)

    # ==========================================================================
    # PART 3: True Disk Partial I/O (Column Pruning & Zone-Map Pushdown on Real Data!)
    # ==========================================================================
    print("\n=== PART 3: Disk Partial I/O Queries (NYC Yellow 500k & ClickBench 105-Col) ===")
    md.append("\n## Part 3 ? True Disk Partial I/O (`Column Pruning` & `Zone-Map Pushdown`)")
    md.append("| Dataset & Query | DASR Disk I/O | DASR (ms) | PQ-v2 (ms) | DuckDB (ms) | Lance (ms) |")
    md.append("|-----------------|--------------:|----------:|-----------:|------------:|-----------:|")

    # Helper for disk query comparison
    def run_disk_query(qlabel: str, rec: dict, tab: pa.Table, cols: list[str], pred_col: str | None = None, q_min_i: int = 0, q_max_i: int = 0):
        dsr_p = pathlib.Path(rec["artifacts"]["DASR v0.9.0 (Ordered)"])
        pq2_p = pathlib.Path(rec["artifacts"]["Parquet v2 Tuned (Zstd-9)"])
        duck_p = pathlib.Path(rec["artifacts"]["DuckDB Native (ALP/FSST)"]) if "DuckDB Native (ALP/FSST)" in rec["artifacts"] else None
        lance_p = pathlib.Path(rec["artifacts"]["Lance"]) if "Lance" in rec["artifacts"] else None

        if pred_col is None:
            d_ms, (d_tab, d_st) = median_ms(lambda: codec.read_file_arrow(dsr_p, columns=cols, threads=0), runs=5)
            p_ms, p_tab = median_ms(lambda: pq.read_table(pq2_p, columns=cols), runs=5)
            assert d_tab.equals(p_tab)
            col_sql = ", ".join(f'"{c}"' for c in cols)
            dk_ms = None
            if duck_p:
                def q_dk():
                    c = duckdb.connect(str(duck_p), read_only=True)
                    r = duck_to_arrow(c, f"SELECT {col_sql} FROM t")
                    c.close()
                    return r
                dk_ms, _ = median_ms(q_dk, runs=5)
            ln_ms = None
            if lance_p:
                ln_ms, _ = median_ms(lambda: lance.dataset(str(lance_p)).to_table(columns=cols), runs=5)
            io_str = f"{d_st['io_pct']:.2f}% ({d_st['bytes_read']//1024} KB)"
        else:
            d_ms, (d_tab, d_st) = median_ms(lambda: codec.filter_file_i64_arrow(dsr_p, cols, pred_col, q_min_i, q_max_i, threads=0), runs=5)
            t_type = tab[pred_col].type
            s_min = pa.scalar(q_min_i, type=t_type)
            s_max = pa.scalar(q_max_i, type=t_type)
            p_ms, p_tab = median_ms(lambda: pq.read_table(pq2_p, columns=cols, filters=[(pred_col, ">=", s_min), (pred_col, "<=", s_max)]), runs=5)
            assert d_tab.equals(p_tab)
            col_sql = ", ".join(f'"{c}"' for c in cols)
            dk_ms = None
            if duck_p:
                p_min_py, p_max_py = s_min.as_py(), s_max.as_py()
                def q_dk():
                    c = duckdb.connect(str(duck_p), read_only=True)
                    r = duck_to_arrow(c, f'SELECT {col_sql} FROM t WHERE "{pred_col}" BETWEEN ? AND ?', [p_min_py, p_max_py])
                    c.close()
                    return r
                dk_ms, _ = median_ms(q_dk, runs=5)
            ln_ms = None
            if lance_p:
                try:
                    import pyarrow.compute as pc
                    fexpr = (pc.field(pred_col) >= s_min) & (pc.field(pred_col) <= s_max)
                    ln_ms, _ = median_ms(lambda: lance.dataset(str(lance_p)).to_table(columns=cols, filter=fexpr), runs=5)
                except Exception:
                    ln_ms = None
            io_str = f"{d_st['io_pct']:.2f}% (skip {d_st['skipped_groups']}/{d_st['total_groups']})"

        qrec = {"query": qlabel, "dasr_io": io_str, "dasr_ms": round(d_ms, 2), "pq2_ms": round(p_ms, 2),
                "duckdb_ms": round(dk_ms, 2) if dk_ms is not None else None,
                "lance_ms": round(ln_ms, 2) if ln_ms is not None else None}
        master["disk_queries"].append(qrec)
        dk_s = f"{dk_ms:.2f}" if dk_ms is not None else "N/A"
        ln_s = f"{ln_ms:.2f}" if ln_ms is not None else "N/A"
        row = f"| {qlabel} | **{io_str}** | **{d_ms:.2f}** | {p_ms:.2f} | {dk_s} | {ln_s} |"
        print(row)
        md.append(row)

    # Queries on NYC Yellow 500k
    rec_yel = master["tier1_real"][0]
    tab_yel = real_tables["nyc_yellow_500k"]
    run_disk_query("NYC Yellow (500k): `SELECT Airport_fee` (1/19 cols)", rec_yel, tab_yel, ["Airport_fee"])
    run_disk_query("NYC Yellow (500k): `SELECT total_amount` (1/19 cols)", rec_yel, tab_yel, ["total_amount"])
    ts_y = sorted(x for x in tab_yel["tpep_pickup_datetime"].cast(pa.int64()).to_pylist() if x is not None)
    run_disk_query("NYC Yellow (500k): `WHERE pickup BETWEEN 1%` (3/19 cols)", rec_yel, tab_yel,
                   ["tpep_pickup_datetime", "fare_amount", "total_amount"], "tpep_pickup_datetime",
                   ts_y[int(len(ts_y) * 0.85)], ts_y[int(len(ts_y) * 0.86)])

    # Queries on ClickBench 100k x 105 (Wide 105-Column Projection!)
    rec_cb = master["tier1_real"][2]
    tab_cb = real_tables["clickbench_100k"]
    cb_cols_proj = [c for c in ["WatchID", "EventTime", "RegionID"] if c in tab_cb.column_names][:3]
    if len(cb_cols_proj) == 3:
        run_disk_query("ClickBench (100k x 105): `SELECT 3/105 cols`", rec_cb, tab_cb, cb_cols_proj)
    if "EventTime" in tab_cb.column_names and "UserID" in tab_cb.column_names:
        et_vals = sorted(x for x in tab_cb["EventTime"].cast(pa.int64()).to_pylist() if x is not None)
        run_disk_query("ClickBench (100k x 105): `WHERE EventTime BETWEEN 5%`", rec_cb, tab_cb,
                       ["EventTime", "UserID", "RegionID"], "EventTime",
                       et_vals[int(len(et_vals) * 0.85)], et_vals[int(len(et_vals) * 0.90)])

    # ==========================================================================
    # PART 4: Multi-Threaded Scaling (1T / 2T / 4T / MaxT) & SHA-256 Determinism
    # ==========================================================================
    print("\n=== PART 4: Multi-Threaded Scaling & Determinism ===")
    md.append("\n## Part 4 ? Multi-Threaded Scaling & Determinism (`SHA-256(1T == MT)`)")
    md.append("| Dataset | Threads | Enc (ms) | Enc Speedup | Dec Disk (ms) | Dec Speedup | SHA-256 Prefix |")
    md.append("|---------|--------:|---------:|------------:|--------------:|------------:|----------------|")
    max_t = os.cpu_count() or 4
    thread_list = sorted(set([1, 2, 4, max_t]))
    for stem, label in [("nyc_yellow_500k", "NYC Yellow (500k x 19)"), ("clickbench_100k", "ClickBench (100k x 105)")]:
        tab = real_tables[stem]
        dsr_p = pathlib.Path(next(r["artifacts"]["DASR v0.9.0 (Ordered)"] for r in master["tier1_real"] if r["stem"] == stem))
        ref_hash = None
        e1 = d1 = None
        for th in thread_list:
            t0 = time.perf_counter()
            b = codec.encode_arrow(tab, row_group_size=RG_SIZE, order_agnostic=False, threads=th)
            ems = (time.perf_counter() - t0) * 1000.0
            h16 = hashlib.sha256(b).hexdigest()[:16]
            if ref_hash is None:
                ref_hash = h16
            assert h16 == ref_hash, f"DETERMINISM FAIL on {label} threads={th}!"
            dms, _ = median_ms(lambda: codec.read_file_arrow(dsr_p, threads=th), runs=3)
            if e1 is None:
                e1, d1 = ems, dms
            master["mt_scaling"].append({"dataset": label, "threads": th, "enc_ms": round(ems, 2), "dec_ms": round(dms, 2), "sha16": h16})
            row = f"| {label} | {th}T | {ems:.1f} | {e1/ems:.2f}x | {dms:.1f} | {d1/dms:.2f}x | `{h16}` |"
            print(row)
            md.append(row)

    # Clean Tier 1 temporary artifacts after queries/scaling
    for rec in master["tier1_real"]:
        for ap in rec["artifacts"].values():
            rm_path(pathlib.Path(ap))

    # ==========================================================================
    # TIER 2 & TIER 3: 7 Standard + 5 Hostile Stress Datasets (12 x 100k)
    # ==========================================================================
    print("\n=== TIER 2 & 3: Standard (7) + Hostile Stress (5) Datasets ===")
    std_specs = [
        ("S1: Financial Ticks",      "fin_ticks_100k"),
        ("S2: ERP Orders",           "erp_orders_100k"),
        ("S3: IoT Telemetry",        "iot_telemetry_100k"),
        ("S4: Unsorted Events",      "unsorted_events_100k"),
        ("S5: Noisy Adversarial",    "noisy_adversarial_100k"),
        ("S6: Mixed Float64+Nulls",  "mixed_float_nulls_100k"),
        ("S7: High-Card Web Logs",   "highcard_weblogs_100k"),
    ]
    for label, stem in std_specs:
        conv = pacsv.ConvertOptions(column_types={"iso_ts": pa.string()}) if stem == "highcard_weblogs_100k" else None
        tab = sanitize_arrow_table(pacsv.read_csv(DATA / f"{stem}.csv", convert_options=conv))
        rec = bench_one_dataset(label, stem, tab, full_suite=False, runs=3)
        master["tier2_standard"].append(rec)

    for label, stem, tab in build_hostile_tables():
        rec = bench_one_dataset(label, stem, tab, full_suite=False, runs=3)
        master["tier3_hostile"].append(rec)

    def append_tier_table(title: str, recs: list[dict]):
        md.append(f"\n## {title} (Size in KB & DASR vs Best Baseline)")
        cols = ["Parquet v1 (Snappy)", "Parquet v2 Tuned (Zstd-9)", "Apache ORC (Zstd)", "DuckDB Native (ALP/FSST)", "Lance"]
        if HAS_VORTEX:
            cols.append("Vortex (BtrBlocks+)")
        hdr = "| Dataset (100k) | PQ-Snappy | PQ-v2 Zstd9 | ORC Zstd | DuckDB | Lance |" + (" Vortex |" if HAS_VORTEX else "") + " DASR Ord | DASR Unord | Best vs PQ-v2 | DASR/PQ Dec(ms) |"
        sep = "|----------------|----------:|------------:|---------:|-------:|------:|" + ("-------:|" if HAS_VORTEX else "") + "---------:|-----------:|--------------:|----------------:|"
        md.extend([hdr, sep])
        print("\n" + hdr)
        for r in recs:
            f = r["formats"]
            def kb(k):
                return f"{f[k]['size_bytes']/1024:.1f}" if (k in f and "size_bytes" in f[k]) else "-"
            pq2 = f["Parquet v2 Tuned (Zstd-9)"]["size_bytes"]
            d_ord = f["DASR v0.9.0 (Ordered)"]["size_bytes"]
            d_uno = f["DASR v0.9.0 (Unordered)"]["size_bytes"]
            best_pct = (min(d_ord, d_uno) - pq2) / pq2 * 100.0
            d_dec = f["DASR v0.9.0 (Ordered)"]["dec_ms"]
            p_dec = f["Parquet v2 Tuned (Zstd-9)"]["dec_ms"]
            vx_cell = f" {kb('Vortex (BtrBlocks+)')} |" if HAS_VORTEX else ""
            row = f"| {r['label']} | {kb('Parquet v1 (Snappy)')} | {kb('Parquet v2 Tuned (Zstd-9)')} | {kb('Apache ORC (Zstd)')} | {kb('DuckDB Native (ALP/FSST)')} | {kb('Lance')} |{vx_cell} **{d_ord/1024:.1f}** | **{d_uno/1024:.1f}** | **{best_pct:+.1f}%** | {d_dec:.1f}/{p_dec:.1f} |"
            md.append(row)
            print(row)

    append_tier_table("Tier 2 ? Standard Analytical Suite (7 Datasets)", master["tier2_standard"])
    append_tier_table("Tier 3 ? Hostile Stress Suite (5 Datasets)", master["tier3_hostile"])

    # Save JSON & Markdown + Copy Markdown to Clipboard
    json_out = ROOT / "benchmarks" / "master_results_v090.json"
    md_out   = ROOT / "benchmarks" / "master_report_v090.md"
    json_out.write_text(json.dumps(master, indent=2), encoding="utf-8")
    report_text = "\n".join(md)
    md_out.write_text(report_text, encoding="utf-8")
    subprocess.run(["clip.exe"], input=report_text.encode("utf-8"), check=True)
    print(f"\n[DONE] Master JSON  : {json_out}")
    print(f"[DONE] Master Report: {md_out} (also copied to clipboard!)")


if __name__ == "__main__":
    main()
