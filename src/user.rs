// MEMORY LAYOUT
//
//  offset   size    what
//  ------   -----   ---------------------------------------------------------
//  0        8       HEADER: total row count (u64)
//  8        20      HEADER: distinct value count of columns 0..4 (5 x u32)
//
//  28       3,220   FILTER SECTION: 5 blocks, one per column, 644 bytes each
//                     column c starts at 28 + c * 644
//                     (28, 672, 1316, 1960, 2604)
//                     block = [ point count (u32) ]
//                             [ point 0: value (u32), rows above it (u32) ]
//                             [ point 1: ...                              ]
//                             ... up to 80 points
//
//  3,248    8,000   GROUP SECTION: 25 tables, one per (filter col f, group col g),
//                   320 bytes each
//                     table starts at 3248 + (f * 5 + g) * 320
//                     table = 80 x u32: entry i = distinct values of g among
//                             rows above filter checkpoint i of column f
//                             (entry i pairs with point i of filter block f)
//
//  11,248   4,900   SUM SECTION: 25 tables, one per (group col g, sum col s),
//                   196 bytes each
//                     table starts at 11248 + (g * 5 + s) * 196
//                     table = [ point count (u32) ]
//                             [ point 0: threshold (u64), groups above it (u32) ]
//                             ... up to 16 points
//
//  16,148   236     unused (limit is 16,384)


use std::collections::{HashMap, HashSet};

use crate::query::Query;
use crate::table::{Table, NUM_COLUMNS};

const MAX_FILTER_CHECKPOINTS: usize = 80;
const FILTER_POINT_BYTES: usize = 8;
const FILTER_BLOCK_BYTES: usize = 4 + MAX_FILTER_CHECKPOINTS * FILTER_POINT_BYTES;
const HEADER_BYTES: usize = 4 + NUM_COLUMNS * 4;
const FILTER_SECTION_START: usize = HEADER_BYTES;
const GROUP_SECTION_START: usize = FILTER_SECTION_START + NUM_COLUMNS * FILTER_BLOCK_BYTES;
const GROUP_TABLE_BYTES: usize = MAX_FILTER_CHECKPOINTS * 4;
const SUM_SECTION_START: usize = GROUP_SECTION_START + NUM_COLUMNS * NUM_COLUMNS * GROUP_TABLE_BYTES;
const MAX_SUM_POINTS: usize = 16;
const SUM_POINT_BYTES: usize = 12;
const SUM_TABLE_BYTES: usize = 4 + MAX_SUM_POINTS * SUM_POINT_BYTES;

const TOTAL_BYTES_USED: usize = SUM_SECTION_START + NUM_COLUMNS * NUM_COLUMNS * SUM_TABLE_BYTES;

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}
fn write_u64(bytes: &mut [u8], offset: usize, value: u64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

const ROW_COUNT_OFFSET: usize = 0;

/// [ num_rows ][ col 0 ][ col 1 ][ col 2 ][ col 3 ][ col 4 ]
//               distinct distinct distinct distinct distinct
fn distinct_count_offset(column: usize) -> usize {
    4 + column * 4
}

fn filter_block_offset(column: usize) -> usize {
    FILTER_SECTION_START + column * FILTER_BLOCK_BYTES
}
fn filter_point_offset(block_offset: usize, index: usize) -> usize {
    block_offset + 4 + index * FILTER_POINT_BYTES
}

fn group_table_offset(filter_column: usize, group_column: usize) -> usize {
    GROUP_SECTION_START + (filter_column * NUM_COLUMNS + group_column) * GROUP_TABLE_BYTES
}

fn sum_table_offset(group_column: usize, sum_column: usize) -> usize {
    SUM_SECTION_START + (group_column * NUM_COLUMNS + sum_column) * SUM_TABLE_BYTES
}

fn num_distinct_vals(sorted_values: &[u32]) -> usize {
    if sorted_values.is_empty() {
        return 0;
    }
    let mut distinct = 1;
    for i in 1..sorted_values.len() {
        if sorted_values[i] != sorted_values[i - 1] {
            distinct += 1;
        }
    }
    distinct
}

fn choose_filter_checkpoints_old(sorted_values: &[u32]) -> Vec<(u32, u32)> {
    let num_rows = sorted_values.len();
    let wanted = MAX_FILTER_CHECKPOINTS.min(num_rows);
    let mut points: Vec<(u32, u32)> = Vec::new();

    for i in 0..wanted {
        // we first spread the picks uniformly from the first row to the last row.
        let rank = if wanted == 1 { 0 } else { i * (num_rows - 1) / (wanted - 1) };
        let value = sorted_values[rank];

        if points.last().map(|p| p.0) == Some(value) {
            continue;
        }
        let rows_at_or_below = sorted_values.partition_point(|&v| v <= value);
        let rows_above = num_rows - rows_at_or_below;
        points.push((value, rows_above as u32));
    }
    points
}

fn choose_filter_checkpoints(sorted_values: &[u32]) -> Vec<(u32, u32)> {
    let num_rows = sorted_values.len();
    let mut points: Vec<(u32, u32)> = Vec::new();
    if num_rows == 0 {
        return points;
    }

    let mut rows_above_target = 0usize;

    while points.len() < MAX_FILTER_CHECKPOINTS - 1 {

        let rank = num_rows - 1 - rows_above_target.min(num_rows - 1);
        let value = sorted_values[rank];


        if points.last().map(|p| p.0) != Some(value) {
            let rows_at_or_below = sorted_values.partition_point(|&v| v <= value);
            let rows_above = num_rows - rows_at_or_below;
            points.push((value, rows_above as u32));
        }

        if rank == 0 {
            break; // reached the smallest value
        }

        rows_above_target = (rows_above_target + 1).max(rows_above_target * 5 / 4);
    }


    let minimum = sorted_values[0];
    if points.last().map(|p| p.0) != Some(minimum) {
        let rows_at_or_below = sorted_values.partition_point(|&v| v <= minimum);
        points.push((minimum, (num_rows - rows_at_or_below) as u32));
    }

    points.reverse();
    points
}

fn compute_group_tables(
    table: &Table,
    filter_column: usize,
    filter_points: &[(u32, u32)],
    statistics: &mut [u8],
) {
    let num_rows = table.num_rows();
    let filter_values = table.columns[filter_column];

    let mut rows_by_filter_desc: Vec<u32> = (0..num_rows as u32).collect();
    rows_by_filter_desc.sort_unstable_by_key(|&row| std::cmp::Reverse(filter_values[row as usize]));

    for group_column in 0..NUM_COLUMNS {
        let group_values = table.columns[group_column];
        let mut groups_seen: HashSet<u32> = HashSet::new();
        let mut rows_added = 0;

        for point_index in (0..filter_points.len()).rev() {
            let rows_above = filter_points[point_index].1 as usize;
            while rows_added < rows_above {
                let row = rows_by_filter_desc[rows_added] as usize;
                groups_seen.insert(group_values[row]);
                rows_added += 1;
            }
            let offset = group_table_offset(filter_column, group_column) + point_index * 4;
            write_u32(statistics, offset, groups_seen.len() as u32);
        }
    }
}

fn write_sum_table(table: &Table, group_column: usize, sum_column: usize, statistics: &mut [u8]) {
    let group_values = table.columns[group_column];
    let sum_values = table.columns[sum_column];

    let mut total_per_group: HashMap<u32, u64> = HashMap::new();
    for row in 0..table.num_rows() {
        *total_per_group.entry(group_values[row]).or_insert(0) += sum_values[row] as u64;
    }
    let mut sorted_totals: Vec<u64> = total_per_group.values().copied().collect();
    sorted_totals.sort_unstable();
    let num_groups = sorted_totals.len();

    let wanted = MAX_SUM_POINTS.min(num_groups);
    let mut points: Vec<(u64, u32)> = Vec::new();
    for i in 0..wanted {
        let rank = if wanted == 1 { 0 } else { i * (num_groups - 1) / (wanted - 1) };
        let threshold = sorted_totals[rank];
        if points.last().map(|p| p.0) == Some(threshold) {
            continue;
        }
        let groups_at_or_below = sorted_totals.partition_point(|&t| t <= threshold);
        points.push((threshold, (num_groups - groups_at_or_below) as u32));
    }

    let table_start = sum_table_offset(group_column, sum_column);
    write_u32(statistics, table_start, points.len() as u32);
    for (i, (threshold, groups_above)) in points.iter().enumerate() {
        write_u64(statistics, table_start + 4 + i * SUM_POINT_BYTES, *threshold);
        write_u32(statistics, table_start + 12 + i * SUM_POINT_BYTES, *groups_above);
    }
}

pub fn build_statistics(table: &Table, statistics: &mut [u8]) {
    assert!(TOTAL_BYTES_USED <= statistics.len(), "statistics layout does not fit");

    // write number of rows
    // write_u64(statistics, ROW_COUNT_OFFSET, table.num_rows() as u64);
    write_u32(statistics, ROW_COUNT_OFFSET, table.num_rows() as u32);

    for filter_column in 0..NUM_COLUMNS {
        let mut sorted_values = table.columns[filter_column].to_vec();
        sorted_values.sort_unstable();

        // how many distinct values in column
        let distinct = num_distinct_vals(&sorted_values);
        write_u32(statistics, distinct_count_offset(filter_column), distinct as u32);

        // compute check points for filter stats for the column
        // Vec<(u32, u32)...vector of (value, number of rows with values more than this value)
        let points = choose_filter_checkpoints(&sorted_values);
        let block_start = filter_block_offset(filter_column);
        write_u32(statistics, block_start, points.len() as u32);
        for (i, (value, rows_above)) in points.iter().enumerate() {
            let point_start = filter_point_offset(block_start, i);
            write_u32(statistics, point_start, *value);
            write_u32(statistics, point_start + 4, *rows_above);
        }

        compute_group_tables(table, filter_column, &points, statistics);
    }

    for group_column in 0..NUM_COLUMNS {
        for sum_column in 0..NUM_COLUMNS {
            write_sum_table(table, group_column, sum_column, statistics);
        }
    }
}

struct FilterStats {
    rows_min: u64,
    rows_max: u64,
    groups_min: u64,
    groups_max: u64,
}

fn filter_stats(statistics: &[u8], filter_column: usize, group_column: usize, x: u32) -> FilterStats {
    //let total_rows = read_u64(statistics, ROW_COUNT_OFFSET);
    let total_rows = read_u32(statistics, ROW_COUNT_OFFSET) as u64;
    let distinct_groups = read_u32(statistics, distinct_count_offset(group_column)) as u64;

    let block_start = filter_block_offset(filter_column);
    let num_points = read_u32(statistics, block_start) as usize;

    if num_points == 0 {
        return FilterStats { rows_min: 0, rows_max: total_rows, groups_min: 0, groups_max: distinct_groups };
    }

    let smallest_value = read_u32(statistics, filter_point_offset(block_start, 0));
    if x < smallest_value {
        return FilterStats {
            rows_min: total_rows,
            rows_max: total_rows,
            groups_min: distinct_groups,
            groups_max: distinct_groups,
        };
    }

    let group_table_start = group_table_offset(filter_column, group_column);
    let mut bounds = FilterStats { rows_min: 0, rows_max: total_rows, groups_min: 0, groups_max: distinct_groups };

    for i in 0..num_points {
        let point_start = filter_point_offset(block_start, i);
        let value = read_u32(statistics, point_start);
        let rows_above = read_u32(statistics, point_start + 4) as u64;
        let groups_above = read_u32(statistics, group_table_start + i * 4) as u64;

        if value <= x {
            bounds.rows_max = rows_above;
            bounds.groups_max = groups_above;
        }
        if value >= x {
            bounds.rows_min = rows_above;
            bounds.groups_min = groups_above;
            break;
        }
    }
    bounds
}

fn min_groups_with_total_above(statistics: &[u8], group_column: usize, sum_column: usize, threshold: u64) -> u64 {
    let table_start = sum_table_offset(group_column, sum_column);
    let num_points = read_u32(statistics, table_start) as usize;
    for i in 0..num_points {
        let point_threshold = read_u64(statistics, table_start + 4 + i * SUM_POINT_BYTES);
        let groups_above = read_u32(statistics, table_start + 12 + i * SUM_POINT_BYTES) as u64;
        if point_threshold >= threshold {
            return groups_above;
        }
    }
    0 // threshold is above every stored total: we can't promise any group
}

fn max_groups_with_sum_above(statistics: &[u8], group_column: usize, sum_column: usize, y: u64) -> u64 {
    let table_start = sum_table_offset(group_column, sum_column);
    let num_points = read_u32(statistics, table_start) as usize;

    // Start from the safest answer: every group might pass.
    let mut max_groups = read_u32(statistics, distinct_count_offset(group_column)) as u64;

    for i in 0..num_points {
        let threshold = read_u64(statistics, table_start + 4 + i * SUM_POINT_BYTES);
        let groups_above = read_u32(statistics, table_start + 12 + i * SUM_POINT_BYTES) as u64;
        if threshold <= y {
            // Fewer groups beat a bigger threshold, so this is a valid (tighter) cap.
            max_groups = groups_above;
        } else {
            break;
        }
    }
    max_groups
}

pub fn estimate(statistics: &[u8], query: &Query) -> (u64, u64) {
    let filter_column = query.filter_column;
    let group_column = query.group_column;
    let sum_column = query.sum_column;

    let bounds = filter_stats(statistics, filter_column, group_column, query.filter_constant);

    let upper = bounds
        .groups_max
        .min(bounds.rows_max)
        .min(max_groups_with_sum_above(statistics, group_column, sum_column, query.having_constant));

    let sum_block_start = filter_block_offset(sum_column);
    let sum_column_has_points = read_u32(statistics, sum_block_start) > 0;
    let sum_column_minimum = read_u32(statistics, filter_point_offset(sum_block_start, 0));
    let sum_always_positive =
        sum_column == filter_column || (sum_column_has_points && sum_column_minimum > 0);

    let lower = if query.having_constant == 0 && sum_always_positive {
        bounds.groups_min.max(if bounds.rows_min > 0 { 1 } else { 0 })
    } else {
        0
    };

    // Groups that are guaranteed to pass HAVING even after the filter removes rows.
    let sum_num_points = read_u32(statistics, sum_block_start) as usize;
    let guaranteed = if sum_num_points > 0 {
        // the last checkpoint of the sum column's filter block is its maximum value
        let max_sum_value = read_u32(statistics, filter_point_offset(sum_block_start, sum_num_points - 1)) as u64;
        let total_rows = read_u32(statistics, ROW_COUNT_OFFSET) as u64;
        let rows_removed_at_most = total_rows - bounds.rows_min;
        let removed_sum_at_most = rows_removed_at_most.saturating_mul(max_sum_value);
        let safe_threshold = query.having_constant.saturating_add(removed_sum_at_most);
        min_groups_with_total_above(statistics, group_column, sum_column, safe_threshold)
    } else {
        0
    };
    let lower = lower.max(guaranteed);

    (lower.min(upper), upper)
}