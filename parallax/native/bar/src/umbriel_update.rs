//! Umbriel's own updates, as the shell shows them. The updater is `parallax umbriel check|update|
//! rollback|status` (shell/scripts/umbriel_update.py, docs/UMBRIEL_UPDATER.md); it writes
//! ~/.local/state/parallax/umbriel/status.json after every check, update or rollback. Here:
//! - the file read (a stat each time it's asked for, parsed again only when it changed);
//! - the background check: once a while after the start, then every `umbriel.update.interval`
//!   hours (jittered), as `parallax umbriel check --quiet`, only with `umbriel.update.check` on
//!   and Internet lookups on (`net::off()`). The shell itself never touches the network;
//! - one notice for each version found, and for a rollback or a failed verification;
//! - the Settings card's words and its buttons, which run the updater in your terminal.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Status {
    pub installed: Option<String>,
    pub previous: Option<String>,
    pub running: Option<String>,
    pub available: Option<String>,
    pub channel: String,
    pub checked: Option<String>,
    pub state: String,
    pub notes: String,
    pub problem: Option<String>,
    pub needs_restart: bool,
    pub root: String,
}

/// the updater's status.json read (None: not this schema, or not JSON)
pub fn parse(text: &str) -> Option<Status> {
    let v: Value = serde_json::from_str(text).ok()?;
    if v["schema"].as_u64() != Some(1) { return None; }
    let s = |k: &str| v[k].as_str().filter(|t| !t.is_empty()).map(String::from);
    Some(Status {
        installed: s("installed"), previous: s("previous"), running: s("running"), available: s("available"),
        channel: s("channel").unwrap_or_else(|| "stable".into()), checked: s("checked"), state: s("state").unwrap_or_default(),
        notes: s("notes").unwrap_or_default(), problem: s("problem"), needs_restart: v["needs_restart"].as_bool() == Some(true),
        root: s("root").unwrap_or_default(),
    })
}

fn state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").filter(|s| !s.is_empty()).map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
    base.join("parallax/umbriel")
}

fn status_file() -> PathBuf { state_dir().join("status.json") }

static KEPT: Mutex<Option<(SystemTime, Status)>> = Mutex::new(None);

/// the updater's last word (what it said, or nothing yet), parsed again only when the file changed
pub fn status() -> Status {
    let Ok(mtime) = std::fs::metadata(status_file()).and_then(|m| m.modified()) else { return Status::default() };
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, s)) = k.as_ref() { if *t == mtime { return s.clone(); } }
    let s = std::fs::read_to_string(status_file()).ok().and_then(|t| parse(&t)).unwrap_or_default();
    *k = Some((mtime, s.clone()));
    s
}

/// a newer Umbriel is out, or one is installed and waits for a login: the bar's update icon lights up
pub static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// what the state says, in words (the card's first line and the notices' bodies)
pub fn state_text(s: &Status) -> String {
    use crate::i18n::{tr, trf};
    let v = |x: &Option<String>| x.clone().unwrap_or_default();
    match s.state.as_str() {
        "up-to-date" => tr("Up to date").to_string(),
        "update-available" => trf("Umbriel {} is available", &[&v(&s.available)]),
        "ready" => trf("Umbriel {} is installed, not switched to yet", &[&v(&s.available)]),
        "restart-needed" => trf("Restart your session to use Umbriel {}", &[&v(&s.installed)]),
        "checking" => tr("Checking…").to_string(),
        "offline" => tr("Couldn't check: no connection to the release site").to_string(),
        "verify-failed" => tr("The release list didn't pass verification: nothing was installed").to_string(),
        "auto-rolled-back" => trf("Umbriel {} failed to start and was rolled back", &[&v(&s.previous)]),
        "no-release-url" => tr("No release site is set (see /etc/parallax/umbriel.conf)").to_string(),
        "not-installed" => tr("Umbriel isn't installed here").to_string(),
        _ => String::new(),
    }
}

/// the card's lines, each a label and its value (empty values left out)
pub fn card_lines(s: &Status) -> Vec<(String, String)> {
    use crate::i18n::tr;
    let mut out = Vec::new();
    let mut add = |label: &str, value: Option<String>| { if let Some(v) = value.filter(|v| !v.is_empty()) { out.push((tr(label).to_string(), v)); } };
    add("Installed", s.installed.clone());
    add("Running", s.running.clone());
    add("Available", s.available.clone().filter(|a| Some(a) != s.installed.as_ref()));
    add("Channel", Some(s.channel.clone()));
    add("Last checked", s.checked.clone().map(|c| c.replace('T', " ").trim_end_matches('Z').to_string()));
    add("From", match s.root.as_str() { "opt" => Some(tr("the system's copy").to_string()), "path" => Some(tr("the system (not Parallax's)").to_string()), _ => None });
    out
}

/// the notice for a state, once for each (key, title, body): a new version found, a rollback, a
/// failed verification. None for the states that say nothing by themselves
pub fn notice(s: &Status) -> Option<(String, String, String)> {
    use crate::i18n::{tr, trf};
    let v = |x: &Option<String>| x.clone().unwrap_or_default();
    match s.state.as_str() {
        "update-available" if s.available.is_some() => Some((format!("avail:{}", v(&s.available)), trf("Umbriel {} is available", &[&v(&s.available)]), if s.notes.is_empty() { tr("Open Settings → Updates & about to update").to_string() } else { s.notes.clone() })),
        "restart-needed" if s.installed.is_some() => Some((format!("restart:{}", v(&s.installed)), trf("Restart to use Umbriel {}", &[&v(&s.installed)]), tr("Log out and in: Parallax never restarts your session by itself").to_string())),
        "auto-rolled-back" => Some((format!("back:{}:{}", v(&s.installed), v(&s.checked)), tr("Umbriel was rolled back").to_string(), s.problem.clone().unwrap_or_else(|| state_text(s)))),
        "verify-failed" => Some((format!("verify:{}", v(&s.checked)), tr("An Umbriel update was refused").to_string(), s.problem.clone().unwrap_or_else(|| state_text(s)))),
        _ => None,
    }
}

/// hours between background checks (umbriel.update.interval, 1 to 168; 24)
fn interval_hours() -> u64 { crate::settings::get("umbriel.update.interval").as_f64().map_or(24, |h| h.round().max(1.0) as u64).clamp(1, 168) }

/// how long to wait for the next check: the interval, a tenth either way (so a lot of computers
/// don't ask at the same minute); `jitter` is 0..1
pub fn next_wait(hours: u64, jitter: f64) -> Duration {
    let base = hours as f64 * 3600.0;
    Duration::from_secs_f64(base * (0.9 + 0.2 * jitter.clamp(0.0, 1.0)))
}

fn jitter() -> f64 {
    let n = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos()) as u64 ^ (std::process::id() as u64).wrapping_mul(2654435761);
    (n % 10_000) as f64 / 10_000.0
}

/// the background check's clock. A check at the start (after a couple of minutes: the session is
/// still starting), then at the interval. Only when switched on and Internet lookups are on
pub struct Checker { next: Instant, running: std::sync::Arc<std::sync::atomic::AtomicBool> }

impl Checker {
    pub fn new() -> Checker { Checker { next: Instant::now() + Duration::from_secs(150), running: Default::default() } }

    /// looked at every second
    pub fn tick(&mut self) {
        // (what the last answer says shows at once, as it's written)
        let s = status();
        WAITING.store(matches!(s.state.as_str(), "update-available" | "restart-needed" | "ready"), std::sync::atomic::Ordering::Relaxed);
        if Instant::now() < self.next { return; }
        self.next = Instant::now() + next_wait(interval_hours(), jitter());
        if crate::settings::get("umbriel.update.check").as_bool() == Some(false) || crate::net::off() { return; }
        self.check_now();
    }

    /// `parallax umbriel check --quiet` on a thread (one at a time), then what it found, said once
    pub fn check_now(&self) {
        if crate::net::off() || self.running.swap(true, std::sync::atomic::Ordering::SeqCst) { return; }
        let running = self.running.clone();
        std::thread::spawn(move || {
            let channel = crate::settings::get("umbriel.update.channel").as_str().filter(|c| matches!(*c, "stable" | "beta")).map(String::from);
            let mut c = Command::new("parallax");
            c.args(["umbriel", "check", "--quiet"]);
            if let Some(ch) = channel { c.args(["--channel", &ch]); }
            let _ = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
            announce();
            running.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }
}

/// the status said as a notice, once for each (`umbriel.update.announced` keeps the last)
fn announce() {
    let Some((key, title, body)) = notice(&status()) else { return };
    if crate::settings::get("umbriel.update.announced").as_str() == Some(key.as_str()) { return; }
    let shown = Command::new("notify-send").args(["-a", "Parallax", "-i", "system-software-update", &title, &body]).status().is_ok_and(|s| s.success());
    if shown { crate::settings::write("umbriel.update.announced", key.into()); }
}

/// the updater run in your terminal (what the card's buttons do): progress, the question before
/// switching and any error are seen there
pub fn run_in_terminal(args: &[&str]) {
    let t = crate::launcher::terminal_argv();
    let Some((first, rest)) = t.split_first() else { return };
    let line = format!("parallax umbriel {}; echo; echo 'You can close this window.'; read -r _", args.join(" "));
    crate::reap::bg(Command::new(first).args(rest).args(["sh", "-c", &line]).spawn());
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{ "schema": 1, "checked": "2026-12-22T12:00:00Z", "channel": "stable", "installed": "1.1.0", "previous": "1.0.0",
        "running": "1.0.0", "available": "1.2.0", "needs_restart": true, "root": "user", "state": "update-available",
        "notes": "Fixes a crash with two outputs.", "problem": null }"#;

    #[test]
    fn the_status_file_is_read() {
        let s = parse(JSON).unwrap();
        assert_eq!((s.installed.as_deref(), s.running.as_deref(), s.available.as_deref()), (Some("1.1.0"), Some("1.0.0"), Some("1.2.0")));
        assert!(s.needs_restart && s.problem.is_none() && s.state == "update-available");
        // (another schema, or junk: nothing)
        assert!(parse(&JSON.replace("\"schema\": 1", "\"schema\": 2")).is_none());
        assert!(parse("not json").is_none());
        // (a young updater's file with little in it)
        let s = parse(r#"{ "schema": 1, "state": "not-installed", "installed": null }"#).unwrap();
        assert_eq!((s.installed, s.channel.as_str()), (None, "stable"));
    }

    #[test]
    fn a_notice_is_made_once_for_each_thing_found() {
        let s = parse(JSON).unwrap();
        let (key, title, body) = notice(&s).unwrap();
        assert_eq!(key, "avail:1.2.0");
        assert!(title.contains("1.2.0") && body == "Fixes a crash with two outputs.");
        let mut r = s.clone();
        r.state = "restart-needed".into();
        assert_eq!(notice(&r).unwrap().0, "restart:1.1.0");
        let mut b = s.clone();
        (b.state, b.problem) = ("auto-rolled-back".into(), Some("Umbriel 1.2.0 failed to start twice in a row".into()));
        assert!(notice(&b).unwrap().0.starts_with("back:") && notice(&b).unwrap().2.contains("failed"));
        let mut v = s.clone();
        v.state = "verify-failed".into();
        assert!(notice(&v).unwrap().0.starts_with("verify:"));
        // (these say nothing by themselves)
        for st in ["up-to-date", "offline", "checking", "ready", "not-installed", "no-release-url"] {
            let mut q = s.clone();
            q.state = st.into();
            assert!(notice(&q).is_none(), "{st}");
        }
    }

    #[test]
    fn the_wait_is_the_interval_give_or_take_a_tenth() {
        let h = 3600.0;
        assert_eq!(next_wait(24, 0.0).as_secs_f64().round(), (24.0 * h * 0.9_f64).round());
        assert_eq!(next_wait(24, 1.0).as_secs_f64().round(), (24.0 * h * 1.1_f64).round());
        assert_eq!(next_wait(1, 0.5).as_secs_f64().round(), h.round());
        assert!(next_wait(24, 7.0).as_secs_f64() <= 24.0 * h * 1.1 + 1.0);
        let j = jitter();
        assert!((0.0..1.0).contains(&j));
    }

    #[test]
    fn the_card_says_what_there_is() {
        let s = parse(JSON).unwrap();
        let l = card_lines(&s);
        assert!(l.iter().any(|(k, v)| k == "Installed" && v == "1.1.0"));
        assert!(l.iter().any(|(k, v)| k == "Available" && v == "1.2.0"));
        assert!(l.iter().any(|(k, v)| k == "Last checked" && v == "2026-12-22 12:00:00"));
        assert!(state_text(&s).contains("1.2.0"));
        // (nothing to update to: no "Available" line)
        let mut same = s.clone();
        same.available = same.installed.clone();
        assert!(card_lines(&same).iter().all(|(k, _)| k != "Available"));
        assert_eq!(state_text(&Status::default()), "");
    }
}
