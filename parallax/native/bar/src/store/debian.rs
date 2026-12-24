//! Debian's AppStream file (DEP-11, `dists/<suite>/main/dep11/Components-<arch>.yml.gz`): one YAML document per
//! component, after a header document. Read as a stream, one document at a time. Format: docs/STORE.md
//! section 2 (testdata/store/debian-dep11-sample.yml is a trimmed piece of the real trixie file).

use std::io::BufRead;

use serde_json::Value;

use super::lang::pick;
use super::model::{cap_chars, html_to_text, Detail, Entry, Release, Shot, Source};
use super::yaml;

/// a document bigger than this is skipped (the biggest real ones are about 100 KB, with every translation)
const MAX_DOC: usize = 2 << 20;
const MAX_SHOTS: usize = 6;
const MAX_RELEASES: usize = 3;
const DESC_CHARS: usize = 3000;
const WANT_SHOT_W: i64 = 624;

/// what the header says: the address pictures are below
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Header { pub media_base: String, pub origin: String }

/// reads the stream; `sink` is called for each app. Returns how many.
pub fn parse<R: BufRead>(r: R, lang: &str, sink: &mut dyn FnMut(Entry, Detail)) -> usize {
    let mut header = Header::default();
    let mut doc = String::new();
    let mut first = true;
    let mut n = 0;
    let mut too_big = false;
    let flush = |doc: &mut String, first: &mut bool, too_big: &mut bool, header: &mut Header, n: &mut usize, sink: &mut dyn FnMut(Entry, Detail)| {
        if doc.trim().is_empty() { *too_big = false; doc.clear(); return; }
        if !*too_big {
            if *first && doc.contains("File: DEP-11") {
                let v = yaml::parse(doc);
                header.media_base = v["MediaBaseUrl"].as_str().filter(|u| u.starts_with("https://") && !u.contains(char::is_whitespace)).unwrap_or("").trim_end_matches('/').to_string();
                header.origin = v["Origin"].as_str().unwrap_or("").to_string();
            } else if wanted_type(doc) {
                let v = yaml::parse(doc);
                if let Some((e, d)) = component(&v, lang, header) { *n += 1; sink(e, d); }
            }
        }
        *first = false;
        *too_big = false;
        doc.clear();
    };
    for line in r.lines() {
        let Ok(line) = line else { break };
        if line == "---" { flush(&mut doc, &mut first, &mut too_big, &mut header, &mut n, sink); continue; }
        if doc.len() > MAX_DOC { too_big = true; continue; }
        doc.push_str(&line);
        doc.push('\n');
    }
    flush(&mut doc, &mut first, &mut too_big, &mut header, &mut n, sink);
    n
}

/// the document's `Type:` is an application (checked on the text, before the whole document is parsed)
fn wanted_type(doc: &str) -> bool {
    doc.lines().take(6).find_map(|l| l.strip_prefix("Type: ")).is_some_and(|t| matches!(t.trim(), "desktop-application" | "console-application"))
}

/// a language-keyed map (or a plain string) as the best text
fn text_of(v: &Value, lang: &str) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(m) => pick(m.iter().filter_map(|(k, x)| Some((k.as_str(), x.as_str()?))), lang),
        _ => String::new(),
    }
}

fn component(v: &Value, lang: &str, h: &Header) -> Option<(Entry, Detail)> {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let (id, pkg) = (s("ID"), s("Package"));
    let cli = s("Type") == "console-application";
    if id.is_empty() || super::names::deb_name(&pkg).is_err() { return None; }
    let name = text_of(&v["Name"], lang);
    if name.is_empty() { return None; }
    let media = |u: &str| -> Option<String> {
        if h.media_base.is_empty() || u.is_empty() || u.starts_with('/') || u.contains("..") || u.contains(char::is_whitespace) || u.contains("://") { return None; }
        Some(format!("{}/{}", h.media_base, u))
    };
    // the icon: a remote picture up to 128 px, else the theme's stock name
    let icon = v["Icon"]["remote"].as_array().into_iter().flatten()
        .filter(|i| i["width"].as_i64().unwrap_or(0) <= 128)
        .max_by_key(|i| i["width"].as_i64().unwrap_or(0))
        .and_then(|i| media(i["url"].as_str().unwrap_or("")))
        .map(|u| format!("remote:{u}"))
        .or_else(|| v["Icon"]["stock"].as_str().filter(|x| !x.is_empty()).map(|x| format!("stock:{x}")))
        .unwrap_or_default();
    let developer = if v["Developer"]["name"].is_null() { text_of(&v["DeveloperName"], lang) } else { text_of(&v["Developer"]["name"], lang) };
    let categories: Vec<String> = v["Categories"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).map(String::from).take(16).collect();
    let keywords: Vec<String> = match &v["Keywords"] {
        Value::Object(m) => {
            let keys: Vec<(&str, &str)> = m.keys().map(|k| (k.as_str(), k.as_str())).collect();
            let best = pick(keys.iter().copied(), lang);
            m.get(&best).or_else(|| m.get("C")).and_then(|x| x.as_array()).into_iter().flatten().filter_map(|k| k.as_str()).map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).take(24).collect()
        }
        _ => Vec::new(),
    };
    let shots: Vec<Shot> = v["Screenshots"].as_array().into_iter().flatten().filter_map(|sh| {
        let thumb = sh["thumbnails"].as_array().into_iter().flatten().min_by_key(|t| (t["width"].as_i64().unwrap_or(0) - WANT_SHOT_W).abs());
        let pic = thumb.or(Some(&sh["source-image"])).filter(|p| p["url"].is_string())?;
        Some(Shot { url: media(pic["url"].as_str()?)?, w: pic["width"].as_u64().unwrap_or(0) as u32, h: pic["height"].as_u64().unwrap_or(0) as u32, caption: cap_chars(&text_of(&sh["caption"], lang), 160) })
    }).take(MAX_SHOTS).collect();
    let releases: Vec<Release> = v["Releases"].as_array().into_iter().flatten().take(MAX_RELEASES).map(|r| Release {
        version: r["version"].as_str().map(String::from).or_else(|| r["version"].as_i64().map(|n| n.to_string())).unwrap_or_default(),
        date: r["unix-timestamp"].as_i64().map(|t| super::flathub::civil(t.div_euclid(86_400))).unwrap_or_default(),
        notes: cap_chars(&html_to_text(&text_of(&r["description"], lang)).split_whitespace().collect::<Vec<_>>().join(" "), 400),
    }).collect();
    let e = Entry {
        source: Some(Source::Deb), id, pkg, name, summary: text_of(&v["Summary"], lang), developer, categories, keywords, icon,
        version: String::new(), license: s("ProjectLicense"), homepage: v["Url"]["homepage"].as_str().unwrap_or("").to_string(),
        verified_by: String::new(), cli, detail_off: 0, detail_len: 0,
    };
    let d = Detail { description: cap_chars(&html_to_text(&text_of(&v["Description"], lang)), DESC_CHARS), screenshots: shots, releases };
    Some((e, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../testdata/store/debian-dep11-sample.yml");

    fn all(lang: &str) -> Vec<(Entry, Detail)> {
        let mut v = Vec::new();
        parse(SAMPLE.as_bytes(), lang, &mut |e, d| v.push((e, d)));
        v
    }

    #[test]
    fn apps_are_found_and_addons_and_fonts_are_not() {
        let v = all("en");
        let ids: Vec<&str> = v.iter().map(|(e, _)| e.id.as_str()).collect();
        assert_eq!(ids, ["org.gnome.World.Secrets", "homebank.desktop", "au.org.zap.trader"]);
        assert_eq!(v[0].0.pkg, "secrets");
        assert!(v[2].0.cli);
        assert!(v.iter().all(|(e, _)| e.source == Some(Source::Deb)));
    }

    #[test]
    fn the_fields_of_a_real_component() {
        let v = all("en");
        let (e, d) = &v[0];
        assert_eq!(e.name, "Secrets");
        assert_eq!(e.summary, "Manage your passwords");
        assert_eq!(e.license, "GPL-3.0-only");
        assert!(e.icon.starts_with("remote:https://appstream.debian.org/media/trixie/org/gnome/World.Secrets/"), "{}", e.icon);
        assert!(e.icon.ends_with("/icons/128x128/org.gnome.World.Secrets.png") || e.icon.contains("/icons/128x128/"), "{}", e.icon);
        assert!(d.description.starts_with("Secrets is a password manager which makes use of the KeePass v.4 format."), "{}", d.description);
        assert!(d.screenshots.len() >= 2);
        assert_eq!(d.screenshots[0].w, 624);
        assert!(d.screenshots[0].url.starts_with("https://appstream.debian.org/media/trixie/org/gnome/World.Secrets/"));
        assert!(!d.releases.is_empty());
        assert!(!d.releases[0].version.is_empty());
        let h = &v[1].0;
        assert_eq!(h.pkg, "homebank");
        assert_eq!(h.categories, ["Office", "Finance"]);
        assert_eq!(h.keywords[0], "finance");
        assert_eq!(h.icon.contains("icons/128x128/homebank_homebank.png"), true, "{}", h.icon);
    }

    #[test]
    fn the_users_language() {
        let v = all("de");
        assert_eq!(v[0].0.summary, "Verwalten Sie Ihre Passwörter");
        assert!(v[0].1.description.starts_with("Secrets ist eine Passwortverwaltung"));
        let v = all("pt-BR");
        assert_eq!(v[0].0.summary, "Gerencie suas senhas");
        // (no Japanese summary kept for this one: the default)
        assert_eq!(all("zz")[0].0.summary, "Manage your passwords");
        assert_eq!(all("de")[1].0.keywords[0], "Finanzen");
    }

    #[test]
    fn a_header_without_https_gives_no_pictures() {
        let doc = "---\nFile: DEP-11\nVersion: '1.0'\nOrigin: x\nMediaBaseUrl: http://evil.example/media\n---\nType: desktop-application\nID: a.b.C\nPackage: abc\nName:\n  C: Abc\nIcon:\n  remote:\n  - url: x/y.png\n    width: 128\n  stock: abc\n";
        let mut got = Vec::new();
        parse(doc.as_bytes(), "en", &mut |e, _| got.push(e));
        assert_eq!(got[0].icon, "stock:abc");
    }

    #[test]
    fn hostile_documents() {
        let doc = "---\nFile: DEP-11\nMediaBaseUrl: https://appstream.debian.org/media/trixie\n---\nType: desktop-application\nID: a.b.C\nPackage: --purge\nName:\n  C: Abc\n---\nType: desktop-application\nID: a.b.D\nPackage: abd\nName:\n  C: Abd\nIcon:\n  remote:\n  - url: ../../etc/passwd\n    width: 128\n---\nType: desktop-application\nID: a.b.E\nPackage: abe\n";
        let mut got = Vec::new();
        let n = parse(doc.as_bytes(), "en", &mut |e, _| got.push(e));
        assert_eq!(n, 1, "a bad package name and a nameless app are dropped");
        assert_eq!(got[0].pkg, "abd");
        assert_eq!(got[0].icon, "", "no path above the media folder");
    }
}
