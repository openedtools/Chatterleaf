//! Promises (a prototype): everything the summaries and the typed notes say someone took on, gathered from every
//! meeting; and what to know before meeting someone again. Like the people map, nothing here is
//! stored and no AI is asked: each answer is read afresh from them, so a changed or
//! deleted meeting leaves nothing behind.

use std::collections::{BTreeSet, HashMap, HashSet};

use anyhow::Result;
use serde::Serialize;

use crate::library::Library;
use crate::people_links::{Chosen, MapMe, Met, TalksAbout, Which};
use crate::people_names::{decisions, every_task, Names, Task};
use crate::typed;

/// The most people one "Before you meet" is about
pub const MOST_ASKED: usize = 8;
/// How many earlier meetings it shows
const LAST_MEETINGS: usize = 3;
/// How many lines of the last meeting's notes it shows
const NOTE_LINES: usize = 5;
/// The person's own promise, when nobody is marked "This is me"
pub const YOU: &str = "You";
/// How many topics it shows
const MOST_TOPICS: usize = 8;

/// Who took something on: the person it means, or only the words when nobody (or two people) fit.
/// A promise by nobody at all has no owner a summary named.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PromiseBy {
    pub id: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Promise {
    pub task: String,
    pub by: Vec<PromiseBy>,
    /// As the summary writes it ("Friday"), not worked out
    pub due: Option<String>,
    pub at: Option<f64>,
    pub meeting: Met,
    /// The line of the typed notes it stands on; None when a summary says it
    pub line: Option<String>,
    /// How many lines before it there say the same
    pub nth: usize,
    /// Ticked in the notes
    pub done: bool,
    /// Those notes are another device's, so the tick cannot go in them
    pub fixed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Promises {
    /// Newest meeting first, in the order each summary has them
    pub promises: Vec<Promise>,
    pub me: Option<MapMe>,
}

/// An earlier meeting with them, and what was decided there
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Earlier {
    pub meeting: Met,
    pub decisions: Vec<String>,
    /// The first lines of what was typed there, for the latest meeting only
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Before {
    pub people: Vec<MapMe>,
    pub me: Option<MapMe>,
    /// Meetings where all of them were
    pub times: usize,
    /// The latest of those, newest first
    pub earlier: Vec<Earlier>,
    /// What they took on, in any meeting
    pub theirs: Vec<Promise>,
    /// What "This is me" took on in meetings any of them spoke in
    pub yours: Vec<Promise>,
    /// What those meetings were about, most often first
    pub topics: Vec<TalksAbout>,
}

/// "Priya to write the plan" and "Sam will test it" as theirs, when the library knows that name
fn owned(t: Task, names: &Names) -> Task {
    if !t.owners.is_empty() {
        return t;
    }
    for joint in [" to ", " will ", " needs to ", " should ", ": "] {
        let Some((who, rest)) = t.task.split_once(joint) else { continue };
        let owners = crate::people_names::owners(who);
        if !owners.is_empty() && owners.iter().all(|n| names.owner(n).is_some()) && !rest.trim().is_empty() {
            let (task, due) = typed::by_when(rest.trim());
            return Task { owners, task, due: t.due.or(due), at: t.at };
        }
    }
    t
}

/// A task's words alone, for telling that two lines say the same
fn same_words(task: &str) -> String {
    task.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

impl Library {
    /// Every meeting's typed notes
    async fn typed_notes(&self) -> Result<HashMap<String, String>> {
        Ok(sqlx::query_as::<_, (String, String)>("SELECT meeting_id, body_markdown FROM meeting_user_notes").fetch_all(&self.pool).await?.into_iter().collect())
    }

    async fn who_is_me(&self) -> Result<Option<MapMe>> {
        let me: Option<(String, String)> = sqlx::query_as("SELECT id, name FROM people WHERE is_me = 1 ORDER BY id LIMIT 1").fetch_optional(&self.pool).await?;
        Ok(me.map(|(id, name)| MapMe { id, name }))
    }

    async fn promised(&self, meetings: &[Chosen], people: &[(String, String)]) -> Result<Vec<Promise>> {
        let names = Names::new(people.iter().map(|p| p.1.as_str()));
        let summaries = self.summaries(&meetings.iter().map(|m| m.met.id.as_str()).collect()).await?;
        let notes = self.typed_notes().await?;
        let elsewhere: HashSet<String> =
            sqlx::query_scalar("SELECT id FROM meetings WHERE origin_device IS NOT NULL").fetch_all(&self.pool).await?.into_iter().collect();
        let me = self.who_is_me().await?;
        let mine = me.map_or(PromiseBy { id: None, name: YOU.into() }, |m| PromiseBy { id: Some(m.id), name: m.name });
        let mut out: Vec<Promise> = Vec::new();
        for m in meetings {
            let typed = notes.get(&m.met.id).map(|n| typed::noted(n, |name| names.knows(name))).unwrap_or_default();
            let here = out.len();
            let person = |written: String| match names.owner(&written) {
                _ if typed::is_me(&written) => mine.clone(),
                Some(i) => PromiseBy { id: Some(people[i].0.clone()), name: people[i].1.clone() },
                None => PromiseBy { id: None, name: written },
            };
            out.extend(typed.into_iter().map(|t| {
                let mut by: Vec<PromiseBy> = Vec::new();
                match t.whose {
                    typed::Whose::Mine => by.push(mine.clone()),
                    typed::Whose::Unsure => {}
                    typed::Whose::Theirs(who) => {
                        for one in who.into_iter().map(&person) {
                            if !by.contains(&one) {
                                by.push(one);
                            }
                        }
                    }
                }
                let fixed = elsewhere.contains(&m.met.id);
                Promise { task: t.task, by, due: t.due, at: None, meeting: m.met.clone(), line: Some(t.line), nth: t.nth, done: t.done, fixed }
            }));
            let Some(text) = summaries.get(&m.met.id) else { continue };
            // A summary that tidied the notes says the same again: the note's own line stands
            let said: Vec<(String, Vec<PromiseBy>)> = out[here..].iter().map(|p| (same_words(&p.task), p.by.clone())).collect();
            // Whoever the notes already have it from is left out; anyone else took it on too
            let rest = |mut p: Promise| {
                let words = same_words(&p.task);
                let noted: Vec<_> = said.iter().filter(|(w, _)| *w == words).collect();
                if noted.is_empty() {
                    return Some(p);
                }
                if p.by.is_empty() || noted.iter().any(|(_, by)| by.is_empty()) {
                    return None;
                }
                p.by.retain(|b| !noted.iter().any(|(_, by)| by.contains(b)));
                (!p.by.is_empty()).then_some(p)
            };
            let told = every_task(text).into_iter().map(|t| owned(t, &names)).map(|t| {
                let mut by: Vec<PromiseBy> = Vec::new();
                for one in t.owners.into_iter().map(&person) {
                    // "Sam, Sam B." can be one person
                    if !by.contains(&one) {
                        by.push(one);
                    }
                }
                Promise { task: t.task, by, due: t.due, at: t.at, meeting: m.met.clone(), line: None, nth: 0, done: false, fixed: false }
            });
            out.extend(told.filter_map(rest));
        }
        Ok(out)
    }

    /// Everything anyone took on, in every meeting
    pub async fn promises(&self) -> Result<Promises> {
        let meetings = self.chosen(&Which::default()).await?;
        let people = self.everyone().await?;
        Ok(Promises { promises: self.promised(&meetings, &people).await?, me: self.who_is_me().await? })
    }

    /// What to know before meeting these people; those who are gone are left out
    pub async fn before_meeting(&self, ids: &[String]) -> Result<Before> {
        let people = self.everyone().await?;
        let me = self.who_is_me().await?;
        let mut asked: Vec<usize> = Vec::new();
        for id in ids {
            // Yourself is always there
            if me.as_ref().is_some_and(|m| m.id == *id) {
                continue;
            }
            if let Some(i) = people.iter().position(|p| p.0 == *id).filter(|i| !asked.contains(i)) {
                asked.push(i);
            }
        }
        asked.truncate(MOST_ASKED);
        let meetings = self.chosen(&Which::default()).await?;
        let rooms = self.rooms(&people).await?;
        let nobody = BTreeSet::new();
        let room = |m: &Chosen| rooms.get(&m.met.id).unwrap_or(&nobody);
        let together: Vec<&Chosen> = meetings.iter().filter(|m| !asked.is_empty() && asked.iter().all(|p| room(m).contains(p))).collect();
        let met_any: HashSet<&str> = meetings.iter().filter(|m| asked.iter().any(|p| room(m).contains(p))).map(|m| m.met.id.as_str()).collect();

        let latest: Vec<&Chosen> = together.iter().copied().take(LAST_MEETINGS).collect();
        let summaries = self.summaries(&latest.iter().map(|m| m.met.id.as_str()).collect()).await?;
        let notes = self.typed_notes().await?;
        let earlier = latest
            .iter()
            .enumerate()
            .map(|(n, m)| {
                let typed = notes.get(&m.met.id).map(String::as_str).unwrap_or_default();
                let mut settled = typed::noted_decisions(typed);
                for d in summaries.get(&m.met.id).map(|t| decisions(t)).unwrap_or_default() {
                    if !settled.iter().any(|s| same_words(s) == same_words(&d)) {
                        settled.push(d);
                    }
                }
                Earlier { meeting: m.met.clone(), decisions: settled, notes: if n == 0 { typed::opening(typed, NOTE_LINES) } else { Vec::new() } }
            })
            .collect();

        let wanted: HashSet<&str> = asked.iter().map(|i| people[*i].0.as_str()).collect();
        let is_theirs = |p: &Promise| p.by.iter().any(|b| b.id.as_deref().is_some_and(|id| wanted.contains(id)));
        let is_mine = |p: &Promise| p.by.iter().any(|b| match (&b.id, &me) {
            (Some(id), Some(m)) => *id == m.id,
            (None, None) => b.name == YOU,
            _ => false,
        });
        let all = self.promised(&meetings, &people).await?;
        let theirs = all.iter().filter(|p| is_theirs(p)).cloned().collect();
        // Something taken on together stands once, with theirs
        let yours = all.iter().filter(|p| is_mine(p) && !is_theirs(p) && met_any.contains(p.meeting.id.as_str())).cloned().collect();

        let here: HashSet<&str> = together.iter().map(|m| m.met.id.as_str()).collect();
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT meeting_id, topic FROM meeting_topics ORDER BY topic, meeting_id").fetch_all(&self.pool).await?;
        let mut topics: Vec<TalksAbout> = Vec::new();
        for (_, topic) in rows.into_iter().filter(|(m, _)| here.contains(m.as_str())) {
            match topics.iter_mut().find(|t| t.topic.eq_ignore_ascii_case(&topic)) {
                Some(t) => t.meetings += 1,
                None => topics.push(TalksAbout { topic, meetings: 1 }),
            }
        }
        topics.sort_by_key(|t| std::cmp::Reverse(t.meetings));
        topics.truncate(MOST_TOPICS);

        Ok(Before {
            people: asked.iter().map(|i| MapMe { id: people[*i].0.clone(), name: people[*i].1.clone() }).collect(),
            me,
            times: together.len(),
            earlier,
            theirs,
            yours,
            topics,
        })
    }
}

pub mod commands {
    //! The window's way in
    use super::*;
    use crate::people_links::commands::plainly;

    type Lib<'a> = tauri::State<'a, crate::State>;

    #[tauri::command]
    pub async fn promises_all(state: Lib<'_>) -> Result<Promises, String> {
        state.0.as_ref().map_err(Clone::clone)?.promises().await.map_err(plainly)
    }

    #[tauri::command]
    pub async fn before_meeting(state: Lib<'_>, people: Vec<String>) -> Result<Before, String> {
        state.0.as_ref().map_err(Clone::clone)?.before_meeting(&people).await.map_err(plainly)
    }
}

#[cfg(test)]
#[path = "promises_tests.rs"]
mod tests;
