//! Developer tools under the page (F12), as a panel, not a window of their own: WebView2 opens them only as a window
//! (a panel inside the page would need its debugging port open for as long as the browser runs, and any program on
//! the computer could then drive every page, the wallet's included: never). So the window it opens is found, its
//! title bar and border taken off, and it is held over the bottom of the page area, which the frame keeps free
//! (layout's `bottom`, with the frame's own bar above it: drag to size, "Pop out", ✕). It moves and sizes with the
//! browser window, hides with its tab, and "Pop out" gives it back its own window. Windows only; elsewhere F12 opens
//! the window as before.

#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
pub fn open(wv: &tauri::Webview) {
    wv.open_devtools();
}

#[cfg(not(windows))]
pub fn place(_app: &tauri::AppHandle, _win: &str) {}

#[cfg(windows)]
mod imp {
    use serde_json::json;
    use std::collections::{HashMap, HashSet};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;
    use tauri::{AppHandle, Emitter, Manager, Webview};
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// The frame's bar above the docked tools (its height is in layout's bottom too).
    pub const BAR: f64 = 28.0;

    struct Dock {
        hwnd: isize,
        /// Under the page (false: popped out into a window of its own).
        docked: bool,
        style: isize,
        exstyle: isize,
    }

    /// tab -> its developer tools.
    fn docks() -> std::sync::MutexGuard<'static, HashMap<String, Dock>> {
        static D: OnceLock<Mutex<HashMap<String, Dock>>> = OnceLock::new();
        D.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
    }

    fn alive(h: isize) -> bool {
        unsafe { IsWindow(h as HWND) != 0 }
    }

    /// F12 on a tab: its tools open docked; F12 again closes them (popped out ones come to the front).
    pub fn open(wv: &Webview) {
        let tab = wv.label().to_string();
        let had = docks().get(&tab).filter(|d| alive(d.hwnd)).map(|d| (d.hwnd, d.docked));
        match had {
            Some((h, true)) => unsafe {
                PostMessageW(h as HWND, WM_CLOSE, 0, 0);
            },
            Some((h, false)) => unsafe {
                ShowWindow(h as HWND, SW_SHOWNORMAL);
                SetForegroundWindow(h as HWND);
            },
            None => {
                let before = tools_windows();
                wv.open_devtools();
                let app = wv.app_handle().clone();
                std::thread::spawn(move || {
                    // (It takes a moment to come up.)
                    for _ in 0..60 {
                        std::thread::sleep(Duration::from_millis(100));
                        if let Some(h) = tools_windows().into_iter().find(|h| !before.contains(h)) {
                            dock(&app, &tab, h);
                            return;
                        }
                    }
                });
            }
        }
    }

    fn dock(app: &AppHandle, tab: &str, h: isize) {
        let Some(wv) = app.get_webview(tab) else { return };
        let Ok(owner) = wv.window().hwnd() else { return };
        unsafe {
            let hw = h as HWND;
            let style = GetWindowLongPtrW(hw, GWL_STYLE);
            let exstyle = GetWindowLongPtrW(hw, GWL_EXSTYLE);
            // No title bar or border, out of the taskbar, and kept above the browser window (owned by it).
            ShowWindow(hw, SW_HIDE);
            SetWindowLongPtrW(hw, GWL_STYLE, (style & !((WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize)) | WS_POPUP as isize);
            SetWindowLongPtrW(hw, GWL_EXSTYLE, (exstyle & !(WS_EX_APPWINDOW as isize)) | WS_EX_TOOLWINDOW as isize);
            SetWindowLongPtrW(hw, GWLP_HWNDPARENT, owner.0 as isize);
            docks().insert(tab.to_string(), Dock { hwnd: h, docked: true, style, exstyle });
        }
        watch(app);
        let _ = app.emit_to(crate::frame_of(app, tab).as_str(), "devtools", json!({"tab": tab, "docked": true}));
    }

    /// The frame's bar: "pop" (a window of its own again) or "close".
    #[tauri::command]
    pub fn devtools_dock(app: AppHandle, webview: Webview, tab: String, what: String) -> Result<(), String> {
        crate::chrome_only(&webview)?;
        let mut d = docks();
        let Some(k) = d.get_mut(&tab).filter(|k| alive(k.hwnd)) else { return Err("no developer tools open for this tab".into()) };
        let hw = k.hwnd as HWND;
        match what.as_str() {
            "close" => unsafe {
                PostMessageW(hw, WM_CLOSE, 0, 0);
            },
            "pop" => unsafe {
                k.docked = false;
                SetWindowLongPtrW(hw, GWLP_HWNDPARENT, 0);
                SetWindowLongPtrW(hw, GWL_STYLE, k.style);
                SetWindowLongPtrW(hw, GWL_EXSTYLE, k.exstyle);
                let (x, y) = webview.window().outer_position().map(|p| (p.x + 60, p.y + 60)).unwrap_or((100, 100));
                SetWindowPos(hw, std::ptr::null_mut(), x, y, 1000, 720, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
                SetForegroundWindow(hw);
                drop(d);
                let _ = app.emit_to(crate::frame_of(&app, &tab).as_str(), "devtools", json!({"tab": tab, "docked": false}));
            },
            _ => return Err("pop or close".into()),
        }
        Ok(())
    }

    /// The docked tools of window `win` over the bottom of its page area: the active tab's shown, the rest hidden.
    pub fn place(app: &AppHandle, win: &str) {
        let d = docks();
        if d.is_empty() {
            return;
        }
        let Some(w) = app.get_window(win) else { return };
        let (Ok(pos), Ok(size), Ok(scale)) = (w.inner_position(), w.inner_size(), w.scale_factor()) else { return };
        let (l, active) = crate::layout_of(app, win);
        let minimised = w.is_minimized().unwrap_or(false);
        for (tab, k) in d.iter().filter(|(_, k)| k.docked) {
            let Some(wv) = app.get_webview(tab) else { continue };
            if wv.window().label() != win {
                continue;
            }
            let hw = k.hwnd as HWND;
            let h = l.bottom - BAR;
            if active.as_deref() != Some(tab.as_str()) || h < 40.0 || minimised {
                unsafe { ShowWindow(hw, SW_HIDE) };
                continue;
            }
            let x = pos.x + (l.left * scale) as i32;
            let y = pos.y + ((size.height as f64 / scale - h) * scale) as i32;
            let cw = ((size.width as f64 / scale - l.left - l.right).max(100.0) * scale) as i32;
            unsafe {
                SetWindowPos(hw, std::ptr::null_mut(), x, y, cw, (h * scale) as i32, SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW);
            }
        }
    }

    /// Tools closed (✕, F12, or their own window closed): the frame frees the page area again.
    fn watch(app: &AppHandle) {
        static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if ON.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let app = app.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(300));
            let gone: Vec<String> = {
                let mut d = docks();
                let g: Vec<String> = d.iter().filter(|(t, k)| !alive(k.hwnd) || app.get_webview(t).is_none()).map(|(t, _)| t.clone()).collect();
                for t in &g {
                    if let Some(k) = d.remove(t) {
                        if alive(k.hwnd) {
                            unsafe { PostMessageW(k.hwnd as HWND, WM_CLOSE, 0, 0) };
                        }
                    }
                }
                g
            };
            for t in gone {
                let _ = app.emit_to(crate::frame_of(&app, &t).as_str(), "devtools", json!({"tab": t, "docked": false, "gone": true}));
            }
        });
    }

    /// The developer tools windows of this browser's own WebView2 (its processes are this one's children).
    fn tools_windows() -> HashSet<isize> {
        let kids = children();
        let mut found: (HashSet<u32>, HashSet<isize>) = (kids, HashSet::new());
        unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> i32 {
            let found = unsafe { &mut *(lp as *mut (HashSet<u32>, HashSet<isize>)) };
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, &mut pid) };
            if !found.0.contains(&pid) {
                return 1;
            }
            let mut buf = [0u16; 64];
            let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
            if String::from_utf16_lossy(&buf[..n.max(0) as usize]).starts_with("DevTools") {
                found.1.insert(h as isize);
            }
            1
        }
        unsafe { EnumWindows(Some(each), &mut found as *mut _ as LPARAM) };
        found.1
    }

    /// This process's child processes (WebView2's browser process and its own).
    fn children() -> HashSet<u32> {
        let me = std::process::id();
        let mut all: Vec<(u32, u32)> = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return HashSet::new();
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut e) != 0 {
                loop {
                    all.push((e.th32ProcessID, e.th32ParentProcessID));
                    if Process32NextW(snap, &mut e) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        // (Children's children too: WebView2's own processes hang off its browser process.)
        let mut out: HashSet<u32> = HashSet::new();
        let mut more = true;
        while more {
            more = false;
            for (p, parent) in &all {
                if (*parent == me || out.contains(parent)) && out.insert(*p) {
                    more = true;
                }
            }
        }
        out
    }
}
