//! A small streaming XML reader, for Flathub's appstream file (about 50 MB of text: a tree of it in memory
//! is out of the question). It yields start tags, end tags and text, one at a time, from any `Read`.
//!
//! What it understands: elements and attributes (single or double quotes), text with the five named
//! entities and `&#N;` / `&#xH;`, CDATA, comments, the XML declaration and a DOCTYPE (skipped). What it does
//! not: namespaces (a prefix stays part of the name: `xml:lang` is an attribute called `xml:lang`), DTD
//! entities, encodings other than UTF-8. Input it cannot follow ends the stream (it returns `None`), it never
//! panics and never reads more than `MAX_TAG` bytes looking for the end of one tag.

use std::io::Read;

/// the longest tag, comment or CDATA section looked for (a bigger one ends the stream)
const MAX_TAG: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Start { name: String, attrs: Vec<(String, String)>, empty: bool },
    End { name: String },
    Text(String),
}

impl Event {
    /// an attribute's value on a start tag
    pub fn attr(&self, key: &str) -> Option<&str> {
        match self { Event::Start { attrs, .. } => attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()), _ => None }
    }
}

pub struct Reader<R: Read> {
    r: R,
    buf: Vec<u8>,
    pos: usize,
    eof: bool,
    /// a self-closing tag's End still to come
    pending_end: Option<String>,
    /// how many bytes were taken from the source (progress, limits)
    pub consumed: u64,
}

impl<R: Read> Reader<R> {
    pub fn new(r: R) -> Reader<R> { Reader { r, buf: Vec::with_capacity(1 << 16), pos: 0, eof: false, pending_end: None, consumed: 0 } }

    /// more bytes into the buffer; false at the end
    fn fill(&mut self) -> bool {
        if self.eof { return false; }
        let mut chunk = [0u8; 1 << 16];
        loop {
            match self.r.read(&mut chunk) {
                Ok(0) => { self.eof = true; return false; }
                Ok(n) => { self.buf.extend_from_slice(&chunk[..n]); self.consumed += n as u64; return true; }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => { self.eof = true; return false; }
            }
        }
    }

    /// where `needle` next starts at or after `from` (an offset into `buf`), reading more as needed
    fn find(&mut self, from: usize, needle: &[u8]) -> Option<usize> {
        let mut start = from;
        loop {
            if let Some(i) = find_sub(&self.buf[start.min(self.buf.len())..], needle) { return Some(start + i); }
            // (the needle may straddle what's there and what comes: look again from just before the end)
            start = self.buf.len().saturating_sub(needle.len().saturating_sub(1)).max(from);
            if self.buf.len() - self.pos > MAX_TAG * 2 { return None; }
            if !self.fill() { return None; }
        }
    }

    pub fn next_event(&mut self) -> Option<Event> {
        if let Some(name) = self.pending_end.take() { return Some(Event::End { name }); }
        // (the bytes behind us are let go here, where no offset into the buffer is held)
        if self.pos > (1 << 16) { self.buf.drain(..self.pos); self.pos = 0; }
        loop {
            if self.pos >= self.buf.len() && !self.fill() { return None; }
            if self.buf[self.pos] != b'<' {
                // text up to the next tag
                let end = match self.find(self.pos, b"<") { Some(e) => e, None => { let t = self.take_text(self.buf.len()); return t.filter(|t| !t.trim().is_empty()).map(Event::Text); } };
                let t = self.take_text(end);
                match t { Some(t) => return Some(Event::Text(t)), None => continue }
            }
            // a tag of some kind: at least `<x` must be there
            while self.buf.len() - self.pos < 9 && self.fill() {}
            let rest = &self.buf[self.pos..];
            if rest.starts_with(b"<!--") {
                let end = self.find(self.pos + 4, b"-->")?;
                self.pos = end + 3;
                continue;
            }
            if rest.starts_with(b"<![CDATA[") {
                let end = self.find(self.pos + 9, b"]]>")?;
                let text = String::from_utf8_lossy(&self.buf[self.pos + 9..end]).into_owned();
                self.pos = end + 3;
                if text.is_empty() { continue; }
                return Some(Event::Text(text));
            }
            if rest.starts_with(b"<?") {
                let end = self.find(self.pos + 2, b"?>")?;
                self.pos = end + 2;
                continue;
            }
            if rest.starts_with(b"<!") {
                // a DOCTYPE (with an internal subset in [ ] it would end at "]>"; not supported: the plain case)
                let end = self.find(self.pos + 2, b">")?;
                self.pos = end + 1;
                continue;
            }
            let end = self.tag_end()?;
            let raw = String::from_utf8_lossy(&self.buf[self.pos + 1..end]).into_owned();
            self.pos = end + 1;
            if let Some(name) = raw.strip_prefix('/') { return Some(Event::End { name: name.trim().to_string() }); }
            let (empty, body) = match raw.strip_suffix('/') { Some(b) => (true, b), None => (false, raw.as_str()) };
            let (name, attrs) = split_tag(body);
            if name.is_empty() { continue; }
            if empty { self.pending_end = Some(name.clone()); }
            return Some(Event::Start { name, attrs, empty });
        }
    }

    /// the `>` that ends the tag starting at `pos`, past any quoted attribute value
    fn tag_end(&mut self) -> Option<usize> {
        let mut i = self.pos + 1;
        let mut quote: Option<u8> = None;
        loop {
            while i < self.buf.len() {
                let b = self.buf[i];
                match quote {
                    Some(q) => { if b == q { quote = None; } }
                    None => { if b == b'"' || b == b'\'' { quote = Some(b); } else if b == b'>' { return Some(i); } }
                }
                i += 1;
            }
            if self.buf.len() - self.pos > MAX_TAG { return None; }
            if !self.fill() { return None; }
        }
    }

    /// the text from `pos` to `end`, decoded; None when it is only spaces
    fn take_text(&mut self, end: usize) -> Option<String> {
        let raw = String::from_utf8_lossy(&self.buf[self.pos..end]).into_owned();
        self.pos = end;
        if raw.trim().is_empty() { return None; }
        Some(decode(&raw))
    }
}

impl<R: Read> Iterator for Reader<R> {
    type Item = Event;
    fn next(&mut self) -> Option<Event> { self.next_event() }
}

fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() == 1 { return hay.iter().position(|&b| b == needle[0]); }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// `name a="1" b='2'` into the name and its attributes
fn split_tag(body: &str) -> (String, Vec<(String, String)>) {
    let body = body.trim();
    let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
    let name = body[..name_end].to_string();
    let mut attrs = Vec::new();
    let mut rest = body[name_end..].trim_start();
    while !rest.is_empty() {
        let Some(eq) = rest.find('=') else { break };
        let key = rest[..eq].trim().to_string();
        let after = rest[eq + 1..].trim_start();
        let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
        let Some(close) = after[1..].find(q) else { break };
        attrs.push((key, decode(&after[1..1 + close])));
        rest = after[close + 2..].trim_start();
    }
    (name, attrs)
}

/// the predefined entities and numeric character references; anything else is left as written
pub fn decode(s: &str) -> String {
    if !s.contains('&') { return s.to_string(); }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(semi) = tail.find(';').filter(|&j| j <= 10) else { out.push('&'); rest = &tail[1..]; continue };
        let ent = &tail[1..semi];
        let ch = match ent {
            "lt" => Some('<'), "gt" => Some('>'), "amp" => Some('&'), "quot" => Some('"'), "apos" => Some('\''),
            _ => ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")).and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok())).and_then(char::from_u32),
        };
        match ch { Some(c) => { out.push(c); rest = &tail[semi + 1..]; } None => { out.push('&'); rest = &tail[1..]; } }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn events(x: &str) -> Vec<Event> { Reader::new(Cursor::new(x.as_bytes().to_vec())).collect() }
    fn start(name: &str, attrs: &[(&str, &str)]) -> Event { Event::Start { name: name.into(), attrs: attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), empty: false } }
    fn end(name: &str) -> Event { Event::End { name: name.into() } }

    #[test]
    fn elements_attributes_and_text() {
        let e = events("<?xml version=\"1.0\"?>\n<a x=\"1\" y='two'>\n  <b>hi &amp; bye</b>\n  <c/>\n</a>");
        assert_eq!(e, vec![start("a", &[("x", "1"), ("y", "two")]), start("b", &[]), Event::Text("hi & bye".into()), end("b"),
            Event::Start { name: "c".into(), attrs: vec![], empty: true }, end("c"), end("a")]);
    }

    #[test]
    fn entities() {
        assert_eq!(decode("a &lt;b&gt; &quot;c&quot; &apos;d&apos; &#65;&#x42; &unknown; &"), "a <b> \"c\" 'd' AB &unknown; &");
        assert_eq!(decode("no entities"), "no entities");
        assert_eq!(decode("&#1114112;"), "&#1114112;");
    }

    #[test]
    fn cdata_comments_and_doctype_and_a_gt_inside_a_value() {
        let e = events("<!DOCTYPE x><r><!-- skip <this> --><v k=\"a>b\"><![CDATA[<raw & text>]]></v></r>");
        assert_eq!(e, vec![start("r", &[]), start("v", &[("k", "a>b")]), Event::Text("<raw & text>".into()), end("v"), end("r")]);
    }

    #[test]
    fn a_namespace_prefix_stays_in_the_name() {
        let e = events("<name xml:lang=\"pl\">x</name>");
        assert_eq!(e[0].attr("xml:lang"), Some("pl"));
    }

    #[test]
    fn a_reader_that_hands_over_a_byte_at_a_time() {
        struct Slow<'a>(&'a [u8]);
        impl Read for Slow<'_> { fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { if self.0.is_empty() { return Ok(0); } b[0] = self.0[0]; self.0 = &self.0[1..]; Ok(1) } }
        let x = "<a k=\"v>1\"><!-- c --><b>t&amp;u</b><![CDATA[z]]></a>";
        let slow: Vec<Event> = Reader::new(Slow(x.as_bytes())).collect();
        assert_eq!(slow, events(x));
        assert_eq!(slow.len(), 6);
    }

    #[test]
    fn broken_input_ends_the_stream_without_a_panic() {
        for x in ["<a", "<a b=\"unterminated", "<!-- never closed", "<![CDATA[ open", "<", "</", "<a></", "text only", "", "<a>\u{0}</a>", "<<<>>>"] {
            let _ = events(x);
        }
        assert_eq!(events("<a></a>garbage"), vec![start("a", &[]), end("a"), Event::Text("garbage".into())]);
    }

    #[test]
    fn a_huge_text_and_many_elements() {
        let mut x = String::from("<r>");
        for i in 0..20000 { x.push_str(&format!("<i n=\"{i}\">item {i}</i>")); }
        x.push_str("</r>");
        let n = events(&x).iter().filter(|e| matches!(e, Event::Start { .. })).count();
        assert_eq!(n, 20001);
    }
}
