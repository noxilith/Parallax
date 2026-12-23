//! The Store's cache on disk (docs/STORE.md section 7): `~/.cache/parallax/store/`, private (folders 0700, files
//! 0600), everything in it can be made again. Indexes with a detail file beside them, the curated list, pictures,
//! a small state file; expiry by age with the time passed in, so tests need no clock.

use std::collections::HashMap;
use std::fs;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::model::{Detail, Entry, Source};

pub const TTL_DEBIAN_RAW: u64 = 7 * 86_400;
pub const TTL_CURATED: u64 = 6 * 3_600;
pub const TTL_SIZES: u64 = 24 * 3_600;
pub const TTL_PICTURES: u64 = 14 * 86_400;
/// the least time between two refreshes started by the open window
pub const MIN_REFRESH: u64 = 3_600;
pub const MAX_PICTURE_BYTES: u64 = 250 * 1024 * 1024;
/// an index or detail file bigger than this is not read
const MAX_INDEX: u64 = 200 * 1024 * 1024;

pub fn now_secs() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// is something made at `made` (unix seconds) still good at `now` for `ttl` seconds
pub fn fresh(made: u64, ttl: u64, now: u64) -> bool { made <= now && now - made < ttl }

#[derive(Clone, Debug)]
pub struct Paths { pub root: PathBuf }

impl Paths {
    /// `$XDG_CACHE_HOME/parallax/store`, else `~/.cache/parallax/store`
    pub fn default_root() -> PathBuf {
        let base = std::env::var_os("XDG_CACHE_HOME").filter(|s| !s.is_empty()).map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"));
        base.join("parallax/store")
    }
    pub fn new(root: PathBuf) -> Paths { Paths { root } }
    fn tag(s: Source) -> &'static str { match s { Source::Deb => "debian", Source::Flatpak => "flatpak" } }
    pub fn index(&self, s: Source) -> PathBuf { self.root.join(format!("{}.index.json", Self::tag(s))) }
    pub fn detail(&self, s: Source) -> PathBuf { self.root.join(format!("{}.detail.jsonl", Self::tag(s))) }
    /// the downloaded DEP-11 file of one archive component (main, contrib, non-free)
    pub fn debian_raw(&self, component: &str) -> PathBuf { self.root.join(format!("debian-dep11-{component}.yml.gz")) }
    pub fn curated_dir(&self) -> PathBuf { self.root.join("curated") }
    pub fn sizes(&self) -> PathBuf { self.root.join("sizes.json") }
    pub fn state(&self) -> PathBuf { self.root.join("state.json") }
    pub fn icons(&self, s: Source) -> PathBuf { self.root.join("icons").join(Self::tag(s)) }
    pub fn shots(&self) -> PathBuf { self.root.join("shots") }
}

/// a folder made private (0700), with its parents
pub fn private_dir(p: &Path) -> std::io::Result<()> {
    if p.is_dir() { return Ok(()); }
    fs::DirBuilder::new().recursive(true).mode(0o700).create(p)
}

/// a file written private (0600) in one piece: to a temporary name, then renamed over
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() { private_dir(d)?; }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(data)?;
    }
    fs::rename(&tmp, path)
}

pub fn mtime_secs(p: &Path) -> Option<u64> { fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs()) }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IndexMeta {
    /// the language the texts were taken in
    pub lang: String,
    /// when it was built (unix seconds)
    pub built: u64,
    /// what it was built from (a file's mtime and size), to know when the source changed
    pub stamp: String,
    pub count: usize,
}

#[derive(Serialize, Deserialize)]
struct IndexFile { meta: IndexMeta, entries: Vec<Entry> }

pub fn write_index(paths: &Paths, s: Source, meta: &IndexMeta, entries: &[Entry]) -> std::io::Result<()> {
    #[derive(Serialize)]
    struct Out<'a> { meta: &'a IndexMeta, entries: &'a [Entry] }
    let data = serde_json::to_vec(&Out { meta, entries }).map_err(std::io::Error::other)?;
    write_private(&paths.index(s), &data)
}

/// the index and its meta; a file that does not parse is deleted (it is made again) and `None` returned
pub fn read_index(paths: &Paths, s: Source) -> Option<(IndexMeta, Vec<Entry>)> {
    let p = paths.index(s);
    let len = fs::metadata(&p).ok()?.len();
    if len > MAX_INDEX { let _ = fs::remove_file(&p); return None; }
    let bytes = fs::read(&p).ok()?;
    match serde_json::from_slice::<IndexFile>(&bytes) {
        Ok(f) => Some((f.meta, f.entries)),
        Err(_) => { let _ = fs::remove_file(&p); None }
    }
}

pub fn read_meta(paths: &Paths, s: Source) -> Option<IndexMeta> { read_index(paths, s).map(|x| x.0) }

/// the detail file being written: one JSON line per app
pub struct DetailWriter { w: BufWriter<fs::File>, off: u64, path: PathBuf, tmp: PathBuf }

impl DetailWriter {
    pub fn create(paths: &Paths, s: Source) -> std::io::Result<DetailWriter> {
        let path = paths.detail(s);
        if let Some(d) = path.parent() { private_dir(d)?; }
        let tmp = path.with_extension(format!("tmp{}", std::process::id()));
        let f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        Ok(DetailWriter { w: BufWriter::new(f), off: 0, path, tmp })
    }
    /// writes one app's detail; where it is
    pub fn push(&mut self, d: &Detail) -> std::io::Result<(u64, u32)> {
        let mut line = serde_json::to_vec(d).map_err(std::io::Error::other)?;
        line.push(b'\n');
        let at = (self.off, line.len() as u32);
        self.w.write_all(&line)?;
        self.off += line.len() as u64;
        Ok(at)
    }
    pub fn finish(mut self) -> std::io::Result<()> { self.w.flush()?; drop(self.w); fs::rename(&self.tmp, &self.path) }
    pub fn abandon(self) { let _ = fs::remove_file(&self.tmp); }
}

/// one app's detail, from where the index says it is
pub fn read_detail(paths: &Paths, e: &Entry) -> Option<Detail> {
    if e.detail_len == 0 || e.detail_len > (4 << 20) { return None; }
    let mut f = fs::File::open(paths.detail(e.source())).ok()?;
    f.seek(SeekFrom::Start(e.detail_off)).ok()?;
    let mut buf = vec![0u8; e.detail_len as usize];
    f.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

/// when each source was last refreshed and how it went, and the highest curated serial accepted
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub refreshed: HashMap<String, u64>,
    #[serde(default)]
    pub errors: HashMap<String, String>,
    #[serde(default)]
    pub curated_serial: u64,
    #[serde(default)]
    pub curated_checked: u64,
    #[serde(default)]
    pub last_attempt: u64,
}

impl State {
    pub fn load(paths: &Paths) -> State { fs::read(paths.state()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    pub fn save(&self, paths: &Paths) { if let Ok(b) = serde_json::to_vec(self) { let _ = write_private(&paths.state(), &b); } }
}

/// pictures not used for `max_age` seconds are deleted, then the oldest until the folder is within `max_bytes`.
/// Returns how many files went.
pub fn prune_pictures(dir: &Path, max_bytes: u64, max_age: u64, now: u64) -> usize {
    let mut files: Vec<(u64, u64, PathBuf)> = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() { todo.push(p); } else if m.is_file() {
                let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                files.push((t, m.len(), p));
            }
        }
    }
    let mut removed = 0;
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (t, len, p) in &files {
        let old = now.saturating_sub(*t) >= max_age;
        if old || total > max_bytes {
            if fs::remove_file(p).is_ok() { removed += 1; total = total.saturating_sub(*len); }
        }
    }
    removed
}

/// how big the cache is, in bytes
pub fn size_of(dir: &Path) -> u64 {
    let mut total = 0;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() { if let Ok(m) = e.metadata() { if m.is_dir() { todo.push(e.path()); } else { total += m.len(); } } }
    }
    total
}

/// the whole cache deleted (the folder itself stays)
pub fn clear(paths: &Paths) {
    if let Ok(rd) = fs::read_dir(&paths.root) { for e in rd.flatten() { let p = e.path(); if p.is_dir() { let _ = fs::remove_dir_all(&p); } else { let _ = fs::remove_file(&p); } } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tmp(tag: &str) -> Paths {
        let d = std::env::temp_dir().join(format!("parallax-store-cache-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        Paths::new(d)
    }

    #[test]
    fn expiry() {
        assert!(fresh(1000, 600, 1500));
        assert!(!fresh(1000, 600, 1600));
        assert!(!fresh(1000, 600, 5000));
        assert!(!fresh(2000, 600, 1000), "a time in the future is not trusted");
        assert!(fresh(0, TTL_DEBIAN_RAW, TTL_DEBIAN_RAW - 1));
        assert!(!fresh(0, TTL_DEBIAN_RAW, TTL_DEBIAN_RAW));
    }

    #[test]
    fn files_and_folders_are_private() {
        let p = tmp("private");
        write_private(&p.state(), b"{}").unwrap();
        assert_eq!(fs::metadata(&p.root).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(p.state()).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = fs::remove_dir_all(&p.root);
    }

    fn entry(id: &str) -> Entry { Entry { source: Some(Source::Flatpak), id: id.into(), pkg: id.into(), name: id.into(), ..Default::default() } }

    #[test]
    fn an_index_and_its_details_round_trip() {
        let p = tmp("index");
        let mut w = DetailWriter::create(&p, Source::Flatpak).unwrap();
        let mut entries = Vec::new();
        for i in 0..3 {
            let d = Detail { description: format!("description {i} with ünïcode and \"quotes\"\nand a newline"), ..Default::default() };
            let (off, len) = w.push(&d).unwrap();
            entries.push(Entry { detail_off: off, detail_len: len, ..entry(&format!("org.a.App{i}")) });
        }
        w.finish().unwrap();
        let meta = IndexMeta { lang: "de".into(), built: 5, stamp: "x:1".into(), count: 3 };
        write_index(&p, Source::Flatpak, &meta, &entries).unwrap();
        let (m, back) = read_index(&p, Source::Flatpak).unwrap();
        assert_eq!(m, meta);
        assert_eq!(back, entries);
        for (i, e) in back.iter().enumerate() { assert!(read_detail(&p, e).unwrap().description.starts_with(&format!("description {i} with"))); }
        assert_eq!(read_detail(&p, &Entry { detail_len: 0, ..back[0].clone() }), None);
        assert_eq!(read_detail(&p, &Entry { detail_off: 999_999, ..back[0].clone() }), None);
        let _ = fs::remove_dir_all(&p.root);
    }

    #[test]
    fn a_damaged_index_is_deleted_not_trusted() {
        let p = tmp("damaged");
        write_private(&p.index(Source::Deb), b"{ not json").unwrap();
        assert!(read_index(&p, Source::Deb).is_none());
        assert!(!p.index(Source::Deb).exists());
        assert!(read_index(&p, Source::Deb).is_none());
        let _ = fs::remove_dir_all(&p.root);
    }

    #[test]
    fn the_state_survives_and_defaults() {
        let p = tmp("state");
        assert_eq!(State::load(&p), State::default());
        let mut s = State::default();
        s.refreshed.insert("flatpak".into(), 7);
        s.curated_serial = 3;
        s.save(&p);
        assert_eq!(State::load(&p), s);
        write_private(&p.state(), b"junk").unwrap();
        assert_eq!(State::load(&p), State::default());
        let _ = fs::remove_dir_all(&p.root);
    }

    #[test]
    fn pictures_expire_and_the_folder_is_kept_within_its_size() {
        let p = tmp("pics");
        let dir = p.shots();
        private_dir(&dir).unwrap();
        let mk = |name: &str, len: usize, age: u64| {
            let f = dir.join(name);
            fs::write(&f, vec![0u8; len]).unwrap();
            let t = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            fs::OpenOptions::new().write(true).open(&f).unwrap().set_modified(t).unwrap();
        };
        let now = now_secs();
        mk("old", 100, 20 * 86_400);
        mk("a", 400, 3 * 86_400);
        mk("b", 400, 2 * 86_400);
        mk("c", 400, 86_400);
        // too old: one goes; then 1200 bytes against a limit of 900: the oldest of what is left goes
        let n = prune_pictures(&dir, 900, TTL_PICTURES, now);
        assert_eq!(n, 2);
        assert!(!dir.join("old").exists() && !dir.join("a").exists());
        assert!(dir.join("b").exists() && dir.join("c").exists());
        assert_eq!(size_of(&p.root), 800);
        clear(&p);
        assert_eq!(size_of(&p.root), 0);
        let _ = fs::remove_dir_all(&p.root);
    }
}
