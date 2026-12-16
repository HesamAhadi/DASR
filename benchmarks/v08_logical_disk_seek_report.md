# DASR-Table v0.8.0 (DSRT v8) ? Arrow LogicalTypes + True File::seek Disk I/O Benchmark

## 1. Full Arrow Logical Schema Fidelity (17 Types + NULLs)
- Verified **`schema.equals() == True`** and **`table.equals() == True`** across all 17 types ? `39.4 KB`.

## 2. Raw Native-Schema NYC TLC Taxi + True `File::seek` Partial Disk I/O

### NYC Yellow Taxi 2024-01 (500k, Native Schema) (`schema.equals() == True`, `table.equals() == True`)
- **Size:** DASR v0.8 **`4,208.9 KB`** vs PQ-v2 Tuned `8,117.7 KB` (**-48.2%**) | Enc/Dec: **`293.8/40.4 ms`** vs PQ `419.5/17.7 ms`

| Disk `File::seek` Query on 500k Yellow Taxi | Bytes Read / File Size | Disk I/O % | DASR Disk ms | PQ-v2 Disk ms | Exact |
|--------------------------------------------|-----------------------:|-----------:|-------------:|--------------:|:-----:|
| SELECT `Airport_fee` (All 8 Groups) | 361,528 / 4,309,872 B | **8.39%** | **4.76 ms** | 2.05 ms | OK |
| SELECT `total_amount` (All 8 Groups) | 1,033,518 / 4,309,872 B | **23.98%** | **6.40 ms** | 2.17 ms | OK |
| SELECT `total_amount` (Group 7 Only) | 77,811 / 4,309,872 B | **1.81%** | **1.26 ms** | 0.93 ms | OK |
| `WHERE tpep_pickup_datetime BETWEEN ...` (Skipped 7/8 RGs, 5,004 rows) | 242,275 / 4,309,872 B | **5.62%** | **2.51 ms** | 4.67 ms | OK |

### NYC Green Taxi 2024-01 (Full, Native Schema) (`schema.equals() == True`, `table.equals() == True`)
- **Size:** DASR v0.8 **`512.9 KB`** vs PQ-v2 Tuned `1,103.2 KB` (**-53.5%**) | Enc/Dec: **`348.8/7.5 ms`** vs PQ `54.1/18.1 ms`