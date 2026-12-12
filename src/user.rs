//! All your code, including helper functions, needs to go into this file

use crate::query::Query;
use crate::table::Table;

/// From a table (five columns) construct statistics inside the zero-initialized region of 16 kB
#[allow(unused_variables)]
pub fn build_statistics(table: &Table, statistics: &mut [u8]) {
    todo!("Your implementation goes here!")
}

/// Interpret your statistics to provide a (lower, upper) cardinality estimate
#[allow(unused_variables)]
pub fn estimate(statistics: &[u8], query: &Query) -> (u64, u64) {
    todo!("Your implementation goes here!")
}
