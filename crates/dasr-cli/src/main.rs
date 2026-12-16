use dasr_codec::{encode_table, DasrFileReader, EncodeOptions, Predicate};
use dasr_core::{Column, ColumnData, FlatStr, Table};
use std::fs;
use std::io::{BufWriter, Write};
use std::time::Instant;

fn read_csv(path: &str) -> Result<Table, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().ok_or("empty CSV")?;
    let names: Vec<String> = header.split(',').map(|s| s.trim().to_string()).collect();
    let ncols = names.len();
    let mut raw_cols: Vec<Vec<String>> = vec![Vec::new(); ncols];
    for line in lines {
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() != ncols {
            return Err(format!("CSV column count mismatch: expected {ncols}, got {}", parts.len()));
        }
        for (i, p) in parts.into_iter().enumerate() {
            raw_cols[i].push(p.trim().to_string());
        }
    }
    let mut cols = Vec::with_capacity(ncols);
    for (name, rcol) in names.into_iter().zip(raw_cols) {
        let nulls: Vec<bool> = rcol.iter().map(|s| s.is_empty() || s == "NULL").collect();
        let has_non_null = nulls.iter().any(|&n| !n);
        let all_int = has_non_null && rcol.iter().zip(&nulls).all(|(s, &n)| n || s.parse::<i64>().is_ok());
        let all_f64 = !all_int && has_non_null && rcol.iter().zip(&nulls).all(|(s, &n)| n || s.parse::<f64>().is_ok());

        let data = if all_int {
            ColumnData::Int64(rcol.iter().zip(&nulls).map(|(s, &n)| if n { 0 } else { s.parse::<i64>().unwrap() }).collect())
        } else if all_f64 {
            ColumnData::Float64(rcol.iter().zip(&nulls).map(|(s, &n)| if n { 0u64 } else { s.parse::<f64>().unwrap().to_bits() }).collect())
        } else {
            ColumnData::Str(FlatStr::from_strings(&rcol))
        };
        cols.push(Column::new(name, data, Some(nulls)));
    }
    Table::new(cols)
}

fn write_csv(path: &str, tab: &Table) -> Result<(), String> {
    let f = fs::File::create(path).map_err(|e| e.to_string())?;
    let mut w = BufWriter::new(f);
    let header: Vec<&str> = tab.columns.iter().map(|c| c.name.as_str()).collect();
    writeln!(w, "{}", header.join(",")).map_err(|e| e.to_string())?;
    for r in 0..tab.num_rows {
        for (ci, col) in tab.columns.iter().enumerate() {
            if ci > 0 { write!(w, ",").map_err(|e| e.to_string())?; }
            if col.nulls.as_ref().is_some_and(|nm| nm[r]) { continue; }
            match &col.data {
                ColumnData::Int64(v) => write!(w, "{}", v[r]).map_err(|e| e.to_string())?,
                ColumnData::Str(fs) => write!(w, "{}", fs.get(r)).map_err(|e| e.to_string())?,
                ColumnData::Float64(v) => write!(w, "{}", f64::from_bits(v[r])).map_err(|e| e.to_string())?,
            }
        }
        writeln!(w).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn parse_threads(args: &[String]) -> usize {
    args.windows(2).find(|w| w[0] == "--threads").and_then(|w| w[1].parse().ok()).unwrap_or(0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: dasr <encode|decode|inspect|query|filter-int> ...");
        std::process::exit(1);
    }
    let threads = parse_threads(&args);
    match args[1].as_str() {
        "encode" => {
            let unordered = args.iter().any(|a| a == "--unordered");
            let tab = read_csv(&args[2]).unwrap();
            let t0 = Instant::now();
            let bytes = encode_table(&tab, EncodeOptions { order_agnostic: unordered, threads, ..Default::default() }).unwrap();
            let dt = t0.elapsed().as_secs_f64();
            fs::write(&args[3], &bytes).unwrap();
            println!("ENCODED|rows={}|cols={}|bytes={}|ms={:.2}|unordered={}|threads={}",
                tab.num_rows, tab.columns.len(), bytes.len(), dt * 1000.0, unordered, threads);
        }
        "decode" => {
            let t0 = Instant::now();
            let reader = DasrFileReader::open(&args[2]).unwrap();
            let (tab, _, _) = reader.read_all(threads).unwrap();
            let dt = t0.elapsed().as_secs_f64();
            write_csv(&args[3], &tab).unwrap();
            println!("DECODED|rows={}|cols={}|ms={:.2}|threads={}", tab.num_rows, tab.columns.len(), dt * 1000.0, threads);
        }
        "inspect" => {
            let reader = DasrFileReader::open(&args[2]).unwrap();
            let (_, rep, _) = reader.read_all(threads).unwrap();
            println!("DSRT v9 | rows={} | groups={} | order_agnostic={} | total_bytes={}",
                rep.num_rows, rep.num_groups, rep.order_agnostic, rep.total_bytes);
            for (c, sf) in rep.first_group_cols.iter().zip(reader.schema()) {
                println!("  col={:<22} logical={:<12?} chart={:<18} bytes={:<8} detail={}",
                    c.name, sf.logical_type, c.chart.name(), c.bytes, c.detail);
            }
        }
        "query" => {
            let cols: Vec<&str> = args[3].split(',').collect();
            let grp = args.get(4).and_then(|s| s.parse::<usize>().ok());
            let t0 = Instant::now();
            let reader = DasrFileReader::open(&args[2]).unwrap();
            let (tab, ds) = reader.read_projected(&cols, grp, threads).unwrap();
            let dt = t0.elapsed().as_secs_f64();
            let pct = (ds.bytes_read as f64) * 100.0 / (ds.file_size.max(1) as f64);
            println!("QUERY|rows={}|cols={}|read={}/{} ({:.1}%)|ms={:.3}",
                tab.num_rows, tab.columns.len(), ds.bytes_read, ds.file_size, pct, dt * 1000.0);
        }
        "filter-int" => {
            let cols: Vec<&str> = args[3].split(',').collect();
            let fcol = args[4].clone();
            let min_v: i64 = args[5].parse().unwrap();
            let max_v: i64 = args[6].parse().unwrap();
            let t0 = Instant::now();
            let reader = DasrFileReader::open(&args[2]).unwrap();
            let (tab, st, ds) = reader.read_filtered(&cols, &Predicate::IntRange { col: fcol, min: min_v, max: max_v }, threads).unwrap();
            let dt = t0.elapsed().as_secs_f64();
            let pct = (ds.bytes_read as f64) * 100.0 / (ds.file_size.max(1) as f64);
            println!("FILTER|rows={}|cols={}|skipped={}/{}|read={}/{} ({:.1}%)|ms={:.3}",
                tab.num_rows, tab.columns.len(), st.skipped_groups, st.total_groups, ds.bytes_read, ds.file_size, pct, dt * 1000.0);
        }
        _ => { eprintln!("Unknown command: {}", args[1]); std::process::exit(1); }
    }
}
