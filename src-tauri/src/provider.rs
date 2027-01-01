//! window.arcade: the wallet routes for websites (web2 and web3 alike), at http://arcadewallet.localhost/<method>.
//!
//! A page can only ask. Who asks is read from the tab itself (its address in the browser, never what the page
//! says), and the request's Origin must be that tab's: a frame from another site inside the page is refused.
//! Connecting, signing and sending each show a sheet in the wallet sidebar; nothing happens until the user approves.
//!
//!   connect {chain}            -> {chain, address, tag}        (asks once per site and chain)
//!   address {chain}            -> {chain, address}             (a connected chain only)
//!   balance {chain}            -> {chain, address, balance, amount, pending, unit}
//!   chains                     -> {connected: [...], all: [...]}
//!   signMessage {message, chain} -> {chain, address, signature} (asks every time)
//!   send {chain, to, amount} | {chain, outputs: [{to, amount} | {data: hex}]}
//!                              -> {txid, fee}                  (asks every time, showing every output and the fee)
//!   disconnect                 -> {}
//!   address {chain, quiet: true} -> the address, or null (not connected, or the wallet locked): never asks
//!   balances {chains?}         -> {chain: balance | {error}} for several connected chains at once
//!   holdings {chain, limit?}   -> {balance, inscriptions, names, tokens, dunes, ...} (a connected chain)
//!   signPsbt {chain, psbtHex, signInputs?, sighashTypes?, autoFinalized?, label?} -> {signedPsbtHex, ...} (asks)
//!   signPsbts {chain, psbts: [...]} -> {signedPsbts: [...]}  (one sheet for all of them)
//!   autoApprove {chain, each, day?} -> asks the user to let small payments through without a sheet (web2 sites only)
//!   autoApproveState {chain}   -> {on, each, day, left}
//!   mint {chain, launch, label?} -> {txid, id}  an on-chain page's mint proposal (test chains only, as Arcade V1)
//!   ask {op, ...}              -> Arcade V1's builder questions (resolve, latest, feed, thread, collection, connect)
//! Full examples: docs/WALLET-API.md.

use crate::{inscribe, wallet, AppState};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::http::{Request, Response};
use tauri::{AppHandle, Emitter, Manager};

pub const SCRIPT: &str = include_str!("../web3/provider.js");

/// Where provider.js has the tab's key put in.
const KEY_MARK: &str = "__ARCADE_TAB_KEY__";

/// Each tab's wallet key (security review AB-05): written into the copy of provider.js the tab is made with, which keeps
/// it in the top frame only, and asked of every call from a page that isn't the browser's own. A frame inside an
/// on-chain page sends the same Origin as the page ("null": both are sandboxed), but it never has the key.
static TAB_KEYS: std::sync::LazyLock<Mutex<HashMap<String, String>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// Each tab's page as of its last load that took over the tab (AB-08): the address a tab reports changes as soon as a
/// new page is asked for, while the old one still runs, so a call is the page's whose load was committed last.
static PAGES: std::sync::LazyLock<Mutex<HashMap<String, tauri::Url>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// provider.js for a new tab `label`, with a new key of its own.
pub fn script_for(label: &str) -> String {
    use rand::RngCore;
    let key = format!("{:016x}{:016x}", rand::rngs::OsRng.next_u64(), rand::rngs::OsRng.next_u64());
    TAB_KEYS.lock().unwrap().insert(label.to_string(), key.clone());
    SCRIPT.replace(KEY_MARK, &key)
}

/// A page took over tab `label` (its load was committed: WebView2 ContentLoading, WebKit Committed).
pub fn page_started(label: &str, url: &tauri::Url) {
    PAGES.lock().unwrap().insert(label.to_string(), url.clone());
}

/// Tab `label` is gone.
pub fn tab_closed(label: &str) {
    TAB_KEYS.lock().unwrap().remove(label);
    PAGES.lock().unwrap().remove(label);
}

/// Whether a call to tab `label`'s wallet carries the tab's key (`t` in its query).
fn keyed(label: &str, query: Option<&str>) -> bool {
    let given = query.unwrap_or("").split('&').find_map(|kv| kv.strip_prefix("t=")).unwrap_or("");
    TAB_KEYS.lock().unwrap().get(label).is_some_and(|k| !given.is_empty() && k.as_bytes() == given.as_bytes())
}

fn out(code: u16, origin: &str, v: &Value) -> Response<Vec<u8>> {
    Response::builder()
        .status(code)
        .header("Content-Type", "application/json")
        .header("Access-Control-Allow-Origin", origin)
        .header("Access-Control-Allow-Methods", "POST")
        .header("Access-Control-Allow-Headers", "Content-Type")
        .header("Access-Control-Allow-Private-Network", "true")
        .header("Cache-Control", "no-store")
        .body(v.to_string().into_bytes())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

/// Who a tab's page is, as the user should read it.
pub struct Caller {
    /// The site's origin (the key its permissions are kept under).
    pub origin: String,
    /// What the sheet shows.
    pub shown: String,
    /// Our own web3 explorer pages.
    pub ours: bool,
}

/// Whether a page at `path` of ours, or a site's, is alone in its tab (not our page around an app's frame).
fn ours_alone(path: &str) -> bool {
    let p = urlencoding::decode(path).map(|c| c.into_owned()).unwrap_or_default();
    let mut seg = p.split('/').filter(|s| !s.is_empty());
    !(seg.next() == Some("_") && seg.next() == Some("app"))
}

pub fn caller(app: &AppHandle, label: &str, origin_header: Option<&str>) -> Result<Caller, String> {
    if !label.starts_with("tab-") {
        return Err("not from a tab".into());
    }
    let wv = app.get_webview(label).ok_or("no such tab")?;
    // (The page whose load took over the tab last, not the address being loaded: AB-08.)
    let committed = PAGES.lock().unwrap().get(label).cloned();
    let url = match committed {
        Some(u) => u,
        None => wv.url().map_err(|e| e.to_string())?,
    };
    let top = url.origin().ascii_serialization();
    if crate::web3::ours(&url) {
        let path = url.path().to_string();
        // Our page around an app (web3.rs /_/app): a stranger's page runs in it, so nothing in that tab reaches the
        // wallet or the browser's own controls, whatever its request says of where it comes from.
        if !ours_alone(&path) {
            return Err("apps can't use the wallet in Arcade Browser yet".into());
        }
        let mut seg = path.trim_start_matches('/').split('/');
        let (kind, a, b) = (seg.next().unwrap_or(""), seg.next().unwrap_or(""), seg.next().unwrap_or(""));
        let (key, shown, ours) = match kind {
            // /site/<chain>/<name>: each site its own (the chain may be left out: /site//<name>).
            "site" => {
                let name = if b.is_empty() { a } else { b };
                (format!("web3://site/{a}/{name}"), format!("{name} (a site on the chain)"), false)
            }
            "app" => (format!("web3://app/{a}/{b}"), format!("an Arcade app ({a} {}…)", &b[..b.len().min(10)]), false),
            "content" => (format!("web3://content/{a}"), format!("an inscription ({}…)", &a[..a.len().min(10)]), false),
            "_welcome" => (crate::web3::ORIGIN.to_string(), "the Arcade Browser welcome guide".to_string(), true),
            // A page on this computer opened as on-chain (testpage.rs): sandboxed like one, with the same rules.
            "_test" => {
                let file = urlencoding::decode(b).map(|c| c.into_owned()).unwrap_or_default();
                (format!("web3://test/{a}/{file}"), format!("your local test page ({file})"), false)
            }
            _ => (crate::web3::ORIGIN.to_string(), "the Arcade explorer".to_string(), true),
        };
        // Strangers' pages here are sandboxed (Origin "null"); our own pages carry our origin.
        let expect = if ours { crate::web3::ORIGIN } else { "null" };
        if origin_header.is_some_and(|o| o != expect) {
            return Err("a frame can't use the wallet of the page around it".into());
        }
        return Ok(Caller { origin: key, shown, ours });
    }
    if !matches!(url.scheme(), "https" | "http") {
        return Err("this page can't use the wallet".into());
    }
    if origin_header.is_some_and(|o| o != top) {
        return Err("a frame can't use the wallet of the page around it".into());
    }
    Ok(Caller { shown: url.host_str().unwrap_or(&top).to_string(), origin: top, ours: false })
}

/// What a message a site asks to have signed would be, when it is one of Arcade's own proofs made with the same key and
/// the same words: the proof that a node is run by this @name, an ARCADE ID signature, a wallet proof, a vault login
/// (security review AB-07). Signed for a site, it would let the site's node pass as the user's.
pub fn reserved_message(msg: &str) -> Option<&'static str> {
    let m = msg.trim_start().to_ascii_lowercase();
    [
        ("arcade operator", "the proof that an arcade is run by your @name"),
        ("arcade id signed message", "an ARCADE ID signature"),
        ("arcade id:", "an ARCADE ID signature"),
        ("arcade wallet proof", "a proof of your wallet"),
        ("arcade vault", "a vault login"),
        ("arcade signed message", "an Arcade signed message"),
    ]
    .iter()
    .find(|(p, _)| m.starts_with(p))
    .map(|(_, what)| *what)
}

/// Ask the user in the sidebar; true when they approve.
fn approve(st: &AppState, app: &AppHandle, label: &str, c: &Caller, kind: &str, details: Value) -> Result<(), String> {
    let (id, rx) = st.approvals.open(label, kind)?;
    let _ = app.emit_to(crate::frame_of(app, label).as_str(), "approval", json!({"id": id, "tab": label, "origin": c.origin, "site": c.shown, "kind": kind, "details": details}));
    let r = rx.recv_timeout(Duration::from_secs(300));
    st.approvals.close(id);
    crate::to_frames(app, "approval-done", json!({"id": id}));
    match r {
        Ok(true) => Ok(()),
        Ok(false) => Err("the user said no".into()),
        Err(_) => Err("no answer from the user".into()),
    }
}

/// The grant that lets a site play online as the user (kept among its chains, never one itself).
pub const ONLINE: &str = "online";

/// The game an on-chain page plays, from where the browser opened it (never what the page says): the registered name
/// it was opened through (`web3://site/doge/doge.craft` plays `doge.craft`; on another chain, `<chain>:<name>`); a page
/// opened by its inscription, itself; a local test page, the game it asks for (it's the user's own file). None: rooms
/// aren't for this page.
pub fn game_of(c: &Caller, asked: &str) -> Option<String> {
    let ok = |g: &str| !g.is_empty() && g.len() <= 64 && g.bytes().all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b));
    let rest = c.origin.strip_prefix("web3://")?;
    let (kind, rest) = rest.split_once('/')?;
    let g = match kind {
        "site" => {
            let (chain, name) = rest.split_once('/')?;
            let name = name.to_lowercase();
            if chain.is_empty() || chain == "doge" { name } else { format!("{chain}:{name}") }
        }
        "content" => format!("c:{}", rest.chars().take(62).collect::<String>()),
        "test" => {
            let a = asked.trim();
            if ok(a) { a.to_string() } else { format!("test:{}", rest.rsplit('/').next().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').take(56).collect::<String>()) }
        }
        _ => return None,
    };
    ok(&g).then_some(g)
}

fn rooms_call(st: &Arc<AppState>, app: &AppHandle, label: &str, c: &Caller, method: &str, p: &Value) -> Result<Value, String> {
    let rooms = crate::rooms::of(&st.mesh);
    let pid: String = p["pid"].as_str().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric()).take(32).collect();
    if pid.is_empty() {
        return Err("pid required".into());
    }
    let seat = p["seat"].as_str().unwrap_or("");
    match method {
        "rt_poll" => Ok(rooms.poll(label, &pid, p["wait"].as_u64().unwrap_or(0))),
        "rt_send" => rooms.say(label, &pid, seat, p["data"].as_str().unwrap_or("")),
        "rt_fast" => rooms.fast(label, &pid, seat, p).map(|_| json!({})),
        "rt_lanes" => rooms.lanes(label, &pid, seat),
        "rt_leave" => rooms.leave(label, &pid, seat),
        _ => {
            let Some(game) = game_of(c, p["game"].as_str().unwrap_or("")) else {
                return Ok(json!({"online": false, "why": "playing online is for on-chain pages"}));
            };
            let room: String = p["room"].as_str().unwrap_or("").chars().take(60).collect();
            if room.is_empty() {
                return Err("a room name is 1 to 60 characters".into());
            }
            let fast = p["fast"] == json!(true);
            // A guest with no wallet, a locked one, or in a private tab: nobody's name shown, nothing signed.
            let private = st.private_tabs.lock().unwrap().contains(label);
            let r = if private || !st.has_wallet() || st.wallet.locked() {
                rooms.join(label, &pid, &game, &room, fast, crate::rooms::Who::Guest)
            } else {
                if !st.grants.has(&c.origin, ONLINE) {
                    let tag = st.settings_tag();
                    if approve(st, app, label, c, "online", json!({"tag": tag, "game": game})).is_err() {
                        return Ok(json!({"online": false, "why": "you chose not to play online here"}));
                    }
                    st.grants.add(&c.origin, ONLINE);
                }
                // (As the key that holds the @name, so every arcade shows the player by it.)
                let on = st.identity_chain();
                let address = st.wallet.address(on)?;
                let sign = |words: &str| st.wallet.sign_message(on, words).map(|(_, s)| s);
                rooms.join(label, &pid, &game, &room, fast, crate::rooms::Who::Player { address, sign: &sign })
            };
            // join() never fails for the page: offline, with why.
            Ok(r.unwrap_or_else(|e| json!({"online": false, "why": e})))
        }
    }
}

fn chain_of(st: &AppState, c: &Caller, p: &Value) -> Result<&'static wallet::WChain, String> {
    let key = match p["chain"].as_str() {
        Some(k) => k.to_string(),
        None => st.grants.chains(&c.origin).into_iter().next().unwrap_or_else(|| "doge".into()),
    };
    wallet::chain(&key).ok_or_else(|| format!("{key} is not a chain the Arcade wallet has"))
}

/// A page logins may be kept for and filled in: a website (https) in an ordinary tab.
fn pw_page(st: &AppState, label: &str, c: &Caller) -> Result<(), String> {
    if c.ours || !crate::passwords::allowed(&c.origin) || st.private_tabs.lock().unwrap().contains(label) {
        return Err("not here".into());
    }
    Ok(())
}

/// An on-chain page (a site, an app, an inscription): its code is on the chain, whoever wrote it.
fn onchain(c: &Caller) -> bool {
    !c.ours && c.origin.starts_with("web3://")
}

/// Arcade V1's rule for page proposals (proposal.rs test_chains_only): a page merely opened may put a card up, so on
/// test chains only for now.
fn test_only(w: &wallet::WChain) -> Result<(), String> {
    if w.test {
        return Ok(());
    }
    Err(format!("a page can propose a mint or payment on test chains only for now, and {} holds real coins: nothing was built or sent. (A connected site can still ask with arcade.{}.sendTransaction, which you review in full.)", w.name, w.key))
}

fn balance_of(st: &AppState, w: &wallet::WChain) -> Result<Value, String> {
    let address = st.wallet.address(w.key)?;
    // (What is in a block, as the wallet's own panel shows it; `pending`: change still waiting, not counted in.)
    let (bal, waiting) = st.wallet.balance(&st.mesh, w.key, &address)?;
    Ok(json!({"chain": w.key, "address": address, "balance": bal, "amount": wallet::fmt_amount(bal), "pending": waiting, "unit": w.unit}))
}

fn amount_of(v: &Value) -> Result<u64, String> {
    match v {
        Value::String(s) => wallet::parse_amount(s),
        Value::Number(n) => wallet::parse_amount(&n.to_string()),
        _ => Err("amount required (in coins, as text: \"1.5\")".into()),
    }
}

fn granted(st: &AppState, c: &Caller, chain: &str) -> Result<(), String> {
    if st.grants.has(&c.origin, chain) {
        Ok(())
    } else {
        Err(format!("connect first (arcade.connect({{chain: \"{chain}\"}}))"))
    }
}

pub fn handle(app: &AppHandle, label: &str, req: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let origin_header = req.headers().get("origin").and_then(|v| v.to_str().ok()).map(String::from);
    let cors = origin_header.clone().unwrap_or_else(|| "*".into());
    if req.method() == "OPTIONS" {
        return out(204, &cors, &Value::Null);
    }
    // Only a page's own fetch: POST, saying where it comes from. A picture or link in a page (a GET, or no Origin)
    // never reaches the wallet (security review AB-12).
    #[cfg(not(feature = "phone"))]
    if req.method() != "POST" || origin_header.is_none() {
        return out(405, &cors, &json!({"error": "the wallet takes POST requests from a page only", "code": 4100}));
    }
    let st: Arc<AppState> = app.state::<Arc<AppState>>().inner().clone();
    let method = req.uri().path().trim_start_matches('/').to_string();
    // The "i" on an on-chain page: it only opens the browser's own panel about the page in front, whoever asks.
    if method == "_info" && label.starts_with("tab-") {
        let _ = app.emit_to(crate::frame_of(app, label).as_str(), "ui", json!({"do": "info", "tab": label}));
        return out(200, &cors, &json!({"result": {}}));
    }
    let p: Value = serde_json::from_slice(req.body()).unwrap_or_else(|_| json!({}));
    let c = match caller(app, label, origin_header.as_deref()) {
        Ok(c) => c,
        Err(e) => return out(403, &cors, &json!({"error": e, "code": 4100})),
    };
    // A page that isn't ours calls with its tab's key, which only its top frame has (AB-05). (Our own pages carry our
    // origin, which a sandboxed frame inside them can't.)
    #[cfg(not(feature = "phone"))]
    if !c.ours && !keyed(label, req.uri().query()) {
        return out(403, &cors, &json!({"error": "a frame can't use the wallet of the page around it", "code": 4100}));
    }
    // Split view: only the pane in focus may use the wallet (a game in the other pane keeps its rooms going).
    let r = if crate::pane_asleep(app, label) && !PANE_ASLEEP_OK.contains(&method.as_str()) {
        Err(PANE_ASLEEP.to_string())
    } else {
        run(&st, app, label, &c, &method, &p)
    };
    match r {
        Ok(v) => out(200, &cors, &json!({"result": v})),
        Err(e) => {
            let code = if e == "the user said no" { 4001 } else if e == crate::web3::NEED_NAME { 4100 } else { 4000 };
            // A reason the game knows (hdplay.rs: SOLD_OUT, ALREADY_MINTED, NO_FUNDS; USER_REJECTED for a no), beside the code.
            let reason = if code == 4001 { Some("USER_REJECTED") } else { crate::hdplay::reason(&e) };
            let e = match reason {
                Some(r) => e.split_once(&format!("{r}: ")).map(|(_, rest)| rest.to_string()).unwrap_or(e),
                None => e,
            };
            out(200, &cors, &json!({"error": e, "code": code, "reason": reason}))
        }
    }
}

/// What a split view's pane out of focus is told when it asks the wallet anything.
pub const PANE_ASLEEP: &str = "click this page first: in split view only the page in focus can use the wallet";
/// What it may still do: its keys to the browser, and the rooms it is in already (no wallet in those).
const PANE_ASLEEP_OK: &[&str] = &["_key", "rt_poll", "rt_send", "rt_fast", "rt_lanes", "rt_leave"];

/// The keys a page passes on to the browser (provider.js), and "pointer" (a click on the page).
const SHORTCUTS: &[&str] = &[
    "pointer", "f6", "f10", "f11", "f12", "ctrl+t", "ctrl+w", "ctrl+l", "ctrl+d", "ctrl+s", "ctrl+o", "ctrl+f", "ctrl+h", "ctrl+j", "ctrl+p",
    "ctrl+tab", "ctrl+shift+tab", "ctrl+shift+t", "ctrl+shift+n", "ctrl+shift+b",
];

/// Whether tab `label` may pass on another key now: 5 a second at most.
fn key_pace(label: &str) -> bool {
    static SEEN: std::sync::LazyLock<Mutex<HashMap<String, Vec<std::time::Instant>>>> = std::sync::LazyLock::new(Default::default);
    let now = std::time::Instant::now();
    let mut m = SEEN.lock().unwrap();
    m.retain(|_, v| v.last().is_some_and(|t| now.duration_since(*t).as_secs() < 5));
    let v = m.entry(label.to_string()).or_default();
    v.retain(|t| now.duration_since(*t).as_millis() < 1000);
    if v.len() >= 5 {
        return false;
    }
    v.push(now);
    true
}

fn run(st: &Arc<AppState>, app: &AppHandle, label: &str, c: &Caller, method: &str, p: &Value) -> Result<Value, String> {
    match method {
        "_key" => {
            // Only the browser's own shortcuts, and no faster than a person presses keys (security review AB-13: a page
            // can't close tabs or open the developer tools by itself; provider.js passes on real key presses only).
            let k = p["key"].as_str().unwrap_or("");
            if !SHORTCUTS.contains(&k) {
                return Err("not a shortcut of the browser".into());
            }
            if !key_pace(label) {
                return Err("too many keys at once".into());
            }
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "key", json!({"key": k, "tab": label}));
            Ok(json!({}))
        }
        "_open" => {
            // Our explorer pages open apps and pages in a new tab; nothing else may.
            if !c.ours {
                return Err("not allowed".into());
            }
            let url = p["url"].as_str().unwrap_or("");
            if !url.starts_with('/') {
                return Err("a web3 path only".into());
            }
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "open-tab", json!({"url": format!("{}{url}", crate::web3::ORIGIN)}));
            Ok(json!({}))
        }
        // The welcome tab's buttons (our pages only): the browser's state, or an action on the browser frame.
        "_ui" => {
            if !c.ours {
                return Err("not allowed".into());
            }
            let what: String = p["do"].as_str().unwrap_or("").chars().take(24).collect();
            if what == "state" {
                let settings = crate::read_store(&st.dir, "settings");
                // (The arcade by name and version only, never its address.)
                let mut mesh = serde_json::to_value(st.mesh.status()).unwrap_or_default();
                if let Some(o) = mesh.as_object_mut() {
                    o.remove("addr");
                    o.remove("error");
                }
                return Ok(json!({
                    "wallet": {"exists": st.has_wallet(), "locked": st.wallet.locked(), "tag": st.settings_tag(), "claimed": settings["tag_txid"].is_string()},
                    "registered": st.registered(),
                    "profiled": settings["profiled"] == json!(true),
                    "mesh": mesh,
                    "welcome": settings["welcome"] != json!(false),
                }));
            }
            const ACTIONS: &[&str] = &["wallet", "profile", "people", "messages", "settings", "history", "downloads", "sites", "favbar", "private", "newtab", "find", "theme", "inscribe", "homechain", "web2", "web3", "welcome-on", "welcome-off"];
            if !ACTIONS.contains(&what.as_str()) {
                return Err("unknown action".into());
            }
            let url: String = p["url"].as_str().unwrap_or("").chars().take(2048).collect();
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "ui", json!({"do": what, "url": url}));
            Ok(json!({}))
        }
        // Where Arcade V1 is downloaded from (getarcade.rs), for the welcome tab.
        "_arcade_get" => {
            if !c.ours {
                return Err("not allowed".into());
            }
            crate::getarcade::downloads()
        }
        // Inscribing from this wallet (inscribe.rs), for our Inscribe page only.
        "_ins_info" | "_ins_have" | "_ins_who" | "_ins_quote" | "_ins_go" | "_ins_jobs" | "_ins_stop" | "_ins_retry" | "_ins_forget" | "_ins_post" | "_ins_act" | "_ins_dune_name" | "_ins_dune_quote" | "_ins_dune_go" => {
            if !c.ours {
                return Err("not allowed".into());
            }
            inscribing(st, app, label, c, method, p)
        }
        // A login form was sent: offer to keep it (passwords.rs). The page hears nothing back worth having.
        "_pw_offer" => {
            pw_page(st, label, c)?;
            if !crate::vault::exists(&st.dir) || crate::read_store(&st.dir, "settings")["pw_off"] == json!(true) || crate::passwords::never(&st.dir, &c.origin) {
                return Ok(json!({}));
            }
            let user: String = p["user"].as_str().unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(500).collect();
            let pass = p["pass"].as_str().unwrap_or("");
            if pass.is_empty() || pass.len() > 1000 {
                return Ok(json!({}));
            }
            let kept = |st: &AppState| -> Result<Option<&'static str>, String> {
                let key = st.wallet.file_key()?;
                Ok(crate::passwords::would_be(&crate::passwords::load(&st.dir, &key)?, &c.origin, &user, pass))
            };
            let kind = if st.wallet.locked() { "new" } else {
                match kept(st)? {
                    None => return Ok(json!({})),
                    Some(k) => k,
                }
            };
            if approve(st, app, label, c, "pwsave", json!({"user": user, "update": kind == "update", "origin": c.origin})).is_err() {
                return Ok(json!({}));
            }
            // (The sheet unlocked the wallet if it had to.)
            if kept(st)?.is_some() {
                crate::passwords::put(&st.dir, &*st.wallet.file_key()?, &c.origin, &user, pass, wallet::now())?;
                let _ = app.emit_to(crate::frame_of(app, label).as_str(), "pw-saved", json!({"site": c.shown}));
            }
            Ok(json!({}))
        }
        // The site's login page: its own logins, to fill its own form. Locked: asked once per tab and site to unlock.
        // Whether there is a saved login for this site, and its user name when the wallet is open: the page shows its
        // small "Log in with saved details" box, and only a click on it fills the form in (_pw_fill). Nothing is filled
        // in by itself (security review AB-14).
        "_pw_users" => {
            pw_page(st, label, c)?;
            if crate::read_store(&st.dir, "settings")["pw_off"] == json!(true) || !crate::passwords::has(&st.dir, &c.origin) {
                return Ok(json!({"users": []}));
            }
            if st.wallet.locked() {
                return Ok(json!({"users": [""], "locked": true}));
            }
            let list = crate::passwords::load(&st.dir, &*st.wallet.file_key()?)?;
            Ok(json!({"users": crate::passwords::users_for(&list, &c.origin)}))
        }
        "_pw_fill" => {
            pw_page(st, label, c)?;
            if !crate::passwords::has(&st.dir, &c.origin) {
                return Ok(json!({"logins": []}));
            }
            if st.wallet.locked() {
                if !st.pw_asked.lock().unwrap().insert((label.to_string(), c.origin.clone())) {
                    return Ok(json!({"logins": [], "locked": true}));
                }
                if approve(st, app, label, c, "unlock", json!({"why": format!("to fill in your saved login for {}", c.shown), "login": true})).is_err() || st.wallet.locked() {
                    return Ok(json!({"logins": [], "locked": true}));
                }
            }
            let list = crate::passwords::load(&st.dir, &*st.wallet.file_key()?)?;
            Ok(json!({"logins": crate::passwords::for_site(&list, &c.origin)}))
        }
        "_save" => {
            let html = p["html"].as_str().unwrap_or("");
            let nonce = p["nonce"].as_str().unwrap_or("");
            let path = st.saves.take(label, nonce).ok_or("not asked to save")?;
            std::fs::write(&path, html.as_bytes()).map_err(|e| e.to_string())?;
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "saved", json!({"path": path.to_string_lossy()}));
            Ok(json!({}))
        }
        "chains" => Ok(json!({"connected": st.grants.chains(&c.origin), "all": wallet::CHAINS.iter().map(|w| json!({"chain": w.key, "name": w.name, "unit": w.unit, "test": w.test})).collect::<Vec<_>>()})),
        "connect" => {
            let w = chain_of(st, c, p)?;
            if !(st.grants.has(&c.origin, w.key) && !st.wallet.locked()) {
                approve(st, app, label, c, "connect", json!({"chain": w.key, "name": w.name, "unit": w.unit, "onchain": onchain(c), "tag": st.settings_tag()}))?;
                st.grants.add(&c.origin, w.key);
            }
            let address = st.wallet.address(w.key)?;
            Ok(json!({"chain": w.key, "address": address, "tag": st.settings_tag()}))
        }
        "address" => {
            let w = chain_of(st, c, p)?;
            // arcade.<chain>.getAddress(): restoring a session on page load, so never a sheet: the address or null.
            if p["quiet"] == json!(true) {
                return Ok(if st.grants.has(&c.origin, w.key) && !st.wallet.locked() { st.wallet.address(w.key).map(Value::from).unwrap_or(Value::Null) } else { Value::Null });
            }
            granted(st, c, w.key)?;
            Ok(json!({"chain": w.key, "address": st.wallet.address(w.key)?}))
        }
        "balance" => {
            let w = chain_of(st, c, p)?;
            granted(st, c, w.key)?;
            balance_of(st, w)
        }
        // Several chains at once: those named, or every chain the site is connected to. One that isn't says why.
        "balances" => {
            let list: Vec<String> = match p["chains"].as_array() {
                Some(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).take(30).collect(),
                None => st.grants.chains(&c.origin),
            };
            let mut out = serde_json::Map::new();
            for k in list {
                let r = wallet::chain(&k).ok_or_else(|| format!("{k} is not a chain the Arcade wallet has")).and_then(|w| granted(st, c, w.key).and_then(|_| balance_of(st, w)));
                out.insert(k, r.unwrap_or_else(|e| json!({"error": e})));
            }
            Ok(Value::Object(out))
        }
        // Games on chain (games.rs): reads only, no sheet. The wallet's Dogemaps (a connected site), saves on chain and
        // three explorer reads (any page).
        "getMaps" => {
            let w = chain_of(st, c, p)?;
            granted(st, c, w.key)?;
            let address = st.wallet.address(w.key)?;
            crate::games::get_maps(&st.mesh, w.key, &address, p)
        }
        "findSaves" => {
            let w = chain_of(st, c, p)?;
            crate::games::find_saves(&st.mesh, w.key, p)
        }
        "read" => {
            let w = chain_of(st, c, p)?;
            crate::games::read(&st.mesh, w.key, p["cmd"].as_str().unwrap_or(""), &p["args"])
        }
        // HDPlay games' items (hdplay.rs): for a browser user with a registered @name only. Reads: no sheet.
        m if crate::hdplay::READS.contains(&m) => {
            if !st.registered() {
                return Err(crate::web3::NEED_NAME.into());
            }
            let w = chain_of(st, c, p)?;
            let own = st.wallet.address(w.key).ok().filter(|_| st.grants.has(&c.origin, w.key));
            crate::hdplay::read(&st.mesh, w.key, m, p, own)
        }
        "signListing" | "buyListing" | "mintItem" | "sendInscription" | "payItemFee" => item_act(st, app, label, c, method, p),
        // Coins of the wallet's own Dogecoin address (a connected site): the ones that may be split, biggest first.
        "getCoins" => {
            let w = chain_of(st, c, p)?;
            granted(st, c, w.key)?;
            let (coins, checked) = st.wallet.split_coins(&st.mesh, w.key)?;
            let list: Vec<Value> = coins.iter().map(|u| json!({"coin": format!("{}:{}", u.outpoint.txid.to_hex(), u.outpoint.vout), "value": u.value, "amount": wallet::fmt_amount(u.value)})).collect();
            Ok(json!({"address": st.wallet.address(w.key)?, "coins": list, "checked": checked, "most": wallet::SPLIT_MOST, "least": wallet::split_least(w.key),
                      "inputs_most": wallet::SPLIT_INPUTS_MOST}))
        }
        // Splits one of them, or several joined (`coins`), into n (2 to 25), back to the same address: on a sheet first,
        // every time.
        "splitCoin" => {
            let w = chain_of(st, c, p)?;
            granted(st, c, w.key)?;
            let names: Vec<String> = match (&p["coins"], &p["coin"]) {
                (Value::Array(a), _) => a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect(),
                (_, Value::String(one)) => vec![one.clone()],
                _ => return Err("coin: \"txid:vout\", or coins: [\"txid:vout\", …], from getCoins".into()),
            };
            let ops = wallet::parse_coins(&names)?;
            let n = p["n"].as_u64().ok_or(format!("n: how many coins, 2 to {}", wallet::SPLIT_MOST))?;
            if st.wallet.locked() {
                approve(st, app, label, c, "unlock", json!({"chain": w.key, "why": "to prepare the split"}))?;
            }
            let shown = st.wallet.split(&st.mesh, w.key, &ops, n, false)?;
            let mut d = shown.clone();
            d["chain"] = json!(w.key);
            d["name"] = json!(w.name);
            d["onchain"] = json!(onchain(c));
            approve(st, app, label, c, "split", d)?;
            let r = st.wallet.split(&st.mesh, w.key, &ops, n, true)?;
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "sent", json!({"chain": w.key, "txid": r["txid"], "site": c.shown}));
            Ok(json!({"txid": r["txid"], "n": r["n"], "each": r["each"], "fee": r["fee"], "inputs": r["inputs"]}))
        }
        // What the address holds besides coins: inscriptions, names, tokens, dunes (as the arcade's address page has them).
        "holdings" => {
            let w = chain_of(st, c, p)?;
            granted(st, c, w.key)?;
            let address = st.wallet.address(w.key)?;
            let limit = p["limit"].as_u64().unwrap_or(100).clamp(1, 500);
            let v = st.mesh.x(w.key, "explorer.address", json!({"address": address, "split": true, "ins_limit": limit, "history_limit": 1}))?;
            let ins = |k: &str| -> Vec<Value> {
                v[k].as_array().into_iter().flatten().map(|i| json!({"id": i["id"], "number": i["n"], "type": i["ct"], "size": i["size"], "height": i["h"], "location": i["at"]})).collect()
            };
            Ok(json!({
                "chain": w.key, "address": address, "unit": w.unit, "balance": v["balance"], "amount": v["balance"].as_u64().map(wallet::fmt_amount),
                "inscriptions": ins("inscriptions"), "inscription_count": v["inscription_count"], "other_inscriptions": ins("other_inscriptions"),
                "names": v["names"], "tokens": v["tokens"], "dunes": v["dunes"],
            }))
        }
        // A PSBT (or several, on one yes) the site built: this wallet's coins in it signed, nothing sent (psbtsign.rs).
        "signPsbt" | "signPsbts" => {
            let w = chain_of(st, c, p)?;
            granted(st, c, w.key)?;
            let params = wallet::tx_params(w).ok_or("not a chain the browser signs on")?;
            let list: Vec<Value> = if method == "signPsbts" { p["psbts"].as_array().cloned().ok_or("psbts required: [{psbtHex, signInputs, sighashTypes}]")? } else { vec![p.clone()] };
            if list.is_empty() || list.len() > crate::psbtsign::MOST_PSBTS {
                return Err(format!("sign 1 to {} PSBTs at a time", crate::psbtsign::MOST_PSBTS));
            }
            if st.wallet.locked() {
                approve(st, app, label, c, "unlock", json!({"chain": w.key, "why": "to read what it asks you to sign"}))?;
            }
            let address = st.wallet.address(w.key)?;
            let mine = arcade_ledger::address::p2pkh_script_for_address(params, &address).ok_or("this wallet's address can't be read")?;
            let known = crate::psbtsign::known(&st.wallet, &st.mesh, w, &address)?;
            let many = list.len() > 1;
            let (mut items, mut reviews) = (Vec::new(), Vec::new());
            for (n, r) in list.iter().enumerate() {
                let at = |e: String| if many { format!("PSBT {}: {e}", n + 1) } else { e };
                let ps = crate::psbtsign::Psbt::parse(&crate::psbtsign::text_of(r).map_err(at)?, params).map_err(at)?;
                let signs = crate::psbtsign::which(&ps, r, &mine).map_err(at)?;
                reviews.push(crate::psbtsign::review(&ps, &signs, w, &mine, &known, r["label"].as_str().or(p["label"].as_str())).map_err(at)?);
                let fin = r["autoFinalized"].as_bool().or(r["finalize"].as_bool()).or(p["autoFinalized"].as_bool()).unwrap_or(true);
                items.push((ps, signs, fin));
            }
            approve(st, app, label, c, "psbt", json!({"chain": w.key, "name": w.name, "unit": w.unit, "test": w.test, "address": address, "onchain": onchain(c), "psbts": reviews}))?;
            let key = st.wallet.key(w)?;
            let mut out = Vec::new();
            for (mut ps, signs, fin) in items {
                out.push(crate::psbtsign::sign(&mut ps, &signs, &key, fin)?);
            }
            Ok(if many || method == "signPsbts" { json!({"signedPsbts": out}) } else { out.remove(0) })
        }
        // Small payments without a sheet, up to what the user allows: web2 sites only, and never PSBTs or signatures.
        "autoApprove" => {
            let w = chain_of(st, c, p)?;
            granted(st, c, w.key)?;
            if onchain(c) || c.ours {
                return Err("only websites can be given auto-approve, not on-chain pages".into());
            }
            // (Off until the user turns it on.)
            if crate::read_store(&st.dir, "settings")["autopay_off"] != json!(false) {
                return Err("auto-approve is turned off in this browser (Settings): every payment is asked".into());
            }
            let each = amount_of(if p["each"].is_null() { &p["limit"] } else { &p["each"] })?;
            let day = if p["day"].is_null() { each.saturating_mul(10) } else { amount_of(&p["day"])? };
            if each == 0 || day < each {
                return Err("each must be more than 0, and day at least each".into());
            }
            approve(st, app, label, c, "autopay", json!({"chain": w.key, "name": w.name, "unit": w.unit, "each": wallet::fmt_amount(each), "day": wallet::fmt_amount(day)}))?;
            st.autopay.set(&c.origin, w.key, each, day);
            Ok(st.autopay.state(&c.origin, w.key))
        }
        "autoApproveState" => {
            let w = chain_of(st, c, p)?;
            Ok(st.autopay.state(&c.origin, w.key))
        }
        "signMessage" => {
            let w = chain_of(st, c, p)?;
            granted(st, c, w.key)?;
            let msg = p["message"].as_str().ok_or("message required")?;
            if msg.len() > 8192 {
                return Err("the message is too long (8 KB at most)".into());
            }
            if let Some(what) = reserved_message(msg) {
                return Err(format!("a site can't ask for that: {what} is signed by the browser itself, never for a site"));
            }
            approve(st, app, label, c, "sign", json!({"chain": w.key, "name": w.name, "message": msg, "onchain": onchain(c)}))?;
            let (address, signature) = st.wallet.sign_message(w.key, msg)?;
            Ok(json!({"chain": w.key, "address": address, "signature": signature}))
        }
        // send: signed here and sent to the mesh. signTransaction: signed here and handed back, for the site to send
        // (arcade.broadcast, or its own server). Either way the user sees and approves the same payment first.
        "send" | "signTransaction" => {
            let sign_only = method == "signTransaction";
            let w = chain_of(st, c, p)?;
            // An on-chain page's pay proposal (Arcade V1's {arcade: "propose", kind: "pay"}): reviewed in full like any
            // payment, without connecting first, on test chains only.
            let proposal = p["propose"] == json!(true) && !sign_only;
            if proposal {
                test_only(w)?;
            } else {
                granted(st, c, w.key)?;
            }
            let mut outs: Vec<(String, u64)> = Vec::new();
            if let Some(list) = p["outputs"].as_array() {
                for o in list {
                    if let Some(d) = o["data"].as_str() {
                        outs.push((format!("data:{d}"), 0));
                    } else {
                        let to = o["to"].as_str().or(o["address"].as_str()).ok_or("each output needs to (an address) or data")?;
                        outs.push((to.to_string(), amount_of(&o["amount"])?));
                    }
                }
            } else {
                let to = p["to"].as_str().ok_or("to required (an address)")?;
                outs.push((to.to_string(), amount_of(&p["amount"])?));
            }
            // (Locked: the user is asked anyway, so the whole payment sheet comes up, never auto-approve.)
            let was_locked = st.wallet.locked();
            if was_locked {
                // Unlock first: the plan needs the key (the sheet asks for the password).
                approve(st, app, label, c, "unlock", json!({"chain": w.key, "why": "to prepare a payment"}))?;
            }
            let plan = st.wallet.plan(&st.mesh, w.key, &outs)?;
            // Within what the user let this site pay by itself (web2 only, coins only, never data or a signature handed back).
            let auto = !sign_only && !proposal && !was_locked && !onchain(c) && !c.ours && !outs.iter().any(|(t, _)| t.starts_with("data:"))
                && crate::read_store(&st.dir, "settings")["autopay_off"] == json!(false)
                && st.autopay.take(&c.origin, w.key, plan.sent + plan.fee);
            let shown: Vec<Value> = outs
                .iter()
                .map(|(to, v)| match to.strip_prefix("data:") {
                    Some(d) => json!({"data": d, "text": String::from_utf8_lossy(&hex::decode(d).unwrap_or_default())}),
                    None => json!({"to": to, "amount": wallet::fmt_amount(*v)}),
                })
                .collect();
            if !auto {
            approve(st, app, label, c, "send", json!({"chain": w.key, "name": w.name, "unit": w.unit, "onchain": onchain(c), "label": p["label"].as_str().map(|l| l.chars().filter(|c| !c.is_control()).take(80).collect::<String>()), "outputs": shown, "fee": wallet::fmt_amount(plan.fee), "total": wallet::fmt_amount(plan.sent + plan.fee), "sign_only": sign_only, "checked": plan.checked}))?;
            }
            if sign_only {
                return Ok(json!({"chain": w.key, "hex": plan.hex, "txid": plan.txid, "fee": wallet::fmt_amount(plan.fee)}));
            }
            let txid = match st.wallet.send(&st.mesh, w.key, &plan, Vec::new()) {
                Ok(t) => t,
                Err(e) => {
                    if auto {
                        st.autopay.give_back(&c.origin, w.key, plan.sent + plan.fee);
                    }
                    return Err(e);
                }
            };
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "sent", json!({"chain": w.key, "txid": txid, "site": c.shown, "auto": auto, "amount": wallet::fmt_amount(plan.sent + plan.fee), "unit": w.unit}));
            Ok(json!({"txid": txid, "fee": wallet::fmt_amount(plan.fee)}))
        }
        // A transaction already signed (by signTransaction, say) sent on its chain through the mesh: an arcade that keeps
        // that chain takes it. Nothing is signed, so nothing is asked; a connected site only.
        "broadcast" => {
            let w = chain_of(st, c, p)?;
            granted(st, c, w.key)?;
            let h = p["hex"].as_str().ok_or("hex required (the signed transaction)")?.trim().to_ascii_lowercase();
            let raw = hex::decode(&h).map_err(|_| "hex: not a transaction in hex".to_string())?;
            if raw.len() < 60 || raw.len() > 100_000 {
                return Err("hex: not a transaction of a size the wallet sends".into());
            }
            let r = st.mesh.ask(json!({"do": "send", "chain": w.key, "hex": h}), Vec::new())?.json()?;
            let txid = r["txid"].as_str().ok_or_else(|| r["error"].as_str().unwrap_or("the arcade didn't take it").to_string())?.to_string();
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "sent", json!({"chain": w.key, "txid": txid, "site": c.shown}));
            Ok(json!({"chain": w.key, "txid": txid}))
        }
        "disconnect" => {
            st.grants.remove(&c.origin);
            st.autopay.off(&c.origin, None);
            Ok(json!({}))
        }
        "mint" => mint(st, app, label, c, p),
        "inscribe" => save(st, app, label, c, p),
        "ask" => ask_v1(st, app, label, c, p),
        // Rooms for on-chain games (rooms.rs): which game it is the browser says, never the page.
        "rt_join" | "rt_send" | "rt_fast" | "rt_lanes" | "rt_leave" | "rt_poll" => rooms_call(st, app, label, c, method, p),
        _ => Err(format!("{method} is not a wallet route")),
    }
}

/// HDPlay item actions (hdplay.rs), each shown on a sheet first: signListing (the seller's offer, handed back, not
/// sent), buyListing (completes a listing in the one-coin layout), mintItem (completes a game's mint offer the same
/// way, with no market fee), sendInscription (Delist, gifts: the coin whole to `to`, this wallet's own address when
/// left out) and payItemFee (the item to this wallet's own address with its owed market fee to the fee's pay_to, in
/// one transaction). The game is the call's `tag` (required). A browser user with a registered @name,
/// on a connected Dogecoin.
fn item_act(st: &Arc<AppState>, app: &AppHandle, label: &str, c: &Caller, method: &str, p: &Value) -> Result<Value, String> {
    if !st.registered() {
        return Err(crate::web3::NEED_NAME.into());
    }
    let w = chain_of(st, c, p)?;
    granted(st, c, w.key)?;
    crate::hdplay::chain_ok(w.key)?;
    if st.wallet.locked() {
        approve(st, app, label, c, "unlock", json!({"chain": w.key, "why": "to prepare this"}))?;
    }
    let mut id = ["item", "inscription", "id"].iter().find_map(|k| p[*k].as_str()).map(str::trim).unwrap_or("").to_string();
    let tag = crate::hdplay::tag_of(p)?;
    // A Dogemap sold with its world: `map` instead of `item` (its claim inscription is what moves).
    let map = p["map"].as_str().map(str::trim).filter(|m| !m.is_empty() && id.is_empty());
    if let (Some(m), "sendInscription") = (map, method) {
        id = crate::hdplay::target(&st.mesh, w.key, &tag, Some(m), "")?.0;
    }
    let base = json!({"chain": w.key, "name": w.name, "unit": w.unit, "onchain": onchain(c), "act": method});
    let with = |mut d: Value, more: Value| {
        if let (Some(a), Some(b)) = (d.as_object_mut(), more.as_object()) {
            for (k, v) in b {
                a.insert(k.clone(), v.clone());
            }
        }
        d
    };
    match method {
        "signListing" => {
            let price = p["price"].as_u64().ok_or("price: koinu (100,000,000 = 1 DOGE)")?;
            let (psbt, shown) = crate::hdplay::offer(&st.wallet, &st.mesh, w.key, &tag, &id, map, price, p["fee"].as_u64())?;
            let save = shown["save"].clone();
            approve(st, app, label, c, "item", with(base, shown))?;
            // A map: the save its listing names (the world the buyer is shown).
            Ok(if map.is_some() { json!({"psbt": psbt, "save": save}) } else { json!({"psbt": psbt}) })
        }
        "mintItem" => {
            let (b, shown) = crate::hdplay::mint(&st.wallet, &st.mesh, w.key, &tag, &id, p["psbt"].as_str())?;
            approve(st, app, label, c, "item", with(base, shown))?;
            let r = crate::hdplay::send_buy(&st.wallet, &st.mesh, b)?;
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "sent", json!({"chain": w.key, "txid": r["txid"], "site": c.shown}));
            Ok(json!({"txid": r["txid"], "txids": r["txids"], "item": id}))
        }
        "buyListing" => {
            let (b, shown) = crate::hdplay::buy(&st.wallet, &st.mesh, w.key, &tag, &id, map, p["listing"].as_str())?;
            approve(st, app, label, c, "item", with(base, shown))?;
            let r = crate::hdplay::send_buy(&st.wallet, &st.mesh, b)?;
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "sent", json!({"chain": w.key, "txid": r["txid"], "site": c.shown}));
            Ok(r)
        }
        "sendInscription" | "payItemFee" => {
            let own = st.wallet.address(w.key)?;
            let (q, more) = if method == "payItemFee" {
                let (_, info) = crate::hdplay::target(&st.mesh, w.key, &tag, map, &id)?;
                let owed = info["feeOwed"].as_u64().filter(|o| *o > 0).ok_or("that owes no market fee")?;
                let creator = info["feeTo"].as_str().map(String::from).ok_or("the arcades don't say where that fee goes")?;
                (crate::hdplay::give_request(w.key, &id, &own, Some((&creator, owed))),
                 json!({"pay": wallet::fmt_amount(owed), "pay_to": creator, "sold_for": info["soldFor"].as_u64().map(wallet::fmt_amount)}))
            } else {
                let to = p["to"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&own).to_string();
                (crate::hdplay::give_request(w.key, &id, &to, None), json!({"to_own": to == own}))
            };
            let (ready, shown) = crate::give::build(&st.wallet, &st.mesh, &q)?;
            let txid = shown["txid"].as_str().unwrap_or("").to_string();
            approve(st, app, label, c, "item", with(with(base, shown), more))?;
            let r = crate::give::send(&st.wallet, &st.mesh, Some(ready), &txid)?;
            let _ = app.emit_to(crate::frame_of(app, label).as_str(), "sent", json!({"chain": w.key, "txid": r["txid"], "site": c.shown}));
            Ok(r)
        }
        _ => Err(format!("unknown call {method}")),
    }
}

/// An on-chain page's mint proposal (Arcade V1's {arcade: "propose", kind: "mint"}): one item of a launch on a coin
/// test chain, inscribed to this wallet through the browser's own inscriber, after the inscribe sheet. The terms are
/// read from the mesh (explorer.launch); a launch with a price isn't minted from the browser yet (its last reveal must
/// pay the price, and the browser's inscriber doesn't write that), as Arcade V1 doesn't on its Taproot chains.
fn mint(st: &Arc<AppState>, app: &AppHandle, label: &str, c: &Caller, p: &Value) -> Result<Value, String> {
    let w = wallet::chain(p["chain"].as_str().unwrap_or("")).ok_or("chain required")?;
    test_only(w)?;
    let lid = p["launch"].as_str().unwrap_or("").trim().to_lowercase();
    if !(lid.len() >= 66 && lid[..64].bytes().all(|b| b.is_ascii_hexdigit()) && lid.as_bytes()[64] == b'i' && lid[65..].bytes().all(|b| b.is_ascii_digit())) {
        return Err("launch: an inscription id".into());
    }
    if !st.registered() {
        return Err(crate::web3::NEED_NAME.into());
    }
    if !st.has_wallet() {
        return Err("make a wallet first: open Wallet at the top right".into());
    }
    if st.wallet.locked() {
        approve(st, app, label, c, "unlock", json!({"chain": w.key, "why": "to prepare the mint"}))?;
    }
    let own = st.wallet.address(w.key)?;
    let t = st.mesh.x(w.key, "explorer.launch", json!({"launch": lid, "for": own})).map_err(|e| format!("no arcade answered for the launch {lid}: {e}"))?;
    let (minted, supply) = (t["minted"].as_u64().unwrap_or(0), t["supply"].as_u64().unwrap_or(0));
    let next = t["tip"].as_u64().map(|h| h + 1).unwrap_or(0);
    if supply > 0 && minted >= supply {
        return Err(format!("sold out: all {supply} are minted"));
    }
    if let Some(s) = t["start"].as_u64().filter(|s| next > 0 && next < *s) {
        return Err(format!("minting opens at block {s}; a mint now wouldn't count"));
    }
    if let Some(e) = t["end"].as_u64().filter(|e| next > *e) {
        return Err(format!("minting closed at block {e}"));
    }
    if let (Some(per), Some(m)) = (t["per"].as_u64(), t["mints_by"].as_u64()) {
        if m >= per {
            return Err(format!("at most {per} per address, and this wallet has {m}: another wouldn't count"));
        }
    }
    let price = t["price"].as_u64().unwrap_or(0);
    let pay = t["pay"].as_str().unwrap_or("").to_string();
    // What the mint pays and to whom is never only the answering arcade's word: the launch inscription's own terms
    // (as Arcade V1's arcnamesvc same_terms), read over the mesh.
    let body: Value = match st.mesh.ask(json!({"do": "content", "id": lid}), Vec::new()) {
        Ok(crate::mesh::Reply::Bytes { bytes, .. }) => serde_json::from_slice(&bytes).map_err(|_| "the launch inscription can't be read".to_string())?,
        _ => return Err("the launch inscription couldn't be read over the mesh: its terms can't be checked, so nothing was sent".into()),
    };
    if body["p"] != "launch" || body["price"].as_u64().unwrap_or(0) != price || (price > 0 && body["pay"].as_str() != Some(pay.as_str())) {
        return Err("the arcade that answered gives other terms than the launch inscription says: not minting".into());
    }
    if price > 0 {
        let params = wallet::tx_params(w).ok_or("not a chain the browser sends on")?;
        if arcade_ledger::address::script_for_address(params, &pay).is_none() {
            return Err(format!("the launch's payee {pay} isn't a {} address", w.name));
        }
    }
    // "r" tells this mint from the wallet's earlier ones (the same bytes to the same address would be the same job).
    let r = hex::encode(&<sha2::Sha256 as sha2::Digest>::digest(format!("{lid}\n{}", wallet::now()).as_bytes())[..4]);
    let body = json!({"p": "mint", "l": lid, "r": r}).to_string().into_bytes();
    let items = vec![inscribe::Want { name: "mint".into(), ctype: "application/json".into(), body, kind: "file".into(), pay: (price > 0).then(|| (pay.clone(), price)), ..Default::default() }];
    let mut plan = inscribe::plan(&st.wallet, &st.mesh, w, None, &items)?;
    let what: String = p["label"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect();
    plan.job.label = if what.is_empty() { "A mint".into() } else { what.clone() };
    let j = &plan.job;
    let facts: Vec<Value> = [
        Some(json!(["Asked by", c.shown])),
        (!what.is_empty()).then(|| json!(["The page calls it (not checked)", what])),
        Some(json!(["Launch", lid])),
        (supply > 0).then(|| json!(["Left", format!("{} of {supply}", supply.saturating_sub(minted))])),
        Some(if price > 0 { json!(["Price, to the launch's payee", format!("{} {}", wallet::fmt_amount(price), w.unit)]) } else { json!(["Price", "free: only the network fee"]) }),
        (price > 0).then(|| json!(["The payee", pay.clone()])),
        t["per"].as_u64().map(|per| json!(["Per wallet", format!("at most {per}{}", t["mints_by"].as_u64().map(|m| format!(" (this wallet has {m})")).unwrap_or_default())])),
    ]
    .into_iter()
    .flatten()
    .collect();
    approve(st, app, label, c, "inscribe", json!({
        "chain": w.key, "name": w.name, "unit": w.unit, "test": w.test, "title": j.label, "act": "Mint", "onchain": onchain(c), "facts": facts,
        "items": j.items.iter().map(|i| json!({"name": i.name, "type": i.ctype, "bytes": i.bytes, "text": i.text})).collect::<Vec<_>>(),
        "to": j.to, "own": true, "postage": wallet::fmt_amount(j.postage), "fee": wallet::fmt_amount(j.fee), "total": wallet::fmt_amount(plan.total), "transactions": j.txids.len(), "checked": plan.checked,
    }))?;
    let job = st.jobs.start(&st.wallet, plan, false)?;
    Ok(json!({"txid": job.txids.first(), "id": job.txids.last().map(|t| format!("{t}i0"))}))
}

/// The most a page may save in one `inscribe` (a few transactions on a Doginals chain).
pub(crate) const SAVE_MOST: usize = 100 * 1024;
/// The most an HDPlay save may be (docs/HDPLAY.md: each game sets its own most, up to this; the arcades' index
/// ignores a save over its game's).
pub(crate) const HDPLAY_SAVE_MOST: usize = 512 * 1024;
/// The most the network fee (and the inscription's own coin) of one save may come to, for each 100 KB of it, in a
/// coin's smallest units.
const SAVE_FEE_MOST: u64 = 5 * 100_000_000;
/// How long after one save's sheet closes before a page may ask for the next.
const SAVE_QUIET: Duration = Duration::from_secs(5);
/// Protocols other programs read meaning into (tokens, names, maps, launches, feeds, the ARCADE ledger): a page's save
/// may not be one of them, so a save can't claim, mint, deploy or move anything.
const SAVE_NOT: &[&str] = &[
    "drc-20", "drc20", "brc-20", "brc20", "ltc-20", "ltc20", "prc-20", "prc20", "dgb-20", "drc-721", "orc-20", "src-20", "tap", "dns", "sns", "names", "name",
    "dogemap", "map", "maps", "launch", "mint", "matrix", "matrix-items", "collection", "dune", "dunes", "dogefeed", "feed", "d", "post", "arc", "arcade",
    "site", "deploy", "app", "lib", "profile", "tag", "msg", "git", "fog", "ord", "ordinals", "doginals", "inscription", "token", "tokens", "nft",
];
/// Operations that mean something to token programs, whatever the protocol is called.
const SAVE_NOT_OP: &[&str] = &["deploy", "mint", "transfer", "claim", "register", "list", "buy", "send", "burn"];

/// Whether `body` (of type `ct`) is a plain save a page may inscribe to the player's own wallet: JSON with the game's
/// own protocol `p`, or plain text that no program reads as a claim. The protocol, when there is one.
pub(crate) fn save_allowed(ct: &str, body: &[u8]) -> Result<Option<String>, String> {
    let ct = ct.trim().to_ascii_lowercase();
    let json = ct == "application/json" || ct == "application/json;charset=utf-8" || ct == "application/json; charset=utf-8";
    let text = ct == "text/plain" || ct == "text/plain;charset=utf-8" || ct == "text/plain; charset=utf-8";
    if !json && !text {
        return Err("a save may be application/json or text/plain only".into());
    }
    // (HDPlay saves may be bigger, below; everything else stops at SAVE_MOST.)
    if body.is_empty() || body.len() > HDPLAY_SAVE_MOST {
        return Err(format!("a save may be 1 to {HDPLAY_SAVE_MOST} bytes; this is {}", body.len()));
    }
    let t = std::str::from_utf8(body).map_err(|_| "a save must be UTF-8 text".to_string())?;
    let first = t.trim_start();
    // (Token programs read JSON in plain text too: plain text that is JSON is judged as JSON.)
    if json || first.starts_with('{') || first.starts_with('[') {
        let v: Value = serde_json::from_str(t).map_err(|_| "the save isn't valid JSON".to_string())?;
        let p = v["p"].as_str().ok_or("a JSON save needs its game's own protocol in \"p\" (such as \"hdplay\")")?.trim().to_ascii_lowercase();
        if p.len() < 2 || p.len() > 32 || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Err("\"p\" must be 2 to 32 letters, digits, - or _".into());
        }
        if SAVE_NOT.contains(&p.as_str()) || p.ends_with("-20") || p.ends_with("20") || p.ends_with("map") {
            return Err(format!("\"{p}\" is a protocol other programs read (tokens, names, maps, feeds): a game save can't be one"));
        }
        if let Some(op) = v["op"].as_str().map(|o| o.trim().to_ascii_lowercase()) {
            // HDPlay (docs/HDPLAY.md; the arcades' HDPlay index reads it): a page may write a player's save, opening
            // or listing, written exactly so, at most 102,400, 1,024 and 4,096 bytes. Never a game maker's op (deploy,
            // series, update, offer, minters, owner, close): those are inscribed by hand from the Inscribe tab.
            if p == "hdplay" {
                let most = match op.as_str() {
                    "save" => HDPLAY_SAVE_MOST,
                    "open" => 1024,
                    "list" => 4096,
                    _ => return Err(format!("a page can't write an HDPlay \"{op}\": only a player's save, open or list")),
                };
                // (The browser signs it, crate::hdplay::sign_op: room for that unless the page signed it already.)
                let most = if v.get("sig").is_some() { most } else { most - crate::hdplay::SIG_ROOM };
                if body.len() > most {
                    return Err(format!("an HDPlay \"{op}\" may be {most} bytes at most; this is {}", body.len()));
                }
                return Ok(Some(p));
            }
            if SAVE_NOT_OP.contains(&op.as_str()) {
                return Err(format!("a save can't have \"op\": \"{op}\": token programs read that"));
            }
        }
        if body.len() > SAVE_MOST {
            return Err(format!("a save may be 1 to {SAVE_MOST} bytes; this is {}", body.len()));
        }
        return Ok(Some(p));
    }
    if body.len() > SAVE_MOST {
        return Err(format!("a save may be 1 to {SAVE_MOST} bytes; this is {}", body.len()));
    }
    let lower = first.trim_end().to_ascii_lowercase();
    // One word with a dot in it is how names and maps are claimed ("6505258.dogemap", "me.doge"); "D://" is a feed's.
    if !lower.contains(char::is_whitespace) && lower.contains('.') {
        return Err("plain text of one word with a dot is how names and Dogemaps are claimed: a save can't be that".into());
    }
    if lower.starts_with("d://") || lower.starts_with("dns:") || lower.starts_with("sns:") {
        return Err("that text is read by other programs: a save can't be it".into());
    }
    Ok(None)
}

/// `arcade.<chain>.inscribe({contentType, data, encoding?, meta?})`: a game's save, inscribed to the player's own
/// wallet after they say yes on a sheet, every time. Doginals chains only. See save_allowed for what may be saved.
fn save(st: &Arc<AppState>, app: &AppHandle, label: &str, c: &Caller, p: &Value) -> Result<Value, String> {
    static LAST: std::sync::Mutex<Option<(std::time::Instant, bool)>> = std::sync::Mutex::new(None);
    let w = wallet::chain(p["chain"].as_str().unwrap_or("")).ok_or("chain required")?;
    granted(st, c, w.key)?;
    if !p["to"].is_null() {
        return Err("a save goes to the player's own wallet only: leave out \"to\"".into());
    }
    let wc = inscribe::writable(w).ok_or_else(|| format!("inscriptions aren't written on {} from here", w.name))?;
    if inscribe::taproot(wc) {
        return Err(format!("saves are inscribed on the Doginals chains (Dogecoin and the like), not on {}", w.name));
    }
    let ct = p["contentType"].as_str().unwrap_or("").to_string();
    let raw = p["data"].as_str().ok_or("data: the save, as text")?;
    let body = match p["encoding"].as_str().unwrap_or("utf8") {
        "utf8" | "utf-8" => raw.as_bytes().to_vec(),
        "base64" => {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.decode(raw.trim()).map_err(|_| "data isn't valid base64".to_string())?
        }
        _ => return Err("encoding: utf8 or base64".into()),
    };
    let proto = save_allowed(&ct, &body)?;
    if !st.registered() {
        return Err(crate::web3::NEED_NAME.into());
    }
    if !st.has_wallet() {
        return Err("make a wallet first: open Wallet at the top right".into());
    }
    // One sheet at a time, and a pause after each.
    {
        let mut l = LAST.lock().unwrap();
        match *l {
            Some((_, true)) => return Err("a save is already waiting for the player's answer".into()),
            Some((at, false)) if at.elapsed() < SAVE_QUIET => return Err("wait a few seconds between saves".into()),
            _ => {}
        }
        *l = Some((std::time::Instant::now(), true));
    }
    let r = (|| {
        if st.wallet.locked() {
            approve(st, app, label, c, "unlock", json!({"chain": w.key, "why": "to prepare the save"}))?;
        }
        let ctype = if ct.trim().to_ascii_lowercase().starts_with("text/") { "text/plain;charset=utf-8" } else { "application/json" }.to_string();
        let items = vec![inscribe::Want { name: "save".into(), ctype, body: body.clone(), kind: "file".into(), ..Default::default() }];
        let mut plan = inscribe::plan(&st.wallet, &st.mesh, w, None, &items)?;
        let j = &plan.job;
        let fee_most = SAVE_FEE_MOST * body.len().div_ceil(SAVE_MOST).max(1) as u64;
        if j.fee + j.postage > fee_most {
            return Err(format!("this save would cost {} {} in fees: more than a save this size may ({}); make it smaller", wallet::fmt_amount(j.fee + j.postage), w.unit, wallet::fmt_amount(fee_most)));
        }
        let meta = &p["meta"];
        let clean = |k: &str| -> String { meta[k].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect() };
        let title = clean("title");
        plan.job.label = if title.is_empty() { "A game save".into() } else { title.clone() };
        let j = &plan.job;
        let shown: String = String::from_utf8_lossy(&body).chars().take(1200).collect();
        let facts: Vec<Value> = [
            Some(json!(["Asked by", c.shown])),
            (!title.is_empty()).then(|| json!(["The page calls it (not checked)", title])),
            proto.as_ref().map(|p| json!(["Game", p])),
            Some(json!(["Saved to", "your own wallet"])),
            Some(json!(["What it is", "a game save: it claims, mints and moves nothing"])),
        ]
        .into_iter()
        .flatten()
        .collect();
        approve(st, app, label, c, "inscribe", json!({
            "chain": w.key, "name": w.name, "unit": w.unit, "test": w.test, "title": j.label, "act": "Save", "onchain": onchain(c), "facts": facts,
            "items": [{"name": "save", "type": ct, "bytes": body.len(), "text": shown}],
            "to": j.to, "own": true, "postage": wallet::fmt_amount(j.postage), "fee": wallet::fmt_amount(j.fee), "total": wallet::fmt_amount(plan.total), "transactions": j.txids.len(), "checked": plan.checked,
        }))?;
        let (fee, owner) = (j.fee + j.postage, j.to.clone());
        let job = st.jobs.start(&st.wallet, plan, false)?;
        Ok(json!({
            "inscriptionId": job.txids.last().map(|t| format!("{t}i0")), "commitTxid": job.txids.first(), "revealTxid": job.txids.last(),
            "owner": owner, "size": body.len(), "feeKoinu": fee, "status": "broadcast",
        }))
    })();
    *LAST.lock().unwrap() = Some((std::time::Instant::now(), false));
    r
}

/// Arcade V1's builder questions ({arcade: "ask"}, crates/arcade-desktop/dist/browse.js answerAsk): read from the mesh,
/// nothing signed; "connect" is the wallet's own connect sheet.
fn ask_v1(st: &Arc<AppState>, app: &AppHandle, label: &str, c: &Caller, p: &Value) -> Result<Value, String> {
    let s = |k: &str, max: usize| p[k].as_str().filter(|x| x.len() <= max).map(|x| x.trim().to_lowercase()).unwrap_or_default();
    let chain = s("chain", 24);
    if !chain.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("bad chain".into());
    }
    let iid = |id: &str| id.len() >= 66 && id[..64].bytes().all(|b| b.is_ascii_hexdigit()) && id.as_bytes()[64] == b'i';
    match p["op"].as_str().unwrap_or("") {
        "resolve" | "latest" => {
            let name = s("name", 120);
            if name.is_empty() || !name.contains('.') || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.') {
                return Err("bad name".into());
            }
            // (explorer.site: what arcades answer browsers; V1 asks explorer.browse of its own copy.)
            let r = st.mesh.x(&chain, "explorer.site", json!({"name": name}))?;
            let cur = &r["site"];
            let id = cur["id"].as_str();
            let kind = cur["kind"].as_str();
            let site = json!({"name": name, "chain": r["chain"].as_str().unwrap_or(&chain), "holder": r["holder"], "kind": kind,
                              "page": if kind == Some("deploy") { r["page"].clone() } else { json!(id) }, "deploy": if kind == Some("deploy") { json!(id) } else { Value::Null }});
            if p["op"] == "resolve" {
                return Ok(json!({"site": site}));
            }
            let deploys: Vec<Value> = id.filter(|_| kind == Some("deploy")).map(|i| json!({"id": i, "height": cur["height"]})).into_iter().collect();
            Ok(json!({"id": id, "deploys": deploys}))
        }
        "feed" | "thread" => {
            let mut q = json!({"chain": chain, "limit": p["limit"].as_u64().unwrap_or(20).clamp(1, 50)});
            let ty = s("type", 80);
            if !ty.is_empty() {
                if !ty.bytes().all(|b| b.is_ascii_lowercase() || b == b',') {
                    return Err("bad type".into());
                }
                q["type"] = json!(ty);
            }
            if let Some(cur) = p["cursor"].as_str().filter(|x| !x.is_empty()) {
                q["cursor"] = json!(cur.chars().take(200).collect::<String>());
            }
            let cmd = if p["op"] == "thread" {
                let id = s("id", 80);
                if !iid(&id) {
                    return Err("not an inscription id".into());
                }
                q["id"] = json!(id);
                q["activity"] = json!(true);
                "explorer.dogefeed_inscription"
            } else {
                "explorer.dogefeed"
            };
            Ok(json!({"feed": st.mesh.x(&chain, cmd, q)?}))
        }
        "collection" => {
            let id = s("id", 80);
            if !iid(&id) {
                return Err("not an inscription id".into());
            }
            Ok(json!({"collection": st.mesh.x(&chain, "explorer.collection", json!({"id": id}))?}))
        }
        "connect" => {
            let w = wallet::chain(&chain).ok_or("chain required")?;
            if !(st.grants.has(&c.origin, w.key) && !st.wallet.locked()) {
                approve(st, app, label, c, "connect", json!({"chain": w.key, "name": w.name, "unit": w.unit, "onchain": onchain(c), "tag": st.settings_tag()}))?;
                st.grants.add(&c.origin, w.key);
            }
            Ok(json!({"address": st.wallet.address(w.key)?, "chain": w.key}))
        }
        _ => Err("unknown op".into()),
    }
}

/// What the Inscribe page asks to inscribe: [{name, type, kind, text | b64}].
fn wants(p: &Value) -> Result<Vec<inscribe::Want>, String> {
    use base64::Engine as _;
    let s = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
    p["items"]
        .as_array()
        .ok_or("nothing to inscribe")?
        .iter()
        .map(|i| {
            let body = match i["text"].as_str() {
                Some(t) => t.as_bytes().to_vec(),
                None => base64::engine::general_purpose::STANDARD.decode(i["b64"].as_str().unwrap_or("")).map_err(|_| "a file couldn't be read".to_string())?,
            };
            let kind = s(&i["kind"]);
            let n = |v: &Value| v.as_u64().map(|n| n as usize).ok_or_else(|| "a bad item".to_string());
            let refs = i["refs"].as_array().into_iter().flatten().map(|r| Ok((s(&r[0]), n(&r[1])?))).collect::<Result<_, String>>()?;
            let after = i["after"].as_array().into_iter().flatten().map(n).collect::<Result<_, _>>()?;
            let hold = Some(s(&i["hold"]).to_lowercase()).filter(|h| !h.is_empty());
            Ok(inscribe::Want { name: s(&i["name"]), ctype: s(&i["type"]), body, kind: if kind.is_empty() { "file".into() } else { kind }, refs, after, hold, pay: None })
        })
        .collect()
}

/// The name the recipient was found by, for the approval sheet (beside the whole address, always).
fn to_name(p: &Value) -> String {
    p["to_name"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect()
}

fn inscribing(st: &Arc<AppState>, app: &AppHandle, label: &str, c: &Caller, method: &str, p: &Value) -> Result<Value, String> {
    let id = p["id"].as_str().unwrap_or("");
    match method {
        // The chains that take inscriptions, with the most one holds; the wallet's address on `chain` while it's open.
        "_ins_info" => {
            let address = p["chain"].as_str().filter(|_| !st.wallet.locked()).and_then(|k| st.wallet.address(k).ok());
            let chains: Vec<Value> = wallet::CHAINS.iter().filter_map(|w| inscribe::writable(w).map(|x| json!({"key": w.key, "name": w.name, "unit": w.unit, "test": w.test, "most": inscribe::most(x)}))).collect();
            Ok(json!({"chains": chains, "wallet": {"exists": st.has_wallet(), "locked": st.wallet.locked(), "address": address}}))
        }
        // What the wallet can spend on this chain (coins holding inscriptions or tokens are not counted).
        "_ins_have" => {
            let w = chain_of(st, c, p)?;
            let (free, waiting) = st.wallet.free(&st.mesh, w.key, &st.wallet.address(w.key)?)?;
            Ok(json!({"free": wallet::fmt_amount(free), "waiting": (waiting > 0).then(|| wallet::fmt_amount(waiting))}))
        }
        // Whose wallet an @name, a name on the chain or an address is (payto.rs).
        "_ins_who" => {
            let w = chain_of(st, c, p)?;
            crate::payto::resolve(&st.mesh, st.wallet.address(w.key).ok(), w.key, p["to"].as_str().unwrap_or(""), Some(&st.dir))
        }
        "_ins_quote" => inscribe::quote(&st.mesh, chain_of(st, c, p)?, &wants(p)?),
        "_ins_go" => {
            if !st.registered() {
                return Err(crate::web3::NEED_NAME.into());
            }
            let w = chain_of(st, c, p)?;
            let items = wants(p)?;
            if !st.has_wallet() {
                return Err("make a wallet first: open Wallet at the top right".into());
            }
            if st.wallet.locked() {
                approve(st, app, label, c, "unlock", json!({"chain": w.key, "why": "to prepare the inscription"}))?;
            }
            inscribe::still_free(&st.mesh, w.key, &items, None)?;
            let sure = std::time::Instant::now();
            let own = st.wallet.address(w.key)?;
            inscribe::held_by(&*st.mesh, w.key, &own, &items)?;
            // (A deploy under a name counts only when the wallet that made it holds the name: arcade-ledger's sites.rs.)
            if let Some(name) = items.iter().find_map(|w| w.hold.as_ref()).filter(|_| p["to"].as_str().is_some_and(|t| !t.trim().is_empty() && t.trim() != own)) {
                return Err(format!("arcades show what is deployed under {name} only when the wallet that made it also holds the name, so it can't be inscribed to another wallet: leave “Send to” empty"));
            }
            let mut plan = inscribe::plan(&st.wallet, &st.mesh, w, p["to"].as_str(), &items)?;
            plan.job.label = p["title"].as_str().unwrap_or("").trim().chars().take(80).collect();
            let j = &plan.job;
            let shown: Vec<Value> = j.items.iter().map(|i| json!({"name": i.name, "type": i.ctype, "bytes": i.bytes, "text": i.text})).collect();
            approve(st, app, label, c, "inscribe", json!({
                "chain": w.key, "name": w.name, "unit": w.unit, "test": w.test, "title": j.label, "items": shown, "to": j.to, "own": j.to == j.from, "to_name": to_name(p),
                "fee": wallet::fmt_amount(j.fee), "postage": wallet::fmt_amount(j.postage), "total": wallet::fmt_amount(plan.total), "transactions": j.txids.len(), "checked": plan.checked,
            }))?;
            // (The sheet may have been open a while.)
            inscribe::still_free(&st.mesh, w.key, &items, Some(sure))?;
            Ok(st.jobs.start(&st.wallet, plan, p["again"] == json!(true))?.view())
        }
        // Dunes, on Dogecoin (dunewrite.rs).
        "_ins_dune_name" => crate::dunewrite::name_check(&st.mesh, p["name"].as_str().unwrap_or("")),
        "_ins_dune_quote" => crate::dunewrite::quote(&st.mesh, p),
        "_ins_dune_go" => {
            if !st.registered() {
                return Err(crate::web3::NEED_NAME.into());
            }
            if !st.has_wallet() {
                return Err("make a wallet first: open Wallet at the top right".into());
            }
            if st.wallet.locked() {
                approve(st, app, label, c, "unlock", json!({"chain": "doge", "why": "to prepare this"}))?;
            }
            let (plan, mut shown) = crate::dunewrite::build(&st.wallet, &st.mesh, p)?;
            shown["to_name"] = json!(to_name(p));
            let name = plan.job.items[0].dune.clone();
            if p["op"] == "etch" && st.jobs.list().iter().any(|j| j.active() && j.items.iter().any(|i| i.kind == "etch" && i.dune == name)) {
                return Err("an etching of this name is on its way already: see Jobs".into());
            }
            approve(st, app, label, c, "inscribe", shown)?;
            // (The sheet may have been open a while.)
            crate::dunewrite::still(&st.mesh, p)?;
            Ok(st.jobs.start(&st.wallet, plan, true)?.view())
        }
        // A post, a reply, a like or a tip on the coin's feed (feed.rs).
        "_ins_post" | "_ins_act" => {
            if !st.registered() {
                return Err(crate::web3::NEED_NAME.into());
            }
            let w = chain_of(st, c, p)?;
            if !st.has_wallet() {
                return Err("make a wallet first: open Wallet at the top right".into());
            }
            if st.wallet.locked() {
                approve(st, app, label, c, "unlock", json!({"chain": w.key, "why": "to sign this"}))?;
            }
            let (plan, shown) = if method == "_ins_post" { crate::feed::post(&st.wallet, &st.mesh, w, p)? } else { crate::feed::act(&st.wallet, &st.mesh, w, p)? };
            approve(st, app, label, c, "inscribe", shown)?;
            Ok(st.jobs.start(&st.wallet, plan, false)?.view())
        }
        "_ins_jobs" => Ok(json!({"jobs": st.jobs.list().iter().map(|j| j.view()).collect::<Vec<_>>(), "background": crate::read_store(&st.dir, "settings")["background"] == json!(true)})),
        "_ins_stop" => {
            if st.wallet.locked() {
                approve(st, app, label, c, "unlock", json!({"why": "to stop the job and bring its locked coins back"}))?;
            }
            Ok(st.jobs.stop(id, &st.wallet)?.view())
        }
        "_ins_retry" => Ok(st.jobs.retry(id)?.view()),
        _ => {
            st.jobs.forget(id)?;
            Ok(json!({}))
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_apps_tab_has_no_wallet() {
        for p in ["/_/app/pep/ab", "/_/app", "//_//app/pep/ab", "/_/%61pp/pep/ab"] {
            assert!(!super::ours_alone(p), "{p}");
        }
        for p in ["/_/address/doge/D1", "/", "/site/doge/app", "/_/store", "/_welcome"] {
            assert!(super::ours_alone(p), "{p}");
        }
    }
}

#[cfg(test)]
mod save_tests {
    use super::save_allowed;

    #[test]
    fn a_game_save_is_allowed_and_anything_with_meaning_is_not() {
        let ok = |ct: &str, b: &str| save_allowed(ct, b.as_bytes());
        // A DogeCraft save, and plain notes.
        assert_eq!(ok("application/json", r#"{"p":"dogecraft","op":"save","v":1,"map":"6505258.dogemap","d":"xyz"}"#).unwrap(), Some("dogecraft".into()));
        assert_eq!(ok("text/plain;charset=utf-8", "level 3 reached, 12 diamonds").unwrap(), None);
        // Tokens, in JSON or in plain text that is JSON.
        assert!(ok("application/json", r#"{"p":"drc-20","op":"transfer","tick":"dogi","amt":"50"}"#).is_err());
        assert!(ok("text/plain", r#"{"p":"drc-20","op":"mint","tick":"dogi","amt":"1000"}"#).is_err());
        assert!(ok("application/json", r#"{"p":"DRC-20","op":"deploy"}"#).is_err());
        assert!(ok("application/json", r#"{"p":"mygame","op":"transfer"}"#).is_err(), "a token operation under any name");
        // HDPlay: a player's save, opening and listing, within their sizes; never a game maker's op.
        assert_eq!(ok("application/json", r#"{"p":"hdplay","op":"save","tag":"dogecraft","map":"6505258.dogemap","rev":1,"d":"x"}"#).unwrap(), Some("hdplay".into()));
        assert_eq!(ok("application/json", r#"{"p":"hdplay","op":"open","tag":"dogecraft","item":"ab","n":1}"#).unwrap(), Some("hdplay".into()));
        assert_eq!(ok("application/json", r#"{"p":"hdplay","op":"list","tag":"dogecraft","item":"ab","price":1,"fee":1}"#).unwrap(), Some("hdplay".into()));
        for op in ["deploy", "series", "update", "offer", "minters", "owner", "close"] {
            assert!(ok("application/json", &format!(r#"{{"p":"hdplay","op":"{op}","tag":"dogecraft"}}"#)).is_err(), "{op}");
        }
        assert!(ok("application/json", &format!(r#"{{"p":"hdplay","op":"open","x":"{}"}}"#, "a".repeat(1100))).is_err());
        assert!(ok("application/json", &format!(r#"{{"p":"hdplay","op":"list","x":"{}"}}"#, "a".repeat(4100))).is_err());
        assert!(ok("application/json", r#"{"p":"mygame","op":"list"}"#).is_err(), "list stays refused for every other protocol");
        assert!(ok("application/json", r#"{"p":"xyz-20"}"#).is_err());
        // Launch mints, names, maps, feeds.
        assert!(ok("application/json", r#"{"p":"mint","l":"abc"}"#).is_err());
        assert!(ok("application/json", r#"{"p":"dogefeed","text":"hi"}"#).is_err());
        assert!(ok("text/plain", "6505258.dogemap").is_err());
        assert!(ok("text/plain", "  me.doge\n").is_err());
        assert!(ok("text/plain", "D://post hello").is_err());
        // No protocol, other types, too big, not text.
        assert!(ok("application/json", r#"{"save":1}"#).is_err());
        assert!(ok("text/html", "<p>hi</p>").is_err());
        assert!(ok("image/png", "x").is_err());
        assert!(save_allowed("application/json", format!(r#"{{"p":"dogecraft","d":"{}"}}"#, "a".repeat(super::SAVE_MOST)).as_bytes()).is_err());
        assert!(save_allowed("application/json", format!(r#"{{"p":"dogecraft","d":"{}"}}"#, "a".repeat(9000)).as_bytes()).is_ok(), "100 KB saves");
        assert!(save_allowed("application/json", format!(r#"{{"p":"hdplay","op":"save","tag":"g","d":"{}"}}"#, "a".repeat(400 * 1024)).as_bytes()).is_ok(), "HDPlay saves up to 512 KB");
        assert!(save_allowed("application/json", format!(r#"{{"p":"hdplay","op":"save","tag":"g","d":"{}"}}"#, "a".repeat(super::HDPLAY_SAVE_MOST)).as_bytes()).is_err());
        assert!(save_allowed("application/json", format!(r#"{{"p":"hdplay","op":"open","tag":"g","d":"{}"}}"#, "a".repeat(2000)).as_bytes()).is_err());
        assert!(save_allowed("text/plain", &[0xff, 0xfe, 0x20, 0x20]).is_err());
        assert!(ok("text/plain", "").is_err());
    }
}

#[cfg(test)]
mod rooms_game_tests {

    #[test]
    fn a_site_cant_have_arcade_proofs_signed() {
        assert!(super::reserved_message("arcade operator\nnode aa11\nhandle @me\nchain arctest").is_some());
        assert!(super::reserved_message("  ARCADE Operator\nnode x").is_some());
        assert!(super::reserved_message("ARCADE ID signed message\nsite: x").is_some());
        assert!(super::reserved_message("Log in to example.com at 12:00").is_none());
        assert!(super::reserved_message("my arcade operator story").is_none());
    }
    use super::*;

    fn c(origin: &str) -> Caller {
        Caller { origin: origin.into(), shown: String::new(), ours: false }
    }

    #[test]
    fn a_page_plays_the_name_it_was_opened_through_whatever_it_asks() {
        assert_eq!(game_of(&c("web3://site/doge/doge.craft"), "someone.else").as_deref(), Some("doge.craft"));
        assert_eq!(game_of(&c("web3://site//Doge.Craft"), "").as_deref(), Some("doge.craft"));
        assert_eq!(game_of(&c("web3://site/pep/my.game"), "").as_deref(), Some("pep:my.game"));
        // Opened by its inscription: itself, alone.
        let id = format!("{}i0", "ab".repeat(32));
        assert_eq!(game_of(&c(&format!("web3://content/{id}")), "doge.craft"), Some(format!("c:{}", &id[..62])));
        // The user's own test page: the game it asks for.
        assert_eq!(game_of(&c("web3://test/1/index.html"), "doge.craft").as_deref(), Some("doge.craft"));
        assert_eq!(game_of(&c("web3://test/1/index.html"), "bad/game").as_deref(), Some("test:index.html"));
        // Not for apps, our own pages or the web.
        assert_eq!(game_of(&c("web3://app/doge/x"), "g"), None);
        assert_eq!(game_of(&c("https://example.com"), "g"), None);
        // A name with characters a game can't have: no rooms.
        assert_eq!(game_of(&c("web3://site/doge/bad name"), ""), None);
    }
}
