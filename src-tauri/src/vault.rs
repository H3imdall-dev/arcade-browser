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
/// The most a wallet file may ask Argon2id for when it is opened (1 GiB, 10 passes): checked before any memory is
/// taken, so a doctored file can't make the browser reserve gigabytes. Every vault this browser made uses M_KIB and T.
const M_MOST: u64 = 1024 * 1024;
const T_MOST: u64 = 10;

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
    private_dir(dir)?;
    write_private(&path(dir), &bytes)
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
    let (m, t) = (doc["m"].as_u64().unwrap_or(M_KIB as u64), doc["t"].as_u64().unwrap_or(T as u64));
    if !(8..=M_MOST).contains(&m) || !(1..=T_MOST).contains(&t) {
        return Err("the wallet file is damaged".into());
    }
    let key = derive(password, &salt, m as u32, t as u32)?;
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
    write_private(&dir.join(name), &bytes)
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
    write_private(path, &seal(data)?)
}

// ---- files in the browser's folder: the user's alone ----

/// Write `bytes` at `path` through `<path>.tmp`, on the disk before this returns. On Linux and macOS the file is made
/// 0600 (only this user), whatever the umask left. A `.tmp` already there (left by a crash, or a link someone put
/// there) is taken away first: removing a link removes the link, never the file it points to. The new one is made
/// with create_new, so it is never an existing file or a link, and its contents can't land anywhere else.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    match std::fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp).map_err(|e| e.to_string())?;
    f.write_all(bytes).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Make `dir` (and any folder above it that is missing), 0700 on Linux and macOS for the folders it makes.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir).map_err(|e| e.to_string())
}

/// Linux and macOS: the browser's own folder must be a real folder of this user's. A link, or another user's folder,
/// is refused and left as it is; otherwise it is made 0700 and checked. (Before, a failed chmod went unnoticed.)
#[cfg(all(unix, not(target_os = "android")))]
pub fn check_home(dir: &Path) -> Result<(), String> {
    check_home_as(dir, unsafe { libc::geteuid() })
}

#[cfg(all(unix, not(target_os = "android")))]
fn check_home_as(dir: &Path, uid: u32) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let shown = dir.display();
    let m = std::fs::symlink_metadata(dir).map_err(|e| format!("{shown}: {e}"))?;
    if m.file_type().is_symlink() {
        return Err(format!("{shown} is a link to somewhere else, not a folder of its own. The browser keeps your wallet there, so it won't use it: move the link away and start the browser again."));
    }
    if !m.is_dir() {
        return Err(format!("{shown} is not a folder."));
    }
    if m.uid() != uid {
        return Err(format!("{shown} belongs to another user on this computer. The browser keeps your wallet there, so it won't use it."));
    }
    if m.mode() & 0o777 != 0o700 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| format!("{shown}: {e}"))?;
        if std::fs::metadata(dir).map_err(|e| format!("{shown}: {e}"))?.mode() & 0o777 != 0o700 {
            return Err(format!("{shown} can't be made private to you (0700)."));
        }
    }
    Ok(())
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

    fn fresh(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("abv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        super::private_dir(&d).unwrap();
        d
    }

    #[test]
    fn a_vault_made_by_0_1_63_still_opens() {
        // Written as 0.1.63 wrote it (64 MiB, 3 passes), through the same cipher: opens with its password only.
        let d = fresh("old");
        let mut salt = [0u8; 16];
        let nonce = [7u8; 24];
        salt[0] = 1;
        let key = super::derive("old password", &salt, 64 * 1024, 3).unwrap();
        use chacha20poly1305::aead::{Aead, KeyInit};
        let ct = chacha20poly1305::XChaCha20Poly1305::new((&*key).into()).encrypt(chacha20poly1305::XNonce::from_slice(&nonce), b"old words".as_slice()).unwrap();
        use base64::Engine as _;
        let b = |x: &[u8]| base64::engine::general_purpose::STANDARD.encode(x);
        let doc = serde_json::json!({"v": 1, "kdf": "argon2id", "m": 65536, "t": 3, "salt": b(&salt), "nonce": b(&nonce), "ct": b(&ct)});
        std::fs::write(super::path(&d), super::seal(doc.to_string().as_bytes()).unwrap()).unwrap();
        assert_eq!(&*super::open(&d, "old password").unwrap(), "old words");
        assert_eq!(super::open(&d, "not the password").unwrap_err(), "wrong password");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_wallet_file_asking_too_much_of_argon2_is_refused_at_once() {
        let d = fresh("kdf");
        for (m, t) in [(4u64 * 1024 * 1024, 3u64), (65536, 0), (65536, 1000), (4, 3)] {
            let doc = serde_json::json!({"v": 1, "kdf": "argon2id", "m": m, "t": t, "salt": "AAAAAAAAAAAAAAAAAAAAAA==", "nonce": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "ct": "AAAA"});
            std::fs::write(super::path(&d), super::seal(doc.to_string().as_bytes()).unwrap()).unwrap();
            let at = std::time::Instant::now();
            assert_eq!(super::open(&d, "any password").unwrap_err(), "the wallet file is damaged", "m {m} t {t}");
            assert!(at.elapsed() < std::time::Duration::from_millis(200));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_leftover_tmp_is_replaced_and_never_written_through() {
        let d = fresh("tmp");
        let f = d.join("x.box");
        std::fs::write(d.join("x.box.tmp"), b"stale").unwrap();
        super::write_private(&f, b"new").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        assert!(!d.join("x.box.tmp").exists());
        #[cfg(unix)]
        {
            // A .tmp that is a link: the link goes, the file it points to is untouched.
            let target = d.join("someone-elses-file");
            std::fs::write(&target, b"keep me").unwrap();
            std::os::unix::fs::symlink(&target, d.join("wallet.vault.tmp")).unwrap();
            super::save(&d, "correct horse", "words").unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), b"keep me");
            assert!(std::fs::symlink_metadata(d.join("wallet.vault.tmp")).is_err());
            assert_eq!(&*super::open(&d, "correct horse").unwrap(), "words");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn the_wallet_and_its_boxes_are_this_users_alone() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("abv-mode-{}", std::process::id())).join("inner");
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
        super::save(&d, "correct horse", "words").unwrap();
        super::put_box(&d, super::MORE, &[1; 32], &serde_json::json!({})).unwrap();
        super::put_sealed(&d.join("j.job"), b"pieces").unwrap();
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&d), 0o700);
        assert_eq!(mode(&super::path(&d)), 0o600);
        assert_eq!(mode(&d.join(super::MORE)), 0o600);
        assert_eq!(mode(&d.join("j.job")), 0o600);
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn the_browsers_folder_must_be_a_real_folder_of_this_users() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("abv-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let home = base.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755)).unwrap();
        let me = unsafe { libc::geteuid() };
        super::check_home_as(&home, me).unwrap();
        assert_eq!(std::fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o700);
        // Another user's folder: refused, and left as it is.
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(super::check_home_as(&home, me + 1).unwrap_err().contains("another user"));
        assert_eq!(std::fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o755);
        // A link: refused, and neither it nor what it points to is changed.
        let link = base.join("link");
        std::os::unix::fs::symlink(&home, &link).unwrap();
        assert!(super::check_home_as(&link, me).unwrap_err().contains("link"));
        assert_eq!(std::fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o755);
        let _ = std::fs::remove_dir_all(&base);
    }
}
