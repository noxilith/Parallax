//! What the window works with, made from the pieces: loading the catalogue from the cache (no network), the
//! installed state, one app's page data. All through a `Runner`, so the window's own code only has to show them.

use std::collections::HashMap;
use std::path::PathBuf;

use super::build;
use super::cache::{self, Paths};
use super::catalogue::{Catalogue, Prefs};
use super::curated::{self, Origin};
use super::model::{app_key, Detail, Entry, Source};
use super::run::Runner;
use super::system::{Perm, Sys};
use super::catalogue::App;

/// the settings the Store reads (the shell's settings file, `store.*`)
#[derive(Clone, Debug, PartialEq)]
pub struct Cfg {
    pub prefs: Prefs,
    pub auto_update: bool,
    pub lang: String,
    pub show_system: bool,
}

impl Cfg {
    /// from the settings' JSON (the whole object)
    pub fn from_settings(v: &serde_json::Value, lang: &str) -> Cfg {
        let s = &v["store"];
        let src = |x: &serde_json::Value| match x.as_str() { Some("deb") => Some(Source::Deb), Some("flatpak") => Some(Source::Flatpak), _ => None };
        let per_app: HashMap<String, Source> = s["prefer"].as_object().into_iter().flatten().filter_map(|(k, x)| Some((app_key(k), src(x)?))).collect();
        Cfg {
            prefs: Prefs { deb_on: s["deb"].as_bool() != Some(false), flatpak_on: s["flatpak"].as_bool() != Some(false), prefer: src(&s["preferSource"]), per_app },
            auto_update: s["autoUpdate"].as_bool() == Some(true),
            lang: lang.to_string(),
            show_system: s["showSystem"].as_bool() == Some(true),
        }
    }
}

/// the catalogue and what it was made from
pub struct Loaded {
    pub cat: Catalogue,
    pub curated_from: Origin,
    pub notes: Vec<String>,
    /// when each index was built (unix seconds)
    pub built_flatpak: Option<u64>,
    pub built_deb: Option<u64>,
}

/// the catalogue from the cache and the package's own files: no network, no root. Debian entries are the ones forge
/// really offers (`forge list --all`, which also gives their version).
pub fn load(r: &dyn Runner, paths: &Paths, cfg: &Cfg, keyring: &std::path::Path, baseline: &std::path::Path) -> Loaded {
    let mut notes = Vec::new();
    let fp = if cfg.prefs.flatpak_on { cache::read_index(paths, Source::Flatpak) } else { None };
    let deb_idx = if cfg.prefs.deb_on { cache::read_index(paths, Source::Deb) } else { None };
    let (built_flatpak, built_deb) = (fp.as_ref().map(|x| x.0.built), deb_idx.as_ref().map(|x| x.0.built));
    let fp_entries = fp.map(|x| x.1).unwrap_or_default();
    let deb_entries = match deb_idx {
        Some((_, e)) => {
            let sys = Sys { r };
            match sys.forge_all() { Ok(all) => build::offered(e, Some(&all)), Err(m) => { notes.push(format!("Debian's package lists could not be read: {m}")); Vec::new() } }
        }
        None => Vec::new(),
    };
    let l = curated::load(r, keyring, &paths.curated_dir(), baseline);
    notes.extend(l.problems);
    let cat = Catalogue::build(deb_entries, fp_entries, l.curated, &cfg.prefs);
    Loaded { cat, curated_from: l.from, notes, built_flatpak, built_deb }
}

/// what an app's page shows besides the lists' data
#[derive(Debug, Default, Clone)]
pub struct Page {
    pub detail: Option<Detail>,
    /// per source: (download, installed) bytes
    pub sizes: HashMap<Source, (u64, u64)>,
    pub permissions: Vec<Perm>,
    pub homepage: String,
    pub problems: Vec<String>,
}

/// the sizes of every Flatpak app, from the cache while it is fresh, else asked of flatpak (when `online`)
pub fn flatpak_sizes(r: &dyn Runner, paths: &Paths, online: bool, now: u64) -> HashMap<String, (u64, u64)> {
    let file = paths.sizes();
    let cached: Option<HashMap<String, (u64, u64)>> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let age_ok = cache::mtime_secs(&file).is_some_and(|m| cache::fresh(m, cache::TTL_SIZES, now));
    if let (Some(c), true) = (&cached, age_ok) { return c.clone(); }
    if online {
        if let Ok(m) = (Sys { r }).flatpak_sizes() {
            if let Ok(b) = serde_json::to_vec(&m) { let _ = cache::write_private(&file, &b); }
            return m;
        }
    }
    cached.unwrap_or_default()
}

/// one app's page: its detail from the cache, the sizes, and for a Flatpak what it may do (the last needs the network,
/// so only when `online`)
pub fn page(r: &dyn Runner, paths: &Paths, app: &App, online: bool, now: u64) -> Page {
    let mut p = Page::default();
    let sys = Sys { r };
    for s in [Source::Deb, Source::Flatpak] {
        let Some(e) = app.entry(s) else { continue };
        if p.detail.is_none() || s == Source::Flatpak { if let Some(d) = cache::read_detail(paths, e) { if p.detail.as_ref().is_none_or(|old| old.description.len() < d.description.len() || s == Source::Flatpak) { p.detail = Some(d); } } }
        match s {
            Source::Deb => match sys.forge_show(&e.pkg) { Ok(sh) => { p.sizes.insert(s, (sh.download_bytes, sh.installed_bytes)); if p.homepage.is_empty() { p.homepage = sh.homepage; } } Err(m) => p.problems.push(m) },
            Source::Flatpak => {
                if let Some(sz) = flatpak_sizes(r, paths, online, now).get(&e.pkg) { p.sizes.insert(s, *sz); }
                if online { match sys.flatpak_permissions(&e.pkg) { Ok(perms) => p.permissions = perms, Err(m) => p.problems.push(m) } }
            }
        }
    }
    for e in [&app.flatpak, &app.deb].into_iter().flatten() { if p.homepage.is_empty() { p.homepage = e.homepage.clone(); } }
    p
}

/// the Debian packages a removal would take with it, besides the one asked for (a dry run)
pub fn also_removed(r: &dyn Runner, pkg: &str) -> Vec<String> {
    (Sys { r }).forge_plan("remove", &[pkg.to_string()]).map(|p| p.remove.into_iter().filter(|n| n != pkg).collect()).unwrap_or_default()
}

/// where a picture of an entry is, on disk, if it is there already: a Flathub icon flatpak keeps, or one fetched before
pub fn icon_file(paths: &Paths, e: &Entry) -> Option<PathBuf> {
    let rest = e.icon.strip_prefix("cached:");
    if let Some(r) = rest {
        let (dir, file) = r.split_once('/')?;
        if !super::flathub::safe_file(file) || !dir.chars().all(|c| c.is_ascii_digit() || c == 'x') { return None; }
        let p = build::flatpak_appstream_dir().join("icons").join(dir).join(file);
        return p.is_file().then_some(p);
    }
    let url = e.icon.strip_prefix("remote:")?;
    let p = picture_path(&paths.icons(e.source()), url);
    p.is_file().then_some(p)
}

/// the file a fetched picture is kept as: a hash of its address, and its extension
pub fn picture_path(dir: &std::path::Path, url: &str) -> PathBuf {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() { h ^= b as u64; h = h.wrapping_mul(0x100000001b3); }
    let ext = url.rsplit('.').next().filter(|e| matches!(*e, "png" | "jpg" | "jpeg" | "webp")).unwrap_or("png");
    dir.join(format!("{h:016x}.{ext}"))
}

/// the first bytes of a PNG, a JPEG or a WebP
pub fn picture_magic(b: &[u8]) -> bool {
    b.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) || b.starts_with(&[0xFF, 0xD8, 0xFF]) || (b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP")
}

/// a picture fetched into the cache: https only, from a host the catalogues name, at most 8 MB, and only if what came
/// is a picture by its first bytes; otherwise nothing is kept
pub fn fetch_picture(r: &dyn Runner, url: &str, dest: &std::path::Path, hosts: &[String]) -> Result<(), String> {
    if !super::fetch::host_allowed(url, hosts) { return Err("not a picture host".into()); }
    super::fetch::download(r, url, dest, 8 << 20, 40)?;
    let head = { use std::io::Read; let mut b = [0u8; 16]; let n = std::fs::File::open(dest).and_then(|mut f| f.read(&mut b)).unwrap_or(0); b[..n].to_vec() };
    if picture_magic(&head) { Ok(()) } else { let _ = std::fs::remove_file(dest); Err("that is not a picture".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::run::{Fake, Out};
    use serde_json::json;

    #[test]
    fn the_settings_read_with_defaults() {
        let c = Cfg::from_settings(&json!({}), "en");
        assert!(c.prefs.deb_on && c.prefs.flatpak_on && c.prefs.prefer.is_none() && !c.auto_update && c.prefs.per_app.is_empty());
        let c = Cfg::from_settings(&json!({"store": {"deb": false, "preferSource": "flatpak", "prefer": {"Org.Gimp.GIMP": "deb", "x": "sideways"}, "autoUpdate": true}}), "de");
        assert!(!c.prefs.deb_on && c.prefs.flatpak_on && c.auto_update);
        assert_eq!(c.prefs.prefer, Some(Source::Flatpak));
        assert_eq!(c.prefs.per_app["org.gimp.gimp"], Source::Deb);
        assert_eq!(c.prefs.per_app.len(), 1);
        assert_eq!(c.lang, "de");
        assert_eq!(Cfg::from_settings(&json!({"store": {"preferSource": "auto"}}), "en").prefs.prefer, None);
    }

    fn dir(tag: &str) -> Paths {
        let d = std::env::temp_dir().join(format!("parallax-store-session-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Paths::new(d)
    }

    #[test]
    fn the_catalogue_loads_from_the_cache_without_the_network() {
        let p = dir("load");
        build::build_flathub_from(include_str!("../../testdata/store/flathub-appstream-sample.xml").as_bytes(), &p, "en", "s").unwrap();
        build::build_debian_from(vec![include_str!("../../testdata/store/debian-dep11-sample.yml").as_bytes()], &p, "en", "s").unwrap();
        let r = Fake(|prog: &str, a: &[String]| {
            assert_eq!(prog, "forge", "only forge is asked, and only for its list");
            assert_eq!(a, ["list", "--all"]);
            Ok(Out { code: 0, stdout: "secrets 12.0-2\nhomebank 5.9.2-1 [installed]\n".into(), stderr: String::new() })
        });
        let cfg = Cfg::from_settings(&json!({}), "en");
        let l = load(&r, &p, &cfg, std::path::Path::new("/nonexistent/key.gpg"), std::path::Path::new("/nonexistent"));
        assert_eq!(l.cat.apps.len(), 4 + 2);
        assert!(l.cat.find("org.gnome.World.Secrets").is_some());
        assert_eq!(l.curated_from, Origin::Nothing);
        assert!(l.built_flatpak.is_some() && l.built_deb.is_some());
        // (a source switched off is not read)
        let off = Cfg::from_settings(&json!({"store": {"deb": false}}), "en");
        let l2 = load(&Fake(|_: &str, _: &[String]| -> Result<Out, String> { panic!("forge must not be asked") }), &p, &off, std::path::Path::new("/x"), std::path::Path::new("/y"));
        assert_eq!(l2.cat.apps.len(), 4);
        // (forge failing: no Debian apps, and a note why)
        let broken = Fake(|_: &str, _: &[String]| Ok(Out { code: 1, stdout: String::new(), stderr: "forge: no package lists; run forge update".into() }));
        let l3 = load(&broken, &p, &cfg, std::path::Path::new("/x"), std::path::Path::new("/y"));
        assert_eq!(l3.cat.apps.len(), 4);
        assert!(l3.notes.iter().any(|n| n.contains("package lists")));
        let _ = std::fs::remove_dir_all(&p.root);
    }

    #[test]
    fn an_apps_page_has_its_detail_sizes_and_permissions() {
        let p = dir("page");
        build::build_flathub_from(include_str!("../../testdata/store/flathub-appstream-sample.xml").as_bytes(), &p, "en", "s").unwrap();
        build::build_debian_from(vec![include_str!("../../testdata/store/debian-dep11-sample.yml").as_bytes()], &p, "en", "s").unwrap();
        let (_, fp) = cache::read_index(&p, Source::Flatpak).unwrap();
        let (_, dbs) = cache::read_index(&p, Source::Deb).unwrap();
        let cat = Catalogue::build(dbs, fp, curated::Curated::default(), &Prefs::default());
        let app = &cat.apps[cat.find("ai.jan.Jan").unwrap()];
        let r = Fake(|prog: &str, a: &[String]| {
            let j = format!("{prog} {}", a.join(" "));
            let out = if j.starts_with("flatpak remote-ls") { "ai.jan.Jan\t100.0 MB\t300.0 MB\n" } else if j.starts_with("flatpak remote-info") { "[Context]\nshared=network;\n" } else { return Err(format!("unexpected {j}")) };
            Ok(Out { code: 0, stdout: out.into(), stderr: String::new() })
        });
        let pg = page(&r, &p, app, true, cache::now_secs());
        assert!(pg.detail.unwrap().description.starts_with("Jan is an open source"));
        assert_eq!(pg.sizes[&Source::Flatpak], (100_000_000, 300_000_000));
        assert_eq!(pg.permissions.len(), 1);
        assert_eq!(pg.homepage, "https://jan.ai/");
        // (offline: no permissions asked, the cached sizes used)
        let off = Fake(|prog: &str, a: &[String]| -> Result<Out, String> { panic!("{prog} {a:?} asked offline") });
        let pg2 = page(&off, &p, app, false, cache::now_secs());
        assert!(pg2.permissions.is_empty());
        assert_eq!(pg2.sizes[&Source::Flatpak].0, 100_000_000);
        let _ = std::fs::remove_dir_all(&p.root);
    }

    #[test]
    fn only_pictures_from_the_catalogues_hosts_are_kept() {
        let d = std::env::temp_dir().join(format!("parallax-store-pics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let hosts = super::super::fetch::picture_hosts(&[]);
        let serve = |body: &'static [u8]| Fake(move |_: &str, a: &[String]| { let o = a.iter().position(|x| x == "--output").map(|i| a[i + 1].clone()).unwrap(); std::fs::write(o, body).unwrap(); Ok(Out::default()) });
        let png: &'static [u8] = b"\x89PNG\r\n\x1a\n....";
        assert!(fetch_picture(&serve(png), "https://dl.flathub.org/media/x.png", &d.join("a.png"), &hosts).is_ok());
        assert!(d.join("a.png").is_file());
        // (an HTML page where a picture should be, an executable, a host that is not one of theirs)
        assert!(fetch_picture(&serve(b"<html>"), "https://dl.flathub.org/media/y.png", &d.join("b.png"), &hosts).is_err());
        assert!(!d.join("b.png").exists());
        assert!(fetch_picture(&serve(b"\x7fELF...."), "https://dl.flathub.org/media/z.png", &d.join("c.png"), &hosts).is_err());
        assert!(fetch_picture(&serve(png), "https://evil.example/x.png", &d.join("e.png"), &hosts).is_err());
        assert!(fetch_picture(&Fake(|_: &str, _: &[String]| -> Result<Out, String> { panic!("no program for a refused address") }), "http://dl.flathub.org/x.png", &d.join("f.png"), &hosts).is_err());
        assert!(picture_magic(&[0xFF, 0xD8, 0xFF, 0xE0]) && picture_magic(b"RIFF\0\0\0\0WEBPVP8 "));
        assert!(!picture_magic(b"GIF89a") && !picture_magic(b""));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn picture_files_are_named_by_their_address() {
        let d = std::path::Path::new("/c/icons");
        let a = picture_path(d, "https://dl.flathub.org/media/a/icon.png");
        assert_eq!(a, picture_path(d, "https://dl.flathub.org/media/a/icon.png"));
        assert_ne!(a, picture_path(d, "https://dl.flathub.org/media/b/icon.png"));
        assert_eq!(a.extension().unwrap(), "png");
        assert_eq!(picture_path(d, "https://x.y/z.jpg").extension().unwrap(), "jpg");
        assert_eq!(picture_path(d, "https://x.y/z.exe").extension().unwrap(), "png", "only picture extensions are kept");
        assert!(a.starts_with(d) && a.parent() == Some(d));
    }

    #[test]
    fn an_icon_name_from_the_data_is_never_a_path() {
        let p = dir("icon");
        let e = |icon: &str| Entry { source: Some(Source::Flatpak), icon: icon.into(), ..Default::default() };
        assert_eq!(icon_file(&p, &e("cached:128x128/../../../etc/passwd")), None);
        assert_eq!(icon_file(&p, &e("cached:../x/y.png")), None);
        assert_eq!(icon_file(&p, &e("cached:128x128/a/b.png")), None);
        assert_eq!(icon_file(&p, &e("stock:x")), None);
        assert_eq!(icon_file(&p, &e("")), None);
    }
}
