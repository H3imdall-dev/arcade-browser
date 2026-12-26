//! What the browser was doing when its window stopped answering, or it stopped by itself: written to `freeze.log` in the
//! browser's own folder, on this computer only. Steps have fixed names: never an address, a page, or anything typed.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;

const KEPT: usize = 40;
/// The window is frozen when it hasn't answered for this long.
const FROZEN: Duration = Duration::from_secs(5);
/// The log starts again past this size.
const LOG_MAX: u64 = 256 << 10;

static STEPS: Mutex<VecDeque<(Instant, &'static str)>> = Mutex::new(VecDeque::new());
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// A step of the window's work, by its fixed name.
pub fn step(what: &'static str) {
    // (Only while the freeze log is on: Settings, "Developer: freeze log". Never waits: a step isn't worth holding
    // anything up for.)
    if FILE.get().is_none() {
        return;
    }
    if let Ok(mut s) = STEPS.try_lock() {
        if s.len() == KEPT {
            s.pop_front();
        }
        s.push_back((Instant::now(), what));
    }
}

fn steps_text() -> String {
    let Ok(s) = STEPS.try_lock() else { return "  (steps not readable)\n".into() };
    s.iter().map(|(t, w)| format!("  {:>8.2} s before: {w}\n", t.elapsed().as_secs_f64())).collect()
}

fn write(path: &Path, what: &str, steps: &str) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > LOG_MAX) {
        let _ = std::fs::remove_file(path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = write!(f, "{at} v{} {what}\n{steps}", env!("CARGO_PKG_VERSION"));
        let _ = f.sync_all();
    }
}

/// The log as it is now, for Settings (empty when there is none).
pub fn read(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("freeze.log")).unwrap_or_default()
}

/// From the start of the browser, when the freeze log is turned on (Settings, "Developer: freeze log"; off by
/// default): a panic's place in the code is logged, and a window that doesn't answer.
pub fn start(app: &AppHandle, dir: &Path) {
    if FILE.set(dir.join("freeze.log")).is_err() {
        return;
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        if let Some(f) = FILE.get() {
            // (Its place only: a panic's words can hold what it was working on.)
            let at = p.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
            write(f, &format!("stopped by an error in the code at {at}"), &steps_text());
        }
        before(p);
    }));
    let app = app.clone();
    std::thread::spawn(move || {
        let zero = Instant::now();
        let answered = Arc::new(AtomicU64::new(0));
        let mut frozen = false;
        let mut woke = Instant::now();
        loop {
            let a = answered.clone();
            if app.run_on_main_thread(move || a.store(zero.elapsed().as_millis() as u64, Ordering::Relaxed)).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
            // (The computer slept: nothing answered because nothing ran.)
            if woke.elapsed() > Duration::from_secs(4) {
                answered.store(zero.elapsed().as_millis() as u64, Ordering::Relaxed);
            }
            woke = Instant::now();
            let quiet = zero.elapsed().saturating_sub(Duration::from_millis(answered.load(Ordering::Relaxed)));
            let Some(f) = FILE.get() else { return };
            if quiet > FROZEN && !frozen {
                frozen = true;
                write(f, "the window stopped answering", &steps_text());
            } else if quiet < FROZEN && frozen {
                frozen = false;
                write(f, "the window answers again", "");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_keeps_nothing_on_has_the_last_steps_and_starts_again_when_big() {
        let f = std::env::temp_dir().join(format!("arcade-freeze-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&f);
        // Off (the default): nothing is kept.
        step("before it is on");
        assert!(STEPS.lock().unwrap().is_empty());
        // On.
        FILE.set(f.clone()).unwrap();
        for _ in 0..KEPT + 5 {
            step("test step");
        }
        assert!(STEPS.lock().unwrap().len() <= KEPT);
        write(&f, "the window stopped answering", &steps_text());
        let t = std::fs::read_to_string(&f).unwrap();
        assert!(t.contains("stopped answering") && t.contains("s before: test step"));
        std::fs::write(&f, vec![b'x'; LOG_MAX as usize + 1]).unwrap();
        write(&f, "again", "");
        assert!(std::fs::metadata(&f).unwrap().len() < 200);
        let _ = std::fs::remove_file(&f);
    }
}
