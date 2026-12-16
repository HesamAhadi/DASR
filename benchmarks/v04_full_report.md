=== DASR-Table v0.4.0 (DSRT v4) vs Apache Parquet (Zstd-9 & Brotli) ? Direct PyArrow/C-ABI ===
| Dataset (100k rows) | Raw CSV | Parquet Zstd-9 | Parquet Brotli | DASR v0.4 (Ord) | DASR v0.4 (Unord) | Best vs PQ-Zstd | DLL Enc/Dec (MT) | PQ Enc/Dec |
|---------------------|---------|----------------|----------------|-----------------|-------------------|-----------------|------------------|------------|
| Financial Ticks (100k) | 4986.6 KB | 826.3 KB | 785.1 KB | **200.5 KB** | **200.5 KB** | **-75.7%** | 111.6/16.3 ms | 51.3/59.2 ms |
| ERP Orders (100k) | 3420.4 KB | 868.5 KB | 844.4 KB | **197.9 KB** | **197.9 KB** | **-77.2%** | 113.2/15.7 ms | 41.5/15.7 ms |
| IoT Telemetry (100k) | 3613.3 KB | 575.1 KB | 547.0 KB | **82.2 KB** | **82.2 KB** | **-85.7%** | 73.3/14.3 ms | 42.9/11.5 ms |
| Unsorted Events (100k) | 3205.4 KB | 740.6 KB | 736.4 KB | **397.0 KB** | **197.6 KB** | **-73.3%** | 120.2/20.0 ms | 47.1/13.5 ms |
| Noisy Adversarial (100k) | 2505.1 KB | 1023.9 KB | 1007.6 KB | **512.8 KB** | **512.8 KB** | **-49.9%** | 41.7/10.3 ms | 52.3/14.0 ms |
| Mixed Float64 + Nulls (100k) | 5048.6 KB | 1487.2 KB | 1284.4 KB | **593.5 KB** | **593.5 KB** | **-60.1%** | 75.0/13.8 ms | 48.1/16.0 ms |

DSRT v4 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=607747
  col=ts_ms            chart=Affine+MDL           bytes=12319    detail=affine
  col=symbol           chart=Dict+MDL             bytes=26       detail=dict=4
  col=bid_px           chart=Delta+MDL            bytes=12297    detail=f64(1e-2):delta1
  col=spread_px        chart=IntStream(MDL)       bytes=12326    detail=f64(1e-2):stream
  col=ask_px           chart=CrossLin2(aA+bB+r)   bytes=4        detail=f64(1e-2):1*bid_px + 1*spread_px
  col=sci_wave         chart=FloatSci(Pred2)      bytes=356614   detail=f64-pred2
  col=opt_note         chart=Delta+MDL            bytes=2790     detail=f64(1e-2):delta1

| High-Card Web Logs (100k) | 9224.0 KB | 831.7 KB | 828.1 KB | **362.2 KB** | **362.2 KB** | **-56.5%** | 186.5/83.9 ms | 107.6/16.7 ms |

DSRT v4 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=370903
  col=iso_ts           chart=StrSplitToken        bytes=182973   detail=delim=':',k=3,exc=0
  col=trace_id         chart=StrSplitToken        bytes=21       detail=delim='-',k=3,exc=0
  col=url              chart=StrSplitToken        bytes=92       detail=delim='/',k=7,exc=0
  col=status           chart=IntStream(MDL)       bytes=2509     detail=stream
  col=latency_ms       chart=IntStream(MDL)       bytes=56920    detail=stream


## 500,000-Row Scale Test (8 Row Groups): 1T vs MT, SHA-256 Determinism & Zone-Map Pushdown
- **Size (500k rows):** DASR v0.4 **`1083.7 KB`** vs Parquet Zstd-9 `3999.7 KB` (**-72.9%**)
- **Determinism (`1T == MT`):** `SHA256(1T)=9e3bf2ea0b1b5ce7` == `SHA256(MT)=9e3bf2ea0b1b5ce7` (**IDENTICAL**)
- **Encode (500k via `dasr.dll`):** `1T=770.5 ms` -> **`MT=338.9 ms`** (`2.27x` speedup) vs Parquet Zstd-9 `231.4 ms`
- **Decode (500k via `dasr.dll`):** `1T=98.4 ms` -> **`MT=59.8 ms`** (`1.65x` speedup) vs Parquet Zstd-9 `22.8 ms`
- **Zone-Map Pushdown (`SELECT ts_us,ticker,ask_cents WHERE ts_us BETWEEN ...`):** Skipped **`7/8` Row Groups**, matched `1314` rows in **`6.03 ms`** vs Parquet `3.57 ms` (Bit-Exact match!)