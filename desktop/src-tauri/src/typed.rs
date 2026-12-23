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

/// Something a note says someone took on
#[derive(Debug, Clone, PartialEq)]
pub struct Noted {
    /// Names as written; empty when it is the person's own
    pub owners: Vec<String>,
    pub task: String,
    pub due: Option<String>,
    pub done: bool,
    /// The line as it stands in the note, to find it again
    pub line: String,
}

/// The words after a list mark
fn item(line: &str) -> &str {
    let line = line.trim();
    ["- ", "* ", "+ "].iter().find_map(|m| line.strip_prefix(m)).unwrap_or(line).trim_start()
}

/// Whether a line's box is ticked, and the words after it; None when it has no box
fn boxed(line: &str) -> Option<(bool, &str)> {
    let rest = item(line).strip_prefix('[')?;
    let mut chars = rest.chars();
    let done = match chars.next()? {
        ']' => return Some((false, rest[1..].trim())),
        ' ' => false,
        'x' | 'X' => true,
        _ => return None,
    };
    chars.as_str().strip_prefix(']').map(|words| (done, words.trim()))
}

const ME: [&str; 3] = ["me", "i", "myself"];
const DAYS: [&str; 26] = [
    "mon", "monday", "tue", "tues", "tuesday", "wed", "wednesday", "thu", "thur", "thurs", "thursday", "fri", "friday", "sat", "saturday", "sun", "sunday",
    "today", "tonight", "tomorrow", "next", "end", "noon", "eod", "eow", "this",
];
const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// "send the budget by Fri" as the task and its day; other uses of "by" stay in the task
pub(crate) fn by_when(text: &str) -> (String, Option<String>) {
    if let (task, Some(due)) = due_in(text) {
        return (task, Some(due));
    }
    let Some(at) = text.to_ascii_lowercase().rfind(" by ") else { return (text.to_string(), None) };
    let when = text[at + 4..].trim().trim_end_matches('.');
    let words: Vec<String> = when.split_whitespace().map(|w| w.trim_end_matches(',').to_lowercase()).collect();
    let is_day = |w: &str| DAYS.contains(&w) || w.starts_with(|c: char| c.is_ascii_digit()) || MONTHS.iter().any(|m| w.starts_with(m) && w.len() <= 9);
    match words.first() {
        Some(first) if words.len() <= 4 && is_day(first) && !text[..at].trim().is_empty() => (text[..at].trim().to_string(), Some(when.to_string())),
        _ => (text.to_string(), None),
    }
}

/// Whether words before a colon read as names: `known` says who the library has; someone it does
/// not have yet counts when written like a name ("Lou", "Dana Reed")
fn named(before: &str, known: &impl Fn(&str) -> bool) -> Option<Vec<String>> {
    let who = owners(before.trim().trim_matches('*'));
    let like_a_name = |n: &str| n.split_whitespace().count() <= 3 && n.split_whitespace().all(|w| w.chars().next().is_some_and(|c| c.is_alphabetic() && !c.is_lowercase()));
    (!who.is_empty() && who.iter().all(|n| ME.contains(&n.to_lowercase().as_str()) || known(n) || like_a_name(n))).then_some(who)
}

/// Everything the notes say someone took on, in order
pub fn noted(markdown: &str, known: impl Fn(&str) -> bool) -> Vec<Noted> {
    let mut out = Vec::new();
    for line in markdown.lines() {
        let Some((done, words)) = boxed(line) else { continue };
        let (who, task) = match words.split_once(':') {
            Some((before, rest)) => match named(before, &known) {
                Some(who) => (who, rest.trim_start_matches('*').trim()),
                None => (Vec::new(), words),
            },
            None => (Vec::new(), words),
        };
        let (task, due) = by_when(task);
        if task.chars().any(char::is_alphanumeric) {
            out.push(Noted { owners: who, task, due, done, line: line.trim().to_string() });
        }
    }
    out
}

/// Whether a name in the notes is the person writing them
pub fn is_me(name: &str) -> bool {
    ME.contains(&name.to_lowercase().as_str())
}

/// What a line decides, when it says so
fn decision(line: &str) -> Option<String> {
    let line = item(line).replace("**", "");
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
        .map(|l| item(l).trim_start_matches('#').trim().to_string())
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

    /// Ticks (or unticks) a line of a meeting's notes, found by its words
    pub async fn note_tick(&self, meeting_id: &str, line: &str, done: bool) -> Result<()> {
        let now = self.notes(meeting_id).await?;
        let wanted = boxed(line).map(|(_, words)| words.to_string());
        let mut found = false;
        let lines: Vec<String> = now
            .markdown
            .split('\n')
            .map(|l| match boxed(l) {
                Some((was, words)) if !found && was != done && Some(words) == wanted.as_deref() => {
                    found = true;
                    let at = l.find('[').unwrap_or(0);
                    let after = l[at..].find(']').map_or(l.len(), |n| at + n + 1);
                    format!("{}[{}]{}", &l[..at], if done { "x" } else { " " }, &l[after..])
                }
                _ => l.to_string(),
            })
            .collect();
        if !found {
            return Err(anyhow!("That line of the notes has changed. Open the meeting to tick it there."));
        }
        self.save_notes(meeting_id, &lines.join("\n"), Some(&now.markdown)).await?;
        Ok(())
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
    pub async fn note_tick(state: Lib<'_>, meeting_id: String, line: String, done: bool) -> Result<(), String> {
        state.0.as_ref().map_err(Clone::clone)?.note_tick(&meeting_id, &line, done).await.map_err(plainly)
    }
}

#[cfg(test)]
#[path = "typed_tests.rs"]
mod tests;
