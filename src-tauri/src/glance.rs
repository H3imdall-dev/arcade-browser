//! What the wallet showed the last time it was open: the @name, the profile card and its picture, each chain's address
//! and balance, and how many messages were unread. Kept on this device (sealed to the Windows account; on the phone in
//! the app's own storage) so the wallet panel and button show it at once while the wallet is locked, and check it again
//! on the mesh by address, which needs no key. All of it is public chain data: no key or word is in it.
use serde_json::{json, Value};
use std::path::Path;

const FILE: &str = "glance.bin";
/// The most kept (the picture is the most of it).
pub const MOST: usize = 600_000;

pub fn get(dir: &Path) -> Value {
    crate::vault::get_sealed(&dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

pub fn put(dir: &Path, v: &Value) -> Result<(), String> {
    let b = serde_json::to_vec(v).map_err(|e| e.to_string())?;
    if b.len() > MOST {
        return Err("too much to keep".into());
    }
    crate::vault::put_sealed(&dir.join(FILE), &b)
}

/// Another wallet, or none: what was kept of the last one goes.
pub fn forget(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FILE));
}

/// Whether `chain`/`address` is one of the kept rows.
pub fn has_row(v: &Value, chain: &str, address: &str) -> bool {
    v["rows"].as_array().into_iter().flatten().any(|r| r["chain"] == chain && r["address"] == address)
}

/// A balance read again, put in what is kept.
pub fn set_balance(dir: &Path, id: &str, b: &Value) {
    let mut v = get(dir);
    if v.is_object() {
        v["bal"][id] = b.clone();
        let _ = put(dir, &v);
    }
}

/// The profile card read again (and its picture, when it changed), put in what is kept.
pub fn set_card(dir: &Path, card: &Value, pic: Option<String>) {
    let mut v = get(dir);
    if v.is_object() {
        v["card"] = card.clone();
        if let Some(p) = pic {
            v["pic"] = json!(p);
        }
        v["card_at"] = json!(crate::wallet::now());
        let _ = put(dir, &v);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn kept_rows_are_the_only_ones_read() {
        let d = std::env::temp_dir().join(format!("abv-glance-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        super::put(&d, &serde_json::json!({"rows": [{"id": "doge", "chain": "doge", "address": "DAbc"}], "bal": {}})).unwrap();
        let v = super::get(&d);
        assert!(super::has_row(&v, "doge", "DAbc") && !super::has_row(&v, "doge", "DOther") && !super::has_row(&v, "pep", "DAbc"));
        super::set_balance(&d, "doge", &serde_json::json!({"amount": "5"}));
        assert_eq!(super::get(&d)["bal"]["doge"]["amount"], "5");
        assert!(super::put(&d, &serde_json::json!({"x": "a".repeat(super::MOST)})).is_err());
        super::forget(&d);
        assert!(super::get(&d).is_null());
        let _ = std::fs::remove_dir_all(&d);
    }
}
