//! Promises (a prototype): everything the summaries say someone took on, gathered from every
//! meeting; and what to know before meeting someone again. Like the people map, nothing here is
//! stored and no AI is asked: each answer is read afresh from the summaries, so a changed or
//! deleted meeting leaves nothing behind.

use std::collections::{BTreeSet, HashSet};

use anyhow::Result;
use serde::Serialize;

use crate::library::Library;
use crate::people_links::{Chosen, MapMe, Met, TalksAbout, Which};
use crate::people_names::{decisions, tasks, Names};

/// The most people one "Before you meet" is about
pub const MOST_ASKED: usize = 8;
/// How many earlier meetings it shows
const LAST_MEETINGS: usize = 3;
/// How many topics it shows
const MOST_TOPICS: usize = 8;

/// Who took something on: the person it means, or only the words when nobody (or two people) fit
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
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Before {
    pub people: Vec<MapMe>,
    pub me: Option<MapMe>,
    /// Meetings where all of them spoke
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

impl Library {
    async fn who_is_me(&self) -> Result<Option<MapMe>> {
        let me: Option<(String, String)> = sqlx::query_as("SELECT id, name FROM people WHERE is_me = 1 ORDER BY id LIMIT 1").fetch_optional(&self.pool).await?;
        Ok(me.map(|(id, name)| MapMe { id, name }))
    }

    async fn promised(&self, meetings: &[Chosen], people: &[(String, String)]) -> Result<Vec<Promise>> {
        let names = Names::new(people.iter().map(|p| p.1.as_str()));
        let summaries = self.summaries(&meetings.iter().map(|m| m.met.id.as_str()).collect()).await?;
        let mut out = Vec::new();
        for m in meetings {
            let Some(text) = summaries.get(&m.met.id) else { continue };
            out.extend(tasks(text).into_iter().map(|t| {
                let mut by: Vec<PromiseBy> = Vec::new();
                for written in t.owners {
                    let one = match names.owner(&written) {
                        Some(i) => PromiseBy { id: Some(people[i].0.clone()), name: people[i].1.clone() },
                        None => PromiseBy { id: None, name: written },
                    };
                    // "Sam, Sam B." can be one person
                    if !by.contains(&one) {
                        by.push(one);
                    }
                }
                Promise { task: t.task, by, due: t.due, at: t.at, meeting: m.met.clone() }
            }));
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
        let earlier = latest
            .iter()
            .map(|m| Earlier { meeting: m.met.clone(), decisions: summaries.get(&m.met.id).map(|t| decisions(t)).unwrap_or_default() })
            .collect();

        let wanted: HashSet<&str> = asked.iter().map(|i| people[*i].0.as_str()).collect();
        let is_theirs = |p: &Promise| p.by.iter().any(|b| b.id.as_deref().is_some_and(|id| wanted.contains(id)));
        let is_mine = |p: &Promise| me.as_ref().is_some_and(|m| p.by.iter().any(|b| b.id.as_deref() == Some(m.id.as_str())));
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
