//! Fetching over the network the safe way (docs/STORE.md section 5.3): HTTPS only, redirects only to HTTPS, size and
//! time limits, hosts the catalogue itself names. The programs are `curl`, `gpgv` and `sha256sum`, run through
//! a `Runner` (the shell's runner sends `curl` through net.rs, which does nothing when lookups are off).

use std::path::Path;

use super::run::{args, Runner};

/// an https address with nothing odd in it
pub fn https_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    if url.len() > 2048 || url.bytes().any(|b| b <= b' ' || b == 0x7f || b == b'\\' || b == b'"' || b == b'\'' || b == b'`' || b == b'<' || b == b'>') { return false; }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !host.contains('@') && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == ':') && host.contains('.')
}

pub fn host_of(url: &str) -> Option<String> {
    if !https_ok(url) { return None; }
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    Some(host.split(':').next()?.to_lowercase())
}

/// the address is https and its host is one of `allowed` (exactly, or a subdomain of it)
pub fn host_allowed(url: &str, allowed: &[String]) -> bool {
    host_of(url).is_some_and(|h| allowed.iter().any(|a| h == *a || h.ends_with(&format!(".{a}"))))
}

/// the hosts pictures may come from: where the catalogues say theirs are, and the mirror the Debian files came from
pub fn picture_hosts(extra: &[String]) -> Vec<String> {
    let mut v = vec!["dl.flathub.org".to_string(), "appstream.debian.org".to_string()];
    for e in extra { if !v.contains(e) { v.push(e.clone()); } }
    v
}

/// curl's arguments for one download: https only, no downgrade through a redirect, size and time capped
pub fn curl_args(url: &str, out: &Path, max_bytes: u64, max_secs: u64) -> Vec<String> {
    let mut a = args(&["--silent", "--show-error", "--fail", "--location", "--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "--max-redirs", "3", "--connect-timeout", "15", "--user-agent", "parallax-store"]);
    a.extend(["--max-filesize".to_string(), max_bytes.to_string(), "--max-time".to_string(), max_secs.to_string(), "--output".to_string(), out.display().to_string(), "--".to_string(), url.to_string()]);
    a
}

/// downloads `url` to `out` (through a temporary name; on any failure nothing is left)
pub fn download(r: &dyn Runner, url: &str, out: &Path, max_bytes: u64, max_secs: u64) -> Result<(), String> {
    if !https_ok(url) { return Err("not an https address".into()); }
    if let Some(d) = out.parent() { super::cache::private_dir(d).map_err(|e| e.to_string())?; }
    let tmp = out.with_extension(format!("part{}", std::process::id()));
    let res = r.run("curl", &curl_args(url, &tmp, max_bytes, max_secs)).and_then(|o| if o.ok() { Ok(()) } else { Err(format!("curl failed ({}): {}", o.code, o.stderr.trim())) });
    let res = res.and_then(|_| {
        let len = std::fs::metadata(&tmp).map_err(|e| e.to_string())?.len();
        if len > max_bytes { Err("the download is bigger than allowed".to_string()) } else { std::fs::rename(&tmp, out).map_err(|e| e.to_string()) }
    });
    if res.is_err() { let _ = std::fs::remove_file(&tmp); }
    res
}

/// the SHA-256 of a file, by `sha256sum`
pub fn sha256(r: &dyn Runner, file: &Path) -> Result<String, String> {
    let o = r.run("sha256sum", &["--".to_string(), file.display().to_string()])?;
    if !o.ok() { return Err(format!("sha256sum failed: {}", o.stderr.trim())); }
    let h = o.stdout.split_whitespace().next().unwrap_or("").to_lowercase();
    if h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()) { Ok(h) } else { Err("sha256sum said something unexpected".into()) }
}

/// the hash and size a Release file lists for `path` in its SHA256 section
pub fn release_hash(release: &str, path: &str) -> Option<(String, u64)> {
    let mut in_sha = false;
    for l in release.lines() {
        if l == "SHA256:" { in_sha = true; continue; }
        if !l.starts_with(' ') { if in_sha { in_sha = false; } continue; }
        if !in_sha { continue; }
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() == 3 && f[2] == path && f[0].len() == 64 && f[0].bytes().all(|b| b.is_ascii_hexdigit()) { return Some((f[0].to_lowercase(), f[1].parse().ok()?)); }
    }
    None
}

/// the archive address and suite of the first `deb` line with an https address in a sources.list text (one-line
/// format; `[options]` skipped): `deb https://deb.debian.org/debian trixie main` -> (that address, `trixie`)
pub fn sources_base(text: &str) -> Option<(String, String)> {
    for l in text.lines() {
        let l = l.split('#').next().unwrap_or("").trim();
        let mut f = l.split_whitespace();
        if f.next() != Some("deb") { continue; }
        let mut rest: Vec<&str> = f.collect();
        if rest.first().is_some_and(|x| x.starts_with('[')) { while rest.first().is_some_and(|x| !x.ends_with(']')) { rest.remove(0); } if !rest.is_empty() { rest.remove(0); } }
        let (Some(uri), Some(suite)) = (rest.first(), rest.get(1)) else { continue };
        // (only the plain release: not -updates, -security, -backports)
        if https_ok(uri) && !suite.contains('-') && !suite.contains('/') && suite.chars().all(|c| c.is_ascii_alphanumeric()) { return Some((uri.trim_end_matches('/').to_string(), suite.to_string())); }
    }
    None
}

/// the same from a deb822 `.sources` text (Debian 13's `debian.sources`): the first stanza with `Types: deb`, an https
/// address and a plain release among its suites
pub fn sources_base_822(text: &str) -> Option<(String, String)> {
    for stanza in text.split("\n\n") {
        let get = |k: &str| stanza.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix(':'))).map(|v| v.trim().to_string());
        if get("Enabled").is_some_and(|e| e.eq_ignore_ascii_case("no")) { continue; }
        if !get("Types").unwrap_or_default().split_whitespace().any(|t| t == "deb") { continue; }
        let Some(uris) = get("URIs") else { continue };
        let Some(suites) = get("Suites") else { continue };
        let uri = uris.split_whitespace().find(|u| https_ok(u));
        let suite = suites.split_whitespace().find(|s| !s.contains('-') && !s.contains('/') && s.chars().all(|c| c.is_ascii_alphanumeric()));
        if let (Some(u), Some(s)) = (uri, suite) { return Some((u.trim_end_matches('/').to_string(), s.to_string())); }
    }
    None
}

/// the archive the Store reads Debian's app data from: the first of the sources texts (the one-line and the deb822 form)
/// that names one
pub fn archive_of(texts: &[String]) -> Option<(String, String)> {
    texts.iter().find_map(|t| if t.contains("URIs:") { sources_base_822(t) } else { sources_base(t) })
}

/// `VERSION_CODENAME` of an os-release text
pub fn os_codename(text: &str) -> Option<String> {
    text.lines().find_map(|l| l.strip_prefix("VERSION_CODENAME=")).map(|v| v.trim().trim_matches('"').to_string()).filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// the architecture word Debian and Flathub use for this one
pub fn arch_names() -> (&'static str, &'static str) {
    match std::env::consts::ARCH { "x86_64" => ("amd64", "x86_64"), "aarch64" => ("arm64", "aarch64"), "arm" => ("armhf", "arm"), "riscv64" => ("riscv64", "riscv64"), _ => ("amd64", "x86_64") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::run::{Fake, Out};

    const RELEASE: &str = include_str!("../../testdata/store/debian-release-sample.txt");

    #[test]
    fn addresses() {
        for u in ["https://dl.flathub.org/media/a/b.png", "https://appstream.debian.org/media/trixie/x.png", "https://deb.debian.org:443/debian/dists/trixie/InRelease"] { assert!(https_ok(u), "{u}"); }
        for u in ["http://dl.flathub.org/x.png", "ftp://x.y/z", "https://", "https:///x", "https://user@evil.example/x", "https://dl.flathub.org/x y.png", "https://dl.flathub.org/\"x", "https://localhost/x", "file:///etc/passwd", "//dl.flathub.org/x", "https://exa mple.com", "https://a.b/\n", "https://a.b/x\\y", &format!("https://a.b/{}", "x".repeat(3000))] {
            assert!(!https_ok(u), "{u}");
        }
    }

    #[test]
    fn hosts() {
        let allowed = picture_hosts(&["mirror.example.org".to_string()]);
        assert!(host_allowed("https://dl.flathub.org/media/x.png", &allowed));
        assert!(host_allowed("https://APPSTREAM.debian.org/x.png", &allowed));
        assert!(host_allowed("https://cdn.dl.flathub.org/x.png", &allowed));
        assert!(host_allowed("https://mirror.example.org/x.png", &allowed));
        assert!(!host_allowed("https://evildl.flathub.org/x.png", &allowed), "a lookalike is not a subdomain");
        assert!(!host_allowed("https://dl.flathub.org.evil.example/x.png", &allowed));
        assert!(!host_allowed("http://dl.flathub.org/x.png", &allowed));
        assert!(!host_allowed("https://evil.example/dl.flathub.org", &allowed));
    }

    #[test]
    fn curl_never_loses_its_safety_flags() {
        let a = curl_args("https://dl.flathub.org/x.png", Path::new("/tmp/x"), 8 << 20, 60);
        let s = a.join(" ");
        for must in ["--proto =https", "--proto-redir =https", "--tlsv1.2", "--max-redirs 3", "--max-filesize 8388608", "--max-time 60", "--fail"] { assert!(s.contains(must), "{must} in {s}"); }
        assert_eq!(a[a.len() - 2], "--");
        assert_eq!(a.last().unwrap(), "https://dl.flathub.org/x.png");
        for bad in ["--insecure", "-k", "--proxy-insecure", "--ssl-no-revoke"] { assert!(!a.iter().any(|x| x == bad), "{bad}"); }
    }

    #[test]
    fn a_download_that_fails_leaves_nothing_and_a_good_one_lands() {
        let d = std::env::temp_dir().join(format!("parallax-store-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let out = d.join("f.bin");
        let bad = Fake(|_: &str, _: &[String]| Ok(Out { code: 22, stdout: String::new(), stderr: "404".into() }));
        assert!(download(&bad, "https://dl.flathub.org/x", &out, 100, 10).is_err());
        assert!(!out.exists());
        let good = Fake(|prog: &str, a: &[String]| {
            assert_eq!(prog, "curl");
            let o = a.iter().position(|x| x == "--output").map(|i| a[i + 1].clone()).unwrap();
            std::fs::write(o, b"data").unwrap();
            Ok(Out::default())
        });
        assert!(download(&good, "https://dl.flathub.org/x", &out, 100, 10).is_ok());
        assert_eq!(std::fs::read(&out).unwrap(), b"data");
        // (a file bigger than the cap is refused even if curl let it through)
        let _ = std::fs::remove_file(&out);
        assert!(download(&good, "https://dl.flathub.org/x", &out, 2, 10).is_err());
        assert!(!out.exists());
        assert!(download(&good, "http://dl.flathub.org/x", &out, 100, 10).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_release_files_hash() {
        let (h, n) = release_hash(RELEASE, "main/dep11/Components-amd64.yml.gz").unwrap();
        assert_eq!((h.as_str(), n), ("782b0a6b58526790764605aabf84356d1cfa7fda562d1b154ccb8998da73a9a2", 8_046_370));
        assert_eq!(release_hash(RELEASE, "non-free/dep11/Components-amd64.yml.gz").unwrap().1, 3934);
        assert!(release_hash(RELEASE, "main/dep11/Components-i386.yml.gz").is_none());
        assert!(release_hash("MD5Sum:\n 3ea8acc42176dede9780ad3400b8b0b0 8046370 main/dep11/Components-amd64.yml.gz\n", "main/dep11/Components-amd64.yml.gz").is_none(), "only the SHA256 section counts");
        assert!(release_hash("", "x").is_none());
    }

    #[test]
    fn sha256_is_read_from_sha256sum() {
        let ok = Fake(|_: &str, _: &[String]| Ok(Out { code: 0, stdout: format!("{}  file\n", "AB".repeat(32)), stderr: String::new() }));
        assert_eq!(sha256(&ok, Path::new("f")).unwrap(), "ab".repeat(32));
        let bad = Fake(|_: &str, _: &[String]| Ok(Out { code: 0, stdout: "nonsense".into(), stderr: String::new() }));
        assert!(sha256(&bad, Path::new("f")).is_err());
    }

    #[test]
    fn debian_13s_deb822_sources() {
        let s = "Types: deb\nURIs: https://deb.debian.org/debian\nSuites: trixie trixie-updates\nComponents: main\nSigned-By: /usr/share/keyrings/debian-archive-keyring.gpg\n\nTypes: deb\nURIs: https://security.debian.org/debian-security\nSuites: trixie-security\nComponents: main\n";
        assert_eq!(sources_base_822(s), Some(("https://deb.debian.org/debian".to_string(), "trixie".to_string())));
        assert_eq!(sources_base_822("Types: deb-src\nURIs: https://x.y/z\nSuites: trixie\n"), None);
        assert_eq!(sources_base_822("Enabled: no\nTypes: deb\nURIs: https://x.y/z\nSuites: trixie\n"), None);
        assert_eq!(sources_base_822("Types: deb\nURIs: http://x.y/z\nSuites: trixie\n"), None);
        assert_eq!(archive_of(&["deb http://x.y/z trixie main".to_string(), s.to_string()]), Some(("https://deb.debian.org/debian".to_string(), "trixie".to_string())));
        assert_eq!(archive_of(&[]), None);
    }

    #[test]
    fn the_archive_from_sources_and_os_release() {
        let s = "# comment\ndeb http://insecure.example/debian trixie main\ndeb [signed-by=/usr/share/keyrings/k.gpg arch=amd64] https://deb.debian.org/debian/ trixie main contrib\ndeb https://deb.debian.org/debian trixie-updates main\n";
        assert_eq!(sources_base(s), Some(("https://deb.debian.org/debian".to_string(), "trixie".to_string())));
        assert_eq!(sources_base("deb https://deb.debian.org/debian trixie-security main"), None);
        assert_eq!(sources_base("deb http://x.y/z trixie main"), None);
        assert_eq!(sources_base(""), None);
        assert_eq!(os_codename("ID=singularity\nVERSION_CODENAME=trixie\n"), Some("trixie".to_string()));
        assert_eq!(os_codename("VERSION_CODENAME=\"tri xie\"\n"), None);
        assert_eq!(os_codename("ID=x\n"), None);
    }
}
