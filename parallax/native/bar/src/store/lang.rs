//! Picking the words in the user's language out of AppStream's translations (docs/STORE.md section 5.2).
//! Flathub writes `xml:lang="pt_BR"`, Debian's YAML keys `pt-BR`, and both have a default (no attribute, or `C`).

/// how well a language tag fits the one wanted: 3 exact, 2 same base language, 1 the default (`C`, `en`,
/// no tag), 0 not at all
pub fn rank(tag: &str, want: &str) -> u8 {
    let norm = |s: &str| s.trim().replace('_', "-").split('@').next().unwrap_or("").to_lowercase();
    let (t, w) = (norm(tag), norm(want));
    if t == w && !t.is_empty() { return 3; }
    if t.is_empty() || t == "c" || t == "en" || t == "en-us" || t == "posix" { return 1; }
    let base = |s: &str| s.split('-').next().unwrap_or("").to_string();
    // (zh-Hans-CN against zh-CN: same script family; and pt against pt-BR the wanted way round too)
    if base(&t) == base(&w) && !w.is_empty() {
        // a different region of the same language is a fair second best; a different script (zh-Hant vs zh-CN) is not
        let script = |s: &str| s.split('-').any(|p| p == "hant" || p == "tw" || p == "hk");
        if base(&t) == "zh" && script(&t) != script(&w) { return 0; }
        return 2;
    }
    0
}

/// the best text of several offered with their language tags: the highest rank wins, the first of equals
#[derive(Debug, Default, Clone)]
pub struct Best { rank: u8, pub text: String, have: bool }

impl Best {
    pub fn offer(&mut self, tag: Option<&str>, text: &str, want: &str) {
        if text.is_empty() { return; }
        let r = match tag { None => 1, Some(t) => rank(t, want) };
        if r == 0 { return; }
        // (an exact or same-language text beats the default; the default beats nothing; among equals the first stays)
        if !self.have || r > self.rank { self.rank = r; self.text = text.to_string(); self.have = true; }
    }
    pub fn is_empty(&self) -> bool { !self.have }
}

/// the best of a language-keyed map (`{ "C": "...", "de": "..." }`)
pub fn pick<'a>(map: impl IntoIterator<Item = (&'a str, &'a str)>, want: &str) -> String {
    let mut b = Best::default();
    for (k, v) in map { b.offer(Some(k), v, want); }
    b.text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks() {
        assert_eq!(rank("pt_BR", "pt-BR"), 3);
        assert_eq!(rank("pt", "pt-BR"), 2);
        assert_eq!(rank("pt-BR", "pt"), 2);
        assert_eq!(rank("de", "pt"), 0);
        assert_eq!(rank("C", "pt"), 1);
        assert_eq!(rank("en", "de"), 1);
        assert_eq!(rank("zh-Hans-CN", "zh-CN"), 2);
        assert_eq!(rank("zh-Hant-TW", "zh-CN"), 0);
        assert_eq!(rank("zh-CN", "zh-CN"), 3);
    }

    #[test]
    fn the_wanted_language_beats_the_default_and_the_default_beats_a_stranger() {
        let mut b = Best::default();
        b.offer(None, "Hello", "de");
        b.offer(Some("fr"), "Bonjour", "de");
        assert_eq!(b.text, "Hello");
        b.offer(Some("de"), "Hallo", "de");
        assert_eq!(b.text, "Hallo");
        b.offer(Some("de-AT"), "Servus", "de");
        assert_eq!(b.text, "Hallo");
    }

    #[test]
    fn picking_from_a_map() {
        let m = [("C", "Graphical user interface"), ("de", "Grafische Oberfläche"), ("fr", "Interface graphique"), ("pt-BR", "Interface")];
        assert_eq!(pick(m.iter().copied(), "de"), "Grafische Oberfläche");
        assert_eq!(pick(m.iter().copied(), "es"), "Graphical user interface");
        assert_eq!(pick(m.iter().copied(), "pt"), "Interface");
        assert_eq!(pick(m.iter().copied(), "en"), "Graphical user interface");
        assert_eq!(pick(std::iter::empty(), "en"), "");
    }
}
