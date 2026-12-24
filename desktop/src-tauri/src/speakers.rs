//! Speakers of one meeting and the people they are (plan AE5b), kept the way the earlier app keeps
//! them so both apps read the same library:
//!
//! * A meeting's speakers are numbered slots ("S1", "S2") in `meeting_speakers`; lines point at a
//!   slot by `transcripts.speaker`. Adding makes the next number. Removing leaves its lines with
//!   no speaker. Merging moves the lines and keeps the target's name (or the merged one's, when
//!   the target had none); their remembered voices are blended, weighted by how many lines each
//!   came from. Splitting gives a speaker's lines from a chosen line onward to a new slot.
//! * "Sounds like": a slot's remembered voice (`voiceprint`, little-endian f32, unit length) is
//!   compared with the voices remembered for named people in other meetings. Suggestions only.
//! * People: merging moves every slot to the one kept and joins their notes; "This is me" marks
//!   one person at most (`is_me`). People from another device change there.
//!
//! Every change is one `BEGIN IMMEDIATE` transaction that first checks the meeting may be changed.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{anyhow, Result};
use serde::Serialize;

use crate::edits::{is_slot, Tx};
use crate::library::Library;
use crate::writes::now_text;

/// At or above this, a remembered voice is suggested (the earlier app's threshold)
pub const SUGGEST_FROM: f32 = 0.55;
/// At or above this, a suggestion is "likely" rather than "possible"
pub const LIKELY_FROM: f32 = 0.70;
/// Suggestions for one speaker
pub const MOST_SUGGESTIONS: usize = 3;
/// A person's notes, in characters
pub const NOTES_CHARS: usize = 20_000;
/// Lines shown on a person's page
pub const PERSON_LINES: usize = 200;

/// One speaker slot of a meeting
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Speaker {
    pub key: String,
    pub person_id: Option<String>,
    pub name: Option<String>,
    /// How many lines are theirs
    pub lines: i64,
    /// A voice is remembered for them
    pub voice: bool,
}

/// Someone a speaker sounds like
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    pub speaker_key: String,
    pub person_id: String,
    pub name: String,
    /// "likely" or "possible"
    pub strength: &'static str,
    /// How many other meetings their voice is remembered from
    pub meetings: usize,
    /// The first suggestion for this speaker, and this person is first nowhere else
    pub best: bool,
}

/// A line a person said, for their page
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonLine {
    pub line_id: String,
    pub meeting_id: String,
    pub meeting_title: String,
    pub meeting_created_at: Option<String>,
    pub text: String,
    pub start: f64,
}

/// A person's page
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonPage {
    pub id: String,
    pub name: String,
    pub notes: Option<String>,
    pub is_me: bool,
    /// From another device: changed there
    pub elsewhere: bool,
    pub voice: bool,
    pub lines: Vec<PersonLine>,
}

/// Where each person appears most: the folder they share most meetings with
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonFolder {
    pub person_id: String,
    pub folder_id: Option<String>,
}

/// A slot as read: key, person, name, lines, voice remembered
type SlotRow = (String, Option<String>, Option<String>, i64, bool);
/// A slot's person and voice: key, person, voice, the lines it came from
type VoiceRow = (String, Option<String>, Option<Vec<u8>>, Option<i64>);
/// A named person's remembered voices: name, voices, the meetings they come from
type Known = BTreeMap<String, (String, Vec<Vec<f32>>, HashSet<String>)>;

fn number(key: &str) -> Option<u32> {
    key.strip_prefix('S').and_then(|n| n.parse().ok())
}

fn check(key: &str) -> Result<()> {
    if is_slot(key) {
        Ok(())
    } else {
        Err(anyhow!("Only numbered speakers can be changed."))
    }
}

pub fn decode_voice(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

pub fn encode_voice(voice: &[f32]) -> Vec<u8> {
    voice.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Cosine similarity; None when the voices cannot be compared
pub fn similarity(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.is_empty() || a.len() != b.len() {
        return None;
    }
    let (mut dot, mut aa, mut bb) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        aa += x * x;
        bb += y * y;
    }
    let size = (aa * bb).sqrt();
    (size > 0.0 && size.is_finite()).then(|| dot / size)
}

/// Two voices as one, weighted by how many lines each came from, back to unit length
pub fn blend(a: (&[f32], i64), b: (&[f32], i64)) -> Option<Vec<f32>> {
    if a.0.len() != b.0.len() {
        return None;
    }
    let (wa, wb) = (a.1.max(1) as f32, b.1.max(1) as f32);
    let mixed: Vec<f32> = a.0.iter().zip(b.0).map(|(x, y)| x * wa + y * wb).collect();
    let size = mixed.iter().map(|v| v * v).sum::<f32>().sqrt();
    (size > 0.0 && size.is_finite()).then(|| mixed.iter().map(|v| v / size).collect())
}

async fn speakers_in(tx: &mut Tx, meeting_id: &str) -> Result<Vec<Speaker>> {
    let rows: Vec<SlotRow> = sqlx::query_as(
        "SELECT s.speaker_key, s.person_id, p.name,
                (SELECT COUNT(*) FROM transcripts t WHERE t.meeting_id = s.meeting_id AND t.speaker = s.speaker_key),
                s.voiceprint IS NOT NULL
         FROM meeting_speakers s LEFT JOIN people p ON p.id = s.person_id
         WHERE s.meeting_id = ?",
    )
    .bind(meeting_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut all: Vec<Speaker> = rows
        .into_iter()
        .filter(|r| is_slot(&r.0))
        .map(|(key, person_id, name, lines, voice)| Speaker {
            key,
            person_id,
            name,
            lines,
            voice,
        })
        .collect();
    // Lines can name a slot that has no row yet (as the earlier app's detection leaves them)
    let loose: Vec<(String, i64)> = sqlx::query_as(
        "SELECT speaker, COUNT(*) FROM transcripts WHERE meeting_id = ? AND speaker IS NOT NULL
         AND speaker NOT IN (SELECT speaker_key FROM meeting_speakers WHERE meeting_id = ?) GROUP BY speaker",
    )
    .bind(meeting_id)
    .bind(meeting_id)
    .fetch_all(&mut **tx)
    .await?;
    all.extend(loose.into_iter().filter(|(k, _)| is_slot(k)).map(|(key, lines)| Speaker {
        key,
        person_id: None,
        name: None,
        lines,
        voice: false,
    }));
    all.sort_by_key(|s| number(&s.key));
    Ok(all)
}

/// The next free slot number, counting slots and the slots lines name
pub(crate) async fn next_key(tx: &mut Tx, meeting_id: &str) -> Result<String> {
    let keys: Vec<(String,)> = sqlx::query_as(
        "SELECT speaker_key FROM meeting_speakers WHERE meeting_id = ?
         UNION SELECT DISTINCT speaker FROM transcripts WHERE meeting_id = ? AND speaker IS NOT NULL",
    )
    .bind(meeting_id)
    .bind(meeting_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(format!("S{}", keys.iter().filter_map(|(k,)| number(k)).max().unwrap_or(0) + 1))
}

async fn has_slot(tx: &mut Tx, meeting_id: &str, key: &str) -> Result<bool> {
    let (n,): (i64,) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?)
              + (SELECT COUNT(*) FROM transcripts WHERE meeting_id = ? AND speaker = ?)",
    )
    .bind(meeting_id)
    .bind(key)
    .bind(meeting_id)
    .bind(key)
    .fetch_one(&mut **tx)
    .await?;
    Ok(n > 0)
}

impl Library {
    /// A meeting's speakers, by number
    pub async fn speakers(&self, meeting_id: &str) -> Result<Vec<Speaker>> {
        let mut tx = self.pool.begin().await?;
        let all = speakers_in(&mut tx, meeting_id).await?;
        tx.rollback().await?;
        Ok(all)
    }

    /// Adds a speaker with the next number. Returns its key.
    pub async fn speaker_add(&self, meeting_id: &str) -> Result<String> {
        let mut tx = self.change(meeting_id).await?;
        let key = next_key(&mut tx, meeting_id).await?;
        Self::slot(&mut tx, meeting_id, &key).await?;
        Self::finish(tx, meeting_id).await?;
        Ok(key)
    }

    /// Removes a speaker; their lines are left with no speaker
    pub async fn speaker_remove(&self, meeting_id: &str, key: &str) -> Result<()> {
        check(key)?;
        let mut tx = self.change(meeting_id).await?;
        if !has_slot(&mut tx, meeting_id, key).await? {
            return Err(anyhow!("That speaker is no longer in the meeting."));
        }
        sqlx::query("UPDATE transcripts SET speaker = NULL, speaker_by_hand = 0 WHERE meeting_id = ? AND speaker = ?")
            .bind(meeting_id)
            .bind(key)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting_id)
            .bind(key)
            .execute(&mut *tx)
            .await?;
        Self::finish(tx, meeting_id).await
    }

    /// Merges `from` into `into`: every line, the voice, and the name when `into` has none
    pub async fn speaker_merge(&self, meeting_id: &str, from: &str, into: &str) -> Result<()> {
        check(from)?;
        check(into)?;
        if from == into {
            return Err(anyhow!("Pick another speaker to put these lines with."));
        }
        let mut tx = self.change(meeting_id).await?;
        for key in [from, into] {
            if !has_slot(&mut tx, meeting_id, key).await? {
                return Err(anyhow!("That speaker is no longer in the meeting."));
            }
        }
        Self::slot(&mut tx, meeting_id, from).await?;
        Self::slot(&mut tx, meeting_id, into).await?;
        sqlx::query("UPDATE transcripts SET speaker = ? WHERE meeting_id = ? AND speaker = ?")
            .bind(into)
            .bind(meeting_id)
            .bind(from)
            .execute(&mut *tx)
            .await?;
        let rows: Vec<VoiceRow> = sqlx::query_as(
            "SELECT speaker_key, person_id, voiceprint, voiceprint_lines FROM meeting_speakers
             WHERE meeting_id = ? AND speaker_key IN (?, ?)",
        )
        .bind(meeting_id)
        .bind(from)
        .bind(into)
        .fetch_all(&mut *tx)
        .await?;
        let row = |key: &str| rows.iter().find(|r| r.0 == key);
        let voice = |key: &str| row(key).and_then(|r| r.2.as_ref().map(|b| (decode_voice(b), r.3.unwrap_or(1))));
        let voice = match (voice(into), voice(from)) {
            // Voices that cannot be blended (another model's): the target's stays
            (Some(a), Some(b)) => Some(blend((&a.0, a.1), (&b.0, b.1)).map_or(a.clone(), |v| (v, a.1 + b.1))),
            (None, b) => b,
            (a, None) => a,
        };
        let person = row(into).and_then(|r| r.1.clone()).or_else(|| row(from).and_then(|r| r.1.clone()));
        sqlx::query(
            "UPDATE meeting_speakers SET person_id = ?, voiceprint = ?, voiceprint_lines = ? WHERE meeting_id = ? AND speaker_key = ?",
        )
        .bind(&person)
        .bind(voice.as_ref().map(|(v, _)| encode_voice(v)))
        .bind(voice.as_ref().map(|(_, n)| *n))
        .bind(meeting_id)
        .bind(into)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting_id)
            .bind(from)
            .execute(&mut *tx)
            .await?;
        Self::finish(tx, meeting_id).await
    }

    /// Gives a speaker's lines from `line_id` onward to a new speaker. Lines the person gave this
    /// speaker by hand stay, except the chosen one. Returns the new key and how many lines moved.
    pub async fn speaker_split(&self, meeting_id: &str, line_id: &str) -> Result<(String, usize)> {
        let mut tx = self.change(meeting_id).await?;
        let chosen: Option<(Option<String>, f64)> =
            sqlx::query_as("SELECT speaker, audio_start_time FROM transcripts WHERE id = ? AND meeting_id = ?")
                .bind(line_id)
                .bind(meeting_id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((Some(key), from)) = chosen else {
            return Err(anyhow!("Choose a line that has a speaker."));
        };
        check(&key)?;
        let earlier: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ? AND speaker = ? AND audio_start_time < ?")
                .bind(meeting_id)
                .bind(&key)
                .bind(from)
                .fetch_one(&mut *tx)
                .await?;
        if earlier.0 == 0 {
            return Err(anyhow!("That is this speaker's first line: choose a later one to split from."));
        }
        let new_key = next_key(&mut tx, meeting_id).await?;
        Self::slot(&mut tx, meeting_id, &key).await?;
        Self::slot(&mut tx, meeting_id, &new_key).await?;
        let moved = sqlx::query(
            "UPDATE transcripts SET speaker = ? WHERE meeting_id = ? AND speaker = ? AND audio_start_time >= ?
             AND (speaker_by_hand = 0 OR id = ?)",
        )
        .bind(&new_key)
        .bind(meeting_id)
        .bind(&key)
        .bind(from)
        .bind(line_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        Self::finish(tx, meeting_id).await?;
        Ok((new_key, moved as usize))
    }

    /// Guesses for this meeting's nameless speakers. Each named person is scored by the best match
    /// among all the voices kept for them elsewhere (rooms and microphones differ, so one good
    /// match counts more than an average), and no person leads the list for two speakers.
    pub async fn speaker_suggestions(&self, meeting_id: &str) -> Result<Vec<Suggestion>> {
        let slots: Vec<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT speaker_key, voiceprint FROM meeting_speakers WHERE meeting_id = ? AND person_id IS NULL AND voiceprint IS NOT NULL",
        )
        .bind(meeting_id)
        .fetch_all(&self.pool)
        .await?;
        if slots.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<(String, String, Vec<u8>, String)> = sqlx::query_as(
            "SELECT s.person_id, p.name, s.voiceprint, s.meeting_id FROM meeting_speakers s
             JOIN people p ON p.id = s.person_id
             JOIN meetings m ON m.id = s.meeting_id AND m.delete_requested_at IS NULL
             WHERE s.voiceprint IS NOT NULL AND s.meeting_id != ?",
        )
        .bind(meeting_id)
        .fetch_all(&self.pool)
        .await?;
        let mut known: Known = BTreeMap::new();
        for (person, name, voice, meeting) in rows {
            let k = known.entry(person).or_insert_with(|| (name, Vec::new(), HashSet::new()));
            k.1.push(decode_voice(&voice));
            k.2.insert(meeting);
        }
        let mut pairs: Vec<(String, String, f32)> = Vec::new();
        for (key, voice) in &slots {
            let voice = decode_voice(voice);
            for (person, (_, voices, _)) in &known {
                let best = voices.iter().filter_map(|v| similarity(&voice, v)).fold(f32::MIN, f32::max);
                if best >= SUGGEST_FROM {
                    pairs.push((key.clone(), person.clone(), best));
                }
            }
        }
        pairs.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)).then_with(|| a.1.cmp(&b.1)));
        let (mut first_for, mut first_as) = (HashSet::new(), HashSet::new());
        let mut count: HashMap<String, usize> = HashMap::new();
        let mut out = Vec::new();
        for (key, person, score) in pairs {
            let n = count.entry(key.clone()).or_default();
            if *n >= MOST_SUGGESTIONS {
                continue;
            }
            *n += 1;
            let best = !first_for.contains(&key) && !first_as.contains(&person);
            if best {
                first_for.insert(key.clone());
                first_as.insert(person.clone());
            }
            let (name, _, meetings) = &known[&person];
            out.push((
                score,
                Suggestion {
                    speaker_key: key,
                    person_id: person.clone(),
                    name: name.clone(),
                    strength: if score >= LIKELY_FROM { "likely" } else { "possible" },
                    meetings: meetings.len(),
                    best,
                },
            ));
        }
        out.sort_by(|a, b| {
            number(&a.1.speaker_key)
                .cmp(&number(&b.1.speaker_key))
                .then(b.1.best.cmp(&a.1.best))
                .then(b.0.total_cmp(&a.0))
        });
        Ok(out.into_iter().map(|(_, s)| s).collect())
    }

    /// A person may be changed here: they exist and are not from another device
    pub(crate) async fn own_person(tx: &mut Tx, id: &str) -> Result<(String, Option<String>, bool)> {
        let row: Option<(String, Option<String>, bool, bool)> =
            sqlx::query_as("SELECT name, notes, is_me = 1, origin_device IS NOT NULL FROM people WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut **tx)
                .await?;
        match row {
            None => Err(anyhow!("That person is no longer in the library.")),
            Some((_, _, _, true)) => Err(anyhow!("This person came from another device, so they can only be changed there.")),
            Some((name, notes, me, false)) => Ok((name, notes, me)),
        }
    }

    pub(crate) async fn person_change(&self) -> Result<Tx> {
        let pool = self.writer().await?;
        Ok(pool.begin_with("BEGIN IMMEDIATE").await?)
    }

    /// Refuses when a person is named in a meeting recorded on another device: their name there
    /// changes there, not here
    pub(crate) async fn only_named_here(tx: &mut Tx, id: &str, name: &str, done: &str) -> Result<()> {
        let (elsewhere,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM meeting_speakers s JOIN meetings m ON m.id = s.meeting_id
             WHERE s.person_id = ? AND m.origin_device IS NOT NULL",
        )
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
        if elsewhere > 0 {
            return Err(anyhow!("{name} is named in meetings recorded on another device, so they can only be {done} there."));
        }
        Ok(())
    }

    /// Merges person `from` into `into`: their meetings, their notes, and "This is me"
    pub async fn people_merge(&self, from: &str, into: &str) -> Result<()> {
        if from == into {
            return Err(anyhow!("Pick someone else: a person cannot be merged with themselves."));
        }
        let mut tx = self.person_change().await?;
        let (from_name, from_notes, from_me) = Self::own_person(&mut tx, from).await?;
        let (_, into_notes, _) = Self::own_person(&mut tx, into).await?;
        Self::only_named_here(&mut tx, from, &from_name, "merged").await?;
        // The meetings that change: their time moves (the earlier app syncs and exports by it)
        sqlx::query("UPDATE meetings SET updated_at = ? WHERE id IN (SELECT meeting_id FROM meeting_speakers WHERE person_id = ?)")
            .bind(now_text())
            .bind(from)
            .execute(&mut *tx)
            .await?;
        // Every slot that named the one going now names the one kept; two slots of one meeting may
        // then name the same person, which is allowed
        sqlx::query("UPDATE meeting_speakers SET person_id = ? WHERE person_id = ?")
            .bind(into)
            .bind(from)
            .execute(&mut *tx)
            .await?;
        // Someone another device calls by that name is the one kept, in meetings that arrive later
        sqlx::query("UPDATE vault_imports SET local_id = ? WHERE kind = 'person' AND local_id = ?")
            .bind(into)
            .bind(from)
            .execute(&mut *tx)
            .await?;
        // A line written under any name of the one going now means the one kept
        sqlx::query(
            "INSERT OR IGNORE INTO person_earlier_names (person_id, name)
             SELECT ?1, name FROM person_earlier_names WHERE person_id = ?2 UNION SELECT ?1, ?3",
        )
        .bind(into)
        .bind(from)
        .bind(&from_name)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM person_earlier_names WHERE person_id = ?1 AND name = (SELECT name FROM people WHERE id = ?1)")
            .bind(into)
            .execute(&mut *tx)
            .await?;
        let notes = match (into_notes, from_notes) {
            (Some(a), Some(b)) if a != b => Some(format!("{a}\n\nNotes kept for {from_name}: {b}")),
            (Some(a), _) => Some(a),
            (None, b) => b,
        };
        let notes = notes.map(|n| n.chars().take(NOTES_CHARS).collect::<String>());
        sqlx::query("DELETE FROM people WHERE id = ?").bind(from).execute(&mut *tx).await?;
        sqlx::query("UPDATE people SET notes = ?, is_me = CASE WHEN ? THEN 1 ELSE is_me END, updated_at = ? WHERE id = ?")
            .bind(&notes)
            .bind(from_me)
            .bind(now_text())
            .bind(into)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Marks who is yourself (None: nobody); at most one person is
    pub async fn person_set_me(&self, id: Option<&str>) -> Result<()> {
        let mut tx = self.person_change().await?;
        if let Some(id) = id {
            Self::own_person(&mut tx, id).await?;
        }
        // Someone from another device marked as you stays so: that is changed there
        let (other,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM people WHERE is_me = 1 AND origin_device IS NOT NULL")
            .fetch_one(&mut *tx)
            .await?;
        if other > 0 {
            return Err(anyhow!("Another device marks someone else as you. Change it on that device."));
        }
        sqlx::query("UPDATE people SET is_me = 0 WHERE is_me = 1").execute(&mut *tx).await?;
        if let Some(id) = id {
            sqlx::query("UPDATE people SET is_me = 1, updated_at = ? WHERE id = ?")
                .bind(now_text())
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Keeps a person's notes; blank takes them away
    pub async fn person_notes(&self, id: &str, notes: &str) -> Result<()> {
        if notes.chars().count() > NOTES_CHARS {
            return Err(anyhow!("Notes about a person can be up to {NOTES_CHARS} characters."));
        }
        let notes = Some(notes).filter(|n| !n.trim().is_empty());
        let mut tx = self.person_change().await?;
        Self::own_person(&mut tx, id).await?;
        sqlx::query("UPDATE people SET notes = ?, updated_at = ? WHERE id = ?")
            .bind(notes)
            .bind(now_text())
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// A person's page: who they are and what they said, newest meeting first
    pub async fn person_page(&self, id: &str) -> Result<Option<PersonPage>> {
        let row: Option<(String, Option<String>, bool, bool)> =
            sqlx::query_as("SELECT name, notes, is_me = 1, origin_device IS NOT NULL FROM people WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let Some((name, notes, is_me, elsewhere)) = row else {
            return Ok(None);
        };
        let (voices,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_speakers WHERE person_id = ? AND voiceprint IS NOT NULL")
            .bind(id)
            .fetch_one(&self.pool)
            .await?;
        let rows: Vec<(String, String, String, Option<String>, String, f64)> = sqlx::query_as(
            "SELECT t.id, m.id, m.title, CAST(m.created_at AS TEXT), t.transcript, t.audio_start_time
             FROM transcripts t
             JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             JOIN meetings m ON m.id = t.meeting_id AND m.delete_requested_at IS NULL
             WHERE s.person_id = ?
             ORDER BY m.created_at DESC, t.audio_start_time ASC
             LIMIT ?",
        )
        .bind(id)
        .bind(PERSON_LINES as i64)
        .fetch_all(&self.pool)
        .await?;
        Ok(Some(PersonPage {
            id: id.to_string(),
            name,
            notes,
            is_me,
            elsewhere,
            voice: voices > 0,
            lines: rows
                .into_iter()
                .map(|(line_id, meeting_id, meeting_title, at, text, start)| PersonLine {
                    line_id,
                    meeting_id,
                    meeting_title,
                    meeting_created_at: at.as_deref().and_then(crate::library::parse_time).map(crate::library::format_time),
                    text,
                    start,
                })
                .collect(),
        }))
    }

    /// Forgets the voice remembered for a person (their name and meetings stay). Returns how many
    /// voices were forgotten.
    pub async fn person_forget_voice(&self, id: &str) -> Result<u64> {
        let mut tx = self.person_change().await?;
        Self::own_person(&mut tx, id).await?;
        let n = sqlx::query(
            "UPDATE meeting_speakers SET voiceprint = NULL, voiceprint_lines = NULL WHERE person_id = ? AND voiceprint IS NOT NULL",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        Ok(n)
    }

    /// The folder each person shares most meetings with (None: mostly meetings in no folder);
    /// ties go to the folder first by name
    pub async fn people_folders(&self) -> Result<Vec<PersonFolder>> {
        let rows: Vec<(String, Option<String>, i64)> = sqlx::query_as(
            "SELECT s.person_id, m.folder_id, COUNT(DISTINCT m.id)
             FROM meeting_speakers s
             JOIN meetings m ON m.id = s.meeting_id AND m.delete_requested_at IS NULL
             LEFT JOIN folders f ON f.id = m.folder_id
             WHERE s.person_id IS NOT NULL
             GROUP BY s.person_id, m.folder_id
             ORDER BY s.person_id, COUNT(DISTINCT m.id) DESC, f.name IS NULL, f.name COLLATE NOCASE",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut out: Vec<PersonFolder> = Vec::new();
        for (person_id, folder_id, _) in rows {
            if out.last().is_none_or(|p| p.person_id != person_id) {
                out.push(PersonFolder { person_id, folder_id });
            }
        }
        Ok(out)
    }
}

pub mod commands {
    //! The window's way in: each says plainly what went wrong, never the meeting's words
    use super::*;

    fn library<'a>(state: &'a tauri::State<'_, crate::State>) -> Result<&'a std::sync::Arc<Library>, String> {
        state.0.as_ref().map_err(Clone::clone)
    }

    /// What the log says about a change that did not happen: a fixed phrase, because a refusal can
    /// name a person
    pub(super) fn for_log(e: &anyhow::Error) -> &'static str {
        if e.downcast_ref::<sqlx::Error>().is_some() {
            "the library could not be read or changed"
        } else {
            "a change was refused, and the person was told why"
        }
    }

    /// These messages are this app's own sentences, so they are shown as they are
    fn said(e: anyhow::Error) -> String {
        eprintln!("speakers: {}", for_log(&e));
        e.to_string()
    }

    #[tauri::command]
    pub async fn speakers_list(state: tauri::State<'_, crate::State>, meeting_id: String) -> Result<Vec<Speaker>, String> {
        library(&state)?.speakers(&meeting_id).await.map_err(said)
    }

    #[tauri::command]
    pub async fn speaker_add(state: tauri::State<'_, crate::State>, meeting_id: String) -> Result<String, String> {
        library(&state)?.speaker_add(&meeting_id).await.map_err(said)
    }

    #[tauri::command]
    pub async fn speaker_remove(state: tauri::State<'_, crate::State>, meeting_id: String, key: String) -> Result<(), String> {
        library(&state)?.speaker_remove(&meeting_id, &key).await.map_err(said)
    }

    #[tauri::command]
    pub async fn speaker_merge(
        state: tauri::State<'_, crate::State>,
        meeting_id: String,
        from: String,
        into: String,
    ) -> Result<(), String> {
        library(&state)?.speaker_merge(&meeting_id, &from, &into).await.map_err(said)
    }

    #[tauri::command]
    pub async fn speaker_split(
        state: tauri::State<'_, crate::State>,
        meeting_id: String,
        line_id: String,
    ) -> Result<(String, usize), String> {
        library(&state)?.speaker_split(&meeting_id, &line_id).await.map_err(said)
    }

    #[tauri::command]
    pub async fn speaker_suggestions(state: tauri::State<'_, crate::State>, meeting_id: String) -> Result<Vec<Suggestion>, String> {
        library(&state)?.speaker_suggestions(&meeting_id).await.map_err(said)
    }

    #[tauri::command]
    pub async fn people_merge(state: tauri::State<'_, crate::State>, from: String, into: String) -> Result<(), String> {
        library(&state)?.people_merge(&from, &into).await.map_err(said)
    }

    #[tauri::command]
    pub async fn person_set_me(state: tauri::State<'_, crate::State>, person_id: Option<String>) -> Result<(), String> {
        library(&state)?.person_set_me(person_id.as_deref()).await.map_err(said)
    }

    #[tauri::command]
    pub async fn person_notes(state: tauri::State<'_, crate::State>, person_id: String, notes: String) -> Result<(), String> {
        library(&state)?.person_notes(&person_id, &notes).await.map_err(said)
    }

    #[tauri::command]
    pub async fn person_page(state: tauri::State<'_, crate::State>, person_id: String) -> Result<Option<PersonPage>, String> {
        library(&state)?.person_page(&person_id).await.map_err(said)
    }

    #[tauri::command]
    pub async fn person_forget_voice(state: tauri::State<'_, crate::State>, person_id: String) -> Result<u64, String> {
        library(&state)?.person_forget_voice(&person_id).await.map_err(said)
    }

    #[tauri::command]
    pub async fn people_folders(state: tauri::State<'_, crate::State>) -> Result<Vec<PersonFolder>, String> {
        library(&state)?.people_folders().await.map_err(said)
    }
}

#[cfg(test)]
#[path = "speakers_tests.rs"]
mod tests;
