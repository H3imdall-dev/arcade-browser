//! The browser as Windows' default: telling Windows it is one (for this user only), opening the page of Windows Settings
//! where the user picks it (Windows lets no program pick itself), and the links other programs then open with it.

use crate::background;
use serde_json::json;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

const NAME: &str = "Arcade Browser";
/// What Windows writes as a link's program once the user has picked this browser.
const PROG: &str = "ArcadeBrowserURL";

/// Links other programs opened the browser with, until the frame is up to take them (then None: sent as they come).
pub struct Links(Mutex<Option<Vec<String>>>);

/// The web addresses among a command line's words. (Never the browser's own pages, which are no other program's to open.)
fn web(args: &[String]) -> Vec<String> {
    args.iter()
        .skip(1)
        .filter_map(|a| tauri::Url::parse(a).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .filter(|u| u.host_str().is_some_and(|h| h != "localhost" && !h.trim_end_matches('.').ends_with(".localhost")))
        .map(String::from)
        .collect()
}

impl Links {
    pub fn of_start() -> Links {
        Links(Mutex::new(Some(web(&std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>()))))
    }

    pub fn take(&self) -> Vec<String> {
        self.0.lock().unwrap().take().unwrap_or_default()
    }
}

/// Opened again while running: to the front, with the link if there is one.
pub fn again(app: &AppHandle, args: &[String]) {
    background::open(app);
    for u in web(args) {
        let links = app.state::<Links>();
        let mut l = links.0.lock().unwrap();
        match l.as_mut() {
            Some(l) => l.push(u),
            None => drop(app.emit_to("chrome", "open-tab", json!({ "url": u }))),
        }
    }
}

#[cfg(windows)]
mod win {
    use super::{NAME, PROG};
    use windows_sys::Win32::System::Registry::*;
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, ShellExecuteW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn put(key: &str, name: &str, v: &str) -> Result<(), String> {
        let d = wide(v);
        // SAFETY: every pointer is to a live, ended string; the size is the value's, in bytes.
        let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_SZ, d.as_ptr().cast(), (d.len() * 2) as u32) };
        if r == 0 { Ok(()) } else { Err(format!("Windows didn't take the browser's entry (error {r})")) }
    }

    /// True when Windows opens both kinds of web link with this browser.
    pub fn is() -> bool {
        ["http", "https"].iter().all(|s| {
            let key = wide(&format!(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\{s}\UserChoice"));
            let (mut v, mut len) = ([0u16; 256], 512u32);
            // SAFETY: as above; `len` is the buffer's size in bytes.
            let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide("ProgId").as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), v.as_mut_ptr().cast(), &mut len) };
            r == 0 && String::from_utf16_lossy(&v[..(len as usize / 2).min(256)]).trim_end_matches('\0') == PROG
        })
    }

    pub fn ask() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
        let (icon, run) = (format!("{exe},0"), format!("\"{exe}\" \"%1\""));
        let class = format!(r"Software\Classes\{PROG}");
        let client = r"Software\Clients\StartMenuInternet\ArcadeBrowser";
        let able = format!(r"{client}\Capabilities");
        put(&class, "", "Arcade Browser link")?;
        put(&class, "URL Protocol", "")?;
        put(&format!(r"{class}\DefaultIcon"), "", &icon)?;
        put(&format!(r"{class}\shell\open\command"), "", &run)?;
        put(client, "", NAME)?;
        put(&format!(r"{client}\DefaultIcon"), "", &icon)?;
        put(&format!(r"{client}\shell\open\command"), "", &format!("\"{exe}\""))?;
        put(&able, "ApplicationName", NAME)?;
        put(&able, "ApplicationIcon", &icon)?;
        put(&able, "ApplicationDescription", "A browser with the Arcade mesh and wallet built in")?;
        put(&format!(r"{able}\StartMenu"), "StartMenuInternet", "ArcadeBrowser")?;
        put(&format!(r"{able}\URLAssociations"), "http", PROG)?;
        put(&format!(r"{able}\URLAssociations"), "https", PROG)?;
        put(r"Software\RegisteredApplications", NAME, &able)?;
        // SAFETY: the strings are live and ended; nothing else is passed.
        let r = unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());
            ShellExecuteW(std::ptr::null_mut(), wide("open").as_ptr(), wide("ms-settings:defaultapps?registeredAppUser=Arcade%20Browser").as_ptr(), std::ptr::null(), std::ptr::null(), 1)
        };
        if r as usize > 32 { Ok(()) } else { Err("Windows Settings didn't open: look for Default apps there".into()) }
    }
}

/// Whether this is the default browser; with `ask`, Windows' page for choosing it is opened first.
pub fn default(ask: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        if ask {
            win::ask()?;
        }
        Ok(win::is())
    }
    #[cfg(not(windows))]
    Err(format!("choose {NAME} ({PROG}) in this computer's settings{}", if ask { "" } else { "." }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_web_links_are_taken_from_other_programs() {
        let a: Vec<String> = ["x.exe", "https://example.com/a?b=c d", "file:///C:/x.html", "http://web3.localhost/_/app", "http://localhost:8420/", "--flag", "javascript:1", "http://example.org"].map(String::from).into();
        assert_eq!(super::web(&a), ["https://example.com/a?b=c%20d", "http://example.org/"]);
        assert!(super::web(&["https://example.com".to_string()]).is_empty());
    }
}
