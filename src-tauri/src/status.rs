//! How the browser stands, in words: the icon by the clock (background.rs) and the phone's notification (phone.rs).

use crate::AppState;
use serde_json::Value;

/// How the mesh and the jobs stand, in a line each.
pub fn lines(s: &AppState) -> (String, String) {
    let m = s.mesh.status();
    let mesh = match m.state.as_str() {
        "linked" => format!("Connected to the mesh{}", m.handle.map(|h| format!(" as @{h}")).unwrap_or_default()),
        "offline" => "Not connected: no arcade reachable".into(),
        _ => "Connecting to the mesh…".into(),
    };
    (mesh, job_line(&s.jobs.summary()))
}

pub fn job_line(j: &Value) -> String {
    let n = |k: &str| j[k].as_u64().unwrap_or(0);
    let pieces = format!("{} of {} pieces sent, {} in blocks", n("sent"), n("total"), n("mined"));
    match n("active") {
        0 => "No inscription going out".into(),
        1 => {
            let t = j["title"].as_str().unwrap_or("");
            let t: String = if t.chars().count() > 28 { t.chars().take(27).chain(['…']).collect() } else { t.into() };
            format!("Inscribing {t}: {pieces}")
        }
        k => format!("{k} inscribing jobs: {pieces}"),
    }
}
