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

#[test]
fn words_are_found_piece_by_piece_and_a_stop_ends_it() {
    let samples = two_sentences();
    let mut engine = counting();
    let mut seen = Vec::new();
    let heard = transcribe(&samples, &mut engine, None, &AtomicBool::new(false), |d| seen.push(d))
        .unwrap()
        .unwrap();
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert!(heard[0].start < 0.5 && heard[1].start >= 2.9 && heard[1].end > 6.0, "{heard:?}");
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "progress only goes forward");
    assert_eq!(*seen.last().unwrap(), 1.0);

    let stop = AtomicBool::new(true);
    assert!(transcribe(&samples, &mut engine, None, &stop, |_| {}).unwrap().is_none());
}

#[test]
fn a_model_that_fails_on_everything_fails_the_import() {
    let mut engine = crate::recording::queue::tests::Flaky {
        calls: 0,
        fail: (1..100).collect(),
    };
    let err = transcribe(&two_sentences(), &mut engine, None, &AtomicBool::new(false), |_| {}).unwrap_err();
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
    let fixture = crate::speech::parity::fixtures().join("he_aac_48k_5s.m4a");
    let outside = dir.path().join("Pond walk.m4a");
    std::fs::copy(&fixture, &outside).unwrap();
    let root = dir.path().join("recordings");
    let mut req = request(outside.clone(), "Pond walk");
    req.folder_id = Some("folder-garden-club".into());

    let prepared = prepare(&root, &req, Utc::now()).unwrap();
    assert_eq!(prepared.audio.file_name().unwrap(), "audio.m4a");
    assert!(outside.exists(), "the person's own file is left where it was");
    let samples = decode(&prepared.audio, None).unwrap();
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
    library.import_save(&id, &req, &prepared.folder, &lines).await.unwrap();

    let pool = raw(&path).await;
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
    library.import_save(&id, &req, dir.path(), &[]).await.unwrap();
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
    assert!(prepare(&root, &request(dir.path().join("gone.m4a"), "Gone"), Utc::now()).is_err());
    std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
    assert!(prepare(&root, &request(dir.path().join("notes.txt"), "Notes"), Utc::now()).is_err());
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
    let prepared = prepare(&dir.path().join("recordings"), &req, Utc::now()).unwrap();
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
    let samples = decode(&crate::speech::parity::fixtures().join("garden-club-monologue.m4a"), None).unwrap();
    let mut engine = crate::speech::load(&store, spec).unwrap();
    let heard = transcribe(&samples, engine.as_mut(), None, &AtomicBool::new(false), |_| {})
        .unwrap()
        .unwrap();
    assert!(heard.len() >= 2, "{} lines", heard.len());
    assert!(heard.windows(2).all(|w| w[0].end <= w[1].start + 1e-6), "lines in order, not overlapping");
    let words: String = heard.iter().map(|h| h.text.to_lowercase()).collect::<Vec<_>>().join(" ");
    assert!(words.contains("garden"), "the words were found");
}
