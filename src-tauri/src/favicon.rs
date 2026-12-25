//! A favourite's picture: the website's own icon, read from its page once and kept with the favourite (a data: URI), so
//! the site isn't asked again each time favourites are drawn.

use base64::Engine;
use std::io::Read;
use std::time::Duration;
use tauri::Url;

/// An icon kept is at most this big, and this much of a page is read to find where its icon is.
const ICON_MOST: u64 = 150 << 10;
const PAGE_MOST: u64 = 1 << 20;
const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";

/// `url`'s bytes (https only, and only to https), and where it was in the end. An answer longer than `most` is cut.
fn get(agent: &ureq::Agent, url: &Url, most: u64) -> Option<(Url, Vec<u8>)> {
    if url.scheme() != "https" {
        return None;
    }
    let r = agent.get(url.as_str()).call().ok()?;
    let at = Url::parse(r.get_url()).ok()?;
    let mut b = Vec::new();
    r.into_reader().take(most + 1).read_to_end(&mut b).ok()?;
    Some((at, b))
}

/// What picture `b` is, by its first bytes.
fn kind(b: &[u8]) -> Option<&'static str> {
    let head = String::from_utf8_lossy(&b[..b.len().min(400)]).to_lowercase();
    Some(match b {
        _ if b.starts_with(b"\x89PNG") => "image/png",
        _ if b.starts_with(b"\xff\xd8\xff") => "image/jpeg",
        _ if b.starts_with(b"GIF8") => "image/gif",
        _ if b.starts_with(&[0, 0, 1, 0]) => "image/x-icon",
        _ if b.len() > 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" => "image/webp",
        _ if head.contains("<svg") && !head.contains("<html") => "image/svg+xml",
        _ => return None,
    })
}

/// An attribute of a tag's text.
fn attr(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find(name).map(|i| i + from) {
        from = i + name.len();
        let rest = tag[from..].trim_start();
        if !low[..i].ends_with(|c: char| c.is_whitespace()) || !rest.starts_with('=') {
            continue;
        }
        let v = rest[1..].trim_start();
        return match v.chars().next() {
            Some(q @ ('"' | '\'')) => v[1..].split(q).next().map(String::from),
            _ => v.split(|c: char| c.is_whitespace() || c == '>').next().map(String::from),
        };
    }
    None
}

/// The icons page `html` at `at` names, the best for a small tile first, /favicon.ico last.
fn icons(at: &Url, html: &str) -> Vec<Url> {
    let mut found: Vec<(u32, Url)> = Vec::new();
    // (ASCII lowercase keeps every byte's place.)
    let low = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find("<link").map(|i| i + from) {
        let end = low[i..].find('>').map_or(html.len(), |e| i + e);
        from = end;
        let tag = &html[i..end];
        let rel = attr(tag, "rel").unwrap_or_default().to_ascii_lowercase();
        let touch = rel.starts_with("apple-touch-icon");
        if !touch && !rel.split_whitespace().any(|r| r == "icon") {
            continue;
        }
        let Some(u) = attr(tag, "href").and_then(|h| at.join(&h.replace("&amp;", "&")).ok()) else { continue };
        let size = attr(tag, "sizes").and_then(|s| s.to_ascii_lowercase().split('x').next().and_then(|n| n.trim().parse::<u32>().ok()));
        let rank = match size {
            _ if u.path().ends_with(".svg") => 1,
            Some(n) if n >= 48 => n,
            Some(n) => 1000 - n.min(48),
            None if touch => 180,
            None => 300,
        };
        found.push((rank, u));
    }
    found.sort_by_key(|f| f.0);
    let mut out: Vec<Url> = found.into_iter().map(|f| f.1).collect();
    out.extend(at.join("/favicon.ico"));
    out.dedup();
    out
}

/// The icon of the website page `page`; `known`: the icon's address a tab showing it told, looked at first.
pub fn of(page: &str, known: Option<&str>) -> Option<String> {
    let page = Url::parse(page).ok()?;
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).redirects(5).https_only(true).user_agent(AGENT).build();
    let picture = |u: &Url| {
        let (_, b) = get(&agent, u, ICON_MOST)?;
        let k = kind(&b).filter(|_| b.len() as u64 <= ICON_MOST)?;
        Some(format!("data:{k};base64,{}", base64::engine::general_purpose::STANDARD.encode(&b)))
    };
    if let Some(p) = known.and_then(|k| Url::parse(k).ok()).and_then(|u| picture(&u)) {
        return Some(p);
    }
    let list = match get(&agent, &page, PAGE_MOST) {
        Some((at, html)) => icons(&at, &String::from_utf8_lossy(&html)),
        None => vec![page.join("/favicon.ico").ok()?],
    };
    list.iter().take(5).find_map(picture)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pages_icons_are_found() {
        let at = Url::parse("https://a.example/x/y").unwrap();
        let names = |h: &str| icons(&at, h).iter().map(|u| u.to_string()).collect::<Vec<_>>();
        assert_eq!(names("<p>İ"), ["https://a.example/favicon.ico"]);
        assert_eq!(names(r#"<LINK rel="icon" type="image/png" href="/logo.png" /><link rel=stylesheet href=/s.css>"#), ["https://a.example/logo.png", "https://a.example/favicon.ico"]);
        assert_eq!(
            names(r#"<link rel="shortcut icon" href="f.ico"><link href='https://c.example/16.png?a=1&amp;b=2' sizes="16x16" rel='icon'><link rel="icon" sizes="144x144" href="/144.png"><link rel="icon" data-href="no" sizes="96x96" href="/96.png">"#)[..4],
            ["https://a.example/96.png", "https://a.example/144.png", "https://a.example/x/f.ico", "https://c.example/16.png?a=1&b=2"]
        );
        assert_eq!((kind(b"\x89PNG.."), kind(b"<!doctype html><html><svg>"), kind(b"<svg xmlns=")), (Some("image/png"), None, Some("image/svg+xml")));
    }
}
