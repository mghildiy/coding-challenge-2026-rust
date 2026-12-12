# TUMuchData Coding Challenge 2026
## Motivation

Query optimizers rely on cardinality estimates to pick good plans, and they have to produce them from compact statistics instead of the data itself.
Your task is to design such statistics for a simplified scenario.
Read more in our [blogpost](https://www.tumuchdata.club/post/cardinality-estimation/).

## The challenge
You must design your own statistics to collect over a table of five columns in order to estimate the result cardinality after several operations. The statistics are built before the queries are known, so they have to work for any assignment of the columns to the roles below (filter column `c`, group column `g`, sum column `s`).
The challenge is divided into 3 phases, each being scored individually and generalizing the phases before it

### Phase 1
The first phase only applies a greater predicate in the where clause.

  SELECT g
  FROM t 
  WHERE c > x;

### Phase 2
The second phase adds a group by, making the challenge to estimate the number of unique groups surviving the filter predicate.

  SELECT g 
  FROM t
  WHERE c > x
  GROUP BY g;

### Phase 3
The third phase adds a filter on the result of the group by 

  SELECT g
  FROM t
  WHERE c > x
  GROUP BY g
  HAVING SUM (s) > y;

## Implementation

Your entire implementation should be in `src/user.rs` as only a single file is uploaded to the submission system. In this file, you need to implement two functions:

    pub fn build_statistics(table: &Table, statistics: &mut [u8])

`build_statistics` receives a table of five columns (`table.columns[0..5]`, `&[u32]` slices, all with the same number of rows) and condenses it into `statistics`, a zero-initialized region of fixed size. It does **not** know how later queries will use the columns: any column may be the filter, the group or the sum column of a query, and one column may play several roles.

Hint: use `to_le_bytes` / `from_le_bytes` to store and read numbers

    pub fn estimate(statistics: &[u8], query: &Query) -> (u64, u64)

`estimate` receives only the statistics you built for the query's table and the query. The query names the role of each column (`query.filter_column`, `query.group_column`, `query.sum_column` are indices into `table.columns`) and the constants `x` and `y`. It returns bounds (l, u) for the output cardinality, i.e. the number of groups (among the rows with filter > x) with SUM(sum) > y.

Submissions are compiled to WebAssembly (`cargo build --release --target wasm32-wasip2`) with `std` only, so you cannot use other crates. `src/table.rs` and `src/query.rs` are provided as they are; do not change them.

## Local testing

`make run_all` (or `cargo run --release -- queries/*.txt`) runs every query file in `queries/`, and `make run QUERY=queries/having.txt` runs one. The sample is a small table of real-world data like the hidden workloads, with about 5,000 rows in seven columns: five regular columns `data/sample.c0.data` … `sample.c4.data`, and two special columns, `sample.row_id.data` (unique per row: 0, 1, 2, …) and `sample.one.data` (the constant 1). There is one query file per phase, each with five queries:

| file | table | |
|---|---|---|
| `queries/filter.txt` | the two special columns and three regular ones | grouped by `row_id` with y = 0, so the result is the number of rows with filter > x |
| `queries/group.txt` | the five regular columns | y = 0, so the result is the number of distinct groups with filter > x |
| `queries/having.txt` | the five regular columns | y varies |

The queries of a file give the columns different roles, for example grouping by different columns, or filtering and summing the same column. A query file names its table's five column files once, then has one `query` line per query with the filter, group and sum column (indices into the `columns` line) and the constants x and y, for example in `having.txt`:

    columns ../data/sample.c0.data ../data/sample.c1.data ../data/sample.c2.data ../data/sample.c3.data ../data/sample.c4.data
    #     filter group sum x y
    query 0 2 4 10 1987   # SELECT c2, SUM(c4) FROM t WHERE c0 > 10 GROUP BY c2 HAVING SUM(c4) > 1987  -> 706 rows

The driver builds your statistics once per file, estimates every query from them, and prints each query with its true cardinality, your estimate and its score, then the file's score (50 times the mean, as for a workload of the contest).

## Scoring

### Scoring Function
For a query with true cardinality $t$ and your estimate $[l, u]$, the score is
```math
Score = \begin{cases} 1 + \frac{t + 1}{t + 1 + (u - l)} & \text{if } l \le t \le u \\ 0 & \text{otherwise} \end{cases}
```
An estimate with $l > u$ scores $0$.

Every estimate that contains the true cardinality scores at least 1. On top of that, an exact estimate ($l = u = t$) earns 1 more, and this bonus halves once the range is as wide as $t + 1$. For example, with $t = 100$:

| estimate | score |
|----------|-------|
| [100, 100] | 2.00 |
| [50, 200]  | 1.40 |
| [0, 200]   | 1.34 |
| [0, 1000]  | 1.09 |
| [99, 99]    | 0 (misses $t$) |

A workload's score is 50 times the mean score of its queries, so at most 100 (every query exact) and at least 50 if no query misses. The total is the sum over the three workloads (at most 300). `make run_all` prints the score of each query on the same scale (50 × score).

A miss costs at least a full point, so being correct comes first: a safe range always scores 1, and tight bounds earn up to 1 more.
The challenge is to give bounds that are as tight as your statistics allow while still containing the true value.

### Constraints
- The statistics region is 16384 bytes

## Resources
- [Leaderboard & Submission Website](http://contest.tumuchdata.club)
- More about [TUMuchData](http://tumuchdata.club)
- Prefer C++ to Rust? Check out the [C++ Skeleton](https://github.com/tumuchdata/coding-challenge-2026-cpp) for this challenge