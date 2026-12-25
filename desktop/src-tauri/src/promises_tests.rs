use super::*;
use crate::recording::db::tests::raw;
use crate::sample::{BEING_DELETED, PLANTING, POND_MEETING};

struct Lab {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
    library: Library,
}

async fn lab() -> Lab {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(crate::data_dir::DATABASE_FILE);
    crate::sample::create(&path).await.unwrap();
    let library = Library::open(&path).await.unwrap();
    Lab { _dir: dir, path, library }
}

impl Lab {
    async fn sql(&self, sql: &str) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string())).execute(&raw(&self.path).await).await.unwrap();
    }

    async fn note(&self, meeting: &str, markdown: &str) {
        self.library.save_notes(meeting, markdown, None).await.unwrap();
    }

    async fn summary(&self, meeting: &str, markdown: &str) {
        sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result) VALUES (?, 'completed', '2026-11-12T11:00:00Z', '2026-11-12T11:00:00Z', ?)")
            .bind(meeting)
            .bind(serde_json::json!({ "markdown": markdown }).to_string())
            .execute(&raw(&self.path).await)
            .await
            .unwrap();
    }
}

fn who(p: &Promise) -> Vec<(&str, bool)> {
    p.by.iter().map(|b| (b.name.as_str(), b.id.is_some())).collect()
}

#[tokio::test]
async fn promises_come_from_every_summary_newest_meeting_first() {
    let lab = lab().await;
    lab.summary(PLANTING, "## Action items\n\n| Owner | Task | Due |\n|---|---|---|\n| Lou, the treasurer | Buy compost [5:00] | February |").await;
    lab.summary(BEING_DELETED, "## Action items\n\n- **Lou**: Never shown").await;
    let all = lab.library.promises().await.unwrap();
    assert_eq!(all.me, None);
    let told: Vec<_> = all.promises.iter().map(|p| (p.meeting.id.as_str(), p.task.as_str())).collect();
    assert_eq!(
        told,
        [
            (POND_MEETING, "Research and order two benches."),
            (POND_MEETING, "Arrange the tap repair by the gate."),
            (POND_MEETING, "Organise the seed swap for 8 March."),
            (PLANTING, "Buy compost"),
        ]
    );
    let compost = &all.promises[3];
    assert_eq!(who(compost), [("Lou", true), ("the treasurer", false)], "someone nobody matches keeps the summary's word");
    assert_eq!((compost.due.as_deref(), compost.at), (Some("February"), Some(300.0)));
}

#[tokio::test]
async fn before_a_meeting_both_sides_and_the_last_time_are_told() {
    let lab = lab().await;
    lab.sql("UPDATE people SET is_me = 1 WHERE id = 'person-lou'").await;
    lab.summary(PLANTING, "## Action items\n\n- **Lou**: Buy compost").await;
    lab.sql(&format!("INSERT INTO meeting_topics (meeting_id, topic, source, created_at) VALUES ('{POND_MEETING}', 'Seed swap', 'model', '2026-11-12T11:00:00Z'), ('{PLANTING}', 'Tomatoes', 'model', '2026-11-12T11:00:00Z')")).await;
    // Yourself and somebody gone are left out
    let b = lab.library.before_meeting(&["person-sam".into(), "person-lou".into(), "person-gone".into(), "person-sam".into()]).await.unwrap();
    assert_eq!(b.people.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Sam"]);
    assert_eq!(b.me.unwrap().name, "Lou");
    assert_eq!(b.times, 1);
    assert_eq!(b.earlier[0].meeting.id, POND_MEETING);
    assert_eq!(b.earlier[0].decisions, ["Buy two benches for the pond.", "Fix the water tap by the gate.", "Seed swap on the second Saturday of March."]);
    assert_eq!(b.theirs.iter().map(|p| p.task.as_str()).collect::<Vec<_>>(), ["Research and order two benches."]);
    // Sam was not at the planting plan, so the compost is none of this
    assert_eq!(b.yours.iter().map(|p| p.task.as_str()).collect::<Vec<_>>(), ["Organise the seed swap for 8 March."]);
    assert_eq!(b.topics, [TalksAbout { topic: "Seed swap".into(), meetings: 1 }]);
}

#[tokio::test]
async fn with_nobody_asked_nothing_is_told_and_two_people_count_only_when_both_were_there() {
    let lab = lab().await;
    let none = lab.library.before_meeting(&[]).await.unwrap();
    assert!(none.earlier.is_empty() && none.theirs.is_empty() && none.yours.is_empty() && none.topics.is_empty());
    assert_eq!(none.times, 0);
    lab.sql("INSERT INTO people (id, name, created_at, updated_at) VALUES ('person-ada', 'Ada Finch', '2026-01-02T09:00:00Z', '2026-01-02T09:00:00Z')").await;
    let b = lab.library.before_meeting(&["person-sam".into(), "person-ada".into()]).await.unwrap();
    assert_eq!((b.people.len(), b.times), (2, 0));
    assert_eq!(b.theirs.len(), 1, "what Sam took on still stands");
}

/// Whose each typed promise is, by task
async fn typed_by(lab: &Lab) -> Vec<(String, Vec<(String, bool)>)> {
    let all = lab.library.promises().await.unwrap();
    all.promises.into_iter().filter(|p| p.line.is_some()).map(|p| (p.task, p.by.into_iter().map(|b| (b.name, b.id.is_some())).collect())).collect()
}

fn known(name: &str) -> Vec<(String, bool)> {
    vec![(name.to_string(), true)]
}

#[tokio::test]
async fn a_promise_follows_its_person_through_new_names() {
    let lab = lab().await;
    lab.note(PLANTING, "- [ ] Sam: order the seeds").await;
    assert_eq!(typed_by(&lab).await, [("order the seeds".to_string(), known("Sam"))]);
    lab.library.person_rename("person-sam", "Ada Finch").await.unwrap();
    lab.library.person_rename("person-sam", "Ada Marsh").await.unwrap();
    assert_eq!(typed_by(&lab).await, [("order the seeds".to_string(), known("Ada Marsh"))]);
    let b = lab.library.before_meeting(&["person-sam".into()]).await.unwrap();
    assert!(b.theirs.iter().any(|p| p.task == "order the seeds"), "Before you meet has it too");
}

#[tokio::test]
async fn a_promise_follows_its_person_when_two_become_one() {
    let lab = lab().await;
    lab.note(PLANTING, "- [ ] Sam: order the seeds\n- [ ] Samuel: fix the tap").await;
    lab.library.person_rename("person-sam", "Samuel").await.unwrap();
    lab.library.people_merge("person-sam", "person-lou").await.unwrap();
    assert_eq!(typed_by(&lab).await, [("order the seeds".to_string(), known("Lou")), ("fix the tap".to_string(), known("Lou"))]);
}

#[tokio::test]
async fn an_earlier_name_never_guesses_between_two_people() {
    let lab = lab().await;
    lab.note(PLANTING, "- [ ] Sam: order the seeds").await;
    lab.library.person_rename("person-sam", "Ada Finch").await.unwrap();
    // Someone else could be meant by it now: the words stay, nobody is picked
    lab.sql("INSERT INTO people (id, name, created_at, updated_at) VALUES ('person-smith', 'Sam Smith', '2026-01-02T09:00:00Z', '2026-01-02T09:00:00Z')").await;
    assert_eq!(typed_by(&lab).await, [("order the seeds".to_string(), vec![("Sam".to_string(), false)])]);
    // Someone called exactly that is who it says
    lab.sql("UPDATE people SET name = 'Sam' WHERE id = 'person-smith'").await;
    assert_eq!(typed_by(&lab).await, [("order the seeds".to_string(), known("Sam"))]);
}

#[tokio::test]
async fn an_earlier_name_goes_with_the_person_and_when_it_is_theirs_again() {
    let lab = lab().await;
    let kept = || async { sqlx::query_scalar::<_, String>("SELECT name FROM person_earlier_names ORDER BY name").fetch_all(&raw(&lab.path).await).await.unwrap() };
    lab.library.person_rename("person-sam", "Ada Finch").await.unwrap();
    assert_eq!(kept().await, ["Sam"]);
    lab.library.person_rename("person-sam", "Sam").await.unwrap();
    assert_eq!(kept().await, ["Ada Finch"], "the name they have is not an earlier one");
    lab.library.person_rename("person-sam", "SAM").await.unwrap();
    assert_eq!(kept().await, ["Ada Finch"], "only its capitals changed");
    lab.library.person_remove("person-sam").await.unwrap();
    assert!(kept().await.is_empty(), "nothing is kept of someone removed");
}
