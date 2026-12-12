##
# TUMuchData Coding Challenge 2026 - Cardinality Estimation (Rust)
#

STATISTICS_LIMIT ?= 16384
export STATISTICS_LIMIT

QUERY   ?= queries/having.txt
QUERIES := $(wildcard queries/*.txt)

## run: one query file (QUERY=queries/having.txt)
run:
	cargo run --release --quiet -- $(QUERY)

## run_all: every query file in queries/ (filter, group, having)
run_all:
	cargo run --release --quiet -- $(QUERIES)

clean:
	cargo clean

.PHONY: run run_all clean
