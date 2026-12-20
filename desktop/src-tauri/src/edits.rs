//! Changes people make to a meeting: a transcript line's words (by hand or from the transcript
//! check), and who a speaker is. Also the people list. Written the way the earlier app keeps them,
//! in its existing tables:
//!
//! * A changed line keeps its first text in `transcripts.original_text` (NULL when never changed),
//!   so every change can be undone; changing it back to that text clears the mark.
//! * A speaker is a slot (`meeting_speakers`, "S1", "S2") linked to a person (`people`, unique by
//!   name ignoring case). Naming a slot names every line it spoke.
//!
//! Meetings recorded on another device are changed there, never here (the library refuses too).

use anyhow::{anyhow, Result};
use serde::Serialize;

use crate::library::Library;
use crate::writes::now_text;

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

/// True when `find` stands at `at` in `text` as whole words: an edge of `find` that is a letter or
/// digit must not run on into another letter or digit
fn whole_at(text: &str, at: usize, find: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let starts_word = find.chars().next().is_some_and(word);
    let ends_word = find.chars().last().is_some_and(word);
    let before = text[..at].chars().next_back();
    let after = text[at + find.len()..].chars().next();
    !(starts_word && before.is_some_and(word)) && !(ends_word && after.is_some_and(word))
}

/// `text` with every whole-word `find` replaced (case sensitive); None when nothing matched
pub fn replace_words(text: &str, find: &str, with: &str) -> Option<String> {
    if find.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = 0;
    let mut changed = false;
    let mut from = 0;
    while let Some(found) = text[from..].find(find) {
        let at = from + found;
        if whole_at(text, at, find) {
            out.push_str(&text[rest..at]);
            out.push_str(with);
            rest = at + find.len();
            from = rest;
            changed = true;
        } else {
            // Step past this character only, so an overlapping whole-word match is still found
            from = at + text[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    changed.then(|| {
        out.push_str(&text[rest..]);
        out
    })
}

/// A name as it is kept: trimmed, inner runs of space made single, not too long
fn tidy_name(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(anyhow!("A name cannot be empty."));
    }
    if name.chars().count() > 80 {
        return Err(anyhow!("That name is too long (80 characters at most)."));
    }
    Ok(name)
}

impl Library {
    /// Refuses a meeting that is gone, being deleted, or recorded on another device
    async fn changeable(&self, meeting_id: &str) -> Result<()> {
        let row: Option<(bool,)> =
            sqlx::query_as("SELECT origin_device IS NOT NULL FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
                .bind(meeting_id)
                .fetch_optional(&self.pool)
                .await?;
        match row {
            None => Err(anyhow!("The meeting was not found.")),
            Some((true,)) => Err(anyhow!("This meeting was recorded on another device; change it there.")),
            Some((false,)) => Ok(()),
        }
    }

    /// Sets a line's words, keeping its first text. Setting them back to that text clears the
    /// mark. `before` is the text the page showed: if the line has changed since, nothing is
    /// written. Returns the line's first text, if it is still marked as changed.
    pub async fn edit_line(&self, meeting_id: &str, line_id: &str, text: &str, before: Option<&str>) -> Result<Option<String>> {
        self.changeable(meeting_id).await?;
        let text = text.trim();
        if text.is_empty() {
            return Err(anyhow!("A line cannot be empty."));
        }
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let now: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT transcript, original_text FROM transcripts WHERE id = ? AND meeting_id = ?")
                .bind(line_id)
                .bind(meeting_id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((current, original)) = now else {
            return Err(anyhow!("The line was not found."));
        };
        if let Some(before) = before {
            if !current.split_whitespace().eq(before.split_whitespace()) {
                return Err(anyhow!(
                    "This line changed while you were editing it. Open the meeting again, then make your change."
                ));
            }
        }
        let first = original.unwrap_or(current);
        let keep = (first != text).then_some(first);
        sqlx::query("UPDATE transcripts SET transcript = ?, original_text = ? WHERE id = ? AND meeting_id = ?")
            .bind(text)
            .bind(&keep)
            .bind(line_id)
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        touch(&mut tx, meeting_id).await?;
        tx.commit().await?;
        Ok(keep)
    }

    /// Puts a changed line back to its first text, and returns it
    pub async fn undo_line(&self, meeting_id: &str, line_id: &str) -> Result<String> {
        self.changeable(meeting_id).await?;
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let original: Option<(Option<String>,)> = sqlx::query_as("SELECT original_text FROM transcripts WHERE id = ? AND meeting_id = ?")
            .bind(line_id)
            .bind(meeting_id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some((Some(original),)) = original else {
            return Err(anyhow!("This line has no change to undo."));
        };
        sqlx::query("UPDATE transcripts SET transcript = original_text, original_text = NULL WHERE id = ? AND meeting_id = ?")
            .bind(line_id)
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        touch(&mut tx, meeting_id).await?;
        tx.commit().await?;
        Ok(original)
    }

    /// One accepted suggestion: `find` becomes `with` in the line as it is now (the first place
    /// it stands), so earlier fixes to the line stay. Fails when the words are no longer there.
    pub async fn fix_in_line(&self, meeting_id: &str, line_id: &str, find: &str, with: &str) -> Result<String> {
        let (find, with) = (find.trim(), with.trim());
        if find.is_empty() || with.is_empty() {
            return Err(anyhow!("Nothing to change."));
        }
        let current: Option<(String,)> = sqlx::query_as("SELECT transcript FROM transcripts WHERE id = ? AND meeting_id = ?")
            .bind(line_id)
            .bind(meeting_id)
            .fetch_optional(&self.pool)
            .await?;
        let (current,) = current.ok_or_else(|| anyhow!("The line was not found."))?;
        let at = current
            .find(find)
            .ok_or_else(|| anyhow!("Those words are no longer in the line."))?;
        let new = format!("{}{}{}", &current[..at], with, &current[at + find.len()..]);
        self.edit_line(meeting_id, line_id, &new, Some(&current)).await?;
        Ok(new)
    }

    /// Replaces `find` with `with` as whole words (case sensitive) in every line of the meeting,
    /// each line keeping its first text. Returns the ids of the lines changed.
    pub async fn replace_everywhere(&self, meeting_id: &str, find: &str, with: &str) -> Result<Vec<String>> {
        self.changeable(meeting_id).await?;
        let (find, with) = (find.trim(), with.trim());
        if find.is_empty() || with.is_empty() || find == with {
            return Ok(Vec::new());
        }
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let rows: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT id, transcript, original_text FROM transcripts WHERE meeting_id = ?")
                .bind(meeting_id)
                .fetch_all(&mut *tx)
                .await?;
        let mut changed = Vec::new();
        for (id, text, original) in rows {
            let Some(new) = replace_words(&text, find, with) else { continue };
            let first = original.unwrap_or(text);
            let keep = (first != new).then_some(first);
            sqlx::query("UPDATE transcripts SET transcript = ?, original_text = ? WHERE id = ?")
                .bind(&new)
                .bind(&keep)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            changed.push(id);
        }
        if !changed.is_empty() {
            touch(&mut tx, meeting_id).await?;
        }
        tx.commit().await?;
        Ok(changed)
    }

    /// Names a speaker of a meeting: `name` finds the person with that name (ignoring case) or
    /// adds them; None clears the name. Every line the speaker spoke follows.
    pub async fn name_speaker(&self, meeting_id: &str, speaker_key: &str, name: Option<&str>) -> Result<Option<String>> {
        self.changeable(meeting_id).await?;
        let key = speaker_key.trim();
        if key.is_empty() || key.chars().count() > 40 {
            return Err(anyhow!("That speaker is not one of this meeting's."));
        }
        let name = name.map(tidy_name).transpose()?;
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let spoke: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ? AND speaker = ?")
            .bind(meeting_id)
            .bind(key)
            .fetch_one(&mut *tx)
            .await?;
        let slot: Option<(String,)> = sqlx::query_as("SELECT id FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting_id)
            .bind(key)
            .fetch_optional(&mut *tx)
            .await?;
        if spoke.0 == 0 && slot.is_none() {
            return Err(anyhow!("That speaker is not one of this meeting's."));
        }
        let now = now_text();
        let person = match &name {
            None => None,
            Some(name) => {
                let found: Option<(String, String)> = sqlx::query_as("SELECT id, name FROM people WHERE name = ? COLLATE NOCASE")
                    .bind(name)
                    .fetch_optional(&mut *tx)
                    .await?;
                match found {
                    Some((id, _)) => Some(id),
                    None => {
                        let id = format!("person-{}", uuid::Uuid::new_v4());
                        sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES (?, ?, ?, ?)")
                            .bind(&id)
                            .bind(name)
                            .bind(&now)
                            .bind(&now)
                            .execute(&mut *tx)
                            .await?;
                        Some(id)
                    }
                }
            }
        };
        if slot.is_none() {
            sqlx::query("INSERT INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at) VALUES (?, ?, ?, NULL, ?)")
                .bind(format!("speaker-{}", uuid::Uuid::new_v4()))
                .bind(meeting_id)
                .bind(key)
                .bind(&now)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("UPDATE meeting_speakers SET person_id = ? WHERE meeting_id = ? AND speaker_key = ?")
            .bind(&person)
            .bind(meeting_id)
            .bind(key)
            .execute(&mut *tx)
            .await?;
        touch(&mut tx, meeting_id).await?;
        tx.commit().await?;
        // The name as kept (an existing person keeps their own spelling)
        Ok(match person {
            None => None,
            Some(id) => sqlx::query_as::<_, (String,)>("SELECT name FROM people WHERE id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await?
                .map(|(n,)| n),
        })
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

/// The earlier app exports and syncs meetings whose time moved
async fn touch(tx: &mut sqlx::SqliteConnection, meeting_id: &str) -> Result<()> {
    sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ?")
        .bind(now_text())
        .bind(meeting_id)
        .execute(tx)
        .await?;
    Ok(())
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
    fn replaces_whole_words_only_and_keeps_case() {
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
        assert_eq!(replace_words("aa aa", "aa", "b").as_deref(), Some("b b"));
        assert_eq!(replace_words("x", "", "y"), None);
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
        // A second edit keeps the very first text
        library
            .edit_line(sample::POND_MEETING, &first.id, "Right, let us begin.", None)
            .await
            .unwrap();
        let now = line(&library, sample::POND_MEETING, 0).await;
        assert_eq!(
            (now.text.as_str(), now.edited_from.as_deref()),
            ("Right, let us begin.", Some(first.text.as_str()))
        );
        // An edit made to a line as it no longer is, is refused
        let err = library
            .edit_line(sample::POND_MEETING, &first.id, "x", Some(&first.text))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("changed while you were editing"), "{err}");
        assert_eq!(library.undo_line(sample::POND_MEETING, &first.id).await.unwrap(), first.text);
        let back = line(&library, sample::POND_MEETING, 0).await;
        assert_eq!((back.text, back.edited_from), (first.text.clone(), None));
        assert!(library.undo_line(sample::POND_MEETING, &first.id).await.is_err());
        // Typing the first text back clears the mark
        library.edit_line(sample::POND_MEETING, &first.id, "changed", None).await.unwrap();
        assert_eq!(
            library.edit_line(sample::POND_MEETING, &first.id, &first.text, None).await.unwrap(),
            None
        );
        assert!(library.edit_line(sample::POND_MEETING, &first.id, "   ", None).await.is_err());
        library.close().await;
    }

    #[tokio::test]
    async fn a_fix_lands_in_the_line_as_it_is_now_and_replace_everywhere_marks_each_line() {
        let (_dir, library) = sample_library().await;
        let tap = line(&library, sample::POND_MEETING, 4).await;
        assert!(tap.text.contains("water tap"), "{}", tap.text);
        let new = library
            .fix_in_line(sample::POND_MEETING, &tap.id, "water tap", "garden tap")
            .await
            .unwrap();
        assert!(new.contains("garden tap"));
        assert!(library
            .fix_in_line(sample::POND_MEETING, &tap.id, "water tap", "garden tap")
            .await
            .is_err());

        let changed = library.replace_everywhere(sample::POND_MEETING, "benches", "seats").await.unwrap();
        assert!(changed.len() >= 2, "{changed:?}");
        let m = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        for id in &changed {
            let l = m.segments.iter().find(|s| &s.id == id).unwrap();
            assert!(l.text.contains("seats") && l.edited_from.as_deref().unwrap().contains("benches"));
        }
        assert!(library
            .replace_everywhere(sample::POND_MEETING, "nothing-like-this", "x")
            .await
            .unwrap()
            .is_empty());
        library.close().await;
    }

    #[tokio::test]
    async fn naming_a_speaker_reuses_a_person_by_name_or_adds_one_and_every_line_follows() {
        let (_dir, library) = sample_library().await;
        // The heron meeting's speaker has no name yet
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
                .name_speaker(sample::HERON, "S1", Some("Dana  Reed"))
                .await
                .unwrap()
                .as_deref(),
            Some("Dana Reed")
        );
        let people = library.people().await.unwrap();
        let dana = people.iter().find(|p| p.name == "Dana Reed").unwrap();
        assert_eq!(dana.meetings, 1);
        assert!(dana.id.starts_with("person-"));
        assert_eq!(library.person_meetings(&dana.id).await.unwrap()[0].id, sample::HERON);

        assert_eq!(library.name_speaker(sample::HERON, "S1", None).await.unwrap(), None);
        assert!(library
            .meeting(sample::HERON)
            .await
            .unwrap()
            .unwrap()
            .segments
            .iter()
            .all(|s| s.speaker_name.is_none()));
        assert!(library.name_speaker(sample::HERON, "S9", Some("Sam")).await.is_err());
        assert!(library.name_speaker(sample::HERON, "S1", Some(" ")).await.is_err());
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
                .replace_everywhere(sample::POND_MEETING, "benches", "seats")
                .await
                .unwrap_err(),
            library.name_speaker(sample::POND_MEETING, "S1", Some("Dana")).await.unwrap_err(),
        ] {
            assert!(err.to_string().contains("another device"), "{err}");
        }
        library.close().await;
    }
}
