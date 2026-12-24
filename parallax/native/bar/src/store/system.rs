//! What forge and flatpak say about this computer: what is installed, what can be updated, how big things are,
//! what a Flatpak may do. Parsers for their text output (docs/STORE.md section 2) and the calls that fetch it,
//! all through a `Runner` so they run on canned output in the tests.

use std::collections::HashMap;

use super::catalogue::{Inst, Installed};
use super::names;
use super::plan::{self, Plan};
use super::run::{args, Out, Runner};

// ── forge ──

/// `forge list --all`: name -> (candidate version, installed). Foreign-architecture keys (`name:arch`) are left out.
pub fn parse_forge_all(text: &str) -> HashMap<String, (String, bool)> {
    let mut m = HashMap::new();
    for l in text.lines() {
        let l = l.trim_end();
        let (body, installed) = match l.strip_suffix(" [installed]") { Some(b) => (b, true), None => (l, false) };
        let mut f = body.split_whitespace();
        let (Some(name), Some(ver)) = (f.next(), f.next()) else { continue };
        if name.contains(':') || f.next().is_some() { continue; }
        m.insert(name.to_string(), (ver.to_string(), installed));
    }
    m
}

/// `forge list --installed`: name -> installed version and whether it is held
pub fn parse_forge_installed(text: &str) -> HashMap<String, Inst> {
    let mut m = HashMap::new();
    for l in text.lines() {
        let l = l.trim_end();
        let (body, held) = match l.strip_suffix(" [held]") { Some(b) => (b, true), None => (l, false) };
        let mut f = body.split_whitespace();
        let (Some(name), Some(ver)) = (f.next(), f.next()) else { continue };
        if name.contains(':') || f.next().is_some() { continue; }
        m.insert(name.to_string(), Inst { version: ver.to_string(), held, update_to: None });
    }
    m
}

/// `forge list --upgradable`: name -> (installed, new)
pub fn parse_forge_upgradable(text: &str) -> HashMap<String, (String, String)> {
    let mut m = HashMap::new();
    for l in text.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() == 4 && f[2] == "->" && !f[0].contains(':') { m.insert(f[0].to_string(), (f[1].to_string(), f[3].to_string())); }
    }
    m
}

/// what `forge show` tells that the app page uses
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Show {
    pub version: String,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    pub homepage: String,
    pub section: String,
    pub installed: Option<String>,
    pub held: bool,
    pub essential: bool,
}

pub fn parse_forge_show(text: &str) -> Show {
    let mut s = Show::default();
    for l in text.lines() {
        if l.starts_with(' ') { continue; }
        let Some((k, v)) = l.split_once(": ") else { continue };
        let v = v.trim();
        match k {
            "Version" => s.version = v.to_string(),
            "Homepage" => s.homepage = v.to_string(),
            "Section" => s.section = v.to_string(),
            "Essential" => s.essential = v == "yes",
            // forge prints Installed-Size as KiB / 1024 with the label MB, and Download-Size as bytes / 1e6
            "Installed-Size" => s.installed_bytes = parse_mb(v).map_or(0, |x| (x * 1024.0 * 1024.0) as u64),
            "Download-Size" => s.download_bytes = parse_mb(v).map_or(0, |x| (x * 1_000_000.0) as u64),
            "Installed" => {
                let (ver, held) = match v.strip_suffix(" (on hold)") { Some(x) => (x, true), None => (v, false) };
                s.held = held;
                s.installed = if ver == "no" { None } else { Some(ver.to_string()) };
            }
            _ => {}
        }
    }
    s
}

fn parse_mb(v: &str) -> Option<f64> { v.strip_suffix(" MB")?.trim().parse().ok() }

// ── flatpak ──

#[derive(Debug, Clone, PartialEq)]
pub struct FlatpakApp { pub id: String, pub version: String, pub branch: String, pub origin: String, pub installation: String }

/// the first column of a line is an app id (a header line, or a runtime row with a different shape, is skipped
/// by this)
fn fields(l: &str) -> Vec<&str> { l.split('\t').map(str::trim).collect() }

/// `flatpak list --app --columns=application,version,branch,origin,installation`
pub fn parse_flatpak_list(text: &str) -> Vec<FlatpakApp> {
    text.lines().filter_map(|l| {
        let f = fields(l);
        if f.len() < 2 || names::flatpak_id(f[0]).is_err() { return None; }
        let g = |i: usize| f.get(i).copied().unwrap_or("").to_string();
        Some(FlatpakApp { id: f[0].to_string(), version: g(1), branch: g(2), origin: g(3), installation: g(4) })
    }).collect()
}

/// `flatpak remote-ls --user --updates --app --columns=application`: the ids with an update
pub fn parse_flatpak_updates(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| { let id = fields(l).first().copied().unwrap_or(""); names::flatpak_id(id).ok().map(|_| id.to_string()) }).collect()
}

/// a size as flatpak prints it ("112.4 MB", "1.3 GB", "812 bytes", with a plain or a no-break space): decimal units
pub fn parse_size(s: &str) -> Option<u64> {
    let s = s.replace('\u{a0}', " ").replace('\u{202f}', " ");
    let s = s.trim();
    let (num, unit) = s.rsplit_once(' ')?;
    let n: f64 = num.trim().replace(',', ".").parse().ok()?;
    let mul = match unit.trim() { "bytes" | "byte" | "B" => 1.0, "kB" | "KB" | "kb" => 1e3, "MB" => 1e6, "GB" => 1e9, "TB" => 1e12, "KiB" => 1024.0, "MiB" => 1048576.0, "GiB" => 1073741824.0, _ => return None };
    if !(n >= 0.0) || n > 1e9 { return None; }
    Some((n * mul) as u64)
}

/// `flatpak remote-ls --user --app --columns=application,download-size,installed-size flathub`: id -> (download, installed)
pub fn parse_flatpak_sizes(text: &str) -> HashMap<String, (u64, u64)> {
    text.lines().filter_map(|l| {
        let f = fields(l);
        if f.len() < 3 || names::flatpak_id(f[0]).is_err() { return None; }
        Some((f[0].to_string(), (parse_size(f[1])?, parse_size(f[2])?)))
    }).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Perm { pub text: String, pub broad: bool }

/// what the app's metadata lets it do, in words (English; the window translates), the broad ones marked
pub fn parse_flatpak_permissions(meta: &str) -> Vec<Perm> {
    let mut sect = String::new();
    let mut out: Vec<Perm> = Vec::new();
    let mut add = |text: &str, broad: bool| { if !out.iter().any(|p| p.text == text) { out.push(Perm { text: text.to_string(), broad }); } };
    let mut sockets: Vec<String> = Vec::new();
    for l in meta.lines() {
        let l = l.trim();
        if l.starts_with('[') && l.ends_with(']') { sect = l[1..l.len() - 1].to_string(); continue; }
        let Some((k, v)) = l.split_once('=') else { continue };
        let items: Vec<&str> = v.split(';').map(str::trim).filter(|x| !x.is_empty()).collect();
        match (sect.as_str(), k) {
            ("Context", "shared") => { for i in &items { match *i { "network" => add("Network access", false), "ipc" => add("Shares memory with other programs on the display", false), _ => {} } } }
            ("Context", "sockets") => sockets = items.iter().map(|s| s.to_string()).collect(),
            ("Context", "devices") => {
                for i in &items { match *i {
                    "all" => add("Every device (cameras, disks, USB...)", true), "dri" => add("Graphics acceleration", false), "kvm" => add("Virtual machine acceleration", false),
                    "shm" => add("Shared memory", false), "input" => add("Game controllers and input devices", false), _ => {} } }
            }
            ("Context", "filesystems") => {
                for raw in &items {
                    if raw.starts_with('!') { continue; }
                    let (path, mode) = raw.split_once(':').unwrap_or((raw, "rw"));
                    let ro = mode == "ro";
                    match path {
                        "host" | "host-os" => add("All your files", true),
                        "host-etc" => add("System settings (/etc)", true),
                        "home" => add(if ro { "Your home folder (read only)" } else { "Your home folder" }, true),
                        "xdg-download" => add("Your Downloads folder", false), "xdg-documents" => add("Your Documents folder", false),
                        "xdg-pictures" => add("Your Pictures folder", false), "xdg-music" => add("Your Music folder", false), "xdg-videos" => add("Your Videos folder", false),
                        "xdg-desktop" => add("Your Desktop folder", false), "xdg-public-share" => add("Your Public folder", false), "xdg-templates" => add("Your Templates folder", false),
                        p if p.starts_with("xdg-") || p.starts_with('~') || p.starts_with('/') => add("Some other folders", false),
                        _ => {}
                    }
                }
            }
            ("Context", "features") => { for i in &items { match *i { "devel" => add("Can use developer features (debuggers)", true), "bluetooth" => add("Bluetooth", false), "canbus" => add("CAN bus", false), _ => {} } } }
            ("Session Bus Policy", name) => {
                match v.trim() {
                    "own" => add("Appears on your session bus under its own name", false),
                    "talk" if name == "org.freedesktop.Flatpak" => add("Can start programs outside its sandbox", true),
                    "talk" if name == "*" => add("Can talk to every program on your session bus", true),
                    "talk" => add("Talks to other programs on your session bus", false),
                    _ => {}
                }
            }
            ("System Bus Policy", _) => { if matches!(v.trim(), "talk" | "own") { add("Talks to system services", false); } }
            _ => {}
        }
    }
    for s in &sockets {
        match s.as_str() {
            "wayland" => add("Shows windows with Wayland", false),
            "x11" => { if !sockets.iter().any(|x| x == "fallback-x11") { add("Shows windows with X11 (can watch other X11 windows)", true) } else { add("Falls back to X11 when there is no Wayland", false) } }
            "fallback-x11" => { if !sockets.iter().any(|x| x == "x11") { add("Falls back to X11 when there is no Wayland", false); } }
            "pulseaudio" => add("Plays and records sound", false),
            "ssh-auth" => add("Can use your SSH keys", true),
            "gpg-agent" => add("Can use your GPG keys", true),
            "session-bus" => add("Full access to your session bus", true),
            "system-bus" => add("Full access to the system bus", true),
            "cups" => add("Printing", false), "pcsc" => add("Smart cards", false), "inherit-wayland-socket" => {}
            _ => {}
        }
    }
    out
}

// ── the calls ──

pub struct Sys<'a> { pub r: &'a dyn Runner }

fn okout(o: Result<Out, String>, what: &str) -> Result<String, String> {
    let o = o?;
    if o.ok() { Ok(o.stdout) } else { Err(format!("{what} failed: {}", o.stderr.lines().chain(o.stdout.lines()).rev().find(|l| !l.trim().is_empty()).unwrap_or("no reason given").trim())) }
}

impl Sys<'_> {
    pub fn forge_all(&self) -> Result<HashMap<String, (String, bool)>, String> { Ok(parse_forge_all(&okout(self.r.run("forge", &args(&["list", "--all"])), "forge list")?)) }
    pub fn forge_installed(&self) -> Result<HashMap<String, Inst>, String> { Ok(parse_forge_installed(&okout(self.r.run("forge", &args(&["list", "--installed"])), "forge list")?)) }
    pub fn forge_upgradable(&self) -> Result<HashMap<String, (String, String)>, String> { Ok(parse_forge_upgradable(&okout(self.r.run("forge", &args(&["list", "--upgradable"])), "forge list")?)) }

    pub fn forge_show(&self, pkg: &str) -> Result<Show, String> {
        names::deb_name(pkg).map_err(|e| e.to_string())?;
        Ok(parse_forge_show(&okout(self.r.run("forge", &args(&["show", "--", pkg])), "forge show")?))
    }

    /// what forge would do for `install` or `remove` of these (a dry run: no root, nothing changes)
    pub fn forge_plan(&self, verb: &str, pkgs: &[String]) -> Result<Plan, String> {
        if !matches!(verb, "install" | "remove") { return Err("not a plan verb".into()); }
        names::deb_names(pkgs).map_err(|e| e.to_string())?;
        let mut a = args(&["--dry-run", "--yes", verb, "--"]);
        a.extend(pkgs.iter().cloned());
        let out = okout(self.r.run("forge", &a), "forge")?;
        plan::parse(&out).ok_or_else(|| "forge's plan was not understood".to_string())
    }

    pub fn flatpak_installed(&self) -> Result<Vec<FlatpakApp>, String> {
        Ok(parse_flatpak_list(&okout(self.r.run("flatpak", &args(&["list", "--app", "--columns=application,version,branch,origin,installation"])), "flatpak list")?))
    }
    pub fn flatpak_updates(&self) -> Result<Vec<String>, String> {
        Ok(parse_flatpak_updates(&okout(self.r.run("flatpak", &args(&["remote-ls", "--user", "--updates", "--app", "--columns=application", "flathub"])), "flatpak remote-ls")?))
    }
    pub fn flatpak_sizes(&self) -> Result<HashMap<String, (u64, u64)>, String> {
        Ok(parse_flatpak_sizes(&okout(self.r.run("flatpak", &args(&["remote-ls", "--user", "--app", "--columns=application,download-size,installed-size", "flathub"])), "flatpak remote-ls")?))
    }
    pub fn flatpak_permissions(&self, id: &str) -> Result<Vec<Perm>, String> {
        names::flatpak_id(id).map_err(|e| e.to_string())?;
        Ok(parse_flatpak_permissions(&okout(self.r.run("flatpak", &args(&["remote-info", "--user", "--show-metadata", "flathub", "--", id])), "flatpak remote-info")?))
    }
    pub fn has_flathub(&self) -> bool {
        self.r.run("flatpak", &args(&["remotes", "--user", "--columns=name"])).ok().filter(|o| o.ok()).is_some_and(|o| o.stdout.lines().any(|l| l.trim() == "flathub"))
    }
    pub fn flatpak_present(&self) -> bool { self.r.run("flatpak", &args(&["--version"])).is_ok_and(|o| o.ok()) }
    pub fn forge_present(&self) -> bool { self.r.run("forge", &args(&["--version"])).is_ok_and(|o| o.ok()) }

    /// everything installed and every update waiting, from both sources (a source that fails to answer is left out
    /// and named in the second part)
    pub fn installed_state(&self, deb_on: bool, flatpak_on: bool, online: bool) -> (Installed, Vec<String>) {
        let mut st = Installed::default();
        let mut problems = Vec::new();
        if deb_on {
            match self.forge_installed() { Ok(m) => st.deb = m, Err(e) => problems.push(e) }
            match self.forge_upgradable() { Ok(up) => { for (n, (_, new)) in up { if let Some(i) = st.deb.get_mut(&n) { i.update_to = Some(new); } } } Err(e) => problems.push(e) }
        }
        if flatpak_on {
            match self.flatpak_installed() {
                Ok(l) => { for a in l.into_iter().filter(|a| a.installation == "user" || a.installation.is_empty()) { st.flatpak.insert(a.id, Inst { version: a.version, held: false, update_to: None }); } }
                Err(e) => problems.push(e),
            }
            // (the updates only matter for what is installed: asked of the user installation)
            if online && !st.flatpak.is_empty() {
                match self.flatpak_updates() { Ok(ids) => { for id in ids { if let Some(i) = st.flatpak.get_mut(&id) { i.update_to = Some("newer".into()); } } } Err(e) => problems.push(e) }
            }
        }
        (st, problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::run::Fake;

    const ALL: &str = include_str!("../../testdata/store/forge-list-all.txt");
    const INST: &str = include_str!("../../testdata/store/forge-list-installed.txt");
    const UP: &str = include_str!("../../testdata/store/forge-list-upgradable.txt");
    const SHOW: &str = include_str!("../../testdata/store/forge-show.txt");
    const PLAN: &str = include_str!("../../testdata/store/forge-plan-remove.txt");
    const FPLIST: &str = include_str!("../../testdata/store/flatpak-list.txt");
    const SIZES: &str = include_str!("../../testdata/store/flatpak-remote-ls-sizes.txt");
    const META: &str = include_str!("../../testdata/store/flatpak-metadata.txt");

    #[test]
    fn forge_lists() {
        let all = parse_forge_all(ALL);
        assert_eq!(all["gimp"], ("3.0.4-3".to_string(), true));
        assert_eq!(all["hello"], ("2.10-3".to_string(), false));
        assert!(!all.contains_key("wine32:i386") && !all.contains_key("wine32"), "foreign architectures are left out");
        assert_eq!(all.len(), 8);
        let inst = parse_forge_installed(INST);
        assert_eq!(inst["gimp"].version, "3.0.4-3");
        assert!(inst["linux-image-amd64"].held && !inst["gimp"].held);
        assert!(!inst.contains_key("wine32:i386"));
        let up = parse_forge_upgradable(UP);
        assert_eq!(up["vlc"], ("3.0.21-2".to_string(), "3.0.21-3".to_string()));
        assert_eq!(up.len(), 3);
    }

    #[test]
    fn forge_lists_survive_rubbish() {
        assert!(parse_forge_all("").is_empty());
        assert!(parse_forge_all("single\na b c d\n").is_empty());
        assert!(parse_forge_upgradable("a b c").is_empty());
        assert!(parse_forge_installed("\n\n  \n").is_empty());
    }

    #[test]
    fn forge_show() {
        let s = parse_forge_show(SHOW);
        assert_eq!(s.version, "3.0.4-3");
        assert_eq!(s.download_bytes, 11_200_000);
        assert_eq!(s.installed_bytes, (38.4 * 1024.0 * 1024.0) as u64);
        assert_eq!(s.homepage, "https://www.gimp.org/");
        assert_eq!(s.section, "graphics");
        assert_eq!(s.installed, None);
        assert!(!s.essential && !s.held);
        let s = parse_forge_show("Package: x\nInstalled: 1.0-2 (on hold)\nEssential: yes\n");
        assert_eq!((s.installed.as_deref(), s.held, s.essential), (Some("1.0-2"), true, true));
        assert_eq!(parse_forge_show("garbage").version, "");
    }

    #[test]
    fn the_removal_plan_of_a_fixture() {
        let p = plan::parse(PLAN).unwrap();
        assert_eq!(p.remove, ["gimp", "libgimp-3.0-0", "gimp-data"]);
    }

    #[test]
    fn flatpak_lists_and_sizes() {
        let l = parse_flatpak_list(FPLIST);
        assert_eq!(l.len(), 3, "a runtime row is a row too; the filter on installation is the caller's");
        assert_eq!(l[0], FlatpakApp { id: "org.mozilla.firefox".into(), version: "150.0.1".into(), branch: "stable".into(), origin: "flathub".into(), installation: "user".into() });
        // (a header line is not an app)
        assert!(parse_flatpak_list("Application ID\tVersion\tBranch\nfoo bar\tx\n").is_empty());
        let s = parse_flatpak_sizes(SIZES);
        assert_eq!(s["org.gimp.GIMP"], (112_400_000, 357_000_000));
        assert_eq!(s["io.github.some.Tiny"], (812, 1200));
        assert_eq!(s["com.example.Huge"], (1_300_000_000, 4_200_000_000));
        assert_eq!(parse_flatpak_updates("org.a.B\nnot an id\n\norg.c.D\textra\n"), ["org.a.B", "org.c.D"]);
    }

    #[test]
    fn sizes() {
        assert_eq!(parse_size("12.3 MB"), Some(12_300_000));
        assert_eq!(parse_size("12,3\u{a0}MB"), Some(12_300_000));
        assert_eq!(parse_size("1 bytes"), Some(1));
        assert_eq!(parse_size("2 GiB"), Some(2_147_483_648));
        assert_eq!(parse_size("fast"), None);
        assert_eq!(parse_size("-3 MB"), None);
        assert_eq!(parse_size("12.3"), None);
        assert_eq!(parse_size("1e300 MB"), None);
    }

    #[test]
    fn permissions_in_words() {
        let p = parse_flatpak_permissions(META);
        let has = |t: &str| p.iter().find(|x| x.text == t);
        assert_eq!(has("Network access").map(|x| x.broad), Some(false));
        assert_eq!(has("Shows windows with Wayland").map(|x| x.broad), Some(false));
        assert_eq!(has("Falls back to X11 when there is no Wayland").map(|x| x.broad), Some(false));
        assert!(has("Shows windows with X11 (can watch other X11 windows)").is_none(), "fallback-x11 means x11 is only a fallback");
        assert_eq!(has("Can use your SSH keys").map(|x| x.broad), Some(true));
        assert_eq!(has("Graphics acceleration").map(|x| x.broad), Some(false));
        assert_eq!(has("Your Pictures folder").map(|x| x.broad), Some(false));
        assert_eq!(has("Some other folders").map(|x| x.broad), Some(false));
        assert_eq!(has("System settings (/etc)").map(|x| x.broad), Some(true));
        assert!(has("Your home folder").is_none(), "!home takes it away");
        assert_eq!(has("Can start programs outside its sandbox").map(|x| x.broad), Some(true));
        assert_eq!(has("Can use developer features (debuggers)").map(|x| x.broad), Some(true));
        assert_eq!(has("Appears on your session bus under its own name").map(|x| x.broad), Some(false));
        let full = parse_flatpak_permissions("[Context]\nfilesystems=host;home:ro;\nsockets=x11;session-bus;\ndevices=all;\n");
        assert!(full.iter().all(|x| x.broad), "{full:?}");
        assert_eq!(full.len(), 5);
        assert!(parse_flatpak_permissions("").is_empty());
    }

    fn fake(out: &'static str) -> Fake<impl Fn(&str, &[String]) -> Result<Out, String>> {
        Fake(move |prog: &str, a: &[String]| {
            let joined = format!("{prog} {}", a.join(" "));
            let text = match joined.as_str() {
                "forge list --installed" => INST,
                "forge list --upgradable" => UP,
                "forge list --all" => ALL,
                "forge show -- gimp" => SHOW,
                "forge --dry-run --yes remove -- gimp" => PLAN,
                "flatpak list --app --columns=application,version,branch,origin,installation" => FPLIST,
                "flatpak remote-ls --user --updates --app --columns=application flathub" => "org.mozilla.firefox\n",
                "flatpak remotes --user --columns=name" => out,
                _ => return Err(format!("unexpected call: {joined}")),
            };
            Ok(Out { code: 0, stdout: text.to_string(), stderr: String::new() })
        })
    }

    #[test]
    fn the_installed_state_combines_both_sources() {
        let f = fake("flathub\n");
        let s = Sys { r: &f };
        let (st, problems) = s.installed_state(true, true, true);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(st.deb["vlc"].update_to.as_deref(), Some("3.0.21-3"));
        assert_eq!(st.deb["gimp"].update_to.as_deref(), Some("3.0.4-4"));
        assert_eq!(st.deb["gimp-data"].update_to, None);
        assert!(st.flatpak.contains_key("org.mozilla.firefox") && st.flatpak.contains_key("com.valvesoftware.Steam"));
        assert!(!st.flatpak.contains_key("org.gnome.Platform.Locale"), "system installations are not the Store's");
        assert_eq!(st.flatpak["org.mozilla.firefox"].update_to.as_deref(), Some("newer"));
        assert!(s.has_flathub());
        assert!(!Sys { r: &fake("other\n") }.has_flathub());
        assert_eq!(s.forge_show("gimp").unwrap().version, "3.0.4-3");
        assert_eq!(s.forge_plan("remove", &["gimp".to_string()]).unwrap().remove.len(), 3);
    }

    #[test]
    fn offline_the_flatpak_updates_are_not_asked() {
        let f = Fake(|prog: &str, a: &[String]| {
            assert!(!a.contains(&"remote-ls".to_string()), "no network question offline");
            Ok(Out { code: 0, stdout: if prog == "flatpak" { FPLIST.into() } else { INST.into() }, stderr: String::new() })
        });
        let (st, problems) = Sys { r: &f }.installed_state(true, true, false);
        assert!(problems.is_empty(), "{problems:?}");
        assert!(st.flatpak["org.mozilla.firefox"].update_to.is_none());
    }

    #[test]
    fn a_failing_source_is_named_not_fatal() {
        let f = Fake(|prog: &str, a: &[String]| if prog == "flatpak" { Err("flatpak: not found".to_string()) } else { Ok(Out { code: 0, stdout: if a.contains(&"--installed".to_string()) { INST.into() } else { String::new() }, stderr: String::new() }) });
        let (st, problems) = Sys { r: &f }.installed_state(true, true, true);
        assert!(st.deb.contains_key("gimp"));
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("flatpak"));
    }

    #[test]
    fn names_are_checked_before_anything_runs() {
        let f = Fake(|_: &str, _: &[String]| -> Result<Out, String> { panic!("nothing may run for a bad name") });
        let s = Sys { r: &f };
        assert!(s.forge_show("--help").is_err());
        assert!(s.forge_show("gimp;id").is_err());
        assert!(s.forge_plan("remove", &["-y".to_string()]).is_err());
        assert!(s.forge_plan("purge", &["gimp".to_string()]).is_err());
        assert!(s.flatpak_permissions("--user").is_err());
    }
}
