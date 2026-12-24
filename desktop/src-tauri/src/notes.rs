//! My notes (plan AE5b): read and written where the earlier app keeps them, in
//! `meeting_user_notes`: `body_blocks`, the earlier app's editor document (a JSON list of blocks),
//! and `body_markdown`, the same as Markdown, which summaries, Ask and copies read. A blank note
//! removes the row, as the earlier app does.
//!
//! This app edits notes as plain Markdown lines and turns them into blocks itself: paragraphs
//! (an empty line is an empty paragraph), headings, bulleted, numbered and checked lists (nested
//! by two spaces), with bold, italic, code, struck-through text and links; characters Markdown
//! would read as marks are escaped. Notes are editable only when their blocks come back exactly
//! from that Markdown (`round_trips`), and are shown as they were typed (`as_typed`): anything else (a table, underline, a colour, a
//! centred line, a mention) is shown but not edited here, so nothing in it is ever lost. Saved
//! blocks keep the ids of the blocks they match. A picture is a line of its own in the editor and
//! `[image]` in the stored Markdown (`note_pictures`).
//!
//! Two writers can meet: the person typing, and a recording adding a bookmark or Ask adding an
//! answer. A save says what the editor's text grew from (the last text it saved); lines added in
//! the library meanwhile are kept after the person's text, and lines the person removed stay
//! removed. Pending typing is saved before the app quits or the window closes (`hold`).

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::{json, Value};

use crate::library::Library;
use crate::note_pictures::Pictures;
use crate::writes::now_text;

/// Notes longer than this (the document and the Markdown together, in bytes, as the earlier app
/// counts) are refused rather than saved
pub const MOST_BYTES: usize = 1_000_000;

/// Notes as the editor gets them
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Notes {
    pub markdown: String,
    /// False when the notes hold something this app does not edit (said in `reason`)
    pub editable: bool,
    pub reason: Option<String>,
}

// ===== Blocks to Markdown =====

/// Characters Markdown would read as marks, escaped with a backslash
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '_' | '`' | '~' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A paragraph's line, escaped where its start would read as a heading or a list
fn escape_start(line: String) -> String {
    // A box typed with no list mark stays as it was typed ("[ ] me: call"); `line_block` reads it back
    for (escaped, typed) in [("\\[ \\] ", "[ ] "), ("\\[x\\] ", "[x] "), ("\\[X\\] ", "[X] "), ("\\[\\] ", "[] ")] {
        if let Some(rest) = line.strip_prefix(escaped) {
            return format!("{typed}{rest}");
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if line.starts_with('#') || line.starts_with("- ") || line.starts_with("+ ") || line.starts_with(' ') {
        format!("\\{line}")
    } else if digits > 0 && line[digits..].starts_with(". ") {
        format!("{}\\{}", &line[..digits], &line[digits..])
    } else {
        line
    }
}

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
                let code = on("code");
                let mut t = if code { text.to_string() } else { escape(text) };
                if t.trim().is_empty() {
                    out.push_str(&t);
                    continue;
                }
                if code {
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
            "paragraph" => escape_start(text),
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
            // Parity: a picture is a line of its own
            "image" => crate::note_pictures::line_for(b)
                .ok_or("These notes hold a picture this app cannot find. They are shown as they are.")?,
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

/// Said when the notes hold formatting this app does not edit
const NOT_EDITABLE: &str =
    "These notes use formatting this app cannot edit yet (such as a colour, underline or a mention). They are shown as they are.";

/// The stored Markdown with its pictures' lines back, when it is this document: what was typed,
/// letter for letter. Lines made from the blocks would count a list again ("1." for "24.") and
/// write marks their own way (`a_b_c` as `a*b*c`).
fn as_typed(blocks: &[Value], markdown: &str) -> Option<String> {
    fn pictures<'a>(blocks: &'a [Value], out: &mut Vec<&'a Value>) {
        for b in blocks {
            if b["type"] == "image" {
                out.push(b);
            }
            pictures(b["children"].as_array().map(Vec::as_slice).unwrap_or(&[]), out);
        }
    }
    let mut found = Vec::new();
    pictures(blocks, &mut found);
    let mut found = found.into_iter();
    let mut lines = Vec::new();
    for line in markdown.split('\n') {
        let named = (line.trim() == crate::note_pictures::IN_TEXT).then(|| found.next()).flatten();
        lines.push(match named {
            Some(b) => format!("{}{}", &line[..line.len() - line.trim_start().len()], crate::note_pictures::line_for(b)?),
            None => line.to_string(),
        });
    }
    let text = lines.join("\n");
    round_trips(blocks, &text).then_some(text)
}

/// The notes as the editor's lines: as they were typed when the stored Markdown is the stored
/// document's, else made from the document. They are editable only when the lines make the same
/// blocks again.
pub fn read_notes(blocks: Option<&str>, markdown: Option<&str>) -> Notes {
    let parsed = blocks.and_then(|b| serde_json::from_str::<Value>(b).ok());
    match parsed.as_ref().and_then(Value::as_array) {
        // Text alone, as a synced meeting's notes come: the Markdown is the whole note
        Some(list) if list.is_empty() => Notes { markdown: markdown.unwrap_or_default().to_string(), editable: true, reason: None },
        Some(list) => {
            if let Some(typed) = markdown.and_then(|m| as_typed(list, m)) {
                return Notes { markdown: typed, editable: true, reason: None };
            }
            let mut lines = Vec::new();
            let shown = |reason: String| Notes {
                markdown: markdown.unwrap_or_default().to_string(),
                editable: false,
                reason: Some(reason),
            };
            match blocks_to_markdown(list, 0, &mut lines) {
                Ok(()) => {
                    let text = lines.join("\n");
                    if round_trips(list, &text) {
                        Notes {
                            markdown: text,
                            editable: true,
                            reason: None,
                        }
                    } else {
                        shown(NOT_EDITABLE.into())
                    }
                }
                Err(reason) => shown(reason),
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

/// Props the editor fills in by itself when they are missing
fn default_prop(key: &str, value: &Value) -> bool {
    matches!(
        (key, value),
        ("textColor", Value::String(v)) | ("backgroundColor", Value::String(v)) if v == "default"
    ) || matches!((key, value), ("textAlignment", Value::String(v)) if v == "left")
        || matches!((key, value), ("isToggleable", Value::Bool(false)))
}

/// Inline content in one form: empty text dropped, false styles dropped, neighbouring text with
/// the same styles joined
fn normal_inline(content: &Value) -> Value {
    let Some(items) = content.as_array() else {
        return match content.as_str() {
            Some(t) if !t.is_empty() => json!([{ "type": "text", "text": t, "styles": {} }]),
            _ => json!([]),
        };
    };
    let mut out: Vec<Value> = Vec::new();
    for item in items {
        match item.get("type").and_then(Value::as_str) {
            Some("text") => {
                let text = item.get("text").and_then(Value::as_str).unwrap_or_default();
                if text.is_empty() {
                    continue;
                }
                let styles: serde_json::Map<String, Value> = item
                    .get("styles")
                    .and_then(Value::as_object)
                    .map(|m| {
                        m.iter()
                            .filter(|(_, v)| **v != Value::Bool(false))
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(last) = out.last_mut() {
                    if last["type"] == "text" && last["styles"] == Value::Object(styles.clone()) {
                        let joined = format!("{}{}", last["text"].as_str().unwrap_or_default(), text);
                        last["text"] = Value::String(joined);
                        continue;
                    }
                }
                out.push(json!({ "type": "text", "text": text, "styles": styles }));
            }
            Some("link") => out.push(json!({
                "type": "link",
                "href": item.get("href").cloned().unwrap_or(Value::Null),
                "content": normal_inline(item.get("content").unwrap_or(&Value::Null)),
            })),
            // Anything else (a mention, a tag) is kept whole, so it never matches what the
            // Markdown makes
            _ => out.push(item.clone()),
        }
    }
    Value::Array(out)
}

/// Blocks in one form, for comparing: no ids, default props left out
fn normal_blocks(blocks: &[Value]) -> Value {
    Value::Array(
        blocks
            .iter()
            .map(|b| {
                let props: serde_json::Map<String, Value> = b
                    .get("props")
                    .and_then(Value::as_object)
                    .map(|m| {
                        m.iter()
                            .filter(|(k, v)| !default_prop(k, v))
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut extra = b.as_object().cloned().unwrap_or_default();
                for k in ["id", "type", "props", "content", "children"] {
                    extra.remove(k);
                }
                json!({
                    "type": b.get("type").and_then(Value::as_str).unwrap_or("paragraph"),
                    "props": props,
                    "content": normal_inline(b.get("content").unwrap_or(&Value::Null)),
                    "children": normal_blocks(b.get("children").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])),
                    "extra": extra,
                })
            })
            .collect(),
    )
}

/// True when `markdown` makes the same blocks as `blocks` (ids aside)
pub fn round_trips(blocks: &[Value], markdown: &str) -> bool {
    let again = blocks_with(markdown, &Pictures::of(blocks));
    normal_blocks(blocks) == normal_blocks(again.as_array().map(Vec::as_slice).unwrap_or(&[]))
}

/// Gives the new blocks the ids of the old blocks they match (same kind and words), in order, so
/// the editor's blocks keep who they are
pub fn keep_ids(new: &mut Value, old: &[Value]) {
    fn flatten<'a>(blocks: &'a [Value], out: &mut Vec<&'a Value>) {
        for b in blocks {
            out.push(b);
            if let Some(c) = b.get("children").and_then(Value::as_array) {
                flatten(c, out);
            }
        }
    }
    fn key(b: &Value) -> (String, Value) {
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
        // A picture has no words: it is known by its file
        let what = if kind == "image" { b["props"]["url"].clone() } else { normal_inline(b.get("content").unwrap_or(&Value::Null)) };
        (kind.to_string(), what)
    }
    let mut olds = Vec::new();
    flatten(old, &mut olds);
    let mut taken = vec![false; olds.len()];
    let mut from = 0;
    fn walk(list: &mut Value, olds: &[&Value], taken: &mut [bool], from: &mut usize) {
        let Some(items) = list.as_array_mut() else { return };
        for b in items {
            let k = key(b);
            // The next unused old block with the same kind and words, looking ahead first
            let found = (*from..olds.len()).chain(0..*from).find(|&i| !taken[i] && key(olds[i]) == k);
            if let Some(i) = found {
                taken[i] = true;
                *from = i + 1;
                if let Some(id) = olds[i].get("id") {
                    b["id"] = id.clone();
                }
            }
            if let Some(children) = b.get_mut("children") {
                walk(children, olds, taken, from);
            }
        }
    }
    walk(new, &olds, &mut taken, &mut from);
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
        (from..chars.len()).find(|&k| k + c.len() <= chars.len() && chars[k..k + c.len()] == c[..] && k > from && chars[k - 1] != '\\')
    };
    while i < chars.len() {
        // An escaped character is itself
        if chars[i] == '\\' && chars.get(i + 1).is_some_and(|c| "\\*_`~[]#-+. ".contains(*c)) {
            plain.push(chars[i + 1]);
            i += 2;
            continue;
        }
        let styled = [("**", "bold"), ("~~", "strike"), ("`", "code"), ("*", "italic"), ("_", "italic")]
            .into_iter()
            .find_map(|(mark, style)| {
                if !mark.chars().enumerate().all(|(k, c)| chars.get(i + k) == Some(&c)) {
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

/// A box and what follows it, as it is typed, and whether it is ticked
const BOXES: [(&str, bool); 4] = [("[ ] ", false), ("[x] ", true), ("[X] ", true), ("[] ", false)];

fn line_block(line: &str) -> Value {
    let t = line.trim_start();
    for level in [3usize, 2, 1] {
        if let Some(rest) = t.strip_prefix(&format!("{} ", "#".repeat(level))) {
            return block("heading", &[("level", json!(level))], rest);
        }
    }
    for list in ["- ", "* ", "+ "] {
        let Some(after) = t.strip_prefix(list) else { continue };
        for (mark, checked) in BOXES {
            if let Some(rest) = after.strip_prefix(mark) {
                return block("checkListItem", &[("checked", json!(checked))], rest);
            }
        }
    }
    // A box with no list mark is words, never the start of a link further on
    for (mark, _) in BOXES {
        if let Some(rest) = t.strip_prefix(mark) {
            let mut b = block("paragraph", &[], rest);
            if let Some(content) = b["content"].as_array_mut() {
                let plain = content.first().is_some_and(|c| c["type"] == "text" && c["styles"].as_object().is_some_and(serde_json::Map::is_empty));
                if plain {
                    content[0]["text"] = json!(format!("{mark}{}", content[0]["text"].as_str().unwrap_or_default()));
                } else {
                    content.insert(0, json!({ "type": "text", "text": mark, "styles": {} }));
                }
            }
            return b;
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
/// than a block above it becoming its child; an empty line is an empty paragraph
pub fn markdown_to_blocks(markdown: &str) -> Value {
    blocks_with(markdown, &Pictures::default())
}

/// The same, with the pictures its lines may name
fn blocks_with(markdown: &str, pictures: &Pictures) -> Value {
    // (depth, block) for the path from the top to the last block
    let mut top: Vec<Value> = Vec::new();
    let mut path: Vec<usize> = Vec::new();
    for raw in markdown.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if raw.trim().is_empty() {
            // An empty paragraph, as the editor keeps one
            path.clear();
            top.push(block("paragraph", &[], ""));
            path.push(top.len() - 1);
            continue;
        }
        let spaces = raw.chars().take_while(|c| *c == ' ').count();
        let want = spaces / 2;
        let depth = want.min(path.len());
        let b = pictures.block_for(raw).unwrap_or_else(|| line_block(raw));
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
#[cfg(test)]
fn merge(was: &str, now: &str, text: &str) -> String {
    merge_unseen(&[was, text], now, text)
}

/// The text as it reads once it has been through the stored blocks: `* a` is `- a`, `a_b` is
/// `a\_b`. The library's side is always in this form, so what was typed is compared in it too.
fn settled(text: &str, pictures: &Pictures) -> String {
    let blocks = blocks_with(text, pictures);
    let mut lines = Vec::new();
    match blocks_to_markdown(blocks.as_array().map_or(&[], Vec::as_slice), 0, &mut lines) {
        Ok(()) => lines.join("\n"),
        Err(_) => text.to_string(),
    }
}

/// The boxed lines of a text: the words, how many before say the same, whether ticked, which line
fn boxes<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<(String, usize, bool, usize)> {
    let mut out: Vec<(String, usize, bool, usize)> = Vec::new();
    for (at, line) in lines.enumerate() {
        if let Some((words, done)) = crate::typed::box_on(line) {
            let nth = out.iter().filter(|b| b.0 == words).count();
            out.push((words, nth, done, at));
        }
    }
    out
}

/// `merge`, with every text whose lines the editor has seen; the first is the one it began from
fn merge_unseen(seen: &[&str], now: &str, text: &str) -> String {
    let was = boxes(seen[0].lines());
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    // Boxes ticked (or unticked) meanwhile on the Promises page: only the box is new. A line
    // reworded or taken out here stays so.
    let ticked: Vec<_> = boxes(now.lines()).into_iter().filter(|n| was.iter().any(|w| (&w.0, w.1) == (&n.0, n.1) && w.2 != n.2)).collect();
    let here = boxes(text.split('\n'));
    for (words, nth, done, _) in &ticked {
        let alike: Vec<_> = here.iter().filter(|b| b.0 == *words).collect();
        if let Some(b) = alike.get(*nth).or(alike.last()) {
            lines[b.3] = crate::typed::with_tick(&lines[b.3], *done);
        }
    }
    let seen: std::collections::HashSet<&str> = seen.iter().flat_map(|t| t.lines()).map(str::trim).collect();
    let added: Vec<&str> = now
        .lines()
        .enumerate()
        .filter(|(at, l)| !l.trim().is_empty() && !seen.contains(l.trim()) && !ticked.iter().any(|t| t.3 == *at))
        .map(|(_, l)| l)
        .collect();
    let text = lines.join("\n");
    if added.is_empty() {
        return text;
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
        if text.len() > MOST_BYTES {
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
        let old: Vec<Value> = row
            .as_ref()
            .and_then(|r| serde_json::from_str::<Value>(&r.0).ok())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        let pictures = Pictures::of(&old).and_files(self.data_dir(), meeting_id);
        let was = was.unwrap_or_default();
        let was_settled = settled(was, &pictures);
        let text = if was == current.markdown || was_settled == current.markdown {
            text.to_string()
        } else {
            merge_unseen(&[was, &was_settled, text, &settled(text, &pictures)], &current.markdown, text)
        };
        let text = text.replace("\r\n", "\n");
        if text.trim().is_empty() {
            sqlx::query("DELETE FROM meeting_user_notes WHERE meeting_id = ?")
                .bind(meeting_id)
                .execute(&mut *tx)
                .await?;
        } else {
            let mut blocks = blocks_with(&text, &pictures);
            keep_ids(&mut blocks, &old);
            let blocks = blocks.to_string();
            // What summaries, Ask and copies read never names a picture's file
            let plain = pictures.as_text(&text);
            // As the earlier app counts it: the document and the Markdown together
            if blocks.len() + text.len() > MOST_BYTES {
                return Err(anyhow!("These notes are too long to save."));
            }
            sqlx::query(
                "INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(meeting_id) DO UPDATE SET body_blocks = excluded.body_blocks, body_markdown = excluded.body_markdown, updated_at = excluded.updated_at",
            )
            .bind(meeting_id)
            .bind(&blocks)
            .bind(&plain)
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

/// Ticks the box of the `nth` line with these words in the document, any depth. None when it is
/// not there.
fn tick_block(blocks: &mut [Value], words: &str, nth: &mut usize, done: bool) -> bool {
    for b in blocks {
        let mut alone = b.clone();
        alone["children"] = json!([]);
        let mut line = Vec::new();
        let boxed = blocks_to_markdown(&[alone], 0, &mut line).ok().and_then(|()| {
            // An older paragraph typed as "+ [ ] call" reads "\\+ [ ] call"
            let line = line.first()?;
            crate::typed::box_on(line.strip_prefix('\\').filter(|l| l.starts_with(['+', '-'])).unwrap_or(line))
        });
        if boxed.is_some_and(|(w, _)| w == words) {
            if *nth == 0 {
                if b["type"] == "checkListItem" {
                    b["props"]["checked"] = json!(done);
                    return true;
                }
                let Some(text) = b["content"][0]["text"].as_str().map(|t| crate::typed::with_tick(t, done)) else { return false };
                b["content"][0]["text"] = json!(text);
                return true;
            }
            *nth -= 1;
        }
        if let Some(children) = b.get_mut("children").and_then(Value::as_array_mut) {
            if tick_block(children, words, nth, done) {
                return true;
            }
        }
    }
    false
}

/// Changes one box in a meeting's notes, inside the caller's transaction, and nothing else. False
/// when no such line is there.
pub(crate) async fn tick(tx: &mut crate::edits::Tx, meeting_id: &str, words: &str, nth: usize, done: bool) -> Result<bool> {
    let row: Option<(String, String)> = sqlx::query_as("SELECT body_blocks, body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
        .bind(meeting_id)
        .fetch_optional(&mut **tx)
        .await?;
    let Some((blocks, markdown)) = row else { return Ok(false) };
    let mut left = nth;
    let mut found = false;
    let lines: Vec<String> = markdown
        .split('\n')
        .map(|l| {
            if found || crate::typed::box_on(l).is_none_or(|(w, _)| w != words) {
                return l.to_string();
            }
            if left > 0 {
                left -= 1;
                return l.to_string();
            }
            found = true;
            crate::typed::with_tick(l, done)
        })
        .collect();
    if !found {
        return Ok(false);
    }
    let blocks = match serde_json::from_str::<Value>(&blocks) {
        Ok(Value::Array(mut list)) if !list.is_empty() => {
            if !tick_block(&mut list, words, &mut nth.clone(), done) {
                return Ok(false);
            }
            Value::Array(list).to_string()
        }
        _ => blocks,
    };
    sqlx::query("UPDATE meeting_user_notes SET body_blocks = ?, body_markdown = ?, updated_at = ? WHERE meeting_id = ?")
        .bind(&blocks)
        .bind(lines.join("\n"))
        .bind(now_text())
        .bind(meeting_id)
        .execute(&mut **tx)
        .await?;
    Ok(true)
}

/// Adds bullet lines a recording writes (bookmarks, lost stretches) after notes the person
/// typed, inside the caller's transaction. Lines already there are not added again, and nothing
/// the person wrote is changed: editable notes get the lines through the same Markdown and
/// blocks as typing (keeping block ids); read-only notes get new blocks after theirs. Returns
/// false when nothing was added (or the notes would grow past the limit).
pub(crate) async fn add_lines_after(tx: &mut crate::edits::Tx, meeting_id: &str, lines: &[String]) -> Result<bool> {
    let row: Option<(String, String)> = sqlx::query_as("SELECT body_blocks, body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
        .bind(meeting_id)
        .fetch_optional(&mut **tx)
        .await?;
    let current = read_notes(row.as_ref().map(|r| r.0.as_str()), row.as_ref().map(|r| r.1.as_str()));
    let had: std::collections::HashSet<String> = current
        .markdown
        .lines()
        .chain(row.as_ref().map_or("", |r| r.1.as_str()).lines())
        .map(|l| l.trim().trim_start_matches("- ").to_string())
        .collect();
    let missing: Vec<&String> = lines.iter().filter(|l| !had.contains(l.trim())).collect();
    if missing.is_empty() {
        return Ok(false);
    }
    let added: Vec<String> = missing.iter().map(|l| format!("- {}", escape(l.trim()))).collect();
    let join = |before: &str| {
        let before = before.trim_end_matches('\n');
        if before.is_empty() {
            added.join("\n")
        } else {
            format!("{before}\n{}", added.join("\n"))
        }
    };
    let old: Vec<Value> = row
        .as_ref()
        .and_then(|r| serde_json::from_str::<Value>(&r.0).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let (markdown, blocks) = if current.editable {
        let text = join(&current.markdown);
        let pictures = Pictures::of(&old);
        let mut blocks = blocks_with(&text, &pictures);
        keep_ids(&mut blocks, &old);
        (pictures.as_text(&text), blocks)
    } else {
        // Their document stays as it is, with the new lines after it
        let mut blocks = old;
        blocks.extend(added.iter().map(|l| line_block(l)));
        (join(row.as_ref().map_or("", |r| r.1.as_str())), Value::Array(blocks))
    };
    let blocks = blocks.to_string();
    if blocks.len() + markdown.len() > MOST_BYTES {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(meeting_id) DO UPDATE SET body_blocks = excluded.body_blocks, body_markdown = excluded.body_markdown, updated_at = excluded.updated_at",
    )
    .bind(meeting_id)
    .bind(&blocks)
    .bind(&markdown)
    .bind(now_text())
    .execute(&mut **tx)
    .await?;
    Ok(true)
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

// ===== Saving before quitting =====

/// An editor holds typing not saved yet (it says so through `notes_pending`)
static PENDING: AtomicBool = AtomicBool::new(false);
/// What waits for the editor's save: 0 nothing, 1 quitting, 2 closing the window
static WAITING: AtomicU8 = AtomicU8::new(0);
/// Asks the window to save its notes now
pub const FLUSH_EVENT: &str = "notes-flush";
/// The longest a quit waits for the save
const FLUSH_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// What a held quit or close does once the notes are saved
#[derive(Clone, Copy, PartialEq)]
pub enum Then {
    Quit = 1,
    Close = 2,
}

/// Each wait gets a number, so the timer of a wait already over does nothing
static ROUND: AtomicU64 = AtomicU64::new(0);
/// A quit or close that was held is going on now: it is let through, not held again
static LETTING_QUIT: AtomicBool = AtomicBool::new(false);
static LETTING_CLOSE: AtomicBool = AtomicBool::new(false);

/// Holds a quit or a window closing while the notes hold typing not saved yet: the window is
/// asked to save, then it goes on (after three seconds at most). A quit asked for while a close
/// waits takes its place (never the other way round). True when it was held.
pub fn hold(app: &tauri::AppHandle, then: Then) -> bool {
    match then {
        Then::Quit if LETTING_QUIT.load(Ordering::SeqCst) => return false,
        Then::Close if LETTING_CLOSE.swap(false, Ordering::SeqCst) => return false,
        _ => {}
    }
    if !PENDING.load(Ordering::SeqCst) {
        return false;
    }
    if wait_for(&WAITING, then) != 0 {
        // Already waiting for the save: its timer ends this one too
        return true;
    }
    let round = ROUND.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = tauri::Emitter::emit(app, FLUSH_EVENT, ());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FLUSH_WAIT);
        if ROUND.load(Ordering::SeqCst) == round {
            release(&app);
        }
    });
    true
}

/// Notes what a wait ends in; a quit takes the place of a close, never the other way round.
/// Returns what was waiting before (0: nothing).
fn wait_for(waiting: &AtomicU8, then: Then) -> u8 {
    match then {
        Then::Quit => waiting.swap(Then::Quit as u8, Ordering::SeqCst),
        Then::Close => waiting
            .compare_exchange(0, Then::Close as u8, Ordering::SeqCst, Ordering::SeqCst)
            .unwrap_or_else(|w| w),
    }
}

/// What a wait ends in: the held quit or close goes on. Typing the editor still reports stays
/// pending (a close keeps the app open, so a later quit still asks for it).
fn release(app: &tauri::AppHandle) {
    ROUND.fetch_add(1, Ordering::SeqCst);
    match WAITING.swap(0, Ordering::SeqCst) {
        1 => {
            LETTING_QUIT.store(true, Ordering::SeqCst);
            app.exit(0);
        }
        2 => {
            if let Some(w) = tauri::Manager::get_webview_window(app, crate::recording::commands::MAIN_WINDOW) {
                // The editor goes with the window: nothing of it is pending any more
                PENDING.store(false, Ordering::SeqCst);
                LETTING_CLOSE.store(true, Ordering::SeqCst);
                let _ = w.close();
            }
        }
        _ => {}
    }
}

/// Whether an editor holds typing not saved yet (an update asks before it installs)
pub fn unsaved() -> bool {
    PENDING.load(Ordering::SeqCst)
}

/// The editor has typing not saved yet (true), or has saved it all (false)
#[tauri::command]
pub fn notes_pending(pending: bool) {
    PENDING.store(pending, Ordering::SeqCst);
}

/// The editor saved what it held: a quit or close waiting for it goes on
#[tauri::command]
pub fn notes_flushed(app: tauri::AppHandle) {
    release(&app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::db::tests::{raw, sample_library};

    #[test]
    fn a_quit_asked_for_while_a_close_waits_is_not_lost() {
        let waiting = AtomicU8::new(0);
        assert_eq!(wait_for(&waiting, Then::Close), 0);
        assert_eq!(wait_for(&waiting, Then::Quit), Then::Close as u8);
        assert_eq!(wait_for(&waiting, Then::Close), Then::Quit as u8);
        assert_eq!(waiting.load(Ordering::SeqCst), Then::Quit as u8, "the quit stays");
    }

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

    /// What was typed is what is there when the note is opened again
    #[tokio::test]
    async fn a_note_opens_as_it_was_typed() {
        for typed in [
            "1. Intro\n\n2. Budget\n\n3. Staffing",
            "1. Intro\n- note\n2. Budget",
            "24. Dezember Abgabe",
            "2026. A good year",
            "- [ ] me: send budget_2026_final.xlsx",
            "See https://example.com/a_b_c and __init__",
            "a_b, [draft], 2 * 3 and C:\\new",
            "+ item\n* other\n\tset in\n   three spaces",
            "-  [ ] me: call\n- [ ]\n[]  Lou: ring",
        ] {
            let (_dir, path) = sample_library().await;
            let library = Library::open(&path).await.unwrap();
            library.save_notes(crate::sample::PLANTING, typed, None).await.unwrap();
            let again = library.notes(crate::sample::PLANTING).await.unwrap();
            assert_eq!((again.markdown.as_str(), again.editable), (typed, true));
            // And after a little more is typed, for the summaries and the synced copy too
            let more = format!("{typed}\nLast");
            library.save_notes(crate::sample::PLANTING, &more, Some(&again.markdown)).await.unwrap();
            assert_eq!(library.notes(crate::sample::PLANTING).await.unwrap().markdown, more);
            let (stored,): (String,) = sqlx::query_as("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?").bind(crate::sample::PLANTING).fetch_one(&raw(&path).await).await.unwrap();
            assert_eq!(stored, more);
        }
    }

    #[tokio::test]
    async fn a_line_added_meanwhile_leaves_the_typed_lines_alone() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let typed = "3. a_b_c\n\n4. [draft]";
        library.save_notes(crate::sample::PLANTING, typed, None).await.unwrap();
        library.append_notes(crate::sample::PLANTING, "- From Ask").await.unwrap();
        let more = "3. a_b_c\n\n4. [draft] two";
        let saved = library.save_notes(crate::sample::PLANTING, more, Some(typed)).await.unwrap();
        assert_eq!(saved.markdown, "3. a_b_c\n\n4. [draft] two\n- From Ask");
        library.note_tick(crate::sample::PLANTING, "nothing", 0, true).await.unwrap_err();
    }

    #[test]
    fn a_picture_keeps_its_line_among_typed_ones() {
        let blocks = blocks_with("1. a_b_c\n[image 3f2a9c1b]\n5. five", &Pictures::of(&[json!({ "type": "image", "props": { "url": "asset://localhost/x/note-images/m/3f2a9c1b-1.png" }, "children": [] })]));
        let n = read_notes(Some(&blocks.to_string()), Some("1. a_b_c\n[image]\n5. five"));
        assert_eq!((n.markdown.as_str(), n.editable), ("1. a_b_c\n[image 3f2a9c1b]\n5. five", true));
        // Text that is not this document's is not shown for it
        let n = read_notes(Some(&blocks.to_string()), Some("Something else"));
        assert!(n.markdown.contains("[image 3f2a9c1b]"));
    }

    #[test]
    fn notes_that_came_as_text_alone_are_not_called_uneditable() {
        let n = read_notes(Some("[]"), Some("2. Budget for a_b_c"));
        assert_eq!((n.markdown.as_str(), n.editable, n.reason), ("2. Budget for a_b_c", true, None));
    }

    #[test]
    fn notes_with_a_picture_that_names_no_file_are_shown_and_never_edited() {
        let blocks = json!([
            { "type": "paragraph", "content": [{ "type": "text", "text": "Heron at the pond", "styles": {} }], "children": [] },
            { "type": "image", "props": { "url": "" }, "children": [] }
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

    #[tokio::test]
    async fn typing_on_never_brings_back_or_doubles_a_line_stored_in_another_form() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        library.recording_create("meeting-n9", "Notes test", &now_text(), None).await.unwrap();
        for first in ["snake_case", "[maybe]", "2 * 3", "#tag", "* item", "3. foo", "a_b\r\nc"] {
            library.save_notes("meeting-n9", "", Some(&library.notes("meeting-n9").await.unwrap().markdown)).await.unwrap();
            let one = library.save_notes("meeting-n9", first, Some("")).await.unwrap().markdown;
            let more = format!("{one}\nmore");
            let two = library.save_notes("meeting-n9", &more, Some(&one)).await.unwrap().markdown;
            assert_eq!(two, more, "{first}: typed on");
            let gone = library.save_notes("meeting-n9", "more", Some(&two)).await.unwrap().markdown;
            assert_eq!(gone, "more", "{first}: taken out");
        }
        // A bookmark added meanwhile is still kept
        library.save_notes("meeting-n9", "a_b\n- Bookmark at 0:40", Some("more")).await.unwrap();
        let kept = library.save_notes("meeting-n9", "a_b\nc_d", Some("a_b")).await.unwrap().markdown;
        assert_eq!(kept, "a_b\nc_d\n- Bookmark at 0:40");
    }

    #[test]
    fn a_very_long_line_is_read_quickly() {
        let line = "word ".repeat(100_000);
        let clock = std::time::Instant::now();
        inline_from_markdown(&line);
        assert!(clock.elapsed().as_secs() < 5, "{:?}", clock.elapsed());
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

    /// A document as the earlier app's editor saves it (fictional words): ids, every prop, a
    /// heading's toggle, styles as false and true, and the empty paragraph it always ends with
    fn earlier_document() -> Value {
        json!([
            { "id": "a1", "type": "heading", "props": { "textColor": "default", "backgroundColor": "default", "textAlignment": "left", "level": 2, "isToggleable": false },
              "content": [{ "type": "text", "text": "Pond plan", "styles": {} }], "children": [] },
            { "id": "a2", "type": "paragraph", "props": { "textColor": "default", "backgroundColor": "default", "textAlignment": "left" },
              "content": [
                { "type": "text", "text": "Buy ", "styles": {} },
                { "type": "text", "text": "two", "styles": { "bold": true } },
                { "type": "text", "text": " benches * 2_000 [maybe]", "styles": { "italic": false } }
              ], "children": [] },
            { "id": "a3", "type": "bulletListItem", "props": { "textColor": "default", "backgroundColor": "default", "textAlignment": "left" },
              "content": [{ "type": "text", "text": "Sam", "styles": {} }],
              "children": [
                { "id": "a4", "type": "checkListItem", "props": { "textColor": "default", "backgroundColor": "default", "textAlignment": "left", "checked": true },
                  "content": [{ "type": "text", "text": "quote from the yard", "styles": {} }], "children": [] }
              ] },
            { "id": "a5", "type": "paragraph", "props": { "textColor": "default", "backgroundColor": "default", "textAlignment": "left" },
              "content": [{ "type": "text", "text": "# not a heading, 1. not a list", "styles": {} }], "children": [] },
            { "id": "a6", "type": "paragraph", "props": { "textColor": "default", "backgroundColor": "default", "textAlignment": "left" },
              "content": [{ "type": "text", "text": "1. still not a list", "styles": {} }], "children": [] },
            { "id": "a7", "type": "paragraph", "props": { "textColor": "default", "backgroundColor": "default", "textAlignment": "left" },
              "content": [], "children": [] }
        ])
    }

    #[test]
    fn the_earlier_apps_document_round_trips_exactly_and_keeps_its_ids() {
        let doc = earlier_document();
        let n = read_notes(Some(&doc.to_string()), Some("ignored"));
        assert!(n.editable, "{:?}", n.reason);
        assert_eq!(
            n.markdown,
            "## Pond plan\nBuy **two** benches \\* 2\\_000 \\[maybe\\]\n- Sam\n  - [x] quote from the yard\n\\# not a heading, 1. not a list\n1\\. still not a list\n"
        );
        let mut again = markdown_to_blocks(&n.markdown);
        keep_ids(&mut again, doc.as_array().unwrap());
        assert_eq!(normal_blocks(again.as_array().unwrap()), normal_blocks(doc.as_array().unwrap()));
        let ids: Vec<&str> = again.as_array().unwrap().iter().map(|b| b["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["a1", "a2", "a3", "a5", "a6", "a7"]);
        assert_eq!(again[2]["children"][0]["id"], "a4");
        // A line typed in between keeps the others' ids, and gets one of its own
        let mut edited = markdown_to_blocks(&n.markdown.replacen("- Sam", "Gate first\n- Sam", 1));
        keep_ids(&mut edited, doc.as_array().unwrap());
        assert_eq!(edited[2]["type"], "paragraph");
        assert_ne!(edited[2]["id"], "a3");
        assert_eq!(edited[3]["id"], "a3");
    }

    #[test]
    fn formatting_this_app_does_not_edit_leaves_the_notes_read_only() {
        let with = |f: &dyn Fn(&mut Value)| {
            let mut doc = earlier_document();
            f(&mut doc);
            read_notes(Some(&doc.to_string()), Some("as the earlier app wrote it"))
        };
        for (what, change) in [
            (
                "underline",
                Box::new(|d: &mut Value| d[1]["content"][1]["styles"]["underline"] = json!(true)) as Box<dyn Fn(&mut Value)>,
            ),
            (
                "a text colour",
                Box::new(|d: &mut Value| d[1]["content"][1]["styles"]["textColor"] = json!("red")),
            ),
            (
                "a block colour",
                Box::new(|d: &mut Value| d[0]["props"]["backgroundColor"] = json!("yellow")),
            ),
            (
                "centred",
                Box::new(|d: &mut Value| d[1]["props"]["textAlignment"] = json!("center")),
            ),
            (
                "a mention",
                Box::new(|d: &mut Value| {
                    d[1]["content"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({ "type": "mention", "props": { "user": "Sam" } }))
                }),
            ),
            (
                "a code span with a backtick",
                Box::new(|d: &mut Value| d[1]["content"][1] = json!({ "type": "text", "text": "a`b", "styles": { "code": true } })),
            ),
            (
                "a toggle heading",
                Box::new(|d: &mut Value| d[0]["props"]["isToggleable"] = json!(true)),
            ),
        ] {
            let n = with(&*change);
            assert!(!n.editable, "{what} should not be editable");
            assert_eq!(n.markdown, "as the earlier app wrote it", "{what}");
            assert!(n.reason.unwrap().contains("shown as they are"), "{what}");
        }
    }

    #[tokio::test]
    async fn typing_never_overwrites_a_bookmark_added_meanwhile() {
        // The reported sequence: the editor opens "Agenda"; a bookmark is added; the person types
        // (saved, with the bookmark kept); types on before seeing it; saves again
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        library
            .recording_create("meeting-n2", "Notes test", &now_text(), None)
            .await
            .unwrap();
        library.save_notes("meeting-n2", "Agenda", None).await.unwrap();
        library
            .save_notes("meeting-n2", "Agenda\n- Bookmark at 1:05", Some("Agenda"))
            .await
            .unwrap();
        let first = library.save_notes("meeting-n2", "Agenda\nBenches", Some("Agenda")).await.unwrap();
        assert_eq!(first.markdown, "Agenda\nBenches\n- Bookmark at 1:05");
        // The editor grew from what it sent ("Agenda\nBenches"), not from what came back
        let second = library
            .save_notes("meeting-n2", "Agenda\nBenches first", Some("Agenda\nBenches"))
            .await
            .unwrap();
        assert_eq!(second.markdown, "Agenda\nBenches first\n- Bookmark at 1:05");
        // A line the person removed is not brought back
        let third = library
            .save_notes("meeting-n2", "Benches first", Some("Agenda\nBenches first"))
            .await
            .unwrap();
        assert_eq!(third.markdown, "Benches first\n- Bookmark at 1:05");
    }

    #[tokio::test]
    async fn the_document_counts_toward_the_limit_as_the_earlier_app_counts_it() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        library
            .recording_create("meeting-n3", "Notes test", &now_text(), None)
            .await
            .unwrap();
        // Under the limit as text, over it with the blocks beside it
        let text = "- x\n".repeat(MOST_BYTES / 8);
        assert!(text.len() < MOST_BYTES);
        let err = library.save_notes("meeting-n3", &text, None).await.unwrap_err();
        assert!(err.to_string().contains("too long"));
    }
}
