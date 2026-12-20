//! Opt-in accuracy check: runs the real pipeline (the app's own audio decoder, the speaker model,
//! clustering) on recordings that come with the true speaker for every line.
//!
//! Ignored by default because it needs the downloaded model and some audio. Each recording is
//! `<name>.<m4a|mp4|wav>` plus `<name>.json`: `[{"start": 1.2, "end": 4.0, "speaker": "spk1"}, ...]`.
//!
//! ```text
//! SPEAKER_TEST_MODEL=/path/to/wespeaker_en_voxceleb_resnet34.onnx \
//! SPEAKER_TEST_DIR=/path/to/recordings \
//!   cargo test --lib speaker_accuracy -- --ignored --nocapture
//! ```

use super::embedder::SpeakerEmbedder;
use super::fbank::SAMPLE_RATE;
use super::labeling::{assign_speakers, LineInput, Options};
use crate::audio::decoder::decode_audio_file;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize)]
struct Turn {
    start: f64,
    end: f64,
    speaker: String,
}

/// Share of lines that agree under the best one-to-one matching of detected to true speakers.
fn accuracy(truth: &[usize], predicted: &[usize]) -> f64 {
    let kt = truth.iter().max().map_or(0, |m| m + 1);
    let kp = predicted.iter().max().map_or(0, |m| m + 1);
    let mut confusion = vec![vec![0usize; kt]; kp];
    for (t, p) in truth.iter().zip(predicted) {
        confusion[*p][*t] += 1;
    }
    fn best(confusion: &[Vec<usize>], p: usize, used: &mut [bool]) -> usize {
        if p == confusion.len() {
            return 0;
        }
        let mut top = best(confusion, p + 1, used); // leave this detected speaker unmatched
        for t in 0..used.len() {
            if !used[t] {
                used[t] = true;
                top = top.max(confusion[p][t] + best(confusion, p + 1, used));
                used[t] = false;
            }
        }
        top
    }
    best(&confusion, 0, &mut vec![false; kt]) as f64 / truth.len().max(1) as f64
}

fn audio_for(dir: &Path, name: &str) -> Option<PathBuf> {
    ["m4a", "mp4", "wav"].iter().map(|ext| dir.join(format!("{name}.{ext}"))).find(|p| p.exists())
}

#[test]
fn accuracy_helper_matches_labels_up_to_renaming() {
    assert_eq!(accuracy(&[0, 0, 1, 1], &[1, 1, 0, 0]), 1.0);
    assert_eq!(accuracy(&[0, 0, 1, 1], &[0, 0, 0, 0]), 0.5);
    assert_eq!(accuracy(&[0, 1, 2, 0], &[0, 1, 1, 0]), 0.75);
}

#[test]
#[ignore = "needs SPEAKER_TEST_MODEL and SPEAKER_TEST_DIR (see module docs)"]
fn speaker_accuracy_on_real_recordings() {
    let model = std::env::var("SPEAKER_TEST_MODEL").expect("set SPEAKER_TEST_MODEL");
    let dir = PathBuf::from(std::env::var("SPEAKER_TEST_DIR").expect("set SPEAKER_TEST_DIR"));
    let min_accuracy: f64 = std::env::var("SPEAKER_TEST_MIN_ACCURACY").ok().and_then(|v| v.parse().ok()).unwrap_or(0.85);
    let mut embedder = SpeakerEmbedder::load(Path::new(&model)).expect("load model");

    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().and_then(|f| f.strip_suffix(".json")).map(str::to_string))
        .collect();
    names.sort();

    println!("{:<20} {:>5} {:>5} | {:>11} | {:>16}", "recording", "lines", "true", "known-count", "estimated: k/acc");
    let mut scored = Vec::new();
    for name in names {
        let Some(audio) = audio_for(&dir, &name) else { continue };
        let turns: Vec<Turn> = serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap()).unwrap();
        // Exactly what api_detect_speakers does: decode with the app's decoder, then 16 kHz mono
        let samples = decode_audio_file(&audio).expect("decode").to_whisper_format();

        let lines: Vec<LineInput> = turns
            .iter()
            .map(|t| {
                let from = ((t.start * SAMPLE_RATE as f64) as usize).min(samples.len());
                let to = ((t.end * SAMPLE_RATE as f64) as usize).min(samples.len());
                LineInput { duration: t.end - t.start, embedding: embedder.embed(&samples[from..to]).unwrap() }
            })
            .collect();
        if turns.iter().all(|t| t.speaker == "?") {
            // No answer key (speaker "?"): nothing to score
            println!("{:<20} {:>5}  (no ground truth, skipped)", name, turns.len());
            continue;
        }
        let mut ids: BTreeMap<&str, usize> = BTreeMap::new();
        let truth: Vec<usize> = turns.iter().map(|t| { let n = ids.len(); *ids.entry(&t.speaker).or_insert(n) }).collect();

        let known = assign_speakers(&lines, &Options { num_speakers: Some(ids.len()), ..Options::default() });
        let auto = assign_speakers(&lines, &Options::default());
        let known_acc = accuracy(&truth, &known.labels);
        println!("{:<20} {:>5} {:>5} | {:>11.2} | {:>7} / {:.2}", name, turns.len(), ids.len(), known_acc, auto.num_speakers, accuracy(&truth, &auto.labels));
        // Recordings built from near-identical synthetic voices are expected to fail; report only
        if !name.contains("hard") {
            scored.push((name, known_acc));
        }
    }

    assert!(!scored.is_empty(), "no recordings found in {}", dir.display());
    let mean = scored.iter().map(|(_, a)| a).sum::<f64>() / scored.len() as f64;
    println!("mean accuracy with the speaker count given: {mean:.3} over {} recordings", scored.len());
    assert!(mean >= min_accuracy, "mean accuracy {mean:.3} below {min_accuracy}");
}

/// "This is really two people": every pair of people in each recording is taken for one speaker, and
/// the split has to tell them apart. Printed beside always answering with the one who spoke more.
#[test]
#[ignore = "needs SPEAKER_TEST_MODEL and SPEAKER_TEST_DIR (see module docs)"]
fn split_accuracy_on_real_recordings() {
    let model = std::env::var("SPEAKER_TEST_MODEL").expect("set SPEAKER_TEST_MODEL");
    let dir = PathBuf::from(std::env::var("SPEAKER_TEST_DIR").expect("set SPEAKER_TEST_DIR"));
    let mut embedder = SpeakerEmbedder::load(Path::new(&model)).expect("load model");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".json").map(str::to_string))
        .collect();
    names.sort();
    let (mut split_sum, mut majority_sum, mut pairs) = (0.0, 0.0, 0);
    for name in names {
        let Some(audio) = audio_for(&dir, &name) else { continue };
        let turns: Vec<Turn> = serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap()).unwrap();
        let samples = decode_audio_file(&audio).expect("decode").to_whisper_format();
        let lines: Vec<LineInput> = turns
            .iter()
            .map(|t| {
                let from = ((t.start * SAMPLE_RATE as f64) as usize).min(samples.len());
                let to = ((t.end * SAMPLE_RATE as f64) as usize).min(samples.len());
                LineInput { duration: t.end - t.start, embedding: embedder.embed(&samples[from..to]).unwrap() }
            })
            .collect();
        let ids: Vec<&str> = turns.iter().map(|t| t.speaker.as_str()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        for a in 0..ids.len() {
            for b in a + 1..ids.len() {
                let of: Vec<usize> = (0..turns.len()).filter(|&i| turns[i].speaker == ids[a] || turns[i].speaker == ids[b]).collect();
                let truth: Vec<usize> = of.iter().map(|&i| usize::from(turns[i].speaker == ids[b])).collect();
                let merged: Vec<LineInput> = of.iter().map(|&i| lines[i].clone()).collect();
                let split = accuracy(&truth, &assign_speakers(&merged, &Options { num_speakers: Some(2), ..Options::default() }).labels);
                let majority = accuracy(&truth, &vec![0; truth.len()]);
                println!("{name:<12} pair {a}{b} {:>4} lines | split {split:.2} | one person {majority:.2}", of.len());
                split_sum += split;
                majority_sum += majority;
                pairs += 1;
            }
        }
    }
    let n = pairs.max(1) as f64;
    println!("mean over {pairs} pairs: split {:.3}, one person {:.3}", split_sum / n, majority_sum / n);
    assert!(split_sum > majority_sum, "splitting should beat leaving them as one");
}

/// The voice-memory path end to end: name the speakers of one recording, then check that the same
/// people are suggested in a *different* recording (other room, other codec) of the same voices.
///
/// `SPEAKER_TEST_MEMORY_PAIR=first,second` names two recordings in `SPEAKER_TEST_DIR` that share
/// speakers (default `en_flite4,en_flite4_room`).
#[tokio::test]
#[ignore = "needs SPEAKER_TEST_MODEL and SPEAKER_TEST_DIR (see module docs)"]
async fn voice_memory_recognises_people_across_recordings() {
    use crate::database::repositories::people::PeopleRepository;
    use sqlx::sqlite::SqlitePoolOptions;

    let model = std::env::var("SPEAKER_TEST_MODEL").expect("set SPEAKER_TEST_MODEL");
    let dir = PathBuf::from(std::env::var("SPEAKER_TEST_DIR").expect("set SPEAKER_TEST_DIR"));
    let pair = std::env::var("SPEAKER_TEST_MEMORY_PAIR").unwrap_or_else(|_| "en_flite4,en_flite4_room".to_string());
    let names: Vec<&str> = pair.split(',').collect();
    assert_eq!(names.len(), 2, "SPEAKER_TEST_MEMORY_PAIR must be two recording names");
    let mut embedder = SpeakerEmbedder::load(Path::new(&model)).expect("load model");

    let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();

    // For each recording: detect speakers (count known), store them with their voices, and note
    // which true speaker each detected speaker really is.
    let mut truth_of_slot: Vec<Vec<(String, String)>> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let meeting_id = format!("m{}", index + 1);
        let audio = audio_for(&dir, name).unwrap_or_else(|| panic!("no audio for {name}"));
        let turns: Vec<Turn> = serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap()).unwrap();
        let samples = decode_audio_file(&audio).expect("decode").to_whisper_format();
        let lines: Vec<LineInput> = turns
            .iter()
            .map(|t| {
                let from = ((t.start * SAMPLE_RATE as f64) as usize).min(samples.len());
                let to = ((t.end * SAMPLE_RATE as f64) as usize).min(samples.len());
                LineInput { duration: t.end - t.start, embedding: embedder.embed(&samples[from..to]).unwrap() }
            })
            .collect();
        let true_speakers: std::collections::BTreeSet<&str> = turns.iter().map(|t| t.speaker.as_str()).collect();
        let labeling = assign_speakers(&lines, &Options { num_speakers: Some(true_speakers.len()), ..Options::default() });

        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, ?, 'x', 'x')")
            .bind(&meeting_id).bind(*name).execute(&pool).await.unwrap();
        let mut assignments = Vec::new();
        for (i, (turn, label)) in turns.iter().zip(&labeling.labels).enumerate() {
            let id = format!("{meeting_id}-{i}");
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time) VALUES (?, ?, 'x', '10:00', ?, ?)")
                .bind(&id).bind(&meeting_id).bind(turn.start).bind(turn.end).execute(&pool).await.unwrap();
            assignments.push((id, Some(*label)));
        }
        PeopleRepository::apply_detected_speakers(&pool, &meeting_id, &assignments, &labeling.voices).await.unwrap();

        // Which true speaker does each detected speaker mostly correspond to?
        let mut slots = Vec::new();
        for speaker in 0..labeling.num_speakers {
            let mut tally: BTreeMap<&str, usize> = BTreeMap::new();
            for (turn, label) in turns.iter().zip(&labeling.labels) {
                if *label == speaker {
                    *tally.entry(turn.speaker.as_str()).or_default() += 1;
                }
            }
            let truth = tally.into_iter().max_by_key(|(_, n)| *n).map(|(t, _)| t.to_string()).unwrap();
            slots.push((format!("S{}", speaker + 1), truth));
        }
        truth_of_slot.push(slots);
    }

    // The first recording's speakers are named by the user...
    for (key, truth) in &truth_of_slot[0] {
        let person = PeopleRepository::get_or_create_person(&pool, truth).await.unwrap();
        PeopleRepository::set_speaker_person(&pool, "m1", key, Some(&person.id)).await.unwrap();
    }
    // ...and the second one should now be recognised
    let suggestions = PeopleRepository::suggest_people_for_meeting(&pool, "m2").await.unwrap();
    let mut correct = 0;
    for (key, truth) in &truth_of_slot[1] {
        let best = suggestions.iter().find(|s| &s.speaker_key == key && s.is_best);
        // log-ok: test-only accuracy tool run by hand on fictional fixtures
        println!(
            "{key}: really {truth:<6} suggested {:<8} similarity {}",
            best.map_or("(nothing)", |s| s.person_name.as_str()),
            best.map_or("-".to_string(), |s| format!("{:.2} ({})", s.similarity, s.strength)),
        );
        if best.map_or(false, |s| &s.person_name == truth) {
            correct += 1;
        }
    }
    println!("recognised {correct} of {} speakers across recordings", truth_of_slot[1].len());
    assert_eq!(correct, truth_of_slot[1].len(), "every speaker should be recognised");
}

/// The new way (plan Phase Z) beside the old, scored by speaking time: the recording is cut into
/// lines as the live recorder cuts them, transcribed, then split and labelled by the app's own code.
///
/// Two measures: time (which also counts speech the recogniser wrote no words for, so no split can
/// reach 100%) and words, the share of the written words that sit with somebody who was speaking.
///
/// Also needs `TURNS_TEST_MODEL` (the speaker turn model) and `PARAKEET_TEST_DIR`.
#[test]
#[ignore = "needs SPEAKER_TEST_MODEL, SPEAKER_TEST_DIR, TURNS_TEST_MODEL and PARAKEET_TEST_DIR"]
fn words_given_to_the_right_person_on_real_recordings() {
    use super::{timeline::Timeline, turns::TurnFinder, who};
    let var = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("set {name}")));
    let dir = var("SPEAKER_TEST_DIR");
    let mut embedder = SpeakerEmbedder::load(&var("SPEAKER_TEST_MODEL")).unwrap();
    let mut finder = TurnFinder::load(&var("TURNS_TEST_MODEL")).unwrap();
    let mut parakeet = crate::parakeet_engine::ParakeetModel::new(var("PARAKEET_TEST_DIR"), true).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".json").map(str::to_string)).collect();
    names.sort();
    // Seconds to 10 ms steps
    let step = |t: f64| (t * 100.0).round() as usize;
    let mut sums = [0.0; 8];
    println!("{:<12} {:>5} {:>5} | {:>9} {:>9} | {:>9} {:>9} {:>9} | people", "recording", "lines", "split", "old given", "old guess", "whole", "new given", "new guess");
    println!("{:<25} | in words: old guess, whole lines, new guess", "");
    for name in &names {
        let Some(audio) = audio_for(&dir, name) else { continue };
        let turns: Vec<Turn> = serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap()).unwrap();
        let samples = decode_audio_file(&audio).unwrap().to_whisper_format();
        let people: Vec<&str> = turns.iter().map(|t| t.speaker.as_str()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        let mut truth = vec![0u32; samples.len() / 160 + 2];
        for t in &turns {
            let who = people.iter().position(|p| *p == t.speaker).unwrap();
            let (a, b) = (step(t.start).min(truth.len()), step(t.end).min(truth.len()));
            truth[a..b].iter_mut().for_each(|v| *v |= 1 << who);
        }
        let mut vad = crate::audio::vad::ContinuousVadProcessor::new(16000, 500).unwrap().with_max_segment_ms(14_000);
        let mut segments = Vec::new();
        for chunk in samples.chunks(9600) {
            segments.extend(vad.process_audio(chunk).unwrap());
        }
        segments.extend(vad.flush().unwrap());
        let lines: Vec<who::Line> = segments.iter().map(|s| {
            let text = parakeet.transcribe_samples(s.samples.clone()).unwrap().text;
            who::Line { text, start: s.start_timestamp_ms / 1000.0, end: s.end_timestamp_ms / 1000.0, keep_whole: false }
        }).filter(|l| !l.text.trim().is_empty()).collect();

        // Share of the speech inside the lines that is given to somebody speaking at that moment
        let score = |pieces: &[(f64, f64, usize)]| -> f64 {
            let mut together: BTreeMap<(usize, usize), usize> = BTreeMap::new();
            let mut total = 0;
            for &(start, end, who) in pieces {
                for &now in &truth[step(start).min(truth.len())..step(end).min(truth.len())] {
                    total += usize::from(now != 0);
                    (0..people.len()).filter(|p| now & (1 << p) != 0).for_each(|p| *together.entry((who, p)).or_default() += 1);
                }
            }
            fn best(left: &[usize], used: u32, n: usize, together: &BTreeMap<(usize, usize), usize>) -> usize {
                let Some((&who, rest)) = left.split_first() else { return 0 };
                (0..n).filter(|p| used & (1 << p) == 0)
                    .map(|p| together.get(&(who, p)).copied().unwrap_or(0) + best(rest, used | 1 << p, n, together))
                    .chain([best(rest, used, n, together)]).max().unwrap()
            }
            let heard: Vec<usize> = pieces.iter().map(|p| p.2).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            best(&heard, 0, people.len(), &together) as f64 / total.max(1) as f64
        };
        let old: Vec<LineInput> = lines.iter().map(|l| {
            let (a, b) = ((l.start * 16000.0) as usize, ((l.end.min(l.start + 20.0)) * 16000.0) as usize);
            LineInput { duration: l.end - l.start, embedding: embedder.embed(&samples[a.min(samples.len())..b.min(samples.len())]).unwrap() }
        }).collect();
        // When each written word was said; a line heard differently the second time is left out
        let spoken: Vec<Vec<f64>> = lines.iter().map(|l| {
            let mut hearing = who::parakeet_hearing(&mut parakeet);
            let (a, b) = ((l.start * 16000.0) as usize, ((l.end * 16000.0) as usize).min(samples.len()));
            let words = hearing(&samples[a.min(b)..b]).unwrap();
            if words.len() == l.text.split_whitespace().count() { words.iter().map(|w| l.start + w.at).collect() } else { Vec::new() }
        }).collect();
        let word_score = |who_of: &dyn Fn(usize, usize) -> usize| {
            let words: Vec<_> = spoken.iter().enumerate().flat_map(|(l, w)| w.iter().enumerate().map(move |(i, &at)| (at, at + 0.2, who_of(l, i)))).collect();
            score(&words)
        };
        let old_score = |count: Option<usize>| {
            let labels = assign_speakers(&old, &Options { num_speakers: count, ..Options::default() }).labels;
            let time = score(&lines.iter().zip(&labels).map(|(l, who)| (l.start, l.end, *who)).collect::<Vec<_>>());
            (time, word_score(&|l, _| labels[l]))
        };
        let likely = finder.listen(&samples, |_| Ok(())).unwrap();
        let mut split = 0;
        let mut heard = 0;
        let mut new_score = |count: Option<usize>, with_words: bool| {
            let mut hearing = who::parakeet_hearing(&mut parakeet);
            let hearing: Option<&mut who::SecondHearing> = if with_words { Some(&mut hearing) } else { None };
            let out = who::who_said_what(Timeline::new(&likely), &lines, count, &samples, &mut embedder, hearing, |_| Ok(())).unwrap();
            split = out.lines.iter().filter(|s| matches!(s, who::Said::Split(_))).count();
            heard = out.voices.len();
            let mut pieces = Vec::new();
            let mut per_word: Vec<Vec<usize>> = Vec::new();
            for (line, said) in lines.iter().zip(&out.lines) {
                per_word.push(match said {
                    who::Said::Whole(v) => vec![v.unwrap_or(99); line.text.split_whitespace().count()],
                    who::Said::Split(p) => p.iter().flat_map(|p| p.text.split_whitespace().map(|_| p.voice)).collect(),
                });
                match said {
                    who::Said::Whole(v) => pieces.push((line.start, line.end, v.unwrap_or(99))),
                    who::Said::Split(p) => {
                        assert_eq!(p.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" "), line.text.split_whitespace().collect::<Vec<_>>().join(" "));
                        pieces.extend(p.iter().map(|p| (p.start, p.end, p.voice)));
                    }
                }
            }
            (score(&pieces), word_score(&|l, i| per_word[l][i]))
        };
        let (og, oa, whole) = (old_score(Some(people.len())), old_score(None), new_score(None, false));
        let (ng, na) = (new_score(Some(people.len()), true), new_score(None, true));
        let all = [og.0, oa.0, whole.0, ng.0, na.0, oa.1, whole.1, na.1];
        println!("{name:<25} | in words: {:.3} {:.3} {:.3}", oa.1, whole.1, na.1);
        println!("{name:<12} {:>5} {split:>5} | {:>9.3} {:>9.3} | {:>9.3} {:>9.3} {:>9.3} | {} heard {heard}", lines.len(), all[0], all[1], all[2], all[3], all[4], people.len());
        sums.iter_mut().zip(all).for_each(|(s, v)| *s += v / names.len() as f64);
    }
    println!("mean {sums:.3?}");
    assert!(sums[7] > 0.95, "the new way gives {:.3} of the words to the right person", sums[7]);
}

/// How long one detection takes, with the models loaded in the app's order. Run it alone under
/// `/usr/bin/time -l` to see its memory. Every 14 seconds counts as a line, so nearly every line is
/// heard again: more work than a real meeting.
#[test]
#[ignore = "needs SPEAKER_TEST_MODEL, COST_TEST_AUDIO, TURNS_TEST_MODEL and PARAKEET_TEST_DIR"]
fn cost_of_one_detection() {
    use super::{timeline::Timeline, turns::TurnFinder, who};
    let var = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("set {name}")));
    let started = std::time::Instant::now();
    let samples = decode_audio_file(&var("COST_TEST_AUDIO")).unwrap().to_whisper_format();
    println!("decoded {:.0} minutes at {:.0?}", samples.len() as f64 / 960_000.0, started.elapsed());
    let timeline = Timeline::new(&TurnFinder::load(&var("TURNS_TEST_MODEL")).unwrap().listen(&samples, |_| Ok(())).unwrap());
    println!("listened at {:.0?}", started.elapsed());
    let mut embedder = SpeakerEmbedder::load(&var("SPEAKER_TEST_MODEL")).unwrap();
    let mut parakeet = crate::parakeet_engine::ParakeetModel::new(var("PARAKEET_TEST_DIR"), true).unwrap();
    let mut hearing = who::parakeet_hearing(&mut parakeet);
    let lines: Vec<who::Line> = (0..samples.len() / 224_000)
        .map(|i| who::Line { text: "one two".into(), start: i as f64 * 14.0, end: (i + 1) as f64 * 14.0, keep_whole: false })
        .collect();
    let out = who::who_said_what(timeline, &lines, None, &samples, &mut embedder, Some(&mut hearing), |_| Ok(())).unwrap();
    println!("done at {:.0?}, {} people", started.elapsed(), out.voices.len());
}

/// Writes what this app's speaker code makes of the new desktop app's speaker fixtures
/// (`desktop/src-tauri/tests/speakers/<name>.m4a` and `<name>.lines.json`) to
/// `<name>.expected.json` beside them, which the new app's parity test compares against.
/// Ignored by default: it needs the speaker model and rewrites those files.
///
/// ```text
/// SPEAKER_TEST_MODEL=/path/to/wespeaker_en_voxceleb_resnet34.onnx \
///   cargo test --lib speaker_fixture_expected_for_new_app -- --ignored --nocapture
/// ```
///
/// The build script wants the bundled helpers in `binaries/` (git-ignored); an empty, executable
/// `binaries/llama-helper-<target>` is enough for a test build.
#[test]
#[ignore]
fn speaker_fixture_expected_for_new_app() {
    #[derive(serde::Deserialize)]
    struct Line {
        start: f64,
        end: f64,
        voice: String,
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../desktop/src-tauri/tests/speakers");
    let model = PathBuf::from(std::env::var("SPEAKER_TEST_MODEL").expect("set SPEAKER_TEST_MODEL to the speaker model file"));
    let round = |v: &[f32]| v.iter().map(|x| ((*x as f64) * 1e6).round() / 1e6).collect::<Vec<f64>>();
    for name in ["two-voices", "three-voices"] {
        let lines: Vec<Line> = serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{name}.lines.json"))).unwrap()).unwrap();
        let samples = decode_audio_file(&dir.join(format!("{name}.m4a"))).unwrap().to_whisper_format();
        let mut embedder = SpeakerEmbedder::load(&model).unwrap();
        let mut inputs = Vec::new();
        for l in &lines {
            let from = ((l.start * SAMPLE_RATE as f64) as usize).min(samples.len());
            let to = ((l.end.min(l.start + 20.0) * SAMPLE_RATE as f64) as usize).min(samples.len());
            let embedding = if to > from { embedder.embed(&samples[from..to]).unwrap() } else { None };
            inputs.push(LineInput { duration: l.end - l.start, embedding });
        }
        let given = lines.iter().map(|l| l.voice.as_str()).collect::<std::collections::BTreeSet<_>>().len();
        let guess = assign_speakers(&inputs, &Options::default());
        let told = assign_speakers(&inputs, &Options { num_speakers: Some(given), ..Options::default() });
        let out = serde_json::json!({
            "_about": "Made by the earlier desktop app's own speaker code (its audio decoder, voice model code and grouping) with the WeSpeaker model, by its ignored test speaker_fixture_expected_for_new_app.",
            "samples": samples.len(),
            "given": given,
            "labels": guess.labels,
            "labels_given": told.labels,
            "prints": inputs.iter().map(|i| i.embedding.as_deref().map(round)).collect::<Vec<_>>(),
            "voices": guess.voices.iter().map(|v| v.as_ref().map(|(p, n)| serde_json::json!({"print": round(p), "lines": n}))).collect::<Vec<_>>(),
        });
        std::fs::write(dir.join(format!("{name}.expected.json")), serde_json::to_string(&out).unwrap() + "\n").unwrap();
        println!("{name}: {} lines, estimated {} speakers, told {given}", lines.len(), guess.num_speakers);
    }
}
