//! The owner's curated list (docs/STORE.md section 6): featured apps, collections, categories, the hide list,
//! the preferred source, links between ids, short notes. Read only after its signature has been checked.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use super::model::{app_key, Entry, Source};
use super::run::Runner;

/// the schema this client reads
pub const SCHEMA: u64 = 1;
const MAX_FEATURED: usize = 12;
const MAX_COLLECTIONS: usize = 24;
const MAX_COLLECTION_APPS: usize = 40;
const MAX_CATEGORIES: usize = 24;
const MAX_HIDE: usize = 400;
const MAX_LINKS: usize = 200;
const MAX_NOTES: usize = 400;
const MAX_FILE: usize = 512 * 1024;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Text { pub en: String, pub i18n: HashMap<String, String> }

impl Text {
    /// in the user's language when the list has it (exact, then the base language), else English
    pub fn get(&self, lang: &str) -> &str {
        let l = lang.replace('_', "-");
        if let Some(t) = self.i18n.get(&l) { return t; }
        if let Some(t) = self.i18n.get(l.split('-').next().unwrap_or("")) { return t; }
        &self.en
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Featured { pub app: String, pub blurb: Text }

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Collection { pub id: String, pub title: Text, pub icon: String, pub apps: Vec<String> }

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CatDef { pub id: String, pub title: Text, pub icon: String, pub matches: Vec<String> }

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Link { pub deb: String, pub flatpak: String }

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Curated {
    pub serial: u64,
    pub generated: String,
    pub featured: Vec<Featured>,
    pub collections: Vec<Collection>,
    pub categories: Vec<CatDef>,
    /// app keys, `deb:<package>` and `flatpak:<id>`
    pub hide: Vec<String>,
    pub prefer: HashMap<String, Source>,
    pub links: Vec<Link>,
    pub notes: HashMap<String, String>,
}

/// text from the list: control characters gone, cut at `max` characters; None if nothing is left
fn clean(v: &Value, max: usize) -> Option<String> {
    let s: String = v.as_str()?.chars().filter(|c| !c.is_control() || *c == ' ').collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() { None } else { Some(super::model::cap_chars(&s, max)) }
}

fn text(v: &Value, key: &str, max: usize) -> Option<Text> {
    let en = clean(&v[key], max)?;
    let mut i18n = HashMap::new();
    if let Some(m) = v[format!("{key}_i18n")].as_object() {
        for (k, x) in m.iter().take(40) {
            if k.len() <= 12 && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { if let Some(t) = clean(x, max) { i18n.insert(k.clone(), t); } }
        }
    }
    Some(Text { en, i18n })
}

fn ident(s: &str, max: usize) -> bool { !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') }

/// an app id as written in the list: a valid one only (a Flatpak id, or a Debian-style AppStream id such as
/// `firefox-esr` or `homebank.desktop`)
fn app_id(v: &Value) -> Option<String> {
    let s = v.as_str()?.trim();
    if s.is_empty() || s.len() > 255 || !s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+')) { return None; }
    Some(app_key(s))
}

impl Curated {
    /// the list read from its JSON; Err: not usable at all (not JSON, wrong product, too new a schema). One bad
    /// entry is dropped, never the list.
    pub fn parse(json: &str) -> Result<Curated, String> {
        if json.len() > MAX_FILE { return Err("the list is too big".into()); }
        let v: Value = serde_json::from_str(json).map_err(|e| format!("not JSON: {e}"))?;
        if v["product"].as_str() != Some("parallax-store") { return Err("not a Parallax Store list".into()); }
        let schema = v["schema"].as_u64().ok_or("no schema")?;
        if schema > SCHEMA { return Err(format!("the list is schema {schema}: update Parallax to read it")); }
        let mut c = Curated { serial: v["serial"].as_u64().ok_or("no serial")?, generated: clean(&v["generated"], 40).unwrap_or_default(), ..Default::default() };
        for f in v["featured"].as_array().into_iter().flatten() {
            if c.featured.len() >= MAX_FEATURED { break; }
            let Some(app) = app_id(&f["app"]) else { continue };
            if c.featured.iter().any(|x| x.app == app) { continue; }
            let blurb = text(f, "blurb", 160).unwrap_or_default();
            c.featured.push(Featured { app, blurb });
        }
        for col in v["collections"].as_array().into_iter().flatten() {
            if c.collections.len() >= MAX_COLLECTIONS { break; }
            let Some(id) = col["id"].as_str().filter(|i| ident(i, 30)) else { continue };
            let Some(title) = text(col, "title", 60) else { continue };
            if c.collections.iter().any(|x| x.id == id) { continue; }
            let apps: Vec<String> = col["apps"].as_array().into_iter().flatten().filter_map(app_id).take(MAX_COLLECTION_APPS).collect();
            let icon = col["icon"].as_str().filter(|i| ident(i, 40)).unwrap_or("apps").to_string();
            c.collections.push(Collection { id: id.to_string(), title, icon, apps });
        }
        for cat in v["categories"].as_array().into_iter().flatten() {
            if c.categories.len() >= MAX_CATEGORIES { break; }
            let Some(id) = cat["id"].as_str().filter(|i| ident(i, 30)) else { continue };
            let Some(title) = text(cat, "title", 40) else { continue };
            if c.categories.iter().any(|x| x.id == id) { continue; }
            let matches: Vec<String> = cat["match"].as_array().into_iter().flatten().filter_map(|m| clean(m, 40)).take(30).collect();
            let icon = cat["icon"].as_str().filter(|i| ident(i, 40)).unwrap_or("apps").to_string();
            c.categories.push(CatDef { id: id.to_string(), title, icon, matches });
        }
        for h in v["hide"].as_array().into_iter().flatten() {
            if c.hide.len() >= MAX_HIDE { break; }
            let Some(s) = h.as_str().map(str::trim) else { continue };
            let item = if let Some(p) = s.strip_prefix("deb:") { super::names::deb_name(p).ok().map(|_| format!("deb:{p}")) }
                else if let Some(p) = s.strip_prefix("flatpak:") { super::names::flatpak_id(p).ok().map(|_| format!("flatpak:{p}")) }
                else { app_id(h) };
            if let Some(i) = item { c.hide.push(i); }
        }
        for (k, x) in v["prefer"].as_object().into_iter().flatten().take(400) {
            let Some(key) = app_id(&Value::String(k.clone())) else { continue };
            match x.as_str() { Some("deb") => { c.prefer.insert(key, Source::Deb); } Some("flatpak") => { c.prefer.insert(key, Source::Flatpak); } _ => {} }
        }
        for l in v["links"].as_array().into_iter().flatten() {
            if c.links.len() >= MAX_LINKS { break; }
            let (Some(d), Some(f)) = (l["deb"].as_str(), l["flatpak"].as_str()) else { continue };
            if super::names::deb_name(d).is_ok() && super::names::flatpak_id(f).is_ok() { c.links.push(Link { deb: d.to_string(), flatpak: f.to_string() }); }
        }
        for (k, x) in v["notes"].as_object().into_iter().flatten().take(MAX_NOTES) {
            if let (Some(key), Some(n)) = (app_id(&Value::String(k.clone())), clean(x, 240)) { c.notes.insert(key, n); }
        }
        Ok(c)
    }

    pub fn is_hidden(&self, e: &Entry) -> bool {
        let prefixed = match e.source() { Source::Deb => format!("deb:{}", e.pkg), Source::Flatpak => format!("flatpak:{}", e.pkg) };
        let key = e.key();
        self.hide.iter().any(|h| *h == prefixed || *h == key)
    }
}

// ── signature and freshness ──

/// `gpgv --keyring <keyring> <sig> <json>`: the list is only read if this succeeds
pub fn verify(r: &dyn Runner, keyring: &Path, json: &Path, sig: &Path) -> Result<(), String> {
    if !keyring.is_file() { return Err("no release key is installed to check the list with".into()); }
    let a = vec!["--keyring".to_string(), keyring.display().to_string(), sig.display().to_string(), json.display().to_string()];
    let o = r.run("gpgv", &a)?;
    if o.ok() { Ok(()) } else { Err(format!("the signature does not check out ({})", o.stderr.lines().last().unwrap_or("gpgv failed").trim())) }
}

/// where a list was read from
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin { Cache, Baseline, Nothing }

#[derive(Debug, Clone)]
pub struct Loaded { pub curated: Curated, pub from: Origin, pub problems: Vec<String> }

/// the best verified list there is: the newer (by serial) of the cache's and the package's. A list that fails the
/// check or does not parse is left out and said in `problems`.
pub fn load(r: &dyn Runner, keyring: &Path, cache_dir: &Path, baseline_dir: &Path) -> Loaded {
    let mut best: Option<(Curated, Origin)> = None;
    let mut problems = Vec::new();
    for (dir, from, label) in [(cache_dir, Origin::Cache, "downloaded"), (baseline_dir, Origin::Baseline, "built-in")] {
        let (json, sig) = (dir.join("curated.json"), dir.join("curated.json.sig"));
        if !json.is_file() { continue; }
        if let Err(e) = verify(r, keyring, &json, &sig) { problems.push(format!("the {label} featured list could not be verified: {e}")); continue; }
        let text = match std::fs::read(&json) { Ok(b) if b.len() <= MAX_FILE => String::from_utf8_lossy(&b).into_owned(), _ => { problems.push(format!("the {label} featured list could not be read")); continue; } };
        match Curated::parse(&text) {
            Ok(c) => { if best.as_ref().is_none_or(|(b, _)| c.serial > b.serial) { best = Some((c, from)); } }
            Err(e) => problems.push(format!("the {label} featured list is not usable: {e}")),
        }
    }
    match best { Some((curated, from)) => Loaded { curated, from, problems }, None => Loaded { curated: Curated::default(), from: Origin::Nothing, problems } }
}

/// a list just fetched, in `dir/curated.json.new` and `.sig.new`: if it verifies, parses and its serial is not
/// lower than the highest accepted before (`seen`), it replaces the cached one. Returns the new highest serial.
pub fn accept(r: &dyn Runner, keyring: &Path, dir: &Path, seen: u64) -> Result<u64, String> {
    let (jn, sn) = (dir.join("curated.json.new"), dir.join("curated.json.sig.new"));
    let cleanup = || { let _ = std::fs::remove_file(&jn); let _ = std::fs::remove_file(&sn); };
    let res = (|| {
        verify(r, keyring, &jn, &sn)?;
        let bytes = std::fs::read(&jn).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_FILE { return Err("the list is too big".to_string()); }
        let c = Curated::parse(&String::from_utf8_lossy(&bytes))?;
        if c.serial < seen { return Err(format!("an older list (serial {} after {seen}): refused", c.serial)); }
        std::fs::rename(&jn, dir.join("curated.json")).map_err(|e| e.to_string())?;
        std::fs::rename(&sn, dir.join("curated.json.sig")).map_err(|e| e.to_string())?;
        Ok(c.serial)
    })();
    if res.is_err() { cleanup(); }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::run::{Fake, Out};

    const SAMPLE: &str = include_str!("../../../../../store/curated.json");

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("parallax-store-curated-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_list_in_the_repository_is_valid() {
        let c = Curated::parse(SAMPLE).unwrap();
        assert!(c.serial >= 1);
        assert!(!c.featured.is_empty() && c.featured.len() <= MAX_FEATURED);
        assert!(!c.collections.is_empty());
        for col in &c.collections { assert!(!col.apps.is_empty(), "{}", col.id); }
        let raw: Value = serde_json::from_str(SAMPLE).unwrap();
        // (nothing in the file was silently dropped for being malformed)
        assert_eq!(raw["featured"].as_array().unwrap().len(), c.featured.len());
        assert_eq!(raw["collections"].as_array().unwrap().len(), c.collections.len());
        assert_eq!(raw["categories"].as_array().unwrap().len(), c.categories.len());
        assert_eq!(raw["hide"].as_array().unwrap().len(), c.hide.len());
        assert_eq!(raw["links"].as_array().unwrap().len(), c.links.len());
        assert_eq!(raw["prefer"].as_object().unwrap().len(), c.prefer.len());
        assert_eq!(raw["notes"].as_object().unwrap().len(), c.notes.len());
    }

    #[test]
    fn what_each_part_reads_as() {
        let c = Curated::parse(r#"{"schema":1,"product":"parallax-store","serial":7,"generated":"2026-12-23T12:00:00Z",
            "featured":[{"app":"org.GIMP.GIMP","blurb":"Edit photos","blurb_i18n":{"de":"Fotos bearbeiten","pt-BR":"Editar fotos"}}],
            "collections":[{"id":"create","title":"Create","title_i18n":{"de":"Gestalten"},"icon":"palette","apps":["org.gimp.GIMP","firefox-esr.desktop"]}],
            "categories":[{"id":"games","title":"Games","icon":"sports_esports","match":["Game"]}],
            "hide":["org.example.Broken","deb:some-meta","flatpak:org.example.Dup"],
            "prefer":{"org.mozilla.firefox":"flatpak","org.x.Y":"deb","org.z.Z":"sideways"},
            "links":[{"deb":"firefox-esr","flatpak":"org.mozilla.firefox"}],
            "notes":{"org.mozilla.firefox":"A note."}}"#).unwrap();
        assert_eq!(c.serial, 7);
        assert_eq!(c.featured[0].app, "org.gimp.gimp");
        assert_eq!(c.featured[0].blurb.get("de"), "Fotos bearbeiten");
        assert_eq!(c.featured[0].blurb.get("pt"), "Edit photos", "pt-BR is not pt");
        assert_eq!(c.featured[0].blurb.get("pt-BR"), "Editar fotos");
        assert_eq!(c.featured[0].blurb.get("de-AT"), "Fotos bearbeiten");
        assert_eq!(c.collections[0].apps, ["org.gimp.gimp", "firefox-esr"]);
        assert_eq!(c.collections[0].title.get("de"), "Gestalten");
        assert_eq!(c.categories[0].matches, ["Game"]);
        assert_eq!(c.hide, ["org.example.broken", "deb:some-meta", "flatpak:org.example.Dup"]);
        assert_eq!(c.prefer.len(), 2);
        assert_eq!(c.prefer["org.mozilla.firefox"], Source::Flatpak);
        assert_eq!(c.links[0], Link { deb: "firefox-esr".into(), flatpak: "org.mozilla.firefox".into() });
        assert_eq!(c.notes["org.mozilla.firefox"], "A note.");
    }

    #[test]
    fn the_hide_list_matches_by_id_and_by_source() {
        let c = Curated::parse(r#"{"schema":1,"product":"parallax-store","serial":1,"hide":["org.example.Broken","deb:meta","flatpak:org.example.Dup"]}"#).unwrap();
        let e = |s, id: &str, pkg: &str| Entry { source: Some(s), id: id.into(), pkg: pkg.into(), ..Default::default() };
        assert!(c.is_hidden(&e(Source::Flatpak, "org.example.Broken", "org.example.Broken")));
        assert!(c.is_hidden(&e(Source::Deb, "org.example.broken.desktop", "broken")));
        assert!(c.is_hidden(&e(Source::Deb, "x", "meta")));
        assert!(!c.is_hidden(&e(Source::Flatpak, "x.y.Z", "meta")), "deb:meta is the Debian package only");
        assert!(c.is_hidden(&e(Source::Flatpak, "org.example.Dup", "org.example.Dup")));
        assert!(!c.is_hidden(&e(Source::Deb, "org.example.Dup", "dup")));
    }

    #[test]
    fn refused_lists() {
        assert!(Curated::parse("not json").is_err());
        assert!(Curated::parse(r#"{"schema":1,"product":"other","serial":1}"#).is_err());
        assert!(Curated::parse(r#"{"schema":1,"serial":1}"#).is_err());
        assert!(Curated::parse(r#"{"schema":2,"product":"parallax-store","serial":1}"#).unwrap_err().contains("update Parallax"));
        assert!(Curated::parse(r#"{"schema":1,"product":"parallax-store"}"#).is_err());
        assert!(Curated::parse(&format!(r#"{{"schema":1,"product":"parallax-store","serial":1,"notes":{{"a.b.c":"{}"}}}}"#, "x".repeat(600_000))).is_err());
        assert!(Curated::parse("[]").is_err());
    }

    #[test]
    fn bad_entries_are_dropped_and_the_rest_stays() {
        let c = Curated::parse(r#"{"schema":1,"product":"parallax-store","serial":1,
            "featured":[{"app":"../../etc"},{"app":5},{"blurb":"no app"},{"app":"org.ok.App","blurb":"fine\u0007 text\n with   spaces"},{"app":"org.ok.App"}],
            "collections":[{"id":"BAD ID","title":"x","apps":[]},{"id":"ok","title":"","apps":[]},{"id":"fine","title":"Fine","apps":["org.a.B","bad id","org.a.B"]}],
            "hide":["deb:--purge","flatpak:x","deb:fine-pkg",7],
            "links":[{"deb":"Bad Name","flatpak":"org.a.B"},{"deb":"good","flatpak":"org.a.B"}]}"#).unwrap();
        assert_eq!(c.featured.len(), 1);
        assert_eq!(c.featured[0].blurb.en, "fine text with spaces");
        assert_eq!(c.collections.len(), 1);
        assert_eq!(c.collections[0].apps, ["org.a.b", "org.a.b"]);
        assert_eq!(c.hide, ["deb:fine-pkg"]);
        assert_eq!(c.links.len(), 1);
    }

    #[test]
    fn bounds() {
        let many: Vec<String> = (0..50).map(|i| format!("{{\"app\":\"org.a.App{i}\"}}")).collect();
        let c = Curated::parse(&format!(r#"{{"schema":1,"product":"parallax-store","serial":1,"featured":[{}]}}"#, many.join(","))).unwrap();
        assert_eq!(c.featured.len(), MAX_FEATURED);
        let long = "y".repeat(500);
        let c = Curated::parse(&format!(r#"{{"schema":1,"product":"parallax-store","serial":1,"featured":[{{"app":"org.a.B","blurb":"{long}"}}]}}"#)).unwrap();
        assert!(c.featured[0].blurb.en.chars().count() <= 161);
    }

    fn gpgv_says(ok: bool) -> impl Fn(&str, &[String]) -> Result<Out, String> {
        move |prog, args| {
            assert_eq!(prog, "gpgv");
            assert_eq!(args[0], "--keyring");
            assert_eq!(args.len(), 4, "keyring, signature, data: nothing else");
            Ok(Out { code: if ok { 0 } else { 2 }, stdout: String::new(), stderr: if ok { String::new() } else { "gpgv: BAD signature from \"x\"\n".into() } })
        }
    }

    #[test]
    fn nothing_is_read_unless_the_signature_checks() {
        let d = dir("sig");
        std::fs::write(d.join("curated.json"), SAMPLE).unwrap();
        std::fs::write(d.join("curated.json.sig"), b"sig").unwrap();
        let key = d.join("key.gpg");
        std::fs::write(&key, b"key").unwrap();
        let bad = load(&Fake(gpgv_says(false)), &key, &d, &d.join("none"));
        assert_eq!(bad.from, Origin::Nothing);
        assert!(bad.curated.featured.is_empty());
        assert!(bad.problems[0].contains("could not be verified"), "{:?}", bad.problems);
        let good = load(&Fake(gpgv_says(true)), &key, &d, &d.join("none"));
        assert_eq!(good.from, Origin::Cache);
        assert!(!good.curated.featured.is_empty());
        // (and without a key on this computer: nothing, and it says why)
        let nokey = load(&Fake(gpgv_says(true)), &d.join("missing.gpg"), &d, &d.join("none"));
        assert_eq!(nokey.from, Origin::Nothing);
        assert!(nokey.problems[0].contains("no release key"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_newer_of_cache_and_baseline_wins() {
        let (cache, base) = (dir("cache"), dir("base"));
        let key = base.join("key.gpg");
        std::fs::write(&key, b"key").unwrap();
        for (d, serial) in [(&cache, 5), (&base, 9)] {
            std::fs::write(d.join("curated.json"), format!(r#"{{"schema":1,"product":"parallax-store","serial":{serial}}}"#)).unwrap();
            std::fs::write(d.join("curated.json.sig"), b"s").unwrap();
        }
        let l = load(&Fake(gpgv_says(true)), &key, &cache, &base);
        assert_eq!((l.curated.serial, l.from), (9, Origin::Baseline));
        let _ = std::fs::remove_dir_all(&cache);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_fetched_list_replaces_the_cached_only_if_signed_and_not_older() {
        let d = dir("accept");
        let key = d.join("key.gpg");
        std::fs::write(&key, b"key").unwrap();
        let put = |serial: u64| {
            std::fs::write(d.join("curated.json.new"), format!(r#"{{"schema":1,"product":"parallax-store","serial":{serial}}}"#)).unwrap();
            std::fs::write(d.join("curated.json.sig.new"), b"s").unwrap();
        };
        put(4);
        assert_eq!(accept(&Fake(gpgv_says(true)), &key, &d, 3), Ok(4));
        assert!(d.join("curated.json").is_file() && !d.join("curated.json.new").exists());
        // an old one replayed
        put(2);
        assert!(accept(&Fake(gpgv_says(true)), &key, &d, 4).unwrap_err().contains("older"));
        assert!(!d.join("curated.json.new").exists(), "a refused list is deleted");
        assert!(std::fs::read_to_string(d.join("curated.json")).unwrap().contains("\"serial\":4"));
        // the same serial again is fine; a bad signature is not
        put(4);
        assert_eq!(accept(&Fake(gpgv_says(true)), &key, &d, 4), Ok(4));
        put(9);
        assert!(accept(&Fake(gpgv_says(false)), &key, &d, 4).is_err());
        assert!(std::fs::read_to_string(d.join("curated.json")).unwrap().contains("\"serial\":4"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
