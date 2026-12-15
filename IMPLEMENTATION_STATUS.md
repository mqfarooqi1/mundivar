# Implementation status

Last updated: 2026-12-16. This file is the hand-off point between development
sessions: read it first.

## Working and tested (v0.2, Weltra)

| Area | State | Tests |
|---|---|---|
| Layout-aware lexer (indent blocks, continuation, percent, interpolation holes) | done | 6 lexer unit tests |
| Parser for the v0.2 syntax; canonical printer | done | 11 parser unit tests |
| Values, operators (`^`), control flow, closures, lambdas, pipe, if-expressions, interpolation | done | `tests/semantics.rs` |
| Worlds: `from`, `with`, `do`, `merge`, `assume`, `allow`, `asof`, `seed`, super references | done | semantics tests incl. randomized parent-immutability property |
| Units: dimension checks, combination, `sum`/`mean`/`min`/`max` on quantities | done | semantics + `numeric.rs` unit tests |
| Uncertainty: `+-`, `normal/uniform/triangular/lognormal`, `prob sd quantile samples`, common random numbers, E0212 | done | semantics + unit tests |
| Queries: where, select, group by, order by, limit | done | semantics tests |
| `compare` (incl. uncertain change with P(increase)), `explain`, `explain … from … to … by`, `sensitivity` | done | MVP exact-output test, sensitivity test |
| Evidence v2 (seed, source hash), `weltra replay` | done | CLI test |
| Contracts labelled `runtime_validated` | done | semantics tests |
| Effect permissions per world | done | semantics tests |
| Reuse of ancestor results; function-result cache | done | semantics tests via `stats` |
| Static check (`weltra check`) | done | 2 unit tests + CLI test |
| CLI: run, check, explain, replay, world list/compare, repl | done | 6 CLI integration tests |
| Examples (9) | run in tests | `tests/examples.rs` |
| Benchmarks | measured | BENCHMARKS.md |

Totals at last run: 75 tests passing, 0 failing; `cargo clippy --all-targets`
reports no warnings; `cargo fmt` clean; no `unsafe` code.

## Build

    export PATH="$HOME/.cargo/bin:$PATH"
    export CARGO_TARGET_DIR="C:/Users/faroo/AppData/Local/aevora-target"   # outside OneDrive
    cargo test
    $CARGO_TARGET_DIR/debug/weltra.exe run examples/mvp_profit.wlt
    cargo run --release -p weltra-runtime --example bench

Toolchain: rustup stable-x86_64-pc-windows-gnu (rustc 1.100.1), with rustfmt and clippy.
The repository folder is still named `aevora`; renaming it is safe once no
session is working inside it.

## Backlog, in priority order

1. Static unit inference in `weltra check` (TYPE_SYSTEM.md, step 1).
2. Static checks for compare targets and world names.
3. Unit conversions with declared factors.
4. `publish` (WORLD_ALGEBRA.md §9).
5. Literature survey of scenario-modelling and uncertainty DSLs before any
   novelty claim (NOVELTY_ASSESSMENT.md).
6. Static types and effect rows.

## Blocked / needs the owner

- Publishing (crates.io, GitHub, a domain) needs the owner's decision. The
  name checks in RESEARCH_AND_PRIOR_ART.md are searches, not legal clearance.

## Known limits

- Contracts are validated at run time only; nothing is proven.
- Attribution decomposes a program's change; it is not causal inference.
- Uncertain inputs are independent unless shared by inheritance; there is no
  way yet to declare correlation.
- Monte Carlo summaries carry sampling error (2,000 samples); displayed
  digits are rounded but not error-bounded.
- Semantic ids use a non-cryptographic hash.
- Self-capturing closures leak through `Rc` cycles (ADR 0002).
- No run-time or memory limit for top-level loops.
