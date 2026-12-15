# Architecture

```
crates/
  aevora-syntax/    lexer → parser → AST, canonical printer, diagnostics
  aevora-runtime/   interpreter, worlds, evidence, attribution, builtins, static check
  aevora-cli/       the `aevora` binary
examples/           runnable programs (+ synthetic data)
```

No third-party crates are used.

## Syntax crate

- `lexer.rs` — tokens with a `nl_before` flag (statements end at newlines).
- `parser.rs` — hand-written recursive descent with precedence climbing;
  nesting depth limited to 64 to turn adversarial input into E0104 rather than
  a stack overflow.
- `printer.rs` — canonical text of expressions. This text, not source
  formatting, feeds semantic world ids, so whitespace and comments do not change
  a world's identity.
- `diag.rs` — `Diagnostic { code, message, span, hint, warning }` and a
  rustc-style renderer.

## Runtime crate

| Module | Role |
|---|---|
| `value.rs` | `Value` (reference-counted, immutable), scopes, world frames |
| `interp.rs` | statements, expressions, world lookup and caching, compare, explain, contracts |
| `evidence.rs` | the `Recorder` stack and `Evidence` records |
| `attribution.rs` | exact and sampled Shapley values over a coalition function |
| `builtins.rs` | builtin functions and the effect policy |
| `check.rs` | static checks for `aevora check` |
| `json.rs` | a small JSON value and printer for evidence output |
| `hash.rs` | FNV-1a 64-bit hashing for semantic ids and source fingerprints |

### Evaluation of a world definition

`eval_slot(world, name, start)`:

1. If cached for `(world, name, start)`, return it (`cache hits`).
2. Else try **inherited reuse**: find an ancestor's cached result whose recorded
   dependencies resolve to the same definitions from this world, and which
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

`explain change` creates hidden worlds (`origin = "hybrid"`) whose parent is
the "from" world and whose definitions are the selected factors **pinned as
values** computed in their source world. Hybrids are excluded from
`world list`.

## CLI crate

Argument parsing by hand; each command parses, runs on a thread with a
256 MiB stack (evaluation is recursive), and renders diagnostics with the
source. The REPL keeps one interpreter and reads until brackets balance.

## Decisions

Recorded as ADRs in [docs/adr](docs/adr).

## Known limitations

- Closures that capture an environment containing themselves form `Rc`
  cycles and are not freed until the process exits. Acceptable for a
  short-lived interpreter; noted in ADR 0002.
- The interpreter is a tree walker; no bytecode, no JIT.
