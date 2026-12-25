//! Updates: the browser's own releases, from its repository on Arcade Git ([`REPO`]), read over the mesh (git.rs).
//!
//! A release is `releases/latest.json` on the repository's main branch: `{"record": "<JSON text>", "sig": "<hex>"}`.
//! The record: `{"name": REPO, "version": "0.1.41", "commit": "<git commit of the source>", "prev": "<the release
//! before's id>", "date": ..., "notes": "...", "files": {"windows-x64": {"path": "releases/0.1.41/<file>", "sha256":
//! "<hex>", "bytes": n}, "android": {...}, "linux-x64": {...}, "linux-arm64": {...}}}`.
//!
//! Signed as Arcade V1's own releases are (arcaded arccode.rs): the release's id is the SHA-256 of the record's text;
//! `sig` is the ed25519 signature of [`RELEASE_KEY`] over `"ARCADE browser release\0" + id`, and `pq_sig` the ML-DSA-65
//! (post-quantum) signature of [`RELEASE_PQ_KEY`] over the same bytes with context [`PQ_CONTEXT`]. Both are required
//! (V1's stage 2: an ed25519 signature alone installs nothing). Tool: `cargo run --example release`.
//!
//! Only a release signed with that key, named [`REPO`] and newer than this build is offered, never an older one; its
//! file is checked by size and SHA-256 before it is used. Windows runs the installer (no questions, then the browser
//! opens again); the phone hands the APK to Android, which shows its own Update screen and only takes an APK signed with
//! the same key as the app; Linux saves the package in Downloads (installing it needs the computer's password).

use crate::git::{Repo, Source};
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where the releases are.
pub const REPO: &str = "@the_wizard/arcade-browser";
/// The browser's release key (public half, hex ed25519). It signs browser releases and nothing else.
pub const RELEASE_KEY: &str = "062467ce90ff2fc6a3009c585164ba245b7391524c56d494c188f69c545cf8e7";
/// Its post-quantum half (hex ML-DSA-65 public key).
pub const RELEASE_PQ_KEY: &str = include_str!("release_pq_key.hex");
pub const PQ_CONTEXT: &[u8] = b"ARCADE browser release ML-DSA-65";
const TAG: &[u8] = b"ARCADE browser release\0";
const LATEST: &str = "releases/latest.json";
/// The most a release file may be.
const MOST: u64 = 120 << 20;

/// This build's version: src-tauri/Cargo.toml's, read from the file itself so the phone's engine (a crate of its own,
/// android/engine) says the same as the computers.
pub fn version() -> &'static str {
    static V: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        include_str!("../Cargo.toml")
            .lines()
            .find_map(|l| l.strip_prefix("version = \"")?.strip_suffix('"'))
            .unwrap_or(env!("CARGO_PKG_VERSION"))
    })
}

/// This build's name in a release's files.
pub fn platform() -> &'static str {
    if cfg!(feature = "phone") {
        "android"
    } else if cfg!(windows) {
        "windows-x64"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "linux-arm64"
    } else if cfg!(target_os = "linux") {
        "linux-x64"
    } else {
        "other"
    }
}

fn parts(v: &str) -> Option<Vec<u64>> {
    let p: Option<Vec<u64>> = v.trim().split('.').map(|x| x.parse().ok()).collect();
    p.filter(|p| p.len() == 3)
}

/// Whether `v` is a later version than `than` (x.y.z).
pub fn newer(than: &str, v: &str) -> bool {
    matches!((parts(than), parts(v)), (Some(a), Some(b)) if b > a)
}

type PqKey = ml_dsa::VerifyingKey<ml_dsa::MlDsa65>;

fn pq_key(hex_key: &str) -> Option<PqKey> {
    let b = hex::decode(hex_key.trim()).ok()?;
    let enc = ml_dsa::EncodedVerifyingKey::<ml_dsa::MlDsa65>::try_from(&b[..]).ok()?;
    Some(PqKey::decode(&enc))
}

/// The bytes both keys sign: the tag, then the release's id (the hex SHA-256 of the record's text).
pub fn message(record: &str) -> Vec<u8> {
    [TAG, hex::encode(Sha256::digest(record)).as_bytes()].concat()
}

/// The record of a `latest.json`, when `key` and `pq` (hex) both signed it and it names [`REPO`].
pub fn signed(text: &[u8], key: &str, pq: &str) -> Option<Value> {
    let v: Value = serde_json::from_slice(text).ok()?;
    let record = v["record"].as_str()?;
    let sig: [u8; 64] = hex::decode(v["sig"].as_str()?.trim()).ok()?.try_into().ok()?;
    let key: [u8; 32] = hex::decode(key).ok()?.try_into().ok()?;
    let said = message(record);
    VerifyingKey::from_bytes(&key).ok()?.verify_strict(&said, &Signature::from_bytes(&sig)).ok()?;
    let raw = hex::decode(v["pq_sig"].as_str()?.trim()).ok()?;
    let enc = ml_dsa::EncodedSignature::<ml_dsa::MlDsa65>::try_from(&raw[..]).ok()?;
    let ps = ml_dsa::Signature::<ml_dsa::MlDsa65>::decode(&enc)?;
    pq_key(pq)?.verify_with_context(&said, PQ_CONTEXT, &ps).then_some(())?;
    let r: Value = serde_json::from_str(record).ok()?;
    (r["name"] == REPO && parts(r["version"].as_str()?).is_some()).then_some(r)
}

/// A release's file for this build.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub version: String,
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub notes: String,
}

impl Offer {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or("update")
    }
}

fn plain(path: &str) -> bool {
    path.starts_with("releases/") && !path.contains("..") && !path.ends_with('/') && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
}

/// What a signed record offers `platform`, when it is newer than `than`.
pub fn offer(r: &Value, platform: &str, than: &str) -> Option<Offer> {
    let v = r["version"].as_str()?;
    let f = &r["files"][platform];
    let (path, sha, bytes) = (f["path"].as_str()?, f["sha256"].as_str()?, f["bytes"].as_u64()?);
    (newer(than, v) && plain(path) && sha.len() == 64 && hex::decode(sha).is_ok() && bytes > 0 && bytes <= MOST).then(|| Offer {
        version: v.to_string(),
        path: path.to_string(),
        sha256: sha.to_lowercase(),
        bytes,
        notes: r["notes"].as_str().unwrap_or("").chars().take(600).collect(),
    })
}

/// How the updates stand, for Settings.
#[derive(Default)]
struct Now {
    /// "", "checking", "downloading", "ready", "installing".
    state: &'static str,
    checked_at: u64,
    latest: Option<String>,
    offer: Option<Offer>,
    error: Option<String>,
    file: Option<PathBuf>,
}

static NOW: Mutex<Now> = Mutex::new(Now { state: "", checked_at: 0, latest: None, offer: None, error: None, file: None });

fn secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn status() -> Value {
    let n = NOW.lock().unwrap();
    json!({
        "version": version(), "platform": platform(), "repo": REPO, "state": n.state, "checked_at": n.checked_at,
        "latest": n.latest, "newer": n.offer.as_ref().map(|o| json!({"version": o.version, "bytes": o.bytes, "notes": o.notes})),
        "error": n.error, "ready": n.file.is_some(),
    })
}

fn set(f: impl FnOnce(&mut Now)) {
    f(&mut NOW.lock().unwrap())
}

/// Look for a newer release now.
pub fn check(src: &dyn Source) -> Result<Option<Offer>, String> {
    set(|n| {
        n.state = "checking";
        n.error = None;
    });
    let r = (|| {
        let text = Repo::open(src, REPO)?.file("", LATEST)?;
        signed(&text, RELEASE_KEY, RELEASE_PQ_KEY).ok_or_else(|| "the newest release there isn't signed with both of the browser's release keys".to_string())
    })();
    // (Arcades share Arcade Git only with a browser whose @name is proven.)
    let r = r.map_err(|e| if e.contains("@handle") { "updates are read from the mesh once your @name is proven: claim one in the Wallet".to_string() } else { e });
    set(|n| {
        n.state = "";
        n.checked_at = secs();
        match &r {
            Ok(rec) => {
                n.latest = rec["version"].as_str().map(String::from);
                let o = offer(rec, platform(), version());
                if n.offer.as_ref().map(|x| &x.sha256) != o.as_ref().map(|x| &x.sha256) {
                    n.file = None;
                }
                n.offer = o;
            }
            Err(e) => n.error = Some(e.clone()),
        }
    });
    r.map(|rec| offer(&rec, platform(), version()))
}

/// Whether `b` is the file `o` names.
pub fn matches(o: &Offer, b: &[u8]) -> bool {
    b.len() as u64 == o.bytes && hex::encode(Sha256::digest(b)) == o.sha256
}

/// The file of the newest release, read over the mesh and checked, kept in `dir`. Asked again, the one kept is used.
pub fn fetch(src: &dyn Source, dir: &Path) -> Result<(Offer, PathBuf), String> {
    let o = match NOW.lock().unwrap().offer.clone() {
        Some(o) => o,
        None => check(src)?.ok_or("you're on the latest release")?,
    };
    if let Some(f) = NOW.lock().unwrap().file.clone() {
        if std::fs::read(&f).map(|b| matches(&o, &b)).unwrap_or(false) {
            return Ok((o, f));
        }
    }
    set(|n| n.state = "downloading");
    let r = (|| {
        let b = Repo::open(src, REPO)?.file("", &o.path)?;
        if !matches(&o, &b) {
            return Err("the file there isn't the one the release names".to_string());
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        // (Anything an earlier update left is no use now.)
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let _ = std::fs::remove_file(e.path());
        }
        let f = dir.join(o.name());
        let part = dir.join(format!("{}.part", o.name()));
        std::fs::write(&part, &b).map_err(|e| e.to_string())?;
        std::fs::rename(&part, &f).map_err(|e| e.to_string())?;
        Ok(f)
    })();
    set(|n| match &r {
        Ok(f) => {
            n.state = "ready";
            n.file = Some(f.clone());
        }
        Err(e) => {
            n.state = "";
            n.error = Some(e.clone());
        }
    });
    r.map(|f| (o, f))
}

pub fn installing() {
    set(|n| n.state = "installing");
}

/// Windows: the installer, run with no questions as an update; it opens the browser again when it's done. The browser
/// must close straight after (the installer waits for it).
#[cfg(windows)]
pub fn run_installer(f: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const DETACHED: u32 = 0x0000_0008;
    std::process::Command::new(f).args(["/P", "/UPDATE", "/R"]).creation_flags(DETACHED).spawn().map(|_| ()).map_err(|e| format!("the installer didn't start: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn pq(seed: u8) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
        ml_dsa::SigningKey::<ml_dsa::MlDsa65>::from_seed(&[seed; 32].into())
    }

    fn pq_hex(seed: u8) -> String {
        use ml_dsa::signature::Keypair;
        hex::encode(pq(seed).verifying_key().encode())
    }

    fn latest(k: &SigningKey, record: &Value) -> Vec<u8> {
        let text = record.to_string();
        let sig = k.sign(&message(&text));
        let ps = pq(1).expanded_key().sign_deterministic(&message(&text), PQ_CONTEXT).unwrap();
        json!({"record": text, "sig": hex::encode(sig.to_bytes()), "pq_sig": hex::encode(ps.encode())}).to_string().into_bytes()
    }

    #[test]
    fn the_version_is_the_browsers() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn versions() {
        assert!(newer("0.1.40", "0.1.41"));
        assert!(newer("0.1.40", "0.2.0"));
        assert!(newer("0.9.9", "1.0.0"));
        assert!(!newer("0.1.40", "0.1.40"));
        assert!(!newer("0.1.41", "0.1.40"));
        assert!(!newer("0.1.40", "0.1.4x"));
        assert!(!newer("0.1.40", "0.1"));
    }

    #[test]
    fn only_a_signed_newer_release_for_this_build_is_offered() {
        let k = SigningKey::from_bytes(&[7; 32]);
        let pk = hex::encode(k.verifying_key().to_bytes());
        let sha = hex::encode(Sha256::digest(b"setup"));
        let rec = json!({"name": REPO, "version": "0.1.41", "notes": "x", "files": {"windows-x64": {"path": "releases/0.1.41/setup.exe", "sha256": sha, "bytes": 5}}});
        let pqk = pq_hex(1);
        let r = signed(&latest(&k, &rec), &pk, &pqk).unwrap();
        let o = offer(&r, "windows-x64", "0.1.40").unwrap();
        assert_eq!((o.version.as_str(), o.name(), o.bytes), ("0.1.41", "setup.exe", 5));
        assert!(matches(&o, b"setup"));
        assert!(!matches(&o, b"setuq"));
        // Not newer, another platform: nothing.
        assert!(offer(&r, "windows-x64", "0.1.41").is_none());
        assert!(offer(&r, "windows-x64", "0.1.50").is_none());
        assert!(offer(&r, "android", "0.1.40").is_none());
        // Another key, a changed record, another name, a path outside releases/: refused.
        let other = hex::encode(SigningKey::from_bytes(&[8; 32]).verifying_key().to_bytes());
        assert!(signed(&latest(&k, &rec), &other, &pqk).is_none());
        let mut v: Value = serde_json::from_slice(&latest(&k, &rec)).unwrap();
        v["record"] = json!(v["record"].as_str().unwrap().replace("0.1.41", "0.1.99"));
        assert!(signed(v.to_string().as_bytes(), &pk, &pqk).is_none());
        // The post-quantum signature: required, and by the pinned key.
        let mut v: Value = serde_json::from_slice(&latest(&k, &rec)).unwrap();
        assert!(signed(v.to_string().as_bytes(), &pk, &pq_hex(2)).is_none());
        v.as_object_mut().unwrap().remove("pq_sig");
        assert!(signed(v.to_string().as_bytes(), &pk, &pqk).is_none());
        let mut v: Value = serde_json::from_slice(&latest(&k, &rec)).unwrap();
        let mut bad = hex::decode(v["pq_sig"].as_str().unwrap()).unwrap();
        bad[100] ^= 1;
        v["pq_sig"] = json!(hex::encode(bad));
        assert!(signed(v.to_string().as_bytes(), &pk, &pqk).is_none());
        let mut named = rec.clone();
        named["name"] = json!("@someone/arcade-browser");
        assert!(signed(&latest(&k, &named), &pk, &pqk).is_none());
        let mut out = rec.clone();
        out["files"]["windows-x64"]["path"] = json!("../setup.exe");
        assert!(offer(&signed(&latest(&k, &out), &pk, &pqk).unwrap(), "windows-x64", "0.1.40").is_none());
    }

    /// A latest.json the release tool wrote (LATEST= its path), checked with the browser's own key.
    #[test]
    #[ignore]
    fn tool_output() {
        let r = signed(&std::fs::read(std::env::var("LATEST").unwrap()).unwrap(), RELEASE_KEY, RELEASE_PQ_KEY).expect("signed with both release keys");
        let o = offer(&r, "windows-x64", "0.1.40").expect("offered");
        let b = std::fs::read(std::path::Path::new(&std::env::var("REPO_DIR").unwrap()).join(&o.path)).unwrap();
        assert!(matches(&o, &b));
        println!("ok: {} {} {} bytes", o.version, o.path, o.bytes);
    }

    #[test]
    fn the_key_is_set() {
        assert_eq!(hex::decode(RELEASE_KEY).map(|k| k.len()), Ok(32));
        assert!(pq_key(RELEASE_PQ_KEY).is_some());
    }
}
