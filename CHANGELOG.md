# Changelog

## 0.1.0 — unreleased

First working prototype.

- Lexer, parser and diagnostics with coded errors and hints.
- Tree-walking interpreter: ints, floats, strings, lists, records, closures,
  control flow, pipe operator.
- Worlds: `world`, `extends`, `fork`, `intervene`, `assume`, `allow`, `asof`,
  `seed`; lazy per-world definitions with super references; metrics and groups.
- `compare` with changed-input reporting; `explain`; `explain change` with exact
  and sampled Shapley attribution.
- Evidence recording (`track`) and JSON export.
- Runtime contracts: `assume`, `verify`, `require`.
- Per-world effect permissions for file access, randomness and time.
- Reuse of ancestor results for unchanged dependencies; function result cache.
- CLI: `run`, `check`, `explain`, `world list`, `world compare`, `repl`.
- Tests, examples with synthetic data, benchmark harness.
