# Contributing

Thank you for your interest.

## Ground rules

- **Evidence over claims.** Do not describe a property as proven unless a
  proof mechanism supports it; do not add benchmark numbers you did not
  measure; do not cite a reference you have not checked.
- **No placeholder code.** Every command and module must do what it says.
- **No `unsafe`** without an ADR explaining why.
- **No new dependencies** without an ADR.
- **Synthetic data only** in examples and tests.

## Workflow

1. Open an issue describing the change.
2. Add or update tests in `crates/*/tests` or the module's `#[cfg(test)]` block.
3. `cargo fmt`, `cargo clippy --all-targets`, `cargo test` must pass.
4. Update LANGUAGE_SPECIFICATION.md for any language change, and
   IMPLEMENTATION_STATUS.md for any change in what works.
   If a change alters what a command prints, the golden test fails; run
   `MUNDIVAR_BLESS=1 cargo test -p mundivar-cli --test golden`, then review the
   diff of `crates/mundivar-cli/tests/golden/` before committing it.
   Every example must pass `mundivar check` cleanly; an example that shows
   an error on purpose lists the warnings it expects in a comment line
   `# expect-check: W0601`.
   A change that alters a sample's output on the website fails
   `cargo test -p mundivar-runtime --test site`; re-record with
   `MUNDIVAR_BLESS=1 cargo test -p mundivar-runtime --test site` and review
   the diff of `site/`.
5. Record significant design decisions in `docs/adr/`.

## Error codes

New diagnostics get a new code in the right range (see the specification,
section 11) and a hint when the fix is not obvious from the message.

## Conduct

See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
