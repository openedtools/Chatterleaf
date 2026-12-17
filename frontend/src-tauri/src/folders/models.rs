use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// A user-created folder for organizing meetings.
#[derive(Debug, Clone, FromRow, Serialize, Deserialize, PartialEq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
}

/// A folder plus how many meetings it holds.
#[derive(Debug, Clone, FromRow, Serialize, Deserialize, PartialEq)]
pub struct FolderSummary {
    pub id: String,
    pub name: String,
    pub meeting_count: i64,
    /// Folders take their colours in the order they were made (plan PY2)
    pub created_at: String,
}

/// One row of the sidebar meeting list. `folder_id` is None for unfiled meetings.
#[derive(Debug, Clone, FromRow, Serialize, Deserialize, PartialEq)]
pub struct MeetingListItem {
    /// As stored, which can be in more than one form
    pub created_at: String,
    pub id: String,
    pub title: String,
    pub folder_id: Option<String>,
    /// Being deleted, waiting for a recording file that is in use
    pub deleting: bool,
    /// Where it was recorded ("iPhone"), or nothing when that was here
    pub recorded_on: Option<String>,
}
