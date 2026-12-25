//! Sending DRC-20 (and PRC-20 and the like) in one step, as Arcade V1 does (arcaded tokensend.rs): a transfer note
//! `{"p":..,"op":"transfer","tick":..,"amt":..}` is inscribed to this wallet's own address (commit and reveal, the usual
//! inscribe job); once that is in a block and the tokens index the mesh answers from lists the note as transferable, the
//! note's coin is sent to the recipient (give.rs, with its checks), and the tokens go with it. The user says yes once,
//! to both steps. The forward needs the wallet's key: while the wallet is locked a job waits, and goes on when it is
//! unlocked. Jobs are kept in `t20sends.json` (no key in it) and stepped every 15 s.
use crate::{give, inscribe, wallet, AppState};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FILE: &str = "t20sends.json";
/// A note's forward waits this long at most for the index to list it, then the job says so (and keeps trying).
const SLOW: u64 = 3 * 3600;

/// The token format of a chain, where its transfer note is a Doginals inscription this browser writes. (LTC-20 and
/// BTC-20 need Taproot notes: not here.)
pub fn proto(chain: &str) -> Option<&'static str> {
    Some(match chain {
        "doge" | "dogetest" => "drc-20",
        "pep" | "peptest" => "prc-20",
        "dgb" | "dgbtest" => "dgb-20",
        "wjk" => "wjk-20",
        "shic" => "shc-20",
        _ => return None,
    })
}

/// "12.5" with `dec` decimals as base units; None when it isn't a plain positive amount within them.
pub fn base_units(amount: &str, dec: u32) -> Option<u128> {
    let a = amount.trim();
    if a.is_empty() || a.starts_with('.') || a.ends_with('.') || !a.bytes().all(|b| b.is_ascii_digit() || b == b'.') || a.matches('.').count() > 1 {
        return None;
    }
    let (w, f) = a.split_once('.').unwrap_or((a, ""));
    if f.len() > dec as usize {
        return None;
    }
    let units = w.parse::<u128>().ok()?.checked_mul(10u128.checked_pow(dec)?)?.checked_add(if f.is_empty() { 0 } else { format!("{f:0<width$}", width = dec as usize).parse::<u128>().ok()? })?;
    (units > 0).then_some(units)
}

/// The amount as the note writes it: no leading zeros, no trailing ones.
fn plain(amount: &str) -> String {
    let a = amount.trim();
    let (w, f) = a.split_once('.').unwrap_or((a, ""));
    let w = w.trim_start_matches('0');
    let f = f.trim_end_matches('0');
    format!("{}{}{f}", if w.is_empty() { "0" } else { w }, if f.is_empty() { "" } else { "." })
}

fn load(dir: &Path) -> Vec<Value> {
    std::fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn save(dir: &Path, all: &[Value]) {
    let _ = std::fs::write(dir.join(FILE), serde_json::to_vec(all).unwrap_or_default());
}
static LOCK: Mutex<()> = Mutex::new(());
fn change(dir: &Path, id: &str, f: impl FnOnce(&mut Value)) {
    let _g = LOCK.lock().unwrap();
    let mut all = load(dir);
    if let Some(j) = all.iter_mut().find(|j| j["id"] == id) {
        f(j);
        save(dir, &all);
    }
}

/// What the wallet's address holds of `tick`, in base units: (overall, transferable). From the address's own answer when
/// the arcade gives its tokens there; else from the token's list of holders (as the wallet screen reads it, holdings.js).
fn held(st: &AppState, chain: &str, from: &str, tick: &str) -> Result<(u128, u128), String> {
    let n = |t: &Value, k: &str| t[k].as_str().and_then(|x| x.parse::<u128>().ok()).or_else(|| t[k].as_u64().map(u128::from)).unwrap_or(0);
    if let Ok(v) = st.mesh.x(chain, "explorer.address", json!({"address": from, "split": true, "ins_limit": 1, "history_limit": 1})) {
        if let Some(t) = v["tokens"].as_array().into_iter().flatten().find(|t| t["tick"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(tick)) && t.get("overall").is_some_and(|o| !o.is_null())) {
            return Ok((n(t, "overall"), n(t, "transferable")));
        }
    }
    let mut off = 0u64;
    for _ in 0..10 {
        let v = st.mesh.x(chain, "explorer.token", json!({"tick": tick.to_lowercase(), "offset": off, "n": 100})).map_err(|e| format!("this wallet's {tick} can't be read right now: {e}"))?;
        let top = v["top"].as_array().cloned().unwrap_or_default();
        if let Some(me) = top.iter().find(|h| h["address"] == from) {
            return Ok((n(me, "overall"), n(me, "transferable")));
        }
        off += top.len() as u64;
        if top.is_empty() || off >= v["total"].as_u64().unwrap_or(0) {
            break;
        }
    }
    Ok((0, 0))
}

/// What was reviewed and waits for its yes.
struct Ready {
    plan: inscribe::Plan,
    job: Value,
    at: Instant,
}
static READY: Mutex<Option<Ready>> = Mutex::new(None);

/// Checks a send of `amount` `tick` on `chain` to `to` and prices both steps; nothing is signed for sending yet.
pub fn review(st: &AppState, chain: &str, from: &str, tick: &str, amount: &str, to: &str) -> Result<Value, String> {
    let c = wallet::chain(chain).ok_or("not a chain this wallet has")?;
    let p = proto(chain).ok_or_else(|| format!("tokens on {} can't be sent in one step here", c.name))?;
    let own = st.wallet.address(chain)?;
    if from != own {
        return Err(format!("one-step token sends go from this wallet's main {} address ({own}) only", c.name));
    }
    let from = own;
    let params = c.p.ok_or("not a chain the browser sends on")?;
    let to = to.trim();
    if arcade_ledger::address::script_for_address(params, to).is_none() {
        return Err(format!("that is not a {} address", c.name));
    }
    if to == from {
        return Err("that is this wallet's own address".into());
    }
    let t = st.mesh.x(chain, "explorer.token", json!({"tick": tick.to_lowercase()})).map_err(|e| format!("{tick} can't be read right now: {e}"))?;
    let t = if t["token"].is_object() { t["token"].clone() } else { t };
    let real = t["tick"].as_str().ok_or_else(|| format!("{tick} isn't deployed on {}", c.name))?.to_string();
    let dec = t["dec"].as_u64().or_else(|| t["dec"].as_str().and_then(|d| d.parse().ok())).unwrap_or(18) as u32;
    let base = base_units(amount, dec).ok_or_else(|| format!("type an amount above 0, with at most {dec} decimals"))?;
    let (overall, transferable) = held(st, chain, &from, &real)?;
    // Notes of sends still under way here count as taken too (their reveal may not be read yet).
    let waiting: u128 = load(&st.dir).iter().filter(|j| j["chain"] == chain && j["tick"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&real)) && j["step"] == "note").filter_map(|j| j["base"].as_str().and_then(|b| b.parse::<u128>().ok())).sum();
    let free = overall.saturating_sub(transferable).saturating_sub(waiting);
    if base > free {
        return Err(format!("this wallet has {} {real} free to send", give_units(free, dec)));
    }
    let amt = plain(amount);
    let note = json!({"p": p, "op": "transfer", "tick": real, "amt": amt}).to_string();
    let items = vec![inscribe::Want { name: format!("{p} transfer {real}"), ctype: "text/plain;charset=utf-8".into(), body: note.clone().into_bytes(), kind: "token".into(), ..Default::default() }];
    let mut plan = inscribe::plan(&st.wallet, &st.mesh, c, None, &items)?;
    plan.job.label = format!("Send {amt} {real}: the transfer note");
    // The forward: the note's coin and one coin for the fee in, the coin out and change: about 370 bytes.
    let wc = inscribe::writable(c).ok_or("inscriptions aren't written on this chain from here")?;
    let (per_kb, _) = inscribe::fees(&st.mesh, wc)?;
    let forward = per_kb.saturating_mul(370).div_ceil(1000).max(per_kb / 2);
    let j = &plan.job;
    let shown = json!({
        "chain": chain, "unit": c.unit, "tick": real, "amount": amt, "to": to, "from": from, "note": note,
        "note_fee": wallet::fmt_amount(j.fee), "postage": wallet::fmt_amount(j.postage), "forward_fee": wallet::fmt_amount(forward),
        "total": wallet::fmt_amount(plan.total + forward), "free": give_units(free, dec),
    });
    let job = json!({"chain": chain, "tick": real, "amount": amt, "base": base.to_string(), "to": to, "from": from});
    *READY.lock().unwrap() = Some(Ready { plan, job, at: Instant::now() });
    Ok(shown)
}

fn give_units(u: u128, dec: u32) -> String {
    let d = 10u128.pow(dec);
    let (w, f) = (u / d, u % d);
    if f == 0 {
        return w.to_string();
    }
    format!("{w}.{}", format!("{:0width$}", f, width = dec as usize).trim_end_matches('0'))
}

/// The yes to what was reviewed: the note's inscribe job starts now; the forward follows by itself.
pub fn go(st: &Arc<AppState>) -> Result<Value, String> {
    let r = READY.lock().unwrap().take().filter(|r| r.at.elapsed() < Duration::from_secs(600)).ok_or("that took too long: review it again")?;
    let ins = st.jobs.start(&st.wallet, r.plan, false)?;
    let mut j = r.job;
    let note = ins.items.first().map(|i| i.id.clone()).filter(|i| !i.is_empty()).ok_or("the note's job has no inscription id")?;
    j["id"] = json!(ins.id);
    j["note"] = json!(note);
    j["step"] = json!("note");
    j["at"] = json!(wallet::now());
    j["last"] = json!("");
    {
        let _g = LOCK.lock().unwrap();
        let mut all = load(&st.dir);
        all.insert(0, j.clone());
        all.truncate(200);
        save(&st.dir, &all);
    }
    start(st.clone());
    Ok(j)
}

/// The sends, newest first (the last day's finished ones and every one under way).
pub fn list(dir: &Path) -> Value {
    let now = wallet::now();
    json!(load(dir).into_iter().filter(|j| j["step"] != "done" || now.saturating_sub(j["at"].as_u64().unwrap_or(0)) < 86_400).collect::<Vec<_>>())
}

/// One step of a send under way.
fn step(st: &AppState, j: &Value) -> Result<(), String> {
    let id = j["id"].as_str().unwrap_or("").to_string();
    let chain = j["chain"].as_str().unwrap_or("");
    match j["step"].as_str().unwrap_or("") {
        "note" => {
            let Some(ins) = st.jobs.list().into_iter().find(|x| x.id == id) else {
                change(&st.dir, &id, |j| { j["step"] = json!("failed"); j["last"] = json!("the transfer note's inscribe job is gone"); });
                return Ok(());
            };
            if ins.stopped || ins.state == "failed" {
                change(&st.dir, &id, |j| { j["step"] = json!("failed"); j["last"] = json!(format!("the transfer note wasn't inscribed{}", if ins.why.is_empty() { String::new() } else { format!(": {}", ins.why) })); });
                return Ok(());
            }
            if ins.state == "sending" {
                return Ok(());
            }
            // In a block. The index the mesh answers from must list it as transferable before the note may move.
            let (_, transferable) = held(st, chain, j["from"].as_str().unwrap_or(""), j["tick"].as_str().unwrap_or(""))?;
            let base: u128 = j["base"].as_str().and_then(|b| b.parse().ok()).unwrap_or(0);
            if transferable < base {
                let slow = wallet::now().saturating_sub(j["at"].as_u64().unwrap_or(0)) > SLOW;
                change(&st.dir, &id, |j| j["last"] = json!(if slow { "the arcades don't list the transfer note as valid yet: it may not count (was the balance spent meanwhile?)" } else { "waiting for the tokens index to read the note" }));
                return Ok(());
            }
            if st.wallet.locked() {
                change(&st.dir, &id, |j| j["last"] = json!("unlock your wallet to finish sending"));
                return Ok(());
            }
            let q = json!({"chain": chain, "to": j["to"], "what": "inscription", "id": j["note"]});
            let (ready, shown) = give::build(&st.wallet, &st.mesh, &q)?;
            let txid = shown["txid"].as_str().unwrap_or("").to_string();
            let r = give::send(&st.wallet, &st.mesh, Some(ready), &txid)?;
            change(&st.dir, &id, |j| { j["step"] = json!("sent"); j["send_tx"] = r["txid"].clone(); j["last"] = json!(""); });
        }
        "sent" => {
            let t = st.mesh.x(chain, "explorer.tx", json!({"txid": j["send_tx"]}))?;
            if t["confirmations"].as_u64().unwrap_or(0) > 0 {
                change(&st.dir, &id, |j| { j["step"] = json!("done"); j["at"] = json!(wallet::now()); });
            }
        }
        _ => {}
    }
    Ok(())
}

/// Steps every send under way, every 15 s, while there are any (started by a send, and again when the wallet is unlocked).
pub fn start(st: Arc<AppState>) {
    static ON: Mutex<bool> = Mutex::new(false);
    {
        let mut on = ON.lock().unwrap();
        if *on {
            return;
        }
        *on = true;
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(15));
        let open: Vec<Value> = load(&st.dir).into_iter().filter(|j| matches!(j["step"].as_str(), Some("note" | "sent"))).collect();
        if open.is_empty() {
            *ON.lock().unwrap() = false;
            return;
        }
        for j in open {
            if let Err(e) = step(&st, &j) {
                change(&st.dir, j["id"].as_str().unwrap_or(""), |x| x["last"] = json!(e));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn amounts_read_as_the_note_writes_them() {
        use super::{base_units, plain};
        assert_eq!(base_units("12.5", 8), Some(1_250_000_000));
        assert_eq!(base_units("1000", 0), Some(1000));
        assert_eq!(base_units("0.1", 0), None, "more decimals than the token has");
        assert_eq!(base_units("0", 8), None);
        assert_eq!(base_units("-1", 8), None);
        assert_eq!(base_units("1e3", 8), None);
        assert_eq!(base_units("1.", 8), None);
        assert_eq!(base_units("", 8), None);
        assert_eq!(plain("0012.500"), "12.5");
        assert_eq!(plain("1000"), "1000");
        assert_eq!(plain("0.10"), "0.1");
    }
}
