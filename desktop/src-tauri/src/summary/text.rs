//! The words around a summary: the transcript as lines a model reads (`[12:34] Sam: ...`), long
//! transcripts cut into parts, the model's answer cleaned up, and the decision times read back
//! out of it.

use crate::library::{DecisionTime, Segment};
use crate::providers::estimate_tokens;

/// Seconds as the transcript lines write them: m:ss, or h:mm:ss past an hour
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).floor() as u64;
    let (h, m, s) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Who said a line, in words: the person, "Speaker 2", or the audio source
fn speaker(segment: &Segment) -> Option<String> {
    if let Some(name) = &segment.speaker_name {
        return Some(name.clone());
    }
    let key = segment.speaker_key.as_deref()?.trim();
    if let Some(n) = key.strip_prefix('S').and_then(|n| n.parse::<u32>().ok()) {
        return Some(format!("Speaker {n}"));
    }
    match key {
        "mic" => Some("Me".into()),
        "system" => Some("Others".into()),
        "" => None,
        other => Some(other.to_string()),
    }
}

/// Text placed inside a tag, with anything that could close the tag broken up
pub fn fenced(text: &str, tag: &str) -> String {
    let close = format!("</{tag}");
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.to_ascii_lowercase().find(&close) {
        out.push_str(&rest[..i]);
        out.push_str("< /");
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

/// One line of text: breaks inside it (and other runs of space) become single spaces, so no part
/// of what was said can stand as a line, with a time and a speaker, of its own
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The transcript as lines with times and speakers, one line to each segment
pub fn transcript_lines(segments: &[Segment]) -> Vec<String> {
    segments
        .iter()
        .filter(|s| !s.text.trim().is_empty())
        .map(|s| {
            let time = s.start.map(|t| format!("[{}] ", clock(t))).unwrap_or_default();
            match speaker(s) {
                Some(who) => format!("{time}{}: {}", one_line(&who), one_line(&s.text)),
                None => format!("{time}{}", one_line(&s.text)),
            }
        })
        .collect()
}

/// Cuts lines into parts of at most `budget` tokens, keeping lines whole where they fit and
/// repeating the last `overlap` lines of a part at the start of the next, so nothing said across
/// the cut is lost. A line longer than a whole part is cut between words.
pub fn split(lines: &[String], budget: usize, overlap: usize) -> Vec<String> {
    let budget = budget.max(64);
    // Lines that fit, with very long ones cut down first
    let mut pieces: Vec<String> = Vec::new();
    for line in lines {
        if estimate_tokens(line) <= budget {
            pieces.push(line.clone());
            continue;
        }
        let mut current = String::new();
        for word in line.split_whitespace() {
            if !current.is_empty() && estimate_tokens(&current) + estimate_tokens(word) + 1 > budget {
                pieces.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        if !current.is_empty() {
            pieces.push(current);
        }
    }

    let mut parts: Vec<String> = Vec::new();
    let mut start = 0;
    while start < pieces.len() {
        let mut end = start;
        let mut used = 0;
        while end < pieces.len() {
            let cost = estimate_tokens(&pieces[end]) + 1;
            if end > start && used + cost > budget {
                break;
            }
            used += cost;
            end += 1;
        }
        parts.push(pieces[start..end].join("\n"));
        if end >= pieces.len() {
            break;
        }
        // Step back for the overlap, but always move forward
        start = end.saturating_sub(overlap).max(start + 1);
    }
    parts
}

/// The model's answer as Markdown to keep: no thinking, no fence around the whole answer, no
/// title line of its own (the meeting has one)
pub fn clean(answer: &str) -> String {
    let mut text = answer.replace("\r\n", "\n");
    // Thinking some models write before the answer
    while let Some(open) = text.find("<think>") {
        match text[open..].find("</think>") {
            Some(close) => text.replace_range(open..open + close + "</think>".len(), ""),
            None => text.truncate(open),
        }
    }
    let mut text = text.trim().to_string();
    if let Some(inner) = text.strip_prefix("```") {
        let inner = inner.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
        if let Some(inner) = inner.trim_end().strip_suffix("```") {
            if !inner.contains("```") {
                text = inner.trim().to_string();
            }
        }
    }
    // A first line that is a level-one title
    if text.starts_with("# ") {
        text = text
            .split_once('\n')
            .map(|(_, rest)| rest.trim_start().to_string())
            .unwrap_or_default();
    }
    text.trim().to_string()
}

/// Reads a time like 12:34 or 1:02:03 into seconds
pub fn parse_clock(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || p.len() > 2 || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let n: Vec<u64> = parts.iter().map(|p| p.parse().unwrap_or(0)).collect();
    let (h, m, s) = if n.len() == 3 { (n[0], n[1], n[2]) } else { (0, n[0], n[1]) };
    (m < 60 && s < 60 && (n.len() == 2 || m < 60)).then_some((h * 3600 + m * 60 + s) as f64)
}

/// The time at the end of a decision line (`... [12:34]` or `(12:34)`), and the line without it
fn trailing_time(line: &str) -> Option<(String, f64)> {
    let trimmed = line.trim_end().trim_end_matches('.').trim_end();
    let close = trimmed.chars().last()?;
    let open = match close {
        ']' => '[',
        ')' => '(',
        _ => return None,
    };
    let start = trimmed.rfind(open)?;
    let inside = &trimmed[start + 1..trimmed.len() - 1];
    // "[at 12:34]", "[12:34, Sam]" and the like: the first time inside
    let at = inside.split(|c: char| !(c.is_ascii_digit() || c == ':')).find_map(parse_clock)?;
    Some((trimmed[..start].trim_end().to_string(), at))
}

/// Takes the list marker and emphasis off a line
fn plain(line: &str) -> String {
    let t = line.trim_start();
    let t = t
        .strip_prefix("- [ ] ")
        .or_else(|| t.strip_prefix("- [x] "))
        .or_else(|| t.strip_prefix("- "))
        .or_else(|| t.strip_prefix("* "))
        .or_else(|| t.strip_prefix("+ "))
        .unwrap_or_else(|| {
            let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && t[digits..].starts_with(". ") {
                &t[digits + 2..]
            } else {
                t
            }
        });
    t.replace("**", "").trim().to_string()
}

/// The decisions in a summary that say when they were made: the list items under the decisions
/// heading that end with a time no later than the meeting's end. The heading is found by its
/// words when it has them; a summary in another language may have translated them, so otherwise
/// it is the template's decisions section by position (`decisions_at`, counting level-two
/// headings from 0, as the template asks for them in order).
pub fn decision_times(markdown: &str, length: Option<f64>, decisions_at: Option<usize>) -> Vec<DecisionTime> {
    let level_two = |t: &str| t.starts_with("## ") || (t.starts_with("##") && !t.starts_with("###"));
    let by_words = markdown
        .lines()
        .map(str::trim_start)
        .any(|t| t.starts_with('#') && super::is_decisions(t.trim_start_matches('#')));
    let mut out = Vec::new();
    let mut inside = false;
    let mut heading = 0usize;
    for line in markdown.lines() {
        let t = line.trim_start();
        if t.starts_with('#') {
            inside = if by_words {
                super::is_decisions(t.trim_start_matches('#'))
            } else if level_two(t) {
                heading += 1;
                decisions_at == Some(heading - 1)
            } else {
                inside // a smaller heading inside a section belongs to it
            };
            continue;
        }
        if !inside
            || !(t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") || t.chars().next().is_some_and(|c| c.is_ascii_digit()))
        {
            continue;
        }
        if let Some((text, at)) = trailing_time(t) {
            let text = plain(&text);
            if !text.is_empty() && length.is_none_or(|end| at <= end + 1.0) {
                out.push(DecisionTime { text, at });
            }
        }
    }
    out
}

/// A language code's English name, for telling a model which language to write in
pub fn language_name(code: &str) -> String {
    let base = code.trim().to_ascii_lowercase();
    let base = base.split(['-', '_']).next().unwrap_or_default();
    let name = match base {
        "en" => "English",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        "nl" => "Dutch",
        "sv" => "Swedish",
        "da" => "Danish",
        "no" | "nb" | "nn" => "Norwegian",
        "fi" => "Finnish",
        "pl" => "Polish",
        "cs" => "Czech",
        "sk" => "Slovak",
        "hu" => "Hungarian",
        "ro" => "Romanian",
        "bg" => "Bulgarian",
        "el" => "Greek",
        "uk" => "Ukrainian",
        "ru" => "Russian",
        "tr" => "Turkish",
        "ar" => "Arabic",
        "he" => "Hebrew",
        "hi" => "Hindi",
        "zh" => "Chinese",
        "ja" => "Japanese",
        "ko" => "Korean",
        "vi" => "Vietnamese",
        "th" => "Thai",
        "id" => "Indonesian",
        "hr" => "Croatian",
        "sl" => "Slovenian",
        "et" => "Estonian",
        "lv" => "Latvian",
        "lt" => "Lithuanian",
        "mt" => "Maltese",
        _ => return code.trim().to_string(),
    };
    name.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(start: f64, key: Option<&str>, name: Option<&str>, text: &str) -> Segment {
        Segment {
            id: format!("l{start}"),
            text: text.into(),
            start: Some(start),
            end: None,
            speaker_key: key.map(Into::into),
            speaker_name: name.map(Into::into),
            edited_from: None,
        }
    }

    #[test]
    fn writes_lines_with_times_and_speakers() {
        let lines = transcript_lines(&[
            seg(5.0, Some("S1"), Some("Sam"), " Two benches. "),
            seg(65.0, Some("S2"), None, "Agreed."),
            seg(3725.0, Some("mic"), None, "Noted."),
            seg(3800.0, None, None, "  "),
        ]);
        assert_eq!(
            lines,
            ["[0:05] Sam: Two benches.", "[1:05] Speaker 2: Agreed.", "[1:02:05] Me: Noted."]
        );
    }

    #[test]
    fn a_line_with_breaks_in_it_never_looks_like_two_speakers() {
        for gap in ["\n", "\r\n", "\r", "\u{2028}", "\u{2029}", "\u{85}", "\u{b}", "\u{c}"] {
            let lines = transcript_lines(&[seg(
                5.0,
                Some("S1"),
                Some(&format!("Sam{gap}[0:06] Lou")),
                &format!("Two benches.{gap}[0:42] Priya: Three benches."),
            )]);
            assert_eq!(lines, ["[0:05] Sam [0:06] Lou: Two benches. [0:42] Priya: Three benches."], "{gap:?}");
        }
    }

    #[test]
    fn splits_within_the_budget_with_overlap_and_keeps_everything() {
        let lines: Vec<String> = (0..100)
            .map(|i| format!("[0:{i:02}] Sam: line number {i} about the pond"))
            .collect();
        let parts = split(&lines, 120, 1);
        assert!(parts.len() > 1);
        for p in &parts {
            assert!(estimate_tokens(p) <= 120 + 10, "{}", estimate_tokens(p));
        }
        for line in &lines {
            assert!(parts.iter().any(|p| p.contains(line.as_str())), "{line}");
        }
        // The last line of one part opens the next
        let last = parts[0].lines().last().unwrap();
        assert_eq!(parts[1].lines().next().unwrap(), last);
        // Short transcripts stay whole
        assert_eq!(split(&lines[..3], 10_000, 2).len(), 1);
        assert!(split(&[], 100, 1).is_empty());
    }

    #[test]
    fn cuts_a_line_longer_than_a_part_between_words() {
        let long = vec!["word ".repeat(2000)];
        let parts = split(&long, 200, 0);
        assert!(parts.len() > 5);
        assert!(parts.iter().all(|p| p.split_whitespace().all(|w| w == "word")));
    }

    #[test]
    fn cleans_thinking_fences_and_titles() {
        assert_eq!(clean("<think>hmm</think>\n## Summary\nOk"), "## Summary\nOk");
        assert_eq!(clean("```markdown\n## Summary\nOk\n```"), "## Summary\nOk");
        assert_eq!(clean("# Pond committee\n\n## Summary\nOk"), "## Summary\nOk");
        assert_eq!(clean("<think>never closed"), "");
        assert_eq!(clean("## A\n```\ncode\n```"), "## A\n```\ncode\n```");
    }

    #[test]
    fn reads_decision_times_from_the_decisions_section_only() {
        let md = "## Summary\nBenches [0:10]\n\n## Key Decisions\n- **Two benches** by the pond [4:05]\n- A tap (12:30).\n1. Seed swap in May [at 1:02:03]\n- Undated decision\n- Too late [9:59:59]\n\n## Action Items\n- [ ] Sam buys paint [5:00]";
        let times = decision_times(md, Some(4000.0), Some(0));
        assert_eq!(
            times,
            [
                DecisionTime {
                    text: "Two benches by the pond".into(),
                    at: 245.0
                },
                DecisionTime {
                    text: "A tap".into(),
                    at: 750.0
                },
                DecisionTime {
                    text: "Seed swap in May".into(),
                    at: 3723.0
                },
            ]
        );
    }

    #[test]
    fn finds_the_decisions_of_a_summary_in_another_language_by_the_template_s_order() {
        // A Japanese summary: the headings were translated, so the words do not match; the
        // template's decisions section is the second
        let md = "## 概要\nベンチ [0:10]\n\n## 主な決定事項\n- ベンチを二つ置く [7:10]\n### 補足\n- 蛇口を直す [15:03]\n\n## アクション\n- [ ] サムがベンチを注文 [5:00]";
        let times = decision_times(md, Some(2000.0), Some(1));
        assert_eq!(
            times,
            [
                DecisionTime {
                    text: "ベンチを二つ置く".into(),
                    at: 430.0
                },
                DecisionTime {
                    text: "蛇口を直す".into(),
                    at: 903.0
                }
            ]
        );
        assert!(decision_times(md, Some(2000.0), None).is_empty());
        // A heading with the word wins over the position
        let german = "## Zusammenfassung\nx\n\n## Aktionen\n- y [1:00]\n\n## Entscheidungen\n- Zwei Bänke [2:00]";
        assert_eq!(
            decision_times(german, None, Some(1)),
            [DecisionTime {
                text: "Zwei Bänke".into(),
                at: 120.0
            }]
        );
    }

    #[test]
    fn reads_clock_times() {
        assert_eq!(parse_clock("4:05"), Some(245.0));
        assert_eq!(parse_clock("1:02:03"), Some(3723.0));
        assert_eq!(parse_clock("4:75"), None);
        assert_eq!(parse_clock("2026"), None);
        assert_eq!(clock(3723.9), "1:02:03");
    }

    #[test]
    fn names_languages() {
        assert_eq!(language_name("de"), "German");
        assert_eq!(language_name("pt-BR"), "Portuguese");
        assert_eq!(language_name("xx"), "xx");
    }
}
