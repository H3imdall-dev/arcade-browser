//! Etching and minting dunes on Dogecoin from this wallet, as Arcade does (crates/arcaded/src/dunemint.rs, docs/DUNES.md).
//!
//! An etching is one transaction: output 0 the dunestone, output 1 this wallet's own address (it gets the premine), the
//! change last. A mint is one transaction each: the dunestone claims the mint amount to output 1. Several mints go as a
//! split first, one coin per mint, then every mint once a block holds it, each spending its own coin.
//!
//! What is built is read back by the index's own parser and its effect worked out by the index's own rules before it is
//! shown for approval. The arcades are only asked what is taken, open and left.

use crate::inscribe::{self, Item, Made, Plan, POSTAGE, SMALL};
use crate::mesh::Mesh;
use crate::wallet::{self, WChain, Wallet};
use arcade_chain::params::ChainParams;
use arcade_chain::{OutPoint, Tx};
use arcade_ledger::{address, dunes};
use arcade_wallet::tx::{self, TxOutSpec, Utxo};
use secp256k1::{PublicKey, SecretKey, SECP256K1};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const CHAIN: &str = "doge";
/// The most mints in one job.
pub const MOST: u64 = 200;
/// The biggest OP_RETURN script Dogecoin's nodes relay.
const RELAY: usize = 83;
/// An output under this much makes the fee its nodes ask this much more.
const SOFT_DUST: u64 = 1_000_000;

fn doge() -> Result<(&'static WChain, &'static ChainParams), String> {
    let c = wallet::chain(CHAIN).ok_or("no Dogecoin")?;
    Ok((c, c.p.ok_or("no Dogecoin")?))
}

fn read(mesh: &Mesh, cmd: &str, req: Value) -> Result<Value, String> {
    mesh.x(CHAIN, cmd, req)
}

// ---------------------------------------------------------------- amounts

/// An amount typed in a dune's decimals, in its base units.
pub(crate) fn units(s: &str, div: u8) -> Result<u128, String> {
    let s = s.trim();
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    if int.is_empty() && frac.is_empty() || !digits(int) || !digits(frac) {
        return Err(format!("{s} is not an amount"));
    }
    let frac = frac.trim_end_matches('0');
    if frac.len() > div as usize {
        return Err(format!("{s} has more decimals than this dune's {div}"));
    }
    let big = || format!("{s} is too big");
    let i: u128 = if int.is_empty() { 0 } else { int.parse().map_err(|_| big())? };
    let f: u128 = if frac.is_empty() { 0 } else { frac.parse::<u128>().map_err(|_| big())? * 10u128.pow((div as usize - frac.len()) as u32) };
    i.checked_mul(10u128.pow(div as u32)).and_then(|x| x.checked_add(f)).ok_or_else(big)
}

pub(crate) fn text(n: u128, div: u8) -> String {
    let scale = 10u128.pow(div as u32);
    let frac = if div == 0 { String::new() } else { format!("{:0w$}", n % scale, w = div as usize) };
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() { (n / scale).to_string() } else { format!("{}.{frac}", n / scale) }
}

fn field(p: &Value, k: &str) -> Option<String> {
    p[k].as_str().map(str::trim).filter(|x| !x.is_empty()).map(String::from).or_else(|| p[k].as_u64().map(|n| n.to_string()))
}

fn whole(p: &Value, k: &str, name: &str) -> Result<Option<u64>, String> {
    field(p, k).map(|x| x.parse::<u64>().map_err(|_| format!("{name}: {x} is not a whole number"))).transpose()
}

// ---------------------------------------------------------------- the name

/// Why a dune of this name can't be etched at `height` (by the rules alone; whether it is taken is asked).
fn too_short(v: u128, height: u32) -> Option<String> {
    let min = dunes::minimum_at(height);
    if v < min {
        let m = dunes::dune_name(min);
        return Some(format!("too short: names of {} letters or more can be etched now, and {}-letter names from {m} on", m.len() + 1, m.len()));
    }
    (v >= dunes::RESERVED).then(|| "that name is in the range given out to unnamed dunes".into())
}

/// Whether a dune named `name` (letters only) is there already, by every arcade asked that can say.
fn taken(mesh: &Mesh, name: &str, most: usize) -> Result<bool, String> {
    let ask = json!({"do": "x", "chain": CHAIN, "cmd": "explorer.dune", "req": {"name": name}});
    let (mut free, mut why) = (false, "no arcade answered".to_string());
    let answers = if most > 1 { mesh.each(&ask, &[], most).into_iter().map(|(_, r)| r.and_then(|r| r.json())).collect() } else { vec![mesh.ask(ask, Vec::new()).and_then(|r| r.json())] };
    for r in answers {
        match r {
            Ok(v) if v["id"].is_string() => return Ok(true),
            Err(e) if e.contains("no dune") => free = true,
            Ok(_) => {}
            Err(e) => why = e,
        }
    }
    if free { Ok(false) } else { Err(format!("couldn't check that the name is free: {why}")) }
}

fn tip(mesh: &Mesh) -> Result<u32, String> {
    read(mesh, "explorer.dunes", json!({"n": 1}))?["tip"].as_u64().map(|t| t as u32).ok_or_else(|| "the arcade doesn't say which block Dogecoin is at".into())
}

/// {spaced_name, ok, why}: whether this name can be etched in the next block.
pub fn name_check(mesh: &Mesh, raw: &str) -> Result<Value, String> {
    let (v, sp) = match dunes::etch_name(raw) {
        Ok(x) => x,
        Err(why) => return Ok(json!({"spaced_name": raw, "ok": false, "why": why})),
    };
    let spaced = dunes::spaced_name(v, sp);
    let why = match too_short(v, tip(mesh)? + 1) {
        Some(w) => Some(w),
        None => taken(mesh, &dunes::dune_name(v), 1)?.then(|| "taken: a dune with this name is there already".to_string()),
    };
    Ok(json!({"spaced_name": spaced, "ok": why.is_none(), "why": why}))
}

// ---------------------------------------------------------------- building

/// What a transaction to `outs` pays on top of them for its small outputs.
fn soft(outs: &[TxOutSpec]) -> u64 {
    outs.iter().filter(|o| o.value > 0 && o.value < SOFT_DUST).count() as u64 * SOFT_DUST
}

struct Ready {
    p: &'static ChainParams,
    key: SecretKey,
    pk: PublicKey,
    from: String,
    own: Vec<u8>,
    coins: Vec<Utxo>,
    checked: usize,
    per_kb: u64,
    dust: u64,
}

fn ready(w: &Wallet, mesh: &Mesh) -> Result<Ready, String> {
    let (c, p) = doge()?;
    let from = w.address(c.key)?;
    let (per_kb, dust) = inscribe::fees(mesh, p)?;
    let (coins, checked) = w.clean_coins(mesh, c.key, &from, SMALL)?;
    if coins.is_empty() {
        return Err(format!("no DOGE free to spend at {from}"));
    }
    let key = w.key(c)?;
    Ok(Ready { p, pk: PublicKey::from_secret_key(SECP256K1, &key), key, own: address::script_for_address(p, &from).ok_or("a bad address")?, from, coins, checked, per_kb, dust })
}

impl Ready {
    /// A transaction of `outs` from the wallet's coins, change back to it last: (the coins spent, it, its fee).
    fn pay(&self, outs: Vec<TxOutSpec>) -> Result<(Vec<Utxo>, Tx, u64), String> {
        let more = soft(&outs);
        let (chosen, outs) = wallet::spend(self.p, outs, &self.pk, &self.coins, self.per_kb, self.dust, more)?;
        let t = tx::sign_p2pkh(self.p, &chosen, &outs, &self.key, wallet::now() as u32);
        let fee = chosen.iter().map(|u| u.value).sum::<u64>() - outs.iter().map(|o| o.value).sum::<u64>();
        Ok((chosen, t, fee))
    }
}

/// What one mint's own transaction pays the network: one coin in, the dunestone and the recipient out, no change.
fn mint_fee(p: &ChainParams, stone: usize, to: usize, per_kb: u64) -> u64 {
    tx::fee_for_size(p, tx::estimate_size(1, &[stone, to]) as u64, per_kb) + SOFT_DUST
}

/// Output 0 is `stone`, output 1 pays `to` the postage, and a third can only be this wallet's change.
fn laid_out(t: &Tx, stone: &[u8], to: &[u8], own: &[u8]) -> bool {
    let o = &t.outputs;
    (o.len() == 2 || o.len() == 3 && o[2].script_pubkey == own) && o[0].value == 0 && o[0].script_pubkey == stone && o[1].value == POSTAGE && o[1].script_pubkey == to
}

// ---------------------------------------------------------------- etching

struct Asked {
    e: dunes::Etching,
    spaced: String,
    name: String,
    stone: Vec<u8>,
    div: u8,
    premine: u128,
    limit: u128,
    cap: u128,
}

/// The etching asked for ({name, symbol, divisibility, premine, open, amount, cap, height_start, height_end, offset_start,
/// offset_end}), checked as Arcade checks it.
fn asked(p: &Value) -> Result<Asked, String> {
    let (v, sp) = dunes::etch_name(p["name"].as_str().unwrap_or(""))?;
    let symbol = field(p, "symbol").map(|x| {
        // (An emoji's variation selector isn't a character of its own.)
        let mut it = x.chars().filter(|c| *c != '\u{FE0F}');
        match (it.next(), it.next()) {
            (Some(c), None) => Ok(c),
            _ => Err("the symbol is one character: an emoji or a letter".to_string()),
        }
    });
    let symbol = symbol.transpose()?;
    let div = whole(p, "divisibility", "Decimals")?.unwrap_or(0);
    if div > dunes::MAX_DIVISIBILITY as u64 {
        return Err(format!("decimals go from 0 to {}", dunes::MAX_DIVISIBILITY));
    }
    let div = div as u8;
    let premine = field(p, "premine").map(|x| units(&x, div)).transpose()?.unwrap_or(0);
    let open = p["open"] != json!(false);
    let (mut limit, mut cap, mut terms) = (0, 0, None);
    if open {
        limit = field(p, "amount").map(|x| units(&x, div)).transpose()?.unwrap_or(0);
        cap = whole(p, "cap", "Number of mints")?.unwrap_or(0) as u128;
        if limit == 0 || cap == 0 {
            return Err("type the amount per mint and the number of mints".into());
        }
        if limit > dunes::MAX_LIMIT {
            return Err(format!("the amount per mint is too big: at most {} with {div} decimals", text(dunes::MAX_LIMIT, div)));
        }
        let w = |k, n| whole(p, k, n);
        let (height, offset) = ((w("height_start", "Opens at block")?, w("height_end", "Closes at block")?), (w("offset_start", "Opens after")?, w("offset_end", "Closes after")?));
        if [height, offset].iter().any(|x| matches!(x, (Some(a), Some(b)) if b <= a)) {
            return Err("minting must close after it opens".into());
        }
        terms = Some(dunes::Terms { cap: Some(cap), limit: Some(limit), height, offset });
    } else if premine == 0 {
        return Err("with minting closed and no premine the dune would never have any supply".into());
    }
    if cap.checked_mul(limit).and_then(|x| x.checked_add(premine)).is_none() {
        return Err("that is more than a dune can hold: lower the premine, the amount or the number of mints".into());
    }
    let e = dunes::Etching { divisibility: (div > 0).then_some(div), dune: Some(v), spacers: (sp > 0).then_some(sp), symbol, terms, premine: (premine > 0).then_some(premine), turbo: false };
    let stone = dunes::etch_script(&e);
    if stone.len() > RELAY {
        return Err(format!("this etching's data is {} bytes and Dogecoin passes on at most {RELAY}: shorten the name, or leave out when minting opens or closes", stone.len()));
    }
    Ok(Asked { e, spaced: dunes::spaced_name(v, sp), name: dunes::dune_name(v), stone, div, premine, limit, cap })
}

/// Why the etching built isn't the one asked for, read back by the index's own parser.
fn check_etch(t: &Tx, a: &Asked, dest: &[u8], own: &[u8]) -> Result<(), String> {
    let bad = || "the etching built doesn't read back as what was asked: nothing was sent".to_string();
    let s = dunes::Dunestone::from_tx(t).ok_or_else(bad)?;
    let got = s.etching.ok_or_else(bad)?;
    let premine: u128 = s.edicts.iter().filter(|e| e.id == 0 && e.output == 1).map(|e| e.amount).sum();
    let same = dunes::etch_script(&got) == a.stone && got.dune == a.e.dune && got.terms == a.e.terms;
    if s.cenotaph || !laid_out(t, &a.stone, dest, own) || !same || premine != a.premine || s.edicts.len() != usize::from(a.premine > 0) {
        return Err(bad());
    }
    Ok(())
}

fn symbol(c: Option<char>) -> String {
    c.map(|c| format!(" {c}")).unwrap_or_default()
}

/// `to`: who gets the premine.
fn etch(r: &Ready, a: &Asked, to: &str) -> Result<(Plan, Value), String> {
    let dest = address::script_for_address(r.p, to).ok_or_else(|| format!("{to} is not a Dogecoin address"))?;
    let (spent, t, fee) = r.pay(vec![TxOutSpec { value: 0, script: a.stone.clone() }, TxOutSpec { value: POSTAGE, script: dest.clone() }])?;
    check_etch(&t, a, &dest, &r.own)?;
    let txid = t.txid.to_hex();
    let item = Item { name: format!("Dune {}", a.spaced), bytes: a.stone.len(), kind: "etch".into(), dune: Some(a.name.clone()), tx: txid.clone(), end: 1, ..Default::default() };
    let open = a.cap > 0;
    let facts = [
        Some(("Dune", format!("{}{}", a.spaced, symbol(a.e.symbol)))),
        Some(("Decimals", a.div.to_string())),
        (a.premine > 0).then(|| (if to == r.from { "Premine, to your wallet" } else { "Premine" }, text(a.premine, a.div))),
        open.then(|| ("Each mint gives", text(a.limit, a.div))),
        open.then(|| ("Number of mints", a.cap.to_string())),
        (!open).then(|| ("Minting", "closed".into())),
        Some(("Supply in all", text(a.premine + a.cap * a.limit, a.div))),
    ];
    plan(r, "Etch", format!("Dune etched: {}", a.spaced), facts.into_iter().flatten().collect(), to.to_string(), vec![item], vec![t.clone()], spent, vec![OutPoint { txid: t.txid, vout: 1 }], fee, POSTAGE)
}

#[allow(clippy::too_many_arguments)]
fn plan(r: &Ready, act: &str, label: String, facts: Vec<(&str, String)>, to: String, items: Vec<Item>, txs: Vec<Tx>, spent: Vec<Utxo>, lands: Vec<OutPoint>, fee: u64, postage: u64) -> Result<(Plan, Value), String> {
    let (c, _) = doge()?;
    let own_coins = items.iter().filter(|i| i.kind == "split").flat_map(|_| (0..items.len() as u32 - 1).map(|n| OutPoint { txid: txs[0].txid, vout: n }));
    let made = Made {
        from: r.from.clone(),
        to: to.clone(),
        txids: txs.iter().map(|t| t.txid.to_hex()).collect(),
        raws: txs.iter().map(|t| t.raw.clone()).collect(),
        // (The split's coins are the mints': no other payment takes them.)
        spends: spent.iter().map(|u| u.outpoint).chain(own_coins).collect(),
        row: if items.len() > 1 { items.len() } else { 0 },
        items,
        lands,
        fee,
        postage,
        checked: r.checked,
    };
    let shown = json!({"chain": c.key, "name": c.name, "unit": c.unit, "test": c.test, "act": act, "facts": facts, "own": to == r.from, "to": to, "keeps": "the dunes",
        "fee": wallet::fmt_amount(fee), "postage": wallet::fmt_amount(postage), "total": wallet::fmt_amount(fee + postage), "transactions": txs.len(), "checked": r.checked});
    let mut plan = Plan::of(c, made);
    plan.job.label = label;
    Ok((plan, shown))
}

// ---------------------------------------------------------------- minting

/// A dune as arcades have it: what one mint gives, and how many are left (None: no cap).
#[derive(Clone, Debug, PartialEq)]
pub struct Dune {
    id: u128,
    spaced: String,
    symbol: Option<char>,
    div: u8,
    limit: u128,
    pub left: Option<u128>,
}

/// Err: why it can't be minted now.
pub fn open_dune(v: &Value) -> Result<Dune, String> {
    let n = |v: &Value| v.as_str().and_then(|s| s.parse::<u128>().ok());
    let spaced = v["spaced_name"].as_str().unwrap_or("").to_string();
    if v["mint_open"] != json!(true) {
        return Err(format!("{spaced} can't be minted: {}", v["mint_why"].as_str().unwrap_or("its minting isn't open")));
    }
    let id = v["id"].as_str().and_then(dunes::parse_id).ok_or("the arcade's answer can't be read")?;
    let limit = n(&v["terms"]["limit"]).filter(|l| *l > 0).ok_or("a mint of this dune gives nothing")?;
    let left = n(&v["terms"]["cap"]).map(|c| c.saturating_sub(n(&v["mints"]).unwrap_or(0)));
    let div = v["divisibility"].as_u64().filter(|d| *d <= dunes::MAX_DIVISIBILITY as u64).ok_or("the arcade's answer can't be read")? as u8;
    Ok(Dune { id, spaced, symbol: v["symbol"].as_str().and_then(|s| s.chars().next()), div, limit, left })
}

/// Dune `id` now, which the arcades asked must tell alike.
fn the_dune(mesh: &Mesh, id: &str, most: usize) -> Result<Dune, String> {
    let want = dunes::parse_id(id).ok_or("pick a dune from the list")?;
    let ask = json!({"do": "x", "chain": CHAIN, "cmd": "explorer.dune", "req": {"id": id}});
    let (mut out, mut why): (Option<Dune>, _) = (None, "no arcade answered".to_string());
    for (_, r) in mesh.each(&ask, &[], most) {
        match r.and_then(|r| r.json()) {
            Err(e) => why = e,
            Ok(v) => {
                let d = open_dune(&v)?;
                let same = |o: &Dune| (o.id, o.div, o.limit) == (d.id, d.div, d.limit);
                if d.id != want || out.as_ref().is_some_and(|o| !same(o)) {
                    return Err("arcades tell this dune differently, so nothing was sent".into());
                }
                // The fewest left counts.
                let left = out.and_then(|o| o.left).into_iter().chain(d.left).min();
                out = Some(Dune { left, ..d });
            }
        }
    }
    out.ok_or(format!("couldn't read the dune: {why}"))
}

/// Mints left of dune `id`, for a job about to send one: Some(0) when it can't be minted any more.
pub fn left(mesh: &Mesh, id: &str) -> Result<Option<u128>, String> {
    Ok(open_dune(&read(mesh, "explorer.dune", json!({"id": id}))?).map_or(Some(0), |d| d.left))
}

/// One mint's effect by the index's own rules: exactly the mint amount, to output 1, and nothing burned.
fn check_mint(t: &Tx, d: &Dune, to: &[u8], own: &[u8]) -> Result<(), String> {
    let stone = dunes::Dunestone::from_tx(t);
    let all = BTreeMap::from([(d.id, d.limit)]);
    let o = dunes::apply(t, stone.as_ref(), BTreeMap::new(), all.clone(), None);
    let fine = stone.is_some() && !o.cenotaph && o.burned.is_empty() && o.minted.get(&d.id) == Some(&d.limit) && o.allocated.get(1) == Some(&all) && !o.allocated.iter().skip(2).any(|m| !m.is_empty());
    if !fine || !laid_out(t, &dunes::mint_script(d.id, d.limit, 1), to, own) {
        return Err("the mint built doesn't give the mint amount to the recipient by the dunes rules: nothing was sent".into());
    }
    Ok(())
}

fn mint(r: &Ready, d: &Dune, n: u64, to: &str) -> Result<(Plan, Value), String> {
    let dest = address::script_for_address(r.p, to).ok_or_else(|| format!("{to} is not a Dogecoin address"))?;
    let stone = dunes::mint_script(d.id, d.limit, 1);
    let outs = || vec![TxOutSpec { value: 0, script: stone.clone() }, TxOutSpec { value: POSTAGE, script: dest.clone() }];
    let item = |t: &Tx, at: usize| Item {
        name: format!("Mint of {}", d.spaced), bytes: stone.len(), kind: "mint".into(), dune: Some(dunes::id_text(d.id)), tx: t.txid.to_hex(), start: at, end: at + 1, after: at.min(1), ..Default::default()
    };
    let facts = vec![
        ("Dune", format!("{}{}", d.spaced, symbol(d.symbol))),
        ("Mints", n.to_string()),
        ("Each mint gives", text(d.limit, d.div)),
        (if to == r.from { "You get in all" } else { "In all" }, text(d.limit.checked_mul(n as u128).ok_or("that is too many")?, d.div)),
    ];
    let label = format!("{n} mint{} of {}", if n == 1 { "" } else { "s" }, d.spaced);
    if n == 1 {
        let (spent, t, fee) = r.pay(outs())?;
        check_mint(&t, d, &dest, &r.own)?;
        return plan(r, "Mint", label, facts, to.into(), vec![item(&t, 0)], vec![t.clone()], spent, vec![OutPoint { txid: t.txid, vout: 1 }], fee, POSTAGE);
    }
    let each = mint_fee(r.p, stone.len(), dest.len(), r.per_kb);
    let need = POSTAGE + each;
    let (spent, split, fee) = r.pay((0..n).map(|_| TxOutSpec { value: need, script: r.own.clone() }).collect())?;
    let ours = |o: &arcade_chain::TxOut| o.value == need && o.script_pubkey == r.own;
    if split.outputs.len() > n as usize + 1 || !split.outputs.iter().take(n as usize).all(ours) {
        return Err("the split built isn't one coin per mint: nothing was sent".into());
    }
    let first = Item { name: format!("Coins for {n} mints"), kind: "split".into(), tx: split.txid.to_hex(), end: 1, ..Default::default() };
    // (A job's lands are its items', in order: the split's is a coin already kept for a mint.)
    let (mut items, mut lands, mut txs) = (vec![first], vec![OutPoint { txid: split.txid, vout: 0 }], vec![split]);
    for i in 0..n as u32 {
        let coin = Utxo { outpoint: OutPoint { txid: txs[0].txid, vout: i }, value: need, script: r.own.clone() };
        let t = tx::sign_p2pkh(r.p, &[coin], &outs(), &r.key, wallet::now() as u32);
        check_mint(&t, d, &dest, &r.own)?;
        items.push(item(&t, i as usize + 1));
        lands.push(OutPoint { txid: t.txid, vout: 1 });
        txs.push(t);
    }
    plan(r, "Mint", label, facts, to.into(), items, txs, spent, lands, fee + each * n, POSTAGE * n)
}

// ---------------------------------------------------------------- asked by the page

fn how_many(p: &Value) -> Result<u64, String> {
    let n = whole(p, "n", "Mints")?.unwrap_or(1);
    if n == 0 || n > MOST {
        return Err(format!("1 to {MOST} mints in one go"));
    }
    Ok(n)
}

fn enough(d: &Dune, n: u64) -> Result<(), String> {
    match d.left {
        Some(l) if (n as u128) > l => Err(format!("only {l} mints of {} are left", d.spaced)),
        _ => Ok(()),
    }
}

/// About what `p` ({op: etch | mint, …}) costs; nothing is signed.
pub fn quote(mesh: &Mesh, p: &Value) -> Result<Value, String> {
    let (c, params) = doge()?;
    let (per_kb, _) = inscribe::fees(mesh, params)?;
    let one = |outs: &[usize]| tx::fee_for_size(params, tx::estimate_size(2, outs) as u64, per_kb);
    let (fee, postage, txs, mut more) = if p["op"] == "etch" {
        let a = asked(p)?;
        (one(&[a.stone.len(), 25, 25]) + SOFT_DUST, POSTAGE, 1, json!({"supply": text(a.premine + a.cap * a.limit, a.div), "bytes": a.stone.len()}))
    } else {
        let n = how_many(p)?;
        // (The sheet has the exact sum, from the dune as it is then.)
        let each = mint_fee(params, 45, 25, per_kb);
        if n == 1 { (one(&[45, 25, 25]) + SOFT_DUST, POSTAGE, 1, json!({})) } else { (one(&vec![25; n as usize + 1]) + each * n, POSTAGE * n, n + 1, json!({})) }
    };
    for (k, v) in [("unit", json!(c.unit)), ("fee", json!(wallet::fmt_amount(fee))), ("postage", json!(wallet::fmt_amount(postage))), ("total", json!(wallet::fmt_amount(fee + postage))), ("transactions", json!(txs)), ("rounds", json!(txs.min(2))), ("test", json!(c.test))] {
        more[k] = v;
    }
    Ok(more)
}

/// Builds and signs what `p` asks, from the dunes as arcades have them now: the job, and what the approval sheet shows.
pub fn build(w: &Wallet, mesh: &Mesh, p: &Value) -> Result<(Plan, Value), String> {
    if p["op"] == "etch" {
        let a = asked(p)?;
        still(mesh, p)?;
        let r = ready(w, mesh)?;
        let to = field(p, "to").unwrap_or_else(|| r.from.clone());
        if to != r.from && a.premine == 0 {
            return Err("without a premine there is nothing to send to another wallet: type a premine, or leave “Send to” empty".into());
        }
        return etch(&r, &a, &to);
    }
    let n = how_many(p)?;
    let d = the_dune(mesh, p["dune"].as_str().unwrap_or(""), 3)?;
    enough(&d, n)?;
    let r = ready(w, mesh)?;
    let to = field(p, "to").unwrap_or_else(|| r.from.clone());
    mint(&r, &d, n, &to)
}

/// Asked again right before sending: the name still free, the mints still there.
pub fn still(mesh: &Mesh, p: &Value) -> Result<(), String> {
    if p["op"] != "etch" {
        return enough(&the_dune(mesh, p["dune"].as_str().unwrap_or(""), 3)?, how_many(p)?);
    }
    let a = asked(p)?;
    if let Some(why) = too_short(a.e.dune.unwrap_or(0), tip(mesh)? + 1) {
        return Err(format!("{}: {why}", a.spaced));
    }
    if taken(mesh, &a.name, 3)? {
        return Err(format!("{} is taken: nothing was sent", a.spaced));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcade_chain::Hash256;

    fn bench(values: &[u64]) -> (Wallet, Ready) {
        let (c, p) = doge().unwrap();
        let w = Wallet::default();
        w.unlock(&wallet::check_words("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about", false).unwrap()).unwrap();
        let (key, from) = (w.key(c).unwrap(), w.address(CHAIN).unwrap());
        let own = address::script_for_address(p, &from).unwrap();
        let coins = values.iter().enumerate().map(|(i, v)| Utxo { outpoint: OutPoint { txid: Hash256([i as u8 + 1; 32]), vout: 0 }, value: *v, script: own.clone() }).collect();
        (w, Ready { p, pk: PublicKey::from_secret_key(SECP256K1, &key), key, from, own, coins, checked: 2, per_kb: 1_000_000, dust: 1_000_000 })
    }

    #[test]
    fn an_etching_is_the_one_asked_for() {
        let (_, r) = bench(&[500_000_000]);
        let ask = json!({"name": "HELLO WORLD FROM ME", "symbol": "☀️", "divisibility": "8", "premine": "1.5", "amount": "1000", "cap": "21000", "offset_start": "10"});
        let a = asked(&ask).unwrap();
        assert_eq!((a.spaced.as_str(), a.premine, a.limit, a.cap), ("HELLO•WORLD•FROM•ME", 150_000_000, 100_000_000_000, 21_000));
        let (plan, shown) = etch(&r, &a, &r.from).unwrap();
        assert_eq!((shown["fee"].as_str(), shown["total"].as_str()), (Some("0.02"), Some("0.021")));
        assert!(plan.job.items[0].kind == "etch" && shown["facts"].to_string().contains("21000001.5"));
        for (k, v, why) in [("cap", json!(""), "number of mints"), ("amount", json!("1.123456789"), "decimals"), ("symbol", json!("ab"), "one character"), ("name", json!("A1"), "letter"), ("divisibility", json!("39"), "0 to 38"), ("premine", json!("-1"), "not an amount")] {
            let mut x = ask.clone();
            x[k] = v;
            assert!(asked(&x).err().unwrap().contains(why), "{k}");
        }
        assert!(asked(&json!({"name": "ABCDEFGH", "open": false})).err().unwrap().contains("never have any supply"));
        let a = asked(&json!({"name": "ABCDEFGH", "open": false, "premine": "5"})).unwrap();
        assert!(a.e.terms.is_none() && etch(&r, &a, &r.from).is_ok());
        // The premine to another wallet: its coin is that wallet's, the change the user's.
        let other = "DK7ZsNUvpn9WsVUQpLCphJg5MLpyMEs9jr";
        let (plan, shown) = etch(&r, &a, other).unwrap();
        assert!(shown["own"] == json!(false) && shown["to"] == other && plan.job.to == other && etch(&r, &a, "nobody").is_err());
        assert!(too_short(dunes::etch_name("AB").unwrap().0, 6_501_961).unwrap().contains("XIQA"));
        assert_eq!(too_short(dunes::etch_name("HELLO").unwrap().0, 6_501_961), None);
    }

    fn kabosu(mints: &str) -> Value {
        json!({"id": "6495826:15", "spaced_name": "KABOSU", "symbol": "🐕", "divisibility": 17, "mints": mints, "mint_open": true, "terms": {"cap": "10", "limit": "10000000000000000000"}})
    }

    #[test]
    fn mints_give_the_mint_amount_and_fit_what_is_left() {
        let (_, r) = bench(&[500_000_000]);
        let d = open_dune(&kabosu("3")).unwrap();
        assert_eq!(d.left, Some(7));
        assert!(enough(&d, 7).is_ok() && enough(&d, 8).is_err());
        let (one, shown) = mint(&r, &d, 1, &r.from).unwrap();
        assert!(one.job.txids.len() == 1 && shown["total"] == "0.021" && shown["facts"].to_string().contains("\"100\""));
        let (many, shown) = mint(&r, &d, 5, "DBXu2kgc3xtvCUWFcxFE3r9hEYgmuaaCyD").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((many.job.txids.len(), many.job.items.len(), shown["own"].as_bool()), (6, 6, Some(false)));
        assert_eq!((shown["fee"].as_str(), shown["postage"].as_str()), (Some("0.11"), Some("0.005")));
        let mut shut = kabosu("10");
        shut["mint_open"] = json!(false);
        shut["mint_why"] = json!("all 10 mints done");
        assert!(open_dune(&shut).unwrap_err().contains("all 10 mints done"));
    }

    /// The plan inscribe_tests.rs runs as a job.
    pub fn five(w: &mut Option<Wallet>) -> Plan {
        let (wallet, r) = bench(&[500_000_000]);
        let p = mint(&r, &open_dune(&kabosu("0")).unwrap(), 5, &r.from).unwrap().0;
        *w = Some(wallet);
        p
    }

}

#[cfg(test)]
pub use tests::five;
