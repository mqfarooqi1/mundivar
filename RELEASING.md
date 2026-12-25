# Releasing Mundivar

Releases are built by `.github/workflows/release.yml`. Nothing is published
automatically: the workflow makes a **draft** release, which only people
with write access can see until someone presses Publish.

## Before a release

1. The owner has agreed to publish under the name. The register searches in
   RESEARCH_AND_PRIOR_ART.md, Naming, are not legal clearance.
2. Run CI by hand: Actions, CI, Run workflow. It tests on Windows, macOS and
   Linux, checks Rust 1.75 (the declared minimum), lints, builds the
   playground and checks the acceptance example. While the repository is
   private, CI runs only by hand because each run uses billed Actions
   minutes; when it goes public, add `push` and `pull_request` to `on:` in
   `ci.yml`.
3. Set the version in `Cargo.toml` (`[workspace.package] version`), run
   `cargo build` so `Cargo.lock` follows, and re-record the goldens that
   print it (`MUNDIVAR_BLESS=1 cargo test -p mundivar-cli --test golden`).
4. Move the `Unreleased` notes in CHANGELOG.md under the new version and
   date.

## Making the release

    git tag -a v1.0.0 -m "Mundivar 1.0.0"
    git push origin v1.0.0

The tag starts the workflow. It builds `mundivar` for:

| Target | Runner | Archive |
|---|---|---|
| x86_64-unknown-linux-gnu | ubuntu-latest | tar.gz |
| aarch64-unknown-linux-gnu | ubuntu-24.04-arm | tar.gz |
| aarch64-apple-darwin | macos-latest | tar.gz |
| x86_64-apple-darwin | macos-latest (cross-compiled, not run) | tar.gz |
| x86_64-pc-windows-msvc | windows-latest | zip |

Each archive holds the binary, README.md, COMPATIBILITY.md, CHANGELOG.md,
both licences and the examples. Every binary except the cross-compiled one
runs the acceptance example before it is packaged. The draft release gets
the archives, `SHA256SUMS.txt` and generated notes; a tag with a hyphen
(`v1.0.0-rc.2`) is marked as a pre-release.

Running the workflow by hand builds and uploads the archives as workflow
artifacts without making a release, to try the builds.

## After

Read the draft, download one archive and run it, then publish. The
binaries are not code-signed, so macOS Gatekeeper and Windows SmartScreen
will warn on first run; signing needs paid certificates and is not set up.
