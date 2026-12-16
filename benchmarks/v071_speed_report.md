# DASR-Table v0.7.1 (Speed Patch) ? Real NYC Taxi + Wide H3 + Cross-FD Benchmark

## NYC Yellow Taxi 2024-01 (500k) (500,000 ? 19)
| Format | Size (KB) | vs PQ-v2 | Enc (ms) | Dec (ms) |
|--------|----------:|---------:|---------:|---------:|
| Parquet v2 Tuned (Dict+BSS+Zstd-9) | 8,119.0 | +0.0% | 428.7 | 22.2 |
| **DASR v0.7.1 (Ordered)** | **4,208.2** | **-48.2%** | **317.8** | **37.3** |
| **DASR v0.7.1 (Unordered)** | **3,470.5** | **-57.3%** | **790.3** | **34.0** |

**Zone-Map Pushdown:** Skipped `7/8`, `5,004` rows in **`2.04 ms`** vs PQ-v2 `3.35 ms`

## NYC Green Taxi 2024-01 (Full) (56,551 ? 20)
| Format | Size (KB) | vs PQ-v2 | Enc (ms) | Dec (ms) |
|--------|----------:|---------:|---------:|---------:|
| Parquet v2 Tuned (Dict+BSS+Zstd-9) | 1,103.4 | +0.0% | 58.0 | 12.2 |
| **DASR v0.7.1 (Ordered)** | **512.8** | **-53.5%** | **353.4** | **4.2** |
| **DASR v0.7.1 (Unordered)** | **474.3** | **-57.0%** | **668.1** | **5.2** |

## Regression & Speed Check: Wide H3 (40-Col) & Cross-Type H5
| Dataset (100k) | PQ Zstd-9 | DASR v0.7.1 (Ord) | vs PQ | DLL Enc/Dec | PQ Enc/Dec |
|----------------|----------:|------------------:|------:|------------:|-----------:|
| H3: Wide 40-Col | 7,310.0 KB | **4,980.1 KB** | **-31.9%** | **142.9 / 17.3 ms** | 289.1 / 26.6 ms |
| H5: Cross-Type FD | 558.5 KB | **243.0 KB** | **-56.5%** | **21.9 / 6.1 ms** | 23.1 / 18.4 ms |