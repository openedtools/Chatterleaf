//! Searching the meeting list: titles and transcript lines, as the earlier app's sidebar search
//! finds them. SQLite's LOWER and LIKE fold only ASCII, so the words are also looked for as
//! typed, in lower case, in UPPER case and Capitalised (any script), as the earlier app does;
//! the matches are then checked here, ignoring case properly, and each meeting found gets one
//! short snippet around its first match. Meetings being deleted are never found.

use anyhow::Result;
use serde::Serialize;

use crate::library::{format_time, parse_time, Library};

/// How many characters of a line are shown on each side of the match
const AROUND: usize = 48;
/// The most meetings one search returns
const MOST: usize = 200;

/// One meeting a search found
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub id: String,
    pub title: String,
    pub created_at: Option<String>,
    pub folder_id: Option<String>,
    /// The words are in the title
    pub in_title: bool,
    /// The first matching line, cut around the match, with where the match is in it
    pub snippet: Option<Snippet>,
    /// How many lines of the transcript match
    pub lines: u32,
}

/// A piece of a line around a match; `at` and `len` count characters in `text`
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snippet {
    pub text: String,
    pub at: usize,
    pub len: usize,
    /// Seconds from the start of the recording
    pub start: Option<f64>,
}

/// The words as typed, lower case, UPPER case and Capitalised
fn case_variants(query: &str) -> [String; 4] {
    let lower = query.to_lowercase();
    let mut chars = lower.chars();
    let capitalised = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    };
    [query.to_string(), lower, query.to_uppercase(), capitalised]
}

/// One character folded for comparing, one to one so places line up with the text
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Where the words first appear in the text, in characters, case ignored
pub fn find(text: &str, query: &str) -> Option<usize> {
    let hay: Vec<char> = text.chars().map(fold).collect();
    let needle: Vec<char> = query.chars().map(fold).collect();
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == needle[..])
}

/// The line cut to the match and some words on each side, marked with ellipses where cut
pub fn snippet(text: &str, query: &str, start: Option<f64>) -> Option<Snippet> {
    let at = find(text, query)?;
    let chars: Vec<char> = text.chars().collect();
    let len = query.chars().count();
    let mut from = at.saturating_sub(AROUND);
    let mut to = (at + len + AROUND).min(chars.len());
    // Cut at spaces, so words stay whole
    if from > 0 {
        if let Some(space) = chars[from..at].iter().position(|c| c.is_whitespace()) {
            from += space + 1;
        }
    }
    if to < chars.len() {
        if let Some(space) = chars[at + len..to].iter().rposition(|c| c.is_whitespace()) {
            to = at + len + space;
        }
    }
    let lead = if from > 0 { "\u{2026}" } else { "" };
    let tail = if to < chars.len() { "\u{2026}" } else { "" };
    let body: String = chars[from..to].iter().collect();
    Some(Snippet {
        text: format!("{lead}{body}{tail}"),
        at: at - from + lead.chars().count(),
        len,
        start,
    })
}

/// Escapes LIKE's own characters, so "50%" means 50%
fn like_pattern(query: &str) -> String {
    let mut out = String::from("%");
    for c in query.to_lowercase().chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

impl Library {
    /// Meetings whose title or transcript holds the words, newest first
    pub async fn search_meetings(&self, query: &str) -> Result<Vec<Found>> {
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let pattern = like_pattern(&query);
        let [typed, lower, upper, capitalised] = case_variants(&query);
        let near = |column: &str| {
            format!(
                "(LOWER({column}) LIKE ?1 ESCAPE '\\' OR instr({column}, ?2) > 0 OR instr({column}, ?3) > 0 OR instr({column}, ?4) > 0 OR instr({column}, ?5) > 0)"
            )
        };
        type Row = (String, String, String, Option<String>, Option<String>, Option<f64>);
        // Each meeting whose title might match, and each line that might match, in order
        let rows: Vec<Row> = sqlx::query_as(&format!(
            "SELECT m.id, m.title, CAST(m.created_at AS TEXT), m.folder_id, NULL, NULL
               FROM meetings m WHERE m.delete_requested_at IS NULL AND {title}
             UNION ALL
             SELECT m.id, m.title, CAST(m.created_at AS TEXT), m.folder_id, t.transcript, t.audio_start_time
               FROM meetings m JOIN transcripts t ON t.meeting_id = m.id
              WHERE m.delete_requested_at IS NULL AND {line}",
            title = near("m.title"),
            line = near("t.transcript"),
        ))
        .bind(&pattern)
        .bind(&typed)
        .bind(&lower)
        .bind(&upper)
        .bind(&capitalised)
        .fetch_all(&self.pool)
        .await?;

        let mut found: Vec<(Option<chrono::DateTime<chrono::Utc>>, Found)> = Vec::new();
        let mut first_line: std::collections::HashMap<String, (f64, Snippet)> = std::collections::HashMap::new();
        for (id, title, created, folder_id, line, start) in rows {
            let at = match found.iter().position(|(_, f)| f.id == id) {
                Some(i) => i,
                None => {
                    let when = parse_time(&created);
                    found.push((
                        when,
                        Found {
                            id: id.clone(),
                            title: title.clone(),
                            created_at: when.map(format_time),
                            folder_id,
                            in_title: false,
                            snippet: None,
                            lines: 0,
                        },
                    ));
                    found.len() - 1
                }
            };
            match line {
                None => found[at].1.in_title = find(&title, &query).is_some(),
                Some(text) => {
                    if let Some(s) = snippet(&text, &query, start) {
                        found[at].1.lines += 1;
                        // The earliest line in the recording is the one shown
                        let key = start.unwrap_or(f64::MAX);
                        if first_line.get(&id).is_none_or(|(k, _)| key < *k) {
                            first_line.insert(id.clone(), (key, s));
                        }
                    }
                }
            }
        }
        let mut found: Vec<_> = found
            .into_iter()
            .filter_map(|(when, mut f)| {
                f.snippet = first_line.remove(&f.id).map(|(_, s)| s);
                (f.in_title || f.lines > 0).then_some((when, f))
            })
            .collect();
        found.sort_by(|(a, fa), (b, fb)| b.cmp(a).then_with(|| fa.id.cmp(&fb.id)));
        Ok(found.into_iter().take(MOST).map(|(_, f)| f).collect())
    }
}

#[tauri::command]
pub async fn search_meetings(state: tauri::State<'_, crate::State>, query: String) -> Result<Vec<Found>, String> {
    let library = state.0.as_ref().map_err(Clone::clone)?;
    library.search_meetings(&query).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    async fn sample_library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        sample::create(&path).await.unwrap();
        (dir, Library::open(&path).await.unwrap())
    }

    #[test]
    fn finds_words_in_any_script_and_case() {
        assert_eq!(find("Привіт, світе", "ПРИВІТ"), Some(0));
        assert_eq!(find("The Heron came back", "heron"), Some(4));
        assert_eq!(find("Straße", "STRASSE"), None);
        assert_eq!(find("short", "much longer words"), None);
        assert_eq!(find("anything", ""), None);
    }

    #[test]
    fn the_snippet_keeps_whole_words_and_marks_where_it_was_cut() {
        let line = "We walked along the east bank of the pond before breakfast and counted every lily pad we could see from the reeds and the old wooden bench by the gate";
        let s = snippet(line, "LILY PAD", Some(12.0)).unwrap();
        assert!(s.text.starts_with('\u{2026}'));
        assert!(s.text.ends_with('\u{2026}'));
        let marked: String = s.text.chars().skip(s.at).take(s.len).collect();
        assert_eq!(marked, "lily pad");
        assert!(!s.text.contains("We walked"));
        let short = snippet("Lily pads", "lily", None).unwrap();
        assert_eq!((short.text.as_str(), short.at, short.len), ("Lily pads", 0, 4));
    }

    #[test]
    fn like_characters_are_taken_as_they_are() {
        assert_eq!(like_pattern("50%_A\\"), "%50\\%\\_a\\\\%");
        assert_eq!(
            case_variants("éclair"),
            ["éclair".to_string(), "éclair".into(), "ÉCLAIR".into(), "Éclair".into()]
        );
    }

    #[tokio::test]
    async fn finds_titles_and_lines_newest_first_and_never_a_meeting_being_deleted() {
        let (_dir, library) = sample_library().await;
        let found = library.search_meetings("  POND  ").await.unwrap();
        assert!(!found.is_empty());
        let titles: Vec<&str> = found.iter().map(|f| f.title.as_str()).collect();
        assert!(titles.contains(&"Pond committee"));
        let pond = found.iter().find(|f| f.id == sample::POND_MEETING).unwrap();
        assert!(pond.in_title);
        // Newest first
        let times: Vec<_> = found.iter().map(|f| f.created_at.clone()).collect();
        let mut sorted = times.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(times, sorted);
        // Every snippet holds the words where it says
        for f in &found {
            if let Some(s) = &f.snippet {
                let marked: String = s.text.chars().skip(s.at).take(s.len).collect();
                assert_eq!(marked.to_lowercase(), "pond");
                assert!(f.lines > 0);
            }
        }

        assert!(library.search_meetings(" ").await.unwrap().is_empty());
        assert!(library.search_meetings("words nobody said").await.unwrap().is_empty());

        // A meeting waiting to be deleted is not found
        let writer = library.writer().await.unwrap();
        sqlx::query("UPDATE meetings SET delete_requested_at = '2026-12-01T00:00:00Z' WHERE id = ?")
            .bind(sample::POND_MEETING)
            .execute(writer)
            .await
            .unwrap();
        assert!(!library
            .search_meetings("pond")
            .await
            .unwrap()
            .iter()
            .any(|f| f.id == sample::POND_MEETING));
    }

    #[tokio::test]
    async fn a_line_match_shows_its_place_in_the_recording() {
        let (_dir, library) = sample_library().await;
        let meeting = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        let line = meeting.segments.iter().find(|s| s.text.split_whitespace().count() > 2).unwrap();
        let word: String = line
            .text
            .split_whitespace()
            .nth(1)
            .unwrap()
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_uppercase();
        let found = library.search_meetings(&word).await.unwrap();
        let hit = found.iter().find(|f| f.id == sample::POND_MEETING).unwrap();
        let s = hit.snippet.as_ref().unwrap();
        assert!(s.start.is_some());
        let marked: String = s.text.chars().skip(s.at).take(s.len).collect();
        assert_eq!(marked.to_uppercase(), word);
    }
}
