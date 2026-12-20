//! Folders people make to sort their meetings, kept as the earlier app keeps them so both apps
//! read the same library: one `folders` row each (id `folder-<uuid>`, a name unique without
//! regard to case, at most 80 characters), and a meeting's folder in `meetings.folder_id`.
//!
//! * Deleting a folder keeps its meetings: they become unfiled, in the same transaction.
//! * Moving a meeting leaves its `updated_at` alone (filing is not editing), and works for any
//!   meeting in the library, as in the earlier app, except one being deleted.
//! * Folders have no parent column, so there are no folders inside folders.
//! * Each folder's leaf colour follows the order folders were made in (`leaf`, 0 to 3).

use anyhow::{anyhow, Result};
use serde::Serialize;

use crate::library::{parse_time, Folder, Library};
use crate::writes::now_text;

/// The longest folder name, as in the earlier app
const NAME_CHARS: usize = 80;
/// How many leaf colours folders take turns with
pub const LEAF_COLOURS: usize = 4;

/// A folder name as it is kept: one line, spaces single, not empty, within the limit
pub fn clean_name(name: &str) -> Result<String> {
    let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(anyhow!("Type a name for the folder."));
    }
    if name.chars().count() > NAME_CHARS {
        return Err(anyhow!("Folder names can be up to {NAME_CHARS} characters."));
    }
    Ok(name)
}

/// Which leaf colour each folder has: by the time it was made, then its id, taking turns
pub fn leaves(mut folders: Vec<(String, String)>) -> Vec<(String, u8)> {
    folders.sort_by(|(a_id, a_at), (b_id, b_at)| {
        // Unreadable times go last, as Date.parse's NaN never sorts first
        let (a, b) = (parse_time(a_at), parse_time(b_at));
        match (a, b) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
        .then_with(|| a_id.cmp(b_id))
    });
    folders
        .into_iter()
        .enumerate()
        .map(|(i, (id, _))| (id, (i % LEAF_COLOURS) as u8))
        .collect()
}

/// What a folder change did, for the list to follow
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FolderChange {
    pub folder: Option<Folder>,
    /// Meetings that left the folder (a deleted folder's meetings, now unfiled)
    pub unfiled: u64,
}

impl Library {
    /// The folders with their leaf colours, by name as the earlier app lists them
    pub async fn folders(&self) -> Result<Vec<Folder>> {
        let rows: Vec<(String, String, String)> =
            sqlx::query_as("SELECT id, name, CAST(created_at AS TEXT) FROM folders ORDER BY name COLLATE NOCASE, id")
                .fetch_all(&self.pool)
                .await?;
        let colour = leaves(rows.iter().map(|(id, _, at)| (id.clone(), at.clone())).collect());
        Ok(rows
            .into_iter()
            .map(|(id, name, _)| {
                let leaf = colour.iter().find(|(c, _)| *c == id).map_or(0, |(_, l)| *l);
                Folder { id, name, leaf }
            })
            .collect())
    }

    async fn folder_named(tx: &mut sqlx::SqliteConnection, name: &str) -> Result<Option<(String, String)>> {
        Ok(sqlx::query_as("SELECT id, name FROM folders WHERE name = ? COLLATE NOCASE")
            .bind(name)
            .fetch_optional(tx)
            .await?)
    }

    async fn folder_by_id(&self, id: &str) -> Result<Folder> {
        self.folders()
            .await?
            .into_iter()
            .find(|f| f.id == id)
            .ok_or_else(|| anyhow!("That folder is no longer in the library."))
    }

    /// Makes a folder. A name already used (case ignored) is refused, naming the folder.
    pub async fn create_folder(&self, name: &str) -> Result<Folder> {
        let name = clean_name(name)?;
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        if let Some((_, existing)) = Self::folder_named(&mut tx, &name).await? {
            return Err(anyhow!("There is already a folder called \u{201c}{existing}\u{201d}."));
        }
        let id = format!("folder-{}", uuid::Uuid::new_v4());
        let now = now_text();
        sqlx::query("INSERT INTO folders (id, name, created_at, updated_at) VALUES (?, ?, ?, ?)")
            .bind(&id)
            .bind(&name)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.folder_by_id(&id).await
    }

    /// Renames a folder. Another folder's name (case ignored) is refused; the same folder may
    /// change the case of its own name.
    pub async fn rename_folder(&self, id: &str, name: &str) -> Result<Folder> {
        let name = clean_name(name)?;
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        if let Some((other, existing)) = Self::folder_named(&mut tx, &name).await? {
            if other != id {
                return Err(anyhow!("There is already a folder called \u{201c}{existing}\u{201d}."));
            }
        }
        let changed = sqlx::query("UPDATE folders SET name = ?, updated_at = ? WHERE id = ?")
            .bind(&name)
            .bind(now_text())
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if changed.rows_affected() == 0 {
            return Err(anyhow!("That folder is no longer in the library."));
        }
        tx.commit().await?;
        self.folder_by_id(id).await
    }

    /// Deletes a folder; its meetings stay, unfiled. Returns how many meetings were in it.
    pub async fn delete_folder(&self, id: &str) -> Result<FolderChange> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let unfiled = sqlx::query("UPDATE meetings SET folder_id = NULL WHERE folder_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        let gone = sqlx::query("DELETE FROM folders WHERE id = ?").bind(id).execute(&mut *tx).await?;
        if gone.rows_affected() == 0 {
            return Err(anyhow!("That folder is no longer in the library."));
        }
        tx.commit().await?;
        Ok(FolderChange { folder: None, unfiled })
    }

    /// Files a meeting in a folder, or takes it out of every folder (None)
    pub async fn move_to_folder(&self, meeting_id: &str, folder_id: Option<&str>) -> Result<Option<Folder>> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(folder) = folder_id {
            let known: Option<(String,)> = sqlx::query_as("SELECT id FROM folders WHERE id = ?")
                .bind(folder)
                .fetch_optional(&mut *tx)
                .await?;
            if known.is_none() {
                return Err(anyhow!("That folder is no longer in the library."));
            }
        }
        // updated_at stays: filing a meeting is not editing it
        let moved = sqlx::query("UPDATE meetings SET folder_id = ? WHERE id = ? AND delete_requested_at IS NULL")
            .bind(folder_id)
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        if moved.rows_affected() == 0 {
            return Err(anyhow!("That meeting is no longer in the library."));
        }
        tx.commit().await?;
        match folder_id {
            Some(id) => Ok(Some(self.folder_by_id(id).await?)),
            None => Ok(None),
        }
    }
}

// ===== Commands =====

fn library(state: &tauri::State<'_, crate::State>) -> Result<std::sync::Arc<Library>, String> {
    state.0.as_ref().cloned().map_err(Clone::clone)
}

#[tauri::command]
pub async fn folder_create(state: tauri::State<'_, crate::State>, name: String) -> Result<Folder, String> {
    library(&state)?.create_folder(&name).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn folder_rename(state: tauri::State<'_, crate::State>, folder_id: String, name: String) -> Result<Folder, String> {
    library(&state)?.rename_folder(&folder_id, &name).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn folder_delete(state: tauri::State<'_, crate::State>, folder_id: String) -> Result<FolderChange, String> {
    library(&state)?.delete_folder(&folder_id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn meeting_move(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    folder_id: Option<String>,
) -> Result<Option<Folder>, String> {
    library(&state)?
        .move_to_folder(&meeting_id, folder_id.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    async fn sample_library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        sample::create(&path).await.unwrap();
        (dir, Library::open(&path).await.unwrap())
    }

    async fn updated_at(library: &Library, meeting: &str) -> String {
        let (at,): (String,) = sqlx::query_as("SELECT CAST(updated_at AS TEXT) FROM meetings WHERE id = ?")
            .bind(meeting)
            .fetch_one(&library.pool)
            .await
            .unwrap();
        at
    }

    #[test]
    fn names_are_one_clean_line_within_the_limit() {
        assert_eq!(clean_name("  Seed   swap\n2027 ").unwrap(), "Seed swap 2027");
        assert!(clean_name(" \t ").is_err());
        assert_eq!(clean_name(&"a".repeat(80)).unwrap().len(), 80);
        assert!(clean_name(&"a".repeat(81)).is_err());
    }

    #[test]
    fn leaf_colours_follow_the_order_folders_were_made_in_and_take_turns() {
        let got = leaves(vec![
            ("folder-e".into(), "2026-03-01T00:00:00Z".into()),
            ("folder-a".into(), "2026-01-01T00:00:00Z".into()),
            ("folder-c".into(), "2026-02-01T00:00:00+00:00".into()),
            ("folder-b".into(), "2026-01-01T00:00:00Z".into()),
            ("folder-x".into(), "not a time".into()),
        ]);
        assert_eq!(
            got,
            [
                ("folder-a".into(), 0),
                ("folder-b".into(), 1),
                ("folder-c".into(), 2),
                ("folder-e".into(), 3),
                ("folder-x".into(), 0)
            ]
        );
    }

    #[tokio::test]
    async fn a_folder_is_made_renamed_and_names_never_clash() {
        let (_dir, library) = sample_library().await;
        let made = library.create_folder("  Seed swap ").await.unwrap();
        assert!(made.id.starts_with("folder-"));
        assert_eq!(made.name, "Seed swap");
        // Made last of four, so the fourth colour
        assert_eq!(made.leaf, 3);
        let names: Vec<String> = library.folders().await.unwrap().into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["Garden Club", "Neighbourhood", "Pond Watch", "Seed swap"]);

        let clash = library.create_folder("garden club").await.unwrap_err().to_string();
        assert_eq!(clash, "There is already a folder called \u{201c}Garden Club\u{201d}.");
        let clash = library.rename_folder(&made.id, "POND WATCH").await.unwrap_err().to_string();
        assert!(clash.contains("Pond Watch"));
        // A folder may change the case of its own name
        let renamed = library.rename_folder(&made.id, "Seed Swap").await.unwrap();
        assert_eq!((renamed.name.as_str(), renamed.leaf), ("Seed Swap", 3));
        assert!(library.rename_folder("folder-missing", "Anything").await.is_err());
        assert!(library.create_folder("").await.is_err());
    }

    #[tokio::test]
    async fn deleting_a_folder_keeps_its_meetings_unfiled() {
        let (_dir, library) = sample_library().await;
        let before = library.listing().await.unwrap();
        let filed: Vec<String> = before
            .meetings
            .iter()
            .filter(|m| m.folder_id.as_deref() == Some(sample::GARDEN))
            .map(|m| m.id.clone())
            .collect();
        assert_eq!(filed.len(), 3);
        let change = library.delete_folder(sample::GARDEN).await.unwrap();
        assert_eq!(change.unfiled, 3);
        let after = library.listing().await.unwrap();
        assert_eq!(after.meetings.len(), before.meetings.len());
        for id in &filed {
            assert_eq!(after.meetings.iter().find(|m| &m.id == id).unwrap().folder_id, None);
        }
        assert!(!after.folders.iter().any(|f| f.id == sample::GARDEN));
        assert!(library.delete_folder(sample::GARDEN).await.is_err());
    }

    #[tokio::test]
    async fn moving_a_meeting_files_or_unfiles_it_and_leaves_its_time_alone() {
        let (_dir, library) = sample_library().await;
        let listing = library.listing().await.unwrap();
        let meeting = listing
            .meetings
            .iter()
            .find(|m| m.folder_id.as_deref() == Some(sample::GARDEN))
            .unwrap();
        let was = updated_at(&library, &meeting.id).await;

        let folder = library.move_to_folder(&meeting.id, Some(sample::POND)).await.unwrap().unwrap();
        assert_eq!(folder.name, "Pond Watch");
        assert_eq!(
            library.meeting(&meeting.id).await.unwrap().unwrap().folder.unwrap().id,
            sample::POND
        );
        assert_eq!(library.move_to_folder(&meeting.id, None).await.unwrap(), None);
        assert_eq!(library.meeting(&meeting.id).await.unwrap().unwrap().folder, None);
        assert_eq!(updated_at(&library, &meeting.id).await, was);

        assert!(library.move_to_folder(&meeting.id, Some("folder-missing")).await.is_err());
        assert!(library.move_to_folder("meeting-missing", Some(sample::POND)).await.is_err());
    }
}
