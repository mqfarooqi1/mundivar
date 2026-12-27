# Mundivar

Mundivar is an experimental programming language for "what if" computation.
Programs declare **worlds** (named sets of definitions), derive new worlds
from old ones, evaluate the same code in each, and report **what changed and
why**, with a machine-readable record of the evidence behind each result.

**Website, guide and playground:** <https://mqfarooqi1.github.io/mundivar/>

It reads like Python, queries like SQL, and treats units and uncertainty as
part of arithmetic:

```
world baseline:
    price = 100 usd
    unit_cost = 55 usd
    demand = 20_000 +- 3_000          # uncertain: 2,000 samples
    fixed_cost = 600_000 usd
    profit = (price - unit_cost) * demand - fixed_cost

world discount from baseline:
    price = 90 usd
    demand = 24_000 +- 4_000

compare profit across baseline, discount
show "P(discount loses money) = {prob(discount.profit < 0 usd)}"
sensitivity profit in baseline by 10%
```

Status: **1.0.0-rc.2, release candidate.** The language is frozen; what
programs can rely on across 1.x is in [COMPATIBILITY.md](COMPATIBILITY.md).
The implementation is a tree-walking interpreter in Rust with no third-party
dependencies, and has not yet had users outside the project. See
[IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md) for exactly what works.

The name is from Latin *mundi* (of the world) and *vary*; see
[RESEARCH_AND_PRIOR_ART.md](RESEARCH_AND_PRIOR_ART.md#naming) for the checks
done before choosing it.

## The acceptance example

```
world baseline:
    price = 100
    quantity = 20
    cost = 1200

world expansion from baseline:
    quantity = 30

fn profit(price, quantity, cost) = price * quantity - cost

compare profit across baseline, expansion
```

```
$ mundivar run examples/mvp_profit.mdv
World: baseline
Profit: 800

World: expansion
Profit: 1800

Change: +1000

Changed input:
    quantity: 20 -> 30
```

`expansion` inherits `price` and `cost`; `baseline` itself never changes.
The comparison lists only inputs the result actually read.

## What the language does

- **Worlds**: `world b from a:`, one-line derivation `a with x = 1`, `do x = v`
  interventions, `merge(a, b)` with conflict detection, world-local
  assumptions, permissions (`allow fs_read`), a fixed time (`asof`) and seed.
- **Spreadsheet-like definitions**: `total = base * 2` is re-evaluated in each
  world against that world's `base`; unchanged results are reused, not recomputed.
- **Units**: `100 usd`, `9.8 [m/s^2]`; adding `usd` to `eur` or to a plain
  number is an error; `*` and `/` combine units; `unit km = 1000 m` relates
  units, `d as km` converts and `show d in km` displays;
  `fn speed(d: km, t: h) -> [km/h]` declares the units a function takes and
  returns, and `fn add(a: 'u, b: 'u) -> 'u` relates them without fixing them. `mundivar check` looks for unit mismatches
  in every world before the program runs (values read from files are checked
  only when the program runs).
- **Uncertainty**: `20_000 +- 3_000`, `uniform(1, 2)`, … propagate through
  arithmetic as samples, reproducibly; comparisons give probabilities;
  inherited inputs share samples across worlds (common random numbers).
- **Queries**: `from rows where … group by … select … order by … limit …`
  as an ordinary expression.
- **Explanation**: `compare` reports changed inputs; `explain t from a to b`
  splits a change into Shapley contributions; `sensitivity` ranks inputs by
  swing, or with `by variance` by their share of an uncertain result's spread. Attribution is over the program, **not** causal inference.
- **Evidence**: `track`, `explain`, `--evidence out.json`, and
  `mundivar replay` to check a run is reproduced exactly.
- **Publishing**: `publish plan to "plan.json"` writes a world and its
  ancestors; `load_world("plan.json")` rebuilds them in another program,
  checks every semantic id, and gives identical results, samples included.
- **Contracts**: `assume`, `verify`, `require`, reported as
  `runtime_validated` or `violated`, never as proven.
- **Effect isolation**: inside a world, file access, randomness and the clock
  are refused unless the world grants them.

## Install, build and run

Download the archive for your system from the
[releases page](https://github.com/mqfarooqi1/mundivar/releases), or, with
Rust 1.75 or later:

```
cargo install --git https://github.com/mqfarooqi1/mundivar mundivar-cli
mundivar run examples/units_and_uncertainty.mdv
```

or from a checkout:

```
cargo build --release
cargo test
target/release/mundivar run examples/units_and_uncertainty.mdv
```

A release archive holds the `mundivar` program, the licences and the examples;
unpack it and run the program from any folder. `SHA256SUMS.txt` on the same
page has the checksums. The programs are not code-signed, so Windows and macOS
warn the first time one is opened.

| System | Needs |
|---|---|
| Windows, x86-64 | nothing else to install |
| Linux, x86-64 or ARM64 | glibc 2.34 or later (Ubuntu 22.04, Debian 12, RHEL 9 or newer) |
| macOS, Apple silicon | macOS 11 or later |
| macOS, Intel | macOS 10.12 or later |

The macOS programs are not notarised by Apple, so macOS may refuse to open a
downloaded one; `xattr -d com.apple.quarantine mundivar` allows it. On an older
Linux, build from source.

| Command | Purpose |
|---|---|
| `mundivar run <file> [--evidence out.json] [--stats] [--seed n]` | run a program |
| `mundivar mcp [--allow-read] [--allow-write]` | Model Context Protocol server for AI agents on standard input and output: tools to read the language guide, check, fix, run, format and document a program; file access is off unless allowed (E0605) |
| `mundivar lsp` | language server for editors on standard input and output: errors and warnings as you type, hover with each world's definition and value, go to definition, outline, formatting; setup for VS Code, Neovim and Helix in [`editors/`](editors/README.md) |
| `mundivar doc <file> [-o <out.md>]` | a Markdown page describing the program without running it: its worlds and what each changes, functions with inferred units and effects, the questions it asks, and what `check` finds; comments above a definition become its description |
| `mundivar fmt [--check] <file>...` | lay files out in the Mundivar style, in place, keeping comments; `--check` only lists files that would change |
| `mundivar check <file> [--signatures] [--json] [--fix]` | static checks without executing: undefined names, world names, argument counts, unit mismatches and effects per world; `--fix` applies the fixes offered for typos, missing `allow`/`seed`/`uses` entries and dropped units; `--signatures` prints each function's inferred types and units (`fn largest(xs: list[T]) -> T`, `fn speed(d: 'a, t: 'b) -> ['a/'b]`) |
| `mundivar explain <file>` | run, print the evidence log as JSON |
| `mundivar replay <file> <evidence.json>` | re-run and check the evidence is reproduced |
| `mundivar world list <file> [--json]` | list declared worlds with parent and semantic id; `--json` adds origin, line and each world's own definitions |
| `mundivar world compare <file> <a> <b>` | show differing definitions |
| `mundivar repl` | interactive session |

## Examples

| File | Shows |
|---|---|
| `examples/mvp_profit.mdv` | the acceptance example |
| `examples/units_and_uncertainty.mdv` | units, `+-`, probabilities, `sensitivity` |
| `examples/queries.mdv` | SQL-style queries over CSV data, `group by` |
| `examples/unread_input.mdv` | a changed input that the result does not read |
| `examples/merge_worlds.mdv` | combining independent changes with `merge` |
| `examples/counterfactual_tax.mdv` | `with`, derived values, `do`, interpolation |
| `examples/dashboard_metric.mdv` | CSV input, metrics, bundles, Shapley attribution |
| `examples/contracts.mdv` | assumptions, `verify`, `require`; ends in a deliberate failure |
| `examples/effects_isolation.mdv` | seeded randomness; a refused file write |
| `examples/evidence.mdv` | `track`, `explain`, attribution with units |

All data in the examples is synthetic.

## Guide website

`site/` is a static website: an overview whose example reruns as you change
it, a fourteen-chapter tutorial, a playground, the Mundivar writing style, a
reference, a page for AI agents (with `site/llms.txt`) and the roadmap. Search
any page with Ctrl K. Serve it with

```
python -m http.server 8417 --directory site
```

and open <http://127.0.0.1:8417>. The text pages also read opened straight
from disk; the playground is tested only when served.

The playground runs the real interpreter: `crates/mundivar-web` compiled to
WebAssembly, in a worker that stops a run after 5 seconds. Rebuild it with
`scripts/build-playground.sh` after changing the runtime (it needs
`rustup target add wasm32-unknown-unknown`).

`crates/mundivar-runtime/tests/site.rs` runs every sample that shows an output
and parses every other one, checks every link between pages, and checks that
`site/generated.js` (the search index and the playground's examples) is
current.

## Feedback wanted

This is a release candidate, and 1.0 will fix the language for a long time, so
now is the time to object. The most useful things to
[report](https://github.com/mqfarooqi1/mundivar/issues/new/choose):

- a program that gives a wrong result, or a message that misled you;
- something that was hard to write or to understand;
- a tool that already does what Mundivar presents as unusual.
  [The review guide](docs/OUTSIDE_REVIEW.md) has a small model to try in one.

## Documents

[VISION](VISION.md) · [LANGUAGE_SPECIFICATION](LANGUAGE_SPECIFICATION.md) ·
[WORLD_ALGEBRA](WORLD_ALGEBRA.md) · [TYPE_SYSTEM](TYPE_SYSTEM.md) ·
[ARCHITECTURE](ARCHITECTURE.md) · [SECURITY_MODEL](SECURITY_MODEL.md) ·
[RESEARCH_AND_PRIOR_ART](RESEARCH_AND_PRIOR_ART.md) ·
[NOVELTY_ASSESSMENT](NOVELTY_ASSESSMENT.md) · [BENCHMARKS](BENCHMARKS.md) ·
[ROADMAP](ROADMAP.md) · [IMPLEMENTATION_STATUS](IMPLEMENTATION_STATUS.md) ·
[CONTRIBUTING](CONTRIBUTING.md) · [docs/adr](docs/adr)

## License

Dual-licensed under MIT or Apache-2.0, at your option.
