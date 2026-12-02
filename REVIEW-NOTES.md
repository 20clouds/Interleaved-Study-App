# Daily review notes

An automated review runs every morning against the latest `main`. It looks for security, legal and code-quality
problems and fixes exactly one per run on the `daily-review` branch. This file is its to-do list: what was fixed
most recently, and what it found but left for a later day. Each run takes the top item of "Next up" (or something
more urgent it finds), fixes it, and updates this file.

## Next up

1. **Dead code** (`engine/src/commands.rs`, end of file): `_settings_used()` exists only to stop a "never used"
   warning for `settings::ROUTINE_MODEL`, which `routine.rs` already uses. Delete it.
2. **Clippy warnings** (`cargo clippy --all-targets`): e.g. `bytes.len() >= d + 1` in `util.rs`,
   `sort_unstable_by` that should be `sort_unstable_by_key` in `commands.rs`. Small, but fix them so new warnings stand out.
3. **Dev bridge event stream quits on a burst** (`engine/src/devbridge.rs`, debug builds only). `GET /events` loops
   on `while let Ok(msg) = rx.recv()`, so when more than 256 events queue up the receiver reports `Lagged` and the
   stream closes silently. Plan: skip ahead on `Lagged` and stop only on `Closed`.

## Not checked yet

- **Dependency vulnerability check.** The OSV vulnerability service is blocked from the review environment, and
  installing `cargo-audit` was refused. Dependencies have been checked by hand against known CVEs instead.

## Done

- 2026-12-02: The debug-only dev bridge gives a client 30 seconds to send its whole request (head and body). A
  client that connected and then stalled used to hold a task and its buffer open for as long as the app ran. The
  reads became two small helpers, `read_head` and `read_to`, with tests for a stalled and an oversized request.
- 2026-12-01: The debug-only dev bridge refuses a request whose `Content-Length` is over 8 MB or not a number with
  `413` before reading it, instead of reading whatever size the client claimed into memory. It also parses only the
  declared body, not any bytes sent after it.
- 2026-11-30: Restoring a backup reads at most 512 MB, only from a regular file, and off the async threads. The two
  copies of the capped file read (lesson import, deadline sheets) became one `util::read_file_capped`.
- 2026-11-29: Restore keeps only the three newest `before-restore-<time>.json` safety copies and deletes older
  ones, so they no longer grow without end or keep deleted data.
- 2026-11-29: Backup restore no longer replaces the data when its safety copy could not be saved (`aaab088`).
