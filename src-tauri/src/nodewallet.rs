//! "Use my node's wallet" is gone (0.1.62, security review AB-15). It read the node's 12 words over its /rpc and held
//! them in this browser: the browser is now signed in with ARCADE ID instead (arcadeid.rs), where the words never leave
//! the Arcade app and each signature is approved there.
//!
//! What's left: the switch can no longer be turned on, and a browser that had it on starts with its own folder again.
//! The node profile folder (`node-profile`) it used is left as it was, not deleted (it may hold saved logins and
//! messages of the user's), and is never opened.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The old switch, in the browser's own folder.
const FILE: &str = "nodewallet.json";
/// The profile the switch used.
pub const PROFILE: &str = "node-profile";

#[derive(Clone, Debug, PartialEq)]
pub struct Conf {
    pub http: String,
    pub mesh: String,
}

/// The browser's own folder, from the folder in use.
pub fn main_of(dir: &Path) -> PathBuf {
    if dir.file_name().is_some_and(|n| n == PROFILE) { dir.parent().map(Path::to_path_buf).unwrap_or_else(|| dir.to_path_buf()) } else { dir.to_path_buf() }
}

/// Whether the folder in use is the node profile: never, since 0.1.62 (profile_dir).
pub fn active(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n == PROFILE)
}

/// The switch: always off.
pub fn conf(_main: &Path) -> Option<Conf> {
    None
}

/// Only an address on this computer.
pub fn loopback(at: &str) -> bool {
    let Some((h, p)) = at.rsplit_once(':') else { return false };
    p.parse::<u16>().is_ok_and(|p| p > 0) && matches!(h, "127.0.0.1" | "localhost" | "[::1]")
}

/// Turning it on is refused; off clears the old switch.
pub fn set(main: &Path, on: bool) -> Result<(), String> {
    if on {
        return Err("the browser no longer reads the node's 12 words: use Login with ARCADE ID instead".into());
    }
    match std::fs::remove_file(main.join(FILE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// What the settings show: whether the old switch was on (so the user is told it went).
pub fn saved(main: &Path) -> Value {
    let v: Value = std::fs::read(main.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    json!({"on": false, "was_on": v["on"] == true, "removed": true})
}

/// The folder the engine runs in: the browser's own, always (a node profile left from before stays where it is).
pub fn profile_dir(main: PathBuf) -> PathBuf {
    main
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_computer() {
        assert!(loopback("127.0.0.1:8420") && loopback("localhost:1") && loopback("[::1]:8420"));
        assert!(!loopback("192.168.1.5:8420") && !loopback("127.0.0.1") && !loopback("example.com:80"));
    }

    #[test]
    fn the_node_wallet_never_comes_back() {
        let d = std::env::temp_dir().join(format!("nwp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(PROFILE)).unwrap();
        std::fs::write(d.join(FILE), br#"{"on": true, "http": "127.0.0.1:8420"}"#).unwrap();
        // A browser that had it on: its own folder, the switch off, the old profile still there.
        assert!(conf(&d).is_none());
        assert_eq!(profile_dir(d.clone()), d);
        assert!(d.join(PROFILE).is_dir());
        assert_eq!(saved(&d)["was_on"], true);
        assert!(set(&d, true).is_err());
        set(&d, false).unwrap();
        assert_eq!(saved(&d)["was_on"], false);
        let _ = std::fs::remove_dir_all(&d);
    }
}
