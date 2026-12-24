//! The shell's side of the Store backend: the door to the internet (net.rs), the settings file, where files live
//! on this computer. Everything else in `store/` knows nothing of the shell.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use super::build::Ctx;
use super::cache::Paths;
use super::fetch;
use super::run::{exec, Out, Runner};
use super::session::Cfg;

/// runs programs for the Store. `curl`, and the flatpak commands that ask the network, go through net.rs: with
/// Settings → General → Internet lookups off they are never started.
pub struct ShellRunner;

impl Runner for ShellRunner {
    fn run(&self, program: &str, args: &[String]) -> Result<Out, String> {
        let asks_network = program == "flatpak" && args.first().is_some_and(|a| matches!(a.as_str(), "update" | "remote-ls" | "remote-info" | "remote-add"));
        let mut c = match program { "curl" => crate::net::curl(), "flatpak" if asks_network => crate::net::program("flatpak"), p => Command::new(p) };
        c.args(args).env("LC_ALL", "C").env("LANG", "C");
        exec(c, Duration::from_secs(if program == "curl" || asks_network { 1200 } else { 300 }))
    }
}

/// Settings → General → Internet lookups
pub fn online() -> bool { !crate::net::off() }

pub fn paths() -> Paths { Paths::new(Paths::default_root()) }

pub fn cfg() -> Cfg { Cfg::from_settings(&crate::settings::current(), &crate::i18n::lang()) }

/// a `store.*` setting written
pub fn set(key: &str, value: serde_json::Value) -> bool { crate::settings::write(&format!("store.{key}"), value) }

fn home() -> PathBuf { PathBuf::from(std::env::var_os("HOME").unwrap_or_default()) }

/// the release key the curated list is checked with: the package's, else a copy beside the shell's data
pub fn parallax_keyring() -> PathBuf {
    let sys = PathBuf::from("/usr/share/parallax/keyrings/parallax-release.gpg");
    let user = home().join(".local/share/parallax/keyrings/parallax-release.gpg");
    if sys.is_file() || !user.is_file() { sys } else { user }
}

pub fn debian_keyring() -> PathBuf { PathBuf::from("/usr/share/keyrings/debian-archive-keyring.gpg") }

/// the curated list the package carries
pub fn baseline_dir() -> PathBuf { PathBuf::from("/usr/share/parallax/store") }

pub fn store_url() -> String {
    let (etc, user) = (PathBuf::from("/etc/parallax/update.conf"), home().join(".config/parallax/update.conf"));
    super::conf::store_url(&[etc.as_path(), user.as_path()], std::env::var("PARALLAX_STORE_URL").ok().as_deref())
}

/// the https archive of this system's sources, else Debian's own with this system's release name
pub fn archive() -> Option<(String, String)> {
    let mut texts: Vec<String> = Vec::new();
    for f in std::iter::once(PathBuf::from("/etc/apt/sources.list")).chain(std::fs::read_dir("/etc/apt/sources.list.d").into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "list" || e == "sources"))) {
        if let Ok(t) = std::fs::read_to_string(&f) { texts.push(t); }
    }
    fetch::archive_of(&texts).or_else(|| {
        let suite = std::fs::read_to_string("/etc/os-release").ok().and_then(|t| fetch::os_codename(&t))?;
        Some(("https://deb.debian.org/debian".to_string(), suite))
    })
}

/// everything a refresh needs
pub fn ctx(online: bool, force: bool) -> Ctx {
    let cfg = cfg();
    Ctx { paths: paths(), lang: cfg.lang.clone(), parallax_keyring: parallax_keyring(), debian_keyring: debian_keyring(), baseline_dir: baseline_dir(), store_url: store_url(),
          deb_on: cfg.prefs.deb_on, flatpak_on: cfg.prefs.flatpak_on, online, force, archive: archive() }
}

/// the root helper is installed (the package puts it there)
pub fn helper_installed() -> bool { Path::new(super::jobs::HELPER).is_file() }
