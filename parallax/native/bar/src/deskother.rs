//! Desktop mode on Umbriel:
//! - windows float: Umbriel's stacking layout, with its own title bars (set for as long as the
//!   shell runs: off, the config's own values again)
//! - a click on an app in the taskbar minimises its window when it's the one in front, and brings a
//!   minimised one back
//! Changes go to the desktop only when the settings for them change (and once at the start)

use serde_json::Value;
use std::sync::Mutex;

#[derive(Clone, PartialEq, Default)]
struct Want { on: bool, floating: bool, titlebars: bool }

static LAST: Mutex<Option<Want>> = Mutex::new(None);

fn want(v: &Value) -> Want {
    let on = crate::prefs::desk_on(v);
    Want { on, floating: on && v["desktop"]["floating"].as_bool() != Some(false), titlebars: on && v["desktop"]["titlebars"].as_bool() != Some(false) }
}

/// called at each tick: does something only when Desktop mode's settings changed
pub fn sync(v: &Value) {
    if !crate::umbriel::here() { return; }
    let w = want(v);
    let was = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&w) { return; }
        last.replace(w.clone())
    };
    // (the first time: whatever the shell left when it stopped, set right now)
    let was = was.unwrap_or_else(|| Want { on: !w.on, floating: !w.on, titlebars: !w.on });
    if std::env::var_os("PARALLAX_BAR_DEBUG").is_some() { eprintln!("desktop mode: on {} floating {} title bars {} (was {} {} {})", w.on, w.floating, w.titlebars, was.on, was.floating, was.titlebars); }
    std::thread::spawn(move || umbriel(&w, &was));
}

fn umbriel(w: &Want, was: &Want) {
    // (Umbriel's own floating desktop: its stacking layout, with its title bars. Set for as long
    // as it runs; off, the config's own values again)
    if w.floating != was.floating { crate::umbriel::override_conf("layout.mode", w.floating.then_some("stacking")); }
    // (title bars set for every window in Settings → Windows: they stay on every window (#64))
    let every = w.titlebars && crate::prefs::umbriel_conf_now()["appearance.title_bar.mode"].as_str() == Some("forced");
    if w.titlebars != was.titlebars && !every { crate::umbriel::override_conf("appearance.title_bar.mode", w.titlebars.then_some("on")); }
}

/// a click on an app's taskbar icon, for this window of it: minimised when it's the one in front,
/// a minimised one brought back. False: nothing done here (focus it as usual)
pub fn activate(id: u64) -> bool {
    if !crate::prefs::desk_on(&crate::prefs::load()) || !crate::umbriel::here() { return false; }
    let Some((min, front)) = crate::umbriel::window_state(id) else { return false };
    if front && !min { crate::umbriel::minimize_window(id); return true; }
    false
}
