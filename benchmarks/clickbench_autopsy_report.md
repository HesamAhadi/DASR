# ClickBench 105-Col Autopsy + Fixed DuckDB 2.0.1 & Apache ORC on Tier 1

## Part A ? Tier 1 Real Corpora: Fixed `DuckDB 2.0.1` & `Apache ORC (Zstd)`
| Dataset | DuckDB Size (KB) | DuckDB Enc/Dec (ms) | ORC Size (KB) | ORC Enc/Dec (ms) |
|---------|-----------------:|--------------------:|--------------:|-----------------:|
| NYC Yellow Taxi (500k x 19) | **13,324.0** | 138.1 / 41.9 | **8,926.5** | 267.0 / 61.1 |
| NYC Green Taxi (56.5k x 20) | **1,804.0** | 93.6 / 27.0 | **1,066.3** | 36.6 / 9.0 |
| ClickBench hits_0 (100k x 105) | **12,556.0** | 610.4 / 95.8 | **8,219.1** | 253.7 / 75.8 |

## Part B ? ClickBench RG0 (65,536 rows ? 105 cols) Breakdown by Column Type
| Kind | #Cols | PQ-v2 Zstd-9 (KB) | DASR v0.8.1 (KB) | Gap (KB) | Share of Total Gap |
|------|------:|------------------:|-----------------:|---------:|-------------------:|
| String | 28 | 1,840.0 | 3,365.7 | **+1,525.7** | +85.9% |
| Int | 77 | 2,342.9 | 2,594.1 | **+251.2** | +14.1% |
| Float | 0 | 0.0 | 0.0 | **+0.0** | +0.0% |
| **TOTAL (RG0)** | **105** | **4,182.9** | **5,959.8** | **+1,776.9** | **100.0%** |

## Part C ? Top 25 ClickBench Columns by Largest Gap (`DASR v0.8.1 - PQ-v2 Zstd-9`, RG0)
| # | Column | Type | Card | AvgLen | PQ-v2 B | Vortex B | DASR B | Gap (KB) | Delta | DASR Chart | Detail |
|--:|--------|------|-----:|-------:|--------:|---------:|-------:|---------:|------:|------------|--------|
| 1 | `Title` | string | 9,991 | 223.1 | 925,997 | 995,744 | 1,779,669 | **+833.7** | +92.2% | StrLZ+rANS | `lz77+4way-rans` |
| 2 | `UserID` | int64 | 4,761 | - | 60,105 | 59,904 | 448,766 | **+379.6** | +646.6% | IntStream(MDL) | `stream` |
| 3 | `RefererHash` | int64 | 12,673 | - | 190,086 | 218,956 | 524,300 | **+326.4** | +175.8% | IntStream(MDL) | `stream` |
| 4 | `URLHash` | int64 | 13,912 | - | 208,870 | 228,864 | 524,300 | **+308.0** | +151.0% | IntStream(MDL) | `stream` |
| 5 | `Referer` | string | 11,992 | 81.8 | 479,106 | 681,072 | 787,252 | **+300.9** | +64.3% | StrLZ+rANS | `lz77+4way-rans` |
| 6 | `URL` | string | 12,856 | 75.9 | 360,268 | 538,412 | 661,578 | **+294.2** | +83.6% | StrLZ+rANS | `lz77+4way-rans` |
| 7 | `SearchPhrase` | string | 2,508 | 6.9 | 61,977 | 95,752 | 122,914 | **+59.5** | +98.3% | StrPrefix+rANS | `prefix+rans` |
| 8 | `OriginalURL` | string | 953 | 4.2 | 28,676 | 61,580 | 80,250 | **+50.4** | +179.9% | StrPrefix+rANS | `prefix+rans` |
| 9 | `IsArtifical` | int16 | 2 | - | 6,535 | 10,424 | 8,195 | **+1.6** | +25.4% | IntStream(MDL) | `stream` |
| 10 | `IsRefresh` | int16 | 2 | - | 7,252 | 10,424 | 8,195 | **+0.9** | +13.0% | IntStream(MDL) | `stream` |
| 11 | `ResolutionHeight` | int16 | 209 | - | 8,806 | 18,796 | 8,942 | **+0.1** | +1.5% | Delta+MDL | `delta1` |
| 12 | `ResolutionWidth` | int16 | 166 | - | 9,052 | 18,464 | 8,866 | **-0.2** | -2.1% | Delta+MDL | `delta1` |
| 13 | `Params` | string | 1 | 0.0 | 203 | 1,772 | 4 | **-0.2** | -98.0% | Dict+MDL | `dict=1` |
| 14 | `SocialNetwork` | string | 1 | 0.0 | 203 | 1,780 | 4 | **-0.2** | -98.0% | Dict+MDL | `dict=1` |
| 15 | `SocialAction` | string | 1 | 0.0 | 203 | 1,780 | 4 | **-0.2** | -98.0% | Dict+MDL | `dict=1` |
| 16 | `ParamOrderID` | string | 1 | 0.0 | 203 | 1,780 | 4 | **-0.2** | -98.0% | Dict+MDL | `dict=1` |
| 17 | `FromTag` | string | 1 | 0.0 | 203 | 1,772 | 4 | **-0.2** | -98.0% | Dict+MDL | `dict=1` |
| 18 | `SocialSourcePage` | string | 2 | 0.0 | 226 | 3,468 | 23 | **-0.2** | -89.8% | Dict+MDL | `dict=2` |
| 19 | `ParamCurrency` | string | 1 | 3.0 | 230 | 1,788 | 7 | **-0.2** | -97.0% | Dict+MDL | `dict=1` |
| 20 | `EventDate` | uint16 | 1 | - | 235 | 1,776 | 4 | **-0.2** | -98.3% | IntStream(MDL) | `stream` |
| 21 | `HitColor` | string | 3 | 1.0 | 462 | 3,680 | 222 | **-0.2** | -51.9% | Dict+MDL | `dict=3` |
| 22 | `SilverlightVersion4` | int16 | 2 | - | 292 | 2,740 | 16 | **-0.3** | -94.5% | Delta+MDL | `delta1` |
| 23 | `SocialSourceNetworkID` | int16 | 3 | - | 315 | 3,120 | 35 | **-0.3** | -88.9% | Delta+MDL | `delta1` |
| 24 | `GoodEvent` | int16 | 1 | - | 283 | 1,776 | 2 | **-0.3** | -99.3% | IntStream(MDL) | `stream` |
| 25 | `CounterClass` | int16 | 1 | - | 283 | 1,780 | 2 | **-0.3** | -99.3% | IntStream(MDL) | `stream` |

> **Concentration:** Top 25 gap columns account for **`2,552.2 KB`** out of `1,776.9 KB` net RG0 gap (143.6%).

## Part D ? Top 10 ClickBench Columns Where DASR Beats PQ-v2 Most (RG0)
| Column | Type | PQ-v2 B | DASR B | Saved (KB) | Delta | DASR Chart | Detail |
|--------|------|--------:|-------:|-----------:|------:|------------|--------|
| `WatchID` | int64 | 647,819 | 507,916 | -136.6 | -21.6% | IntStream(MDL) | `stream` |
| `EventTime` | int64 | 167,978 | 53,313 | -112.0 | -68.3% | Delta+MDL | `delta1` |
| `LocalEventTime` | int64 | 167,795 | 53,398 | -111.7 | -68.2% | Delta+MDL | `delta1` |
| `ClientEventTime` | int64 | 164,771 | 52,419 | -109.7 | -68.2% | Delta+MDL | `delta1` |
| `HID` | int32 | 240,333 | 134,815 | -103.0 | -43.9% | Delta+MDL | `delta1` |
| `ClientIP` | int32 | 42,151 | 23,682 | -18.0 | -43.8% | Delta+MDL | `delta1` |
| `RemoteIP` | int32 | 42,217 | 23,758 | -18.0 | -43.7% | Delta+MDL | `delta1` |
| `FUniqID` | int64 | 53,928 | 40,621 | -13.0 | -24.7% | Delta+MDL | `delta1` |
| `ResponseStartTiming` | int32 | 50,454 | 37,284 | -12.9 | -26.1% | IntStream(MDL) | `stream` |
| `WindowClientHeight` | int16 | 22,904 | 11,038 | -11.6 | -51.8% | Delta+MDL | `delta1` |