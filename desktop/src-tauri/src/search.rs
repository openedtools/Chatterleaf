//! Searching the meeting list: titles, transcript lines and typed notes. SQLite's LOWER and LIKE fold only
//! ASCII, so the words are also looked for exactly in a few spellings (as typed, small, capital,
//! Title Case) for other scripts. SQLite groups the matching lines per meeting (how many, and the
//! earliest) and returns at most `MOST` meetings, newest first; each gets one short snippet
//! around its earliest match, or from the notes when nobody said it. Meetings being deleted are never found. Too short a search (one
//! letter, except in scripts written without spaces) finds nothing.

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
    /// The words are in the notes typed by hand
    pub in_notes: bool,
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

/// Spellings of the words to look for exactly, for scripts SQLite's LOWER leaves alone: as typed,
/// all small letters, all capitals, and With Each Word Starting Big
pub(crate) fn spellings(query: &str) -> [String; 4] {
    let mut title = String::with_capacity(query.len());
    let mut word_start = true;
    for c in query.chars() {
        if word_start {
            title.extend(c.to_uppercase());
        } else {
            title.extend(c.to_lowercase());
        }
        word_start = c.is_whitespace();
    }
    [query.to_owned(), query.to_lowercase(), query.to_uppercase(), title]
}

/// Letters of scripts written without spaces, where one character is already a word
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF // Hiragana, Katakana
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF // Han
        | 0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF // Hangul
    )
}

/// Long enough to search for: two characters, or one in a script like Chinese
pub fn long_enough(query: &str) -> bool {
    let mut chars = query.chars().filter(|c| !c.is_whitespace());
    match (chars.next(), chars.next()) {
        (Some(_), Some(_)) => true,
        (Some(c), None) => is_cjk(c),
        _ => false,
    }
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
pub(crate) fn like_pattern(query: &str) -> String {
    like_exact(&query.to_lowercase())
}

/// The same without changing the case (LIKE itself ignores it for ASCII)
pub(crate) fn like_exact(query: &str) -> String {
    let mut out = String::from("%");
    for c in query.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// SQL for "this column holds the words": the pattern is parameter `first`, the four `spellings`
/// the ones after it
pub(crate) fn holds(column: &str, first: usize) -> String {
    let exact: String = (first + 1..first + 5).map(|n| format!(" OR instr({column}, ?{n}) > 0")).collect();
    format!("(LOWER({column}) LIKE ?{first} ESCAPE '\\'{exact})")
}

impl Library {
    /// Meetings whose title, transcript or typed notes hold the words, newest first, at most `MOST`. SQLite
    /// does the counting: per meeting, how many lines match and the earliest of them.
    pub async fn search_meetings(&self, query: &str) -> Result<Vec<Found>> {
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if !long_enough(&query) {
            return Ok(Vec::new());
        }
        let pattern = like_pattern(&query);
        let [typed, lower, upper, title_case] = spellings(&query);
        type Row = (
            String,
            String,
            Option<String>,
            Option<String>,
            bool,
            i64,
            Option<String>,
            Option<f64>,
            Option<String>,
        );
        // With one MIN() in a GROUP BY, SQLite takes the other plain columns (the line's text)
        // from the row that holds the minimum: the earliest matching line
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH lines AS (
                SELECT t.meeting_id, COUNT(*) AS n, MIN(COALESCE(t.audio_start_time, 1e300)) AS first,
                       t.transcript AS text, t.audio_start_time AS start
                  FROM transcripts t
                 WHERE {line}
                 GROUP BY t.meeting_id
             )
             SELECT m.id, m.title, CAST(m.created_at AS TEXT), m.folder_id, {title} AS in_title,
                    COALESCE(l.n, 0), l.text, l.start, u.body_markdown
               FROM meetings m LEFT JOIN lines l ON l.meeting_id = m.id
                    LEFT JOIN meeting_user_notes u ON u.meeting_id = m.id AND {notes}
              WHERE m.delete_requested_at IS NULL AND ({title} OR l.n IS NOT NULL OR u.meeting_id IS NOT NULL)
              ORDER BY m.created_at DESC, m.id
              LIMIT {MOST}",
            title = holds("m.title", 1),
            line = holds("t.transcript", 1),
            notes = format!("({} OR {})", holds("REPLACE(u.body_markdown, '\\', '')", 1), holds("u.body_markdown", 1)),
        )))
        .bind(&pattern)
        .bind(&typed)
        .bind(&lower)
        .bind(&upper)
        .bind(&title_case)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|(id, title, created, folder_id, in_title, n, text, start, notes)| {
                // The first line of the notes that holds the words
                let noted = notes.and_then(|t| [t.replace('\\', ""), t.clone()].iter().find_map(|t| t.lines().find_map(|l| snippet(l.trim(), &query, None))));
                Found {
                    in_title: in_title && find(&title, &query).is_some(),
                    id,
                    title,
                    created_at: created.as_deref().and_then(parse_time).map(format_time),
                    folder_id,
                    in_notes: noted.is_some(),
                    snippet: text.and_then(|t| snippet(&t, &query, start)).or(noted),
                    lines: u32::try_from(n).unwrap_or(u32::MAX),
                }
            })
            .filter(|f| f.in_title || f.lines > 0 || f.in_notes)
            .collect())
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
            spellings("éclair ÜBER tea"),
            [
                "éclair ÜBER tea".to_string(),
                "éclair über tea".into(),
                "ÉCLAIR ÜBER TEA".into(),
                "Éclair Über Tea".into()
            ]
        );
    }

    #[test]
    fn one_letter_is_too_little_except_in_scripts_without_spaces() {
        assert!(!long_enough(""));
        assert!(!long_enough(" a "));
        assert!(long_enough("ab"));
        assert!(long_enough("池"));
        assert!(long_enough("한"));
        assert!(long_enough("の"));
        assert!(!long_enough("é"));
    }

    #[tokio::test]
    async fn counts_every_matching_line_and_shows_the_earliest() {
        let (_dir, library) = sample_library().await;
        let writer = library.writer().await.unwrap();
        for (i, start) in [(1, 30.0), (2, 5.0), (3, 60.0)] {
            sqlx::query(
                "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time)
                 VALUES (?, ?, ?, '00:00:00', ?, ?)",
            )
            .bind(format!("zz-{i}"))
            .bind(sample::POND_MEETING)
            .bind(format!("Line {i} about the zephyrwick"))
            .bind(start)
            .bind(start + 2.0)
            .execute(writer)
            .await
            .unwrap();
        }
        let found = library.search_meetings("ZEPHYRWICK").await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].lines, 3);
        let s = found[0].snippet.as_ref().unwrap();
        assert_eq!(s.start, Some(5.0));
        assert!(s.text.starts_with("Line 2"), "{}", s.text);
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
                assert!(f.lines > 0 || f.in_notes);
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
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
            .find(|w| w.chars().count() > 2)
            .unwrap()
            .to_uppercase();
        let found = library.search_meetings(&word).await.unwrap();
        let hit = found.iter().find(|f| f.id == sample::POND_MEETING).unwrap();
        let s = hit.snippet.as_ref().unwrap();
        assert!(s.start.is_some());
        let marked: String = s.text.chars().skip(s.at).take(s.len).collect();
        assert_eq!(marked.to_uppercase(), word);
    }

    #[tokio::test]
    async fn typed_notes_are_found_with_the_line_that_holds_the_words() {
        let (_dir, library) = sample_library().await;
        let writer = library.writer().await.unwrap();
        sqlx::query("UPDATE meeting_user_notes SET body_markdown = ? WHERE meeting_id = ?")
            .bind("Second visit\n- Ask Lou about the quillfeather\n- Quillfeather again")
            .bind(sample::POND_MEETING)
            .execute(writer)
            .await
            .unwrap();
        let found = library.search_meetings("QUILLFEATHER").await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), found[0].in_notes, found[0].in_title, found[0].lines), (sample::POND_MEETING, true, false, 0));
        let s = found[0].snippet.as_ref().unwrap();
        assert_eq!((s.text.as_str(), s.start), ("- Ask Lou about the quillfeather", None));

        // Once said as well, the line that was said is shown: it opens the recording there
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time) VALUES ('zz-q', ?, 'The quillfeather is here', '00:00:00', 7.0, 9.0)")
            .bind(sample::POND_MEETING)
            .execute(writer)
            .await
            .unwrap();
        let found = library.search_meetings("quillfeather").await.unwrap();
        assert_eq!((found[0].in_notes, found[0].lines), (true, 1));
        assert_eq!(found[0].snippet.as_ref().unwrap().start, Some(7.0));
    }
}
