# ADR 0007: Freeze the language for 1.0

Status: accepted, 2026-12-20

## Context

The 0.6 roadmap items are done or deferred with measurements, and the owner
asked to start the 1.0 work. A 1.0 is a promise of stability, not a claim of
maturity: the implementation is still a tree-walking interpreter with no
outside users.

## Decision

- Publish the promise in COMPATIBILITY.md and mark the specification frozen.
- Release as 1.0.0-rc.1 first. The final 1.0.0 follows once the repository is
  public and has been read by people other than its author, so that a design
  problem found then can still be fixed without breaking the promise.
- Use the existing golden outputs as the compatibility record.

## Consequences

- Every later change to the language is either an addition the promise
  allows or a listed bug fix.
- Sampling results are promised only on one platform, because they use the
  platform's `ln` and `cos`.
