# Benchmarks

All numbers below were measured once, on one machine, and are reported as
measured. They describe this prototype, not the language design, and they
are not compared against any other system because no comparable workload was
run elsewhere.

## How to reproduce

```
cargo run --release -p aevora-runtime --example bench
```

The harness (`crates/aevora-runtime/examples/bench.rs`) runs each case 15
times on a fresh interpreter (`run_source`) and prints the median and minimum
wall-clock time, which includes parsing and starting the interpreter thread,
plus the interpreter's own counters from the last run.

## Environment

- Intel Core 7 150U laptop CPU, 16 GB RAM, Windows 11 Home (power state not recorded)
- rustc 1.100.1, `x86_64-pc-windows-gnu`, release profile
- Date: 2026-12-16

## Results

| Case | Median | Min | Bindings evaluated | Inherited reuses | Cache hits |
|---|---:|---:|---:|---:|---:|
| MVP program (2 worlds) | 0.681 ms | 0.555 ms | 4 | 2 | 6 |
| chain: 50 worlds × 20 inputs, compare across all | 21.2 ms | 18.9 ms | 119 | 931 | 1,960 |
| chain: 200 worlds × 50 inputs, compare across all | 217.5 ms | 126.2 ms | 449 | 9,751 | 19,900 |
| attribution, 8 factors (exact, 256 hybrid worlds) | 8.7 ms | 7.2 ms | 1,288 | 1,016 | 16 |
| attribution, 12 factors (exact, 4,096 hybrids) | 147.1 ms | 109.4 ms | 28,684 | 24,564 | 24 |
| attribution, 16 factors (sampled, 256 permutations) | 138.5 ms | 113.4 ms | 26,077 | 23,206 | 32 |
| loop, 100,000 iterations of `s = s + i * 2` | 32.1 ms | 27.4 ms | 0 | 0 | 0 |

## Reading the counters

In the 200-world chain, each world overrides one of 50 inputs, so the metric
reads 50 definitions in each of 200 worlds (10,000 reads). Only 449 definition
evaluations ran; 9,751 reads were served by reusing an ancestor's result for
an unchanged input. This is the "unchanged dependencies are not recomputed"
property, measured, not a speed claim against a baseline.

The gap between median and minimum (up to ~1.7×) on a laptop CPU indicates
noisy timing; treat the medians as rough.

## Not measured

Memory use; programs with large data files; comparison with other languages or
spreadsheet tools; scaling beyond the sizes above.
