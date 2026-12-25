//! The browser's release tool (src/update.rs reads what it writes).
//!
//! Signed as Arcade V1's releases (arcaded arccode.rs, scripts/code-publish.py): an ed25519 key and an ML-DSA-65
//! (post-quantum) key, both over "ARCADE browser release\0" + the record's id (hex SHA-256 of its text).
//!
//!   cargo run --release --example release -- newkey <key file>
//!       Makes the ed25519 release key: the private half goes into <key file> (never shown; keep a copy offline), the
//!       public half (hex) is printed, for update.rs's RELEASE_KEY.
//!   cargo run --release --example release -- newpqkey <seed file> <public key file>
//!       Makes the ML-DSA-65 release key: its seed (hex) goes into <seed file> (never shown; keep a copy offline), its
//!       public key (hex) into <public key file> (src/release_pq_key.hex).
//!   cargo run --release --example release -- sign <key file> <seed file> <repo folder> <version> "<notes>" <commit> <platform>=<file> ...
//!       Copies each file into <repo folder>/releases/<version>/ and writes the signed record as
//!       releases/<version>/release.json and releases/latest.json. <commit>: the git commit of the source it was built
//!       from. The release before (releases/latest.json there now) is named as prev. Platforms: windows-x64, android,
//!       linux-x64, linux-arm64.

use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

const REPO: &str = "@the_wizard/arcade-browser";
const TAG: &[u8] = b"ARCADE browser release\0";
const PQ_CONTEXT: &[u8] = b"ARCADE browser release ML-DSA-65";
const PLATFORMS: &[&str] = &["windows-x64", "android", "linux-x64", "linux-arm64"];

fn key(file: &str) -> SigningKey {
    let b = std::fs::read(file).expect("the key file can't be read");
    let b: [u8; 32] = b.try_into().expect("not a key file");
    SigningKey::from_bytes(&b)
}

fn pq_key(file: &str) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
    let b: [u8; 32] = hex::decode(std::fs::read_to_string(file).expect("the seed file can't be read").trim()).expect("not a seed file").try_into().expect("not a seed file");
    ml_dsa::SigningKey::<ml_dsa::MlDsa65>::from_seed(&b.into())
}

fn message(record: &str) -> Vec<u8> {
    [TAG, hex::encode(Sha256::digest(record)).as_bytes()].concat()
}

fn safe(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("newkey") if a.len() == 2 => {
            let p = Path::new(&a[1]);
            assert!(!p.exists(), "that key file is there already: nothing changed");
            let k = SigningKey::generate(&mut rand::rngs::OsRng);
            std::fs::write(p, k.to_bytes()).expect("the key file can't be written");
            println!("{}", hex::encode(k.verifying_key().to_bytes()));
        }
        Some("newpqkey") if a.len() == 3 => {
            use ml_dsa::signature::Keypair;
            let p = Path::new(&a[1]);
            assert!(!p.exists(), "that seed file is there already: nothing changed");
            let seed: [u8; 32] = rand::random();
            std::fs::write(p, hex::encode(seed)).expect("the seed file can't be written");
            let pk = hex::encode(pq_key(&a[1]).verifying_key().encode());
            std::fs::write(&a[2], &pk).expect("the public key file can't be written");
            println!("ML-DSA-65 public key: {} hex characters, in {}", pk.len(), a[2]);
        }
        Some("pubkey") if a.len() == 2 => println!("{}", hex::encode(key(&a[1]).verifying_key().to_bytes())),
        Some("sign") if a.len() >= 8 => {
            let (k, pq) = (key(&a[1]), pq_key(&a[2]));
            let (repo, version, notes, commit) = (Path::new(&a[3]), &a[4], &a[5], &a[6]);
            assert!(commit.len() == 40 && hex::decode(commit).is_ok(), "commit: the source's git commit (40 hex)");
            // (The release before: its id, as V1's records name theirs.)
            let prev = std::fs::read(repo.join("releases").join("latest.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .and_then(|v| v["record"].as_str().map(|r| hex::encode(Sha256::digest(r)))).unwrap_or_default();
            assert!(version.split('.').count() == 3 && version.split('.').all(|x| x.parse::<u64>().is_ok()), "version: x.y.z");
            let dir = repo.join("releases").join(version);
            std::fs::create_dir_all(&dir).unwrap();
            let mut files = serde_json::Map::new();
            for f in &a[7..] {
                let (platform, file) = f.split_once('=').expect("<platform>=<file>");
                assert!(PLATFORMS.contains(&platform), "platform: one of {PLATFORMS:?}");
                let b = std::fs::read(file).expect("a file can't be read");
                let name = Path::new(file).file_name().unwrap().to_string_lossy().replace(' ', "-");
                assert!(safe(&name), "{name}: letters, digits, . _ - only");
                std::fs::write(dir.join(&name), &b).unwrap();
                files.insert(platform.into(), json!({"path": format!("releases/{version}/{name}"), "sha256": hex::encode(Sha256::digest(&b)), "bytes": b.len()}));
            }
            let date = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
            let record = json!({"name": REPO, "version": version, "commit": commit, "prev": prev, "date": date, "notes": notes, "files": files}).to_string();
            let sig = k.sign(&message(&record));
            let pq_sig = pq.expanded_key().sign_deterministic(&message(&record), PQ_CONTEXT).expect("ML-DSA signing");
            let out: Value = json!({"record": record, "sig": hex::encode(sig.to_bytes()), "pq_sig": hex::encode(pq_sig.encode())});
            let text = serde_json::to_string_pretty(&out).unwrap() + "\n";
            std::fs::write(dir.join("release.json"), &text).unwrap();
            std::fs::write(repo.join("releases").join("latest.json"), &text).unwrap();
            println!("{record}");
        }
        _ => eprintln!("newkey <key file> | newpqkey <seed file> <public key file> | pubkey <key file> | sign <key file> <seed file> <repo folder> <version> \"<notes>\" <commit> <platform>=<file> ..."),
    }
}
