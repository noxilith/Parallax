//! The Parallax Store window (docs/STORE.md): Home, search results, an app's page, Installed, Updates and the
//! Store's settings, in the shell's own style (the AppImages window is the template: a panel, a state, a `paint`
//! that fills a buffer and returns hit rectangles). The data and the jobs are `store/`; this file is the state of
//! the window, what it draws, and what a press or a key asks for (`Cmd`), which main.rs carries out.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use smithay_client_toolkit::seat::keyboard::Keysym;
use tiny_skia::{Pixmap, PixmapMut};

use crate::cc::glyph_f;
use crate::draw::Painter;
use crate::i18n::{tr, trf};
use crate::store::cache::{self, Paths};
use crate::store::catalogue::{choose, App, Choice, Installed, Reason};
use crate::store::jobs::{self, Event, Job, Kind, Queue, State as JobState};
use crate::store::model::{Entry, Source, MAIN_CATEGORIES};
use crate::store::session::{self, Cfg, Loaded, Page};

pub const W: u32 = 1040;
pub const H: u32 = 720;
const RAIL_W: f32 = 188.0;
const FIELD_H: f32 = 44.0;
/// how long the first press of Remove waits for the second
const CONFIRM_SECS: u64 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Screen { Home, Results, App(usize), Installed, Updates, Settings }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Close,
    Rail(u8),
    Search,
    Clear,
    Back,
    /// a category (index into the categories shown)
    Cat(usize),
    /// open an app's page (an index into the catalogue)
    Open(usize),
    FeatPrev,
    FeatNext,
    Install(usize, Source),
    Remove(usize, Source),
    Update(usize, Source),
    Launch(usize, Source),
    PickSource(Source),
    Shot(usize),
    Homepage,
    UpdateAll,
    CheckNow,
    Refresh,
    ClearCache,
    /// 0 Debian, 1 Flatpak, 2 auto-update, 3 system packages
    Toggle(u8),
    /// 0 automatic, 1 Debian, 2 Flatpak
    Prefer(u8),
    AddFlathub,
    Cancel(u64),
    Dismiss(u64),
}

/// what the window asks of main.rs
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Close,
    Redraw,
    /// load the catalogue from the cache (a thread)
    Load,
    /// ask forge and flatpak what is installed (a thread)
    Installed,
    /// bring the catalogues up to date (a thread); true: even if not stale
    Refresh(bool),
    /// the app's page data (a thread)
    Page(usize),
    /// start whatever jobs are ready
    Jobs,
    /// start an installed app (its desktop id)
    Start(String),
    OpenUrl(String),
    AddFlathub,
    /// fetch these pictures (address, file)
    Fetch(Vec<(String, PathBuf)>),
    Write(&'static str, serde_json::Value),
    ClearCache,
    /// forge's plan for removing this package, for the app's page (a thread)
    Plan(String),
    /// stop a running Flatpak job
    Interrupt(u64),
}

/// what a thread sends back
pub enum Msg {
    Loaded(Box<Loaded>),
    Installed(Installed, Vec<String>, Env),
    Refreshed(Vec<String>, Vec<String>),
    Page(String, Box<Page>),
    Plan(String, Vec<String>),
    Picture,
    Job(Event),
    FlathubAdded(Result<(), String>),
}

/// what this computer has to work with
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Env { pub helper: bool, pub flatpak: bool, pub forge: bool, pub flathub: bool }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Load { Loading, Ready }

pub struct State {
    pub screen: Screen,
    back: Vec<Screen>,
    pub query: String,
    pub cat: Option<String>,
    pub load: Load,
    pub data: Option<Arc<Loaded>>,
    pub installed: Installed,
    pub notes: Vec<String>,
    pub env: Env,
    pub queue: Queue,
    pub results: Vec<usize>,
    pub scroll: f32,
    pub max_scroll: f32,
    pub glide: crate::draw::Glide,
    pub hover: Option<Hit>,
    pub focus: Option<Hit>,
    pub page: Option<(String, Page)>,
    pub shot: usize,
    /// the source picked on the open app's page (this session)
    page_pick: Option<Source>,
    pub also_removes: Option<(String, Vec<String>)>,
    pub confirm: Option<(Hit, Instant)>,
    pub feat: usize,
    pub refreshing: bool,
    pub cfg: Cfg,
    pub online: bool,
    pub paths: Paths,
    pics: HashMap<(PathBuf, u32, u32), Option<Pixmap>>,
    asked: HashSet<String>,
    /// pictures the last paint wanted and has not got
    pub wanted: Vec<(String, PathBuf)>,
    icons: Option<crate::icons::Icons>,
    pub opened: Instant,
    /// the last paint's hits, for Tab
    pub hits: Vec<(f32, f32, f32, f32, Hit)>,
    pub flathub_msg: Option<String>,
    /// an app (its id) to open as soon as the catalogue is there (`parallax store app <id>`)
    pub pending: Option<String>,
}

impl State {
    pub fn new(cfg: Cfg, online: bool) -> State {
        State {
            screen: Screen::Home, back: Vec::new(), query: String::new(), cat: None, load: Load::Loading, data: None, installed: Installed::default(), notes: Vec::new(),
            env: Env::default(), queue: Queue::default(), results: Vec::new(), scroll: 0.0, max_scroll: 0.0, glide: Default::default(), hover: None, focus: None, page: None, shot: 0, page_pick: None,
            also_removes: None, confirm: None, feat: 0, refreshing: false, cfg, online, paths: Paths::new(Paths::default_root()), pics: HashMap::new(), asked: HashSet::new(), wanted: Vec::new(),
            icons: None, opened: Instant::now(), hits: Vec::new(), flathub_msg: None, pending: None,
        }
    }

    pub fn working(&self) -> bool { self.load == Load::Loading || self.refreshing || self.queue.active() > 0 }

    fn go(&mut self, s: Screen) {
        if self.screen != s { self.back.push(self.screen); if self.back.len() > 20 { self.back.remove(0); } }
        self.screen = s;
        self.scroll = 0.0;
        self.glide.go(0.0, false);
        self.focus = None;
    }

    /// one step back: the screen before, or an emptied search, or nothing (false: the window should close)
    pub fn back(&mut self) -> bool {
        if self.confirm.take().is_some() { return true; }
        if let Some(s) = self.back.pop() { self.screen = s; self.scroll = 0.0; self.glide.go(0.0, false); self.focus = None; return true; }
        if !self.query.is_empty() || self.cat.is_some() { self.query.clear(); self.cat = None; self.screen = Screen::Home; return true; }
        if self.screen != Screen::Home { self.screen = Screen::Home; return true; }
        false
    }

    pub fn research(&mut self) {
        let Some(d) = &self.data else { self.results.clear(); return };
        self.results = d.cat.search(&self.query, self.cat.as_deref(), &self.installed, 200);
    }

    /// something typed (or deleted) in the search box
    pub fn typed_changed(&mut self) -> Vec<Cmd> {
        self.scroll = 0.0;
        self.glide.go(0.0, false);
        if self.screen != Screen::Installed {
            if self.query.trim().is_empty() && self.cat.is_none() { if matches!(self.screen, Screen::Results) { self.screen = Screen::Home; } }
            else if !matches!(self.screen, Screen::Results) { self.go(Screen::Results); }
        }
        self.research();
        vec![Cmd::Redraw]
    }

    pub fn app(&self, i: usize) -> Option<&App> { self.data.as_ref()?.cat.apps.get(i) }

    pub fn choice(&self, a: &App) -> Choice {
        match &self.data {
            Some(d) => choose(a, &self.installed, &self.cfg.prefs, &d.cat.curated),
            None => Choice { source: a.sources().first().copied().unwrap_or(Source::Deb), reason: Reason::OnlyHere },
        }
    }

    /// which source the page is showing: the choice, unless this session's pick says otherwise
    fn shown_source(&self, a: &App) -> Source { self.page_pick.filter(|s| a.entry(*s).is_some()).unwrap_or_else(|| self.choice(a).source) }

    pub fn job_for(&self, a: &App) -> Option<&Job> {
        [Source::Deb, Source::Flatpak].into_iter().filter_map(|s| a.entry(s)).find_map(|e| self.queue.working_on(e.source(), &e.pkg))
    }

    /// the entries of the open app page's source
    fn entry_of<'a>(&self, a: &'a App) -> Option<&'a Entry> { a.entry(self.shown_source(a)) }

    // ── presses and keys ──

    pub fn press(&mut self, hit: Hit) -> Vec<Cmd> {
        self.focus = Some(hit);
        // (any other press takes the question back)
        if !matches!(hit, Hit::Remove(..)) { self.confirm = None; }
        let mut cmds = Vec::new();
        match hit {
            Hit::Close => cmds.push(Cmd::Close),
            Hit::Rail(i) => {
                let to = match i { 0 => Screen::Home, 1 => Screen::Installed, 2 => Screen::Updates, _ => Screen::Settings };
                self.query.clear();
                self.cat = None;
                self.back.clear();
                self.go(to);
                self.screen = to;
                if to == Screen::Installed || to == Screen::Updates { cmds.push(Cmd::Installed); }
            }
            Hit::Search | Hit::Clear => { if hit == Hit::Clear { self.query.clear(); self.cat = None; self.research(); if matches!(self.screen, Screen::Results) { self.screen = Screen::Home; } } }
            Hit::Back => { if !self.back() { cmds.push(Cmd::Close); } }
            Hit::Cat(i) => {
                let id = self.data.as_ref().and_then(|d| d.cat.categories().get(i).map(|c| c.id.clone()));
                if let Some(id) = id { self.cat = Some(id); self.query.clear(); self.research(); self.go(Screen::Results); }
            }
            Hit::Open(i) => {
                self.page = None;
                self.shot = 0;
                self.page_pick = None;
                self.also_removes = None;
                self.go(Screen::App(i));
                cmds.push(Cmd::Page(i));
            }
            Hit::FeatPrev => { let n = self.data.as_ref().map_or(0, |d| d.cat.featured().len()).max(1); self.feat = (self.feat + n - 1) % n; }
            Hit::FeatNext => { let n = self.data.as_ref().map_or(0, |d| d.cat.featured().len()).max(1); self.feat = (self.feat + 1) % n; }
            Hit::Install(i, s) => self.job(i, s, Kind::Install, &mut cmds),
            Hit::Update(i, s) => self.job(i, s, Kind::Update, &mut cmds),
            Hit::Remove(i, s) => {
                // (twice: the first press asks, for a few seconds)
                if self.confirm.is_some_and(|(h, t)| h == hit && t.elapsed().as_secs() < CONFIRM_SECS) { self.confirm = None; self.job(i, s, Kind::Remove, &mut cmds); }
                else {
                    self.confirm = Some((hit, Instant::now()));
                    if s == Source::Deb { if let Some(e) = self.app(i).and_then(|a| a.deb.as_ref()) { cmds.push(Cmd::Plan(e.pkg.clone())); } }
                }
            }
            Hit::Launch(i, s) => {
                if let Some(e) = self.app(i).and_then(|a| a.entry(s)) { cmds.push(Cmd::Start(if s == Source::Flatpak { e.pkg.clone() } else { e.id.clone() })); }
            }
            Hit::PickSource(s) => {
                if let Screen::App(i) = self.screen {
                    self.page_pick = Some(s);
                    if let Some(a) = self.app(i) { let key = a.key.clone(); cmds.push(Cmd::Write("prefer", serde_json::json!({ key: match s { Source::Deb => "deb", Source::Flatpak => "flatpak" } }))); }
                    self.also_removes = None;
                }
            }
            Hit::Shot(k) => self.shot = k,
            Hit::Homepage => { if let Some(u) = self.page.as_ref().map(|p| p.1.homepage.clone()).filter(|u| crate::store::fetch::https_ok(u) || u.starts_with("http://")) { cmds.push(Cmd::OpenUrl(u)); } }
            Hit::UpdateAll => {
                for s in [Source::Deb, Source::Flatpak] {
                    let on = match s { Source::Deb => self.cfg.prefs.deb_on && self.env.forge, Source::Flatpak => self.cfg.prefs.flatpak_on && self.env.flatpak };
                    let waiting = match s { Source::Deb => self.installed.deb.values().any(|i| i.update_to.is_some()), Source::Flatpak => self.installed.flatpak.values().any(|i| i.update_to.is_some()) };
                    if on && waiting && self.queue.enqueue(Kind::UpdateAll, s, vec![], &tr("everything")).is_ok() { cmds.push(Cmd::Jobs); }
                }
            }
            Hit::CheckNow => {
                if self.cfg.prefs.deb_on && self.env.forge && self.queue.enqueue(Kind::Check, Source::Deb, vec![], &tr("the lists")).is_ok() { cmds.push(Cmd::Jobs); }
                cmds.push(Cmd::Refresh(true));
                self.refreshing = true;
            }
            Hit::Refresh => { cmds.push(Cmd::Refresh(true)); self.refreshing = true; }
            Hit::ClearCache => { cmds.push(Cmd::ClearCache); }
            Hit::Toggle(k) => {
                let (key, now) = match k { 0 => ("deb", self.cfg.prefs.deb_on), 1 => ("flatpak", self.cfg.prefs.flatpak_on), 2 => ("autoUpdate", self.cfg.auto_update), _ => ("showSystem", self.cfg.show_system) };
                match k { 0 => self.cfg.prefs.deb_on = !now, 1 => self.cfg.prefs.flatpak_on = !now, 2 => self.cfg.auto_update = !now, _ => self.cfg.show_system = !now }
                cmds.push(Cmd::Write(key, (!now).into()));
                if k < 2 { cmds.push(Cmd::Load); self.load = Load::Loading; }
            }
            Hit::Prefer(k) => {
                self.cfg.prefs.prefer = match k { 1 => Some(Source::Deb), 2 => Some(Source::Flatpak), _ => None };
                cmds.push(Cmd::Write("preferSource", match k { 1 => "deb", 2 => "flatpak", _ => "auto" }.into()));
                cmds.push(Cmd::Load);
            }
            Hit::AddFlathub => { cmds.push(Cmd::AddFlathub); self.flathub_msg = Some(tr("Setting up Flathub…").to_string()); }
            Hit::Cancel(id) => {
                match self.queue.cancel(id) {
                    jobs::Cancel::Signal => { self.queue.mark_cancelling(id); cmds.push(Cmd::Interrupt(id)); }
                    _ => {}
                }
            }
            Hit::Dismiss(id) => self.queue.dismiss(id),
        }
        cmds.push(Cmd::Redraw);
        cmds
    }

    /// a job for an app in a source, if that source has it and the tools are there
    fn job(&mut self, i: usize, s: Source, kind: Kind, cmds: &mut Vec<Cmd>) {
        let Some(a) = self.app(i) else { return };
        let Some(e) = a.entry(s) else { return };
        let (pkg, label) = (e.pkg.clone(), e.name.clone());
        let ok = match s { Source::Deb => self.env.forge, Source::Flatpak => self.env.flatpak };
        if !ok { return; }
        if s == Source::Deb && !self.env.helper { return; }
        if s == Source::Flatpak && !self.env.flathub && kind == Kind::Install { return; }
        match self.queue.enqueue(kind, s, vec![pkg], &label) { Ok(_) => cmds.push(Cmd::Jobs), Err(_) => {} }
    }

    /// a key; `ctrl`, `alt`, `shift` as held. None: not one of the window's keys (it may be text for the search box)
    pub fn key(&mut self, sym: Keysym, ctrl: bool, alt: bool, shift: bool) -> Option<Vec<Cmd>> {
        let scroll = |st: &mut State, d: f32| { st.glide.to = st.scroll; st.glide.by(d, true, 0.0, st.max_scroll); st.scroll = st.glide.to; };
        match sym {
            Keysym::Escape => { if !self.back() { return Some(vec![Cmd::Close]); } Some(vec![Cmd::Redraw]) }
            Keysym::Left if alt => { self.back(); Some(vec![Cmd::Redraw]) }
            Keysym::Tab | Keysym::ISO_Left_Tab => { self.focus_step(if shift || sym == Keysym::ISO_Left_Tab { -1 } else { 1 }); Some(vec![Cmd::Redraw]) }
            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                let h = self.focus.filter(|h| self.hits.iter().any(|x| x.4 == *h));
                match h { Some(h) => Some(self.press(h)), None => if sym == Keysym::space { None } else { Some(Vec::new()) } }
            }
            Keysym::Down => { scroll(self, 80.0); Some(vec![Cmd::Redraw]) }
            Keysym::Page_Down => { scroll(self, 520.0); Some(vec![Cmd::Redraw]) }
            Keysym::Up => { scroll(self, -80.0); Some(vec![Cmd::Redraw]) }
            Keysym::Page_Up => { scroll(self, -520.0); Some(vec![Cmd::Redraw]) }
            Keysym::Home if self.query.is_empty() => { self.scroll = 0.0; self.glide.go(0.0, true); Some(vec![Cmd::Redraw]) }
            Keysym::End if self.query.is_empty() => { self.scroll = self.max_scroll; self.glide.go(self.max_scroll, true); Some(vec![Cmd::Redraw]) }
            Keysym::Left | Keysym::Right if matches!(self.screen, Screen::Home) && self.query.is_empty() => Some(self.press(if sym == Keysym::Left { Hit::FeatPrev } else { Hit::FeatNext })),
            Keysym::Left | Keysym::Right if matches!(self.screen, Screen::App(_)) && self.query.is_empty() => {
                let n = self.page.as_ref().and_then(|p| p.1.detail.as_ref()).map_or(0, |d| d.screenshots.len());
                if n > 0 { self.shot = if sym == Keysym::Right { (self.shot + 1) % n } else { (self.shot + n - 1) % n }; }
                Some(vec![Cmd::Redraw])
            }
            Keysym::_1 | Keysym::_2 | Keysym::_3 | Keysym::_4 if ctrl => Some(self.press(Hit::Rail(match sym { Keysym::_1 => 0, Keysym::_2 => 1, Keysym::_3 => 2, _ => 3 }))),
            _ => None,
        }
    }

    /// the focus moved to the next (or previous) thing that can be pressed, in the order it is drawn
    fn focus_step(&mut self, dir: i32) {
        let order: Vec<Hit> = self.hits.iter().map(|h| h.4).filter(|h| !matches!(h, Hit::Search | Hit::Close)).collect();
        if order.is_empty() { return; }
        let at = self.focus.and_then(|f| order.iter().position(|h| *h == f));
        let next = match at { Some(i) => (i as i32 + dir).rem_euclid(order.len() as i32) as usize, None => if dir > 0 { 0 } else { order.len() - 1 } };
        self.focus = Some(order[next]);
        // (scrolled into view)
        if let Some(r) = self.hits.iter().find(|h| h.4 == order[next]) {
            let (top, bottom) = (self.view_top(), self.view_bottom());
            if r.1 < top { self.scroll = (self.scroll - (top - r.1) - 12.0).max(0.0); self.glide.go(self.scroll, true); }
            else if r.1 + r.3 > bottom { self.scroll = (self.scroll + (r.1 + r.3 - bottom) + 12.0).min(self.max_scroll); self.glide.go(self.scroll, true); }
        }
    }

    fn view_top(&self) -> f32 { 18.0 + 58.0 + FIELD_H + 12.0 }
    fn view_bottom(&self) -> f32 { H as f32 - 18.0 - self.strip_h() }

    /// the room the jobs strip takes at the bottom
    fn strip_h(&self) -> f32 { let n = self.queue.jobs.len().min(3) as f32; if n == 0.0 { 0.0 } else { n * 50.0 + 6.0 } }

    // ── what the threads bring back ──

    pub fn msg(&mut self, m: Msg) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        match m {
            Msg::Loaded(l) => {
                self.notes = l.notes.clone();
                self.data = Some(Arc::new(*l));
                self.load = Load::Ready;
                self.research();
                if let Some(id) = self.pending.take() {
                    let at = self.data.as_ref().and_then(|d| d.cat.find_any(&id));
                    if let Some(i) = at { cmds.extend(self.press(Hit::Open(i))); }
                }
                // (an app page open before the catalogue came: its page now)
                if let Screen::App(i) = self.screen { if self.page.is_none() { cmds.push(Cmd::Page(i)); } }
            }
            Msg::Installed(inst, problems, env) => {
                self.installed = inst;
                self.env = env;
                for p in problems { if !self.notes.contains(&p) { self.notes.push(p); } }
                self.research();
            }
            Msg::Refreshed(did, problems) => {
                self.refreshing = false;
                for p in problems { if !self.notes.contains(&p) { self.notes.push(p); } }
                if !did.is_empty() { cmds.push(Cmd::Load); cmds.push(Cmd::Installed); }
            }
            Msg::Page(key, page) => { if self.app_key_open().as_deref() == Some(key.as_str()) { self.page = Some((key, *page)); } }
            Msg::Plan(pkg, others) => { self.also_removes = Some((pkg, others)); }
            Msg::Picture => {}
            Msg::Job(ev) => {
                let finished = matches!(ev, Event::Finished(..));
                self.queue.apply(&ev);
                if finished { cmds.push(Cmd::Installed); cmds.push(Cmd::Jobs); }
            }
            Msg::FlathubAdded(r) => {
                self.flathub_msg = Some(match &r { Ok(()) => tr("Flathub is set up.").to_string(), Err(e) => format!("{} {e}", tr("Flathub could not be set up:")) });
                if r.is_ok() { self.env.flathub = true; cmds.push(Cmd::Refresh(true)); self.refreshing = true; cmds.push(Cmd::Installed); }
            }
        }
        cmds.push(Cmd::Redraw);
        cmds
    }

    fn app_key_open(&self) -> Option<String> { if let Screen::App(i) = self.screen { self.app(i).map(|a| a.key.clone()) } else { None } }

    fn age_text(&self) -> String {
        let built = self.data.as_ref().and_then(|d| match (d.built_flatpak, d.built_deb) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) });
        match built { None => String::new(), Some(t) => {
            let age = cache::now_secs().saturating_sub(t);
            if age < 3600 { tr("Catalogue updated just now").to_string() }
            else if age < 7200 { tr("Catalogue from 1 hour ago").to_string() }
            else if age < 86_400 { trf("Catalogue from {} hours ago", &[&(age / 3600)]) }
            else if age < 2 * 86_400 { tr("Catalogue from 1 day ago").to_string() }
            else { trf("Catalogue from {} days ago", &[&(age / 86_400)]) }
        } }
    }
}

// ── painting ──

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

#[derive(Clone, Copy)]
struct Pal { text: tiny_skia::Color, sub: tiny_skia::Color, accent: tiny_skia::Color, container: tiny_skia::Color, high: tiny_skia::Color, highest: tiny_skia::Color, danger: tiny_skia::Color, on_primary: tiny_skia::Color }

#[derive(Clone, Copy, PartialEq)]
enum Bk { Primary, Plain, Danger, Quiet }

struct Cv<'a> {
    p: &'a mut Painter,
    pm: PixmapMut<'a>,
    hits: Vec<(f32, f32, f32, f32, Hit)>,
    s: f32,
    c: Pal,
    top: f32,
    bottom: f32,
    hover: Option<Hit>,
    focus: Option<Hit>,
}

impl Cv<'_> {
    fn text(&mut self, t: &str, x: f32, mid: f32, px: f32, col: tiny_skia::Color, k: u8) { let s = self.s; self.p.text_k(&mut self.pm, t, x * s, mid * s, px * s, col, k); }
    fn w(&mut self, t: &str, px: f32, k: u8) -> f32 { let s = self.s; self.p.width_k(t, px * s, k) / s }
    fn cut(&mut self, t: &str, px: f32, k: u8, room: f32) -> String { let s = self.s; self.p.fit(t, px * s, k, room.max(1.0) * s) }
    fn pill(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, col: tiny_skia::Color) { let s = self.s; crate::draw::capped(crate::draw::theme_corner(h, 10.0).min(r.max(1.0)) * s, || Painter::pill(&mut self.pm, x * s, y * s, w * s, h * s, r * s, col)); }
    fn glyph(&mut self, name: &str, cx: f32, mid: f32, px: f32, col: tiny_skia::Color, filled: bool) { let s = self.s; glyph_f(self.p, &mut self.pm, name, cx, mid, px, col, s, filled); }
    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, hit: Hit) {
        let (t, b) = (y.max(self.top), (y + h).min(self.bottom));
        if b > t { self.hits.push((x, t, w, b - t, hit)); }
    }
    /// the ring of keyboard focus
    fn ring(&mut self, x: f32, y: f32, w: f32, h: f32, hit: Hit, r: f32) {
        if self.focus != Some(hit) { return; }
        let s = self.s;
        let a = self.c.accent;
        let mut pb = tiny_skia::PathBuilder::new();
        if let Some(rr) = tiny_skia::Rect::from_xywh((x - 2.0) * s, (y - 2.0) * s, (w + 4.0) * s, (h + 4.0) * s) { pb.push_rect(rr); }
        let _ = r;
        if let Some(path) = pb.finish() {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(a);
            paint.anti_alias = true;
            self.pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 2.0 * s, ..Default::default() }, tiny_skia::Transform::identity(), None);
        }
    }

    /// a button whose right edge is at `right`; returns its left edge. Registers the hit.
    #[allow(clippy::too_many_arguments)]
    fn btn(&mut self, right: f32, y: f32, label: &str, ic: &str, kind: Bk, hit: Hit, enabled: bool) -> f32 {
        let c = self.c;
        let h = 34.0;
        let lw = self.w(label, 12.5, 0);
        let bw = lw + 30.0 + if ic.is_empty() { 0.0 } else { 24.0 };
        let x = right - bw;
        let lit = enabled && self.hover == Some(hit);
        let (bg, fg) = match (kind, enabled) {
            (_, false) => (alpha(c.high, 0.6), alpha(c.sub, 0.8)),
            (Bk::Primary, _) => (if lit { alpha(c.accent, 0.85) } else { c.accent }, c.on_primary),
            (Bk::Danger, _) => (alpha(c.danger, if lit { 0.3 } else { 0.2 }), c.danger),
            (Bk::Quiet, _) => (if lit { c.high } else { alpha(c.high, 0.0) }, c.text),
            (Bk::Plain, _) => (if lit { c.highest } else { c.high }, c.text),
        };
        self.pill(x, y, bw, h, 10.0, bg);
        let mut lx = x + 15.0;
        if !ic.is_empty() { self.glyph(ic, lx + 9.0, y + h / 2.0, 18.0, fg, false); lx += 24.0; }
        self.text(label, lx, y + h / 2.0, 12.5, fg, 0);
        if enabled { self.hit(x, y, bw, h, hit); self.ring(x, y, bw, h, hit, 10.0); }
        x
    }

    fn badge(&mut self, x: f32, mid: f32, label: &str, col: tiny_skia::Color) -> f32 {
        let w = self.w(label, 10.0, 5) + 14.0;
        self.pill(x, mid - 9.0, w, 18.0, 9.0, alpha(col, 0.16));
        self.text(label, x + 7.0, mid, 10.0, col, 5);
        w
    }

    fn toggle(&mut self, x: f32, y: f32, on: bool) {
        let c = self.c;
        self.pill(x, y, 48.0, 28.0, 14.0, if on { c.accent } else { c.highest });
        let d = if on { 20.0 } else { 14.0 };
        self.pill(x + if on { 48.0 - d - 4.0 } else { 7.0 }, y + 14.0 - d / 2.0, d, d, d / 2.0, if on { c.on_primary } else { c.sub });
    }
}

/// the picture file of an app's icon, and whether to ask for it
fn icon_path(st: &mut State, e: &Entry) -> Option<PathBuf> {
    if let Some(p) = session::icon_file(&st.paths, e) { return Some(p); }
    if let Some(url) = e.icon.strip_prefix("remote:") {
        if st.online && st.asked.insert(url.to_string()) { st.wanted.push((url.to_string(), session::picture_path(&st.paths.icons(e.source()), url))); }
    }
    None
}

fn load_fit(path: &Path, w: u32, h: u32) -> Option<Pixmap> {
    let src = crate::wall::decode_for(&path.to_path_buf(), w, h)?;
    let k = (w as f32 / src.width() as f32).min(h as f32 / src.height() as f32).min(1.0);
    let (nw, nh) = (((src.width() as f32 * k).round() as u32).max(1), ((src.height() as f32 * k).round() as u32).max(1));
    let mut out = Pixmap::new(nw, nh)?;
    out.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, tiny_skia::Transform::from_scale(k, k), None);
    // (the buffers are B, G, R, A)
    for px in out.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
    Some(out)
}

impl State {
    fn pic(&mut self, path: &Path, w: u32, h: u32) -> Option<&Pixmap> {
        let key = (path.to_path_buf(), w, h);
        if !self.pics.contains_key(&key) {
            if self.pics.len() > 60 { self.pics.clear(); }
            let pm = load_fit(path, w, h);
            self.pics.insert(key.clone(), pm);
        }
        self.pics.get(&key).and_then(|p| p.as_ref())
    }
}

/// an app's icon at (x, y), `size` logical px square; a letter on a tinted tile when there is none
fn app_icon(cv: &mut Cv, st: &mut State, e: &Entry, x: f32, y: f32, size: f32) {
    let s = cv.s;
    let px = (size * s).round() as u32;
    let mut done = false;
    if let Some(path) = icon_path(st, e) {
        let pm = if path.extension().is_some_and(|x| x == "svg") { crate::icons::file(&path, px) } else { st.pic(&path, px, px).cloned() };
        if let Some(pm) = pm { crate::draw::blit_over(&mut cv.pm, &pm, (x * s).round() as i32 + ((px as i32 - pm.width() as i32) / 2), (y * s).round() as i32 + ((px as i32 - pm.height() as i32) / 2), None); done = true; }
    } else if let Some(name) = e.icon.strip_prefix("stock:") {
        if st.icons.is_none() { st.icons = Some(crate::icons::Icons::new(&cv.p.colors.text_hex)); }
        if let Some(pm) = st.icons.as_mut().and_then(|i| i.get(name, px)) { crate::draw::blit_over(&mut cv.pm, pm, (x * s).round() as i32, (y * s).round() as i32, None); done = true; }
    }
    if !done {
        let c = cv.c;
        cv.pill(x, y, size, size, size * 0.24, alpha(c.accent, 0.22));
        let l: String = e.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
        let w = cv.w(&l, size * 0.46, 5);
        cv.text(&l, x + size / 2.0 - w / 2.0, y + size / 2.0, size * 0.46, c.accent, 5);
    }
}

fn wrap(p: &mut Painter, text: &str, px: f32, k: u8, room: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        if para.trim().is_empty() { out.push(String::new()); continue; }
        let mut line = String::new();
        for word in para.split(' ').filter(|w| !w.is_empty()) {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && p.width_k(&cand, px, k) > room { out.push(std::mem::take(&mut line)); line = word.to_string(); } else { line = cand; }
        }
        out.push(line);
    }
    out
}

fn mb(b: u64) -> String {
    if b >= 1_000_000_000 { format!("{:.1} GB", b as f64 / 1e9) } else if b >= 1_000_000 { format!("{:.0} MB", b as f64 / 1e6) } else if b >= 1000 { format!("{:.0} kB", b as f64 / 1e3) } else { format!("{b} bytes") }
}

/// what the main button of an app says and does
enum Main { Job(String, Option<u8>), Update(Source), Open(Source), Install(Source), Missing(&'static str) }

fn main_for(st: &State, a: &App, src: Source) -> Main {
    if let Some(j) = st.job_for(a) {
        let words = match j.kind { Kind::Install => tr("Installing"), Kind::Remove => tr("Removing"), _ => tr("Updating") };
        let pct = j.percent.map(|p| format!(" {p}%")).unwrap_or_default();
        let auth = if j.state == JobState::Authorising { format!(" · {}", tr("waiting for the password")) } else if j.state == JobState::Queued { format!(" · {}", tr("waiting")) } else { String::new() };
        return Main::Job(format!("{words}{pct}{auth}"), j.percent);
    }
    for s in [src, src.other()] {
        if let Some(i) = st.installed.of(a, s) { return if i.update_to.is_some() { Main::Update(s) } else { Main::Open(s) }; }
    }
    match src {
        Source::Deb if !st.env.forge => Main::Missing("forge is not available"),
        Source::Deb if !st.env.helper => Main::Missing("The Store's helper is not installed"),
        Source::Flatpak if !st.env.flatpak => Main::Missing("Flatpak is not installed"),
        Source::Flatpak if !st.env.flathub => Main::Missing("Set up Flathub first (Settings)"),
        _ => Main::Install(src),
    }
}

/// the buttons of one app, right to left from `right`, at `y`; returns the left edge
fn app_buttons(cv: &mut Cv, st: &State, i: usize, a: &App, src: Source, right: f32, y: f32, with_remove: bool) -> f32 {
    let c = cv.c;
    let mut left: f32;
    match main_for(st, a, src) {
        Main::Job(t, pct) => {
            let w = cv.w(&t, 12.0, 0) + 28.0;
            cv.pill(right - w, y, w, 34.0, 10.0, c.high);
            if let Some(p) = pct { cv.pill(right - w, y + 31.0, w * p as f32 / 100.0, 3.0, 1.5, c.accent); }
            cv.text(&t, right - w + 14.0, y + 17.0, 12.0, c.sub, 0);
            left = right - w;
        }
        Main::Update(s) => {
            left = cv.btn(right, y, "Update", "upgrade", Bk::Primary, Hit::Update(i, s), true);
            if with_remove { left = cv.btn(left - 8.0, y, "Remove", "", Bk::Plain, Hit::Remove(i, s), true); }
        }
        Main::Open(s) => {
            left = cv.btn(right, y, "Open", "play_arrow", Bk::Plain, Hit::Launch(i, s), true);
            if with_remove {
                let asking = st.confirm.is_some_and(|(h, t)| h == Hit::Remove(i, s) && t.elapsed().as_secs() < CONFIRM_SECS);
                left = cv.btn(left - 8.0, y, if asking { "Remove?" } else { "Remove" }, "delete", if asking { Bk::Danger } else { Bk::Plain }, Hit::Remove(i, s), true);
            }
        }
        Main::Install(s) => { left = cv.btn(right, y, "Install", "download", Bk::Primary, Hit::Install(i, s), true); }
        Main::Missing(why) => {
            let w = cv.w(why, 11.0, 0) + 24.0;
            cv.pill(right - w, y, w, 34.0, 10.0, alpha(c.danger, 0.12));
            cv.text(why, right - w + 12.0, y + 17.0, 11.0, c.danger, 0);
            left = right - w;
        }
    }
    left
}

fn source_badges(cv: &mut Cv, st: &State, a: &App, x: f32, mid: f32) -> f32 {
    let c = cv.c;
    let mut x = x;
    for s in a.sources() {
        let on = st.installed.of(a, s).is_some();
        let w = cv.badge(x, mid, s.word(), if on { c.accent } else { c.sub });
        x += w + 5.0;
    }
    x
}

/// one result row: icon, name, summary, badges, buttons. Returns its height (with the gap)
fn app_row(cv: &mut Cv, st: &mut State, i: usize, x: f32, y: f32, w: f32, with_remove: bool) -> f32 {
    let c = cv.c;
    let rh = 62.0;
    if y + rh < cv.top || y > cv.bottom { return rh + 6.0; }
    let Some(a) = st.app(i).cloned() else { return rh + 6.0 };
    let hov = cv.hover == Some(Hit::Open(i));
    cv.pill(x, y, w, rh, 14.0, if hov { c.high } else { c.container });
    let lead = a.lead().clone();
    app_icon(cv, st, &lead, x + 12.0, y + 11.0, 40.0);
    let src = st.choice(&a).source;
    let left = app_buttons(cv, st, i, &a, src, x + w - 12.0, y + 14.0, with_remove);
    let name = cv.cut(a.name(), 13.5, 5, left - (x + 66.0) - 120.0);
    cv.text(&name, x + 64.0, y + 21.0, 13.5, c.text, 5);
    let nw = cv.w(&name, 13.5, 5);
    source_badges(cv, st, &a, x + 64.0 + nw + 10.0, y + 21.0);
    let mut sub = a.summary().to_string();
    if let Some(u) = st.installed.deb.get(&a.deb.as_ref().map(|d| d.pkg.clone()).unwrap_or_default()).and_then(|i| i.update_to.clone()) { sub = format!("{} → {u}", tr("Update available")); }
    let sub = cv.cut(&sub, 11.5, 0, left - (x + 66.0) - 12.0);
    cv.text(&sub, x + 64.0, y + 42.0, 11.5, c.sub, 0);
    cv.hit(x, y, left - x - 6.0, rh, Hit::Open(i));
    cv.ring(x, y, w, rh, Hit::Open(i), 14.0);
    rh + 6.0
}

fn tile(cv: &mut Cv, st: &mut State, i: usize, x: f32, y: f32, w: f32, h: f32) {
    let c = cv.c;
    if y + h < cv.top || y > cv.bottom { return; }
    let Some(a) = st.app(i).cloned() else { return };
    let hov = cv.hover == Some(Hit::Open(i));
    cv.pill(x, y, w, h, 16.0, if hov { c.high } else { c.container });
    let lead = a.lead().clone();
    app_icon(cv, st, &lead, x + w / 2.0 - 26.0, y + 12.0, 52.0);
    let name = cv.cut(a.name(), 12.5, 5, w - 16.0);
    let nw = cv.w(&name, 12.5, 5);
    cv.text(&name, x + w / 2.0 - nw / 2.0, y + 81.0, 12.5, c.text, 5);
    let sub = cv.cut(a.summary(), 10.5, 0, w - 16.0);
    let sw = cv.w(&sub, 10.5, 0);
    cv.text(&sub, x + w / 2.0 - sw / 2.0, y + 99.0, 10.5, c.sub, 0);
    cv.hit(x, y, w, h, Hit::Open(i));
    cv.ring(x, y, w, h, Hit::Open(i), 16.0);
}

fn heading(cv: &mut Cv, t: &str, x: f32, y: f32) -> f32 { let c = cv.c; cv.text(t, x, y + 12.0, 14.5, c.text, 5); 30.0 }

fn paint_home(cv: &mut Cv, st: &mut State, x: f32, mut y: f32, w: f32) -> f32 {
    let c = cv.c;
    let Some(d) = st.data.clone() else {
        cv.text(&tr("Loading the catalogue…"), x + 4.0, y + 20.0, 13.0, c.sub, 0);
        return 60.0;
    };
    let y0 = y;
    let feats: Vec<usize> = d.cat.featured().iter().map(|f| f.0).collect();
    let blurbs: Vec<String> = d.cat.featured().iter().map(|f| f.1.blurb.get(&st.cfg.lang).to_string()).collect();
    let picks: Vec<usize> = if feats.is_empty() { d.cat.well_known() } else { Vec::new() };
    if d.cat.apps.is_empty() {
        let msg = if !st.cfg.prefs.deb_on && !st.cfg.prefs.flatpak_on { tr("Both sources are switched off (Settings).") } else if st.refreshing { tr("Getting the catalogue for the first time…") } else { tr("There is no catalogue yet. Press Refresh in Settings.") };
        cv.text(&msg, x + 4.0, y + 24.0, 13.0, c.sub, 0);
        return 70.0;
    }
    if !feats.is_empty() {
        let n = feats.len();
        let k = st.feat % n;
        let (ai, blurb) = (feats[k], blurbs[k].clone());
        let ch = 150.0;
        cv.pill(x, y, w, ch, 20.0, c.high);
        cv.pill(x, y, w, ch, 20.0, alpha(c.accent, 0.10));
        if let Some(a) = st.app(ai).cloned() {
            let lead = a.lead().clone();
            app_icon(cv, st, &lead, x + 24.0, y + 27.0, 96.0);
            cv.text(&tr("Featured"), x + 144.0, y + 28.0, 10.5, c.accent, 5);
            let nm = cv.cut(a.name(), 22.0, 5, w - 144.0 - 60.0);
            cv.text(&nm, x + 144.0, y + 54.0, 22.0, c.text, 5);
            let line = if blurb.is_empty() { a.summary().to_string() } else { blurb };
            let line = cv.cut(&line, 13.0, 0, w - 144.0 - 40.0);
            cv.text(&line, x + 144.0, y + 82.0, 13.0, c.sub, 0);
            let src = st.choice(&a).source;
            cv.hit(x, y, w - 200.0, ch - 50.0, Hit::Open(ai));
            app_buttons(cv, st, ai, &a, src, x + w - 24.0, y + 24.0, false);
            if n > 1 {
                let (ax, ay) = (x + w - 84.0, y + ch - 44.0);
                cv.glyph("chevron_left", ax + 14.0, ay + 17.0, 24.0, if cv.hover == Some(Hit::FeatPrev) { c.text } else { c.sub }, false);
                cv.hit(ax, ay, 34.0, 34.0, Hit::FeatPrev);
                cv.ring(ax, ay, 34.0, 34.0, Hit::FeatPrev, 10.0);
                cv.glyph("chevron_right", ax + 52.0, ay + 17.0, 24.0, if cv.hover == Some(Hit::FeatNext) { c.text } else { c.sub }, false);
                cv.hit(ax + 38.0, ay, 34.0, 34.0, Hit::FeatNext);
                cv.ring(ax + 38.0, ay, 34.0, 34.0, Hit::FeatNext, 10.0);
                for j in 0..n { cv.pill(x + w - 96.0 - (n - j) as f32 * 14.0, y + ch - 31.0, 8.0, 8.0, 4.0, if j == k { c.accent } else { alpha(c.sub, 0.5) }); }
            }
        }
        y += ch + 18.0;
    }
    // the collections (or well-known picks when the owner has none)
    let cols = ((w + 10.0) / 174.0).floor().max(1.0) as usize;
    let tw = (w - (cols as f32 - 1.0) * 10.0) / cols as f32;
    let mut sections: Vec<(String, Vec<usize>)> = d.cat.curated.collections.iter().map(|c| (c.title.get(&st.cfg.lang).to_string(), d.cat.collection(&c.id))).filter(|s| !s.1.is_empty()).collect();
    if sections.is_empty() && !picks.is_empty() { sections.push((tr("Popular picks").to_string(), picks)); }
    for (title, apps) in sections {
        y += heading(cv, &title, x + 2.0, y);
        for (j, ai) in apps.iter().take(cols).enumerate() { tile(cv, st, *ai, x + j as f32 * (tw + 10.0), y, tw, 118.0); }
        y += 118.0 + 18.0;
    }
    // categories
    let cats = d.cat.categories();
    if !cats.is_empty() {
        y += heading(cv, &tr("Categories"), x + 2.0, y);
        let cc = 3usize;
        let cw = (w - (cc as f32 - 1.0) * 10.0) / cc as f32;
        for (j, cat) in cats.iter().enumerate() {
            let (cx, cy) = (x + (j % cc) as f32 * (cw + 10.0), y + (j / cc) as f32 * 54.0);
            if cy + 46.0 < cv.top || cy > cv.bottom { continue; }
            let hov = cv.hover == Some(Hit::Cat(j));
            cv.pill(cx, cy, cw, 46.0, 14.0, if hov { c.high } else { c.container });
            cv.glyph(&cat.icon, cx + 26.0, cy + 23.0, 22.0, c.accent, false);
            let title = if let Some(m) = MAIN_CATEGORIES.iter().find(|m| m.0 == cat.id) { tr(m.1).to_string() } else { tr(&cat.title).to_string() };
            let t = cv.cut(&title, 13.0, 5, cw - 100.0);
            cv.text(&t, cx + 50.0, cy + 23.0, 13.0, c.text, 5);
            let n = cat.count.to_string();
            let nw = cv.w(&n, 11.0, 0);
            cv.text(&n, cx + cw - 16.0 - nw, cy + 23.0, 11.0, c.sub, 0);
            cv.hit(cx, cy, cw, 46.0, Hit::Cat(j));
            cv.ring(cx, cy, cw, 46.0, Hit::Cat(j), 14.0);
        }
        y += ((cats.len() + cc - 1) / cc) as f32 * 54.0;
    }
    y - y0 + 6.0
}

fn paint_results(cv: &mut Cv, st: &mut State, x: f32, y: f32, w: f32) -> f32 {
    let c = cv.c;
    let mut ry = y;
    let title = match (&st.cat, st.query.trim().is_empty()) {
        (Some(id), _) => MAIN_CATEGORIES.iter().find(|m| m.0 == id).map(|m| tr(m.1).to_string()).unwrap_or_else(|| id.clone()),
        (None, false) => tr("Results").to_string(),
        _ => String::new(),
    };
    if !title.is_empty() { cv.text(&format!("{title} · {}", st.results.len()), x + 2.0, ry + 10.0, 13.0, c.sub, 0); ry += 28.0; }
    if st.results.is_empty() { cv.text(&tr("Nothing matches that."), x + 4.0, ry + 24.0, 13.5, c.sub, 0); return ry - y + 60.0; }
    let list = st.results.clone();
    for i in list { ry += app_row(cv, st, i, x, ry, w, false); }
    ry - y
}

fn installed_rows(st: &State) -> Vec<usize> {
    let Some(d) = &st.data else { return Vec::new() };
    let q = crate::store::catalogue::fold(&st.query);
    d.cat.apps.iter().enumerate().filter(|(_, a)| st.installed.any(a)).filter(|(_, a)| q.is_empty() || crate::store::catalogue::fold(a.name()).contains(&q)).map(|(i, _)| i).collect()
}

fn paint_installed(cv: &mut Cv, st: &mut State, x: f32, y: f32, w: f32) -> f32 {
    let c = cv.c;
    let rows = installed_rows(st);
    let mut ry = y;
    let head = if rows.len() == 1 { tr("1 app installed").to_string() } else { trf("{} apps installed", &[&rows.len()]) };
    cv.text(&head, x + 2.0, ry + 10.0, 13.0, c.sub, 0);
    ry += 28.0;
    if rows.is_empty() { cv.text(&tr("Nothing from the Store is installed yet."), x + 4.0, ry + 24.0, 13.5, c.sub, 0); }
    for i in rows { ry += app_row(cv, st, i, x, ry, w, true); }
    // (packages installed some other way: only when asked for, they are not apps)
    if st.cfg.show_system {
        let mut names: Vec<(String, String)> = st.installed.deb.iter().map(|(n, i)| (n.clone(), i.version.clone())).collect();
        names.sort();
        let q = st.query.to_lowercase();
        ry += heading(cv, &tr("System packages"), x + 2.0, ry + 6.0) + 6.0;
        for (n, v) in names.into_iter().filter(|(n, _)| q.is_empty() || n.contains(&q)).take(400) {
            if ry + 30.0 < cv.top || ry > cv.bottom { ry += 30.0; continue; }
            cv.text(&n, x + 8.0, ry + 14.0, 12.0, c.text, 0);
            cv.text(&v, x + w * 0.5, ry + 14.0, 11.0, c.sub, 0);
            ry += 30.0;
        }
    }
    ry - y
}

fn paint_updates(cv: &mut Cv, st: &mut State, x: f32, y: f32, w: f32) -> f32 {
    let c = cv.c;
    let mut ry = y;
    let apps: Vec<usize> = st.data.as_ref().map(|d| d.cat.apps.iter().enumerate().filter(|(_, a)| st.installed.updatable(a)).map(|(i, _)| i).collect()).unwrap_or_default();
    let deb_waiting = st.installed.deb.values().filter(|i| i.update_to.is_some()).count();
    let fp_waiting = st.installed.flatpak.values().filter(|i| i.update_to.is_some()).count();
    let total = deb_waiting + fp_waiting;
    let head = if total == 0 { tr("Everything is up to date.").to_string() } else if total == 1 { tr("1 update waiting").to_string() } else { trf("{} updates waiting", &[&total]) };
    cv.text(&head, x + 2.0, ry + 17.0, 14.0, c.text, 5);
    let mut r = x + w;
    r = cv.btn(r, ry, "Update all", "upgrade", Bk::Primary, Hit::UpdateAll, total > 0 && st.queue.jobs.iter().all(|j| j.kind != Kind::UpdateAll || j.state.finished()));
    let can_check = st.online && (st.env.forge || st.env.flatpak);
    cv.btn(r - 8.0, ry, "Check now", "refresh", Bk::Plain, Hit::CheckNow, can_check && (st.env.helper || !st.cfg.prefs.deb_on));
    ry += 48.0;
    if !st.online { cv.text(&tr("Internet lookups are off (Settings → General): updates cannot be looked for."), x + 4.0, ry + 4.0, 11.5, c.sub, 0); ry += 24.0; }
    if deb_waiting > 0 && st.data.is_some() {
        let others = deb_waiting.saturating_sub(apps.iter().filter(|i| st.app(**i).is_some_and(|a| st.installed.of(a, Source::Deb).is_some_and(|x| x.update_to.is_some()))).count());
        if others > 0 { cv.text(&trf("and {} other Debian packages (libraries and system parts)", &[&others]), x + 4.0, ry + 2.0, 11.5, c.sub, 0); ry += 24.0; }
    }
    for i in apps { ry += app_row(cv, st, i, x, ry, w, false); }
    ry - y
}

fn paint_app(cv: &mut Cv, st: &mut State, i: usize, x: f32, y: f32, w: f32) -> f32 {
    let c = cv.c;
    let Some(a) = st.app(i).cloned() else { cv.text(&tr("This app is not in the catalogue any more."), x + 4.0, y + 24.0, 13.5, c.sub, 0); return 60.0 };
    let mut ry = y;
    let src = st.shown_source(&a);
    let lead = a.entry(src).cloned().unwrap_or_else(|| a.lead().clone());
    app_icon(cv, st, &lead, x, ry, 88.0);
    let nm = cv.cut(a.name(), 24.0, 5, w - 110.0);
    cv.text(&nm, x + 108.0, ry + 20.0, 24.0, c.text, 5);
    let mut dev = lead.developer.clone();
    if dev.is_empty() { dev = a.lead().developer.clone(); }
    let mut dx = x + 108.0;
    if !dev.is_empty() { let d = cv.cut(&dev, 12.5, 0, w - 130.0); cv.text(&d, dx, ry + 44.0, 12.5, c.sub, 0); dx += cv.w(&d, 12.5, 0) + 10.0; }
    if let Some(e) = a.flatpak.as_ref().filter(|e| !e.verified_by.is_empty()) { if src == Source::Flatpak { let t = trf("Verified: {}", &[&e.verified_by]); let bw = cv.badge(dx, ry + 44.0, &t, c.accent); dx += bw + 6.0; } }
    let _ = dx;
    let sm = cv.cut(a.summary(), 13.0, 0, w - 130.0);
    cv.text(&sm, x + 108.0, ry + 66.0, 13.0, c.text, 0);
    ry += 100.0;
    // the buttons, and the source
    let by = ry;
    app_buttons(cv, st, i, &a, src, x + w, by, true);
    if a.sources().len() > 1 {
        let mut px0 = x;
        for s in a.sources() {
            let on = s == src;
            let lw = cv.w(s.word(), 12.0, 5) + 28.0;
            cv.pill(px0, by, lw, 34.0, 17.0, if on { c.accent } else if cv.hover == Some(Hit::PickSource(s)) { c.highest } else { c.high });
            cv.text(s.word(), px0 + 14.0, by + 17.0, 12.0, if on { c.on_primary } else { c.text }, 5);
            cv.hit(px0, by, lw, 34.0, Hit::PickSource(s));
            cv.ring(px0, by, lw, 34.0, Hit::PickSource(s), 17.0);
            px0 += lw + 6.0;
        }
        let why = match st.choice(&a).reason {
            Reason::OnlyHere => "",
            Reason::Installed => "Installed from here.",
            Reason::YourChoiceForThisApp => "Your choice for this app.",
            Reason::YourGeneralChoice => "Your general choice (Settings).",
            Reason::Curated => "Recommended for Parallax.",
            Reason::DistroBuild => "The distribution's own build is the default.",
        };
        if src == st.choice(&a).source && !why.is_empty() { cv.text(why, px0 + 6.0, by + 17.0, 11.0, c.sub, 0); }
    }
    ry += 46.0;
    // a note from the curated list, what forge says a removal takes with it
    if let Some(d) = &st.data { if let Some(n) = d.cat.curated.notes.get(&a.key) { let n = n.clone(); for l in wrap(cv.p, &n, 12.0 * cv.s, 0, (w - 24.0) * cv.s) { cv.pill(x, ry, w, 26.0, 8.0, alpha(c.accent, 0.10)); let l2 = l; cv.text(&l2, x + 12.0, ry + 13.0, 12.0, c.text, 0); ry += 28.0; } } }
    if let Some((pkg, others)) = &st.also_removes {
        if st.confirm.is_some() && a.deb.as_ref().is_some_and(|d| &d.pkg == pkg) && !others.is_empty() {
            let t = trf("Removing it also removes: {}", &[&others.join(", ")]);
            for l in wrap(cv.p, &t, 12.0 * cv.s, 0, (w - 24.0) * cv.s) { cv.pill(x, ry, w, 26.0, 8.0, alpha(c.danger, 0.12)); cv.text(&l, x + 12.0, ry + 13.0, 12.0, c.danger, 0); ry += 28.0; }
        }
    }
    let page = st.page.as_ref().filter(|p| Some(&p.0) == Some(&a.key)).map(|p| p.1.clone());
    // screenshots
    if let Some(d) = page.as_ref().and_then(|p| p.detail.clone()) {
        if !d.screenshots.is_empty() {
            ry += 6.0;
            let (th, tw) = (140.0, 220.0);
            let mut sx = x;
            let shown = d.screenshots.len();
            for (k, sh) in d.screenshots.iter().enumerate() {
                if sx + tw > x + w + 1.0 { break; }
                let sel = k == st.shot.min(shown - 1);
                cv.pill(sx, ry, tw, th, 12.0, c.container);
                // (its picture, from the cache; asked for when it is not there)
                let path = session::picture_path(&st.paths.shots(), &sh.url);
                if path.is_file() {
                    let (pw, ph) = (((tw - 8.0) * cv.s) as u32, ((th - 8.0) * cv.s) as u32);
                    if let Some(pm) = st.pic(&path, pw, ph).cloned() { crate::draw::blit_over(&mut cv.pm, &pm, ((sx + 4.0) * cv.s) as i32 + (pw as i32 - pm.width() as i32) / 2, ((ry + 4.0) * cv.s) as i32 + (ph as i32 - pm.height() as i32) / 2, None); }
                } else {
                    cv.glyph("image", sx + tw / 2.0, ry + th / 2.0, 30.0, alpha(c.sub, 0.6), false);
                    if st.online && st.asked.insert(sh.url.clone()) { st.wanted.push((sh.url.clone(), path)); }
                }
                if sel { let hit = Hit::Shot(k); cv.focus = if cv.focus == Some(hit) { cv.focus } else { cv.focus }; let a2 = c.accent; let s = cv.s; let mut pb = tiny_skia::PathBuilder::new(); if let Some(rr) = tiny_skia::Rect::from_xywh(sx * s, ry * s, tw * s, th * s) { pb.push_rect(rr); } if let Some(p) = pb.finish() { let mut pt = tiny_skia::Paint::default(); pt.set_color(a2); pt.anti_alias = true; cv.pm.stroke_path(&p, &pt, &tiny_skia::Stroke { width: 2.0 * s, ..Default::default() }, tiny_skia::Transform::identity(), None); } }
                cv.hit(sx, ry, tw, th, Hit::Shot(k));
                cv.ring(sx, ry, tw, th, Hit::Shot(k), 12.0);
                sx += tw + 10.0;
            }
            ry += th + 8.0;
            if let Some(sh) = d.screenshots.get(st.shot.min(shown - 1)) { if !sh.caption.is_empty() { let t = cv.cut(&sh.caption, 11.5, 0, w); cv.text(&t, x + 2.0, ry + 8.0, 11.5, c.sub, 0); ry += 22.0; } }
        }
        ry += 10.0;
        if !d.description.is_empty() {
            ry += heading(cv, &tr("About"), x, ry);
            for l in wrap(cv.p, &d.description, 12.5 * cv.s, 0, w * cv.s) {
                if ry + 20.0 >= cv.top && ry <= cv.bottom { cv.text(&l, x + 2.0, ry + 10.0, 12.5, c.text, 0); }
                ry += if l.is_empty() { 8.0 } else { 19.0 };
            }
            ry += 12.0;
        }
    } else if page.is_none() {
        cv.text(&tr("Loading…"), x + 2.0, ry + 20.0, 12.5, c.sub, 0);
        ry += 40.0;
    }
    // the facts
    ry += heading(cv, &tr("Details"), x, ry);
    let mut facts: Vec<(String, String)> = Vec::new();
    let entry = a.entry(src);
    if let Some(e) = entry {
        let inst = st.installed.of(&a, src);
        if let Some(i) = inst { facts.push((tr("Installed version").to_string(), i.version.clone())); }
        if !e.version.is_empty() { facts.push((tr("Version").to_string(), e.version.clone())); }
        else if let Some(r) = page.as_ref().and_then(|p| p.detail.as_ref()).and_then(|d| d.releases.first()) { facts.push((tr("Version").to_string(), format!("{}{}", r.version, if r.date.is_empty() { String::new() } else { format!(" ({})", r.date) }))); }
        if let Some((dl, inst_b)) = page.as_ref().and_then(|p| p.sizes.get(&src).copied()) {
            if dl > 0 { facts.push((tr("Download").to_string(), mb(dl))); }
            if inst_b > 0 { facts.push((tr("Installed size").to_string(), mb(inst_b))); }
        }
        if !e.license.is_empty() { facts.push((tr("Licence").to_string(), e.license.clone())); }
        facts.push((tr("From").to_string(), match src { Source::Deb => tr("Debian packages (forge)").to_string(), Source::Flatpak => tr("Flathub (Flatpak, for you only)").to_string() }));
        facts.push((tr("Package").to_string(), e.pkg.clone()));
    }
    for (k, v) in &facts {
        cv.text(k, x + 2.0, ry + 11.0, 12.0, c.sub, 0);
        let t = cv.cut(v, 12.5, 0, w - 170.0);
        cv.text(&t, x + 160.0, ry + 11.0, 12.5, c.text, 0);
        ry += 22.0;
    }
    if let Some(hp) = page.as_ref().map(|p| p.homepage.clone()).filter(|h| !h.is_empty()) {
        cv.text(&tr("Website"), x + 2.0, ry + 11.0, 12.0, c.sub, 0);
        let t = cv.cut(&hp, 12.5, 0, w - 200.0);
        let tw = cv.w(&t, 12.5, 0);
        cv.text(&t, x + 160.0, ry + 11.0, 12.5, c.accent, 0);
        cv.hit(x + 156.0, ry, tw + 8.0, 22.0, Hit::Homepage);
        cv.ring(x + 156.0, ry, tw + 8.0, 22.0, Hit::Homepage, 6.0);
        ry += 22.0;
    }
    // what a Flatpak may do
    if src == Source::Flatpak {
        let perms = page.as_ref().map(|p| p.permissions.clone()).unwrap_or_default();
        ry += 14.0;
        ry += heading(cv, &tr("Permissions"), x, ry);
        if perms.is_empty() { cv.text(&if st.online { tr("Not known yet.") } else { tr("Not available offline.") }, x + 2.0, ry + 10.0, 12.0, c.sub, 0); ry += 22.0; }
        for pm in perms {
            cv.glyph(if pm.broad { "warning" } else { "check" }, x + 12.0, ry + 10.0, 15.0, if pm.broad { c.danger } else { c.sub }, false);
            let t = cv.cut(&tr(&pm.text), 12.5, 0, w - 40.0);
            cv.text(&t, x + 30.0, ry + 10.0, 12.5, if pm.broad { c.danger } else { c.text }, 0);
            ry += 22.0;
        }
        ry += 4.0;
        cv.text(&tr("Removing the app keeps its data in your home folder."), x + 2.0, ry + 10.0, 11.0, c.sub, 0);
        ry += 22.0;
    }
    ry - y + 10.0
}

fn paint_settings(cv: &mut Cv, st: &mut State, x: f32, y: f32, w: f32) -> f32 {
    let c = cv.c;
    let mut ry = y;
    let mut row = |cv: &mut Cv, ry: &mut f32, icon: &str, title: &str, desc: &str, h: f32| -> f32 {
        cv.pill(x, *ry, w, h, 14.0, c.container);
        cv.glyph(icon, x + 28.0, *ry + h / 2.0, 22.0, c.accent, false);
        cv.text(title, x + 56.0, *ry + h / 2.0 - if desc.is_empty() { 0.0 } else { 9.0 }, 13.5, c.text, 5);
        if !desc.is_empty() { let d = cv.cut(desc, 11.0, 0, w - 56.0 - 190.0); cv.text(&d, x + 56.0, *ry + h / 2.0 + 10.0, 11.0, c.sub, 0); }
        let top = *ry;
        *ry += h + 6.0;
        top
    };
    ry += heading(cv, &tr("Sources"), x + 2.0, ry);
    let t = row(cv, &mut ry, "inventory_2", &tr("Debian packages"), &tr("Apps from the distribution, installed with forge"), 62.0);
    cv.toggle(x + w - 68.0, t + 17.0, st.cfg.prefs.deb_on); cv.hit(x + w - 70.0, t + 12.0, 52.0, 38.0, Hit::Toggle(0)); cv.ring(x, t, w, 62.0, Hit::Toggle(0), 14.0);
    let t = row(cv, &mut ry, "apps", &tr("Flatpak apps (Flathub)"), &tr("Sandboxed apps, installed for you only: no password needed"), 62.0);
    cv.toggle(x + w - 68.0, t + 17.0, st.cfg.prefs.flatpak_on); cv.hit(x + w - 70.0, t + 12.0, 52.0, 38.0, Hit::Toggle(1)); cv.ring(x, t, w, 62.0, Hit::Toggle(1), 14.0);
    let desc = if !st.env.flatpak { tr("Flatpak is not installed on this computer") } else if st.env.flathub { tr("Flathub is set up for you") } else { tr("Flathub is not set up yet") };
    let t = row(cv, &mut ry, "cloud_download", &tr("Flathub"), &desc, 62.0);
    if st.env.flatpak && !st.env.flathub { cv.btn(x + w - 14.0, t + 14.0, "Add Flathub for me", "add", Bk::Primary, Hit::AddFlathub, true); }
    if let Some(m) = &st.flathub_msg { cv.text(m, x + 6.0, ry + 8.0, 11.5, c.sub, 0); ry += 22.0; }
    ry += 8.0;
    ry += heading(cv, &tr("When an app is in both"), x + 2.0, ry);
    let t = row(cv, &mut ry, "tune", &tr("Prefer"), &tr("The app page lets you choose for one app"), 62.0);
    let cur = match st.cfg.prefs.prefer { None => 0u8, Some(Source::Deb) => 1, Some(Source::Flatpak) => 2 };
    let mut r = x + w - 14.0;
    for (k, label) in [(2u8, "Flatpak"), (1, "Debian"), (0, "Automatic")] {
        let lw = cv.w(label, 12.0, 5) + 26.0;
        let on = cur == k;
        cv.pill(r - lw, t + 14.0, lw, 34.0, 17.0, if on { c.accent } else if cv.hover == Some(Hit::Prefer(k)) { c.highest } else { c.high });
        cv.text(label, r - lw + 13.0, t + 31.0, 12.0, if on { c.on_primary } else { c.text }, 5);
        cv.hit(r - lw, t + 14.0, lw, 34.0, Hit::Prefer(k));
        cv.ring(r - lw, t + 14.0, lw, 34.0, Hit::Prefer(k), 17.0);
        r -= lw + 6.0;
    }
    ry += 8.0;
    ry += heading(cv, &tr("Updates and lists"), x + 2.0, ry);
    let t = row(cv, &mut ry, "update", &tr("Update Flatpak apps by themselves"), &tr("Once a day, quietly, while the shell runs. Debian packages are updated by forge"), 62.0);
    cv.toggle(x + w - 68.0, t + 17.0, st.cfg.auto_update); cv.hit(x + w - 70.0, t + 12.0, 52.0, 38.0, Hit::Toggle(2)); cv.ring(x, t, w, 62.0, Hit::Toggle(2), 14.0);
    let t = row(cv, &mut ry, "list", &tr("Show system packages in Installed"), &tr("Packages that are not apps, to remove one installed from a terminal"), 62.0);
    cv.toggle(x + w - 68.0, t + 17.0, st.cfg.show_system); cv.hit(x + w - 70.0, t + 12.0, 52.0, 38.0, Hit::Toggle(3)); cv.ring(x, t, w, 62.0, Hit::Toggle(3), 14.0);
    ry += 8.0;
    ry += heading(cv, &tr("The catalogue"), x + 2.0, ry);
    let size = cache::size_of(&st.paths.root);
    let age = st.age_text();
    let origin = match st.data.as_ref().map(|d| d.curated_from) { Some(crate::store::curated::Origin::Cache) => tr("Featured list: downloaded and verified"), Some(crate::store::curated::Origin::Baseline) => tr("Featured list: the one in the package"), _ => tr("No featured list") };
    let t = row(cv, &mut ry, "storage", &if age.is_empty() { tr("No catalogue yet").to_string() } else { age }, &format!("{} · {}", trf("Saved on this computer: {}", &[&mb(size)]), origin), 66.0);
    let rr = cv.btn(x + w - 14.0, t + 16.0, "Refresh now", "refresh", Bk::Plain, Hit::Refresh, st.online && !st.refreshing);
    cv.btn(rr - 8.0, t + 16.0, "Clear", "delete", Bk::Plain, Hit::ClearCache, true);
    if !st.online { cv.text(&tr("Internet lookups are off (Settings → General): only what is saved is shown."), x + 6.0, ry + 8.0, 11.5, c.sub, 0); ry += 22.0; }
    ry += 8.0;
    // what is missing on this computer
    let mut missing: Vec<String> = Vec::new();
    if !st.env.forge { missing.push(tr("forge was not found").to_string()); }
    if !st.env.helper { missing.push(tr("The Store's helper is not installed: Debian packages cannot be installed here").to_string()); }
    if !st.env.flatpak { missing.push(tr("Flatpak is not installed: only Debian packages are offered").to_string()); }
    for n in st.notes.clone().into_iter().take(4) { missing.push(n); }
    if !missing.is_empty() {
        ry += heading(cv, &tr("Notes"), x + 2.0, ry);
        for m in missing { for l in wrap(cv.p, &m, 12.0 * cv.s, 0, (w - 16.0) * cv.s) { cv.text(&l, x + 8.0, ry + 8.0, 12.0, c.sub, 0); ry += 18.0; } ry += 4.0; }
    }
    ry - y + 10.0
}

/// the jobs strip along the bottom: what is being done, how far, and a way to stop or dismiss it
fn paint_strip(cv: &mut Cv, st: &State, x: f32, y: f32, w: f32) {
    let c = cv.c;
    let jobs: Vec<Job> = st.queue.jobs.iter().rev().take(3).cloned().collect::<Vec<_>>().into_iter().rev().collect();
    let mut ry = y;
    for j in jobs {
        cv.pill(x, ry, w, 44.0, 12.0, match j.state { JobState::Failed => alpha(c.danger, 0.14), JobState::Done => alpha(c.accent, 0.12), _ => c.high });
        let (g, col) = match j.state { JobState::Done => ("check_circle", c.accent), JobState::Failed => ("error", c.danger), JobState::Cancelled => ("close", c.sub), _ => ("progress_activity", c.accent) };
        cv.glyph(g, x + 24.0, ry + 22.0, 20.0, col, j.state.finished());
        let verb = match (j.kind, j.state) {
            (Kind::Install, JobState::Done) => trf("{} installed", &[&j.label]), (Kind::Remove, JobState::Done) => trf("{} removed", &[&j.label]), (_, JobState::Done) => trf("{} updated", &[&j.label]),
            (_, JobState::Failed) => trf("{}: it did not work", &[&j.label]), (_, JobState::Cancelled) => trf("{}: cancelled", &[&j.label]),
            (Kind::Install, _) => trf("Installing {}", &[&j.label]), (Kind::Remove, _) => trf("Removing {}", &[&j.label]), (Kind::Check, _) => tr("Checking for updates").to_string(), (_, _) => trf("Updating {}", &[&j.label]),
        };
        let mut right = x + w - 12.0;
        if j.state.finished() { right = cv.btn(right, ry + 5.0, "Dismiss", "", Bk::Quiet, Hit::Dismiss(j.id), true); }
        else if j.state == JobState::Queued || (j.state == JobState::Running && j.source == Source::Flatpak) { right = cv.btn(right, ry + 5.0, "Cancel", "", Bk::Quiet, Hit::Cancel(j.id), true); }
        let room = right - (x + 52.0) - 10.0;
        let t = cv.cut(&verb, 12.5, 5, room * 0.5);
        cv.text(&t, x + 46.0, ry + 15.0, 12.5, c.text, 5);
        let detail = match &j.error {
            Some(e) => { let w0 = tr(jobs::error_words(e.kind)).to_string(); if e.text.is_empty() { w0 } else { format!("{w0} {}", e.text) } }
            None => if j.state == JobState::Authorising { tr("Waiting for the password…").to_string() } else if j.state == JobState::Queued { tr("Waiting its turn").to_string() } else { j.line.clone() },
        };
        let d = cv.cut(&detail, 11.0, 0, room);
        cv.text(&d, x + 46.0, ry + 31.0, 11.0, if j.state == JobState::Failed { c.danger } else { c.sub }, 0);
        // the bar
        if !j.state.finished() {
            let bw = (right - x - 46.0 - 10.0).max(40.0);
            cv.pill(x + 46.0, ry + 39.0, bw, 3.0, 1.5, alpha(c.sub, 0.25));
            match j.percent {
                Some(p) => cv.pill(x + 46.0, ry + 39.0, (bw * p as f32 / 100.0).max(3.0), 3.0, 1.5, c.accent),
                None => { let t = (crate::draw::clock_s() * 0.9).fract(); cv.pill(x + 46.0 + (bw - 60.0) * t, ry + 39.0, 60.0, 3.0, 1.5, c.accent); }
            }
        }
        ry += 50.0;
    }
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &mut State) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let col = p.colors.clone();
    let c = Pal {
        text: col.text, sub: col.m("on_surface_variant", (160, 160, 160), 1.0), accent: col.accent, container: col.m("surface_container", (5, 5, 5), 1.0),
        high: col.m("surface_container_high", (26, 26, 26), 1.0), highest: col.m("surface_container_highest", (42, 42, 42), 1.0), danger: col.m("error", (255, 180, 171), 1.0), on_primary: col.m("on_primary", (0, 0, 0), 1.0),
    };
    let frame = col.m("surface", (19, 19, 24), 1.0);
    if !crate::joined::lay(&mut pm) { Painter::outlined(&mut pm, 0.0, 0.0, wl * s, hl * s, 22.0 * s, frame, s, crate::draw::rim(col.hair, frame)); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wl - 2.0) * s, (hl - 2.0) * s, 21.0 * s);
    crate::finish::panel(&mut pm, bx, by, bw, bh, 21.0 * s, s, col.accent);
    crate::finish::glass_pane(&mut pm, bx, by, bw, bh, 21.0 * s);
    let m = crate::draw::pad_in(22.0, wl, hl, 18.0);
    let strip = st.strip_h();
    let (view_top, view_bottom) = (m + 58.0 + FIELD_H + 12.0, hl - m - strip);
    let mut hits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
    // the screen's own content goes on a layer, scrolled, then cut to its place
    let (cx, cw) = (m + RAIL_W + 16.0, wl - 2.0 * m - RAIL_W - 16.0);
    let scroll_now = { if (st.glide.to - st.scroll).abs() > 0.01 { st.glide.go(st.scroll, false); } st.glide.now() };
    st.wanted.clear();
    let layer = Pixmap::new(w, h);
    let mut content_h = 0.0;
    let mut layer_hits = Vec::new();
    if let Some(mut layer) = layer {
        let top = view_top - scroll_now;
        {
            let mut cv = Cv { p: &mut *p, pm: layer.as_mut(), hits: Vec::new(), s, c, top: view_top, bottom: view_bottom, hover: st.hover, focus: st.focus };
            content_h = match st.screen {
                Screen::Home => paint_home(&mut cv, st, cx, top, cw),
                Screen::Results => paint_results(&mut cv, st, cx, top, cw),
                Screen::App(i) => paint_app(&mut cv, st, i, cx, top, cw),
                Screen::Installed => paint_installed(&mut cv, st, cx, top, cw),
                Screen::Updates => paint_updates(&mut cv, st, cx, top, cw),
                Screen::Settings => paint_settings(&mut cv, st, cx, top, cw),
            };
            layer_hits = std::mem::take(&mut cv.hits);
        }
        crate::draw::blit_clip(&mut pm, &layer, 0.0, view_top * s, w as f32, (view_bottom - view_top).max(1.0) * s);
    }
    st.max_scroll = (content_h - (view_bottom - view_top)).max(0.0);
    let mut cv = Cv { p, pm, hits: Vec::new(), s, c, top: 0.0, bottom: hl, hover: st.hover, focus: st.focus };
    // the header
    cv.pill(m, m, 44.0, 44.0, 22.0, c.accent);
    cv.glyph("inventory_2", m + 22.0, m + 22.0, 24.0, c.on_primary, true);
    cv.text(&tr("Store"), m + 56.0, m + 13.0, 20.0, c.text, 5);
    let status = if st.load == Load::Loading { tr("Loading the catalogue…").to_string() } else if st.refreshing { tr("Updating the catalogue…").to_string() } else if !st.online { format!("{} · {}", st.age_text(), tr("Internet lookups are off")) } else { st.age_text() };
    let status = cv.cut(&status, 11.5, 0, wl - 2.0 * m - 56.0 - 60.0);
    cv.text(&status, m + 56.0, m + 33.0, 11.5, c.sub, 0);
    cv.glyph("close", wl - m - 16.0, m + 16.0, 22.0, if st.hover == Some(Hit::Close) { c.text } else { c.sub }, false);
    cv.hit(wl - m - 34.0, m - 2.0, 36.0, 36.0, Hit::Close);
    cv.ring(wl - m - 34.0, m - 2.0, 36.0, 36.0, Hit::Close, 10.0);
    // the rail
    let rail: [(&str, &str); 4] = [("apps", "Home"), ("inventory_2", "Installed"), ("update", "Updates"), ("settings", "Settings")];
    let updates_n = st.installed.deb.values().filter(|i| i.update_to.is_some()).count() + st.installed.flatpak.values().filter(|i| i.update_to.is_some()).count();
    let cur = match st.screen { Screen::Home | Screen::Results | Screen::App(_) => 0u8, Screen::Installed => 1, Screen::Updates => 2, Screen::Settings => 3 };
    for (k, (g, label)) in rail.iter().enumerate() {
        let y = m + 58.0 + k as f32 * 50.0;
        let on = k as u8 == cur;
        let hov = st.hover == Some(Hit::Rail(k as u8));
        cv.pill(m, y, RAIL_W, 44.0, 14.0, if on { c.accent } else if hov { c.high } else { alpha(c.high, 0.0) });
        let fg = if on { c.on_primary } else { c.text };
        cv.glyph(g, m + 26.0, y + 22.0, 21.0, fg, on);
        cv.text(label, m + 50.0, y + 22.0, 13.5, fg, 5);
        if k == 2 && updates_n > 0 { let n = updates_n.to_string(); let bwid = cv.w(&n, 11.0, 5) + 14.0; cv.pill(m + RAIL_W - bwid - 12.0, y + 12.0, bwid, 20.0, 10.0, if on { c.on_primary } else { c.accent }); cv.text(&n, m + RAIL_W - bwid - 5.0, y + 22.0, 11.0, if on { c.accent } else { c.on_primary }, 5); }
        cv.hit(m, y, RAIL_W, 44.0, Hit::Rail(k as u8));
        cv.ring(m, y, RAIL_W, 44.0, Hit::Rail(k as u8), 14.0);
    }
    // where things stand, under the rail
    let sy = m + 58.0 + 4.0 * 50.0 + 12.0;
    let line = |cv: &mut Cv, y: f32, t: String| { let t = cv.cut(&t, 10.5, 0, RAIL_W - 8.0); cv.text(&t, m + 8.0, y, 10.5, c.sub, 0); };
    if let Some(d) = &st.data {
        let (n_deb, n_fp) = (d.cat.apps.iter().filter(|a| a.deb.is_some()).count(), d.cat.apps.iter().filter(|a| a.flatpak.is_some()).count());
        if st.cfg.prefs.deb_on { line(&mut cv, sy, trf("Debian: {} apps", &[&n_deb])); }
        if st.cfg.prefs.flatpak_on { line(&mut cv, sy + 18.0, trf("Flatpak: {} apps", &[&n_fp])); }
    }
    // the search field
    let (fx, fy) = (cx, m + 58.0);
    cv.pill(fx, fy, cw, FIELD_H, 14.0, c.high);
    let mid = fy + FIELD_H / 2.0;
    cv.glyph("search", fx + 24.0, mid, 20.0, c.accent, false);
    let tx = fx + 46.0;
    let tid = crate::draw::mid("typed-store", 0);
    let shown = crate::typed::fit_end(cv.p, &st.query, 15.0 * s, (fx + cw - 50.0 - tx) * s).to_string();
    let end = cv.p.typed(&mut cv.pm, tid, &shown, tx * s, mid * s, 15.0 * s, c.text, 0);
    let ha = crate::typed::hint(tid, st.query.is_empty());
    if ha > 0.01 { cv.p.text(&mut cv.pm, &tr(if matches!(st.screen, Screen::Installed) { "Search what you have installed" } else { "Search apps" }), tx * s, mid * s, 15.0 * s, crate::typed::faded(col.dim, ha), false); }
    if !st.query.is_empty() || st.cat.is_some() {
        cv.glyph("close", fx + cw - 24.0, mid, 18.0, if st.hover == Some(Hit::Clear) { c.text } else { c.sub }, false);
        cv.hit(fx + cw - 42.0, fy, 42.0, FIELD_H, Hit::Clear);
    }
    cv.hit(fx, fy, cw - 42.0, FIELD_H, Hit::Search);
    let caret = (end + s - 3.0 * s * ha).max(tx * s);
    Painter::pill(&mut cv.pm, caret, (mid - 10.0) * s, 2.0 * s, 20.0 * s, s, c.accent);
    // a way back from an app's page or a list: in the header, next to the close button (Esc does it too)
    if matches!(st.screen, Screen::App(_)) || (matches!(st.screen, Screen::Results) && (st.cat.is_some() || !st.query.is_empty())) {
        cv.btn(wl - m - 44.0, m + 5.0, "Back", "arrow_back", Bk::Quiet, Hit::Back, true);
    }
    // the content's hits, then the jobs strip
    let mut all = layer_hits;
    all.extend(std::mem::take(&mut cv.hits));
    if strip > 0.0 { cv.top = 0.0; cv.bottom = hl; paint_strip(&mut cv, st, cx, hl - m - strip + 6.0, cw); }
    all.extend(std::mem::take(&mut cv.hits));
    hits.extend(all);
    drop(cv);
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in canvas.iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    st.hits = hits.clone();
    hits
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::build;
    use crate::store::curated::{Curated, Origin};
    use crate::store::catalogue::{Catalogue, Inst, Prefs};
    use crate::store::run::{Fake, Out};

    fn sample_state(tag: &str) -> State {
        let root = std::env::temp_dir().join(format!("parallax-storeui-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::new(root);
        build::build_flathub_from(include_str!("../testdata/store/flathub-appstream-sample.xml").as_bytes(), &paths, "en", "s").unwrap();
        build::build_debian_from(vec![include_str!("../testdata/store/debian-dep11-sample.yml").as_bytes()], &paths, "en", "s").unwrap();
        let (_, fp) = cache::read_index(&paths, Source::Flatpak).unwrap();
        let (_, dbs) = cache::read_index(&paths, Source::Deb).unwrap();
        let mut forge = std::collections::HashMap::new();
        forge.insert("secrets".to_string(), ("12.0-2".to_string(), false));
        forge.insert("homebank".to_string(), ("5.9.2-1".to_string(), true));
        forge.insert("trader".to_string(), ("1.0".to_string(), false));
        let deb = build::offered(dbs, Some(&forge));
        let cur = Curated::parse(r#"{"schema":1,"product":"parallax-store","serial":2,
            "featured":[{"app":"ai.jan.Jan","blurb":"Chat with models on your own computer."},{"app":"app.drey.Biblioteca"}],
            "collections":[{"id":"dev","title":"For developers","icon":"code","apps":["app.drey.Biblioteca","ai.jan.Jan","org.gnome.World.Secrets"]}],
            "notes":{"ai.jan.jan":"A note from the owner."}}"#).unwrap();
        let cat = Catalogue::build(deb, fp, cur, &Prefs::default());
        let mut st = State::new(Cfg::from_settings(&serde_json::json!({}), "en"), true);
        st.paths = paths;
        st.data = Some(Arc::new(Loaded { cat, curated_from: Origin::Baseline, notes: vec!["A note.".into()], built_flatpak: Some(cache::now_secs() - 90_000), built_deb: Some(cache::now_secs()) }));
        st.load = Load::Ready;
        st.env = Env { helper: true, flatpak: true, forge: true, flathub: true };
        st.installed.deb.insert("homebank".into(), Inst { version: "5.9.1-1".into(), held: false, update_to: Some("5.9.2-1".into()) });
        st.installed.flatpak.insert("app.drey.Biblioteca".into(), Inst { version: "1".into(), ..Default::default() });
        st.research();
        st
    }

    fn paint_at(st: &mut State, s: f32) -> Vec<(f32, f32, f32, f32, Hit)> {
        let mut p = Painter::new();
        let (w, h) = ((W as f32 * s) as u32, (H as f32 * s) as u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let hits = paint(&mut p, &mut buf, w, h, s, 1.0, st);
        assert!(buf.iter().any(|b| *b != 0), "something was drawn");
        hits
    }

    fn check_hits(hits: &[(f32, f32, f32, f32, Hit)], what: &str) {
        for (x, y, w, h, hit) in hits {
            assert!(x.is_finite() && y.is_finite() && *w > 0.0 && *h > 0.0, "{what}: {hit:?} {x} {y} {w} {h}");
            assert!(*x >= -1.0 && *y >= -1.0 && x + w <= W as f32 + 1.0 && y + h <= H as f32 + 1.0, "{what}: {hit:?} is outside the window: {x} {y} {w} {h}");
        }
        assert!(hits.iter().any(|h| h.4 == Hit::Close), "{what}: a way to close it");
        for k in 0..4 { assert!(hits.iter().any(|h| h.4 == Hit::Rail(k)), "{what}: rail {k}"); }
        assert!(hits.iter().any(|h| h.4 == Hit::Search), "{what}: the search box");
    }

    #[test]
    fn every_screen_paints_with_hits_inside_the_window() {
        for scale in [1.0, 2.0] {
            let mut st = sample_state("screens");
            check_hits(&paint_at(&mut st, scale), "home");
            st.query = "jan".into();
            st.typed_changed();
            assert!(matches!(st.screen, Screen::Results));
            let hits = paint_at(&mut st, scale);
            check_hits(&hits, "results");
            assert!(hits.iter().any(|h| matches!(h.4, Hit::Open(_))));
            let jan = st.data.as_ref().unwrap().cat.find("ai.jan.Jan").unwrap();
            st.press(Hit::Open(jan));
            assert!(matches!(st.screen, Screen::App(i) if i == jan));
            check_hits(&paint_at(&mut st, scale), "app page, no page data yet");
            st.page = Some(("ai.jan.jan".into(), Page { homepage: "https://jan.ai/".into(), permissions: vec![crate::store::system::Perm { text: "Network access".into(), broad: false }, crate::store::system::Perm { text: "Can use your SSH keys".into(), broad: true }], ..Default::default() }));
            let hits = paint_at(&mut st, scale);
            check_hits(&hits, "app page");
            assert!(hits.iter().any(|h| matches!(h.4, Hit::Install(..))), "an app that is not installed offers Install");
            assert!(hits.iter().any(|h| h.4 == Hit::Back));
            assert!(hits.iter().any(|h| h.4 == Hit::Homepage));
            st.press(Hit::Rail(1));
            let hits = paint_at(&mut st, scale);
            check_hits(&hits, "installed");
            assert!(hits.iter().any(|h| matches!(h.4, Hit::Remove(..))), "an installed app offers Remove");
            st.press(Hit::Rail(2));
            let hits = paint_at(&mut st, scale);
            check_hits(&hits, "updates");
            assert!(hits.iter().any(|h| h.4 == Hit::UpdateAll));
            assert!(hits.iter().any(|h| matches!(h.4, Hit::Update(..))));
            st.press(Hit::Rail(3));
            let hits = paint_at(&mut st, scale);
            check_hits(&hits, "settings");
            for t in 0..4 { assert!(hits.iter().any(|h| h.4 == Hit::Toggle(t)), "toggle {t}"); }
            for k in 0..3 { assert!(hits.iter().any(|h| h.4 == Hit::Prefer(k)), "prefer {k}"); }
            assert!(hits.iter().any(|h| h.4 == Hit::Refresh) && hits.iter().any(|h| h.4 == Hit::ClearCache));
            let _ = std::fs::remove_dir_all(&st.paths.root);
        }
    }

    /// the screens as pictures, to look at: `PARALLAX_STORE_DUMP=/some/folder cargo test dump_screens -- --ignored`
    #[test]
    #[ignore]
    fn dump_screens() {
        let Some(dir) = std::env::var_os("PARALLAX_STORE_DUMP").map(PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = sample_state("dump");
        st.queue.enqueue(Kind::Install, Source::Flatpak, vec!["ai.jan.Jan".into()], "Jan").unwrap();
        let id = st.queue.jobs[0].id;
        st.queue.mark_started(id);
        st.queue.apply(&Event::Progress(id, Some(42), "Installing… 42%".into()));
        let shot = |st: &mut State, name: &str| {
            let mut p = Painter::new();
            let (w, h) = (W, H);
            let mut buf = vec![0u8; (w * h * 4) as usize];
            paint(&mut p, &mut buf, w, h, 1.0, 1.0, st);
            // (premultiplied B, G, R, A over a plain background, as PNG)
            let mut rgba = Vec::with_capacity(buf.len());
            for px in buf.chunks_exact(4) { let a = px[3] as u32; let bg = 30u32; rgba.extend_from_slice(&[(px[2] as u32 + bg * (255 - a) / 255) as u8, (px[1] as u32 + bg * (255 - a) / 255) as u8, (px[0] as u32 + bg * (255 - a) / 255) as u8, 255]); }
            let f = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        };
        shot(&mut st, "home");
        st.query = "e".into();
        st.typed_changed();
        shot(&mut st, "results");
        let jan = st.data.as_ref().unwrap().cat.find("ai.jan.Jan").unwrap();
        st.press(Hit::Open(jan));
        let jd = cache::read_detail(&st.paths, st.app(jan).unwrap().flatpak.as_ref().unwrap());
        st.page = Some(("ai.jan.jan".into(), Page { detail: jd, homepage: "https://jan.ai/".into(), sizes: [(Source::Flatpak, (112_400_000, 357_000_000))].into_iter().collect(), permissions: vec![crate::store::system::Perm { text: "Network access".into(), broad: false }, crate::store::system::Perm { text: "Can use your SSH keys".into(), broad: true }], problems: vec![] }));
        shot(&mut st, "app");
        st.press(Hit::Rail(1));
        shot(&mut st, "installed");
        st.press(Hit::Rail(2));
        shot(&mut st, "updates");
        st.press(Hit::Rail(3));
        shot(&mut st, "settings");
    }

    #[test]
    fn home_shows_the_featured_card_and_collections_and_categories() {
        let mut st = sample_state("home");
        let hits = paint_at(&mut st, 1.0);
        assert!(hits.iter().any(|h| h.4 == Hit::FeatNext) && hits.iter().any(|h| h.4 == Hit::FeatPrev), "two featured apps: arrows");
        assert!(hits.iter().filter(|h| matches!(h.4, Hit::Cat(_))).count() >= 3);
        assert!(hits.iter().filter(|h| matches!(h.4, Hit::Open(_))).count() >= 3, "the card and the collection's tiles");
        st.press(Hit::FeatNext);
        assert_eq!(st.feat, 1);
        st.press(Hit::FeatNext);
        assert_eq!(st.feat, 0);
        let _ = std::fs::remove_dir_all(&st.paths.root);
    }

    #[test]
    fn empty_and_loading_states_paint() {
        let mut st = State::new(Cfg::from_settings(&serde_json::json!({}), "en"), false);
        check_hits(&paint_at(&mut st, 1.0), "loading");
        st.load = Load::Ready;
        st.data = Some(Arc::new(Loaded { cat: Catalogue::default(), curated_from: Origin::Nothing, notes: vec![], built_flatpak: None, built_deb: None }));
        check_hits(&paint_at(&mut st, 1.0), "empty catalogue");
        for s in [Screen::Installed, Screen::Updates, Screen::Settings, Screen::App(5), Screen::Results] { st.screen = s; check_hits(&paint_at(&mut st, 1.0), &format!("{s:?} without data")); }
    }

    #[test]
    fn install_goes_to_the_chosen_source_and_needs_the_tools() {
        let mut st = sample_state("install");
        let c = &st.data.as_ref().unwrap().cat;
        let jan = c.find("ai.jan.Jan").unwrap();
        let secrets = c.find("org.gnome.World.Secrets").unwrap();
        let cmds = st.press(Hit::Install(jan, Source::Flatpak));
        assert!(cmds.contains(&Cmd::Jobs));
        let j = &st.queue.jobs[0];
        assert_eq!((j.kind, j.source, j.target.as_slice()), (Kind::Install, Source::Flatpak, &["ai.jan.Jan".to_string()][..]));
        assert!(st.press(Hit::Install(jan, Source::Flatpak)).iter().all(|c| *c != Cmd::Jobs), "the same job twice is refused");
        st.press(Hit::Install(secrets, Source::Deb));
        assert_eq!(st.queue.jobs[1].target, ["secrets"]);
        // a Debian package without the helper, a Flatpak without Flathub: nothing is queued
        let mut bare = sample_state("bare");
        bare.env.helper = false;
        bare.env.flathub = false;
        let s2 = bare.data.as_ref().unwrap().cat.find("org.gnome.World.Secrets").unwrap();
        let j2 = bare.data.as_ref().unwrap().cat.find("ai.jan.Jan").unwrap();
        bare.press(Hit::Install(s2, Source::Deb));
        bare.press(Hit::Install(j2, Source::Flatpak));
        assert!(bare.queue.jobs.is_empty());
        let _ = std::fs::remove_dir_all(&st.paths.root);
        let _ = std::fs::remove_dir_all(&bare.paths.root);
    }

    #[test]
    fn remove_asks_twice_and_the_first_press_asks_forge_what_goes_with_it() {
        let mut st = sample_state("remove");
        let hb = st.data.as_ref().unwrap().cat.find("homebank.desktop").unwrap();
        let cmds = st.press(Hit::Remove(hb, Source::Deb));
        assert!(st.queue.jobs.is_empty(), "one press only asks");
        assert!(cmds.contains(&Cmd::Plan("homebank".into())));
        st.screen = Screen::Installed;
        let hits = paint_at(&mut st, 1.0);
        assert!(hits.iter().any(|h| h.4 == Hit::Remove(hb, Source::Deb)), "the button now says Remove?");
        let cmds = st.press(Hit::Remove(hb, Source::Deb));
        assert!(cmds.contains(&Cmd::Jobs));
        assert_eq!((st.queue.jobs[0].kind, st.queue.jobs[0].target.as_slice()), (Kind::Remove, &["homebank".to_string()][..]));
        // (another button between the two presses cancels the question)
        let mut st2 = sample_state("remove2");
        let bib = st2.data.as_ref().unwrap().cat.find("app.drey.Biblioteca").unwrap();
        st2.press(Hit::Remove(bib, Source::Flatpak));
        st2.press(Hit::Rail(0));
        st2.press(Hit::Remove(bib, Source::Flatpak));
        assert!(st2.queue.jobs.is_empty());
        let _ = std::fs::remove_dir_all(&st.paths.root);
        let _ = std::fs::remove_dir_all(&st2.paths.root);
    }

    #[test]
    fn update_all_makes_one_job_per_source_that_has_updates() {
        let mut st = sample_state("updall");
        st.installed.flatpak.get_mut("app.drey.Biblioteca").unwrap().update_to = Some("newer".into());
        st.press(Hit::UpdateAll);
        let kinds: Vec<(Kind, Source)> = st.queue.jobs.iter().map(|j| (j.kind, j.source)).collect();
        assert_eq!(kinds, [(Kind::UpdateAll, Source::Deb), (Kind::UpdateAll, Source::Flatpak)]);
        let mut none = sample_state("updnone");
        none.installed.deb.clear();
        none.installed.flatpak.clear();
        none.press(Hit::UpdateAll);
        assert!(none.queue.jobs.is_empty());
        let _ = std::fs::remove_dir_all(&st.paths.root);
        let _ = std::fs::remove_dir_all(&none.paths.root);
    }

    #[test]
    fn keys_go_back_step_by_step_and_tab_walks_the_buttons() {
        let mut st = sample_state("keys");
        paint_at(&mut st, 1.0);
        st.query = "jan".into();
        st.typed_changed();
        let jan = st.data.as_ref().unwrap().cat.find("ai.jan.Jan").unwrap();
        st.press(Hit::Open(jan));
        assert!(matches!(st.screen, Screen::App(_)));
        assert_eq!(st.key(Keysym::Escape, false, false, false), Some(vec![Cmd::Redraw]));
        assert!(matches!(st.screen, Screen::Results), "Esc: back to the results");
        assert_eq!(st.key(Keysym::Escape, false, false, false), Some(vec![Cmd::Redraw]));
        assert!(matches!(st.screen, Screen::Home) || st.query.is_empty());
        st.query.clear();
        st.screen = Screen::Home;
        assert_eq!(st.key(Keysym::Escape, false, false, false), Some(vec![Cmd::Close]), "Esc on Home closes");
        // Tab: a focus ring that moves through what is drawn, and Enter presses it
        paint_at(&mut st, 1.0);
        assert!(st.focus.is_none());
        st.key(Keysym::Tab, false, false, false);
        let first = st.focus.unwrap();
        st.key(Keysym::Tab, false, false, false);
        assert_ne!(st.focus.unwrap(), first);
        st.key(Keysym::ISO_Left_Tab, false, false, true);
        assert_eq!(st.focus.unwrap(), first);
        paint_at(&mut st, 1.0);
        let cmds = st.key(Keysym::Return, false, false, false).unwrap();
        assert!(!cmds.is_empty(), "Enter presses the focused thing: {first:?}");
        // space with nothing focused is text for the search box, not a key of the window
        st.focus = None;
        assert_eq!(st.key(Keysym::space, false, false, false), None);
        assert_eq!(st.key(Keysym::a, false, false, false), None);
        assert!(matches!(st.key(Keysym::_3, true, false, false), Some(_)) && st.screen == Screen::Updates);
        let _ = std::fs::remove_dir_all(&st.paths.root);
    }

    #[test]
    fn typing_searches_and_clearing_goes_home() {
        let mut st = sample_state("typing");
        st.query = "secrets".into();
        let cmds = st.typed_changed();
        assert_eq!(cmds, vec![Cmd::Redraw]);
        assert!(matches!(st.screen, Screen::Results));
        assert_eq!(st.results.len(), 1);
        st.press(Hit::Clear);
        assert!(st.query.is_empty() && matches!(st.screen, Screen::Home));
        // (on Installed the box filters that list and stays there)
        st.press(Hit::Rail(1));
        st.query = "zzz".into();
        st.typed_changed();
        assert_eq!(st.screen, Screen::Installed);
        let _ = std::fs::remove_dir_all(&st.paths.root);
    }

    #[test]
    fn job_events_move_the_queue_and_ask_for_fresh_state_at_the_end() {
        let mut st = sample_state("events");
        let jan = st.data.as_ref().unwrap().cat.find("ai.jan.Jan").unwrap();
        st.press(Hit::Install(jan, Source::Flatpak));
        let id = st.queue.jobs[0].id;
        st.queue.mark_started(id);
        let cmds = st.msg(Msg::Job(Event::Progress(id, Some(40), "Installing… 40%".into())));
        assert!(!cmds.contains(&Cmd::Installed));
        let hits = paint_at(&mut st, 1.0);
        assert!(hits.iter().any(|h| h.4 == Hit::Cancel(id)), "a running Flatpak job can be stopped");
        let cmds = st.msg(Msg::Job(Event::Finished(id, Ok(()))));
        assert!(cmds.contains(&Cmd::Installed));
        let hits = paint_at(&mut st, 1.0);
        assert!(hits.iter().any(|h| h.4 == Hit::Dismiss(id)));
        st.press(Hit::Dismiss(id));
        assert!(st.queue.jobs.is_empty());
        let _ = std::fs::remove_dir_all(&st.paths.root);
    }

    #[test]
    fn what_threads_bring_is_applied() {
        let mut st = sample_state("msgs");
        let mut inst = Installed::default();
        inst.deb.insert("secrets".into(), Inst::default());
        let cmds = st.msg(Msg::Installed(inst, vec!["flatpak: not found".into()], Env { helper: true, flatpak: false, forge: true, flathub: false }));
        assert!(cmds.contains(&Cmd::Redraw));
        assert!(!st.env.flatpak && st.notes.iter().any(|n| n.contains("not found")));
        let cmds = st.msg(Msg::Refreshed(vec!["flathub-appstream".into()], vec![]));
        assert!(cmds.contains(&Cmd::Load));
        // a page for an app that is no longer the open one is dropped
        st.press(Hit::Open(0));
        st.msg(Msg::Page("someone.else".into(), Box::new(Page::default())));
        assert!(st.page.is_none());
        let key = st.app(0).unwrap().key.clone();
        st.msg(Msg::Page(key, Box::new(Page::default())));
        assert!(st.page.is_some());
        let _ = std::fs::remove_dir_all(&st.paths.root);
    }

    #[test]
    fn the_command_can_name_an_app_to_open() {
        let mut st = sample_state("pending");
        st.pending = Some("app.drey.Biblioteca".into());
        let l = Loaded { cat: Catalogue::build(vec![], vec![Entry { source: Some(Source::Flatpak), id: "app.drey.Biblioteca".into(), pkg: "app.drey.Biblioteca".into(), name: "Biblioteca".into(), ..Default::default() }], Curated::default(), &Prefs::default()), curated_from: Origin::Nothing, notes: vec![], built_flatpak: None, built_deb: None };
        let cmds = st.msg(Msg::Loaded(Box::new(l)));
        assert!(matches!(st.screen, Screen::App(0)));
        assert!(cmds.contains(&Cmd::Page(0)));
        let _ = std::fs::remove_dir_all(&st.paths.root);
        let _ = Fake(|_: &str, _: &[String]| Ok(Out::default()));
    }
}
