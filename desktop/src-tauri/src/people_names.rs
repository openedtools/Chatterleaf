//! Finding people in words (parity, People). Two jobs, both pure:
//!
//! * `Names` finds the people a transcript line names. A person's whole name counts, or their
//!   first name alone when it has three letters or more. It must stand as whole words and begin
//!   with a capital letter. A name that fits two people is "shared": nobody is guessed. Names that
//!   are also everyday words ("Will", "Mark") do not count where a sentence starts, since any word
//!   has a capital there.
//! * `tasks` reads who took on what from a summary: rows of a table with an Owner column, and
//!   list items that begin with a name in bold (the way this app's summaries write them).
//!   `owner` then says which person a written name is, or that it is nobody for certain.

use std::collections::{BTreeSet, HashMap};

use unicode_normalization::UnicodeNormalization;

use crate::summary::text::parse_clock;

/// First names shorter than this are too easily other words ("Al", "Jo")
const SHORTEST_FIRST_NAME: usize = 3;

/// Names that are also ordinary words someone may start a sentence with
const EVERYDAY: [&str; 40] = [
    "art", "bill", "buck", "chance", "chase", "chip", "christian", "dawn", "dean", "drew", "faith", "frank", "gene", "grace", "grant", "guy", "hope", "iris",
    "jack", "joy", "june", "april", "august", "lance", "mark", "may", "miles", "nick", "olive", "pat", "pierce", "penny", "rich", "rob", "rose", "sandy", "skip",
    "sue", "ward", "will",
];

/// One form of a word for comparing: composed letters, small
fn folded(word: &str) -> String {
    word.nfc().flat_map(char::to_lowercase).collect()
}

fn apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}')
}

fn joins(c: char) -> bool {
    apostrophe(c) || c == '-'
}

fn letter(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || unicode_normalization::char::is_combining_mark(c)
}

/// One word of a text
struct Word<'a> {
    text: &'a str,
    /// It is the first word of a sentence
    opens: bool,
    /// Only spaces stand between it and the word before
    follows: bool,
}

/// The words of a text. An apostrophe or a hyphen between letters is part of its word.
fn words(text: &str) -> Vec<Word<'_>> {
    let mut out: Vec<Word> = Vec::new();
    let mut from: Option<usize> = None;
    let (mut opens, mut follows) = (true, false);
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let inside = letter(c) || (joins(c) && from.is_some() && chars.peek().is_some_and(|(_, n)| letter(*n)));
        if inside {
            from.get_or_insert(at);
        } else {
            if let Some(start) = from.take() {
                out.push(Word { text: &text[start..at], opens, follows });
                (opens, follows) = (false, true);
            }
            if matches!(c, '.' | '!' | '?' | '\u{2026}' | '\n' | ':' | '"' | '\u{201c}') {
                opens = true;
            }
            if !c.is_whitespace() {
                follows = false;
            }
        }
    }
    if let Some(start) = from {
        out.push(Word { text: &text[start..], opens, follows });
    }
    out
}

/// "Sam's" without its ending
fn without_possessive(word: &str) -> &str {
    let mut ends = word.char_indices().rev();
    match (ends.next(), ends.next()) {
        (Some((_, 's' | 'S')), Some((at, c))) if apostrophe(c) => &word[..at],
        _ => word,
    }
}

/// A person a line names, or a name that could be any of these people
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    One(usize),
    Shared(Vec<usize>),
}

/// People's names, ready to be found in many lines. People are numbered by their place in the
/// list given to `new`.
pub struct Names {
    /// Each person's name as folded words
    people: Vec<Vec<String>>,
    /// First words, and who has them
    by_first: HashMap<String, Vec<usize>>,
    /// Names people had before, as folded words, by the person's place
    earlier: Vec<(usize, Vec<String>)>,
}

impl Names {
    pub fn new<'a>(names: impl IntoIterator<Item = &'a str>) -> Names {
        let people: Vec<Vec<String>> = names.into_iter().map(|n| words(n).iter().map(|w| folded(w.text)).collect()).collect();
        let mut by_first: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, name) in people.iter().enumerate() {
            if let Some(first) = name.first() {
                by_first.entry(first.clone()).or_default().push(i);
            }
        }
        Names { people, by_first, earlier: Vec::new() }
    }

    /// Everyone a text names, in the order they are named (someone named twice is there twice)
    pub fn find(&self, text: &str) -> Vec<Named> {
        let all = words(text);
        let mut out = Vec::new();
        let mut i = 0;
        while i < all.len() {
            let word = &all[i];
            // A capital, or a letter of a script that has none
            if word.text.chars().next().is_none_or(char::is_lowercase) {
                i += 1;
                continue;
            }
            let whole = folded(word.text);
            let bare = folded(without_possessive(word.text));
            let Some(who) = self.by_first.get(&whole).or_else(|| self.by_first.get(&bare)) else {
                i += 1;
                continue;
            };
            // The longest whole name that stands here
            let length = |p: usize| {
                let name = &self.people[p];
                let fits = name.iter().enumerate().skip(1).all(|(n, part)| {
                    all.get(i + n)
                        .is_some_and(|w| w.follows && (folded(w.text) == *part || folded(without_possessive(w.text)) == *part))
                });
                (name.len() > 1 && fits).then_some(name.len())
            };
            if let Some(longest) = who.iter().filter_map(|p| length(*p)).max() {
                let named: Vec<usize> = who.iter().copied().filter(|p| length(*p) == Some(longest)).collect();
                out.push(one_or_shared(named));
                i += longest;
                continue;
            }
            let short = bare.chars().count() < SHORTEST_FIRST_NAME;
            let everyday = word.opens && EVERYDAY.contains(&bare.as_str());
            let named: Vec<usize> = who.iter().copied().filter(|p| !short || self.people[*p].len() == 1).collect();
            if !everyday && !named.is_empty() {
                out.push(one_or_shared(named));
            }
            i += 1;
        }
        out
    }

    /// The same people, also known by names they had before: each by their place, and the name.
    /// Only `owner` and `knows` go by these; a text is searched for the names people have now.
    pub fn also<'a>(mut self, earlier: impl IntoIterator<Item = (usize, &'a str)>) -> Names {
        self.earlier = earlier.into_iter().map(|(p, n)| (p, words(n).iter().map(|w| folded(w.text)).collect())).collect();
        self
    }

    /// Whether a written name could be somebody here: one person, or one of several
    pub fn knows(&self, written: &str) -> bool {
        let words: Vec<String> = words(written).iter().map(|w| folded(w.text)).collect();
        self.owner(written).is_some()
            || self.earlier.iter().any(|(_, name)| *name == words)
            || matches!(words.as_slice(), [one] if self.by_first.contains_key(one) || self.earlier.iter().any(|(_, name)| name.first() == Some(one)))
    }

    /// Who an owner written in a summary is, or None when that is not certain. "Sam" is Sam Smith
    /// when he is the only Sam; "Sam S." must fit the last name; "Sam Smith" is never Sam Brown.
    /// A name someone had before is theirs too, unless it could now be somebody else.
    pub fn owner(&self, written: &str) -> Option<usize> {
        let written: Vec<String> = words(written).iter().map(|w| folded(w.text)).collect();
        let who = self.by_first.get(written.first()?).map(Vec::as_slice).unwrap_or_default();
        if let Some(exact) = who.iter().find(|p| self.people[**p] == written) {
            return Some(*exact);
        }
        let mut fits: BTreeSet<usize> = who.iter().copied().filter(|p| could_be(&written, &self.people[*p])).collect();
        fits.extend(self.earlier.iter().filter(|(_, name)| *name == written).map(|(p, _)| *p));
        if fits.is_empty() {
            fits.extend(self.earlier.iter().filter(|(_, name)| could_be(&written, name)).map(|(p, _)| *p));
        }
        fits.first().copied().filter(|_| fits.len() == 1)
    }
}

/// Whether a short way of writing a name fits it: its first word, with or without the last initial
fn could_be(written: &[String], name: &[String]) -> bool {
    written.first() == name.first()
        && match written {
            [_] => true,
            [_, initial] if initial.chars().count() == 1 => name.len() > 1 && name.last().is_some_and(|l| l.starts_with(initial.as_str())),
            _ => false,
        }
}

fn one_or_shared(mut named: Vec<usize>) -> Named {
    if named.len() == 1 {
        Named::One(named.remove(0))
    } else {
        Named::Shared(named)
    }
}

// ===== Who took on what =====

/// One thing someone took on, as a summary writes it
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    /// The names written as owners, one by one
    pub owners: Vec<String>,
    pub task: String,
    pub due: Option<String>,
    /// The time in the recording it cites, in seconds
    pub at: Option<f64>,
}

const OWNER_COLUMNS: [&str; 6] = ["owner", "owners", "assigned to", "responsible", "assignee", "who"];
const TASK_COLUMNS: [&str; 10] = ["task", "tasks", "action", "action item", "action items", "deliverable", "deliverables", "planned work", "what", "next step"];
const DUE_COLUMNS: [&str; 8] = ["due", "due date", "deadline", "by when", "when", "target date", "date", "timeline"];
/// Written where nobody was named
const NOBODY: [&str; 8] = ["tbd", "n/a", "na", "none", "unassigned", "unknown", "not stated", "not specified"];

/// A cell's or item's words without Markdown's marks
fn plain(text: &str) -> String {
    let text = text.replace("<br>", " ").replace("<br/>", " ").replace("\\|", "|");
    let text: String = text.chars().filter(|c| !matches!(c, '*' | '`')).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches('_').to_string()
}

/// A row's cells; None when the line is no table row
fn cells(line: &str) -> Option<Vec<String>> {
    let line = line.trim();
    if !line.starts_with('|') || line.len() < 2 {
        return None;
    }
    let inner = &line[1..];
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in inner.chars() {
        if c == '|' && !escaped {
            out.push(String::new());
        } else if let Some(cell) = out.last_mut() {
            cell.push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    Some(out.iter().map(|c| plain(c)).collect())
}

fn is_rule(cells: &[String]) -> bool {
    cells.iter().all(|c| c.contains('-') && c.chars().all(|c| matches!(c, '-' | ':' | ' ')))
}

/// The first time cited in square or round brackets, and the text without it
fn cited(text: &str) -> (String, Option<f64>) {
    for (open, close) in [('[', ']'), ('(', ')')] {
        for (from, _) in text.match_indices(open) {
            let Some(to) = text[from..].find(close).map(|n| from + n) else { continue };
            if let Some(at) = parse_clock(&text[from + open.len_utf8()..to]) {
                let rest = format!("{} {}", text[..from].trim_end(), text[to + close.len_utf8()..].trim_start());
                return (rest.trim().to_string(), Some(at));
            }
        }
    }
    (text.trim().to_string(), None)
}

/// The names in an owner cell: "Sam, Priya", "Sam & Priya", "Sam and Priya"
pub(crate) fn owners(cell: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in cell.split([',', ';', '/', '&', '+']) {
        let mut name: Vec<&str> = Vec::new();
        // One more "and" at the end closes the last name
        for word in part.split_whitespace().chain(["and"]) {
            if !word.eq_ignore_ascii_case("and") {
                name.push(word);
                continue;
            }
            let whole = name.join(" ").trim_start_matches('@').to_string();
            name.clear();
            if whole.chars().any(char::is_alphanumeric) && !NOBODY.contains(&whole.to_lowercase().as_str()) && !out.contains(&whole) {
                out.push(whole);
            }
        }
    }
    out
}

/// "Order benches (due Friday)" as the task and when it is due
pub(crate) fn due_in(text: &str) -> (String, Option<String>) {
    let lower = text.to_ascii_lowercase();
    let trimmed = text.trim_end_matches('.');
    if let Some(at) = lower.rfind("(due ") {
        if let Some(inside) = trimmed[at + "(due ".len()..].strip_suffix(')') {
            let due = inside.trim().trim_start_matches("by ").to_string();
            return (text[..at].trim().to_string(), Some(due).filter(|d| !d.is_empty()));
        }
    }
    (text.to_string(), None)
}

/// "- [ ] **Sam**: Order benches", the way this app's summaries write an action
fn listed(line: &str) -> Option<Task> {
    let item = line.trim().strip_prefix(['-', '*', '+'])?.trim_start();
    let item = ["[ ]", "[x]", "[X]"].iter().find_map(|b| item.strip_prefix(b)).unwrap_or(item).trim_start();
    let (name, rest) = item.strip_prefix("**")?.split_once("**")?;
    let rest = match (name.trim_end().strip_suffix(':'), rest.trim_start().strip_prefix(':')) {
        (Some(_), _) => rest,
        (None, Some(rest)) => rest,
        (None, None) => return None,
    };
    let (task, at) = cited(&plain(rest));
    let (task, due) = due_in(&task);
    let owners = owners(plain(name).trim_end_matches(':'));
    (!task.is_empty() && !owners.is_empty()).then_some(Task { owners, task, due, at })
}

/// The words of a heading line, in Markdown's or bold form
fn heading(line: &str) -> Option<String> {
    let line = line.trim();
    if line.starts_with('#') {
        return Some(plain(line.trim_start_matches('#')).to_lowercase());
    }
    let bold = line.strip_prefix("**")?.strip_suffix("**")?;
    (!bold.contains("**")).then(|| plain(bold).trim_end_matches(':').to_lowercase())
}

/// Which column holds what in the table being read
struct Columns {
    owner: usize,
    task: usize,
    due: Option<usize>,
}

fn columns(header: &[String]) -> Option<Columns> {
    let named = |names: &[&str]| header.iter().position(|h| names.contains(&h.to_lowercase().trim_end_matches(':')));
    let owner = named(&OWNER_COLUMNS)?;
    let due = named(&DUE_COLUMNS).filter(|d| *d != owner);
    let task = named(&TASK_COLUMNS)
        .filter(|t| *t != owner)
        .or_else(|| (0..header.len()).find(|i| *i != owner && Some(*i) != due && header[*i] != "#"))?;
    Some(Columns { owner, task, due })
}

/// The items under a summary's heading about decisions, without the times they cite
pub fn decisions(markdown: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut here = false;
    for line in markdown.lines() {
        if let Some(h) = heading(line) {
            here = h.contains("decision") || h.contains("decided");
        } else if here {
            let Some(item) = line.trim().strip_prefix(['-', '*', '+']).filter(|i| i.starts_with(' ')) else { continue };
            let text = cited(&plain(item)).0;
            if text.chars().any(char::is_alphanumeric) && !NOBODY.contains(&text.trim_end_matches('.').to_lowercase().as_str()) {
                out.push(text);
            }
        }
    }
    out
}

/// An action written some other way: the whole of it, with nobody read as its owner
fn unlisted(line: &str) -> Option<Task> {
    let item = line.trim().strip_prefix(['-', '*', '+']).filter(|i| i.starts_with(' '))?.trim_start();
    let item = ["[ ]", "[x]", "[X]"].iter().find_map(|b| item.strip_prefix(b)).unwrap_or(item);
    let (task, at) = cited(&plain(item));
    let (task, due) = due_in(&task);
    // "**Unassigned**: book the room"
    let task = match task.split_once(':') {
        Some((who, rest)) if NOBODY.contains(&who.trim().to_lowercase().as_str()) => rest.trim().to_string(),
        _ => task,
    };
    let words = task.trim_end_matches('.').to_lowercase();
    let nothing = NOBODY.contains(&words.as_str())
        || words == "nothing"
        // "None identified", "No action items were noted", but not "None of the benches fit, so..."
        || (["none ", "no action", "no task", "no next step", "no follow"].iter().any(|n| words.starts_with(n))
            && (words.split_whitespace().count() <= 3
                || ["noted", "identified", "recorded", "mentioned", "assigned", "discussed", "found", "agreed"].iter().any(|n| words.ends_with(n))));
    (!nothing && task.chars().any(char::is_alphanumeric)).then_some(Task { owners: Vec::new(), task, due, at })
}

/// Everything a summary says someone took on
pub fn tasks(markdown: &str) -> Vec<Task> {
    every_task(markdown).into_iter().filter(|t| !t.owners.is_empty()).collect()
}

/// The same with what has no owner this app can read, so nothing goes missing without a word
pub fn every_task(markdown: &str) -> Vec<Task> {
    let mut out = Vec::new();
    let mut table: Option<Option<Columns>> = None;
    let mut actions = false;
    for line in markdown.lines() {
        if let Some(cells) = cells(line) {
            match &table {
                None => table = Some(columns(&cells)),
                Some(Some(c)) if !is_rule(&cells) => {
                    let cell = |i: usize| cells.get(i).cloned().unwrap_or_default();
                    let (task, mut at) = cited(&cell(c.task));
                    // The time may stand in a column of its own
                    if at.is_none() {
                        at = cells.iter().find_map(|v| cited(v).1.or_else(|| parse_clock(v)));
                    }
                    let owners = owners(&cited(&cell(c.owner)).0);
                    let due = c.due.map(|d| cited(&cell(d)).0).filter(|d| d.chars().any(char::is_alphanumeric) && !NOBODY.contains(&d.to_lowercase().as_str()));
                    if !task.is_empty() {
                        out.push(Task { owners, task, due, at });
                    }
                }
                Some(_) => {}
            }
            continue;
        }
        table = None;
        if let Some(h) = heading(line) {
            actions = ["action", "next step", "follow-up", "follow up", "to do", "commitment"].iter().any(|w| h.contains(w));
        } else if actions {
            out.extend(listed(line).or_else(|| unlisted(line)));
        }
    }
    out
}

#[cfg(test)]
#[path = "people_names_tests.rs"]
mod tests;
