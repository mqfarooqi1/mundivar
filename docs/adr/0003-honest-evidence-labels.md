# ADR 0003: Evidence labels state what is known, and how

Status: accepted (2026-12-16)

## Context
A language that reports explanations can mislead if it presents inferences as
observations, attribution as causation, or runtime checks as proofs.

## Decision
- Evidence JSON separates `recorded` (observed during evaluation) from
  `inferred` (derived by comparing recordings) data.
- Contract outcomes are `runtime_validated` or `violated`, with
  `"proof": "none: checked by evaluation at run time, not proven"`.
- Attribution output names its method (exact or sampled, with seed and standard
  error) and carries `"causal_claim": false` plus a printed note.

## Consequences
Output is more verbose, but no statement the runtime prints exceeds what it
can support. Adding a stronger label (e.g. `proven`) requires a mechanism that
justifies it.
