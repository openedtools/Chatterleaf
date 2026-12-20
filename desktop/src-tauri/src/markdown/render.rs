//! One meeting as a Markdown file for Obsidian and other notes apps: front matter, the person's
//! notes, the summary and the transcript. The same bytes as the earlier app writes, so the two
//! never take turns rewriting a file.
//!
//! Text from a meeting is made inert first: no images, raw HTML, script links or query blocks
//! (Obsidian's Dataview runs those). A readable pass escapes only what is risky; when the result
//! still parses with anything live in it, every Markdown character is escaped instead.

use chrono::NaiveDateTime;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use unicode_normalization::UnicodeNormalization;

const NAME_UNITS: usize = 80;
const NOT_IN_NAMES: [char; 13] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*', '#', '^', '[', ']'];
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5",
    "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub start: f64,
    pub end: f64,
    pub speaker: Option<String>,
    pub text: String,
}

/// What a meeting's file is made from
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub id: String,
    pub title: String,
    /// When it was recorded, in this computer's time zone
    pub when: NaiveDateTime,
    pub folder: Option<String>,
    pub notes: Option<String>,
    pub summary: Option<String>,
    pub lines: Vec<Said>,
}

fn filled(text: &Option<String>) -> Option<&str> {
    text.as_deref().filter(|t| !t.trim().is_empty())
}

impl Page {
    /// Nothing to write yet: no notes, no summary, no words
    pub fn is_empty(&self) -> bool {
        filled(&self.notes).is_none() && filled(&self.summary).is_none() && self.lines.iter().all(|l| l.text.trim().is_empty())
    }
}

fn trim_edges(name: &str) -> &str {
    name.trim_start_matches(['.', '_', ' ']).trim_end_matches(['.', ' '])
}

/// A title or folder as a file or folder name every system and Obsidian accept
pub fn clean_name(name: &str, fallback: &str) -> String {
    let kept: String = name
        .nfc()
        .filter_map(|c| if c.is_whitespace() { Some(' ') } else if c.is_control() || NOT_IN_NAMES.contains(&c) { None } else { Some(c) })
        .collect();
    let single = kept.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let mut name = trim_edges(&single).to_string();
    let mut units = 0;
    if let Some((cut, _)) = name.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units > NAME_UNITS
    }) {
        name.truncate(cut);
    }
    let mut name = trim_edges(&name).to_string();
    if name.is_empty() {
        name = fallback.to_string();
    }
    if RESERVED.contains(&name.split('.').next().unwrap_or("").to_ascii_uppercase().as_str()) {
        name = format!("{name} {}", fallback.to_lowercase());
    }
    name
}

/// `2026-11-12 1000 Pond committee`
pub fn stem(page: &Page) -> String {
    format!("{} {}", page.when.format("%Y-%m-%d %H%M"), clean_name(&page.title, "Meeting"))
}

pub fn folder_dir(page: &Page) -> Option<String> {
    page.folder.as_deref().filter(|f| !f.trim().is_empty()).map(|f| clean_name(f, "Folder"))
}

/// The name for the `n`th file with one stem: `name.md`, then `name (2).md`
pub fn file_name(stem: &str, n: u32) -> String {
    if n <= 1 {
        format!("{stem}.md")
    } else {
        format!("{stem} ({n}).md")
    }
}

/// `mm:ss`, or `h:mm:ss` from an hour on
pub fn clock(seconds: f64) -> String {
    let all = if seconds.is_finite() && seconds > 0.0 { seconds.floor() as u64 } else { 0 };
    let (h, m, s) = (all / 3600, (all % 3600) / 60, all % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn speaker_text(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(c, '*' | '[' | ']' | '_' | '`'))
        .collect::<String>()
        .split(' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn speakers(page: &Page) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in page.lines.iter().filter_map(|l| l.speaker.as_deref()).map(speaker_text).filter(|n| !n.is_empty()) {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

fn front_matter(page: &Page) -> String {
    let q = crate::vault::text::quoted;
    let mut out = String::from("---\n");
    out.push_str(&format!("title: {}\n", q(page.title.trim())));
    out.push_str(&format!("date: {}\n", q(&page.when.format("%Y-%m-%dT%H:%M:%S").to_string())));
    let seconds = page.lines.iter().map(|l| l.end.max(l.start)).filter(|s| s.is_finite()).fold(0.0_f64, f64::max);
    if seconds > 0.0 {
        out.push_str(&format!("duration: {}\n", q(&format!("{} min", ((seconds / 60.0).round() as u64).max(1)))));
    }
    if let Some(folder) = page.folder.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        out.push_str(&format!("folder: {}\n", q(folder)));
    }
    let names = speakers(page);
    if !names.is_empty() {
        out.push_str("speakers:\n");
        for name in names {
            out.push_str(&format!("  - {}\n", q(&name)));
        }
    }
    out.push_str("tags:\n  - \"meeting\"\n");
    out.push_str(&format!("quire_id: {}\n", q(&page.id)));
    out.push_str("---\n");
    out
}

fn body(page: &Page, strict: bool) -> String {
    let inert = |t: &str| if strict { escape_lines(t) } else { make_inert(t) };
    let mut out = String::new();
    for (heading, part) in [("My notes", filled(&page.notes)), ("Summary", filled(&page.summary))] {
        if let Some(text) = part {
            out.push_str(&format!("\n## {heading}\n\n"));
            out.push_str(inert(&text.replace("\r\n", "\n").replace('\r', "\n")).trim_matches('\n'));
            out.push('\n');
        }
    }
    let lines: Vec<String> = page
        .lines
        .iter()
        .filter(|l| !l.text.trim().is_empty())
        .map(|l| {
            let words = inert(&l.text.split_whitespace().collect::<Vec<_>>().join(" "));
            match l.speaker.as_deref().map(speaker_text).filter(|n| !n.is_empty()) {
                Some(name) => format!("**{}** [{}] {words}", escape_all(&name), clock(l.start)),
                None => format!("[{}] {words}", clock(l.start)),
            }
        })
        .collect();
    if !lines.is_empty() {
        out.push_str("\n## Transcript\n\n");
        out.push_str(&lines.join("\n\n"));
        out.push('\n');
    }
    out
}

/// The whole file
pub fn render(page: &Page) -> String {
    let mut text = body(page, false);
    if !is_inert(&text) {
        text = body(page, true);
    }
    front_matter(page) + &text
}

fn script_target(url: &str) -> bool {
    let url: String = url.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect::<String>().to_ascii_lowercase();
    ["javascript:", "vbscript:", "data:"].iter().any(|s| url.starts_with(s))
}

/// Inline code that Dataview would run (`= ...` or `$= ...`)
fn query_code(code: &str) -> bool {
    let code = code.trim_start();
    code.starts_with('=') || code.starts_with("$=")
}

/// Nothing in it would show an image, run HTML, follow a script link or run a query
pub fn is_inert(markdown: &str) -> bool {
    if markdown.match_indices("![[").any(|(i, _)| !markdown[..i].ends_with('\\')) {
        return false;
    }
    Parser::new_ext(markdown, Options::all()).all(|e| match e {
        Event::Html(_) | Event::InlineHtml(_) | Event::Start(Tag::Image { .. }) => false,
        Event::Start(Tag::Link { dest_url, .. }) => !script_target(&dest_url),
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => info.trim().is_empty() || info.trim() == "text",
        Event::Code(code) => !query_code(&code),
        _ => true,
    })
}

fn escape_all(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        if matches!(c, '\\' | '`' | '~' | '<' | '>' | '!' | '[' | ']' | '*' | '_' | '#' | '|' | '=' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Every Markdown character escaped, line by line; `<br>` becomes a space
pub fn escape_lines(markdown: &str) -> String {
    markdown.split('\n').map(|line| escape_all(&breaks(line, " "))).collect::<Vec<_>>().join("\n")
}

/// The readable pass, or the strict one when the readable one is not enough
pub fn make_inert(markdown: &str) -> String {
    let readable = readable(markdown);
    if is_inert(&readable) {
        readable
    } else {
        escape_lines(markdown)
    }
}

/// Fenced blocks keep their text but lose their language (so `dataviewjs` becomes `text`);
/// other lines have their risky characters escaped
fn readable(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len() + 16);
    let mut fence: Option<(char, usize)> = None;
    for (i, line) in markdown.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        let rest = &line[indent..];
        let mark = rest.chars().next().filter(|c| *c == '`' || *c == '~');
        let run = mark.map_or(0, |m| rest.chars().take_while(|c| *c == m).count());
        let info = mark.map_or("", |m| rest.trim_start_matches(m).trim());
        match fence {
            Some((m, n)) => {
                out.push_str(line);
                if indent <= 3 && mark == Some(m) && run >= n && info.is_empty() {
                    fence = None;
                }
            }
            None if indent <= 3 && run >= 3 && !(mark == Some('`') && info.contains('`')) => {
                let m = mark.unwrap_or('`');
                out.push_str(&line[..indent]);
                out.push_str(&m.to_string().repeat(run));
                if !info.is_empty() {
                    out.push_str("text");
                }
                fence = Some((m, run));
            }
            None => out.push_str(&escape_risky(&breaks(line, "\n"))),
        }
    }
    out
}

/// `<br>`, `<br/>` and `<br />` (any case) replaced by `with`
fn breaks(line: &str, with: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if !lower.contains("<br") {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let (mut copied, mut from) = (0, 0);
    while let Some(found) = lower[from..].find("<br") {
        let at = from + found;
        let after_br = lower[at + 3..].trim_start_matches(' ');
        let after_slash = after_br.strip_prefix('/').unwrap_or(after_br);
        match after_slash.strip_prefix('>') {
            Some(after) => {
                let end = lower.len() - after.len();
                out.push_str(&line[copied..at]);
                out.push_str(with);
                copied = end;
                from = end;
            }
            None => from = at + 3,
        }
    }
    out.push_str(&line[copied..]);
    out
}

/// Escapes the start of a tag, an image, a script link and query code; keeps other code as is
fn escape_risky(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            out.push(c);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '`' {
            let run = chars[i..].iter().take_while(|x| **x == '`').count();
            let after: String = chars[i + run..].iter().collect();
            if query_code(&after) {
                out.push_str(&"\\`".repeat(run));
                i += run;
                continue;
            }
            if let Some(close) = code_end(&chars, i + run, run) {
                out.extend(&chars[i..close + run]);
                i = close + run;
                continue;
            }
            out.extend(&chars[i..i + run]);
            i += run;
            continue;
        }
        let next = chars.get(i + 1).copied();
        let risky = match c {
            '<' => next.is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')),
            '!' => next == Some('['),
            '[' => script_link(&chars, i),
            _ => false,
        };
        if risky {
            out.push('\\');
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Where a run of `run` backticks closes the code that starts before `from`
fn code_end(chars: &[char], from: usize, run: usize) -> Option<usize> {
    let mut j = from;
    while j < chars.len() {
        if chars[j] == '`' {
            let n = chars[j..].iter().take_while(|x| **x == '`').count();
            if n == run {
                return Some(j);
            }
            j += n;
        } else {
            j += 1;
        }
    }
    None
}

/// `[text](javascript:...)` and the like, from the `[` at `open`
fn script_link(chars: &[char], open: usize) -> bool {
    let mut depth = 0;
    let mut j = open;
    while j < chars.len() {
        match chars[j] {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        j += 1;
    }
    if chars.get(j + 1) != Some(&'(') {
        return false;
    }
    let target: String = chars[j + 2..].iter().collect();
    script_target(target.trim_start().trim_start_matches('<'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(notes: &str) -> Page {
        Page {
            id: "meeting-x".into(),
            title: "Plot visit".into(),
            when: chrono::NaiveDate::from_ymd_opt(2026, 11, 2).unwrap().and_hms_opt(14, 5, 7).unwrap(),
            notes: Some(notes.into()),
            ..Default::default()
        }
    }

    #[test]
    fn names_are_safe_everywhere() {
        assert_eq!(clean_name("  Plans: Q1/Q2? #draft  ", "Meeting"), "Plans Q1Q2 draft");
        assert_eq!(clean_name("con", "Meeting"), "con meeting");
        assert_eq!(clean_name("...", "Folder"), "Folder");
        assert_eq!(stem(&page("x")), "2026-11-02 1405 Plot visit");
        assert_eq!(file_name("a", 3), "a (3).md");
        assert_eq!(clock(3725.9), "1:02:05");
    }

    #[test]
    fn nothing_live_survives() {
        for hostile in [
            "![x](https://example.com/a.png)",
            "<img src=x onerror=alert(1)>",
            "[go](javascript:alert(1))",
            "[go]( JaVaScRiPt:alert(1))",
            "```dataviewjs\ndv.list()\n```",
            "`= this.file.name`",
            "`$= dv.current()`",
            "![[secret.png]]",
            "<script>alert(1)</script>",
            "~~~dataview\nLIST\n~~~",
        ] {
            let out = render(&page(hostile));
            assert!(is_inert(&out[out.find("\n## ").unwrap()..]), "{hostile:?} -> {out}");
        }
        let kept = render(&page("Plain **bold** and [a link](https://example.com) and `code`"));
        assert!(kept.contains("Plain **bold** and [a link](https://example.com) and `code`"));
        assert!(render(&page("one<br>two<BR />three")).contains("one\ntwo\nthree"));
    }
}
