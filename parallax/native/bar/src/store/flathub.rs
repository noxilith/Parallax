//! Flathub's AppStream file (`appstream.xml.gz`, which flatpak keeps under
//! `~/.local/share/flatpak/appstream/flathub/<arch>/active/`), read as a stream: one `Entry` and its `Detail`
//! for every desktop or console application. Format: docs/STORE.md section 2, checked against the real file
//! (testdata/store/flathub-appstream-sample.xml is a trimmed piece of it).

use std::io::Read;

use super::lang::Best;
use super::model::{cap_chars, html_to_text, Detail, Entry, Release, Shot, Source};
use super::xml::{Event, Reader};

/// at most this much of a description is kept
const DESC_CHARS: usize = 3000;
const MAX_SHOTS: usize = 6;
const MAX_RELEASES: usize = 3;
/// the picture size a screenshot is shown at: the thumbnail nearest this
const WANT_SHOT_W: i64 = 624;

#[derive(Default)]
struct Comp {
    kind: String,
    id: String,
    name: Best,
    summary: Best,
    developer: Best,
    license: String,
    desc: Best,
    categories: Vec<String>,
    keywords: Vec<String>,
    icon_cached: Option<(u32, String)>,
    icon_remote: Option<(u32, String)>,
    icon_stock: String,
    homepage: String,
    shots: Vec<ShotAcc>,
    releases: Vec<Release>,
    verified: bool,
    verified_site: String,
    bundle: String,
}

#[derive(Default)]
struct ShotAcc { caption: Best, images: Vec<(String, u32, u32, String)> }

fn num(v: Option<&str>) -> u32 { v.and_then(|x| x.parse().ok()).unwrap_or(0) }

/// reads the file; `sink` is called for each app, in file order. `lang` is the user's language tag (`de`, `pt-BR`).
/// Returns how many apps there were. An unreadable tail ends the stream with what was read so far.
pub fn parse<R: Read>(r: R, lang: &str, sink: &mut dyn FnMut(Entry, Detail)) -> usize {
    let mut rd = Reader::new(r);
    let mut stack: Vec<String> = Vec::new();
    let mut comp: Option<Comp> = None;
    // the text of the element being read, and the attributes of its start tag
    let mut text = String::new();
    let mut attrs: Vec<(String, String)> = Vec::new();
    // a description's builder: raw pieces joined as HTML so `html_to_text` makes the paragraphs
    let mut desc_html = String::new();
    let mut desc_tag: Option<String> = None;
    let mut cur_release: Option<Release> = None;
    let mut rel_desc = String::new();
    let mut count = 0;
    while let Some(ev) = rd.next_event() {
        match ev {
            Event::Start { name, attrs: a, .. } => {
                let depth = stack.len();
                if name == "component" && depth == 1 {
                    comp = Some(Comp { kind: a.iter().find(|(k, _)| k == "type").map(|(_, v)| v.clone()).unwrap_or_else(|| "generic".into()), ..Default::default() });
                }
                if let Some(c) = &mut comp {
                    let parent = stack.last().map(String::as_str).unwrap_or("");
                    // (a description: its tags are kept as HTML while inside it)
                    if desc_tag.is_some() || (name == "description" && depth == 2) {
                        if name == "description" && depth == 2 {
                            desc_tag = Some(a.iter().find(|(k, _)| k == "xml:lang").map(|(_, v)| v.clone()).unwrap_or_default());
                            desc_html.clear();
                        } else if matches!(name.as_str(), "p" | "ul" | "ol" | "li" | "em" | "code" | "br") { desc_html.push_str(&format!("<{name}>")); }
                    }
                    if name == "screenshot" && parent == "screenshots" { c.shots.push(ShotAcc::default()); }
                    if name == "release" && parent == "releases" && c.releases.len() < MAX_RELEASES {
                        cur_release = Some(Release { version: a.iter().find(|(k, _)| k == "version").map(|(_, v)| v.clone()).unwrap_or_default(), date: release_date(a.iter().find(|(k, _)| k == "timestamp").map(|(_, v)| v.as_str())), notes: String::new() });
                        rel_desc.clear();
                    }
                }
                attrs = a;
                text.clear();
                stack.push(name);
            }
            Event::Text(t) => {
                if desc_tag.is_some() { desc_html.push_str(&t.replace('&', "&amp;").replace('<', "&lt;")); }
                if cur_release.is_some() { rel_desc.push_str(&t); rel_desc.push(' '); }
                text.push_str(&t);
            }
            Event::End { name } => {
                stack.pop();
                let depth = stack.len();
                let parent = stack.last().map(String::as_str).unwrap_or("");
                if name == "component" && depth == 1 {
                    if let Some(c) = comp.take() { if let Some((e, d)) = finish(c, lang) { count += 1; sink(e, d); } }
                    continue;
                }
                let Some(c) = &mut comp else { text.clear(); continue };
                let t = text.trim().to_string();
                let tag_lang = attrs.iter().find(|(k, _)| k == "xml:lang").map(|(_, v)| v.as_str());
                let attr = |k: &str| attrs.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.as_str());
                if let Some(dl) = desc_tag.clone() {
                    if name == "description" && depth == 2 {
                        let plain = html_to_text(&desc_html);
                        c.desc.offer(if dl.is_empty() { None } else { Some(dl.as_str()) }, &plain, lang);
                        desc_tag = None;
                    } else if matches!(name.as_str(), "p" | "ul" | "ol" | "li" | "em" | "code") { desc_html.push_str(&format!("</{name}>")); }
                } else {
                    match (name.as_str(), depth) {
                        ("id", 2) => c.id = t,
                        ("name", 2) => c.name.offer(tag_lang, &t, lang),
                        ("summary", 2) => c.summary.offer(tag_lang, &t, lang),
                        ("project_license", 2) => c.license = t,
                        ("developer_name", 2) => c.developer.offer(tag_lang, &t, lang),
                        ("name", 3) if parent == "developer" => c.developer.offer(tag_lang, &t, lang),
                        ("category", 3) if parent == "categories" => { if !t.is_empty() && c.categories.len() < 16 { c.categories.push(t); } }
                        ("keyword", 3) if parent == "keywords" && tag_lang.is_none() => { if !t.is_empty() && c.keywords.len() < 24 { c.keywords.push(t); } }
                        ("url", 2) => { if attr("type") == Some("homepage") { c.homepage = t; } }
                        ("icon", 2) => {
                            let w = num(attr("width"));
                            let scale = num(attr("scale"));
                            match attr("type") {
                                Some("cached") if scale <= 1 && !t.is_empty() => { if c.icon_cached.as_ref().is_none_or(|(cw, _)| better_icon(w, *cw)) { c.icon_cached = Some((w, t)); } }
                                Some("remote") if scale <= 1 && !t.is_empty() => { if c.icon_remote.as_ref().is_none_or(|(cw, _)| better_icon(w, *cw)) { c.icon_remote = Some((w, t)); } }
                                Some("stock") => c.icon_stock = t,
                                _ => {}
                            }
                        }
                        ("caption", 4) if parent == "screenshot" => { if let Some(s) = c.shots.last_mut() { s.caption.offer(tag_lang, &t, lang); } }
                        ("image", 4) if parent == "screenshot" => {
                            if let Some(s) = c.shots.last_mut() { s.images.push((attr("type").unwrap_or("").to_string(), num(attr("width")), num(attr("height")), t)); }
                        }
                        ("value", 3) if parent == "custom" => {
                            match attr("key") {
                                Some("flathub::verification::verified") => c.verified = t == "true",
                                Some("flathub::verification::website") => c.verified_site = t,
                                _ => {}
                            }
                        }
                        ("bundle", 2) => { if attr("type") == Some("flatpak") { c.bundle = t; } }
                        ("release", 3) if parent == "releases" => {
                            if let Some(mut r) = cur_release.take() {
                                r.notes = cap_chars(rel_desc.split_whitespace().collect::<Vec<_>>().join(" ").as_str(), 400);
                                c.releases.push(r);
                            }
                        }
                        _ => {}
                    }
                }
                text.clear();
                attrs.clear();
            }
        }
    }
    count
}

fn better_icon(w: u32, than: u32) -> bool {
    // (the biggest up to 128: what the lists show is 38 to 64 px, the app page 96)
    let score = |x: u32| if x <= 128 { x } else { 0 };
    score(w) > score(than)
}

fn release_date(ts: Option<&str>) -> String {
    let Some(secs) = ts.and_then(|t| t.parse::<i64>().ok()) else { return String::new() };
    civil(secs.div_euclid(86_400))
}

/// days since 1970-01-01 as `YYYY-MM-DD` (Howard Hinnant's algorithm)
pub fn civil(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

fn finish(c: Comp, lang: &str) -> Option<(Entry, Detail)> {
    if !matches!(c.kind.as_str(), "desktop-application" | "console-application") { return None; }
    // (an app, not a runtime or an extension some tool called an application: its bundle is `app/<id>/...`)
    let pkg = c.bundle.strip_prefix("app/").and_then(|r| r.split('/').next()).unwrap_or("").to_string();
    if c.id.is_empty() || pkg.is_empty() { return None; }
    if super::names::flatpak_id(&pkg).is_err() { return None; }
    let _ = lang;
    let icon = match (&c.icon_cached, &c.icon_remote) {
        (Some((w, f)), _) if safe_file(f) => format!("cached:{w}x{w}/{f}"),
        (_, Some((_, u))) => format!("remote:{u}"),
        _ if !c.icon_stock.is_empty() => format!("stock:{}", c.icon_stock),
        _ => String::new(),
    };
    let shots: Vec<Shot> = c.shots.into_iter().filter_map(|s| {
        // the thumbnail nearest the width shown, else the source picture
        let thumb = s.images.iter().filter(|i| i.0 == "thumbnail").min_by_key(|i| (i.1 as i64 - WANT_SHOT_W).abs());
        let any = thumb.or_else(|| s.images.iter().find(|i| i.0 == "source")).or_else(|| s.images.first())?;
        Some(Shot { url: any.3.clone(), w: any.1, h: any.2, caption: cap_chars(&s.caption.text, 160) })
    }).take(MAX_SHOTS).collect();
    let version = c.releases.first().map(|r| r.version.clone()).unwrap_or_default();
    let e = Entry {
        source: Some(Source::Flatpak), id: c.id, pkg, name: c.name.text, summary: c.summary.text, developer: c.developer.text,
        categories: c.categories, keywords: c.keywords, icon, version, license: c.license, homepage: c.homepage,
        verified_by: if c.verified { c.verified_site } else { String::new() },
        cli: c.kind == "console-application", detail_off: 0, detail_len: 0,
    };
    if e.name.is_empty() { return None; }
    let d = Detail { description: cap_chars(&c.desc.text, DESC_CHARS), screenshots: shots, releases: c.releases };
    Some((e, d))
}

/// a file name taken from the data and used as a path below the icons folder: one plain name only
pub fn safe_file(f: &str) -> bool {
    !f.is_empty() && f.len() < 200 && !f.contains('/') && !f.contains('\\') && !f.starts_with('.') && !f.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../testdata/store/flathub-appstream-sample.xml");

    fn all(lang: &str) -> Vec<(Entry, Detail)> {
        let mut v = Vec::new();
        parse(SAMPLE.as_bytes(), lang, &mut |e, d| v.push((e, d)));
        v
    }

    #[test]
    fn apps_are_found_and_a_runtime_is_not() {
        let v = all("en");
        let ids: Vec<&str> = v.iter().map(|(e, _)| e.id.as_str()).collect();
        assert_eq!(ids, ["ai.jan.Jan", "ai.lmstudio.lm-studio", "app.drey.Biblioteca", "org.example.Tool"]);
        assert!(v.iter().all(|(e, _)| e.source == Some(Source::Flatpak) && e.pkg == e.id));
    }

    #[test]
    fn the_fields_of_a_real_component() {
        let v = all("en");
        let (e, d) = &v[0];
        assert_eq!(e.name, "Jan");
        assert_eq!(e.summary, "Private offline AI assistant");
        assert_eq!(e.developer, "Menlo Research Pte. Ltd.");
        assert_eq!(e.license, "Apache-2.0");
        assert_eq!(e.homepage, "https://jan.ai/");
        assert_eq!(e.categories, ["Utility", "Education", "Chat", "Dictionary"]);
        assert_eq!(e.keywords, ["chatbot", "ai assistant", "offline ai"]);
        assert_eq!(e.icon, "cached:128x128/ai.jan.Jan.png");
        assert_eq!(e.version, "0.8.8");
        assert_eq!(e.verified_by, "jan.ai");
        assert!(!e.cli);
        assert!(d.description.starts_with("Jan is an open source alternative to ChatGPT that runs 100% offline on your computer.\n\nFeatures\n\n• Local AI models: Run LLMs"), "{}", d.description);
        assert!(d.description.contains("• Optional cloud access: Connect to services like OpenAI, Anthropic, Gemini and Groq when internet-based models are required"));
        assert!(!d.description.contains("Prywatny"), "no Polish in the English text");
        assert_eq!(d.releases.len(), 3);
        assert_eq!(d.releases[0].version, "0.8.8");
        assert_eq!(d.releases[0].date, "2026-10-28");
        assert!(d.releases[0].notes.starts_with("A security update to 0.8.7"));
    }

    #[test]
    fn screenshots_use_the_thumbnail_nearest_624() {
        let v = all("en");
        let d = &v[0].1;
        assert!(d.screenshots.len() >= 3);
        assert_eq!(d.screenshots[0].w, 624);
        assert!(d.screenshots[0].url.ends_with("image-1_624x482@1.png"), "{}", d.screenshots[0].url);
        assert_eq!(d.screenshots[0].caption, "Blank Jan page with 0 threads");
    }

    #[test]
    fn the_users_language_is_taken_when_the_file_has_it() {
        let v = all("pl");
        let (e, d) = &v[0];
        assert_eq!(e.summary, "Prywatny asystent SI działający bez dostępu do sieci");
        assert!(d.description.starts_with("Jan to otwartoźródłowa alternatywa"), "{}", d.description);
        assert_eq!(d.screenshots[0].caption, "Pusta strona Jan bez żadnych wątków");
        // (the name has no translation: the default stays)
        assert_eq!(e.name, "Jan");
        // a language the file lacks: English
        assert_eq!(all("ja")[0].0.summary, "Private offline AI assistant");
    }

    #[test]
    fn a_console_application_and_an_app_without_a_cached_icon() {
        let v = all("en");
        let tool = &v[3].0;
        assert!(tool.cli);
        assert_eq!(tool.icon, "");
        assert_eq!(tool.categories, ["Utility", "ConsoleOnly"]);
        // (an app with a remote icon only would use it)
        let x = r#"<components><component type="desktop-application"><id>org.x.Y</id><name>Y</name><icon type="remote" width="128">https://dl.flathub.org/media/y.png</icon>
            <bundle type="flatpak">app/org.x.Y/x86_64/stable</bundle></component></components>"#;
        let mut got = Vec::new();
        parse(x.as_bytes(), "en", &mut |e, _| got.push(e));
        assert_eq!(got[0].icon, "remote:https://dl.flathub.org/media/y.png");
    }

    #[test]
    fn hostile_components_are_dropped_or_harmless() {
        // (a path in an icon name, an id that is no app id, no bundle, no name)
        let x = r#"<components>
          <component type="desktop-application"><id>org.a.B</id><name>B</name><icon type="cached" width="128">../../etc/passwd</icon><bundle type="flatpak">app/org.a.B/x86_64/stable</bundle></component>
          <component type="desktop-application"><id>x</id><name>C</name><bundle type="flatpak">app/--user/x86_64/stable</bundle></component>
          <component type="desktop-application"><id>org.a.D</id><name>D</name></component>
          <component type="desktop-application"><id>org.a.E</id><bundle type="flatpak">app/org.a.E/x86_64/stable</bundle></component>
          </components>"#;
        let mut got = Vec::new();
        let n = parse(x.as_bytes(), "en", &mut |e, _| got.push(e));
        assert_eq!(n, 1);
        assert_eq!(got[0].id, "org.a.B");
        assert_eq!(got[0].icon, "", "a path is never taken for an icon file name");
    }

    #[test]
    fn dates() {
        assert_eq!(civil(0), "1970-01-01");
        assert_eq!(civil(19_723), "2024-01-01");
        assert_eq!(civil(11_016), "2000-02-29");
        assert_eq!(release_date(Some("1793145600")), "2026-10-28");
        assert_eq!(release_date(Some("x")), "");
    }
}
