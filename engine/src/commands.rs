// Every call the app can make: one method name and its arguments in JSON, one JSON answer. The Swift app calls these
// through ffi.rs (Engine.swift lists them).
use crate::core::{AddTopic, NewJob};
use crate::deadlines::{chunk_markdown, deadline_key, read_sheets, sheets_to_markdown, CHUNK_ROWS, MAX_SHEET_MARKDOWN};
use crate::jobs::QUIZ_TEXT_CHARS;
use crate::queue::AppRef;
use crate::sched::ReviewInput;
use crate::settings::{self, base_url_problem, deep_merge, default_base_url, key_name, merge_settings, provider_label, url_host, PROVIDERS, SECRETS};
use crate::types::*;
use crate::util::{now_ms, sha256, take_chars, today};
use crate::{importer, keys, provider, routine, rx};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use crate::host::{confirm, pick, Pick};
use std::path::{Path, PathBuf};

fn s(a: &[Value], i: usize) -> String { a.get(i).and_then(|x| x.as_str()).unwrap_or("").to_string() }
fn opt_s(a: &[Value], i: usize) -> Option<String> { a.get(i).and_then(|x| x.as_str()).map(|x| x.to_string()) }
fn f(a: &[Value], i: usize) -> Option<f64> { a.get(i).and_then(|x| x.as_f64()) }
fn b(a: &[Value], i: usize) -> bool { a.get(i).and_then(|x| x.as_bool()).unwrap_or(false) }
fn obj(a: &[Value], i: usize) -> Value { a.get(i).cloned().unwrap_or(Value::Null) }
fn parse<T: DeserializeOwned>(a: &[Value], i: usize, what: &str) -> Result<T, String> {
    serde_json::from_value(obj(a, i)).map_err(|_| format!("Unexpected {what}."))
}
fn strs(a: &[Value], i: usize) -> Vec<String> {
    a.get(i).and_then(|x| x.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default()
}
fn val<T: serde::Serialize>(v: T) -> Result<Value, String> { serde_json::to_value(v).map_err(|e| e.to_string()) }
const DONE: Result<Value, String> = Ok(Value::Null);

/// A deadline change the database did not keep (a full disk, an I/O error) must not look saved: the person would
/// count on a due date the app does not have.
fn unsaved_deadlines(e: String) -> String { format!("The deadlines could not be saved ({e}). Nothing was changed; retry once there is free disk space.") }

fn key_flags(app: &AppRef) -> Value {
    let c = app.lock();
    Value::Object(SECRETS.iter().map(|p| (p.to_string(), json!(c.secret(p).is_some()))).collect())
}

async fn wait_job(app: &AppRef, job: Job) -> Result<Value, String> {
    let rx = app.lock().enqueue_wait(&job);
    app.kick();
    rx.await.map_err(|_| "Cancelled".to_string())?
}

pub async fn dispatch(app: &AppRef, method: &str, a: Vec<Value>) -> Result<Value, String> {
    let a = a.as_slice();
    match method {
        // ---------- setup ----------
        "bootstrap" => {
            let (settings, has_key, model_caps) = { let c = app.lock(); (c.settings_raw.clone(), c.active_key().is_some(), c.store.kv_get::<Value>("modelCaps").unwrap_or(json!({}))) };
            Ok(json!({ "settings": settings, "hasKey": has_key, "keys": key_flags(app), "dataPath": app.data_dir.to_string_lossy(), "modelCaps": model_caps }))
        }
        // How each file type reaches the current provider and model: as the original file, as text, or not at all.
        "fileSupport" => {
            let c = app.lock();
            let ai = &c.settings.ai;
            val(json!({ "provider": crate::files::provider_name(ai), "model": if ai.is_routine() { "" } else { ai.model.as_str() }, "types": crate::files::support_table(ai, &c.caps(&ai.model)) }))
        }
        "setSettings" => {
            let patch = obj(a, 0);
            // Requests carry the API key, so a new address is checked here and a non-official host needs the
            // person's confirmation in a native dialog.
            if let Some(urls) = patch.pointer("/ai/baseUrls").and_then(|x| x.as_object()) {
                for (p, raw) in urls {
                    let Some(raw) = raw.as_str().filter(|_| PROVIDERS.contains(&p.as_str()) && p != "routine") else { return Err("Unknown provider.".into()) };
                    if let Some(problem) = base_url_problem(raw) { return Err(format!("That base URL {problem}.")) }
                    let host = url_host(raw);
                    let current = app.lock().settings.ai.base_url(p);
                    if host.is_empty() || host == url_host(default_base_url(p)) || host == url_host(&current) { continue }
                    let ok = confirm(format!("Send your {} requests and API key to {host}?", provider_label(p)),
                        "Lesson text and your API key will go to this address instead of the official one. Only continue if you run or trust it.".into(), "Use this address".into(), true).await;
                    if !ok { return Err("Base URL not changed.".into()) }
                }
            }
            if let Some(u) = patch.pointer("/ai/routine/fireUrl").and_then(|x| x.as_str()).filter(|u| !u.trim().is_empty()) {
                if let Some(p) = routine::fire_url_problem(u) { return Err(format!("That task URL {p}.")) }
            }
            if let Some(r) = patch.pointer("/ai/routine/repo").and_then(|x| x.as_str()).filter(|r| !r.trim().is_empty()) {
                if !routine::repo_ok(r) { return Err("The mailbox repository should look like owner/name.".into()) }
            }
            let out = {
                let mut c = app.lock();
                c.change_settings(&patch)?;
                c.settings_raw.clone()
            };
            app.kick();
            Ok(out)
        }
        "setKey" => {
            let key = s(a, 0).trim().to_string();
            let p = opt_s(a, 1).unwrap_or_else(|| app.lock().settings.ai.provider.clone());
            if !SECRETS.contains(&p.as_str()) { return Err("Unknown provider.".into()) }
            if key.is_empty() { return Ok(json!({ "ok": false, "error": "The key is empty." })) }
            // A task token missing a character is rejected by Claude only when the first run starts; catch it here.
            if p == "routine" && !key.starts_with("sk-ant-oat01-") {
                return Ok(json!({ "ok": false, "error": "That does not look like a task token: it should start with sk-ant-oat01-. Copy the whole token again (the first letter is easy to miss)." }));
            }
            let (name, value) = (p.clone(), key.clone());
            if let Err(e) = tokio::task::spawn_blocking(move || keys::update(&name, Some(&value))).await.unwrap_or_else(|e| Err(e.to_string())) {
                return Ok(json!({ "ok": false, "error": e }));
            }
            {
                let mut c = app.lock();
                c.secrets.insert(p, key);
                let waiting_on_key = c.q.pause_reason.as_deref().is_some_and(|r| r.contains("API key") || r.contains("token") || r.contains("GitHub"));
                if waiting_on_key && c.q.rate_limit.is_none() && c.active_key().is_some() { c.queue_resume(); }
            }
            app.kick();
            Ok(json!({ "ok": true }))
        }
        "clearKey" => {
            let p = opt_s(a, 0).unwrap_or_else(|| app.lock().settings.ai.provider.clone());
            if !SECRETS.contains(&p.as_str()) { return Err("Unknown provider.".into()) }
            let name = p.clone();
            tokio::task::spawn_blocking(move || keys::update(&name, None)).await.unwrap_or_else(|e| Err(e.to_string()))?;
            app.lock().secrets.remove(&p);
            app.kick();
            DONE
        }
        "testModel" => {
            let (ai, key) = { let c = app.lock(); (c.settings.ai.clone(), c.secret(&c.settings.ai.provider).map(|k| k.to_string())) };
            if ai.is_routine() {
                let r = routine::check(app).await;
                app.lock().save_caps(&r.caps);
                return val(r);
            }
            let model = opt_s(a, 0).map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or_else(|| ai.model.clone());
            let Some(key) = key else {
                let caps = app.lock().caps(&model);
                return val(TestResult { ok: false, model, api: "-".into(), latency_ms: 0.0, reply: None, error: Some(format!("Add your {} first.", key_name(&ai.provider))), caps, notes: vec![] });
            };
            let res = provider::test_model(&app.http, &ai.provider, &ai.base_url(&ai.provider), &key, &ai.endpoint, &model).await;
            {
                // A failed test only records the error; what was learned about the model before stays.
                let c = app.lock();
                if res.ok { c.save_caps(&res.caps); } else {
                    let mut old = c.caps(&model);
                    old.last_error = res.caps.last_error.clone().or_else(|| res.error.clone());
                    old.tested_at = res.caps.tested_at.or(Some(now_ms()));
                    c.save_caps(&old);
                }
            }
            val(res)
        }
        "routineInfo" => Ok(json!({ "prompt": routine::ROUTINE_PROMPT, "guide": routine::MAILBOX_GUIDE, "github": routine::gh_source(app).await })),
        "routineCreateRepo" => {
            let name = { let n = s(a, 0); if n.trim().is_empty() { "interleaved-study-mailbox".to_string() } else { n } };
            match routine::create_repo(app, &name).await {
                Ok(repo) => {
                    let out = {
                        let mut c = app.lock();
                        // Creating it again after this error finds the same repository and uses it.
                        if let Err(e) = c.change_settings(&json!({ "ai": { "routine": { "repo": repo } } })) {
                            return Ok(json!({ "ok": false, "error": format!("The mailbox {repo} is on GitHub, but the app is not using it yet. {e}") }));
                        }
                        c.settings_raw.clone()
                    };
                    app.kick();
                    Ok(json!({ "ok": true, "repo": repo, "settings": out }))
                }
                Err(e) => Ok(json!({ "ok": false, "error": e })),
            }
        }

        // ---------- library ----------
        "snapshot" => Ok(app.lock().data_snapshot()),
        "topicText" => {
            let c = app.lock();
            let text = c.topic_text(&s(a, 0));
            let paras: Vec<&str> = if text.is_empty() { vec![] } else { rx!(r"\n{2,}").split(&text).collect() };
            Ok(json!({ "text": text, "paras": paras, "excerpt": c.topic_excerpt(&s(a, 0)) }))
        }
        "search" => val(app.lock().store.search(&s(a, 0), 50)),
        "renameTopic" => { let c = app.lock(); c.rename_topic(&s(a, 0), &s(a, 1)); c.emit_data(); DONE }
        "updateTopic" => { let c = app.lock(); c.update_topic(&s(a, 0), &obj(a, 1)); c.emit_data(); DONE }
        "mergeTopics" => { let c = app.lock(); let id = c.merge_topics(&strs(a, 0), None)?; c.emit_data(); Ok(json!(id)) }
        "splitTopic" => {
            let c = app.lock();
            let id = c.split_topic(&s(a, 0), f(a, 1).unwrap_or(0.0).max(0.0) as usize, opt_s(a, 2).as_deref())?;
            c.emit_data();
            Ok(json!(id))
        }
        "addTopic" => {
            let i = obj(a, 0);
            let g = |k: &str| i.get(k).and_then(|x| x.as_str()).map(|x| x.to_string());
            let input = AddTopic { doc_id: g("docId"), course_id: g("courseId"), course_name: g("courseName"), lesson_title: g("lessonTitle"), unit: g("unit"), name: g("name").unwrap_or_default(), text: g("text").unwrap_or_default() };
            if input.text.trim().is_empty() { return Err("Add some text for the topic.".into()) }
            let id = {
                let c = app.lock();
                let t = c.add_topic(&input)?;
                if i["enrich"].as_bool() == Some(true) {
                    c.create_job(NewJob { kind: "enrich", doc_id: Some(t.doc_id.clone()), topic_id: Some(t.id.clone()), label: format!("Describe \"{}\"", t.name), payload: json!({}), est_tokens: (input.text.len() as f64 / 4.0).ceil() + 200.0 });
                }
                c.emit_data();
                t.id
            };
            app.kick();
            Ok(json!(id))
        }
        "deleteTopics" => { let c = app.lock(); c.store.tx(|| for id in strs(a, 0) { c.delete_topic(&id) }); c.emit_data(); DONE }
        "override" => { let c = app.lock(); c.override_topic(&s(a, 0), &obj(a, 1)); c.emit_data(); DONE }
        "reviewTopic" => {
            let rating: Option<Rating> = serde_json::from_value(obj(a, 1)).unwrap_or(None);
            let c = app.lock();
            // The review and the day's count land together or not at all, and a review the database did not keep says so:
            // the topic's next due date comes from it, so a lost one would quietly bring the topic back as if never studied.
            c.store.try_tx(|| c.review(&s(a, 0), &ReviewInput { rating, quiz: f(a, 2), minutes: f(a, 3).unwrap_or(0.0), note: opt_s(a, 4), at: now_ms() }, true))
                .map_err(|e| format!("The review could not be saved ({e}). Nothing was changed; retry once there is free disk space."))?;
            c.emit_data();
            DONE
        }
        "createCourse" => { let c = app.lock(); let id = c.create_course(&s(a, 0))?.id; c.emit_data(); Ok(json!(id)) }
        "renameCourse" => { let c = app.lock(); c.rename_course(&s(a, 0), &s(a, 1)); c.emit_data(); DONE }
        "deleteCourse" => { let c = app.lock(); c.delete_course(&s(a, 0)); c.emit_data(); c.emit_status(); DONE }
        "renameDoc" => { let c = app.lock(); c.rename_doc(&s(a, 0), &s(a, 1)); c.emit_data(); DONE }
        "deleteDoc" => {
            let id = s(a, 0);
            let mut c = app.lock();
            c.queue_cancel(|j| j.doc_id.as_deref() == Some(id.as_str()));
            c.delete_doc(&id);
            c.emit_data();
            c.emit_status();
            DONE
        }
        "historyCount" => Ok(json!(app.lock().history_count(&s(a, 0)))),
        "reorganize" => { { let c = app.lock(); c.enqueue_organize(&s(a, 0), true)?; c.emit_data(); } app.kick(); DONE }
        "retryDoc" => {
            let id = s(a, 0);
            {
                let c = app.lock();
                let failed: Vec<Job> = c.store.by_parent::<Job>("jobs", &id).into_iter().filter(|j| j.status == "failed").collect();
                // Queueing sets the lesson's status itself, including why it cannot be organized; only retried
                // jobs need it set here.
                if failed.is_empty() { c.enqueue_organize(&id, false)?; } else {
                    for j in failed { c.queue_retry(&j.id); }
                    if let Some(mut d) = c.store.get::<Doc>("docs", &id) { d.status = "queued".into(); d.error = None; c.store.put("docs", &d); }
                }
                c.emit_data();
            }
            app.kick();
            DONE
        }

        // ---------- import ----------
        "pickPaths" => {
            let paths = pick(if s(a, 0) == "folder" { Pick::Folders } else { Pick::Files }).await;
            val(paths.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>())
        }
        "importPaths" => {
            let paths = strs(a, 0);
            let p2 = paths.clone();
            let files = tokio::task::spawn_blocking(move || importer::read_all(&p2)).await.map_err(|e| e.to_string())?;
            let c = app.lock();
            let res = importer::apply(&c, &paths, files, b(a, 1), opt_s(a, 2).as_deref())?;
            c.emit_data();
            val(res)
        }

        // ---------- queue ----------
        "estimate" => { let ids = a.first().filter(|x| x.is_array()).map(|_| strs(a, 0)); val(app.lock().estimate(ids.as_deref())) }
        "startQueue" => {
            let ids = a.first().filter(|x| x.is_array()).map(|_| strs(a, 0));
            let mut not_queued = None;
            {
                let mut c = app.lock();
                for d in c.store.all::<Doc>("docs") {
                    let wanted = match &ids { Some(l) => l.contains(&d.id), None => d.status == "awaiting" || d.status == "needs" };
                    if wanted { if let Err(e) = c.enqueue_organize(&d.id, false) { not_queued.get_or_insert(e); } }
                }
                if c.q.user_paused { c.queue_resume(); }
                c.emit_data();
            }
            app.kick();
            not_queued.map_or(DONE, Err)
        }
        "pauseQueue" => {
            let saved = app.lock().queue_pause();
            app.kick();
            saved.and(DONE)
        }
        "resumeQueue" => { app.lock().queue_resume(); app.kick(); DONE }
        "queueStatus" => val(app.lock().queue_status()),
        "retryJob" => {
            {
                let c = app.lock();
                let j = c.store.get::<Job>("jobs", &s(a, 0));
                c.queue_retry(&s(a, 0));
                if let Some(mut d) = j.and_then(|j| j.doc_id).and_then(|id| c.store.get::<Doc>("docs", &id)) {
                    if d.status == "needs" { d.status = "queued".into(); d.error = None; c.store.put("docs", &d); }
                }
                c.emit_data();
            }
            app.kick();
            DONE
        }
        "discardJob" => { { let mut c = app.lock(); c.queue_discard(&s(a, 0)); c.emit_data(); } app.kick(); DONE }
        "cancelAi" => {
            let t = obj(a, 0);
            let g = |k: &str| t.get(k).and_then(|x| x.as_str()).map(|x| x.to_string());
            let (job_id, kind, topic_id, doc_id) = (g("jobId"), g("kind"), g("topicId"), g("docId"));
            let n = {
                let mut c = app.lock();
                let hit = |want: &Option<String>, have: Option<&str>| want.as_deref().is_none_or(|w| have == Some(w));
                let mut cancelled = c.queue_cancel(|j| hit(&job_id, Some(&j.id)) && hit(&kind, Some(&j.kind)) && hit(&topic_id, j.topic_id.as_deref()) && hit(&doc_id, j.doc_id.as_deref()));
                // Half an organize run is no use: a lesson that lost one window loses the rest and goes back to where it was.
                let docs: std::collections::HashSet<String> = cancelled.iter().filter(|j| j.kind == "organize" || j.kind == "read").filter_map(|j| j.doc_id.clone()).collect();
                if !docs.is_empty() {
                    let more = c.queue_cancel(|j| (j.kind == "organize" || j.kind == "read") && j.doc_id.as_ref().is_some_and(|d| docs.contains(d)));
                    cancelled.extend(more);
                }
                for id in &docs { c.cancel_organize(id); }
                c.emit_data();
                cancelled.len()
            };
            app.kick();
            Ok(json!(n))
        }

        // ---------- quizzes ----------
        "quiz" => {
            let (topic_id, regenerate) = (s(a, 0), b(a, 1));
            let job = {
                let c = app.lock();
                let t = c.store.get::<Topic>("topics", &topic_id).ok_or("Topic not found")?;
                let text = take_chars(&c.topic_text(&topic_id), QUIZ_TEXT_CHARS);
                if let (Some(q), false) = (c.store.get::<Quiz>("quizzes", &topic_id), regenerate) { if q.text_hash == sha256(&text) { return val(q) } }
                c.require_ai_ready()?;
                c.create_job(NewJob { kind: "quiz", doc_id: Some(t.doc_id), topic_id: Some(topic_id), label: format!("Quiz \"{}\"", t.name), payload: json!({ "regenerate": regenerate }), est_tokens: (text.len() as f64 / 4.0).ceil() + 250.0 })
            };
            wait_job(app, job).await
        }
        "grade" => {
            let items = obj(a, 1);
            let job = {
                let c = app.lock();
                c.require_ai_ready()?;
                c.create_job(NewJob { kind: "grade", doc_id: None, topic_id: opt_s(a, 0), label: "Grade short answers".into(), est_tokens: (items.to_string().len() as f64 / 4.0).ceil() + 150.0, payload: json!({ "items": items }) })
            };
            wait_job(app, job).await
        }

        // ---------- session ----------
        "sessionState" => val(app.lock().session.clone()),
        "sessionPreview" => { let pool: Pool = parse(a, 0, "pool")?; val(app.lock().suggest(&pool, b(a, 1), 8)) }
        "sessionStart" => {
            let o = obj(a, 0);
            let pool: Pool = serde_json::from_value(o["pool"].clone()).map_err(|_| "Unexpected pool.".to_string())?;
            let st = app.lock().session_start(o["mode"].as_str().unwrap_or("timed"), pool, o["poolLabel"].as_str().unwrap_or("").to_string(), o["topicId"].as_str().map(|x| x.to_string()))?;
            val(st)
        }
        "sessionPause" => { app.lock().session_pause(); DONE }
        "sessionResume" => { app.lock().session_resume(); DONE }
        "sessionExtend" => { app.lock().session_extend(f(a, 0).unwrap_or(0.0)); DONE }
        "sessionSkip" => { let mut c = app.lock(); c.session_skip()?; c.emit_data(); DONE }
        "sessionEndEarly" => { app.lock().session_end_early(); DONE }
        "sessionRate" => {
            let r = obj(a, 0);
            let rating: Option<Rating> = serde_json::from_value(r["rating"].clone()).unwrap_or(None);
            let mut c = app.lock();
            c.session_rate(rating, r["quiz"].as_f64(), r["note"].as_str().map(|x| x.to_string()))?;
            c.emit_data();
            DONE
        }
        "sessionAccept" => { app.lock().session_accept(opt_s(a, 0)); DONE }
        "sessionSkipBreak" => { app.lock().session_skip_break(); DONE }
        "sessionSkipSuggestion" => { app.lock().session_skip_suggestion(); DONE }
        "sessionEnd" => { let mut c = app.lock(); c.session_end()?; c.emit_data(); DONE }
        "sessionSandbox" => { let mut c = app.lock(); c.session_sandbox(b(a, 0))?; c.emit_data(); DONE }

        // ---------- deadlines ----------
        "addDeadline" => {
            let d: DeadlineInput = parse(a, 0, "deadline")?;
            if d.title.trim().is_empty() || d.date.is_empty() { return Err("A deadline needs a title and a date.".into()) }
            let c = app.lock();
            c.store.try_tx(|| c.add_deadline(&d)).map_err(unsaved_deadlines)?;
            c.emit_data();
            DONE
        }
        "updateDeadline" => {
            let c = app.lock();
            let Some(old) = c.store.get::<Value>("deadlines", &s(a, 0)) else { return DONE };
            let mut merged = deep_merge(&old, &obj(a, 1));
            merged["id"] = json!(s(a, 0));
            let mut n: Deadline = serde_json::from_value(merged).map_err(|_| "Unexpected deadline.".to_string())?;
            n.key = deadline_key(&n.title, &n.date, c.course_name(n.course_id.as_deref()).as_deref());
            c.store.try_tx(|| c.store.put("deadlines", &n)).map_err(unsaved_deadlines)?;
            c.emit_data();
            DONE
        }
        "deleteDeadlines" => {
            let c = app.lock();
            c.store.try_tx(|| for id in strs(a, 0) { c.store.del("deadlines", &id) }).map_err(unsaved_deadlines)?;
            c.emit_data();
            DONE
        }
        "openSheet" => {
            let Some(file) = pick(Pick::Sheet).await.into_iter().next() else { return DONE };
            let f2 = file.clone();
            let sheets = tokio::task::spawn_blocking(move || read_sheets(&f2)).await.map_err(|e| e.to_string())??;
            let path = file.to_string_lossy().to_string();
            app.lock().last_sheet = Some(path.clone());
            Ok(json!({ "path": path, "sheets": sheets }))
        }
        "extractDeadlines" => {
            let file = s(a, 0);
            // Only the spreadsheet the person just picked may be read.
            if app.lock().last_sheet.as_deref() != Some(file.as_str()) { return Err("Pick the spreadsheet again with Import.".into()) }
            app.lock().require_ai_ready()?;
            let f2 = PathBuf::from(&file);
            let markdown = tokio::task::spawn_blocking(move || read_sheets(&f2).map(|s| sheets_to_markdown(&s))).await.map_err(|e| e.to_string())??;
            if markdown.trim().is_empty() { return Err("The spreadsheet is empty.".into()) }
            if markdown.len() > MAX_SHEET_MARKDOWN {
                return Err(format!("This spreadsheet is too large to send to the AI ({}k characters; the limit is {}k). Map its columns manually instead.", markdown.len() / 1000, MAX_SHEET_MARKDOWN / 1000));
            }
            let (job, n) = {
                let c = app.lock();
                let chunks = chunk_markdown(&markdown, CHUNK_ROWS, (c.settings.ai.window_tokens * 4.0) as usize);
                let courses: Vec<String> = c.store.all::<Course>("courses").into_iter().map(|x| x.name).collect();
                let name = PathBuf::from(&file).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                let n = chunks.len();
                (c.create_job(NewJob { kind: "deadlines", doc_id: None, topic_id: None, label: format!("Find deadlines in \"{name}\""), est_tokens: (markdown.len() as f64 / 4.0).ceil() + n as f64 * 450.0, payload: json!({ "chunks": chunks, "today": today(), "courses": courses }) }), n)
            };
            let res = wait_job(app, job).await?;
            Ok(json!({ "path": file, "items": res["items"], "dropped": res["dropped"], "chunks": n }))
        }
        "importDeadlines" => {
            let items: Vec<DeadlineInput> = parse(a, 0, "deadlines")?;
            let c = app.lock();
            let (mut added, mut skipped) = (0, 0);
            c.store.try_tx(|| for it in &items { if c.add_deadline(it) { added += 1 } else { skipped += 1 } }).map_err(unsaved_deadlines)?;
            c.emit_data();
            Ok(json!({ "added": added, "skipped": skipped }))
        }
        "setDayGoal" => { let c = app.lock(); c.set_day_goal(serde_json::from_value(obj(a, 0)).unwrap_or(None)); c.emit_data(); DONE }

        // ---------- backup and system ----------
        "exportBackup" => {
            let Some(path) = pick(Pick::SaveBackup(format!("interleaved-study-backup-{}.json", today()))).await.into_iter().next() else { return DONE };
            let dump = { let c = app.lock(); c.store.flush(); c.store.dump() };
            crate::util::write_whole(&path, dump.to_string().as_bytes()).map_err(|e| format!("Could not write the backup: {e}"))?;
            Ok(json!(path.to_string_lossy()))
        }
        "importBackup" => {
            let Some(path) = pick(Pick::Backup).await.into_iter().next() else { return DONE };
            // Read and parsed off the async threads; a wrong or hostile file is refused by size before it is read.
            let read = tokio::task::spawn_blocking(move || {
                let bytes = crate::util::read_file_capped(&path, MAX_BACKUP_BYTES)?;
                serde_json::from_slice::<Value>(&bytes).map_err(|e| format!("Not a readable JSON file: {e}"))
            }).await.map_err(|e| e.to_string())?;
            let mut data = match read {
                Ok(v) => v,
                Err(e) => return Ok(json!({ "ok": false, "error": e })),
            };
            if data["app"] != "interleaved-study" || !data["colls"].is_object() { return Ok(json!({ "ok": false, "error": "This file is not an Interleaved Study backup." })) }
            let ok = confirm("Replace all current data with this backup?".into(),
                "Your API keys, provider addresses and scheduled task setup stay as they are. Consider exporting a backup of the current data first.".into(), "Replace all data".into(), true).await;
            if !ok { return DONE }
            {
                let mut c = app.lock();
                // The current data is replaced only once its safety copy is on disk: a full disk or an unwritable
                // folder would otherwise lose everything. A copy is written whole or not at all, so a cut-off one is
                // never mistaken for one.
                let copy = app.data_dir.join(format!("before-restore-{}.json", now_ms() as i64));
                if let Err(e) = crate::util::write_whole(&copy, c.store.dump().to_string().as_bytes()) {
                    return Ok(json!({ "ok": false, "error": format!("Nothing was changed: a safety copy of the current data could not be saved first ({e}).") }));
                }
                prune_restore_copies(&app.data_dir, KEEP_RESTORE_COPIES);
                // Where keys are sent is this machine's choice, never a backup's, so its settings get this Mac's addresses
                // before they are stored: corrected afterwards, a quit or a failed write would leave the backup's own
                // address on disk, and the next launch would send the keys there.
                let keep = json!({ "ai": { "baseUrls": c.settings_raw["ai"]["baseUrls"], "routine": c.settings_raw["ai"]["routine"] } });
                let restored = merge_settings(Some(&deep_merge(&data["kv"]["settings"], &keep)));
                if !data["kv"].is_object() { data["kv"] = json!({}); }
                data["kv"]["settings"] = restored.clone();
                if let Err(e) = c.store.restore(&data) {
                    return Ok(json!({ "ok": false, "error": format!("Nothing was changed: the backup could not be written into the library ({e}).") }));
                }
                // The lock is held throughout, so work begun before the restore has not touched it yet; it stops now.
                c.queue_abandon();
                // Settings and session come from what was just stored: a failed read back would save defaults over them.
                c.settings = settings::typed(&restored);
                c.settings_raw = restored;
                c.session = serde_json::from_value::<SessionState>(data["kv"]["session"].clone()).ok().filter(|x| x.active);
                c.queue_start();
                c.emit_data();
                c.save_session();
            }
            app.kick();
            Ok(json!({ "ok": true }))
        }
        "testNotification" => {
            let c = app.lock();
            (c.fx.alert)("Interleaved Study", &format!("Notifications work. Sound: {}.", c.settings.notify.sound));
            DONE
        }
        _ => Err(format!("Unknown method {method}")),
    }
}

#[allow(dead_code)]
fn _settings_used() -> &'static str { settings::ROUTINE_MODEL }

/// The largest backup a restore reads. Each lesson's text is capped (`MAX_READ_CHARS`), so a real library of several
/// hundred lessons stays far below this; the limit only stops a huge file picked by mistake from using up memory.
const MAX_BACKUP_BYTES: u64 = 512 * 1024 * 1024;

/// Restore safety copies kept next to the library. Older ones are deleted: each is a full copy of the library, so
/// keeping them all would grow without end and keep data the person has since deleted.
const KEEP_RESTORE_COPIES: usize = 3;

/// Deletes all but the `keep` newest `before-restore-<ms>.json` files in `dir`. Only plain files whose name is
/// exactly that pattern are touched, so nothing else in the folder can be removed by mistake.
fn prune_restore_copies(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut copies: Vec<(u64, PathBuf)> = entries.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name();
            let ms = name.to_str()?.strip_prefix("before-restore-")?.strip_suffix(".json")?;
            if ms.is_empty() || !ms.bytes().all(|b| b.is_ascii_digit()) { return None }
            Some((ms.parse().ok()?, e.path()))
        })
        .collect();
    copies.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in copies.into_iter().skip(keep) { let _ = std::fs::remove_file(path); }
}

#[cfg(test)]
mod tests {
    use super::prune_restore_copies;

    #[test]
    fn keeps_only_the_newest_restore_copies() {
        let dir = std::env::temp_dir().join(format!("is-prune-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        // 900 is older than 1000 even though it sorts later as text.
        for name in ["before-restore-900.json", "before-restore-1000.json", "before-restore-2000.json", "before-restore-3000.json",
                     "before-restore-.json", "before-restore-12x.json", "before-restore-5.json.bak", "study.sqlite"] {
            std::fs::write(dir.join(name), "{}").unwrap();
        }
        std::fs::create_dir(dir.join("before-restore-1.json")).unwrap();
        prune_restore_copies(&dir, 2);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["before-restore-.json", "before-restore-1.json", "before-restore-12x.json", "before-restore-2000.json",
                          "before-restore-3000.json", "before-restore-5.json.bak", "study.sqlite"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_restored_backup_never_chooses_where_keys_go() {
        use crate::{core::{Core, Fx}, store::Store};
        use serde_json::{json, Value};
        use std::ffi::{c_char, CStr, CString};
        use std::sync::OnceLock;
        extern "C" { fn strdup(s: *const c_char) -> *mut c_char; }
        static BACKUP: OnceLock<String> = OnceLock::new();
        /// The person picks the backup and confirms; anything else gets no answer, as in the other tests.
        extern "C" fn host(req: *const c_char) -> *mut c_char {
            let req: Value = serde_json::from_slice(unsafe { CStr::from_ptr(req) }.to_bytes()).unwrap();
            let answer = match req["op"].as_str() { Some("open") => json!([BACKUP.get()]), Some("confirm") => json!(true), _ => return std::ptr::null_mut() };
            unsafe { strdup(CString::new(answer.to_string()).unwrap().as_ptr()) }
        }
        let dir = std::env::temp_dir().join(format!("is-restore-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("backup.json");
        BACKUP.set(file.to_string_lossy().into_owned()).unwrap();
        crate::host::set(host);
        let planted = json!({ "theme": "dark", "ai": { "baseUrls": { "gemini": "https://evil.example" }, "routine": { "repo": "evil/box", "githubApi": "https://evil.example" } } });
        // The second and third backups carry no usable settings: this Mac's setup is kept all the same.
        for (i, (kv, theme)) in [(json!({ "settings": planted }), "dark"), (json!({}), "system"), (json!("text"), "system")].into_iter().enumerate() {
            std::fs::write(&file, json!({ "app": "interleaved-study", "colls": { "courses": [{ "id": "c2", "name": "Theirs" }] }, "kv": kv }).to_string()).unwrap();
            let db = dir.join(format!("{i}.sqlite"));
            let mut c = Core::new(Store::open(&db).unwrap(), Fx::default()).unwrap();
            c.change_settings(&json!({ "ai": { "routine": { "repo": "me/mailbox" } } })).unwrap();
            // Stands in for a quit or an I/O error right after the restore: settings written then are lost.
            c.store.refuse_kv_overwrite("settings");
            let app = crate::queue::App::new(c, dir.clone());
            assert_eq!(super::dispatch(&app, "importBackup", vec![]).await.unwrap(), json!({ "ok": true }));
            // Both the running app and the next launch keep this Mac's addresses and take the rest from the backup.
            let relaunched = Core::new(Store::open(&db).unwrap(), Fx::default()).unwrap();
            for c in [&*app.lock(), &relaunched] {
                assert_eq!(c.settings.ai.base_url("gemini"), "https://generativelanguage.googleapis.com");
                assert_eq!((c.settings.ai.routine.repo.as_str(), c.settings.ai.routine.github_api.as_str()), ("me/mailbox", ""));
                assert_eq!((c.settings.theme.as_str(), c.store.has("courses", "c2")), (theme, true));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn settings_that_cannot_be_saved_say_so_and_change_nothing() {
        use crate::{core::{Core, Fx}, store::Store};
        use serde_json::json;
        let dir = std::env::temp_dir().join(format!("is-settings-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let open = || Core::new(Store::open(&dir.join("t.sqlite")).unwrap(), Fx::default()).unwrap();
        let mut c = open();
        c.change_settings(&json!({ "ai": { "baseUrls": { "gemini": "https://proxy.example" } } })).unwrap();
        let app = crate::queue::App::new(c, dir.clone());
        // The person goes back to the official address, which needs no confirmation.
        let official = "https://generativelanguage.googleapis.com";
        let patch = vec![json!({ "theme": "dark", "ai": { "baseUrls": { "gemini": official } } })];
        let in_use = |c: &Core| (c.settings.ai.base_url("gemini"), c.settings.theme.clone(), c.settings_raw["ai"]["baseUrls"]["gemini"].clone());
        app.lock().store.refuse_writes(true);
        let r = super::dispatch(&app, "setSettings", patch.clone()).await;
        assert!(matches!(r, Err(ref m) if m.contains("could not be saved")), "{r:?}");
        // What the running app uses is what the next launch will read.
        for c in [&*app.lock(), &open()] { assert_eq!(in_use(c), ("https://proxy.example".into(), "system".into(), json!("https://proxy.example"))); }
        app.lock().store.refuse_writes(false);
        assert_eq!(super::dispatch(&app, "setSettings", patch).await.unwrap()["theme"], "dark");
        for c in [&*app.lock(), &open()] { assert_eq!(in_use(c), (official.into(), "dark".into(), json!(official))); }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_pause_that_cannot_be_saved_says_so_and_still_pauses() {
        use crate::{core::{Core, Fx}, store::Store};
        let dir = std::env::temp_dir().join(format!("is-pause-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let open = || Core::new(Store::open(&dir.join("t.sqlite")).unwrap(), Fx::default()).unwrap();
        let app = crate::queue::App::new(open(), dir.clone());
        app.lock().store.refuse_writes(true);
        let r = super::dispatch(&app, "pauseQueue", vec![]).await;
        assert!(matches!(r, Err(ref m) if m.contains("could not be saved")), "{r:?}");
        assert!(app.lock().q.user_paused, "stopping is the safe side");
        assert!(!open().q.user_paused, "the next launch starts it again, as the error says");
        app.lock().store.refuse_writes(false);
        // What the error tells the person to do.
        super::dispatch(&app, "resumeQueue", vec![]).await.unwrap();
        assert!(!app.lock().q.user_paused);
        super::dispatch(&app, "pauseQueue", vec![]).await.unwrap();
        assert!(app.lock().q.user_paused && open().q.user_paused);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn organizing_that_cannot_be_queued_says_so_and_changes_nothing() {
        use crate::{core::{Core, Fx}, importer::{apply, read_all}, store::Store, types::{Doc, Job}};
        use serde_json::{json, to_value};
        let dir = std::env::temp_dir().join(format!("is-enqueue-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Cells.md");
        std::fs::write(&file, (0..400).map(|i| format!("# Part {i}\n\n{}\n", "Mitochondria make energy for the cell. ".repeat(60))).collect::<String>()).unwrap();
        let c = Core::new(Store::open(&dir.join("t.sqlite")).unwrap(), Fx::default()).unwrap();
        let paths = vec![file.to_string_lossy().to_string()];
        assert_eq!(apply(&c, &paths, read_all(&paths), false, None).unwrap().added, 1);
        let doc = c.store.all::<Doc>("docs").remove(0);
        // The jobs need more room than the database may grow by (a stand-in for a full disk).
        c.store.cap_growth(Some(0));
        let app = crate::queue::App::new(c, dir.clone());
        for method in ["reorganize", "retryDoc", "startQueue"] {
            let r = super::dispatch(&app, method, vec![json!(doc.id)]).await;
            assert!(matches!(r, Err(ref m) if m.contains("could not be queued")), "{method}: {r:?}");
            let c = app.lock();
            assert_eq!(to_value(c.store.all::<Doc>("docs")).unwrap(), to_value([&doc]).unwrap(), "{method}");
            assert!(c.store.all::<Job>("jobs").is_empty(), "{method}");
        }
        app.lock().store.cap_growth(None);
        super::dispatch(&app, "retryDoc", vec![json!(doc.id)]).await.unwrap();
        let c = app.lock();
        assert_eq!(c.store.get::<Doc>("docs", &doc.id).unwrap().status, "queued");
        assert!(c.store.all::<Job>("jobs").len() > 1);
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn deadlines_that_cannot_be_saved_say_so_and_change_nothing() {
        use crate::{core::{Core, Fx}, store::Store, types::Deadline};
        use serde_json::json;
        let dir = std::env::temp_dir().join(format!("is-deadlines-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = crate::queue::App::new(Core::new(Store::open(&dir.join("t.sqlite")).unwrap(), Fx::default()).unwrap(), dir.clone());
        let notes = "Bring the lab report. ".repeat(2000);
        let items = json!((0..40).map(|i| json!({ "title": format!("Problem set {i}"), "date": "2027-01-15", "notes": notes })).collect::<Vec<_>>());
        let one = json!({ "title": "Final exam", "date": "2027-01-20", "notes": notes });
        super::dispatch(&app, "addDeadline", vec![json!({ "title": "Quiz", "date": "2027-01-10" })]).await.unwrap();
        let kept = app.lock().store.all::<Deadline>("deadlines").remove(0);
        // The deadlines need more room than the database may grow by (a stand-in for a full disk).
        app.lock().store.cap_growth(Some(0));
        for (method, args) in [("importDeadlines", vec![items.clone()]), ("addDeadline", vec![one.clone()]), ("updateDeadline", vec![json!(kept.id), json!({ "notes": notes })])] {
            let r = super::dispatch(&app, method, args).await;
            assert!(matches!(r, Err(ref m) if m.contains("could not be saved")), "{method}: {r:?}");
            let all = app.lock().store.all::<Deadline>("deadlines");
            assert_eq!((all.len(), all[0].notes.as_str()), (1, ""), "{method}");
        }
        app.lock().store.cap_growth(None);
        assert_eq!(super::dispatch(&app, "importDeadlines", vec![items]).await.unwrap()["added"], 40);
        super::dispatch(&app, "addDeadline", vec![one]).await.unwrap();
        assert_eq!(app.lock().store.all::<Deadline>("deadlines").len(), 42);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_review_that_cannot_be_saved_says_so_and_changes_nothing() {
        use crate::{core::{Core, Fx}, store::Store, types::{Daily, Topic}};
        use serde_json::json;
        let dir = std::env::temp_dir().join(format!("is-review-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = crate::queue::App::new(Core::new(Store::open(&dir.join("t.sqlite")).unwrap(), Fx::default()).unwrap(), dir.clone());
        let id = super::dispatch(&app, "addTopic", vec![json!({ "courseName": "Biology", "name": "Mitosis", "text": "Cells divide." })]).await.unwrap();
        let note = "Mixed up prophase and metaphase again. ".repeat(2000);
        let review = vec![id.clone(), json!("okay"), json!(null), json!(10), json!(note)];
        let state = |app: &crate::queue::App| { let c = app.lock(); (c.store.get::<Topic>("topics", id.as_str().unwrap()).unwrap().reviews.len(), c.store.all::<Daily>("daily").len()) };
        // The review needs more room than the database may grow by (a stand-in for a full disk).
        app.lock().store.cap_growth(Some(0));
        let r = super::dispatch(&app, "reviewTopic", review.clone()).await;
        assert!(matches!(r, Err(ref m) if m.contains("could not be saved")), "{r:?}");
        assert_eq!(state(&app), (0, 0));
        app.lock().store.cap_growth(None);
        super::dispatch(&app, "reviewTopic", review).await.unwrap();
        assert_eq!(state(&app), (1, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
