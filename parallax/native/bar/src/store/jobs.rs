//! Installing, removing and updating (docs/STORE.md sections 8 to 10): the job queue and its state machine, the
//! command line of each job, progress read from what forge and flatpak print, errors told apart. The running of a
//! job (`spawn`) sends `Event`s over a channel; everything else is plain logic.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender as LineSender;
use std::sync::{Arc, Mutex};

/// where a running job sends its events (the window hands in something that wakes its event loop)
pub type Sink = Arc<dyn Fn(Event) + Send + Sync>;
use std::time::{Duration, Instant};

use super::model::Source;
use super::names;

pub type JobId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Install, Remove, Update, UpdateAll, /// refresh forge's lists (Debian only; needs the password)
    Check }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Queued, Authorising, Running, Done, Failed, Cancelled }

impl State { pub fn finished(self) -> bool { matches!(self, State::Done | State::Failed | State::Cancelled) } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind { AuthDismissed, NotAuthorised, Refused, Busy, Network, DiskFull, NotFound, Broken, NoFlathub, Other }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobError { pub kind: ErrorKind, pub text: String }

#[derive(Clone, Debug)]
pub struct Job {
    pub id: JobId,
    pub kind: Kind,
    pub source: Source,
    /// package names, or Flatpak ids (none for `UpdateAll` and `Check`)
    pub target: Vec<String>,
    /// what the window calls it
    pub label: String,
    pub state: State,
    pub percent: Option<u8>,
    pub line: String,
    pub error: Option<JobError>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// the program was started
    Started(JobId),
    Progress(JobId, Option<u8>, String),
    Line(JobId, String),
    Finished(JobId, Result<(), JobError>),
}

/// pkexec by its absolute path (not looked up on a PATH)
pub const PKEXEC: &str = "/usr/bin/pkexec";

/// the helper's own path (the polkit action names it; docs/STORE.md section 8.1)
pub const HELPER: &str = "/usr/libexec/parallax/parallax-store-helper";

/// the program and arguments of a job. Names are checked here too: nothing is built from a bad one.
pub fn argv(job: &Job, helper: &Path) -> Result<(String, Vec<String>), String> {
    let ids = &job.target;
    match job.source {
        Source::Deb => {
            let verb = match job.kind { Kind::Install => "install", Kind::Remove => "remove", Kind::Update | Kind::UpdateAll => "upgrade", Kind::Check => "update" };
            let mut a = vec![helper.display().to_string(), verb.to_string()];
            match job.kind {
                Kind::UpdateAll | Kind::Check => { if !ids.is_empty() { return Err("this job takes no names".into()); } }
                _ => { names::deb_names(ids).map_err(|e| e.to_string())?; a.extend(ids.iter().cloned()); }
            }
            Ok((PKEXEC.to_string(), a))
        }
        Source::Flatpak => {
            let one = |what: &str| -> Result<String, String> {
                if ids.len() != 1 { return Err(format!("{what} takes exactly one app")); }
                names::flatpak_id(&ids[0]).map_err(|e| e.to_string())?;
                Ok(ids[0].clone())
            };
            let base = ["--noninteractive", "-y"];
            let a: Vec<String> = match job.kind {
                // (the remote is fixed; `--` so an id can never be read as an option)
                Kind::Install => { let id = one("install")?; ["install", "--user"].into_iter().chain(base).chain(["flathub", "--"]).map(String::from).chain([id]).collect() }
                Kind::Remove => { let id = one("remove")?; ["uninstall", "--user"].into_iter().chain(base).chain(["--"]).map(String::from).chain([id]).collect() }
                Kind::Update => { let id = one("update")?; ["update", "--user"].into_iter().chain(base).chain(["--"]).map(String::from).chain([id]).collect() }
                Kind::UpdateAll => { if !ids.is_empty() { return Err("this job takes no names".into()); } ["update", "--user"].into_iter().chain(base).map(String::from).collect() }
                Kind::Check => return Err("flatpak has no such job".into()),
            };
            Ok(("flatpak".to_string(), a))
        }
    }
}

// ── progress ──

/// the last `NN%` in a line
fn percent_in(l: &str) -> Option<u8> {
    let b = l.as_bytes();
    let mut best = None;
    for (i, &c) in b.iter().enumerate() {
        if c != b'%' { continue; }
        let mut s = i;
        while s > 0 && (b[s - 1].is_ascii_digit()) { s -= 1; }
        if s < i && i - s <= 3 { if let Ok(n) = l[s..i].parse::<u32>() { if n <= 100 { best = Some(n as u8); } } }
    }
    best
}

/// ` 2/5` somewhere in a line (a step of several)
fn steps_in(l: &str) -> Option<(u32, u32)> {
    for w in l.split(|c: char| c.is_whitespace() || c == '…' || c == '[' || c == ']') {
        if let Some((a, b)) = w.split_once('/') { if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) { if b >= 1 && b <= 200 && a >= 1 && a <= b { return Some((a, b)); } } }
    }
    None
}

fn tidy(l: &str) -> String {
    let t: String = l.chars().filter(|c| !matches!(c, '█' | '▒' | '░' | '▓' | '#' | '=' | '[' | ']')).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// forge's `Downloading 3/8  12.3/45.6 MB  4.5 MB/s  name`
fn forge_download(l: &str) -> Option<(f64, String)> {
    let r = l.strip_prefix("Downloading ")?;
    let mut f = r.split_whitespace();
    let _files = f.next()?;
    let (done, total) = f.next()?.split_once('/')?;
    let (done, total): (f64, f64) = (done.parse().ok()?, total.parse().ok()?);
    if total <= 0.0 { return None; }
    Some(((done / total).clamp(0.0, 1.0), r.split("MB/s").nth(1).unwrap_or("").trim().to_string()))
}

/// what a line of output says about how far along the job is: a percentage when it can tell, and the words to show.
/// Debian jobs: forge's download meter is the first half, `[n/m] unpacking` most of the rest, configuring the end.
/// Flatpak: the last percentage, spread over `n/m` steps when it says so.
pub fn parse_progress(source: Source, l: &str) -> Option<(Option<u8>, String)> {
    let l = l.trim();
    if l.is_empty() { return None; }
    match source {
        Source::Deb => {
            if let Some((f, name)) = forge_download(l) { return Some((Some((f * 50.0) as u8), format!("Downloading {name}").trim().to_string())); }
            if let Some(name) = l.strip_prefix("Get: ") { return Some((None, format!("Downloading {name}"))); }
            if l.starts_with("Downloaded ") { return Some((Some(50), "Downloaded".into())); }
            if let Some(r) = l.strip_prefix('[') {
                if let Some((n, rest)) = r.split_once(']') {
                    if let Some((a, b)) = n.split_once('/') {
                        if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                            if b > 0 && a >= 1 && a <= b { return Some((Some((50 + (a - 1) * 44 / b) as u8), rest.trim().to_string())); }
                        }
                    }
                }
            }
            if l.starts_with("configuring ") { return Some((Some(95), "Setting up".into())); }
            if l.contains(" installed, ") && l.contains(" removed in ") { return Some((Some(100), l.to_string())); }
            None
        }
        Source::Flatpak => {
            let p = percent_in(l)?;
            let overall = match steps_in(l) { Some((a, b)) => (((a - 1) * 100 + p as u32) / b).min(100) as u8, None => p };
            let t = tidy(l);
            Some((Some(overall), if t.is_empty() { "Working".into() } else { t }))
        }
    }
}

// ── errors ──

/// how a finished program is read: exit status and the last lines it printed. `None` is success.
pub fn classify(source: Source, code: i32, tail: &[String]) -> Option<JobError> {
    if code == 0 { return None; }
    let all = tail.join("\n").to_lowercase();
    let last = tail.iter().rev().find(|l| !l.trim().is_empty()).map(|l| super::model::cap_chars(l.trim(), 200)).unwrap_or_default();
    let kind = if source == Source::Deb && code == 126 { ErrorKind::AuthDismissed }
        else if source == Source::Deb && code == 127 { ErrorKind::NotAuthorised }
        else if source == Source::Deb && code == 5 { ErrorKind::Busy }
        else if source == Source::Deb && (code == 2 || code == 3) { ErrorKind::Refused }
        else if all.contains("another forge is running") || all.contains("another program is installing packages") { ErrorKind::Busy }
        else if all.contains("no space left") || all.contains("not enough free") || all.contains("not enough space") { ErrorKind::DiskFull }
        else if all.contains("could not resolve") || all.contains("connection") || all.contains("timed out") || all.contains("network is unreachable") || all.contains("unable to load summary") || all.contains("temporary failure in name resolution") { ErrorKind::Network }
        else if all.contains("no package called") || all.contains("no remote refs found") || all.contains("nothing matches") { if source == Source::Flatpak && all.contains("remote \"flathub\" not found") { ErrorKind::NoFlathub } else { ErrorKind::NotFound } }
        else if all.contains("remote \"flathub\" not found") || all.contains("no remote named") || all.contains("remote 'flathub' not found") { ErrorKind::NoFlathub }
        else if all.contains("forge fix") || all.contains("half-installed") || all.contains("half-configured") { ErrorKind::Broken }
        else { ErrorKind::Other };
    // (a refusal of the helper says why in its own line)
    let text = match kind {
        ErrorKind::Refused => tail.iter().rev().find_map(|l| l.strip_prefix("parallax-store-helper: ").map(|s| s.trim_start_matches("refused: ").to_string())).unwrap_or(last),
        ErrorKind::Other => last,
        _ => String::new(),
    };
    Some(JobError { kind, text })
}

/// the words for an error kind (the window passes them through `tr`)
pub fn error_words(k: ErrorKind) -> &'static str {
    match k {
        ErrorKind::AuthDismissed => "Cancelled: the password was not entered.",
        ErrorKind::NotAuthorised => "You are not allowed to change software, or the helper is not installed.",
        ErrorKind::Refused => "The Store will not do this:",
        ErrorKind::Busy => "Another package manager is running. Try again in a moment.",
        ErrorKind::Network => "There is no connection. Nothing was changed.",
        ErrorKind::DiskFull => "There is not enough free disk space.",
        ErrorKind::NotFound => "The app is no longer in the catalogue. Refresh and try again.",
        ErrorKind::Broken => "A previous installation was interrupted. Run: forge fix",
        ErrorKind::NoFlathub => "Set up Flathub first (Store settings).",
        ErrorKind::Other => "It did not work:",
    }
}

// ── the queue ──

#[derive(Default)]
pub struct Queue { pub jobs: Vec<Job>, next: JobId }

impl Queue {
    /// a job added at the end. Refused: a bad name, or the same thing already waiting or running.
    pub fn enqueue(&mut self, kind: Kind, source: Source, target: Vec<String>, label: &str) -> Result<JobId, String> {
        let probe = Job { id: 0, kind, source, target: target.clone(), label: label.to_string(), state: State::Queued, percent: None, line: String::new(), error: None };
        argv(&probe, Path::new(HELPER))?;
        if self.jobs.iter().any(|j| !j.state.finished() && j.kind == kind && j.source == source && j.target == target) { return Err("that is already queued".into()); }
        // (the same app being installed and removed at once makes no sense)
        if self.jobs.iter().any(|j| !j.state.finished() && j.source == source && j.target.iter().any(|t| target.contains(t)) && j.kind != kind) { return Err("something else is being done to that app".into()); }
        self.next += 1;
        let id = self.next;
        self.jobs.push(Job { id, ..probe });
        Ok(id)
    }

    pub fn get(&self, id: JobId) -> Option<&Job> { self.jobs.iter().find(|j| j.id == id) }
    fn get_mut(&mut self, id: JobId) -> Option<&mut Job> { self.jobs.iter_mut().find(|j| j.id == id) }

    /// queued jobs that may start now: the first of each source that has nothing active (a Debian job and a Flatpak
    /// job may run together; two of one source may not)
    pub fn ready(&self) -> Vec<JobId> {
        let mut out = Vec::new();
        for s in [Source::Deb, Source::Flatpak] {
            if self.jobs.iter().any(|j| j.source == s && matches!(j.state, State::Authorising | State::Running)) { continue; }
            if let Some(j) = self.jobs.iter().find(|j| j.source == s && j.state == State::Queued) { out.push(j.id); }
        }
        out
    }

    /// it was started (the program is running, or `pkexec` is asking for the password)
    pub fn mark_started(&mut self, id: JobId) -> bool {
        let Some(j) = self.get_mut(id) else { return false };
        if j.state != State::Queued { return false; }
        j.state = if j.source == Source::Deb { State::Authorising } else { State::Running };
        true
    }

    /// an event applied; false when it makes no sense in the job's state (a late line after it finished, say)
    pub fn apply(&mut self, ev: &Event) -> bool {
        match ev {
            Event::Started(_) => true,
            Event::Line(id, l) => {
                let Some(j) = self.get_mut(*id) else { return false };
                if j.state.finished() || j.state == State::Queued { return false; }
                // (the helper's first word means the password was given)
                if j.state == State::Authorising { j.state = State::Running; }
                j.line = super::model::cap_chars(l, 200);
                true
            }
            Event::Progress(id, p, t) => {
                let Some(j) = self.get_mut(*id) else { return false };
                if j.state.finished() || j.state == State::Queued { return false; }
                if j.state == State::Authorising { j.state = State::Running; }
                if let Some(p) = p { j.percent = Some(j.percent.map_or(*p, |old| old.max(*p))); }
                j.line = super::model::cap_chars(t, 200);
                true
            }
            Event::Finished(id, res) => {
                let Some(j) = self.get_mut(*id) else { return false };
                if j.state.finished() || j.state == State::Queued { return false; }
                match res {
                    Ok(()) => { j.state = State::Done; j.percent = Some(100); }
                    Err(e) if e.kind == ErrorKind::AuthDismissed || j.state == State::Cancelled => { j.state = State::Cancelled; j.error = Some(e.clone()); }
                    Err(e) => { j.state = State::Failed; j.error = Some(e.clone()); }
                }
                true
            }
        }
    }

    /// what cancelling does: a queued job is simply dropped; a running Flatpak job is told to stop; a running Debian
    /// job cannot be stopped (docs/STORE.md section 10)
    pub fn cancel(&mut self, id: JobId) -> Cancel {
        let Some(j) = self.get_mut(id) else { return Cancel::Nothing };
        match (j.state, j.source) {
            (State::Queued, _) => { j.state = State::Cancelled; Cancel::Dropped }
            (State::Running, Source::Flatpak) => Cancel::Signal,
            (State::Authorising, _) => Cancel::Nothing,
            _ => Cancel::Nothing,
        }
    }

    /// marks a running job as cancelled before its program ends (so its exit is read as that)
    pub fn mark_cancelling(&mut self, id: JobId) { if let Some(j) = self.get_mut(id) { if j.state == State::Running { j.state = State::Cancelled; } } }

    pub fn active(&self) -> usize { self.jobs.iter().filter(|j| !j.state.finished()).count() }
    pub fn working_on(&self, source: Source, name: &str) -> Option<&Job> { self.jobs.iter().find(|j| !j.state.finished() && j.source == source && j.target.iter().any(|t| t == name)) }
    /// finished jobs the window may forget (kept: the last few failures, until dismissed)
    pub fn dismiss(&mut self, id: JobId) { self.jobs.retain(|j| !(j.id == id && j.state.finished())); }
    pub fn clear_done(&mut self) { self.jobs.retain(|j| !matches!(j.state, State::Done | State::Cancelled)); }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cancel { Nothing, Dropped, Signal }

// ── running ──

/// a handle on a running job's program, to stop it
#[derive(Clone, Default)]
pub struct Control { pid: Arc<Mutex<Option<u32>>> }

unsafe extern "C" { fn kill(pid: i32, sig: i32) -> i32; }

impl Control {
    /// SIGINT to the program (what ^C is)
    pub fn interrupt(&self) { if let Some(p) = *self.pid.lock().unwrap_or_else(|e| e.into_inner()) { unsafe { kill(p as i32, 2); } } }
}

/// reads a stream as lines (`\n` and `\r` both end one; a `\r` meter is let through twice a second at most)
fn lines(mut r: impl Read, tx: LineSender<String>) {
    let mut buf = [0u8; 4096];
    let mut line: Vec<u8> = Vec::new();
    let mut last_cr = Instant::now() - Duration::from_secs(1);
    let clean = |l: &[u8]| String::from_utf8_lossy(l).chars().filter(|c| !c.is_control() || *c == '\t').collect::<String>().trim().to_string();
    // (escape sequences: `ESC [ ... letter` taken out first)
    let strip = |l: &[u8]| -> Vec<u8> {
        let mut o = Vec::with_capacity(l.len()); let mut i = 0;
        while i < l.len() { if l[i] == 0x1b { i += 1; if i < l.len() && l[i] == b'[' { i += 1; while i < l.len() && !(0x40..=0x7e).contains(&l[i]) { i += 1; } } i += 1; continue; } o.push(l[i]); i += 1; }
        o
    };
    loop {
        let n = match r.read(&mut buf) { Ok(0) | Err(_) => break, Ok(n) => n };
        for &b in &buf[..n] {
            match b {
                b'\n' => { let s = clean(&strip(&line)); line.clear(); if !s.is_empty() && tx.send(s).is_err() { return; } }
                b'\r' => { let s = clean(&strip(&line)); line.clear(); if !s.is_empty() && last_cr.elapsed() >= Duration::from_millis(400) { last_cr = Instant::now(); if tx.send(s).is_err() { return; } } }
                _ => { if line.len() < 4000 { line.push(b); } }
            }
        }
    }
    let s = clean(&strip(&line));
    if !s.is_empty() { let _ = tx.send(s); }
}

/// runs the job's program in a thread, sending its events; returns at once. `env_clear` is not used here (flatpak
/// needs the user's environment); the Debian side's clean environment is the helper's own doing.
pub fn spawn(job: &Job, helper: &Path, tx: Sink) -> Result<Control, String> {
    let (prog, a) = argv(job, helper)?;
    let (id, source) = (job.id, job.source);
    let mut cmd = Command::new(&prog);
    cmd.args(&a).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if source == Source::Flatpak { cmd.env("LC_ALL", "C").env("LANG", "C"); }
    let mut child = cmd.spawn().map_err(|e| format!("{prog}: {e}"))?;
    let ctl = Control::default();
    *ctl.pid.lock().unwrap_or_else(|e| e.into_inner()) = Some(child.id());
    tx(Event::Started(id));
    std::thread::spawn(move || {
        let (ltx, lrx) = std::sync::mpsc::channel::<String>();
        let mut readers = Vec::new();
        if let Some(o) = child.stdout.take() { let t = ltx.clone(); readers.push(std::thread::spawn(move || lines(o, t))); }
        if let Some(e) = child.stderr.take() { let t = ltx.clone(); readers.push(std::thread::spawn(move || lines(e, t))); }
        drop(ltx);
        let mut tail: Vec<String> = Vec::new();
        while let Ok(l) = lrx.recv() {
            match parse_progress(source, &l) { Some((p, t)) => tx(Event::Progress(id, p, t)), None => tx(Event::Line(id, l.clone())) }
            tail.push(l);
            if tail.len() > 80 { tail.remove(0); }
        }
        for r in readers { let _ = r.join(); }
        let code = child.wait().map(|s| s.code().unwrap_or(if s.success() { 0 } else { 130 })).unwrap_or(-1);
        let res = match classify(source, code, &tail) { None => Ok(()), Some(e) => Err(e) };
        tx(Event::Finished(id, res));
    });
    Ok(ctl)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(kind: Kind, source: Source, target: &[&str]) -> Job { Job { id: 1, kind, source, target: target.iter().map(|s| s.to_string()).collect(), label: "x".into(), state: State::Queued, percent: None, line: String::new(), error: None } }
    fn h() -> &'static Path { Path::new(HELPER) }
    fn s(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }

    #[test]
    fn the_debian_command_lines() {
        assert_eq!(argv(&job(Kind::Install, Source::Deb, &["gimp"]), h()).unwrap(), (PKEXEC.to_string(), s(&[HELPER, "install", "gimp"])));
        assert_eq!(argv(&job(Kind::Remove, Source::Deb, &["gimp", "vlc"]), h()).unwrap().1, s(&[HELPER, "remove", "gimp", "vlc"]));
        assert_eq!(argv(&job(Kind::Update, Source::Deb, &["gimp"]), h()).unwrap().1, s(&[HELPER, "upgrade", "gimp"]));
        assert_eq!(argv(&job(Kind::UpdateAll, Source::Deb, &[]), h()).unwrap().1, s(&[HELPER, "upgrade"]));
        assert_eq!(argv(&job(Kind::Check, Source::Deb, &[]), h()).unwrap().1, s(&[HELPER, "update"]));
    }

    #[test]
    fn the_flatpak_command_lines_are_per_user_with_a_double_dash() {
        let (p, a) = argv(&job(Kind::Install, Source::Flatpak, &["org.gimp.GIMP"]), h()).unwrap();
        assert_eq!(p, "flatpak");
        assert_eq!(a, s(&["install", "--user", "--noninteractive", "-y", "flathub", "--", "org.gimp.GIMP"]));
        assert_eq!(argv(&job(Kind::Remove, Source::Flatpak, &["org.gimp.GIMP"]), h()).unwrap().1, s(&["uninstall", "--user", "--noninteractive", "-y", "--", "org.gimp.GIMP"]));
        assert_eq!(argv(&job(Kind::Update, Source::Flatpak, &["org.gimp.GIMP"]), h()).unwrap().1, s(&["update", "--user", "--noninteractive", "-y", "--", "org.gimp.GIMP"]));
        assert_eq!(argv(&job(Kind::UpdateAll, Source::Flatpak, &[]), h()).unwrap().1, s(&["update", "--user", "--noninteractive", "-y"]));
        for k in [Kind::Install, Kind::Remove, Kind::Update, Kind::UpdateAll] {
            let a = argv(&job(k, Source::Flatpak, &if k == Kind::UpdateAll { vec![] } else { vec!["org.gimp.GIMP"] }), h()).unwrap().1;
            assert!(a.contains(&"--user".to_string()), "never the system installation: {a:?}");
            assert!(!a.iter().any(|x| x == "--delete-data" || x == "--system"));
        }
    }

    #[test]
    fn bad_names_build_nothing() {
        for bad in ["-y", "--system", "gimp;id", "a b", "../x", "x\n"] {
            assert!(argv(&job(Kind::Install, Source::Flatpak, &[bad]), h()).is_err(), "{bad}");
            assert!(argv(&job(Kind::Install, Source::Deb, &[bad]), h()).is_err(), "{bad}");
        }
        assert!(argv(&job(Kind::Install, Source::Flatpak, &["org.a.B", "org.c.D"]), h()).is_err());
        assert!(argv(&job(Kind::Install, Source::Deb, &[]), h()).is_err());
        assert!(argv(&job(Kind::UpdateAll, Source::Deb, &["gimp"]), h()).is_err());
        assert!(argv(&job(Kind::Check, Source::Flatpak, &[]), h()).is_err());
    }

    #[test]
    fn forge_progress() {
        use Source::Deb;
        assert_eq!(parse_progress(Deb, "Downloading 3/8  12.3/45.6 MB  4.5 MB/s  libgimp-3.0-0"), Some((Some(13), "Downloading libgimp-3.0-0".into())));
        assert_eq!(parse_progress(Deb, "Get: gimp").unwrap(), (None, "Downloading gimp".into()));
        assert_eq!(parse_progress(Deb, "Downloaded 33.1 MB in 7 s (4.7 MB/s).").unwrap().0, Some(50));
        assert_eq!(parse_progress(Deb, "[1/4] unpacking gimp-data 3.0.4-3"), Some((Some(50), "unpacking gimp-data 3.0.4-3".into())));
        assert_eq!(parse_progress(Deb, "[4/4] unpacking gimp 3.0.4-3").unwrap().0, Some(83));
        assert_eq!(parse_progress(Deb, "configuring 4 package(s)...").unwrap().0, Some(95));
        assert_eq!(parse_progress(Deb, "4 installed, 0 upgraded, 0 removed in 12 s.").unwrap().0, Some(100));
        assert_eq!(parse_progress(Deb, "parallax-store-helper: running forge --yes install -- gimp"), None);
        assert_eq!(parse_progress(Deb, ""), None);
        assert_eq!(parse_progress(Deb, "[0/0] x"), None);
    }

    #[test]
    fn flatpak_progress() {
        use Source::Flatpak;
        assert_eq!(parse_progress(Flatpak, "Installing… ████████▒▒▒▒ 45%").unwrap(), (Some(45), "Installing… 45%".into()));
        assert_eq!(parse_progress(Flatpak, "Installing 2/3… [####    ] 50%  3.2 MB/s").unwrap().0, Some(50), "step 2 of 3 at half: a third plus half a third");
        assert_eq!(parse_progress(Flatpak, "Looking for matches…"), None);
        assert_eq!(parse_progress(Flatpak, "Updating 1/1…  100%").unwrap().0, Some(100));
        assert_eq!(parse_progress(Flatpak, "Downloading 250% weird"), None, "not a percentage");
        assert_eq!(percent_in("a 7% then 12%"), Some(12));
        assert_eq!(percent_in("no percent"), None);
    }

    fn t(l: &[&str]) -> Vec<String> { s(l) }

    #[test]
    fn errors_are_told_apart() {
        use Source::*;
        assert_eq!(classify(Deb, 0, &[]), None);
        assert_eq!(classify(Deb, 126, &[]).unwrap().kind, ErrorKind::AuthDismissed);
        assert_eq!(classify(Deb, 127, &[]).unwrap().kind, ErrorKind::NotAuthorised);
        let r = classify(Deb, 3, &t(&["parallax-store-helper: refused: it would remove parallax, which the Store never removes"])).unwrap();
        assert_eq!((r.kind, r.text.as_str()), (ErrorKind::Refused, "it would remove parallax, which the Store never removes"));
        assert_eq!(classify(Deb, 5, &[]).unwrap().kind, ErrorKind::Busy);
        assert_eq!(classify(Deb, 4, &t(&["forge: another forge is running (lock /run/forge.lock)"])).unwrap().kind, ErrorKind::Busy);
        assert_eq!(classify(Deb, 4, &t(&["forge: no package called gimp"])).unwrap().kind, ErrorKind::NotFound);
        assert_eq!(classify(Deb, 4, &t(&["forge: downloading x: Could not resolve host"])).unwrap().kind, ErrorKind::Network);
        assert_eq!(classify(Deb, 4, &t(&["forge: not enough free space on /usr"])).unwrap().kind, ErrorKind::DiskFull);
        assert_eq!(classify(Deb, 4, &t(&["dpkg: error", "run forge fix"])).unwrap().kind, ErrorKind::Broken);
        let o = classify(Flatpak, 1, &t(&["error: Something odd happened"])).unwrap();
        assert_eq!((o.kind, o.text.as_str()), (ErrorKind::Other, "error: Something odd happened"));
        assert_eq!(classify(Flatpak, 1, &t(&["error: Unable to load summary from remote flathub: Connection timed out"])).unwrap().kind, ErrorKind::Network);
        assert_eq!(classify(Flatpak, 1, &t(&["error: Remote \"flathub\" not found"])).unwrap().kind, ErrorKind::NoFlathub);
        assert_eq!(classify(Flatpak, 1, &t(&["error: No remote refs found for 'x'"])).unwrap().kind, ErrorKind::NotFound);
        // (126 means something else for flatpak: only pkexec's own statuses are read as authorisation)
        assert_eq!(classify(Flatpak, 126, &[]).unwrap().kind, ErrorKind::Other);
        assert!(classify(Deb, 4, &t(&[&"x".repeat(500)])).unwrap().text.chars().count() <= 201);
    }

    #[test]
    fn every_error_has_words() {
        for k in [ErrorKind::AuthDismissed, ErrorKind::NotAuthorised, ErrorKind::Refused, ErrorKind::Busy, ErrorKind::Network, ErrorKind::DiskFull, ErrorKind::NotFound, ErrorKind::Broken, ErrorKind::NoFlathub, ErrorKind::Other] {
            assert!(!error_words(k).is_empty());
        }
    }

    #[test]
    fn the_queue_runs_one_job_a_source_at_a_time() {
        let mut q = Queue::default();
        let a = q.enqueue(Kind::Install, Source::Deb, vec!["gimp".into()], "GIMP").unwrap();
        let b = q.enqueue(Kind::Install, Source::Deb, vec!["vlc".into()], "VLC").unwrap();
        let c = q.enqueue(Kind::Install, Source::Flatpak, vec!["org.a.B".into()], "AB").unwrap();
        assert_eq!(q.ready(), vec![a, c], "one Debian job, one Flatpak job");
        assert!(q.mark_started(a) && q.mark_started(c));
        assert!(!q.mark_started(a), "a job starts once");
        assert_eq!(q.get(a).unwrap().state, State::Authorising);
        assert_eq!(q.get(c).unwrap().state, State::Running);
        assert!(q.ready().is_empty(), "b waits for a");
        assert!(q.apply(&Event::Line(a, "parallax-store-helper: running forge --yes install -- gimp".into())));
        assert_eq!(q.get(a).unwrap().state, State::Running, "the first word from the helper: the password was given");
        assert!(q.apply(&Event::Progress(a, Some(40), "Downloading".into())));
        assert!(q.apply(&Event::Progress(a, Some(30), "slower".into())));
        assert_eq!(q.get(a).unwrap().percent, Some(40), "a bar never goes back");
        assert!(q.apply(&Event::Finished(a, Ok(()))));
        assert_eq!((q.get(a).unwrap().state, q.get(a).unwrap().percent), (State::Done, Some(100)));
        assert_eq!(q.ready(), vec![b]);
        assert!(!q.apply(&Event::Line(a, "late".into())), "nothing after the end");
        assert!(!q.apply(&Event::Finished(a, Ok(()))));
    }

    #[test]
    fn failures_and_dismissed_passwords() {
        let mut q = Queue::default();
        let a = q.enqueue(Kind::Remove, Source::Deb, vec!["gimp".into()], "GIMP").unwrap();
        q.mark_started(a);
        q.apply(&Event::Finished(a, Err(JobError { kind: ErrorKind::AuthDismissed, text: String::new() })));
        assert_eq!(q.get(a).unwrap().state, State::Cancelled, "not a failure");
        let b = q.enqueue(Kind::Remove, Source::Deb, vec!["gimp".into()], "GIMP").unwrap();
        q.mark_started(b);
        q.apply(&Event::Finished(b, Err(JobError { kind: ErrorKind::Network, text: String::new() })));
        assert_eq!(q.get(b).unwrap().state, State::Failed);
        assert_eq!(q.active(), 0);
        q.clear_done();
        assert!(q.get(a).is_none() && q.get(b).is_some(), "a failure stays until dismissed");
        q.dismiss(b);
        assert!(q.jobs.is_empty());
    }

    #[test]
    fn nothing_goes_backwards_and_queued_jobs_do_not_get_events() {
        let mut q = Queue::default();
        let a = q.enqueue(Kind::Install, Source::Flatpak, vec!["org.a.B".into()], "AB").unwrap();
        assert!(!q.apply(&Event::Progress(a, Some(10), "x".into())), "not started yet");
        assert!(!q.apply(&Event::Finished(a, Ok(()))));
        assert_eq!(q.get(a).unwrap().state, State::Queued);
        assert!(!q.apply(&Event::Line(99, "x".into())));
    }

    #[test]
    fn duplicates_and_conflicts_are_refused() {
        let mut q = Queue::default();
        q.enqueue(Kind::Install, Source::Flatpak, vec!["org.a.B".into()], "AB").unwrap();
        assert!(q.enqueue(Kind::Install, Source::Flatpak, vec!["org.a.B".into()], "AB").is_err());
        assert!(q.enqueue(Kind::Remove, Source::Flatpak, vec!["org.a.B".into()], "AB").is_err(), "not installed and removed together");
        assert!(q.enqueue(Kind::Install, Source::Deb, vec!["org.a.B".into()], "x").is_err(), "a Flatpak id is no package name");
        assert!(q.enqueue(Kind::Install, Source::Deb, vec!["gimp".into()], "GIMP").is_ok());
        assert!(q.working_on(Source::Flatpak, "org.a.B").is_some());
    }

    #[test]
    fn cancelling() {
        let mut q = Queue::default();
        let a = q.enqueue(Kind::Install, Source::Deb, vec!["gimp".into()], "GIMP").unwrap();
        let b = q.enqueue(Kind::Install, Source::Deb, vec!["vlc".into()], "VLC").unwrap();
        let c = q.enqueue(Kind::Install, Source::Flatpak, vec!["org.a.B".into()], "AB").unwrap();
        q.mark_started(a);
        q.mark_started(c);
        assert_eq!(q.cancel(b), Cancel::Dropped);
        assert_eq!(q.get(b).unwrap().state, State::Cancelled);
        assert_eq!(q.cancel(a), Cancel::Nothing, "a Debian job that has started is not stopped");
        assert_eq!(q.cancel(c), Cancel::Signal, "a Flatpak one is told to stop");
        q.mark_cancelling(c);
        q.apply(&Event::Finished(c, Err(JobError { kind: ErrorKind::Other, text: "interrupted".into() })));
        assert_eq!(q.get(c).unwrap().state, State::Cancelled);
        assert_eq!(q.cancel(99), Cancel::Nothing);
    }

    #[test]
    fn a_real_program_is_run_and_its_lines_become_events() {
        // (sh stands in for flatpak: the same plumbing, a made-up job)
        let (ltx, lrx) = std::sync::mpsc::channel::<String>();
        let mut c = Command::new("sh");
        c.args(["-c", "printf 'Installing 1/2… 10%%\\r'; sleep 0.5; printf 'Installing 1/2… 60%%\\n'; echo plain; echo oops >&2; exit 1"]).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut ch = c.spawn().unwrap();
        let (o, e) = (ch.stdout.take().unwrap(), ch.stderr.take().unwrap());
        let t1 = { let t = ltx.clone(); std::thread::spawn(move || lines(o, t)) };
        let t2 = { let t = ltx.clone(); std::thread::spawn(move || lines(e, t)) };
        drop(ltx);
        let got: Vec<String> = lrx.iter().collect();
        t1.join().unwrap(); t2.join().unwrap();
        assert_eq!(ch.wait().unwrap().code(), Some(1));
        assert!(got.iter().any(|l| l.contains("10%")) && got.iter().any(|l| l.contains("60%")) && got.contains(&"plain".to_string()) && got.contains(&"oops".to_string()), "{got:?}");
    }
}
