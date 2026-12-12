//! Tables and column files.

use std::process;

/// Number of columns of every table.
pub const NUM_COLUMNS: usize = 5;

/// A column: uint32 values, one per row.
pub type Column<'a> = &'a [u32];

/// A table: five columns with the same number of rows
pub struct Table<'a> {
    pub columns: [Column<'a>; NUM_COLUMNS],
}

impl Table<'_> {
    pub fn num_rows(&self) -> usize {
        self.columns[0].len()
    }
}

/// Prints `error: <msg>` to stderr and exits with status 1.
pub fn die(msg: &str) -> ! {
    eprintln!("error: {msg}");
    process::exit(1);
}

/// The value of the environment variable `name`, or `fallback` if it is unset or empty.
pub fn env_or(name: &str, fallback: &str) -> String {
    match std::env::var(name) {
        Ok(v) if !v.is_empty() => v,
        _ => fallback.to_string(),
    }
}

pub fn read_column(path: &str) -> Vec<u32> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| die(&format!("cannot open {path}: {e}")));
    if bytes.len() < 4 {
        die(&format!("size mismatch in column file: {path}"));
    }
    let num_values = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
    if bytes.len() != 4 + 4 * num_values {
        die(&format!("size mismatch in column file: {path}"));
    }
    bytes[4..].chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()
}
