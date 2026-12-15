# Roadmap

No dates are promised. Items move to IMPLEMENTATION_STATUS.md when done and tested.

## 0.2 — consolidate the core
- Choose and clear a new project name (trademark conflict on AEVORA).
- Static check: arity of `compare` targets, unknown world names in `compare`.
- `world list --json`, `explain --world`.
- Golden-output tests for every CLI command.
- Fuzzing the parser (cargo-fuzz) once a dependency policy allows it.

## 0.3 — the rest of the world algebra
- `merge a, b` with explicit conflict reporting.
- `stability t in w over {x: ±10%}` — sensitivity of a result to perturbed inputs.
- `publish w to "file"` — serialise a world's definitions and semantic id.
- Replay: run a program against an evidence file and report differences.

## 0.4 — types
- Static types with inference; world types as records; override type
  preservation; effect rows (see TYPE_SYSTEM.md).

## Later
- Persistent content-addressed cache keyed by semantic ids.
- Data connectors beyond CSV (with explicit capabilities).
- Language server (diagnostics, hover showing a value's evidence).
- Bytecode interpreter if benchmarks show the tree walker is the bottleneck.
- Literature survey of scenario-modelling DSLs to settle the novelty question.
