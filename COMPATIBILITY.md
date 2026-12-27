# Compatibility promise for Mundivar 1.x

This page says what a program, a script or a tool written against Mundivar 1.0
can rely on for every later 1.x release. It takes effect with 1.0.0. The
current version, 1.0.0-rc.2, is the candidate: the language is frozen, but
a problem found before 1.0.0 may still change it, and any such change will
be listed in CHANGELOG.md.

## Programs

- **A program that runs without an error under 1.0 runs under every 1.x and
  prints the same output for the same seed, on the same platform.** Samples
  of uncertain values are seeded by the program seed and the position of the
  expression in the source, so moving code changes them; that is part of the
  language, not a break.
- Across platforms, results that come from sampling (`normal`, `lognormal`,
  `random`) can differ in their last digits, because they use the platform's
  `ln` and `cos`. Exact arithmetic, units, worlds, queries and attribution
  of exact inputs do not depend on the platform.
- No new reserved word is added in 1.x. New statements use contextual words,
  which stay ordinary names elsewhere, as `show`, `sensitivity` and `across`
  do now.
- New builtins may be added. A program that defines a name a later builtin
  uses keeps its own definition.
- A limit (nesting depth, call depth, steps, `range` size, source size) may
  be raised in 1.x, never lowered.

The exceptions are bug fixes: when 1.x behaves differently from
LANGUAGE_SPECIFICATION.md, the specification wins, and the fix is listed in
CHANGELOG.md with the programs it affects.

## `mundivar check`

- A code keeps its meaning: E0210 is always a unit mismatch, W0301 always an
  undefined name. New codes may be added.
- New warnings may be added, so the number of warnings for a program can
  grow. `mundivar check` will not start reporting an **error** for a program
  that runs without one.
- The wording of messages and hints, and which fixes are offered, may
  change. Read findings by `code`, not by message text.

## Files and JSON

Each format carries a version number:

| Format | Field | 1.0 value |
|---|---|---|
| evidence log (`--evidence`, `mundivar explain`) | `mundivar_evidence_version` | 2 |
| check report (`mundivar check --json`) | `mundivar_check_version` | 1 |
| published world (`publish w to "f.json"`) | `mundivar_world_version` | 1 |

Within one version number, fields may be added but are not removed,
renamed or given a different meaning. A change that breaks a reader raises
the number, and 1.x keeps reading every world-file version it has written.

## Command line and MCP server

- The commands and options in `mundivar --help` keep their meaning; new ones
  may be added. Exit status stays 0 for success, 1 for a program or check
  error and 2 for a usage error.
- The MCP tools (`mundivar_guide`, `mundivar_check`, `mundivar_run`, `mundivar_fix`,
  `mundivar_format`, `mundivar_doc`) keep their names and input fields; new
  optional fields and new tools may be added.
- `mundivar fmt` may change how it lays a program out, but never what the
  program means.

## Not covered

- The Rust crates (`mundivar-syntax`, `mundivar-runtime`, `mundivar-web`) as
  libraries: their APIs are internal and may change in any release.
- Speed and memory use.
- The website and the playground.

## How the promise is tested

The golden outputs of every example (`crates/mundivar-cli/tests/golden/`) and
every runnable sample on the website (`crates/mundivar-runtime/tests/site.rs`)
are the record of 1.0 behaviour. A 1.x change that alters one of them must
be a listed bug fix.
