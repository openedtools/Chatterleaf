//! One meeting as a Markdown file for Obsidian and other notes apps: front matter, the person's
//! notes, the summary and the transcript. The bytes are the earlier app's (checked against files
//! it wrote), so the two apps never take turns rewriting a file.
//!
//! Meeting text may hold anything, so it is defused before it is written: no picture, raw HTML,
//! script link or Dataview query may survive. A gentle pass escapes only what could come alive;
//! if anything still would, every Markdown character in the text is escaped instead.

use chrono::NaiveDateTime;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use unicode_normalization::UnicodeNormalization;

/// File and folder names stay within 80 UTF-16 units (Windows counts them so)
const LONGEST_NAME: usize = 80;
const FORBIDDEN_IN_NAMES: &str = "<>:\"/\\|?*#^[]";
/// Names Windows keeps for devices, with or without an extension
const DEVICE_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5",
    "LPT6", "LPT7", "LPT8", "LPT9",
];
/// Characters the strict pass puts a backslash before
const MARKDOWN_SYNTAX: &str = "\\`~<>![]*_#|=$";
/// Characters left out of a speaker's name in the transcript
const NOT_IN_SPEAKERS: &str = "*[]_`";
/// Link targets that run something when clicked
const SCRIPT_SCHEMES: [&str; 3] = ["javascript:", "vbscript:", "data:"];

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

/// Text that has something besides spaces in it
fn non_blank(text: Option<&str>) -> Option<&str> {
    text.filter(|t| t.chars().any(|c| !c.is_whitespace()))
}

impl Page {
    /// Nothing to write yet: no notes, no summary, no words
    pub fn is_empty(&self) -> bool {
        non_blank(self.notes.as_deref()).is_none() && non_blank(self.summary.as_deref()).is_none() && !self.lines.iter().any(|l| non_blank(Some(&l.text)).is_some())
    }
}

/// Words joined by single spaces
fn single_spaced<'a>(words: impl Iterator<Item = &'a str>) -> String {
    words.filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// No leading dot, underscore or space, no trailing dot or space
fn without_loose_ends(name: &str) -> &str {
    name.trim_start_matches(['.', '_', ' ']).trim_end_matches(['.', ' '])
}

/// The longest start of `text` within `units` UTF-16 units
fn first_units(text: &str, units: usize) -> &str {
    let mut used = 0;
    for (at, c) in text.char_indices() {
        used += c.len_utf16();
        if used > units {
            return &text[..at];
        }
    }
    text
}

/// A title or folder as a file or folder name every system and Obsidian accept
pub fn clean_name(name: &str, fallback: &str) -> String {
    let mut spaced = String::with_capacity(name.len());
    for c in name.nfc() {
        match c {
            c if c.is_whitespace() => spaced.push(' '),
            c if c.is_control() || FORBIDDEN_IN_NAMES.contains(c) => {}
            c => spaced.push(c),
        }
    }
    let joined = single_spaced(spaced.split(' '));
    let short = without_loose_ends(first_units(without_loose_ends(&joined), LONGEST_NAME));
    let chosen = if short.is_empty() { fallback } else { short };
    let before_dot = chosen.split('.').next().unwrap_or_default().to_ascii_uppercase();
    if DEVICE_NAMES.contains(&before_dot.as_str()) {
        format!("{chosen} {}", fallback.to_lowercase())
    } else {
        chosen.to_string()
    }
}

/// `2026-11-12 1000 Pond committee`
pub fn stem(page: &Page) -> String {
    let when = page.when.format("%Y-%m-%d %H%M");
    format!("{when} {}", clean_name(&page.title, "Meeting"))
}

pub fn folder_dir(page: &Page) -> Option<String> {
    let folder = non_blank(page.folder.as_deref())?;
    Some(clean_name(folder, "Folder"))
}

/// The name for the `n`th file with one stem: `name.md`, then `name (2).md`
pub fn file_name(stem: &str, n: u32) -> String {
    match n {
        0 | 1 => format!("{stem}.md"),
        _ => format!("{stem} ({n}).md"),
    }
}

/// `mm:ss`, or `h:mm:ss` from an hour on
pub fn clock(seconds: f64) -> String {
    let whole = match seconds {
        s if s.is_finite() && s > 0.0 => s.floor() as u64,
        _ => 0,
    };
    let hours = whole / 3600;
    let minutes = whole / 60 % 60;
    let secs = whole % 60;
    match hours {
        0 => format!("{minutes:02}:{secs:02}"),
        _ => format!("{hours}:{minutes:02}:{secs:02}"),
    }
}

/// A speaker's name as the transcript shows it
fn speaker_name(raw: &str) -> String {
    let kept: String = raw.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control() && !NOT_IN_SPEAKERS.contains(*c)).collect();
    single_spaced(kept.split(' '))
}

fn named_speaker(line: &Said) -> Option<String> {
    line.speaker.as_deref().map(speaker_name).filter(|n| !n.is_empty())
}

fn front_matter(page: &Page) -> String {
    let quote = crate::vault::text::quoted;
    let mut lines = vec!["---".to_string(), format!("title: {}", quote(page.title.trim())), format!("date: {}", quote(&page.when.format("%Y-%m-%dT%H:%M:%S").to_string()))];
    let last = page.lines.iter().map(|l| f64::max(l.start, l.end)).filter(|s| s.is_finite()).fold(0.0_f64, f64::max);
    if last > 0.0 {
        let minutes = ((last / 60.0).round() as u64).max(1);
        lines.push(format!("duration: {}", quote(&format!("{minutes} min"))));
    }
    if let Some(folder) = page.folder.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        lines.push(format!("folder: {}", quote(folder)));
    }
    let mut speakers: Vec<String> = Vec::new();
    for name in page.lines.iter().filter_map(named_speaker) {
        if !speakers.contains(&name) {
            speakers.push(name);
        }
    }
    if !speakers.is_empty() {
        lines.push("speakers:".to_string());
        lines.extend(speakers.iter().map(|n| format!("  - {}", quote(n))));
    }
    lines.push("tags:".to_string());
    lines.push("  - \"meeting\"".to_string());
    lines.push(format!("quire_id: {}", quote(&page.id)));
    lines.push("---".to_string());
    lines.join("\n") + "\n"
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Gentle,
    Strict,
}

impl Pass {
    fn defuse(self, text: &str) -> String {
        match self {
            Pass::Gentle => make_inert(text),
            Pass::Strict => escape_lines(text),
        }
    }
}

fn body(page: &Page, pass: Pass) -> String {
    let mut sections: Vec<(&str, String)> = Vec::new();
    for (heading, text) in [("My notes", page.notes.as_deref()), ("Summary", page.summary.as_deref())] {
        if let Some(text) = non_blank(text) {
            let unix = text.replace("\r\n", "\n").replace('\r', "\n");
            sections.push((heading, pass.defuse(&unix).trim_matches('\n').to_string()));
        }
    }
    let said: Vec<String> = page
        .lines
        .iter()
        .filter(|l| non_blank(Some(&l.text)).is_some())
        .map(|l| {
            let words = pass.defuse(&single_spaced(l.text.split_whitespace()));
            let at = clock(l.start);
            match named_speaker(l) {
                Some(name) => format!("**{}** [{at}] {words}", escape_all(&name)),
                None => format!("[{at}] {words}"),
            }
        })
        .collect();
    if !said.is_empty() {
        sections.push(("Transcript", said.join("\n\n")));
    }
    sections.iter().map(|(heading, text)| format!("\n## {heading}\n\n{text}\n")).collect()
}

/// The whole file
pub fn render(page: &Page) -> String {
    let gentle = body(page, Pass::Gentle);
    let text = if is_inert(&gentle) { gentle } else { body(page, Pass::Strict) };
    format!("{}{text}", front_matter(page))
}

fn runs_script(target: &str) -> bool {
    let squeezed: String = target.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect::<String>().to_ascii_lowercase();
    SCRIPT_SCHEMES.iter().any(|scheme| squeezed.starts_with(scheme))
}

/// Inline code Dataview would run: `= ...` or `$= ...`
fn is_query(code: &str) -> bool {
    let code = code.trim_start();
    code.starts_with('=') || code.starts_with("$=")
}

/// An embed (`![[...]]`) with no backslash right before it
fn has_embed(markdown: &str) -> bool {
    markdown.match_indices("![[").any(|(at, _)| !markdown[..at].ends_with('\\'))
}

/// Nothing in it would show a picture, run HTML, follow a script link or run a query
pub fn is_inert(markdown: &str) -> bool {
    if has_embed(markdown) {
        return false;
    }
    let live = |event: Event| match event {
        Event::Html(_) | Event::InlineHtml(_) | Event::Start(Tag::Image { .. }) => true,
        Event::Start(Tag::Link { dest_url, .. }) => runs_script(&dest_url),
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => !matches!(info.trim(), "" | "text"),
        Event::Code(code) => is_query(&code),
        _ => false,
    };
    !Parser::new_ext(markdown, Options::all()).any(live)
}

fn escape_all(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if MARKDOWN_SYNTAX.contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Every Markdown character escaped, line by line; `<br>` becomes a space
pub fn escape_lines(markdown: &str) -> String {
    let lines: Vec<String> = markdown.split('\n').map(|line| escape_all(&replace_breaks(line, " "))).collect();
    lines.join("\n")
}

/// The gentle pass, or the strict one when the gentle one is not enough
pub fn make_inert(markdown: &str) -> String {
    let gentle = gentle(markdown);
    if is_inert(&gentle) {
        gentle
    } else {
        escape_lines(markdown)
    }
}

/// How a line opens or closes a fenced code block: its indent, fence character, how many of
/// them, and the words after them
struct FenceLine<'a> {
    indent: usize,
    mark: Option<char>,
    count: usize,
    info: &'a str,
}

impl<'a> FenceLine<'a> {
    fn of(line: &'a str) -> Self {
        let rest = line.trim_start_matches(' ');
        let indent = line.len() - rest.len();
        let mark = rest.chars().next().filter(|c| matches!(c, '`' | '~'));
        match mark {
            Some(m) => {
                let after = rest.trim_start_matches(m);
                FenceLine { indent, mark, count: rest.len() - after.len(), info: after.trim() }
            }
            None => FenceLine { indent, mark, count: 0, info: "" },
        }
    }
    fn shallow(&self) -> bool {
        self.indent <= 3
    }
    /// Opens a block (a backtick fence's words may hold no backtick)
    fn opens(&self) -> bool {
        self.shallow() && self.count >= 3 && !(self.mark == Some('`') && self.info.contains('`'))
    }
    fn closes(&self, open: (char, usize)) -> bool {
        self.shallow() && self.mark == Some(open.0) && self.count >= open.1 && self.info.is_empty()
    }
}

/// Code blocks keep their text but lose their language (so `dataviewjs` becomes `text`);
/// other lines have their risky characters escaped
fn gentle(markdown: &str) -> String {
    let mut open: Option<(char, usize)> = None;
    let mut lines: Vec<String> = Vec::new();
    for line in markdown.split('\n') {
        let fence = FenceLine::of(line);
        match open {
            Some(block) => {
                lines.push(line.to_string());
                if fence.closes(block) {
                    open = None;
                }
            }
            None if fence.opens() => {
                let mark = fence.mark.unwrap_or('`');
                let label = if fence.info.is_empty() { "" } else { "text" };
                lines.push(format!("{}{}{label}", &line[..fence.indent], mark.to_string().repeat(fence.count)));
                open = Some((mark, fence.count));
            }
            None => lines.push(escape_risky(&replace_breaks(line, "\n"))),
        }
    }
    lines.join("\n")
}

/// `<br>`, `<br/>` and `<br />` (any case) replaced by `with`
fn replace_breaks(line: &str, with: &str) -> String {
    // Lower case ASCII keeps every byte where it was, so positions carry over
    let lower = line.to_ascii_lowercase();
    let mut out = String::with_capacity(line.len());
    let mut kept_to = 0;
    let mut search = 0;
    while let Some(tag) = lower[search..].find("<br").map(|at| search + at) {
        let tail = lower[tag + 3..].trim_start_matches(' ');
        let tail = tail.strip_prefix('/').unwrap_or(tail);
        if let Some(after) = tail.strip_prefix('>') {
            let tag_end = lower.len() - after.len();
            out.push_str(&line[kept_to..tag]);
            out.push_str(with);
            kept_to = tag_end;
            search = tag_end;
        } else {
            search = tag + 3;
        }
    }
    out.push_str(&line[kept_to..]);
    out
}

/// Backticks in a row from `at`
fn ticks_at(chars: &[char], at: usize) -> usize {
    chars[at..].iter().take_while(|c| **c == '`').count()
}

/// Where the next run of exactly `ticks` backticks starts, at or after `from`
fn closing_ticks(chars: &[char], from: usize, ticks: usize) -> Option<usize> {
    let mut at = from;
    while at < chars.len() {
        match ticks_at(chars, at) {
            0 => at += 1,
            n if n == ticks => return Some(at),
            n => at += n,
        }
    }
    None
}

/// The `[` at `open` starts a link whose target runs a script
fn script_link_at(chars: &[char], open: usize) -> bool {
    let mut depth = 0_i32;
    let mut close = chars.len();
    for (at, c) in chars.iter().enumerate().skip(open) {
        depth += match c {
            '[' => 1,
            ']' => -1,
            _ => 0,
        };
        if *c == ']' && depth == 0 {
            close = at;
            break;
        }
    }
    if chars.get(close + 1) != Some(&'(') {
        return false;
    }
    let target: String = chars[close + 2..].iter().collect();
    runs_script(target.trim_start().trim_start_matches('<'))
}

/// Escapes the start of a tag, an embed or picture, a script link and query code; other code
/// is copied as it is
fn escape_risky(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        // An escape and the character it escapes go together
        if c == '\\' && at + 1 < chars.len() {
            out.extend([c, chars[at + 1]]);
            at += 2;
            continue;
        }
        if c == '`' {
            let ticks = ticks_at(&chars, at);
            let after: String = chars[at + ticks..].iter().collect();
            let end = if is_query(&after) {
                out.push_str(&"\\`".repeat(ticks));
                at + ticks
            } else {
                let end = closing_ticks(&chars, at + ticks, ticks).map_or(at + ticks, |close| close + ticks);
                out.extend(&chars[at..end]);
                end
            };
            at = end;
            continue;
        }
        let next = chars.get(at + 1).copied();
        let risky = match c {
            '<' => next.is_some_and(|n| n.is_ascii_alphabetic() || "/!?".contains(n)),
            '!' => next == Some('['),
            '[' => script_link_at(&chars, at),
            _ => false,
        };
        if risky {
            out.push('\\');
        }
        out.push(c);
        at += 1;
    }
    out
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
