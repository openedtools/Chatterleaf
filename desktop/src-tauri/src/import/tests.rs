use super::*;
use crate::recording::db::tests::{raw, sample_library};
use crate::recording::queue::tests::Counting;
use crate::recording::segmenter::tests::{hum, voice};
use std::time::Duration;

/// Speech, a pause, speech: two lines for any engine that cuts at pauses
fn two_sentences() -> Vec<f32> {
    let mut s = voice(3.0, 0.3);
    s.extend(hum(1.5, 0.001));
    s.extend(voice(2.0, 0.3));
    s.extend(hum(1.0, 0.001));
    s
}

fn counting() -> Counting {
    Counting { delay: Duration::ZERO }
}

fn request(source: PathBuf, title: &str) -> Request {
    Request {
        source,
        title: title.into(),
        folder_id: None,
        created_at: "2026-11-12T09:30:00+00:00".into(),
        language: None,
        link: false,
    }
}

#[test]
fn only_audio_files_are_taken_and_named_after_the_file() {
    assert!(accepted(Path::new("/x/Pond walk.M4A")));
    assert!(accepted(Path::new("/x/call.webm")));
    assert!(!accepted(Path::new("/x/notes.txt")));
    assert!(!accepted(Path::new("/x/audio")));
    assert_eq!(default_title(Path::new("/x/Pond walk.m4a")), "Pond walk");
    assert_eq!(default_title(Path::new("/x/ .m4a")), UNTITLED);
}

/// Hands out `samples` a stretch at a time, as a stream does
fn feed(samples: &[f32]) -> impl FnMut(&mut Vec<f32>) -> Result<bool> + '_ {
    let mut at = 0;
    move |out| {
        out.clear();
        let end = (at + 4000).min(samples.len());
        out.extend_from_slice(&samples[at..end]);
        at = end;
        Ok(at < samples.len())
    }
}

fn run(samples: &[f32], engine: &mut dyn Engine, stop: &AtomicBool, seen: &mut Vec<f64>) -> Result<Option<Found>> {
    let total = Some(samples.len() as f64 / SAMPLE_RATE as f64);
    transcribe(feed(samples), total, engine, None, stop, |d| seen.push(d))
}

#[test]
fn words_are_found_piece_by_piece_and_a_stop_ends_it() {
    let samples = two_sentences();
    let mut engine = counting();
    let mut seen = Vec::new();
    let found = run(&samples, &mut engine, &AtomicBool::new(false), &mut seen).unwrap().unwrap();
    let heard = found.heard;
    assert!((found.seconds - samples.len() as f64 / SAMPLE_RATE as f64).abs() < 1e-6);
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert!(heard[0].start < 0.5 && heard[1].start >= 2.9 && heard[1].end > 6.0, "{heard:?}");
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "progress only goes forward");
    assert_eq!(*seen.last().unwrap(), 1.0);

    let stop = AtomicBool::new(true);
    assert!(run(&samples, &mut engine, &stop, &mut Vec::new()).unwrap().is_none());
}

#[test]
fn a_piece_failing_twice_is_noted_and_the_rest_go_on() {
    // Calls 1 and 2 are the first piece and its second try
    let mut engine = crate::recording::queue::tests::Flaky {
        calls: 0,
        fail: vec![1, 2],
    };
    let found = run(&two_sentences(), &mut engine, &AtomicBool::new(false), &mut Vec::new())
        .unwrap()
        .unwrap();
    assert_eq!(found.heard.len(), 1);
    assert_eq!(found.failed.len(), 1);
    assert!(found.failed[0].0 < 0.5 && found.failed[0].1 > 2.5, "{:?}", found.failed);
}

#[test]
fn a_model_that_fails_on_everything_fails_the_import() {
    let mut engine = crate::recording::queue::tests::Flaky {
        calls: 0,
        fail: (1..100).collect(),
    };
    let err = run(&two_sentences(), &mut engine, &AtomicBool::new(false), &mut Vec::new()).unwrap_err();
    assert!(format!("{err:#}").contains("every piece"));
}

#[test]
fn line_times_count_from_the_meetings_start() {
    let heard = vec![Heard {
        start: 65.0,
        end: 67.0,
        text: "Benches first".into(),
    }];
    let local = DateTime::parse_from_rfc3339("2026-11-12T09:30:00+00:00")
        .unwrap()
        .with_timezone(&Local);
    let expected = (local + chrono::Duration::seconds(65)).format("%H:%M:%S").to_string();
    let lines = lines(&heard, "2026-11-12T09:30:00+00:00");
    assert_eq!(lines[0].clock, expected);
    assert!(lines[0].id.starts_with("transcript-"));
}

#[tokio::test]
async fn an_imported_file_becomes_a_meeting_the_earlier_app_reads() {
    let (dir, path) = sample_library().await;
    let library = Library::open(&path).await.unwrap();
    let fixture = crate::speech::parity::fixtures().join("pond-chime-he-aac.m4a");
    let outside = dir.path().join("Pond walk.m4a");
    std::fs::copy(&fixture, &outside).unwrap();
    let root = dir.path().join("recordings");
    let mut req = request(outside.clone(), "Pond walk");
    req.folder_id = Some("folder-garden-club".into());

    let prepared = prepare(&root, &req, Utc::now(), &AtomicBool::new(false)).unwrap().unwrap();
    assert_eq!(prepared.audio.file_name().unwrap(), "audio.m4a");
    assert!(outside.exists(), "the person's own file is left where it was");
    assert!(prepared.folder.join(IN_PROGRESS).is_file(), "marked until the meeting is saved");
    let samples = read_all(&prepared.audio);
    assert!(samples.len() > 4 * SAMPLE_RATE as usize);
    let heard = vec![
        Heard {
            start: 0.2,
            end: 2.0,
            text: "Benches first.".into(),
        },
        Heard {
            start: 2.5,
            end: 4.5,
            text: "Then the tap.".into(),
        },
    ];
    let lines = lines(&heard, &req.created_at);
    let id = crate::recording::db::new_meeting_id();
    write_files(&prepared.folder, &id, &req, &prepared.audio, &lines, 5.0).unwrap();
    library
        .import_save(&id, &req, &prepared.folder, &lines, &[(62.0, 75.5)])
        .await
        .unwrap();
    assert!(!prepared.folder.join(IN_PROGRESS).exists(), "the mark goes once it is saved");

    let pool = raw(&path).await;
    let (notes,): (String,) = sqlx::query_as("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(notes, "- Could not transcribe 1:02 to 1:15");
    let (title, folder_path, audio_state, mode, kind, folder_id): (String, String, String, String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT title, folder_path, audio_state, mode, kind, folder_id FROM meetings WHERE id = ?")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(title, "Pond walk");
    assert_eq!(Path::new(&folder_path), prepared.folder);
    assert_eq!((audio_state.as_str(), mode.as_str()), ("present", "audio"));
    assert_eq!(kind, None, "the earlier app's import sets no kind");
    assert_eq!(folder_id.as_deref(), Some("folder-garden-club"));
    let rows: Vec<(String, f64, f64, f64)> = sqlx::query_as(
        "SELECT transcript, audio_start_time, audio_end_time, duration FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time",
    )
    .bind(&id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].0, "Then the tap.");
    assert!((rows[1].3 - 2.0).abs() < 1e-9);
    // The files beside the audio, as the earlier app's import leaves them
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(prepared.folder.join("metadata.json")).unwrap()).unwrap();
    assert_eq!(meta["source"], "import");
    assert_eq!(meta["status"], "completed");
    assert_eq!(meta["audio_file"], "audio.m4a");
    assert_eq!(TranscriptFile::read(&prepared.folder).unwrap().segments.len(), 2);
    // And the library shows it
    let m = library.meeting(&id).await.unwrap().unwrap();
    assert_eq!(m.segments.len(), 2);
}

#[tokio::test]
async fn a_folder_deleted_meanwhile_leaves_the_import_in_none() {
    let (dir, path) = sample_library().await;
    let library = Library::open(&path).await.unwrap();
    let mut req = request(dir.path().join("x.wav"), "Heron call");
    req.folder_id = Some("folder-gone".into());
    let id = crate::recording::db::new_meeting_id();
    library.import_save(&id, &req, dir.path(), &[], &[]).await.unwrap();
    let pool = raw(&path).await;
    let (folder,): (Option<String>,) = sqlx::query_as("SELECT folder_id FROM meetings WHERE id = ?")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(folder, None);
}

#[test]
fn a_file_that_is_not_there_or_not_audio_makes_no_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recordings");
    let go = AtomicBool::new(false);
    assert!(prepare(&root, &request(dir.path().join("gone.m4a"), "Gone"), Utc::now(), &go).is_err());
    std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
    assert!(prepare(&root, &request(dir.path().join("notes.txt"), "Notes"), Utc::now(), &go).is_err());
    // A stop during the copy leaves nothing either
    std::fs::write(dir.path().join("long.wav"), vec![0u8; 3 * COPY_BYTES]).unwrap();
    let stopped = prepare(
        &root,
        &request(dir.path().join("long.wav"), "Long"),
        Utc::now(),
        &AtomicBool::new(true),
    )
    .unwrap();
    assert!(stopped.is_none());
    let made = std::fs::read_dir(&root).map(|d| d.count()).unwrap_or(0);
    assert_eq!(made, 0);
}

#[cfg(unix)]
#[test]
fn transcribing_again_links_the_audio_rather_than_copying_it() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("audio.mp4");
    std::fs::write(&audio, b"made up audio").unwrap();
    let mut req = request(audio.clone(), "Pond committee (transcribed again)");
    req.link = true;
    let prepared = prepare(&dir.path().join("recordings"), &req, Utc::now(), &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    assert_eq!(
        std::fs::metadata(&prepared.audio).unwrap().ino(),
        std::fs::metadata(&audio).unwrap().ino()
    );
}

#[tokio::test]
async fn transcribing_again_finds_the_audio_or_says_why_not() {
    let (dir, path) = sample_library().await;
    let library = Library::open(&path).await.unwrap();
    let pool = raw(&path).await;
    let id = "meeting-pond-committee";
    let folder = dir.path().join("pond");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("audio.wav"), b"x").unwrap();
    std::fs::write(folder.join("audio.mp4"), b"x").unwrap();
    let set = |sql: &'static str| {
        let pool = pool.clone();
        async move { sqlx::query(sql).bind(id).execute(&pool).await.unwrap() }
    };
    sqlx::query("UPDATE meetings SET folder_path = ?, audio_state = 'present', mode = 'audio' WHERE id = ?")
        .bind(folder.to_string_lossy().as_ref())
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let again = library.again_source(id).await.unwrap().unwrap();
    assert_eq!(again.audio, folder.join("audio.mp4"), "the earlier app's order: mp4 first");
    assert_eq!(again.title, "Pond committee (transcribed again)");
    // Transcribed again a second time: the words are not added twice
    sqlx::query("UPDATE meetings SET title = 'Pond committee (transcribed again)' WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        library.again_source(id).await.unwrap().unwrap().title,
        "Pond committee (transcribed again)"
    );
    assert_eq!(again.folder_id.as_deref(), Some("folder-garden-club"));

    set("UPDATE meetings SET mode = 'transcript_only' WHERE id = ?").await;
    assert!(library.again_source(id).await.unwrap().unwrap_err().contains("transcript only"));
    set("UPDATE meetings SET mode = 'audio', audio_state = 'deleted' WHERE id = ?").await;
    assert!(library.again_source(id).await.unwrap().unwrap_err().contains("deleted"));
    set("UPDATE meetings SET audio_state = 'none' WHERE id = ?").await;
    assert_eq!(
        library.again_source(id).await.unwrap().unwrap_err(),
        "This meeting has no saved audio."
    );
    set("UPDATE meetings SET audio_state = 'present' WHERE id = ?").await;
    sqlx::query(
        "INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at, joined) VALUES (?, 2, 60, '2026-11-12T10:00:00+00:00', 0)",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(library.again_source(id).await.unwrap().unwrap_err().contains("kept apart"));
    sqlx::query("DELETE FROM meeting_parts").execute(&pool).await.unwrap();
    set("UPDATE meetings SET origin_device = 'device-b' WHERE id = ?").await;
    assert!(library.again_source(id).await.unwrap().unwrap_err().contains("another device"));
    set("UPDATE meetings SET origin_device = NULL WHERE id = ?").await;
    std::fs::remove_file(folder.join("audio.mp4")).unwrap();
    std::fs::remove_file(folder.join("audio.wav")).unwrap();
    std::fs::write(folder.join("Heron call.ogg"), b"x").unwrap();
    assert_eq!(
        library.again_source(id).await.unwrap().unwrap().audio,
        folder.join("Heron call.ogg")
    );
}

#[test]
fn a_real_model_finds_the_words_in_an_imported_file() {
    use crate::speech::catalog;
    let spec = catalog::find(catalog::DEFAULT_PARAKEET).unwrap();
    let models = tempfile::tempdir().unwrap();
    let Some(store) = crate::speech::parity::copy_model(spec, models.path()) else {
        eprintln!("No Parakeet model on this computer: the real-model import test is skipped");
        return;
    };
    let samples = read_all(&crate::speech::parity::fixtures().join("garden-club-monologue.m4a"));
    let mut engine = crate::speech::load(&store, spec).unwrap();
    let heard = run(&samples, engine.as_mut(), &AtomicBool::new(false), &mut Vec::new())
        .unwrap()
        .unwrap()
        .heard;
    assert!(heard.len() >= 2, "{} lines", heard.len());
    assert!(
        heard.windows(2).all(|w| w[0].end <= w[1].start + 1e-6),
        "lines in order, not overlapping"
    );
    let words: String = heard.iter().map(|h| h.text.to_lowercase()).collect::<Vec<_>>().join(" ");
    assert!(words.contains("garden"), "the words were found");
}

/// The whole file through the stream (small test files only)
fn read_all(path: &Path) -> Vec<f32> {
    let mut stream = stream::Stream::open(path, None, &Default::default()).unwrap();
    let (mut all, mut block) = (Vec::new(), Vec::new());
    while stream.next(&mut block).unwrap() {
        all.extend_from_slice(&block);
    }
    all
}

#[test]
fn the_stream_reads_as_the_whole_file_reader_does() {
    let path = crate::speech::parity::fixtures().join("pond-chime-he-aac.m4a");
    let streamed = read_all(&path);
    let whole = crate::speech::audio::read_file(&path).unwrap();
    let diff = (streamed.len() as i64 - whole.len() as i64).abs();
    assert!(diff < SAMPLE_RATE as i64 / 50, "{} against {}", streamed.len(), whole.len());
}

#[test]
fn a_kind_the_reader_does_not_know_goes_through_ffmpeg_and_a_stop_kills_it() {
    let Some(ffmpeg) = crate::recording::join::tests::ffmpeg_for_tests() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let ogg = dir.path().join("heron.ogg");
    let made = std::process::Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:duration=3",
            "-c:a",
            "libopus",
            "-y",
        ])
        .arg(&ogg)
        .status()
        .unwrap();
    if !made.success() {
        eprintln!("This FFmpeg cannot write Opus: skipped");
        return;
    }
    let slot: stream::ChildSlot = Default::default();
    let mut s = stream::Stream::open(&ogg, Some(&ffmpeg), &slot).unwrap();
    let mut block = Vec::new();
    let mut n = 0;
    while s.next(&mut block).unwrap() {
        n += block.len();
    }
    assert!((n as f64 / SAMPLE_RATE as f64 - 3.0).abs() < 0.1, "{n} samples");
    // A stop kills FFmpeg: the stream ends in an error, at once
    let mut s = stream::Stream::open(&ogg, Some(&ffmpeg), &slot).unwrap();
    stream::kill(&slot);
    let mut ended = false;
    for _ in 0..100 {
        match s.next(&mut block) {
            Ok(true) => continue,
            _ => {
                ended = true;
                break;
            }
        }
    }
    assert!(ended);
}

#[tokio::test]
async fn an_import_cut_off_leaves_no_folder_behind() {
    let (dir, path) = sample_library().await;
    let library = Library::open(&path).await.unwrap();
    let root = dir.path().join("recordings");
    let cut_off = root.join("Heron call_2026-11-12_09-30-00");
    let saved = root.join("Pond walk_2026-11-12_09-31-00");
    let recording = root.join("Bench meeting_2026-11-12_09-32-00");
    for f in [&cut_off, &saved, &recording] {
        std::fs::create_dir_all(f).unwrap();
        std::fs::write(f.join("audio.m4a"), b"x").unwrap();
    }
    std::fs::write(cut_off.join(IN_PROGRESS), b"").unwrap();
    std::fs::write(saved.join(IN_PROGRESS), b"").unwrap();
    let req = request(saved.join("audio.m4a"), "Pond walk");
    library
        .import_save(&crate::recording::db::new_meeting_id(), &req, &saved, &[], &[])
        .await
        .unwrap();
    std::fs::write(saved.join(IN_PROGRESS), b"").unwrap();
    assert_eq!(library.clean_import_leftovers(std::slice::from_ref(&root)).await, 1);
    assert!(!cut_off.exists(), "no meeting: the folder goes");
    assert!(
        saved.join("audio.m4a").exists() && !saved.join(IN_PROGRESS).exists(),
        "saved: only the mark goes"
    );
    assert!(recording.join("audio.m4a").exists(), "a folder never marked is left alone");
}

mod memory {
    //! Counts what this thread holds, to show a long import's memory stays flat
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static NOW: Cell<isize> = const { Cell::new(0) };
        static PEAK: Cell<isize> = const { Cell::new(0) };
    }

    fn add(n: isize) {
        let _ = NOW.try_with(|now| {
            now.set(now.get() + n);
            let _ = PEAK.try_with(|p| p.set(p.get().max(now.get())));
        });
    }

    pub struct Measure;

    unsafe impl GlobalAlloc for Measure {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let p = unsafe { System.alloc(l) };
            if !p.is_null() {
                add(l.size() as isize);
            }
            p
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) };
            add(-(l.size() as isize));
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
            let q = unsafe { System.realloc(p, l, new) };
            if !q.is_null() {
                add(new as isize - l.size() as isize);
            }
            q
        }
    }

    #[global_allocator]
    static MEASURE: Measure = Measure;

    /// Starts counting from what this thread holds now; returns the peak above it so far
    pub fn reset() -> isize {
        let now = NOW.with(|n| n.get());
        PEAK.with(|p| p.set(now));
        now
    }

    pub fn peak_since(base: isize) -> isize {
        PEAK.with(|p| p.get()) - base
    }
}

#[test]
fn a_long_file_is_read_a_little_at_a_time() {
    // Eight minutes of speech and pauses: 30 MB as one list of samples
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("long.wav");
    let mut pattern = voice(6.0, 0.3);
    pattern.extend(hum(1.0, 0.001));
    let rounds = (8.0 * 60.0 / 7.0) as usize;
    {
        use std::io::Write;
        let data = (rounds * pattern.len() * 2) as u64;
        let mut w = std::io::BufWriter::new(std::fs::File::create(&wav).unwrap());
        w.write_all(&crate::recording::checkpoint::file_header(SAMPLE_RATE, data)).unwrap();
        for _ in 0..rounds {
            for s in &pattern {
                w.write_all(&((s * 30000.0) as i16).to_le_bytes()).unwrap();
            }
        }
    }
    let whole_bytes = (rounds * pattern.len() * 4) as isize;
    let mut engine = Longest(0);
    let base = memory::reset();
    let mut stream = stream::Stream::open(&wav, None, &Default::default()).unwrap();
    let total = stream.total_seconds;
    let found = transcribe(|out| stream.next(out), total, &mut engine, None, &AtomicBool::new(false), |_| {})
        .unwrap()
        .unwrap();
    let peak = memory::peak_since(base);
    assert!(found.heard.len() >= rounds - 1, "{} lines", found.heard.len());
    assert!(peak < whole_bytes / 6, "held {peak} bytes at most; the whole file is {whole_bytes}");
    assert!(engine.0 <= crate::speech::MAX_PIECE_SECONDS * SAMPLE_RATE as usize);
}

/// Remembers the longest piece it was given
struct Longest(usize);

impl Engine for Longest {
    fn model_id(&self) -> &str {
        "longest"
    }
    fn transcribe(&mut self, audio: &[f32], _language: Option<&str>) -> Result<crate::speech::Transcript> {
        self.0 = self.0.max(audio.len());
        Ok(crate::speech::Transcript {
            text: "Benches".into(),
            ..Default::default()
        })
    }
}
