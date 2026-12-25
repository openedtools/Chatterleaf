use std::path::Path;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};

use super::*;
use crate::recording::db::tests::{raw, sample_library};
use crate::recording::files::{SegmentFile, TranscriptFile, STATUS_RECORDING};
use crate::recording::join::{self, tests::ffmpeg_for_tests};
use crate::recording::session::{self, Feed, Plan, RecEvent, Session, Source, Stopped};
use crate::recording::tests::{counting, open, plan, recovery, talk};

/// Records a little speech with `p`, bookmarking once, and stops
fn record(library: Arc<Library>, p: Plan) -> (Stopped, PathBuf) {
    let events = Arc::new(Mutex::new(Vec::<RecEvent>::new()));
    let seen = events.clone();
    let (tx, rx) = sync_channel::<Feed>(session::FEED_SLOTS);
    let session = Session::start(
        p,
        library,
        tokio::runtime::Handle::current(),
        counting(),
        Arc::new(move |e| seen.lock().unwrap().push(e)),
        (tx.clone(), rx),
    )
    .unwrap();
    let folder = session.folder.clone();
    talk(&tx, Source::Microphone, &[(0.5, false), (3.0, true), (1.0, false)]);
    session.bookmark().unwrap();
    talk(&tx, Source::Microphone, &[(2.0, true), (1.0, false)]);
    (session.stop(), folder)
}

async fn starts(path: &Path, id: &str) -> Vec<f64> {
    let rows: Vec<(f64,)> = sqlx::query_as("SELECT audio_start_time FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time")
        .bind(id)
        .fetch_all(&raw(path).await)
        .await
        .unwrap();
    rows.into_iter().map(|r| r.0).collect()
}

async fn part_row(path: &Path, id: &str) -> (i64, f64, i64, i64, Option<String>) {
    sqlx::query_as("SELECT part, offset_s, joined, silence_before, part_folder FROM meeting_parts WHERE meeting_id = ?")
        .bind(id)
        .fetch_one(&raw(path).await)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn more_recorded_into_a_meeting_follows_on_and_its_audio_is_joined() {
    let Some(ffmpeg) = ffmpeg_for_tests() else { return };
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let (lib, r) = (library.clone(), root.clone());
    let (first, folder) = tokio::task::spawn_blocking(move || record(lib, plan(&r, false))).await.unwrap();
    assert!(first.problem.is_none(), "{:?}", first.problem);
    let before = starts(&path, &first.meeting_id).await;
    assert_eq!(before.len(), 2);
    let first_len = join::media_seconds(&folder.join(join::AUDIO_FILE)).unwrap();
    // A deadline from the first stop, which the new part works out again
    sqlx::query("UPDATE meetings SET audio_retention = '30d', audio_expires_at = '2027-01-01T00:00:00Z' WHERE id = ?")
        .bind(&first.meeting_id)
        .execute(&raw(&path).await)
        .await
        .unwrap();

    let c = library.continue_prepare(&first.meeting_id).await.unwrap().unwrap();
    assert_eq!(c.part, 2);
    assert!((c.offset - first_len).abs() < 0.02, "{} against {first_len}", c.offset);
    let mut p = plan(&root, false);
    p.ffmpeg = Some(ffmpeg);
    p.continues = Some(c.clone());
    let lib = library.clone();
    let (second, part_folder) = tokio::task::spawn_blocking(move || record(lib, p)).await.unwrap();
    assert!(second.problem.is_none(), "{:?}", second.problem);
    assert_eq!(second.meeting_id, first.meeting_id, "the same meeting");
    assert_eq!(Path::new(&second.folder), folder);

    let after = starts(&path, &first.meeting_id).await;
    assert_eq!(after.len(), 4);
    assert_eq!(&after[..2], &before[..]);
    assert!(after[2] >= c.offset && after[2] < c.offset + 1.0, "{after:?}");
    let (part, offset, joined, silence, kept) = part_row(&path, &first.meeting_id).await;
    assert_eq!((part, joined, silence, kept), (2, 1, 0, None));
    assert!((offset - c.offset).abs() < 1e-9);
    assert!(!part_folder.exists(), "the part's folder goes once joined");
    let joined_len = join::media_seconds(&folder.join(join::AUDIO_FILE)).unwrap();
    assert!((joined_len - (first_len + 7.5)).abs() < 0.3, "{joined_len}");
    // Both bookmarks, the second on the meeting's timeline
    let notes = library.meeting(&first.meeting_id).await.unwrap().unwrap().notes_markdown.unwrap();
    let marks: Vec<&str> = notes.lines().collect();
    assert_eq!(marks.len(), 2, "{notes}");
    assert_eq!(marks[1], format!("- Bookmark at 0:{:02}", (c.offset + 4.5).floor() as u64));
    // The deadline is worked out again from this stop
    let (retention, expires, state): (Option<String>, Option<String>, String) =
        sqlx::query_as("SELECT audio_retention, CAST(audio_expires_at AS TEXT), audio_state FROM meetings WHERE id = ?")
            .bind(&first.meeting_id)
            .fetch_one(&raw(&path).await)
            .await
            .unwrap();
    assert_eq!((retention, expires, state.as_str()), (None, None, "present"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_whose_audio_cannot_be_joined_is_kept_apart_with_every_word() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let (lib, r) = (library.clone(), root.clone());
    let (first, _) = tokio::task::spawn_blocking(move || record(lib, plan(&r, false))).await.unwrap();
    let c = library.continue_prepare(&first.meeting_id).await.unwrap().unwrap();
    let mut p = plan(&root, false);
    // No FFmpeg: the part's audio is kept as WAV, and cannot be joined
    p.ffmpeg = None;
    p.continues = Some(c);
    let lib = library.clone();
    let (second, part_folder) = tokio::task::spawn_blocking(move || record(lib, p)).await.unwrap();
    assert_eq!(second.problem.as_deref(), Some(KEPT_APART));
    assert_eq!(starts(&path, &first.meeting_id).await.len(), 4);
    let (_, _, joined, _, kept) = part_row(&path, &first.meeting_id).await;
    assert_eq!(joined, 0);
    assert_eq!(kept.map(PathBuf::from), Some(part_folder.clone()));
    assert!(
        part_folder.join(join::WAV_AUDIO_FILE).is_file(),
        "the part's audio stays in its folder"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transcript_only_meeting_stays_transcript_only() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let (lib, r) = (library.clone(), root.clone());
    let mut p = plan(&r, false);
    p.keep_audio = false;
    let (first, folder) = tokio::task::spawn_blocking(move || record(lib, p)).await.unwrap();
    let c = library.continue_prepare(&first.meeting_id).await.unwrap().unwrap();
    assert!(c.transcript_only);
    let mut p = plan(&root, false);
    p.keep_audio = false;
    p.continues = Some(c);
    let lib = library.clone();
    let (second, part_folder) = tokio::task::spawn_blocking(move || record(lib, p)).await.unwrap();
    assert!(second.problem.is_none(), "{:?}", second.problem);
    assert_eq!(starts(&path, &first.meeting_id).await.len(), 4);
    let (_, _, joined, _, kept) = part_row(&path, &first.meeting_id).await;
    assert_eq!((joined, kept), (1, None));
    assert!(!part_folder.exists());
    assert!(crate::import::find_audio(&folder).is_none(), "still no audio");
}

#[tokio::test]
async fn a_meeting_from_elsewhere_or_without_its_folder_is_not_continued() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let pool = raw(&path).await;
    let id = "meeting-pond-committee";
    let said = |r: std::result::Result<Continues, String>| r.unwrap_err();
    sqlx::query("UPDATE meetings SET folder_path = NULL WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(said(library.continue_prepare(id).await.unwrap()).contains("recorded on this computer"));
    sqlx::query("UPDATE meetings SET folder_path = ? WHERE id = ?")
        .bind(dir.path().join("gone").to_string_lossy().as_ref())
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(said(library.continue_prepare(id).await.unwrap()).contains("folder is not there"));
    sqlx::query("UPDATE meetings SET origin_device = 'device-b' WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(said(library.continue_prepare(id).await.unwrap()).contains("another device"));
    assert!(said(library.continue_prepare("meeting-none").await.unwrap()).contains("not in the library"));
}

#[test]
fn deleted_earlier_audio_is_stood_in_for_by_silence() {
    let Some(ffmpeg) = ffmpeg_for_tests() else { return };
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("part.wav");
    let made = std::process::Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:duration=2",
            "-ac",
            "1",
            "-y",
        ])
        .arg(&part)
        .status()
        .unwrap();
    assert!(made.success());
    let meeting = dir.path().join("meeting");
    std::fs::create_dir(&meeting).unwrap();
    assert!(join_part(&meeting, None, 5.0, &part, Some(&ffmpeg)).unwrap(), "silence stood in");
    let len = join::media_seconds(&meeting.join(join::AUDIO_FILE)).unwrap();
    assert!((len - 7.0).abs() < 0.2, "{len}");
    // Joined again onto that file: nothing but the new file is left, and it is longer
    assert!(!join_part(&meeting, Some(&meeting.join(join::AUDIO_FILE)), 7.5, &part, Some(&ffmpeg)).unwrap());
    let len = join::media_seconds(&meeting.join(join::AUDIO_FILE)).unwrap();
    assert!((len - 9.5).abs() < 0.3, "{len}");
    let names: Vec<String> = std::fs::read_dir(&meeting)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec![join::AUDIO_FILE.to_string()]);
}

fn tone(ffmpeg: &Path, file: &Path, seconds: u32) {
    let made = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=220:duration={seconds}"))
        .args(["-ac", "1", "-y"])
        .arg(file)
        .status()
        .unwrap();
    assert!(made.success());
}

#[test]
fn damaged_earlier_audio_is_never_replaced_by_a_short_join() {
    let Some(ffmpeg) = ffmpeg_for_tests() else { return };
    let dir = tempfile::tempdir().unwrap();
    let meeting = dir.path().join("meeting");
    std::fs::create_dir(&meeting).unwrap();
    let earlier = meeting.join(join::AUDIO_FILE);
    let made = std::process::Command::new(&ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=220:duration=20", "-ac", "1"])
        .args(["-c:a", "aac", "-movflags", "+faststart", "-y"])
        .arg(&earlier)
        .status()
        .unwrap();
    assert!(made.success());
    // Its middle scrambled, as a failing disk might leave it: the file still opens
    let mut bytes = std::fs::read(&earlier).unwrap();
    let mid = bytes.len() / 2;
    for (i, b) in bytes[mid..mid + 4096].iter_mut().enumerate() {
        *b = (i * 151 % 251) as u8;
    }
    std::fs::write(&earlier, &bytes).unwrap();
    assert!(join::media_seconds(&earlier).is_some(), "still reads as audio");
    let damaged = std::fs::read(&earlier).unwrap();
    let part = dir.path().join("part.wav");
    tone(&ffmpeg, &part, 2);
    assert!(join_part(&meeting, Some(&earlier), 20.0, &part, Some(&ffmpeg)).is_err());
    assert_eq!(std::fs::read(&earlier).unwrap(), damaged, "the earlier audio is untouched");
    let names: Vec<String> = std::fs::read_dir(&meeting)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec![join::AUDIO_FILE.to_string()], "no half-made file left");
}

#[test]
fn a_join_already_done_is_known_and_not_done_twice() {
    let Some(ffmpeg) = ffmpeg_for_tests() else { return };
    let dir = tempfile::tempdir().unwrap();
    let meeting = dir.path().join("meeting");
    std::fs::create_dir(&meeting).unwrap();
    let earlier = meeting.join(join::AUDIO_FILE);
    tone(&ffmpeg, &earlier, 5);
    let part = dir.path().join("part.wav");
    tone(&ffmpeg, &part, 3);
    let offset = join::media_seconds(&earlier).unwrap();
    assert!(!already_in(&earlier, offset, &part));
    join_part(&meeting, Some(&earlier), offset, &part, Some(&ffmpeg)).unwrap();
    assert!(already_in(&earlier, offset, &part), "a stop cut off after this finds it done");
}

#[tokio::test]
async fn a_part_cut_off_by_a_crash_is_finished_at_the_next_start_on_the_meetings_timeline() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let id = "meeting-pond-committee";
    let meeting_folder = dir.path().join("pond");
    std::fs::create_dir_all(&meeting_folder).unwrap();
    sqlx::query("UPDATE meetings SET folder_path = ?, audio_state = 'none' WHERE id = ?")
        .bind(meeting_folder.to_string_lossy().as_ref())
        .bind(id)
        .execute(&raw(&path).await)
        .await
        .unwrap();
    let c = library.continue_prepare(id).await.unwrap().unwrap();
    let part_folder = dir.path().join("recordings").join("Pond committee (part 2)_2026-11-12_10-00-00");
    std::fs::create_dir_all(&part_folder).unwrap();
    library.continue_begin(&c, &part_folder, "2026-11-12T10:00:00Z").await.unwrap();
    let mut meta = Metadata {
        version: "1.0".into(),
        meeting_id: Some(id.into()),
        meeting_name: Some(c.title.clone()),
        created_at: "2026-11-12T10:00:00.000Z".into(),
        completed_at: None,
        duration_seconds: None,
        devices: Default::default(),
        audio_file: join::AUDIO_FILE.into(),
        transcript_file: crate::recording::files::TRANSCRIPT_FILE.into(),
        sample_rate: 48_000,
        status: STATUS_RECORDING.into(),
        mode: Some("audio".into()),
        bookmarks: vec![2.0],
        losses: Vec::new(),
        writer: Some(session::WRITER.into()),
        extra: Default::default(),
    };
    c.into_metadata(&mut meta);
    meta.write(&part_folder).unwrap();
    let mut lines = TranscriptFile::new();
    lines
        .put(
            &part_folder,
            SegmentFile {
                id: "seg_0".into(),
                text: "And the gate".into(),
                audio_start_time: 1.0,
                audio_end_time: 3.0,
                duration: 2.0,
                display_time: "10:00:01".into(),
                confidence: 1.0,
                sequence_id: 0,
                speaker: None,
            },
        )
        .unwrap();
    let before = starts(&path, id).await.len();
    let found = crate::recording::recover::recover_one(&library, &part_folder, &mut recovery(None))
        .await
        .unwrap();
    assert!(found.is_some());
    let after = starts(&path, id).await;
    assert_eq!(after.len(), before + 1);
    assert!(after.iter().any(|s| (s - (c.offset + 1.0)).abs() < 0.01), "{after:?}");
    // The meeting keeps audio and this part left none: kept apart, never marked joined
    let (_, _, joined, _, kept) = part_row(&path, id).await;
    assert_eq!(joined, 0);
    assert_eq!(kept.as_deref(), Some(part_folder.to_string_lossy().as_ref()));
    assert!(part_folder.exists());
    assert_eq!(
        Metadata::read(&part_folder).unwrap().status,
        crate::recording::files::STATUS_COMPLETED
    );
    // Done: a second start leaves it alone
    let again = crate::recording::recover::recover_one(&library, &part_folder, &mut recovery(None))
        .await
        .unwrap();
    assert!(again.is_none());
}

#[tokio::test]
async fn home_offers_the_latest_recording_made_here_and_never_an_older_one_instead() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let pool = raw(&path).await;
    // The made-up library's own meetings are not in the way
    sqlx::query("UPDATE meetings SET folder_path = NULL").execute(&pool).await.unwrap();
    assert_eq!(library.latest_recording().await.unwrap(), None);
    let make = |id: &'static str, created: &'static str| {
        let folder = dir.path().join("recordings").join(id);
        std::fs::create_dir_all(&folder).unwrap();
        let library = library.clone();
        async move {
            let at = folder.to_string_lossy().into_owned();
            library.recording_create(id, id, created, Some(&at)).await.unwrap();
            folder
        }
    };
    make("meeting-older", "2026-12-01T10:00:00Z").await;
    let newer = make("meeting-newer", "2026-12-02T10:00:00Z").await;
    let latest = || async { library.latest_recording().await.unwrap().map(|l| l.id) };
    assert_eq!(latest().await.as_deref(), Some("meeting-newer"));
    // More recorded onto the older one since: that is the latest now
    sqlx::query("INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at) VALUES ('meeting-older', 2, 60, '2026-12-03T10:00:00Z')")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(latest().await.as_deref(), Some("meeting-older"));
    sqlx::query("DELETE FROM meeting_parts WHERE meeting_id = 'meeting-older'").execute(&pool).await.unwrap();
    // From another device, or deleted: not one of ours
    sqlx::query("UPDATE meetings SET origin_device = 'other' WHERE id = 'meeting-newer'").execute(&pool).await.unwrap();
    assert_eq!(latest().await.as_deref(), Some("meeting-older"));
    sqlx::query("UPDATE meetings SET origin_device = NULL WHERE id = 'meeting-newer'").execute(&pool).await.unwrap();
    // Its folder is away: nothing is offered, rather than a meeting the person does not expect
    std::fs::remove_dir_all(newer).unwrap();
    assert_eq!(latest().await, None);
}

#[tokio::test]
async fn more_is_not_recorded_while_an_earlier_part_waits_and_a_part_overtaken_keeps_its_audio() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let id = "meeting-pond-committee";
    let meeting = dir.path().join("pond");
    std::fs::create_dir_all(&meeting).unwrap();
    sqlx::query("UPDATE meetings SET folder_path = ?, audio_state = 'present' WHERE id = ?")
        .bind(meeting.to_string_lossy().as_ref())
        .bind(id)
        .execute(&raw(&path).await)
        .await
        .unwrap();
    let two = library.continue_prepare(id).await.unwrap().unwrap();
    let part = dir.path().join("part-2");
    std::fs::create_dir_all(&part).unwrap();
    library.continue_begin(&two, &part, "2026-11-12T10:00:00Z").await.unwrap();
    // Not joined yet (no metadata says it is done): nothing more is recorded onto it
    let why = library.continue_prepare(id).await.unwrap().unwrap_err();
    assert!(why.contains("not finished"), "{why}");

    // A library where a later part was joined first all the same: this one's sound is kept
    let Some(ffmpeg) = ffmpeg_for_tests() else { return };
    tone(&ffmpeg, &meeting.join(join::AUDIO_FILE), 60);
    tone(&ffmpeg, &part.join(join::AUDIO_FILE), 3);
    sqlx::query("INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at, joined, silence_before) VALUES (?, 3, 50, '2026-11-12T11:00:00Z', 1, 0)")
        .bind(id)
        .execute(&raw(&path).await)
        .await
        .unwrap();
    let done = finish(&library, &two, &part, Some(&ffmpeg)).await.unwrap();
    assert!(!done.joined);
    assert!(part.join(join::AUDIO_FILE).is_file(), "the only copy of the part's sound stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn speech_not_transcribed_in_a_part_is_noted_in_the_meetings_own_folder() {
    use crate::recording::files::{Loss, LossKind};
    let Some(ffmpeg) = ffmpeg_for_tests() else { return };
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let (lib, r) = (library.clone(), root.clone());
    let (first, folder) = tokio::task::spawn_blocking(move || record(lib, plan(&r, false))).await.unwrap();
    let c = library.continue_prepare(&first.meeting_id).await.unwrap().unwrap();
    // A part stopped with a stretch noted, its audio not put together yet
    let part = root.join("Part");
    std::fs::create_dir_all(&part).unwrap();
    std::fs::copy(folder.join(join::AUDIO_FILE), part.join(join::AUDIO_FILE)).unwrap();
    library.continue_begin(&c, &part, &crate::writes::now_text()).await.unwrap();
    let mut m = Metadata::read(&folder).unwrap();
    m.status = STATUS_RECORDING.into();
    m.losses = vec![Loss {
        at: 1.0,
        seconds: 2.0,
        kind: LossKind::Untranscribed,
    }];
    c.into_metadata(&mut m);
    m.write(&part).unwrap();
    let f = finish_and_mark(&library, &c, &part, Some(&ffmpeg), &mut m).await.unwrap();
    assert!(f.joined && !part.exists());
    let losses = Metadata::read(&folder).unwrap().losses;
    assert_eq!(losses.len(), 1, "{losses:?}");
    assert!((losses[0].at - (c.offset + 1.0)).abs() < 1e-6 && losses[0].kind == LossKind::Untranscribed);
}
