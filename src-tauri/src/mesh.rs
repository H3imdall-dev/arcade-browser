//! The browser on the Arcade mesh, as a light client (lightsvc.rs in arcaded): one main link to an arcade (the user's
//! own arcade on this computer first only when they turn that on, then any arcades they added, then ones found through
//! the public seeds), and links to others when the main one can't answer something (helpers). Only arcades whose
//! operator has a registered @name are asked anything (dial): the mesh answers those in full, others only in part.
//! An arcade answers a link's questions one at a time and refuses past 60 in 10 s, so each link sends only a few at
//! once, pages before pictures, and what it refused for now is asked again. Content by id waits in one queue that every
//! link takes from: a gallery of hundreds of pictures comes over all of them, and never holds up the next page.

use arcade_mesh::link::{Frame, Link};
use ed25519_dalek::SigningKey;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const NET: &str = "arcade-main";
/// The arcade on this computer (its mesh port): tried first only when the user turns it on (Mesh & settings), so the
/// browser stands alone by default, on the public arcades like a computer without Arcade.
pub const LOCAL: &[&str] = &["127.0.0.1:8421"];
/// Where looking for arcades starts: public ones (the seeds every arcade dials, meshsvc.rs SEEDS, but pepecoinarcade.com: the user's choice, 15 Dec).
pub const SEEDS: &[&str] = &[
    "156.67.28.112:8421",
    "207.244.232.43:8421",
    "wss://ashburn.martinseeger.com/mesh",
    "147.124.204.26:8421",
];
/// More places to start from on a phone, which knows no arcades yet when the seeds don't answer (android/starters.txt,
/// one address a line). They're looked at as any arcade is: no registered @name, no link.
#[cfg(feature = "phone")]
const STARTERS: &str = include_str!("../../android/starters.txt");
#[cfg(not(feature = "phone"))]
const STARTERS: &str = "";
/// How long a question the main arcade can't answer waits for helper links to come up.
const HELPER_WAIT: Duration = Duration::from_secs(10);
/// Other arcades linked beside the main one at most, and how long one is kept unused.
const HELPERS: usize = 2;
const HELPER_IDLE: Duration = Duration::from_secs(300);
/// Told-of addresses dialed at once.
const DIALS: usize = 12;
const SCOUT_EVERY: Duration = Duration::from_secs(1800);
const UNNAMED_FOR: Duration = Duration::from_secs(600);
/// Found arcades remembered.
const KNOWN_MOST: usize = 32;
/// Errors another arcade's answer wouldn't change.
const FINAL: &[&str] = &["is not claimed", "unknown chain", "not an explorer read"];
/// What an arcade says when there is no such thing: an answer too, though it comes as an error.
const NONE: &[&str] = &["is not claimed", "no token", "no dune"];
/// An arcade's answer to one without an @name it could check. With one, another arcade may know it (an arcade that
/// doesn't keep ARCADE can't look it up).
const NEED: &str = "index data is only shared";
const APP: &str = "Arcade Browser";
const ASK_TIME: Duration = Duration::from_secs(60);
const SLICE: usize = 60 * 1024;
/// Questions out on a link at once (an arcade answers a link's one after another: the next ones are there when it's
/// done), and how many of them may be pictures. More than BUSY of them: another link helps.
const OUT: usize = 8;
const BUSY: usize = 4;
const OUT_LOW: usize = 2;
/// Questions sent on a link in any WINDOW, under an arcade's 60 (lightsvc.rs ASKS_PER_WINDOW); pictures stop sooner.
const WINDOW: Duration = Duration::from_millis(10_500);
const SENDS: usize = 54;
const SENDS_LOW: usize = 44;
/// The longest a picture waits its turn.
const QUEUE_TIME: Duration = Duration::from_secs(900);
/// After "try again in a few seconds": how long until then, and how often at most.
const AGAIN: Duration = Duration::from_secs(3);
const AGAINS: u32 = 8;
/// The answer to a question whose page was left before it was sent.
pub const GONE: &str = "its page was left";

/// Who a question is for: a picture (after everything else), and whether its page was left meanwhile (then it isn't
/// asked any more). Set for the thread that answers a page's request (lib.rs), as its questions are asked on it.
#[derive(Clone, Default)]
pub struct Lane {
    pub low: bool,
    pub gone: Arc<AtomicBool>,
    /// Bytes that came for it so far, counted as they come (the loading page shows them).
    pub got: Arc<std::sync::atomic::AtomicU64>,
}

thread_local!(static LANE: std::cell::RefCell<Lane> = std::cell::RefCell::default());

pub fn set_lane(l: Lane) {
    LANE.with(|x| *x.borrow_mut() = l);
}
pub fn lane() -> Lane {
    LANE.with(|x| x.borrow().clone())
}

/// An arcade's "not now": asked again a little later (lightsvc.rs).
fn later(e: &str) -> bool {
    e.contains("try again in a few seconds") || e.contains("too many questions")
}

pub enum Reply {
    Json(Value),
    Bytes { what: Value, bytes: Vec<u8> },
}

impl Reply {
    pub fn json(self) -> Result<Value, String> {
        match self {
            Reply::Json(v) => Ok(v),
            Reply::Bytes { bytes, .. } => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        }
    }
}

struct Job {
    ask: Value,
    blob: Vec<u8>,
    at: Instant,
    tx: Sender<Result<Reply, String>>,
    lane: Lane,
    /// Not before (an arcade said "try again").
    hold: Option<Instant>,
    agains: u32,
}

impl Job {
    fn new(ask: Value, blob: Vec<u8>) -> (Job, Receiver<Result<Reply, String>>) {
        let (tx, rx) = channel();
        (Job { ask, blob, at: Instant::now(), tx, lane: lane(), hold: None, agains: 0 }, rx)
    }
    fn ready(&self) -> bool {
        self.hold.is_none_or(|t| t <= Instant::now())
    }
}

/// Takes the first job of `q` that may go now: one of a page before a picture, and a picture only when `low`.
fn next_of(q: &mut Vec<Job>, low: bool) -> Option<Job> {
    let i = q.iter().position(|j| !j.lane.low && j.ready()).or_else(|| if low { q.iter().position(Job::ready) } else { None })?;
    Some(q.remove(i))
}

/// Lets go of jobs nobody waits for any more: their page was left, or they waited `most`.
fn weed(q: &mut Vec<Job>, most: Duration, why: &str) {
    q.retain(|j| {
        let e = if j.lane.gone.load(Relaxed) { GONE } else if j.at.elapsed() > most { why } else { return true };
        let _ = j.tx.send(Err(e.into()));
        false
    });
}

#[derive(Clone, Default, Serialize)]
pub struct Status {
    /// "connecting", "linked", "offline"
    pub state: String,
    pub addr: String,
    #[serde(skip)]
    pub node: String,
    /// Linked to the arcade on this computer.
    pub local: bool,
    pub chains: Value,
    /// The arcade's operator's @username, when its `lc hi` says it (shown instead of any address).
    pub name: Option<String>,
    /// The arcade's release ("v0.1.230"), when its `lc hi` says it.
    pub node_version: String,
    pub since: u64,
    pub error: String,
    /// The @handle proven on this link (index reads need one).
    pub handle: Option<String>,
    /// Why the user's @name couldn't be proven (empty when it was, or none is set).
    pub handle_why: String,
    pub answered: u64,
}

pub struct Mesh {
    jobs: Sender<Job>,
    pub status: Mutex<Status>,
    pub identity: SigningKey,
    /// The `op me` frame proving the user's @handle, sent on every link.
    proof: Mutex<Option<Value>>,
    proof_gen: Mutex<u64>,
    pub extra: Mutex<Vec<String>>,
    /// Use the arcade on this computer (LOCAL) first.
    pub use_local: AtomicBool,
    redial: Mutex<bool>,
    /// A helper's one arcade (it dials only that); None for the main link.
    pinned: Option<String>,
    /// Pinned by the user (Settings, Developer: this arcade only): kept linked however long it goes unused.
    pub only: bool,
    /// Helper links, by node id: other arcades with a registered @name, linked once the main one can't answer something
    /// and let go when unused for HELPER_IDLE.
    helpers: Mutex<HashMap<String, Arc<Mesh>>>,
    book: Arc<Mutex<Book>>,
    /// Content asked for by id, taken by whichever link has room (shared with the helpers).
    pool: Arc<Mutex<Vec<Job>>>,
    /// When the oldest question out on this link was sent: an arcade busy with a slow one answers nothing else.
    oldest: Mutex<Option<Instant>>,
    used: Mutex<Instant>,
    stop: AtomicBool,
}

/// An arcade linked and looked at (dial).
struct Linked {
    addr: String,
    link: Link,
    hi: Value,
    release: String,
    held: Held,
}

/// An arcade with a registered @name, found before.
#[derive(Clone, Serialize, serde::Deserialize)]
struct Known {
    addr: String,
    id: String,
    tag: String,
    at: u64,
    /// Its @name confirmed by two other arcades, or an arcade built in or chosen by the user (security review AB-04).
    /// Arcades kept by versions before 0.1.62 were checked by themselves only, so they start unconfirmed.
    #[serde(default)]
    ok: bool,
}

/// How many arcades of one network range (an IPv4 /16, an IPv6 /32, a wss host's domain) the book keeps: one party with
/// many addresses can't fill it (AB-04).
const PER_RANGE: usize = 2;
/// Other arcades that must say an @name is the one an arcade told of by others signed with.
const CONFIRMS: usize = 2;

/// The network range of an arcade's address.
fn range_of(addr: &str) -> String {
    if let Some(h) = addr.strip_prefix("wss://") {
        let host = h.split(['/', ':']).next().unwrap_or("");
        let parts: Vec<&str> = host.rsplit('.').take(2).collect();
        return format!("wss:{}", parts.into_iter().rev().collect::<Vec<_>>().join("."));
    }
    let host = addr.rsplit_once(':').map_or(addr, |(h, _)| h).trim_start_matches('[').trim_end_matches(']');
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v)) => format!("{}.{}", v.octets()[0], v.octets()[1]),
        Ok(std::net::IpAddr::V6(v)) => format!("{:x}:{:x}", v.segments()[0], v.segments()[1]),
        Err(_) => host.to_string(),
    }
}

/// The arcades this browser knows of: addresses only.
#[derive(Default)]
struct Book {
    /// With a registered @name, the last linked first; kept in `file` for the next start.
    known: Vec<Known>,
    /// Told of by arcades (their "addrs").
    heard: Vec<String>,
    /// Looked at and without a registered @name: not looked at again for UNNAMED_FOR.
    unnamed: HashMap<String, Instant>,
    /// Node ids linked now (one link to an arcade at a time).
    linked: HashSet<String>,
    scouted: Option<Instant>,
    /// Per arcade, when it said so and the @names of the browser users linked to it (Arcade's browsers.rs, "lb").
    browsers: HashMap<String, (u64, Vec<String>)>,
    /// When the known arcades were last asked for those (browser_tags).
    asked: Option<Instant>,
    file: Option<PathBuf>,
}

impl Book {
    fn open(file: Option<PathBuf>) -> Book {
        let mut known: Vec<Known> = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // (Kept by an earlier version.)
        known.retain(|k| !LOCAL.contains(&k.addr.as_str()));
        Book { known, file, ..Default::default() }
    }

    fn hear(&mut self, list: &Value) {
        for a in list.as_array().into_iter().flatten().take(50) {
            let (h, p) = (a["h"].as_str().unwrap_or(""), a["p"].as_u64().unwrap_or(0));
            if h.is_empty() || h.len() > 255 || p == 0 || p > 65535 || h.contains("pepecoinarcade.com") {
                continue;
            }
            let at = if h.starts_with("wss://") { h.to_string() } else if h.contains(':') { format!("[{h}]:{p}") } else { format!("{h}:{p}") };
            if self.heard.len() < 256 && !LOCAL.contains(&at.as_str()) && !self.heard.contains(&at) {
                self.heard.push(at);
            }
        }
    }

    /// An arcade's signed list of the browsers linked to it: those with a proven @name.
    fn hear_browsers(&mut self, r: &Value) {
        let (Some(node), Some(at), Some(list)) = (r["node"].as_str(), r["at"].as_u64(), r["list"].as_array()) else { return };
        let newer = self.browsers.get(node).is_none_or(|b| at > b.0);
        if !newer || at > now() + 600 || list.len() > 1024 || self.browsers.len() >= 1024 && !self.browsers.contains_key(node) || !arcade_mesh::canon::verify_json(r, &["sig"], "node", b"") {
            return;
        }
        let tags = list.iter().filter_map(|e| e["tag"].as_str()).filter(|t| t.len() <= 64).map(String::from).collect();
        self.browsers.insert(node.into(), (at, tags));
    }

    /// The told-of addresses worth a look.
    fn heard(&mut self) -> Vec<String> {
        self.unnamed.retain(|_, t| t.elapsed() < UNNAMED_FOR);
        self.heard.iter().filter(|a| !self.unnamed.contains_key(*a)).cloned().collect()
    }

    fn unnamed(&mut self, addr: &str) {
        self.unnamed.insert(addr.to_string(), Instant::now());
        if self.known.iter().any(|k| k.addr == addr) {
            self.known.retain(|k| k.addr != addr);
            self.save();
        }
    }

    /// An arcade whose @name holds. One already in the book goes first (the last linked first); a new one goes last,
    /// and only while its network range has fewer than PER_RANGE others here (AB-04). `ok`: confirmed (see Known).
    fn named(&mut self, addr: &str, id: &str, tag: &str, ok: bool) {
        // The arcade on this computer is only ever the user's choice (`use_local`): remembered here, it would be linked
        // to again with that off.
        if LOCAL.contains(&addr) {
            return;
        }
        let was = self.known.iter().position(|k| k.id == id || k.addr == addr);
        let ok = ok || was.is_some_and(|i| self.known[i].ok && self.known[i].id == id && self.known[i].tag == tag);
        self.known.retain(|k| k.id != id && k.addr != addr);
        let k = Known { addr: addr.into(), id: id.into(), tag: tag.into(), at: now(), ok };
        if was.is_some() {
            self.known.insert(0, k);
        } else {
            let r = range_of(addr);
            if self.known.iter().filter(|k| range_of(&k.addr) == r).count() >= PER_RANGE || self.known.len() >= KNOWN_MOST {
                return;
            }
            self.known.push(k);
        }
        // (Confirmed ones are tried first.)
        self.known.sort_by_key(|k| !k.ok);
        self.known.truncate(KNOWN_MOST);
        self.save();
    }

    /// Whether arcade `id` at `addr` is in the book, confirmed, with @`tag`.
    fn confirmed(&self, id: &str, tag: &str) -> bool {
        self.known.iter().any(|k| k.ok && k.id == id && k.tag == tag)
    }

    fn save(&self) {
        if let (Some(f), Ok(b)) = (&self.file, serde_json::to_vec(&self.known)) {
            let _ = crate::vault::write_private(f, &b);
        }
    }
}

/// A node id marked linked in the book, until dropped.
struct Held {
    book: Arc<Mutex<Book>>,
    id: String,
}

impl Held {
    fn take(book: &Arc<Mutex<Book>>, id: &str) -> Option<Held> {
        book.lock().unwrap().linked.insert(id.to_string()).then(|| Held { book: book.clone(), id: id.to_string() })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.book.lock().unwrap().linked.remove(&self.id);
    }
}

/// The key hash of a plain address, whatever its chain.
pub fn key_hash(a: &str) -> Option<[u8; 20]> {
    let (_, h) = arcade_ledger::address::decode_base58check(a)?;
    h.try_into().ok()
}

/// The @name in an arcade's `op me` and the key hash that signed for it, if the signature holds for node `id`
/// (the words of handlegate.rs).
fn signed_name(id: &str, me: &Value) -> Option<(String, [u8; 20])> {
    let tag = me["tag"].as_str().filter(|t| !t.is_empty())?;
    let p = &me["proof"];
    let (net, addr, sig) = (p["net"].as_str()?, p["addr"].as_str()?, p["sig"].as_str()?);
    let words = format!("arcade operator\nnode {id}\nhandle @{tag}\nchain {net}");
    if !arcade_wallet::keys::verifymessage(addr, sig, arcade_wallet::keys::PEPECOIN_MAGIC, &words) {
        return None;
    }
    Some((tag.to_string(), key_hash(addr)?))
}

/// JSON sent in slices (zlib).
fn unzip(z: &[u8]) -> Result<Value, String> {
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(flate2::read::ZlibDecoder::new(z), 64 << 20), &mut raw).map_err(|e| e.to_string())?;
    serde_json::from_slice(&raw).map_err(|e| e.to_string())
}

/// One JSON question on a link that isn't serving yet (id 0).
fn ask_first(link: &mut Link, ask: Value) -> Result<Value, String> {
    link.send(&Frame::new(json!({"t": "lc", "op": "q", "id": 0, "ask": ask}))).map_err(|e| e.to_string())?;
    let until = Instant::now() + Duration::from_secs(15);
    let mut bytes = Vec::new();
    while Instant::now() < until {
        if !link.ready(Duration::from_millis(250)).map_err(|e| e.to_string())? {
            continue;
        }
        let f = link.recv().map_err(|e| e.to_string())?;
        match f.kind() {
            "ping" => link.send(&Frame::pong(&f)).map_err(|e| e.to_string())?,
            "lc" if f.head["op"] == "a" && f.head["id"] == 0 => {
                if let Some(e) = f.head["err"].as_str() {
                    return Err(e.to_string());
                }
                if !f.head["seq"].is_u64() {
                    return Ok(f.head["result"].clone());
                }
                bytes.extend_from_slice(&f.blob);
                if bytes.len() > 1 << 20 {
                    return Err("too long an answer".into());
                }
                if f.head["end"] == true {
                    return unzip(&bytes);
                }
            }
            _ => {}
        }
    }
    Err("no answer".into())
}

/// Whether a question got its answer (a site's "can't be read here yet", a 5xx, is none).
fn answered(r: &Result<Reply, String>) -> bool {
    match r {
        Ok(Reply::Bytes { what, .. }) => what["code"].as_u64().unwrap_or(200) < 500,
        Ok(_) => true,
        Err(_) => false,
    }
}

/// As [`answered`], or a plain "there is no such thing" (a name nobody has).
fn settled(r: &Result<Reply, String>) -> bool {
    answered(r) || r.as_ref().err().is_some_and(|e| NONE.iter().any(|n| e.contains(n)))
}

/// The chain a question is about: its "chain", or a name site's /site/<chain>/ (/lib/<chain>/). None for content by id.
fn chain_of(ask: &Value) -> Option<String> {
    if let Some(c) = ask["chain"].as_str().filter(|c| !c.is_empty()) {
        return Some(c.to_lowercase());
    }
    if ask["do"] == "site" {
        let p = ask["path"].as_str().unwrap_or("");
        let rest = p.strip_prefix("/site/").or_else(|| p.strip_prefix("/lib/"))?;
        return rest.split('/').next().filter(|c| !c.is_empty()).map(|c| c.to_lowercase());
    }
    None
}

/// Whether an arcade's `lc hi` chains ([{key, net, ...}]) hold `chain` (a key or net).
fn chain_in(chains: &Value, chain: &str) -> bool {
    chains.as_array().is_some_and(|a| a.iter().any(|c| c["key"].as_str() == Some(chain) || c["net"].as_str() == Some(chain)))
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Mesh {
    /// `known`: the file the found arcades' addresses are kept in (None: nowhere).
    pub fn start(identity: SigningKey, extra: Vec<String>, use_local: bool, known: Option<PathBuf>) -> Arc<Mesh> {
        Self::start_with(identity, extra, use_local, None, Arc::new(Mutex::new(Book::open(known))), Default::default(), false)
    }

    /// The browser's mesh linked to the one arcade at `at` only, nothing else (Settings, Developer): for testing a build
    /// of Arcade. It is still looked at as any arcade is (a registered @name, or no link).
    pub fn start_only(identity: SigningKey, at: String, known: Option<PathBuf>) -> Arc<Mesh> {
        Self::start_with(identity, vec![at.clone()], false, Some(at), Arc::new(Mutex::new(Book::open(known))), Default::default(), true)
    }

    /// A mesh linked to the one arcade at `at` only, with a key of its own: for tests on a closed network.
    #[cfg(test)]
    pub(crate) fn pinned_for_test(at: String) -> Arc<Mesh> {
        Mesh::start_with(SigningKey::from_bytes(&rand::random::<[u8; 32]>()), vec![at.clone()], false, Some(at), Arc::new(Mutex::new(Book::open(None))), Default::default(), false)
    }

    fn start_with(identity: SigningKey, extra: Vec<String>, use_local: bool, pinned: Option<String>, book: Arc<Mutex<Book>>, pool: Arc<Mutex<Vec<Job>>>, only: bool) -> Arc<Mesh> {
        let (tx, rx) = channel();
        let m = Arc::new(Mesh {
            jobs: tx,
            status: Mutex::new(Status { state: "connecting".into(), chains: json!([]), ..Default::default() }),
            identity,
            proof: Mutex::new(None),
            proof_gen: Mutex::new(0),
            extra: Mutex::new(extra),
            use_local: AtomicBool::new(use_local),
            redial: Mutex::new(false),
            pinned,
            only,
            helpers: Mutex::new(HashMap::new()),
            book,
            pool,
            oldest: Mutex::new(None),
            used: Mutex::new(Instant::now()),
            stop: AtomicBool::new(false),
        });
        let mm = m.clone();
        std::thread::Builder::new().name(if m.pinned.is_some() { "mesh-helper".into() } else { "mesh".into() }).spawn(move || mm.run(rx)).expect("mesh thread");
        m
    }

    /// This browser's id on the mesh (the words a handle proof signs name it).
    pub fn id(&self) -> String {
        hex::encode(self.identity.verifying_key().to_bytes())
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn set_proof(&self, f: Option<Value>) {
        if f.is_none() {
            self.set(|s| s.handle = None);
        }
        *self.proof.lock().unwrap() = f.clone();
        *self.proof_gen.lock().unwrap() += 1;
        // Helpers prove the same @name on their links (index reads are gated on one).
        for h in self.helpers.lock().unwrap().values() {
            h.set_proof(f.clone());
        }
    }

    /// The `op me` frame proving the user's @name, as sent on every link (rooms.rs sends it on the rooms' link too).
    pub fn proof_frame(&self) -> Option<Value> {
        self.proof.lock().unwrap().clone()
    }

    /// Whether the user has a registered @name to show arcades (a proof this wallet signed for a claim on chain).
    pub fn has_proof(&self) -> bool {
        self.proof.lock().unwrap().is_some()
    }

    pub fn set_handle_why(&self, why: &str) {
        let w = why.to_string();
        self.set(|s| s.handle_why = w);
    }

    /// Drop the link and dial again (the user changed arcades).
    pub fn redial(&self) {
        *self.redial.lock().unwrap() = true;
    }

    /// One question; waits for its answer. The main arcade answers from what it holds or finds on the mesh; a helper
    /// linked already that holds the chain itself goes first, and others are asked when the main one can't say.
    pub fn ask(&self, ask: Value, blob: Vec<u8>) -> Result<Reply, String> {
        if self.pinned.is_some() {
            return self.ask_here(ask, blob);
        }
        match ask["do"].as_str() {
            Some("content") => {
                let r = self.ask_pool(ask.clone());
                // (A picture isn't chased further than that.)
                if answered(&r) || lane().low || r.as_ref().err().is_some_and(|e| e == GONE) {
                    return r;
                }
            }
            // A site's files are many: another link beside this one from the start.
            Some("site") => self.start_helpers(),
            _ => {}
        }
        // What can wait (every chain's balance): another arcade's link that holds the chain, so this one stays free for
        // what the user opened.
        if lane().low && matches!(ask["do"].as_str(), Some("coins")) {
            self.start_helpers();
            let c = chain_of(&ask).unwrap_or_default();
            let other = self.helpers.lock().unwrap().values().find(|h| { let s = h.status(); s.state == "linked" && chain_in(&s.chains, &c) }).cloned();
            if let Some(r) = other.map(|h| h.ask_here(ask.clone(), blob.clone())).filter(answered) {
                return r;
            }
        }
        // This link's arcade is at something slow: another one, if it's free.
        if matches!(ask["do"].as_str(), Some("x" | "site")) && self.slow() {
            let free = self.helpers.lock().unwrap().values().find(|h| h.status().state == "linked" && h.oldest.lock().unwrap().is_none()).cloned();
            if let Some(r) = free.map(|h| h.ask_here(ask.clone(), blob.clone())).filter(settled) {
                return r;
            }
        }
        if let Some(c) = chain_of(&ask).filter(|c| !self.holds(c)) {
            let near = self.helpers.lock().unwrap().values().find(|h| { let s = h.status(); s.state == "linked" && chain_in(&s.chains, &c) }).cloned();
            if let Some(r) = near.map(|h| h.ask_here(ask.clone(), blob.clone())).filter(settled) {
                return r;
            }
        }
        let r = self.ask_here(ask.clone(), blob.clone());
        if answered(&r) || r.as_ref().err().is_some_and(|e| FINAL.iter().any(|f| e.contains(f)) || (e.contains(NEED) && !self.has_proof() && ask["cmd"] != "explorer.tag")) {
            return r;
        }
        for h in self.linked_helpers() {
            let x = h.ask_here(ask.clone(), blob.clone());
            if settled(&x) {
                return x;
            }
        }
        r
    }

    /// The same question to up to `most` different arcades, each by its own link: (its id, what it said).
    pub fn each(&self, ask: &Value, blob: &[u8], most: usize) -> Vec<(String, Result<Reply, String>)> {
        let first = self.ask_here(ask.clone(), blob.to_vec());
        // (Its id once it answered: the question may have waited for the link.)
        let mut out = vec![(self.status().node, first)];
        if most > 1 {
            for h in self.linked_helpers() {
                let id = h.status().node;
                if out.len() < most && !out.iter().any(|(x, _)| *x == id) {
                    out.push((id, h.ask_here(ask.clone(), blob.to_vec())));
                }
            }
        }
        out
    }

    /// Whether the main arcade holds `chain` (a key or net). While it isn't linked yet: yes (the question waits for it).
    fn holds(&self, chain: &str) -> bool {
        let s = self.status.lock().unwrap();
        s.state != "linked" || chain_in(&s.chains, chain)
    }

    /// Start helper links to other arcades with a registered @name (HELPERS of them).
    fn start_helpers(&self) {
        let main = self.status().node;
        let proof = self.proof.lock().unwrap().clone();
        let known = self.book.lock().unwrap().known.clone();
        let mut hs = self.helpers.lock().unwrap();
        hs.retain(|_, h| !h.stopped());
        for k in known.into_iter().filter(|k| k.id != main) {
            if hs.len() >= HELPERS {
                break;
            }
            if !hs.contains_key(&k.id) {
                let h = Self::start_with(self.identity.clone(), Vec::new(), false, Some(k.addr), self.book.clone(), self.pool.clone(), false);
                h.set_proof(proof.clone());
                hs.insert(k.id, h);
            }
        }
    }

    /// Linked helpers, waiting up to HELPER_WAIT for one to link the first time.
    fn linked_helpers(&self) -> Vec<Arc<Mesh>> {
        self.start_helpers();
        let until = Instant::now() + HELPER_WAIT;
        loop {
            let hs: Vec<Arc<Mesh>> = self.helpers.lock().unwrap().values().cloned().collect();
            let found: Vec<_> = hs.iter().filter(|h| h.status().state == "linked").cloned().collect();
            // Not linked yet, and no dial failed yet: still coming up.
            let trying = hs.iter().map(|h| h.status()).any(|s| s.state == "connecting" && s.since == 0 && s.error.is_empty());
            if !found.is_empty() || !trying || Instant::now() >= until {
                return found;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    /// One question over this link.
    fn ask_here(&self, ask: Value, blob: Vec<u8>) -> Result<Reply, String> {
        *self.used.lock().unwrap() = Instant::now();
        let (job, rx) = Job::new(ask, blob);
        self.jobs.send(job).map_err(|_| "the mesh thread stopped".to_string())?;
        rx.recv_timeout(ASK_TIME * 2 + Duration::from_secs(5)).map_err(|_| "no answer from the mesh".to_string())?
    }

    /// Content by id, over whichever link takes it first.
    fn ask_pool(&self, ask: Value) -> Result<Reply, String> {
        let (job, rx) = Job::new(ask, Vec::new());
        let n = {
            let mut q = self.pool.lock().unwrap();
            q.push(job);
            q.len()
        };
        if n > BUSY {
            self.start_helpers();
        }
        rx.recv_timeout(QUEUE_TIME + ASK_TIME).map_err(|_| "no answer from the mesh".to_string())?
    }

    /// Whether this link's arcade has been at one question for a while.
    fn slow(&self) -> bool {
        self.oldest.lock().unwrap().is_some_and(|t| t.elapsed() > Duration::from_millis(1500))
    }

    /// An Explorer read.
    pub fn x(&self, chain: &str, cmd: &str, req: Value) -> Result<Value, String> {
        let mut a = json!({"do": "x", "cmd": cmd, "req": req});
        if !chain.is_empty() {
            a["chain"] = json!(chain);
        }
        self.ask(a, Vec::new())?.json()
    }

    fn set(&self, f: impl FnOnce(&mut Status)) {
        f(&mut self.status.lock().unwrap());
    }

    /// Links to an arcade and serves questions, again and again. Only an arcade whose operator's @name is registered is
    /// ever linked (dial).
    fn run(self: Arc<Self>, rx: Receiver<Job>) {
        let mut waiting: Vec<Job> = Vec::new();
        let mut fails = 0u64;
        while !self.stopped() {
            if let Some(l) = self.find(&rx, &mut waiting) {
                fails = 0;
                let Linked { addr, link, hi, release, held } = l;
                self.set(|s| {
                    s.state = "linked".into();
                    s.local = LOCAL.contains(&addr.as_str());
                    s.addr = addr;
                    s.node = held.id.clone();
                    s.chains = hi["chains"].clone();
                    // Not the arcade's dial name (a host or address), nor its operator: an arcade is shown by its release only.
                    s.name = None;
                    s.node_version = release;
                    s.since = now();
                    s.error.clear();
                    s.handle = None;
                });
                if self.pinned.is_none() {
                    self.scout();
                }
                let e = self.serve(link, &rx, &mut waiting);
                drop(held);
                self.set(|s| {
                    s.state = "connecting".into();
                    s.error = e;
                    s.handle = None;
                });
                continue;
            }
            self.set(|s| s.state = "offline".into());
            fails += 1;
            for _ in 0..(fails * 5).min(60) * 10 {
                if self.stopped() || std::mem::take(&mut *self.redial.lock().unwrap()) {
                    break;
                }
                self.expire(&rx, &mut waiting);
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        self.set(|s| s.state = "offline".into());
    }

    fn stopped(&self) -> bool {
        self.stop.load(Relaxed) || self.pinned.is_some() && !self.only && self.used.lock().unwrap().elapsed() > HELPER_IDLE
    }

    /// An arcade to link to: the user's own first (when turned on), then those they added, then ones found before, then
    /// the seeds, then every arcade the seeds and the others told of.
    fn find(self: &Arc<Self>, rx: &Receiver<Job>, waiting: &mut Vec<Job>) -> Option<Linked> {
        self.set(|s| s.state = "connecting".into());
        if let Some(p) = &self.pinned {
            return self.race(vec![p.clone()], rx, waiting);
        }
        // Helper links are let go first: one of their arcades may be the one to link to now.
        let hs: Vec<Arc<Mesh>> = self.helpers.lock().unwrap().drain().map(|(_, h)| h).collect();
        hs.iter().for_each(|h| h.stop.store(true, Relaxed));
        let until = Instant::now() + Duration::from_secs(2);
        while hs.iter().any(|h| h.status().state == "linked") && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut steps: Vec<Vec<String>> = Vec::new();
        if self.use_local.load(Relaxed) {
            steps.push(LOCAL.iter().map(|a| a.to_string()).collect());
        }
        steps.extend(self.extra.lock().unwrap().iter().map(|a| vec![a.clone()]));
        // Confirmed arcades of the book, then the built-in ones, then those not confirmed yet (AB-04).
        let (ok, unsure): (Vec<Known>, Vec<Known>) = self.book.lock().unwrap().known.iter().cloned().partition(|k| k.ok);
        steps.extend(ok.chunks(3).map(|c| c.iter().map(|k| k.addr.clone()).collect()));
        steps.push(SEEDS.iter().copied().chain(STARTERS.lines().map(str::trim).filter(|a| !a.is_empty())).map(String::from).collect());
        steps.extend(unsure.chunks(3).map(|c| c.iter().map(|k| k.addr.clone()).collect()));
        let mut tried: HashSet<String> = HashSet::new();
        for s in steps {
            let s: Vec<String> = s.into_iter().filter(|a| tried.insert(a.clone())).collect();
            if let Some(l) = self.race(s, rx, waiting) {
                return Some(l);
            }
        }
        for _ in 0..3 {
            let heard: Vec<String> = self.book.lock().unwrap().heard().into_iter().filter(|a| tried.insert(a.clone())).collect();
            for part in heard.chunks(DIALS) {
                if let Some(l) = self.race(part.to_vec(), rx, waiting) {
                    return Some(l);
                }
            }
        }
        None
    }

    /// Dials `addrs` at once; the first that may be linked (the others are let go).
    fn race(self: &Arc<Self>, addrs: Vec<String>, rx: &Receiver<Job>, waiting: &mut Vec<Job>) -> Option<Linked> {
        let (tx, got) = channel();
        for a in addrs {
            let (me, tx) = (self.clone(), tx.clone());
            let _ = std::thread::Builder::new().name("mesh-dial".into()).spawn(move || {
                let _ = tx.send(me.dial(&a));
            });
        }
        drop(tx);
        loop {
            match got.recv_timeout(Duration::from_millis(200)) {
                Ok(Ok(l)) => return Some(l),
                Ok(Err(e)) => self.set(|s| s.error = e),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => self.expire(rx, waiting),
                Err(_) => return None,
            }
        }
    }

    /// Looks once in a while, beside the link, for other arcades with a registered @name, so there is another to turn
    /// to when this one can't answer or goes. Each is let go at once.
    fn scout(self: &Arc<Self>) {
        {
            let mut b = self.book.lock().unwrap();
            if b.scouted.is_some_and(|t| t.elapsed() < SCOUT_EVERY) {
                return;
            }
            b.scouted = Some(Instant::now());
        }
        let me = self.clone();
        let _ = std::thread::Builder::new().name("mesh-scout".into()).spawn(move || {
            let mut seen: HashSet<String> = me.book.lock().unwrap().known.iter().filter(|k| k.ok).map(|k| k.addr.clone()).collect();
            for _ in 0..2 {
                let todo: Vec<String> = {
                    let mut b = me.book.lock().unwrap();
                    let unsure: Vec<String> = b.known.iter().filter(|k| !k.ok).map(|k| k.addr.clone()).collect();
                    unsure.into_iter().chain(b.heard()).filter(|a| seen.insert(a.clone())).collect()
                };
                for part in todo.chunks(DIALS) {
                    std::thread::scope(|s| {
                        for a in part {
                            s.spawn(|| drop(me.dial(a)));
                        }
                    });
                }
            }
        });
    }

    /// The @names of the arcades found so far.
    /// Whether `addr` is an arcade in the book (each checked for an operator with a registered @name): the only ones a
    /// relay passes links to (relay.rs).
    pub fn is_named(&self, addr: &str) -> bool {
        self.book.lock().unwrap().known.iter().any(|k| k.addr == addr)
    }

    pub fn named(&self) -> Vec<String> {
        self.book.lock().unwrap().known.iter().map(|k| k.tag.clone()).collect()
    }

    /// The @names of people using a browser on the mesh. Each arcade tells its own at link-up, so the known ones not
    /// linked now are looked at once in a while, for a few seconds, and let go.
    pub fn browser_tags(self: &Arc<Self>) -> Vec<String> {
        let look: Vec<String> = {
            let mut b = self.book.lock().unwrap();
            if b.asked.is_some_and(|t| t.elapsed() < SCOUT_EVERY) {
                Vec::new()
            } else {
                b.asked = Some(Instant::now());
                b.known.iter().filter(|k| !b.linked.contains(&k.id)).take(DIALS).map(|k| k.addr.clone()).collect()
            }
        };
        let (tx, done) = channel();
        for a in look {
            let (me, tx) = (self.clone(), tx.clone());
            let _ = std::thread::Builder::new().name("mesh-look".into()).spawn(move || {
                drop(me.dial(&a));
                let _ = tx.send(());
            });
        }
        drop(tx);
        let until = Instant::now() + Duration::from_secs(5);
        while done.recv_timeout(until.saturating_duration_since(Instant::now())).is_ok() {}
        let mut v: Vec<String> = self.book.lock().unwrap().browsers.values().flat_map(|b| b.1.clone()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// While not linked: questions that waited too long are told so.
    fn expire(&self, rx: &Receiver<Job>, waiting: &mut Vec<Job>) {
        waiting.extend(rx.try_iter());
        let why = "no arcade on the mesh could be reached";
        weed(waiting, ASK_TIME, why);
        if self.pinned.is_none() && !self.helpers.lock().unwrap().values().any(|h| h.status().state == "linked") {
            weed(&mut self.pool.lock().unwrap(), ASK_TIME, why);
        }
    }

    /// Links to `addr` and looks who runs it before anything else is asked: an arcade says its operator's @name, signed
    /// by the key that holds it (handlegate.rs `op me`), as soon as a link is up. Without a name, or with one that isn't
    /// registered to that key, the link is dropped; only the arcades it told of are kept, to look at next. So questions
    /// go only to arcades the rest of the mesh answers in full.
    fn dial(&self, addr: &str) -> Result<Linked, String> {
        self.dial_at(addr).map_err(|e| format!("{addr}: {e}"))
    }

    fn dial_at(&self, addr: &str) -> Result<Linked, String> {
        let unnamed = |why: &str| {
            self.book.lock().unwrap().unnamed(addr);
            Err(why.to_string())
        };
        // (An address another arcade told of must be a public one.)
        let given = LOCAL.contains(&addr) || SEEDS.contains(&addr) || STARTERS.lines().any(|l| l.trim() == addr) || self.extra.lock().unwrap().iter().any(|a| a == addr) || self.only && self.pinned.as_deref() == Some(addr);
        let link = if given { Link::dial(addr, NET, &self.identity, None) } else { Link::dial_checked(addr, NET, &self.identity, None, &arcade_chain::p2p::public_ip) };
        // Not reachable from here (a network that blocks the mesh port, an address this network can't route): through a
        // browser relay an arcade listed (relay.rs), end-to-end encrypted with the arcade all the same.
        let mut link = match link {
            Ok(l) => l,
            // (Only while no arcade is linked: a browser that has one doesn't send its scouting through relays.)
            Err(e) if self.status().state != "linked" && !LOCAL.contains(&addr) => crate::relay::through(addr, &self.identity).map_err(|r| format!("{e} (and {r})"))?,
            Err(e) => return Err(e.to_string()),
        };
        let held = Held::take(&self.book, &link.peer_id).ok_or("already linked to it")?;
        link.set_read_timeout(Duration::from_secs(45)).map_err(|e| e.to_string())?;
        // An ordinary mesh link; `lc hi` moves it to the arcade's light pool (lightsvc.rs, v0.1.230).
        link.send(&Frame::new(json!({"t": "lc", "op": "hi", "app": APP, "v": crate::update::version()}))).map_err(|e| e.to_string())?;
        let until = Instant::now() + Duration::from_secs(12);
        let mut me = Value::Null;
        let hi = loop {
            if Instant::now() > until {
                return Err("this arcade doesn't serve light clients yet (an older version)".into());
            }
            if !link.ready(Duration::from_millis(250)).map_err(|e| e.to_string())? {
                continue;
            }
            let f = link.recv().map_err(|e| e.to_string())?;
            match f.kind() {
                "ping" => link.send(&Frame::pong(&f)).map_err(|e| e.to_string())?,
                "addrs" => self.book.lock().unwrap().hear(&f.head["a"]),
                "lb" => self.book.lock().unwrap().hear_browsers(&f.head),
                "op" if f.head["op"] == "me" => me = f.head,
                "lc" if f.head["op"] == "hi" => {
                    if let Some(e) = f.head["err"].as_str() {
                        return Err(e.to_string());
                    }
                    break f.head;
                }
                _ => {}
            }
        };
        // (A test's own arcade, with no @name: never in the browser.)
        #[cfg(test)]
        if std::env::var("TEST_ARCADE").is_ok_and(|a| a == addr) {
            return Ok(Linked { addr: addr.to_string(), link, hi, release: String::new(), held });
        }
        // (`op me` is among the first frames of a link, before any answer.)
        let Some((tag, by)) = signed_name(&link.peer_id, &me) else { return unnamed("its operator has no registered @name") };
        match ask_first(&mut link, json!({"do": "x", "cmd": "explorer.tag", "req": {"tag": tag}})) {
            Ok(t) if key_hash(t["home_address"].as_str().unwrap_or("")) == Some(by) => {}
            Ok(_) => return unnamed("its operator's @name is registered to someone else"),
            Err(e) if e.contains("is not claimed") => return unnamed("its operator's @name isn't registered"),
            Err(e) => return Err(format!("its operator's @name couldn't be checked: {e}")),
        }
        // An arcade told of by others answers for its own @name above; two other arcades must say the same before it's
        // used (AB-04). Built-in and chosen ones, and those confirmed so before, are taken at their word.
        let ok = given || self.book.lock().unwrap().confirmed(&link.peer_id, &tag);
        if !ok {
            match self.confirm_name(&tag, by, &link.peer_id) {
                Ok(n) if n >= CONFIRMS => {}
                Ok(_) => return Err("its operator's @name isn't confirmed by two other arcades yet".into()),
                Err(e) => return unnamed(&e),
            }
        }
        self.book.lock().unwrap().named(addr, &link.peer_id, &tag, true);
        // A release tag ("v0.1.230").
        let release = me["release"].as_str().filter(|v| v.starts_with('v')).unwrap_or("").chars().take(24).collect();
        Ok(Linked { addr: addr.to_string(), link, hi, release, held })
    }

    /// How many other linked arcades (this link and its helpers, never arcade `not`) say @`tag` is held by key hash `by`;
    /// Err when one says it's someone else's or not registered.
    fn confirm_name(&self, tag: &str, by: [u8; 20], not: &str) -> Result<usize, String> {
        let ask = json!({"do": "x", "cmd": "explorer.tag", "req": {"tag": tag}});
        let mut asked: Vec<(String, Arc<Mesh>)> = Vec::new();
        // (Only the main link has helpers; a helper's own dials are of arcades already in the book.)
        // (While this one isn't linked, it is looking for an arcade: helpers then would hold the arcades it may link to.)
        let main = (self.pinned.is_none() || self.only) && self.status().state == "linked";
        let hs: Vec<Arc<Mesh>> = if main { self.linked_helpers() } else { Vec::new() };
        for h in hs {
            let id = h.status().node;
            if id != not && h.status().state == "linked" && !asked.iter().any(|(x, _)| *x == id) {
                asked.push((id, h));
            }
        }
        let mut agree = 0;
        let here = self.status();
        let mine = (here.state == "linked" && here.node != not && !asked.iter().any(|(x, _)| *x == here.node)).then(|| self.ask_here(ask.clone(), Vec::new()));
        for r in mine.into_iter().chain(asked.iter().map(|(_, h)| h.ask_here(ask.clone(), Vec::new()))) {
            match r.and_then(|r| r.json()) {
                Ok(t) if key_hash(t["home_address"].as_str().unwrap_or("")) == Some(by) => agree += 1,
                Ok(_) => return Err("its operator's @name is registered to someone else".into()),
                Err(e) if e.contains("is not claimed") => return Err("its operator's @name isn't registered".into()),
                Err(_) => {}
            }
        }
        Ok(agree)
    }

    fn serve(&self, mut link: Link, rx: &Receiver<Job>, waiting: &mut Vec<Job>) -> String {
        struct Pending {
            job: Job,
            sent: Instant,
            seq: u64,
            what: Value,
            bytes: Vec<u8>,
        }
        let mut pending: HashMap<u64, Pending> = HashMap::new();
        let mut next_id = 1u64;
        let mut sent_proof = u64::MAX;
        let mut last_ping = Instant::now();
        let mut ping_n = 0u64;
        // When each question frame of the last WINDOW went out, and until when pictures wait (an arcade said "later").
        let mut sends: std::collections::VecDeque<Instant> = Default::default();
        let mut rest = Instant::now();
        let fail = |pending: &mut HashMap<u64, Pending>, e: &str| {
            *self.oldest.lock().unwrap() = None;
            for (_, p) in pending.drain() {
                let _ = p.job.tx.send(Err(format!("the link to the arcade dropped ({e}): try again")));
            }
        };
        loop {
            if self.stopped() || std::mem::take(&mut *self.redial.lock().unwrap()) {
                fail(&mut pending, "redial");
                return "redialing".into();
            }
            let g = *self.proof_gen.lock().unwrap();
            if g != sent_proof {
                sent_proof = g;
                if let Some(p) = self.proof.lock().unwrap().clone() {
                    let tag = p["tag"].as_str().map(String::from);
                    if let Err(e) = link.send(&Frame::new(p)) {
                        fail(&mut pending, &e.to_string());
                        return e.to_string();
                    }
                    // Signed by the wallet that holds the @name and sent on this link: the arcade checks it
                    // against the chain's claim (it answers nothing; reads it gates then open).
                    self.set(|s| s.handle = tag);
                }
            }
            waiting.extend(rx.try_iter());
            weed(waiting, ASK_TIME, "the arcade took too long to answer");
            weed(&mut self.pool.lock().unwrap(), QUEUE_TIME, "the arcades were too busy to send it");
            while sends.front().is_some_and(|t| t.elapsed() > WINDOW) {
                sends.pop_front();
            }
            while pending.len() < OUT && sends.len() < SENDS {
                let low = pending.len() < OUT_LOW && sends.len() < SENDS_LOW && Instant::now() >= rest;
                let Some(job) = next_of(waiting, true).or_else(|| next_of(&mut self.pool.lock().unwrap(), low)) else { break };
                *self.used.lock().unwrap() = Instant::now();
                sends.extend((0..job.blob.len().div_ceil(SLICE).max(1)).map(|_| Instant::now()));
                let id = next_id;
                next_id += 1;
                let r = if job.blob.is_empty() {
                    link.send(&Frame::new(json!({"t": "lc", "op": "q", "id": id, "ask": job.ask})))
                } else {
                    let mut at = 0;
                    let mut seq = 0u64;
                    loop {
                        let end = (at + SLICE).min(job.blob.len());
                        let mut head = json!({"t": "lc", "op": "q", "id": id, "seq": seq, "end": end == job.blob.len()});
                        if seq == 0 {
                            head["ask"] = job.ask.clone();
                        }
                        let r = link.send(&Frame { head, blob: job.blob[at..end].to_vec() });
                        if r.is_err() || end == job.blob.len() {
                            break r;
                        }
                        at = end;
                        seq += 1;
                    }
                };
                if let Err(e) = r {
                    let _ = job.tx.send(Err(e.to_string()));
                    fail(&mut pending, &e.to_string());
                    return e.to_string();
                }
                pending.insert(id, Pending { job, sent: Instant::now(), seq: 0, what: Value::Null, bytes: Vec::new() });
            }
            pending.retain(|_, p| {
                if p.sent.elapsed() > ASK_TIME {
                    let _ = p.job.tx.send(Err("the arcade took too long to answer".into()));
                    false
                } else {
                    true
                }
            });
            *self.oldest.lock().unwrap() = pending.values().map(|p| p.sent).min();
            if last_ping.elapsed() > Duration::from_secs(15) {
                last_ping = Instant::now();
                ping_n += 1;
                if let Err(e) = link.send(&Frame::new(json!({"t": "ping", "n": format!("b{ping_n}")}))) {
                    fail(&mut pending, &e.to_string());
                    return e.to_string();
                }
            }
            match link.ready(Duration::from_millis(25)) {
                Ok(false) => continue,
                Ok(true) => {}
                Err(e) => {
                    fail(&mut pending, &e.to_string());
                    return e.to_string();
                }
            }
            let f = match link.recv() {
                Ok(f) => f,
                Err(e) => {
                    fail(&mut pending, &e.to_string());
                    return e.to_string();
                }
            };
            match f.kind() {
                "ping" => {
                    let _ = link.send(&Frame::pong(&f));
                }
                "lb" => self.book.lock().unwrap().hear_browsers(&f.head),
                "lc" if f.head["op"] == "a" => {
                    let Some(id) = f.head["id"].as_u64() else { continue };
                    let Some(p) = pending.get_mut(&id) else { continue };
                    if let Some(e) = f.head["err"].as_str() {
                        let mut job = pending.remove(&id).unwrap().job;
                        // Told "too many" after a few: the arcade lost count of this link (it forgets a light client
                        // when any link of its ends, such as one to its other address). Linked anew, nothing is lost.
                        if e.contains("too many questions") && sends.len() < SENDS / 2 && job.agains < AGAINS && job.ask["do"] != "send" {
                            job.agains += 1;
                            waiting.push(job);
                            let ids: Vec<u64> = pending.iter().filter(|(_, p)| p.job.ask["do"] != "send").map(|(id, _)| *id).collect();
                            waiting.extend(ids.iter().filter_map(|id| pending.remove(id)).map(|p| p.job));
                            fail(&mut pending, "relinking");
                            return "relinking".into();
                        }
                        // (A payment is never sent twice by itself.)
                        if later(e) && job.agains < AGAINS && job.ask["do"] != "send" {
                            job.agains += 1;
                            job.hold = Some(Instant::now() + AGAIN);
                            rest = Instant::now() + AGAIN;
                            if job.ask["do"] == "content" { self.pool.lock().unwrap().push(job) } else { waiting.push(job) }
                            continue;
                        }
                        let _ = job.tx.send(Err(e.to_string()));
                        continue;
                    }
                    if !f.head["seq"].is_u64() {
                        let p = pending.remove(&id).unwrap();
                        self.set(|s| s.answered += 1);
                        let _ = p.job.tx.send(Ok(Reply::Json(f.head["result"].clone())));
                        continue;
                    }
                    if f.head["seq"].as_u64() != Some(p.seq) || p.bytes.len() + f.blob.len() > 24 << 20 {
                        let p = pending.remove(&id).unwrap();
                        let _ = p.job.tx.send(Err("a broken answer".into()));
                        continue;
                    }
                    if p.seq == 0 {
                        p.what = f.head["what"].clone();
                    }
                    p.seq += 1;
                    p.bytes.extend_from_slice(&f.blob);
                    p.job.lane.got.fetch_add(f.blob.len() as u64, Relaxed);
                    if f.head["end"] != true {
                        continue;
                    }
                    let p = pending.remove(&id).unwrap();
                    self.set(|s| s.answered += 1);
                    let r = if p.what["z"] == true {
                        unzip(&p.bytes).map(Reply::Json)
                    } else {
                        Ok(Reply::Bytes { what: p.what, bytes: p.bytes })
                    };
                    let _ = p.job.tx.send(r);
                }
                // The arcade checked our handle proof: it says nothing back, so a gated read tells.
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_name_their_chain() {
        assert_eq!(chain_of(&json!({"do": "x", "chain": "doge", "cmd": "explorer.site"})).as_deref(), Some("doge"));
        assert_eq!(chain_of(&json!({"do": "site", "path": "/site/doge/heimdall.doge/"})).as_deref(), Some("doge"));
        assert_eq!(chain_of(&json!({"do": "site", "path": "/lib/pep/x/"})).as_deref(), Some("pep"));
        assert_eq!(chain_of(&json!({"do": "site", "path": "/site//yours.mesh/"})), None);
        assert_eq!(chain_of(&json!({"do": "content", "id": "ab"})), None);
        let hi = json!([{"key": "pep", "net": "pepecoin-main"}, {"key": "doge", "net": "dogecoin-main"}]);
        assert!(chain_in(&hi, "doge") && chain_in(&hi, "dogecoin-main") && !chain_in(&hi, "ltc"));
        assert!(!SEEDS.iter().any(|s| s.contains("pepecoinarcade")));
    }

    #[test]
    fn pages_go_before_pictures() {
        let job = |n: u64, low: bool| {
            set_lane(Lane { low, ..Default::default() });
            Job::new(json!(n), Vec::new())
        };
        let (a, ra) = job(1, true);
        let (b, _rb) = job(2, true);
        let (mut c, _rc) = job(3, false);
        let (d, _rd) = job(4, false);
        set_lane(Lane::default());
        c.hold = Some(Instant::now() + Duration::from_secs(9));
        let left = a.lane.gone.clone();
        let mut q = vec![a, b, c, d];
        assert_eq!(next_of(&mut q, false).unwrap().ask, 4);
        assert!(next_of(&mut q, false).is_none(), "the page's job is held, pictures may not go");
        left.store(true, Relaxed);
        weed(&mut q, QUEUE_TIME, "late");
        assert_eq!(ra.recv().unwrap().err().unwrap(), GONE);
        assert_eq!(next_of(&mut q, true).unwrap().ask, 2);
        assert!(later("too many questions: wait a few seconds") && !later("no arcade on the mesh has that inscription"));
    }

    #[test]
    fn an_arcades_name_is_checked() {
        let sk = secp256k1::SecretKey::from_slice(&[9u8; 32]).unwrap();
        let pk = secp256k1::PublicKey::from_secret_key(secp256k1::SECP256K1, &sk);
        let addr = arcade_wallet::keys::p2pkh_address(&pk, 0x71);
        let sig = arcade_wallet::keys::signmessage(&sk, arcade_wallet::keys::PEPECOIN_MAGIC, "arcade operator\nnode aa11\nhandle @martin\nchain peptest");
        let me = |tag: &str| json!({"tag": tag, "proof": {"net": "peptest", "addr": addr, "sig": sig}});
        let (tag, by) = signed_name("aa11", &me("martin")).unwrap();
        // The same key's address on another chain is the same holder.
        assert!(tag == "martin" && key_hash(&arcade_wallet::keys::p2pkh_address(&pk, 0x53)) == Some(by));
        assert!(signed_name("bb22", &me("martin")).is_none() && signed_name("aa11", &me("other")).is_none());
        assert!(signed_name("aa11", &json!({"tag": "martin"})).is_none() && signed_name("aa11", &Value::Null).is_none());
    }

    #[test]
    fn browser_users_are_heard_from_signed_lists_only() {
        use ed25519_dalek::Signer;
        let k = SigningKey::from_bytes(&[7; 32]);
        let list = |at: u64, tag: &str| {
            let mut r = json!({"t": "lb", "v": 1, "node": hex::encode(k.verifying_key().to_bytes()), "at": at, "n": 2, "anon": 1, "list": [{"id": "00", "app": "Arcade Browser 0.1.0", "since": 1, "tag": tag}]});
            r["sig"] = json!(hex::encode(k.sign(&arcade_mesh::canon::signed_bytes(&r, &["sig"], b"")).to_bytes()));
            r
        };
        let mut b = Book::default();
        let t = now();
        b.hear_browsers(&list(t - 5, "ann"));
        b.hear_browsers(&list(t - 9, "old"));
        let mut forged = list(t, "ann");
        forged["list"][0]["tag"] = json!("bob");
        b.hear_browsers(&forged);
        assert_eq!(b.browsers.values().next().unwrap().1, ["ann"]);
        b.hear_browsers(&list(t, "cat"));
        assert_eq!(b.browsers.values().next().unwrap().1, ["cat"]);
    }

    #[test]
    fn every_question_is_one_arcades_take_from_a_browser() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let there = std::fs::read_to_string(dir.join("../arcade-src/crates/arcaded/src/explorer.rs")).unwrap();
        let list = there.split("pub const FORWARDABLE").nth(1).unwrap().split("];").next().unwrap();
        // (Asked in case: explorer.arc_nodes is refused until an Arcade change, and people.rs goes on without it. The
        // HDPlay reads (hdplay.rs, games.rs) are in Arcade V1's HDPlay index change: until it ships, hdplay.rs and
        // findSaves say the arcades need a newer Arcade.)
        let known = ["explorer.arc_nodes", "explorer.hdplay", "explorer.hdplay_saves", "explorer.hdplay_items", "explorer.hdplay_item",
                     "explorer.hdplay_opened", "explorer.hdplay_listings", "explorer.hdplay_sales", "explorer.hdplay_unpaid", "explorer.hdplay_map", "explorer.hdplay_map_listings", "explorer.hdplay_mint", "explorer.hdplay_pick"];
        let mut seen = 0;
        for d in ["src", "web3"] {
            for f in std::fs::read_dir(dir.join(d)).unwrap().flatten() {
                let Ok(t) = std::fs::read_to_string(f.path()) else { continue };
                for q in t.split(['"', '\'']).filter(|q| q.strip_prefix("explorer.").is_some_and(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))) {
                    seen += 1;
                    assert!(list.contains(&format!("\"{q}\"")) || known.contains(&q), "{q} in {:?} is refused to browsers", f.path());
                }
            }
        }
        assert!(seen > 20, "{seen}");
    }

    #[test]
    fn the_arcade_on_this_computer_is_never_remembered() {
        let f = std::env::temp_dir().join(format!("arcade-book-local-{}.json", std::process::id()));
        std::fs::write(&f, format!(r#"[{{"addr":"{}","id":"aa","tag":"me","at":1}},{{"addr":"1.2.3.4:8421","id":"bb","tag":"kiko","at":1}}]"#, LOCAL[0])).unwrap();
        let mut b = Book::open(Some(f.clone()));
        assert_eq!(b.known.iter().map(|k| k.tag.as_str()).collect::<Vec<_>>(), ["kiko"]);
        b.named(LOCAL[0], "aa", "me", true);
        b.hear(&json!([{"h": "127.0.0.1", "p": 8421}, {"h": "5.6.7.8", "p": 8421}]));
        assert!(b.known.len() == 1 && b.heard() == ["5.6.7.8:8421"]);
        let _ = std::fs::remove_file(f);
    }

    #[test]
    fn new_arcades_go_last_and_one_range_cant_fill_the_book() {
        let mut b = Book::open(None);
        b.named("198.51.100.1:8421", "a", "ann", true);
        b.named("198.51.100.2:8421", "b", "bob", true);
        b.named("198.51.200.3:8421", "c", "cat", true);
        assert_eq!(b.known.len(), 2, "a third arcade of 198.51.x.x isn't kept");
        b.named("203.0.113.9:8421", "d", "dan", true);
        assert_eq!(b.known.iter().map(|k| k.tag.as_str()).collect::<Vec<_>>(), ["ann", "bob", "dan"], "the new one goes last");
        b.named("198.51.100.2:8421", "b", "bob", true);
        assert_eq!(b.known[0].tag, "bob", "linked again: first");
        assert_eq!(range_of("wss://a.example.com/mesh"), range_of("wss://b.example.com:443/mesh"));
        assert_eq!(range_of("[2001:db8::1]:1"), range_of("[2001:db8:ffff::2]:1"));
        // Kept by an older version: not confirmed, tried after the confirmed ones.
        let old: Vec<Known> = serde_json::from_str(r#"[{"addr":"192.0.2.1:8421","id":"o","tag":"old","at":1}]"#).unwrap();
        assert!(!old[0].ok);
        assert!(b.confirmed("b", "bob") && !b.confirmed("b", "other") && !b.confirmed("o", "old"));
    }

    #[test]
    fn the_book_keeps_named_arcades_only() {
        let f = std::env::temp_dir().join(format!("arcade-book-{}.json", std::process::id()));
        let mut b = Book::open(Some(f.clone()));
        b.hear(&json!([{"h": "203.0.113.5", "p": 8421}, {"h": "203.0.113.5", "p": 8421}, {"h": "wss://x.example/mesh", "p": 443}, {"h": "wss://pepecoinarcade.com/mesh", "p": 443}, {"h": "2001:db8::1", "p": 1}]));
        assert_eq!(b.heard(), ["203.0.113.5:8421", "wss://x.example/mesh", "[2001:db8::1]:1"]);
        b.named("203.0.113.5:8421", "id1", "kiko", true);
        b.unnamed("wss://x.example/mesh");
        assert_eq!(b.heard().len(), 2);
        assert_eq!(Book::open(Some(f.clone())).known[0].tag, "kiko");
        b.unnamed("203.0.113.5:8421");
        assert!(Book::open(Some(f.clone())).known.is_empty(), "a name given away: forgotten");
        let _ = std::fs::remove_file(f);
        let book = Arc::new(Mutex::new(b));
        let one = Held::take(&book, "n").unwrap();
        assert!(Held::take(&book, "n").is_none());
        drop(one);
        assert!(Held::take(&book, "n").is_some());
    }
}
