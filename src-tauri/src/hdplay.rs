//! HDPlay games' items for pages (docs/HDPLAY.md): window.arcade.doge.getItems and the rest, for any HDPlay game.
//! Every call names its game with `tag` (there is no default game). Everything is for browser users
//! with a registered @name only (as the arcades answer index reads only to a proven @handle).
//!
//! - Reads: the arcades' HDPlay index (Arcade V1's `explorer.hdplay*`), passed on in the shapes the game asks for
//!   (an item's `real` is whether it counts, its `character` what its opening rolled).
//! - `signListing`: the seller's offer for one item. The item's coin is input 1 and the seller's payment output 1,
//!   signed SIGHASH_SINGLE|ANYONECANPAY: whoever completes it must pay the seller exactly that, and can't take the item
//!   any other way. Input 0 and output 0 are left for the buyer. Nothing is sent.
//! - `buyListing`: completes a live listing in the one-coin layout:
//!     inputs  0 one of the buyer's coins worth more than the seller's payment, 1 the item (the seller's signature),
//!             2.. the buyer's coins for the market fee and the network fee;
//!     outputs 0 that first coin less the seller's payment (back to the buyer), 1 the seller's payment (as signed),
//!             2 the item to the buyer (its coin's whole value), 3 the market fee to the listing's pay_to, 4 change.
//!   Units fill outputs in input order, so the item's first unit (at the end of input 0) lands at the very start of
//!   output 2. When no single coin is big enough, a first transaction joins coins into one, and the buy spends it.
//!   Every signature in the buy (the seller's too) is checked before it is shown.
//! - `sendInscription` (Delist and gifts) and `payItemFee` go through give.rs's inscription send: the coin whole to the
//!   recipient first, and for a fee the payment to the fee's pay_to second, in the same transaction.
use crate::give;
use crate::inscribe::{self, SMALL};
use crate::mesh::Mesh;
use crate::psbtsign::Psbt;
use crate::wallet::{self, Plan, Signer, Wallet};
use arcade_chain::encode::write_varint;
use arcade_chain::{Hash256, OutPoint, Tx};
use arcade_ledger::address;
use arcade_wallet::legacy;
use arcade_wallet::tx::Utxo;
use secp256k1::{PublicKey, SECP256K1};
use serde_json::{json, Value};

/// The reads a page may make.
pub const READS: &[&str] = &["getItems", "getItem", "getMap", "getUnpaidFees", "getOpen", "getOpened", "getListings", "getListing", "getSales", "getMint", "pickMint", "getGame"];
/// An output under this much makes the Dogecoin family's fee this much more.
const SOFT_DUST: u64 = 1_000_000;
const SINGLE_ANYONECANPAY: u32 = 0x83;

/// The words HDPlay ops are signed under (docs/HDPLAY.md "Signed ops"): a Dogecoin signed message, on every chain.
pub const SIG_MAGIC: &str = "Dogecoin Signed Message:\n";
/// What a signature adds to the end of an op: `,"sig":"` and 88 base64 characters and `"`.
pub const SIG_ROOM: usize = 97;

/// An HDPlay op (JSON with `"p": "hdplay"` and an `op`) with no `sig` of its own, signed as the arcades' index reads it
/// (docs/HDPLAY.md "Signed ops"): its text signed with `key`, the key that signs the reveal (so the op's signer), and
/// `,"sig":"<base64>"}` put in place of its last `}`. Anything else is left as it is: other inscriptions, and an op the
/// page or the user signed already.
pub fn sign_op(key: &secp256k1::SecretKey, ctype: &str, body: &[u8]) -> Vec<u8> {
    let json = ctype.trim().to_ascii_lowercase().starts_with("application/json");
    let Some(t) = std::str::from_utf8(body).ok().filter(|_| json).map(str::trim_end).filter(|t| t.ends_with('}')) else { return body.to_vec() };
    let Ok(v) = serde_json::from_str::<Value>(t) else { return body.to_vec() };
    if v["p"] != "hdplay" || !v["op"].is_string() || v.get("sig").is_some() {
        return body.to_vec();
    }
    let sig = arcade_wallet::keys::signmessage(key, SIG_MAGIC, t);
    format!("{},\"sig\":\"{sig}\"}}", &t[..t.len() - 1]).into_bytes()
}

/// The smallest fee a listing at `price` carries under a game's settings (`g`: its explorer.hdplay read): none when its
/// rate is 0, else the rate rounded up and at least its fee_min.
pub fn least_fee(g: &Value, price: u64) -> u64 {
    let bps = g["fee_bps"].as_u64().unwrap_or(0);
    if bps == 0 {
        return 0;
    }
    ((price as u128 * bps as u128).div_ceil(10_000) as u64).max(g["fee_min"].as_u64().unwrap_or(1_000_000))
}

/// HDPlay is read on Dogecoin (and its test chain).
pub fn chain_ok(chain: &str) -> Result<(), String> {
    if matches!(chain, "doge" | "dogetest") {
        Ok(())
    } else {
        Err("HDPlay games are on Dogecoin".into())
    }
}

/// The game a call names: its `tag` (every HDPlay call names its game; there is no default one).
pub fn tag_of(p: &Value) -> Result<String, String> {
    let t = s(p, "tag").ok_or("tag: the game's tag (1 to 32 of a-z, 0-9 and -)")?;
    let ok = (1..=32).contains(&t.len()) && !t.starts_with('-') && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if ok {
        Ok(t)
    } else {
        Err("tag: a game's tag (1 to 32 of a-z, 0-9 and -)".into())
    }
}

/// One of the arcades' HDPlay reads; an arcade too old to have them says so plainly.
fn x(mesh: &Mesh, chain: &str, cmd: &str, req: Value) -> Result<Value, String> {
    mesh.x(chain, cmd, req).map_err(|e| {
        if e.contains("unknown command") || e.contains("not an explorer read") || e.contains("isn't read on") {
            "the arcades on the mesh can't read HDPlay games yet (they need a newer Arcade): try again later".to_string()
        } else {
            e
        }
    })
}

fn s(p: &Value, k: &str) -> Option<String> {
    p[k].as_str().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// An item as the game reads it: the index's own fields.
fn shaped(c: Value) -> Value {
    c
}

/// An item of game `tag`, as the arcades' index has it (None: not one of that game's).
fn item_of(mesh: &Mesh, chain: &str, tag: &str, id: &str) -> Result<Option<Value>, String> {
    match x(mesh, chain, "explorer.hdplay_item", json!({"id": id})) {
        Ok(v) if v["tag"] == tag => Ok(Some(shaped(v))),
        Ok(_) => Ok(None),
        Err(e) if e.contains("is not an item") => Ok(None),
        Err(e) => Err(e),
    }
}

/// A Dogemap as game `tag` sees it (explorer.hdplay_map): its holder, world, listing and any fee it owes, with `name`
/// and `isMap` added so the item code can show it. None: not a claimed Dogemap.
pub fn map_of(mesh: &Mesh, chain: &str, tag: &str, map: &str) -> Result<Option<Value>, String> {
    match x(mesh, chain, "explorer.hdplay_map", json!({"tag": tag, "map": map})) {
        Ok(mut v) => {
            v["name"] = json!(format!("World on {}", v["map"].as_str().unwrap_or(map)));
            v["isMap"] = json!(true);
            Ok(Some(v))
        }
        Err(e) if e.contains("isn't a claimed Dogemap") => Ok(None),
        Err(e) => Err(e),
    }
}

/// What a call names: a Dogemap (`map`, with its world) or an item. (its inscription id, the index's view of it)
pub fn target(mesh: &Mesh, chain: &str, tag: &str, map: Option<&str>, id: &str) -> Result<(String, Value), String> {
    match map.map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) => {
            let v = map_of(mesh, chain, tag, m)?.ok_or(format!("{m} isn't a claimed Dogemap"))?;
            Ok((v["id"].as_str().unwrap_or("").to_string(), v))
        }
        None => Ok((id.to_string(), item_of(mesh, chain, tag, id)?.ok_or("that isn't one of this game's items")?)),
    }
}

/// Game `tag`, as the arcades' index has it.
pub fn game(mesh: &Mesh, chain: &str, tag: &str) -> Result<Value, String> {
    x(mesh, chain, "explorer.hdplay", json!({"tag": tag}))
}

/// The reads (READS). `own`: this wallet's address on the chain, for calls that leave the address out.
pub fn read(mesh: &Mesh, chain: &str, method: &str, p: &Value, own: Option<String>) -> Result<Value, String> {
    chain_ok(chain)?;
    let address = || s(p, "address").or_else(|| own.clone()).ok_or("give an address (or connect the wallet)".to_string());
    let id = || s(p, "item").or_else(|| s(p, "id")).or_else(|| s(p, "inscription")).ok_or("give an item's inscription id".to_string());
    let tag = tag_of(p)?;
    let items = |v: &Value| -> Value { json!(v["items"].as_array().cloned().unwrap_or_default().into_iter().map(shaped).collect::<Vec<_>>()) };
    match method {
        "getItems" => {
            let v = x(mesh, chain, "explorer.hdplay_items", json!({"address": address()?, "tag": tag}))?;
            // (realFrom: the block the game's first real series began; null while it is only testing.)
            let real_from = game(mesh, chain, &tag).ok().and_then(|g| {
                g["series"].as_array()?.iter().filter(|s| s["test"] == false).filter_map(|s| s["height"].as_u64()).min()
            });
            Ok(json!({"address": v["address"], "tag": tag, "realFrom": real_from, "items": items(&v)}))
        }
        "getOpened" => {
            let v = x(mesh, chain, "explorer.hdplay_opened", json!({"address": address()?, "tag": tag}))?;
            Ok(json!({"address": v["address"], "tag": tag, "items": items(&v)}))
        }
        // One item: everything the index knows, with its status and which actions it allows now.
        "getItem" => {
            let id = id()?;
            item_of(mesh, chain, &tag, &id)?.ok_or(format!("{id} isn't an item of {tag}"))
        }
        // A page of the game's items that owe a market fee.
        "getUnpaidFees" => {
            let per = p["per"].as_u64().unwrap_or(20).clamp(1, 100);
            let page = p["page"].as_u64().unwrap_or(0);
            let v = x(mesh, chain, "explorer.hdplay_unpaid", json!({"tag": tag, "offset": page * per, "n": per}))?;
            Ok(json!({"tag": tag, "total": v["total"], "page": page, "per": per, "items": items(&v)}))
        }
        // A Dogemap with its world, as the game sees it: holder, world (the save that counts), listing, canList, fee.
        "getMap" => {
            let map = s(p, "map").ok_or("give a map, such as 6509891.dogemap")?;
            map_of(mesh, chain, &tag, &map)?.ok_or(format!("{map} isn't a claimed Dogemap"))
        }
        "getOpen" => Ok(item_of(mesh, chain, &tag, &id()?)?.map(|c| c["open"].clone()).unwrap_or(Value::Null)),
        "getListing" => match s(p, "map") {
            Some(m) => Ok(map_of(mesh, chain, &tag, &m)?.map(|c| c["listing"].clone()).unwrap_or(Value::Null)),
            None => Ok(item_of(mesh, chain, &tag, &id()?)?.map(|c| c["listing"].clone()).unwrap_or(Value::Null)),
        },
        "getListings" => {
            // The game pages with page/per; the arcades with offset/n.
            let per = p["per"].as_u64().unwrap_or(20).clamp(1, 100);
            let page = p["page"].as_u64().unwrap_or(0);
            // Dogemaps for sale with their worlds.
            if p["maps"] == true {
                let mut q = json!({"tag": tag, "offset": page * per, "n": per});
                for k in ["seller", "sort"] {
                    if !p[k].is_null() {
                        q[k] = p[k].clone();
                    }
                }
                let v = x(mesh, chain, "explorer.hdplay_map_listings", q)?;
                return Ok(json!({"total": v["total"], "page": page, "per": per, "items": items(&v)}));
            }
            let mut q = json!({"tag": tag, "offset": page * per, "n": per});
            for k in ["kind", "tier", "opened", "roll", "seller", "sort"] {
                if !p[k].is_null() {
                    q[k] = p[k].clone();
                }
            }
            let v = x(mesh, chain, "explorer.hdplay_listings", q)?;
            Ok(json!({"total": v["total"], "page": page, "per": per, "items": items(&v)}))
        }
        "getSales" => {
            let mut q = json!({"tag": tag});
            if let Some(c) = s(p, "item") {
                q["item"] = json!(c);
            } else if p["all"] == true {
                // The whole game's sales (with paid: false, the ones that didn't pay the fee).
            } else {
                q["address"] = json!(address()?);
            }
            match &p["paid"] {
                Value::Null => {}
                Value::Bool(b) => q["paid"] = json!(b),
                _ => return Err("paid: true or false".into()),
            }
            Ok(x(mesh, chain, "explorer.hdplay_sales", q)?["items"].clone())
        }
        "getMint" => x(mesh, chain, "explorer.hdplay_mint", json!({"tag": tag})),
        "pickMint" => {
            let kind = s(p, "kind").ok_or("give a kind")?;
            let tier = p["tier"].as_u64().unwrap_or(1);
            x(mesh, chain, "explorer.hdplay_pick", json!({"tag": tag, "kind": kind, "tier": tier}))
        }
        "getGame" => game(mesh, chain, &tag),
        _ => Err(format!("unknown call {method}")),
    }
}

fn push(v: &[u8]) -> Vec<u8> {
    let mut s = Vec::new();
    match v.len() {
        n if n < 0x4c => s.push(n as u8),
        n if n <= 0xff => s.extend_from_slice(&[0x4c, n as u8]),
        n => {
            s.push(0x4d);
            s.extend_from_slice(&(n as u16).to_le_bytes());
        }
    }
    s.extend_from_slice(v);
    s
}

/// A legacy transaction's bytes: inputs (outpoint, sequence, scriptSig), outputs (value, script).
fn tx_bytes(version: i32, ins: &[(OutPoint, u32, Vec<u8>)], outs: &[(u64, Vec<u8>)], lock_time: u32) -> Vec<u8> {
    let mut o = version.to_le_bytes().to_vec();
    write_varint(&mut o, ins.len() as u64);
    for (op, seq, sig) in ins {
        o.extend_from_slice(&op.txid.0);
        o.extend_from_slice(&op.vout.to_le_bytes());
        write_varint(&mut o, sig.len() as u64);
        o.extend_from_slice(sig);
        o.extend_from_slice(&seq.to_le_bytes());
    }
    write_varint(&mut o, outs.len() as u64);
    for (v, sc) in outs {
        o.extend_from_slice(&v.to_le_bytes());
        write_varint(&mut o, sc.len() as u64);
        o.extend_from_slice(sc);
    }
    o.extend_from_slice(&lock_time.to_le_bytes());
    o
}

fn psbt_kv(b: &mut Vec<u8>, k: &[u8], v: &[u8]) {
    write_varint(b, k.len() as u64);
    b.extend_from_slice(k);
    write_varint(b, v.len() as u64);
    b.extend_from_slice(v);
}

/// A transaction's raw bytes, from the arcades (checked against its id).
fn raw_tx(mesh: &Mesh, chain: &str, p: &arcade_chain::params::ChainParams, txid: &Hash256) -> Result<Vec<u8>, String> {
    let v = mesh.x(chain, "explorer.raw_txs", json!({"txids": [txid.to_hex()]}))?;
    let raw = hex::decode(v["txs"][0]["hex"].as_str().unwrap_or("")).map_err(|_| "a transaction came damaged".to_string())?;
    let t = Tx::parse_with(&raw, &p.format).map_err(|_| "a transaction came damaged".to_string())?;
    if t.txid != *txid {
        return Err("an arcade sent another transaction than the one asked for".into());
    }
    Ok(raw)
}

/// The seller's signed offer for game `tag`'s item `id` at `price` with market fee `fee` (koinu; None: the game's
/// least): base64 PSBT, and what to show. The item must be on this wallet's address, alone at its coin's start, and one
/// that may be listed.
pub fn offer(w: &Wallet, mesh: &Mesh, chain: &str, tag: &str, id: &str, map: Option<&str>, price: u64, fee: Option<u64>) -> Result<(String, Value), String> {
    chain_ok(chain)?;
    let g = game(mesh, chain, tag)?;
    let least = least_fee(&g, price);
    let fee = fee.unwrap_or(least);
    if fee < least {
        return Err(format!("this game's market fee is {}% of the price, at least {} DOGE: {} DOGE here",
                           g["fee_bps"].as_u64().unwrap_or(0) as f64 / 100.0, wallet::fmt_amount(g["fee_min"].as_u64().unwrap_or(0)), wallet::fmt_amount(least)));
    }
    if fee >= price {
        return Err("the price must be more than the market fee".into());
    }
    let (id, c) = target(mesh, chain, tag, map, id)?;
    let id = id.as_str();
    let s = w.signer(chain, None)?;
    if c["isMap"] == true {
        if c["holder"].as_str() != Some(s.from.as_str()) {
            return Err("that map isn't on this wallet's address".into());
        }
        if c["feeUnpaid"] == true {
            return Err("that map owes a market fee from its last sale: pay it first".into());
        }
        if c["canList"] != true {
            return Err("save your world on this map first: a map is listed with your own newest save (and this game must carry saves on)".into());
        }
    } else {
        if c["counts"] != true {
            return Err("that item doesn't count any more (a test item, or its game lapsed)".into());
        }
        if c["opened"] == true && c["sellOpened"] != true {
            return Err("an opened item of this kind can't be sold".into());
        }
        if c["holder"].as_str() != Some(s.from.as_str()) {
            return Err("that item isn't on this wallet's address".into());
        }
    }
    let (coin, _, _) = give::coin_of(w, mesh, &s, chain, id)?;
    let prev = raw_tx(mesh, chain, s.p, &coin.outpoint.txid)?;
    let pay = price - fee;
    let zero = OutPoint { txid: Hash256::ZERO, vout: 0 };
    let unsigned = tx_bytes(1, &[(zero, u32::MAX, Vec::new()), (coin.outpoint, u32::MAX, Vec::new())], &[(0, Vec::new()), (pay, s.own.clone())], 0);
    let mut b = b"psbt\xff".to_vec();
    psbt_kv(&mut b, &[0], &unsigned);
    b.push(0);
    b.push(0);
    psbt_kv(&mut b, &[0], &prev);
    b.push(0);
    b.push(0);
    b.push(0);
    let mut ps = Psbt::parse(&b, s.p)?;
    let pubkey = PublicKey::from_secret_key(SECP256K1, &s.key).serialize();
    ps.sign_input(1, &s.key, &pubkey, SINGLE_ANYONECANPAY, false)?;
    use base64::Engine;
    let out = base64::engine::general_purpose::STANDARD.encode(ps.serialize());
    Ok((out, json!({"item": id, "name": name_of(&c), "price": wallet::fmt_amount(price), "fee": wallet::fmt_amount(fee), "get": wallet::fmt_amount(pay),
                     "fee_to": g["pay_to"], "tag": tag, "map": c["map"], "save": c["world"]["save_id"], "rev": c["world"]["rev"]})))
}

fn name_of(c: &Value) -> String {
    if let Some(name) = c["name"].as_str().filter(|n| !n.is_empty()) {
        return name.to_string();
    }
    let n = c["n"].as_str().map(String::from).unwrap_or_else(|| c["n"].to_string());
    // (No name in the deploy: its kind, tier and number.)
    let kind = c["kind"].as_str().unwrap_or("item");
    match c["tier"].as_u64() {
        Some(t) => format!("{kind} {t} #{n}"),
        None => format!("{kind} #{n}"),
    }
}

/// A buy, built and signed, waiting for a yes: the transactions to send in order (a join first, when one is needed).
pub struct Buy {
    pub chain: String,
    pub plans: Vec<Plan>,
    /// A mint: an item someone else's mint took first is ALREADY_MINTED.
    pub mint: bool,
}

/// Builds the buy of game `tag`'s item `id`'s live listing (`listing`: the listing the page saw; it must still be the
/// live one). Its market fee goes to the listing's own pay_to.
pub fn buy(w: &Wallet, mesh: &Mesh, chain: &str, tag: &str, id: &str, map: Option<&str>, listing: Option<&str>) -> Result<(Buy, Value), String> {
    chain_ok(chain)?;
    let (id, c) = target(mesh, chain, tag, map, id)?;
    let id = id.as_str();
    let l = c["listing"].clone();
    if !l.is_object() {
        return Err("that item isn't for sale now".into());
    }
    if listing.is_some_and(|x| l["listingId"].as_str() != Some(x)) {
        return Err("that item's listing changed: look again".into());
    }
    let s = w.signer(chain, None)?;
    if l["seller"].as_str() == Some(s.from.as_str()) {
        return Err("that's your own listing".into());
    }
    let (price, fee) = (l["price"].as_u64().unwrap_or(0), l["fee"].as_u64().unwrap_or(0));
    let creator_addr = l["to"].as_str().unwrap_or("").to_string();
    let creator = address::script_for_address(s.p, &creator_addr).ok_or("the listing's fee address isn't valid")?;
    let ps = offer_of(l["psbt"].as_str().unwrap_or(""), s.p)?;
    let done = complete(w, mesh, chain, &s, &ps, fee, &creator)?;
    if done.seller != address::script_for_address(s.p, l["seller"].as_str().unwrap_or("")).unwrap_or_default() || done.pay + fee < price {
        return Err("the listing's offer doesn't pay its seller what it says".into());
    }
    let shown = json!({
        "item": id, "name": name_of(&c), "price": wallet::fmt_amount(price), "fee": wallet::fmt_amount(fee),
        "seller": l["seller"], "creator": creator_addr, "network": wallet::fmt_amount(done.network),
        "total": wallet::fmt_amount(done.pay + fee + done.network), "joins": done.plans.len() > 1, "checked": done.checked, "unit": s.c.unit,
        "fee_unpaid": c["feeUnpaid"], "map": c["map"], "built_by": l["builtBy"], "rev": l["rev"],
    });
    Ok((Buy { chain: chain.into(), plans: done.plans, mint: false }, shown))
}

/// An item offer (base64 PSBT): input 1 the item, signed; output 1 the seller's payment.
fn offer_of(b64: &str, p: &'static arcade_chain::params::ChainParams) -> Result<Psbt, String> {
    use base64::Engine;
    let raw = base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|_| "the item's offer is damaged")?;
    let ps = Psbt::parse(&raw, p)?;
    if ps.tx.inputs.len() < 2 || ps.tx.outputs.len() < 2 {
        return Err("the item's offer isn't laid out as an item offer".into());
    }
    Ok(ps)
}

/// An item offer completed by this wallet, signed and checked.
struct Done {
    plans: Vec<Plan>,
    /// The network fees, the joining transaction's too.
    network: u64,
    checked: usize,
    /// What the seller is paid, and the seller's script (the item's coin's).
    pay: u64,
    seller: Vec<u8>,
}

/// Completes `ps` (a listing's or the mint's offer) in the one-coin layout:
///   inputs  0 one of this wallet's coins worth more than the seller's payment, 1 the item (the seller's signature),
///           2.. this wallet's coins for `fee` and the network fee;
///   outputs 0 that first coin less the seller's payment, 1 the seller's payment (as signed), 2 the item to this
///           wallet (its coin's whole value), 3 `fee` to `fee_to` (none when 0: a mint), then change.
/// When no coin is big enough alone, a first transaction joins coins into one.
fn complete(w: &Wallet, mesh: &Mesh, chain: &str, s: &Signer, ps: &Psbt, fee: u64, fee_to: &[u8]) -> Result<Done, String> {
    let item_in = ps.tx.inputs[1].clone();
    let (item_value, seller_script) = match ps.coin(1) {
        Some(c) => c,
        None => {
            // A small offer leaves the coin's transaction out: read it from the arcades (checked against its id).
            let raw = raw_tx(mesh, chain, s.p, &item_in.prevout.txid)?;
            let prev = Tx::parse_with(&raw, &s.p.format).map_err(|_| "the item's coin's transaction came damaged".to_string())?;
            prev.outputs.get(item_in.prevout.vout as usize).map(|o| (o.value, o.script_pubkey.clone())).ok_or("the item's coin isn't there")?
        }
    };
    let seller_out = (ps.tx.outputs[1].value, ps.tx.outputs[1].script_pubkey.clone());
    if seller_out.1 != seller_script {
        return Err("the offer doesn't pay the item's holder".into());
    }
    let (pk, sig) = ps.inputs[1].iter().find(|(k, _)| k.first() == Some(&2)).map(|(k, v)| (k[1..].to_vec(), v.clone())).ok_or("the offer isn't signed")?;
    if sig.last() != Some(&(SINGLE_ANYONECANPAY as u8)) {
        return Err("the offer isn't signed SIGHASH_SINGLE|ANYONECANPAY".into());
    }
    let pay = seller_out.0;

    let (per_kb, dust) = inscribe::fees(mesh, s.p)?;
    let dust = dust.max(SOFT_DUST);
    let (mut clean, checked) = w.clean_coins(mesh, chain, &s.from, SMALL)?;
    clean.sort_by_key(|u| u.value);
    let fee_of = |n_in: usize, outs: &[(u64, Vec<u8>)]| -> u64 {
        let soft = if arcade_wallet::tx::per_started_kb(s.p) { outs.iter().filter(|o| o.0 > 0 && o.0 < SOFT_DUST).count() as u64 * SOFT_DUST } else { 0 };
        let bytes = outs.iter().map(|o| 9 + o.1.len()).sum::<usize>() + 44 + 148 * n_in;
        arcade_wallet::tx::fee_for_size(s.p, bytes as u64, per_kb) + soft
    };
    let no_funds = |need: u64| format!("NO_FUNDS: not enough DOGE: you need about {} DOGE", wallet::fmt_amount(need));
    let mut plans = Vec::new();
    // The first coin: the smallest worth the seller's payment and a little more (what comes back must not be dust).
    let first_needs = pay + dust;
    // (The market fee and the network fee come from the other coins: what comes back on output 0 must be exactly the first
    // coin less the seller's payment, or the item wouldn't land at the start of output 2.)
    let buy_est = fee + fee_of(4, &vec![(0u64, s.own.clone()); 5]) + dust;
    let total: u64 = clean.iter().map(|u| u.value).sum();
    let pick = clean.iter().position(|u| u.value >= first_needs && total - u.value >= buy_est);
    let (first, more): (Utxo, Vec<Utxo>) = match pick {
        Some(i) => {
            let f = clean.remove(i);
            (f, clean)
        }
        None => {
            // Join coins first: one coin of `first_needs` and the rest back as a second coin, for the fees.
            let want_rest = fee + fee_of(6, &vec![(0u64, s.own.clone()); 5]) + dust;
            let mut ins: Vec<Utxo> = Vec::new();
            let mut have = 0u64;
            let mut pool = clean.clone();
            pool.sort_by(|a, b| b.value.cmp(&a.value));
            for u in pool {
                if have >= first_needs + want_rest + fee_of(ins.len(), &[(0, s.own.clone()), (0, s.own.clone())]) {
                    break;
                }
                have += u.value;
                ins.push(u);
            }
            let jfee = fee_of(ins.len(), &[(first_needs, s.own.clone()), (0, s.own.clone())]);
            if have < first_needs + want_rest + jfee {
                return Err(no_funds(first_needs + want_rest + jfee));
            }
            let rest = have - first_needs - jfee;
            let spec = vec![arcade_wallet::tx::TxOutSpec { value: first_needs, script: s.own.clone() }, arcade_wallet::tx::TxOutSpec { value: rest, script: s.own.clone() }];
            let version = if s.p.format.segwit { 2 } else { 1 };
            let t = arcade_wallet::tx::sign_keyhash(s.p, version, &ins, &spec, &s.key, wallet::now() as u32)?;
            if !arcade_wallet::tx::verify_keyhash(s.p, &t, &ins) {
                return Err("the joining transaction built doesn't check out: nothing was sent".into());
            }
            plans.push(s.plan(&t, &ins, jfee));
            let a = Utxo { outpoint: OutPoint { txid: t.txid, vout: 0 }, value: first_needs, script: s.own.clone() };
            let b = Utxo { outpoint: OutPoint { txid: t.txid, vout: 1 }, value: rest, script: s.own.clone() };
            (a, vec![b])
        }
    };
    // Outputs before change, and the coins that pay the fee and the network fee.
    let mut outs: Vec<(u64, Vec<u8>)> = vec![(first.value - pay, s.own.clone()), (pay, seller_script.clone()), (item_value, s.own.clone())];
    if fee > 0 {
        outs.push((fee, fee_to.to_vec()));
    }
    let mut extra: Vec<Utxo> = Vec::new();
    let mut have = 0u64;
    let mut pool = more;
    pool.sort_by(|a, b| b.value.cmp(&a.value));
    for u in pool {
        if have >= fee + fee_of(2 + extra.len(), &outs) + dust {
            break;
        }
        have += u.value;
        extra.push(u);
    }
    let nfee = fee_of(2 + extra.len(), &[outs.clone(), vec![(have, s.own.clone())]].concat());
    if have < fee + nfee {
        return Err(no_funds(pay + fee + nfee));
    }
    let nfee = if have - fee - nfee >= dust {
        outs.push((have - fee - nfee, s.own.clone()));
        nfee
    } else {
        // (Too little for change: it goes to the network fee.)
        have - fee
    };
    // Inputs: the first coin, the item (the seller's signature), the rest; signed SIGHASH_ALL by this wallet's key.
    let (version, lock_time) = (ps.tx.version, ps.tx.lock_time);
    let mut ins: Vec<(OutPoint, u32, Vec<u8>)> = vec![(first.outpoint, u32::MAX, Vec::new()), (item_in.prevout, item_in.sequence, [push(&sig), push(&pk)].concat())];
    ins.extend(extra.iter().map(|u| (u.outpoint, u32::MAX, Vec::new())));
    let shape = legacy::Shape {
        version,
        time: None,
        inputs: ins.iter().map(|(op, seq, _)| legacy::In { prevout: *op, sequence: *seq }).collect(),
        outputs: outs.clone(),
        lock_time,
    };
    let pubkey = PublicKey::from_secret_key(SECP256K1, &s.key).serialize();
    for i in (0..ins.len()).filter(|i| *i != 1) {
        let digest = legacy::sighash(&shape, i, &s.own, legacy::ALL)?;
        let sig = legacy::sign_for(s.p, &s.key, &digest, legacy::ALL);
        ins[i].2 = [push(&sig), push(&pubkey)].concat();
    }
    let raw = tx_bytes(version, &ins, &outs, lock_time);
    let t = Tx::parse_with(&raw, &s.p.format).map_err(|_| "the transaction built doesn't read back".to_string())?;
    let item_coin = Utxo { outpoint: item_in.prevout, value: item_value, script: seller_script.clone() };
    let mut spent = vec![first.clone(), item_coin];
    spent.extend(extra.iter().cloned());
    // Every signature, the seller's too.
    arcade_wallet::verify::all(s.p, &t, &spent).map_err(|(i, e)| format!("the transaction doesn't check out at input {i} ({e:?}): nothing was sent"))?;
    // The layout: what comes back plus the seller's payment is exactly the first coin, so the item lands at the start of
    // output 2; the fee (if any) is paid as asked.
    let fee_ok = fee == 0 || t.outputs.get(3).is_some_and(|o| o.value == fee && o.script_pubkey == fee_to);
    if t.outputs[0].value + t.outputs[1].value != first.value || t.outputs[2].value != item_value || t.outputs[2].script_pubkey != s.own || !fee_ok {
        return Err("the transaction built isn't laid out as it must be: nothing was sent".into());
    }
    let mine: Vec<Utxo> = [vec![first], extra].concat();
    plans.push(plan_keeping(s, &t, &mine, nfee, 2));
    let jfee: u64 = plans.iter().take(plans.len() - 1).map(|p| p.fee).sum();
    Ok(Done { plans, network: nfee + jfee, checked, pay, seller: seller_script })
}

/// Builds the mint of game `tag`'s item `id` from its live mint offer (`psbt`: the offer the page was given; it must
/// still be the live one). Nothing is held for anyone: whoever's mint reaches the mempool first has the item.
pub fn mint(w: &Wallet, mesh: &Mesh, chain: &str, tag: &str, id: &str, psbt: Option<&str>) -> Result<(Buy, Value), String> {
    chain_ok(chain)?;
    let c = item_of(mesh, chain, tag, id)?.ok_or("that isn't one of this game's items")?;
    let m = c["mint"].clone();
    if !m.is_object() || c["minted"] == true {
        return Err("ALREADY_MINTED: someone minted that item first: mint another one".into());
    }
    if psbt.is_some_and(|x| m["psbt"].as_str() != Some(x.trim())) {
        return Err("ALREADY_MINTED: that item's offer changed: mint another one".into());
    }
    let s = w.signer(chain, None)?;
    // The offer pays the item's holder: the game's owner or a minter.
    let creator_addr = m["to"].as_str().unwrap_or("").to_string();
    let creator = address::script_for_address(s.p, &creator_addr).ok_or("the mint offer's payee isn't valid")?;
    if s.from == creator_addr {
        return Err("you can't mint your own items".into());
    }
    let price = m["price"].as_u64().unwrap_or(0);
    let ps = offer_of(m["psbt"].as_str().unwrap_or(""), s.p)?;
    let done = complete(w, mesh, chain, &s, &ps, 0, &creator)?;
    if done.seller != creator || done.pay < price {
        return Err("the mint offer doesn't pay the creator what it says".into());
    }
    let shown = json!({
        "item": id, "name": name_of(&c), "price": wallet::fmt_amount(done.pay), "creator": creator_addr,
        "network": wallet::fmt_amount(done.network), "total": wallet::fmt_amount(done.pay + done.network),
        "joins": done.plans.len() > 1, "checked": done.checked, "unit": s.c.unit, "test": c["test"],
    });
    Ok((Buy { chain: chain.into(), plans: done.plans, mint: true }, shown))
}

/// The buy's plan, without counting the item's output as change to spend.
fn plan_keeping(s: &Signer, t: &Tx, ins: &[Utxo], fee: u64, keep: usize) -> Plan {
    s.plan_except(t, ins, fee, &[keep])
}

/// Sends a built buy, its transactions in order.
pub fn send_buy(w: &Wallet, mesh: &Mesh, b: Buy) -> Result<Value, String> {
    if w.locked() {
        return Err("the wallet is locked".into());
    }
    let mut txids = Vec::new();
    let last = b.plans.len().saturating_sub(1);
    for (i, p) in b.plans.iter().enumerate() {
        match w.send(mesh, &b.chain, p, Vec::new()) {
            Ok(t) => txids.push(t),
            // The item's coin spent already by someone else's transaction: nothing of this wallet's was spent by it (a
            // joining transaction sent first only joined this wallet's own coins).
            Err(e) if i == last && taken(&e) => {
                return Err(if b.mint { "ALREADY_MINTED: someone minted that item first: mint another one" } else { "someone bought that item first" }.into());
            }
            Err(e) => return Err(e),
        }
    }
    Ok(json!({"txid": txids.last(), "txids": txids}))
}

/// Whether a send was refused because one of its coins is spent already (by another transaction in the mempool or a
/// block).
fn taken(e: &str) -> bool {
    let e = e.to_ascii_lowercase();
    ["missing inputs", "missingorspent", "already spent", "conflict", "double spend", "double-spend", "bad-txns-inputs", "spent"].iter().any(|w| e.contains(w))
}

/// The reason code a page is given with an error (the game shows its own words for these), when the error names one.
pub fn reason(e: &str) -> Option<&'static str> {
    ["SOLD_OUT", "ALREADY_MINTED", "NO_FUNDS"].into_iter().find(|r| e.contains(r))
}

/// What a page passes to send an inscription (Delist, gifts) or pay an item's fee: give.rs's request.
pub fn give_request(chain: &str, id: &str, to: &str, pay: Option<(&str, u64)>) -> Value {
    let mut q = json!({"chain": chain, "what": "inscription", "id": id, "to": to});
    if let Some((a, v)) = pay {
        q["pay_to"] = json!(a);
        q["pay"] = json!(v);
    }
    q
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An op is signed as the arcades' index checks it (Arcade V1 arcade_ledger::hdplay::signed): the body less its
    /// `,"sig":"…"}` and with `}` back is the text, signed by the reveal's key as a Dogecoin message.
    #[test]
    fn ops_are_signed_last() {
        let k = secp256k1::SecretKey::from_slice(&[7u8; 32]).unwrap();
        let addr = arcade_wallet::keys::p2pkh_address(&k.public_key(SECP256K1), 0x1e);
        let op = "{\"p\":\"hdplay\",\"op\":\"save\",\"tag\":\"dogecraft\",\"map\":\"3.dogemap\",\"rev\":1,\"d\":\"x\"}";
        for body in [op.to_string(), format!("{op}\n")] {
            let b = String::from_utf8(sign_op(&k, "application/json", body.as_bytes())).unwrap();
            let head = b.strip_suffix("\"}").unwrap();
            let at = head.rfind(",\"sig\":\"").unwrap();
            let (text, sig) = (format!("{}}}", &head[..at]), &head[at + 8..]);
            assert_eq!(text, op);
            assert!(arcade_wallet::keys::verifymessage(&addr, sig, SIG_MAGIC, &text));
            assert!(b.len() <= op.len() + SIG_ROOM, "{}", b.len() - op.len());
            assert!(serde_json::from_str::<Value>(&b).is_ok_and(|v| v["sig"].is_string()));
        }
        // Not an op, not JSON, or signed already: as it is.
        for (ct, b) in [("application/json", r#"{"p":"other","op":"save"}"#), ("text/plain", op), ("application/json", r#"{"p":"hdplay","op":"save","sig":"x"}"#)] {
            assert_eq!(sign_op(&k, ct, b.as_bytes()), b.as_bytes());
        }
    }

    #[test]
    fn fees() {
        let g = json!({"fee_bps": 100, "fee_min": 1_000_000});
        assert_eq!(least_fee(&g, 2_500_000_000), 25_000_000);
        assert_eq!(least_fee(&g, 50_000_000), 1_000_000);
        assert_eq!(least_fee(&json!({"fee_bps": 0, "fee_min": 1_000_000}), 50_000_000), 0, "a game with no fee");
        assert_eq!(least_fee(&json!({"fee_bps": 250, "fee_min": 5_000_000}), 1_000_000_000), 25_000_000);
        assert!(chain_ok("doge").is_ok() && chain_ok("pep").is_err());
        assert!(tag_of(&json!({})).is_err(), "no default game");
        assert_eq!(tag_of(&json!({"tag": "spacegame"})).unwrap(), "spacegame");
        assert_eq!(tag_of(&json!({"tag": "packs"})).unwrap(), "packs");
        assert!(tag_of(&json!({"tag": "Bad Tag"})).is_err());
        assert_eq!(reason("explorer.hdplay_pick: SOLD_OUT: nothing of that kind and tier can be minted now"), Some("SOLD_OUT"));
        assert!(taken("the arcade didn't take it: bad-txns-inputs-missingorspent") && !taken("min relay fee not met"));
    }

    /// The creator's small mint offer (as hdplay.sign_offers writes it: no previous transaction) reads here, and the
    /// transaction completed around it in the one-coin layout passes every signature check, the creator's included.
    #[test]
    fn a_small_mint_offer_completes_and_verifies() {
        use arcade_wallet::keys::p2pkh_script_for;
        let p: &'static arcade_chain::params::ChainParams = &arcade_chain::params::DOGECOIN_MAIN;
        let (ck, bk) = (secp256k1::SecretKey::from_slice(&[1; 32]).unwrap(), secp256k1::SecretKey::from_slice(&[2; 32]).unwrap());
        let (cp, bp) = (PublicKey::from_secret_key(SECP256K1, &ck), PublicKey::from_secret_key(SECP256K1, &bk));
        let (creator, buyer) = (p2pkh_script_for(&cp), p2pkh_script_for(&bp));
        let op = |n: u8, v: u32| OutPoint { txid: Hash256([n; 32]), vout: v };
        let (item_coin, price) = (Utxo { outpoint: op(7, 1), value: 100_000, script: creator.clone() }, 500_000_000u64);
        // The offer: input 1 the item, output 1 the creator's price, SINGLE|ANYONECANPAY.
        let zero = OutPoint { txid: Hash256::ZERO, vout: 0 };
        let shape = legacy::Shape { version: 1, time: None, inputs: vec![legacy::In { prevout: zero, sequence: u32::MAX }, legacy::In { prevout: item_coin.outpoint, sequence: u32::MAX }],
                                    outputs: vec![(0, Vec::new()), (price, creator.clone())], lock_time: 0 };
        let csig = legacy::sign(&ck, &legacy::sighash(&shape, 1, &creator, SINGLE_ANYONECANPAY).unwrap(), SINGLE_ANYONECANPAY);
        let mut b = b"psbt\xff".to_vec();
        psbt_kv(&mut b, &[0], &legacy::serialize(&shape, &[]));
        b.extend([0, 0]);
        psbt_kv(&mut b, &[&[2u8][..], &cp.serialize()[..]].concat(), &csig);
        b.extend([0, 0, 0]);
        use base64::Engine;
        let ps = offer_of(&base64::engine::general_purpose::STANDARD.encode(&b), p).unwrap();
        assert!(ps.coin(1).is_none(), "small: its coin is read from the arcades");
        let (pk, sig) = ps.inputs[1].iter().find(|(k, _)| k.first() == Some(&2)).map(|(k, v)| (k[1..].to_vec(), v.clone())).unwrap();
        // Completed as complete() does: the buyer's coin first, the item second, a coin for the network fee third.
        let (first, extra) = (Utxo { outpoint: op(8, 0), value: 600_000_000, script: buyer.clone() }, Utxo { outpoint: op(9, 0), value: 50_000_000, script: buyer.clone() });
        let outs = vec![(first.value - price, buyer.clone()), (price, creator.clone()), (item_coin.value, buyer.clone()), (49_000_000, buyer.clone())];
        let mut ins = vec![(first.outpoint, u32::MAX, Vec::new()), (item_coin.outpoint, u32::MAX, [push(&sig), push(&pk)].concat()), (extra.outpoint, u32::MAX, Vec::new())];
        let full = legacy::Shape { version: 1, time: None, inputs: ins.iter().map(|(o, s, _)| legacy::In { prevout: *o, sequence: *s }).collect(), outputs: outs.clone(), lock_time: 0 };
        for i in [0, 2] {
            let s = legacy::sign_for(p, &bk, &legacy::sighash(&full, i, &buyer, legacy::ALL).unwrap(), legacy::ALL);
            ins[i].2 = [push(&s), push(&bp.serialize())].concat();
        }
        let t = Tx::parse_with(&tx_bytes(1, &ins, &outs, 0), &p.format).unwrap();
        arcade_wallet::verify::all(p, &t, &[first.clone(), item_coin.clone(), extra.clone()]).unwrap();
        assert_eq!(t.outputs[0].value + t.outputs[1].value, first.value, "the item lands at the start of output 2");
        // Paying the creator less than signed breaks the creator's signature.
        let mut cheap = outs.clone();
        cheap[1].0 -= 1;
        let t2 = Tx::parse_with(&tx_bytes(1, &ins, &cheap, 0), &p.format).unwrap();
        assert!(arcade_wallet::verify::all(p, &t2, &[first, item_coin, extra]).is_err());
    }
}
