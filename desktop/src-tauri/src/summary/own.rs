//! A summary the person wrote elsewhere (another AI, or by hand) and pasted in. It is kept word
//! for word as `{"markdown": ..., "pasted": true}`, the earlier app's shape, so it is shown,
//! exported and synced like any other. It wins over a summary being written meanwhile: the row
//! gets a new start time, so the older request finds it is no longer wanted and saves nothing.

use anyhow::{anyhow, Result};

use crate::library::Library;
use crate::writes::now_text;

/// The longest text taken, in characters: far more than any summary, less than would slow the page
const MOST: usize = 400_000;

impl Library {
    /// Saves the pasted text as the meeting's summary, whatever was there before
    pub async fn summary_paste(&self, id: &str, markdown: &str) -> Result<String> {
        let text = markdown.replace("\r\n", "\n").trim().to_string();
        if text.is_empty() {
            return Err(anyhow!("Paste or type a summary first."));
        }
        if text.chars().count() > MOST {
            return Err(anyhow!("That is too long for a summary."));
        }
        let stored = serde_json::json!({ "markdown": text, "pasted": true }).to_string();
        // Both apps hide text with a model's thinking marks, so it would vanish once saved
        if crate::summary_formats::readable(&stored).is_none() {
            return Err(anyhow!("A summary cannot hold <think> marks. Take them out, then save."));
        }
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let elsewhere: Option<(bool,)> =
            sqlx::query_as("SELECT origin_device IS NOT NULL FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        match elsewhere {
            None => return Err(anyhow!("The meeting was not found.")),
            Some((true,)) => {
                return Err(anyhow!(
                    "This meeting was recorded on another device; its summary can be changed there."
                ))
            }
            Some((false,)) => {}
        }
        let now = now_text();
        sqlx::query(
            "INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, start_time, end_time, result)
             VALUES (?1, 'completed', ?2, ?2, ?2, ?2, ?3)
             ON CONFLICT(meeting_id) DO UPDATE SET
                status = 'completed', updated_at = excluded.updated_at, start_time = excluded.start_time,
                end_time = excluded.end_time, result = excluded.result, error = NULL, metadata = NULL,
                result_backup = NULL, result_backup_timestamp = NULL",
        )
        .bind(id)
        .bind(&now)
        .bind(&stored)
        .execute(&mut *tx)
        .await?;
        // Exports and sync follow meetings whose time moved
        sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ?")
            .bind(&now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(text)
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

    #[tokio::test]
    async fn pastes_where_there_was_no_summary_and_over_one_word_for_word() {
        let (_dir, library) = sample_library().await;
        let own = "## Herons\r\n\r\nThey  come at *dawn*.\n";
        assert_eq!(
            library.summary_paste(sample::HERON, own).await.unwrap(),
            "## Herons\n\nThey  come at *dawn*."
        );
        let m = library.meeting(sample::HERON).await.unwrap().unwrap();
        assert_eq!(m.summary_markdown.as_deref(), Some("## Herons\n\nThey  come at *dawn*."));
        assert_eq!(m.summary_status.as_deref(), Some("completed"));
        assert!(m.summary_pasted);

        assert!(!library.meeting(sample::POND_MEETING).await.unwrap().unwrap().summary_pasted);
        library.summary_paste(sample::POND_MEETING, "Mine.").await.unwrap();
        let m = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        assert_eq!((m.summary_markdown.as_deref(), m.summary_pasted), (Some("Mine."), true));
        // Changed by hand, it is still the person's own
        library.summary_save(sample::POND_MEETING, "Mine, changed.").await.unwrap();
        assert!(library.meeting(sample::POND_MEETING).await.unwrap().unwrap().summary_pasted);
        library.close().await;
    }

    #[tokio::test]
    async fn wins_over_a_summary_still_being_written() {
        let (_dir, library) = sample_library().await;
        let started = library.summary_begin(sample::POND_MEETING).await.unwrap();
        library.summary_paste(sample::POND_MEETING, "Mine.").await.unwrap();
        let late = serde_json::json!({ "markdown": "The model's" });
        assert!(!library
            .summary_complete(sample::POND_MEETING, &started, &late, 1, 1.0)
            .await
            .unwrap());
        assert!(!library.summary_cancelled(sample::POND_MEETING, &started).await.unwrap());
        let m = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        assert_eq!(m.summary_markdown.as_deref(), Some("Mine."));
        // A summary written later is the model's again
        let started = library.summary_begin(sample::POND_MEETING).await.unwrap();
        assert!(
            library.meeting(sample::POND_MEETING).await.unwrap().unwrap().summary_pasted,
            "the one shown while writing"
        );
        library
            .summary_complete(sample::POND_MEETING, &started, &late, 1, 1.0)
            .await
            .unwrap();
        assert!(!library.meeting(sample::POND_MEETING).await.unwrap().unwrap().summary_pasted);
        library.close().await;
    }

    #[tokio::test]
    async fn refuses_nothing_thinking_marks_and_unknown_meetings() {
        let (_dir, library) = sample_library().await;
        assert!(library.summary_paste(sample::HERON, " \n ").await.is_err());
        assert!(library.summary_paste(sample::HERON, "<think>hm</think> Herons").await.is_err());
        assert!(library.summary_paste("no-such-meeting", "Hello").await.is_err());
        assert!(library.meeting(sample::HERON).await.unwrap().unwrap().summary_markdown.is_none());
        library.close().await;
    }
}
