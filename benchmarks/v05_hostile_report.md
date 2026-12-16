=== Part A: DASR-Table v0.5.0 (DSRT v5) Standard Suite vs Parquet Zstd-9 ===
| Dataset (100k rows) | PQ Zstd-9 | DASR v0.5 (Ord) | DASR v0.5 (Unord) | Best vs PQ | DLL Enc/Dec | PQ Enc/Dec |
|---------------------|-----------|-----------------|-------------------|------------|-------------|------------|
| Financial Ticks (100k) | 826.3 KB | **200.6 KB** | **200.6 KB** | **-75.7%** | 91.0/10.6 ms | 64.6/343.9 ms |
| ERP Orders (100k) | 868.5 KB | **198.0 KB** | **198.0 KB** | **-77.2%** | 76.3/7.3 ms | 42.3/12.7 ms |
| IoT Telemetry (100k) | 575.1 KB | **82.3 KB** | **82.3 KB** | **-85.7%** | 35.3/5.8 ms | 41.1/14.1 ms |
| Unsorted Events (100k) | 740.6 KB | **397.1 KB** | **197.7 KB** | **-73.3%** | 77.0/8.4 ms | 46.2/10.3 ms |
| Noisy Adversarial (100k) | 1023.9 KB | **512.7 KB** | **512.7 KB** | **-49.9%** | 31.1/6.7 ms | 52.6/12.3 ms |
| Mixed Float64 + Nulls (100k) | 1487.2 KB | **595.5 KB** | **595.5 KB** | **-60.0%** | 54.1/9.2 ms | 46.4/18.9 ms |
| High-Card Web Logs (100k) | 831.7 KB | **233.0 KB** | **233.0 KB** | **-72.0%** | 73.6/14.6 ms | 106.6/16.7 ms |

DSRT v5 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=238583
  col=iso_ts           chart=StrSplitToken        bytes=96289    detail=delim='.',k=2,affix=11+1,exc=0
  col=trace_id         chart=StrSplitToken        bytes=24       detail=delim='*',k=1,affix=12+0,exc=0
  col=url              chart=StrSplitToken        bytes=89       detail=delim='/',k=2,affix=23+7,exc=0
  col=status           chart=IntStream(MDL)       bytes=2519     detail=stream
  col=latency_ms       chart=IntStream(MDL)       bytes=56928    detail=stream


### 500k Scale Test (8 Row Groups) ? v0.5 vs Parquet Zstd-9
- **Size:** DASR v0.5 **`1084.0 KB`** vs PQ `3999.7 KB` (**-72.9%**)
- **Determinism:** `SHA256(1T)==SHA256(MT)=507d990495713cfa`
- **Encode (500k):** `1T=675.9 ms` -> **`MT=183.9 ms`** vs PQ `234.9 ms`
- **Decode (500k):** `1T=44.3 ms` -> **`MT=31.6 ms`** vs PQ `14.0 ms`
- **Zone-Map Pushdown:** Skipped `7/8`, `1314` rows in **`2.75 ms`** vs PQ `7.25 ms`

=== Part B: Hostile Real-World Stress Suite (Exposing Weaknesses vs Parquet Zstd-9) ===
| Hostile Dataset (100k rows) | PQ Zstd-9 | DASR v0.5 (Ord) | DASR v0.5 (Unord) | Best vs PQ | DLL Enc/Dec | PQ Enc/Dec |
|-----------------------------|-----------|-----------------|-------------------|------------|-------------|------------|
| H1: Outliers + Zipf5k + Regime | 427.4 KB | **448.1 KB** | **261.6 KB** | **-38.8%** | 16.6/3.8 ms | 24.4/12.8 ms |

DSRT v5 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=458890
  col=outlier_col      chart=IntStream(MDL)       bytes=54800    detail=stream
  col=zipf_5k          chart=IntStream(MDL)       bytes=106499   detail=stream
  col=regime_shift     chart=IntStream(MDL)       bytes=139269   detail=stream

| H2: JSON + UserAgent + UUIDv4 | 2876.2 KB | **5353.1 KB** | **5353.1 KB** | **+86.1%** | 111.2/42.4 ms | 158.7/20.3 ms |

DSRT v5 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=5481557
  col=json_payload     chart=StrSplitToken        bytes=237712   detail=delim=':',k=4,affix=10+1,exc=0
  col=user_agent       chart=StrPrefix+rANS       bytes=2318538  detail=prefix+rans
  col=uuid_v4          chart=StrSplitToken        bytes=1036061  detail=delim='-',k=5,affix=0+0,exc=0

| H3: Wide 40-Col Enterprise | 7310.0 KB | **4983.0 KB** | **4983.0 KB** | **-31.8%** | 696.9/49.1 ms | 292.2/21.6 ms |

DSRT v5 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=5102551
  col=c00_base         chart=Affine+MDL           bytes=19055    detail=affine
  col=c01_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c02_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c03_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c04_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c05_lin          chart=CrossLin(aA+r)       bytes=28391    detail=2*c00_base
  col=c06_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c07_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c08_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c09_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c10_lin          chart=CrossLin(aA+r)       bytes=28391    detail=2*c00_base
  col=c11_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c12_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c13_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c14_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c15_lin          chart=CrossLin(aA+r)       bytes=28389    detail=2*c00_base
  col=c16_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c17_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c18_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c19_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c20_lin          chart=CrossLin(aA+r)       bytes=28391    detail=2*c00_base
  col=c21_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c22_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c23_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c24_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c25_lin          chart=CrossLin(aA+r)       bytes=28391    detail=2*c00_base
  col=c26_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c27_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c28_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c29_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=c30_lin          chart=CrossLin(aA+r)       bytes=28391    detail=2*c00_base
  col=c31_rnd          chart=IntStream(MDL)       bytes=114691   detail=stream
  col=s00_cat          chart=StrSplitToken        bytes=35499    detail=delim='*',k=1,affix=6+0,exc=0
  col=s01_cat          chart=StrSplitToken        bytes=35499    detail=delim='*',k=1,affix=6+0,exc=0
  col=s02_cat          chart=StrSplitToken        bytes=35499    detail=delim='*',k=1,affix=6+0,exc=0
  col=s03_cat          chart=StrSplitToken        bytes=35499    detail=delim='*',k=1,affix=6+0,exc=0
  col=s04_cat          chart=StrSplitToken        bytes=35499    detail=delim='*',k=1,affix=6+0,exc=0
  col=s05_cat          chart=StrSplitToken        bytes=35499    detail=delim='*',k=1,affix=6+0,exc=0
  col=s06_cat          chart=StrSplitToken        bytes=35499    detail=delim='*',k=1,affix=6+0,exc=0
  col=s07_cat          chart=StrSplitToken        bytes=35499    detail=delim='*',k=1,affix=6+0,exc=0

| H4: Sci Float64 + 20% NULLs | 1509.1 KB | **1258.0 KB** | **1258.0 KB** | **-16.6%** | 21.6/8.1 ms | 27.9/10.7 ms |

DSRT v5 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=1288234
  col=sci_sin_null20   chart=FloatSci(Pred2)      bytes=408551   detail=raw-planes
  col=sci_cos_null20   chart=FloatSci(Pred2)      bytes=428003   detail=sort-d1

| H5: Cross-Type FD (Int<->Str) | 558.5 KB | **590.6 KB** | **142.0 KB** | **-74.6%** | 54.7/5.7 ms | 19.8/13.8 ms |

DSRT v5 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=604813
  col=user_id          chart=IntStream(MDL)       bytes=81923    detail=stream
  col=country          chart=Dict+MDL             bytes=24603    detail=dict=8
  col=product_id       chart=IntStream(MDL)       bytes=73731    detail=stream
  col=unit_price       chart=CrossLin(aA+r)       bytes=106505   detail=1*product_id
  col=ticker           chart=StrSplitToken        bytes=54650    detail=delim='*',k=1,affix=3+0,exc=0
  col=tick_size        chart=IntStream(MDL)       bytes=54636    detail=stream
