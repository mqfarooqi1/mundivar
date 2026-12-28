# Changelog

## Unreleased

- Clearer error messages: "an int" instead of "a int", "takes 1 argument"
  instead of "1 arguments".

## 1.0.0-rc.5 — 2026-12-28

Replace the earlier candidates with it.

- **Trying out values no longer writes files.** `sensitivity` and `explain`
  evaluate their target with made-up inputs; a target that called `write_file`
  in a world with `allow fs_write` wrote a file for each of them, and could
  leave a report holding hypothetical numbers. That is now E0606.
- **A merged world has only the permissions both sides have.** `merge(a, b)`
  gave the definitions of `b` the file access of `a`. Put `allow` in both
  worlds, or in the one they share, if a merged world needs it. A published
  merged world keeps the limit; earlier versions refuse to load such a file.
- A misspelled name in a world or function suggests the names defined there:
  `prise` now gives `price`, not `print`.
- `explain` no longer evaluates changed definitions that its target cannot
  reach, so one that writes a file or fails does not affect the answer.

## 1.0.0-rc.4 — 2026-12-28

Replace the earlier candidates with it. The language is the same.

- **`sensitivity` counts top-level values.** An input set at the top level and
  read by a world was left out without a word, in both forms: with
  `rate = 5 +- 2` at the top level, `by variance` gave its share as "inputs
  acting together". It is now moved and ranked like the world's own inputs.

## 1.0.0-rc.3 — 2026-12-28

Replace rc.1 and rc.2 with it: both can print a wrong value. The language is
the same.

- **A world could be given its parent's result by mistake.** With `k = 3` at
  the top level, `p = k * 2` in `a`, and a child `b` that sets `k = 5`,
  `b.p` was 10 when read first and 6 when `a.p` had been read before it. The
  same happened through metrics. It affects rc.1 and rc.2. Programs in which
  the parent world defines the name itself were not affected. A new test
  evaluates random programs in several orders.
- **`explain` credits each definition with its own change only.** When an
  input and a formula reading it had both changed, the formula was credited
  with part of the input's effect, because it was taken over as a finished
  value. It is now taken over as a definition. The parts still add up to the
  same total. `explain` also accepts worlds that do not define the same names,
  and asks for a `bundle` where changes only work together.
- `0 ^ -1` is a division by zero, not `inf`; a fractional power of an
  uncertain value with negative samples is an error, not `NaN`.
- A `verify x == y` that fails on two numbers that look the same says to
  compare with a tolerance.
- Release builds of the Intel macOS program run on an Intel Mac before they
  are packaged.

## 1.0.0-rc.2 — 2026-12-27

Fixes from using rc.1 the way a newcomer would. Replace rc.1 with it: rc.1
can give a false reason for a change in `compare` and can change data from CSV
and JSON files without saying so. The language is the same.

- Files that start with a byte order mark work, as some Windows programs save
  them: before, such a program did not run, and `load_csv` on a file saved by
  Excel as "CSV UTF-8" added an invisible character to the first column's name.
- **`load_csv` no longer changes data silently.** Of two columns with one name,
  one was dropped; that is now an error. Codes such as `02139` lost their
  leading zero and integers beyond 64 bits were rounded; both now stay text.
  `NaN` and `inf` became numbers; they stay text. Files separated by semicolons
  or tabs are refused with advice, where they could load as one column. Quoted
  cells may hold line breaks, and errors give the line of the file.
- **`compare` no longer says a changed definition was not used.** When the
  compared name itself is defined differently in the two worlds, it is shown
  as "Changed definition" (`changed_definition` in the evidence); it was
  listed under "Changed but not used by this result". Values that differ only
  beyond the digits shown say so.
- Small changes are no longer shown as 0: `compare`, `explain` and
  `sensitivity` rounded to six decimals, so a change from 1e-8 to 5e-8 read
  "+0". `sensitivity` marks an input that is 0 as not tried.
- `load_json` keeps integers beyond 64 bits as text instead of rounding them,
  and refuses repeated keys and numbers too large for a float.
- A large float shows its whole part: 12345678901234.5 read 12345678901200.
- Messages say what to write instead of habits from other languages (`//`,
  `**`, `+=`, `&&`, `$100`, `1,000,000`, `'text'`, `def`, `let`, `else if`,
  `True`), suggest the closest name for a misspelled binding or parent world,
  and `mundivar file.mdv` says to write `mundivar run file.mdv`.

## 1.0.0-rc.1 — 2026-12-27

The first published version, a release candidate for 1.0.

- **The project is renamed Mundivar** (from Weltra, one letter away from two
  live software trademarks; RESEARCH_AND_PRIOR_ART.md, Naming, and ADR 0008).
  The program is `mundivar`, the crates are `mundivar-*`, and files end in
  `.mdv`. The version keys in evidence and published worlds changed with it,
  so files written before the rename are not read. The language is the same.

- **Wrong answers fixed.** A world inherits results from its parent when
  nothing they read has changed. A function defined inside a world was
  inherited the same way and kept reading the parent's names, so with
  `f = p => p + rate` in world `a`, a world derived from it with another
  `rate` could get `a`'s result: `compare` printed "Change: +0", and the
  value depended on which world was computed first. Worlds now make their own
  copy of such functions. Programs that define no functions inside worlds
  were not affected. On 2,825 generated programs with functions in worlds,
  the order of evaluation changed a value in 1,397 before the fix and in
  none after it. `compare` no longer lists such a function as a changed
  input when only a name it reads changed.
- `mundivar check` now looks names up in functions as the interpreter does. A
  top-level function does not see the names of the world that calls it, but
  the checker assumed that it did: it could warn about a unit clash that
  never happens, and said nothing about the "unknown name" error (E0301)
  that does. W0301 now covers a name that only worlds define, read outside
  any world.
- `mundivar check` warns about builtin calls that always fail: a quantity where
  a plain number is needed (`sqrt(4 usd)`, `round(1.234 usd, 2)`), a number
  where a list is needed (`sum(3)`), and the like (W0207, predicting E0207).
  It also warns when `sum`, `mean`, `min`, `max` or `sort` is given values
  whose units differ, as in `sum([1 usd, 2 eur])` (W0210, W0206). A test runs
  each refused kind of argument and expects the predicted error. It now
  knows the result type of `sqrt`, `range`, `str` and others, so mistakes
  made with their results are found too.
- `mundivar check` knows true/false values and records. It follows a record's
  fields, so `r = {cost: 3 usd}` then `r.cost + 1` is a unit warning, and it
  reports a field the record does not have (W0322), a field of a value that
  has none (W0323) and a bad index (W0324). `true * 3` and `{k: 1} + 1` are
  W0205. A bool beside a number that may be a distribution is not reported:
  true and false count as 1 and 0 there. Replacing a bool or record with
  another kind of value in a derived world is now W0313.
- `mundivar check` knows which numbers are distributions. It warns when one is
  used as a condition (`if x > 5` with an uncertain `x`, which fails with
  E0212 even if it holds in every sample; the hint suggests `prob`), where
  one plain number is needed (`round(x, 2)`, `normal(x, 1)`), and when `min`,
  `max` or `sort` would order distributions. It no longer takes the unit of
  `[1 usd] + [1 eur]` to be that of the second list.
- `mundivar check` looks inside functions that the program never calls, and
  reports what fails whatever the arguments are: before, a mistake in such a
  function went unnoticed until something called it. It also reports
  arithmetic on a list, record or string beside a value it knows nothing
  about (`p * [1, 1]`), a right side of `and` or `or` that is not true or
  false, and `sum` or `mean` of values that are not numbers.
- Issue forms for wrong results, confusing parts and prior art, and
  descriptions for search engines and link previews on every page.
- The repository is public, with the website at
  <https://mqfarooqi1.github.io/mundivar/>. CI runs on every push and pull
  request, and the workflows pin third-party actions to exact commits.
- Release archives: `mundivar.exe` no longer needs the Visual C++ runtime
  installed, links in the archived documents work, and the README states what
  each system needs.
- New example `unread_input.mdv`, and docs/OUTSIDE_REVIEW.md: a guide for
  someone outside the project to test the novelty claims by building the same
  model in Analytica, Vensim or Valsight.
- Third literature survey, of business planning products (§18). Splitting a
  scenario difference by changed assumption, inside a modelling tool, is prior
  art (Valsight); NOVELTY_ASSESSMENT.md no longer presents built-in
  attribution as new.
- Second literature survey (RESEARCH_AND_PRIOR_ART.md §17). Scenarios that
  inherit from a parent are prior art (WEAP, LEAP, Oracle Strategic Modeling,
  Bentley SewerCAD), and so is Shapley attribution between two sets of inputs.
  The earlier survey said no tool offered the first; it is corrected, and
  NOVELTY_ASSESSMENT.md and the website claim less.
- Website: links to a section of another page (`learn.html#units`, and every
  search result for a section) opened at the top of the page, because smooth
  scrolling cancelled the jump. They now go to the section. The menu folds
  before it wraps, and lists no longer overflow on 360-pixel screens.
- Every error and warning code is now listed in the specification and the
  reference page, and a test keeps it so; E0112, E0217, E0399 and E0708 were
  missing from one or both.
- `sum` takes an optional start: `sum(xs, 0 usd)`. The sum of an empty list
  is a plain `0`, so `sum(filter(costs, c => c > 9 usd)) + 1 usd` failed
  with E0210 only when nothing matched, which `mundivar check` cannot foresee.
  With a start the unit is kept. The error's hint now says so.
- `a // b` of two quantities is a plain number: `(7 usd) // (2 usd)` is `3`,
  not `3 usd`.

- Crash and slowness hunt: `crates/mundivar-runtime/examples/fuzz.rs` damages
  every example and website sample in small random ways and runs the
  parser, formatter, `mundivar check` with its fixes, `mundivar doc` and the
  interpreter on the result. 60,000 cases found no panic. Its deep cases
  found three problems, now fixed:
  - A chain of about a million operators (`1 + 1 + ... + 1`) overflowed the
    stack in every command. At most 4,096 operators, calls, fields and
    indexes may now be chained along one path through a statement (E0104,
    the nesting error).
  - `mundivar check` slowed sharply with the length of a chain of derived
    worlds (400 worlds took 4 s, 800 took 44 s): each inherited name was looked up by walking
    the chain, and every inherited definition was re-checked in every
    world. It now caches where names are defined and checks each world for
    its own definitions and those that read them, directly or through
    metrics and other definitions: 20,000 worlds take about 1 s.
    Type inference got the same lookup cache.
  - Running a program with 200,000 worlds did not finish in 300 s: finding a world by
    name scanned every world, and a world's semantic id looked each name
    up again. Worlds are now indexed by name and the id is computed in one
    walk (the ids are unchanged): 200,000 worlds run in about 3 s.
  `mundivar check --json`, `--signatures` and `mundivar doc` still grow with
  worlds times names, because they list every world's inherited
  definitions.

- Release builds: `.github/workflows/release.yml` builds `mundivar` for
  Windows, macOS (Apple silicon and Intel) and Linux (x86-64 and ARM) into a
  draft release on a version tag; RELEASING.md gives the steps. CI
  (`ci.yml`) runs by hand while the repository is private.
- The declared minimum, Rust 1.75, was checked: the workspace builds and all
  tests pass with 1.75.0. CI keeps checking it.

- Hover in `mundivar lsp` shows the value a definition takes at the top level
  and in each world. The server runs the document for it with file reading
  and writing turned off (E0605), a limit of 2,000,000 steps, and its output
  discarded; a value that needs a file or does not finish is left out.

### Prepared on 2026-12-20, not published then

The specification is frozen, and COMPATIBILITY.md
states what programs, scripts and tools can rely on across 1.x. The final
1.0.0 follows once the repository is public and others have read it
(ADR 0007).

- Install with `cargo install --git https://github.com/mqfarooqi1/mundivar mundivar-cli`.
- Name checks repeated (RESEARCH_AND_PRIOR_ART.md, Naming): another software
  product, Weltra CRM, uses the name; a formal trademark search is advised
  before the public release.
- Repository prepared for publication: no personal paths in the files, the
  MIT licence names the Mundivar contributors, and SECURITY.md points to
  GitHub's private vulnerability reporting.

- Fixes in `mundivar check` findings: a misspelt name, a missing `allow` or
  `seed` in a world, an effect missing from a `uses` list, and an override
  that drops its unit come with exact edits. `mundivar check --fix` applies
  them; `--json`, the language server (quick fixes), the MCP server (new
  tool `mundivar_fix`) and the playground (a Fix button) offer them too.

- `mundivar mcp [--allow-read] [--allow-write]`: a Model Context Protocol
  server on standard input and output, with tools `mundivar_guide`,
  `mundivar_check`, `mundivar_run`, `mundivar_format` and `mundivar_doc`. File access
  is off unless the server is started with it; a refused effect is E0605.
- Deferred, with measurements: a persistent cache across runs and a bytecode
  interpreter (ROADMAP.md, 0.6).

- `sensitivity t in w by variance` splits the variance of an uncertain result
  between its uncertain inputs (first-order Sobol indices, estimated from the
  samples already drawn) and says how much is left to inputs acting together.
  A result that is not uncertain is E0506.
- One-at-a-time `sensitivity` now moves inputs drawn with a builtin, such as
  `normal(100, 10)`; before, they were taken as derived and skipped.

- `correlate(x, y, rho)` makes two uncertain inputs move together: it
  reorders `y`'s samples so their rank correlation with `x` is close to
  `rho`, keeping every value of `y`. `corr(x, y)` measures rank correlation.

- A step limit: a run stops with E0331 after 10,000,000 loop iterations and
  function calls. `mundivar run --max-steps n` changes it, 0 removes it. A
  count, not a time, so the stop is the same on every machine.
- `mundivar check --json`: findings with code, message, hint, line, column and
  byte range, the inferred signatures and every definition's type, as one
  JSON object. The playground uses the same report.
- `load_json(path)`, behind `fs_read`: objects become records, arrays lists;
  invalid JSON is E0708.

- Website redesign: a brand mark and favicon, a sticky header with search
  over every page and section (Ctrl K or /), a menu for phones, and a chapter
  list that follows the reader.
- Playground: the interpreter compiled to WebAssembly (`crates/mundivar-web`,
  built by `scripts/build-playground.sh`) runs in the browser, checks and
  infers types as you type, shows the evidence log and the `mundivar doc`
  page, formats, and shares a program as a link. A run that takes over
  5 seconds is stopped. Every runnable sample on the site opens in it.
- The overview's example reruns in the page as you change its input.
- A page for AI agents and `site/llms.txt`, a one-file summary for models.
- The runtime builds for `wasm32-unknown-unknown`: `run_source_here` runs
  without a thread, and `now()` takes the clock from the page.

- Static types: functions and definitions get types inferred with type
  variables and row records (`fn largest(xs: list[T]) -> T`,
  `fn twice(f: fn(T) -> T, x: T) -> T`). Inference is gradual: where a value
  can hold different types it is `any`, never an error. Shown by
  `mundivar check --signatures` (numbers still by their units), hover in
  `mundivar lsp` (which now also gives a definition's type) and `mundivar doc`.
  A test checks every inferred definition type in the examples and site
  samples against `type()` at run time.

- `mundivar lsp`: a language server on standard input and output. It
  publishes parse errors and `mundivar check` warnings on every change, shows
  on hover how a name is defined in each world (or a function's inferred
  units and effects, with its comment), answers go to definition, lists
  worlds, definitions and functions as an outline, and formats through
  `mundivar fmt`. No new dependencies.
- `editors/`: a TextMate grammar, language configuration and VS Code
  extension folder (not published), with setup for Neovim and Helix.

- `mundivar doc <file> [-o <out.md>]` writes a Markdown page describing a
  program without running it: each world and what it changes from its
  parent, merged worlds, functions with inferred units and declared effects,
  metrics, units and bundles, the questions the program asks, its checks, and
  what `mundivar check` finds. A comment above a world, definition or function
  (or at the end of its line) becomes its description.

- `mundivar fmt [--check] <file>...` lays programs out in the one Mundivar style,
  keeping comments and literals as written. It re-parses its output and
  refuses (E0901) rather than change what a program means. A multi-line
  function inside an expression is not laid out yet (E0902).

- Functions can declare their effects: `fn roll() uses random = random()`,
  `uses none` for a pure function. A function that reaches an undeclared
  effect fails with E0604, and `mundivar check` reports it beforehand (W0604).

- World types: `mundivar check` reports an override that changes the type or
  unit of the definition it replaces (W0313), such as `cost = 50 eur` over
  `55 usd`, or `do price = 12` over `10 usd`.

- `mundivar check` finds type errors that are certain to happen: a number,
  string or list used as a condition (W0203), a number looped over (W0204),
  arithmetic on strings or lists other than joining two of a kind (W0205),
  and ordering anything but two numbers or two strings (W0206).

- `mundivar check --signatures` prints each function's unit signature,
  inferred from its body (`fn speed(d: 'a, t: 'b) -> ['a/'b]`).

- The static effect check also follows functions held in world definitions
  and metrics, and checks `e at w`, `w.m`, `compare`, `explain … from … to`
  and `sensitivity` against the worlds they evaluate in.

- `mundivar check` warns about calls to named functions and builtins with a
  number of arguments they cannot take (W0321, predicts E0321).

- ROADMAP.md now ends at 1.0 and says what 1.0 means.
- Guide website in `site/`: overview, fourteen-chapter tutorial, the Mundivar
  writing style, reference and roadmap. A test runs every sample that shows
  an output and parses every other sample.

- `mundivar check` warns when a world definition reaches an effect the world
  does not permit, directly or through named functions: W0601 (file access,
  `random` without `seed`), W0602 (`now()` without `asof`). Examples that
  demonstrate an error declare the warning with `# expect-check: CODE`.

- `mundivar check` follows each function with unit variables once with the
  variables as arbitrary units, and reports bodies that hold only for some
  units (W0219).

- Literature survey (RESEARCH_AND_PRIOR_ART.md §12–17): scenario and
  decision-modelling tools, variational execution, multiverse analysis,
  uncertain values, probabilistic databases, provenance. NOVELTY_ASSESSMENT.md
  moves units-with-uncertainty to prior art.

- Unit variables in signatures, `fn rate(t: 'u, d: s) -> ['u/s]`, solved per
  call at run time and by `mundivar check` (E0111, E0217, W0217). A call with
  several wrong arguments now gets one warning, for the first, as at run time.

- Declared function units, `fn speed(d: km, t: h) -> [km/h]`, checked when
  the function runs (E0217) and by `mundivar check` (W0217).
- `mundivar check` follows units through list elements and through functions
  passed to `map`, `filter` and `reduce`.

- `mundivar check` follows units through block functions and top-level
  lambdas; branch-dependent and loop-carried locals stay unknown.
- `mundivar world list --json`.
- Golden-output tests for every CLI command on every example; unit
  conversion messages no longer repeat the target unit.

- `mundivar check` infers units statically and reports mismatches per world
  (W0210, W0211, W0216), compared functions whose parameters a world lacks
  (W0311), and non-worlds used as worlds (W0312). Examples are now required
  to pass `mundivar check` with no findings.
- Unit definitions `unit km = 1000 m` (E0215) and conversions `d as km`,
  `v as [km/h]` (E0216); `show d in km` prints in a chosen unit.
- `publish w to "file.json"` and `load_world(path[, trust])`: worlds move
  between programs with their semantic ids checked on load (E0720–E0725).
- The printer wraps queries used as operands (`(from r … limit 2)[0]`);
  before, the text did not parse back. Semantic ids of worlds with such
  definitions change.
- Samples are seeded by line and column, and the source hash ignores line
  endings, so CRLF checkouts reproduce LF results.

## 0.2.0 — unreleased

The project is renamed **Weltra** (from Aevora, whose name collides with
registered marks) and gets its own writing style. Programs written for 0.1
do not parse in 0.2.

- New syntax: indentation blocks after `:`, `world b from a:`, one-line
  `fn f(x) = e`, `x => e` lambdas, `if c then a else b`, `elif`,
  `compare t across a, b`, `explain t from a to b by f1, f2`, `bundle`,
  `do x = e` (was `intervene`), `a with x = 1` (was `fork a { … }`),
  `e at w` (was `eval e in w`), `require:` blocks.
- Percent literals (`12%`), digit separators, `^` power operator, string
  interpolation `"{expr}"`.
- Units on numbers (`100 usd`, `9.8 [m/s^2]`) with dimension checking.
- Uncertain values (`mean +- sd`, `normal`, `uniform`, `triangular`,
  `lognormal`) as reproducible samples with common random numbers across
  worlds; `prob`, `sd`, `quantile`, `samples`; uncertain `compare` output
  with P(increase).
- SQL-style queries: `from … where … group by … select … order by … limit`.
- `sensitivity t in w by 10%` (one-at-a-time tornado table).
- `merge(a, b)` with conflict detection (E0350).
- Evidence version 2 records the seed and a source hash;
  `weltra replay` checks a run reproduces its evidence.
- CLI integration tests; REPL understands indented blocks.
- File extension `.wlt`; binary `weltra`; crates `weltra-*`.

## 0.1.0 — unreleased (as Aevora)

First working prototype: worlds with lazy definitions, `compare` with changed
inputs, Shapley attribution, evidence recording, runtime contracts, per-world
effect permissions, reuse of unchanged results, CLI, tests, benchmarks.
