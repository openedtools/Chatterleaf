//! The rhythm of every meeting's talk, for its leaf in the list (plan PY1): how many characters
//! were said in each sixth of it. Worked out from the transcript each time and never stored. The
//! same sums as `frontend/src/lib/leaf.ts` and the iPhone's `MeetingLeaf.swift`; all three are
//! tested with `frontend/tests/fixtures/leaf.json`.

use std::collections::HashMap;

use sqlx::SqlitePool;

pub const PARTS: usize = 6;

/// When a line was said, and its length in characters.
type Spoken = (f64, f64, f64);

fn said(lines: &[Spoken]) -> Option<[f64; PARTS]> {
    let total = lines.iter().map(|(start, end, _)| start.max(*end)).fold(0.0, f64::max);
    if total <= 0.0 {
        return None;
    }
    let width = total / PARTS as f64;
    let mut said = [0.0; PARTS];
    for &(start, end, characters) in lines {
        if end <= start {
            said[((start / width).max(0.0) as usize).min(PARTS - 1)] += characters;
            continue;
        }
        for (i, part) in said.iter_mut().enumerate() {
            let shared = end.min((i + 1) as f64 * width) - start.max(i as f64 * width);
            if shared > 0.0 {
                *part += characters * shared / (end - start);
            }
        }
    }
    Some(said)
}

/// What a meeting's leaf was worked out from: how many lines, and the newest of them. A new
/// transcript changes both; correcting a word changes neither, and hardly changes the rhythm.
type Version = (i64, i64);

/// Leaves already worked out, so a change to one meeting does not read every transcript again.
#[derive(Default)]
pub struct Known(HashMap<String, (Version, Option<[f64; PARTS]>)>);

/// By meeting. A meeting with no timed lines is left out: its leaf has a plain vein.
pub async fn meeting_leaves(pool: &SqlitePool, known: &mut Known) -> Result<HashMap<String, [f64; PARTS]>, sqlx::Error> {
    // Answered from an index alone
    let now: Vec<(String, i64, i64)> =
        sqlx::query_as("SELECT meeting_id, COUNT(*), MAX(rowid) FROM transcripts GROUP BY meeting_id").fetch_all(pool).await?;
    let mut next = HashMap::with_capacity(now.len());
    for (meeting, lines, newest) in now {
        let version = (lines, newest);
        let leaf = match known.0.get(&meeting) {
            Some((v, leaf)) if *v == version => *leaf,
            _ => {
                let lines: Vec<Spoken> = sqlx::query_as(
                    "SELECT audio_start_time, COALESCE(audio_end_time, audio_start_time), CAST(LENGTH(transcript) AS REAL)
                     FROM transcripts WHERE meeting_id = ? AND audio_start_time IS NOT NULL",
                )
                .bind(&meeting)
                .fetch_all(pool)
                .await?;
                said(&lines)
            }
        };
        next.insert(meeting, (version, leaf));
    }
    known.0 = next;
    Ok(known.0.iter().filter_map(|(id, (_, leaf))| leaf.map(|l| (id.clone(), l))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_fixture_gives_the_same_rhythm() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../tests/fixtures/leaf.json")).unwrap();
        let lines: Vec<Spoken> = serde_json::from_value(fixture["lines"].clone()).unwrap();
        let want: Vec<f64> = serde_json::from_value(fixture["rhythm"].clone()).unwrap();
        let said = said(&lines).unwrap();
        let low = said.iter().copied().fold(f64::MAX, f64::min);
        let high = said.iter().copied().fold(0.0, f64::max);
        for (s, w) in said.iter().zip(want) {
            assert!((0.2 + 0.8 * (s - low) / (high - low) - w).abs() < 1e-5, "{said:?}");
        }
    }

    #[tokio::test]
    async fn meetings_without_timed_lines_are_left_out() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for id in ["m1", "m2", "m3"] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, 'M', 'x', 'x')").bind(id).execute(&pool).await.unwrap();
        }
        for (id, meeting, start, end) in [("a", "m1", Some(0.0), Some(6.0)), ("b", "m1", Some(5.5), None), ("c", "m2", None, None)] {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time) VALUES (?, ?, 'abcdef', '', ?, ?)")
                .bind(id).bind(meeting).bind(start).bind(end).execute(&pool).await.unwrap();
        }
        let mut known = Known::default();
        let leaves = meeting_leaves(&pool, &mut known).await.unwrap();
        assert_eq!(leaves.len(), 1);
        assert_eq!(leaves["m1"], [1.0, 1.0, 1.0, 1.0, 1.0, 7.0]);
        // Kept until its lines change; a transcript that comes or goes is seen
        assert_eq!(meeting_leaves(&pool, &mut known).await.unwrap(), leaves);
        for q in [
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time) VALUES ('d', 'm3', 'abcdef', '', 0.0, 6.0)",
            "DELETE FROM transcripts WHERE id = 'b'",
        ] {
            sqlx::query(q).execute(&pool).await.unwrap();
        }
        let leaves = meeting_leaves(&pool, &mut known).await.unwrap();
        assert_eq!((leaves.len(), leaves["m1"], leaves["m3"]), (2, [1.0; 6], [1.0; 6]));
    }
}
