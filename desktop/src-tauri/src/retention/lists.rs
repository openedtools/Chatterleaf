//! What Settings lists about storage (parity, F-RET-2): recording folders no meeting points at,
//! recordings the safety rules keep, recordings past their time that are kept because the setting
//! is Keep, and audio whose deletion did not work yet and is tried again. Only looks: nothing here
//! deletes, stamps or moves anything.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::Serialize;

use super::files::{self, Refusal};
use super::policy::Retention;
use crate::library::Library;

/// A recordings folder no meeting in the library points at. Never deleted by the app.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Unmanaged {
    /// The folder's own name, without where it is
    pub name: String,
    /// Bytes of audio in it
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Kept {
    pub id: String,
    pub title: String,
    /// In plain words why
    pub why: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StorageLists {
    pub unmanaged: Vec<Unmanaged>,
    /// Due, but a safety rule keeps the audio
    pub kept_by_rules: Vec<Kept>,
    /// Past the time they were given, kept because the setting is Keep
    pub past_but_kept: Vec<Kept>,
    /// Due and not deleted yet: tried again at the next sweep
    pub pending: Vec<Kept>,
}

/// Why a safety rule keeps a recording's audio; None for a refusal that passes by itself
fn rule(refusal: Refusal) -> Option<&'static str> {
    match refusal {
        Refusal::Link => Some("Its folder is a link to somewhere else."),
        Refusal::NotOurs => Some("Its folder does not look like one Chatterleaf made."),
        Refusal::Elsewhere => Some("Its folder is not in the recordings folder."),
        Refusal::Shared => Some("Another meeting uses the same folder."),
        Refusal::Missing | Refusal::Unreachable | Refusal::Recording => None,
    }
}

fn waits(refusal: Option<Refusal>) -> &'static str {
    match refusal {
        Some(Refusal::Unreachable) => "Its drive is not connected.",
        Some(Refusal::Recording) => "It is still being recorded or saved.",
        _ => "A file may be in use. It is tried again within the hour.",
    }
}

/// Folders of ours directly in a recordings folder that are in none of `known`, oldest name first.
/// A folder being recorded or imported into is not counted: its meeting is on its way.
fn unmanaged(roots: &[PathBuf], known: &[PathBuf]) -> Vec<Unmanaged> {
    let known: Vec<PathBuf> = known.iter().filter_map(|k| dunce::canonicalize(k).ok()).collect();
    let mut found = Vec::new();
    for root in roots {
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let path = entry.path();
            if files::is_link(&path) || !path.is_dir() || !files::MARKERS.iter().any(|m| path.join(m).is_file()) {
                continue;
            }
            let ours = dunce::canonicalize(&path).is_ok_and(|p| known.contains(&p));
            if ours || files::still_recording(&path) || path.join(crate::import::IN_PROGRESS).exists() {
                continue;
            }
            found.push(Unmanaged {
                name: entry.file_name().to_string_lossy().into_owned(),
                bytes: files::audio_bytes(&path),
            });
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

type DueRow = (String, String, Option<String>, Option<String>);

impl Library {
    pub async fn storage_lists(&self, roots: &[PathBuf], now: DateTime<Utc>) -> Result<StorageLists> {
        let known: Vec<(String,)> = sqlx::query_as(
            "SELECT folder_path FROM meetings WHERE TRIM(COALESCE(folder_path, '')) <> ''
             UNION SELECT part_folder FROM meeting_parts WHERE TRIM(COALESCE(part_folder, '')) <> ''",
        )
        .fetch_all(&self.pool)
        .await?;
        let known: Vec<PathBuf> = known.into_iter().map(|(f,)| PathBuf::from(f)).collect();
        let places = roots.to_vec();
        let mut lists = StorageLists {
            unmanaged: tokio::task::spawn_blocking(move || unmanaged(&places, &known)).await?,
            ..StorageLists::default()
        };
        let keep_all = self.retention_setting().await?.retention == Retention::Always;
        let rows: Vec<DueRow> = sqlx::query_as(
            "SELECT id, title, folder_path, CAST(audio_expires_at AS TEXT) FROM meetings
             WHERE audio_state = 'present' AND audio_expires_at IS NOT NULL AND finalized_at IS NOT NULL
               AND COALESCE(audio_retention, 'keep') <> 'keep' AND delete_requested_at IS NULL
             ORDER BY created_at",
        )
        .fetch_all(&self.pool)
        .await?;
        for (id, title, folder, expires) in rows {
            if expires.as_deref().and_then(crate::library::parse_time).is_none_or(|e| e > now) {
                continue;
            }
            if keep_all {
                lists.past_but_kept.push(Kept {
                    id,
                    title,
                    why: "Kept because recordings are now kept until you delete them.",
                });
                continue;
            }
            let Some(folder) = folder.filter(|f| !f.trim().is_empty()) else {
                continue;
            };
            let shared = Self::shared(&self.pool, &id, &folder).await?;
            let places = roots.to_vec();
            let refusal = tokio::task::spawn_blocking(move || files::check(Path::new(&folder), &places, shared).err()).await?;
            match refusal.and_then(rule) {
                Some(why) => lists.kept_by_rules.push(Kept { id, title, why }),
                None if refusal == Some(Refusal::Missing) => {}
                None => lists.pending.push(Kept {
                    id,
                    title,
                    why: waits(refusal),
                }),
            }
        }
        Ok(lists)
    }
}

#[tauri::command]
pub async fn storage_lists(
    state: tauri::State<'_, crate::State>,
    recorder: tauri::State<'_, Arc<crate::recording::commands::Recorder>>,
) -> std::result::Result<StorageLists, String> {
    let library = state.0.as_ref().map_err(Clone::clone)?.clone();
    library.storage_lists(&recorder.roots(), Utc::now()).await.map_err(|e| {
        eprintln!("retention: the storage lists could not be read: {e:#}");
        "The recordings on this computer could not be looked through.".to_string()
    })
}
