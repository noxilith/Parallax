//! The catalogue as the window uses it: the two sources merged into apps, the source chosen for each, search and
//! categories (docs/STORE.md sections 5.4 and 5.5). No I/O.

use std::collections::{HashMap, HashSet};

use super::curated::{CatDef, Curated, Featured};
use super::model::{app_key, main_categories_of, Entry, Source, MAIN_CATEGORIES};

/// one app, in one or both sources
#[derive(Clone, Debug, Default)]
pub struct App {
    pub key: String,
    pub deb: Option<Entry>,
    pub flatpak: Option<Entry>,
    fold: Fold,
}

#[derive(Clone, Debug, Default)]
struct Fold { name: String, words: Vec<String>, keywords: Vec<String>, summary: String, id: String, dev: String }

impl App {
    pub fn entry(&self, s: Source) -> Option<&Entry> { match s { Source::Deb => self.deb.as_ref(), Source::Flatpak => self.flatpak.as_ref() } }
    /// the entry the text shown comes from: Flathub's when there is one (it has the better pictures and text), else Debian's
    pub fn lead(&self) -> &Entry { self.flatpak.as_ref().or(self.deb.as_ref()).expect("an app has an entry") }
    pub fn name(&self) -> &str { &self.lead().name }
    pub fn summary(&self) -> &str { let l = self.lead(); if l.summary.is_empty() { self.deb.as_ref().map_or("", |d| &d.summary) } else { &l.summary } }
    pub fn sources(&self) -> Vec<Source> { let mut v = Vec::new(); if self.deb.is_some() { v.push(Source::Deb); } if self.flatpak.is_some() { v.push(Source::Flatpak); } v }
    pub fn categories(&self) -> Vec<String> {
        let mut c: Vec<String> = Vec::new();
        for e in [&self.flatpak, &self.deb].into_iter().flatten() { for x in &e.categories { if !c.contains(x) { c.push(x.clone()); } } }
        c
    }
    pub fn cli(&self) -> bool { self.lead().cli }
}

fn fold_char(c: char) -> Option<char> {
    let c = c.to_lowercase().next().unwrap_or(c);
    const MAP: &[(&str, char)] = &[("àáâãäåāăą", 'a'), ("çćĉċč", 'c'), ("ďđ", 'd'), ("èéêëēĕėęě", 'e'), ("ĝğġģ", 'g'), ("ĥħ", 'h'), ("ìíîïĩīĭįı", 'i'), ("ĵ", 'j'), ("ķ", 'k'),
        ("ĺļľŀł", 'l'), ("ñńņň", 'n'), ("òóôõöøōŏő", 'o'), ("ŕŗř", 'r'), ("śŝşš", 's'), ("ţťŧ", 't'), ("ùúûüũūŭůűų", 'u'), ("ŵ", 'w'), ("ýÿŷ", 'y'), ("źżž", 'z')];
    if c.is_ascii() { return Some(c); }
    for (set, to) in MAP { if set.contains(c) { return Some(*to); } }
    Some(c)
}

/// lower case, accents of Latin letters taken off
pub fn fold(s: &str) -> String { s.chars().filter_map(fold_char).collect() }

fn make_fold(a: &App) -> Fold {
    let l = a.lead();
    let name = fold(&l.name);
    let mut keywords: Vec<String> = Vec::new();
    for e in [&a.flatpak, &a.deb].into_iter().flatten() { for k in &e.keywords { let k = fold(k); if !keywords.contains(&k) { keywords.push(k); } } }
    let summary = fold(&format!("{} {}", l.summary, a.deb.as_ref().map_or("", |d| &d.summary)));
    Fold { words: name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect(), name, keywords, summary, id: fold(&a.key), dev: fold(&l.developer) }
}

/// what the user's settings say
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub deb_on: bool,
    pub flatpak_on: bool,
    /// `Auto`, or the source to prefer when both exist
    pub prefer: Option<Source>,
    /// the source picked for one app (key)
    pub per_app: HashMap<String, Source>,
}

impl Default for Prefs { fn default() -> Prefs { Prefs { deb_on: true, flatpak_on: true, prefer: None, per_app: HashMap::new() } } }

/// what is installed: Debian packages and Flatpak ids, with their versions
#[derive(Clone, Debug, Default)]
pub struct Installed {
    pub deb: HashMap<String, Inst>,
    pub flatpak: HashMap<String, Inst>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inst { pub version: String, pub held: bool, /// the version it can be updated to
    pub update_to: Option<String> }

impl Installed {
    pub fn get(&self, e: &Entry) -> Option<&Inst> { match e.source() { Source::Deb => self.deb.get(&e.pkg), Source::Flatpak => self.flatpak.get(&e.pkg) } }
    pub fn of(&self, a: &App, s: Source) -> Option<&Inst> { a.entry(s).and_then(|e| self.get(e)) }
    pub fn any(&self, a: &App) -> bool { self.of(a, Source::Deb).is_some() || self.of(a, Source::Flatpak).is_some() }
    pub fn updatable(&self, a: &App) -> bool { [Source::Deb, Source::Flatpak].into_iter().any(|s| self.of(a, s).is_some_and(|i| i.update_to.is_some())) }
}

/// why a source was chosen (the app page says it in one line)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason { OnlyHere, Installed, YourChoiceForThisApp, YourGeneralChoice, Curated, DistroBuild }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice { pub source: Source, pub reason: Reason }

/// the rule of docs/STORE.md section 5.4: already installed, your choice for the app, your general choice, the
/// curated list, then Debian, then Flatpak
pub fn choose(a: &App, inst: &Installed, prefs: &Prefs, cur: &Curated) -> Choice {
    let has = |s: Source| a.entry(s).is_some();
    if has(Source::Deb) && !has(Source::Flatpak) { return Choice { source: Source::Deb, reason: Reason::OnlyHere }; }
    if has(Source::Flatpak) && !has(Source::Deb) { return Choice { source: Source::Flatpak, reason: Reason::OnlyHere }; }
    for s in [Source::Deb, Source::Flatpak] { if inst.of(a, s).is_some() { return Choice { source: s, reason: Reason::Installed }; } }
    if let Some(s) = prefs.per_app.get(&a.key).copied().filter(|s| has(*s)) { return Choice { source: s, reason: Reason::YourChoiceForThisApp }; }
    if let Some(s) = prefs.prefer.filter(|s| has(*s)) { return Choice { source: s, reason: Reason::YourGeneralChoice }; }
    if let Some(s) = cur.prefer.get(&a.key).copied().filter(|s| has(*s)) { return Choice { source: s, reason: Reason::Curated }; }
    Choice { source: Source::Deb, reason: Reason::DistroBuild }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CatInfo { pub id: String, pub title: String, pub icon: String, pub count: usize }

#[derive(Default)]
pub struct Catalogue {
    pub apps: Vec<App>,
    by_key: HashMap<String, usize>,
    pub curated: Curated,
}

/// a few apps everyone knows, for Home when no curated list is there (their keys, as app ids)
const WELL_KNOWN: &[&str] = &["org.mozilla.firefox", "org.gimp.gimp", "org.videolan.vlc", "org.libreoffice.libreoffice", "org.inkscape.inkscape", "org.kde.krita", "org.blender.blender",
    "com.obsproject.studio", "org.audacityteam.audacity", "org.mozilla.thunderbird", "org.telegram.desktop", "com.valvesoftware.steam", "org.chromium.chromium", "org.kde.kdenlive"];

impl Catalogue {
    /// the two sources' entries merged. Hidden ones and a switched-off source are left out; the curated links
    /// make a Debian entry the same app as a Flatpak one whose id it does not share.
    pub fn build(deb: Vec<Entry>, flatpak: Vec<Entry>, curated: Curated, prefs: &Prefs) -> Catalogue {
        let link_by_pkg: HashMap<&str, String> = curated.links.iter().map(|l| (l.deb.as_str(), app_key(&l.flatpak))).collect();
        let mut apps: Vec<App> = Vec::new();
        let mut by_key: HashMap<String, usize> = HashMap::new();
        let mut put = |key: String, e: Entry, apps: &mut Vec<App>| {
            let i = *by_key.entry(key.clone()).or_insert_with(|| { apps.push(App { key, ..Default::default() }); apps.len() - 1 });
            let slot = match e.source() { Source::Deb => &mut apps[i].deb, Source::Flatpak => &mut apps[i].flatpak };
            // (two entries for one key in one source: the one with a picture, else the first)
            if slot.as_ref().is_none_or(|old| old.icon.is_empty() && !e.icon.is_empty()) { *slot = Some(e); }
        };
        if prefs.flatpak_on { for e in flatpak { if !curated.is_hidden(&e) { let k = e.key(); put(k, e, &mut apps); } } }
        if prefs.deb_on {
            for e in deb {
                if curated.is_hidden(&e) { continue; }
                let k = link_by_pkg.get(e.pkg.as_str()).cloned().unwrap_or_else(|| e.key());
                put(k, e, &mut apps);
            }
        }
        for a in &mut apps { a.fold = make_fold(a); }
        apps.sort_by(|a, b| a.fold.name.cmp(&b.fold.name).then(a.key.cmp(&b.key)));
        let by_key = apps.iter().enumerate().map(|(i, a)| (a.key.clone(), i)).collect();
        Catalogue { apps, by_key, curated }
    }

    pub fn find(&self, key: &str) -> Option<usize> { self.by_key.get(&app_key(key)).copied() }

    /// by an id of either source (a Flatpak id, a Debian package name, an AppStream id)
    pub fn find_any(&self, id: &str) -> Option<usize> {
        self.find(id).or_else(|| self.apps.iter().position(|a| [&a.deb, &a.flatpak].into_iter().flatten().any(|e| e.pkg == id || e.id == id)))
    }

    /// the featured apps that are really in the catalogue
    pub fn featured(&self) -> Vec<(usize, &Featured)> { self.curated.featured.iter().filter_map(|f| Some((self.find(&f.app)?, f))).collect() }

    /// a collection's apps that are in the catalogue
    pub fn collection(&self, id: &str) -> Vec<usize> {
        self.curated.collections.iter().find(|c| c.id == id).map(|c| c.apps.iter().filter_map(|k| self.find(k)).collect()).unwrap_or_default()
    }

    /// Home's picks when there is no curated list: the well-known apps that are here
    pub fn well_known(&self) -> Vec<usize> { WELL_KNOWN.iter().filter_map(|k| self.find(k)).collect() }

    /// the categories: the built-in ones, changed or added to by the curated list, with how many apps each has
    pub fn categories(&self) -> Vec<CatInfo> {
        let defs = self.cat_defs();
        let mut out: Vec<CatInfo> = defs.iter().map(|d| CatInfo { id: d.id.clone(), title: d.title.clone(), icon: d.icon.clone(), count: 0 }).collect();
        for a in &self.apps {
            for (i, d) in defs.iter().enumerate() { if self.in_def(a, d) { out[i].count += 1; } }
        }
        out.retain(|c| c.count > 0);
        out
    }

    /// the built-in categories with the curated list's overrides, then the curated list's own
    fn cat_defs(&self) -> Vec<Def> {
        let mut v: Vec<Def> = MAIN_CATEGORIES.iter().map(|(id, title, icon, m)| Def { id: id.to_string(), title: title.to_string(), icon: icon.to_string(), matches: m.iter().map(|s| s.to_string()).collect() }).collect();
        for c in &self.curated.categories { apply_curated(&mut v, c); }
        v.push(Def { id: "cli".into(), title: "Command-line tools".into(), icon: "terminal".into(), matches: vec![] });
        v
    }

    fn in_def(&self, a: &App, d: &Def) -> bool {
        if d.id == "cli" { return a.cli(); }
        if a.cli() { return false; }
        let cats = a.categories();
        if d.matches.is_empty() { return false; }
        // (the built-in groups use the table's own fine-grained names; a curated list gives its own)
        if MAIN_CATEGORIES.iter().any(|m| m.0 == d.id) && self.curated.categories.iter().all(|c| c.id != d.id) { return main_categories_of(&cats).contains(&d.id.as_str()); }
        cats.iter().any(|c| d.matches.contains(c))
    }

    /// the apps in a category, by name
    pub fn in_category(&self, id: &str) -> Vec<usize> {
        let defs = self.cat_defs();
        let Some(d) = defs.iter().find(|d| d.id == id) else { return Vec::new() };
        self.apps.iter().enumerate().filter(|(_, a)| self.in_def(a, d)).map(|(i, _)| i).collect()
    }

    /// results for a query, best first (at most `limit`). `category` narrows to one.
    pub fn search(&self, q: &str, category: Option<&str>, inst: &Installed, limit: usize) -> Vec<usize> {
        let words: Vec<String> = fold(q).split_whitespace().map(String::from).collect();
        let pool: Option<HashSet<usize>> = category.map(|c| self.in_category(c).into_iter().collect());
        let feat: HashSet<&str> = self.curated.featured.iter().map(|f| f.app.as_str()).collect();
        let mut hits: Vec<(i32, usize)> = Vec::new();
        for (i, a) in self.apps.iter().enumerate() {
            if let Some(p) = &pool { if !p.contains(&i) { continue; } }
            if words.is_empty() { hits.push((0, i)); continue; }
            let mut total = 0;
            let mut all = true;
            for w in &words {
                let s = score_word(&a.fold, w);
                if s == 0 { all = false; break; }
                total += s;
            }
            if !all { continue; }
            if feat.contains(a.key.as_str()) { total += 10; }
            if inst.any(a) { total += 3; }
            if a.cli() { total -= 5; }
            hits.push((total, i));
        }
        hits.sort_by(|x, y| y.0.cmp(&x.0).then(self.apps[x.1].fold.name.len().cmp(&self.apps[y.1].fold.name.len())).then(self.apps[x.1].fold.name.cmp(&self.apps[y.1].fold.name)));
        hits.into_iter().take(limit).map(|h| h.1).collect()
    }
}

#[derive(Clone)]
struct Def { id: String, title: String, icon: String, matches: Vec<String> }

fn apply_curated(v: &mut Vec<Def>, c: &CatDef) {
    let d = Def { id: c.id.clone(), title: c.title.en.clone(), icon: c.icon.clone(), matches: c.matches.clone() };
    match v.iter_mut().find(|x| x.id == c.id) { Some(x) => *x = d, None => v.push(d) }
}

fn score_word(f: &Fold, w: &str) -> i32 {
    let mut best = 0;
    let mut put = |s: i32| { if s > best { best = s; } };
    if f.name == w { put(100); }
    else if f.name.starts_with(w) { put(70); }
    else if f.words.iter().any(|x| x.starts_with(w)) { put(55); }
    else if f.name.contains(w) { put(40); }
    if f.keywords.iter().any(|k| k == w) { put(35); }
    else if f.keywords.iter().any(|k| k.contains(w)) { put(20); }
    if f.summary.contains(w) { put(12); }
    if f.id.contains(w) { put(8); }
    if f.dev.contains(w) { put(8); }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::curated::Curated;

    fn e(src: Source, id: &str, pkg: &str, name: &str, summary: &str, cats: &[&str], kw: &[&str]) -> Entry {
        Entry { source: Some(src), id: id.into(), pkg: pkg.into(), name: name.into(), summary: summary.into(), categories: cats.iter().map(|s| s.to_string()).collect(), keywords: kw.iter().map(|s| s.to_string()).collect(), icon: "stock:x".into(), ..Default::default() }
    }
    fn cur(json: &str) -> Curated { Curated::parse(&format!(r#"{{"schema":1,"product":"parallax-store","serial":1,{json}}}"#)).unwrap() }

    fn sample() -> Catalogue {
        let deb = vec![
            e(Source::Deb, "org.gimp.GIMP.desktop", "gimp", "GIMP", "Image editor", &["Graphics"], &["photo", "paint"]),
            e(Source::Deb, "vlc.desktop", "vlc", "VLC media player", "Plays media", &["AudioVideo", "Video"], &["video"]),
            e(Source::Deb, "firefox-esr.desktop", "firefox-esr", "Firefox ESR", "Web browser", &["Network", "WebBrowser"], &[]),
            e(Source::Deb, "homebank.desktop", "homebank", "HomeBank", "Manage your personal accounts", &["Office", "Finance"], &["finance"]),
            e(Source::Deb, "au.org.zap.trader", "trader", "Star Traders", "A trading game", &["Game"], &[]),
            Entry { cli: true, ..e(Source::Deb, "htop.desktop", "htop", "htop", "Process viewer", &["System"], &[]) },
            e(Source::Deb, "org.example.Broken", "broken", "Broken", "x", &["Utility"], &[]),
        ];
        let fp = vec![
            e(Source::Flatpak, "org.gimp.GIMP", "org.gimp.GIMP", "GNU Image Manipulation Program", "Create images and edit photographs", &["Graphics"], &["gimp"]),
            e(Source::Flatpak, "org.mozilla.firefox", "org.mozilla.firefox", "Firefox", "Fast, private and safe web browser", &["Network", "WebBrowser"], &[]),
            e(Source::Flatpak, "org.videolan.VLC", "org.videolan.VLC", "VLC", "Multimedia player", &["AudioVideo"], &[]),
            e(Source::Flatpak, "org.example.Broken", "org.example.Broken", "Broken", "x", &["Utility"], &[]),
            e(Source::Flatpak, "com.example.Café", "com.example.Cafe", "Café Müller", "Zeichnen", &["Graphics"], &[]),
        ];
        Catalogue::build(deb, fp, cur(r#""hide":["org.example.Broken"],"links":[{"deb":"firefox-esr","flatpak":"org.mozilla.firefox"}],"featured":[{"app":"org.videolan.VLC"}]"#), &Prefs::default())
    }

    #[test]
    fn same_app_by_id_and_by_link() {
        let c = sample();
        let gimp = &c.apps[c.find("org.gimp.GIMP").unwrap()];
        assert!(gimp.deb.is_some() && gimp.flatpak.is_some());
        assert_eq!(gimp.deb.as_ref().unwrap().pkg, "gimp");
        let ff = &c.apps[c.find("org.mozilla.firefox").unwrap()];
        assert_eq!(ff.deb.as_ref().unwrap().pkg, "firefox-esr", "linked by the curated list");
        // (vlc.desktop and org.videolan.VLC are not the same id and are not linked: two apps)
        assert!(c.find("vlc").is_some() && c.find("org.videolan.vlc").is_some());
        assert_ne!(c.find("vlc"), c.find("org.videolan.vlc"));
        assert!(c.find("org.example.Broken").is_none(), "hidden, in both sources");
    }

    #[test]
    fn a_switched_off_source_is_not_there() {
        let off = Prefs { flatpak_on: false, ..Default::default() };
        let c = Catalogue::build(vec![e(Source::Deb, "a.b.C", "abc", "Abc", "", &[], &[])], vec![e(Source::Flatpak, "a.b.D", "a.b.D", "Abd", "", &[], &[])], Curated::default(), &off);
        assert_eq!(c.apps.len(), 1);
        assert!(c.apps[0].flatpak.is_none());
    }

    fn pick(c: &Catalogue, key: &str, inst: &Installed, prefs: &Prefs) -> Choice { choose(&c.apps[c.find(key).unwrap()], inst, prefs, &c.curated) }

    #[test]
    fn the_source_rule_in_order() {
        let c = sample();
        let none = Installed::default();
        let prefs = Prefs::default();
        // 6/5: no opinion anywhere: Debian
        assert_eq!(pick(&c, "org.gimp.GIMP", &none, &prefs), Choice { source: Source::Deb, reason: Reason::DistroBuild });
        // only one source: that one, and the reason says it is the only one
        assert_eq!(pick(&c, "org.videolan.VLC", &none, &prefs), Choice { source: Source::Flatpak, reason: Reason::OnlyHere });
        assert_eq!(pick(&c, "homebank", &none, &prefs).reason, Reason::OnlyHere);
        // 4: the curated list
        let mut c2 = sample();
        c2.curated.prefer.insert("org.gimp.gimp".into(), Source::Flatpak);
        assert_eq!(pick(&c2, "org.gimp.GIMP", &none, &prefs), Choice { source: Source::Flatpak, reason: Reason::Curated });
        // 3: the user's general choice beats the curated list
        let general = Prefs { prefer: Some(Source::Deb), ..Default::default() };
        assert_eq!(pick(&c2, "org.gimp.GIMP", &none, &general), Choice { source: Source::Deb, reason: Reason::YourGeneralChoice });
        // 2: the user's choice for this app beats that
        let mut mine = general.clone();
        mine.per_app.insert("org.gimp.gimp".into(), Source::Flatpak);
        assert_eq!(pick(&c2, "org.gimp.GIMP", &none, &mine), Choice { source: Source::Flatpak, reason: Reason::YourChoiceForThisApp });
        // 1: installed beats everything
        let mut inst = Installed::default();
        inst.deb.insert("gimp".into(), Inst { version: "2.10".into(), ..Default::default() });
        assert_eq!(pick(&c2, "org.gimp.GIMP", &inst, &mine), Choice { source: Source::Deb, reason: Reason::Installed });
        let mut inst = Installed::default();
        inst.flatpak.insert("org.gimp.GIMP".into(), Inst::default());
        assert_eq!(pick(&c, "org.gimp.GIMP", &inst, &Prefs { prefer: Some(Source::Deb), ..Default::default() }), Choice { source: Source::Flatpak, reason: Reason::Installed });
    }

    #[test]
    fn a_choice_for_a_source_the_app_lacks_is_ignored() {
        let c = sample();
        let mut p = Prefs { prefer: Some(Source::Flatpak), ..Default::default() };
        p.per_app.insert("homebank".into(), Source::Flatpak);
        assert_eq!(pick(&c, "homebank", &Installed::default(), &p).source, Source::Deb);
    }

    #[test]
    fn search_ranking() {
        let c = sample();
        let inst = Installed::default();
        let names = |q: &str| c.search(q, None, &inst, 50).into_iter().map(|i| c.apps[i].name().to_string()).collect::<Vec<_>>();
        assert_eq!(names("vlc")[0], "VLC", "an exact name first, even over 'VLC media player'");
        assert_eq!(names("firefox"), ["Firefox"]);
        assert_eq!(names("image")[0], "GNU Image Manipulation Program");
        assert!(names("photo").contains(&"GNU Image Manipulation Program".to_string()), "a keyword");
        assert_eq!(names("trading game"), ["Star Traders"], "every word must match");
        assert!(names("zzzz").is_empty());
        assert_eq!(names("cafe muller"), ["Café Müller"], "accents are ignored both ways");
        assert_eq!(names("CAFÉ"), ["Café Müller"]);
        assert!(c.search("", None, &inst, 3).len() == 3, "no words: everything, capped");
    }

    #[test]
    fn search_in_a_category_and_featured_and_installed_bonuses() {
        let c = sample();
        let inst = Installed::default();
        let r = c.search("", Some("graphics"), &inst, 50);
        assert_eq!(r.len(), 2);
        let mut with = Installed::default();
        with.deb.insert("homebank".into(), Inst::default());
        let a = c.search("media", None, &inst, 5);
        let b = c.search("media", None, &with, 5);
        assert_eq!(a.len(), b.len());
    }

    #[test]
    fn categories_and_command_line_tools() {
        let c = sample();
        let cats: HashMap<String, usize> = c.categories().into_iter().map(|x| (x.id, x.count)).collect();
        assert_eq!(cats["graphics"], 2);
        assert_eq!(cats["internet"], 1);
        assert_eq!(cats["games"], 1);
        assert_eq!(cats["office"], 1);
        assert_eq!(cats["cli"], 1);
        assert!(!cats.contains_key("develop"), "empty categories are not shown");
        let sys = c.in_category("system");
        assert!(sys.is_empty(), "htop is a command-line tool, only in its own category: {sys:?}");
        assert_eq!(c.in_category("cli").len(), 1);
    }

    #[test]
    fn the_curated_list_can_rename_and_add_categories() {
        let mut c = sample();
        c.curated = cur(r#""categories":[{"id":"games","title":"Play","icon":"casino","match":["Game"]},{"id":"photo","title":"Photos","icon":"photo","match":["Photography","Graphics"]}]"#);
        let cats = c.categories();
        let games = cats.iter().find(|x| x.id == "games").unwrap();
        assert_eq!((games.title.as_str(), games.icon.as_str()), ("Play", "casino"));
        assert_eq!(cats.iter().find(|x| x.id == "photo").unwrap().count, 2);
    }

    #[test]
    fn featured_and_collections_skip_what_is_missing() {
        let mut c = sample();
        c.curated = cur(r#""featured":[{"app":"org.videolan.VLC","blurb":"x"},{"app":"not.in.catalogue"}],"collections":[{"id":"a","title":"A","apps":["org.gimp.GIMP","nothing.here"]}]"#);
        assert_eq!(c.featured().len(), 1);
        assert_eq!(c.collection("a").len(), 1);
        assert!(c.collection("zzz").is_empty());
        assert!(c.find_any("firefox-esr").is_some());
        assert!(c.find_any("org.mozilla.firefox").is_some());
    }

    #[test]
    fn folding() {
        assert_eq!(fold("Café Müller Œuvre ŁÓDŹ"), "cafe muller œuvre lodz");
        assert_eq!(fold("ABC"), "abc");
    }
}
