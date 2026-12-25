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
//! The meeting's retention stamp is cleared when the part starts (so the sweep never deletes audio
//! being joined, and nothing is left held for ever) and set again by the sweep as for any new
//! recording once the part is done, joined or kept apart; a meeting kept by hand stays kept. The
//! part's folder says "recording" until its audio is joined and the meeting's row updated, so a
//! crash anywhere on the way is finished at the next start, and a join already done is not done
//! twice.
//!
//! The part follows the meeting: one that keeps audio gets the part's audio (whatever the
//! transcript-only choice), and a transcript-only meeting stays transcript only. Written only in
//! the earlier app's columns.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::files::{Loss, LossKind, Metadata};
use crate::library::Library;

/// A part's folder that is not done: still recording, or stopped before its audio was joined
pub fn unfinished_part(folder: &Path) -> bool {
    folder.is_dir()
        && (super::session::is_live(folder) || Metadata::read(folder).is_none_or(|m| m.status == super::files::STATUS_RECORDING))
}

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

/// Parity: the recording Home offers to record more onto
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Latest {
    pub id: String,
    pub title: String,
}

impl Library {
    /// Parity: the most recent recording made on this computer (the last one started, or continued),
    /// when more can be recorded onto it. Only that one is looked at: an older meeting is
    /// never offered in its place, since the person would not expect it.
    pub async fn latest_recording(&self) -> Result<Option<Latest>> {
        let row: Option<(String, String, String)> = sqlx::query_as(
            "SELECT m.id, m.title, m.folder_path FROM meetings m
             WHERE m.delete_requested_at IS NULL AND COALESCE(m.origin_device, '') = '' AND TRIM(COALESCE(m.folder_path, '')) <> ''
             ORDER BY MAX(julianday(m.created_at),
                          COALESCE((SELECT MAX(julianday(p.started_at)) FROM meeting_parts p WHERE p.meeting_id = m.id), 0)) DESC
             LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row
            .filter(|(_, _, folder)| Path::new(folder).is_dir())
            .map(|(id, title, _)| Latest { id, title }))
    }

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
        // The meeting's sound is put together in order: an earlier recording still waiting for that
        // goes first, or its place would already be taken by silence
        let waiting = super::session::is_live(&folder) || Metadata::read(&folder).is_some_and(|m| m.status == super::files::STATUS_RECORDING);
        if waiting || self.part_going(meeting_id).await? {
            return Ok(Err(
                "This meeting's last recording is not finished yet. Quit Chatterleaf and open it again to finish it, then record more.".into(),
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
        // Unstamped while the part records: nothing is deleted, and the sweep stamps it again as
        // usual once the part is done (a meeting kept by hand stays kept)
        sqlx::query(
            "UPDATE meetings SET audio_expires_at = NULL, audio_retention = NULL, finalized_at = NULL
             WHERE id = ? AND COALESCE(audio_retention, '') <> 'keep'",
        )
        .bind(&c.meeting_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// True while a part of this meeting is still being recorded, saved or waits to be finished
    /// (its folder says it is not done): its audio must not be touched meanwhile
    pub async fn part_going(&self, meeting_id: &str) -> Result<bool> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT part_folder FROM meeting_parts WHERE meeting_id = ? AND joined = 0 AND part_folder IS NOT NULL AND part_folder <> ''",
        )
        .bind(meeting_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().any(|(f,)| unfinished_part(Path::new(f))))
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
    /// already there; once the person has typed, after their text, which stays as it is
    pub async fn continue_notes(&self, meeting_id: &str, marks: &[f64], losses: &[super::files::Loss]) -> Result<bool> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let existing: Option<(String,)> = sqlx::query_as("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
            .bind(meeting_id)
            .fetch_optional(&mut *tx)
            .await?;
        let existing = existing.map(|r| r.0).unwrap_or_default();
        if !super::db::only_ours(&existing) {
            let added = crate::notes::add_lines_after(&mut tx, meeting_id, &super::db::our_lines(marks, losses)).await?;
            tx.commit().await?;
            return Ok(added);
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

/// Said when a part's audio could not be dealt with at the stop: the next start does it
pub const FINISHED_LATER: &str =
    "Every word you just recorded is in the meeting. Its sound is put together with the meeting's the next time Chatterleaf opens.";

pub const KEPT_APART: &str = "Every word you just recorded is in the meeting. Its sound stays in a folder of its own beside the meeting, because the two recordings could not be put into one file.";

/// Finishes a stopped part and only then marks its folder done (when the folder stays, kept apart).
/// Until this returns the folder says "recording", so a crash or an error on the way is finished
/// at the next start.
pub async fn finish_and_mark(
    library: &Library,
    c: &Continues,
    part_folder: &Path,
    ffmpeg: Option<&Path>,
    metadata: &mut Metadata,
) -> Result<Finished> {
    let f = finish(library, c, part_folder, ffmpeg).await?;
    if part_folder.is_dir() {
        metadata.status = super::files::STATUS_COMPLETED.into();
        metadata.write(part_folder)?;
    }
    Ok(f)
}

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
    // A later part is in the meeting's sound already, with silence where this one belongs
    let (overtaken,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_parts WHERE meeting_id = ? AND part > ? AND joined = 1")
        .bind(&c.meeting_id)
        .bind(c.part)
        .fetch_one(library.writer().await?)
        .await?;
    let outcome = match (&part_audio, c.transcript_only) {
        (Some(_), false) if overtaken > 0 => Err(anyhow!("a later part was joined first")),
        // Joined already (a stop cut off after the joined file was put in place)
        (Some(part), false) if earlier.as_deref().is_some_and(|e| already_in(e, c.offset, part)) => Ok(Some(false)),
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
        // A meeting that keeps audio, and a part with none: kept apart, never marked joined
        (None, false) => Err(anyhow!("the part has no audio file")),
        // Transcript only: no audio to join
        (_, true) => Ok(None),
    };
    let finished = match outcome {
        Ok(silence_before) => {
            let audio_there = crate::import::find_audio(&c.meeting_folder).is_some();
            // Before the part's folder goes, and what it noted with it
            if silence_before.is_some() {
                carry_untranscribed(c, part_folder)?;
            }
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

/// Notes the part's speech not transcribed in the meeting's own folder, at its place in the joined
/// audio, so that audio is kept and the words are tried again
fn carry_untranscribed(c: &Continues, part_folder: &Path) -> Result<()> {
    let Some(part) = Metadata::read(part_folder).filter(Metadata::untranscribed) else {
        return Ok(());
    };
    let Some(mut whole) = Metadata::read(&c.meeting_folder) else {
        eprintln!("recording: a part's speech not transcribed could not be noted in the meeting's folder");
        return Ok(());
    };
    for l in part.losses.into_iter().filter(|l| l.kind == LossKind::Untranscribed) {
        let l = Loss { at: l.at + c.offset, ..l };
        // Once, when a stop cut off here is finished at the next start
        if !whole.losses.iter().any(|w| w.kind == l.kind && (w.at - l.at).abs() < 0.01) {
            whole.losses.push(l);
        }
    }
    whole.forget_tries();
    whole.write(&c.meeting_folder)
}

/// How far a joined file's length may be from the sum of its pieces: a few encoder frames for each
fn slack(inputs: usize) -> f64 {
    inputs as f64 * 4.0 * 1024.0 / super::mixer::MIX_RATE as f64
}

/// The meeting's audio already holds the part (it reaches past the part's start by the part's
/// length)
fn already_in(earlier: &Path, offset: f64, part: &Path) -> bool {
    match (super::join::media_seconds(earlier), super::join::media_seconds(part)) {
        (Some(e), Some(p)) => p > slack(3) && e >= offset + p - slack(3),
        _ => false,
    }
}

/// Makes a written file and its place in the folder last through a power cut
fn sync_into_place(temp: &Path, target: &Path) -> Result<()> {
    std::fs::File::open(temp)
        .and_then(|f| f.sync_all())
        .context("write the joined audio to the disk")?;
    std::fs::rename(temp, target).context("put the joined audio in place")?;
    #[cfg(unix)]
    if let Some(dir) = target.parent() {
        std::fs::File::open(dir)
            .and_then(|d| d.sync_all())
            .context("note the joined audio in its folder")?;
    }
    Ok(())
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
    // A damaged file stops FFmpeg rather than being joined short
    if let Some(e) = earlier {
        arg(&mut args, &["-err_detect", "explode", "-i"]);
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
    arg(&mut args, &["-err_detect", "explode", "-i"]);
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
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-xerror"])
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let run = cmd.output().context("run FFmpeg")?;
    // Any error FFmpeg reports (it is told to say only errors) fails the join
    let complained = !String::from_utf8_lossy(&run.stderr).trim().is_empty();
    let expected = earlier_len.unwrap_or(0.0) + silence + part_len;
    let found = super::join::media_seconds(&temp);
    if !run.status.success() || complained || found.is_none_or(|f| (f - expected).abs() > slack(inputs)) {
        let _ = std::fs::remove_file(&temp);
        bail!(
            "the joined audio holds {found:?} s of the {expected:.3} s expected (FFmpeg {}{}); nothing was replaced",
            run.status,
            if complained { ", with errors" } else { "" }
        );
    }
    super::files::make_private(&temp)?;
    sync_into_place(&temp, &target)?;
    // An earlier file by another name is in the joined one now, safely on the disk
    if let Some(e) = earlier.filter(|e| *e != target) {
        let _ = std::fs::remove_file(e);
    }
    Ok(silence_before)
}

/// Starts a part: the folder name says which meeting it continues
pub fn part_title(c: &Continues) -> String {
    format!("{} (part {})", c.title, c.part)
}

/// Parity: the recording Home offers to record more onto, when there is one
#[tauri::command]
pub async fn latest_recording(state: tauri::State<'_, crate::State>) -> std::result::Result<Option<Latest>, String> {
    let library = state.0.as_ref().map_err(Clone::clone)?.clone();
    library.latest_recording().await.map_err(|e| {
        eprintln!("recording: the latest recording could not be read: {e:#}");
        "The latest recording could not be read.".to_string()
    })
}

#[cfg(test)]
#[path = "continuing_tests.rs"]
mod tests;
