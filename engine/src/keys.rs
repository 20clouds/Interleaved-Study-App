// API keys and tokens live in the macOS Keychain as one item (a small JSON map), so the system asks at most once.
// They are read once at launch and kept in memory; nothing secret is ever written to the database or a backup.
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};
use std::collections::HashMap;
use std::sync::Mutex;

const SERVICE: &str = "Interleaved Study";
const ACCOUNT: &str = "api-keys";
/// `errSecItemNotFound`: nothing is stored yet. Every other Keychain error means the item could not be read.
const ITEM_NOT_FOUND: i32 = -25300;

/// Debug builds only: `INTERLEAVED_STUDY_KEYS='{"gemini":"…"}'` supplies the secrets and the Keychain is left alone.
/// A release build never reads it, so a stray or planted environment variable cannot replace the stored keys.
#[cfg(debug_assertions)]
fn dev_override() -> Option<HashMap<String, String>> {
    serde_json::from_str(&std::env::var("INTERLEAVED_STUDY_KEYS").ok()?).ok()
}

#[cfg(not(debug_assertions))]
fn dev_override() -> Option<HashMap<String, String>> { None }

/// The stored secrets; an empty map when none are stored. A Keychain that refuses access (denied, locked) is an error,
/// never an empty map, because saving over the item would erase every key it holds. An item that was read but is not
/// a key map cannot be recovered, so it counts as empty and the next save replaces it.
pub fn load() -> Result<HashMap<String, String>, String> {
    if let Some(m) = dev_override() { return Ok(m) }
    match get_generic_password(SERVICE, ACCOUNT) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(e) if e.code() == ITEM_NOT_FOUND => Ok(HashMap::new()),
        Err(e) => Err(format!("The Keychain could not be read ({e}), so nothing was changed. Unlock it or allow access, then try again.")),
    }
}

/// Set one secret, or remove it with `None`, on top of what the Keychain holds now rather than the launch-time copy:
/// if that read failed, the copy is empty and saving it would erase the other keys. One change at a time, so two quick
/// saves cannot each write back a map missing the other's key. Blocking.
pub fn update(name: &str, value: Option<&str>) -> Result<(), String> {
    static WRITING: Mutex<()> = Mutex::new(());
    if dev_override().is_some() { return Ok(()) }
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load()?;
    match value {
        Some(v) => all.insert(name.to_string(), v.to_string()),
        None => all.remove(name),
    };
    all.retain(|_, v| !v.is_empty());
    if all.is_empty() {
        return match delete_generic_password(SERVICE, ACCOUNT) {
            Err(e) if e.code() != ITEM_NOT_FOUND => Err(format!("The Keychain did not remove the key ({e}).")),
            _ => Ok(()),
        };
    }
    let json = serde_json::to_vec(&all).map_err(|e| e.to_string())?;
    set_generic_password(SERVICE, ACCOUNT, &json).map_err(|e| format!("The Keychain did not accept the key ({e})."))
}
