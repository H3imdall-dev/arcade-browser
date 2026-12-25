//! Who the user follows and who follows them, as Arcade's People tab has it: A:// follow and unfollow records on the
//! ARCADE chain (op 2 and 3), so every arcade counts the same followers. Suggested: people with a registered @name who
//! run a node on the mesh or use a browser on it.

use crate::wallet;
use crate::{web3, AppState};
use arcade_ledger::aproto;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CHAIN: &str = "arctest";
/// A follow that isn't in a block after this long may be sent again.
const RESEND: Duration = Duration::from_secs(3600);
/// Registered names read a page at a time (the arcade's most), and the most pages.
const PAGE: usize = 200;
const PAGES: usize = 25;

struct Sent {
    owner: String,
    key: String,
    on: bool,
    at: Instant,
}

/// What was sent and isn't in a block yet.
static SENT: Mutex<Vec<Sent>> = Mutex::new(Vec::new());

fn read(s: &AppState, op: &str, args: Value) -> Result<Value, String> {
    s.mesh.x(CHAIN, "explorer.arc_ledger", json!({"op": op, "args": args}))
}

/// Someone as a follow names them: an @name on the ARCADE chain, or `#` and the hash of their key (40 hex).
fn key_of(target: &str) -> Result<String, String> {
    let t = target.trim().trim_start_matches(['@', '#']).to_ascii_lowercase();
    match aproto::parse(&aproto::payload(aproto::OP_FOLLOW, t.as_bytes())) {
        Some(Ok(aproto::AOp::Follow(k))) => Ok(k),
        _ => Err("that isn't an @name".into()),
    }
}

/// The keys followed, as the chain has them: each person by every key they can be followed with.
fn followed(v: &Value) -> BTreeSet<String> {
    v["following"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|p| [p["follow_key"].as_str().map(String::from), p["tag"].as_str().map(String::from), p["key"].as_str().map(|k| format!("#{k}"))])
        .flatten()
        .collect()
}

/// What is still on its way for `owner`, given who the chain says is followed; what is in a block is forgotten.
fn pending(list: &mut Vec<Sent>, owner: &str, now: &BTreeSet<String>) -> Vec<(String, bool)> {
    list.retain(|s| s.at.elapsed() < RESEND && (s.owner != owner || now.contains(&s.key) != s.on));
    list.iter().filter(|s| s.owner == owner).map(|s| (s.key.clone(), s.on)).collect()
}

/// {following, followers, sent: [{key, on}], fee, have}; `kept`: as it was last, without asking.
pub fn state(s: &AppState, kept: bool) -> Result<Value, String> {
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    let owner = s.wallet.row_address(CHAIN, None)?;
    if kept {
        let mut v = crate::profile::known(s, &owner, "people")?;
        let sent = pending(&mut SENT.lock().unwrap(), &owner, &followed(&v));
        v["sent"] = sent.iter().map(|(k, on)| json!({"key": k, "on": on})).collect();
        v["kept"] = json!(true);
        return Ok(v);
    }
    let (v, fee, have) = std::thread::scope(|t| {
        let a = t.spawn(|| read(s, "a_follows", json!({"address": owner})));
        let b = t.spawn(|| s.mesh.ask(json!({"do": "fee", "chain": CHAIN}), Vec::new())?.json());
        let have = s.wallet.balance(&s.mesh, CHAIN, &owner);
        let gone = || "the mesh thread stopped".to_string();
        (a.join().unwrap_or_else(|_| Err(gone())), b.join().unwrap_or_else(|_| Err(gone())), have)
    });
    let v = v?;
    let sent = pending(&mut SENT.lock().unwrap(), &owner, &followed(&v));
    let per_kb = fee.ok().and_then(|f| f["fee_per_kb"].as_u64()).unwrap_or(100_000);
    let mut v = json!({
        "address": owner, "following": v["following"], "followers": v["followers"],
        // (About: a follow is a transaction of some 270 bytes; the arcade's rate is asked again when it's built.)
        "fee": (270 * per_kb).div_ceil(1000), "have": have.ok().map(|h| h.0),
    });
    crate::profile::keep(s, &owner, "people", &v);
    v["sent"] = sent.iter().map(|(k, on)| json!({"key": k, "on": on})).collect();
    Ok(v)
}

/// People found by a name or @name (two letters or more), the user left out.
pub fn search(s: &AppState, q: &str) -> Result<Value, String> {
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    let me = s.wallet.row_address(CHAIN, None)?;
    let r = read(s, "a_search", json!({"q": q, "me": me}))?;
    Ok(json!(r["results"].as_array().into_iter().flatten().filter(|p| p["address"] != me.as_str()).collect::<Vec<_>>()))
}

/// Node owners as arcades know them: @names and ARCADE addresses. `explorer.arc_nodes` names every arcade, but arcades
/// don't answer it to a browser yet (v0.1.232); the ARCADE chain's earners, which they do, are the nodes that keep
/// something sealed. An arcade gives itself no name there, so several are asked, and the addresses are matched too.
fn owners(s: &AppState) -> Result<BTreeSet<String>, String> {
    let tell = |v: &Value, list: &str| -> Vec<String> {
        let rows = v[list].as_array().into_iter().flatten().filter(|r| r["kind"].is_null() || r["kind"] == "owner");
        rows.flat_map(|r| [r["tag"].as_str().map(str::to_ascii_lowercase), r["address"].as_str().map(String::from)]).flatten().collect()
    };
    let ask = |cmd: &str, req: Value| json!({"do": "x", "chain": CHAIN, "cmd": cmd, "req": req});
    let mut out: BTreeSet<String> = s.mesh.named().into_iter().collect();
    let mut why = String::new();
    for (_, r) in s.mesh.each(&ask("explorer.arc_holders", json!({"limit": 500})), &[], 3) {
        match r.and_then(|r| r.json()) {
            Ok(v) => out.extend(tell(&v, "holders")),
            Err(e) => why = e,
        }
    }
    if let Ok(v) = s.mesh.ask(ask("explorer.arc_nodes", json!({})), Vec::new()).and_then(|r| r.json()) {
        out.extend(tell(&v, "arcades"));
    }
    if out.is_empty() { Err(why) } else { Ok(out) }
}

/// The cards of `names` (who runs what: "node", "browser"; by @name or ARCADE address) that are registered on the ARCADE
/// chain, without the user and those followed: with a profile first, then by followers.
fn pick(names: &BTreeMap<String, BTreeSet<&'static str>>, cards: &[Value], me: &str, followed: &BTreeSet<String>) -> Vec<Value> {
    let mut v: Vec<Value> = cards
        .iter()
        .filter(|c| c["address"] != me)
        .filter_map(|c| {
            let tag = c["tag"].as_str().filter(|t| !followed.contains(*t))?;
            if c["key"].as_str().is_some_and(|k| followed.contains(&format!("#{k}"))) {
                return None;
            }
            let mut c = c.clone();
            let runs: BTreeSet<&str> = [Some(tag), c["address"].as_str()].into_iter().flatten().filter_map(|k| names.get(k)).flatten().copied().collect();
            if runs.is_empty() {
                return None;
            }
            c["runs"] = json!(runs);
            Some(c)
        })
        .collect();
    v.sort_by_key(|c| (c["profile"]["n"].as_str().is_none(), std::cmp::Reverse(c["followers"].as_u64().unwrap_or(0)), c["tag"].as_str().unwrap_or("").to_string()));
    v
}

/// People to follow: node operators and browser users with a registered @name.
pub fn suggested(s: &AppState, kept: bool) -> Result<Value, String> {
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    let me = s.wallet.row_address(CHAIN, None)?;
    if kept {
        return crate::profile::known(s, &me, "suggested");
    }
    let (nodes, mine, browsers) = std::thread::scope(|t| {
        let a = t.spawn(|| owners(s));
        let b = t.spawn(|| read(s, "a_follows", json!({"address": me})));
        let tags = s.mesh.browser_tags();
        let gone = || "the mesh thread stopped".to_string();
        (a.join().unwrap_or_else(|_| Err(gone())), b.join().unwrap_or_else(|_| Err(gone())), tags)
    });
    let mut names: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    // (One of the two lists is enough.)
    match nodes {
        Ok(n) => n.into_iter().for_each(|k| {
            names.entry(k).or_default().insert("node");
        }),
        Err(e) if browsers.is_empty() => return Err(e),
        Err(_) => {}
    }
    for t in browsers {
        names.entry(t).or_default().insert("browser");
    }
    // What an arcade says of itself is checked against the chain's register of names.
    let mut cards: Vec<Value> = Vec::new();
    for i in 0..PAGES {
        let r = read(s, "a_directory", json!({"offset": i * PAGE, "n": PAGE, "me": me}))?;
        cards.extend(r["results"].as_array().into_iter().flatten().filter(|c| [&c["tag"], &c["address"]].iter().any(|k| k.as_str().is_some_and(|k| names.contains_key(k)))).cloned());
        if ((i + 1) * PAGE) as u64 >= r["total"].as_u64().unwrap_or(0) {
            break;
        }
    }
    let v = json!(pick(&names, &cards, &me, &followed(&mine?)));
    crate::profile::keep(s, &me, "suggested", &v);
    Ok(v)
}

/// Follows or stops following someone: a record on the ARCADE chain, signed here. {txid, fee, key}.
pub fn follow(s: &AppState, target: &str, on: bool) -> Result<Value, String> {
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    let key = key_of(target)?;
    let owner = s.wallet.address(CHAIN)?;
    // What the chain would refuse is refused before anything is paid.
    let now = followed(&read(s, "a_follows", json!({"address": owner}))?);
    let who = if key.starts_with('#') { "them".to_string() } else { format!("@{key}") };
    if pending(&mut SENT.lock().unwrap(), &owner, &now).iter().any(|(k, _)| *k == key) {
        return Err("that is sent already: it counts once it's in a block".into());
    }
    if now.contains(&key) == on {
        return Err(if on { format!("you already follow {who}") } else { format!("you don't follow {who}") });
    }
    if on {
        let args = if let Some(h) = key.strip_prefix('#') {
            let h = hex::decode(h).map_err(|_| "that isn't an @name")?;
            json!({"address": arcade_ledger::address::base58check(wallet::chain(CHAIN).ok_or("no ARCADE chain")?.p2pkh, &h)})
        } else {
            json!({"tag": key})
        };
        let card = read(s, "a_profile", args)?;
        if card["address"] == owner.as_str() {
            return Err("that is you".into());
        }
    }
    let op = if on { aproto::OP_FOLLOW } else { aproto::OP_UNFOLLOW };
    let plan = s.wallet.plan_record(&s.mesh, &aproto::payload(op, key.trim_start_matches('#').as_bytes()))?;
    let txid = crate::profile::send(s, &plan, &[])?;
    SENT.lock().unwrap().push(Sent { owner, key: key.clone(), on, at: Instant::now() });
    Ok(json!({"txid": txid, "fee": plan.fee, "key": key}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_are_named_as_the_chain_names_them() {
        assert_eq!(key_of(" @Kiko ").unwrap(), "kiko");
        assert_eq!(key_of(&format!("#{}", "AB".repeat(20))).unwrap(), format!("#{}", "ab".repeat(20)));
        assert!(key_of("").is_err() && key_of("two words").is_err() && key_of("admin").is_err());
    }

    #[test]
    fn a_follow_is_on_its_way_until_the_chain_says_so() {
        let f = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        let sent = |o: &str, k: &str, on| Sent { owner: o.into(), key: k.into(), on, at: Instant::now() };
        let mut l = vec![sent("me", "kiko", true), sent("me", "omen", false), sent("other", "kiko", true)];
        assert_eq!(pending(&mut l, "me", &f(&["omen"])), [("kiko".into(), true), ("omen".into(), false)]);
        assert_eq!(pending(&mut l, "me", &f(&["omen", "kiko"])), [("omen".into(), false)]);
        assert_eq!(pending(&mut l, "me", &f(&["kiko"])), []);
        assert_eq!(l.len(), 1, "another wallet's stays");
    }

    #[test]
    fn suggested_are_registered_and_not_followed_yet() {
        let mut names: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
        for (t, r) in [("kiko", "node"), ("ann", "browser"), ("kiko", "browser"), ("me", "browser"), ("omen", "node"), ("fake", "node"), ("awiz", "node")] {
            names.entry(t.into()).or_default().insert(r);
        }
        let card = |t: &str, n: Value, f: u64| json!({"address": format!("a{t}"), "key": "00", "tag": t, "followers": f, "profile": n});
        let cards = [card("ann", json!({"n": "Ann"}), 0), card("kiko", Value::Null, 9), card("me", Value::Null, 1), card("omen", Value::Null, 1), card("wiz", Value::Null, 2), card("nobody", Value::Null, 99)];
        let v = pick(&names, &cards, "ame", &["omen".to_string()].into());
        assert_eq!(v.iter().map(|c| (c["tag"].as_str().unwrap(), c["runs"].to_string())).collect::<Vec<_>>(), [("ann", r#"["browser"]"#.to_string()), ("kiko", r#"["browser","node"]"#.to_string()), ("wiz", r#"["node"]"#.to_string())]);
    }
}
