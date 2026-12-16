=== DASR-Table v0.2 (DSRT v2) vs Apache Parquet (Zstd-9 & Brotli) ===
| Dataset (100k rows) | Raw CSV | Parquet Zstd-9 | Parquet Brotli | DASR v0.2 (Ord) | DASR v0.2 (Unord) | Best vs PQ-Zstd | Enc/Dec(Ord) |
|---------------------|---------|----------------|----------------|-----------------|-------------------|-----------------|--------------|
| Financial Ticks (100k) | 4986.6 KB | 826.3 KB | 785.1 KB | **200.3 KB** | **200.3 KB** | **-75.8%** | 128.49/13.16 ms |

DSRT v1 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=205124
  col=ts_us            chart=Delta+MDL                bytes=63084    detail=delta1
  col=ticker           chart=Dict+MDL                 bytes=34       detail=dict=6
  col=exchange         chart=Dict+MDL                 bytes=18       detail=dict=2
  col=bid_cents        chart=Delta+MDL                bytes=12327    detail=delta1
  col=ask_cents        chart=CrossLin2(aA+bB+r)       bytes=6        detail=1*bid_cents + 1*spread_cents
  col=spread_cents     chart=IntStream(MDL)           bytes=12304    detail=stream
  col=qty              chart=IntStream(MDL)           bytes=46340    detail=stream
  col=notional         chart=CrossMul(A*B+r)          bytes=4        detail=bid_cents*qty

| ERP Orders (100k) | 3420.4 KB | 868.5 KB | 844.4 KB | **367.0 KB** | **367.0 KB** | **-57.7%** | 115.23/12.66 ms |

DSRT v1 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=375769
  col=order_id         chart=Delta+MDL                bytes=5        detail=delta1
  col=region           chart=Dict+MDL                 bytes=19054    detail=dict=5
  col=currency         chart=CrossFD(Key->Val)        bytes=505      detail=region->FD(exc=283)
  col=qty              chart=IntStream(MDL)           bytes=38123    detail=stream
  col=unit_price       chart=IntStream(MDL)           bytes=73736    detail=stream
  col=subtotal         chart=CrossMul(A*B+r)          bytes=4        detail=qty*unit_price
  col=total            chart=IntStream(MDL)           bytes=114696   detail=stream

| IoT Telemetry (100k) | 3613.3 KB | 575.1 KB | 547.0 KB | **82.1 KB** | **82.1 KB** | **-85.7%** | 80.34/11.15 ms |

DSRT v1 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=84065
  col=ts_ms            chart=Affine+MDL               bytes=11281    detail=slope=1000
  col=device           chart=Dict+MDL                 bytes=30       detail=dict=4
  col=firmware         chart=Dict+MDL                 bytes=16       detail=dict=2
  col=temp_a           chart=Delta+MDL                bytes=12306    detail=delta1
  col=temp_b           chart=CrossLin(aA+r)           bytes=19047    detail=2*temp_a
  col=voltage_mv       chart=IntStream(MDL)           bytes=12303    detail=stream

| Unsorted Events (100k) | 3205.4 KB | 740.6 KB | 736.4 KB | **415.5 KB** | **216.0 KB** | **-70.8%** | 108.63/17.12 ms |

DSRT v1 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=425425
  col=ts_sec           chart=IntStream(MDL)           bytes=180231   detail=stream
  col=country          chart=Dict+MDL                 bytes=19054    detail=dict=5
  col=tz               chart=CrossFD(Key->Val)        bytes=28       detail=continent->FD(exc=0)
  col=continent        chart=Dict+MDL                 bytes=12494    detail=dict=3
  col=status           chart=IntStream(MDL)           bytes=2535     detail=stream
  col=bytes_tx         chart=CrossLin(aA+r)           bytes=12314    detail=64*latency_ms
  col=latency_ms       chart=IntStream(MDL)           bytes=51974    detail=stream

| Noisy Adversarial (100k) | 2505.1 KB | 1023.9 KB | 1007.6 KB | **512.7 KB** | **512.7 KB** | **-49.9%** | 37.57/8.00 ms |

DSRT v1 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=525021
  col=row_id           chart=Delta+MDL                bytes=3        detail=delta1
  col=rand_u16         chart=IntStream(MDL)           bytes=131075   detail=stream
  col=noisy_a          chart=CrossLin(aA+r)           bytes=65297    detail=1*noisy_b
  col=noisy_b          chart=IntStream(MDL)           bytes=114692   detail=stream
  col=cat              chart=Dict+MDL                 bytes=32825    detail=dict=16
