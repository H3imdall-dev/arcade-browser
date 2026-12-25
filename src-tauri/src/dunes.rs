//! The dunes an address holds, when the linked arcade only borrows Dogecoin (it then answers explorer.address without
//! them). Dunes sit on coins: an arcade keeping the dunes index says which of the address's coins hold some
//! (explorer.dune_outpoints). Which ones: named by the coin's own transaction or those it came from (a mint, a
//! transfer, an etching; read and checked here). How much: that dune's list of coins (explorer.dune_holders), which is
//! in the coins' order, so one coin is found in a few questions.

use crate::rebuild::{self, Ask};
use arcade_chain::{Hash256, Tx};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Coins one explorer.dune_outpoints names, and one page of a dune's holders (the most an arcade gives).
const COINS: usize = 400;
const PAGE: usize = 500;
/// A dune's holders past this offset aren't given (dunes.rs MAX_OFFSET).
const FAR: usize = 10_000;
/// How far back a coin's transactions are read for the dunes they name, and how many in all.
const BACK: usize = 6;
const TXS: usize = 400;

/// A coin's place in a dune's list: its txid's own bytes (the hex reversed), then its output.
fn place(txid: &str, vout: u64) -> (Vec<u8>, u64) {
    let mut b = hex::decode(txid).unwrap_or_default();
    b.reverse();
    (b, vout)
}

struct Holders<'a> {
    ask: Ask<'a>,
    id: String,
    total: usize,
    pages: HashMap<usize, Vec<Value>>,
}

impl Holders<'_> {
    fn page(&mut self, n: usize) -> Result<&[Value], String> {
        if !self.pages.contains_key(&n) {
            let v = (self.ask)("explorer.dune_holders", json!({"id": self.id, "offset": n * PAGE, "n": PAGE}))?;
            self.total = v["total"].as_u64().unwrap_or(0) as usize;
            self.pages.insert(n, v["items"].as_array().cloned().unwrap_or_default());
        }
        Ok(&self.pages[&n])
    }

    /// What coin txid:vout holds of this dune; None: nothing. An error when its page is past what arcades give.
    fn of(&mut self, txid: &str, vout: u64) -> Result<Option<u128>, String> {
        let want = place(txid, vout);
        let at = |v: &Value| place(v["txid"].as_str().unwrap_or(""), v["vout"].as_u64().unwrap_or(0));
        self.page(0)?;
        let last = self.total.saturating_sub(1).min(FAR) / PAGE;
        let (mut lo, mut hi) = (0, last);
        while lo <= hi {
            let n = (lo + hi) / 2;
            let p = self.page(n)?;
            let (Some(a), Some(b)) = (p.first(), p.last()) else { return Ok(None) };
            if want < at(a) {
                if n == 0 {
                    return Ok(None);
                }
                hi = n - 1;
            } else if want > at(b) {
                if n == last && self.total > FAR + PAGE {
                    return Err("too many coins hold it".into());
                }
                lo = n + 1;
            } else {
                return Ok(p.iter().find(|v| at(v) == want).and_then(|v| v["amount"].as_str()?.parse().ok()));
            }
        }
        Ok(None)
    }
}

/// The dunes a transaction names: ids ("BLOCK:TX"), and the name of one it etched.
fn named(tx: &Tx) -> Vec<String> {
    let Some(s) = arcade_ledger::dunes::decode_json(tx) else { return Vec::new() };
    let ids = s["edicts"].as_array().into_iter().flatten().filter(|e| e["kind"] != "etched").filter_map(|e| e["id"].as_str());
    ids.chain(s["etching"]["name"].as_str()).map(String::from).collect()
}

/// What the coins in `coins` (an arcade's `coins` answer for one address) hold: {dunes: [{id, spaced_name, symbol,
/// divisibility, amount, coins}], unread: coins with dunes whose kind or amount couldn't be read,
/// on: {"txid:vout": {id: amount}}}.
pub fn held(ask: Ask, chain: &str, coins: &Value) -> Result<Value, String> {
    let mut all: Vec<String> = Vec::new();
    for l in ["confirmed", "unconfirmed", "held_back", "immature"] {
        for c in coins[l].as_array().into_iter().flatten() {
            if let (Some(t), Some(n)) = (c["txid"].as_str(), c["vout"].as_u64()) {
                let op = format!("{t}:{n}");
                if !all.contains(&op) {
                    all.push(op);
                }
            }
        }
    }
    let mut with: Vec<(String, u64)> = Vec::new();
    for part in all.chunks(COINS) {
        let v = ask("explorer.dune_outpoints", json!({"outpoints": part}))?;
        for op in v["held"].as_array().ok_or("an arcade answered without the coins")?.iter().filter_map(|o| o.as_str()) {
            if let Some((t, n)) = op.split_once(':').filter(|_| part.iter().any(|p| p == op)) {
                with.push((t.to_string(), n.parse().unwrap_or(0)));
            }
        }
    }
    // Each coin's transaction, and those before it.
    let mut txs: HashMap<Hash256, Tx> = HashMap::new();
    let firsts: Vec<Hash256> = with.iter().filter_map(|(t, _)| Hash256::from_hex(t).ok()).collect();
    let mut next: Vec<Hash256> = firsts.clone();
    for _ in 0..BACK {
        let mut new = HashSet::new();
        next.retain(|h| !txs.contains_key(h) && *h != Hash256::default() && new.insert(*h));
        next.truncate(TXS - txs.len());
        if next.is_empty() {
            break;
        }
        // (One that can't be had only means fewer dunes to look for.)
        let Ok(got) = rebuild::transactions(ask, chain, &next) else { break };
        next = got.iter().flat_map(|t| t.inputs.iter().map(|i| i.prevout.txid)).collect();
        txs.extend(got.into_iter().map(|t| (t.txid, t)));
    }
    let mut lists: HashMap<String, Option<Holders>> = HashMap::new();
    let mut about: HashMap<String, Value> = HashMap::new();
    let mut sums: BTreeMap<String, (u128, u32)> = BTreeMap::new();
    let mut unread = 0;
    let mut on: serde_json::Map<String, Value> = Default::default();
    for (t, n) in &with {
        // Back from the coin: its own transaction's dunes first.
        let mut line: Vec<Hash256> = Hash256::from_hex(t).ok().into_iter().collect();
        let (mut seen, mut names) = (HashSet::new(), Vec::new());
        let mut i = 0;
        while let Some(h) = line.get(i).copied() {
            i += 1;
            let Some(tx) = txs.get(&h).filter(|_| seen.insert(h)) else { continue };
            for d in named(tx) {
                if !names.contains(&d) {
                    names.push(d);
                }
            }
            line.extend(tx.inputs.iter().map(|i| i.prevout.txid));
        }
        let (mut found, mut missed) = (HashSet::new(), false);
        for d in names {
            if !lists.contains_key(&d) {
                let l = ask("explorer.dune", json!({"id": d})).ok().and_then(|v| {
                    let id = v["id"].as_str()?.to_string();
                    about.insert(id.clone(), v);
                    Some(Holders { ask, id, total: 0, pages: HashMap::new() })
                });
                lists.insert(d.clone(), l);
            }
            let Some(l) = lists.get_mut(&d).and_then(|l| l.as_mut()) else { continue };
            // (The same dune by its id and by its name: once.)
            if found.contains(&l.id) {
                continue;
            }
            match l.of(t, *n) {
                Ok(Some(a)) => {
                    let s = sums.entry(l.id.clone()).or_default();
                    s.0 = s.0.saturating_add(a);
                    s.1 += 1;
                    on.entry(format!("{t}:{n}")).or_insert_with(|| json!({}))[&l.id] = json!(a.to_string());
                    found.insert(l.id.clone());
                }
                Ok(None) => {}
                Err(_) => missed = true,
            }
        }
        if found.is_empty() || missed {
            unread += 1;
        }
    }
    let dunes: Vec<Value> = sums
        .into_iter()
        .map(|(id, (amount, coins))| {
            let a = &about[&id];
            json!({"id": id, "name": a["name"], "spaced_name": a["spaced_name"], "symbol": a["symbol"], "divisibility": a["divisibility"], "amount": amount.to_string(), "coins": coins})
        })
        .collect();
    Ok(json!({"dunes": dunes, "unread": unread, "on": on}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coin_is_found_in_a_long_list() {
        // 1,203 coins in the list's order: by the txid's own bytes.
        let txid = |i: u32| { let mut b = [0u8; 32]; b[..4].copy_from_slice(&(i * 2).to_be_bytes()); b.reverse(); hex::encode(b) };
        let all: Vec<Value> = (0..1203).map(|i| json!({"txid": txid(i), "vout": 1, "amount": i.to_string()})).collect();
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let ask = |_: &str, r: Value| {
            asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let at = r["offset"].as_u64().unwrap() as usize;
            Ok(json!({"total": all.len(), "items": all.iter().skip(at).take(PAGE).collect::<Vec<_>>()}))
        };
        let mut h = Holders { ask: &ask, id: "1:1".into(), total: 0, pages: HashMap::new() };
        for i in [0, 499, 500, 777, 1202] {
            assert_eq!(h.of(&txid(i), 1).unwrap(), Some(i as u128));
        }
        assert_eq!((h.of(&txid(700), 2).unwrap(), h.of(&txid(5000), 1).unwrap()), (None, None));
        assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), 3);
    }
}
