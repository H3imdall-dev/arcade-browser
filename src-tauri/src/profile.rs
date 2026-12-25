//! The user's public profile, as Arcade's People → My profile publishes it: an A:// profile record on the ARCADE chain
//! (display name, about, link, picture), and the proofs that the wallet holds each address shown on the card (A:// op 7,
//! walletproofs.rs in Arcade), each signed by that address's own key. Read back from the mesh the way any arcade reads it.

use crate::wallet::{self, Wallet};
use crate::{AppState, web3};
use arcade_ledger::aproto;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The ARCADE chain profiles are on: the testnet is the live ARCADE network until mainnet's genesis (2027-01-01).
pub(crate) const CHAIN: &str = "arctest";
/// What a permanent blob pays a started kB on it (arcade-arc blob.rs class_fee_per_kb(Permanent): 4,700 x 7 x 12).
pub const PICTURE_KB: u64 = 394_800;
/// The biggest picture sent (Arcade's own limit for a profile picture).
const PICTURE_MOST: usize = 200_000;
/// Sent proofs are on their way this long before being sent again (Arcade's RESEND_AFTER).
const RESEND: Duration = Duration::from_secs(3600);

type Addr = (String, String);

/// What was sent last, while it isn't in a block yet: the set number, its addresses, when, and for which owner.
static SENT: Mutex<Option<(String, u64, BTreeSet<Addr>, Instant)>> = Mutex::new(None);

fn sent(owner: &str) -> (u64, BTreeSet<Addr>) {
    SENT.lock().unwrap().as_ref().filter(|s| s.0 == owner && s.3.elapsed() < RESEND).map(|s| (s.1, s.2.clone())).unwrap_or_default()
}

/// The profile sent last, while it isn't in a block yet: it isn't paid for twice.
static SENT_CARD: Mutex<Option<(String, Value, Instant)>> = Mutex::new(None);

/// What was sent and the chain's card (`shown`) doesn't say yet.
fn sent_card(owner: &str, shown: &Value) -> Option<Value> {
    let mut s = SENT_CARD.lock().unwrap();
    if s.as_ref().is_some_and(|c| c.0 == owner && c.1 == *shown) {
        *s = None; // it is in a block
    }
    s.as_ref().filter(|c| c.0 == owner && c.2.elapsed() < RESEND).map(|c| c.1.clone())
}

/// The card's profile as the ARCADE chain has it (one shown from another chain isn't on ARCADE yet).
fn on_arcade(card: &Value) -> Value {
    if card["from_home"].is_object() { Value::Null } else { card["profile"].clone() }
}

// ---------------- a picture's blob (arcade-arc blob.rs, merkle.rs, tagged.rs) ----------------

type Hash = [u8; 32];

fn sha(parts: &[&[u8]]) -> Hash {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

/// The Merkle root over 127-byte leaves, the last padded with zeros (RFC 6962's tree).
fn blob_root(bytes: &[u8]) -> Hash {
    fn tree(l: &[Hash]) -> Hash {
        if l.len() == 1 {
            return l[0];
        }
        let k = l.len().next_power_of_two() / 2;
        sha(&[&[1], &tree(&l[..k]), &tree(&l[k..])])
    }
    let leaves: Vec<Hash> = bytes
        .chunks(127)
        .map(|c| {
            let mut leaf = [0u8; 127];
            leaf[..c.len()].copy_from_slice(c);
            sha(&[&[0], &leaf])
        })
        .collect();
    tree(&leaves)
}

/// A blob's id on the ARCADE testnet.
pub fn blob_id(bytes: &[u8]) -> Hash {
    sha(&[b"ARCADE/arctest/blob\0", &blob_root(bytes), &(bytes.len() as u64).to_le_bytes()])
}

/// The output that brings a permanent, plain blob of type `kind`.
fn blob_script(bytes: &[u8], kind: &str) -> Vec<u8> {
    let mut d = b"ablb".to_vec();
    d.extend_from_slice(&blob_root(bytes));
    d.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    d.extend_from_slice(&[0, 0]);
    d.extend_from_slice(kind.as_bytes());
    arcade_wallet::tx::op_return(&d)
}

/// A picture's type from its first bytes (none: not a picture a page shows).
pub fn picture_type(b: &[u8]) -> Option<&'static str> {
    Some(match b {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return None,
    })
}

// ---------------- reading ----------------

fn read(s: &AppState, op: &str, args: Value) -> Result<Value, String> {
    s.mesh.x(CHAIN, "explorer.arc_ledger", json!({"op": op, "args": args}))
}

/// The profile card of `owner` (an ARCADE address), as the chain has it now: what the wallet shows while locked.
pub(crate) fn card_of(s: &AppState, owner: &str) -> Result<Value, String> {
    read(s, "a_profile", json!({"address": owner, "me": owner}))
}

fn pairs(v: &Value) -> BTreeSet<Addr> {
    v.as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_str()?.to_string(), x[1].as_str()?.to_string()))).collect()
}

/// What the mesh last said of the user's profile and followers, shown at once while it is asked again: public records of
/// the ARCADE chain, for one wallet's address.
const KNOWN: &str = "known";
static KNOWING: Mutex<()> = Mutex::new(());

pub fn keep(s: &AppState, owner: &str, what: &str, v: &Value) {
    let _g = KNOWING.lock().unwrap();
    let mut all = crate::read_store(&s.dir, KNOWN);
    if all["owner"] != owner {
        all = json!({"owner": owner});
    }
    if all[what] != *v {
        all[what] = v.clone();
        let _ = crate::write_store(&s.dir, KNOWN, &all);
    }
}

pub fn known(s: &AppState, owner: &str, what: &str) -> Result<Value, String> {
    let mut all = crate::read_store(&s.dir, KNOWN);
    if all["owner"] != owner || all[what].is_null() {
        return Err("nothing kept".into());
    }
    Ok(all[what].take())
}

pub fn forget(dir: &std::path::Path) {
    let _ = std::fs::remove_file(dir.join(format!("{KNOWN}.json")));
}

/// The card as everyone sees it (`kept`: as it was last, without asking), and this wallet's addresses with what the card shows of each: "verified" (its proof is on
/// the chain), "waiting" (sent, not in a block yet), "removed" (taken off by the user) or "new" (not published yet).
pub fn state(s: &AppState, kept: bool) -> Result<Value, String> {
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    let owner = s.wallet.row_address(CHAIN, None)?;
    if kept {
        let mut k = known(s, &owner, "profile")?;
        return shown(s, &owner, k["card"].take(), k["chain"].take(), k["fee_per_kb"].as_u64(), k["have"].as_u64(), true);
    }
    let (card, chain, fee, have) = std::thread::scope(|t| {
        let a = t.spawn(|| read(s, "a_profile", json!({"address": owner, "me": owner})));
        let b = t.spawn(|| read(s, "wallet_state", json!({"address": owner})));
        let c = t.spawn(|| s.mesh.ask(json!({"do": "fee", "chain": CHAIN}), Vec::new())?.json());
        let d = s.wallet.balance(&s.mesh, CHAIN, &owner);
        let gone = || "the mesh thread stopped".to_string();
        (a.join().unwrap_or_else(|_| Err(gone())), b.join().unwrap_or_else(|_| Err(gone())), c.join().unwrap_or_else(|_| Err(gone())), d)
    });
    let (card, chain, fee, have) = (card?, chain?, fee.ok().and_then(|f| f["fee_per_kb"].as_u64()), have.ok().map(|h| h.0));
    keep(s, &owner, "profile", &json!({"card": card, "chain": chain, "fee_per_kb": fee, "have": have}));
    shown(s, &owner, card, chain, fee, have, false)
}

fn shown(s: &AppState, owner: &str, card: Value, chain: Value, fee: Option<u64>, have: Option<u64>, kept: bool) -> Result<Value, String> {
    let (proven, hidden, (_, out)) = (pairs(&chain["proven"]), s.wallet.hidden()?, sent(owner));
    let rows: Vec<Value> = s
        .wallet
        .addresses_quiet()?
        .into_iter()
        .filter_map(|a| {
            let k = (a.chain.clone(), a.address.clone());
            wallet::chain(&a.chain)?.p?;
            let state = if hidden.contains(&k) { "removed" } else if proven.contains(&k) { "verified" } else if out.contains(&k) { "waiting" } else { "new" };
            Some(json!({"coin": a.chain, "name": a.name, "address": a.address, "label": a.label, "added": a.added, "state": state, "on_chain": proven.contains(&k)}))
        })
        .collect();
    Ok(json!({
        "address": owner, "kept": kept, "sent": sent_card(owner, &on_arcade(&card)), "card": card, "rows": rows,
        "fee_per_kb": fee.unwrap_or(100_000), "picture_kb": PICTURE_KB,
        "have": have,
    }))
}

/// A picture on the chain, by its blob id, checked against it: as a data: address. (Read with the `git` question, which
/// reads any blob: Arcade from PR 170 on.)
pub fn picture(s: &AppState, id: &str) -> Result<String, String> {
    use base64::Engine;
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("not a picture's id".into());
    }
    let b = match s.mesh.ask(json!({"do": "git", "path": format!("/r/git/blob/{id}")}), Vec::new())? {
        crate::mesh::Reply::Bytes { bytes, .. } => bytes,
        crate::mesh::Reply::Json(_) => return Err("no picture came".into()),
    };
    if hex::encode(blob_id(&b)) != id.to_ascii_lowercase() {
        return Err("the arcade sent another picture".into());
    }
    let kind = picture_type(&b).ok_or("not a picture")?;
    Ok(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&b)))
}

// ---------------- publishing ----------------

/// The profile record's JSON, checked as the chain's rules read it.
fn record(name: &str, about: &str, link: &str, picture: Option<&str>) -> Result<String, String> {
    let mut v = serde_json::Map::new();
    for (k, t) in [("n", name), ("b", about), ("u", link), ("p", picture.unwrap_or(""))] {
        if !t.trim().is_empty() {
            v.insert(k.into(), json!(t.trim()));
        }
    }
    let v = Value::Object(v);
    if let Some(p) = aproto::profile_problem(&v) {
        return Err(p.into());
    }
    let t = v.to_string();
    if t.len() > aproto::MAX_PROFILE {
        return Err(format!("the profile is {} bytes; {} at most: shorten the about", t.len(), aproto::MAX_PROFILE));
    }
    Ok(t)
}

/// The proofs to send next: the set number, and the addresses to prove. None when the card already says it all.
///
/// A record of the chain's newest set adds to it, so only what's missing is sent (and proofs another arcade with this
/// wallet published stay). An address to take off needs a new set, which replaces the whole of the old one.
fn next_set(mine: &[Addr], hidden: &BTreeSet<Addr>, on_chain: &BTreeSet<Addr>, last: u64, out: &(u64, BTreeSet<Addr>), now: u64) -> Option<(u64, Vec<Addr>)> {
    let want: Vec<Addr> = mine.iter().filter(|a| !hidden.contains(*a)).cloned().collect();
    let newest = last.max(out.0);
    // What the card will show once everything sent is in a block.
    let will: BTreeSet<Addr> = if out.0 > last { out.1.clone() } else { on_chain.union(&out.1).cloned().collect() };
    if will.iter().any(|a| hidden.contains(a)) {
        return Some((now.max(newest + 1), want));
    }
    let missing: Vec<Addr> = want.into_iter().filter(|a| !will.contains(a)).collect();
    (!missing.is_empty()).then(|| (if newest > 0 { newest } else { now }, missing))
}

/// Sends a planned transaction, again for a few seconds when the arcade hasn't seen the one before it yet.
pub fn send(s: &AppState, plan: &wallet::Plan, blob: &[u8]) -> Result<String, String> {
    let mut tries = 0;
    loop {
        match s.wallet.send(&s.mesh, CHAIN, plan, blob.to_vec()) {
            Err(e) if tries < 4 && e.contains("names a coin that doesn't exist") => {
                tries += 1;
                std::thread::sleep(Duration::from_secs(3));
            }
            r => return r,
        }
    }
}

/// Publishes the wallet proofs the card lacks (or takes off what the user removed). {sent, fee, txids}.
pub fn publish_addresses(s: &AppState) -> Result<Value, String> {
    let owner = s.wallet.address(CHAIN)?;
    let chain = read(s, "wallet_state", json!({"address": owner}))?;
    let (on_chain, hidden) = (pairs(&chain["proven"]), s.wallet.hidden()?);
    // The same words in an arcade using the other key scheme: its addresses are on the card. Both at once would leave
    // payments to the @name split over two sets of addresses, so nothing is sent.
    if s.wallet.other_scheme()?.iter().any(|a| on_chain.contains(a)) {
        return Err("your card shows this wallet's addresses from an Arcade that uses the other kind of address paths: change them there".into());
    }
    let out = sent(&owner);
    let Some((set, which)) = next_set(&s.wallet.provable()?, &hidden, &on_chain, chain["last_set"].as_u64().unwrap_or(0), &out, wallet::now()) else {
        return Ok(json!({"sent": 0, "fee": 0, "txids": []}));
    };
    let proofs = s.wallet.proofs(&owner, &which)?;
    let parts: Vec<&[aproto::WalletProof]> = if proofs.is_empty() { vec![&[]] } else { proofs.chunks(aproto::MAX_WALLETS).collect() };
    let (mut txids, mut fee) = (Vec::new(), 0);
    let mut done: BTreeSet<Addr> = if set > out.0 { BTreeSet::new() } else { out.1 };
    for part in parts {
        let r = s.wallet.plan_record(&s.mesh, &aproto::payload(aproto::OP_WALLETS, &aproto::wallets_body(set, part))).and_then(|p| Ok((send(s, &p, &[])?, p.fee)));
        match r {
            Ok((txid, f)) => {
                txids.push(txid);
                fee += f;
                done.extend(part.iter().map(|p| (p.coin.clone(), p.address.clone())));
                *SENT.lock().unwrap() = Some((owner.clone(), set, done.clone(), Instant::now()));
            }
            Err(e) if txids.is_empty() => return Err(e),
            // Some are out: the rest goes with the next publish.
            Err(e) => return Ok(json!({"sent": done.len(), "fee": fee, "txids": txids, "why": e})),
        }
    }
    Ok(json!({"sent": which.len(), "fee": fee, "txids": txids}))
}

/// What the user typed: `picture` new bytes, or `keep` the id of one already on the chain.
pub struct Form {
    pub name: String,
    pub about: String,
    pub link: String,
    pub keep: Option<String>,
    pub picture: Option<Vec<u8>>,
}

/// Why a picture didn't go: the arcades linked now can't take one from a browser (Arcade before that change), in words.
fn picture_why(e: String) -> String {
    if e.contains("a blob it brings isn't here") || e.contains("keeps the ARCADE chain itself") {
        "the arcades you're linked to can't take a picture from a browser yet: that comes with the next Arcade update. Nothing was sent. Publish without the picture for now and add it later".into()
    } else {
        format!("the picture wasn't sent: {e}")
    }
}

/// Publishes the picture (if new), the profile (if it changed) and the wallet proofs the card lacks, in that order, each
/// paying only its own fee. When a later step fails, what already went out is in the answer.
pub fn publish(s: &AppState, f: Form) -> Result<Value, String> {
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    // Everything that can be refused is, before anything is paid.
    let id = f.picture.as_deref().map(|b| hex::encode(blob_id(b))).or(f.keep);
    let text = record(&f.name, &f.about, &f.link, id.as_deref())?;
    if text == "{}" {
        return Err("write a display name first".into());
    }
    let owner = s.wallet.address(CHAIN)?;
    let mut fee = 0;
    if let Some(b) = &f.picture {
        let kind = picture_type(b).ok_or("pick a PNG, JPEG, WebP or GIF picture")?;
        if b.len() > PICTURE_MOST {
            return Err("pick a picture under 200 kB: it is kept on the chain".into());
        }
        let p = s.wallet.plan_script(&s.mesh, blob_script(b, kind), (b.len() as u64).div_ceil(1000) * PICTURE_KB)?;
        send(s, &p, b).map_err(picture_why)?;
        fee += p.fee;
    }
    let mut out = json!({"picture": id, "fee": fee});
    let now = read(s, "a_profile", json!({"address": owner, "me": owner})).map(|c| on_arcade(&c)).unwrap_or(Value::Null);
    let now = sent_card(&owner, &now).unwrap_or(now);
    let new = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
    if new != now {
        match s.wallet.plan_record(&s.mesh, &aproto::payload(aproto::OP_PROFILE, text.as_bytes())).and_then(|p| Ok((send(s, &p, &[])?, p.fee))) {
            Ok((txid, f)) => {
                fee += f;
                out["txid"] = json!(txid);
                *SENT_CARD.lock().unwrap() = Some((owner.clone(), new, Instant::now()));
            }
            Err(e) if fee == 0 => return Err(e),
            Err(e) => {
                out["why"] = json!(format!("the picture is sent, the profile isn't: {e}. Press Publish again (the picture isn't paid for twice)"));
                return Ok(out);
            }
        }
    }
    match publish_addresses(s) {
        Ok(w) => {
            fee += w["fee"].as_u64().unwrap_or(0);
            out["addresses"] = w;
        }
        Err(e) => out["why"] = json!(format!("the addresses aren't sent yet: {e}")),
    }
    out["fee"] = json!(fee);
    Ok(out)
}

/// Adds a wallet: a private key (WIF) or 12 or 24 words on one coin. Words can mean two addresses (two key schemes are in
/// use): the one holding coins, or the user's `pick`; {choose: [...]} when neither says.
pub fn add_wallet(s: &AppState, chain: &str, secret: &str, kind: &str, name: &str, pick: Option<&str>) -> Result<Value, String> {
    let c = wallet::chain(chain).ok_or("not a chain this wallet has")?;
    let mut found = wallet::read_secret(c, secret, kind, name)?;
    let one = match (found.len(), pick) {
        (1, _) => 0,
        (_, Some(p)) => found.iter().position(|f| f.1.address == p).ok_or("not one of those addresses")?,
        _ => {
            let bal: Vec<Option<u64>> = found.iter().map(|f| s.wallet.balance(&s.mesh, chain, &f.1.address).ok().map(|b| b.0)).collect();
            let holding: Vec<usize> = (0..bal.len()).filter(|&i| bal[i].is_some_and(|b| b > 0)).collect();
            match holding[..] {
                [i] if bal.iter().all(Option::is_some) => i,
                _ => return Ok(json!({"choose": found.iter().zip(&bal).map(|(f, b)| json!({"address": f.1.address, "amount": b.map(wallet::fmt_amount)})).collect::<Vec<_>>(), "unit": c.unit})),
            }
        }
    };
    let m = found.swap_remove(one).1;
    let address = m.address.clone();
    s.wallet.add_more(&s.dir, m)?;
    Ok(json!({"address": address}))
}

impl Wallet {
    /// [`Wallet::addresses`], not counted as use.
    fn addresses_quiet(&self) -> Result<Vec<wallet::Addr>, String> {
        self.rows(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(c: &str, x: &str) -> Addr {
        (c.into(), x.into())
    }

    #[test]
    fn only_what_the_card_lacks_is_sent() {
        let mine = vec![a("doge", "D1"), a("pep", "P1"), a("ltc", "L1")];
        let none = BTreeSet::new();
        let set = |v: &[Addr]| v.iter().cloned().collect::<BTreeSet<_>>();
        let nothing = (0, BTreeSet::new());
        // The first time: all of them, in a set numbered by the clock.
        assert_eq!(next_set(&mine, &none, &none, 0, &nothing, 1000), Some((1000, mine.clone())));
        // All there (and one more another arcade added): nothing.
        assert_eq!(next_set(&mine, &none, &set(&[mine.clone(), vec![a("btc", "B9")]].concat()), 1000, &nothing, 2000), None);
        // One missing: added to the chain's set, the others stay.
        assert_eq!(next_set(&mine, &none, &set(&mine[..2]), 1000, &nothing, 2000), Some((1000, vec![mine[2].clone()])));
        // Sent and not in a block yet: not sent twice; a new one joins the set on its way, not the old one.
        assert_eq!(next_set(&mine[..2], &none, &none, 0, &(1500, set(&mine[..2])), 2000), None);
        assert_eq!(next_set(&mine, &none, &set(&mine[..1]), 1000, &(1500, set(&mine[..2])), 2000), Some((1500, vec![mine[2].clone()])));
        // One taken off: a new set of the rest, above the chain's even when this clock is behind.
        let hide = set(&mine[1..2]);
        assert_eq!(next_set(&mine, &hide, &set(&mine), 5000, &nothing, 2000), Some((5001, vec![mine[0].clone(), mine[2].clone()])));
        assert_eq!(next_set(&mine, &hide, &set(&mine), 5000, &(5001, set(&[mine[0].clone(), mine[2].clone()])), 2000), None);
        // The last one taken off: an empty set, once.
        assert_eq!(next_set(&mine[..1], &set(&mine[..1]), &set(&mine[..1]), 7, &nothing, 2000), Some((2000, vec![])));
        assert_eq!(next_set(&mine[..1], &set(&mine[..1]), &none, 2000, &nothing, 2100), None);
    }

    #[test]
    fn a_blobs_root_is_a_tree_of_its_leaves() {
        let leaf = |b: &[u8]| { let mut l = [0u8; 127]; l[..b.len()].copy_from_slice(b); sha(&[&[0], &l]) };
        let node = |a: Hash, b: Hash| sha(&[&[1], &a, &b]);
        let b = vec![5u8; 127 * 4 + 3];
        assert_eq!(blob_root(&b[..1]), leaf(&[5]));
        assert_eq!(blob_root(&b[..127 * 3]), node(node(leaf(&b[..127]), leaf(&b[..127])), leaf(&b[..127])));
        let two = node(leaf(&b[..127]), leaf(&b[..127]));
        assert_eq!(blob_root(&b), node(node(two, two), leaf(&[5, 5, 5])));
    }

    #[test]
    fn a_sent_profile_waits_for_its_block() {
        let (old, new) = (json!({"n": "Old"}), json!({"n": "New"}));
        *SENT_CARD.lock().unwrap() = Some(("me".into(), new.clone(), Instant::now()));
        assert_eq!(sent_card("other", &old), None);
        assert_eq!(sent_card("me", &old), Some(new.clone()), "not sent again");
        assert_eq!(sent_card("me", &new), None, "in a block");
        assert_eq!(sent_card("me", &old), None, "and forgotten: a later change elsewhere counts");
    }

    #[test]
    fn a_profile_is_checked_before_it_is_paid_for() {
        assert_eq!(record(" Heimdall ", "", "https://x.io", None).unwrap(), r#"{"n":"Heimdall","u":"https://x.io"}"#);
        assert!(record("x", "", "x.io", None).is_err(), "a link starts with https://");
        assert!(record(&"x".repeat(65), "", "", None).is_err());
        assert!(record("x", &"é".repeat(400), &format!("https://{}", "é".repeat(190)), None).unwrap_err().contains("at most"));
        assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(picture_type(b"<svg>"), None);
        let s = blob_script(b"abc", "image/png");
        assert_eq!((s[0], s[1] as usize), (0x6a, s.len() - 2));
        assert_eq!(&s[2..6], b"ablb");
    }
}
