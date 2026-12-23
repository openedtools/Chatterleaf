use super::*;
use crate::promises::Promise;
use crate::recording::db::tests::raw;
use crate::sample::{PLANTING, POND_MEETING};

async fn library() -> (tempfile::TempDir, std::path::PathBuf, Library) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(crate::data_dir::DATABASE_FILE);
    crate::sample::create(&path).await.unwrap();
    let library = Library::open(&path).await.unwrap();
    (dir, path, library)
}

/// Whose ("" for the person's own, "?" when unsure), the task, its day, and whether it is done
fn told(markdown: &str) -> Vec<(String, String, Option<String>, bool)> {
    let whose = |w: Whose| match w {
        Whose::Mine => String::new(),
        Whose::Unsure => "?".into(),
        Whose::Theirs(who) => who.join("+"),
    };
    noted(markdown, |n| ["lou", "sam", "mary ann", "dana reed", "finch, ada"].contains(&n.to_lowercase().as_str())).into_iter().map(|t| (whose(t.whose), t.task, t.due, t.done)).collect()
}

#[test]
fn a_boxed_line_is_a_promise_with_or_without_a_name_a_mark_or_a_day() {
    let of = |who: &str, task: &str, due: Option<&str>, done| vec![(who.to_string(), task.to_string(), due.map(str::to_string), done)];
    assert_eq!(told("[ ] me: send Priya the budget by Fri"), of("", "send Priya the budget", Some("Fri"), false));
    assert_eq!(told("- [ ] Lou: chase the hall contract"), of("Lou", "chase the hall contract", None, false));
    assert_eq!(told("- [x] **Dana Reed**: order tea (due 14 January)"), of("Dana Reed", "order tea", Some("14 January"), true));
    assert_eq!(told("[] Lou and me: paint the gate by end of March."), of("Lou+me", "paint the gate", Some("end of March"), false));
    assert_eq!(told("  * [ ] mary ann: call back"), of("mary ann", "call back", None, false));
    assert_eq!(told("[ ] Finch, Ada: buy seed"), of("Finch, Ada", "buy seed", None, false));
    // As the editor's text escapes it, with a link as its words
    assert_eq!(told("- \\[ \\] me: send budget\\_2026.xlsx and [the plan](https://example.com/a)"), of("", "send budget_2026.xlsx and the plan", None, false));
    assert!(told("Lou will chase it\n[image 3f2a9c1b]\n[ ]\n- [ ] Lou:\n[link](x)\n[x](https://example.com)").is_empty());
}

#[test]
fn nobody_is_guessed_from_words_that_only_look_like_a_name() {
    for own in ["book the room", "book the room: the big one", "URGENT: call the bank", "Friday: call the bank", "\u{c608}\u{c0b0} \u{bcf4}\u{b0b4}\u{ae30}: now", "call Sam at 10:30"] {
        assert_eq!(told(&format!("[ ] {own}")), [(String::new(), own.to_string(), None, false)], "{own}");
    }
    for unsure in ["\u{c9c0}\u{bbfc}: book it", "Budget: send it to Lou", "Robin: bring tea"] {
        assert_eq!(told(&format!("[ ] {unsure}")), [("?".to_string(), unsure.to_string(), None, false)], "{unsure}");
    }
}

#[test]
fn by_someone_or_some_amount_is_no_day() {
    for whole in ["get it checked by Sam", "get it signed by Mary", "get it approved by Marcus", "get it approved by Jan", "have it read by May", "cut costs by 10%", "expand by 3 markets", "drop by the end"] {
        assert_eq!(by_when(whole), (whole.to_string(), None));
    }
    for day in ["Friday", "Friday morning", "next Tuesday", "14 January", "Jan 14th", "3 May 2027", "end of the week", "March", "2026-12-09", "5pm", "Mon 14 Dec"] {
        assert_eq!(by_when(&format!("send it by {day}.")), ("send it".to_string(), Some(day.to_string())), "{day}");
    }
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

async fn stored(path: &std::path::Path) -> String {
    sqlx::query_scalar("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?").bind(PLANTING).fetch_one(&raw(path).await).await.unwrap()
}

async fn here(library: &Library) -> Vec<Promise> {
    library.promises().await.unwrap().promises.into_iter().filter(|p| p.meeting.id == PLANTING).collect()
}

#[tokio::test]
async fn a_tick_changes_that_box_and_nothing_else_however_the_line_is_written() {
    let (_dir, path, library) = library().await;
    let notes = "see budget_2026 *now*\n- [ ] me: send budget_2026.xlsx\n* [ ] Lou: star\n+ [ ] me: plus\n- [] me: empty\n  - [ ] me: under\n[ ] me: read [the plan](https://example.com/a)\n- [ ] me: read [draft] two\n- [ ] **Lou**: a * b\n[ ] me: _soft_ words";
    library.save_notes(PLANTING, notes, None).await.unwrap();
    let all = here(&library).await;
    assert_eq!(all.len(), 9);
    let mut want = notes.to_string();
    for p in &all {
        library.note_tick(PLANTING, p.line.as_deref().unwrap(), p.nth, true).await.unwrap();
        // One more box is ticked, and every other character is as it was typed
        let first = want.find("[ ]").into_iter().chain(want.find("[] ")).min().unwrap();
        let long = if want[first..].starts_with("[ ]") { 3 } else { 2 };
        want.replace_range(first..first + long, "[x]");
        assert_eq!(stored(&path).await, want);
    }
    let after = here(&library).await;
    assert_eq!(after.len(), 9);
    assert!(after.iter().all(|p| p.done));
    // The editor's document agrees, and is still one it can edit
    let editor = library.notes(PLANTING).await.unwrap();
    assert!(editor.editable, "{:?}", editor.reason);
    assert_eq!(noted(&editor.markdown, |_| true).iter().filter(|n| n.done).count(), 9);
    library.note_tick(PLANTING, all[0].line.as_deref().unwrap(), 0, false).await.unwrap();
    assert!(!here(&library).await[0].done);
    assert!(library.note_tick(PLANTING, "gone", 0, true).await.is_err());
}

#[tokio::test]
async fn of_two_lines_alike_the_one_ticked_is_ticked() {
    let (_dir, path, library) = library().await;
    library.save_notes(PLANTING, "Monday\n- [ ] me: chase\nTuesday\n- [ ] me: chase", None).await.unwrap();
    let p = here(&library).await[1].clone();
    assert_eq!(p.nth, 1);
    library.note_tick(PLANTING, p.line.as_deref().unwrap(), p.nth, true).await.unwrap();
    assert_eq!(stored(&path).await, "Monday\n- [ ] me: chase\nTuesday\n- [x] me: chase");
}

#[tokio::test]
async fn an_editor_open_since_before_a_tick_keeps_the_tick_and_one_line() {
    let (_dir, _path, library) = library().await;
    let base = library.save_notes(PLANTING, "- [ ] me: call\nrain", None).await.unwrap().markdown;
    library.note_tick(PLANTING, "me: call", 0, true).await.unwrap();
    let kept = library.save_notes(PLANTING, "- [ ] me: call\nrain today", Some(&base)).await.unwrap();
    assert_eq!(kept.markdown, "- [x] me: call\nrain today");
}

#[tokio::test]
async fn a_box_before_a_link_from_the_earlier_app_is_still_edited_here() {
    let props = serde_json::json!({ "textColor": "default", "backgroundColor": "default", "textAlignment": "left" });
    let blocks = serde_json::json!([{ "id": "a", "type": "paragraph", "props": props, "children": [],
        "content": [{ "type": "text", "text": "[ ] read ", "styles": {} }, { "type": "link", "href": "https://example.com/a", "content": [{ "type": "text", "text": "the plan", "styles": {} }] }] }]);
    let notes = crate::notes::read_notes(Some(&blocks.to_string()), Some("x"));
    assert!(notes.editable);
    assert_eq!(notes.markdown, "[ ] read [the plan](https://example.com/a)");
}

#[tokio::test]
async fn another_device_s_note_says_its_tick_stays_here() {
    let (_dir, path, library) = library().await;
    library.save_notes(PLANTING, "- [ ] me: from the phone", None).await.unwrap();
    sqlx::query("UPDATE meetings SET origin_device = 'device-b' WHERE id = ?").bind(PLANTING).execute(&raw(&path).await).await.unwrap();
    assert!(here(&library).await[0].fixed);
    assert!(library.note_tick(PLANTING, "me: from the phone", 0, true).await.is_err());
}

#[tokio::test]
async fn the_same_words_from_somebody_else_are_another_promise_and_me_is_the_person() {
    let (_dir, path, library) = library().await;
    library.save_notes(PLANTING, "[ ] Lou: review the draft\n[ ] me: send the budget", None).await.unwrap();
    let summary = "## Action Items\n- **Sam**: Review the draft (due Friday)\n- **Lou**: Review the draft\n- **Me**: Send the budget to Sam\n- **Lou and Sam**: Send the budget\n- None of the benches fit, so order new ones\n- No action items were identified.\n- None identified.";
    sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result) VALUES (?, 'completed', '2026-11-12T11:00:00Z', '2026-11-12T11:00:00Z', ?)")
        .bind(PLANTING)
        .bind(serde_json::json!({ "markdown": summary }).to_string())
        .execute(&raw(&path).await)
        .await
        .unwrap();
    let all: Vec<_> = here(&library).await.into_iter().map(|p| (p.by.first().map(|b| b.name.clone()).unwrap_or_default(), p.task)).collect();
    let is = |who: &str, task: &str| (who.to_string(), task.to_string());
    assert_eq!(all, [is("Lou", "review the draft"), is("You", "send the budget"), is("Sam", "Review the draft"), is("You", "Send the budget to Sam"), is("Lou", "Send the budget"), is("", "None of the benches fit, so order new ones")]);
}

#[tokio::test]
async fn someone_removed_leaves_no_empty_place_behind() {
    let (_dir, _path, library) = library().await;
    let before = library.speakers(PLANTING).await.unwrap();
    let there = library.attendee_add(PLANTING, "Ada Finch").await.unwrap();
    let ada = there.iter().find(|s| s.name.as_deref() == Some("Ada Finch")).unwrap().person_id.clone().unwrap();
    library.person_remove(&ada).await.unwrap();
    assert_eq!(library.speakers(PLANTING).await.unwrap(), before);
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

#[test]
fn how_notes_begin_tells_unnamed_meetings_apart() {
    assert_eq!(first_words("\n[image 3f2a9c1b]\n- [ ] me: send budget\\_2026").as_deref(), Some("me: send budget_2026"));
    assert_eq!(first_words("## Sports day").as_deref(), Some("Sports day"));
    assert_eq!(first_words(" \n---"), None);
    assert_eq!(first_words(&"\u{e9}".repeat(70)).unwrap().chars().count(), 61);
}

#[tokio::test]
async fn the_list_carries_how_notes_begin() {
    let (_dir, _path, library) = library().await;
    library.save_notes(PLANTING, "Frost is late\nmore", None).await.unwrap();
    let row = library.listing().await.unwrap().meetings.into_iter().find(|m| m.id == PLANTING).unwrap();
    assert_eq!(row.opening.as_deref(), Some("Frost is late"));
}

#[tokio::test]
async fn an_editor_open_since_before_a_tick_puts_it_on_the_right_line() {
    for (old, typed, want) in [
        ("Mon\n- [ ] me: chase\nTue\n- [ ] me: chase", "Mon\n- [ ] me: chase\nTue\n- [ ] me: chase\nmore", "Mon\n- [ ] me: chase\nTue\n- [x] me: chase\nmore"),
        ("- [x] me: chase\nTue\n- [ ] me: chase", "- [x] me: chase\nTue\n- [ ] me: chase\nmore", "- [x] me: chase\nTue\n- [x] me: chase\nmore"),
        // Reworded here meanwhile: the old wording does not come back
        ("- [ ] me: chase\n- [ ] me: chase", "- [ ] me: chase\n- [ ] me: call the bank", "- [x] me: chase\n- [ ] me: call the bank"),
    ] {
        let (_dir, _path, library) = library().await;
        let base = library.save_notes(PLANTING, old, None).await.unwrap().markdown;
        library.note_tick(PLANTING, "me: chase", 1, true).await.unwrap();
        assert_eq!(library.save_notes(PLANTING, typed, Some(&base)).await.unwrap().markdown, want);
    }
}

#[tokio::test]
async fn an_older_paragraph_with_a_plus_is_ticked_where_its_text_says() {
    let (_dir, path, library) = library().await;
    library.save_notes(PLANTING, "x", None).await.unwrap();
    let block = |text: &str| serde_json::json!({ "id": text, "type": "paragraph", "props": { "textColor": "default", "backgroundColor": "default", "textAlignment": "left" }, "children": [], "content": [{ "type": "text", "text": text, "styles": {} }] });
    let blocks = serde_json::json!([block("+ [ ] me: call"), block("[ ] me: call")]).to_string();
    sqlx::query("UPDATE meeting_user_notes SET body_blocks = ?, body_markdown = '+ [ ] me: call\n[ ] me: call' WHERE meeting_id = ?").bind(blocks).bind(PLANTING).execute(&raw(&path).await).await.unwrap();
    library.note_tick(PLANTING, "me: call", 0, true).await.unwrap();
    assert_eq!(stored(&path).await, "+ [x] me: call\n[ ] me: call");
    assert_eq!(library.notes(PLANTING).await.unwrap().markdown, "\\+ [x] me: call\n[ ] me: call".replace("\\+ [x]", "\\+ \\[x\\]"));
}

#[tokio::test]
async fn words_with_a_backslash_are_found_in_notes() {
    let (_dir, _path, library) = library().await;
    library.save_notes(PLANTING, "kept in C:\\\\forms\nsee budget_2026", None).await.unwrap();
    for q in ["budget_2026", "forms"] {
        assert!(library.search_meetings(q).await.unwrap().iter().any(|f| f.in_notes), "{q}");
    }
}
