//! Changes people make to a meeting, kept the way the earlier app keeps them so both apps read
//! the same library:
//!
//! * Words of a transcript line, typed or taken from the transcript check. The line's very first
//!   text waits in `transcripts.original_text` (NULL while the line is as recorded), so a change
//!   can always be taken back; typing the first text again clears it.
//! * Speakers. A meeting's speakers are numbered slots ("S1", "S2") in `meeting_speakers`, each
//!   pointing at a person in `people` (one person per name, case ignored). One line can also be
//!   moved to another slot (`transcripts.speaker`, marked `speaker_by_hand`).
//!
//! Every change is one `BEGIN IMMEDIATE` transaction that first checks the meeting may be changed:
//! it exists, is not being deleted, and was recorded here (another device's meetings change there).

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, Transaction};

use crate::library::Library;
use crate::writes::now_text;

/// The longest name kept, as in the earlier app
const NAME_CHARS: usize = 120;

/// One person, as the people list shows them
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// How many meetings they spoke in
    pub meetings: i64,
    /// When the latest of those began (RFC 3339), if any
    pub last_met: Option<String>,
    pub is_me: bool,
}

/// One of a person's meetings
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonMeeting {
    pub id: String,
    pub title: String,
    pub created_at: Option<String>,
}

/// One line changed by "accept all", with what it read before, so the batch can be taken back
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineChange {
    pub line_id: String,
    pub was: String,
    pub was_first: Option<String>,
    pub now: String,
}

// ===== Words =====

/// Letters and digits glue into words
fn glues(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Scripts usually written without spaces between words (and Korean, whose endings attach to
/// words): there a match needs no word edge, since none can be seen
fn unspaced(c: char) -> bool {
    matches!(c as u32,
        0x0E00..=0x0EFF      // Thai, Lao
        | 0x1000..=0x109F    // Myanmar
        | 0x1780..=0x17FF    // Khmer
        | 0x3040..=0x30FF    // Hiragana, Katakana
        | 0x3400..=0x4DBF    // CJK extension A
        | 0x4E00..=0x9FFF    // CJK
        | 0xAC00..=0xD7AF    // Hangul
        | 0x1100..=0x11FF    // Hangul jamo
        | 0xF900..=0xFAFF    // CJK compatibility
        | 0x20000..=0x2FA1F) // CJK extensions
}

/// True when the `len` bytes at `at` stand on their own in `text`: on each side the two characters
/// that meet are not both parts of one word (unless either is from a script without spaces)
fn stands_alone(text: &str, at: usize, len: usize) -> bool {
    let (Some(piece), true) = (text.get(at..at + len), text.is_char_boundary(at + len)) else {
        return false;
    };
    let edge = |outside: Option<char>, inside: Option<char>| match (outside, inside) {
        (Some(o), Some(i)) => !(glues(o) && glues(i)) || unspaced(o) || unspaced(i),
        _ => true,
    };
    edge(text[..at].chars().next_back(), piece.chars().next()) && edge(text[at + len..].chars().next(), piece.chars().next_back())
}

/// Where `find` stands on its own in `text` (byte offsets, left to right, never overlapping)
pub fn places(text: &str, find: &str) -> Vec<usize> {
    let mut out = Vec::new();
    if find.is_empty() {
        return out;
    }
    let mut from = 0;
    while let Some(i) = text.get(from..).and_then(|rest| rest.find(find)) {
        let at = from + i;
        if stands_alone(text, at, find.len()) {
            out.push(at);
            from = at + find.len();
        } else {
            from = at + text[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// `text` with every `find` that stands on its own replaced (case sensitive); None if none does
pub fn replace_words(text: &str, find: &str, with: &str) -> Option<String> {
    let found = places(text, find);
    if found.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut kept = 0;
    for at in found {
        out.push_str(&text[kept..at]);
        out.push_str(with);
        kept = at + find.len();
    }
    out.push_str(&text[kept..]);
    Some(out)
}

/// Invisible characters that could hide in a name or turn it around
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// A name as it is kept: invisible characters out, spaces single, within the length limit
pub(crate) fn clean_name(name: &str) -> Result<String> {
    let name: String = name.chars().filter(|c| !invisible(*c)).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(anyhow!("Type a name first."));
    }
    if name.chars().count() > NAME_CHARS {
        return Err(anyhow!("Names can be up to {NAME_CHARS} characters."));
    }
    Ok(name)
}

/// A speaker slot: "S" and a number from 1, written without leading zeros
pub fn is_slot(key: &str) -> bool {
    key.strip_prefix('S')
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| n > 0 && key == format!("S{n}"))
}

// ===== Writing =====

pub(crate) type Tx = Transaction<'static, Sqlite>;

/// What a line reads now and its first text
async fn read_line(tx: &mut Tx, meeting_id: &str, line_id: &str) -> Result<(String, Option<String>)> {
    sqlx::query_as("SELECT transcript, original_text FROM transcripts WHERE id = ? AND meeting_id = ?")
        .bind(line_id)
        .bind(meeting_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| anyhow!("That line is no longer in the meeting."))
}

/// Writes a line's words, keeping its first text (cleared when the words are that text again).
/// Returns the first text while the line stays changed.
async fn write_line(tx: &mut Tx, meeting_id: &str, line_id: &str, now: &str, was: &str, first: Option<String>) -> Result<Option<String>> {
    let first = first.unwrap_or_else(|| was.to_string());
    let keep = (first != now).then_some(first);
    sqlx::query("UPDATE transcripts SET transcript = ?, original_text = ? WHERE id = ? AND meeting_id = ?")
        .bind(now)
        .bind(&keep)
        .bind(line_id)
        .bind(meeting_id)
        .execute(&mut **tx)
        .await?;
    Ok(keep)
}

impl Library {
    /// Starts a change to a meeting: one IMMEDIATE transaction, with the meeting checked inside it
    pub(crate) async fn change(&self, meeting_id: &str) -> Result<Tx> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let row: Option<(bool,)> =
            sqlx::query_as("SELECT origin_device IS NOT NULL FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
                .bind(meeting_id)
                .fetch_optional(&mut *tx)
                .await?;
        match row {
            None => Err(anyhow!("That meeting is no longer in the library.")),
            Some((true,)) => Err(anyhow!(
                "This meeting was recorded on another device, so it can only be changed there."
            )),
            Some((false,)) => Ok(tx),
        }
    }

    /// Ends a change: the meeting's time moves (the earlier app syncs and exports by it)
    pub(crate) async fn finish(mut tx: Tx, meeting_id: &str) -> Result<()> {
        sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ?")
            .bind(now_text())
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Sets a line's words. `before` is what the page showed; if the line reads otherwise now,
    /// nothing is written. Returns the line's first text while it stays changed.
    pub async fn edit_line(&self, meeting_id: &str, line_id: &str, text: &str, before: Option<&str>) -> Result<Option<String>> {
        let text = text.trim();
        if text.is_empty() {
            return Err(anyhow!("A line needs some words. To hide a line, use the earlier app for now."));
        }
        let mut tx = self.change(meeting_id).await?;
        let (was, first) = read_line(&mut tx, meeting_id, line_id).await?;
        if before.is_some_and(|b| b.trim() != was.trim()) {
            return Err(anyhow!(
                "This line was changed somewhere else meanwhile. Open the meeting again to see it."
            ));
        }
        if was.trim() == text {
            return Ok(first);
        }
        let kept = write_line(&mut tx, meeting_id, line_id, text, &was, first).await?;
        Self::finish(tx, meeting_id).await?;
        Ok(kept)
    }

    /// Takes a line back to its first text, and returns it
    pub async fn undo_line(&self, meeting_id: &str, line_id: &str) -> Result<String> {
        let mut tx = self.change(meeting_id).await?;
        let (_, first) = read_line(&mut tx, meeting_id, line_id).await?;
        let first = first.ok_or_else(|| anyhow!("This line reads as it was recorded; there is nothing to undo."))?;
        sqlx::query("UPDATE transcripts SET transcript = ?, original_text = NULL WHERE id = ? AND meeting_id = ?")
            .bind(&first)
            .bind(line_id)
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        Self::finish(tx, meeting_id).await?;
        Ok(first)
    }

    /// One accepted fix: the words `find` at byte `at` of the line become `with`. If earlier fixes
    /// moved them, the one place they still stand on their own is used; if there is no such
    /// place, or more than one, nothing changes. Returns the line's new words.
    pub async fn fix_in_line(&self, meeting_id: &str, line_id: &str, find: &str, with: &str, at: Option<usize>) -> Result<String> {
        let with = with.trim();
        if find.trim().is_empty() || with.is_empty() {
            return Err(anyhow!("The fix needs words to put in."));
        }
        let mut tx = self.change(meeting_id).await?;
        let (was, first) = read_line(&mut tx, meeting_id, line_id).await?;
        let found = places(&was, find);
        let spot = match at {
            Some(at) if found.contains(&at) => at,
            _ if found.len() == 1 => found[0],
            _ if found.is_empty() => return Err(anyhow!("The line no longer has those words, so it was left as it is.")),
            _ => return Err(anyhow!("The line now has those words in more than one place; edit it by hand.")),
        };
        let now = format!("{}{}{}", &was[..spot], with, &was[spot + find.len()..]);
        write_line(&mut tx, meeting_id, line_id, &now, &was, first).await?;
        Self::finish(tx, meeting_id).await?;
        Ok(now)
    }

    /// Accept all: `find` becomes `with` wherever it stands on its own, in the given lines only.
    /// Returns each line changed with what it read before, for `restore_lines`.
    pub async fn replace_in_lines(&self, meeting_id: &str, find: &str, with: &str, line_ids: &[String]) -> Result<Vec<LineChange>> {
        self.replace_where(meeting_id, find, with, Some(line_ids)).await
    }

    /// Replace everywhere: the same in every line of the meeting, whole words, case sensitive.
    /// Each line changed keeps its first text, and `restore_lines` takes the lot back.
    pub async fn replace_everywhere(&self, meeting_id: &str, find: &str, with: &str) -> Result<Vec<LineChange>> {
        self.replace_where(meeting_id, find, with, None).await
    }

    async fn replace_where(&self, meeting_id: &str, find: &str, with: &str, only: Option<&[String]>) -> Result<Vec<LineChange>> {
        let with = with.trim();
        if find.trim().is_empty() || with.is_empty() || find == with {
            return Ok(Vec::new());
        }
        let mut tx = self.change(meeting_id).await?;
        // Read inside the change, so no line can be missed or read twice
        let every: Vec<String>;
        let ids = match only {
            Some(ids) => ids,
            None => {
                every = sqlx::query_scalar("SELECT id FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time, rowid")
                    .bind(meeting_id)
                    .fetch_all(&mut *tx)
                    .await?;
                &every
            }
        };
        let mut done = Vec::new();
        for id in ids {
            let Ok((was, first)) = read_line(&mut tx, meeting_id, id).await else {
                continue;
            };
            let Some(now) = replace_words(&was, find, with) else { continue };
            write_line(&mut tx, meeting_id, id, &now, &was, first.clone()).await?;
            done.push(LineChange {
                line_id: id.clone(),
                was,
                was_first: first,
                now,
            });
        }
        if done.is_empty() {
            return Ok(done);
        }
        Self::finish(tx, meeting_id).await?;
        Ok(done)
    }

    /// Takes back a batch from `replace_in_lines` in one go: each line that still reads as the
    /// batch left it goes back to what it read before. Returns the lines put back.
    pub async fn restore_lines(&self, meeting_id: &str, batch: &[LineChange]) -> Result<Vec<String>> {
        let mut tx = self.change(meeting_id).await?;
        let mut back = Vec::new();
        for c in batch {
            let Ok((now, _)) = read_line(&mut tx, meeting_id, &c.line_id).await else {
                continue;
            };
            if now != c.now {
                continue;
            }
            sqlx::query("UPDATE transcripts SET transcript = ?, original_text = ? WHERE id = ? AND meeting_id = ?")
                .bind(&c.was)
                .bind(&c.was_first)
                .bind(&c.line_id)
                .bind(meeting_id)
                .execute(&mut *tx)
                .await?;
            back.push(c.line_id.clone());
        }
        if back.is_empty() {
            return Ok(back);
        }
        Self::finish(tx, meeting_id).await?;
        Ok(back)
    }

    /// Makes sure a slot exists for the meeting
    pub(crate) async fn slot(tx: &mut Tx, meeting_id: &str, key: &str) -> Result<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at) VALUES (?, ?, ?, NULL, ?)",
        )
        .bind(format!("speaker-{}", uuid::Uuid::new_v4()))
        .bind(meeting_id)
        .bind(key)
        .bind(now_text())
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// The name of a slot's person, if it has one
    async fn slot_name(tx: &mut Tx, meeting_id: &str, key: &str) -> Result<Option<String>> {
        let row: Option<(Option<String>,)> = sqlx::query_as(
            "SELECT p.name FROM meeting_speakers s LEFT JOIN people p ON p.id = s.person_id WHERE s.meeting_id = ? AND s.speaker_key = ?",
        )
        .bind(meeting_id)
        .bind(key)
        .fetch_optional(&mut **tx)
        .await?;
        Ok(row.and_then(|(n,)| n))
    }

    /// The person with this name (case ignored), or a new one
    pub(crate) async fn person_named(tx: &mut Tx, name: &str) -> Result<String> {
        let name = clean_name(name)?;
        let known: Option<(String,)> = sqlx::query_as("SELECT id FROM people WHERE name = ? COLLATE NOCASE").bind(&name).fetch_optional(&mut **tx).await?;
        if let Some((id,)) = known {
            return Ok(id);
        }
        let id = format!("person-{}", uuid::Uuid::new_v4());
        let now = now_text();
        sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES (?, ?, ?, ?)")
            .bind(&id)
            .bind(&name)
            .bind(&now)
            .bind(&now)
            .execute(&mut **tx)
            .await?;
        Ok(id)
    }

    /// Names a speaker slot ("S1"): the person with that name (case ignored) or a new one; None
    /// takes the name off. Every line of that slot follows. Returns the name as kept.
    pub async fn name_speaker(&self, meeting_id: &str, speaker_key: &str, name: Option<&str>) -> Result<Option<String>> {
        if !is_slot(speaker_key) {
            return Err(anyhow!("Only numbered speakers can be named."));
        }
        let name = name.map(clean_name).transpose()?;
        let mut tx = self.change(meeting_id).await?;
        let (lines,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ? AND speaker = ?")
            .bind(meeting_id)
            .bind(speaker_key)
            .fetch_one(&mut *tx)
            .await?;
        let (slots,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting_id)
            .bind(speaker_key)
            .fetch_one(&mut *tx)
            .await?;
        if lines == 0 && slots == 0 {
            return Err(anyhow!("No one spoke as {speaker_key} in this meeting."));
        }
        let person = match &name {
            None => None,
            Some(name) => Some(Self::person_named(&mut tx, name).await?),
        };
        Self::slot(&mut tx, meeting_id, speaker_key).await?;
        sqlx::query("UPDATE meeting_speakers SET person_id = ? WHERE meeting_id = ? AND speaker_key = ?")
            .bind(&person)
            .bind(meeting_id)
            .bind(speaker_key)
            .execute(&mut *tx)
            .await?;
        // Said to be there by hand, and now heard: one place in the meeting is enough
        sqlx::query(
            "DELETE FROM meeting_speakers WHERE meeting_id = ?1 AND person_id = ?2 AND speaker_key <> ?3 AND voiceprint IS NULL
             AND speaker_key NOT IN (SELECT speaker FROM transcripts WHERE meeting_id = ?1 AND speaker IS NOT NULL)",
        )
        .bind(meeting_id)
        .bind(&person)
        .bind(speaker_key)
        .execute(&mut *tx)
        .await?;
        let kept = Self::slot_name(&mut tx, meeting_id, speaker_key).await?;
        Self::finish(tx, meeting_id).await?;
        Ok(kept)
    }

    /// Gives one line to another speaker slot ("S2"), marked as chosen by hand as the earlier app
    /// does. Returns that slot's name, if it has one.
    pub async fn set_line_speaker(&self, meeting_id: &str, line_id: &str, speaker_key: &str) -> Result<Option<String>> {
        if !is_slot(speaker_key) {
            return Err(anyhow!("Lines can only be given to numbered speakers."));
        }
        let mut tx = self.change(meeting_id).await?;
        read_line(&mut tx, meeting_id, line_id).await?;
        Self::slot(&mut tx, meeting_id, speaker_key).await?;
        sqlx::query("UPDATE transcripts SET speaker = ?, speaker_by_hand = 1 WHERE id = ? AND meeting_id = ?")
            .bind(speaker_key)
            .bind(line_id)
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        let name = Self::slot_name(&mut tx, meeting_id, speaker_key).await?;
        Self::finish(tx, meeting_id).await?;
        Ok(name)
    }

    /// Everyone in the library, by name, with how many meetings they spoke in and the latest
    pub async fn people(&self) -> Result<Vec<Person>> {
        let rows: Vec<(String, String, i64, Option<String>, bool)> = sqlx::query_as(
            "SELECT p.id, p.name, COUNT(DISTINCT m.id), MAX(CAST(m.created_at AS TEXT)), p.is_me = 1
             FROM people p
             LEFT JOIN meeting_speakers s ON s.person_id = p.id
             LEFT JOIN meetings m ON m.id = s.meeting_id AND m.delete_requested_at IS NULL
             GROUP BY p.id, p.name
             ORDER BY p.name COLLATE NOCASE, p.id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, meetings, last, is_me)| Person {
                id,
                name,
                meetings,
                last_met: last
                    .as_deref()
                    .and_then(crate::library::parse_time)
                    .map(crate::library::format_time),
                is_me,
            })
            .collect())
    }

    /// The meetings a person spoke in, newest first
    pub async fn person_meetings(&self, person_id: &str) -> Result<Vec<PersonMeeting>> {
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT DISTINCT m.id, m.title, CAST(m.created_at AS TEXT)
             FROM meeting_speakers s JOIN meetings m ON m.id = s.meeting_id
             WHERE s.person_id = ? AND m.delete_requested_at IS NULL
             ORDER BY m.created_at DESC",
        )
        .bind(person_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, title, at)| PersonMeeting {
                id,
                title,
                created_at: at.as_deref().and_then(crate::library::parse_time).map(crate::library::format_time),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    async fn sample_library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        sample::create(&path).await.unwrap();
        (dir, Library::open(&path).await.unwrap())
    }

    async fn line(library: &Library, meeting: &str, n: usize) -> crate::library::Segment {
        library.meeting(meeting).await.unwrap().unwrap().segments.remove(n)
    }

    #[test]
    fn words_stand_on_their_own_in_any_script() {
        assert_eq!(places("That cat sat at the gate", "at"), [13]);
        assert_eq!(replace_words("That cat sat at", "at", "by").as_deref(), Some("That cat sat by"));
        assert_eq!(
            replace_words("the heron and herons, Heron", "heron", "egret").as_deref(),
            Some("the egret and herons, Heron")
        );
        assert_eq!(
            replace_words("a pond-side pond", "pond", "lake").as_deref(),
            Some("a lake-side lake")
        );
        assert_eq!(replace_words("ponder", "pond", "lake"), None);
        assert_eq!(replace_words("Dr. Lou", "Dr.", "Doctor").as_deref(), Some("Doctor Lou"));
        assert_eq!(replace_words("café cafés", "café", "cafe").as_deref(), Some("cafe cafés"));
        assert_eq!(replace_words("Ölçü ölçüm", "ölçü", "x"), None);
        assert_eq!(replace_words("aa aa", "aa", "b").as_deref(), Some("b b"));
        assert_eq!(replace_words("x", "", "y"), None);
        // No spaces between words: the words themselves are enough
        assert_eq!(places("池の鷺は池に戻った", "池"), [0, 12]);
        assert_eq!(replace_words("회의에서 벤치를", "벤치", "의자").as_deref(), Some("회의에서 의자를"));
        assert_eq!(replace_words("我们在池塘边", "池塘", "湖").as_deref(), Some("我们在湖边"));
    }

    #[test]
    fn names_are_cleaned_and_slots_are_numbered() {
        assert_eq!(clean_name(" Dana\u{200B}  Reed\u{202E} ").unwrap(), "Dana Reed");
        assert!(clean_name("\u{200B}\u{FEFF}").is_err());
        assert!(clean_name(&"a".repeat(120)).is_ok());
        assert!(clean_name(&"a".repeat(121)).is_err());
        for good in ["S1", "S12"] {
            assert!(is_slot(good), "{good}");
        }
        for bad in ["mic", "system", "S0", "S01", "s1", "S", "S1a", ""] {
            assert!(!is_slot(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn an_edit_keeps_the_first_text_and_can_be_undone() {
        let (_dir, library) = sample_library().await;
        let first = line(&library, sample::POND_MEETING, 0).await;
        assert_eq!(first.edited_from, None);
        let kept = library
            .edit_line(sample::POND_MEETING, &first.id, "Right, let us start.", Some(&first.text))
            .await
            .unwrap();
        assert_eq!(kept.as_deref(), Some(first.text.as_str()));
        library
            .edit_line(sample::POND_MEETING, &first.id, " Right, let us begin. ", None)
            .await
            .unwrap();
        let now = line(&library, sample::POND_MEETING, 0).await;
        assert_eq!(
            (now.text.as_str(), now.edited_from.as_deref()),
            ("Right, let us begin.", Some(first.text.as_str()))
        );
        // What the page showed, give or take spaces at the ends, still counts as the same
        library
            .edit_line(
                sample::POND_MEETING,
                &first.id,
                "Right, let us begin!",
                Some(" Right, let us begin. "),
            )
            .await
            .unwrap();
        let err = library
            .edit_line(sample::POND_MEETING, &first.id, "x", Some(&first.text))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("changed somewhere else"), "{err}");
        assert_eq!(library.undo_line(sample::POND_MEETING, &first.id).await.unwrap(), first.text);
        let back = line(&library, sample::POND_MEETING, 0).await;
        assert_eq!((back.text, back.edited_from), (first.text.clone(), None));
        assert!(library.undo_line(sample::POND_MEETING, &first.id).await.is_err());
        library.edit_line(sample::POND_MEETING, &first.id, "changed", None).await.unwrap();
        assert_eq!(
            library.edit_line(sample::POND_MEETING, &first.id, &first.text, None).await.unwrap(),
            None
        );
        assert!(library.edit_line(sample::POND_MEETING, &first.id, "   ", None).await.is_err());
        library.close().await;
    }

    #[tokio::test]
    async fn a_fix_changes_only_the_place_it_was_found() {
        let (_dir, library) = sample_library().await;
        let l = line(&library, sample::POND_MEETING, 0).await;
        library
            .edit_line(sample::POND_MEETING, &l.id, "That cat sat at the gate at noon", None)
            .await
            .unwrap();
        // "at" stands alone at 13 and 25; the fix for 25 leaves "That", "cat", "sat" and 13 alone
        let new = library
            .fix_in_line(sample::POND_MEETING, &l.id, "at", "by", Some(25))
            .await
            .unwrap();
        assert_eq!(new, "That cat sat at the gate by noon");
        // A place that no longer holds the words: the one place left is used
        let new = library
            .fix_in_line(sample::POND_MEETING, &l.id, "at", "near", Some(25))
            .await
            .unwrap();
        assert_eq!(new, "That cat sat near the gate by noon");
        let err = library
            .fix_in_line(sample::POND_MEETING, &l.id, "at", "by", None)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("no longer has those words"), "{err}");
        library
            .edit_line(sample::POND_MEETING, &l.id, "at one, at two", None)
            .await
            .unwrap();
        let err = library
            .fix_in_line(sample::POND_MEETING, &l.id, "at", "by", Some(1))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("more than one place"), "{err}");
        let first = line(&library, sample::POND_MEETING, 0).await.edited_from;
        assert_eq!(first.as_deref(), Some(l.text.as_str()), "the first text is kept through every fix");
        library.close().await;
    }

    #[tokio::test]
    async fn accept_all_changes_only_the_flagged_lines_and_comes_back_in_one_go() {
        let (_dir, library) = sample_library().await;
        let m = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        let with: Vec<String> = m
            .segments
            .iter()
            .filter(|s| s.text.contains("benches"))
            .map(|s| s.id.clone())
            .collect();
        assert!(with.len() >= 3, "{with:?}");
        let flagged = vec![with[0].clone(), with[1].clone(), "line-gone".to_string()];
        let batch = library
            .replace_in_lines(sample::POND_MEETING, "benches", "seats", &flagged)
            .await
            .unwrap();
        assert_eq!(batch.iter().map(|c| c.line_id.clone()).collect::<Vec<_>>(), with[..2]);
        let after = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        let text = |id: &str| after.segments.iter().find(|s| s.id == id).unwrap().text.clone();
        assert!(text(&with[0]).contains("seats") && text(&with[1]).contains("seats"));
        assert!(text(&with[2]).contains("benches"), "an unflagged line is left alone");

        // One line changed again meanwhile stays as it is; the rest go back
        library
            .edit_line(sample::POND_MEETING, &with[1], "Typed by hand.", None)
            .await
            .unwrap();
        let back = library.restore_lines(sample::POND_MEETING, &batch).await.unwrap();
        assert_eq!(back, [with[0].clone()]);
        let restored = line(
            &library,
            sample::POND_MEETING,
            m.segments.iter().position(|s| s.id == with[0]).unwrap(),
        )
        .await;
        assert!(restored.text.contains("benches") && restored.edited_from.is_none());
        assert!(library
            .replace_in_lines(sample::POND_MEETING, "nothing-like-this", "x", &with)
            .await
            .unwrap()
            .is_empty());
        library.close().await;
    }

    #[tokio::test]
    async fn replace_everywhere_changes_every_line_whole_words_only_and_comes_back_in_one_go() {
        let (_dir, library) = sample_library().await;
        let before = library.meeting(sample::POND_MEETING).await.unwrap().unwrap().segments;
        let with: Vec<&str> = before.iter().filter(|s| !places(&s.text, "benches").is_empty()).map(|s| s.id.as_str()).collect();
        assert!(with.len() >= 3);
        // One of them was already changed by hand: its first text is the one kept
        library.edit_line(sample::POND_MEETING, with[0], "The benches, Benches and workbenches.", None).await.unwrap();
        let batch = library.replace_everywhere(sample::POND_MEETING, "benches", "seats").await.unwrap();
        assert_eq!(batch.iter().map(|c| c.line_id.as_str()).collect::<Vec<_>>(), with, "every line, in order");
        let after = library.meeting(sample::POND_MEETING).await.unwrap().unwrap().segments;
        let get = |id: &str| after.iter().find(|s| s.id == id).unwrap();
        assert_eq!(get(with[0]).text, "The seats, Benches and workbenches.");
        for id in &with {
            let first = &before.iter().find(|s| s.id == *id).unwrap().text;
            assert_eq!(get(id).edited_from.as_ref(), Some(first));
        }
        assert_eq!(library.restore_lines(sample::POND_MEETING, &batch).await.unwrap().len(), with.len());
        let back = library.meeting(sample::POND_MEETING).await.unwrap().unwrap().segments;
        for s in back.iter().filter(|s| s.id != with[0]) {
            let first = before.iter().find(|b| b.id == s.id).unwrap();
            assert_eq!((&s.text, &s.edited_from), (&first.text, &first.edited_from));
        }
        assert!(library.replace_everywhere(sample::POND_MEETING, " ", "x").await.unwrap().is_empty());
        assert!(library.replace_everywhere("no-such-meeting", "benches", "seats").await.is_err());
        library.close().await;
    }

    #[tokio::test]
    async fn naming_a_speaker_reuses_a_person_by_name_or_adds_one_and_every_line_follows() {
        let (_dir, library) = sample_library().await;
        assert_eq!(
            library
                .name_speaker(sample::HERON, "S1", Some("  priya "))
                .await
                .unwrap()
                .as_deref(),
            Some("Priya")
        );
        let m = library.meeting(sample::HERON).await.unwrap().unwrap();
        assert!(m
            .segments
            .iter()
            .filter(|s| s.speaker_key.as_deref() == Some("S1"))
            .all(|s| s.speaker_name.as_deref() == Some("Priya")));
        assert_eq!(library.people().await.unwrap().len(), 3, "Priya was reused, not added again");
        assert_eq!(
            library
                .name_speaker(sample::HERON, "S1", Some("Dana\u{200B}  Reed"))
                .await
                .unwrap()
                .as_deref(),
            Some("Dana Reed")
        );
        let people = library.people().await.unwrap();
        let dana = people.iter().find(|p| p.name == "Dana Reed").unwrap();
        assert_eq!(dana.meetings, 1);
        assert_eq!(library.person_meetings(&dana.id).await.unwrap()[0].id, sample::HERON);
        assert_eq!(library.name_speaker(sample::HERON, "S1", None).await.unwrap(), None);
        assert!(library.name_speaker(sample::HERON, "S9", Some("Sam")).await.is_err());
        assert!(library.name_speaker(sample::HERON, "S1", Some(" ")).await.is_err());
        for key in ["mic", "system"] {
            let err = library.name_speaker(sample::HERON, key, Some("Sam")).await.unwrap_err().to_string();
            assert!(err.contains("numbered"), "{err}");
        }
        library.close().await;
    }

    #[tokio::test]
    async fn one_line_can_go_to_another_speaker() {
        let (_dir, library) = sample_library().await;
        let first = line(&library, sample::POND_MEETING, 0).await;
        let other = library
            .meeting(sample::POND_MEETING)
            .await
            .unwrap()
            .unwrap()
            .segments
            .into_iter()
            .find(|s| s.speaker_key != first.speaker_key)
            .unwrap();
        let name = library
            .set_line_speaker(sample::POND_MEETING, &first.id, other.speaker_key.as_deref().unwrap())
            .await
            .unwrap();
        assert_eq!(name, other.speaker_name);
        let moved = line(&library, sample::POND_MEETING, 0).await;
        assert_eq!(moved.speaker_key, other.speaker_key);
        // A new slot is made when asked for
        assert_eq!(library.set_line_speaker(sample::POND_MEETING, &first.id, "S7").await.unwrap(), None);
        assert_eq!(line(&library, sample::POND_MEETING, 0).await.speaker_key.as_deref(), Some("S7"));
        assert!(library.set_line_speaker(sample::POND_MEETING, &first.id, "mic").await.is_err());
        library.close().await;
    }

    #[tokio::test]
    async fn the_people_list_counts_meetings_and_another_device_s_meeting_is_never_changed() {
        let (_dir, library) = sample_library().await;
        let people = library.people().await.unwrap();
        let names: Vec<&str> = people.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Lou", "Priya", "Sam"]);
        assert_eq!(people[0].meetings, 2);
        assert!(people[0].last_met.is_some());
        let path = library.path.clone();
        library.close().await;

        let pool = sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&path))
            .await
            .unwrap();
        sqlx::query("UPDATE meetings SET origin_device = 'device-ipad-test' WHERE id = ?")
            .bind(sample::POND_MEETING)
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        let library = Library::open(&path).await.unwrap();
        let first = line(&library, sample::POND_MEETING, 0).await;
        for err in [
            library.edit_line(sample::POND_MEETING, &first.id, "x", None).await.unwrap_err(),
            library
                .replace_in_lines(sample::POND_MEETING, "benches", "seats", std::slice::from_ref(&first.id))
                .await
                .unwrap_err(),
            library.name_speaker(sample::POND_MEETING, "S1", Some("Dana")).await.unwrap_err(),
            library.set_line_speaker(sample::POND_MEETING, &first.id, "S2").await.unwrap_err(),
        ] {
            assert!(err.to_string().contains("another device"), "{err}");
        }
        library.close().await;
    }
}
