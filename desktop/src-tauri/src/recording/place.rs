//! Where recordings are saved (plan AE5b): the earlier app's `save_folder`, chosen through the
//! system's folder dialog. A folder that a cloud service syncs is named before it is used, since
//! meeting audio is private. Recordings made before stay where they are. A test build always
//! records into its own test library, whatever is chosen.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;

use super::commands::Recorder;
use super::prefs;

/// The cloud service that syncs a folder, from its path, as the earlier app judged it
pub fn cloud_of(path: &Path) -> Option<&'static str> {
    let p = path.to_string_lossy().to_lowercase().replace('\\', "/");
    if p.contains("onedrive") {
        Some("OneDrive")
    } else if p.contains("iclouddrive") || p.contains("icloud drive") || p.contains("mobile documents") {
        Some("iCloud Drive")
    } else if p.contains("dropbox") {
        Some("Dropbox")
    } else if p.contains("cloudstorage/googledrive") || p.contains("google drive") {
        Some("Google Drive")
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Place {
    /// Where new recordings go now
    pub path: String,
    /// The app's own folder, not one the person chose
    pub default: bool,
    /// The service that syncs it, when one does
    pub cloud: Option<&'static str>,
    /// A test build: recordings go into its own folder, whatever is chosen
    pub test_build: bool,
    /// Parity: the folder is not there or cannot be written now, so recordings go to the app's own
    pub missing: bool,
}

fn place(recorder: &Recorder) -> Place {
    let (dir, development) = recorder.data_dir();
    let chosen = prefs::read(dir).save_folder.filter(|p| p.is_absolute());
    let path = recorder.recordings_root();
    Place {
        missing: prefs::root_for_recording(dir, &prefs::read(dir), development).1.is_some(),
        cloud: cloud_of(&path),
        default: chosen.is_none(),
        path: path.to_string_lossy().into_owned(),
        test_build: development,
    }
}

#[tauri::command]
pub fn recordings_folder(recorder: tauri::State<'_, Arc<Recorder>>) -> Place {
    place(&recorder)
}

/// A folder the person picks; nothing changes until they confirm it with `recordings_folder_set`
#[derive(Debug, Clone, Serialize)]
pub struct Picked {
    pub path: String,
    pub cloud: Option<&'static str>,
}

#[tauri::command]
pub async fn recordings_folder_pick(app: tauri::AppHandle) -> Result<Option<Picked>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked: Option<PathBuf> = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Where should recordings be saved?")
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(picked.map(|p| Picked {
        cloud: cloud_of(&p),
        path: p.to_string_lossy().into_owned(),
    }))
}

/// Saves where recordings go; None goes back to the app's own folder
#[tauri::command]
pub fn recordings_folder_set(recorder: tauri::State<'_, Arc<Recorder>>, path: Option<String>) -> Result<Place, String> {
    if recorder.is_recording() {
        return Err("A recording is going. Change the folder once it is saved.".into());
    }
    let folder = path.map(PathBuf::from);
    if let Some(f) = &folder {
        if !f.is_absolute() || !f.is_dir() {
            return Err("That folder is not there.".into());
        }
        if !prefs::can_write_into(f) {
            return Err("Chatterleaf cannot write into that folder. Choose another.".into());
        }
    }
    let (dir, _) = recorder.data_dir();
    prefs::remember_save_folder(dir, folder.as_deref()).map_err(|e| {
        eprintln!("settings: the recordings folder was not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })?;
    Ok(place(&recorder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_a_cloud_service_syncs_are_named() {
        assert_eq!(
            cloud_of(Path::new("/Users/example/Library/Mobile Documents/com~apple~CloudDocs/Rec")),
            Some("iCloud Drive")
        );
        assert_eq!(cloud_of(Path::new("C:\\Users\\example\\OneDrive\\Recordings")), Some("OneDrive"));
        assert_eq!(cloud_of(Path::new("/Users/example/Dropbox/Rec")), Some("Dropbox"));
        assert_eq!(
            cloud_of(Path::new("/Users/example/Library/CloudStorage/GoogleDrive-x/My Drive")),
            Some("Google Drive")
        );
        assert_eq!(cloud_of(Path::new("/Users/example/Recordings")), None);
    }
}
