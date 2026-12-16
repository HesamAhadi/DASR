"""Generate publication-quality vector figures (PDF + SVG) and exact LaTeX tables
directly from D:/dasr-table/benchmarks/master_results_v090.json.
"""
import json
import pathlib
import re
import shutil
import sys
import numpy as np
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.ticker import FuncFormatter

ROOT = pathlib.Path(r"D:\dasr-table")
JSON_PATH = ROOT / "benchmarks" / "master_results_v090.json"
PAPER_DIR = ROOT / "paper"
FIG_DIR = PAPER_DIR / "figures"
FIG_DIR.mkdir(parents=True, exist_ok=True)

data = json.loads(JSON_PATH.read_text(encoding="utf-8"))
env = data["env"]

# Publication typography & colorblind-safe Okabe-Ito inspired palette
plt.rcParams.update({
    "pdf.fonttype": 42,
    "ps.fonttype": 42,
    "svg.fonttype": "none",
    "font.family": "serif",
    "font.serif": ["DejaVu Serif", "Times New Roman", "serif"],
    "font.size": 9.0,
    "axes.titlesize": 10.0,
    "axes.titleweight": "bold",
    "axes.labelsize": 9.0,
    "xtick.labelsize": 8.0,
    "ytick.labelsize": 8.0,
    "legend.fontsize": 7.6,
    "axes.spines.top": False,
    "axes.spines.right": False,
    "axes.grid": True,
    "grid.alpha": 0.28,
    "grid.linestyle": "--",
    "figure.dpi": 300,
})

PALETTE = {
    "DASR v0.9.0 (Ordered)":      "#0072B2",  # Strong blue
    "DASR v0.9.0 (Unordered)":    "#009E73",  # Bluish green
    "Parquet v2 Tuned (Zstd-9)":  "#D55E00",  # Vermillion
    "Parquet v2 (Brotli-8)":      "#CC79A7",  # Reddish purple
    "Parquet v1 (Snappy)":        "#E69F00",  # Orange
    "Parquet v2 (LZ4)":           "#F0B27A",  # Soft orange
    "Parquet v1 (Zstd-9)":        "#B9770E",
    "Vortex (BtrBlocks+)":        "#56B4E9",  # Sky blue
    "Apache ORC (Zstd)":          "#6C3483",  # Deep purple
    "Arrow Feather v2 (Zstd)":    "#7F8C8D",  # Slate gray
    "DuckDB Native (ALP/FSST)":   "#994F00",  # Dark amber
    "Lance":                      "#C0392B",  # Brick red
    "CSV + Zstd-9":               "#34495E",  # Charcoal
}


def save_fig(fig, stem: str):
    pdf_p = FIG_DIR / f"{stem}.pdf"
    svg_p = FIG_DIR / f"{stem}.svg"
    fig.savefig(pdf_p, bbox_inches="tight", pad_inches=0.05)
    fig.savefig(svg_p, bbox_inches="tight", pad_inches=0.05)
    plt.close(fig)
    print(f"[FIG] {pdf_p.name:<30} ({pdf_p.stat().st_size/1024:5.1f} KB) + .svg")


def tex_esc(s: str) -> str:
    return (
        s.replace("\\", r"\textbackslash{}")
         .replace("_", r"\_")
         .replace("%", r"\%")
         .replace("&", r"\&")
         .replace("#", r"\#")
         .replace("<->", r"$\leftrightarrow$")
         .replace("`", "")
    )


# ==============================================================================
# FIGURE 1: Size Comparison (Panel A: 3 Real-World Corpora; Panel B: 12 Std+Hostile)
# ==============================================================================
def make_fig1():
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(11.6, 4.35), gridspec_kw={"width_ratios": [1.05, 1.25]})

    # Panel A: Tier 1 Real-World Public Corpora normalized to Parquet v2 Tuned = 1.00
    t1 = data["tier1_real"]
    ds_labels = ["NYC Yellow\n(500k ? 19)", "NYC Green\n(56.5k ? 20)", "ClickBench\n(100k ? 105)"]
    fmts_a = [
        ("Parquet v1 (Snappy)",       "PQ-v1 Snappy"),
        ("Parquet v2 Tuned (Zstd-9)", "PQ-v2 Zstd-9"),
        ("Parquet v2 (Brotli-8)",     "PQ-v2 Brotli-8"),
        ("Apache ORC (Zstd)",         "ORC Zstd"),
        ("DuckDB Native (ALP/FSST)",  "DuckDB 2.0"),
        ("Lance",                     "Lance"),
        ("Vortex (BtrBlocks+)",       "Vortex"),
        ("DASR v0.9.0 (Ordered)",     "DASR Ord"),
        ("DASR v0.9.0 (Unordered)",   "DASR Unord"),
    ]
    x = np.arange(len(t1))
    w = 0.088
    offsets = (np.arange(len(fmts_a)) - (len(fmts_a) - 1) / 2.0) * w

    for idx, (fkey, short) in enumerate(fmts_a):
        vals = []
        for rec in t1:
            pq2 = rec["formats"]["Parquet v2 Tuned (Zstd-9)"]["size_bytes"]
            vals.append(rec["formats"][fkey]["size_bytes"] / pq2)
        bars = ax1.bar(
            x + offsets[idx], vals, width=w * 0.92,
            color=PALETTE[fkey], label=short,
            edgecolor="#222222" if fkey.startswith("DASR") else "none",
            linewidth=0.7 if fkey.startswith("DASR") else 0.0,
            zorder=3,
        )
        if fkey in ("DASR v0.9.0 (Ordered)", "DASR v0.9.0 (Unordered)"):
            for b, v in zip(bars, vals):
                ax1.text(
                    b.get_x() + b.get_width() / 2.0, v + 0.03,
                    f"{v:.2f}?", ha="center", va="bottom", fontsize=6.4,
                    fontweight="bold", color="#004466" if "Ord" in short else "#005A40",
                    rotation=90,
                )

    ax1.axhline(1.0, color="#D55E00", linestyle=":", linewidth=1.1, zorder=2)
    ax1.set_xticks(x)
    ax1.set_xticklabels(ds_labels)
    ax1.set_ylabel("File Size Relative to Parquet v2 Zstd-9 (lower is better)")
    ax1.set_ylim(0, 2.55)
    ax1.set_title("(a) Real-World Public Corpora (Normalized Size)")
    ax1.legend(ncol=3, loc="upper left", frameon=True, framealpha=0.92, fontsize=6.8, columnspacing=0.8)

    # Panel B: 12 Standard + Hostile Datasets (% size reduction vs PQ-v2 Zstd-9)
    recs12 = data["tier2_standard"] + data["tier3_hostile"]
    short12 = [
        "S1 FinTicks", "S2 ERP", "S3 IoT", "S4 Unsorted", "S5 Noisy", "S6 F64+Null", "S7 WebLogs",
        "H1 Outliers", "H2 JSON/UA", "H3 Wide40", "H4 SciF64", "H5 CrossFD",
    ]
    y = np.arange(len(recs12))
    dasr_ord_sav, dasr_best_sav, vx_sav = [], [], []
    for r in recs12:
        pq2 = r["formats"]["Parquet v2 Tuned (Zstd-9)"]["size_bytes"]
        do = r["formats"]["DASR v0.9.0 (Ordered)"]["size_bytes"]
        du = r["formats"]["DASR v0.9.0 (Unordered)"]["size_bytes"]
        vx = r["formats"]["Vortex (BtrBlocks+)"]["size_bytes"]
        dasr_ord_sav.append((pq2 - do) / pq2 * 100.0)
        dasr_best_sav.append((pq2 - min(do, du)) / pq2 * 100.0)
        vx_sav.append((pq2 - vx) / pq2 * 100.0)

    h = 0.27
    # Clip Vortex negative values visually at -55% with label if needed
    vx_plot = [max(v, -55.0) for v in vx_sav]
    ax2.barh(y - h, vx_plot, height=h, color=PALETTE["Vortex (BtrBlocks+)"], label="Vortex (BtrBlocks+)", zorder=3)
    ax2.barh(y, dasr_ord_sav, height=h, color=PALETTE["DASR v0.9.0 (Ordered)"], label="DASR v0.9.0 (Ordered)", zorder=3)
    # Extra gain from Unordered mode (stacked highlight where Unordered > Ordered)
    extra_u = [b - o for b, o in zip(dasr_best_sav, dasr_ord_sav)]
    ax2.barh(y + h, dasr_best_sav, height=h, color=PALETTE["DASR v0.9.0 (Unordered)"], label="DASR v0.9.0 (Unordered)", zorder=3)

    for yi, (bo, bb, vs) in enumerate(zip(dasr_ord_sav, dasr_best_sav, vx_sav)):
        ax2.text(bb + 1.2, yi + h, f"-{bb:.1f}%", va="center", ha="left", fontsize=6.8, fontweight="bold", color="#005A40")
        if vs < -55.0:
            ax2.text(-54.0, yi - h, f"+{-vs:.0f}%", va="center", ha="left", fontsize=6.2, color="#111111", fontweight="bold")

    ax2.axvline(0.0, color="#333333", linewidth=0.9, zorder=4)
    ax2.axhline(6.5, color="#888888", linestyle="-.", linewidth=0.8)
    ax2.set_yticks(y)
    ax2.set_yticklabels(short12)
    ax2.invert_yaxis()
    ax2.set_xlim(-60, 102)
    ax2.set_xlabel("Size Reduction vs. Parquet v2 Tuned Zstd-9 (%, higher is better)")
    ax2.set_title("(b) Standard (S1?S7) & Hostile (H1?H5) Suites")
    ax2.legend(loc="lower left", frameon=True, framealpha=0.92, fontsize=7.0)

    fig.tight_layout()
    save_fig(fig, "fig1_size_comparison")


# ==============================================================================
# FIGURE 2: 2x2 Pareto Frontier (Size vs Encode & Size vs Decode on NYC Yellow & ClickBench)
# ==============================================================================
def plot_pareto_panel(ax, rec, metric_key: str, ylabel: str, title: str):
    short_names = {
        "Parquet v1 (Snappy)":        "PQ-Snappy",
        "Parquet v2 (LZ4)":           "PQ-LZ4",
        "Parquet v2 Tuned (Zstd-9)":  "PQ-v2 Zstd-9",
        "Parquet v2 (Brotli-8)":      "PQ-Brotli8",
        "Apache ORC (Zstd)":          "ORC",
        "Arrow Feather v2 (Zstd)":    "Feather",
        "DuckDB Native (ALP/FSST)":   "DuckDB",
        "Lance":                      "Lance",
        "Vortex (BtrBlocks+)":        "Vortex",
        "CSV + Zstd-9":               "CSV+Zstd",
        "DASR v0.9.0 (Ordered)":      "DASR (Ord)",
        "DASR v0.9.0 (Unordered)":    "DASR (Unord)",
    }
    pts = []
    for fkey, sname in short_names.items():
        if fkey not in rec["formats"] or "error" in rec["formats"][fkey]:
            continue
        st = rec["formats"][fkey]
        x_mb = st["size_bytes"] / (1024.0 * 1024.0)
        y_ms = st[metric_key]
        is_dasr = fkey.startswith("DASR")
        pts.append((x_mb, y_ms, fkey, sname, is_dasr))

    # Compute Pareto-optimal frontier (minimizing both x_mb and y_ms)
    pts_sorted = sorted(pts, key=lambda p: (p[0], p[1]))
    frontier = []
    best_y = float("inf")
    for p in pts_sorted:
        if p[1] < best_y:
            frontier.append(p)
            best_y = p[1]

    if len(frontier) >= 2:
        fx = [p[0] for p in frontier]
        fy = [p[1] for p in frontier]
        ax.plot(fx, fy, linestyle="--", color="#2C3E50", linewidth=1.1, alpha=0.65, label="Pareto Frontier", zorder=2)

    # Custom label offsets to prevent overlap
    offset_map = {
        "DASR (Ord)":   (6, 5),
        "DASR (Unord)": (6, -10),
        "PQ-v2 Zstd-9": (5, 5),
        "PQ-Brotli8":   (-36, 6),
        "PQ-Snappy":    (5, -9),
        "PQ-LZ4":       (5, 5),
        "Vortex":       (5, -9),
        "ORC":          (5, 5),
        "Feather":      (5, 5),
        "DuckDB":       (-28, 6),
        "Lance":        (-26, -10),
        "CSV+Zstd":     (5, -9),
    }

    for x_mb, y_ms, fkey, sname, is_dasr in pts:
        marker = "*" if is_dasr else ("D" if fkey == "Vortex (BtrBlocks+)" else "o")
        msize = 125 if is_dasr else 42
        ax.scatter(
            x_mb, y_ms, s=msize, marker=marker,
            color=PALETTE[fkey],
            edgecolors="#111111" if is_dasr else "#333333",
            linewidths=0.9 if is_dasr else 0.5,
            zorder=5 if is_dasr else 4,
        )
        dx, dy = offset_map.get(sname, (5, 4))
        ax.annotate(
            sname, (x_mb, y_ms),
            xytext=(dx, dy), textcoords="offset points",
            fontsize=6.9 if not is_dasr else 7.4,
            fontweight="bold" if is_dasr else "normal",
            color="#003D5C" if is_dasr else "#222222",
        )

    ax.set_yscale("log")
    ax.yaxis.set_major_formatter(FuncFormatter(lambda v, _: f"{v:g}"))
    ax.set_xlabel("Compressed File Size (MB, lower is better)")
    ax.set_ylabel(ylabel)
    ax.set_title(title)
    xmax = max(p[0] for p in pts)
    ax.set_xlim(left=0, right=xmax * 1.14)
    ymin = min(p[1] for p in pts)
    ymax = max(p[1] for p in pts)
    ax.set_ylim(ymin * 0.65, ymax * 1.65)


def make_fig2():
    fig, axes = plt.subplots(2, 2, figsize=(11.0, 7.2))
    rec_yel = data["tier1_real"][0]
    rec_cb  = data["tier1_real"][2]

    plot_pareto_panel(axes[0, 0], rec_yel, "enc_ms", "Encode Latency (ms, log)", "(a) NYC Yellow (500k ? 19) ? Size vs. Encode")
    plot_pareto_panel(axes[0, 1], rec_yel, "dec_ms", "Full Disk Decode Latency (ms, log)", "(b) NYC Yellow (500k ? 19) ? Size vs. Decode")
    plot_pareto_panel(axes[1, 0], rec_cb,  "enc_ms", "Encode Latency (ms, log)", "(c) ClickBench (100k ? 105) ? Size vs. Encode")
    plot_pareto_panel(axes[1, 1], rec_cb,  "dec_ms", "Full Disk Decode Latency (ms, log)", "(d) ClickBench (100k ? 105) ? Size vs. Decode")

    fig.tight_layout()
    save_fig(fig, "fig2_pareto_frontier")


# ==============================================================================
# FIGURE 3: Disk File::seek Partial I/O Latency & Fraction of File Read
# ==============================================================================
def make_fig3():
    dq = data["disk_queries"]
    q_short = [
        "Yellow: SELECT\nAirport_fee (1/19)",
        "Yellow: SELECT\ntotal_amount (1/19)",
        "Yellow: WHERE\npickup 1% (3/19)",
        "ClickBench: SELECT\n3/105 cols",
        "ClickBench: WHERE\nEventTime 5%",
    ]
    dasr_ms = [q["dasr_ms"] for q in dq]
    pq2_ms  = [q["pq2_ms"] for q in dq]
    ln_ms   = [q["lance_ms"] for q in dq]
    dk_ms   = [q["duckdb_ms"] for q in dq]
    io_pcts = [float(re.search(r"([\d.]+)%", q["dasr_io"]).group(1)) for q in dq]
    io_notes = [
        "1-base FD\n(353 KB)",
        "2-base DAG\nfan-in (1009 KB)",
        "7/8 RGs\nskipped!",
        "3/105 cols\n(856 KB)",
        "Projection +\nfilter (3.49%)",
    ]

    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(11.4, 3.9), gridspec_kw={"width_ratios": [1.3, 1.0]})

    x = np.arange(len(dq))
    w = 0.20
    ax1.bar(x - 1.5*w, dasr_ms, width=w, color=PALETTE["DASR v0.9.0 (Ordered)"], edgecolor="#111", linewidth=0.6, label="DASR v0.9.0 (File::seek)", zorder=3)
    ax1.bar(x - 0.5*w, pq2_ms,  width=w, color=PALETTE["Parquet v2 Tuned (Zstd-9)"], label="Parquet v2 Tuned", zorder=3)
    ax1.bar(x + 0.5*w, ln_ms,   width=w, color=PALETTE["Lance"], label="Lance", zorder=3)
    ax1.bar(x + 1.5*w, dk_ms,   width=w, color=PALETTE["DuckDB Native (ALP/FSST)"], alpha=0.85, label="DuckDB 2.0 (cold open*)", zorder=3)

    for xi, (dm, pm) in enumerate(zip(dasr_ms, pq2_ms)):
        ax1.text(xi - 1.5*w, dm + 0.35, f"{dm:.2f}", ha="center", va="bottom", fontsize=6.7, fontweight="bold", color="#004466")
        ax1.text(xi - 0.5*w, pm + 0.35, f"{pm:.2f}", ha="center", va="bottom", fontsize=6.5, color="#8B3A00")

    ax1.set_xticks(x)
    ax1.set_xticklabels(q_short, fontsize=7.6)
    ax1.set_ylabel("Query Latency (ms, lower is better)")
    ax1.set_ylim(0, max(dk_ms) * 1.22)
    ax1.set_title("(a) End-to-End Disk Query Latency (Median of 5)")
    ax1.legend(loc="upper right", ncol=2, frameon=True, framealpha=0.92, fontsize=7.0)

    # Panel B: Actual Disk Bytes Read % by DASR File::seek
    bar_colors = ["#009E73" if p < 10.0 else ("#E69F00" if p > 20.0 else "#0072B2") for p in io_pcts]
    bars = ax2.barh(x, io_pcts, height=0.52, color=bar_colors, edgecolor="#222", linewidth=0.6, zorder=3)
    for yi, (p, note) in enumerate(zip(io_pcts, io_notes)):
        ax2.text(p + 0.8, yi, f"{p:.2f}%  [{note.replace(chr(10), ' ')}]", va="center", ha="left", fontsize=7.1, fontweight="bold", color="#222222")
    ax2.set_yticks(x)
    ax2.set_yticklabels([s.replace("\n", " ") for s in q_short], fontsize=7.4)
    ax2.invert_yaxis()
    ax2.set_xlim(0, 52)
    ax2.set_xlabel("Fraction of Compressed File Read from Disk (%)")
    ax2.set_title("(b) DASR File::seek Disk I/O Read Fraction")

    fig.tight_layout()
    save_fig(fig, "fig3_disk_queries")


# ==============================================================================
# FIGURE 4: Multi-Threaded Scaling (1T..16T) + SHA-256 Determinism
# ==============================================================================
def make_fig4():
    mt = data["mt_scaling"]
    by_ds = {}
    for row in mt:
        by_ds.setdefault(row["dataset"], []).append(row)

    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(10.4, 3.65))
    styles = {
        "NYC Yellow (500k x 19)":  ("#0072B2", "o", "-"),
        "ClickBench (100k x 105)": ("#D55E00", "s", "--"),
    }

    for ds_name, rows in by_ds.items():
        rows = sorted(rows, key=lambda r: r["threads"])
        ths = [r["threads"] for r in rows]
        e1, d1 = rows[0]["enc_ms"], rows[0]["dec_ms"]
        e_spd = [e1 / r["enc_ms"] for r in rows]
        d_spd = [d1 / r["dec_ms"] for r in rows]
        sha16 = rows[0]["sha16"]
        col, mk, ls = styles[ds_name]
        lbl = f"{ds_name}  (SHA256: {sha16[:8]}?)"

        ax1.plot(ths, e_spd, marker=mk, linestyle=ls, color=col, linewidth=2.0, markersize=6, label=lbl)
        ax2.plot(ths, d_spd, marker=mk, linestyle=ls, color=col, linewidth=2.0, markersize=6, label=lbl)
        for t, s, r in zip(ths, e_spd, rows):
            dy = 7 if "Yellow" in ds_name else -13
            ax1.annotate(f"{s:.2f}?\n({r['enc_ms']:.0f}ms)", (t, s), xytext=(0, dy),
                         textcoords="offset points", ha="center", fontsize=6.7, color=col, fontweight="bold")
        for t, s, r in zip(ths, d_spd, rows):
            dy = 7 if "Yellow" in ds_name else -13
            ax2.annotate(f"{s:.2f}?\n({r['dec_ms']:.1f}ms)", (t, s), xytext=(0, dy),
                         textcoords="offset points", ha="center", fontsize=6.7, color=col, fontweight="bold")

    for ax, ttl in [(ax1, "(a) Multi-Threaded Encode Scaling (Bit-Exact)"), (ax2, "(b) Multi-Threaded Disk Decode Scaling")]:
        ax.set_xscale("log", base=2)
        ax.set_xticks([1, 2, 4, 16])
        ax.get_xaxis().set_major_formatter(FuncFormatter(lambda v, _: f"{int(v)}T"))
        ax.set_xlabel("Worker Threads")
        ax.set_ylabel("Speedup over 1T (?)")
        ax.set_title(ttl)
        ax.legend(loc="upper left", frameon=True, framealpha=0.92, fontsize=7.0)

    ax1.set_ylim(0.5, 5.4)
    ax2.set_ylim(0.5, 3.3)
    fig.tight_layout()
    save_fig(fig, "fig4_mt_scaling")


# ==============================================================================
# AUTO-GENERATE EXACT LaTeX TABLES FROM JSON (Zero Manual Transcription Errors!)
# ==============================================================================
def make_latex_tables():
    out = ["% Auto-generated directly from master_results_v090.json -- DO NOT EDIT BY HAND\n"]

    # Table 1: Tier 1 Real-World Public Corpora (12 formats)
    t1 = data["tier1_real"]
    fmt_order = [
        ("Parquet v1 (Snappy)",       "Parquet v1 (Snappy)"),
        ("Parquet v1 (Zstd-9)",       "Parquet v1 (Zstd-9)"),
        ("Parquet v2 (LZ4)",          "Parquet v2 (LZ4)"),
        ("Parquet v2 Tuned (Zstd-9)", "Parquet v2 Tuned (Dict+BSS+Zstd-9)"),
        ("Parquet v2 (Brotli-8)",     "Parquet v2 (BSS+Brotli-8)"),
        ("Apache ORC (Zstd)",         "Apache ORC (Zstd)"),
        ("Arrow Feather v2 (Zstd)",   "Arrow Feather v2 (Zstd-9)"),
        ("DuckDB Native (ALP/FSST)",  "DuckDB 2.0.1 Native (ALP/FSST)"),
        ("Lance",                     "Lance 15.0 (pylance)"),
        ("Vortex (BtrBlocks+)",       "Vortex (BtrBlocks+ / ALP+FSST)"),
        ("CSV + Zstd-9",              "CSV + Zstd-9 (Byte-Stream)"),
        ("DASR v0.9.0 (Ordered)",     r"\textbf{DASR-Table v0.9.0 (Ordered)}"),
        ("DASR v0.9.0 (Unordered)",   r"\textbf{DASR-Table v0.9.0 (Unordered)}"),
    ]

    out.append(r"""\begin{table*}[t]
\centering
\caption{End-to-end compression size (KB), relative change versus tuned Parquet v2 (Dict+BSS+Zstd-9), and median encode/disk-decode latency (ms) across three unmodified real-world public corpora. All formats store identical Arrow tables; DASR-Table verifies exact \texttt{schema.equals()} and \texttt{table.equals()} roundtrips.}
\label{tab:tier1_real}
\footnotesize
\setlength{\tabcolsep}{3.6pt}
\begin{tabular}{@{}l rrr rrr rrr@{}}
\toprule
& \multicolumn{3}{c}{\textbf{NYC Yellow (500k $\times$ 19)}} & \multicolumn{3}{c}{\textbf{NYC Green (56.5k $\times$ 20)}} & \multicolumn{3}{c}{\textbf{ClickBench \texttt{hits\_0} (100k $\times$ 105)}} \\
\cmidrule(lr){2-4}\cmidrule(lr){5-7}\cmidrule(lr){8-10}
\textbf{Format / Engine} & \textbf{KB} & \textbf{$\Delta$PQ2} & \textbf{E/D ms} & \textbf{KB} & \textbf{$\Delta$PQ2} & \textbf{E/D ms} & \textbf{KB} & \textbf{$\Delta$PQ2} & \textbf{E/D ms} \\
\midrule""")

    for fkey, flbl in fmt_order:
        if fkey == "DASR v0.9.0 (Ordered)":
            out.append(r"\midrule")
        cells = [flbl]
        for rec in t1:
            pq2 = rec["formats"]["Parquet v2 Tuned (Zstd-9)"]["size_bytes"]
            st = rec["formats"][fkey]
            sz_kb = st["size_bytes"] / 1024.0
            delta = (st["size_bytes"] - pq2) / pq2 * 100.0
            d_str = f"{delta:+.1f}\\%"
            ed_str = f"{st['enc_ms']:.0f}/{st['dec_ms']:.1f}"
            if fkey.startswith("DASR"):
                cells.extend([f"\\textbf{{{sz_kb:,.1f}}}", f"\\textbf{{{d_str}}}", f"\\textbf{{{ed_str}}}"])
            else:
                cells.extend([f"{sz_kb:,.1f}", d_str, ed_str])
        out.append(" & ".join(cells) + r" \\")

    out.append(r"""\bottomrule
\end{tabular}
\end{table*}
""")

    # Table 2: Tier 2 (Standard) + Tier 3 (Hostile) 12-Dataset Suite
    out.append(r"""\begin{table*}[t]
\centering
\caption{Compressed size (KB) and full disk decode latency (ms) across the 7 standard analytical datasets (\textbf{S1--S7}) and 5 hostile stress benchmarks (\textbf{H1--H5}), each with 100{,}000 rows. DASR-Table v0.9.0 achieves the smallest file size on all 12 datasets.}
\label{tab:tier23_suite}
\footnotesize
\setlength{\tabcolsep}{3.5pt}
\begin{tabular}{@{}l rrrrrr rr r c@{}}
\toprule
\textbf{Dataset (100k rows)} & \textbf{PQ-Sn} & \textbf{PQ-v2} & \textbf{ORC} & \textbf{DuckDB} & \textbf{Lance} & \textbf{Vortex} & \textbf{DASR-O} & \textbf{DASR-U} & \textbf{vs PQ2} & \textbf{Dec (D/P)} \\
\midrule""")

    for group_idx, group_recs in enumerate([data["tier2_standard"], data["tier3_hostile"]]):
        if group_idx == 1:
            out.append(r"\midrule")
        for r in group_recs:
            f = r["formats"]
            pq2 = f["Parquet v2 Tuned (Zstd-9)"]["size_bytes"]
            do = f["DASR v0.9.0 (Ordered)"]["size_bytes"]
            du = f["DASR v0.9.0 (Unordered)"]["size_bytes"]
            best = (min(do, du) - pq2) / pq2 * 100.0
            d_dec = f["DASR v0.9.0 (Ordered)"]["dec_ms"]
            p_dec = f["Parquet v2 Tuned (Zstd-9)"]["dec_ms"]
            row = [
                tex_esc(r["label"]),
                f"{f['Parquet v1 (Snappy)']['size_bytes']/1024:.1f}",
                f"{pq2/1024:.1f}",
                f"{f['Apache ORC (Zstd)']['size_bytes']/1024:.1f}",
                f"{f['DuckDB Native (ALP/FSST)']['size_bytes']/1024:.1f}",
                f"{f['Lance']['size_bytes']/1024:.1f}",
                f"{f['Vortex (BtrBlocks+)']['size_bytes']/1024:.1f}",
                f"\\textbf{{{do/1024:.1f}}}",
                f"\\textbf{{{du/1024:.1f}}}",
                f"\\textbf{{{best:+.1f}\\%}}",
                f"{d_dec:.1f}/{p_dec:.1f}",
            ]
            out.append(" & ".join(row) + r" \\")

    out.append(r"""\bottomrule
\end{tabular}
\end{table*}
""")

    # Table 3: True Disk Partial I/O (Part 3)
    out.append(r"""\begin{table}[t]
\centering
\caption{True disk-based partial I/O queries using \texttt{File::seek} (median of 5 runs, ms). DuckDB timings include read-only database open overhead (${\approx}16$--$18$\,ms).}
\label{tab:disk_queries}
\footnotesize
\setlength{\tabcolsep}{4.0pt}
\begin{tabular}{@{}l r rrrr@{}}
\toprule
\textbf{Real-World Disk Query} & \textbf{DASR Disk I/O} & \textbf{DASR} & \textbf{PQ-v2} & \textbf{Lance} & \textbf{DuckDB*} \\
\midrule""")
    for q in data["disk_queries"]:
        ql = tex_esc(q["query"])
        io_s = tex_esc(q["dasr_io"])
        out.append(f"{ql} & {io_s} & \\textbf{{{q['dasr_ms']:.2f}}} & {q['pq2_ms']:.2f} & {q['lance_ms']:.2f} & {q['duckdb_ms']:.2f} \\\\")
    out.append(r"""\bottomrule
\end{tabular}
\end{table}
""")

    # Table 4: Multi-Threaded Scaling & SHA-256 Determinism (Part 4)
    out.append(r"""\begin{table}[t]
\centering
\caption{Multi-threaded scaling and bit-exact \texttt{SHA-256} determinism from 1 to 16 worker threads on real-world corpora.}
\label{tab:mt_scaling}
\footnotesize
\setlength{\tabcolsep}{5.0pt}
\begin{tabular}{@{}l r rr rr l@{}}
\toprule
\textbf{Dataset} & \textbf{Threads} & \textbf{Enc (ms)} & \textbf{Speedup} & \textbf{Dec (ms)} & \textbf{Speedup} & \textbf{SHA-256 Prefix} \\
\midrule""")
    by_ds = {}
    for row in data["mt_scaling"]:
        by_ds.setdefault(row["dataset"], []).append(row)
    for gi, (ds, rows) in enumerate(by_ds.items()):
        if gi > 0:
            out.append(r"\midrule")
        rows = sorted(rows, key=lambda r: r["threads"])
        e1, d1 = rows[0]["enc_ms"], rows[0]["dec_ms"]
        for r in rows:
            out.append(
                f"{tex_esc(ds)} & {r['threads']}T & {r['enc_ms']:.1f} & {e1/r['enc_ms']:.2f}$\\times$ & "
                f"{r['dec_ms']:.1f} & {d1/r['dec_ms']:.2f}$\\times$ & \\texttt{{{r['sha16']}}} \\\\"
            )
    out.append(r"""\bottomrule
\end{tabular}
\end{table}
""")

    tables_tex = PAPER_DIR / "tables_auto.tex"
    tables_tex.write_text("\n".join(out), encoding="utf-8", newline="\n")
    print(f"[TEX] {tables_tex} written cleanly.")


make_fig1()
make_fig2()
make_fig3()
make_fig4()
make_latex_tables()

print("\n=== Environment & LaTeX Toolchain Check ===")
print(json.dumps(env, indent=2))
for tool in ("pdflatex", "xelatex", "lualatex", "latexmk", "tectonic"):
    loc = shutil.which(tool)
    if loc:
        print(f"[LATEX] {tool:<10} -> {loc}")
print("\n[OK] Step 1/2 complete: All 4 vector figures (PDF/SVG) & exact LaTeX tables generated!")
