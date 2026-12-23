//! Reading a meeting for detection and writing what detection found, in the rows and formats the
//! earlier app and the iPhone read:
//!
//! * a speaker is a numbered slot ("S1", "S2") in `meeting_speakers`; each line names its slot in
//!   `transcripts.speaker`; slots are numbered in the order people first speak;
//! * a slot's remembered voice is `voiceprint` (256 little-endian f32, unit length) with
//!   `voiceprint_lines`, how many lines it came from; nothing is kept when the person says not to;
//! * names stay with voices: a new speaker takes the person an old speaker was named as when at
//!   least half of the new speaker's time was in that old speaker's lines (lines corrected by hand
//!   have no say), and one person goes to one speaker at most;
//! * a line whose speaker the person chose (`speaker_by_hand`) stays with that person;
//! * with Better detection, a line where two people speak becomes a line for each, unless it was
//!   edited or its speaker chosen by hand, or its words changed meanwhile.
//!
//! Every write is one `BEGIN IMMEDIATE` transaction through `Library::change`, which refuses a
//! meeting from another device, and moves the meeting's time so sync and the export see it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};

use super::label::Voice;
use crate::edits::Tx;
use crate::library::Library;
use crate::speakers::{decode_voice, encode_voice, next_key, similarity};
use crate::writes::now_text;

/// Part of a line: its words, when they were said and by whom (a speaker number)
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub voice: usize,
}

/// Who said a line
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// One speaker, or nobody heard
    Whole(Option<usize>),
    /// More than one person
    Split(Vec<Piece>),
}

/// A line as detection reads it
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub id: String,
    pub text: String,
    pub start: f64,
    pub end: f64,
    /// Edited, or its speaker chosen by hand: never cut in two
    pub keep_whole: bool,
}

/// Where a meeting's audio is, or why speakers cannot be detected from it
pub async fn audio_for(library: &Library, meeting_id: &str) -> Result<std::result::Result<PathBuf, String>> {
    // The same checks and words as transcribing again: another device, transcript only, deleted,
    // none, part of a continued meeting kept apart
    // Any origin, even an empty one, is another device, as the earlier app and `change` read it
    let (elsewhere,): (bool,) = sqlx::query_as("SELECT COALESCE(MAX(origin_device IS NOT NULL), 0) FROM meetings WHERE id = ?")
        .bind(meeting_id)
        .fetch_one(&library.pool)
        .await?;
    if elsewhere {
        return Ok(Err("This meeting was recorded on another device; its audio is there.".into()));
    }
    let source = match library.again_source(meeting_id).await? {
        Ok(again) => again.audio,
        Err(why) => return Ok(Err(why)),
    };
    // Silence stood in for audio of a continued meeting that was already deleted: those voices
    // are not in the file
    let (silent,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_parts WHERE meeting_id = ? AND silence_before = 1")
        .bind(meeting_id)
        .fetch_one(&library.pool)
        .await?;
    if silent > 0 {
        return Ok(Err(
            "Part of this continued meeting's audio is no longer there, so speakers cannot be detected from it. Name the speakers on their lines instead."
                .into(),
        ));
    }
    Ok(Ok(source))
}

/// The meeting's lines with times, earliest first (only one speaker's when `only` is given), and
/// how many lines there are in all
pub async fn lines_of(library: &Library, meeting_id: &str, only: Option<&str>) -> Result<(Vec<Line>, usize)> {
    type Row = (String, String, Option<f64>, Option<f64>, bool);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, transcript, audio_start_time, audio_end_time, (original_text IS NOT NULL OR speaker_by_hand = 1)
         FROM transcripts WHERE meeting_id = ? AND (?2 IS NULL OR speaker = ?2) ORDER BY audio_start_time ASC",
    )
    .bind(meeting_id)
    .bind(only)
    .fetch_all(&library.pool)
    .await?;
    let total = rows.len();
    let lines = rows
        .into_iter()
        .filter_map(|(id, text, start, end, keep_whole)| match (start, end) {
            (Some(start), Some(end)) if end > start => Some(Line {
                id,
                text,
                start,
                end,
                keep_whole,
            }),
            _ => None,
        })
        .collect();
    Ok((lines, total))
}

/// Cuts lines that hold more than one person; returns each line (or piece) with its speaker
async fn cut_lines(tx: &mut Tx, meeting_id: &str, heard: &[(String, Said)]) -> Result<Vec<(String, Option<usize>)>> {
    let words = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::with_capacity(heard.len());
    for (id, said) in heard {
        let pieces = match said {
            Said::Whole(who) => {
                out.push((id.clone(), *who));
                continue;
            }
            Said::Split(pieces) => pieces,
        };
        let now: Option<(String, bool)> = sqlx::query_as(
            "SELECT transcript, original_text IS NULL AND speaker_by_hand = 0 FROM transcripts WHERE id = ? AND meeting_id = ?",
        )
        .bind(id)
        .bind(meeting_id)
        .fetch_optional(&mut **tx)
        .await?;
        let heard_words = pieces.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" ");
        let may_cut = now.is_some_and(|(text, untouched)| untouched && words(&text) == words(&heard_words));
        if !may_cut {
            // Whoever spoke longest in it
            let mut spoke: Vec<(usize, f64)> = Vec::new();
            for p in pieces {
                match spoke.iter_mut().find(|(v, _)| *v == p.voice) {
                    Some((_, s)) => *s += p.end - p.start,
                    None => spoke.push((p.voice, p.end - p.start)),
                }
            }
            let longest = spoke.iter().fold(None::<(usize, f64)>, |best, &(v, s)| match best {
                Some((_, b)) if b >= s => best,
                _ => Some((v, s)),
            });
            out.push((id.clone(), longest.map(|(v, _)| v)));
            continue;
        }
        // The first piece keeps the line's own id; the others are new lines copied from it
        for (i, piece) in pieces.iter().enumerate() {
            let piece_id = if i == 0 {
                id.clone()
            } else {
                format!("transcript-{}", uuid::Uuid::new_v4())
            };
            if i > 0 {
                sqlx::query(
                    "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, speaker)
                     SELECT ?, meeting_id, transcript, timestamp, speaker FROM transcripts WHERE id = ?",
                )
                .bind(&piece_id)
                .bind(id)
                .execute(&mut **tx)
                .await?;
            }
            out.push((piece_id, Some(piece.voice)));
        }
        // Texts and times last, so every copy was made from the whole line
        for ((piece_id, _), piece) in out[out.len() - pieces.len()..].iter().zip(pieces) {
            sqlx::query("UPDATE transcripts SET transcript = ?, audio_start_time = ?, audio_end_time = ?, duration = ? WHERE id = ?")
                .bind(&piece.text)
                .bind(piece.start)
                .bind(piece.end)
                .bind(piece.end - piece.start)
                .bind(piece_id)
                .execute(&mut **tx)
                .await?;
        }
    }
    Ok(out)
}

impl Library {
    /// Replaces the meeting's speakers with what detection heard. `voices[n]` is speaker n's
    /// voice; an empty slice remembers none. Returns how many speakers the meeting has now.
    pub async fn speakers_detected(&self, meeting_id: &str, heard: &[(String, Said)], voices: &[Option<Voice>]) -> Result<usize> {
        let mut tx = self.change(meeting_id).await?;
        let given = cut_lines(&mut tx, meeting_id, heard).await?;

        let old_of_line: HashMap<String, Option<String>> = sqlx::query_as("SELECT id, speaker FROM transcripts WHERE meeting_id = ?")
            .bind(meeting_id)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();
        let person_of_old: HashMap<String, String> =
            sqlx::query_as("SELECT speaker_key, person_id FROM meeting_speakers WHERE meeting_id = ? AND person_id IS NOT NULL")
                .bind(meeting_id)
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .collect();
        // Worked out from a transcript that has changed since (transcribed again, lines deleted)
        let given: Vec<(String, Option<usize>)> = {
            let still: Vec<_> = given.iter().filter(|(id, _)| old_of_line.contains_key(id)).cloned().collect();
            if !given.is_empty() && still.is_empty() {
                return Err(anyhow!(
                    "The transcript changed while speakers were being detected. Please detect them again."
                ));
            }
            still
        };
        if !given.is_empty() && given.iter().all(|(_, who)| who.is_none()) {
            return Err(anyhow!("No voices could be heard in this recording, so nothing was changed."));
        }
        if given.iter().filter_map(|(_, w)| *w).any(|w| w >= 1000) {
            return Err(anyhow!("Detection found more speakers than it can number."));
        }

        // Time spoken per line; lines corrected by hand have no say in who a voice is
        let facts: HashMap<String, (f64, bool)> = sqlx::query_as::<_, (String, Option<f64>, bool)>(
            "SELECT id, audio_end_time - audio_start_time, speaker_by_hand = 1 FROM transcripts WHERE meeting_id = ?",
        )
        .bind(meeting_id)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|(id, secs, hand)| (id, (secs.filter(|s| *s > 0.0).unwrap_or(1.0), hand)))
        .collect();
        let mut time_of: HashMap<usize, f64> = HashMap::new();
        let mut overlap: HashMap<(String, usize), f64> = HashMap::new();
        for (id, who) in &given {
            let (Some(who), Some(&(secs, false))) = (who, facts.get(id)) else {
                continue;
            };
            *time_of.entry(*who).or_default() += secs;
            if let Some(Some(old)) = old_of_line.get(id) {
                *overlap.entry((old.clone(), *who)).or_default() += secs;
            }
        }
        // Names go to voices, the biggest overlap first
        let mut named: HashMap<usize, String> = HashMap::new();
        let mut used: HashSet<String> = HashSet::new();
        let mut settled: HashSet<String> = HashSet::new();
        loop {
            let mut best: Option<(&(String, usize), f64)> = None;
            for (pair @ (old, who), &secs) in &overlap {
                if named.contains_key(who) || settled.contains(old) {
                    continue;
                }
                let Some(person) = person_of_old.get(old) else { continue };
                if used.contains(person) {
                    continue;
                }
                // Time in lines of names already placed was somebody heard as that person: it
                // says nothing about who this voice is
                let elsewhere: f64 = overlap
                    .iter()
                    .filter(|((o, w), _)| w == who && settled.contains(o))
                    .map(|(_, s)| s)
                    .sum();
                if secs * 2.0 + 1e-6 < time_of[who] - elsewhere {
                    continue;
                }
                let better = match best {
                    None => true,
                    Some(((bo, bw), bs)) => secs > bs || (secs == bs && (who < bw || (who == bw && old < bo))),
                };
                if better {
                    best = Some((pair, secs));
                }
            }
            let Some(((old, who), _)) = best else { break };
            let (old, who) = (old.clone(), *who);
            let person = person_of_old[&old].clone();
            used.insert(person.clone());
            settled.insert(old);
            named.insert(who, person);
        }

        // Lines given a speaker by hand keep their person: a named one is found by name, an
        // unnamed one by where most of that speaker's other lines went, else a speaker of its own
        let by_hand: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT id, speaker FROM transcripts WHERE meeting_id = ? AND speaker_by_hand = 1 ORDER BY audio_start_time")
                .bind(meeting_id)
                .fetch_all(&mut *tx)
                .await?;
        let hand_lines: HashSet<&str> = by_hand.iter().map(|(id, _)| id.as_str()).collect();
        let mut fresh = given.iter().filter_map(|(_, w)| *w).max().map_or(0, |m| m + 1).max(voices.len());
        let mut hand_speaker: HashMap<String, usize> = HashMap::new();
        for old in by_hand.iter().filter_map(|(_, o)| o.clone()) {
            if hand_speaker.contains_key(&old) {
                continue;
            }
            let person = person_of_old.get(&old);
            let found = match person {
                Some(person) => named.iter().find(|(_, p)| *p == person).map(|(w, _)| *w),
                // Two speakers the person told apart are never put together again
                None => {
                    let mut best: Option<(usize, f64)> = None;
                    for ((o, w), &secs) in &overlap {
                        if *o != old || named.contains_key(w) || hand_speaker.values().any(|v| v == w) {
                            continue;
                        }
                        if best.is_none_or(|(bw, bs)| secs > bs || (secs == bs && *w < bw)) {
                            best = Some((*w, secs));
                        }
                    }
                    best.map(|(w, _)| w)
                }
            };
            let who = found.unwrap_or_else(|| {
                fresh += 1;
                fresh - 1
            });
            if let Some(person) = person {
                named.insert(who, person.clone());
            }
            hand_speaker.insert(old, who);
        }
        let mut lines: Vec<(String, usize)> = given
            .iter()
            .filter(|(id, _)| !hand_lines.contains(id.as_str()))
            .filter_map(|(id, w)| w.map(|w| (id.clone(), w)))
            .collect();
        lines.extend(
            by_hand
                .iter()
                .filter_map(|(id, old)| Some((id.clone(), hand_speaker[old.as_ref()?]))),
        );

        // Said to be there by hand: named, with no lines and no voice. Detection does not hear them.
        let by_word: Vec<(String,)> = sqlx::query_as(
            "SELECT DISTINCT person_id FROM meeting_speakers WHERE meeting_id = ?1 AND person_id IS NOT NULL AND voiceprint IS NULL
             AND speaker_key NOT IN (SELECT speaker FROM transcripts WHERE meeting_id = ?1 AND speaker IS NOT NULL) ORDER BY speaker_key",
        )
        .bind(meeting_id)
        .fetch_all(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ?")
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE transcripts SET speaker = NULL WHERE meeting_id = ?")
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        let mut speakers: Vec<usize> = lines.iter().map(|(_, w)| *w).collect();
        speakers.sort_unstable();
        speakers.dedup();
        for &who in &speakers {
            let voice = voices.get(who).and_then(Option::as_ref);
            sqlx::query(
                "INSERT INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at, voiceprint, voiceprint_lines)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(format!("speaker-{}", uuid::Uuid::new_v4()))
            .bind(meeting_id)
            .bind(format!("S{}", who + 1))
            .bind(named.get(&who))
            .bind(now_text())
            .bind(voice.map(|(v, _)| encode_voice(v)))
            .bind(voice.map(|(_, n)| *n as i64))
            .execute(&mut *tx)
            .await?;
        }
        for (id, who) in &lines {
            sqlx::query("UPDATE transcripts SET speaker = ? WHERE id = ? AND meeting_id = ?")
                .bind(format!("S{}", who + 1))
                .bind(id)
                .bind(meeting_id)
                .execute(&mut *tx)
                .await?;
        }
        for (person,) in by_word.iter().filter(|(p,)| !speakers.iter().any(|w| named.get(w) == Some(p))) {
            let key = crate::speakers::next_key(&mut tx, meeting_id).await?;
            Self::slot(&mut tx, meeting_id, &key).await?;
            sqlx::query("UPDATE meeting_speakers SET person_id = ? WHERE meeting_id = ? AND speaker_key = ?")
                .bind(person)
                .bind(meeting_id)
                .bind(&key)
                .execute(&mut *tx)
                .await?;
        }
        Self::finish(tx, meeting_id).await?;
        Ok(speakers.len())
    }

    /// One speaker was two people: `sides` are the lines of each, the one who spoke more first,
    /// `voices` their voices. The name stays with the side that sounds more like that person in
    /// other meetings (with nothing to compare, with the one who spoke more); the other side moves
    /// to a new speaker. Lines the person gave this speaker by hand stay. Returns the new speaker
    /// and how many lines moved.
    pub async fn speaker_two_people(
        &self,
        meeting_id: &str,
        key: &str,
        sides: [&[String]; 2],
        voices: [Option<&Voice>; 2],
    ) -> Result<(String, usize)> {
        if !crate::edits::is_slot(key) {
            return Err(anyhow!("Only numbered speakers can be split."));
        }
        let mut tx = self.change(meeting_id).await?;
        let theirs: HashSet<String> = sqlx::query_as::<_, (String,)>("SELECT id FROM transcripts WHERE meeting_id = ? AND speaker = ?")
            .bind(meeting_id)
            .bind(key)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|(id,)| id)
            .collect();
        if sides.iter().any(|side| !side.iter().any(|id| theirs.contains(id))) {
            return Err(anyhow!(
                "The transcript changed while the voices were being told apart. Please try again."
            ));
        }
        let slot: Option<(Option<String>, bool)> =
            sqlx::query_as("SELECT person_id, voiceprint IS NOT NULL FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
                .bind(meeting_id)
                .bind(key)
                .fetch_optional(&mut *tx)
                .await?;
        let (person, remembered) = slot.unwrap_or((None, false));
        let mut moving = 1;
        if let (Some(person), [Some(more), Some(less)]) = (&person, voices) {
            let known: Vec<(Vec<u8>,)> = sqlx::query_as(
                "SELECT voiceprint FROM meeting_speakers WHERE person_id = ? AND meeting_id <> ? AND voiceprint IS NOT NULL",
            )
            .bind(person)
            .bind(meeting_id)
            .fetch_all(&mut *tx)
            .await?;
            let nearest = |voice: &[f32]| {
                known
                    .iter()
                    .filter_map(|(bytes,)| similarity(voice, &decode_voice(bytes)))
                    .fold(f32::MIN, f32::max)
            };
            if !known.is_empty() && nearest(&less.0) > nearest(&more.0) {
                moving = 0;
            }
        }
        let new_key = next_key(&mut tx, meeting_id).await?;
        Self::slot(&mut tx, meeting_id, key).await?;
        Self::slot(&mut tx, meeting_id, &new_key).await?;
        let chosen: HashSet<String> =
            sqlx::query_as::<_, (String,)>("SELECT id FROM transcripts WHERE meeting_id = ? AND speaker_by_hand = 1")
                .bind(meeting_id)
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .map(|(id,)| id)
                .collect();
        let moved: Vec<&String> = sides[moving]
            .iter()
            .filter(|id| theirs.contains(*id) && !chosen.contains(*id))
            .collect();
        if moved.is_empty() {
            return Err(anyhow!(
                "The other voice is only in lines you gave this speaker yourself, so nothing was moved."
            ));
        }
        for id in &moved {
            sqlx::query("UPDATE transcripts SET speaker = ? WHERE id = ? AND meeting_id = ?")
                .bind(&new_key)
                .bind(id)
                .bind(meeting_id)
                .execute(&mut *tx)
                .await?;
        }
        // The old voice was a blend of two people: each gets their own, but only when a voice was
        // kept before (someone who chose not to keep voices still keeps none)
        if remembered {
            for (slot_key, voice) in [(key, voices[1 - moving]), (new_key.as_str(), voices[moving])] {
                sqlx::query("UPDATE meeting_speakers SET voiceprint = ?, voiceprint_lines = ? WHERE meeting_id = ? AND speaker_key = ?")
                    .bind(voice.map(|(v, _)| encode_voice(v)))
                    .bind(voice.map(|(_, n)| *n as i64))
                    .bind(meeting_id)
                    .bind(slot_key)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        let count = moved.len();
        Self::finish(tx, meeting_id).await?;
        Ok((new_key, count))
    }

    /// True when the meeting has speakers already (detection replaces them)
    pub async fn has_speakers(&self, meeting_id: &str) -> Result<bool> {
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ? AND speaker LIKE 'S%'")
            .bind(meeting_id)
            .fetch_one(&self.pool)
            .await?;
        Ok(n > 0)
    }

    /// True when detection has been over the meeting to its end: some lines carry a detected
    /// speaker, and no line it could label (words, a time in the audio) comes after the last of
    /// them without one. A part recorded onto a meeting that already had speakers adds such lines,
    /// so the old labels alone do not say detection on save finished. Lines in between that
    /// detection left without a speaker (no time, no voice to tell) do not count against it.
    pub async fn speakers_reach_the_end(&self, meeting_id: &str) -> Result<bool> {
        let (labeled, after): (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(speaker LIKE 'S%'), 0),
                    COALESCE(SUM(COALESCE(speaker, '') = '' AND TRIM(transcript) <> '' AND audio_end_time > audio_start_time
                        AND audio_start_time > COALESCE((SELECT MAX(audio_start_time) FROM transcripts WHERE meeting_id = ?1 AND speaker LIKE 'S%'), -1)), 0)
             FROM transcripts WHERE meeting_id = ?1",
        )
        .bind(meeting_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(labeled > 0 && after == 0)
    }

    /// The "Detect speakers when a recording ends" setting (the earlier app's `detect_on_save`)
    pub async fn set_detect_on_save(&self, on: bool) -> Result<()> {
        let pool = self.writer().await?;
        sqlx::query(
            "INSERT INTO retention_state (id, detect_on_save) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET detect_on_save = excluded.detect_on_save",
        )
        .bind(on as i64)
        .execute(pool)
        .await?;
        Ok(())
    }

    /// A newly saved recording that detection on save should look at: kept audio, not thoughts,
    /// recorded here
    pub async fn wants_detection_on_save(&self, meeting_id: &str) -> Result<bool> {
        if !self.retention_setting().await?.detect_on_save {
            return Ok(false);
        }
        let row: Option<(String, Option<String>, bool)> = sqlx::query_as(
            "SELECT COALESCE(mode, ''), kind, origin_device IS NOT NULL FROM meetings WHERE id = ? AND delete_requested_at IS NULL",
        )
        .bind(meeting_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.is_some_and(|(mode, kind, elsewhere)| {
            mode != crate::recording::options::TRANSCRIPT_ONLY && kind.as_deref() != Some(crate::recording::options::THOUGHTS) && !elsewhere
        }))
    }
}

/// The file name of a meeting's audio, for logs (never the folder: it can hold a title)
pub fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}
