//! My notes (plan AE5b): read and written where the earlier app keeps them, in
//! `meeting_user_notes`: `body_blocks`, the earlier app's editor document (a JSON list of blocks),
//! and `body_markdown`, the same as Markdown, which summaries, Ask and copies read. A blank note
//! removes the row, as the earlier app does.
//!
//! This app edits notes as plain Markdown lines and turns them into blocks itself: paragraphs,
//! headings, bulleted, numbered and checked lists (nested by two spaces), with bold, italic, code,
//! struck-through text and links. Notes holding anything else (a picture, a table, a file) are
//! shown but not edited here, so nothing in them is ever lost.
//!
//! Two writers can meet: the person typing, and a recording adding a bookmark or Ask adding an
//! answer. A save says what the editor started from; lines added meanwhile that the editor never
//! saw are kept, after the person's text.

use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::{json, Value};

use crate::library::Library;
use crate::writes::now_text;

/// Notes longer than this are refused rather than saved
pub const MOST_CHARS: usize = 1_000_000;

/// Notes as the editor gets them
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Notes {
    pub markdown: String,
    /// False when the notes hold something this app does not edit (said in `reason`)
    pub editable: bool,
    pub reason: Option<String>,
}

// ===== Blocks to Markdown =====

fn inline_to_markdown(content: &Value) -> String {
    let Some(items) = content.as_array() else {
        return content.as_str().unwrap_or_default().to_string();
    };
    let mut out = String::new();
    for item in items {
        match item.get("type").and_then(Value::as_str) {
            Some("text") => {
                let text = item.get("text").and_then(Value::as_str).unwrap_or_default();
                let styles = item.get("styles");
                let on = |k: &str| styles.and_then(|s| s.get(k)).and_then(Value::as_bool).unwrap_or(false);
                let mut t = text.to_string();
                if t.trim().is_empty() {
                    out.push_str(&t);
                    continue;
                }
                if on("code") {
                    t = format!("`{t}`");
                }
                if on("strike") {
                    t = format!("~~{t}~~");
                }
                if on("italic") {
                    t = format!("*{t}*");
                }
                if on("bold") {
                    t = format!("**{t}**");
                }
                out.push_str(&t);
            }
            Some("link") => {
                let href = item.get("href").and_then(Value::as_str).unwrap_or_default();
                let text = inline_to_markdown(item.get("content").unwrap_or(&Value::Null));
                out.push_str(&format!("[{text}]({href})"));
            }
            _ => {}
        }
    }
    out
}

/// Markdown for the blocks, or why they cannot be edited here
fn blocks_to_markdown(blocks: &[Value], depth: usize, out: &mut Vec<String>) -> std::result::Result<(), String> {
    let indent = "  ".repeat(depth);
    let mut number = 0;
    for b in blocks {
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
        let props = b.get("props");
        let text = inline_to_markdown(b.get("content").unwrap_or(&Value::Null));
        if kind != "numberedListItem" {
            number = 0;
        }
        let line = match kind {
            "paragraph" => text,
            "heading" => {
                let level = props.and_then(|p| p.get("level")).and_then(Value::as_u64).unwrap_or(1).clamp(1, 3);
                format!("{} {text}", "#".repeat(level as usize))
            }
            "bulletListItem" => format!("- {text}"),
            "numberedListItem" => {
                number += 1;
                format!("{number}. {text}")
            }
            "checkListItem" => {
                let checked = props.and_then(|p| p.get("checked")).and_then(Value::as_bool).unwrap_or(false);
                format!("- [{}] {text}", if checked { "x" } else { " " })
            }
            "image" => return Err("These notes hold a picture, which this app cannot edit yet. They are shown as they are.".into()),
            other => {
                return Err(format!(
                    "These notes hold something this app cannot edit yet ({other}). They are shown as they are."
                ))
            }
        };
        out.push(format!("{indent}{line}"));
        if let Some(children) = b.get("children").and_then(Value::as_array) {
            if !children.is_empty() {
                blocks_to_markdown(children, depth + 1, out)?;
            }
        }
    }
    Ok(())
}

/// The notes as Markdown lines from the stored document; falls back to the stored Markdown
pub fn read_notes(blocks: Option<&str>, markdown: Option<&str>) -> Notes {
    let parsed = blocks.and_then(|b| serde_json::from_str::<Value>(b).ok());
    match parsed.as_ref().and_then(Value::as_array) {
        Some(list) => {
            let mut lines = Vec::new();
            match blocks_to_markdown(list, 0, &mut lines) {
                Ok(()) => Notes {
                    markdown: trim_blank(&lines.join("\n")),
                    editable: true,
                    reason: None,
                },
                Err(reason) => Notes {
                    markdown: markdown.unwrap_or_default().to_string(),
                    editable: false,
                    reason: Some(reason),
                },
            }
        }
        None => Notes {
            markdown: markdown.unwrap_or_default().to_string(),
            // No document to keep: the Markdown is the whole note
            editable: blocks.is_none_or(|b| b.trim().is_empty()),
            reason: blocks
                .is_some_and(|b| !b.trim().is_empty())
                .then(|| "These notes could not be read for editing. They are shown as they are.".to_string()),
        },
    }
}

fn trim_blank(text: &str) -> String {
    text.trim_matches('\n').to_string()
}

// ===== Markdown to blocks =====

/// Bold, italic, code, struck-through text and links within a line
pub fn inline_from_markdown(text: &str) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut plain = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let flush = |plain: &mut String, out: &mut Vec<Value>| {
        if !plain.is_empty() {
            out.push(json!({ "type": "text", "text": std::mem::take(plain), "styles": {} }));
        }
    };
    let find = |from: usize, close: &str| -> Option<usize> {
        let c: Vec<char> = close.chars().collect();
        (from..chars.len()).find(|&k| k + c.len() <= chars.len() && chars[k..k + c.len()] == c[..] && k > from)
    };
    while i < chars.len() {
        let rest: String = chars[i..].iter().collect();
        let styled = [("**", "bold"), ("~~", "strike"), ("`", "code"), ("*", "italic"), ("_", "italic")]
            .into_iter()
            .find_map(|(mark, style)| {
                if !rest.starts_with(mark) {
                    return None;
                }
                let start = i + mark.chars().count();
                let end = find(start, mark)?;
                Some((style, start, end, mark.chars().count()))
            });
        if let Some((style, start, end, len)) = styled {
            flush(&mut plain, &mut out);
            let inner: String = chars[start..end].iter().collect();
            // One level of styles inside another is enough for notes
            let mut styles = serde_json::Map::new();
            styles.insert(style.into(), Value::Bool(true));
            for mut part in inline_from_markdown(&inner) {
                if style == "code" {
                    part = json!({ "type": "text", "text": inner, "styles": {} });
                }
                if let Some(s) = part.get_mut("styles").and_then(Value::as_object_mut) {
                    s.extend(styles.clone());
                }
                out.push(part);
                if style == "code" {
                    break;
                }
            }
            i = end + len;
            continue;
        }
        if chars[i] == '[' {
            if let Some(close) = find(i + 1, "](") {
                if let Some(end) = find(close + 2, ")") {
                    let label: String = chars[i + 1..close].iter().collect();
                    let href: String = chars[close + 2..end].iter().collect();
                    if !href.contains(char::is_whitespace) && !label.is_empty() {
                        flush(&mut plain, &mut out);
                        out.push(json!({ "type": "link", "href": href, "content": inline_from_markdown(&label) }));
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        plain.push(chars[i]);
        i += 1;
    }
    flush(&mut plain, &mut out);
    out
}

fn props() -> serde_json::Map<String, Value> {
    let mut p = serde_json::Map::new();
    p.insert("textColor".into(), json!("default"));
    p.insert("backgroundColor".into(), json!("default"));
    p.insert("textAlignment".into(), json!("left"));
    p
}

fn block(kind: &str, extra: &[(&str, Value)], text: &str) -> Value {
    let mut p = props();
    for (k, v) in extra {
        p.insert((*k).into(), v.clone());
    }
    json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "type": kind,
        "props": p,
        "content": inline_from_markdown(text),
        "children": [],
    })
}

fn line_block(line: &str) -> Value {
    let t = line.trim_start();
    for level in [3usize, 2, 1] {
        if let Some(rest) = t.strip_prefix(&format!("{} ", "#".repeat(level))) {
            return block("heading", &[("level", json!(level))], rest);
        }
    }
    for (mark, checked) in [("- [ ] ", false), ("- [x] ", true), ("- [X] ", true)] {
        if let Some(rest) = t.strip_prefix(mark) {
            return block("checkListItem", &[("checked", json!(checked))], rest);
        }
    }
    if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return block("bulletListItem", &[], rest);
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && t[digits..].starts_with(". ") {
        return block("numberedListItem", &[], &t[digits + 2..]);
    }
    block("paragraph", &[], t)
}

/// The editor's document for Markdown lines: one block a line, a line indented two spaces more
/// than a list item above it becoming its child; blank lines are left out
pub fn markdown_to_blocks(markdown: &str) -> Value {
    // (depth, block) for the path from the top to the last block
    let mut top: Vec<Value> = Vec::new();
    let mut path: Vec<usize> = Vec::new();
    for raw in markdown.lines() {
        if raw.trim().is_empty() {
            continue;
        }
        let spaces = raw.chars().take_while(|c| *c == ' ').count();
        let want = spaces / 2;
        let depth = want.min(path.len());
        let b = line_block(raw);
        path.truncate(depth);
        // Walk down to the parent's children
        let mut list = &mut top;
        for &i in &path {
            list = list[i]
                .get_mut("children")
                .and_then(Value::as_array_mut)
                .expect("children are a list");
        }
        list.push(b);
        path.push(list.len() - 1);
    }
    Value::Array(top)
}

/// Lines of `now` the editor never saw (not in `was`) and that the new text lacks, kept after it
pub fn merge(was: &str, now: &str, text: &str) -> String {
    let seen: std::collections::HashSet<&str> = was.lines().chain(text.lines()).map(str::trim).collect();
    let added: Vec<&str> = now.lines().filter(|l| !l.trim().is_empty() && !seen.contains(l.trim())).collect();
    if added.is_empty() {
        return text.to_string();
    }
    let mut out = text.trim_end_matches('\n').to_string();
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&added.join("\n"));
    out
}

/// "**Ask (AI generated):** question", a blank line, then the answer, without pictures, links or
/// HTML, ready to go after the notes
pub fn ask_answer_note(question: &str, answer: &str) -> String {
    let mut clean = String::new();
    for line in answer.lines() {
        let mut l = line.to_string();
        // Pictures go, links keep their words, tags are dropped
        while let Some(start) = l.find("![") {
            let Some(mid) = l[start..].find("](").map(|m| start + m) else {
                break;
            };
            let Some(end) = l[mid..].find(')').map(|e| mid + e) else { break };
            l.replace_range(start..=end, "");
        }
        while let Some(start) = l.find('[') {
            let Some(mid) = l[start..].find("](").map(|m| start + m) else {
                break;
            };
            let Some(end) = l[mid..].find(')').map(|e| mid + e) else { break };
            let label = l[start + 1..mid].to_string();
            l.replace_range(start..=end, &label);
        }
        let mut no_tags = String::new();
        let mut in_tag = false;
        for c in l.chars() {
            match c {
                '<' => in_tag = true,
                '>' if in_tag => in_tag = false,
                _ if !in_tag => no_tags.push(c),
                _ => {}
            }
        }
        clean.push_str(&no_tags);
        clean.push('\n');
    }
    format!("**Ask (AI generated):** {}\n\n{}", question.trim(), clean.trim())
}

impl Library {
    async fn notes_row(&self, meeting_id: &str) -> Result<(Option<String>, Option<String>)> {
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT body_blocks, body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
                .bind(meeting_id)
                .fetch_optional(self.writer().await?)
                .await?;
        Ok(row.map_or((None, None), |(b, m)| (Some(b), Some(m))))
    }

    /// A meeting's notes for the editor
    pub async fn notes(&self, meeting_id: &str) -> Result<Notes> {
        let (blocks, markdown) = self.notes_row(meeting_id).await?;
        Ok(read_notes(blocks.as_deref(), markdown.as_deref()))
    }

    /// Saves the editor's text. `was` is what the editor started from: lines added meanwhile (a
    /// bookmark, an Ask answer) are kept after the text. Returns the notes as saved.
    pub async fn save_notes(&self, meeting_id: &str, text: &str, was: Option<&str>) -> Result<Notes> {
        if text.chars().count() > MOST_CHARS {
            return Err(anyhow!("These notes are too long to save."));
        }
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let meeting: Option<(Option<String>,)> =
            sqlx::query_as("SELECT origin_device FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
                .bind(meeting_id)
                .fetch_optional(&mut *tx)
                .await?;
        match meeting {
            None => return Err(anyhow!("That meeting is no longer in the library.")),
            Some((Some(_),)) => return Err(anyhow!("This meeting was recorded on another device; change its notes there.")),
            Some((None,)) => {}
        }
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT body_blocks, body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
                .bind(meeting_id)
                .fetch_optional(&mut *tx)
                .await?;
        let current = read_notes(row.as_ref().map(|r| r.0.as_str()), row.as_ref().map(|r| r.1.as_str()));
        if !current.editable {
            return Err(anyhow!(
                "{}",
                current.reason.unwrap_or_else(|| "These notes cannot be edited here.".into())
            ));
        }
        let text = match was {
            Some(was) if was != current.markdown => merge(was, &current.markdown, text),
            None if !current.markdown.is_empty() => merge("", &current.markdown, text),
            _ => text.to_string(),
        };
        let text = trim_blank(&text);
        if text.trim().is_empty() {
            sqlx::query("DELETE FROM meeting_user_notes WHERE meeting_id = ?")
                .bind(meeting_id)
                .execute(&mut *tx)
                .await?;
        } else {
            let blocks = markdown_to_blocks(&text);
            sqlx::query(
                "INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(meeting_id) DO UPDATE SET body_blocks = excluded.body_blocks, body_markdown = excluded.body_markdown, updated_at = excluded.updated_at",
            )
            .bind(meeting_id)
            .bind(blocks.to_string())
            .bind(&text)
            .bind(now_text())
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(Notes {
            markdown: text,
            editable: true,
            reason: None,
        })
    }

    /// Adds text after a meeting's notes (an Ask answer when no editor holds them)
    pub async fn append_notes(&self, meeting_id: &str, addition: &str) -> Result<Notes> {
        let current = self.notes(meeting_id).await?;
        let text = if current.markdown.trim().is_empty() {
            addition.to_string()
        } else {
            format!("{}\n\n{}", current.markdown, addition)
        };
        self.save_notes(meeting_id, &text, Some(&current.markdown)).await
    }
}

// ===== Commands =====

fn library(state: &tauri::State<'_, crate::State>) -> Result<std::sync::Arc<Library>, String> {
    state.0.as_ref().cloned().map_err(Clone::clone)
}

fn said(e: anyhow::Error) -> String {
    let text = e.to_string();
    // Plain sentences from here go to the person; anything else is logged
    if text.ends_with('.') && !text.contains("SQL") && !text.contains("error") {
        text
    } else {
        eprintln!("notes: not saved: {e:#}");
        "The notes could not be saved just now. What you typed is still here; try again in a moment.".into()
    }
}

#[tauri::command]
pub async fn notes_get(state: tauri::State<'_, crate::State>, meeting_id: String) -> Result<Notes, String> {
    library(&state)?.notes(&meeting_id).await.map_err(|e| {
        eprintln!("notes: not read: {e:#}");
        "The notes could not be read.".to_string()
    })
}

#[tauri::command]
pub async fn notes_save(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    text: String,
    was: Option<String>,
) -> Result<Notes, String> {
    library(&state)?.save_notes(&meeting_id, &text, was.as_deref()).await.map_err(said)
}

/// Adds an Ask answer to the notes, labelled as written by AI
#[tauri::command]
pub async fn notes_add_answer(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    question: String,
    answer: String,
) -> Result<Notes, String> {
    library(&state)?
        .append_notes(&meeting_id, &ask_answer_note(&question, &answer))
        .await
        .map_err(said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::db::tests::{raw, sample_library};

    #[test]
    fn markdown_becomes_the_editors_blocks_and_back() {
        let text = "# Pond plan\nBuy **two** benches, *soon*, see [the yard](https://example.org/yard)\n- Sam: quote\n  - from the timber yard\n- [x] Water tap\n- [ ] Plant sale\n1. First\n2. Second\n## Later\nUse `rope` ~~not wire~~";
        let blocks = markdown_to_blocks(text);
        let list = blocks.as_array().unwrap();
        assert_eq!(list[0]["type"], "heading");
        assert_eq!(list[0]["props"]["level"], 1);
        assert_eq!(list[1]["content"][1]["styles"]["bold"], true);
        assert_eq!(list[1]["content"][3]["styles"]["italic"], true);
        assert_eq!(list[1]["content"][5]["type"], "link");
        assert_eq!(list[2]["type"], "bulletListItem");
        assert_eq!(list[2]["children"][0]["content"][0]["text"], "from the timber yard");
        assert_eq!(list[3]["type"], "checkListItem");
        assert_eq!(list[3]["props"]["checked"], true);
        assert_eq!(list[5]["type"], "numberedListItem");
        let back = read_notes(Some(&blocks.to_string()), None);
        assert!(back.editable);
        assert_eq!(back.markdown, text);
    }

    #[test]
    fn notes_with_a_picture_are_shown_and_never_edited() {
        let blocks = json!([
            { "type": "paragraph", "content": [{ "type": "text", "text": "Heron at the pond", "styles": {} }], "children": [] },
            { "type": "image", "props": { "url": "asset://x.png" }, "children": [] }
        ]);
        let n = read_notes(Some(&blocks.to_string()), Some("Heron at the pond\n\n[image]"));
        assert!(!n.editable);
        assert!(n.reason.unwrap().contains("picture"));
        assert_eq!(n.markdown, "Heron at the pond\n\n[image]");
    }

    #[test]
    fn lines_added_meanwhile_are_kept_after_the_persons_text() {
        let was = "Agenda";
        let now = "Agenda\n- Bookmark at 1:05";
        let typed = "Agenda\nBenches first";
        assert_eq!(merge(was, now, typed), "Agenda\nBenches first\n- Bookmark at 1:05");
        // A line the person deleted on purpose stays deleted
        assert_eq!(merge("Agenda\nOld line", "Agenda\nOld line", "Agenda"), "Agenda");
    }

    #[test]
    fn an_ask_answer_is_labelled_and_plain() {
        let n = ask_answer_note(" Who fixes the tap? ", "Sam does, see [7:10](#t) and ![x](y.png) <b>soon</b>.");
        assert_eq!(n, "**Ask (AI generated):** Who fixes the tap?\n\nSam does, see 7:10 and  soon.");
    }

    #[tokio::test]
    async fn notes_are_saved_as_the_earlier_app_reads_them_and_blank_removes_them() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        library
            .recording_create("meeting-n1", "Notes test", &now_text(), None)
            .await
            .unwrap();
        let saved = library.save_notes("meeting-n1", "- Benches\n- Tap", None).await.unwrap();
        assert_eq!(saved.markdown, "- Benches\n- Tap");
        let pool = raw(&path).await;
        let (blocks, md): (String, String) =
            sqlx::query_as("SELECT body_blocks, body_markdown FROM meeting_user_notes WHERE meeting_id = 'meeting-n1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(md, "- Benches\n- Tap");
        let v: Value = serde_json::from_str(&blocks).unwrap();
        assert_eq!(v[0]["type"], "bulletListItem");
        assert_eq!(v[0]["props"]["textAlignment"], "left");
        // A bookmark written meanwhile is kept
        library
            .save_notes("meeting-n1", "- Benches\n- Tap\n- Bookmark at 0:40", Some("- Benches\n- Tap"))
            .await
            .unwrap();
        let after = library
            .save_notes("meeting-n1", "- Benches\n- Tap\n- Gate", Some("- Benches\n- Tap"))
            .await
            .unwrap();
        assert_eq!(after.markdown, "- Benches\n- Tap\n- Gate\n- Bookmark at 0:40");
        let added = library.append_notes("meeting-n1", &ask_answer_note("Q?", "A.")).await.unwrap();
        assert!(added.markdown.ends_with("**Ask (AI generated):** Q?\n\nA."));
        library.save_notes("meeting-n1", "  \n", Some(&added.markdown)).await.unwrap();
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM meeting_user_notes WHERE meeting_id = 'meeting-n1'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 0);
        // Another device's meeting is refused
        sqlx::query("UPDATE meetings SET origin_device = 'other' WHERE id = 'meeting-n1'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(library
            .save_notes("meeting-n1", "x", None)
            .await
            .unwrap_err()
            .to_string()
            .contains("another device"));
    }
}
