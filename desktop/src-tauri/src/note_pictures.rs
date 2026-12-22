//! Pictures in My notes (parity, spec F-NOTE-8). A picture is a file of its own in the data folder,
//! `note-images/<meeting>/<random name>`, and an "image" block in the notes' document points at it,
//! both as the earlier app has them, so either app shows the other's pictures.
//!
//! In the editor a picture is a line of its own, `[image 3f2a9c1b]`: the start of its file's name.
//! Saving puts the picture's own block back in that place, with everything the earlier app keeps
//! in it (a caption, a width). The Markdown that summaries, Ask, copies and exports read says only
//! `[image]`: never a path, and never the file's name.
//!
//! A file is only ever read from, or written into, this app's `note-images` folder, whatever
//! address a document holds.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use base64::Engine as _;
use serde_json::{json, Value};

use crate::library::Library;

pub const FOLDER: &str = "note-images";
/// What stands for a picture wherever notes are read as text
pub const IN_TEXT: &str = "[image]";
/// The largest picture kept
pub const MOST_BYTES: usize = 20 * 1024 * 1024;
const LABEL_LENGTH: usize = 8;

/// The kind of picture the bytes are, by how they begin; None for anything that is not one of the
/// four kinds a note can hold, whatever its name says
pub fn kind_of(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "image/png"))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(("jpg", "image/jpeg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("gif", "image/gif"))
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

fn plain_name(part: &str) -> bool {
    !part.is_empty() && !part.starts_with('.') && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()))
            .flatten();
        match code {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The folder and file an address names inside a `note-images` folder; None for any other address
fn place_in_notes(url: &str) -> Option<(String, String)> {
    let path = percent_decoded(url).replace('\\', "/");
    let (_, within) = path.rsplit_once(&format!("/{FOLDER}/"))?;
    let (key, file) = within.split_once('/')?;
    (plain_name(key) && plain_name(file)).then(|| (key.to_string(), file.to_string()))
}

/// What a picture is called in the editor: the start of its file's name
fn label_of(url: &str) -> Option<String> {
    let path = percent_decoded(url).replace('\\', "/");
    let stem = path.rsplit('/').next()?.split(['.', '?', '#']).next()?;
    let label: String = stem
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(LABEL_LENGTH)
        .collect::<String>()
        .to_ascii_lowercase();
    (!label.is_empty()).then_some(label)
}

/// The line that stands for an image block in the editor; None when its address names nothing
pub fn line_for(block: &Value) -> Option<String> {
    Some(format!("[image {}]", label_of(block["props"]["url"].as_str()?)?))
}

/// The label on a line that is a picture's
fn label_on(line: &str) -> Option<&str> {
    let label = line.trim().strip_prefix("[image ")?.strip_suffix(']')?;
    ((1..=LABEL_LENGTH).contains(&label.len()) && label.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())).then_some(label)
}

/// The pictures a note's lines may name: those in its document, and files added since
#[derive(Default)]
pub struct Pictures(Vec<(String, Value)>);

impl Pictures {
    /// The pictures a document holds, at any depth
    pub fn of(blocks: &[Value]) -> Pictures {
        fn walk(blocks: &[Value], out: &mut Vec<(String, Value)>) {
            for b in blocks {
                if b["type"] == "image" {
                    if let Some(label) = b["props"]["url"].as_str().and_then(label_of) {
                        out.push((label, b.clone()));
                    }
                }
                walk(b["children"].as_array().map(Vec::as_slice).unwrap_or(&[]), out);
            }
        }
        let mut found = Vec::new();
        walk(blocks, &mut found);
        Pictures(found)
    }

    /// And the files in the meeting's own picture folder: one just added, or one whose line was
    /// taken out and put back
    pub fn and_files(mut self, data_dir: &Path, meeting_id: &str) -> Pictures {
        if !plain_name(meeting_id) {
            return self;
        }
        let folder = data_dir.join(FOLDER).join(meeting_id);
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let named = entry.file_name().to_str().is_some_and(plain_name);
            if named && entry.file_type().is_ok_and(|t| t.is_file()) {
                let url = address(&path);
                if let Some(label) = label_of(&url) {
                    self.0.push((label, new_block(&url)));
                }
            }
        }
        self
    }

    /// The block for a line that names a picture known here, with an id of its own and nothing
    /// under it yet
    pub fn block_for(&self, line: &str) -> Option<Value> {
        let label = label_on(line)?;
        let mut block = self.0.iter().find(|(l, _)| l == label)?.1.clone();
        block["id"] = json!(uuid::Uuid::new_v4().to_string());
        block["children"] = json!([]);
        Some(block)
    }

    /// The text as anything but the editor reads it: each picture's line says `[image]`
    pub fn as_text(&self, markdown: &str) -> String {
        let lines = markdown.split('\n').map(|line| {
            if self.block_for(line).is_some() {
                let indent = line.len() - line.trim_start().len();
                format!("{}{IN_TEXT}", &line[..indent])
            } else {
                line.to_string()
            }
        });
        lines.collect::<Vec<_>>().join("\n")
    }
}

/// An image block as the earlier app's editor makes one. No name: nothing about where the picture
/// came from is kept.
fn new_block(url: &str) -> Value {
    json!({
        "type": "image",
        "props": { "backgroundColor": "default", "textAlignment": "left", "name": "", "url": url, "caption": "", "showPreview": true },
        "children": [],
    })
}

/// The address the earlier app's window loads the file from (Tauri's asset protocol)
fn address(path: &Path) -> String {
    let start = if cfg!(windows) {
        "http://asset.localhost/"
    } else {
        "asset://localhost/"
    };
    let mut out = String::from(start);
    for b in path.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Keeps a picture for a meeting's notes under a random name; returns the file. In plain words why
/// not, for the person.
pub fn keep(data_dir: &Path, meeting_id: &str, bytes: &[u8]) -> std::result::Result<PathBuf, String> {
    if bytes.is_empty() {
        return Err("That picture is empty.".into());
    }
    if bytes.len() > MOST_BYTES {
        return Err("That picture is larger than 20 MB, which is the most a note can hold.".into());
    }
    let Some((ending, _)) = kind_of(bytes) else {
        return Err("Only PNG, JPEG, GIF and WebP pictures can go into notes.".into());
    };
    if !plain_name(meeting_id) {
        return Err("The picture could not be added to this meeting.".into());
    }
    let folder = data_dir.join(FOLDER).join(meeting_id);
    let file = folder.join(format!("{}.{ending}", uuid::Uuid::new_v4()));
    let written = std::fs::create_dir_all(&folder)
        .context("make the folder")
        .and_then(|()| crate::recording::files::write_atomic(&file, bytes));
    written.map_err(|e| {
        eprintln!("notes: a picture was not saved: {e:#}");
        "The picture could not be saved. The disk may be full.".to_string()
    })?;
    Ok(file)
}

/// Removes the pictures of a meeting being deleted, then their folder if that empties it. Only the
/// four kinds of picture under plain names; nothing through a link; anything else stays. How many
/// could not be removed.
pub fn remove_all(data_dir: &Path, meeting_id: &str) -> usize {
    let home = data_dir.join(FOLDER);
    let folder = home.join(meeting_id);
    if !plain_name(meeting_id) || crate::retention::files::is_link(&home) || crate::retention::files::is_link(&folder) {
        return 0;
    }
    let mut left = 0;
    for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let ending = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        let ours = entry.file_name().to_str().is_some_and(plain_name)
            && entry.file_type().is_ok_and(|t| t.is_file())
            && matches!(ending.as_deref(), Some("png" | "jpg" | "jpeg" | "gif" | "webp"));
        if ours && std::fs::remove_file(&path).is_err() {
            left += 1;
        }
    }
    let _ = std::fs::remove_dir(&folder);
    left
}

/// A picture's bytes and kind, from this app's own folder only
fn read_picture(data_dir: &Path, block: &Value) -> Option<(Vec<u8>, &'static str)> {
    let (key, file) = place_in_notes(block["props"]["url"].as_str()?)?;
    let home = data_dir.join(FOLDER).canonicalize().ok()?;
    // A link that leads out of the folder is not followed
    let path = home.join(key).join(file).canonicalize().ok()?;
    if !path.starts_with(&home) || std::fs::metadata(&path).ok()?.len() > MOST_BYTES as u64 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let (_, mime) = kind_of(&bytes)?;
    Some((bytes, mime))
}

impl Library {
    /// The folder the library is in, where its pictures are too
    pub(crate) fn data_dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }

    async fn pictures(&self, meeting_id: &str) -> Result<Pictures> {
        let row: Option<(String,)> = sqlx::query_as("SELECT body_blocks FROM meeting_user_notes WHERE meeting_id = ?")
            .bind(meeting_id)
            .fetch_optional(self.writer().await?)
            .await?;
        let blocks = row.and_then(|(b,)| serde_json::from_str::<Vec<Value>>(&b).ok()).unwrap_or_default();
        Ok(Pictures::of(&blocks).and_files(self.data_dir(), meeting_id))
    }

    /// Keeps a picture for the notes of a meeting made on this computer; returns its line for the
    /// editor, or in plain words why not. The notes themselves change when the editor saves.
    pub async fn add_note_picture(&self, meeting_id: &str, bytes: Vec<u8>) -> Result<std::result::Result<String, String>> {
        let meeting: Option<(Option<String>,)> =
            sqlx::query_as("SELECT origin_device FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
                .bind(meeting_id)
                .fetch_optional(self.writer().await?)
                .await?;
        match meeting {
            None => return Ok(Err("That meeting is no longer in the library.".into())),
            Some((Some(origin),)) if !origin.is_empty() => {
                return Ok(Err("This meeting was recorded on another device; change its notes there.".into()))
            }
            Some(_) => {}
        }
        let (dir, id) = (self.data_dir().to_path_buf(), meeting_id.to_string());
        let kept = tokio::task::spawn_blocking(move || keep(&dir, &id, &bytes)).await?;
        Ok(kept.map(|file| line_for(&new_block(&address(&file))).expect("a random name has letters")))
    }

    /// The picture a line in the notes names, for the window to show; None when it is not there
    pub async fn note_picture(&self, meeting_id: &str, line: &str) -> Result<Option<String>> {
        let Some(block) = self.pictures(meeting_id).await?.block_for(line) else {
            return Ok(None);
        };
        let dir = self.data_dir().to_path_buf();
        let read = tokio::task::spawn_blocking(move || read_picture(&dir, &block)).await?;
        Ok(read.map(|(bytes, mime)| format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))))
    }
}

fn library(state: &tauri::State<'_, crate::State>) -> Result<std::sync::Arc<Library>, String> {
    state.0.as_ref().cloned().map_err(Clone::clone)
}

/// Adds a picture (base64) to a meeting's pictures; returns the line that stands for it
#[tauri::command]
pub async fn notes_add_picture(state: tauri::State<'_, crate::State>, meeting_id: String, data: String) -> Result<String, String> {
    // Refused before it is decoded: base64 is a third longer than what it holds
    if data.len() > MOST_BYTES / 3 * 4 + 8 {
        return Err("That picture is larger than 20 MB, which is the most a note can hold.".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| "The picture could not be read.".to_string())?;
    library(&state)?.add_note_picture(&meeting_id, bytes).await.map_err(|e| {
        eprintln!("notes: a picture was not added: {e:#}");
        "The picture could not be added.".to_string()
    })?
}

/// Adds a picture file dropped on the window. Read only as far as a picture may be large, and kept
/// only when its bytes are a picture's.
#[tauri::command]
pub async fn notes_add_picture_file(state: tauri::State<'_, crate::State>, meeting_id: String, path: String) -> Result<String, String> {
    let bytes = tokio::task::spawn_blocking(move || read_file(Path::new(&path)))
        .await
        .map_err(|e| e.to_string())??;
    library(&state)?.add_note_picture(&meeting_id, bytes).await.map_err(|e| {
        eprintln!("notes: a dropped picture was not added: {e:#}");
        "The picture could not be added.".to_string()
    })?
}

fn read_file(path: &Path) -> std::result::Result<Vec<u8>, String> {
    use std::io::Read;
    let unread = |_| "The picture could not be read.".to_string();
    if !std::fs::metadata(path).map_err(unread)?.is_file() {
        return Err("Only PNG, JPEG, GIF and WebP pictures can go into notes.".into());
    }
    let mut bytes = Vec::new();
    // One byte more than allowed is enough to know it is too large
    let file = std::fs::File::open(path).map_err(unread)?;
    file.take(MOST_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(unread)?;
    Ok(bytes)
}

/// The picture a line in the notes names, as a data address; none when its file is not there
#[tauri::command]
pub async fn notes_picture(state: tauri::State<'_, crate::State>, meeting_id: String, line: String) -> Result<Option<String>, String> {
    library(&state)?.note_picture(&meeting_id, &line).await.map_err(|e| {
        eprintln!("notes: a picture was not read: {e:#}");
        "The picture could not be read.".to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::read_notes;
    use crate::recording::db::tests::{raw, sample_library};
    use crate::writes::now_text;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n made up";

    /// An image block as the earlier app saved it, with a caption and a width (fictional)
    fn earlier_picture() -> Value {
        json!({ "id": "p1", "type": "image", "props": {
            "textAlignment": "center", "backgroundColor": "default", "name": "heron.png",
            "url": "asset://localhost/%2Fmade%20up%2Fnote-images%2Fmeeting-1%2F3f2a9c1b-0000-4000-8000-000000000000.png",
            "caption": "Heron", "showPreview": true, "previewWidth": 320 }, "children": [] })
    }

    fn words(id: &str, text: &str) -> Value {
        json!({ "id": id, "type": "paragraph", "props": {}, "content": [{ "type": "text", "text": text, "styles": {} }], "children": [] })
    }

    #[test]
    fn only_the_four_kinds_of_picture_are_kept_whatever_the_name_says() {
        let dir = tempfile::tempdir().unwrap();
        for (bytes, ending) in [
            (PNG, "png"),
            (&b"\xff\xd8\xff\xe0 made up"[..], "jpg"),
            (&b"GIF89a made up"[..], "gif"),
            (&b"RIFF\0\0\0\0WEBPVP8 "[..], "webp"),
        ] {
            let file = keep(dir.path(), "meeting-1", bytes).unwrap();
            assert_eq!(file.extension().unwrap(), ending);
            assert_eq!(file.parent().unwrap(), dir.path().join("note-images/meeting-1"));
            assert_eq!(std::fs::read(file).unwrap(), bytes);
        }
        let no = |bytes: &[u8]| keep(dir.path(), "meeting-1", bytes).unwrap_err();
        assert!(no(b"<svg xmlns='x'/>").contains("PNG, JPEG, GIF and WebP"));
        assert!(no(b"%PDF-1.7").contains("PNG, JPEG, GIF and WebP"));
        assert!(no(b"").contains("empty"));
        let mut large = PNG.to_vec();
        large.resize(MOST_BYTES, 0);
        assert!(keep(dir.path(), "meeting-1", &large).is_ok(), "20 MB exactly");
        large.push(0);
        assert!(no(&large).contains("20 MB"));
        for id in ["", "..", "../elsewhere", "a/b", ".hidden"] {
            assert!(keep(dir.path(), id, PNG).is_err(), "{id:?} is not a folder's name");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "nothing written elsewhere");
    }

    #[test]
    fn notes_with_the_earlier_apps_picture_are_edited_and_keep_all_of_it() {
        let doc = vec![words("a", "By the reeds"), earlier_picture(), words("b", "Then lunch")];
        let n = read_notes(Some(&json!(doc).to_string()), Some("ignored"));
        assert!(n.editable, "{:?}", n.reason);
        assert_eq!(n.markdown, "By the reeds\n[image 3f2a9c1b]\nThen lunch");
        let pictures = Pictures::of(&doc);
        assert_eq!(pictures.as_text(&n.markdown), "By the reeds\n[image]\nThen lunch");
        let back = pictures.block_for("[image 3f2a9c1b]").unwrap();
        assert_eq!(back["props"], earlier_picture()["props"]);
        // Words that only look like a picture stay words
        assert!(pictures.block_for("[image pond]").is_none());
        assert!(pictures.block_for("see [image 3f2a9c1b]").is_none());
        assert_eq!(pictures.as_text("[image pond]"), "[image pond]");
    }

    #[test]
    fn two_pictures_that_cannot_be_told_apart_leave_the_notes_read_only() {
        let mut other = earlier_picture();
        other["props"]["caption"] = json!("Another heron");
        let n = read_notes(Some(&json!([earlier_picture(), other]).to_string()), Some("[image]\n[image]"));
        assert!(!n.editable);
        assert_eq!(n.markdown, "[image]\n[image]");
    }

    #[tokio::test]
    async fn a_picture_added_is_saved_as_the_earlier_app_has_it_and_no_path_is_in_the_text() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let id = "meeting-pictures";
        library.recording_create(id, "Pond", &now_text(), None).await.unwrap();
        let line = library.add_note_picture(id, PNG.to_vec()).await.unwrap().unwrap();
        let text = format!("- Heron\n  {line}\nLunch");
        let saved = library.save_notes(id, &text, None).await.unwrap();
        assert_eq!(saved.markdown, text);
        let pool = raw(&path).await;
        let read = || async {
            sqlx::query_as::<_, (String, String)>(
                "SELECT body_blocks, body_markdown FROM meeting_user_notes WHERE meeting_id = 'meeting-pictures'",
            )
            .fetch_one(&pool)
            .await
            .unwrap()
        };
        let (blocks, markdown) = read().await;
        assert_eq!(markdown, "- Heron\n  [image]\nLunch");
        let blocks: Value = serde_json::from_str(&blocks).unwrap();
        let picture = &blocks[0]["children"][0];
        assert_eq!(picture["type"], "image");
        let url = picture["props"]["url"].as_str().unwrap();
        assert!(
            url.contains("asset") && url.contains("note-images%2Fmeeting-pictures%2F") || cfg!(windows),
            "{url}"
        );
        assert_eq!(picture["props"]["name"], "", "nothing about where it came from");
        // Read again it is the same, and typing on keeps the picture and its id
        assert_eq!(library.notes(id).await.unwrap().markdown, text);
        let typed = format!("{text}\nWalk home");
        library.save_notes(id, &typed, Some(&text)).await.unwrap();
        let again: Value = serde_json::from_str(&read().await.0).unwrap();
        assert_eq!(again[0]["children"][0]["id"], picture["id"]);
        // A bookmark a recording adds keeps the picture, and the text still says only [image]
        let mut tx = library.writer().await.unwrap().begin_with("BEGIN IMMEDIATE").await.unwrap();
        crate::notes::add_lines_after(&mut tx, id, &["Bookmark at 0:40".to_string()])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (blocks, markdown) = read().await;
        assert_eq!(markdown, "- Heron\n  [image]\nLunch\nWalk home\n- Bookmark at 0:40");
        assert!(blocks.contains("note-images"));
        // Shown from its own folder
        let shown = library.note_picture(id, &line).await.unwrap().unwrap();
        assert!(shown.starts_with("data:image/png;base64,"));
        // Its line taken out and put back finds it again
        let now = library.notes(id).await.unwrap().markdown;
        let out = library.save_notes(id, "Lunch", Some(&now)).await.unwrap();
        assert!(!read().await.0.contains("note-images"));
        library
            .save_notes(id, &format!("Lunch\n{line}"), Some(&out.markdown))
            .await
            .unwrap();
        assert_eq!(read().await.1, "Lunch\n[image]");
    }

    #[tokio::test]
    async fn a_picture_is_not_added_to_another_devices_meeting() {
        let (dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        library.recording_create("meeting-far", "Far", &now_text(), None).await.unwrap();
        sqlx::query("UPDATE meetings SET origin_device = 'other' WHERE id = 'meeting-far'")
            .execute(&raw(&path).await)
            .await
            .unwrap();
        assert!(library.add_note_picture("meeting-far", PNG.to_vec()).await.unwrap().is_err());
        assert!(library.add_note_picture("meeting-gone", PNG.to_vec()).await.unwrap().is_err());
        assert!(!dir.path().join(FOLDER).exists());
    }

    #[test]
    fn a_dropped_file_is_read_whole_and_never_much_past_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("heron.png");
        std::fs::write(&file, PNG).unwrap();
        assert_eq!(read_file(&file).unwrap(), PNG);
        std::fs::File::create(&file).unwrap().set_len(MOST_BYTES as u64 + 5000).unwrap();
        let bytes = read_file(&file).unwrap();
        assert_eq!(bytes.len(), MOST_BYTES + 1);
        assert!(keep(dir.path(), "meeting-1", &bytes).unwrap_err().contains("20 MB"));
        assert!(read_file(dir.path()).is_err(), "a folder");
        assert!(read_file(&dir.path().join("gone.png")).is_err());
        std::fs::write(&file, b"only text").unwrap();
        assert!(keep(dir.path(), "meeting-1", &read_file(&file).unwrap())
            .unwrap_err()
            .contains("Only PNG"));
    }

    #[test]
    fn a_picture_is_never_read_from_outside_the_pictures_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("private.png"), PNG).unwrap();
        keep(dir.path(), "meeting-1", PNG).unwrap();
        let at = |url: &str| read_picture(dir.path(), &json!({ "props": { "url": url } }));
        assert!(at("file:///made-up/private.png").is_none());
        assert!(at("https://example.org/heron.png").is_none());
        assert!(at("asset://localhost/note-images/../private.png").is_none());
        assert!(at("asset://localhost/x%2Fnote-images%2Fmeeting-1%2F..%2F..%2Fprivate.png").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("private.png"), dir.path().join("note-images/meeting-1/link.png")).unwrap();
            assert!(
                at("asset://localhost/x/note-images/meeting-1/link.png").is_none(),
                "a link that leads out"
            );
        }
    }
}
