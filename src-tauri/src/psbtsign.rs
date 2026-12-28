//! signPsbt for websites and on-chain pages: read a PSBT (BIP 174), say in plain words what it does, sign this wallet's
//! own coins in it, hand it back. The reading and signing is Arcade V1's website signer (arcaded psbt.rs), on the
//! shared crates; what is new here is the request shapes sites use and the review the user sees.
//!
//! What a site may ask for, per input it names:
//!   0x01 ALL                     a buy, a payment: every input and output fixed. Finalized unless the site says not.
//!   0x81 ALL|ANYONECANPAY        a bid: this coin pays these outputs; others may add coins. Left partly signed.
//!   0x83 SINGLE|ANYONECANPAY     a listing: this coin goes to whoever completes the transaction, so long as the output
//!                                at the same place pays what it says. Never finalized (the buyer completes it).
//! NONE (0x02, 0x82) and anything else is refused: a signature that fixes no output can be spent anywhere.
//!
//! Every input signed must carry its whole previous transaction (`non_witness_utxo`) matching its txid, so the
//! amounts are the real ones, and must be an unspent coin of this wallet as the arcade sees it. A coin carrying an
//! inscription or token is said so, by name, on the sheet. Nothing is broadcast here.
use crate::mesh::Mesh;
use crate::wallet::{self, WChain};
use arcade_chain::params::ChainParams;
use arcade_chain::{OutPoint, Tx};
use arcade_wallet::legacy;
use arcade_wallet::psbt::{get, read_map, write_map, Map, MAGIC};
use secp256k1::{PublicKey, SecretKey, SECP256K1};
use serde_json::{json, Value};

const IN_NON_WITNESS_UTXO: u8 = 0x00;
const IN_PARTIAL_SIG: u8 = 0x02;
const IN_SIGHASH: u8 = 0x03;
const IN_REDEEM_SCRIPT: u8 = 0x04;
const IN_FINAL_SCRIPTSIG: u8 = 0x07;
const IN_DROPPED_ON_FINAL: [u8; 5] = [IN_PARTIAL_SIG, IN_SIGHASH, IN_REDEEM_SCRIPT, 0x05, 0x06];
/// Most OP_DROPs a reveal lock may have (one per envelope push).
const REVEAL_MOST_DROPS: usize = 200;
/// Most PSBTs signed on one yes, and most inputs in one. (500: a game's drop of 10,000 items is 20 yeses. Above
/// 20 the sheet asks "are you sure?" in bold, ui/app.js psbt sheet.)
pub const MOST_PSBTS: usize = 500;
const MOST_INPUTS: usize = 500;

#[derive(Debug, Clone)]
pub struct Psbt {
    pub tx: Tx,
    pub global: Map,
    pub inputs: Vec<Map>,
    pub outputs: Vec<Map>,
    p: &'static ChainParams,
}

impl Psbt {
    pub fn parse(b: &[u8], p: &'static ChainParams) -> Result<Psbt, String> {
        if b.len() > arcade_wallet::psbt::MOST_BYTES {
            return Err("the PSBT is too large".into());
        }
        if !b.starts_with(MAGIC) {
            return Err("that isn't a PSBT".into());
        }
        let mut at = MAGIC.len();
        let global = read_map(b, &mut at)?;
        let raw = get(&global, &[0x00]).ok_or("the PSBT has no transaction")?;
        let tx = Tx::parse_with(raw, &p.format).map_err(|e| format!("the PSBT's transaction: {e:?}"))?;
        if tx.inputs.iter().any(|i| !i.script_sig.is_empty() || !i.witness.is_empty()) {
            return Err("the PSBT's transaction must come unsigned".into());
        }
        if tx.inputs.len() > MOST_INPUTS {
            return Err(format!("the PSBT has more than {MOST_INPUTS} inputs"));
        }
        let mut inputs = Vec::new();
        for _ in 0..tx.inputs.len() {
            inputs.push(read_map(b, &mut at)?);
        }
        let mut outputs = Vec::new();
        for _ in 0..tx.outputs.len() {
            outputs.push(read_map(b, &mut at)?);
        }
        if at != b.len() {
            return Err("the PSBT has bytes after its end".into());
        }
        Ok(Psbt { tx, global, inputs, outputs, p })
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        write_map(&mut out, &self.global);
        for m in self.inputs.iter().chain(self.outputs.iter()) {
            write_map(&mut out, m);
        }
        out
    }

    /// Input `i`'s coin (value, script), from its own previous transaction, only when that hashes to its txid.
    pub fn coin(&self, i: usize) -> Option<(u64, Vec<u8>)> {
        let prevout = self.tx.inputs[i].prevout;
        get(&self.inputs[i], &[IN_NON_WITNESS_UTXO])
            .and_then(|raw| Tx::parse_with(raw, &self.p.format).ok())
            .filter(|prev| prev.txid == prevout.txid)
            .and_then(|prev| prev.outputs.get(prevout.vout as usize).map(|o| (o.value, o.script_pubkey.clone())))
    }

    pub fn finalized(&self, i: usize) -> bool {
        get(&self.inputs[i], &[IN_FINAL_SCRIPTSIG]).is_some()
    }

    /// The hash type the PSBT itself names for input `i`, if any.
    pub fn named_sighash(&self, i: usize) -> Option<u32> {
        get(&self.inputs[i], &[IN_SIGHASH]).filter(|v| v.len() == 4).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
    }

    fn shape(&self) -> legacy::Shape {
        legacy::Shape {
            version: self.tx.version,
            time: self.tx.time,
            inputs: self.tx.inputs.iter().map(|i| legacy::In { prevout: i.prevout, sequence: i.sequence }).collect(),
            outputs: self.tx.outputs.iter().map(|o| (o.value, o.script_pubkey.clone())).collect(),
            lock_time: self.tx.lock_time,
        }
    }

    fn put_partial(&mut self, i: usize, pubkey: &[u8; 33], sig: Vec<u8>) {
        let mut k = vec![IN_PARTIAL_SIG];
        k.extend_from_slice(pubkey);
        let m = &mut self.inputs[i];
        m.retain(|(x, _)| x != &k);
        m.push((k, sig));
    }

    /// Sign input `i`, a P2PKH coin of `pubkey`'s, with `hash_type`; `finalize`: write its final scriptSig.
    pub fn sign_input(&mut self, i: usize, key: &SecretKey, pubkey: &[u8; 33], hash_type: u32, finalize: bool) -> Result<(), String> {
        let (_, script) = self.coin(i).ok_or(format!("input {i} doesn't carry its previous transaction (or it doesn't match the txid)"))?;
        if script != p2pkh(pubkey) {
            return Err(format!("input {i} isn't this wallet's coin"));
        }
        if self.finalized(i) {
            return Err(format!("input {i} is already signed"));
        }
        let digest = legacy::sighash(&self.shape(), i, &script, hash_type)?;
        let sig = legacy::sign_for(self.p, key, &digest, hash_type);
        if finalize {
            let m = &mut self.inputs[i];
            m.retain(|(k, _)| !IN_DROPPED_ON_FINAL.contains(&k[0]));
            let mut ss = Vec::new();
            push(&mut ss, &sig);
            push(&mut ss, pubkey);
            m.push((vec![IN_FINAL_SCRIPTSIG], ss));
        } else {
            self.put_partial(i, pubkey, sig);
        }
        Ok(())
    }

    /// Whether input `i` is an inscription's reveal (D:// style) locked to `mine`, this wallet's P2PKH; says why not.
    pub fn reveal_check(&self, i: usize, mine: &[u8]) -> Result<(), String> {
        let (_, script) = self.coin(i).ok_or(format!("input {i} doesn't carry its previous transaction (or it doesn't match the txid)"))?;
        if self.finalized(i) {
            return Err(format!("input {i} is already signed"));
        }
        let lock = get(&self.inputs[i], &[IN_REDEEM_SCRIPT]).ok_or(format!("input {i} isn't this wallet's coin"))?;
        if script != arcade_ledger::address::p2sh_script(&arcade_ledger::address::hash160(lock)) {
            return Err(format!("input {i}'s redeem script isn't the one its coin is locked to"));
        }
        if reveal_tail(lock) != Some(mine) {
            return Err(format!("input {i} isn't this wallet's coin, nor an inscription reveal locked to this wallet's key"));
        }
        Ok(())
    }

    /// Sign input `i` as an inscription reveal: ALL over the P2PKH after OP_CODESEPARATOR, left partly signed.
    pub fn sign_reveal(&mut self, i: usize, key: &SecretKey, pubkey: &[u8; 33]) -> Result<(), String> {
        let mine = p2pkh(pubkey);
        self.reveal_check(i, &mine)?;
        let digest = legacy::sighash(&self.shape(), i, &mine, legacy::ALL)?;
        let sig = legacy::sign_for(self.p, key, &digest, legacy::ALL);
        self.put_partial(i, pubkey, sig);
        Ok(())
    }

    /// The whole signed transaction, when every input has its final scriptSig.
    pub fn extract(&self) -> Option<Vec<u8>> {
        let sigs: Option<Vec<Vec<u8>>> = self.inputs.iter().map(|m| get(m, &[IN_FINAL_SCRIPTSIG]).map(<[u8]>::to_vec)).collect();
        sigs.map(|s| legacy::serialize(&self.shape(), &s))
    }
}

fn push(out: &mut Vec<u8>, data: &[u8]) {
    out.push(data.len() as u8);
    out.extend_from_slice(data);
}

/// The P2PKH after OP_CODESEPARATOR in a reveal lock: 6b 6b, 75 x n, 6c 6c, ab, 76 a9 14 <20> 88 ac.
fn reveal_tail(lock: &[u8]) -> Option<&[u8]> {
    let n = lock.len().checked_sub(2 + 2 + 1 + 25)?;
    if !(1..=REVEAL_MOST_DROPS).contains(&n) || lock[..2] != [0x6b, 0x6b] || lock[2..2 + n].iter().any(|b| *b != 0x75) || lock[2 + n..5 + n] != [0x6c, 0x6c, 0xab] {
        return None;
    }
    let tail = &lock[5 + n..];
    (tail[..3] == [0x76, 0xa9, 0x14] && tail[23..] == [0x88, 0xac]).then_some(tail)
}

pub fn p2pkh(pubkey: &[u8]) -> Vec<u8> {
    let h = arcade_ledger::address::hash160(pubkey);
    let mut s = vec![0x76, 0xa9, 0x14];
    s.extend_from_slice(&h);
    s.extend_from_slice(&[0x88, 0xac]);
    s
}

/// What a hash type lets happen, in words.
pub fn hash_words(h: u32) -> &'static str {
    match h {
        legacy::ALL => "This signature fixes every coin and every payment in the transaction.",
        legacy::ALL_ANYONECANPAY => "A bid: your coin pays every payment listed. Others may add coins, never change what is paid.",
        legacy::SINGLE_ANYONECANPAY => "A listing: whoever completes this transaction gets this coin and what it holds, so long as they pay you the amount shown beside it.",
        _ => "",
    }
}

/// One input to sign: (index, hash type, an inscription reveal).
pub type Sign = (usize, u32, bool);

/// Which inputs to sign, from the shapes sites send:
///   {signInputs: [0, 2], sighashTypes: [1, 131]}            (DogeFeed; sighashTypes per input, or one for all)
///   {toSignInputs | inputToSign | inputsToSign: [{index | inputIndex, sighashType | sighashTypes: [h]}]}  (UniSat, V1)
///   nothing: every input that is this wallet's coin, with the hash type the PSBT names (ALL when none).
pub fn which(ps: &Psbt, req: &Value, mine: &[u8]) -> Result<Vec<Sign>, String> {
    let n = ps.inputs.len();
    let mut want: Vec<(usize, Option<u32>)> = Vec::new();
    let num = |v: &Value| v.as_u64().map(|x| x as usize).ok_or_else(|| "an input index is not a number".to_string());
    if let Some(list) = req["signInputs"].as_array() {
        let types = &req["sighashTypes"];
        for (k, v) in list.iter().enumerate() {
            let h = match types {
                Value::Array(a) => a.get(k).and_then(Value::as_u64).map(|x| x as u32),
                Value::Number(x) => x.as_u64().map(|x| x as u32),
                _ => None,
            };
            want.push((num(v)?, h));
        }
    } else if let Some(list) = ["toSignInputs", "inputToSign", "inputsToSign"].iter().find_map(|k| req[*k].as_array()) {
        for v in list {
            let i = num(if v.is_object() { if v["index"].is_null() { &v["inputIndex"] } else { &v["index"] } } else { v })?;
            let h = v["sighashType"].as_u64().or_else(|| v["sighashTypes"].as_array().and_then(|a| a.first()).and_then(Value::as_u64)).map(|x| x as u32);
            want.push((i, h));
        }
    } else {
        for i in 0..n {
            if ps.coin(i).is_some_and(|(_, s)| s == mine) && !ps.finalized(i) {
                want.push((i, None));
            }
        }
        if want.is_empty() {
            return Err("nothing in this PSBT is this wallet's to sign".into());
        }
    }
    if want.is_empty() {
        return Err("no inputs named to sign".into());
    }
    let mut out: Vec<Sign> = Vec::new();
    for (i, h) in want {
        if i >= n {
            return Err(format!("there is no input {i}"));
        }
        if out.iter().any(|x| x.0 == i) {
            return Err(format!("input {i} is named twice"));
        }
        let named = ps.named_sighash(i);
        let h = h.or(named).unwrap_or(legacy::ALL);
        if named.is_some_and(|x| x != h) {
            return Err(format!("input {i}: the PSBT says sighash {:#04x}, the request {h:#04x}", named.unwrap_or(0)));
        }
        if ![legacy::ALL, legacy::ALL_ANYONECANPAY, legacy::SINGLE_ANYONECANPAY].contains(&h) {
            return Err(format!("input {i}: sighash {h:#04x} is never signed here (only 0x01 ALL, 0x81 ALL|ANYONECANPAY and 0x83 SINGLE|ANYONECANPAY; NONE would let anyone spend it anywhere)"));
        }
        if h == legacy::SINGLE_ANYONECANPAY && i >= ps.tx.outputs.len() {
            return Err(format!("input {i} is signed SINGLE but has no output {i} to pay it"));
        }
        let ours = ps.coin(i).is_some_and(|(_, s)| s == mine);
        if !ours {
            ps.reveal_check(i, mine)?;
            if h != legacy::ALL {
                return Err(format!("input {i} is an inscription reveal: it is signed with ALL only"));
            }
        } else if ps.finalized(i) {
            return Err(format!("input {i} is already signed"));
        }
        out.push((i, h, !ours));
    }
    Ok(out)
}

/// The PSBT text a request carries: psbtHex, psbt or psbtBase64 (hex or base64).
pub fn text_of(req: &Value) -> Result<Vec<u8>, String> {
    let t = ["psbtHex", "psbt", "psbtBase64"].iter().find_map(|k| req[*k].as_str()).ok_or("psbtHex required (the PSBT, in hex or base64)")?;
    arcade_wallet::psbt::decode_text(t)
}

/// What this wallet knows of its coins for the review: each unspent coin, whether it is free to spend, and the
/// inscriptions sitting on coins (txid:vout -> ids).
pub struct Known {
    pub coins: Vec<(OutPoint, u64, bool)>,
    pub held: std::collections::HashMap<String, Vec<String>>,
    pub held_read: bool,
}

pub fn known(w: &wallet::Wallet, mesh: &Mesh, c: &WChain, address: &str) -> Result<Known, String> {
    let coins = w.unspent(mesh, c.key, address)?;
    let mut held: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut held_read = true;
    let mut offset = 0u64;
    loop {
        match mesh.x(c.key, "explorer.held", json!({"address": address, "offset": offset, "limit": 500})) {
            Ok(v) => {
                let items = v["items"].as_array().cloned().unwrap_or_default();
                for i in &items {
                    let at = i["at"].as_str().unwrap_or("");
                    let mut parts = at.split(':');
                    if let (Some(t), Some(o)) = (parts.next(), parts.next()) {
                        held.entry(format!("{t}:{o}")).or_default().push(i["id"].as_str().unwrap_or("").to_string());
                    }
                }
                offset += items.len() as u64;
                if items.is_empty() || offset >= v["total"].as_u64().unwrap_or(0) || offset >= 5000 {
                    break;
                }
            }
            Err(_) => {
                held_read = false;
                break;
            }
        }
    }
    Ok(Known { coins, held, held_read })
}

/// The review of one PSBT for the sheet; refuses one whose coins aren't this wallet's unspent ones.
pub fn review(ps: &Psbt, signs: &[Sign], c: &WChain, mine: &[u8], k: &Known, label: Option<&str>) -> Result<Value, String> {
    let p = ps.p;
    let fmt = wallet::fmt_amount;
    let mut from_you = 0u64;
    let mut holds_total = 0usize;
    let mut inputs = Vec::new();
    for i in 0..ps.inputs.len() {
        let coin = ps.coin(i);
        let prev = ps.tx.inputs[i].prevout;
        let at = format!("{}:{}", prev.txid.to_hex(), prev.vout);
        let sign = signs.iter().find(|s| s.0 == i);
        let mut holds: Vec<String> = Vec::new();
        if let Some((_, h, reveal)) = sign {
            if !*reveal {
                let (_, value, free) = *k.coins.iter().find(|x| x.0 == prev).ok_or(format!(
                    "input {i} isn't an unspent coin of this wallet as the arcade sees it (spent already, another chain's, or too new): not signed"
                ))?;
                from_you += value;
                holds = k.held.get(&at).cloned().unwrap_or_default();
                if !free && holds.is_empty() {
                    holds.push("an inscription, token or a reward too young to spend".into());
                }
                holds_total += holds.len();
            }
            let _ = h;
        }
        inputs.push(json!({
            "index": i,
            "coin": at,
            "from": coin.as_ref().and_then(|x| arcade_ledger::address::address_of(&x.1, p)),
            "amount": coin.as_ref().map(|x| fmt(x.0)),
            "mine": coin.as_ref().is_some_and(|x| x.1 == mine),
            "sign": sign.is_some(),
            "hash": sign.map(|s| format!("{:#04x}", s.1)),
            "hash_words": sign.map(|s| hash_words(s.1)),
            "reveal": sign.is_some_and(|s| s.2),
            "holds": holds,
        }));
    }
    let mut to_you = 0u64;
    let outputs: Vec<Value> = ps
        .tx
        .outputs
        .iter()
        .enumerate()
        .map(|(n, o)| {
            let me = o.script_pubkey == mine;
            if me {
                to_you += o.value;
            }
            let data = o.script_pubkey.first() == Some(&0x6a);
            json!({"index": n, "amount": fmt(o.value), "mine": me, "data": data,
                   "to": if data { None } else { Some(arcade_ledger::address::address_of(&o.script_pubkey, p).unwrap_or_else(|| format!("a script ({} bytes)", o.script_pubkey.len()))) },
                   "listing_for": signs.iter().find(|s| s.0 == n && s.1 == legacy::SINGLE_ANYONECANPAY).map(|s| s.0)})
        })
        .collect();
    let all_known: Option<u64> = (0..ps.inputs.len()).map(|i| ps.coin(i).map(|c| c.0)).sum();
    let out_total: u64 = ps.tx.outputs.iter().map(|o| o.value).sum();
    let fee = all_known.and_then(|t| t.checked_sub(out_total));
    let listing = signs.iter().any(|s| s.1 == legacy::SINGLE_ANYONECANPAY);
    let mut warn: Vec<String> = Vec::new();
    if holds_total > 0 {
        warn.push(format!("{holds_total} of the coins you sign carr{} an inscription, token or dune: signing hands it over with the coin.", if holds_total == 1 { "ies" } else { "y" }));
    }
    if !k.held_read {
        warn.push("No arcade said which of your coins carry inscriptions: one you sign might.".into());
    }
    if listing {
        warn.push("A listing stays valid until the coin is spent: anyone who pays the price can complete it, even later.".into());
    }
    let summary = if listing {
        let ls: Vec<String> = signs
            .iter()
            .filter(|s| s.1 == legacy::SINGLE_ANYONECANPAY)
            .map(|s| {
                let o = &ps.tx.outputs[s.0];
                let to = arcade_ledger::address::address_of(&o.script_pubkey, p).unwrap_or_default();
                format!("input {} for {} {}{}", s.0, fmt(o.value), c.unit, if o.script_pubkey == mine { " to you".into() } else { format!(" to {to}") })
            })
            .collect();
        format!("You list: {}.", ls.join("; "))
    } else if from_you >= to_you {
        format!("{} {} leave your wallet{}.", fmt(from_you - to_you), c.unit, fee.map(|f| format!(" (the whole transaction's network fee: {} {})", fmt(f), c.unit)).unwrap_or_default())
    } else {
        format!("Your wallet gains {} {}.", fmt(to_you - from_you), c.unit)
    };
    Ok(json!({
        "label": label.map(|l| l.chars().filter(|c| !c.is_control()).take(120).collect::<String>()),
        "inputs": inputs, "outputs": outputs,
        "fee": fee.map(fmt), "from_you": fmt(from_you), "to_you": fmt(to_you),
        "summary": summary, "warn": warn, "listing": listing, "holds": holds_total,
    }))
}

/// Sign what `signs` names. ALL inputs are finalized unless `finalize` is false; bids, listings and reveals never are.
pub fn sign(ps: &mut Psbt, signs: &[Sign], key: &SecretKey, finalize: bool) -> Result<Value, String> {
    let pubkey = PublicKey::from_secret_key(SECP256K1, key).serialize();
    for (i, h, reveal) in signs {
        if *reveal {
            ps.sign_reveal(*i, key, &pubkey)?;
        } else {
            ps.sign_input(*i, key, &pubkey, *h, finalize && *h == legacy::ALL)?;
        }
    }
    let b = ps.serialize();
    use base64::Engine;
    let mut v = json!({"signedPsbtHex": hex::encode(&b), "signedPsbtBase64": base64::engine::general_purpose::STANDARD.encode(&b)});
    if let Some(tx) = ps.extract() {
        v["txHex"] = json!(hex::encode(tx));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcade_chain::encode::write_varint;
    use arcade_chain::params::DOGECOIN_MAIN;

    fn tx_bytes(inputs: &[([u8; 32], u32)], outputs: &[(u64, Vec<u8>)]) -> Vec<u8> {
        let mut t = 1i32.to_le_bytes().to_vec();
        write_varint(&mut t, inputs.len() as u64);
        for (txid, vout) in inputs {
            t.extend_from_slice(txid);
            t.extend_from_slice(&vout.to_le_bytes());
            t.push(0);
            t.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        }
        write_varint(&mut t, outputs.len() as u64);
        for (v, s) in outputs {
            t.extend_from_slice(&v.to_le_bytes());
            write_varint(&mut t, s.len() as u64);
            t.extend_from_slice(s);
        }
        t.extend_from_slice(&0u32.to_le_bytes());
        t
    }

    fn kv(out: &mut Vec<u8>, k: &[u8], v: &[u8]) {
        write_varint(out, k.len() as u64);
        out.extend_from_slice(k);
        write_varint(out, v.len() as u64);
        out.extend_from_slice(v);
    }

    /// A PSBT spending our coin (input 0, 5 DOGE) and someone else's (input 1), paying `outs`.
    fn made(mine: &[u8], other: &[u8], outs: &[(u64, Vec<u8>)], sighash0: Option<u32>) -> (Vec<u8>, OutPoint, OutPoint) {
        let prev = tx_bytes(&[([1u8; 32], 0)], &[(500_000_000, mine.to_vec()), (1_000_000, other.to_vec())]);
        let ptx = Tx::parse(&prev).unwrap();
        let unsigned = tx_bytes(&[(ptx.txid.0, 0), (ptx.txid.0, 1)], outs);
        let mut b = MAGIC.to_vec();
        kv(&mut b, &[0x00], &unsigned);
        b.push(0);
        kv(&mut b, &[IN_NON_WITNESS_UTXO], &prev);
        if let Some(h) = sighash0 {
            kv(&mut b, &[IN_SIGHASH], &h.to_le_bytes());
        }
        b.push(0);
        kv(&mut b, &[IN_NON_WITNESS_UTXO], &prev);
        b.push(0);
        for _ in outs {
            b.push(0);
        }
        (b, OutPoint { txid: ptx.txid, vout: 0 }, OutPoint { txid: ptx.txid, vout: 1 })
    }

    fn keys() -> (SecretKey, [u8; 33]) {
        let key = SecretKey::from_slice(&[7u8; 32]).unwrap();
        (key, PublicKey::from_secret_key(SECP256K1, &key).serialize())
    }

    #[test]
    fn a_listing_is_signed_single_and_left_unfinished() {
        let (key, pk) = keys();
        let (mine, other) = (p2pkh(&pk), p2pkh(&[2u8; 33]));
        let (b, ours, _) = made(&mine, &other, &[(5_000_000_000, mine.clone())], Some(0x83));
        let mut ps = Psbt::parse(&b, &DOGECOIN_MAIN).unwrap();
        let req = json!({"signInputs": [0], "sighashTypes": [0x83]});
        let signs = which(&ps, &req, &mine).unwrap();
        assert_eq!(signs, vec![(0, 0x83, false)]);
        let k = Known { coins: vec![(ours, 500_000_000, false)], held: [(format!("{}:0", ours.txid.to_hex()), vec!["abci0".to_string()])].into(), held_read: true };
        let r = review(&ps, &signs, crate::wallet::chain("doge").unwrap(), &mine, &k, Some("List x")).unwrap();
        assert_eq!(r["listing"], true);
        assert_eq!(r["holds"], 1);
        assert!(r["summary"].as_str().unwrap().contains("50 DOGE to you"), "{}", r["summary"]);
        let out = sign(&mut ps, &signs, &key, true).unwrap();
        assert!(out["txHex"].is_null());
        let again = Psbt::parse(&hex::decode(out["signedPsbtHex"].as_str().unwrap()).unwrap(), &DOGECOIN_MAIN).unwrap();
        assert!(!again.finalized(0), "a listing is never finalized");
        let sig = again.inputs[0].iter().find(|(k, _)| k[0] == IN_PARTIAL_SIG).unwrap().1.clone();
        assert_eq!(*sig.last().unwrap(), 0x83);
        let digest = legacy::sighash(&again.shape(), 0, &mine, 0x83).unwrap();
        assert!(legacy::verify(&pk, &sig, &digest, 0x83));
    }

    #[test]
    fn none_others_coins_and_mismatches_are_refused() {
        let (key, pk) = keys();
        let (mine, other) = (p2pkh(&pk), p2pkh(&[2u8; 33]));
        let (b, ours, _) = made(&mine, &other, &[(400_000_000, other.clone()), (1, other.clone())], None);
        let ps = Psbt::parse(&b, &DOGECOIN_MAIN).unwrap();
        for h in [0x02, 0x82, 0x03, 0x00] {
            assert!(which(&ps, &json!({"signInputs": [0], "sighashTypes": [h]}), &mine).is_err(), "{h:#x}");
        }
        assert!(which(&ps, &json!({"signInputs": [1]}), &mine).is_err(), "someone else's coin");
        assert!(which(&ps, &json!({"signInputs": [5]}), &mine).is_err());
        assert!(which(&ps, &json!({"signInputs": [0, 0]}), &mine).is_err());
        // The PSBT names ALL for input 0; a request for 0x83 doesn't change that.
        let (b2, ..) = made(&mine, &other, &[(1, other.clone())], Some(1));
        assert!(which(&Psbt::parse(&b2, &DOGECOIN_MAIN).unwrap(), &json!({"signInputs": [0], "sighashTypes": [0x83]}), &mine).is_err());
        // A coin the arcade doesn't list as ours and unspent is not signed.
        let signs = which(&ps, &json!({}), &mine).unwrap();
        assert_eq!(signs, vec![(0, 1, false)]);
        let none = Known { coins: vec![], held: Default::default(), held_read: true };
        assert!(review(&ps, &signs, crate::wallet::chain("doge").unwrap(), &mine, &none, None).is_err());
        // A buy (ALL) on every input of ours is finalized, and says what leaves the wallet.
        let k = Known { coins: vec![(ours, 500_000_000, true)], held: Default::default(), held_read: true };
        let r = review(&ps, &signs, crate::wallet::chain("doge").unwrap(), &mine, &k, None).unwrap();
        assert!(r["summary"].as_str().unwrap().starts_with("5 DOGE leave your wallet"), "{}", r["summary"]);
        assert_eq!(r["fee"], "1.00999999");
        let mut ps = ps;
        sign(&mut ps, &signs, &key, true).unwrap();
        assert!(ps.finalized(0));
        let (b3, ..) = made(&mine, &other, &[(1, other.clone())], None);
        let mut ps3 = Psbt::parse(&b3, &DOGECOIN_MAIN).unwrap();
        sign(&mut ps3, &signs, &key, false).unwrap();
        assert!(!ps3.finalized(0), "autoFinalized false leaves it partly signed");
    }
}
