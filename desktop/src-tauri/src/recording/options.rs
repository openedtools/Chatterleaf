//! Choices for one recording (plan AE5b): the language it is held in, "Transcript only" (no audio
//! is written at any point) and "Record my thoughts". Kept as the earlier app keeps them:
//!
//! * `meetings.mode` is `transcript_only` for a recording that kept no audio (the earlier app
//!   reads it to say why there is no audio), `audio` otherwise.
//! * `meetings.kind` is `thoughts` for a recording of one person's own thoughts, filed in a folder
//!   named Thoughts (made when missing, its name matched with case ignored).
//! * The transcript-only choice is remembered in `recording_preferences.json` (`transcript_only`).

use anyhow::Result;
use chrono::{DateTime, Local};
use serde::Deserialize;

use crate::library::Library;
use crate::writes::now_text;

pub const TRANSCRIPT_ONLY: &str = "transcript_only";
pub const THOUGHTS: &str = "thoughts";
/// The folder thoughts are filed in
pub const THOUGHTS_FOLDER: &str = "Thoughts";

/// What the window asks for when it starts a recording
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct StartOptions {
    /// A language code such as "de"; None or "auto" lets the model find it
    #[serde(default)]
    pub language: Option<String>,
    /// None: the remembered choice
    #[serde(default)]
    pub transcript_only: Option<bool>,
    /// "thoughts" for Record my thoughts
    #[serde(default)]
    pub kind: Option<String>,
    /// Record more into this meeting, as a new part
    #[serde(default)]
    pub continues: Option<String>,
    /// AE6: the first recording of a meeting made with notes only
    #[serde(default)]
    pub into: Option<String>,
}

impl StartOptions {
    /// The language to hand the engine: a short code, or None for automatic
    pub fn language(&self) -> Option<String> {
        let l = self.language.as_deref()?.trim().to_ascii_lowercase();
        let ok = (2..=3).contains(&l.len()) && l.chars().all(|c| c.is_ascii_lowercase());
        ok.then_some(l)
    }

    /// Only the kinds this app knows are kept
    pub fn kind(&self) -> Option<String> {
        (self.kind.as_deref() == Some(THOUGHTS)).then(|| THOUGHTS.to_string())
    }
}

/// "Thoughts, 3 Nov 2026 14:05": a default name, so an automatic name can replace it
pub fn thoughts_title(now: DateTime<Local>) -> String {
    format!("Thoughts, {}", now.format("%-d %b %Y %H:%M"))
}

impl Library {
    /// Notes how a new recording is kept (`mode`) and what it is (`kind`); thoughts are filed in
    /// the Thoughts folder, made when missing. One transaction.
    pub async fn recording_mark(&self, meeting_id: &str, keep_audio: bool, kind: Option<&str>) -> Result<()> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("UPDATE meetings SET mode = ?, kind = ? WHERE id = ?")
            .bind(if keep_audio { "audio" } else { TRANSCRIPT_ONLY })
            .bind(kind)
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        if kind == Some(THOUGHTS) {
            let found: Option<(String,)> =
                sqlx::query_as("SELECT id FROM folders WHERE name = ? COLLATE NOCASE ORDER BY created_at LIMIT 1")
                    .bind(THOUGHTS_FOLDER)
                    .fetch_optional(&mut *tx)
                    .await?;
            let folder = match found {
                Some((id,)) => id,
                None => {
                    let id = format!("folder-{}", uuid::Uuid::new_v4());
                    let now = now_text();
                    sqlx::query("INSERT INTO folders (id, name, created_at, updated_at) VALUES (?, ?, ?, ?)")
                        .bind(&id)
                        .bind(THOUGHTS_FOLDER)
                        .bind(&now)
                        .bind(&now)
                        .execute(&mut *tx)
                        .await?;
                    id
                }
            };
            sqlx::query("UPDATE meetings SET folder_id = ? WHERE id = ?")
                .bind(&folder)
                .bind(meeting_id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::db::tests::{raw, sample_library};

    #[test]
    fn options_keep_only_what_this_app_knows() {
        let o = StartOptions {
            language: Some("DE".into()),
            transcript_only: Some(true),
            kind: Some("thoughts".into()),
            continues: None,
            into: None,
        };
        assert_eq!(o.language().as_deref(), Some("de"));
        assert_eq!(o.kind().as_deref(), Some(THOUGHTS));
        for odd in ["auto", "", "de-DE!", "../x"] {
            let o = StartOptions {
                language: Some(odd.into()),
                ..Default::default()
            };
            assert_eq!(o.language(), None, "{odd}");
        }
        let o = StartOptions {
            kind: Some("party".into()),
            ..Default::default()
        };
        assert_eq!(o.kind(), None);
        let t = thoughts_title(chrono::TimeZone::with_ymd_and_hms(&Local, 2026, 11, 3, 14, 5, 0).unwrap());
        assert_eq!(t, "Thoughts, 3 Nov 2026 14:05");
    }

    #[tokio::test]
    async fn thoughts_are_marked_and_filed_in_one_thoughts_folder() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        for (id, title) in [
            ("meeting-t1", "Thoughts, 1"),
            ("meeting-t2", "Thoughts, 2"),
            ("meeting-t3", "Plain"),
        ] {
            library.recording_create(id, title, &now_text(), None).await.unwrap();
        }
        library.recording_mark("meeting-t1", true, Some(THOUGHTS)).await.unwrap();
        library.recording_mark("meeting-t2", true, Some(THOUGHTS)).await.unwrap();
        library.recording_mark("meeting-t3", false, None).await.unwrap();
        let pool = raw(&path).await;
        let folders: Vec<(String,)> = sqlx::query_as("SELECT name FROM folders WHERE name = 'Thoughts'")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(folders.len(), 1, "one Thoughts folder, made once");
        type Row = (String, Option<String>, Option<String>, Option<String>);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT m.id, m.mode, m.kind, f.name FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id WHERE m.id LIKE 'meeting-t%' ORDER BY m.id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(rows[0].1.as_deref(), Some("audio"));
        assert_eq!(rows[0].2.as_deref(), Some("thoughts"));
        assert_eq!(rows[0].3.as_deref(), Some("Thoughts"));
        assert_eq!(rows[1].3.as_deref(), Some("Thoughts"));
        assert_eq!(rows[2].1.as_deref(), Some(TRANSCRIPT_ONLY));
        assert_eq!(rows[2].2, None);
        assert_eq!(rows[2].3, None);
    }
}
