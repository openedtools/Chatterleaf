use super::*;

fn names() -> Names {
    // 0 Sam Smith, 1 Priya, 2 Lou Hart, 3 Lou Marsh, 4 Zoë Lind, 5 Will Reed, 6 Al, 7 Bo Finch
    Names::new(["Sam Smith", "Priya", "Lou Hart", "Lou Marsh", "Zoë Lind", "Will Reed", "Al", "Bo Finch"])
}

fn one(text: &str) -> Vec<usize> {
    names()
        .find(text)
        .into_iter()
        .map(|n| match n {
            Named::One(i) => i,
            Named::Shared(s) => panic!("{text}: shared by {s:?}"),
        })
        .collect()
}

#[test]
fn a_name_counts_as_whole_words_with_a_capital() {
    assert_eq!(one("I asked Sam Smith about the tap."), [0]);
    assert_eq!(one("I asked Sam, then Priya."), [0, 1]);
    assert_eq!(one("SAM knows"), [0]);
    assert!(one("the same Samples, sam and Samuel").is_empty());
    assert!(one("a Sam-shaped hole").is_empty(), "a hyphen makes another word");
    assert_eq!(one("It is Sam's turn, and Sam\u{2019}s list"), [0, 0]);
    // The accent may be stored as a letter of its own
    assert_eq!(one("Ask Zoe\u{308} first"), [4]);
}

#[test]
fn short_first_names_need_the_whole_name() {
    assert!(one("Then Bo went home").is_empty());
    assert_eq!(one("Then Bo Finch went home"), [7]);
    // A person whose whole name is short is still named by it
    assert_eq!(one("Then Al went home"), [6]);
}

#[test]
fn a_shared_first_name_is_nobody_for_certain() {
    assert_eq!(names().find("Ask Lou today"), [Named::Shared(vec![2, 3])]);
    assert_eq!(one("Ask Lou Marsh today"), [3]);
    // Words apart are not a whole name
    assert_eq!(names().find("Ask Lou. Marsh plants are in."), [Named::Shared(vec![2, 3])]);
}

#[test]
fn everyday_words_do_not_count_where_a_sentence_starts() {
    assert!(one("Will the tap hold? Will it freeze?").is_empty());
    assert_eq!(one("I think Will has the key"), [5]);
    assert_eq!(one("Will Reed has the key"), [5]);
}

#[test]
fn an_owner_is_one_person_or_nobody() {
    let n = names();
    assert_eq!(n.owner("Sam"), Some(0));
    assert_eq!(n.owner("sam smith"), Some(0));
    assert_eq!(n.owner("Sam S."), Some(0));
    assert_eq!(n.owner("Sam B."), None);
    assert_eq!(n.owner("Sam Brown"), None);
    assert_eq!(n.owner("Lou"), None);
    assert_eq!(n.owner("Lou M"), Some(3));
    assert_eq!(n.owner("The treasurer"), None);
    assert_eq!(n.owner("Priya Rao"), None, "another Priya, perhaps");
}

#[test]
fn tasks_are_read_from_owner_tables() {
    let found = tasks(
        "## Action items\n\n| Task | Owner | Due | Time |\n|---|:-:|---|---|\n| **Order** two benches [05:37] | Sam And Priya | Friday | |\n| Fix the tap | Priya | TBD | 12:26 |\n| Sweep | TBD | | |\n\nText.\n\n| Bed | Plant |\n|---|---|\n| North | Lou |",
    );
    assert_eq!(
        found,
        [
            Task { owners: vec!["Sam".into(), "Priya".into()], task: "Order two benches".into(), due: Some("Friday".into()), at: Some(337.0) },
            Task { owners: vec!["Priya".into()], task: "Fix the tap".into(), due: None, at: Some(746.0) },
        ]
    );
    // Other names for the work, and a header in bold
    for column in ["Deliverable", "Planned Work", "**Action**"] {
        let found = tasks(&format!("| # | **Owner** | {column} |\n|-|-|-|\n| 1 | The treasurer | Count the tin \\| twice |"));
        assert_eq!(found.len(), 1, "{column}");
        assert_eq!(found[0].task, "Count the tin | twice");
        assert_eq!(found[0].owners, ["The treasurer"]);
    }
}

#[test]
fn tasks_are_read_from_action_lists_only_under_their_heading() {
    let text = "## Decisions\n\n- **Benches**: two of them\n\n## Action items\n\n- [ ] **Sam**: Order benches (due Friday). [05:37]\n- **Priya:** Fix the tap\n- Buy string\n\n**Notes**\n\n- **Lou**: was late";
    assert_eq!(
        tasks(text),
        [
            Task { owners: vec!["Sam".into()], task: "Order benches".into(), due: Some("Friday".into()), at: Some(337.0) },
            Task { owners: vec!["Priya".into()], task: "Fix the tap".into(), due: None, at: None },
        ]
    );
}

#[test]
fn odd_text_never_breaks_the_reading() {
    for text in ["|", "||", "| Owner |", "- ****: x", "- [ ] ", "(due", "**", "| Owner | Task |\n| \u{e9}\\", "- [ ] **Sam**: \u{130}\u{130} (DUE \u{130})"] {
        tasks(text);
        names().find(text);
    }
}

#[test]
fn a_name_someone_had_before_is_theirs_unless_it_could_be_somebody_else() {
    // 0 was Sam, then Sam Lind; 1 was Priya Rao; 2 was Lou Hart, as 3 was once
    let names = Names::new(["Ada Finch", "Anya Rao", "Bo Marsh", "Will Reed", "Lou Stone"]).also([(0, "Sam"), (0, "Sam Lind"), (1, "Priya Rao"), (2, "Kit Hart"), (3, "Kit Hart")]);
    assert_eq!(names.owner("sam"), Some(0));
    assert_eq!(names.owner("Sam Lind"), Some(0));
    assert_eq!(names.owner("Priya"), Some(1), "a first name as it was");
    assert_eq!(names.owner("Priya R."), Some(1));
    assert_eq!(names.owner("Priya Finch"), None);
    assert_eq!(names.owner("Kit Hart"), None, "two people had it");
    assert!(names.knows("Kit Hart") && names.knows("Kit") && names.knows("Priya") && !names.knows("Zed"));
    assert_eq!(names.owner("Lou"), Some(4));
    assert!(names.find("Then Priya spoke.").is_empty(), "what was said is searched for the names people have now");
}
