# Security model

## Threat model

Weltra programs are trusted to the same degree as a script the user runs:
**at top level a program may read and write any file the user can, and read
the clock.** The interpreter is not a sandbox for hostile code.

The protection Weltra does provide is narrower and intentional: **evaluating
a hypothetical must not have unintended real-world effects.**

## Guarantees enforced by the runtime (tested)

| Guarantee | Mechanism |
|---|---|
| Code evaluated inside a world cannot read files unless the world (or an ancestor) declares `allow fs_read` | effect check before every file read; E0601 |
| … cannot write files unless it declares `allow fs_write` | effect check; E0601 |
| … cannot use randomness unless the world has a `seed`, and then the stream is reproducible | E0601; per-world seeded generator |
| … cannot observe real time; `now()` returns the world's `asof` | E0602 without `asof` |
| A definition is evaluated at most once per world per run (like a spreadsheet cell), so `w.r` is stable; results that performed effects are never reused by a *different* world or from the function-result cache | slot cache; `Recorder::is_repeatable` |
| Unknown capabilities in `allow` are rejected | E0319 |
| A loaded world file cannot grant itself file access: a file whose worlds `allow fs_read`/`fs_write` loads only with `load_world(path, true)` | E0725 |
| A published world file edited after publishing is refused | per-world semantic id check; E0724 |

## Resource limits

Source size 16 MiB; parser nesting 32; JSON nesting 256; evaluation depth 300; `range` 10^7
items; attribution at most 63 factors (exact at most 12). Limits turn
adversarial input into diagnostics rather than crashes. There is **no** limit
on total run time or memory: a `while true:` loop that never breaks runs forever.

## Code safety

The implementation contains no `unsafe` Rust and no third-party dependencies.

## Not provided

- No network access exists in the language, so none is controlled.
- No isolation of top-level code; no capability system for the program as a whole.
- Semantic ids and source fingerprints use FNV-1a 64, which is not a
  cryptographic hash; evidence files are not signed and can be edited.
  The semantic id check on published worlds catches accidental edits and
  version mismatches, not a deliberate forger, who can recompute the id.
- A published world's definitions are expressions that the loading program
  evaluates. Treat a world file like source code from its author: without
  trust it cannot touch files, but it can compute anything and loop forever.

To report a vulnerability, see [SECURITY.md](SECURITY.md).
