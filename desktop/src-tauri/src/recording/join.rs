//! Joins a recording's checkpoint pieces into the meeting's audio file, the way the earlier app
//! leaves it: `audio.mp4` in the meeting folder, AAC at 192 kbit/s, 48 kHz mono, ready to stream.
//! FFmpeg does the encoding (the program the earlier app ships beside itself). This app's WAV
//! pieces are encoded once, as one stream, so there is no seam between them; the earlier app's
//! MP4 pieces are joined without encoding again, as it joins them.
//!
//! Nothing is deleted until the joined file is checked: it must hold about as much audio as the
//! pieces. When an `audio.mp4` is already there (a crash between the join and the clean-up) and it
//! holds the pieces' audio, the pieces are simply removed; otherwise the new file gets a name of
//! its own and both are kept. Without FFmpeg, this app's pieces are joined into `audio.wav`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

fn os(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

use anyhow::{anyhow, bail, Context, Result};

use super::checkpoint::{self, CHECKPOINT_DIR};
use super::mixer::MIX_RATE;

pub const AUDIO_FILE: &str = "audio.mp4";
pub const WAV_AUDIO_FILE: &str = "audio.wav";
/// Names FFmpeg's location, for development and tests
pub const FFMPEG_VAR: &str = "CHATTERLEAF_FFMPEG";
/// The earlier app's pieces are 30 s each
const OLD_CHUNK_SECONDS: f64 = 30.0;

/// Finds FFmpeg: named by `CHATTERLEAF_FFMPEG`, beside the app (where the bundled copy goes), or
/// in the usual places it is installed
pub fn find_ffmpeg() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Some(named) = std::env::var_os(FFMPEG_VAR).map(PathBuf::from) {
        return named.is_file().then_some(named);
    }
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        places.push(dir.join(exe));
    }
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|d| d.join(exe)));
    }
    // An app opened from the Finder has a short PATH
    if cfg!(target_os = "macos") {
        places.push(PathBuf::from("/opt/homebrew/bin/ffmpeg"));
        places.push(PathBuf::from("/usr/local/bin/ffmpeg"));
    }
    places.into_iter().find(|p| p.is_file())
}

/// What the join made
#[derive(Debug, Clone, PartialEq)]
pub struct Joined {
    /// The audio file's name in the meeting folder
    pub file_name: String,
    pub seconds: f64,
}

/// Seconds of audio a file holds, read from its container (None when it cannot be read)
pub fn media_seconds(path: &Path) -> Option<f64> {
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    let file = std::fs::File::open(path).ok()?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, source, FormatOptions::default(), MetadataOptions::default())
        .ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let id = track.id;
    let time_base = track.time_base?;
    if let Some(frames) = track.num_frames.and_then(|f| i64::try_from(f).ok()) {
        let secs = time_base.calc_time(frames.into())?.as_secs_f64();
        if secs > 0.0 {
            return Some(secs);
        }
    }
    // No length in the header: count the packets
    let mut last = 0i64;
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id == id {
            last = last.max(packet.pts.get() + i64::try_from(packet.dur.get()).unwrap_or(0));
        }
    }
    Some(time_base.calc_time(last.into())?.as_secs_f64())
}

fn concat_list(dir: &Path, pieces: &[PathBuf]) -> Result<PathBuf> {
    let list = dir.join("concat_list.txt");
    let mut text = String::new();
    for p in pieces {
        // FFmpeg's quoting: a single quote is closed, escaped and reopened
        text.push_str(&format!("file '{}'\n", p.display().to_string().replace('\'', "'\\''")));
    }
    std::fs::write(&list, text)?;
    Ok(list)
}

fn run_ffmpeg(ffmpeg: &Path, args: &[OsString]) -> Result<()> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    let out = cmd.output().with_context(|| format!("run {}", ffmpeg.display()))?;
    if !out.status.success() {
        // FFmpeg's message names files and formats, never what was said
        let why = String::from_utf8_lossy(&out.stderr);
        bail!("ffmpeg failed: {}", why.lines().last().unwrap_or("").trim());
    }
    Ok(())
}

/// A name for the joined file that does not replace one already there
fn free_name(folder: &Path, wanted: &str) -> String {
    if !folder.join(wanted).exists() {
        return wanted.to_string();
    }
    let (stem, ext) = wanted.rsplit_once('.').unwrap_or((wanted, ""));
    (2..)
        .map(|n| format!("{stem}-{n}.{ext}"))
        .find(|name| !folder.join(name).exists())
        .expect("a free name")
}

/// Seconds the pieces in a checkpoint folder hold (estimated for the earlier app's)
pub fn checkpoint_seconds(dir: &Path) -> f64 {
    let ours: u64 = checkpoint::our_chunks(dir).iter().map(|p| checkpoint::wav_samples(p)).sum();
    if ours > 0 {
        return ours as f64 / MIX_RATE as f64;
    }
    let old = checkpoint::old_chunks(dir);
    if old.is_empty() {
        0.0
    } else {
        old.iter().map(|p| media_seconds(p).unwrap_or(OLD_CHUNK_SECONDS)).sum()
    }
}

/// True when a joined file holds the pieces' audio (allowing for encoder padding and an old
/// piece cut off by a crash)
fn holds(found: Option<f64>, expected: f64) -> bool {
    let Some(found) = found else { return false };
    found > 0.0 && found + 1.0 + expected * 0.02 >= expected
}

/// Joins the pieces in `folder/.checkpoints` into the meeting's audio file and removes the pieces
/// once the file is checked. None when there were no pieces.
pub fn join(folder: &Path, ffmpeg: Option<&Path>) -> Result<Option<Joined>> {
    let dir = folder.join(CHECKPOINT_DIR);
    if !dir.is_dir() {
        return Ok(None);
    }
    let ours = checkpoint::our_chunks(&dir);
    for piece in &ours {
        checkpoint::repair_wav(piece)?;
    }
    let ours: Vec<PathBuf> = ours.into_iter().filter(|p| checkpoint::wav_samples(p) > 0).collect();
    let old = checkpoint::old_chunks(&dir);
    if ours.is_empty() && old.is_empty() {
        remove_checkpoints(&dir);
        return Ok(None);
    }
    let expected = checkpoint_seconds(&dir);
    let use_wav = ffmpeg.is_none() && !ours.is_empty();
    let wanted = if use_wav { WAV_AUDIO_FILE } else { AUDIO_FILE };
    // Already joined before a crash, only the clean-up missing
    if holds(media_seconds(&folder.join(wanted)), expected) {
        remove_checkpoints(&dir);
        return Ok(Some(Joined {
            file_name: wanted.to_string(),
            seconds: media_seconds(&folder.join(wanted)).unwrap_or(expected),
        }));
    }
    let name = free_name(folder, wanted);
    let temp = folder.join(format!(".joining-{name}"));
    let _ = std::fs::remove_file(&temp);
    if use_wav {
        let mut all: Vec<i16> = Vec::new();
        for p in &ours {
            all.extend(checkpoint::read_wav(p)?);
        }
        let count = all.len() as u64;
        checkpoint::write_wav(&temp, MIX_RATE, all.into_iter(), count)?;
    } else {
        let ffmpeg = ffmpeg.ok_or_else(|| anyhow!("FFmpeg is needed to join the earlier app's audio pieces"))?;
        let list = concat_list(&dir, if ours.is_empty() { &old } else { &ours })?;
        let rate = MIX_RATE.to_string();
        let mut args = os(&["-f", "concat", "-safe", "0", "-i"]);
        args.push(list.into_os_string());
        if ours.is_empty() {
            // The earlier app's pieces are already AAC: joined as they are
            args.extend(os(&["-c", "copy"]));
        } else {
            args.extend(os(&["-c:a", "aac", "-b:a", "192k", "-ar", &rate, "-ac", "1"]));
        }
        args.extend(os(&["-movflags", "+faststart", "-f", "mp4", "-y"]));
        args.push(temp.clone().into_os_string());
        if let Err(e) = run_ffmpeg(ffmpeg, &args) {
            let _ = std::fs::remove_file(&temp);
            return Err(e);
        }
    }
    let found = media_seconds(&temp);
    if !holds(found, expected) {
        let _ = std::fs::remove_file(&temp);
        bail!(
            "the joined audio holds {:?} s of the {expected:.1} s recorded; the pieces were kept",
            found
        );
    }
    let target = folder.join(&name);
    if target.exists() {
        let _ = std::fs::remove_file(&temp);
        bail!("{} appeared during the join; the pieces were kept", target.display());
    }
    std::fs::rename(&temp, &target)?;
    remove_checkpoints(&dir);
    Ok(Some(Joined {
        file_name: name,
        seconds: found.unwrap_or(expected),
    }))
}

fn remove_checkpoints(dir: &Path) {
    if let Err(e) = std::fs::remove_dir_all(dir) {
        eprintln!("recording: checkpoint folder not removed: {e}");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::recording::checkpoint::CheckpointWriter;

    pub(crate) fn ffmpeg_for_tests() -> Option<PathBuf> {
        let found = find_ffmpeg();
        if found.is_none() {
            eprintln!("FFmpeg not found: the parts of this test that need it are skipped");
        }
        found
    }

    fn record(folder: &Path, seconds: f32) {
        let mut w = CheckpointWriter::create(&folder.join(CHECKPOINT_DIR), MIX_RATE).unwrap();
        let n = (seconds * MIX_RATE as f32) as usize;
        let tone: Vec<f32> = (0..n).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        for block in tone.chunks(4800) {
            w.push(block).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn our_pieces_become_one_mp4_and_the_pieces_go() {
        let Some(ffmpeg) = ffmpeg_for_tests() else { return };
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), 65.0);
        assert_eq!(checkpoint::our_chunks(&dir.path().join(CHECKPOINT_DIR)).len(), 3);
        let joined = join(dir.path(), Some(&ffmpeg)).unwrap().unwrap();
        assert_eq!(joined.file_name, AUDIO_FILE);
        assert!((joined.seconds - 65.0).abs() < 0.5, "{}", joined.seconds);
        assert!(!dir.path().join(CHECKPOINT_DIR).exists());
        // Joining again finds nothing to do
        assert!(join(dir.path(), Some(&ffmpeg)).unwrap().is_none());
    }

    #[test]
    fn without_ffmpeg_our_pieces_become_one_wav() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), 31.0);
        let joined = join(dir.path(), None).unwrap().unwrap();
        assert_eq!(joined.file_name, WAV_AUDIO_FILE);
        assert!((joined.seconds - 31.0).abs() < 0.01);
        assert_eq!(checkpoint::wav_samples(&dir.path().join(WAV_AUDIO_FILE)), 31 * MIX_RATE as u64);
    }

    #[test]
    fn an_audio_file_already_there_is_never_replaced() {
        let Some(ffmpeg) = ffmpeg_for_tests() else { return };
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(AUDIO_FILE), b"someone else's audio").unwrap();
        record(dir.path(), 2.0);
        let joined = join(dir.path(), Some(&ffmpeg)).unwrap().unwrap();
        assert_eq!(joined.file_name, "audio-2.mp4");
        assert_eq!(std::fs::read(dir.path().join(AUDIO_FILE)).unwrap(), b"someone else's audio");
    }

    #[test]
    fn a_failed_join_keeps_the_pieces() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), 2.0);
        // A program that is not FFmpeg
        let not_ffmpeg = if cfg!(windows) {
            PathBuf::from("C:\\Windows\\System32\\where.exe")
        } else {
            PathBuf::from("/usr/bin/false")
        };
        assert!(join(dir.path(), Some(&not_ffmpeg)).is_err());
        assert_eq!(checkpoint::our_chunks(&dir.path().join(CHECKPOINT_DIR)).len(), 1);
        assert!(!dir.path().join(AUDIO_FILE).exists());
    }

    /// Makes the earlier app's checkpoint layout: AAC pieces named audio_chunk_000.mp4
    pub(crate) fn old_app_pieces(folder: &Path, ffmpeg: &Path, seconds: &[u32]) {
        let dir = folder.join(CHECKPOINT_DIR);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, secs) in seconds.iter().enumerate() {
            let out = dir.join(format!("audio_chunk_{i:03}.mp4"));
            let src = format!("sine=frequency=300:sample_rate=48000:duration={secs}");
            let mut args = os(&[
                "-f", "lavfi", "-i", &src, "-c:a", "aac", "-b:a", "192k", "-ac", "1", "-f", "mp4", "-y",
            ]);
            args.push(out.into_os_string());
            run_ffmpeg(ffmpeg, &args).unwrap();
        }
    }

    #[test]
    fn the_earlier_apps_pieces_are_joined_as_they_are() {
        let Some(ffmpeg) = ffmpeg_for_tests() else { return };
        let dir = tempfile::tempdir().unwrap();
        old_app_pieces(dir.path(), &ffmpeg, &[30, 30, 12]);
        let joined = join(dir.path(), Some(&ffmpeg)).unwrap().unwrap();
        assert_eq!(joined.file_name, AUDIO_FILE);
        assert!((joined.seconds - 72.0).abs() < 1.0, "{}", joined.seconds);
        assert!(!dir.path().join(CHECKPOINT_DIR).exists());
    }
}
