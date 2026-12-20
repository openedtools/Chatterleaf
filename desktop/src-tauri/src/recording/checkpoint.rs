//! Audio written as it is recorded, so a crash loses a second at most. The mix goes into WAV
//! pieces of `CHUNK_SECONDS` in the meeting's `.checkpoints/` folder (16-bit, 48 kHz, mono). The
//! open piece is handed to the system every half second with its header brought up to date, and
//! forced to the disk every few seconds; a piece cut short by a crash is repaired from its length.
//! At stop the pieces are joined into the meeting's audio file (`join`).
//!
//! The earlier app keeps its pieces in the same folder as `audio_chunk_000.mp4`; this app's are
//! `chunk_00000.wav`, so either app's leftovers can be told apart and recovered.

use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

pub const CHECKPOINT_DIR: &str = ".checkpoints";
/// Length of one WAV piece
pub const CHUNK_SECONDS: u32 = 30;
/// How often the open piece is handed to the system (a crash of the app loses at most this)
const FLUSH_EVERY: Duration = Duration::from_millis(500);
/// How often it is forced onto the disk (a power cut loses at most this)
const SYNC_EVERY: Duration = Duration::from_secs(5);
const HEADER_BYTES: u64 = 44;

/// This app's piece names, in order
pub fn chunk_name(index: u32) -> String {
    format!("chunk_{index:05}.wav")
}

fn is_our_chunk(name: &str) -> bool {
    name.starts_with("chunk_") && name.ends_with(".wav")
}

/// The earlier app's piece names (`audio_chunk_000.mp4`)
fn is_old_chunk(name: &str) -> bool {
    name.starts_with("audio_chunk_") && name.ends_with(".mp4")
}

fn listed(dir: &Path, keep: fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter(|e| e.file_name().to_str().is_some_and(keep))
        .map(|e| e.path())
        .collect();
    // Zero-padded names sort in recording order
    out.sort();
    out
}

/// This app's pieces in a checkpoint folder, in order
pub fn our_chunks(dir: &Path) -> Vec<PathBuf> {
    listed(dir, is_our_chunk)
}

/// The earlier app's pieces in a checkpoint folder, in order
pub fn old_chunks(dir: &Path) -> Vec<PathBuf> {
    listed(dir, is_old_chunk)
}

fn header(rate: u32, data_bytes: u32) -> [u8; HEADER_BYTES as usize] {
    let mut h = [0u8; HEADER_BYTES as usize];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    h
}

fn to_i16(s: f32) -> i16 {
    let s = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
    (s * 32767.0).round() as i16
}

/// Writes the recording into WAV pieces
pub struct CheckpointWriter {
    dir: PathBuf,
    rate: u32,
    index: u32,
    file: Option<File>,
    /// Samples in the open piece that reached the file
    written: u64,
    /// Samples waiting to be written
    waiting: Vec<u8>,
    last_flush: Instant,
    last_sync: Instant,
    /// Every sample taken in, across pieces
    total: u64,
}

impl CheckpointWriter {
    /// Starts writing into `dir` (made if missing), after any pieces already there (a recording
    /// that goes on after a pause, or continues one recovered)
    pub fn create(dir: &Path, rate: u32) -> Result<Self> {
        std::fs::create_dir_all(dir).with_context(|| format!("make {}", dir.display()))?;
        let existing = our_chunks(dir);
        let index = existing
            .last()
            .and_then(|p| {
                p.file_name()?
                    .to_str()?
                    .strip_prefix("chunk_")?
                    .strip_suffix(".wav")?
                    .parse::<u32>()
                    .ok()
            })
            .map_or(0, |i| i + 1);
        let total = existing.iter().map(|p| wav_samples(p)).sum();
        Ok(Self {
            dir: dir.to_path_buf(),
            rate,
            index,
            file: None,
            written: 0,
            waiting: Vec::new(),
            last_flush: Instant::now(),
            last_sync: Instant::now(),
            total,
        })
    }

    /// Seconds of audio taken in
    pub fn seconds(&self) -> f64 {
        self.total as f64 / self.rate as f64
    }

    pub fn push(&mut self, samples: &[f32]) -> Result<()> {
        let per_chunk = (self.rate * CHUNK_SECONDS) as u64;
        let mut rest = samples;
        while !rest.is_empty() {
            let open = self.written + (self.waiting.len() / 2) as u64;
            let room = (per_chunk - open) as usize;
            let (now, later) = rest.split_at(room.min(rest.len()));
            for s in now {
                self.waiting.extend_from_slice(&to_i16(*s).to_le_bytes());
            }
            self.total += now.len() as u64;
            rest = later;
            if open + now.len() as u64 >= per_chunk {
                self.close_chunk()?;
            }
        }
        if self.last_flush.elapsed() >= FLUSH_EVERY {
            self.flush()?;
        }
        Ok(())
    }

    fn open_chunk(&mut self) -> Result<&mut File> {
        if self.file.is_none() {
            let path = self.dir.join(chunk_name(self.index));
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .with_context(|| format!("open checkpoint {}", path.display()))?;
            file.write_all(&header(self.rate, 0))?;
            self.file = Some(file);
            self.written = 0;
        }
        Ok(self.file.as_mut().expect("opened above"))
    }

    /// Hands what is waiting to the system and brings the header up to date
    pub fn flush(&mut self) -> Result<()> {
        self.last_flush = Instant::now();
        if self.waiting.is_empty() {
            return Ok(());
        }
        let waiting = std::mem::take(&mut self.waiting);
        let rate = self.rate;
        let file = self.open_chunk()?;
        file.seek(SeekFrom::End(0))?;
        file.write_all(&waiting)?;
        self.written += (waiting.len() / 2) as u64;
        let data = (self.written * 2) as u32;
        let file = self.file.as_mut().expect("open");
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&header(rate, data))?;
        if self.last_sync.elapsed() >= SYNC_EVERY {
            file.sync_data()?;
            self.last_sync = Instant::now();
        }
        Ok(())
    }

    fn close_chunk(&mut self) -> Result<()> {
        self.flush()?;
        if let Some(file) = self.file.take() {
            file.sync_all()?;
            self.index += 1;
        }
        self.written = 0;
        Ok(())
    }

    /// Writes and closes the open piece (at pause and stop)
    pub fn finish(&mut self) -> Result<()> {
        self.close_chunk()
    }
}

impl Drop for CheckpointWriter {
    fn drop(&mut self) {
        let _ = self.close_chunk();
    }
}

/// Samples in a WAV piece, from its length (its header may be behind after a crash)
pub fn wav_samples(path: &Path) -> u64 {
    std::fs::metadata(path)
        .map(|m| m.len().saturating_sub(HEADER_BYTES) / 2)
        .unwrap_or(0)
}

/// Brings a piece's header in line with its length, dropping a half-written last sample. A piece
/// too short to hold a header is left alone and skipped by the join.
pub fn repair_wav(path: &Path) -> Result<u64> {
    let len = std::fs::metadata(path)?.len();
    if len < HEADER_BYTES {
        return Ok(0);
    }
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let mut head = [0u8; 12];
    std::io::Read::read_exact(&mut file, &mut head)?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        anyhow::bail!("{} is not a WAV piece", path.display());
    }
    let mut rate = [0u8; 4];
    file.seek(SeekFrom::Start(24))?;
    std::io::Read::read_exact(&mut file, &mut rate)?;
    let samples = (len - HEADER_BYTES) / 2;
    let whole = HEADER_BYTES + samples * 2;
    if whole != len {
        file.set_len(whole)?;
    }
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&header(u32::from_le_bytes(rate), (samples * 2) as u32))?;
    file.sync_all()?;
    Ok(samples)
}

/// Reads a WAV piece's samples (for the join without ffmpeg, and tests)
pub fn read_wav(path: &Path) -> Result<Vec<i16>> {
    let bytes = std::fs::read(path)?;
    if bytes.len() < HEADER_BYTES as usize {
        return Ok(Vec::new());
    }
    Ok(bytes[HEADER_BYTES as usize..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b))
        .collect())
}

/// Writes 16-bit mono samples as one WAV file
pub fn write_wav(path: &Path, rate: u32, samples: impl Iterator<Item = i16>, count: u64) -> Result<()> {
    let mut out = std::io::BufWriter::new(File::create(path)?);
    out.write_all(&header(rate, (count * 2) as u32))?;
    for s in samples {
        out.write_all(&s.to_le_bytes())?;
    }
    let file = out.into_inner().map_err(|e| e.into_error())?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_are_cut_every_30_seconds_and_hold_every_sample() {
        let dir = tempfile::tempdir().unwrap();
        let rate = 1000; // a low rate keeps the test small
        let mut w = CheckpointWriter::create(dir.path(), rate).unwrap();
        for _ in 0..7 {
            w.push(&vec![0.25; 10_007]).unwrap();
        }
        w.finish().unwrap();
        let chunks = our_chunks(dir.path());
        assert_eq!(chunks.len(), 3, "{chunks:?}");
        assert_eq!(wav_samples(&chunks[0]), 30_000);
        assert_eq!(chunks.iter().map(|c| wav_samples(c)).sum::<u64>(), 70_049);
        assert_eq!(read_wav(&chunks[2]).unwrap()[0], to_i16(0.25));
        assert!((w.seconds() - 70.049).abs() < 1e-9);
    }

    #[test]
    fn a_new_writer_carries_on_after_the_pieces_already_there() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = CheckpointWriter::create(dir.path(), 1000).unwrap();
        w.push(&[0.1; 500]).unwrap();
        w.finish().unwrap();
        drop(w);
        let mut w = CheckpointWriter::create(dir.path(), 1000).unwrap();
        assert!((w.seconds() - 0.5).abs() < 1e-9);
        w.push(&[0.1; 10]).unwrap();
        w.finish().unwrap();
        let names: Vec<String> = our_chunks(dir.path())
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["chunk_00000.wav", "chunk_00001.wav"]);
    }

    #[test]
    fn a_piece_cut_short_by_a_crash_is_repaired_from_its_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(chunk_name(0));
        // A header that says nothing was written, then 1000 samples and half of another
        let mut bytes = header(48_000, 0).to_vec();
        bytes.extend(std::iter::repeat_n(7u8, 2001));
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(repair_wav(&path).unwrap(), 1000);
        let fixed = std::fs::read(&path).unwrap();
        assert_eq!(fixed.len(), 44 + 2000);
        assert_eq!(u32::from_le_bytes(fixed[40..44].try_into().unwrap()), 2000);
        assert_eq!(u32::from_le_bytes(fixed[4..8].try_into().unwrap()), 2036);
    }

    #[test]
    fn both_apps_pieces_are_found_in_order() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "audio_chunk_002.mp4",
            "audio_chunk_000.mp4",
            "audio_chunk_001.mp4",
            "concat_list.txt",
            "chunk_00001.wav",
            "chunk_00000.wav",
        ] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let old: Vec<_> = old_chunks(dir.path())
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(old, vec!["audio_chunk_000.mp4", "audio_chunk_001.mp4", "audio_chunk_002.mp4"]);
        assert_eq!(our_chunks(dir.path()).len(), 2);
    }
}
