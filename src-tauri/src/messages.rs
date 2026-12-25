//! Private messages and groups, the same as Arcade's Messages tab (docs/compat/MSG.md; arcaded msgsvc.rs and grpsvc.rs):
//! sealed records on the ARCADE chain. Arcades hand over every sealed record; which ones are ours, and what they say, is
//! found out here with the keys of the 12 words, so no arcade learns who writes to whom. What was opened is kept in a file
//! only this wallet can read.

use crate::mesh::key_hash;
use crate::{profile, vault, wallet, web3, AppState};
use arcade_msg::content::{Body, File};
use arcade_msg::envelope as env;
use arcade_msg::keys::MsgKeys;
use crypto_box::{PublicKey, SecretKey};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CHAIN: &str = "arctest";
/// Where Arcade's messages were before the ARCADE chain: read for what was sent then.
const OLD: &str = "peptest";
const PAGE: usize = 200;
/// Blocks read again each time (a block can be replaced by another).
const AGAIN: u32 = 20;
const BOX: &str = "messages.box";
const DIR: &str = "mail";
const DAY: u64 = 86_400;

// Arcade's own words inside messages (grpsvc.rs).
const INVITE: &str = "\u{0}arcade-group/1\n";
const LEFT: &str = "\u{0}arcade-group-left/1\n";
const UPDATE: &str = "\u{0}arcade-group-v1/1\n";
const ADDED_KEY: &str = "v1_added";

/// The longest payload that fits one OP_RETURN record on ARCADE, which costs its fee and locks nothing.
const SMALL: usize = arcade_wallet::tx::ARCADE_CLASS_C_MAX - 4 - 4;
/// Most small pieces of one message (its copy to ourselves has as many: 20 in a row, under the 25 the network takes).
const PIECES: usize = 10;
const ROW: usize = 20;
/// Most records sent in one go.
const ROW_MOST: usize = 25;
/// The largest file sent from here.
const FILE_MOST: usize = 60_000;

/// What this wallet's message file holds.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Mail {
    /// Whose it is (the messaging key, hex).
    me: String,
    /// When reading began here: what is older was read elsewhere.
    began: u64,
    /// The last row read, by chain.
    cursor: BTreeMap<String, String>,
    /// Opened and sent messages by id (arcaded's rows, so both programs mean the same by them).
    rows: BTreeMap<String, Value>,
    /// Pieces waiting for the rest of their message: "from|id|countdown".
    parts: BTreeMap<String, Value>,
    groups: BTreeMap<String, Value>,
    muted: BTreeSet<String>,
    /// The people followed, as last read (their cards).
    contacts: Vec<Value>,
    announced_at: u64,
    #[serde(skip)]
    dirty: bool,
    /// Files that came with messages, not written yet.
    #[serde(skip)]
    files: Vec<(String, File)>,
}

static MAIL: Mutex<Option<Mail>> = Mutex::new(None);
/// One reading, one sending at a time.
static READING: Mutex<()> = Mutex::new(());
static SENDING: Mutex<()> = Mutex::new(());
static OLD_READ: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// Forget what is open (the wallet is locked).
pub fn close() {
    *MAIL.lock().unwrap() = None;
    *OLD_READ.lock().unwrap() = None;
}

// ---------------------------------------------------------------- who is who

/// Published messaging keys and registered @names, by key hash.
#[derive(Default, Clone)]
struct Book {
    at: Option<Instant>,
    /// hash -> (messaging key, whether the profile states that address itself)
    keys: HashMap<[u8; 20], (String, bool)>,
    /// hash -> the person's card (tag, address, profile)
    cards: HashMap<[u8; 20], Value>,
    tags: HashMap<String, [u8; 20]>,
    /// Two arcades said different things about them: not written to.
    disputed: HashSet<[u8; 20]>,
    per_kb: u64,
    have: Option<u64>,
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

impl Book {
    /// Takes in profile rows, one list for each arcade that answered: the first one's word, held against the others'.
    fn add_keys(&mut self, lists: &[Vec<Value>]) {
        for (i, rows) in lists.iter().enumerate() {
            for v in rows.iter().map(|r| &r["v"]) {
                let (Some(h), Some(k)) = (v["address"].as_str().and_then(key_hash), v["pubkey"].as_str()) else { continue };
                if key_of(k).is_none() {
                    continue;
                }
                let new = (k.to_string(), v["stated"] == true);
                match self.keys.get(&h) {
                    Some((x, _)) if i > 0 && x != k => {
                        self.disputed.insert(h);
                    }
                    Some(_) if i > 0 => {}
                    _ => {
                        self.keys.insert(h, new);
                    }
                }
            }
        }
    }

    fn add_cards(&mut self, lists: &[Vec<Value>]) {
        for c in lists.iter().flatten() {
            let Some(h) = c["address"].as_str().and_then(key_hash) else { continue };
            if let Some(t) = c["tag"].as_str().map(str::to_ascii_lowercase) {
                match self.tags.get(&t).copied() {
                    Some(x) if x != h => {
                        self.disputed.extend([h, x]);
                    }
                    Some(_) => {}
                    None => {
                        self.tags.insert(t, h);
                    }
                }
            }
            self.cards.entry(h).or_insert_with(|| c.clone());
        }
    }

    /// Whose a messaging key is: the address the message came from when that is the key's own, else one that published it.
    fn owner(&self, key: &str, from: &str) -> Option<[u8; 20]> {
        let from = key_hash(from);
        if let Some(h) = from.filter(|h| self.keys.get(h).is_some_and(|k| k.0 == key)) {
            return Some(h);
        }
        let mut v: Vec<[u8; 20]> = self.keys.iter().filter(|(_, k)| k.0 == key && k.1).map(|(h, _)| *h).collect();
        v.sort_by_key(|h| (self.cards.get(h).map_or(true, |c| c["tag"].is_null()), *h));
        v.first().copied().or(from)
    }

    fn person(&self, key: &str, from: &str, contacts: &HashSet<[u8; 20]>) -> Value {
        let h = self.owner(key, from);
        let card = h.and_then(|h| self.cards.get(&h)).cloned().unwrap_or(Value::Null);
        let address = h.map(address_of).unwrap_or_default();
        json!({
            "key": key, "fingerprint": key_of(key).map(|k| arcade_msg::keys::fingerprint(&k)), "address": address, "tag": card["tag"],
            "name": card["profile"]["n"], "profile": card["profile"], "contact": h.is_some_and(|h| contacts.contains(&h)),
        })
    }
}

fn key_of(h: &str) -> Option<[u8; 32]> {
    hex::decode(h).ok()?.try_into().ok()
}

fn address_of(h: [u8; 20]) -> String {
    arcade_ledger::address::base58check(wallet::chain(CHAIN).map(|c| c.p2pkh).unwrap_or_default(), &h)
}

fn same(a: &str, b: &str) -> bool {
    a == b || key_hash(a).is_some_and(|h| key_hash(b) == Some(h))
}

fn x(chain: &str, cmd: &str, req: Value) -> Value {
    json!({"do": "x", "chain": chain, "cmd": cmd, "req": req})
}

/// The same pages from up to `most` arcades, whole: one list for each that answered (the main one's first).
fn pages(s: &AppState, ask: impl Fn(Option<&Value>, usize) -> Value, rows_in: &str, most: usize) -> Result<Vec<Vec<Value>>, String> {
    let mut got: Vec<(String, Vec<Value>)> = Vec::new();
    for page in 0..25 {
        let (mut more, mut why) = (false, String::new());
        let last = got.first().and_then(|g| g.1.last()).cloned();
        for (who, r) in s.mesh.each(&ask(last.as_ref(), page), &[], most) {
            match r.and_then(|r| r.json()) {
                Ok(v) => {
                    let rows = list(&v[rows_in]);
                    more |= !rows.is_empty() && (v["more"] == true || v["total"].as_u64().is_some_and(|t| t as usize > (page + 1) * PAGE));
                    match got.iter_mut().find(|g| g.0 == who) {
                        Some(g) => g.1.extend(rows),
                        None => got.push((who, rows)),
                    }
                }
                Err(e) => why = e,
            }
        }
        if got.is_empty() {
            return Err(why);
        }
        if !more {
            break;
        }
    }
    Ok(got.into_iter().map(|g| g.1).collect())
}

/// A page of everyone with a card. Who asks is not said (`me`): an arcade leaves the asker out of the list, and our own
/// @name is needed too (to turn messages on, and to make a group).
fn names_page(i: usize) -> Value {
    x(CHAIN, "explorer.arc_ledger", json!({"op": "a_directory", "args": {"offset": i * PAGE, "n": PAGE}}))
}

/// The keys and names as arcades have them now, not older than `fresh`.
fn book(s: &AppState, fresh: Duration) -> Result<Book, String> {
    if let Some(b) = BOOK.lock().unwrap().as_ref().filter(|b| b.at.is_some_and(|t| t.elapsed() < fresh)) {
        return Ok(b.clone());
    }
    let owner = s.wallet.row_address(CHAIN, None)?;
    let keys = |chain: &'static str, most: usize| {
        let ask = |last: Option<&Value>, _: usize| {
            let mut q = json!({"chain": chain, "table": "profile", "limit": 1000});
            if let Some(r) = last {
                q["after"] = r["k"].clone();
            }
            x(chain, "explorer.msg_rows", q)
        };
        pages(s, ask, "rows", most)
    };
    let names = |_: Option<&Value>, i: usize| names_page(i);
    let gone = || "the mesh thread stopped".to_string();
    let (new, old, cards, fee) = std::thread::scope(|t| {
        let a = t.spawn(|| keys(CHAIN, 2));
        let b = t.spawn(|| keys(OLD, 1));
        let c = t.spawn(|| pages(s, names, "results", 2));
        let d = t.spawn(|| s.mesh.ask(json!({"do": "fee", "chain": CHAIN}), Vec::new())?.json());
        (a.join().unwrap_or_else(|_| Err(gone())), b.join().unwrap_or_else(|_| Err(gone())), c.join().unwrap_or_else(|_| Err(gone())), d.join().unwrap_or_else(|_| Err(gone())))
    });
    let mut b = Book { at: Some(Instant::now()), per_kb: fee.ok().and_then(|f| f["fee_per_kb"].as_u64()).unwrap_or(100_000), ..Default::default() };
    // (A key published on both chains: the ARCADE chain's, taken in last.)
    if let Ok(v) = old {
        b.add_keys(&v[..v.len().min(1)]);
    }
    b.add_keys(&new?);
    b.add_cards(&cards?);
    b.have = s.wallet.balance(&s.mesh, CHAIN, &owner).ok().map(|h| h.0);
    *BOOK.lock().unwrap() = Some(b.clone());
    Ok(b)
}

// ---------------------------------------------------------------- what is kept

fn file_name(key: &[u8; 32], id: &str) -> String {
    use sha2::Digest;
    hex::encode(&sha2::Sha256::new().chain_update(key).chain_update(id.as_bytes()).finalize()[..16]) + ".box"
}

/// Does `f` with this wallet's messages, and keeps what changed.
fn with<T>(s: &AppState, f: impl FnOnce(&mut Mail, &MsgKeys) -> Result<T, String>) -> Result<T, String> {
    let (keys, bx) = s.wallet.mail_keys().inspect_err(|_| close())?;
    let me = hex::encode(keys.public_bytes());
    let mut g = MAIL.lock().unwrap();
    if g.as_ref().map_or(true, |m| m.me != me) {
        let kept = match vault::get_box(&s.dir, BOX, &bx) {
            Ok(v) => v.and_then(|v| serde_json::from_value::<Mail>(v).ok()).filter(|m| m.me == me),
            // Another wallet's: kept aside, never written over.
            Err(_) => {
                let _ = std::fs::rename(s.dir.join(BOX), s.dir.join(format!("{BOX}.other")));
                None
            }
        };
        *g = Some(kept.unwrap_or_else(|| Mail { me, began: wallet::now(), ..Default::default() }));
    }
    let m = g.as_mut().ok_or("no messages")?;
    let r = f(m, &keys);
    if !m.files.is_empty() {
        let dir = s.dir.join(DIR);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for (id, f) in std::mem::take(&mut m.files) {
            use base64::Engine;
            vault::put_box(&dir, &file_name(&bx, &id), &bx, &json!({"name": f.name, "type": f.mime, "data": base64::engine::general_purpose::STANDARD.encode(&f.bytes)}))?;
        }
    }
    if std::mem::take(&mut m.dirty) {
        vault::put_box(&s.dir, BOX, &bx, &serde_json::to_value(&*m).map_err(|e| e.to_string())?)?;
    }
    r
}

/// Takes away what is kept here (the chain still has it, and the 12 words open it again).
pub fn forget(dir: &Path) {
    close();
    let _ = std::fs::remove_file(dir.join(BOX));
    let _ = std::fs::remove_dir_all(dir.join(DIR));
}

fn is_admin(g: &Value, key: &str) -> bool {
    g["creator"] == key || g["v1"]["admins"].as_array().is_some_and(|a| a.iter().any(|x| x == key))
}

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn height(k: &str) -> u32 {
    k.get(..8).and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0)
}

impl Mail {
    /// Our key, then every group's: what opened, and with which group's key.
    fn open_any(&self, keys: &MsgKeys, open: impl Fn(&SecretKey) -> Result<env::Opened, env::Error>) -> Option<(env::Opened, Option<String>)> {
        if let Ok(o) = open(&keys.secret) {
            return Some((o, None));
        }
        self.groups.iter().find_map(|(id, g)| open(&SecretKey::from(key_of(g["secret"].as_str()?)?)).ok().map(|o| (o, Some(id.clone()))))
    }

    /// One page of sealed records read from an arcade. How many new messages opened, and whether a group came whose
    /// earlier lines are still to be looked for.
    fn feed(&mut self, keys: &MsgKeys, my_address: &str, rows: &[Value]) -> (usize, bool) {
        let (mut new, mut group) = (0, false);
        let known: HashSet<String> = self
            .rows
            .values()
            .filter(|r| r["height"].as_u64().unwrap_or(0) > 0)
            .flat_map(|r| std::iter::once(r["id"].clone()).chain(list(&r["txids"])).chain(list(&r["own_txids"])))
            .filter_map(|t| t.as_str().map(String::from))
            .collect();
        for r in rows {
            let (h, c, at) = (height(text(r, "k")), &r["v"], r["t"].as_u64().filter(|t| *t > 0).unwrap_or_else(wallet::now));
            let txid = text(c, "txid").to_string();
            if txid.is_empty() || known.contains(&txid) {
                continue;
            }
            let Ok(payload) = hex::decode(text(c, "payload")) else { continue };
            let from = text(c, "from").to_string();
            let (opened, txids) = match c["kind"].as_u64().unwrap_or(0) as u8 {
                env::SINGLE | env::API => (self.open_any(keys, |s| env::open_single(s, &payload)), vec![txid]),
                env::CHUNK => {
                    let Some((id, cd, piece)) = env::chunk_parts(&payload) else { continue };
                    let base = format!("{from}|{}|", hex::encode(id));
                    self.parts.insert(format!("{base}{cd:05}"), json!({"txid": txid, "piece": hex::encode(piece), "h": h}));
                    self.dirty = true;
                    let have: Vec<(u16, Value)> = self.parts.range(base.clone()..).take_while(|(k, _)| k.starts_with(&base)).filter_map(|(k, v)| Some((k[base.len()..].parse().ok()?, v.clone()))).collect();
                    if have.len() != have.iter().map(|p| p.0).max().unwrap_or(0) as usize + 1 {
                        continue;
                    }
                    self.parts.retain(|k, _| !k.starts_with(&base));
                    let parts: Vec<(u16, Vec<u8>)> = have.iter().map(|(cd, v)| (*cd, hex::decode(text(v, "piece")).unwrap_or_default())).collect();
                    // Known by the first piece's transaction (the highest countdown).
                    let ids = have.iter().rev().map(|(_, v)| text(v, "txid").to_string()).collect();
                    (self.open_any(keys, |s| env::open_chunks(s, id, &mut parts.clone())), ids)
                }
                _ => continue,
            };
            if let Some((o, gid)) = opened {
                let before = self.groups.len();
                new += self.take(keys, my_address, &o, gid, &from, txids, h, at) as usize;
                group |= self.groups.len() > before;
            }
        }
        // Pieces whose rest never came.
        let top = rows.last().map(|r| height(text(r, "k"))).unwrap_or(0);
        let n = self.parts.len();
        self.parts.retain(|_, v| v["h"].as_u64().unwrap_or(0) + 5_000 > top as u64);
        self.dirty |= self.parts.len() != n;
        (new, group)
    }

    /// Keeps an opened message (arcaded's row_of and take). True when it was new.
    #[allow(clippy::too_many_arguments)]
    fn take(&mut self, keys: &MsgKeys, my_address: &str, o: &env::Opened, group: Option<String>, from: &str, txids: Vec<String>, h: u32, at: u64) -> bool {
        let id = txids[0].clone();
        if let Some(old) = self.rows.get_mut(&id) {
            if old["height"] == 0 && h > 0 {
                old["height"] = json!(h);
                self.dirty = true;
            }
            return false;
        }
        let me = keys.public_bytes();
        // Node-to-node messages start with an 8-byte stamp.
        let plain = if o.kind == env::API && o.message.len() >= 8 { &o.message[8..] } else { &o.message[..] };
        let body = Body::parse(plain);
        let mut extra = body.extra.clone();
        let mine = o.sender == me;
        let sender = hex::encode(o.sender);
        // Our own copy of something we sent names who it went to.
        let to = extra.remove("to").and_then(|t| t.as_str().map(String::from));
        let to_address = extra.remove("to_address").and_then(|t| t.as_str().map(String::from)).unwrap_or_default();
        let (mut dir, mut peer, mut peer_address) = match (mine, to) {
            (true, Some(to)) => ("out", to, to_address),
            (true, None) => ("note", hex::encode(me), String::new()),
            _ => ("in", sender.clone(), from.to_string()),
        };
        let mut kind = match o.kind {
            env::API => "api",
            _ if body.text.starts_with(INVITE) => "group_invite",
            _ if body.text.starts_with(LEFT) => "group_left",
            _ => "dm",
        };
        // What was read elsewhere before this browser came isn't new here.
        let fresh = at + 2 * DAY > self.began;
        let mut unread = dir == "in" && fresh;
        let mut row = json!({"id": id, "txids": txids, "from_address": from, "at": at, "height": h, "text": body.text,
            "file": body.file.as_ref().map(|f| json!({"name": f.name, "type": f.mime, "size": f.bytes.len()}))});
        match group {
            Some(gid) => {
                let is_mine = mine || same(from, my_address);
                kind = self.line_kind(&gid, from, &sender, &body.text, &extra, at);
                dir = if is_mine { "out" } else { "in" };
                unread = !is_mine && kind == "group" && fresh;
                peer_address = from.to_string();
                row["group"] = json!(gid);
                row["sender"] = json!(sender);
                peer = gid;
            }
            None if kind == "group_invite" => {
                self.on_invite(&sender, &body.text);
                // (It holds the group's secret, which is in the group's own entry: not needed twice.)
                row["text"] = json!("");
            }
            None => {}
        }
        for (k, v) in [("dir", json!(dir)), ("peer", json!(peer)), ("peer_address", json!(peer_address)), ("kind", json!(kind)), ("unread", json!(unread)), ("extra", Value::Object(extra))] {
            row[k] = v;
        }
        if let Some(f) = body.file {
            self.files.push((id.clone(), f));
        }
        self.rows.insert(id, row);
        self.dirty = true;
        true
    }

    /// An invite from someone (their messaging key): the group is kept.
    fn on_invite(&mut self, sender: &str, t: &str) {
        let Some(mut g) = t.strip_prefix(INVITE).and_then(|j| serde_json::from_str::<Value>(j).ok()).filter(Value::is_object) else { return };
        let (Some(secret), Some(public)) = (g["secret"].as_str().and_then(key_of), g["public"].as_str().and_then(key_of)) else { return };
        // The key pair must be whole, and the id its own.
        let id = arcade_msg::keys::key_id(&public);
        if *SecretKey::from(secret).public_key().as_bytes() != public || g["id"] != id.as_str() || self.groups.contains_key(&id) {
            return;
        }
        // A new key for a group we are in (someone was removed): only from an admin of the old one.
        if let Some(prev) = g["rotated_from"].as_str().and_then(|p| self.groups.get_mut(p)) {
            if !is_admin(prev, sender) {
                return;
            }
            prev["current"] = json!(false);
        }
        g["current"] = json!(true);
        g["left"] = json!([]);
        self.groups.insert(id, g);
        self.dirty = true;
    }

    /// What a line opened with a group's key is, and what it changes.
    fn line_kind(&mut self, id: &str, from: &str, sender: &str, t: &str, extra: &Map<String, Value>, at: u64) -> &'static str {
        let Some(g) = self.groups.get_mut(id) else { return "group" };
        let mut members = list(&g["members"]);
        let member = members.iter().any(|m| same(text(m, "address"), from) || m["key"] == sender);
        if let Some(added) = extra.get(ADDED_KEY).and_then(|a| a.as_array()) {
            if !member {
                return "group_stranger";
            }
            for m in added.iter().take(50) {
                if key_of(text(m, "key")).is_some() && m["address"].is_string() && !members.iter().any(|x| x["key"] == m["key"]) {
                    members.push(json!({"tag": m["tag"], "key": m["key"], "address": m["address"]}));
                }
            }
            g["members"] = json!(members);
            return "group_added";
        }
        if t.starts_with(LEFT) {
            let mut left = list(&g["left"]);
            if member && !left.iter().any(|x| x == from) {
                left.push(json!(from));
                g["left"] = json!(left);
            }
            return "group_left";
        }
        if let Some(u) = t.strip_prefix(UPDATE) {
            // (The invite already has what changed before it.)
            if member && is_admin(g, sender) && at + 600 >= g["invited"].as_u64().unwrap_or(0) {
                if let Ok(v) = serde_json::from_str::<Value>(u) {
                    if !g["v1"].is_object() {
                        g["v1"] = json!({});
                    }
                    for k in ["admins", "description", "picture", "pinned"] {
                        if !v[k].is_null() {
                            g["v1"][k] = v[k].clone();
                        }
                    }
                }
            }
            return "group_update";
        }
        if member { "group" } else { "group_stranger" }
    }

    /// A group's keys, newest first: lines sealed to older ones are still its history.
    fn lineage(&self, id: &str) -> Vec<String> {
        let mut ids: Vec<String> = vec![id.to_string()];
        while let Some(p) = self.groups.get(&ids[ids.len() - 1]).and_then(|g| g["rotated_from"].as_str()) {
            if !self.groups.contains_key(p) || ids.iter().any(|x| x == p) {
                break;
            }
            ids.push(p.to_string());
        }
        ids
    }

    fn lines(&self, id: &str) -> Vec<&Value> {
        let ids = self.lineage(id);
        let mut v: Vec<&Value> = self.rows.values().filter(|m| (m["kind"] == "group" || m["kind"] == "group_added") && ids.iter().any(|l| m["group"] == l.as_str())).collect();
        v.sort_by_key(|m| m["at"].as_u64());
        v
    }

    fn contact_set(&self) -> HashSet<[u8; 20]> {
        self.contacts.iter().filter_map(|c| c["address"].as_str().and_then(key_hash)).collect()
    }

    /// Everything the Messages tab lists.
    fn view(&self, b: &Book, my_address: &str) -> Value {
        let cons = self.contact_set();
        let short = |m: &Value| json!({"text": text(m, "text").chars().take(120).collect::<String>(), "at": m["at"], "dir": m["dir"], "file": m["file"]["name"]});
        let mut by: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
        for m in self.rows.values().filter(|m| m["kind"] == "dm" || m["kind"] == "api") {
            by.entry(text(m, "peer")).or_default().push(m);
        }
        let (mut chats, mut requests, mut muted) = (Vec::new(), Vec::new(), Vec::new());
        for (peer, mut ms) in by {
            ms.sort_by_key(|m| m["at"].as_u64());
            let Some(last) = ms.last() else { continue };
            let who = b.person(peer, address_in(&ms), &cons);
            let close = who["contact"] == true || ms.iter().any(|m| m["dir"] == "out") || peer == self.me;
            let c = json!({"peer": peer, "who": who, "last": short(last), "unread": ms.iter().filter(|m| m["unread"] == true).count(), "count": ms.len()});
            if self.muted.contains(peer) {
                muted.push(c);
            } else if close {
                chats.push(c);
            } else {
                requests.push(c);
            }
        }
        let mut groups: Vec<Value> = self
            .groups
            .iter()
            .filter(|(_, g)| g["current"] == true)
            .map(|(id, g)| {
                let lines = self.lines(id);
                json!({"id": id, "name": g["name"], "members": list(&g["members"]).len(), "picture": picture(&g["v1"]["picture"]), "at": g["created"],
                    "last": lines.last().map(|m| short(m)), "unread": lines.iter().filter(|m| m["unread"] == true).count()})
            })
            .collect();
        for v in [&mut chats, &mut requests, &mut muted, &mut groups] {
            v.sort_by_key(|c| std::cmp::Reverse(c["last"]["at"].as_u64().or(c["at"].as_u64()).unwrap_or(0)));
        }
        let contacts: Vec<Value> = self
            .contacts
            .iter()
            .map(|c| {
                let key = c["address"].as_str().and_then(key_hash).and_then(|h| b.keys.get(&h)).map(|k| k.0.clone());
                json!({"tag": c["tag"], "address": c["address"], "name": c["profile"]["n"], "profile": c["profile"], "key": key})
            })
            .collect();
        let sum = |v: &[Value]| v.iter().map(|c| c["unread"].as_u64().unwrap_or(0)).sum::<u64>();
        let published = key_hash(my_address).and_then(|h| b.keys.get(&h)).is_some_and(|k| k.0 == self.me);
        json!({
            "me": {"key": self.me, "fingerprint": key_of(&self.me).map(|k| arcade_msg::keys::fingerprint(&k)), "address": my_address, "published": published,
                   "publishing": !published && self.announced_at + 1800 > wallet::now()},
            "ready": b.at.is_some(), "read": self.cursor.contains_key(CHAIN),
            "unread": {"chats": sum(&chats), "groups": sum(&groups), "requests": sum(&requests)},
            "chats": chats, "requests": requests, "muted": muted, "groups": groups, "contacts": contacts, "have": b.have,
        })
    }

    fn thread(&mut self, b: &Book, peer: &str) -> Value {
        let cons = self.contact_set();
        let mut ms: Vec<&Value> = self.rows.values().filter(|m| m["peer"] == peer && (m["kind"] == "dm" || m["kind"] == "api")).collect();
        ms.sort_by_key(|m| (m["at"].as_u64(), m["height"].as_u64()));
        let who = b.person(peer, address_in(&ms), &cons);
        let out = json!({"who": who, "muted": self.muted.contains(peer), "messages": ms});
        self.mark_read(|m| m["peer"] == peer && m["group"].is_null());
        out
    }

    fn group_thread(&mut self, b: &Book, id: &str) -> Result<Value, String> {
        let mut g = self.groups.get(id).ok_or("no such group")?.clone();
        if let Some(o) = g.as_object_mut() {
            o.remove("secret");
        }
        if !g["v1"].is_object() {
            g["v1"] = json!({});
        }
        g["v1"]["picture"] = picture(&g["v1"]["picture"]);
        let left = list(&g["left"]);
        // Names as the chain has them now, not as the invite said.
        let cons = self.contact_set();
        let members: Vec<Value> = list(&g["members"])
            .iter()
            .map(|m| {
                let mut p = b.person(text(m, "key"), text(m, "address"), &cons);
                p["admin"] = json!(is_admin(&g, text(m, "key")));
                p["creator"] = json!(g["creator"] == m["key"]);
                p["left"] = json!(left.iter().any(|l| same(l.as_str().unwrap_or(""), text(m, "address"))));
                p["you"] = json!(m["key"] == self.me.as_str());
                p
            })
            .collect();
        let lines: Vec<Value> = self
            .lines(id)
            .into_iter()
            .map(|m| {
                let mut m = m.clone();
                let by = members.iter().position(|p| p["key"] == m["sender"]).or_else(|| members.iter().position(|p| same(text(p, "address"), text(&m, "from_address"))));
                m["by"] = json!(by);
                m
            })
            .collect();
        g["admin"] = json!(is_admin(&g, &self.me));
        g["members"] = json!(members);
        let ids = self.lineage(id);
        self.mark_read(|m| ids.iter().any(|l| m["group"] == l.as_str()));
        Ok(json!({"group": g, "messages": lines}))
    }

    fn mark_read(&mut self, which: impl Fn(&Value) -> bool) {
        for m in self.rows.values_mut().filter(|m| m["unread"] == true) {
            if which(m) {
                m["unread"] = json!(false);
                self.dirty = true;
            }
        }
    }

    /// A message just sent from here: shown at once, and found in its block later.
    fn sent(&mut self, mut row: Value, file: Option<File>) {
        let id = text(&row, "id").to_string();
        row["file"] = json!(file.as_ref().map(|f| json!({"name": f.name, "type": f.mime, "size": f.bytes.len()})));
        for (k, v) in [("at", json!(wallet::now())), ("height", json!(0)), ("unread", json!(false))] {
            row[k] = v;
        }
        if let Some(f) = file {
            self.files.push((id.clone(), f));
        }
        self.rows.insert(id, row);
        self.dirty = true;
    }
}

/// The address the latest message of a conversation names.
fn address_in<'a>(ms: &[&'a Value]) -> &'a str {
    ms.iter().rev().map(|m| text(m, "peer_address")).find(|a| !a.is_empty()).unwrap_or("")
}

/// A group's picture, when it is a small picture and nothing else.
fn picture(v: &Value) -> Value {
    let kinds = ["data:image/jpeg;base64,", "data:image/png;base64,", "data:image/webp;base64,", "data:image/gif;base64,"];
    let ok = |p: &str| p.len() <= 8_000 && kinds.iter().any(|k| p.strip_prefix(k).is_some_and(|b| b.bytes().all(|b| b.is_ascii_alphanumeric() || b"/+=".contains(&b))));
    v.as_str().filter(|p| ok(p)).map_or(Value::Null, |p| json!(p))
}

// ---------------------------------------------------------------- reading the chain

/// Everything new on `chain` since the last time.
fn read_chain(s: &AppState, chain: &str, my_address: &str) -> Result<(usize, bool), String> {
    let start = with(s, |m, _| Ok(m.cursor.get(chain).cloned()))?;
    // A few blocks again.
    let mut after = start.as_deref().map(|k| format!("{:08x}{:08x}", height(k).saturating_sub(AGAIN), 0));
    let (mut new, mut group) = (0, false);
    loop {
        let mut q = json!({"chain": chain, "table": "cand", "limit": PAGE});
        if let Some(a) = &after {
            q["after"] = json!(a);
        }
        let v = s.mesh.x(chain, "explorer.msg_rows", q)?;
        if v["indexed"] == false {
            return Err("the arcade asked doesn't keep messages".into());
        }
        let rows = list(&v["rows"]);
        let last = rows.iter().filter_map(|r| r["k"].as_str()).filter(|k| k.len() == 16).max().map(String::from);
        let (n, g) = with(s, |m, keys| {
            let r = m.feed(keys, my_address, &rows);
            let had = m.cursor.contains_key(chain);
            let c = m.cursor.entry(chain.into()).or_default();
            if let Some(l) = last.as_ref().filter(|l| **l > *c) {
                *c = l.clone();
                m.dirty = true;
            }
            m.dirty |= !had;
            Ok(r)
        })?;
        new += n;
        group |= g;
        match last {
            Some(l) if v["more"] == true && after.as_ref().map_or(true, |a| l > *a) => after = Some(l),
            _ => return Ok((new, group)),
        }
    }
}

/// Reads what is new, the people followed and their keys: what [`state`] says, and how many messages are new.
fn check(s: &AppState, whole: bool) -> Result<Value, String> {
    need_name(s)?;
    let me = s.wallet.row_address(CHAIN, None)?;
    let Ok(_one) = READING.try_lock() else { return state(s) };
    let again = || {
        *OLD_READ.lock().unwrap() = None;
        with(s, |m, _| {
            m.cursor.clear();
            m.parts.clear();
            m.dirty = true;
            Ok(())
        })
    };
    if whole {
        again()?;
    }
    let old_due = || OLD_READ.lock().unwrap().as_ref().map_or(true, |(a, t)| *a != me || t.elapsed() > Duration::from_secs(600));
    let mail = || -> Result<usize, String> {
        let mut new = 0;
        for _ in 0..3 {
            let mut joined = false;
            // The old chain first: what was said there is older. One chain's trouble doesn't keep the other away.
            if old_due() {
                if let Ok((n, g)) = read_chain(s, OLD, &me) {
                    *OLD_READ.lock().unwrap() = Some((me.clone(), Instant::now()));
                    new += n;
                    joined |= g;
                }
            }
            let (n, g) = read_chain(s, CHAIN, &me)?;
            new += n;
            if !(joined || g) {
                break;
            }
            // A group just joined: its earlier lines are looked for among everything.
            again()?;
        }
        Ok(new)
    };
    let gone = || "the mesh thread stopped".to_string();
    let (b, follows, mail) = std::thread::scope(|t| {
        let b = t.spawn(|| book(s, Duration::from_secs(if whole { 0 } else { 300 })));
        let f = t.spawn(|| s.mesh.x(CHAIN, "explorer.arc_ledger", json!({"op": "a_follows", "args": {"address": me}})));
        let mail = mail();
        (b.join().unwrap_or_else(|_| Err(gone())), f.join().unwrap_or_else(|_| Err(gone())), mail)
    });
    if let Ok(v) = &follows {
        let now = list(&v["following"]);
        with(s, |m, _| {
            if m.contacts != now {
                m.contacts = now;
                m.dirty = true;
            }
            Ok(())
        })?;
    }
    let mut out = state(s)?;
    out["new"] = json!(mail.as_ref().ok());
    out["why"] = json!([mail.err(), b.err(), follows.err()].into_iter().flatten().next());
    Ok(out)
}

fn kept_book() -> Book {
    BOOK.lock().unwrap().clone().unwrap_or_default()
}

/// What is kept here, without asking the mesh.
fn state(s: &AppState) -> Result<Value, String> {
    let me = s.wallet.row_address(CHAIN, None)?;
    let b = kept_book();
    with(s, |m, _| Ok(m.view(&b, &me)))
}

// ---------------------------------------------------------------- sending

/// The longest payload a message of `len` bytes to `people` is cut into: small pieces while they are few.
fn room(len: usize, people: usize) -> usize {
    let n = env::private_count(len, SMALL);
    if n <= PIECES && n * people.max(1) <= ROW { SMALL } else { env::MAX_PAYLOAD }
}

fn seal(keys: &MsgKeys, to: &[u8; 32], body: &[u8], room: usize) -> Vec<Vec<u8>> {
    env::private_within(&keys.secret, &PublicKey::from(*to), body, room)
}

/// A message as it goes out: the recipient's records, and the copy sealed to ourselves (so the 12 words bring it back).
fn private(keys: &MsgKeys, to: &[u8; 32], address: &str, t: &str, file: Option<File>) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let mut body = Body::text(t);
    body.file = file;
    let theirs = body.encode();
    body.extra.insert("to".into(), json!(hex::encode(to)));
    body.extra.insert("to_address".into(), json!(address));
    let ours = body.encode();
    let r = room(ours.len(), 2);
    (seal(keys, to, &theirs, r), if *to == keys.public_bytes() { Vec::new() } else { seal(keys, &keys.public_bytes(), &ours, r) })
}

/// What these records cost: their fees, and what their own outputs lock.
fn cost(s: &AppState, payloads: &[Vec<u8>], per_kb: u64) -> Result<u64, String> {
    payloads.iter().map(|p| s.wallet.record_cost(&arcade_wallet::tx::any_data(p), per_kb)).sum()
}

const NOTHING: &str = "nothing was sent";

/// Signs and sends records, each spending the change of the one before. (their transactions, the cost).
fn send(s: &AppState, payloads: &[Vec<u8>]) -> Result<(Vec<String>, u64), String> {
    if payloads.len() > ROW_MOST {
        return Err(format!("that is too much at once, so {NOTHING}: make it shorter, or add fewer people"));
    }
    // All of it paid for before any of it goes.
    let need = cost(s, payloads, kept_book().per_kb.max(1))?;
    let me = s.wallet.address(CHAIN)?;
    let have = s.wallet.balance(&s.mesh, CHAIN, &me).map_err(|e| format!("{e}: {NOTHING}"))?.0;
    if have < need {
        return Err(format!("this costs about {} ARCADE and your ARCADE address has {}: {NOTHING}", wallet::fmt_amount(need), wallet::fmt_amount(have)));
    }
    let (mut txids, mut paid) = (Vec::new(), 0);
    for p in payloads {
        let r = s.wallet.plan_record(&s.mesh, &arcade_wallet::tx::any_data(p)).and_then(|plan| Ok((profile::send(s, &plan, &[])?, plan.fee + plan.sent)));
        match r {
            Ok((t, c)) => {
                txids.push(t);
                paid += c;
            }
            Err(e) if txids.is_empty() => return Err(format!("{e}: {NOTHING}")),
            Err(e) => return Err(format!("only {} of {} pieces went out: {e}", txids.len(), payloads.len())),
        }
    }
    Ok((txids, paid))
}

const DISPUTED: &str = "two arcades give different keys for this person right now, so nothing is sent to them: try again in a few minutes";

/// Who `name` is (@name, ARCADE address or messaging key), and the key to write to them with.
fn who(b: &Book, name: &str) -> Result<Value, String> {
    let n = name.trim();
    if key_of(n).is_some() {
        return match b.owner(n, "") {
            Some(h) if b.disputed.contains(&h) => Err(DISPUTED.into()),
            _ => Ok(b.person(n, "", &HashSet::new())),
        };
    }
    let h = match key_hash(n) {
        Some(h) => h,
        None => {
            let t = n.trim_start_matches('@').to_ascii_lowercase();
            if t.is_empty() {
                return Err("type an @name".into());
            }
            *b.tags.get(&t).ok_or_else(|| format!("nobody has the name @{t} on the ARCADE chain"))?
        }
    };
    if b.disputed.contains(&h) {
        return Err(DISPUTED.into());
    }
    let Some((key, _)) = b.keys.get(&h) else {
        return Err(format!("{n} hasn't turned messages on yet (their messaging key isn't published), so nothing can be sealed for them"));
    };
    let mut p = b.person(key, &address_of(h), &HashSet::new());
    p["address"] = json!(address_of(h));
    Ok(p)
}

fn file_in(v: &Value) -> Result<Option<File>, String> {
    use base64::Engine;
    if v.is_null() {
        return Ok(None);
    }
    let bytes = match v["data"].as_str() {
        Some(d) => base64::engine::general_purpose::STANDARD.decode(d).map_err(|_| "that file could not be read")?,
        // (Only what it would cost is asked.)
        None => vec![0; (v["size"].as_u64().unwrap_or(0) as usize).min(FILE_MOST + 1)],
    };
    if bytes.len() > FILE_MOST {
        return Err(format!("pick a file under {} kB: it is kept on the chain", FILE_MOST / 1000));
    }
    let name: String = text(v, "name").chars().filter(|c| !c.is_control()).take(80).collect();
    let mime: String = text(v, "type").chars().filter(char::is_ascii).take(80).collect();
    Ok(Some(File { name: if name.is_empty() { "file".into() } else { name }, mime: if mime.is_empty() { "application/octet-stream".into() } else { mime }, bytes }))
}

/// What a message would cost: {cost, txs}.
fn quote(s: &AppState, a: &Value) -> Result<Value, String> {
    let (keys, _) = s.wallet.mail_keys()?;
    let (t, file) = (text(a, "text"), file_in(&a["file"])?);
    // (To any key: the length is the same.)
    let all = if a["group"].is_string() {
        let mut b = Body::text(t);
        b.file = file;
        let b = b.encode();
        seal(&keys, &[9; 32], &b, room(b.len(), 1))
    } else {
        let (x, y) = private(&keys, &[9; 32], &address_of([0; 20]), t, file);
        x.into_iter().chain(y).collect()
    };
    Ok(json!({"cost": cost(s, &all, kept_book().per_kb.max(1))?, "txs": all.len()}))
}

/// A line to a group, sealed to the group's key.
fn say(s: &AppState, gid: &str, t: &str, file: Option<File>, extra: Map<String, Value>) -> Result<Value, String> {
    let (keys, _) = s.wallet.mail_keys()?;
    let public = with(s, |m, _| m.groups.get(gid).and_then(|g| key_of(text(g, "public"))).ok_or_else(|| "no such group".to_string()))?;
    let mut b = Body::text(t);
    b.file = file.clone();
    b.extra = extra.clone();
    let body = b.encode();
    let (txids, paid) = send(s, &seal(&keys, &public, &body, room(body.len(), 1)))?;
    let me = s.wallet.address(CHAIN)?;
    let kind = if t.starts_with(LEFT) {
        "group_left"
    } else if t.starts_with(UPDATE) {
        "group_update"
    } else if extra.contains_key(ADDED_KEY) {
        "group_added"
    } else {
        "group"
    };
    let row = json!({"id": txids[0], "txids": txids, "dir": "out", "peer": gid, "group": gid, "peer_address": me, "from_address": me,
        "sender": hex::encode(keys.public_bytes()), "kind": kind, "text": t, "extra": Value::Object(extra), "cost": paid});
    with(s, |m, _| {
        m.sent(row, file);
        Ok(())
    })?;
    Ok(json!({"id": txids[0], "cost": paid, "txs": txids.len()}))
}

fn write(s: &AppState, a: &Value) -> Result<Value, String> {
    // (A leading NUL is how Arcade marks its own words: never a person's.)
    let (t, file) = (text(a, "text").trim().trim_start_matches('\u{0}'), file_in(&a["file"])?);
    if t.is_empty() && file.is_none() {
        return Err("write something first".into());
    }
    if t.len() > 20_000 {
        return Err("that is too long for one message".into());
    }
    if let Some(g) = a["group"].as_str() {
        return say(s, g, t, file, Map::new());
    }
    let p = who(&book(s, Duration::from_secs(60))?, text(a, "to"))?;
    let key = key_of(text(&p, "key")).ok_or("no messaging key")?;
    let (keys, _) = s.wallet.mail_keys()?;
    let (theirs, ours) = private(&keys, &key, text(&p, "address"), t, file.clone());
    let n = theirs.len();
    let all: Vec<Vec<u8>> = theirs.into_iter().chain(ours).collect();
    let (txids, paid) = send(s, &all)?;
    let (to_them, own) = txids.split_at(n);
    // Known by our own copy's transaction, under which it is found on the chain again.
    let id = own.first().or(to_them.first()).cloned().unwrap_or_default();
    let dir = if key == keys.public_bytes() { "note" } else { "out" };
    let row = json!({"id": id, "txids": to_them, "own_txids": own, "dir": dir, "peer": p["key"], "peer_address": p["address"], "kind": "dm", "text": t, "extra": {}, "cost": paid});
    with(s, |m, _| {
        m.sent(row, file);
        Ok(())
    })?;
    Ok(json!({"id": id, "to": p, "cost": paid, "txs": txids.len()}))
}

/// Publishes our messaging key on the ARCADE chain (an Arcade does it by itself), so people can write to us.
fn announce(s: &AppState, go: bool) -> Result<Value, String> {
    let (keys, _) = s.wallet.mail_keys()?;
    let me = s.wallet.address(CHAIN)?;
    let h = key_hash(&me).ok_or("a bad address")?;
    let b = book(s, Duration::from_secs(60))?;
    let tag = b.cards.get(&h).and_then(|c| c["tag"].as_str()).map(String::from).ok_or("claim an @name with this wallet first: your messaging key goes out with it")?;
    if b.keys.get(&h).is_some_and(|k| k.0 == hex::encode(keys.public_bytes())) {
        return Err("your messages are on already".into());
    }
    let a = arcade_msg::public::Announce { key: keys.public_bytes(), hash160: Some(h), name: tag.clone(), tag: Some(tag), ..Default::default() }.encode();
    if !go {
        return Ok(json!({"cost": cost(s, &[a], b.per_kb.max(1))?}));
    }
    let (_, paid) = send(s, &[a])?;
    with(s, |m, _| {
        m.announced_at = wallet::now();
        m.dirty = true;
        Ok(())
    })?;
    Ok(json!({"cost": paid}))
}

// ---------------------------------------------------------------- groups

/// The people named, as a group's members.
fn members_of(b: &Book, names: &Value) -> Result<Vec<Value>, String> {
    let names = list(names);
    if names.len() > 50 {
        return Err("at most 50 people at a time".into());
    }
    let mut out: Vec<Value> = Vec::new();
    for n in names.iter().filter_map(|n| n.as_str()).filter(|n| !n.trim().is_empty()) {
        let w = who(b, n)?;
        if !out.iter().any(|m| m["key"] == w["key"]) {
            out.push(json!({"tag": w["tag"], "key": w["key"], "address": w["address"]}));
        }
    }
    Ok(out)
}

/// One invite (with the group's key) sealed to each of `to`.
fn invites(keys: &MsgKeys, g: &Value, to: &[String]) -> Result<Vec<Vec<u8>>, String> {
    let body = Body::text(&format!("{INVITE}{g}")).encode();
    let r = room(body.len(), to.len());
    let mut out = Vec::new();
    for k in to {
        out.extend(seal(keys, &key_of(k).ok_or("a bad member key")?, &body, r));
    }
    if out.len() > ROW_MOST {
        return Err("that is too many people at once: start with fewer and add the rest after a block or two".into());
    }
    Ok(out)
}

/// The members' keys, our own last (our copy brings the group back from the 12 words).
fn everyone(g: &Value, me: &str) -> Vec<String> {
    let mut v: Vec<String> = list(&g["members"]).iter().map(|m| text(m, "key").to_string()).filter(|k| k != me).collect();
    v.push(me.into());
    v
}

/// A new group key: (its id, secret, public).
fn fresh_key() -> (String, String, String) {
    let sk = SecretKey::from(rand::random::<[u8; 32]>());
    let pk = *sk.public_key().as_bytes();
    (arcade_msg::keys::key_id(&pk), hex::encode(sk.to_bytes()), hex::encode(pk))
}

/// Keeps a group as the current one, in the place of `old`.
fn keep_group(s: &AppState, g: &Value, old: Option<&str>) -> Result<(), String> {
    with(s, |m, _| {
        if let Some(o) = old.and_then(|o| m.groups.get_mut(o)) {
            o["current"] = json!(false);
        }
        let mut g = g.clone();
        g["current"] = json!(true);
        if !g["left"].is_array() {
            g["left"] = json!([]);
        }
        m.groups.insert(text(&g, "id").into(), g);
        m.dirty = true;
        Ok(())
    })
}

/// Invites go out with the group kept here first (one that reached people and not us would be worse than one nobody
/// heard of); when nothing went out it is forgotten again.
fn send_group(s: &AppState, g: &Value, old: Option<&str>, p: &[Vec<u8>]) -> Result<u64, String> {
    let id = text(g, "id").to_string();
    keep_group(s, g, old)?;
    match send(s, p) {
        Ok((_, paid)) => Ok(paid),
        Err(e) => {
            if e.contains(NOTHING) {
                with(s, |m, _| {
                    m.groups.remove(&id);
                    if let Some(o) = old.and_then(|o| m.groups.get_mut(o)) {
                        o["current"] = json!(true);
                    }
                    m.dirty = true;
                    Ok(())
                })?;
            }
            Err(e)
        }
    }
}

/// A group's doings. Without `go` nothing is sent: what it would cost.
fn group(s: &AppState, a: &Value) -> Result<Value, String> {
    let go = a["go"] == true;
    let what = text(a, "what");
    let (keys, _) = s.wallet.mail_keys()?;
    let me = hex::encode(keys.public_bytes());
    let my_address = s.wallet.address(CHAIN)?;
    let b = book(s, Duration::from_secs(60))?;
    let rate = b.per_kb.max(1);
    let my_tag = key_hash(&my_address).and_then(|h| b.cards.get(&h)).and_then(|c| c["tag"].as_str()).map(String::from);
    let (id, now) = (text(a, "id").to_string(), wallet::now());
    if what == "create" {
        let name = text(a, "name").trim();
        if name.is_empty() || name.len() > 60 {
            return Err("a group's name is 1 to 60 characters".into());
        }
        let mut members = members_of(&b, &a["members"])?;
        members.retain(|m| m["key"] != me.as_str());
        if members.is_empty() {
            return Err("pick at least one person".into());
        }
        let people = members.len();
        members.push(json!({"tag": my_tag, "key": me, "address": my_address}));
        let (gid, secret, public) = fresh_key();
        let g = json!({"id": gid, "root": gid, "name": name, "secret": secret, "public": public, "members": members, "creator": me, "rotated_from": null, "created": now, "invited": now,
            "v1": {"admins": [me], "description": text(a, "description").trim(), "picture": null, "pinned": null}});
        let p = invites(&keys, &g, &everyone(&g, &me))?;
        if !go {
            return Ok(json!({"cost": cost(s, &p, rate)?, "txs": p.len(), "people": people}));
        }
        let paid = send_group(s, &g, None, &p)?;
        return Ok(json!({"id": gid, "cost": paid}));
    }
    let g = with(s, |m, _| m.groups.get(&id).cloned().ok_or_else(|| "no such group".to_string()))?;
    let line = |t: &str, extra: Map<String, Value>| -> Result<u64, String> {
        let mut b = Body::text(t);
        b.extra = extra;
        let body = b.encode();
        cost(s, &seal(&keys, &[9; 32], &body, room(body.len(), 1)), rate)
    };
    match what {
        "leave" => {
            let t = format!("{LEFT}{}", json!({"at": now}));
            if !go {
                return Ok(json!({"cost": line(&t, Map::new())?}));
            }
            let r = say(s, &id, &t, None, Map::new())?;
            with(s, |m, _| {
                if let Some(g) = m.groups.get_mut(&id) {
                    g["current"] = json!(false);
                    g["mine_left"] = json!(true);
                }
                m.dirty = true;
                Ok(())
            })?;
            Ok(r)
        }
        "add" => {
            let mut members = list(&g["members"]);
            let new: Vec<Value> = members_of(&b, &a["members"])?.into_iter().filter(|m| !members.iter().any(|x| x["key"] == m["key"])).collect();
            if new.is_empty() {
                return Err("pick someone who isn't in this group yet".into());
            }
            members.extend(new.iter().cloned());
            let mut g = g;
            g["members"] = json!(members);
            g["invited"] = json!(now);
            let mut out = g.clone();
            if let Some(o) = out.as_object_mut() {
                for k in ["current", "left", "mine_left"] {
                    o.remove(k);
                }
            }
            // The key goes to the people added and nobody else; one line tells everyone in the group who came.
            let to: Vec<String> = new.iter().map(|m| text(m, "key").to_string()).collect();
            let p = invites(&keys, &out, &to)?;
            let names: Vec<String> = new.iter().map(|m| m["tag"].as_str().map_or_else(|| text(m, "address").to_string(), |t| format!("@{t}"))).collect();
            let t = format!("{} added {}", my_tag.map_or("A member".into(), |t| format!("@{t}")), names.join(", "));
            let extra = Map::from_iter([(ADDED_KEY.to_string(), json!(new))]);
            if !go {
                return Ok(json!({"cost": cost(s, &p, rate)? + line(&t, extra)?, "txs": p.len() + 1, "people": new.len()}));
            }
            let (_, paid) = send(s, &p)?;
            keep_group(s, &g, None)?;
            let r = say(s, &id, &t, None, extra).map_err(|e| format!("{} invited, but the line telling the group failed: {e}", names.join(", ")))?;
            Ok(json!({"id": id, "cost": paid + r["cost"].as_u64().unwrap_or(0)}))
        }
        _ if !is_admin(&g, &me) => Err("only the group's admins can do that".into()),
        "update" => {
            let keys_ = ["admins", "description", "picture", "pinned"];
            let v: Map<String, Value> = keys_.iter().filter(|k| !a["changes"][**k].is_null()).map(|k| (k.to_string(), a["changes"][*k].clone())).collect();
            if v.get("picture").and_then(|p| p.as_str()).is_some_and(|p| p.len() > 6000) {
                return Err("the group's picture must be smaller".into());
            }
            let t = format!("{UPDATE}{}", json!(v));
            if !go {
                return Ok(json!({"cost": line(&t, Map::new())?}));
            }
            let r = say(s, &id, &t, None, Map::new())?;
            with(s, |m, _| {
                if let Some(g) = m.groups.get_mut(&id) {
                    if !g["v1"].is_object() {
                        g["v1"] = json!({});
                    }
                    for (k, x) in v {
                        g["v1"][k] = x;
                    }
                }
                m.dirty = true;
                Ok(())
            })?;
            Ok(r)
        }
        "remove" => {
            // A new key for everyone else: whoever is taken out can't read what comes after.
            let gone = list(&a["keys"]);
            if gone.is_empty() || gone.iter().any(|k| *k == g["creator"] || *k == me.as_str()) {
                return Err("pick who to take out (not yourself, nor who made the group)".into());
            }
            let members: Vec<Value> = list(&g["members"]).into_iter().filter(|m| !gone.contains(&m["key"])).collect();
            let mut v1 = g["v1"].clone();
            if v1["admins"].is_array() {
                v1["admins"] = json!(list(&v1["admins"]).into_iter().filter(|x| !gone.contains(x)).collect::<Vec<_>>());
            }
            let (gid, secret, public) = fresh_key();
            let ng = json!({"id": gid, "root": g["root"], "name": g["name"], "secret": secret, "public": public, "members": members, "creator": g["creator"], "rotated_from": id,
                "created": g["created"], "invited": now, "v1": v1});
            let p = invites(&keys, &ng, &everyone(&ng, &me))?;
            if !go {
                return Ok(json!({"cost": cost(s, &p, rate)?, "txs": p.len()}));
            }
            let paid = send_group(s, &ng, Some(&id), &p)?;
            Ok(json!({"id": gid, "cost": paid}))
        }
        _ => Err("not a group's doing".into()),
    }
}

// ---------------------------------------------------------------- files

fn file(s: &AppState, id: &str) -> Result<(String, Vec<u8>), String> {
    use base64::Engine;
    let (_, bx) = s.wallet.mail_keys()?;
    let v = vault::get_box(&s.dir.join(DIR), &file_name(&bx, id), &bx)?.ok_or("this file isn't here any more")?;
    let b = base64::engine::general_purpose::STANDARD.decode(text(&v, "data")).map_err(|e| e.to_string())?;
    Ok((text(&v, "name").into(), b))
}

/// A name a file from someone else may have on this computer.
fn safe_name(n: &str) -> String {
    let n: String = n.rsplit(['/', '\\']).next().unwrap_or("").chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).take(80).collect();
    let n = n.trim_matches(['.', ' ']).to_string();
    let stem = n.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT"));
    if n.is_empty() || device { format!("file-{n}") } else { n }
}

fn save(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::io::Write;
    let name = safe_name(name);
    let (stem, ext) = name.rsplit_once('.').map_or((name.as_str(), String::new()), |(a, b)| (a, format!(".{b}")));
    for i in 0..1000 {
        let p = dir.join(if i == 0 { name.clone() } else { format!("{stem} ({i}){ext}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => return f.write_all(bytes).map(|_| p).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("a file of that name is there already".into())
}

/// The frame's questions (its own buttons only: lib.rs `msg`). What sends is asked for by the user's press there, with
/// the cost shown.
pub fn call(s: &AppState, what: &str, a: &Value, downloads: &Path) -> Result<Value, String> {
    let one = || SENDING.try_lock().map_err(|_| "something is still being sent: wait a moment".to_string());
    match what {
        "state" => state(s),
        "check" => check(s, a["whole"] == true),
        "thread" => {
            s.wallet.address(CHAIN)?; // (counts as use)
            let b = kept_book();
            with(s, |m, _| match a["group"].as_str() {
                Some(g) => m.group_thread(&b, g),
                None => Ok(m.thread(&b, text(a, "peer"))),
            })
        }
        "who" => {
            need_name(s)?;
            who(&book(s, Duration::from_secs(300))?, text(a, "name"))
        }
        "quote" => quote(s, a),
        "send" | "announce" | "group" => {
            let _one = one()?;
            need_name(s)?;
            match what {
                "send" => write(s, a),
                "announce" => announce(s, a["go"] == true),
                _ => group(s, a),
            }
        }
        "mute" => {
            let key = text(a, "key").to_string();
            with(s, |m, _| {
                if a["on"] == true {
                    m.muted.insert(key);
                } else {
                    m.muted.remove(&key);
                }
                m.dirty = true;
                Ok(())
            })?;
            state(s)
        }
        "picture" => {
            use base64::Engine;
            let (_, b) = file(s, text(a, "id"))?;
            let kind = profile::picture_type(&b).ok_or("not a picture")?;
            Ok(json!(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&b))))
        }
        "save" => {
            let (name, b) = file(s, text(a, "id"))?;
            Ok(json!(save(downloads, &name, &b)?.to_string_lossy()))
        }
        _ => Err("not a question about messages".into()),
    }
}

fn need_name(s: &AppState) -> Result<(), String> {
    if s.registered() { Ok(()) } else { Err(web3::NEED_NAME.into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: [u8; 20] = [1; 20];
    const B: [u8; 20] = [2; 20];
    const C: [u8; 20] = [3; 20];

    fn keys(n: u8) -> MsgKeys {
        MsgKeys::from_seed(&[n; 64])
    }
    fn mail(n: u8) -> Mail {
        Mail { me: hex::encode(keys(n).public_bytes()), ..Default::default() }
    }
    fn rows(from: [u8; 20], h: u32, tx: &str, p: &[Vec<u8>]) -> Vec<Value> {
        p.iter().enumerate().map(|(i, p)| json!({"k": format!("{h:08x}{i:08x}"), "t": 1000 + h, "v": {"txid": format!("{tx}{i}"), "from": address_of(from), "kind": p[5], "payload": hex::encode(p)}})).collect()
    }
    fn book_of(v: &[([u8; 20], u8, &str)]) -> Book {
        let mut b = Book { at: Some(Instant::now()), ..Default::default() };
        let k: Vec<Value> = v.iter().map(|(h, n, _)| json!({"v": {"address": address_of(*h), "pubkey": hex::encode(keys(*n).public_bytes()), "stated": true}})).collect();
        b.add_keys(&[k.clone(), k]);
        b.add_cards(&[v.iter().map(|(h, _, t)| json!({"tag": t, "address": address_of(*h), "profile": {"n": t.to_uppercase()}})).collect()]);
        b
    }

    #[test]
    fn our_own_name_is_in_the_list_asked_for() {
        assert!(names_page(1)["req"]["args"]["me"].is_null() && names_page(1)["req"]["args"]["offset"] == PAGE);
    }

    #[test]
    fn a_message_and_our_copy_of_it() {
        let (a, b) = (keys(1), keys(2));
        let f = File { name: "x.bin".into(), mime: "a/b".into(), bytes: vec![7; 3000] };
        for (t, file) in [("hello", None), ("with a file", Some(f.clone()))] {
            let (theirs, ours) = private(&a, &b.public_bytes(), &address_of(B), t, file.clone());
            assert!(theirs.iter().chain(&ours).all(|p| p.len() <= SMALL));
            assert_eq!(theirs.len() > 1, file.is_some());
            let all = [rows(A, 5, "t", &theirs), rows(A, 6, "o", &ours)].concat();
            let (mut ma, mut mb, mut mc) = (mail(1), mail(2), mail(3));
            assert_eq!(ma.feed(&a, &address_of(A), &all).0, 1);
            assert_eq!(mb.feed(&b, &address_of(B), &all).0, 1);
            assert_eq!(mc.feed(&keys(3), &address_of(C), &all).0, 0, "nobody else opens it");
            // Read again: nothing new.
            assert_eq!(mb.feed(&b, &address_of(B), &all).0, 0);
            let (ra, rb) = (ma.rows.values().next().unwrap(), mb.rows.values().next().unwrap());
            assert_eq!((text(ra, "dir"), text(ra, "peer"), text(ra, "text"), text(ra, "id")), ("out", &hex::encode(b.public_bytes())[..], t, "o0"));
            assert_eq!((text(rb, "dir"), text(rb, "peer"), text(rb, "text")), ("in", &hex::encode(a.public_bytes())[..], t));
            assert_eq!(mb.files.first().map(|f| f.1.bytes.len()), file.map(|f| f.bytes.len()));
        }
    }

    #[test]
    fn our_own_send_is_found_in_its_block() {
        let (a, b) = (keys(1), keys(2));
        let (theirs, ours) = private(&a, &b.public_bytes(), &address_of(B), "hi", None);
        let mut m = mail(1);
        m.sent(json!({"id": "o0", "txids": ["t0"], "own_txids": ["o0"], "dir": "out", "peer": hex::encode(b.public_bytes()), "kind": "dm", "text": "hi"}), None);
        assert_eq!(m.feed(&a, &address_of(A), &[rows(A, 9, "t", &theirs), rows(A, 9, "o", &ours)].concat()).0, 0);
        assert_eq!((m.rows.len(), &m.rows["o0"]["height"]), (1, &json!(9)));
    }

    #[test]
    fn chats_requests_and_contacts() {
        let (a, b) = (keys(1), keys(2));
        let bk = book_of(&[(A, 1, "ann"), (B, 2, "bob")]);
        let mut m = mail(2);
        m.feed(&b, &address_of(B), &rows(A, 5, "t", &private(&a, &b.public_bytes(), &address_of(B), "hi", None).0));
        let v = m.view(&bk, &address_of(B));
        assert_eq!((v["requests"][0]["who"]["tag"].as_str(), v["unread"]["requests"].as_u64(), v["chats"].as_array().unwrap().len()), (Some("ann"), Some(1), 0));
        assert_eq!((v["me"]["published"].as_bool(), v["me"]["address"].as_str()), (Some(true), Some(&address_of(B)[..])));
        // Followed: a chat, and in the contacts with their key.
        m.contacts = vec![json!({"tag": "ann", "address": address_of(A)}), json!({"tag": "cat", "address": address_of(C)})];
        let v = m.view(&bk, &address_of(B));
        assert_eq!((v["chats"].as_array().unwrap().len(), v["requests"].as_array().unwrap().len()), (1, 0));
        assert_eq!((v["contacts"][0]["key"].as_str(), v["contacts"][1]["key"].is_null()), (Some(&hex::encode(a.public_bytes())[..]), true));
        // Opening it marks it read; muted takes it out.
        assert_eq!(m.thread(&bk, &hex::encode(a.public_bytes()))["messages"][0]["text"], "hi");
        assert_eq!(m.view(&bk, &address_of(B))["unread"]["chats"], 0);
        m.muted.insert(hex::encode(a.public_bytes()));
        assert_eq!(m.view(&bk, &address_of(B))["muted"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn somebody_elses_key_isnt_taken_for_theirs() {
        let mut b = book_of(&[(A, 1, "ann"), (C, 1, "mallory")]);
        let k = hex::encode(keys(1).public_bytes());
        assert_eq!(b.person(&k, &address_of(A), &HashSet::new())["tag"], "ann");
        assert!(who(&b, "@ann").is_ok());
        // Arcades that differ about a key: not written to.
        b.add_keys(&[vec![], vec![json!({"v": {"address": address_of(A), "pubkey": hex::encode(keys(5).public_bytes())}})]]);
        assert_eq!(who(&b, "@Ann").unwrap_err(), DISPUTED);
        assert!(who(&b, "@nobody").unwrap_err().contains("nobody has the name"));
    }

    #[test]
    fn groups_as_arcade_has_them() {
        let (a, b, c) = (keys(1), keys(2), keys(3));
        let hexes: Vec<String> = [&a, &b, &c].iter().map(|k| hex::encode(k.public_bytes())).collect();
        let sk = SecretKey::from([42u8; 32]);
        let (pk, me) = (*sk.public_key().as_bytes(), &hexes[0]);
        let id = arcade_msg::keys::key_id(&pk);
        let member = |h: [u8; 20], k: &String, t: &str| json!({"tag": t, "key": k, "address": address_of(h)});
        let g = json!({"id": id, "root": id, "name": "pals", "secret": hex::encode(sk.to_bytes()), "public": hex::encode(pk), "creator": me, "rotated_from": null, "created": 900, "invited": 900,
            "members": [member(A, me, "ann"), member(B, &hexes[1], "bob")], "v1": {"admins": [me], "description": "d"}});
        let inv = invites(&a, &g, &everyone(&g, me)).unwrap();
        let line = |k: &MsgKeys, t: &str, extra: Map<String, Value>| {
            let mut b = Body::text(t);
            b.extra = extra;
            seal(k, &pk, &b.encode(), SMALL)
        };
        let added = Map::from_iter([(ADDED_KEY.to_string(), json!([member(C, &hexes[2], "cat")]))]);
        let all = [
            rows(A, 4, "early", &line(&a, "before you came", Map::new())),
            rows(A, 5, "inv", &inv),
            rows(A, 6, "hi", &line(&a, "hi all", Map::new())),
            rows([9; 20], 7, "str", &line(&keys(9), "let me in", Map::new())),
            rows(B, 8, "upb", &line(&b, &format!("{UPDATE}{}", json!({"description": "bob's"})), Map::new())),
            rows(A, 9, "upa", &line(&a, &format!("{UPDATE}{}", json!({"description": "new", "pinned": "hi0"})), Map::new())),
            rows(A, 10, "add", &line(&a, "@ann added @cat", added)),
            rows(B, 11, "bye", &line(&b, &format!("{LEFT}{{}}"), Map::new())),
        ]
        .concat();
        let mut m = mail(2);
        let (_, again) = m.feed(&b, &address_of(B), &all);
        assert!(again, "a new group: its earlier lines are looked for");
        assert_eq!(m.feed(&b, &address_of(B), &all).0, 1);
        let bk = book_of(&[(A, 1, "ann"), (B, 2, "bob"), (C, 3, "cat")]);
        let t = m.group_thread(&bk, &id).unwrap();
        let said: Vec<&str> = t["messages"].as_array().unwrap().iter().map(|l| text(l, "text")).collect();
        assert_eq!(said, ["before you came", "hi all", "@ann added @cat"]);
        assert_eq!((t["group"]["v1"]["description"].as_str(), t["group"]["members"].as_array().unwrap().len(), t["group"]["admin"].as_bool()), (Some("new"), 3, Some(false)));
        assert!(t["group"]["secret"].is_null() && !m.rows.values().any(|r| r.to_string().contains(&hex::encode(sk.to_bytes()))));
        assert_eq!(t["group"]["members"][1]["left"], true);
        // A new key from someone who isn't an admin is not taken; from an admin it is, and the old lines stay.
        let sk2 = SecretKey::from([43u8; 32]);
        let mut g2 = g.clone();
        g2["id"] = json!(arcade_msg::keys::key_id(sk2.public_key().as_bytes()));
        g2["public"] = json!(hex::encode(sk2.public_key().as_bytes()));
        g2["secret"] = json!(hex::encode(sk2.to_bytes()));
        g2["rotated_from"] = json!(id);
        m.on_invite(&hexes[1], &format!("{INVITE}{g2}"));
        assert_eq!(m.groups.len(), 1);
        m.on_invite(me, &format!("{INVITE}{g2}"));
        assert_eq!((m.groups.len(), m.lines(text(&g2, "id")).len(), &m.groups[&id]["current"]), (2, 3, &json!(false)));
        // An id that isn't its key's own.
        g2["id"] = json!("0011223344556677");
        g2["rotated_from"] = Value::Null;
        m.on_invite(me, &format!("{INVITE}{g2}"));
        assert_eq!(m.groups.len(), 2);
    }

    #[test]
    fn long_messages_stay_in_a_row() {
        for n in [1, 500, 900, 2_000, 8_000, 20_000, FILE_MOST] {
            let f = File { name: "f".into(), mime: "m".into(), bytes: vec![1; n] };
            let (x, y) = private(&keys(1), &keys(2).public_bytes(), &address_of(B), "t", Some(f));
            assert!(x.len() + y.len() <= ROW_MOST, "{n}: {} + {}", x.len(), y.len());
        }
    }

    #[test]
    fn names_and_pictures_from_others() {
        for (a, b) in [("../../x.txt", "x.txt"), ("C:\\a\\b.png", "b.png"), ("a:b?.txt", "a_b_.txt"), ("nul.txt", "file-nul.txt"), ("..", "file-"), ("", "file-")] {
            assert_eq!(safe_name(a), b);
        }
        assert!(picture(&json!("data:image/jpeg;base64,AAAA")).is_string());
        for bad in ["data:image/svg+xml;base64,AAAA", "https://x/y.png", "data:image/png;base64,A\" onerror=x"] {
            assert!(picture(&json!(bad)).is_null());
        }
    }
}
