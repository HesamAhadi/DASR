# DASR-Table v0.8.1 ? Master Cross-Format Benchmark Report
**Environment:** `Windows-11-10.0.26300-SP0` | CPUs: `16` | Python `3.12.10` | PyArrow `26.0.1` | DuckDB `2.0.1` | Lance `15.0.0` | Vortex `0.97.0` | ORC `True`

## Tier 1 ? NYC Yellow Taxi 2024-01 (500k x 19) (Arrow RAM: 67.2 MB)
| Format / Engine | Size (KB) | Ratio vs RAM | vs PQ-v2 Tuned | Enc (ms) | Dec (ms) |
|-----------------|----------:|-------------:|---------------:|---------:|---------:|
| Parquet v1 (Snappy) | 10,274.4 | 6.7x | +26.6% | 241.4 | 10.2 |
| Parquet v1 (Zstd-9) | 8,115.7 | 8.5x | -0.0% | 484.8 | 10.8 |
| Parquet v2 (LZ4) | 10,090.4 | 6.8x | +24.3% | 265.6 | 10.3 |
| Parquet v2 Tuned (Zstd-9) | 8,117.7 | 8.5x | +0.0% | 466.9 | 12.2 |
| Parquet v2 (Brotli-8) | 7,973.1 | 8.6x | -1.8% | 5844.0 | 68.9 |
| Apache ORC (Zstd) | ERR (Unknown error: Time zone file /usr/) | - | - | - | - |
| Arrow Feather v2 (Zstd) | 9,501.4 | 7.2x | +17.0% | 875.6 | 42.4 |
| DuckDB Native (ALP/FSST) | ERR ('_duckdb.DuckDBPyConnection' object) | - | - | - | - |
| Lance | 18,316.9 | 3.8x | +125.6% | 112.5 | 80.6 |
| Vortex (BtrBlocks+) | 7,137.3 | 9.6x | -12.1% | 241.3 | 45.0 |
| CSV + Zstd-9 | 8,133.1 | 8.5x | +0.2% | 1025.4 | 115.9 |
| **DASR v0.8.1 (Ordered)** | **4,208.9** | 16.4x | **-48.2%** | 1174.2 | 69.9 |
| **DASR v0.8.1 (Unordered)** | **3,471.2** | 19.8x | **-57.2%** | 2295.4 | 55.0 |

## Tier 1 ? NYC Green Taxi 2024-01 (56.5k x 20) (Arrow RAM: 8.1 MB)
| Format / Engine | Size (KB) | Ratio vs RAM | vs PQ-v2 Tuned | Enc (ms) | Dec (ms) |
|-----------------|----------:|-------------:|---------------:|---------:|---------:|
| Parquet v1 (Snappy) | 1,480.1 | 5.6x | +34.2% | 64.5 | 11.2 |
| Parquet v1 (Zstd-9) | 1,102.9 | 7.5x | -0.0% | 169.4 | 11.9 |
| Parquet v2 (LZ4) | 1,422.6 | 5.8x | +29.0% | 67.6 | 10.8 |
| Parquet v2 Tuned (Zstd-9) | 1,103.2 | 7.5x | +0.0% | 156.6 | 9.4 |
| Parquet v2 (Brotli-8) | 1,052.3 | 7.9x | -4.6% | 694.8 | 14.7 |
| Apache ORC (Zstd) | ERR (Unknown error: Time zone file /usr/) | - | - | - | - |
| Arrow Feather v2 (Zstd) | 1,121.9 | 7.4x | +1.7% | 109.1 | 6.8 |
| DuckDB Native (ALP/FSST) | ERR ('_duckdb.DuckDBPyConnection' object) | - | - | - | - |
| Lance | 1,371.8 | 6.0x | +24.3% | 25.9 | 12.5 |
| Vortex (BtrBlocks+) | 851.9 | 9.7x | -22.8% | 62.9 | 6.3 |
| CSV + Zstd-9 | 965.6 | 8.6x | -12.5% | 307.7 | 14.8 |
| **DASR v0.8.1 (Ordered)** | **512.9** | 16.1x | **-53.5%** | 530.6 | 11.5 |
| **DASR v0.8.1 (Unordered)** | **474.4** | 17.4x | **-57.0%** | 850.6 | 12.7 |

## Tier 1 ? ClickBench hits_0 (100k x 105) (Arrow RAM: 75.4 MB)
| Format / Engine | Size (KB) | Ratio vs RAM | vs PQ-v2 Tuned | Enc (ms) | Dec (ms) |
|-----------------|----------:|-------------:|---------------:|---------:|---------:|
| Parquet v1 (Snappy) | 10,322.3 | 7.5x | +62.0% | 805.8 | 90.0 |
| Parquet v1 (Zstd-9) | 6,370.7 | 12.1x | -0.0% | 1661.1 | 86.3 |
| Parquet v2 (LZ4) | 9,426.8 | 8.2x | +47.9% | 846.7 | 81.2 |
| Parquet v2 Tuned (Zstd-9) | 6,372.0 | 12.1x | +0.0% | 1635.8 | 90.8 |
| Parquet v2 (Brotli-8) | 6,155.5 | 12.5x | -3.4% | 4652.7 | 123.3 |
| Apache ORC (Zstd) | ERR (Unknown or unsupported Arrow type: ) | - | - | - | - |
| Arrow Feather v2 (Zstd) | 7,731.1 | 10.0x | +21.3% | 582.6 | 13.2 |
| DuckDB Native (ALP/FSST) | ERR ('_duckdb.DuckDBPyConnection' object) | - | - | - | - |
| Lance | 13,429.3 | 5.7x | +110.8% | 52.2 | 35.6 |
| Vortex (BtrBlocks+) | 7,572.6 | 10.2x | +18.8% | 135.8 | 15.4 |
| CSV + Zstd-9 | 7,319.5 | 10.5x | +14.9% | 247.2 | 45.7 |
| **DASR v0.8.1 (Ordered)** | **8,894.0** | 8.7x | **+39.6%** | 1138.5 | 72.0 |
| **DASR v0.8.1 (Unordered)** | **8,894.0** | 8.7x | **+39.6%** | 1616.8 | 63.0 |

## Part 3 ? True Disk Partial I/O (`Column Pruning` & `Zone-Map Pushdown`)
| Dataset & Query | DASR Disk I/O | DASR (ms) | PQ-v2 (ms) | DuckDB (ms) | Lance (ms) |
|-----------------|--------------:|----------:|-----------:|------------:|-----------:|
| NYC Yellow (500k): `SELECT Airport_fee` (1/19 cols) | **8.39% (353 KB)** | **2.37** | 2.17 | N/A | 2.45 |
| NYC Yellow (500k): `SELECT total_amount` (1/19 cols) | **23.98% (1009 KB)** | **3.66** | 2.23 | N/A | 4.10 |
| NYC Yellow (500k): `WHERE pickup BETWEEN 1%` (3/19 cols) | **5.62% (skip 7/8)** | **1.21** | 2.01 | N/A | 5.90 |
| ClickBench (100k x 105): `SELECT 3/105 cols` | **9.63% (856 KB)** | **2.00** | 2.05 | N/A | 1.84 |
| ClickBench (100k x 105): `WHERE EventTime BETWEEN 5%` | **6.24% (skip 0/2)** | **1.71** | 2.18 | N/A | 2.83 |

## Part 4 ? Multi-Threaded Scaling & Determinism (`SHA-256(1T == MT)`)
| Dataset | Threads | Enc (ms) | Enc Speedup | Dec Disk (ms) | Dec Speedup | SHA-256 Prefix |
|---------|--------:|---------:|------------:|--------------:|------------:|----------------|
| NYC Yellow (500k x 19) | 1T | 1026.2 | 1.00x | 39.7 | 1.00x | `922e0383a3a9e8d9` |
| NYC Yellow (500k x 19) | 2T | 567.3 | 1.81x | 26.2 | 1.52x | `922e0383a3a9e8d9` |
| NYC Yellow (500k x 19) | 4T | 387.3 | 2.65x | 19.5 | 2.04x | `922e0383a3a9e8d9` |
| NYC Yellow (500k x 19) | 16T | 309.4 | 3.32x | 15.4 | 2.57x | `922e0383a3a9e8d9` |
| ClickBench (100k x 105) | 1T | 3059.0 | 1.00x | 118.0 | 1.00x | `654323b8e5ef10d9` |
| ClickBench (100k x 105) | 2T | 6052.1 | 0.51x | 263.6 | 0.45x | `654323b8e5ef10d9` |
| ClickBench (100k x 105) | 4T | 4545.5 | 0.67x | 160.5 | 0.74x | `654323b8e5ef10d9` |
| ClickBench (100k x 105) | 16T | 3419.9 | 0.89x | 185.5 | 0.64x | `654323b8e5ef10d9` |

## Tier 2 ? Standard Analytical Suite (7 Datasets) (Size in KB & DASR vs Best Baseline)
| Dataset (100k) | PQ-Snappy | PQ-v2 Zstd9 | ORC Zstd | DuckDB | Lance | Vortex | DASR Ord | DASR Unord | Best vs PQ-v2 | DASR/PQ Dec(ms) |
|----------------|----------:|------------:|---------:|-------:|------:|-------:|---------:|-----------:|--------------:|----------------:|
| S1: Financial Ticks | 1181.8 | 819.6 | 734.2 | - | 1152.0 | 883.4 | **200.7** | **200.7** | **-75.5%** | 9.4/12.7 |
| S2: ERP Orders | 1228.4 | 889.2 | 839.4 | - | 933.7 | 585.5 | **194.8** | **194.8** | **-78.1%** | 11.1/13.0 |
| S3: IoT Telemetry | 904.9 | 562.2 | 255.3 | - | 679.2 | 632.6 | **82.4** | **82.4** | **-85.3%** | 7.0/12.7 |
| S4: Unsorted Events | 952.4 | 735.1 | 641.0 | - | 679.1 | 554.7 | **397.2** | **197.7** | **-73.1%** | 12.9/14.3 |
| S5: Noisy Adversarial | 1609.2 | 1094.7 | 693.0 | - | 2012.6 | 594.8 | **512.8** | **512.8** | **-53.2%** | 7.8/11.2 |
| S6: Mixed Float64+Nulls | 1832.3 | 1473.1 | 1044.9 | - | 1493.1 | 1124.3 | **595.6** | **595.6** | **-59.6%** | 8.2/6.2 |
| S7: High-Card Web Logs | 2235.6 | 1000.9 | 752.2 | - | 3730.4 | 2397.9 | **233.0** | **233.0** | **-76.7%** | 18.7/20.6 |

## Tier 3 ? Hostile Stress Suite (5 Datasets) (Size in KB & DASR vs Best Baseline)
| Dataset (100k) | PQ-Snappy | PQ-v2 Zstd9 | ORC Zstd | DuckDB | Lance | Vortex | DASR Ord | DASR Unord | Best vs PQ-v2 | DASR/PQ Dec(ms) |
|----------------|----------:|------------:|---------:|-------:|------:|-------:|---------:|-----------:|--------------:|----------------:|
| H1: Outliers + Zipf5k + Regime | 523.9 | 430.1 | 349.0 | - | 468.9 | 458.2 | **329.9** | **195.7** | **-54.5%** | 5.2/5.7 |
| H2: JSON + UserAgent + UUIDv4 | 5166.9 | 2972.2 | 3104.4 | - | 5671.1 | 3550.2 | **2304.3** | **2304.3** | **-22.5%** | 40.9/25.9 |
| H3: Wide 40-Col Enterprise | 10644.3 | 7707.6 | 7360.8 | - | 6428.4 | 6526.1 | **4983.4** | **4983.4** | **-35.3%** | 33.7/46.2 |
| H4: Sci Float64 + 20% NULLs | 1571.5 | 1496.6 | 1204.7 | - | 1617.4 | 1406.0 | **1111.0** | **1111.0** | **-25.8%** | 14.8/5.6 |
| H5: Cross-Type FD (Int<->Str) | 573.1 | 563.7 | 858.5 | - | 571.4 | 561.2 | **243.1** | **118.9** | **-78.9%** | 8.0/9.6 |