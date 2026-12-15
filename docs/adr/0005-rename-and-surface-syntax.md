# ADR 0005: Rename to Weltra and adopt an indentation-based surface syntax

Status: accepted, 2026-12-16

## Context

The 0.1 name, Aevora, matches registered USPTO marks. The owner asked for a
language with "its own writing style like Python, R and SQL", started from
scratch. The 0.1 runtime (worlds, evidence, attribution, reuse) is tested
and its semantics are what the project is about.

## Decision

- Rename the project, crates, binary and evidence key to **Weltra**; files
  use `.wlt`. Name checks are recorded in RESEARCH_AND_PRIOR_ART.md.
- Replace the brace syntax with a new surface: indentation blocks, SQL-style
  queries, units after numbers, `+-` for uncertainty, `with` and `at` for
  world derivation and evaluation, `do` for interventions.
- Keep the runtime core. "From scratch" is applied to the language people
  write and read (lexer, parser, printer, examples, docs), not to the
  evaluation model, which would otherwise have to be re-validated.

## Consequences

- 0.1 programs do not parse. There is no migration tool; the examples were
  rewritten by hand.
- Layout makes the lexer two-pass (tokens, then layout). Contextual words
  (`show`, `bundle`, `sensitivity`, `across`, `to`, `then`) stay ordinary
  names elsewhere, which keeps the reserved-word list short.
- A number followed by a name is a quantity, so `3 x` is "3 of unit x", not a
  syntax error. Keywords and the contextual words above are excluded.
