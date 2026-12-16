=== DASR-Table v0.3 (DSRT v3) vs Apache Parquet (Zstd-9 & Brotli) ===
| Dataset (100k rows) | Raw CSV | Parquet Zstd-9 | Parquet Brotli | DASR v0.3 (Ord) | DASR v0.3 (Unord) | Best vs PQ-Zstd | Enc/Dec(Ord) |
|---------------------|---------|----------------|----------------|-----------------|-------------------|-----------------|--------------|
| Financial Ticks (100k) | 4986.6 KB | 826.3 KB | 785.1 KB | **200.3 KB** | **200.3 KB** | **-75.8%** | 124.38/14.02 ms |

DSRT v3 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=205156
  col=ts_us            chart=Delta+MDL            bytes=63084    detail=delta1
  col=ticker           chart=Dict+MDL             bytes=34       detail=dict=6
  col=exchange         chart=Dict+MDL             bytes=18       detail=dict=2
  col=bid_cents        chart=Delta+MDL            bytes=12327    detail=delta1
  col=ask_cents        chart=CrossLin2(aA+bB+r)   bytes=4        detail=1*bid_cents + 1*spread_cents
  col=spread_cents     chart=IntStream(MDL)       bytes=12304    detail=stream
  col=qty              chart=IntStream(MDL)       bytes=46340    detail=stream
  col=notional         chart=CrossMul(A*B+r)      bytes=2        detail=bid_cents*qty

| ERP Orders (100k) | 3420.4 KB | 868.5 KB | 844.4 KB | **197.8 KB** | **197.8 KB** | **-77.2%** | 111.12/13.34 ms |

DSRT v3 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=202563
  col=order_id         chart=Delta+MDL            bytes=5        detail=delta1
  col=region           chart=Dict+MDL             bytes=19054    detail=dict=5
  col=currency         chart=CrossFD(Key->Val)    bytes=504      detail=region->FD(exc=283)
  col=qty              chart=IntStream(MDL)       bytes=38123    detail=stream
  col=unit_price       chart=IntStream(MDL)       bytes=73736    detail=stream
  col=subtotal         chart=CrossMul(A*B+r)      bytes=2        detail=qty*unit_price
  col=total            chart=CrossLin(aA+r)       bytes=1184     detail=1*subtotal

| IoT Telemetry (100k) | 3613.3 KB | 575.1 KB | 547.0 KB | **82.1 KB** | **82.1 KB** | **-85.7%** | 81.11/12.11 ms |

DSRT v3 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=84089
  col=ts_ms            chart=Affine+MDL           bytes=11281    detail=slope=1000
  col=device           chart=Dict+MDL             bytes=30       detail=dict=4
  col=firmware         chart=Dict+MDL             bytes=16       detail=dict=2
  col=temp_a           chart=Delta+MDL            bytes=12306    detail=delta1
  col=temp_b           chart=CrossLin(aA+r)       bytes=19046    detail=2*temp_a
  col=voltage_mv       chart=IntStream(MDL)       bytes=12303    detail=stream

| Unsorted Events (100k) | 3205.4 KB | 740.6 KB | 736.4 KB | **396.9 KB** | **197.5 KB** | **-73.3%** | 112.89/18.18 ms |

DSRT v3 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=406441
  col=ts_sec           chart=IntStream(MDL)       bytes=180231   detail=stream
  col=country          chart=Dict+MDL             bytes=19054    detail=dict=5
  col=tz               chart=CrossFD(Key->Val)    bytes=27       detail=continent->FD(exc=0)
  col=continent        chart=CrossFD(Key->Val)    bytes=32       detail=country->FD(exc=0)
  col=status           chart=IntStream(MDL)       bytes=2535     detail=stream
  col=bytes_tx         chart=CrossLin(aA+r)       bytes=12313    detail=64*latency_ms
  col=latency_ms       chart=IntStream(MDL)       bytes=51974    detail=stream

| Noisy Adversarial (100k) | 2505.1 KB | 1023.9 KB | 1007.6 KB | **512.7 KB** | **512.7 KB** | **-49.9%** | 36.53/8.87 ms |

DSRT v3 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=525041
  col=row_id           chart=Delta+MDL            bytes=3        detail=delta1
  col=rand_u16         chart=IntStream(MDL)       bytes=131075   detail=stream
  col=noisy_a          chart=CrossLin(aA+r)       bytes=65296    detail=1*noisy_b
  col=noisy_b          chart=IntStream(MDL)       bytes=114692   detail=stream
  col=cat              chart=Dict+MDL             bytes=32825    detail=dict=16

| Mixed Float64 + Nulls (100k) | 5048.6 KB | 1487.2 KB | 1284.4 KB | **663.5 KB** | **663.5 KB** | **-55.4%** | 95.92/14.21 ms |

DSRT v3 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=679436
  col=ts_ms            chart=Affine+MDL           bytes=12319    detail=slope=100
  col=symbol           chart=Dict+MDL             bytes=26       detail=dict=4
  col=bid_px           chart=Delta+MDL            bytes=12297    detail=f64(1e-2):delta1
  col=spread_px        chart=IntStream(MDL)       bytes=12326    detail=f64(1e-2):stream
  col=ask_px           chart=CrossLin2(aA+bB+r)   bytes=4        detail=f64(1e-2):1*bid_px + 1*spread_px
  col=sci_wave         chart=FloatXorPlane        bytes=403685   detail=xor-planes
  col=opt_note         chart=Delta+MDL            bytes=2790     detail=f64(1e-2):delta1

## Column Pruning & O(1) Row-Group Seek Latency (100k rows)
- ERP Orders (SELECT total): **DASR `QUERY|rows=100000|cols=1|ms=4.112`** vs Parquet Zstd-9 `49.94 ms`
- Mixed Float64 (SELECT ask_px): **DASR `QUERY|rows=100000|cols=1|ms=5.594`** vs Parquet Zstd-9 `10.74 ms`
- Mixed Float64 (SELECT ask_px, Group 1): **DASR `QUERY|rows=34464|cols=1|ms=1.910`** vs Parquet Zstd-9 `1.28 ms`