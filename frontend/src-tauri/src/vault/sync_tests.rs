//! Two simulated computers sharing one vault folder (AC-SYNC-3, AC-SYNC-4). Everything is made up.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

use super::{format, import, store};

async fn computer() -> SqlitePool {
    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    pool
}

async fn exec(pool: &SqlitePool, sql: &str) {
    sqlx::query(sql).execute(pool).await.unwrap();
}

async fn one(pool: &SqlitePool, sql: &str) -> Option<String> {
    sqlx::query_scalar::<_, Option<String>>(sql).fetch_optional(pool).await.unwrap().flatten()
}

async fn count(pool: &SqlitePool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn folder(pool: &SqlitePool, id: &str, name: &str) {
    sqlx::query("INSERT INTO folders (id, name, created_at, updated_at) VALUES (?, ?, '2026-12-01T10:00:00Z', '2026-12-01T10:00:00Z')").bind(id).bind(name).execute(pool).await.unwrap();
}

async fn meeting(pool: &SqlitePool, id: &str, title: &str, folder: Option<&str>) {
    sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_id, audio_state, audio_retention) VALUES (?, ?, '2026-12-02T10:00:00Z', '2026-12-02T10:00:00Z', ?, 'present', 'keep')")
        .bind(id).bind(title).bind(folder).execute(pool).await.unwrap();
    sqlx::query("INSERT OR IGNORE INTO people (id, name, created_at, updated_at) VALUES (?, 'Robin Fern', '2026-12-01T10:00:00Z', '2026-12-01T10:00:00Z')").bind(format!("person-of-{id}")).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at) VALUES (?, ?, 'S1', (SELECT id FROM people WHERE name = 'Robin Fern'), 'x')").bind(format!("sp-{id}")).bind(id).execute(pool).await.unwrap();
    for (n, text) in ["The pond needs a new liner.", "Order it on Friday."].iter().enumerate() {
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, speaker) VALUES (?, ?, ?, '10:00', ?, ?, 'S1')")
            .bind(format!("{id}-t{n}")).bind(id).bind(text).bind(n as f64 * 5.0).bind(n as f64 * 5.0 + 4.0).execute(pool).await.unwrap();
    }
    sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result) VALUES (?, 'completed', '2026-12-02T11:00:00Z', '2026-12-02T11:00:00Z', ?)")
        .bind(id).bind(serde_json::json!({ "markdown": "- Buy a liner" }).to_string()).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?, '[]', 'Bring a tape measure', 'x')").bind(id).execute(pool).await.unwrap();
}

fn vault() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    (dir, root)
}

/// One sync run, as the app does it: read the others' changes, then write ours.
async fn sync(pool: &SqlitePool, root: &Path) -> (import::ImportReport, super::export::ExportReport) {
    let out = super::sync_folder(pool, &root.to_string_lossy()).await.unwrap();
    assert!(out.1.verified, "{:?}", out);
    out
}

fn files(root: &Path) -> HashMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut HashMap<String, Vec<u8>>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() { walk(root, &e.path(), out) } else {
                out.insert(e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), fs::read(e.path()).unwrap());
            }
        }
    }
    let mut out = HashMap::new();
    walk(root, root, &mut out);
    out
}

/// Runs both until neither changes a file, and fails if they never settle.
async fn settle(a: &SqlitePool, b: &SqlitePool, root: &Path) {
    for _ in 0..6 {
        let before = files(root);
        sync(a, root).await;
        let between = files(root);
        sync(b, root).await;
        if between == before && files(root) == before { return; }
    }
    panic!("the two computers keep rewriting each other's files");
}

async fn pair() -> (SqlitePool, SqlitePool, tempfile::TempDir, PathBuf) {
    let (pc, mac) = (computer().await, computer().await);
    let (dir, root) = vault();
    folder(&pc, "f1", "Garden Club").await;
    meeting(&pc, "m1", "Pond planning", Some("f1")).await;
    sync(&pc, &root).await;
    sync(&mac, &root).await;
    (pc, mac, dir, root)
}

#[tokio::test]
async fn a_meeting_arrives_whole_and_says_where_it_was_recorded() {
    let (pc, mac, _d, _root) = pair().await;
    let device = store::device_id(&pc).await.unwrap();
    assert_eq!(one(&mac, "SELECT title FROM meetings").await.as_deref(), Some("Pond planning"));
    assert_eq!(one(&mac, "SELECT origin_device FROM meetings").await, Some(device));
    assert_eq!(one(&mac, "SELECT f.name FROM meetings m JOIN folders f ON f.id = m.folder_id").await.as_deref(), Some("Garden Club"));
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM transcripts").await, 2);
    assert_eq!(one(&mac, "SELECT transcript FROM transcripts ORDER BY audio_start_time LIMIT 1").await.as_deref(), Some("The pond needs a new liner."));
    assert!(one(&mac, "SELECT result FROM summary_processes").await.unwrap().contains("Buy a liner"));
    assert_eq!(one(&mac, "SELECT body_markdown FROM meeting_user_notes").await.as_deref(), Some("Bring a tape measure"));
    assert_eq!(one(&mac, "SELECT p.name FROM meeting_speakers s JOIN people p ON p.id = s.person_id").await.as_deref(), Some("Robin Fern"));
    // The audio stays where it was recorded
    assert_eq!(one(&mac, "SELECT audio_state FROM meetings").await.as_deref(), Some("none"));
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM vault_devices").await, 1);
}

#[tokio::test]
async fn two_computers_settle_and_then_write_nothing() {
    let (pc, mac, _d, root) = pair().await;
    meeting(&mac, "m2", "Seed swap", None).await;
    settle(&pc, &mac, &root).await;
    let before = files(&root);
    let (i, e) = sync(&mac, &root).await;
    assert_eq!((i.added, i.updated, i.removed, i.filed, e.written, e.changed_in_vault), (0, 0, 0, 0, 0, 0));
    assert_eq!(files(&root), before);
    assert_eq!(count(&pc, "SELECT COUNT(*) FROM meetings").await, 2);
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM meetings").await, 2);
    assert_eq!(count(&pc, "SELECT COUNT(*) FROM people").await, 1, "the same name is one person");
}

#[tokio::test]
async fn an_edit_by_the_recorder_reaches_the_other_and_not_the_other_way() {
    let (pc, mac, _d, root) = pair().await;
    exec(&pc, "UPDATE transcripts SET transcript = 'The pond needs a new pump.' WHERE id = 'm1-t0'").await;
    exec(&pc, "UPDATE meeting_user_notes SET body_markdown = 'Bring gloves'").await;
    settle(&pc, &mac, &root).await;
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM transcripts").await, 2);
    assert_eq!(one(&mac, "SELECT transcript FROM transcripts ORDER BY audio_start_time LIMIT 1").await.as_deref(), Some("The pond needs a new pump."));
    assert_eq!(one(&mac, "SELECT body_markdown FROM meeting_user_notes").await.as_deref(), Some("Bring gloves"));
    for sql in [
        "UPDATE transcripts SET transcript = 'x'", "DELETE FROM transcripts", "UPDATE meeting_user_notes SET body_markdown = 'x'",
        "DELETE FROM meeting_user_notes", "UPDATE summary_processes SET result = 'x'", "DELETE FROM meetings",
        "INSERT INTO transcripts (id, meeting_id, transcript, timestamp) SELECT 'n', id, 'x', 'x' FROM meetings",
    ] {
        assert!(sqlx::query(sql).execute(&mac).await.is_err(), "{sql}");
    }
}

#[tokio::test]
async fn a_rename_and_a_move_made_elsewhere_reach_the_recorder_without_touching_its_note() {
    let (pc, mac, _d, root) = pair().await;
    folder(&mac, "g1", "Water").await;
    let before = files(&root);
    exec(&mac, "UPDATE meetings SET title = 'Pond liner', folder_id = 'g1'").await;
    let (i, _) = sync(&mac, &root).await;
    assert_eq!(i.filed, 1);
    let after = files(&root);
    for (rel, bytes) in before.iter().filter(|(r, _)| r.ends_with(".md") || r.ends_with(".transcript.json")) {
        assert_eq!(after.get(rel), Some(bytes), "the other computer's files stay as they were");
    }
    settle(&pc, &mac, &root).await;
    for pool in [&pc, &mac] {
        assert_eq!(one(pool, "SELECT title FROM meetings").await.as_deref(), Some("Pond liner"));
        assert_eq!(one(pool, "SELECT f.name FROM meetings m JOIN folders f ON f.id = m.folder_id").await.as_deref(), Some("Water"));
    }
    // The recorder can rename it again, and that is the latest
    exec(&pc, "UPDATE meetings SET title = 'Pond, final'").await;
    settle(&pc, &mac, &root).await;
    assert_eq!(one(&mac, "SELECT title FROM meetings").await.as_deref(), Some("Pond, final"));
    // And out of every folder
    exec(&mac, "UPDATE meetings SET folder_id = NULL").await;
    settle(&mac, &pc, &root).await;
    assert_eq!(one(&pc, "SELECT folder_id FROM meetings").await, None);
}

#[tokio::test]
async fn joining_combines_folders_with_the_same_name() {
    let (pc, mac) = (computer().await, computer().await);
    let (_d, root) = vault();
    folder(&pc, "f1", "Thoughts").await;
    folder(&mac, "g1", "thoughts").await;
    sqlx::query("UPDATE folders SET created_at = '2026-03-01T10:00:00Z'").execute(&mac).await.unwrap();
    meeting(&pc, "m1", "One", Some("f1")).await;
    meeting(&mac, "m2", "Two", Some("g1")).await;
    sync(&pc, &root).await;
    settle(&mac, &pc, &root).await;
    for pool in [&pc, &mac] {
        assert_eq!(count(pool, "SELECT COUNT(*) FROM folders").await, 1);
        assert_eq!(count(pool, "SELECT COUNT(*) FROM meetings WHERE folder_id IS NOT NULL").await, 2);
    }
    // Made at one time on both, so folders take the same colours (PY2)
    let made = "SELECT created_at FROM folders";
    assert_eq!(one(&pc, made).await, one(&mac, made).await);
}

#[tokio::test]
async fn two_folders_with_one_name_already_in_the_vault_end_the_same_on_both() {
    let (pc, mac, _d, root) = pair().await;
    // Both made a folder before either had heard of the other's
    folder(&pc, "a", "Roses").await;
    folder(&mac, "b", "Roses").await;
    sync(&pc, &root).await;
    let id = format::new_ulid(chrono::Utc::now().timestamp_millis() as u64 + 60_000);
    sqlx::query("UPDATE folders SET sync_id = ? WHERE id = 'b'").bind(&id).execute(&mac).await.unwrap();
    let f = format::Folder { quire: 1, id, name: "Roses".into(), created: "2026-12-03T10:00:00.000Z".into(), updated: "2026-12-03T10:00:00.000Z".into(), updated_by: store::device_id(&mac).await.unwrap() };
    fs::create_dir(root.join("Roses (2)")).unwrap();
    fs::write(root.join("Roses (2)/_folder.json"), format::render_folder(&f)).unwrap();
    settle(&pc, &mac, &root).await;
    let names = "SELECT group_concat(name, '|') FROM (SELECT name FROM folders ORDER BY name)";
    assert_eq!(one(&pc, names).await.as_deref(), Some("Garden Club|Roses|Roses (2)"));
    assert_eq!(one(&pc, names).await, one(&mac, names).await);
}

#[tokio::test]
async fn a_folder_renamed_or_deleted_anywhere_follows_everywhere() {
    let (pc, mac, _d, root) = pair().await;
    exec(&mac, "UPDATE folders SET name = 'Allotment', updated_at = '2026-12-10T10:00:00Z'").await;
    settle(&mac, &pc, &root).await;
    assert_eq!(one(&pc, "SELECT name FROM folders").await.as_deref(), Some("Allotment"));
    exec(&mac, "UPDATE meetings SET folder_id = NULL").await;
    exec(&mac, "DELETE FROM folders").await;
    settle(&mac, &pc, &root).await;
    for pool in [&pc, &mac] {
        assert_eq!(count(pool, "SELECT COUNT(*) FROM folders").await, 0, "a deleted folder does not come back");
        assert_eq!(count(pool, "SELECT COUNT(*) FROM meetings WHERE folder_id IS NULL").await, 1, "its meeting stays");
    }
}

#[tokio::test]
async fn a_deletion_by_the_recorder_removes_it_and_a_missing_file_does_not() {
    let (pc, mac, _d, root) = pair().await;
    // Signed out of iCloud: the notes are gone from this computer's copy, with no tombstone
    let aside = tempfile::tempdir().unwrap();
    for rel in files(&root).keys().filter(|r| r.contains("Garden Club")) {
        fs::rename(root.join(rel), aside.path().join(rel.replace('/', "~"))).unwrap();
    }
    sync(&mac, &root).await;
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM meetings").await, 1);
    for e in fs::read_dir(aside.path()).unwrap().flatten() {
        fs::rename(e.path(), root.join(e.file_name().to_string_lossy().replace('~', "/"))).unwrap();
    }
    exec(&pc, "DELETE FROM meetings").await;
    settle(&pc, &mac, &root).await;
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM meetings").await, 0);
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM transcripts").await, 0);
}

#[tokio::test]
async fn a_transcript_still_arriving_waits_and_damaged_files_are_skipped() {
    let (_pc, _m, _d, root) = pair().await;
    let fresh = computer().await;
    let side = files(&root).into_iter().find(|(r, _)| r.ends_with(".transcript.json")).unwrap();
    fs::remove_file(root.join(&side.0)).unwrap();
    let report = sync(&fresh, &root).await.0;
    assert_eq!((report.added, report.waiting), (0, 1));
    fs::write(root.join(&side.0), &side.1[..side.1.len() / 2]).unwrap();
    assert_eq!(sync(&fresh, &root).await.0.added, 0, "a half-arrived transcript is not used");
    fs::write(root.join(&side.0), &side.1).unwrap();
    let bad = format!("{}.md", format::new_ulid(1));
    fs::write(root.join(&bad), "---\nquire: 1\n").unwrap();
    let report = sync(&fresh, &root).await.0;
    assert_eq!((report.added, report.skipped), (1, 1));
    assert!(root.join(&bad).exists(), "never repaired or removed");
}

#[tokio::test]
async fn the_meeting_list_says_where_each_was_recorded_and_deleting_elsewhere_is_refused() {
    let (pc, mac, _d, _root) = pair().await;
    use crate::database::repositories::folders::FoldersRepository;
    assert_eq!(FoldersRepository::list_meetings(&pc).await.unwrap()[0].recorded_on, None);
    let here = FoldersRepository::list_meetings(&mac).await.unwrap().remove(0);
    assert!(here.recorded_on.is_some());
    let refused = crate::retention::delete_meeting(&mac, &here.id).await.unwrap_err().to_string();
    assert!(refused.contains("another device"), "{refused}");
    assert_eq!(one(&mac, "SELECT delete_requested_at FROM meetings").await, None);
}

#[tokio::test]
async fn the_preview_counts_what_joining_would_do_and_writes_nothing() {
    let (_pc, _m, _d, root) = pair().await;
    let third = computer().await;
    folder(&third, "x", "garden club").await;
    meeting(&third, "m9", "Hedge trimming", Some("x")).await;
    let before = files(&root);
    let p = super::preview(&third, &root.to_string_lossy()).await.unwrap();
    assert_eq!(p, import::Preview { found: true, to_add: 1, to_share: 1, to_combine: 1, leaves_current: false });
    assert_eq!(files(&root), before);
    let (_e, empty) = vault();
    let p = super::preview(&third, &empty.join("Chatterleaf").to_string_lossy()).await.unwrap();
    assert_eq!((p.found, p.to_add, p.to_share), (false, 0, 1));
    assert!(!empty.join("Chatterleaf").exists());
}

#[tokio::test]
async fn joining_a_library_copies_the_database_first() {
    let (_pc, _m, _d, root) = pair().await;
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("meeting_minutes.sqlite").display());
    let joining = SqlitePoolOptions::new().max_connections(1).connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&joining).await.unwrap();
    meeting(&joining, "m9", "Hedge trimming", None).await;
    let copies = || std::fs::read_dir(dir.path().join("backups")).map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default();
    super::enable(&joining, &root.to_string_lossy()).await.unwrap();
    assert_eq!(copies().len(), 1);
    let copy = SqlitePoolOptions::new().connect(&format!("sqlite://{}", copies()[0].display())).await.unwrap();
    assert_eq!(one(&copy, "SELECT title FROM meetings").await.as_deref(), Some("Hedge trimming"));
    // Turning it on again with the same folder makes no new one
    super::enable(&joining, &root.to_string_lossy()).await.unwrap();
    assert_eq!(copies().len(), 1);
}

/// What a phone does to move its own meeting: the same bytes in another directory.
fn move_as_a_phone(root: &Path, to: &str) {
    let found: Vec<String> = files(root).into_keys().filter(|r| !r.starts_with('_') && (r.ends_with(".md") || r.ends_with(".transcript.json"))).collect();
    for rel in found {
        fs::rename(root.join(&rel), root.join(to).join(rel.rsplit('/').next().unwrap())).unwrap();
    }
}

#[tokio::test]
async fn a_move_by_the_recorder_that_leaves_the_note_as_it_was_is_followed() {
    let (pc, mac, _d, root) = pair().await;
    folder(&pc, "f2", "Water").await;
    sync(&pc, &root).await;
    sync(&mac, &root).await;
    move_as_a_phone(&root, "Water");
    let (i, _) = sync(&mac, &root).await;
    assert_eq!(i.filed, 0, "nothing is written back over the move");
    assert_eq!(one(&mac, "SELECT f.name FROM meetings m JOIN folders f ON f.id = m.folder_id").await.as_deref(), Some("Water"));
    assert!(!root.join("_filing").exists());
}

#[tokio::test]
async fn a_folder_file_that_arrives_late_files_the_meeting_and_writes_nothing() {
    let (pc, _m, _d, root) = pair().await;
    let late = fs::read(root.join("Garden Club/_folder.json")).unwrap();
    fs::remove_file(root.join("Garden Club/_folder.json")).unwrap();
    let fresh = computer().await;
    assert_eq!(sync(&fresh, &root).await.0.added, 1);
    assert_eq!(one(&fresh, "SELECT folder_id FROM meetings").await, None);
    fs::write(root.join("Garden Club/_folder.json"), &late).unwrap();
    assert_eq!(sync(&fresh, &root).await.0.filed, 0);
    assert_eq!(one(&fresh, "SELECT f.name FROM meetings m JOIN folders f ON f.id = m.folder_id").await.as_deref(), Some("Garden Club"));
    // And gone for a moment later on: it stays where it is
    fs::remove_file(root.join("Garden Club/_folder.json")).unwrap();
    assert_eq!(sync(&fresh, &root).await.0.filed, 0);
    assert!(one(&fresh, "SELECT folder_id FROM meetings").await.is_some());
    settle(&pc, &fresh, &root).await;
    assert!(one(&pc, "SELECT folder_id FROM meetings").await.is_some());
}

#[tokio::test]
async fn the_last_change_wins_even_when_the_other_clock_is_ahead() {
    let (pc, mac, _d, root) = pair().await;
    exec(&mac, "UPDATE meetings SET title = 'From the Mac'").await;
    sync(&mac, &root).await;
    let rel = files(&root).into_keys().find(|r| r.starts_with("_filing/")).unwrap();
    let mut f: import::Filing = serde_json::from_slice(&fs::read(root.join(&rel)).unwrap()).unwrap();
    f.updated = "2099-01-01T00:00:00.000Z".into();
    f.title = "From the future".into();
    fs::write(root.join(&rel), serde_json::to_string(&f).unwrap()).unwrap();
    settle(&pc, &mac, &root).await;
    assert_eq!(one(&pc, "SELECT title FROM meetings").await.as_deref(), Some("From the future"));
    exec(&pc, "UPDATE meetings SET title = 'Last word'").await;
    settle(&pc, &mac, &root).await;
    assert_eq!(one(&mac, "SELECT title FROM meetings").await.as_deref(), Some("Last word"));
    // A title with odd spacing settles too
    exec(&mac, "UPDATE meetings SET title = 'Two  spaces'").await;
    settle(&pc, &mac, &root).await;
    assert_eq!(one(&pc, "SELECT title FROM meetings").await.as_deref(), Some("Two spaces"));
}

#[tokio::test]
async fn a_folder_file_away_for_a_moment_never_deletes_the_folder() {
    let (pc, mac, _d, root) = pair().await;
    let away = fs::read(root.join("Garden Club/_folder.json")).unwrap();
    fs::remove_file(root.join("Garden Club/_folder.json")).unwrap();
    let f = format::Folder { quire: 1, id: format::new_ulid(5), name: "Garden Club".into(), created: "2026-12-03T10:00:00.000Z".into(), updated: "2026-12-03T10:00:00.000Z".into(), updated_by: "dev-0000cccc".into() };
    fs::create_dir(root.join("Garden Club (2)")).unwrap();
    fs::write(root.join("Garden Club (2)/_folder.json"), format::render_folder(&f)).unwrap();
    import::import(&mac, &root, &store::device_id(&mac).await.unwrap()).await.unwrap();
    fs::write(root.join("Garden Club/_folder.json"), &away).unwrap();
    settle(&mac, &pc, &root).await;
    for pool in [&pc, &mac] {
        assert_eq!(count(pool, "SELECT COUNT(*) FROM folders").await, 2);
        assert_eq!(count(pool, "SELECT COUNT(*) FROM meetings WHERE folder_id IS NOT NULL").await, 1);
    }
    assert!(!files(&root).keys().any(|r| r.ends_with("_deleted.json")));
}

#[tokio::test]
async fn leaving_takes_only_this_computers_files() {
    let (pc, mac, _d, root) = pair().await;
    meeting(&mac, "m2", "Seed swap", Some(&one(&mac, "SELECT id FROM folders").await.unwrap())).await;
    settle(&mac, &pc, &root).await;
    store::enable(&pc, &root.to_string_lossy()).await.unwrap();
    super::sync_folder(&pc, &root.to_string_lossy()).await.unwrap();
    super::remove_files(&pc).await.unwrap();
    let left = files(&root);
    assert!(left.contains_key("quire-format.json") && left.contains_key("Garden Club/_folder.json"), "{:?}", left.keys());
    assert_eq!(left.keys().filter(|r| r.starts_with("Garden Club/") && r.ends_with(".md")).count(), 1, "the other computer's meeting stays");
    let fresh = computer().await;
    sync(&fresh, &root).await;
    assert_eq!(one(&fresh, "SELECT f.name FROM meetings m JOIN folders f ON f.id = m.folder_id WHERE m.title = 'Seed swap'").await.as_deref(), Some("Garden Club"));
}

#[tokio::test]
async fn a_folder_chosen_again_goes_on_from_its_files_and_leaves_no_old_copy() {
    let (pc, mac, _d, root) = pair().await;
    exec(&pc, "UPDATE transcripts SET transcript = 'A new pump.' WHERE id = 'm1-t0'").await;
    settle(&pc, &mac, &root).await;
    // Another folder for a while: the records are gone, and the meeting moved meanwhile
    for table in ["sync_state", "sync_pending", "vault_imports", "vault_base"] {
        exec(&pc, &format!("DELETE FROM {table}")).await;
    }
    folder(&pc, "f2", "Water").await;
    exec(&pc, "UPDATE meetings SET folder_id = 'f2'").await;
    exec(&pc, "UPDATE transcripts SET transcript = 'Two pumps.' WHERE id = 'm1-t0'").await;
    settle(&pc, &mac, &root).await;
    assert_eq!(files(&root).keys().filter(|r| !r.starts_with('_') && r.ends_with(".md")).count(), 1);
    assert_eq!(one(&mac, "SELECT transcript FROM transcripts ORDER BY audio_start_time LIMIT 1").await.as_deref(), Some("Two pumps."));
}

#[tokio::test]
async fn a_deleted_meeting_leaves_no_title_behind_and_people_are_changed_where_they_were_added() {
    let (pc, mac, _d, root) = pair().await;
    exec(&mac, "UPDATE meetings SET title = 'Renamed'").await;
    settle(&mac, &pc, &root).await;
    use crate::database::repositories::people::PeopleRepository;
    let person = one(&mac, "SELECT id FROM people").await.unwrap();
    let refused = PeopleRepository::update_person_notes(&mac, &person, Some("x")).await.unwrap_err().to_string();
    assert!(refused.contains("another device"), "{refused}");
    exec(&pc, "DELETE FROM meetings").await;
    settle(&pc, &mac, &root).await;
    assert!(!files(&root).keys().any(|r| r.starts_with("_filing/")));
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM meetings").await, 0);
}

const FOLDER: &str = "SELECT f.name FROM meetings m JOIN folders f ON f.id = m.folder_id";

#[tokio::test]
async fn moving_out_of_a_folder_and_deleting_it_keeps_the_move() {
    let (pc, mac, _d, root) = pair().await;
    sync(&pc, &root).await;
    folder(&mac, "y", "Water").await;
    exec(&mac, "UPDATE meetings SET folder_id = 'y'").await;
    sync(&mac, &root).await;
    exec(&mac, "DELETE FROM folders WHERE name = 'Garden Club'").await;
    sync(&mac, &root).await;
    sync(&pc, &root).await;
    sync(&mac, &root).await;
    assert_eq!((one(&pc, FOLDER).await.as_deref(), one(&mac, FOLDER).await.as_deref()), (Some("Water"), Some("Water")));
}

#[tokio::test]
async fn a_phones_move_out_of_a_deleted_folder_is_kept() {
    let (pc, mac, _d, root) = pair().await;
    sync(&pc, &root).await;
    folder(&pc, "f2", "Water").await;
    sync(&pc, &root).await; sync(&mac, &root).await;
    let gid = one(&pc, "SELECT sync_id FROM folders WHERE id = 'f1'").await.unwrap();
    move_as_a_phone(&root, "Water");
    fs::create_dir_all(root.join(format!("_trash/{gid}"))).unwrap();
    fs::write(root.join(format!("_trash/{gid}/_deleted.json")), format!("{{\"id\":\"{gid}\",\"deleted_at\":\"2026-12-15T10:00:00.000Z\",\"deleted_by\":\"dev-0000cccc\",\"folder_at_deletion\":null}}\n")).unwrap();
    fs::remove_file(root.join("Garden Club/_folder.json")).unwrap();
    sync(&mac, &root).await;
    assert_eq!(one(&mac, FOLDER).await.as_deref(), Some("Water"));
}

#[tokio::test]
async fn a_move_there_and_a_rename_here_are_both_kept() {
    let (pc, mac, _d, root) = pair().await;
    sync(&pc, &root).await;
    folder(&mac, "y", "Water").await;
    exec(&mac, "UPDATE meetings SET folder_id = 'y'").await;
    sync(&mac, &root).await;
    exec(&pc, "UPDATE meetings SET title = 'Pond liner'").await;
    settle(&pc, &mac, &root).await;
    for p in [&pc, &mac] { assert_eq!((one(p, FOLDER).await.as_deref(), one(p, "SELECT title FROM meetings").await.as_deref()), (Some("Water"), Some("Pond liner"))); }
}

#[tokio::test]
async fn a_folder_deleted_soon_after_it_was_made_stays_deleted() {
    let pc = computer().await; let (_d, root) = vault();
    sync(&pc, &root).await;
    folder(&pc, "t", "Typo").await;
    sync(&pc, &root).await;
    exec(&pc, "DELETE FROM folders").await;
    sync(&pc, &root).await;
    assert_eq!(count(&pc, "SELECT COUNT(*) FROM folders").await, 0);
}

async fn old_pc_new_mac() -> (SqlitePool, SqlitePool, tempfile::TempDir, PathBuf) {
    let (pc, mac) = (computer().await, computer().await);
    let (d, root) = vault();
    folder(&pc, "f1", "Garden Club").await; folder(&pc, "f2", "Water").await;
    meeting(&pc, "m1", "Pond planning", Some("f1")).await;
    crate::vault::export::export(&pc, &root.to_string_lossy()).await.unwrap(); // 0.9: writes only
    sync(&mac, &root).await;
    exec(&mac, "UPDATE meetings SET title = 'From the Mac'").await;
    sync(&mac, &root).await;
    (pc, mac, d, root)
}

#[tokio::test]
async fn a_rename_made_before_the_recorder_updated_is_kept() {
    let (pc, mac, _d, root) = old_pc_new_mac().await;
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    // a summary is saved on the 0.9 PC: summary.rs stamps meetings.updated_at
    sqlx::query("UPDATE meetings SET updated_at = ?").bind(chrono::Utc::now()).execute(&pc).await.unwrap();
    crate::vault::export::export(&pc, &root.to_string_lossy()).await.unwrap();
    settle(&pc, &mac, &root).await;
    assert_eq!(one(&mac, "SELECT title FROM meetings").await.as_deref(), Some("From the Mac"));
}

#[tokio::test]
async fn a_later_move_by_a_recorder_not_yet_updated_is_kept() {
    let (pc, mac, _d, root) = old_pc_new_mac().await;
    exec(&pc, "UPDATE meetings SET folder_id = 'f2'").await;
    crate::vault::export::export(&pc, &root.to_string_lossy()).await.unwrap();
    settle(&pc, &mac, &root).await;
    assert_eq!((one(&pc, FOLDER).await.as_deref(), one(&mac, FOLDER).await.as_deref()), (Some("Water"), Some("Water")));
}

#[tokio::test]
async fn a_person_arriving_after_the_note_is_named() {
    let (pc, _m, _d, root) = pair().await;
    let fresh = computer().await;
    let p = files(&root).into_iter().filter(|(r, _)| r.starts_with("_people/")).collect::<Vec<_>>();
    for (r, _) in &p { fs::remove_file(root.join(r)).unwrap(); }
    import::import(&fresh, &root, &store::device_id(&fresh).await.unwrap()).await.unwrap();
    for (r, b) in &p { fs::write(root.join(r), b).unwrap(); }
    settle(&pc, &fresh, &root).await;
    assert_eq!(count(&fresh, "SELECT COUNT(*) FROM people").await, 1);
    assert_eq!(one(&fresh, "SELECT p.name FROM meeting_speakers s JOIN people p ON p.id = s.person_id").await.as_deref(), Some("Robin Fern"));
}

#[tokio::test]
async fn a_person_deleted_where_they_were_added_goes_everywhere() {
    let (pc, mac, _d, root) = pair().await;
    use crate::database::repositories::people::PeopleRepository;
    let id = one(&pc, "SELECT id FROM people").await.unwrap();
    PeopleRepository::delete_person(&pc, &id).await.unwrap();
    settle(&pc, &mac, &root).await;
    let left = one(&mac, "SELECT id FROM people").await;
    assert_eq!(left, None);
}

#[tokio::test]
async fn a_directory_whose_folder_file_is_late_is_not_taken() {
    let (pc, _m, _d, root) = pair().await;
    sync(&pc, &root).await;
    let late = fs::read(root.join("Garden Club/_folder.json")).unwrap();
    fs::remove_file(root.join("Garden Club/_folder.json")).unwrap();
    let fresh = computer().await; folder(&fresh, "g", "Garden Club").await;
    sync(&fresh, &root).await;
    let now = fs::read(root.join("Garden Club/_folder.json"));
    settle(&pc, &fresh, &root).await;
    // Two folders, the same on both, and the meeting stays in its own
    for pool in [&pc, &fresh] {
        assert_eq!(one(pool, "SELECT group_concat(name, '|') FROM (SELECT name FROM folders ORDER BY name)").await.as_deref(), Some("Garden Club|Garden Club (2)"));
        assert!(one(pool, FOLDER).await.is_some());
    }
    assert!(now.is_err() || now.unwrap() == late);
}

#[tokio::test]
async fn an_older_database_put_back_never_loses_newer_notes() {
    let (_x, mac, _d, root) = pair().await;
    let dir = tempfile::tempdir().unwrap();
    let open = |n: &str| { let u = format!("sqlite://{}?mode=rwc", dir.path().join(n).display()); async move { SqlitePoolOptions::new().max_connections(1).connect(&u).await.unwrap() } };
    let a = open("a.sqlite").await; sqlx::migrate!("./migrations").run(&a).await.unwrap();
    // An older library elsewhere, so it has vault IDs and a device ID, then it joins this one
    let (_e, other) = vault(); meeting(&a, "m9", "Hedge", None).await;
    super::enable(&a, &other.to_string_lossy()).await.unwrap(); sync(&a, &other).await;
    let copy = dir.path().join("b.sqlite"); sqlx::query("VACUUM INTO ?").bind(copy.to_string_lossy().to_string()).execute(&a).await.unwrap();
    super::enable(&a, &root.to_string_lossy()).await.unwrap(); sync(&a, &root).await;
    exec(&a, "UPDATE meeting_user_notes SET body_markdown = 'A week of new notes' WHERE meeting_id = 'm9'").await; sync(&a, &root).await; sync(&mac, &root).await;
    let b = open("b.sqlite").await;
    super::enable(&b, &root.to_string_lossy()).await.unwrap(); sync(&b, &root).await; sync(&mac, &root).await;
    assert!(files(&root).iter().any(|(_, b)| String::from_utf8_lossy(b).contains("A week of new notes")), "newer text is nowhere in the vault");
}

#[tokio::test]
async fn a_folder_mark_arriving_before_the_new_place_undoes_nothing() {
    let (pc, mac, _d, root) = pair().await;
    sync(&pc, &root).await;
    folder(&mac, "y", "Water").await; sync(&mac, &root).await; sync(&pc, &root).await;
    let y = "UPDATE meetings SET folder_id = 'y'";
    exec(&mac, y).await; exec(&mac, "DELETE FROM folders WHERE name = 'Garden Club'").await;
    sync(&mac, &root).await;
    let f = files(&root).into_iter().find(|(r, _)| r.starts_with("_filing/")).unwrap();
    fs::remove_file(root.join(&f.0)).unwrap();
    sync(&pc, &root).await;
    fs::create_dir_all(root.join("_filing")).unwrap(); fs::write(root.join(&f.0), &f.1).unwrap();
    settle(&pc, &mac, &root).await;
    assert_eq!((one(&pc, FOLDER).await.as_deref(), one(&mac, FOLDER).await.as_deref()), (Some("Water"), Some("Water")));
}

#[tokio::test]
async fn two_directories_with_one_folder_settle() {
    let (pc, mac, _d, root) = pair().await;
    meeting(&mac, "m2", "Seed swap", Some(&one(&mac, "SELECT id FROM folders").await.unwrap())).await;
    settle(&mac, &pc, &root).await;
    exec(&mac, "UPDATE folders SET name = 'Allotment', updated_at = '2026-12-10T10:00:00Z'").await;
    settle(&mac, &pc, &root).await;
    let away = fs::read(root.join("Garden Club/_folder.json")).unwrap();
    fs::remove_file(root.join("Garden Club/_folder.json")).unwrap();
    sync(&pc, &root).await;
    fs::write(root.join("Garden Club/_folder.json"), &away).unwrap();
    settle(&pc, &mac, &root).await;
    exec(&pc, "UPDATE folders SET name = 'Zed', updated_at = '2026-12-14T10:00:00Z'").await;
    settle(&pc, &mac, &root).await;
    assert_eq!((one(&pc, "SELECT name FROM folders").await.as_deref(), one(&mac, "SELECT name FROM folders").await.as_deref()), (Some("Zed"), Some("Zed")));
}

#[tokio::test]
async fn a_folder_name_given_up_and_used_again_in_one_go() {
    for swap in [false, true, false, true, false, true, false, true] {
        let (pc, mac) = (computer().await, computer().await); let (_d, root) = vault();
        folder(&pc, "a", "Plans").await; folder(&pc, "b", "Drafts").await;
        sync(&pc, &root).await; sync(&pc, &root).await; sync(&mac, &root).await;
        let (first, second) = if swap { ("Plans", "Drafts") } else { ("Drafts", "Plans") };
        exec(&mac, &format!("UPDATE folders SET name = '{first} old', updated_at = '2026-12-14T10:00:00Z' WHERE name = '{first}'")).await;
        exec(&mac, &format!("UPDATE folders SET name = '{first}', updated_at = '2026-12-14T10:00:01Z' WHERE name = '{second}'")).await;
        settle(&mac, &pc, &root).await;
        let q = "SELECT group_concat(name, '|') FROM (SELECT name FROM folders ORDER BY name)";
        assert_eq!(one(&mac, q).await, Some(format!("{first}|{first} old")));
    }
}

#[tokio::test]
async fn a_folder_deleted_during_a_recording_is_still_marked() {
    let (pc, mac, _d, root) = pair().await;
    sync(&pc, &root).await;
    exec(&pc, "UPDATE meetings SET folder_id = NULL").await; exec(&pc, "DELETE FROM folders").await;
    crate::vault::export::export(&pc, &root.to_string_lossy()).await.unwrap(); // recording: no import
    sync(&pc, &root).await;
    let stones = files(&root).keys().filter(|r| r.starts_with("_trash/")).count();
    assert_eq!(stones, 1);
    settle(&pc, &mac, &root).await;
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM folders").await, 0);
}


#[tokio::test]
async fn a_rename_wins_over_a_recorder_whose_clock_is_ahead() {
    let (pc, mac, _d, root) = pair().await;
    sync(&pc, &root).await;
    let note = files(&root).into_iter().find(|(r, _)| r.ends_with(".md") && !r.starts_with('_')).unwrap();
    let ahead = regex::Regex::new("(?m)^updated: .*$").unwrap().replace(std::str::from_utf8(&note.1).unwrap(), "updated: \"2099-01-01T00:00:00.000Z\"").to_string();
    fs::write(root.join(&note.0), ahead).unwrap();
    exec(&pc, "UPDATE vault_base SET changed_at = '2099-01-01T00:00:00.000Z' WHERE kind = 'filing'").await;
    sync(&mac, &root).await;
    exec(&mac, "UPDATE meetings SET title = 'Second'").await;
    settle(&mac, &pc, &root).await;
    for pool in [&pc, &mac] { assert_eq!(one(pool, "SELECT title FROM meetings").await.as_deref(), Some("Second")); }
}

#[tokio::test]
async fn a_person_deleted_elsewhere_stays_when_a_meeting_here_names_them() {
    let (pc, mac, _d, root) = pair().await;
    meeting(&mac, "m2", "Seed swap", None).await;
    settle(&mac, &pc, &root).await;
    let id = one(&pc, "SELECT id FROM people").await.unwrap();
    crate::database::repositories::people::PeopleRepository::delete_person(&pc, &id).await.unwrap();
    settle(&pc, &mac, &root).await;
    assert_eq!(one(&mac, "SELECT p.name FROM meeting_speakers s JOIN people p ON p.id = s.person_id WHERE s.meeting_id = 'm2'").await.as_deref(), Some("Robin Fern"));
}

#[tokio::test]
async fn a_meeting_its_recorder_marked_deleted_goes_though_its_file_is_still_there() {
    let (pc, mac, _d, root) = pair().await;
    let (id, by): (String, String) = sqlx::query_as("SELECT sync_id, origin_device FROM meetings WHERE origin_device IS NOT NULL").fetch_one(&mac).await.unwrap();
    let mark = |by: &str| {
        fs::create_dir_all(root.join(format!("_trash/{id}"))).unwrap();
        fs::write(root.join(format!("_trash/{id}/_deleted.json")), format!("{{\"id\":\"{id}\",\"deleted_at\":\"2026-12-15T10:00:00.000Z\",\"deleted_by\":\"{by}\",\"folder_at_deletion\":null}}\n")).unwrap();
    };
    let device = store::device_id(&mac).await.unwrap();
    mark("dev-0000cccc");
    import::import(&mac, &root, &device).await.unwrap();
    assert_eq!(count(&mac, "SELECT COUNT(*) FROM meetings WHERE origin_device IS NOT NULL").await, 1, "another device's mark says nothing");
    mark(&by);
    for _ in 0..2 {
        import::import(&mac, &root, &device).await.unwrap();
        assert_eq!(count(&mac, "SELECT COUNT(*) FROM meetings WHERE origin_device IS NOT NULL").await, 0, "it goes, and does not come back");
    }
    assert_eq!(count(&pc, "SELECT COUNT(*) FROM meetings").await, 1, "the recorder's own copy is its own to remove");
}
