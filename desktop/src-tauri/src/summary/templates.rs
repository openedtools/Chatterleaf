//! Summary templates: a name, a line about when to use it, and the sections the summary has, each
//! with what goes in it and its shape (a paragraph, a list, or one line). The built-in ones keep
//! the earlier app's ids and section titles, so a saved choice carries over and the meeting page
//! finds Decisions and Action items in either app's summaries; their wording is this app's own.
//!
//! A person's own template is a JSON file in the `templates` folder inside the app's data folder,
//! named `<id>.json`, in the same format the earlier app reads:
//! `{"name", "description", "sections": [{"title", "instruction", "format", "item_format"?}]}`.
//! One with a built-in template's id replaces it.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Paragraph,
    List,
    String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub title: String,
    pub instruction: String,
    pub format: Shape,
    /// How each item of a list looks (a Markdown table header, for instance)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_format: Option<String>,
    /// An example item
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example_item_format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub description: String,
    pub sections: Vec<Section>,
}

/// A template as the meeting page lists it
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TemplateInfo {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// Used when nothing else is chosen; recordings of thoughts use `THOUGHTS`
pub const DEFAULT_ID: &str = "standard_meeting";
pub const THOUGHTS_ID: &str = "thought_prompt";

fn section(title: &str, format: Shape, instruction: &str) -> Section {
    Section { title: title.into(), instruction: instruction.into(), format, item_format: None, example_item_format: None }
}

/// The templates that come with the app, in the order they are offered
pub fn built_in() -> Vec<(&'static str, Template)> {
    use Shape::*;
    let t = |name: &str, description: &str, sections: Vec<Section>| Template { name: name.into(), description: description.into(), sections };
    vec![
        (
            "standard_meeting",
            t(
                "Standard meeting",
                "For most meetings: what happened, what was decided, who does what.",
                vec![
                    section("Summary", Paragraph, "A short paragraph on what the meeting was for and how it ended."),
                    section("Key Decisions", List, "Each thing the group settled on, one per item, as a plain statement."),
                    section("Action Items", List, "Each task someone took on: who, what, and by when if a date was said."),
                    section("Discussion Highlights", Paragraph, "The main subjects talked through, the views that differed, and anything worth remembering."),
                ],
            ),
        ),
        (
            "daily_standup",
            t(
                "Daily standup",
                "A quick round of updates: done, next, and what is in the way.",
                vec![
                    section("Date", String, "The day of the standup, if it was said."),
                    section("Attendees", List, "The people who gave an update."),
                    section("Yesterday", List, "What each person finished, with their name."),
                    section("Today", List, "What each person plans to do next, with their name."),
                    section("Blockers", List, "What is holding someone up, whose it is, and who can help."),
                    section("Notes", Paragraph, "Anything else worth keeping."),
                ],
            ),
        ),
        (
            "project_sync",
            t(
                "Project sync",
                "A regular project check-in: progress, risks and next steps.",
                vec![
                    section("Meeting Date & Time", String, "When it took place, if it was said."),
                    section("Attendees", List, "Who took part."),
                    section("Milestones & Status", List, "Each milestone discussed and where it stands: on track, at risk, late or done."),
                    section("Progress Summary", Paragraph, "How the project moved since the last check-in."),
                    section("Top Risks & Mitigations", List, "Each risk raised and what will be done about it."),
                    section("Key Decisions", List, "What was agreed."),
                    section("Action Items", List, "Who does what, by when."),
                    section("Related Documents", List, "Documents, links or files that were mentioned."),
                ],
            ),
        ),
        (
            "retrospective",
            t(
                "Retrospective",
                "Looking back on a stretch of work to do the next one better.",
                vec![
                    section("Sprint", String, "The period or sprint being looked back on, if named."),
                    section("Attendance", List, "Who took part."),
                    section("Start Doing", List, "New habits or practices the team wants to begin."),
                    section("Stop Doing", List, "What the team wants to drop."),
                    section("Continue Doing", List, "What worked and should carry on."),
                    section("Action Items", List, "The changes someone will make, with who and when."),
                    section("Notes & Votes", Paragraph, "Votes, priorities and anything else said."),
                ],
            ),
        ),
        (
            "sales_marketing_client_call",
            t(
                "Sales or client call",
                "A call with a client: what they want, what was promised, what happens next.",
                vec![
                    section("Meeting Metadata", String, "The client and the date, if they were said."),
                    section("Attendees", List, "Who was on the call, and for which side."),
                    section("Client Goals & Success Criteria", Paragraph, "What the client wants and how they will judge it."),
                    section("Agreed Deliverables", List, "What will be delivered, by whom, and when."),
                    section("Commercial Terms Discussed", Paragraph, "Price, budget, contract or timing as discussed, without guessing figures that were not said."),
                    section("Risks & Concerns", List, "Doubts or obstacles either side raised."),
                    section("Next Steps", List, "Who does what next, and by when."),
                ],
            ),
        ),
        (
            // The earlier app's id, spelling included, so a saved choice still finds it
            "psychatric_session",
            t(
                "Therapy session",
                "A clinical session note in the SOAP shape, for a clinician to check and complete.",
                vec![
                    section("Session Metadata", String, "Date and kind of session, if said. Never invent identifying details."),
                    section("AI Session Summary", Paragraph, "A neutral summary of the session for the clinician to review."),
                    section("Subjective (S)", Paragraph, "What the client reported, in their words where it matters."),
                    section("Objective (O)", Paragraph, "What was observed in the session, as said in the recording."),
                    section("Assessment (A)", Paragraph, "The clinician's assessment as stated; leave out anything the recording does not say."),
                    section("Plan (P)", List, "Next steps agreed in the session."),
                    section("Medications", List, "Medications mentioned, with any change discussed."),
                    section("Diagnoses (DSM/ICD)", List, "Only diagnoses stated in the session."),
                    section("Safety & Risk Management", Paragraph, "Any risk discussed and the plan for it; say plainly if none was discussed."),
                    section("Next Appointment", String, "When the next session is, if said."),
                    section("Audit Trail", Paragraph, "Say that this note was drafted from a recording and must be checked by the clinician."),
                ],
            ),
        ),
        (
            "thought_prompt",
            t(
                "Prompt from my thoughts",
                "Turns a recording of your own thinking into one clear prompt for an AI assistant.",
                vec![section(
                    "Prompt",
                    Paragraph,
                    "Write one prompt the person could paste into an AI assistant: the goal, the context they gave, the constraints and the result they want, in their own voice. No preamble.",
                )],
            ),
        ),
    ]
}

/// Checks a template read from a file: a name and at least one titled section
pub fn parse(json: &str) -> Result<Template, String> {
    let t: Template = serde_json::from_str(json).map_err(|e| format!("not a template ({e})"))?;
    if t.name.trim().is_empty() || t.sections.is_empty() || t.sections.iter().any(|s| s.title.trim().is_empty()) {
        return Err("a template needs a name and titled sections".into());
    }
    Ok(t)
}

/// An id is safe to use as a file name
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The person's own template with this id, if one is in the folder and reads correctly
fn own(folder: Option<&Path>, id: &str) -> Option<Template> {
    if !safe_id(id) {
        return None;
    }
    let text = std::fs::read_to_string(folder?.join(format!("{id}.json"))).ok()?;
    parse(&text).ok()
}

/// The template with this id: the person's own first, then the built-in one
pub fn get(folder: Option<&Path>, id: &str) -> Option<Template> {
    own(folder, id).or_else(|| built_in().into_iter().find(|(i, _)| *i == id).map(|(_, t)| t))
}

/// Every template: built-in ones in their order (replaced where the person has their own), then
/// the person's others by id
pub fn list(folder: Option<&Path>) -> Vec<TemplateInfo> {
    let info = |id: &str, t: &Template| TemplateInfo { id: id.into(), name: t.name.clone(), description: t.description.clone() };
    let mut out: Vec<TemplateInfo> = built_in()
        .into_iter()
        .map(|(id, t)| {
            let t = own(folder, id).unwrap_or(t);
            info(id, &t)
        })
        .collect();
    let mut extra: Vec<TemplateInfo> = folder
        .and_then(|f| std::fs::read_dir(f).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            let id = name.strip_suffix(".json")?.to_string();
            if out.iter().any(|t| t.id == id) {
                return None;
            }
            own(folder, &id).map(|t| info(&id, &t))
        })
        .collect();
    extra.sort_by(|a, b| a.id.cmp(&b.id));
    out.extend(extra);
    out
}

fn is_actions(title: &str) -> bool {
    let title = title.to_lowercase();
    ["action", "next step", "follow-up", "follow up", "to do", "commitment"].iter().any(|w| title.contains(w))
}

/// The template as instructions to a model: each section as a level-two heading, with what goes
/// under it and in what shape. `times` asks for the time of each decision.
pub fn render(t: &Template, times: bool) -> String {
    let mut out = String::from("Write these sections, in this order, each under a level-two Markdown heading with exactly this title:\n");
    for s in &t.sections {
        out.push_str(&format!("\n## {}\n{}", s.title.trim(), s.instruction.trim()));
        match s.format {
            Shape::Paragraph => out.push_str(" Write it as a short paragraph."),
            Shape::List => out.push_str(" Write it as a bulleted list, one item per line."),
            Shape::String => out.push_str(" Write it as a single line."),
        }
        if let Some(item) = s.item_format.as_deref().filter(|f| !f.trim().is_empty()) {
            out.push_str(&format!(" Lay the items out like this:\n{}", item.trim()));
        }
        if let Some(example) = s.example_item_format.as_deref().filter(|f| !f.trim().is_empty()) {
            out.push_str(&format!(" For example: {}", example.trim()));
        }
        // The shape Promises reads: who, then what (a template's own layout wins)
        if s.item_format.is_none() && s.example_item_format.is_none() && matches!(s.format, Shape::List) && is_actions(&s.title) {
            out.push_str(" Start each item with who took it on, in bold, then a colon and the task, then when it is due in brackets if a day was said: **Name**: the task (due Friday). Write **Unassigned** when nobody took it on.");
        }
        if times && super::is_decisions(&s.title) {
            out.push_str(" End each decision with the time of the transcript line where it was made, in square brackets as the transcript writes it, for example [12:34].");
        }
        out.push('\n');
    }
    out.push_str("\nIf the meeting says nothing for a section, write \"None noted.\" under it. Do not add other sections or a title.");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_earlier_app_s_ids_and_section_titles() {
        let ids: Vec<&str> = built_in().iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            ["standard_meeting", "daily_standup", "project_sync", "retrospective", "sales_marketing_client_call", "psychatric_session", "thought_prompt"]
        );
        let standard = get(None, DEFAULT_ID).unwrap();
        let titles: Vec<&str> = standard.sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Summary", "Key Decisions", "Action Items", "Discussion Highlights"]);
        assert_eq!(get(None, THOUGHTS_ID).unwrap().sections[0].title, "Prompt");
        assert_eq!(get(None, "no_such"), None);
    }

    #[test]
    fn renders_sections_as_headings_with_their_shapes_and_decision_times() {
        let text = render(&get(None, DEFAULT_ID).unwrap(), true);
        assert!(text.contains("## Summary\n"));
        assert!(text.contains("## Key Decisions\n"));
        assert!(text.contains("bulleted list"));
        assert!(text.contains("[12:34]"));
        let without = render(&get(None, DEFAULT_ID).unwrap(), false);
        assert!(!without.contains("[12:34]"));
        let item = Template {
            name: "x".into(),
            description: String::new(),
            sections: vec![Section { title: "Owners".into(), instruction: "Who.".into(), format: Shape::List, item_format: Some("| Owner | Task |".into()), example_item_format: None }],
        };
        assert!(render(&item, true).contains("| Owner | Task |"));
    }

    #[test]
    fn a_person_s_own_template_replaces_or_adds() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("standard_meeting.json"),
            r#"{"name":"Our meeting","description":"Ours","sections":[{"title":"Decisions","instruction":"List them.","format":"list"}]}"#,
        )
        .unwrap();
        std::fs::write(dir.path().join("board.json"), r#"{"name":"Board","description":"","sections":[{"title":"Votes","instruction":"Each vote.","format":"list"}]}"#).unwrap();
        std::fs::write(dir.path().join("broken.json"), "{").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "ignored").unwrap();
        assert_eq!(get(Some(dir.path()), DEFAULT_ID).unwrap().name, "Our meeting");
        let listed = list(Some(dir.path()));
        assert_eq!(listed[0].name, "Our meeting");
        assert_eq!(listed.last().unwrap().id, "board");
        assert!(listed.iter().all(|t| t.id != "broken"));
        assert_eq!(get(Some(dir.path()), "../board"), None);
    }

    #[test]
    fn refuses_a_template_without_sections() {
        assert!(parse(r#"{"name":"x","description":"","sections":[]}"#).is_err());
        assert!(parse(r#"{"name":"x","description":"","sections":[{"title":"A","instruction":"","format":"table"}]}"#).is_err());
    }
}
