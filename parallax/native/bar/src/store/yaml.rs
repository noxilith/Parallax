//! The part of YAML that Debian's AppStream files (DEP-11) use, read into `serde_json::Value`:
//! block mappings and sequences by indentation (a sequence may sit at the same indent as its key),
//! plain, 'single' and "double" quoted scalars (a quoted or plain one may run over several lines),
//! `>`, `>-`, `|` and `|-` block scalars, comments, `[]` and `{}`. Not: anchors, tags, flow collections
//! with content, complex keys, multiple documents (the caller splits at `---`). Input that does not fit
//! gives a `Value::Null` for the part, never a panic.

use serde_json::{Map, Number, Value};

/// the document's top value
pub fn parse(text: &str) -> Value {
    let lines: Vec<String> = text.lines().map(|l| l.trim_end_matches('\r').to_string()).collect();
    let mut p = P { lines, i: 0 };
    p.node(0)
}

struct P { lines: Vec<String>, i: usize }

fn indent_of(l: &str) -> usize { l.len() - l.trim_start_matches(' ').len() }

impl P {
    /// the next line that is neither blank nor a comment: its index
    fn next_sig(&self) -> Option<usize> {
        (self.i..self.lines.len()).find(|&k| { let t = self.lines[k].trim(); !t.is_empty() && !t.starts_with('#') })
    }

    /// a node whose lines are indented at least `min`
    fn node(&mut self, min: usize) -> Value {
        let Some(k) = self.next_sig() else { return Value::Null };
        let ind = indent_of(&self.lines[k]);
        if ind < min { return Value::Null; }
        self.i = k;
        let t = self.lines[k][ind..].to_string();
        if t == "-" || t.starts_with("- ") { return self.seq(ind); }
        if split_key(&t).is_some() { return self.map(ind); }
        // a lone scalar
        self.i = k + 1;
        scalar(&t)
    }

    fn map(&mut self, ind: usize) -> Value {
        let mut m = Map::new();
        while let Some(k) = self.next_sig() {
            if indent_of(&self.lines[k]) != ind { break; }
            let t = self.lines[k][ind..].to_string();
            if t == "-" || t.starts_with("- ") { break; }
            let Some((key, rest)) = split_key(&t) else { break };
            self.i = k + 1;
            let v = self.value(ind, rest.trim(), ind + 1, true);
            if m.len() < 5000 { m.insert(key, v); }
        }
        Value::Object(m)
    }

    fn seq(&mut self, ind: usize) -> Value {
        let mut v = Vec::new();
        while let Some(k) = self.next_sig() {
            if indent_of(&self.lines[k]) != ind { break; }
            let t = self.lines[k][ind..].to_string();
            if !(t == "-" || t.starts_with("- ")) { break; }
            let after = t[1..].trim_start();
            let off = t.len() - after.len();
            self.i = k + 1;
            let item = if after.is_empty() {
                self.node(ind + 1)
            } else if split_key(after).is_some() && !after.starts_with(['"', '\'']) {
                // (a mapping starting on the dash's line: its other keys line up with its first)
                self.lines[k] = format!("{}{}", " ".repeat(ind + off), after);
                self.i = k;
                self.map(ind + off)
            } else if after.starts_with('>') || after.starts_with('|') {
                self.block(ind, after)
            } else {
                self.scalar_lines(ind, after)
            };
            if v.len() < 20000 { v.push(item); }
        }
        Value::Array(v)
    }

    /// what follows `key:` (`rest`), the key being at `ind`
    fn value(&mut self, ind: usize, rest: &str, child_min: usize, in_map: bool) -> Value {
        if rest.is_empty() {
            let Some(k) = self.next_sig() else { return Value::Null };
            let ni = indent_of(&self.lines[k]);
            if ni >= child_min { return self.node(child_min); }
            // (a sequence may sit at its key's own indent)
            if in_map && ni == ind { let t = &self.lines[k][ni..]; if t == "-" || t.starts_with("- ") { self.i = k; return self.seq(ind); } }
            return Value::Null;
        }
        if rest.starts_with('>') || rest.starts_with('|') { return self.block(ind, rest); }
        self.scalar_lines(ind, rest)
    }

    /// a block scalar: the following lines indented more than `ind`, as they are (blank lines kept)
    fn block(&mut self, ind: usize, _header: &str) -> Value {
        let mut out: Vec<String> = Vec::new();
        let mut base: Option<usize> = None;
        while self.i < self.lines.len() {
            let l = &self.lines[self.i];
            if l.trim().is_empty() { out.push(String::new()); self.i += 1; continue; }
            let li = indent_of(l);
            if li <= ind { break; }
            let b = *base.get_or_insert(li);
            out.push(l[li.min(b)..].to_string());
            self.i += 1;
        }
        while out.last().is_some_and(|l| l.is_empty()) { out.pop(); }
        Value::String(out.join("\n"))
    }

    /// a one-line scalar, continued on the following more-indented lines if it is plain or an unclosed quote
    fn scalar_lines(&mut self, ind: usize, first: &str) -> Value {
        let mut text = first.to_string();
        let q = text.chars().next().filter(|c| *c == '"' || *c == '\'');
        let closed = |t: &str, q: char| t.len() > 1 && closes(t, q);
        if let Some(q) = q {
            while !closed(&text, q) && self.i < self.lines.len() {
                let l = self.lines[self.i].trim().to_string();
                self.i += 1;
                text.push(' ');
                text.push_str(&l);
            }
            return scalar(&text);
        }
        while let Some(l) = self.lines.get(self.i) {
            if l.trim().is_empty() || indent_of(l) <= ind || l.trim_start().starts_with('#') { break; }
            text.push(' ');
            text.push_str(l.trim());
            self.i += 1;
        }
        scalar(&strip_comment(&text))
    }
}

/// does the quoted text close with its quote (a doubled quote in a single-quoted one does not count)
fn closes(t: &str, q: char) -> bool {
    let b: Vec<char> = t.chars().collect();
    let mut i = 1;
    while i < b.len() {
        if q == '"' && b[i] == '\\' { i += 2; continue; }
        if b[i] == q {
            if q == '\'' && b.get(i + 1) == Some(&'\'') { i += 2; continue; }
            return i == b.len() - 1 || b[i + 1..].iter().all(|c| c.is_whitespace()) || b[i + 1..].iter().collect::<String>().trim_start().starts_with('#');
        }
        i += 1;
    }
    false
}

fn strip_comment(t: &str) -> String {
    match t.find(" #") { Some(i) => t[..i].trim_end().to_string(), None => t.to_string() }
}

/// `key: rest` (or `key:` alone): the key, unquoted, and what follows the colon
fn split_key(t: &str) -> Option<(String, String)> {
    if t.starts_with(['"', '\'']) {
        let q = t.chars().next()?;
        let mut i = 1;
        let b: Vec<char> = t.chars().collect();
        while i < b.len() {
            if q == '"' && b[i] == '\\' { i += 2; continue; }
            if b[i] == q { break; }
            i += 1;
        }
        if i >= b.len() { return None; }
        let key: String = b[1..i].iter().collect();
        let rest: String = b[i + 1..].iter().collect();
        let rest = rest.strip_prefix(':')?;
        if !(rest.is_empty() || rest.starts_with(' ')) { return None; }
        return Some((key, rest.to_string()));
    }
    // (the first ": " or a colon at the end; a value's own colons come later)
    let i = if let Some(i) = t.find(": ") { i } else if t.ends_with(':') { t.len() - 1 } else { return None };
    let key = &t[..i];
    if key.is_empty() || key.starts_with(['{', '[', '&', '*', '!', '|', '>', '%', '@', '`']) || key.contains(" #") { return None; }
    Some((key.to_string(), t[i + 1..].to_string()))
}

fn scalar(t: &str) -> Value {
    let t = t.trim();
    if t.is_empty() || t == "~" || t == "null" { return Value::Null; }
    if t == "[]" { return Value::Array(vec![]); }
    if t == "{}" { return Value::Object(Map::new()); }
    if let Some(inner) = t.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) { return Value::String(inner.replace("''", "'")); }
    if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 { return Value::String(unescape(&t[1..t.len() - 1])); }
    if t == "true" { return Value::Bool(true); }
    if t == "false" { return Value::Bool(false); }
    if !t.is_empty() && t.len() < 19 && (t.chars().all(|c| c.is_ascii_digit()) || (t.starts_with('-') && t.len() > 1 && t[1..].chars().all(|c| c.is_ascii_digit()))) {
        if let Ok(n) = t.parse::<i64>() { return Value::Number(Number::from(n)); }
    }
    Value::String(t.to_string())
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut c = s.chars();
    while let Some(ch) = c.next() {
        if ch != '\\' { out.push(ch); continue; }
        match c.next() {
            Some('n') => out.push('\n'), Some('t') => out.push('\t'), Some('"') => out.push('"'), Some('\\') => out.push('\\'), Some('/') => out.push('/'),
            Some('u') => { let h: String = c.by_ref().take(4).collect(); if let Some(x) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) { out.push(x); } }
            Some(o) => { out.push('\\'); out.push(o); }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_and_scalars() {
        let v = parse("Type: desktop-application\nID: org.gnome.gitg\nVersion: '1.0'\nWidth: 48\nOn: true\nNothing:\nQuoted: \"a \\\"b\\\"\\n\"\nEmpty: []\n");
        assert_eq!(v, json!({"Type": "desktop-application", "ID": "org.gnome.gitg", "Version": "1.0", "Width": 48, "On": true, "Nothing": null, "Quoted": "a \"b\"\n", "Empty": []}));
    }

    #[test]
    fn nested_maps_and_a_sequence_at_the_keys_indent() {
        let v = parse("Name:\n  C: gitg\n  de: gitg 2\nCategories:\n- Office\n- Finance\nIcon:\n  cached:\n  - name: a.png\n    width: 48\n  - name: b.png\n    width: 64\n  stock: homebank\n");
        assert_eq!(v["Name"], json!({"C": "gitg", "de": "gitg 2"}));
        assert_eq!(v["Categories"], json!(["Office", "Finance"]));
        assert_eq!(v["Icon"]["cached"], json!([{"name": "a.png", "width": 48}, {"name": "b.png", "width": 64}]));
        assert_eq!(v["Icon"]["stock"], "homebank");
    }

    #[test]
    fn block_scalars() {
        let v = parse("Description:\n  C: >-\n    <p>First line\n    second line</p>\n\n    <ul>\n      <li>x</li>\n    </ul>\n  de: >-\n    <p>Eins</p>\nNext: 1\n");
        assert_eq!(v["Description"]["C"], "<p>First line\nsecond line</p>\n\n<ul>\n  <li>x</li>\n</ul>");
        assert_eq!(v["Description"]["de"], "<p>Eins</p>");
        assert_eq!(v["Next"], 1);
    }

    #[test]
    fn plain_and_quoted_scalars_over_several_lines() {
        let v = parse("A: this is a long plain\n  scalar that was wrapped\nB: 'a quoted one\n  that went on'\nC: x\n");
        assert_eq!(v["A"], "this is a long plain scalar that was wrapped");
        assert_eq!(v["B"], "a quoted one that went on");
        assert_eq!(v["C"], "x");
    }

    #[test]
    fn colons_in_values_and_odd_keys() {
        let v = parse("Url:\n  homepage: https://wiki.gnome.org/Apps/Gitg\nName:\n  en@quot: x\n  zh-Hant-TW: y\n  ko: 기트지\nSummary: 'Interface: grafica'\n");
        assert_eq!(v["Url"]["homepage"], "https://wiki.gnome.org/Apps/Gitg");
        assert_eq!(v["Name"]["en@quot"], "x");
        assert_eq!(v["Name"]["ko"], "기트지");
        assert_eq!(v["Summary"], "Interface: grafica");
    }

    #[test]
    fn comments_and_blank_lines() {
        let v = parse("# a comment\nA: 1 # trailing\n\nB:\n  # inside\n  C: 2\n");
        assert_eq!(v, json!({"A": 1, "B": {"C": 2}}));
    }

    #[test]
    fn a_list_of_scalars_and_of_mappings_with_nested_lists() {
        let v = parse("Screenshots:\n- default: true\n  caption:\n    C: Main\n  thumbnails:\n  - url: a/b.png\n    width: 752\n  source-image:\n    url: a/c.png\n- caption:\n    C: Second\nKeywords:\n  C:\n  - finance\n  - money\n");
        assert_eq!(v["Screenshots"][0]["default"], true);
        assert_eq!(v["Screenshots"][0]["thumbnails"][0]["width"], 752);
        assert_eq!(v["Screenshots"][0]["source-image"]["url"], "a/c.png");
        assert_eq!(v["Screenshots"][1]["caption"]["C"], "Second");
        assert_eq!(v["Keywords"]["C"], json!(["finance", "money"]));
    }

    #[test]
    fn rubbish_is_survived() {
        for t in ["", "\n\n", ":", "- ", "a: [1, 2", "'unclosed", "\"\\", "  - x\n a: b", "k: >\n", "\t\tx: y", "a:\n  - b:\n -c", "{{{", "key: &anchor value"] { let _ = parse(t); }
    }
}
