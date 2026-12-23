//! Where the Store's settings that are not in the shell's settings file come from: `store_url` in
//! `/etc/parallax/update.conf`, then `~/.config/parallax/update.conf` (wins), then `PARALLAX_STORE_URL` (wins over
//! both). docs/STORE.md section 6.3.

use std::path::Path;

/// `key=value` lines of a conf file (comments with #, blanks ignored)
pub fn read_conf(text: &str) -> Vec<(String, String)> {
    text.lines().filter_map(|l| {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') { return None; }
        let (k, v) = l.split_once('=')?;
        Some((k.trim().to_string(), v.trim().trim_matches('"').to_string()))
    }).collect()
}

/// the address, last one wins; anything that is not a plain https address is no address
pub fn store_url(files: &[&Path], env: Option<&str>) -> String {
    let mut url = String::new();
    for f in files {
        if let Ok(t) = std::fs::read_to_string(f) { for (k, v) in read_conf(&t) { if k == "store_url" { url = v; } } }
    }
    if let Some(e) = env { url = e.to_string(); }
    let url = url.trim().to_string();
    if url.is_empty() || !super::fetch::https_ok(&url) || url.contains('?') || url.contains('#') { String::new() } else { url }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_source_wins() {
        let d = std::env::temp_dir().join(format!("parallax-store-conf-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.conf"), d.join("b.conf"));
        std::fs::write(&a, "# c\nrelease_url=https://x.example/r\nstore_url=https://one.example/store\n").unwrap();
        std::fs::write(&b, "store_url = \"https://two.example/store\"\n").unwrap();
        assert_eq!(store_url(&[&a, &b], None), "https://two.example/store");
        assert_eq!(store_url(&[&a, &d.join("missing")], None), "https://one.example/store");
        assert_eq!(store_url(&[&a, &b], Some("https://env.example/s")), "https://env.example/s");
        assert_eq!(store_url(&[], None), "");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_plain_https_is_an_address() {
        for bad in ["http://x.example/s", "https://x.example/s?a=b", "ftp://x", "https://u@x.example/s", "file:///etc", "https://x.example/s y"] {
            assert_eq!(store_url(&[], Some(bad)), "", "{bad}");
        }
    }
}
