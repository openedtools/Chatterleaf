//! One worker that turns pieces of speech into lines, one at a time, in the order they were
//! spoken. The model loads on the worker while the recording has already started (a first load
//! can take seconds), so pieces wait in the queue meanwhile and nothing is lost. If the model
//! cannot load, the pieces are dropped with one message; the audio is still saved.
//!
//! The queue in memory is bounded: when more than `MAX_WAITING` seconds of speech wait, what comes
//! next is not kept in memory but noted as a stretch to transcribe from the saved audio (`saved`),
//! in its place in the order. After each piece the worker notes how far it got in the meeting
//! folder, so after a crash recovery transcribes from there and no words are lost.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use anyhow::Result;

use super::segmenter::AudioPiece;
use crate::speech::Engine;

/// A piece and which side was louder in it ("mic" or "system"; None with the microphone alone)
#[derive(Debug, Clone)]
pub struct QueuedPiece {
    pub piece: AudioPiece,
    pub side: Option<String>,
}

/// What the worker reports
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerEvent {
    Loading,
    Ready,
    /// The model could not load: why, in words for the person
    Failed(String),
    /// A line was heard. `sequence` counts every piece, so numbers may skip a silent one.
    Line {
        sequence: u64,
        start: f64,
        end: f64,
        text: String,
        side: Option<String>,
        /// How sure the model was, 0 to 1, when it says
        confidence: Option<f32>,
        /// Who spoke, as the engine numbers them, when it tells voices apart
        speaker: Option<String>,
    },
    /// Something the engine wants the person to know (the cloud service was let go)
    Note(String),
    /// A stretch the model failed on twice: noted in the meeting and on screen
    Untranscribed {
        start: f64,
        end: f64,
    },
    /// The words of speech not cut into a piece yet, shown until its line comes (AE5b)
    Preview {
        start: f64,
        text: String,
    },
}

/// What became of a piece sent to the worker
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sent {
    Queued,
    /// The worker is far behind: this piece started a stretch kept on disk
    Held,
    /// The worker is far behind and there is no saved audio to go back to (transcript only): the
    /// piece was let go, so memory stays bounded
    Dropped,
}

pub type Loader = Box<dyn FnOnce() -> Result<Box<dyn Engine>> + Send>;

/// Seconds of speech that may wait in memory before the rest waits on disk
pub const MAX_WAITING: f64 = 300.0;

/// How long without speech before the engine is told (a cloud connection needs a sign of life)
const IDLE: std::time::Duration = std::time::Duration::from_secs(6);

enum Job {
    Piece(QueuedPiece),
    /// Speech still going: its words so far, for the screen only
    Preview(AudioPiece),
    /// A stretch of the recording to transcribe from the saved audio
    Saved {
        start: f64,
        end: f64,
    },
}

/// Parity: the language the words are heard in, which can change while recording (None: the model
/// finds it). Each piece is transcribed in the language chosen when its turn comes.
pub type Language = Arc<Mutex<Option<String>>>;

pub(crate) fn language_now(language: &Language) -> Option<String> {
    language.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

pub struct Transcriber {
    tx: Option<Sender<Job>>,
    handle: Option<JoinHandle<()>>,
    /// Seconds of speech waiting in memory, in thousandths
    waiting_ms: Arc<AtomicU64>,
    /// The stretch being kept on disk instead of in memory, while the worker is far behind
    held: Mutex<Option<(f64, f64)>>,
    limit: f64,
    /// The meeting folder, where the saved audio and the progress note are (None: memory only)
    folder: Option<PathBuf>,
    /// A preview is waiting or being made: no second one is sent
    previewing: Arc<std::sync::atomic::AtomicBool>,
}

impl Transcriber {
    /// Starts the worker; `report` is called on the worker's thread. With a meeting `folder`, the
    /// worker can read the saved audio and notes how far it got there.
    pub fn start(
        load: Loader,
        language: Option<String>,
        folder: Option<PathBuf>,
        report: impl FnMut(WorkerEvent) + Send + 'static,
    ) -> Self {
        Self::start_in(load, Arc::new(Mutex::new(language)), folder, report)
    }

    /// `start`, in a language that can be changed meanwhile
    pub fn start_in(
        load: Loader,
        language: Language,
        folder: Option<PathBuf>,
        mut report: impl FnMut(WorkerEvent) + Send + 'static,
    ) -> Self {
        let worker_folder = folder.clone();
        let (tx, rx) = channel::<Job>();
        let waiting_ms = Arc::new(AtomicU64::new(0));
        let waiting = waiting_ms.clone();
        let previewing = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let previewing_worker = previewing.clone();
        let handle = std::thread::Builder::new()
            .name("recording-transcribe".into())
            .spawn(move || {
                report(WorkerEvent::Loading);
                let mut engine = match load() {
                    Ok(engine) => {
                        report(WorkerEvent::Ready);
                        Some(engine)
                    }
                    Err(e) => {
                        eprintln!("recording: the speech model did not load: {e:#}");
                        report(WorkerEvent::Failed(
                            "The speech model could not be loaded, so this recording is not being transcribed. Its audio is still being saved.".into(),
                        ));
                        None
                    }
                };
                // Counts every piece, so each line has a number of its own
                let mut sequence = 0u64;
                // Progress never passes a stretch that failed, so recovery after a crash tries it
                // again
                let mut stuck: Option<f64> = None;
                loop {
                    let job = match rx.recv_timeout(IDLE) {
                        Ok(job) => job,
                        Err(RecvTimeoutError::Timeout) => {
                            if let Some(engine) = engine.as_mut() {
                                engine.idle();
                                if let Some(note) = engine.note() {
                                    report(WorkerEvent::Note(note));
                                }
                            }
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    let language = language_now(&language);
                    let done = match job {
                        Job::Preview(piece) => {
                            // Once, no second try, and nothing noted: the line itself follows. A
                            // finished piece sent meanwhile goes first, and this preview is dropped.
                            let line_waits = waiting.load(Ordering::SeqCst) > 0;
                            if let Some(engine) = engine.as_mut().filter(|_| !line_waits) {
                                if let Ok(t) = engine.preview(&piece.samples, language.as_deref()) {
                                    let text = t.text.trim().to_string();
                                    if !text.is_empty() {
                                        report(WorkerEvent::Preview { start: piece.start, text });
                                    }
                                }
                            }
                            previewing_worker.store(false, Ordering::SeqCst);
                            continue;
                        }
                        Job::Piece(q) => {
                            let ms = (q.piece.end() - q.piece.start).max(0.0) * 1000.0;
                            if let Some(engine) = engine.as_mut() {
                                match super::saved::hear_piece(engine.as_mut(), &q.piece.samples, language.as_deref()) {
                                    Ok(t) => {
                                        if !t.text.is_empty() {
                                            report(WorkerEvent::Line {
                                                sequence,
                                                start: q.piece.start,
                                                end: q.piece.end(),
                                                text: t.text,
                                                side: q.side.clone(),
                                                confidence: t.confidence,
                                                speaker: t.speaker,
                                            });
                                        }
                                    }
                                    // Failing twice: logged without its words, noted, and the rest go on
                                    Err(e) => {
                                        eprintln!("recording: a piece at {:.1} s was not transcribed: {e:#}", q.piece.start);
                                        stuck.get_or_insert(q.piece.start);
                                        report(WorkerEvent::Untranscribed {
                                            start: q.piece.start,
                                            end: q.piece.end(),
                                        });
                                    }
                                }
                            }
                            sequence += 1;
                            waiting.fetch_sub((ms as u64).min(waiting.load(Ordering::Relaxed)), Ordering::Relaxed);
                            q.piece.end()
                        }
                        Job::Saved { start, end } => {
                            if let (Some(engine), Some(folder)) = (engine.as_mut(), worker_folder.as_ref()) {
                                let read = super::saved::transcribe(folder, start, Some(end), None, engine.as_mut(), language.as_deref(), |h| {
                                    report(WorkerEvent::Line {
                                        sequence,
                                        start: h.start,
                                        end: h.end,
                                        text: h.text,
                                        side: None,
                                        // Late lines from the saved audio say only their words
                                        confidence: None,
                                        speaker: None,
                                    });
                                    sequence += 1;
                                });
                                let failed = match read {
                                    Ok(outcome) => outcome.failed,
                                    Err(e) => {
                                        eprintln!("recording: saved audio not transcribed: {e:#}");
                                        vec![(start, end)]
                                    }
                                };
                                for (a, b) in failed {
                                    stuck.get_or_insert(a);
                                    report(WorkerEvent::Untranscribed { start: a, end: b });
                                }
                            }
                            sequence += 1;
                            end
                        }
                    };
                    if let Some(note) = engine.as_mut().and_then(|e| e.note()) {
                        report(WorkerEvent::Note(note));
                    }
                    // Only once the model is there: without it nothing was transcribed
                    if let (Some(folder), true) = (worker_folder.as_ref(), engine.is_some()) {
                        if let Err(e) = super::saved::mark_progress(folder, stuck.unwrap_or(done)) {
                            eprintln!("recording: progress not noted: {e:#}");
                        }
                    }
                }
            })
            .expect("start the transcription worker");
        Self {
            tx: Some(tx),
            handle: Some(handle),
            waiting_ms,
            held: Mutex::new(None),
            limit: MAX_WAITING,
            folder,
            previewing,
        }
    }

    /// Asks for the words of speech still going, when the worker has nothing else to do and no
    /// preview is waiting. True when it was sent.
    pub fn preview(&self, piece: AudioPiece) -> bool {
        if self.waiting_seconds() > 0.0 || self.previewing.swap(true, Ordering::SeqCst) {
            return false;
        }
        match &self.tx {
            Some(tx) if tx.send(Job::Preview(piece)).is_ok() => true,
            _ => {
                self.previewing.store(false, Ordering::SeqCst);
                false
            }
        }
    }

    /// The most speech that may wait in memory (tests use a small one)
    pub fn with_limit(mut self, seconds: f64) -> Self {
        self.limit = seconds;
        self
    }

    /// Queues a piece. Returns true when this piece started a stretch kept on disk (the worker
    /// is far behind), so the person can be told once.
    pub fn send(&self, piece: QueuedPiece) -> bool {
        self.send_piece(piece) == Sent::Held
    }

    /// Queues a piece, saying what became of it. Without saved audio (transcript only) a piece
    /// that would wait past the limit is let go rather than kept in memory.
    pub fn send_piece(&self, piece: QueuedPiece) -> Sent {
        if self.folder.is_none() && self.waiting_seconds() > self.limit {
            return Sent::Dropped;
        }
        let mut held = self.held.lock().unwrap_or_else(|p| p.into_inner());
        let behind = self.waiting_seconds() > self.limit;
        if self.folder.is_some() && (held.is_some() || behind) {
            // Still far behind: the piece stays on disk, its stretch noted in order
            if held.is_some() && self.waiting_seconds() < self.limit / 2.0 {
                self.release(&mut held);
            } else {
                let started = held.is_none();
                let (start, _) = held.get_or_insert((piece.piece.start, piece.piece.end()));
                *held = Some((*start, piece.piece.end()));
                return if started { Sent::Held } else { Sent::Queued };
            }
        }
        let ms = ((piece.piece.end() - piece.piece.start).max(0.0) * 1000.0) as u64;
        self.waiting_ms.fetch_add(ms, Ordering::Relaxed);
        if let Some(tx) = &self.tx {
            let _ = tx.send(Job::Piece(piece));
        }
        Sent::Queued
    }

    /// Sends the stretch kept on disk, in its place in the order
    fn release(&self, held: &mut Option<(f64, f64)>) {
        if let (Some((start, end)), Some(tx)) = (held.take(), &self.tx) {
            let _ = tx.send(Job::Saved { start, end });
        }
    }

    /// Seconds of speech still waiting to be transcribed
    pub fn waiting_seconds(&self) -> f64 {
        self.waiting_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }

    /// Waits until every piece sent is transcribed and reported, the stretch kept on disk too
    /// (the saved audio must be written by then)
    pub fn finish(mut self) {
        let mut held = self.held.lock().unwrap_or_else(|p| p.into_inner()).take();
        self.release(&mut held);
        self.tx.take();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Transcriber {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::speech::Transcript;
    use std::sync::Mutex;
    use std::time::Duration;

    /// A stand-in engine: says how long each piece was, after a pause like a real model's
    pub(crate) struct Counting {
        pub delay: Duration,
    }

    impl Engine for Counting {
        fn model_id(&self) -> &str {
            "counting"
        }
        fn transcribe(&mut self, audio: &[f32], _language: Option<&str>) -> Result<Transcript> {
            crate::speech::check_piece(audio)?;
            std::thread::sleep(self.delay);
            let loud = audio.iter().any(|s| s.abs() > 0.01);
            Ok(Transcript {
                text: if loud { format!("{} samples", audio.len()) } else { String::new() },
                pieces: vec![],
                confidence: loud.then_some(0.9),
                speaker: None,
            })
        }
    }

    /// A stand-in engine that fails on the calls numbered in `fail` (counted from 1), and is
    /// `Counting` otherwise
    pub(crate) struct Flaky {
        pub calls: usize,
        pub fail: Vec<usize>,
    }

    impl Engine for Flaky {
        fn model_id(&self) -> &str {
            "flaky"
        }
        fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<Transcript> {
            self.calls += 1;
            if self.fail.contains(&self.calls) {
                anyhow::bail!("the model failed");
            }
            Counting { delay: Duration::ZERO }.transcribe(audio, language)
        }
    }

    #[test]
    fn a_piece_failing_once_is_tried_again_and_one_failing_twice_is_noted_and_holds_progress_back() {
        let dir = tempfile::tempdir().unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let t = Transcriber::start(
            // Piece 1 fails once; piece 2 fails twice
            Box::new(|| {
                Ok(Box::new(Flaky {
                    calls: 0,
                    fail: vec![1, 3, 4],
                }) as Box<dyn Engine>)
            }),
            None,
            Some(dir.path().to_path_buf()),
            move |e| seen.lock().unwrap().push(e),
        );
        t.send(piece(0.0, 16_000));
        t.send(piece(2.0, 16_001));
        t.send(piece(4.0, 16_002));
        t.finish();
        let events = events.lock().unwrap();
        let rest: Vec<String> = events[2..]
            .iter()
            .map(|e| match e {
                WorkerEvent::Line { text, .. } => text.clone(),
                WorkerEvent::Untranscribed { start, end } => format!("failed {start:.1}-{end:.1}"),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(rest, vec!["16000 samples", "failed 2.0-3.0", "16002 samples"]);
        assert_eq!(super::super::saved::progress(dir.path()), 2.0, "not past the piece that failed");
    }

    fn piece(start: f64, n: usize) -> QueuedPiece {
        QueuedPiece {
            piece: AudioPiece {
                start,
                samples: vec![0.2; n],
            },
            side: None,
        }
    }

    #[test]
    fn a_preview_is_made_only_when_nothing_waits_and_one_at_a_time() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let t = Transcriber::start(
            Box::new(|| {
                Ok(Box::new(Counting {
                    delay: Duration::from_millis(100),
                }) as Box<dyn Engine>)
            }),
            None,
            None,
            move |e| seen.lock().unwrap().push(e),
        );
        let speech = |n| AudioPiece {
            start: 3.0,
            samples: vec![0.2; n],
        };
        // Model still loading would hold it; wait for it
        while !events.lock().unwrap().contains(&WorkerEvent::Ready) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(t.preview(speech(8_000)));
        assert!(!t.preview(speech(9_000)), "one is already being made");
        std::thread::sleep(Duration::from_millis(250));
        t.send(piece(0.0, 16_000));
        assert!(!t.preview(speech(10_000)), "a line waits: it comes first");
        t.finish();
        let events = events.lock().unwrap();
        let said: Vec<String> = events[2..]
            .iter()
            .map(|e| match e {
                WorkerEvent::Preview { start, text } => format!("preview {start} {text}"),
                WorkerEvent::Line { text, .. } => text.clone(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(said, vec!["preview 3 8000 samples", "16000 samples"]);
    }

    #[test]
    fn a_finished_line_goes_ahead_of_a_preview_asked_for_before_it() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let t = Transcriber::start(
            Box::new(|| {
                std::thread::sleep(Duration::from_millis(200));
                Ok(Box::new(Counting { delay: Duration::ZERO }) as Box<dyn Engine>)
            }),
            None,
            None,
            move |e| seen.lock().unwrap().push(e),
        );
        // Asked for while the model loads, then a finished piece behind it
        assert!(t.preview(AudioPiece {
            start: 0.0,
            samples: vec![0.2; 8_000]
        }));
        t.send(piece(0.0, 16_000));
        t.finish();
        let events = events.lock().unwrap();
        assert!(!events.iter().any(|e| matches!(e, WorkerEvent::Preview { .. })), "{events:?}");
        assert!(events.iter().any(|e| matches!(e, WorkerEvent::Line { .. })));
    }

    #[test]
    fn pieces_sent_while_the_model_loads_wait_and_come_out_in_order() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let t = Transcriber::start(
            Box::new(|| {
                std::thread::sleep(Duration::from_millis(300));
                Ok(Box::new(Counting {
                    delay: Duration::from_millis(5),
                }) as Box<dyn Engine>)
            }),
            None,
            None,
            move |e| seen.lock().unwrap().push(e),
        );
        for i in 0..5 {
            t.send(piece(i as f64, 16_000 + i));
        }
        assert!(t.waiting_seconds() > 4.9);
        t.finish();
        let events = events.lock().unwrap();
        assert_eq!(events[0], WorkerEvent::Loading);
        assert_eq!(events[1], WorkerEvent::Ready);
        let texts: Vec<String> = events[2..]
            .iter()
            .map(|e| match e {
                WorkerEvent::Line { text, .. } => text.clone(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            texts,
            vec!["16000 samples", "16001 samples", "16002 samples", "16003 samples", "16004 samples"]
        );
    }

    #[test]
    fn a_model_that_fails_to_load_says_so_once_and_drops_the_pieces() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let t = Transcriber::start(Box::new(|| Err(anyhow::anyhow!("no such file"))), None, None, move |e| {
            seen.lock().unwrap().push(e)
        });
        t.send(piece(0.0, 100));
        t.send(piece(1.0, 100));
        t.finish();
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[1], WorkerEvent::Failed(m) if m.contains("still being saved")));
    }

    #[test]
    fn silent_and_failing_pieces_make_no_line_and_the_rest_go_on() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let t = Transcriber::start(
            Box::new(|| Ok(Box::new(Counting { delay: Duration::ZERO }) as Box<dyn Engine>)),
            None,
            None,
            move |e| seen.lock().unwrap().push(e),
        );
        t.send(QueuedPiece {
            piece: AudioPiece {
                start: 0.0,
                samples: vec![0.0; 100],
            },
            side: None,
        });
        // Longer than an engine takes
        t.send(piece(1.0, 31 * 16_000));
        t.send(piece(40.0, 200));
        t.finish();
        let lines: Vec<u64> = events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                WorkerEvent::Line { sequence, .. } => Some(*sequence),
                _ => None,
            })
            .collect();
        assert_eq!(lines, vec![2]);
    }

    #[test]
    fn without_saved_audio_a_worker_far_behind_lets_pieces_go_rather_than_hold_them_all() {
        // Transcript only: no folder. A slow model and a limit of 2 s of waiting speech.
        let t = Transcriber::start(
            Box::new(|| Ok(Box::new(Counting { delay: Duration::from_millis(300) }) as Box<dyn Engine>)),
            None,
            None,
            |_| {},
        )
        .with_limit(2.0);
        let sent: Vec<Sent> = (0..6).map(|i| t.send_piece(piece(i as f64, 16_000))).collect();
        t.finish();
        assert_eq!(&sent[..3], &[Sent::Queued, Sent::Queued, Sent::Queued]);
        assert!(sent[3..].iter().all(|s| *s == Sent::Dropped), "{sent:?}");
    }

    /// Says the language each piece was asked for in
    struct Asked;

    impl Engine for Asked {
        fn model_id(&self) -> &str {
            "asked"
        }
        fn transcribe(&mut self, _audio: &[f32], language: Option<&str>) -> Result<Transcript> {
            Ok(Transcript {
                text: language.unwrap_or("found").to_string(),
                ..Default::default()
            })
        }
    }

    #[test]
    fn a_language_chosen_while_recording_counts_from_the_next_piece() {
        let (tx, rx) = channel();
        let language: Language = Arc::new(Mutex::new(None));
        let t = Transcriber::start_in(Box::new(|| Ok(Box::new(Asked) as Box<dyn Engine>)), language.clone(), None, move |e| {
            if let WorkerEvent::Line { text, .. } = e {
                let _ = tx.send(text);
            }
        });
        t.send(piece(0.0, 16_000));
        assert_eq!(rx.recv().unwrap(), "found");
        *language.lock().unwrap() = Some("de".into());
        t.send(piece(2.0, 16_000));
        assert_eq!(rx.recv().unwrap(), "de");
        *language.lock().unwrap() = None;
        t.send(piece(4.0, 16_000));
        assert_eq!(rx.recv().unwrap(), "found");
        t.finish();
    }
}
