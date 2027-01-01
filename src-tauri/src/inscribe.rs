//! Inscribing from the browser's own wallet (Arcade's Inscribe tab, crates/arcaded/src/doginals.rs).
//!
//! The whole inscription is built and signed here at once by Arcade's own signer (arcade_wallet::ordwrite, ordtap): a
//! commit from this wallet's coins, then the pieces, each spending the one before. Arcades only pass on what is signed:
//! they can't change the file, where it goes or what it costs. Every signed transaction is on disk before the first is
//! sent, and nothing is ever signed twice; a thread sends them in order, as many as may wait for a block at once, and
//! offers them again (to other arcades too) when none gets into a block for a while.

use crate::mesh::Mesh;
use crate::vault;
use crate::wallet::{self, WChain, Wallet};
use arcade_chain::params::ChainParams;
use arcade_chain::{Hash256, OutPoint, Tx};
use arcade_ledger::ord::{self, Dialect};
use arcade_wallet::tx::Utxo;
use arcade_wallet::{ordtap, ordwrite};
use secp256k1::SecretKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The most transactions of one job waiting for a block (a coin's nodes take 25 in a row).
const ROW: usize = 24;
/// The most one file inscribes at: 5,000,000 bytes on Dogecoin and its testnet, 400,000 elsewhere (doginals.rs); on a
/// Taproot chain what one question to an arcade carries (lightsvc.rs MAX_ASK_BLOB, 256 kB a transaction).
const DOGE_MOST: usize = 5_000_000;
const MOST: usize = 400_000;
const TAP_MOST: usize = 250_000;
const ASK_BLOB: usize = 256 << 10;
const ASK_HEX: usize = 48 * 1024;
/// A job: at most this many files or texts, and transactions. (10,000 small files are about 20,000 transactions: a
/// commit and a reveal each. They go out 24 at a time, as blocks take the earlier ones.)
const ITEMS: usize = 10_000;
const TXS: usize = 40_000;
/// The inscription's own coin on the Doginals chains (swaps.rs POSTAGE).
pub(crate) const POSTAGE: u64 = 100_000;
/// With one arcade's word only, coins this small (what inscriptions and tokens sit on: ordsafe.rs) are never spent.
pub(crate) const SMALL: u64 = 1_000_000;
/// No piece in a block for this long: they are offered again.
const STALL: u64 = 600;
const LOOK: u64 = 45;
/// Seconds before a piece the arcade refused for want of its parent is sent again.
const ORPHAN_AGAIN: u64 = 10;
/// Looked at again this long after the last piece was in a block, before the signed pieces are let go.
const SETTLE: u64 = 1800;

pub fn taproot(p: &ChainParams) -> bool {
    ord::dialect(p) == Dialect::Ord && p.format.segwit
}

/// The chains inscribed on from here: those whose inscriptions Arcade reads and writes.
pub fn writable(c: &WChain) -> Option<&'static ChainParams> {
    c.p.filter(|p| ord::ord_start(p).is_some() && (ord::dialect(p) != Dialect::Ord || taproot(p)))
}

pub fn most(p: &ChainParams) -> usize {
    if taproot(p) {
        TAP_MOST
    } else if matches!(p.key, "doge" | "dogetest") {
        DOGE_MOST
    } else {
        MOST
    }
}

/// Fee per 1,000 bytes: the arcade's answer, held between what the chain's nodes relay and the most Arcade itself pays.
pub(crate) fn rate(p: &ChainParams, said: u64) -> u64 {
    let (lo, hi) = match p.key {
        "btc" | "btctest" => (1_000, 500_000),
        "ltc" | "ltctest" => (1_000, 1_000_000),
        "bel" => (10_000, 100_000),
        "jkc" => (10_000, 1_000_000),
        _ => (1_000_000, 1_000_000),
    };
    said.clamp(lo, hi)
}

/// The smallest change worth making (Arcade's coinsend.rs fee_policy).
pub(crate) fn dust(p: &ChainParams) -> u64 {
    match p.key {
        "btc" | "btctest" => 546,
        "dgb" | "dgbtest" => 5_460,
        "ltc" | "ltctest" | "jkc" => 5_460,
        "bel" => 10_000,
        _ => 1_000_000,
    }
}

pub(crate) fn fees(mesh: &Mesh, p: &ChainParams) -> Result<(u64, u64), String> {
    let f = mesh.ask(json!({"do": "fee", "chain": p.key}), Vec::new())?.json()?;
    Ok((rate(p, f["fee_per_kb"].as_u64().ok_or("the arcade gave no fee rate")?), dust(p)))
}

/// One thing to inscribe.
#[derive(Clone, Default)]
pub struct Want {
    pub name: String,
    pub ctype: String,
    pub body: Vec<u8>,
    /// "name" (a name claim), "deploy" (a new token), "token" (a mint or transfer), "site" (a website's or library's
    /// deploy), "launch" (a collection's mint) or "file".
    pub kind: String,
    /// Where the body names earlier items of the job: a stand-in as long as an inscription id, and which item.
    pub refs: Vec<(String, usize)>,
    /// Not sent before these items are wholly in blocks.
    pub after: Vec<usize>,
    /// Not sent before this wallet's address holds this name (a deploy counts from the name's holder only).
    pub hold: Option<String>,
    /// A priced mint: (payee address, amount) paid in the last reveal, beside the inscription's own coin (output 1), as
    /// a launch counts it (arcade_ledger::ordlaunch "Payment"). Doginals chains only, as in Arcade V1.
    pub pay: Option<(String, u64)>,
}

impl Want {
    pub fn text(&self) -> Option<String> {
        (self.body.len() <= 600 && self.ctype.starts_with("text/plain")).then(|| String::from_utf8(self.body.clone()).ok()).flatten()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub name: String,
    pub ctype: String,
    pub bytes: usize,
    pub kind: String,
    pub text: Option<String>,
    /// The inscription's id, and which of the job's transactions are its own (the first is its commit).
    pub id: String,
    pub start: usize,
    pub end: usize,
    /// Its commit waits until this many of the job's transactions are in blocks, and until `hold` is this wallet's.
    pub after: usize,
    pub hold: Option<String>,
    /// An etching's dune (its name), or the dune a mint is of (its id); and the transaction, for what has no inscription.
    pub dune: Option<String>,
    pub tx: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub id: String,
    /// What the user calls it (a website's name, a collection's title).
    pub label: String,
    pub chain: String,
    pub from: String,
    pub to: String,
    pub at: u64,
    pub items: Vec<Item>,
    pub txids: Vec<String>,
    /// The file its signed transactions are in.
    file: String,
    /// The same things asked again while this is on its way are refused by this.
    key: String,
    /// How many were handed to the mesh, and how many of those are in blocks (both counted in order).
    pub offered: usize,
    pub mined: usize,
    pub fee: u64,
    pub postage: u64,
    /// "sending", "refused" (Stop or try again), "confirmed", "settled", "stopped" or "failed" (nothing went out).
    pub state: String,
    pub why: String,
    /// Its pieces after the first each spend a coin of their own (dune mints), so this many may wait for a block at once.
    row: usize,
    /// Stopped: what is left to send is the locked coins' way back.
    pub stopped: bool,
    tries: u32,
    retry_at: u64,
    moved_at: u64,
    looked_at: u64,
    /// The coins it spends, and the coins its inscriptions land on: kept out of every other payment.
    spends: Vec<String>,
    lands: Vec<String>,
}

impl Job {
    pub fn active(&self) -> bool {
        matches!(self.state.as_str(), "sending" | "refused")
    }
    /// Over, and nothing of it is watched any more.
    fn over(&self) -> bool {
        matches!(self.state.as_str(), "settled" | "stopped" | "failed")
    }
    pub fn title(&self) -> String {
        if !self.label.is_empty() {
            return self.label.clone();
        }
        match self.items.as_slice() {
            [] => "Nothing".into(),
            [i] => i.name.clone(),
            // (Many of one thing, as a run of mints: "drc-20 mint billy × 20".)
            [i, rest @ ..] if rest.iter().all(|x| x.name == i.name) => format!("{} × {}", i.name, rest.len() + 1),
            [i, rest @ ..] => format!("{} and {} more", i.name, rest.len()),
        }
    }
    pub fn view(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            for k in ["file", "key", "row", "spends", "lands", "txids", "tries", "looked_at", "moved_at"] {
                o.remove(k);
            }
        }
        let c = wallet::chain(&self.chain);
        v["title"] = json!(self.title());
        v["total"] = json!(self.txids.len());
        v["unit"] = json!(c.map(|c| c.unit).unwrap_or(""));
        v["chain_name"] = json!(c.map(|c| c.name).unwrap_or(""));
        v["fee"] = json!(wallet::fmt_amount(self.fee));
        v["postage"] = json!(wallet::fmt_amount(self.postage));
        v
    }
}

/// A job built and signed, not yet started.
pub struct Plan {
    pub job: Job,
    raws: Vec<Vec<u8>>,
    pub total: u64,
    /// How many arcades said its coins carry nothing.
    pub checked: usize,
}

/// Transactions built elsewhere (feed.rs, dunewrite.rs), to go out as a job.
pub struct Made {
    pub from: String,
    pub to: String,
    pub items: Vec<Item>,
    /// [`Job::row`].
    pub row: usize,
    pub txids: Vec<String>,
    pub raws: Vec<Vec<u8>>,
    pub spends: Vec<OutPoint>,
    pub lands: Vec<OutPoint>,
    pub fee: u64,
    pub postage: u64,
    pub checked: usize,
}

impl Plan {
    pub fn of(c: &WChain, m: Made) -> Plan {
        let (id, at) = (m.txids[0][..16].to_string(), wallet::now());
        let job = Job {
            file: format!("{id}.txs"),
            key: id.clone(),
            id,
            chain: c.key.into(),
            from: m.from,
            to: m.to,
            at,
            items: m.items,
            row: m.row,
            txids: m.txids,
            fee: m.fee,
            postage: m.postage,
            state: "sending".into(),
            moved_at: at,
            spends: m.spends.iter().map(op_text).collect(),
            lands: m.lands.iter().map(op_text).collect(),
            ..Default::default()
        };
        Plan { job, raws: m.raws, total: m.fee + m.postage, checked: m.checked }
    }
}

/// A stand-in for an id, in a body until the item it names is signed: 64 hex digits and "i0", made up by our page.
fn stand_in(s: &str) -> bool {
    s.len() == 66 && s.ends_with("i0") && s.as_bytes()[..64].iter().all(|b| b.is_ascii_hexdigit())
}

/// `w`'s body with `id(item)` where it names earlier items.
fn filled(w: &Want, id: impl Fn(usize) -> String) -> Result<Vec<u8>, String> {
    if w.refs.is_empty() {
        return Ok(w.body.clone());
    }
    let mut s = String::from_utf8(w.body.clone()).map_err(|_| format!("{} isn't text", w.name))?;
    for (mark, n) in &w.refs {
        if !s.contains(mark.as_str()) {
            return Err(format!("{} doesn't name what it should", w.name));
        }
        s = s.replace(mark.as_str(), &id(*n));
    }
    Ok(s.into_bytes())
}

fn pack(raws: &[Vec<u8>]) -> Vec<u8> {
    let mut b = Vec::with_capacity(raws.iter().map(|r| r.len() + 4).sum());
    for r in raws {
        b.extend_from_slice(&(r.len() as u32).to_le_bytes());
        b.extend_from_slice(r);
    }
    b
}

fn unpack(mut b: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let n = u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize;
        out.push(b.get(4..4 + n)?.to_vec());
        b = &b[4 + n..];
    }
    Some(out)
}

fn sha(parts: &[&[u8]]) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    for p in parts {
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    hex::encode(h.finalize())
}

fn op_text(o: &OutPoint) -> String {
    format!("{}:{}", o.txid.to_hex(), o.vout)
}

fn op_of(s: &str) -> Option<OutPoint> {
    let (t, v) = s.split_once(':')?;
    Some(OutPoint { txid: Hash256::from_hex(t).ok()?, vout: v.parse().ok()? })
}

fn check(p: &ChainParams, wants: &[Want]) -> Result<(), String> {
    if wants.is_empty() || wants.len() > ITEMS {
        return Err(format!("inscribe 1 to {ITEMS} things at a time"));
    }
    for (n, w) in wants.iter().enumerate() {
        if w.refs.iter().any(|(m, i)| *i >= n || !stand_in(m)) || w.after.iter().any(|i| *i >= n) {
            return Err(format!("{} names something that isn't before it", w.name));
        }
        // A website's deploy over 64 KiB is never read on a coin chain (arcade_ledger::sites): it would be paid for nothing.
        if w.kind == "site" && w.body.len() > 65_536 {
            return Err(format!("this deploy is {} bytes, and one over 65,536 is never read: use fewer files, or put some in a library", w.body.len()));
        }
        // Who a launch pays is there for good.
        if w.kind == "launch" {
            let v: Value = serde_json::from_slice(&w.body).map_err(|_| "that launch can't be read")?;
            let pay = v["pay"].as_str().unwrap_or("");
            arcade_ledger::address::script_for_address(p, pay).ok_or_else(|| format!("{pay} is not a {} address", p.name))?;
        }
        if w.body.is_empty() {
            return Err(format!("{} is empty", w.name));
        }
        if w.body.len() > most(p) {
            return Err(format!("{} is {} bytes: at most {} go into one inscription on {} from the browser", w.name, w.body.len(), most(p), p.name));
        }
        if w.ctype.is_empty() || w.ctype.len() > ordwrite::MAX_CTYPE || !w.ctype.is_ascii() || w.ctype.bytes().any(|b| b.is_ascii_control()) {
            return Err(format!("{} has no type that can be inscribed", w.name));
        }
    }
    Ok(())
}

fn fields(w: &Want) -> ordtap::Fields<'_> {
    ordtap::Fields { content_type: w.ctype.as_bytes(), metadata: None, metaprotocol: None }
}

/// What inscribing `wants` costs, about (the approval sheet has the exact sum): nothing is signed.
pub fn quote(mesh: &Mesh, c: &WChain, wants: &[Want]) -> Result<Value, String> {
    let p = writable(c).ok_or_else(|| format!("inscriptions aren't written on {} from here", c.name))?;
    check(p, wants)?;
    let (per_kb, _) = fees(mesh, p)?;
    let (mut fee, mut postage, mut txs) = (0, 0, 0);
    for w in wants {
        fee += arcade_wallet::tx::fee_for_size(p, 10 + 2 * 148 + 43 + 34, per_kb);
        if taproot(p) {
            fee += ordtap::reveal_fee(p, &fields(w), &w.body, 34, per_kb)?.0;
            postage += ordtap::postage_on(p, &[&[0x76, 0xa9, 0x14][..], &[0; 20], &[0x88, 0xac]].concat());
            txs += 2;
        } else {
            let f = ordwrite::doginal_fees(p, &w.ctype, &w.body, POSTAGE, per_kb)?;
            fee += f.iter().sum::<u64>();
            postage += POSTAGE;
            txs += f.len() + 1;
        }
    }
    if txs > TXS {
        return Err(format!("that is {txs} transactions: at most {TXS} go in one job, so inscribe fewer at a time"));
    }
    Ok(json!({"unit": c.unit, "fee": wallet::fmt_amount(fee), "postage": wallet::fmt_amount(postage), "total": wallet::fmt_amount(fee + postage),
              "transactions": txs, "rounds": txs.div_ceil(ROW), "test": c.test}))
}

/// Builds and signs the whole job from `coins`. A later item's commit may spend the change of the one before it, so a
/// job's transactions are one row, sent in this order.
#[allow(clippy::too_many_arguments)]
fn build(c: &WChain, p: &'static ChainParams, key: &SecretKey, from: &str, to: &str, wants: &[Want], coins: Vec<Utxo>, per_kb: u64, dust: u64, at: u64) -> Result<Plan, String> {
    check(p, wants)?;
    let script = |a: &str| arcade_ledger::address::script_for_address(p, a).ok_or_else(|| format!("{a} is not a {} address", c.name));
    let (own, to_script) = (script(from)?, script(to)?);
    let time = at as u32;
    let mut left = coins;
    let had: u64 = left.iter().map(|u| u.value).sum();
    let (mut raws, mut txids, mut items, mut spends, mut lands, mut postages) = (Vec::new(), Vec::<String>::new(), Vec::new(), Vec::new(), Vec::new(), 0);
    let mut prices = 0u64;
    for w in wants {
        let start = raws.len();
        // (Every id is known once its item is signed, so a later one can name it in the same job.)
        // (An HDPlay op gets its own signature last, by the key that signs its reveal: hdplay::sign_op.)
        let body = filled(w, |n| items.get(n).map(|i: &Item| i.id.clone()).unwrap_or_default())?;
        let w = &Want { body: crate::hdplay::sign_op(key, &w.ctype, &body), ..w.clone() };
        // A deploy waits for its name's claim in the same job too.
        let claim = w.hold.as_ref().and_then(|h| wants.iter().position(|x| x.kind == "name" && x.body == h.as_bytes()));
        let after = w.after.iter().copied().chain(claim).filter_map(|n| items.get(n)).map(|i| i.end).max().unwrap_or(0);
        let pay = match &w.pay {
            Some((a, v)) => Some((*v, script(a)?)),
            None => None,
        };
        let (commit, reveals, postage) = if taproot(p) {
            if pay.is_some() {
                return Err(format!("a mint with a price isn't built for {} (Taproot inscriptions) yet", p.name));
            }
            let postage = ordtap::postage_on(p, &to_script);
            let g = ordtap::inscribe(p, key, std::slice::from_ref(key), &left, &own, &fields(w), &w.body, &to_script, postage, per_kb, dust, time)?;
            (g.commit, vec![g.reveal], postage)
        } else {
            // (With a price: the shared builder Arcade V1's priced mints use, the payment beside the item in the last reveal.)
            let g = match &pay {
                Some((v, s)) => ordwrite::doginal_paying(p, key, std::slice::from_ref(key), &left, &own, &w.ctype, &w.body, &to_script, POSTAGE, Some((*v, &s[..])), per_kb, dust, time)?,
                None => ordwrite::doginal_from(p, key, std::slice::from_ref(key), &left, &own, &w.ctype, &w.body, &to_script, POSTAGE, per_kb, dust, time)?,
            };
            (g.commit, g.reveals, POSTAGE)
        };
        if reveals.iter().any(|r| r.len() > ASK_BLOB) {
            return Err(format!("{} is too big for one inscription on {}", w.name, p.name));
        }
        let txs = reveals.iter().map(|r| Tx::parse_with(r, &p.format).map_err(|e| e.to_string())).collect::<Result<Vec<_>, _>>()?;
        // Read back as an arcade's index reads it: exactly these bytes and this type, landing where it should.
        let ids: Vec<Hash256> = txs.iter().map(|t| t.txid).collect();
        let last = txs.last().ok_or("nothing to inscribe")?;
        let id = format!("{}i0", ids[0].to_hex());
        let back = ord::read_from_txs(p, &id, &ids, &|h| txs.iter().find(|t| t.txid == *h).cloned())?;
        let pays_right = match &pay {
            None => last.outputs.len() == 1,
            Some((v, s)) => last.outputs.len() == 2 && last.outputs[1].script_pubkey == *s && last.outputs[1].value == *v,
        };
        if back.body != w.body || back.ctype != w.ctype || !pays_right || last.outputs[0].script_pubkey != to_script || last.outputs[0].value != postage {
            return Err("the signed inscription doesn't read back as what was asked: nothing was sent".into());
        }
        // What the commit spent is gone; its change is what the next item pays from.
        left.retain(|u| !commit.inputs.iter().any(|i| i.prevout == u.outpoint));
        for (n, o) in commit.outputs.iter().enumerate().filter(|(_, o)| o.script_pubkey == own) {
            left.push(Utxo { outpoint: OutPoint { txid: commit.txid, vout: n as u32 }, value: o.value, script: own.clone() });
        }
        spends.extend(commit.inputs.iter().map(|i| op_text(&i.prevout)));
        lands.push(format!("{}:0", last.txid.to_hex()));
        postages += postage;
        prices += pay.as_ref().map_or(0, |(v, _)| *v);
        txids.push(commit.txid.to_hex());
        txids.extend(ids.iter().map(|h| h.to_hex()));
        raws.push(commit.raw.clone());
        raws.extend(reveals);
        if raws.len() > TXS {
            return Err(format!("that is more than {TXS} transactions: inscribe fewer at a time"));
        }
        items.push(Item { name: w.name.chars().take(120).collect(), ctype: w.ctype.clone(), bytes: w.body.len(), kind: w.kind.clone(), text: w.text(), id, start, end: raws.len(), after, hold: w.hold.clone(), ..Default::default() });
    }
    let total = had - left.iter().map(|u| u.value).sum::<u64>();
    // (The stand-ins are new each time: what they name is compared instead.)
    let bodies = wants.iter().map(|w| filled(w, |n| format!("item {n}"))).collect::<Result<Vec<_>, _>>()?;
    let same = sha(&wants.iter().zip(&bodies).flat_map(|(w, b)| [w.ctype.as_bytes(), &b[..]]).chain([c.key.as_bytes(), to.as_bytes()]).collect::<Vec<_>>());
    let id = txids[0][..16].to_string();
    let job = Job {
        file: format!("{id}.txs"),
        id,
        chain: c.key.into(),
        from: from.into(),
        to: to.into(),
        at,
        items,
        txids,
        key: same,
        // (A mint's price is neither fee nor postage: the plan's total has it.)
        fee: total - postages - prices,
        postage: postages,
        state: "sending".into(),
        moved_at: at,
        spends,
        lands,
        ..Default::default()
    };
    Ok(Plan { job, raws, total, checked: 0 })
}

/// Signs the job from this wallet's address on `c`, to `to` (none: the wallet's own). Spends only confirmed coins that
/// every arcade asked (two, when two can say) reports as carrying nothing.
pub fn plan(w: &Wallet, mesh: &Mesh, c: &'static WChain, to: Option<&str>, wants: &[Want]) -> Result<Plan, String> {
    let p = writable(c).ok_or_else(|| format!("inscriptions aren't written on {} from here", c.name))?;
    check(p, wants)?;
    let from = w.address(c.key)?;
    let to = to.map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&from).to_string();
    let (per_kb, dust) = fees(mesh, p)?;
    let (coins, checked) = w.clean_coins(mesh, c.key, &from, SMALL)?;
    if coins.is_empty() {
        return Err(format!("no {} free to spend at {from}. Coins still waiting for a block, and those holding inscriptions or tokens, aren't used", c.unit));
    }
    let mut plan = build(c, p, &w.key(c)?, &from, &to, wants, coins, per_kb, dust, wallet::now())?;
    plan.checked = checked;
    Ok(plan)
}

/// Whether an answer says a name or ticker is taken (Some(true)), that nobody has it, or neither (None).
/// A name is asked by its site: "explorer.name" answers a free one with an error, and the arcade goes round the whole
/// mesh with it before it says so, longer than anyone waits.
fn says_taken(cmd: &str, text: &str, r: &Result<Value, String>) -> Option<bool> {
    let lower = text.to_lowercase();
    match (cmd, r) {
        ("explorer.site", Ok(v)) if v["claim"].is_string() || v["holder"].is_string() => Some(true),
        // (Its own name back: the arcade read it, and found no claim.)
        ("explorer.site", Ok(v)) => v["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(text)).then_some(false),
        ("explorer.token", Ok(v)) => ["tick", "max", "deploy", "token"].iter().any(|k| !v[*k].is_null()).then_some(true),
        ("explorer.token", Err(e)) if e.contains("no token") => Some(false),
        ("explorer.tokens", Ok(v)) => v["items"].as_array().map(|a| a.iter().any(|t| t["tick"].as_str().is_some_and(|t| t.to_lowercase() == lower))),
        (_, Err(e)) if e.contains("is not claimed") => Some(false),
        _ => None,
    }
}

/// Whether `text` is taken: the arcade at hand, else others. `ask(cmd, req, most)`: what up to `most` arcades say.
fn taken(ask: &dyn Fn(&str, Value, usize) -> Vec<Result<Value, String>>, name: bool, text: &str) -> Result<bool, String> {
    let tick = text.to_lowercase();
    let (cmd, req) = if name { ("explorer.site", json!({"name": text})) } else { ("explorer.token", json!({"tick": tick})) };
    let first = ask(cmd, req.clone(), 1);
    if let Some(t) = first.iter().find_map(|r| says_taken(cmd, text, r)) {
        return Ok(t);
    }
    // (A ticker's list is quick where one free ticker isn't; an arcade may keep only a part of it, so two must say so.)
    let (cmd, req, need) = if name { (cmd, req, 1) } else { ("explorer.tokens", json!({"q": tick, "n": 5}), 2) };
    let more = ask(cmd, req, 3);
    let said: Vec<bool> = more.iter().filter_map(|r| says_taken(cmd, text, r)).collect();
    if said.contains(&true) {
        return Ok(true);
    }
    if said.len() >= need {
        return Ok(false);
    }
    Err(more.into_iter().chain(first).find_map(|r| r.err()).unwrap_or_else(|| "no arcade gave a clear answer".into()))
}

/// A name or ticker someone has by now is not claimed again (asked right before sending). `sure`: when all were last
/// found free; just after that, an arcade that can't answer now doesn't stop what the user has approved.
pub fn still_free(mesh: &Mesh, chain: &str, wants: &[Want], sure: Option<std::time::Instant>) -> Result<(), String> {
    let ask = |cmd: &str, req: Value, most: usize| match most {
        1 => vec![mesh.x(chain, cmd, req)],
        _ => mesh.each(&json!({"do": "x", "chain": chain, "cmd": cmd, "req": req}), &[], most).into_iter().map(|(_, r)| r.and_then(|r| r.json())).collect(),
    };
    for w in wants {
        let text = w.text().unwrap_or_default();
        let (name, what) = match w.kind.as_str() {
            "name" => (true, text),
            "deploy" => {
                let v: Value = serde_json::from_str(&text).map_err(|_| "that isn't a token's deploy")?;
                (false, v["tick"].as_str().ok_or("that isn't a token's deploy")?.to_string())
            }
            _ => continue,
        };
        match taken(&ask, name, &what) {
            Ok(true) => return Err(format!("{what} was taken meanwhile: nothing was sent")),
            Ok(false) => {}
            Err(_) if sure.is_some_and(|t| t.elapsed().as_secs() < 300) => {}
            Err(e) => return Err(format!("couldn't check that {what} is still free, so nothing was sent: {e}")),
        }
    }
    Ok(())
}

/// The names `wants` deploy under, and don't claim themselves, are held by `from` (asked before anything is signed).
pub fn held_by(net: &dyn Net, chain: &str, from: &str, wants: &[Want]) -> Result<(), String> {
    for w in wants {
        let Some(name) = w.hold.as_ref().filter(|h| !wants.iter().any(|x| x.kind == "name" && x.body == h.as_bytes())) else { continue };
        match net.holder(chain, name)? {
            Some(h) if h == from => {}
            Some(h) => return Err(format!("{name} is held by {h}, not by this wallet's address ({from}): only its holder's website counts")),
            None => return Err(format!("nobody holds {name} yet: claim it first")),
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- the jobs

/// How a transaction handed to the mesh fared.
#[derive(Debug, PartialEq, Clone)]
pub enum Sent {
    Taken,
    /// An arcade doesn't know what it spends (it hasn't heard of the piece before).
    Orphan(String),
    /// Refused as it is: the same bytes never go through.
    Never(String),
    /// Refused for now.
    No(String),
    /// No clear answer: it may have gone out.
    Unsure(String),
}

fn judge(r: Result<Value, String>) -> Sent {
    let e = match r {
        Ok(_) => return Sent::Taken,
        Err(e) => e,
    };
    let l = e.to_ascii_lowercase();
    let has = |k: &[&str]| k.iter().any(|k| l.contains(k));
    if has(&["already in a block", "already in block", "already known", "already-known", "already in the mempool", "already in mempool", "txn-already"]) || l.ends_with("refused: known") {
        Sent::Taken
    } else if has(&["doesn't know (spent", "unknown coin", "missingorspent", "missing-inputs", "missing inputs"]) {
        Sent::Orphan(e)
    } else if has(&["script-verify-flag", "dust", "min relay fee not met", "scriptsig-", "scriptpubkey", "tx-size", "absurdly-high-fee", "max-fee-exceeded", "tx decode failed", "bad signature", "are more than the coins spent"]) {
        Sent::Never(e)
    } else if l.starts_with("refused") || has(&["already spends one of these coins", "too-long-mempool-chain", "too many waiting", "pool is full"]) {
        Sent::No(e)
    } else {
        Sent::Unsure(e)
    }
}

/// What the jobs ask of the mesh (a seam: their steps are tested without one).
pub trait Net: Send + Sync {
    /// Hands `raw` over; `wide`: to other arcades too.
    fn send(&self, chain: &str, raw: &[u8], wide: bool) -> Sent;
    /// Whether a block holds `txid` (None: no telling).
    fn mined(&self, chain: &str, txid: &str) -> Option<bool>;
    /// The address holding `name` (None: nobody).
    fn holder(&self, chain: &str, name: &str) -> Result<Option<String>, String>;
    /// How many mints of dune `id` are left (None: no cap; Some(0): it can't be minted any more).
    fn dune_left(&self, id: &str) -> Result<Option<u128>, String>;
}

impl Net for Mesh {
    fn send(&self, chain: &str, raw: &[u8], wide: bool) -> Sent {
        let h = hex::encode(raw);
        let (ask, blob) = if h.len() <= ASK_HEX { (json!({"do": "send", "chain": chain, "hex": h}), Vec::new()) } else { (json!({"do": "send", "chain": chain}), raw.to_vec()) };
        if !wide {
            return judge(self.ask(ask, blob).and_then(|r| r.json()));
        }
        let all: Vec<Sent> = self.each(&ask, &blob, 3).into_iter().map(|(_, r)| judge(r.and_then(|r| r.json()))).collect();
        // Taken by one is taken; a clear no counts only when nobody may have it.
        all.iter().find(|s| **s == Sent::Taken).or_else(|| all.iter().find(|s| matches!(s, Sent::Unsure(_)))).or(all.first()).cloned().unwrap_or(Sent::Unsure("no arcade answered".into()))
    }
    fn mined(&self, chain: &str, txid: &str) -> Option<bool> {
        match self.x(chain, "explorer.tx", json!({"txid": txid})) {
            Ok(v) => Some(v["height"].as_u64().is_some_and(|h| h > 0)),
            Err(e) if e.contains("no transaction") => Some(false),
            Err(_) => None,
        }
    }
    fn holder(&self, chain: &str, name: &str) -> Result<Option<String>, String> {
        let v = self.x(chain, "explorer.site", json!({"name": name})).map_err(|e| format!("couldn't read who holds {name}: {e}"))?;
        Ok(v["holder"].as_str().filter(|h| !h.is_empty()).map(String::from))
    }
    fn dune_left(&self, id: &str) -> Result<Option<u128>, String> {
        crate::dunewrite::left(self, id)
    }
}

struct Run {
    job: Mutex<Job>,
    raws: Mutex<Option<Arc<Vec<Vec<u8>>>>>,
    /// Held while its transactions are being sent or changed.
    turn: Mutex<()>,
    stop: AtomicBool,
}

impl Run {
    fn new(job: Job) -> Arc<Run> {
        Arc::new(Run { job: Mutex::new(job), raws: Mutex::new(None), turn: Mutex::new(()), stop: AtomicBool::new(false) })
    }
    fn job(&self) -> Job {
        self.job.lock().unwrap().clone()
    }
}

pub struct Jobs {
    dir: PathBuf,
    all: Mutex<Vec<Arc<Run>>>,
}

impl Jobs {
    pub fn load(dir: &Path) -> Jobs {
        let dir = dir.join("jobs");
        let _ = vault::private_dir(&dir);
        let mut all: Vec<Job> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|x| x == "job"))
            .filter_map(|f| serde_json::from_slice::<Job>(&vault::get_sealed(&f.path()).ok()?).ok())
            .collect();
        all.sort_by_key(|j| j.at);
        Jobs { dir, all: Mutex::new(all.into_iter().map(Run::new).collect()) }
    }

    fn save(&self, j: &Job) -> Result<(), String> {
        let b = serde_json::to_vec(j).map_err(|e| e.to_string())?;
        vault::put_sealed(&self.dir.join(format!("{}.job", j.id)), &b)
    }

    fn runs(&self) -> Vec<Arc<Run>> {
        self.all.lock().unwrap().clone()
    }

    fn find(&self, id: &str) -> Result<Arc<Run>, String> {
        self.runs().into_iter().find(|r| r.job().id == id).ok_or_else(|| "no such job".into())
    }

    /// Newest first.
    pub fn list(&self) -> Vec<Job> {
        self.runs().iter().rev().map(|r| r.job()).collect()
    }

    /// The coins every other payment leaves alone: (spent by a job, holding what a job inscribed).
    pub fn held(&self) -> (HashSet<OutPoint>, HashSet<OutPoint>) {
        let (mut spent, mut lands) = (HashSet::new(), HashSet::new());
        for j in self.list().iter().filter(|j| !j.over()) {
            spent.extend(j.spends.iter().filter_map(|s| op_of(s)));
            lands.extend(j.lands.iter().filter_map(|s| op_of(s)));
        }
        (spent, lands)
    }

    pub fn hold(&self, w: &Wallet) {
        let (s, l) = self.held();
        w.hold(s, l);
    }

    /// Keeps a signed job on disk and starts it. `again`: the same things may already be on their way (many mints alike).
    pub fn start(&self, w: &Wallet, plan: Plan, again: bool) -> Result<Job, String> {
        let mut all = self.all.lock().unwrap();
        for j in all.iter().map(|r| r.job()).filter(|j| !j.over()) {
            if !again && j.active() && !j.stopped && j.key == plan.job.key {
                return Err("exactly this is on its way already: see Jobs".into());
            }
            if j.spends.iter().any(|s| plan.job.spends.contains(s)) {
                return Err("another job took some of these coins meanwhile: try again".into());
            }
        }
        if w.paid(&plan.job.spends.iter().filter_map(|s| op_of(s)).collect::<Vec<_>>()) {
            return Err("a payment took some of these coins meanwhile: try again".into());
        }
        // On disk whole before anything goes out.
        let kept = "the signed pieces couldn't be saved on this computer, so nothing was sent";
        vault::put_sealed(&self.dir.join(&plan.job.file), &pack(&plan.raws)).map_err(|e| format!("{kept} ({e})"))?;
        self.save(&plan.job).map_err(|e| format!("{kept} ({e})"))?;
        let r = Run::new(plan.job.clone());
        *r.raws.lock().unwrap() = Some(Arc::new(plan.raws));
        all.push(r);
        drop(all);
        self.hold(w);
        Ok(plan.job)
    }

    fn raws(&self, r: &Run) -> Result<Arc<Vec<Vec<u8>>>, String> {
        let mut g = r.raws.lock().unwrap();
        if let Some(x) = &*g {
            return Ok(x.clone());
        }
        let j = r.job();
        let x = unpack(&vault::get_sealed(&self.dir.join(&j.file))?).filter(|x| x.len() == j.txids.len()).ok_or("the job's signed pieces can't be read")?;
        let x = Arc::new(x);
        *g = Some(x.clone());
        Ok(x)
    }

    /// Changes a job, on disk first.
    fn change(&self, r: &Run, f: impl FnOnce(&mut Job)) -> Result<Job, String> {
        let mut g = r.job.lock().unwrap();
        let mut j = g.clone();
        f(&mut j);
        self.save(&j)?;
        *g = j.clone();
        Ok(j)
    }

    /// Changes a job in memory only: the round writes it down once when it ends (a big job is megabytes on disk).
    fn change_here(&self, r: &Run, f: impl FnOnce(&mut Job)) -> Job {
        let mut g = r.job.lock().unwrap();
        f(&mut g);
        g.clone()
    }

    /// One turn of a job: sees what blocks took, then sends what may go.
    fn turn(&self, r: &Run, net: &dyn Net, w: &Wallet, now: u64) -> Result<(), String> {
        let _t = r.turn.lock().unwrap();
        let mut j = r.job();
        match j.state.as_str() {
            "sending" | "refused" => {}
            "confirmed" if now >= j.looked_at + SETTLE => return self.settle(r, net, w, now),
            _ => return Ok(()),
        }
        // (Stopped once everything sent was in blocks: nothing is left to wait for.)
        if j.state == "sending" && j.mined == j.txids.len() {
            self.change(r, |j| {
                j.state = "confirmed".into();
                j.looked_at = now;
                j.why.clear();
            })?;
            return Ok(());
        }
        let raws = self.raws(r)?;
        if j.mined < j.offered && now >= j.looked_at + LOOK {
            let mined = look(&j, net);
            j = self.change(r, |j| {
                j.looked_at = now;
                if mined > j.mined {
                    j.mined = mined;
                    j.moved_at = now;
                }
                if j.mined == j.txids.len() {
                    j.state = "confirmed".into();
                    j.why.clear();
                }
            })?;
            if j.state == "confirmed" {
                return Ok(());
            }
            if now >= j.moved_at + STALL {
                self.again(&j, &raws, net, j.offered);
                j = self.change(r, |j| j.moved_at = now)?;
            }
        }
        if j.state == "refused" || now < j.retry_at {
            return Ok(());
        }
        let began = j.offered;
        // Written down before any goes: as many as this round may send count as out, whatever happens now, until an
        // arcade clearly refuses one (those not sent in the end go again after STALL, as any unseen). Each send is
        // then kept in memory, and the job written down once when the round ends: not twice a piece, which for a
        // job of 10,000 files was seconds a round.
        let most = (raws.len() - began).min(ROW.max(j.row).saturating_sub(began - j.mined)).min(ROW);
        // (Nothing may go: waiting for a block. Nothing is written down either.)
        if most == 0 {
            return Ok(());
        }
        let mut d = j.clone();
        d.offered = began + most;
        self.save(&d)?;
        let round = self.send_round(r, net, w, now, &raws, began, j);
        self.save(&r.job())?;
        round
    }

    /// What a round sends (Jobs::turn), its changes kept in memory.
    #[allow(clippy::too_many_arguments)]
    fn send_round(&self, r: &Run, net: &dyn Net, w: &Wallet, now: u64, raws: &[Vec<u8>], began: usize, mut j: Job) -> Result<(), String> {
        let mut left = None;
        while j.offered < raws.len() && j.offered - j.mined < ROW.max(j.row) && !r.stop.load(SeqCst) {
            let n = j.offered;
            // (Not more at a time than an arcade takes from one browser.)
            if n - began >= ROW {
                break;
            }
            if let Some(i) = j.items.iter().find(|i| i.start == n && (i.after > 0 || i.hold.is_some())).cloned() {
                if j.mined < i.after {
                    break;
                }
                if let Some(name) = &i.hold {
                    let (state, why, wait) = match net.holder(&j.chain, name) {
                        Ok(Some(h)) if h == j.from => ("sending", String::new(), 0),
                        Ok(Some(h)) => ("refused", format!("{name} is held by {h}, so this website would never count and wasn't sent"), 0),
                        // (The names index may be a moment behind the block.)
                        Ok(None) => ("sending", format!("waiting for arcades to read the claim of {name}"), 20),
                        Err(e) => ("sending", e, 30),
                    };
                    if state != "sending" || wait > 0 {
                        self.change(r, |j| {
                            j.state = state.into();
                            j.why = why;
                            j.retry_at = now + wait;
                        })?;
                        break;
                    }
                }
            }
            // A mint past the last one gives nothing: what the dune has left is read again each time some go out.
            if let Some(id) = j.items.iter().find(|i| i.start == n && i.kind == "mint").and_then(|i| i.dune.clone()) {
                if left.is_none() {
                    left = Some(net.dune_left(&id));
                }
                let out = (j.offered - j.mined) as u128;
                let (state, why, wait) = match left.as_ref() {
                    Some(Ok(Some(0))) => ("refused", "This dune can't be minted any more, so the mints not sent yet stay here".to_string(), 0),
                    // (Those of this job on their way aren't counted by the arcades yet.)
                    Some(Ok(Some(l))) if *l <= out => ("sending", "waiting to see how many mints are left".to_string(), 30),
                    Some(Err(e)) => ("sending", e.clone(), 30),
                    _ => ("", String::new(), 0),
                };
                if !state.is_empty() {
                    self.change(r, |j| {
                        j.state = state.into();
                        j.why = why;
                        j.retry_at = now + wait;
                    })?;
                    break;
                }
            }
            j = self.change_here(r, |j| j.offered = n + 1);
            // (A small job goes to several arcades at once; so does every commit, which must be out first.)
            let wide = raws.len() <= 6 || n == 0;
            let mut s = net.send(&j.chain, &raws[n], wide);
            if matches!(s, Sent::Orphan(_)) && n > j.mined {
                // That arcade hasn't heard of the pieces before this one: those first.
                self.again(&j, &raws, net, n);
                s = net.send(&j.chain, &raws[n], true);
            }
            j = self.change_here(r, |j| match &s {
                Sent::Taken => {
                    j.tries = 0;
                    j.retry_at = 0;
                    j.why.clear();
                    if j.mined == n {
                        j.moved_at = now;
                    }
                }
                Sent::Never(e) => {
                    j.offered = n;
                    j.why = e.clone();
                    j.state = if n == 0 { "failed" } else { "refused" }.into();
                }
                // The arcade hasn't the piece before (an arcade that doesn't keep passed-on reveals, or one that
                // missed it): the pieces before went again just now, and the one before will be in a block within
                // about a block's time, so it is tried again soon, and the blocks are looked at on the next round,
                // not after a back-off of up to STALL.
                Sent::Orphan(e) => {
                    j.offered = n;
                    j.why = e.clone();
                    j.retry_at = now + ORPHAN_AGAIN;
                    j.looked_at = now.saturating_sub(LOOK);
                }
                Sent::No(e) | Sent::Unsure(e) => {
                    if !matches!(s, Sent::Unsure(_)) {
                        j.offered = n;
                    }
                    j.why = e.clone();
                    j.tries += 1;
                    j.retry_at = now + (15u64 << j.tries.min(6)).min(STALL);
                }
            });
            if s != Sent::Taken {
                if j.state == "failed" {
                    self.hold(w);
                }
                break;
            }
        }
        Ok(())
    }

    /// Offers again, in order and to several arcades, what is out and in no block yet.
    fn again(&self, j: &Job, raws: &[Vec<u8>], net: &dyn Net, to: usize) {
        for r in raws[j.mined..to].iter().take(ROW) {
            net.send(&j.chain, r, true);
        }
    }

    /// A while after the end: still in blocks, so the signed pieces are let go; or not (a reorganisation), so on it goes.
    fn settle(&self, r: &Run, net: &dyn Net, w: &Wallet, now: u64) -> Result<(), String> {
        let j = r.job();
        let ends = j.items.iter().map(|i| i.end - 1).chain([j.txids.len() - 1]);
        let seen: Vec<Option<bool>> = ends.filter(|n| *n < j.txids.len()).map(|n| net.mined(&j.chain, &j.txids[n])).collect();
        if seen.contains(&Some(false)) {
            self.change(r, |j| {
                j.mined = 0;
                j.state = "sending".into();
                j.looked_at = 0;
                j.moved_at = 0;
            })?;
        } else if seen.contains(&None) {
            self.change(r, |j| j.looked_at = now)?;
        } else {
            let j = self.change(r, |j| j.state = if j.stopped { "stopped" } else { "settled" }.into())?;
            *r.raws.lock().unwrap() = None;
            let _ = std::fs::remove_file(self.dir.join(&j.file));
            self.hold(w);
        }
        Ok(())
    }

    /// Stops a job: pieces not sent yet never go, and what is locked for them comes back to the wallet. Whatever was
    /// sent already stays sent.
    pub fn stop(&self, id: &str, w: &Wallet) -> Result<Job, String> {
        let r = self.find(id)?;
        r.stop.store(true, SeqCst);
        let out = self.stop_now(&r, w);
        r.stop.store(false, SeqCst);
        self.hold(w);
        out
    }

    fn stop_now(&self, r: &Run, w: &Wallet) -> Result<Job, String> {
        let _t = r.turn.lock().unwrap();
        let j = r.job();
        if !j.active() || j.stopped {
            return Err("that job isn't going any more".into());
        }
        if j.offered == j.txids.len() {
            return Err("every piece is already sent: there is nothing left to stop".into());
        }
        if j.offered > 0 && j.items.iter().any(|i| i.kind == "post") {
            return Err("a post is two transactions and the first is out: the second follows by itself".into());
        }
        if j.offered == 0 {
            return self.change(r, |j| {
                j.state = "failed".into();
                j.stopped = true;
                j.why = "Stopped before anything went out".into();
            });
        }
        let raws = self.raws(r)?;
        let n = j.offered;
        let c = wallet::chain(&j.chain).ok_or("unknown chain")?;
        let p = writable(c).ok_or("unknown chain")?;
        let mut kept = raws[..n].to_vec();
        let mut back = None;
        // In the middle of an item: its last sent piece holds the rest of its coins, for the next piece only.
        if j.items.iter().any(|i| i.start < n && n < i.end) {
            if w.address(c.key)? != j.from {
                return Err("this job was paid by another wallet: open that one to stop it".into());
            }
            let own = arcade_ledger::address::script_for_address(p, &j.from).ok_or("a bad address")?;
            match sweep(p, &w.key(c)?, &raws[n - 1], &raws[n], &own) {
                Ok(raw) => {
                    back = Some(Tx::parse_with(&raw, &p.format).map_err(|e| e.to_string())?.txid.to_hex());
                    kept.push(raw);
                }
                // Less is locked there than bringing it back costs.
                Err(e) if e.contains("less than the fee") => {}
                Err(e) => return Err(e),
            }
        }
        // What its unsent commits would have spent is the wallet's again.
        let used: HashSet<String> = kept.iter().filter_map(|x| Tx::parse_with(x, &p.format).ok()).flat_map(|t| t.inputs.iter().map(|i| op_text(&i.prevout)).collect::<Vec<_>>()).collect();
        let file = format!("{}-stopped.txs", j.id);
        vault::put_sealed(&self.dir.join(&file), &pack(&kept))?;
        let out = self.change(r, |j| {
            j.file = file;
            j.stopped = true;
            j.state = "sending".into();
            j.why.clear();
            j.retry_at = 0;
            j.txids.truncate(n);
            j.txids.extend(back);
            j.items.retain(|i| i.start < n);
            j.lands.truncate(j.items.iter().filter(|i| i.end <= n).count());
            j.spends.retain(|s| used.contains(s));
        })?;
        *r.raws.lock().unwrap() = Some(Arc::new(kept));
        let _ = std::fs::remove_file(self.dir.join(&j.file));
        Ok(out)
    }

    /// Tries a refused job again.
    pub fn retry(&self, id: &str) -> Result<Job, String> {
        let r = self.find(id)?;
        self.change(&r, |j| {
            if j.active() {
                j.state = "sending".into();
                j.retry_at = 0;
                j.looked_at = 0;
                j.moved_at = 0;
            }
        })
    }

    /// Takes a finished job off the list.
    pub fn forget(&self, id: &str) -> Result<(), String> {
        let r = self.find(id)?;
        let j = r.job();
        if !j.over() {
            return Err("that job isn't finished".into());
        }
        std::fs::remove_file(self.dir.join(format!("{}.job", j.id))).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(self.dir.join(&j.file));
        self.all.lock().unwrap().retain(|x| !Arc::ptr_eq(x, &r));
        Ok(())
    }

    /// What is going on, for the tray, the mesh panel and the question before closing.
    pub fn summary(&self) -> Value {
        let on: Vec<Job> = self.list().into_iter().filter(Job::active).collect();
        let (sent, total, mined) = on.iter().fold((0, 0, 0), |a, j| (a.0 + j.offered, a.1 + j.txids.len(), a.2 + j.mined));
        json!({"active": on.len(), "sent": sent, "total": total, "mined": mined, "title": on.first().map(Job::title)})
    }

    /// A turn of every job. `done` hears of one that just finished.
    pub fn round(&self, net: &dyn Net, w: &Wallet, done: &dyn Fn(&Job)) {
        for r in self.runs() {
            let was = r.job().state;
            if let Err(e) = self.turn(&r, net, w, wallet::now()) {
                r.job.lock().unwrap().why = e;
            }
            let j = r.job();
            if was != j.state && matches!(j.state.as_str(), "confirmed" | "refused" | "failed") {
                done(&j);
            }
        }
    }
}

/// Between two rounds of the jobs.
pub const ROUND: Duration = Duration::from_secs(4);

/// How many of a job's transactions, in order, blocks hold by now. A piece in a block has every piece before it in one,
/// so each item is looked at from its end.
fn look(j: &Job, net: &dyn Net) -> usize {
    let mut at = j.mined;
    // (Of a long row of one-piece items, some at a time.)
    while at < j.offered && (j.row == 0 || at < j.mined + ROW) {
        let end = j.items.iter().map(|i| i.end).find(|e| *e > at).unwrap_or(j.txids.len()).min(j.offered);
        match net.mined(&j.chain, &j.txids[end - 1]) {
            Some(true) => {
                at = end;
                continue;
            }
            Some(false) => {}
            None => return at,
        }
        // Those before `lo` are in blocks, `hi` isn't.
        let (mut lo, mut hi) = (at, end - 1);
        while lo < hi {
            let m = (lo + hi) / 2;
            match net.mined(&j.chain, &j.txids[m]) {
                Some(true) => lo = m + 1,
                Some(false) => hi = m,
                None => return lo,
            }
        }
        return lo;
    }
    at
}

/// The coins `last` locked for `next` (which is never sent), back to `own`.
fn sweep(p: &ChainParams, key: &SecretKey, last: &[u8], next: &[u8], own: &[u8]) -> Result<Vec<u8>, String> {
    let per_kb = rate(p, 20_000);
    if taproot(p) {
        return ordtap::sweep(p, key, last, next, own, per_kb).map(|x| x.0);
    }
    let t = Tx::parse_with(last, &p.format).map_err(|e| e.to_string())?;
    let (r, drops) = ordwrite::redeem_of(p, next).ok_or("the next piece's lock can't be read")?;
    let lock = arcade_ledger::address::p2sh_script(&arcade_ledger::address::hash160(&r));
    let vout = t.outputs.iter().position(|o| o.script_pubkey == lock).ok_or("the last sent piece doesn't pay that lock")?;
    ordwrite::sweep_lock(p, key, OutPoint { txid: t.txid, vout: vout as u32 }, t.outputs[vout].value, &r, drops, own, per_kb, wallet::now() as u32).map(|x| x.0)
}

#[cfg(test)]
#[path = "inscribe_tests.rs"]
mod tests;
