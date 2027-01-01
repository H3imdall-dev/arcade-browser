//! Code on ARCADE: repositories read over the mesh, browsed and downloaded as a ZIP.
//!
//! A repository is a manifest on the ARCADE chain (its branches and its git packs) and those packs, each a blob. An arcade
//! hands them over as `lc` `git` and `blobs` (Arcade's docs/LIGHT.md, Repositories); the packs are read here. Every
//! object is checked against its git hash, so what is shown is what the branch's commit names. Nothing is kept on disk.

use crate::mesh::{Mesh, Reply};
use flate2::read::{DeflateEncoder, GzDecoder, ZlibDecoder};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::Read;
use std::sync::{Arc, Mutex};

type Sha = [u8; 20];
type Bytes = Arc<Vec<u8>>;

/// The most one blob, one object, and one ZIP's files may come to.
const MAX_BLOB: usize = 256 << 20;
const MAX_OBJECT: usize = 128 << 20;
const MAX_ZIP: usize = 600 << 20;
/// Blobs asked for by themselves at the same time.
const AT_ONCE: usize = 6;
/// Blobs kept in memory.
const KEEP: usize = 192 << 20;

/// What an arcade from before these questions answers, said plainly.
pub const OLD: &str = "The arcades linked to this browser don't share code yet. It works once they run the next Arcade version.";

/// Where repositories are read from: the mesh.
pub trait Source: Sync {
    /// `/r/git/...`: (status, body).
    fn read(&self, path: &str, query: &Value) -> Result<(u16, Vec<u8>), String>;
    /// Many small blobs at once; None for one to read by itself.
    fn small(&self, ids: &[String]) -> Result<Vec<Option<Vec<u8>>>, String>;
}

impl Source for Mesh {
    fn read(&self, path: &str, query: &Value) -> Result<(u16, Vec<u8>), String> {
        let mut all = Vec::new();
        loop {
            let r = self.ask(json!({"do": "git", "chain": "arctest", "path": path, "query": query, "from": all.len()}), Vec::new()).map_err(old)?;
            let Reply::Bytes { what, bytes } = r else { return Err("a strange answer".into()) };
            let size = what["size"].as_u64().unwrap_or(0) as usize;
            if size > MAX_BLOB {
                return Err("that file is too big to read here".into());
            }
            let none = bytes.is_empty();
            all.extend(bytes);
            if all.len() >= size || none {
                if all.len() != size {
                    return Err("the arcade sent only part of that file".into());
                }
                if what["gzip"] == true {
                    all = unzip(GzDecoder::new(&all[..]), MAX_BLOB)?;
                }
                return Ok((what["code"].as_u64().unwrap_or(502) as u16, all));
            }
        }
    }

    fn small(&self, ids: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        let Reply::Bytes { what, bytes } = self.ask(json!({"do": "blobs", "chain": "arctest", "ids": ids}), Vec::new()).map_err(old)? else {
            return Err("a strange answer".into());
        };
        split(&what["sizes"], &bytes, ids.len())
    }
}

/// A `blobs` answer's bytes by their sizes (null: not sent).
fn split(sizes: &Value, bytes: &[u8], n: usize) -> Result<Vec<Option<Vec<u8>>>, String> {
    let sizes = sizes.as_array().filter(|a| a.len() == n).ok_or("a strange answer")?;
    let mut at = 0usize;
    sizes
        .iter()
        .map(|s| {
            let Some(n) = s.as_u64() else { return Ok(None) };
            let end = at.checked_add(n as usize).filter(|e| *e <= bytes.len()).ok_or("a strange answer")?;
            let b = bytes[at..end].to_vec();
            at = end;
            Ok(Some(b))
        })
        .collect()
}

fn old(e: String) -> String {
    if e.contains("unknown question") { OLD.into() } else { e }
}

fn unzip(r: impl Read, most: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    r.take(most as u64 + 1).read_to_end(&mut out).map_err(|_| "damaged data")?;
    if out.len() > most {
        return Err("that file is too big to read here".into());
    }
    Ok(out)
}

#[derive(Default)]
struct Kept {
    by: HashMap<String, Bytes>,
    order: VecDeque<String>,
    bytes: usize,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn kept(id: &str) -> Option<Bytes> {
    KEPT.lock().unwrap().as_ref()?.by.get(id).cloned()
}

fn keep(id: &str, b: Vec<u8>) -> Bytes {
    let b = Arc::new(b);
    let mut g = KEPT.lock().unwrap();
    let k = g.get_or_insert_with(Kept::default);
    if !k.by.contains_key(id) {
        k.by.insert(id.to_string(), b.clone());
        k.order.push_back(id.to_string());
        k.bytes += b.len();
    }
    while k.bytes > KEEP && k.order.len() > 1 {
        let Some(o) = k.order.pop_front() else { break };
        if let Some(x) = k.by.remove(&o) {
            k.bytes -= x.len();
        }
    }
    b
}

/// A blob of a repository by its id (64 hex, or a release's made-up one).
pub fn blob(src: &dyn Source, id: &str) -> Result<Bytes, String> {
    if id.is_empty() || id.len() > 100 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.') {
        return Err("not a blob id".into());
    }
    if let Some(b) = kept(id) {
        return Ok(b);
    }
    match src.read(&format!("/r/git/blob/{id}"), &json!({}))? {
        (200, b) => match parts_of(&b) {
            Some(note) => Ok(keep(id, join_parts(src, &note)?)),
            None => Ok(keep(id, b)),
        },
        _ => Err("no arcade linked to this browser has that file now".into()),
    }
}

/// A big blob goes up in parts, one block each, under a small note: `{"arcade":"file","size","sha256","parts":[[blob
/// id, length],..]}` (Arcade V1 scripts/file-publish.py). Until every part is in, an arcade may hand over the note
/// instead of the blob. What the note says, when `b` is one.
fn parts_of(b: &[u8]) -> Option<(u64, String, Vec<(String, u64)>)> {
    if b.len() > 1 << 20 || !b.starts_with(b"{") {
        return None;
    }
    let v: Value = serde_json::from_slice(b).ok()?;
    if v["arcade"] != "file" {
        return None;
    }
    let parts = v["parts"].as_array()?.iter().map(|p| Some((p[0].as_str()?.to_string(), p[1].as_u64()?))).collect::<Option<Vec<_>>>()?;
    Some((v["size"].as_u64()?, v["sha256"].as_str()?.to_lowercase(), parts))
}

pub const LANDING: &str = "this release is still being written to the chain: try again in a few minutes";

/// The blob a parts note stands for: its parts fetched and joined, and checked against the note's size and SHA-256.
/// A part no arcade has yet means it is still being written.
fn join_parts(src: &dyn Source, (size, sha, parts): &(u64, String, Vec<(String, u64)>)) -> Result<Vec<u8>, String> {
    use sha2::Digest as _;
    if parts.is_empty() || parts.iter().map(|p| p.1).sum::<u64>() != *size || *size > 512 << 20 {
        return Err(BAD.into());
    }
    let mut out = Vec::with_capacity(*size as usize);
    for (id, n) in parts {
        if id.is_empty() || id.len() > 100 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(BAD.into());
        }
        let b = match src.read(&format!("/r/git/blob/{id}"), &json!({})) {
            Ok((200, b)) if parts_of(&b).is_none() => b,
            _ => return Err(LANDING.into()),
        };
        if b.len() as u64 != *n {
            return Err(LANDING.into());
        }
        out.extend_from_slice(&b);
    }
    if hex::encode(sha2::Sha256::digest(&out)) != *sha {
        return Err(format!("{BAD}: a file doesn't match its hash"));
    }
    Ok(out)
}

/// Fetches those of `ids` not kept yet, many at once; `left` hears how many are still to come. Those fetched are handed
/// back by id, so a repository bigger than KEEP isn't dropped while it is read. The first that can't be had ends it.
fn gather(src: &dyn Source, ids: impl IntoIterator<Item = String>, left: &dyn Fn(usize)) -> Result<HashMap<String, Bytes>, String> {
    let mut have = HashMap::new();
    let mut want: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for id in ids {
        if seen.insert(id.clone()) {
            match kept(&id) {
                Some(b) => drop(have.insert(id, b)),
                None => want.push(id),
            }
        }
    }
    while !want.is_empty() {
        left(want.len());
        let now: Vec<String> = want.iter().take(200).cloned().collect();
        let before = have.len();
        for (id, b) in now.iter().zip(src.small(&now)?) {
            if let Some(b) = b {
                let b = match parts_of(&b) {
                    Some(note) => join_parts(src, &note)?,
                    None => b,
                };
                have.insert(id.clone(), keep(id, b));
            }
        }
        if have.len() == before {
            // None of these come together (big ones, or the arcade has to find them first): each by itself, a few at a time.
            for few in now.chunks(AT_ONCE) {
                left(want.len() - (have.len() - before));
                let got: Vec<_> = std::thread::scope(|sc| few.iter().map(|id| sc.spawn(move || blob(src, id))).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap_or_else(|_| Err(BAD.into()))).collect());
                for (id, b) in few.iter().zip(got) {
                    have.insert(id.clone(), b?);
                }
            }
        }
        want.retain(|i| !have.contains_key(i));
    }
    Ok(have)
}

/// A blob an app asks for. With a manifest, its packs' indexes are fetched too: the app will want them all next.
pub fn blob_for_app(src: &dyn Source, id: &str) -> Result<Bytes, String> {
    let b = blob(src, id)?;
    if b.len() < 4 << 20 && b.starts_with(b"{") {
        if let Ok(m) = serde_json::from_slice::<Value>(&b) {
            if m["git"] == "manifest" {
                let _ = gather(src, m["packs"].as_array().into_iter().flatten().filter_map(|p| p["idx"].as_str().map(str::to_string)), &|_| {});
            }
        }
    }
    Ok(b)
}

struct Pack {
    idx: Bytes,
    id: String,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap()))
}

impl Pack {
    /// Where the object is in the pack (a version 2 index).
    fn find(&self, sha: &Sha) -> Option<usize> {
        let b = &self.idx[..];
        if be32(b, 0)? != 0xff74_4f63 || be32(b, 4)? != 2 {
            return None;
        }
        let fan = |i: usize| be32(b, 8 + i * 4).map(|n| n as usize);
        let n = fan(255)?;
        let mut lo = if sha[0] == 0 { 0 } else { fan(sha[0] as usize - 1)? };
        let mut hi = fan(sha[0] as usize)?;
        while lo < hi {
            let mid = (lo + hi) / 2;
            match b.get(1032 + mid * 20..1032 + mid * 20 + 20)?.cmp(&sha[..]) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    let off = be32(b, 1032 + n * 24 + mid * 4)?;
                    if off & 0x8000_0000 == 0 {
                        return Some(off as usize);
                    }
                    let at = 1032 + n * 28 + (off & 0x7fff_ffff) as usize * 8;
                    return Some((((be32(b, at)? as u64) << 32) | be32(b, at + 4)? as u64) as usize);
                }
            }
        }
        None
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Commit,
    Tree,
    Blob,
    Tag,
}

/// A repository opened: its branches and tags, and every object in its packs.
pub struct Repo<'a> {
    src: &'a dyn Source,
    pub head: String,
    pub refs: Vec<(String, String)>,
    packs: Vec<Pack>,
    /// Packs fetched for what is being read.
    held: Mutex<HashMap<String, Bytes>>,
}

const BAD: &str = "that repository's data is damaged";

impl<'a> Repo<'a> {
    pub fn open(src: &'a dyn Source, name: &str) -> Result<Repo<'a>, String> {
        let (code, body) = src.read("/r/git/repo", &json!({"name": name}))?;
        let v: Value = serde_json::from_slice(&body).map_err(|_| "a strange answer")?;
        if code != 200 || v["ok"] != true {
            return Err(v["error"].as_str().unwrap_or("no repository of that name").to_string());
        }
        let id = v["result"]["manifest"].as_str().ok_or("nothing has been pushed to that repository yet")?;
        let m: Value = serde_json::from_slice(&blob(src, id)?).map_err(|_| BAD)?;
        let list: Vec<(String, String)> = m["packs"].as_array().into_iter().flatten().filter_map(|p| Some((p["idx"].as_str()?.to_string(), p["pack"].as_str()?.to_string()))).collect();
        let idx = gather(src, list.iter().map(|p| p.0.clone()), &|_| {})?;
        let packs = list.into_iter().map(|(i, id)| Pack { idx: idx[&i].clone(), id }).collect();
        let mut refs: Vec<(String, String)> = m["refs"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
        refs.sort();
        Ok(Repo { src, head: m["head"].as_str().unwrap_or("").to_string(), refs, packs, held: Mutex::default() })
    }

    /// The commit a branch, tag or commit id names ("" for the main branch), as (its name here, its id).
    fn commit_of(&self, name: &str) -> Result<(String, Sha), String> {
        let by = |n: &str| self.refs.iter().find(|r| r.0 == n).cloned();
        let hit = if name.is_empty() {
            by(&self.head).or_else(|| self.refs.first().cloned())
        } else {
            by(name).or_else(|| by(&format!("refs/heads/{name}"))).or_else(|| by(&format!("refs/tags/{name}"))).or_else(|| sha_of(name).map(|_| (name.to_string(), name.to_string())))
        };
        let (n, id) = hit.ok_or("no branch of that name")?;
        let mut sha = sha_of(&id).ok_or(BAD)?;
        // (An annotated tag names its commit.)
        for _ in 0..5 {
            let (kind, body) = self.object(&sha)?;
            match kind {
                Kind::Commit => return Ok((n, sha)),
                Kind::Tag => sha = header(&body, "object").and_then(|h| sha_of(&h)).ok_or(BAD)?,
                _ => return Err("that isn't a commit".into()),
            }
        }
        Err(BAD.into())
    }

    fn place(&self, sha: &Sha) -> Option<(usize, usize)> {
        self.packs.iter().enumerate().find_map(|(i, p)| p.find(sha).map(|o| (i, o)))
    }

    /// The packs holding `shas`, fetched many at once.
    fn fetch(&self, shas: impl Iterator<Item = Sha>, left: &dyn Fn(usize)) -> Result<(), String> {
        let want: BTreeSet<usize> = shas.filter_map(|s| self.place(&s)).map(|p| p.0).collect();
        let want: Vec<String> = want.into_iter().map(|i| self.packs[i].id.clone()).filter(|i| !self.held.lock().unwrap().contains_key(i)).collect();
        let got = gather(self.src, want, left)?;
        self.held.lock().unwrap().extend(got);
        Ok(())
    }

    fn pack(&self, p: usize) -> Result<Bytes, String> {
        let id = &self.packs[p].id;
        if let Some(b) = self.held.lock().unwrap().get(id) {
            return Ok(b.clone());
        }
        let b = blob(self.src, id)?;
        self.held.lock().unwrap().insert(id.clone(), b.clone());
        Ok(b)
    }

    /// An object, checked against its id.
    fn object(&self, sha: &Sha) -> Result<(Kind, Vec<u8>), String> {
        let (kind, body) = self.unchecked(sha, 0)?;
        let name = match kind {
            Kind::Commit => "commit",
            Kind::Tree => "tree",
            Kind::Blob => "blob",
            Kind::Tag => "tag",
        };
        let mut h = Sha1::new();
        h.update(format!("{name} {}\0", body.len()));
        h.update(&body);
        if h.finalize()[..] != sha[..] {
            return Err(format!("{BAD}: an object doesn't match its hash"));
        }
        Ok((kind, body))
    }

    fn unchecked(&self, sha: &Sha, deep: usize) -> Result<(Kind, Vec<u8>), String> {
        let (p, off) = self.place(sha).ok_or("part of that repository isn't in its packs")?;
        self.at(p, off, deep)
    }

    /// The object at `off` of pack `p`, its deltas applied.
    fn at(&self, p: usize, mut off: usize, deep: usize) -> Result<(Kind, Vec<u8>), String> {
        let pack = self.pack(p)?;
        let mut deltas: Vec<Vec<u8>> = Vec::new();
        let (kind, mut body) = loop {
            // (git makes chains of 50 at most by default, 4095 at the very most.)
            if deltas.len() > 4096 || deltas.iter().map(Vec::len).sum::<usize>() > MAX_OBJECT {
                return Err(BAD.into());
            }
            let mut i = off;
            let mut next = || {
                let b = pack.get(i).copied().ok_or(BAD);
                i += 1;
                b
            };
            let mut c = next()?;
            let kind = (c >> 4) & 7;
            while c & 0x80 != 0 {
                c = next()?;
            }
            // A delta's base: an earlier place in this pack, or an object by its id.
            let mut base = None;
            if kind == 6 {
                let mut c = next()?;
                let mut n = (c & 0x7f) as usize;
                while c & 0x80 != 0 {
                    c = next()?;
                    n = (n + 1).checked_mul(128).ok_or(BAD)? | (c & 0x7f) as usize;
                }
                base = Some(Ok(off.checked_sub(n).filter(|_| n > 0).ok_or(BAD)?));
            } else if kind == 7 {
                let s: Sha = pack.get(i..i + 20).ok_or(BAD)?.try_into().unwrap();
                i += 20;
                base = Some(Err(s));
            }
            let data = unzip(ZlibDecoder::new(pack.get(i..).ok_or(BAD)?), MAX_OBJECT)?;
            match (base, kind) {
                (None, 1) => break (Kind::Commit, data),
                (None, 2) => break (Kind::Tree, data),
                (None, 3) => break (Kind::Blob, data),
                (None, 4) => break (Kind::Tag, data),
                (Some(Ok(o)), _) => {
                    deltas.push(data);
                    off = o;
                }
                (Some(Err(s)), _) => {
                    deltas.push(data);
                    // (In this pack, or a thin one's base in another.)
                    match self.packs[p].find(&s) {
                        Some(o) => off = o,
                        None if deep > 64 => return Err(BAD.into()),
                        None => break self.unchecked(&s, deep + 1)?,
                    }
                }
                _ => return Err(BAD.into()),
            }
        };
        while let Some(d) = deltas.pop() {
            body = patch(&body, &d).ok_or(BAD)?;
        }
        Ok((kind, body))
    }

    fn tree(&self, sha: &Sha) -> Result<Vec<Entry>, String> {
        match self.object(sha)? {
            (Kind::Tree, b) => entries(&b).ok_or_else(|| BAD.into()),
            _ => Err(BAD.into()),
        }
    }

    fn root(&self, commit: &Sha) -> Result<Sha, String> {
        header(&self.object(commit)?.1, "tree").and_then(|h| sha_of(&h)).ok_or_else(|| BAD.into())
    }

    /// What `path` is in `commit`.
    fn walk(&self, commit: &Sha, path: &str) -> Result<Entry, String> {
        let mut e = Entry { mode: DIR, name: String::new(), sha: self.root(commit)? };
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if e.mode != DIR {
                return Err("no such file".into());
            }
            e = self.tree(&e.sha)?.into_iter().find(|x| x.name == part).ok_or("no such file")?;
        }
        Ok(e)
    }

    /// What the page shows of a folder (or file): the branch's last commit, the branches and tags, what is in the folder.
    pub fn folder(&self, name: &str, path: &str) -> Result<Value, String> {
        let (r, sha) = self.commit_of(name)?;
        let e = self.walk(&sha, path)?;
        let list = if e.mode == DIR { self.tree(&e.sha)? } else { Vec::new() };
        let text = String::from_utf8_lossy(&self.object(&sha)?.1).into_owned();
        let (head, message) = text.split_once("\n\n").unwrap_or((&text, ""));
        // "author Name <address> time zone": the address is left out.
        let mut by = head.lines().find_map(|l| l.strip_prefix("author ")).unwrap_or("").rsplitn(3, ' ');
        let (_, time) = (by.next(), by.next().and_then(|t| t.parse::<u64>().ok()));
        let who = by.next().unwrap_or("").split('<').next().unwrap_or("").trim().to_string();
        Ok(json!({"ref": r, "head": self.head, "refs": self.refs.iter().map(|r| &r.0).collect::<Vec<_>>(), "dir": e.mode == DIR,
                  "commit": {"id": hex::encode(sha), "message": message.lines().next().unwrap_or(""), "by": who, "time": time},
                  "entries": list.iter().map(|e| json!({"name": e.name, "kind": e.what()})).collect::<Vec<_>>()}))
    }

    pub fn file(&self, name: &str, path: &str) -> Result<Vec<u8>, String> {
        let e = self.walk(&self.commit_of(name)?.1, path)?;
        if matches!(e.mode, DIR | MODULE) {
            return Err("that is a folder".into());
        }
        Ok(self.object(&e.sha)?.1)
    }

    /// Every file of a branch as a ZIP, in one folder named `top`. `step(files done, files, packs still to come)`.
    pub fn zip(&self, name: &str, top: &str, step: &dyn Fn(usize, usize, usize)) -> Result<Vec<u8>, String> {
        let commit = self.commit_of(name)?.1;
        let mut files: Vec<(String, u32, Sha)> = Vec::new();
        let mut level = vec![(String::new(), self.root(&commit)?)];
        while !level.is_empty() {
            self.fetch(level.iter().map(|l| l.1), &|n| step(0, 0, n))?;
            let mut below = Vec::new();
            for (at, sha) in &level {
                for e in self.tree(sha)? {
                    // A name that would land outside the folder it is unpacked in.
                    if !safe(&e.name) {
                        return Err(format!("that repository has a file with an unsafe name ({:?}), so no ZIP was made", e.name));
                    }
                    let path = format!("{at}{}", e.name);
                    if e.mode == DIR {
                        below.push((path + "/", e.sha));
                    } else if e.mode != MODULE {
                        files.push((path, e.mode, e.sha));
                    }
                }
                if files.len() + below.len() > 60_000 {
                    return Err("that repository has too many files for a ZIP here".into());
                }
            }
            // (A path of 4,000 letters is longer than any system takes.)
            if below.iter().any(|b| b.0.len() > 4000) {
                return Err(BAD.into());
            }
            level = below;
        }
        self.fetch(files.iter().map(|f| f.2), &|n| step(0, files.len(), n))?;
        let mut z = Zip::default();
        let mut total = 0;
        for (i, (path, mode, sha)) in files.iter().enumerate() {
            let b = self.object(sha)?.1;
            total += b.len();
            if total > MAX_ZIP {
                return Err("that repository is too big for a ZIP here".into());
            }
            z.add(&format!("{top}/{path}"), *mode, &b)?;
            step(i + 1, files.len(), 0);
        }
        Ok(z.end())
    }
}

const DIR: u32 = 0o40000;
const LINK: u32 = 0o120000;
const MODULE: u32 = 0o160000;

struct Entry {
    mode: u32,
    name: String,
    sha: Sha,
}

impl Entry {
    fn what(&self) -> &'static str {
        match self.mode {
            DIR => "dir",
            LINK => "link",
            MODULE => "module",
            _ => "file",
        }
    }
}

fn safe(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0']) && !name.eq_ignore_ascii_case(".git")
}

fn entries(mut b: &[u8]) -> Option<Vec<Entry>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let sp = b.iter().position(|c| *c == b' ')?;
        let nul = b.iter().position(|c| *c == 0).filter(|n| *n > sp)?;
        out.push(Entry {
            mode: u32::from_str_radix(std::str::from_utf8(&b[..sp]).ok()?, 8).ok()?,
            name: String::from_utf8_lossy(&b[sp + 1..nul]).into_owned(),
            sha: b.get(nul + 1..nul + 21)?.try_into().ok()?,
        });
        b = &b[nul + 21..];
    }
    Some(out)
}

fn sha_of(h: &str) -> Option<Sha> {
    hex::decode(h).ok()?.try_into().ok()
}

fn header(b: &[u8], name: &str) -> Option<String> {
    let t = String::from_utf8_lossy(b);
    let found = t.lines().take_while(|l| !l.is_empty()).find_map(|l| l.strip_prefix(name)?.strip_prefix(' ').map(str::to_string));
    found
}

/// A git delta applied to its base.
fn patch(base: &[u8], d: &[u8]) -> Option<Vec<u8>> {
    let mut i = 0;
    let num = |i: &mut usize| {
        let (mut n, mut s) = (0usize, 0u32);
        loop {
            let c = *d.get(*i)?;
            *i += 1;
            n |= ((c & 0x7f) as usize).checked_shl(s)?;
            s += 7;
            if c & 0x80 == 0 {
                return Some(n);
            }
        }
    };
    if num(&mut i)? != base.len() {
        return None;
    }
    let want = num(&mut i).filter(|n| *n <= MAX_OBJECT)?;
    let mut out = Vec::with_capacity(want);
    while i < d.len() {
        let c = d[i];
        i += 1;
        if c & 0x80 != 0 {
            let mut v = [0u8; 7];
            for (k, x) in v.iter_mut().enumerate() {
                if c & (1 << k) != 0 {
                    *x = *d.get(i)?;
                    i += 1;
                }
            }
            let off = u32::from_le_bytes([v[0], v[1], v[2], v[3]]) as usize;
            let len = match u32::from_le_bytes([v[4], v[5], v[6], 0]) as usize {
                0 => 0x10000,
                n => n,
            };
            out.extend_from_slice(base.get(off..off + len)?);
        } else {
            let n = c as usize;
            out.extend_from_slice(d.get(i..i + n).filter(|_| n > 0)?);
            i += n;
        }
        if out.len() > want {
            return None;
        }
    }
    (out.len() == want).then_some(out)
}

/// A ZIP written file by file (under 65,536 files and 4 GB, which the callers keep to).
#[derive(Default)]
struct Zip {
    out: Vec<u8>,
    dir: Vec<u8>,
    n: u16,
}

impl Zip {
    fn add(&mut self, path: &str, mode: u32, data: &[u8]) -> Result<(), String> {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let packed = unzip(DeflateEncoder::new(data, flate2::Compression::default()), MAX_ZIP)?;
        let (how, body) = if packed.len() < data.len() { (8u16, &packed[..]) } else { (0, data) };
        let at = self.out.len() as u32;
        // Needs 2.0; names in UTF-8; dated 1980-01-01 (git keeps no file times).
        let mut h = Vec::new();
        for v in [20u16, 0x800, how, 0, 0x21] {
            h.extend(v.to_le_bytes());
        }
        for v in [crc.sum(), body.len() as u32, data.len() as u32] {
            h.extend(v.to_le_bytes());
        }
        h.extend((path.len() as u16).to_le_bytes());
        h.extend([0, 0]);
        self.out.extend(b"PK\x03\x04");
        self.out.extend(&h);
        self.out.extend(path.as_bytes());
        self.out.extend(body);
        // (Made on Unix, so a script stays runnable and a link a link.)
        self.dir.extend(b"PK\x01\x02\x14\x03");
        self.dir.extend(&h);
        self.dir.extend([0; 6]);
        self.dir.extend((if mode == LINK { 0o120777 } else { mode } << 16).to_le_bytes());
        self.dir.extend(at.to_le_bytes());
        self.dir.extend(path.as_bytes());
        self.n += 1;
        Ok(())
    }

    fn end(mut self) -> Vec<u8> {
        let (at, len) = (self.out.len() as u32, self.dir.len() as u32);
        self.out.extend(&self.dir);
        self.out.extend(b"PK\x05\x06\0\0\0\0");
        self.out.extend(self.n.to_le_bytes());
        self.out.extend(self.n.to_le_bytes());
        self.out.extend(len.to_le_bytes());
        self.out.extend(at.to_le_bytes());
        self.out.extend([0, 0]);
        self.out
    }
}

/// How far the ZIPs being made are, by the page's own name for each.
static STEPS: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);

fn set_step(job: &str, v: Option<Value>) {
    let mut g = STEPS.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    match v {
        Some(v) => m.insert(job.to_string(), v),
        None => m.remove(job),
    };
}

pub enum Answer {
    Json(Value),
    Bytes(Vec<u8>),
}

/// What our Code pages ask: `folder`, `file`, `zip` (bytes) and `step` (how far a ZIP is).
pub fn page(src: &dyn Source, q: &Value) -> Result<Answer, String> {
    let s = |k: &str| q[k].as_str().unwrap_or("");
    let (repo, name, path, job) = (s("repo"), s("ref"), s("path"), s("job"));
    Ok(match s("op") {
        "folder" => Answer::Json(Repo::open(src, repo)?.folder(name, path)?),
        "file" => Answer::Bytes(Repo::open(src, repo)?.file(name, path)?),
        "zip" => {
            let top: String = repo.rsplit('/').next().unwrap_or("").chars().map(|c| if c.is_ascii_alphanumeric() || "-_".contains(c) { c } else { '_' }).collect();
            let r = Repo::open(src, repo).and_then(|r| r.zip(name, &top, &|done, files, packs| set_step(job, Some(json!({"done": done, "files": files, "packs": packs})))));
            set_step(job, None);
            Answer::Bytes(r?)
        }
        "step" => Answer::Json(STEPS.lock().unwrap().as_ref().and_then(|m| m.get(job).cloned()).unwrap_or(Value::Null)),
        _ => return Err("no such question".into()),
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The code as this computer's own arcade serves it over HTTP: for trying the pages before the arcades on the mesh
    /// answer `git` (tests only; the browser itself never reads an arcade this way).
    pub struct Local;

    impl Source for Local {
        fn read(&self, path: &str, query: &Value) -> Result<(u16, Vec<u8>), String> {
            use std::io::Write;
            let q: Vec<String> = query.as_object().into_iter().flatten().filter_map(|(k, v)| v.as_str().map(|v| format!("{k}={}", urlencoding::encode(v)))).collect();
            let mut s = std::net::TcpStream::connect("127.0.0.1:8420").map_err(|e| e.to_string())?;
            write!(s, "GET {path}?{} HTTP/1.1\r\nHost: 127.0.0.1:8420\r\nConnection: close\r\n\r\n", q.join("&")).map_err(|e| e.to_string())?;
            let mut b = Vec::new();
            s.read_to_end(&mut b).map_err(|e| e.to_string())?;
            let at = b.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no answer")?;
            let head = String::from_utf8_lossy(&b[..at]).to_lowercase();
            let mut body = b[at + 4..].to_vec();
            if head.contains("content-encoding: gzip") {
                body = unzip(GzDecoder::new(&body[..]), MAX_BLOB)?;
            }
            Ok((head[9..12].parse().unwrap(), body))
        }
        fn small(&self, ids: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
            Ok(ids.iter().map(|i| self.read(&format!("/r/git/blob/{i}"), &json!({})).ok().filter(|r| r.0 == 200 && r.1.len() <= 512 << 10).map(|r| r.1)).collect())
        }
    }

    #[test]
    fn a_delta_applies_and_a_bad_one_does_not() {
        // "hello world": copy "hello ", insert "git", copy "world" from 6.
        let d = [11, 14, 0x90, 6, 3, b'g', b'i', b't', 0x91, 6, 5];
        assert_eq!(patch(b"hello world", &d).unwrap(), b"hello gitworld");
        assert!(patch(b"hello worl", &d).is_none(), "another base");
        assert!(patch(b"hello world", &[11, 14, 0x91, 200, 6]).is_none(), "past the end");
        assert!(patch(b"hello world", &d[..9]).is_none(), "cut short");
    }

    /// An arcade that has only some parts of a big blob, as while a release is still landing.
    struct Parts(HashMap<String, Vec<u8>>);
    impl Source for Parts {
        fn read(&self, path: &str, _: &Value) -> Result<(u16, Vec<u8>), String> {
            let id = path.rsplit('/').next().unwrap_or("");
            Ok(self.0.get(id).map(|b| (200, b.clone())).unwrap_or((404, Vec::new())))
        }
        fn small(&self, ids: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
            Ok(ids.iter().map(|i| self.0.get(i).cloned()).collect())
        }
    }

    #[test]
    fn a_big_blob_in_parts_is_joined_or_said_to_be_landing() {
        use sha2::Digest as _;
        let (a, b) = (vec![7u8; 3000], vec![9u8; 1234]);
        let whole = [a.clone(), b.clone()].concat();
        let note = |sha: &str| json!({"arcade": "file", "name": "p.pack", "size": whole.len(), "sha256": sha, "parts": [["aa11", a.len()], ["bb22", b.len()]]}).to_string().into_bytes();
        let sha = hex::encode(sha2::Sha256::digest(&whole));
        let mut m = HashMap::from([("partsnoteone".to_string(), note(&sha)), ("aa11".to_string(), a.clone())]);
        // One part not in yet: it says so, instead of "damaged".
        assert_eq!(blob(&Parts(m.clone()), "partsnoteone").unwrap_err(), LANDING);
        assert_eq!(gather(&Parts(m.clone()), ["partsnoteone".to_string()], &|_| {}).unwrap_err(), LANDING);
        // All in: joined, and checked.
        m.insert("bb22".into(), b.clone());
        assert_eq!(*blob(&Parts(m.clone()), "partsnoteone").unwrap(), whole);
        m.insert("partsnotetwo".into(), note(&"00".repeat(32)));
        assert!(blob(&Parts(m.clone()), "partsnotetwo").unwrap_err().contains("hash"));
        // A blob that merely looks like JSON is itself.
        m.insert("partsjsonblob".into(), b"{\"git\":\"manifest\"}".to_vec());
        assert_eq!(*blob(&Parts(m), "partsjsonblob").unwrap(), b"{\"git\":\"manifest\"}".to_vec());
    }

    #[test]
    fn blobs_are_split_by_their_sizes() {
        let g = split(&json!([2, null, 0, 3]), b"abcde", 4).unwrap();
        assert_eq!(g, vec![Some(b"ab".to_vec()), None, Some(vec![]), Some(b"cde".to_vec())]);
        assert!(split(&json!([2, 9]), b"abcde", 2).is_err(), "more than was sent");
        assert!(split(&json!([2]), b"ab", 2).is_err(), "one missing");
    }

    #[test]
    fn a_zip_lists_its_files_and_unsafe_names_are_known() {
        let mut z = Zip::default();
        z.add("r/a.txt", 0o100644, &[b'a'; 1000]).unwrap();
        z.add("r/b.sh", 0o100755, b"x").unwrap();
        let b = z.end();
        assert!(b.starts_with(b"PK\x03\x04") && b.len() < 400);
        assert_eq!(b[b.len() - 12..b.len() - 10], [2, 0]);
        assert!(safe("a.txt") && safe("..a") && !safe("..") && !safe("a/b") && !safe("..\\x") && !safe(".GIT"));
    }
}
