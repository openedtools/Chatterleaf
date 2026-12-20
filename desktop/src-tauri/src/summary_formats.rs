//! Summaries as the earlier app saved them over the years, read as Markdown (plan AE6). A row's
//! `summary_processes.result` holds one of these JSON shapes:
//!
//! * `{"markdown": "..."}`: what both apps write now (a summary the person pasted also has
//!   `"pasted": true`).
//! * `{"summary_json": [blocks], "markdown": "..."}`: the earlier app's editor saved its blocks
//!   (paragraphs, headings, lists with children, check items, quotes, code, tables), with or
//!   without the Markdown beside them. The blocks come first, as the earlier app shows them,
//!   but a `markdown` key with no words hides the summary, as it does in the earlier app.
//! * The legacy sections: `{"MeetingName": "...", "_section_order": [...], "Agenda": {"title":
//!   "Agenda", "blocks": [{"type": "bullet", "content": "..."}]}, ...}`, block types `text`,
//!   `bullet`, `heading1` and `heading2`, sections in the order they are written in the JSON.
//!
//! As in the earlier app, a summary holding a model's thinking marks (`<think>`, `<thinking>`) in
//! its text is not shown, nor one with no words in it.

use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::Value;

/// Keys of the legacy shape that are not sections
const NOT_SECTIONS: [&str; 2] = ["MeetingName", "_section_order"];

/// The summary as Markdown; None when there is none to show
pub fn readable(json: &str) -> Option<String> {
    let value: Value = serde_json::from_str(json).ok()?;
    let object = value.as_object()?;
    if thinking(&value) {
        return None;
    }
    // As the earlier app: a Markdown key decides whether there is a summary to show at all
    if let Some(text) = object.get("markdown") {
        if !text.as_str().is_some_and(|t| !t.trim().is_empty()) {
            return None;
        }
    }
    if let Some(blocks) = object.get("summary_json").and_then(Value::as_array) {
        let text = blocks_markdown(blocks);
        if !text.trim().is_empty() {
            return Some(text);
        }
    }
    if let Some(text) = object.get("markdown").and_then(Value::as_str) {
        if !text.trim().is_empty() {
            return Some(text.to_string());
        }
    }
    if object.contains_key("markdown") || object.contains_key("summary_json") {
        return None;
    }
    let text = legacy_markdown(json)?;
    (!text.trim().is_empty()).then_some(text)
}

/// True when the editor's blocks hold a picture, file, video or sound. Markdown here cannot
/// carry those, so such a summary is shown but not edited (editing would lose them).
pub fn has_pictures(json: &str) -> bool {
    fn any(blocks: &[Value]) -> bool {
        blocks.iter().any(|b| {
            matches!(b.get("type").and_then(Value::as_str), Some("image" | "file" | "video" | "audio"))
                || b.get("children").and_then(Value::as_array).is_some_and(|c| any(c))
        })
    }
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| v.get("summary_json").and_then(Value::as_array).map(|b| any(b)))
        .unwrap_or(false)
}

/// True for the earlier app's own summaries that the person pasted (kept when the text is edited)
pub fn pasted(json: &str) -> bool {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| v.get("pasted").and_then(Value::as_bool))
        .unwrap_or(false)
}

fn has_mark(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["<think", "</think"].iter().any(|m| {
        lower.match_indices(m).any(|(i, _)| {
            let rest = &lower[i + m.len()..];
            let rest = rest.strip_prefix("ing").unwrap_or(rest);
            rest.starts_with('>') || rest.starts_with(char::is_whitespace)
        })
    })
}

/// A thinking mark in any text the earlier app looks in
fn thinking(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(thinking),
        Value::Object(map) => map.iter().any(|(key, child)| match child {
            Value::String(text) => ["markdown", "text", "content"].contains(&key.as_str()) && has_mark(text),
            _ => ["summary_json", "children", "content", "blocks"].contains(&key.as_str()) && thinking(child),
        }),
        _ => false,
    }
}

// ===== The editor's blocks =====

fn inline(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(inline_one).collect(),
        _ => String::new(),
    }
}

fn inline_one(item: &Value) -> String {
    match item.get("type").and_then(Value::as_str) {
        Some("link") => {
            let text = inline(item.get("content").unwrap_or(&Value::Null));
            match item.get("href").and_then(Value::as_str) {
                Some(href) if !href.is_empty() => format!("[{text}]({href})"),
                _ => text,
            }
        }
        _ => {
            let text = item.get("text").and_then(Value::as_str).unwrap_or_default();
            if text.trim().is_empty() {
                return text.to_string();
            }
            let styles = item.get("styles");
            let on = |name: &str| styles.and_then(|s| s.get(name)).and_then(Value::as_bool).unwrap_or(false);
            let mut out = text.to_string();
            if on("code") {
                out = format!("`{out}`");
            }
            if on("bold") {
                out = format!("**{out}**");
            }
            if on("italic") {
                out = format!("*{out}*");
            }
            if on("strike") {
                out = format!("~~{out}~~");
            }
            out
        }
    }
}

fn table(content: &Value) -> Vec<String> {
    let rows: Vec<Vec<String>> = content
        .get("rows")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row.get("cells")
                        .and_then(Value::as_array)
                        .map(|cells| {
                            cells
                                .iter()
                                .map(|cell| inline(cell.get("content").unwrap_or(cell)).replace('|', "\\|").trim().to_string())
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        out.push(format!("| {} |", row.join(" | ")));
        if i == 0 {
            out.push(format!("|{}|", vec![" --- "; row.len().max(1)].join("|")));
        }
    }
    out
}

/// Whether a block is a list item, which sits right under the one before it
fn listed(kind: &str) -> bool {
    matches!(kind, "bulletListItem" | "numberedListItem" | "checkListItem")
}

fn block_lines(block: &Value, depth: usize, number: usize, out: &mut Vec<String>) {
    let kind = block.get("type").and_then(Value::as_str).unwrap_or("paragraph");
    let props = block.get("props");
    let content = block.get("content").unwrap_or(&Value::Null);
    let indent = "  ".repeat(depth);
    let text = inline(content);
    match kind {
        "heading" => {
            let level = props.and_then(|p| p.get("level")).and_then(Value::as_u64).unwrap_or(2).clamp(1, 6) as usize;
            if !text.trim().is_empty() {
                out.push(format!("{} {}", "#".repeat(level), text.trim()));
            }
        }
        "bulletListItem" => out.push(format!("{indent}- {}", text.trim())),
        "numberedListItem" => out.push(format!("{indent}{number}. {}", text.trim())),
        "checkListItem" => {
            let checked = props.and_then(|p| p.get("checked")).and_then(Value::as_bool).unwrap_or(false);
            out.push(format!("{indent}- [{}] {}", if checked { "x" } else { " " }, text.trim()));
        }
        "quote" => out.extend(text.lines().map(|l| format!("> {l}"))),
        "codeBlock" => {
            out.push("```".into());
            out.extend(text.lines().map(str::to_string));
            out.push("```".into());
        }
        "table" => out.extend(table(content)),
        // A picture, file, video or sound is marked where it stands, as in a copy; Markdown
        // cannot hold it, so a summary with one is shown but refused for editing (has_pictures)
        "image" | "file" | "video" | "audio" => out.push("[image]".into()),
        _ => {
            if !text.trim().is_empty() {
                out.push(format!("{indent}{}", text.trim()));
            }
        }
    }
    if let Some(children) = block.get("children").and_then(Value::as_array) {
        let mut n = 0;
        for child in children {
            let child_kind = child.get("type").and_then(Value::as_str).unwrap_or("paragraph");
            n = if child_kind == "numberedListItem" { n + 1 } else { 0 };
            block_lines(child, depth + 1, n, out);
        }
    }
}

/// The editor's blocks as Markdown: list items one under another, other blocks apart
pub fn blocks_markdown(blocks: &[Value]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut last_listed = false;
    let mut number = 0;
    for block in blocks {
        let kind = block.get("type").and_then(Value::as_str).unwrap_or("paragraph");
        number = if kind == "numberedListItem" { number + 1 } else { 0 };
        let mut lines = Vec::new();
        block_lines(block, 0, number, &mut lines);
        if lines.is_empty() {
            continue;
        }
        if !out.is_empty() && !(last_listed && listed(kind)) {
            out.push(String::new());
        }
        out.extend(lines);
        last_listed = listed(kind);
    }
    out.join("\n")
}

// ===== The legacy sections =====

/// A JSON object read with its keys in the order they are written (the earlier app shows the
/// sections in that order)
struct Ordered(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Ordered {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Keys;
        impl<'de> Visitor<'de> for Keys {
            type Value = Ordered;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered, A::Error> {
                let mut pairs = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, Value>()? {
                    pairs.push((key, value));
                }
                Ok(Ordered(pairs))
            }
        }
        deserializer.deserialize_map(Keys)
    }
}

fn legacy_markdown(json: &str) -> Option<String> {
    let Ordered(pairs) = serde_json::from_str(json).ok()?;
    let mut parts = Vec::new();
    for (key, section) in pairs {
        if NOT_SECTIONS.contains(&key.as_str()) {
            continue;
        }
        let Some(blocks) = section.get("blocks").and_then(Value::as_array) else {
            continue;
        };
        let lines: Vec<String> = blocks
            .iter()
            .filter_map(|b| {
                let text = b.get("content").and_then(Value::as_str)?.trim();
                if text.is_empty() {
                    return None;
                }
                Some(match b.get("type").and_then(Value::as_str).unwrap_or("text") {
                    "heading1" => format!("### {text}"),
                    "heading2" => format!("#### {text}"),
                    "bullet" => format!("- {text}"),
                    _ => text.to_string(),
                })
            })
            .collect();
        if lines.is_empty() {
            continue;
        }
        let title = section
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(&key);
        // Bullets stay together; other blocks are paragraphs of their own
        let mut body = String::new();
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                let both_bullets = line.starts_with("- ") && lines[i - 1].starts_with("- ");
                body.push_str(if both_bullets { "\n" } else { "\n\n" });
            }
            body.push_str(line);
        }
        parts.push(format!("## {title}\n\n{body}"));
    }
    Some(parts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The current shape, as both apps write it
    const MARKDOWN: &str =
        r###"{"markdown":"## Decisions\n- Two benches by the pond","english_cache":{"markdown":"x"},"reasoning_stripped":false}"###;

    /// A summary the person pasted in the earlier app
    const PASTED: &str = r###"{"markdown":"Our own notes on the seed swap.","pasted":true}"###;

    /// The earlier app's editor blocks, as it saved them after an edit
    const BLOCKS: &str = r###"{"summary_json":[
        {"id":"a","type":"heading","props":{"level":2},"content":[{"type":"text","text":"Decisions","styles":{}}],"children":[]},
        {"id":"b","type":"bulletListItem","props":{},"content":[{"type":"text","text":"Two benches","styles":{"bold":true}},{"type":"text","text":" by the pond","styles":{}}],"children":[
            {"id":"c","type":"bulletListItem","props":{},"content":[{"type":"text","text":"Lou orders them","styles":{}}],"children":[]}
        ]},
        {"id":"d","type":"bulletListItem","props":{},"content":[{"type":"link","href":"https://example.org/benches","content":[{"type":"text","text":"bench catalogue","styles":{}}]}],"children":[]},
        {"id":"e","type":"heading","props":{"level":2},"content":[{"type":"text","text":"Action items","styles":{}}],"children":[]},
        {"id":"f","type":"checkListItem","props":{"checked":true},"content":[{"type":"text","text":"Fix the tap","styles":{}}],"children":[]},
        {"id":"g","type":"checkListItem","props":{"checked":false},"content":[{"type":"text","text":"Book the hall","styles":{}}],"children":[]},
        {"id":"h","type":"numberedListItem","props":{},"content":[{"type":"text","text":"First","styles":{}}],"children":[]},
        {"id":"i","type":"numberedListItem","props":{},"content":[{"type":"text","text":"Second","styles":{"italic":true}}],"children":[]},
        {"id":"j","type":"paragraph","props":{},"content":[],"children":[]},
        {"id":"k","type":"paragraph","props":{},"content":[{"type":"text","text":"Next meeting in spring.","styles":{}}],"children":[]},
        {"id":"l","type":"table","props":{},"content":{"type":"tableContent","rows":[{"cells":[[{"type":"text","text":"Who","styles":{}}],[{"type":"text","text":"What","styles":{}}]]},{"cells":[[{"type":"text","text":"Sam","styles":{}}],[{"type":"text","text":"Seeds","styles":{}}]]}]},"children":[]}
    ],"markdown":"older words"}"###;

    /// The legacy sections, from the earlier app's first summaries
    const LEGACY: &str = r###"{"MeetingName":"Pond committee","_section_order":["Agenda","Decisions","ActionItems","ClosingRemarks"],
        "Agenda":{"title":"Agenda","blocks":[{"id":"Agenda-1","type":"bullet","content":"Benches","color":""},{"id":"Agenda-2","type":"bullet","content":"The tap","color":""}]},
        "Decisions":{"title":"Decisions","blocks":[{"id":"Decisions-1","type":"heading1","content":"Benches","color":""},{"id":"Decisions-2","type":"text","content":"Two benches, weather-resistant.","color":""}]},
        "ActionItems":{"title":"Action Items","blocks":[{"id":"ActionItems-1","type":"heading2","content":"Lou","color":""},{"id":"ActionItems-2","type":"bullet","content":"Order the benches","color":""}]},
        "ClosingRemarks":{"title":"Closing Remarks","blocks":[{"id":"ClosingRemarks-1","type":"text","content":"  ","color":""}]}
    }"###;

    #[test]
    fn the_current_shape_reads_as_it_is() {
        assert_eq!(readable(MARKDOWN).as_deref(), Some("## Decisions\n- Two benches by the pond"));
        assert_eq!(readable(PASTED).as_deref(), Some("Our own notes on the seed swap."));
        assert!(pasted(PASTED));
        assert!(!pasted(MARKDOWN));
    }

    #[test]
    fn the_editor_blocks_read_as_markdown_before_the_markdown_beside_them() {
        let text = readable(BLOCKS).unwrap();
        assert_eq!(
            text,
            "## Decisions\n\n- **Two benches** by the pond\n  - Lou orders them\n- [bench catalogue](https://example.org/benches)\n\n## Action items\n\n- [x] Fix the tap\n- [ ] Book the hall\n1. First\n2. *Second*\n\nNext meeting in spring.\n\n| Who | What |\n| --- | --- |\n| Sam | Seeds |"
        );
        // Blocks with no words leave the Markdown beside them
        let empty = r#"{"summary_json":[{"type":"paragraph","content":[],"children":[]}],"markdown":"Kept words"}"#;
        assert_eq!(readable(empty).as_deref(), Some("Kept words")); // As the earlier app: a Markdown key with no words hides the summary, blocks or not
        let blank = r#"{"summary_json":[{"type":"paragraph","content":[{"type":"text","text":"Benches"}]}],"markdown":""}"#;
        assert_eq!(readable(blank), None);
    }

    #[test]
    fn pictures_are_found_so_editing_never_drops_them() {
        let picture =
            r#"{"summary_json":[{"type":"paragraph","content":[{"type":"text","text":"Plan"}]},{"type":"image","props":{"url":"x.png"}}]}"#;
        let nested = r#"{"summary_json":[{"type":"bulletListItem","content":[],"children":[{"type":"file","props":{}}]}]}"#;
        assert!(has_pictures(picture));
        assert!(has_pictures(nested));
        assert!(!has_pictures(BLOCKS));
        assert!(!has_pictures(MARKDOWN));
        assert!(!has_pictures(LEGACY));
    }

    #[test]
    fn the_legacy_sections_read_in_their_written_order() {
        let text = readable(LEGACY).unwrap();
        assert_eq!(
            text,
            "## Agenda\n\n- Benches\n- The tap\n\n## Decisions\n\n### Benches\n\nTwo benches, weather-resistant.\n\n## Action Items\n\n#### Lou\n\n- Order the benches"
        );
        // Written in another order, shown in that order
        let other = r#"{"Zeta":{"title":"Last first","blocks":[{"type":"text","content":"z"}]},"Alpha":{"title":"","blocks":[{"type":"text","content":"a"}]}}"#;
        assert_eq!(readable(other).as_deref(), Some("## Last first\n\nz\n\n## Alpha\n\na"));
    }

    #[test]
    fn nothing_is_shown_for_no_words_thinking_or_other_json() {
        for json in [
            r#"{"markdown":"  "}"#,
            r#"{"summary_json":[]}"#,
            r#"{"MeetingName":"Only a name"}"#,
            r#"{"Agenda":{"title":"Agenda","blocks":[{"type":"bullet","content":" "}]}}"#,
            r#"{"markdown":"<think>hmm</think> Benches"}"#,
            r#"{"summary_json":[{"type":"paragraph","content":[{"type":"text","text":"<thinking>x"}]}]}"#,
            r#"[1,2]"#,
            "not json",
        ] {
            assert_eq!(readable(json), None, "{json}");
        }
        // A word that only starts like the mark is fine
        assert!(readable(r#"{"markdown":"<thinker> is a word here"}"#).is_some());
    }
}
