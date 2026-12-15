# Aevora

Aevora is an experimental programming language for "what if" computation.
Programs declare **worlds** (named sets of definitions), derive new worlds from
old ones, evaluate the same code in each, and report **what changed and why**,
with a machine-readable record of the evidence behind each result.

Status: **v0.1, research prototype.** A tree-walking interpreter written in Rust
with no third-party dependencies. Not for production use. See
[IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md) for exactly what works.

> **Name.** "AEVORA" is a registered trademark in unrelated product classes
> at the USPTO (see [RESEARCH_AND_PRIOR_ART.md](RESEARCH_AND_PRIOR_ART.md#naming)).
> The project name is provisional and should be reviewed before any public release.

## A first program

```
world baseline { price = 100  quantity = 20  cost = 1200 }
world expansion extends baseline { quantity = 30 }
fn profit(price, quantity, cost) { return price * quantity - cost }
compare profit across { baseline, expansion }
```

```
$ aevora run examples/mvp_profit.aev
World: baseline
Profit: 800

World: expansion
Profit: 1800

Change: +1000

Changed input:
    quantity: 20 -> 30
```

`expansion` inherits `price` and `cost` from `baseline`; `baseline` itself is
never modified. `profit`'s parameters are filled from each world's definitions
of the same names. The comparison lists only inputs the result actually read.

## What the language does

- **Worlds** with inheritance (`extends`), anonymous derivation (`fork`),
  do-style **interventions** (`intervene x = v`), world-local assumptions,
  permissions (`allow fs_read`), a fixed time (`asof`) and a random seed (`seed`).
- **Lazy, spreadsheet-like definitions**: `total = base * 2` is re-evaluated in
  each world that reads it, against that world's `base`.
- **Comparison and attribution**: `compare` reports values and changed inputs;
  `explain change m between a and b` splits a change into Shapley contributions
  of the changed definitions (exact up to 12 factors, sampled above). This is
  attribution over a program, **not** causal inference about the real world.
- **Evidence**: `track e` records the reads, definitions, worlds, effects,
  checks and data sources behind a value; `explain` prints it; `aevora run
  --evidence out.json` writes every record as JSON.
- **Contracts**: `assume` (per world), `verify` and `require`. Each is checked
  by evaluation when it runs and reported as `runtime_validated` or
  `violated` — never as proven.
- **Effect isolation**: inside a world, file access, randomness and the clock
  are refused unless the world grants them, so a hypothetical cannot touch
  the real filesystem by accident.
- **Reuse**: a child world reuses its parent's cached results for every
  definition whose inputs it did not change.

## Build and run

Requires a Rust toolchain (1.75 or newer).

```
cargo build --release
cargo test
target/release/aevora run examples/counterfactual_tax.aev
```

| Command | Purpose |
|---|---|
| `aevora run <file> [--evidence out.json] [--stats] [--seed n]` | run a program |
| `aevora check <file>` | parse and run static checks without executing |
| `aevora explain <file>` | run, print the evidence log as JSON |
| `aevora world list <file>` | list declared worlds with parent and semantic id |
| `aevora world compare <file> <a> <b>` | show differing definitions |
| `aevora repl` | interactive session |

## Examples

| File | Shows |
|---|---|
| `examples/mvp_profit.aev` | the acceptance example above |
| `examples/counterfactual_tax.aev` | `fork`, derived values, `intervene` |
| `examples/dashboard_metric.aev` | CSV input, metrics, Shapley attribution |
| `examples/contracts.aev` | assumptions, `verify`, `require`; ends in a deliberate failure |
| `examples/effects_isolation.aev` | seeded randomness; a refused file write |
| `examples/evidence.aev` | `track`, `explain`, attribution |

All data in the examples is synthetic.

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
