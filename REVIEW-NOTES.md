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
  finishes. That is low priority. Since 12-07 the text it returns is capped too; also check that a normal lecture
  PDF still imports (the cap is 60 MB of text, far above any real lecture).
- 2026-12-02 **Where to look next.** `routine.rs` has now been read in full: ids, branch names and repository
  names that reach GitHub API paths are all checked, the repository must be private, and a restored backup cannot
  change where tokens go. No problems found there. `importer.rs` has now been reviewed in full (DOCX on 12-02, PDF on
  12-03), and so has the `.xlsx` deadline path in `deadlines.rs`, which checks declared sizes before inflating anything. `preprocess.rs` was
  reviewed on 12-04: Rust's `regex` crate cannot backtrack, so its patterns are linear; the danger there is loops
  that recount or rescan, not regexes. Still unreviewed: most of the Swift app under `app/` (a quick look at links
  and file writes found nothing) and `organize.rs` beyond the lookups listed in "Next up".
- 2026-12-02 **Low priority, debug only.** The dev bridge has no limit on concurrent connections. Each stalled
  connection is now dropped after 30 seconds, so this matters much less. Only worth fixing alongside other
  bridge work.
- 2026-12-07 **Branch state.** `main` now includes every fix up to 12-06 (`3a7c331`). `daily-review` has only the
  12-07 PDF text limit on top of it, waiting for approval.
- 2026-12-06 **Dependency audit works now.** `git clone --depth 1 https://github.com/rustsec/advisory-db` succeeds
  from the review environment even though the OSV service and `cargo-audit` do not. A short script that reads
  `engine/Cargo.lock` and checks each crate's version against the `patched`/`unaffected` ranges in
  `crates/<name>/*.md` is enough; after the 12-06 upgrade it reports nothing. Run it at the start of each run:
  advisories appear every week. The Semgrep rule registry (semgrep.dev) is blocked, so `semgrep --config p/...`
  does not work here.
- 2026-12-06 **calamine 0.39 needs Rust 1.89 or newer** to build. The Mac's toolchain must be at least that.
- 2026-12-05 **Review tooling.** The Trail of Bits skills repo has no `fix-review` skill any more;
  `plugins/post-patch-validation` is the closest and was used instead. `cargo clippy --all-targets` reports 19
  warnings on 12-06, all older than 12-05; the 7 "compiling a regex in a loop" ones are false positives, because
  `rx!` compiles each pattern once.

## Next up

1. **serde_json 1.0.154 → 1.0.157** (found 12-07, not reachable today). RUSTSEC-2026-0650 (stack overflow when
   parsing a `Value`) and RUSTSEC-2026-0649 (unvalidated `RawValue`) were published 12-06. Both need serde_json's
   `raw_value` feature, which nothing in the tree turns on (`cargo tree -e features -i serde_json`), so the app is
   not affected; the engine does parse untrusted AI replies into `Value`, though, so update the lock
   (`cargo update -p serde_json`) before anything enables that feature. Lock-file only.
2. **Dead code** (`engine/src/commands.rs`, end of file): `_settings_used()` exists only to stop a "never used"
   warning for `settings::ROUTINE_MODEL`, which `routine.rs` already uses. Delete it.
3. **Clippy warnings** (`cargo clippy --all-targets`): e.g. `bytes.len() >= d + 1` in `util.rs`,
   `sort_unstable_by` that should be `sort_unstable_by_key` in `commands.rs`, and a needless `format!` on the
   `/events` reply in `devbridge.rs`. Small, but fix them so new warnings stand out.
4. **Dev bridge event stream quits on a burst** (`engine/src/devbridge.rs`, debug builds only). `GET /events` loops
   on `while let Ok(msg) = rx.recv()`, so when more than 256 events queue up the receiver reports `Lagged` and the
   stream closes silently. Plan: skip ahead on `Lagged` and stop only on `Closed`.

5. **One more per-window paragraph scan** (found 12-05, variant of the 12-05 fix, low impact).
   `organize::organize_prompt` builds each window's prompt with `o.paras.iter().filter(|p| p.id >= o.from && p.id <=
   o.to)`, so the cost is windows × paragraphs. Windows are few (thousands of words each), so this is far below the
   12-05 case, but `preprocess::para_span` now does it in two binary searches. One-line change; add no new helper.
6. **PDF read can outgrow its size check** (found 12-06, low impact, Swift). `Host.pdfText` in `Engine.swift` checks
   the file size, then reads it whole with `Data(contentsOf:)`, so a file that grows in between is read in full
   before the second size check. Only a local file the person picked can do this. Read through a `FileHandle`
   with `read(upToCount: maxBytes + 1)` instead. It cannot be built here, so keep the change small.
7. **The PDF is read twice** (found 12-07, low impact). `importer::read_document` hashes the bytes it read, then
   `Host.pdfText` opens the path again, so a file changed in between is stored with a hash that does not match its
   text. Only a local file the person picked can do this. Passing the bytes already read would fix it, but they
   would cross the C bridge as JSON; weigh that first.

## Not checked yet

- **Swift build.** The review environment is Linux with no Swift toolchain, so Swift changes cannot be compiled
  there. Keep Swift edits small and plain, and say in the commit that they were not built.

## Done

- 2026-12-07: The text PDFKit reads from a PDF (`Host.pdfText` in `Engine.swift`) is capped at the 60 MB lesson
  limit, like a .docx. The 12-03 move to PDFKit capped the file but not its text, and page text is usually
  deflate-compressed, which can unpack to about a thousand times its size: a one-megabyte PDF could produce a
  gigabyte of text, copied about eight times on its way to the engine (Swift strings, JSON, C string, `Value`,
  page strings, the join, the re-flow), enough to run the Mac out of memory and abort the app on import. Each page
  is measured with `numberOfCharacters` before its text is copied out; over the limit, the PDF counts as unreadable
  and takes the existing "the AI may read it" path. What PDFKit itself holds while measuring one page is not
  limited by this; no public API can. Not built (no Swift compiler in the review environment).

- 2026-12-06: `calamine` (the `.xlsx` deadline reader) moved from 0.38 to 0.39, which fixes RUSTSEC-2026-0628.
  The app only opens `.xlsx`, so that advisory's `.xls`/`.xlsb`/`.ods` bugs could not be reached, but the same
  release also fixes an `.xlsx` bug the app does reach: 0.38 reserved room for as many shared strings as the file's
  `uniqueCount` claimed, so a few-hundred-byte `.xlsx` declaring 100 billion asked for 2.4 TB and aborted the whole
  app on import. The unzipped-size check could not catch it because the attribute is a few bytes. The new test
  `a_huge_shared_string_count_is_not_reserved` aborts on 0.38 and passes on 0.39. The upgrade adds `cfb` and `fnv`
  to `Cargo.lock`.

- 2026-12-05: Topic word counts and topic text no longer rescan the whole lesson for every topic. Finishing a
  lesson (`organize::finalize_windows`) counted each topic's words with a full pass over every paragraph, and a
  leading run of empty topics was recounted over its growing range on each step: 100,000 small topics over 200,000
  paragraphs took 54 s (25 s when the paragraphs were headings) while holding the app. A new
  `preprocess::para_span` finds a topic's paragraphs by binary search (ids rise with position) and word counts come
  from a running total, so both cases now take under 0.15 s. `slice_text`, the duplicate-name lookup in
  `provisional_topics` and the fallback lookups in `topic_excerpts` use it too. Output was compared with the old code
  on 3,000 random lessons (provisional topics, final topics, word counts and excerpts) and is identical; the new test
  `many_small_topics_are_counted_in_linear_time` fails on the old code (46 s) and passes in 0.3 s.

- 2026-12-04: Building provisional topics (`preprocess::provisional_topics`) no longer recounts every paragraph of
  a growing run of heading-only sections on each merge step. A lesson of short heading lines (1.1 MB of `ABCDE`
  lines) took 48 s; 60 MB would have taken days, and the import holds the app lock and a database transaction
  while it runs, so the whole app froze. Each section now carries its body word count. Now 1.1 MB takes 72 ms and
  14 MB under 1 s. Output was compared with the old code on 3,000 random lessons and is identical; a test with
  200,000 headings fails on the old code (80 s) and passes in 0.15 s.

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
