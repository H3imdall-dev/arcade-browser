//! Posts, replies, likes and tips on a coin's D:// feed (DogeFeed on Dogecoin, PepeFeed on Pepecoin …), from this wallet:
//! the same records Arcade writes (crates/arcaded/src/dproto.rs post and act).
//!
//! Each needs the stamp of a D:// registrar, and every arcade is one. The record is made and signed here; an arcade on
//! the mesh is asked for its stamp only (`stamp`, `act_stamp`) and is paid the feed's 0.1 coin for it. It can't change
//! what is said, who is paid or how much.

use crate::inscribe::{self, Item, Made, Plan, POSTAGE, SMALL};
use crate::mesh::Mesh;
use crate::wallet::{self, WChain, Wallet};
use arcade_chain::params::ChainParams;
use arcade_chain::{OutPoint, Tx};
use arcade_ledger::{address, dproto as dp};
use arcade_wallet::tx::{self, TxOutSpec, Utxo};
use arcade_wallet::{keys, ordwrite};
use secp256k1::{PublicKey, SecretKey, SECP256K1};
use serde_json::{json, Value};

/// The registrar's fee, what a reply or like costs in all, and the least its author is paid.
const FEE: u64 = 10_000_000;
const ONE: u64 = 100_000_000;
const LEAST: u64 = 1_000_000;
/// The Doge family's nodes want this much more for an output under it.
const SOFT_DUST: u64 = 1_000_000;
const CTYPE: &str = "application/json";

struct Feed {
    key: &'static str,
    app: &'static str,
    alg: &'static str,
    magic: &'static str,
}

const FEEDS: &[Feed] = &[
    Feed { key: "doge", app: "dogefeed", alg: "DOGE_ECDSA", magic: "Dogecoin Signed Message:\n" },
    Feed { key: "dgb", app: "digifeed", alg: "DGB_ECDSA", magic: "DigiByte Signed Message:\n" },
    Feed { key: "dgbtest", app: "digifeed", alg: "DGB_ECDSA", magic: "DigiByte Signed Message:\n" },
    Feed { key: "pep", app: "pepefeed", alg: "PEP_ECDSA", magic: keys::PEPECOIN_MAGIC },
    Feed { key: "peptest", app: "pepefeed", alg: "PEP_ECDSA", magic: keys::PEPECOIN_MAGIC },
    Feed { key: "flop", app: "flopfeed", alg: "FLOP_ECDSA", magic: "Flopcoin Signed Message:\n" },
    Feed { key: "wjk", app: "wojakfeed", alg: "WJK_ECDSA", magic: "Wojakcoin Signed Message:\n" },
    Feed { key: "shic", app: "shibafeed", alg: "SHIC_ECDSA", magic: "Shibacoin Signed Message:\n" },
];

fn feed(c: &WChain) -> Result<(&'static Feed, &'static ChainParams), String> {
    let f = FEEDS.iter().find(|f| f.key == c.key).ok_or_else(|| format!("{} has no feed", c.name))?;
    Ok((f, c.p.ok_or("not a chain the browser sends on")?))
}

/// RFC 8785 for the records D:// signs: keys sorted, no spaces.
fn jcs(v: &Value) -> String {
    match v {
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            format!("{{{}}}", keys.iter().map(|k| format!("{}:{}", json!(k), jcs(&o[*k]))).collect::<Vec<_>>().join(","))
        }
        Value::Array(a) => format!("[{}]", a.iter().map(jcs).collect::<Vec<_>>().join(",")),
        v => v.to_string(),
    }
}

/// What the author signs.
fn signed_string(rec: &Value) -> String {
    let mut r = rec.clone();
    if let Some(o) = r.as_object_mut() {
        o.remove("att");
        if let Some(a) = o.get_mut("aip").and_then(|a| a.as_object_mut()) {
            a.remove("sig");
        }
    }
    format!("D://:v1:{}", jcs(&r))
}

fn script(p: &ChainParams, a: &str) -> Result<Vec<u8>, String> {
    address::script_for_address(p, a.trim()).ok_or_else(|| format!("{a} is not a {} address", p.name))
}

/// Asks the linked arcade for its stamp.
fn stamped(mesh: &Mesh, ask: Value) -> Result<Value, String> {
    mesh.ask(ask, Vec::new()).and_then(|r| r.json()).map_err(|e| {
        if e.contains("unknown question") {
            "the arcades on the mesh can't stamp a browser's posts yet: that comes with an Arcade update. Nothing was sent".into()
        } else {
            e
        }
    })
}

/// Who wrote post `id`: every arcade asked that knows must name the same address.
fn author_of(mesh: &Mesh, c: &WChain, id: &str) -> Result<String, String> {
    let ask = json!({"do": "x", "chain": c.key, "cmd": "explorer.dogefeed_inscription", "req": {"id": id}});
    let all = mesh.each(&ask, &[], 3);
    let mut names: Vec<String> = all.into_iter().filter_map(|(_, r)| r.and_then(|r| r.json()).ok()).filter_map(|v| v["author"].as_str().map(String::from)).collect();
    names.dedup();
    match names.as_slice() {
        [] => Err("that post isn't found on the mesh".into()),
        [a] => Ok(a.clone()),
        _ => Err("arcades name different authors for that post, so nobody is paid and nothing was sent".into()),
    }
}

struct Ready {
    p: &'static ChainParams,
    key: SecretKey,
    from: String,
    own: Vec<u8>,
    coins: Vec<Utxo>,
    checked: usize,
    per_kb: u64,
    dust: u64,
}

fn ready(w: &Wallet, mesh: &Mesh, c: &WChain, p: &'static ChainParams) -> Result<Ready, String> {
    let from = w.address(c.key)?;
    let (per_kb, dust) = inscribe::fees(mesh, p)?;
    let (coins, checked) = w.clean_coins(mesh, c.key, &from, SMALL)?;
    if coins.is_empty() {
        return Err(format!("no {} free to spend at {from}", c.unit));
    }
    Ok(Ready { p, key: w.key(c)?, own: script(p, &from)?, from, coins, checked, per_kb, dust })
}

impl Ready {
    /// A payment of `outs` from the wallet's coins, change back to it, and what its network takes.
    fn pay(&self, outs: Vec<TxOutSpec>, coins: &[Utxo]) -> Result<(Vec<Utxo>, Tx, u64), String> {
        let pk = PublicKey::from_secret_key(SECP256K1, &self.key);
        let (chosen, outs) = tx::plan_spend(self.p, outs, &pk, coins, self.per_kb, self.dust).map_err(|e| e.to_string())?;
        let t = tx::sign_p2pkh(self.p, &chosen, &outs, &self.key, wallet::now() as u32);
        let fee = chosen.iter().map(|u| u.value).sum::<u64>() - outs.iter().map(|o| o.value).sum::<u64>();
        Ok((chosen, t, fee))
    }
}

/// A post's record, or a comment's on `reply`, signed by its author.
fn record(f: &Feed, key: &SecretKey, from: &str, text: &str, tags: &[String], reply: Option<&str>, ts: u64) -> Value {
    let mut map = json!({"app": f.app, "type": if reply.is_some() { "comment" } else { "post" }, "ts": ts});
    if let Some(r) = reply {
        map["reply"] = json!(r);
    }
    if !tags.is_empty() {
        map["tags"] = json!(tags);
    }
    let mut rec = json!({"p": "D://", "v": 1, "b": {"mime": "text/markdown", "text": text}, "map": map, "aip": {"alg": f.alg, "addr": from}});
    rec["aip"]["sig"] = json!(keys::signmessage(key, f.magic, &signed_string(&rec)));
    rec
}

/// A stamped record's two transactions.
struct Written {
    commit: Tx,
    reveal: Vec<u8>,
    spent: Vec<Utxo>,
    /// What leaves the wallet (the inscription's own coin too), and what of it the author replied to gets.
    cost: u64,
    paid: u64,
}

/// Commit and reveal: the inscription to its author, the registrar's fee, and for a reply what is left of one coin to
/// `payee`.
fn write(r: &Ready, body: &str, fee_to: Vec<u8>, payee: Option<Vec<u8>>) -> Result<Written, String> {
    let pk = PublicKey::from_secret_key(SECP256K1, &r.key);
    let mut outs = vec![(POSTAGE, r.own.clone()), (FEE, fee_to)];
    if let Some(s) = payee {
        outs.push((ONE - FEE - POSTAGE, s));
    }
    let reveal_fee = |outs: &[(u64, Vec<u8>)]| {
        tx::fee_for_size(r.p, ordwrite::chunked_reveal_size(CTYPE, body.as_bytes(), outs) as u64, r.per_kb) + outs.iter().filter(|o| o.0 < SOFT_DUST).count() as u64 * SOFT_DUST
    };
    let lock = ordwrite::chunked_lock(&pk, CTYPE, body.as_bytes());
    let commit = |outs: &[(u64, Vec<u8>)]| r.pay(vec![TxOutSpec { value: outs.iter().map(|o| o.0).sum::<u64>() + reveal_fee(outs), script: lock.clone() }], &r.coins);
    let mut made = commit(&outs)?;
    if outs.len() > 2 {
        outs[2].0 = ONE.saturating_sub(FEE + POSTAGE + reveal_fee(&outs) + made.2);
        if outs[2].0 < LEAST {
            return Err("the network fees leave nothing for the author".into());
        }
        made = commit(&outs)?;
    }
    let (spent, commit, fee) = made;
    let vout = commit.outputs.iter().position(|o| o.script_pubkey == lock).ok_or("the commit doesn't pay the lock")?;
    let at = OutPoint { txid: commit.txid, vout: vout as u32 };
    let reveal = ordwrite::reveal_chunked(r.p, &r.key, at, CTYPE, body.as_bytes(), outs.clone(), wallet::now() as u32)?;
    Ok(Written { cost: fee + commit.outputs[vout].value, paid: outs.get(2).map_or(0, |o| o.0), commit, reveal, spent })
}

/// A post ({text, tags}), or a reply ({reply: id}): built, stamped and signed, with what the approval sheet shows.
pub fn post(w: &Wallet, mesh: &Mesh, c: &WChain, p: &Value) -> Result<(Plan, Value), String> {
    let (f, params) = feed(c)?;
    let text = p["text"].as_str().unwrap_or("").trim();
    if text.is_empty() {
        return Err("write something first".into());
    }
    let tags: Vec<String> = p["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).map(|t| t.trim().trim_start_matches('#').to_string()).filter(|t| !t.is_empty()).collect();
    if tags.len() > 10 || tags.iter().any(|t| t.len() > 50) {
        return Err("at most 10 tags, of 50 characters".into());
    }
    let reply = p["reply"].as_str().map(|r| r.trim().to_lowercase()).filter(|r| !r.is_empty());
    if reply.as_ref().is_some_and(|r| dp::parse_iid(r).is_none()) {
        return Err("that isn't a post's id".into());
    }
    let r = ready(w, mesh, c, params)?;
    let to = reply.as_ref().map(|id| author_of(mesh, c, id)).transpose()?;
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let mut rec = record(f, &r.key, &r.from, text, &tags, reply.as_deref(), ms);
    let s = stamped(mesh, json!({"do": "stamp", "chain": c.key, "record": rec}))?;
    // Only its stamp is taken from the answer, never the record.
    let (kid, sig) = (s["att"]["kid"].as_str().unwrap_or(""), s["att"]["sig"].as_str().unwrap_or(""));
    if kid.is_empty() || kid.len() > 64 || sig.is_empty() || sig.len() > 120 {
        return Err("the arcade's stamp can't be read".into());
    }
    rec["att"] = json!({"kid": kid, "sig": sig});
    let body = jcs(&rec);
    let long = "that is too long for one post: make it shorter";
    if body.len() > dp::MAX_BODY {
        return Err(long.into());
    }
    let fee_to = script(r.p, s["fee_address"].as_str().unwrap_or(""))?;
    let payee = to.as_deref().map(|a| script(r.p, a)).transpose()?;
    let x = write(&r, &body, fee_to, payee).map_err(|e| if e.contains("too long") { long.into() } else { e })?;
    let txid = Tx::parse_with(&x.reveal, &r.p.format).map_err(|e| e.to_string())?.txid;
    let what = if reply.is_some() { "Reply" } else { "Post" };
    let item = Item {
        name: format!("{what}: {}", text.chars().take(60).collect::<String>()),
        ctype: CTYPE.into(),
        bytes: body.len(),
        kind: "post".into(),
        text: Some(text.into()),
        id: format!("{}i0", txid.to_hex()),
        end: 2,
        ..Default::default()
    };
    let mut extra = vec![json!(["To the arcade that stamps it", wallet::fmt_amount(FEE)])];
    if let Some(a) = &to {
        extra.push(json!([format!("To who you reply to, {a}"), wallet::fmt_amount(x.paid)]));
    }
    let made = Made {
        to: r.from.clone(),
        from: r.from,
        items: vec![item],
        row: 0,
        txids: vec![x.commit.txid.to_hex(), txid.to_hex()],
        raws: vec![x.commit.raw.clone(), x.reveal],
        spends: x.spent.iter().map(|u| u.outpoint).collect(),
        lands: vec![OutPoint { txid, vout: 0 }],
        fee: x.cost - POSTAGE,
        postage: POSTAGE,
        checked: r.checked,
    };
    let shown = sheet(c, what, text, &extra, x.cost - POSTAGE - FEE - x.paid, &made);
    Ok((Plan::of(c, made), shown))
}

fn sheet(c: &WChain, what: &str, text: &str, extra: &[Value], network: u64, m: &Made) -> Value {
    json!({"chain": c.key, "name": c.name, "unit": c.unit, "test": c.test, "act": what, "items": [{"name": what, "text": text, "bytes": m.items[0].bytes, "type": ""}], "own": true, "extra": extra,
           "fee": wallet::fmt_amount(network), "postage": (m.postage > 0).then(|| wallet::fmt_amount(m.postage)), "total": wallet::fmt_amount(m.fee + m.postage), "transactions": m.txids.len(), "checked": m.checked})
}

/// A like (one coin in all) or a tip ({amount}: 90% to the author, 10% to the registrar) on post `target`.
pub fn act(w: &Wallet, mesh: &Mesh, c: &WChain, p: &Value) -> Result<(Plan, Value), String> {
    let (_, params) = feed(c)?;
    let (op, name, label) = match p["op"].as_str() {
        Some("like") => (1u8, "like", "Like"),
        Some("tip") => (4, "tip", "Tip"),
        _ => return Err("like or tip".into()),
    };
    let target = p["target"].as_str().unwrap_or("").trim().to_lowercase();
    let (id, index) = dp::parse_iid(&target).ok_or("that isn't a post's id")?;
    let t11 = dp::post_target(&id, index);
    let (mut paid, fee) = if op == 4 {
        let k = wallet::parse_amount(p["amount"].as_str().unwrap_or(""))?;
        if k < ONE / 10 {
            return Err(format!("a tip is at least 0.1 {}", c.unit));
        }
        (k / 10 * 9, k / 10)
    } else {
        (ONE - FEE, FEE)
    };
    let r = ready(w, mesh, c, params)?;
    let to = author_of(mesh, c, &target)?;
    let to_script = script(r.p, &to)?;
    let outs = |paid: u64, fee_to: &[u8], data: &[u8]| vec![TxOutSpec { value: paid, script: to_script.clone() }, TxOutSpec { value: fee, script: fee_to.to_vec() }, TxOutSpec { value: 0, script: tx::op_return(data) }];
    // First which coins (every size is known), then the stamp over exactly those, then the transaction.
    let (used, _, net) = r.pay(outs(paid, &r.own, &[0; 80]), &r.coins)?;
    if op == 1 {
        paid = (ONE - FEE).saturating_sub(net);
        if paid < LEAST {
            return Err("the network fee leaves nothing for the author".into());
        }
    }
    let inputs: Vec<Value> = used.iter().map(|u| json!({"txid": u.outpoint.txid.to_hex(), "vout": u.outpoint.vout})).collect();
    let s = stamped(mesh, json!({"do": "act_stamp", "chain": c.key, "op": name, "target": target, "inputs": inputs, "recipient": {"address": to, "value": paid}, "fee": {"value": fee}}))?;
    let data = hex::decode(s["data"].as_str().unwrap_or("")).unwrap_or_default();
    if data.len() != 80 || data[..4] != *dp::TAG || data[4] != 0x10 | op || data[5..16] != t11 {
        return Err("the arcade's stamp isn't for this".into());
    }
    let fee_to = script(r.p, s["fee_address"].as_str().unwrap_or(""))?;
    let (again, t, net) = r.pay(outs(paid, &fee_to, &data), &used)?;
    if again.iter().map(|u| u.outpoint).ne(used.iter().map(|u| u.outpoint)) {
        return Err("the coins changed while building: try again".into());
    }
    let extra = [json!([format!("To the author, {to}"), wallet::fmt_amount(paid)]), json!(["To the arcade that stamps it", wallet::fmt_amount(fee)])];
    let made = Made {
        to: r.from.clone(),
        from: r.from,
        row: 0,
        items: vec![Item { name: format!("{label} on {}", &target[..12]), bytes: t.raw.len(), kind: "act".into(), end: 1, ..Default::default() }],
        txids: vec![t.txid.to_hex()],
        raws: vec![t.raw.clone()],
        spends: used.iter().map(|u| u.outpoint).collect(),
        lands: Vec::new(),
        fee: paid + fee + net,
        postage: 0,
        checked: r.checked,
    };
    let shown = sheet(c, label, &format!("{label} on {target}"), &extra, net, &made);
    Ok((Plan::of(c, made), shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On every feed: the record's signature checks as arcades check it, and the two transactions carry it whole, pay the
    /// registrar, and cost one coin in all for a reply.
    #[test]
    fn a_post_and_a_reply_read_back() {
        for f in FEEDS {
            let c = wallet::chain(f.key).unwrap();
            let p = c.p.unwrap();
            let w = Wallet::default();
            w.unlock(&wallet::check_words("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about", false).unwrap()).unwrap();
            let (key, from) = (w.key(c).unwrap(), w.address(f.key).unwrap());
            let own = script(p, &from).unwrap();
            let coins = vec![Utxo { outpoint: OutPoint { txid: arcade_chain::Hash256([7; 32]), vout: 1 }, value: 500_000_000, script: own.clone() }];
            let r = Ready { p, key, from: from.clone(), own: own.clone(), coins, checked: 2, per_kb: inscribe::rate(p, 1_000_000), dust: inscribe::dust(p) };
            for reply in [None, Some(format!("{}i0", "ab".repeat(32)))] {
                let mut rec = record(f, &key, &from, "hello \"frogs\" ✓", &["gm".into()], reply.as_deref(), 1_800_000_000_000);
                assert!(keys::verifymessage(&from, rec["aip"]["sig"].as_str().unwrap(), f.magic, &signed_string(&rec)), "{}", f.key);
                rec["att"] = json!({"kid": "arc-0123456789abcdef0123", "sig": "A".repeat(88)});
                let body = jcs(&rec);
                let (reg, author) = (address::p2pkh_script(&[9; 20]), address::p2pkh_script(&[8; 20]));
                let x = write(&r, &body, reg.clone(), reply.as_ref().map(|_| author.clone())).unwrap();
                let t = Tx::parse_with(&x.reveal, &p.format).unwrap();
                let (ct, got) = dp::envelope_body(&t.inputs[0].script_sig).unwrap();
                assert_eq!((ct.as_slice(), got.as_slice()), (CTYPE.as_bytes(), body.as_bytes()), "{}", f.key);
                assert_eq!(dp::record_of(&ct, &got).unwrap(), rec);
                assert_eq!((t.outputs[0].value, &t.outputs[0].script_pubkey), (POSTAGE, &own));
                assert_eq!((t.outputs[1].value, &t.outputs[1].script_pubkey), (FEE, &reg));
                assert!(t.inputs[0].prevout.txid == x.commit.txid && x.spent.len() == 1);
                let change: u64 = x.commit.outputs.iter().filter(|o| o.script_pubkey == own).map(|o| o.value).sum();
                assert_eq!(500_000_000 - change, x.cost);
                if reply.is_some() {
                    assert_eq!((t.outputs[2].value, &t.outputs[2].script_pubkey), (x.paid, &author));
                    assert!(x.paid >= LEAST && x.cost <= ONE + 1_000_000, "{}: {} {}", f.key, x.paid, x.cost);
                }
            }
        }
    }
}
