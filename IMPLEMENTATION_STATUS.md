# Implementation status

Last updated: 2026-12-16. This file is the hand-off point between development
sessions: read it first.

## Working and tested

| Area | State | Tests |
|---|---|---|
| Lexer, parser, diagnostics | done | 12 unit tests (syntax crate) |
| Values, operators, control flow, closures, pipe | done | `tests/semantics.rs` |
| Worlds: `extends`, `fork`, `intervene`, `assume`, `allow`, `asof`, `seed`, super references | done | semantics tests incl. randomized parent-immutability property |
| `compare` with changed inputs (dynamic dependencies) | done | MVP exact-output test |
| Evidence (`track`, `explain`, `--evidence` JSON, recorded vs inferred) | done | semantics tests |
| Contracts (`assume`, `verify`, `require`) labelled `runtime_validated` | done | semantics tests |
| Shapley attribution, exact ≤12 factors, sampled above, groups | done | unit tests + randomized efficiency property |
| Effect permissions per world (fs, random, clock) | done | semantics tests |
| Reuse of ancestor results; function-result cache with epoch invalidation | done | semantics tests via `stats` |
| Semantic world ids (FNV-1a 64) | done | semantics test |
| Static check (`aevora check`): undefined names, parent worlds | done | 2 unit tests |
| CLI: run, check, explain, world list, world compare, repl, version, help | done | manual runs; no automated CLI tests yet |
| Examples (6) | run in tests | `tests/examples.rs` |
| Benchmarks | measured once | `examples/bench.rs`, BENCHMARKS.md |

Totals at last run: 47 tests passing, 0 failing; `cargo clippy --all-targets`
reports no warnings; no `unsafe` code.

## Build

    export PATH="$HOME/.cargo/bin:$PATH"
    export CARGO_TARGET_DIR="C:/Users/faroo/AppData/Local/aevora-target"   # outside OneDrive
    cargo test
    $CARGO_TARGET_DIR/debug/aevora.exe run examples/mvp_profit.aev
    cargo run --release -p aevora-runtime --example bench

Toolchain: rustup stable-x86_64-pc-windows-gnu (rustc 1.100.1), with rustfmt and clippy.

## Backlog, in priority order

1. Choose and clear a new name (AEVORA is a registered USPTO mark in
   classes 26 and 8, plus a pending application); also check crates.io,
   PyPI, npm and domains.
2. Automated CLI tests (exit codes, `--evidence` file, `world list/compare`).
3. Static checks for compare targets and world names.
4. World algebra still missing: `merge`, `stability`, `publish`, replay
   against an evidence file (see WORLD_ALGEBRA.md §9).
5. Literature survey of scenario-modelling DSLs before any novelty claim
   (NOVELTY_ASSESSMENT.md).
6. Static types and effect rows (TYPE_SYSTEM.md).

## Blocked / needs the owner

- Publishing (crates.io, GitHub) needs the owner's decision and a cleared name.

## Known limits

- Contracts are validated at run time only; nothing is proven.
- Attribution decomposes a program's change; it is not causal inference.
- Semantic ids use a non-cryptographic hash.
- Self-capturing closures leak through `Rc` cycles (ADR 0002).
- No run-time or memory limit for top-level loops.
