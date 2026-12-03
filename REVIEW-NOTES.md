# Daily review notes

An automated review runs every morning against the latest `main`. It looks for security, legal and code-quality
problems and fixes exactly one per run on the `daily-review` branch.

**This file is how one run talks to the next. Every scheduled run reads all of it before starting and updates it
before committing.** Runs share no memory, so anything worth knowing tomorrow goes here: what is queued, what was
fixed, and any note for a later run, such as a check to make, a suspected vulnerability to look into, an area
nobody has reviewed yet, a dead end not worth repeating, or a limit of the review environment.

How to use it:

- **Start of a run:** read "Notes for later runs" first. A note can change today's priority. A suspected serious
  vulnerability comes before anything in "Next up".
- **Pick the work:** take the top item of "Next up", unless a note or today's scan finds something more urgent.
- **End of a run:** move the finished item to "Done" with the date. Add anything found but not fixed to "Next up",
  in priority order. Add or update notes, and delete notes that are resolved or out of date.
- **Write notes plainly:** say what was seen, where (file and function), how sure you are, and what you suggest.
  Date each note so stale ones are easy to spot. The person who owns the repository may add notes too.

## Notes for later runs

- 2026-12-03 **PDF text now comes from PDFKit; check it on a real Mac.** The Swift side (`Host.pdfText` in
  `app/Sources/InterleavedStudy/Engine.swift`) was written in a review environment with no Swift compiler, so it has
  not been built or run there. Before merging: build the app, import a few lecture PDFs (including one with columns
  and one marked "secured" with no password), and check the text order is good enough for topics. There is still no
  time limit on reading one PDF: a pathological page blocks one worker thread and holds up that import until PDFKit
  finishes. That is low priority.
- 2026-12-02 **Where to look next.** `routine.rs` has now been read in full: ids, branch names and repository
  names that reach GitHub API paths are all checked, the repository must be private, and a restored backup cannot
  change where tokens go. No problems found there. `importer.rs` has now been reviewed in full (DOCX on 12-02, PDF on
  12-03), and so has the `.xlsx` deadline path in `deadlines.rs`, which checks declared sizes before inflating anything. Still unreviewed: `preprocess.rs` (text clean-up, mostly regex, so check for
  slow patterns on huge input) and most of the Swift app under `app/` (a quick look at links and file writes found
  nothing).
- 2026-12-02 **Low priority, debug only.** The dev bridge has no limit on concurrent connections. Each stalled
  connection is now dropped after 30 seconds, so this matters much less. Only worth fixing alongside other
  bridge work.
- 2026-12-02 **Branch state.** As of this morning, `main` and `daily-review` were the same commit (`b7132c9`), so
  earlier fixes had been merged. Check `git log origin/main..origin/daily-review` to see what is still waiting
  for approval.

## Next up

1. **Dead code** (`engine/src/commands.rs`, end of file): `_settings_used()` exists only to stop a "never used"
   warning for `settings::ROUTINE_MODEL`, which `routine.rs` already uses. Delete it.
2. **Clippy warnings** (`cargo clippy --all-targets`): e.g. `bytes.len() >= d + 1` in `util.rs`,
   `sort_unstable_by` that should be `sort_unstable_by_key` in `commands.rs`, and a needless `format!` on the
   `/events` reply in `devbridge.rs`. Small, but fix them so new warnings stand out.
3. **Dev bridge event stream quits on a burst** (`engine/src/devbridge.rs`, debug builds only). `GET /events` loops
   on `while let Ok(msg) = rx.recv()`, so when more than 256 events queue up the receiver reports `Lagged` and the
   stream closes silently. Plan: skip ahead on `Lagged` and stop only on `Closed`.

## Not checked yet

- **Swift build.** The review environment is Linux with no Swift toolchain, so Swift changes cannot be compiled
  there. Keep Swift edits small and plain, and say in the commit that they were not built.
- **Dependency vulnerability check.** The OSV vulnerability service is blocked from the review environment, and
  installing `cargo-audit` was refused. Dependencies have been checked by hand against known CVEs instead.

## Done

- 2026-12-03: PDF text is read by the Mac's own PDFKit instead of the bundled `pdf-extract`/`lopdf` parser. That
  parser inflated every compressed stream in full with no limit, both while opening a file (object streams) and
  while reading pages, so a small hostile PDF could ask for gigabytes and abort the app. A bomb inside an
  encrypted PDF could not even be spotted by a check on the raw bytes, because the parser decrypts before inflating.
  Removing the crate removed 27 packages from `Cargo.lock`. The engine asks the app through a new `pdfText` host
  question, which is answered on the engine's worker thread, not the main one.

- 2026-12-02: Importing a .docx refuses one whose document text unzips to more than 60 MB, the same limit as any
  lesson file, and checks this from the declared size before inflating anything. A few hundred kilobytes could
  inflate to 200 MB of XML before, and a document over that limit was cut short without saying so.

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
