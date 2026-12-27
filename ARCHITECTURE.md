# Architecture

```
crates/
  mundivar-syntax/    lexer → parser → AST, canonical printer, diagnostics
  mundivar-runtime/   interpreter, worlds, evidence, attribution, builtins, static check
  mundivar-cli/       the `mundivar` binary
examples/           runnable programs (+ synthetic data)
```

No third-party crates are used.

## Syntax crate

- `lexer.rs` — two passes. `raw_tokens` produces tokens, each with a `glued`
  flag (no whitespace before it) and, at the start of a line, its indentation;
  it also turns `10%` into `0.1` and splits interpolated strings into literal
  parts and `{…}` holes. `layout` then inserts `Newline`, `Indent` and
  `Dedent`, ignoring line breaks inside brackets and after a trailing
  operator, and joining lines that start with a query clause. `lex_fragment`
  lexes an interpolation hole with spans shifted into the original file.
- `parser.rs` — hand-written recursive descent with precedence climbing.
  Units are parsed after number literals (a name, or a bracketed compound);
  contextual words (`show`, `bundle`, `sensitivity`, `across`, `to`, `then`…)
  are recognised by position. Nesting depth is limited to 32 to turn
  adversarial input into E0104 rather than a stack overflow.
- `printer.rs` — canonical text of expressions. This text, not source
  formatting, feeds semantic world ids, so whitespace and comments do not change
  a world's identity.
- `diag.rs` — `Diagnostic { code, message, span, hint, warning }` and a
  rustc-style renderer.

## Runtime crate

| Module | Role |
|---|---|
| `value.rs` | `Value` (reference-counted, immutable), scopes, world frames |
| `numeric.rs` | quantities with units, distributions as samples, seeding, summaries |
| `interp.rs` | statements, expressions, world lookup and caching, compare, explain, contracts |
| `evidence.rs` | the `Recorder` stack and `Evidence` records |
| `attribution.rs` | exact and sampled Shapley values over a coalition function |
| `builtins.rs` | builtin functions and the effect policy |
| `check.rs` | static checks for `mundivar check`: undefined names, world names, compared-function parameters, and unit inference (an abstract interpretation of world definitions with per-world memoisation) |
| `json.rs` | a small JSON value, printer and parser |
| `publish.rs` | `publish` and `load_world`: world chains to and from JSON, with spans kept so reloaded samples match, and per-world semantic id checks |
| `hash.rs` | FNV-1a 64-bit hashing for semantic ids and source fingerprints |

### Evaluation of a world definition

`eval_slot(world, name, start)`:

1. If cached for `(world, name, start)`, return it (`cache hits`).
2. Else try **inherited reuse**: find an ancestor's cached result whose recorded
   dependencies resolve to the same definitions from this world, whose names
   not found in a world are not found from this world either, and which
   performed no effects (`inherited reuses`).
3. Else detect cycles (an in-progress set; E0310).
4. Else push a `Recorder`, evaluate the definition in a scope whose world frame
   is this world, pop the recorder, cache value plus recorder, and merge the
   recorder into the caller's (`binding evaluations`).

### Recorders

Every evaluation that may need evidence runs under a `Recorder` that collects
dependencies `(world, name, start, defining world)`, reads with values,
effects, functions, checks, data sources and tracked inputs. Recorders merge
upward, so the recorder of a `compare` target contains everything the target
transitively read.

### Hybrid worlds for attribution

`explain … from … to` and `sensitivity` create hidden worlds (`origin = "hybrid"`) whose parent is
the "from" world and whose definitions are the selected factors **pinned as
values** computed in their source world. Hybrids are excluded from
`world list`.

## CLI crate

Argument parsing by hand; each command parses, runs on a thread with a
256 MiB stack (evaluation is recursive), and renders diagnostics with the
source. The REPL keeps one interpreter and reads until brackets balance and,
after a line ending in `:`, until a blank line. `replay` re-runs a program
with the seed recorded in an evidence file and compares the evidence line by
line.

### Quantities and distributions

`binop` handles plain values; when either side is a quantity or a
distribution it hands over to `numeric::binop`, which strips units, applies
the unit rule, recurses on the magnitudes (which may be distributions) and
re-attaches the result unit. Distribution arithmetic is a loop over the two
sample vectors with scalars broadcast. A distribution's samples come from a
SplitMix-style generator seeded by `(program seed, line and column of the
creating expression, its kind)`; line and column rather than byte offsets,
so CRLF and LF checkouts give the same samples, so the same source expression yields the same
samples in every world and every run.

## Decisions

Recorded as ADRs in [docs/adr](docs/adr).

## Known limitations

- Closures that capture an environment containing themselves form `Rc`
  cycles and are not freed until the process exits. Acceptable for a
  short-lived interpreter; noted in ADR 0002.
- The interpreter is a tree walker; no bytecode, no JIT.
