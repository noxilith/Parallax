//! The root helper of the Parallax Store (docs/STORE.md section 8).
//!
//! Run by `pkexec` (polkit action `org.parallax.store.run`):
//!
//! ```text
//! parallax-store-helper install  <name>...
//! parallax-store-helper remove   <name>...
//! parallax-store-helper upgrade  [<name>...]
//! parallax-store-helper update
//! ```
//!
//! It trusts nothing it is given: the verb is one of those four exactly, no argument may be an option,
//! every name is a plain Debian package name (`names.rs`), the program is `/usr/bin/forge` by absolute
//! path, the environment it passes on is built here and not copied, nothing goes through a shell, and a
//! removal that would take a protected package (or too many) is refused after forge's own dry run says
//! what it would do. Each request and its result are written to the journal.

pub mod names;
pub mod plan;
pub mod policy;

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb { Install, Remove, Upgrade, Update }

impl Verb {
    pub fn word(self) -> &'static str { match self { Verb::Install => "install", Verb::Remove => "remove", Verb::Upgrade => "upgrade", Verb::Update => "update" } }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request { pub verb: Verb, pub names: Vec<String> }

/// how a run ended; `code()` is the process's exit status (docs/STORE.md section 8.2)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    Done,
    /// bad verb or arguments: nothing was run
    Usage(String),
    /// refused by policy: protected, too many, not installed
    Policy(String),
    /// forge ran and failed (its status)
    ForgeFailed(i32),
    /// another forge or dpkg is running
    Busy,
    /// forge could not be started
    Start(String),
}

impl Exit {
    pub fn code(&self) -> i32 {
        match self { Exit::Done => 0, Exit::Usage(_) => 2, Exit::Policy(_) => 3, Exit::ForgeFailed(_) => 4, Exit::Busy => 5, Exit::Start(_) => 6 }
    }
}

/// the programs it runs and where (the real ones, unless a test says otherwise: only the library's
/// callers can change them, never the environment or the arguments)
#[derive(Debug, Clone)]
pub struct Env { pub forge: PathBuf, pub dpkg_query: PathBuf, pub journal: Option<PathBuf> }

impl Default for Env {
    fn default() -> Env { Env { forge: "/usr/bin/forge".into(), dpkg_query: "/usr/bin/dpkg-query".into(), journal: Some("/dev/log".into()) } }
}

/// the arguments after the program's name
pub fn parse_args(args: &[String]) -> Result<Request, String> {
    let Some(verb) = args.first() else { return Err("usage: parallax-store-helper install|remove|upgrade|update [package...]".into()) };
    let verb = match verb.as_str() { "install" => Verb::Install, "remove" => Verb::Remove, "upgrade" => Verb::Upgrade, "update" => Verb::Update, v => return Err(format!("unknown verb: {}", v.escape_default())) };
    let names: Vec<String> = args[1..].to_vec();
    match verb {
        Verb::Update => { if !names.is_empty() { return Err("update takes no package names".into()); } }
        Verb::Upgrade => { if !names.is_empty() { names::deb_names(&names).map_err(|e| e.to_string())?; } }
        Verb::Install | Verb::Remove => names::deb_names(&names).map_err(|e| e.to_string())?,
    }
    Ok(Request { verb, names })
}

/// strips terminal escape sequences (`ESC [ ... letter`) and control characters other than a tab
pub fn clean_line(raw: &[u8]) -> String {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let b = raw[i];
        if b == 0x1b {
            i += 1;
            if i < raw.len() && raw[i] == b'[' {
                i += 1;
                while i < raw.len() && !(0x40..=0x7e).contains(&raw[i]) { i += 1; }
            }
            i += 1;
            continue;
        }
        if b == b'\t' || b >= 0x20 { out.push(b); }
        i += 1;
    }
    String::from_utf8_lossy(&out).trim().to_string()
}

/// reads a stream and sends its lines; a `\r` ends a line too (forge's download meter), but those are
/// let through at most twice a second
fn pump(mut r: impl Read, tx: mpsc::Sender<String>) {
    let mut buf = [0u8; 4096];
    let mut line: Vec<u8> = Vec::new();
    let mut last_cr = Instant::now() - Duration::from_secs(1);
    loop {
        let n = match r.read(&mut buf) { Ok(0) | Err(_) => break, Ok(n) => n };
        for &b in &buf[..n] {
            match b {
                b'\n' => { let s = clean_line(&line); line.clear(); if !s.is_empty() && tx.send(s).is_err() { return; } }
                b'\r' => {
                    let s = clean_line(&line);
                    line.clear();
                    if !s.is_empty() && last_cr.elapsed() >= Duration::from_millis(500) { last_cr = Instant::now(); if tx.send(s).is_err() { return; } }
                }
                _ => { if line.len() < 2000 { line.push(b); } }
            }
        }
    }
    let s = clean_line(&line);
    if !s.is_empty() { let _ = tx.send(s); }
}

fn base_command(program: &PathBuf) -> Command {
    let mut c = Command::new(program);
    c.env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LANG", "C.UTF-8")
        .env("LC_ALL", "C.UTF-8")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .env("HOME", "/root")
        .current_dir("/")
        .stdin(Stdio::null());
    c
}

/// runs a program, calling `say` for each line it prints (stdout and stderr merged as they come);
/// the status, or why it could not start. `tail` keeps the last lines
fn run_lines(mut c: Command, say: &mut dyn FnMut(&str), tail: &mut Vec<String>) -> Result<i32, String> {
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = spawn_retry(&mut c)?;
    let (tx, rx) = mpsc::channel::<String>();
    let mut threads = Vec::new();
    if let Some(o) = child.stdout.take() { let tx = tx.clone(); threads.push(std::thread::spawn(move || pump(o, tx))); }
    if let Some(e) = child.stderr.take() { let tx = tx.clone(); threads.push(std::thread::spawn(move || pump(e, tx))); }
    drop(tx);
    while let Ok(l) = rx.recv() {
        say(&l);
        tail.push(l);
        if tail.len() > 60 { tail.remove(0); }
    }
    for t in threads { let _ = t.join(); }
    let st = child.wait().map_err(|e| e.to_string())?;
    Ok(st.code().unwrap_or(-1))
}

/// starts a program; "text file busy" (a program written a moment ago, a fork elsewhere in this process
/// still holding it) is tried again a few times
fn spawn_retry(c: &mut Command) -> Result<std::process::Child, String> {
    let mut tries = 0;
    loop {
        match c.spawn() {
            Ok(ch) => return Ok(ch),
            Err(e) if e.raw_os_error() == Some(26) && tries < 20 => { tries += 1; std::thread::sleep(Duration::from_millis(25)); }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// a program's stdout when it succeeded
fn capture(mut c: Command) -> Result<(i32, String), String> {
    c.stdout(Stdio::piped()).stderr(Stdio::null());
    let child = spawn_retry(&mut c)?;
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    Ok((o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).to_string()))
}

/// forge's plan for these arguments (a dry run); None when forge failed or its words are not known
fn dry_plan(env: &Env, verb: &str, names: &[String]) -> Result<plan::Plan, Exit> {
    let mut c = base_command(&env.forge);
    c.args(["--dry-run", "--yes", verb, "--"]).args(names);
    let (code, out) = capture(c).map_err(Exit::Start)?;
    if code != 0 { return Err(Exit::Policy(format!("forge could not plan the {verb} (status {code}); nothing was changed"))); }
    plan::parse(&out).ok_or_else(|| Exit::Policy(format!("forge's plan for the {verb} was not understood; nothing was changed")))
}

/// of these installed packages the ones dpkg says are essential or required or important
fn dpkg_protected(env: &Env, names: &[String]) -> Vec<String> {
    if names.is_empty() { return Vec::new(); }
    let mut c = base_command(&env.dpkg_query);
    c.args(["-W", "-f", "${Package}\t${Essential}\t${Priority}\n", "--"]).args(names.iter().map(|n| n.split(':').next().unwrap_or(n)));
    let Ok((_, out)) = capture(c) else { return Vec::new() };
    out.lines().filter_map(|l| {
        let mut f = l.split('\t');
        let (n, e, p) = (f.next()?, f.next().unwrap_or(""), f.next().unwrap_or(""));
        policy::protected_by_dpkg(e, p).then(|| n.to_string())
    }).collect()
}

/// which of these are installed (`ii`)
fn installed_among(env: &Env, names: &[String]) -> Vec<String> {
    let mut c = base_command(&env.dpkg_query);
    c.args(["-W", "-f", "${Package}\t${db:Status-Abbrev}\n", "--"]).args(names);
    let Ok((_, out)) = capture(c) else { return Vec::new() };
    out.lines().filter_map(|l| { let (n, s) = l.split_once('\t')?; s.trim().starts_with("ii").then(|| n.to_string()) }).collect()
}

/// the plan checked: nothing protected goes, nothing beyond the request goes, not too many
fn check_plan(env: &Env, verb: Verb, names: &[String], p: &plan::Plan) -> Result<(), Exit> {
    let gone: Vec<&String> = p.remove.iter().collect();
    if gone.len() > policy::MAX_REMOVALS { return Err(Exit::Policy(format!("it would remove {} packages (the most the Store allows is {}): use forge in a terminal", gone.len(), policy::MAX_REMOVALS))); }
    for n in &gone {
        if policy::protected_name(n) { return Err(Exit::Policy(format!("it would remove {n}, which the Store never removes"))); }
    }
    let all: Vec<String> = gone.iter().map(|s| s.to_string()).collect();
    if let Some(n) = dpkg_protected(env, &all).first() { return Err(Exit::Policy(format!("it would remove {n}, which the system needs"))); }
    match verb {
        Verb::Remove => {
            for n in names { if !p.remove.iter().any(|r| r == n) { return Err(Exit::Policy(format!("{n} is not installed"))); } }
            if !p.install.is_empty() || !p.upgrade.is_empty() { return Err(Exit::Policy("a removal that would also install or upgrade something is not done here".into())); }
        }
        Verb::Install | Verb::Upgrade => {
            // (forge may remove what conflicts with a new package: only what the request itself names
            // may go, and then it is a replacement, so nothing at all is let through)
            if !p.remove.is_empty() { return Err(Exit::Policy(format!("installing would remove {}: use forge in a terminal", p.remove.join(", ")))); }
        }
        Verb::Update => {}
    }
    Ok(())
}

fn journal(env: &Env, priority: u8, text: &str) {
    // (authpriv, 10, times 8, plus the level)
    let Some(path) = &env.journal else { return };
    let msg = format!("<{}>parallax-store-helper[{}]: {}", 80 + priority as u32, std::process::id(), text.replace('\n', " "));
    if let Ok(s) = std::os::unix::net::UnixDatagram::unbound() { let _ = s.send_to(msg.as_bytes(), path); }
}

/// does what was asked (or refuses), telling `say` each line; the way it ended. `who` is only for the log
pub fn run(env: &Env, req: &Request, who: &str, say: &mut dyn FnMut(&str)) -> Exit {
    let what = format!("{} {} (asked by uid {who})", req.verb.word(), req.names.join(" "));
    journal(env, 6, &format!("request: {what}"));
    let out = run_inner(env, req, say);
    match &out {
        Exit::Done => journal(env, 6, &format!("done: {what}")),
        e => journal(env, 3, &format!("{e:?}: {what}")),
    }
    out
}

fn run_inner(env: &Env, req: &Request, say: &mut dyn FnMut(&str)) -> Exit {
    // what is checked before anything is changed
    let args: Vec<String> = match req.verb {
        Verb::Update => vec!["--yes".into(), "update".into(), "--check".into()],
        Verb::Upgrade if req.names.is_empty() => vec!["--yes".into(), "upgrade".into()],
        Verb::Upgrade => {
            let have = installed_among(env, &req.names);
            if let Some(n) = req.names.iter().find(|n| !have.contains(n)) { return Exit::Policy(format!("{n} is not installed, so it cannot be upgraded")); }
            if let Err(e) = dry_plan(env, "install", &req.names).and_then(|p| check_plan(env, req.verb, &req.names, &p).map(|_| p)) { if let Exit::Policy(m) = &e { say(&format!("parallax-store-helper: refused: {m}")); } return e; }
            let mut a: Vec<String> = vec!["--yes".into(), "install".into(), "--".into()];
            a.extend(req.names.iter().cloned());
            a
        }
        Verb::Install | Verb::Remove => {
            let w = req.verb.word();
            if let Err(e) = dry_plan(env, w, &req.names).and_then(|p| check_plan(env, req.verb, &req.names, &p).map(|_| p)) { if let Exit::Policy(m) = &e { say(&format!("parallax-store-helper: refused: {m}")); } return e; }
            let mut a: Vec<String> = vec!["--yes".into(), w.into(), "--".into()];
            a.extend(req.names.iter().cloned());
            a
        }
    };
    say(&format!("parallax-store-helper: running forge {}", args.join(" ")));
    let mut c = base_command(&env.forge);
    c.args(&args);
    let mut tail = Vec::new();
    match run_lines(c, say, &mut tail) {
        Err(e) => Exit::Start(e),
        Ok(0) => { say("parallax-store-helper: done"); Exit::Done }
        Ok(code) => {
            let busy = tail.iter().any(|l| l.contains("another forge is running") || l.contains("another program is installing packages"));
            say(&format!("parallax-store-helper: forge failed with status {code}"));
            if busy { Exit::Busy } else { Exit::ForgeFailed(code) }
        }
    }
}

unsafe extern "C" { fn umask(mask: u32) -> u32; }

/// the process entry: the arguments after the program's name, the way it ends (used by main.rs)
pub fn main_with(args: &[String], env: &Env) -> i32 {
    // (files forge makes are Debian's usual: world-readable)
    unsafe { umask(0o022); }
    let out = |l: &str| { use std::io::Write; let mut o = std::io::stdout().lock(); let _ = writeln!(o, "{l}"); let _ = o.flush(); };
    let req = match parse_args(args) {
        Ok(r) => r,
        Err(m) => { out(&format!("parallax-store-helper: refused: {m}")); journal(env, 4, &format!("refused arguments: {m}")); return 2; }
    };
    // (who pkexec says asked: for the log only, nothing is decided by it)
    let who = std::env::var("PKEXEC_UID").ok().filter(|u| !u.is_empty() && u.len() < 12 && u.bytes().all(|b| b.is_ascii_digit())).unwrap_or_else(|| "unknown".into());
    let mut said = out;
    let e = run(env, &req, &who, &mut said);
    match &e {
        Exit::Done => {}
        Exit::Usage(m) | Exit::Policy(m) | Exit::Start(m) => out(&format!("parallax-store-helper: {m}")),
        Exit::ForgeFailed(c) => out(&format!("parallax-store-helper: forge exit status {c}")),
        Exit::Busy => out("parallax-store-helper: another package manager is running"),
    }
    e.code()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn the_four_verbs() {
        assert_eq!(parse_args(&a(&["install", "gimp"])).unwrap(), Request { verb: Verb::Install, names: a(&["gimp"]) });
        assert_eq!(parse_args(&a(&["remove", "gimp", "vlc"])).unwrap().names.len(), 2);
        assert_eq!(parse_args(&a(&["upgrade"])).unwrap(), Request { verb: Verb::Upgrade, names: vec![] });
        assert_eq!(parse_args(&a(&["upgrade", "gimp"])).unwrap().names, a(&["gimp"]));
        assert_eq!(parse_args(&a(&["update"])).unwrap().verb, Verb::Update);
    }

    #[test]
    fn anything_else_is_refused() {
        for args in [&[][..], &["purge", "gimp"], &["Install", "gimp"], &["install"], &["remove"], &["update", "gimp"], &["install", "-y", "gimp"], &["install", "--purge", "gimp"],
                     &["remove", "--purge", "gimp"], &["install", "gimp", "--release"], &["--version"], &["-h"], &["install", ""], &["install", "gimp;id"], &["install", "gimp vlc"],
                     &["autoremove"], &["full-upgrade"], &["fix"], &["hold", "gimp"], &["install", "/tmp/evil.deb"], &["install", "gimp=1.0"], &["install", "gimp/trixie-backports"],
                     &["install", "gimp:i386"], &["install", "lib*"], &["upgrade", "-y"], &["install", "gimp", "gimp"], &["sh", "-c", "id"], &["install\0", "gimp"]] {
            assert!(parse_args(&a(args)).is_err(), "{args:?}");
        }
    }

    #[test]
    fn lines_are_cleaned() {
        assert_eq!(clean_line(b"\x1b[Kdownloading 45%  "), "downloading 45%");
        assert_eq!(clean_line(b"plain"), "plain");
        assert_eq!(clean_line(b"\x1b[1;31mred\x1b[0m"), "red");
        assert_eq!(clean_line(b"a\x07b"), "ab");
        assert_eq!(clean_line(b"tab\there"), "tab\there");
    }

    #[test]
    fn exit_codes_are_stable() {
        assert_eq!(Exit::Done.code(), 0);
        assert_eq!(Exit::Usage(String::new()).code(), 2);
        assert_eq!(Exit::Policy(String::new()).code(), 3);
        assert_eq!(Exit::ForgeFailed(1).code(), 4);
        assert_eq!(Exit::Busy.code(), 5);
        assert_eq!(Exit::Start(String::new()).code(), 6);
    }
}
