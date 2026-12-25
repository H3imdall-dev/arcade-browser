//! Running in the background: the icon in Windows' tray, and what closing the window does.
//!
//! With "Run in background" on (Mesh & settings), closing the window only hides it: the mesh link and the inscribing jobs
//! go on, and the tray icon says how they stand and opens the window again. With it off, closing while an inscription is
//! still going out asks first.

use crate::status::lines;
use crate::{inscribe::Jobs, read_store, st};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::Duration;
use tauri::menu::{MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};

const TRAY: &str = "arcade";

#[derive(Default)]
pub struct Background {
    on: AtomicBool,
    /// The question before closing is on screen.
    asking: AtomicBool,
    shown: Mutex<Option<(TrayIcon, MenuItem<Wry>, MenuItem<Wry>)>>,
}

/// The window back on screen (the tray icon, or the shortcut clicked again).
pub fn open(app: &AppHandle) {
    // (Every window: tabs dragged into windows of their own were hidden with the first.)
    for (l, w) in app.windows() {
        if l != "main" {
            let _ = w.show();
        }
    }
    if let Some(w) = app.get_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    hush(app, false);
}

/// Pages make no sound while the window is hidden.
fn hush(app: &AppHandle, quiet: bool) {
    #[cfg(windows)]
    for t in st(app).tabs.lock().unwrap().clone() {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
        use windows::core::Interface;
        if let Some(wv) = app.get_webview(&t) {
            let _ = wv.with_webview(move |p| unsafe {
                if let Ok(c) = p.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_8>()) {
                    let _ = c.SetIsMuted(quiet);
                }
            });
        }
    }
    #[cfg(not(windows))]
    let _ = (app, quiet);
}

/// "Run in background" on or off: the tray icon comes or goes with it.
pub fn set(app: &AppHandle, on: bool) -> Result<(), String> {
    let b = app.state::<Background>();
    b.on.store(on, SeqCst);
    if !on {
        let old = b.shown.lock().unwrap().take();
        drop(old);
        app.remove_tray_by_id(TRAY);
        return Ok(());
    }
    if b.shown.lock().unwrap().is_some() {
        return Ok(());
    }
    let made = tray(app, lines(&st(app))).map_err(|e| format!("the tray icon couldn't be made: {e}"));
    match made {
        Ok(t) => {
            *b.shown.lock().unwrap() = Some(t);
            #[cfg(windows)]
            let _ = std::thread::Builder::new().name("by-the-clock".into()).spawn(by_the_clock);
            Ok(())
        }
        Err(e) => {
            // Without its icon there would be no way back to a hidden window.
            b.on.store(false, SeqCst);
            Err(e)
        }
    }
}

/// Windows 11 puts a new icon under the "^" arrow, where nobody sees it. Ours is moved beside the clock, unless the user
/// has chosen already where it goes (Windows then keeps 0 or 1 here, and it is left alone).
#[cfg(windows)]
fn by_the_clock() {
    let Ok(exe) = std::env::current_exe() else { return };
    // (Windows writes the icon's entry a moment after the icon is made.)
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(500));
        if promote(&exe.to_string_lossy()) {
            return;
        }
    }
}

/// True once the entry of `exe`'s icon is there (and says where it goes).
#[cfg(windows)]
fn promote(exe: &str) -> bool {
    use windows_sys::Win32::System::Registry::*;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let root = r"Control Panel\NotifyIconSettings";
    let mut names = Vec::new();
    // SAFETY: every pointer is to a live buffer of the size given, and the key is closed below.
    unsafe {
        let mut k: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(root).as_ptr(), 0, KEY_READ, &mut k) != 0 {
            return false;
        }
        for i in 0.. {
            let (mut name, mut n) = ([0u16; 256], 256u32);
            if RegEnumKeyExW(k, i, name.as_mut_ptr(), &mut n, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                break;
            }
            names.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        RegCloseKey(k);
    }
    for name in names {
        let key = wide(&format!(r"{root}\{name}"));
        let (mut path, mut len) = ([0u16; 1024], 2048u32);
        // SAFETY: as above; `len` is the buffer's size in bytes.
        let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide("ExecutablePath").as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), path.as_mut_ptr().cast(), &mut len) };
        let path = String::from_utf16_lossy(&path[..(len as usize / 2).min(1024)]);
        if read != 0 || !path.trim_end_matches('\0').eq_ignore_ascii_case(exe) {
            continue;
        }
        let shown = wide("IsPromoted");
        let one = 1u32;
        // SAFETY: as above; the value written is the four bytes of `one`.
        unsafe {
            if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), shown.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), shown.as_ptr(), REG_DWORD, (&one as *const u32).cast(), 4);
            }
        }
        return true;
    }
    false
}

fn tray(app: &AppHandle, (m, j): (String, String)) -> tauri::Result<(TrayIcon, MenuItem<Wry>, MenuItem<Wry>)> {
    let mesh = MenuItemBuilder::with_id("mesh", &m).enabled(false).build(app)?;
    let jobs = MenuItemBuilder::with_id("jobs", &j).build(app)?;
    let menu = MenuBuilder::new(app).text("open", "Open Arcade Browser").separator().item(&mesh).item(&jobs).separator().text("quit", "Quit").build()?;
    let mut b = TrayIconBuilder::with_id(TRAY).menu(&menu).show_menu_on_left_click(false).tooltip(tip(&m, &j));
    if let Some(i) = app.default_window_icon() {
        b = b.icon(i.clone());
    }
    let t = b
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => open(app),
            "jobs" => {
                open(app);
                let _ = app.emit_to("chrome", "ui", json!({"do": "inscribe", "url": "jobs"}));
            }
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                open(t.app_handle());
            }
        })
        .build(app)?;
    Ok((t, mesh, jobs))
}

/// What hovering over the icon says (Windows shows 127 characters of it).
fn tip(mesh: &str, jobs: &str) -> String {
    format!("Arcade Browser\n{mesh}\n{jobs}").chars().take(127).collect()
}

/// Keeps the icon's words current.
pub fn watch(app: AppHandle) {
    let _ = std::thread::Builder::new().name("tray".into()).spawn(move || {
        let mut last = (String::new(), String::new());
        loop {
            std::thread::sleep(Duration::from_secs(3));
            // (The handles are taken out first: changing them waits for the main thread, which may want the lock.)
            let shown = app.state::<Background>().shown.lock().unwrap().clone();
            let Some((t, mesh, jobs)) = shown else {
                last = Default::default();
                continue;
            };
            let now = lines(&st(&app));
            if now != last {
                let _ = t.set_tooltip(Some(tip(&now.0, &now.1)));
                let _ = mesh.set_text(&now.0);
                let _ = jobs.set_text(&now.1);
                last = now;
            }
        }
    });
}

/// What the question before closing says; None when nothing is going out.
fn warning(jobs: &Jobs) -> Option<String> {
    let s = jobs.summary();
    let n = |k: &str| s[k].as_u64().unwrap_or(0);
    if n("active") == 0 {
        return None;
    }
    let what = if n("active") == 1 { format!("\"{}\" is still being inscribed", s["title"].as_str().unwrap_or("")) } else { format!("{} inscribing jobs are still going", n("active")) };
    let left = n("total").saturating_sub(n("sent"));
    let rest = if left > 0 {
        format!("{left} of its {} pieces are still to be sent. If you close the browser it pauses, and carries on when you open the browser again.", n("total"))
    } else {
        "Every piece is sent, but not all are in a block yet. If you close the browser it can't send them again should the network drop one; it checks when you open it again.".into()
    };
    Some(format!("{what}.\n\n{rest}\n\nNothing is lost or paid twice either way."))
}

/// The window's own events: closing hides it, asks, or ends the browser.
pub fn on_window(app: &AppHandle, e: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = e else { return };
    let b = app.state::<Background>();
    if b.on.load(SeqCst) {
        api.prevent_close();
        hide(app);
    } else if let Some(text) = warning(&st(app).jobs) {
        api.prevent_close();
        ask(app, text, true);
    }
}

fn hide(app: &AppHandle) {
    hush(app, true);
    for (_, w) in app.windows() {
        let _ = w.hide();
    }
}

fn quit(app: &AppHandle) {
    match warning(&st(app).jobs) {
        Some(text) => ask(app, text, false),
        None => app.exit(0),
    }
}

const KEEP: &str = "Run in background";
const CLOSE: &str = "Close anyway";
const STAY: &str = "Keep it open";

fn ask(app: &AppHandle, text: String, offer: bool) {
    if app.state::<Background>().asking.swap(true, SeqCst) {
        return;
    }
    let buttons = if offer { MessageDialogButtons::YesNoCancelCustom(KEEP.into(), CLOSE.into(), STAY.into()) } else { MessageDialogButtons::OkCancelCustom(CLOSE.into(), STAY.into()) };
    let mut d = app.dialog().message(text).title("An inscription is still going out").kind(MessageDialogKind::Warning).buttons(buttons);
    if let Some(w) = app.get_window("main").filter(|w| w.is_visible().unwrap_or(false)) {
        d = d.parent(&w);
    }
    let app = app.clone();
    d.show_with_result(move |r| {
        app.state::<Background>().asking.store(false, SeqCst);
        let said = match &r {
            MessageDialogResult::Custom(s) => s.as_str(),
            MessageDialogResult::Yes => KEEP,
            MessageDialogResult::No => CLOSE,
            MessageDialogResult::Ok if !offer => CLOSE,
            _ => STAY,
        };
        if said == CLOSE {
            app.exit(0);
        } else if said == KEEP && offer {
            // (The frame keeps the choice in its settings.)
            let a = app.clone();
            let _ = app.run_on_main_thread(move || match set(&a, true) {
                Ok(()) => {
                    crate::to_frames(&a, "background", true);
                    hide(&a);
                }
                Err(e) => {
                    crate::to_frames(&a, "say", e);
                }
            });
        }
    });
}

/// At start: as the settings say.
pub fn start(app: &AppHandle) {
    if read_store(&st(app).dir, "settings")["background"] == json!(true) {
        let _ = set(app, true);
    }
    watch(app.clone());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::job_line;

    #[test]
    fn what_the_icon_says_fits() {
        let j = job_line(&json!({"active": 1, "sent": 1234, "total": 3500, "mined": 1210, "title": "a very long file name that goes on and on.html"}));
        assert!(j.starts_with("Inscribing a very long file name that …: 1234 of 3500"), "{j}");
        let t = tip("Connected to the mesh as @abcdefghijklmnopqrstuvwx", &j);
        assert!(t.chars().count() <= 127);
        assert_eq!(job_line(&json!({"active": 0})), "No inscription going out");
    }
}
