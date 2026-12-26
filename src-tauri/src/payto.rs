//! Who a payment goes to: an address, an @name, or a name on the chain (milk.doge), turned into the address it pays.
//!
//! Names are looked up in the index of the chain being sent on, and nowhere else: nothing has to be published.
//! - a name on the chain (milk.doge) pays the address that holds it there;
//! - a plain word (milk) is tried with the chain's own endings (milk.doge, milk.dogecoin, …) and as an @name;
//! - an @name pays the address its holder has proven, or claimed it from, on that chain; with neither, the chain's names of
//!   that word are tried, and the user is told it was found that way: it may be someone else's.
//! Different wallets found: the user picks. Up to three arcades are asked and at least two must give the same address, or
//! nothing is paid (security review AB-10); the user is still shown the address and told to check it, and warned when a
//! name leads somewhere else than the last time it was paid.

use crate::mesh::Mesh;
use crate::{rebuild, wallet};
use serde_json::{json, Value};

const CARDS: &str = "arctest";

#[derive(Debug, PartialEq)]
enum To {
    Address(String),
    Tag(String),
    Name(String),
    Word(String),
}

fn read(p: &arcade_chain::params::ChainParams, coin: &str, to: &str) -> Result<To, String> {
    let to = to.trim();
    if let Some(t) = to.strip_prefix('@') {
        let t = t.trim().to_lowercase();
        if t.contains('.') {
            return read(p, coin, &t);
        }
        return if t.is_empty() || t.contains(char::is_whitespace) { Err("type the @name".into()) } else { Ok(To::Tag(t)) };
    }
    if arcade_ledger::address::script_for_address(p, to).is_some() {
        return Ok(To::Address(to.into()));
    }
    if arcade_ledger::address::decode_base58check(to).is_some() {
        return Err(format!("that isn't a {coin} address: it's one of another chain"));
    }
    let n = to.to_lowercase();
    if n.contains('.') && !n.starts_with('.') && !n.ends_with('.') && !n.contains(char::is_whitespace) && !n.contains('/') {
        return Ok(To::Name(n));
    }
    if word(&n) && (2..=24).contains(&n.len()) {
        return Ok(To::Word(n));
    }
    Err(format!("that isn't a {coin} address or a name"))
}

fn word(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('-') && !n.ends_with('-') && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The endings people claim names under on a chain, tried for a word typed without one.
fn endings(chain: &str) -> Vec<&str> {
    let k = chain.strip_suffix("test").unwrap_or(chain);
    match k {
        "doge" => vec!["doge", "dogecoin", "doginals", "elon", "x"],
        "pep" => vec!["pepe", "pep", "pepecoin", "kek", "frog"],
        "ltc" => vec!["ltc", "litecoin", "lite"],
        "dgb" => vec!["dgb", "digibyte", "digi"],
        "btc" => vec!["btc", "bitcoin", "sats"],
        "bel" => vec!["bel", "bells", "bellscoin"],
        "lky" => vec!["lky", "lucky", "luckycoin"],
        "jkc" => vec!["jkc", "junk", "junkcoin"],
        "shic" => vec!["shic", "shib", "shibacoin"],
        "wjk" => vec!["wjk", "wojak", "wojakcoin"],
        "flop" => vec!["flop", "flopcoin"],
        "arc" => vec!["arcade"],
        _ => vec![k],
    }
}

/// The address on `chain` that a card (a_profile) proves for @tag.
fn proven(card: &Value, tag: &str, chain: &str) -> Option<String> {
    if card["tag"] != tag {
        return None;
    }
    card["wallets"].as_array()?.iter().find(|w| w["coin"] == chain && w["verified"] == true).and_then(|w| w["address"].as_str()).map(String::from)
}

/// One lookup: the mesh, and the chain sent on.
struct Look<'a> {
    mesh: &'a Mesh,
    c: &'static wallet::WChain,
    p: &'static arcade_chain::params::ChainParams,
}

type Holder = Result<Option<String>, String>;

impl Look<'_> {
    /// What up to three arcades say an explorer read `cmd` gives (`pick`: the address in an answer, or None): only when
    /// at least two answered, and every one that answered said the same.
    fn agreed(&self, chain: &str, cmd: &str, req: Value, pick: impl Fn(&Value) -> Option<String>) -> Holder {
        let ask = json!({"do": "x", "chain": chain, "cmd": cmd, "req": req});
        let (mut said, mut why): (Vec<Option<String>>, Option<String>) = (Vec::new(), None);
        for (_, r) in self.mesh.each(&ask, &[], 3) {
            match r.and_then(|r| r.json()) {
                Ok(v) if v["scanning"] == true => why = Some(format!("arcades are still reading the names on {}: try again soon", self.c.name)),
                Ok(v) => said.push(pick(&v)),
                Err(e) => match none(e) {
                    Ok(_) => said.push(None),
                    Err(e) => why = Some(e),
                },
            }
        }
        if said.windows(2).any(|w| w[0] != w[1]) {
            return Err("the arcades asked don't agree on which wallet that name leads to, so nothing is paid: ask them for their address and paste it".into());
        }
        if said.len() < 2 {
            return Err(match why {
                Some(e) if said.is_empty() => e,
                _ => "only one arcade could look that name up just now, and a name is paid only when two agree: try again in a moment, or paste the address".into(),
            });
        }
        Ok(said.swap_remove(0))
    }

    /// Who holds name `n` (with its ending) on this chain.
    fn name(&self, n: &str) -> Holder {
        let held = self.agreed(self.c.key, "explorer.site", json!({"name": n}), |v| v["holder"].as_str().filter(|h| !h.is_empty()).map(String::from)).map_err(|e| self.plain(e))?;
        held.map(|h| self.paid(&h)).transpose()
    }

    /// Where @`t` is paid on this chain: the address its ARCADE holder proved here, and the one that claimed the same @name on
    /// this chain itself (two people may have it: then there are two).
    fn tag(&self, t: &str) -> Result<Vec<String>, String> {
        let chain = self.c.key;
        let mut said = vec![self.agreed(chain, "explorer.tag", json!({"tag": t, "own_chain": true}), |v| v["home_address"].as_str().filter(|_| v["chain"] == chain).map(String::from))];
        if chain != CARDS {
            said.insert(0, self.agreed(CARDS, "explorer.arc_ledger", json!({"op": "a_profile", "args": {"tag": t}}), |v| proven(v, t, chain)));
        }
        let mut got: Vec<String> = Vec::new();
        for a in said.iter().flatten().flatten() {
            let a = self.paid(a)?;
            if !got.contains(&a) {
                got.push(a);
            }
        }
        match said.into_iter().find_map(Result::err) {
            // (A chain without @names of its own isn't a failure.)
            Some(e) if got.is_empty() && !unkept(&e) => Err(e),
            _ => Ok(got),
        }
    }

    /// Whatever an arcade says, only an address of this chain is paid.
    fn paid(&self, a: &str) -> Result<String, String> {
        match arcade_ledger::address::script_for_address(self.p, a) {
            Some(_) => Ok(a.to_string()),
            None => Err(format!("that name doesn't lead to a {} address", self.c.name)),
        }
    }

    fn plain(&self, e: String) -> String {
        if unkept(&e) {
            return format!("no arcade linked just now keeps the names of {}, so it can't be looked up. Paste the address instead", self.c.name);
        }
        e
    }

    /// The names on this chain made of word `w` and its endings: (name, address), and why some couldn't be read.
    fn names(&self, w: &str) -> (Vec<(String, String)>, Option<String>) {
        if !word(w) {
            return (Vec::new(), None);
        }
        let all: Vec<String> = endings(self.c.key).into_iter().map(|e| format!("{w}.{e}")).collect();
        let (mut found, mut why) = (Vec::new(), None);
        for (n, r) in all.iter().zip(rebuild::at_once(&all, |n| self.name(n))) {
            match r {
                Ok(Some(a)) => found.push((n.clone(), a)),
                Ok(None) => {}
                Err(e) => why = Some(e),
            }
        }
        (found, why)
    }
}

/// Whether an arcade says it doesn't keep that chain's index.
fn unkept(e: &str) -> bool {
    ["borrowed", "not installed", "not_installed", "index is not"].iter().any(|x| e.contains(x))
}

// "isn't claimed" is an answer; anything else that went wrong isn't.
fn none(e: String) -> Holder {
    if e.contains("is not claimed") || e.contains("isn't claimed") { Ok(None) } else { Err(e) }
}

/// One name for each wallet found, the first it was found by.
fn wallets(found: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for f in found {
        if !out.iter().any(|o| o.1 == f.1) {
            out.push(f);
        }
    }
    out
}

/// {address, kind: "address" | "name", name, note}: where a payment on `chain` to `to` goes; or {options: [{name, address,
/// own}]} when more than one wallet has such a name. `own`: this wallet's address there.
/// `seen`: the browser's folder, where the address each name was last paid at is kept (None: nothing kept, as in tests).
pub fn resolve(mesh: &Mesh, own: Option<String>, chain: &str, to: &str, seen: Option<&std::path::Path>) -> Result<Value, String> {
    let c = wallet::chain(chain).ok_or("not a chain this wallet has")?;
    let p = wallet::tx_params(c).ok_or("not a chain the browser sends on")?;
    let l = Look { mesh, c, p };
    let mine = |a: &str| own.as_deref() == Some(a);
    let (mut found, mut why, mut note, mut tried) = (Vec::new(), None, None, String::new());
    match read(p, c.name, to)? {
        To::Address(a) => return Ok(json!({"address": a, "kind": "address", "name": null})),
        To::Name(n) => {
            found.extend(l.name(&n)?.map(|a| (n.clone(), a)));
            tried = n;
        }
        To::Tag(t) => {
            found.extend(l.tag(&t)?.into_iter().map(|a| (format!("@{t}"), a)));
            if found.is_empty() {
                (found, why) = l.names(&t);
                if !word(&t) {
                    return Err(format!("@{t} has no {} address that can be found: ask for it and paste it", c.name));
                }
                note = Some(format!("@{t} itself has no {} address on record: this name was found on {} instead, and may be someone else's.", c.name, c.name));
                tried = format!("@{t}, ");
            }
            tried += &all(chain, &t);
        }
        To::Word(w) => {
            (found, why) = l.names(&w);
            found.extend(l.tag(&w).unwrap_or_default().into_iter().map(|a| (format!("@{w}"), a)));
            tried += &all(chain, &w);
        }
    }
    match &wallets(found)[..] {
        [] => Err(why.unwrap_or_else(|| format!("no wallet on {} holds {tried}", c.name))),
        [(n, a)] => {
            let note = match (changed(seen, chain, n, a), note) {
                (Some(was), note) => Some(format!("Last time {n} led to {was}: it now leads to a different wallet. Check with them before you send.{}", note.map(|x| format!(" {x}")).unwrap_or_default())),
                (None, note) => note,
            };
            Ok(json!({"address": a, "kind": "name", "name": n, "own": mine(a), "note": note}))
        }
        many => Ok(json!({"options": many.iter().map(|(n, a)| json!({"name": n, "address": a, "own": mine(a), "note": note})).collect::<Vec<_>>()})),
    }
}

/// The address name `n` on `chain` led to before, when it isn't `a` now; and `a` kept as where it leads.
fn changed(seen: Option<&std::path::Path>, chain: &str, n: &str, a: &str) -> Option<String> {
    let dir = seen?;
    let mut v = crate::read_store(dir, "payto_seen");
    if !v.is_object() {
        v = json!({});
    }
    let was = v[chain][n].as_str().filter(|w| *w != a).map(String::from);
    if !v[chain].is_object() {
        v[chain] = json!({});
    }
    v[chain][n] = json!(a);
    let _ = crate::write_store(dir, "payto_seen", &v);
    was
}

fn all(chain: &str, w: &str) -> String {
    format!("{}. Type the whole name if it ends in something else", endings(chain).into_iter().map(|e| format!("{w}.{e}")).collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_an_address_a_person_or_a_name() {
        let p = wallet::chain("doge").unwrap().p.unwrap();
        let r = |t: &str| read(p, "Dogecoin", t);
        assert_eq!(r(" DK7ZsNUvpn9WsVUQpLCphJg5MLpyMEs9jr "), Ok(To::Address("DK7ZsNUvpn9WsVUQpLCphJg5MLpyMEs9jr".into())));
        assert_eq!(r("@The_Wizard"), Ok(To::Tag("the_wizard".into())));
        assert_eq!((r("Milk.Doge"), r("@milk.doge")), (Ok(To::Name("milk.doge".into())), Ok(To::Name("milk.doge".into()))));
        assert_eq!(r("Milk"), Ok(To::Word("milk".into())));
        // One letter wrong, another chain's, nothing at all.
        for bad in ["DK7ZsNUvpn9WsVUQpLCphJg5MLpyMEs9jq", "LVk7nQP9cyj2QuMw3bwN2xdyPG6SjD549q", "", "@", "milk.", "milk.doge/page", "two words.doge"] {
            assert!(r(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_at_name_pays_only_what_its_holder_proved() {
        let card = json!({"tag": "ann", "wallets": [{"coin": "doge", "address": "D1", "verified": true}, {"coin": "pep", "address": "P1", "verified": false}]});
        assert_eq!(proven(&card, "ann", "doge"), Some("D1".into()));
        assert_eq!(proven(&card, "ann", "pep"), None);
        assert_eq!(proven(&card, "ann", "ltc"), None);
        assert_eq!(proven(&card, "bob", "doge"), None);
    }
}
