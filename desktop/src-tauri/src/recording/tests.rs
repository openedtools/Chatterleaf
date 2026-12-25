//! Whole recordings, start to saved, with stand-in audio: a made-up voice, the repository's
//! fixture recording played as a microphone, a crash (a child process killed mid-recording),
//! and the earlier app's unfinished recordings.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use super::checkpoint::{self, CHECKPOINT_DIR};
use super::db::tests::{as_the_earlier_app_reads, sample_library};
use super::files::{Metadata, TranscriptFile, STATUS_COMPLETED, STATUS_RECORDING};
use super::join::{self, tests::ffmpeg_for_tests, AUDIO_FILE};
use super::queue::tests::{Counting, Flaky};
use super::queue::Loader;
use super::recover;
use super::segmenter::tests::{hum, voice};
use super::session::{self, Feed, Phase, Plan, RecEvent, Session, Source};
use crate::library::Library;
use crate::speech::audio::SAMPLE_RATE;
use crate::speech::Engine;

pub(crate) fn counting() -> Loader {
    Box::new(|| {
        // A model that takes a moment to load, as a real one does
        std::thread::sleep(Duration::from_millis(200));
        Ok(Box::new(Counting {
            delay: Duration::from_millis(2),
        }) as Box<dyn Engine>)
    })
}

/// Recovery with a stand-in model for what a crash left untranscribed
pub(crate) fn recovery(ffmpeg: Option<&Path>) -> recover::Recovery<'_> {
    let mut how = recover::Recovery::new(ffmpeg, SystemTime::now());
    how.engine = Some(recover::LazyEngine::new(Some(counting()), None));
    how
}

pub(crate) fn plan(root: &Path, with_system: bool) -> Plan {
    Plan {
        into: None,
        root: root.to_path_buf(),
        title: String::new(),
        devices: super::files::Devices {
            microphone: Some("Test microphone".into()),
            system_audio: with_system.then(|| "Test output".into()),
        },
        with_system,
        ffmpeg: join::find_ffmpeg(),
        language: None,
        keep_audio: true,
        kind: None,
        continues: None,
        live_preview: false,
    }
}

pub(crate) type Events = Arc<Mutex<Vec<RecEvent>>>;

fn start(library: Arc<Library>, root: &Path, with_system: bool, loader: Loader) -> (Session, SyncSender<Feed>, Events) {
    let events: Events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let (tx, rx) = sync_channel(session::FEED_SLOTS);
    let session = Session::start(
        plan(root, with_system),
        library,
        tokio::runtime::Handle::current(),
        loader,
        Arc::new(move |e| seen.lock().unwrap().push(e)),
        (tx.clone(), rx),
    )
    .unwrap();
    (session, tx, events)
}

/// Speech and pauses, as a microphone at 16 kHz would send them in 10 ms blocks
pub(crate) fn talk(feed: &SyncSender<Feed>, source: Source, parts: &[(f64, bool)]) {
    for (secs, speaking) in parts {
        let audio = if *speaking { voice(*secs, 0.3) } else { hum(*secs, 0.001) };
        for block in audio.chunks(SAMPLE_RATE as usize / 100) {
            feed.send(Feed::Audio {
                source,
                rate: SAMPLE_RATE,
                samples: block.to_vec(),
            })
            .unwrap();
        }
    }
}

fn lines_of(events: &Events) -> Vec<String> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            RecEvent::Line { line } => Some(line.text.clone()),
            _ => None,
        })
        .collect()
}

pub(crate) async fn open(path: &Path) -> Arc<Library> {
    Arc::new(Library::open(path).await.unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recording_is_saved_whole_in_the_library_and_its_folder() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let lib = library.clone();
    let r = root.clone();
    let (stopped, events, folder) = tokio::task::spawn_blocking(move || {
        let (session, feed, events) = start(lib, &r, false, counting());
        let folder = session.folder.clone();
        // Live while it records: recovery must leave it alone
        assert!(session::is_live(&folder));
        talk(
            &feed,
            Source::Microphone,
            &[(0.5, false), (3.0, true), (1.0, false), (5.0, true), (1.0, false)],
        );
        let at = session.bookmark().unwrap();
        assert!(at > 0.0);
        (session.stop(), events, folder)
    })
    .await
    .unwrap();
    assert!(stopped.problem.is_none(), "{:?}", stopped.problem);
    assert!((stopped.seconds - 10.5).abs() < 0.1, "{}", stopped.seconds);
    assert_eq!(stopped.lines, 2);
    let events = events.lock().unwrap().clone();
    assert!(matches!(
        events.first(),
        Some(RecEvent::State {
            phase: Phase::Recording,
            ..
        })
    ));
    assert!(events
        .iter()
        .any(|e| matches!(e, RecEvent::Model { state, .. } if state == "loading")));
    assert!(events
        .iter()
        .any(|e| matches!(e, RecEvent::Model { state, .. } if state == "ready")));
    let levels = events.iter().filter(|e| matches!(e, RecEvent::Level { .. })).count();
    assert!((120..=130).contains(&levels), "{levels} level readings for 10.5 s");
    assert!(matches!(events.last(), Some(RecEvent::Saved { problem: None, .. })));
    // The library, as both apps read it
    let (title, lines, state) = as_the_earlier_app_reads(&path, &stopped.meeting_id).await;
    assert!(title.starts_with("Meeting, "));
    assert_eq!(lines.len(), 2);
    let m = library.meeting(&stopped.meeting_id).await.unwrap().unwrap();
    assert!(m.notes_markdown.unwrap().starts_with("- Bookmark at 0:"));
    // The folder, as the earlier app reads it
    let meta = Metadata::read(&folder).unwrap();
    assert_eq!(meta.status, STATUS_COMPLETED);
    assert_eq!(meta.meeting_id.as_deref(), Some(stopped.meeting_id.as_str()));
    assert_eq!(meta.bookmarks.len(), 1);
    assert_eq!(TranscriptFile::read(&folder).unwrap().segments.len(), 2);
    assert!(!session::is_live(&folder));
    assert!(!folder.join(session::LOCK_FILE).exists());
    assert!(!folder.join(CHECKPOINT_DIR).exists());
    assert!(!folder.join(super::saved::PROGRESS_FILE).exists(), "nothing left to note");
    if ffmpeg_for_tests().is_some() {
        assert_eq!(state, "present");
        assert_eq!(meta.audio_file, AUDIO_FILE);
        let secs = join::media_seconds(&folder.join(AUDIO_FILE)).unwrap();
        assert!((secs - 10.5).abs() < 0.2, "{secs}");
    } else {
        assert_eq!(meta.audio_file, join::WAV_AUDIO_FILE);
    }
    // Nothing left to recover
    assert!(
        recover::recover_all(&library, &[root], &mut recover::Recovery::new(None, SystemTime::now()))
            .await
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn paused_time_is_left_out_and_speech_before_the_pause_is_not_held_back() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let (stopped, events) = tokio::task::spawn_blocking(move || {
        let (session, feed, events) = start(library, &root, false, counting());
        talk(&feed, Source::Microphone, &[(2.0, true)]);
        std::thread::sleep(Duration::from_millis(300));
        session.pause();
        std::thread::sleep(Duration::from_millis(300));
        // Heard while paused: not recorded
        talk(&feed, Source::Microphone, &[(4.0, true)]);
        std::thread::sleep(Duration::from_millis(300));
        session.resume();
        std::thread::sleep(Duration::from_millis(100));
        talk(&feed, Source::Microphone, &[(1.0, false)]);
        (session.stop(), events)
    })
    .await
    .unwrap();
    assert!((stopped.seconds - 3.0).abs() < 0.1, "{}", stopped.seconds);
    // The two seconds before the pause made a line at the pause, not at the end
    let texts = lines_of(&events);
    let starts: Vec<(f64, f64)> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            RecEvent::Line { line } => Some((line.start, line.end)),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 1, "{texts:?} {starts:?}");
    let phases: Vec<Phase> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            RecEvent::State { phase, .. } => Some(*phase),
            _ => None,
        })
        .collect();
    assert_eq!(phases, vec![Phase::Recording, Phase::Paused, Phase::Recording, Phase::Saving]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_louder_side_is_kept_for_each_line_when_both_are_recorded() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let (stopped, events) = tokio::task::spawn_blocking(move || {
        let (session, feed, events) = start(library, &root, true, counting());
        // The person speaks, then the call's other side; both devices send all the time
        let track = |parts: &[(f64, bool)]| -> Vec<f32> {
            parts
                .iter()
                .flat_map(|(secs, on)| if *on { voice(*secs, 0.3) } else { hum(*secs, 0.001) })
                .collect()
        };
        let mic = track(&[(3.0, true), (5.5, false)]);
        let system = track(&[(4.0, false), (3.5, true), (1.0, false)]);
        let block = SAMPLE_RATE as usize / 100;
        for (m, y) in mic.chunks(block).zip(system.chunks(block)) {
            feed.send(Feed::Audio {
                source: Source::Microphone,
                rate: SAMPLE_RATE,
                samples: m.to_vec(),
            })
            .unwrap();
            feed.send(Feed::Audio {
                source: Source::System,
                rate: SAMPLE_RATE,
                samples: y.to_vec(),
            })
            .unwrap();
        }
        (session.stop(), events)
    })
    .await
    .unwrap();
    assert!((stopped.seconds - 8.5).abs() < 0.3, "{}", stopped.seconds);
    let sides: Vec<Option<String>> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            RecEvent::Line { line } => Some(line.side.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(sides, vec![Some("mic".to_string()), Some("system".to_string())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fixture_recording_played_as_a_microphone_is_transcribed_by_a_real_model() {
    use crate::speech::{catalog, store::ModelStore};
    let spec = catalog::find(crate::speech::catalog::DEFAULT_PARAKEET).unwrap();
    let models = tempfile::tempdir().unwrap();
    let Some(store) = crate::speech::parity::copy_model(spec, models.path()) else {
        eprintln!("No Parakeet model on this computer: the real-model recording test is skipped");
        return;
    };
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let fixture = crate::speech::parity::fixtures().join("garden-club-monologue.m4a");
    let store: ModelStore = store;
    let (stopped, events) = tokio::task::spawn_blocking(move || {
        let loader: Loader = Box::new(move || crate::speech::load(&store, spec));
        let (session, feed, events) = start(library, &root, false, loader);
        // As fast as it can be read: the queue holds what the model has not reached yet
        super::capture::play_file(&fixture, Source::Microphone, 0.0, feed)
            .unwrap()
            .join()
            .unwrap();
        (session.stop(), events)
    })
    .await
    .unwrap();
    assert!(stopped.lines >= 2, "{} lines", stopped.lines);
    let text = lines_of(&events).join(" ").to_lowercase();
    // The monologue is about a garden club; its words come through the whole pipeline
    assert!(text.contains("garden"), "the words did not come through");
    assert!(stopped.problem.is_none());
}

// A crash: a child process records and is killed mid-recording, then the parent recovers.

const CRASH_LIBRARY: &str = "CHATTERLEAF_TEST_CRASH_LIBRARY";
const CRASH_ROOT: &str = "CHATTERLEAF_TEST_CRASH_ROOT";
/// The child's model never finishes loading, so nothing is transcribed before the crash
const CRASH_SLOW: &str = "CHATTERLEAF_TEST_CRASH_SLOW";

/// Runs only as the child of the crash test: records until it is killed
#[tokio::test(flavor = "multi_thread")]
async fn crash_child() {
    let (Some(library_path), Some(root)) = (std::env::var_os(CRASH_LIBRARY), std::env::var_os(CRASH_ROOT)) else {
        return;
    };
    let library = open(Path::new(&library_path)).await;
    let root = PathBuf::from(root);
    let slow = std::env::var_os(CRASH_SLOW).is_some();
    tokio::task::spawn_blocking(move || {
        let loader: Loader = if slow {
            Box::new(|| {
                std::thread::sleep(Duration::from_secs(600));
                Err(anyhow::anyhow!("never"))
            })
        } else {
            counting()
        };
        let (session, feed, events) = start(library, &root, false, loader);
        session.bookmark();
        talk(&feed, Source::Microphone, &[(3.0, true), (1.0, false), (3.0, true), (1.0, false)]);
        // Until two lines are written (or, with the slow model, none can be) and the audio has
        // been handed to the system
        while !slow && lines_of(&events).len() < 2 {
            std::thread::sleep(Duration::from_millis(20));
        }
        let written = || -> u64 {
            let folders = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path().join(CHECKPOINT_DIR));
            folders.flat_map(|f| checkpoint::our_chunks(&f)).filter_map(|c| checkpoint::wav_file_samples(&c)).sum()
        };
        // Eight seconds were sent, at 48,000 samples a second
        while written() < 7 * 48_000 + 24_000 {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::fs::write(root.join("ready"), b"").unwrap();
        std::thread::sleep(Duration::from_secs(600));
        drop(session);
    })
    .await
    .unwrap();
}

/// Records in a child process and kills it; `slow`: before any line was transcribed
async fn crash(slow: bool) -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let (dir, path) = sample_library().await;
    let root = dir.path().join("recordings");
    std::fs::create_dir_all(&root).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "recording::tests::crash_child", "--nocapture", "--test-threads=1"])
        .env(CRASH_LIBRARY, &path)
        .env(CRASH_ROOT, &root)
        .env(if slow { CRASH_SLOW } else { "CHATTERLEAF_TEST_NOTHING" }, "1")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let ready = root.join("ready");
    let began = std::time::Instant::now();
    while !ready.exists() {
        assert!(began.elapsed() < Duration::from_secs(60), "the child never got going");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Killed without warning, as a crash or a power cut of the app
    child.kill().unwrap();
    child.wait().unwrap();
    std::fs::remove_file(&ready).unwrap();
    let folder = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .unwrap();
    assert_eq!(Metadata::read(&folder).unwrap().status, STATUS_RECORDING);
    assert!(folder.join(CHECKPOINT_DIR).exists());
    (dir, path, root, folder)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recording_killed_midway_is_recovered_with_its_lines_and_all_but_a_second_of_audio() {
    let (_dir, path, root, folder) = crash(false).await;

    let library = open(&path).await;
    let ffmpeg = ffmpeg_for_tests();
    let found = recover::recover_all(&library, std::slice::from_ref(&root), &mut recovery(ffmpeg.as_deref())).await;
    assert_eq!(found.len(), 1, "{found:?}");
    let r = &found[0];
    assert!(!r.from_earlier_app);
    assert_eq!(r.lines, 2);
    assert!(r.problem.is_none());
    let meta = Metadata::read(&folder).unwrap();
    assert_eq!(meta.status, STATUS_COMPLETED);
    // Eight seconds were sent; a crash loses a second at most
    let secs = meta.duration_seconds.unwrap();
    assert!((7.0..=8.1).contains(&secs), "{secs}");
    let (_, lines, state) = as_the_earlier_app_reads(&path, &r.meeting_id).await;
    assert_eq!(lines.len(), 2);
    assert_eq!(state, "present");
    let m = library.meeting(&r.meeting_id).await.unwrap().unwrap();
    assert!(m.notes_markdown.unwrap().contains("Bookmark at 0:00"));
    // Done once: a second look finds nothing
    assert!(
        recover::recover_all(&library, &[root], &mut recover::Recovery::new(ffmpeg.as_deref(), SystemTime::now()))
            .await
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn words_a_crash_left_untranscribed_are_transcribed_from_the_saved_audio() {
    let (_dir, path, root, folder) = crash(true).await;
    let library = open(&path).await;
    assert!(
        TranscriptFile::read(&folder).unwrap().segments.is_empty(),
        "nothing was heard before the crash"
    );
    let ffmpeg = ffmpeg_for_tests();
    let found = recover::recover_all(&library, std::slice::from_ref(&root), &mut recovery(ffmpeg.as_deref())).await;
    assert_eq!(found.len(), 1, "{found:?}");
    let r = &found[0];
    assert!(r.problem.is_none(), "{:?}", r.problem);
    assert_eq!(r.lines, 2, "both stretches of speech: {r:?}");
    let (_, lines, _) = as_the_earlier_app_reads(&path, &r.meeting_id).await;
    assert_eq!(lines.len(), 2);
    let file = TranscriptFile::read(&folder).unwrap();
    assert_eq!(file.segments.len(), 2);
    assert!(file.segments[1].audio_start_time > file.segments[0].audio_start_time);
    assert!(!folder.join(super::saved::PROGRESS_FILE).exists());
}

fn flaky(fail: Vec<usize>) -> Loader {
    Box::new(move || Ok(Box::new(Flaky { calls: 0, fail }) as Box<dyn Engine>))
}

#[tokio::test(flavor = "multi_thread")]
async fn speech_the_model_fails_on_twice_is_told_and_noted_in_the_meeting() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let lib = library.clone();
    let (stopped, events) = tokio::task::spawn_blocking(move || {
        // The second stretch fails, and fails again when tried once more
        let (session, feed, events) = start(lib, &root, false, flaky(vec![2, 3]));
        talk(
            &feed,
            Source::Microphone,
            &[
                (0.5, false),
                (2.0, true),
                (1.0, false),
                (2.0, true),
                (1.0, false),
                (2.0, true),
                (1.0, false),
            ],
        );
        std::thread::sleep(Duration::from_millis(300));
        (session.stop(), events)
    })
    .await
    .unwrap();
    assert_eq!(lines_of(&events).len(), 2, "the first and third stretches");
    let told = problems(&events);
    assert!(told.iter().any(|p| p.starts_with("Could not transcribe 0:03 to 0:0")), "{told:?}");
    let m = library.meeting(&stopped.meeting_id).await.unwrap().unwrap();
    let notes = m.notes_markdown.unwrap();
    assert!(notes.contains("- Could not transcribe 0:03 to 0:0"), "{notes}");
    let folder = PathBuf::from(&stopped.folder);
    let meta = Metadata::read(&folder).unwrap();
    assert_eq!(meta.status, STATUS_COMPLETED, "the stretch is noted; nothing is left to finish");
    assert_eq!(meta.losses.len(), 1);
    assert!(!folder.join(super::saved::PROGRESS_FILE).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stretch_recovery_cannot_transcribe_is_told_kept_and_tried_again_next_time() {
    let (_dir, path, root, folder) = crash(true).await;
    let library = open(&path).await;
    let ffmpeg = ffmpeg_for_tests();
    // The model fails twice on the second stretch
    let mut how = recover::Recovery::new(ffmpeg.as_deref(), SystemTime::now());
    how.engine = Some(recover::LazyEngine::new(Some(flaky(vec![2, 3])), None));
    let found = recover::recover_all(&library, std::slice::from_ref(&root), &mut how).await;
    assert_eq!(found.len(), 1, "{found:?}");
    let r = &found[0];
    let told = r.problem.clone().unwrap_or_default();
    assert!(told.starts_with("Could not transcribe 0:0"), "{told}");
    assert_eq!(r.lines, 1);
    let kept = super::saved::progress(&folder);
    assert!(folder.join(super::saved::PROGRESS_FILE).exists() && kept > 2.0, "{kept}");
    assert_eq!(Metadata::read(&folder).unwrap().status, STATUS_RECORDING, "left for the next start");
    let m = library.meeting(&r.meeting_id).await.unwrap().unwrap();
    assert!(m.notes_markdown.unwrap_or_default().contains("Could not transcribe"));

    // The next start, with the line before the failure only in the library and the note sent
    // back to the beginning: it is heard again but not added twice
    let mut file = TranscriptFile::read(&folder).unwrap();
    file.segments.clear();
    file.write(&folder).unwrap();
    super::saved::mark_progress(&folder, 0.0).unwrap();
    let again = recover::recover_all(&library, std::slice::from_ref(&root), &mut recovery(ffmpeg.as_deref())).await;
    assert_eq!(again.len(), 1, "{again:?}");
    assert!(again[0].problem.is_none(), "{:?}", again[0].problem);
    let (_, lines, _) = as_the_earlier_app_reads(&path, &r.meeting_id).await;
    assert_eq!(lines.len(), 2, "both stretches, once each");
    assert_eq!(Metadata::read(&folder).unwrap().status, STATUS_COMPLETED);
    assert!(!folder.join(super::saved::PROGRESS_FILE).exists());
    let m = library.meeting(&r.meeting_id).await.unwrap().unwrap();
    assert!(!m.notes_markdown.unwrap_or_default().contains("Could not transcribe"));
    // Nothing left to recover
    let none = recover::recover_all(&library, &[root], &mut recovery(ffmpeg.as_deref())).await;
    assert!(none.is_empty(), "{none:?}");
}

// The earlier app's unfinished recordings

/// The earlier app's folder as it leaves it mid-recording: metadata.json still "recording" with
/// no meeting id, transcripts.json with the lines so far, AAC pieces in .checkpoints
fn old_app_folder(root: &Path, ffmpeg: Option<&Path>) -> PathBuf {
    let folder = root.join("Meeting, 14 Dec 2026 07_59_2026-12-14_13-59-24_47fdcb");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("metadata.json"),
        r#"{"version":"1.0","meeting_id":null,"meeting_name":"Heron watch planning","created_at":"2026-12-14T13:59:24.000Z","completed_at":null,"duration_seconds":null,"devices":{"microphone":"Desk mic","system_audio":"Speakers"},"audio_file":"audio.mp4","transcript_file":"transcripts.json","sample_rate":48000,"status":"recording","mode":"audio"}"#,
    )
    .unwrap();
    std::fs::write(
        folder.join("transcripts.json"),
        r#"{"version":"1.0","segments":[{"id":"seg_0","text":"Welcome to the pond committee.","audio_start_time":0.5,"audio_end_time":2.5,"duration":2.0,"display_time":"13:59:25","confidence":0.9,"sequence_id":0},{"id":"seg_1","text":"First, the heron problem.","audio_start_time":31.0,"audio_end_time":33.0,"duration":2.0,"display_time":"13:59:55","confidence":0.9,"sequence_id":1}],"last_updated":"2026-12-14T14:00:30.000Z","total_segments":2}"#,
    )
    .unwrap();
    if let Some(ffmpeg) = ffmpeg {
        join::tests::old_app_pieces(&folder, ffmpeg, &[30, 30, 7]);
    } else {
        std::fs::create_dir_all(folder.join(CHECKPOINT_DIR)).unwrap();
    }
    folder
}

/// Makes every file in a folder look as old as `age`
fn age_files(folder: &Path, age: Duration) {
    let when = SystemTime::now() - age;
    for dir in [folder.to_path_buf(), folder.join(CHECKPOINT_DIR)] {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_file() {
                std::fs::File::options()
                    .write(true)
                    .open(e.path())
                    .unwrap()
                    .set_modified(when)
                    .unwrap();
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_earlier_apps_unfinished_recording_becomes_a_meeting() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let ffmpeg = ffmpeg_for_tests();
    let folder = old_app_folder(&root, ffmpeg.as_deref());
    // Touched a moment ago: the earlier app may still be recording, so it is left alone
    assert!(recover::recover_all(
        &library,
        std::slice::from_ref(&root),
        &mut recover::Recovery::new(ffmpeg.as_deref(), SystemTime::now())
    )
    .await
    .is_empty());
    age_files(&folder, Duration::from_secs(600));
    // Untouched for long, but the earlier app is running: still left alone
    let mut running = recovery(ffmpeg.as_deref());
    running.earlier_app_running = true;
    assert!(recover::recover_all(&library, std::slice::from_ref(&root), &mut running)
        .await
        .is_empty());
    let found = recover::recover_all(&library, std::slice::from_ref(&root), &mut recovery(ffmpeg.as_deref())).await;
    assert_eq!(found.len(), 1);
    let r = &found[0];
    assert!(r.from_earlier_app);
    assert_eq!(r.title, "Heron watch planning");
    assert!(r.problem.is_none(), "{:?}", r.problem);
    if ffmpeg.is_some() {
        // Its two lines, and what its audio held after the last of them
        assert!(r.lines > 2, "{r:?}");
        let file = TranscriptFile::read(&folder).unwrap();
        assert!(file.segments[2..]
            .iter()
            .all(|s| s.audio_start_time >= 33.0 - 14.0 && s.audio_end_time > 33.0));
        assert_eq!(file.segments[2].sequence_id, 2);
    } else {
        assert_eq!(r.lines, 2);
    }
    let (title, lines, state) = as_the_earlier_app_reads(&path, &r.meeting_id).await;
    assert_eq!(title, "Heron watch planning");
    assert_eq!(lines[0].0, "Welcome to the pond committee.");
    assert_eq!(lines[1].1, "13:59:55");
    let m = library.meeting(&r.meeting_id).await.unwrap().unwrap();
    assert_eq!(m.created_at.as_deref(), Some("2026-12-14T13:59:24.000Z"));
    let meta = Metadata::read(&folder).unwrap();
    assert_eq!(meta.status, STATUS_COMPLETED);
    assert_eq!(meta.meeting_id.as_deref(), Some(r.meeting_id.as_str()));
    assert_eq!(meta.devices.microphone.as_deref(), Some("Desk mic"));
    if ffmpeg.is_some() {
        assert_eq!(state, "present");
        assert_eq!(r.audio_file.as_deref(), Some(AUDIO_FILE));
        assert!((meta.duration_seconds.unwrap() - 67.0).abs() < 1.0);
        assert!(!folder.join(CHECKPOINT_DIR).exists());
    }
    // Recovered once, never twice
    assert!(
        recover::recover_all(&library, &[root], &mut recover::Recovery::new(ffmpeg.as_deref(), SystemTime::now()))
            .await
            .is_empty()
    );
    assert_eq!(
        library
            .listing()
            .await
            .unwrap()
            .meetings
            .iter()
            .filter(|row| row.title == "Heron watch planning")
            .count(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_earlier_app_recording_it_already_saved_is_not_made_twice() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let ffmpeg = ffmpeg_for_tests();
    let folder = old_app_folder(&root, ffmpeg.as_deref());
    age_files(&folder, Duration::from_secs(600));
    // The earlier app saved the meeting (and a line edited there) but left its metadata behind
    let id = super::db::new_meeting_id();
    library
        .recording_create(
            &id,
            "Heron watch planning",
            &crate::writes::now_text(),
            Some(&folder.to_string_lossy()),
        )
        .await
        .unwrap();
    let found = recover::recover_all(&library, &[root], &mut recovery(ffmpeg.as_deref())).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].meeting_id, id);
    assert_eq!(found[0].lines, 0, "its lines are left as the earlier app saved them");
    assert_eq!(
        library
            .listing()
            .await
            .unwrap()
            .meetings
            .iter()
            .filter(|row| row.title == "Heron watch planning")
            .count(),
        1
    );
}

// Devices as the capture streams deliver them: rings read by the recording

fn start_wav(library: Arc<Library>, root: &Path) -> (Session, SyncSender<Feed>, Events) {
    let events: Events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let (tx, rx) = sync_channel(session::FEED_SLOTS);
    let mut plan = plan(root, false);
    plan.ffmpeg = None;
    let session = Session::start(
        plan,
        library,
        tokio::runtime::Handle::current(),
        counting(),
        Arc::new(move |e| seen.lock().unwrap().push(e)),
        (tx.clone(), rx),
    )
    .unwrap();
    (session, tx, events)
}

fn fill(ring: &mut rtrb::Producer<f32>, stats: &super::capture::TapStats, value: f32, n: usize) {
    for _ in 0..n {
        ring.push(value).unwrap();
    }
    stats.last_ms.store(super::capture::now_ms(), std::sync::atomic::Ordering::Relaxed);
}

fn problems(events: &Events) -> Vec<String> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            RecEvent::Problem { message } => Some(message.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_microphone_switched_mid_recording_follows_on_in_order_with_nothing_doubled() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let (stopped, folder) = tokio::task::spawn_blocking(move || {
        let (session, feed, _events) = start_wav(library, &root);
        let (mut old, old_tap) = super::capture::ring(Source::Microphone, SAMPLE_RATE, "Old microphone", 4);
        let old_stats = old_tap.stats.clone();
        feed.send(Feed::Tap(old_tap)).unwrap();
        fill(&mut old, &old_stats, 0.1, 8000);
        // The new one opens before the old one closes, and sends at once
        let (mut new, new_tap) = super::capture::ring(Source::Microphone, SAMPLE_RATE, "New microphone", 4);
        let new_stats = new_tap.stats.clone();
        feed.send(Feed::Tap(new_tap)).unwrap();
        fill(&mut new, &new_stats, 0.3, 8000);
        std::thread::sleep(Duration::from_millis(100));
        // The old one's last samples, then it closes
        fill(&mut old, &old_stats, 0.1, 3200);
        old_stats.closed.store(true, std::sync::atomic::Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(session.snapshot().microphone.as_deref(), Some("New microphone"));
        let folder = session.folder.clone();
        (session.stop(), folder)
    })
    .await
    .unwrap();
    assert!(stopped.problem.is_none(), "{:?}", stopped.problem);
    let audio = super::checkpoint::read_wav(&folder.join(join::WAV_AUDIO_FILE)).unwrap();
    // 0.7 s of the old microphone, then 0.5 s of the new, at 48 kHz
    assert!((audio.len() as i64 - 57_600).abs() < 200, "{}", audio.len());
    let level = |s: &[i16]| s.iter().map(|x| *x as f64 / 32767.0).sum::<f64>() / s.len() as f64;
    assert!((level(&audio[1000..33_000]) - 0.1).abs() < 0.01);
    assert!((level(&audio[34_500..56_000]) - 0.3).abs() < 0.01);
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_lost_to_a_busy_computer_or_a_quiet_device_is_told_kept_as_silence_and_noted() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let lib = library.clone();
    let (stopped, events, folder) = tokio::task::spawn_blocking(move || {
        let (session, feed, events) = start_wav(lib, &root);
        let (mut mic, tap) = super::capture::ring(Source::Microphone, SAMPLE_RATE, "Desk microphone", 4);
        let stats = tap.stats.clone();
        feed.send(Feed::Tap(tap)).unwrap();
        fill(&mut mic, &stats, 0.2, 16_000);
        // Waits on what the session did, never on how long a busy computer takes to do it
        let until = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        // The whole second is read before the loss is counted, so the loss comes after it
        until("the second to be read", &|| mic.slots() == mic.buffer().capacity());
        // A tenth of a second that found the ring full
        stats.overruns.fetch_add(1600, std::sync::atomic::Ordering::Relaxed);
        // Then the microphone sends nothing at all for a while: the time goes on as silence
        until("three seconds of silence", &|| session.snapshot().seconds > 4.2);
        until("the quiet to be told", &|| {
            problems(&events)
                .iter()
                .any(|p| p.contains("No sound is reaching Chatterleaf from the microphone"))
        });
        let seconds = session.snapshot().seconds;
        let folder = session.folder.clone();
        let stopped = session.stop();
        assert!(seconds > 3.0, "the time went on: {seconds}");
        (stopped, events, folder)
    })
    .await
    .unwrap();
    let told = problems(&events);
    assert!(told.iter().any(|p| p.contains("too busy")), "{told:?}");
    assert!(
        told.iter()
            .any(|p| p.contains("No sound is reaching Chatterleaf from the microphone")),
        "{told:?}"
    );
    let meta = Metadata::read(&folder).unwrap();
    let busy = meta.losses.iter().find(|l| l.kind == super::files::LossKind::Busy).unwrap();
    assert!((busy.seconds - 0.1).abs() < 0.01, "{busy:?}");
    assert!((busy.at - 1.0).abs() < 0.1, "{busy:?}");
    let quiet = meta.losses.iter().find(|l| l.kind == super::files::LossKind::NoSound).unwrap();
    assert!(quiet.seconds > 2.5, "{quiet:?}");
    // The audio holds the silence in place of what was lost
    let audio = super::checkpoint::read_wav(&folder.join(join::WAV_AUDIO_FILE)).unwrap();
    assert!(audio.len() as f64 / 48_000.0 > 3.0, "{}", audio.len());
    let notes = library.meeting(&stopped.meeting_id).await.unwrap().unwrap().notes_markdown.unwrap();
    assert!(
        notes.contains("Lost under a second of audio at 0:00 (the computer was too busy)"),
        "{notes}"
    );
    assert!(notes.contains("(no sound reached Chatterleaf)"), "{notes}");
}

// ===== AE5b: transcript only and thoughts =====

#[tokio::test(flavor = "multi_thread")]
async fn a_transcript_only_recording_writes_the_words_and_never_any_audio() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let lib = library.clone();
    let (stopped, folder, seen_pieces) = tokio::task::spawn_blocking(move || {
        let (tx, rx) = sync_channel(session::FEED_SLOTS);
        let mut p = plan(&root, false);
        p.keep_audio = false;
        p.kind = Some(super::options::THOUGHTS.into());
        let session = Session::start(
            p,
            lib,
            tokio::runtime::Handle::current(),
            counting(),
            Arc::new(|_| {}),
            (tx.clone(), rx),
        )
        .unwrap();
        let folder = session.folder.clone();
        talk(
            &tx,
            Source::Microphone,
            &[(0.5, false), (3.0, true), (1.0, false), (2.0, true), (1.0, false)],
        );
        std::thread::sleep(Duration::from_millis(200));
        // Not even while it records
        let seen_pieces = folder.join(CHECKPOINT_DIR).exists();
        (session.stop(), folder, seen_pieces)
    })
    .await
    .unwrap();
    assert!(stopped.problem.is_none(), "{:?}", stopped.problem);
    assert!(!seen_pieces, "no audio pieces while recording");
    assert_eq!(stopped.lines, 2);
    assert_eq!(stopped.audio_file, None);
    let audio: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("audio") || n.ends_with(".wav") || n.ends_with(".mp4"))
        .collect();
    assert!(audio.is_empty(), "{audio:?}");
    let (title, lines, state) = as_the_earlier_app_reads(&path, &stopped.meeting_id).await;
    assert!(title.starts_with("Thoughts, "), "{title}");
    assert_eq!(lines.len(), 2);
    assert_eq!(state, "none");
    let pool = super::db::tests::raw(&path).await;
    let (mode, kind): (Option<String>, Option<String>) = sqlx::query_as("SELECT mode, kind FROM meetings WHERE id = ?")
        .bind(&stopped.meeting_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(mode.as_deref(), Some(super::options::TRANSCRIPT_ONLY));
    assert_eq!(kind.as_deref(), Some(super::options::THOUGHTS));
    let meta = Metadata::read(&folder).unwrap();
    assert_eq!(meta.mode.as_deref(), Some(super::options::TRANSCRIPT_ONLY));
    assert_eq!(meta.status, STATUS_COMPLETED);
    assert!(meta.audio_file.is_empty());
}

#[tokio::test]
async fn a_transcript_only_recording_cut_off_by_a_crash_says_some_words_may_be_missing() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let folder = dir.path().join("recordings").join("Thoughts_2026-11-12_09-30-00");
    std::fs::create_dir_all(&folder).unwrap();
    let id = super::db::new_meeting_id();
    library
        .recording_create(&id, "Thoughts", "2026-11-12T09:30:00+00:00", Some(&folder.to_string_lossy()))
        .await
        .unwrap();
    Metadata {
        version: "1.0".into(),
        meeting_id: Some(id.clone()),
        meeting_name: Some("Thoughts".into()),
        created_at: "2026-11-12T09:30:00.000Z".into(),
        completed_at: None,
        duration_seconds: None,
        devices: Default::default(),
        audio_file: String::new(),
        transcript_file: super::files::TRANSCRIPT_FILE.into(),
        sample_rate: 48_000,
        status: STATUS_RECORDING.into(),
        mode: Some(super::options::TRANSCRIPT_ONLY.into()),
        bookmarks: Vec::new(),
        losses: Vec::new(),
        writer: Some(session::WRITER.into()),
        extra: Default::default(),
    }
    .write(&folder)
    .unwrap();
    let mut lines = TranscriptFile::new();
    lines
        .put(
            &folder,
            super::files::SegmentFile {
                id: "seg_0".into(),
                text: "Benches first".into(),
                audio_start_time: 1.0,
                audio_end_time: 65.5,
                duration: 64.5,
                display_time: "09:30:01".into(),
                confidence: 1.0,
                sequence_id: 0,
                speaker: None,
            },
        )
        .unwrap();
    let found = recover::recover_one(&library, &folder, &mut recovery(None)).await.unwrap();
    assert!(found.is_some());
    let pool = super::db::tests::raw(&path).await;
    let (notes,): (String,) = sqlx::query_as("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        notes,
        "- Some words may be missing after 1:05: Chatterleaf stopped before it had transcribed them"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn words_still_being_spoken_are_previewed_when_asked_for_and_never_saved() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let events: Events = Arc::new(Mutex::new(Vec::new()));
    let (seen, heard) = (events.clone(), events.clone());
    let previewed = |all: &Mutex<Vec<RecEvent>>| all.lock().unwrap().iter().filter(|e| matches!(e, RecEvent::Preview { .. })).count();
    let stopped = tokio::task::spawn_blocking(move || {
        let mut p = plan(&root, false);
        p.live_preview = true;
        let (tx, rx) = sync_channel(session::FEED_SLOTS);
        let session = Session::start(
            p,
            library,
            tokio::runtime::Handle::current(),
            counting(),
            Arc::new(move |e| seen.lock().unwrap().push(e)),
            (tx.clone(), rx),
        )
        .unwrap();
        // The model first, then a long stretch of speech fed at about the speed it is spoken
        std::thread::sleep(Duration::from_millis(400));
        talk(&tx, Source::Microphone, &[(1.0, false)]);
        // Until a preview comes (a busy computer takes longer), ten seconds of speech at most
        for i in 0..20 {
            talk(&tx, Source::Microphone, &[(0.5, true)]);
            std::thread::sleep(Duration::from_millis(60));
            if i >= 9 {
                let began = std::time::Instant::now();
                while previewed(&heard) == 0 && began.elapsed() < Duration::from_secs(1) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                if previewed(&heard) > 0 {
                    break;
                }
            }
        }
        talk(&tx, Source::Microphone, &[(1.0, false)]);
        session.stop()
    })
    .await
    .unwrap();
    assert!(stopped.problem.is_none());
    let events = events.lock().unwrap().clone();
    let previews = events.iter().filter(|e| matches!(e, RecEvent::Preview { .. })).count();
    assert!(previews >= 1, "no preview while speech went on");
    // Only final lines reach the library
    let (_, lines, _) = as_the_earlier_app_reads(&path, &stopped.meeting_id).await;
    assert_eq!(lines.len(), stopped.lines);
    assert_eq!(lines.len(), lines_of_events(&events));
}

fn lines_of_events(events: &[RecEvent]) -> usize {
    events.iter().filter(|e| matches!(e, RecEvent::Line { .. })).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bookmark_made_after_typing_in_my_notes_goes_after_the_typing() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let lib = library.clone();
    let stopped = tokio::task::spawn_blocking(move || {
        let (session, feed, _events) = start(lib.clone(), &root, false, counting());
        talk(&feed, Source::Microphone, &[(1.0, true), (0.5, false)]);
        // Pressed twice, it is one bookmark
        session.bookmark().unwrap();
        session.bookmark().unwrap();
        // The person types while recording; the editor started from the first bookmark
        let id = session.meeting_id.clone();
        let rt = tokio::runtime::Handle::current();
        let was = rt.block_on(lib.notes(&id)).unwrap().markdown;
        rt.block_on(lib.save_notes(&id, &format!("Agenda\n{was}\nBenches first"), Some(&was)))
            .unwrap();
        talk(&feed, Source::Microphone, &[(1.0, true), (0.5, false)]);
        session.bookmark().unwrap();
        session.stop()
    })
    .await
    .unwrap();
    let notes = library.notes(&stopped.meeting_id).await.unwrap();
    let lines: Vec<&str> = notes.markdown.lines().collect();
    assert_eq!(lines.len(), 4, "{}", notes.markdown);
    assert_eq!(lines[0], "Agenda");
    assert!(lines[1].starts_with("- Bookmark at 0:0"));
    assert_eq!(lines[2], "Benches first");
    assert!(
        lines[3].starts_with("- Bookmark at 0:0") && lines[3] != lines[1],
        "{}",
        notes.markdown
    );
    assert!(notes.editable);
}

/// Stands in for an engine that tells voices apart: each piece by the next speaker in `who`, and
/// something to tell the person after the piece numbered `lets_go`
struct Voices {
    who: Vec<Option<&'static str>>,
    piece: usize,
    lets_go: Option<usize>,
}

impl Engine for Voices {
    fn model_id(&self) -> &str {
        "voices"
    }
    fn transcribe(&mut self, _: &[f32], _: Option<&str>) -> anyhow::Result<crate::speech::Transcript> {
        self.piece += 1;
        Ok(crate::speech::Transcript {
            text: format!("Line {}.", self.piece),
            speaker: self.who.get(self.piece - 1).copied().flatten().map(str::to_string),
            confidence: Some(0.4),
            ..Default::default()
        })
    }
    fn note(&mut self) -> Option<String> {
        self.lets_go.take_if(|n| *n <= self.piece).map(|_| "The service was let go.".into())
    }
}

/// Records one line for each of `who`; returns the speaker keys the library has and the session's
/// last word
async fn speakers_after(who: Vec<Option<&'static str>>, lets_go: Option<usize>) -> (Vec<Option<String>>, session::Stopped, Events) {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let n = who.len();
    let loader: Loader = Box::new(move || Ok(Box::new(Voices { who, piece: 0, lets_go }) as Box<dyn Engine>));
    let (lib, root) = (library.clone(), dir.path().join("rec"));
    let (stopped, events) = tokio::task::spawn_blocking(move || {
        let (session, feed, events) = start(lib, &root, false, loader);
        session.set_service(Some("Soniox".into()));
        talk(&feed, Source::Microphone, &[(3.0, true), (1.5, false)].repeat(n));
        (session.stop(), events)
    })
    .await
    .unwrap();
    let m = library.meeting(&stopped.meeting_id).await.unwrap().unwrap();
    assert_eq!(m.segments.len(), n);
    (m.segments.into_iter().map(|s| s.speaker_key).collect(), stopped, events)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_services_speakers_become_the_meetings_when_it_heard_nearly_all_of_it() {
    let (keys, stopped, events) = speakers_after(vec![Some("2"), Some("1"), Some("2")], None).await;
    let of = |k: &str| Some(k.to_string());
    assert_eq!(keys, [of("S1"), of("S2"), of("S1")], "numbered in the order they first spoke");
    assert!(stopped.speakers_known);
    let live: Vec<Option<f32>> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            RecEvent::Line { line } => Some(line.confidence),
            _ => None,
        })
        .collect();
    assert_eq!(live, [Some(0.4); 3]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_service_let_go_part_way_leaves_the_speakers_to_detection_and_the_screen_says_the_sound_stays() {
    let (keys, stopped, events) = speakers_after(vec![Some("1"), None, None], Some(2)).await;
    assert_eq!(keys, [None, None, None]);
    assert!(!stopped.speakers_known);
    let events = events.lock().unwrap();
    assert!(events.contains(&RecEvent::Service { name: None }));
    let told = events
        .iter()
        .filter(|e| matches!(e, RecEvent::Problem { message } if message.contains("let go")))
        .count();
    assert_eq!(told, 1);
}

/// Records two lines while the library refuses them, and gives what the stop said
async fn refused_lines(path: &Path, root: &Path, works_again: bool) -> session::Stopped {
    let library = open(path).await;
    let db = crate::recording::db::tests::raw(path).await;
    sqlx::raw_sql("CREATE TRIGGER refuse BEFORE INSERT ON transcripts BEGIN SELECT RAISE(ABORT, 'full'); END").execute(&db).await.unwrap();
    let (root, rt) = (root.to_path_buf(), tokio::runtime::Handle::current());
    tokio::task::spawn_blocking(move || {
        let (session, feed, events) = start(library, &root, false, counting());
        talk(&feed, Source::Microphone, &[(0.5, false), (3.0, true), (1.0, false), (5.0, true), (1.0, false)]);
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while lines_of(&events).len() < 2 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(problems(&events).iter().any(|p| p.contains("could not be saved to the library")));
        if works_again {
            rt.block_on(sqlx::raw_sql("DROP TRIGGER refuse").execute(&db)).unwrap();
        }
        session.stop()
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_the_library_refused_are_added_at_the_stop_or_at_the_next_start() {
    let (dir, path) = sample_library().await;
    let root = dir.path().join("recordings");
    let stopped = refused_lines(&path, &root, true).await;
    assert!(stopped.problem.is_none(), "{:?}", stopped.problem);
    assert_eq!(as_the_earlier_app_reads(&path, &stopped.meeting_id).await.1.len(), 2);

    // Still refused at the stop: said, and the next start adds them, once
    let stopped = refused_lines(&path, &root, false).await;
    assert!(stopped.problem.unwrap().contains("next time"));
    assert_eq!(as_the_earlier_app_reads(&path, &stopped.meeting_id).await.1.len(), 0);
    sqlx::raw_sql("DROP TRIGGER refuse").execute(&crate::recording::db::tests::raw(&path).await).await.unwrap();
    let (library, ffmpeg) = (open(&path).await, ffmpeg_for_tests());
    recover::recover_all(&library, std::slice::from_ref(&root), &mut recovery(ffmpeg.as_deref())).await;
    let (_, lines, state) = as_the_earlier_app_reads(&path, &stopped.meeting_id).await;
    assert_eq!((lines.len(), state.as_str()), (2, "present"));
}

/// Records two lines while neither the library nor the recording's folder takes them (a full
/// disk); `folder_back`: the folder takes files again before the stop
async fn lines_nothing_took(path: &Path, root: &Path, folder_back: bool) -> (session::Stopped, PathBuf, Vec<String>) {
    let library = open(path).await;
    let db = crate::recording::db::tests::raw(path).await;
    sqlx::raw_sql("CREATE TRIGGER refuse BEFORE INSERT ON transcripts BEGIN SELECT RAISE(ABORT, 'full'); END").execute(&db).await.unwrap();
    let root = root.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let (session, feed, events) = start(library, &root, false, counting());
        // A folder by the temporary file's name: transcripts.json cannot be written
        let blocked = session.folder.join(".transcripts.json.tmp");
        std::fs::create_dir(&blocked).unwrap();
        talk(&feed, Source::Microphone, &[(0.5, false), (3.0, true), (1.0, false), (5.0, true), (1.0, false)]);
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while lines_of(&events).len() < 2 && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        if folder_back {
            std::fs::remove_dir(&blocked).unwrap();
        }
        (session.stop(), blocked, problems(&events))
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_nothing_took_are_written_to_the_folder_at_the_stop() {
    let (dir, path) = sample_library().await;
    let root = dir.path().join("recordings");
    let (stopped, _, _) = lines_nothing_took(&path, &root, true).await;
    assert!(stopped.problem.unwrap().contains("next time"));
    let folder = PathBuf::from(&stopped.folder);
    assert_eq!(TranscriptFile::read(&folder).unwrap().segments.len(), 2, "written from memory at the stop");
    sqlx::raw_sql("DROP TRIGGER refuse").execute(&crate::recording::db::tests::raw(&path).await).await.unwrap();
    let (library, ffmpeg) = (open(&path).await, ffmpeg_for_tests());
    recover::recover_all(&library, std::slice::from_ref(&root), &mut recovery(ffmpeg.as_deref())).await;
    assert_eq!(as_the_earlier_app_reads(&path, &stopped.meeting_id).await.1.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_no_place_takes_are_never_called_safe_and_are_saved_once_there_is_room() {
    let (dir, path) = sample_library().await;
    let root = dir.path().join("recordings");
    let (stopped, blocked, told) = lines_nothing_took(&path, &root, false).await;
    for said in told.iter().chain(&stopped.problem) {
        assert!(!said.contains("kept in the recording's folder"), "{said}");
        assert!(!said.contains("Lines still go into the library"), "{said}");
        assert!(!said.contains("transcript is complete"), "{said}");
    }
    let said = stopped.problem.unwrap();
    assert!(said.contains("not saved") && said.contains("open"), "{said}");
    let folder = PathBuf::from(&stopped.folder);
    assert_eq!(Metadata::read(&folder).unwrap().status, STATUS_RECORDING, "left for the next start");
    // Space comes back while the app is still open
    std::fs::remove_dir(&blocked).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while TranscriptFile::read(&folder).unwrap().segments.len() < 2 && std::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(TranscriptFile::read(&folder).unwrap().segments.len(), 2);
}

// Speech not transcribed: its audio is kept, and tried again

fn never_loads() -> Loader {
    Box::new(|| Err(anyhow::anyhow!("made-up: the model did not load")))
}

/// How much of the recording its folder says was not transcribed, in stretches
fn not_transcribed(folder: &Path) -> usize {
    let losses = Metadata::read(folder).unwrap().losses;
    losses.iter().filter(|l| l.kind == super::files::LossKind::Untranscribed).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recovery_without_a_model_says_what_waits_and_a_later_start_with_one_transcribes_it() {
    let (_dir, path, root, folder) = crash(true).await;
    let library = open(&path).await;
    let ffmpeg = ffmpeg_for_tests();
    let found = recover::recover_all(&library, std::slice::from_ref(&root), &mut recover::Recovery::new(ffmpeg.as_deref(), SystemTime::now())).await;
    assert!(found[0].problem.as_deref().unwrap().contains("no speech model was ready"), "{found:?}");
    let id = found[0].meeting_id.clone();
    assert_eq!(not_transcribed(&folder), 1, "noted, so its audio is kept");
    assert!(join::joined_file(&folder).is_some());
    assert!(!crate::retention::files::still_recording(&folder), "the person can still delete it");
    // Still no model: nothing changes, and nothing is said again
    let again = recover::recover_all(&library, std::slice::from_ref(&root), &mut recover::Recovery::new(ffmpeg.as_deref(), SystemTime::now())).await;
    assert!(again.is_empty(), "{again:?}");
    assert_eq!(not_transcribed(&folder), 1);
    // A model is there now
    let found = recover::recover_all(&library, std::slice::from_ref(&root), &mut recovery(ffmpeg.as_deref())).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].problem.is_none(), "{found:?}");
    assert_eq!(as_the_earlier_app_reads(&path, &id).await.1.len(), 2);
    assert_eq!(TranscriptFile::read(&folder).unwrap().segments.len(), 2);
    assert_eq!(not_transcribed(&folder), 0);
    let notes = library.meeting(&id).await.unwrap().unwrap().notes_markdown.unwrap_or_default();
    assert!(!notes.contains("Could not transcribe"), "{notes}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recording_whose_model_never_loaded_is_transcribed_at_the_next_start() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let (lib, r) = (library.clone(), root.clone());
    let stopped = tokio::task::spawn_blocking(move || {
        let (session, feed, _) = start(lib, &r, false, never_loads());
        talk(&feed, Source::Microphone, &[(0.5, false), (3.0, true), (1.0, false), (3.0, true), (1.0, false)]);
        session.stop()
    })
    .await
    .unwrap();
    assert!(stopped.problem.as_deref().unwrap().contains("speech model"), "{:?}", stopped.problem);
    let folder = PathBuf::from(&stopped.folder);
    assert_eq!(not_transcribed(&folder), 1, "its audio is kept");
    let ffmpeg = ffmpeg_for_tests();
    recover::recover_all(&library, std::slice::from_ref(&root), &mut recovery(ffmpeg.as_deref())).await;
    assert_eq!(as_the_earlier_app_reads(&path, &stopped.meeting_id).await.1.len(), 2);
    assert_eq!(not_transcribed(&folder), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stretch_that_always_fails_is_given_up_after_a_few_starts_and_its_audio_kept() {
    let (_dir, path, root, folder) = crash(true).await;
    let library = open(&path).await;
    let ffmpeg = ffmpeg_for_tests();
    let mut tries = 0;
    for _ in 0..8 {
        let mut how = recover::Recovery::new(ffmpeg.as_deref(), SystemTime::now());
        how.engine = Some(recover::LazyEngine::new(Some(flaky((1..100).collect())), None));
        tries += recover::recover_all(&library, std::slice::from_ref(&root), &mut how).await.len();
    }
    assert_eq!(tries, 3, "tried at three starts, then left alone");
    assert!(not_transcribed(&folder) > 0, "still noted, so the audio stays");
    assert!(join::joined_file(&folder).is_some());
    assert!(!crate::retention::files::still_recording(&folder), "the person can still delete it");
}

#[tokio::test(flavor = "multi_thread")]
async fn trying_a_stretch_again_brings_back_no_line_the_person_deleted() {
    let (dir, path) = sample_library().await;
    let library = open(&path).await;
    let root = dir.path().join("recordings");
    let (lib, r) = (library.clone(), root.clone());
    let stopped = tokio::task::spawn_blocking(move || {
        // The second stretch of three fails
        let (session, feed, _) = start(lib, &r, false, flaky(vec![2, 3]));
        talk(
            &feed,
            Source::Microphone,
            &[(0.5, false), (2.0, true), (1.0, false), (2.0, true), (1.0, false), (2.0, true), (1.0, false)],
        );
        session.stop()
    })
    .await
    .unwrap();
    let db = crate::recording::db::tests::raw(&path).await;
    let first = "DELETE FROM transcripts WHERE id = (SELECT id FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time LIMIT 1)";
    sqlx::query(first).bind(&stopped.meeting_id).execute(&db).await.unwrap();
    let ffmpeg = ffmpeg_for_tests();
    recover::recover_all(&library, std::slice::from_ref(&root), &mut recovery(ffmpeg.as_deref())).await;
    let (_, lines, _) = as_the_earlier_app_reads(&path, &stopped.meeting_id).await;
    assert_eq!(lines.len(), 2, "the failed stretch and the third; the deleted first stays deleted");
    assert_eq!(not_transcribed(&PathBuf::from(&stopped.folder)), 0);
}
