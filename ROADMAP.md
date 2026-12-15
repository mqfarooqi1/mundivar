# Roadmap

No dates are promised. Items move to IMPLEMENTATION_STATUS.md when done and tested.

## 0.3 — checks before running
- Static units: infer and check units in `weltra check` (TYPE_SYSTEM.md).
- Static checks: arity of `compare` targets, unknown world names.
- Unit conversions with declared factors (`unit km = 1000 m`).
- `world list --json`, golden-output tests for every command.
- `publish w to "file"`: serialise a world's definitions and semantic id.

## 0.4 — types
- Static types with inference; world types as records; override type and
  unit preservation; effect rows.

## Later
- Correlated uncertain inputs (shared sample streams declared explicitly).
- Global sensitivity (variance-based) beside the one-at-a-time table.
- Persistent content-addressed cache keyed by semantic ids.
- Data connectors beyond CSV, each behind a capability.
- Language server: diagnostics, hover showing a value's evidence.
- Bytecode interpreter if benchmarks show the tree walker is the bottleneck.
- Literature survey of scenario-modelling and uncertainty languages to settle
  the novelty question (NOVELTY_ASSESSMENT.md).
