# Real-World Public Benchmark: DASR-Table v0.6.0 vs Parquet v1 / Parquet v2 Tuned / ORC (Zstd)


## NYC TLC Yellow Taxi (2024-01, First 500k Rows) ? 500,000 rows ? 19 cols (Real NYC TLC Data)
| Format / Codec | Size (KB) | vs PQ-v1 | vs Best PQ-v2 | Enc (ms) | Dec (ms) | Exact |
|----------------|----------:|---------:|--------------:|---------:|---------:|:-----:|
| Parquet v1 (Zstd-9, Default) | 8,117.0 | +0.0% | -0.0% | 428.4 | 22.1 | OK |
| Parquet v2 Tuned (Dict+BSS+Zstd-9) | 8,119.0 | +0.0% | +0.0% | 427.5 | 23.1 | OK |
| Parquet v2 Explicit (DELTA+BSS+Zstd-9) | 13,679.9 | +68.5% | +68.5% | 821.9 | 29.7 | OK |
| Parquet v2 (BSS+Brotli-8) | 7,974.9 | -1.8% | -1.8% | 1962.0 | 30.2 | OK |
| Apache ORC (Zstd) | 10,604.6 | +30.6% | +30.6% | 267.6 | 81.0 | OK |
| **DASR-Table v0.6.0 (Ordered)** | 5,421.8 | -33.2% | -33.2% | 2159.4 | 82.3 | OK |
| **DASR-Table v0.6.0 (Unordered)** | 4,585.9 | -43.5% | -43.5% | 5008.1 | 77.1 | OK |

### Column-by-Column Autopsy (Row Group 0 = 65,536 rows): Best PQ-v2 vs DASR v0.6 (Ord)
| Column | Type | PQ-v2 Bytes | DASR Bytes | Delta | DASR Chart | Detail |
|--------|------|------------:|-----------:|------:|------------|--------|
| `VendorID` | int64 | 7,996 | 1,261 | -84.2% | CrossFD(I->I) | `extra->FD(I->I,exc=1187)` |
| `tpep_pickup_datetime` | int64 | 286,585 | 245,778 | -14.2% | IntStream(MDL) | `stream` |
| `tpep_dropoff_datetime` | int64 | 290,645 | 139,277 | -52.1% | CrossLin(aA+r) | `1*tpep_pickup_datetime` |
| `passenger_count` | int64 | 16,059 | 12,631 | -21.3% | IntStream(MDL) | `stream` |
| `trip_distance` | double | 97,122 | 84,843 | -12.6% | IntStream(MDL) | `f64(1e-2):stream` |
| `RatecodeID` | int64 | 7,481 | 2,323 | -68.9% | CrossFD(I->I) | `fare_amount->FD(I->I,exc=336)` |
| `store_and_fwd_flag` | string | 772 | 263 | -65.9% | Dict+MDL | `dict=2` |
| `PULocationID` | int64 | 47,031 | 46,658 | -0.8% | IntStream(MDL) | `stream` |
| `DOLocationID` | int64 | 52,713 | 52,208 | -1.0% | IntStream(MDL) | `stream` |
| `payment_type` | int64 | 10,254 | 7,166 | -30.1% | CrossFD(I->I) | `tip_amount->FD(I->I,exc=5282)` |
| `fare_amount` | double | 68,417 | 88,288 | +29.0% | CrossLin(aA+r) | `f64(1e-2):4*trip_distance` |
| `extra` | double | 17,674 | 15,645 | -11.5% | Delta+MDL | `f64(1e-2):delta1` |
| `mta_tax` | double | 4,324 | 1,417 | -67.2% | CrossFD(I->I) | `f64(1e-1):improvement_surcharge->FD(I->I,exc=1418)` |
| `tip_amount` | double | 75,830 | 85,142 | +12.3% | CrossMul(A*B+r) | `f64(1e-2):extra*improvement_surcharge` |
| `tolls_amount` | double | 9,662 | 5,261 | -45.5% | CrossFD(I->I) | `f64(1e-2):VendorID->FD(I->I,exc=6278)` |
| `improvement_surcharge` | double | 2,533 | 1,040 | -58.9% | IntStream(MDL) | `f64(1e-0):stream` |
| `total_amount` | double | 110,896 | 56,096 | -49.4% | CrossLin2(aA+bB+r) | `f64(1e-2):1*fare_amount + 1*tip_amount` |
| `congestion_surcharge` | double | 7,457 | 3,829 | -48.7% | CrossFD(I->I) | `f64(1e-2):mta_tax->FD(I->I,exc=5524)` |
| `Airport_fee` | double | 6,129 | 867 | -85.9% | CrossFD(I->I) | `f64(1e-2):PULocationID->FD(I->I,exc=443)` |

**Zone-Map Pushdown (`SELECT tpep_pickup_datetime,fare_amount,total_amount WHERE tpep_pickup_datetime BETWEEN ...`):** DASR skipped `7/8` groups, matched `5,004` rows in **`6.59 ms`** vs Best PQ-v2 `3.48 ms` (Bit-Exact match!)


## NYC TLC Green Taxi (2024-01, Full Month) ? 56,551 rows ? 20 cols (Real NYC TLC Data)
| Format / Codec | Size (KB) | vs PQ-v1 | vs Best PQ-v2 | Enc (ms) | Dec (ms) | Exact |
|----------------|----------:|---------:|--------------:|---------:|---------:|:-----:|
| Parquet v1 (Zstd-9, Default) | 1,103.1 | +0.0% | -0.0% | 59.7 | 16.8 | OK |
| Parquet v2 Tuned (Dict+BSS+Zstd-9) | 1,103.4 | +0.0% | +0.0% | 54.8 | 12.1 | OK |
| Parquet v2 Explicit (DELTA+BSS+Zstd-9) | 1,547.5 | +40.3% | +40.3% | 85.5 | 10.7 | OK |
| Parquet v2 (BSS+Brotli-8) | 1,052.5 | -4.6% | -4.6% | 249.2 | 14.3 | OK |
| Apache ORC (Zstd) | 1,325.2 | +20.1% | +20.1% | 39.2 | 16.8 | OK |
| **DASR-Table v0.6.0 (Ordered)** | 641.9 | -41.8% | -41.8% | 1732.4 | 11.8 | OK |
| **DASR-Table v0.6.0 (Unordered)** | 587.3 | -46.8% | -46.8% | 4725.5 | 12.4 | OK |

### Column-by-Column Autopsy (Row Group 0 = 56,551 rows): Best PQ-v2 vs DASR v0.6 (Ord)
| Column | Type | PQ-v2 Bytes | DASR Bytes | Delta | DASR Chart | Detail |
|--------|------|------------:|-----------:|------:|------------|--------|
| `VendorID` | int64 | 6,097 | 3,958 | -35.1% | IntStream(MDL) | `stream` |
| `lpep_pickup_datetime` | int64 | 336,605 | 155,532 | -53.8% | IntStream(MDL) | `stream` |
| `lpep_dropoff_datetime` | int64 | 338,896 | 155,532 | -54.1% | IntStream(MDL) | `stream` |
| `store_and_fwd_flag` | string | 578 | 333 | -42.4% | Dict+MDL | `dict=3` |
| `RatecodeID` | int64 | 3,633 | 505 | -86.1% | CrossLin(aA+r) | `4*trip_type` |
| `PULocationID` | int64 | 36,023 | 33,508 | -7.0% | IntStream(MDL) | `stream` |
| `DOLocationID` | int64 | 46,920 | 46,166 | -1.6% | IntStream(MDL) | `stream` |
| `passenger_count` | int64 | 9,440 | 6,317 | -33.1% | IntStream(MDL) | `stream` |
| `trip_distance` | double | 80,982 | 68,730 | -15.1% | IntStream(MDL) | `f64(1e-2):stream` |
| `fare_amount` | double | 62,675 | 80,472 | +28.4% | CrossMul(A*B+r) | `f64(1e-2):trip_distance*VendorID` |
| `extra` | double | 8,766 | 7,776 | -11.3% | Delta+MDL | `f64(1e-2):delta1` |
| `mta_tax` | double | 9,296 | 2,725 | -70.7% | CrossFD(I->I) | `f64(1e-2):VendorID->FD(I->I,exc=5523)` |
| `tip_amount` | double | 63,311 | 55,386 | -12.5% | CrossMul(A*B+r) | `f64(1e-2):congestion_surcharge*trip_type` |
| `tolls_amount` | double | 3,357 | 1,486 | -55.7% | IntStream(MDL) | `f64(1e-2):stream` |
| `ehail_fee` | double | 140 | 7 | -95.0% | IntStream(MDL) | `f64(1e-0):stream` |
| `improvement_surcharge` | double | 2,055 | 824 | -59.9% | CrossFD(I->I) | `f64(1e-1):mta_tax->FD(I->I,exc=644)` |
| `total_amount` | double | 95,681 | 21,632 | -77.4% | CrossLin2(aA+bB+r) | `f64(1e-2):1*fare_amount + 1*tip_amount` |
| `payment_type` | int64 | 10,170 | 7,042 | -30.8% | CrossFD(I->I) | `tip_amount->FD(I->I,exc=6565)` |
| `trip_type` | int64 | 2,811 | 2,531 | -10.0% | Delta+MDL | `delta1` |
| `congestion_surcharge` | double | 7,796 | 6,100 | -21.8% | IntStream(MDL) | `f64(1e-2):stream` |