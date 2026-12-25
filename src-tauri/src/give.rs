//! Sending an inscription or dunes from this wallet, laid out and checked as Arcade does (arcaded ordsend.rs, dunesend.rs).
//!
//! - An inscription: the coin it sits on goes whole to the recipient as the first input and first output, clean coins pay
//!   the fee. Refused unless every arcade that can say puts it at the coin's start, alone.
//! - Dunes: output 0 the dunestone, output 1 this wallet (the pointer: whatever isn't sent comes back there), output 2 the
//!   recipient, the DOGE change last. Read back by the index's own parser and rules before it is shown.
//!
//! What is shown for approval is the signed transaction itself: approving sends exactly that one ([`Ready`]).

use crate::inscribe::{self, POSTAGE, SMALL};
use crate::mesh::{Mesh, Reply};
use crate::wallet::{self, Plan, Signer, Wallet};
use crate::{dunes as held, dunewrite, rebuild};
use arcade_chain::params::ChainParams;
use arcade_chain::{Hash256, OutPoint, Tx};
use arcade_ledger::{address, dunes};
use arcade_wallet::tx::{self, TxOutSpec, Utxo};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// An output under this much makes the Dogecoin family's fee this much more.
const SOFT_DUST: u64 = 1_000_000;
const RELAY: usize = 83;
const ASKED: usize = 3;
/// What was shown can be approved this long.
const KEEP: Duration = Duration::from_secs(600);

/// The transaction shown and waiting for a yes.
pub struct Ready {
    chain: String,
    plan: Plan,
    at: Instant,
}

#[cfg(test)]
thread_local!(static TEST_SWAP: std::cell::RefCell<Option<(Vec<u8>, Vec<u8>)>> = const { std::cell::RefCell::new(None) });

fn op_text(o: &OutPoint) -> String {
    format!("{}:{}", o.txid.to_hex(), o.vout)
}

fn op_read(s: &str) -> Option<OutPoint> {
    let (t, n) = s.split_once(':')?;
    Some(OutPoint { txid: Hash256::from_hex(t).ok()?, vout: n.split(':').next()?.parse().ok()? })
}

fn answers(mesh: &Mesh, chain: &str, cmd: &str, req: Value) -> Vec<Value> {
    let q = json!({"do": "x", "chain": chain, "cmd": cmd, "req": req});
    mesh.each(&q, &[], ASKED).into_iter().filter_map(|(_, r)| r.and_then(Reply::json).ok()).collect()
}

fn names(v: &Value, list: &str, coin: &str) -> bool {
    v[list].as_array().is_some_and(|l| l.iter().any(|x| x == coin))
}

/// Whether inscription `id` sits alone at the start of `coin`, by every arcade that can say; how many did.
fn sits(said: &[Value], coin: &str, id: &str) -> Result<usize, String> {
    let mut n = 0;
    for v in said {
        if names(v, "free", coin) {
            return Err("arcades don't agree on where that inscription is, so nothing was sent".into());
        }
        let Some(on) = v["on"][coin].as_array() else { continue };
        let Some(me) = on.iter().find(|e| e["id"] == id) else {
            return Err("arcades don't agree on where that inscription is, so nothing was sent".into());
        };
        if me["offset"].as_u64() != Some(0) {
            return Err("that inscription isn't at the start of its coin: sending it could hand over the wrong piece, so it isn't sent".into());
        }
        if on.len() > 1 {
            return Err(format!("that coin carries {} inscriptions: sending it would hand all of them over, so it isn't sent", on.len()));
        }
        n += 1;
    }
    if n == 0 { Err("no arcade could say where that inscription sits just now: nothing was sent. Try again in a minute".into()) } else { Ok(n) }
}

/// The coin of this wallet's address `s` that inscription `id` sits on, alone at its start by every arcade that can say
/// (hdplay.rs: a listing's offer spends exactly that coin). (the coin, how many arcades said so, the arcade's answer)
pub(crate) fn coin_of(w: &Wallet, mesh: &Mesh, s: &Signer, chain: &str, id: &str) -> Result<(Utxo, usize, Value), String> {
    let v = mesh.x(chain, "explorer.inscription", json!({"id": id}))?;
    if v["id"] != id {
        return Err("the arcade answered about another inscription: nothing was done".into());
    }
    let op = v["at"].as_str().and_then(op_read).ok_or("the arcade doesn't say which coin that inscription is on")?;
    let coins = w.settled(mesh, chain, &s.from)?;
    let coin = coins.iter().find(|u| u.outpoint == op).cloned().ok_or("that inscription isn't on this address now: it was sent already, or its last move is still waiting for a block")?;
    let at = op_text(&op);
    let sure = sits(&answers(mesh, chain, "explorer.ord_outpoints", json!({"outpoints": [at]})), &at, id)?;
    Ok((coin, sure, v))
}

/// Whether `coin` holds dunes: Some(yes or no), None when nobody could say.
fn has_dunes(said: &[Value], coin: &str) -> Option<bool> {
    if said.iter().any(|v| names(v, "held", coin)) {
        return Some(true);
    }
    said.iter().any(|v| names(v, "free", coin)).then_some(false)
}

/// Signs `outs` paid by `first` (spent whole, in order) and as many of `more` as it takes, biggest first; change back to the
/// wallet, last. (the transaction, its coins, its fee)
fn assemble(s: &Signer, first: Vec<Utxo>, mut more: Vec<Utxo>, mut outs: Vec<TxOutSpec>, per_kb: u64, dust: u64) -> Result<(Tx, Vec<Utxo>, u64), String> {
    let soft = if tx::per_started_kb(s.p) { outs.iter().filter(|o| o.value > 0 && o.value < SOFT_DUST).count() as u64 * SOFT_DUST } else { 0 };
    let bytes = outs.iter().map(|o| 9 + o.script.len()).sum::<usize>() + 44;
    let fee = |n: usize| tx::fee_for_size(s.p, (bytes + 148 * n) as u64, per_kb) + soft;
    let need: u64 = outs.iter().map(|o| o.value).sum();
    let mut ins = first;
    let mut have: u64 = ins.iter().map(|u| u.value).sum();
    more.retain(|u| !ins.iter().any(|f| f.outpoint == u.outpoint));
    more.sort_by(|a, b| b.value.cmp(&a.value));
    for c in more {
        if have >= need + fee(ins.len()) + dust {
            break;
        }
        have += c.value;
        ins.push(c);
    }
    #[cfg(test)]
    TEST_SWAP.with(|t| if let Some((from, to)) = &*t.borrow() { ins.iter_mut().filter(|u| u.script == *from).for_each(|u| u.script = to.clone()) });
    let f = fee(ins.len());
    if have < need + f {
        return Err(format!("there isn't enough {} free to pay the network fee of about {}", s.c.unit, wallet::fmt_amount(f)));
    }
    if have - need - f >= dust {
        outs.push(TxOutSpec { value: have - need - f, script: s.own.clone() });
    }
    let version = if s.p.format.segwit { 2 } else { 1 };
    let t = tx::sign_keyhash(s.p, version, &ins, &outs, &s.key, wallet::now() as u32)?;
    if !tx::verify_keyhash(s.p, &t, &ins) {
        return Err("the transaction built doesn't check out: nothing was sent".into());
    }
    let fee = have - outs.iter().map(|o| o.value).sum::<u64>();
    Ok((t, ins, fee))
}

/// Each coin is worth what the arcades' list says, by its own transaction (checked against its id): a coin said to be worth
/// less would go to the fee.
fn worth(mesh: &Mesh, chain: &str, ins: &[Utxo]) -> Result<(), String> {
    let mut ids: Vec<Hash256> = Vec::new();
    for u in ins {
        if !ids.contains(&u.outpoint.txid) {
            ids.push(u.outpoint.txid);
        }
    }
    let txs = rebuild::transactions(&|cmd, req| mesh.x(chain, cmd, req), chain, &ids).map_err(|e| format!("couldn't check your coins, so nothing was sent: {e}"))?;
    for u in ins {
        let o = txs.iter().find(|t| t.txid == u.outpoint.txid).and_then(|t| t.outputs.get(u.outpoint.vout as usize));
        if !o.is_some_and(|o| o.value == u.value && o.script_pubkey == u.script) {
            return Err("an arcade told one of your coins wrong, so nothing was sent. Try again in a minute".into());
        }
    }
    Ok(())
}

/// Why the dunes transaction built isn't what was asked: its outputs, and what the index's rules give each.
fn check_dunes(t: &Tx, stone: &[u8], own: &[u8], to: &[u8], id: u128, amount: u128, on: BTreeMap<u128, u128>) -> Result<(), String> {
    let bad = || "the transaction built doesn't do what was asked by the dunes rules: nothing was sent".to_string();
    let o = &t.outputs;
    let laid = (o.len() == 3 || o.len() == 4 && o[3].script_pubkey == own)
        && o[0].value == 0 && o[0].script_pubkey == stone
        && o[1].value == POSTAGE && o[1].script_pubkey == own
        && o[2].value == POSTAGE && o[2].script_pubkey == to;
    let s = dunes::Dunestone::from_tx(t).ok_or_else(bad)?;
    let r = dunes::apply(t, Some(&s), on, BTreeMap::new(), None);
    let stray = r.allocated.iter().enumerate().any(|(i, m)| !m.is_empty() && i != 1 && i != 2);
    if !laid || s.cenotaph || s.pointer != Some(1) || r.cenotaph || !r.burned.is_empty() || stray || r.allocated.get(2) != Some(&BTreeMap::from([(id, amount)])) {
        return Err(bad());
    }
    Ok(())
}

fn to_script(p: &ChainParams, name: &str, to: &str, own: &[u8]) -> Result<Vec<u8>, String> {
    let s = address::script_for_address(p, to.trim()).ok_or_else(|| format!("{to} is not a {name} address"))?;
    if s == own { Err("that is this wallet's own address".into()) } else { Ok(s) }
}

/// Builds and signs what `q` asks ({chain, from, to, what: "inscription" | "dunes", id, amount | all, both}) and keeps it for
/// [`send`]; what the sheet shows.
pub fn build(w: &Wallet, mesh: &Mesh, q: &Value) -> Result<(Ready, Value), String> {
    let s = w.signer(q["chain"].as_str().unwrap_or(""), q["from"].as_str().filter(|x| !x.is_empty()))?;
    build_as(&s, w, mesh, q, worth)
}

fn build_as(s: &Signer, w: &Wallet, mesh: &Mesh, q: &Value, check: impl Fn(&Mesh, &str, &[Utxo]) -> Result<(), String>) -> Result<(Ready, Value), String> {
    let f = |k: &str| q[k].as_str().map(str::trim).unwrap_or("");
    let (chain, id) = (f("chain"), f("id"));
    let to = to_script(s.p, s.c.name, f("to"), &s.own)?;
    let (per_kb, dust) = inscribe::fees(mesh, s.p)?;
    let coins = w.settled(mesh, chain, &s.from)?;
    let (t, ins, fee, mut shown) = match f("what") {
        "inscription" => {
            let v = mesh.x(chain, "explorer.inscription", json!({"id": id}))?;
            if v["id"] != id {
                return Err("the arcade answered about another inscription: nothing was sent".into());
            }
            let op = v["at"].as_str().and_then(op_read).ok_or("the arcade doesn't say which coin that inscription is on")?;
            let coin = coins.iter().find(|u| u.outpoint == op).cloned().ok_or("that inscription isn't on this address now: it was sent already, or its last move is still waiting for a block")?;
            let at = op_text(&op);
            let sure = sits(&answers(mesh, chain, "explorer.ord_outpoints", json!({"outpoints": [at]})), &at, id)?;
            let mut notes = Vec::new();
            if s.p.net == "doge" {
                match has_dunes(&answers(mesh, chain, "explorer.dune_outpoints", json!({"outpoints": [at]})), &at) {
                    Some(true) if q["both"] != true => return Err("that inscription's coin also holds dunes: they would go to the recipient with it".into()),
                    Some(true) => notes.push("The dunes on this inscription's coin go with it."),
                    Some(false) => {}
                    None => notes.push("No arcade could check this coin for dunes. If it holds any, they go with the inscription."),
                }
            }
            if sure < 2 {
                notes.push("Only one arcade could check where this inscription sits.");
            }
            let (more, _) = w.clean_coins(mesh, chain, &s.from, SMALL)?;
            let mut outs = vec![TxOutSpec { value: coin.value, script: to.clone() }];
            // A payment with it, second (hdplay.rs: an HDPlay item's market fee to its game's pay_to, in the same
            // transaction that moves the item, so the index knows which item it is for).
            let extra = match (q["pay_to"].as_str(), q["pay"].as_u64()) {
                (Some(a), Some(v)) if v > 0 => Some(TxOutSpec { value: v, script: address::script_for_address(s.p, a.trim()).ok_or("the payment's address isn't valid")? }),
                _ => None,
            };
            outs.extend(extra.clone());
            let (t, ins, fee) = assemble(&s, vec![coin.clone()], more, outs, per_kb, dust)?;
            if t.inputs[0].prevout != op || t.outputs[0].value != coin.value || t.outputs[0].script_pubkey != to {
                return Err("the transaction built doesn't carry the inscription first: nothing was sent".into());
            }
            if let Some(x) = &extra {
                if t.outputs.get(1).map(|o| (o.value, &o.script_pubkey)) != Some((x.value, &x.script)) {
                    return Err("the transaction built doesn't carry the payment second: nothing was sent".into());
                }
            }
            (t, ins, fee, json!({"what": format!("inscription #{}", v["n"].as_u64().map_or(id.into(), |n| n.to_string())), "notes": notes}))
        }
        "dunes" => {
            if s.p.key != "doge" {
                return Err("dunes are on Dogecoin".into());
            }
            let want = dunes::parse_id(id).ok_or("pick one of your dunes")?;
            let list: Vec<Value> = coins.iter().map(|u| json!({"txid": u.outpoint.txid.to_hex(), "vout": u.outpoint.vout})).collect();
            let v = held::held(&|cmd, req| mesh.x(chain, cmd, req), chain, &json!({"confirmed": list}))?;
            let about = v["dunes"].as_array().into_iter().flatten().find(|d| d["id"] == id).cloned().ok_or("none of that dune is in this wallet's confirmed coins")?;
            let div = about["divisibility"].as_u64().unwrap_or(0) as u8;
            // This dune's coins, the most first, without the ones that carry an inscription or couldn't be checked for one.
            let on = |u: &Utxo| -> BTreeMap<u128, u128> {
                v["on"][op_text(&u.outpoint)].as_object().into_iter().flatten().filter_map(|(d, n)| Some((dunes::parse_id(d)?, n.as_str()?.parse().ok()?))).collect()
            };
            let mut with: Vec<(Utxo, BTreeMap<u128, u128>)> = coins.iter().map(|u| (u.clone(), on(u))).filter(|(_, m)| m.contains_key(&want)).collect();
            let mut said = Vec::new();
            for part in with.chunks(400) {
                said.extend(answers(mesh, chain, "explorer.ord_outpoints", json!({"outpoints": part.iter().map(|(u, _)| op_text(&u.outpoint)).collect::<Vec<_>>()})));
            }
            let all = with.len();
            with.retain(|(u, _)| { let o = op_text(&u.outpoint); said.iter().any(|v| names(v, "free", &o)) && !said.iter().any(|v| names(v, "held", &o)) });
            let left = all - with.len();
            let kept = if left > 0 { format!(" ({left} of its coins stay out: they carry an inscription, or no arcade could check them for one)") } else { String::new() };
            with.sort_by_key(|(_, m)| std::cmp::Reverse(m[&want]));
            let have = with.iter().fold(0u128, |a, (_, m)| a.saturating_add(m[&want]));
            let amount = if q["all"] == true { have } else { dunewrite::units(f("amount"), div)? };
            let name = about["spaced_name"].as_str().unwrap_or(id).to_string();
            if amount == 0 {
                return Err(format!("type how much {name} to send{kept}"));
            }
            if amount > have {
                return Err(format!("{} {name} can be sent now{kept}", dunewrite::text(have, div)));
            }
            let (mut first, mut sum, mut brought) = (Vec::new(), 0u128, BTreeMap::new());
            for (u, m) in with {
                if sum >= amount {
                    break;
                }
                sum = sum.saturating_add(m[&want]);
                for (d, n) in m {
                    let e: &mut u128 = brought.entry(d).or_default();
                    *e = e.saturating_add(n);
                }
                first.push(u);
            }
            let stone = dunes::transfer_script(&[(want, amount, 2)], Some(1));
            if stone.len() > RELAY {
                return Err("this send's data is bigger than Dogecoin passes on".into());
            }
            let outs = vec![TxOutSpec { value: 0, script: stone.clone() }, TxOutSpec { value: POSTAGE, script: s.own.clone() }, TxOutSpec { value: POSTAGE, script: to.clone() }];
            let (more, _) = w.clean_coins(mesh, chain, &s.from, SMALL)?;
            let (t, ins, fee) = assemble(&s, first, more, outs, per_kb, dust)?;
            check_dunes(&t, &stone, &s.own, &to, want, amount, brought)?;
            let note = (left > 0).then(|| kept.trim().to_string());
            (t, ins, fee, json!({"what": format!("{} {name}", dunewrite::text(amount, div)), "notes": note.into_iter().collect::<Vec<_>>()}))
        }
        _ => return Err("send an inscription or dunes".into()),
    };
    check(mesh, chain, &ins)?;
    shown["to"] = json!(f("to"));
    shown["fee"] = json!(wallet::fmt_amount(fee));
    shown["unit"] = json!(s.c.unit);
    shown["txid"] = json!(t.txid.to_hex());
    Ok((Ready { chain: chain.into(), plan: s.plan(&t, &ins, fee), at: Instant::now() }, shown))
}

/// Sends what was shown, when it is the one approved.
pub fn send(w: &Wallet, mesh: &Mesh, ready: Option<Ready>, txid: &str) -> Result<Value, String> {
    let r = ready.filter(|r| r.plan.txid == txid && r.at.elapsed() < KEEP).ok_or("that took too long: press Send again")?;
    if w.locked() {
        return Err("the wallet is locked".into());
    }
    Ok(json!({"txid": w.send(mesh, &r.chain, &r.plan, Vec::new())?, "fee": r.plan.fee}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use secp256k1::{PublicKey, SecretKey, SECP256K1};

    fn signer() -> Signer {
        let c = wallet::chain("doge").unwrap();
        let key = SecretKey::from_slice(&[7; 32]).unwrap();
        let from = arcade_wallet::keys::p2pkh_address(&PublicKey::from_secret_key(SECP256K1, &key), c.p2pkh);
        Signer { c, p: c.p.unwrap(), own: address::script_for_address(c.p.unwrap(), &from).unwrap(), key, from }
    }
    fn coin(s: &Signer, n: u8, value: u64) -> Utxo {
        Utxo { outpoint: OutPoint { txid: Hash256::from_hex(&hex::encode([n; 32])).unwrap(), vout: 0 }, value, script: s.own.clone() }
    }
    fn other(s: &Signer) -> Vec<u8> {
        address::script_for_address(s.p, "DK7ZsNUvpn9WsVUQpLCphJg5MLpyMEs9jr").unwrap()
    }

    #[test]
    fn an_inscription_goes_only_when_every_arcade_puts_it_there_alone() {
        let on = |l: Value| json!({"on": {"c:0": l}, "held": ["c:0"], "free": []});
        let one = || on(json!([{"id": "a", "offset": 0}]));
        assert_eq!(sits(&[one(), json!({}), one()], "c:0", "a"), Ok(2));
        for bad in [vec![], vec![json!({})], vec![one(), json!({"free": ["c:0"]})], vec![on(json!([{"id": "b", "offset": 0}]))], vec![on(json!([{"id": "a", "offset": 9}]))], vec![on(json!([{"id": "a", "offset": 0}, {"id": "b", "offset": 5}]))]] {
            assert!(sits(&bad, "c:0", "a").is_err(), "{bad:?}");
        }
        assert_eq!(has_dunes(&[json!({"free": ["c:0"]}), json!({"held": ["c:0"]})], "c:0"), Some(true));
        assert_eq!((has_dunes(&[json!({"free": ["c:0"]})], "c:0"), has_dunes(&[json!({})], "c:0")), (Some(false), None));
    }

    #[test]
    fn an_inscriptions_coin_goes_whole_and_first() {
        let s = signer();
        let (t, ins, fee) = assemble(&s, vec![coin(&s, 1, 100_000)], vec![coin(&s, 2, 5_000_000), coin(&s, 3, 900_000_000)], vec![TxOutSpec { value: 100_000, script: other(&s) }], 1_000_000, 1_000_000).unwrap();
        assert_eq!((t.inputs.len(), t.inputs[0].prevout, ins[1].value), (2, coin(&s, 1, 0).outpoint, 900_000_000));
        assert_eq!((t.outputs[0].value, t.outputs[1].value, fee), (100_000, 898_000_000, 2_000_000));
        assert!(t.outputs[0].script_pubkey == other(&s) && t.outputs[1].script_pubkey == s.own);
        assert!(assemble(&s, vec![coin(&s, 1, 100_000)], vec![], vec![TxOutSpec { value: 100_000, script: other(&s) }], 1_000_000, 1_000_000).is_err());
    }

    #[test]
    fn dunes_sent_leave_the_rest_in_the_wallet() {
        let s = signer();
        let (a, b) = (dunes::parse_id("5:1").unwrap(), dunes::parse_id("9:2").unwrap());
        let stone = dunes::transfer_script(&[(a, 30, 2)], Some(1));
        let out = |v, sc: &Vec<u8>| TxOutSpec { value: v, script: sc.clone() };
        let (t, ..) = assemble(&s, vec![coin(&s, 1, 100_000)], vec![coin(&s, 2, 900_000_000)], vec![out(0, &stone), out(POSTAGE, &s.own), out(POSTAGE, &other(&s))], 1_000_000, 1_000_000).unwrap();
        let has = |n| BTreeMap::from([(a, n), (b, 4)]);
        assert_eq!(check_dunes(&t, &stone, &s.own, &other(&s), a, 30, has(100)), Ok(()));
        // Too few on the coins, another amount, another recipient.
        assert!(check_dunes(&t, &stone, &s.own, &other(&s), a, 30, has(20)).is_err());
        assert!(check_dunes(&t, &stone, &s.own, &other(&s), a, 31, has(100)).is_err());
        assert!(check_dunes(&t, &stone, &s.own, &s.own, a, 30, has(100)).is_err());
    }
}
