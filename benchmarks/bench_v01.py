import gzip, pathlib, random, subprocess, sys, time

ROOT = pathlib.Path(r"D:\dasr-table")
CLI = ROOT / r"target\release\dasr-cli.exe"
DATA = ROOT / "benchmarks" / "data"
DATA.mkdir(parents=True, exist_ok=True)

has_pyarrow = False
try:
    import pyarrow.csv as pacsv
    import pyarrow.parquet as pq
    has_pyarrow = True
except Exception:
    pass


def gen_datasets(n=100_000):
    rng = random.Random(42)

    # 1. Financial Orderbook / Tick (CrossLinear: ask = bid + spread, mid, GCD price ticks, FD ticker->exchange)
    p1 = DATA / "fin_ticks_100k.csv"
    syms = [("AAPL", "NASDAQ"), ("MSFT", "NASDAQ"), ("NVDA", "NASDAQ"), ("JPM", "NYSE"), ("XOM", "NYSE"), ("GS", "NYSE")]
    with p1.open("w", encoding="utf-8", newline="\n") as f:
        f.write("ts_us,ticker,exchange,bid_cents,ask_cents,spread_cents,qty,notional\n")
        ts = 1_700_000_000_000
        bid = 15000
        for i in range(n):
            ts += rng.randint(50, 250)
            sym, ex = syms[i % len(syms)]
            bid += rng.choice([-25, 0, 0, 25])
            spread = rng.choice([25, 25, 50, 75])
            ask = bid + spread
            qty = rng.randint(1, 50) * 10
            notional = bid * qty
            f.write(f"{ts},{sym},{ex},{bid},{ask},{spread},{qty},{notional}\n")

    # 2. ERP / E-Commerce Orders (CrossMul: subtotal = qty * unit_price, total = subtotal + tax, FD region->currency with 0.5% exceptions)
    p2 = DATA / "erp_orders_100k.csv"
    regs = [("DE", "EUR"), ("FR", "EUR"), ("US", "USD"), ("UK", "GBP"), ("JP", "JPY")]
    with p2.open("w", encoding="utf-8", newline="\n") as f:
        f.write("order_id,region,currency,qty,unit_price,subtotal,total\n")
        for i in range(n):
            reg, cur = regs[rng.randrange(len(regs))]
            if rng.random() < 0.005:
                cur = "USD"  # 0.5% real-world FD exception!
            qty = rng.randint(1, 25)
            up = rng.randint(10, 400) * 50
            sub = qty * up
            disc = -100 if rng.random() < 0.02 else 0
            tot = sub + disc
            f.write(f"{100000 + i},{reg},{cur},{qty},{up},{sub},{tot}\n")

    # 3. IoT Telemetry (Affine timestamp, GCD sensor, correlated temp2 = 2*temp1 + noise)
    p3 = DATA / "iot_telemetry_100k.csv"
    devs = [("DEV_A", "v2.1"), ("DEV_B", "v2.1"), ("DEV_C", "v3.0"), ("DEV_D", "v3.0")]
    with p3.open("w", encoding="utf-8", newline="\n") as f:
        f.write("ts_ms,device,firmware,temp_a,temp_b,voltage_mv\n")
        t1 = 2200
        for i in range(n):
            ts = 1_700_000_000 + i * 1000 + rng.choice([-2, 0, 0, 0, 2])
            dev, fw = devs[i % len(devs)]
            t1 = max(1500, min(3500, t1 + rng.choice([-1, 0, 0, 1])))
            t2 = 2 * t1 + 300 + rng.choice([-2, -1, 0, 1, 2])
            volt = 3300 + rng.choice([-5, 0, 0, 5])
            f.write(f"{ts},{dev},{fw},{t1},{t2},{volt}\n")

    return [("Financial Ticks (100k)", p1), ("ERP Orders (100k)", p2), ("IoT Telemetry (100k)", p3)]


def run_bench():
    datasets = gen_datasets(100_000)
    lines = ["=== DASR-Table v0.1 Benchmark (100,000 Rows per Dataset) ==="]
    lines.append(f"pyarrow (Parquet+Zstd) available: {has_pyarrow}\n")
    hdr = "| Dataset | Raw CSV | Gzip-9 | Parquet+Zstd | DASR (Ordered) | DASR (Unordered) | Enc(Ord) | Dec(Ord) |"
    sep = "|---------|---------|--------|--------------|----------------|------------------|----------|----------|"
    lines.extend([hdr, sep])
    print(hdr)

    for name, csv_path in datasets:
        raw_kb = csv_path.stat().st_size / 1024.0
        gz_path = csv_path.with_suffix(".csv.gz")
        with csv_path.open("rb") as fi, gzip.open(gz_path, "wb", compresslevel=9) as fo:
            fo.write(fi.read())
        gz_kb = gz_path.stat().st_size / 1024.0

        pq_str = "N/A"
        if has_pyarrow:
            pq_path = csv_path.with_suffix(".parquet")
            tab = pacsv.read_csv(csv_path)
            pq.write_table(tab, pq_path, compression="zstd", compression_level=9)
            pq_str = f"{pq_path.stat().st_size / 1024.0:.1f} KB"

        ord_out = csv_path.with_suffix(".ord.dsr")
        unord_out = csv_path.with_suffix(".unord.dsr")
        dec_out = csv_path.with_suffix(".dec.csv")

        r1 = subprocess.run([str(CLI), "encode", str(csv_path), str(ord_out)], capture_output=True, text=True, check=True)
        r2 = subprocess.run([str(CLI), "encode", str(csv_path), str(unord_out), "--unordered"], capture_output=True, text=True, check=True)
        r3 = subprocess.run([str(CLI), "decode", str(ord_out), str(dec_out)], capture_output=True, text=True, check=True)

        # Bit-exact verification on ordered decode
        assert csv_path.read_text(encoding="utf-8") == dec_out.read_text(encoding="utf-8"), f"MISMATCH on {name}!"

        enc_ms = [p.split("=")[1] for p in r1.stdout.strip().split("|") if p.startswith("ms=")][0]
        dec_ms = [p.split("=")[1] for p in r3.stdout.strip().split("|") if p.startswith("ms=")][0]
        ord_kb = ord_out.stat().st_size / 1024.0
        unord_kb = unord_out.stat().st_size / 1024.0

        row = f"| {name} | {raw_kb:.1f} KB | {gz_kb:.1f} KB | {pq_str} | **{ord_kb:.1f} KB** | **{unord_kb:.1f} KB** | {enc_ms} ms | {dec_ms} ms |"
        print(row)
        lines.append(row)

        insp = subprocess.run([str(CLI), "inspect", str(ord_out)], capture_output=True, text=True, check=True)
        lines.append("```text\n" + insp.stdout.strip() + "\n```")

    rep = "\n".join(lines)
    (ROOT / "benchmarks" / "v01_report.md").write_text(rep, encoding="utf-8")
    subprocess.run(["powershell", "-NoProfile", "-Command", "Set-Clipboard"], input=rep, text=True)
    print("\n[DONE] Report saved to D:\dasr-table\benchmarks\v01_report.md & copied to clipboard!")


if __name__ == "__main__":
    run_bench()
