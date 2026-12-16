# DASR-Table (`v0.9.0` / Wire Format `DSRT v9`)

### Deterministic Adaptive Structural-Relational Compression for Columnar Data Lakes

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE) [![Rust](https://img.shields.io/badge/Rust-Zero--Dependency%20Core-orange.svg)](crates/dasr-core) [![Wire Format](https://img.shields.io/badge/Wire%20Format-DSRT%20v9-teal.svg)](#wire-format-specification-dsrt-v9) [![Arrow Fidelity](https://img.shields.io/badge/Apache%20Arrow-17%20Logical%20Types-brightgreen.svg)](#apache-arrow-logical-type-fidelity) [![Determinism](https://img.shields.io/badge/Multi--Thread-Bit--Exact%20SHA--256-blueviolet.svg)](#4-multi-threaded-scaling--bit-exact-determinism)

**Author:** Hesam Ahadi  
**Repository:** [https://github.com/HesamAhadi/DASR](https://github.com/HesamAhadi/DASR)  
**Technical Paper:** [`paper/DASR_Table.pdf`](paper/DASR_Table.pdf) ([LaTeX Source](paper/DASR_Table.tex))

---

## Table of Contents
1. [Overview & Motivation](#overview--motivation)
2. [Key Highlights](#key-highlights)
3. [System Architecture (`DSRT v9`)](#system-architecture-dsrt-v9)
   - [Two-Pass MDL Formulation](#two-pass-mdl-formulation)
   - [Pass 0: Lossless Decimal Lifting & Single-Column Charts](#pass-0-lossless-decimal-lifting--single-column-charts)
   - [Pass 2: Bounded-Depth Cross-Column Dependency DAG (`depth <= 2`)](#pass-2-bounded-depth-cross-column-dependency-dag-depth--2)
   - [Stratified-Probe Canonical Multiset Ordering (`--unordered`)](#stratified-probe-canonical-multiset-ordering---unordered)
4. [Wire Format Specification (`DSRT v9`) & True `File::seek` Partial I/O](#wire-format-specification-dsrt-v9--true-fileseek-partial-io)
5. [Apache Arrow Logical-Type Fidelity](#apache-arrow-logical-type-fidelity)
6. [Comprehensive Benchmark Evaluation (15 Datasets x 12 Formats)](#comprehensive-benchmark-evaluation-15-datasets-x-12-formats)
   - [1. Tier 1: Unmodified Real-World Public Corpora](#1-tier-1-unmodified-real-world-public-corpora)
   - [2. ClickBench 105-Column Autopsy & v0.9.0 Ablation](#2-clickbench-105-column-autopsy--v090-ablation)
   - [3. Tier 2 & 3: Standard Analytical & Hostile Stress Suites](#3-tier-2--3-standard-analytical--hostile-stress-suites)
   - [4. True Disk Partial I/O (`Column Pruning` & `Zone-Map Pushdown`)](#4-true-disk-partial-io-column-pruning--zone-map-pushdown)
   - [5. Multi-Threaded Scaling & Bit-Exact Determinism](#5-multi-threaded-scaling--bit-exact-determinism)
7. [Candid Engineering Trade-offs & Caveats](#candid-engineering-trade-offs--caveats)
8. [Repository Structure](#repository-structure)
9. [Building from Source](#building-from-source)
10. [Usage Guide (CLI, Python/PyArrow, C/C++ FFI)](#usage-guide-cli-pythonpyarrow-cc-ffi)
11. [Reproducing All Benchmarks, Figures & Paper](#reproducing-all-benchmarks-figures--paper)
12. [Citation & License](#citation--license)

---

## Overview & Motivation

Production columnar storage formats---including **Apache Parquet**, **Apache ORC**, **Arrow Feather**, **DuckDB native storage (ALP/FSST)**, **Lance**, and **Vortex** (the Linux Foundation open-source successor to BtrBlocks)---compress every column as an isolated, independent random variable. In real-world analytical tables, however, columns are strongly coupled by algebraic identities, physical laws, and functional dependencies:

- In **NYC Yellow Taxi**, `total_amount` closely tracks `fare_amount + tip_amount`, `tpep_dropoff_datetime` follows `tpep_pickup_datetime + duration`, `Airport_fee` is functionally determined by `PULocationID`, and `improvement_surcharge` is determined by `mta_tax`.
- In **wide web-analytics schemas** such as **ClickBench (105 columns)**, medium-to-high cardinality 64-bit hashes (`UserID`, `URLHash`, `RefererHash`) and multi-byte UTF-8 text columns (`Title`, `URL`, `Referer`, `SearchPhrase`) repeat 5x-20x per row group, causing naive lightweight codecs to fall back to raw bit-packing or full-column LZ scans.

**DASR-Table** closes both gaps inside a clean, **zero-dependency Rust engine** (`dasr-core`, `dasr-codec`, `dasr-cli`, `dasr-ffi`) with a zero-copy chunked PyArrow bridge. It unifies Minimum Description Length (MDL) single-column adaptive coding with a **bounded-depth (`depth <= 2`) cross-column dependency DAG** per independent row group, while preserving strict systems invariants required in real data lakes: full Apache Arrow logical schema fidelity, true `File::seek` partial disk I/O with per-column CRC-32C verification, and bit-exact `SHA-256` determinism across arbitrary thread counts.

---

## Key Highlights

- **Smallest Compressed Size on 15 / 15 Benchmarked Datasets:** Outperforms Parquet v1/v2 (Snappy, LZ4, Zstd-9, Brotli-8), Apache ORC (Zstd), Arrow Feather v2, DuckDB 2.0.1, Lance 15.0, Vortex 0.97 (BtrBlocks+), and CSV+Zstd-9 across every real-world, analytical, and hostile stress dataset.
- **48.3%-59.3% Smaller on Real NYC TLC Taxi & 27.0% Smaller on 105-Col ClickBench** compared to tuned Parquet v2 (`Dict + BYTE_STREAM_SPLIT + Zstd-9`), and **38.6%-51.4% smaller** than Vortex.
- **25.8%-85.3% Smaller Across 12 Standard & Hostile Stress Tables** (including sparse outliers, mid-group regime shifts, unstructured JSON/User-Agent/UUIDv4 text, 40-column enterprise tables, non-decimal scientific `Float64` with 20% NULLs, and cross-type `Int <-> Str` functional dependencies).
- **True `File::seek` Partial Disk I/O:** Zone-map row-group skipping and column pruning read only **3.49%-5.64%** of file bytes on selective queries, running **1.58x-1.78x faster** than tuned Parquet v2 and **2.02x-4.37x faster** than Lance.
- **Provably Bounded DAG Depth (`depth <= 2`):** Any single-column projection decodes at most `1 + 2 + 4 = 7` columns in the absolute worst case (typically 1-3 in practice), in at most 3 lock-free parallel topological layers.
- **Bit-Exact Multi-Threaded Determinism:** Scales up to **4.34x** (NYC Yellow) and **3.27x** (105-col ClickBench) across 1 to 16 threads while emitting byte-for-byte identical `SHA-256` output.
- **Zero External Rust Crate Dependencies:** Entire codec core, 4-way interleaved rANS, LZ77 match finder, Slicing-by-8 Castagnoli CRC-32C, `FxHashMap`, and multi-threaded work-stealing runtime are written in pure standard Rust.

---

## System Architecture (`DSRT v9`)

### Two-Pass MDL Formulation

An input table of `N` rows and `M` columns is partitioned into independent row groups of size `R` (default `R = 65,536`). Within each row group `G`, DASR-Table minimizes the exact serialized byte length over the space of acyclic column dependency graphs of depth at most 2:

```text
M*(G) = argmin_{M in C_{<=2}} [ L_dir(M) + sum_{j=0}^{M-1} L(c_j | parents_M(j)) ]
```

Every candidate chart is serialized (or strictly upper-bounded) in exact bytes before acceptance, guaranteeing that no relational heuristic can ever inflate a column beyond its best independent baseline.

### Pass 0: Lossless Decimal Lifting & Single-Column Charts

1. **Lossless Decimal Float Lifting (`Float64` / `Float32` -> Exact `Int64` View):**
   Probes power-of-ten scales `s in {0..6}` and verifies bit-exact IEEE-754 roundtrip equality `((k as f64) / 10^s).to_bits() == x.to_bits()` (preserving `-0.0`, subnormals, and NaNs). Unlike standalone float compressors, **lifted floats participate directly in Pass 2 cross-column equations and functional dependencies**. Non-decimal scientific floats fall back to `FloatSci` (MDL across byte-plane transposition, XOR planes, sorted-delta planes, and 2nd-order prediction).
2. **Adaptive Integer Streams (`IntStream`, `DeltaStream`, `AffineStream`):**
   Competes raw values, 1st-order deltas, and linear affine trends (`y_i = alpha * i + beta + r_i`), encoding each residual stream via exact MDL across 8 primitives:
   - `Constant` & `Branchless BitPack`
   - `RLE` & `MiniBlock-128 BitPack` (isolates sparse extreme outliers and mid-group regime shifts)
   - `BitClassRans` & `4-Way Interleaved Flat rANS`
   - `RansTableU16` (exact frequency-table rANS up to `2,048` unique keys)
   - `GcdStream` with sparse outlier separation (e.g., extracts 1-second granularity from microsecond timestamps)
   - **`IntDict` (`<= 32,768` unique keys, new in v0.9.0):** Frequency-ranked dictionary for high-cardinality 64-bit hashes/IDs (e.g., ClickBench `UserID`, `URLHash`, `RefererHash`). Keys are stored recursively via `IntStream`, and row ranks are encoded with **`RankU32`** (MDL across `BitPackU32`, unsigned base-0 `BitClassRansU32` with zero sign-bit waste, and `RleRankU32` for session-clustered traffic).
3. **Adaptive String Charts:**
   - `DictStream` (compact flat dictionary for low-cardinality enumerations)
   - `StrPrefixRans` (adjacent-row LCP + 4-way rANS)
   - `StrSplitToken` (recursive structural decomposition on `/`, `-`, `:`, `T`, space into typed sub-columns)
   - `StrLzRans` (LZ77 match finder + 4-way interleaved rANS for high-entropy unstructured text such as JSON and User-Agents)
   - **`StrCompressedDict` (`<= 32,768` unique strings, new in v0.9.0):** Extracts unique strings, sorts them lexicographically, and compresses the dictionary itself via MDL between `StrPrefixRans` and **UTF-8 char-boundary aligned Front-Coding (LCP) + LZ77 + 4-way rANS**. Alignment ensures multi-byte Cyrillic, CJK, and emoji sequences are never split mid-codepoint (`while l > 0 && l < cur.len() && (cur[l] & 0xC0) == 0x80 { l -= 1; }`). Row IDs compete via MDL between direct lex IDs and frequency-ranked `RankU32` (with RLE). When deduplication achieves `>= 3x` (`k <= n / 3`), full-column `StrLzRans` is bypassed automatically.

### Pass 2: Bounded-Depth Cross-Column Dependency DAG (`depth <= 2`)

Pass 2 evaluates inter-column relations across all integer views (including lifted floats) and string columns using fast sample gates and reusable epoch-tagged scratch buffers (zero heap allocations per candidate pair):

| Cross-Column Chart | Model / Relation | Discovery & Decoding Mechanism |
| :--- | :--- | :--- |
| **`CrossLinear`** | `c_t = a * c_b + r` | 512-row slope estimator + bit-width reduction gate; linear reconstruction |
| **`CrossLinear2`** | `c_t = a * c_{b1} + b * c_{b2} + r` | 8-row Top-K (`K=4`) screening for wide tables; exact residual coding |
| **`CrossMul`** | `c_t = c_{b1} * c_{b2} + r` | Sample-gated multiplicative residual coding |
| **`CrossFD` (`Int<->Int/Str`)** | `c_t = LUT[c_k]` + sparse exceptions | Dual sample gate (repeated-key purity `>= 80%` & mode-miss gain `>= 25%`) + `O(n)` **Boyer-Moore majority voting**; decoded in `O(1)` via L1-resident dense LUT (`span < 16,384`) or `FxHashMap` |

**Greedy Acyclic Depth-Bounded Resolution:** Candidates are sorted strictly by `(byte_gain desc, target_idx asc, chart_id asc)` and accepted only if no cycle is introduced and the longest directed path remains `<= 2`. This guarantees lock-free parallel decoding in at most 3 topological layers and strictly bounds single-column projection fan-in to at most 7 columns.

### Stratified-Probe Canonical Multiset Ordering (`--unordered`)

When row order is semantically insignificant (analytical multisets, logs, fact tables), `--unordered` builds a **4-chunk stratified probe** (8,192 rows sampled evenly across the entire table) to evaluate composite sort keys `(cat_1, int_1)` using exact MDL byte length, applying canonical reordering only if compressed size drops by `>= 2%`.

---

## Wire Format Specification (`DSRT v9`) & True `File::seek` Partial I/O

```text
[DSRT v9 File Header]
  Magic("DSRT") | Version(9) | Flags(order_agnostic) | TotalRows | NumCols
  Schema[0..M-1]   : (PhysTag, LogicalType[0..15], TimezoneUTF8, ColNameUTF8)
  GroupMeta[0..G-1]: (NumRows, GroupBytes, ZoneMaps[0..M-1]: NullCount + Min/Max)

[Row Group g (independent, parallelizable)]
  Directory : NumRows | Entries[0..M-1]: (ColIdx, ChartId, Null+FloatScale, Deps[], Len, ColCRC32C)
  Payloads  : ColBlob[0] | ColBlob[1] | ... | ColBlob[M-1] | GroupCRC32C
```

- **Zero-I/O Row-Group Skipping:** `DasrFileReader::open` parses only the header and Zone Maps. Non-matching row groups are skipped without touching their disk pages.
- **Verified Column Pruning via `File::seek`:** For each surviving group, only the compact group directory is read, the backward DAG closure of requested columns is computed, targeted `File::seek` calls read exclusively active byte ranges, and each fetched column is verified against its 4-byte Slicing-by-8 Castagnoli `ColCRC32C`.
- **Zero-Copy Chunked Arrow Bridge:** `dasr-ffi` returns one `DasrTableHandle` per row group inside `DasrChunkedHandle`, wrapped in Python via `pyarrow.foreign_buffer` with zero inter-group memory concatenation.

---

## Apache Arrow Logical-Type Fidelity

DASR-Table natively preserves **17 Apache Arrow logical types** (with arbitrary NULL bitmaps and UTF-8 timezones) verified with strict `schema.equals() == True` and `table.equals() == True`:

| Category | Preserved Apache Arrow Logical Types |
| :--- | :--- |
| **Boolean & Signed Int** | `bool`, `int8`, `int16`, `int32`, `int64` |
| **Unsigned Int** | `uint8`, `uint16`, `uint32` |
| **Floating-Point** | `float32`, `float64` (bit-exact IEEE-754 via Decimal Lifting or `FloatSci`) |
| **Temporal** | `date32`, `date64`, `timestamp[s]`, `timestamp[ms]`, `timestamp[us]`, `timestamp[ns]` (with full timezone strings, e.g., `UTC`, `America/New_York`) |
| **Strings** | `utf8` (`string`), `large_utf8` (`large_string`) |

---

## Comprehensive Benchmark Evaluation (15 Datasets x 12 Formats)

**Hardware & Toolchain:** `Windows-11-10.0.26300-SP0` | `16` logical CPUs (`Intel64 Family 6 Model 186 Stepping 2, GenuineIntel`) | Python `3.12.10` | PyArrow `26.0.1` | DuckDB `2.0.1` | Vortex `0.97.0` | Lance `15.0.0` | Zstandard `0.26.0` | Apache ORC (`True`) | Row-Group Size `R = 65,536` (ORC 16 MB stripes). All timings are medians of 3-5 warmed runs.

### 1. Tier 1: Unmodified Real-World Public Corpora

| Format / Engine | NYC Yellow (500k x 19) KB | Yellow vs PQ2 | Yellow Enc/Dec (ms) | NYC Green (56.5k x 20) KB | Green vs PQ2 | Green Enc/Dec (ms) | ClickBench (100k x 105) KB | ClickBench vs PQ2 | ClickBench Enc/Dec (ms) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| Parquet v1 (Snappy) | 10,274.4 | +26.6% | 224.5 / 13.7 | 1,480.1 | +34.2% | 31.5 / 2.5 | 10,322.3 | +62.0% | 259.3 / 17.9 |
| Parquet v1 (Zstd-9) | 8,115.7 | -0.0% | 415.2 / 9.5 | 1,102.9 | -0.0% | 53.2 / 2.8 | 6,370.7 | -0.0% | 588.2 / 21.9 |
| Parquet v2 (LZ4) | 10,090.4 | +24.3% | 246.8 / 11.0 | 1,422.6 | +29.0% | 29.6 / 2.5 | 9,426.8 | +47.9% | 260.0 / 16.2 |
| Parquet v2 Tuned (Dict+BSS+Zstd-9) | 8,117.7 | +0.0% | 421.6 / 14.1 | 1,103.2 | +0.0% | 55.1 / 2.5 | 6,372.0 | +0.0% | 533.6 / 17.8 |
| Parquet v2 (BSS+Brotli-8) | 7,973.1 | -1.8% | 1983.1 / 14.4 | 1,052.3 | -4.6% | 245.6 / 4.3 | 6,155.5 | -3.4% | 1623.0 / 28.2 |
| Apache ORC (Zstd) | 8,926.5 | +10.0% | 250.7 / 61.5 | 1,066.3 | -3.3% | 29.9 / 7.8 | 8,219.1 | +29.0% | 254.3 / 75.0 |
| Arrow Feather v2 (Zstd-9) | 9,501.4 | +17.0% | 200.3 / 13.5 | 1,121.9 | +1.7% | 17.9 / 1.9 | 7,731.1 | +21.3% | 166.7 / 14.0 |
| DuckDB 2.0.1 Native (ALP/FSST) | 13,324.0 | +64.1% | 134.8 / 42.4 | 1,804.0 | +63.5% | 92.7 / 23.4 | 12,556.0 | +97.0% | 577.8 / 79.4 |
| Lance 15.0 (`pylance`) | 18,316.9 | +125.6% | 42.5 / 29.0 | 1,371.8 | +24.3% | 15.3 / 2.5 | 13,429.3 | +110.8% | 49.2 / 33.3 |
| Vortex 0.97 (BtrBlocks+ / ALP+FSST) | 7,137.3 | -12.1% | 60.2 / 16.3 | 851.9 | -22.8% | 17.6 / 2.0 | 7,572.6 | +18.8% | 149.6 / 14.2 |
| CSV + Zstd-9 (Byte-Stream) | 8,133.1 | +0.2% | 285.3 / 37.5 | 965.6 | -12.5% | 85.1 / 4.3 | 7,319.5 | +14.9% | 210.8 / 45.0 |
| **DASR-Table v0.9.0 (Ordered)** | **4,195.9** | **-48.3%** | **380.1 / 19.4** | **477.6** | **-56.7%** | **192.0 / 3.1** | **4,652.5** | **-27.0%** | **1087.7 / 32.4** |
| **DASR-Table v0.9.0 (Unordered)** | **3,470.9** | **-57.2%** | **699.3 / 17.0** | **448.8** | **-59.3%** | **341.8 / 3.1** | **4,652.5** | **-27.0%** | **1557.7 / 31.9** |

<p align="center">
  <img src="paper/figures/fig1_size_comparison.svg" alt="Size Comparison across 15 Datasets" width="100%"/>
</p>
<p align="center">
  <img src="paper/figures/fig2_pareto_frontier.svg" alt="Pareto Frontier: Size vs Encode and Decode Latency" width="96%"/>
</p>

**What DASR-Table Discovers Automatically on NYC Yellow Taxi (RG0):**
- `total_amount` -> `CrossLinear2` (`1*fare_amount + 1*tip_amount`): `110.9 KB` (PQ-v2) -> **`22.0 KB` (`-80.2%`)**
- `tpep_pickup_datetime` -> `GcdStream` (`g = 1,000,000` us = 1-second resolution): **`-63.6%`**
- `tpep_dropoff_datetime` -> `CrossLinear` (`1*pickup + duration`): **`-67.8%`**
- `Airport_fee`, `RatecodeID`, `mta_tax`, `improvement_surcharge` -> Boyer-Moore `CrossFD`: **`-50.8%` to `-93.9%`**

### 2. ClickBench 105-Column Autopsy & v0.9.0 Ablation

Evaluating 105-column **ClickBench `hits_0`** (`100k x 105`, multi-byte Cyrillic UTF-8 web logs & 64-bit hashes) drove the core architectural leap from `v0.8.1` to `v0.9.0`:

| ClickBench (`100k x 105`) | Total Size (KB) | vs PQ-v2 Zstd-9 | 16T Encode (ms) | 16T Scaling | Disk Decode (ms) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| `Parquet v2 Tuned (Zstd-9)` | 6,372.0 | +0.0% | 533.6 | - | 17.8 |
| `Vortex 0.97 (BtrBlocks+)` | 7,572.6 | +18.8% | 149.6 | - | 14.2 |
| `DASR v0.8.1` (before `IntDict` & `StrCompressedDict`) | 8,894.0 | +39.6% | 3,419.9 | 0.89x (2T: 0.51x) | 72.0 |
| **`DASR v0.9.0` (`IntDict` + UTF-8 `StrCompressedDict` + Epoch Pass 2)** | **4,652.5** | **-27.0%** | **1,060.3** | **3.27x** | **32.4** |

Column-level autopsy showed that in `v0.8.1`, DASR already beat Parquet v2 on 94/105 columns (`-775 KB` in RG0), while just **8 high-cardinality columns** (`UserID`, `RefererHash`, `URLHash`, `Title`, `Referer`, `URL`, `SearchPhrase`, `OriginalURL`) created a `+2,552 KB` deficit. Adding `IntDict <= 32,768`, UTF-8-aligned `StrCompressedDict`, and capping intra-group `col_threads <= 4` slashed total size by **47.7%** and turned a `0.51x` multi-threaded allocator regression into a **3.27x** speedup.

### 3. Tier 2 & 3: Standard Analytical & Hostile Stress Suites

All 12 datasets contain 100,000 rows (`S1-S7` domain workloads; `H1-H5` adversarial stress workloads). DASR-Table v0.9.0 achieves the **smallest file size on 12 out of 12 datasets** and decodes faster than or equal to Parquet v2 on 9 of 12:

| Dataset (100,000 rows) | PQ-v1 Snappy | PQ-v2 Zstd-9 | ORC Zstd | DuckDB 2.0 | Lance 15 | Vortex 0.97 | **DASR Ord** | **DASR Unord** | **Best vs PQ-v2** | **Dec ms (DASR / PQ2)** |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| S1: Financial Ticks | 1,181.8 | 819.6 | 734.2 | 1,292.0 | 1,152.0 | 883.4 | **200.7** | **200.7** | **-75.5%** | **2.0** / 3.2 |
| S2: ERP Orders | 1,228.4 | 889.2 | 839.4 | 1,292.0 | 933.7 | 585.5 | **194.8** | **194.8** | **-78.1%** | **1.9** / 3.0 |
| S3: IoT Telemetry | 904.9 | 562.2 | 255.3 | 524.0 | 679.2 | 632.6 | **82.4** | **82.4** | **-85.3%** | **1.9** / 4.7 |
| S4: Unsorted Events | 952.4 | 735.1 | 641.0 | 1,036.0 | 679.1 | 554.7 | **397.2** | **197.7** | **-73.1%** | **2.4** / 4.0 |
| S5: Noisy Adversarial | 1,609.2 | 1,094.7 | 693.0 | 1,036.0 | 2,012.6 | 594.8 | **512.8** | **512.8** | **-53.2%** | **2.0** / 2.6 |
| S6: Mixed Float64+Nulls | 1,832.3 | 1,473.1 | 1,044.9 | 1,292.0 | 1,493.1 | 1,124.3 | **595.6** | **595.6** | **-59.6%** | **2.6** / 2.7 |
| S7: High-Card Web Logs | 2,235.6 | 1,000.9 | 752.2 | 3,084.0 | 3,730.4 | 2,397.9 | **233.0** | **233.0** | **-76.7%** | **4.8** / 4.4 |
| H1: Outliers + Zipf5k + Regime | 523.9 | 430.1 | 349.0 | 1,036.0 | 468.9 | 458.2 | **324.3** | **195.7** | **-54.5%** | **1.4** / 1.4 |
| H2: JSON + UserAgent + UUIDv4 | 5,166.9 | 2,972.2 | 3,104.4 | 3,852.0 | 5,671.1 | 3,550.2 | **2,047.6** | **2,047.6** | **-31.1%** | **9.3** / 7.2 |
| H3: Wide 40-Col Enterprise | 10,644.3 | 7,707.6 | 7,360.8 | 6,668.0 | 6,428.4 | 6,526.1 | **4,983.4** | **4,983.4** | **-35.3%** | **7.2** / 9.8 |
| H4: Sci Float64 + 20% NULLs | 1,571.5 | 1,496.6 | 1,204.7 | 1,804.0 | 1,617.4 | 1,406.0 | **1,111.0** | **1,111.0** | **-25.8%** | **4.5** / 1.9 |
| H5: Cross-Type FD (Int<->Str) | 573.1 | 563.7 | 858.5 | 1,292.0 | 571.4 | 561.2 | **243.1** | **118.9** | **-78.9%** | **2.0** / 2.2 |

### 4. True Disk Partial I/O (`Column Pruning` & `Zone-Map Pushdown`)

| Real-World Disk Query | DASR `File::seek` I/O | **DASR v0.9.0 (ms)** | PQ-v2 Tuned (ms) | Lance 15 (ms) | DuckDB 2.0* (ms) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| NYC Yellow (500k): `SELECT Airport_fee` (1/19 cols) | **8.41% (353 KB)** | **1.94** | 1.66 | 1.57 | 18.59 |
| NYC Yellow (500k): `SELECT total_amount` (1/19 cols) | **24.05% (1009 KB)** | **2.74** | 1.60 | 3.09 | 18.91 |
| NYC Yellow (500k): `WHERE pickup BETWEEN 1%` (3/19 cols) | **5.64% (skip 7/8)** | **1.34** | 2.38 | 5.86 | 18.97 |
| ClickBench (100k x 105): `SELECT 3/105 cols` | **18.42% (856 KB)** | **2.04** | 2.22 | 1.59 | 19.94 |
| ClickBench (100k x 105): `WHERE EventTime BETWEEN 5%` | **3.49% (skip 0/2)** | **1.40** | 2.21 | 2.83 | 18.76 |

*Note: DuckDB query timings above open a fresh read-only connection per timed query (`~16-18 ms` cold-open overhead); a warm persistent DuckDB session runs these queries in sub-millisecond to low-millisecond time.*

<p align="center">
  <img src="paper/figures/fig3_disk_queries.svg" alt="Disk Partial I/O Queries via File::seek" width="100%"/>
</p>

### 5. Multi-Threaded Scaling & Bit-Exact Determinism

| Dataset | Worker Threads | Encode (ms) | Encode Speedup | Disk Decode (ms) | Decode Speedup | Bit-Exact `SHA-256` Prefix |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| NYC Yellow (500k x 19) | `1T` | 1392.5 | **1.00x** | 41.3 | **1.00x** | `0419d51a6dcefc95` |
| NYC Yellow (500k x 19) | `2T` | 793.2 | **1.76x** | 26.1 | **1.58x** | `0419d51a6dcefc95` |
| NYC Yellow (500k x 19) | `4T` | 475.5 | **2.93x** | 16.5 | **2.50x** | `0419d51a6dcefc95` |
| NYC Yellow (500k x 19) | `16T` | 320.9 | **4.34x** | 16.3 | **2.54x** | `0419d51a6dcefc95` |
| ClickBench (100k x 105) | `1T` | 3466.8 | **1.00x** | 73.2 | **1.00x** | `0cae2056110b670f` |
| ClickBench (100k x 105) | `2T` | 2373.9 | **1.46x** | 55.6 | **1.32x** | `0cae2056110b670f` |
| ClickBench (100k x 105) | `4T` | 1468.1 | **2.36x** | 39.8 | **1.84x** | `0cae2056110b670f` |
| ClickBench (100k x 105) | `16T` | 1060.3 | **3.27x** | 32.8 | **2.23x** | `0cae2056110b670f` |

<p align="center">
  <img src="paper/figures/fig4_mt_scaling.svg" alt="Multi-Threaded Scaling and SHA-256 Determinism" width="96%"/>
</p>

---

## Candid Engineering Trade-offs & Caveats

1. **Wide-Schema Encode Latency:** While DASR encodes NYC Yellow (19 cols) faster than Parquet v2 Zstd-9 (`380.1 ms` vs `421.6 ms`), relational search across 105 ClickBench columns takes `1,087.7 ms` (`2.0x` slower than Parquet v2 Zstd-9 and `7.3x` slower than Vortex, though faster than Parquet v2 Brotli-8 at `1,623.0 ms`). DASR targets write-once/read-many analytical lakes, cloud object-store archival, and bandwidth-constrained transfers rather than ultra-low-latency streaming ingest.
2. **Scalar rANS vs. SIMD Full-Scan Decode:** On full-table scans of NYC Yellow (`19.4 ms` vs `14.1 ms` PQ-v2) and ClickBench (`32.4 ms` vs `14.2 ms` Vortex), pure-Rust scalar rANS and DAG reconstruction trade CPU cycles for `27%-59%` smaller storage. Vectorized SIMD rANS and the Arrow C Data Interface are planned for future work.
3. **DAG Fan-In on Derived Single-Column Projections:** Projecting `total_amount` alone reads `24.05%` of the file (`2.74 ms` vs `1.60 ms` PQ-v2) because it reconstructs `fare_amount` and `tip_amount`. Theorem 1 bounds worst-case fan-in to `depth <= 2` (`<= 7` columns), and a configurable fan-in gain threshold can further trade ratio for projection isolation.
4. **Baseline Measurement Transparency:** DuckDB allocates fixed 256 KB transactional storage blocks and catalog metadata (amplifying size on smaller 56k-100k tables), and ClickBench `uint16` columns were widened to `int32` exclusively for Apache ORC since ORC lacks unsigned integers.

---

## Repository Structure

```text
DASR/
??? Cargo.toml                         # Rust workspace manifest (v0.9.0)
??? LICENSE                            # MIT License (Hesam Ahadi)
??? README.md                          # Complete documentation & benchmark report
??? crates/
?   ??? dasr-core/                     # Zero-dep primitives: 4-way rANS, BitClassRans, IntDict,
?   ?                                  #   RankU32, StrCompressedDict, LZ77, Slicing-by-8 CRC32C
?   ??? dasr-codec/                    # DSRT v9 container, MDL Pass 0/2, depth<=2 DAG,
?   ?                                  #   Boyer-Moore CrossFD, DasrFileReader (File::seek)
?   ??? dasr-cli/                      # Native CLI (encode / decode / inspect)
?   ??? dasr-ffi/                      # C-ABI shared library (DasrBuilder, DasrChunkedHandle)
??? include/
?   ??? dasr.h                         # C/C++ public FFI header
??? python/
?   ??? dasr_py.py                     # Zero-copy Chunked PyArrow & Parquet bridge
??? benchmarks/
?   ??? run_master_benchmark.py        # Automated 15-dataset x 12-format benchmark runner
?   ??? master_results_v090.json       # Raw exact JSON metrics used for all tables & figures
?   ??? master_report_v090.md          # Generated Markdown benchmark summary
??? paper/
    ??? DASR_Table.pdf                 # Compiled technical paper
    ??? DASR_Table.tex                 # Complete LaTeX manuscript source
    ??? build_paper_assets.py          # Reproducible vector figure & LaTeX table generator
    ??? tab1_tier1.tex .. tab4_mt.tex  # Auto-generated LaTeX tables from JSON
    ??? figures/                       # Publication-ready PDF & SVG figures (fig1..fig4)
```

---

## Building from Source

**Prerequisites:** Rust toolchain (`1.80+`, `cargo`), Python `3.10+` with `pyarrow` for the Python bridge.

```bash
git clone https://github.com/HesamAhadi/DASR.git
cd DASR

# Run lints and full Rust unit/integration test suite
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Build optimized release CLI and shared library (target/release/dasr.dll or libdasr.so)
cargo build --release -p dasr-cli -p dasr-ffi
```

---

## Usage Guide (CLI, Python/PyArrow, C/C++ FFI)

### 1. Command-Line Interface (`dasr-cli`)

```bash
# Encode a CSV table (ordered, 65,536-row groups, auto-threads)
./target/release/dasr-cli encode input.csv output.dsr --row-group-size 65536 --threads 0

# Encode in multiset mode (--unordered) for maximum compression
./target/release/dasr-cli encode input.csv output_unord.dsr --unordered

# Inspect per-column charts, logical types, DAG dependencies, and byte sizes
./target/release/dasr-cli inspect output.dsr

# Decode back to CSV
./target/release/dasr-cli decode output.dsr restored.csv
```

### 2. Python / PyArrow Zero-Copy Bridge (`python/dasr_py.py`)

```python
import pathlib
import pyarrow.parquet as pq
from python.dasr_py import DasrCodec

codec = DasrCodec()  # Auto-loads target/release/dasr.dll
table = pq.read_table('yellow_tripdata_2024-01.parquet')

# 1. Encode Arrow Table -> DSRT v9 bytes (bit-exact across any thread count)
blob = codec.encode_arrow(table, row_group_size=65536, order_agnostic=False, threads=0)
pathlib.Path('yellow.dsr').write_bytes(blob)

# 2. Full zero-copy chunked disk read (1 Arrow chunk per Row-Group)
restored, stats = codec.read_file_arrow('yellow.dsr', threads=0)
assert restored.schema.equals(table.schema) and restored.equals(table)

# 3. True File::seek Column Pruning (reads only required column byte ranges + DAG parents)
proj_tbl, proj_stats = codec.read_file_arrow('yellow.dsr', columns=['Airport_fee'], threads=0)
print(f"Disk I/O: {proj_stats['io_pct']:.2f}% ({proj_stats['bytes_read']:,} bytes)")

# 4. True File::seek Zone-Map Predicate Pushdown (skips non-matching Row-Groups with 0 I/O)
filt_tbl, filt_stats = codec.filter_file_i64_arrow(
    'yellow.dsr',
    columns=['tpep_pickup_datetime', 'fare_amount', 'total_amount'],
    filter_col='tpep_pickup_datetime',
    min_v=1706000000000000,
    max_v=1706050000000000,
)
print(f"Skipped {filt_stats['skipped_groups']}/{filt_stats['total_groups']} groups, I/O={filt_stats['io_pct']:.2f}%")

# 5. Direct Parquet <-> DASR conversion
codec.parquet_to_dasr('input.parquet', 'output.dsr')
codec.dasr_to_parquet('output.dsr', 'roundtrip.parquet')
```

### 3. C / C++ FFI (`include/dasr.h`)

Link against `dasr.dll` / `libdasr.so` and include `include/dasr.h`. Key entry points:
- **Encoding:** `dasr_builder_new`, `dasr_builder_add_{i64,f64,str}`, `dasr_builder_set_last_logical`, `dasr_builder_encode`
- **In-Memory Zero-Copy Chunked Decode:** `dasr_decode_chunked`, `dasr_decode_projected_chunked`
- **True Disk `File::seek` Partial I/O:** `dasr_file_read_all_chunked`, `dasr_file_read_projected_chunked`, `dasr_file_read_filter_i64_range`
- **Inspection & Lifetime:** `dasr_chunked_num_chunks`, `dasr_chunked_get_chunk`, `dasr_table_col_{info,logical,i64,f64,str}`, `dasr_chunked_free`

---

## Reproducing All Benchmarks, Figures & Paper

```bash
# Install Python benchmark competitors and plotting libraries
pip install pyarrow duckdb pylance vortex-data zstandard tzdata numpy matplotlib

# Run the full 15-dataset x 12-format master benchmark suite
python benchmarks/run_master_benchmark.py

# Regenerate all 4 vector figures (PDF/SVG) and LaTeX tables from JSON
python paper/build_paper_assets.py

# Compile the technical paper PDF
cd paper && pdflatex DASR_Table.tex && pdflatex DASR_Table.tex
```

*(Note: Heavy public `.parquet` datasets?NYC Yellow/Green Taxi 2024-01 and ClickBench `hits_0.parquet`?are excluded from Git via `.gitignore` due to GitHub's 100 MB file limit; place them in `benchmarks/real_data/` to re-run Tier 1 benchmarks.)*

---

## Citation & License

If you use **DASR-Table** in research or production systems, please cite:

```bibtex
@misc{ahadi2026dasr,
  author       = {Hesam Ahadi},
  title        = {{DASR-Table}: Deterministic Adaptive Structural-Relational Compression for Columnar Data Lakes},
  year         = {2026},
  howpublished = {\url{https://github.com/HesamAhadi/DASR}},
  note         = {Version 0.9.0 (Wire Format DSRT v9)}
}
```

Released under the **MIT License** ? see [`LICENSE`](LICENSE) for details.
