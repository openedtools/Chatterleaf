use super::*;
use crate::recording::db::tests::raw;
use crate::sample::{GARDEN, HERON, PLANTING, POND_MEETING};

async fn sample_library() -> (tempfile::TempDir, std::path::PathBuf, Library) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(crate::data_dir::DATABASE_FILE);
    crate::sample::create(&path).await.unwrap();
    let library = Library::open(&path).await.unwrap();
    (dir, path, library)
}

/// Each line's speaker, in time order
async fn said_by(path: &std::path::Path, meeting: &str) -> Vec<Option<String>> {
    let rows: Vec<(Option<String>,)> = sqlx::query_as("SELECT speaker FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time")
        .bind(meeting)
        .fetch_all(&raw(path).await)
        .await
        .unwrap();
    rows.into_iter().map(|r| r.0).collect()
}

fn keys(all: &[Speaker]) -> Vec<&str> {
    all.iter().map(|s| s.key.as_str()).collect()
}

/// A unit voice pointing mostly along `axis`, with a little of `other`
fn voice(axis: usize, other: usize, mix: f32) -> Vec<f32> {
    let mut v = vec![0.0f32; 8];
    v[axis] = mix;
    v[other] += (1.0 - mix * mix).sqrt();
    v
}

async fn remember(path: &std::path::Path, meeting: &str, key: &str, v: &[f32], lines: i64) {
    sqlx::query("UPDATE meeting_speakers SET voiceprint = ?, voiceprint_lines = ? WHERE meeting_id = ? AND speaker_key = ?")
        .bind(encode_voice(v))
        .bind(lines)
        .bind(meeting)
        .bind(key)
        .execute(&raw(path).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn speakers_are_added_with_the_next_number_and_removed_leaving_their_lines() {
    let (_dir, path, library) = sample_library().await;
    let all = library.speakers(POND_MEETING).await.unwrap();
    assert_eq!(keys(&all), ["S1", "S2", "S3"]);
    assert_eq!(all[0].name.as_deref(), Some("Sam"));
    assert_eq!(all.iter().map(|s| s.lines).sum::<i64>(), 11);
    assert_eq!(library.speaker_add(POND_MEETING).await.unwrap(), "S4");
    assert_eq!(keys(&library.speakers(POND_MEETING).await.unwrap()), ["S1", "S2", "S3", "S4"]);

    library.speaker_remove(POND_MEETING, "S3").await.unwrap();
    let after = said_by(&path, POND_MEETING).await;
    assert_eq!(after.iter().filter(|s| s.is_none()).count(), 3, "S3's lines stay, with no speaker");
    assert_eq!(keys(&library.speakers(POND_MEETING).await.unwrap()), ["S1", "S2", "S4"]);
    // The next one still counts up from the highest number
    assert_eq!(library.speaker_add(POND_MEETING).await.unwrap(), "S5");
    assert!(library.speaker_remove(POND_MEETING, "S9").await.is_err());
    assert!(library.speaker_remove(POND_MEETING, "mic").await.is_err());
}

#[tokio::test]
async fn merging_moves_every_line_keeps_a_name_and_blends_the_voices() {
    let (_dir, path, library) = sample_library().await;
    // An unnamed speaker merged into a named one, and the other way round
    let extra = library.speaker_add(POND_MEETING).await.unwrap();
    library
        .set_line_speaker(POND_MEETING, &line_ids(&path, POND_MEETING).await[0], &extra)
        .await
        .unwrap();
    remember(&path, POND_MEETING, "S1", &voice(0, 1, 1.0), 3).await;
    remember(&path, POND_MEETING, &extra, &voice(1, 0, 1.0), 1).await;
    library.speaker_merge(POND_MEETING, "S1", &extra).await.unwrap();
    let all = library.speakers(POND_MEETING).await.unwrap();
    assert_eq!(keys(&all), ["S2", "S3", "S4"]);
    let s4 = &all[2];
    assert_eq!(s4.name.as_deref(), Some("Sam"), "the name came with the merged speaker");
    assert_eq!(s4.lines, 4);
    let (bytes, lines): (Vec<u8>, i64) =
        sqlx::query_as("SELECT voiceprint, voiceprint_lines FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = 'S4'")
            .bind(POND_MEETING)
            .fetch_one(&raw(&path).await)
            .await
            .unwrap();
    let blended = decode_voice(&bytes);
    assert_eq!(lines, 4);
    assert!(
        (blended[0] - 0.9487).abs() < 0.001 && (blended[1] - 0.3162).abs() < 0.001,
        "{blended:?}"
    );
    // Into a named speaker: that name stays
    library.speaker_merge(POND_MEETING, "S2", "S3").await.unwrap();
    let all = library.speakers(POND_MEETING).await.unwrap();
    assert_eq!(keys(&all), ["S3", "S4"]);
    assert_eq!(all[0].name.as_deref(), Some("Lou"));
    assert!(library.speaker_merge(POND_MEETING, "S3", "S3").await.is_err());
    assert!(library.speaker_merge(POND_MEETING, "S2", "S3").await.is_err(), "S2 is gone");
}

async fn line_ids(path: &std::path::Path, meeting: &str) -> Vec<String> {
    let rows: Vec<(String,)> = sqlx::query_as("SELECT id FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time")
        .bind(meeting)
        .fetch_all(&raw(path).await)
        .await
        .unwrap();
    rows.into_iter().map(|r| r.0).collect()
}

#[tokio::test]
async fn splitting_gives_a_speakers_lines_from_a_chosen_line_on_to_a_new_speaker() {
    let (_dir, path, library) = sample_library().await;
    let ids = line_ids(&path, POND_MEETING).await;
    let before = said_by(&path, POND_MEETING).await;
    // S1 speaks at lines 0, 3, 5 and 8: split from line 5, keeping a line given by hand
    library.set_line_speaker(POND_MEETING, &ids[8], "S1").await.unwrap();
    assert!(
        library.speaker_split(POND_MEETING, &ids[0]).await.is_err(),
        "nothing before the first line"
    );
    let (key, moved) = library.speaker_split(POND_MEETING, &ids[5]).await.unwrap();
    assert_eq!((key.as_str(), moved), ("S4", 1));
    let after = said_by(&path, POND_MEETING).await;
    for (i, (b, a)) in before.iter().zip(&after).enumerate() {
        let expected = if i == 5 { Some("S4") } else { b.as_deref() };
        assert_eq!(a.as_deref(), expected, "line {i}");
    }
    let all = library.speakers(POND_MEETING).await.unwrap();
    assert_eq!(all.last().unwrap().name, None, "the new speaker has no name yet");
    // From a line given by hand: that line moves too
    let (key, moved) = library.speaker_split(POND_MEETING, &ids[8]).await.unwrap();
    assert_eq!((key.as_str(), moved), ("S5", 1));
}

#[tokio::test]
async fn sounds_like_suggests_people_whose_remembered_voice_is_close() {
    let (_dir, path, library) = sample_library().await;
    // Lou's voice is remembered from the planting plan, Sam's from the pond committee
    remember(&path, PLANTING, "S1", &voice(0, 1, 0.95), 5).await;
    remember(&path, POND_MEETING, "S1", &voice(2, 3, 1.0), 5).await;
    // The heron meeting's unnamed speaker sounds most like Lou
    remember(&path, HERON, "S1", &voice(0, 1, 1.0), 2).await;
    let s = library.speaker_suggestions(HERON).await.unwrap();
    assert_eq!(s.len(), 1);
    assert_eq!(
        (s[0].name.as_str(), s[0].strength, s[0].best, s[0].meetings),
        ("Lou", "likely", true, 1)
    );
    // A voice only somewhat like Lou's is "possible"; one like nobody gets nothing
    remember(&path, HERON, "S1", &voice(0, 4, 0.6), 2).await;
    let s = library.speaker_suggestions(HERON).await.unwrap();
    assert_eq!(s[0].strength, "possible");
    remember(&path, HERON, "S1", &voice(5, 6, 1.0), 2).await;
    assert!(library.speaker_suggestions(HERON).await.unwrap().is_empty());
    // Named speakers get no suggestions; a voice of another length is never compared
    remember(&path, HERON, "S1", &[1.0, 0.0], 2).await;
    assert!(library.speaker_suggestions(HERON).await.unwrap().is_empty());
    assert!(library.speaker_suggestions(POND_MEETING).await.unwrap().is_empty());
}

#[tokio::test]
async fn people_merge_with_their_notes_and_this_is_me_moves_with_them() {
    let (_dir, path, library) = sample_library().await;
    library.person_notes("person-lou", "Runs the seed swap.").await.unwrap();
    library.person_notes("person-priya", "Knows the plumber.").await.unwrap();
    library.person_set_me(Some("person-lou")).await.unwrap();
    library.people_merge("person-lou", "person-priya").await.unwrap();
    let page = library.person_page("person-priya").await.unwrap().unwrap();
    assert_eq!(
        page.notes.as_deref(),
        Some("Knows the plumber.\n\nNotes kept for Lou: Runs the seed swap.")
    );
    assert!(page.is_me);
    assert!(library.person_page("person-lou").await.unwrap().is_none());
    // Every meeting Lou spoke in is now Priya's
    let people = library.people().await.unwrap();
    let priya = people.iter().find(|p| p.id == "person-priya").unwrap();
    assert_eq!(priya.meetings, 2);
    assert!(library.people_merge("person-priya", "person-priya").await.is_err());

    // One "me" at most; None clears it
    library.person_set_me(Some("person-sam")).await.unwrap();
    let me: Vec<(String,)> = sqlx::query_as("SELECT id FROM people WHERE is_me = 1")
        .fetch_all(&raw(&path).await)
        .await
        .unwrap();
    assert_eq!(me, [("person-sam".to_string(),)]);
    library.person_set_me(None).await.unwrap();
    assert!(library.people().await.unwrap().iter().all(|p| !p.is_me));

    // Blank notes are none; too long is refused
    library.person_notes("person-sam", "  ").await.unwrap();
    assert_eq!(library.person_page("person-sam").await.unwrap().unwrap().notes, None);
    assert!(library.person_notes("person-sam", &"a".repeat(NOTES_CHARS + 1)).await.is_err());
}

#[tokio::test]
async fn people_from_another_device_are_changed_there() {
    let (_dir, path, library) = sample_library().await;
    sqlx::query("UPDATE people SET origin_device = 'device-b' WHERE id = 'person-sam'")
        .execute(&raw(&path).await)
        .await
        .unwrap();
    for e in [
        library.people_merge("person-sam", "person-lou").await.unwrap_err(),
        library.people_merge("person-lou", "person-sam").await.unwrap_err(),
        library.person_set_me(Some("person-sam")).await.unwrap_err(),
        library.person_notes("person-sam", "x").await.unwrap_err(),
    ] {
        assert!(e.to_string().contains("another device"), "{e}");
    }
    assert!(library.person_page("person-sam").await.unwrap().unwrap().elsewhere);
    // Someone from another device marked as you: nobody here can take it, nor clear it
    sqlx::query("UPDATE people SET is_me = 1 WHERE id = 'person-sam'")
        .execute(&raw(&path).await)
        .await
        .unwrap();
    assert!(library.person_set_me(Some("person-lou")).await.is_err());
    assert!(library.person_set_me(None).await.is_err());
    let (me,): (i64,) = sqlx::query_as("SELECT is_me FROM people WHERE id = 'person-sam'")
        .fetch_one(&raw(&path).await)
        .await
        .unwrap();
    assert_eq!(me, 1);
}

#[tokio::test]
async fn a_person_named_in_another_devices_meeting_is_merged_there() {
    let (_dir, path, library) = sample_library().await;
    sqlx::query("UPDATE meetings SET origin_device = 'device-b' WHERE id = ?")
        .bind(PLANTING)
        .execute(&raw(&path).await)
        .await
        .unwrap();
    let e = library.people_merge("person-lou", "person-priya").await.unwrap_err();
    assert!(e.to_string().contains("another device"), "{e}");
    // The other way round moves only this computer's meetings, and their time moves
    let before: (String,) = sqlx::query_as("SELECT CAST(updated_at AS TEXT) FROM meetings WHERE id = ?")
        .bind(POND_MEETING)
        .fetch_one(&raw(&path).await)
        .await
        .unwrap();
    library.people_merge("person-priya", "person-lou").await.unwrap();
    let after: (String,) = sqlx::query_as("SELECT CAST(updated_at AS TEXT) FROM meetings WHERE id = ?")
        .bind(POND_MEETING)
        .fetch_one(&raw(&path).await)
        .await
        .unwrap();
    assert_ne!(before, after);
}

#[tokio::test]
async fn a_persons_page_shows_what_they_said_and_their_folder() {
    let (_dir, path, library) = sample_library().await;
    let page = library.person_page("person-lou").await.unwrap().unwrap();
    // The pond committee is the newest: its lines first, in time order
    assert_eq!(page.lines.len(), 4);
    assert_eq!(page.lines[0].meeting_id, POND_MEETING);
    assert!(page.lines.windows(2).take(2).all(|w| w[0].start < w[1].start));
    assert_eq!(page.lines[3].meeting_id, PLANTING);
    assert!(!page.voice);
    remember(&path, PLANTING, "S1", &voice(0, 1, 1.0), 5).await;
    assert!(library.person_page("person-lou").await.unwrap().unwrap().voice);
    assert_eq!(library.person_forget_voice("person-lou").await.unwrap(), 1);
    assert!(!library.person_page("person-lou").await.unwrap().unwrap().voice);

    let folders = library.people_folders().await.unwrap();
    assert!(folders.iter().all(|f| f.folder_id.as_deref() == Some(GARDEN)), "{folders:?}");
    assert_eq!(folders.len(), 3);
}

#[test]
fn a_name_in_a_refusal_is_for_the_person_never_the_log() {
    let refusal = anyhow!("Priya Example is named in meetings recorded on another device, so they can only be merged there.");
    let logged = commands::for_log(&refusal);
    assert!(!logged.contains("Priya"), "{logged}");
    let broken = anyhow::Error::from(sqlx::Error::PoolClosed);
    assert_ne!(commands::for_log(&broken), logged, "a library that cannot be read is told apart");
}
