//! What the helper will not remove (docs/STORE.md section 8.2). forge's own solver already refuses
//! an essential or a held package; this is the second line, and it is conservative on purpose: what it
//! blocks can still be removed in a terminal with forge.

/// the most packages one removal (or install) may take with it
pub const MAX_REMOVALS: usize = 40;

/// names that are never removed, exactly
const EXACT: &[&str] = &[
    "forge", "parallax", "dpkg", "apt", "libc6", "base-files", "base-passwd", "bash", "dash", "coreutils", "util-linux",
    "login", "passwd", "sudo", "polkitd", "pkexec", "policykit-1", "dbus", "dbus-user-session", "dbus-daemon", "systemd",
    "systemd-sysv", "udev", "init", "linux-base", "initramfs-tools", "sddm", "xwayland", "network-manager", "pipewire",
    "wireplumber", "flatpak", "gpgv", "ca-certificates", "curl", "libpam0g", "libpam-modules", "libpam-runtime", "openssl",
    "libssl3", "libssl3t64", "sysvinit-utils", "mount", "e2fsprogs", "btrfs-progs", "grub-common", "efibootmgr",
];

/// names that are never removed, by beginning
const PREFIX: &[&str] = &["parallax-", "apt-", "grub-", "shim-", "linux-image-", "umbriel", "forge-", "systemd-", "libsystemd", "libc6-"];

/// a package name (an `:arch` ending is looked past)
pub fn protected_name(name: &str) -> bool {
    let base = name.split(':').next().unwrap_or(name);
    EXACT.contains(&base) || PREFIX.iter().any(|p| base.starts_with(p))
}

/// by what dpkg says: Essential: yes, or Priority required or important
pub fn protected_by_dpkg(essential: &str, priority: &str) -> bool {
    essential.trim().eq_ignore_ascii_case("yes") || matches!(priority.trim(), "required" | "important")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_things_that_hold_the_system_up_are_protected() {
        for n in ["forge", "parallax", "parallax-extra", "dpkg", "apt", "apt-utils", "libc6", "libc6-dev", "bash", "coreutils", "sudo", "polkitd", "pkexec",
                  "dbus", "dbus-user-session", "systemd", "systemd-sysv", "systemd-timesyncd", "libsystemd0", "udev", "sddm", "xwayland", "network-manager",
                  "pipewire", "wireplumber", "flatpak", "gpgv", "ca-certificates", "curl", "linux-image-6.12.0-amd64", "linux-image-amd64", "grub-efi-amd64",
                  "grub-common", "shim-signed", "umbriel", "umbriel-extras", "initramfs-tools", "base-files", "libc6:i386", "forge-update"] {
            assert!(protected_name(n), "{n}");
        }
    }

    #[test]
    fn ordinary_apps_are_not() {
        for n in ["gimp", "vlc", "libreoffice-writer", "firefox-esr", "chromium", "steam-installer", "inkscape", "libgimp2.0", "hello", "cowsay", "dbus-x11"] {
            assert!(!protected_name(n), "{n}");
        }
    }

    #[test]
    fn dpkgs_own_flags() {
        assert!(protected_by_dpkg("yes", "required"));
        assert!(protected_by_dpkg("", "required"));
        assert!(protected_by_dpkg("", "important"));
        assert!(protected_by_dpkg("yes", "optional"));
        assert!(!protected_by_dpkg("", "optional"));
        assert!(!protected_by_dpkg("", "standard"));
        assert!(!protected_by_dpkg("", ""));
    }
}
