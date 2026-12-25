# Benchmarks

All numbers below were measured on one machine and are reported as measured.
They describe this prototype, not the language design, and they are not
compared against any other system because no comparable workload was run
elsewhere.

## How to reproduce

```
cargo run --release -p mundivar-runtime --example bench
```

The harness (`crates/mundivar-runtime/examples/bench.rs`) runs each case 15
times on a fresh interpreter (`run_source`) and prints the median and minimum
wall-clock time, which includes parsing and starting the interpreter thread,
plus the interpreter's own counters from the last run.

## Environment

- Intel Core 7 150U laptop CPU, 16 GB RAM, Windows 11 Home (power state not recorded)
- rustc 1.100.1, `x86_64-pc-windows-gnu`, release profile

## Results (v0.2, 2026-12-16)

| Case | Median | Min | Bindings evaluated | Inherited reuses | Cache hits |
|---|---:|---:|---:|---:|---:|
| MVP program (2 worlds) | 0.494 ms | 0.350 ms | 4 | 2 | 6 |
| chain: 50 worlds × 20 inputs, compare across all | 5.87 ms | 5.65 ms | 119 | 931 | 1,960 |
| chain: 200 worlds × 50 inputs, compare across all | 79.2 ms | 74.4 ms | 449 | 9,751 | 19,900 |
| attribution, 8 factors (exact, 256 hybrid worlds) | 4.88 ms | 4.34 ms | 1,288 | 1,016 | 16 |
| attribution, 12 factors (exact, 4,096 hybrids) | 118.8 ms | 99.1 ms | 28,684 | 24,564 | 24 |
| attribution, 16 factors (sampled, 256 permutations) | 99.8 ms | 92.7 ms | 26,077 | 23,206 | 32 |
| loop, 100,000 iterations of `s = s + i * 2` | 27.5 ms | 25.4 ms | 0 | 0 | 0 |
| uncertain: 10 worlds, 2,000 samples, units | 3.66 ms | 2.80 ms | 21 | 9 | 36 |

The 0.1 run on the same machine (same day) measured, for example, 217.5 ms
for the 200-world chain. The counters are identical between the two runs, so
the evaluation work did not change; the timing difference has not been
investigated and may be machine state (the 0.1 run showed a median/minimum
gap of 1.7×). Do not read it as a speed-up.

## Reading the counters

In the 200-world chain, each world overrides one of 50 inputs, so the metric
reads 50 definitions in each of 200 worlds (10,000 reads). Only 449 definition
evaluations ran; 9,751 reads were served by reusing an ancestor's result for
an unchanged input. This is the "unchanged dependencies are not recomputed"
property, measured, not a speed claim against a baseline.

In the uncertain case, the inherited `demand` distribution (2,000 samples) is
sampled once and reused by all ten worlds.

## Not measured

Memory use; programs with large data files; comparison with other languages,
spreadsheets or probabilistic tools; scaling beyond the sizes above.
