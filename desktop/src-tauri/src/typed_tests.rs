use super::*;
use crate::recording::db::tests::raw;
use crate::sample::{PLANTING, POND_MEETING};

async fn library() -> (tempfile::TempDir, std::path::PathBuf, Library) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(crate::data_dir::DATABASE_FILE);
    crate::sample::create(&path).await.unwrap();
    let library = Library::open(&path).await.unwrap();
    (dir, path, library)
}

fn told(markdown: &str) -> Vec<(Vec<String>, String, Option<String>, bool)> {
    noted(markdown, |n| n == "mary ann").into_iter().map(|t| (t.owners, t.task, t.due, t.done)).collect()
}

#[test]
fn a_boxed_line_is_a_promise_with_or_without_a_name_a_mark_or_a_day() {
    let of = |who: &[&str], task: &str, due: Option<&str>, done| (who.iter().map(|w| w.to_string()).collect::<Vec<_>>(), task.to_string(), due.map(str::to_string), done);
    assert_eq!(told("[ ] me: send Priya the budget by Fri"), [of(&["me"], "send Priya the budget", Some("Fri"), false)]);
    assert_eq!(told("- [ ] Lou: chase the hall contract"), [of(&["Lou"], "chase the hall contract", None, false)]);
    assert_eq!(told("- [x] **Dana Reed**: order tea (due 14 January)"), [of(&["Dana Reed"], "order tea", Some("14 January"), true)]);
    assert_eq!(told("[] Lou and me: paint the gate by end of March."), [of(&["Lou", "me"], "paint the gate", Some("end of March"), false)]);
    assert_eq!(told("  * [ ] mary ann: call back"), [of(&["mary ann"], "call back", None, false)]);
    // No name, or words before the colon that are none
    assert_eq!(told("[ ] book the room"), [of(&[], "book the room", None, false)]);
    assert_eq!(told("[ ] book the room: the big one"), [of(&[], "book the room: the big one", None, false)]);
    // Somebody or somewhere is not a day
    assert_eq!(told("[ ] me: get it checked by Sam"), [of(&["me"], "get it checked by Sam", None, false)]);
    assert!(told("Lou will chase it\n[image 3f2a9c1b]\n[ ]\n- [ ] Lou:\n[link](x)").is_empty());
}

#[test]
fn decisions_are_read_and_the_opening_leaves_them_out() {
    let notes = "# Budget\n- Decision: visit on 14 January\nDecided: two benches\n[ ] me: write it up\nRain expected\nThe decision was hard\nDecision:\n[image 1]";
    assert_eq!(noted_decisions(notes), ["visit on 14 January", "two benches"]);
    assert_eq!(opening(notes, 5), ["Budget", "Rain expected", "The decision was hard", "Decision:"]);
    assert_eq!(opening(notes, 1), ["Budget"]);
}

#[tokio::test]
async fn someone_there_without_a_recording_is_met_once_and_can_be_taken_back() {
    let (_dir, _path, library) = library().await;
    library.save_notes(PLANTING, "Decision: plant in April\n[ ] Ada Finch: buy seed by Friday\n[ ] me: clear the bed\nFrost is late", None).await.unwrap();
    let there = library.attendee_add(PLANTING, " Ada  Finch ").await.unwrap();
    assert_eq!(library.attendee_add(PLANTING, "ada finch").await.unwrap(), there, "added once");
    let ada = there.iter().find(|s| s.name.as_deref() == Some("Ada Finch")).unwrap().clone();
    assert_eq!((ada.lines, ada.voice), (0, false));

    let before = library.before_meeting(&[ada.person_id.clone().unwrap()]).await.unwrap();
    assert_eq!(before.times, 1);
    assert_eq!(before.earlier[0].decisions, ["plant in April"]);
    assert_eq!(before.earlier[0].notes, ["Frost is late"]);
    assert_eq!((before.theirs[0].task.as_str(), before.theirs[0].due.as_deref()), ("buy seed", Some("Friday")));
    assert_eq!(before.yours[0].task, "clear the bed", "the person's own side needs nobody marked");

    assert!(library.attendee_add(PLANTING, "  ").await.is_err());
    let lou = there.iter().find(|s| s.lines > 0).map(|s| s.key.clone());
    if let Some(key) = lou {
        assert!(library.attendee_remove(PLANTING, &key).await.is_err(), "someone who spoke stays");
    }
    assert!(!library.attendee_remove(PLANTING, &ada.key).await.unwrap().iter().any(|s| s.key == ada.key));
}

#[tokio::test]
async fn a_tick_changes_the_box_in_the_note_and_nothing_else() {
    let (_dir, _path, library) = library().await;
    let notes = "Hello\n- [ ] Lou: one\n- [ ] Lou: two\n[ ] me: three";
    library.save_notes(PLANTING, notes, None).await.unwrap();
    library.note_tick(PLANTING, "- [ ] Lou: two", true).await.unwrap();
    assert_eq!(library.notes(PLANTING).await.unwrap().markdown, notes.replace("[ ] Lou: two", "[x] Lou: two"));
    let all = library.promises().await.unwrap().promises;
    let here: Vec<_> = all.iter().filter(|p| p.meeting.id == PLANTING).map(|p| (p.task.as_str(), p.done)).collect();
    assert_eq!(here, [("one", false), ("two", true), ("three", false)]);
    // Taken back with the line as it was first read
    library.note_tick(PLANTING, "- [ ] Lou: two", false).await.unwrap();
    assert_eq!(library.notes(PLANTING).await.unwrap().markdown, notes);
    library.note_tick(PLANTING, "[ ] me: three", true).await.unwrap();
    assert!(library.notes(PLANTING).await.unwrap().markdown.ends_with("\n[x] me: three"));
    assert!(library.note_tick(PLANTING, "- [ ] Lou: gone", true).await.is_err());
}

#[tokio::test]
async fn a_summary_that_repeats_a_note_does_not_double_it() {
    let (_dir, path, library) = library().await;
    sqlx::query("UPDATE meeting_user_notes SET body_markdown = '[ ] Sam: research and order two benches' WHERE meeting_id = ?").bind(POND_MEETING).execute(&raw(&path).await).await.unwrap();
    let all = library.promises().await.unwrap().promises;
    let benches: Vec<_> = all.iter().filter(|p| p.task.to_lowercase().contains("two benches")).collect();
    assert_eq!(benches.len(), 1);
    assert!(benches[0].line.is_some());
}

#[tokio::test]
async fn an_action_in_other_words_is_kept_and_never_lost_without_a_word() {
    let (_dir, path, library) = library().await;
    let summary = "## Action Items\n- Sam to write the plan by Friday\n- Lou will test the forms.\n- Need to book a room\n- **Unassigned**: order tea\n- None noted.";
    sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result) VALUES (?, 'completed', '2026-11-12T11:00:00Z', '2026-11-12T11:00:00Z', ?)")
        .bind(PLANTING)
        .bind(serde_json::json!({ "markdown": summary }).to_string())
        .execute(&raw(&path).await)
        .await
        .unwrap();
    let all = library.promises().await.unwrap().promises;
    let here: Vec<_> = all.iter().filter(|p| p.meeting.id == PLANTING).map(|p| (p.by.first().map(|b| b.name.as_str()), p.task.as_str(), p.due.as_deref())).collect();
    assert_eq!(here, [(Some("Sam"), "write the plan", Some("Friday")), (Some("Lou"), "test the forms.", None), (None, "Need to book a room", None), (None, "order tea", None)]);
}

#[tokio::test]
async fn detection_and_naming_keep_who_was_said_to_be_there() {
    let (_dir, path, library) = library().await;
    library.attendee_add(POND_MEETING, "Ada Finch").await.unwrap();
    let lines: Vec<(String,)> = sqlx::query_as("SELECT id FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time").bind(POND_MEETING).fetch_all(&raw(&path).await).await.unwrap();
    let heard: Vec<(String, crate::who_spoke::apply::Said)> = lines.iter().map(|(id,)| (id.clone(), crate::who_spoke::apply::Said::Whole(Some(0)))).collect();
    library.speakers_detected(POND_MEETING, &heard, &[None]).await.unwrap();
    let now = library.speakers(POND_MEETING).await.unwrap();
    let ada: Vec<_> = now.iter().filter(|s| s.name.as_deref() == Some("Ada Finch")).collect();
    assert_eq!((ada.len(), ada[0].lines), (1, 0), "{now:?}");
    // The voice turns out to be Ada's
    let spoke = now.iter().find(|s| s.lines > 0).unwrap().key.clone();
    library.name_speaker(POND_MEETING, &spoke, Some("Ada Finch")).await.unwrap();
    let ada: Vec<_> = library.speakers(POND_MEETING).await.unwrap().into_iter().filter(|s| s.name.as_deref() == Some("Ada Finch")).collect();
    assert_eq!((ada.len(), ada[0].key.as_str()), (1, spoke.as_str()));
}
