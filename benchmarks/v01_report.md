=== DASR-Table v0.1 Benchmark (100,000 Rows per Dataset) ===
pyarrow (Parquet+Zstd) available: False

| Dataset | Raw CSV | Gzip-9 | Parquet+Zstd | DASR (Ordered) | DASR (Unordered) | Enc(Ord) | Dec(Ord) |
|---------|---------|--------|--------------|----------------|------------------|----------|----------|
| Financial Ticks (100k) | 4986.6 KB | 960.1 KB | N/A | **378.8 KB** | **574.1 KB** | 48.63 ms | 13.55 ms |
```text
DSRT v1 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=387871
  col=ts_us            chart=DeltaBitpack             bytes=65543    detail=delta1
  col=ticker           chart=DictBitpack              bytes=24604    detail=dict=6
  col=exchange         chart=CrossLookup(FD+Sparse)   bytes=48       detail=ticker->FD(exc=0)
  col=bid_cents        chart=DeltaBitpack             bytes=49157    detail=delta1
  col=ask_cents        chart=CrossLinear(C=aA+b+r)    bytes=49156    detail=1*bid_cents
  col=spread_cents     chart=GcdScale                 bytes=16388    detail=gcd=25
  col=qty              chart=GcdScale                 bytes=49157    detail=gcd=10
  col=notional         chart=CrossMul(C=A*B+r)        bytes=4        detail=bid_cents*qty
```
| ERP Orders (100k) | 3420.4 KB | 941.6 KB | N/A | **293.9 KB** | **464.1 KB** | 44.94 ms | 11.63 ms |
```text
DSRT v1 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=300986
  col=order_id         chart=DeltaBitpack             bytes=5        detail=delta1
  col=region           chart=DictBitpack              bytes=24593    detail=dict=5
  col=currency         chart=CrossLookup(FD+Sparse)   bytes=505      detail=region->FD(exc=283)
  col=qty              chart=RawBitpack               bytes=40962    detail=raw
  col=unit_price       chart=GcdScale                 bytes=73735    detail=gcd=50
  col=subtotal         chart=CrossMul(C=A*B+r)        bytes=4        detail=qty*unit_price
  col=total            chart=CrossMul(C=A*B+r)        bytes=57349    detail=qty*unit_price
```
| IoT Telemetry (100k) | 3613.3 KB | 517.1 KB | N/A | **146.8 KB** | **472.1 KB** | 35.16 ms | 11.48 ms |
```text
DSRT v1 | rows=100000 | groups=2 | order_agnostic=false | total_bytes=150305
  col=ts_ms            chart=AffineResidual           bytes=24585    detail=slope=1000
  col=device           chart=DictBitpack              bytes=16410    detail=dict=4
  col=firmware         chart=CrossLookup(FD+Sparse)   bytes=42       detail=device->FD(exc=0)
  col=temp_a           chart=DeltaBitpack             bytes=16388    detail=delta1
  col=temp_b           chart=CrossLinear(C=aA+b+r)    bytes=24581    detail=2*temp_a
  col=voltage_mv       chart=GcdScale                 bytes=16389    detail=gcd=5
```