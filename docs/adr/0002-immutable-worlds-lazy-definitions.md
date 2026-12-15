# ADR 0002: Immutable worlds of lazy definitions

Status: accepted (2026-12-16)

## Context
Scenario computations need a child scenario to change a few inputs and have
everything that depends on them follow, without touching the parent. Warth et
al.'s Worlds scope mutable state with sprout/commit; spreadsheets re-evaluate
formulas against changed cells.

## Decision
A world is an immutable map from names to definitions (lazy expressions or
pinned values) plus a parent. A definition inherited from an ancestor is
evaluated against the *asking* world's definitions. A self-reference reads the
overridden parent definition. `intervene` pins a value computed in the parent.
There is no commit or mutation of worlds.

## Consequences
- Parent immutability holds by construction and is tested.
- Results can be cached per (world, name) and reused across worlds when
  recorded dependencies resolve to the same definitions.
- Closures stored in global scope can form `Rc` cycles; these leak until
  process exit. Acceptable for a short-lived interpreter.
- `merge` needs its own conflict semantics (future work).
