//! The vault's text rules (sync-format.md sections 3 and 4): IDs, times, hashes, Unicode
//! normalisation and the strict front matter grammar that the iPhone and iPad apps read too.
//! Pure: no files, no database, no clock except where a function says so.

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

/// The format level this app reads and writes (section 13)
pub const LEVEL: i64 = 1;

pub const NOTE_LIMIT: usize = 2 * 1024 * 1024;
/// The most keys one level of a file's front matter may have (a note has about twenty)
const MOST_KEYS: usize = 500;
pub const SIDECAR_LIMIT: usize = 20 * 1024 * 1024;
pub const PERSON_LIMIT: usize = 256 * 1024;
pub const SMALL_LIMIT: usize = 16 * 1024;

const BASE32: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A ULID from a time in milliseconds and ten random bytes: 26 Crockford characters
pub fn ulid_from(millis: u64, random: [u8; 10]) -> String {
    let mut n: u128 = u128::from(millis & 0xFFFF_FFFF_FFFF) << 80;
    for (i, byte) in random.iter().enumerate() {
        n |= u128::from(*byte) << (8 * (9 - i));
    }
    let mut out = String::with_capacity(26);
    for k in (0..26).rev() {
        out.push(BASE32[((n >> (5 * k)) & 31) as usize] as char);
    }
    out
}

/// A new ULID for something made at `millis`
pub fn new_ulid(millis: u64) -> String {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    let mut random = [0u8; 10];
    random.copy_from_slice(&bytes[..10]);
    ulid_from(millis, random)
}

/// 26 Crockford characters whose first fits in 48 bits of time
pub fn is_ulid(text: &str) -> bool {
    text.len() == 26 && text.as_bytes()[0] <= b'7' && text.bytes().all(|b| BASE32.contains(&b))
}

/// `dev-` and eight lowercase hex characters
pub fn is_device(text: &str) -> bool {
    match text.strip_prefix("dev-") {
        Some(hex) => hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        None => false,
    }
}

pub fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest.iter() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// `2026-11-01T15:42:10.123Z`
pub fn stamp(t: DateTime<Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

pub fn now_stamp() -> String {
    stamp(Utc::now())
}

/// A time as the library or a vault file holds it, in any of the shapes either app wrote
pub fn read_time(text: &str) -> Option<DateTime<Utc>> {
    crate::library::parse_time(text)
}

/// A stored time in the vault's shape, or None when it cannot be read
pub fn as_stamp(text: Option<&str>) -> Option<String> {
    text.and_then(read_time).map(stamp)
}

pub fn nfc(text: &str) -> String {
    text.nfc().collect()
}

/// Letter case folded for names that must not collide on Windows and macOS
pub fn folded(text: &str) -> String {
    nfc(text).chars().flat_map(char::to_lowercase).collect()
}

/// Invisible characters that could hide in a name or turn it around
pub fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// A name or title from a vault file as one clean line, at most `max` characters
pub fn one_line(text: &str, max: usize) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| w.chars().filter(|c| !invisible(*c)).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ").chars().take(max).collect::<String>().trim().to_string()
}

// ===== Front matter (section 4) =====

/// One value in front matter
#[derive(Debug, Clone, PartialEq)]
pub enum Fm {
    Text(String),
    Int(i64),
    Bool(bool),
    Null,
    List(Vec<Fm>),
    Map(Vec<(String, Fm)>),
}

impl Fm {
    /// A string, normalised to NFC as every writer must
    pub fn text(s: &str) -> Fm {
        Fm::Text(nfc(s))
    }
    pub fn maybe(s: Option<&str>) -> Fm {
        s.map_or(Fm::Null, Fm::text)
    }
    pub fn int(n: Option<i64>) -> Fm {
        n.map_or(Fm::Null, Fm::Int)
    }
    pub fn field(&self, key: &str) -> Option<&Fm> {
        match self {
            Fm::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_text(&self) -> Option<&str> {
        if let Fm::Text(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn as_int(&self) -> Option<i64> {
        if let Fm::Int(n) = self {
            Some(*n)
        } else {
            None
        }
    }
}

/// Why a file was not accepted. Never quotes the file's text: it can hold a title, and the
/// message may reach a log.
#[derive(Debug, Clone, PartialEq)]
pub struct Invalid(pub &'static str);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

pub type Parsed<T> = Result<T, Invalid>;

fn no<T>(why: &'static str) -> Parsed<T> {
    Err(Invalid(why))
}

/// A double-quoted string with only the escapes the grammar allows (never `\/`)
pub fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The value on the same line as its key, when it fits there
fn inline(value: &Fm) -> Option<String> {
    Some(match value {
        Fm::Text(s) => quoted(s),
        Fm::Int(n) => n.to_string(),
        Fm::Bool(b) => b.to_string(),
        Fm::Null => "null".to_string(),
        Fm::List(items) if items.is_empty() => "[]".to_string(),
        Fm::Map(entries) if entries.is_empty() => "{}".to_string(),
        _ => return None,
    })
}

fn emit_map(out: &mut String, entries: &[(String, Fm)], indent: usize, dash: Option<&str>) {
    for (n, (key, value)) in entries.iter().enumerate() {
        match (n, dash) {
            (0, Some(d)) => out.push_str(d),
            _ => out.push_str(&" ".repeat(indent)),
        }
        out.push_str(key);
        out.push(':');
        match inline(value) {
            Some(text) => {
                out.push(' ');
                out.push_str(&text);
                out.push('\n');
            }
            None => {
                out.push('\n');
                emit_nested(out, value, indent + 2);
            }
        }
    }
}

fn emit_nested(out: &mut String, value: &Fm, indent: usize) {
    match value {
        Fm::Map(entries) => emit_map(out, entries, indent, None),
        Fm::List(items) => {
            let dash = format!("{}- ", " ".repeat(indent));
            for item in items {
                if let Fm::Map(entries) = item {
                    if !entries.is_empty() {
                        emit_map(out, entries, indent + 2, Some(&dash));
                        continue;
                    }
                }
                out.push_str(&dash);
                out.push_str(&inline(item).unwrap_or_else(|| "null".into()));
                out.push('\n');
            }
        }
        _ => {}
    }
}

/// `---`, the entries in the order given, `---`, then the body exactly as it is
pub fn compose(entries: &[(String, Fm)], body: &str) -> String {
    let mut out = String::from("---\n");
    emit_map(&mut out, entries, 0, None);
    out.push_str("---\n");
    out.push_str(body);
    out
}

struct Row<'a> {
    depth: usize,
    text: &'a str,
}

fn good_key(key: &str) -> bool {
    let mut chars = key.chars();
    matches!(chars.next(), Some('a'..='z')) && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn unquote(raw: &str) -> Parsed<String> {
    let inner = &raw[1..raw.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            return no("a quote inside a string must be escaped");
        }
        if c.is_control() {
            return no("a control character must be escaped");
        }
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                let code = if hex.len() == 4 && hex.chars().all(|h| h.is_ascii_hexdigit()) { u32::from_str_radix(&hex, 16).ok() } else { None };
                match code.and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => return no("a \\u escape is not valid"),
                }
            }
            _ => return no("that escape is not allowed"),
        }
    }
    Ok(out)
}

fn scalar(raw: &str) -> Parsed<Fm> {
    match raw {
        "true" => return Ok(Fm::Bool(true)),
        "false" => return Ok(Fm::Bool(false)),
        "null" => return Ok(Fm::Null),
        "[]" => return Ok(Fm::List(Vec::new())),
        "{}" => return Ok(Fm::Map(Vec::new())),
        _ => {}
    }
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        return unquote(raw).map(Fm::Text);
    }
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        return raw.parse::<i64>().map(Fm::Int).or(no("a number is too large"));
    }
    no("a value is not allowed by the grammar")
}

/// `key: value`, or `key:` with the value on the lines below
fn entry(text: &str) -> Parsed<(&str, Option<&str>)> {
    let Some(colon) = text.find(':') else { return no("expected key: value") };
    let key = &text[..colon];
    if !good_key(key) {
        return no("a key is not allowed");
    }
    let rest = &text[colon + 1..];
    if rest.is_empty() {
        return Ok((key, None));
    }
    match rest.strip_prefix(' ') {
        Some(v) if !v.is_empty() && !v.starts_with(' ') => Ok((key, Some(v))),
        _ => no("one space must follow the colon"),
    }
}

struct Reader<'a> {
    rows: Vec<Row<'a>>,
    at: usize,
}

impl<'a> Reader<'a> {
    fn below(&mut self, depth: usize) -> Parsed<Fm> {
        match self.rows.get(self.at) {
            Some(r) if r.depth == depth && r.text.starts_with("- ") => self.list(depth),
            Some(r) if r.depth == depth => self.map(depth, None),
            _ => no("an empty value must be written [] or {}"),
        }
    }

    fn map(&mut self, depth: usize, first: Option<&'a str>) -> Parsed<Fm> {
        let mut entries: Vec<(String, Fm)> = Vec::new();
        let mut next = first;
        loop {
            let text = match next.take() {
                Some(t) => t,
                None => match self.rows.get(self.at) {
                    Some(r) if r.depth == depth && !r.text.starts_with("- ") => {
                        self.at += 1;
                        r.text
                    }
                    Some(r) if r.depth > depth => return no("unexpected indentation"),
                    _ => break,
                },
            };
            let (key, value) = entry(text)?;
            if entries.len() >= MOST_KEYS {
                return no("too many keys");
            }
            if entries.iter().any(|(k, _)| k == key) {
                return no("a key appears twice");
            }
            let value = match value {
                Some(v) => scalar(v)?,
                None => self.below(depth + 2)?,
            };
            entries.push((key.to_string(), value));
        }
        Ok(Fm::Map(entries))
    }

    fn list(&mut self, depth: usize) -> Parsed<Fm> {
        let mut items = Vec::new();
        while let Some(r) = self.rows.get(self.at) {
            if r.depth != depth || !r.text.starts_with("- ") {
                if r.depth > depth {
                    return no("unexpected indentation");
                }
                break;
            }
            self.at += 1;
            let rest = &r.text[2..];
            let is_entry = !rest.starts_with('"') && rest.find(':').is_some_and(|c| good_key(&rest[..c]));
            items.push(if is_entry { self.map(depth + 2, Some(rest))? } else { scalar(rest)? });
        }
        Ok(Fm::List(items))
    }
}

/// A file's front matter entries and its body, exactly as the grammar allows. A byte order
/// mark and CRLF line endings are accepted; the body is returned byte for byte.
pub fn split(text: &str) -> Parsed<(Vec<(String, Fm)>, String)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else {
        return no("the file has no front matter");
    };
    let mut rows = Vec::new();
    let mut used = 0;
    let mut closed = None;
    for raw in rest.split_inclusive('\n') {
        used += raw.len();
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line == "---" {
            closed = Some(used);
            break;
        }
        if line.contains('\t') {
            return no("tabs are not allowed");
        }
        if line.trim().is_empty() {
            return no("blank lines are not allowed in front matter");
        }
        let depth = line.len() - line.trim_start_matches(' ').len();
        if depth % 2 == 1 {
            return no("indentation is two spaces a level");
        }
        rows.push(Row { depth, text: &line[depth..] });
    }
    let Some(end) = closed else { return no("the front matter is not closed") };
    let count = rows.len();
    let mut reader = Reader { rows, at: 0 };
    let Fm::Map(entries) = reader.map(0, None)? else { return no("front matter is a map") };
    if reader.at != count {
        return no("a line in the front matter is out of place");
    }
    Ok((entries, rest[end..].to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ulids_put_time_first() {
        let id = ulid_from(0x0191_2C40_0000, [0; 10]);
        assert!(is_ulid(&id));
        assert!(id.ends_with("0000000000000000"));
        assert!(new_ulid(5) < new_ulid(6));
        for bad in ["01JC90A2T8N4Y6B3D7F1GHKQ5I", "01jc90a2t8n4y6b3d7f1ghkq5s", "81JC90A2T8N4Y6B3D7F1GHKQ5S", "short"] {
            assert!(!is_ulid(bad), "{bad}");
        }
        assert!(is_device("dev-0a1b2c3d"));
        assert!(!is_device("dev-0A1B2C3D") && !is_device("dev-0a1b2c3") && !is_device("phone-0a1b2c3d"));
    }

    #[test]
    fn stamps_have_milliseconds_and_a_z() {
        assert_eq!(as_stamp(Some("2026-08-05 16:30:00")).unwrap(), "2026-08-05T16:30:00.000Z");
        assert_eq!(as_stamp(Some("2026-11-02T15:05:07.5+01:00")).unwrap(), "2026-11-02T14:05:07.500Z");
        assert_eq!(as_stamp(Some("soon")), None);
    }

    #[test]
    fn writing_then_reading_gives_the_same_entries() {
        let entries = vec![
            ("quire".to_string(), Fm::Int(1)),
            ("title".to_string(), Fm::text("A \"quoted\" title\twith\\ and \u{1}")),
            ("tags".to_string(), Fm::List(vec![])),
            ("speakers".to_string(), Fm::List(vec![Fm::Map(vec![("slot".into(), Fm::Int(1)), ("person".into(), Fm::Null)]), Fm::text("x: y")])),
            ("audio".to_string(), Fm::Map(vec![("state".into(), Fm::text("none")), ("deep".into(), Fm::Map(vec![("ok".into(), Fm::Bool(true))]))])),
            ("empty".to_string(), Fm::Map(vec![])),
        ];
        let text = compose(&entries, "\nbody\r\n");
        assert!(text.contains("speakers:\n  - slot: 1\n    person: null\n  - \"x: y\"\n"));
        assert!(text.contains("\\u0001"));
        let (back, body) = split(&text).unwrap();
        assert_eq!(back, entries);
        assert_eq!(body, "\nbody\r\n");
    }

    #[test]
    fn everything_outside_the_grammar_is_refused() {
        assert!(split("---\nquire: 1\n---\n").is_ok());
        for bad in [
            "---\na: 1\na: 2\n---\n",
            "---\na: \"x\\/y\"\n---\n",
            "---\na: &anchor 1\n---\n",
            "---\na: !!str 1\n---\n",
            "---\na:\t1\n---\n",
            "---\na: [1, 2]\n---\n",
            "---\na: 1.5\n---\n",
            "---\na: yes\n---\n",
            "---\na:\n   b: 1\n---\n",
            "---\na: 1\n",
            "---\nA: 1\n---\n",
            "---\na: 1 # note\n---\n",
            "---\na: |\n  text\n---\n",
            "---\na: \"open\n---\n",
            "---\na:  1\n---\n",
            "---\n\na: 1\n---\n",
            "---\na:\n---\n",
            "no front matter",
        ] {
            assert!(split(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_mark_and_crlf_are_read() {
        let (entries, body) = split("\u{feff}---\r\nquire: 1\r\n---\r\nbody\r\n").unwrap();
        assert_eq!(entries, vec![("quire".to_string(), Fm::Int(1))]);
        assert_eq!(body, "body\r\n");
    }

    #[test]
    fn one_line_names_drop_hidden_characters() {
        assert_eq!(one_line("  Pond\u{200B} \n watch\u{202E} ", 80), "Pond watch");
        assert_eq!(one_line("abcdef", 3), "abc");
    }
}
