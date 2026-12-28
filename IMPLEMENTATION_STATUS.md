# Implementation status

Last updated: 2026-12-16. This file is the hand-off point between development
sessions: read it first.

## Working and tested (1.0.0-rc.5)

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
| Evidence v2 (seed, source hash), `mundivar replay` | done | CLI test |
| Contracts labelled `runtime_validated` | done | semantics tests |
| Effect permissions per world | done | semantics tests |
| Reuse of ancestor results; function-result cache | done | semantics tests via `stats` |
| Static check (`mundivar check`): names, world names, compared-function parameters | done | unit tests + CLI test |
| Static unit inference per world (W0210/W0211/W0216) | done | 4 unit tests; a test runs each warned program and checks the predicted runtime error; every example must pass with no findings |
| Unit definitions (`unit km = 1000 m`), `as` conversion, `show … in km` | done | semantics + parser tests |
| `publish w to "f"` / `load_world(path[, trust])` with per-world semantic id check (E0720–E0725) | done | round-trip test (identical results and samples), refusal tests; JSON parser unit test; span re-parse test; every example expression must round-trip through the printer |
| Unit inference through block functions and top-level lambdas | done | check unit test; static/runtime agreement test |
| Unit inference through lists and `map`/`filter`/`reduce` | done | check unit test; static/runtime agreement cases |
| Declared function units `fn f(d: km) -> [km/h]` (E0217, W0217) | done | parser, semantics and check tests; static/runtime agreement cases; used in `units_and_uncertainty.mdv` |
| Unit variables `fn add(a: 'u, b: 'u) -> 'u` (E0111, E0217, W0217) | done | solver unit test; parser, semantics and check tests; static/runtime agreement cases |
| Unit-variable bodies checked once for all units (W0219) | done | check unit test |
| Static effect check of world definitions through functions, world-held functions, metrics, and top-level `e at w`, `w.m`, `compare`, `explain`, `sensitivity` (W0601, W0602) | done | check unit test; static/runtime agreement cases; example with `# expect-check` |
| Static check of certain type errors: conditions, loops, operators on numbers, strings and lists (W0203–W0206) | done | check unit test; static/runtime agreement cases |
| World types: an override keeps the type and unit it replaces (W0313) | done | check unit tests |
| Effect declarations on functions: `uses`, enforced at run time (E0604) and checked statically (W0604) | done | parser test; check unit test; static/runtime agreement cases |
| `mundivar fmt`: canonical layout keeping comments and literals, re-parsed to the same program before writing | done | formatter unit tests; every example, fixture and site sample formats idempotently and prints the same; examples must stay formatted |
| `mundivar doc`: Markdown page per program (worlds and their changes, functions with inferred units and effects, metrics, questions, checks, warnings), comments as descriptions; nothing is run | done | doc unit tests; golden page for every example |
| `mundivar lsp`: language server (full sync; diagnostics from parse and check, hover with values computed with file access off, definition, document symbols, formatting; UTF-16 positions) and a TextMate grammar | done | scripted LSP sessions in-process, position and grammar-keyword tests; binary checked over a pipe; VS Code wrapper not run inside VS Code |
| Static types: gradual Hindley–Milner inference with type variables and row records, in signatures, hover and `mundivar doc` | done (no warnings from it yet) | type unit tests; every example, fixture and site-sample definition checked against `type()` at run time (192 definitions, 27 list elements) |
| Static arity check of calls to named functions and builtins (W0321) | done | check unit test; static/runtime agreement cases; table-versus-runtime test for every builtin |
| Unit signatures inferred for functions (`mundivar check --signatures`) | done | check unit tests (signatures, equation solver) |
| Guide website `site/` (overview, tutorial, playground, writing style, reference, AI agents page, roadmap, `llms.txt`, search) | done | `tests/site.rs` runs every sample with an output and parses every other, checks links between pages and that `generated.js` is current |
| Playground: `crates/mundivar-web`, the runtime as WebAssembly (run, check with types, format, doc) | done | unit tests on the host; checked by hand in a browser (run, live checks, 5 s stop, format, document) |
| Fixes in findings (`check --fix`, JSON, LSP quick fixes, `mundivar_fix`, playground) | done | each fix clears its finding and the program still runs; ties and other units get no fix; JSON positions; LSP code actions by line |
| `mundivar mcp` (MCP server; host-denied effects, E0605) | done | protocol tests (initialize, notifications, tools/list, every tool, errors, file denial, step limit) and a process test of the binary |
| Variance-based sensitivity (`by variance`, E0506) | done | semantics tests against known indices (sum: 20%/80%; product: 0%), source selection, `correlate` inputs, E0506 |
| Correlated inputs (`correlate`, `corr`) | done | semantics tests: values kept, rank correlation within 0.05 of the target for six targets, units, errors; a check/run agreement case |
| Step limit (E0331, `--max-steps`), `mundivar check --json`, `load_json` | done | semantics tests for the limit and `load_json`; golden CLI outputs for `--json` and `--max-steps` |
| CLI: run, check, explain, replay, world list (text and `--json`)/compare, repl | done | 6 CLI integration tests; golden test recording stdout, stderr and exit code of every command on every example (`MUNDIVAR_BLESS=1` to accept changes) |
| Examples (10) | run in tests | `tests/examples.rs` |
| Benchmarks | measured | BENCHMARKS.md |

Totals at last run: 197 tests passing, 0 failing; `cargo clippy --all-targets`
reports no warnings; `cargo fmt` clean; no `unsafe` code.

Platforms: the CI workflow passed on 1ca7df0 (run 51599972496, 2026-12-25):
every test on Linux, macOS and Windows, every test with Rust 1.75, and the
playground build. The release workflow
passed when started by hand on a5303c7 (run 51695312714, nothing published):
five archives, `mundivar.exe` needs only DLLs that Windows includes, and it runs
every example as expected. After the rename to Mundivar both
workflows passed on d6a6b6d (CI run 51861013434, release run 51861016209).
v1.0.0-rc.1 was published as a pre-release on 2026-12-27 from release run
52037693373, after its five archives were checked while still a draft. The
Intel macOS program has been built but never run. v1.0.0-rc.2 replaced it the
same day (release run 52088882343, checked the same way), with fixes for wrong
`compare` explanations and for data changed on loading. v1.0.0-rc.3 replaced
both on 2026-12-28 (release run 52116695370, checked the same way), because
they could print a wrong value; see CHANGELOG.md. Its Intel macOS program ran
the acceptance example on an Intel Mac; the full tests do not run there.
v1.0.0-rc.4 replaced it the same day (release run 52130199880, checked the same
way), because `sensitivity` left out inputs set at the top level. v1.0.0-rc.5
replaced that one on 2026-12-28 (release run 52197172058, checked the same way),
because of faults in file permissions; see CHANGELOG.md.

Two scripts compare the program with separate Python models of the rules, on
random programs: `scripts/model_worlds.py` and `scripts/model_values.py`. On
2026-12-28 they agreed on 2,200 and 2,500 programs. They do not cover
`by variance`, publishing or effects.

## Build

    cargo test
    cargo run -p mundivar-cli -- run examples/mvp_profit.mdv
    cargo run --release -p mundivar-runtime --example bench

Toolchain: rustup stable (rustc 1.100.1 at the last run; 1.75.0, the declared
minimum, also builds it and passes every test), with rustfmt and
clippy. If the checkout sits in a folder that a sync client watches, point
`CARGO_TARGET_DIR` outside it.

## Backlog, in priority order

1. Base types with inference (0.4); effect annotations on `fn` and effects of function
   values; inferred unit signatures for functions that declare none.

## Blocked / needs the owner

- Publishing (crates.io, GitHub, a domain) needs the owner's decision. The
  name checks in RESEARCH_AND_PRIOR_ART.md are searches, not legal clearance.

## Known limits

- Contracts are validated at run time only; nothing is proven.
- Attribution decomposes a program's change; it is not causal inference.
- Static unit warnings are designed to predict runtime errors exactly and are
  tested that way, but not proven; units the checker cannot know are skipped.
- A `unit` must be defined before quantities that use it are created.
- A loaded world's `requires` check is by name only: a loading program that
  defines a required function differently gets different results under an
  equal semantic id. The id check uses FNV-1a, which a deliberate forger can
  recompute.
- Uncertain inputs are independent unless shared by inheritance; there is no
  way yet to declare correlation.
- Monte Carlo summaries carry sampling error (2,000 samples); displayed
  digits are rounded but not error-bounded.
- Semantic ids use a non-cryptographic hash.
- Self-capturing closures leak through `Rc` cycles (ADR 0002).
- No run-time or memory limit for top-level loops.
