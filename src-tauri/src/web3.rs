//! web3 pages: http://web3.localhost/... (Tauri's form of the web3:// scheme), answered from the mesh.
//!
//!   /                         the Web3 start page (our own explorer pages, below)
//!   /_/<view>/...             our Explorer pages: address, tx, block, inscription, tag, token, search, store, code
//!   /_static/<file>           their script and style
//!   /_api/x                   an Explorer read for our pages (POST {chain, cmd, req}); refused to any other origin
//!   /_api/status              the mesh link
//!   /content/<id>             an inscription's bytes, sandboxed as Arcade serves them
//!   /site/<chain>/<name>/<path> a name's website, sandboxed as Arcade serves it (each name site is an opaque origin)
//!   /lib/<path>               the shared libraries name sites load
//!   /_/app/<chain>/<txid>     an app of the App Store, in our page that keeps its saves (page.js `app`)
//!   /app/<chain>/<txid>       a page or file from a chain's arcade ledger, sandboxed
//!   /r/...                    what an app's page asks of its arcade (crate::apps)

use crate::AppState;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::http::{Request, Response};

/// The browser's own pages and the wallet calls, as the web view addresses them: Tauri gives a scheme of ours the form
/// http://<scheme>.localhost on Windows and Android, and keeps <scheme>://localhost on Linux (and macOS). Everything
/// that names them takes them from here; the scripts and pages are written with the Windows form and `local` turns
/// it into this one.
#[cfg(any(windows, target_os = "android"))]
pub const ORIGIN: &str = "http://web3.localhost";
#[cfg(not(any(windows, target_os = "android")))]
pub const ORIGIN: &str = "web3://localhost";
#[cfg(any(windows, target_os = "android"))]
pub const WALLET: &str = "http://arcadewallet.localhost";
#[cfg(not(any(windows, target_os = "android")))]
pub const WALLET: &str = "arcadewallet://localhost";

/// Whether `u` is one of the browser's own Web3 addresses (ORIGIN, on no other port).
pub fn ours(u: &tauri::Url) -> bool {
    u.port().is_none() && u.host_str().is_some_and(|h| format!("{}://{h}", u.scheme()) == ORIGIN)
}

/// Our own script, style or page text, with the Windows form of the two addresses put in this platform's.
pub fn local(s: &str) -> std::borrow::Cow<'_, str> {
    if ORIGIN == "http://web3.localhost" {
        return s.into();
    }
    s.replace("http://arcadewallet.localhost", WALLET).replace("http://web3.localhost", ORIGIN).into()
}

const LOAD_HTML: &str = include_str!("../web3/load.html");
const PAGE_HTML: &str = include_str!("../web3/page.html");
const PAGE_JS: &str = include_str!("../web3/page.js");
const EXPLORE_JS: &str = include_str!("../web3/explore.js");
const MAKERS_JS: &str = include_str!("../web3/makers.js");
const INSCRIBE_JS: &str = include_str!("../web3/inscribe.js");
const PAGE_CSS: &str = include_str!("../web3/page.css");
/// The chains and what typed text says about them, shared with the frame.
const CHAINS_JS: &str = include_str!("../../ui/chains.js");
const HOLDINGS_JS: &str = include_str!("../../ui/holdings.js");
const MODEL_JS: &str = include_str!("../../ui/model.js");
const LOGO: &[u8] = include_bytes!("../../ui/logo.png");
/// Every chain's logo (as Arcade's own window shows them): /_static/coins/<chain>.png (Bitcoin's: .svg).
const COINS: &[(&str, &[u8])] = &[
    ("arc.png", include_bytes!("../../ui/coins/arc.png")),
    ("arctest.png", include_bytes!("../../ui/coins/arctest.png")),
    ("bel.png", include_bytes!("../../ui/coins/bel.png")),
    ("btc.svg", include_bytes!("../../ui/coins/btc.svg")),
    ("btctest.svg", include_bytes!("../../ui/coins/btctest.svg")),
    ("dgb.png", include_bytes!("../../ui/coins/dgb.png")),
    ("dgbtest.png", include_bytes!("../../ui/coins/dgbtest.png")),
    ("doge.png", include_bytes!("../../ui/coins/doge.png")),
    ("dogetest.png", include_bytes!("../../ui/coins/dogetest.png")),
    ("flop.png", include_bytes!("../../ui/coins/flop.png")),
    ("jkc.png", include_bytes!("../../ui/coins/jkc.png")),
    ("kot.png", include_bytes!("../../ui/coins/kot.png")),
    ("lky.png", include_bytes!("../../ui/coins/lky.png")),
    ("ltc.png", include_bytes!("../../ui/coins/ltc.png")),
    ("ltctest.png", include_bytes!("../../ui/coins/ltctest.png")),
    ("pep.png", include_bytes!("../../ui/coins/pep.png")),
    ("peptest.png", include_bytes!("../../ui/coins/peptest.png")),
    ("shic.png", include_bytes!("../../ui/coins/shic.png")),
    ("wjk.png", include_bytes!("../../ui/coins/wjk.png")),
];
/// The welcome tab (arcade://welcome): a guide to the browser.
#[cfg(not(feature = "phone"))]
const WELCOME_HTML: &str = include_str!("../web3/welcome.html");
#[cfg(feature = "phone")]
const WELCOME_HTML: &str = include_str!("../web3/phone-welcome.html");
const WELCOME_JS: &str = include_str!("../web3/welcome.js");
const JOIN_HTML: &str = include_str!("../web3/join.html");
const JOIN_JS: &str = include_str!("../web3/join.js");
const WELCOME_CSS: &str = include_str!("../web3/welcome.css");

/// Strangers' content: an opaque origin with scripts, loading only from here. (Arcade's site_csp.)
const SITE_CSP: &str = "sandbox allow-scripts allow-popups allow-pointer-lock allow-downloads; default-src 'self' data: blob:; script-src 'self' 'unsafe-inline' 'unsafe-eval' data: blob:; style-src 'self' 'unsafe-inline' data:; img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' data: blob: http://arcadewallet.localhost; frame-src 'self' data: blob:; worker-src 'self' blob:; object-src 'none'; base-uri 'self'; form-action 'none'";
thread_local!(static PRIVATE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
/// Whether the tab that asks is a private one (lib.rs): nothing of it is kept.
pub fn set_private(p: bool) {
    PRIVATE.with(|x| x.set(p));
}
thread_local!(static TAB: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
/// The tab that asks (lib.rs): told when a page it was shown from the cache has a newer version.
pub fn set_tab(t: &str) {
    TAB.with(|x| *x.borrow_mut() = t.to_string());
}

/// Who asks on this thread: (private, tab). For threads that fetch for a page (load.rs) to ask the same way.
pub fn asker() -> (bool, String) {
    (PRIVATE.with(|p| p.get()), TAB.with(|t| t.borrow().clone()))
}

/// The chain of the app page a request comes from (its own address: /app pages are served with Referrer-Policy
/// unsafe-url), else of the last app opened.
fn app_chain(referer: &str) -> Option<String> {
    static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let from = referer.split_once("/app/").and_then(|(_, r)| r.split('/').next()).map(String::from);
    let mut l = LAST.lock().unwrap();
    if let Some(c) = from.filter(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_alphanumeric())) {
        *l = c;
    }
    (!l.is_empty()).then(|| l.clone())
}

/// Our pages' shell, with the user's home chain (the explorer opens on it) and whether this is the phone app.
fn page_html(st: &Arc<AppState>) -> String {
    let home = crate::read_store(&st.dir, "settings")["home_chain"].as_str().filter(|k| k.len() <= 16 && k.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or("").to_string();
    PAGE_HTML.replacen("<html lang=\"en\">", &format!("<html lang=\"en\" data-home=\"{home}\"{}>", if cfg!(feature = "phone") { " data-phone=\"1\"" } else { "" }), 1)
}

/// An app's saves (arcade.storage), a file each in `apps`.
fn app_saves(st: &Arc<AppState>, id: &str) -> std::path::PathBuf {
    use sha2::{Digest, Sha256};
    st.dir.join("apps").join(format!("{}.json", hex::encode(&Sha256::digest(id.as_bytes())[..16])))
}

/// Our own pages: scripts of ours only.
const OUR_CSP: &str = "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; frame-src 'self'; style-src 'self' 'unsafe-inline'; script-src http://web3.localhost/_static/; connect-src 'self' http://arcadewallet.localhost; object-src 'none'; base-uri 'none'; form-action 'self'";

fn resp(code: u16, ctype: &str, headers: &[(&str, String)], body: Vec<u8>) -> Response<Vec<u8>> {
    let mut b = Response::builder().status(code).header("Content-Type", ctype).header("X-Content-Type-Options", "nosniff");
    for (k, v) in headers {
        b = b.header(*k, v.as_str());
    }
    b.body(body).unwrap_or_else(|_| Response::new(Vec::new()))
}

fn json_resp(code: u16, v: &Value) -> Response<Vec<u8>> {
    resp(code, "application/json", &[("Cache-Control", "no-store".into())], v.to_string().into_bytes())
}

fn text(code: u16, s: &str) -> Response<Vec<u8>> {
    resp(code, "text/plain; charset=utf-8", &[], s.as_bytes().to_vec())
}

fn error_page(code: u16, title: &str, why: &str) -> Response<Vec<u8>> {
    // (The same address again.)
    error_page_with(code, title, why, if code == 404 && title == "Not found" { "" } else { "<p><a href=\"\">Try again</a></p>" })
}

/// `more`: markup of ours under the words (a link to try).
fn error_page_with(code: u16, title: &str, why: &str, more: &str) -> Response<Vec<u8>> {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let html = format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width, initial-scale=1\"><title>{t}</title><link rel=stylesheet href=/_static/page.css><link rel=stylesheet href=/_static/theme.css id=theme><body class=err><main><h1>{t}</h1><p>{w}</p>{more}<p><a href=/>Web3 home</a></p></main>",
        t = esc(title),
        w = esc(why)
    );
    resp(code, "text/html; charset=utf-8", &[("Content-Security-Policy", OUR_CSP.into())], html.into_bytes())
}

fn query_map(q: &str) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    for kv in q.split('&').filter(|s| !s.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        let d = |s: &str| urlencoding::decode(&s.replace('+', " ")).map(|c| c.into_owned()).unwrap_or_default();
        m.insert(d(k), Value::String(d(v)));
    }
    m
}

// ---------------- deploy sites the linked arcade can't serve ----------------
//
// A name whose site is a deploy (v2: {"p":"deploy","entry","map":{path: inscription id},"sha256"?,"mount"?}) is served
// file by file by an arcade that holds the name's chain. An arcade without that chain finds the name over the mesh but
// answers its deploy with an empty page (Arcade v0.1.230: any_site's deploy case has no page). The browser then reads
// the deploy itself, as Arcade's serve_deploy does: the manifest and each file are inscriptions, which any arcade
// fetches over the mesh.

/// Deploys read here, by "chain|name": (when, manifest). Kept DEPLOY_KEEP, so a page's files don't ask again.
static DEPLOYS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Value)>>> = std::sync::LazyLock::new(Default::default);
const DEPLOY_KEEP: std::time::Duration = std::time::Duration::from_secs(300);
/// Most deploys one file's lookup reads (its own and mounted ones), as Arcade's MOUNT_MOST.
const MOUNT_MOST: usize = 8;

/// An inscription's bytes and type, over the mesh; read here from its transactions on `chain` when no arcade serves it.
fn content(st: &Arc<AppState>, chain: &str, id: &str) -> Result<(String, Vec<u8>), String> {
    if let Some(c) = crate::rebuild::kept(id) {
        return Ok(c);
    }
    match st.mesh.ask(json!({"do": "content", "id": id}), Vec::new()) {
        Ok(crate::mesh::Reply::Bytes { what, bytes }) => {
            let c = (what["ctype"].as_str().unwrap_or("").to_string(), bytes);
            keep_chains(id, &what, &c);
            Ok(c)
        }
        Ok(crate::mesh::Reply::Json(_)) => Err("the arcade answered with something that isn't content".into()),
        Err(_) => rebuilt(st, chain, id),
    }
}

/// Keeps in memory, while the browser runs, content its arcade read from the chain (it never changes).
fn keep_chains(id: &str, what: &Value, c: &(String, Vec<u8>)) {
    if what["vouched"] == "Chain" && what["screening"].is_null() {
        crate::rebuild::keep(id, c);
    }
}

/// Inscription `id` rebuilt from its transactions (crate::rebuild), with a line in sites.log.
fn rebuilt(st: &Arc<AppState>, chain: &str, id: &str) -> Result<(String, Vec<u8>), String> {
    let t = std::time::Instant::now();
    let r = crate::rebuild::content(&|cmd, req| st.mesh.x(chain, cmd, req), chain, id);
    log_line(st, &match &r {
        Ok((ct, b)) => format!("rebuilt {chain} {id} ctype={ct:?} bytes={} in {:.1}s", b.len(), t.elapsed().as_secs_f32()),
        Err(e) => format!("rebuilt {chain} {id} error={e} in {:.1}s", t.elapsed().as_secs_f32()),
    });
    r
}

/// The chain of the last deploy read here: where a /content id on its page most likely is.
static LAST_CHAIN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn manifest(st: &Arc<AppState>, chain: &str, id: &str) -> Result<Value, String> {
    let (_, b) = content(st, chain, id)?;
    let d: Value = serde_json::from_slice(&b).map_err(|_| format!("{id} isn't a deploy"))?;
    if d["p"] != "deploy" || !d["map"].is_object() {
        return Err(format!("{id} isn't a deploy"));
    }
    Ok(d)
}

/// The deploy of name `name` on `chain`, from the mesh (explorer.site), kept a while.
fn deploy_of(st: &Arc<AppState>, chain: &str, name: &str) -> Result<Value, String> {
    let key = format!("{chain}|{name}");
    if let Some((at, d)) = DEPLOYS.lock().unwrap().get(&key) {
        if at.elapsed() < DEPLOY_KEEP {
            return Ok(d.clone());
        }
    }
    let v = st.mesh.x(chain, "explorer.site", json!({"chain": chain, "name": name}))?;
    if v["site"]["kind"] != "deploy" {
        return Err(format!("{name}'s site isn't a deploy"));
    }
    let id = v["site"]["id"].as_str().ok_or("the deploy has no id")?.trim().to_lowercase();
    let d = manifest(st, chain, &id)?;
    DEPLOYS.lock().unwrap().insert(key, (std::time::Instant::now(), d.clone()));
    Ok(d)
}

fn known_deploy(chain: &str, name: &str) -> bool {
    DEPLOYS.lock().unwrap().get(&format!("{chain}|{name}")).is_some_and(|(at, _)| at.elapsed() < DEPLOY_KEEP)
}

/// What `path` means in deploy `d` (and its mounts): (inscription id, the map entry, its sha256), as Arcade's deploy_lookup.
fn lookup(st: &Arc<AppState>, chain: &str, d: &Value, path: &str, seen: &mut Vec<String>) -> Option<(String, String, Option<String>)> {
    let want = if path.is_empty() || path == "/" { d["entry"].as_str().unwrap_or("/index.html").to_string() } else { path.to_string() };
    let tries = if want.ends_with('/') { vec![format!("{want}index.html")] } else { vec![want.clone(), format!("{want}.html"), format!("{want}/index.html")] };
    for t in &tries {
        if let Some(id) = d["map"].get(t.as_str()).and_then(|v| v.as_str()) {
            return Some((id.trim().to_lowercase(), t.clone(), d["sha256"].get(t.as_str()).and_then(|v| v.as_str()).map(String::from)));
        }
    }
    let mut mounts: Vec<(&String, &Value)> = d["mount"].as_object().map(|m| m.iter().collect()).unwrap_or_default();
    mounts.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
    for (prefix, did) in mounts {
        let Some(rest) = want.strip_prefix(prefix.trim_end_matches('/')).filter(|r| r.is_empty() || r.starts_with('/')) else { continue };
        let Some(did) = did.as_str().map(|s| s.trim().to_lowercase()) else { continue };
        if seen.contains(&did) || seen.len() >= MOUNT_MOST {
            continue;
        }
        seen.push(did.clone());
        let Ok(sub) = manifest(st, chain, &did) else { continue };
        let sub_path = if rest.starts_with('/') { rest.to_string() } else { format!("/{rest}") };
        if let Some(f) = lookup(st, chain, &sub, &sub_path, seen) {
            return Some(f);
        }
    }
    None
}

fn hash_ok(want: &str, bytes: &[u8]) -> bool {
    use sha2::Digest;
    let w = want.trim().trim_start_matches("sha256:").to_lowercase();
    hex::encode(sha2::Sha256::digest(bytes)) == w
}

/// A file's type by its name, where the inscription's own type says nothing useful.
fn type_by_name(entry: &str, ct: &str) -> String {
    let ext = entry.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let by = match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "txt" => "text/plain; charset=utf-8",
        _ => "",
    };
    if !by.is_empty() && (ct.is_empty() || ct.starts_with("text/plain") || ct.starts_with("application/octet-stream")) {
        return by.to_string();
    }
    if ct.is_empty() { "application/octet-stream".into() } else { ct.to_string() }
}

/// Serve `path` of name `name`'s deploy on `chain`, read here over the mesh.
fn serve_deploy_here(st: &Arc<AppState>, chain: &str, name: &str, path: &str) -> Response<Vec<u8>> {
    let d = match deploy_of(st, chain, name) {
        Ok(d) => d,
        Err(e) => return error_page(502, &format!("{name}'s site couldn't be loaded"), &format!("Its site is a deploy, and the arcade this browser is linked to can't serve it ({e}).")),
    };
    *LAST_CHAIN.lock().unwrap() = chain.to_string();
    let mut seen = Vec::new();
    let Some((id, entry, sha)) = lookup(st, chain, &d, path, &mut seen) else {
        return error_page(404, "Not found", &format!("{name} has no {path} in its deploy."));
    };
    let (ct, bytes) = match content(st, chain, &id) {
        Ok(c) => c,
        Err(e) => return error_page(502, &format!("{path} couldn't be loaded"), &format!("{id}: {e}")),
    };
    let asked = d["sha256"].get(path).and_then(|v| v.as_str()).map(String::from);
    if sha.iter().chain(asked.iter()).any(|w| !hash_ok(w, &bytes)) {
        return error_page(502, &format!("{path} was refused"), "It doesn't match the hash its deploy gives.");
    }
    let h = [("Content-Security-Policy", SITE_CSP.to_string()), ("Access-Control-Allow-Origin", "*".into()), ("Cache-Control", "no-store".into())];
    resp(200, &type_by_name(&entry, &ct), &h, bytes)
}

/// An arcade's answer that means "a deploy I can't serve": its empty page (code 200, "<p></p>"), or its own
/// "can't be read here yet" / "isn't readable here yet".
fn cant_serve_deploy(code: u16, bytes: &[u8]) -> bool {
    if bytes.len() > 512 {
        return false;
    }
    let b = String::from_utf8_lossy(bytes);
    (code == 200 && b.trim_end().ends_with("<p></p>")) || ((code == 502 || code == 503) && (b.contains("can't be read here yet") || b.contains("isn't readable here yet")))
}

/// "/site/<chain>/<name>/<page>" as (chain, name, "/<page>"), for a name on a chain.
fn site_parts(path: &str) -> Option<(String, String, String)> {
    let rest = path.strip_prefix("/site/")?;
    let mut it = rest.splitn(3, '/');
    let chain = it.next()?.to_lowercase();
    let name = it.next()?.to_lowercase();
    if chain.is_empty() || name.is_empty() {
        return None;
    }
    Some((chain, name, format!("/{}", it.next().unwrap_or(""))))
}

/// One line per name-site answer in sites.log (path, code, type, size or the error), to see what a blank page got.
/// Paths and sizes only: never the page itself. Started over past 256 KB.
fn site_log(st: &Arc<AppState>, path: &str, r: &Result<crate::mesh::Reply, String>) {
    let line = match r {
        Ok(crate::mesh::Reply::Bytes { what, bytes }) => format!("{} code={} ctype={} bytes={} screening={}", path, what["code"], what["ctype"], bytes.len(), what["screening"]),
        Ok(crate::mesh::Reply::Json(_)) => format!("{path} json"),
        Err(e) => format!("{path} error={e}"),
    };
    log_line(st, &line);
}

fn log_line(st: &Arc<AppState>, line: &str) {
    use std::io::Write;
    let f = st.dir.join("sites.log");
    if std::fs::metadata(&f).map(|m| m.len() > 256 << 10).unwrap_or(false) {
        let _ = std::fs::remove_file(&f);
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(&f) {
        // (One write: lines of several requests at once stay whole.)
        let _ = o.write_all(format!("{secs} {line}\n").as_bytes());
    }
}

/// Said to a page that asks for chain data before the user has an @name.
pub const NEED_NAME: &str = "this needs your registered Arcade @name: open the wallet to claim one";

/// In place of any Web3 page or file until the user has a registered @name: how to get one, for a page; a refusal for
/// anything else.
fn join(req: &Request<Vec<u8>>, path: &str) -> Response<Vec<u8>> {
    if path.starts_with("/_api/") {
        return json_resp(200, &json!({"error": NEED_NAME}));
    }
    let dest = req.headers().get("sec-fetch-dest").and_then(|v| v.to_str().ok()).unwrap_or("");
    let page = matches!(dest, "document" | "iframe" | "") && !path.starts_with("/content/") && !path.starts_with("/r/");
    if !page {
        return text(403, NEED_NAME);
    }
    resp(200, "text/html; charset=utf-8", &[("Content-Security-Policy", OUR_CSP.into()), ("Cache-Control", "no-store".into())], JOIN_HTML.as_bytes().to_vec())
}

/// The dunes `address` holds (crate::dunes).
pub fn dunes_of(st: &AppState, chain: &str, address: &str) -> Result<Value, String> {
    let v = st.mesh.ask(json!({"do": "coins", "chain": chain, "addresses": [address]}), Vec::new())?.json()?;
    crate::dunes::held(&|cmd, req| st.mesh.x(chain, cmd, req), chain, &v["addresses"][address])
}

/// Answer one request (on a thread of its own: mesh questions wait).
pub fn handle(st: &Arc<AppState>, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let r = localized(req.uri().path().starts_with("/_static/"), handle_inner(st, req));
    // A short plain-text refusal opened as a page of its own (a tab, not a page's own fetch) is shown as our error page:
    // as plain text a phone lays it out 980 wide, and it has no way back.
    let h = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
    let page = h("sec-fetch-dest") == "document" || h("sec-fetch-dest").is_empty() && h("accept").starts_with("text/html");
    let plain = r.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|c| c.starts_with("text/plain"));
    if page && plain && r.status().as_u16() >= 400 && r.body().len() <= 2000 {
        let code = r.status().as_u16();
        let why = String::from_utf8_lossy(r.body()).trim().to_string();
        let title = match code {
            404 => "Not found",
            403 => "This can't be opened",
            _ => "This page couldn't load",
        };
        return error_page(code, title, if why.is_empty() { "No arcade could send it just now." } else { &why });
    }
    r
}

/// On Linux: our own pages (those with OUR_CSP) and files (`ours_file`: /_static/) name the addresses in this
/// platform's form, and so does every security policy. A page from a chain is never changed.
fn localized(ours_file: bool, mut r: Response<Vec<u8>>) -> Response<Vec<u8>> {
    if ORIGIN == "http://web3.localhost" {
        return r;
    }
    let csp = r.headers().get("content-security-policy").and_then(|v| v.to_str().ok()).map(String::from);
    let text = r.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|c| c.starts_with("text/"));
    if text && (ours_file || csp.as_deref() == Some(OUR_CSP)) {
        if let Ok(s) = std::str::from_utf8(r.body()) {
            let s = local(s).into_owned();
            *r.body_mut() = s.into_bytes();
        }
    }
    if let Some(v) = csp.and_then(|c| tauri::http::HeaderValue::from_str(&local(&c)).ok()) {
        r.headers_mut().insert("content-security-policy", v);
    }
    r
}

fn handle_inner(st: &Arc<AppState>, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let path = urlencoding::decode(req.uri().path()).map(|c| c.into_owned()).unwrap_or_else(|_| req.uri().path().to_string());
    let query = req.uri().query().unwrap_or("").to_string();
    let origin = req.headers().get("origin").and_then(|v| v.to_str().ok()).map(String::from);
    if path.contains("..") {
        return text(400, "bad path");
    }
    match path.as_str() {
        "/_static/page.js" => return resp(200, "text/javascript; charset=utf-8", &[], PAGE_JS.as_bytes().to_vec()),
        #[cfg(feature = "phone")]
        "/_static/phone-welcome.js" => return resp(200, "text/javascript; charset=utf-8", &[], include_bytes!("../web3/phone-welcome.js").to_vec()),
        #[cfg(feature = "phone")]
        "/_static/phone-welcome.css" => return resp(200, "text/css; charset=utf-8", &[], include_bytes!("../web3/phone-welcome.css").to_vec()),
        "/_static/load.js" => return resp(200, "text/javascript; charset=utf-8", &[], include_bytes!("../web3/load.js").to_vec()),
        "/_static/load.css" => return resp(200, "text/css; charset=utf-8", &[], include_bytes!("../web3/load.css").to_vec()),
        "/_static/explore.js" => return resp(200, "text/javascript; charset=utf-8", &[], EXPLORE_JS.as_bytes().to_vec()),
        "/_static/makers.js" => return resp(200, "text/javascript; charset=utf-8", &[], MAKERS_JS.as_bytes().to_vec()),
        "/_static/inscribe.js" => return resp(200, "text/javascript; charset=utf-8", &[], INSCRIBE_JS.as_bytes().to_vec()),
        "/_static/holdings.js" => return resp(200, "text/javascript; charset=utf-8", &[], HOLDINGS_JS.as_bytes().to_vec()),
        "/_static/model.js" => return resp(200, "text/javascript; charset=utf-8", &[], MODEL_JS.as_bytes().to_vec()),
        "/_static/chains.js" => return resp(200, "text/javascript; charset=utf-8", &[], CHAINS_JS.as_bytes().to_vec()),
        "/_static/logo.png" => return resp(200, "image/png", &[], LOGO.to_vec()),
        "/_static/page.css" => return resp(200, "text/css; charset=utf-8", &[("Access-Control-Allow-Origin", "*".into())], PAGE_CSS.as_bytes().to_vec()),
        "/_static/theme.css" => return resp(200, "text/css; charset=utf-8", &[("Cache-Control", "no-store".into())], crate::theme::sheet(st).into_bytes()),
        "/_static/welcome.js" => return resp(200, "text/javascript; charset=utf-8", &[], WELCOME_JS.as_bytes().to_vec()),
        "/_static/join.js" => return resp(200, "text/javascript; charset=utf-8", &[], JOIN_JS.as_bytes().to_vec()),
        "/_static/welcome.css" => return resp(200, "text/css; charset=utf-8", &[], WELCOME_CSS.as_bytes().to_vec()),
        "/_welcome" => return resp(200, "text/html; charset=utf-8", &[("Content-Security-Policy", OUR_CSP.into()), ("Cache-Control", "no-store".into())], WELCOME_HTML.as_bytes().to_vec()),
        "/_api/status" => {
            // (Pages see the arcade by name and version, never its address.)
            let mut v = serde_json::to_value(st.mesh.status()).unwrap_or_default();
            if let Some(o) = v.as_object_mut() {
                o.remove("addr");
                o.remove("error");
            }
            return json_resp(200, &v);
        }
        _ if !path.starts_with("/_static/") && !st.registered() => return join(req, &path),
        "/_api/x" => {
            // Our pages only: a name site is an opaque origin ("null") and gets nothing here.
            if origin.as_deref().is_some_and(|o| o != ORIGIN) || req.method() != "POST" {
                return json_resp(403, &json!({"error": "not for this page"}));
            }
            let q: Value = serde_json::from_slice(req.body()).unwrap_or_default();
            let r = st.mesh.x(q["chain"].as_str().unwrap_or(""), q["cmd"].as_str().unwrap_or(""), q["req"].clone());
            return match r {
                Ok(v) => json_resp(200, &json!({"result": v})),
                Err(e) => json_resp(200, &json!({"error": e})),
            };
        }
        _ => {}
    }
    if let Some((n, b)) = path.strip_prefix("/_static/coins/").and_then(|f| COINS.iter().find(|c| c.0 == f)) {
        return resp(200, if n.ends_with(".svg") { "image/svg+xml" } else { "image/png" }, &[], b.to_vec());
    }
    if matches!(path.as_str(), "/_api/apps" | "/_api/apps_hidden" | "/_api/apps_deleted" | "/_api/app" | "/_api/saves" | "/_api/saves_pass") {
        if origin.as_deref().is_some_and(|o| o != ORIGIN) || req.method() != "POST" {
            return json_resp(403, &json!({"error": "not for this page"}));
        }
        let q: Value = serde_json::from_slice(req.body()).unwrap_or_default();
        let s = |k: &str| q[k].as_str().unwrap_or("");
        let r = match path.as_str() {
            "/_api/apps" => crate::apps::list(&st.mesh, s("chain")).map(|v| json!(v)),
            "/_api/apps_hidden" => Ok(json!(crate::apps::hidden())),
            "/_api/apps_deleted" => crate::apps::deleted(&st.mesh, s("chain")).map(|v| json!(v)),
            "/_api/app" => crate::apps::one(&st.mesh, s("chain"), s("txid")),
            "/_api/saves_pass" => Ok(json!(if PRIVATE.with(|x| x.get()) { None } else { crate::saves::pass_of(&st.dir, &format!("/content/{}", s("id"))) })),
            // An app's saves: read, or kept when `items` is given (never for a private tab).
            _ => {
                let f = app_saves(st, s("id"));
                if PRIVATE.with(|x| x.get()) {
                    Ok(json!({}))
                } else if q["items"].is_object() {
                    let t = q["items"].to_string();
                    if t.len() > 8 << 20 {
                        Err("this app's saves are past 8 MB".into())
                    } else {
                        let tmp = f.with_extension("tmp");
                        std::fs::create_dir_all(st.dir.join("apps")).and_then(|_| std::fs::write(&tmp, t)).and_then(|_| std::fs::rename(&tmp, &f)).map(|_| json!({})).map_err(|e| e.to_string())
                    }
                } else {
                    Ok(std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({})))
                }
            }
        };
        return json_resp(200, &r.map(|v| json!({"result": v})).unwrap_or_else(|e| json!({"error": e})));
    }
    if path.starts_with("/r/") {
        let a = crate::apps::page_api(&st.mesh, &app_chain(req.headers().get("referer").and_then(|v| v.to_str().ok()).unwrap_or("")).unwrap_or_else(|| "arctest".into()), req.method().as_str(), &path, &query);
        return resp(a.code, a.ctype, &[("Access-Control-Allow-Origin", "*".into()), ("Access-Control-Allow-Headers", "*".into()), ("Cache-Control", "no-store".into())], a.body);
    }
    if path == "/_api/git" {
        // Repositories on ARCADE, for our Code pages (crate::git).
        if origin.as_deref().is_some_and(|o| o != ORIGIN) || req.method() != "POST" {
            return json_resp(403, &json!({"error": "not for this page"}));
        }
        return match crate::git::page(crate::apps::code(&st.mesh), &serde_json::from_slice(req.body()).unwrap_or_default()) {
            Ok(crate::git::Answer::Json(v)) => json_resp(200, &json!({"result": v})),
            Ok(crate::git::Answer::Bytes(b)) => resp(200, "application/octet-stream", &[("Cache-Control", "no-store".into())], b),
            Err(e) => json_resp(200, &json!({"error": e})),
        };
    }
    if path == "/_api/dunes" {
        // The dunes an address holds (crate::dunes).
        if origin.as_deref().is_some_and(|o| o != ORIGIN) || req.method() != "POST" {
            return json_resp(403, &json!({"error": "not for this page"}));
        }
        let q: Value = serde_json::from_slice(req.body()).unwrap_or_default();
        let (chain, a) = (q["chain"].as_str().unwrap_or("").to_string(), q["address"].as_str().unwrap_or("").to_string());
        return match dunes_of(st, &chain, &a) {
            Ok(v) => json_resp(200, &json!({"result": v})),
            Err(e) => json_resp(200, &json!({"error": e})),
        };
    }
    if path == "/_api/texts" {
        // Small texts inscribed (token operations, names), many at once, read here from their transactions.
        if origin.as_deref().is_some_and(|o| o != ORIGIN) || req.method() != "POST" {
            return json_resp(403, &json!({"error": "not for this page"}));
        }
        let q: Value = serde_json::from_slice(req.body()).unwrap_or_default();
        let chain = q["chain"].as_str().unwrap_or("").to_string();
        let ids: Vec<String> = q["ids"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).take(64).collect();
        return match crate::rebuild::texts(&|cmd, req| st.mesh.x(&chain, cmd, req), &chain, &ids) {
            Ok(m) => json_resp(200, &json!({"result": m})),
            Err(e) => json_resp(200, &json!({"error": e})),
        };
    }
    if path == "/" || path.starts_with("/_/") {
        return resp(200, "text/html; charset=utf-8", &[("Content-Security-Policy", OUR_CSP.into()), ("Cache-Control", "no-store".into())], page_html(st).into_bytes());
    }
    // What a site's page saves (crate::saves), with the key it was served.
    if let Some(key) = path.strip_prefix("/_saves/").filter(|_| req.method() == "POST") {
        let said = serde_json::from_slice(req.body()).unwrap_or_default();
        let r = if PRIVATE.with(|p| p.get()) { Err("a private tab keeps nothing".to_string()) } else { crate::saves::put(&st.dir, key, &said) };
        let (code, v) = match r { Ok(()) => (200, json!({})), Err(e) => (400, json!({"error": e})) };
        return resp(code, "application/json", &[("Access-Control-Allow-Origin", "*".into()), ("Cache-Control", "no-store".into())], v.to_string().into_bytes());
    }
    if path == "/_load" {
        // How far a site being fetched is (crate::load): counts only.
        return json_resp(200, &crate::load::state(st, &query_map(&query)));
    }
    // A page on this computer opened as on-chain, for testing (crate::testpage): its folder only, sandboxed as a chain's.
    if let Some(rest) = path.strip_prefix("/_test/") {
        return match crate::testpage::read(rest) {
            // With its local storage, as a site's page (crate::saves), when the user has it on.
            Ok((ct, b)) => crate::saves::dress(&st.dir, req, &path, &query, PRIVATE.with(|p| p.get()), SITE_CSP, resp(200, ct, &[("Content-Security-Policy", SITE_CSP.into()), ("Access-Control-Allow-Origin", "*".into()), ("Cache-Control", "no-store".into())], b)),
            Err((code, why)) => error_page(code, "Test page", &why),
        };
    }
    if ["/content/", "/site/", "/lib/", "/app/"].iter().any(|p| path.starts_with(p)) {
        let h = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
        let (dest, referer) = (h("sec-fetch-dest"), h("referer"));
        // Opened as a page of its own (a link in an app): in our app page, which gives it what it asks for.
        if let Some((chain, id)) = path.strip_prefix("/app/").filter(|_| dest == "document").map(|r| r.split_once('/').unwrap_or(("", ""))) {
            return resp(302, "text/plain", &[("Location", format!("/_/app/{chain}/{id}"))], Vec::new());
        }
        // A tab opens a site: once all of it is here (crate::load). (Some engines don't say what a request is for.)
        let page = dest == "document" || dest.is_empty() && h("accept").starts_with("text/html");
        let dress = |r| crate::saves::dress(&st.dir, req, &path, &query, PRIVATE.with(|p| p.get()), SITE_CSP, r);
        if page && req.method() == "GET" && (path.starts_with("/content/") && !query.starts_with("on=dark") || path.starts_with("/site/")) {
            return dress(crate::load::open(st, &path, &query, referer));
        }
        if let Some(a) = crate::load::piece(&crate::load::key(&path, &query)) {
            return dress(a);
        }
        return dress(crate::load::steady(&path, || on_chain(st, &path, &query, referer)));
    }
    error_page(404, "Not found", "There is nothing at this web3 address.")
}

/// The page shown while a site's pieces are fetched (crate::load), at the site's own address.
pub fn loading_page() -> Response<Vec<u8>> {
    resp(200, "text/html; charset=utf-8", &[("Content-Security-Policy", OUR_CSP.into()), ("Cache-Control", "no-store".into())], LOAD_HTML.as_bytes().to_vec())
}

/// A page or file that is on a chain: /content/, /site/, /lib/ and /app/ addresses. `referer`: the page that asks.
/// From the Web3 cache when it is there (w3cache.rs): a name's site is then asked again in the background, and the tab
/// is told if it has changed. Private tabs neither read nor keep it.
pub fn on_chain(st: &Arc<AppState>, path: &str, query: &str, referer: &str) -> Response<Vec<u8>> {
    #[cfg(test)]
    if std::env::var("TEST_NODE").is_ok() {
        return on_chain_fresh(st, path, query, referer);
    }
    let Some(key) = crate::w3cache::key(path, query).filter(|_| !PRIVATE.with(|p| p.get())) else {
        return on_chain_fresh(st, path, query, referer);
    };
    if let Some(kept) = crate::w3cache::get(&st.dir, &key) {
        if crate::w3cache::changeable(path) && crate::w3cache::ask_again(&key) {
            let (st, path, query, referer, tab) = (st.clone(), path.to_string(), query.to_string(), referer.to_string(), TAB.with(|t| t.borrow().clone()));
            let was = kept.body().clone();
            std::thread::spawn(move || {
                crate::mesh::set_lane(crate::mesh::Lane { low: true, ..Default::default() });
                let fresh = on_chain_fresh(&st, &path, &query, &referer);
                if fresh.status() == 200 && *fresh.body() != was {
                    crate::w3cache::put(&st.dir, &key, &fresh);
                    if !tab.is_empty() {
                        crate::w3cache::newer(&tab, &key);
                    }
                }
            });
        }
        return kept;
    }
    let r = on_chain_fresh(st, path, query, referer);
    crate::w3cache::put(&st.dir, &key, &r);
    r
}

fn on_chain_fresh(st: &Arc<AppState>, path: &str, query: &str, referer: &str) -> Response<Vec<u8>> {
    // (Tests: read from an arcade's own web address, slowly, every third piece missing the first time.)
    #[cfg(test)]
    if let Ok(node) = std::env::var("TEST_NODE") {
        return tests::from_node(&node, path, query);
    }
    if let Some(id) = path.strip_prefix("/content/") {
        let id = id.trim_matches('/');
        // (A bare txid is one of an arcade ledger's, as apps name what they load: on the app's chain.)
        if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
            let on = app_chain(referer);
            let mut r = None;
            for c in on.iter().map(String::as_str).chain(["arctest", "peptest", "pep"].into_iter().filter(|c| on.as_deref() != Some(*c))) {
                let a = serve_app(st, c, id);
                let ok = a.status() == 200;
                r = Some(a);
                if ok {
                    break;
                }
            }
            return r.unwrap_or_else(|| text(404, "no such inscription"));
        }
        let r = serve_content(st, path, id);
        return if query.starts_with("on=dark") { on_dark(r) } else { r };
    }
    if path.starts_with("/site/") || path.starts_with("/lib/") {
        let mut q = query_map(query);
        let mut at = path.to_string();
        if let Some(c) = path.strip_prefix("/site/").and_then(|r| r.split('/').next()).filter(|c| !c.is_empty()) {
            *LAST_CHAIN.lock().unwrap() = c.to_lowercase();
        }
        // A deploy this browser already read (the linked arcade couldn't serve it): its files straight from the mesh.
        if let Some((chain, name, page)) = site_parts(&at) {
            if known_deploy(&chain, &name) {
                return serve_deploy_here(st, &chain, &name, &page);
            }
        }
        // The arcade's redirects are followed here (a page from a custom scheme that answers 3xx can be left blank).
        for _ in 0..4 {
            let r = st.mesh.ask(json!({"do": "site", "path": at, "query": q}), Vec::new());
            site_log(st, &at, &r);
            return match r {
                Ok(crate::mesh::Reply::Bytes { what, bytes }) => {
                    let code = what["code"].as_u64().unwrap_or(200) as u16;
                    if (300..400).contains(&code) {
                        match what["location"].as_str().filter(|l| l.starts_with("/site/") || l.starts_with("/lib/")) {
                            Some(l) => {
                                let (p, qs) = l.split_once('?').unwrap_or((l, ""));
                                at = urlencoding::decode(p).map(|c| c.into_owned()).unwrap_or_else(|_| p.to_string());
                                q = query_map(qs);
                                continue;
                            }
                            // A name that points at one inscription: that inscription is the site (its address stays the name's).
                            None => match what["location"].as_str().and_then(|l| l.strip_prefix("/content/")) {
                                Some(id) => return serve_content(st, &at, id.trim_matches('/')),
                                None => return error_page(502, "The site couldn't be loaded", "The arcade sent this page somewhere else that isn't a name site."),
                            },
                        }
                    }
                    if cant_serve_deploy(code, &bytes) {
                        if let Some((chain, name, page)) = site_parts(&at) {
                            return serve_deploy_here(st, &chain, &name, &page);
                        }
                    }
                    // (/site/<chain>/<name>/<page>: the name is the second part.)
                    let name = at.trim_start_matches("/site/").split('/').nth(1).unwrap_or("").to_string();
                    if code == 404 && !at.starts_with("/lib/") && at.matches('/').count() <= 4 {
                        // The same name may be on the chain's test network.
                        let chain = at.trim_start_matches("/site/").split('/').next().unwrap_or("").to_string();
                        let test = COINS.iter().any(|c| c.0.split('.').next() == Some(&format!("{chain}test")));
                        let more = if test && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b)) { format!("<p><a href=/site/{chain}test/{name}/>Look for {name} on the {chain} testnet</a></p>") } else { String::new() };
                        return error_page_with(404, &format!("{name} has no website on {chain}"), &String::from_utf8_lossy(&bytes), &more);
                    }
                    if bytes.is_empty() && code < 300 {
                        return error_page(502, &format!("{name} came back empty"), "The arcade answered with an empty page. Reload to ask again (another arcade may answer).");
                    }
                    let ctype = what["ctype"].as_str().filter(|c| !c.is_empty()).unwrap_or("application/octet-stream");
                    let h = [("Content-Security-Policy", SITE_CSP.to_string()), ("Access-Control-Allow-Origin", "*".into()), ("Cache-Control", "no-store".into())];
                    resp(code, ctype, &h, bytes)
                }
                Ok(crate::mesh::Reply::Json(v)) => json_resp(200, &v),
                Err(e) => error_page(502, "The site couldn't be loaded", &e),
            };
        }
        return error_page(502, "The site couldn't be loaded", "The arcade sent this page round in circles.");
    }
    let (chain, id) = path.strip_prefix("/app/").and_then(|r| r.split_once('/')).unwrap_or(("", ""));
    serve_app(st, chain, id)
}

/// A page or file of `chain`'s arcade ledger.
fn serve_app(st: &Arc<AppState>, chain: &str, id: &str) -> Response<Vec<u8>> {
        return match st.mesh.ask(json!({"do": "app", "chain": chain, "id": id.trim_matches('/')}), Vec::new()) {
            Ok(crate::mesh::Reply::Bytes { what, bytes }) => resp(
                200,
                what["ctype"].as_str().filter(|c| !c.is_empty()).unwrap_or("application/octet-stream"),
                &[("Content-Security-Policy", SITE_CSP.into()), ("Access-Control-Allow-Origin", "*".into()), ("Referrer-Policy", "unsafe-url".into()), ("Cache-Control", "no-store".into())],
                bytes,
            ),
            Ok(_) => error_page(502, "A strange answer", "The arcade answered with something that isn't an app."),
            Err(e) => error_page(404, "App not found", &e),
        };
}

/// A page inscribed, as our own dark pages frame it: one that names no background or colour scheme of its own is drawn
/// for a dark one (light words, see-through) instead of on the engine's white. What it holds isn't changed.
fn on_dark(mut r: Response<Vec<u8>>) -> Response<Vec<u8>> {
    let html = r.headers().get("Content-Type").and_then(|v| v.to_str().ok()).is_some_and(|c| c.starts_with("text/html"));
    if html && r.status() == 200 {
        let t = String::from_utf8_lossy(r.body()).to_ascii_lowercase();
        if !["background", "bgcolor", "color-scheme"].iter().any(|w| t.contains(w)) {
            r.body_mut().extend_from_slice(b"<meta name=\"color-scheme\" content=\"dark\">");
        }
    }
    r
}

/// Inscription `id` (asked for at `path`), over the mesh or rebuilt from its transactions.
fn serve_content(st: &Arc<AppState>, path: &str, id: &str) -> Response<Vec<u8>> {
    // (no-store: the browser engine keeps no copy on disk of what is on a chain.)
    let h = [("Content-Security-Policy", SITE_CSP.to_string()), ("Access-Control-Allow-Origin", "*".into()), ("Cache-Control", "no-store".into())];
    let ct = |t: &str| if t.is_empty() { "application/octet-stream".to_string() } else { t.to_string() };
    if let Some((t, b)) = crate::rebuild::kept(id) {
        return resp(200, &ct(&t), &h, b);
    }
    let r = st.mesh.ask(json!({"do": "content", "id": id}), Vec::new());
    site_log(st, path, &r);
    match r {
        Ok(crate::mesh::Reply::Bytes { what, bytes }) => {
            let c = (what["ctype"].as_str().unwrap_or("").to_string(), bytes);
            keep_chains(id, &what, &c);
            resp(200, &ct(&c.0), &h, c.1)
        }
        Ok(_) => error_page(502, "A strange answer", "The arcade answered with something that isn't content."),
        // (A picture no arcade could send in time isn't rebuilt: that asks far more than the picture did.)
        Err(e) if e == crate::mesh::GONE || crate::mesh::lane().low && !e.contains("has that inscription") => text(503, &e),
        Err(e) => {
            // No arcade serves it: from its transactions, on the last site's chain or on Dogecoin.
            let last = LAST_CHAIN.lock().unwrap().clone();
            let mut on: Vec<&str> = vec![last.as_str(), "doge"];
            on.retain(|c| !c.is_empty());
            on.dedup();
            match on.into_iter().find_map(|c| rebuilt(st, c, id).ok()) {
                Some((t, b)) => resp(200, &ct(&t), &h, b),
                None => error_page(404, "Inscription not found", &e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn from_node(node: &str, path: &str, query: &str) -> Response<Vec<u8>> {
        static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let n = {
            let mut s = SEEN.lock().unwrap();
            let known = s.iter().any(|p| p == path);
            s.push(path.into());
            if known { 1 } else { s.len() }
        };
        std::thread::sleep(std::time::Duration::from_millis(400 + 300 * (n as u64 % 4)));
        if n % 3 == 0 || std::env::var("TEST_MISS").is_ok_and(|m| path.contains(&m)) {
            return text(502, "missing this once");
        }
        let (code, r) = match ureq::get(&format!("{node}{}?{query}", urlencoding::encode(path).replace("%2F", "/"))).call() {
            Ok(r) => (200, r),
            Err(ureq::Error::Status(c, r)) => (c, r),
            Err(e) => return text(502, &e.to_string()),
        };
        let ct = r.header("content-type").unwrap_or("application/octet-stream").to_string();
        let mut b = Vec::new();
        let _ = std::io::Read::read_to_end(&mut r.into_reader(), &mut b);
        crate::mesh::lane().got.fetch_add(b.len() as u64, std::sync::atomic::Ordering::Relaxed);
        resp(code, &ct, &[("Content-Security-Policy", SITE_CSP.into()), ("Access-Control-Allow-Origin", "*".into()), ("Cache-Control", "no-store".into())], b)
    }

    #[test]
    fn an_arcades_empty_deploy_page_is_told_apart() {
        // Arcade v0.1.230's answer for a deploy it can't serve: head + "<p></p>", 42 bytes.
        let stub = b"<!doctype html><meta charset=utf-8><p></p>";
        assert_eq!(stub.len(), 42);
        assert!(cant_serve_deploy(200, stub));
        assert!(cant_serve_deploy(503, b"<!doctype html><meta charset=utf-8><p>x.doge's deploy can't be read here yet.</p>"));
        assert!(!cant_serve_deploy(200, b"<!doctype html><meta charset=utf-8><p>Hello</p>"));
        assert!(!cant_serve_deploy(404, stub));
        assert!(!cant_serve_deploy(200, &[b'a'; 4096]));
    }

    #[test]
    fn site_paths_split() {
        assert_eq!(site_parts("/site/doge/heimdall.doge/"), Some(("doge".into(), "heimdall.doge".into(), "/".into())));
        assert_eq!(site_parts("/site/doge/Heimdall.doge/a/b.js"), Some(("doge".into(), "heimdall.doge".into(), "/a/b.js".into())));
        assert_eq!(site_parts("/site/doge/heimdall.doge"), Some(("doge".into(), "heimdall.doge".into(), "/".into())));
        assert_eq!(site_parts("/site//x.mesh/"), None);
    }

    #[test]
    fn hashes_and_types() {
        assert!(hash_ok("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", b"hello"));
        assert!(hash_ok("sha256:2CF24DBA5FB0A30E26E83B2AC5B9E29E1B161E5C1FA7425E73043362938B9824", b"hello"));
        assert!(!hash_ok("00", b"hello"));
        assert_eq!(type_by_name("/index.html", ""), "text/html; charset=utf-8");
        assert_eq!(type_by_name("/a.js", "text/plain;charset=utf-8"), "text/javascript; charset=utf-8");
        assert_eq!(type_by_name("/index.html", "text/html;charset=utf-8"), "text/html;charset=utf-8");
    }
}

#[cfg(test)]
mod address_tests {
    use super::*;

    /// The two addresses in this platform's form (http://web3.localhost on Windows, web3://localhost on Linux).
    #[test]
    fn our_addresses_for_this_platform() {
        let u = |s: &str| s.parse::<tauri::Url>().unwrap();
        assert!(ours(&u(&format!("{ORIGIN}/_welcome"))) && ours(&u(&format!("{ORIGIN}/site/doge/x"))));
        for no in ["https://web3.localhost/", "http://web3.localhost.evil.example/", "web3://evil/", "http://example.org/", "arcadewallet://localhost/"] {
            assert!(!ours(&u(no)), "{no}");
        }
        assert!(!ours(&u(&format!("{ORIGIN}:8080/"))));
        assert_eq!(local("fetch('http://arcadewallet.localhost/_ui'); 'http://web3.localhost/'"), format!("fetch('{WALLET}/_ui'); '{ORIGIN}/'"));
        // Our pages open in a tab; another scheme still doesn't.
        assert!(crate::parse_url(&format!("{ORIGIN}/_welcome")).is_ok());
        assert!(crate::parse_url("web3://elsewhere/x").is_err() && crate::parse_url("javascript:1").is_err());
    }
}
