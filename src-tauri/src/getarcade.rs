//! Where to download Arcade V1 (the welcome page's "Download Arcade V1"), read from arcade-nodes.com when the user
//! asks. A file is only offered when its checksum is in a release record signed by Arcade's release key, the key Arcade's
//! own updater trusts (crates/arcaded/src/arccode.rs, docs/RELEASE-KEY.md): the site alone isn't enough.

use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::time::Duration;

pub const SITE: &str = "https://arcade-nodes.com";
const RELEASE_KEY: &str = "9c955cd5c945d72775f2fa8592b13f5098285d1205edd0be2cca11591b2a008a";

fn get(agent: &ureq::Agent, path: &str) -> Result<String, String> {
    let mut s = String::new();
    let r = agent.get(&format!("{SITE}{path}")).call().map_err(|_| "arcade-nodes.com didn't answer".to_string())?;
    r.into_reader().take(1 << 20).read_to_string(&mut s).map_err(|e| e.to_string())?;
    Ok(s)
}

/// The record in `text` ({record, sig}), when Arcade's release key signed it.
fn signed(text: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(text).ok()?;
    let record = v["record"].as_str()?;
    let sig: [u8; 64] = hex::decode(v["sig"].as_str()?).ok()?.try_into().ok()?;
    let key: [u8; 32] = hex::decode(RELEASE_KEY).ok()?.try_into().ok()?;
    let said = [b"ARCADE code release\0".as_slice(), hex::encode(Sha256::digest(record)).as_bytes()].concat();
    VerifyingKey::from_bytes(&key).ok()?.verify_strict(&said, &Signature::from_bytes(&sig)).ok()?;
    serde_json::from_str(record).ok()
}

fn plain(path: &str) -> bool {
    path.starts_with("/code/") && !path.contains("..") && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
}

/// {version, files: {platform: {version, url, sha256, bytes}}} of `index` (latest.json), each file checked against its
/// signed record, which `record` reads by path.
fn offered(index: &Value, mut record: impl FnMut(&str) -> Option<Value>) -> Value {
    let mut files = serde_json::Map::new();
    for (name, f) in index["programs"].as_object().into_iter().flatten() {
        let (Some(file), Some(rec)) = (f["file"].as_str(), f["record"].as_str()) else { continue };
        let Some(r) = (plain(file) && plain(rec)).then(|| record(rec)).flatten() else { continue };
        let same = &r["files"][format!("program-{name}")];
        if r["name"] == "@arcade/arcade-v1" && r["version"] == f["version"] && same["sha256"].is_string() && same["sha256"] == f["sha256"] && same["bytes"] == f["bytes"] {
            files.insert(name.clone(), json!({"version": r["version"], "url": format!("{SITE}{file}"), "sha256": same["sha256"], "bytes": same["bytes"]}));
        }
    }
    json!({"version": index["release"]["tag"], "files": files})
}

pub fn downloads() -> Result<Value, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).redirects(3).https_only(true).user_agent("Arcade Browser").build();
    let index: Value = serde_json::from_str(&get(&agent, "/code/latest.json")?).map_err(|_| "arcade-nodes.com's list can't be read".to_string())?;
    let mut read: HashMap<String, Option<Value>> = HashMap::new();
    Ok(offered(&index, |p| read.entry(p.to_string()).or_insert_with(|| get(&agent, p).ok().and_then(|t| signed(&t))).clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_in_a_signed_record_are_offered() {
        // The real v0.1.201 record.
        let text = include_str!("../tests/release-v0.1.201.json");
        let rec = signed(text).expect("signed by the release key");
        assert!(signed(&text.replace("65617667", "65617668")).is_none(), "a changed record");
        let win = json!({"version": "v0.1.201", "file": "/code/a.zip", "record": "/code/r.json", "sha256": rec["files"]["program-windows-x86_64"]["sha256"], "bytes": 65617667});
        let of = |f: &Value| offered(&json!({"release": {"tag": "v9"}, "programs": {"windows-x86_64": f}}), |_| Some(rec.clone()))["files"].as_object().unwrap().len();
        assert_eq!(of(&win), 1);
        for (k, v) in [("sha256", json!("00")), ("version", json!("v0.1.202")), ("file", json!("//evil.example/a.zip")), ("file", json!("/code/../a")), ("record", json!(null))] {
            let mut f = win.clone();
            f[k] = v;
            assert_eq!(of(&f), 0, "{k}");
        }
    }
}
