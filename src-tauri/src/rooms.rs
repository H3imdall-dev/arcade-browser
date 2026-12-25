//! Rooms for on-chain pages (`arcade.realtime`, provider.js): seats in rooms on the arcade the browser is linked to,
//! as Arcade's own app window has (Arcade V1 realtime.rs), over the light link (lightsvc.rs `rt.*`, the Arcade release
//! with rooms over the light link; an older arcade says it doesn't know the question, and the page plays offline).
//!
//! - **Their own link** to the main arcade, beside the main one: an arcade answers a link's questions one after
//!   another, so a slow page read there would hold up everyone's moves. It is made when a page first joins a room and
//!   let go once no page has had a seat for a while; when the main arcade changes, it follows.
//! - **Which game** a page plays is the browser's to say, never the page's (provider.rs `game_of`): the registered
//!   name it was opened through (`doge/doge.craft` plays `doge.craft`), so a new inscription the name points to
//!   meets the same players, and no other page can join them; a page opened by its inscription plays alone, as itself.
//! - **Who** a player is: their wallet's ARCADE address, vouched by a cert it signs for that arcade (realtime.rs
//!   `cert`), once the user said yes for the site ("Play online as @name"); a guest ("guest-" + 8 hex) with no
//!   wallet, a locked one, or in a private tab.
//! - **Events** are pushed down the link (`lc rt`) and kept per page until it asks (`wait`s up to 15 s); a page that
//!   stops asking for SEAT_LIFE is gone, and its seats are let go. A link that drops tells every page its seats are
//!   `gone`: the page joins again (provider.js), and the others see it leave and come back.

use crate::mesh::{Mesh, NET};
use arcade_mesh::link::{Frame, Link};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// A page that stopped asking for its events this long has left: its seats go.
const SEAT_LIFE: Duration = Duration::from_secs(40);
/// The rooms' link is let go when no seat has been held this long.
const IDLE: Duration = Duration::from_secs(120);
/// A question on the rooms' link: answered within this.
const ASK_TIME: Duration = Duration::from_secs(20);
/// Events kept for one page (a page that doesn't ask loses the oldest).
const KEEP: usize = 2000;
/// Seats one page may hold (the arcade allows 8 a link).
pub const MOST: usize = 6;

struct Seat {
    tab: String,
    /// The page's load (provider.js makes one id each time a page opens): a page opened again is another page.
    pid: String,
    /// The link it was taken on.
    gen: u64,
}

#[derive(Default)]
struct Page {
    events: VecDeque<Value>,
    asked: Option<Instant>,
}

#[derive(Default)]
struct St {
    /// token -> seat
    seats: HashMap<String, Seat>,
    /// (tab, pid) -> its events
    pages: HashMap<(String, String), Page>,
    /// The link now, counted from 1 (0: none up).
    gen: u64,
    /// The arcade it is to: (node id, address).
    to: Option<(String, String)>,
    /// Certs signed for an arcade: (node, address) -> (cred, expires).
    certs: HashMap<(String, String), (Value, u64)>,
    /// A guest id per page, kept when it joins again.
    guests: HashMap<(String, String), String>,
}

enum Out {
    Ask(Value, Sender<Result<Value, String>>),
    Fast(Value),
}

pub struct Rooms {
    st: Mutex<St>,
    cv: Condvar,
    out: Mutex<Option<Sender<Out>>>,
    mesh: Arc<Mesh>,
}

static ROOMS: OnceLock<Arc<Rooms>> = OnceLock::new();

/// The rooms, made with the browser's mesh the first time they're wanted.
pub fn of(mesh: &Arc<Mesh>) -> Arc<Rooms> {
    ROOMS.get_or_init(|| Arc::new(Rooms { st: Mutex::new(St::default()), cv: Condvar::new(), out: Mutex::new(None), mesh: mesh.clone() })).clone()
}

/// A tab closed: its pages' seats go.
pub fn tab_gone(tab: &str) {
    if let Some(r) = ROOMS.get() {
        let toks: Vec<String> = r.st.lock().unwrap().seats.iter().filter(|(_, s)| s.tab == tab).map(|(t, _)| t.clone()).collect();
        for t in toks {
            r.let_go(&t);
        }
        r.st.lock().unwrap().pages.retain(|(t, _), _| t != tab);
    }
}

fn now_s() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn guest_id() -> String {
    format!("guest-{}", hex::encode(rand::random::<[u8; 4]>()))
}

/// Who joins: a player's address and the words they sign for an arcade, or a guest.
pub enum Who<'a> {
    Player { address: String, sign: &'a dyn Fn(&str) -> Result<String, String> },
    Guest,
}

impl Rooms {
    /// One question on the rooms' link (made first if it isn't up).
    fn ask(&self, ask: Value) -> Result<Value, String> {
        let (tx, rx) = channel();
        self.send(Out::Ask(ask, tx))?;
        rx.recv_timeout(ASK_TIME).map_err(|_| "the arcade took too long to answer".to_string())?
    }

    fn send(self: &Self, o: Out) -> Result<(), String> {
        let mut g = self.out.lock().unwrap();
        if let Some(tx) = g.as_ref() {
            match tx.send(o) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    *g = None;
                    return self.start_with(&mut g, e.0);
                }
            }
        }
        self.start_with(&mut g, o)
    }

    fn start_with(&self, g: &mut Option<Sender<Out>>, first: Out) -> Result<(), String> {
        let (tx, rx) = channel();
        let _ = tx.send(first);
        let me = ROOMS.get().ok_or("rooms aren't ready")?.clone();
        std::thread::Builder::new().name("rooms".into()).spawn(move || me.run(rx)).map_err(|e| e.to_string())?;
        *g = Some(tx);
        Ok(())
    }

    /// The page `(tab, pid)` joins `room` of `game`. `{seat, online, me, members, fast}`.
    pub fn join(&self, tab: &str, pid: &str, game: &str, room: &str, fast: bool, who: Who) -> Result<Value, String> {
        let key = (tab.to_string(), pid.to_string());
        {
            let st = self.st.lock().unwrap();
            if st.seats.values().filter(|s| s.tab == tab && s.pid == pid).count() >= MOST {
                return Err(format!("a page plays in at most {MOST} rooms at once"));
            }
        }
        let (member, cred) = match who {
            Who::Guest => {
                let mut st = self.st.lock().unwrap();
                (st.guests.entry(key.clone()).or_insert_with(guest_id).clone(), Value::Null)
            }
            Who::Player { address, sign } => {
                let cred = self.cred(&address, sign)?;
                (address, cred)
            }
        };
        let j = self.ask(json!({"do": "rt.join", "page": game, "room": room, "member": member, "cred": cred, "fast": fast}))?;
        let tok = j["token"].as_str().filter(|t| !t.is_empty()).ok_or("the arcade gave no seat")?.to_string();
        {
            let mut st = self.st.lock().unwrap();
            let gen = st.gen;
            st.seats.insert(tok.clone(), Seat { tab: tab.into(), pid: pid.into(), gen });
            st.pages.entry(key).or_default().asked = Some(Instant::now());
        }
        Ok(json!({"seat": tok, "online": true, "me": j["me"], "members": j["members"], "fast": j["fast"] == true}))
    }

    /// The cert for the arcade linked now, signed once until it expires.
    fn cred(&self, address: &str, sign: &dyn Fn(&str) -> Result<String, String>) -> Result<Value, String> {
        let to = self.st.lock().unwrap().to.clone();
        if let Some((node, _)) = &to {
            if let Some((c, x)) = self.st.lock().unwrap().certs.get(&(node.clone(), address.to_string())) {
                if *x > now_s() + 600 {
                    return Ok(c.clone());
                }
            }
        }
        let w = self.ask(json!({"do": "rt.cert", "address": address}))?;
        let (words, x, node) = (w["words"].as_str().ok_or("the arcade gave no words to sign")?, w["expires"].as_u64().unwrap_or(0), w["node"].as_str().unwrap_or(""));
        // (Only the words the arcade's cert are made of: never anything a page wrote.)
        let want = format!("arcade-realtime\n{NET}\n{node}\n{address}\n{x}");
        if words != want {
            return Err("the arcade asked to sign something else".into());
        }
        let c = json!({"a": address, "x": x, "s": sign(words)?});
        self.st.lock().unwrap().certs.insert((node.to_string(), address.to_string()), (c.clone(), x));
        Ok(c)
    }

    fn mine(&self, tab: &str, pid: &str, tok: &str) -> Result<(), String> {
        let st = self.st.lock().unwrap();
        match st.seats.get(tok) {
            Some(s) if s.tab == tab && s.pid == pid && s.gen == st.gen => Ok(()),
            _ => Err("join the room first".into()),
        }
    }

    pub fn say(&self, tab: &str, pid: &str, tok: &str, data: &str) -> Result<Value, String> {
        self.mine(tab, pid, tok)?;
        if data.len() > 512 {
            return Err("a message is at most 512 bytes".into());
        }
        self.ask(json!({"do": "rt.send", "token": tok, "data": data}))
    }

    /// A fast-lane send: not answered (many a second).
    pub fn fast(&self, tab: &str, pid: &str, tok: &str, p: &Value) -> Result<(), String> {
        self.mine(tab, pid, tok)?;
        let mut head = json!({"t": "lc", "op": "fast", "token": tok, "reliable": p["reliable"] == true});
        if let Some(to) = p["to"].as_array() {
            head["to"] = json!(to.iter().filter_map(|v| v.as_str()).take(64).collect::<Vec<_>>());
        }
        match (p["data"].as_str(), p["b64"].as_str()) {
            (Some(d), _) if d.len() <= 16384 => head["data"] = json!(d),
            (None, Some(b)) if b.len() <= 21848 => head["b64"] = json!(b),
            _ => return Err("a fast message is text or b64, at most 16 KB".into()),
        }
        self.send(Out::Fast(head))
    }

    pub fn lanes(&self, tab: &str, pid: &str, tok: &str) -> Result<Value, String> {
        self.mine(tab, pid, tok)?;
        self.ask(json!({"do": "rt.lanes", "token": tok}))
    }

    pub fn leave(&self, tab: &str, pid: &str, tok: &str) -> Result<Value, String> {
        let ok = self.st.lock().unwrap().seats.get(tok).is_some_and(|s| s.tab == tab && s.pid == pid);
        if ok {
            self.let_go(tok);
        }
        Ok(json!({}))
    }

    fn let_go(&self, tok: &str) {
        let s = self.st.lock().unwrap().seats.remove(tok);
        if let Some(s) = s {
            if s.gen == self.st.lock().unwrap().gen {
                let (tx, _rx) = channel();
                let _ = self.send(Out::Ask(json!({"do": "rt.leave", "token": tok}), tx));
            }
        }
    }

    /// The page's events, waiting up to `wait` ms for one: `{events: [{seat, type, ...}]}`.
    pub fn poll(&self, tab: &str, pid: &str, wait: u64) -> Value {
        let key = (tab.to_string(), pid.to_string());
        let until = Instant::now() + Duration::from_millis(wait.min(15_000));
        let mut st = self.st.lock().unwrap();
        loop {
            let p = st.pages.entry(key.clone()).or_default();
            p.asked = Some(Instant::now());
            if !p.events.is_empty() {
                let ev: Vec<Value> = p.events.drain(..).collect();
                return json!({"events": ev});
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return json!({"events": []});
            }
            st = self.cv.wait_timeout(st, left).unwrap().0;
        }
    }

    /// Events for a seat, from the arcade; `gone`: the arcade let it go (or the link ended).
    fn heard(&self, tok: &str, events: &[Value], gone: bool) {
        let mut st = self.st.lock().unwrap();
        let Some(s) = st.seats.get(tok) else { return };
        let key = (s.tab.clone(), s.pid.clone());
        if gone {
            st.seats.remove(tok);
        }
        let p = st.pages.entry(key).or_default();
        for e in events {
            let mut e = e.clone();
            e["seat"] = json!(tok);
            p.events.push_back(e);
        }
        if gone {
            p.events.push_back(json!({"seat": tok, "type": "gone"}));
        }
        while p.events.len() > KEEP {
            p.events.pop_front();
        }
        drop(st);
        self.cv.notify_all();
    }

    /// Pages that stopped asking: their seats go.
    fn weed(&self) {
        let gone: Vec<String> = {
            let mut st = self.st.lock().unwrap();
            st.pages.retain(|_, p| p.asked.is_some_and(|a| a.elapsed() < SEAT_LIFE));
            let live: Vec<(String, String)> = st.pages.keys().cloned().collect();
            st.guests.retain(|k, _| live.contains(k));
            st.seats.iter().filter(|(_, s)| !live.contains(&(s.tab.clone(), s.pid.clone()))).map(|(t, _)| t.clone()).collect()
        };
        for t in gone {
            self.let_go(&t);
        }
    }

    /// The rooms' link: made to the main arcade, followed when that changes, let go when idle.
    fn run(&self, rx: Receiver<Out>) {
        let mut waiting: Vec<Out> = Vec::new();
        loop {
            // Nothing wanted (no question waiting, no seat held): no link, until a page asks.
            waiting.extend(rx.try_iter());
            if waiting.is_empty() && self.st.lock().unwrap().seats.is_empty() {
                match rx.recv() {
                    Ok(o) => waiting.push(o),
                    Err(_) => return,
                }
            }
            waiting.extend(rx.try_iter());
            self.weed();
            let s = self.mesh.status();
            if s.state != "linked" || s.addr.is_empty() {
                fail_all(&mut waiting, "not linked to an arcade yet");
                match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(o) => waiting.push(o),
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                continue;
            }
            let link = match self.dial(&s.addr, &s.node) {
                Ok(l) => l,
                Err(e) => {
                    fail_all(&mut waiting, &format!("couldn't reach the arcade for rooms: {e}"));
                    std::thread::sleep(Duration::from_secs(3));
                    continue;
                }
            };
            let gen = {
                let mut st = self.st.lock().unwrap();
                st.gen += 1;
                st.to = Some((s.node.clone(), s.addr.clone()));
                st.gen
            };
            let why = self.serve(link, &rx, &mut waiting, &s.node);
            // Every seat taken on it is gone: their pages join again.
            let toks: Vec<String> = self.st.lock().unwrap().seats.iter().filter(|(_, x)| x.gen == gen).map(|(t, _)| t.clone()).collect();
            for t in toks {
                self.heard(&t, &[], true);
            }
            {
                let mut st = self.st.lock().unwrap();
                st.gen += 1;
                st.to = None;
            }
            fail_all(&mut waiting, &format!("the link to the arcade dropped ({why})"));
            if why == "idle" {
                continue;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    fn dial(&self, addr: &str, node: &str) -> Result<Link, String> {
        let mut link = match Link::dial(addr, NET, &self.mesh.identity, None) {
            Ok(l) => l,
            Err(e) => crate::relay::through(addr, &self.mesh.identity).map_err(|r| format!("{e} (and {r})"))?,
        };
        if !node.is_empty() && link.peer_id != node {
            return Err("another arcade answered".into());
        }
        link.set_read_timeout(Duration::from_secs(45)).map_err(|e| e.to_string())?;
        link.send(&Frame::new(json!({"t": "lc", "op": "hi", "app": "Arcade Browser", "v": crate::update::version(), "unlisted": true}))).map_err(|e| e.to_string())?;
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            if Instant::now() > until {
                return Err("the arcade didn't answer".into());
            }
            if !link.ready(Duration::from_millis(250)).map_err(|e| e.to_string())? {
                continue;
            }
            let f = link.recv().map_err(|e| e.to_string())?;
            match f.kind() {
                "ping" => link.send(&Frame::pong(&f)).map_err(|e| e.to_string())?,
                "lc" if f.head["op"] == "hi" => {
                    if let Some(e) = f.head["err"].as_str() {
                        return Err(e.to_string());
                    }
                    break;
                }
                _ => {}
            }
        }
        // The user's @name proof, as on the main link: rooms are for people with one.
        if let Some(p) = self.mesh.proof_frame() {
            link.send(&Frame::new(p)).map_err(|e| e.to_string())?;
        }
        Ok(link)
    }

    fn serve(&self, mut link: Link, rx: &Receiver<Out>, waiting: &mut Vec<Out>, node: &str) -> String {
        let mut pending: HashMap<u64, (Instant, Sender<Result<Value, String>>)> = HashMap::new();
        let mut next = 1u64;
        let mut pinged = Instant::now();
        let mut held = Instant::now();
        let mut weeded = Instant::now();
        loop {
            if weeded.elapsed() > Duration::from_secs(5) {
                weeded = Instant::now();
                self.weed();
            }
            if self.mesh.status().node != node {
                return "the browser moved to another arcade".into();
            }
            if !self.st.lock().unwrap().seats.is_empty() || !pending.is_empty() {
                held = Instant::now();
            } else if held.elapsed() > IDLE && waiting.is_empty() {
                return "idle".into();
            }
            waiting.extend(rx.try_iter());
            for o in waiting.drain(..) {
                let r = match o {
                    Out::Ask(ask, tx) => {
                        let id = next;
                        next += 1;
                        pending.insert(id, (Instant::now(), tx));
                        link.send(&Frame::new(json!({"t": "lc", "op": "q", "id": id, "ask": ask})))
                    }
                    Out::Fast(head) => link.send(&Frame::new(head)),
                };
                if let Err(e) = r {
                    fail_pending(&mut pending, &e.to_string());
                    return e.to_string();
                }
            }
            pending.retain(|_, (at, tx)| {
                let late = at.elapsed() > ASK_TIME;
                if late {
                    let _ = tx.send(Err("the arcade took too long to answer".into()));
                }
                !late
            });
            if pinged.elapsed() > Duration::from_secs(15) {
                pinged = Instant::now();
                if let Err(e) = link.send(&Frame::new(json!({"t": "ping", "n": "rooms"}))) {
                    fail_pending(&mut pending, &e.to_string());
                    return e.to_string();
                }
            }
            match link.ready(Duration::from_millis(10)) {
                Ok(false) => continue,
                Ok(true) => {}
                Err(e) => {
                    fail_pending(&mut pending, &e.to_string());
                    return e.to_string();
                }
            }
            let f = match link.recv() {
                Ok(f) => f,
                Err(e) => {
                    fail_pending(&mut pending, &e.to_string());
                    return e.to_string();
                }
            };
            match f.kind() {
                "ping" => {
                    let _ = link.send(&Frame::pong(&f));
                }
                "lc" if f.head["op"] == "a" => {
                    let Some((_, tx)) = f.head["id"].as_u64().and_then(|id| pending.remove(&id)) else { continue };
                    let r = match f.head["err"].as_str() {
                        // (An arcade without rooms over the light link.)
                        Some(e) if e.contains("unknown") || e.contains("not an explorer read") => Err("this arcade doesn't carry rooms for browsers yet (it needs the Arcade release with rooms over the light link)".into()),
                        Some(e) => Err(e.to_string()),
                        None => Ok(f.head["result"].clone()),
                    };
                    let _ = tx.send(r);
                }
                "lc" if f.head["op"] == "rt" => {
                    let tok = f.head["token"].as_str().unwrap_or("");
                    let events = f.head["events"].as_array().cloned().unwrap_or_default();
                    self.heard(tok, &events, f.head["gone"] == true);
                }
                _ => {}
            }
        }
    }
}

fn fail_all(waiting: &mut Vec<Out>, why: &str) {
    for o in waiting.drain(..) {
        if let Out::Ask(_, tx) = o {
            let _ = tx.send(Err(why.to_string()));
        }
    }
}

fn fail_pending(pending: &mut HashMap<u64, (Instant, Sender<Result<Value, String>>)>, why: &str) {
    for (_, (_, tx)) in pending.drain() {
        let _ = tx.send(Err(format!("the link to the arcade dropped ({why})")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rooms() -> Rooms {
        let m = Mesh::start_only(ed25519_dalek::SigningKey::from_bytes(&[7; 32]), "127.0.0.1:1".into(), None);
        Rooms { st: Mutex::new(St::default()), cv: Condvar::new(), out: Mutex::new(None), mesh: m }
    }

    #[test]
    fn events_go_to_the_page_that_holds_the_seat() {
        let r = rooms();
        {
            let mut st = r.st.lock().unwrap();
            st.gen = 1;
            st.seats.insert("t1".into(), Seat { tab: "tab-1".into(), pid: "p1".into(), gen: 1 });
            st.seats.insert("t2".into(), Seat { tab: "tab-2".into(), pid: "p2".into(), gen: 1 });
        }
        r.heard("t1", &[json!({"type": "join", "member": {"id": "guest-0000000b"}})], false);
        r.heard("nobody", &[json!({"type": "join"})], false);
        let got = r.poll("tab-1", "p1", 0);
        assert_eq!(got["events"][0]["seat"], "t1");
        assert_eq!(got["events"][0]["type"], "join");
        assert_eq!(r.poll("tab-2", "p2", 0)["events"], json!([]));
        // Another page in the same tab (opened again) hears nothing of the first's seats.
        r.heard("t1", &[json!({"type": "message"})], false);
        assert_eq!(r.poll("tab-1", "p9", 0)["events"], json!([]));
        assert_eq!(r.poll("tab-1", "p1", 0)["events"].as_array().unwrap().len(), 1);
        // A seat only for its own page, and only on the link it was taken on.
        assert!(r.mine("tab-1", "p1", "t1").is_ok());
        assert!(r.mine("tab-2", "p2", "t1").is_err());
        assert!(r.mine("tab-1", "p9", "t1").is_err());
        r.st.lock().unwrap().gen = 2;
        assert!(r.mine("tab-1", "p1", "t1").is_err(), "a seat of a link that ended");
        // Gone: the page is told, and the seat forgotten.
        r.heard("t2", &[], true);
        assert_eq!(r.poll("tab-2", "p2", 0)["events"][0]["type"], "gone");
        assert!(!r.st.lock().unwrap().seats.contains_key("t2"));
    }

    #[test]
    fn a_page_that_waits_is_woken_by_its_event() {
        let r = Arc::new(rooms());
        {
            let mut st = r.st.lock().unwrap();
            st.seats.insert("t1".into(), Seat { tab: "tab-1".into(), pid: "p1".into(), gen: 0 });
        }
        let r2 = r.clone();
        let t = std::thread::spawn(move || r2.poll("tab-1", "p1", 5000));
        std::thread::sleep(Duration::from_millis(100));
        let at = Instant::now();
        r.heard("t1", &[json!({"type": "message", "data": "hi"})], false);
        let got = t.join().unwrap();
        assert_eq!(got["events"][0]["data"], "hi");
        assert!(at.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_fast_send_is_checked_before_it_goes() {
        let r = rooms();
        r.st.lock().unwrap().seats.insert("t1".into(), Seat { tab: "tab-1".into(), pid: "p1".into(), gen: 0 });
        assert!(r.fast("tab-2", "p1", "t1", &json!({"data": "x"})).is_err());
        assert!(r.fast("tab-1", "p1", "t1", &json!({"data": "x".repeat(16385)})).is_err());
        assert!(r.fast("tab-1", "p1", "t1", &json!({})).is_err());
        assert!(r.say("tab-1", "p1", "t1", &"x".repeat(513)).is_err());
    }
}
