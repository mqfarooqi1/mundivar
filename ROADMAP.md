# Roadmap

No dates are promised. Items move to IMPLEMENTATION_STATUS.md when done and tested.

## 0.3 — checks before running
- Infer unit signatures for functions that declare none (TYPE_SYSTEM.md).

## 0.4 — types
- Static types with inference; world types as records; override type and
  unit preservation; effect rows (the static effect check of world
  definitions is done; effect annotations and effects of function values
  are not).

## Later
- Correlated uncertain inputs (shared sample streams declared explicitly).
- Global sensitivity (variance-based) beside the one-at-a-time table.
- Persistent content-addressed cache keyed by semantic ids.
- Data connectors beyond CSV, each behind a capability.
- Language server: diagnostics, hover showing a value's evidence.
- Bytecode interpreter if benchmarks show the tree walker is the bottleneck.
- Extend the literature survey to the tools it skipped (@RISK, Crystal Ball,
  Excel scenarios, Modelica, stochastic programming) and run Analytica and
  Vensim on Weltra's examples rather than reading their documentation
  (RESEARCH_AND_PRIOR_ART.md §17).
