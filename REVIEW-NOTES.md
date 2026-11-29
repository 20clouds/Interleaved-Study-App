# Daily review notes

An automated review runs every morning against the latest `main`. It looks for security, legal and code-quality
problems and fixes exactly one per run on the `daily-review` branch. This file is its to-do list: what was fixed
most recently, and what it found but left for a later day. Each run takes the top item of "Next up" (or something
more urgent it finds), fixes it, and updates this file.

## Next up

1. **Restoring a backup reads the whole file into memory with no size limit** (`engine/src/commands.rs`,
   `importBackup`). A huge or wrong file picked by mistake can use up the Mac's memory. Plan: limit the read the way
   the deadline import does with `MAX_SHEET_FILE_BYTES`, with a limit generous enough for real libraries.
2. **Dead code** (`engine/src/commands.rs`, end of file): `_settings_used()` exists only to stop a "never used"
   warning for `settings::ROUTINE_MODEL`, which `routine.rs` already uses. Delete it.
3. **Dev bridge trusts any `Content-Length`** (`engine/src/devbridge.rs`, debug builds only). A local client can
   claim a huge body and the bridge keeps reading it into memory. Plan: refuse bodies over a few MB with `413`.

## Not checked yet

- **Dependency vulnerability check.** The OSV vulnerability service is blocked from the review environment, and
  installing `cargo-audit` was refused. Dependencies have been checked by hand against known CVEs instead.

## Done

- 2026-11-29: Restore keeps only the three newest `before-restore-<time>.json` safety copies and deletes older
  ones, so they no longer grow without end or keep deleted data.
- 2026-11-29: Backup restore no longer replaces the data when its safety copy could not be saved (`aaab088`).
