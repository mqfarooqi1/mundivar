# ADR 0008: Rename to Mundivar

Status: accepted, 2026-12-26

## Context

A search of the trademark registers for Weltra found live software marks one
letter away: WELLTRA (US, class 9) and WULTRA (EU, UK and others, classes 9
and 42). A sales product, Weltra CRM, uses the name itself. Nothing has been
published yet, so a new name costs little now and much more later.

## Decision

- The project, crates, binary, MCP tools and environment variables are named
  **Mundivar**. The checks are in RESEARCH_AND_PRIOR_ART.md, Naming.
- Files end in `.mdv`. GitHub's Linguist gives `.wlt` to another language and
  lists none for `.mdv`.
- The version keys in evidence (`mundivar_evidence_version`), published worlds
  and `check --json` follow the name, although ADR 0007 froze those formats.
  Their contents and version numbers are unchanged.

## Consequences

- Evidence and world files written before the rename are not read. No release
  had been made, so there is no compatibility code for them.
- Programs behave as before; only the file ending changes.
- The register checks are searches, not legal clearance.
