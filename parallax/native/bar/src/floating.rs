//! Floating workspaces and the endless canvas of one (docs/PAN.md).
//!
//! `parallax floating toggle` (Super+B) turns the focused workspace into a floating one (Umbriel's
//! stacking layout, set for that workspace alone) and back, and keeps where each window was: the
//! arrangement of a workspace is remembered per workspace, between toggles and between runs.
//! Holding Super+Alt and moving the mouse pans every window of that workspace together.
//!
//! Umbriel can't put a window off the screen: a floating window keeps a quarter of itself (10 to
//! 75 px) inside the usable area, whatever it is told. So the shell keeps the canvas itself: each
//! window has a place on an endless canvas and the workspace a view offset, a window's real place
//! is the canvas place plus the offset, held back by the same rule Umbriel has (clamp_origin), and
//! the canvas place is what is saved. A window panned far off the screen waits at the edge, shown
//! by a sliver, and comes back to its true place when the view comes back. The arithmetic is here
//! without any I/O, and the rest talks to Umbriel through `Wm`, so tests drive a pretend Umbriel.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// the saved file's format; a file of a higher number is another Parallax's and is left alone
pub const VERSION: u32 = 1;
/// the height of Umbriel's title bar (appearance.title_bar.height, 28 unless set otherwise): a
/// window with one can't go above the top of the usable area by that much
const TITLE_BAR: i32 = 28;
/// canvas places and the view are kept within this many pixels of the origin
const FAR: i32 = 1_000_000;
/// the diagonal step between windows that open on top of each other (Umbriel's own is at least 32)
const STEP: i32 = 32;
/// the one Umbriel setting touched while panning: moves are instant, as a held mouse needs
const ANIM_KEY: &str = "animation.windows_move.enabled";

// ── geometry ─────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

impl Rect {
    pub fn intersects(&self, o: &Rect) -> bool {
        (self.x as i64) < o.x as i64 + o.w as i64 && (o.x as i64) < self.x as i64 + self.w as i64
            && (self.y as i64) < o.y as i64 + o.h as i64 && (o.y as i64) < self.y as i64 + self.h as i64
    }
}

fn sat(v: i64) -> i32 { v.clamp(-(FAR as i64), FAR as i64) as i32 }

/// how much of a floating window Umbriel keeps inside the usable area on an axis (floatingKeepVisible
/// in src/view/floating.h): a quarter of it, not less than 10 px and not more than 75
pub fn keep_visible(size: i32) -> i32 { (size / 4).clamp(10, 75) }

/// where Umbriel puts a floating window asked to be at `origin`: pulled back until `keep_visible`
/// of it is inside the usable area on both axes, and below the top by its title bar (clampFloatingOrigin
/// and keepTitleBarReachable). `origin` is the window's own top left, the title bar above it
pub fn clamp_origin(origin: (i32, i32), size: (i32, i32), usable: Rect, title: i32) -> (i32, i32) {
    let (vx, vy) = (keep_visible(size.0) as i64, keep_visible(size.1) as i64);
    let axis = |v: i32, at: i32, len: i32, size: i32, vis: i64| -> i32 {
        let (low, high) = (at as i64 + vis - size as i64, at as i64 + len as i64 - vis);
        if low > high { sat(low) } else { sat((v as i64).clamp(low, high)) }
    };
    let x = axis(origin.0, usable.x, usable.w, size.0, vx);
    let mut y = axis(origin.1, usable.y, usable.h, size.1, vy);
    if title > 0 && y < usable.y + title { y = usable.y + title; }
    (x, y)
}

/// the pointer's movements added up, whole pixels out and the fraction kept for the next (a slow
/// mouse moves a fraction of a pixel at a time and would never move anything otherwise). Kept in
/// millionths of a pixel, so ten steps of 0.3 are 3 and not 2.9999999999999996
#[derive(Debug, Default, Clone)]
pub struct Subpixel { x: i64, y: i64 }

impl Subpixel {
    pub fn add(&mut self, dx: f64, dy: f64, speed: f64) -> (i32, i32) {
        // (a broken number never gets in: it would stay in the sum for good; a huge one is cut)
        let micro = |v: f64| if v.is_finite() { ((v * speed).clamp(-100_000.0, 100_000.0) * 1e6).round() as i64 } else { 0 };
        self.x += micro(dx);
        self.y += micro(dy);
        let (ix, iy) = (self.x / 1_000_000, self.y / 1_000_000);
        self.x -= ix * 1_000_000;
        self.y -= iy * 1_000_000;
        (ix as i32, iy as i32)
    }
}

// ── the canvas ───────────────────────────────────────────────────────────────────────────────

/// a window as Umbriel shows it now
#[derive(Clone, Debug, PartialEq)]
pub struct Obs {
    pub id: String,
    pub app_id: String,
    pub pid: i64,
    pub origin: (i32, i32),
    pub size: (i32, i32),
    pub title_bar: bool,
    pub floating: bool,
}

/// a window of a canvas: its place on it (x, y), its size and where it was last seen on the screen
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    #[serde(default)]
    pub app_id: String,
    #[serde(default = "no_pid")]
    pub pid: i64,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    #[serde(default)]
    pub title_bar: bool,
    #[serde(default)]
    pub placed: Option<[i32; 2]>,
}

fn no_pid() -> i64 { -1 }

impl Item {
    fn from_obs(o: &Obs, view: (i32, i32)) -> Item {
        Item { id: o.id.clone(), app_id: o.app_id.clone(), pid: o.pid, x: sat(o.origin.0 as i64 - view.0 as i64), y: sat(o.origin.1 as i64 - view.1 as i64),
               w: o.size.0, h: o.size.1, title_bar: o.title_bar, placed: Some([o.origin.0, o.origin.1]) }
    }
    /// the same window: Umbriel's names for windows are only kept while it runs, so a saved one is
    /// the same only when the program (and the process, where both are known) is too
    fn same_window(&self, o: &Obs) -> bool {
        self.id == o.id && self.app_id == o.app_id && (self.pid <= 0 || o.pid <= 0 || self.pid == o.pid)
    }
    fn title(&self) -> i32 { if self.title_bar { TITLE_BAR } else { 0 } }
}

/// what reconciling a canvas with the screen found
#[derive(Debug, Default, PartialEq)]
pub struct Changes { pub added: usize, pub dropped: usize, pub moved: usize }

/// the windows of a workspace on their endless canvas, and where it is looked at from
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Canvas { pub view: (i32, i32), pub items: Vec<Item> }

impl Canvas {
    /// where a window is wanted on the screen (before Umbriel's rule holds it back)
    pub fn screen(&self, it: &Item) -> (i32, i32) { (sat(it.x as i64 + self.view.0 as i64), sat(it.y as i64 + self.view.1 as i64)) }

    /// where it will be: the wanted place held back as Umbriel will
    pub fn target(&self, it: &Item, usable: Rect) -> (i32, i32) { clamp_origin(self.screen(it), (it.w, it.h), usable, it.title()) }

    /// whether the window is wholly off the usable area at its true place (it waits at an edge)
    pub fn parked(&self, it: &Item, usable: Rect) -> bool {
        let s = self.screen(it);
        !Rect { x: s.0, y: s.1, w: it.w, h: it.h }.intersects(&usable)
    }

    pub fn visible(&self, usable: Rect) -> usize { self.items.iter().filter(|i| !self.parked(i, usable)).count() }

    /// slide the view: every window goes with it
    pub fn pan(&mut self, dx: i32, dy: i32) {
        self.view = (sat(self.view.0 as i64 + dx as i64), sat(self.view.1 as i64 + dy as i64));
    }

    /// the screen's windows against the canvas: a window not there before is put on the canvas where
    /// it is (a new window opened while panned opens where you are looking), one that is gone is
    /// dropped, and one moved by hand since it was placed keeps its new place. One at the place
    /// it was put (or at the place the rule gives its canvas place) has not moved, even if the canvas
    /// has it much farther away
    pub fn reconcile(&mut self, obs: &[Obs], usable: Rect) -> Changes {
        let mut ch = Changes::default();
        let old = std::mem::take(&mut self.items);
        let mut out = Vec::with_capacity(obs.len());
        for o in obs {
            match old.iter().find(|i| i.same_window(o)) {
                Some(i) => {
                    let mut it = i.clone();
                    it.w = o.size.0;
                    it.h = o.size.1;
                    it.title_bar = o.title_bar;
                    let predicted = clamp_origin(self.screen(&it), o.size, usable, it.title());
                    if it.placed != Some([o.origin.0, o.origin.1]) && o.origin != predicted {
                        it.x = sat(o.origin.0 as i64 - self.view.0 as i64);
                        it.y = sat(o.origin.1 as i64 - self.view.1 as i64);
                        ch.moved += 1;
                    }
                    it.placed = Some([o.origin.0, o.origin.1]);
                    out.push(it);
                }
                None => { out.push(Item::from_obs(o, self.view)); ch.added += 1; }
            }
        }
        ch.dropped = old.iter().filter(|i| !obs.iter().any(|o| i.same_window(o))).count();
        self.items = out;
        ch
    }

    /// after a pan: the places Umbriel really has now are what the next look compares with.
    /// Windows already on the canvas keep their canvas place (the screen holds them back, so it
    /// can't tell where they are), new ones join, gone ones go
    pub fn settle(&mut self, obs: &[Obs]) {
        let old = std::mem::take(&mut self.items);
        self.items = obs.iter().map(|o| match old.iter().find(|i| i.same_window(o)) {
            Some(i) => Item { w: o.size.0, h: o.size.1, title_bar: o.title_bar, placed: Some([o.origin.0, o.origin.1]), ..i.clone() },
            None => Item::from_obs(o, self.view),
        }).collect();
    }

    /// the moves a pan needs: each window whose place now differs from the last one asked for
    pub fn moves(&self, sent: &mut HashMap<String, (i32, i32)>, usable: Rect) -> Vec<(String, (i32, i32))> {
        let mut out = Vec::new();
        for it in &self.items {
            let t = self.target(it, usable);
            let last = sent.get(&it.id).copied().or(it.placed.map(|p| (p[0], p[1])));
            if last != Some(t) {
                sent.insert(it.id.clone(), t);
                out.push((it.id.clone(), t));
            }
        }
        out
    }

    /// look from where the windows are: their middle at the middle of the usable area
    pub fn home(&mut self, usable: Rect) {
        if self.items.is_empty() { return; }
        let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        for i in &self.items {
            x0 = x0.min(i.x as i64);
            y0 = y0.min(i.y as i64);
            x1 = x1.max(i.x as i64 + i.w as i64);
            y1 = y1.max(i.y as i64 + i.h as i64);
        }
        let (cx, cy) = ((x0 + x1) / 2, (y0 + y1) / 2);
        self.view = (sat(usable.x as i64 + usable.w as i64 / 2 - cx), sat(usable.y as i64 + usable.h as i64 / 2 - cy));
    }
}

/// windows that came out of the layout change on top of each other (Umbriel has one place for a
/// window it floats for the first time) are laid in a diagonal, as Umbriel cascades new windows:
/// each fresh window keeps its place unless another is at it, then steps down and right
fn spread(canvas: &mut Canvas, fresh: &[bool], usable: Rect) {
    let mut taken: Vec<(i32, i32)> = canvas.items.iter().zip(fresh).filter(|(_, f)| !**f).map(|(i, _)| canvas.target(i, usable)).collect();
    for k in 0..canvas.items.len() {
        if !fresh[k] { continue; }
        let (w, h) = (canvas.items[k].w, canvas.items[k].h);
        let mut p = canvas.screen(&canvas.items[k]);
        let (mut wraps, mut tries) = (0, 0);
        while taken.iter().any(|t| (t.0 - p.0).abs() <= 4 && (t.1 - p.1).abs() <= 4) && tries < 200 {
            p = (p.0 + STEP, p.1 + STEP);
            // (off the usable area's far side: a new diagonal, farther right each time)
            if p.0 + w > usable.x + usable.w || p.1 + h > usable.y + usable.h {
                wraps += 1;
                p = (usable.x + STEP * wraps, usable.y + STEP);
            }
            tries += 1;
        }
        taken.push(p);
        canvas.items[k].x = sat(p.0 as i64 - canvas.view.0 as i64);
        canvas.items[k].y = sat(p.1 as i64 - canvas.view.1 as i64);
    }
}

// ── the saved file ───────────────────────────────────────────────────────────────────────────

/// one workspace's floating arrangement: what Umbriel's layout was, whether it floats now, the
/// view, and the windows on the canvas (while it floats) or as they were when it stopped
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WsEntry {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub floating: bool,
    #[serde(default)]
    pub prev_layout: String,
    #[serde(default)]
    pub view: [i32; 2],
    #[serde(default)]
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    /// Umbriel's move animation is off for a pan that hasn't ended (or crashed): put back at the next start
    #[serde(default)]
    pub anim_override: bool,
    #[serde(default)]
    pub workspaces: BTreeMap<String, WsEntry>,
}

impl Default for State { fn default() -> Self { State { version: VERSION, anim_override: false, workspaces: BTreeMap::new() } } }

#[derive(Debug, PartialEq)]
pub enum LoadError { Newer(u32) }

/// the saved file: none or one that can't be read is a fresh one (the broken one kept as .bad)
pub fn load(path: &Path) -> Result<State, LoadError> {
    let Ok(text) = std::fs::read_to_string(path) else { return Ok(State::default()) };
    match serde_json::from_str::<State>(&text) {
        Ok(s) if s.version > VERSION => Err(LoadError::Newer(s.version)),
        Ok(s) => Ok(s),
        Err(_) => {
            // (the version alone tells a newer file even if its other parts changed shape)
            if let Some(v) = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["version"].as_u64()).filter(|v| *v > VERSION as u64) { return Err(LoadError::Newer(v as u32)); }
            let _ = std::fs::rename(path, path.with_extension("json.bad"));
            Ok(State::default())
        }
    }
}

pub fn save(path: &Path, st: &State) -> bool {
    serde_json::to_vec_pretty(st).is_ok_and(|b| crate::secure::write_private(path, &b))
}

/// ~/.local/state/parallax/floating.json (under XDG_STATE_HOME when that is set)
pub fn state_path() -> PathBuf { PathBuf::from(crate::makepal::state_dir()).join("floating.json") }

/// the file locked while one command or pan reads, changes and writes it
struct Lock(i32);

impl Lock {
    fn take(path: &Path) -> Option<Lock> {
        use std::os::unix::io::IntoRawFd;
        if let Some(d) = path.parent() { crate::secure::private_dir(d); }
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock")).ok()?;
        let fd = f.into_raw_fd();
        if unsafe { libc::flock(fd, libc::LOCK_EX) } == 0 { Some(Lock(fd)) } else { unsafe { libc::close(fd) }; None }
    }
}

impl Drop for Lock { fn drop(&mut self) { unsafe { libc::flock(self.0, libc::LOCK_UN); libc::close(self.0); } } }

/// workspaces that are gone (and not floating any more) don't keep a place in the file
fn prune(st: &mut State, alive: &[String]) {
    st.workspaces.retain(|k, e| alive.iter().any(|a| a == k) || (e.floating && alive.is_empty()));
}

// ── Umbriel ──────────────────────────────────────────────────────────────────────────────────

/// what is asked of Umbriel: the real one (`Live`), or a pretend one in the tests
pub trait Wm {
    /// a query (`windows`, `workspaces`, `outputs`): its answer
    fn query(&self, cmd: &str) -> Option<Value>;
    /// actions with their fields, all asked together; each one's outcome
    fn actions(&self, reqs: &[(String, Value)]) -> Vec<Result<(), String>>;
    /// `config set` (Some) or `config unset` (None) of one key
    fn config(&self, key: &str, value: Option<&str>) -> bool;
    fn pause(&self, _ms: u64) {}
    fn action(&self, name: &str, fields: Value) -> Result<(), String> {
        self.actions(&[(name.to_string(), fields)]).pop().unwrap_or_else(|| Err("no answer".into()))
    }
}

pub struct Live;

impl Wm for Live {
    fn query(&self, cmd: &str) -> Option<Value> { crate::umbriel::ask(&json!({ "cmd": cmd })) }
    fn actions(&self, reqs: &[(String, Value)]) -> Vec<Result<(), String>> {
        let mut out = Vec::with_capacity(reqs.len());
        // (a few dozen at a time: each one holds a connection open until its answer is read)
        for chunk in reqs.chunks(32) {
            let asks: Vec<Value> = chunk.iter().map(|(a, f)| {
                let mut r = json!({ "cmd": "action", "action": a });
                if let (Some(o), Some(f)) = (r.as_object_mut(), f.as_object()) { for (k, v) in f { o.insert(k.clone(), v.clone()); } }
                r
            }).collect();
            for a in crate::umbriel::ask_many(&asks) {
                out.push(match a {
                    Some(v) => match v["err"].as_str() { Some(e) => Err(e.to_string()), None => Ok(()) },
                    None => Err("Umbriel didn't answer".into()),
                });
            }
        }
        out
    }
    fn config(&self, key: &str, value: Option<&str>) -> bool {
        let req = match value {
            Some(v) => json!({ "cmd": "config-set", "args": [key, v] }),
            None => json!({ "cmd": "config-unset", "args": [key] }),
        };
        crate::umbriel::ask(&req).is_some()
    }
    fn pause(&self, ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }
}

/// which workspace a command is about
pub enum Which<'a> { Focused, Id(&'a str) }

#[derive(Clone, Debug, PartialEq)]
pub struct WsInfo { pub id: String, pub name: String, pub output: String, pub layout: String }

/// a workspace, the room its windows have, and the windows that go on its canvas
#[derive(Clone, Debug)]
pub struct Snap { pub ws: WsInfo, pub usable: Rect, pub wins: Vec<Obs>, pub alive: Vec<String> }

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.as_array().or_else(|| v[key].as_array()).map_or(&[], |a| a.as_slice())
}

fn flag(w: &Value, k: &str) -> bool { w[k].as_bool() == Some(true) }

fn int(v: &Value) -> i32 { v.as_i64().or_else(|| v.as_f64().map(|f| f.round() as i64)).map_or(0, |n| n.clamp(-(FAR as i64), FAR as i64) as i32) }

/// a window that moves with the canvas: on the workspace, shown, not taking the whole screen (a
/// maximised or fullscreen one isn't a place on a canvas), not on every workspace (pinned), not
/// in a scratchpad, and not a child of another window (an attached dialog goes where its parent
/// goes, and asking it to move would move the parent)
fn on_canvas(w: &Value, ws: &str) -> bool {
    w["workspace"].as_str() == Some(ws)
        && w["id"].as_str().is_some_and(|s| !s.is_empty())
        && !flag(w, "minimized") && !flag(w, "pinned") && !flag(w, "fullscreen") && !flag(w, "windowed_fullscreen")
        && !flag(w, "maximized") && !flag(w, "maximized_to_edges")
        && w["scratchpad"].as_str().unwrap_or("").is_empty()
        && w["parent"].as_str().unwrap_or("").is_empty()
}

pub fn parse_snapshot(workspaces: &Value, outputs: &Value, windows: &Value, which: &Which) -> Result<Snap, String> {
    let wl = list(workspaces, "workspaces");
    let w = match which {
        Which::Focused => wl.iter().find(|w| flag(w, "focused")).or_else(|| wl.iter().find(|w| flag(w, "active"))),
        Which::Id(id) => wl.iter().find(|w| w["id"].as_str() == Some(id)),
    }.ok_or("no workspace is focused")?;
    let id = w["id"].as_str().ok_or("a workspace without an id")?.to_string();
    let output = w["output"].as_str().filter(|s| !s.is_empty()).ok_or("that workspace is on no screen")?.to_string();
    let o = list(outputs, "outputs").iter().find(|o| o["name"].as_str() == Some(output.as_str())).ok_or("its screen isn't there")?;
    let u = &o["usable_area"];
    let mut usable = Rect { x: int(&u["x"]), y: int(&u["y"]), w: int(&u["width"]), h: int(&u["height"]) };
    if usable.w <= 0 || usable.h <= 0 {
        usable = Rect { x: int(&o["position"]["x"]), y: int(&o["position"]["y"]), w: int(&o["logical_size"]["width"]), h: int(&o["logical_size"]["height"]) };
    }
    if usable.w <= 0 || usable.h <= 0 { return Err("its screen has no room".into()); }
    let wins = list(windows, "windows").iter().filter(|x| on_canvas(x, &id)).map(|x| Obs {
        id: x["id"].as_str().unwrap_or("").to_string(),
        app_id: x["app_id"].as_str().unwrap_or("").to_string(),
        pid: x["pid"].as_i64().unwrap_or(-1),
        origin: (int(&x["x"]), int(&x["y"])),
        size: (int(&x["w"]).max(1), int(&x["h"]).max(1)),
        title_bar: flag(x, "title_bar"),
        floating: flag(x, "floating"),
    }).collect();
    Ok(Snap {
        ws: WsInfo { id, name: w["name"].as_str().unwrap_or("").to_string(), output, layout: w["layout"].as_str().unwrap_or("").to_string() },
        usable, wins,
        alive: wl.iter().filter_map(|w| w["id"].as_str().map(str::to_string)).collect(),
    })
}

pub fn snapshot(wm: &dyn Wm, which: &Which) -> Result<Snap, String> {
    let (Some(ws), Some(outs), Some(wins)) = (wm.query("workspaces"), wm.query("outputs"), wm.query("windows")) else {
        return Err("Umbriel doesn't answer".into());
    };
    parse_snapshot(&ws, &outs, &wins, which)
}

fn move_request(id: &str, usable: Rect, at: (i32, i32)) -> (String, Value) {
    // (relative to the usable area's top left: that is where Umbriel's `top_left` anchor counts from)
    ("window-move-to".into(), json!({ "anchor": "top_left", "x": at.0 - usable.x, "y": at.1 - usable.y, "window": id }))
}

fn send_moves(wm: &dyn Wm, usable: Rect, moves: &[(String, (i32, i32))]) -> usize {
    let reqs: Vec<(String, Value)> = moves.iter().map(|(id, at)| move_request(id, usable, *at)).collect();
    wm.actions(&reqs).iter().filter(|r| r.is_err()).count()
}

/// windows that took a moment to float: asked again until they all do (or a moment has passed)
fn wait_floating(wm: &dyn Wm, id: &str) -> Result<Snap, String> {
    let mut snap = snapshot(wm, &Which::Id(id))?;
    for _ in 0..20 {
        if snap.ws.layout == "stacking" && snap.wins.iter().all(|w| w.floating) { break; }
        wm.pause(25);
        snap = snapshot(wm, &Which::Id(id))?;
    }
    Ok(snap)
}

// ── toggling ─────────────────────────────────────────────────────────────────────────────────

const TILING: [&str; 3] = ["scrolling", "dwindle", "master"];

/// the focused workspace floats, or tiles again. The text says what happened
pub fn toggle(wm: &dyn Wm, path: &Path) -> Result<String, String> {
    let snap = snapshot(wm, &Which::Focused)?;
    let _lock = Lock::take(path);
    let mut st = load(path).map_err(newer)?;
    let msg = if snap.ws.layout == "stacking" { leave(wm, &mut st, &snap)? } else { enter(wm, &mut st, &snap)? };
    prune(&mut st, &snap.alive);
    if !save(path, &st) { return Err(format!("{} couldn't be written", path.display())); }
    Ok(msg)
}

/// the focused workspace floats (nothing happens when it already does)
pub fn set(wm: &dyn Wm, path: &Path, on: bool) -> Result<String, String> {
    let snap = snapshot(wm, &Which::Focused)?;
    if (snap.ws.layout == "stacking") == on { return Ok(format!("already {}", if on { "floating" } else { "tiled" })); }
    toggle(wm, path)
}

fn newer(e: LoadError) -> String { let LoadError::Newer(v) = e; format!("the saved arrangements are from a newer Parallax (format {v}); not touched") }

fn entry<'a>(st: &'a mut State, snap: &Snap) -> &'a mut WsEntry {
    let e = st.workspaces.entry(snap.ws.id.clone()).or_default();
    e.name = snap.ws.name.clone();
    e.output = snap.ws.output.clone();
    e
}

fn enter(wm: &dyn Wm, st: &mut State, snap0: &Snap) -> Result<String, String> {
    let id = snap0.ws.id.clone();
    let e = entry(st, snap0);
    e.prev_layout = snap0.ws.layout.clone();
    wm.action("workspace-set-layout", json!({ "layout": "stacking" }))?;
    let snap = wait_floating(wm, &id)?;
    let usable = snap.usable;
    let mut canvas = Canvas { view: (e.view[0], e.view[1]), items: Vec::new() };
    let mut fresh = Vec::new();
    for o in &snap.wins {
        match e.items.iter().find(|s| s.same_window(o)) {
            // (a window as it was left: its place on the canvas back, the size the window has now)
            Some(s) => { canvas.items.push(Item { w: o.size.0, h: o.size.1, title_bar: o.title_bar, placed: Some([o.origin.0, o.origin.1]), ..s.clone() }); fresh.push(false); }
            None => { canvas.items.push(Item::from_obs(o, canvas.view)); fresh.push(true); }
        }
    }
    spread(&mut canvas, &fresh, usable);
    // (left far away: not a window in sight. Back to where they are)
    let restored = fresh.iter().filter(|f| !**f).count();
    if restored > 0 && canvas.visible(usable) == 0 { canvas.home(usable); }
    let mut sent = HashMap::new();
    let errs = send_moves(wm, usable, &canvas.moves(&mut sent, usable));
    if let Ok(after) = snapshot(wm, &Which::Id(&id)) { canvas.settle(&after.wins); }
    let n = canvas.items.len();
    let e = entry(st, snap0);
    e.floating = true;
    e.view = [canvas.view.0, canvas.view.1];
    e.items = canvas.items;
    Ok(format!("floating: {n} window{}{}{}", if n == 1 { "" } else { "s" }, if restored > 0 { format!(", {restored} put back" ) } else { String::new() },
               if errs > 0 { format!(" ({errs} couldn't be moved)") } else { String::new() }))
}

fn leave(wm: &dyn Wm, st: &mut State, snap: &Snap) -> Result<String, String> {
    // (a pan going on isn't left running over a workspace that tiles)
    stop_pan();
    let e = entry(st, snap);
    let mut canvas = Canvas { view: if e.floating { (e.view[0], e.view[1]) } else { (0, 0) }, items: if e.floating { std::mem::take(&mut e.items) } else { Vec::new() } };
    canvas.reconcile(&snap.wins, snap.usable);
    let back = if TILING.contains(&e.prev_layout.as_str()) { e.prev_layout.clone() } else { "scrolling".to_string() };
    e.floating = false;
    e.view = [canvas.view.0, canvas.view.1];
    let n = canvas.items.len();
    e.items = canvas.items;
    wm.action("workspace-set-layout", json!({ "layout": back }))?;
    Ok(format!("tiled ({back}): {n} window place{} kept", if n == 1 { "" } else { "s" }))
}

/// the focused floating workspace's windows brought back in view: their middle in the middle of the screen
pub fn home(wm: &dyn Wm, path: &Path) -> Result<String, String> {
    stop_pan();
    let snap = snapshot(wm, &Which::Focused)?;
    if snap.ws.layout != "stacking" { return Err("this workspace isn't floating (Super+B)".into()); }
    let _lock = Lock::take(path);
    let mut st = load(path).map_err(newer)?;
    let e = entry(&mut st, &snap);
    let mut canvas = Canvas { view: (e.view[0], e.view[1]), items: std::mem::take(&mut e.items) };
    canvas.reconcile(&snap.wins, snap.usable);
    canvas.home(snap.usable);
    let mut sent = HashMap::new();
    let moves = canvas.moves(&mut sent, snap.usable);
    send_moves(wm, snap.usable, &moves);
    if let Ok(after) = snapshot(wm, &Which::Id(&snap.ws.id)) { canvas.settle(&after.wins); }
    let e = entry(&mut st, &snap);
    e.floating = true;
    e.view = [canvas.view.0, canvas.view.1];
    e.items = canvas.items;
    if !save(path, &st) { return Err(format!("{} couldn't be written", path.display())); }
    Ok("windows brought back in view".into())
}

/// the focused workspace's state, as JSON
pub fn status(wm: &dyn Wm, path: &Path) -> Result<Value, String> {
    let snap = snapshot(wm, &Which::Focused)?;
    let st = load(path).map_err(newer)?;
    let e = st.workspaces.get(&snap.ws.id).cloned().unwrap_or_default();
    let floating = snap.ws.layout == "stacking";
    let canvas = Canvas { view: (e.view[0], e.view[1]), items: e.items.clone() };
    Ok(json!({ "workspace": snap.ws.id, "name": snap.ws.name, "output": snap.ws.output, "layout": snap.ws.layout, "floating": floating,
               "windows": snap.wins.len(), "saved": e.items.len(), "view": e.view, "previous_layout": e.prev_layout,
               "parked": if floating { canvas.items.iter().filter(|i| canvas.parked(i, snap.usable)).count() } else { 0 } }))
}

// ── panning ──────────────────────────────────────────────────────────────────────────────────

/// one pan: the canvas of the workspace panned, and what has been asked of Umbriel for it
pub struct Session { pub ws_id: String, pub usable: Rect, pub canvas: Canvas, sent: HashMap<String, (i32, i32)>, sub: Subpixel, speed: f64, anim: bool }

impl Session {
    /// a pan of the focused workspace, which has to be floating. `instant`: Umbriel's move
    /// animation off until it ends (a window sliding after a held mouse trails it)
    pub fn start(wm: &dyn Wm, path: &Path, speed: f64, instant: bool) -> Result<Session, String> {
        let snap = snapshot(wm, &Which::Focused)?;
        if snap.ws.layout != "stacking" { return Err("this workspace isn't floating".into()); }
        let _lock = Lock::take(path);
        let mut st = load(path).map_err(newer)?;
        let e = entry(&mut st, &snap);
        if !e.floating {
            // (stacking from Umbriel's own config: the canvas starts now, from the windows as they are)
            e.floating = true;
            e.view = [0, 0];
            e.items.clear();
        }
        let mut canvas = Canvas { view: (e.view[0], e.view[1]), items: std::mem::take(&mut e.items) };
        canvas.reconcile(&snap.wins, snap.usable);
        e.items = canvas.items.clone();
        let anim = instant && wm.config(ANIM_KEY, Some("false"));
        st.anim_override = anim || st.anim_override;
        save(path, &st);
        Ok(Session { ws_id: snap.ws.id, usable: snap.usable, canvas, sent: HashMap::new(), sub: Subpixel::default(),
                     speed: if speed.is_finite() { speed.clamp(0.1, 10.0) } else { 1.0 }, anim })
    }

    /// the pointer moved: the view goes with it, and the windows that need to go to it. How many
    /// moves Umbriel refused
    pub fn motion(&mut self, wm: &dyn Wm, dx: f64, dy: f64) -> usize {
        let (ix, iy) = self.sub.add(dx, dy, self.speed);
        if ix == 0 && iy == 0 { return 0; }
        self.canvas.pan(ix, iy);
        let moves = self.canvas.moves(&mut self.sent, self.usable);
        send_moves(wm, self.usable, &moves)
    }

    /// whether the pan still has its workspace: the same one in front, still floating
    pub fn still_here(&self, wm: &dyn Wm) -> bool {
        snapshot(wm, &Which::Focused).is_ok_and(|s| s.ws.id == self.ws_id && s.ws.layout == "stacking")
    }

    /// the end: where the windows really are is read back, and the view and the canvas kept
    pub fn finish(mut self, wm: &dyn Wm, path: &Path) {
        if let Ok(after) = snapshot(wm, &Which::Id(&self.ws_id)) {
            if after.ws.layout == "stacking" { self.canvas.settle(&after.wins); }
        }
        if let Some(_lock) = Lock::take(path) {
            if let Ok(mut st) = load(path) {
                if let Some(e) = st.workspaces.get_mut(&self.ws_id) {
                    if e.floating {
                        e.view = [self.canvas.view.0, self.canvas.view.1];
                        e.items = self.canvas.items;
                    }
                }
                if self.anim { st.anim_override = false; }
                save(path, &st);
            }
        }
        if self.anim { wm.config(ANIM_KEY, None); }
    }
}

/// a pan that crashed left Umbriel's move animation off: put back
pub fn cleanup(wm: &dyn Wm, path: &Path) {
    let Some(_lock) = Lock::take(path) else { return };
    let Ok(mut st) = load(path) else { return };
    if st.anim_override {
        wm.config(ANIM_KEY, None);
        st.anim_override = false;
        save(path, &st);
    }
}

enum Msg { Delta(f64, f64), Stop }

struct Handle { tx: mpsc::Sender<Msg>, ended: Arc<AtomicBool> }

static PAN: Mutex<Option<Handle>> = Mutex::new(None);
/// a pan is saving what it did: the next waits for it
static SAVING: AtomicBool = AtomicBool::new(false);

fn worker(mut s: Session, rx: mpsc::Receiver<Msg>, ended: Arc<AtomicBool>) {
    let wm = Live;
    let mut idle = Instant::now();
    'run: loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(Msg::Delta(mut dx, mut dy)) => {
                // (everything that came meanwhile in one move: the windows are asked once, not once for each)
                let mut stop = false;
                while let Ok(m) = rx.try_recv() {
                    match m { Msg::Delta(a, b) => { dx += a; dy += b; } Msg::Stop => { stop = true; break; } }
                }
                s.motion(&wm, dx, dy);
                idle = Instant::now();
                if stop { break 'run; }
            }
            Ok(Msg::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break 'run,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // (the workspace changed under it: over. A pan nobody moves is left to the shell's own timer)
                if idle.elapsed() > Duration::from_millis(400) && !s.still_here(&wm) { break 'run; }
            }
        }
    }
    SAVING.store(true, Ordering::SeqCst);
    // (said ended before the saving: the shell's overlay goes at once, not after the last reads)
    ended.store(true, Ordering::SeqCst);
    s.finish(&wm, &state_path());
    SAVING.store(false, Ordering::SeqCst);
}

/// Super+Alt held: a pan begins. False when there is nothing to pan (the workspace isn't floating,
/// Umbriel doesn't answer): then no overlay is needed
pub fn pan_begin() -> bool {
    let mut g = PAN.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_some_and(|h| !h.ended.load(Ordering::SeqCst)) { return true; }
    // (the last pan still writing its file: a moment)
    for _ in 0..50 {
        if !SAVING.load(Ordering::SeqCst) { break; }
        std::thread::sleep(Duration::from_millis(10));
    }
    let speed = crate::settings::get("floating.panSpeed").as_f64().unwrap_or(1.0);
    let instant = crate::settings::get("floating.panInstant").as_bool().unwrap_or(true);
    let s = match Session::start(&Live, &state_path(), speed, instant) {
        Ok(s) => s,
        Err(e) => { if std::env::var_os("PARALLAX_BAR_DEBUG").is_some() { eprintln!("floating: no pan: {e}"); } return false; }
    };
    let (tx, rx) = mpsc::channel();
    let ended = Arc::new(AtomicBool::new(false));
    let e2 = ended.clone();
    std::thread::spawn(move || worker(s, rx, e2));
    *g = Some(Handle { tx, ended });
    true
}

/// the pointer's own movement, as the compositor tells it (pixels)
pub fn pan_motion(dx: f64, dy: f64) {
    if let Some(h) = PAN.lock().unwrap_or_else(|e| e.into_inner()).as_ref() { let _ = h.tx.send(Msg::Delta(dx, dy)); }
}

/// the pan ends (Super or Alt let go); the windows' places are read back and kept
pub fn pan_end() {
    if let Some(h) = PAN.lock().unwrap_or_else(|e| e.into_inner()).take() { let _ = h.tx.send(Msg::Stop); }
}

/// a pan is going on
pub fn pan_active() -> bool {
    PAN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|h| !h.ended.load(Ordering::SeqCst))
}

/// the command line's way of ending a pan that the shell runs (`parallax floating off` while panning)
#[cfg(test)]
fn stop_pan() {}

#[cfg(not(test))]
fn stop_pan() {
    if let Ok(mut s) = std::os::unix::net::UnixStream::connect(crate::socket_path()) {
        use std::io::Write;
        let _ = s.write_all(b"pan stop");
    }
}

// ── the command line ─────────────────────────────────────────────────────────────────────────

/// `parallax-bar floating toggle | on | off | home | status`
pub fn cli(args: &[String]) -> i32 {
    if !crate::umbriel::here() {
        eprintln!("A floating workspace is Umbriel's: this isn't an Umbriel session");
        return 1;
    }
    let path = state_path();
    let r = match args.first().map(String::as_str) {
        Some("toggle") | None => toggle(&Live, &path),
        Some("on") => set(&Live, &path, true),
        Some("off") => set(&Live, &path, false),
        Some("home") => home(&Live, &path),
        Some("status") => status(&Live, &path).map(|v| serde_json::to_string_pretty(&v).unwrap_or_default()),
        Some(o) => { eprintln!("parallax floating toggle | on | off | home | status (not \"{o}\")"); return 2; }
    };
    match r {
        Ok(m) => { println!("{m}"); 0 }
        Err(e) => { eprintln!("{e}"); 1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const USABLE: Rect = Rect { x: 0, y: 32, w: 1920, h: 1048 };

    fn obs(id: &str, x: i32, y: i32, w: i32, h: i32) -> Obs {
        Obs { id: id.into(), app_id: format!("app-{id}"), pid: 100, origin: (x, y), size: (w, h), title_bar: false, floating: true }
    }

    fn canvas_of(list: &[Obs]) -> Canvas {
        let mut c = Canvas::default();
        c.reconcile(list, USABLE);
        c
    }

    // ── the rule Umbriel holds windows to ──

    #[test]
    fn umbriel_keeps_a_quarter_of_a_window_in_view_between_10_and_75() {
        assert_eq!(keep_visible(20), 10);
        assert_eq!(keep_visible(200), 50);
        assert_eq!(keep_visible(2000), 75);
        // far to the left: 50 of 200 left inside; far to the right: its left edge 50 from the right side
        assert_eq!(clamp_origin((-5000, 100), (200, 200), USABLE, 0), (-150, 100));
        assert_eq!(clamp_origin((9000, 100), (200, 200), USABLE, 0), (1870, 100));
        // above: 50 left inside; below the usable area's bottom edge
        assert_eq!(clamp_origin((100, -5000), (200, 200), USABLE, 0), (100, 32 - 150));
        assert_eq!(clamp_origin((100, 9000), (200, 200), USABLE, 0), (100, 32 + 1048 - 50));
        // inside: untouched
        assert_eq!(clamp_origin((300, 400), (200, 200), USABLE, 0), (300, 400));
    }

    #[test]
    fn a_title_bar_keeps_the_window_below_the_top() {
        assert_eq!(clamp_origin((100, -5000), (200, 200), USABLE, 28), (100, 32 + 28));
    }

    #[test]
    fn a_window_wider_than_the_screen_can_hang_off_it_by_all_but_75() {
        assert_eq!(clamp_origin((500, 0), (4000, 100), USABLE, 0).0, 500);
        assert_eq!(clamp_origin((-9999, 0), (4000, 100), USABLE, 0).0, 75 - 4000);
    }

    // ── the pan's arithmetic ──

    #[test]
    fn a_slow_mouse_adds_up_to_whole_pixels() {
        let mut s = Subpixel::default();
        let mut sum = (0, 0);
        for _ in 0..10 { let d = s.add(0.3, -0.3, 1.0); sum = (sum.0 + d.0, sum.1 + d.1); }
        assert_eq!(sum, (3, -3));
        // nothing is lost to rounding over many steps
        let mut s = Subpixel::default();
        let total: i32 = (0..1000).map(|_| s.add(0.37, 0.0, 1.0).0).sum();
        assert_eq!(total, 370);
    }

    #[test]
    fn a_broken_number_from_the_pointer_is_not_kept() {
        let mut s = Subpixel::default();
        assert_eq!(s.add(f64::NAN, f64::INFINITY, 1.0), (0, 0));
        assert_eq!(s.add(2.0, 1.0, 1.0), (2, 1));
        // a huge one is cut
        assert_eq!(s.add(1e12, 0.0, 1.0).0, 100_000);
    }

    #[test]
    fn panning_keeps_the_windows_relative_places() {
        let mut c = canvas_of(&[obs("a", 100, 100, 400, 300), obs("b", 700, 250, 400, 300)]);
        let before = (c.items[1].x - c.items[0].x, c.items[1].y - c.items[0].y);
        c.pan(-130, 45);
        c.pan(10, -5);
        assert_eq!(c.view, (-120, 40));
        assert_eq!(c.screen(&c.items[0]), (-20, 140));
        assert_eq!((c.items[1].x - c.items[0].x, c.items[1].y - c.items[0].y), before);
        assert_eq!(c.target(&c.items[1], USABLE), (580, 290));
    }

    #[test]
    fn a_window_panned_far_away_comes_back_to_its_true_place() {
        let mut c = canvas_of(&[obs("a", 100, 100, 400, 300), obs("b", 700, 250, 400, 300)]);
        c.pan(-5000, 0);
        // wholly off the screen: it waits at the left edge by what the rule leaves (75 of 400)
        assert!(c.parked(&c.items[0], USABLE));
        assert_eq!(c.target(&c.items[0], USABLE), (-325, 100));
        // and both wait at the same edge, with their true places still different
        assert!(c.items[1].x != c.items[0].x);
        c.pan(5000, 0);
        assert_eq!(c.target(&c.items[0], USABLE), (100, 100));
        assert_eq!(c.target(&c.items[1], USABLE), (700, 250));
        assert!(!c.parked(&c.items[0], USABLE));
    }

    #[test]
    fn a_pan_moves_only_the_windows_whose_place_changes() {
        let mut c = canvas_of(&[obs("a", 100, 100, 400, 300), obs("b", 700, 250, 400, 300)]);
        let mut sent = HashMap::new();
        c.pan(-5000, 0);
        let first = c.moves(&mut sent, USABLE);
        assert_eq!(first.len(), 2);
        // (both parked at the left edge: panning on the same way changes nothing on the screen)
        c.pan(-100, 0);
        assert!(c.moves(&mut sent, USABLE).is_empty());
        c.pan(5200, 0);
        assert_eq!(c.moves(&mut sent, USABLE).len(), 2);
    }

    #[test]
    fn home_puts_the_middle_of_the_windows_in_the_middle_of_the_screen() {
        let mut c = canvas_of(&[obs("a", 0, 0, 400, 300), obs("b", 1000, 500, 400, 300)]);
        c.pan(-40000, 7000);
        assert_eq!(c.visible(USABLE), 0);
        c.home(USABLE);
        // the boxes' middle: (700, 400) on the canvas, (960, 556) on the screen
        assert_eq!(c.screen(&Item { id: "x".into(), app_id: String::new(), pid: -1, x: 700, y: 400, w: 0, h: 0, title_bar: false, placed: None }), (960, 556));
        assert_eq!(c.visible(USABLE), 2);
    }

    // ── what the screen says against the canvas ──

    #[test]
    fn a_window_opened_while_panned_is_put_on_the_canvas_where_it_opened() {
        let mut c = canvas_of(&[obs("a", 100, 100, 400, 300)]);
        c.pan(-300, -100);
        // (the compositor puts a new window in the middle of the screen, in screen places)
        let ch = c.reconcile(&[obs("a", -200, 0, 400, 300), obs("n", 760, 400, 400, 300)], USABLE);
        assert_eq!(ch, Changes { added: 1, dropped: 0, moved: 0 });
        let n = &c.items[1];
        assert_eq!((n.x, n.y), (760 + 300, 400 + 100));
        // and panning back, it stays the same distance from the old one as it was when it opened
        c.pan(300, 100);
        assert_eq!(c.screen(&c.items[0]), (100, 100));
        assert_eq!(c.screen(&c.items[1]), (1060, 500));
    }

    #[test]
    fn a_window_dragged_by_hand_keeps_its_new_place() {
        let mut c = canvas_of(&[obs("a", 100, 100, 400, 300)]);
        c.pan(30, 30);
        c.items[0].placed = Some([130, 130]);
        let ch = c.reconcile(&[obs("a", 600, 500, 400, 300)], USABLE);
        assert_eq!(ch.moved, 1);
        assert_eq!(c.screen(&c.items[0]), (600, 500));
        assert_eq!((c.items[0].x, c.items[0].y), (570, 470));
    }

    #[test]
    fn a_parked_window_is_not_mistaken_for_one_moved_by_hand() {
        let mut c = canvas_of(&[obs("a", 100, 100, 400, 300)]);
        c.pan(-5000, 0);
        let parked = c.target(&c.items[0], USABLE);
        assert_eq!(parked, (-325, 100));
        // (what Umbriel reads back is where the rule left it, not the canvas place)
        let ch = c.reconcile(&[obs("a", parked.0, parked.1, 400, 300)], USABLE);
        assert_eq!(ch, Changes::default());
        assert_eq!((c.items[0].x, c.items[0].y), (100, 100));
    }

    #[test]
    fn a_window_that_closed_leaves_the_canvas() {
        let mut c = canvas_of(&[obs("a", 100, 100, 400, 300), obs("b", 700, 250, 400, 300)]);
        let ch = c.reconcile(&[obs("b", 700, 250, 400, 300)], USABLE);
        assert_eq!(ch.dropped, 1);
        assert_eq!(c.items.len(), 1);
        assert_eq!(c.items[0].id, "b");
    }

    #[test]
    fn another_program_under_a_reused_name_is_a_new_window() {
        let mut c = canvas_of(&[obs("a", 100, 100, 400, 300)]);
        let mut other = obs("a", 900, 900, 400, 300);
        other.app_id = "something-else".into();
        let ch = c.reconcile(&[other], USABLE);
        assert_eq!((ch.added, ch.dropped), (1, 1));
        assert_eq!((c.items[0].x, c.items[0].y), (900, 900));
    }

    #[test]
    fn windows_that_opened_on_top_of_each_other_are_laid_out() {
        let mut c = Canvas::default();
        let same = |id: &str| obs(id, 600, 300, 400, 300);
        c.reconcile(&[same("a"), same("b"), same("c")], USABLE);
        spread(&mut c, &[true, true, true], USABLE);
        let at: Vec<_> = c.items.iter().map(|i| (i.x, i.y)).collect();
        assert_eq!(at, vec![(600, 300), (632, 332), (664, 364)]);
    }

    #[test]
    fn a_window_that_is_somewhere_else_stays_there_when_the_others_are_spread() {
        let mut c = Canvas::default();
        c.reconcile(&[obs("a", 600, 300, 400, 300), obs("b", 100, 100, 400, 300), obs("c", 600, 300, 400, 300)], USABLE);
        spread(&mut c, &[false, true, true], USABLE);
        assert_eq!((c.items[1].x, c.items[1].y), (100, 100));
        assert_eq!((c.items[2].x, c.items[2].y), (632, 332));
    }

    // ── the file ──

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("parallax-floating-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("floating.json")
    }

    #[test]
    fn the_file_is_versioned_and_comes_back_as_it_was() {
        let path = temp("roundtrip");
        let mut st = State::default();
        let c = canvas_of(&[obs("a", 100, 100, 400, 300)]);
        st.workspaces.insert("ws-1".into(), WsEntry { name: "1".into(), output: "DP-1".into(), floating: true, prev_layout: "dwindle".into(), view: [-12, 34], items: c.items });
        assert!(save(&path, &st));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\": 1"), "{text}");
        assert_eq!(load(&path).unwrap(), st);
    }

    #[test]
    fn no_file_is_a_fresh_one_and_a_broken_one_is_set_aside() {
        let path = temp("broken");
        assert_eq!(load(&path).unwrap(), State::default());
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load(&path).unwrap(), State::default());
        assert!(path.with_extension("json.bad").exists());
    }

    #[test]
    fn a_newer_format_is_never_overwritten() {
        let path = temp("newer");
        std::fs::write(&path, r#"{"version": 9, "workspaces": {"x": {"shape": "new"}}}"#).unwrap();
        assert_eq!(load(&path), Err(LoadError::Newer(9)));
        let fake = Fake::new(&[("w1", 100, 100, 400, 300)]);
        let r = toggle(&fake, &path);
        assert!(r.unwrap_err().contains("newer Parallax"));
        assert!(std::fs::read_to_string(&path).unwrap().contains("\"shape\""));
        // and nothing was changed in Umbriel either
        assert_eq!(fake.layout(), "scrolling");
    }

    #[test]
    fn a_file_missing_fields_still_loads() {
        let path = temp("sparse");
        std::fs::write(&path, r#"{"version": 1, "workspaces": {"ws-1": {"items": [{"id": "w", "x": 1, "y": 2, "w": 3, "h": 4}]}}}"#).unwrap();
        let st = load(&path).unwrap();
        let it = &st.workspaces["ws-1"].items[0];
        assert_eq!((it.pid, it.app_id.as_str(), it.placed), (-1, "", None));
    }

    #[test]
    fn workspaces_that_are_gone_are_forgotten() {
        let mut st = State::default();
        st.workspaces.insert("ws-1".into(), WsEntry::default());
        st.workspaces.insert("ws-9".into(), WsEntry::default());
        prune(&mut st, &["ws-1".to_string(), "ws-2".to_string()]);
        assert_eq!(st.workspaces.keys().collect::<Vec<_>>(), vec!["ws-1"]);
    }

    // ── a pretend Umbriel ──

    #[derive(Clone)]
    struct FWin { id: String, ws: String, x: i32, y: i32, w: i32, h: i32, floating: bool, pid: i64, extra: Vec<(&'static str, Value)> }

    struct Fake {
        wins: RefCell<Vec<FWin>>,
        layouts: RefCell<HashMap<String, String>>,
        focused: RefCell<String>,
        usable: RefCell<HashMap<String, Rect>>,
        wsout: HashMap<String, String>,
        log: RefCell<Vec<String>>,
        config: RefCell<HashMap<String, String>>,
        moves: RefCell<usize>,
    }

    impl Fake {
        fn new(list: &[(&str, i32, i32, i32, i32)]) -> Fake {
            let f = Fake { wins: RefCell::new(vec![]), layouts: RefCell::new(HashMap::new()), focused: RefCell::new("ws-1".into()), usable: RefCell::new(HashMap::new()),
                           wsout: [("ws-1", "DP-1"), ("ws-2", "DP-1"), ("ws-3", "DP-2")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
                           log: RefCell::new(vec![]), config: RefCell::new(HashMap::new()), moves: RefCell::new(0) };
            for w in ["ws-1", "ws-2", "ws-3"] { f.layouts.borrow_mut().insert(w.into(), "scrolling".into()); }
            f.usable.borrow_mut().insert("DP-1".into(), USABLE);
            f.usable.borrow_mut().insert("DP-2".into(), Rect { x: 1920, y: 0, w: 1280, h: 1024 });
            for (id, x, y, w, h) in list { f.add("ws-1", id, *x, *y, *w, *h); }
            f
        }
        fn add(&self, ws: &str, id: &str, x: i32, y: i32, w: i32, h: i32) {
            self.wins.borrow_mut().push(FWin { id: id.into(), ws: ws.into(), x, y, w, h, floating: self.layouts.borrow()[ws] == "stacking", pid: 100, extra: vec![] });
        }
        fn layout(&self) -> String { self.layouts.borrow()["ws-1"].clone() }
        fn at(&self, id: &str) -> (i32, i32) { let w = self.wins.borrow().iter().find(|w| w.id == id).cloned().unwrap(); (w.x, w.y) }
        fn flag(&self, id: &str, k: &'static str) { self.wins.borrow_mut().iter_mut().find(|w| w.id == id).unwrap().extra.push((k, json!(true))); }
        fn ws_of(&self, id: &str) -> String { self.wins.borrow().iter().find(|w| w.id == id).unwrap().ws.clone() }
        /// a window dragged by hand
        fn drag(&self, id: &str, x: i32, y: i32) { let mut w = self.wins.borrow_mut(); let w = w.iter_mut().find(|w| w.id == id).unwrap(); w.x = x; w.y = y; }
    }

    impl Wm for Fake {
        fn query(&self, cmd: &str) -> Option<Value> {
            match cmd {
                "workspaces" => Some(Value::Array(["ws-1", "ws-2", "ws-3"].iter().map(|id| {
                    let out = &self.wsout[*id];
                    // (ws-1 and ws-3 are the ones in front on their screens)
                    json!({ "id": id, "name": id.trim_start_matches("ws-"), "output": out, "layout": self.layouts.borrow()[*id], "focused": *self.focused.borrow() == *id,
                            "active": *id != "ws-2" })
                }).collect())),
                "outputs" => Some(Value::Array(self.usable.borrow().iter().map(|(n, u)| json!({ "name": n, "enabled": true, "usable_area": { "x": u.x, "y": u.y, "width": u.w, "height": u.h } })).collect())),
                "windows" => Some(Value::Array(self.wins.borrow().iter().map(|w| {
                    let mut v = json!({ "id": w.id, "app_id": format!("app-{}", w.id), "workspace": w.ws, "floating": w.floating, "x": w.x, "y": w.y, "w": w.w, "h": w.h,
                                        "pid": w.pid, "scratchpad": "", "parent": "", "minimized": false, "pinned": false, "fullscreen": false, "maximized": false, "title_bar": false });
                    for (k, val) in &w.extra { v[*k] = val.clone(); }
                    v
                }).collect())),
                _ => None,
            }
        }
        fn actions(&self, reqs: &[(String, Value)]) -> Vec<Result<(), String>> {
            reqs.iter().map(|(a, f)| {
                self.log.borrow_mut().push(format!("{a} {f}"));
                match a.as_str() {
                    "workspace-set-layout" => {
                        let l = f["layout"].as_str().unwrap().to_string();
                        let ws = self.focused.borrow().clone();
                        // (Umbriel floats the windows it takes into stacking, all at the same place, and tiles them back)
                        for w in self.wins.borrow_mut().iter_mut().filter(|w| w.ws == ws) {
                            if l == "stacking" { w.floating = true; w.x = 700; w.y = 300; } else { w.floating = false; w.x = 40; w.y = 40; }
                        }
                        self.layouts.borrow_mut().insert(ws, l);
                        Ok(())
                    }
                    "window-move-to" => {
                        let id = f["window"].as_str().unwrap();
                        let mut wins = self.wins.borrow_mut();
                        let Some(w) = wins.iter_mut().find(|w| w.id == id) else { return Err(format!("no window {id}")) };
                        if !w.floating { return Err("not floating".into()); }
                        assert_eq!(f["anchor"], "top_left");
                        let u = self.usable.borrow()[&self.wsout[&w.ws]];
                        let want = (u.x + f["x"].as_i64().unwrap() as i32, u.y + f["y"].as_i64().unwrap() as i32);
                        let (x, y) = clamp_origin(want, (w.w, w.h), u, 0);
                        w.x = x; w.y = y;
                        *self.moves.borrow_mut() += 1;
                        Ok(())
                    }
                    _ => Err(format!("unknown action {a}")),
                }
            }).collect()
        }
        fn config(&self, key: &str, value: Option<&str>) -> bool {
            match value { Some(v) => { self.config.borrow_mut().insert(key.into(), v.into()); } None => { self.config.borrow_mut().remove(key); } }
            true
        }
    }

    fn two() -> Fake { Fake::new(&[("w1", 100, 100, 400, 300), ("w2", 700, 250, 400, 300)]) }

    // ── toggling ──

    #[test]
    fn super_b_floats_the_workspace_and_again_tiles_it() {
        let path = temp("toggle");
        let f = two();
        let said = toggle(&f, &path).unwrap();
        assert!(said.starts_with("floating: 2 windows"), "{said}");
        assert_eq!(f.layout(), "stacking");
        // (the two that came out on top of each other are spread)
        assert_ne!(f.at("w1"), f.at("w2"));
        let st = load(&path).unwrap();
        let e = &st.workspaces["ws-1"];
        assert!(e.floating);
        assert_eq!(e.prev_layout, "scrolling");
        assert_eq!(e.items.len(), 2);
        let said = toggle(&f, &path).unwrap();
        assert!(said.starts_with("tiled (scrolling)"), "{said}");
        assert_eq!(f.layout(), "scrolling");
        assert!(!load(&path).unwrap().workspaces["ws-1"].floating);
    }

    #[test]
    fn the_layout_it_came_from_is_the_one_it_goes_back_to() {
        let path = temp("prev");
        let f = two();
        f.layouts.borrow_mut().insert("ws-1".into(), "dwindle".into());
        toggle(&f, &path).unwrap();
        assert_eq!(f.layout(), "stacking");
        toggle(&f, &path).unwrap();
        assert_eq!(f.layout(), "dwindle");
    }

    #[test]
    fn a_workspace_that_was_stacking_from_the_start_tiles_to_scrolling() {
        let path = temp("stackstart");
        let f = two();
        f.layouts.borrow_mut().insert("ws-1".into(), "stacking".into());
        f.wins.borrow_mut().iter_mut().for_each(|w| w.floating = true);
        toggle(&f, &path).unwrap();
        assert_eq!(f.layout(), "scrolling");
    }

    #[test]
    fn the_arrangement_is_remembered_and_comes_back() {
        let path = temp("remember");
        let f = two();
        toggle(&f, &path).unwrap();
        // the user arranges them by hand
        f.drag("w1", 50, 60);
        f.drag("w2", 1200, 500);
        toggle(&f, &path).unwrap();
        assert_eq!(f.layout(), "scrolling");
        // (the tiled layout moved them; floating again, Umbriel puts them all in one place)
        toggle(&f, &path).unwrap();
        assert_eq!(f.at("w1"), (50, 60));
        assert_eq!(f.at("w2"), (1200, 500));
    }

    #[test]
    fn a_window_closed_while_the_arrangement_was_saved_is_forgotten() {
        let path = temp("closed");
        let f = Fake::new(&[("w1", 100, 100, 400, 300), ("w2", 700, 250, 400, 300), ("w3", 300, 600, 400, 300)]);
        toggle(&f, &path).unwrap();
        f.drag("w1", 50, 60);
        f.drag("w2", 1200, 500);
        f.drag("w3", 800, 700);
        toggle(&f, &path).unwrap();
        assert_eq!(load(&path).unwrap().workspaces["ws-1"].items.len(), 3);
        f.wins.borrow_mut().retain(|w| w.id != "w2");
        // a window that opened while it was tiled
        f.add("ws-1", "w4", 40, 40, 400, 300);
        let said = toggle(&f, &path).unwrap();
        assert!(said.contains("3 windows") && said.contains("2 put back"), "{said}");
        assert_eq!(f.at("w1"), (50, 60));
        assert_eq!(f.at("w3"), (800, 700));
        let st = load(&path).unwrap();
        assert!(st.workspaces["ws-1"].items.iter().all(|i| i.id != "w2"));
        assert!(st.workspaces["ws-1"].items.iter().any(|i| i.id == "w4"));
    }

    #[test]
    fn a_saved_place_is_not_given_to_another_program_with_the_same_name() {
        let path = temp("reused");
        let f = two();
        toggle(&f, &path).unwrap();
        f.drag("w1", 50, 60);
        toggle(&f, &path).unwrap();
        // (Umbriel started again: "w1" is another program now)
        // (the pretend Umbriel names a window's program after its id: the process says it is another)
        f.wins.borrow_mut().iter_mut().find(|w| w.id == "w1").unwrap().pid = 555;
        toggle(&f, &path).unwrap();
        assert_ne!(f.at("w1"), (50, 60));
    }

    #[test]
    fn what_stays_off_the_canvas_is_left_alone() {
        let path = temp("skip");
        let f = Fake::new(&[("w1", 100, 100, 400, 300), ("full", 0, 0, 1920, 1080), ("pin", 10, 10, 300, 200), ("gone", 5, 5, 100, 100)]);
        f.flag("full", "fullscreen");
        f.flag("pin", "pinned");
        f.flag("gone", "minimized");
        toggle(&f, &path).unwrap();
        let st = load(&path).unwrap();
        let ids: Vec<_> = st.workspaces["ws-1"].items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["w1"]);
        // and no move was asked for them
        assert!(f.log.borrow().iter().all(|l| !l.contains("\"full\"") && !l.contains("\"pin\"") && !l.contains("\"gone\"")));
    }

    #[test]
    fn a_dialog_with_a_parent_is_not_moved_on_its_own() {
        let path = temp("child");
        let f = two();
        f.wins.borrow_mut().iter_mut().find(|w| w.id == "w2").unwrap().extra.push(("parent", json!("w1")));
        toggle(&f, &path).unwrap();
        let st = load(&path).unwrap();
        assert_eq!(st.workspaces["ws-1"].items.len(), 1);
    }

    #[test]
    fn restoring_to_a_view_where_nothing_shows_brings_the_windows_home() {
        let path = temp("home");
        let f = two();
        toggle(&f, &path).unwrap();
        // the saved view is far off
        let mut st = load(&path).unwrap();
        st.workspaces.get_mut("ws-1").unwrap().view = [-90000, 0];
        st.workspaces.get_mut("ws-1").unwrap().floating = false;
        save(&path, &st);
        f.layouts.borrow_mut().insert("ws-1".into(), "scrolling".into());
        toggle(&f, &path).unwrap();
        for id in ["w1", "w2"] {
            let (x, y) = f.at(id);
            assert!(Rect { x, y, w: 400, h: 300 }.intersects(&USABLE), "{id} at {x},{y}");
        }
    }

    #[test]
    fn the_state_of_another_workspace_is_not_touched() {
        let path = temp("others");
        let f = two();
        f.add("ws-2", "other", 10, 10, 300, 200);
        toggle(&f, &path).unwrap();
        assert_eq!(f.layouts.borrow()["ws-2"], "scrolling");
        assert_eq!(f.at("other"), (10, 10));
        // (and floating the other one after switching to it keeps both)
        *f.focused.borrow_mut() = "ws-2".into();
        toggle(&f, &path).unwrap();
        let st = load(&path).unwrap();
        assert!(st.workspaces["ws-1"].floating && st.workspaces["ws-2"].floating);
        assert_eq!(st.workspaces["ws-1"].items.len(), 2);
        assert_eq!(st.workspaces["ws-2"].items.len(), 1);
    }

    // ── panning ──

    #[test]
    fn a_pan_moves_every_window_together_and_keeps_where_it_ended() {
        let path = temp("pan");
        let f = two();
        toggle(&f, &path).unwrap();
        f.drag("w1", 100, 100);
        f.drag("w2", 700, 250);
        let mut s = Session::start(&f, &path, 1.0, true).unwrap();
        assert_eq!(f.config.borrow().get(ANIM_KEY).map(String::as_str), Some("false"));
        assert!(load(&path).unwrap().anim_override);
        for _ in 0..10 { s.motion(&f, -20.0, 5.0); }
        assert_eq!(f.at("w1"), (-100, 150));
        assert_eq!(f.at("w2"), (500, 300));
        s.finish(&f, &path);
        assert!(f.config.borrow().get(ANIM_KEY).is_none(), "the animation is back");
        let st = load(&path).unwrap();
        assert!(!st.anim_override);
        assert_eq!(st.workspaces["ws-1"].view, [-200, 50]);
        // the next pan starts from there
        let mut s = Session::start(&f, &path, 1.0, true).unwrap();
        s.motion(&f, 200.0, -50.0);
        assert_eq!(f.at("w1"), (100, 100));
        s.finish(&f, &path);
    }

    #[test]
    fn a_pan_far_and_back_loses_nothing() {
        let path = temp("farback");
        let f = two();
        toggle(&f, &path).unwrap();
        f.drag("w1", 100, 100);
        f.drag("w2", 700, 250);
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        s.motion(&f, -4000.0, 0.0);
        s.motion(&f, -3000.0, 0.0);
        // both far off: at the left edge by what Umbriel leaves
        assert!(f.at("w1").0 < 0 && f.at("w2").0 < 0);
        s.finish(&f, &path);
        // (read back by the next pan, then the other way)
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        s.motion(&f, 7000.0, 0.0);
        assert_eq!(f.at("w1"), (100, 100));
        assert_eq!(f.at("w2"), (700, 250));
        s.finish(&f, &path);
    }

    #[test]
    fn the_pan_speed_scales_the_motion() {
        let path = temp("speed");
        let f = two();
        toggle(&f, &path).unwrap();
        f.drag("w1", 100, 100);
        let mut s = Session::start(&f, &path, 2.0, false).unwrap();
        s.motion(&f, 10.0, 0.0);
        assert_eq!(f.at("w1"), (120, 100));
        s.finish(&f, &path);
    }

    #[test]
    fn a_workspace_that_tiles_cannot_be_panned() {
        let path = temp("nopan");
        let f = two();
        let r = Session::start(&f, &path, 1.0, true);
        assert!(r.is_err());
        assert!(f.config.borrow().is_empty(), "nothing in Umbriel was changed");
        assert!(f.log.borrow().is_empty());
    }

    #[test]
    fn a_window_hand_moved_before_the_pan_pans_from_its_new_place() {
        let path = temp("handmoved");
        let f = two();
        toggle(&f, &path).unwrap();
        f.drag("w1", 100, 100);
        f.drag("w2", 700, 250);
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        s.finish(&f, &path);
        f.drag("w1", 400, 400);
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        s.motion(&f, 30.0, 0.0);
        assert_eq!(f.at("w1"), (430, 400));
        assert_eq!(f.at("w2"), (730, 250));
        s.finish(&f, &path);
    }

    #[test]
    fn a_new_window_while_panned_appears_where_you_look_and_pans_with_the_rest() {
        let path = temp("newpan");
        let f = two();
        toggle(&f, &path).unwrap();
        f.drag("w1", 100, 100);
        f.drag("w2", 700, 250);
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        s.motion(&f, -300.0, 0.0);
        s.finish(&f, &path);
        // opens in the middle of the screen, as Umbriel does
        f.add("ws-1", "n", 760, 400, 400, 300);
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        s.motion(&f, 300.0, 0.0);
        assert_eq!(f.at("w1"), (100, 100));
        assert_eq!(f.at("n"), (1060, 400));
        s.finish(&f, &path);
    }

    #[test]
    fn a_window_closed_during_the_pan_is_dropped_when_it_ends() {
        let path = temp("closepan");
        let f = two();
        toggle(&f, &path).unwrap();
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        s.motion(&f, 10.0, 0.0);
        f.wins.borrow_mut().retain(|w| w.id != "w2");
        // (a move for a window that is gone is refused, not fatal)
        s.motion(&f, 10.0, 0.0);
        s.finish(&f, &path);
        assert_eq!(load(&path).unwrap().workspaces["ws-1"].items.len(), 1);
    }

    #[test]
    fn switching_workspace_ends_a_pan() {
        let path = temp("switchpan");
        let f = two();
        toggle(&f, &path).unwrap();
        let s = Session::start(&f, &path, 1.0, false).unwrap();
        assert!(s.still_here(&f));
        *f.focused.borrow_mut() = "ws-2".into();
        assert!(!s.still_here(&f));
        s.finish(&f, &path);
        // and the pan was of ws-1: ws-2 has no entry
        assert!(!load(&path).unwrap().workspaces.contains_key("ws-2"));
    }

    #[test]
    fn the_pan_is_held_to_the_screen_it_is_on() {
        let path = temp("monitor");
        let f = Fake::new(&[]);
        // a floating workspace on the second screen
        f.add("ws-3", "m1", 2000, 100, 400, 300);
        f.layouts.borrow_mut().insert("ws-3".into(), "stacking".into());
        f.wins.borrow_mut().iter_mut().for_each(|w| w.floating = true);
        *f.focused.borrow_mut() = "ws-3".into();
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        assert_eq!(s.usable, Rect { x: 1920, y: 0, w: 1280, h: 1024 });
        s.motion(&f, -9000.0, 0.0);
        // it waits at the left edge of ITS screen (75 of 400 inside it), not at the first screen's
        assert_eq!(f.at("m1"), (1920 + 75 - 400, 100));
        s.motion(&f, 9000.0, 0.0);
        assert_eq!(f.at("m1"), (2000, 100));
        s.motion(&f, 90000.0, 0.0);
        assert_eq!(f.at("m1"), (1920 + 1280 - 75, 100));
        s.finish(&f, &path);
    }

    #[test]
    fn a_crashed_pan_leaves_nothing_behind() {
        let path = temp("crash");
        let f = two();
        toggle(&f, &path).unwrap();
        let s = Session::start(&f, &path, 1.0, true).unwrap();
        // (the shell died here: the session is never finished)
        std::mem::forget(s);
        assert_eq!(f.config.borrow().get(ANIM_KEY).map(String::as_str), Some("false"));
        cleanup(&f, &path);
        assert!(f.config.borrow().get(ANIM_KEY).is_none());
        assert!(!load(&path).unwrap().anim_override);
    }

    #[test]
    fn home_brings_far_away_windows_back() {
        let path = temp("homecmd");
        let f = two();
        toggle(&f, &path).unwrap();
        f.drag("w1", 100, 100);
        f.drag("w2", 700, 250);
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        s.motion(&f, -4000.0, -4000.0);
        s.motion(&f, -4000.0, -4000.0);
        s.finish(&f, &path);
        home(&f, &path).unwrap();
        for id in ["w1", "w2"] {
            let (x, y) = f.at(id);
            assert!(Rect { x, y, w: 400, h: 300 }.intersects(&USABLE), "{id} at {x},{y}");
        }
        // the relative places are the same as before
        assert_eq!((f.at("w2").0 - f.at("w1").0, f.at("w2").1 - f.at("w1").1), (600, 150));
    }

    #[test]
    fn status_says_how_many_are_parked() {
        let path = temp("status");
        let f = two();
        toggle(&f, &path).unwrap();
        f.drag("w1", 100, 100);
        f.drag("w2", 700, 250);
        let mut s = Session::start(&f, &path, 1.0, false).unwrap();
        s.motion(&f, -1000.0, 0.0);
        s.finish(&f, &path);
        let v = status(&f, &path).unwrap();
        assert_eq!(v["floating"], true);
        assert_eq!(v["windows"], 2);
        assert_eq!(v["parked"], 1);
    }

    #[test]
    fn on_and_off_do_nothing_when_it_already_is() {
        let path = temp("onoff");
        let f = two();
        assert_eq!(set(&f, &path, false).unwrap(), "already tiled");
        assert!(set(&f, &path, true).unwrap().starts_with("floating"));
        assert_eq!(set(&f, &path, true).unwrap(), "already floating");
    }
}
