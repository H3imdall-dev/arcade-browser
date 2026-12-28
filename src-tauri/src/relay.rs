//! Relay (docs/RELAY-PLAN.md, step 1): this browser passes other browsers' mesh links on to arcades, and links through
//! another browser's relay when it can't reach an arcade itself.
//!
//! A pipe: browser A links to this relay (an ordinary encrypted mesh link), asks `{"t":"rp","op":"to","addr"}`, and this
//! relay dials that arcade and passes bytes both ways (`{"t":"rp","op":"d"}` + up to PIECE bytes). A runs its own link
//! handshake with the arcade inside the pipe (arcade-mesh `Link::handshake_over`), so the relay never has the keys:
//! it can't read, change or pretend to be either side. It passes only to arcades in this browser's book, every one
//! checked for an operator with a registered @name (mesh.rs `dial`), so it is never an open proxy.
//!
//! Being found: while on, the browser tells the arcade it is linked to `lc q {do: "relay", port}`; the arcade dials it
//! back from outside and lists it to others if that works (Arcade V1 relays.rs). Every browser keeps the list the
//! arcade gives (`lc q {do: "relays"}`), so it has relays to try when no arcade answers it.
//!
//! Off until the user turns it on: a computer asks once its wallet is saved and its @name claimed (the frame,
//! "Help the network"); a phone in Settings, and relays only on Wi-Fi unless "I have unlimited data" is ticked.
//!
//! The router: while on, and while "Open the port on my router" is ticked (off until ticked), the port is forwarded on
//! the home router by UPnP (crate::upnp) for an hour at a time, renewed every 20 minutes, removed when either is turned
//! off. Once it is open, the arcade is asked to check again straight away.

use crate::mesh::{Mesh, NET};
use arcade_mesh::link::{Frame, Link, LinkError};
use ed25519_dalek::SigningKey;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The ports a relay listens on: the first free of these (a router forwards one port, so it stays the same).
pub const PORTS: std::ops::RangeInclusive<u16> = 8471..=8479;
/// Bytes in one piece passed on (well inside a link frame's 64 kB).
const PIECE: usize = 32 * 1024;
/// Pipes at once, and from one browser. (An arcade takes 16 browser links from one address, so more would be refused.)
const MAX_PIPES: usize = 16;
const PER_BROWSER: usize = 4;
/// A pipe with nothing passed for this long ends.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// How often the arcade is told again (it lists a relay for 30 minutes), and asked for its relays.
const OFFER_EVERY: Duration = Duration::from_secs(25 * 60);
const LIST_EVERY: Duration = Duration::from_secs(10 * 60);
/// Relays tried for one arcade, and kept.
const TRIES: usize = 3;
const KEPT: usize = 32;
/// The router's forward: asked for an hour, renewed after 20 minutes; a router not found is looked for again after 10.
const LEASE: u32 = 3600;
const RENEW: Duration = Duration::from_secs(20 * 60);
const FIND_AGAIN: Duration = Duration::from_secs(10 * 60);

fn yes() -> bool {
    true
}

/// What the router was asked, for Settings: status (off, trying, opened, none, refused, shared) and why.
#[derive(Default)]
struct Router {
    status: &'static str,
    why: String,
    gw: Option<crate::upnp::Gateway>,
    /// The port forwarded and when.
    mapped: Option<(u16, Instant)>,
    /// The last time the router was looked for and not found.
    missed: Option<Instant>,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Counts {
    questions: u64,
    bytes: u64,
    browsers: u64,
    pipes: u64,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    on: bool,
    unlimited: bool,
    total: Counts,
    today: Counts,
    day: String,
    /// The relays an arcade listed: (key, address).
    relays: Vec<(String, String)>,
    /// Links this browser made through a relay.
    used: u64,
    /// Let the browser open the port on the home router (UPnP).
    #[serde(default = "yes")]
    router: bool,
}

impl Default for Saved {
    fn default() -> Saved {
        Saved { on: false, unlimited: false, total: Counts::default(), today: Counts::default(), day: String::new(), relays: Vec::new(), used: 0, router: false }
    }
}

pub struct Relay {
    file: PathBuf,
    saved: Mutex<Saved>,
    /// Browsers helped today (their keys), so each counts once a day.
    seen: Mutex<HashSet<String>>,
    pipes: Mutex<HashMap<String, usize>>,
    pipes_now: AtomicUsize,
    port: AtomicU16,
    /// A phone on mobile data (or any metered network): told by the phone's shell.
    metered: AtomicBool,
    /// What the arcade said when it dialed back: (reachable, why).
    reach: Mutex<Option<(bool, String)>>,
    last_offer: Mutex<Option<Instant>>,
    /// The last time it asked, no linked arcade knew the relay question (they need a newer Arcade).
    no_checker: Mutex<bool>,
    identity: SigningKey,
    mesh: Arc<Mesh>,
    router: Mutex<Router>,
    /// One round with the router at a time (the loop's, or one a setting change starts).
    router_busy: Mutex<()>,
}

static ME: OnceLock<Arc<Relay>> = OnceLock::new();

fn today() -> String {
    let d = crate::wallet::now() / 86_400;
    format!("{d}")
}

/// Start the relay for this browser (once): its listener and its rounds.
pub fn start(dir: &std::path::Path, mesh: Arc<Mesh>) -> Arc<Relay> {
    ME.get_or_init(|| {
        let file = dir.join("relay.json");
        let saved: Saved = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let r = Arc::new(Relay {
            file,
            saved: Mutex::new(saved),
            seen: Mutex::new(HashSet::new()),
            pipes: Mutex::new(HashMap::new()),
            pipes_now: AtomicUsize::new(0),
            port: AtomicU16::new(0),
            metered: AtomicBool::new(false),
            reach: Mutex::new(None),
            last_offer: Mutex::new(None),
            no_checker: Mutex::new(false),
            identity: mesh.identity.clone(),
            mesh,
            router: Mutex::new(Router::default()),
            router_busy: Mutex::new(()),
        });
        let me = r.clone();
        let _ = std::thread::Builder::new().name("relay".into()).spawn(move || me.run());
        r
    })
    .clone()
}

/// The relays to try for an arcade this browser can't reach (none before `start`).
fn kept() -> Vec<(String, String)> {
    ME.get().map(|r| r.saved.lock().unwrap().relays.clone()).unwrap_or_default()
}

impl Relay {
    fn save(&self) {
        let s = self.saved.lock().unwrap().clone();
        if let Ok(b) = serde_json::to_vec_pretty(&s) {
            let _ = crate::vault::write_private(&self.file, &b);
        }
    }

    /// Relaying now: turned on, and on a phone not on metered data unless the user has unlimited data.
    pub fn active(&self) -> bool {
        let s = self.saved.lock().unwrap();
        s.on && (!self.metered.load(Ordering::Relaxed) || s.unlimited)
    }

    pub fn set(self: &Arc<Self>, on: Option<bool>, unlimited: Option<bool>, router: Option<bool>) {
        {
            let mut s = self.saved.lock().unwrap();
            if let Some(o) = on {
                s.on = o;
            }
            if let Some(u) = unlimited {
                s.unlimited = u;
            }
            if let Some(r) = router {
                s.router = r;
            }
        }
        *self.last_offer.lock().unwrap() = None;
        *self.reach.lock().unwrap() = None;
        self.save();
        // The router at once (opened, or the forward removed), not at the loop's next round.
        let me = self.clone();
        let _ = std::thread::Builder::new().name("relay-router".into()).spawn(move || me.router_round());
    }

    /// One round with the router: the port forwarded while wanted (renewed when due), removed when not.
    fn router_round(&self) {
        let Ok(_one) = self.router_busy.try_lock() else { return };
        let port = self.port.load(Ordering::Relaxed);
        let wanted = self.active() && self.saved.lock().unwrap().router && port != 0;
        let (mapped, gw, missed) = {
            let r = self.router.lock().unwrap();
            (r.mapped, r.gw.clone(), r.missed)
        };
        if !wanted {
            if let (Some((p, _)), Some(g)) = (mapped, gw.as_ref()) {
                let _ = crate::upnp::remove(g, p);
            }
            let mut r = self.router.lock().unwrap();
            r.mapped = None;
            r.status = "off";
            r.why.clear();
            return;
        }
        // Forwarded by hand already (the arcade reached it and it wasn't forwarded here): leave the router be.
        if mapped.is_none() && matches!(*self.reach.lock().unwrap(), Some((true, _))) {
            let mut r = self.router.lock().unwrap();
            r.status = "not needed";
            return;
        }
        if mapped.is_some_and(|(p, at)| p == port && at.elapsed() < RENEW) {
            return;
        }
        if gw.is_none() && missed.is_some_and(|t| t.elapsed() < FIND_AGAIN) {
            return;
        }
        self.router.lock().unwrap().status = "trying";
        let g = match gw {
            Some(g) => g,
            None => match crate::upnp::find(Duration::from_secs(4)) {
                Ok(g) => g,
                Err(e) => {
                    let mut r = self.router.lock().unwrap();
                    (r.status, r.why, r.missed) = ("none", e, Some(Instant::now()));
                    return;
                }
            },
        };
        match crate::upnp::add(&g, port, LEASE) {
            Ok(()) => {
                let shared = crate::upnp::external(&g).ok().is_some_and(|ip| !crate::upnp::public(ip));
                let first = mapped.is_none();
                {
                    let mut r = self.router.lock().unwrap();
                    r.status = if shared { "shared" } else { "opened" };
                    r.why.clear();
                    r.mapped = Some((port, Instant::now()));
                    r.gw = Some(g);
                }
                // Newly open: the arcade checks again now, not in 25 minutes.
                if first {
                    *self.last_offer.lock().unwrap() = None;
                    *self.reach.lock().unwrap() = None;
                }
            }
            Err(e) => {
                let mut r = self.router.lock().unwrap();
                // (The router found may have changed address: look for it again next time.)
                (r.status, r.why, r.gw, r.mapped) = ("refused", e, None, None);
            }
        }
    }

    pub fn set_metered(&self, m: bool) {
        if self.metered.swap(m, Ordering::Relaxed) != m {
            *self.last_offer.lock().unwrap() = None;
        }
    }

    pub fn state(&self) -> Value {
        let mut s = self.saved.lock().unwrap();
        if s.day != today() {
            s.day = today();
            s.today = Counts::default();
            self.seen.lock().unwrap().clear();
        }
        let active = s.on && (!self.metered.load(Ordering::Relaxed) || s.unlimited);
        let port = self.port.load(Ordering::Relaxed);
        let reach = self.reach.lock().unwrap().clone();
        let status = if !s.on {
            "off"
        } else if !active {
            "mobile data"
        } else if port == 0 {
            "no port"
        } else {
            match &reach {
                None if *self.no_checker.lock().unwrap() => "no checker",
                None => "checking",
                Some((true, _)) => "reachable",
                Some((false, _)) => "blocked",
            }
        };
        let (router_status, router_why) = {
            let r = self.router.lock().unwrap();
            (if s.router { if r.status.is_empty() { "trying" } else { r.status } } else { "off" }, r.why.clone())
        };
        json!({
            "on": s.on, "unlimited": s.unlimited, "phone": cfg!(feature = "phone"), "metered": self.metered.load(Ordering::Relaxed),
            "router": s.router, "router_status": router_status, "router_why": router_why,
            "active": active, "status": status, "port": port, "why": reach.map(|r| r.1).unwrap_or_default(),
            "now": self.pipes_now.load(Ordering::Relaxed), "today": s.today, "total": s.total, "relays_known": s.relays.len(), "used": s.used,
        })
    }

    fn count(&self, f: impl Fn(&mut Counts)) {
        let mut s = self.saved.lock().unwrap();
        if s.day != today() {
            s.day = today();
            s.today = Counts::default();
            self.seen.lock().unwrap().clear();
        }
        f(&mut s.today);
        f(&mut s.total);
    }

    /// Listens while the relay is on (a computer asks the system's firewall then, not at every start of a browser that
    /// doesn't relay), and closes the port when it is turned off.
    fn listen(self: Arc<Self>) {
        let mut l: Option<TcpListener> = None;
        loop {
            if !self.active() {
                if l.take().is_some() {
                    self.port.store(0, Ordering::Relaxed);
                }
            } else if l.is_none() {
                l = PORTS.clone().find_map(|p| TcpListener::bind(("0.0.0.0", p)).ok()).filter(|x| x.set_nonblocking(true).is_ok());
                self.port.store(l.as_ref().and_then(|x| x.local_addr().ok()).map(|a| a.port()).unwrap_or(0), Ordering::Relaxed);
            }
            match l.as_ref().map(|x| x.accept()) {
                Some(Ok((s, _))) if s.set_nonblocking(false).is_ok() => {
                    let me = self.clone();
                    let _ = std::thread::Builder::new().name("relay-pipe".into()).spawn(move || me.pipe(s));
                }
                _ => std::thread::sleep(Duration::from_millis(if l.is_some() { 200 } else { 1000 })),
            }
        }
    }

    /// While on, telling the arcade and asking it for relays.
    fn run(self: Arc<Self>) {
        let me = self.clone();
        let _ = std::thread::Builder::new().name("relay-listen".into()).spawn(move || me.listen());
        let mut last_list: Option<Instant> = None;
        let mut saved_at = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(20));
            if last_list.is_none_or(|t| t.elapsed() > LIST_EVERY) {
                if let Some(v) = self.mesh.each(&json!({"do": "relays"}), &[], 4).into_iter().filter_map(|(_, r)| r.and_then(|r| r.json()).ok()).find(|v| v["relays"].is_array()) {
                    let me = self.mesh.id();
                    let list: Vec<(String, String)> = v["relays"].as_array().into_iter().flatten()
                        .filter_map(|x| Some((x["key"].as_str()?.to_string(), x["addr"].as_str()?.to_string())))
                        .filter(|(k, _)| *k != me)
                        .take(KEPT)
                        .collect();
                    if !list.is_empty() {
                        self.saved.lock().unwrap().relays = list;
                        self.save();
                    }
                    last_list = Some(Instant::now());
                }
            }
            // The router first, so the arcade's check finds the port open.
            self.router_round();
            let port = self.port.load(Ordering::Relaxed);
            if self.active() && port != 0 && self.last_offer.lock().unwrap().is_none_or(|t| t.elapsed() > OFFER_EVERY) {
                // Asked of a few linked arcades: the first that checks relays answers. Arcades without the relay change
                // say "unknown question"; when every one does, the user is told so (asked again in a few minutes).
                let answers = self.mesh.each(&json!({"do": "relay", "port": port}), &[], 4);
                let got = answers.into_iter().filter_map(|(_, r)| r.and_then(|r| r.json()).ok()).find(|v| v.get("reachable").is_some());
                let mut reach = self.reach.lock().unwrap();
                match got {
                    Some(v) => {
                        *reach = Some((v["reachable"] == true, v["why"].as_str().unwrap_or("").to_string()));
                        *self.last_offer.lock().unwrap() = Some(Instant::now());
                    }
                    None => {
                        *self.no_checker.lock().unwrap() = true;
                        *self.last_offer.lock().unwrap() = Some(Instant::now() - OFFER_EVERY + Duration::from_secs(300));
                    }
                }
            }
            if saved_at.elapsed() > Duration::from_secs(120) {
                self.save();
                saved_at = Instant::now();
            }
        }
    }

    /// One browser's pipe through this relay.
    fn pipe(self: Arc<Self>, s: TcpStream) {
        let _ = s.set_nodelay(true);
        let Ok(mut link) = Link::handshake(s, NET, &self.identity, false, None) else { return };
        let who = link.peer_id.clone();
        let no = |link: &mut Link, why: &str| {
            let _ = link.send(&Frame::new(json!({"t": "rp", "op": "no", "why": why})));
        };
        let _ = link.set_read_timeout(Duration::from_secs(20));
        // (The arcade's check dials in and leaves at once: no question.)
        let Ok(f) = link.recv() else { return };
        if f.kind() != "rp" || f.head["op"] != "to" {
            return;
        }
        let to = f.head["addr"].as_str().unwrap_or("").to_string();
        if !self.active() {
            return no(&mut link, "this browser isn't relaying now");
        }
        if !self.mesh.is_named(&to) {
            return no(&mut link, "this relay passes links only to arcades with a registered @name it knows");
        }
        {
            let mut p = self.pipes.lock().unwrap();
            if self.pipes_now.load(Ordering::Relaxed) >= MAX_PIPES {
                return no(&mut link, "this relay passes as many links as it can right now");
            }
            let n = p.entry(who.clone()).or_insert(0);
            if *n >= PER_BROWSER {
                return no(&mut link, "this relay already passes enough of your links");
            }
            *n += 1;
        }
        self.pipes_now.fetch_add(1, Ordering::Relaxed);
        let first = self.seen.lock().unwrap().insert(who.clone());
        self.count(|c| {
            c.pipes += 1;
            if first {
                c.browsers += 1;
            }
        });
        let r = self.pass(&mut link, &to);
        if let Err(e) = r {
            no(&mut link, &e);
        }
        let _ = link.send(&Frame::new(json!({"t": "rp", "op": "end"})));
        self.pipes_now.fetch_sub(1, Ordering::Relaxed);
        let mut p = self.pipes.lock().unwrap();
        if let Some(n) = p.get_mut(&who) {
            *n -= 1;
            if *n == 0 {
                p.remove(&who);
            }
        }
    }

    fn pass(&self, link: &mut Link, to: &str) -> Result<(), String> {
        let sa = to.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
        let x = TcpStream::connect_timeout(&sa, Duration::from_secs(10)).map_err(|e| format!("the arcade didn't answer: {e}"))?;
        let _ = x.set_nodelay(true);
        let mut xw = x.try_clone().map_err(|e| e.to_string())?;
        link.send(&Frame::new(json!({"t": "rp", "op": "open"}))).map_err(|e| e.to_string())?;
        let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(64);
        let mut xr = x;
        let _ = std::thread::Builder::new().name("relay-read".into()).spawn(move || {
            let mut b = vec![0u8; PIECE];
            loop {
                match xr.read(&mut b) {
                    Ok(0) | Err(_) => {
                        let _ = tx.send(Vec::new());
                        return;
                    }
                    Ok(n) => {
                        if tx.send(b[..n].to_vec()).is_err() {
                            return;
                        }
                    }
                }
            }
        });
        let mut frames = Frames::default();
        let mut last = Instant::now();
        loop {
            if link.ready(Duration::from_millis(15)).map_err(|e| e.to_string())? {
                let f = link.recv().map_err(|e| e.to_string())?;
                match (f.kind(), f.head["op"].as_str().unwrap_or("")) {
                    ("rp", "d") => {
                        xw.write_all(&f.blob).map_err(|e| e.to_string())?;
                        let q = frames.feed(&f.blob);
                        let n = f.blob.len() as u64;
                        self.count(|c| {
                            c.questions += q;
                            c.bytes += n;
                        });
                        last = Instant::now();
                    }
                    ("rp", "end") => {
                        let _ = xw.shutdown(std::net::Shutdown::Both);
                        return Ok(());
                    }
                    ("ping", _) => link.send(&Frame::pong(&f)).map_err(|e| e.to_string())?,
                    _ => {}
                }
            }
            loop {
                match rx.try_recv() {
                    Ok(b) if b.is_empty() => return Ok(()),
                    Ok(b) => {
                        let n = b.len() as u64;
                        link.send(&Frame { head: json!({"t": "rp", "op": "d"}), blob: b }).map_err(|e| e.to_string())?;
                        self.count(|c| c.bytes += n);
                        last = Instant::now();
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => return Ok(()),
                }
            }
            if last.elapsed() > IDLE {
                let _ = xw.shutdown(std::net::Shutdown::Both);
                return Ok(());
            }
        }
    }
}

/// Counts whole frames in the bytes one side sends (u32 length, then the frame): each frame from a browser is one
/// question (or a slice of one).
#[derive(Default)]
struct Frames {
    head: Vec<u8>,
    left: usize,
}

impl Frames {
    fn feed(&mut self, mut b: &[u8]) -> u64 {
        let mut n = 0;
        while !b.is_empty() {
            if self.left > 0 {
                let k = self.left.min(b.len());
                self.left -= k;
                b = &b[k..];
                continue;
            }
            let k = (4 - self.head.len()).min(b.len());
            self.head.extend_from_slice(&b[..k]);
            b = &b[k..];
            if self.head.len() == 4 {
                self.left = u32::from_be_bytes(self.head[..].try_into().unwrap()) as usize;
                self.head.clear();
                n += 1;
            }
        }
        n
    }
}

/// The browser's side of a pipe: the link to the relay, carrying the arcade link's frames as bytes.
struct Pipe {
    link: Link,
    inbuf: Vec<u8>,
    what: String,
}

fn io_err(e: LinkError) -> io::Error {
    match e {
        LinkError::Io(e) => e,
        e => io::Error::other(e.to_string()),
    }
}

impl Pipe {
    fn take(&mut self) -> Option<Vec<u8>> {
        if self.inbuf.len() < 4 {
            return None;
        }
        let n = u32::from_be_bytes(self.inbuf[..4].try_into().unwrap()) as usize;
        if self.inbuf.len() < 4 + n {
            return None;
        }
        let f = self.inbuf[4..4 + n].to_vec();
        self.inbuf.drain(..4 + n);
        Some(f)
    }
}

impl arcade_mesh::transport::Transport for Pipe {
    fn send(&mut self, body: &[u8]) -> io::Result<()> {
        let mut b = Vec::with_capacity(4 + body.len());
        b.extend_from_slice(&(body.len() as u32).to_be_bytes());
        b.extend_from_slice(body);
        for c in b.chunks(PIECE) {
            self.link.send(&Frame { head: json!({"t": "rp", "op": "d"}), blob: c.to_vec() }).map_err(io_err)?;
        }
        Ok(())
    }
    fn recv(&mut self) -> io::Result<Vec<u8>> {
        loop {
            if let Some(f) = self.take() {
                return Ok(f);
            }
            let f = self.link.recv().map_err(io_err)?;
            match (f.kind(), f.head["op"].as_str().unwrap_or("")) {
                ("rp", "d") => self.inbuf.extend_from_slice(&f.blob),
                ("rp", "end") | ("rp", "no") => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the relay ended the link")),
                ("ping", _) => self.link.send(&Frame::pong(&f)).map_err(io_err)?,
                _ => {}
            }
        }
    }
    fn set_read_timeout(&mut self, d: Duration) -> io::Result<()> {
        self.link.set_read_timeout(d)
    }
    fn wait_readable(&mut self, d: Duration) -> io::Result<bool> {
        if self.inbuf.len() >= 4 && self.inbuf.len() >= 4 + u32::from_be_bytes(self.inbuf[..4].try_into().unwrap()) as usize {
            return Ok(true);
        }
        self.link.ready(d).map_err(io_err)
    }
    fn describe(&self) -> String {
        self.what.clone()
    }
    fn paced(&self) -> bool {
        true
    }
}

/// A link to the arcade at `addr` through one of the relays an arcade listed, for when it can't be dialed directly.
pub fn through(addr: &str, identity: &SigningKey) -> Result<Link, String> {
    let mut why = String::from("no relay known yet");
    for (key, at) in kept().into_iter().take(TRIES) {
        match one(addr, &key, &at, identity) {
            Ok(l) => {
                if let Some(r) = ME.get() {
                    r.saved.lock().unwrap().used += 1;
                }
                return Ok(l);
            }
            Err(e) => why = format!("relay {at}: {e}"),
        }
    }
    Err(why)
}

fn one(addr: &str, key: &str, at: &str, identity: &SigningKey) -> Result<Link, String> {
    let local = std::env::var("ARCADE_RELAY_LOCAL").is_ok_and(|v| v == "1");
    let mut link = if local { Link::dial(at, NET, identity, None) } else { Link::dial_checked(at, NET, identity, None, &arcade_chain::p2p::public_ip) }
        .map_err(|e| e.to_string())?;
    if link.peer_id != key {
        return Err("not the browser the arcade listed".into());
    }
    link.set_read_timeout(Duration::from_secs(15)).map_err(|e| e.to_string())?;
    link.send(&Frame::new(json!({"t": "rp", "op": "to", "addr": addr}))).map_err(|e| e.to_string())?;
    let f = link.recv().map_err(|e| e.to_string())?;
    match (f.kind(), f.head["op"].as_str().unwrap_or("")) {
        ("rp", "open") => {}
        ("rp", "no") => return Err(f.head["why"].as_str().unwrap_or("refused").to_string()),
        _ => return Err("the relay answered something else".into()),
    }
    let pipe = Pipe { link, inbuf: Vec::new(), what: format!("{addr} via relay {at}") };
    Link::handshake_over(Box::new(pipe), NET, identity, true, None).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_counted_across_pieces() {
        let mut f = Frames::default();
        let mut b = Vec::new();
        for n in [5usize, 0, 70_000] {
            b.extend_from_slice(&(n as u32).to_be_bytes());
            b.extend(std::iter::repeat_n(7u8, n));
        }
        let mut seen = 0;
        for c in b.chunks(3) {
            seen += f.feed(c);
        }
        assert_eq!(seen, 3);
    }

    #[test]
    fn a_phone_on_mobile_data_relays_only_with_unlimited_data() {
        let m = Mesh::start(SigningKey::from_bytes(&[9; 32]), Vec::new(), false, None);
        let dir = std::env::temp_dir().join(format!("relay-test-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        // (router off: a test never asks the network's router for anything.)
        let r = Arc::new(Relay {
            file: dir.join("relay.json"), saved: Mutex::new(Saved { on: true, router: false, ..Saved::default() }), seen: Mutex::new(HashSet::new()),
            pipes: Mutex::new(HashMap::new()), pipes_now: AtomicUsize::new(0), port: AtomicU16::new(0), metered: AtomicBool::new(false),
            reach: Mutex::new(None), last_offer: Mutex::new(None), no_checker: Mutex::new(false), identity: SigningKey::from_bytes(&[9; 32]), mesh: m, router: Mutex::new(Router::default()), router_busy: Mutex::new(()),
        });
        assert!(r.active());
        r.set_metered(true);
        assert!(!r.active());
        r.set(None, Some(true), None);
        assert!(r.active());
        r.set(Some(false), None, None);
        assert!(!r.active() && r.state()["status"] == "off");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_port_is_open_only_while_the_relay_is_on() {
        let dir = std::env::temp_dir().join(format!("relay-port-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        let r = Arc::new(Relay {
            file: dir.join("relay.json"), saved: Mutex::new(Saved::default()), seen: Mutex::new(HashSet::new()),
            pipes: Mutex::new(HashMap::new()), pipes_now: AtomicUsize::new(0), port: AtomicU16::new(0), metered: AtomicBool::new(false),
            reach: Mutex::new(None), last_offer: Mutex::new(None), no_checker: Mutex::new(false), identity: SigningKey::from_bytes(&[9; 32]),
            mesh: Mesh::start(SigningKey::from_bytes(&[9; 32]), Vec::new(), false, None), router: Mutex::new(Router::default()), router_busy: Mutex::new(()),
        });
        let me = r.clone();
        std::thread::spawn(move || me.listen());
        let port = || r.port.load(Ordering::Relaxed);
        let wait = |f: &dyn Fn() -> bool| (0..50).any(|_| f() || { std::thread::sleep(Duration::from_millis(100)); false });
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(port(), 0, "nothing listens before it is turned on");
        assert!(!r.saved.lock().unwrap().router, "a router is asked for nothing until the box is ticked");
        r.set(Some(true), None, Some(false));
        assert!(wait(&|| port() != 0));
        let p = port();
        assert!(TcpStream::connect(("127.0.0.1", p)).is_ok());
        r.set(Some(false), None, None);
        assert!(wait(&|| port() == 0));
        assert!(wait(&|| TcpStream::connect(("127.0.0.1", p)).is_err()), "closed when turned off");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A browser behind a relay links to an arcade (any mesh listener) and the relay can't read what passes.
    #[test]
    fn a_link_goes_through_a_relay_end_to_end() {
        // The "arcade": a mesh listener that answers one frame.
        let arc = TcpListener::bind("127.0.0.1:0").unwrap();
        let arc_addr = arc.local_addr().unwrap().to_string();
        let arc_key = SigningKey::from_bytes(&[3; 32]);
        std::thread::spawn(move || {
            let (s, _) = arc.accept().unwrap();
            let mut l = Link::handshake(s, NET, &arc_key, false, None).unwrap();
            let f = l.recv().unwrap();
            l.send(&Frame::new(json!({"t": "echo", "said": f.head["say"]}))).unwrap();
            std::thread::sleep(Duration::from_millis(300));
        });
        // The relay: one pipe, to the arcade.
        let rl = TcpListener::bind("127.0.0.1:0").unwrap();
        let r_addr = rl.local_addr().unwrap().to_string();
        let r_key = SigningKey::from_bytes(&[5; 32]);
        let to = arc_addr.clone();
        std::thread::spawn(move || {
            let (s, _) = rl.accept().unwrap();
            let mut link = Link::handshake(s, NET, &r_key, false, None).unwrap();
            let f = link.recv().unwrap();
            assert_eq!(f.head["addr"], to.as_str());
            let relay = Relay {
                file: std::env::temp_dir().join("relay-test-pass.json"), saved: Mutex::new(Saved::default()), seen: Mutex::new(HashSet::new()),
                pipes: Mutex::new(HashMap::new()), pipes_now: AtomicUsize::new(0), port: AtomicU16::new(0), metered: AtomicBool::new(false),
                reach: Mutex::new(None), last_offer: Mutex::new(None), no_checker: Mutex::new(false), identity: r_key.clone(),
                mesh: Mesh::start(r_key.clone(), Vec::new(), false, None), router: Mutex::new(Router::default()), router_busy: Mutex::new(()),
            };
            let _ = relay.pass(&mut link, &to);
            assert!(relay.saved.lock().unwrap().total.questions >= 2);
        });
        let me = SigningKey::from_bytes(&[7; 32]);
        let r_id = hex::encode(SigningKey::from_bytes(&[5; 32]).verifying_key().to_bytes());
        std::env::set_var("ARCADE_RELAY_LOCAL", "1");
        let mut l = one(&arc_addr, &r_id, &r_addr, &me).unwrap();
        assert_eq!(l.peer_id, hex::encode(SigningKey::from_bytes(&[3; 32]).verifying_key().to_bytes()));
        l.send(&Frame::new(json!({"t": "hi", "say": "through"}))).unwrap();
        let back = l.recv().unwrap();
        assert_eq!(back.head["said"], "through");
    }
}
