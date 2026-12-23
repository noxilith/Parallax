//! What the Store knows about an app (docs/STORE.md section 5.1). Plain data, no I/O: the parsers fill it,
//! the cache stores it, the window shows it.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source { Deb, Flatpak }

impl Source {
    pub fn word(self) -> &'static str { match self { Source::Deb => "Debian", Source::Flatpak => "Flatpak" } }
    pub fn other(self) -> Source { match self { Source::Deb => Source::Flatpak, Source::Flatpak => Source::Deb } }
}

/// the id two sources are matched by: lower case, without a trailing `.desktop` (Debian often spells it so)
pub fn app_key(id: &str) -> String {
    let l = id.trim().to_lowercase();
    l.strip_suffix(".desktop").map(String::from).unwrap_or(l)
}

/// one app in one source: what its index holds (the description and pictures are in `Detail`, read from the
/// source's detail file only when the app's page opens)
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub source: Option<Source>,
    /// the AppStream id as the source spells it
    pub id: String,
    /// the Debian package name, or the Flatpak application id
    pub pkg: String,
    pub name: String,
    pub summary: String,
    pub developer: String,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    /// `cached:<size>/<file>` (a file below the appstream icons folder), `remote:<url>`, `stock:<name>`, or empty
    pub icon: String,
    /// the newest version offered (Debian: from forge's list)
    pub version: String,
    pub license: String,
    pub homepage: String,
    /// Flathub: the website that vouches for the publisher; empty if not verified
    pub verified_by: String,
    /// a command-line program
    pub cli: bool,
    /// where the details are in the detail file
    pub detail_off: u64,
    pub detail_len: u32,
}

impl Entry {
    pub fn source(&self) -> Source { self.source.unwrap_or(Source::Deb) }
    pub fn key(&self) -> String { app_key(&self.id) }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shot { pub url: String, pub w: u32, pub h: u32, pub caption: String }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Release { pub version: String, pub date: String, pub notes: String }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Detail {
    /// plain text: paragraphs separated by a blank line, list items start with "• "
    pub description: String,
    pub screenshots: Vec<Shot>,
    pub releases: Vec<Release>,
}

/// AppStream's HTML-ish description turned into plain text: `<p>` paragraphs, `<ul>`/`<ol>` items as "• " or
/// "1. ", other tags dropped, the few common entities decoded (the XML reader has decoded its own already)
pub fn html_to_text(html: &str) -> String {
    enum B { P(String), Li(String) }
    let mut blocks: Vec<B> = Vec::new();
    let mut cur = String::new();
    let (mut ordered, mut n, mut in_li) = (false, 0u32, false);
    let flush = |cur: &mut String, blocks: &mut Vec<B>, in_li: bool, ordered: bool, n: u32| {
        let t = cur.trim();
        if !t.is_empty() {
            blocks.push(if in_li { B::Li(if ordered { format!("{n}. {t}") } else { format!("• {t}") }) } else { B::P(t.to_string()) });
        }
        cur.clear();
    };
    let mut chars = html.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            let mut tag = String::new();
            for t in chars.by_ref() { if t == '>' { break; } tag.push(t); }
            let t = tag.trim().trim_end_matches('/').to_lowercase();
            let closing = t.starts_with('/');
            let name = t.trim_start_matches('/').split_whitespace().next().unwrap_or("").to_string();
            match (name.as_str(), closing) {
                ("p", _) | ("br", _) => flush(&mut cur, &mut blocks, in_li, ordered, n),
                ("ul", false) | ("ol", false) => { flush(&mut cur, &mut blocks, in_li, ordered, n); ordered = name == "ol"; n = 0; }
                ("ul", true) | ("ol", true) => { flush(&mut cur, &mut blocks, in_li, ordered, n); in_li = false; }
                ("li", false) => { flush(&mut cur, &mut blocks, in_li, ordered, n); in_li = true; n += 1; }
                ("li", true) => { flush(&mut cur, &mut blocks, in_li, ordered, n); in_li = false; }
                _ => {}
            }
            continue;
        }
        if c.is_whitespace() { if !cur.is_empty() && !cur.ends_with(' ') { cur.push(' '); } } else { cur.push(c); }
    }
    flush(&mut cur, &mut blocks, in_li, ordered, n);
    let mut out = String::new();
    let mut prev_li = false;
    for b in &blocks {
        let (text, li) = match b { B::P(t) => (t, false), B::Li(t) => (t, true) };
        if !out.is_empty() { out.push_str(if li && prev_li { "\n" } else { "\n\n" }); }
        out.push_str(text);
        prev_li = li;
    }
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&nbsp;", " ")
}

/// cut at a character count (never inside a character), with an ellipsis when it was cut
pub fn cap_chars(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n).collect::<String>().trim_end().to_string() + "…" }
}

/// which XDG main category an app belongs to on the Home screen: (id, English title, icon)
pub const MAIN_CATEGORIES: &[(&str, &str, &str, &[&str])] = &[
    ("internet", "Internet", "language", &["Network", "WebBrowser", "Email", "Chat", "InstantMessaging", "FileTransfer", "P2P", "RemoteAccess", "Feed"]),
    ("media", "Sound and video", "play_circle", &["AudioVideo", "Audio", "Video", "Player", "Music", "Recorder", "Midi", "Mixer", "Sequencer", "Tuner", "TV"]),
    ("graphics", "Graphics", "palette", &["Graphics", "2DGraphics", "3DGraphics", "RasterGraphics", "VectorGraphics", "Photography", "Scanning", "OCR", "Viewer"]),
    ("games", "Games", "sports_esports", &["Game", "ArcadeGame", "BoardGame", "CardGame", "LogicGame", "RolePlaying", "Simulation", "SportsGame", "StrategyGame", "Emulator", "KidsGame", "ActionGame", "AdventureGame", "BlocksGame"]),
    ("office", "Office", "edit_note", &["Office", "WordProcessor", "Spreadsheet", "Presentation", "Calendar", "ContactManagement", "Finance", "ProjectManagement", "Publishing", "Dictionary"]),
    ("develop", "Development", "code", &["Development", "IDE", "Debugger", "WebDevelopment", "RevisionControl", "GUIDesigner", "Building", "Profiling", "Translation"]),
    ("education", "Education", "school", &["Education", "Science", "Math", "Astronomy", "Biology", "Chemistry", "Geography", "Physics", "Languages", "Maps", "Electronics", "Engineering", "DataVisualization", "ArtificialIntelligence"]),
    ("system", "System", "settings", &["System", "Settings", "Monitor", "PackageManager", "Security", "Accessibility", "TerminalEmulator", "FileManager", "Filesystem", "HardwareSettings"]),
    ("utility", "Utilities", "build", &["Utility", "Archiving", "Compression", "TextEditor", "Calculator", "Clock", "FileTools", "TextTools"]),
];

/// the Home categories an app's XDG categories fall under (ids of `MAIN_CATEGORIES`), in that table's order
pub fn main_categories_of(cats: &[String]) -> Vec<&'static str> {
    MAIN_CATEGORIES.iter().filter(|(_, _, _, m)| cats.iter().any(|c| m.contains(&c.as_str()))).map(|c| c.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_ignores_case_and_desktop() {
        assert_eq!(app_key("org.gnome.GIMP"), "org.gnome.gimp");
        assert_eq!(app_key("firefox-esr.desktop"), "firefox-esr");
        assert_eq!(app_key(" org.X.Y.desktop "), "org.x.y");
        assert_eq!(app_key("org.desktop.Thing"), "org.desktop.thing");
    }

    #[test]
    fn html_becomes_paragraphs_and_bullets() {
        let h = "<p>First paragraph, with\n      a wrapped line.</p>\n<p>Features</p>\n<ul>\n  <li>One <em>emphasised</em> thing</li>\n  <li>Two</li>\n</ul>\n<p>Last.</p>";
        assert_eq!(html_to_text(h), "First paragraph, with a wrapped line.\n\nFeatures\n\n• One emphasised thing\n• Two\n\nLast.");
    }

    #[test]
    fn ordered_lists_are_numbered() {
        assert_eq!(html_to_text("<ol><li>a</li><li>b</li></ol>"), "1. a\n2. b");
    }

    #[test]
    fn raw_entities_and_odd_tags() {
        assert_eq!(html_to_text("<p>Tom &amp; Jerry<br/>2 &lt; 3</p>"), "Tom & Jerry\n\n2 < 3");
        assert_eq!(html_to_text(""), "");
        assert_eq!(html_to_text("just text"), "just text");
    }

    #[test]
    fn caps_by_characters() {
        assert_eq!(cap_chars("héllo wörld", 5), "héllo…");
        assert_eq!(cap_chars("short", 50), "short");
    }

    #[test]
    fn categories_map_to_home_ids() {
        let c = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(main_categories_of(&c(&["Utility", "Education", "Chat"])), ["internet", "education", "utility"]);
        assert_eq!(main_categories_of(&c(&["Game", "ArcadeGame"])), ["games"]);
        assert!(main_categories_of(&c(&["Nonsense"])).is_empty());
    }
}
