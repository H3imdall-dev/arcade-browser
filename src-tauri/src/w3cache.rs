//! The Web3 cache: on-chain pages and files kept on this computer, so a page opened again shows at once.
//!
//! What is kept is what web3::on_chain answered (already checked against the chain), with its headers, in the
//! profile's `web3-cache` folder, plain files. An inscription's own content (/content/<id>) never changes, so a kept
//! copy is simply used. A name's site (/site/, /lib/, /app/) can change: the kept copy is shown first, the mesh is
//! asked again in the background, and if the page has changed the tab's frame is told ("a newer version").
//! Private tabs keep nothing. The size is the user's: 50 MB at first, up to 1 GB; the least used go first.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use tauri::http::Response;

pub const FOLDER: &str = "web3-cache";
pub const FIRST_MB: u64 = 50;
pub const MOST_MB: u64 = 1024;
/// The sizes offered in Storage.
pub const CHOICES: &[u64] = &[50, 100, 250, 500, 1024];
/// A name's site is asked again in the background at most this often.
const AGAIN: Duration = Duration::from_secs(30);

static LIMIT: AtomicU64 = AtomicU64::new(0);
static USED: AtomicU64 = AtomicU64::new(u64::MAX);
static LOCK: Mutex<()> = Mutex::new(());
static ASKED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
/// Tells a tab's frame that a page it showed from the cache has a newer version (set by lib.rs: tab, address).
static NEWER: OnceLock<Box<dyn Fn(&str, &str) + Send + Sync>> = OnceLock::new();

pub fn on_newer(f: impl Fn(&str, &str) + Send + Sync + 'static) {
    let _ = NEWER.set(Box::new(f));
}

/// The size limit in bytes (the user's choice in settings, read once, then set by `set_mb`).
fn limit(dir: &Path) -> u64 {
    let l = LIMIT.load(Relaxed);
    if l != 0 {
        return l;
    }
    let mb = crate::read_store(dir, "settings")["cache_mb"].as_u64().unwrap_or(FIRST_MB).clamp(1, MOST_MB);
    LIMIT.store(mb << 20, Relaxed);
    mb << 20
}

pub fn mb(dir: &Path) -> u64 {
    limit(dir) >> 20
}

/// A new size (MB, 50 to 1024): kept to at once.
pub fn set_mb(dir: &Path, mb: u64) -> u64 {
    let mb = mb.clamp(FIRST_MB, MOST_MB);
    LIMIT.store(mb << 20, Relaxed);
    trim(dir);
    mb
}

/// The key of a request that may be kept: on-chain addresses only, no ranges. None: never kept.
pub fn key(path: &str, query: &str) -> Option<String> {
    if !["/content/", "/site/", "/lib/", "/app/"].iter().any(|p| path.starts_with(p)) || path.contains("..") {
        return None;
    }
    Some(if query.is_empty() { path.to_string() } else { format!("{path}?{query}") })
}

/// Whether what is at this address can change (a name's site): asked again after it is shown from the cache.
pub fn changeable(path: &str) -> bool {
    !path.starts_with("/content/")
}

fn folder(dir: &Path) -> PathBuf {
    dir.join(FOLDER)
}

fn file(dir: &Path, key: &str) -> PathBuf {
    folder(dir).join(format!("{}.w3", hex::encode(&Sha256::digest(key.as_bytes())[..16])))
}

/// One kept answer: a header (u32 length, then JSON: key, status, headers) and the body.
fn encode(key: &str, r: &Response<Vec<u8>>) -> Vec<u8> {
    let headers: Vec<(String, String)> = r.headers().iter().filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_string(), v.to_string()))).collect();
    let head = serde_json::to_vec(&serde_json::json!({"key": key, "status": r.status().as_u16(), "headers": headers})).unwrap_or_default();
    let mut out = Vec::with_capacity(4 + head.len() + r.body().len());
    out.extend_from_slice(&(head.len() as u32).to_le_bytes());
    out.extend_from_slice(&head);
    out.extend_from_slice(r.body());
    out
}

fn decode(key: &str, b: &[u8]) -> Option<Response<Vec<u8>>> {
    let n = u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize;
    let head: serde_json::Value = serde_json::from_slice(b.get(4..4 + n)?).ok()?;
    // (Two addresses can't share a file: the key is kept in it and checked.)
    if head["key"].as_str() != Some(key) {
        return None;
    }
    let mut r = Response::builder().status(head["status"].as_u64()? as u16);
    for h in head["headers"].as_array()? {
        r = r.header(h[0].as_str()?, h[1].as_str()?);
    }
    r.body(b[4 + n..].to_vec()).ok()
}

/// The kept answer for `key`, if there is one (and it is marked as just used).
pub fn get(dir: &Path, key: &str) -> Option<Response<Vec<u8>>> {
    let p = file(dir, key);
    let b = std::fs::read(&p).ok()?;
    let r = decode(key, &b)?;
    if let Ok(f) = std::fs::File::options().write(true).open(&p) {
        let _ = f.set_modified(SystemTime::now());
    }
    Some(r)
}

/// Keeps a page's answer (200 only, none bigger than a quarter of the cache or 64 MB).
pub fn put(dir: &Path, key: &str, r: &Response<Vec<u8>>) {
    if r.status() != 200 || r.body().len() as u64 > (limit(dir) / 4).min(64 << 20) {
        return;
    }
    let b = encode(key, r);
    let _g = LOCK.lock().unwrap();
    let _ = std::fs::create_dir_all(folder(dir));
    let p = file(dir, key);
    let old = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, &b).is_err() || std::fs::rename(&tmp, &p).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    used(dir);
    let mut u = USED.load(Relaxed);
    while let Err(now) = USED.compare_exchange_weak(u, u.saturating_sub(old) + b.len() as u64, Relaxed, Relaxed) {
        u = now;
    }
    drop(_g);
    if USED.load(Relaxed) > limit(dir) {
        trim(dir);
    }
}

fn entries(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    std::fs::read_dir(folder(dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "w3"))
        .filter_map(|e| e.metadata().ok().map(|m| (e.path(), m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH))))
        .collect()
}

/// Bytes kept now (counted once, then kept up to date).
pub fn used(dir: &Path) -> u64 {
    let u = USED.load(Relaxed);
    if u != u64::MAX {
        return u;
    }
    let n = entries(dir).iter().map(|e| e.1).sum();
    USED.store(n, Relaxed);
    n
}

/// Under the limit again: the least recently used go first, to 90% of it.
pub fn trim(dir: &Path) {
    let _g = LOCK.lock().unwrap();
    let mut all = entries(dir);
    let mut total: u64 = all.iter().map(|e| e.1).sum();
    let goal = limit(dir) / 10 * 9;
    if total > limit(dir) {
        all.sort_by_key(|e| e.2);
        for (p, n, _) in all {
            if total <= goal {
                break;
            }
            if std::fs::remove_file(&p).is_ok() {
                total -= n;
            }
        }
    }
    USED.store(total, Relaxed);
}

/// Everything kept, gone.
pub fn clear(dir: &Path) {
    let _g = LOCK.lock().unwrap();
    for (p, _, _) in entries(dir) {
        let _ = std::fs::remove_file(p);
    }
    USED.store(0, Relaxed);
}

/// What Storage shows: {mb, used, files, choices}.
pub fn state(dir: &Path) -> serde_json::Value {
    let e = entries(dir);
    serde_json::json!({"mb": mb(dir), "used": used(dir), "files": e.len(), "choices": CHOICES})
}

/// Whether a name's site at `key` should be asked again now (not more than once in AGAIN).
pub fn ask_again(key: &str) -> bool {
    let mut g = ASKED.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    let now = Instant::now();
    m.retain(|_, t| now.duration_since(*t) < AGAIN);
    if m.contains_key(key) {
        return false;
    }
    m.insert(key.to_string(), now);
    true
}

/// A page shown from the cache has changed on the mesh: tell the tab that showed it.
pub fn newer(tab: &str, key: &str) {
    if let Some(f) = NEWER.get() {
        f(tab, key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(body: &str) -> Response<Vec<u8>> {
        Response::builder().status(200).header("Content-Type", "text/html").header("Content-Security-Policy", "sandbox allow-scripts").body(body.as_bytes().to_vec()).unwrap()
    }

    #[test]
    fn a_page_comes_back_as_it_was_kept_and_the_oldest_go_first() {
        let dir = std::env::temp_dir().join(format!("arcade-w3cache-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        LIMIT.store(1 << 20, Relaxed);
        USED.store(u64::MAX, Relaxed);
        let k = key("/site/doge/dogecraft.doge/", "").unwrap();
        assert!(get(&dir, &k).is_none());
        put(&dir, &k, &page("<h1>world</h1>"));
        let r = get(&dir, &k).unwrap();
        assert_eq!(r.body(), b"<h1>world</h1>");
        assert_eq!(r.headers()["content-security-policy"], "sandbox allow-scripts", "the page's own rules come back with it");
        // Not kept: errors, and addresses that aren't on chain.
        put(&dir, "/content/x", &Response::builder().status(404).body(Vec::new()).unwrap());
        assert!(get(&dir, "/content/x").is_none());
        assert!(key("/_api/x", "").is_none() && key("/_/address/doge/D", "").is_none() && key("/site/../x", "").is_none());
        assert!(!changeable("/content/abci0") && changeable("/site/doge/a.doge/"));
        // Over the limit: the least recently used go.
        let big = "x".repeat(200 << 10);
        for i in 0..8 {
            put(&dir, &format!("/content/{i}"), &page(&big));
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(used(&dir) <= 1 << 20, "kept under the limit");
        assert!(get(&dir, "/content/7").is_some(), "the newest stays");
        assert!(get(&dir, "/content/0").is_none(), "the oldest went first");
        clear(&dir);
        assert_eq!(used(&dir), 0);
        assert!(get(&dir, &k).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
