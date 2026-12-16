=== DASR-Table v0.6.0 (DSRT v6) ? Hostile Stress Suite (BEFORE vs AFTER Fixes) ===
| Hostile Dataset (100k rows) | PQ Zstd-9 | DASR v0.6 (Ord) | DASR v0.6 (Unord) | Best vs PQ | DLL Enc/Dec | PQ Enc/Dec |
|-----------------------------|-----------|-----------------|-------------------|------------|-------------|------------|
| H1: Outliers + Zipf5k + Regime | 427.4 KB | **329.8 KB** (-22.8%) | **189.2 KB** | **-55.7%** | 16.7/4.5 ms | 30.4/81.0 ms |

DSRT v6 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=337753
  col=outlier_col      chart=IntStream(MDL)       bytes=54800    detail=stream
  col=zipf_5k          chart=IntStream(MDL)       bytes=97933    detail=stream
  col=regime_shift     chart=IntStream(MDL)       bytes=86209    detail=stream

| H2: JSON + UserAgent + UUIDv4 | 2876.2 KB | **2301.0 KB** (-20.0%) | **2301.0 KB** | **-20.0%** | 158.5/31.8 ms | 156.8/22.5 ms |

DSRT v6 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=2356253
  col=json_payload     chart=StrSplitToken        bytes=236711   detail=delim=':',k=4,affix=10+1,exc=0
  col=user_agent       chart=StrLZ+rANS           bytes=270187   detail=lz77+4way-rans
  col=uuid_v4          chart=StrSplitToken        bytes=1036061  detail=delim='-',k=5,affix=0+0,exc=0

| H3: Wide 40-Col Enterprise | 7310.0 KB | **4887.7 KB** (-33.1%) | **4887.7 KB** | **-33.1%** | 668.6/56.9 ms | 290.4/21.8 ms |
| H4: Sci Float64 + 20% NULLs | 1509.1 KB | **1111.0 KB** (-26.4%) | **1111.0 KB** | **-26.4%** | 20.6/8.0 ms | 27.0/13.4 ms |

DSRT v6 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=1137636
  col=sci_sin_null20   chart=FloatSci(Pred2)      bytes=373972   detail=f64-pred2
  col=sci_cos_null20   chart=FloatSci(Pred2)      bytes=377099   detail=f64-pred2

| H5: Cross-Type FD (Int<->Str) | 558.5 KB | **243.0 KB** (-56.5%) | **66.0 KB** | **-88.2%** | 105.4/7.1 ms | 18.5/10.0 ms |

DSRT v6 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=248850
  col=user_id          chart=IntStream(MDL)       bytes=81923    detail=stream
  col=country          chart=CrossFD(I->S)        bytes=1657     detail=user_id->FD(I->S,exc=0)
  col=product_id       chart=IntStream(MDL)       bytes=73731    detail=stream
  col=unit_price       chart=CrossFD(I->I)        bytes=1573     detail=product_id->FD(I->I,exc=0)
  col=ticker           chart=CrossFD(I->S)        bytes=1609     detail=product_id->FD(I->S,exc=0)
  col=tick_size        chart=CrossFD(S->I)        bytes=695      detail=ticker->FD(S->I,exc=0)


=== Standard 7-Dataset Suite (v0.6.0 vs Parquet Zstd-9) ===
| Standard Dataset (100k rows) | PQ Zstd-9 | DASR v0.6 (Ord) | DASR v0.6 (Unord) | Best vs PQ | DLL Enc/Dec | PQ Enc/Dec |
|------------------------------|-----------|-----------------|-------------------|------------|-------------|------------|
| Financial Ticks (100k) | 826.3 KB | **200.6 KB** (-75.7%) | **200.6 KB** | **-75.7%** | 82.4/7.2 ms | 51.1/16.3 ms |
| ERP Orders (100k) | 868.5 KB | **198.0 KB** (-77.2%) | **198.0 KB** | **-77.2%** | 80.5/6.5 ms | 42.1/20.5 ms |
| IoT Telemetry (100k) | 575.1 KB | **82.3 KB** (-85.7%) | **82.3 KB** | **-85.7%** | 37.6/4.9 ms | 41.6/11.0 ms |
| Unsorted Events (100k) | 740.6 KB | **393.3 KB** (-46.9%) | **197.7 KB** | **-73.3%** | 77.9/7.6 ms | 45.2/12.6 ms |
| Noisy Adversarial (100k) | 1023.9 KB | **508.9 KB** (-50.3%) | **508.9 KB** | **-50.3%** | 38.4/5.4 ms | 50.9/11.3 ms |
| Mixed Float64 + Nulls (100k) | 1487.2 KB | **595.5 KB** (-60.0%) | **595.5 KB** | **-60.0%** | 58.5/7.6 ms | 46.3/21.2 ms |
| High-Card Web Logs (100k) | 831.7 KB | **233.0 KB** (-72.0%) | **233.0 KB** | **-72.0%** | 94.2/12.8 ms | 107.8/15.8 ms |