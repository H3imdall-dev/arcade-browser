//! The App Store, and what an app page asks of the arcade it runs in.
//!
//! The store is read as Arcade V1's is (arcaded appsvc.rs): the app cards of each chain's arcade ledger
//! (explorer.app_cards), one app per publisher and name at its newest version, transfers followed, withdrawn apps and
//! versions left out, look-alikes of another publisher's earlier app on any chain hidden.
//!
//! An app's page asks its arcade by path: `/r/...` (Arcade's page API). Its public reads are answered over the mesh;
//! what needs an arcade of one's own (its wallet, rooms, services) says so.

use crate::mesh::Mesh;
use arcade_ledger::cards::{self, Card};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Ver {
    txid: String,
    number: u64,
    creator: String,
    at: (u64, u64),
    card: Card,
}

struct App {
    root: String,
    versions: Vec<Ver>, // newest first
}

/// One app per first publisher and name, following its transfers (appsvc.rs follow_transfers and resolve).
fn resolve(rows: &[Value]) -> Vec<App> {
    let mut by: BTreeMap<(String, String), Vec<Ver>> = BTreeMap::new();
    for v in rows {
        let (Some(card), Some(txid), Some(creator)) = (cards::parse(v["json"].as_str().unwrap_or("")), v["txid"].as_str(), v["creator"].as_str()) else { continue };
        if txid.len() != 64 || !txid.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let at = (v["block_height"].as_u64().unwrap_or(0), v["position"].as_u64().unwrap_or(0));
        by.entry((creator.to_string(), card.key())).or_default().push(Ver { txid: txid.to_lowercase(), number: v["number"].as_u64().unwrap_or(0), creator: creator.to_string(), at, card });
    }
    let targets: BTreeSet<(String, String)> =
        by.iter().flat_map(|((_, k), vs)| vs.iter().filter(|v| !v.card.transfer_to.is_empty()).map(move |v| (v.card.transfer_to.clone(), k.clone()))).collect();
    // (Those nobody handed over first; then any left.)
    let mut starts: Vec<(String, String)> = by.keys().cloned().collect();
    starts.sort_by_key(|k| targets.contains(k));
    let mut out = Vec::new();
    for start in starts {
        let (mut all, mut cur, mut after) = (Vec::new(), start.clone(), None);
        while let Some(mut vs) = by.remove(&cur) {
            vs.sort_by_key(|v| v.at);
            vs.retain(|v| after.is_none_or(|a| v.at > a));
            let to = vs.iter().find(|v| !v.card.transfer_to.is_empty()).map(|v| (v.at, v.card.transfer_to.clone()));
            all.extend(vs.into_iter().filter(|v| to.as_ref().is_none_or(|t| v.at <= t.0)));
            match to {
                Some((at, to)) if to != cur.0 => (after, cur) = (Some(at), (to, cur.1)),
                _ => break,
            }
        }
        all.sort_by(|a: &Ver, b| b.at.cmp(&a.at));
        // Withdrawn whole by its newest card, or some versions by any.
        if all.first().is_none_or(|n| n.card.withdraw.as_ref().is_some_and(|w| w.versions.is_empty())) {
            continue;
        }
        let gone: BTreeSet<String> = all.iter().filter_map(|v| v.card.withdraw.as_ref()).flat_map(|w| w.versions.iter().cloned()).collect();
        all.retain(|v| v.card.withdraw.is_none() && v.card.transfer_to.is_empty() && !gone.contains(&v.txid));
        if !all.is_empty() {
            out.push(App { root: start.0, versions: all });
        }
    }
    out
}

fn app_id(chain: &str, a: &App) -> String {
    format!("{chain}:{}:{}", a.root, a.versions[0].card.key())
}

/// Of every chain's apps, those the store hides (appsvc.rs flags, comparable, lookalike): the newest card looks like an
/// earlier card, on any chain, of another publisher's app that is still listed. `gone`: the ids their publishers deleted.
fn lookalikes(chains: &[(&str, &[App])], gone: &BTreeSet<String>) -> BTreeSet<String> {
    let apps: Vec<(String, &App)> = chains.iter().flat_map(|(c, l)| l.iter().map(move |a| (app_id(c, a), a))).collect();
    let all: Vec<(&str, &Ver)> = apps.iter().filter(|(id, _)| !gone.contains(id)).flat_map(|(_, a)| a.versions.iter().map(move |v| (a.root.as_str(), v))).collect();
    apps.iter()
        .filter(|(_, a)| {
            let n = &a.versions[0];
            all.iter().any(|(root, o)| *root != a.root && o.creator != n.creator && o.at < n.at && cards::looks_like(&n.card, &o.card))
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// Cards their publisher deleted, known when this was built. Arcades tell of deletions only to a proven @name, and
/// without one the store would list them; a card's deletion is never undone (a newer card is another one).
const DELETED: &[&str] = &[
    // LiteWorldsQuest, twice, and its Beta (Pepecoin testnet).
    "5847750f3bb8d9455edceac192a97914628805932bef3682786f3df713813b0f",
    "8420346e6d488a07a08159ecda74a87c602c1fa15a31f964a0bc730e985fdeca",
    "b9d23fc4ff21b55d7e5501e0c7bb44f7436766903fba342e480884437521150c",
];

/// The apps Arcade V1 doesn't list, of the chains read so far: deleted by their publisher, or look-alikes.
pub fn hidden() -> BTreeSet<String> {
    let mut gone: BTreeSet<String> = GONE.lock().unwrap().values().flatten().cloned().collect();
    let kept = KEPT.lock().unwrap();
    gone.extend(kept.iter().flat_map(|(c, k)| k.apps.iter().filter(|a| DELETED.contains(&a.versions[0].txid.as_str())).map(move |a| app_id(c, a))));
    let chains: Vec<(&str, &[App])> = kept.iter().map(|(c, k)| (c.as_str(), k.apps.as_slice())).collect();
    let mut out = lookalikes(&chains, &gone);
    out.extend(gone);
    out
}

/// Chain `chain`'s apps as the store shows them.
fn entries(chain: &str, apps: &[App]) -> Vec<Value> {
    apps.iter()
        .map(|a| {
            let n = &a.versions[0];
            json!({"id": app_id(chain, a), "chain": chain, "txid": n.txid, "number": n.number, "creator": n.creator, "height": n.at.0,
                   "card": n.card.to_json(), "versions": a.versions.iter().map(|v| &v.txid).collect::<Vec<_>>()})
        })
        .collect()
}

/// Of chain `chain`'s apps, those their publisher deleted (a DELETE act on the newest card: appsvc.rs gather_now): ids.
/// Asked apart from the list: an arcade hands its acts to proven @names only.
pub fn deleted(mesh: &Mesh, chain: &str) -> Result<Vec<String>, String> {
    let apps = list(mesh, chain)?;
    let Some(first) = apps.iter().filter_map(|a| a["height"].as_u64()).min() else { return Ok(Vec::new()) };
    // (A row's key is its height, then its place.)
    let mut after = format!("{:08x}00000000", first as u32);
    let mut out = Vec::new();
    for _ in 0..40 {
        let v = mesh.x(chain, "explorer.msg_rows", json!({"table": "act", "after": after, "n": 1000}))?;
        let rows = v["rows"].as_array().ok_or("a strange answer")?;
        for r in rows.iter().map(|r| &r["v"]).filter(|r| r["kind"] == 6) {
            let by = crate::mesh::key_hash(r["from"].as_str().unwrap_or(""));
            if let Some(a) = apps.iter().find(|a| a["txid"] == r["target"] && by.is_some() && crate::mesh::key_hash(a["creator"].as_str().unwrap_or("")) == by) {
                out.push(a["id"].as_str().unwrap_or("").to_string());
            }
        }
        match rows.last().and_then(|r| r["k"].as_str()).filter(|_| v["more"] == true) {
            Some(k) => after = k.to_string(),
            None => break,
        }
    }
    GONE.lock().unwrap().insert(chain.to_string(), out.clone());
    Ok(out)
}

struct Kept {
    at: Instant,
    apps: Vec<App>,
    rows: Vec<Value>,
}

static KEPT: Mutex<BTreeMap<String, Kept>> = Mutex::new(BTreeMap::new());
/// What [`deleted`] found, a chain each.
static GONE: Mutex<BTreeMap<String, Vec<String>>> = Mutex::new(BTreeMap::new());

/// The apps on chain `chain`, kept ten minutes.
pub fn list(mesh: &Mesh, chain: &str) -> Result<Vec<Value>, String> {
    if let Some(k) = KEPT.lock().unwrap().get(chain) {
        if k.at.elapsed() < Duration::from_secs(600) {
            return Ok(k.rows.clone());
        }
    }
    let r = mesh.x(chain, "explorer.app_cards", json!({}))?;
    let apps = resolve(r["rows"].as_array().ok_or("a strange answer")?);
    let v = entries(chain, &apps);
    KEPT.lock().unwrap().insert(chain.to_string(), Kept { at: Instant::now(), apps, rows: v.clone() });
    Ok(v)
}

/// The app with version `txid` on `chain`, and which page it opens: its `play` page only when the same publisher
/// made that, else the card's own page (appsvc.rs entry).
pub fn one(mesh: &Mesh, chain: &str, txid: &str) -> Result<Value, String> {
    let mut a = list(mesh, chain)?.into_iter().find(|a| a["versions"].as_array().is_some_and(|v| v.iter().any(|t| t == txid))).ok_or("no app with that id on this chain")?;
    let play = a["card"]["play"].as_str().unwrap_or("").to_string();
    a["opens"] = a["txid"].clone();
    if !play.is_empty() && mesh.x(chain, "explorer.ledger_inscription", json!({"id": play})).is_ok_and(|p| p["creator"] == a["creator"]) {
        a["opens"] = json!(play);
    }
    Ok(a)
}

// ---------------------------------------------------------------- an app's page API

/// Arcade's scripts for app pages (they ask the window around the page: our app page, page.js `app`).
const SHIMS: &[(&str, &str)] = &[
    ("storage", include_str!("../../arcade-src/crates/arcaded/src/shims/storage.js")),
    ("app", include_str!("../../arcade-src/crates/arcaded/src/shims/app.js")),
    ("realtime", include_str!("../../arcade-src/crates/arcaded/src/shims/realtime.js")),
    ("groups", include_str!("../../arcade-src/crates/arcaded/src/shims/groups.js")),
    ("files", include_str!("../../arcade-src/crates/arcaded/src/shims/files.js")),
    ("feed", include_str!("../../arcade-src/crates/arcaded/src/shims/feed.js")),
    ("social", include_str!("../../arcade-src/crates/arcaded/src/shims/social.js")),
    ("access", include_str!("../../arcade-src/crates/arcaded/src/shims/access.js")),
    ("contacts", include_str!("../../arcade-src/crates/arcaded/src/shims/contacts.js")),
    ("owner", include_str!("../../arcade-src/crates/arcaded/src/shims/owner.js")),
    ("node", include_str!("../../arcade-src/crates/arcaded/src/shims/node.js")),
    ("state", include_str!("../../arcade-src/crates/arcaded/src/shims/state.js")),
    ("llm", include_str!("../../arcade-src/crates/arcaded/src/shims/llm.js")),
    ("svc", include_str!("../../arcade-src/crates/arcaded/src/shims/svc.js")),
    ("escrow", include_str!("../../arcade-src/crates/arcaded/src/shims/escrow.js")),
    ("swap", include_str!("../../arcade-src/crates/arcaded/src/shims/swap.js")),
    ("market", include_str!("../../arcade-src/crates/arcaded/src/shims/market.js")),
    ("folder", include_str!("../../arcade-src/crates/arcaded/src/shims/folder.js")),
    ("apps", include_str!("../../arcade-src/crates/arcaded/src/shims/apps.js")),
    ("theme", include_str!("../../arcade-src/crates/arcaded/src/shims/theme.js")),
    ("mine", include_str!("../../arcade-src/crates/arcaded/src/shims/mine.js")),
];

/// The explorer reads an app may make (Arcade's explorer.rs PAGE_READS, those an arcade answers for another).
const READS: &[&str] = &[
    "summary", "blocks", "block", "tx", "address", "inscriptions", "inscription", "inscription_types", "tokens", "token", "collections", "collection", "collection_of", "held",
    "names", "name", "maps", "map", "mempool", "ledger", "ledger_tokens", "ledger_token", "ledger_inscriptions", "ledger_inscription", "tag", "search", "dogefeed",
    "dogefeed_tx", "dogefeed_inscription", "dogefeed_address", "a_reactions", "a_replies", "a_records", "arc_storage_summary", "arc_segments", "arc_holders", "arc_payouts",
    "arc_blobs", "arc_fog_nodes", "msg_rows", "msg_file", "richlist", "dunes", "dune", "dune_holders", "dune_events",
];

pub struct Said {
    pub code: u16,
    pub ctype: &'static str,
    pub body: Vec<u8>,
}

fn said(code: u16, v: Value) -> Said {
    Said { code, ctype: "application/json", body: v.to_string().into_bytes() }
}

/// Where repositories are read from: the mesh. (A test may read this computer's arcade instead: LOCAL_GIT=1.)
pub fn code(mesh: &Mesh) -> &dyn crate::git::Source {
    #[cfg(test)]
    if std::env::var("LOCAL_GIT").is_ok() {
        return &crate::git::tests::Local;
    }
    mesh
}

/// What `GET /r/...` answers for an app on `chain`.
pub fn page_api(mesh: &Mesh, chain: &str, method: &str, path: &str, query: &str) -> Said {
    let rest = path.trim_start_matches("/r/");
    if let Some(name) = rest.strip_suffix(".js") {
        return match SHIMS.iter().find(|s| s.0 == name) {
            Some(s) => Said { code: 200, ctype: "application/javascript", body: s.1.as_bytes().to_vec() },
            None => Said { code: 404, ctype: "application/javascript", body: b"/* not in Arcade Browser */\n".to_vec() },
        };
    }
    if method != "GET" && method != "HEAD" {
        return said(403, json!({"ok": false, "error": "Arcade Browser shows this app, but can't sign or send for it yet: open it in Arcade V1 to do that"}));
    }
    let q: HashMap<String, String> = query.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), urlencoding::decode(&v.replace('+', " ")).map(|c| c.into_owned()).unwrap_or_default())).collect();
    let wrap = |r: Result<Value, String>| match r {
        Ok(v) => said(200, json!({"ok": true, "result": v})),
        Err(e) => said(if e.contains("no repository") { 404 } else { 400 }, json!({"ok": false, "error": e})),
    };
    if rest == "explorer/chains" {
        return wrap(mesh.ask(json!({"do": "chains"}), Vec::new()).and_then(|r| r.json()).map(|v| chains(&v)));
    }
    if let Some(name) = rest.strip_prefix("explorer/") {
        if !READS.contains(&name) {
            return said(404, json!({"ok": false, "error": format!("the explorer has no read called {name} here")}));
        }
        let args: Value = match q.get("args").map(|a| serde_json::from_str::<Value>(a)) {
            None => json!({}),
            Some(Ok(v)) if v.is_object() => v,
            Some(_) => return said(400, json!({"ok": false, "error": "args must be a JSON object"})),
        };
        let on = args["chain"].as_str().unwrap_or("").to_string();
        return wrap(mesh.x(&on, &format!("explorer.{name}"), args));
    }
    // The repositories on the ARCADE chain (crate::git): their records, and their files.
    if let Some(what) = rest.strip_prefix("git/") {
        if let Some(id) = what.strip_prefix("blob/") {
            return match crate::git::blob_for_app(code(mesh), id) {
                Ok(b) => Said { code: 200, ctype: "application/octet-stream", body: b.to_vec() },
                Err(e) => Said { code: 404, ctype: "text/plain", body: e.into_bytes() },
            };
        }
        let ledger = |op: &str, args: Value| mesh.x("arctest", "explorer.arc_ledger", json!({"op": op, "args": args}));
        return match what {
            "repos" => wrap(ledger("repos", json!({"owner": q.get("owner")}))),
            "repo" => wrap(ledger("repo", json!({"name": q.get("name")}))),
            "items" => wrap(ledger("items", json!({"repo": q.get("repo"), "number": q.get("number").and_then(|n| n.parse::<u64>().ok())}))),
            "releases" => wrap(Ok(json!({"repo": q.get("repo"), "latest": null, "count": 0, "releases": []}))),
            _ => said(404, json!({"ok": false, "error": "no such git read"})),
        };
    }
    if matches!(rest.split('/').next(), Some("wallet" | "send" | "repo" | "fog" | "folder")) {
        return said(403, json!({"error": "apps can't use the wallet in Arcade Browser yet: open this app in Arcade V1 for that"}));
    }
    if rest == "apps" {
        let want = q.get("q").map(|s| s.to_lowercase()).unwrap_or_default();
        let hide = hidden();
        let kept: Vec<Value> = KEPT.lock().unwrap().values().flat_map(|k| k.rows.clone()).collect();
        let mut all: Vec<Value> = kept.iter().filter(|a| !hide.contains(a["id"].as_str().unwrap_or("")) && a["card"].to_string().to_lowercase().contains(&want)).map(|a| {
            let cover = a["card"]["cover"].as_str().filter(|c| !c.is_empty()).map(|c| format!("/app/{}/{c}", a["chain"].as_str().unwrap_or("")));
            json!({"id": a["id"], "chain": a["chain"], "txid": a["txid"], "name": a["card"]["name"], "version": a["card"]["version"], "category": a["card"]["category"],
                   "about": a["card"]["description"], "creator": a["creator"], "by": null, "icon": cover, "trust": "yellow", "installed": false})
        }).collect();
        all.sort_by_key(|a| a["name"].as_str().unwrap_or("").to_lowercase());
        let n = |k: &str, or: usize| q.get(k).and_then(|v| v.parse().ok()).unwrap_or(or);
        let (total, off, lim) = (all.len(), n("offset", 0), n("limit", 100).min(500));
        return said(200, json!({"total": total, "more": off + lim < total, "apps": all.into_iter().skip(off).take(lim).collect::<Vec<_>>()}));
    }
    // Any other public read, on the app's own chain.
    let fields: serde_json::Map<String, Value> = q.into_iter().map(|(k, v)| (k, json!(v))).collect();
    match mesh.x(chain, "explorer.page", json!({"path": path, "query": fields})) {
        Ok(v) => Said { code: v["status"].as_u64().unwrap_or(502) as u16, ctype: "application/json", body: v["body"].as_str().unwrap_or("").as_bytes().to_vec() },
        Err(e) => said(502, json!({"error": e})),
    }
}

/// The linked arcade's chains, with the fields of Arcade's own chains.list that pages read.
fn chains(v: &Value) -> Value {
    let rows = v.as_array().cloned().unwrap_or_default();
    let mut out: Vec<Value> = rows.iter().map(|c| json!({"key": c["key"], "name": c["name"], "net": c["net"], "home": c["home"] == true, "installed": true, "borrowed": false, "height": c["h"], "tip": c["h"]})).collect();
    for (key, name) in [("arctest", "ARCADE testnet"), ("doge", "Dogecoin"), ("pep", "Pepecoin"), ("btc", "Bitcoin"), ("ltc", "Litecoin"), ("dgb", "DigiByte")] {
        if !out.iter().any(|c| c["key"] == key) {
            out.push(json!({"key": key, "name": name, "home": false, "installed": false, "borrowed": true}));
        }
    }
    json!(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_app_per_publisher_and_name() {
        let t = |c: &str| c.repeat(64);
        let row = |id: &str, by: &str, h: u64, card: Value| json!({"txid": t(id), "creator": by, "block_height": h, "position": 0, "number": h, "json": json!({"app": card}).to_string()});
        let rows = vec![
            row("1", "A", 1, json!({"name": "Paint Box", "version": "1"})),
            row("2", "A", 5, json!({"name": "paint box", "version": "2"})),
            // Handed to B, whose next version counts; A's later one doesn't.
            row("3", "A", 6, json!({"name": "Paint Box", "transfer_to": "B"})),
            row("4", "B", 7, json!({"name": "Paint Box", "version": "3"})),
            row("5", "A", 8, json!({"name": "Paint Box", "version": "fake"})),
            // A copy, and an app withdrawn.
            row("6", "C", 9, json!({"name": "Pa1nt Box"})),
            row("7", "A", 2, json!({"name": "Gone"})),
            row("8", "A", 3, json!({"name": "Gone", "withdrawn": true})),
        ];
        let apps = resolve(&rows);
        let e = entries("pep", &apps);
        assert_eq!(e.len(), 2);
        assert_eq!((e[0]["txid"].as_str(), e[0]["card"]["version"].as_str()), (Some(t("4").as_str()), Some("3")));
        assert_eq!(e[1]["txid"].as_str(), Some(t("6").as_str()));
        // Hidden as Arcade V1 hides them: the copy, and on another chain a name that holds an earlier one's, or is held by it.
        let other = resolve(&[
            row("a", "D", 20, json!({"name": "Paint"})),
            row("b", "D", 21, json!({"name": "Chess"})),
            row("c", "D", 8, json!({"name": "Paint Box"})),
        ]);
        let ids = |gone: &[&str]| lookalikes(&[("pep", &apps), ("doge", &other)], &gone.iter().map(|g| g.to_string()).collect()).into_iter().collect::<Vec<_>>();
        let id = |v: &Value| v["id"].as_str().unwrap().to_string();
        let o = entries("doge", &other);
        let find = |name: &str| id(o.iter().find(|a| a["card"]["name"] == name).unwrap());
        let (mut want, paint, chess, boxed) = (vec![find("Paint"), id(&e[1]), find("Paint Box")], find("Paint"), find("Chess"), find("Paint Box"));
        want.sort();
        assert_eq!(ids(&[]), want);
        assert!(!ids(&[]).contains(&chess) && want.contains(&paint));
        // An app its publisher deleted is what nothing is a copy of.
        assert!(!ids(&[&id(&e[0])]).contains(&boxed));
    }
}
