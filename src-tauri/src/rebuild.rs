//! An inscription read by the browser itself from its own transactions, when no linked arcade can serve it.
//!
//! An inscription's record (which transactions it is in) is only shared between arcades whose operator has an @handle,
//! and a public arcade may have none. Transactions are open: explorer.address, explorer.tx and explorer.raw_txs are
//! enough. Each piece of a Doginal spends the piece before it, and the pieces pay the same address, so that address's
//! history names nearly all of them at once; from an arcade that only borrows the chain (no address history), the blocks
//! after the first piece do. Nothing here is taken on an arcade's word: each transaction is checked
//! against its txid, and arcade_ledger reads the inscription from them as the index does.

use arcade_chain::params::{self, ChainParams};
use arcade_chain::{Hash256, Tx};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub type Content = (String, Vec<u8>);
/// An explorer read: (command, its arguments).
pub type Ask<'a> = &'a (dyn Fn(&str, Value) -> Result<Value, String> + Sync);

/// Transactions one explorer.raw_txs names.
const RAW_MOST: usize = 64;
/// Most pieces of one inscription (5 MB of Dogecoin inscription is about 3,500), and transactions fetched for it.
const PIECES_MOST: usize = 5_000;
const FETCH_MOST: usize = 12_000;
const HISTORY_PAGE: u64 = 500;
const HISTORY_PAGES: usize = 24;
/// Blocks read without a new piece before giving up.
const BLOCKS_EMPTY: u64 = 240;
/// Questions out at once.
const AT_ONCE: usize = 6;
const TIME: Duration = Duration::from_secs(180);
/// Inscriptions kept in memory while the browser runs (they never change), in all. Never on disk: the chain has them.
const KEEP: usize = 64 << 20;

static KEPT: LazyLock<Mutex<(usize, HashMap<String, Content>)>> = LazyLock::new(Default::default);
/// One rebuild at a time: a page asking twice for a file waits and takes what the first one kept.
static ONE: Mutex<()> = Mutex::new(());

pub fn kept(id: &str) -> Option<Content> {
    KEPT.lock().unwrap().1.get(id).cloned()
}

fn id_ok(id: &str) -> bool {
    id.split_once('i').is_some_and(|(t, n)| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()) && (1..=6).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Inscription `id` of chain `chain` (a key), rebuilt, and kept in memory.
pub fn content(ask: Ask, chain: &str, id: &str) -> Result<Content, String> {
    let id = id.trim().to_lowercase();
    if !id_ok(&id) {
        return Err("not an inscription id".into());
    }
    if let Some(c) = kept(&id) {
        return Ok(c);
    }
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = kept(&id) {
        return Ok(c);
    }
    let p = params::by_key(chain).ok_or_else(|| format!("{chain} isn't a chain known here"))?;
    let c = read(ask, p, &id, 0)?;
    keep(&id, &c);
    Ok(c)
}

/// Keeps inscription `id` in memory (as the chain has it).
pub fn keep(id: &str, c: &Content) {
    let mut k = KEPT.lock().unwrap();
    if k.0 + c.1.len() > KEEP {
        *k = Default::default();
    }
    if c.1.len() <= KEEP / 4 {
        k.0 += c.1.len();
        if let Some(old) = k.1.insert(id.to_string(), c.clone()) {
            k.0 -= old.1.len();
        }
    }
}

fn read(ask: Ask, p: &'static ChainParams, id: &str, depth: u32) -> Result<Content, String> {
    let got = pieces(ask, p, id)?;
    match got.delegate {
        Some(d) if got.body.is_empty() && depth < 4 => read(ask, p, &d, depth + 1),
        _ => Ok((got.ctype, got.body)),
    }
}

/// `ask`, asked again when refused: public arcades ration how much all browsers together may ask of the mesh.
fn patient(ask: Ask, cmd: &str, req: &Value, until: Instant) -> Result<Value, String> {
    let mut n = 0;
    loop {
        match ask(cmd, req.clone()) {
            Ok(v) => return Ok(v),
            Err(e) => {
                n += 1;
                if n >= 4 || Instant::now() + Duration::from_secs(4) > until {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_secs(n + 1));
            }
        }
    }
}

/// Transactions `ids` of chain `chain`, each checked against its txid.
pub fn transactions(ask: Ask, chain: &str, ids: &[Hash256]) -> Result<Vec<Tx>, String> {
    let p = params::by_key(chain).ok_or_else(|| format!("{chain} isn't a chain known here"))?;
    let mut found = Found { txs: HashMap::new(), next: HashMap::new() };
    fetch(ask, p, ids, &mut found, Instant::now() + Duration::from_secs(60))?;
    Ok(found.txs.into_values().collect())
}

/// The texts of inscriptions `ids` (at most RAW_MOST) that are small enough for one transaction each, as token
/// operations and names are: {id: text}. The others are left out.
pub fn texts(ask: Ask, chain: &str, ids: &[String]) -> Result<HashMap<String, String>, String> {
    let p = params::by_key(chain).ok_or_else(|| format!("{chain} isn't a chain known here"))?;
    let mut out = HashMap::new();
    let mut want: Vec<(String, Hash256)> = Vec::new();
    for id in ids.iter().map(|i| i.trim().to_lowercase()).filter(|i| id_ok(i)).take(RAW_MOST) {
        match kept(&id) {
            Some((_, b)) => drop(out.insert(id, String::from_utf8_lossy(&b).into_owned())),
            None => want.extend(Hash256::from_hex(&id[..64]).ok().map(|h| (id, h))),
        }
    }
    let mut hs: Vec<Hash256> = Vec::new();
    for (_, h) in &want {
        if !hs.contains(h) {
            hs.push(*h);
        }
    }
    let mut found = Found { txs: HashMap::new(), next: HashMap::new() };
    if !hs.is_empty() {
        fetch(ask, p, &hs, &mut found, Instant::now() + Duration::from_secs(60))?;
    }
    for (id, h) in want {
        if let Try::Done(f) = attempt(p, &id, &[h], &found.txs) {
            if f.body.len() <= 1000 {
                out.insert(id, String::from_utf8_lossy(&f.body).into_owned());
            }
        }
    }
    Ok(out)
}

struct Found {
    txs: HashMap<Hash256, Tx>,
    /// Who spends a transaction's first output with its own first input: the next piece.
    next: HashMap<Hash256, Hash256>,
}

impl Found {
    fn add(&mut self, t: Tx) {
        if let Some(i) = t.inputs.first().filter(|i| i.prevout.vout == 0) {
            self.next.insert(i.prevout.txid, t.txid);
        }
        self.txs.insert(t.txid, t);
    }
}

/// `f` of each, AT_ONCE at a time, in order.
pub(crate) fn at_once<T: Sync, R: Send>(all: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let mut out = Vec::new();
    // (Each question is for the page this thread answers.)
    let lane = crate::mesh::lane();
    for part in all.chunks(AT_ONCE) {
        std::thread::scope(|s| {
            let hs: Vec<_> = part.iter().map(|x| s.spawn(|| { crate::mesh::set_lane(lane.clone()); f(x) })).collect();
            out.extend(hs.into_iter().map(|h| h.join().expect("a question's thread")));
        });
    }
    out
}

fn fetch(ask: Ask, p: &'static ChainParams, want: &[Hash256], found: &mut Found, until: Instant) -> Result<(), String> {
    let parts: Vec<&[Hash256]> = want.chunks(RAW_MOST).collect();
    for txs in at_once(&parts, |part| fetch_part(ask, p, part, until)) {
        txs?.into_iter().for_each(|t| found.add(t));
    }
    Ok(())
}

/// Transactions `rest` (at most RAW_MOST), each checked against its txid.
fn fetch_part(ask: Ask, p: &'static ChainParams, mut rest: &[Hash256], until: Instant) -> Result<Vec<Tx>, String> {
    let mut out = Vec::new();
    while !rest.is_empty() {
        let ids: Vec<String> = rest.iter().map(|h| h.to_hex()).collect();
        let v = patient(ask, "explorer.raw_txs", &json!({"chain": p.key, "txids": ids}), until)?;
        let txs = v["txs"].as_array().filter(|a| !a.is_empty() && a.len() <= rest.len()).ok_or("an arcade answered without the transactions")?;
        for (h, t) in rest.iter().zip(txs) {
            let raw = hex::decode(t["hex"].as_str().unwrap_or("")).map_err(|_| "a transaction came damaged")?;
            out.push(Tx::parse_with(&raw, &p.format).ok().filter(|t| t.txid == *h).ok_or("an arcade sent another transaction than the one asked for")?);
        }
        rest = &rest[txs.len()..];
    }
    Ok(out)
}

enum Try {
    Done(arcade_ledger::ord::FromTxs),
    /// More pieces are to come.
    Short,
    Bad(String),
}

/// The inscription in `line` (its pieces so far, in order), which may run past its end: the last piece's coin is
/// spent on like any other.
fn attempt(p: &'static ChainParams, id: &str, line: &[Hash256], txs: &HashMap<Hash256, Tx>) -> Try {
    let (mut lo, mut hi) = (1, line.len());
    while lo <= hi {
        let n = if hi == line.len() && lo == 1 { hi } else { (lo + hi) / 2 };
        match arcade_ledger::ord::read_from_txs(p, id, &line[..n], &|h| txs.get(h).cloned()) {
            Ok(f) => return Try::Done(f),
            Err(e) if e.contains("not all there") => {
                if n == line.len() {
                    return Try::Short;
                }
                lo = n + 1;
            }
            Err(e) if e.contains("more pieces than") => hi = n - 1,
            Err(e) => return Try::Bad(e),
        }
    }
    Try::Bad("its pieces don't add up".into())
}

fn pieces(ask: Ask, p: &'static ChainParams, id: &str) -> Result<arcade_ledger::ord::FromTxs, String> {
    let first = id.get(..64).and_then(|t| Hash256::from_hex(t).ok()).ok_or("not an inscription id")?;
    let until = Instant::now() + TIME;
    let mut found = Found { txs: HashMap::new(), next: HashMap::new() };
    // (Once: this is also how a chain the inscription isn't on says so.)
    let v = ask("explorer.raw_txs", json!({"chain": p.key, "txids": [first.to_hex()]}))?;
    let raw = hex::decode(v["txs"][0]["hex"].as_str().unwrap_or("")).map_err(|_| "a transaction came damaged")?;
    found.add(Tx::parse_with(&raw, &p.format).ok().filter(|t| t.txid == first).ok_or("an arcade sent another transaction than the one asked for")?);

    let mut line = vec![first];
    let mut asked: HashSet<Hash256> = HashSet::from([first]);
    let mut addresses: HashSet<String> = HashSet::new();
    let mut waiting: VecDeque<Hash256> = VecDeque::new();
    let mut born = 0;
    // Reading block by block: the next block, and (pieces known, the block they were known at).
    let mut block: Option<u64> = None;
    let mut grown = (0, 0);
    loop {
        while let Some(n) = line.last().and_then(|l| found.next.get(l)).copied() {
            line.push(n);
            if line.len() > PIECES_MOST {
                return Err("it has too many pieces".into());
            }
        }
        match attempt(p, id, &line, &found.txs) {
            Try::Done(f) => return Ok(f),
            Try::Bad(e) => return Err(e),
            Try::Short => {}
        }
        if Instant::now() > until {
            return Err("its pieces took too long to come".into());
        }
        if asked.len() > FETCH_MOST {
            return Err("its pieces couldn't be told from the rest of their address's transactions".into());
        }
        if let (true, None) = (waiting.is_empty(), block) {
            // The last piece known: who spends it, and the address it pays (the next pieces pay it too).
            let last = *line.last().unwrap();
            let t = patient(ask, "explorer.tx", &json!({"chain": p.key, "txid": last.to_hex()}), until)?;
            let at = t["height"].as_u64().filter(|h| *h > 0).ok_or("it isn't in a block yet")?;
            if line.len() == 1 {
                born = at;
            }
            let o = &t["outputs"][0];
            if let Some(n) = o["spent_by"]["txid"].as_str().and_then(|h| Hash256::from_hex(h).ok()).filter(|n| asked.insert(*n)) {
                waiting.push_back(n);
            }
            if let Some(a) = o["address"].as_str().filter(|a| addresses.insert(a.to_string())) {
                waiting.extend(history(ask, p, a, born, until)?.into_iter().filter(|h| asked.insert(*h)));
            }
            // An arcade that only borrows the chain knows neither: the blocks from here on, one after another.
            if waiting.is_empty() {
                block = Some(at);
            }
        }
        if let (true, Some(h)) = (waiting.is_empty(), block.as_mut()) {
            if line.len() > grown.0 {
                grown = (line.len(), *h);
            }
            if *h > grown.1 + BLOCKS_EMPTY {
                return Err("its later pieces can't be found".into());
            }
            let heights: Vec<u64> = (*h..*h + 2 * AT_ONCE as u64).collect();
            let blocks = at_once(&heights, |h| ask("explorer.block", json!({"chain": p.key, "id": h.to_string()})));
            for (i, b) in blocks.into_iter().enumerate() {
                // (One refused: asked again, patiently; past the tip there is none.)
                let Ok(b) = b.or_else(|_| patient(ask, "explorer.block", &json!({"chain": p.key, "id": heights[i].to_string()}), until)) else { break };
                *h = heights[i] + 1;
                // (A piece has a coin or two to spend, never a pile of them.)
                let txs = b["txs"].as_array().into_iter().flatten().filter(|t| t["coinbase"] != true && t["inputs"].as_u64().unwrap_or(0) <= 4);
                waiting.extend(txs.filter_map(|t| Hash256::from_hex(t["txid"].as_str()?).ok()).filter(|t| asked.insert(*t)));
            }
            if waiting.is_empty() {
                return Err("its later pieces can't be found".into());
            }
        }
        let part: Vec<Hash256> = (0..AT_ONCE * RAW_MOST).map_while(|_| waiting.pop_front()).collect();
        fetch(ask, p, &part, &mut found, until)?;
    }
}

/// Address `a`'s transactions from block `born` on, oldest first.
fn history(ask: Ask, p: &'static ChainParams, a: &str, born: u64, until: Instant) -> Result<Vec<Hash256>, String> {
    let mut rows: Vec<(u64, Hash256)> = Vec::new();
    let mut at = 0;
    for _ in 0..HISTORY_PAGES {
        let v = patient(ask, "explorer.address", &json!({"chain": p.key, "address": a, "history_offset": at, "history_limit": HISTORY_PAGE, "ins_limit": 1}), until)?;
        let page = v["history"].as_array().cloned().unwrap_or_default();
        let mut older = false;
        for r in &page {
            // (No height: not in a block yet, after all others.)
            let h = r["height"].as_u64().filter(|h| *h > 0).unwrap_or(u64::MAX);
            older |= h < born;
            if let (true, Some(t)) = (h >= born, r["txid"].as_str().and_then(|t| Hash256::from_hex(t).ok())) {
                rows.push((h, t));
            }
        }
        match v["history_next"].as_u64() {
            Some(n) if !older && n > at => at = n,
            _ => break,
        }
    }
    rows.sort_by_key(|r| r.0);
    Ok(rows.into_iter().map(|r| r.1).collect())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn a_wrong_id_or_chain_is_refused() {
        let no = |_: &str, _: Value| -> Result<Value, String> { Err("no".into()) };
        assert!(content(&no, "nochain", "ab").is_err());
        assert!(content(&no, "doge", "ab").is_err());
        assert_eq!(content(&no, "doge", &format!("{}i0", "ab".repeat(32))).unwrap_err(), "no");
    }

    #[test]
    fn another_transaction_than_asked_is_refused() {
        // Dogecoin's first coinbase, answered for another txid.
        let raw = "01000000010000000000000000000000000000000000000000000000000000000000000000ffffffff1004ffff001d0104084e696e746f6e646fffffffff010058850c020000004341040184710fa689ad5023690c80f3a49c8f13f8d45b8c857fbcbc8bc4a8e4d3eb4b10f4d4604fa08dce601aaf0f470216fe1b51850b4acf21b179c45070ac7b03a9ac00000000";
        let lie = move |_: &str, _: Value| -> Result<Value, String> { Ok(json!({"txs": [{"hex": raw}]})) };
        assert!(content(&lie, "doge", &format!("{}i0", "cd".repeat(32))).unwrap_err().contains("another transaction"));
    }

    #[test]
    fn kept_in_memory() {
        let id = format!("{}i0", "ef".repeat(32));
        keep(&id, &("text/html".into(), b"a".to_vec()));
        keep(&id, &("text/html".into(), b"ab".to_vec()));
        let no = |_: &str, _: Value| -> Result<Value, String> { Err("no".into()) };
        assert_eq!(content(&no, "doge", &id).unwrap().1, b"ab");
        assert!(!id_ok("../x") && !id_ok(&format!("{}i0/..", "ef".repeat(32))) && id_ok(&id));
    }
}
