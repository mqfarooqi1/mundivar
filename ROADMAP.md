# Roadmap: the road to Mundivar 1.0

No dates are promised. Items move to IMPLEMENTATION_STATUS.md when done and
tested. The roadmap ends at **1.0**: after it, work is maintenance and
features added under the compatibility promise below, not a new design.

## Where it ends: what 1.0 means

Mundivar 1.0 is done when all of these hold:

1. **A frozen language.** LANGUAGE_SPECIFICATION.md is versioned 1.0; every
   section has tests; programs that run under 1.0 keep running under every
   1.x release (a removed or changed feature waits for 2.0).
2. **Checked before it runs.** `mundivar check` catches unit, effect, arity and
   type mistakes in every world, and every warning still predicts a real
   run-time error (tested, not proven). *Status: done, with two warnings that
   are rules rather than predictions: W0219 (a signature that holds for only
   some units) and W0313 (an override that changes a definition's type).
   Every other warning has a case in `static_warnings_match_runtime_errors`.*
3. **A style you can enforce.** `mundivar fmt` rewrites any program into the
   Mundivar layout, keeping comments, so the house style is a tool, not a
   preference.
4. **Tools people expect.** A language server (errors as you type, hover that
   shows a value's evidence and which world it came from), and syntax
   highlighting for at least one editor. *Status: done. Hover shows each world's
   definition, inferred type, comments and computed value; the server runs
   the document for this with file access off and a step limit. It shows a
   value's world, not its full evidence log, which `mundivar explain` gives.*
5. **Real models.** Correlated uncertain inputs, variance-based sensitivity,
   CSV and JSON data behind capabilities, and a cache that skips unchanged
   worlds across runs. *Status: done except the cache across runs, which is
   deferred because the largest example runs in about 120 ms (see 0.6
   below).*
6. **A guide anyone can follow.** The website in `site/` covers every
   feature, and every code sample on it is run by the test-suite, so the
   guide cannot drift from the language.
7. **Release builds.** Binaries for Windows, macOS and Linux, and a public
   repository. Going public needs the owner's go-ahead. The name was checked in
   the trademark registers, which is not legal clearance. *Status: ready.
   The release workflow builds Windows, macOS and Linux archives into a draft
   release on a version tag (RELEASING.md); no tag has been pushed,
   because the owner has not yet decided to go public. `cargo install --git`
   works today.*
8. **Honest claims, reviewed.** NOVELTY_ASSESSMENT.md is re-done after the
   tools in RESEARCH_AND_PRIOR_ART.md §17 have been run, not just read about,
   and an outside reviewer has read it. *Status: open. An internal pass on
   2026-12-20 checked the claims in the README, the site and these documents
   against the tests and corrected the ones that overstated.*

## 0.3 — checked before it runs
- ~~Static arity check~~ (done: W0321 predicts E0321).
- ~~Infer unit signatures for functions that declare none~~ (done:
  `mundivar check --signatures`).
- ~~Effects of functions held in worlds, metrics, `e at w`, `compare`,
  `sensitivity`~~ (done); functions stored in lists or records remain.

## 0.4 — types
- ~~First slice: certain type errors~~ (done: W0203–W0207 and W0322–W0324
  predict the errors with the same numbers).
- ~~Base types with inference (`int float bool str none list[T] record{…}
  fn(T…) -> U`), records as rows~~ (done as gradual inference: one `num`
  type for every number, `any` where a value can hold different types;
  shown in signatures, hover and `mundivar doc`, checked against run-time
  types on every example; no new warnings yet). Next: warnings from inferred
  types, and `int`/`float` kept apart.
- ~~World types: a world's type is the record of its definitions; an override
  must keep the overridden type and unit~~ (done: W0313).
- ~~Effect annotations on `fn`, checked against the body~~ (done: `uses`,
  E0604 at run time, W0604 in `mundivar check`).

## 0.5 — the style as a tool
- ~~`mundivar fmt`, comment-preserving, idempotent, tested on every example and
  every site sample~~ (done; the examples are kept formatted by a test).
- ~~Language server and editor highlighting~~ (done: `mundivar lsp` with
  diagnostics, hover, go to definition, outline and formatting; a TextMate
  grammar and a VS Code extension folder, not published). Hover shows
  definitions, not computed values or their evidence: that needs running
  the program and is left for later.
- ~~`mundivar doc`: a page per program listing its worlds, what each changes, and
  the questions (`compare`, `explain`, `sensitivity`) it asks~~ (done; golden
  pages for every example).

## 0.6 — real models
- ~~Correlated uncertain inputs~~ (done: `correlate(x, y, rho)` and `corr`,
  rank correlation by the Iman–Conover method).
- ~~Global sensitivity (variance-based)~~ (done: `sensitivity t in w by variance`,
  first-order indices from the existing samples).
- ~~JSON data~~ (done: `load_json`, behind `fs_read`); further connectors, each behind a capability.
- Persistent content-addressed cache keyed by semantic ids. **Deferred
  (2026-12-20):** the largest benchmark case runs in about 120 ms and the
  examples in a few milliseconds (BENCHMARKS.md), and the in-run cache already
  skips unchanged definitions. A cache across runs would also have to store
  each result's evidence and would miss whenever code moves, because samples
  are seeded by source position. Revisit when a real model takes seconds.
- Bytecode interpreter if benchmarks show the tree walker is the bottleneck.
  **Not needed yet**, by the same measurements.

## Agents
- ~~Model Context Protocol server~~ (done: `mundivar mcp`, tools only, file
  access off unless allowed).
- ~~Machine-applicable fixes in `mundivar check` findings~~ (done for W0301,
  W0601, W0604 and W0313: `--fix`, `--json`, editor quick fixes, the
  `mundivar_fix` MCP tool and the playground's Fix button). Others, such as a
  wrong argument count, have no single right edit and keep a hint.

## 1.0 — stable
- ~~Freeze the specification; compatibility promise for 1.x~~ (done in
  1.0.0-rc.1: COMPATIBILITY.md, ADR 0007).
- Release builds; public repository and website (owner's go-ahead).
- ~~Extend the literature survey to the tools it skipped~~ (done 2026-12-25:
  @RISK, Crystal Ball, Excel scenarios, Modelica, stochastic programming; it
  moved scenario inheritance to prior art).
- ~~Look at business planning products~~ (done 2026-12-25, §18: Valsight
  already splits scenario differences by assumption).
- Run Analytica, Vensim and Valsight on Mundivar's examples rather than reading
  their documentation (docs/OUTSIDE_REVIEW.md has the model and the steps).
