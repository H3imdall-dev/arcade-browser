//! Arcade Browser: a light, everyday browser with Arcade built in.
//!
//! A window: the browser's own frame (tabs, address bar, sidebar; the "chrome" webview, our files) and one webview
//! per tab placed in the page area. Pages never reach the chrome's commands: every command checks it is the chrome
//! asking, and tabs have no Tauri IPC at all. Tabs talk to the wallet only through window.arcade (provider.rs).

#![cfg_attr(feature = "phone", allow(dead_code))]

mod apps;
mod arcadeid;
#[cfg(not(feature = "phone"))]
mod background;
#[cfg(not(feature = "phone"))]
mod default;
mod dunes;
mod dunewrite;
mod getarcade;
mod give;
mod hdplay;
mod favicon;
mod faucet;
mod feed;
mod git;
mod inscribe;
mod relay;
#[cfg(not(feature = "phone"))]
mod devdock;
#[cfg(all(not(feature = "phone"), windows))]
use devdock::devtools_dock;
mod rooms;
mod upnp;
mod load;
mod mesh;
mod nodewallet;
mod messages;
mod payto;
mod people;
#[cfg(feature = "phone")]
mod phone;
mod profile;
mod provider;
mod passwords;
mod games;
mod testpage;
mod glance;
mod t20send;
mod psbtsign;
mod rebuild;
mod saves;
mod status;
mod theme;
mod update;
mod vault;
mod wallet;
#[cfg(not(feature = "phone"))]
mod watch;
mod web3;
mod w3cache;

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
#[cfg(not(feature = "phone"))]
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, Manager, Webview};
#[cfg(not(feature = "phone"))]
use tauri::{LogicalPosition, LogicalSize, WebviewUrl, Window, WindowEvent};

// ---------------------------------------------------------------- state

/// Kinds of question a page may have only one of waiting at a time.
const ONLY_ONE: &[&str] = &["split"];

pub struct Approvals {
    next: AtomicU64,
    /// Each waiting question: (its tab, its kind, the answer's way back).
    waiting: Mutex<HashMap<u64, (String, String, Sender<bool>)>>,
}

impl Approvals {
    /// A question for the user from a page: at most two waiting per tab, and one of the `only_one` kinds (a split:
    /// the coins it would spend are the same coins again).
    fn open(&self, tab: &str, kind: &str) -> Result<(u64, Receiver<bool>), String> {
        let mut w = self.waiting.lock().unwrap();
        if w.values().filter(|(t, _, _)| t == tab).count() >= 2 {
            return Err("this page is already waiting for an answer".into());
        }
        if ONLY_ONE.contains(&kind) && w.values().any(|(t, k, _)| t == tab && k == kind) {
            return Err(format!("this page already has a {kind} waiting for your answer: one at a time"));
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        w.insert(id, (tab.to_string(), kind.to_string(), tx));
        Ok((id, rx))
    }
    fn close(&self, id: u64) {
        self.waiting.lock().unwrap().remove(&id);
    }
    fn answer(&self, id: u64, ok: bool) {
        if let Some((_, _, tx)) = self.waiting.lock().unwrap().remove(&id) {
            let _ = tx.send(ok);
        }
    }
    /// A tab closed: its questions are answered no.
    fn drop_tab(&self, tab: &str) {
        self.waiting.lock().unwrap().retain(|_, (t, _, tx)| {
            if t == tab {
                let _ = tx.send(false);
                false
            } else {
                true
            }
        });
    }
}

#[cfg(test)]
mod approvals_tests {
    use super::*;

    #[test]
    fn a_page_has_one_split_waiting_at_a_time() {
        let a = Approvals { next: AtomicU64::new(1), waiting: Mutex::new(HashMap::new()) };
        let (one, _rx) = a.open("t1", "split").unwrap();
        assert!(a.open("t1", "split").unwrap_err().contains("one at a time"));
        assert!(a.open("t2", "split").is_ok(), "another tab may");
        let (other, _rx2) = a.open("t1", "send").unwrap();
        a.close(other);
        a.close(one);
        assert!(a.open("t1", "split").is_ok(), "once answered, the next may come");
    }
}

/// Which sites may see which of the wallet's chains (kept in grants.json).
pub struct Grants {
    file: PathBuf,
    map: Mutex<HashMap<String, Vec<String>>>,
}

impl Grants {
    fn load(file: PathBuf) -> Grants {
        let map = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Grants { file, map: Mutex::new(map) }
    }
    fn save(&self, m: &HashMap<String, Vec<String>>) {
        let _ = vault::write_private(&self.file, &serde_json::to_vec_pretty(m).unwrap_or_default());
    }
    pub fn has(&self, origin: &str, chain: &str) -> bool {
        self.map.lock().unwrap().get(origin).is_some_and(|c| c.iter().any(|x| x == chain))
    }
    /// The chains a site is connected to (not the "online" grant: provider.rs ONLINE).
    pub fn chains(&self, origin: &str) -> Vec<String> {
        self.map.lock().unwrap().get(origin).cloned().unwrap_or_default().into_iter().filter(|c| c != crate::provider::ONLINE).collect()
    }
    pub fn add(&self, origin: &str, chain: &str) {
        let mut m = self.map.lock().unwrap();
        let v = m.entry(origin.to_string()).or_default();
        if !v.iter().any(|x| x == chain) {
            v.push(chain.to_string());
        }
        self.save(&m);
    }
    pub fn remove(&self, origin: &str) {
        let mut m = self.map.lock().unwrap();
        m.remove(origin);
        self.save(&m);
    }
    fn all(&self) -> HashMap<String, Vec<String>> {
        self.map.lock().unwrap().clone()
    }
}

/// Small payments a website may make without a sheet, as the user allowed (kept in autopay.json): per site and chain,
/// the most for one payment and for a day, and what it paid in the last 24 hours. Web2 sites only (provider.rs).
pub struct AutoPay {
    file: PathBuf,
    map: Mutex<HashMap<String, HashMap<String, Allow>>>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub struct Allow {
    pub each: u64,
    pub day: u64,
    /// (when, how much) paid by itself, the last 24 hours.
    #[serde(default)]
    pub paid: Vec<(u64, u64)>,
}

const DAY_SECS: u64 = 86_400;

impl AutoPay {
    fn load(file: PathBuf) -> AutoPay {
        let map = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        AutoPay { file, map: Mutex::new(map) }
    }
    fn save(&self, m: &HashMap<String, HashMap<String, Allow>>) {
        let _ = vault::write_private(&self.file, &serde_json::to_vec_pretty(m).unwrap_or_default());
    }
    pub fn set(&self, origin: &str, chain: &str, each: u64, day: u64) {
        let mut m = self.map.lock().unwrap();
        m.entry(origin.to_string()).or_default().insert(chain.to_string(), Allow { each, day, paid: Vec::new() });
        self.save(&m);
    }
    /// Turn off for one chain of a site, or the whole site.
    pub fn off(&self, origin: &str, chain: Option<&str>) {
        let mut m = self.map.lock().unwrap();
        match chain {
            Some(c) => {
                if let Some(x) = m.get_mut(origin) {
                    x.remove(c);
                    if x.is_empty() {
                        m.remove(origin);
                    }
                }
            }
            None => {
                m.remove(origin);
            }
        }
        self.save(&m);
    }
    /// Whether `amount` (fee included) may go without a sheet; if so it is counted.
    pub fn take(&self, origin: &str, chain: &str, amount: u64) -> bool {
        let now = wallet::now();
        let mut m = self.map.lock().unwrap();
        let Some(a) = m.get_mut(origin).and_then(|x| x.get_mut(chain)) else { return false };
        a.paid.retain(|(t, _)| now.saturating_sub(*t) < DAY_SECS);
        let used: u64 = a.paid.iter().map(|x| x.1).sum();
        if amount == 0 || amount > a.each || used.saturating_add(amount) > a.day {
            return false;
        }
        a.paid.push((now, amount));
        self.save(&m);
        true
    }
    /// A payment counted by [`AutoPay::take`] that wasn't sent after all.
    pub fn give_back(&self, origin: &str, chain: &str, amount: u64) {
        let mut m = self.map.lock().unwrap();
        if let Some(a) = m.get_mut(origin).and_then(|x| x.get_mut(chain)) {
            if let Some(i) = a.paid.iter().rposition(|x| x.1 == amount) {
                a.paid.remove(i);
            }
        }
        self.save(&m);
    }
    pub fn state(&self, origin: &str, chain: &str) -> Value {
        let now = wallet::now();
        match self.map.lock().unwrap().get(origin).and_then(|x| x.get(chain)) {
            Some(a) => {
                let used: u64 = a.paid.iter().filter(|(t, _)| now.saturating_sub(*t) < DAY_SECS).map(|x| x.1).sum();
                json!({"on": true, "chain": chain, "each": wallet::fmt_amount(a.each), "day": wallet::fmt_amount(a.day), "left": wallet::fmt_amount(a.day.saturating_sub(used))})
            }
            None => json!({"on": false, "chain": chain}),
        }
    }
    fn all(&self) -> Value {
        let m = self.map.lock().unwrap();
        let mut out = serde_json::Map::new();
        for (o, cs) in m.iter() {
            let list: Vec<Value> = cs.keys().map(|c| self_state(cs, c)).collect();
            out.insert(o.clone(), json!(list));
        }
        Value::Object(out)
    }
}

#[cfg(test)]
mod pop_tests {
    #[test]
    fn a_show_sent_before_a_hide_but_run_after_it_is_dropped() {
        let mut at = 0;
        assert!(super::newest_in(&mut at, 1), "show 1");
        assert!(super::newest_in(&mut at, 3), "hide 3 runs first");
        assert!(!super::newest_in(&mut at, 2), "show 2 arrives late: dropped, the layer stays hidden");
        assert!(super::newest_in(&mut at, 4), "the next show is shown");
    }

    #[test]
    fn frames_are_the_browsers_own_webviews_only() {
        for ok in ["chrome", "chrome-1", "chrome-42"] {
            assert!(super::is_frame(ok), "{ok}");
        }
        for no in ["chrome-", "chrome-x", "chrome-1a", "tab-3", "pop-2", "still-1", "chromex", ""] {
            assert!(!super::is_frame(no), "{no}");
        }
        assert_eq!(super::frame_of_window("main"), "chrome");
        assert_eq!(super::frame_of_window("win-7"), "chrome-7");
    }

    #[test]
    fn the_nodes_wallet_counts_as_a_wallet() {
        let base = std::env::temp_dir().join(format!("arcade-wallet-in-{}", rand::random::<u64>()));
        let own = base.join("own");
        std::fs::create_dir_all(&own).unwrap();
        assert!(!super::wallet_in(&own), "no vault, not the node's profile: no wallet");
        let node = base.join(super::nodewallet::PROFILE);
        std::fs::create_dir_all(&node).unwrap();
        assert!(super::nodewallet::active(&node), "the node profile");
        assert!(super::wallet_in(&node), "the node's wallet is in use: saves and inscriptions may go ahead");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_windows_session_is_a_store_of_its_own() {
        for ok in ["session", "session-3", "settings"] {
            assert!(super::store_ok(ok), "{ok}");
        }
        for no in ["session-", "session-../x", "session-1.json", "wallet", "session-12345678901"] {
            assert!(!super::store_ok(no), "{no}");
        }
    }
}

#[cfg(test)]
mod autopay_tests {
    #[test]
    fn auto_approve_keeps_to_each_and_the_day_and_turns_off() {
        let f = std::env::temp_dir().join(format!("autopay-test-{}.json", std::process::id()));
        let a = super::AutoPay::load(f.clone());
        let o = "https://dogefeed.app";
        assert!(!a.take(o, "doge", 1), "nothing allowed until the user says so");
        a.set(o, "doge", 500_000_000, 1_000_000_000);
        assert!(!a.take(o, "pep", 1), "only the chain allowed");
        assert!(!a.take(o, "doge", 500_000_001), "over each");
        assert!(a.take(o, "doge", 400_000_000) && a.take(o, "doge", 400_000_000));
        assert!(!a.take(o, "doge", 300_000_000), "over the day");
        a.give_back(o, "doge", 400_000_000);
        assert!(a.take(o, "doge", 300_000_000));
        assert_eq!(a.state(o, "doge")["left"], "3");
        // Kept on disk, and off is off.
        let b = super::AutoPay::load(f.clone());
        assert_eq!(b.state(o, "doge")["on"], true);
        b.off(o, None);
        assert!(!b.take(o, "doge", 1));
        assert_eq!(super::AutoPay::load(f.clone()).state(o, "doge")["on"], false);
        let _ = std::fs::remove_file(f);
    }
}

fn self_state(cs: &HashMap<String, Allow>, c: &str) -> Value {
    let a = &cs[c];
    let now = wallet::now();
    let used: u64 = a.paid.iter().filter(|(t, _)| now.saturating_sub(*t) < DAY_SECS).map(|x| x.1).sum();
    json!({"chain": c, "each": wallet::fmt_amount(a.each), "day": wallet::fmt_amount(a.day), "left": wallet::fmt_amount(a.day.saturating_sub(used))})
}

/// Whether `g` is the newest the frame has sent (it is then kept); an older one is not.
/// Pages being saved (File > Save As): the tab, a one-time word, and where.
#[derive(Default)]
pub struct Saves(Mutex<HashMap<String, (String, PathBuf)>>);

impl Saves {
    fn put(&self, tab: &str, nonce: &str, path: PathBuf) {
        self.0.lock().unwrap().insert(tab.to_string(), (nonce.to_string(), path));
    }
    pub fn take(&self, tab: &str, nonce: &str) -> Option<PathBuf> {
        let mut m = self.0.lock().unwrap();
        if m.get(tab).is_some_and(|(n, _)| n == nonce && !n.is_empty()) {
            return m.remove(tab).map(|x| x.1);
        }
        None
    }
}

/// Whether folder `dir` (the one in use) has a wallet: a vault, or it is the node's profile (the node's wallet).
fn wallet_in(dir: &std::path::Path) -> bool {
    vault::exists(dir) || nodewallet::active(dir)
}

/// One window of the browser: "main" (its frame is the webview "chrome") or "win-N" (frame "chrome-N"), made when a
/// tab is dragged out of the tab line.
#[derive(Default)]
struct Win {
    layout: Layout,
    /// The tab it shows (None: the start page, drawn by the frame).
    active: Option<String>,
    /// The layer the frame's open menu is drawn in, above the page ("pop-N"), and whether a tab made since sits above
    /// it (a new child webview goes on top: the layer is then made again).
    pop: Option<String>,
    pop_stale: bool,
    /// The frame's latest show or hide of the layer: an older show (they run on other threads) comes too late.
    pop_gen: u64,
    /// The layer the approval sheets are drawn in, over the top right of the page ("sheet-N"), the same way.
    sheet: Option<String>,
    sheet_stale: bool,
    sheet_gen: u64,
    /// Split view: two of its tabs side by side (left, right, the left one's share of the width), shown when either
    /// is the active one; `active` is then the pane in focus, the only one the wallet answers.
    pair: Option<(String, String, f64)>,
}

impl Win {
    /// The menu layer's slot, or the sheets' (label, made again, latest show or hide).
    fn layer(&mut self, sheet: bool) -> (&mut Option<String>, &mut bool, &mut u64) {
        if sheet {
            (&mut self.sheet, &mut self.sheet_stale, &mut self.sheet_gen)
        } else {
            (&mut self.pop, &mut self.pop_stale, &mut self.pop_gen)
        }
    }
}

impl AppState {
    fn win<T>(&self, label: &str, f: impl FnOnce(&mut Win) -> T) -> T {
        f(self.wins.lock().unwrap().entry(label.to_string()).or_default())
    }
}

impl Default for Layout {
    fn default() -> Self {
        Layout { top: 116.0, left: 0.0, right: 0.0, bottom: 0.0, overlay: false }
    }
}

#[derive(Clone, Copy)]
struct Layout {
    top: f64,
    /// Room kept beside the page: the sidebar and an open menu on the right, the chain list on the left.
    left: f64,
    right: f64,
    bottom: f64,
    overlay: bool,
}

pub struct AppState {
    pub dir: PathBuf,
    pub mesh: Arc<mesh::Mesh>,
    pub wallet: wallet::Wallet,
    /// The inscriptions going out (inscribe.rs).
    pub jobs: inscribe::Jobs,
    pub approvals: Approvals,
    pub grants: Grants,
    pub autopay: AutoPay,
    pub saves: Saves,
    /// Each window's own: where its pages go, the tab it shows, and its menu layer (keyed by the window's label).
    wins: Mutex<HashMap<String, Win>>,
    tabs: Mutex<Vec<String>>,
    active: Mutex<Option<String>>,
    next_tab: AtomicU64,
    pub private_tabs: Mutex<HashSet<String>>,
    /// When the user last proved it's them (the wallet password, or the phone's fingerprint or PIN): the password
    /// manager's list opens only just after.
    pub checked_at: Mutex<Option<std::time::Instant>>,
    /// Tabs and sites already asked to unlock for filling a login (asked once).
    pub pw_asked: Mutex<HashSet<(String, String)>>,
    /// Set when a tab's page is left: what it still waits for isn't asked of the mesh any more.
    page_left: Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>,
}

impl AppState {
    /// Whether there is a wallet to use: the browser's own (wallet.vault), or the node's wallet when the browser runs
    /// in the node's profile (nodewallet.rs), which keeps no vault of its own.
    pub fn has_wallet(&self) -> bool {
        wallet_in(&self.dir)
    }

    /// Whether the user has a registered @name: without one only the wallet, the guide and the ordinary web are open.
    pub fn registered(&self) -> bool {
        #[cfg(test)]
        if std::env::var("TEST_OPEN").is_ok() {
            return true;
        }
        self.mesh.has_proof()
    }

    /// The proof kept on disk, while it is this browser's, for the @name in use, and its wallet is still here.
    fn saved_proof(&self) -> Option<Value> {
        let saved = read_store(&self.dir, TAG_PROOF.trim_end_matches(".json"));
        let tag = self.settings_tag()?;
        (saved["tag"] == json!(tag) && saved["mesh_id"] == json!(self.mesh.id()) && saved["frame"].is_object() && self.has_wallet()).then_some(saved)
    }

    pub fn settings_tag(&self) -> Option<String> {
        let set = read_store(&self.dir, "settings");
        // (Versions before 17 December 2026 could lose the name from the settings: the proof kept for it still says it.)
        let tag = if set["tag"].is_null() { read_store(&self.dir, TAG_PROOF.trim_end_matches(".json"))["tag"].clone() } else { set["tag"].clone() };
        tag.as_str().filter(|s| !s.is_empty()).map(String::from)
    }

    /// The wallet chain whose key holds this browser's @name: the chain its proof was made on, else the one the name
    /// was claimed on, else ARCADE. ARCADE and ARCADE testnet are different keys (coin types 3 and 1), so a player in a
    /// room must be the one holding the name, or arcades find no @name for them (24 Dec: everyone was nameless).
    pub fn identity_chain(&self) -> &'static str {
        let ours = |v: &Value| match v.as_str() {
            Some("arc") => Some("arc"),
            Some("arctest") => Some("arctest"),
            _ => None,
        };
        let proof = read_store(&self.dir, TAG_PROOF.trim_end_matches(".json"));
        let proof = (self.settings_tag().is_some() && proof["tag"].as_str() == self.settings_tag().as_deref()).then(|| ours(&proof["chain"])).flatten();
        proof.or_else(|| ours(&read_store(&self.dir, "settings")["tag_chain"])).unwrap_or("arc")
    }
}

// ---------------------------------------------------------------- stores (favourites, history, settings, session)

const STORES: &[&str] = &["favourites", "history", "settings", "session", "people", "sending"];

/// A store's name: one of STORES, or "session-N", the tabs of window win-N (kept for the next start if the browser
/// is closed with that window open; gone when the window itself is closed).
fn store_ok(name: &str) -> bool {
    STORES.contains(&name) || name.strip_prefix("session-").is_some_and(|n| !n.is_empty() && n.len() < 10 && n.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn read_store(dir: &std::path::Path, name: &str) -> Value {
    std::fs::read(dir.join(format!("{name}.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

pub(crate) fn write_store(dir: &std::path::Path, name: &str, v: &Value) -> Result<(), String> {
    vault::write_private(&dir.join(format!("{name}.json")), &serde_json::to_vec(v).map_err(|e| e.to_string())?)
}

// ---------------------------------------------------------------- the look (theme.rs)

/// The browser's look: {on, list, css}.
#[tauri::command]
fn theme_state(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    Ok(theme::state(&st(&app)))
}

/// Wear a theme of the App Store (`chain`, `txid`), a kept one (`id`), or with neither the browser's own look; `forget`
/// drops a kept one. Our open Web3 pages take the new look as they are.
#[tauri::command]
async fn theme_set(app: AppHandle, webview: Webview, chain: Option<String>, txid: Option<String>, id: Option<String>, forget: Option<bool>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let r = {
        let s = s.clone();
        tauri::async_runtime::spawn_blocking(move || match (chain, txid, id) {
            (Some(c), Some(t), _) => theme::wear(&s, &c, &t),
            (_, _, Some(i)) if forget == Some(true) => theme::forget(&s, &i),
            (_, _, i) => theme::pick(&s, i),
        })
        .await
        .map_err(|e| e.to_string())??
    };
    let tabs = s.tabs.lock().unwrap().clone();
    for wv in tabs.iter().filter_map(|t| app.get_webview(t)) {
        if wv.url().is_ok_and(|u| web3::ours(&u) && !["/site/", "/content/", "/app/", "/lib/"].iter().any(|p| u.path().starts_with(p))) {
            let _ = wv.eval("(()=>{const l=document.getElementById('theme');if(l&&l.tagName==='LINK')l.href='/_static/theme.css?'+Date.now()})()");
        }
    }
    Ok(r)
}

/// A favourite website's icon (favicon.rs).
#[tauri::command]
async fn fav_icon(webview: Webview, url: String, icon: Option<String>) -> Result<Option<String>, String> {
    chrome_only(&webview)?;
    tauri::async_runtime::spawn_blocking(move || favicon::of(&url, icon.as_deref())).await.map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- tabs

/// A frame's label: "chrome" (the first window's) or "chrome-N" (a window a tab was dragged into).
pub(crate) fn is_frame(label: &str) -> bool {
    label == "chrome" || label.strip_prefix("chrome-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The frame of window `win`.
fn frame_of_window(win: &str) -> String {
    match win.strip_prefix("win-") {
        Some(n) => format!("chrome-{n}"),
        None => "chrome".into(),
    }
}

/// The frame of the window tab `tab` is in now (tabs move between windows): where its events go.
pub(crate) fn frame_of(app: &AppHandle, tab: &str) -> String {
    #[cfg(not(feature = "phone"))]
    if let Some(wv) = app.get_webview(tab) {
        return frame_of_window(wv.window().label());
    }
    let _ = (app, tab);
    "chrome".into()
}

/// An event for every window's frame (the wallet, the mesh, updates: not one tab's).
pub(crate) fn to_frames<S: serde::Serialize + Clone>(app: &AppHandle, event: &str, payload: S) {
    #[cfg(feature = "phone")]
    let frames: Vec<String> = Vec::new();
    #[cfg(not(feature = "phone"))]
    let frames: Vec<String> = app.webviews().into_keys().filter(|l| is_frame(l)).collect();
    if frames.is_empty() {
        let _ = app.emit_to("chrome", event, payload);
        return;
    }
    for f in frames {
        let _ = app.emit_to(f.as_str(), event, payload.clone());
    }
}

fn chrome_only(wv: &Webview) -> Result<(), String> {
    if is_frame(wv.label()) {
        Ok(())
    } else {
        Err("not allowed".into())
    }
}

fn st(app: &AppHandle) -> Arc<AppState> {
    app.state::<Arc<AppState>>().inner().clone()
}

#[cfg(not(feature = "phone"))]
fn window(app: &AppHandle) -> Result<Window, String> {
    app.get_window("main").ok_or_else(|| "no window".to_string())
}

#[cfg(not(feature = "phone"))]
/// Put window `win`'s shown tab in its page area; hide the rest of its tabs.
fn relayout(app: &AppHandle, win: &str) {
    let s = st(app);
    let Some(w) = app.get_window(win) else { return };
    let (Ok(size), Ok(scale)) = (w.inner_size(), w.scale_factor()) else { return };
    let size = size.to_logical::<f64>(scale);
    let (l, active, pair) = s.win(win, |x| (x.layout, x.active.clone(), x.pair.clone()));
    // (A split shows while one of its tabs is the active one.)
    let pair = pair.filter(|(a, b, _)| active.as_ref().is_some_and(|t| t == a || t == b));
    let panes = pair.as_ref().map(|(_, _, r)| panes(size.width, size.height, &l, *r));
    // (A copy: nothing is held while web views are placed.)
    let tabs = s.tabs.lock().unwrap().clone();
    for label in &tabs {
        let Some(wv) = app.get_webview(label) else { continue };
        if wv.window().label() != win {
            continue;
        }
        let place = match (&pair, panes) {
            _ if l.overlay => None,
            (Some((a, b, _)), Some((pl, pr))) => (label == a).then_some(pl).or((label == b).then_some(pr)),
            _ => (Some(label) == active.as_ref()).then(|| (l.left, l.top, (size.width - l.left - l.right).max(50.0), (size.height - l.top - l.bottom).max(50.0))),
        };
        if let Some((x, y, w, h)) = place {
            let _ = wv.set_position(LogicalPosition::new(x, y));
            let _ = wv.set_size(LogicalSize::new(w, h));
            let _ = wv.show();
        } else {
            let _ = wv.hide();
        }
    }
    told_moved(app);
    devdock::place(app, win);
}

/// Window `win`'s layout and active tab (devdock.rs).
#[cfg(not(feature = "phone"))]
fn layout_of(app: &AppHandle, win: &str) -> (Layout, Option<String>) {
    st(app).win(win, |x| (x.layout, x.active.clone()))
}

#[cfg(all(not(feature = "phone"), not(windows)))]
#[tauri::command]
fn devtools_dock(_tab: String, _what: String) -> Result<(), String> {
    Err("docked developer tools are on Windows only".into())
}

/// Split view's two panes in a page area (x, y, width, height each): a divider of DIVIDER between them, and GLOW
/// round each for the frame's ring round the pane in focus. The frame draws them from the same sums (app.js panes).
pub const DIVIDER: f64 = 8.0;
pub const GLOW: f64 = 3.0;
#[cfg(not(feature = "phone"))]
fn panes(width: f64, height: f64, l: &Layout, ratio: f64) -> ((f64, f64, f64, f64), (f64, f64, f64, f64)) {
    let area = (width - l.left - l.right).max(120.0);
    let at = l.left + area * ratio.clamp(0.2, 0.8);
    let (y, h) = (l.top + GLOW, (height - l.top - l.bottom - 2.0 * GLOW).max(50.0));
    let left = (l.left + GLOW, y, (at - DIVIDER / 2.0 - GLOW - (l.left + GLOW)).max(50.0), h);
    let rx = at + DIVIDER / 2.0 + GLOW;
    let right = (rx, y, (l.left + area - GLOW - rx).max(50.0), h);
    (left, right)
}

#[cfg(not(feature = "phone"))]
/// Tells every page in the window where the window is now. WebView2 keeps its own idea of a page's place on the screen,
/// and a page in a window that moved (maximised, dragged, restored) without being told keeps the old one: the mouse a
/// game locks (pointer lock) is held in that old, smaller rectangle, and menus open in the wrong place.
fn told_moved(app: &AppHandle) {
    for (_, wv) in app.webviews() {
        #[cfg(windows)]
        let _ = wv.with_webview(|p| unsafe {
            let _ = p.controller().NotifyParentWindowPositionChanged();
        });
    }
}

fn parse_url(u: &str) -> Result<tauri::Url, String> {
    let url: tauri::Url = u.parse().map_err(|_| format!("{u} is not an address"))?;
    match url.scheme() {
        "https" | "http" | "file" => Ok(url),
        // (Our own Web3 pages: web3://localhost on Linux.)
        _ if web3::ours(&url) => Ok(url),
        _ => Err("only http, https and file addresses open in a tab".into()),
    }
}

/// The page tab `label` shows is being left.
fn leave_page(app: &AppHandle, label: &str) {
    if let Some(gone) = st(app).page_left.lock().unwrap().remove(label) {
        gone.store(true, Ordering::Relaxed);
    }
}

/// Whether a page asks for a picture, sound or film (after its pages and scripts in the mesh's queue).
fn is_picture(r: &tauri::http::Request<Vec<u8>>) -> bool {
    let h = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    matches!(h("sec-fetch-dest").as_str(), "image" | "audio" | "video") || h("accept").starts_with("image/")
}

fn is_web3(url: &tauri::Url) -> bool {
    web3::ours(url)
}

/// Tell the frame the tab's title and icon, read from WebView2 itself: a page's own security policy can stop a script
/// from reporting them, and the tab would keep the last page's name.
#[cfg(all(windows, not(feature = "phone")))]
fn send_meta(wv: &Webview) {
    use webview2_com::{take_pwstr, Microsoft::Web::WebView2::Win32::ICoreWebView2_15};
    use windows::core::{Interface, PWSTR};
    let (app, label) = (wv.app_handle().clone(), wv.label().to_string());
    let _ = wv.with_webview(move |p| unsafe {
        let Ok(core) = p.controller().CoreWebView2() else { return };
        let (mut url, mut title, mut icon) = (PWSTR::null(), PWSTR::null(), PWSTR::null());
        let _ = core.Source(&mut url);
        let _ = core.DocumentTitle(&mut title);
        if let Ok(c) = core.cast::<ICoreWebView2_15>() {
            let _ = c.FaviconUri(&mut icon);
        }
        let title: String = take_pwstr(title).chars().take(200).collect();
        let mut icon = take_pwstr(icon);
        if icon.len() > 64 << 10 {
            icon.clear();
        }
        let _ = app.emit_to(frame_of(&app, &label).as_str(), "tab-meta", json!({"tab": label, "url": take_pwstr(url), "title": title, "icon": icon}));
    });
}

#[cfg(not(any(windows, feature = "phone")))]
fn send_meta(_wv: &Webview) {}

/// A click in a split view's other pane puts it in focus at once, here (before the click can ask the wallet
/// anything): what the pane left had asked is answered no. And a page's own full-screen button (a game's, a video's)
/// makes the window full screen as F11 does: the frame is told, `tab-full`.
#[cfg(all(windows, not(feature = "phone")))]
fn watch_panes(wv: &Webview) {
    use webview2_com::{ContainsFullScreenElementChangedEventHandler, FocusChangedEventHandler};
    let (w1, w2) = (wv.clone(), wv.clone());
    let _ = wv.with_webview(move |p| unsafe {
        let ctl = p.controller();
        let mut token = 0;
        let _ = ctl.add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                pane_focus(&w1);
                Ok(())
            })),
            &mut token,
        );
        let Ok(core) = ctl.CoreWebView2() else { return };
        let _ = core.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |c, _| {
                let mut on = windows::core::BOOL(0);
                if let Some(c) = c {
                    let _ = c.ContainsFullScreenElement(&mut on);
                }
                let app = w2.app_handle();
                let _ = app.emit_to(frame_of(app, w2.label()).as_str(), "tab-full", json!({"tab": w2.label(), "on": on.as_bool()}));
                Ok(())
            })),
            &mut token,
        );
    });
}

#[cfg(not(any(windows, feature = "phone")))]
fn watch_panes(_wv: &Webview) {}

#[cfg(not(feature = "phone"))]
fn pane_focus(wv: &Webview) {
    let app = wv.app_handle();
    let s = st(app);
    let (win, tab) = (wv.window().label().to_string(), wv.label().to_string());
    let left = s.win(&win, |x| {
        let in_pair = x.pair.as_ref().is_some_and(|(a, b, _)| *a == tab || *b == tab);
        let was = x.active.clone();
        if !in_pair || was.as_deref() == Some(tab.as_str()) || !was.as_ref().is_some_and(|w| x.pair.as_ref().is_some_and(|(a, b, _)| w == a || w == b)) {
            return None;
        }
        x.active = Some(tab.clone());
        was
    });
    let Some(left) = left else { return };
    *s.active.lock().unwrap() = Some(tab.clone());
    s.approvals.drop_tab(&left);
    let _ = app.emit_to(frame_of(app, &win).as_str(), "tab-focus", json!({"tab": tab}));
}

/// Whether `tab` is a split view's pane that isn't in focus (the wallet doesn't answer it).
#[cfg(not(feature = "phone"))]
pub fn pane_asleep(app: &AppHandle, tab: &str) -> bool {
    st(app).wins.lock().unwrap().values().any(|x| x.pair.as_ref().is_some_and(|(a, b, _)| a == tab || b == tab) && x.active.as_deref() != Some(tab))
}

#[cfg(feature = "phone")]
pub fn pane_asleep(_app: &AppHandle, _tab: &str) -> bool {
    false
}

/// A page's icon is found after its title: send both again when it is.
#[cfg(all(windows, not(feature = "phone")))]
fn watch_icon(wv: &Webview) {
    use webview2_com::{FaviconChangedEventHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2_15};
    use windows::core::Interface;
    let w = wv.clone();
    let _ = wv.with_webview(move |p| unsafe {
        let Ok(c) = p.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_15>()) else { return };
        let mut token = 0;
        let _ = c.add_FaviconChanged(
            &FaviconChangedEventHandler::create(Box::new(move |_, _| {
                send_meta(&w);
                Ok(())
            })),
            &mut token,
        );
    });
}

#[cfg(not(any(windows, feature = "phone")))]
fn watch_icon(_wv: &Webview) {}

/// A small picture of an inscription that is a page (HTML, an SVG that draws other inscriptions), for the wallet's NFT
/// grid. It is opened in a tab of its own, off the screen: no wallet in it, sound off, no new windows, downloads or
/// leaving the arcade's content; pictured once it has settled, (PNG, the picture kept in the frame's memory only) and
/// closed. Three at a time; about 15 s at most each. Windows only for now (WebView2's CapturePreview).
#[cfg(all(windows, not(feature = "phone")))]
#[tauri::command]
async fn nft_still(app: AppHandle, webview: Webview, id: String) -> Result<String, String> {
    use base64::Engine as _;
    use std::sync::mpsc;
    chrome_only(&webview)?;
    let id = id.trim().to_ascii_lowercase();
    if !(id.len() > 65 && id.len() < 76 && id[..64].bytes().all(|b| b.is_ascii_hexdigit()) && id.as_bytes()[64] == b'i' && id[65..].bytes().all(|b| b.is_ascii_digit())) {
        return Err("not an inscription id".into());
    }
    // Three at a time: a fourth waits.
    static BUSY: AtomicU64 = AtomicU64::new(0);
    struct Free;
    impl Drop for Free {
        fn drop(&mut self) {
            BUSY.fetch_sub(1, Ordering::AcqRel);
        }
    }
    let nap = |ms: u64| tauri::async_runtime::spawn_blocking(move || std::thread::sleep(std::time::Duration::from_millis(ms)));
    for _ in 0..150 {
        if BUSY.try_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < 3).then_some(n + 1)).is_ok() {
            break;
        }
        let _ = nap(200).await;
    }
    let _free = Free;
    let s = st(&app);
    let label = format!("still-{}", s.next_tab.fetch_add(1, Ordering::Relaxed));
    let url: tauri::Url = format!("{}/content/{id}", web3::ORIGIN).parse().map_err(|_| "bad id".to_string())?;
    let (tx, rx) = mpsc::channel::<()>();
    let tx = std::sync::Mutex::new(Some(tx));
    let b = web_data(WebviewBuilder::new(&label, WebviewUrl::External(url)))
        .incognito(true)
        .disable_drag_drop_handler()
        .on_page_load(move |_wv, p| {
            if matches!(p.event(), PageLoadEvent::Finished) {
                if let Some(t) = tx.lock().unwrap().take() {
                    let _ = t.send(());
                }
            }
        })
        .on_navigation(|u| web3::ours(u) || matches!(u.scheme(), "about" | "data" | "blob"))
        .on_download(|_, _| false)
        .on_new_window(|_, _| NewWindowResponse::Deny);
    let (w, h) = (360.0, 360.0);
    let wv = window(&app)?.add_child(b, LogicalPosition::new(-6000.0, -6000.0), LogicalSize::new(w, h)).map_err(|e| e.to_string())?;
    open_schemes(&wv);
    let close = |wv: &Webview| {
        let _ = wv.close();
    };
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
        use windows::core::Interface;
        let _ = wv.with_webview(|p| unsafe {
            if let Ok(c) = p.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_8>()) {
                let _ = c.SetIsMuted(true);
            }
        });
    }
    let loaded = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok()).await.unwrap_or(false);
    if !loaded {
        close(&wv);
        return Err("the page didn't load in time".into());
    }
    // A page can load its own content after it opens (a crate asks the arcade for its data): pictured again every
    // 1.2 s until two pictures are the same (it has settled), 12 s at most; the last one is kept.
    let started = std::time::Instant::now();
    let _ = nap(1500).await;
    let mut last: Option<Vec<u8>> = None;
    loop {
        match capture_png(&wv).await {
            Ok(png) => {
                let same = last.as_ref() == Some(&png);
                last = Some(png);
                if same || started.elapsed() > std::time::Duration::from_secs(12) {
                    break;
                }
            }
            Err(e) if last.is_none() => {
                close(&wv);
                return Err(e);
            }
            Err(_) => break,
        }
        let _ = nap(1200).await;
    }
    close(&wv);
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(last.unwrap_or_default())))
}

/// One PNG of what hidden tab `wv` shows now (WebView2 CapturePreview), 5 s at most.
#[cfg(all(windows, not(feature = "phone")))]
async fn capture_png(wv: &Webview) -> Result<Vec<u8>, String> {
    use std::sync::mpsc;
    let (ptx, prx) = mpsc::channel::<Result<Vec<u8>, String>>();
    let ptx = std::sync::Arc::new(std::sync::Mutex::new(Some(ptx)));
    let p2 = ptx.clone();
    let asked = wv.with_webview(move |p| unsafe {
        use webview2_com::{CapturePreviewCompletedHandler, Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG};
        use windows::core::Interface;
        use windows::Win32::System::Com::{IStream, STREAM_SEEK_END, STREAM_SEEK_SET};
        let fail = |e: String| {
            if let Some(t) = p2.lock().unwrap().take() {
                let _ = t.send(Err(e));
            }
        };
        let Ok(core) = p.controller().CoreWebView2() else { return fail("no page".into()) };
        let raw = windows_sys::Win32::UI::Shell::SHCreateMemStream(std::ptr::null(), 0);
        if raw.is_null() {
            return fail("no memory for the picture".into());
        }
        let stream = IStream::from_raw(raw as *mut _);
        let back = stream.clone();
        let p3 = p2.clone();
        let done = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
            let out = hr.map_err(|e| e.to_string()).and_then(|_| {
                let mut end = 0u64;
                back.Seek(0, STREAM_SEEK_END, Some(&mut end)).map_err(|e| e.to_string())?;
                if end > 8 << 20 {
                    return Err("the picture is too big".into());
                }
                back.Seek(0, STREAM_SEEK_SET, None).map_err(|e| e.to_string())?;
                let mut buf = vec![0u8; end as usize];
                let mut got = 0u32;
                back.Read(buf.as_mut_ptr() as *mut _, end as u32, Some(&mut got)).ok().map_err(|e| e.to_string())?;
                buf.truncate(got as usize);
                Ok(buf)
            });
            if let Some(t) = p3.lock().unwrap().take() {
                let _ = t.send(out);
            }
            Ok(())
        }));
        if let Err(e) = core.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &done) {
            fail(e.to_string());
        }
    });
    if let Err(e) = asked {
        return Err(e.to_string());
    }
    let got = tauri::async_runtime::spawn_blocking(move || prx.recv_timeout(std::time::Duration::from_secs(5))).await;
    drop(ptx);
    match got {
        Ok(Ok(Ok(png))) if !png.is_empty() => Ok(png),
        Ok(Ok(Err(e))) => Err(e),
        _ => Err("no picture was taken in time".into()),
    }
}

#[cfg(not(all(windows, not(feature = "phone"))))]
#[tauri::command]
async fn nft_still(_id: String) -> Result<String, String> {
    Err("small pictures of pages are made on Windows only for now".into())
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn tab_new(app: AppHandle, webview: Webview, url: String, private: Option<bool>) -> Result<String, String> {
    chrome_only(&webview)?;
    let url = parse_url(&url)?;
    let s = st(&app);
    let w = webview.window();
    let win = w.label().to_string();
    let label = format!("tab-{}", s.next_tab.fetch_add(1, Ordering::Relaxed));
    let private = private.unwrap_or(false);
    let (a1, a2, a3, a4) = (app.clone(), app.clone(), app.clone(), app.clone());
    let l1 = label.clone();
    let l2 = label.clone();
    let l3 = label.clone();
    let b = web_data(WebviewBuilder::new(&label, WebviewUrl::External(url)))
        .initialization_script(web3::local(&provider::script_for(&label)))
        .incognito(private)
        // (Files dropped on a page are the page's: without this the window takes them.)
        .disable_drag_drop_handler()
        .on_page_load(move |wv, p| {
            let loading = matches!(p.event(), PageLoadEvent::Started);
            if loading {
                provider::page_started(wv.label(), p.url());
                leave_page(&a1, wv.label());
            }
            let _ = a1.emit_to(frame_of(&a1, wv.label()).as_str(), "tab-load", json!({"tab": wv.label(), "url": p.url().to_string(), "loading": loading}));
            if !loading {
                send_meta(&wv);
            }
        })
        .on_document_title_changed(|wv, _title| send_meta(&wv))
        .on_navigation(move |u| {
            // Plain http on the internet goes over https (the address bar's lock means it).
            if u.scheme() == "http" && !u.host_str().is_some_and(|h| h == "localhost" || h.ends_with(".localhost") || h == "127.0.0.1") {
                let mut to = u.clone();
                if to.set_scheme("https").is_ok() {
                    if let Some(wv) = a2.get_webview(&l1) {
                        let _ = wv.navigate(to);
                    }
                }
                return false;
            }
            // (file: pages the user opened, File â†’ Open file; WebView2 itself keeps internet pages from linking to files.)
            matches!(u.scheme(), "https" | "http" | "about" | "data" | "blob" | "file") || web3::ours(u)
        })
        .on_download(move |_wv, ev| {
            match ev {
                DownloadEvent::Requested { url, destination } => {
                    let dir = a3.path().download_dir().unwrap_or_else(|_| std::env::temp_dir());
                    let name = destination.file_name().map(|n| n.to_os_string()).unwrap_or_else(|| "download".into());
                    *destination = dir.join(name);
                    let _ = a3.emit_to(frame_of(&a3, &l2).as_str(), "download", json!({"tab": l2, "url": url.to_string(), "path": destination.to_string_lossy(), "state": "started"}));
                }
                DownloadEvent::Finished { url, path, success } => {
                    let _ = a3.emit_to(frame_of(&a3, &l2).as_str(), "download", json!({"tab": l2, "url": url.to_string(), "path": path.map(|p| p.to_string_lossy().to_string()), "state": if success { "done" } else { "failed" }}));
                }
                _ => {}
            }
            true
        })
        .on_new_window(move |u, _features| {
            // Links that open a new window open a new tab beside this one.
            let _ = a4.emit_to(frame_of(&a4, &l3).as_str(), "open-tab", json!({"url": u.to_string(), "from": l3}));
            NewWindowResponse::Deny
        });
    let l = s.win(&win, |x| x.layout);
    watch::step("tab: making");
    open_schemes(&w.add_child(b, LogicalPosition::new(0.0, l.top), LogicalSize::new(100.0, 100.0)).map_err(|e| e.to_string())?);
    watch::step("tab: made");
    if let Some(wv) = app.get_webview(&label) {
        watch_icon(&wv);
        watch_panes(&wv);
    }
    s.tabs.lock().unwrap().push(label.clone());
    if private {
        s.private_tabs.lock().unwrap().insert(label.clone());
    }
    s.win(&win, |x| {
        x.pop_stale = true;
        x.sheet_stale = true;
        x.active = Some(label.clone());
    });
    *s.active.lock().unwrap() = Some(label.clone());
    relayout(&app, &win);
    Ok(label)
}

#[cfg(not(feature = "phone"))]
fn tab(app: &AppHandle, label: &str) -> Result<Webview, String> {
    if !label.starts_with("tab-") {
        return Err("no such tab".into());
    }
    app.get_webview(label).ok_or_else(|| "no such tab".into())
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
fn tab_show(app: AppHandle, webview: Webview, tab: String, pair: Option<Value>) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let win = webview.window().label().to_string();
    // A tab with no page yet (the start page, drawn by the frame) shows no webview; nor does one in another window.
    let mine = |t: &str| s.tabs.lock().unwrap().iter().any(|x| x == t) && app.get_webview(t).is_some_and(|w| w.window().label() == win);
    let known = mine(&tab);
    // Split view: both tabs this window's, with pages, and the one shown is one of them.
    let pair = pair.and_then(|p| {
        let (a, b) = (p["left"].as_str()?.to_string(), p["right"].as_str()?.to_string());
        (a != b && mine(&a) && mine(&b) && (tab == a || tab == b)).then(|| (a, b, p["ratio"].as_f64().unwrap_or(0.5).clamp(0.2, 0.8)))
    });
    let was = s.win(&win, |x| {
        let was = x.active.clone();
        x.active = known.then_some(tab.clone());
        // (The frame says the split with every show of one of its tabs: none, no split.)
        x.pair = pair.clone();
        was
    });
    // The pane left: what it asked the wallet is answered no (only the pane in focus may ask).
    if let Some(w) = was.filter(|w| *w != tab && pair.as_ref().is_some_and(|(a, b, _)| w == a || w == b)) {
        s.approvals.drop_tab(&w);
    }
    *s.active.lock().unwrap() = known.then_some(tab.clone());
    relayout(&app, &win);
    // The keyboard goes where the user looks: the page, or the frame's start page.
    let to = if known { app.get_webview(&tab) } else { Some(webview.clone()) };
    if let Some(wv) = to {
        let _ = wv.set_focus();
    }
    Ok(())
}

/// Split view's divider dragged: the left pane's share of the width.
#[cfg(not(feature = "phone"))]
#[tauri::command]
fn tab_ratio(app: AppHandle, webview: Webview, ratio: f64) -> Result<(), String> {
    chrome_only(&webview)?;
    let win = webview.window().label().to_string();
    st(&app).win(&win, |x| {
        if let Some(p) = x.pair.as_mut() {
            p.2 = ratio.clamp(0.2, 0.8);
        }
    });
    relayout(&app, &win);
    Ok(())
}

/// A tab's sound off or on. (async: it waits for the page's own thread, the main one.)
#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn tab_mute(app: AppHandle, webview: Webview, tab: String, on: bool) -> Result<(), String> {
    chrome_only(&webview)?;
    let wv = self::tab(&app, &tab)?;
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
        use windows::core::Interface;
        let (tx, rx) = std::sync::mpsc::channel();
        wv.with_webview(move |p| unsafe {
            let r = p.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_8>()).and_then(|c| c.SetIsMuted(on));
            let _ = tx.send(r.map_err(|e| e.to_string()));
        })
        .map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(3)).map_err(|_| "the page didn't answer".to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (wv, on);
        Err("muting a tab is on Windows only for now".into())
    }
}

/// The window full screen (F11, or a page's own full-screen button): the frame hides its own parts itself.
#[cfg(not(feature = "phone"))]
#[tauri::command]
fn win_full(webview: Webview, on: bool) -> Result<(), String> {
    chrome_only(&webview)?;
    webview.window().set_fullscreen(on).map_err(|e| e.to_string())
}

/// F10 in full screen: the frame's bar drops down over the page, which keeps its size. The frame (under the pages) is
/// raised over them and cut to the bar's strip, `h` high; `h` 0 puts it back under them, whole.
#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn frame_over(webview: Webview, h: f64) -> Result<(), String> {
    chrome_only(&webview)?;
    #[cfg(windows)]
    {
        let scale = webview.window().scale_factor().unwrap_or(1.0);
        let (tx, rx) = std::sync::mpsc::channel();
        webview
            .with_webview(move |p| unsafe {
                use windows_sys::Win32::Foundation::RECT;
                use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                let mut hw = windows::Win32::Foundation::HWND::default();
                let r = p.controller().ParentWindow(&mut hw).map_err(|e| e.to_string()).and_then(|_| {
                    let hwnd = hw.0 as windows_sys::Win32::Foundation::HWND;
                    // (Only the frame's own holder inside the window: cutting the window itself would cut the browser.)
                    if hwnd.is_null() || GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD == 0 {
                        return Err("the frame has no holder of its own".to_string());
                    }
                    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                    if h > 0.0 {
                        let mut rc: RECT = std::mem::zeroed();
                        GetClientRect(hwnd, &mut rc);
                        SetWindowRgn(hwnd, CreateRectRgn(0, 0, rc.right, (h * scale).ceil() as i32), 1);
                        SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, flags);
                    } else {
                        SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
                        SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags);
                    }
                    Ok(())
                });
                let _ = tx.send(r);
            })
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(3)).map_err(|_| "the frame didn't answer".to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = h;
        Err("the bar over the page is on Windows only for now".into())
    }
}

/// Show the frame's open menu above the page, at (x, y) with size (w, h) in the window. The layer is a webview of the
/// frame's own (ui/pop.html) made after every tab, so it sits on top; the page underneath stays as it is.
#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn pop_show(app: AppHandle, webview: Webview, x: f64, y: f64, w: f64, h: f64, typing: Option<bool>, gen: Option<u64>, quiet: Option<bool>) -> Result<Option<String>, String> {
    // (quiet: a notice, the keyboard stays where it is: the full-screen note over a game.)
    let q = quiet == Some(true);
    QUIET.store(q, Ordering::Relaxed);
    layer_show(&app, &webview, false, (x, y, w, h), typing == Some(true) || q, gen)
}

/// Show the approval sheets over the top right of the page (ui/sheet.html), as the menus are: the page keeps its width.
#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn sheet_show(app: AppHandle, webview: Webview, x: f64, y: f64, w: f64, h: f64, gen: Option<u64>) -> Result<Option<String>, String> {
    layer_show(&app, &webview, true, (x, y, w, h), false, gen)
}

/// The layer (menus', or the sheets'), made if it isn't there or a tab made since sits above it, and whether it was made
/// now. Called with POP_ONE held.
#[cfg(not(feature = "phone"))]
fn layer_ready(app: &AppHandle, webview: &Webview, sheet: bool, (x, y, w, h): (f64, f64, f64, f64), focus: bool) -> Result<(Webview, bool), String> {
    let s = st(app);
    let win = webview.window().label().to_string();
    let (stale, current) = s.win(&win, |x| {
        let (l, st, _) = x.layer(sheet);
        (std::mem::take(st), l.clone())
    });
    let current = current.and_then(|l| app.get_webview(&l));
    if let (Some(wv), false) = (&current, stale) {
        return Ok((wv.clone(), false));
    }
    if let Some(old) = current {
        let _ = old.close();
    }
    let (kind, page) = if sheet { ("sheet", "sheet.html") } else { ("pop", "pop.html") };
    let label = format!("{kind}-{}", s.next_tab.fetch_add(1, Ordering::Relaxed));
    // (It answers its own window's frame only: ?c=<frame>.)
    let b = web_data(WebviewBuilder::new(&label, WebviewUrl::App(format!("{page}?c={}", webview.label()).into()))).focused(focus);
    // (The sheets' layer is see-through around their rounded corners: only the sheets show over the page.)
    let b = if sheet { b.transparent(true).background_color(tauri::window::Color(0, 0, 0, 0)) } else { b };
    watch::step(if sheet { "sheets: making" } else { "menu layer: making" });
    let wv = webview.window().add_child(b, LogicalPosition::new(x, y), LogicalSize::new(w, h)).map_err(|e| e.to_string())?;
    watch::step("layer: made");
    open_schemes(&wv);
    s.win(&win, |x| *x.layer(sheet).0 = Some(label));
    Ok((wv, true))
}

/// The menu layer made ahead, hidden: with the window, and after a tab opened. Making a web view holds the window still for
/// a moment, so it isn't left for the first letter typed in the address bar.
#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn pop_make(app: AppHandle, webview: Webview) -> Result<(), String> {
    chrome_only(&webview)?;
    let _one = POP_ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (wv, made) = layer_ready(&app, &webview, false, (0.0, 0.0, 1.0, 1.0), false)?;
    if made {
        let _ = wv.hide();
    }
    Ok(())
}

#[cfg(not(feature = "phone"))]
fn layer_show(app: &AppHandle, webview: &Webview, sheet: bool, (x, y, w, h): (f64, f64, f64, f64), typing: bool, gen: Option<u64>) -> Result<Option<String>, String> {
    chrome_only(webview)?;
    // One show or hide at a time: they come in parallel (the address bar's suggestions at each key), and a show let
    // through by the check below could otherwise size or show the layer after a newer show or hide (a list a letter
    // older left a box too big; a show after the pick put the list back).
    let _one = POP_ONE.lock().unwrap_or_else(|e| e.into_inner());
    let s = st(app);
    let win = webview.window().label().to_string();
    // A show the frame has since hidden (or shown again) is dropped: the layer would stay up with nothing to close it.
    if gen.is_some_and(|g| !s.win(&win, |x| newest_in(x.layer(sheet).2, g))) {
        return Ok(None);
    }
    let (wv, made) = layer_ready(app, webview, sheet, (x, y, w, h), !typing)?;
    // Shown first, then placed and sized: a hidden layer kept the size it last had (the address bar's suggestions'),
    // so a menu after them showed in a box too big, or too small, for it.
    let _ = wv.show();
    let _ = wv.set_position(LogicalPosition::new(x, y));
    let _ = wv.set_size(LogicalSize::new(w.max(40.0), h.max(30.0)));
    if sheet {
        // (The sheets take the keyboard when they come up, for the wallet's password; not at each redraw.)
        if made {
            let _ = wv.set_focus();
        }
    } else if !typing {
        let _ = wv.set_focus();
    } else if made && !QUIET.load(Ordering::Relaxed) {
        let _ = webview.set_focus();
    }
    Ok(Some(wv.label().to_string()))
}

/// The menu layer's latest show was a notice (pop_show quiet): nothing takes the keyboard.
#[cfg(not(feature = "phone"))]
static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The menu layers' shows and hides, one at a time (pop_show, pop_hide). Never waited for on the window's own thread: a
/// show that makes the layer holds it while that thread makes the web view, and both would wait for good. So every
/// command that takes it is `async` (Tauri runs the others on the window's thread).
#[cfg(not(feature = "phone"))]
static POP_ONE: Mutex<()> = Mutex::new(());

fn newest_in(at: &mut u64, g: u64) -> bool {
    if g < *at {
        return false;
    }
    *at = g;
    true
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn pop_hide(app: AppHandle, webview: Webview, gen: Option<u64>) -> Result<(), String> {
    layer_hide(&app, &webview, false, gen)
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn sheet_hide(app: AppHandle, webview: Webview, gen: Option<u64>) -> Result<(), String> {
    layer_hide(&app, &webview, true, gen)
}

#[cfg(not(feature = "phone"))]
fn layer_hide(app: &AppHandle, webview: &Webview, sheet: bool, gen: Option<u64>) -> Result<(), String> {
    chrome_only(webview)?;
    let _one = POP_ONE.lock().unwrap_or_else(|e| e.into_inner());
    let s = st(app);
    let win = webview.window().label().to_string();
    let pop = s.win(&win, |x| {
        let (l, _, g0) = x.layer(sheet);
        if let Some(g) = gen {
            newest_in(g0, g);
        }
        l.clone()
    });
    watch::step("layer: hiding");
    if let Some(wv) = pop.and_then(|l| app.get_webview(&l)) {
        let _ = wv.hide();
    }
    Ok(())
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
// (Not on the window's own thread: a web view may be being made on it.)
async fn tab_close(app: AppHandle, webview: Webview, tab: String) -> Result<(), String> {
    chrome_only(&webview)?;
    let win = webview.window().label().to_string();
    watch::step("tab: closing");
    forget_tab(&app, &tab);
    if let Ok(wv) = self::tab(&app, &tab) {
        let _ = wv.close();
    }
    relayout(&app, &win);
    Ok(())
}

/// What the engine keeps about a tab, gone (the tab closed, or its window did).
#[cfg(not(feature = "phone"))]
fn forget_tab(app: &AppHandle, tab: &str) {
    let s = st(app);
    s.tabs.lock().unwrap().retain(|t| t != tab);
    s.private_tabs.lock().unwrap().remove(tab);
    s.approvals.drop_tab(tab);
    provider::tab_closed(tab);
    rooms::tab_gone(tab);
    leave_page(app, tab);
    if s.active.lock().unwrap().as_deref() == Some(tab) {
        *s.active.lock().unwrap() = None;
    }
    for w in s.wins.lock().unwrap().values_mut() {
        if w.active.as_deref() == Some(tab) {
            w.active = None;
        }
        if w.pair.as_ref().is_some_and(|(a, b, _)| a == tab || b == tab) {
            w.pair = None;
        }
    }
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
fn tab_go(app: AppHandle, webview: Webview, tab: String, url: String) -> Result<(), String> {
    chrome_only(&webview)?;
    let wv = self::tab(&app, &tab)?;
    wv.navigate(parse_url(&url)?).map_err(|e| e.to_string())
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
fn tab_do(app: AppHandle, webview: Webview, tab: String, what: String) -> Result<(), String> {
    chrome_only(&webview)?;
    let wv = self::tab(&app, &tab)?;
    let js = match what.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        "reload" => "location.reload()",
        "stop" => "window.stop()",
        "print" => "window.print()",
        // (Full screen left with F11 while the page had its own: it leaves that too.)
        "exitfull" => "document.fullscreenElement && document.exitFullscreen()",
        "devtools" => {
            devdock::open(&wv);
            return Ok(());
        }
        _ => return Err("unknown".into()),
    };
    wv.eval(js).map_err(|e| e.to_string())
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
fn tab_zoom(app: AppHandle, webview: Webview, tab: String, zoom: f64) -> Result<(), String> {
    chrome_only(&webview)?;
    self::tab(&app, &tab)?.set_zoom(zoom.clamp(0.25, 5.0)).map_err(|e| e.to_string())
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
fn tab_find(app: AppHandle, webview: Webview, tab: String, text: String, back: bool) -> Result<(), String> {
    chrome_only(&webview)?;
    let js = format!("window.find({}, false, {}, true)", serde_json::to_string(&text).unwrap_or_default(), back);
    self::tab(&app, &tab)?.eval(&js).map_err(|e| e.to_string())
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
fn layout(app: AppHandle, webview: Webview, top: f64, right: f64, left: Option<f64>, bottom: Option<f64>, overlay: Option<bool>) -> Result<(), String> {
    chrome_only(&webview)?;
    let win = webview.window().label().to_string();
    st(&app).win(&win, |x| x.layout = Layout { top, left: left.unwrap_or(0.0).max(0.0), right, bottom: bottom.unwrap_or(0.0), overlay: overlay.unwrap_or(false) });
    relayout(&app, &win);
    Ok(())
}

#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn save_as(app: AppHandle, webview: Webview, tab: String, title: String) -> Result<(), String> {
    chrome_only(&webview)?;
    use tauri_plugin_dialog::DialogExt;
    let name: String = title.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).take(80).collect();
    let name = if name.trim().is_empty() { "page".to_string() } else { name };
    let picked = app.dialog().file().set_file_name(format!("{name}.html")).add_filter("Web page, HTML only", &["html", "htm"]).blocking_save_file();
    let Some(p) = picked.and_then(|f| f.into_path().ok()) else { return Ok(()) };
    let nonce = format!("{:x}{:x}", rand::random::<u64>(), rand::random::<u64>());
    st(&app).saves.put(&tab, &nonce, p);
    let js = format!(
        "fetch('{w}/_save',{{method:'POST',headers:{{'Content-Type':'text/plain'}},body:JSON.stringify({{nonce:{n},html:'<!DOCTYPE html>\\n'+document.documentElement.outerHTML}})}})",
        n = serde_json::to_string(&nonce).unwrap_or_default(),
        w = web3::WALLET
    );
    self::tab(&app, &tab)?.eval(&js).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- stores

// ---------------------------------------------------------------- windows

/// A browser window: its frame (the browser's own page, index.html) fills it, and its tabs go in the page area.
/// "main" is the first; "win-N" are made when a tab is dragged out of the tab line.
#[cfg(not(feature = "phone"))]
fn frame_window(app: &AppHandle, label: &str, page: &str, place: Option<(f64, f64, f64, f64)>) -> tauri::Result<Window> {
    let b = tauri::window::WindowBuilder::new(app, label).title("Arcade Browser").min_inner_size(720.0, 480.0)
        // No title bar: the tab strip is the title bar (logo, tabs, the window's buttons; drag it to move).
        .decorations(false)
        .shadow(true);
    let b = match place {
        Some((x, y, w, h)) => b.position(x, y).inner_size(w, h),
        None => b.inner_size(1320.0, 860.0),
    };
    let w = b.build()?;
    let size = w.inner_size()?.to_logical::<f64>(w.scale_factor()?);
    open_schemes(&w.add_child(web_data(WebviewBuilder::new(frame_of_window(label), WebviewUrl::App(page.into()))).auto_resize(), LogicalPosition::new(0.0, 0.0), size)?);
    let h = app.clone();
    let me = label.to_string();
    w.on_window_event(move |e| {
        if let WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } = e {
            relayout(&h, &me);
        }
        if let WindowEvent::Moved(_) = e {
            told_moved(&h);
            devdock::place(&h, &me);
        }
        if me == "main" {
            background::on_window(&h, e);
            // The first window closed for good (not kept in the background): the other windows close with it.
            if let WindowEvent::Destroyed = e {
                h.exit(0);
            }
            return;
        }
        match e {
            // Closed by the user: its tabs aren't opened again at the next start.
            WindowEvent::CloseRequested { .. } => {
                let _ = std::fs::remove_file(st(&h).dir.join(format!("session-{}.json", me.trim_start_matches("win-"))));
            }
            WindowEvent::Destroyed => {
                let gone: Vec<String> = st(&h).tabs.lock().unwrap().iter().filter(|t| h.get_webview(t).is_none_or(|w| w.window().label() == me)).cloned().collect();
                for t in gone {
                    forget_tab(&h, &t);
                }
                st(&h).wins.lock().unwrap().remove(&me);
            }
            _ => {}
        }
    });
    Ok(w)
}

/// Moves the window by the tab line's empty space, the way the system moves any window by its title bar: it snaps to
/// a side or the top of the screen (Windows, and Linux desktops that snap), goes to any screen, and a maximised
/// window dragged comes back to its own size. Pressed on the tab line, while the button is still held.
#[cfg(not(feature = "phone"))]
#[tauri::command]
fn win_drag(app: AppHandle, webview: Webview, tab: Option<String>, info: Option<Value>) -> Result<(), String> {
    chrome_only(&webview)?;
    // (The only tab of a window, dragged by the tab: let go over another window's top, it joins that window's tabs.)
    let carry = tab.zip(info).filter(|(t, _)| self::tab(&app, t).is_ok());
    native_drag(&app, &webview.window(), carry);
    Ok(())
}

/// The window moves by the system's own move; with `carry` (its only tab, and what its frame knew of it), let go over
/// the top of another of the browser's windows (its tabs and address bar), the tab joins that window (tab_drop).
#[cfg(not(feature = "phone"))]
fn native_drag(app: &AppHandle, w: &Window, carry: Option<(String, Value)>) {
    #[cfg(windows)]
    {
        let Ok(h) = w.hwnd() else { return };
        let h = h.0 as isize;
        let (a, from) = (app.clone(), w.label().to_string());
        let then: Option<Box<dyn FnOnce() + Send>> = carry.map(|(t, i)| Box::new(move || tab_drop(&a, &from, t, i)) as Box<dyn FnOnce() + Send>);
        let _ = w.run_on_main_thread(move || drag_now(h, then));
    }
    #[cfg(not(windows))]
    {
        // (Linux: the desktop's own move gives no word of the let-go, so a tab isn't dropped into another window yet.)
        let _ = (app, carry);
        let _ = w.start_dragging();
    }
}

/// A window's only tab, let go with the pointer over the top of another of the browser's windows: its page moves into
/// that window as it is (nothing reloads), placed in the tab line where it was let go, and the window it came from
/// closes (or, the first window, keeps a new tab).
#[cfg(not(feature = "phone"))]
fn tab_drop(app: &AppHandle, from: &str, tab: String, info: Value) {
    let Ok(p) = app.cursor_position() else { return };
    let s = st(app);
    for (label, w) in app.windows() {
        if label == from || !(label == "main" || label.starts_with("win-")) || !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false) {
            continue;
        }
        let (Ok(at), Ok(size)) = (w.inner_position(), w.inner_size()) else { continue };
        let scale = w.scale_factor().unwrap_or(1.0);
        let top = s.win(&label, |x| x.layout.top) * scale;
        let (x, y) = (p.x - at.x as f64, p.y - at.y as f64);
        if x < 0.0 || y < 0.0 || x > size.width as f64 || y > top {
            continue;
        }
        let Ok(wv) = self::tab(app, &tab) else { return };
        if wv.reparent(&w).is_err() {
            return;
        }
        s.win(from, |x| {
            if x.active.as_deref() == Some(tab.as_str()) {
                x.active = None;
            }
        });
        // (The tab's page is now the newest child of that window: its menu and sheet layers are made again above it.)
        s.win(&label, |x| {
            x.active = Some(tab.clone());
            x.pop_stale = true;
            x.sheet_stale = true;
        });
        relayout(app, from);
        relayout(app, &label);
        let _ = w.set_focus();
        let _ = wv.set_focus();
        let _ = app.emit_to(frame_of_window(&label).as_str(), "tab-dropped", json!({"tab": tab, "info": info, "x": x / scale}));
        // A window just torn off whose frame hasn't taken the tab yet closes at once; otherwise its frame lets it go.
        let src = frame_of_window(from);
        if ADOPT.lock().unwrap().get_or_insert_with(HashMap::new).remove(&src).is_some() {
            if let Some(sw) = app.get_window(from) {
                let _ = sw.close();
            }
        } else {
            let _ = app.emit_to(src.as_str(), "tab-left", json!({"tab": tab}));
        }
        return;
    }
}

/// The main mouse button held now (the physical button: the right one when the buttons are swapped).
#[cfg(windows)]
fn button_held() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    unsafe {
        let k = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        (GetAsyncKeyState(k as i32) as u16 & 0x8000) != 0
    }
}

/// Windows' own move, as if the title bar were pressed: the window follows the pointer until the button is let go,
/// and snaps. Started only while the button is held; let go before Windows starts it, it would carry the window on
/// the pointer until the next click, so the let-go is passed on to the window too (it ends the move at once).
#[cfg(windows)]
fn drag_now(h: isize, then: Option<Box<dyn FnOnce() + Send>>) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, PostMessageW, HTCAPTION, WM_LBUTTONUP, WM_NCLBUTTONDOWN};
    if !button_held() {
        return;
    }
    let mut p = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut p);
    }
    let at = (((p.y as u16 as u32) << 16) | (p.x as u16 as u32)) as isize;
    unsafe {
        ReleaseCapture();
        PostMessageW(h as _, WM_NCLBUTTONDOWN, HTCAPTION as usize, at);
    }
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        while button_held() && started.elapsed() < std::time::Duration::from_secs(900) {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        unsafe {
            PostMessageW(h as _, WM_LBUTTONUP, 0, at);
        }
        // (Once the move has ended where it was let go.)
        if let Some(f) = then {
            std::thread::sleep(std::time::Duration::from_millis(60));
            f();
        }
    });
}

/// What a new window's frame opens with: the tab dragged into it, and what the old frame knew of it.
#[cfg(not(feature = "phone"))]
static ADOPT: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);

/// A tab dragged out of the tab line: a new window under the pointer, as big as the one it came from, and the tab's
/// page moved into it as it is (nothing reloads). With `drag`, the new window then follows the pointer while the
/// button is held, as the old one would. Gives the new window's frame.
#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn win_detach(app: AppHandle, webview: Webview, tab: Option<String>, info: Value, drag: Option<bool>) -> Result<String, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let from = webview.window();
    let moving = match &tab {
        Some(t) => Some(self::tab(&app, t)?),
        None => None,
    };
    let label = format!("win-{}", s.next_tab.fetch_add(1, Ordering::Relaxed));
    let scale = from.scale_factor().unwrap_or(1.0);
    let (w, h) = match from.inner_size() {
        Ok(z) if !from.is_maximized().unwrap_or(false) => {
            let z = z.to_logical::<f64>(scale);
            (z.width, z.height)
        }
        _ => (1320.0, 860.0),
    };
    let (x, y) = app.cursor_position().map(|p| (p.x / scale - 150.0, p.y / scale - 18.0)).unwrap_or((120.0, 120.0));
    ADOPT.lock().unwrap().get_or_insert_with(HashMap::new).insert(frame_of_window(&label), json!({"tab": tab, "info": info}));
    let page = format!("index.html?w={}", label.trim_start_matches("win-"));
    let win = match frame_window(&app, &label, &page, Some((x, y, w, h))) {
        Ok(w) => w,
        Err(e) => {
            ADOPT.lock().unwrap().get_or_insert_with(HashMap::new).remove(&frame_of_window(&label));
            return Err(e.to_string());
        }
    };
    let carried = tab.clone().map(|t| (t, info.clone()));
    if let (Some(wv), Some(t)) = (moving, tab) {
        wv.reparent(&win).map_err(|e| e.to_string())?;
        let old = from.label().to_string();
        let lay = s.win(&old, |x| {
            if x.active.as_deref() == Some(t.as_str()) {
                x.active = None;
            }
            x.layout
        });
        s.win(&label, |x| {
            x.active = Some(t.clone());
            x.layout = Layout { left: 0.0, right: 0.0, overlay: false, ..lay };
        });
        relayout(&app, &old);
        relayout(&app, &label);
        let _ = wv.set_focus();
    }
    if drag == Some(true) {
        native_drag(&app, &win, carried);
    }
    Ok(frame_of_window(&label))
}

/// The tab a new window's frame opens with (win_detach), once.
#[cfg(not(feature = "phone"))]
#[tauri::command]
fn win_adopted(webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    Ok(ADOPT.lock().unwrap().get_or_insert_with(HashMap::new).remove(webview.label()).unwrap_or(Value::Null))
}

/// The tabs of other windows the browser was closed with (session-N): opened again in the first window, once.
#[cfg(not(feature = "phone"))]
#[tauri::command]
fn sessions_left(app: AppHandle, webview: Webview) -> Result<Vec<Value>, String> {
    chrome_only(&webview)?;
    if webview.label() != "chrome" {
        return Ok(Vec::new());
    }
    let dir = st(&app).dir.clone();
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(n) = name.strip_prefix("session-").and_then(|n| n.strip_suffix(".json")) else { continue };
        if !store_ok(&format!("session-{n}")) || app.get_window(&format!("win-{n}")).is_some() {
            continue;
        }
        let v = read_store(&dir, &format!("session-{n}"));
        out.extend(v["tabs"].as_array().cloned().unwrap_or_default());
        let _ = std::fs::remove_file(e.path());
    }
    Ok(out)
}

/// File â†’ Open file: a page on this computer (HTML, SVG, text, a picture), as a file:/// address for a tab.
#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn open_file(app: AppHandle, webview: Webview) -> Result<Option<String>, String> {
    chrome_only(&webview)?;
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .add_filter("Web pages", &["html", "htm", "xhtml", "svg"])
        .add_filter("Text and pictures", &["txt", "json", "md", "png", "jpg", "jpeg", "gif", "webp"])
        .add_filter("All files", &["*"])
        .blocking_pick_file();
    let Some(p) = picked.and_then(|f| f.into_path().ok()) else { return Ok(None) };
    tauri::Url::from_file_path(&p).map(|u| Some(u.to_string())).map_err(|_| "that file can't be opened".into())
}

/// File â€º Open as on-chain page (test): an HTML file on this computer, served as if it were inscribed (testpage.rs).
#[cfg(not(feature = "phone"))]
#[tauri::command]
async fn open_test_page(app: AppHandle, webview: Webview) -> Result<Option<String>, String> {
    chrome_only(&webview)?;
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog().file().set_title("Open as on-chain page (test)").add_filter("Web page", &["html", "htm"]).blocking_pick_file();
    let Some(p) = picked.and_then(|f| f.into_path().ok()) else { return Ok(None) };
    testpage::open(&p).map(|path| Some(format!("{}{path}", web3::ORIGIN)))
}

#[tauri::command]
fn store_get(app: AppHandle, webview: Webview, name: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    if !store_ok(&name) {
        return Err("unknown store".into());
    }
    Ok(read_store(&st(&app).dir, &name))
}

#[tauri::command]
fn store_put(app: AppHandle, webview: Webview, name: String, mut value: Value) -> Result<(), String> {
    chrome_only(&webview)?;
    if !store_ok(&name) {
        return Err("unknown store".into());
    }
    let s = st(&app);
    if name == "history" && s.active.lock().unwrap().as_ref().is_some_and(|a| s.private_tabs.lock().unwrap().contains(a)) {
        // A private tab leaves no history; what is there can still be cleared while one is in front.
        let newest = |v: &Value| v.as_array().into_iter().flatten().filter_map(|h| h["at"].as_u64()).max().unwrap_or(0);
        if newest(&value) > newest(&read_store(&s.dir, &name)) {
            return Ok(());
        }
    }
    if name == "settings" {
        // The frame sends back all it read at start: what the engine has written since stays.
        let now = read_store(&s.dir, "settings");
        if let Some(v) = value.as_object_mut() {
            for k in OURS {
                match now.get(k) {
                    Some(x) => v.insert((*k).into(), x.clone()),
                    None => v.remove(*k),
                };
            }
        }
    }
    write_store(&s.dir, &name, &value)
}

/// The settings only the engine writes (wallet_set_tag, wallet_claim_tag, mesh_set_peers).
const OURS: &[&str] = &["tag", "tag_chain", "tag_txid", "peers", "dev_arcade"];

// ---------------------------------------------------------------- mesh

#[tauri::command]
fn mesh_status(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let mut v = serde_json::to_value(s.mesh.status()).map_err(|e| e.to_string())?;
    v["id"] = json!(s.mesh.id());
    v["peers"] = json!(*s.mesh.extra.lock().unwrap());
    v["jobs"] = s.jobs.summary();
    v["use_local"] = json!(s.mesh.use_local.load(std::sync::atomic::Ordering::Relaxed));
    v["dev_arcade"] = read_store(&s.dir, "settings")["dev_arcade"].clone();
    v["dev_now"] = json!(s.mesh.only);
    v["node_wallet"] = nodewallet::saved(&nodewallet::main_of(&s.dir));
    v["arcade_id"] = arcadeid::state(&s.dir, &s.mesh.id());
    Ok(v)
}

/// "Run in background" (the frame keeps the choice in its settings).
#[cfg(not(feature = "phone"))]
#[tauri::command]
fn background_set(app: AppHandle, webview: Webview, on: bool) -> Result<(), String> {
    chrome_only(&webview)?;
    background::set(&app, on)
}

/// Whether this is the default browser; with `ask`, Windows' page for choosing it is opened.
#[cfg(not(feature = "phone"))]
#[tauri::command]
fn default_browser(webview: Webview, ask: bool) -> Result<bool, String> {
    chrome_only(&webview)?;
    default::default(ask)
}

/// The links another program started the browser with; later ones come as "open-tab".
#[cfg(not(feature = "phone"))]
#[tauri::command]
fn links_take(app: AppHandle, webview: Webview) -> Result<Vec<String>, String> {
    chrome_only(&webview)?;
    Ok(app.state::<default::Links>().take())
}

/// Settings › Relay: what this browser has passed on for others, and whether others can reach it.
#[tauri::command]
fn relay_state(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    Ok(relay::start(&s.dir, s.mesh.clone()).state())
}

/// Settings › Relay: on or off, on a phone whether it may relay on mobile data, and whether it opens its port on the
/// home router (UPnP).
#[tauri::command]
fn relay_set(app: AppHandle, webview: Webview, on: Option<bool>, unlimited: Option<bool>, router: Option<bool>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let r = relay::start(&s.dir, s.mesh.clone());
    r.set(on, unlimited, router);
    Ok(r.state())
}

/// The phone's shell: whether the network now is metered (mobile data), so the relay holds off unless it may.
#[cfg_attr(not(feature = "phone"), allow(dead_code))]
pub(crate) fn relay_net(app: &AppHandle, metered: bool) {
    let s = st(app);
    relay::start(&s.dir, s.mesh.clone()).set_metered(metered);
}

/// Use the arcade on this computer first, or not (the frame keeps the choice in its settings); links again.
#[tauri::command]
fn mesh_set_local(app: AppHandle, webview: Webview, on: bool) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    s.mesh.use_local.store(on, std::sync::atomic::Ordering::Relaxed);
    s.mesh.redial();
    Ok(())
}

/// Developer: link to this one arcade only (host:port or wss://host/mesh), from the next start; empty: the mesh as usual.
#[tauri::command]
fn mesh_set_dev(app: AppHandle, webview: Webview, at: String) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let at = at.trim().to_string();
    if !at.is_empty() && (at.len() > 200 || at.chars().any(|c| c.is_whitespace() || c.is_control()) || !(at.starts_with("wss://") || at.rsplit_once(':').is_some_and(|(h, p)| !h.is_empty() && p.parse::<u16>().is_ok()))) {
        return Err("an arcade's mesh address: host:port (127.0.0.1:8421) or wss://host/mesh".into());
    }
    let mut set = read_store(&s.dir, "settings");
    if !set.is_object() {
        set = json!({});
    }
    set["dev_arcade"] = if at.is_empty() { Value::Null } else { json!(at) };
    write_store(&s.dir, "settings", &set)
}

/// While the node's wallet is in use, the browser's own wallet can't be changed here.
const NODE_ON: &str = "the browser is using the wallet of the Arcade on this computer: turn that off in Settings first (and start the browser again)";

/// The node's wallet: never opened since 0.1.62 (nodewallet.rs; Login with ARCADE ID instead, arcadeid.rs).
fn node_open(_s: &AppState) -> Result<(), String> {
    Err("the browser no longer reads the node's 12 words: use Login with ARCADE ID".into())
}

/// Why the node's wallet didn't open, the last time it was tried (empty: it did).
static NODE_WHY: Mutex<String> = Mutex::new(String::new());

/// The old node's-wallet switch (gone since 0.1.62): whether it was on.
#[tauri::command]
fn node_wallet_get(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let mut v = nodewallet::saved(&nodewallet::main_of(&s.dir));
    v["why"] = json!(*NODE_WHY.lock().unwrap());
    Ok(v)
}

/// Clears the old switch (turning it on is refused).
#[tauri::command]
fn node_wallet_set(app: AppHandle, webview: Webview, on: bool) -> Result<Value, String> {
    chrome_only(&webview)?;
    nodewallet::set(&nodewallet::main_of(&st(&app).dir), on)?;
    node_wallet_get(app, webview)
}

/// Login with ARCADE ID (arcadeid.rs): its state for Settings.
#[tauri::command]
fn arcade_id_state(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    Ok(arcadeid::state(&s.dir, &s.mesh.id()))
}

/// A new code to paste in the Arcade app. `node`: its web address on this computer (127.0.0.1:8420).
#[tauri::command]
async fn arcade_id_start(app: AppHandle, webview: Webview, node: Option<String>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let _ = app;
    if cfg!(feature = "phone") {
        return Err("a computer with Arcade running only".into());
    }
    let node = node.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "127.0.0.1:8420".into());
    tauri::async_runtime::spawn_blocking(move || arcadeid::start(&node)).await.map_err(|e| e.to_string())?
}

/// Whether the Arcade app has answered the code.
#[tauri::command]
async fn arcade_id_poll(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let dir = st(&app).dir.clone();
    tauri::async_runtime::spawn_blocking(move || arcadeid::poll(&dir)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn arcade_id_cancel(webview: Webview) -> Result<(), String> {
    chrome_only(&webview)?;
    arcadeid::cancel();
    Ok(())
}

/// Ask the Arcade app to sign the @name's proof for this browser (approved there), then prove it on the mesh.
#[tauri::command]
async fn arcade_id_prove(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let tag = arcadeid::tag(&s.dir).ok_or("not logged in with ARCADE ID")?;
    let s2 = s.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let t = s2.mesh.x("", "explorer.tag", json!({"tag": tag}))?;
        let (chain, home) = (t["chain"].as_str().ok_or("that @name isn't claimed")?, t["home_address"].as_str().ok_or("that @name isn't claimed")?);
        arcadeid::ask_proof(&s2.dir, &s2.mesh.id(), (chain, home))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(prove_handle(app).await)
}

/// Log out of ARCADE ID: the browser's own wallet's @name (if any) is used again.
#[tauri::command]
async fn arcade_id_forget(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    arcadeid::forget(&s.dir);
    s.mesh.set_proof(None);
    Ok(prove_handle(app).await)
}

/// Updates (update.rs): this build, the newest signed release and whether it is newer, and the auto-update switch.
fn update_view(s: &AppState) -> Value {
    let mut v = update::status();
    v["auto"] = json!(auto_update(s));
    v["can_auto"] = json!(cfg!(windows) && !cfg!(feature = "phone"));
    v["busy"] = json!(s.jobs.list().iter().any(|j| j.active()));
    v
}

/// The auto-update switch: on unless the user turned it off (computers only).
fn auto_update(s: &AppState) -> bool {
    // (Off unless the user turns it on: a new release is downloaded and the user is asked first. Security review AB-11.)
    cfg!(windows) && !cfg!(feature = "phone") && read_store(&s.dir, "settings")["auto_update"] == true
}

/// Where a downloaded update waits.
fn update_dir(s: &AppState) -> PathBuf {
    if cfg!(feature = "phone") {
        s.dir.join("update")
    } else {
        std::env::temp_dir().join("arcade-browser-update")
    }
}

#[tauri::command]
fn update_state(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    Ok(update_view(&st(&app)))
}

#[tauri::command]
async fn update_check(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let _ = update::check(&*s.mesh);
        Ok(update_view(&s))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Download the newest release and install it: Windows runs the installer and closes the browser (it opens again by
/// itself); the phone gets `{apk}` to hand to Android (phone_install); Linux gets the package saved in Downloads.
#[tauri::command]
async fn update_now(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let h = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (o, f) = update::fetch(&*s.mesh, &update_dir(&s))?;
        install(&h, &o, &f)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[allow(unused_variables)]
fn install(app: &AppHandle, o: &update::Offer, f: &std::path::Path) -> Result<Value, String> {
    #[cfg(feature = "phone")]
    return Ok(json!({"apk": f, "version": o.version}));
    #[cfg(all(windows, not(feature = "phone")))]
    {
        update::run_installer(f)?;
        update::installing();
        to_frames(&app, "update", json!({"state": "installing", "version": o.version}));
        let h = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            h.exit(0);
        });
        return Ok(json!({"installing": o.version}));
    }
    #[cfg(all(target_os = "linux", not(feature = "phone")))]
    {
        let to = app.path().download_dir().map_err(|e| e.to_string())?.join(o.name());
        std::fs::copy(f, &to).map_err(|e| e.to_string())?;
        let _ = std::process::Command::new("xdg-open").arg(&to).spawn();
        return Ok(json!({"saved": to, "version": o.version}));
    }
    #[allow(unreachable_code)]
    Err("updates aren't made for this computer yet".into())
}

#[tauri::command]
fn mesh_set_peers(app: AppHandle, webview: Webview, peers: Vec<String>) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let peers: Vec<String> = peers.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).take(20).collect();
    let mut set = read_store(&s.dir, "settings");
    if !set.is_object() {
        set = json!({});
    }
    set["peers"] = json!(peers);
    write_store(&s.dir, "settings", &set)?;
    *s.mesh.extra.lock().unwrap() = peers;
    s.mesh.redial();
    Ok(())
}

#[tauri::command]
async fn mesh_x(app: AppHandle, webview: Webview, chain: String, cmd: String, req: Value) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    tauri::async_runtime::spawn_blocking(move || s.mesh.x(&chain, &cmd, req)).await.map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------- wallet

#[tauri::command]
fn wallet_state(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let node = nodewallet::active(&s.dir);
    Ok(json!({"exists": vault::exists(&s.dir) || node, "locked": s.wallet.locked(), "tag": s.settings_tag(), "node": node}))
}

/// New words, shown once for the user to write down; the wallet is made when they are typed back (wallet_import).
#[tauri::command]
fn wallet_new_words(webview: Webview) -> Result<String, String> {
    chrome_only(&webview)?;
    Ok(wallet::new_words())
}

/// The words of the wallet made by itself on first start: kept in memory only (never written to disk, where only
/// Windows could seal them) until the user has written them down, typed them back and chosen a password
/// (wallet_pending_save); shown only when they ask to see them. Closed before that, the next start makes new words.
static PENDING_WORDS: Mutex<Option<zeroize::Zeroizing<String>>> = Mutex::new(None);
/// Where earlier versions kept them: removed at once.
const PENDING_OLD: &str = "newwallet.bin";

fn pending_words() -> Option<String> {
    PENDING_WORDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|w| w.to_string())
}

fn pending_forget(dir: &std::path::Path) {
    *PENDING_WORDS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = std::fs::remove_file(dir.join(PENDING_OLD));
}

/// First start, no wallet yet: one is made now (its words kept sealed, not shown). `{made}`: whether one waits.
#[tauri::command]
fn wallet_pending(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    if s.has_wallet() {
        return Ok(json!({"made": false}));
    }
    let _ = std::fs::remove_file(s.dir.join(PENDING_OLD));
    let mut p = PENDING_WORDS.lock().unwrap_or_else(|e| e.into_inner());
    if !p.as_ref().is_some_and(|w| wallet::check_words(w, false).is_ok()) {
        *p = Some(zeroize::Zeroizing::new(wallet::new_words()));
    }
    Ok(json!({"made": true}))
}

/// The waiting wallet's words, for the user to write down (only when they press to see them).
#[tauri::command]
fn wallet_pending_words(app: AppHandle, webview: Webview) -> Result<String, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    if vault::exists(&s.dir) {
        return Err("the wallet is already saved".into());
    }
    pending_words().ok_or_else(|| "no new wallet is waiting".into())
}

/// The words typed back from the user's paper, and their password: the waiting wallet is saved when they match.
#[tauri::command]
async fn wallet_pending_save(app: AppHandle, webview: Webview, words: String, password: String) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let _ = &s;
    let pending = pending_words().ok_or("no new wallet is waiting")?;
    let typed: Vec<String> = words.split_whitespace().map(|w| w.to_lowercase()).collect();
    let mine: Vec<&str> = pending.split_whitespace().collect();
    if typed.len() != mine.len() {
        return Err(format!("type all {} words, in order", mine.len()));
    }
    let wrong: Vec<String> = typed.iter().zip(&mine).enumerate().filter(|(_, (a, b))| a.as_str() != **b).map(|(i, _)| (i + 1).to_string()).collect();
    if !wrong.is_empty() {
        return Err(format!("word{} {} {} match: check your paper", if wrong.len() > 1 { "s" } else { "" }, wrong.join(", "), if wrong.len() > 1 { "don't" } else { "doesn't" }));
    }
    if password.chars().count() < 8 {
        return Err("the password needs 8 or more characters".into());
    }
    wallet_import(app, webview, pending, password, None).await
}

#[tauri::command]
async fn wallet_import(app: AppHandle, webview: Webview, words: String, password: String, standard: Option<bool>) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    if nodewallet::active(&s.dir) {
        return Err(NODE_ON.into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let stored = wallet::check_words(&words, standard.unwrap_or(false))?;
        vault::save(&s.dir, &password, &stored)?;
        // Another wallet: a proof the last one signed isn't this one's.
        s.mesh.set_proof(None);
        let _ = std::fs::remove_file(s.dir.join(TAG_PROOF));
        profile::forget(&s.dir);
        glance::forget(&s.dir);
        s.wallet.unlock(&stored)?;
        s.wallet.load(&s.dir);
        // (A wallet is here now: the one that was made by itself and waiting, if any, isn't wanted.)
        pending_forget(&s.dir);
        Ok::<(), String>(())
    })
    .await
    .map_err(|e| e.to_string())??;
    to_frames(&app, "wallet", json!({"locked": false}));
    prove_handle(app).await;
    Ok(())
}

#[tauri::command]
async fn wallet_unlock(app: AppHandle, webview: Webview, password: String) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        if nodewallet::active(&s.dir) {
            // (The arcade's own wallet: opened from it again, no password here.)
            node_open(&s)?;
        } else {
            let stored = vault::open(&s.dir, &password)?;
            s.wallet.unlock(&stored)?;
        }
        s.wallet.load(&s.dir);
        *s.checked_at.lock().unwrap() = Some(std::time::Instant::now());
        // (Token sends waiting for the key to forward their note go on.)
        t20send::start(s.clone());
        Ok::<(), String>(())
    })
    .await
    .map_err(|e| e.to_string())??;
    // Not waited for: the wallet shows at once, the @name is proven beside it (the "handle" event says when).
    tauri::async_runtime::spawn(async move { prove_handle(app).await });
    Ok(())
}

#[tauri::command]
fn wallet_lock_after(webview: Webview, mins: u64) -> Result<(), String> {
    chrome_only(&webview)?;
    wallet::set_lock_after(mins)
}

#[tauri::command]
fn wallet_lock(app: AppHandle, webview: Webview) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    s.wallet.lock();
    *s.checked_at.lock().unwrap() = None;
    messages::close();
    for t in s.tabs.lock().unwrap().iter() {
        if let Some(wv) = app.get_webview(t) {
            let _ = wv.eval("window.dispatchEvent(new CustomEvent('arcade:locked'))");
        }
    }
    Ok(())
}

/// Forget the wallet on this computer (the words bring it back).
#[tauri::command]
fn wallet_forget(app: AppHandle, webview: Webview) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    if nodewallet::active(&s.dir) {
        return Err(NODE_ON.into());
    }
    s.wallet.lock();
    s.mesh.set_proof(None);
    let _ = std::fs::remove_file(s.dir.join(TAG_PROOF));
    let _ = std::fs::remove_file(s.dir.join("people.json"));
    messages::forget(&s.dir);
    profile::forget(&s.dir);
    glance::forget(&s.dir);
    vault::remove(&s.dir)
}

#[tauri::command]
fn wallet_addresses(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    serde_json::to_value(st(&app).wallet.addresses()?).map_err(|e| e.to_string())
}

/// The last balances seen on every address, kept on this computer (readable by this wallet only): shown at once, while
/// the mesh is asked again.
#[tauri::command]
fn wallet_balances(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    st(&app).wallet.balances()
}

/// What an address of this wallet has, asked of the mesh now and kept. `quick`: the amount alone (one question; also what
/// the browser asks by itself, so it isn't counted as the wallet being used).
/// The inscription or dunes transaction shown and waiting for a yes (give.rs).
static GIVE: Mutex<Option<give::Ready>> = Mutex::new(None);

/// Builds and signs the sending of an inscription or dunes, for the sheet: nothing goes out.
#[tauri::command]
async fn wallet_give(app: AppHandle, webview: Webview, ask: Value) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let (ready, shown) = give::build(&s.wallet, &s.mesh, &ask)?;
        *GIVE.lock().unwrap() = Some(ready);
        Ok(shown)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Sends the one shown.
#[tauri::command]
async fn wallet_give_send(app: AppHandle, webview: Webview, txid: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let ready = GIVE.lock().unwrap().take();
        give::send(&s.wallet, &s.mesh, ready, &txid)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// What an address holds, for the wallet's lists (ui/holdings.js): small inscribed texts many at once, and its dunes.
#[tauri::command]
async fn hold_texts(app: AppHandle, webview: Webview, chain: String, ids: Vec<String>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    let ids: Vec<String> = ids.into_iter().take(64).collect();
    tauri::async_runtime::spawn_blocking(move || rebuild::texts(&|cmd, req| s.mesh.x(&chain, cmd, req), &chain, &ids).map(|m| json!(m))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn hold_dunes(app: AppHandle, webview: Webview, chain: String, address: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    tauri::async_runtime::spawn_blocking(move || web3::dunes_of(&s, &chain, &address)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn wallet_balance(app: AppHandle, webview: Webview, chain: String, address: Option<String>, quick: Option<bool>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let address = s.wallet.row_address(&chain, address.as_deref())?;
        let id = if s.wallet.row_address(&chain, None)? == address { chain.clone() } else { format!("{chain}:{address}") };
        if quick == Some(true) {
            // (Every chain's at once, by themselves: what the user opened goes before them. Threads are used again.)
            mesh::set_lane(mesh::Lane { low: true, ..Default::default() });
            let r = s.wallet.balance(&s.mesh, &chain, &address);
            mesh::set_lane(mesh::Lane::default());
            let (b, w) = r?;
            return s.wallet.keep_balance(&s.dir, &id, &json!({"chain": chain, "address": address, "balance": b, "amount": wallet::fmt_amount(b), "waiting": if w > 0 { json!(wallet::fmt_amount(w)) } else { Value::Null }, "sure": true}));
        }
        // The coins say what it has, change still waiting included; when they can't be read, the address page. (What else it
        // holds, the wallet's lists read: ui/holdings.js.)
        let (bal, waiting) = match s.wallet.balance(&s.mesh, &chain, &address) {
            Ok(b) => b,
            Err(e) => (s.mesh.x(&chain, "explorer.address", json!({"address": address, "img": "links", "split": true, "ins_limit": 1})).ok().and_then(|v| v["balance"].as_u64()).ok_or(e)?, 0),
        };
        s.wallet.keep_balance(&s.dir, &id, &json!({"chain": chain, "address": address, "balance": bal, "amount": wallet::fmt_amount(bal), "waiting": if waiting > 0 { json!(wallet::fmt_amount(waiting)) } else { Value::Null }, "sure": true}))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
/// `max_fee` None: built and checked, not sent; the fee and total come back for the sheet. Then the same again with
/// `max_fee` = that fee sends it, only if its fee is no more (security review AB-01).
async fn wallet_send(app: AppHandle, webview: Webview, chain: String, to: String, amount: String, from: Option<String>, every: Option<bool>, max_fee: Option<u64>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let v = wallet::parse_amount(&amount)?;
        let several = wallet::chain(&chain).is_some_and(|c| wallet::kinds_of(c).len() > 1);
        match from {
            Some(f) if !s.wallet.is_own(&chain, &f)? => s.wallet.pay_more(&s.mesh, &chain, &f, &to, v, max_fee),
            // (Bitcoin, Litecoin, DigiByte, Bellscoin: from the address type shown, as V1 sends.)
            _ if several => s.wallet.pay_kinds(&s.mesh, &chain, &to, v, every == Some(true), max_fee),
            _ => s.wallet.pay(&s.mesh, &chain, &[(to, v)], max_fee),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The coins of the wallet's own address on `chain` that may be split (in a block, holding nothing), biggest first.
#[tauri::command]
async fn wallet_split_coins(app: AppHandle, webview: Webview, chain: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let (coins, checked) = s.wallet.split_coins(&s.mesh, &chain)?;
        let list: Vec<Value> = coins.iter().map(|u| json!({"coin": format!("{}:{}", u.outpoint.txid.to_hex(), u.outpoint.vout), "value": u.value, "amount": wallet::fmt_amount(u.value)})).collect();
        Ok(json!({"coins": list, "checked": checked, "most": wallet::SPLIT_MOST, "least": wallet::split_least(&chain), "inputs_most": wallet::SPLIT_INPUTS_MOST}))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Splits one or more of those coins (joined) into `n` (2 to 25), back to the same address; `go` false: a dry run.
#[tauri::command]
async fn wallet_split(app: AppHandle, webview: Webview, chain: String, coins: Vec<String>, n: u64, go: bool) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let ops = wallet::parse_coins(&coins)?;
        s.wallet.split(&s.mesh, &chain, &ops, n, go)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The address types of a chain (V1's wallet.addr_kind): the one shown, each with its address, path and balance.
#[tauri::command]
async fn wallet_kinds(app: AppHandle, webview: Webview, chain: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let mut v = s.wallet.kinds(&chain)?;
        v["balances"] = s.wallet.kind_balances(&s.mesh, &chain).unwrap_or(Value::Null);
        Ok(v)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Show another address type on a chain from now on.
#[tauri::command]
fn wallet_set_kind(app: AppHandle, webview: Webview, chain: String, kind: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    s.wallet.set_kind(&s.dir, &chain, &kind)
}

/// Where a payment to an address, an @name or a chain name goes (payto.rs).
#[tauri::command]
async fn wallet_resolve(app: AppHandle, webview: Webview, chain: String, to: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || payto::resolve(&s.mesh, s.wallet.address(&chain).ok(), &chain, &to, Some(&s.dir))).await.map_err(|e| e.to_string())?
}

/// Add a wallet beside the 12 words (profile.rs add_wallet): its key stays on this computer, encrypted.
#[tauri::command]
async fn wallet_add(app: AppHandle, webview: Webview, chain: String, secret: String, kind: String, name: String, pick: Option<String>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let secret = zeroize::Zeroizing::new(secret);
    tauri::async_runtime::spawn_blocking(move || profile::add_wallet(&s, &chain, &secret, &kind, &name, pick.as_deref())).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn wallet_drop(app: AppHandle, webview: Webview, chain: String, address: String) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    s.wallet.remove_more(&s.dir, &chain, &address)
}

// ---------------------------------------------------------------- tokens sent in one step (t20send.rs)

/// Checks and prices a DRC-20 (PRC-20, â€¦) send: the transfer note, then its forward to `to`.
#[tauri::command]
async fn t20_review(app: AppHandle, webview: Webview, chain: String, from: String, tick: String, amount: String, to: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || t20send::review(&s, &chain, &from, &tick, &amount, &to)).await.map_err(|e| e.to_string())?
}

/// The yes to what was reviewed: both steps go by themselves from here.
#[tauri::command]
async fn t20_go(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || t20send::go(&s)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn t20_list(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    Ok(t20send::list(&st(&app).dir))
}

// ---------------------------------------------------------------- the wallet while locked (glance.rs)

/// What the wallet showed when it was last open: shown at once while it is locked.
#[tauri::command]
fn glance_get(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    if !vault::exists(&s.dir) {
        return Ok(Value::Null);
    }
    // (Shown as last seen, without what was waiting then: the mesh is asked again at once.)
    let mut g = glance::get(&s.dir);
    if let Some(b) = g.get_mut("bal").and_then(Value::as_object_mut) {
        for v in b.values_mut() {
            *v = wallet::settled(v);
        }
    }
    Ok(g)
}

/// Keep what the open wallet shows (the frame sends it while the wallet is open; nothing from a locked one).
#[tauri::command]
fn glance_keep(app: AppHandle, webview: Webview, v: Value) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    if s.wallet.locked() || !v.is_object() {
        return Ok(());
    }
    glance::put(&s.dir, &v)
}

/// A kept row's balance, read on the mesh by its address: no key needed, so it works while the wallet is locked.
#[tauri::command]
async fn glance_balance(app: AppHandle, webview: Webview, id: String, chain: String, address: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        if !glance::has_row(&glance::get(&s.dir), &chain, &address) {
            return Err("not one of this wallet's addresses".to_string());
        }
        mesh::set_lane(mesh::Lane { low: true, ..Default::default() });
        let r = s.wallet.balance(&s.mesh, &chain, &address);
        mesh::set_lane(mesh::Lane::default());
        let (b, w) = r?;
        let v = json!({"amount": wallet::fmt_amount(b), "waiting": if w > 0 { json!(wallet::fmt_amount(w)) } else { Value::Null }, "sure": true, "at": wallet::now()});
        glance::set_balance(&s.dir, &id, &v);
        Ok(v)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The kept profile card, read again on the ARCADE chain by the wallet's ARCADE address (and its picture when it changed).
#[tauri::command]
async fn glance_profile(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let g = glance::get(&s.dir);
        let owner = g["rows"].as_array().into_iter().flatten().find(|r| r["chain"] == profile::CHAIN && r["added"] != true).and_then(|r| r["address"].as_str()).ok_or("no ARCADE address kept yet")?.to_string();
        if !s.registered() {
            return Err(web3::NEED_NAME.to_string());
        }
        let card = profile::card_of(&s, &owner)?;
        let id = card["profile"]["p"].as_str().map(String::from);
        let pic = match id {
            Some(id) if g["pic_id"].as_str() != Some(id.as_str()) => profile::picture(&s, &id).ok(),
            Some(_) => None,
            None => Some(String::new()),
        };
        glance::set_card(&s.dir, &card, pic.clone());
        if let Some(id) = card["profile"]["p"].as_str() {
            let mut v = glance::get(&s.dir);
            if pic.as_deref().is_some_and(|p| !p.is_empty()) {
                v["pic_id"] = json!(id);
                let _ = glance::put(&s.dir, &v);
            }
        }
        Ok(glance::get(&s.dir))
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------- the public profile (profile.rs)

#[tauri::command]
async fn profile_state(app: AppHandle, webview: Webview, kept: Option<bool>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || profile::state(&s, kept == Some(true))).await.map_err(|e| e.to_string())?
}

/// Publish the profile on the ARCADE chain: only from the frame's own Publish button, after it said what it costs.
#[tauri::command]
async fn profile_publish(app: AppHandle, webview: Webview, name: String, about: String, link: String, keep: Option<String>, picture: Option<String>) -> Result<Value, String> {
    use base64::Engine;
    chrome_only(&webview)?;
    let s = st(&app);
    let picture = picture.map(|p| base64::engine::general_purpose::STANDARD.decode(p).map_err(|_| "the picture didn't read".to_string())).transpose()?;
    tauri::async_runtime::spawn_blocking(move || profile::publish(&s, profile::Form { name, about, link, keep, picture })).await.map_err(|e| e.to_string())?
}

/// Publish the wallet proofs the card lacks, or take off it what was removed here.
#[tauri::command]
async fn profile_addresses(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || profile::publish_addresses(&s)).await.map_err(|e| e.to_string())?
}

/// A profile picture's bytes by its blob id, as a data: address for the frame (kept in memory only).
#[tauri::command]
async fn profile_picture(app: AppHandle, webview: Webview, id: String) -> Result<String, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || profile::picture(&s, &id)).await.map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------- followers (people.rs)

#[tauri::command]
async fn people_state(app: AppHandle, webview: Webview, kept: Option<bool>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || people::state(&s, kept == Some(true))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn people_suggested(app: AppHandle, webview: Webview, kept: Option<bool>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || people::suggested(&s, kept == Some(true))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn people_search(app: AppHandle, webview: Webview, q: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || people::search(&s, &q)).await.map_err(|e| e.to_string())?
}

/// Follow or unfollow on the ARCADE chain: only from the frame's own button, after it said what it costs.
#[tauri::command]
async fn people_follow(app: AppHandle, webview: Webview, target: String, on: bool) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || people::follow(&s, &target, on)).await.map_err(|e| e.to_string())?
}

/// Private messages and groups (messages.rs): the frame's own questions.
#[tauri::command]
async fn msg(app: AppHandle, webview: Webview, what: String, args: Option<Value>) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let dir = app.path().download_dir().unwrap_or_else(|_| std::env::temp_dir());
    tauri::async_runtime::spawn_blocking(move || messages::call(&s, &what, &args.unwrap_or(Value::Null), &dir)).await.map_err(|e| e.to_string())?
}

/// Take an address off the card, or put it back (kept here; profile_addresses says so on the chain).
#[tauri::command]
fn profile_hide(app: AppHandle, webview: Webview, coin: String, address: String, hide: bool) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    s.wallet.hide(&s.dir, &coin, &address, hide)
}

#[tauri::command]
async fn wallet_set_tag(app: AppHandle, webview: Webview, tag: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let tag = tag.trim().trim_start_matches('@').to_ascii_lowercase();
    let mut set = read_store(&s.dir, "settings");
    if !set.is_object() {
        set = json!({});
    }
    set["tag"] = json!(tag);
    // A name set by hand: whichever chain holds it.
    if let Some(o) = set.as_object_mut() {
        o.remove("tag_chain");
        o.remove("tag_txid");
    }
    write_store(&s.dir, "settings", &set)?;
    Ok(prove_handle(app).await)
}

/// The @name proof this wallet signed, for when it's locked (prove_handle): no key in it.
const TAG_PROOF: &str = "tagproof.json";

/// The chain an @name is claimed on from the browser: ARCADE, as Arcade's own tag.claim does (paid in ARCADE). The
/// ARCADE testnet is the live ARCADE network until mainnet's genesis on 2027-01-01 (Arcade's own @names are there).
const TAG_CHAINS: &[&str] = &["arctest", "arc"];

/// Who holds @tag on `chain`: "free", "yours", "taken", or Err when no arcade could say.
fn tag_state(s: &AppState, tag: &str, chain: &str) -> Result<(&'static str, Value), String> {
    match s.mesh.x(chain, "explorer.tag", json!({"tag": tag, "own_chain": true})) {
        Ok(t) => {
            let home = t["home_address"].as_str().unwrap_or("");
            let ours = s.wallet.address(chain).unwrap_or_default();
            Ok((if !home.is_empty() && home == ours { "yours" } else { "taken" }, t))
        }
        Err(e) if e.contains("is not claimed") => Ok(("free", Value::Null)),
        Err(e) => Err(e),
    }
}

/// Checks an @name on a chain before claiming it: free, yours or taken, and this wallet's coins there for the fee.
#[tauri::command]
async fn wallet_tag_check(app: AppHandle, webview: Webview, tag: String, chain: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let tag = tag.trim().trim_start_matches('@').to_ascii_lowercase();
    if let Some(p) = arcade_ledger::tags::tag_problem(&tag) {
        return Err(format!("@{tag}: {p}"));
    }
    if !TAG_CHAINS.contains(&chain.as_str()) {
        return Err("names are claimed on the ARCADE chain".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let (state, _) = tag_state(&s, &tag, &chain).map_err(|e| format!("couldn't check @{tag} on the mesh: {e}"))?;
        let address = s.wallet.address(&chain).ok();
        Ok(json!({"tag": tag, "chain": chain, "state": state, "address": address}))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A browser user's first ARCADE (faucet.rs): asked of the linked arcade for this wallet's ARCADE address, once the
/// wallet is set up; answers where it stands (asked, sending, arrived, used). Asked again every few seconds while the
/// screen waits: the arcade spreads it on the mesh no more than every 5 minutes.
#[tauri::command]
async fn wallet_first_arcade(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let address = s.wallet.address(faucet::CHAIN)?;
        faucet::ask(&s.mesh, &address)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Claims an @name on ARCADE as Arcade's tag.claim does (claims.rs, arcade_wallet::tx::build_claim): a payment from
/// this wallet's ARCADE address back to itself carrying OP_RETURN "arcd" + tags::claim_payload, only the fee spent;
/// signed here and handed to the linked arcade to broadcast (light client `send`). Never sent unless an arcade has
/// just said the name is free.
#[tauri::command]
async fn wallet_claim_tag(app: AppHandle, webview: Webview, tag: String, chain: String) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let tag = tag.trim().trim_start_matches('@').to_ascii_lowercase();
    if let Some(p) = arcade_ledger::tags::tag_problem(&tag) {
        return Err(format!("@{tag}: {p}"));
    }
    if !TAG_CHAINS.contains(&chain.as_str()) {
        return Err("names are claimed on the ARCADE chain".into());
    }
    let s2 = s.clone();
    let (tag2, chain2) = (tag.clone(), chain.clone());
    let sent = tauri::async_runtime::spawn_blocking(move || {
        match tag_state(&s2, &tag2, &chain2).map_err(|e| format!("not sent: no arcade could say whether @{tag2} is free ({e})"))?.0 {
            "free" => {}
            "yours" => return Ok(json!({"already": true})),
            _ => return Err(format!("@{tag2} is already claimed on that chain by someone else")),
        }
        let mut data = arcade_ledger::extract::MARKER.to_vec();
        data.extend_from_slice(&arcade_ledger::tags::claim_payload(&tag2));
        s2.wallet.pay(&s2.mesh, &chain2, &[(format!("data:{}", hex::encode(&data)), 0)], Some(u64::MAX))
    })
    .await
    .map_err(|e| e.to_string())??;
    let mut set = read_store(&s.dir, "settings");
    if !set.is_object() {
        set = json!({});
    }
    set["tag"] = json!(tag);
    set["tag_chain"] = json!(chain);
    set["tag_txid"] = sent["txid"].clone();
    write_store(&s.dir, "settings", &set)?;
    s.mesh.set_handle_why("claim sent: proven once it's in a block (a minute or a few)");
    Ok(json!({"tag": tag, "chain": chain, "txid": sent["txid"], "fee": sent["fee"], "already": sent["already"]}))
}

/// Prove the user's @tag on the mesh link, so index reads (inscriptions, tokens, names) are answered.
async fn prove_handle(app: AppHandle) -> Value {
    let s = st(&app);
    // Logged in with ARCADE ID: the proof the Arcade app signed (approved there) for this browser's mesh id.
    if let (Some(tag), Some(f)) = (arcadeid::tag(&s.dir), arcadeid::proof(&s.dir, &s.mesh.id())) {
        s.mesh.set_proof(Some(f));
        s.mesh.set_handle_why("");
        let v = json!({"proven": true, "tag": tag, "arcade_id": true});
        to_frames(&app, "handle", v.clone());
        return v;
    }
    let Some(tag) = s.settings_tag() else {
        s.mesh.set_proof(None);
        return json!({"proven": false, "why": "no @tag set"});
    };
    // Locked: the proof this wallet signed before, while it was open, for this browser's mesh id and this @name. It
    // holds no key (a signature arcades check against the claim on chain), so it's sent without unlocking; it goes
    // when the wallet is forgotten or another is brought in.
    if s.wallet.locked() {
        let v = if let Some(saved) = s.saved_proof() {
            s.mesh.set_proof(Some(saved["frame"].clone()));
            s.mesh.set_handle_why("");
            json!({"proven": true, "tag": tag, "chain": saved["chain"], "saved": true})
        } else {
            s.mesh.set_handle_why(&format!("unlock the wallet once to prove @{tag} (after that it's proven without unlocking)"));
            json!({"proven": false, "why": "the wallet is locked"})
        };
        to_frames(&app, "handle", v.clone());
        return v;
    }
    let s2 = s.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        // Just started or between arcades: wait for a link (up to a minute) before asking who holds the @name.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while s.mesh.status().state != "linked" && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let on = read_store(&s.dir, "settings")["tag_chain"].as_str().unwrap_or("").to_string();
        let t = if on.is_empty() { s.mesh.x("", "explorer.tag", json!({"tag": tag}))? } else { s.mesh.x(&on, "explorer.tag", json!({"tag": tag, "own_chain": true}))? };
        let chain = t["chain"].as_str().ok_or("that @tag isn't claimed")?.to_string();
        let home = t["home_address"].as_str().ok_or("that @tag isn't claimed")?.to_string();
        let f = s.wallet.handle_proof(&s.mesh.id(), &tag, &chain, &home)?;
        // Kept for when the wallet is locked (see above).
        let _ = write_store(&s.dir, TAG_PROOF.trim_end_matches(".json"), &json!({"tag": tag, "chain": chain, "mesh_id": s.mesh.id(), "frame": f}));
        s.mesh.set_proof(Some(f));
        Ok::<Value, String>(json!({"proven": true, "tag": tag, "chain": chain}))
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    s2.mesh.set_handle_why(r.as_ref().err().map(String::as_str).unwrap_or(""));
    let v = r.unwrap_or_else(|e| json!({"proven": false, "why": e}));
    to_frames(&app, "handle", v.clone());
    v
}

#[tauri::command]
fn approve(app: AppHandle, webview: Webview, id: u64, ok: bool) -> Result<(), String> {
    chrome_only(&webview)?;
    st(&app).approvals.answer(id, ok);
    Ok(())
}

#[tauri::command]
fn grants_list(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    Ok(json!(st(&app).grants.all()))
}

#[tauri::command]
fn grants_revoke(app: AppHandle, webview: Webview, origin: String) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    s.grants.remove(&origin);
    s.autopay.off(&origin, None);
    // The site's open pages hear it (window.arcade.on("disconnect")).
    for t in s.tabs.lock().unwrap().iter() {
        if let Some(wv) = app.get_webview(t) {
            if provider::caller(&app, t, None).is_ok_and(|c| c.origin == origin) {
                let _ = wv.eval("window.dispatchEvent(new CustomEvent('arcade:disconnected'))");
            }
        }
    }
    Ok(())
}

/// How long after the user proved it's them the password manager's list and changes are open.
const CHECKED_FOR: std::time::Duration = std::time::Duration::from_secs(10 * 60);

fn checked(s: &AppState, within: std::time::Duration) -> Result<zeroize::Zeroizing<[u8; 32]>, String> {
    if !s.checked_at.lock().unwrap().is_some_and(|t| t.elapsed() < within) {
        return Err("prove it's you first".into());
    }
    s.wallet.file_key()
}

/// The saved website logins, for Settings > Password manager: only within a minute of the user proving it's them
/// (wallet_unlock: the password, or on the phone the fingerprint or PIN).
#[tauri::command]
fn pw_list(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let key = checked(&s, std::time::Duration::from_secs(60))?;
    let list = passwords::load(&s.dir, &key)?;
    let logins: Vec<Value> = list.iter().map(|l| json!({"origin": l.origin, "user": l.user, "pass": l.pass, "at": l.at})).collect();
    Ok(json!({"logins": logins, "never": passwords::index(&s.dir)["never"]}))
}

/// Delete one login, a site's, or every one (origin and user left out).
#[tauri::command]
fn pw_forget(app: AppHandle, webview: Webview, origin: Option<String>, user: Option<String>) -> Result<(), String> {
    chrome_only(&webview)?;
    let s = st(&app);
    let key = checked(&s, CHECKED_FOR)?;
    passwords::forget(&s.dir, &key, origin.as_deref(), user.as_deref())
}

/// Never offer to save for a site (on), or offer again (off).
#[tauri::command]
fn pw_never(app: AppHandle, webview: Webview, origin: String, on: bool) -> Result<(), String> {
    chrome_only(&webview)?;
    passwords::set_never(&st(&app).dir, &origin, on)
}

/// How many logins are kept, on how many sites (readable while locked).
#[tauri::command]
fn pw_state(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let idx = passwords::index(&st(&app).dir);
    let sites = idx["sites"].as_object().map(|m| m.len()).unwrap_or(0);
    let logins: u64 = idx["sites"].as_object().map(|m| m.values().filter_map(Value::as_u64).sum()).unwrap_or(0);
    Ok(json!({"sites": sites, "logins": logins, "never": idx["never"]}))
}

/// The sites allowed to pay small amounts by themselves: {origin: [{chain, each, day, left}]}.
#[tauri::command]
fn autopay_list(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    Ok(st(&app).autopay.all())
}

/// Auto-approve off for a site (one chain, or all of them).
#[tauri::command]
fn autopay_off(app: AppHandle, webview: Webview, origin: String, chain: Option<String>) -> Result<(), String> {
    chrome_only(&webview)?;
    st(&app).autopay.off(&origin, chain.as_deref());
    Ok(())
}

/// The Web3 cache (w3cache.rs): its size, what it holds now, and the sizes offered.
#[tauri::command]
fn cache_state(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    Ok(w3cache::state(&st(&app).dir))
}

/// A new size for the Web3 cache, MB (50 to 1024); kept in settings by the frame.
#[tauri::command]
fn cache_set(app: AppHandle, webview: Webview, mb: u64) -> Result<Value, String> {
    chrome_only(&webview)?;
    let dir = st(&app).dir.clone();
    w3cache::set_mb(&dir, mb);
    Ok(w3cache::state(&dir))
}

/// Everything in the Web3 cache, gone.
#[tauri::command]
fn cache_clear(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    let dir = st(&app).dir.clone();
    w3cache::clear(&dir);
    Ok(w3cache::state(&dir))
}

/// The freeze log as it is now (watch.rs; Settings, "Developer: freeze log").
#[tauri::command]
fn freeze_log_read(app: AppHandle, webview: Webview) -> Result<String, String> {
    chrome_only(&webview)?;
    #[cfg(not(feature = "phone"))]
    return Ok(watch::read(&st(&app).dir));
    #[cfg(feature = "phone")]
    return { let _ = app; Ok(String::new()) };
}

/// What sites and games on a chain saved here (saves.rs).
#[tauri::command]
fn saves_list(app: AppHandle, webview: Webview) -> Result<Value, String> {
    chrome_only(&webview)?;
    Ok(saves::list(&st(&app).dir))
}

#[tauri::command]
fn saves_forget(app: AppHandle, webview: Webview, site: Option<String>, key: Option<String>) -> Result<(), String> {
    chrome_only(&webview)?;
    saves::forget(&st(&app).dir, site.as_deref(), key.as_deref())
}

// ---------------------------------------------------------------- start

fn identity(dir: &std::path::Path) -> ed25519_dalek::SigningKey {
    let f = dir.join("mesh.key");
    if let Ok(b) = std::fs::read(&f) {
        if let Ok(k) = <[u8; 32]>::try_from(b.as_slice()) {
            return ed25519_dalek::SigningKey::from_bytes(&k);
        }
    }
    let k = ed25519_dalek::SigningKey::generate(&mut rand::rngs::OsRng);
    let _ = vault::write_private(&f, &k.to_bytes());
    k
}

/// The engine over its folder: the mesh, the wallet, the jobs.
fn engine(dir: PathBuf) -> Arc<AppState> {
    testpage::init(&dir);
    let settings = read_store(&dir, "settings");
    let peers: Vec<String> = settings["peers"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let state = Arc::new(AppState {
        jobs: inscribe::Jobs::load(&dir),
        // The arcade on this computer only when turned on (off by default: the browser stands alone).
        // Developer: one arcade only, when the user set one (Settings); else the mesh as usual.
        mesh: match nodewallet::conf(&nodewallet::main_of(&dir)).filter(|_| nodewallet::active(&dir)).map(|c| c.mesh).or_else(|| settings["dev_arcade"].as_str().map(str::trim).filter(|a| !a.is_empty()).map(String::from)) {
            Some(at) => mesh::Mesh::start_only(identity(&dir), at, Some(dir.join("arcades.json"))),
            None => mesh::Mesh::start(identity(&dir), peers, settings["use_local"] == json!(true), Some(dir.join("arcades.json"))),
        },
        wallet: wallet::Wallet::default(),
        approvals: Approvals { next: AtomicU64::new(1), waiting: Mutex::new(HashMap::new()) },
        grants: Grants::load(dir.join("grants.json")),
        autopay: AutoPay::load(dir.join("autopay.json")),
        saves: Saves::default(),
        wins: Mutex::new(HashMap::new()),
        tabs: Mutex::new(Vec::new()),
        active: Mutex::new(None),
        next_tab: AtomicU64::new(1),
        private_tabs: Mutex::new(HashSet::new()),
        checked_at: Mutex::new(None),
        pw_asked: Mutex::new(HashSet::new()),
        page_left: Mutex::new(HashMap::new()),
        dir,
    });
    // An @name already proven opens Web3 from the first page.
    if let Some(p) = state.saved_proof() {
        state.mesh.set_proof(Some(p["frame"].clone()));
    }
    state.jobs.hold(&state.wallet);
    state
}

/// What goes on by itself while the browser runs.
fn work(app: &AppHandle) {
    // A page shown from the Web3 cache that has changed on the mesh: its tab's frame offers the newer one.
    {
        let a = app.clone();
        w3cache::on_newer(move |tab, key| {
            let _ = a.emit_to(frame_of(&a, tab).as_str(), "w3-newer", json!({"tab": tab, "path": key}));
        });
    }
    // The relay (relay.rs): passes other browsers' mesh links on while it's on, and keeps the relays arcades list.
    {
        let s = st(app);
        relay::start(&s.dir, s.mesh.clone());
    }
    // The inscribing jobs, whether or not the wallet is open (their pieces are signed already).
    {
        let h = app.clone();
        let _ = std::thread::Builder::new().name("inscriber".into()).spawn(move || loop {
            std::thread::sleep(inscribe::ROUND);
            let s = st(&h);
            s.jobs.round(&*s.mesh, &s.wallet, &|j| {
                to_frames(&h, "job", j.view());
            });
        });
    }
    // The node's wallet, when it's in use: opened from the arcade at start, tried again each 10 seconds until it answers.
    if nodewallet::active(&st(app).dir) {
        let h = app.clone();
        let _ = std::thread::Builder::new().name("node-wallet".into()).spawn(move || loop {
            let s = st(&h);
            if !nodewallet::active(&s.dir) || nodewallet::conf(&nodewallet::main_of(&s.dir)).is_none() {
                return;
            }
            if s.wallet.locked() && node_open(&s).is_ok() {
                s.wallet.load(&s.dir);
                *s.checked_at.lock().unwrap() = Some(std::time::Instant::now());
                t20send::start(s.clone());
                to_frames(&h, "wallet", json!({"locked": false}));
                tauri::async_runtime::block_on(prove_handle(h.clone()));
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(10));
        });
    }
    // Updates (Windows): looked for soon after start, then each 30 minutes. A newer signed release is downloaded; the user
    // is asked to install it (once per version), or, with "Update by itself" on, it installs once no inscription is going
    // out (the browser closes and opens again).
    #[cfg(all(windows, not(feature = "phone")))]
    if test_dir().is_none() {
        let h = app.clone();
        let _ = std::thread::Builder::new().name("updater".into()).spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(90));
            let mut asked = String::new();
            loop {
                let s = st(&h);
                let m = s.mesh.status();
                if m.state == "linked" && m.handle.is_some() {
                    if let Ok(Some(_)) = update::check(&*s.mesh) {
                        if let Ok((o, f)) = update::fetch(&*s.mesh, &update_dir(&s)) {
                            if !auto_update(&s) {
                                if asked != o.version {
                                    asked = o.version.clone();
                                    to_frames(&h, "update", json!({"state": "ask", "version": o.version}));
                                }
                                std::thread::sleep(std::time::Duration::from_secs(30 * 60));
                                continue;
                            }
                            to_frames(&h, "update", json!({"state": "ready", "version": o.version}));
                            while s.jobs.list().iter().any(|j| j.active()) {
                                std::thread::sleep(std::time::Duration::from_secs(60));
                            }
                            if auto_update(&s) {
                                to_frames(&h, "update", json!({"state": "soon", "version": o.version, "in": 30}));
                                std::thread::sleep(std::time::Duration::from_secs(30));
                                if auto_update(&s) {
                                    let _ = install(&h, &o, &f);
                                }
                            }
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(30 * 60));
            }
        });
    }
    // The @name, until it's proven: looked at again each minute while the wallet is open and the mesh is
    // linked (a claim just sent is proven once it's in a block; a link to a new arcade needs it again).
    {
        let h = app.clone();
        let _ = std::thread::Builder::new().name("tag-proof".into()).spawn(move || for i in 0u64.. {
            // Soon after start (a saved proof needs no unlock), then each minute.
            std::thread::sleep(std::time::Duration::from_secs(if i < 6 { 5 } else { 60 }));
            let s = st(&h);
            let m = s.mesh.status();
            if (s.settings_tag().is_some() || arcadeid::proof(&s.dir, &s.mesh.id()).is_some()) && m.handle.is_none() && m.state == "linked" {
                tauri::async_runtime::block_on(prove_handle(h.clone()));
            }
        });
    }
}

/// A test copy of the browser: started with ARCADE_BROWSER_TEST_DIR set to a folder, it keeps everything there (its own
/// wallet, settings, mesh key and web data), runs beside the real one, and never opens the real one's files.
#[cfg(not(feature = "phone"))]
pub(crate) fn test_dir() -> Option<std::path::PathBuf> {
    static D: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    D.get_or_init(|| std::env::var_os("ARCADE_BROWSER_TEST_DIR").map(std::path::PathBuf::from).filter(|p| p.is_absolute())).clone()
}

/// Linux (WebKitGTK): a page may fetch() a scheme of ours only once it is marked CORS-enabled; wry marks them secure,
/// not that. Without it the window, the Web3 pages and websites can't reach `web3` or the wallet (`arcadewallet`).
/// (Kept per web view's context: private tabs have one of their own.)
#[cfg(not(feature = "phone"))]
fn open_schemes<R: tauri::Runtime>(wv: &tauri::Webview<R>) {
    #[cfg(target_os = "linux")]
    let _ = wv.with_webview(|p| {
        use webkit2gtk::{SecurityManagerExt, WebContextExt, WebViewExt};
        if let Some(m) = p.inner().context().and_then(|c| c.security_manager()) {
            for s in ["web3", "arcadewallet"] {
                m.register_uri_scheme_as_cors_enabled(s);
            }
        }
    });
    #[cfg(not(target_os = "linux"))]
    let _ = wv;
}

/// Its web data, for each view made (none: the usual place).
#[cfg(not(feature = "phone"))]
fn web_data<R: tauri::Runtime>(b: WebviewBuilder<R>) -> WebviewBuilder<R> {
    match test_dir() {
        Some(d) => b.data_directory(d.join("webdata")),
        None => b,
    }
}

/// Linux: WebKit runs pages in its bubblewrap sandbox (security review AB-09), when bubblewrap works on this computer.
/// Some systems don't let it make the namespaces it needs (Ubuntu's AppArmor rule for unprivileged user namespaces, a
/// container), and no page would open at all then, so it's tried first. Set before WebKit's first web process starts:
/// `WEBKIT_FORCE_SANDBOX` is WebKitGTK's own switch for the 4.1 API (webkit_web_context_set_sandbox_enabled).
#[cfg(target_os = "linux")]
fn linux_sandbox() {
    use std::process::{Command, Stdio};
    if std::env::var_os("WEBKIT_FORCE_SANDBOX").is_some() {
        return;
    }
    let runs = |cmd: &str, args: &[&str]| Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if runs("bwrap", &["--ro-bind", "/", "/", "--unshare-all", "--die-with-parent", "true"]) && runs("xdg-dbus-proxy", &["--help"]) {
        std::env::set_var("WEBKIT_FORCE_SANDBOX", "1");
    } else {
        eprintln!("arcade-browser: bubblewrap can't make a sandbox on this computer, so WebKit runs pages without one");
    }
}

#[cfg(not(feature = "phone"))]
pub fn run() {
    #[cfg(target_os = "linux")]
    linux_sandbox();
    let b = tauri::Builder::default();
    // First: opened again (its shortcut, say), the browser already running comes to the front instead. (Not a test copy.)
    let b = if test_dir().is_some() { b } else { b.plugin(tauri_plugin_single_instance::init(|app, args, _| default::again(app, &args))) };
    b
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol("web3", |ctx, request, responder| {
            let s = ctx.app_handle().state::<Arc<AppState>>().inner().clone();
            let lane = mesh::Lane { low: is_picture(&request), gone: s.page_left.lock().unwrap().entry(ctx.webview_label().to_string()).or_default().clone(), ..Default::default() };
            let private = s.private_tabs.lock().unwrap().contains(ctx.webview_label());
            let tab = ctx.webview_label().to_string();
            std::thread::spawn(move || {
                mesh::set_lane(lane);
                web3::set_private(private);
                web3::set_tab(if tab.starts_with("tab-") { &tab } else { "" });
                responder.respond(web3::handle(&s, &request))
            });
        })
        .register_asynchronous_uri_scheme_protocol("arcadewallet", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let label = ctx.webview_label().to_string();
            std::thread::spawn(move || responder.respond(provider::handle(&app, &label, request)));
        })
        .setup(|app| {
            let dir = match test_dir() { Some(d) => d.join("data"), None => app.path().app_data_dir()? };
            vault::private_dir(&dir)?;
            // (Linux, macOS: the browser's folder is the user's alone; the wallet, the mesh key, logins and history are
            // in it. Security review AB-09. A link or another user's folder is refused, and a chmod that fails stops
            // the start, with the reason, instead of going unnoticed.)
            #[cfg(all(unix, not(target_os = "android")))]
            if let Err(why) = vault::check_home(&dir) {
                use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
                eprintln!("Arcade Browser: {why}");
                app.dialog().message(why).title("Arcade Browser can't start").kind(MessageDialogKind::Error).blocking_show();
                std::process::exit(1);
            }
            // (Only when a developer turned it on in Settings: off by default, read at start.)
            if read_store(&dir, "settings")["freeze_log"] == json!(true) {
                watch::start(app.handle(), &dir);
            }
            // (The node's wallet, when it's turned on: a profile of its own.)
            let state = engine(nodewallet::profile_dir(dir));
            app.manage(state);
            app.manage(background::Background::default());
            app.manage(default::Links::of_start());
            work(app.handle());
            frame_window(app.handle(), "main", "index.html", None)?;
            background::start(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            tab_new, tab_show, tab_ratio, tab_mute, win_full, frame_over, tab_close, tab_go, tab_do, tab_zoom, tab_find, devtools_dock, fav_icon, layout, save_as, theme_state, theme_set, store_get, store_put, mesh_status,
            mesh_set_peers, mesh_set_dev, relay_state, relay_set, node_wallet_get, node_wallet_set, arcade_id_state, arcade_id_start, arcade_id_poll, arcade_id_cancel, arcade_id_prove, arcade_id_forget, update_state, update_check, update_now, background_set, default_browser, links_take, mesh_set_local, mesh_x, pop_show, pop_make, pop_hide, sheet_show, sheet_hide, open_file, open_test_page, win_drag, win_detach, win_adopted, sessions_left, cache_state, cache_set, cache_clear, wallet_tag_check, wallet_first_arcade, wallet_claim_tag, wallet_state, wallet_new_words, wallet_import, wallet_unlock, wallet_lock, wallet_lock_after, wallet_forget,
            saves_list, saves_forget, freeze_log_read, wallet_addresses, wallet_balance, wallet_balances, wallet_add, wallet_drop, people_state, people_suggested, people_search, people_follow, msg, profile_state, glance_get, glance_keep, glance_balance, glance_profile, wallet_pending, wallet_pending_words, wallet_pending_save, t20_review, t20_go, t20_list, profile_publish, profile_addresses, profile_hide, profile_picture, wallet_send, wallet_split_coins, wallet_split, wallet_kinds, wallet_set_kind, wallet_resolve, wallet_give, wallet_give_send, hold_texts, hold_dunes, wallet_set_tag, approve, grants_list, grants_revoke, autopay_list, autopay_off, pw_list, pw_forget, pw_never, pw_state, nft_still
        ])
        .run(tauri::generate_context!())
        .expect("error while running Arcade Browser");
}

#[allow(dead_code)]
fn _web3_url(url: &tauri::Url) -> bool {
    is_web3(url)
}

#[cfg(all(test, not(feature = "phone")))]
mod split_tests {
    use super::*;

    #[test]
    fn the_two_panes_fill_the_page_area_round_the_divider() {
        let l = Layout { top: 116.0, left: 0.0, right: 0.0, bottom: 0.0, overlay: false };
        let ((lx, ly, lw, lh), (rx, ry, rw, rh)) = panes(1200.0, 800.0, &l, 0.5);
        // The ring's room round each, the divider between (app.js drawSplit draws them from the same sums).
        assert_eq!((lx, ly), (GLOW, 116.0 + GLOW));
        assert_eq!(lx + lw + GLOW + DIVIDER + GLOW, rx);
        assert_eq!(rx + rw + GLOW, 1200.0);
        assert_eq!((ly, lh), (ry, rh));
        assert_eq!(ly + lh + GLOW, 800.0);
        // The divider stays between a fifth and four fifths, whatever it's dragged to.
        let ((_, _, w1, _), _) = panes(1200.0, 800.0, &l, 0.01);
        let ((_, _, w2, _), _) = panes(1200.0, 800.0, &l, 0.2);
        assert_eq!(w1, w2);
        // With the side panel and docked developer tools.
        let l = Layout { top: 116.0, left: 0.0, right: 420.0, bottom: 348.0, overlay: false };
        let (_, (rx, _, rw, rh)) = panes(1600.0, 1000.0, &l, 0.6);
        assert_eq!(rx + rw + GLOW, 1600.0 - 420.0);
        assert_eq!(116.0 + GLOW + rh + GLOW, 1000.0 - 348.0);
    }
}
