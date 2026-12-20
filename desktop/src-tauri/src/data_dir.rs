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

/// True when both paths name the same folder, following links where the folders exist
fn same_place(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let lower = |p: PathBuf| p.to_string_lossy().to_lowercase();
    // The folders, compared ignoring case (APFS and NTFS usually ignore it), and the library files
    // themselves, so a link to the real file inside another folder is refused too
    lower(canon(a)) == lower(canon(b))
        || lower(canon(&a.join(DATABASE_FILE))) == lower(canon(&b.join(DATABASE_FILE)))
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn release_falls_back_to_the_app_folder() {
        assert_eq!(choose(None, false, Some(&real())).unwrap(), real());
        assert!(choose(None, false, None).is_err());
    }
}
