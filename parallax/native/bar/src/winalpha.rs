//! Settings → Windows → Window opacity (#29): how see-through app windows are, the focused one
//! and the others, put into Umbriel's config (it draws its windows itself). Written when the
//! values change, never while both were never set.

use serde_json::Value;
use std::sync::Mutex;

/// (focused, unfocused), 0.1..1; None while neither was ever set
pub fn wanted() -> Option<(f64, f64)> {
    let w = &crate::settings::current()["windows"];
    if w["opacity"].is_null() && w["opacityUnfocused"].is_null() { return None; }
    let get = |k: &str| w[k].as_f64().unwrap_or(1.0).clamp(0.1, 1.0);
    Some((get("opacity"), get("opacityUnfocused")))
}

/// Called with every refresh: written (on a thread of its own) when something changed
pub fn sync() {
    static DONE: Mutex<Option<(i64, i64)>> = Mutex::new(None);
    let Some((f, u)) = wanted() else { return };
    if !crate::umbriel::here() { return; }
    let now = ((f * 100.0).round() as i64, (u * 100.0).round() as i64);
    {
        let mut g = DONE.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref() == Some(&now) { return; }
        *g = Some(now);
    }
    std::thread::spawn(move || apply(f, u));
}

fn apply(f: f64, u: f64) {
    let _ = crate::prefs::umbriel_set(&[("parallax.opacity.focused", Value::from(f)), ("parallax.opacity.unfocused", Value::from(u))]);
}
