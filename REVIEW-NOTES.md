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
- 2026-12-25 **Branch state.** Since 12-15 each run's fix is fast-forwarded straight onto `main`; the 12-25
  unsaved-cancel fix is on `main`. Nothing is waiting for approval or a Mac build. None of
  the merged fixes changes Swift beyond the earlier PDFKit notes below.
- 2026-12-25 **Checking that a new test fails on the old code.** `git archive` gives files the commit's date, so with
  a shared `CARGO_TARGET_DIR` cargo sees nothing to rebuild and runs the new code's test binary: the test "passes" on
  the old code. `touch` the extracted sources first.
- 2026-12-20 **Running the engine tests on Linux.** `security-framework` links macOS-only CoreFoundation/Security
  symbols, so `cargo test` fails to link here. Collect the 28 missing names with
  `RUSTFLAGS="-C link-arg=-Wl,--error-limit=0" cargo test --no-run 2>&1 | grep -o "undefined symbol: [A-Za-z_0-9]*"`,
  write a throwaway C file in the scratchpad defining each (`void* kX = 0;` for `k…` constants, `void* F(void){return 0;}`
  for functions), build it with `gcc -c` and `ar rcs libmacstubs.a`, then run
  `RUSTFLAGS="-L <scratchpad> -l static=macstubs" cargo test`. Nothing reaches the Keychain in tests. Never commit it.
  For a test that a write fails: `Store::cap_growth(Some(0))` only trips when the write needs new pages (a big new
  note); a small change to an existing row reuses freed pages and succeeds. `Store::refuse_writes(true)` (12-20,
  `PRAGMA query_only`) fails every write. `Store::refuse_kv_delete(Some(key))` (12-21, a temp trigger) fails only
  the deletion of one kv key, for testing a write dropped while the others in the same change are kept;
  `Store::refuse_kv_overwrite(key)` (12-22) does the same for replacing one. To run a command that asks the person
  something, set a host function as `a_restored_backup_never_chooses_where_keys_go` does (one per test process).
- 2026-12-09 **Check the Keychain fix on a real Mac** (`engine/src/keys.rs`, not runnable here: the Keychain is
  macOS only, so it was built and tested on Linux without reaching it). Save two keys (say Gemini and GitHub), quit,
  lock the login keychain (`security lock-keychain`), relaunch, cancel the unlock prompt, then paste a new Gemini key:
  Settings should show "The Keychain could not be read…" and, after unlocking and relaunching, the GitHub token
  must still be there. Also check that saving and removing keys still works normally with no extra prompts.
- 2026-12-06 **Dependency audit works now.** `git clone --depth 1 https://github.com/rustsec/advisory-db` succeeds
  from the review environment even though the OSV service and `cargo-audit` do not. A short script that reads
  `engine/Cargo.lock` and checks each crate's version against the `patched`/`unaffected` ranges in
  `crates/<name>/*.md` is enough; after the 12-06 upgrade it reports nothing. Run it at the start of each run:
  advisories appear every week. Clean on 12-10, 12-11, twice on 12-12, on 12-13, 12-14, 12-15, 12-16, 12-17, 12-18, 12-19, 12-20, 12-21, 12-22, 12-23, 12-24 and 12-25 (51 of the 208 locked crates have advisory files). The Semgrep rule registry (semgrep.dev) is blocked, so `semgrep --config p/...`
  does not work here.
- 2026-12-06 **calamine 0.39 needs Rust 1.89 or newer** to build. The Mac's toolchain must be at least that.
- 2026-12-05 **Review tooling.** The Trail of Bits skills repo has no `fix-review` skill any more;
  `plugins/post-patch-validation` is the closest and was used instead. `cargo clippy --all-targets` reports 19
  warnings on 12-06 and 21 on 12-12 (still 21 after the second 12-12 fix; `grep -c '^warning'` on `--quiet` output counts the same set as 19, unchanged by the 12-13 and 12-14 fixes), all older than 12-05; the 7 "compiling a regex in a loop" ones are false positives, because
  `rx!` compiles each pattern once.

## Next up

0. **Deleting a lesson or course whose deletion cannot be saved says nothing** (12-25, variant analysis of the 12-25
   fix, by reading, not reproduced; do this first). `delete_doc` (behind `deleteDoc`) and `delete_course` still use
   `tx`, so the lesson text the person deleted can stay on disk while the app says it is gone. Since 12-25 a
   `deleteDoc` whose *cancel* fails reports it and deletes nothing, but if the cancel is saved and the delete is not,
   nothing is said. `deleteCourse` never calls `queue_cancel`: a request in flight for one of its lessons runs to
   the end. Suggested: `try_tx`, return the error, and cancel the course's jobs first.
   Lower, same family: `queue_discard` (`discardJob`) ignores a failed delete, but a failed job never runs by
   itself. `queue_resume` ignores a failed `queuePaused` write, so the queue is paused again at the next launch
   (safe side).
   Also seen: `routine::note_fire` ignores a failed `routineFires` write, so after a relaunch the hourly limit
   forgets that fire (low: Claude enforces its own limit). After a rate limit or a refused key, `finish` stores the
   pause with a lone write; there is no one to answer and it costs one more refused request, so leave it.
1. **`tx` callers other than the importer do not say when they were rolled back** (found 12-12, follow-up to the
   second 12-12 fix, low: needs a full disk or an I/O error). Since that fix every `Store::tx` is all or nothing,
   so the library can no longer be left half written. `importer::apply`, `jobs::read` (12-14),
   `Core::enqueue_organize` (12-15) and `jobs::organize` (12-16) now use `try_tx` and say so. The others still
   report success for changes that were not kept: `Core::merge_topics`, `split_topic`,
   `delete_course`, `delete_doc` (`core.rs`), and `deleteTopics` in `commands.rs`. Move them to `try_tx` one per
   run and return the error. The deadline commands were done on 12-17, `reviewTopic` on 12-18, and the session's
   ratings (`sessionRate`, `sessionSkip`, the sandbox save) on 12-19, and `sessionEnd` on 12-20. Variants found on
   12-17: commands whose single writes run outside any transaction, so a dropped write is never noticed.
   `save_session` writes the session with a lone `kv_set`; since 12-21 `sessionEnd` and the sandbox save write the
   end of the session in the same `try_tx` as the reviews. **Next is `session_rate`** (variant found 12-21, low):
   the rating is committed in `try_tx`, then the session moves on with a separate `save_session`, so a dropped
   session write leaves the saved session on that topic's "rate" phase; after a relaunch, rating it again records
   the review twice. Fix: keep a clone of the session, move it on in memory, and write it (`kv_set`) in the same
   `try_tx` as the review, restoring the clone on failure. `start_break` (pomodoro) calls `save_session`, which
   emits before the commit, so split the write from the emit first. Other `save_session` calls only lose a
   session's place after a relaunch; leave them.
   Then `override` (a manual due date or score, `Core::override_topic`), then `setDayGoal`, `renameTopic`, `updateTopic`, `addTopic`, `createCourse`, `renameCourse` and
   `renameDoc`. The same pattern fits: `try_tx` around the write, return the error.
   Same bug in the other job handlers (found 12-16, variant analysis of the 12-16 fix): in `jobs.rs`, `dedupe`
   throws away `merge_topics`' result with `let _ =`, and `enrich` (`save_topic`) and `quiz`
   (`store.put("quizzes", ..)`) save the AI's answer outside a transaction, so a dropped write still ends the job
   as done and the person sees no topic details or no quiz. Wrap each save in `try_tx` and fail the job with
   `QErr::Fatal`, like `organize`. `Queue::fail_job` (`queue.rs`) also writes outside a transaction, but it is the
   error path; leave it.
2. **Reads inside a transaction still read a failure as "nothing there"** (found 12-12, variant, low). Inside `tx`,
   `Store::by_parent`/`all` return an empty list when SQLite fails the read, so `replace_doc_topics` would delete no
   old topics and then add the new ones beside them, and the jobs/wins clean-ups would leave stale rows; all of it is
   then committed, because no write failed. A `by_parent_try` (like `kv_try`) for the reads that decide what to
   delete would close it.
3. **Dead code** (`engine/src/commands.rs`, end of file): `_settings_used()` exists only to stop a "never used"
   warning for `settings::ROUTINE_MODEL`, which `routine.rs` already uses. Delete it.
4. **Clippy warnings** (`cargo clippy --all-targets`): e.g. `bytes.len() >= d + 1` in `util.rs`,
   `sort_unstable_by` that should be `sort_unstable_by_key` in `commands.rs`, and a needless `format!` on the
   `/events` reply in `devbridge.rs`. Small, but fix them so new warnings stand out.
5. **Dev bridge event stream quits on a burst** (`engine/src/devbridge.rs`, debug builds only). `GET /events` loops
   on `while let Ok(msg) = rx.recv()`, so when more than 256 events queue up the receiver reports `Lagged` and the
   stream closes silently. Plan: skip ahead on `Lagged` and stop only on `Closed`.
6. **One more per-window paragraph scan** (found 12-05, variant of the 12-05 fix, low impact).
   `organize::organize_prompt` builds each window's prompt with `o.paras.iter().filter(|p| p.id >= o.from && p.id <=
   o.to)`, so the cost is windows × paragraphs. Windows are few (thousands of words each), so this is far below the
   12-05 case, but `preprocess::para_span` now does it in two binary searches. One-line change; add no new helper.
7. **PDF read can outgrow its size check** (found 12-06, low impact, Swift). `Host.pdfText` in `Engine.swift` checks
   the file size, then reads it whole with `Data(contentsOf:)`, so a file that grows in between is read in full
   before the second size check. Only a local file the person picked can do this. Read through a `FileHandle`
   with `read(upToCount: maxBytes + 1)` instead. It cannot be built here, so keep the change small.
8. **The PDF is read twice** (found 12-07, low impact). `importer::read_document` hashes the bytes it read, then
   `Host.pdfText` opens the path again, so a file changed in between is stored with a hash that does not match its
   text. Only a local file the person picked can do this. Passing the bytes already read would fix it, but they
   would cross the C bridge as JSON; weigh that first.
9. **Raise three dependency floors in `engine/Cargo.toml`** (found 12-08, variant of the 12-08 fix, low impact).
   `Cargo.lock` already holds patched versions, but the floors still allow vulnerable ones if the lock is ever
   regenerated or the engine is used as a library: `tokio = "1"` (RUSTSEC fixes need >= 1.54.1, lock has 1.54.1),
   `rand = "0.8"` (>= 0.8.6, lock 0.8.8), `zip = "9"` (>= 9.0.5, lock 9.5.0). Set each floor to the locked version;
   `cargo update` should then change nothing.
10. **`gh auth token` is not killed when it times out** (found 12-09, low). `routine::gh_token` wraps
   `Command::output()` in a 10 s `timeout`, but tokio does not kill the child on drop unless `kill_on_drop(true)`
   is set, so a hung `gh` keeps running after the app gives up on it. One-line fix.

11. **More reads that a failure turns into "nothing stored" and then saves over** (found 12-10 and 12-11, variants
   of the 12-10 and 12-11 fixes, low likelihood: all need SQLite to fail a read). Use `Store::kv_try` for the kv ones
   (restoring a backup was fixed on 12-12: it now takes `settings` and `session` from the backup itself).
   `QueueState::save_caps`
   (`queue.rs`) drops every other model's saved limits. `Core::add_daily` and `Core::set_day_goal` (`core.rs`)
   read today's `daily` row with `store.get(..).unwrap_or(empty)` and put it back, so a failed read resets the day's
   study minutes, topic count and goal (found 12-11; needs a `get_try` like `kv_try`). `Core::new` reads
   `queuePaused` with `unwrap_or(false)`, so a failed read starts a queue the person had paused (fail-open, found
   12-11, low). `Core::add_job` reads `jobSeq` and only loses strict ordering (lowest). Wider still: `Store::all`,
   `rows` and `has` also turn errors into "missing"; look at callers that write after such a read.

12. **A Settings field keeps showing text that was refused** (found 12-23, low, Swift, not run). `TextSetting` in
   `SettingsView.swift` resets its text only when the saved value changes, so after a refused or unsaved base URL the
   error is shown but the field still holds the typed address, not the one in use, until it is edited or reopened.
   Needs a Mac to build and check.

## Not checked yet

- **Swift build.** The review environment is Linux with no Swift toolchain, so Swift changes cannot be compiled
  there. Keep Swift edits small and plain, and say in the commit that they were not built.

## Done

- 2026-12-25: Cancelling AI requests now says when the cancel could not be saved, and nothing more is sent
  (`Core::queue_cancel` in `queue.rs`, behind `cancelAi` and `deleteDoc`). Each job was removed with a lone delete
  whose failure was ignored, so on a full disk or an I/O error the app said "AI requests cancelled" while the jobs
  stayed queued and the queue went on to send that lesson text to the AI provider. Now the jobs and their lessons'
  status change in one `try_tx`. On failure the request in flight still stops, the AI is paused, and the person is
  told to cancel again; `deleteDoc` then deletes nothing. `finish` used to delete a stopped job that was still
  stored, which after such a failure would have taken one window out of a lesson that could then never finish; it now
  goes back in the queue. The rule "a lesson that loses one window loses the rest" moved from `cancelAi` into
  `queue_cancel`, which also stops `cancelAi` counting a job twice when its delete failed. New test
  `a_cancel_that_cannot_be_saved_says_so_and_sends_nothing_more` fails on the old code (`cancelAi` answers `Ok(3)`)
  and when only the `finish` change is undone, and passes with the fix. All 77 engine tests pass, no new clippy
  warnings, dependency audit clean (only RUSTSEC-2025-0007 for `ring`, informational and withdrawn). No Swift change:
  the app shows the error as a toast, except where a closing quiz or deadline sheet cancels quietly; there the Queue
  page shows the pause. Differential review of the 12-24 commit found no problem.

- 2026-12-24: Pausing the AI queue now says when the pause could not be saved (`Core::queue_pause` in `queue.rs`,
  behind `pauseQueue`). The write's failure was ignored, so on a full disk or an I/O error the queue looked paused,
  while the next launch read "not paused", started it again, and sent lesson text to the AI provider and spent
  tokens. It still pauses at once in memory (stopping is the safe side) and now returns an error saying the pause
  will not last and what to do. The app already shows a command's error as a toast, so no Swift change. New test
  `a_pause_that_cannot_be_saved_says_so_and_still_pauses` fails when the write's result is ignored and passes with
  the fix; it also follows the error's advice and checks the pause then survives a relaunch. All 76 engine tests
  pass, clippy count unchanged (19), dependency audit clean (only RUSTSEC-2025-0007 for `ring`, informational and
  withdrawn). Differential review of the 12-23 commit found no problem. Variant found: `cancelAi`, now first in
  "Next up".

- 2026-12-23: Settings that could not be saved are no longer reported as saved (`setSettings` and `routineCreateRepo`
  in `commands.rs`). The write's failure was ignored, so someone who stopped trusting a custom provider address and
  set the official one back saw it saved, while the next launch read the old address from disk and sent the API key
  there. `Core::change_settings` (`core.rs`) now stores the merged settings in `try_tx` first and changes them in
  memory only when they were kept; otherwise the person gets an error saying the previous ones are still in use. It
  replaces `save_settings`, which is gone. If a mailbox was created but its name could not be saved, the error says
  so, and creating it again reuses that repository. New test
  `settings_that_cannot_be_saved_say_so_and_change_nothing` fails when the write's result is ignored and passes with
  the fix; the `routineCreateRepo` error path has no test (it needs GitHub). All 75 engine tests pass, clippy count
  unchanged (19), dependency audit clean (only RUSTSEC-2025-0007 for `ring`, informational and withdrawn). No Swift
  change. Differential review of the 12-22 commit found no problem. Variant found: `queue_pause`, fixed on 12-24.

- 2026-12-22: A restored backup can no longer leave its own provider address in the library, where the next launch
  would send this Mac's API key to it (`importBackup` in `commands.rs`). `Store::restore` committed the backup's
  settings as they were, and only then were this Mac's addresses put back, with a separate write whose failure is
  ignored. If the app quit, or that write failed (a full disk is likely right after writing a whole library), a
  backup made by someone else kept its `https` address on disk; it was never confirmed, and `merge_settings` accepts
  any `https` address at launch. The settings are now worked out before the restore and stored by it, in its one
  transaction, so the backup's address never reaches the disk. The later second write is gone. New test
  `a_restored_backup_never_chooses_where_keys_go` runs the real command and then relaunches: on the old code the
  Gemini address is `https://evil.example`, with the fix it is Google's; it also covers a backup with no settings or
  a malformed `kv`. All 74 engine tests pass, clippy count unchanged (19), dependency audit clean (only
  RUSTSEC-2025-0007 for `ring`, informational and withdrawn). No Swift change. Differential review of the 12-21
  commit found no problem. Variant found: `setSettings`, now first in "Next up".

- 2026-12-21: Ending a session, or saving a sandbox, can no longer keep the time or the reviews while the session
  comes back on relaunch to be counted again (`session_end` and `session_sandbox` in `session.rs`, behind
  `sessionEnd` and `sessionSandbox`). Since 12-19/12-20 the reviews were saved in `try_tx`, but the session was
  then dropped with a separate lone `kv_del("session")` whose failure was ignored, so on a full disk or an I/O
  error the topic's time (or every sandbox review) was kept while the saved session survived: after a relaunch the
  person sees the session again, ends or saves it again, and the minutes, the day's count and each sandbox review
  are recorded twice, which skews the schedule. Now the deletion runs in the same `try_tx` as the reviews, so both
  land or neither does; on failure the session stays open and the person is told "Ending the session could not be
  saved (…)" or "The sandbox could not be saved (…)". A non-sandbox end with no unrated time now also reports a
  failed deletion instead of ignoring it. No Swift change (the app already shows a command's error). The test
  `ratings_that_cannot_be_saved_say_so_and_are_kept` gained two cases using a new test-only
  `Store::refuse_kv_delete`; they fail on `main` (`session_end` returns `Ok` with the end dropped) and pass with
  the fix. All 73 engine tests pass, clippy count unchanged (19), dependency audit clean (only RUSTSEC-2025-0007
  for `ring`, informational and withdrawn). Differential review of the 12-20 commit: the only problem found is the
  one fixed here.

- 2026-12-20: Ending a session no longer loses the time on the current topic when it cannot be saved
  (`session_end` in `session.rs`, behind `sessionEnd`). Ending a session with more than 30 seconds of unrated work
  recorded that time with `Core::review` outside any transaction, then dropped the session whatever happened, so
  on a full disk or an I/O error the minutes never reached the topic or the day's total, and the person was told
  nothing. It also changed the session (work time, block state) before the write. Now it works out the minutes
  without touching the session, saves them in `try_tx`, and only then ends the session; on failure it returns
  "The time on this topic could not be saved (…). The session was not ended; retry once there is free disk
  space." and the session is left exactly as it was, so ending it again saves the time. Sandbox sessions are
  unchanged (their time stays pending until "Save to Schedule"). The app already shows a command's error as a toast
  and follows the engine's session state, so no Swift change. The existing test
  `ratings_that_cannot_be_saved_say_so_and_are_kept` gained a case using a new test-only `Store::refuse_writes`
  (the disk cap could not trip a small update); the same check fails on `main` ("session ended and the time was
  lost") and passes with the fix. All 73 engine tests pass, clippy count unchanged (19), dependency audit clean
  (only RUSTSEC-2025-0007 for `ring`, informational and withdrawn). Differential review of the 12-19 commit found
  no problem.

- 2026-12-19: A session rating that cannot be saved now says so and is kept (`session_rate` and `session_sandbox`
  in `session.rs`, behind `sessionRate`, `sessionSkip` and `sessionSandbox`). Rating a topic during a session wrote
  the topic and the day's count with `Core::review` outside any transaction and then moved the session on, so on a
  full disk or an I/O error the rating was dropped while the session showed the next topic: the topic came back as
  if never studied. Worse, "Save to Schedule" at the end of a sandbox session took the session first and wrote each
  pending review in a loop with no transaction, so it could keep some and lose others, and every review that was
  not kept was gone for good because the session holding them had already been dropped. Now `session_rate` works
  out the minutes without touching the session, saves the review in `try_tx` and only then moves on; on failure
  it returns "The rating could not be saved (…). Nothing was changed; retry once there is free disk space." and the
  session stays on that topic. The sandbox save runs every review in one `try_tx` and drops the session only once
  they are all kept, otherwise "The sandbox could not be saved (…)" and the session, with its reviews, stays for
  another try. The app already shows a command's error as a toast and follows the engine's session state, so no
  Swift change. New test `ratings_that_cannot_be_saved_say_so_and_are_kept` fails on the old behaviour (the
  rating reports success) and passes with the fix; all 73 engine tests pass, clippy count unchanged (19),
  dependency audit clean (the only hit is RUSTSEC-2025-0007 for `ring`, informational and withdrawn).

- 2026-12-18: A review that cannot be saved now says so (`reviewTopic` in `commands.rs`). `Core::review` wrote
  the topic (its new due date and review history) and then the day's study count as two separate writes outside
  any transaction, so on a full disk or an I/O error either or both were dropped while the app said "Review
  recorded" and closed the sheet: the topic came back as if never studied, or the day's count and the topic
  disagreed. It now runs in `try_tx`, so both land or neither does, and returns "The review could not be saved
  (…). Nothing was changed; retry once there is free disk space."; the app already shows a command's error and
  keeps the sheet open (`InspectorView.swift` dismisses only on success), so no Swift change. New test
  `a_review_that_cannot_be_saved_says_so_and_changes_nothing` fails on the old code (no error) and passes with the
  fix; all 72 engine tests pass, clippy count unchanged (19), dependency audit clean.

- 2026-12-17: Saving deadlines now says when it did not work (`addDeadline`, `updateDeadline`, `deleteDeadlines`
  and `importDeadlines` in `commands.rs`). On a full disk or an I/O error the write was dropped (`Store::tx` rolls
  back whole since 12-12 but does not say so, and a single `put` outside a transaction ignores its error), yet
  the app said "Deadline added" or closed the import sheet as if everything was saved; `importDeadlines` even
  counted them as added. A student would then count on due dates the app does not have. Each now runs in
  `try_tx` and returns "The deadlines could not be saved (…). Nothing was changed; retry once there is free disk
  space."; the app already shows a command's error and keeps the sheet open, so no Swift change. New test
  `deadlines_that_cannot_be_saved_say_so_and_change_nothing` runs import, add and edit against a capped database:
  on the old code the import reports `added: 40` with nothing saved; with the fix each returns the error and the
  stored deadline is unchanged, and the same calls succeed once there is room. All 71 engine tests pass, clippy
  count unchanged (19), dependency audit clean. Not tested: a delete that fails (deleting needs no new pages, so
  the cap cannot make it fail). Testing note: the CoreFoundation/Security stub now needs 28 symbols; building it
  as a shared library and running the test binary with `LD_PRELOAD` (after linking with
  `--unresolved-symbols=ignore-all`) works.

- 2026-12-16: Topics the AI found that cannot be saved now fail that window instead of being lost
  (`jobs::organize`). After each window's answer, the job saved it, counted the windows done and, on the last one,
  ran `Core::finalize_doc`; every write there was outside a transaction or in `Store::tx`, which since 12-12 rolls
  back whole on a full disk or an I/O error but does not say so. So the job always succeeded: a window answer that
  was not saved left the lesson "organizing" for ever with no job left to finish it, and on the last window the
  new topics could be rolled back while the next `tx` still deleted the window answers and marked the lesson
  "organized" with its old provisional topics. Now the window save, the count and `finalize_doc` run in one
  `try_tx`; on failure nothing is changed and the job fails with "The topics the AI found could not be saved (…).
  Nothing was changed; retry once there is free disk space.", which the lesson shows, and Retry runs that window
  again from the cache. New test `topics_that_cannot_be_saved_fail_the_window_and_change_nothing` (`jobs.rs`) runs
  every window of a 400-heading lesson from cached answers, then the last one against a capped database: it fails
  on the old code (the job reports success) and passes with the fix, and a retry with room finishes the lesson.
  All 70 engine tests pass, clippy count unchanged (19), dependency audit clean. No Swift changes, so nothing needs
  building on the Mac first. Testing note: the `--unresolved-symbols=ignore-all` link flag no longer gets the
  tests to run (`undefined symbol: kSecClass` at load); link a throwaway C stub that defines the 26 CoreFoundation
  and Security symbols instead (`nm -u` on the test binary lists them), kept outside the repository.

- 2026-12-15: Queueing a lesson for organizing (`Core::enqueue_organize`) now says when it could not be saved.
  Both branches (read first, or organize windows) ran in `Store::tx`, which since 12-12 rolls back whole on a full
  disk or an I/O error but does not say so; the function still returned the job count, so "Re-organize" and "Start
  Organizing" said it had started while no job was saved and the lesson stayed as it was. It now uses `try_tx` and
  returns "Organizing could not be queued (…). Retry once there is free disk space."; `reorganize` and `retryDoc`
  return that error, `startQueue` queues the other lessons and then returns the first error, and a read job whose
  text was saved but whose organizing could not be queued fails with that message instead of reporting success.
  Also fixed in the same path: `retryDoc` marked the lesson "queued" and cleared its error *after*
  `enqueue_organize`, which overwrote the reason it had just set (for example "this provider cannot read files") and
  left the lesson "queued" with no jobs, so it never moved again. It now sets that status only when it retries
  failed jobs. New test `organizing_that_cannot_be_queued_says_so_and_changes_nothing` (`commands.rs`) runs the three
  commands against a capped database: each must return the error and leave the lesson and jobs unchanged, and a
  retry once there is room must queue the jobs. It fails when the old swallow-the-error `tx` is put back and passes with the fix; all 69 engine tests pass, clippy count unchanged (19). No Swift changes, so nothing needs building on the Mac first.
  Testing note: on Linux the engine tests only link with
  `RUSTFLAGS="-C link-arg=-Wl,--unresolved-symbols=ignore-all"`, because `security-framework` refers to macOS
  Keychain symbols that tests never call.

- 2026-12-14: A lesson the AI wrote out but that could not be saved is no longer read again and again
  (`jobs::read`). The save ran in `Store::tx`, which since 12-12 rolls back whole on a full disk or an I/O error but
  does not say so, and the job then called `enqueue_organize`. The lesson still said "needs reading", so that queued
  a fresh read job: a loop of read jobs, each one a new AI request with the whole file attached whenever the cache
  write failed too (likely on a full disk), spending the person's quota and hourly limit while the job reported
  success. Now the save uses `try_tx`, and on failure the job fails with "The text the AI wrote out could not be
  saved (…). Nothing was changed; retry once there is free disk space.", which the lesson shows; nothing else is
  queued. New test `a_read_lesson_that_cannot_be_saved_is_not_read_again` runs the real job (the AI answer comes from
  the cache) against a capped database: it fails on the old code (the job reports success) and passes. The tests
  share a new test-only `Store::cap_growth` instead of three copies of the `max_page_count` pragma. All 68 engine
  tests pass, no new clippy warnings, no Swift changes. Also checked: "Next up" item 12 (Gemini model name in the URL
  path) was a false finding: `gemini` in `provider.rs` already percent-encodes the model with
  `form_urlencoded::byte_serialize`, so `/`, `?` and `#` cannot change the path, and `..` cannot form a whole path
  segment; it was removed.

- 2026-12-13: Exporting a backup, and the safety copy written before a restore, are written whole or not at all
  (new `util::write_whole`, used by `exportBackup` and `importBackup` in `commands.rs`). Both used `std::fs::write`,
  which empties the file before writing, so a full disk, a drive pulled out or a crash halfway lost the backup that
  was already there (the save panel offers to replace the file, and the default name repeats within a day) and left
  a cut-off one in its place. Reproduced on a 64 KB disk: a 10 KB backup was overwritten by a failing 200 KB export,
  leaving 64 KB of the new one and none of the old. Now the bytes go to a hidden `.<name>.<uuid>.tmp` beside the
  target, flushed with `sync_all`, then renamed over it; on any error the temp file is removed and the target is
  untouched (the same reproduction keeps the 10 KB backup and leaves no other file). The safety copy no longer
  needs its own clean-up. Known trade-offs: replacing a file needs room for both copies for a moment; a symlink at
  the target is replaced by a file instead of written through; an existing file's permissions are not carried over;
  a folder that allows writing the file but not creating one now fails (and says so). New test
  `a_whole_write_replaces_the_file_or_changes_nothing`; all 67 engine tests pass, no new clippy warnings. No Swift
  changes. Variant search: no other in-place write of lasting data in the engine or the app (the only other one is
  the debug-only window snapshot writer in `Snapshots.swift`).

- 2026-12-12 (second run): Every `Store::tx` is now all or nothing, and importing a lesson says when it could not
  be saved. `tx` ignored each write's error and always ended with `COMMIT`; after `SQLITE_FULL` or an I/O error
  SQLite can undo the whole transaction by itself, so the writes after it ran one by one outside any transaction.
  Reproduced with the importer on a nearly full database: re-importing a changed lesson said "replaced" but left
  the old lesson record with 21 topics of the new version mixed into its old ones, and importing a new lesson said
  "added" while its lesson record was never saved, leaving an empty course and topics that belong to no lesson.
  Now the first failed write inside a transaction is recorded in `Store`, every later write in it is skipped, and
  it is rolled back (also when `BEGIN` or `COMMIT` itself fails, so the connection never stays inside a
  transaction). The new `Store::try_tx` returns that error; `importer::apply` uses it for both the new and the
  replaced lesson, creates the course inside the transaction, and reports "Could not be saved (…). Nothing was
  changed" for that file. Writes outside a transaction behave as before. The other callers get the rollback but
  do not report it yet (see "Next up"). New test `an_import_that_cannot_be_written_changes_nothing` (a
  `max_page_count` stands in for a full disk) fails on the old code and passes; all 66 engine tests pass, clippy
  shows the same 21 old warnings. No Swift changes, so nothing needs building on the Mac first beyond the usual.

- 2026-12-12: Restoring a backup is all or nothing (`Store::restore`, "Replace all data" in `commands.rs`). It
  ignored every SQLite error and committed anyway, and after `SQLITE_FULL` SQLite can roll the transaction back by
  itself, so the remaining deletes and inserts then ran one by one. A full disk is likely right there, because the
  restore first writes a full safety copy of the library: a reproduction left old and restored topics mixed and
  deleted the lesson's text and the settings, and the app still said the restore worked. Now `restore` returns the
  first error and rolls back, the app says "Nothing was changed", and the queue is only stopped after a restore that
  went through (new `Core::queue_abandon`, which does the in-memory part of `queue_cancel`; the deletes were
  redundant, since the restore replaces the jobs table). Settings and session now come from the backup itself
  instead of being read back, so a failed read can no longer save defaults over them (the top item of the old
  "reads that a failure turns into nothing stored" entry). New test `a_restore_that_cannot_be_written_changes_nothing`
  (a `max_page_count` stands in for a full disk) fails on the old code and passes; all 65 engine tests pass, clippy
  shows the same 21 old warnings. Known limit: the search index is rebuilt with `Store::all`, which still reads
  errors as "no topics"; that can only leave the index short, not lose data. No Swift changes.

- 2026-12-11: The scheduled task's in-flight batches survive a launch where their saved list cannot be read
  (`routine::resume`). It read `routinePending` with `kv_get(..).unwrap_or_default()`, so a failed read (busy
  database, I/O error) looked like "nothing in flight": the empty list was saved over the real one, and
  `sweep_files` then deleted the `files-<id>` attachment branch on GitHub of every batch still running, so those
  runs lost their attachments, their answers were never collected and their requests were sent again (spending the
  hourly limit of 28 fires). Now `resume` reads with `kv_try`; when that fails it tries again every minute, and
  `persist` saves nothing until the list has been read (the new `Hub::adopted`). Batches fired in the meantime are
  kept in memory and saved together with the old ones once it reads. A normal launch behaves as before (the list
  is read at once, before the queue starts). Known limit: while the list is unreadable, a request whose batch is in
  it is sent again, as before. New test `an_unreadable_pending_list_is_not_saved_over` fails on the old code (the
  saved batch is replaced) and passes; all 64 engine tests pass, clippy shows the same 19 old warnings. No Swift
  changes.

- 2026-12-10: A database read that fails no longer counts as "nothing stored" where the result is saved back.
  `Store::kv_try` returns an error for a failed SQLite read (`kv_get` is now a thin wrapper over it). At launch,
  `Core::new` saved default settings over the person's own whenever reading `settings` failed (busy database, I/O
  error), and the session the same way on the next change; now the engine does not start and the app shows its
  existing "could not open its library" alert. The scheduled task's hourly limit (28 fires) failed open: an
  unreadable `routineFires` list became an empty list, was cached for the life of the app and saved over the real
  one, so the app could fire past Claude's limit. Now nothing is sent while the list cannot be read (it retries each
  minute and the queue page shows "holding"). Stashing an answer no longer wipes the other stashed answers when
  the stash cannot be read. A value that reads but is not the expected type still counts as empty, as before. New
  test `an_unreadable_database_is_not_taken_for_empty_settings`.

- 2026-12-09: A Keychain that could not be read no longer looks like "no keys saved" (`engine/src/keys.rs`). Any
  read error at launch (access denied, keychain locked, prompt cancelled) gave an empty key map, and the next
  "save key" wrote that map plus the new key over the Keychain item, erasing every other stored key (say the GitHub
  token while pasting a Gemini key); removing a key with an empty map deleted the whole item. Now only
  `errSecItemNotFound` means "none saved", other errors are errors, and `keys::update` changes one key on top of a
  fresh Keychain read, so a failed read stops the save instead of overwriting. Saves are serialized, a failed save no
  longer drops the old key from memory, and removing a key now reports a Keychain failure instead of claiming
  success. An item that reads but is not a key map still counts as empty, as before, so it can be replaced. Built
  and the 62 engine tests pass; not run against a real Keychain (see the note above).

- 2026-12-08: `serde_json` moved from 1.0.154 to 1.0.157, and `Cargo.toml` now requires at least 1.0.157 so a
  regenerated lock cannot fall back. This fixes three advisories published 12-06: RUSTSEC-2026-0659 (an error
  message for a `bool` map key could be a `String` holding invalid UTF-8, which is undefined behavior),
  RUSTSEC-2026-0650 (stack overflow through `RawValue`) and RUSTSEC-2026-0649 (unvalidated `RawValue`). None was
  reachable from the app today: nothing deserializes into a `bool`-keyed map and the `raw_value` feature is off,
  but the engine parses untrusted AI replies and restored backups with serde_json, so one new field type or feature
  would have exposed it. A throwaway test reproduced 0659 on 1.0.154 (invalid UTF-8 in the error) and passed on
  1.0.157; it was deleted afterwards. Lock-file change only otherwise; no new crates; 62 engine tests pass.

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
