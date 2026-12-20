//! Record more into a meeting (plan AE5b), as the earlier app's "Continue recording" does: a new
//! part recorded onto a meeting this computer recorded. Its lines follow the earlier ones on the
//! same timeline (`offset_s`: the later of the last line's end and the audio's length), and its
//! audio is joined onto the meeting's own file, with silence standing in for any gap or for
//! earlier audio already deleted, so times and audio stay in step.
//!
//! Safety is the same as any recording (AE4): the part records into a folder of its own, with its
//! checkpoints, lock and `transcripts.json`, and each line goes into the meeting as it is heard.
//! The part's row in `meeting_parts` is written when it starts, marked as kept apart in its own
//! folder (`joined` 0, `part_folder`), and only marked joined once the joined file is checked and
//! in place; until then the part's folder is never removed. A crash leaves a part that the next
//! start finishes like any unfinished recording (`recover`), its lines moved by the offset kept in
//! its `metadata.json`.
//!
//! The meeting's audio deadline is held while the part records (`audio_expires_at` cleared, so the
//! sweep never deletes audio being joined) and worked out again from the new stop: its retention
//! is cleared for the sweep to stamp again, unless it was kept by hand.
//!
//! A transcript-only meeting stays transcript only. Written only in the earlier app's columns.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::files::Metadata;
use crate::library::Library;

/// Where a part's metadata says which meeting it continues
pub const EXTRA_KEY: &str = "continues";

/// A meeting being continued, as the recording needs it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Continues {
    pub meeting_id: String,
    pub title: String,
    /// The part's number: 2 for the first part added
    pub part: i64,
    /// Seconds on the meeting's timeline where the part starts
    pub offset: f64,
    /// The meeting kept no audio: the part keeps none either
    pub transcript_only: bool,
    /// The meeting's own folder, where its audio is
    #[serde(default)]
    pub meeting_folder: PathBuf,
}

impl Continues {
    /// What a part's `metadata.json` says about it
    pub fn from_metadata(m: &Metadata) -> Option<Continues> {
        serde_json::from_value(m.extra.get(EXTRA_KEY)?.clone()).ok()
    }

    pub fn into_metadata(&self, m: &mut Metadata) {
        if let Ok(v) = serde_json::to_value(self) {
            m.extra.insert(EXTRA_KEY.into(), v);
        }
    }
}

type MeetingRow = (String, Option<String>, Option<String>, Option<String>, Option<String>);

impl Library {
    /// Whether `meeting_id` can be continued here, and where its new part starts; in plain words
    /// why not
    pub async fn continue_prepare(&self, meeting_id: &str) -> Result<std::result::Result<Continues, String>> {
        let pool = self.writer().await?;
        let row: Option<MeetingRow> = sqlx::query_as(
            "SELECT title, folder_path, mode, origin_device, audio_state FROM meetings WHERE id = ? AND delete_requested_at IS NULL",
        )
        .bind(meeting_id)
        .fetch_optional(pool)
        .await?;
        let Some((title, folder, mode, origin, audio_state)) = row else {
            return Ok(Err("This meeting is not in the library any more.".into()));
        };
        if origin.is_some_and(|o| !o.is_empty()) {
            return Ok(Err(
                "This meeting was recorded on another device, so more can only be recorded there.".into(),
            ));
        }
        let Some(folder) = folder.filter(|f| !f.trim().is_empty()).map(PathBuf::from) else {
            return Ok(Err("Only a meeting recorded on this computer can be continued.".into()));
        };
        if !folder.is_dir() {
            return Ok(Err(
                "This meeting's folder is not there (its drive may not be attached), so more cannot be recorded into it.".into(),
            ));
        }
        let transcript_only = mode.as_deref() == Some(super::options::TRANSCRIPT_ONLY);
        let audio = (audio_state.as_deref() == Some("present") && !transcript_only)
            .then(|| crate::import::find_audio(&folder))
            .flatten();
        let audio_len = audio.as_deref().and_then(super::join::media_seconds);
        let (last,): (Option<f64>,) =
            sqlx::query_as("SELECT MAX(COALESCE(audio_end_time, audio_start_time)) FROM transcripts WHERE meeting_id = ?")
                .bind(meeting_id)
                .fetch_one(pool)
                .await?;
        let offset = last.unwrap_or(0.0).max(audio_len.unwrap_or(0.0)).max(0.0);
        let (part,): (i64,) = sqlx::query_as("SELECT COALESCE(MAX(part), 1) + 1 FROM meeting_parts WHERE meeting_id = ?")
            .bind(meeting_id)
            .fetch_one(pool)
            .await?;
        Ok(Ok(Continues {
            meeting_id: meeting_id.to_string(),
            title,
            part,
            offset: (offset * 100.0).round() / 100.0,
            transcript_only,
            meeting_folder: folder,
        }))
    }

    /// Notes the part as it starts: kept apart in `part_folder` until its audio is joined, and
    /// the meeting's audio deadline held meanwhile
    pub async fn continue_begin(&self, c: &Continues, part_folder: &Path, started_at: &str) -> Result<()> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at, joined, silence_before, part_folder) VALUES (?, ?, ?, ?, 0, 0, ?)",
        )
        .bind(&c.meeting_id)
        .bind(c.part)
        .bind(c.offset)
        .bind(started_at)
        .bind(part_folder.to_string_lossy().as_ref())
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE meetings SET audio_expires_at = NULL WHERE id = ?")
            .bind(&c.meeting_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Notes how the part ended: joined (its folder gone) or kept apart in its folder, whether
    /// silence stood in for deleted audio, whether the meeting's audio file is there, and its
    /// retention cleared for the sweep to stamp again from now (unless kept by hand)
    pub async fn continue_end(
        &self,
        c: &Continues,
        joined: bool,
        silence_before: bool,
        kept_apart: Option<&Path>,
        audio_there: bool,
    ) -> Result<()> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("UPDATE meeting_parts SET joined = ?, silence_before = ?, part_folder = ? WHERE meeting_id = ? AND part = ?")
            .bind(joined as i64)
            .bind(silence_before as i64)
            .bind(kept_apart.map(|p| p.to_string_lossy().into_owned()))
            .bind(&c.meeting_id)
            .bind(c.part)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE meetings SET audio_state = CASE WHEN ? THEN 'present' WHEN audio_state = 'deleted' THEN 'deleted' ELSE 'none' END,
             updated_at = ? WHERE id = ?",
        )
        .bind(audio_there)
        .bind(crate::writes::now_text())
        .bind(&c.meeting_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE meetings SET audio_retention = NULL, audio_expires_at = NULL, finalized_at = NULL
             WHERE id = ? AND COALESCE(audio_retention, '') <> 'keep'",
        )
        .bind(&c.meeting_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Writes a part's bookmarks and lost stretches into the meeting's notes after the ones
    /// already there, while the notes hold only such lines (as a recording's own notes)
    pub async fn continue_notes(&self, meeting_id: &str, marks: &[f64], losses: &[super::files::Loss]) -> Result<bool> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let existing: Option<(String,)> = sqlx::query_as("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
            .bind(meeting_id)
            .fetch_optional(&mut *tx)
            .await?;
        let existing = existing.map(|r| r.0).unwrap_or_default();
        if !super::db::only_ours(&existing) {
            return Ok(false);
        }
        let (new, _) = super::db::recording_notes(marks, losses);
        let mut lines: Vec<String> = existing
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|l| l.trim_start_matches("- ").to_string())
            .collect();
        for l in new.lines().map(|l| l.trim_start_matches("- ").to_string()) {
            if !lines.contains(&l) {
                lines.push(l);
            }
        }
        let (markdown, blocks) = super::db::notes_from_lines(&lines);
        sqlx::query(
            "INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(meeting_id) DO UPDATE SET body_blocks = excluded.body_blocks, body_markdown = excluded.body_markdown, updated_at = excluded.updated_at",
        )
        .bind(meeting_id)
        .bind(&blocks)
        .bind(&markdown)
        .bind(crate::writes::now_text())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }
}

/// How a part's audio ended up
#[derive(Debug, Clone, PartialEq)]
pub struct Finished {
    pub joined: bool,
    /// Said to the person when the part's audio could not be joined (the words are all there)
    pub notice: Option<String>,
}

pub const KEPT_APART: &str =
    "The new part's audio could not be joined to the meeting's, so it is kept in its own folder. The transcript is complete.";

/// Joins a finished part's audio onto the meeting's and notes the outcome. The part's folder is
/// removed only once its audio is in the meeting's file (or it had none); otherwise it stays, and
/// the meeting says where.
pub async fn finish(library: &Library, c: &Continues, part_folder: &Path, ffmpeg: Option<&Path>) -> Result<Finished> {
    let part_audio = super::join::joined_file(part_folder);
    let earlier = crate::import::find_audio(&c.meeting_folder);
    let (state,): (Option<String>,) = sqlx::query_as("SELECT audio_state FROM meetings WHERE id = ?")
        .bind(&c.meeting_id)
        .fetch_one(library.writer().await?)
        .await?;
    let earlier = earlier.filter(|_| state.as_deref() == Some("present"));
    let outcome = match (&part_audio, c.transcript_only) {
        (Some(part), false) => {
            let (folder, part, earlier, ffmpeg) = (
                c.meeting_folder.clone(),
                part.clone(),
                earlier.clone(),
                ffmpeg.map(Path::to_path_buf),
            );
            let offset = c.offset;
            tokio::task::spawn_blocking(move || join_part(&folder, earlier.as_deref(), offset, &part, ffmpeg.as_deref()))
                .await
                .map_err(|e| anyhow!("{e}"))
                .and_then(|r| r)
                .map(Some)
        }
        // Transcript only, or nothing recorded: no audio to join
        _ => Ok(None),
    };
    let finished = match outcome {
        Ok(silence_before) => {
            let audio_there = crate::import::find_audio(&c.meeting_folder).is_some();
            library
                .continue_end(c, true, silence_before.unwrap_or(false), None, audio_there)
                .await?;
            // Joined and noted: the part's folder goes
            if let Err(e) = std::fs::remove_dir_all(part_folder) {
                eprintln!("recording: a joined part's folder stayed: {e}");
            }
            Finished {
                joined: true,
                notice: None,
            }
        }
        Err(e) => {
            eprintln!("recording: a part's audio was not joined: {e:#}");
            let audio_there = earlier.is_some();
            library.continue_end(c, false, false, Some(part_folder), audio_there).await?;
            Finished {
                joined: false,
                notice: Some(KEPT_APART.into()),
            }
        }
    };
    Ok(finished)
}

/// Joins the meeting's audio (when kept), silence up to `offset`, and the part's audio into the
/// meeting's `audio.mp4`, checked for length before it replaces the earlier file. True when
/// silence stood in for earlier audio already deleted.
pub fn join_part(folder: &Path, earlier: Option<&Path>, offset: f64, part: &Path, ffmpeg: Option<&Path>) -> Result<bool> {
    let ffmpeg = ffmpeg.ok_or_else(|| anyhow!("FFmpeg is needed to join a part"))?;
    let earlier_len = match earlier {
        Some(e) => Some(super::join::media_seconds(e).ok_or_else(|| anyhow!("the meeting's audio could not be read"))?),
        None => None,
    };
    let part_len = super::join::media_seconds(part).ok_or_else(|| anyhow!("the part's audio could not be read"))?;
    let silence = (offset - earlier_len.unwrap_or(0.0)).max(0.0);
    let silence_before = earlier.is_none() && offset > 0.0;
    let target = folder.join(super::join::AUDIO_FILE);
    if earlier.is_none() && target.exists() {
        bail!("an audio file is in the meeting's folder though its audio is marked gone");
    }
    let temp = folder.join(".joining-part.mp4");
    let _ = std::fs::remove_file(&temp);
    let rate = super::mixer::MIX_RATE.to_string();
    let mut args: Vec<OsString> = Vec::new();
    let mut inputs = 0;
    let mut filter = String::new();
    let arg = |a: &mut Vec<OsString>, words: &[&str]| a.extend(words.iter().map(OsString::from));
    if let Some(e) = earlier {
        arg(&mut args, &["-i"]);
        args.push(e.as_os_str().to_owned());
        inputs += 1;
    }
    if silence > 0.005 {
        arg(
            &mut args,
            &[
                "-f",
                "lavfi",
                "-t",
                &format!("{silence:.3}"),
                "-i",
                &format!("anullsrc=r={rate}:cl=mono"),
            ],
        );
        inputs += 1;
    }
    arg(&mut args, &["-i"]);
    args.push(part.as_os_str().to_owned());
    inputs += 1;
    for i in 0..inputs {
        filter.push_str(&format!(
            "[{i}:a]aresample={rate},aformat=sample_fmts=fltp:channel_layouts=mono[a{i}];"
        ));
    }
    for i in 0..inputs {
        filter.push_str(&format!("[a{i}]"));
    }
    filter.push_str(&format!("concat=n={inputs}:v=0:a=1[out]"));
    arg(
        &mut args,
        &[
            "-filter_complex",
            &filter,
            "-map",
            "[out]",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-ar",
            &rate,
            "-ac",
            "1",
        ],
    );
    arg(&mut args, &["-movflags", "+faststart", "-f", "mp4", "-y"]);
    args.push(temp.clone().into_os_string());
    let mut cmd = std::process::Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let ok = cmd.status().context("run FFmpeg")?.success();
    let expected = earlier_len.unwrap_or(0.0) + silence + part_len;
    let found = super::join::media_seconds(&temp);
    if !ok || found.is_none_or(|f| (f - expected).abs() > 1.0 + expected * 0.01) {
        let _ = std::fs::remove_file(&temp);
        bail!("the joined audio holds {found:?} s of the {expected:.2} s expected; nothing was replaced");
    }
    super::files::make_private(&temp)?;
    std::fs::rename(&temp, &target).context("put the joined audio in place")?;
    // An earlier file by another name is in the joined one now
    if let Some(e) = earlier.filter(|e| *e != target) {
        let _ = std::fs::remove_file(e);
    }
    Ok(silence_before)
}

/// Starts a part: the folder name says which meeting it continues
pub fn part_title(c: &Continues) -> String {
    format!("{} (part {})", c.title, c.part)
}

#[cfg(test)]
#[path = "continuing_tests.rs"]
mod tests;
