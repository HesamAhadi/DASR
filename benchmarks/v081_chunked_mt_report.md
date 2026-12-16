# DASR-Table v0.8.1 (Chunked Zero-Copy Arrow + Parallel Pass 2) ? NYC Taxi & Wide H3 Benchmark

## NYC Yellow Taxi 2024-01 (500k, Native Schema) (`SHA256(1T==MT)=922e0383a3a9e8d9`, `schema.equals()==True`, `table.equals()==True`)
| Format | Size (KB) | vs PQ-v2 | Enc (ms) | Full Dec Disk (ms) | Full Dec Mem (ms) |
|--------|----------:|---------:|---------:|-------------------:|------------------:|
| Parquet v2 Tuned (Dict+BSS+Zstd-9) | 8,117.7 | +0.0% | 430.9 | 10.1 | - |
| **DASR v0.8.1 (Ordered, Chunked)** | **4,208.9** | **-48.2%** | **326.7** | **21.0** | **21.1** |
| **DASR v0.8.1 (Unordered)** | **3,471.2** | **-57.2%** | **533.9** | - | - |

| Disk `File::seek` Query (500k Yellow, Chunked) | Bytes Read / File Size | Disk I/O % | DASR Disk ms | PQ-v2 Disk ms |
|------------------------------------------------|-----------------------:|-----------:|-------------:|--------------:|
| SELECT `Airport_fee` (All 8 Groups) | 361,528 / 4,309,872 B | **8.39%** | **1.87 ms** | 1.72 ms |
| SELECT `total_amount` (All 8 Groups) | 1,033,518 / 4,309,872 B | **23.98%** | **4.89 ms** | 2.06 ms |
| SELECT `total_amount` (Group 7 Only) | 77,811 / 4,309,872 B | **1.81%** | **0.53 ms** | 0.59 ms |
| `WHERE tpep_pickup_datetime BETWEEN ...` (Skipped 7/8 RGs, 5,004 rows) | 242,275 / 4,309,872 B | **5.62%** | **1.31 ms** | 2.16 ms |

## NYC Green Taxi 2024-01 (Full, Native Schema) (`SHA256(1T==MT)=749fa899cabb129d`, `schema.equals()==True`, `table.equals()==True`)
| Format | Size (KB) | vs PQ-v2 | Enc (ms) | Full Dec Disk (ms) | Full Dec Mem (ms) |
|--------|----------:|---------:|---------:|-------------------:|------------------:|
| Parquet v2 Tuned (Dict+BSS+Zstd-9) | 1,103.2 | +0.0% | 56.2 | 3.1 | - |
| **DASR v0.8.1 (Ordered, Chunked)** | **512.9** | **-53.5%** | **134.5** | **3.4** | **3.1** |
| **DASR v0.8.1 (Unordered)** | **474.4** | **-57.0%** | **252.4** | - | - |

## Wide 40-Col Enterprise H3 (100k ? 40)
- **Size:** DASR v0.8.1 **`4,980.5 KB`** vs PQ Zstd-9 `7,310.0 KB` (**-31.9%**) | Enc/Dec: **`109.7 / 7.8 ms`** vs PQ `294.8 / 10.6 ms`