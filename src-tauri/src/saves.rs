//! What sites and games on a chain save here (their localStorage), when the user has turned it on (settings: `saves`).
//!
//! Their pages run in an opaque origin, where the engine gives no localStorage, and that stays so: a page opened is given
//! one of its own by a script put first in it (web3/saves.js). Each name's site has its own shelf, as does each
//! inscription opened by id, and a page can't reach another's: what it saves is taken with a key only its own page was
//! served. A page that merely reads another (fetch) is given it as it is on the chain, with no key and no saves.
//! One file a site, in `saves`; nothing of a private tab. The site itself is never kept, only what it saved.

use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::http::{Request, Response};

const JS: &str = include_str!("../web3/saves.js");
/// As web3/saves.js has them (and arcade.storage).
const KEYS: usize = 1000;
const KEY: usize = 256;
const VALUE: usize = 65_536;
const TOTAL: usize = 1_048_576;
/// Sites with saves at most.
const SITES: usize = 500;

/// One writer at a time.
static FILES: Mutex<()> = Mutex::new(());
/// Site -> the key its pages were served with, this run of the browser.
static PASSES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

pub fn on(dir: &Path) -> bool {
    // (On unless the user turned it off.)
    crate::read_store(dir, "settings")["saves"] != json!(false)
}

/// The shelf of the page at `path`: "doge/milk.doge" for a name's site, "insc/<id>" for an inscription.
fn site_of(path: &str) -> Option<String> {
    if let Some(r) = path.strip_prefix("/_test/") {
        return crate::testpage::shelf(r);
    }
    if let Some(r) = path.strip_prefix("/site/") {
        let mut it = r.split('/');
        let (chain, name) = (it.next()?.to_lowercase(), it.next()?.to_lowercase());
        return (!chain.is_empty() && !name.is_empty()).then(|| format!("{chain}/{name}"));
    }
    let id = path.strip_prefix("/content/")?.trim_matches('/').to_lowercase();
    (id.len() >= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| format!("insc/{id}"))
}

fn file(dir: &Path, site: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    dir.join("saves").join(format!("{}.json", hex::encode(&Sha256::digest(site.as_bytes())[..16])))
}

fn read(f: &Path) -> Value {
    std::fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

/// What the browser's own page asks for before it shows an inscription in a frame: its key, put in the address it is
/// opened at. (Android doesn't say that a request is a frame's; a site can't ask for a key, its origin is "null".)
pub fn pass_of(dir: &Path, path: &str) -> Option<String> {
    site_of(path).filter(|_| on(dir)).map(|s| pass(&s))
}

/// The key `site`'s pages save with.
fn pass(site: &str) -> String {
    let mut p = PASSES.lock().unwrap();
    p.get_or_insert_with(HashMap::new).entry(site.into()).or_insert_with(|| hex::encode(rand::random::<[u8; 16]>())).clone()
}

/// Whether `req` opens a page (a tab or a frame), and isn't a script reading one: only then is it given its saves. A
/// page can't make up Sec-Fetch-Dest. Where the engine leaves it out: an opening asks for upgrades, which a script can
/// only say after a preflight these addresses never grant.
fn opens(req: &Request<Vec<u8>>) -> bool {
    let h = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
    match h("sec-fetch-dest") {
        "document" | "iframe" => true,
        "" => !cfg!(feature = "phone") && req.headers().get("origin").is_none() && h("accept").starts_with("text/html") && h("upgrade-insecure-requests") == "1",
        _ => false,
    }
}

/// JSON as part of a script in a page of any encoding.
fn plain(v: &Value) -> String {
    let mut out = String::new();
    for c in v.to_string().chars() {
        match c {
            '<' | '>' | '&' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if c.is_ascii() => out.push(c),
            c => c.encode_utf16(&mut [0; 2]).iter().for_each(|u| out.push_str(&format!("\\u{u:04x}"))),
        }
    }
    out
}

/// Where a script goes to be the page's first: after its doctype (put before it, the page would lose its mode).
fn first(html: &[u8]) -> usize {
    let mut at = if html.starts_with(b"\xEF\xBB\xBF") { 3 } else { 0 };
    let begin = at;
    loop {
        at += html[at..].iter().take_while(|b| b.is_ascii_whitespace()).count();
        let rest = &html[at..];
        if rest.starts_with(b"<!--") {
            match rest.windows(3).position(|w| w == b"-->") {
                Some(end) => at += end + 3,
                None => return begin,
            }
        } else if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case(b"<!doctype") {
            return rest.iter().position(|b| *b == b'>').map_or(begin, |end| at + end + 1);
        } else {
            return begin;
        }
    }
}

/// A page of a site, `sandboxed` as strangers' pages are, with its localStorage.
pub fn dress(dir: &Path, req: &Request<Vec<u8>>, path: &str, query: &str, private: bool, sandboxed: &str, mut r: Response<Vec<u8>>) -> Response<Vec<u8>> {
    let is = |r: &Response<Vec<u8>>, k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let ctype = is(&r, "Content-Type");
    // (A small picture of a page among others, "on=dark", is only looked at.)
    if private || r.status() != 200 || query == "on=dark" || !ctype.to_ascii_lowercase().starts_with("text/html") || is(&r, "Content-Security-Policy") != sandboxed || !on(dir) {
        return r;
    }
    let Some(site) = site_of(path) else { return r };
    if !opens(req) && !query.split('&').any(|q| q.strip_prefix("saves=") == Some(pass(&site).as_str())) {
        return r;
    }
    let items = { let _l = FILES.lock().unwrap(); read(&file(dir, &site))["items"].clone() };
    let init = plain(&json!({"items": if items.is_object() { items } else { json!({}) }}));
    // (Text of at most 64 kB may still go out as the page closes.)
    let send = format!("var b = JSON.stringify(said); if (post) post(location.origin + '/_saves/{}', {{ method: 'POST', body: b, keepalive: b.length < 16000 }}).catch(function () {{}});", pass(&site));
    let script = format!("<script>{}({init});</script>", JS.trim_end().replace("SEND", &send));
    // What the page says of its encoding may now come too late to be read: told with the type.
    let head = String::from_utf8_lossy(&r.body()[..r.body().len().min(1024)]).to_ascii_lowercase().replace(['"', '\'', ' '], "");
    if !ctype.to_ascii_lowercase().contains("charset") && head.contains("charset=utf-8") {
        r.headers_mut().insert("Content-Type", tauri::http::HeaderValue::from_static("text/html; charset=utf-8"));
    }
    let at = first(r.body());
    r.body_mut().splice(at..at, script.into_bytes());
    r
}

/// What a page saved: {items: {key: value, or null for one removed}, title}, with its site's key.
pub fn put(dir: &Path, key: &str, said: &Value) -> Result<(), String> {
    let site = PASSES.lock().unwrap().iter().flatten().find(|(_, p)| p.as_str() == key).map(|(s, _)| s.clone()).ok_or("not a page that saves here")?;
    if !on(dir) {
        return Err("saving is off".into());
    }
    let _l = FILES.lock().unwrap();
    let f = file(dir, &site);
    let was = read(&f);
    let mut items: Map<String, Value> = was["items"].as_object().cloned().unwrap_or_default();
    for (k, v) in said["items"].as_object().ok_or("nothing to save")? {
        match v.as_str() {
            Some(t) if !k.is_empty() && k.chars().count() <= KEY && t.chars().count() <= VALUE => items.insert(k.clone(), v.clone()),
            Some(_) => return Err("that is too long".into()),
            None => items.remove(k),
        };
    }
    if items.is_empty() {
        let _ = std::fs::remove_file(&f);
        return Ok(());
    }
    if items.len() > KEYS || size(&items) > TOTAL {
        return Err("that is more than a site may keep".into());
    }
    std::fs::create_dir_all(dir.join("saves")).map_err(|e| e.to_string())?;
    if was.is_null() && std::fs::read_dir(dir.join("saves")).map_or(0, |d| d.count()) >= SITES {
        return Err("too many sites have saves here: delete some".into());
    }
    let title: String = said["title"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(120).collect();
    let tmp = f.with_extension("tmp");
    std::fs::write(&tmp, json!({"site": site, "title": title, "at": crate::wallet::now(), "items": items}).to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &f).map_err(|e| e.to_string())
}

fn size(items: &Map<String, Value>) -> usize {
    items.iter().map(|(k, v)| k.chars().count() + v.as_str().map_or(0, |v| v.chars().count())).sum()
}

/// Every site's saves, the latest first: {site, title, at, size, items: [{key, size, text: its beginning}]}.
pub fn list(dir: &Path) -> Value {
    let _l = FILES.lock().unwrap();
    let mut out: Vec<Value> = std::fs::read_dir(dir.join("saves")).into_iter().flatten().flatten()
        .filter(|f| f.path().extension().is_some_and(|x| x == "json"))
        .map(|f| read(&f.path()))
        .filter_map(|v| {
            let items = v["items"].as_object()?;
            let rows: Vec<Value> = items.iter().map(|(k, x)| { let t = x.as_str().unwrap_or(""); json!({"key": k, "size": t.chars().count(), "text": t.chars().take(160).collect::<String>()}) }).collect();
            Some(json!({"site": v["site"], "title": v["title"], "at": v["at"], "size": size(items), "items": rows}))
        })
        .collect();
    out.sort_by_key(|v| std::cmp::Reverse(v["at"].as_u64().unwrap_or(0)));
    json!(out)
}

/// Deletes `key` of `site`, all of `site`, or with neither every site's saves. Pages open now can't put back what is gone
/// unless they save it again.
pub fn forget(dir: &Path, site: Option<&str>, key: Option<&str>) -> Result<(), String> {
    let _l = FILES.lock().unwrap();
    let gone = |r: std::io::Result<()>| match r { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()), _ => Ok(()) };
    let Some(site) = site else { return gone(std::fs::remove_dir_all(dir.join("saves"))) };
    let f = file(dir, site);
    let mut v = read(&f);
    if let (Some(k), Some(items)) = (key, v["items"].as_object_mut()) {
        items.remove(k);
        if !items.is_empty() {
            return std::fs::write(&f, v.to_string()).map_err(|e| e.to_string());
        }
    }
    gone(std::fs::remove_file(&f))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(dest: &str) -> Request<Vec<u8>> {
        Request::builder().uri("http://web3.localhost/x").header("sec-fetch-dest", dest).body(Vec::new()).unwrap()
    }
    fn page(ctype: &str, html: &str) -> Response<Vec<u8>> {
        Response::builder().header("Content-Type", ctype).header("Content-Security-Policy", "box").body(html.as_bytes().to_vec()).unwrap()
    }
    fn served(dir: &Path, dest: &str, path: &str, private: bool) -> String {
        String::from_utf8(dress(dir, &opened(dest), path, "", private, "box", page("text/html", "<!-- a --><!DOCTYPE html><meta charset=\"utf-8\"><p>é")).into_body()).unwrap()
    }

    #[test]
    fn a_site_keeps_its_own_and_only_while_it_is_on() {
        let dir = std::env::temp_dir().join(format!("arcade-saves-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let (pet, other) = ("/site/doge/Pet.doge/", "/site/doge/other.doge/a/b");
        // On from the start; off only when the user turns it off.
        crate::write_store(&dir, "settings", &json!({"saves": false})).unwrap();
        assert!(!served(&dir, "iframe", pet, false).contains("<script>"), "off once the user turns it off");
        crate::write_store(&dir, "settings", &json!({})).unwrap();
        assert!(served(&dir, "iframe", pet, false).contains("<script>"), "on when it was never set");
        crate::write_store(&dir, "settings", &json!({"saves": true})).unwrap();
        let p = served(&dir, "document", pet, false);
        assert!(p.starts_with("<!-- a --><!DOCTYPE html><script>") && p.ends_with("</script><meta charset=\"utf-8\"><p>é"));
        // A script reading the page, a private tab, and a page that isn't a site's: as they were.
        for s in [served(&dir, "empty", pet, false), served(&dir, "iframe", pet, true), served(&dir, "iframe", "/app/doge/x", false)] {
            assert!(!s.contains("<script>"));
        }
        let key = |s: &str| s.split("/_saves/").nth(1).unwrap()[..32].to_string();
        let k = key(&p);
        // A frame the engine doesn't name: with the key the browser's page was told, and only that site's.
        let told = |of: &str| String::from_utf8(dress(&dir, &opened(""), pet, &format!("on=dark&saves={}", pass_of(&dir, of).unwrap()), false, "box", page("text/html", "<p>")).into_body()).unwrap();
        assert!(told(pet).contains(&k) && !told(other).contains("<script>"));
        assert!(k == key(&served(&dir, "iframe", "/site/doge/pet.doge/room", false)) && k != key(&served(&dir, "iframe", other, false)));
        put(&dir, &k, &json!({"items": {"hb.pet": "</script>é🐕", "__proto__": "x", "gone": null}, "title": "Pet\n"})).unwrap();
        assert!(put(&dir, "0", &json!({"items": {"a": "b"}})).is_err());
        let p = served(&dir, "iframe", pet, false);
        assert!(p.contains(r#""hb.pet":"\u003c/script\u003e\u00e9\ud83d\udc15""#) && p.matches("</script>").count() == 1);
        assert!(!served(&dir, "iframe", other, false).contains("hb.pet"), "another site's");
        let l = list(&dir);
        assert!(l.as_array().unwrap().len() == 1 && l[0]["site"] == "doge/pet.doge" && l[0]["title"] == "Pet" && l[0]["items"].as_array().unwrap().len() == 2);
        // Too much is refused whole, and what was there stays.
        let many: Map<String, Value> = (0..17).map(|n| (n.to_string(), json!("x".repeat(VALUE)))).collect();
        assert!(put(&dir, &k, &json!({"items": many})).is_err() && list(&dir) == l);
        forget(&dir, Some("doge/pet.doge"), Some("__proto__")).unwrap();
        assert_eq!(list(&dir)[0]["items"].as_array().unwrap().len(), 1);
        forget(&dir, Some("doge/pet.doge"), None).unwrap();
        assert_eq!(list(&dir), json!([]));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
