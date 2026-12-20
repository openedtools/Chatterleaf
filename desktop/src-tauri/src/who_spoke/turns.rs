//! Better detection (the optional model): who is speaking at every moment. Built in the next step.

use std::path::Path;

use anyhow::Result;

use super::apply::Line;
use super::detect::{Heard, Sides, Step};
use super::voice::VoiceModel;

/// The optional model tells at most this many voices apart
pub const MOST_VOICES: usize = 8;

pub type Hearing = (crate::speech::store::ModelStore, &'static crate::speech::catalog::ModelSpec);

#[allow(clippy::too_many_arguments)]
pub fn by_turns(
    _audio: &[f32],
    _lines: &[Line],
    _people: Option<usize>,
    _model_file: &Path,
    _voices: &mut VoiceModel,
    _hearing: Option<&Hearing>,
    _progress: &mut dyn FnMut(Step) -> Result<()>,
) -> Result<Option<Heard>> {
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
pub fn two_by_turns(
    _audio: &[f32],
    _all: &[Line],
    _theirs: &[Line],
    _key: &str,
    _model_file: &Path,
    _voices: &mut VoiceModel,
    _progress: &mut dyn FnMut(Step) -> Result<()>,
) -> Result<Option<Sides>> {
    Ok(None)
}
