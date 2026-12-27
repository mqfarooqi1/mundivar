# Security model

## Threat model

Mundivar programs are trusted to the same degree as a script the user runs:
**at top level a program may read and write any file the user can, and read
the clock.** The interpreter is not a sandbox for hostile code.

The protection Mundivar does provide is narrower and intentional: **evaluating
a hypothetical must not have unintended real-world effects.**

## Guarantees enforced by the runtime (tested)

| Guarantee | Mechanism |
|---|---|
| Code evaluated inside a world cannot read files unless the world (or an ancestor) declares `allow fs_read` | effect check before every file read; E0601 |
| … cannot write files unless it declares `allow fs_write` | effect check; E0601 |
| … cannot use randomness unless the world has a `seed`, and then the stream is reproducible | E0601; per-world seeded generator |
| … cannot observe real time; `now()` returns the world's `asof` | E0602 without `asof` |
| A definition is evaluated at most once per world per run (like a spreadsheet cell), so `w.r` is stable; results that performed effects are never reused by a *different* world or from the function-result cache | slot cache; `Recorder::is_repeatable` |
| The made-up worlds `explain` and `sensitivity` evaluate never write files, whatever they allow | effect check; E0606 |
| A merged world has a file permission only if both sides have it | permissions withheld at the merge; E0601 |
| Unknown capabilities in `allow` are rejected | E0319 |
| A loaded world file cannot grant itself file access: a file whose worlds `allow fs_read`/`fs_write` loads only with `load_world(path, true)` | E0725 |
| A published world file edited after publishing is refused | per-world semantic id check; E0724 |
| Under `mundivar mcp`, no program reads or writes a file, top level included, unless the server was started with `--allow-read` / `--allow-write`; tools then also refuse a `path` | host-denied effects checked before every effect; E0605 |
| A hover in `mundivar lsp` runs the open document but never reads or writes a file, even one the program allows, and stops after 2,000,000 steps | host-denied effects (E0605) and step limit; `hover_values_never_touch_files` |

## Resource limits

Source size 16 MiB; parser nesting 32; JSON nesting 256; evaluation depth 300; `range` 10^7
items; attribution at most 63 factors (exact at most 12); 10,000,000 steps
(loop iterations and function calls, E0331; `mundivar run --max-steps` changes
it, 0 removes it; under `mundivar mcp` a call may ask for 1 to 100,000,000 and
never for no limit). Limits turn adversarial input into diagnostics rather
than crashes. There is **no** limit on memory or on wall-clock time as such.

## Code safety

The implementation contains no `unsafe` Rust and no third-party dependencies.

## Not provided

- No network access exists in the language, so none is controlled.
- No isolation of top-level code from the command line; the only switch for
  the program as a whole is the host denial `mundivar mcp` uses for files.
- Semantic ids and source fingerprints use FNV-1a 64, which is not a
  cryptographic hash; evidence files are not signed and can be edited.
  The semantic id check on published worlds catches accidental edits and
  version mismatches, not a deliberate forger, who can recompute the id.
- A published world's definitions are expressions that the loading program
  evaluates. Treat a world file like source code from its author: without
  trust it cannot touch files, but it can compute anything and loop forever.

To report a vulnerability, see [SECURITY.md](SECURITY.md).
