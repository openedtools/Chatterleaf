//! Meetings that are only typed: who was there, and what the notes say was promised or decided.
//! No AI is asked; a few plain ways of writing a line are read:
//!
//! * `[ ] Lou: chase the hall by Friday` (with or without a list mark in front) is something Lou
//!   took on; `[ ] me: ...`, or no name, is the person's own. `[x]` is done.
//! * `Decision: two benches` (or `Decided:`) is a decision.
//!
//! Someone who was there without a recording is a numbered speaker with no lines and no voice,
//! which the vault's format already carries, so nothing new is stored. A tick on the Promises
//! page changes the box in the note itself, so it lasts and goes wherever the note goes.

use anyhow::{anyhow, Result};

use crate::library::Library;
use crate::people_names::{due_in, owners};
use crate::speakers::{next_key, Speaker};

/// Whose a note's promise is
#[derive(Debug, Clone, PartialEq)]
pub enum Whose {
    /// The person's own: no name, or "me"
    Mine,
    /// These, as written: people the library knows, or "me" among them
    Theirs(Vec<String>),
    /// It begins like a name the library does not know, so nobody is guessed
    Unsure,
}

/// Something a note says someone took on
#[derive(Debug, Clone, PartialEq)]
pub struct Noted {
    pub whose: Whose,
    pub task: String,
    pub due: Option<String>,
    pub done: bool,
    /// The line's words, to find it again (`words_of`), and how many before it say the same
    pub line: String,
    pub nth: usize,
}

/// The words after a list mark
fn item(line: &str) -> &str {
    let line = line.trim();
    ["- ", "* ", "+ "].iter().find_map(|m| line.strip_prefix(m)).unwrap_or(line).trim_start()
}

/// A line's box: where it stands, whether it is ticked, and the words after it
struct Boxed<'a> {
    at: std::ops::Range<usize>,
    done: bool,
    words: &'a str,
}

/// The box a line begins with, also as the editor's text escapes it. `[x](address)` is a link.
fn boxed(line: &str) -> Option<Boxed<'_>> {
    let from = line.len() - item(line.trim_end()).len() - (line.len() - line.trim_end().len());
    let rest = &line[from..];
    ["[ ]", "[]", "[x]", "[X]", "\\[ \\]", "\\[\\]", "\\[x\\]", "\\[X\\]"].iter().find_map(|b| {
        let words = rest.strip_prefix(b)?;
        (words.is_empty() || words.starts_with(char::is_whitespace)).then(|| Boxed { at: from..from + b.len(), done: b.contains(['x', 'X']), words: words.trim() })
    })
}

/// A boxed line's words without Markdown's marks, the same however the line is stored
fn words_of(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, '\\' | '*' | '_' | '~' | '`')).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of a line's box, and whether it is ticked
pub(crate) fn box_on(line: &str) -> Option<(String, bool)> {
    boxed(line).map(|b| (words_of(b.words), b.done))
}

/// The line with its box ticked or not; everything else in it stays
pub(crate) fn with_tick(line: &str, done: bool) -> String {
    match boxed(line) {
        Some(b) => {
            let mark = match (line[b.at.clone()].starts_with('\\'), done) {
                (true, true) => "\\[x\\]",
                (true, false) => "\\[ \\]",
                (false, true) => "[x]",
                (false, false) => "[ ]",
            };
            format!("{}{mark}{}", &line[..b.at.start], &line[b.at.end..])
        }
        None => line.to_string(),
    }
}

/// A line as it reads: escapes, bold and code marks gone, a link as its words
fn readable(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '\\' {
            if let Some(next) = rest[1..].chars().next().filter(|n| n.is_ascii_punctuation()) {
                out.push(next);
                rest = &rest[1 + next.len_utf8()..];
                continue;
            }
        }
        if let Some(after) = ["**", "~~", "`"].iter().find_map(|m| rest.strip_prefix(m)) {
            rest = after;
            continue;
        }
        if let Some((label, after)) = rest.strip_prefix('[').and_then(|r| r.split_once("](")) {
            if let Some((_, after)) = after.split_once(')').filter(|(href, _)| !label.contains('[') && !href.contains(char::is_whitespace)) {
                out.push_str(label);
                rest = after;
                continue;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out.trim().to_string()
}

const ME: [&str; 3] = ["me", "i", "myself"];
const DAYS: [&str; 17] =
    ["mon", "monday", "tue", "tues", "tuesday", "wed", "wednesday", "thu", "thur", "thurs", "thursday", "fri", "friday", "sat", "saturday", "sun", "sunday"];
const SOON: [&str; 7] = ["today", "tonight", "tomorrow", "noon", "midnight", "eod", "eow"];
const MONTHS: [&str; 24] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec", "january", "february", "march", "april", "june", "july", "august",
    "september", "october", "november", "december",
];
/// Months that are people's names too: a day must stand with them
const ALSO_NAMES: [&str; 5] = ["jan", "may", "april", "june", "august"];

/// Whether these words name a day or an hour: "Fri", "14 January", "end of March", "5pm"
fn is_when(words: &[String]) -> bool {
    let w: Vec<&str> = words.iter().map(String::as_str).collect();
    let month = |w: &str| MONTHS.contains(&w);
    let number = |w: &str| {
        let digits = w.trim_end_matches(char::is_alphabetic);
        (1..=2).contains(&digits.len()) && digits.chars().all(|c| c.is_ascii_digit()) && ["", "st", "nd", "rd", "th"].contains(&&w[digits.len()..])
    };
    let hour = |w: &str| {
        let bare = w.trim_end_matches("am").trim_end_matches("pm");
        (bare.len() < w.len() || bare.contains(':')) && bare.chars().all(|c| c.is_ascii_digit() || c == ':') && bare.starts_with(|c: char| c.is_ascii_digit())
    };
    let iso = |w: &str| w.len() == 10 && w.chars().enumerate().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
    let year = |w: &str| w.len() == 4 && w.chars().all(|c| c.is_ascii_digit());
    match w.as_slice() {
        [one] => DAYS.contains(one) || SOON.contains(one) || iso(one) || hour(one) || (month(one) && !ALSO_NAMES.contains(one)),
        [day, rest @ ..] if DAYS.contains(day) => matches!(rest, ["morning" | "afternoon" | "evening" | "night" | "noon"]) || is_when(&words[1..]),
        ["next" | "this", what] => DAYS.contains(what) || month(what) || ["week", "month", "year", "quarter"].contains(what),
        ["end", "of", rest @ ..] => matches!(rest, ["day" | "week" | "month" | "year" | "quarter"]) || matches!(rest, [m] if month(m)) || matches!(rest, ["the" | "this" | "next", "day" | "week" | "month" | "year" | "quarter"]),
        [a, b] => (number(a) && month(b)) || (month(a) && number(b)),
        [a, b, y] => year(y) && ((number(a) && month(b)) || (month(a) && number(b))),
        _ => false,
    }
}

/// "send the budget by Fri" as the task and its day; other uses of "by" stay in the task
pub(crate) fn by_when(text: &str) -> (String, Option<String>) {
    if let (task, Some(due)) = due_in(text) {
        return (task, Some(due));
    }
    let Some(at) = text.to_ascii_lowercase().rfind(" by ") else { return (text.to_string(), None) };
    let when = text[at + 4..].trim().trim_end_matches('.');
    let words: Vec<String> = when.split_whitespace().map(|w| w.trim_end_matches(',').to_lowercase()).collect();
    if !text[..at].trim().is_empty() && is_when(&words) {
        (text[..at].trim().to_string(), Some(when.to_string()))
    } else {
        (text.to_string(), None)
    }
}

/// Whose the words before a colon make it, and whether they are a name at all. `known` says who
/// the library has.
fn named(before: &str, known: &impl Fn(&str) -> bool) -> Option<Whose> {
    let before = before.trim();
    // "Finch, Ada" is one person when the library has them so
    let who = if known(before) { vec![before.to_string()] } else { owners(before) };
    if !who.is_empty() && who.iter().all(|n| is_me(n) || known(n)) {
        return Some(if who.iter().all(|n| is_me(n)) { Whose::Mine } else { Whose::Theirs(who) });
    }
    // "Dana", "Dana Reed": like a name, but not "URGENT" or "Friday"
    let like_a_name = |n: &String| {
        let small = n.to_lowercase();
        n.split_whitespace().count() <= 3
            && !DAYS.contains(&small.as_str())
            && (n.split_whitespace().all(|w| w.starts_with(char::is_uppercase) && w.chars().skip(1).any(char::is_lowercase))
                // One word in a script with no capitals
                || n.chars().all(|c| c.is_alphabetic() && !c.is_uppercase() && !c.is_lowercase()))
    };
    (!who.is_empty() && who.iter().all(|n| is_me(n) || known(n) || like_a_name(n))).then_some(Whose::Unsure)
}

/// Everything the notes say someone took on, in order
pub fn noted(markdown: &str, known: impl Fn(&str) -> bool) -> Vec<Noted> {
    let mut out: Vec<Noted> = Vec::new();
    for line in markdown.lines() {
        let Some(b) = boxed(line) else { continue };
        let key = words_of(b.words);
        let nth = out.iter().filter(|n| n.line == key).count();
        let words = readable(b.words);
        let (whose, task) = match words.split_once(':').and_then(|(before, rest)| Some((named(before, &known)?, rest.trim()))) {
            // The name stays in the words, for the person to see
            Some((Whose::Unsure, _)) => (Whose::Unsure, words.as_str()),
            Some(found) => found,
            None => (Whose::Mine, words.as_str()),
        };
        let (task, due) = by_when(task);
        if task.chars().any(char::is_alphanumeric) {
            out.push(Noted { whose, task, due, done: b.done, line: key, nth });
        }
    }
    out
}

/// How notes begin, to tell unnamed meetings apart (as `firstWords` in the window)
pub fn first_words(markdown: &str) -> Option<String> {
    const MOST: usize = 60;
    markdown.lines().find_map(|l| {
        let l = item(l);
        let digits = l.chars().take_while(char::is_ascii_digit).count();
        let l = if digits > 0 { l[digits..].strip_prefix(". ").unwrap_or(l) } else { l };
        let words = boxed(l).map_or(l, |b| b.words);
        let words = readable(words.trim_start_matches('#'));
        if words.starts_with("[image") || !words.chars().any(char::is_alphanumeric) {
            return None;
        }
        let short: String = words.chars().take(MOST).collect();
        Some(if words.chars().count() > MOST { format!("{}\u{2026}", short.trim_end()) } else { short })
    })
}

/// Whether a name is the person writing the notes
pub fn is_me(name: &str) -> bool {
    ME.contains(&name.to_lowercase().as_str())
}

/// What a line decides, when it says so
fn decision(line: &str) -> Option<String> {
    let line = readable(item(line));
    let (word, rest) = line.split_once(':')?;
    let said = ["decision", "decisions", "decided", "agreed"].contains(&word.trim().to_lowercase().as_str());
    (said && rest.chars().any(char::is_alphanumeric)).then(|| rest.trim().to_string())
}

pub fn noted_decisions(markdown: &str) -> Vec<String> {
    markdown.lines().filter_map(decision).collect()
}

/// The first few other lines of the notes, for remembering what the meeting was
pub fn opening(markdown: &str, most: usize) -> Vec<String> {
    markdown
        .lines()
        .filter(|l| boxed(l).is_none() && decision(l).is_none() && !item(l).starts_with("[image"))
        .map(|l| readable(item(l).trim_start_matches('#')))
        .filter(|l| l.chars().any(char::is_alphanumeric))
        .take(most)
        .collect()
}

impl Library {
    /// Says someone was at a meeting, without a recording: the person with that name (case
    /// ignored) or a new one. Someone already there is not added again.
    pub async fn attendee_add(&self, meeting_id: &str, name: &str) -> Result<Vec<Speaker>> {
        let mut tx = self.change(meeting_id).await?;
        let person = Self::person_named(&mut tx, name).await?;
        let (there,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_speakers WHERE meeting_id = ? AND person_id = ?")
            .bind(meeting_id)
            .bind(&person)
            .fetch_one(&mut *tx)
            .await?;
        if there == 0 {
            let key = next_key(&mut tx, meeting_id).await?;
            Self::slot(&mut tx, meeting_id, &key).await?;
            sqlx::query("UPDATE meeting_speakers SET person_id = ? WHERE meeting_id = ? AND speaker_key = ?")
                .bind(&person)
                .bind(meeting_id)
                .bind(&key)
                .execute(&mut *tx)
                .await?;
        }
        Self::finish(tx, meeting_id).await?;
        self.speakers(meeting_id).await
    }

    /// Takes back that someone was there. Someone who spoke stays: they are changed in the transcript.
    pub async fn attendee_remove(&self, meeting_id: &str, key: &str) -> Result<Vec<Speaker>> {
        if self.speakers(meeting_id).await?.iter().any(|s| s.key == key && s.lines > 0) {
            return Err(anyhow!("They speak in this meeting. Change who spoke in the transcript."));
        }
        self.speaker_remove(meeting_id, key).await?;
        self.speakers(meeting_id).await
    }

    /// Ticks (or unticks) a line of a meeting's notes: the `nth` whose words are `line`. Only that
    /// box changes, in the document and in its Markdown, in one transaction.
    pub async fn note_tick(&self, meeting_id: &str, line: &str, nth: usize, done: bool) -> Result<()> {
        let mut tx = self.change(meeting_id).await?;
        if !crate::notes::tick(&mut tx, meeting_id, &words_of(line), nth, done).await? {
            return Err(anyhow!("That line of the notes has changed. Open the meeting to tick it there."));
        }
        Self::finish(tx, meeting_id).await
    }
}

pub mod commands {
    //! The window's way in
    use super::*;
    use crate::people_links::commands::plainly;

    type Lib<'a> = tauri::State<'a, crate::State>;

    #[tauri::command]
    pub async fn attendee_add(state: Lib<'_>, meeting_id: String, name: String) -> Result<Vec<Speaker>, String> {
        state.0.as_ref().map_err(Clone::clone)?.attendee_add(&meeting_id, &name).await.map_err(plainly)
    }

    #[tauri::command]
    pub async fn attendee_remove(state: Lib<'_>, meeting_id: String, key: String) -> Result<Vec<Speaker>, String> {
        state.0.as_ref().map_err(Clone::clone)?.attendee_remove(&meeting_id, &key).await.map_err(plainly)
    }

    #[tauri::command]
    pub async fn note_tick(state: Lib<'_>, meeting_id: String, line: String, nth: usize, done: bool) -> Result<(), String> {
        state.0.as_ref().map_err(Clone::clone)?.note_tick(&meeting_id, &line, nth, done).await.map_err(plainly)
    }
}

#[cfg(test)]
#[path = "typed_tests.rs"]
mod tests;
