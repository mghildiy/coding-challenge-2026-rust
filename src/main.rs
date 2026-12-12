//! Local test driver: loads the table (five columns) named in a query file, runs build_statistics
//! once (it does not see the queries), then estimate for every query of the file, computes the true
//! cardinalities and scores the estimates, all in memory.
//!
//!   cargo run --release -- <queries.txt>...    (format: query.rs)
//!
//! Environment:
//!   STATISTICS_LIMIT  size of the statistics region in bytes (default: 16384)
//!
//! The official evaluation runs build_statistics and estimate in separate processes, so the
//! statistics region is the only thing that carries over between them. This driver mimics that
//! by handing estimate a fresh copy of the region; do not rely on global state shared between
//! the two functions.

mod query;
mod table;
mod user;

use std::collections::HashMap;
use std::time::Instant;

use query::{Query, read_query};
use table::{NUM_COLUMNS, Table, die, env_or, read_column};

/// Number of groups (among the rows with filter > filter_constant) with SUM(sum) > having_constant.
fn true_cardinality(table: &Table, query: &Query) -> u64 {
    let (filter, group, sum) =
        (table.columns[query.filter_column], table.columns[query.group_column], table.columns[query.sum_column]);
    let mut sums: HashMap<u32, u64> = HashMap::new();
    for i in 0..table.num_rows() {
        if filter[i] > query.filter_constant {
            *sums.entry(group[i]).or_insert(0) += sum[i] as u64;
        }
    }
    sums.values().filter(|&&s| s > query.having_constant).count() as u64
}

/// With estimate [l, u] and true cardinality t:
///   score = 1 + (t + 1) / (t + 1 + (u - l))   if l <= t <= u
///         = 0                                 otherwise (also for l > u)
/// Every hit scores at least 1, an exact estimate scores 2, a range as wide as t + 1 scores 1.5.
fn score(lower: u64, upper: u64, truth: u64) -> f64 {
    if truth < lower || truth > upper {
        return 0.0; // also covers lower > upper
    }
    let t = truth as f64;
    1.0 + (t + 1.0) / (t + 1.0 + (upper - lower) as f64)
}

/// "../data/sample.c0.data" -> "sample.c0"
fn column_name(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap();
    match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        die(&format!("usage: {} <queries.txt>...", args[0]));
    }
    let statistics_limit: usize = env_or("STATISTICS_LIMIT", "16384").parse().unwrap_or_else(|_| die("invalid STATISTICS_LIMIT"));

    for path in &args[1..] {
        let file = read_query(path);
        let data: Vec<Vec<u32>> = file.columns.iter().map(|p| read_column(p)).collect();
        let table = Table { columns: std::array::from_fn(|i| data[i].as_slice()) };
        if (0..NUM_COLUMNS).any(|i| table.columns[i].len() != table.num_rows()) {
            die("the columns have different row counts");
        }

        let start = Instant::now();
        let mut statistics = vec![0u8; statistics_limit]; // zero-initialized
        user::build_statistics(&table, &mut statistics);
        let build_time = start.elapsed().as_secs_f64();
        let frozen = statistics.clone(); // the estimate phase only sees this copy

        println!(
            "== {path}: {} rows, {} queries, statistics limit {statistics_limit} bytes, build {build_time:.3}s",
            table.num_rows(),
            file.queries.len()
        );
        let (mut total, mut estimate_time, mut hits) = (0.0, 0.0, 0usize);
        for (i, query) in file.queries.iter().enumerate() {
            let start = Instant::now();
            let (lower, upper) = user::estimate(&frozen, query);
            estimate_time += start.elapsed().as_secs_f64();
            let truth = true_cardinality(&table, query);
            let s = score(lower, upper, truth);
            total += s;
            hits += (s > 0.0) as usize;

            let filter = column_name(&file.columns[query.filter_column]);
            let group = column_name(&file.columns[query.group_column]);
            let sum = column_name(&file.columns[query.sum_column]);
            println!(
                "{:3}  SELECT {group}, SUM({sum}) FROM t WHERE {filter} > {} GROUP BY {group} HAVING SUM({sum}) > {}",
                i + 1,
                query.filter_constant,
                query.having_constant
            );
            println!(
                "     true {truth}   estimate [{lower}, {upper}]   score {:.2}{}",
                50.0 * s,
                if s > 0.0 { "" } else { "   MISS" }
            );
        }
        let n = file.queries.len() as f64;
        println!("score {:.2} / 100   hit rate {:.2}   estimate {estimate_time:.3}s\n", 50.0 * total / n, hits as f64 / n);
    }
}
