//! Turning the downloaded catalogues into the Store's indexes, and fetching them (docs/STORE.md sections 5 and 7).
//! `build_*` read a stream and write an index plus its detail file; `refresh` decides what is stale and does what
//! is needed, through a `Runner`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::cache::{self, now_secs, DetailWriter, IndexMeta, Paths, State};
use super::curated;
use super::debian;
use super::fetch;
use super::flathub;
use super::model::{Entry, Source};
use super::run::{args, Runner};

/// what a file was when an index was built from it
pub fn stamp_of(p: &Path) -> String {
    match std::fs::metadata(p) { Ok(m) => format!("{}:{}", cache::mtime_secs(p).unwrap_or(0), m.len()), Err(_) => String::new() }
}

/// flatpak's own copy of Flathub's appstream, for the user installation
pub fn flatpak_appstream_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME").filter(|s| !s.is_empty()).map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    base.join("flatpak/appstream/flathub").join(fetch::arch_names().1).join("active")
}

/// a gzip file as a stream of its text (`gzip -dc`); the child is waited for when the reader is dropped
pub struct GzStream { child: std::process::Child, out: Option<std::process::ChildStdout> }

impl GzStream {
    pub fn open(path: &Path) -> Result<GzStream, String> {
        if !path.is_file() { return Err(format!("{} is not there", path.display())); }
        let mut child = Command::new("gzip").args(["-dc", "--"]).arg(path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("gzip: {e}"))?;
        let out = child.stdout.take();
        Ok(GzStream { child, out })
    }
}

impl Read for GzStream { fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { match &mut self.out { Some(o) => o.read(b), None => Ok(0) } } }
impl Drop for GzStream { fn drop(&mut self) { self.out = None; let _ = self.child.kill(); let _ = self.child.wait(); } }

fn finish_entries(paths: &Paths, s: Source, stamp: &str, lang: &str, mut entries: Vec<Entry>, w: DetailWriter) -> Result<usize, String> {
    w.finish().map_err(|e| e.to_string())?;
    // (the same app twice in a file: the first stays)
    let mut seen = std::collections::HashSet::new();
    entries.retain(|e| seen.insert(e.id.clone()));
    let meta = IndexMeta { lang: lang.to_string(), built: now_secs(), stamp: stamp.to_string(), count: entries.len() };
    cache::write_index(paths, s, &meta, &entries).map_err(|e| e.to_string())?;
    Ok(entries.len())
}

/// the Flathub index from a stream of appstream.xml
pub fn build_flathub_from<R: Read>(r: R, paths: &Paths, lang: &str, stamp: &str) -> Result<usize, String> {
    let mut w = DetailWriter::create(paths, Source::Flatpak).map_err(|e| e.to_string())?;
    let mut entries: Vec<Entry> = Vec::new();
    let mut err: Option<String> = None;
    flathub::parse(r, lang, &mut |mut e, d| {
        if err.is_some() { return; }
        match w.push(&d) { Ok((off, len)) => { e.detail_off = off; e.detail_len = len; entries.push(e); } Err(x) => err = Some(x.to_string()) }
    });
    if let Some(e) = err { w.abandon(); return Err(e); }
    if entries.is_empty() { w.abandon(); return Err("no apps were found in the Flathub file".into()); }
    finish_entries(paths, Source::Flatpak, stamp, lang, entries, w)
}

/// the Debian index from several streams of DEP-11 text (main, contrib, non-free)
pub fn build_debian_from<R: BufRead>(streams: Vec<R>, paths: &Paths, lang: &str, stamp: &str) -> Result<usize, String> {
    let mut w = DetailWriter::create(paths, Source::Deb).map_err(|e| e.to_string())?;
    let mut entries: Vec<Entry> = Vec::new();
    let mut err: Option<String> = None;
    for r in streams {
        debian::parse(r, lang, &mut |mut e, d| {
            if err.is_some() { return; }
            match w.push(&d) { Ok((off, len)) => { e.detail_off = off; e.detail_len = len; entries.push(e); } Err(x) => err = Some(x.to_string()) }
        });
    }
    if let Some(e) = err { w.abandon(); return Err(e); }
    if entries.is_empty() { w.abandon(); return Err("no apps were found in Debian's AppStream files".into()); }
    finish_entries(paths, Source::Deb, stamp, lang, entries, w)
}

/// the components of the Debian archive the Store reads app data from
pub const COMPONENTS: &[&str] = &["main", "contrib", "non-free"];

pub fn flathub_stale(paths: &Paths, appstream: &Path, lang: &str) -> bool {
    if !appstream.is_file() { return false; }
    match cache::read_meta(paths, Source::Flatpak) { Some(m) => m.stamp != stamp_of(appstream) || m.lang != lang, None => true }
}

fn debian_stamp(paths: &Paths) -> String { COMPONENTS.iter().map(|c| stamp_of(&paths.debian_raw(c))).collect::<Vec<_>>().join("|") }

pub fn debian_stale(paths: &Paths, lang: &str) -> bool {
    if !paths.debian_raw("main").is_file() { return false; }
    match cache::read_meta(paths, Source::Deb) { Some(m) => m.stamp != debian_stamp(paths) || m.lang != lang, None => true }
}

pub fn build_flathub(paths: &Paths, appstream: &Path, lang: &str) -> Result<usize, String> {
    build_flathub_from(GzStream::open(appstream)?, paths, lang, &stamp_of(appstream))
}

pub fn build_debian(paths: &Paths, lang: &str) -> Result<usize, String> {
    let mut streams = Vec::new();
    for c in COMPONENTS { let p = paths.debian_raw(c); if p.is_file() { streams.push(BufReader::new(GzStream::open(&p)?)); } }
    build_debian_from(streams, paths, lang, &debian_stamp(paths))
}

/// the Debian entries forge really offers, with its version; `None` (forge could not say): none, since an app that
/// cannot be installed must not be offered
pub fn offered(entries: Vec<Entry>, forge_all: Option<&HashMap<String, (String, bool)>>) -> Vec<Entry> {
    let Some(all) = forge_all else { return Vec::new() };
    entries.into_iter().filter_map(|mut e| { let (v, _) = all.get(&e.pkg)?; e.version = v.clone(); Some(e) }).collect()
}

/// everything `refresh` needs to know about this computer
#[derive(Clone, Debug)]
pub struct Ctx {
    pub paths: Paths,
    pub lang: String,
    pub parallax_keyring: PathBuf,
    pub debian_keyring: PathBuf,
    pub baseline_dir: PathBuf,
    /// where the curated list is served from (store_url), empty for nowhere
    pub store_url: String,
    pub deb_on: bool,
    pub flatpak_on: bool,
    /// may the network be asked (lookups are on, and this is not a first look at the cache)
    pub online: bool,
    pub force: bool,
    pub archive: Option<(String, String)>,
}

#[derive(Debug, Default, Clone)]
pub struct Report { pub did: Vec<String>, pub problems: Vec<String> }

/// the Debian files of one component, fetched and checked against the signed Release file
pub fn fetch_debian_component(r: &dyn Runner, ctx: &Ctx, base: &str, suite: &str, component: &str, release_text: &str) -> Result<(), String> {
    let (deb_arch, _) = fetch::arch_names();
    let rel = format!("{component}/dep11/Components-{deb_arch}.yml.gz");
    let (hash, size) = fetch::release_hash(release_text, &rel).ok_or_else(|| format!("the Release file does not list {rel}"))?;
    if size > 200 * 1024 * 1024 { return Err("the file is too big".into()); }
    let out = ctx.paths.debian_raw(component);
    let tmp = out.with_extension("check");
    fetch::download(r, &format!("{base}/dists/{suite}/{rel}"), &tmp, size + 1024, 600)?;
    let got = fetch::sha256(r, &tmp);
    match got {
        Ok(g) if g == hash => std::fs::rename(&tmp, &out).map_err(|e| e.to_string()),
        Ok(_) => { let _ = std::fs::remove_file(&tmp); Err(format!("{rel} does not match the signed Release file: not used")) }
        Err(e) => { let _ = std::fs::remove_file(&tmp); Err(e) }
    }
}

/// the signed Release text of the archive, or why not
pub fn fetch_release(r: &dyn Runner, ctx: &Ctx, base: &str, suite: &str) -> Result<String, String> {
    let dir = ctx.paths.root.join("release");
    cache::private_dir(&dir).map_err(|e| e.to_string())?;
    let (inr, plain) = (dir.join("InRelease"), dir.join("Release.verified"));
    fetch::download(r, &format!("{base}/dists/{suite}/InRelease"), &inr, 8 << 20, 120)?;
    let _ = std::fs::remove_file(&plain);
    let o = r.run("gpgv", &["--keyring".into(), ctx.debian_keyring.display().to_string(), "--output".into(), plain.display().to_string(), inr.display().to_string()])?;
    if !o.ok() { let _ = std::fs::remove_file(&inr); return Err(format!("the archive's Release file is not signed by its key ({})", o.stderr.lines().last().unwrap_or("gpgv failed").trim())); }
    std::fs::read_to_string(&plain).map_err(|e| e.to_string())
}

/// brings the catalogues up to date as far as `ctx` allows, and says what was done and what went wrong
pub fn refresh(r: &dyn Runner, ctx: &Ctx, say: &mut dyn FnMut(&str)) -> Report {
    let mut rep = Report::default();
    let now = now_secs();
    let mut state = State::load(&ctx.paths);
    // (the network is asked at most once an hour on its own; "Refresh now" is `force`)
    let online = ctx.online && (ctx.force || !cache::fresh(state.last_attempt, cache::MIN_REFRESH, now));
    state.last_attempt = now;
    let _ = cache::private_dir(&ctx.paths.root);

    if ctx.flatpak_on {
        let appstream = flatpak_appstream_dir().join("appstream.xml.gz");
        if online {
            say("Updating the Flathub catalogue");
            match r.run("flatpak", &args(&["update", "--user", "--appstream", "-y", "--noninteractive", "flathub"])) {
                Ok(o) if o.ok() => rep.did.push("flathub-appstream".into()),
                Ok(o) => rep.problems.push(format!("Flathub's catalogue could not be updated: {}", o.stderr.lines().last().unwrap_or("flatpak failed").trim())),
                Err(e) => rep.problems.push(format!("Flathub's catalogue could not be updated: {e}")),
            }
        }
        if ctx.force || flathub_stale(&ctx.paths, &appstream, &ctx.lang) {
            say("Reading the Flathub catalogue");
            match build_flathub(&ctx.paths, &appstream, &ctx.lang) {
                Ok(n) => { rep.did.push(format!("flatpak index: {n} apps")); state.refreshed.insert("flatpak".into(), now); state.errors.remove("flatpak"); }
                Err(e) => { rep.problems.push(format!("Flathub: {e}")); state.errors.insert("flatpak".into(), e); }
            }
        } else if !appstream.is_file() && cache::read_meta(&ctx.paths, Source::Flatpak).is_none() {
            rep.problems.push("There is no Flathub catalogue yet: set up Flathub in the Store's settings".into());
        }
    }

    if ctx.deb_on {
        let raw_old = !ctx.paths.debian_raw("main").is_file() || !cache::fresh(cache::mtime_secs(&ctx.paths.debian_raw("main")).unwrap_or(0), cache::TTL_DEBIAN_RAW, now);
        if online && (raw_old || ctx.force) {
            match &ctx.archive {
                None => rep.problems.push("No https Debian archive is named in the sources: the Debian app list was not updated".into()),
                Some((base, suite)) => {
                    say("Updating Debian's app list");
                    match fetch_release(r, ctx, base, suite) {
                        Err(e) => rep.problems.push(e),
                        Ok(rel) => {
                            for c in COMPONENTS {
                                match fetch_debian_component(r, ctx, base, suite, c, &rel) {
                                    Ok(()) => rep.did.push(format!("debian {c}")),
                                    // (contrib and non-free may be missing from a mirror: only main is needed)
                                    Err(e) => { if *c == "main" { rep.problems.push(e); } }
                                }
                            }
                        }
                    }
                }
            }
        }
        if ctx.force || debian_stale(&ctx.paths, &ctx.lang) {
            say("Reading Debian's app list");
            match build_debian(&ctx.paths, &ctx.lang) {
                Ok(n) => { rep.did.push(format!("debian index: {n} apps")); state.refreshed.insert("debian".into(), now); state.errors.remove("debian"); }
                Err(e) => { rep.problems.push(format!("Debian: {e}")); state.errors.insert("debian".into(), e); }
            }
        }
    }

    // the curated list
    let cdir = ctx.paths.curated_dir();
    if online && !ctx.store_url.is_empty() && (ctx.force || !cache::fresh(state.curated_checked, cache::TTL_CURATED, now)) {
        say("Updating the featured list");
        let base = ctx.store_url.trim_end_matches('/');
        let res = (|| {
            fetch::download(r, &format!("{base}/store-curated.json"), &cdir.join("curated.json.new"), 600 * 1024, 60)?;
            fetch::download(r, &format!("{base}/store-curated.json.sig"), &cdir.join("curated.json.sig.new"), 64 * 1024, 60)?;
            curated::accept(r, &ctx.parallax_keyring, &cdir, state.curated_serial)
        })();
        state.curated_checked = now;
        match res {
            Ok(serial) => { state.curated_serial = serial; rep.did.push(format!("featured list {serial}")); }
            Err(e) => rep.problems.push(format!("The featured list was not updated: {e}")),
        }
    }
    state.save(&ctx.paths);
    rep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::run::{Fake, Out};
    use std::io::Cursor;

    const FH: &str = include_str!("../../testdata/store/flathub-appstream-sample.xml");
    const DEB: &str = include_str!("../../testdata/store/debian-dep11-sample.yml");
    const RELEASE: &str = include_str!("../../testdata/store/debian-release-sample.txt");

    fn tmp(tag: &str) -> Paths {
        let d = std::env::temp_dir().join(format!("parallax-store-build-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Paths::new(d)
    }

    #[test]
    fn the_flathub_index_is_built_and_found_again() {
        let p = tmp("fh");
        assert_eq!(build_flathub_from(FH.as_bytes(), &p, "en", "1:2").unwrap(), 4);
        let (meta, entries) = cache::read_index(&p, Source::Flatpak).unwrap();
        assert_eq!((meta.lang.as_str(), meta.stamp.as_str(), meta.count), ("en", "1:2", 4));
        let jan = entries.iter().find(|e| e.id == "ai.jan.Jan").unwrap();
        let d = cache::read_detail(&p, jan).unwrap();
        assert!(d.description.starts_with("Jan is an open source"));
        assert!(d.screenshots.len() >= 3);
        for e in &entries { assert!(cache::read_detail(&p, e).is_some(), "{}", e.id); }
        let _ = std::fs::remove_dir_all(&p.root);
    }

    #[test]
    fn the_debian_index_joins_the_components_and_forge_filters_it() {
        let p = tmp("deb");
        let n = build_debian_from(vec![DEB.as_bytes(), "---\nType: desktop-application\nID: steam.desktop\nPackage: steam-installer\nName:\n  C: Steam\n".as_bytes()], &p, "en", "s").unwrap();
        assert_eq!(n, 4);
        let (_, entries) = cache::read_index(&p, Source::Deb).unwrap();
        let mut forge: HashMap<String, (String, bool)> = HashMap::new();
        forge.insert("secrets".into(), ("12.0-2".into(), false));
        forge.insert("homebank".into(), ("5.9.2-1".into(), true));
        let shown = offered(entries.clone(), Some(&forge));
        let names: Vec<&str> = shown.iter().map(|e| e.pkg.as_str()).collect();
        assert_eq!(names, ["secrets", "homebank"], "only what forge offers");
        assert_eq!(shown[0].version, "12.0-2");
        assert!(offered(entries, None).is_empty());
        let _ = std::fs::remove_dir_all(&p.root);
    }

    #[test]
    fn an_empty_file_builds_nothing_and_leaves_the_old_index() {
        let p = tmp("empty");
        build_flathub_from(FH.as_bytes(), &p, "en", "a").unwrap();
        assert!(build_flathub_from("<components/>".as_bytes(), &p, "en", "b").is_err());
        assert_eq!(cache::read_meta(&p, Source::Flatpak).unwrap().stamp, "a");
        let _ = std::fs::remove_dir_all(&p.root);
    }

    #[test]
    fn staleness() {
        let p = tmp("stale");
        let f = p.root.join("appstream.xml.gz");
        cache::private_dir(&p.root).unwrap();
        assert!(!flathub_stale(&p, &f, "en"), "nothing to build from: not stale, just absent");
        std::fs::write(&f, b"x").unwrap();
        assert!(flathub_stale(&p, &f, "en"), "no index yet");
        build_flathub_from(FH.as_bytes(), &p, "en", &stamp_of(&f)).unwrap();
        assert!(!flathub_stale(&p, &f, "en"));
        assert!(flathub_stale(&p, &f, "de"), "another language");
        std::fs::write(&f, b"xy").unwrap();
        assert!(flathub_stale(&p, &f, "en"), "the source changed");
        let _ = std::fs::remove_dir_all(&p.root);
    }

    fn ctx(p: &Paths) -> Ctx {
        Ctx { paths: p.clone(), lang: "en".into(), parallax_keyring: p.root.join("k.gpg"), debian_keyring: p.root.join("d.gpg"), baseline_dir: p.root.join("base"), store_url: String::new(),
              deb_on: true, flatpak_on: false, online: true, force: false, archive: Some(("https://deb.debian.org/debian".into(), "trixie".into())) }
    }

    #[test]
    fn a_debian_file_must_match_the_signed_release() {
        let p = tmp("fetch");
        cache::private_dir(&p.root).unwrap();
        std::fs::write(p.root.join("d.gpg"), b"k").unwrap();
        let want = "782b0a6b58526790764605aabf84356d1cfa7fda562d1b154ccb8998da73a9a2";
        let run = |sha: &'static str| Fake(move |prog: &str, a: &[String]| {
            match prog {
                "curl" => { let o = a.iter().position(|x| x == "--output").map(|i| a[i + 1].clone()).unwrap(); std::fs::write(o, b"gz data").unwrap(); Ok(Out::default()) }
                "sha256sum" => Ok(Out { code: 0, stdout: format!("{sha}  f\n"), stderr: String::new() }),
                _ => Err(format!("unexpected {prog}")),
            }
        });
        let c = ctx(&p);
        assert!(fetch_debian_component(&run(want), &c, "https://deb.debian.org/debian", "trixie", "main", RELEASE).is_ok());
        assert!(p.debian_raw("main").is_file());
        let _ = std::fs::remove_file(p.debian_raw("main"));
        let e = fetch_debian_component(&run("00".repeat(32).leak()), &c, "https://deb.debian.org/debian", "trixie", "main", RELEASE).unwrap_err();
        assert!(e.contains("does not match"), "{e}");
        assert!(!p.debian_raw("main").exists() && !p.debian_raw("main").with_extension("check").exists());
        let e = fetch_debian_component(&run(want), &c, "https://deb.debian.org/debian", "trixie", "contrib-x", RELEASE).unwrap_err();
        assert!(e.contains("does not list"), "{e}");
        let _ = std::fs::remove_dir_all(&p.root);
    }

    #[test]
    fn the_release_file_must_be_signed() {
        let p = tmp("release");
        cache::private_dir(&p.root).unwrap();
        let c = ctx(&p);
        let bad = Fake(|prog: &str, a: &[String]| match prog {
            "curl" => { let o = a.iter().position(|x| x == "--output").map(|i| a[i + 1].clone()).unwrap(); std::fs::write(o, b"x").unwrap(); Ok(Out::default()) }
            "gpgv" => Ok(Out { code: 2, stdout: String::new(), stderr: "gpgv: BAD signature\n".into() }),
            _ => Err("no".into()),
        });
        let e = fetch_release(&bad, &c, "https://deb.debian.org/debian", "trixie").unwrap_err();
        assert!(e.contains("not signed"), "{e}");
        assert!(!p.root.join("release/InRelease").exists());
        let _ = std::fs::remove_dir_all(&p.root);
    }

    #[test]
    fn nothing_is_fetched_when_offline() {
        let p = tmp("offline");
        let mut c = ctx(&p);
        c.online = false;
        c.store_url = "https://example.org/store".into();
        let r = Fake(|prog: &str, _: &[String]| -> Result<Out, String> { panic!("{prog} must not run offline") });
        let rep = refresh(&r, &c, &mut |_| {});
        assert!(rep.did.is_empty());
        let _ = std::fs::remove_dir_all(&p.root);
    }

    #[test]
    fn the_curated_list_is_fetched_checked_and_kept() {
        let p = tmp("curated");
        cache::private_dir(&p.root).unwrap();
        std::fs::write(p.root.join("k.gpg"), b"k").unwrap();
        let mut c = ctx(&p);
        c.deb_on = false;
        c.store_url = "https://example.org/store/".into();
        let r = Fake(|prog: &str, a: &[String]| match prog {
            "curl" => {
                let o = a.iter().position(|x| x == "--output").map(|i| a[i + 1].clone()).unwrap();
                let url = a.last().unwrap();
                assert!(url.starts_with("https://example.org/store/store-curated.json"), "{url}");
                std::fs::write(o, if url.ends_with(".sig") { "sig".to_string() } else { r#"{"schema":1,"product":"parallax-store","serial":12}"#.to_string() }).unwrap();
                Ok(Out::default())
            }
            "gpgv" => Ok(Out::default()),
            _ => Err(format!("unexpected {prog}")),
        });
        let rep = refresh(&r, &c, &mut |_| {});
        assert!(rep.problems.is_empty(), "{:?}", rep.problems);
        assert_eq!(State::load(&p).curated_serial, 12);
        assert!(p.curated_dir().join("curated.json").is_file());
        // (asked again at once: not before the time is up)
        let r2 = Fake(|prog: &str, _: &[String]| -> Result<Out, String> { panic!("{prog} asked too soon") });
        assert!(refresh(&r2, &c, &mut |_| {}).problems.is_empty());
        let _ = std::fs::remove_dir_all(&p.root);
        let _ = Cursor::new(Vec::<u8>::new());
    }
}
