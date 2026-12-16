# DASR-Table v0.7.0 (DSRT v7) ? Real NYC Taxi + Wide H3 + Cross-FD Benchmark

## NYC Yellow Taxi 2024-01 (500k) (500,000 ? 19)
| Format | Size (KB) | vs PQ-v2 | Enc (ms) | Dec (ms) |
|--------|----------:|---------:|---------:|---------:|
| Parquet v2 Tuned (Dict+BSS+Zstd-9) | 8,119.0 | +0.0% | 429.5 | 22.4 |
| **DASR v0.7.0 (Ordered)** | **4,197.3** | **-48.3%** | **1586.5** | **77.2** |
| **DASR v0.7.0 (Unordered)** | **3,574.7** | **-56.0%** | **2802.9** | **69.9** |

| Column (Yellow RG0) | PQ-v2 B | DASR v0.7 B | Delta | Chart | Detail |
|---------------------|--------:|------------:|------:|-------|--------|
| `VendorID` | 7,996 | 6,183 | -22.7% | IntStream(MDL) | `stream` |
| `tpep_pickup_datetime` | 286,585 | 104,245 | -63.6% | Delta+MDL | `delta1` |
| `tpep_dropoff_datetime` | 290,645 | 93,729 | -67.8% | CrossLin(aA+r) | `1*tpep_pickup_datetime` |
| `passenger_count` | 16,059 | 12,631 | -21.3% | IntStream(MDL) | `stream` |
| `trip_distance` | 97,122 | 84,843 | -12.6% | IntStream(MDL) | `f64(1e-2):stream` |
| `RatecodeID` | 7,481 | 2,326 | -68.9% | CrossFD(I->I) | `fare_amount->FD(I->I,exc=336)` |
| `store_and_fwd_flag` | 772 | 263 | -65.9% | Dict+MDL | `dict=2` |
| `PULocationID` | 47,031 | 46,658 | -0.8% | IntStream(MDL) | `stream` |
| `DOLocationID` | 52,713 | 52,208 | -1.0% | IntStream(MDL) | `stream` |
| `payment_type` | 10,254 | 7,823 | -23.7% | IntStream(MDL) | `stream` |
| `fare_amount` | 68,417 | 52,147 | -23.8% | IntStream(MDL) | `f64(1e-2):stream` |
| `extra` | 17,674 | 15,647 | -11.5% | Delta+MDL | `f64(1e-2):delta1` |
| `mta_tax` | 4,324 | 2,129 | -50.8% | CrossFD(I->I) | `f64(1e-1):fare_amount->FD(I->I,exc=260)` |
| `tip_amount` | 75,830 | 64,624 | -14.8% | IntStream(MDL) | `f64(1e-2):stream` |
| `tolls_amount` | 9,662 | 5,393 | -44.2% | IntStream(MDL) | `f64(1e-2):stream` |
| `improvement_surcharge` | 2,533 | 154 | -93.9% | CrossFD(I->I) | `f64(1e-0):mta_tax->FD(I->I,exc=78)` |
| `total_amount` | 110,896 | 21,993 | -80.2% | CrossLin2(aA+bB+r) | `f64(1e-2):1*fare_amount + 1*tip_amount` |
| `congestion_surcharge` | 7,457 | 4,607 | -38.2% | IntStream(MDL) | `f64(1e-2):stream` |
| `Airport_fee` | 6,129 | 872 | -85.8% | CrossFD(I->I) | `f64(1e-2):PULocationID->FD(I->I,exc=443)` |

**Zone-Map Pushdown:** Skipped `7/8`, `5,004` rows in **`4.93 ms`** vs PQ-v2 `3.12 ms`

## NYC Green Taxi 2024-01 (Full) (56,551 ? 20)
| Format | Size (KB) | vs PQ-v2 | Enc (ms) | Dec (ms) |
|--------|----------:|---------:|---------:|---------:|
| Parquet v2 Tuned (Dict+BSS+Zstd-9) | 1,103.4 | +0.0% | 56.1 | 13.4 |
| **DASR v0.7.0 (Ordered)** | **512.3** | **-53.6%** | **1414.2** | **13.5** |
| **DASR v0.7.0 (Unordered)** | **474.3** | **-57.0%** | **2154.6** | **13.4** |

## Regression & Speed Check: Wide H3 (40-Col) & Cross-Type H5
| Dataset (100k) | PQ Zstd-9 | DASR v0.7 (Ord) | vs PQ | DLL Enc/Dec | PQ Enc/Dec |
|----------------|----------:|----------------:|------:|------------:|-----------:|
| H3: Wide 40-Col | 7,310.0 KB | **4,980.1 KB** | **-31.9%** | **237.9 / 50.8 ms** | 296.4 / 22.3 ms |
| H5: Cross-Type FD | 558.5 KB | **243.0 KB** | **-56.5%** | **29.5 / 7.3 ms** | 21.8 / 15.9 ms |