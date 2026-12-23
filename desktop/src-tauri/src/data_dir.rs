//! Where the app's data lives. In development the folder must be named in an environment variable,
//! so a development build can never open the owner's real library by accident.

use std::path::{Path, PathBuf};

/// The environment variable that names the data folder
pub const DATA_DIR_VAR: &str = "CHATTERLEAF_DATA_DIR";

/// The library's file inside the data folder (the same name the earlier desktop app uses, so the
/// new app can later open the same library in place)
pub const DATABASE_FILE: &str = "meeting_minutes.sqlite";

/// Picks the data folder.
///
/// * `from_env`: the value of `CHATTERLEAF_DATA_DIR`, if set
/// * `development`: true until the switch (every build without the `shipped` feature)
/// * `app_data`: the app's own data folder from Tauri's path API (the real library)
///
/// A development build refuses to start without the variable, and refuses a variable that points
/// at the real data folder. A release build uses the variable when set, else the app's own folder.
pub fn choose(from_env: Option<&str>, development: bool, app_data: Option<&Path>) -> Result<PathBuf, String> {
    let named = from_env.map(str::trim).filter(|v| !v.is_empty()).map(PathBuf::from);
    match named {
        Some(dir) => {
            if !dir.is_absolute() {
                return Err(format!("{DATA_DIR_VAR} must be a full path, not \"{}\".", dir.display()));
            }
            if development && app_data.is_some_and(|real| same_place(&dir, real)) {
                return Err(format!(
                    "{DATA_DIR_VAR} points at the app's real data folder. Development builds never open the real library: use a copy or a sample library elsewhere."
                ));
            }
            Ok(dir)
        }
        None if development => Err(format!(
            "Development builds need {DATA_DIR_VAR} set to a folder holding a test library ({DATABASE_FILE}). See desktop/README.md."
        )),
        None => app_data
            .map(Path::to_path_buf)
            .ok_or_else(|| "The app's data folder could not be found.".to_string()),
    }
}

/// The environment variable that names a models folder of its own (optional)
pub const MODELS_DIR_VAR: &str = "CHATTERLEAF_MODELS_DIR";

/// Picks the folder speech models are kept in.
///
/// * `from_env`: the value of `CHATTERLEAF_MODELS_DIR`, if set
/// * `data_dir`: the data folder `choose` picked
/// * `development` and `app_data`: as for `choose`
///
/// The default is `models` in the data folder, which in the shipped app is the earlier app's own
/// models folder, so models it downloaded are used as they are. A development build never uses a
/// folder inside the app's real data folder, so it can never write there.
pub fn choose_models(from_env: Option<&str>, data_dir: &Path, development: bool, app_data: Option<&Path>) -> Result<PathBuf, String> {
    let dir = match from_env.map(str::trim).filter(|v| !v.is_empty()).map(PathBuf::from) {
        Some(dir) if !dir.is_absolute() => {
            return Err(format!("{MODELS_DIR_VAR} must be a full path, not \"{}\".", dir.display()));
        }
        Some(dir) => dir,
        None => data_dir.join("models"),
    };
    if development && app_data.is_some_and(|real| inside(&dir, real)) {
        return Err(format!(
            "The models folder {} is inside the app's real data folder. Development builds never write there: set {MODELS_DIR_VAR} to a folder elsewhere.",
            dir.display()
        ));
    }
    Ok(dir)
}

/// True when `path` is `folder` or inside it, following links where the folders exist
fn inside(path: &Path, folder: &Path) -> bool {
    let path = comparable(path);
    let folder = comparable(folder);
    path == folder || path.starts_with(&format!("{folder}{}", std::path::MAIN_SEPARATOR))
}

/// True when both paths name the same folder, following links where the folders exist
fn same_place(a: &Path, b: &Path) -> bool {
    // The folders, and the library files themselves, so a link to the real file inside another
    // folder is refused too
    comparable(a) == comparable(b) || comparable(&a.join(DATABASE_FILE)) == comparable(&b.join(DATABASE_FILE))
}

/// A path in a form two paths can be compared in: links resolved through the deepest part that
/// exists (the rest appended as written), Windows' `\\?\` prefix dropped, and lowercase (APFS and
/// NTFS usually ignore case). So a folder that does not exist yet compares the same way as one
/// that does.
fn comparable(path: &Path) -> String {
    let mut probe = path.to_path_buf();
    let mut rest = Vec::new();
    let resolved = loop {
        if let Ok(real) = probe.canonicalize() {
            break real;
        }
        match (probe.file_name().map(|n| n.to_os_string()), probe.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                probe = parent.to_path_buf();
            }
            _ => break path.to_path_buf(),
        }
    };
    let mut full = dunce::simplified(&resolved).to_path_buf();
    for name in rest.iter().rev() {
        full.push(name);
    }
    full.to_string_lossy().trim_end_matches(std::path::MAIN_SEPARATOR).to_lowercase()
}

/// A development build refuses a test library whose recordings folder is a link: through it,
/// recording and deleting audio would reach a folder outside the test library (perhaps the
/// real one)
pub fn check_recordings(data_dir: &Path, development: bool) -> Result<(), String> {
    let recordings = data_dir.join(crate::recording::prefs::DEFAULT_FOLDER);
    let linked = std::fs::symlink_metadata(&recordings).is_ok_and(|m| m.file_type().is_symlink());
    if development && linked {
        return Err(format!(
            "The recordings folder in {DATA_DIR_VAR} is a link. Development builds only record into a real folder inside the test library."
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_development_build_refuses_a_linked_recordings_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(check_recordings(dir.path(), true).is_ok(), "none yet");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.path().join("recordings")).unwrap();
        assert!(check_recordings(dir.path(), true).unwrap_err().contains("is a link"));
        assert!(check_recordings(dir.path(), false).is_ok(), "the shipped app keeps the earlier app's rules");
    }

    fn real() -> PathBuf {
        std::env::temp_dir().join("chatterleaf-real-data")
    }

    #[test]
    fn development_refuses_to_start_without_the_variable() {
        let err = choose(None, true, Some(&real())).unwrap_err();
        assert!(err.contains(DATA_DIR_VAR));
        let err = choose(Some("  "), true, Some(&real())).unwrap_err();
        assert!(err.contains(DATA_DIR_VAR));
    }

    #[test]
    fn development_refuses_the_real_data_folder() {
        let real = real();
        let err = choose(real.to_str(), true, Some(&real)).unwrap_err();
        assert!(err.contains("real"));
    }

    #[test]
    fn development_uses_the_named_folder() {
        let dir = std::env::temp_dir().join("chatterleaf-sample");
        assert_eq!(choose(dir.to_str(), true, Some(&real())).unwrap(), dir);
    }

    #[cfg(unix)]
    #[test]
    fn development_refuses_a_link_to_the_real_library() {
        let real = std::env::temp_dir().join("chatterleaf-real-linked");
        let other = std::env::temp_dir().join("chatterleaf-other-linked");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(real.join(DATABASE_FILE), b"").unwrap();
        let link = other.join(DATABASE_FILE);
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(real.join(DATABASE_FILE), &link).unwrap();
        assert!(choose(other.to_str(), true, Some(&real)).is_err());
    }

    #[test]
    fn a_relative_folder_is_refused() {
        assert!(choose(Some("library"), true, Some(&real())).is_err());
        assert!(choose(Some("library"), false, Some(&real())).is_err());
    }

    #[test]
    fn models_live_in_the_data_folder_unless_named() {
        let data = std::env::temp_dir().join("chatterleaf-sample");
        assert_eq!(choose_models(None, &data, true, Some(&real())).unwrap(), data.join("models"));
        let named = std::env::temp_dir().join("chatterleaf-test-models");
        assert_eq!(choose_models(named.to_str(), &data, true, Some(&real())).unwrap(), named);
        assert!(choose_models(Some("models"), &data, true, Some(&real())).is_err());
    }

    #[test]
    fn development_never_puts_models_in_the_real_data_folder() {
        let real = std::env::temp_dir().join("chatterleaf-real-models");
        std::fs::create_dir_all(&real).unwrap();
        let err = choose_models(real.join("models").to_str(), &real, true, Some(&real)).unwrap_err();
        assert!(err.contains("real data folder"), "{err}");
        // A data folder inside the real one would put models there too
        assert!(choose_models(None, &real.join("backups"), true, Some(&real)).is_err());
        // The shipped app uses its own folder, as the earlier app does
        assert_eq!(choose_models(None, &real, false, Some(&real)).unwrap(), real.join("models"));
    }

    #[cfg(unix)]
    #[test]
    fn development_refuses_a_link_into_the_real_data_folder() {
        let real = std::env::temp_dir().join("chatterleaf-real-models-linked");
        let other = std::env::temp_dir().join("chatterleaf-other-models-linked");
        std::fs::create_dir_all(real.join("models")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let link = other.join("models");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(real.join("models"), &link).unwrap();
        assert!(choose_models(link.to_str(), &other, true, Some(&real)).is_err());
        assert!(choose_models(None, &other, true, Some(&real)).is_err());
    }

    #[test]
    fn a_real_folder_that_does_not_exist_yet_is_still_recognised() {
        let real = std::env::temp_dir().join("chatterleaf-not-made-yet").join("com.example.app");
        let _ = std::fs::remove_dir_all(&real);
        assert!(choose(real.to_str(), true, Some(&real)).is_err());
        let trailing = format!("{}{}", real.display(), std::path::MAIN_SEPARATOR);
        assert!(choose(Some(&trailing), true, Some(&real)).is_err());
        assert!(choose_models(real.join("models").to_str(), &real, true, Some(&real)).is_err());
        assert!(choose_models(None, &real.join("backups"), true, Some(&real)).is_err());
        assert!(!real.exists(), "checking makes no folders");
        // A sibling whose name starts the same is not inside
        let sibling = std::env::temp_dir().join("chatterleaf-not-made-yet").join("com.example.app2");
        assert!(choose_models(sibling.join("models").to_str(), &sibling, true, Some(&real)).is_ok());
    }

    #[test]
    fn release_falls_back_to_the_app_folder() {
        assert_eq!(choose(None, false, Some(&real())).unwrap(), real());
        assert!(choose(None, false, None).is_err());
    }
}
