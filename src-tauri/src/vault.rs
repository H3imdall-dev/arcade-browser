//! The wallet's words on this computer: encrypted with the user's password (Argon2id, then XChaCha20-Poly1305), and
//! on Windows sealed again to this Windows account (DPAPI), so the file is useless copied anywhere else.
//! The words never leave the Rust side and are never written in the clear.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;
const M_KIB: u32 = 64 * 1024;
const T: u32 = 3;

pub fn path(dir: &Path) -> PathBuf {
    dir.join("wallet.vault")
}

pub fn exists(dir: &Path) -> bool {
    path(dir).exists()
}

fn derive(password: &str, salt: &[u8], m: u32, t: u32) -> Result<Zeroizing<[u8; 32]>, String> {
    let params = Params::new(m, t, 1, Some(32)).map_err(|e| e.to_string())?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(password.as_bytes(), salt, &mut *key).map_err(|e| e.to_string())?;
    Ok(key)
}

/// Write `secret` (the stored words) under `password`.
pub fn save(dir: &Path, password: &str, secret: &str) -> Result<(), String> {
    if password.chars().count() < 8 {
        return Err("use a password of at least 8 characters".into());
    }
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut nonce);
    let key = derive(password, &salt, M_KIB, T)?;
    let ct = XChaCha20Poly1305::new((&*key).into()).encrypt(XNonce::from_slice(&nonce), secret.as_bytes()).map_err(|_| "encryption failed".to_string())?;
    let doc = json!({"v": 1, "kdf": "argon2id", "m": M_KIB, "t": T, "salt": B64.encode(salt), "nonce": B64.encode(nonce), "ct": B64.encode(ct)});
    let bytes = seal(doc.to_string().as_bytes())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("wallet.vault.tmp");
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path(dir)).map_err(|e| e.to_string())
}

/// The stored words, if `password` opens the vault.
pub fn open(dir: &Path, password: &str) -> Result<Zeroizing<String>, String> {
    let raw = std::fs::read(path(dir)).map_err(|_| "no wallet on this computer yet".to_string())?;
    let doc: Value = serde_json::from_slice(&unseal(&raw)?).map_err(|_| "the wallet file is damaged".to_string())?;
    let b = |k: &str| B64.decode(doc[k].as_str().unwrap_or("")).map_err(|_| "the wallet file is damaged".to_string());
    let (salt, nonce, ct) = (b("salt")?, b("nonce")?, b("ct")?);
    if nonce.len() != 24 {
        return Err("the wallet file is damaged".into());
    }
    let key = derive(password, &salt, doc["m"].as_u64().unwrap_or(M_KIB as u64) as u32, doc["t"].as_u64().unwrap_or(T as u64) as u32)?;
    let pt = XChaCha20Poly1305::new((&*key).into()).decrypt(XNonce::from_slice(&nonce), ct.as_slice()).map_err(|_| "wrong password".to_string())?;
    Ok(Zeroizing::new(String::from_utf8(pt).map_err(|_| "the wallet file is damaged".to_string())?))
}

pub fn remove(dir: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(dir.join(BALANCES));
    let _ = std::fs::remove_file(dir.join(MORE));
    std::fs::remove_file(path(dir)).map_err(|e| e.to_string())
}

// ---- what belongs to the open wallet: encrypted under a key made from its seed, so only it can read it ----

/// The last balances seen, and the wallets added beside the 12 words.
pub const BALANCES: &str = "balances.box";
pub const MORE: &str = "wallets.box";

/// Write `doc` as `name`, readable only with `key` (and on this Windows account).
pub fn put_box(dir: &Path, name: &str, key: &[u8; 32], doc: &Value) -> Result<(), String> {
    let mut nonce = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut nonce);
    let text = Zeroizing::new(doc.to_string());
    let ct = XChaCha20Poly1305::new(key.into()).encrypt(XNonce::from_slice(&nonce), text.as_bytes()).map_err(|_| "encryption failed".to_string())?;
    let bytes = seal(&[&nonce[..], &ct].concat())?;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(name)).map_err(|e| e.to_string())
}

/// What [`put_box`] wrote: None when there is none; Err when there is one this wallet can't read.
pub fn get_box(dir: &Path, name: &str, key: &[u8; 32]) -> Result<Option<Value>, String> {
    let Ok(raw) = std::fs::read(dir.join(name)) else { return Ok(None) };
    let bad = || format!("{name} can't be read with this wallet");
    let raw = unseal(&raw).map_err(|_| bad())?;
    if raw.len() < 24 {
        return Err(bad());
    }
    let pt = Zeroizing::new(XChaCha20Poly1305::new(key.into()).decrypt(XNonce::from_slice(&raw[..24]), &raw[24..]).map_err(|_| bad())?);
    serde_json::from_slice(&pt).map(Some).map_err(|_| bad())
}

// ---- sealed to this Windows account ----

/// Write `data` at `path`, readable on this Windows account only, and on the disk itself before this returns.
pub fn put_sealed(path: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    f.write_all(&seal(data)?).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn get_sealed(path: &Path) -> Result<Vec<u8>, String> {
    unseal(&std::fs::read(path).map_err(|e| e.to_string())?)
}

const MARK: &[u8] = b"ABV1D";

#[cfg(all(windows, not(feature = "phone")))]
fn seal(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = MARK.to_vec();
    out.extend(dpapi::protect(data)?);
    Ok(out)
}

#[cfg(all(windows, not(feature = "phone")))]
fn unseal(data: &[u8]) -> Result<Vec<u8>, String> {
    match data.strip_prefix(MARK) {
        Some(d) => dpapi::unprotect(d).map_err(|_| "this wallet file was made on another Windows account: import your 12 words instead".to_string()),
        None => Ok(data.to_vec()),
    }
}

#[cfg(not(all(windows, not(feature = "phone"))))]
fn seal(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(all(windows, not(feature = "phone"))))]
fn unseal(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.starts_with(MARK) {
        return Err("this wallet file was made on Windows: import your 12 words instead".into());
    }
    Ok(data.to_vec())
}

#[cfg(all(windows, not(feature = "phone")))]
mod dpapi {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN};

    fn take(b: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let v = unsafe { std::slice::from_raw_parts(b.pbData, b.cbData as usize) }.to_vec();
        unsafe { LocalFree(b.pbData as _) };
        v
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = unsafe { CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
        if ok == 0 {
            return Err("Windows could not protect the wallet file".into());
        }
        Ok(take(out))
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = unsafe { CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
        if ok == 0 {
            return Err("Windows could not open the wallet file".into());
        }
        Ok(take(out))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_vault_opens_with_its_password_only() {
        let d = std::env::temp_dir().join(format!("abv-test-{}", std::process::id()));
        super::save(&d, "correct horse", "abandon words").unwrap();
        assert_eq!(&*super::open(&d, "correct horse").unwrap(), "abandon words");
        assert_eq!(super::open(&d, "wrong horse!").unwrap_err(), "wrong password");
        let raw = std::fs::read(super::path(&d)).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("abandon"));
        // A box opens with its own key only.
        let doc = serde_json::json!({"more": [{"key": "c0ffee"}]});
        super::put_box(&d, super::MORE, &[1; 32], &doc).unwrap();
        assert_eq!(super::get_box(&d, super::MORE, &[1; 32]).unwrap(), Some(doc));
        assert!(super::get_box(&d, super::MORE, &[2; 32]).is_err());
        assert!(!String::from_utf8_lossy(&std::fs::read(d.join(super::MORE)).unwrap()).contains("c0ffee"));
        assert_eq!(super::get_box(&d, super::BALANCES, &[1; 32]).unwrap(), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
