# Daily review notes

An automated review runs every morning against the latest `main`. It looks for security, legal and code-quality
problems and fixes exactly one per run on the `daily-review` branch. This file is its to-do list: what was fixed
most recently, and what it found but left for a later day. Each run takes the top item of "Next up" (or something
more urgent it finds), fixes it, and updates this file.

## Next up

1. **Dead code** (`engine/src/commands.rs`, end of file): `_settings_used()` exists only to stop a "never used"
   warning for `settings::ROUTINE_MODEL`, which `routine.rs` already uses. Delete it.
2. **Dev bridge trusts any `Content-Length`** (`engine/src/devbridge.rs`, debug builds only). A local client can
   claim a huge body and the bridge keeps reading it into memory. Plan: refuse bodies over a few MB with `413`.
3. **Clippy warnings** (`cargo clippy --all-targets`): e.g. `bytes.len() >= d + 1` in `util.rs`,
   `sort_unstable_by` that should be `sort_unstable_by_key` in `commands.rs`. Small, but fix them so new warnings stand out.

## Not checked yet

- **Dependency vulnerability check.** The OSV vulnerability service is blocked from the review environment, and
  installing `cargo-audit` was refused. Dependencies have been checked by hand against known CVEs instead.

## Done

- 2026-11-30: Restoring a backup reads at most 512 MB, only from a regular file, and off the async threads. The two
  copies of the capped file read (lesson import, deadline sheets) became one `util::read_file_capped`.
- 2026-11-29: Restore keeps only the three newest `before-restore-<time>.json` safety copies and deletes older
  ones, so they no longer grow without end or keep deleted data.
- 2026-11-29: Backup restore no longer replaces the data when its safety copy could not be saved (`aaab088`).
