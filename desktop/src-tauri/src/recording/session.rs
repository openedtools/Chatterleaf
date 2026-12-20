//! One recording, from start to saved. Audio arrives from the capture streams as `Feed` blocks;
//! one thread mixes it, writes it to the checkpoints, and cuts the speech into pieces for the
//! transcription worker, which writes each line into the library and the meeting's folder as it
//! is heard. Stop finishes the transcription, joins the audio and marks the meeting saved.
//!
//! The meeting, its folder and its first files exist before any audio is taken, and a lock file
//! in the folder says the recording is alive, so recovery (`recover`) never touches a recording
//! that is still going and always finds one that is not.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{Local, Utc};
use serde::Serialize;
use tokio::runtime::Handle;

use super::checkpoint::{CheckpointWriter, CHECKPOINT_DIR};
use super::db::{self, NewLine};
use super::files::{self, Devices, Metadata, SegmentFile, TranscriptFile};
use super::join;
use super::mixer::{Mixed, Mixer, MIX_RATE};
use super::queue::{Loader, QueuedPiece, Transcriber, WorkerEvent};
use super::resample::Resampler;
use super::segmenter::{AudioPiece, PauseSegmenter};
use crate::library::Library;
use crate::speech::audio::SAMPLE_RATE;

/// Marks a recording that is still going: held locked while it records
pub const LOCK_FILE: &str = ".recording.lock";
/// How this app signs the folders it records into (in metadata.json)
pub const WRITER: &str = "chatterleaf-desktop";
/// Level readings per second for the voice line (the line steps at 12 frames a second)
const LEVELS_PER_SECOND: usize = 12;
/// Which side spoke is judged in bins of this many samples (0.1 s)
const SIDE_BIN: usize = MIX_RATE as usize / 10;
/// After this long of nothing but digital silence from the microphone, the person is told
const SILENT_MIC_SECONDS: f64 = 6.0;

/// Where a block of audio came from
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Microphone,
    System,
}

/// Audio and news from the capture streams: mono samples at the device's rate
#[derive(Debug)]
pub enum Feed {
    Audio {
        source: Source,
        rate: u32,
        samples: Vec<f32>,
    },
    /// A stream stopped (a device unplugged, or refused)
    Lost {
        source: Source,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Recording,
    Paused,
    Saving,
    Saved,
}

/// A transcribed line as the screen shows it
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveLine {
    pub id: String,
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub side: Option<String>,
}

/// What the window hears about a recording (one event, `recording`, with a `kind`)
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecEvent {
    State {
        phase: Phase,
        seconds: f64,
        meeting_id: String,
    },
    /// Loudness of the last twelfth of a second, 0 to 1, peak-like
    Level {
        peak: f32,
        seconds: f64,
    },
    Line {
        line: LiveLine,
    },
    /// The speech model: "loading", "ready" or "failed"
    Model {
        state: String,
        message: Option<String>,
    },
    /// Something the person should know; the recording goes on
    Problem {
        message: String,
    },
    Saved {
        meeting_id: String,
        audio_file: Option<String>,
        problem: Option<String>,
    },
}

pub type Emit = Arc<dyn Fn(RecEvent) + Send + Sync>;

/// Everything about the recording now, for a window that opens in the middle of one
#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub phase: Phase,
    pub meeting_id: String,
    pub title: String,
    pub folder: String,
    pub seconds: f64,
    pub lines: Vec<LiveLine>,
    pub model: String,
    pub model_message: Option<String>,
    pub microphone: Option<String>,
    pub system_audio: Option<String>,
    pub bookmarks: Vec<f64>,
    pub waiting_seconds: f64,
    pub problems: Vec<String>,
}

/// What a recording needs to start
pub struct Plan {
    /// The recordings folder
    pub root: PathBuf,
    /// Empty for the default name ("Meeting, 20 Dec 2026 09:05")
    pub title: String,
    pub devices: Devices,
    pub with_system: bool,
    pub ffmpeg: Option<PathBuf>,
    pub language: Option<String>,
}

/// How a recording ended
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stopped {
    pub meeting_id: String,
    pub folder: String,
    pub seconds: f64,
    pub lines: usize,
    pub audio_file: Option<String>,
    pub problem: Option<String>,
}

enum Control {
    Pause,
    Resume,
    Bookmark(Sender<f64>),
    Stop(Sender<Stopped>),
}

pub struct Session {
    feed: Sender<Feed>,
    control: Sender<Control>,
    snapshot: Arc<Mutex<Snapshot>>,
    thread: Option<JoinHandle<()>>,
    pub meeting_id: String,
    pub folder: PathBuf,
}

/// The default name for a new recording, as the other apps name theirs
pub fn default_title(now: chrono::DateTime<Local>) -> String {
    format!("Meeting, {}", now.format("%-d %b %Y %H:%M"))
}

pub(crate) fn lock(folder: &Path) -> Result<File> {
    let file = File::create(folder.join(LOCK_FILE))?;
    file.try_lock()
        .map_err(|e| anyhow::anyhow!("the recording's lock was not taken: {e}"))?;
    Ok(file)
}

/// True when a live recording holds the folder's lock
pub fn is_live(folder: &Path) -> bool {
    let Ok(file) = File::options().write(true).open(folder.join(LOCK_FILE)) else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(_) => true,
    }
}

impl Session {
    /// Starts a recording. `feed` is the channel the capture streams already send into (opened
    /// first, so a microphone that cannot open stops the start before anything is made); audio
    /// that arrives meanwhile waits in it.
    pub fn start(
        plan: Plan,
        library: Arc<Library>,
        rt: Handle,
        loader: Loader,
        emit: Emit,
        feed: (Sender<Feed>, Receiver<Feed>),
    ) -> Result<Session> {
        let now = Utc::now();
        let title = if plan.title.trim().is_empty() {
            default_title(Local::now())
        } else {
            plan.title.trim().to_string()
        };
        let folder = files::make_meeting_folder(&plan.root, &title, now)?;
        let made = (|| -> Result<(File, String, Metadata)> {
            let lock = lock(&folder)?;
            let meeting_id = db::new_meeting_id();
            let metadata = Metadata {
                version: "1.0".into(),
                meeting_id: Some(meeting_id.clone()),
                meeting_name: Some(title.clone()),
                created_at: files::time_text(now),
                completed_at: None,
                duration_seconds: None,
                devices: plan.devices.clone(),
                audio_file: join::AUDIO_FILE.into(),
                transcript_file: files::TRANSCRIPT_FILE.into(),
                sample_rate: MIX_RATE,
                status: files::STATUS_RECORDING.into(),
                mode: Some("audio".into()),
                bookmarks: Vec::new(),
                writer: Some(WRITER.into()),
                extra: Default::default(),
            };
            metadata.write(&folder)?;
            TranscriptFile::new().write(&folder)?;
            let created = crate::writes::now_text();
            rt.block_on(library.recording_create(&meeting_id, &title, &created, Some(&folder.to_string_lossy())))
                .context("the meeting could not be added to the library")?;
            Ok((lock, meeting_id, metadata))
        })();
        let (lock, meeting_id, metadata) = match made {
            Ok(made) => made,
            Err(e) => {
                // Nothing was recorded yet: leave no empty folder behind
                let _ = std::fs::remove_dir_all(&folder);
                return Err(e);
            }
        };
        let checkpoints = CheckpointWriter::create(&folder.join(CHECKPOINT_DIR), MIX_RATE)?;
        let snapshot = Arc::new(Mutex::new(Snapshot {
            phase: Phase::Recording,
            meeting_id: meeting_id.clone(),
            title: title.clone(),
            folder: folder.to_string_lossy().into_owned(),
            seconds: 0.0,
            lines: Vec::new(),
            model: "loading".into(),
            model_message: None,
            microphone: plan.devices.microphone.clone(),
            system_audio: plan.devices.system_audio.clone(),
            bookmarks: Vec::new(),
            waiting_seconds: 0.0,
            problems: Vec::new(),
        }));
        let transcriber = Transcriber::start(
            loader,
            plan.language.clone(),
            line_writer(
                library.clone(),
                rt.clone(),
                folder.clone(),
                meeting_id.clone(),
                snapshot.clone(),
                emit.clone(),
            ),
        );
        let (feed_tx, feed_rx) = feed;
        let (control_tx, control_rx) = channel();
        let mix = Mixing {
            feed: feed_rx,
            control: control_rx,
            mixer: Mixer::new(plan.with_system),
            with_system: plan.with_system,
            mic_rate: None,
            system_rate: None,
            to16: Resampler::new(MIX_RATE, SAMPLE_RATE),
            segmenter: PauseSegmenter::default(),
            checkpoints,
            audio_failed: false,
            transcriber: Some(transcriber),
            samples: 0,
            peak: 0.0,
            peak_count: 0,
            bin: (0, 0.0, 0.0),
            sides: Vec::new(),
            mic_heard: false,
            mic_told: false,
            paused: false,
            metadata,
            folder: folder.clone(),
            library,
            rt,
            emit: emit.clone(),
            snapshot: snapshot.clone(),
            ffmpeg: plan.ffmpeg,
            lock: Some(lock),
            meeting_id: meeting_id.clone(),
        };
        emit(RecEvent::State {
            phase: Phase::Recording,
            seconds: 0.0,
            meeting_id: meeting_id.clone(),
        });
        let thread = std::thread::Builder::new().name("recording-mix".into()).spawn(move || mix.run())?;
        Ok(Session {
            feed: feed_tx,
            control: control_tx,
            snapshot,
            thread: Some(thread),
            meeting_id,
            folder,
        })
    }

    /// Where capture streams send their audio
    pub fn feeder(&self) -> Sender<Feed> {
        self.feed.clone()
    }

    /// Notes a new microphone (after the person switched mid-recording)
    pub fn set_microphone(&self, name: Option<String>) {
        if let Ok(mut s) = self.snapshot.lock() {
            s.microphone = name;
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().map(|s| s.clone()).unwrap_or_else(|p| p.into_inner().clone())
    }

    pub fn pause(&self) {
        let _ = self.control.send(Control::Pause);
    }

    pub fn resume(&self) {
        let _ = self.control.send(Control::Resume);
    }

    /// Marks this moment; returns its time in the recording
    pub fn bookmark(&self) -> Option<f64> {
        let (tx, rx) = channel();
        self.control.send(Control::Bookmark(tx)).ok()?;
        rx.recv_timeout(Duration::from_secs(5)).ok()
    }

    /// Ends the recording and waits until it is saved: the last words transcribed, the audio
    /// joined, the meeting marked finished
    pub fn stop(mut self) -> Stopped {
        let (tx, rx) = channel();
        let _ = self.control.send(Control::Stop(tx));
        let stopped = rx.recv().unwrap_or_else(|_| Stopped {
            meeting_id: self.meeting_id.clone(),
            folder: self.folder.to_string_lossy().into_owned(),
            seconds: 0.0,
            lines: 0,
            audio_file: None,
            problem: Some("The recording stopped unexpectedly. It will be recovered the next time Chatterleaf opens.".into()),
        });
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        stopped
    }
}

/// What the transcription worker does with each line: into the library, into the folder's
/// transcripts.json, onto the screen
fn line_writer(
    library: Arc<Library>,
    rt: Handle,
    folder: PathBuf,
    meeting_id: String,
    snapshot: Arc<Mutex<Snapshot>>,
    emit: Emit,
) -> impl FnMut(WorkerEvent) + Send + 'static {
    let mut file = TranscriptFile::new();
    let mut told_library = false;
    let mut told_file = false;
    move |event| match event {
        WorkerEvent::Loading | WorkerEvent::Ready | WorkerEvent::Failed(_) => {
            let (state, message) = match event {
                WorkerEvent::Loading => ("loading", None),
                WorkerEvent::Ready => ("ready", None),
                WorkerEvent::Failed(m) => ("failed", Some(m)),
                WorkerEvent::Line { .. } => unreachable!(),
            };
            if let Ok(mut s) = snapshot.lock() {
                s.model = state.into();
                s.model_message = message.clone();
            }
            emit(RecEvent::Model {
                state: state.into(),
                message,
            });
        }
        WorkerEvent::Line {
            sequence,
            start,
            end,
            text,
            side,
        } => {
            let now = Utc::now();
            let line = NewLine {
                id: db::new_line_id(),
                text: text.clone(),
                clock: now.format("%H:%M:%S").to_string(),
                start,
                end,
            };
            if let Err(e) = rt.block_on(library.recording_add_line(&meeting_id, &line)) {
                eprintln!("recording: a line was not saved to the library: {e:#}");
                if !told_library {
                    told_library = true;
                    emit(RecEvent::Problem {
                        message: "Lines could not be saved to the library just now. They are kept in the recording's folder and added when it is recovered.".into(),
                    });
                }
            }
            let seg = SegmentFile {
                id: format!("seg_{sequence}"),
                text: text.clone(),
                audio_start_time: start,
                audio_end_time: end,
                duration: end - start,
                display_time: line.clock.clone(),
                confidence: 1.0,
                sequence_id: sequence,
                speaker: side.clone(),
            };
            if let Err(e) = file.put(&folder, seg) {
                eprintln!("recording: transcripts.json not written: {e:#}");
                if !told_file {
                    told_file = true;
                    emit(RecEvent::Problem {
                        message: "The recording's folder could not be written to. Lines still go into the library.".into(),
                    });
                }
            }
            let live = LiveLine {
                id: line.id,
                text,
                start,
                end,
                side,
            };
            if let Ok(mut s) = snapshot.lock() {
                s.lines.push(live.clone());
            }
            emit(RecEvent::Line { line: live });
        }
    }
}

struct Mixing {
    feed: Receiver<Feed>,
    control: Receiver<Control>,
    mixer: Mixer,
    with_system: bool,
    mic_rate: Option<(u32, Resampler)>,
    system_rate: Option<(u32, Resampler)>,
    to16: Resampler,
    segmenter: PauseSegmenter,
    checkpoints: CheckpointWriter,
    audio_failed: bool,
    transcriber: Option<Transcriber>,
    /// Samples recorded at the mix rate (paused time left out)
    samples: u64,
    peak: f32,
    peak_count: usize,
    /// The side bin being filled: samples, microphone energy, system energy
    bin: (usize, f32, f32),
    sides: Vec<(f32, f32)>,
    mic_heard: bool,
    mic_told: bool,
    paused: bool,
    metadata: Metadata,
    folder: PathBuf,
    library: Arc<Library>,
    rt: Handle,
    emit: Emit,
    snapshot: Arc<Mutex<Snapshot>>,
    ffmpeg: Option<PathBuf>,
    lock: Option<File>,
    meeting_id: String,
}

fn resampled(slot: &mut Option<(u32, Resampler)>, rate: u32, samples: &[f32]) -> Vec<f32> {
    // A device that comes back at another rate gets a new resampler
    if slot.as_ref().is_none_or(|(r, _)| *r != rate) {
        *slot = Some((rate, Resampler::new(rate, MIX_RATE)));
    }
    slot.as_mut().expect("set above").1.push(samples)
}

impl Mixing {
    fn seconds(&self) -> f64 {
        self.samples as f64 / MIX_RATE as f64
    }

    fn problem(&self, message: &str) {
        if let Ok(mut s) = self.snapshot.lock() {
            if !s.problems.iter().any(|p| p == message) {
                s.problems.push(message.to_string());
            }
        }
        (self.emit)(RecEvent::Problem {
            message: message.to_string(),
        });
    }

    fn run(mut self) {
        loop {
            loop {
                let control = match self.control.try_recv() {
                    Ok(control) => control,
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    // The session was dropped without a stop: save what there is
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.stop();
                        return;
                    }
                };
                match control {
                    Control::Pause if !self.paused => self.pause(),
                    Control::Resume if self.paused => {
                        self.paused = false;
                        self.mixer = Mixer::new(self.with_system);
                        self.set_phase(Phase::Recording);
                    }
                    Control::Bookmark(reply) => {
                        let at = self.seconds();
                        self.bookmark(at);
                        let _ = reply.send(at);
                    }
                    Control::Stop(reply) => {
                        let stopped = self.stop();
                        let _ = reply.send(stopped);
                        return;
                    }
                    _ => {}
                }
            }
            match self.feed.recv_timeout(Duration::from_millis(40)) {
                Ok(feed) => {
                    self.take(feed);
                    while let Ok(feed) = self.feed.try_recv() {
                        self.take(feed);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(40)),
            }
            if !self.paused {
                let mixed = self.mixer.take();
                self.process(mixed);
            }
        }
    }

    fn take(&mut self, feed: Feed) {
        match feed {
            Feed::Audio { source, rate, samples } => {
                if self.paused || rate == 0 {
                    return;
                }
                match source {
                    Source::Microphone => {
                        let s = resampled(&mut self.mic_rate, rate, &samples);
                        self.mixer.push_mic(&s);
                    }
                    Source::System => {
                        let s = resampled(&mut self.system_rate, rate, &samples);
                        self.mixer.push_system(&s);
                    }
                }
            }
            Feed::Lost { source } => self.problem(match source {
                Source::Microphone => "The microphone stopped sending sound (perhaps it was unplugged). Choose another microphone to go on; what was recorded is kept.",
                Source::System => "The computer's sound stopped reaching Chatterleaf. The microphone is still recorded.",
            }),
        }
    }

    fn process(&mut self, mixed: Mixed) {
        if mixed.samples.is_empty() {
            return;
        }
        if let Err(e) = self.checkpoints.push(&mixed.samples) {
            if !self.audio_failed {
                self.audio_failed = true;
                eprintln!("recording: audio not written: {e:#}");
                self.problem("The audio could not be written to the disk (is it full?). The transcript goes on.");
            }
        }
        for (i, s) in mixed.samples.iter().enumerate() {
            self.peak = self.peak.max(s.abs());
            self.peak_count += 1;
            if self.peak_count >= MIX_RATE as usize / LEVELS_PER_SECOND {
                let seconds = (self.samples + i as u64 + 1) as f64 / MIX_RATE as f64;
                (self.emit)(RecEvent::Level { peak: self.peak, seconds });
                self.peak = 0.0;
                self.peak_count = 0;
            }
            if self.with_system {
                let m = mixed.mic.get(i).copied().unwrap_or(0.0);
                let y = mixed.system.get(i).copied().unwrap_or(0.0);
                self.bin.0 += 1;
                self.bin.1 += m * m;
                self.bin.2 += y * y;
                if self.bin.0 >= SIDE_BIN {
                    self.sides.push((self.bin.1, self.bin.2));
                    self.bin = (0, 0.0, 0.0);
                }
            }
        }
        if !self.mic_heard && mixed.mic.iter().any(|s| *s != 0.0) {
            self.mic_heard = true;
        }
        self.samples += mixed.samples.len() as u64;
        if let Ok(mut s) = self.snapshot.lock() {
            s.seconds = self.seconds();
            s.waiting_seconds = self.transcriber.as_ref().map_or(0.0, Transcriber::waiting_seconds);
        }
        if !self.mic_heard && !self.mic_told && self.seconds() >= SILENT_MIC_SECONDS {
            self.mic_told = true;
            self.problem(super::permissions::SILENT_MICROPHONE);
        }
        let low = self.to16.push(&mixed.samples);
        let pieces = self.segmenter.push(&low);
        self.send(pieces);
    }

    fn send(&mut self, pieces: impl IntoIterator<Item = AudioPiece>) {
        for piece in pieces {
            let side = self.side_of(&piece);
            if let Some(t) = &self.transcriber {
                t.send(QueuedPiece { piece, side });
            }
        }
    }

    /// "mic" or "system", whichever was louder over the piece (only when both are recorded)
    fn side_of(&self, piece: &AudioPiece) -> Option<String> {
        if !self.with_system {
            return None;
        }
        let first = (piece.start * 10.0).floor() as usize;
        let last = ((piece.end() * 10.0).ceil() as usize).min(self.sides.len());
        let (m, s) = self
            .sides
            .get(first..last)
            .unwrap_or(&[])
            .iter()
            .fold((0.0, 0.0), |(a, b), (m, s)| (a + m, b + s));
        if m == 0.0 && s == 0.0 {
            None
        } else if m >= s {
            Some("mic".into())
        } else {
            Some("system".into())
        }
    }

    fn set_phase(&self, phase: Phase) {
        if let Ok(mut s) = self.snapshot.lock() {
            s.phase = phase;
        }
        (self.emit)(RecEvent::State {
            phase,
            seconds: self.seconds(),
            meeting_id: self.meeting_id.clone(),
        });
    }

    /// Everything heard so far is written and cut, so nothing waits through the pause
    fn settle(&mut self) {
        let rest = self.mixer.drain();
        self.process(rest);
        // The resampler's last few samples stay in its window; a pause of a millisecond's sound
        let rest = self.segmenter.flush();
        self.send(rest);
        if let Err(e) = self.checkpoints.flush() {
            eprintln!("recording: audio not written at pause: {e:#}");
        }
    }

    fn pause(&mut self) {
        self.settle();
        // Fresh filters after the pause: their last millisecond from before it must not sound
        // again when the recording resumes
        self.mic_rate = None;
        self.system_rate = None;
        self.to16 = Resampler::new(MIX_RATE, SAMPLE_RATE);
        self.paused = true;
        self.set_phase(Phase::Paused);
    }

    fn bookmark(&mut self, at: f64) {
        self.metadata.bookmarks.push(at);
        if let Err(e) = self.metadata.write(&self.folder) {
            eprintln!("recording: bookmark not written to metadata.json: {e:#}");
        }
        if let Err(e) = self
            .rt
            .block_on(self.library.recording_bookmarks(&self.meeting_id, &self.metadata.bookmarks))
        {
            eprintln!("recording: bookmark not written to the library: {e:#}");
        }
        if let Ok(mut s) = self.snapshot.lock() {
            s.bookmarks = self.metadata.bookmarks.clone();
        }
    }

    fn stop(&mut self) -> Stopped {
        if !self.paused {
            // Audio already sent before the stop is part of the recording
            while let Ok(feed) = self.feed.try_recv() {
                self.take(feed);
            }
            self.settle();
        }
        self.set_phase(Phase::Saving);
        if let Err(e) = self.checkpoints.finish() {
            eprintln!("recording: last audio not written: {e:#}");
        }
        if let Some(t) = self.transcriber.take() {
            t.finish();
        }
        let lines = self.snapshot.lock().map(|s| s.lines.len()).unwrap_or(0);
        let mut problem = None;
        let joined = match join::join(&self.folder, self.ffmpeg.as_deref()) {
            Ok(joined) => joined,
            Err(e) => {
                eprintln!("recording: audio not joined: {e:#}");
                problem = Some(
                    "The audio pieces could not be joined into one file. They are kept, and joined the next time Chatterleaf opens."
                        .to_string(),
                );
                None
            }
        };
        let seconds = self.seconds();
        self.metadata.status = files::STATUS_COMPLETED.into();
        self.metadata.completed_at = Some(files::time_text(Utc::now()));
        self.metadata.duration_seconds = Some(joined.as_ref().map_or(seconds, |j| j.seconds));
        self.metadata.audio_file = joined
            .as_ref()
            .map(|j| j.file_name.clone())
            .unwrap_or_else(|| join::AUDIO_FILE.into());
        if problem.is_some() {
            // Left "recording", so the next start joins the pieces
            self.metadata.status = files::STATUS_RECORDING.into();
        }
        if let Err(e) = self.metadata.write(&self.folder) {
            eprintln!("recording: metadata.json not finished: {e:#}");
        }
        let folder = self.folder.to_string_lossy().into_owned();
        if let Err(e) = self
            .rt
            .block_on(self.library.recording_finish(&self.meeting_id, joined.is_some(), None))
        {
            eprintln!("recording: the meeting was not marked finished: {e:#}");
            problem.get_or_insert(
                "The meeting could not be marked finished in the library. Its files are safe in the recording's folder.".into(),
            );
        }
        if problem.is_none() {
            if let Some(lock) = self.lock.take() {
                let _ = lock.unlock();
            }
            let _ = std::fs::remove_file(self.folder.join(LOCK_FILE));
        }
        let audio_file = joined.map(|j| j.file_name);
        if let Ok(mut s) = self.snapshot.lock() {
            s.phase = Phase::Saved;
        }
        (self.emit)(RecEvent::Saved {
            meeting_id: self.meeting_id.clone(),
            audio_file: audio_file.clone(),
            problem: problem.clone(),
        });
        Stopped {
            meeting_id: self.meeting_id.clone(),
            folder,
            seconds,
            lines,
            audio_file,
            problem,
        }
    }
}
