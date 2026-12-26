//! Website logins, kept by the browser: offered to save after a login form is sent, filled in on the site's login page
//! next time, and listed in Settings > Password manager.
//!
//! The logins are in `passwords.box`, encrypted with the wallet's own file key (vault::put_box), so nothing can read
//! them while the wallet is locked. Beside it, `passwords.json` says only which sites have logins (how many) and which
//! sites never to offer for: enough to know when to ask the user to unlock, nothing more.
//!
//! Websites only: an https page in an ordinary tab. Never an on-chain page, never a private tab, never a frame.
//! A page gets back only its own site's logins, to fill its own form; the list itself goes to the browser's own
//! window only, after the user has just proven it's them (the wallet password, or the phone's fingerprint or PIN).
use crate::vault;
use serde_json::{json, Value};
use std::path::Path;

pub const BOX: &str = "passwords.box";
const INDEX: &str = "passwords.json";
/// Most logins kept, and most per site.
const MOST: usize = 2000;
const MOST_PER_SITE: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    pub origin: String,
    pub user: String,
    pub pass: String,
    pub at: u64,
}

impl Login {
    fn json(&self) -> Value {
        json!({"origin": self.origin, "user": self.user, "pass": self.pass, "at": self.at})
    }
    fn of(v: &Value) -> Option<Login> {
        Some(Login { origin: v["origin"].as_str()?.into(), user: v["user"].as_str().unwrap_or("").into(), pass: v["pass"].as_str()?.into(), at: v["at"].as_u64().unwrap_or(0) })
    }
}

/// Whether a page's origin may have logins kept: an https website (localhost on http too, for testing one's own site).
pub fn allowed(origin: &str) -> bool {
    // (The host itself, never a name that merely begins with it: http://localhost.example.com is a website. Security
    // review AB-14.)
    let Ok(u) = tauri::Url::parse(origin) else { return false };
    match u.scheme() {
        "https" => u.host_str().is_some(),
        "http" => matches!(u.host_str(), Some("localhost") | Some("127.0.0.1")),
        _ => false,
    }
}

/// The user names of the logins kept for `origin` (to offer them, before any password is given to the page).
pub fn users_for(list: &[Login], origin: &str) -> Vec<String> {
    list.iter().filter(|l| l.origin == origin).take(5).map(|l| l.user.clone()).collect()
}

pub fn load(dir: &Path, key: &[u8; 32]) -> Result<Vec<Login>, String> {
    Ok(vault::get_box(dir, BOX, key)?.and_then(|v| v["logins"].as_array().map(|a| a.iter().filter_map(Login::of).collect())).unwrap_or_default())
}

fn save(dir: &Path, key: &[u8; 32], list: &[Login]) -> Result<(), String> {
    vault::put_box(dir, BOX, key, &json!({"logins": list.iter().map(Login::json).collect::<Vec<_>>()}))?;
    let mut idx = index(dir);
    let mut sites = serde_json::Map::new();
    for l in list {
        let n = sites.get(&l.origin).and_then(Value::as_u64).unwrap_or(0);
        sites.insert(l.origin.clone(), json!(n + 1));
    }
    idx["sites"] = Value::Object(sites);
    put_index(dir, &idx)
}

/// {sites: {origin: how many}, never: [origin]}: readable while the wallet is locked.
pub fn index(dir: &Path) -> Value {
    let mut v: Value = std::fs::read(dir.join(INDEX)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}));
    if !v["sites"].is_object() {
        v["sites"] = json!({});
    }
    if !v["never"].is_array() {
        v["never"] = json!([]);
    }
    v
}

fn put_index(dir: &Path, v: &Value) -> Result<(), String> {
    std::fs::write(dir.join(INDEX), serde_json::to_vec_pretty(v).unwrap_or_default()).map_err(|e| e.to_string())
}

pub fn has(dir: &Path, origin: &str) -> bool {
    index(dir)["sites"][origin].as_u64().unwrap_or(0) > 0
}

pub fn never(dir: &Path, origin: &str) -> bool {
    index(dir)["never"].as_array().is_some_and(|a| a.iter().any(|x| x == origin))
}

pub fn set_never(dir: &Path, origin: &str, on: bool) -> Result<(), String> {
    let mut idx = index(dir);
    let mut list: Vec<Value> = idx["never"].as_array().cloned().unwrap_or_default();
    list.retain(|x| x != origin);
    if on {
        list.push(json!(origin));
    }
    idx["never"] = json!(list);
    put_index(dir, &idx)
}

/// What saving `user`/`pass` for `origin` would be: "new", "update" (the same user, another password) or None (kept already).
pub fn would_be(list: &[Login], origin: &str, user: &str, pass: &str) -> Option<&'static str> {
    match list.iter().find(|l| l.origin == origin && l.user == user) {
        Some(l) if l.pass == pass => None,
        Some(_) => Some("update"),
        None => Some("new"),
    }
}

pub fn put(dir: &Path, key: &[u8; 32], origin: &str, user: &str, pass: &str, now: u64) -> Result<(), String> {
    if pass.is_empty() || pass.len() > 1000 || user.len() > 500 {
        return Err("not a login that can be kept".into());
    }
    let mut list = load(dir, key)?;
    list.retain(|l| !(l.origin == origin && l.user == user));
    list.insert(0, Login { origin: origin.into(), user: user.into(), pass: pass.into(), at: now });
    let mut per = std::collections::HashMap::<String, usize>::new();
    list.retain(|l| {
        let n = per.entry(l.origin.clone()).or_default();
        *n += 1;
        *n <= MOST_PER_SITE
    });
    list.truncate(MOST);
    save(dir, key, &list)
}

/// Forget one login (origin and user), every login of a site (user None), or all of them (origin None).
pub fn forget(dir: &Path, key: &[u8; 32], origin: Option<&str>, user: Option<&str>) -> Result<(), String> {
    let mut list = load(dir, key)?;
    list.retain(|l| match (origin, user) {
        (None, _) => false,
        (Some(o), None) => l.origin != o,
        (Some(o), Some(u)) => !(l.origin == o && l.user == u),
    });
    save(dir, key, &list)
}

/// A site's logins for its own page to fill: the latest first.
pub fn for_site(list: &[Login], origin: &str) -> Vec<Value> {
    list.iter().filter(|l| l.origin == origin).take(5).map(|l| json!({"user": l.user, "pass": l.pass})).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logins_are_kept_for_real_sites_only() {
        for ok in ["https://example.com", "http://localhost:8080", "http://127.0.0.1:3000", "http://localhost"] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in ["http://localhost.evil.com", "http://127.0.0.1.evil.com", "http://example.com", "web3://milk.doge", "null", ""] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn logins_are_kept_encrypted_per_site_and_forgotten() {
        let dir = std::env::temp_dir().join(format!("pw-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = [9u8; 32];
        put(&dir, &key, "https://github.com", "ann", "hunter2", 1).unwrap();
        put(&dir, &key, "https://github.com", "bob", "pw-b", 2).unwrap();
        put(&dir, &key, "https://dogefeed.app", "ann", "pw-d", 3).unwrap();
        // The file holds no password in the clear, and another key can't read it.
        let raw = std::fs::read(dir.join(BOX)).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"hunter2"));
        assert!(load(&dir, &[1u8; 32]).is_err());
        // The index says which sites, never who or what.
        let idx = std::fs::read_to_string(dir.join(INDEX)).unwrap();
        assert!(idx.contains("https://github.com") && !idx.contains("ann") && !idx.contains("hunter2"));
        assert!(has(&dir, "https://github.com") && !has(&dir, "https://example.com"));
        let list = load(&dir, &key).unwrap();
        assert_eq!(for_site(&list, "https://github.com"), vec![json!({"user": "bob", "pass": "pw-b"}), json!({"user": "ann", "pass": "hunter2"})]);
        assert_eq!(would_be(&list, "https://github.com", "ann", "hunter2"), None);
        assert_eq!(would_be(&list, "https://github.com", "ann", "new"), Some("update"));
        assert_eq!(would_be(&list, "https://github.com", "cat", "x"), Some("new"));
        // A changed password replaces the old one.
        put(&dir, &key, "https://github.com", "ann", "hunter3", 4).unwrap();
        assert_eq!(load(&dir, &key).unwrap().iter().filter(|l| l.origin == "https://github.com").count(), 2);
        forget(&dir, &key, Some("https://github.com"), Some("ann")).unwrap();
        assert_eq!(load(&dir, &key).unwrap().len(), 2);
        forget(&dir, &key, Some("https://github.com"), None).unwrap();
        assert!(!has(&dir, "https://github.com") && has(&dir, "https://dogefeed.app"));
        forget(&dir, &key, None, None).unwrap();
        assert!(load(&dir, &key).unwrap().is_empty() && !has(&dir, "https://dogefeed.app"));
        set_never(&dir, "https://bank.example", true).unwrap();
        assert!(never(&dir, "https://bank.example"));
        set_never(&dir, "https://bank.example", false).unwrap();
        assert!(!never(&dir, "https://bank.example"));
        assert!(allowed("https://a.b") && !allowed("http://a.b") && !allowed("web3://site/doge/x.doge"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
