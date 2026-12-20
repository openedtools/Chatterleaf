//! Continue recording (the owner's request, 2026-12-01): a new part recorded onto a finished
//! meeting. Its lines follow the earlier ones on the same timeline, a divider marks where it
//! starts, its audio is joined to the meeting's own audio file (with silence standing in for
//! earlier audio already deleted, so times and audio stay in step), and the audio's state and
//! deadline are worked out again from the latest stop. A transcript-only meeting stays
//! transcript only. Recording happens as usual; only the save is different.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Runtime};

use crate::api::TranscriptSegment;

/// The recording being started is transcript only, whatever Settings says: a transcript-only
/// meeting is being continued. Set by the start command for the length of that call only, so it
/// can never reach a later recording.
static NEXT_TRANSCRIPT_ONLY: AtomicBool = AtomicBool::new(false);

pub fn take_next_transcript_only() -> bool {
    NEXT_TRANSCRIPT_ONLY.swap(false, Ordering::SeqCst)
}

/// Whether the recording being started is forced to transcript only, without using it up.
pub fn next_transcript_only() -> bool {
    NEXT_TRANSCRIPT_ONLY.load(Ordering::SeqCst)
}

/// Held by the start command: sets the override when asked, and clears it when the command ends,
/// however it ends.
pub struct ForceTranscriptOnly;

impl ForceTranscriptOnly {
    pub fn set(on: bool) -> Self {
        NEXT_TRANSCRIPT_ONLY.store(on, Ordering::SeqCst);
        ForceTranscriptOnly
    }
}

impl Drop for ForceTranscriptOnly {
    fn drop(&mut self) {
        NEXT_TRANSCRIPT_ONLY.store(false, Ordering::SeqCst);
    }
}

/// Retranscription replaces every line from the audio file, so it is refused for a continued
/// meeting, whose file may not hold every part (silence, or a part kept apart).
pub async fn refuse_retranscription(pool: &SqlitePool, meeting_id: &str) -> Result<(), String> {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_parts WHERE meeting_id = ?")
        .bind(meeting_id)
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    if n > 0 {
        return Err("This meeting was continued, so it cannot be retranscribed: that would replace the lines of every part from one audio file.".into());
    }
    Ok(())
}

/// Speaker detection reads voices from the audio file; it is refused when the file does not hold
/// every line's voice (silence stood in for deleted audio, or a part's audio is kept apart).
pub async fn refuse_detection(pool: &SqlitePool, meeting_id: &str) -> Result<(), String> {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_parts WHERE meeting_id = ? AND (silence_before = 1 OR joined = 0)")
        .bind(meeting_id)
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    if n > 0 {
        return Err("Part of this continued meeting's audio is no longer there, so speakers cannot be detected from it. Name them from the speaker labels instead.".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ContinueInfo {
    pub id: String,
    pub title: String,
    pub kind: Option<String>,
    pub transcript_only: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MeetingPart {
    pub part: i64,
    /// Seconds from the start of the meeting's transcript and audio
    pub offset_s: f64,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct ContinueSaved {
    pub meeting_id: String,
    pub part: i64,
    pub offset_s: f64,
    /// Said to the person when something did not go to plan (the transcript is always saved)
    pub notice: Option<String>,
}

/// A meeting that can be continued: recorded on this computer.
pub async fn info(pool: &SqlitePool, meeting_id: &str) -> Result<ContinueInfo, String> {
    let row: Option<(String, Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT title, folder_path, mode, kind FROM meetings WHERE id = ?")
            .bind(meeting_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
    let Some((title, folder, mode, kind)) = row else { return Err("The meeting was not found.".into()) };
    if folder.is_none() {
        return Err("Only a meeting recorded on this computer can be continued.".into());
    }
    Ok(ContinueInfo { id: meeting_id.to_string(), title, kind, transcript_only: mode.as_deref() == Some("transcript_only") })
}

/// Checks `meeting_id` can be continued; the window passes `transcript_only` to the start command.
pub async fn prepare(pool: &SqlitePool, meeting_id: &str) -> Result<ContinueInfo, String> {
    info(pool, meeting_id).await
}

pub async fn parts(pool: &SqlitePool, meeting_id: &str) -> Result<Vec<MeetingPart>, String> {
    let rows: Vec<(i64, f64, String)> =
        sqlx::query_as("SELECT part, offset_s, started_at FROM meeting_parts WHERE meeting_id = ? ORDER BY part")
            .bind(meeting_id)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(|(part, offset_s, started_at)| MeetingPart { part, offset_s, started_at }).collect())
}

/// The most recent meeting recorded on this computer, for "Continue" on Home.
pub async fn latest(pool: &SqlitePool) -> Result<Option<ContinueInfo>, String> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT m.id FROM meetings m
         WHERE m.folder_path IS NOT NULL AND EXISTS (SELECT 1 FROM transcripts t WHERE t.meeting_id = m.id)
         ORDER BY COALESCE((SELECT MAX(p.started_at) FROM meeting_parts p WHERE p.meeting_id = m.id), m.created_at) DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;
    match row {
        Some((id,)) => Ok(Some(info(pool, &id).await?)),
        None => Ok(None),
    }
}

/// The length of the meeting's audio file, when it is kept and readable.
async fn audio_length(earlier_audio: Option<&Path>) -> Option<f64> {
    let path = earlier_audio?.to_path_buf();
    tokio::task::spawn_blocking(move || audio_seconds(&path)).await.ok().flatten()
}

/// Where the meeting's timeline ends: the later of its audio's end and its last line's end, so a
/// new part never starts before lines already there.
async fn timeline_end(pool: &SqlitePool, meeting_id: &str, audio_seconds: Option<f64>) -> f64 {
    let (end,): (Option<f64>,) = sqlx::query_as("SELECT MAX(COALESCE(audio_end_time, audio_start_time)) FROM transcripts WHERE meeting_id = ?")
        .bind(meeting_id)
        .fetch_one(pool)
        .await
        .unwrap_or((None,));
    end.unwrap_or(0.0).max(audio_seconds.unwrap_or(0.0)).max(0.0)
}

/// Adds the lines of a new part to the meeting, `offset_s` seconds on, and records the part.
/// One transaction: all of it or none. Returns the part's number (2 for the first continuation).
pub async fn add_lines(pool: &SqlitePool, meeting_id: &str, lines: &[TranscriptSegment], offset_s: f64, now: DateTime<Utc>) -> Result<i64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let (parts,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_parts WHERE meeting_id = ?").bind(meeting_id).fetch_one(&mut *tx).await?;
    let part = parts + 2;
    let length = lines.iter().filter_map(|l| l.audio_end_time.or(l.audio_start_time)).fold(0.0f64, f64::max);
    let started = now - Duration::milliseconds((length * 1000.0) as i64);
    sqlx::query("INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at) VALUES (?, ?, ?, ?)")
        .bind(meeting_id)
        .bind(part)
        .bind(offset_s)
        .bind(started.to_rfc3339())
        .execute(&mut *tx)
        .await?;
    for line in lines {
        sqlx::query(
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(format!("transcript-{}", uuid::Uuid::new_v4()))
        .bind(meeting_id)
        .bind(&line.text)
        .bind(&line.timestamp)
        .bind(line.audio_start_time.map(|t| t + offset_s))
        .bind(line.audio_end_time.map(|t| t + offset_s))
        .bind(line.duration)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ?").bind(now).bind(meeting_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(part)
}

/// Saves a recording made to continue `meeting_id`: its lines, its audio joined to the meeting's,
/// and the audio deadline from now. The transcript is saved first and always; trouble with the
/// audio is said in `notice` and leaves the new part's own folder in place.
pub async fn save<R: Runtime>(app: &AppHandle<R>, pool: &SqlitePool, meeting_id: &str, lines: &[TranscriptSegment], part_folder: Option<String>) -> Result<ContinueSaved, String> {
    let meeting = info(pool, meeting_id).await?;
    let folder: (Option<String>, String) = sqlx::query_as("SELECT folder_path, COALESCE(audio_state, 'none') FROM meetings WHERE id = ?")
        .bind(meeting_id)
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    let earlier_folder = PathBuf::from(folder.0.unwrap_or_default());
    let earlier_audio = (folder.1 == "present").then(|| crate::audio::retranscription::find_audio_file(&earlier_folder).ok()).flatten();
    let audio_len = audio_length(earlier_audio.as_deref()).await;
    let offset = (timeline_end(pool, meeting_id, audio_len).await * 100.0).round() / 100.0;
    let now = Utc::now();
    let part = add_lines(pool, meeting_id, lines, offset, now).await.map_err(|e| e.to_string())?;
    let roots = crate::retention::commands::roots(app).await;
    // The sweep must not delete the meeting's audio while it is being joined: its old deadline is
    // held until refinalize sets the new one
    let _ = sqlx::query("UPDATE meetings SET audio_expires_at = NULL WHERE id = ?").bind(meeting_id).execute(pool).await;

    let mut notice = None;
    let (mut joined, mut silence_before, mut kept_apart) = (true, false, None::<String>);
    if let Some(part_folder) = part_folder.map(PathBuf::from).filter(|p| p != &earlier_folder) {
        let part_audio = crate::audio::retranscription::find_audio_file(&part_folder).ok();
        let result = match (meeting.transcript_only, part_audio) {
            (false, Some(part_audio)) => {
                // With the earlier audio kept, any gap up to the last line is silence; without it,
                // silence stands in for all of it
                let (earlier, into) = (earlier_audio.clone(), earlier_folder.clone());
                let silence = match audio_len {
                    Some(len) => (offset - len).max(0.0),
                    None => offset,
                };
                silence_before = earlier.is_none() && offset > 0.0;
                tokio::task::spawn_blocking(move || join_into(&into, earlier.as_deref(), silence, &part_audio))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            }
            // Transcript only, or nothing recorded: no audio to keep
            _ => Ok(()),
        };
        match result {
            Ok(()) => {
                // The part's own folder is removed only when it is safe: inside a recordings
                // folder, no meeting's own folder, and no unmerged audio pieces left in it
                if removable_part_folder(pool, &part_folder, &roots).await {
                    let _ = std::fs::remove_dir_all(&part_folder);
                }
            }
            Err(e) => {
                log::warn!("Continue recording: the audio of meeting {} could not be joined: {}", meeting_id, crate::summary::auto_name::error_kind(&e));
                joined = false;
                kept_apart = Some(part_folder.to_string_lossy().to_string());
                notice = Some("The new part's audio could not be joined to the meeting's, so it is kept in its own folder. The transcript is complete.".to_string());
            }
        }
    }
    let _ = sqlx::query("UPDATE meeting_parts SET joined = ?, silence_before = ?, part_folder = ? WHERE meeting_id = ? AND part = ?")
        .bind(joined as i64)
        .bind(silence_before as i64)
        .bind(&kept_apart)
        .bind(meeting_id)
        .bind(part)
        .execute(pool)
        .await;
    // Soniox's speaker numbers belong to this part's own times; they are not used here
    crate::audio::transcription::soniox::clear_labels();

    match crate::retention::sweep::refinalize(pool, meeting_id, &roots, now).await {
        Ok(outcome) => {
            if let Some(why) = outcome.kept_because {
                notice = notice.or(Some(why));
            }
        }
        Err(e) => log::warn!("Continue recording: retention for meeting {} not updated: {}", meeting_id, e),
    }
    crate::markdown_export::schedule(pool, meeting_id, crate::markdown_export::CHANGE_DELAY);
    Ok(ContinueSaved { meeting_id: meeting_id.to_string(), part, offset_s: offset, notice })
}

/// A part's own folder may go once its audio is joined: it must be inside a recordings folder,
/// not any meeting's folder, and hold no audio pieces that were never merged.
async fn removable_part_folder(pool: &SqlitePool, folder: &Path, roots: &[PathBuf]) -> bool {
    let inside = roots.iter().any(|root| folder.starts_with(root) && folder != root.as_path());
    let (used,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meetings WHERE folder_path = ?")
        .bind(folder.to_string_lossy().to_string())
        .fetch_one(pool)
        .await
        .unwrap_or((1,));
    let unmerged = std::fs::read_dir(folder.join(".checkpoints")).map(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x == "mp4"))).unwrap_or(false);
    inside && used == 0 && !unmerged
}

// ===================================================================== audio

/// "Duration: 00:01:02.34" in FFmpeg's description of a file, in seconds.
pub fn parse_duration(ffmpeg_output: &str) -> Option<f64> {
    let rest = ffmpeg_output.split("Duration: ").nth(1)?;
    let stamp = rest.split(',').next()?.trim();
    let mut parts = stamp.split(':');
    let (h, m, s) = (parts.next()?.parse::<f64>().ok()?, parts.next()?.parse::<f64>().ok()?, parts.next()?.parse::<f64>().ok()?);
    Some(h * 3600.0 + m * 60.0 + s)
}

/// The first audio stream's rate and channel layout ("48000", "mono"), for matching silence and
/// joins to the meeting's own audio.
pub fn parse_format(ffmpeg_output: &str) -> Option<(u32, String)> {
    let line = ffmpeg_output.lines().find(|l| l.contains("Audio:"))?;
    let rate = line.split(" Hz").next()?.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    let layout = line.split(" Hz, ").nth(1)?.split(',').next()?.trim().to_string();
    Some((rate, if layout.is_empty() { "mono".into() } else { layout }))
}

fn ffmpeg() -> Result<std::process::Command, String> {
    let path = crate::audio::ffmpeg::find_ffmpeg_path().ok_or("FFmpeg not found")?;
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    Ok(command)
}

fn describe(file: &Path) -> Option<String> {
    let out = ffmpeg().ok()?.arg("-hide_banner").arg("-i").arg(file).output().ok()?;
    Some(String::from_utf8_lossy(&out.stderr).to_string())
}

fn audio_seconds(file: &Path) -> Option<f64> {
    describe(file).as_deref().and_then(parse_duration)
}

/// Joins the meeting's audio (if kept), then `silence_s` seconds of silence (for audio already
/// deleted, or a gap up to the last line), then the new part's, into the meeting's folder as
/// `audio.mp4`, replacing the earlier file only once the joined one is written.
fn join_into(folder: &Path, earlier: Option<&Path>, silence_s: f64, part: &Path) -> Result<(), String> {
    let (rate, layout) = earlier.or(Some(part)).and_then(describe).as_deref().and_then(parse_format).unwrap_or((48_000, "mono".into()));
    let format = format!("aformat=sample_fmts=fltp:sample_rates={rate}:channel_layouts={layout}");
    let out = folder.join("audio.joining.mp4");
    let mut command = ffmpeg()?;
    command.arg("-hide_banner").arg("-y");
    let mut inputs = 0;
    if let Some(earlier) = earlier {
        command.arg("-i").arg(earlier);
        inputs += 1;
    }
    if silence_s >= 0.05 || earlier.is_none() {
        command.args(["-f", "lavfi", "-t", &format!("{:.2}", silence_s.max(0.01)), "-i", &format!("anullsrc=r={rate}:cl={layout}")]);
        inputs += 1;
    }
    command.arg("-i").arg(part);
    inputs += 1;
    let labels: String = (0..inputs).map(|i| format!("[{i}:a]{format}[a{i}];")).collect();
    let chain: String = (0..inputs).map(|i| format!("[a{i}]")).collect();
    command
        .arg("-filter_complex")
        .arg(format!("{labels}{chain}concat=n={inputs}:v=0:a=1[out]"))
        .args(["-map", "[out]", "-c:a", "aac", "-b:a", "96k"])
        .arg(&out);
    let result = command.output().map_err(|e| e.to_string())?;
    if !result.status.success() || !out.exists() {
        let _ = std::fs::remove_file(&out);
        return Err(format!("FFmpeg join failed: {}", String::from_utf8_lossy(&result.stderr).lines().last().unwrap_or("")));
    }
    let target = folder.join("audio.mp4");
    if let Err(e) = std::fs::rename(&out, &target) {
        let _ = std::fs::remove_file(&out);
        return Err(e.to_string());
    }
    // An earlier file under another name is replaced by the joined one
    if let Some(earlier) = earlier.filter(|e| *e != target.as_path()) {
        let _ = std::fs::remove_file(earlier);
    }
    Ok(())
}

// ===================================================================== commands

#[tauri::command]
pub async fn api_continue_prepare(state: tauri::State<'_, crate::state::AppState>, meeting_id: String) -> Result<ContinueInfo, String> {
    prepare(state.db_manager.pool(), &meeting_id).await
}

#[tauri::command]
pub async fn api_continue_save<R: Runtime>(
    app: AppHandle<R>,
    state: tauri::State<'_, crate::state::AppState>,
    meeting_id: String,
    transcripts: Vec<serde_json::Value>,
    folder_path: Option<String>,
) -> Result<ContinueSaved, String> {
    let lines: Vec<TranscriptSegment> = transcripts
        .into_iter()
        .map(serde_json::from_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Invalid transcript data: {e}"))?;
    save(&app, state.db_manager.pool(), &meeting_id, &lines, folder_path).await
}

#[tauri::command]
pub async fn api_meeting_parts(state: tauri::State<'_, crate::state::AppState>, meeting_id: String) -> Result<Vec<MeetingPart>, String> {
    parts(state.db_manager.pool(), &meeting_id).await
}

#[tauri::command]
pub async fn api_latest_recorded_meeting(state: tauri::State<'_, crate::state::AppState>) -> Result<Option<ContinueInfo>, String> {
    latest(state.db_manager.pool()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    #[test]
    fn ffmpeg_descriptions_are_read() {
        let out = "Input #0, mov,mp4, from 'audio.mp4':\n  Duration: 00:01:02.34, start: 0.000000, bitrate: 66 kb/s\n  Stream #0:0[0x1](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, mono, fltp, 64 kb/s";
        assert_eq!(parse_duration(out), Some(62.34));
        assert_eq!(parse_format(out), Some((48_000, "mono".to_string())));
        let stereo = "  Stream #0:0: Audio: aac (LC), 44100 Hz, stereo, fltp";
        assert_eq!(parse_format(stereo), Some((44_100, "stereo".to_string())));
        assert_eq!(parse_duration("no file"), None);
        assert_eq!(parse_duration("  Duration: 01:00:00.50, start"), Some(3600.5));
    }

    #[test]
    fn the_transcript_only_override_lasts_only_for_the_start_command() {
        {
            let _held = ForceTranscriptOnly::set(true);
            assert!(take_next_transcript_only());
            assert!(!take_next_transcript_only(), "used once");
        }
        {
            // A start that fails before reading it: the override still ends with the command
            let _held = ForceTranscriptOnly::set(true);
        }
        assert!(!take_next_transcript_only(), "a later recording is never transcript only by mistake");
    }

    #[test]
    fn looking_at_the_override_does_not_use_it_up() {
        let _held = ForceTranscriptOnly::set(true);
        // The speech model check looks first (owner report 2026-12-19); the start still sees it
        assert!(next_transcript_only());
        assert!(!crate::audio::recording_preferences::will_save_audio(Some(&Default::default())));
        assert!(take_next_transcript_only(), "still there for the start");
    }

    async fn pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path, mode, kind) VALUES ('m1', 'Thoughts on the pond', '2026-12-01T09:00:00Z', '2026-12-01T09:00:00Z', '/rec/thoughts', 'audio', 'thoughts')")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('notes', 'Notes only', '2026-12-01T08:00:00Z', '2026-12-01T08:00:00Z')")
            .execute(&pool).await.unwrap();
        for (i, (start, text)) in [(0.5, "The benches first."), (40.0, "Then the tap.")].iter().enumerate() {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time) VALUES (?, 'm1', ?, '09:00', ?, ?)")
                .bind(format!("t{i}")).bind(text).bind(start).bind(start + 4.0).execute(&pool).await.unwrap();
        }
        pool
    }

    fn line(text: &str, start: f64) -> TranscriptSegment {
        TranscriptSegment { id: String::new(), text: text.into(), timestamp: "10:00".into(), audio_start_time: Some(start), audio_end_time: Some(start + 3.0), duration: Some(3.0) }
    }

    #[tokio::test]
    async fn a_new_part_follows_the_earlier_lines_on_one_timeline() {
        let pool = pool().await;
        let end = timeline_end(&pool, "m1", None).await;
        assert_eq!(timeline_end(&pool, "m1", Some(30.0)).await, 44.0, "never before a line already there");
        assert_eq!(timeline_end(&pool, "m1", Some(50.0)).await, 50.0, "the end of the audio when it is later");
        assert_eq!(end, 44.0, "without audio, the end of the last line");
        let now = Utc::now();
        let part = add_lines(&pool, "m1", &[line("And the shed keys.", 0.4), line("That is all.", 6.0)], end, now).await.unwrap();
        assert_eq!(part, 2);
        let times: Vec<(String, f64)> = sqlx::query_as("SELECT transcript, audio_start_time FROM transcripts WHERE meeting_id = 'm1' ORDER BY audio_start_time")
            .fetch_all(&pool).await.unwrap();
        assert_eq!(times.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), vec!["The benches first.", "Then the tap.", "And the shed keys.", "That is all."]);
        assert!((times[2].1 - 44.4).abs() < 1e-9 && (times[3].1 - 50.0).abs() < 1e-9);
        let parts = parts(&pool, "m1").await.unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!((parts[0].part, parts[0].offset_s), (2, 44.0));
        let started = DateTime::parse_from_rfc3339(&parts[0].started_at).unwrap();
        assert!((now - started.with_timezone(&Utc)).num_seconds() >= 8, "it started when the part's recording began");
        // A second continuation is part 3, after the first
        assert_eq!(add_lines(&pool, "m1", &[line("One more.", 0.0)], timeline_end(&pool, "m1", None).await, now).await.unwrap(), 3);
        assert_eq!(parts_offset(&pool).await, vec![44.0, 53.0]);
    }

    async fn parts_offset(pool: &SqlitePool) -> Vec<f64> {
        parts(pool, "m1").await.unwrap().into_iter().map(|p| p.offset_s).collect()
    }

    #[tokio::test]
    async fn only_a_meeting_recorded_here_can_be_continued() {
        let pool = pool().await;
        let info = prepare(&pool, "m1").await.unwrap();
        assert_eq!(info.kind.as_deref(), Some("thoughts"));
        assert!(!info.transcript_only);
        assert!(prepare(&pool, "notes").await.is_err(), "a notes-only meeting has no recording to continue");
        assert!(prepare(&pool, "gone").await.is_err());
        sqlx::query("UPDATE meetings SET mode = 'transcript_only' WHERE id = 'm1'").execute(&pool).await.unwrap();
        assert!(prepare(&pool, "m1").await.unwrap().transcript_only);
        assert!(!take_next_transcript_only(), "preparing alone never changes a recording");
        assert_eq!(latest(&pool).await.unwrap().map(|m| m.id), Some("m1".to_string()));
    }

    #[tokio::test]
    async fn a_continued_meeting_is_never_retranscribed_and_detection_needs_all_its_audio() {
        let pool = pool().await;
        assert!(refuse_retranscription(&pool, "m1").await.is_ok());
        let part = add_lines(&pool, "m1", &[line("x", 0.0)], 44.0, Utc::now()).await.unwrap();
        assert!(refuse_retranscription(&pool, "m1").await.is_err(), "it would replace every part's lines");
        assert!(refuse_detection(&pool, "m1").await.is_ok(), "joined audio holds every voice");
        sqlx::query("UPDATE meeting_parts SET silence_before = 1 WHERE meeting_id = 'm1' AND part = ?").bind(part).execute(&pool).await.unwrap();
        assert!(refuse_detection(&pool, "m1").await.is_err());
    }

    #[tokio::test]
    async fn parts_go_with_their_meeting() {
        let pool = pool().await;
        add_lines(&pool, "m1", &[line("x", 0.0)], 44.0, Utc::now()).await.unwrap();
        sqlx::query("DELETE FROM meetings WHERE id = 'm1'").execute(&pool).await.unwrap();
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_parts").fetch_one(&pool).await.unwrap();
        assert_eq!(n, 0);
    }

    /// The real join with the bundled FFmpeg, when it is on this computer: earlier audio and a new
    /// part become one file as long as both; with the earlier audio gone, silence stands in.
    #[test]
    fn audio_is_joined_and_silence_stands_in() {
        let Ok(mut gen) = ffmpeg() else { return };
        let dir = std::env::temp_dir().join(format!("quire-join-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let tone = |name: &str, seconds: u32| {
            let path = dir.join(name);
            let ok = ffmpeg().unwrap().args(["-hide_banner", "-y", "-f", "lavfi", "-t", &seconds.to_string(), "-i", "sine=frequency=440:sample_rate=48000", "-ac", "1", "-c:a", "aac"]).arg(&path).output().unwrap().status.success();
            assert!(ok);
            path
        };
        let _ = gen.arg("-version").output();
        let earlier = tone("audio.mp4", 3);
        let part = tone("part.mp4", 2);
        join_into(&dir, Some(&earlier), 0.0, &part).unwrap();
        let joined = audio_seconds(&dir.join("audio.mp4")).unwrap();
        assert!((joined - 5.0).abs() < 0.2, "joined is {joined} s");
        std::fs::remove_file(dir.join("audio.mp4")).unwrap();
        join_into(&dir, None, 4.0, &part).unwrap();
        let with_silence = audio_seconds(&dir.join("audio.mp4")).unwrap();
        assert!((with_silence - 6.0).abs() < 0.2, "silence and part is {with_silence} s");
        // Earlier audio, a gap of silence up to the last line, then the part
        let earlier = tone("e.mp4", 3);
        join_into(&dir, Some(&earlier), 1.5, &part).unwrap();
        let with_gap = audio_seconds(&dir.join("audio.mp4")).unwrap();
        assert!((with_gap - 6.5).abs() < 0.25, "earlier, gap and part is {with_gap} s");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
