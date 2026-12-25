//! "Use the wallet of the Arcade on this computer" (Settings; a computer only). While it's on, the browser links to
//! that arcade only and opens its wallet and @name from it: the arcade's words are asked for over its own /rpc, with
//! the cookie it writes at each start (<home>/.cookie, readable by its user only), and kept in memory only, never on
//! disk. Everything the wallet keeps beside it (its @name's proof, messages, saved passwords, the last balances) goes
//! in a profile of its own, `node-profile`, so the browser's own wallet and its files stay as they were. Turned off,
//! the browser forgets all that: the words go from memory at once, the profile folder at the next start.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The switch, in the browser's own folder (never in the node profile).
const FILE: &str = "nodewallet.json";
/// The profile used while it's on.
pub const PROFILE: &str = "node-profile";
/// What the profile starts with from the browser's own folder: the user's favourites, history and look.
const CARRIED: &[&str] = &["favourites", "history", "settings"];
/// Settings that belong to a wallet: never carried into the profile.
const WALLET_SETTINGS: &[&str] = &["tag", "tag_chain", "tag_txid", "dev_arcade"];

#[derive(Clone, Debug, PartialEq)]
pub struct Conf {
    /// The arcade's web port (its /rpc): this computer only.
    pub http: String,
    /// Its mesh port, the one arcade the browser links to.
    pub mesh: String,
    /// The cookie file, when the user gave one; otherwise looked for (WSL homes, then Windows').
    pub cookie: Option<String>,
}

impl Default for Conf {
    fn default() -> Self {
        Conf { http: "127.0.0.1:8420".into(), mesh: "127.0.0.1:8421".into(), cookie: None }
    }
}

/// The browser's own folder, from the folder in use (the profile's parent while it's on).
pub fn main_of(dir: &Path) -> PathBuf {
    if dir.file_name().is_some_and(|n| n == PROFILE) { dir.parent().map(Path::to_path_buf).unwrap_or_else(|| dir.to_path_buf()) } else { dir.to_path_buf() }
}

/// Whether the folder in use is the node profile (the switch was on at start).
pub fn active(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n == PROFILE)
}

/// The switch as saved (None: off).
pub fn conf(main: &Path) -> Option<Conf> {
    let v: Value = std::fs::read(main.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok())?;
    if v["on"] != true || cfg!(feature = "phone") {
        return None;
    }
    let d = Conf::default();
    let s = |k: &str| v[k].as_str().map(str::trim).filter(|x| !x.is_empty()).map(String::from);
    Some(Conf { http: s("http").unwrap_or(d.http), mesh: s("mesh").unwrap_or(d.mesh), cookie: s("cookie") })
}

/// Only an address on this computer: the cookie opens everything on the arcade, so it goes nowhere else.
pub fn loopback(at: &str) -> bool {
    let Some((h, p)) = at.rsplit_once(':') else { return false };
    p.parse::<u16>().is_ok_and(|p| p > 0) && matches!(h, "127.0.0.1" | "localhost" | "[::1]")
}

/// Saves the switch. On: from the next start. Off: the caller forgets the wallet now; the profile goes at the next start.
pub fn set(main: &Path, on: bool, http: Option<&str>, mesh: Option<&str>, cookie: Option<&str>) -> Result<(), String> {
    let d = Conf::default();
    let http = http.map(str::trim).filter(|x| !x.is_empty()).unwrap_or(&d.http);
    let mesh = mesh.map(str::trim).filter(|x| !x.is_empty()).unwrap_or(&d.mesh);
    if !loopback(http) || !loopback(mesh) {
        return Err("the arcade on this computer only: 127.0.0.1:port".into());
    }
    let cookie = cookie.map(str::trim).filter(|x| !x.is_empty());
    if cookie.is_some_and(|c| c.len() > 400 || c.chars().any(char::is_control)) {
        return Err("not a file path".into());
    }
    let v = json!({"on": on, "http": http, "mesh": mesh, "cookie": cookie});
    let tmp = main.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(&v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, main.join(FILE)).map_err(|e| e.to_string())
}

/// What the settings show.
pub fn saved(main: &Path) -> Value {
    let v: Value = std::fs::read(main.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let d = Conf::default();
    json!({"on": v["on"] == true, "http": v["http"].as_str().unwrap_or(&d.http), "mesh": v["mesh"].as_str().unwrap_or(&d.mesh), "cookie": v["cookie"]})
}

/// The folder the engine runs in: the node profile while the switch is on (made, and given the user's favourites,
/// history and look the first time); otherwise the browser's own, with a profile left from before removed (forgotten).
pub fn profile_dir(main: PathBuf) -> PathBuf {
    let p = main.join(PROFILE);
    if conf(&main).is_none() {
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(&p);
        }
        return main;
    }
    if !p.is_dir() && std::fs::create_dir_all(&p).is_ok() {
        for name in CARRIED {
            let mut v = crate::read_store(&main, name);
            if v.is_null() {
                continue;
            }
            if *name == "settings" {
                if let Some(o) = v.as_object_mut() {
                    for k in WALLET_SETTINGS {
                        o.remove(*k);
                    }
                }
            }
            let _ = crate::write_store(&p, name, &v);
        }
    }
    p
}

/// Where an arcade on this computer may keep its cookie: the user's WSL homes (each distro's), then Windows'.
fn cookie_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    // (The browser running on Linux or in WSL itself: this user's own home.)
    #[cfg(not(windows))]
    if let Some(h) = std::env::var_os("HOME") {
        out.push(PathBuf::from(h).join(".local").join("share").join("arcade").join(".cookie"));
    }
    // (Listing \\wsl.localhost itself fails on Windows: each distro is named by wsl.exe and opened by its path.)
    let named = wsl_distros();
    for root in [r"\\wsl.localhost", r"\\wsl$"] {
        let mut dirs: Vec<PathBuf> = named.iter().map(|n| PathBuf::from(root).join(n)).collect();
        if let Ok(listed) = std::fs::read_dir(root) {
            for d in listed.flatten().map(|d| d.path()) {
                if !dirs.contains(&d) {
                    dirs.push(d);
                }
            }
        }
        for d in dirs.into_iter().filter(|d| d.is_dir()) {
            let home = d.join("home");
            for u in std::fs::read_dir(&home).into_iter().flatten().flatten() {
                out.push(u.path().join(".local").join("share").join("arcade").join(".cookie"));
            }
            out.push(d.join("root").join(".local").join("share").join("arcade").join(".cookie"));
        }
        if !out.is_empty() {
            break;
        }
    }
    for var in ["LOCALAPPDATA", "APPDATA"] {
        if let Some(v) = std::env::var_os(var) {
            out.push(PathBuf::from(&v).join("arcade").join(".cookie"));
            out.push(PathBuf::from(v).join("Arcade").join(".cookie"));
        }
    }
    out
}

/// The WSL distros' names (`wsl.exe -l -q`, UTF-16), asked once a run; none off Windows or without WSL.
fn wsl_distros() -> Vec<String> {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let out = std::process::Command::new("wsl.exe").args(["-l", "-q"]).creation_flags(0x0800_0000).output();
            if let Some(o) = out.ok().filter(|o| o.status.success()) {
                let u: Vec<u16> = o.stdout.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                return String::from_utf16_lossy(&u).lines().map(|l| l.trim().trim_matches('\0').to_string())
                    .filter(|n| !n.is_empty() && n.len() < 100 && !n.contains(['\\', '/', ':'])).collect();
            }
        }
        Vec::new()
    }).clone()
}

/// The cookie ("__cookie__:secret"): the newest one found (the arcade writes a fresh one at each start).
fn cookie(c: &Conf) -> Result<zeroize::Zeroizing<String>, String> {
    let files = match &c.cookie {
        Some(f) => vec![PathBuf::from(f)],
        None => cookie_files(),
    };
    let newest = files.iter().filter_map(|f| Some((std::fs::metadata(f).ok()?.modified().ok()?, f))).max_by_key(|(t, _)| *t).map(|(_, f)| f.clone());
    let f = newest.ok_or("no Arcade cookie found on this computer: is the arcade running? (Settings: give its <home>/.cookie file)")?;
    let s = zeroize::Zeroizing::new(std::fs::read_to_string(&f).map_err(|e| format!("can't read the arcade's cookie: {e}"))?);
    let t = s.trim();
    if !t.starts_with("__cookie__:") || t.len() > 200 {
        return Err("that isn't an Arcade cookie file".into());
    }
    Ok(zeroize::Zeroizing::new(t.to_string()))
}

/// One command on the arcade, as its /rpc answers (every command, with the cookie).
pub fn rpc(c: &Conf, method: &str, params: Value) -> Result<Value, String> {
    use base64::Engine;
    if !loopback(&c.http) {
        return Err("the arcade on this computer only".into());
    }
    let auth = zeroize::Zeroizing::new(format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(cookie(c)?.as_bytes())));
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).redirects(0).build();
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let r = match agent.post(&format!("http://{}/rpc", c.http)).set("Authorization", &auth).set("Content-Type", "application/json").send_string(&body.to_string()) {
        Ok(r) => r,
        Err(ureq::Error::Status(401, _)) => return Err("the arcade refused its cookie: it may have just restarted, try again".into()),
        Err(e) => return Err(format!("the arcade on this computer doesn't answer at {}: {e}", c.http)),
    };
    let v: Value = serde_json::from_str(&r.into_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
        return Err(e["message"].as_str().unwrap_or("the arcade refused").to_string());
    }
    Ok(v["result"].clone())
}

/// The arcade's @name: its first confirmed claim (else the first one it has).
pub fn tag_of(claims: &Value) -> Option<String> {
    let list = claims.as_array()?;
    let ok = |c: &&Value| c["tag"].as_str().is_some_and(|t| !t.is_empty());
    list.iter().filter(ok).find(|c| c["status"] == "confirmed").or_else(|| list.iter().find(ok)).and_then(|c| c["tag"].as_str()).map(String::from)
}

/// Opens `w` with the arcade's wallet (its words and their key scheme, in memory only) and gives its @name.
pub fn open(c: &Conf, w: &crate::wallet::Wallet) -> Result<Option<String>, String> {
    let v = rpc(c, "wallet.phrase", json!({}))?;
    let stored = {
        let words = zeroize::Zeroizing::new(v["phrase"].as_str().ok_or("the arcade has no wallet yet")?.to_string());
        crate::wallet::check_words(&words, v["paths"] == "standard")?
    };
    drop(v);
    w.unlock_from_node(&stored)?;
    let claimed = tag_of(&rpc(c, "tag.list", json!({}))?);
    let addrs: Vec<String> = ["arc", "arctest"].iter().filter_map(|k| w.address(k).ok()).collect();
    Ok(claimed.or_else(|| held(&addrs, |a| rpc(c, "ledger.profile", json!({"address": a})).ok())))
}

/// The @name one of the wallet's own ARCADE addresses holds on the chain (the arcade's `ledger.profile`), for when
/// `tag.list` has none: that lists only the claims this arcade sent, not a name from before the chain's start
/// (block 0) or claimed elsewhere with the same words.
fn held(addrs: &[String], profile: impl Fn(&str) -> Option<Value>) -> Option<String> {
    addrs.iter().find_map(|a| {
        let v = profile(a)?;
        (v["address"] == a.as_str()).then(|| v["tag"].as_str().filter(|t| !t.is_empty()).map(String::from)).flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_computer() {
        assert!(loopback("127.0.0.1:8420") && loopback("localhost:1") && loopback("[::1]:8420"));
        for x in ["10.0.0.2:8420", "127.0.0.1", "127.0.0.1:x", "example.com:8420", "127.0.0.1.evil.com:80", ":8420"] {
            assert!(!loopback(x), "{x}");
        }
        let d = std::env::temp_dir().join(format!("nw-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(set(&d, true, Some("192.168.1.5:8420"), None, None).is_err());
        assert!(conf(&d).is_none());
        set(&d, true, None, Some("127.0.0.1:9421"), None).unwrap();
        assert_eq!(conf(&d), Some(Conf { mesh: "127.0.0.1:9421".into(), ..Conf::default() }));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_profile_is_its_own_and_forgotten_when_off() {
        let d = std::env::temp_dir().join(format!("nwp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        crate::write_store(&d, "settings", &json!({"tag": "mine", "tag_chain": "doge", "look": "x", "dev_arcade": "1.2.3.4:5"})).unwrap();
        crate::write_store(&d, "favourites", &json!([{"url": "https://a"}])).unwrap();
        std::fs::write(d.join("tagproof.json"), b"{}").unwrap();
        assert_eq!(profile_dir(d.clone()), d);
        set(&d, true, None, None, None).unwrap();
        let p = profile_dir(d.clone());
        assert!(active(&p) && main_of(&p) == d);
        assert_eq!(crate::read_store(&p, "settings"), json!({"look": "x"}));
        assert_eq!(crate::read_store(&p, "favourites"), json!([{"url": "https://a"}]));
        assert!(!p.join("tagproof.json").exists());
        std::fs::write(p.join("tagproof.json"), b"{}").unwrap();
        set(&d, false, None, None, None).unwrap();
        assert_eq!(profile_dir(d.clone()), d);
        assert!(!p.exists());
        // The browser's own files are as they were.
        assert_eq!(crate::read_store(&d, "settings")["tag"], "mine");
        assert!(d.join("tagproof.json").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn its_name() {
        assert_eq!(tag_of(&json!([{"tag": "a", "status": "sent"}, {"tag": "b", "status": "confirmed"}])), Some("b".into()));
        assert_eq!(tag_of(&json!([{"tag": "a", "status": "sent"}])), Some("a".into()));
        assert_eq!(tag_of(&json!([])), None);
    }

    #[test]
    fn a_name_on_the_chain_is_found_without_claims() {
        let addrs = ["Aone".to_string(), "atwo".to_string()];
        let chain = |a: &str| match a {
            "Aone" => Some(json!({"address": "Aone", "tag": null})),
            "atwo" => Some(json!({"address": "atwo", "tag": "heimy"})),
            _ => None,
        };
        assert_eq!(held(&addrs, chain), Some("heimy".into()));
        assert_eq!(held(&addrs[..1], chain), None);
        // (An answer about another address, or none at all, names nothing.)
        assert_eq!(held(&addrs, |_| Some(json!({"address": "other", "tag": "x"}))), None);
        assert_eq!(held(&addrs, |_| None), None);
    }
}
