//! The windows' look, which the window manager draws and not the shell: gaps, borders and their
//! colours, corners, the focus ring, the pointer, its animations. Read as Settings reads it (the
//! rows' keys are the settings' own ids: prefs::value, prefs::niri_write), under names of their own
//! ("look.gaps"), so a theme made on another window manager still goes on Umbriel. What Umbriel has
//! no word for is left out and said (`cant`).
use serde_json::{json, Map, Value};

/// Settings' row, the name it travels under, what it's called when it can't be done here
const ROWS: &[(&str, &str, &str)] = &[
    ("niri:layout|gaps", "look.gaps", "gaps"), ("niri-onoff:layout/border", "look.border", "borders"), ("niri:layout/border|width", "look.borderWidth", "borders"),
    ("niri:window-rule|geometry-corner-radius", "look.corners", "rounded windows"), ("niri-on:layout/focus-ring", "look.focusRing", "the focus ring"),
    ("niri:cursor|xcursor-size", "look.cursorSize", "the pointer's size"),
    ("niri-off:animations", "look.animations", "window animations"), ("niri-speed:animations", "look.animSpeed", "the animations' speed"), ("anim:preset", "look.animSet", "the set of window animations"),
];

/// Umbriel, which Parallax can ask, is running
/// (never the window manager of whoever runs the tests)
fn here() -> bool { !cfg!(test) && crate::umbriel::here() }
fn row(key: &str) -> Option<&'static crate::prefs::Row> { crate::prefs_data::ROWS.iter().chain(crate::prefs::CUSTOM).find(|r| r.key == key) }

/// how windows look now (nothing when there's no window manager to ask)
pub fn read(v: &Value) -> Value {
    let mut out = Map::new();
    if !here() { return Value::Object(out); }
    let rows: Vec<&crate::prefs::Row> = ROWS.iter().filter(|r| crate::prefs::backend_has(r.0)).filter_map(|r| row(r.0)).collect();
    let mut specs = crate::prefs::niri_specs(&rows);
    for s in ["active", "inactive"] { for w in ["color", "gradient"] { specs.push(format!("layout/border|{s}-{w}")); } }
    specs.push("cursor|xcursor-theme".into());
    let m = crate::prefs::niri_read(&specs);
    if m.is_empty() { return Value::Object(out); }
    for (key, name, _) in ROWS {
        let Some(r) = rows.iter().find(|r| r.key == *key) else { continue };
        let x = crate::prefs::value(v, &m, r);
        // (a size that was never set: this window manager's own, which isn't part of the look)
        if x.is_null() || x == "" || (*name == "look.cursorSize" && m.get("cursor|xcursor-size").is_none_or(Value::is_null)) { continue; }
        out.insert(name.to_string(), x);
    }
    for s in ["active", "inactive"] {
        if m.get(&format!("layout/border|{s}-color")).is_none_or(Value::is_null) && m.get(&format!("layout/border|{s}-gradient")).is_none_or(Value::is_null) { continue; }
        let (a, b, angle) = crate::prefs::border_side(&m, s);
        out.insert(format!("look.{s}"), json!({ "a": a, "b": b, "angle": angle }));
    }
    let gs = |k: &str| std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", k]).stderr(std::process::Stdio::null()).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string()).filter(|t| !t.is_empty());
    let cursor = m.get("cursor|xcursor-theme").and_then(|x| x.as_str()).map(|t| t.trim().trim_matches('"').to_string()).filter(|t| !t.is_empty()).or_else(|| gs("cursor-theme"));
    if let Some(c) = cursor { out.insert("look.cursor".into(), c.into()); }
    let i = crate::icons::current();
    if i != "hicolor" { out.insert("look.icons".into(), i.into()); }
    Value::Object(out)
}

/// what of a look this window manager can't do, by name
pub fn cant(look: &Value) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    if !here() { return out; }
    for (key, name, what) in ROWS {
        let x = &look[*name];
        // (off, or nothing: nothing is missing)
        if x.is_null() || *x == false || x.as_f64() == Some(0.0) || crate::prefs::backend_has(key) || out.contains(what) { continue; }
        // (the usual speed is no loss)
        if (*name == "look.animSpeed" && x.as_f64() == Some(1.0)) || (*name == "look.animations" && *x == true) { continue; }
        out.push(what);
    }
    // (a few pixels more or less round the edge: nobody would see it)
    if let (Some(i), Some(o)) = (look["look.gaps"].as_f64(), look["look.gapsOuter"].as_f64()) { if (i - o).abs() > 4.0 { out.push("a gap of its own round the screen's edge"); } }
    if look["look.border"] != false && ["look.active", "look.inactive"].iter().any(|s| look[*s]["b"].as_str().is_some_and(|b| !b.is_empty())) { out.push("borders that fade from one colour to another"); }
    out
}

/// a look put on here, as far as this window manager has it. Runs scripts (a second or two on
/// some): on a thread of its own when anyone's waiting. The packs and pointers that aren't
/// installed are left alone (missing() names them)
pub fn write(v: &Value, look: &Value) {
    if !here() || crate::settings::rehearsing() || !look.is_object() { return; }
    let set = |key: &str, x: &Value| { if crate::prefs::backend_has(key) { crate::prefs::niri_write(key, x); } };
    let off = look["look.border"] == false;
    // (a theme from where there's no such thing as a focus ring: a ring round its border
    // wasn't in the picture)
    if look["look.version"] == 2 && look["look.focusRing"].is_null() && look["look.border"].is_boolean() { set("niri-on:layout/focus-ring", &json!(false)); }
    for (key, name, _) in &ROWS[..5] {
        let x = &look[*name];
        // (a width switches borders on where that's all there is: not with them off)
        if x.is_null() || (off && *name == "look.borderWidth") { continue; }
        // ("theme": as round as the shell's own corners)
        if *name == "look.corners" && x.is_string() { if let Some(d) = crate::makepal::shell_dir() { set(key, &json!(crate::makepal::compute(v, &d).corner)); } continue; }
        set(key, x);
    }
    for s in ["active", "inactive"] {
        let b = &look[format!("look.{s}").as_str()];
        if let Some(a) = b["a"].as_str().filter(|_| !off) { set_border(s, a, b["b"].as_str().unwrap_or(""), b["angle"].as_f64().unwrap_or(180.0)); }
    }
    if let Some(c) = look["look.cursor"].as_str().filter(|c| installed(c, true)) { crate::prefs::cursor_set(c); }
    if !look["look.cursorSize"].is_null() { set("niri:cursor|xcursor-size", &look["look.cursorSize"]); }
    if let Some(i) = look["look.icons"].as_str().filter(|i| installed(i, false) && *i != crate::icons::current()) {
        if let Some(d) = crate::makepal::shell_dir() { let _ = std::process::Command::new("sh").arg(d.join("scripts/icon_theme.sh")).args([i, "--no-restart"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status(); }
    }
    for (key, name, _) in &ROWS[6..8] { if !look[*name].is_null() { set(key, &look[*name]); } }
    // (how workspaces move is the window manager's too, but on the bar's page of Settings)
    crate::wsfx::apply();
}

/// an icon pack or a pointer that's here
pub fn installed(name: &str, cursor: bool) -> bool {
    if name.is_empty() || name.contains('/') || name.starts_with('.') { return false; }
    let home = std::env::var("HOME").unwrap_or_default();
    let data = std::env::var("XDG_DATA_HOME").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{home}/.local/share"));
    let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    [format!("{data}/icons"), format!("{home}/.icons")].into_iter().chain(dirs.split(':').map(|d| format!("{d}/icons")))
        .any(|b| std::path::Path::new(&b).join(name).join(if cursor { "cursors" } else { "index.theme" }).exists())
}

/// a border's colours: one a side (Umbriel has no fade)
pub fn set_border(side: &str, a: &str, _b: &str, _angle: f64) {
    if !crate::umbriel::here() || !crate::prefs::colour_ok(a) { return; }
    let key = if side == "active" { "colors.border.focused" } else { "colors.border.unfocused" };
    crate::prefs::umbriel_set(&[(key, Value::from(a))]);
}

#[cfg(test)]
mod winlook_test {
    use super::*;
    #[test]
    fn a_pack_is_looked_for_by_a_plain_name_only() {
        for n in ["", "../icons", "/usr/share/icons/hicolor", ".hidden"] { assert!(!installed(n, false), "{n}"); }
    }
}
