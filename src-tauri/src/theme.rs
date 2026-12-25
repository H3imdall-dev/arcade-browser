//! Themes of Arcade's App Store (docs/THEMES.md in Arcade), worn by the browser: their colours, font, text size, corners
//! and icons, on the frame and on our own Web3 pages. The rest of a theme lays out Arcade's own window and isn't used.
//!
//! A theme comes from a stranger, and this window holds a wallet. Nothing a theme wrote is passed on as it is: each value
//! is read as what it has to be (a colour, one of six fonts, a number in a range, a small picture), words must stand out
//! from what is behind them, and the stylesheet is written here from those values. The sheets that ask for approval keep
//! the browser's own look whatever the theme (app.css).

use crate::{AppState, web3};
use serde_json::{json, Map, Value};

/// A theme's page is under 64 KB (docs/THEMES.md).
const PAGE_MOST: usize = 64 << 10;
/// What the browser keeps at most.
const KEEP: usize = 20;
const ICONS: [&str; 4] = ["home", "wallet", "explorer", "apps"];

fn font(k: &str) -> Option<&'static str> {
    Some(match k {
        "system" => r#""Segoe UI",system-ui,sans-serif"#,
        "tahoma" => r#"Tahoma,"Microsoft Sans Serif","MS Sans Serif",Geneva,Verdana,sans-serif"#,
        "ubuntu" => r#"Ubuntu,Cantarell,"Noto Sans","DejaVu Sans","Segoe UI",system-ui,sans-serif"#,
        "mac" => r#"-apple-system,"SF Pro Text","Helvetica Neue",Helvetica,"Segoe UI",Arial,sans-serif"#,
        "serif" => r#"Georgia,"Times New Roman",serif"#,
        "mono" => r#"ui-monospace,"DejaVu Sans Mono",Menlo,Consolas,monospace"#,
        _ => return None,
    })
}

// ---------------- colours ----------------

type Rgb = [u8; 3];

fn hex(v: &Value) -> Option<Rgb> {
    let h = v.as_str()?.strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let full = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        6 => h.to_string(),
        _ => return None,
    };
    let n = u32::from_str_radix(&full, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn show(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn light(c: Rgb) -> f64 {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

fn ratio(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

const BLACK: Rgb = [0; 3];
const WHITE: Rgb = [255; 3];

/// `c` made darker or lighter, as little as it takes to read at 4.5:1 on all of `on`.
fn legible(c: Rgb, on: &[Rgb]) -> Rgb {
    let least = |c: Rgb| on.iter().map(|b| ratio(c, *b)).fold(f64::MAX, f64::min);
    for step in 0..=20 {
        for to in [BLACK, WHITE] {
            let m: Rgb = std::array::from_fn(|i| (c[i] as f64 + (to[i] as f64 - c[i] as f64) * step as f64 / 20.0).round() as u8);
            if least(m) >= 4.5 {
                return m;
            }
        }
    }
    if least(BLACK) > least(WHITE) { BLACK } else { WHITE }
}

/// Black or white, whichever reads best on `c`.
fn ink_on(c: Rgb) -> Rgb {
    if ratio(BLACK, c) >= ratio(WHITE, c) { BLACK } else { WHITE }
}

/// One set of a theme's colours, checked as Arcade checks them (theme.js colours).
fn colours(set: &Value, what: &str) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for k in ["bg", "panel", "panel-2", "ink", "muted", "line", "accent", "accent-ink", "accent-soft", "warn-bg", "bad"] {
        match &set[k] {
            Value::Null => {}
            v => {
                out.insert(k.into(), json!(show(hex(v).ok_or(format!("{what}.{k} isn't a colour"))?)));
            }
        }
    }
    if let Some(k) = ["bg", "panel", "ink", "muted", "line", "accent", "accent-ink"].into_iter().find(|k| !out.contains_key(*k)) {
        return Err(format!("{what}: {k} is missing"));
    }
    for (k, from) in [("panel-2", "panel"), ("accent-soft", "panel"), ("warn-bg", "panel"), ("bad", "ink")] {
        if !out.contains_key(k) {
            let v = out[from].clone();
            out.insert(k.into(), v);
        }
    }
    for (t, b, least) in [("ink", "bg", 4.5), ("ink", "panel", 4.5), ("accent-ink", "accent", 4.5), ("muted", "panel", 3.0), ("bad", "panel", 3.0), ("ink", "warn-bg", 4.5)] {
        let r = ratio(hex(&out[t]).unwrap_or(BLACK), hex(&out[b]).unwrap_or(BLACK));
        if r < least {
            return Err(format!("its {what} {t} can't be read on its {b}"));
        }
    }
    Ok(out)
}

// ---------------- a theme ----------------

/// The values of a theme the browser wears, checked; in the shape a theme has them, so a kept one is checked again.
fn check(t: &Value) -> Result<Value, String> {
    if t["arcade_theme"] != 1 {
        return Err("this app carries no theme".into());
    }
    let l = colours(&t["colors"]["light"], "light")?;
    let d = if t["colors"]["dark"].is_object() { colours(&t["colors"]["dark"], "dark")? } else { l.clone() };
    let num = |v: &Value, or: f64| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).filter(|n: &f64| n.is_finite()).unwrap_or(or);
    let mut icons = Map::new();
    for k in ICONS {
        if let Some(p) = t["icons"][k].as_str().filter(|p| picture(p)) {
            icons.insert(k.into(), json!(p));
        }
    }
    Ok(json!({
        "arcade_theme": 1,
        "colors": {"light": l, "dark": d},
        "font": t["font"].as_str().filter(|f| font(f).is_some()).unwrap_or("system"),
        "size": num(&t["size"], 14.0).clamp(11.0, 16.0),
        "radius": num(&t["radius"], 8.0).round().clamp(0.0, 16.0),
        "icons": icons,
    }))
}

/// A picture a theme may bring: a small base64 `data:` image (nothing in it can end the url() it is put in).
fn picture(p: &str) -> bool {
    p.len() < 12_000
        && ["png", "gif", "webp", "svg+xml"].iter().any(|k| {
            p.strip_prefix("data:image/").and_then(|r| r.strip_prefix(k)).and_then(|r| r.strip_prefix(";base64,")).is_some_and(|b| {
                !b.is_empty() && b.bytes().all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c))
            })
        })
}

/// The theme in a theme app's page.
fn from_page(page: &[u8]) -> Result<Value, String> {
    if page.len() > PAGE_MOST {
        return Err("this theme's page is past 64 KB".into());
    }
    let html = String::from_utf8_lossy(page);
    // (ASCII case only, so places in one are places in the other.)
    let low = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = low[at..].find("<script").map(|i| i + at) {
        let Some(open) = low[i..].find('>').map(|e| e + i) else { break };
        let Some(end) = low[open..].find("</script>").map(|e| e + open) else { break };
        if low[i..open].contains("application/arcade-theme+json") {
            return check(&serde_json::from_str(&html[open + 1..end]).map_err(|_| "its theme can't be read")?);
        }
        at = end;
    }
    Err("this app carries no theme".into())
}

/// The stylesheet of a checked theme.
fn css(t: &Value) -> String {
    let vars = |set: &Value| {
        let c = |k: &str| hex(&set[k]).unwrap_or(BLACK);
        let (bg, panel, ink) = (c("bg"), c("panel"), c("ink"));
        let panel2 = if ratio(ink, c("panel-2")) >= 4.5 { c("panel-2") } else { panel };
        let on = [bg, panel, panel2];
        let dark = light(bg) < 0.18;
        let (accent, warn) = (c("accent"), c("warn-bg"));
        let green = legible(if dark { [0x3d, 0xdc, 0x84] } else { [0x0a, 0x7d, 0x3c] }, &on);
        let red = legible(c("bad"), &on);
        let mut s = String::new();
        for (k, v) in [
            ("bg", bg), ("panel", panel), ("panel2", panel2), ("line", c("line")), ("text", ink), ("dim", legible(c("muted"), &on)),
            ("gold", accent), ("gold-ink", c("accent-ink")), ("goldt", legible(accent, &on)), ("green", green), ("green-ink", ink_on(green)),
            ("red", red), ("red-ink", ink_on(red)), ("priv", legible([0xb1, 0x8c, 0xff], &on)), ("w3bg", bg), ("w3line", accent), ("pre", panel2),
            ("note", warn), ("note-ink", ink), ("err", panel), ("err-ink", legible(red, &[panel])),
        ] {
            s += &format!("--{k}:{};", show(v));
        }
        s + if dark { "color-scheme:dark" } else { "color-scheme:light" }
    };
    // (Smaller words than these can't be read in the bars.)
    let size = t["size"].as_f64().unwrap_or(14.0).max(13.0);
    let r = t["radius"].as_f64().unwrap_or(8.0);
    let mut s = format!(
        ":root{{{};--font:{};--fs:{size}px;--round:{}px}}\n@media (prefers-color-scheme:dark){{:root{{{}}}}}\n",
        vars(&t["colors"]["light"]),
        font(t["font"].as_str().unwrap_or("")).unwrap_or("sans-serif"),
        // (A theme with round corners leaves the browser's own as round as they are.)
        if r >= 10.0 { 99.0 } else { r },
        vars(&t["colors"]["dark"]),
    );
    let at = |sel: &str, p: &str, left: u32| format!("{sel}{{background-image:url({p});background-repeat:no-repeat;background-size:18px 18px;background-position:{left}px center;padding-left:{}px}}\n", left + 24);
    for (k, p) in t["icons"].as_object().into_iter().flatten() {
        let p = p.as_str().unwrap_or("");
        match k.as_str() {
            "home" => {
                s += &format!("#home{{background-image:url({p});background-repeat:no-repeat;background-position:center;background-size:20px 20px;color:transparent!important}}\n");
                s += &at(".top nav a[href=\"/\"]", p, 0);
            }
            "wallet" => s += &at("#walletbtn,.quick [data-go=wallet]", p, 9),
            "explorer" => s += &at(".quick [data-go=web3home]", p, 9),
            "apps" => {
                s += &at(".quick [data-go=store]", p, 9);
                s += &at(".top nav a[href=\"/_/store\"]", p, 0);
            }
            _ => {}
        }
    }
    s
}

// ---------------- kept, worn ----------------

fn read(s: &AppState) -> (Option<String>, Vec<Value>) {
    let v = crate::read_store(&s.dir, "theme");
    // (Checked again: the file is as good as any other that could have been changed.)
    let list: Vec<Value> = v["list"].as_array().into_iter().flatten().filter_map(|e| Some(json!({"id": e["id"].as_str()?, "name": e["name"].as_str()?, "chain": e["chain"], "txid": e["txid"], "theme": check(&e["theme"]).ok()?}))).collect();
    let on = v["on"].as_str().filter(|o| list.iter().any(|e| e["id"] == *o)).map(String::from);
    (on, list)
}

fn write(s: &AppState, on: &Option<String>, list: &[Value]) -> Result<(), String> {
    crate::write_store(&s.dir, "theme", &json!({"on": on, "list": list}))
}

/// The stylesheet worn now (empty: the browser's own look).
pub fn sheet(s: &AppState) -> String {
    let (on, list) = read(s);
    list.iter().find(|e| Some(e["id"].as_str().unwrap_or("")) == on.as_deref()).map(|e| css(&e["theme"])).unwrap_or_default()
}

/// {on, list: [{id, name, chain, txid, colors}], css}, for the frame.
pub fn state(s: &AppState) -> Value {
    let (on, list) = read(s);
    let css = sheet(s);
    let list: Vec<Value> = list.iter().map(|e| json!({"id": e["id"], "name": e["name"], "chain": e["chain"], "txid": e["txid"], "colors": e["theme"]["colors"]})).collect();
    json!({"on": on, "list": list, "css": css})
}

/// Wear the App Store's theme `txid` on `chain`, at its newest version, and keep it.
pub fn wear(s: &AppState, chain: &str, txid: &str) -> Result<Value, String> {
    if !s.registered() {
        return Err(web3::NEED_NAME.into());
    }
    let a = crate::apps::one(&s.mesh, chain, txid)?;
    let id = a["id"].as_str().unwrap_or("").to_string();
    if a["card"]["category"] != "themes" || crate::apps::hidden().contains(&id) {
        return Err("that isn't a theme of the App Store".into());
    }
    let page = match s.mesh.ask(json!({"do": "app", "chain": chain, "id": a["txid"]}), Vec::new())? {
        crate::mesh::Reply::Bytes { bytes, .. } => bytes,
        crate::mesh::Reply::Json(_) => return Err("the arcade sent something that isn't a theme".into()),
    };
    let theme = from_page(&page)?;
    let name: String = a["card"]["name"].as_str().unwrap_or("Theme").chars().take(60).collect();
    let (_, mut list) = read(s);
    list.retain(|e| e["id"] != id.as_str());
    list.insert(0, json!({"id": id, "name": name, "chain": chain, "txid": a["txid"], "theme": theme}));
    list.truncate(KEEP);
    write(s, &Some(id), &list)?;
    Ok(state(s))
}

/// Wear a kept theme, or (none) the browser's own look.
pub fn pick(s: &AppState, id: Option<String>) -> Result<Value, String> {
    let (_, list) = read(s);
    if id.as_ref().is_some_and(|i| !list.iter().any(|e| e["id"] == i.as_str())) {
        return Err("that theme isn't kept here".into());
    }
    write(s, &id, &list)?;
    Ok(state(s))
}

pub fn forget(s: &AppState, id: &str) -> Result<Value, String> {
    let (on, mut list) = read(s);
    list.retain(|e| e["id"] != id);
    write(s, &on.filter(|o| o != id), &list)?;
    Ok(state(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win98() -> Value {
        json!({"arcade_theme": 1, "font": "tahoma", "size": 11, "radius": 0, "chrome": ".desk{background:red}",
               "colors": {"light": {"bg": "#fff", "panel": "#c0c0c0", "ink": "#000000", "muted": "#404040", "line": "#808080", "accent": "#000080", "accent-ink": "#ffffff"}},
               "icons": {"wallet": "data:image/png;base64,AAAA", "apps": "data:image/png;base64,AA);}*{display:none", "start": "data:image/png;base64,AAAA"}})
    }

    #[test]
    fn only_checked_values_are_worn() {
        let t = check(&win98()).unwrap();
        assert_eq!(check(&t).unwrap(), t, "a kept one reads the same");
        let s = css(&t);
        assert!(s.contains("--bg:#ffffff;--panel:#c0c0c0;") && s.contains("--round:0px") && s.contains("Tahoma"));
        assert!(s.contains("#walletbtn") && !s.contains("display:none") && !s.contains("red}") && !s.contains("_/store"));
        for (path, v) in [("ink", json!("#c0c0c1")), ("bg", json!("red;}")), ("line", json!("url(x)")), ("accent", Value::Null)] {
            let mut bad = win98();
            bad["colors"]["light"][path] = v;
            assert!(check(&bad).is_err(), "{path}");
        }
        let mut odd = win98();
        odd["font"] = json!("x;}");
        odd["size"] = json!("1e999");
        odd["radius"] = json!(-4);
        let t = check(&odd).unwrap();
        assert_eq!((t["font"].as_str(), t["size"].as_f64(), t["radius"].as_f64()), (Some("system"), Some(14.0), Some(0.0)));
    }

    #[test]
    fn words_are_read_on_every_panel() {
        assert_eq!(hex(&json!("#abc")), Some([0xaa, 0xbb, 0xcc]));
        assert_eq!(hex(&json!("#ééé")), None);
        for on in [[[0xc0; 3], WHITE, [0xe0; 3]], [BLACK, [0x11; 3], [0x22; 3]]] {
            for c in [[0x3d, 0xdc, 0x84], [0x40; 3], [0, 0, 0x80], [0xff, 0xc4, 0x2e]] {
                let l = legible(c, &on);
                assert!(on.iter().all(|b| ratio(l, *b) >= 4.5), "{c:?} on {on:?}: {l:?}");
            }
        }
        assert_eq!(legible([0x10; 3], &[WHITE]), [0x10; 3], "left alone when it reads");
    }

    #[test]
    fn the_theme_is_found_in_its_page() {
        let page = format!("<!doctype html><script>var a='<b>'</script><p>É</p><SCRIPT type=\"application/arcade-theme+json\">{}</SCRIPT>", win98());
        assert_eq!(from_page(page.as_bytes()).unwrap(), check(&win98()).unwrap());
        assert!(from_page(b"<p>an app</p>").is_err());
        assert!(from_page(&vec![b' '; PAGE_MOST + 1]).is_err());
    }
}
