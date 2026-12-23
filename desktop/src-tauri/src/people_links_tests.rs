use super::*;
use crate::recording::db::tests::raw;
use crate::sample::{GARDEN, HERON, LILY_PADS, PLANTING, POND, POND_MEETING, SHOW_PREP};

struct Lab {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
    library: Library,
}

impl Lab {
    async fn new() -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        crate::sample::create(&path).await.unwrap();
        let library = Library::open(&path).await.unwrap();
        Lab { _dir: dir, path, library }
    }

    async fn sql(&self, sql: &str) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string())).execute(&raw(&self.path).await).await.unwrap();
    }

    async fn person(&self, id: &str, name: &str) {
        self.sql(&format!("INSERT INTO people (id, name, created_at, updated_at) VALUES ('{id}', '{name}', '2026-01-02T09:00:00Z', '2026-01-02T09:00:00Z')")).await;
    }

    async fn speaker(&self, meeting: &str, key: &str, person: &str) {
        self.sql(&format!(
            "INSERT INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at) VALUES ('{meeting}-{key}', '{meeting}', '{key}', '{person}', '2026-01-02T09:00:00Z')"
        ))
        .await;
    }

    async fn line(&self, meeting: &str, id: &str, key: &str, text: &str) {
        self.sql(&format!(
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, speaker) VALUES ('{id}', '{meeting}', '{text}', '2026-01-02T09:00:00Z', 5000, 5010, '{key}')"
        ))
        .await;
    }

    async fn map(&self, ask: MapAsk) -> PeopleMap {
        self.library.people_map(&ask).await.unwrap()
    }
}

fn mentions() -> MapAsk {
    MapAsk { mentions: true, ..Default::default() }
}

fn line<'a>(map: &'a PeopleMap, a: &str, b: &str) -> Option<&'a MapLine> {
    map.lines.iter().find(|l| (l.a == a && l.b == b) || (l.a == b && l.b == a))
}

fn ids(met: &[Met]) -> Vec<&str> {
    met.iter().map(|m| m.id.as_str()).collect()
}

#[tokio::test]
async fn people_who_spoke_in_one_meeting_are_linked_newest_meeting_first() {
    let lab = Lab::new().await;
    lab.speaker(LILY_PADS, "S1", "person-sam").await;
    lab.speaker(LILY_PADS, "S2", "person-lou").await;
    let map = lab.map(MapAsk::default()).await;
    assert_eq!(map.meetings, 5, "the one being deleted is not counted");
    assert_eq!(map.people.iter().map(|p| (p.name.as_str(), p.meetings)).collect::<Vec<_>>(), [("Lou", 3), ("Sam", 2), ("Priya", 1)]);
    assert_eq!(map.people[0].folder_id.as_deref(), Some(GARDEN), "two of Lou's three meetings are there");
    assert_eq!(ids(&line(&map, "person-sam", "person-lou").unwrap().together), [POND_MEETING, LILY_PADS]);
    assert_eq!(ids(&line(&map, "person-sam", "person-priya").unwrap().together), [POND_MEETING]);
    // The heron meeting (its speaker is unnamed) and the show prep (no speakers at all)
    assert_eq!(map.unnamed, 2);
    assert!(map.lines.iter().all(|l| l.mentioned.is_empty()));
    assert_eq!((map.left_out, map.apart, map.shared_names, map.cut), (0, 0, 0, false));
}

#[tokio::test]
async fn a_mention_links_only_someone_who_was_not_there() {
    let lab = Lab::new().await;
    // Lou alone in the planting plan names Priya twice and himself; Priya is in the pond meeting
    lab.line(PLANTING, "m1", "S1", "Priya wants beans. Ask Priya, or Lou.").await;
    let map = lab.map(mentions()).await;
    let l = line(&map, "person-lou", "person-priya").unwrap();
    assert_eq!(ids(&l.mentioned), [PLANTING], "one meeting, however often");
    assert_eq!(ids(&l.together), [POND_MEETING]);
    assert!(line(&map, "person-sam", "person-priya").unwrap().mentioned.is_empty(), "Sam named her to her face");
    // Without the switch nothing is read for mentions
    assert!(lab.map(MapAsk::default()).await.lines.iter().all(|l| l.mentioned.is_empty()));
}

#[tokio::test]
async fn someone_only_mentioned_is_on_the_map_with_no_meetings() {
    let lab = Lab::new().await;
    lab.person("person-ada", "Ada Finch").await;
    lab.line(PLANTING, "m1", "S1", "I will ask Ada about compost").await;
    let map = lab.map(mentions()).await;
    let ada = map.people.last().unwrap();
    assert_eq!((ada.name.as_str(), ada.meetings, ada.folder_id.as_deref()), ("Ada Finch", 0, None));
}

#[tokio::test]
async fn a_name_two_people_share_is_counted_and_given_to_nobody() {
    let lab = Lab::new().await;
    lab.person("person-kim-a", "Kim Hart").await;
    lab.person("person-kim-b", "Kim Lind").await;
    lab.line(PLANTING, "m1", "S1", "Then Kim called. Later Kim called again").await;
    let map = lab.map(mentions()).await;
    assert_eq!(map.shared_names, 2);
    assert_eq!(lab.library.person_links("person-kim-a").await.unwrap().unwrap().shared_names, 2);
    // With one of them in the room it is surely that one: not counted
    lab.speaker(PLANTING, "S2", "person-kim-a").await;
    assert_eq!(lab.map(mentions()).await.shared_names, 0);
    assert_eq!(lab.library.person_links("person-kim-b").await.unwrap().unwrap().shared_names, 0);
}

#[tokio::test]
async fn the_filters_choose_the_meetings() {
    let lab = Lab::new().await;
    let within = |from: Option<&str>, to: Option<&str>, folder: Option<&str>| Which { from: from.map(Into::into), to: to.map(Into::into), folder: folder.map(Into::into) };
    let library = &lab.library;
    let get = |w: Which| async move { library.chosen(&w).await.unwrap().into_iter().map(|m| m.met.id).collect::<Vec<_>>() };
    assert_eq!(get(within(None, None, Some(GARDEN))).await, [POND_MEETING, PLANTING, SHOW_PREP]);
    assert_eq!(get(within(None, None, Some(NO_FOLDER))).await, [HERON]);
    assert_eq!(get(within(None, None, Some(POND))).await, [LILY_PADS]);
    // The heron's time is stored the older way, without an offset; the end does not count
    assert_eq!(get(within(Some("2026-08-05T16:30:00Z"), Some("2026-10-15T17:30:00Z"), None)).await, [HERON]);
    assert_eq!(get(within(Some("2026-08-05T18:30:00+02:00"), Some("2026-08-06T00:00:00+02:00"), None)).await, [HERON]);
    assert!(lab.library.chosen(&within(Some("yesterday"), None, None)).await.is_err());
    let map = lab.map(MapAsk { which: within(None, None, Some(POND)), ..Default::default() }).await;
    assert!(map.people.is_empty() && map.lines.is_empty());
    assert_eq!((map.meetings, map.unnamed), (1, 1));
}

#[tokio::test]
async fn a_minimum_leaves_out_thin_lines_and_those_with_none_left() {
    let lab = Lab::new().await;
    lab.speaker(LILY_PADS, "S1", "person-sam").await;
    lab.speaker(LILY_PADS, "S2", "person-lou").await;
    let map = lab.map(MapAsk { at_least: 2, ..Default::default() }).await;
    assert_eq!(map.people.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Lou", "Sam"]);
    assert_eq!((map.lines.len(), map.apart), (1, 1));
}

#[tokio::test]
async fn hide_me_hides_only_me() {
    let lab = Lab::new().await;
    assert_eq!(lab.map(MapAsk { hide_me: true, ..Default::default() }).await.people.len(), 3, "nobody is me yet");
    lab.library.person_set_me(Some("person-sam")).await.unwrap();
    let map = lab.map(MapAsk { hide_me: true, ..Default::default() }).await;
    assert_eq!(map.people.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Lou", "Priya"]);
    assert_eq!(map.lines.len(), 1);
    assert_eq!(map.me, Some(MapMe { id: "person-sam".into(), name: "Sam".into() }));
    // "Me" is told also where the choice has none of my meetings
    let elsewhere = MapAsk { which: Which { folder: Some(POND.into()), ..Default::default() }, ..Default::default() };
    assert!(lab.map(elsewhere).await.me.is_some());
}

#[tokio::test]
async fn at_most_forty_people_are_drawn_those_met_most() {
    let lab = Lab::new().await;
    for i in 0..45 {
        lab.person(&format!("p{i:02}"), &format!("Guest{i:02} Extra")).await;
        lab.speaker(SHOW_PREP, &format!("S{}", i + 1), &format!("p{i:02}")).await;
    }
    let map = lab.map(MapAsk::default()).await;
    assert_eq!((map.people.len(), map.left_out), (MOST_PEOPLE, 8));
    assert_eq!(map.people[0].name, "Lou", "two meetings");
    let drawn: HashSet<&str> = map.people.iter().map(|p| p.id.as_str()).collect();
    assert!(map.lines.iter().all(|l| drawn.contains(l.a.as_str()) && drawn.contains(l.b.as_str())), "no line to someone not drawn");
}

#[tokio::test]
async fn the_reading_limit_is_said_and_leaves_out_the_oldest() {
    let lab = Lab::new().await;
    lab.person("person-ada", "Ada").await;
    lab.line(PLANTING, "m1", "S1", "I will ask Ada about compost").await;
    let all = lab.library.people_map_within(&mentions(), 13).await.unwrap();
    assert!(!all.cut && line(&all, "person-ada", "person-lou").is_some(), "eleven lines and two");
    let some = lab.library.people_map_within(&mentions(), 11).await.unwrap();
    assert!(some.cut && line(&some, "person-ada", "person-lou").is_none());
}

#[tokio::test]
async fn a_deleted_or_changed_meeting_leaves_no_link() {
    let lab = Lab::new().await;
    lab.sql(&format!("UPDATE meetings SET delete_requested_at = '2026-11-13T09:00:00Z' WHERE id = '{POND_MEETING}'")).await;
    assert!(lab.map(mentions()).await.lines.is_empty());
    let links = lab.library.person_links("person-sam").await.unwrap().unwrap();
    assert!(links.meets.is_empty() && links.committed.is_empty() && links.talks_about.is_empty());
}

#[tokio::test]
async fn a_persons_page_lists_who_they_meet_and_what_they_took_on() {
    let lab = Lab::new().await;
    lab.speaker(LILY_PADS, "S1", "person-sam").await;
    lab.speaker(LILY_PADS, "S2", "person-lou").await;
    lab.sql(&format!(
        "UPDATE summary_processes SET result_backup = '{}' WHERE meeting_id = '{LILY_PADS}'",
        r#"{"markdown": "| Owner | Deliverable | Due |\n|---|---|---|\n| Sam and Lou | Count again [02:10] | Friday |\n| The treasurer | Pay |  |"}"#
    ))
    .await;
    let links = lab.library.person_links("person-sam").await.unwrap().unwrap();
    assert_eq!(links.meets.iter().map(|m| (m.name.as_str(), m.meetings)).collect::<Vec<_>>(), [("Lou", 2), ("Priya", 1)]);
    let took: Vec<(&str, Option<&str>, Option<f64>, &str)> =
        links.committed.iter().map(|c| (c.task.as_str(), c.due.as_deref(), c.at, c.meeting.id.as_str())).collect();
    assert_eq!(took, [("Research and order two benches.", None, None, POND_MEETING), ("Count again", Some("Friday"), Some(130.0), LILY_PADS)]);
    assert_eq!(lab.map(MapAsk::default()).await.owners, [UnknownOwner { name: "The treasurer".into(), meetings: 1 }]);
    assert!(lab.library.person_links("nobody").await.unwrap().is_none());
}

#[tokio::test]
async fn mentioned_in_lists_lines_from_meetings_they_were_not_in() {
    let lab = Lab::new().await;
    lab.line(PLANTING, "m1", "S1", "Priya wants beans").await;
    lab.line(HERON, "m2", "S1", "Tell Priya about the heron").await;
    lab.line(HERON, "m3", "S1", "The priya plant is in flower").await;
    let links = lab.library.person_links("person-priya").await.unwrap().unwrap();
    assert_eq!(links.mentioned.iter().map(|l| l.line_id.as_str()).collect::<Vec<_>>(), ["m1", "m2"], "newest meeting first");
    assert_eq!(links.mentioned[0].meeting_title, "Planting plan");
    assert_eq!(links.more_mentions, 0);
}

#[tokio::test]
async fn what_someone_said_is_searched_in_every_meeting() {
    let lab = Lab::new().await;
    let found = lab.library.person_said("person-lou", "THE").await.unwrap();
    assert_eq!(found.total, found.lines.len());
    let meetings: Vec<&str> = found.lines.iter().map(|l| l.meeting_id.as_str()).collect();
    assert_eq!(meetings, [POND_MEETING, POND_MEETING, POND_MEETING, PLANTING], "newest first, only Lou's lines");
    assert!(found.lines[0].start < found.lines[1].start);
    assert_eq!(lab.library.person_said("person-lou", "  second   saturday ").await.unwrap().total, 1);
    assert_eq!(lab.library.person_said("person-sam", "second saturday").await.unwrap().total, 0);
    assert_eq!(lab.library.person_said("person-lou", "%").await.unwrap().total, 0, "too short");
    assert_eq!(lab.library.person_said("person-lou", "%%").await.unwrap().total, 0, "a percent sign is only itself");
}

#[tokio::test]
async fn renaming_a_person_reaches_their_meetings() {
    let lab = Lab::new().await;
    assert_eq!(lab.library.person_rename("person-lou", "  Lou   Marsh ").await.unwrap(), "Lou Marsh");
    let meeting = lab.library.meeting(PLANTING).await.unwrap().unwrap();
    assert_eq!(meeting.segments[0].speaker_name.as_deref(), Some("Lou Marsh"));
    let (at,): (String,) = sqlx::query_as("SELECT CAST(updated_at AS TEXT) FROM meetings WHERE id = ?").bind(PLANTING).fetch_one(&raw(&lab.path).await).await.unwrap();
    assert!(!at.starts_with("2026-10-29"), "sync and exports go by this time");
    // Another person's name is refused in any case; only changing the case of one's own is fine
    let clash = lab.library.person_rename("person-lou", "sam").await.unwrap_err().to_string();
    assert!(clash.contains("already someone called Sam"), "{clash}");
    assert_eq!(lab.library.person_rename("person-lou", "lou marsh").await.unwrap(), "lou marsh");
    assert!(lab.library.person_rename("person-lou", " \u{200b} ").await.is_err());
    assert!(lab.library.person_rename("gone", "Ada").await.is_err());
}

#[tokio::test]
async fn removing_a_person_keeps_their_words_and_frees_their_names() {
    let lab = Lab::new().await;
    lab.sql(&format!("UPDATE meeting_speakers SET voiceprint = x'0000803F', voiceprint_lines = 1 WHERE meeting_id = '{PLANTING}'")).await;
    assert_eq!(lab.library.person_remove("person-lou").await.unwrap(), 2);
    let meeting = lab.library.meeting(PLANTING).await.unwrap().unwrap();
    assert_eq!((meeting.segments.len(), meeting.segments[0].speaker_name.as_deref()), (3, None));
    assert_eq!(meeting.segments[0].speaker_key.as_deref(), Some("S1"));
    let slots = lab.library.speakers(PLANTING).await.unwrap();
    assert!(slots[0].person_id.is_none() && !slots[0].voice, "the voice is forgotten with the name");
    assert_eq!(lab.library.people().await.unwrap().len(), 2);
    assert!(lab.library.person_remove("person-lou").await.is_err());
}

#[tokio::test]
async fn people_from_another_device_are_changed_there() {
    let lab = Lab::new().await;
    lab.sql("UPDATE people SET origin_device = 'phone' WHERE id = 'person-sam'").await;
    assert!(lab.library.person_rename("person-sam", "Samuel").await.is_err());
    assert!(lab.library.person_remove("person-sam").await.is_err());
    // Named in a meeting from another device: a new name is fine, going away is not
    lab.sql(&format!("UPDATE meetings SET origin_device = 'phone' WHERE id = '{PLANTING}'")).await;
    assert!(lab.library.person_rename("person-lou", "Lou Marsh").await.is_ok());
    let refused = lab.library.person_remove("person-lou").await.unwrap_err().to_string();
    assert!(refused.contains("another device") && refused.contains("removed there"), "{refused}");
}

#[tokio::test]
async fn thousands_of_people_and_lines_stay_quick() {
    let lab = Lab::new().await;
    lab.sql(&format!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
         INSERT INTO people (id, name, created_at, updated_at) SELECT 'g' || i, 'Guest' || i || ' Finch', '2026-01-02T09:00:00Z', '2026-01-02T09:00:00Z' FROM n;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000)
         INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, speaker)
         SELECT 'x' || i, '{PLANTING}', 'We should ask Guest' || (i % 3000 + 1) || ' about the beds, or maybe Priya', '2026-01-02T09:00:00Z', i, 'S1' FROM n;"
    ))
    .await;
    let began = std::time::Instant::now();
    let map = lab.map(mentions()).await;
    assert_eq!(map.people.len(), MOST_PEOPLE);
    assert!(began.elapsed() < std::time::Duration::from_secs(20), "{:?}", began.elapsed());
}
