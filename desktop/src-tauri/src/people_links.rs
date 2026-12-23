//! Who meets with whom (parity, People): the people map, what a person's page says about them
//! beyond their own meetings, searching what they said, and renaming or removing a person.
//!
//! Nothing here is stored. Each answer is read afresh from the meetings, so a deleted or changed
//! meeting leaves nothing behind. Two people are linked by each meeting where both were named
//! speakers, and by each meeting where one of them named the other while the other was not there.
//! Meetings waiting to be deleted never count.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::edits::clean_name;
use crate::library::{format_time, parse_time, Library};
use crate::people_names::{tasks, Named, Names};
use crate::speakers::PersonLine;
use crate::writes::now_text;

/// The most people drawn on the map
pub const MOST_PEOPLE: usize = 40;
/// The most transcript lines read for mentions in one map
pub const MOST_LINES: i64 = 200_000;
/// The most lines one search of what a person said gives back
pub const MOST_SAID: usize = 200;
/// The most mentions a person's page lists
pub const MOST_MENTIONS: usize = 100;
/// The most owners nobody matches that the map lists
const MOST_OWNERS: usize = 30;
/// The folder filter's word for meetings in no folder (folder ids all begin "folder-")
pub const NO_FOLDER: &str = "none";

/// Which meetings to look at. Times are RFC 3339; `from` counts, `to` does not.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Which {
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    /// A folder's id, `NO_FOLDER`, or None for every meeting
    #[serde(default)]
    pub folder: Option<String>,
}

/// What the map draws
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct MapAsk {
    #[serde(flatten)]
    pub which: Which,
    /// Lines for fewer meetings together than this are left out
    #[serde(default)]
    pub at_least: usize,
    #[serde(default)]
    pub mentions: bool,
    #[serde(default)]
    pub hide_me: bool,
}

/// A meeting as a link names it
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Met {
    pub id: String,
    pub title: String,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapPerson {
    pub id: String,
    pub name: String,
    pub meetings: usize,
    /// The folder most of these meetings are in
    pub folder_id: Option<String>,
}

/// Two people, and the meetings that link them, newest first
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapLine {
    pub a: String,
    pub b: String,
    /// Both spoke there
    pub together: Vec<Met>,
    /// One named the other, who was not there
    pub mentioned: Vec<Met>,
}

/// Someone a summary gives a task to who is nobody in People, and in how many meetings
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UnknownOwner {
    pub name: String,
    pub meetings: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapMe {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PeopleMap {
    /// Those met most first
    pub people: Vec<MapPerson>,
    pub lines: Vec<MapLine>,
    /// How many more people there are than the map draws
    pub left_out: usize,
    /// People with no line left at this minimum, not drawn
    pub apart: usize,
    /// Meetings the choice covers
    pub meetings: usize,
    /// Of those, meetings with a transcript and no named speaker
    pub unnamed: usize,
    /// Mentions of a name two people share
    pub shared_names: usize,
    /// Not every line was read for mentions
    pub cut: bool,
    pub owners: Vec<UnknownOwner>,
    pub me: Option<MapMe>,
}

/// Someone this person meets, and how often
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeetsWith {
    pub id: String,
    pub name: String,
    pub meetings: usize,
}

/// Something this person took on
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Commitment {
    pub task: String,
    pub due: Option<String>,
    pub at: Option<f64>,
    pub meeting: Met,
}

/// How often a topic comes up in this person's meetings
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TalksAbout {
    pub topic: String,
    pub meetings: usize,
}

/// What a person's page adds to their own meetings
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonLinks {
    pub meets: Vec<MeetsWith>,
    pub committed: Vec<Commitment>,
    /// Lines that name them in meetings they were not in, newest meeting first
    pub mentioned: Vec<PersonLine>,
    /// How many more such lines there are
    pub more_mentions: usize,
    /// Mentions of a name they share with someone else
    pub shared_names: usize,
    pub talks_about: Vec<TalksAbout>,
}

/// Lines a person said that hold some words
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SaidFound {
    pub lines: Vec<PersonLine>,
    /// Every match, also those past `MOST_SAID`
    pub total: usize,
}

/// A meeting as read for the links
#[derive(Debug, Clone)]
pub(crate) struct Chosen {
    pub met: Met,
    pub at: Option<DateTime<Utc>>,
    pub folder: Option<String>,
}

/// People by their place in the list, with their ids and names
pub(crate) type People = Vec<(String, String)>;

/// Newest first; meetings with no readable time last
fn newest_first(meetings: &mut [Chosen]) {
    meetings.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.met.id.cmp(&b.met.id)));
}

/// A choice's end, or a plain refusal when it is no time
fn bound(text: Option<&str>) -> Result<Option<DateTime<Utc>>> {
    match text.filter(|t| !t.trim().is_empty()) {
        None => Ok(None),
        Some(t) => parse_time(t).map(Some).ok_or_else(|| anyhow!("That date could not be read.")),
    }
}

/// Which folder comes up most; a tie goes to the one named first in the list of folders, and any
/// folder wins over none
fn most_common(count: &HashMap<Option<String>, usize>, order: &[String]) -> Option<String> {
    let place = |f: &Option<String>| f.as_ref().map_or(usize::MAX, |f| order.iter().position(|o| o == f).unwrap_or(order.len()));
    count.iter().min_by_key(|(f, n)| (std::cmp::Reverse(**n), place(f))).and_then(|(f, _)| f.clone())
}

/// LIKE patterns that find a name's first word however its accents are stored
fn name_patterns(name: &str) -> [String; 2] {
    let first = name.split_whitespace().next().unwrap_or_default();
    [first.nfc().collect::<String>(), first.nfd().collect::<String>()].map(|n| crate::search::like_exact(&n))
}

impl Library {
    /// The meetings a choice covers, newest first
    pub(crate) async fn chosen(&self, which: &Which) -> Result<Vec<Chosen>> {
        let (from, to) = (bound(which.from.as_deref())?, bound(which.to.as_deref())?);
        let rows: Vec<(String, String, Option<String>, Option<String>)> =
            sqlx::query_as("SELECT id, title, CAST(created_at AS TEXT), folder_id FROM meetings WHERE delete_requested_at IS NULL")
                .fetch_all(&self.pool)
                .await?;
        let mut out: Vec<Chosen> = rows
            .into_iter()
            .map(|(id, title, created, folder)| {
                let at = created.as_deref().and_then(parse_time);
                Chosen { met: Met { id, title, created_at: at.map(format_time) }, at, folder }
            })
            .filter(|m| match which.folder.as_deref() {
                None | Some("") => true,
                Some(NO_FOLDER) => m.folder.is_none(),
                Some(f) => m.folder.as_deref() == Some(f),
            })
            .filter(|m| from.is_none_or(|f| m.at.is_some_and(|at| at >= f)) && to.is_none_or(|t| m.at.is_some_and(|at| at < t)))
            .collect();
        newest_first(&mut out);
        Ok(out)
    }

    pub(crate) async fn everyone(&self) -> Result<People> {
        Ok(sqlx::query_as("SELECT id, name FROM people ORDER BY name COLLATE NOCASE, id").fetch_all(&self.pool).await?)
    }

    /// Everyone's names, and those they had before
    pub(crate) async fn names(&self, people: &People) -> Result<Names> {
        let place: HashMap<&str, usize> = people.iter().enumerate().map(|(i, (id, _))| (id.as_str(), i)).collect();
        let earlier: Vec<(String, String)> = sqlx::query_as("SELECT person_id, name FROM person_earlier_names").fetch_all(&self.pool).await?;
        Ok(Names::new(people.iter().map(|p| p.1.as_str())).also(earlier.iter().filter_map(|(id, name)| Some((*place.get(id.as_str())?, name.as_str())))))
    }

    /// Who spoke in each meeting, by their place in `people`
    pub(crate) async fn rooms(&self, people: &People) -> Result<HashMap<String, BTreeSet<usize>>> {
        let place: HashMap<&str, usize> = people.iter().enumerate().map(|(i, (id, _))| (id.as_str(), i)).collect();
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT DISTINCT meeting_id, person_id FROM meeting_speakers WHERE person_id IS NOT NULL").fetch_all(&self.pool).await?;
        let mut rooms: HashMap<String, BTreeSet<usize>> = HashMap::new();
        for (meeting, person) in rows {
            if let Some(i) = place.get(person.as_str()) {
                rooms.entry(meeting).or_default().insert(*i);
            }
        }
        Ok(rooms)
    }

    /// The summaries of these meetings, as Markdown
    pub(crate) async fn summaries(&self, wanted: &HashSet<&str>) -> Result<HashMap<String, String>> {
        let rows: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT meeting_id, COALESCE(result_backup, result) FROM summary_processes").fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .filter(|(id, _)| wanted.contains(id.as_str()))
            .filter_map(|(id, json)| Some((id, crate::summary_formats::readable(&json?)?)))
            .collect())
    }

    /// The people map for a choice of meetings
    pub async fn people_map(&self, ask: &MapAsk) -> Result<PeopleMap> {
        self.people_map_within(ask, MOST_LINES).await
    }

    async fn people_map_within(&self, ask: &MapAsk, most_lines: i64) -> Result<PeopleMap> {
        let people = self.everyone().await?;
        let me: Option<(String, String)> = sqlx::query_as("SELECT id, name FROM people WHERE is_me = 1 ORDER BY id LIMIT 1").fetch_optional(&self.pool).await?;
        let hidden = me.as_ref().filter(|_| ask.hide_me).and_then(|(id, _)| people.iter().position(|p| p.0 == *id));
        let meetings = self.chosen(&ask.which).await?;
        let order: HashMap<&str, usize> = meetings.iter().enumerate().map(|(i, m)| (m.met.id.as_str(), i)).collect();
        let rooms = self.rooms(&people).await?;
        let nobody = BTreeSet::new();
        let room = |m: &Chosen| rooms.get(&m.met.id).unwrap_or(&nobody);

        // Meetings are walked newest first, so each line's meetings come out newest first
        let mut spoke: BTreeMap<usize, usize> = BTreeMap::new();
        let mut folders: HashMap<usize, HashMap<Option<String>, usize>> = HashMap::new();
        let mut together: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (n, m) in meetings.iter().enumerate() {
            let here: Vec<usize> = room(m).iter().copied().filter(|p| Some(*p) != hidden).collect();
            for (i, a) in here.iter().enumerate() {
                *spoke.entry(*a).or_default() += 1;
                *folders.entry(*a).or_default().entry(m.folder.clone()).or_default() += 1;
                for b in &here[i + 1..] {
                    together.entry((*a, *b)).or_default().push(n);
                }
            }
        }

        // One naming another who was not there
        let mut mentioned: BTreeMap<(usize, usize), BTreeSet<usize>> = BTreeMap::new();
        let (mut shared_names, mut cut) = (0, false);
        if ask.mentions && !meetings.is_empty() {
            let place: HashMap<&str, usize> = people.iter().enumerate().map(|(i, (id, _))| (id.as_str(), i)).collect();
            let names = Names::new(people.iter().map(|p| p.1.as_str()));
            let mut read = 0;
            // Meeting by meeting, newest first, so a limit leaves out the oldest
            for (n, m) in meetings.iter().enumerate().filter(|(_, m)| !room(m).is_empty()) {
                let lines: Vec<(String, String)> = sqlx::query_as(
                    "SELECT s.person_id, t.transcript FROM transcripts t
                     JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
                     WHERE t.meeting_id = ? AND s.person_id IS NOT NULL LIMIT ?",
                )
                .bind(&m.met.id)
                .bind(most_lines - read + 1)
                .fetch_all(&self.pool)
                .await?;
                for (by, text) in lines {
                    if read == most_lines {
                        cut = true;
                        break;
                    }
                    read += 1;
                    let Some(by) = place.get(by.as_str()).copied().filter(|p| Some(*p) != hidden) else { continue };
                    for named in names.find(&text) {
                        match named {
                            Named::One(p) if p != by && Some(p) != hidden && !room(m).contains(&p) => {
                                mentioned.entry((by.min(p), by.max(p))).or_default().insert(n);
                            }
                            Named::One(_) => {}
                            Named::Shared(who) if who.iter().any(|p| room(m).contains(p)) => {}
                            Named::Shared(_) => shared_names += 1,
                        }
                    }
                }
                if cut {
                    break;
                }
            }
        }

        // Who is drawn: everyone here, or at a higher minimum those who still have a line
        together.retain(|_, m| m.len() >= ask.at_least.max(1));
        let linked: BTreeSet<usize> = together.keys().chain(mentioned.keys()).flat_map(|(a, b)| [*a, *b]).collect();
        let all: BTreeSet<usize> = spoke.keys().copied().chain(linked.iter().copied()).collect();
        let mut drawn: Vec<usize> = if ask.at_least > 1 { linked.into_iter().collect() } else { all.iter().copied().collect() };
        let apart = all.len() - drawn.len();
        let count = |p: usize| spoke.get(&p).copied().unwrap_or(0);
        // People are numbered by name, so the sort keeps ties by name
        drawn.sort_by_key(|p| std::cmp::Reverse(count(*p)));
        let left_out = drawn.len().saturating_sub(MOST_PEOPLE);
        drawn.truncate(MOST_PEOPLE);
        let shown: HashSet<usize> = drawn.iter().copied().collect();

        let met = |n: &usize| meetings[*n].met.clone();
        let pairs: BTreeSet<(usize, usize)> = together.keys().chain(mentioned.keys()).copied().collect();
        let lines = pairs
            .into_iter()
            .filter(|(a, b)| shown.contains(a) && shown.contains(b))
            .map(|pair| MapLine {
                a: people[pair.0].0.clone(),
                b: people[pair.1].0.clone(),
                together: together.get(&pair).map(|m| m.iter().map(met).collect()).unwrap_or_default(),
                mentioned: mentioned.get(&pair).map(|m| m.iter().map(met).collect()).unwrap_or_default(),
            })
            .collect();

        let folder_order: Vec<String> = self.folders().await?.into_iter().map(|f| f.id).collect();
        let people_drawn = drawn
            .iter()
            .map(|p| MapPerson {
                id: people[*p].0.clone(),
                name: people[*p].1.clone(),
                meetings: count(*p),
                folder_id: folders.get(p).and_then(|f| most_common(f, &folder_order)),
            })
            .collect();

        let with_words: Vec<(String,)> =
            sqlx::query_as("SELECT m.id FROM meetings m WHERE EXISTS (SELECT 1 FROM transcripts t WHERE t.meeting_id = m.id)").fetch_all(&self.pool).await?;
        let unnamed = with_words.iter().filter(|(id,)| order.contains_key(id.as_str()) && !rooms.contains_key(id)).count();

        Ok(PeopleMap {
            people: people_drawn,
            lines,
            left_out,
            apart,
            meetings: meetings.len(),
            unnamed,
            shared_names,
            cut,
            owners: self.unknown_owners(&people, &order).await?,
            me: me.map(|(id, name)| MapMe { id, name }),
        })
    }

    /// Owners in these meetings' summaries who are nobody in People
    async fn unknown_owners(&self, people: &People, wanted: &HashMap<&str, usize>) -> Result<Vec<UnknownOwner>> {
        let names = self.names(people).await?;
        let mut found: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for text in self.summaries(&wanted.keys().copied().collect()).await?.values() {
            let here: BTreeMap<String, String> =
                tasks(text).into_iter().flat_map(|t| t.owners).filter(|o| names.owner(o).is_none()).map(|o| (o.to_lowercase(), o)).collect();
            for (key, name) in here {
                let entry = found.entry(key).or_insert((name.clone(), 0));
                // The spelling shown does not depend on the order summaries were read in
                entry.0 = entry.0.clone().min(name);
                entry.1 += 1;
            }
        }
        let mut out: Vec<UnknownOwner> = found.into_values().map(|(name, meetings)| UnknownOwner { name, meetings }).collect();
        out.sort_by_key(|o| std::cmp::Reverse(o.meetings));
        out.truncate(MOST_OWNERS);
        Ok(out)
    }

    /// What a person's page says beyond their own meetings; None when they are gone
    pub async fn person_links(&self, id: &str) -> Result<Option<PersonLinks>> {
        let people = self.everyone().await?;
        let Some(who) = people.iter().position(|p| p.0 == id) else { return Ok(None) };
        let names = self.names(&people).await?;
        let meetings = self.chosen(&Which::default()).await?;
        let rooms = self.rooms(&people).await?;
        let by_id: HashMap<&str, usize> = meetings.iter().enumerate().map(|(i, m)| (m.met.id.as_str(), i)).collect();
        let there = |meeting: &str| rooms.get(meeting).is_some_and(|r| r.contains(&who));

        let mut meets: BTreeMap<usize, usize> = BTreeMap::new();
        for m in meetings.iter().filter(|m| there(&m.met.id)) {
            for other in rooms[&m.met.id].iter().filter(|p| **p != who) {
                *meets.entry(*other).or_default() += 1;
            }
        }
        let mut meets: Vec<MeetsWith> =
            meets.into_iter().map(|(p, n)| MeetsWith { id: people[p].0.clone(), name: people[p].1.clone(), meetings: n }).collect();
        meets.sort_by_key(|m| std::cmp::Reverse(m.meetings));

        let summaries = self.summaries(&by_id.keys().copied().collect()).await?;
        let mut committed = Vec::new();
        for m in &meetings {
            let Some(text) = summaries.get(&m.met.id) else { continue };
            committed.extend(tasks(text).into_iter().filter(|t| t.owners.iter().any(|o| names.owner(o) == Some(who))).map(|t| Commitment {
                task: t.task,
                due: t.due,
                at: t.at,
                meeting: m.met.clone(),
            }));
        }

        // Only lines that hold their first name are read; the rules then decide
        let [composed, apart] = name_patterns(&people[who].1);
        let rows: Vec<(String, String, String, Option<f64>)> = sqlx::query_as(
            "SELECT id, meeting_id, transcript, audio_start_time FROM transcripts
             WHERE transcript LIKE ? ESCAPE '\\' OR transcript LIKE ? ESCAPE '\\'",
        )
        .bind(composed)
        .bind(apart)
        .fetch_all(&self.pool)
        .await?;
        let mut shared_names = 0;
        let mut mentions: Vec<(usize, PersonLine)> = Vec::new();
        for (line_id, meeting_id, text, start) in rows {
            let Some(n) = by_id.get(meeting_id.as_str()).copied().filter(|_| !there(&meeting_id)) else { continue };
            let found = names.find(&text);
            let somebody_else_here = |w: &Vec<usize>| w.iter().any(|p| rooms.get(&meeting_id).is_some_and(|r| r.contains(p)));
            shared_names += found.iter().filter(|f| matches!(f, Named::Shared(w) if w.contains(&who) && !somebody_else_here(w))).count();
            if found.contains(&Named::One(who)) {
                let met = &meetings[n].met;
                mentions.push((
                    n,
                    PersonLine {
                        line_id,
                        meeting_id,
                        meeting_title: met.title.clone(),
                        meeting_created_at: met.created_at.clone(),
                        text,
                        start: start.unwrap_or(0.0),
                    },
                ));
            }
        }
        mentions.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.start.total_cmp(&b.1.start)).then_with(|| a.1.line_id.cmp(&b.1.line_id)));
        let more_mentions = mentions.len().saturating_sub(MOST_MENTIONS);
        mentions.truncate(MOST_MENTIONS);

        let topics: Vec<(String, i64)> = sqlx::query_as(
            "SELECT MIN(t.topic), COUNT(DISTINCT t.meeting_id) FROM meeting_topics t
             JOIN meetings m ON m.id = t.meeting_id AND m.delete_requested_at IS NULL
             WHERE t.meeting_id IN (SELECT meeting_id FROM meeting_speakers WHERE person_id = ?)
             GROUP BY t.topic ORDER BY COUNT(DISTINCT t.meeting_id) DESC, t.topic",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;

        Ok(Some(PersonLinks {
            meets,
            committed,
            mentioned: mentions.into_iter().map(|(_, l)| l).collect(),
            more_mentions,
            shared_names,
            talks_about: topics.into_iter().map(|(topic, n)| TalksAbout { topic, meetings: n as usize }).collect(),
        }))
    }

    /// Lines a person said that hold the words, in every meeting, newest meeting first
    pub async fn person_said(&self, id: &str, query: &str) -> Result<SaidFound> {
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if !crate::search::long_enough(&query) {
            return Ok(SaidFound { lines: Vec::new(), total: 0 });
        }
        let holds = crate::search::holds("t.transcript", 2);
        let [typed, lower, upper, title] = crate::search::spellings(&query);
        type Row = (String, String, String, Option<String>, String, Option<f64>);
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT t.id, m.id, m.title, CAST(m.created_at AS TEXT), t.transcript, t.audio_start_time
             FROM transcripts t
             JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             JOIN meetings m ON m.id = t.meeting_id AND m.delete_requested_at IS NULL
             WHERE s.person_id = ?1 AND {holds}"
        )))
        .bind(id)
        .bind(crate::search::like_pattern(&query))
        .bind(typed)
        .bind(lower)
        .bind(upper)
        .bind(title)
        .fetch_all(&self.pool)
        .await?;
        let mut lines: Vec<(Option<DateTime<Utc>>, PersonLine)> = rows
            .into_iter()
            .map(|(line_id, meeting_id, meeting_title, created, text, start)| {
                let at = created.as_deref().and_then(parse_time);
                (at, PersonLine { line_id, meeting_id, meeting_title, meeting_created_at: at.map(format_time), text, start: start.unwrap_or(0.0) })
            })
            .collect();
        lines.sort_by(|(a_at, a), (b_at, b)| {
            b_at.cmp(a_at).then_with(|| a.meeting_id.cmp(&b.meeting_id)).then(a.start.total_cmp(&b.start)).then_with(|| a.line_id.cmp(&b.line_id))
        });
        let total = lines.len();
        Ok(SaidFound { lines: lines.into_iter().take(MOST_SAID).map(|(_, l)| l).collect(), total })
    }

    /// Gives a person another name, everywhere they are named. Words already in transcripts and
    /// summaries stay as they are.
    pub async fn person_rename(&self, id: &str, name: &str) -> Result<String> {
        let name = clean_name(name)?;
        let mut tx = self.person_change().await?;
        let (before, _, _) = Self::own_person(&mut tx, id).await?;
        if before == name {
            return Ok(name);
        }
        let taken: Option<(String,)> =
            sqlx::query_as("SELECT name FROM people WHERE name = ? COLLATE NOCASE AND id != ?").bind(&name).bind(id).fetch_optional(&mut *tx).await?;
        if let Some((other,)) = taken {
            return Err(anyhow!("There is already someone called {other}. If they are the same person, use \u{201c}Same person as\u{201d}."));
        }
        sqlx::query("UPDATE people SET name = ?, updated_at = ? WHERE id = ?").bind(&name).bind(now_text()).bind(id).execute(&mut *tx).await?;
        // Their meetings read differently now (sync and the Markdown export go by this time)
        sqlx::query(
            "UPDATE meetings SET updated_at = ? WHERE origin_device IS NULL AND id IN (SELECT meeting_id FROM meeting_speakers WHERE person_id = ?)",
        )
        .bind(now_text())
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(name)
    }

    /// Removes a person. Their meetings and words stay; where they were named, the speaker has no
    /// name again, and the voice remembered for them is forgotten. Returns how many meetings that is.
    pub async fn person_remove(&self, id: &str) -> Result<u64> {
        let mut tx = self.person_change().await?;
        let (name, _, _) = Self::own_person(&mut tx, id).await?;
        Self::only_named_here(&mut tx, id, &name, "removed").await?;
        let meetings = sqlx::query("UPDATE meetings SET updated_at = ? WHERE id IN (SELECT meeting_id FROM meeting_speakers WHERE person_id = ?)")
            .bind(now_text())
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        // Where they were only said to be there, nothing of them is left
        sqlx::query(
            "DELETE FROM meeting_speakers WHERE person_id = ?1 AND voiceprint IS NULL
             AND NOT EXISTS (SELECT 1 FROM transcripts t WHERE t.meeting_id = meeting_speakers.meeting_id AND t.speaker = meeting_speakers.speaker_key)",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE meeting_speakers SET person_id = NULL, voiceprint = NULL, voiceprint_lines = NULL WHERE person_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM people WHERE id = ?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(meetings)
    }
}

pub mod commands {
    //! The window's way in. Reading problems are logged by kind; people see a plain sentence.
    use super::*;

    type Lib<'a> = tauri::State<'a, crate::State>;

    fn library<'a>(state: &'a Lib<'_>) -> Result<&'a std::sync::Arc<Library>, String> {
        state.0.as_ref().map_err(Clone::clone)
    }

    /// This app's own sentences are shown; anything the database says is not
    pub(crate) fn plainly(e: anyhow::Error) -> String {
        if e.downcast_ref::<sqlx::Error>().is_some() {
            eprintln!("people: the library could not be read or changed");
            return "The library could not be read. Try again.".into();
        }
        e.to_string()
    }

    #[tauri::command]
    pub async fn people_map(state: Lib<'_>, ask: MapAsk) -> Result<PeopleMap, String> {
        library(&state)?.people_map(&ask).await.map_err(plainly)
    }

    #[tauri::command]
    pub async fn person_links(state: Lib<'_>, person_id: String) -> Result<Option<PersonLinks>, String> {
        library(&state)?.person_links(&person_id).await.map_err(plainly)
    }

    #[tauri::command]
    pub async fn person_said(state: Lib<'_>, person_id: String, query: String) -> Result<SaidFound, String> {
        library(&state)?.person_said(&person_id, &query).await.map_err(plainly)
    }

    #[tauri::command]
    pub async fn person_rename(state: Lib<'_>, person_id: String, name: String) -> Result<String, String> {
        library(&state)?.person_rename(&person_id, &name).await.map_err(plainly)
    }

    #[tauri::command]
    pub async fn person_remove(state: Lib<'_>, person_id: String) -> Result<u64, String> {
        library(&state)?.person_remove(&person_id).await.map_err(plainly)
    }
}

#[cfg(test)]
#[path = "people_links_tests.rs"]
mod tests;
