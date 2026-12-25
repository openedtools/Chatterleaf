//! Deleting one recording's audio and nothing else. A recording folder is checked first (it must be
//! there, be a real folder, hold the app's marker files, sit directly inside a known recordings
//! folder, belong to no other meeting and not be recording now); then each audio file is removed
//! on its own and checked to be gone. `transcripts.json` and `metadata.json` always stay. Files are
//! removed, not moved to the bin, as the earlier app removes them.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::recording::checkpoint::CHECKPOINT_DIR;

/// A folder is one of ours only when it holds at least one of these
pub const MARKERS: [&str; 2] = ["metadata.json", "transcripts.json"];
/// Audio files by their extension, in any letter case
const AUDIO: [&str; 10] = ["mp4", "m4a", "wav", "mp3", "flac", "ogg", "aac", "mkv", "webm", "wma"];
/// The earlier app's temporary decode files
const DECODE_PREFIX: &str = ".quire_decode_";

/// Whether a folder can be looked at now
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Here,
    /// Its parent is there and it is not: it was removed
    Gone,
    /// A drive that is not attached, a share that is offline, a permission problem
    Unreachable,
}

pub fn reach(folder: &Path) -> Reach {
    match std::fs::symlink_metadata(folder) {
        Ok(_) => Reach::Here,
        Err(e) if e.kind() == ErrorKind::NotFound && folder.parent().is_some_and(Path::is_dir) => Reach::Gone,
        Err(_) => Reach::Unreachable,
    }
}

/// Why a folder was left alone
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Missing,
    Unreachable,
    /// A link (or a Windows junction) where the folder should be
    Link,
    NotOurs,
    /// Not directly inside one of the recordings folders
    Elsewhere,
    /// Another meeting points at the same folder
    Shared,
    /// A recording is going on in it, or is still being saved or finished (its lock or its
    /// transcription progress note is still there)
    Recording,
}

/// Live, or not yet saved whole: a stop removes the lock and the transcription progress note
/// only once everything is saved, and recovery still needs the audio for speech not transcribed
pub fn still_recording(folder: &Path) -> bool {
    crate::recording::session::is_live(folder)
        || folder.join(crate::recording::session::LOCK_FILE).exists()
        || folder.join(crate::recording::saved::PROGRESS_FILE).exists()
}

/// The folder notes speech its audio holds and the transcript does not: Chatterleaf tries it again
/// when it can, so the sweep must not take the audio. What the person deletes still goes.
pub fn untranscribed(folder: &Path) -> bool {
    crate::recording::files::Metadata::read(folder).is_some_and(|m| m.untranscribed()) && !audio_files(folder).is_empty()
}

/// A link, or on Windows a reparse point that is not a cloud placeholder
pub fn is_link(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attributes = meta.file_attributes();
        let reparse = attributes & 0x400 != 0;
        let placeholder = attributes & 0x0040_0000 != 0;
        if reparse && !placeholder {
            return true;
        }
    }
    false
}

/// Checks a recording folder before anything in it is deleted
pub fn check(folder: &Path, roots: &[PathBuf], shared: bool) -> Result<(), Refusal> {
    match reach(folder) {
        Reach::Gone => return Err(Refusal::Missing),
        Reach::Unreachable => return Err(Refusal::Unreachable),
        Reach::Here => {}
    }
    if is_link(folder) {
        return Err(Refusal::Link);
    }
    if !folder.is_dir() {
        return Err(Refusal::Missing);
    }
    let marked = MARKERS
        .iter()
        .any(|m| std::fs::symlink_metadata(folder.join(m)).is_ok_and(|x| x.is_file()));
    if !marked {
        return Err(Refusal::NotOurs);
    }
    let parent = folder.parent().and_then(|p| dunce::canonicalize(p).ok());
    let inside = parent.is_some_and(|p| roots.iter().filter_map(|r| dunce::canonicalize(r).ok()).any(|r| r == p));
    if !inside {
        return Err(Refusal::Elsewhere);
    }
    // AE6: no link anywhere on the way from the recordings folder down to this one
    if through_link(folder, roots) {
        return Err(Refusal::Link);
    }
    if shared {
        return Err(Refusal::Shared);
    }
    if still_recording(folder) {
        return Err(Refusal::Recording);
    }
    Ok(())
}

/// AE6: a folder whose files this app may remove when its meeting is deleted: a real folder right
/// inside a recordings folder, with no link on the way down to it
pub fn contained(folder: &Path, roots: &[PathBuf]) -> bool {
    if is_link(folder) || !folder.is_dir() {
        return false;
    }
    let parent = folder.parent().and_then(|p| dunce::canonicalize(p).ok());
    let inside = parent.is_some_and(|p| roots.iter().filter_map(|r| dunce::canonicalize(r).ok()).any(|r| r == p));
    inside && !through_link(folder, roots)
}

/// True when the path passes through a link below its recordings folder (as written: the
/// recordings folder itself may be reached through one, as /var is on a Mac)
fn through_link(folder: &Path, roots: &[PathBuf]) -> bool {
    for step in folder.ancestors().skip(1) {
        if roots.iter().any(|r| r.as_path() == step) {
            return false;
        }
        if is_link(step) {
            return true;
        }
        if roots.iter().filter_map(|r| dunce::canonicalize(r).ok()).any(|r| r == step) {
            return false;
        }
    }
    false
}

fn plain_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() || m.file_type().is_symlink())
}

fn is_audio(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO.contains(&e.to_ascii_lowercase().as_str()))
}

/// The audio in a folder: audio files at the top, the earlier app's decode files, and every file
/// in the checkpoints folder. Each with a short name (never a full path: paths carry titles).
pub fn audio_files(folder: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if plain_file(&path) && (is_audio(&name) || name.starts_with(DECODE_PREFIX)) {
            found.push((path, name));
        }
    }
    let pieces = folder.join(CHECKPOINT_DIR);
    if pieces.is_dir() && !is_link(&pieces) {
        for entry in std::fs::read_dir(&pieces).into_iter().flatten().flatten() {
            let path = entry.path();
            if plain_file(&path) {
                found.push((path, format!("{CHECKPOINT_DIR}/{}", entry.file_name().to_string_lossy())));
            }
        }
    }
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

/// What deleting one folder's audio did
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Deletion {
    pub refused: Option<Refusal>,
    pub removed: usize,
    /// Files that stayed (in use, no permission): tried again at the next sweep
    pub stayed: usize,
}

impl Deletion {
    /// No audio is left
    pub fn complete(&self) -> bool {
        self.refused.is_none() && self.stayed == 0
    }
}

/// Deletes the audio in a recording folder, after `check`
/// How audio goes: removed for good (the scheduled sweep, as the earlier app does), or into the
/// system's Bin (what the person just said yes to, so a slip can be taken back)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Remove,
    Bin,
}

/// Where tests' "Bin" is: a folder of their own, never the real Bin
#[cfg(test)]
pub fn test_bin() -> PathBuf {
    std::env::temp_dir().join("chatterleaf-test-bin")
}

/// Moves one file into the system's Bin (in tests, into `test_bin`)
fn to_bin(path: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    {
        let bin = test_bin().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&bin)?;
        std::fs::rename(path, bin.join(path.file_name().unwrap_or_default()))
    }
    #[cfg(not(test))]
    {
        #[allow(unused_mut)]
        let mut bin = trash::TrashContext::default();
        #[cfg(target_os = "macos")]
        {
            // The system's own call: no Finder, no sound, no permission to ask for
            use trash::macos::{DeleteMethod, TrashContextExtMacos};
            bin.set_delete_method(DeleteMethod::NsFileManager);
        }
        bin.delete(path).map_err(|e| std::io::Error::other(e.to_string()))
    }
}

pub fn delete_audio(folder: &Path, roots: &[PathBuf], shared: bool, way: Way) -> Deletion {
    if let Err(refusal) = check(folder, roots, shared) {
        return Deletion {
            refused: Some(refusal),
            ..Default::default()
        };
    }
    let mut done = Deletion::default();
    for (path, _) in audio_files(folder) {
        // A link holds no audio of its own: it is only ever removed, never followed
        let link = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
        let result = if way == Way::Bin && !link {
            to_bin(&path)
        } else {
            std::fs::remove_file(&path)
        };
        let gone = match result {
            Ok(()) => std::fs::symlink_metadata(&path).is_err(),
            Err(e) => e.kind() == ErrorKind::NotFound,
        };
        if gone {
            done.removed += 1;
        } else {
            done.stayed += 1;
        }
    }
    let pieces = folder.join(CHECKPOINT_DIR);
    if !is_link(&pieces) {
        // Only when empty
        let _ = std::fs::remove_dir(&pieces);
    }
    done
}

/// How a recording was made, from its `metadata.json`: "audio" or "transcript_only"
pub fn recorded_mode(folder: &Path) -> Option<String> {
    let text = std::fs::read_to_string(folder.join("metadata.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("mode")?.as_str().map(str::to_string)
}

/// Bytes of audio in a folder
pub fn audio_bytes(folder: &Path) -> u64 {
    audio_files(folder)
        .iter()
        .filter_map(|(p, _)| std::fs::symlink_metadata(p).ok())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A finished recording: audio, a piece left in checkpoints, transcript and metadata
    pub(crate) fn recording(root: &Path, name: &str) -> PathBuf {
        let folder = root.join(name);
        std::fs::create_dir_all(folder.join(CHECKPOINT_DIR)).unwrap();
        for f in [
            "audio.mp4",
            "metadata.json",
            "transcripts.json",
            "notes.txt",
            ".checkpoints/chunk_00000.wav",
        ] {
            std::fs::write(folder.join(f), b"made up").unwrap();
        }
        folder
    }

    #[test]
    fn only_audio_goes_and_the_transcript_stays() {
        let root = tempfile::tempdir().unwrap();
        let folder = recording(root.path(), "Pond meeting");
        std::fs::write(folder.join("Extra.WAV"), b"x").unwrap();
        std::fs::write(folder.join(".quire_decode_1.pcm"), b"x").unwrap();
        let names: Vec<String> = audio_files(&folder).into_iter().map(|(_, n)| n).collect();
        assert_eq!(
            names,
            [".checkpoints/chunk_00000.wav", ".quire_decode_1.pcm", "Extra.WAV", "audio.mp4"]
        );
        let done = delete_audio(&folder, &[root.path().to_path_buf()], false, Way::Remove);
        assert!(done.complete(), "{done:?}");
        assert_eq!(done.removed, 4);
        for kept in ["metadata.json", "transcripts.json", "notes.txt"] {
            assert!(folder.join(kept).exists(), "{kept} stays");
        }
        assert!(!folder.join(CHECKPOINT_DIR).exists());
        assert!(!folder.join("audio.mp4").exists());
    }

    #[test]
    fn audio_said_yes_to_goes_to_the_bin_and_can_be_taken_back() {
        let root = tempfile::tempdir().unwrap();
        let folder = recording(root.path(), "Seed swap");
        std::fs::write(folder.join("audio.mp4"), b"the only copy").unwrap();
        let target = root.path().join("not-ours.mp3");
        std::fs::write(&target, b"x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, folder.join("link.mp3")).unwrap();
        let done = delete_audio(&folder, &[root.path().to_path_buf()], false, Way::Bin);
        assert!(done.complete(), "{done:?}");
        assert!(!folder.join("audio.mp4").exists());
        assert!(folder.join("transcripts.json").exists());
        assert!(target.exists(), "a link is removed, its target never moved");
        // The audio is in the Bin, whole
        let kept = std::fs::read_dir(test_bin())
            .unwrap()
            .flatten()
            .map(|d| d.path().join("audio.mp4"))
            .filter(|p| p.exists())
            .any(|p| std::fs::read(&p).unwrap() == b"the only copy");
        assert!(kept);
    }

    #[test]
    fn folders_that_are_not_clearly_ours_are_never_touched() {
        let root = tempfile::tempdir().unwrap();
        let roots = [root.path().join("recordings")];
        std::fs::create_dir_all(&roots[0]).unwrap();

        // Outside the recordings folders
        let elsewhere = recording(root.path(), "Elsewhere");
        assert_eq!(
            delete_audio(&elsewhere, &roots, false, Way::Remove).refused,
            Some(Refusal::Elsewhere)
        );
        assert!(elsewhere.join("audio.mp4").exists());

        // Inside, but without the marker files (someone's music)
        let music = roots[0].join("Music");
        std::fs::create_dir_all(&music).unwrap();
        std::fs::write(music.join("song.mp3"), b"x").unwrap();
        assert_eq!(delete_audio(&music, &roots, false, Way::Remove).refused, Some(Refusal::NotOurs));
        assert!(music.join("song.mp3").exists());

        // Shared with another meeting
        let shared = recording(&roots[0], "Shared");
        assert_eq!(delete_audio(&shared, &roots, true, Way::Remove).refused, Some(Refusal::Shared));
        assert!(shared.join("audio.mp4").exists());

        // Gone, and on a drive that is not attached
        assert_eq!(check(&roots[0].join("Gone"), &roots, false), Err(Refusal::Missing));
        assert_eq!(
            check(Path::new("/Volumes/Not Attached 4f1e/recordings/A"), &roots, false),
            Err(Refusal::Unreachable)
        );

        // A folder two levels down is not directly inside a recordings folder
        let deep = recording(&roots[0].join("Nested"), "Deeper");
        assert_eq!(check(&deep, &roots, false), Err(Refusal::Elsewhere));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_refused_and_never_followed() {
        let root = tempfile::tempdir().unwrap();
        let recordings = root.path().join("recordings");
        std::fs::create_dir_all(&recordings).unwrap();
        let real = recording(root.path(), "Real");
        let link = recordings.join("Linked");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(
            delete_audio(&link, std::slice::from_ref(&recordings), false, Way::Remove).refused,
            Some(Refusal::Link)
        );
        assert!(real.join("audio.mp4").exists());

        // A link named like audio inside a real folder is removed itself, its target kept
        let folder = recording(&recordings, "WithLink");
        let target = root.path().join("keep-me.mp3");
        std::fs::write(&target, b"x").unwrap();
        std::os::unix::fs::symlink(&target, folder.join("other.mp3")).unwrap();
        assert!(delete_audio(&folder, &[recordings], false, Way::Remove).complete());
        assert!(target.exists(), "a link's target is never deleted");
    }

    #[test]
    fn a_folder_being_recorded_into_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let folder = recording(root.path(), "Live");
        let lock = crate::recording::session::lock(&folder).unwrap();
        assert_eq!(
            delete_audio(&folder, &[root.path().to_path_buf()], false, Way::Remove).refused,
            Some(Refusal::Recording)
        );
        assert!(folder.join("audio.mp4").exists());
        // Stopped but not saved whole: the lock file stays until the save finishes
        drop(lock);
        assert_eq!(
            delete_audio(&folder, &[root.path().to_path_buf()], false, Way::Remove).refused,
            Some(Refusal::Recording)
        );
        std::fs::remove_file(folder.join(crate::recording::session::LOCK_FILE)).unwrap();
        // Speech still waiting to be transcribed from the audio on disk
        crate::recording::saved::mark_progress(&folder, 12.0).unwrap();
        assert_eq!(
            delete_audio(&folder, &[root.path().to_path_buf()], false, Way::Remove).refused,
            Some(Refusal::Recording)
        );
        std::fs::remove_file(folder.join(crate::recording::saved::PROGRESS_FILE)).unwrap();
        assert!(delete_audio(&folder, &[root.path().to_path_buf()], false, Way::Remove).complete());
    }

    #[test]
    fn the_mode_and_size_are_read() {
        let root = tempfile::tempdir().unwrap();
        let folder = recording(root.path(), "M");
        assert_eq!(recorded_mode(&folder), None);
        std::fs::write(folder.join("metadata.json"), r#"{"mode":"transcript_only"}"#).unwrap();
        assert_eq!(recorded_mode(&folder).as_deref(), Some("transcript_only"));
        assert_eq!(audio_bytes(&folder), 14);
    }
}
