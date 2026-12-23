//! Recording (plan AE4), built the way the iPhone records: the microphone starts at once and the
//! computer's sound with it, the mix is cut at pauses against the room's own noise, and one
//! worker transcribes the pieces in order while the model loads, writing each line into the
//! meeting as it is heard. Audio goes into checkpoints as it is recorded, so a crash loses a
//! second at most, and unfinished recordings (this app's and the earlier app's) are finished at
//! the next start.
//!
//! * `capture`: the microphone and the computer's sound (cpal)
//! * `mixer`, `resample`: one 48 kHz track from both, and 16 kHz for the speech engines
//! * `segmenter`: pieces of speech, cut at pauses
//! * `queue`: the transcription worker
//! * `checkpoint`, `join`: audio pieces as it records, one audio file at the end
//! * `files`, `db`: the meeting's folder and its rows in the library, in the earlier app's shapes
//! * `session`: one recording from start to saved
//! * `recover`: finishing recordings that did not finish
//! * `levels`: the sound check in Settings
//! * `prefs`, `permissions`, `commands`: choices, permissions and what the window can ask for

pub mod capture;
pub mod checkpoint;
pub mod commands;
pub mod continuing;
pub mod db;
pub mod files;
pub mod heartbeat;
pub mod join;
pub mod levels;
pub mod mixer;
pub mod options;
pub mod permissions;
pub mod place;
pub mod prefs;
pub mod queue;
pub mod recover;
pub mod resample;
pub mod saved;
pub mod segmenter;
pub mod session;

#[cfg(test)]
mod tests;
