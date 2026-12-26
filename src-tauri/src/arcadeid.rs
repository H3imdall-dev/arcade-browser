//! Login with ARCADE ID (Settings, a computer; security review AB-15): the browser uses the @name of the user's Arcade
//! account without ever holding its 12 words. The browser is the "website" end of Arcade V1's ARCADE ID signing
//! (crates/arcaded/src/sitesign.rs), through the mailboxes of the Arcade on this computer:
//!
//! 1. The browser makes a one-time X25519 key and a pair box, and shows the code
//!    `arcadesign://arcade-browser.localhost/<pairbox>?k=<key>&a=http://<node>&v=2` and the 6-digit number. The user
//!    pastes it in the Arcade app (ARCADE ID), checks the number and sends: the app puts its hello in the pair box.
//! 2. Both ends derive K = sha256("ARCADE/sign\0" + shared + app key + browser key), and from it the request and
//!    answer boxes; everything in them is sealed with K (AES-256-GCM), so the node in between can't read it.
//! 3. The browser asks the app to sign the proof that this browser is run by the @name (the words of handlegate.rs,
//!    signed with the account's home key): the app shows it and signs only when its user approves. The signature is
//!    kept here (it holds no key) and proves the @name to arcades from then on.
//!
//! Only the account's addresses, its @name and that one signature ever reach the browser.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Kept in the browser's folder (arcadeid.json): the pairing (K, its boxes, the node, the account's @name and home
/// address) and the proof the app signed.
const STORE: &str = "arcadeid";
/// The name the Arcade app shows for this browser.
pub const HOST: &str = "arcade-browser.localhost";
/// How long a code shown waits for the app (as V1's boxes keep a message).
const CODE_SECONDS: u64 = 600;
/// How long the browser waits for the user to approve the proof in the app.
const APPROVE_SECONDS: u64 = 600;

struct Started {
    node: String,
    sk: x25519_dalek::StaticSecret,
    pk: [u8; 32],
    pairbox: String,
    at: Instant,
}

static STARTED: Mutex<Option<Started>> = Mutex::new(None);

fn derive(k: &[u8; 32], what: &str) -> String {
    hex::encode(&Sha256::new().chain_update(format!("ARCADE/sign/{what}\0").as_bytes()).chain_update(k).finalize()[..16])
}

pub fn pair_key(shared: &[u8], app_pub: &[u8; 32], page_pub: &[u8; 32]) -> [u8; 32] {
    Sha256::new().chain_update(b"ARCADE/sign\0").chain_update(shared).chain_update(app_pub).chain_update(page_pub).finalize().into()
}

fn seal(k: &[u8; 32], plain: &Value) -> Result<Value, String> {
    use aes_gcm::aead::{Aead, KeyInit};
    use base64::Engine;
    let n: [u8; 12] = rand::random();
    let c = aes_gcm::Aes256Gcm::new_from_slice(k).map_err(|e| e.to_string())?.encrypt(aes_gcm::Nonce::from_slice(&n), plain.to_string().as_bytes()).map_err(|e| e.to_string())?;
    Ok(json!({"n": hex::encode(n), "c": base64::engine::general_purpose::STANDARD.encode(c)}))
}

fn open(k: &[u8; 32], sealed: &Value) -> Result<Value, String> {
    use aes_gcm::aead::{Aead, KeyInit};
    use base64::Engine;
    let n = hex::decode(sealed["n"].as_str().unwrap_or("")).ok().filter(|n| n.len() == 12).ok_or("not sealed")?;
    let c = base64::engine::general_purpose::STANDARD.decode(sealed["c"].as_str().unwrap_or("")).map_err(|_| "not sealed")?;
    let p = aes_gcm::Aes256Gcm::new_from_slice(k).map_err(|e| e.to_string())?.decrypt(aes_gcm::Nonce::from_slice(&n), c.as_slice()).map_err(|_| "not sealed for this pairing")?;
    serde_json::from_slice(&p).map_err(|_| "not an answer".into())
}

/// The number both ends show (V1's siteid::link_number), to see the code reached the right app.
pub fn number(pairbox: &str, key_hex: &str) -> String {
    let h = Sha256::new().chain_update(b"ARCADE/link\0").chain_update(pairbox.as_bytes()).chain_update(b"\0").chain_update(key_hex.to_lowercase().as_bytes()).finalize();
    format!("{:06}", u32::from_be_bytes([h[0], h[1], h[2], h[3]]) % 1_000_000)
}

/// One public mailbox command on the Arcade on this computer (its web API, no cookie: id.box_put, id.box_take).
fn post(node: &str, cmd: &str, body: &Value) -> Result<Value, String> {
    if !crate::nodewallet::loopback(node) {
        return Err("the Arcade on this computer only: 127.0.0.1:port".into());
    }
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).redirects(0).build();
    let url = format!("http://{node}/api/v1/{}", cmd.replace('.', "/"));
    let text = match agent.post(&url).set("Content-Type", "application/json").send_string(&body.to_string()) {
        Ok(r) => r.into_string().unwrap_or_default(),
        Err(ureq::Error::Status(_, r)) => r.into_string().unwrap_or_default(),
        Err(_) => return Err(format!("the Arcade on this computer doesn't answer at {node}: is it running?")),
    };
    let v: Value = serde_json::from_str(&text).map_err(|_| format!("{node} didn't answer as an Arcade"))?;
    if v["ok"] != true {
        return Err(v["error"].as_str().map(String::from).unwrap_or_else(|| v["error"].to_string()));
    }
    Ok(v["result"].clone())
}

fn take(node: &str, b: &str) -> Result<Vec<Value>, String> {
    let r = post(node, "id.box_take", &json!({"box": b}))?;
    Ok(r["msgs"].as_array().into_iter().flatten().filter_map(|m| m.as_str()).filter_map(|m| serde_json::from_str(m).ok()).collect())
}

fn key_of(saved: &Value) -> Option<[u8; 32]> {
    hex::decode(saved["key"].as_str()?).ok()?.try_into().ok()
}

/// Shown in Settings: {paired, tag, home: {chain, address}, node, proven (for this mesh id), started: {code, number}}.
pub fn state(dir: &Path, mesh_id: &str) -> Value {
    let v = crate::read_store(dir, STORE);
    let started = STARTED.lock().unwrap().as_ref().filter(|s| s.at.elapsed().as_secs() < CODE_SECONDS).map(|s| json!({"code": code_of(s), "number": number(&s.pairbox, &hex::encode(s.pk)), "node": s.node}));
    json!({"paired": key_of(&v).is_some(), "tag": v["tag"], "home": v["home"], "node": v["node"], "proven": proof(dir, mesh_id).is_some(), "started": started})
}

fn code_of(s: &Started) -> String {
    format!("arcadesign://{HOST}/{}?k={}&a=http://{}&v=2", s.pairbox, hex::encode(s.pk), s.node)
}

/// A new code for the Arcade app (the one before it is dropped). `node`: the Arcade's web address on this computer.
pub fn start(node: &str) -> Result<Value, String> {
    let node = node.trim().trim_start_matches("http://").trim_end_matches('/').to_string();
    if !crate::nodewallet::loopback(&node) {
        return Err("the Arcade on this computer only: 127.0.0.1:port (its web port, 8420 unless you changed it)".into());
    }
    // (Is it there? A box nobody uses is empty.)
    let pairbox = hex::encode(rand::random::<[u8; 16]>());
    take(&node, &pairbox)?;
    let sk = x25519_dalek::StaticSecret::random_from_rng(rand::rngs::OsRng);
    let pk = *x25519_dalek::PublicKey::from(&sk).as_bytes();
    let s = Started { node, sk, pk, pairbox, at: Instant::now() };
    let out = json!({"code": code_of(&s), "number": number(&s.pairbox, &hex::encode(s.pk)), "node": s.node});
    *STARTED.lock().unwrap() = Some(s);
    Ok(out)
}

pub fn cancel() {
    *STARTED.lock().unwrap() = None;
}

/// Whether the app has answered the code: {state: "waiting" | "paired" | "none", tag, home}.
pub fn poll(dir: &Path) -> Result<Value, String> {
    let (node, pairbox) = match STARTED.lock().unwrap().as_ref() {
        Some(s) if s.at.elapsed().as_secs() < CODE_SECONDS => (s.node.clone(), s.pairbox.clone()),
        Some(_) => {
            cancel();
            return Err("the code ran out (ten minutes): press Login with ARCADE ID again".into());
        }
        None => return Ok(json!({"state": "none"})),
    };
    for h in take(&node, &pairbox)? {
        let guard = STARTED.lock().unwrap();
        let Some(s) = guard.as_ref() else { break };
        let Some(apk) = h["apk"].as_str().and_then(|a| hex::decode(a).ok()).and_then(|a| <[u8; 32]>::try_from(a).ok()) else { continue };
        let shared = s.sk.diffie_hellman(&x25519_dalek::PublicKey::from(apk));
        let k = pair_key(shared.as_bytes(), &apk, &s.pk);
        let Ok(hello) = open(&k, &h) else { continue };
        drop(guard);
        let tag = hello["tag"].as_str().map(|t| t.trim().trim_start_matches('@').to_lowercase()).filter(|t| !t.is_empty());
        let Some(tag) = tag else {
            cancel();
            return Err("that Arcade account has no @name yet: claim one in the Arcade app first".into());
        };
        let (chain, address) = (hello["home"]["chain"].as_str().unwrap_or(""), hello["home"]["address"].as_str().unwrap_or(""));
        if chain.is_empty() || address.is_empty() {
            cancel();
            return Err("the Arcade app didn't say which key holds the @name: update the Arcade app".into());
        }
        let saved = json!({"node": node, "key": hex::encode(k), "req": derive(&k, "req"), "res": derive(&k, "res"), "tag": tag,
                           "home": {"chain": chain, "address": address}, "at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)});
        crate::write_store(dir, STORE, &saved)?;
        private(dir);
        cancel();
        return Ok(json!({"state": "paired", "tag": tag, "home": saved["home"]}));
    }
    Ok(json!({"state": "waiting"}))
}

/// The pairing's file is the user's alone (it lets this browser ask the app to sign; the app still asks the user).
fn private(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir.join(format!("{STORE}.json")), std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Log out: the pairing and its proof are forgotten here (the Arcade app keeps the site until it's unpaired there).
pub fn forget(dir: &Path) {
    cancel();
    let _ = std::fs::remove_file(dir.join(format!("{STORE}.json")));
}

/// The words that prove this browser (mesh id `mesh_id`) is run by @`tag` (Arcade V1's handlegate.rs).
pub fn words(mesh_id: &str, tag: &str, chain: &str) -> String {
    format!("arcade operator\nnode {mesh_id}\nhandle @{tag}\nchain {chain}")
}

/// The `op me` frame for this browser's mesh id, when the app has signed it.
pub fn proof(dir: &Path, mesh_id: &str) -> Option<Value> {
    let v = crate::read_store(dir, STORE);
    key_of(&v)?;
    (v["proof"]["mesh_id"] == mesh_id && v["proof"]["frame"].is_object()).then(|| v["proof"]["frame"].clone())
}

/// The @name the browser is logged in with, if any.
pub fn tag(dir: &Path) -> Option<String> {
    let v = crate::read_store(dir, STORE);
    key_of(&v)?;
    v["tag"].as_str().map(String::from)
}

fn frame(tag: &str, chain: &str, addr: &str, sig: &str) -> Value {
    json!({"t": "op", "op": "me", "version": "Arcade Browser", "lora": false, "links": [], "tag": tag, "proof": {"net": chain, "addr": addr, "sig": sig}})
}

/// Asks the Arcade app to sign the proof of the @name for this browser, and waits (up to ten minutes) for the user to
/// approve it there. `claimed`: the home chain and address the mesh says hold the @name (it must be the account's).
pub fn ask_proof(dir: &Path, mesh_id: &str, claimed: (&str, &str)) -> Result<Value, String> {
    let mut v = crate::read_store(dir, STORE);
    let k = key_of(&v).ok_or("not logged in with ARCADE ID")?;
    let (node, tag) = (v["node"].as_str().unwrap_or("").to_string(), v["tag"].as_str().unwrap_or("").to_string());
    let (chain, home) = (v["home"]["chain"].as_str().unwrap_or("").to_string(), v["home"]["address"].as_str().unwrap_or("").to_string());
    if claimed != (chain.as_str(), home.as_str()) {
        return Err(format!("@{tag} isn't held by this Arcade account's key on the chain (arcades say {} on {}): check the account in the Arcade app", claimed.1, claimed.0));
    }
    let text = words(mesh_id, &tag, &chain);
    let id = hex::encode(rand::random::<[u8; 8]>());
    let req = json!({"id": id, "type": "message", "key": "home", "message": text, "legacy": true, "label": format!("Use @{tag} in Arcade Browser")});
    post(&node, "id.box_put", &json!({"box": v["req"], "msg": seal(&k, &req)?.to_string()}))?;
    let until = Instant::now() + Duration::from_secs(APPROVE_SECONDS);
    let res = v["res"].as_str().unwrap_or("").to_string();
    while Instant::now() < until {
        std::thread::sleep(Duration::from_secs(2));
        for m in take(&node, &res)? {
            let Ok(a) = open(&k, &m) else { continue };
            if a["id"] != id.as_str() {
                continue;
            }
            if a["ok"] != true {
                return Err(a["error"].as_str().map(|e| format!("the Arcade app said no: {e}")).unwrap_or_else(|| "the Arcade app said no".into()));
            }
            let (addr, sig) = (a["address"].as_str().unwrap_or(""), a["signature"].as_str().unwrap_or(""));
            // Checked here as arcades will check it: the account's home key, over these very words.
            if addr != home || !arcade_wallet::keys::verifymessage(addr, sig, arcade_wallet::keys::PEPECOIN_MAGIC, &text) {
                return Err("the signature the Arcade app sent doesn't prove the @name: update the Arcade app and try again".into());
            }
            let f = frame(&tag, &chain, addr, sig);
            v["proof"] = json!({"mesh_id": mesh_id, "frame": f});
            crate::write_store(dir, STORE, &v)?;
            private(dir);
            return Ok(f);
        }
    }
    Err("not approved in the Arcade app within ten minutes: press Prove again".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both ends of a pairing (the app's side as V1's sitesign::pair does it) agree on K, and what one seals the other opens.
    #[test]
    fn the_browser_and_the_app_agree_on_the_pairing() {
        let page = x25519_dalek::StaticSecret::random_from_rng(rand::rngs::OsRng);
        let ppk = *x25519_dalek::PublicKey::from(&page).as_bytes();
        let app = x25519_dalek::StaticSecret::random_from_rng(rand::rngs::OsRng);
        let apk = *x25519_dalek::PublicKey::from(&app).as_bytes();
        let k_app = pair_key(app.diffie_hellman(&x25519_dalek::PublicKey::from(ppk)).as_bytes(), &apk, &ppk);
        let k_page = pair_key(page.diffie_hellman(&x25519_dalek::PublicKey::from(apk)).as_bytes(), &apk, &ppk);
        assert_eq!(k_app, k_page);
        let s = seal(&k_app, &json!({"tag": "heimy"})).unwrap();
        assert_eq!(open(&k_page, &s).unwrap()["tag"], "heimy");
        assert!(open(&[7u8; 32], &s).is_err(), "another pairing's key can't open it");
        assert_ne!(derive(&k_app, "req"), derive(&k_app, "res"));
        assert_eq!(derive(&k_app, "req").len(), 32);
    }

    #[test]
    fn the_number_and_the_words_are_v1s() {
        // V1's siteid::link_number: six digits, the same for the same code and key.
        let n = number("00112233445566778899aabbccddeeff", "AB");
        assert_eq!(n.len(), 6);
        assert_eq!(n, number("00112233445566778899aabbccddeeff", "ab"));
        assert_eq!(words("aa11", "me", "arctest"), "arcade operator\nnode aa11\nhandle @me\nchain arctest");
        assert!(crate::provider::reserved_message(&words("aa11", "me", "arctest")).is_some(), "a site can never ask for these words");
    }

    #[test]
    fn a_node_elsewhere_is_never_asked() {
        assert!(start("192.168.1.5:8420").is_err());
        assert!(post("example.com:80", "id.box_take", &json!({})).is_err());
    }
}
