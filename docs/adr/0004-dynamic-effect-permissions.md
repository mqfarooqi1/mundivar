# ADR 0004: Effects are permitted per world, checked at run time

Status: accepted (2026-12-16)

## Context
Evaluating a hypothetical should not write files, consume real time or
unseeded randomness by accident. A static effect system is the long-term
answer but needs a type system first.

## Decision
Each effectful builtin checks the innermost world being evaluated: file access
needs `allow fs_read` / `allow fs_write`, randomness needs `seed`, and `now()`
returns `asof`. Top-level code is unrestricted. Effects are recorded in
evidence, and effectful results are not reused across worlds.

## Consequences
Violations are found when the line runs (E0601/E0602), not before. The
roadmap moves this to static effect rows once types exist.
