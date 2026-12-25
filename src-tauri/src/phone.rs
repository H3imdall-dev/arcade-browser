//! The phone app's way into the engine: the frame's commands by name, the Web3 pages and the wallet's answers to the tabs'
//! pages (Android's WebViews, android/app), and how it stands for the notification.

use crate::*;
use serde::de::DeserializeOwned;
use tauri::http::{Request, Response};
use tauri::Host;

pub fn start(host: Box<dyn Host>, dir: PathBuf, downloads: PathBuf) -> AppHandle {
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::create_dir_all(&downloads);
    let app = AppHandle::new(host, downloads);
    app.manage(engine(dir));
    work(&app);
    app
}

fn arg<T: DeserializeOwned>(a: &Value, k: &str) -> Result<T, String> {
    serde_json::from_value(a[k].clone()).map_err(|e| format!("{k}: {e}"))
}

fn val<T: serde::Serialize>(r: Result<T, String>) -> Result<Value, String> {
    serde_json::to_value(r?).map_err(|e| e.to_string())
}

/// One of the frame's commands (it may take a while: called on a thread of its own).
pub fn call(app: &AppHandle, cmd: &str, a: &Value) -> Result<Value, String> {
    let (h, w) = (app.clone(), app.chrome());
    // (Threads are used again: the page served on this one before is nothing to do with this.)
    mesh::set_lane(mesh::Lane::default());
    web3::set_private(false);
    /// `name(arguments)` by the arguments' names; `;` before those called without the app.
    macro_rules! run {
        ($f:ident $(, $k:ident)*) => { val($f(h, w $(, arg(a, stringify!($k))?)*)) };
    }
    macro_rules! wait {
        ($f:ident $(, $k:ident)*) => { val(tauri::async_runtime::block_on($f(h, w $(, arg(a, stringify!($k))?)*))) };
    }
    match cmd {
        "theme_state" => run!(theme_state),
        "theme_set" => wait!(theme_set, chain, txid, id, forget),
        "fav_icon" => val(tauri::async_runtime::block_on(fav_icon(w, arg(a, "url")?, arg(a, "icon")?))),
        "store_get" => run!(store_get, name),
        "store_put" => run!(store_put, name, value),
        "mesh_status" => run!(mesh_status),
        "mesh_set_local" => run!(mesh_set_local, on),
        "mesh_set_peers" => run!(mesh_set_peers, peers),
        "mesh_set_dev" => run!(mesh_set_dev, at),
        "relay_state" => run!(relay_state),
        "relay_set" => run!(relay_set, on, unlimited, router),
        // (The shell, when the network changes: mobile data or not.)
        "relay_net" => {
            crate::relay_net(app, a["metered"] == true);
            Ok(Value::Null)
        }
        "node_wallet_get" => run!(node_wallet_get),
        "node_wallet_set" => run!(node_wallet_set, on, http, mesh, cookie),
        "update_state" => run!(update_state),
        "update_check" => wait!(update_check),
        "update_now" => wait!(update_now),
        "mesh_x" => wait!(mesh_x, chain, cmd, req),
        "wallet_state" => run!(wallet_state),
        "wallet_new_words" => val(wallet_new_words(w)),
        "wallet_import" => wait!(wallet_import, words, password, standard),
        "wallet_unlock" => wait!(wallet_unlock, password),
        "wallet_lock" => run!(wallet_lock),
        "wallet_lock_after" => val(wallet_lock_after(w, arg(a, "mins")?)),
        "wallet_forget" => run!(wallet_forget),
        "wallet_addresses" => run!(wallet_addresses),
        "wallet_balances" => run!(wallet_balances),
        "wallet_balance" => wait!(wallet_balance, chain, address, quick),
        "wallet_send" => wait!(wallet_send, chain, to, amount, from, every),
        "wallet_kinds" => wait!(wallet_kinds, chain),
        "wallet_set_kind" => run!(wallet_set_kind, chain, kind),
        "hold_texts" => wait!(hold_texts, chain, ids),
        "hold_dunes" => wait!(hold_dunes, chain, address),
        "wallet_give" => wait!(wallet_give, ask),
        "wallet_give_send" => wait!(wallet_give_send, txid),
        "wallet_resolve" => wait!(wallet_resolve, chain, to),
        "wallet_add" => wait!(wallet_add, chain, secret, kind, name, pick),
        "wallet_drop" => run!(wallet_drop, chain, address),
        "wallet_set_tag" => wait!(wallet_set_tag, tag),
        "wallet_tag_check" => wait!(wallet_tag_check, tag, chain),
        "wallet_claim_tag" => wait!(wallet_claim_tag, tag, chain),
        "wallet_first_arcade" => wait!(wallet_first_arcade),
        "profile_state" => wait!(profile_state, kept),
        "profile_publish" => wait!(profile_publish, name, about, link, keep, picture),
        "profile_addresses" => wait!(profile_addresses),
        "profile_picture" => wait!(profile_picture, id),
        "profile_hide" => run!(profile_hide, coin, address, hide),
        "people_state" => wait!(people_state, kept),
        "people_suggested" => wait!(people_suggested, kept),
        "people_search" => wait!(people_search, q),
        "people_follow" => wait!(people_follow, target, on),
        "msg" => wait!(msg, what, args),
        "approve" => run!(approve, id, ok),
        "grants_list" => run!(grants_list),
        "grants_revoke" => run!(grants_revoke, origin),
        "autopay_list" => run!(autopay_list),
        "autopay_off" => run!(autopay_off, origin, chain),
        "pw_list" => run!(pw_list),
        "pw_forget" => run!(pw_forget, origin, user),
        "pw_never" => run!(pw_never, origin, on),
        "pw_state" => run!(pw_state),
        "glance_get" => run!(glance_get),
        "t20_review" => wait!(t20_review, chain, from, tick, amount, to),
        "t20_go" => wait!(t20_go),
        "t20_list" => run!(t20_list),
        // The phone's "Open as on-chain page (test)": the app has copied the folder picked into its own (Main.kt
        // TestPages), and gives the page's file there.
        "test_page_open" => val(crate::testpage::open(std::path::Path::new(&arg::<String>(a, "path")?)).map(|p| format!("{}{p}", crate::web3::ORIGIN))),
        "wallet_pending" => run!(wallet_pending),
        "wallet_pending_words" => run!(wallet_pending_words),
        "wallet_pending_save" => wait!(wallet_pending_save, words, password),
        "glance_keep" => run!(glance_keep, v),
        "glance_balance" => wait!(glance_balance, id, chain, address),
        "glance_profile" => wait!(glance_profile),
        "saves_list" => run!(saves_list),
        "cache_state" => run!(cache_state),
        "cache_set" => run!(cache_set, mb),
        "cache_clear" => run!(cache_clear),
        "saves_forget" => run!(saves_forget, site, key),
        "save_as" => save_page(app, &arg::<String>(a, "tab")?, &arg::<String>(a, "title")?),
        _ => Err(format!("{cmd} isn't on the phone")),
    }
}

/// Save page: its HTML, as it stands, into the downloads (the app then hands the file to the phone's own).
fn save_page(app: &AppHandle, tab: &str, title: &str) -> Result<Value, String> {
    let name: String = title.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).take(80).collect();
    let name = if name.trim().is_empty() { "page" } else { name.trim() };
    let nonce = format!("{:x}{:x}", rand::random::<u64>(), rand::random::<u64>());
    st(app).saves.put(tab, &nonce, app.path().download_dir()?.join(format!("{name}.html")));
    let js = format!(
        "fetch('http://arcadewallet.localhost/_save',{{method:'POST',headers:{{'Content-Type':'text/plain'}},body:JSON.stringify({{nonce:{n},html:'<!DOCTYPE html>\\n'+document.documentElement.outerHTML}})}})",
        n = serde_json::to_string(&nonce).unwrap_or_default()
    );
    app.get_webview(tab).ok_or("no such tab")?.eval(&js)?;
    Ok(Value::Null)
}

/// What happens to a tab: made ("open", "private"), its page left ("leave"), at an address ("url"), in front ("front"),
/// closed ("close").
pub fn tab(app: &AppHandle, what: &str, label: &str, url: &str) {
    let s = st(app);
    match what {
        "open" | "private" => {
            s.tabs.lock().unwrap().push(label.into());
            if what == "private" {
                s.private_tabs.lock().unwrap().insert(label.into());
            }
        }
        "leave" => leave_page(app, label),
        "url" => app.set_url(label, url.parse().ok()),
        "front" => *s.active.lock().unwrap() = s.tabs.lock().unwrap().iter().any(|t| t == label).then(|| label.into()),
        "close" => {
            s.tabs.lock().unwrap().retain(|t| t != label);
            s.private_tabs.lock().unwrap().remove(label);
            s.approvals.drop_tab(label);
            leave_page(app, label);
            app.set_url(label, None);
        }
        _ => {}
    }
}

/// An answer to a page: the browser's own pages (web3.localhost), or the wallet (arcadewallet.localhost).
pub fn serve(app: &AppHandle, label: &str, req: Request<Vec<u8>>) -> Response<Vec<u8>> {
    if req.uri().host() == Some("arcadewallet.localhost") {
        return provider::handle(app, label, req);
    }
    let s = st(app);
    if label.starts_with("tab-") {
        mesh::set_lane(mesh::Lane { low: is_picture(&req), gone: s.page_left.lock().unwrap().entry(label.to_string()).or_default().clone(), ..Default::default() });
        web3::set_private(s.private_tabs.lock().unwrap().contains(label));
        web3::set_tab(label);
    } else {
        // (The frame's own pictures; threads are used again, so the last page's lane isn't this one's.)
        mesh::set_lane(mesh::Lane { low: true, ..Default::default() });
        web3::set_private(false);
        web3::set_tab("");
    }
    web3::handle(&s, &req)
}

/// {mesh, jobs: a line each; active: jobs going out; background: whether it stays on when the app is closed}.
pub fn status(app: &AppHandle) -> Value {
    let s = st(app);
    let (mesh, jobs) = crate::status::lines(&s);
    json!({"mesh": mesh, "jobs": jobs, "active": s.jobs.summary()["active"], "background": read_store(&s.dir, "settings")["background"] != json!(false)})
}

/// A request from what Android gives: its headers as a JSON object.
pub fn request(method: &str, url: &str, headers: &str, body: Vec<u8>) -> Result<Request<Vec<u8>>, String> {
    let mut b = Request::builder().method(method).uri(url);
    let h: HashMap<String, String> = serde_json::from_str(headers).unwrap_or_default();
    for (k, v) in &h {
        if let (Ok(k), Ok(v)) = (tauri::http::HeaderName::try_from(k.as_str()), tauri::http::HeaderValue::try_from(v.as_str())) {
            b = b.header(k, v);
        }
    }
    b.body(body).map_err(|e| e.to_string())
}

/// An answer as one block: the length of its head (4 bytes), the head {status, headers: [[name, value]]}, the body.
pub fn packed(r: Response<Vec<u8>>) -> Vec<u8> {
    let headers: Vec<(String, String)> = r.headers().iter().map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
    let head = json!({"status": r.status().as_u16(), "headers": headers}).to_string();
    let mut out = (head.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(head.as_bytes());
    out.extend_from_slice(r.body());
    out
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
    use jni::sys::{jbyteArray, jstring};
    use jni::{JNIEnv, JavaVM};
    use std::sync::OnceLock;

    static APP: OnceLock<AppHandle> = OnceLock::new();

    struct Android {
        vm: JavaVM,
        host: GlobalRef,
    }

    impl Android {
        fn tell(&self, method: &str, a: &str, b: &str) {
            let Ok(mut env) = self.vm.attach_current_thread() else { return };
            let _ = env.with_local_frame::<_, (), jni::errors::Error>(8, |env| {
                let (a, b) = (env.new_string(a)?, env.new_string(b)?);
                env.call_method(&self.host, method, "(Ljava/lang/String;Ljava/lang/String;)V", &[JValue::Object(&a), JValue::Object(&b)])?;
                Ok(())
            });
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
        }
    }

    impl Host for Android {
        fn emit(&self, event: &str, payload: String) {
            self.tell("emit", event, &payload);
        }
        fn eval(&self, label: &str, js: &str) {
            self.tell("eval", label, js);
        }
    }

    fn text(env: &mut JNIEnv, s: &JString) -> String {
        env.get_string(s).map(|s| s.into()).unwrap_or_default()
    }

    fn give(env: &mut JNIEnv, s: &str) -> jstring {
        env.new_string(s).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    extern "system" fn Java_com_arcade_browser_Engine_start(mut env: JNIEnv, _: JClass, dir: JString, downloads: JString, host: JObject) {
        let (dir, downloads) = (PathBuf::from(text(&mut env, &dir)), PathBuf::from(text(&mut env, &downloads)));
        let (Ok(vm), Ok(host)) = (env.get_java_vm(), env.new_global_ref(host)) else { return };
        let log = dir.join("crash.log");
        std::panic::set_hook(Box::new(move |i| {
            let _ = std::fs::write(&log, i.to_string());
        }));
        APP.get_or_init(|| super::start(Box::new(Android { vm, host }), dir, downloads));
    }

    /// {"ok": …} or {"err": "…"}.
    #[no_mangle]
    extern "system" fn Java_com_arcade_browser_Engine_call(mut env: JNIEnv, _: JClass, cmd: JString, args: JString) -> jstring {
        let (cmd, args) = (text(&mut env, &cmd), text(&mut env, &args));
        let r = APP.get().ok_or("not started".to_string()).and_then(|app| super::call(app, &cmd, &serde_json::from_str(&args).unwrap_or_default()));
        let v = r.map_or_else(|e| json!({"err": e}), |v| json!({"ok": v}));
        give(&mut env, &v.to_string())
    }

    #[no_mangle]
    extern "system" fn Java_com_arcade_browser_Engine_tab(mut env: JNIEnv, _: JClass, what: JString, label: JString, url: JString) {
        let (what, label, url) = (text(&mut env, &what), text(&mut env, &label), text(&mut env, &url));
        if let Some(app) = APP.get() {
            super::tab(app, &what, &label, &url);
        }
    }

    #[no_mangle]
    extern "system" fn Java_com_arcade_browser_Engine_status(mut env: JNIEnv, _: JClass) -> jstring {
        let v = APP.get().map(super::status).unwrap_or_default();
        give(&mut env, &v.to_string())
    }

    #[no_mangle]
    extern "system" fn Java_com_arcade_browser_Engine_serve(mut env: JNIEnv, _: JClass, label: JString, method: JString, url: JString, headers: JString, body: JByteArray) -> jbyteArray {
        let (label, method, url, headers) = (text(&mut env, &label), text(&mut env, &method), text(&mut env, &url), text(&mut env, &headers));
        let body = if body.is_null() { Vec::new() } else { env.convert_byte_array(&body).unwrap_or_default() };
        let r = match (APP.get(), request(&method, &url, &headers, body)) {
            (Some(app), Ok(q)) => super::serve(app, &label, q),
            _ => Response::builder().status(400).body(Vec::new()).unwrap_or_default(),
        };
        env.byte_array_from_slice(&packed(r)).map(|b| b.into_raw()).unwrap_or(std::ptr::null_mut())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nobody(Mutex<Vec<String>>);
    impl Host for Nobody {
        fn emit(&self, event: &str, _: String) {
            self.0.lock().unwrap().push(event.into());
        }
        fn eval(&self, _: &str, _: &str) {}
    }

    #[test]
    fn the_frame_and_the_pages_are_answered() {
        let dir = std::env::temp_dir().join(format!("arcade-phone-{}", std::process::id()));
        let app = start(Box::new(Nobody(Mutex::default())), dir.clone(), dir.join("dl"));
        assert_eq!(call(&app, "wallet_state", &json!({})).unwrap()["exists"], false);
        assert_eq!(call(&app, "wallet_new_words", &json!({})).unwrap().as_str().unwrap().split(' ').count(), 12);
        call(&app, "store_put", &json!({"name": "settings", "value": {"background": false}})).unwrap();
        assert!(call(&app, "store_get", &json!({"name": "wallet"})).is_err() && call(&app, "win_move", &json!({})).is_err());
        assert_eq!(status(&app)["background"], false);
        // A proven @name stays through the frame's own saves and a restart, with the wallet locked.
        let s = st(&app);
        write_store(&dir, "settings", &json!({"tag": "someone", "tag_chain": "arctest"})).unwrap();
        call(&app, "store_put", &json!({"name": "settings", "value": {"background": false, "profiled": true}})).unwrap();
        assert_eq!(read_store(&dir, "settings"), json!({"background": false, "profiled": true, "tag": "someone", "tag_chain": "arctest"}));
        vault::save(&dir, "not a real password", "words").unwrap();
        write_store(&dir, "tagproof", &json!({"tag": "someone", "chain": "arctest", "mesh_id": s.mesh.id(), "frame": {"tag": "someone"}})).unwrap();
        assert!(engine(dir.clone()).mesh.has_proof());
        // Lost from the settings by an older version: the proof still says it.
        write_store(&dir, "settings", &json!({"background": false})).unwrap();
        let again = engine(dir.clone());
        assert!(again.mesh.has_proof() && again.wallet.locked() && again.settings_tag().as_deref() == Some("someone"));
        // Without the wallet there is no name.
        vault::remove(&dir).unwrap();
        assert!(!engine(dir.clone()).mesh.has_proof());
        // Our own page comes whole, a stranger's frame gets nothing of the wallet.
        tab(&app, "open", "tab-1", "");
        tab(&app, "url", "tab-1", "https://example.org/a");
        let ask = |url: &str, origin: &str| serve(&app, "tab-1", request("POST", url, &json!({"Origin": origin}).to_string(), b"{}".to_vec()).unwrap());
        assert_eq!(ask("http://arcadewallet.localhost/chains", "https://evil.example").status(), 403);
        assert_eq!(ask("http://arcadewallet.localhost/chains", "https://example.org").status(), 200);
        let css = serve(&app, "tab-1", request("GET", "http://web3.localhost/_static/page.css", "{}", Vec::new()).unwrap());
        let p = packed(css);
        let n = u32::from_be_bytes(p[..4].try_into().unwrap()) as usize;
        let head: Value = serde_json::from_slice(&p[4..4 + n]).unwrap();
        assert!(head["status"] == 200 && p.len() > n + 1000);
        tab(&app, "close", "tab-1", "");
        assert_eq!(ask("http://arcadewallet.localhost/chains", "https://example.org").status(), 403);
        let _ = std::fs::remove_dir_all(dir);
    }
}
