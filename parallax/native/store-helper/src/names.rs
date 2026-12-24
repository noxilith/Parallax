//! What a package name and a Flatpak id may look like (docs/STORE.md sections 8.2 and 9).
//!
//! This file is the one piece shared by the root helper and the shell: the shell includes it with
//! `#[path]` (parallax/native/bar/src/store/mod.rs), so the two can never disagree. It uses nothing
//! but `core`/`std`.
//!
//! The rules are Debian's own for a package name (lower-case letters, digits, `+`, `-`, `.`, at least
//! two characters, starting with a letter or digit), tightened: no architecture suffix, no version,
//! no release, no glob or regular expression, no path, nothing forge would read as something other
//! than one plain name.

use std::fmt;

/// most names in one request
pub const MAX_NAMES: usize = 32;
/// the longest package name taken (Debian's longest are far shorter)
pub const MAX_DEB_NAME: usize = 100;
/// the longest Flatpak id taken (the D-Bus name limit)
pub const MAX_FLATPAK_ID: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooShort,
    TooLong,
    /// a character that is not allowed (shown escaped)
    BadChar(char),
    BadStart,
    BadEnd,
    /// ends in `.deb`: forge would take it for a file
    LooksLikeFile,
    TooMany,
    Duplicate(String),
    /// a Flatpak id needs at least two dot-separated parts
    NotDotted,
    /// an empty part, or one starting with a digit
    BadPart,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NameError::Empty => write!(f, "empty name"),
            NameError::TooShort => write!(f, "name too short"),
            NameError::TooLong => write!(f, "name too long"),
            NameError::BadChar(c) => write!(f, "character not allowed in a name: {}", c.escape_default()),
            NameError::BadStart => write!(f, "a name must start with a letter or digit"),
            NameError::BadEnd => write!(f, "a name must not end with a dot"),
            NameError::LooksLikeFile => write!(f, "a name must not end in .deb"),
            NameError::TooMany => write!(f, "too many names"),
            NameError::Duplicate(n) => write!(f, "{n} is given twice"),
            NameError::NotDotted => write!(f, "an app id needs at least two parts separated by dots"),
            NameError::BadPart => write!(f, "a part of the app id is empty or starts with a digit"),
        }
    }
}

impl std::error::Error for NameError {}

/// one Debian package name, plain: `a-z 0-9 + - .`, 2 to 100 bytes, first a letter or digit, no
/// trailing dot, no `.deb` ending
pub fn deb_name(s: &str) -> Result<(), NameError> {
    if s.is_empty() { return Err(NameError::Empty); }
    if s.len() < 2 { return Err(NameError::TooShort); }
    if s.len() > MAX_DEB_NAME { return Err(NameError::TooLong); }
    for c in s.chars() {
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '-' | '.')) { return Err(NameError::BadChar(c)); }
    }
    if !s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) { return Err(NameError::BadStart); }
    if s.ends_with('.') { return Err(NameError::BadEnd); }
    if s.ends_with(".deb") { return Err(NameError::LooksLikeFile); }
    Ok(())
}

/// a request's names: at least one (the caller decides when none is fine), at most `MAX_NAMES`, each
/// valid, none twice
pub fn deb_names<S: AsRef<str>>(list: &[S]) -> Result<(), NameError> {
    if list.is_empty() { return Err(NameError::Empty); }
    if list.len() > MAX_NAMES { return Err(NameError::TooMany); }
    for (i, n) in list.iter().enumerate() {
        deb_name(n.as_ref())?;
        if list[..i].iter().any(|o| o.as_ref() == n.as_ref()) { return Err(NameError::Duplicate(n.as_ref().to_string())); }
    }
    Ok(())
}

/// a Flatpak application id: reverse-DNS, two or more parts, each `[A-Za-z_][A-Za-z0-9_-]*` (the
/// D-Bus rules; a `-` is allowed in the parts Flathub uses), 3 to 255 bytes, never starting with `-`
pub fn flatpak_id(s: &str) -> Result<(), NameError> {
    if s.is_empty() { return Err(NameError::Empty); }
    if s.len() < 3 { return Err(NameError::TooShort); }
    if s.len() > MAX_FLATPAK_ID { return Err(NameError::TooLong); }
    for c in s.chars() {
        if !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) { return Err(NameError::BadChar(c)); }
    }
    if s.starts_with('-') { return Err(NameError::BadStart); }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() < 2 { return Err(NameError::NotDotted); }
    for p in parts {
        let mut ch = p.chars();
        match ch.next() {
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
            _ => return Err(NameError::BadPart),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_package_names_pass() {
        for n in ["gimp", "libreoffice-writer", "g++", "libstdc++6", "python3.13", "0ad", "7zip", "fonts-noto-cjk", "gcc-14-x86-64-linux-gnu"] {
            assert_eq!(deb_name(n), Ok(()), "{n}");
        }
    }

    #[test]
    fn what_forge_would_read_as_more_than_a_name_is_refused() {
        // an option, a version, a release, an architecture, a glob, a regular expression, a file
        for n in ["-y", "--purge", "--release", "gimp=2.10", "gimp/trixie-backports", "gimp:i386", "lib*", "lib?oo", "lib[a-z]", "^gimp$", "(gimp|vim)", "a|b", "./gimp", "/tmp/x.deb", "x.deb", "gimp.deb", "~/x"] {
            assert!(deb_name(n).is_err(), "{n} should be refused");
        }
    }

    #[test]
    fn hostile_names_are_refused() {
        for n in ["", "a", "gimp ", " gimp", "gi mp", "gimp\n", "gimp\0", "gimp;rm -rf /", "gimp&&id", "gimp$(id)", "gimp`id`", "gimp\tvim", "gimp\\", "Gimp", "GIMP", "gimp\u{202e}", "gimpé", "gim\u{0}p", "..", ".gimp", "+gimp", "gimp.", "$HOME", "gimp,vim", "gimp'", "gimp\"", "a\r\nb", "gimp>x", "gimp<x", "gimp#", "gimp%", "gimp@", "gimp!", "gimp~", "gimp{a,b}"] {
            assert!(deb_name(n).is_err(), "{n:?} should be refused");
        }
        assert_eq!(deb_name(&"a".repeat(101)), Err(NameError::TooLong));
        assert_eq!(deb_name(&"a".repeat(100)), Ok(()));
    }

    #[test]
    fn requests_are_bounded_and_without_repeats() {
        assert_eq!(deb_names::<&str>(&[]), Err(NameError::Empty));
        assert_eq!(deb_names(&["gimp", "vim"]), Ok(()));
        assert_eq!(deb_names(&["gimp", "gimp"]), Err(NameError::Duplicate("gimp".into())));
        let many: Vec<String> = (0..33).map(|i| format!("pkg{i}")).collect();
        assert_eq!(deb_names(&many), Err(NameError::TooMany));
        assert_eq!(deb_names(&many[..32]), Ok(()));
        assert!(deb_names(&["gimp", "-y"]).is_err());
    }

    #[test]
    fn flatpak_ids() {
        for i in ["org.gimp.GIMP", "org.mozilla.firefox", "io.github.some-user.App", "com.brave.Browser", "app.zen_browser.zen", "ai.jan.Jan", "org.gnome.gitg"] {
            assert_eq!(flatpak_id(i), Ok(()), "{i}");
        }
        for i in ["", "gimp", "-org.x.Y", "org..X", "org.1x.Y", ".org.X", "org.X.", "org.x.Y --user", "org.x.Y;id", "org/x/Y", "org.x.Y\n", "org.x.Y=1", "org.x.Y/x86_64/stable", "org.x.Y:beta", "$(id).x.Y", "org.é.Y"] {
            assert!(flatpak_id(i).is_err(), "{i:?} should be refused");
        }
        assert!(flatpak_id(&format!("org.{}", "a".repeat(260))).is_err());
    }
}
