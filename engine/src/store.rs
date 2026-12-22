// SQLite store (WAL, FTS5). Each collection is a table (id, parent, data JSON); raw text lives in its own table so
// list queries never load it. The layout is the same one the Electron version used, so its database opens as is.
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};
use std::path::Path;

/// State about this Mac's scheduled-task mailbox (batches in flight, answers kept for later, recent fires). It acts
/// on GitHub with this Mac's sign-in, so it is neither written into a backup nor taken from one.
pub const MACHINE_KV: [&str; 3] = ["routinePending", "routineResults", "routineFires"];

pub const COLLS: [&str; 10] = ["courses", "docs", "topics", "jobs", "deadlines", "daily", "snapshots", "quizzes", "cache", "wins"];

fn parent_field(c: &str) -> Option<&'static str> {
    match c {
        "topics" | "jobs" | "wins" => Some("docId"),
        "docs" => Some("courseId"),
        _ => None,
    }
}

fn coll(c: &str) -> &'static str {
    COLLS.iter().find(|x| **x == c).copied().expect("known collection")
}

pub struct Store {
    conn: Connection,
    depth: Cell<u32>,
    /// The first write that failed in the open transaction; once set, the rest of it is skipped and rolled back.
    failed: RefCell<Option<String>>,
}

impl Store {
    pub fn open(file: &Path) -> rusqlite::Result<Store> {
        Self::init(Connection::open(file)?)
    }

    pub fn memory() -> Store {
        Self::init(Connection::open_in_memory().expect("in-memory db")).expect("schema")
    }

    fn init(conn: Connection) -> rusqlite::Result<Store> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "OFF")?;
        for c in COLLS {
            conn.execute_batch(&format!(
                "CREATE TABLE IF NOT EXISTS {c} (id TEXT PRIMARY KEY, parent TEXT, data TEXT NOT NULL);
                 CREATE INDEX IF NOT EXISTS {c}_parent ON {c}(parent);"
            ))?;
        }
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS texts (id TEXT PRIMARY KEY, text TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE VIRTUAL TABLE IF NOT EXISTS fts USING fts5(id UNINDEXED, name, body, tokenize = 'porter unicode61');",
        )?;
        conn.set_prepared_statement_cache_capacity(96);
        Ok(Store { conn, depth: Cell::new(0), failed: RefCell::new(None) })
    }

    fn rows(&self, sql: &str, p: impl rusqlite::Params) -> Vec<String> {
        let Ok(mut st) = self.conn.prepare_cached(sql) else { return vec![] };
        let it = st.query_map(p, |r| r.get::<_, String>(0));
        match it {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => vec![],
        }
    }

    pub fn get<T: DeserializeOwned>(&self, c: &str, id: &str) -> Option<T> {
        let sql = format!("SELECT data FROM {} WHERE id = ?1", coll(c));
        let s: Option<String> = self.conn.prepare_cached(&sql).ok()?.query_row(params![id], |r| r.get(0)).optional().ok()?;
        serde_json::from_str(&s?).ok()
    }

    pub fn has(&self, c: &str, id: &str) -> bool {
        let sql = format!("SELECT 1 FROM {} WHERE id = ?1", coll(c));
        self.conn.prepare_cached(&sql).ok().and_then(|mut s| s.query_row(params![id], |_| Ok(())).optional().ok().flatten()).is_some()
    }

    /// Every record of a collection. Records that no longer fit their shape are skipped, never fatal.
    pub fn all<T: DeserializeOwned>(&self, c: &str) -> Vec<T> {
        self.rows(&format!("SELECT data FROM {}", coll(c)), []).iter().filter_map(|s| serde_json::from_str(s).ok()).collect()
    }

    pub fn by_parent<T: DeserializeOwned>(&self, c: &str, parent: &str) -> Vec<T> {
        self.rows(&format!("SELECT data FROM {} WHERE parent = ?1", coll(c)), params![parent]).iter().filter_map(|s| serde_json::from_str(s).ok()).collect()
    }

    pub fn count_parent(&self, c: &str, parent: &str) -> usize {
        let sql = format!("SELECT COUNT(*) FROM {} WHERE parent = ?1", coll(c));
        self.conn.prepare_cached(&sql).ok().and_then(|mut s| s.query_row(params![parent], |r| r.get::<_, i64>(0)).ok()).unwrap_or(0) as usize
    }

    pub fn put<T: Serialize>(&self, c: &str, obj: &T) {
        let Ok(v) = serde_json::to_value(obj) else { return };
        self.put_value(c, &v);
    }

    pub fn put_value(&self, c: &str, v: &Value) {
        self.write(|| self.try_put_value(c, v));
    }

    /// Outside a transaction a failed write is dropped, as it always was. Inside one it fails the transaction: SQLite
    /// may already have undone it by itself (a full disk, an I/O error), so later writes would land one by one.
    fn write(&self, w: impl FnOnce() -> rusqlite::Result<()>) {
        if self.depth.get() == 0 { let _ = w(); return }
        if self.failed.borrow().is_some() { return }
        if let Err(e) = w() { *self.failed.borrow_mut() = Some(e.to_string()); }
    }

    /// A record without a string `id` is skipped, not an error.
    fn try_put_value(&self, c: &str, v: &Value) -> rusqlite::Result<()> {
        let Some(id) = v.get("id").and_then(|x| x.as_str()) else { return Ok(()) };
        let parent = parent_field(c).and_then(|f| v.get(f)).and_then(|x| x.as_str());
        let sql = format!(
            "INSERT INTO {} (id, parent, data) VALUES (?1, ?2, ?3) ON CONFLICT(id) DO UPDATE SET parent = excluded.parent, data = excluded.data",
            coll(c)
        );
        self.conn.prepare_cached(&sql)?.execute(params![id, parent, v.to_string()]).map(drop)
    }

    pub fn del(&self, c: &str, id: &str) {
        self.write(|| self.conn.execute(&format!("DELETE FROM {} WHERE id = ?1", coll(c)), params![id]).map(drop));
    }

    pub fn get_text(&self, id: &str) -> Option<String> {
        self.conn.prepare_cached("SELECT text FROM texts WHERE id = ?1").ok()?.query_row(params![id], |r| r.get(0)).optional().ok()?
    }

    pub fn put_text(&self, id: &str, text: &str) {
        self.write(|| self.try_put_text(id, text));
    }

    fn try_put_text(&self, id: &str, text: &str) -> rusqlite::Result<()> {
        self.conn.execute("INSERT INTO texts (id, text) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET text = excluded.text", params![id, text]).map(drop)
    }

    pub fn del_text(&self, id: &str) {
        self.write(|| self.conn.execute("DELETE FROM texts WHERE id = ?1", params![id]).map(drop));
    }

    /// A value that may be missing or unreadable; use `kv_try` when an unreadable value must not be saved over.
    pub fn kv_get<T: DeserializeOwned>(&self, k: &str) -> Option<T> {
        self.kv_try(k).ok().flatten()
    }

    /// `Ok(None)` when nothing is stored, or what is stored is not a `T`; `Err` when the database could not be read
    /// (busy, I/O error), which must not be mistaken for "nothing stored".
    pub fn kv_try<T: DeserializeOwned>(&self, k: &str) -> rusqlite::Result<Option<T>> {
        let s: Option<String> = self.conn.prepare_cached("SELECT v FROM kv WHERE k = ?1")?.query_row(params![k], |r| r.get(0)).optional()?;
        Ok(s.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn kv_set<T: Serialize>(&self, k: &str, v: &T) {
        match serde_json::to_string(v) {
            Ok(s) if s != "null" => self.write(|| self.kv_put(k, &s)),
            _ => self.kv_del(k),
        }
    }

    fn kv_put(&self, k: &str, json: &str) -> rusqlite::Result<()> {
        self.conn.execute("INSERT INTO kv (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v", params![k, json]).map(drop)
    }

    pub fn kv_del(&self, k: &str) {
        self.write(|| self.conn.execute("DELETE FROM kv WHERE k = ?1", params![k]).map(drop));
    }

    pub fn index(&self, id: &str, name: &str, body: &str) {
        self.write(|| self.try_index(id, name, body));
    }

    fn try_index(&self, id: &str, name: &str, body: &str) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM fts WHERE id = ?1", params![id])?;
        self.conn.execute("INSERT INTO fts (id, name, body) VALUES (?1, ?2, ?3)", params![id, name, body]).map(drop)
    }

    pub fn unindex(&self, id: &str) {
        self.write(|| self.conn.execute("DELETE FROM fts WHERE id = ?1", params![id]).map(drop));
    }

    pub fn search(&self, q: &str, limit: usize) -> Vec<String> {
        let lower = q.to_lowercase();
        let toks: Vec<String> = lower.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).take(12).map(|t| format!("\"{t}\"*")).collect();
        if toks.is_empty() { return vec![] }
        self.rows("SELECT id FROM fts WHERE fts MATCH ?1 ORDER BY rank LIMIT ?2", params![toks.join(" "), limit as i64])
    }

    /// Run `f` in one transaction (nested calls join the outer one), all or nothing: when a write in it fails, the
    /// rest are skipped and none is saved. If `f` panics, its writes are rolled back and the store leaves the
    /// transaction: the engine answers that call with an error and keeps running, and every later write would
    /// otherwise join a transaction that is never committed and be lost when the app quits.
    pub fn tx<R>(&self, f: impl FnOnce() -> R) -> R {
        self.run_tx(f).0
    }

    /// Like `tx`, but says whether it was saved: `Err` means nothing `f` wrote was kept.
    pub fn try_tx<R>(&self, f: impl FnOnce() -> R) -> Result<R, String> {
        match self.run_tx(f) {
            (r, None) => Ok(r),
            (_, Some(e)) => Err(e),
        }
    }

    fn run_tx<R>(&self, f: impl FnOnce() -> R) -> (R, Option<String>) {
        struct OnPanic<'a>(&'a Store);
        impl Drop for OnPanic<'_> {
            fn drop(&mut self) { if std::thread::panicking() { self.0.end(false); } }
        }
        if self.depth.get() > 0 { let r = f(); return (r, self.failed.borrow().clone()) }
        self.depth.set(1);
        if let Err(e) = self.conn.execute_batch("BEGIN") { *self.failed.borrow_mut() = Some(e.to_string()); }
        let _guard = OnPanic(self);
        let r = f();
        (r, self.end(true))
    }

    /// Leave the transaction: commit when asked and nothing failed, otherwise roll back. A commit that fails is
    /// rolled back too, so the connection never stays inside a transaction that later writes would silently join.
    fn end(&self, commit: bool) -> Option<String> {
        self.depth.set(0);
        let mut failed = self.failed.take();
        if commit && failed.is_none() {
            match self.conn.execute_batch("COMMIT") {
                Ok(()) => return None,
                Err(e) => failed = Some(e.to_string()),
            }
        }
        if !self.conn.is_autocommit() { let _ = self.conn.execute_batch("ROLLBACK"); }
        failed
    }

    pub fn dump(&self) -> Value {
        let mut colls = Map::new();
        for c in COLLS { colls.insert(c.into(), Value::Array(self.all::<Value>(c))); }
        let mut texts = Map::new();
        if let Ok(mut st) = self.conn.prepare("SELECT id, text FROM texts") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (id, t) in rows.flatten() { texts.insert(id, Value::String(t)); }
            }
        }
        let mut kv = Map::new();
        if let Ok(mut st) = self.conn.prepare("SELECT k, v FROM kv") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (k, v) in rows.flatten().filter(|(k, _)| !MACHINE_KV.contains(&k.as_str())) { kv.insert(k, serde_json::from_str(&v).unwrap_or(Value::Null)); }
            }
        }
        json!({ "app": "interleaved-study", "version": 1, "exportedAt": crate::util::now_ms(), "colls": colls, "texts": texts, "kv": kv })
    }

    /// Replace everything but this Mac's own state with a backup, all or nothing: when a write fails (a full disk, an
    /// I/O error) the error is returned and the library is left exactly as it was. SQLite may undo a whole
    /// transaction by itself after such an error, so carrying on would run the remaining writes one by one.
    pub fn restore(&self, b: &Value) -> rusqlite::Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for c in COLLS {
            tx.execute_batch(&format!("DELETE FROM {c}"))?;
            for o in b["colls"][c].as_array().into_iter().flatten() { self.try_put_value(c, o)?; }
        }
        tx.execute_batch("DELETE FROM texts; DELETE FROM fts;")?;
        let keep = MACHINE_KV.iter().map(|k| format!("'{k}'")).collect::<Vec<_>>().join(", ");
        tx.execute_batch(&format!("DELETE FROM kv WHERE k NOT IN ({keep})"))?;
        for (id, t) in b["texts"].as_object().into_iter().flatten() {
            if let Some(s) = t.as_str() { self.try_put_text(id, s)?; }
        }
        for (k, v) in b["kv"].as_object().into_iter().flatten() {
            if !MACHINE_KV.contains(&k.as_str()) && !v.is_null() { self.kv_put(k, &v.to_string())?; }
        }
        // The search index is rebuilt from the restored topics.
        for t in self.all::<crate::types::Topic>("topics") {
            let text = self.get_text(&format!("topic:{}", t.id)).unwrap_or_default();
            self.try_index(&t.id, &t.name, &format!("{}\n{}\n{}\n{}", t.summary, t.terms.join(" "), t.unit, text))?;
        }
        tx.commit()
    }

    pub fn flush(&self) {
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE)");
    }

    /// Tests: let the database grow by at most `pages` more pages (a stand-in for a full disk); `None` lifts it.
    #[cfg(test)]
    pub fn cap_growth(&self, pages: Option<i64>) {
        let used: i64 = self.conn.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
        self.conn.execute_batch(&format!("PRAGMA max_page_count = {}", pages.map_or(1073741823, |p| used + p))).unwrap();
    }

    /// Tests: refuse every write (a stand-in for an I/O error) until called with `false`.
    #[cfg(test)]
    pub fn refuse_writes(&self, on: bool) {
        self.conn.execute_batch(&format!("PRAGMA query_only = {on}")).unwrap();
    }

    /// Tests: fail every write that replaces the stored value of kv key `k`; a first insert still works.
    #[cfg(test)]
    pub fn refuse_kv_overwrite(&self, k: &str) {
        let k = k.replace('\'', "''"); // a trigger cannot take parameters
        self.conn.execute_batch(&format!("CREATE TEMP TRIGGER refuse_kv_overwrite BEFORE UPDATE ON kv WHEN old.k = '{k}' BEGIN SELECT RAISE(ABORT, 'disk I/O error'); END")).unwrap();
    }

    /// Tests: fail only the deletion of kv key `k` (a write dropped while the others are kept), or stop with `None`.
    #[cfg(test)]
    pub fn refuse_kv_delete(&self, k: Option<&str>) {
        self.conn.execute_batch("DROP TRIGGER IF EXISTS refuse_kv_delete").unwrap();
        if let Some(k) = k {
            let k = k.replace('\'', "''"); // a trigger cannot take parameters
            self.conn.execute_batch(&format!("CREATE TEMP TRIGGER refuse_kv_delete BEFORE DELETE ON kv WHEN old.k = '{k}' BEGIN SELECT RAISE(ABORT, 'disk I/O error'); END")).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups_never_carry_mailbox_state() {
        let dir = std::env::temp_dir().join(format!("is-store-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let st = Store::open(&dir.join("t.sqlite")).unwrap();
        st.kv_set("routinePending", &json!([{ "id": "3f2a9c1e7b4d" }]));
        st.kv_set("jobSeq", &1.0);
        let dump = st.dump();
        assert!(dump["kv"].get("routinePending").is_none() && dump["kv"]["jobSeq"] == json!(1.0));
        // A crafted backup's batch list is ignored and this Mac's own is kept.
        let planted = json!({ "app": "interleaved-study", "colls": {}, "kv": { "routinePending": [{ "id": "../README.md#", "repo": "victim/project" }], "jobSeq": 2.0 } });
        st.restore(&planted).unwrap();
        assert_eq!(st.kv_get::<Value>("routinePending"), Some(json!([{ "id": "3f2a9c1e7b4d" }])));
        assert_eq!(st.kv_get::<f64>("jobSeq"), Some(2.0));
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_restore_that_cannot_be_written_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("is-store-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let st = Store::open(&dir.join("t.sqlite")).unwrap();
        st.put_value("courses", &json!({ "id": "c1", "name": "Mine" }));
        st.put_value("topics", &json!({ "id": "t1", "docId": "d1", "name": "My topic" }));
        st.put_text("topic:t1", "my notes");
        st.index("t1", "My topic", "my notes");
        st.kv_set("settings", &json!({ "theme": "dark" }));
        let topics: Vec<Value> = (0..50).map(|i| json!({ "id": format!("b{i}"), "docId": "d2", "name": "n", "summary": "x".repeat(200_000) })).collect();
        let backup = json!({ "app": "interleaved-study", "colls": { "courses": [{ "id": "c2", "name": "Theirs" }], "topics": topics }, "texts": {}, "kv": {} });
        let library = |st: &Store| (st.all::<Value>("courses"), st.all::<Value>("topics"), st.get_text("topic:t1"), st.kv_get::<Value>("settings"), st.search("topic", 5));
        let before = library(&st);
        // Stands in for a full disk: the database may grow by a fraction of the backup.
        st.cap_growth(Some(300));
        assert!(st.restore(&backup).is_err());
        assert!(st.conn.is_autocommit());
        assert_eq!(library(&st), before);
        // With room it goes through whole.
        st.cap_growth(None);
        st.restore(&backup).unwrap();
        assert_eq!(st.all::<Value>("topics").len(), 50);
        assert_eq!((st.get_text("topic:t1"), st.kv_get::<Value>("settings")), (None, None));
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_import_that_cannot_be_written_changes_nothing() {
        use crate::importer::{apply, read_all};
        let dir = std::env::temp_dir().join(format!("is-store-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let lesson = dir.join("BIO101 - Cells.md");
        std::fs::write(&lesson, "# Cells\n\nCells are the basic unit of life and every organism is made of them.\n").unwrap();
        let c = crate::core::Core::new(Store::open(&dir.join("t.sqlite")).unwrap(), crate::core::Fx::default()).unwrap();
        let import = |p: &std::path::Path| { let ps = vec![p.to_string_lossy().to_string()]; apply(&c, &ps, read_all(&ps), false, None).unwrap() };
        assert_eq!(import(&lesson).added, 1);
        let library = |st: &Store| (st.all::<Value>("courses"), st.all::<Value>("docs"), st.all::<Value>("topics"), st.dump()["texts"].clone(), st.search("cells", 50));
        let before = library(&c.store);
        // Each version has hundreds of topics, far more than the database may grow by (it stands in for a full disk).
        let big = (0..400).map(|i| format!("# Part {i}\n\n{}\n", "Mitochondria make energy for the cell. ".repeat(60))).collect::<String>();
        c.store.cap_growth(Some(40));
        std::fs::write(&lesson, &big).unwrap();
        let other = dir.join("CHM110 - Bonds.md");
        std::fs::write(&other, big.replace("Mitochondria", "Electrons")).unwrap();
        for f in [&lesson, &other] {
            let r = import(f);
            assert_eq!((r.added, r.replaced, r.errors.len()), (0, 0, 1));
            assert!(r.errors[0].error.contains("Nothing was changed"));
            assert!(c.store.conn.is_autocommit());
            assert_eq!(library(&c.store), before);
        }
        // Writes after a failed one are saved as usual, and with room the same imports go through whole.
        c.store.kv_set("after", &1.0);
        c.store.cap_growth(None);
        assert_eq!((import(&lesson).replaced, import(&other).added), (1, 1));
        let saved = Store::open(&dir.join("t.sqlite")).unwrap();
        assert_eq!(saved.kv_get::<f64>("after"), Some(1.0));
        assert_eq!(saved.all::<Value>("docs").len(), 2);
        assert_eq!(saved.all::<Value>("topics").len(), c.store.all::<Value>("topics").len());
        assert!(saved.all::<Value>("topics").len() > 200);
        drop((c, saved));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_database_is_not_taken_for_empty_settings() {
        let st = Store::memory();
        st.kv_set("settings", &json!({ "theme": "dark" }));
        st.kv_set("notJson", &"text");
        assert_eq!(st.kv_try::<f64>("missing").unwrap(), None);
        assert_eq!(st.kv_try::<f64>("notJson").unwrap(), None);
        // Stands in for a busy or failing database: the read itself errors.
        st.conn.execute_batch("ALTER TABLE kv RENAME TO kv_gone").unwrap();
        assert!(st.kv_try::<Value>("settings").is_err());
        assert!(crate::core::Core::new(st, crate::core::Fx::default()).is_err());
    }

    #[test]
    fn a_panic_inside_a_transaction_leaves_later_writes_saved() {
        let dir = std::env::temp_dir().join(format!("is-store-{}", crate::util::uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.sqlite");
        let st = Store::open(&file).unwrap();
        let hit = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.tx(|| {
            st.kv_set("half", &1.0);
            panic!("boom");
        })));
        assert!(hit.is_err());
        st.kv_set("after", &2.0);
        st.tx(|| st.kv_set("nested", &3.0));
        // Another connection sees only what was committed.
        let other = Store::open(&file).unwrap();
        assert_eq!(other.kv_get::<f64>("half"), None);
        assert_eq!(other.kv_get::<f64>("after"), Some(2.0));
        assert_eq!(other.kv_get::<f64>("nested"), Some(3.0));
        drop((st, other));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
