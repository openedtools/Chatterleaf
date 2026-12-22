//! The language a summary is written in. A meeting's own choice is `summary_language` in its
//! folder's `metadata.json` (the earlier app's place for it): a language code, or "auto" to follow
//! the meeting even when Settings has a default. With no choice, the default from Settings is
//! used, and with none, the meeting's own language, found here from the transcript. A meeting
//! where two languages are both spoken a good deal has no single language to follow: the
//! page says so, and the model decides unless the person picks one.

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use serde_json::Value;
use whatlang::{Detector, Lang};

use crate::library::Segment;
use crate::recording::files::{write_atomic, METADATA_FILE};

pub const AUTO: &str = "auto";
const KEY: &str = "summary_language";

/// Text is judged in pieces about this long, so a change of language part way is seen
const PIECE_CHARS: usize = 300;
/// Less text than this says too little
const LEAST_CHARS: usize = 60;
/// A second language with at least this share makes a meeting bilingual
const SECOND_SHARE: f64 = 0.25;

/// What the transcript is in
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "found", rename_all = "snake_case")]
pub enum Found {
    One {
        code: &'static str,
    },
    /// Two languages, the more spoken first
    Two {
        code: &'static str,
        other: &'static str,
    },
    /// Too little text, or not a language known here
    Unsure,
}

const KNOWN: &[(Lang, &str)] = &[
    (Lang::Eng, "en"),
    (Lang::Deu, "de"),
    (Lang::Fra, "fr"),
    (Lang::Spa, "es"),
    (Lang::Ita, "it"),
    (Lang::Por, "pt"),
    (Lang::Nld, "nl"),
    (Lang::Swe, "sv"),
    (Lang::Dan, "da"),
    (Lang::Nob, "no"),
    (Lang::Fin, "fi"),
    (Lang::Pol, "pl"),
    (Lang::Ces, "cs"),
    (Lang::Slk, "sk"),
    (Lang::Hun, "hu"),
    (Lang::Ron, "ro"),
    (Lang::Bul, "bg"),
    (Lang::Hrv, "hr"),
    (Lang::Slv, "sl"),
    (Lang::Ell, "el"),
    (Lang::Est, "et"),
    (Lang::Lav, "lv"),
    (Lang::Lit, "lt"),
    (Lang::Ukr, "uk"),
    (Lang::Rus, "ru"),
    (Lang::Tur, "tr"),
    (Lang::Ara, "ar"),
    (Lang::Heb, "he"),
    (Lang::Hin, "hi"),
    (Lang::Cmn, "zh"),
    (Lang::Jpn, "ja"),
    (Lang::Kor, "ko"),
    (Lang::Vie, "vi"),
    (Lang::Tha, "th"),
    (Lang::Ind, "id"),
];

/// The language or languages of a transcript
pub fn detect(segments: &[Segment]) -> Found {
    let detector = Detector::with_allowlist(KNOWN.iter().map(|(l, _)| *l).collect());
    let mut tally: Vec<(&'static str, usize)> = Vec::new();
    let mut count = |piece: &str| {
        let chars = piece.chars().filter(|c| c.is_alphabetic()).count();
        // Letters of Chinese, Japanese and Korean say far more each than Latin ones
        let weight = if wide(piece) { chars * 3 } else { chars };
        if weight < LEAST_CHARS {
            return;
        }
        let Some(info) = detector.detect(piece).filter(|i| i.is_reliable() || i.confidence() > 0.6) else {
            return;
        };
        let Some((_, code)) = KNOWN.iter().find(|(l, _)| *l == info.lang()) else {
            return;
        };
        match tally.iter_mut().find(|(c, _)| c == code) {
            Some(t) => t.1 += weight,
            None => tally.push((code, weight)),
        }
    };
    let mut piece = String::new();
    for s in segments {
        piece.push_str(s.text.trim());
        piece.push(' ');
        if piece.chars().count() >= PIECE_CHARS {
            count(&piece);
            piece.clear();
        }
    }
    count(&piece);
    tally.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let total: usize = tally.iter().map(|t| t.1).sum();
    match tally.as_slice() {
        [] => Found::Unsure,
        [(code, _), (other, n), ..] if *n as f64 >= total as f64 * SECOND_SHARE => Found::Two { code, other },
        [(code, _), ..] => Found::One { code },
    }
}

fn wide(text: &str) -> bool {
    let wide = text
        .chars()
        .filter(|c| matches!(*c as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af))
        .count();
    wide * 2 > text.chars().filter(|c| c.is_alphabetic()).count()
}

/// The language to ask for: the meeting's choice, else the default, else what the transcript is in.
/// None leaves it to the model.
pub fn choose(saved: Option<&str>, default: Option<&str>, segments: &[Segment]) -> Option<String> {
    let picked = [saved, default].into_iter().flatten().map(str::trim).find(|c| !c.is_empty());
    match picked {
        Some(code) if !code.eq_ignore_ascii_case(AUTO) => Some(code.to_string()),
        _ => match detect(segments) {
            Found::One { code } => Some(code.to_string()),
            _ => None,
        },
    }
}

/// Keeps a meeting's choice in its folder's `metadata.json` (None takes it away), leaving every
/// other key as it is. False when the meeting has no such file, so the window keeps it instead.
pub fn save(folder: Option<&Path>, code: Option<&str>) -> Result<bool> {
    let code = code.map(str::trim).filter(|c| !c.is_empty());
    if code.is_some_and(|c| c.len() > 16 || !c.chars().all(|x| x.is_ascii_alphanumeric() || x == '-')) {
        return Err(anyhow!("That is not a language this app knows."));
    }
    let Some(path) = folder.map(|f| f.join(METADATA_FILE)).filter(|p| p.is_file()) else {
        return Ok(false);
    };
    let text = std::fs::read_to_string(&path).context("The meeting's details could not be read.")?;
    let mut value: Value = serde_json::from_str(&text).context("The meeting's details could not be read.")?;
    let all = value
        .as_object_mut()
        .ok_or_else(|| anyhow!("The meeting's details could not be read."))?;
    match code {
        Some(code) => all.insert(KEY.into(), Value::String(code.into())),
        None => all.remove(KEY),
    };
    write_atomic(&path, &serde_json::to_vec_pretty(&value)?)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(texts: &[&str]) -> Vec<Segment> {
        texts
            .iter()
            .enumerate()
            .map(|(i, t)| Segment {
                id: format!("l{i}"),
                text: t.to_string(),
                start: Some(i as f64),
                end: None,
                speaker_key: None,
                speaker_name: None,
                edited_from: None,
            })
            .collect()
    }

    const ENGLISH: &str = "We should put two sturdy benches beside the pond before the spring, and somebody has to ask the plumber about the leaking tap near the gate because it has been dripping for weeks and the path is always muddy there.";
    const GERMAN: &str = "Wir sollten vor dem Fr\u{fc}hling zwei stabile B\u{e4}nke neben den Teich stellen, und jemand muss den Klempner wegen des tropfenden Hahns am Tor fragen, weil der Weg dort seit Wochen immer schlammig ist und niemand gerne dar\u{fc}ber geht.";
    const KOREAN: &str = "\u{bd04}\u{c774} \u{c624}\u{ae30} \u{c804}\u{c5d0} \u{c5f0}\u{babb} \u{c606}\u{c5d0} \u{d2bc}\u{d2bc}\u{d55c} \u{c758}\u{c790} \u{b450} \u{ac1c}\u{b97c} \u{b193}\u{c544}\u{c57c} \u{d569}\u{b2c8}\u{b2e4}. \u{b204}\u{ad70}\u{ac00} \u{bc30}\u{ad00}\u{acf5}\u{c5d0}\u{ac8c} \u{bb3c}\u{c5b4}\u{bd10}\u{c57c} \u{d574}\u{c694}.";

    #[test]
    fn finds_the_language_of_a_meeting() {
        assert_eq!(detect(&lines(&[ENGLISH, ENGLISH])), Found::One { code: "en" });
        assert_eq!(detect(&lines(&[GERMAN, GERMAN])), Found::One { code: "de" });
        assert_eq!(detect(&lines(&[KOREAN])), Found::One { code: "ko" });
        assert_eq!(detect(&lines(&["Yes.", "Okay."])), Found::Unsure);
        assert_eq!(detect(&[]), Found::Unsure);
    }

    #[test]
    fn says_when_two_languages_are_spoken_and_ignores_a_stray_sentence() {
        assert_eq!(
            detect(&lines(&[ENGLISH, ENGLISH, ENGLISH, ENGLISH, GERMAN, GERMAN])),
            Found::Two { code: "en", other: "de" }
        );
        let mut mostly = vec![ENGLISH; 14];
        mostly.push(GERMAN);
        assert_eq!(detect(&lines(&mostly)), Found::One { code: "en" });
    }

    #[test]
    fn the_meetings_choice_wins_then_the_default_then_the_transcript() {
        let german = lines(&[GERMAN, GERMAN]);
        assert_eq!(choose(Some("fr"), Some("ko"), &german).as_deref(), Some("fr"));
        assert_eq!(choose(None, Some("ko"), &german).as_deref(), Some("ko"));
        assert_eq!(choose(None, None, &german).as_deref(), Some("de"));
        // Auto on the meeting follows the meeting, whatever the default
        assert_eq!(choose(Some("auto"), Some("ko"), &german).as_deref(), Some("de"));
        assert_eq!(choose(None, None, &lines(&["Yes."])), None);
    }

    #[test]
    fn keeps_the_choice_beside_the_recording_and_every_other_key() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!save(Some(dir.path()), Some("de")).unwrap(), "no details file: the window keeps it");
        assert!(!save(None, Some("de")).unwrap());
        let file = dir.path().join(METADATA_FILE);
        std::fs::write(&file, r#"{"status":"completed","made_up":{"a":1}}"#).unwrap();
        assert!(save(Some(dir.path()), Some("de")).unwrap());
        assert_eq!(crate::writes::saved_summary_language(Some(dir.path())).as_deref(), Some("de"));
        assert!(save(Some(dir.path()), None).unwrap());
        let left: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(left, serde_json::json!({ "status": "completed", "made_up": { "a": 1 } }));
        assert!(save(Some(dir.path()), Some("not a language, a sentence")).is_err());
        std::fs::write(&file, "not json").unwrap();
        assert!(save(Some(dir.path()), Some("de")).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "not json", "left as it is");
    }
}
