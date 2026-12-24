//! Reading forge's plan (`forge --dry-run --yes install|remove ...`), docs/STORE.md section 2:
//!
//! ```text
//! Will be installed (2):
//!   foo 1.0, libfoo1 1.0
//! Will be upgraded (1):
//!   bar 1.0 -> 1.1
//! Will be removed (1):
//!   baz 2.0
//! 2 to install, 1 to upgrade, 1 to remove; 4.5 MB to download.
//! ```
//!
//! Anything that is not recognised is `None`, and the caller refuses: it fails closed.

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Plan {
    pub install: Vec<String>,
    pub upgrade: Vec<String>,
    pub downgrade: Vec<String>,
    pub reinstall: Vec<String>,
    pub remove: Vec<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.install.is_empty() && self.upgrade.is_empty() && self.downgrade.is_empty() && self.reinstall.is_empty() && self.remove.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Sect { None, Install, Upgrade, Downgrade, Reinstall, Remove, Other }

pub fn parse(text: &str) -> Option<Plan> {
    let mut p = Plan::default();
    let mut sect = Sect::None;
    let mut known = false;
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(rest) = line.strip_prefix("Will be ") {
            let title = rest.split(" (").next().unwrap_or("");
            sect = match title { "installed" => Sect::Install, "upgraded" => Sect::Upgrade, "downgraded" => Sect::Downgrade, "reinstalled" => Sect::Reinstall, "removed" => Sect::Remove, _ => Sect::Other };
            known = true;
            continue;
        }
        if line.starts_with("Held back") { sect = Sect::Other; continue; }
        if line.starts_with("  ") && sect != Sect::None {
            if sect == Sect::Other { continue; }
            for item in line.trim().split(", ") {
                let Some(name) = item.split_whitespace().next() else { continue };
                let list = match sect { Sect::Install => &mut p.install, Sect::Upgrade => &mut p.upgrade, Sect::Downgrade => &mut p.downgrade, Sect::Reinstall => &mut p.reinstall, _ => &mut p.remove };
                list.push(name.to_string());
            }
            continue;
        }
        sect = Sect::None;
        if line == "Nothing to do." || line == "Nothing to remove." || (line.contains(" to install, ") && line.contains(" to remove; ")) { known = true; }
    }
    known.then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REMOVE: &str = "Will be removed (3):\n  gimp 2.10.38-4, libgimp2.0t64 2.10.38-4, gimp-data 2.10.36-3\n0 to install, 0 to upgrade, 3 to remove; 0.0 MB to download.\n";

    #[test]
    fn a_removal_plan() {
        let p = parse(REMOVE).unwrap();
        assert_eq!(p.remove, ["gimp", "libgimp2.0t64", "gimp-data"]);
        assert!(p.install.is_empty());
    }

    #[test]
    fn an_install_with_upgrades_and_notes() {
        let t = "Note, selecting 'gimp' for 'gimp'\nWill be installed (5):\n  gimp 3.0.4-3, libgimp-3.0-0 3.0.4-3, a 1, b 2,\n  c 3\nWill be upgraded (1):\n  libbabl-0.1-0 0.1.108-2 -> 0.1.110-1\nHeld back (1):\n  linux-image-amd64: held\n5 to install, 1 to upgrade, 0 to remove; 33.1 MB to download.\n";
        let p = parse(t).unwrap();
        assert_eq!(p.install.len(), 5);
        assert_eq!(p.upgrade, ["libbabl-0.1-0"]);
        assert!(p.remove.is_empty());
    }

    #[test]
    fn nothing_to_do_is_a_plan_too() {
        assert_eq!(parse("Nothing to do.\n"), Some(Plan::default()));
        assert!(parse("Nothing to do.\n").unwrap().is_empty());
    }

    #[test]
    fn what_is_not_a_plan_is_not_one() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("forge: no package called foo\n"), None);
        assert_eq!(parse("Segmentation fault\n"), None);
    }

    #[test]
    fn foreign_architecture_keys_are_kept_as_given() {
        let p = parse("Will be removed (1):\n  wine32:i386 9.0\n").unwrap();
        assert_eq!(p.remove, ["wine32:i386"]);
    }
}
