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
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{Local, Utc};
use serde::Serialize;
use tokio::runtime::Handle;

use super::capture::{now_ms, Tap};
use super::checkpoint::{CheckpointWriter, CHECKPOINT_DIR};
use super::db::{self, NewLine};
use super::files::{self, Devices, Loss, LossKind, Metadata, SegmentFile, TranscriptFile};
use super::join;
use super::mixer::{Mixed, Mixer, MIX_RATE};
use super::queue::{Loader, QueuedPiece, Sent, Transcriber, WorkerEvent};
use super::resample::Resampler;
use super::segmenter::{AudioPiece, PauseSegmenter};
use crate::library::Library;
use crate::speech::audio::SAMPLE_RATE;
use crate::who_spoke::apply::Said;

/// Marks a recording that is still going: held locked while it records
pub const LOCK_FILE: &str = ".recording.lock";

/// AE6: a recording into a notes-first meeting that could not start: the meeting loses the
/// folder it was given, and the files made for it go (the folder too, if that empties it)
pub(crate) fn undo_into(library: &Library, rt: &Handle, folder: &Path, meeting_id: &str, before: &super::db::Adopted) {
    if let Err(e) = rt.block_on(library.recording_unadopt(meeting_id, &folder.to_string_lossy(), before)) {
        eprintln!("recording: a meeting to record into could not be given back its Record: {e:#}");
    }
    for name in [LOCK_FILE, files::METADATA_FILE, files::TRANSCRIPT_FILE] {
        let _ = std::fs::remove_file(folder.join(name));
    }
    let pieces = folder.join(CHECKPOINT_DIR);
    if !crate::retention::files::is_link(&pieces) {
        let _ = std::fs::remove_dir_all(&pieces);
    }
    let _ = std::fs::remove_dir(folder);
}
/// How this app signs the folders it records into (in metadata.json)
pub const WRITER: &str = "chatterleaf-desktop";
/// Level readings per second for the voice line (the line steps at 12 frames a second)
const LEVELS_PER_SECOND: usize = 12;
/// Which side spoke is judged in bins of this many samples (0.1 s)
const SIDE_BIN: usize = MIX_RATE as usize / 10;
/// After this long of nothing but digital silence from the microphone, the person is told
const SILENT_MIC_SECONDS: f64 = 6.0;
/// A device that has sent nothing for this long is treated as gone quiet: the person is told,
/// and when no device sends anything the time goes on as silence
const ABSENT_MS: u64 = 2000;
/// A device switched to waits at most this long for the one before it to close
const HANDOVER_MS: u64 = 1000;
/// How many messages may wait between the capture streams and the recording
pub const FEED_SLOTS: usize = 256;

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
    /// A block of audio (a file played as a device, and tests)
    Audio { source: Source, rate: u32, samples: Vec<f32> },
    /// A device's stream opened: its ring, read from now on (a later one for the same source
    /// takes over once the earlier has closed)
    Tap(Tap),
    /// A stream stopped (a device unplugged, or refused)
    Lost { source: Source },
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
    /// How sure the speech model was, 0 to 1, when it says (the dot beside unsure lines)
    pub confidence: Option<f32>,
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
    /// The words of speech still going, lighter on screen until its line replaces them (AE5b)
    Preview {
        start: f64,
        text: String,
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
    /// The cloud service the sound goes to changed (none: it stays here now)
    Service {
        name: Option<String>,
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
    /// Parity: the language the words are heard in (None: the model finds it)
    pub language: Option<String>,
    /// The cloud service the sound goes to now ("Soniox"); none when it stays here
    pub service: Option<String>,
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
    /// False for "Transcript only": no audio is written at any point, only the words
    pub keep_audio: bool,
    /// "thoughts" for Record my thoughts; None for a meeting
    pub kind: Option<String>,
    /// More recorded into this meeting, as a new part (AE5b)
    pub continues: Option<super::continuing::Continues>,
    /// Words shown as they are spoken, before each line is final (AE5b)
    pub live_preview: bool,
    /// AE6: the meeting made with notes only that this recording goes into
    pub into: Option<String>,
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
    /// The engine told the voices apart, and its speakers are the meeting's
    #[serde(skip)]
    pub speakers_known: bool,
}

enum Control {
    Pause,
    Resume,
    Bookmark(Sender<f64>),
    Stop(Sender<Stopped>),
}

pub struct Session {
    feed: SyncSender<Feed>,
    control: Sender<Control>,
    snapshot: Arc<Mutex<Snapshot>>,
    thread: Option<JoinHandle<()>>,
    /// Keeps the meeting's time fresh until the save is done
    heartbeat: Option<super::heartbeat::Heartbeat>,
    /// Parity: changed from the live transcript's Language
    language: super::queue::Language,
    pub meeting_id: String,
    pub folder: PathBuf,
}

/// A recording's controls, apart from the session itself
#[derive(Clone)]
pub struct Controls {
    control: Sender<Control>,
    language: super::queue::Language,
    snapshot: Arc<Mutex<Snapshot>>,
}

impl Controls {
    /// Parity: the language from the next words on (None: the model finds it)
    pub fn set_language(&self, language: Option<String>) {
        *self.language.lock().unwrap_or_else(|p| p.into_inner()) = language.clone();
        self.snapshot.lock().unwrap_or_else(|p| p.into_inner()).language = language;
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
}

/// The default name for a new recording, as the other apps name theirs
pub fn default_title(now: chrono::DateTime<Local>) -> String {
    format!("Meeting, {}", now.format("%-d %b %Y %H:%M"))
}

pub(crate) fn lock(folder: &Path) -> Result<File> {
    let file = files::create_private(&folder.join(LOCK_FILE))?;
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
        feed: (SyncSender<Feed>, Receiver<Feed>),
    ) -> Result<Session> {
        let now = Utc::now();
        let continues = plan.continues.clone();
        let title = if let Some(c) = &continues {
            c.title.clone()
        } else if plan.title.trim().is_empty() {
            match plan.kind.as_deref() {
                Some(super::options::THOUGHTS) => super::options::thoughts_title(Local::now()),
                _ => default_title(Local::now()),
            }
        } else {
            plan.title.trim().to_string()
        };
        let folder_name = continues.as_ref().map_or_else(|| title.clone(), super::continuing::part_title);
        let folder = files::make_meeting_folder(&plan.root, &folder_name, now)?;
        let made = (|| -> Result<(File, String, Metadata, Option<super::db::Adopted>)> {
            let lock = lock(&folder)?;
            let meeting_id = match (&continues, &plan.into) {
                (Some(c), _) => c.meeting_id.clone(),
                (None, Some(into)) => into.clone(),
                (None, None) => db::new_meeting_id(),
            };
            let mut metadata = Metadata {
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
                mode: Some(
                    if plan.keep_audio {
                        "audio"
                    } else {
                        super::options::TRANSCRIPT_ONLY
                    }
                    .into(),
                ),
                bookmarks: Vec::new(),
                losses: Vec::new(),
                writer: Some(WRITER.into()),
                extra: Default::default(),
            };
            if let Some(c) = &continues {
                c.into_metadata(&mut metadata);
            }
            metadata.write(&folder)?;
            TranscriptFile::new().write(&folder)?;
            let created = crate::writes::now_text();
            let adopted = if let Some(c) = &continues {
                // A part of a meeting already there: its row says where the part is
                rt.block_on(library.continue_begin(c, &folder, &created))
                    .context("the new part could not be noted in the meeting")?;
                None
            } else if plan.into.is_some() {
                // AE6: a notes-first meeting gets its recording folder
                let before = rt
                    .block_on(library.recording_adopt(&meeting_id, &folder.to_string_lossy()))
                    .context("the meeting to record into could not be given its folder")?;
                if let Err(e) = rt.block_on(library.recording_mark(&meeting_id, plan.keep_audio, None)) {
                    // The meeting goes back to notes only, so Record is offered again
                    let _ = rt.block_on(library.recording_unadopt(&meeting_id, &folder.to_string_lossy(), &before));
                    return Err(e.context("the meeting's kind could not be noted"));
                }
                Some(before)
            } else {
                rt.block_on(library.recording_create(&meeting_id, &title, &created, Some(&folder.to_string_lossy())))
                    .context("the meeting could not be added to the library")?;
                rt.block_on(library.recording_mark(&meeting_id, plan.keep_audio, plan.kind.as_deref()))
                    .context("the meeting's kind could not be noted")?;
                None
            };
            Ok((lock, meeting_id, metadata, adopted))
        })();
        let (lock, meeting_id, metadata, adopted) = match made {
            Ok(made) => made,
            Err(e) => {
                // Nothing was recorded yet: the files made here go, and the folder if that
                // empties it
                for name in [LOCK_FILE, files::METADATA_FILE, files::TRANSCRIPT_FILE] {
                    let _ = std::fs::remove_file(folder.join(name));
                }
                let _ = std::fs::remove_dir(&folder);
                return Err(e);
            }
        };
        // AE6: a notes-first meeting that got its folder goes back to notes only if anything
        // below fails, so Record is offered again and no lock is left behind
        let undo = adopted.map(|before| (library.clone(), rt.clone(), folder.clone(), meeting_id.clone(), before));
        let started = (move || -> Result<Session> {
            // Fresh in the library from now until the save is done, so the earlier app never takes it
            // for a recording left unfinished
            let heartbeat = super::heartbeat::Heartbeat::start(library.clone(), rt.clone(), meeting_id.clone(), super::heartbeat::EVERY);
            // Transcript only: nothing is written to disk but the words
            let checkpoints = if plan.keep_audio {
                Some(CheckpointWriter::create(&folder.join(CHECKPOINT_DIR), MIX_RATE)?)
            } else {
                None
            };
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
                language: plan.language.clone(),
                service: None,
            }));
            let language: super::queue::Language = Arc::new(Mutex::new(plan.language.clone()));
            // Said first, before the model's news
            emit(RecEvent::State {
                phase: Phase::Recording,
                seconds: 0.0,
                meeting_id: meeting_id.clone(),
            });
            let untranscribed = Arc::new(Mutex::new(Vec::new()));
            let voices = Voices::default();
            let words = Words::new(library.clone(), rt.clone(), meeting_id.clone(), folder.clone());
            let transcriber = Transcriber::start_in(
                loader,
                language.clone(),
                plan.keep_audio.then(|| folder.clone()),
                line_writer(
                    words.clone(),
                    continues.as_ref().map_or(0.0, |c| c.offset),
                    snapshot.clone(),
                    emit.clone(),
                    untranscribed.clone(),
                    voices.clone(),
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
                taps: Vec::new(),
                scratch: Vec::new(),
                resampled: Vec::new(),
                losses: Vec::new(),
                untranscribed,
                voices,
                words,
                thoughts: plan.kind.as_deref() == Some(super::options::THOUGHTS),
                absent: [false, false],
                busy_told: false,
                heard_ms: now_ms(),
                disk_loss: None,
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
                continues,
                live_preview: plan.live_preview,
                previewed_at: 0.0,
            };
            let thread = std::thread::Builder::new().name("recording-mix".into()).spawn(move || mix.run())?;
            Ok(Session {
                feed: feed_tx,
                control: control_tx,
                snapshot,
                thread: Some(thread),
                heartbeat: Some(heartbeat),
                language,
                meeting_id,
                folder,
            })
        })();
        if let (Err(_), Some((library, rt, folder, id, before))) = (&started, undo) {
            undo_into(&library, &rt, &folder, &id, &before);
        }
        started
    }

    /// Where capture streams send their audio
    pub fn feeder(&self) -> SyncSender<Feed> {
        self.feed.clone()
    }

    /// Parity: something to tell the person, also in a window that opens later
    pub fn tell(&self, message: String) {
        if let Ok(mut s) = self.snapshot.lock() {
            s.problems.push(message);
        }
    }

    /// Notes a new microphone (after the person switched mid-recording)
    pub fn set_microphone(&self, name: Option<String>) {
        if let Ok(mut s) = self.snapshot.lock() {
            s.microphone = name;
        }
    }

    /// Notes the cloud service the sound goes to, for the screen
    pub fn set_service(&self, name: Option<String>) {
        if let Ok(mut s) = self.snapshot.lock() {
            s.service = name;
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().map(|s| s.clone()).unwrap_or_else(|p| p.into_inner().clone())
    }

    /// Pause, resume and bookmark, usable without holding the session (they never wait on a
    /// device being opened)
    pub fn controls(&self) -> Controls {
        Controls {
            control: self.control.clone(),
            language: self.language.clone(),
            snapshot: self.snapshot.clone(),
        }
    }

    pub fn pause(&self) {
        self.controls().pause();
    }

    pub fn resume(&self) {
        self.controls().resume();
    }

    /// Marks this moment; returns its time in the recording
    pub fn bookmark(&self) -> Option<f64> {
        self.controls().bookmark()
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
            speakers_known: false,
        });
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Some(h) = self.heartbeat.take() {
            h.stop();
        }
        stopped
    }
}

/// Each line written and who spoke it, as an engine that tells voices apart numbers them
type Voices = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// Lines the library or the folder would not take when they were heard: tried again at the stop,
/// and after it while the app is open if neither has them
#[derive(Clone)]
struct Words {
    library: Arc<Library>,
    rt: Handle,
    meeting_id: String,
    folder: PathBuf,
    /// Not in the library yet
    unsaved: Arc<Mutex<Vec<NewLine>>>,
    /// transcripts.json as it should be, and the lines (by id) the one on the disk lacks
    file: Arc<Mutex<(TranscriptFile, Vec<String>)>>,
}

impl Words {
    fn new(library: Arc<Library>, rt: Handle, meeting_id: String, folder: PathBuf) -> Self {
        Self {
            library,
            rt,
            meeting_id,
            folder,
            unsaved: Arc::default(),
            file: Arc::new(Mutex::new((TranscriptFile::new(), Vec::new()))),
        }
    }

    /// Puts a line in the library and in the folder; which of them took it
    fn save(&self, line: &NewLine, seg: SegmentFile) -> (bool, bool) {
        let in_library = match self.rt.block_on(self.library.recording_add_line(&self.meeting_id, line)) {
            Ok(_) => true,
            Err(e) => {
                eprintln!("recording: a line was not saved to the library: {e:#}");
                self.unsaved.lock().unwrap_or_else(|p| p.into_inner()).push(line.clone());
                false
            }
        };
        let mut file = self.file.lock().unwrap_or_else(|p| p.into_inner());
        // Kept in memory even when it cannot be written
        let in_folder = match file.0.put(&self.folder, seg) {
            Ok(()) => {
                file.1.clear();
                true
            }
            Err(e) => {
                eprintln!("recording: transcripts.json not written: {e:#}");
                file.1.push(line.id.clone());
                false
            }
        };
        (in_library, in_folder)
    }

    /// Tries again whatever was refused, and says what is still missing where
    fn save_again(&self) -> Missing {
        let mut file = self.file.lock().unwrap_or_else(|p| p.into_inner());
        if !file.1.is_empty() {
            match file.0.write(&self.folder) {
                Ok(()) => file.1.clear(),
                Err(e) => eprintln!("recording: transcripts.json still not written: {e:#}"),
            }
        }
        let mut unsaved = self.unsaved.lock().unwrap_or_else(|p| p.into_inner());
        while let Some(line) = unsaved.first() {
            if let Err(e) = self.rt.block_on(self.library.recording_add_line(&self.meeting_id, line)) {
                eprintln!("recording: a line is still not in the library: {e:#}");
                break;
            }
            unsaved.remove(0);
        }
        if unsaved.iter().any(|l| file.1.contains(&l.id)) {
            Missing::Everywhere
        } else if !unsaved.is_empty() {
            Missing::InLibrary
        } else {
            Missing::Nothing
        }
    }

    /// Goes on trying after the stop, until one of the two places has every line. Ends too when
    /// the meeting's folder is gone (deleted) while the folder it was in is there.
    fn keep_trying(self, emit: Emit) {
        let gone = |f: &Path| !f.exists() && f.parent().is_some_and(Path::exists);
        let spawned = std::thread::Builder::new().name("recording-words".into()).spawn(move || loop {
            std::thread::sleep(SAVE_AGAIN_EVERY);
            if gone(&self.folder) {
                return;
            }
            if self.save_again() != Missing::Everywhere {
                return emit(RecEvent::Problem {
                    message: LINES_SAVED.into(),
                });
            }
        });
        if let Err(e) = spawned {
            eprintln!("recording: lines not saved are not tried again: {e}");
        }
    }
}

/// Where some lines are still missing
#[derive(Clone, Copy, PartialEq)]
enum Missing {
    Nothing,
    /// In the folder only: the next start adds them
    InLibrary,
    /// In neither: only this app, while it is open, has them
    Everywhere,
}

/// What the transcription worker does with each line: into the library, into the folder's
/// transcripts.json, onto the screen
fn line_writer(
    words: Words,
    // Where this recording starts on the meeting's timeline (later than 0 for a part added to a
    // meeting)
    offset: f64,
    snapshot: Arc<Mutex<Snapshot>>,
    emit: Emit,
    untranscribed: Arc<Mutex<Vec<Loss>>>,
    voices: Voices,
) -> impl FnMut(WorkerEvent) + Send + 'static {
    let mut told_library = false;
    let mut told_file = false;
    let mut told_neither = false;
    move |event| match event {
        WorkerEvent::Untranscribed { start, end } => {
            let loss = Loss {
                at: start,
                seconds: end - start,
                kind: LossKind::Untranscribed,
            };
            let message = format!("{}. The audio is kept; the meeting's notes say where.", loss.describe());
            if let Ok(mut u) = untranscribed.lock() {
                u.push(loss);
            }
            if let Ok(mut s) = snapshot.lock() {
                s.problems.push(message.clone());
            }
            emit(RecEvent::Problem { message });
        }
        WorkerEvent::Note(message) => {
            if let Ok(mut s) = snapshot.lock() {
                s.problems.push(message.clone());
                s.service = None;
            }
            emit(RecEvent::Service { name: None });
            emit(RecEvent::Problem { message });
        }
        WorkerEvent::Preview { start, text } => emit(RecEvent::Preview { start, text }),
        WorkerEvent::Loading | WorkerEvent::Ready | WorkerEvent::Failed(_) => {
            let (state, message) = match event {
                WorkerEvent::Loading => ("loading", None),
                WorkerEvent::Ready => ("ready", None),
                WorkerEvent::Failed(m) => ("failed", Some(m)),
                _ => unreachable!(),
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
            confidence,
            speaker,
        } => {
            let now = Utc::now();
            let line = NewLine {
                id: db::new_line_id(),
                text: text.clone(),
                clock: now.format("%H:%M:%S").to_string(),
                start: start + offset,
                end: end + offset,
            };
            if let Ok(mut v) = voices.lock() {
                v.push((line.id.clone(), speaker));
            }
            let seg = SegmentFile {
                id: format!("seg_{sequence}"),
                text: text.clone(),
                audio_start_time: start,
                audio_end_time: end,
                duration: end - start,
                display_time: line.clock.clone(),
                // Written as the earlier app writes it: 1 when the engine does not say
                confidence: confidence.unwrap_or(1.0),
                sequence_id: sequence,
                speaker: side.clone(),
            };
            // Each said once
            let (told, message) = match words.save(&line, seg) {
                (true, true) => (&mut told_neither, None),
                (false, true) => (
                    &mut told_library,
                    Some("Lines could not be saved to the library just now. They are kept in the recording's folder and added when the recording ends."),
                ),
                (true, false) => (
                    &mut told_file,
                    Some("The recording's folder could not be written to. Lines still go into the library."),
                ),
                (false, false) => (&mut told_neither, Some(LINES_NOWHERE)),
            };
            if let Some(message) = message.filter(|_| !*told) {
                *told = true;
                emit(RecEvent::Problem { message: message.into() });
            }
            let live = LiveLine {
                id: line.id,
                text,
                start,
                end,
                side,
                confidence,
            };
            if let Ok(mut s) = snapshot.lock() {
                s.lines.push(live.clone());
            }
            emit(RecEvent::Line { line: live });
        }
    }
}

/// A device's ring as the recording reads it
struct TapState {
    tap: Tap,
    resampler: Resampler,
    overruns_seen: u64,
    opened_ms: u64,
}

struct Mixing {
    feed: Receiver<Feed>,
    taps: Vec<TapState>,
    scratch: Vec<f32>,
    resampled: Vec<f32>,
    /// Stretches where sound was lost, for the notes
    losses: Vec<Loss>,
    /// Stretches the speech model failed on twice, filled in by the worker
    untranscribed: Arc<Mutex<Vec<Loss>>>,
    voices: Voices,
    words: Words,
    /// Record my thoughts: one person, so nobody is numbered
    thoughts: bool,
    /// The person was told this source went quiet (microphone, system)
    absent: [bool; 2],
    busy_told: bool,
    /// When sound last came from any device, or silence was last put in its place
    heard_ms: u64,
    /// The disk stretch being lost now: its index in `losses`
    disk_loss: Option<usize>,
    control: Receiver<Control>,
    mixer: Mixer,
    with_system: bool,
    mic_rate: Option<(u32, Resampler)>,
    system_rate: Option<(u32, Resampler)>,
    to16: Resampler,
    segmenter: PauseSegmenter,
    /// None for "Transcript only"
    checkpoints: Option<CheckpointWriter>,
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
    /// The meeting this recording adds a part to
    continues: Option<super::continuing::Continues>,
    live_preview: bool,
    /// When the last preview was asked for, in seconds of the recording
    previewed_at: f64,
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
            match self.feed.recv_timeout(Duration::from_millis(20)) {
                Ok(feed) => {
                    self.take(feed);
                    while let Ok(feed) = self.feed.try_recv() {
                        self.take(feed);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(20)),
            }
            self.read_taps();
            self.watch_devices();
            if !self.paused {
                let mixed = self.mixer.take();
                self.process(mixed);
                // Audio already taken in reaches the disk within half a second even when no
                // more arrives
                self.save(&[]);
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
            Feed::Tap(tap) => {
                if let Ok(mut s) = self.snapshot.lock() {
                    match tap.source {
                        Source::Microphone => s.microphone = Some(tap.name.clone()),
                        Source::System => s.system_audio = Some(tap.name.clone()),
                    }
                }
                self.taps.push(TapState {
                    resampler: Resampler::new(tap.rate, MIX_RATE),
                    // A new ring: anything it could not hold, even before this, was lost
                    overruns_seen: 0,
                    opened_ms: now_ms(),
                    tap,
                });
            }
            Feed::Lost { source } => self.problem(match source {
                Source::Microphone => "The microphone stopped sending sound (perhaps it was unplugged). Chatterleaf goes on with the computer's usual microphone if there is one, or choose another. What was recorded is kept.",
                Source::System => "The computer's sound stopped reaching Chatterleaf. The microphone is still recorded.",
            }),
        }
    }

    /// Into the checkpoints. When the disk will not take it, the person is told, the stretch is
    /// counted as lost (and later written as silence, so times stay right), and the recording
    /// goes on.
    fn save(&mut self, samples: &[f32]) {
        let at = self.seconds();
        let Some(checkpoints) = self.checkpoints.as_mut() else { return };
        let result = checkpoints.push(samples);
        let dropped = checkpoints.dropped();
        let gap = checkpoints.gap();
        if let Err(e) = result {
            if !self.audio_failed {
                self.audio_failed = true;
                eprintln!("recording: audio not written: {e:#}");
                self.problem(DISK_FULL);
                self.losses.push(Loss {
                    at,
                    seconds: 0.0,
                    kind: LossKind::Disk,
                });
                self.disk_loss = Some(self.losses.len() - 1);
            }
        }
        if let Some(i) = self.disk_loss {
            let before: f64 = self.losses[..i]
                .iter()
                .filter(|l| l.kind == LossKind::Disk)
                .map(|l| l.seconds)
                .sum();
            self.losses[i].seconds = dropped as f64 / MIX_RATE as f64 - before;
            if gap == 0 && self.audio_failed {
                self.audio_failed = false;
                self.disk_loss = None;
                self.problem(DISK_BACK);
            }
        }
    }

    /// Reads every device's ring into the mix. A device switched to waits until the one before
    /// it has closed and emptied, so their sound follows on in order.
    fn read_taps(&mut self) {
        let now = now_ms();
        for source in [Source::Microphone, Source::System] {
            while let Some(i) = self.taps.iter().position(|t| t.tap.source == source) {
                let newer = self.taps.iter().skip(i + 1).find(|t| t.tap.source == source).map(|t| t.opened_ms);
                self.read_tap(i);
                let t = &self.taps[i];
                let done = t.tap.stats.closed.load(Ordering::Relaxed) && t.tap.ring.is_empty();
                let handed_over = newer.is_some_and(|opened| now.saturating_sub(opened) > HANDOVER_MS);
                if done || handed_over {
                    // Its last samples are in; the next one takes over
                    self.taps.remove(i);
                    continue;
                }
                break;
            }
        }
    }

    fn read_tap(&mut self, i: usize) {
        let paused = self.paused;
        let t = &mut self.taps[i];
        let n = t.tap.ring.slots();
        self.scratch.clear();
        if let Ok(chunk) = t.tap.ring.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            if !paused {
                self.scratch.extend_from_slice(a);
                self.scratch.extend_from_slice(b);
            }
            chunk.commit_all();
        }
        // Samples that found the ring full: silence in their place, so the time stays right
        let overruns = t.tap.stats.overruns.load(Ordering::Relaxed);
        let lost = overruns.saturating_sub(t.overruns_seen);
        t.overruns_seen = overruns;
        let rate = t.tap.rate.max(1);
        let source = t.tap.source;
        if lost > 0 && !paused {
            self.scratch.extend(std::iter::repeat_n(0.0, lost as usize));
        }
        if self.scratch.is_empty() {
            return;
        }
        self.heard_ms = now_ms();
        self.resampled.clear();
        let t = &mut self.taps[i];
        t.resampler.push_into(&self.scratch, &mut self.resampled);
        match source {
            Source::Microphone => self.mixer.push_mic(&self.resampled),
            Source::System => self.mixer.push_system(&self.resampled),
        }
        if lost > 0 && !paused {
            // The silence went in at the end of what was just read
            let queued = self.mixer.queued(source == Source::System) as f64 / MIX_RATE as f64;
            let secs = lost as f64 / rate as f64;
            self.lose_at(LossKind::Busy, self.seconds() + queued - secs, secs);
            if !self.busy_told {
                self.busy_told = true;
                self.problem(TOO_BUSY);
            }
        }
    }

    /// Adds to the stretch of this kind being lost now, or starts one
    fn lose(&mut self, kind: LossKind, seconds: f64) {
        self.lose_at(kind, self.seconds(), seconds);
    }

    fn lose_at(&mut self, kind: LossKind, at: f64, seconds: f64) {
        let at = at.max(0.0);
        if let Some(last) = self.losses.iter_mut().rev().find(|l| l.kind == kind) {
            // Within a few seconds of the last: the same stretch
            if at - (last.at + last.seconds) < 5.0 {
                last.seconds += seconds;
                return;
            }
        }
        self.losses.push(Loss { at, seconds, kind });
    }

    /// A device that sends nothing is never waited on in silence: the person is told, and when
    /// no device sends anything the time goes on, the stretch kept as silence
    fn watch_devices(&mut self) {
        if self.taps.is_empty() || self.paused {
            self.heard_ms = now_ms();
            return;
        }
        let now = now_ms();
        let mut all_quiet = true;
        for (k, source) in [Source::Microphone, Source::System].into_iter().enumerate() {
            let last = self
                .taps
                .iter()
                .filter(|t| t.tap.source == source)
                .map(|t| t.tap.stats.last_ms.load(Ordering::Relaxed).max(t.opened_ms))
                .max();
            let Some(last) = last else { continue };
            let quiet = now.saturating_sub(last) > ABSENT_MS;
            if !quiet {
                all_quiet = false;
            }
            if quiet && !self.absent[k] {
                self.absent[k] = true;
                self.problem(match source {
                    Source::Microphone => MIC_QUIET,
                    Source::System => SYSTEM_QUIET,
                });
            } else if !quiet && self.absent[k] {
                self.absent[k] = false;
            }
        }
        // Once every device is quiet, the time goes on with them, as silence
        if all_quiet && now > self.heard_ms {
            let ms = now - self.heard_ms;
            if ms > ASLEEP_MS {
                // Windows' clock goes on while the computer sleeps. Nothing was recorded then, so
                // the recording goes on from here, as it does on the Mac
                eprintln!("recording: the computer slept for {} s", ms / 1000);
                self.heard_ms = now;
                return;
            }
            let n = (ms * MIX_RATE as u64 / 1000) as usize;
            self.mixer.push_mic(&vec![0.0; n]);
            self.heard_ms = now;
            self.lose(LossKind::NoSound, ms as f64 / 1000.0);
        }
    }

    fn process(&mut self, mixed: Mixed) {
        if mixed.samples.is_empty() {
            return;
        }
        self.save(&mixed.samples);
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
        // About once a second, the words of speech still going
        if self.live_preview && self.seconds() - self.previewed_at >= PREVIEW_EVERY {
            if let (Some(t), Some(piece)) = (self.transcriber.as_ref(), self.segmenter.unfinished(PREVIEW_SECONDS)) {
                if piece.samples.len() >= SAMPLE_RATE as usize / 2 && t.preview(piece) {
                    self.previewed_at = self.seconds();
                }
            }
        }
    }

    fn send(&mut self, pieces: impl IntoIterator<Item = AudioPiece>) {
        for piece in pieces {
            let side = self.side_of(&piece);
            let (start, end) = (piece.start, piece.end());
            match self.transcriber.as_ref().map(|t| t.send_piece(QueuedPiece { piece, side })) {
                Some(Sent::Held) => self.problem(BEHIND),
                // Transcript only, far behind: noted where words were skipped (AE5b)
                Some(Sent::Dropped) => {
                    let joins = self
                        .losses
                        .last()
                        .is_some_and(|l| l.kind == LossKind::Untranscribed && start - (l.at + l.seconds) < 1.0);
                    if joins {
                        if let Some(l) = self.losses.last_mut() {
                            l.seconds = end - l.at;
                        }
                    } else {
                        self.losses.push(Loss {
                            at: start,
                            seconds: end - start,
                            kind: LossKind::Untranscribed,
                        });
                        self.problem(SKIPPING);
                    }
                }
                _ => {}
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
        if let Some(Err(e)) = self.checkpoints.as_mut().map(CheckpointWriter::flush) {
            eprintln!("recording: audio not written at pause: {e:#}");
        }
    }

    fn pause(&mut self) {
        self.settle();
        // Fresh filters after the pause: their last millisecond from before it must not sound
        // again when the recording resumes
        self.mic_rate = None;
        self.system_rate = None;
        for t in &mut self.taps {
            t.resampler = Resampler::new(t.tap.rate, MIX_RATE);
        }
        self.to16 = Resampler::new(MIX_RATE, SAMPLE_RATE);
        self.paused = true;
        self.set_phase(Phase::Paused);
    }

    /// The bookmarks and lost stretches in the meeting's notes; a part's go after the earlier
    /// ones, moved onto the meeting's timeline
    fn write_notes(&self) -> anyhow::Result<bool> {
        match &self.continues {
            None => self.rt.block_on(
                self.library
                    .recording_notes(&self.meeting_id, &self.metadata.bookmarks, &self.losses),
            ),
            Some(c) => {
                let marks: Vec<f64> = self.metadata.bookmarks.iter().map(|m| m + c.offset).collect();
                let losses: Vec<Loss> = self
                    .losses
                    .iter()
                    .map(|l| Loss {
                        at: l.at + c.offset,
                        ..l.clone()
                    })
                    .collect();
                self.rt.block_on(self.library.continue_notes(&self.meeting_id, &marks, &losses))
            }
        }
    }

    /// A second press within a second, or while paused, is the same bookmark
    fn bookmark(&mut self, at: f64) {
        if !self.metadata.bookmarks.iter().any(|m| (m - at).abs() < 1.0) {
            self.metadata.bookmarks.push(at);
        }
        if let Err(e) = self.metadata.write(&self.folder) {
            eprintln!("recording: bookmark not written to metadata.json: {e:#}");
        }
        if let Err(e) = self.write_notes() {
            eprintln!("recording: bookmark not written to the library: {e:#}");
        }
        if let Ok(mut s) = self.snapshot.lock() {
            s.bookmarks = self.metadata.bookmarks.clone();
        }
    }

    /// The engine's speakers become the meeting's, written the way detection writes its own, when
    /// it named nearly every line. Not for a part added to a meeting: its numbers are not the
    /// earlier parts' people.
    fn keep_speakers(&self) -> bool {
        if self.continues.is_some() || self.thoughts {
            return false;
        }
        let heard = self.voices.lock().map(|v| speakers_of(&v)).unwrap_or_default();
        let Some(heard) = heard else { return false };
        match self.rt.block_on(self.library.speakers_detected(&self.meeting_id, &heard, &[])) {
            Ok(_) => true,
            Err(e) => {
                eprintln!("recording: the service's speakers were not saved: {e:#}");
                false
            }
        }
    }

    fn stop(&mut self) -> Stopped {
        if !self.paused {
            // Audio already sent before the stop is part of the recording
            while let Ok(feed) = self.feed.try_recv() {
                self.take(feed);
            }
            self.read_taps();
            self.settle();
        }
        self.set_phase(Phase::Saving);
        if let Some(Err(e)) = self.checkpoints.as_mut().map(CheckpointWriter::finish) {
            eprintln!("recording: last audio not written: {e:#}");
        }
        if let Some(t) = self.transcriber.take() {
            t.finish();
        }
        let lines = self.snapshot.lock().map(|s| s.lines.len()).unwrap_or(0);
        if let Ok(mut u) = self.untranscribed.lock() {
            self.losses.append(&mut u);
        }
        // The model never loaded: nothing was made into words, so the whole of it waits for one
        let no_model = self.checkpoints.is_some() && self.samples > 0 && self.snapshot.lock().is_ok_and(|s| s.model == "failed");
        if no_model {
            self.losses.push(Loss {
                at: 0.0,
                seconds: self.seconds(),
                kind: LossKind::Untranscribed,
            });
        }
        self.losses.sort_by(|a, b| a.at.total_cmp(&b.at));
        // Something the next start must finish (the join); a notice alone leaves the meeting done
        let mut problem = None;
        let mut notice = None;
        match self.words.save_again() {
            Missing::Nothing => {}
            Missing::InLibrary => problem = Some(LINES_WAIT.to_string()),
            Missing::Everywhere => {
                problem = Some(LINES_HELD.to_string());
                self.words.clone().keep_trying(self.emit.clone());
            }
        }
        let joined = match if self.checkpoints.is_some() {
            join::join(&self.folder, self.ffmpeg.as_deref())
        } else {
            Ok(None)
        } {
            Ok(joined) => joined,
            Err(e) => {
                eprintln!("recording: audio not joined: {e:#}");
                let said = "The audio pieces could not be joined into one file. They are kept, and joined the next time Chatterleaf opens.";
                // Never in place of what is said about the words
                problem = Some(problem.map_or(said.to_string(), |p| format!("{p} {said}")));
                None
            }
        };
        let seconds = self.seconds();
        let gap = self.checkpoints.as_ref().map_or(0, CheckpointWriter::gap);
        if gap > 0 {
            let complete = !self.losses.iter().any(|l| l.kind == LossKind::Untranscribed);
            notice = Some(format!(
                "About {} s of audio could not be saved because the disk would not take it.{}",
                (gap as f64 / MIX_RATE as f64).ceil(),
                if complete { " The transcript is complete." } else { "" }
            ));
        }
        if no_model {
            notice = Some(notice.map_or(NO_MODEL.to_string(), |n| format!("{n} {NO_MODEL}")));
        }
        self.metadata.losses = self.losses.clone();
        if !self.losses.is_empty() {
            if let Err(e) = self.write_notes() {
                eprintln!("recording: lost audio not noted: {e:#}");
            }
        }
        self.metadata.status = files::STATUS_COMPLETED.into();
        self.metadata.completed_at = Some(files::time_text(Utc::now()));
        self.metadata.duration_seconds = Some(joined.as_ref().map_or(seconds, |j| j.seconds));
        self.metadata.audio_file = match (&joined, self.checkpoints.is_some()) {
            (Some(j), _) => j.file_name.clone(),
            (None, true) => join::AUDIO_FILE.into(),
            // Transcript only: there is no audio file
            (None, false) => String::new(),
        };
        if problem.is_some() || self.continues.is_some() {
            // Left "recording", so the next start joins the pieces; a part is marked done only once
            // its audio is joined onto the meeting's (below)
            self.metadata.status = files::STATUS_RECORDING.into();
        }
        if let Err(e) = self.metadata.write(&self.folder) {
            eprintln!("recording: metadata.json not finished: {e:#}");
        }
        // A part's own folder goes once it is joined: the meeting's folder is where it is
        let folder = self
            .continues
            .as_ref()
            .map_or(&self.folder, |c| &c.meeting_folder)
            .to_string_lossy()
            .into_owned();
        let finished = match &self.continues {
            // A part: joined onto the meeting's audio once its own is whole (below)
            Some(_) => Ok(()),
            None => self
                .rt
                .block_on(self.library.recording_finish(&self.meeting_id, joined.is_some(), None)),
        };
        if let Err(e) = finished {
            eprintln!("recording: the meeting was not marked finished: {e:#}");
            problem.get_or_insert(
                "The meeting could not be marked finished in the library. Its files are safe in the recording's folder.".into(),
            );
        }
        let speakers_known = self.keep_speakers();
        if problem.is_none() {
            if let Some(lock) = self.lock.take() {
                let _ = lock.unlock();
            }
            let _ = std::fs::remove_file(self.folder.join(LOCK_FILE));
        }
        if problem.is_none() {
            // Everything it marked is done or noted in the meeting
            let _ = std::fs::remove_file(self.folder.join(super::saved::PROGRESS_FILE));
        }
        if let (Some(c), None) = (&self.continues, &problem) {
            // The part's audio onto the meeting's; its folder goes only once that is done
            match self.rt.block_on(super::continuing::finish_and_mark(
                &self.library,
                c,
                &self.folder,
                self.ffmpeg.as_deref(),
                &mut self.metadata,
            )) {
                Ok(f) => notice = notice.or(f.notice),
                Err(e) => {
                    eprintln!("recording: the part was not finished: {e:#}");
                    notice = notice.or(Some(super::continuing::FINISHED_LATER.into()));
                }
            }
        }
        let problem = problem.or(notice);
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
            speakers_known,
        }
    }
}

/// The lines with their speakers, numbered in the order they first spoke; None when the engine
/// named fewer than four lines in five (it was let go part way), so they are left to detection
fn speakers_of(lines: &[(String, Option<String>)]) -> Option<Vec<(String, Said)>> {
    let named = lines.iter().filter(|(_, who)| who.is_some()).count();
    if named == 0 || named * 5 < lines.len() * 4 {
        return None;
    }
    let mut order: Vec<&str> = Vec::new();
    let heard = lines
        .iter()
        .map(|(id, who)| {
            let number = who.as_deref().map(|w| {
                order.iter().position(|o| *o == w).unwrap_or_else(|| {
                    order.push(w);
                    order.len() - 1
                })
            });
            (id.clone(), Said::Whole(number))
        })
        .collect();
    Some(heard)
}

/// Seconds of recording between previews
const PREVIEW_EVERY: f64 = 1.0;
/// The newest seconds of speech a preview transcribes: short, so a finished line is never kept
/// waiting long behind one
const PREVIEW_SECONDS: f64 = 4.0;
const BEHIND: &str = "Transcription has fallen behind the recording. Nothing is lost: the rest is transcribed from the saved audio, and the lines arrive later.";
const SKIPPING: &str = "Transcription has fallen too far behind. With transcript only there is no audio to go back to, so some words are being skipped; the meeting's notes say where.";
const DISK_FULL: &str = "The disk is full, so the audio is not being saved just now. Free some space and saving carries on by itself; the missing stretch is kept as silence so the transcript's times stay right. The transcript goes on.";
const DISK_BACK: &str = "The disk takes the audio again. The stretch that was missed is kept as silence and noted in the meeting.";
const TOO_BUSY: &str =
    "The computer was too busy to keep up for a moment, so a little sound was lost. It is kept as silence and noted in the meeting.";
const LINES_WAIT: &str = "Some lines could not be saved to the library. They are kept in the recording's folder and added the next time Chatterleaf opens.";
/// Said while recording, when neither the library nor the folder takes a line
const LINES_NOWHERE: &str = "New lines cannot be saved just now, not in the library and not in the recording's folder. Chatterleaf holds them in memory and tries again when the recording ends. Free some space before you stop, and leave Chatterleaf open.";
/// Said at the stop, when still neither does
const LINES_HELD: &str = "Some lines are not saved: neither the library nor the recording's folder would take them. Free some space and leave Chatterleaf open. It keeps trying to save them, and they are lost if it closes first.";
const LINES_SAVED: &str = "The lines that could not be saved are saved now.";
const NO_MODEL: &str = "This recording was not transcribed because the speech model could not be loaded. Its audio is kept, and Chatterleaf transcribes it when it next opens with a model ready.";
const SAVE_AGAIN_EVERY: Duration = if cfg!(test) { Duration::from_millis(100) } else { Duration::from_secs(10) };
/// Longer than this between two looks at the devices, and the computer was asleep
const ASLEEP_MS: u64 = 30_000;
const MIC_QUIET: &str = "No sound is reaching Chatterleaf from the microphone (it may have been unplugged or switched off). The time goes on and the gap is kept as silence; choose another microphone to carry on.";
const SYSTEM_QUIET: &str = "The computer's sound stopped reaching Chatterleaf. The microphone is still recorded.";
