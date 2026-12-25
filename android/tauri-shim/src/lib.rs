//! The little of Tauri the browser's engine uses, for the phone app (see Cargo.toml).

use serde::Serialize;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub use tauri_shim_macros::command;
pub use url::Url;

pub mod http {
    pub use ::http::*;
}

/// The app around the engine (Android's side of it).
pub trait Host: Send + Sync {
    /// Something for the frame.
    fn emit(&self, event: &str, payload: String);
    /// A script run in a tab's page.
    fn eval(&self, label: &str, js: &str);
}

struct Inner {
    host: Box<dyn Host>,
    downloads: PathBuf,
    state: Mutex<HashMap<TypeId, &'static (dyn Any + Send + Sync)>>,
    /// The page each tab shows.
    urls: Mutex<HashMap<String, Url>>,
}

#[derive(Clone)]
pub struct AppHandle(Arc<Inner>);

pub struct State<T: 'static>(&'static T);

impl<T> State<T> {
    pub fn inner(&self) -> &'static T {
        self.0
    }
}

impl<T> Deref for State<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0
    }
}

impl AppHandle {
    pub fn new(host: Box<dyn Host>, downloads: PathBuf) -> AppHandle {
        AppHandle(Arc::new(Inner { host, downloads, state: Mutex::default(), urls: Mutex::default() }))
    }
    /// Tab `label` shows `url` now; None: it is closed.
    pub fn set_url(&self, label: &str, url: Option<Url>) {
        let mut u = self.0.urls.lock().unwrap();
        match url {
            Some(x) => u.insert(label.to_string(), x),
            None => u.remove(label),
        };
    }
    pub fn chrome(&self) -> Webview {
        Webview { label: "chrome".into(), app: self.clone() }
    }
}

pub trait Emitter {
    fn emit_to<S: Serialize>(&self, to: &str, event: &str, payload: S) -> Result<(), String>;
}

impl Emitter for AppHandle {
    fn emit_to<S: Serialize>(&self, _to: &str, event: &str, payload: S) -> Result<(), String> {
        self.0.host.emit(event, serde_json::to_string(&payload).map_err(|e| e.to_string())?);
        Ok(())
    }
}

pub struct Paths(PathBuf);

impl Paths {
    pub fn download_dir(&self) -> Result<PathBuf, String> {
        Ok(self.0.clone())
    }
}

pub trait Manager {
    fn get_webview(&self, label: &str) -> Option<Webview>;
    fn manage<T: Send + Sync + 'static>(&self, t: T);
    fn state<T: Send + Sync + 'static>(&self) -> State<T>;
    fn path(&self) -> Paths;
}

impl Manager for AppHandle {
    fn get_webview(&self, label: &str) -> Option<Webview> {
        (label == "chrome" || self.0.urls.lock().unwrap().contains_key(label)).then(|| Webview { label: label.into(), app: self.clone() })
    }
    /// (Kept while the app runs.)
    fn manage<T: Send + Sync + 'static>(&self, t: T) {
        self.0.state.lock().unwrap().insert(TypeId::of::<T>(), Box::leak(Box::new(t)));
    }
    fn state<T: Send + Sync + 'static>(&self) -> State<T> {
        let s: &'static (dyn Any + Send + Sync) = *self.0.state.lock().unwrap().get(&TypeId::of::<T>()).expect("state not managed");
        State(s.downcast_ref::<T>().expect("state of another type"))
    }
    fn path(&self) -> Paths {
        Paths(self.0.downloads.clone())
    }
}

#[derive(Clone)]
pub struct Webview {
    label: String,
    app: AppHandle,
}

impl Webview {
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn url(&self) -> Result<Url, String> {
        self.app.0.urls.lock().unwrap().get(&self.label).cloned().ok_or_else(|| "no page yet".into())
    }
    pub fn eval(&self, js: &str) -> Result<(), String> {
        self.app.0.host.eval(&self.label, js);
        Ok(())
    }
}

/// Every call comes on a thread of its own, so what would be handed to another thread is done on this one.
pub mod async_runtime {
    use std::future::{ready, Future, Ready};
    use std::task::{Context, Poll, Waker};

    pub fn spawn_blocking<T, F: FnOnce() -> T>(f: F) -> Ready<Result<T, String>> {
        ready(Ok(f()))
    }

    pub fn block_on<F: Future>(f: F) -> F::Output {
        let mut f = std::pin::pin!(f);
        loop {
            if let Poll::Ready(v) = f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                return v;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    pub fn spawn<F: Future + Send + 'static>(f: F) {
        let _ = std::thread::Builder::new().name("later".into()).spawn(move || {
            block_on(f);
        });
    }
}
