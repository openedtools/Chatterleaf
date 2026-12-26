//! Sync against real files: what the earlier app wrote (`tests/vault/earlier`), what the iPhone
//! and iPad write, and every conflict case in sync-format.md section 11. All names and meetings
//! are made up (the sample library).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;

use super::files::{self, Line, Note};
use super::{db, read, text, write};
use crate::sample;

const ME: &str = "dev-0a1b2c3d";
const PHONE: &str = "dev-1a2b3c4d";

fn earlier() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vault/earlier")
}

type StateRow = (String, String, String, String, Option<String>, Option<i64>, Option<String>);

struct Lab {
    _dir: tempfile::TempDir,
    pool: SqlitePool,
    root: PathBuf,
    library_file: PathBuf,
}

impl Lab {
    fn folder(&self) -> String {
        self.root.to_string_lossy().to_string()
    }
    fn rel(&self, rel: &str) -> PathBuf {
        rel.split('/').fold(self.root.clone(), |p, c| p.join(c))
    }
    fn put(&self, rel: &str, text: &str) {
        let path = self.rel(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    fn get(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.rel(rel)).ok()
    }
    async fn sync(&self) -> (read::ReadReport, write::WriteReport) {
        let (r, w) = super::sync_folder(&self.pool, &self.folder(), true).await.unwrap();
        (r.unwrap_or_default(), w)
    }
    async fn one<T: for<'r> sqlx::Decode<'r, sqlx::Sqlite> + sqlx::Type<sqlx::Sqlite> + Send + Unpin>(&self, sql: &str) -> T {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string())).fetch_one(&self.pool).await.unwrap()
    }
    async fn exec(&self, sql: &str) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string())).execute(&self.pool).await.unwrap();
    }
}

/// The sample library with the earlier app's vault IDs, and an empty vault folder
async fn lab() -> Lab {
    let dir = tempfile::tempdir().unwrap();
    let library_file = dir.path().join("meeting_minutes.sqlite");
    sample::create(&library_file).await.unwrap();
    let pool = SqlitePoolOptions::new().max_connections(1).connect_with(SqliteConnectOptions::new().filename(&library_file)).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(std::fs::read_to_string(earlier().join("setup.sql")).unwrap())).execute(&pool).await.unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap().join("Vault");
    std::fs::create_dir(&root).unwrap();
    // The same library ID and creation as the earlier app's run, so every byte can match
    std::fs::copy(earlier().join("vault/quire-format.json"), root.join("quire-format.json")).unwrap();
    Lab { _dir: dir, pool, root, library_file }
}

/// Every file under `root`, by path inside it
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    out.sort();
    out
}

fn copy_tree(from: &Path, to: &Path) {
    for (rel, bytes) in tree(from) {
        let path = to.join(&rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

// ===== The two apps share one library and must not fight =====

#[tokio::test]
async fn the_new_app_writes_every_byte_the_earlier_app_wrote() {
    let lab = lab().await;
    let (_, first) = lab.sync().await;
    assert!(first.verified, "{first:?}");
    let want = tree(&earlier().join("vault"));
    let got = tree(&lab.root);
    assert_eq!(got.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>());
    for (rel, bytes) in &want {
        assert_eq!(String::from_utf8_lossy(&got[rel]), String::from_utf8_lossy(bytes), "{rel}");
    }
    let (_, again) = lab.sync().await;
    assert_eq!((again.written, again.changed_in_vault, again.failed), (0, 0, 0), "{again:?}");
    assert!(again.verified);

    // The library's records match the earlier app's, so either app can run next
    let rows: Vec<StateRow> =
        sqlx::query_as("SELECT sync_id, kind, rel_path, sha256, content_key, rev, updated FROM sync_state ORDER BY kind, rel_path").fetch_all(&lab.pool).await.unwrap();
    let theirs: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(earlier().join("sync_state.json")).unwrap()).unwrap();
    assert_eq!(rows.len(), theirs.len());
    for t in &theirs {
        let row = rows.iter().find(|r| r.2 == t["rel_path"].as_str().unwrap()).unwrap();
        assert_eq!((row.0.as_str(), row.1.as_str(), row.3.as_str()), (t["sync_id"].as_str().unwrap(), t["kind"].as_str().unwrap(), t["sha256"].as_str().unwrap()));
        assert_eq!(row.4.as_deref(), t["content_key"].as_str());
        assert_eq!(row.5, t["rev"].as_i64());
        assert_eq!(row.6.as_deref(), t["updated"].as_str());
    }
    let bases: Vec<(String, String, String, Option<String>, String)> =
        sqlx::query_as("SELECT kind, sync_id, name, folder_sync_id, changed_at FROM vault_base ORDER BY kind, sync_id").fetch_all(&lab.pool).await.unwrap();
    let theirs: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(earlier().join("vault_base.json")).unwrap()).unwrap();
    assert_eq!(bases.len(), theirs.len());
    for t in theirs {
        assert!(
            bases.iter().any(|b| b.0 == t["kind"].as_str().unwrap() && b.1 == t["sync_id"].as_str().unwrap() && b.2 == t["name"].as_str().unwrap() && b.3.as_deref() == t["folder_sync_id"].as_str() && b.4 == t["changed_at"].as_str().unwrap()),
            "{t}"
        );
    }
}

#[tokio::test]
async fn a_vault_the_earlier_app_wrote_is_left_as_it_is() {
    let lab = lab().await;
    copy_tree(&earlier().join("vault"), &lab.root);
    let theirs: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(earlier().join("sync_state.json")).unwrap()).unwrap();
    for t in theirs {
        sqlx::query("INSERT INTO sync_state (sync_id, kind, rel_path, sha256, content_key, rev, updated, exported_at) VALUES (?, ?, ?, ?, ?, ?, ?, '2026-12-01T00:00:00.000Z')")
            .bind(t["sync_id"].as_str())
            .bind(t["kind"].as_str())
            .bind(t["rel_path"].as_str())
            .bind(t["sha256"].as_str())
            .bind(t["content_key"].as_str())
            .bind(t["rev"].as_i64())
            .bind(t["updated"].as_str())
            .execute(&lab.pool)
            .await
            .unwrap();
    }
    let before = tree(&lab.root);
    let (read, written) = lab.sync().await;
    assert_eq!((written.written, written.moved, written.deleted, written.changed_in_vault), (0, 0, 0, 0), "{written:?}");
    assert_eq!((read.added, read.updated, read.removed, read.filed), (0, 0, 0, 0), "{read:?}");
    assert_eq!(tree(&lab.root), before);
}

#[tokio::test]
async fn a_lost_record_never_sends_rev_back() {
    let lab = lab().await;
    lab.sync().await;
    lab.exec("UPDATE meetings SET title = 'Heron sightings' WHERE id = 'meeting-heron'").await;
    lab.sync().await;
    let rev = |t: String| Note::parse(&t).unwrap().rev;
    assert_eq!(rev(lab.get("01KA0000000000000000000HER.md").unwrap()), 2);
    // The folder chosen again: the record is gone, the files are not
    lab.exec("DELETE FROM sync_state; DELETE FROM sync_pending;").await;
    let (_, w) = lab.sync().await;
    assert_eq!(w.written, 0, "{w:?}");
    assert_eq!(rev(lab.get("01KA0000000000000000000HER.md").unwrap()), 2);
}

#[tokio::test]
async fn a_newer_copy_of_our_note_is_kept_before_anything_replaces_it() {
    let lab = lab().await;
    lab.sync().await;
    // A library put back from an old copy, while the vault holds a later version of this note
    let rel = "01KA0000000000000000000HER.md";
    let mut later = Note::parse(&lab.get(rel).unwrap()).unwrap();
    later.title = "Heron, later words".into();
    later.rev = 3;
    later.updated = "2026-12-01T10:00:00.000Z".into();
    lab.put(rel, &later.render());
    lab.exec("DELETE FROM sync_state; DELETE FROM sync_pending;").await;
    lab.sync().await;
    let kept = names_in(&lab.root.join("_conflicts"));
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(std::fs::read_to_string(lab.root.join("_conflicts").join(&kept[0])).unwrap().contains("Heron, later words"));
}

// ===== This computer's files in the vault =====

#[tokio::test]
async fn a_note_changed_in_the_vault_is_never_overwritten() {
    let lab = lab().await;
    lab.sync().await;
    let rel = "Garden Club/01KA0000000000000000000P0N.md";
    let edited = lab.get(rel).unwrap().replace("## Notes", "## Notes\n\nTyped in another editor.");
    lab.put(rel, &edited);
    lab.exec("UPDATE meetings SET title = 'Pond committee, March' WHERE id = 'meeting-pond-committee'").await;
    let (_, w) = lab.sync().await;
    assert_eq!(w.changed_in_vault, 1, "{w:?}");
    assert_eq!(lab.get(rel).unwrap(), edited);
}

#[tokio::test]
async fn a_meeting_deleted_here_leaves_a_mark_and_its_text_in_trash() {
    let lab = lab().await;
    lab.sync().await;
    lab.put("_filing/01KA0000000000000000000HER.json", "{}\n");
    lab.exec("UPDATE meetings SET delete_requested_at = '2026-12-01T00:00:00Z' WHERE id = 'meeting-heron'").await;
    let (_, w) = lab.sync().await;
    assert_eq!(w.deleted, 1, "{w:?}");
    assert!(lab.get("01KA0000000000000000000HER.md").is_none());
    assert!(lab.get("_trash/01KA0000000000000000000HER/01KA0000000000000000000HER.md").is_some());
    let mark: serde_json::Value = serde_json::from_str(&lab.get("_trash/01KA0000000000000000000HER/_deleted.json").unwrap()).unwrap();
    assert_eq!(mark["deleted_by"], ME);
    assert!(lab.get("_filing/01KA0000000000000000000HER.json").is_none(), "its title does not stay behind");
    // The sidecar stays a while: a device may be reading it
    assert!(lab.get("01KA0000000000000000000HER.9bab4d87.transcript.json").is_some());
}

#[tokio::test]
async fn a_move_writes_the_new_place_before_the_old_goes() {
    let lab = lab().await;
    lab.sync().await;
    lab.exec("UPDATE meetings SET folder_id = 'folder-pond-watch' WHERE id = 'meeting-heron'").await;
    let (_, w) = lab.sync().await;
    assert_eq!(w.moved, 1, "{w:?}");
    assert!(lab.get("Pond Watch/01KA0000000000000000000HER.md").is_some());
    assert!(lab.get("Pond Watch/01KA0000000000000000000HER.9bab4d87.transcript.json").is_some());
    assert!(lab.get("01KA0000000000000000000HER.md").is_none());
}

#[tokio::test]
async fn a_folder_renamed_only_in_case_keeps_its_directory() {
    let lab = lab().await;
    lab.sync().await;
    lab.exec("UPDATE folders SET name = 'garden club', updated_at = '2026-12-01T00:00:00Z' WHERE id = 'folder-garden-club'").await;
    let (_, w) = lab.sync().await;
    assert!(w.verified, "{w:?}");
    let dirs = super::disk::folder_dirs(&lab.root);
    assert!(dirs.contains(&"garden club".to_string()), "{dirs:?}");
    assert!(!dirs.contains(&"Garden Club".to_string()));
    assert!(lab.get("garden club/01KA0000000000000000000P0N.md").is_some());
}

// ===== What the iPhone and iPad write =====

/// A meeting recorded on the phone, written as the iPhone app writes it
fn phone_note(id: &str, title: &str, rev: i64, words: &[&str]) -> (Note, String) {
    let lines: Vec<Line> = words.iter().enumerate().map(|(i, w)| Line { id: format!("s{i}"), start: i as f64 * 4.0, end: i as f64 * 4.0 + 3.5, speaker: Some(1), text: w.to_string() }).collect();
    let sidecar = files::render_sidecar(id, &lines);
    let sha = text::sha256(sidecar.as_bytes());
    let note = Note {
        id: id.into(),
        title: title.into(),
        created: "2026-11-30T08:00:00.000Z".into(),
        updated: format!("2026-11-30T08:{:02}:00.000Z", 10 + rev),
        updated_by: PHONE.into(),
        rev,
        started: Some("2026-11-30T08:00:00.000Z".into()),
        ended: Some("2026-11-30T08:00:12.000Z".into()),
        duration_s: Some(12),
        language: Some("en".into()),
        source: "recorded".into(),
        mode: "audio".into(),
        speakers: vec![files::Speaker { slot: 1, name: "Sam".into(), person: Some("01KA00000000000000000000SM".into()) }],
        transcript: Some(files::TranscriptLink { file: files::sidecar_name(id, &sha), sha256: sha, segments: lines.len() as i64 }),
        summary: Some(files::SummaryInfo { status: "done".into(), generated_at: Some("2026-11-30T08:05:00.000Z".into()), model: Some("on-device".into()) }),
        audio: files::Audio { retention: "keep".into(), expires: None, state: "none".into(), deleted_at: None },
        other: Vec::new(),
        body: files::compose_body(Some("Agreed to paint the benches."), Some("Bring brushes.")),
    };
    (note, sidecar)
}

const PHONE_NOTE: &str = "01KB0000000000000000000PH1";

fn put_phone(lab: &Lab, dir: &str, note: &Note, sidecar: &str) {
    let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    lab.put(&format!("{prefix}{}", note.transcript.as_ref().unwrap().file), sidecar);
    lab.put(&format!("{prefix}{}.md", note.id), &note.render());
    lab.put(&format!("_devices/{PHONE}.json"), &format!("{{\"quire\":1,\"id\":\"{PHONE}\",\"name\":\"iPhone\",\"platform\":\"ios\"}}\n"));
}

#[tokio::test]
async fn a_meeting_from_the_phone_comes_in_read_only_and_labelled() {
    let lab = lab().await;
    lab.sync().await;
    let (note, sidecar) = phone_note(PHONE_NOTE, "Bench painting", 1, &["We start Saturday.", "Bring old clothes."]);
    put_phone(&lab, "Garden Club", &note, &sidecar);
    let (r, w) = lab.sync().await;
    assert_eq!(r.added, 1, "{r:?}");
    assert!(w.verified);
    let id = format!("meeting-{PHONE_NOTE}");
    assert_eq!(lab.one::<String>(&format!("SELECT origin_device FROM meetings WHERE id = '{id}'")).await, PHONE);
    assert_eq!(lab.one::<String>(&format!("SELECT folder_id FROM meetings WHERE id = '{id}'")).await, sample::GARDEN);
    assert_eq!(lab.one::<i64>(&format!("SELECT COUNT(*) FROM transcripts WHERE meeting_id = '{id}'")).await, 2);
    assert_eq!(lab.one::<String>(&format!("SELECT person_id FROM meeting_speakers WHERE meeting_id = '{id}'")).await, "person-sam");
    assert_eq!(lab.one::<String>(&format!("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = '{id}'")).await, "Bring brushes.");
    assert!(lab.one::<String>(&format!("SELECT result FROM summary_processes WHERE meeting_id = '{id}'")).await.contains("paint the benches"));
    assert_eq!(super::recorded_on(&lab.pool, &id).await.unwrap().as_deref(), Some("iPhone"));
    // The library itself refuses to change another device's transcript
    assert!(sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE transcripts SET transcript = 'x' WHERE meeting_id = '{id}'"))).execute(&lab.pool).await.is_err());
    // This computer never writes the phone's note
    assert_eq!(lab.get(&format!("Garden Club/{PHONE_NOTE}.md")).unwrap(), note.render());

    // A later version replaces it whole; the record makes the next run a no-op
    let (note2, sidecar2) = phone_note(PHONE_NOTE, "Bench painting", 2, &["We start Sunday instead."]);
    put_phone(&lab, "Garden Club", &note2, &sidecar2);
    let (r, _) = lab.sync().await;
    assert_eq!(r.updated, 1, "{r:?}");
    assert_eq!(lab.one::<i64>(&format!("SELECT COUNT(*) FROM transcripts WHERE meeting_id = '{id}'")).await, 1);
    let (r, _) = lab.sync().await;
    assert_eq!((r.added, r.updated), (0, 0));

    // Deleted on the phone: only a mark from its recorder removes it
    lab.put(&format!("_trash/{PHONE_NOTE}/_deleted.json"), &format!("{{\"id\":\"{PHONE_NOTE}\",\"deleted_at\":\"2026-12-01T00:00:00.000Z\",\"deleted_by\":\"dev-99999999\",\"folder_at_deletion\":null}}\n"));
    let (r, _) = lab.sync().await;
    assert_eq!(r.removed, 0, "another device cannot delete the phone's meeting");
    lab.put(&format!("_trash/{PHONE_NOTE}/_deleted.json"), &format!("{{\"id\":\"{PHONE_NOTE}\",\"deleted_at\":\"2026-12-01T00:00:00.000Z\",\"deleted_by\":\"{PHONE}\",\"folder_at_deletion\":null}}\n"));
    let (r, _) = lab.sync().await;
    assert_eq!(r.removed, 1, "{r:?}");
    assert_eq!(lab.one::<i64>(&format!("SELECT COUNT(*) FROM meetings WHERE id = '{id}'")).await, 0);
}

#[tokio::test]
async fn a_note_waits_for_its_transcript() {
    let lab = lab().await;
    let (note, sidecar) = phone_note(PHONE_NOTE, "Bench painting", 1, &["Hello."]);
    lab.put(&format!("{PHONE_NOTE}.md"), &note.render());
    let (r, _) = lab.sync().await;
    assert_eq!((r.added, r.waiting), (0, 1));
    // A sidecar that does not match its hash is not the one the note means
    lab.put(&note.transcript.as_ref().unwrap().file, &sidecar.replace("Hello.", "Changed."));
    let (r, _) = lab.sync().await;
    assert_eq!((r.added, r.waiting), (0, 1));
    lab.put(&note.transcript.as_ref().unwrap().file, &sidecar);
    let (r, _) = lab.sync().await;
    assert_eq!((r.added, r.waiting), (1, 0));
}

#[tokio::test]
async fn a_note_in_two_places_counts_where_it_is_newer() {
    let lab = lab().await;
    lab.sync().await;
    let (old, old_side) = phone_note(PHONE_NOTE, "Bench painting", 1, &["Old words."]);
    let (new, new_side) = phone_note(PHONE_NOTE, "Bench painting", 2, &["New words."]);
    put_phone(&lab, "Garden Club", &old, &old_side);
    put_phone(&lab, "Pond Watch", &new, &new_side);
    lab.sync().await;
    let id = format!("meeting-{PHONE_NOTE}");
    assert_eq!(lab.one::<String>(&format!("SELECT folder_id FROM meetings WHERE id = '{id}'")).await, sample::POND);
    assert_eq!(lab.one::<String>(&format!("SELECT transcript FROM transcripts WHERE meeting_id = '{id}'")).await, "New words.");
}

#[tokio::test]
async fn files_that_break_the_rules_are_passed_over() {
    let lab = lab().await;
    lab.put("01KB0000000000000000000BAD.md", "---\nquire: 1\nid: \"01KB0000000000000000000BAD\"\ntitle: yes\n---\n");
    lab.put("_people/01KB0000000000000000000BAD.md", "not a person");
    lab.put("_filing/01KB0000000000000000000BAD.json", "{\"quire\":1}");
    lab.put("_devices/dev-zzzzzzzz.json", "{}");
    let (r, w) = lab.sync().await;
    assert_eq!(r.skipped, 3, "{r:?}");
    assert!(w.verified);
}

// ===== Titles and folders: the latest change wins (section 11) =====

fn filing(id: &str, title: &str, folder: Option<&str>, at: &str, by: &str) -> String {
    files::Filing { quire: 1, id: id.into(), title: title.into(), folder: folder.map(str::to_string), updated: at.into(), updated_by: by.into() }.render()
}

const HER: &str = "01KA0000000000000000000HER";

#[tokio::test]
async fn a_title_changed_on_the_phone_comes_here() {
    let lab = lab().await;
    lab.sync().await;
    lab.put(&format!("_filing/{HER}.json"), &filing(HER, "Heron, renamed on the phone", Some("01KA0000000000000000000PND"), "2026-12-01T09:00:00.000Z", PHONE));
    let (r, w) = lab.sync().await;
    assert_eq!(r.updated, 1, "{r:?}");
    assert_eq!(lab.one::<String>("SELECT title FROM meetings WHERE id = 'meeting-heron'").await, "Heron, renamed on the phone");
    assert_eq!(lab.one::<String>("SELECT folder_id FROM meetings WHERE id = 'meeting-heron'").await, sample::POND);
    // Our note follows: written in its new place with the new title
    assert!(w.verified);
    assert!(lab.get(&format!("Pond Watch/{HER}.md")).unwrap().contains("Heron, renamed on the phone"));
    let (r, w) = lab.sync().await;
    assert_eq!((r.updated, r.filed, w.written), (0, 0, 0), "nothing goes back and forth");
}

#[tokio::test]
async fn changes_on_both_sides_merge_by_field() {
    let lab = lab().await;
    lab.sync().await;
    // The phone moves it; this computer renames it
    lab.put(&format!("_filing/{HER}.json"), &filing(HER, "Heron sighting follow-up", Some("01KA0000000000000000000PND"), "2026-12-01T09:00:00.000Z", PHONE));
    lab.exec("UPDATE meetings SET title = 'Heron, renamed here' WHERE id = 'meeting-heron'").await;
    let (r, _) = lab.sync().await;
    assert_eq!(lab.one::<String>("SELECT title FROM meetings WHERE id = 'meeting-heron'").await, "Heron, renamed here");
    assert_eq!(lab.one::<String>("SELECT folder_id FROM meetings WHERE id = 'meeting-heron'").await, sample::POND);
    // The merged result goes back for everyone, stamped after the phone's change
    assert_eq!(r.filed, 1, "{r:?}");
    let back: files::Filing = serde_json::from_str(&lab.get(&format!("_filing/{HER}.json")).unwrap()).unwrap();
    assert_eq!((back.title.as_str(), back.folder.as_deref(), back.updated_by.as_str()), ("Heron, renamed here", Some("01KA0000000000000000000PND"), ME));
    assert!(back.updated.as_str() > "2026-12-01T09:00:00.000Z");
}

#[tokio::test]
async fn a_title_changed_here_after_the_phone_wins_and_an_old_filing_changes_nothing() {
    let lab = lab().await;
    lab.sync().await;
    lab.put(&format!("_filing/{HER}.json"), &filing(HER, "From the phone", None, "2026-12-01T09:00:00.000Z", PHONE));
    lab.sync().await;
    lab.exec("UPDATE meetings SET title = 'From this computer' WHERE id = 'meeting-heron'").await;
    lab.sync().await;
    assert_eq!(lab.one::<String>("SELECT title FROM meetings WHERE id = 'meeting-heron'").await, "From this computer");
    // An old copy arriving late (a cloud drive catching up) is older than what it would replace
    lab.put(&format!("_filing/{HER}.json"), &filing(HER, "From the phone", None, "2026-12-01T09:00:00.000Z", PHONE));
    lab.sync().await;
    assert_eq!(lab.one::<String>("SELECT title FROM meetings WHERE id = 'meeting-heron'").await, "From this computer");
}

// ===== Folders and people =====

fn folder_file(id: &str, name: &str, by: &str) -> String {
    files::Folder { quire: 1, id: id.into(), name: name.into(), created: "2026-11-01T00:00:00.000Z".into(), updated: "2026-11-01T00:00:00.000Z".into(), updated_by: by.into() }.render()
}

#[tokio::test]
async fn folders_from_the_phone_merge_by_name_or_arrive() {
    let lab = lab().await;
    // Not in the vault yet here: a folder of the same name from the phone becomes the same folder
    lab.exec("UPDATE folders SET sync_id = NULL WHERE id = 'folder-neighbourhood'").await;
    lab.put("Neighbourhood/_folder.json", &folder_file("01KB000000000000000000NBH2", "neighbourhood", PHONE));
    lab.put("Allotments/_folder.json", &folder_file("01KB000000000000000000A7T1", "Allotments", PHONE));
    let (r, w) = lab.sync().await;
    assert!(r.folders_changed && w.verified, "{r:?} {w:?}");
    assert_eq!(lab.one::<String>("SELECT sync_id FROM folders WHERE id = 'folder-neighbourhood'").await, "01KB000000000000000000NBH2");
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM folders WHERE name = 'Allotments'").await, 1);
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM folders").await, 4);
}

#[tokio::test]
async fn two_folders_with_one_name_number_the_larger_id() {
    let lab = lab().await;
    lab.sync().await;
    // Made on the phone before it saw this computer's "Pond Watch", with a larger ID
    lab.put("Pond Watch (2)/_folder.json", &folder_file("01KB0000000000000000000PW2", "Pond Watch", PHONE));
    lab.sync().await;
    assert_eq!(lab.one::<String>("SELECT name FROM folders WHERE sync_id = '01KB0000000000000000000PW2'").await, "Pond Watch (2)");
    assert_eq!(lab.one::<String>("SELECT name FROM folders WHERE id = 'folder-pond-watch'").await, "Pond Watch");
}

#[tokio::test]
async fn a_folder_deleted_on_the_phone_goes_and_its_meetings_stay() {
    let lab = lab().await;
    lab.sync().await;
    lab.put("_trash/01KA0000000000000000000PND/_deleted.json", &format!("{{\"id\":\"01KA0000000000000000000PND\",\"deleted_at\":\"2026-12-01T00:00:00.000Z\",\"deleted_by\":\"{PHONE}\",\"folder_at_deletion\":null}}\n"));
    std::fs::remove_file(lab.rel("Pond Watch/_folder.json")).unwrap();
    let (r, w) = lab.sync().await;
    assert!(r.folders_changed && w.verified, "{r:?} {w:?}");
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM folders WHERE id = 'folder-pond-watch'").await, 0);
    assert_eq!(lab.one::<Option<String>>("SELECT folder_id FROM meetings WHERE id = 'meeting-lily-pads'").await, None);
    assert!(lab.get("01KA0000000000000000000PAD.md").is_some(), "the meeting is written unfiled");
}

#[tokio::test]
async fn a_folder_deleted_here_is_marked_for_the_others() {
    let lab = lab().await;
    lab.sync().await;
    lab.exec("UPDATE meetings SET folder_id = NULL WHERE folder_id = 'folder-neighbourhood'; DELETE FROM folders WHERE id = 'folder-neighbourhood';").await;
    lab.sync().await;
    assert!(lab.get("_trash/01KA0000000000000000000NBH/_deleted.json").is_some());
    assert!(!lab.root.join("Neighbourhood").exists());
}

#[tokio::test]
async fn people_from_the_phone_join_by_name_or_arrive() {
    let lab = lab().await;
    let person = |id: &str, name: &str| files::Person {
        id: id.into(),
        name: name.into(),
        aliases: vec![],
        created: "2026-11-01T00:00:00.000Z".into(),
        updated: "2026-11-01T00:00:00.000Z".into(),
        updated_by: PHONE.into(),
        rev: 1,
        merged_into: None,
        other: vec![],
        body: "\nGrows tomatoes.\n".into(),
    };
    lab.put("_people/01KB0000000000000000000J01.md", &person("01KB0000000000000000000J01", "Jo").render());
    lab.put("_people/01KB0000000000000000000SA2.md", &person("01KB0000000000000000000SA2", "sam").render());
    lab.sync().await;
    assert_eq!(lab.one::<String>("SELECT origin_device FROM people WHERE name = 'Jo'").await, PHONE);
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM people WHERE name = 'Sam' COLLATE NOCASE").await, 1, "the same name is the same person");
    // Deleted by the phone, which added Jo
    lab.put("_trash/01KB0000000000000000000J01/_deleted.json", &format!("{{\"id\":\"01KB0000000000000000000J01\",\"deleted_at\":\"2026-12-01T00:00:00.000Z\",\"deleted_by\":\"{PHONE}\",\"folder_at_deletion\":null}}\n"));
    lab.sync().await;
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM people WHERE name = 'Jo'").await, 0);
}

// ===== Settings actions =====

#[tokio::test]
async fn nothing_is_read_while_recording() {
    let lab = lab().await;
    let (note, sidecar) = phone_note(PHONE_NOTE, "Bench painting", 1, &["Hello."]);
    put_phone(&lab, "", &note, &sidecar);
    let (read, written) = super::sync_folder(&lab.pool, &lab.folder(), false).await.unwrap();
    assert!(read.is_none() && written.verified);
    assert_eq!(lab.one::<i64>(&format!("SELECT COUNT(*) FROM meetings WHERE sync_id = '{PHONE_NOTE}'")).await, 0);
}

#[tokio::test]
async fn removing_files_takes_only_what_is_ours_and_unchanged() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    lab.sync().await;
    let edited = lab.get(&format!("{HER}.md")).unwrap() + "\nMine now.\n";
    lab.put(&format!("{HER}.md"), &edited);
    lab.put("Garden Club/my own file.txt", "keep me");
    let sync = super::Sync::new(lab.root.parent().unwrap().to_path_buf(), false);
    let report = super::remove_files(&sync, &lab.pool).await.unwrap();
    assert_eq!(report.kept, 1, "{report:?}");
    assert!(report.removed > 10);
    assert_eq!(lab.get(&format!("{HER}.md")).unwrap(), edited);
    assert_eq!(lab.get("Garden Club/my own file.txt").unwrap(), "keep me");
    assert!(lab.get("_people/01KA00000000000000000000SM.md").is_none());
    assert!(!db::settings(&lab.pool).await.unwrap().enabled);
}

#[tokio::test]
async fn joining_a_library_makes_a_safety_copy_first() {
    let lab = lab().await;
    let sync = super::Sync::new(lab.root.parent().unwrap().to_path_buf(), true);
    super::turn_on(&sync, &lab.pool, &lab.library_file, &lab.folder(), false).await.unwrap();
    let copies = names_in(&lab.library_file.parent().unwrap().join("backups"));
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies[0].starts_with("meeting_minutes.before-sync."));
    assert!(db::settings(&lab.pool).await.unwrap().enabled);
}

#[tokio::test]
async fn a_development_build_syncs_only_inside_its_data_folder() {
    let lab = lab().await;
    let elsewhere = tempfile::tempdir().unwrap();
    let sync = super::Sync::new(lab.root.parent().unwrap().to_path_buf(), true);
    assert!(super::turn_on(&sync, &lab.pool, &lab.library_file, &elsewhere.path().to_string_lossy(), true).await.is_err());
    assert!(super::turn_on(&sync, &lab.pool, &lab.library_file, &lab.root.join("New").to_string_lossy(), true).await.is_ok());
    assert!(lab.root.join("New").is_dir());
}

#[tokio::test]
async fn sync_never_shares_the_markdown_folder() {
    let lab = lab().await;
    sqlx::query("INSERT INTO markdown_export_settings (id, enabled, folder) VALUES (1, 1, ?)").bind(lab.folder()).execute(&lab.pool).await.unwrap();
    let sync = super::Sync::new(lab.root.parent().unwrap().to_path_buf(), false);
    let err = super::turn_on(&sync, &lab.pool, &lab.library_file, &lab.root.join("Inside").to_string_lossy(), true).await.unwrap_err();
    assert!(err.contains("Markdown"));
}

/// A development build on a copied library whose settings still point at the real vault and
/// export folder: nothing there is written, renamed or deleted, by any path
#[tokio::test]
async fn a_copied_library_pointing_outside_the_data_folder_touches_nothing_there() {
    let lab = lab().await;
    // The "real" vault and export folder, outside the data folder, with files in them
    let real = tempfile::tempdir().unwrap();
    let real_vault = dunce::canonicalize(real.path()).unwrap().join("Vault");
    copy_tree(&lab.root, &real_vault);
    lab.sync().await;
    copy_tree(&lab.root, &real_vault);
    let real_md = dunce::canonicalize(real.path()).unwrap().join("Notes");
    std::fs::create_dir(&real_md).unwrap();
    std::fs::write(real_md.join("2026-08-05 Heron sighting follow-up.md"), "theirs").unwrap();
    let before = (tree(&real_vault), tree(&real_md));
    db::turn_on(&lab.pool, &real_vault.to_string_lossy(), &Default::default()).await.unwrap();
    sqlx::query("INSERT OR REPLACE INTO markdown_export_settings (id, enabled, folder) VALUES (1, 1, ?)").bind(real_md.to_string_lossy().to_string()).execute(&lab.pool).await.unwrap();
    lab.exec("UPDATE meetings SET title = 'Changed in the copy' WHERE id = 'meeting-heron'").await;
    lab.exec("UPDATE meetings SET delete_requested_at = '2026-12-01T00:00:00Z' WHERE id = 'meeting-pond-committee'").await;

    let _fence = crate::fence::for_this_thread(lab.root.parent().unwrap());
    assert!(super::sync_folder(&lab.pool, &real_vault.to_string_lossy(), true).await.is_err());
    assert!(write::write_vault(&lab.pool, &real_vault.to_string_lossy()).await.is_err(), "the writer itself refuses");
    let sync = super::Sync::new(lab.root.parent().unwrap().to_path_buf(), false);
    assert!(super::remove_files(&sync, &lab.pool).await.is_err());
    assert!(crate::markdown::run(&lab.pool, None, true, crate::markdown::Zone::Utc).await.is_err());
    // The lowest level refuses too, whoever calls it
    assert!(super::disk::write(&real_vault, "x.md", b"x").is_err());
    assert!(super::disk::remove(&real_vault, "quire-format.json").is_err());
    assert_eq!((tree(&real_vault), tree(&real_md)), before);
}

// ===== Never while recording, never beside the earlier app =====

const HERON_NOTE: &str = "01KA0000000000000000000HER.md";

#[tokio::test]
async fn a_meeting_being_recorded_or_saved_is_never_written_and_its_files_are_held() {
    let lab = lab().await;
    let recording = |id: &str| id == "meeting-heron";
    let (_, w) = super::sync_folder_with(&lab.pool, &lab.folder(), true, &recording).await.unwrap();
    assert!(w.verified);
    assert!(lab.get(HERON_NOTE).is_none(), "not written while it records");
    assert!(names_in(&lab.root).iter().all(|n| !n.starts_with("01KA0000000000000000000HER")));
    assert!(lab.get("Garden Club/01KA0000000000000000000P0N.md").is_some(), "the others are");
    // Saved: written once, then
    lab.sync().await;
    let written = lab.get(HERON_NOTE).unwrap();
    // Recorded again (or being saved) while deleted or changed here: its files stay as they are
    lab.exec("UPDATE meetings SET title = 'Heron, part two', delete_requested_at = '2026-12-01T00:00:00Z' WHERE id = 'meeting-heron'").await;
    let (_, w) = super::sync_folder_with(&lab.pool, &lab.folder(), true, &recording).await.unwrap();
    assert_eq!((w.deleted, w.written), (0, 0), "{w:?}");
    assert_eq!(lab.get(HERON_NOTE).unwrap(), written);
    assert!(lab.one::<i64>("SELECT COUNT(*) FROM sync_state WHERE sync_id = '01KA0000000000000000000HER'").await >= 2, "its records stay");
}

async fn turned_on(lab: &Lab, gate: super::Gate) -> super::Sync {
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    super::Sync::with_gate(lab.root.parent().unwrap().to_path_buf(), false, gate)
}

#[tokio::test]
async fn a_run_waits_while_recording() {
    let lab = lab().await;
    let sync = turned_on(&lab, Box::new(|| crate::earlier_app::Presence::Closed)).await;
    let before = tree(&lab.root);
    assert!(sync.run(&lab.pool, &|| true).await.unwrap().is_none());
    assert_eq!(tree(&lab.root), before);
    assert!(sync.run(&lab.pool, &|| false).await.unwrap().is_some());
    assert!(lab.get(HERON_NOTE).is_some());
}

#[tokio::test]
async fn nothing_is_written_while_the_earlier_app_is_open() {
    let lab = lab().await;
    let sync = turned_on(&lab, Box::new(|| crate::earlier_app::Presence::Open)).await;
    let before = tree(&lab.root);
    assert_eq!(sync.run(&lab.pool, &|| false).await.unwrap_err(), super::EARLIER_APP_OPEN);
    assert_eq!(tree(&lab.root), before);
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM sync_state").await, 0);
}

#[tokio::test]
async fn one_copy_of_this_app_syncs_at_a_time() {
    let lab = lab().await;
    let sync = turned_on(&lab, Box::new(|| crate::earlier_app::Presence::Closed)).await;
    let held = super::take_run_lock(lab.root.parent().unwrap()).unwrap();
    assert!(sync.run(&lab.pool, &|| false).await.unwrap_err().contains("Another copy"));
    assert!(lab.get(HERON_NOTE).is_none());
    drop(held);
    assert!(sync.run(&lab.pool, &|| false).await.is_ok());
}

#[tokio::test]
async fn a_record_changed_by_the_other_app_during_a_run_is_kept() {
    let lab = lab().await;
    lab.sync().await;
    let before = db::written(&lab.pool).await.unwrap();
    // The earlier app finished a run in between and recorded a file of its own
    lab.exec("INSERT INTO sync_state (sync_id, kind, rel_path, sha256, exported_at) VALUES ('01KA00000000000000000OTHER', 'note', 'Other.md', 'abc', '2026-12-01T00:00:00Z')").await;
    lab.exec("INSERT INTO sync_pending (sync_id, kind, rel_path, sha256, exported_at) VALUES ('01KA00000000000000000OTHER', 'note', 'Other2.md', 'abc', '2026-12-01T00:00:00Z')").await;
    assert!(!db::replace_written(&lab.pool, &before, &[], &[]).await.unwrap());
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM sync_state").await, before.len() as i64 + 1);
    // Replacing clears only the pending rows a run names
    let now = db::written(&lab.pool).await.unwrap();
    assert!(db::replace_written(&lab.pool, &now, &[], &now).await.unwrap());
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM sync_pending WHERE rel_path = 'Other2.md'").await, 1, "another run's pending row stays");
}

#[tokio::test]
async fn an_old_sidecar_a_kept_conflict_points_at_stays() {
    let lab = lab().await;
    lab.sync().await;
    let old_note = lab.get(HERON_NOTE).unwrap();
    let old_side: String = lab.one("SELECT rel_path FROM sync_state WHERE kind = 'sidecar' AND sync_id = '01KA0000000000000000000HER'").await;
    // The transcript changes, so a new sidecar is written; the old one is long past its days
    lab.exec("UPDATE transcripts SET transcript = 'The heron came back three times.' WHERE meeting_id = 'meeting-heron'").await;
    lab.sync().await;
    lab.exec(&format!("UPDATE sync_state SET exported_at = '2026-01-01T00:00:00Z' WHERE rel_path = '{old_side}'")).await;
    // A losing copy of the note, kept in _conflicts, still points at the old sidecar
    lab.put("_conflicts/01KA0000000000000000000HER.dev-1a2b3c4d.20261201T000000Z.md", &old_note);
    lab.sync().await;
    assert!(lab.get(&old_side).is_some(), "kept while the conflict copy points at it");
    // Without it, the old sidecar goes
    std::fs::remove_file(lab.rel("_conflicts/01KA0000000000000000000HER.dev-1a2b3c4d.20261201T000000Z.md")).unwrap();
    lab.sync().await;
    assert!(lab.get(&old_side).is_none());
}

#[tokio::test]
async fn a_folder_becomes_a_library_only_when_the_person_asks() {
    let lab = lab().await;
    let sync = super::Sync::with_gate(lab.root.parent().unwrap().to_path_buf(), false, Box::new(|| crate::earlier_app::Presence::Closed));
    let plain = lab.root.parent().unwrap().join("Plain");
    std::fs::create_dir(&plain).unwrap();
    let folder = plain.to_string_lossy().to_string();
    let preview = super::preview(&sync, &lab.pool, &folder).await.unwrap();
    assert!(!preview.found && !preview.downloading);
    assert_eq!(super::turn_on(&sync, &lab.pool, &lab.library_file, &folder, false).await.unwrap_err(), super::ASK_FIRST);
    assert!(names_in(&plain).is_empty(), "nothing written without the answer");
    super::turn_on(&sync, &lab.pool, &lab.library_file, &folder, true).await.unwrap();
    assert!(plain.join("quire-format.json").is_file());
}

#[tokio::test]
async fn an_empty_or_undownloaded_library_folder_is_never_made_a_new_library() {
    let lab = lab().await;
    lab.sync().await;
    // The drive is not connected: an empty folder where the library was
    let gone = lab.root.parent().unwrap().join("Gone");
    std::fs::create_dir(&gone).unwrap();
    let folder = gone.to_string_lossy().to_string();
    db::turn_on(&lab.pool, &folder, &Default::default()).await.unwrap();
    let sync = super::Sync::with_gate(lab.root.parent().unwrap().to_path_buf(), false, Box::new(|| crate::earlier_app::Presence::Closed));
    assert_eq!(sync.run(&lab.pool, &|| false).await.unwrap_err(), write::NOT_A_LIBRARY);
    assert!(names_in(&gone).is_empty());
    // iCloud has only a placeholder of the marker yet
    std::fs::write(gone.join(".quire-format.json.icloud"), "stub").unwrap();
    assert_eq!(sync.run(&lab.pool, &|| false).await.unwrap_err(), write::STILL_DOWNLOADING);
    assert!(super::preview(&sync, &lab.pool, &folder).await.unwrap().downloading);
    assert!(super::turn_on(&sync, &lab.pool, &lab.library_file, &folder, true).await.is_err(), "not even when asked, while it downloads");
    assert_eq!(names_in(&gone), [".quire-format.json.icloud"]);
}

#[tokio::test]
async fn a_deleted_meeting_s_sidecar_stays_while_its_note_is_in_trash() {
    let lab = lab().await;
    lab.sync().await;
    let side: String = lab.one("SELECT rel_path FROM sync_state WHERE kind = 'sidecar' AND sync_id = '01KA0000000000000000000HER'").await;
    lab.exec("UPDATE meetings SET delete_requested_at = '2026-12-01T00:00:00Z' WHERE id = 'meeting-heron'").await;
    lab.sync().await;
    assert!(lab.get("_trash/01KA0000000000000000000HER/01KA0000000000000000000HER.md").is_some());
    // Past the sidecar's own days, but inside the 30 days the note can be put back
    lab.exec(&format!("UPDATE sync_state SET exported_at = '{}' WHERE rel_path = '{side}'", super::text::stamp(chrono::Utc::now() - chrono::Duration::days(10)))).await;
    lab.sync().await;
    assert!(lab.get(&side).is_some(), "kept while the note in _trash points at it");
}

#[tokio::test]
async fn when_the_earlier_app_cannot_be_told_the_person_may_sync_anyway() {
    let lab = lab().await;
    let sync = turned_on(&lab, Box::new(|| crate::earlier_app::Presence::Unknown("the running programs could not be listed".into()))).await;
    let why = sync.run(&lab.pool, &|| false).await.unwrap_err();
    assert!(why.contains("could not tell"), "{why}");
    assert!(sync.may_sync_anyway());
    assert!(lab.get(HERON_NOTE).is_none());
    sync.sync_anyway();
    assert!(!sync.may_sync_anyway());
    sync.run(&lab.pool, &|| false).await.unwrap();
    assert!(lab.get(HERON_NOTE).is_some());
}

#[test]
fn a_bad_hash_or_far_too_many_keys_is_refused_and_never_stops_sync() {
    let (note, _) = phone_note(PHONE_NOTE, "Bench painting", 1, &["We start Saturday."]);
    let sha = note.transcript.as_ref().unwrap().sha256.clone();
    assert!(Note::parse(&note.render()).is_ok());
    assert!(Note::parse(&note.render().replace(&sha, "aaaaaaa\u{20ac}")).is_err());
    assert_eq!(files::sidecar_name("n", "aaaaaaa\u{20ac}"), "n.aaaaaaa\u{20ac}.transcript.json");
    let many: String = (0..2000).map(|n| format!("k{n}: 1\n")).collect();
    assert!(Note::parse(&format!("---\n{many}---\n")).is_err());
}

#[test]
fn a_heading_inside_a_part_stays_in_that_part() {
    let body = files::compose_body(Some("Agreed.\n\n## Notes\n\nFrom the summary"), Some("Mine\n## Summary\nstill mine"));
    let (summary, notes) = files::body_parts(&body);
    assert_eq!(summary.unwrap(), "Agreed.\n\n### Notes\n\nFrom the summary");
    assert_eq!(notes.unwrap(), "Mine\n### Summary\nstill mine");
}

#[tokio::test]
async fn a_new_summary_that_was_stopped_leaves_the_earlier_one_on_the_other_devices() {
    let lab = lab().await;
    let id = lab.one::<String>("SELECT meeting_id FROM summary_processes WHERE LOWER(status) = 'completed' LIMIT 1").await;
    let before = super::db::note_source(&lab.pool, &id).await.unwrap().unwrap().summary;
    assert!(before.is_some());
    for ended in ["cancelled", "failed"] {
        lab.exec(&format!("UPDATE summary_processes SET status = '{ended}' WHERE meeting_id = '{id}'")).await;
        assert_eq!(super::db::note_source(&lab.pool, &id).await.unwrap().unwrap().summary, before, "{ended}");
    }
}

// ===== The iPhone moved the library to iCloud first =====

/// The iPhone's copy of the library: every file as it is, under a marker of its own
fn phone_copies(lab: &Lab) -> PathBuf {
    let cloud = lab.root.parent().unwrap().join("Cloud");
    copy_tree(&lab.root, &cloud);
    let marker = lab.get("quire-format.json").unwrap();
    let id = files::Marker::parse(&marker).unwrap().vault_id;
    std::fs::write(cloud.join("quire-format.json"), marker.replace(&id, "01KC0000000000000000000CXD")).unwrap();
    cloud
}

/// Changes to `cloud` as Settings does, then one run there
async fn moves_to(lab: &Lab, cloud: &Path) -> write::WriteReport {
    let sync = super::Sync::with_gate(lab.root.parent().unwrap().to_path_buf(), false, Box::new(|| crate::earlier_app::Presence::Closed));
    let folder = cloud.to_string_lossy().to_string();
    super::turn_on(&sync, &lab.pool, &lab.library_file, &folder, false).await.unwrap();
    super::sync_folder(&lab.pool, &folder, true).await.unwrap().1
}

fn text_at(root: &Path, rel: &str) -> Option<String> {
    std::fs::read_to_string(root.join(rel)).ok()
}

#[tokio::test]
async fn what_was_deleted_here_after_the_phone_moved_goes_there_too() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    lab.sync().await;
    let cloud = phone_copies(&lab);
    assert!(cloud.join(HERON_NOTE).exists());
    // One deletion the old folder knows of, and a folder deleted
    lab.exec("UPDATE meetings SET delete_requested_at = '2026-12-01T00:00:00Z' WHERE id = 'meeting-heron'").await;
    lab.exec("UPDATE meetings SET folder_id = NULL WHERE folder_id = 'folder-garden-club'").await;
    let garden = lab.one::<String>("SELECT sync_id FROM folders WHERE id = 'folder-garden-club'").await;
    lab.exec("DELETE FROM folders WHERE id = 'folder-garden-club'").await;
    lab.sync().await;
    lab.sync().await;
    lab.exec("DELETE FROM meetings WHERE id = 'meeting-heron'").await;
    let before = tree(&lab.root);

    let w = moves_to(&lab, &cloud).await;
    assert!(w.verified, "{w:?}");
    assert_eq!(w.deleted, 1, "{w:?}");
    assert!(!cloud.join(HERON_NOTE).exists());
    assert!(text_at(&cloud, &format!("_trash/{HER}/{HER}.md")).is_some(), "it can still be put back");
    let mark: files::Tombstone = serde_json::from_str(&text_at(&cloud, &format!("_trash/{HER}/_deleted.json")).unwrap()).unwrap();
    assert_eq!(mark.deleted_by, ME);
    assert!(text_at(&cloud, &format!("_trash/{garden}/_deleted.json")).is_some());
    assert!(!cloud.join("Garden Club/_folder.json").exists());
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM folders WHERE name = 'Garden Club'").await, 0, "the folder does not come back");
    assert_eq!(tree(&lab.root), before, "the old folder is left as it was");
    let folder = cloud.to_string_lossy().to_string();
    let (r, w) = super::sync_folder(&lab.pool, &folder, true).await.unwrap();
    assert_eq!((w.written, w.deleted, r.unwrap().filed), (0, 0, 0), "nothing goes back and forth");
}

#[tokio::test]
async fn a_deletion_the_old_folder_never_heard_of_goes_there_too() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    lab.sync().await;
    let cloud = phone_copies(&lab);
    lab.exec("DELETE FROM meetings WHERE id = 'meeting-heron'").await;
    // The old folder is gone as well, so only the record knows
    std::fs::remove_dir_all(&lab.root).unwrap();
    let w = moves_to(&lab, &cloud).await;
    assert_eq!(w.deleted, 1, "{w:?}");
    assert!(!cloud.join(HERON_NOTE).exists());
    assert!(text_at(&cloud, &format!("_trash/{HER}/_deleted.json")).is_some());
}

#[tokio::test]
async fn a_title_given_here_to_the_phone_s_meeting_goes_along_unless_the_phone_s_is_later() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    let (note, sidecar) = phone_note(PHONE_NOTE, "Bench plans", 1, &["Green or blue?"]);
    put_phone(&lab, "", &note, &sidecar);
    lab.sync().await;
    let cloud = phone_copies(&lab);
    lab.exec(&format!("UPDATE meetings SET title = 'Benches, renamed here' WHERE sync_id = '{PHONE_NOTE}'")).await;
    lab.sync().await;
    // The phone, already in iCloud, moves another one of ours
    std::fs::create_dir_all(cloud.join("_filing")).unwrap();
    std::fs::write(cloud.join(format!("_filing/{HER}.json")), filing(HER, "Heron, renamed on the phone", None, "2026-12-01T09:00:00.000Z", PHONE)).unwrap();
    moves_to(&lab, &cloud).await;
    assert_eq!(lab.one::<String>(&format!("SELECT title FROM meetings WHERE sync_id = '{PHONE_NOTE}'")).await, "Benches, renamed here");
    let told: files::Filing = serde_json::from_str(&text_at(&cloud, &format!("_filing/{PHONE_NOTE}.json")).unwrap()).unwrap();
    assert_eq!((told.title.as_str(), told.updated_by.as_str()), ("Benches, renamed here", ME));
    assert_eq!(lab.one::<String>("SELECT title FROM meetings WHERE id = 'meeting-heron'").await, "Heron, renamed on the phone");
}

#[tokio::test]
async fn a_revision_never_goes_back_in_the_new_folder() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    lab.sync().await;
    let cloud = phone_copies(&lab);
    for n in 0..3 {
        lab.exec(&format!("UPDATE meetings SET title = 'Heron, draft {n}' WHERE id = 'meeting-heron'")).await;
        lab.sync().await;
    }
    let old = Note::parse(&lab.get(HERON_NOTE).unwrap()).unwrap();
    let w = moves_to(&lab, &cloud).await;
    assert!(w.verified && w.changed_in_vault == 0, "{w:?}");
    // The same version, byte for byte: another device copying the old folder later changes nothing
    assert_eq!(text_at(&cloud, HERON_NOTE), lab.get(HERON_NOTE));
    lab.exec("UPDATE meetings SET title = 'Heron, last' WHERE id = 'meeting-heron'").await;
    super::sync_folder(&lab.pool, &cloud.to_string_lossy(), true).await.unwrap();
    let new = Note::parse(&text_at(&cloud, HERON_NOTE).unwrap()).unwrap();
    assert_eq!((new.title.as_str(), new.rev), ("Heron, last", old.rev + 1));
}

#[tokio::test]
async fn a_library_from_a_newer_app_or_not_readable_yet_is_not_moved_to() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    lab.sync().await;
    let cloud = phone_copies(&lab);
    let sync = super::Sync::with_gate(lab.root.parent().unwrap().to_path_buf(), false, Box::new(|| crate::earlier_app::Presence::Closed));
    let folder = cloud.to_string_lossy().to_string();
    let marker = text_at(&cloud, "quire-format.json").unwrap();
    for bad in [marker.replace("\"min_reader\": 1", "\"min_reader\": 99"), String::new()] {
        assert_ne!(bad, marker);
        std::fs::write(cloud.join("quire-format.json"), bad).unwrap();
        let before = tree(&cloud);
        assert!(super::turn_on(&sync, &lab.pool, &lab.library_file, &folder, true).await.is_err());
        assert_eq!(tree(&cloud), before);
        assert_eq!(db::settings(&lab.pool).await.unwrap().folder, Some(lab.folder()));
    }
}

#[test]
fn the_iphone_s_library_in_icloud_is_offered_first() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let drive = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    let own = home.join(super::APP_FOLDER);
    let shared = drive.join("Chatterleaf");
    assert_eq!(super::suggested_in(home, false), None);
    std::fs::create_dir_all(&drive).unwrap();
    assert_eq!(super::suggested_in(home, false), Some(shared.clone()));
    // Made by the iPhone app, nothing in it: not offered
    std::fs::create_dir_all(&own).unwrap();
    assert_eq!(super::suggested_in(home, false), Some(shared.clone()));
    // Its meetings arrive before its marker
    std::fs::write(own.join("01KA0000000000000000000HER.md"), "x").unwrap();
    assert_eq!(super::suggested_in(home, false), Some(own.clone()));
    // A library already in the other folder goes first until the iPhone's is there
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join(write::MARKER), "{}").unwrap();
    assert_eq!(super::suggested_in(home, false), Some(shared.clone()));
    assert_eq!(super::unused_app_folder(home, Some(&shared.to_string_lossy())), None);
    std::fs::write(own.join(write::MARKER), "{}").unwrap();
    assert_eq!(super::suggested_in(home, false), Some(own.clone()));
    assert_eq!(super::unused_app_folder(home, Some(&shared.to_string_lossy())), Some(own.clone()));
    assert_eq!(super::unused_app_folder(home, Some(&own.to_string_lossy())), None);
    assert_eq!(super::unused_app_folder(home, None), None);
    // iCloud for Windows names its folders in its own way
    assert_eq!(super::suggested_in(home, true), None);
}

#[tokio::test]
async fn this_computer_never_starts_a_library_in_the_iphone_s_folder() {
    let lab = lab().await;
    // The usual temporary folder on a Mac is too long a path for a library
    let short = if cfg!(unix) { tempfile::tempdir_in("/tmp") } else { tempfile::tempdir() }.unwrap();
    let own = short.path().join(super::APP_FOLDER);
    std::fs::create_dir_all(&own).unwrap();
    let folder = own.to_string_lossy().to_string();
    let sync = super::Sync::with_gate(lab.root.parent().unwrap().to_path_buf(), false, Box::new(|| crate::earlier_app::Presence::Closed));
    let p = super::preview(&sync, &lab.pool, &folder).await.unwrap();
    assert!(!p.found && p.downloading, "{p:?}");
    assert_eq!(super::turn_on(&sync, &lab.pool, &lab.library_file, &folder, true).await.unwrap_err(), write::STILL_DOWNLOADING);
    assert!(super::disk::names(&own, "").is_empty());
}

#[tokio::test]
async fn changes_the_old_folder_was_never_told_go_along() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    let (note, sidecar) = phone_note(PHONE_NOTE, "Bench plans", 1, &["Green or blue?"]);
    put_phone(&lab, "", &note, &sidecar);
    lab.sync().await;
    lab.sync().await;
    let cloud = phone_copies(&lab);
    // Renamed and a folder deleted here, then no more runs (a recording, or sync turned off)
    lab.exec(&format!("UPDATE meetings SET title = 'Benches, renamed here' WHERE sync_id = '{PHONE_NOTE}'")).await;
    lab.exec("UPDATE meetings SET folder_id = NULL WHERE folder_id = 'folder-garden-club'").await;
    lab.exec("DELETE FROM folders WHERE id = 'folder-garden-club'").await;
    // Meanwhile the phone files it in a folder
    std::fs::create_dir_all(cloud.join("_filing")).unwrap();
    std::fs::write(cloud.join(format!("_filing/{PHONE_NOTE}.json")), filing(PHONE_NOTE, "Bench plans", Some("01KA0000000000000000000PND"), "2026-12-01T09:00:00.000Z", PHONE)).unwrap();
    std::fs::remove_dir_all(&lab.root).unwrap();
    moves_to(&lab, &cloud).await;
    let place: (String, Option<String>) = sqlx::query_as("SELECT title, folder_id FROM meetings WHERE sync_id = ?").bind(PHONE_NOTE).fetch_one(&lab.pool).await.unwrap();
    assert_eq!(place, ("Benches, renamed here".to_string(), Some(sample::POND.to_string())), "each side's change is kept");
    assert_eq!(lab.one::<i64>("SELECT COUNT(*) FROM folders WHERE name = 'Garden Club'").await, 0);
    assert!(!cloud.join("Garden Club/_folder.json").exists());
}

#[tokio::test]
async fn nothing_changes_over_while_files_are_still_arriving() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    lab.sync().await;
    let cloud = phone_copies(&lab);
    let sync = super::Sync::with_gate(lab.root.parent().unwrap().to_path_buf(), false, Box::new(|| crate::earlier_app::Presence::Closed));
    let stub = cloud.join(format!(".{HER}.md.icloud"));
    std::fs::write(&stub, "x").unwrap();
    let before = tree(&cloud);
    let folder = cloud.to_string_lossy().to_string();
    let said = super::turn_on(&sync, &lab.pool, &lab.library_file, &folder, false).await.unwrap_err();
    assert_eq!(said, super::carry::STILL_ARRIVING);
    assert_eq!(tree(&cloud), before);
    assert_eq!(db::settings(&lab.pool).await.unwrap().folder, Some(lab.folder()));
    std::fs::remove_file(stub).unwrap();
    super::turn_on(&sync, &lab.pool, &lab.library_file, &folder, false).await.unwrap();
}

#[tokio::test]
async fn a_deleted_meeting_that_arrives_late_goes_to_trash_even_by_way_of_a_new_library() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    lab.sync().await;
    let cloud = phone_copies(&lab);
    let late = std::fs::read(cloud.join(HERON_NOTE)).unwrap();
    std::fs::remove_file(cloud.join(HERON_NOTE)).unwrap();
    lab.exec("DELETE FROM meetings WHERE id = 'meeting-heron'").await;
    lab.sync().await;
    // First a new library of its own, then the phone's
    let between = lab.root.parent().unwrap().join("Between").to_string_lossy().to_string();
    let sync = super::Sync::with_gate(lab.root.parent().unwrap().to_path_buf(), false, Box::new(|| crate::earlier_app::Presence::Closed));
    super::turn_on(&sync, &lab.pool, &lab.library_file, &between, true).await.unwrap();
    super::sync_folder(&lab.pool, &between, true).await.unwrap();
    moves_to(&lab, &cloud).await;
    std::fs::write(cloud.join(HERON_NOTE), late).unwrap();
    let p = super::preview(&sync, &lab.pool, &cloud.to_string_lossy()).await.unwrap();
    assert_eq!(p.to_add, 0, "a meeting deleted here is not one to add");
    let (_, w) = super::sync_folder(&lab.pool, &cloud.to_string_lossy(), true).await.unwrap();
    assert_eq!(w.deleted, 1, "{w:?}");
    assert!(!cloud.join(HERON_NOTE).exists());
}

#[tokio::test]
async fn an_older_copy_of_another_device_s_meeting_does_not_replace_the_later_one() {
    let lab = lab().await;
    db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
    let (note, sidecar) = phone_note(PHONE_NOTE, "Bench plans", 1, &["Green or blue?"]);
    put_phone(&lab, "", &note, &sidecar);
    lab.sync().await;
    let cloud = phone_copies(&lab);
    let (note, sidecar) = phone_note(PHONE_NOTE, "Bench plans", 3, &["Green or blue?", "Blue."]);
    put_phone(&lab, "", &note, &sidecar);
    lab.sync().await;
    let lines = format!("SELECT COUNT(*) FROM transcripts WHERE meeting_id = (SELECT id FROM meetings WHERE sync_id = '{PHONE_NOTE}')");
    assert_eq!(lab.one::<i64>(&lines).await, 2);
    moves_to(&lab, &cloud).await;
    assert_eq!(lab.one::<i64>(&lines).await, 2, "the later version stays");
}

#[tokio::test]
async fn a_move_here_and_a_rename_on_the_phone_are_both_kept() {
    for told in [true, false] {
        let lab = lab().await;
        db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
        let (note, sidecar) = phone_note(PHONE_NOTE, "Bench plans", 1, &["Green or blue?"]);
        put_phone(&lab, "", &note, &sidecar);
        lab.sync().await;
        let cloud = phone_copies(&lab);
        lab.exec(&format!("UPDATE meetings SET folder_id = 'folder-pond-watch' WHERE sync_id = '{PHONE_NOTE}'")).await;
        if told {
            lab.sync().await;
        }
        // The phone renames its own meeting: with no filing file, only its note says so
        let renamed = Note { title: "Benches, renamed on the phone".into(), rev: 2, ..note };
        std::fs::write(cloud.join(format!("{PHONE_NOTE}.md")), renamed.render()).unwrap();
        moves_to(&lab, &cloud).await;
        let place: (String, Option<String>) = sqlx::query_as("SELECT title, folder_id FROM meetings WHERE sync_id = ?").bind(PHONE_NOTE).fetch_one(&lab.pool).await.unwrap();
        assert_eq!(place, ("Benches, renamed on the phone".to_string(), Some(sample::POND.to_string())), "told: {told}");
        let file: files::Filing = serde_json::from_str(&text_at(&cloud, &format!("_filing/{PHONE_NOTE}.json")).unwrap()).unwrap();
        assert_eq!((file.title.as_str(), file.folder.as_deref()), ("Benches, renamed on the phone", Some("01KA0000000000000000000PND")));
    }
}

#[tokio::test]
async fn a_meeting_stays_in_a_folder_made_new_or_made_again() {
    for again in [true, false] {
        let lab = lab().await;
        db::turn_on(&lab.pool, &lab.folder(), &Default::default()).await.unwrap();
        let (note, sidecar) = phone_note(PHONE_NOTE, "Bench plans", 1, &["Green or blue?"]);
        put_phone(&lab, "", &note, &sidecar);
        lab.sync().await;
        let cloud = phone_copies(&lab);
        let name = if again { "Garden Club" } else { "Benches" };
        if again {
            lab.exec("UPDATE meetings SET folder_id = NULL WHERE folder_id = 'folder-garden-club'").await;
            lab.exec("DELETE FROM folders WHERE id = 'folder-garden-club'").await;
            lab.sync().await;
            lab.sync().await;
        }
        lab.exec(&format!("INSERT INTO folders (id, name, created_at, updated_at) VALUES ('folder-new', '{name}', '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z')")).await;
        lab.exec(&format!("UPDATE meetings SET folder_id = 'folder-new' WHERE sync_id = '{PHONE_NOTE}'")).await;
        if again {
            lab.sync().await;
        }
        moves_to(&lab, &cloud).await;
        super::sync_folder(&lab.pool, &cloud.to_string_lossy(), true).await.unwrap();
        assert_eq!(lab.one::<Option<String>>(&format!("SELECT folder_id FROM meetings WHERE sync_id = '{PHONE_NOTE}'")).await.as_deref(), Some("folder-new"), "again: {again}");
        assert_eq!(lab.one::<i64>(&format!("SELECT COUNT(*) FROM folders WHERE name LIKE '{name}%'")).await, 1);
    }
}

#[tokio::test]
async fn things_that_are_no_library_files_never_hold_a_change_over() {
    let lab = lab().await;
    lab.sync().await;
    let cloud = phone_copies(&lab);
    std::fs::create_dir(cloud.join("Notes.md")).unwrap();
    std::fs::write(cloud.join(".photo.png.icloud"), "x").unwrap();
    std::fs::write(cloud.join(".01KA0000000000000000000HER.9bab4d87.transcript.json.icloud"), "x").unwrap();
    assert_eq!(super::carry::ready(&cloud).await, Ok(()));
}
