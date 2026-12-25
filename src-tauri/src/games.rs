//! Reads for games on chain (any game; HDPlay games in docs/HDPLAY.md): nothing here signs, sends or
//! spends, and no sheet is shown.
//! - `getMaps`: the Dogemaps a connected wallet holds, a page at a time (as Arcade's maps index counts them: a valid
//!   claim, the first for its number, held by this address now).
//! - `findSaves`: maps that have a game's save on chain, one item per map, its current build.
//! - `read`: three plain explorer reads (map, block, inscription) for any page.
//! Read in the background, one question to the mesh at a time, and kept in memory only (never on disk).
use crate::mesh::Mesh;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// A Dogemap claim, "6505258.dogemap": its block number.
pub fn map_number(s: &str) -> Option<u64> {
    let n = s.strip_suffix(".dogemap")?;
    let ok = !n.is_empty() && n.len() <= 10 && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit());
    ok.then(|| n.parse().ok()).flatten()
}

fn num(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

/// Pages of a list: `page` (0-based) and `per` (1 to 100, 20 when not given).
fn paged<T: Clone>(all: &[T], p: &Value) -> (u64, u64, Vec<T>) {
    let per = num(&p["per"]).unwrap_or(20).clamp(1, 100);
    let page = num(&p["page"]).unwrap_or(0);
    let items = all.iter().skip((page.saturating_mul(per)) as usize).take(per as usize).cloned().collect();
    (page, per, items)
}

/// Small answers that change slowly (owners), kept a minute.
static SHORT: LazyLock<Mutex<HashMap<String, (Instant, Value)>>> = LazyLock::new(Default::default);
fn short(mesh: &Mesh, chain: &str, cmd: &str, req: Value) -> Result<Value, String> {
    let k = format!("{chain}|{cmd}|{req}");
    if let Some((at, v)) = SHORT.lock().unwrap().get(&k) {
        if at.elapsed() < Duration::from_secs(60) {
            return Ok(v.clone());
        }
    }
    let v = mesh.x(chain, cmd, req)?;
    let mut m = SHORT.lock().unwrap();
    if m.len() > 4000 {
        m.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(60));
    }
    m.insert(k, (Instant::now(), v.clone()));
    Ok(v)
}

// ---------------------------------------------------------------- getMaps

#[derive(Clone)]
struct MapItem {
    claim: String,
    n: u64,
    id: String,
    number: Value,
}
#[derive(Default)]
struct Scan {
    running: bool,
    done_once: bool,
    at: Option<Instant>,
    items: Vec<MapItem>,
    error: String,
}
static SCANS: LazyLock<Mutex<HashMap<String, Scan>>> = LazyLock::new(Default::default);
/// What an inscription's small text says, once read (inscriptions never change): its claim, or none.
static CLAIM_OF: LazyLock<Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Default::default);
/// Whether an inscription is the first (counted) claim of its number (that never changes either).
static FIRST: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Default::default);

/// `getMaps {page, per, search}` for the wallet's `address` on `chain`. `search`: digits; claims whose number starts with them.
pub fn get_maps(mesh: &Arc<Mesh>, chain: &str, address: &str, p: &Value) -> Result<Value, String> {
    let key = format!("{chain}|{address}");
    let start = {
        let mut all = SCANS.lock().unwrap();
        let s = all.entry(key.clone()).or_default();
        // A new look a minute after the last (ownership changes; the maps themselves don't).
        let due = !s.running && s.at.is_none_or(|t| t.elapsed() > Duration::from_secs(60));
        if due {
            s.running = true;
        }
        due
    };
    if start {
        let (mesh, chain, address, key) = (mesh.clone(), chain.to_string(), address.to_string(), key.clone());
        std::thread::spawn(move || {
            let r = scan_maps(&mesh, &chain, &address, &key);
            let mut all = SCANS.lock().unwrap();
            let s = all.entry(key).or_default();
            s.running = false;
            s.at = Some(Instant::now());
            match r {
                Ok(items) => {
                    s.items = items;
                    s.done_once = true;
                    s.error.clear();
                }
                Err(e) => s.error = e,
            }
        });
    }
    let all = SCANS.lock().unwrap();
    let s = all.get(&key).ok_or("not read yet")?;
    if !s.done_once && !s.error.is_empty() && !s.running {
        return Err(format!("this wallet's maps can't be read right now: {}", s.error));
    }
    let search: String = p["search"].as_str().unwrap_or("").chars().filter(|c| c.is_ascii_digit()).take(10).collect();
    let mut list: Vec<MapItem> = s.items.iter().filter(|m| search.is_empty() || m.n.to_string().starts_with(&search)).cloned().collect();
    list.sort_by_key(|m| m.n);
    list.dedup_by(|a, b| a.n == b.n);
    let (page, per, items) = paged(&list, p);
    Ok(json!({
        "address": address, "total": list.len(), "page": page, "per": per, "complete": s.done_once,
        "items": items.iter().map(|m| json!({"claim": m.claim, "n": m.n, "id": m.id, "number": m.number})).collect::<Vec<_>>(),
    }))
}

/// The address's Dogemaps from an arcade that keeps them by inscription (Arcade V1's `explorer.maps_held`): None when
/// the arcade answering hasn't that read, or its table is still filling (then they are read the long way).
fn maps_held(mesh: &Mesh, chain: &str, address: &str) -> Option<Vec<MapItem>> {
    let mut out = Vec::new();
    let mut off = 0u64;
    loop {
        let v = mesh.x(chain, "explorer.maps_held", json!({"address": address, "namespace": "dogemap", "offset": off, "n": 500})).ok()?;
        if v["complete"] != json!(true) {
            return None;
        }
        let items = v["items"].as_array().cloned().unwrap_or_default();
        for i in &items {
            let claim = i["claim"].as_str().unwrap_or("").to_string();
            let (Some(n), Some(id)) = (map_number(&claim), i["id"].as_str()) else { continue };
            out.push(MapItem { claim, n, id: id.to_string(), number: i["number"].clone() });
        }
        off += items.len() as u64;
        if items.is_empty() || off >= num(&v["total"]).unwrap_or(0) {
            return Some(out);
        }
    }
}

/// Every Dogemap the address holds now; on the first look, what is found so far shows as it goes.
fn scan_maps(mesh: &Mesh, chain: &str, address: &str, key: &str) -> Result<Vec<MapItem>, String> {
    if let Some(found) = maps_held(mesh, chain, address) {
        return Ok(found);
    }
    // 1. What it holds (no `order`: arcade versions disagree on its words): small texts only (a claim is "<n>.dogemap", under 32 bytes).
    let mut cands: Vec<(String, Value)> = Vec::new();
    let mut off = 0u64;
    loop {
        let v = mesh.x(chain, "explorer.held", json!({"address": address, "offset": off, "limit": 500}))?;
        let items = v["items"].as_array().cloned().unwrap_or_default();
        for i in &items {
            let ct = i["ct"].as_str().unwrap_or("text/plain");
            let small = num(&i["size"]).is_none_or(|s| s < 32);
            if ct.starts_with("text/plain") && small {
                if let Some(id) = i["id"].as_str() {
                    cands.push((id.to_string(), i["n"].clone()));
                }
            }
        }
        off += items.len() as u64;
        if items.is_empty() || off >= num(&v["total"]).unwrap_or(0) {
            break;
        }
    }
    // 2. Their texts, 64 at a time (each read once while the browser runs), then 3. each claim checked as the first.
    let mut found = Vec::new();
    let ask = |cmd: &str, req: Value| mesh.x(chain, cmd, req);
    let unread: Vec<String> = { let m = CLAIM_OF.lock().unwrap(); cands.iter().filter(|(id, _)| !m.contains_key(id)).map(|(id, _)| id.clone()).collect() };
    let mut batches = unread.chunks(64).peekable();
    let mut done_ids = 0usize;
    loop {
        if let Some(b) = batches.next() {
            let t = crate::rebuild::texts(&ask, chain, b).unwrap_or_default();
            let mut m = CLAIM_OF.lock().unwrap();
            for id in b {
                let claim = t.get(id).map(|s| s.trim().to_string()).filter(|s| map_number(s).is_some());
                // (Not read this time: asked again on the next look.)
                if t.contains_key(id) {
                    m.insert(id.clone(), claim);
                }
            }
            done_ids += b.len();
        }
        // The claims known so far, checked and shown (so a big wallet fills in as it is read).
        found.clear();
        for (id, number) in &cands {
            let claim = match CLAIM_OF.lock().unwrap().get(id) {
                Some(Some(c)) => c.clone(),
                _ => continue,
            };
            let first = FIRST.lock().unwrap().get(id).copied();
            let first = match first {
                Some(f) => f,
                None => match mesh.x(chain, "explorer.map", json!({"claim": claim})) {
                    Ok(v) => {
                        let f = v["id"].as_str() == Some(id.as_str());
                        FIRST.lock().unwrap().insert(id.clone(), f);
                        f
                    }
                    // ("is not claimed": not counted; anything else: asked again next time.)
                    Err(e) => {
                        if e.contains("not claimed") {
                            FIRST.lock().unwrap().insert(id.clone(), false);
                        }
                        false
                    }
                },
            };
            if first {
                found.push(MapItem { n: map_number(&claim).unwrap_or(0), claim, id: id.clone(), number: number.clone() });
            }
        }
        if let Some(s) = SCANS.lock().unwrap().get_mut(key) {
            if !s.done_once {
                s.items = found.clone();
            }
        }
        if batches.peek().is_none() {
            break;
        }
        let _ = done_ids;
    }
    Ok(found)
}

// ---------------------------------------------------------------- findSaves

#[derive(Clone)]
struct Save {
    id: String,
    map: String,
    n: u64,
    rev: u64,
    height: Option<u64>,
    number: u64,
}
#[derive(Default)]
struct Saves {
    running: bool,
    /// The whole way down to `since` has been read once.
    floor: bool,
    since: u64,
    /// The newest inscription number read; later looks stop there.
    top: u64,
    at: Option<Instant>,
    list: Vec<Save>,
    error: String,
}
static SAVES: LazyLock<Mutex<HashMap<String, Saves>>> = LazyLock::new(Default::default);
/// The most a save may be, as the browser inscribes them (provider.rs SAVE_MOST).
const SAVE_BYTES: u64 = 102_400;

/// A save inscription's body, when it is a save of game `p`: (map, rev).
pub fn save_of(body: &str, p: &str) -> Option<(String, u64)> {
    let v: Value = serde_json::from_str(body).ok()?;
    if v["p"] != p || v["op"] != "save" {
        return None;
    }
    let map = v["map"].as_str()?;
    map_number(map)?;
    Some((map.to_string(), num(&v["rev"]).unwrap_or(0)))
}

/// `findSaves {p, since, map?, page, per, random?}` on `chain`, for any page.
pub fn find_saves(mesh: &Arc<Mesh>, chain: &str, p: &Value) -> Result<Value, String> {
    let game: String = p["p"].as_str().unwrap_or("").to_string();
    if game.is_empty() || game.len() > 32 || !game.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_') {
        return Err("p: the game's save protocol, such as \"hdplay\" (a-z, 0-9, - and _, at most 32)".into());
    }
    // An HDPlay game's saves (docs/HDPLAY.md) come from the arcades' HDPlay index, which keeps the game's own rules
    // (its saves' block and size, from its deploy): `tag` names the game.
    if game == "hdplay" {
        let tag = crate::hdplay::tag_of(p)?;
        return saves_from_index(mesh, chain, &tag, p).ok_or_else(|| "the arcades can't read this game's saves yet (they need a newer Arcade, or are still filling them in): try again later".to_string());
    }
    let since = num(&p["since"]).ok_or("since: the block the game was inscribed in (saves can't be older)")?;
    // Saves inscribed as JSON (SAVE_TYPES), newest first.
    let (mut list, mut floor, mut err, mut running) = (Vec::new(), true, String::new(), false);
    for ty in SAVE_TYPES {
        let key = format!("{chain}|{game}|{ty}");
        let start = {
            let mut all = SAVES.lock().unwrap();
            let s = all.entry(key.clone()).or_default();
            // (Asked from an earlier block than before: read the whole way down again.)
            if since < s.since || s.since == 0 {
                s.since = since;
                s.floor = false;
                s.top = 0;
            }
            let due = !s.running && s.at.is_none_or(|t| t.elapsed() > Duration::from_secs(30));
            if due {
                s.running = true;
            }
            due
        };
        if start {
            let (m, chain2, key2, game2) = (mesh.clone(), chain.to_string(), key.clone(), game.clone());
            std::thread::spawn(move || {
                let r = scan_saves(&m, &chain2, &key2, &game2, ty);
                let mut all = SAVES.lock().unwrap();
                let s = all.entry(key2).or_default();
                s.running = false;
                s.at = Some(Instant::now());
                if let Err(e) = r {
                    s.error = e;
                } else {
                    s.error.clear();
                }
            });
        }
        let all = SAVES.lock().unwrap();
        let s = all.get(&key).ok_or("not read yet")?;
        list.extend(s.list.iter().cloned());
        floor &= s.floor;
        running |= s.running;
        if err.is_empty() {
            err = s.error.clone();
        }
    }
    if !floor && list.is_empty() && !err.is_empty() && !running {
        return Err(format!("saves can't be read right now: {err}"));
    }
    let want_map = p["map"].as_str().map(str::trim).filter(|m| !m.is_empty());
    if let Some(m) = want_map {
        map_number(m).ok_or("map: a claim such as 6505258.dogemap")?;
    }
    // Each map: its saves made by whoever holds the map's claim now (the address each was inscribed to) and held by
    // them still; the highest rev, then the newest. A map sold starts afresh: its last holder's saves don't count.
    let mut by_map: HashMap<String, Vec<&Save>> = HashMap::new();
    for s in list.iter().filter(|s| want_map.is_none_or(|m| s.map == m)) {
        by_map.entry(s.map.clone()).or_default().push(s);
    }
    let mut items: Vec<(u64, Value)> = Vec::new();
    for (map, mut saves) in by_map {
        let Ok(mv) = short(mesh, chain, "explorer.map", json!({"claim": map})) else { continue };
        let Some(owner) = mv["owner"].as_str().map(String::from) else { continue };
        saves.sort_by(|a, b| b.rev.cmp(&a.rev).then(b.number.cmp(&a.number)));
        for s in saves {
            let held = short(mesh, chain, "explorer.inscription", json!({"id": s.id})).ok().and_then(|v| v["owner"].as_str().map(String::from));
            if held.as_deref() == Some(owner.as_str()) && maker_of(mesh, chain, &s.id).as_deref() == Some(owner.as_str()) {
                items.push((s.number, json!({"map": map, "n": s.n, "owner": owner, "owner_tag": mv["owner_tag"], "maker": owner, "save_id": s.id, "rev": s.rev, "height": s.height})));
                break;
            }
        }
    }
    items.sort_by(|a, b| b.0.cmp(&a.0));
    let items: Vec<Value> = items.into_iter().map(|(_, v)| v).collect();
    let total = items.len();
    let chosen = if p["random"] == json!(true) {
        let at = if total == 0 { 0 } else { (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize).unwrap_or(0)) % total };
        items.get(at).cloned().into_iter().collect()
    } else {
        paged(&items, p).2
    };
    // Each shown save's block time (blocks never change: kept).
    let chosen: Vec<Value> = chosen.into_iter().map(|mut v| {
        v["time"] = num(&v["height"]).and_then(|h| block_time(mesh, chain, h)).map_or(Value::Null, |t| json!(t));
        v
    }).collect();
    Ok(json!({"total": total, "complete": floor, "items": chosen}))
}

/// `findSaves` for HDPlay game `tag` from the arcades' HDPlay index (None: no arcade answers it, or it is still filling
/// in what came before it).
fn saves_from_index(mesh: &Mesh, chain: &str, tag: &str, p: &Value) -> Option<Value> {
    let random = p["random"] == json!(true);
    let per = num(&p["per"]).unwrap_or(20).clamp(1, 100);
    let page = num(&p["page"]).unwrap_or(0);
    let mut q = if random { json!({"offset": 0, "n": 500}) } else { json!({"offset": page.saturating_mul(per), "n": per}) };
    q["tag"] = json!(tag);
    if let Some(m) = p["map"].as_str().map(str::trim).filter(|m| !m.is_empty()) {
        map_number(m)?;
        q["map"] = json!(m);
    }
    // Games that save on players' slots or on their own items narrow it by these.
    for k in ["address", "item"] {
        if let Some(v) = p[k].as_str().map(str::trim).filter(|v| !v.is_empty()) {
            q[k] = json!(v);
        }
    }
    if let Some(slot) = num(&p["slot"]) {
        q["slot"] = json!(slot);
    }
    let v = mesh.x(chain, "explorer.hdplay_saves", q).ok()?;
    if v["complete"] != json!(true) {
        return None;
    }
    let mut items: Vec<Value> = v["items"].as_array()?.clone();
    if random && !items.is_empty() {
        let at = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize).unwrap_or(0)) % items.len();
        items = vec![items[at].clone()];
    }
    let items: Vec<Value> = items
        .into_iter()
        .map(|i| {
            let tag = i["map"].as_str().and_then(|m| short(mesh, chain, "explorer.map", json!({"claim": m})).ok()).map(|m| m["owner_tag"].clone()).unwrap_or(Value::Null);
            let time = num(&i["height"]).and_then(|h| block_time(mesh, chain, h)).map_or(Value::Null, |t| json!(t));
            let owner = if i["owner"].is_null() { i["address"].clone() } else { i["owner"].clone() };
            let maker = if i["madeBy"].is_null() { owner.clone() } else { i["madeBy"].clone() };
            json!({"map": i["map"], "n": i["n"], "slot": i["slot"], "item": i["item"], "owner": owner, "owner_tag": tag, "maker": maker,
                   "carried": i["carried"].as_bool().unwrap_or(false), "save_id": i["save_id"], "rev": i["rev"], "height": i["height"], "time": time})
        })
        .collect();
    Some(json!({"total": v["total"], "complete": true, "items": items, "index": true, "tag": tag, "on": v["on"]}))
}

/// The types a save is looked for in: JSON only (a save as plain text is never one).
const SAVE_TYPES: [&str; 1] = ["application/json"];
static MAKERS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// The address an inscription was made to: where it first landed, the first coin of the last of its transactions (as
/// Arcade V1's ord index places a new one). Never changes: kept.
fn maker_of(mesh: &Mesh, chain: &str, id: &str) -> Option<String> {
    let key = format!("{chain}|{id}");
    if let Some(a) = MAKERS.lock().unwrap().get(&key) {
        return Some(a.clone());
    }
    let i = mesh.x(chain, "explorer.inscription", json!({"id": id})).ok()?;
    let last = i["txs"].as_array()?.last()?.as_str()?.to_string();
    let t = mesh.x(chain, "explorer.tx", json!({"txid": last})).ok()?;
    let a = t["outputs"].as_array()?.iter().find(|o| num(&o["value"]).is_some_and(|v| v > 0))?["address"].as_str()?.to_string();
    let mut m = MAKERS.lock().unwrap();
    if m.len() > 20_000 {
        m.clear();
    }
    m.insert(key, a.clone());
    Some(a)
}

/// Reads the game's saves of type `ty`, newest first: down to `since` the first time, then down to what was read before.
fn scan_saves(mesh: &Mesh, chain: &str, key: &str, game: &str, ty: &str) -> Result<(), String> {
    let (since, top, floor) = {
        let all = SAVES.lock().unwrap();
        let s = all.get(key).ok_or("gone")?;
        (s.since, s.top, s.floor)
    };
    let mut before: Option<u64> = None;
    let mut newest = top;
    let mut pages = 0;
    'outer: loop {
        pages += 1;
        if pages > 2000 {
            break;
        }
        let mut q = json!({"type": ty, "n": 100});
        if let Some(b) = before {
            q["before"] = json!(b);
        }
        let v = mesh.x(chain, "explorer.inscriptions", q)?;
        let items = v["items"].as_array().cloned().unwrap_or_default();
        let mut got = Vec::new();
        for i in &items {
            let number = num(&i["n"]).unwrap_or(0);
            newest = newest.max(number);
            let h = num(&i["h"]);
            // Read before (a later look), or older than the game: done.
            if (floor && number <= top) || h.is_some_and(|h| h < since) {
                save_found(key, got, number, true);
                break 'outer;
            }
            if num(&i["size"]).is_some_and(|s| s > SAVE_BYTES) {
                continue;
            }
            let text = i["content"]["text"].as_str().map(String::from);
            let Some(text) = text else { continue };
            if let (Some((map, rev)), Some(id)) = (save_of(&text, game), i["id"].as_str()) {
                got.push(Save { id: id.to_string(), n: map_number(&map).unwrap_or(0), map, rev, height: h, number });
            }
        }
        let next = num(&v["next_before"]).or_else(|| items.iter().filter_map(|i| num(&i["n"])).min());
        save_found(key, got, newest, false);
        match next {
            Some(n) if n > 0 && before != Some(n) => before = Some(n),
            _ => {
                save_found(key, Vec::new(), newest, true);
                break;
            }
        }
    }
    Ok(())
}

fn save_found(key: &str, got: Vec<Save>, newest: u64, end: bool) {
    let mut all = SAVES.lock().unwrap();
    if let Some(s) = all.get_mut(key) {
        for g in got {
            if !s.list.iter().any(|x| x.id == g.id) {
                s.list.push(g);
            }
        }
        if end {
            s.floor = true;
            s.top = s.top.max(newest);
        }
    }
}

// ---------------------------------------------------------------- read

/// Blocks read for pages (they never change), by "chain|request".
static BLOCKS: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(Default::default);

fn block_time(mesh: &Mesh, chain: &str, h: u64) -> Option<u64> {
    let v = read(mesh, chain, "explorer.block", &json!({"id": h.to_string()})).ok()?;
    num(&v["time"]).or_else(|| num(&v["timestamp"]))
}

/// `read(cmd, args)`: explorer.map {claim}, explorer.block {id, offset?, n?}, explorer.inscription {id}; nothing else.
pub fn read(mesh: &Mesh, chain: &str, cmd: &str, args: &Value) -> Result<Value, String> {
    let keep: &[&str] = match cmd {
        "explorer.map" => &["claim"],
        "explorer.block" => &["id", "offset", "n"],
        "explorer.inscription" => &["id"],
        _ => return Err("read: explorer.map, explorer.block or explorer.inscription only".into()),
    };
    let mut req = json!({});
    for k in keep {
        let v = &args[*k];
        if v.is_string() && v.as_str().is_some_and(|s| s.len() <= 100) || v.is_u64() {
            req[*k] = v.clone();
        }
    }
    if !req.as_object().is_some_and(|o| o.contains_key(keep[0])) {
        return Err(format!("{cmd} needs {}", keep[0]));
    }
    if cmd != "explorer.block" {
        return mesh.x(chain, cmd, req);
    }
    let k = format!("{chain}|{req}");
    if let Some(v) = BLOCKS.lock().unwrap().get(&k) {
        return Ok(v.clone());
    }
    let v = mesh.x(chain, cmd, req)?;
    let mut b = BLOCKS.lock().unwrap();
    if b.len() >= 200 {
        b.clear();
    }
    b.insert(k, v.clone());
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn claims_and_saves_are_read_as_the_game_writes_them() {
        assert_eq!(map_number("6505258.dogemap"), Some(6505258));
        for bad in ["06505258.dogemap", ".dogemap", "12345678901.dogemap", "12a.dogemap", "1.pepemap", " 1.dogemap"] {
            assert_eq!(map_number(bad), None, "{bad}");
        }
        assert_eq!(save_of(r#"{"p":"dogecraft","op":"save","v":1,"map":"6505258.dogemap","rev":3,"d":""}"#, "dogecraft"), Some(("6505258.dogemap".into(), 3)));
        assert_eq!(save_of(r#"{"p":"dogecraft","op":"save","map":"6505258.dogemap"}"#, "dogecraft"), Some(("6505258.dogemap".into(), 0)));
        assert_eq!(save_of(r#"{"p":"dogecraft","op":"mint","map":"6505258.dogemap"}"#, "dogecraft"), None);
        assert_eq!(save_of(r#"{"p":"other","op":"save","map":"6505258.dogemap"}"#, "dogecraft"), None);
        assert_eq!(save_of(r#"{"p":"dogecraft","op":"save","map":"x.dogemap"}"#, "dogecraft"), None);
        assert_eq!(save_of("not json", "dogecraft"), None);
        let list: Vec<u32> = (0..45).collect();
        assert_eq!(paged(&list, &json!({"page": 2, "per": 20})).2, vec![40, 41, 42, 43, 44]);
        assert_eq!(paged(&list, &json!({})).2.len(), 20);
    }
}
