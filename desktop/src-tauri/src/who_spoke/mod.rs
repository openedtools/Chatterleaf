//! Who spoke each line, found from a meeting's saved audio (plan AE6, work package 5), with the
//! same models, numbers and rows as the earlier app, so either app and the iPhone read the result
//! and remembered voices keep suggesting names ("Sounds like").
//!
//! * `models`: the speaker model and the optional Better detection, kept and checked like the
//!   speech models
//! * `fbank`, `voice`: the speaker model's sound features and the voiceprint of a stretch of speech
//! * `group`, `label`: grouping voiceprints into people, the ordinary way (one voiceprint a line)
//! * `turns`: Better detection's own part (who speaks when, lines cut at word times), not yet
//!   connected to a model
//! * `detect`: one detection, from audio and lines to who said what
//! * `apply`: reading a meeting for detection and writing what it found
//! * `commands`: what the window can ask for, and the background worker
//!
//! Rewritten from this project's own Phase P speaker code in the earlier app (its people, cluster,
//! labeling and fbank modules), which is the project's own work, not inherited upstream code:
//! `apply`, `group`, `label` and `fbank` follow it closely. The tests check the result against that
//! code's output on two fictional fixtures (`tests/speakers/`).
//!
//! Voiceprints stay on this computer: they are in the library's `meeting_speakers` rows, which the
//! vault never carries (sync-format.md).

pub mod apply;
pub mod commands;
pub mod detect;
pub mod fbank;
pub mod group;
pub mod label;
pub mod models;
pub mod turns;
pub mod voice;

#[cfg(test)]
mod tests;
