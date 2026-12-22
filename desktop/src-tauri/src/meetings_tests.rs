//! Tests for `meetings`: every write, on the fictional sample library, read back as the earlier
//! app reads it.

use super::*;
use crate::recording::db::tests::{raw, sample_library};
use crate::sample;

struct Lib {
    dir: tempfile::TempDir,
    path: PathBuf,
    library: Library,
    roots: Vec<PathBuf>,
}

async fn lib() -> Lib {
    let (dir, path) = sample_library().await;
    let library = Library::open(&path).await.unwrap();
    let roots = vec![dir.path().join("recordings")];
    std::fs::create_dir_all(&roots[0]).unwrap();
    Lib { dir, path, library, roots }
}

/// A recording folder as the apps leave one: audio, a checkpoint piece, transcript and metadata
fn recording_folder(root: &Path, name: &str) -> PathBuf {
    let folder = root.join(name);
    std::fs::create_dir_all(folder.join(".checkpoints")).unwrap();
    for f in ["audio.mp4", "metadata.json", "transcripts.json", ".checkpoints/chunk_00000.wav"] {
        std::fs::write(folder.join(f), b"made up").unwrap();
    }
    folder
}

async fn give_folder(lib: &Lib, id: &str, folder: &Path) {
    // A finished recording, as the save leaves it
    sqlx::query("UPDATE meetings SET folder_path = ?, audio_state = 'present', finalized_at = COALESCE(finalized_at, '2026-12-01T00:00:00Z') WHERE id = ?")
        .bind(folder.to_string_lossy().as_ref())
        .bind(id)
        .execute(lib.library.writer().await.unwrap())
        .await
        .unwrap();
}

async fn count(lib: &Lib, table: &str, id: &str) -> i64 {
    let column = if table == "meetings" { "id" } else { "meeting_id" };
    let (n,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table} WHERE {column} = ?")))
        .bind(id)
        .fetch_one(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    n
}

async fn exec(lib: &Lib, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_string())).execute(lib.library.writer().await.unwrap()).await.unwrap();
}

#[test]
fn names_are_one_line_and_not_empty() {
    assert_eq!(clean_title("  Pond\n  planning\t").unwrap(), "Pond planning");
    assert!(clean_title(" \n ").is_err());
    assert!(clean_title(&"a".repeat(301)).is_err());
    assert_eq!(clean_title(&"a".repeat(300)).unwrap().len(), 300);
}

#[tokio::test]
async fn a_new_meeting_has_no_recording_and_is_read_by_the_earlier_app() {
    let lib = lib().await;
    let made = lib.library.meeting_create("Meeting, 20 Dec 2026 09:05", None).await.unwrap();
    assert!(made.meeting.id.starts_with("meeting-"));
    assert_eq!(made.problem, None);
    let pool = raw(&lib.path).await;
    // The earlier app's defaults: audio mode, no audio, no folder
    let (title, folder, mode, state, _created, _updated): (
        String,
        Option<String>,
        String,
        String,
        chrono::DateTime<chrono::Utc>,
        chrono::DateTime<chrono::Utc>,
    ) = sqlx::query_as("SELECT title, folder_path, mode, audio_state, created_at, updated_at FROM meetings WHERE id = ?")
        .bind(&made.meeting.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (title.as_str(), folder, mode.as_str(), state.as_str()),
        ("Meeting, 20 Dec 2026 09:05", None, "audio", "none")
    );
    pool.close().await;
    let listing = lib.library.listing().await.unwrap();
    assert_eq!(listing.meetings[0].id, made.meeting.id, "newest first");
}

#[tokio::test]
async fn a_new_meeting_in_a_folder_is_filed_or_made_unfiled_with_the_reason() {
    let lib = lib().await;
    let made = lib.library.meeting_create("Seeds", Some(sample::POND)).await.unwrap();
    assert_eq!(made.meeting.folder_id.as_deref(), Some(sample::POND));
    assert_eq!(
        lib.library.meeting(&made.meeting.id).await.unwrap().unwrap().folder.unwrap().id,
        sample::POND
    );
    let made = lib.library.meeting_create("Seeds", Some("folder-gone")).await.unwrap();
    assert_eq!(made.meeting.folder_id, None);
    assert!(made.problem.unwrap().starts_with("The meeting was made, but"));
    assert_eq!(count(&lib, "meetings", &made.meeting.id).await, 1);
    assert!(lib.library.meeting_create("  ", None).await.is_err());
}

#[tokio::test]
async fn a_rename_sets_the_title_and_time_on_any_device_meeting() {
    let lib = lib().await;
    exec(
        &lib,
        "UPDATE meetings SET origin_device = 'dev-other', updated_at = '2026-01-01T00:00:00Z' WHERE id = 'meeting-heron'",
    )
    .await;
    assert_eq!(
        lib.library.meeting_rename(sample::HERON, " Heron  walk ").await.unwrap(),
        "Heron walk"
    );
    let (title, updated): (String, String) = sqlx::query_as("SELECT title, updated_at FROM meetings WHERE id = ?")
        .bind(sample::HERON)
        .fetch_one(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    assert_eq!(title, "Heron walk");
    assert!(updated.starts_with("20") && updated != "2026-01-01T00:00:00Z");
    assert_eq!(
        lib.library.meeting_rename(sample::HERON, "").await.unwrap_err().to_string(),
        "Type a name for the meeting."
    );
    assert_eq!(
        lib.library
            .meeting_rename(sample::BEING_DELETED, "x")
            .await
            .unwrap_err()
            .to_string(),
        NOT_THERE
    );
}

#[tokio::test]
async fn an_empty_new_meeting_goes_and_one_with_anything_in_it_stays() {
    let lib = lib().await;
    let title = "Meeting, 20 Dec 2026 09:05";
    let empty = lib.library.meeting_create(title, None).await.unwrap().meeting.id;
    // Notes with only spaces count as none
    sqlx::query("INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?, '[]', ' \n\t ', '2026-12-20T09:00:00Z')")
        .bind(&empty)
        .execute(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    // Another title is not this one's default
    assert!(!lib.library.meeting_discard_empty(&empty, "Other").await.unwrap());
    assert!(lib.library.meeting_discard_empty(&empty, title).await.unwrap());
    assert_eq!(count(&lib, "meetings", &empty).await, 0);
    assert_eq!(count(&lib, "meeting_user_notes", &empty).await, 0);

    let typed = lib.library.meeting_create(title, None).await.unwrap().meeting.id;
    sqlx::query("INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?, '[]', 'Bring seeds', '2026-12-20T09:00:00Z')")
        .bind(&typed)
        .execute(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    assert!(!lib.library.meeting_discard_empty(&typed, title).await.unwrap());

    let filed = lib.library.meeting_create(title, Some(sample::POND)).await.unwrap().meeting.id;
    assert!(!lib.library.meeting_discard_empty(&filed, title).await.unwrap());

    let renamed = lib.library.meeting_create(title, None).await.unwrap().meeting.id;
    lib.library.meeting_rename(&renamed, "Seed swap").await.unwrap();
    assert!(!lib.library.meeting_discard_empty(&renamed, title).await.unwrap());

    let synced = lib.library.meeting_create(title, None).await.unwrap().meeting.id;
    exec(
        &lib,
        &format!("UPDATE meetings SET origin_device = 'dev-other' WHERE id = '{synced}'"),
    )
    .await;
    assert!(!lib.library.meeting_discard_empty(&synced, title).await.unwrap());

    // A meeting with lines is never empty
    assert!(!lib
        .library
        .meeting_discard_empty(sample::HERON, "Heron sighting follow-up")
        .await
        .unwrap());
    for id in [&typed, &filed, &renamed, &synced] {
        assert_eq!(count(&lib, "meetings", id).await, 1);
    }
}

#[tokio::test]
async fn a_new_meeting_with_anything_at_all_in_it_is_never_discarded() {
    let lib = lib().await;
    let title = "Meeting, 20 Dec 2026 09:05";
    let mut kept = Vec::new();
    // Notes with only blocks (a picture), topics
    for sql in [
        "INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES ('{id}', '[{\"type\":\"image\"}]', '', '2026-12-20T09:00:00Z')",
        "INSERT INTO meeting_topics (meeting_id, topic, source, created_at) VALUES ('{id}', 'seeds', 'person', '2026-12-20T09:00:00Z')",
    ] {
        let id = lib.library.meeting_create(title, None).await.unwrap().meeting.id;
        exec(&lib, &sql.replace("{id}", &id)).await;
        assert!(!lib.library.meeting_discard_empty(&id, title).await.unwrap(), "{sql}");
        kept.push(id);
    }
    // Being recorded into right now
    let id = lib.library.meeting_create(title, None).await.unwrap().meeting.id;
    {
        let _starting = starting_into(&id);
        assert!(!lib.library.meeting_discard_empty(&id, title).await.unwrap());
    }
    assert!(lib.library.meeting_discard_empty(&id, title).await.unwrap());
    for id in &kept {
        assert_eq!(count(&lib, "meetings", id).await, 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recording_that_cannot_start_gives_the_notes_meeting_back_its_record() {
    let lib = lib().await;
    let id = lib
        .library
        .meeting_create("Meeting, 20 Dec 2026 09:05", None)
        .await
        .unwrap()
        .meeting
        .id;
    let folder = lib.roots[0].join("Meeting");
    std::fs::create_dir_all(folder.join(crate::recording::checkpoint::CHECKPOINT_DIR)).unwrap();
    std::fs::write(folder.join(crate::recording::session::LOCK_FILE), b"").unwrap();
    std::fs::write(folder.join("metadata.json"), b"{}").unwrap();
    exec(
        &lib,
        &format!("UPDATE meetings SET mode = 'notes', kind = 'one_on_one' WHERE id = '{id}'"),
    )
    .await;
    let before = lib.library.recording_adopt(&id, &folder.to_string_lossy()).await.unwrap();
    lib.library.recording_mark(&id, true, None).await.unwrap();
    let rt = tokio::runtime::Handle::current();
    tokio::task::block_in_place(|| crate::recording::session::undo_into(&lib.library, &rt, &folder, &id, &before));
    assert!(!folder.exists());
    assert!(lib.library.record_into_prepare(&id).await.unwrap().is_ok());
    // The kind and mode the start changed are put back too
    let pool = lib.library.writer().await.unwrap();
    let (mode, kind): (Option<String>, Option<String>) = sqlx::query_as("SELECT mode, kind FROM meetings WHERE id = ?")
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(mode.as_deref(), Some("notes"));
    assert_eq!(kind.as_deref(), Some("one_on_one"));
}

#[tokio::test]
async fn deleting_removes_every_row_and_only_the_recordings_own_files() {
    let lib = lib().await;
    let folder = recording_folder(&lib.roots[0], "Pond committee");
    std::fs::write(folder.join("my photo.jpg"), b"the person's own").unwrap();
    give_folder(&lib, sample::POND_MEETING, &folder).await;
    assert_eq!(count(&lib, "meeting_user_notes", sample::POND_MEETING).await, 1);
    // A part kept apart in its own folder goes too
    let apart = recording_folder(&lib.roots[0], "Pond committee, part 2");
    std::fs::write(apart.join("metadata.json"), r#"{"version":"1.0","meeting_id":null,"meeting_name":null,"created_at":"2026-11-12T11:00:00Z","completed_at":null,"duration_seconds":null,"devices":{"microphone":null,"system_audio":null},"audio_file":"audio.mp4","transcript_file":"transcripts.json","sample_rate":48000,"status":"completed"}"#).unwrap();
    sqlx::query("INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at, joined, part_folder) VALUES (?, 2, 1920, '2026-11-12T11:00:00Z', 0, ?)")
        .bind(sample::POND_MEETING)
        .bind(apart.to_string_lossy().as_ref())
        .execute(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    assert_eq!(
        lib.library.meeting_delete(sample::POND_MEETING, &lib.roots).await.unwrap(),
        Deleted::Gone
    );
    for table in [
        "meetings",
        "transcripts",
        "summary_processes",
        "meeting_speakers",
        "meeting_user_notes",
        "meeting_parts",
    ] {
        assert_eq!(count(&lib, table, sample::POND_MEETING).await, 0, "{table}");
    }
    // People stay
    let (people,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM people")
        .fetch_one(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    assert_eq!(people, 3);
    // The person's own file and so its folder stay; ours are gone
    let left: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["my photo.jpg"]);
    assert!(!apart.exists());
}

#[tokio::test]
async fn deleting_leaves_a_shared_or_unmarked_folder_alone() {
    let lib = lib().await;
    let shared = recording_folder(&lib.roots[0], "Shared");
    give_folder(&lib, sample::HERON, &shared).await;
    give_folder(&lib, sample::LILY_PADS, &shared).await;
    assert_eq!(lib.library.meeting_delete(sample::HERON, &lib.roots).await.unwrap(), Deleted::Gone);
    assert!(shared.join("audio.mp4").exists());

    let plain = lib.roots[0].join("Not ours");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("audio.mp4"), b"someone else's").unwrap();
    give_folder(&lib, sample::PLANTING, &plain).await;
    assert_eq!(
        lib.library.meeting_delete(sample::PLANTING, &lib.roots).await.unwrap(),
        Deleted::Gone
    );
    assert!(plain.join("audio.mp4").exists());
}

#[tokio::test]
async fn another_devices_meeting_and_one_being_recorded_are_refused_before_anything_changes() {
    let lib = lib().await;
    exec(&lib, "UPDATE meetings SET origin_device = 'dev-other' WHERE id = 'meeting-heron'").await;
    assert_eq!(
        lib.library.meeting_delete(sample::HERON, &lib.roots).await.unwrap_err().to_string(),
        ELSEWHERE_DELETE
    );
    let folder = recording_folder(&lib.roots[0], "Going");
    std::fs::write(folder.join(crate::recording::session::LOCK_FILE), b"").unwrap();
    give_folder(&lib, sample::LILY_PADS, &folder).await;
    assert_eq!(
        lib.library
            .meeting_delete(sample::LILY_PADS, &lib.roots)
            .await
            .unwrap_err()
            .to_string(),
        BUSY
    );
    let (marked,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM meetings WHERE delete_requested_at IS NOT NULL AND id IN ('meeting-heron', 'meeting-lily-pads')",
    )
    .fetch_one(lib.library.writer().await.unwrap())
    .await
    .unwrap();
    assert_eq!(marked, 0);
    assert!(folder.join("audio.mp4").exists());
    assert!(lib.library.meeting_delete("meeting-none", &lib.roots).await.is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_in_use_leaves_the_meeting_being_deleted_and_hidden_until_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let lib = lib().await;
    let folder = recording_folder(&lib.roots[0], "Locked");
    give_folder(&lib, sample::SHOW_PREP, &folder).await;
    // A folder whose files cannot be removed stands in for a file held open on Windows
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    assert_eq!(
        lib.library.meeting_delete(sample::SHOW_PREP, &lib.roots).await.unwrap(),
        Deleted::Waiting
    );
    assert_eq!(count(&lib, "meetings", sample::SHOW_PREP).await, 1);
    // The audio and the markers that say the folder is ours are both still there for the retry
    assert!(folder.join("audio.mp4").exists() && folder.join("metadata.json").exists());
    assert!(lib
        .library
        .listing()
        .await
        .unwrap()
        .meetings
        .iter()
        .all(|m| m.id != sample::SHOW_PREP));
    assert_eq!(lib.library.meeting(sample::SHOW_PREP).await.unwrap(), None);
    // Free again: the retry finishes it, and the sample's own waiting meeting too
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(lib.library.retry_deletes(&lib.roots).await.unwrap(), 2);
    assert_eq!(count(&lib, "meetings", sample::SHOW_PREP).await, 0);
    assert_eq!(count(&lib, "meetings", sample::BEING_DELETED).await, 0);
    assert!(!folder.exists());
}

#[tokio::test]
async fn a_folder_that_cannot_be_reached_waits() {
    let lib = lib().await;
    let away = lib.dir.path().join("Not attached").join("Rec");
    give_folder(&lib, sample::HERON, &away).await;
    assert_eq!(
        lib.library.meeting_delete(sample::HERON, &lib.roots).await.unwrap(),
        Deleted::Waiting
    );
    assert_eq!(count(&lib, "transcripts", sample::HERON).await, 1);
}

#[tokio::test]
async fn pages_of_lines_follow_the_meetings_order_and_open_says_how_many() {
    let lib = lib().await;
    let all = lib.library.meeting(sample::POND_MEETING).await.unwrap().unwrap().segments;
    // Page after page, each after the last line read
    let opened = lib.library.meeting_open(sample::POND_MEETING, 3).await.unwrap().unwrap();
    assert_eq!(opened.meeting.segments, all[..3]);
    let mut paged = opened.meeting.segments.clone();
    let mut next = opened.next.clone();
    while let Some(after) = next {
        let page = lib.library.lines_after(sample::POND_MEETING, &after, 4).await.unwrap();
        paged.extend(page.lines);
        next = page.next;
    }
    assert_eq!(paged, all);
    // A line read already taken away meanwhile (a merge, an undo): the next page skips nothing
    let first = lib
        .library
        .lines_after(sample::POND_MEETING, opened.next.as_ref().unwrap(), 2)
        .await
        .unwrap();
    exec(
        &lib,
        &format!("DELETE FROM transcripts WHERE id IN ('{}', '{}')", all[0].id, all[1].id),
    )
    .await;
    let second = lib
        .library
        .lines_after(sample::POND_MEETING, first.next.as_ref().unwrap(), 2)
        .await
        .unwrap();
    assert_eq!(second.lines, all[5..7]);
    assert_eq!(opened.total_lines, all.len() as i64);
    assert!(opened.parts.is_empty());
    assert_eq!(opened.audio.state, "none");
    assert!(lib.library.meeting_open(sample::BEING_DELETED, 3).await.unwrap().is_none());
}

#[tokio::test]
async fn parts_say_where_and_when_each_was_recorded() {
    let lib = lib().await;
    exec(&lib, "INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at) VALUES ('meeting-pond-committee', 3, 2500.5, '2026-11-13 09:00:00'), ('meeting-pond-committee', 2, 1920, '2026-11-12T11:00:00Z')").await;
    let parts = lib.library.meeting_parts(sample::POND_MEETING).await.unwrap();
    assert_eq!(
        parts,
        [
            Part {
                part: 2,
                offset_s: 1920.0,
                started_at: Some("2026-11-12T11:00:00.000Z".into())
            },
            Part {
                part: 3,
                offset_s: 2500.5,
                started_at: Some("2026-11-13T09:00:00.000Z".into())
            },
        ]
    );
}

#[tokio::test]
async fn keep_this_one_and_delete_audio_now() {
    let lib = lib().await;
    let folder = recording_folder(&lib.roots[0], "Lily");
    give_folder(&lib, sample::LILY_PADS, &folder).await;
    exec(&lib, "UPDATE meetings SET audio_retention = 'd7', audio_expires_at = '2027-01-01T00:00:00Z', finalized_at = '2026-12-01T00:00:00Z' WHERE id = 'meeting-lily-pads'").await;
    lib.library.meeting_keep_audio(sample::LILY_PADS).await.unwrap();
    let audio = lib.library.meeting_audio(sample::LILY_PADS).await.unwrap().unwrap();
    assert_eq!(
        (audio.retention.as_deref(), audio.expires_at.as_deref(), audio.state.as_str()),
        (Some("keep"), None, "present")
    );
    // No audio, nothing to keep
    assert!(lib.library.meeting_keep_audio(sample::HERON).await.is_err());

    assert_eq!(
        lib.library.meeting_delete_audio(sample::LILY_PADS, &lib.roots).await.unwrap(),
        AudioDeleted::Deleted
    );
    let audio = lib.library.meeting_audio(sample::LILY_PADS).await.unwrap().unwrap();
    assert_eq!(audio.state, "deleted");
    assert!(audio.deleted_at.is_some());
    assert!(!folder.join("audio.mp4").exists());
    assert!(folder.join("transcripts.json").exists() && folder.join("metadata.json").exists());
    assert_eq!(count(&lib, "transcripts", sample::LILY_PADS).await, 1);
}

#[tokio::test]
async fn delete_audio_now_refuses_an_unfinished_or_unrecovered_recording() {
    let lib = lib().await;
    // Not finalized (still being saved, or left unfinished): refused, nothing removed
    let folder = recording_folder(&lib.roots[0], "Lily");
    give_folder(&lib, sample::LILY_PADS, &folder).await;
    exec(&lib, "UPDATE meetings SET finalized_at = NULL WHERE id = 'meeting-lily-pads'").await;
    assert_eq!(
        lib.library.meeting_delete_audio(sample::LILY_PADS, &lib.roots).await.unwrap(),
        AudioDeleted::Unfinished
    );
    assert!(folder.join("audio.mp4").exists());
    // Finalized, but only the checkpoint pieces hold its sound (never joined): refused too
    let pieces_only = recording_folder(&lib.roots[0], "Planting");
    std::fs::remove_file(pieces_only.join("audio.mp4")).unwrap();
    give_folder(&lib, sample::PLANTING, &pieces_only).await;
    exec(
        &lib,
        "UPDATE meetings SET finalized_at = '2026-12-01T00:00:00Z' WHERE id = 'meeting-planting-plan'",
    )
    .await;
    assert_eq!(
        lib.library.meeting_delete_audio(sample::PLANTING, &lib.roots).await.unwrap(),
        AudioDeleted::Unfinished
    );
    assert!(pieces_only.join(".checkpoints").join("chunk_00000.wav").exists());
}

#[tokio::test]
async fn delete_audio_now_sees_a_folder_shared_as_another_meetings_part() {
    let lib = lib().await;
    let folder = recording_folder(&lib.roots[0], "Lily");
    give_folder(&lib, sample::LILY_PADS, &folder).await;
    sqlx::query("INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at, joined, silence_before, part_folder) VALUES (?, 2, 540, '2026-07-19T10:00:00Z', 0, 0, ?)")
        .bind(sample::HERON)
        .bind(folder.to_string_lossy().to_string())
        .execute(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    assert_eq!(
        lib.library.meeting_delete_audio(sample::LILY_PADS, &lib.roots).await.unwrap(),
        AudioDeleted::Shared
    );
    assert!(folder.join("audio.mp4").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn delete_audio_now_refuses_a_path_through_a_link() {
    let lib = lib().await;
    let real = recording_folder(&lib.roots[0], "Lily");
    std::os::unix::fs::symlink(&lib.roots[0], lib.roots[0].join("alias")).unwrap();
    let through = lib.roots[0].join("alias").join("Lily");
    give_folder(&lib, sample::LILY_PADS, &through).await;
    assert_eq!(
        lib.library.meeting_delete_audio(sample::LILY_PADS, &lib.roots).await.unwrap(),
        AudioDeleted::Outside
    );
    assert!(real.join("audio.mp4").exists());
}

#[tokio::test]
async fn delete_audio_now_takes_a_part_kept_apart_too() {
    let lib = lib().await;
    let folder = recording_folder(&lib.roots[0], "Lily");
    let apart = recording_folder(&lib.roots[0], "Lily, part 2");
    give_folder(&lib, sample::LILY_PADS, &folder).await;
    exec(
        &lib,
        "UPDATE meetings SET finalized_at = '2026-12-01T00:00:00Z' WHERE id = 'meeting-lily-pads'",
    )
    .await;
    sqlx::query("INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at, joined, silence_before, part_folder) VALUES (?, 2, 540, '2026-07-19T10:00:00Z', 0, 0, ?)")
        .bind(sample::LILY_PADS)
        .bind(apart.to_string_lossy().to_string())
        .execute(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    std::fs::write(apart.join("metadata.json"), r#"{"version":"1.0","meeting_id":null,"meeting_name":null,"created_at":"2026-07-19T10:00:00Z","completed_at":null,"duration_seconds":null,"devices":{"microphone":null,"system_audio":null},"audio_file":"audio.mp4","transcript_file":"transcripts.json","sample_rate":48000,"status":"completed"}"#).unwrap();
    assert_eq!(
        lib.library.meeting_delete_audio(sample::LILY_PADS, &lib.roots).await.unwrap(),
        AudioDeleted::Deleted
    );
    assert!(!folder.join("audio.mp4").exists());
    assert!(!apart.join("audio.mp4").exists());
    assert!(apart.join("transcripts.json").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn delete_audio_now_with_a_file_in_use_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let lib = lib().await;
    let folder = recording_folder(&lib.roots[0], "Lily");
    give_folder(&lib, sample::LILY_PADS, &folder).await;
    exec(
        &lib,
        "UPDATE meetings SET audio_retention = 'keep', audio_expires_at = NULL WHERE id = 'meeting-lily-pads'",
    )
    .await;
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let outcome = lib.library.meeting_delete_audio(sample::LILY_PADS, &lib.roots).await.unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(outcome, AudioDeleted::Waiting);
    let audio = lib.library.meeting_audio(sample::LILY_PADS).await.unwrap().unwrap();
    assert_eq!(
        (audio.state.as_str(), audio.retention.as_deref(), audio.expires_at.as_deref()),
        ("present", Some("keep"), None)
    );
    assert!(folder.join("audio.mp4").exists());
}

#[tokio::test]
async fn delete_audio_now_keeps_to_the_folder_rules() {
    let lib = lib().await;
    let shared = recording_folder(&lib.roots[0], "Shared");
    give_folder(&lib, sample::HERON, &shared).await;
    give_folder(&lib, sample::LILY_PADS, &shared).await;
    assert_eq!(
        lib.library.meeting_delete_audio(sample::HERON, &lib.roots).await.unwrap(),
        AudioDeleted::Shared
    );
    assert!(shared.join("audio.mp4").exists());

    let outside = recording_folder(lib.dir.path(), "Elsewhere");
    give_folder(&lib, sample::PLANTING, &outside).await;
    assert_eq!(
        lib.library.meeting_delete_audio(sample::PLANTING, &lib.roots).await.unwrap(),
        AudioDeleted::Outside
    );
    assert!(outside.join("audio.mp4").exists());

    give_folder(&lib, sample::SHOW_PREP, &lib.roots[0].join("Gone")).await;
    assert_eq!(
        lib.library.meeting_delete_audio(sample::SHOW_PREP, &lib.roots).await.unwrap(),
        AudioDeleted::Missing
    );
    assert_eq!(lib.library.meeting_audio(sample::SHOW_PREP).await.unwrap().unwrap().state, "none");

    exec(
        &lib,
        "UPDATE meetings SET origin_device = 'dev-other' WHERE id = 'meeting-pond-committee'",
    )
    .await;
    assert!(lib.library.meeting_delete_audio(sample::POND_MEETING, &lib.roots).await.is_err());
}

#[tokio::test]
async fn an_edited_summary_is_saved_as_markdown_from_any_old_shape() {
    let lib = lib().await;
    let legacy = r#"{"MeetingName":"Heron","Agenda":{"title":"Agenda","blocks":[{"type":"bullet","content":"Herons"}]}}"#;
    sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result) VALUES (?, 'completed', '2026-08-05T17:00:00Z', '2026-08-05T17:00:00Z', ?)")
        .bind(sample::HERON)
        .bind(legacy)
        .execute(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    // The old shape shows
    assert_eq!(
        lib.library
            .meeting(sample::HERON)
            .await
            .unwrap()
            .unwrap()
            .summary_markdown
            .as_deref(),
        Some("## Agenda\n\n- Herons")
    );
    let saved = lib
        .library
        .summary_save(sample::HERON, "## Agenda\r\n\r\n- Herons and egrets\n")
        .await
        .unwrap();
    assert_eq!(saved, "## Agenda\n\n- Herons and egrets");
    // A summary with a picture is shown but not edited: the picture would be lost
    let with_picture =
        r#"{"summary_json":[{"type":"paragraph","content":[{"type":"text","text":"Plan"}]},{"type":"image","props":{"url":"x.png"}}]}"#;
    exec(
        &lib,
        &format!("UPDATE summary_processes SET result = '{with_picture}' WHERE meeting_id = 'meeting-heron'"),
    )
    .await;
    assert!(lib
        .library
        .summary_save(sample::HERON, "Plan")
        .await
        .unwrap_err()
        .to_string()
        .contains("picture"));
    exec(
        &lib,
        r###"UPDATE summary_processes SET result = '{"markdown":"## Agenda\n\n- Herons and egrets"}' WHERE meeting_id = 'meeting-heron'"###,
    )
    .await;
    // Thinking marks would hide it in both apps: refused, nothing changed
    assert!(lib.library.summary_save(sample::HERON, "<think>hmm</think> Herons").await.is_err());
    let (result, status): (String, String) = sqlx::query_as("SELECT result, status FROM summary_processes WHERE meeting_id = ?")
        .bind(sample::HERON)
        .fetch_one(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&result).unwrap(),
        serde_json::json!({ "markdown": "## Agenda\n\n- Herons and egrets" })
    );
    assert_eq!(status, "completed");

    // A pasted summary stays the person's own
    exec(
        &lib,
        r#"UPDATE summary_processes SET result = '{"markdown":"Mine","pasted":true}' WHERE meeting_id = 'meeting-heron'"#,
    )
    .await;
    lib.library.summary_save(sample::HERON, "Still mine").await.unwrap();
    let (result,): (String,) = sqlx::query_as("SELECT result FROM summary_processes WHERE meeting_id = ?")
        .bind(sample::HERON)
        .fetch_one(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&result).unwrap()["pasted"], true);

    // Refused: while one is written, empty, none yet, another device's
    exec(
        &lib,
        "UPDATE summary_processes SET status = 'PENDING' WHERE meeting_id = 'meeting-heron'",
    )
    .await;
    assert!(lib
        .library
        .summary_save(sample::HERON, "x")
        .await
        .unwrap_err()
        .to_string()
        .contains("being written"));
    assert!(lib.library.summary_save(sample::HERON, "  ").await.is_err());
    assert!(lib
        .library
        .summary_save(sample::SHOW_PREP, "x")
        .await
        .unwrap_err()
        .to_string()
        .contains("no summary"));
    exec(
        &lib,
        "UPDATE meetings SET origin_device = 'dev-other' WHERE id = 'meeting-pond-committee'",
    )
    .await;
    assert!(lib
        .library
        .summary_save(sample::POND_MEETING, "x")
        .await
        .unwrap_err()
        .to_string()
        .contains("another device"));
}

#[tokio::test]
async fn a_notes_first_meeting_takes_its_first_recording_once() {
    let lib = lib().await;
    let id = lib.library.meeting_create("Seed swap", None).await.unwrap().meeting.id;
    assert_eq!(lib.library.record_into_prepare(&id).await.unwrap(), Ok("Seed swap".to_string()));
    lib.library.recording_adopt(&id, "/recordings/Seed swap").await.unwrap();
    assert!(lib
        .library
        .record_into_prepare(&id)
        .await
        .unwrap()
        .unwrap_err()
        .contains("already has a recording"));
    assert!(lib.library.recording_adopt(&id, "/elsewhere").await.is_err());
    // A meeting with lines already, or from another device, is refused
    assert!(lib.library.record_into_prepare(sample::HERON).await.unwrap().is_err());
    exec(
        &lib,
        &format!("UPDATE meetings SET origin_device = 'dev-other', folder_path = NULL WHERE id = '{id}'"),
    )
    .await;
    assert!(lib
        .library
        .record_into_prepare(&id)
        .await
        .unwrap()
        .unwrap_err()
        .contains("another device"));
}

#[tokio::test]
async fn a_recording_outside_the_recordings_folder_is_left_and_the_person_told_where() {
    let lib = lib().await;
    let away = lib.dir.path().join("Elsewhere");
    let folder = recording_folder(&away, "Heron count");
    give_folder(&lib, sample::HERON, &folder).await;
    let result = lib.library.meeting_delete(sample::HERON, &lib.roots).await.unwrap();
    assert_eq!(result, Deleted::Kept(vec![folder.to_string_lossy().into_owned()]));
    assert_eq!(count(&lib, "meetings", sample::HERON).await, 0);
    for f in ["audio.mp4", "metadata.json", "transcripts.json", ".checkpoints/chunk_00000.wav"] {
        assert!(folder.join(f).exists(), "{f}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_recording_reached_through_a_link_in_the_recordings_folder_is_left() {
    let lib = lib().await;
    let away = lib.dir.path().join("Elsewhere");
    // The meeting's folder is itself a link to a marked folder with audio
    let real = recording_folder(&away, "Real");
    let linked = lib.roots[0].join("Linked");
    std::os::unix::fs::symlink(&real, &linked).unwrap();
    give_folder(&lib, sample::HERON, &linked).await;
    assert!(matches!(
        lib.library.meeting_delete(sample::HERON, &lib.roots).await.unwrap(),
        Deleted::Kept(_)
    ));
    // A folder below a link inside the recordings folder
    let deep = recording_folder(&away.join("Deep"), "Rec");
    std::os::unix::fs::symlink(away.join("Deep"), lib.roots[0].join("Through")).unwrap();
    give_folder(&lib, sample::PLANTING, &lib.roots[0].join("Through").join("Rec")).await;
    assert!(matches!(
        lib.library.meeting_delete(sample::PLANTING, &lib.roots).await.unwrap(),
        Deleted::Kept(_)
    ));
    for folder in [&real, &deep] {
        assert!(folder.join("audio.mp4").exists() && folder.join("metadata.json").exists());
        assert!(folder.join(".checkpoints/chunk_00000.wav").exists());
    }
}

#[tokio::test]
async fn deleting_waits_for_the_earlier_app_to_close() {
    use crate::earlier_app::Presence;
    let lib = lib().await;
    let folder = recording_folder(&lib.roots[0], "Heron count");
    give_folder(&lib, sample::HERON, &folder).await;
    // A notes-only meeting is refused too: the earlier app may hold its row
    let notes = lib
        .library
        .meeting_create("Meeting, 20 Dec 2026 10:00", None)
        .await
        .unwrap()
        .meeting
        .id;
    for presence in [Presence::Open, Presence::Unknown("made up".into())] {
        assert_eq!(delete_gate(&presence).unwrap_err(), EARLIER_OPEN);
        for id in [sample::HERON, notes.as_str()] {
            let e = lib.library.meeting_delete_when(&presence, id, &lib.roots).await.unwrap_err();
            assert_eq!(e.to_string(), EARLIER_OPEN);
            let (marked,): (Option<String>,) = sqlx::query_as("SELECT CAST(delete_requested_at AS TEXT) FROM meetings WHERE id = ?")
                .bind(id)
                .fetch_one(lib.library.writer().await.unwrap())
                .await
                .unwrap();
            assert_eq!(marked, None);
        }
        assert!(folder.join("audio.mp4").exists());
    }
    assert_eq!(delete_gate(&Presence::Closed), Ok(()));
    assert_eq!(
        lib.library
            .meeting_delete_when(&Presence::Closed, sample::HERON, &lib.roots)
            .await
            .unwrap(),
        Deleted::Gone
    );
    assert!(!folder.exists());
}

#[tokio::test]
async fn deleting_a_meeting_removes_its_note_pictures_and_nothing_else() {
    let png = [&b"\x89PNG\r\n\x1a\n"[..], &[0; 16]].concat();
    let lib = lib().await;
    let made = |name: &'static str| async { lib.library.meeting_create(name, None).await.unwrap().meeting.id };
    let (gone, shown, other) = (made("Pond").await, made("Heron").await, made("Reeds").await);
    let folder = |id: &str| lib.dir.path().join("note-images").join(id);
    let mut lines = Vec::new();
    for id in [&gone, &shown, &other] {
        let line = lib.library.add_note_picture(id, png.clone()).await.unwrap().unwrap();
        lib.library.save_notes(id, &line, None).await.unwrap();
        lines.push(line);
    }
    // A picture taken out of the notes is still the meeting's; a file that is no picture is not ours
    lib.library.add_note_picture(&gone, png.clone()).await.unwrap().unwrap();
    std::fs::write(folder(&gone).join("mine.txt"), b"kept").unwrap();
    assert_eq!(lib.library.meeting_delete(&gone, &lib.roots).await.unwrap(), Deleted::Gone);
    let left: Vec<_> = std::fs::read_dir(folder(&gone)).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["mine.txt"]);
    assert_eq!(std::fs::read_dir(folder(&shown)).unwrap().count(), 1);

    // Another meeting's notes show the picture: it stays with them
    let blocks: (String,) = sqlx::query_as("SELECT body_blocks FROM meeting_user_notes WHERE meeting_id = ?")
        .bind(&shown)
        .fetch_one(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    sqlx::query("UPDATE meeting_user_notes SET body_blocks = ? WHERE meeting_id = ?")
        .bind(blocks.0)
        .bind(&other)
        .execute(lib.library.writer().await.unwrap())
        .await
        .unwrap();
    assert_eq!(lib.library.meeting_delete(&shown, &lib.roots).await.unwrap(), Deleted::Gone);
    assert!(lib.library.note_picture(&other, &lines[1]).await.unwrap().is_some());

    // With no notes pointing at it any more, the folder goes when it is empty
    assert_eq!(lib.library.meeting_delete(&other, &lib.roots).await.unwrap(), Deleted::Gone);
    assert!(!folder(&other).exists());
}
