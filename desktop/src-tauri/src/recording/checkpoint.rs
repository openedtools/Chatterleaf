//! Audio written as it is recorded, so a crash loses a second at most. The mix goes into WAV
//! pieces of `CHUNK_SECONDS` in the meeting's `.checkpoints/` folder (16-bit, 48 kHz, mono). The
//! open piece is handed to the system every half second with its header brought up to date, and
//! forced to the disk every few seconds; a piece cut short by a crash is repaired from its length.
//! At stop the pieces are joined into the meeting's audio file (`join`).
//!
//! When the disk will not take the audio (it is full), the samples that could not be written are
//! counted, never quietly dropped, and as soon as it takes them again the missing stretch is
//! written as silence first, so the audio stays in step with the transcript's times.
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
/// The most data a plain WAV header can describe; a longer file is written as RF64
const RIFF_LIMIT: u64 = u32::MAX as u64 - 36;
/// Silence to write a gap from, without making a buffer for it
static ZEROS: [u8; 16 * 1024] = [0; 16 * 1024];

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

/// The header of a whole 16-bit mono WAV file: plain RIFF (44 bytes) up to 4 GB of data, RF64
/// (with its `ds64` chunk, 80 bytes) beyond, which audio programs read as a WAV of any length
pub fn file_header(rate: u32, data_bytes: u64) -> Vec<u8> {
    if data_bytes <= RIFF_LIMIT {
        return header(rate, data_bytes as u32).to_vec();
    }
    let mut h = Vec::with_capacity(80);
    h.extend_from_slice(b"RF64");
    h.extend_from_slice(&u32::MAX.to_le_bytes());
    h.extend_from_slice(b"WAVE");
    h.extend_from_slice(b"ds64");
    h.extend_from_slice(&28u32.to_le_bytes());
    // RIFF size, data size, sample count, no table
    h.extend_from_slice(&(data_bytes + 72).to_le_bytes());
    h.extend_from_slice(&data_bytes.to_le_bytes());
    h.extend_from_slice(&(data_bytes / 2).to_le_bytes());
    h.extend_from_slice(&0u32.to_le_bytes());
    h.extend_from_slice(&header(rate, 0)[12..36]);
    h.extend_from_slice(b"data");
    h.extend_from_slice(&u32::MAX.to_le_bytes());
    h
}

/// Samples a whole WAV file says it holds (plain or RF64), read from its header
pub fn wav_file_samples(path: &Path) -> Option<u64> {
    let mut head = [0u8; 80];
    let mut file = File::open(path).ok()?;
    let n = std::io::Read::read(&mut file, &mut head).ok()?;
    match &head[0..4] {
        b"RIFF" if n >= 44 => Some(u32::from_le_bytes(head[40..44].try_into().ok()?) as u64 / 2),
        b"RF64" if n >= 80 => Some(u64::from_le_bytes(head[28..36].try_into().ok()?) / 2),
        _ => None,
    }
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
    /// Samples the disk would not take, waiting to be written as silence
    gap: u64,
    /// Every sample the disk would not take, so far
    dropped: u64,
}

/// A piece already there that holds no sound, emptied to be written again; None when it holds
/// some, or cannot be opened
fn empty_leftover(path: &Path) -> Option<File> {
    let file = OpenOptions::new().read(true).write(true).open(path).ok()?;
    let there = file.metadata().ok()?;
    (there.is_file() && there.len() <= HEADER_BYTES && file.set_len(0).is_ok()).then_some(file)
}

impl CheckpointWriter {
    /// Starts writing into `dir` (made if missing), after any pieces already there (a recording
    /// that goes on after a pause, or continues one recovered)
    pub fn create(dir: &Path, rate: u32) -> Result<Self> {
        std::fs::create_dir_all(dir).context("make the folder for the recording's pieces")?;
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
            gap: 0,
            dropped: 0,
        })
    }

    /// Seconds of audio taken in
    pub fn seconds(&self) -> f64 {
        self.total as f64 / self.rate as f64
    }

    /// Samples the disk would not take so far (written later as silence when it can)
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Samples still waiting to be written as silence (0 once the disk takes audio again)
    pub fn gap(&self) -> u64 {
        self.gap
    }

    /// Takes samples in. An error means the disk would not take them; they are counted and the
    /// recording can go on pushing.
    pub fn push(&mut self, samples: &[f32]) -> Result<()> {
        for s in samples {
            self.waiting.extend_from_slice(&to_i16(*s).to_le_bytes());
        }
        self.total += samples.len() as u64;
        let per_chunk = (self.rate * CHUNK_SECONDS) as u64;
        let open = self.written + self.gap + (self.waiting.len() / 2) as u64;
        // A full piece is written out (and closed) at once; otherwise every half second
        if open >= per_chunk || self.last_flush.elapsed() >= FLUSH_EVERY {
            self.flush()?;
        }
        Ok(())
    }

    fn open_chunk(&mut self) -> Result<&mut File> {
        if self.file.is_none() {
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let (path, mut file) = loop {
                let path = self.dir.join(chunk_name(self.index));
                match options.open(&path) {
                    Ok(file) => break (path, file),
                    // Left by a try the disk refused part way: used again when it holds no sound,
                    // and never written over when it does (the join passes over a missing number)
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match empty_leftover(&path) {
                        Some(file) => break (path, file),
                        None => self.index += 1,
                    },
                    Err(e) => return Err(e).context("make a piece of the recording"),
                }
            };
            if let Err(e) = file.write_all(&header(self.rate, 0)) {
                // A piece with no header is no piece: removed, and made again next time
                drop(file);
                let _ = std::fs::remove_file(&path);
                return Err(e.into());
            }
            self.file = Some(file);
            self.written = 0;
        }
        Ok(self.file.as_mut().expect("opened above"))
    }

    /// Hands what is waiting to the system and brings the header up to date, closing each piece
    /// as it fills. When the disk will not take it, what was not written is counted as a gap
    /// (written as silence when the disk takes audio again, across as many pieces as it needs)
    /// and the error returned.
    pub fn flush(&mut self) -> Result<()> {
        self.last_flush = Instant::now();
        if self.waiting.is_empty() && self.gap == 0 {
            return Ok(());
        }
        let waiting = std::mem::take(&mut self.waiting);
        let mut gap_left = self.gap;
        let mut data: &[u8] = &waiting;
        let result = self.write_stream(&mut gap_left, &mut data);
        let unwritten = (data.len() / 2) as u64;
        self.gap = gap_left + unwritten;
        if result.is_err() {
            self.dropped += unwritten;
            // What reached the file is kept to the last whole sample written
            if let Some(file) = self.file.as_mut() {
                let _ = file.set_len(HEADER_BYTES + self.written * 2);
            }
        }
        // The buffer is kept for its room
        self.waiting = waiting;
        self.waiting.clear();
        result
    }

    /// Writes the gap's silence, then the data, into pieces, starting a new piece whenever one
    /// is full. `gap_left` and `data` say what is still unwritten when it stops.
    fn write_stream(&mut self, gap_left: &mut u64, data: &mut &[u8]) -> Result<()> {
        let per_chunk = (self.rate * CHUNK_SECONDS) as u64;
        let rate = self.rate;
        while *gap_left > 0 || !data.is_empty() {
            self.open_chunk()?;
            let room = per_chunk.saturating_sub(self.written);
            let file = self.file.as_mut().expect("opened above");
            file.seek(SeekFrom::Start(HEADER_BYTES + self.written * 2))?;
            let n = if *gap_left > 0 {
                // The stretch the disk would not take, as silence, so what follows keeps its time
                let n = (*gap_left).min(room);
                let mut left = n * 2;
                while left > 0 {
                    let k = left.min(ZEROS.len() as u64) as usize;
                    file.write_all(&ZEROS[..k])?;
                    left -= k as u64;
                }
                *gap_left -= n;
                n
            } else {
                let n = ((data.len() / 2) as u64).min(room);
                file.write_all(&data[..n as usize * 2])?;
                *data = &data[n as usize * 2..];
                n
            };
            self.written += n;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&header(rate, (self.written * 2) as u32))?;
            if self.written >= per_chunk {
                // Full: closed for good, the next sample starts the next piece
                let file = self.file.take().expect("open");
                self.index += 1;
                self.written = 0;
                file.sync_all()?;
                self.last_sync = Instant::now();
            }
        }
        if self.last_sync.elapsed() >= SYNC_EVERY {
            if let Some(file) = self.file.as_mut() {
                file.sync_data()?;
            }
            self.last_sync = Instant::now();
        }
        Ok(())
    }

    fn close_chunk(&mut self) -> Result<()> {
        let flushed = self.flush();
        let gap_left = self.gap > 0;
        if let Some(file) = self.file.take() {
            let synced = file.sync_all();
            self.index += 1;
            self.written = 0;
            flushed?;
            synced?;
        } else {
            flushed?;
        }
        if gap_left {
            anyhow::bail!("the disk would not take the audio");
        }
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
        anyhow::bail!("a piece of the recording is not a WAV file");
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

/// Joins WAV pieces into one WAV file without holding the recording in memory: each piece's
/// samples are copied across in blocks. Over 4 GB of audio (about 12 hours) the file is RF64.
/// Returns the samples written.
pub fn join_wavs(pieces: &[PathBuf], path: &Path, rate: u32) -> Result<u64> {
    let total: u64 = pieces.iter().map(|p| wav_samples(p)).sum();
    let mut out = std::io::BufWriter::with_capacity(1 << 20, super::files::create_private(path)?);
    out.write_all(&file_header(rate, total * 2))?;
    let mut copied = 0u64;
    for piece in pieces {
        let mut file = File::open(piece)?;
        file.seek(SeekFrom::Start(HEADER_BYTES))?;
        let samples = wav_samples(piece);
        copied += std::io::copy(&mut std::io::Read::take(&mut file, samples * 2), &mut out)? / 2;
    }
    let file = out.into_inner().map_err(|e| e.into_error())?;
    file.sync_all()?;
    if copied != total {
        anyhow::bail!("{copied} of {total} samples were copied");
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_that_cannot_be_written_or_read_is_reported_without_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Heron talk_2026-12-20");
        std::fs::write(&folder, "x".repeat(100)).unwrap();
        let made = CheckpointWriter::create(&folder.join(".checkpoints"), 1000).err().unwrap();
        for e in [made, repair_wav(&folder).unwrap_err()] {
            let logged = format!("{e:#}");
            assert!(!logged.contains("Heron") && !logged.contains('/'), "{logged}");
        }
    }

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
    fn a_full_disk_drops_nothing_uncounted_and_the_gap_becomes_silence() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = CheckpointWriter::create(dir.path(), 1000).unwrap();
        w.push(&[0.5; 300]).unwrap();
        w.flush().unwrap();
        // The disk goes away: the open piece cannot be written to
        let open = w.file.take().unwrap();
        let read_only = File::open(dir.path().join(chunk_name(0))).unwrap();
        w.file = Some(read_only);
        w.waiting.extend_from_slice(&[1, 0].repeat(200));
        assert!(w.flush().is_err());
        assert_eq!((w.dropped(), w.gap()), (200, 200));
        // It comes back
        w.file = Some(open);
        w.push(&[0.5; 100]).unwrap();
        w.finish().unwrap();
        let samples = read_wav(&dir.path().join(chunk_name(0))).unwrap();
        assert_eq!(samples.len(), 600, "every sample keeps its place in time");
        assert!(samples[..300].iter().all(|s| *s == to_i16(0.5)));
        assert!(samples[300..500].iter().all(|s| *s == 0), "the lost stretch is silence");
        assert!(samples[500..].iter().all(|s| *s == to_i16(0.5)));
        assert_eq!(w.dropped(), 200);
    }

    /// The disk refuses `secs` seconds (at 1 kHz), then takes audio again
    fn long_gap(secs: usize) {
        let dir = tempfile::tempdir().unwrap();
        let mut w = CheckpointWriter::create(dir.path(), 1000).unwrap();
        w.push(&[0.5; 300]).unwrap();
        w.flush().unwrap();
        let open = w.file.take().unwrap();
        w.file = Some(File::open(dir.path().join(chunk_name(0))).unwrap());
        for _ in 0..secs {
            let _ = w.push(&[0.5; 1000]);
            let _ = w.flush();
        }
        assert_eq!(w.dropped(), secs as u64 * 1000);
        w.file = Some(open);
        w.push(&[0.25; 100]).unwrap();
        w.finish().unwrap();
        let chunks = our_chunks(dir.path());
        let lengths: Vec<u64> = chunks.iter().map(|c| wav_samples(c)).collect();
        let total = 300 + secs as u64 * 1000 + 100;
        assert_eq!(lengths.iter().sum::<u64>(), total, "{lengths:?}");
        assert!(
            lengths[..lengths.len() - 1].iter().all(|l| *l == 30_000),
            "whole pieces: {lengths:?}"
        );
        assert_eq!(lengths.len() as u64, total.div_ceil(30_000));
        let last = read_wav(chunks.last().unwrap()).unwrap();
        assert_eq!(*last.last().unwrap(), to_i16(0.25));
        assert_eq!(last[last.len() - 101], 0, "silence just before the audio that came back");
    }

    #[test]
    fn a_piece_left_without_its_header_does_not_stop_the_audio() {
        // What a full disk leaves when the empty piece cannot be removed either
        for left in [0, 20, 44] {
            let dir = tempfile::tempdir().unwrap();
            let mut w = CheckpointWriter::create(dir.path(), 1000).unwrap();
            std::fs::write(dir.path().join(chunk_name(0)), &header(1000, 0)[..left]).unwrap();
            w.push(&[0.5; 1000]).unwrap();
            w.finish().unwrap();
            let samples: u64 = our_chunks(dir.path()).iter().map(|c| wav_samples(c)).sum();
            assert_eq!(samples, 1000, "{left} bytes left");
        }
    }

    #[test]
    fn a_piece_in_the_way_that_holds_sound_or_is_locked_is_stepped_over() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = CheckpointWriter::create(dir.path(), 1000).unwrap();
        // A folder by the piece's name stands for a file another program holds
        std::fs::create_dir(dir.path().join(chunk_name(0))).unwrap();
        let mut sound = header(1000, 200).to_vec();
        sound.extend([7u8; 200]);
        std::fs::write(dir.path().join(chunk_name(1)), &sound).unwrap();
        w.push(&[0.5; 1000]).unwrap();
        w.finish().unwrap();
        assert_eq!(std::fs::read(dir.path().join(chunk_name(1))).unwrap(), sound, "never written over");
        assert_eq!(wav_samples(&dir.path().join(chunk_name(2))), 1000);
    }

    #[test]
    fn a_gap_longer_than_a_piece_is_split_across_pieces() {
        long_gap(31);
        long_gap(95);
    }

    #[test]
    fn pieces_are_the_owners_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = CheckpointWriter::create(dir.path(), 1000).unwrap();
        w.push(&[0.1; 10]).unwrap();
        w.finish().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(chunk_name(0))).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_join_without_ffmpeg_copies_every_sample_and_long_files_are_rf64() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = CheckpointWriter::create(dir.path(), 1000).unwrap();
        for i in 0..70 {
            w.push(&vec![(i as f32) / 100.0; 1000]).unwrap();
        }
        w.finish().unwrap();
        let out = dir.path().join("audio.wav");
        assert_eq!(join_wavs(&our_chunks(dir.path()), &out, 1000).unwrap(), 70_000);
        assert_eq!(wav_file_samples(&out), Some(70_000));
        let all = read_wav(&out).unwrap();
        assert_eq!(all[69_999], to_i16(0.69));
        // Past 4 GB the header is RF64 and says the true length
        let h = file_header(48_000, 5_000_000_000);
        assert_eq!(&h[0..4], b"RF64");
        assert_eq!(h.len(), 80);
        let big = dir.path().join("big.wav");
        std::fs::write(&big, &h).unwrap();
        assert_eq!(wav_file_samples(&big), Some(2_500_000_000));
        assert_eq!(&file_header(48_000, 96_000)[0..4], b"RIFF");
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
