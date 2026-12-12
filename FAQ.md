# FAQ

## What does the filter workload simplify?

The group column is always unique (one group per row) and the `HAVING` constant `y` is always 0 (with positive sum columns), so every group passes. The result is the number of rows with `c > x`, which depends only on the filter column, so there is no cross-column correlation to handle.

## What does the group workload simplify?

The `HAVING` constant `y` is always 0 (with positive sum columns), so every group passes. The result is the number of distinct `g` values among the rows with `c > x`, so only the correlation between the filter column and the group column matters.
