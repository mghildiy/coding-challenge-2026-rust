//! Queries and local query files.

use crate::table::{NUM_COLUMNS, die};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub filter_column: usize, // index into Table::columns
    pub group_column: usize,  // index into Table::columns
    pub sum_column: usize,    // index into Table::columns
    pub filter_constant: u32,
    pub having_constant: u64,
}

pub struct QueryFile {
    pub columns: [String; NUM_COLUMNS], // paths of the column files
    pub queries: Vec<Query>,
}

pub fn read_query(path: &str) -> QueryFile {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| die(&format!("cannot open {path}: {e}")));
    let dir = match path.rfind('/') {
        Some(i) => &path[..=i],
        None => "",
    };

    let mut columns: Option<[String; NUM_COLUMNS]> = None;
    let mut queries = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap();
        let mut fields = line.split_whitespace();
        let Some(key) = fields.next() else { continue };
        let values: Vec<&str> = fields.collect();
        let at = format!("{path}:{}: ", index + 1);

        let constant = |value: &str, name: &str, max: u64| -> u64 {
            if !value.bytes().all(|b| b.is_ascii_digit()) || value.is_empty() {
                die(&format!("{at}{name} must be a non-negative integer"));
            }
            match value.parse::<u64>() {
                Ok(c) if c <= max => c,
                _ => die(&format!("{at}{name} is too large (at most {max})")),
            }
        };

        match key {
            "columns" => {
                if columns.is_some() {
                    die(&format!("{at}duplicate columns line"));
                }
                if values.len() != NUM_COLUMNS {
                    die(&format!("{at}columns needs {NUM_COLUMNS} paths, got {}", values.len()));
                }
                columns = Some(std::array::from_fn(|i| {
                    if values[i].starts_with('/') { values[i].to_string() } else { format!("{dir}{}", values[i]) }
                }));
            }
            "query" => {
                if values.len() != 5 {
                    die(&format!("{at}query needs 5 values (filter group sum x y), got {}", values.len()));
                }
                let max_column = (NUM_COLUMNS - 1) as u64;
                queries.push(Query {
                    filter_column: constant(values[0], "filter", max_column) as usize,
                    group_column: constant(values[1], "group", max_column) as usize,
                    sum_column: constant(values[2], "sum", max_column) as usize,
                    filter_constant: constant(values[3], "x", u32::MAX as u64) as u32,
                    having_constant: constant(values[4], "y", u64::MAX),
                });
            }
            _ => die(&format!("{at}unknown key {key} (expected columns or query)")),
        }
    }
    let Some(columns) = columns else { die(&format!("{path}: missing columns line")) };
    if queries.is_empty() {
        die(&format!("{path}: no queries"));
    }
    QueryFile { columns, queries }
}
