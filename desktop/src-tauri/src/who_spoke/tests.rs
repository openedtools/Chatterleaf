//! Speaker detection against the library, and on a fixture recording with the real model.
//!
//! The fixtures (`tests/speakers/two-voices.m4a` and `three-voices.m4a`, made by
//! `make-fixture.py`) are macOS's own voices taking turns in made-up chats. Models are never
//! downloaded by tests: the model in `CHATTERLEAF_TEST_SPEAKER_MODEL_DIR` (or else in
//! `CHATTERLEAF_TEST_MODELS` or the earlier app's models folder) is checked against its pinned
//! SHA-256 and copied into a temporary folder, and only the copy is used. With no model, the
//! real-model tests say how to run them and pass.

use std::path::{Path, PathBuf};

use super::apply::{self, Line, Piece, Said};
use super::detect::{by_lines, two_by_lines};
use super::label::Voice;
use super::models::{find, VOICES};
use super::voice::VoiceModel;
use crate::library::Library;
use crate::recording::db::tests::raw;
use crate::sample::{HERON, PLANTING, POND_MEETING};
use crate::speakers::decode_voice;

pub(crate) fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/speakers")
}

#[derive(serde::Deserialize)]
pub(crate) struct Turn {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub voice: String,
}

pub(crate) fn turns() -> Vec<Turn> {
    turns_of("two-voices")
}

pub(crate) fn turns_of(name: &str) -> Vec<Turn> {
    serde_json::from_str(&std::fs::read_to_string(fixture_dir().join(format!("{name}.lines.json"))).unwrap()).unwrap()
}

pub(crate) fn fixture_lines() -> Vec<Line> {
    lines_of_fixture("two-voices")
}

pub(crate) fn lines_of_fixture(name: &str) -> Vec<Line> {
    turns_of(name)
        .into_iter()
        .enumerate()
        .map(|(i, t)| Line {
            id: format!("turn-{i}"),
            text: t.text,
            start: t.start,
            end: t.end,
            keep_whole: false,
        })
        .collect()
}

/// Where tests look for the speaker model: a folder holding the model file under any name
/// (`wespeaker_en_voxceleb_resnet34.onnx` or another); the file with the pinned size and SHA-256
/// is used. Without it, `CHATTERLEAF_TEST_MODELS` and the earlier app's models folder are tried.
pub(crate) const MODEL_DIR_VAR: &str = "CHATTERLEAF_TEST_SPEAKER_MODEL_DIR";

/// Said when a real-model test cannot run
pub(crate) fn skipped() {
    // log-ok: a test-only message; it names the variable to set and the public model, no folder
    eprintln!(
        "skipped: the speaker model is not on this computer. To run this test, set {MODEL_DIR_VAR} to a folder holding the \
         WeSpeaker ResNet34 model (26,534,365 bytes, the SHA-256 in speaker-models.json); nothing is downloaded."
    );
}

/// A checked copy of a speaker model found on this computer, or None (the test then says so)
pub(crate) fn model_copy(id: &str, into: &Path) -> Option<PathBuf> {
    let spec = find(id).unwrap();
    let store = crate::speech::store::ModelStore::new(into);
    let target = store.path_of(spec, &spec.files[0]);
    if let Some(dir) = std::env::var_os(MODEL_DIR_VAR) {
        let candidates = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path());
        for path in candidates {
            if crate::speech::store::file_size(&path) != Some(spec.files[0].bytes) {
                continue;
            }
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::copy(&path, &target).unwrap();
            if store.verify(spec).is_ok() {
                return Some(target);
            }
        }
        return None;
    }
    let store = crate::speech::parity::copy_model(spec, into)?;
    store.verify(spec).ok()?;
    Some(store.path_of(spec, &spec.files[0]))
}

async fn sample_library() -> (tempfile::TempDir, PathBuf, Library) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(crate::data_dir::DATABASE_FILE);
    crate::sample::create(&path).await.unwrap();
    let library = Library::open(&path).await.unwrap();
    (dir, path, library)
}

async fn speaker_of(path: &Path, line: &str) -> Option<String> {
    sqlx::query_as::<_, (Option<String>,)>("SELECT speaker FROM transcripts WHERE id = ?")
        .bind(line)
        .fetch_one(&raw(path).await)
        .await
        .unwrap()
        .0
}

type Slot = (String, Option<String>, Option<usize>, Option<i64>);

/// key, person, voice length, voice lines
async fn slots(path: &Path, meeting: &str) -> Vec<Slot> {
    type Row = (String, Option<String>, Option<Vec<u8>>, Option<i64>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT speaker_key, person_id, voiceprint, voiceprint_lines FROM meeting_speakers WHERE meeting_id = ? ORDER BY speaker_key",
    )
    .bind(meeting)
    .fetch_all(&raw(path).await)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(k, p, v, n)| (k, p, v.map(|b| decode_voice(&b).len()), n))
        .collect()
}

fn unit_voice(axis: usize) -> Voice {
    let mut v = vec![0f32; 256];
    v[axis] = 1.0;
    (v, 3)
}

async fn run_sql(path: &Path, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_string())).execute(&raw(path).await).await.unwrap();
}

// ===== Writing what detection found =====

#[tokio::test]
async fn names_stay_with_the_voices_that_match_and_voices_are_kept_as_the_earlier_app_keeps_them() {
    let (_dir, path, library) = sample_library().await;
    // The pond meeting: Sam (S1) has lines 0, 4, 5, 8; Priya (S2) 1, 3, 6, 9; Lou (S3) 2, 7, 10.
    // Detection hears Priya's lines as the first voice and Sam's and Lou's as the second.
    let who = [1, 0, 1, 0, 1, 1, 0, 1, 1, 0, 1];
    let heard: Vec<(String, Said)> = who
        .iter()
        .enumerate()
        .map(|(i, &w)| (format!("line-{i:02}"), Said::Whole(Some(w))))
        .collect();
    let n = library
        .speakers_detected(POND_MEETING, &heard, &[Some(unit_voice(0)), Some(unit_voice(1))])
        .await
        .unwrap();
    assert_eq!(n, 2);
    let found = slots(&path, POND_MEETING).await;
    assert_eq!(found.len(), 2);
    assert_eq!(found[0], ("S1".to_string(), Some("person-priya".into()), Some(256), Some(3)));
    // Lou spoke longer than Sam in the second voice's lines (11:30 against 10:30), so the voice
    // takes Lou's name; Sam's name, with less than half the time, goes nowhere
    assert_eq!(found[1].1.as_deref(), Some("person-lou"));
    assert_eq!(speaker_of(&path, "line-01").await.as_deref(), Some("S1"));
    assert_eq!(speaker_of(&path, "line-02").await.as_deref(), Some("S2"));
}

#[tokio::test]
async fn voices_are_not_kept_when_the_person_says_not_to_and_hand_chosen_lines_stay() {
    let (_dir, path, library) = sample_library().await;
    // Line 2 was given to Lou by hand: it stays with Lou
    run_sql(&path, "UPDATE transcripts SET speaker_by_hand = 1 WHERE id = 'line-02'").await;
    let heard: Vec<(String, Said)> = (0..11).map(|i| (format!("line-{i:02}"), Said::Whole(Some(i % 2)))).collect();
    library.speakers_detected(POND_MEETING, &heard, &[]).await.unwrap();
    let found = slots(&path, POND_MEETING).await;
    assert!(found.iter().all(|s| s.2.is_none() && s.3.is_none()), "no voice kept: {found:?}");
    let lou = found
        .iter()
        .find(|s| s.1.as_deref() == Some("person-lou"))
        .expect("Lou keeps a speaker");
    assert_eq!(speaker_of(&path, "line-02").await, Some(lou.0.clone()));
}

#[tokio::test]
async fn stale_results_and_nothing_heard_change_nothing_and_another_devices_meeting_is_refused() {
    let (_dir, path, library) = sample_library().await;
    let before = slots(&path, POND_MEETING).await;
    let stale = vec![("line-gone".to_string(), Said::Whole(Some(0)))];
    let err = library.speakers_detected(POND_MEETING, &stale, &[]).await.unwrap_err();
    assert!(err.to_string().contains("transcript changed"), "{err}");
    let silent: Vec<(String, Said)> = (0..11).map(|i| (format!("line-{i:02}"), Said::Whole(None))).collect();
    let err = library.speakers_detected(POND_MEETING, &silent, &[]).await.unwrap_err();
    assert!(err.to_string().contains("No voices"), "{err}");
    assert_eq!(slots(&path, POND_MEETING).await, before);

    run_sql(
        &path,
        &format!("UPDATE meetings SET origin_device = 'device-ipad' WHERE id = '{HERON}'"),
    )
    .await;
    let err = library
        .speakers_detected(HERON, &[("line-15".into(), Said::Whole(Some(0)))], &[])
        .await
        .unwrap_err();
    assert!(err.to_string().contains("another device"), "{err}");
    let reason = apply::audio_for(&library, HERON).await.unwrap().unwrap_err();
    assert!(reason.contains("another device"), "{reason}");
}

#[tokio::test]
async fn transcript_only_and_audio_gone_say_why_detection_is_off() {
    let (_dir, path, library) = sample_library().await;
    run_sql(&path, &format!("UPDATE meetings SET mode = 'transcript_only' WHERE id = '{HERON}'")).await;
    let reason = apply::audio_for(&library, HERON).await.unwrap().unwrap_err();
    assert!(reason.contains("transcript only"), "{reason}");
    run_sql(
        &path,
        &format!("UPDATE meetings SET audio_state = 'deleted' WHERE id = '{PLANTING}'"),
    )
    .await;
    let reason = apply::audio_for(&library, PLANTING).await.unwrap().unwrap_err();
    assert!(reason.contains("deleted"), "{reason}");
}

#[tokio::test]
async fn a_line_two_people_spoke_becomes_two_lines_unless_it_was_edited() {
    let (_dir, path, library) = sample_library().await;
    let text = "Agreed. Let's go with two benches then.";
    let pieces = vec![
        Piece {
            text: "Agreed.".into(),
            start: 337.0,
            end: 338.0,
            voice: 0,
        },
        Piece {
            text: "Let's go with two benches then.".into(),
            start: 338.0,
            end: 430.0,
            voice: 1,
        },
    ];
    assert_eq!(pieces.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" "), text);
    let mut heard: Vec<(String, Said)> = (0..11).map(|i| (format!("line-{i:02}"), Said::Whole(Some(i % 2)))).collect();
    heard[2].1 = Said::Split(pieces.clone());
    library.speakers_detected(POND_MEETING, &heard, &[]).await.unwrap();
    let rows: Vec<(String, String, f64, Option<String>)> = sqlx::query_as(
        "SELECT id, transcript, audio_start_time, speaker FROM transcripts
         WHERE meeting_id = ? AND audio_start_time >= 337 AND audio_start_time < 430 ORDER BY audio_start_time",
    )
    .bind(POND_MEETING)
    .fetch_all(&raw(&path).await)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].0.as_str(), rows[0].1.as_str(), rows[0].3.as_deref()),
        ("line-02", "Agreed.", Some("S1"))
    );
    assert_eq!(
        (rows[1].1.as_str(), rows[1].2, rows[1].3.as_deref()),
        ("Let's go with two benches then.", 338.0, Some("S2"))
    );

    // An edited line is never cut: it goes to whoever spoke longest in it
    let (_dir2, path2, library2) = sample_library().await;
    run_sql(&path2, "UPDATE transcripts SET original_text = 'Agreed.' WHERE id = 'line-02'").await;
    library2.speakers_detected(POND_MEETING, &heard, &[]).await.unwrap();
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ?")
        .bind(POND_MEETING)
        .fetch_one(&raw(&path2).await)
        .await
        .unwrap();
    assert_eq!(n, 11);
    assert_eq!(speaker_of(&path2, "line-02").await.as_deref(), Some("S2"));
}

#[tokio::test]
async fn two_people_moves_one_side_and_keeps_the_name_with_the_voice_that_matches() {
    let (_dir, path, library) = sample_library().await;
    // Sam's voice remembered from another meeting points along axis 1
    sqlx::query(
        "INSERT INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at, voiceprint, voiceprint_lines)
         VALUES ('x', ?, 'S2', 'person-sam', '2026-01-02', ?, 4)",
    )
    .bind(PLANTING)
    .bind(crate::speakers::encode_voice(&unit_voice(1).0))
    .execute(&raw(&path).await)
    .await
    .unwrap();
    sqlx::query("UPDATE meeting_speakers SET voiceprint = ?, voiceprint_lines = 4 WHERE meeting_id = ? AND speaker_key = 'S1'")
        .bind(crate::speakers::encode_voice(&unit_voice(2).0))
        .bind(POND_MEETING)
        .execute(&raw(&path).await)
        .await
        .unwrap();
    // S1 (Sam) has lines 0, 4, 5, 8. The side that spoke more (0, 4) sounds unlike Sam elsewhere;
    // the other (5, 8) sounds like him: the name stays with 5 and 8, and 0 and 4 move.
    let more = vec!["line-00".to_string(), "line-04".to_string()];
    let less = vec!["line-05".to_string(), "line-08".to_string()];
    let (new_key, moved) = library
        .speaker_two_people(POND_MEETING, "S1", [&more, &less], [Some(&unit_voice(0)), Some(&unit_voice(1))])
        .await
        .unwrap();
    assert_eq!((new_key.as_str(), moved), ("S4", 2));
    assert_eq!(speaker_of(&path, "line-00").await.as_deref(), Some("S4"));
    assert_eq!(speaker_of(&path, "line-05").await.as_deref(), Some("S1"));
    let found = slots(&path, POND_MEETING).await;
    let s4 = found.iter().find(|s| s.0 == "S4").unwrap();
    assert_eq!(
        (s4.1.as_deref(), s4.2),
        (None, Some(256)),
        "the new speaker has no name but its own voice"
    );

    let err = library
        .speaker_two_people(POND_MEETING, "S1", [&["line-gone".to_string()], &less], [None, None])
        .await
        .unwrap_err();
    assert!(err.to_string().contains("transcript changed"), "{err}");
}

// ===== The real model on the fixture =====

#[test]
fn two_voices_in_the_fixture_are_two_speakers_with_the_real_model() {
    let dir = tempfile::tempdir().unwrap();
    let Some(file) = model_copy(VOICES, dir.path()) else {
        skipped();
        return;
    };
    let audio = crate::speech::audio::read_file(&fixture_dir().join("two-voices.m4a")).unwrap();
    let lines = fixture_lines();
    let voices: Vec<String> = turns().into_iter().map(|t| t.voice).collect();
    let mut model = VoiceModel::load(&file).unwrap();
    for people in [None, Some(2)] {
        let heard = by_lines(&audio, &lines, people, &mut model, &mut |_| Ok(())).unwrap();
        let who: Vec<usize> = heard
            .lines
            .iter()
            .map(|(_, s)| match s {
                Said::Whole(Some(w)) => *w,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(heard.voices.len(), 2, "{people:?}: {who:?}");
        for (a, b) in voices.iter().zip(&who) {
            for (c, d) in voices.iter().zip(&who) {
                assert_eq!(a == c, b == d, "{people:?}: {who:?}");
            }
        }
        assert!(heard.voices.iter().all(|v| v.as_ref().is_some_and(|(p, _)| p.len() == 256)));
    }
}

#[test]
fn one_voice_is_one_speaker() {
    let dir = tempfile::tempdir().unwrap();
    let Some(file) = model_copy(VOICES, dir.path()) else {
        skipped();
        return;
    };
    let audio = crate::speech::audio::read_file(&fixture_dir().join("two-voices.m4a")).unwrap();
    let daniel: Vec<Line> = fixture_lines()
        .into_iter()
        .zip(turns())
        .filter(|(_, t)| t.voice == "Daniel")
        .map(|(l, _)| l)
        .collect();
    let mut model = VoiceModel::load(&file).unwrap();
    let heard = by_lines(&audio, &daniel, None, &mut model, &mut |_| Ok(())).unwrap();
    assert_eq!(heard.voices.len(), 1, "one voice heard as one speaker");
    let err = two_by_lines(&audio, &daniel, &mut model, &mut |_| Ok(()));
    // Told there are two, the grouping still finds two groups in one voice's lines; the person
    // asked for it, so it is not refused, but a single line is never made a second person
    if let Ok((sides, _)) = err {
        assert!(sides.iter().all(|s| !s.is_empty()));
    }
}

#[tokio::test]
async fn the_whole_path_on_the_fixture_writes_two_speakers_whose_voices_suggest_names_later() {
    let dir = tempfile::tempdir().unwrap();
    let Some(file) = model_copy(VOICES, dir.path()) else {
        skipped();
        return;
    };
    let (_lib_dir, path, library) = sample_library().await;
    let turns = turns();
    for meeting in ["meeting-chat-1", "meeting-chat-2"] {
        let folder = dir.path().join(meeting);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(fixture_dir().join("two-voices.m4a"), folder.join("audio.m4a")).unwrap();
        let pool = raw(&path).await;
        sqlx::query(
            "INSERT INTO meetings (id, title, created_at, updated_at, folder_path, audio_state)
             VALUES (?, 'Bench chat', '2026-11-20T10:00:00Z', '2026-11-20T10:00:00Z', ?, 'present')",
        )
        .bind(meeting)
        .bind(folder.to_string_lossy().to_string())
        .execute(&pool)
        .await
        .unwrap();
        for (i, t) in turns.iter().enumerate() {
            sqlx::query(
                "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration)
                 VALUES (?, ?, ?, '2026-11-20T10:00:00Z', ?, ?, ?)",
            )
            .bind(format!("{meeting}-{i}"))
            .bind(meeting)
            .bind(&t.text)
            .bind(t.start)
            .bind(t.end)
            .bind(t.end - t.start)
            .execute(&pool)
            .await
            .unwrap();
        }
        let audio = apply::audio_for(&library, meeting).await.unwrap().unwrap();
        let (lines, total) = apply::lines_of(&library, meeting, None).await.unwrap();
        assert_eq!((lines.len(), total), (8, 8));
        let samples = crate::speech::audio::read_file(&audio).unwrap();
        let mut model = VoiceModel::load(&file).unwrap();
        let heard = by_lines(&samples, &lines, None, &mut model, &mut |_| Ok(())).unwrap();
        assert_eq!(library.speakers_detected(meeting, &heard.lines, &heard.voices).await.unwrap(), 2);
        if meeting == "meeting-chat-1" {
            // The first voice is named in the first meeting
            library.name_speaker(meeting, "S1", Some("Robin")).await.unwrap();
        }
    }
    let found = slots(&path, "meeting-chat-2").await;
    assert_eq!(
        found.iter().map(|s| (s.0.as_str(), s.2)).collect::<Vec<_>>(),
        [("S1", Some(256)), ("S2", Some(256))]
    );
    assert_eq!(speaker_of(&path, "meeting-chat-2-0").await.as_deref(), Some("S1"));
    assert_eq!(speaker_of(&path, "meeting-chat-2-1").await.as_deref(), Some("S2"));
    // "Sounds like" in the second meeting: the same voice as Robin
    let like = library.speaker_suggestions("meeting-chat-2").await.unwrap();
    let first = like.iter().find(|s| s.speaker_key == "S1").expect("S1 sounds like someone");
    assert_eq!((first.name.as_str(), first.strength, first.best), ("Robin", "likely", true));
    assert!(like.iter().all(|s| s.speaker_key != "S2" || !s.best));

    // "This is really two people": both speakers put together by hand, then told apart again
    library.speaker_merge("meeting-chat-2", "S2", "S1").await.unwrap();
    let audio = apply::audio_for(&library, "meeting-chat-2").await.unwrap().unwrap();
    let samples = crate::speech::audio::read_file(&audio).unwrap();
    let (theirs, _) = apply::lines_of(&library, "meeting-chat-2", Some("S1")).await.unwrap();
    assert_eq!(theirs.len(), 8);
    let mut model = VoiceModel::load(&file).unwrap();
    let (sides, voices) = two_by_lines(&samples, &theirs, &mut model, &mut |_| Ok(())).unwrap();
    let (new_key, moved) = library
        .speaker_two_people(
            "meeting-chat-2",
            "S1",
            [&sides[0], &sides[1]],
            [voices[0].as_ref(), voices[1].as_ref()],
        )
        .await
        .unwrap();
    assert_eq!(moved, 4);
    for (i, t) in turns.iter().enumerate() {
        let expected = if t.voice == turns[0].voice { "S1" } else { new_key.as_str() };
        assert_eq!(
            speaker_of(&path, &format!("meeting-chat-2-{i}")).await.as_deref(),
            Some(expected),
            "line {i}"
        );
    }
}

// ===== Parity with the earlier app =====

#[derive(serde::Deserialize)]
struct Earlier {
    samples: usize,
    /// How many voices the fixture has, which the "told" grouping was given
    given: usize,
    labels: Vec<usize>,
    labels_given: Vec<usize>,
    prints: Vec<Option<Vec<f32>>>,
    voices: Vec<Option<EarlierVoice>>,
}

#[derive(serde::Deserialize)]
struct EarlierVoice {
    print: Vec<f32>,
    lines: usize,
}

/// The largest difference between two voiceprints, value by value
fn widest(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

/// The bar: every voiceprint value within 0.0005 of the earlier app's. Measured 2026-12-20: the two
/// decoders' samples agree to 2.4e-7 and the sound features are bit for bit the same, but the
/// apps run the model on different ONNX Runtime builds (the earlier app's ort 2.0.0-rc.10, this
/// app's rc.15), which moves values by about 2.5e-4 (measured 2.47e-4 on two voices, 2.53e-4 on three). The stored values are rounded to 5e-7.
const PARITY_BAR: f32 = 5e-4;

/// `tests/speakers/<name>.expected.json` is what the earlier app's own code made of the fixture
/// (its decoder, voice model code and grouping; made by its ignored test
/// `speaker_fixture_expected_for_new_app`). The same lines must get the same speakers, estimated
/// and told the number, and every voiceprint value, of each line and of each kept voice, must be
/// within `PARITY_BAR`.
fn matches_the_earlier_app(name: &str) {
    let dir = tempfile::tempdir().unwrap();
    let Some(file) = model_copy(VOICES, dir.path()) else {
        skipped();
        return;
    };
    let earlier: Earlier =
        serde_json::from_str(&std::fs::read_to_string(fixture_dir().join(format!("{name}.expected.json"))).unwrap()).unwrap();
    let audio = crate::speech::audio::read_file(&fixture_dir().join(format!("{name}.m4a"))).unwrap();
    // Both decoders give the same number of 16 kHz samples, give or take a few at the end
    assert!(
        audio.len().abs_diff(earlier.samples) < 160,
        "{} against {}",
        audio.len(),
        earlier.samples
    );
    let lines = lines_of_fixture(name);
    let mut model = VoiceModel::load(&file).unwrap();
    let measured = super::detect::measure(&audio, &lines, &mut model, &mut |_| Ok(())).unwrap();
    let mut wide = 0.0f32;
    assert_eq!(measured.len(), earlier.prints.len(), "{name}: one voiceprint per stretch");
    for (mine, theirs) in measured.iter().zip(&earlier.prints) {
        match (&mine.print, theirs) {
            (Some(mine), Some(theirs)) => wide = wide.max(widest(mine, theirs)),
            (None, None) => {}
            _ => panic!("a line was measured by one app and not the other"),
        }
    }
    assert!(wide <= PARITY_BAR, "{name}: a voiceprint value differs by {wide}");
    let labels = |people| -> Vec<usize> { super::label::find_speakers(&measured, people).of_line };
    assert_eq!(labels(None), earlier.labels, "{name}, estimated");
    assert_eq!(labels(Some(earlier.given)), earlier.labels_given, "{name}, told {}", earlier.given);
    let found = super::label::find_speakers(&measured, None);
    assert_eq!(found.voices.len(), earlier.voices.len());
    for (mine, theirs) in found.voices.iter().zip(&earlier.voices) {
        let ((print, lines), theirs) = (mine.as_ref().unwrap(), theirs.as_ref().unwrap());
        assert_eq!(*lines, theirs.lines);
        wide = wide.max(widest(print, &theirs.print));
    }
    assert!(wide <= PARITY_BAR, "{name}: a kept voice differs by {wide}");
    eprintln!("parity {name}: {} speakers, widest voiceprint difference {wide:e}", found.count);
}

#[test]
fn the_two_voice_fixture_gives_what_the_earlier_app_gives() {
    matches_the_earlier_app("two-voices");
}

/// Three voices, 14 lines, one of them under a second: the count is found from the eigengap (13
/// lines long enough to steer it), and the short line takes a speaker from its neighbours
#[test]
fn the_three_voice_fixture_gives_what_the_earlier_app_gives() {
    let turns = turns_of("three-voices");
    assert!(
        turns.iter().filter(|t| t.end - t.start >= 1.0).count() >= 10,
        "enough lines for the eigengap"
    );
    assert!(turns.iter().any(|t| t.end - t.start < 1.0), "a line under a second");
    matches_the_earlier_app("three-voices");
    let dir = tempfile::tempdir().unwrap();
    let Some(file) = model_copy(VOICES, dir.path()) else { return };
    let audio = crate::speech::audio::read_file(&fixture_dir().join("three-voices.m4a")).unwrap();
    let mut model = VoiceModel::load(&file).unwrap();
    let heard = by_lines(&audio, &lines_of_fixture("three-voices"), None, &mut model, &mut |_| Ok(())).unwrap();
    assert_eq!(heard.voices.len(), 3, "three voices are three speakers");
}

#[test]
fn stop_while_grouping_leaves_no_result() {
    let dir = tempfile::tempdir().unwrap();
    let Some(file) = model_copy(VOICES, dir.path()) else {
        skipped();
        return;
    };
    let audio = crate::speech::audio::read_file(&fixture_dir().join("two-voices.m4a")).unwrap();
    let mut model = VoiceModel::load(&file).unwrap();
    // Stop pressed while the voices were being grouped: heard at the check after grouping
    let mut grouping = 0;
    let mut progress = |step: super::detect::Step| -> anyhow::Result<()> {
        if step == super::detect::Step::Grouping {
            grouping += 1;
            if grouping == 2 {
                anyhow::bail!(super::detect::STOPPED);
            }
        }
        Ok(())
    };
    let err = by_lines(&audio, &fixture_lines(), None, &mut model, &mut progress).unwrap_err();
    assert_eq!(err.to_string(), super::detect::STOPPED);
}

#[tokio::test]
async fn detection_on_save_reads_another_device_as_the_earlier_app_does() {
    let (_dir, path, library) = sample_library().await;
    library.set_detect_on_save(true).await.unwrap();
    assert!(library.wants_detection_on_save(HERON).await.unwrap());
    // Any origin, even an empty one, is another device (as the earlier app and `change` read it)
    run_sql(&path, &format!("UPDATE meetings SET origin_device = '' WHERE id = '{HERON}'")).await;
    assert!(!library.wants_detection_on_save(HERON).await.unwrap());
    assert!(library
        .speakers_detected(HERON, &[("line-15".into(), Said::Whole(Some(0)))], &[])
        .await
        .is_err());
    let reason = apply::audio_for(&library, HERON).await.unwrap().unwrap_err();
    assert!(reason.contains("another device"), "{reason}");
    library.set_detect_on_save(false).await.unwrap();
    run_sql(&path, &format!("UPDATE meetings SET origin_device = NULL WHERE id = '{HERON}'")).await;
    assert!(!library.wants_detection_on_save(HERON).await.unwrap(), "off by default");
}
