//! Opening an on-chain site whole: its page and the pieces the page names (scripts, styles, pictures, inscriptions in
//! inscriptions) are fetched first, behind a loading page of ours at the same address, and then the site is opened with
//! all of them at hand. A piece that doesn't come is asked for again. Everything is in memory, and only for a moment.

use crate::{mesh, web3, AppState};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::http::Response;

type Answer = Response<Vec<u8>>;

/// A site that is whole this soon is opened without the loading page.
const SOON: Duration = Duration::from_millis(600);
/// How long pieces wait in memory for the site to ask for them, and how much they may be in all.
const KEEP_FOR: Duration = Duration::from_secs(180);
const KEEP: usize = 64 << 20;
/// Most pieces waited for (a long gallery's others come as the site asks), how deep they may name each other, and how
/// long all of it may take.
const PIECES: usize = 80;
const DEEP: usize = 4;
const MOST: Duration = Duration::from_secs(150);
const AT_ONCE: usize = 6;
/// The loading page not heard of for this long: its tab is gone. (A hidden tab's page may ask once a minute only.)
const LEFT: Duration = Duration::from_secs(90);
const TRIES: u64 = 3;

#[derive(Default)]
struct Kept {
    /// Pieces, by address: taken as often as asked for.
    pieces: HashMap<String, (Instant, Answer)>,
    /// Pages, each opened once: reloading one asks the mesh anew.
    pages: HashMap<String, (Instant, Answer)>,
    size: usize,
}

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Default::default);
static LOADS: LazyLock<Mutex<HashMap<String, Arc<Load>>>> = LazyLock::new(Default::default);

impl Kept {
    fn tidy(&mut self) {
        let fresh = |_: &String, v: &mut (Instant, Answer)| v.0.elapsed() < KEEP_FOR;
        self.pieces.retain(fresh);
        self.pages.retain(fresh);
        self.size = self.pieces.values().chain(self.pages.values()).map(|v| v.1.body().len()).sum();
    }
}

/// A piece fetched ahead.
pub fn piece(key: &str) -> Option<Answer> {
    let k = KEPT.lock().unwrap();
    k.pieces.get(key).filter(|v| v.0.elapsed() < KEEP_FOR).map(|v| v.1.clone())
}

fn keep(key: &str, a: Answer, page: bool) {
    let mut k = KEPT.lock().unwrap();
    k.tidy();
    if !page && k.size + a.body().len() > KEEP {
        return;
    }
    k.size += a.body().len();
    let of = if page { &mut k.pages } else { &mut k.pieces };
    of.insert(key.to_string(), (Instant::now(), a));
}

struct Load {
    began: Instant,
    seen: Mutex<Instant>,
    total: AtomicU64,
    done: AtomicU64,
    /// Bytes come so far, of every piece.
    got: Arc<AtomicU64>,
    gone: Arc<AtomicBool>,
    /// The page itself is here.
    main: AtomicBool,
    ready: AtomicBool,
    missing: AtomicU64,
}

/// What an address is kept by.
pub fn key(path: &str, query: &str) -> String {
    if query.is_empty() { path.to_string() } else { format!("{path}?{query}") }
}

fn on_chain(path: &str) -> bool {
    ["/site/", "/content/", "/app/", "/lib/"].iter().any(|p| path.len() > p.len() && path.starts_with(p))
}

/// An answer that another try may better: no arcade had it just then.
fn failed(path: &str, a: &Answer) -> bool {
    matches!(a.status().as_u16(), 502..=504) || (a.status() == 404 && (path.starts_with("/content/") || path.starts_with("/app/")))
}

/// `f`, tried again while it fails (but not for long, nor for a page that was left).
pub fn steady(path: &str, f: impl Fn() -> Answer) -> Answer {
    let t = Instant::now();
    let mut n = 0;
    loop {
        let a = f();
        n += 1;
        if !failed(path, &a) || n >= TRIES || t.elapsed() > Duration::from_secs(20) {
            return a;
        }
        for _ in 0..n * 15 {
            if mesh::lane().gone.load(Relaxed) {
                return a;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// The page at an address a tab opens: the site once it is whole, or the loading page that waits for it.
pub fn open(st: &Arc<AppState>, path: &str, query: &str, referer: &str) -> Answer {
    let k = key(path, query);
    if let Some(a) = take(&k) {
        return a;
    }
    let l = start(st, &k, referer);
    let t = Instant::now();
    while t.elapsed() < SOON {
        if l.ready.load(Relaxed) && l.missing.load(Relaxed) == 0 {
            if let Some(a) = take(&k) {
                return a;
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    web3::loading_page()
}

/// The page, if it may be opened now.
fn take(k: &str) -> Option<Answer> {
    if LOADS.lock().unwrap().get(k).is_some_and(|l| !l.ready.load(Relaxed)) {
        return None;
    }
    let a = KEPT.lock().unwrap().pages.remove(k).filter(|v| v.0.elapsed() < KEEP_FOR)?.1;
    LOADS.lock().unwrap().remove(k);
    Some(a)
}

fn start(st: &Arc<AppState>, k: &str, referer: &str) -> Arc<Load> {
    let mut ls = LOADS.lock().unwrap();
    ls.retain(|_, l| !l.gone.load(Relaxed) && !(l.ready.load(Relaxed) && l.seen.lock().unwrap().elapsed() > KEEP_FOR));
    if let Some(l) = ls.get(k) {
        *l.seen.lock().unwrap() = Instant::now();
        return l.clone();
    }
    let l = Arc::new(Load {
        began: Instant::now(),
        seen: Mutex::new(Instant::now()),
        total: AtomicU64::new(1),
        done: AtomicU64::new(0),
        got: Default::default(),
        gone: Default::default(),
        main: AtomicBool::new(false),
        ready: AtomicBool::new(false),
        missing: AtomicU64::new(0),
    });
    ls.insert(k.to_string(), l.clone());
    let (s, me, k, r) = (st.clone(), l.clone(), k.to_string(), referer.to_string());
    let who = web3::asker();
    let _ = std::thread::Builder::new().name("site-load".into()).spawn(move || {
        run(&s, &me, &k, &r, &who);
        me.ready.store(true, Relaxed);
    });
    l
}

struct Want {
    key: String,
    picture: bool,
}

fn run(st: &Arc<AppState>, l: &Arc<Load>, k: &str, referer: &str, who: &(bool, String)) {
    let fetch = |w: &Want, main: bool| -> Answer {
        if let Some(a) = piece(&w.key).filter(|_| !main) {
            return a;
        }
        mesh::set_lane(mesh::Lane { low: w.picture, gone: l.gone.clone(), got: l.got.clone() });
        // (As the tab that opened the site: a private one keeps nothing in the Web3 cache.)
        web3::set_private(who.0);
        web3::set_tab(&who.1);
        let (path, query) = w.key.split_once('?').unwrap_or((&w.key, ""));
        steady(path, || web3::on_chain(st, path, query, if main { referer } else { k }))
    };
    let a = fetch(&Want { key: k.into(), picture: false }, true);
    let mut seen = HashSet::from([k.to_string()]);
    let mut next = if a.status() == 200 { named(k, &a, &mut seen) } else { Vec::new() };
    // (An app's page is asked for by the frame our own page puts it in.)
    keep(k, a, !k.starts_with("/app/"));
    l.main.store(true, Relaxed);
    l.done.fetch_add(1, Relaxed);
    let over = || l.gone.load(Relaxed) || l.ready.load(Relaxed) || l.began.elapsed() > MOST;
    for _ in 0..DEEP {
        next.truncate((PIECES as u64 + 1).saturating_sub(l.total.load(Relaxed)) as usize);
        if next.is_empty() || over() {
            break;
        }
        l.total.fetch_add(next.len() as u64, Relaxed);
        // (Pages and scripts before pictures: they name more.)
        next.sort_by_key(|w| !w.picture);
        let (todo, more) = (Mutex::new(std::mem::take(&mut next)), Mutex::new(Vec::new()));
        let seen = Mutex::new(&mut seen);
        std::thread::scope(|s| {
            for _ in 0..AT_ONCE {
                s.spawn(|| loop {
                    if l.seen.lock().unwrap().elapsed() > LEFT {
                        l.gone.store(true, Relaxed);
                    }
                    let Some(w) = todo.lock().unwrap().pop().filter(|_| !over()) else { break };
                    let a = fetch(&w, false);
                    if a.status() == 200 {
                        let found = named(&w.key, &a, &mut seen.lock().unwrap());
                        more.lock().unwrap().extend(found);
                        keep(&w.key, a, false);
                    } else if !w.picture && failed(&w.key, &a) {
                        // (A picture still missing doesn't hold the site back: the site asks for it again itself.)
                        l.missing.fetch_add(1, Relaxed);
                    }
                    l.done.fetch_add(1, Relaxed);
                });
            }
        });
        next = more.into_inner().unwrap();
    }
}

/// What the loading page asks: how far `u` is. `go`: open it as it is; `again`: start anew; `start`: start if it hasn't.
pub fn state(st: &Arc<AppState>, q: &serde_json::Map<String, Value>) -> Value {
    let u = q.get("u").and_then(|v| v.as_str()).unwrap_or("");
    let has = |k: &str| q.get(k).is_some_and(|v| v == "1");
    let Ok(url) = tauri::Url::parse(web3::ORIGIN).and_then(|o| o.join(u)) else { return json!({"ready": true}) };
    let k = of(&url);
    if url.host_str() != Some("web3.localhost") || !on_chain(url.path()) || url.path().contains("..") {
        return json!({"ready": true});
    }
    if has("again") {
        if let Some(l) = LOADS.lock().unwrap().remove(&k) {
            l.gone.store(true, Relaxed);
        }
        KEPT.lock().unwrap().pages.remove(&k);
    }
    let l = if has("again") || has("start") { Some(start(st, &k, "")) } else { LOADS.lock().unwrap().get(&k).cloned() };
    let Some(l) = l else { return json!({"ready": true}) };
    *l.seen.lock().unwrap() = Instant::now();
    if has("go") && l.main.load(Relaxed) {
        l.missing.store(0, Relaxed);
        l.ready.store(true, Relaxed);
        // (What is still out is asked for by the site itself.)
        l.gone.store(true, Relaxed);
    }
    let n = |x: &AtomicU64| x.load(Relaxed);
    json!({"ready": l.ready.load(Relaxed), "main": l.main.load(Relaxed), "total": n(&l.total), "done": n(&l.done), "bytes": n(&l.got), "missing": n(&l.missing)})
}

/// An address as the pages' requests are kept by.
fn of(u: &tauri::Url) -> String {
    key(&urlencoding::decode(u.path()).map(|p| p.into_owned()).unwrap_or_else(|_| u.path().into()), u.query().unwrap_or(""))
}

/// The pieces answer `a` (at address `k`) names that aren't `seen` yet.
fn named(k: &str, a: &Answer, seen: &mut HashSet<String>) -> Vec<Want> {
    let ct = a.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if a.body().len() > 8 << 20 {
        return Vec::new();
    }
    let t = String::from_utf8_lossy(a.body());
    let mut out: Vec<(String, bool)> = Vec::new();
    if ct.contains("html") || ct.contains("svg") {
        html(&t, &mut out);
    } else if ct.contains("css") {
        css(&t, &mut out);
    } else if ct.contains("javascript") {
        js(&t, &mut out);
    }
    let Ok(base) = tauri::Url::parse(web3::ORIGIN).and_then(|o| o.join(k)) else { return Vec::new() };
    out.into_iter()
        .filter_map(|(r, picture)| {
            let mut u = base.join(r.trim()).ok()?;
            u.set_fragment(None);
            let ok = u.scheme() == "http" && u.host_str() == Some("web3.localhost") && on_chain(u.path());
            // (The page itself under its other name, "…/" and "…", is no piece.)
            let w = Want { key: of(&u), picture };
            (ok && !w.key.contains("..") && seen.insert(w.key.clone())).then_some(w)
        })
        .collect()
}

/// `s` cut at `n` bytes or before, on a character's edge.
fn cut(s: &str, mut n: usize) -> &str {
    n = n.min(s.len());
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    &s[..n]
}

fn html(t: &str, out: &mut Vec<(String, bool)>) {
    let low = t.to_ascii_lowercase();
    let b = low.as_bytes();
    let mut i = 0;
    while let Some(p) = low[i..].find('<') {
        i += p + 1;
        if low[i..].starts_with("!--") {
            i = low[i..].find("-->").map_or(low.len(), |e| i + e + 3);
            continue;
        }
        let n = low[i..].bytes().take_while(|c| c.is_ascii_alphanumeric()).count();
        if n == 0 {
            continue;
        }
        let tag = &low[i..i + n];
        i += n;
        let mut at: HashMap<&str, &str> = HashMap::new();
        // Its attributes.
        while i < b.len() && b[i] != b'>' {
            if b[i].is_ascii_whitespace() || b[i] == b'/' || b[i] == b'=' {
                i += 1;
                continue;
            }
            let s = i;
            while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
                i += 1;
            }
            let name = &low[s..i];
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && b[i] == b'=' {
                i += 1;
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1;
                }
                let (s, e) = match b.get(i) {
                    Some(q @ (b'"' | b'\'')) => {
                        let s = i + 1;
                        let e = low[s..].find(*q as char).map_or(low.len(), |e| s + e);
                        i = (e + 1).min(low.len());
                        (s, e)
                    }
                    _ => {
                        let s = i;
                        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                            i += 1;
                        }
                        (s, i)
                    }
                };
                at.entry(name).or_insert(&t[s..e]);
            } else {
                at.entry(name).or_insert("");
            }
        }
        let has = |k: &str| at.get(k).map(|v| v.replace("&amp;", "&")).filter(|v| !v.is_empty());
        // (Pictures put off until they're scrolled to aren't waited for.)
        let lazy = at.get("loading").is_some_and(|v| v.eq_ignore_ascii_case("lazy"));
        let rel = at.get("rel").map(|r| r.to_ascii_lowercase()).unwrap_or_default();
        let r = match tag {
            "script" => has("src").map(|s| (s, false)),
            "link" if rel.contains("stylesheet") || rel.contains("preload") => has("href").map(|s| (s, false)),
            "iframe" | "embed" if !lazy => has("src").map(|s| (s, false)),
            "object" => has("data").map(|s| (s, false)),
            "img" if !lazy => has("src").map(|s| (s, true)),
            "image" => has("href").or_else(|| has("xlink:href")).map(|s| (s, true)),
            "video" => has("poster").map(|s| (s, true)),
            _ => None,
        };
        out.extend(r);
        if let Some(s) = has("style") {
            css(&s, out);
        }
        if matches!(tag, "script" | "style") {
            let end = low[i..].find(&format!("</{tag}")).map_or(low.len(), |e| i + e);
            let s = (i + 1).min(end);
            if tag == "style" { css(&t[s..end], out) } else { js(&t[s..end], out) }
            i = end;
        }
    }
}

fn css(t: &str, out: &mut Vec<(String, bool)>) {
    for (i, _) in t.match_indices("url(") {
        let r = cut(&t[i + 4..], 400);
        let Some(e) = r.find(')') else { continue };
        let u = r[..e].trim().trim_matches(['"', '\'']);
        if !u.is_empty() && !u.starts_with("data:") && !u.starts_with('#') {
            // (A font or a picture: the site shows without it.)
            out.push((u.into(), !u.to_ascii_lowercase().ends_with(".css")));
        }
    }
    for (i, _) in t.match_indices("@import") {
        let r = cut(&t[i + 7..], 400).trim_start();
        if let Some(q) = r.chars().next().filter(|c| matches!(c, '"' | '\'')) {
            out.extend(r[1..].split_once(q).map(|(u, _)| (u.into(), false)));
        }
    }
}

/// Scripts' files end so; what else a script names by its file is taken for a picture.
const CODE: &[&str] = &[".js", ".mjs", ".css", ".json", ".wasm", ".html"];
const MEDIA: &[&str] = &[".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".avif", ".glb", ".gltf", ".woff2"];

/// A script naming more inscriptions than this has them as data (a site's links, a gallery), not to start with.
const FEW: usize = 8;
/// Words just before an inscription's address in a script that loads it at once.
const LOADS_IT: &[&str] = &["import", "from", "fetch(", "importscripts(", "worker("];

fn js(t: &str, out: &mut Vec<(String, bool)>) {
    let b = t.as_bytes();
    // The inscription ids it names, however it puts their addresses together: (id, loaded at once).
    let mut ids: Vec<(&str, bool)> = Vec::new();
    let hex = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
    let mut i = 0;
    while i < b.len() {
        if !hex(b[i]) {
            i += 1;
            continue;
        }
        let s = i;
        while i < b.len() && hex(b[i]) {
            i += 1;
        }
        if i - s == 64 && b.get(i) == Some(&b'i') {
            let n = b[i + 1..].iter().take(6).take_while(|c| c.is_ascii_digit()).count();
            if n > 0 {
                i += 1 + n;
                let mut from = s.saturating_sub(48);
                while !t.is_char_boundary(from) {
                    from += 1;
                }
                let before = t[from..s].to_ascii_lowercase();
                let now = before.strip_suffix("/content/").is_some_and(|w| LOADS_IT.iter().any(|l| w.trim_end_matches(['"', '\'', '`', ' ', '(']).ends_with(l.trim_end_matches('('))));
                match ids.iter_mut().find(|x| x.0 == &t[s..i]) {
                    Some(x) => x.1 |= now,
                    None => ids.push((&t[s..i], now)),
                }
            }
        }
    }
    let few = ids.len() <= FEW;
    out.extend(ids.into_iter().filter(|x| few || x.1).map(|x| (format!("/content/{}", x.0), false)));
    // Files by name: "./lib.js", "/lib/pep/three/three.js".
    for (i, c) in t.char_indices().filter(|c| matches!(c.1, '"' | '\'' | '`')) {
        let r = cut(&t[i + 1..], 200);
        if !(r.starts_with("./") || r.starts_with("../") || r.starts_with('/')) {
            continue;
        }
        let Some((u, _)) = r.split_once(c) else { continue };
        if u.contains(|c: char| c.is_whitespace() || matches!(c, '$' | '{' | '<' | '+')) {
            continue;
        }
        let f = u.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
        if CODE.iter().any(|e| f.ends_with(e)) {
            out.push((u.into(), false));
        } else if MEDIA.iter().any(|e| f.ends_with(e)) {
            out.push((u.into(), true));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(ct: &str, b: &str) -> Answer {
        Response::builder().header("Content-Type", ct).body(b.as_bytes().to_vec()).unwrap()
    }

    fn names(at: &str, ct: &str, b: &str) -> Vec<(String, bool)> {
        named(at, &answer(ct, b), &mut HashSet::from([at.to_string()])).into_iter().map(|w| (w.key, w.picture)).collect()
    }

    #[test]
    fn a_pages_pieces_are_found() {
        let (a, b, c) = (format!("{}i0", "ab".repeat(32)), format!("{}i12", "cd".repeat(32)), format!("{}i0", "ef".repeat(32)));
        let page = format!(
            "<!doctype html><!-- <script src=/content/{c}></script> --><LINK rel=stylesheet href='css/site.css'><link rel=canonical href=/site/doge/other.doge/>\
             <a href=\"/content/{c}\">é</a><img src=\"/content/{a}\" alt=\"a > b\"><img loading=lazy src=late.png><img src=https://example.com/x.png>\
             <div style=\"background:url(bg.webp)\"></div><script>const x='{b}'; import('./app.js'); load(`./${{y}}.js`)</script><script src=main.js?v=2></script>"
        );
        let got = names("/site/doge/a.doge/", "text/html; charset=utf-8", &page);
        let want = [
            ("/site/doge/a.doge/css/site.css".to_string(), false),
            (format!("/content/{a}"), true),
            ("/site/doge/a.doge/bg.webp".into(), true),
            (format!("/content/{b}"), false),
            ("/site/doge/a.doge/app.js".into(), false),
            ("/site/doge/a.doge/main.js?v=2".into(), false),
        ];
        assert_eq!(got, want);
        assert_eq!(names("/site/doge/a.doge/css/site.css", "text/css", "@import \"b.css\"; a{background:url('../p.png')} b{c:url(data:x)}"), [("/site/doge/a.doge/p.png".into(), true), ("/site/doge/a.doge/css/b.css".into(), false)]);
        // A long list of inscriptions is data; what is loaded at once isn't.
        let many: String = (0..20).map(|i| format!("'{:064x}i0',", i + 1)).collect();
        assert_eq!(names("/content/x", "text/javascript", &format!("const all=[{many}]; import a from '/content/{a}'; await fetch(`/content/{b}`)")), [(format!("/content/{a}"), false), (format!("/content/{b}"), false)]);
        // Broken or cut-off pages end, and nothing outside the chain's addresses is taken.
        for bad in ["<", "<img src=\"", "<script>", "<img src=/_api/x><script src=/_static/page.js></script>", "<é", "url("] {
            assert!(names("/site/doge/a.doge/", "text/html", bad).is_empty(), "{bad}");
        }
    }

    #[test]
    fn a_piece_that_fails_is_tried_again() {
        let n = std::cell::Cell::new(0);
        let said = |codes: &'static [u16]| {
            n.set(0);
            let n = &n;
            move || {
                n.set(n.get() + 1);
                Response::builder().status(codes[n.get() - 1]).body(Vec::new()).unwrap()
            }
        };
        mesh::set_lane(Default::default());
        assert_eq!((steady("/content/x", said(&[404, 200])).status().as_u16(), n.get()), (200, 2));
        assert_eq!((steady("/site/doge/a/x.js", said(&[404])).status().as_u16(), n.get()), (404, 1));
        let l = mesh::Lane { gone: Arc::new(AtomicBool::new(true)), ..Default::default() };
        mesh::set_lane(l);
        assert_eq!((steady("/site/doge/a/", said(&[502, 200])).status().as_u16(), n.get()), (502, 1));
        mesh::set_lane(Default::default());
    }

    #[test]
    fn a_page_is_opened_once_and_its_pieces_stay() {
        keep("/site/t/p/", answer("text/html", "p"), true);
        keep("/site/t/p/x.js", answer("text/javascript", "x"), false);
        assert_eq!(take("/site/t/p/").unwrap().body(), b"p");
        assert!(take("/site/t/p/").is_none());
        assert!(piece("/site/t/p/x.js").is_some() && piece("/site/t/p/x.js").is_some());
    }
}
