# ADR 0001: A tree-walking interpreter in Rust, no dependencies

Status: accepted (2026-12-16)

## Context
The first goal is a small, correct, explainable core whose behaviour is easy to
test and audit. Performance is secondary. The project must run offline and be
easy to review.

## Decision
Implement Mundivar as a tree-walking interpreter in Rust, split into syntax,
runtime and CLI crates, with no third-party crates. JSON output, hashing and
CSV parsing are small in-tree modules.

## Consequences
- Easy to read and reason about; every behaviour is in this repository.
- Slower than a bytecode VM (see BENCHMARKS.md); revisit if that matters.
- Recursion depth is bounded by explicit limits plus a 256 MiB interpreter
  thread stack.
- Hand-written JSON and CSV support only what the project needs.
