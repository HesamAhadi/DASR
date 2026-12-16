# DASR-Table v0.9.0 ? Master Cross-Format Benchmark Report
**Environment:** `Windows-11-10.0.26300-SP0` | CPUs: `16` | Python `3.12.10` | PyArrow `26.0.1` | DuckDB `2.0.1` | Lance `15.0.0` | Vortex `0.97.0` | ORC `True`

## Tier 1 ? NYC Yellow Taxi 2024-01 (500k x 19) (Arrow RAM: 67.2 MB)
| Format / Engine | Size (KB) | Ratio vs RAM | vs PQ-v2 Tuned | Enc (ms) | Dec (ms) |
|-----------------|----------:|-------------:|---------------:|---------:|---------:|
| Parquet v1 (Snappy) | 10,274.4 | 6.7x | +26.6% | 224.5 | 13.7 |
| Parquet v1 (Zstd-9) | 8,115.7 | 8.5x | -0.0% | 415.2 | 9.5 |
| Parquet v2 (LZ4) | 10,090.4 | 6.8x | +24.3% | 246.8 | 11.0 |
| Parquet v2 Tuned (Zstd-9) | 8,117.7 | 8.5x | +0.0% | 421.6 | 14.1 |
| Parquet v2 (Brotli-8) | 7,973.1 | 8.6x | -1.8% | 1983.1 | 14.4 |
| Apache ORC (Zstd) | 8,926.5 | 7.7x | +10.0% | 250.7 | 61.5 |
| Arrow Feather v2 (Zstd) | 9,501.4 | 7.2x | +17.0% | 200.3 | 13.5 |
| DuckDB Native (ALP/FSST) | 13,324.0 | 5.2x | +64.1% | 134.8 | 42.4 |
| Lance | 18,316.9 | 3.8x | +125.6% | 42.5 | 29.0 |
| Vortex (BtrBlocks+) | 7,137.3 | 9.6x | -12.1% | 60.2 | 16.3 |
| CSV + Zstd-9 | 8,133.1 | 8.5x | +0.2% | 285.3 | 37.5 |
| **DASR v0.9.0 (Ordered)** | **4,195.9** | 16.4x | **-48.3%** | 380.1 | 19.4 |
| **DASR v0.9.0 (Unordered)** | **3,470.9** | 19.8x | **-57.2%** | 699.3 | 17.0 |

## Tier 1 ? NYC Green Taxi 2024-01 (56.5k x 20) (Arrow RAM: 8.1 MB)
| Format / Engine | Size (KB) | Ratio vs RAM | vs PQ-v2 Tuned | Enc (ms) | Dec (ms) |
|-----------------|----------:|-------------:|---------------:|---------:|---------:|
| Parquet v1 (Snappy) | 1,480.1 | 5.6x | +34.2% | 31.5 | 2.5 |
| Parquet v1 (Zstd-9) | 1,102.9 | 7.5x | -0.0% | 53.2 | 2.8 |
| Parquet v2 (LZ4) | 1,422.6 | 5.8x | +29.0% | 29.6 | 2.5 |
| Parquet v2 Tuned (Zstd-9) | 1,103.2 | 7.5x | +0.0% | 55.1 | 2.5 |
| Parquet v2 (Brotli-8) | 1,052.3 | 7.9x | -4.6% | 245.6 | 4.3 |
| Apache ORC (Zstd) | 1,066.3 | 7.8x | -3.3% | 29.9 | 7.8 |
| Arrow Feather v2 (Zstd) | 1,121.9 | 7.4x | +1.7% | 17.9 | 1.9 |
| DuckDB Native (ALP/FSST) | 1,804.0 | 4.6x | +63.5% | 92.7 | 23.4 |
| Lance | 1,371.8 | 6.0x | +24.3% | 15.3 | 2.5 |
| Vortex (BtrBlocks+) | 851.9 | 9.7x | -22.8% | 17.6 | 2.0 |
| CSV + Zstd-9 | 965.6 | 8.6x | -12.5% | 85.1 | 4.3 |
| **DASR v0.9.0 (Ordered)** | **477.6** | 17.3x | **-56.7%** | 192.0 | 3.1 |
| **DASR v0.9.0 (Unordered)** | **448.8** | 18.4x | **-59.3%** | 341.8 | 3.1 |

## Tier 1 ? ClickBench hits_0 (100k x 105) (Arrow RAM: 75.4 MB)
| Format / Engine | Size (KB) | Ratio vs RAM | vs PQ-v2 Tuned | Enc (ms) | Dec (ms) |
|-----------------|----------:|-------------:|---------------:|---------:|---------:|
| Parquet v1 (Snappy) | 10,322.3 | 7.5x | +62.0% | 259.3 | 17.9 |
| Parquet v1 (Zstd-9) | 6,370.7 | 12.1x | -0.0% | 588.2 | 21.9 |
| Parquet v2 (LZ4) | 9,426.8 | 8.2x | +47.9% | 260.0 | 16.2 |
| Parquet v2 Tuned (Zstd-9) | 6,372.0 | 12.1x | +0.0% | 533.6 | 17.8 |
| Parquet v2 (Brotli-8) | 6,155.5 | 12.5x | -3.4% | 1623.0 | 28.2 |
| Apache ORC (Zstd) | 8,219.1 | 9.4x | +29.0% | 254.3 | 75.0 |
| Arrow Feather v2 (Zstd) | 7,731.1 | 10.0x | +21.3% | 166.7 | 14.0 |
| DuckDB Native (ALP/FSST) | 12,556.0 | 6.1x | +97.0% | 577.8 | 79.4 |
| Lance | 13,429.3 | 5.7x | +110.8% | 49.2 | 33.3 |
| Vortex (BtrBlocks+) | 7,572.6 | 10.2x | +18.8% | 149.6 | 14.2 |
| CSV + Zstd-9 | 7,319.5 | 10.5x | +14.9% | 210.8 | 45.0 |
| **DASR v0.9.0 (Ordered)** | **4,652.5** | 16.6x | **-27.0%** | 1087.7 | 32.4 |
| **DASR v0.9.0 (Unordered)** | **4,652.5** | 16.6x | **-27.0%** | 1557.7 | 31.9 |

## Part 3 ? True Disk Partial I/O (`Column Pruning` & `Zone-Map Pushdown`)
| Dataset & Query | DASR Disk I/O | DASR (ms) | PQ-v2 (ms) | DuckDB (ms) | Lance (ms) |
|-----------------|--------------:|----------:|-----------:|------------:|-----------:|
| NYC Yellow (500k): `SELECT Airport_fee` (1/19 cols) | **8.41% (353 KB)** | **1.94** | 1.66 | 18.59 | 1.57 |
| NYC Yellow (500k): `SELECT total_amount` (1/19 cols) | **24.05% (1009 KB)** | **2.74** | 1.60 | 18.91 | 3.09 |
| NYC Yellow (500k): `WHERE pickup BETWEEN 1%` (3/19 cols) | **5.64% (skip 7/8)** | **1.34** | 2.38 | 18.97 | 5.86 |
| ClickBench (100k x 105): `SELECT 3/105 cols` | **18.42% (856 KB)** | **2.04** | 2.22 | 19.94 | 1.59 |
| ClickBench (100k x 105): `WHERE EventTime BETWEEN 5%` | **3.49% (skip 0/2)** | **1.40** | 2.21 | 18.76 | 2.83 |

## Part 4 ? Multi-Threaded Scaling & Determinism (`SHA-256(1T == MT)`)
| Dataset | Threads | Enc (ms) | Enc Speedup | Dec Disk (ms) | Dec Speedup | SHA-256 Prefix |
|---------|--------:|---------:|------------:|--------------:|------------:|----------------|
| NYC Yellow (500k x 19) | 1T | 1392.5 | 1.00x | 41.3 | 1.00x | `0419d51a6dcefc95` |
| NYC Yellow (500k x 19) | 2T | 793.2 | 1.76x | 26.1 | 1.58x | `0419d51a6dcefc95` |
| NYC Yellow (500k x 19) | 4T | 475.5 | 2.93x | 16.5 | 2.50x | `0419d51a6dcefc95` |
| NYC Yellow (500k x 19) | 16T | 320.8 | 4.34x | 16.3 | 2.54x | `0419d51a6dcefc95` |
| ClickBench (100k x 105) | 1T | 3466.8 | 1.00x | 73.2 | 1.00x | `0cae2056110b670f` |
| ClickBench (100k x 105) | 2T | 2373.9 | 1.46x | 55.6 | 1.32x | `0cae2056110b670f` |
| ClickBench (100k x 105) | 4T | 1468.1 | 2.36x | 39.7 | 1.84x | `0cae2056110b670f` |
| ClickBench (100k x 105) | 16T | 1060.3 | 3.27x | 32.8 | 2.23x | `0cae2056110b670f` |

## Tier 2 ? Standard Analytical Suite (7 Datasets) (Size in KB & DASR vs Best Baseline)
| Dataset (100k) | PQ-Snappy | PQ-v2 Zstd9 | ORC Zstd | DuckDB | Lance | Vortex | DASR Ord | DASR Unord | Best vs PQ-v2 | DASR/PQ Dec(ms) |
|----------------|----------:|------------:|---------:|-------:|------:|-------:|---------:|-----------:|--------------:|----------------:|
| S1: Financial Ticks | 1181.8 | 819.6 | 734.2 | 1292.0 | 1152.0 | 883.4 | **200.7** | **200.7** | **-75.5%** | 2.0/3.2 |
| S2: ERP Orders | 1228.4 | 889.2 | 839.4 | 1292.0 | 933.7 | 585.5 | **194.8** | **194.8** | **-78.1%** | 1.9/3.0 |
| S3: IoT Telemetry | 904.9 | 562.2 | 255.3 | 524.0 | 679.2 | 632.6 | **82.4** | **82.4** | **-85.3%** | 1.9/4.7 |
| S4: Unsorted Events | 952.4 | 735.1 | 641.0 | 1036.0 | 679.1 | 554.7 | **397.2** | **197.7** | **-73.1%** | 2.4/4.0 |
| S5: Noisy Adversarial | 1609.2 | 1094.7 | 693.0 | 1036.0 | 2012.6 | 594.8 | **512.8** | **512.8** | **-53.2%** | 2.0/2.6 |
| S6: Mixed Float64+Nulls | 1832.3 | 1473.1 | 1044.9 | 1292.0 | 1493.1 | 1124.3 | **595.6** | **595.6** | **-59.6%** | 2.6/2.7 |
| S7: High-Card Web Logs | 2235.6 | 1000.9 | 752.2 | 3084.0 | 3730.4 | 2397.9 | **233.0** | **233.0** | **-76.7%** | 4.8/4.4 |

## Tier 3 ? Hostile Stress Suite (5 Datasets) (Size in KB & DASR vs Best Baseline)
| Dataset (100k) | PQ-Snappy | PQ-v2 Zstd9 | ORC Zstd | DuckDB | Lance | Vortex | DASR Ord | DASR Unord | Best vs PQ-v2 | DASR/PQ Dec(ms) |
|----------------|----------:|------------:|---------:|-------:|------:|-------:|---------:|-----------:|--------------:|----------------:|
| H1: Outliers + Zipf5k + Regime | 523.9 | 430.1 | 349.0 | 1036.0 | 468.9 | 458.2 | **324.3** | **195.7** | **-54.5%** | 1.4/1.4 |
| H2: JSON + UserAgent + UUIDv4 | 5166.9 | 2972.2 | 3104.4 | 3852.0 | 5671.1 | 3550.2 | **2047.6** | **2047.6** | **-31.1%** | 9.3/7.2 |
| H3: Wide 40-Col Enterprise | 10644.3 | 7707.6 | 7360.8 | 6668.0 | 6428.4 | 6526.1 | **4983.4** | **4983.4** | **-35.3%** | 7.2/9.8 |
| H4: Sci Float64 + 20% NULLs | 1571.5 | 1496.6 | 1204.7 | 1804.0 | 1617.4 | 1406.0 | **1111.0** | **1111.0** | **-25.8%** | 4.5/1.9 |
| H5: Cross-Type FD (Int<->Str) | 573.1 | 563.7 | 858.5 | 1292.0 | 571.4 | 561.2 | **243.1** | **118.9** | **-78.9%** | 2.0/2.2 |