//! A page on this computer, opened as if it were inscribed: File › Open as on-chain page (test). Served at
//! web3.localhost/_test/<token>/<file> with the same sandbox as a page on a chain (SITE_CSP: no same-origin), so
//! `/content/<id>`, `/r/…` and the wallet's calls (window.arcade) behave as they will once it is inscribed. The wallet
//! sees it as "your local test page (<file>)", an on-chain page: the same sheets and rules.
//! Only the folder of the file picked is served, read fresh on every load (edit, reload); nothing is copied or kept.
//! On the computer the newest 20 folders are kept in testpages.json in the browser's data, so a test page's tab opens
//! again after a restart (its token is random, and only this browser's own pages and tabs are told it).
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex};

static FOLDERS: LazyLock<Mutex<HashMap<String, PathBuf>>> = LazyLock::new(Default::default);
/// Where they are kept ([`init`]; not on the phone, where the folder is a copy the app makes each time).
static KEPT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
const KEEP: usize = 20;

/// The folders kept from before (on the computer).
pub fn init(dir: &Path) {
    if cfg!(feature = "phone") {
        return;
    }
    let f = dir.join("testpages.json");
    let list: Vec<(String, PathBuf)> = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    FOLDERS.lock().unwrap().extend(list.into_iter().filter(|(t, _)| t.len() == 24 && t.bytes().all(|b| b.is_ascii_hexdigit())));
    let _ = KEPT.set(f);
}

/// Keeps `token` as the newest of the folders (the oldest past KEEP go).
fn keep(token: &str, dir: &Path) {
    let Some(f) = KEPT.get() else { return };
    let mut list: Vec<(String, PathBuf)> = std::fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    list.retain(|(t, _)| t != token);
    list.push((token.to_string(), dir.to_path_buf()));
    let gone: Vec<String> = if list.len() > KEEP { list.drain(..list.len() - KEEP).map(|x| x.0).collect() } else { vec![] };
    let mut m = FOLDERS.lock().unwrap();
    gone.iter().for_each(|t| { m.remove(t); });
    drop(m);
    if let Ok(b) = serde_json::to_vec(&list) {
        let _ = std::fs::write(f, b);
    }
}

/// Keeps `file`'s folder for serving: the web3 path of the file.
pub fn open(file: &Path) -> Result<String, String> {
    let dir = file.parent().ok_or("that file has no folder")?.to_path_buf();
    let name = file.file_name().and_then(|n| n.to_str()).ok_or("that file's name can't be read")?;
    let token = hex::encode(rand::random::<[u8; 12]>());
    FOLDERS.lock().unwrap().insert(token.clone(), dir.clone());
    keep(&token, &dir);
    Ok(format!("/_test/{token}/{}", urlencoding::encode(name)))
}

/// The saves shelf (crate::saves) of a test page at `/_test/<token>/…`: "test/<its folder's name>", so a page keeps its
/// local storage when it is opened again (a new token each time).
pub fn shelf(rest: &str) -> Option<String> {
    let token = rest.split('/').next()?;
    let dir = FOLDERS.lock().unwrap().get(token).cloned()?;
    let name = dir.file_name()?.to_str()?.to_lowercase();
    (!name.is_empty()).then(|| format!("test/{name}"))
}

/// What a page's type is, by the file's ending.
fn ctype(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("wasm") => "application/wasm",
        Some("txt" | "md") => "text/plain; charset=utf-8",
        Some("mp3") => "audio/mpeg",
        Some("ogg") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("glb") => "model/gltf-binary",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// `/_test/<token>/<path>`: (type, bytes) of a file in that folder; never outside it.
pub fn read(rest: &str) -> Result<(&'static str, Vec<u8>), (u16, String)> {
    let (token, rel) = rest.split_once('/').unwrap_or((rest, ""));
    let dir = FOLDERS.lock().unwrap().get(token).cloned().ok_or((404, "This test page isn't known any more (only the newest 20 are kept). Open it again: menu › Open as on-chain page (test).".to_string()))?;
    let rel = urlencoding::decode(rel).map(|c| c.into_owned()).map_err(|_| (400, "a bad file name".to_string()))?;
    let rel = if rel.is_empty() || rel.ends_with('/') { format!("{rel}index.html") } else { rel };
    let rp = Path::new(&rel);
    if rp.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err((403, "only files in the page's own folder".into()));
    }
    let full = dir.join(rp);
    // (A link or junction leading out of the folder is refused too.)
    let (canon, base) = (full.canonicalize().map_err(|_| (404, format!("{rel} isn't in the page's folder")))?, dir.canonicalize().map_err(|e| (404, e.to_string()))?);
    if !canon.starts_with(&base) || !canon.is_file() {
        return Err((404, format!("{rel} isn't in the page's folder")));
    }
    let b = std::fs::read(&canon).map_err(|e| (500, e.to_string()))?;
    Ok((ctype(&canon), b))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_folder_is_served() {
        let root = std::env::temp_dir().join(format!("abtest-{}", hex::encode(rand::random::<[u8; 6]>())));
        std::fs::create_dir_all(root.join("page/js")).unwrap();
        std::fs::write(root.join("page/game.html"), "<h1>hi</h1>").unwrap();
        std::fs::write(root.join("page/js/a.js"), "1").unwrap();
        std::fs::write(root.join("secret.txt"), "no").unwrap();
        let path = super::open(&root.join("page/game.html")).unwrap();
        let rest = path.strip_prefix("/_test/").unwrap();
        let token = rest.split('/').next().unwrap();
        assert_eq!(super::read(rest).unwrap().0, "text/html; charset=utf-8");
        assert_eq!(super::read(&format!("{token}/js/a.js")).unwrap().1, b"1");
        for bad in ["../secret.txt", "js/../../secret.txt", "%2e%2e/secret.txt", "..%2fsecret.txt", "C:/Windows/win.ini", "/etc/passwd"] {
            assert!(super::read(&format!("{token}/{bad}")).is_err(), "{bad}");
        }
        assert_eq!(super::read("nottoken/game.html").unwrap_err().0, 404);
        let _ = std::fs::remove_dir_all(root);
    }
}
