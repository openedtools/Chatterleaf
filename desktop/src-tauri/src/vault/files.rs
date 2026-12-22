//! Every kind of vault file, read and written in the exact shape sync-format.md gives (sections 5
//! to 9b and 12): notes, transcript sidecars, people, folders, the marker, filing files, device
//! files and deletion marks, plus the folder directory names. A canonical file read and written
//! back is byte for byte the same; unknown keys and body text are kept.

use serde::{Deserialize, Serialize};

use super::text::{self, compose, split, Fm, Invalid, Parsed, LEVEL};

fn no<T>(why: &'static str) -> Parsed<T> {
    Err(Invalid(why))
}

fn need_text(map: &Fm, key: &'static str) -> Parsed<String> {
    match map.field(key) {
        Some(Fm::Text(s)) => Ok(s.clone()),
        _ => no("a required text field is missing"),
    }
}

fn maybe_text(map: &Fm, key: &str) -> Parsed<Option<String>> {
    match map.field(key) {
        None | Some(Fm::Null) => Ok(None),
        Some(Fm::Text(s)) => Ok(Some(s.clone())),
        _ => no("a field must be text or null"),
    }
}

fn need_int(map: &Fm, key: &str) -> Parsed<i64> {
    map.field(key).and_then(Fm::as_int).ok_or(Invalid("a required number is missing"))
}

// ===== Notes (section 6) =====

#[derive(Debug, Clone, PartialEq)]
pub struct Speaker {
    pub slot: i64,
    pub name: String,
    pub person: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptLink {
    pub file: String,
    pub sha256: String,
    pub segments: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SummaryInfo {
    pub status: String,
    pub generated_at: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub retention: String,
    pub expires: Option<String>,
    pub state: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub created: String,
    pub updated: String,
    pub updated_by: String,
    pub rev: i64,
    pub started: Option<String>,
    pub ended: Option<String>,
    pub duration_s: Option<i64>,
    pub language: Option<String>,
    pub source: String,
    pub mode: String,
    pub speakers: Vec<Speaker>,
    pub transcript: Option<TranscriptLink>,
    pub summary: Option<SummaryInfo>,
    pub audio: Audio,
    /// Keys this app does not know, in their order (and `kind`, `legacy_id`)
    pub other: Vec<(String, Fm)>,
    pub body: String,
}

const NOTE_ORDER: [&str; 17] = [
    "quire", "id", "title", "created", "updated", "updated_by", "rev", "started", "ended", "duration_s", "language", "source", "mode",
    "speakers", "transcript", "summary", "audio",
];

impl Note {
    pub fn entries(&self) -> Vec<(String, Fm)> {
        let speakers = Fm::List(
            self.speakers
                .iter()
                .map(|s| Fm::Map(vec![("slot".into(), Fm::Int(s.slot)), ("name".into(), Fm::text(&s.name)), ("person".into(), Fm::maybe(s.person.as_deref()))]))
                .collect(),
        );
        let transcript = match &self.transcript {
            None => Fm::Null,
            Some(t) => Fm::Map(vec![("file".into(), Fm::text(&t.file)), ("sha256".into(), Fm::text(&t.sha256)), ("segments".into(), Fm::Int(t.segments))]),
        };
        let summary = match &self.summary {
            None => Fm::Null,
            Some(s) => Fm::Map(vec![
                ("status".into(), Fm::text(&s.status)),
                ("generated_at".into(), Fm::maybe(s.generated_at.as_deref())),
                ("model".into(), Fm::maybe(s.model.as_deref())),
            ]),
        };
        // Audio is never put in the vault by this app, so its file fields are always null
        let audio = Fm::Map(vec![
            ("retention".into(), Fm::text(&self.audio.retention)),
            ("expires".into(), Fm::maybe(self.audio.expires.as_deref())),
            ("state".into(), Fm::text(&self.audio.state)),
            ("deleted_at".into(), Fm::maybe(self.audio.deleted_at.as_deref())),
            ("file".into(), Fm::Null),
            ("sha256".into(), Fm::Null),
            ("bytes".into(), Fm::Null),
        ]);
        let mut out = vec![
            ("quire".to_string(), Fm::Int(LEVEL)),
            ("id".to_string(), Fm::text(&self.id)),
            ("title".to_string(), Fm::text(&self.title)),
            ("created".to_string(), Fm::text(&self.created)),
            ("updated".to_string(), Fm::text(&self.updated)),
            ("updated_by".to_string(), Fm::text(&self.updated_by)),
            ("rev".to_string(), Fm::Int(self.rev)),
            ("started".to_string(), Fm::maybe(self.started.as_deref())),
            ("ended".to_string(), Fm::maybe(self.ended.as_deref())),
            ("duration_s".to_string(), Fm::int(self.duration_s)),
            ("language".to_string(), Fm::maybe(self.language.as_deref())),
            ("source".to_string(), Fm::text(&self.source)),
            ("mode".to_string(), Fm::text(&self.mode)),
            ("speakers".to_string(), speakers),
            ("transcript".to_string(), transcript),
            ("summary".to_string(), summary),
            ("audio".to_string(), audio),
        ];
        out.extend(self.other.iter().cloned());
        out
    }

    pub fn render(&self) -> String {
        compose(&self.entries(), &self.body)
    }

    /// The hash of everything but `updated`, `updated_by` and `rev` (section 11)
    pub fn content_key(&self) -> String {
        let plain = Note { updated: String::new(), updated_by: String::new(), rev: 0, ..self.clone() };
        text::sha256(plain.render().as_bytes())
    }

    pub fn other_text(&self, key: &str) -> Option<&str> {
        self.other.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_text())
    }

    pub fn parse(source: &str) -> Parsed<Note> {
        if source.len() > text::NOTE_LIMIT {
            return no("the note is too large");
        }
        let (entries, body) = split(source)?;
        let map = Fm::Map(entries.clone());
        if map.field("quire").and_then(Fm::as_int) != Some(LEVEL) {
            return no("not a version 1 note");
        }
        let id = need_text(&map, "id")?;
        if !text::is_ulid(&id) {
            return no("the id is not a ULID");
        }
        let Some(Fm::List(raw_speakers)) = map.field("speakers") else { return no("speakers must be a list") };
        let mut speakers = Vec::with_capacity(raw_speakers.len());
        for s in raw_speakers {
            speakers.push(Speaker { slot: need_int(s, "slot")?, name: need_text(s, "name")?, person: maybe_text(s, "person")? });
        }
        let transcript = match map.field("transcript") {
            None | Some(Fm::Null) => None,
            Some(t) => {
                let sha256 = need_text(t, "sha256")?;
                if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return no("the transcript's sha256 is not a hash");
                }
                Some(TranscriptLink { file: need_text(t, "file")?, sha256, segments: need_int(t, "segments")? })
            }
        };
        let summary = match map.field("summary") {
            None | Some(Fm::Null) => None,
            Some(s) => Some(SummaryInfo { status: need_text(s, "status")?, generated_at: maybe_text(s, "generated_at")?, model: maybe_text(s, "model")? }),
        };
        let Some(a) = map.field("audio") else { return no("audio is missing") };
        let audio = Audio { retention: need_text(a, "retention")?, expires: maybe_text(a, "expires")?, state: need_text(a, "state")?, deleted_at: maybe_text(a, "deleted_at")? };
        let duration_s = match map.field("duration_s") {
            None | Some(Fm::Null) => None,
            Some(Fm::Int(n)) => Some(*n),
            _ => return no("duration_s must be a whole number or null"),
        };
        Ok(Note {
            title: need_text(&map, "title")?,
            created: need_text(&map, "created")?,
            updated: need_text(&map, "updated")?,
            updated_by: need_text(&map, "updated_by")?,
            rev: need_int(&map, "rev")?,
            started: maybe_text(&map, "started")?,
            ended: maybe_text(&map, "ended")?,
            duration_s,
            language: maybe_text(&map, "language")?,
            source: need_text(&map, "source")?,
            mode: need_text(&map, "mode")?,
            id,
            speakers,
            transcript,
            summary,
            audio,
            other: entries.into_iter().filter(|(k, _)| !NOTE_ORDER.contains(&k.as_str())).collect(),
            body,
        })
    }
}

/// The generated summary and the person's own notes in a note's body. Text under no heading
/// counts as notes, as the iPhone reads it.
pub fn body_parts(body: &str) -> (Option<String>, Option<String>) {
    let mut summary: Vec<&str> = Vec::new();
    let mut notes: Vec<&str> = Vec::new();
    let mut in_summary = false;
    for line in body.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line == "## Summary" {
            in_summary = true;
        } else if line == "## Notes" {
            in_summary = false;
        } else if in_summary {
            summary.push(line);
        } else {
            notes.push(line);
        }
    }
    let tidy = |lines: Vec<&str>| {
        let joined = lines.join("\n");
        let t = joined.trim();
        (!t.is_empty()).then(|| t.to_string())
    };
    (tidy(summary), tidy(notes))
}

/// A part's own `## Summary` or `## Notes` line would be read back as where that part starts, so
/// it goes one heading lower
fn own_headings_lower(part: &str) -> String {
    let lower = |line: &str| match line.trim_end_matches(['\r', '\n']) {
        "## Summary" | "## Notes" => format!("#{line}"),
        _ => line.to_string(),
    };
    part.split_inclusive('\n').map(lower).collect()
}

/// `## Summary` then `## Notes`, each as stored and ending in one line break
pub fn compose_body(summary: Option<&str>, notes: Option<&str>) -> String {
    let mut body = String::new();
    for (heading, part) in [("Summary", summary), ("Notes", notes)] {
        if let Some(p) = part.filter(|p| !p.trim().is_empty()) {
            body.push_str("\n## ");
            body.push_str(heading);
            body.push_str("\n\n");
            body.push_str(&own_headings_lower(p));
            if !p.ends_with('\n') {
                body.push('\n');
            }
        }
    }
    body
}

// ===== Transcript sidecars (section 7) =====

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub speaker: Option<i64>,
    pub text: String,
}

/// The sidecar's bytes: lines sorted by start (then id), one per row
pub fn render_sidecar(note_id: &str, lines: &[Line]) -> String {
    let mut sorted: Vec<&Line> = lines.iter().collect();
    sorted.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.id.cmp(&b.id)));
    let mut out = String::from("{\n  \"quire\": ");
    out.push_str(&LEVEL.to_string());
    out.push_str(",\n  \"note_id\": ");
    out.push_str(&serde_json::to_string(note_id).unwrap_or_default());
    out.push_str(",\n  \"segments\": [");
    if sorted.is_empty() {
        out.push_str("]\n}\n");
        return out;
    }
    for (n, line) in sorted.iter().enumerate() {
        out.push_str(if n == 0 { "\n    " } else { ",\n    " });
        let clean = Line { text: text::nfc(&line.text), ..(*line).clone() };
        out.push_str(&serde_json::to_string(&clean).unwrap_or_default());
    }
    out.push_str("\n  ]\n}\n");
    out
}

/// `<id>.<first 8 of its hash>.transcript.json`
pub fn sidecar_name(note_id: &str, sha256: &str) -> String {
    format!("{note_id}.{}.transcript.json", sha256.get(..8).unwrap_or(sha256))
}

#[derive(Deserialize)]
struct SidecarShape {
    quire: i64,
    note_id: String,
    segments: Vec<Line>,
}

pub fn parse_sidecar(source: &str) -> Parsed<(String, Vec<Line>)> {
    if source.len() > text::SIDECAR_LIMIT {
        return no("the transcript file is too large");
    }
    let shape: SidecarShape = serde_json::from_str(source).map_err(|_| Invalid("the transcript file does not parse"))?;
    if shape.quire != LEVEL || !text::is_ulid(&shape.note_id) {
        return no("not a version 1 transcript file");
    }
    Ok((shape.note_id, shape.segments))
}

// ===== People (section 8) =====

#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub created: String,
    pub updated: String,
    pub updated_by: String,
    pub rev: i64,
    pub merged_into: Option<String>,
    pub other: Vec<(String, Fm)>,
    pub body: String,
}

const PERSON_ORDER: [&str; 9] = ["quire", "id", "name", "aliases", "created", "updated", "updated_by", "rev", "merged_into"];

impl Person {
    pub fn render(&self) -> String {
        let mut entries = vec![
            ("quire".to_string(), Fm::Int(LEVEL)),
            ("id".to_string(), Fm::text(&self.id)),
            ("name".to_string(), Fm::text(&self.name)),
            ("aliases".to_string(), Fm::List(self.aliases.iter().map(|a| Fm::text(a)).collect())),
            ("created".to_string(), Fm::text(&self.created)),
            ("updated".to_string(), Fm::text(&self.updated)),
            ("updated_by".to_string(), Fm::text(&self.updated_by)),
            ("rev".to_string(), Fm::Int(self.rev)),
            ("merged_into".to_string(), Fm::maybe(self.merged_into.as_deref())),
        ];
        entries.extend(self.other.iter().cloned());
        compose(&entries, &self.body)
    }

    pub fn content_key(&self) -> String {
        let plain = Person { updated: String::new(), updated_by: String::new(), rev: 0, ..self.clone() };
        text::sha256(plain.render().as_bytes())
    }

    pub fn parse(source: &str) -> Parsed<Person> {
        if source.len() > text::PERSON_LIMIT {
            return no("the person file is too large");
        }
        let (entries, body) = split(source)?;
        let map = Fm::Map(entries.clone());
        let id = need_text(&map, "id")?;
        if !text::is_ulid(&id) || map.field("quire").and_then(Fm::as_int) != Some(LEVEL) {
            return no("not a version 1 person");
        }
        let Some(Fm::List(raw)) = map.field("aliases") else { return no("aliases must be a list") };
        let mut aliases = Vec::new();
        for a in raw {
            aliases.push(a.as_text().ok_or(Invalid("an alias must be text"))?.to_string());
        }
        Ok(Person {
            name: need_text(&map, "name")?,
            created: need_text(&map, "created")?,
            updated: need_text(&map, "updated")?,
            updated_by: need_text(&map, "updated_by")?,
            rev: need_int(&map, "rev")?,
            merged_into: maybe_text(&map, "merged_into")?,
            id,
            aliases,
            other: entries.into_iter().filter(|(k, _)| !PERSON_ORDER.contains(&k.as_str())).collect(),
            body,
        })
    }
}

// ===== Folders (section 9), the marker (section 5), filing (9a), devices (9b), marks (12) =====

/// `_folder.json`. Field order is the file's order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub quire: i64,
    pub id: String,
    pub name: String,
    pub created: String,
    pub updated: String,
    pub updated_by: String,
}

impl Folder {
    pub fn render(&self) -> String {
        let clean = Folder { name: text::nfc(&self.name), ..self.clone() };
        serde_json::to_string(&clean).unwrap_or_default() + "\n"
    }

    pub fn parse(source: &str) -> Parsed<Folder> {
        if source.len() > text::SMALL_LIMIT {
            return no("the folder file is too large");
        }
        let f: Folder = serde_json::from_str(source).map_err(|_| Invalid("the folder file does not parse"))?;
        if f.quire != LEVEL || !text::is_ulid(&f.id) {
            return no("not a version 1 folder");
        }
        Ok(f)
    }
}

/// `quire-format.json`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub format: String,
    pub version: i64,
    pub min_reader: i64,
    pub vault_id: String,
    pub created: String,
    pub created_by: String,
}

impl Marker {
    pub fn render(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default() + "\n"
    }

    pub fn parse(source: &str) -> Parsed<Marker> {
        let m: Marker = serde_json::from_str(source).map_err(|_| Invalid("the marker does not parse"))?;
        if m.format != "quire-vault" {
            return no("not a Chatterleaf vault");
        }
        Ok(m)
    }
}

/// `_filing/<note id>.json`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filing {
    pub quire: i64,
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    pub updated: String,
    pub updated_by: String,
}

impl Filing {
    pub fn render(&self) -> String {
        let clean = Filing { title: text::nfc(&self.title), ..self.clone() };
        serde_json::to_string(&clean).unwrap_or_default() + "\n"
    }
}

/// `_devices/<device id>.json`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub quire: i64,
    pub id: String,
    pub name: String,
    pub platform: String,
}

impl Device {
    /// This computer, by a general name, never the one the person gave it (it often holds theirs)
    pub fn this_computer(id: &str) -> Device {
        let (name, platform) = if cfg!(windows) {
            ("Windows PC", "windows")
        } else if cfg!(target_os = "macos") {
            ("Mac", "macos")
        } else {
            ("Computer", "linux")
        };
        Device { quire: LEVEL, id: id.to_string(), name: name.to_string(), platform: platform.to_string() }
    }

    pub fn render(&self) -> String {
        serde_json::to_string(self).unwrap_or_default() + "\n"
    }
}

/// `_trash/<id>/_deleted.json`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tombstone {
    pub id: String,
    pub deleted_at: String,
    pub deleted_by: String,
    pub folder_at_deletion: Option<String>,
}

impl Tombstone {
    pub fn render(&self) -> String {
        serde_json::to_string(self).unwrap_or_default() + "\n"
    }
}

// ===== Folder directory names (section 9) =====

const WINDOWS_RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5",
    "LPT6", "LPT7", "LPT8", "LPT9",
];

fn trim_ends(name: &str) -> &str {
    name.trim_start_matches(['.', '_', ' ']).trim_end_matches(['.', ' '])
}

/// Steps 1 to 5: a folder's directory name before collisions
pub fn dir_name(display: &str) -> String {
    let kept: String = text::nfc(display).chars().filter(|c| !c.is_control() && !"<>:\"/\\|?*".contains(*c)).collect();
    let mut name = trim_ends(&kept).to_string();
    let mut units = 0;
    if let Some((cut, _)) = name.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units > 80
    }) {
        name.truncate(cut);
    }
    let mut name = trim_ends(&name).to_string();
    if name.is_empty() {
        name = "Folder".to_string();
    }
    let (base, ext) = match name.split_once('.') {
        Some((b, e)) => (b.to_string(), Some(e.to_string())),
        None => (name.clone(), None),
    };
    if WINDOWS_RESERVED.contains(&base.to_ascii_uppercase().as_str()) {
        name = match ext {
            Some(e) => format!("{base} folder.{e}"),
            None => format!("{base} folder"),
        };
    }
    name
}

/// Step 6: a directory for every `(id, name)`, never one in `taken`. When two collide (case
/// ignored), the larger ID gets " (2)", then " (3)", so every device agrees.
pub fn dir_names(folders: &[(String, String)], taken: &[String]) -> Vec<(String, String)> {
    let mut order: Vec<&(String, String)> = folders.iter().collect();
    order.sort_by(|a, b| a.0.cmp(&b.0));
    let mut used: Vec<String> = taken.iter().map(|t| text::folded(t)).collect();
    let mut out = Vec::with_capacity(order.len());
    for (id, display) in order {
        let base = dir_name(display);
        let mut name = base.clone();
        let mut n = 1;
        while used.contains(&text::folded(&name)) {
            n += 1;
            name = format!("{base} ({n})");
        }
        used.push(text::folded(&name));
        out.push((id.clone(), name));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/vault-fixtures")
    }

    /// The shared canonical vault reads and writes back byte for byte, and each note points at
    /// its sidecar by hash
    #[test]
    fn the_shared_canonical_vault_round_trips() {
        let root = fixtures().join("canonical");
        let mut seen = 0;
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = e.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let name = path.file_name().unwrap().to_string_lossy().to_string();
                let source = std::fs::read_to_string(&path).unwrap();
                let again = if name.ends_with(".transcript.json") {
                    let (id, lines) = parse_sidecar(&source).unwrap();
                    render_sidecar(&id, &lines)
                } else if name == "_folder.json" {
                    Folder::parse(&source).unwrap().render()
                } else if name == "quire-format.json" {
                    Marker::parse(&source).unwrap().render()
                } else if path.parent().unwrap().ends_with("_people") {
                    Person::parse(&source).unwrap().render()
                } else {
                    let note = Note::parse(&source).unwrap();
                    if let Some(t) = &note.transcript {
                        let side = std::fs::read(path.parent().unwrap().join(&t.file)).unwrap();
                        assert_eq!(text::sha256(&side), t.sha256);
                        assert_eq!(t.file, sidecar_name(&note.id, &t.sha256));
                    }
                    note.render()
                };
                assert_eq!(again, source, "{name}");
                seen += 1;
            }
        }
        assert_eq!(seen, 7);
    }

    #[test]
    fn the_shared_invalid_notes_are_refused() {
        let mut seen = 0;
        for e in std::fs::read_dir(fixtures().join("grammar/invalid")).unwrap().flatten() {
            let source = std::fs::read_to_string(e.path()).unwrap();
            assert!(Note::parse(&source).is_err(), "{:?}", e.path());
            seen += 1;
        }
        assert!(seen >= 10);
    }

    #[test]
    fn the_shared_folder_names_hold() {
        let cases: Vec<(String, String)> = serde_json::from_str(&std::fs::read_to_string(fixtures().join("names.json")).unwrap()).unwrap();
        assert!(cases.len() >= 10);
        for (display, want) in cases {
            assert_eq!(dir_name(&display), want, "{display:?}");
        }
    }

    #[test]
    fn colliding_folders_number_the_larger_id() {
        let dirs = dir_names(
            &[
                ("01JC5K3N7P9R2T4V6X8Z0BDFGJ".into(), "work".into()),
                ("01JC5K3N7P9R2T4V6X8Z0BDFGH".into(), "Work".into()),
                ("01JC5K3N7P9R2T4V6X8Z0BDFGK".into(), "Work?".into()),
            ],
            &[],
        );
        assert_eq!(dirs[0].1, "Work");
        assert_eq!(dirs[1].1, "work (2)");
        assert_eq!(dirs[2].1, "Work (3)");
        let around = dir_names(&[("01JC5K3N7P9R2T4V6X8Z0BDFGH".into(), "Work".into())], &["WORK".into()]);
        assert_eq!(around[0].1, "Work (2)", "a directory another device holds is never shared");
        assert_eq!(dir_name("CON"), "CON folder");
        assert_eq!(dir_name("nul.txt"), "nul folder.txt");
        assert_eq!(dir_name(&"\u{1F600}".repeat(50)).encode_utf16().count(), 80);
    }

    #[test]
    fn bodies_split_into_summary_and_notes() {
        let body = compose_body(Some("Decided."), Some("Mine\n"));
        assert_eq!(body, "\n## Summary\n\nDecided.\n\n## Notes\n\nMine\n");
        assert_eq!(body_parts(&body), (Some("Decided.".into()), Some("Mine".into())));
        assert_eq!(body_parts("loose text\r\n"), (None, Some("loose text".into())));
        assert_eq!(compose_body(Some("  "), None), "");
    }
}
