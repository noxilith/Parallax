//! The helper run against a fake forge and a fake dpkg-query (shell scripts in a temporary folder):
//! what it runs, in what order, with what environment, and when it refuses.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use store_helper::{parse_args, run, Env, Exit};

struct Fake { dir: PathBuf }

impl Fake {
    fn new(tag: &str) -> Fake {
        let dir = std::env::temp_dir().join(format!("parallax-store-helper-test-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let forge = format!(r#"#!/bin/sh
d="{d}"
echo "$*" >> "$d/calls.log"
env > "$d/env.log"
pwd > "$d/cwd.log"
case " $* " in
  *" --dry-run "*) cat "$d/plan.txt"; exit "$(cat "$d/plan.code" 2>/dev/null || echo 0)" ;;
esac
cat "$d/real.txt" 2>/dev/null
exit "$(cat "$d/real.code" 2>/dev/null || echo 0)"
"#, d = dir.display());
        write_exe(&dir.join("forge"), &forge);
        let dq = format!(r#"#!/bin/sh
d="{d}"
case "$*" in
  *Status-Abbrev*) cat "$d/status.txt" 2>/dev/null ;;
  *) cat "$d/prot.txt" 2>/dev/null ;;
esac
exit 0
"#, d = dir.display());
        write_exe(&dir.join("dpkg-query"), &dq);
        Fake { dir }
    }
    fn set(&self, f: &str, text: &str) { fs::write(self.dir.join(f), text).unwrap(); }
    fn calls(&self) -> Vec<String> { fs::read_to_string(self.dir.join("calls.log")).unwrap_or_default().lines().map(String::from).collect() }
    fn env(&self) -> Env { Env { forge: self.dir.join("forge"), dpkg_query: self.dir.join("dpkg-query"), journal: None } }
    fn go(&self, args: &[&str]) -> (Exit, Vec<String>) {
        let req = parse_args(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        let mut said = Vec::new();
        let e = run(&self.env(), &req, "1000", &mut |l| said.push(l.to_string()));
        (e, said)
    }
}

impl Drop for Fake { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.dir); } }

fn write_exe(p: &Path, text: &str) {
    fs::write(p, text).unwrap();
    fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn an_install_is_planned_then_done_with_the_arguments_after_a_double_dash() {
    let f = Fake::new("install");
    f.set("plan.txt", "Will be installed (2):\n  gimp 3.0.4-3, libgimp-3.0-0 3.0.4-3\n2 to install, 0 to upgrade, 0 to remove; 33.1 MB to download.\n");
    f.set("real.txt", "Get: gimp\n[1/2] unpacking libgimp-3.0-0 3.0.4-3\n[2/2] unpacking gimp 3.0.4-3\nDone.\n");
    let (e, said) = f.go(&["install", "gimp"]);
    assert_eq!(e, Exit::Done, "{said:?}");
    assert_eq!(f.calls(), ["--dry-run --yes install -- gimp", "--yes install -- gimp"]);
    assert!(said.iter().any(|l| l == "[2/2] unpacking gimp 3.0.4-3"), "{said:?}");
    assert_eq!(said.last().unwrap(), "parallax-store-helper: done");
}

#[test]
fn the_environment_is_built_not_copied() {
    let f = Fake::new("env");
    f.set("plan.txt", "Nothing to do.\n");
    // (this process has variables forge would obey; none may reach it)
    unsafe {
        std::env::set_var("FORGE_STATE_DIR", "/evil");
        std::env::set_var("FORGE_DPKG", "/evil/dpkg");
        std::env::set_var("LD_PRELOAD", "/evil.so");
        std::env::set_var("PATH", "/evil/bin");
    }
    let (e, _) = f.go(&["install", "gimp"]);
    assert_eq!(e, Exit::Done);
    let env = fs::read_to_string(f.dir.join("env.log")).unwrap();
    for bad in ["FORGE_", "LD_PRELOAD", "/evil", "SUDO", "SSH"] { assert!(!env.contains(bad), "{bad} reached forge:\n{env}"); }
    assert!(env.contains("PATH=/usr/sbin:/usr/bin:/sbin:/bin"), "{env}");
    assert!(env.contains("DEBIAN_FRONTEND=noninteractive"), "{env}");
    assert!(env.contains("LC_ALL=C.UTF-8"), "{env}");
    assert_eq!(fs::read_to_string(f.dir.join("cwd.log")).unwrap().trim(), "/");
}

#[test]
fn a_removal_that_takes_a_protected_package_is_refused_and_nothing_is_run() {
    let f = Fake::new("protected");
    f.set("plan.txt", "Will be removed (2):\n  gimp 3.0.4-3, parallax 0.1.0\n0 to install, 0 to upgrade, 2 to remove; 0.0 MB to download.\n");
    let (e, said) = f.go(&["remove", "gimp"]);
    assert!(matches!(e, Exit::Policy(ref m) if m.contains("parallax")), "{e:?}");
    assert_eq!(e.code(), 3);
    assert_eq!(f.calls(), ["--dry-run --yes remove -- gimp"], "only the dry run may happen");
    assert!(said.iter().any(|l| l.contains("refused")));
}

#[test]
fn dpkgs_essential_and_required_flags_protect_too() {
    let f = Fake::new("essential");
    f.set("plan.txt", "Will be removed (2):\n  fooapp 1, libweird 2\n");
    f.set("prot.txt", "libweird\t\trequired\nfooapp\t\toptional\n");
    let (e, _) = f.go(&["remove", "fooapp"]);
    assert!(matches!(e, Exit::Policy(ref m) if m.contains("libweird")), "{e:?}");
    assert_eq!(f.calls().len(), 1);
}

#[test]
fn too_many_removals_are_refused() {
    let f = Fake::new("many");
    let names: Vec<String> = (0..40).map(|i| format!("lib{i} 1.0")).collect();
    f.set("plan.txt", &format!("Will be removed (41):\n  gimp 1.0, {}\n", names.join(", ")));
    let (e, _) = f.go(&["remove", "gimp"]);
    assert!(matches!(e, Exit::Policy(ref m) if m.contains("41")), "{e:?}");
    assert_eq!(f.calls().len(), 1);
}

#[test]
fn a_plan_that_is_not_understood_is_refused() {
    let f = Fake::new("garbled");
    f.set("plan.txt", "something went sideways\n");
    let (e, _) = f.go(&["remove", "gimp"]);
    assert!(matches!(e, Exit::Policy(_)), "{e:?}");
    assert_eq!(f.calls().len(), 1);
    // (and forge failing the dry run)
    let g = Fake::new("dryfail");
    g.set("plan.txt", "forge: no package called gimp\n");
    g.set("plan.code", "1");
    let (e, _) = g.go(&["install", "gimp"]);
    assert!(matches!(e, Exit::Policy(_)), "{e:?}");
    assert_eq!(g.calls().len(), 1);
}

#[test]
fn removing_what_is_not_installed_is_refused() {
    let f = Fake::new("notinstalled");
    f.set("plan.txt", "Nothing to remove.\n");
    let (e, _) = f.go(&["remove", "gimp"]);
    assert!(matches!(e, Exit::Policy(ref m) if m.contains("not installed")), "{e:?}");
}

#[test]
fn an_install_that_would_remove_something_is_refused() {
    let f = Fake::new("conflict");
    f.set("plan.txt", "Will be installed (1):\n  thing 1\nWill be removed (1):\n  other 1\n");
    let (e, _) = f.go(&["install", "thing"]);
    assert!(matches!(e, Exit::Policy(ref m) if m.contains("other")), "{e:?}");
    assert_eq!(f.calls().len(), 1);
}

#[test]
fn upgrade_of_names_needs_them_installed_and_all_upgrade_has_no_names() {
    let f = Fake::new("upgrade");
    f.set("status.txt", "gimp\tii \n");
    f.set("plan.txt", "Will be upgraded (1):\n  gimp 1 -> 2\n");
    let (e, _) = f.go(&["upgrade", "vlc"]);
    assert!(matches!(e, Exit::Policy(ref m) if m.contains("vlc")), "{e:?}");
    assert!(f.calls().is_empty(), "nothing at all runs for a name that isn't installed");
    let (e, _) = f.go(&["upgrade", "gimp"]);
    assert_eq!(e, Exit::Done);
    assert_eq!(f.calls(), ["--dry-run --yes install -- gimp", "--yes install -- gimp"]);
    let g = Fake::new("upgradeall");
    let (e, _) = g.go(&["upgrade"]);
    assert_eq!(e, Exit::Done);
    assert_eq!(g.calls(), ["--yes upgrade"]);
}

#[test]
fn update_only_checks() {
    let f = Fake::new("update");
    let (e, _) = f.go(&["update"]);
    assert_eq!(e, Exit::Done);
    assert_eq!(f.calls(), ["--yes update --check"]);
}

#[test]
fn forge_failing_and_forge_busy_are_told_apart() {
    let f = Fake::new("fail");
    f.set("plan.txt", "Will be installed (1):\n  gimp 1\n");
    f.set("real.txt", "forge: something broke\n");
    f.set("real.code", "1");
    let (e, said) = f.go(&["install", "gimp"]);
    assert_eq!(e, Exit::ForgeFailed(1));
    assert!(said.iter().any(|l| l == "forge: something broke"));
    let g = Fake::new("busy");
    g.set("plan.txt", "Will be installed (1):\n  gimp 1\n");
    g.set("real.txt", "forge: another program is installing packages (apt, dpkg or another package tool holds /var/lib/dpkg/lock-frontend): wait for it to finish\n");
    g.set("real.code", "1");
    let (e, _) = g.go(&["install", "gimp"]);
    assert_eq!(e, Exit::Busy);
    assert_eq!(e.code(), 5);
}

#[test]
fn forge_that_cannot_start_is_exit_six() {
    let mut env = Env::default();
    env.forge = "/nonexistent/forge".into();
    env.journal = None;
    let req = parse_args(&["update".to_string()]).unwrap();
    let e = run(&env, &req, "1000", &mut |_| {});
    assert!(matches!(e, Exit::Start(_)), "{e:?}");
    assert_eq!(e.code(), 6);
}

#[test]
fn the_meter_with_carriage_returns_comes_through_as_lines() {
    let f = Fake::new("meter");
    f.set("plan.txt", "Will be installed (1):\n  gimp 1\n");
    // forge draws its meter on stderr with \r; here a script does it on stdout
    f.set("real.txt", "");
    write_exe(&f.dir.join("forge"), &format!("#!/bin/sh\nd=\"{}\"\ncase \" $* \" in *\" --dry-run \"*) cat \"$d/plan.txt\" ;; *) printf '\\r\\033[K 10%%'; sleep 0.6; printf '\\r\\033[K 90%%\\n'; echo Done. ;; esac\n", f.dir.display()));
    let (e, said) = f.go(&["install", "gimp"]);
    assert_eq!(e, Exit::Done);
    let meter: Vec<&String> = said.iter().filter(|l| l.contains('%') && !l.starts_with("parallax-store-helper")).collect();
    assert!(meter.len() >= 2, "{said:?}");
    assert!(meter.iter().all(|l| !l.contains('\u{1b}')), "{said:?}");
}
