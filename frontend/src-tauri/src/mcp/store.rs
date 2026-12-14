//! Read-only access to the meetings database for the connector.

use anyhow::Result;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};

/// The database file inside the app's data folder (the same file `database/manager.rs` opens).
pub fn database_file(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("meeting_minutes.sqlite")
}

/// Opens the database read-only: SQLite itself refuses any write on this connection.
pub async fn open_read_only(_db: &Path) -> Result<SqlitePool> {
    todo!("read-only pool")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{protocol, test_library};

    #[tokio::test]
    async fn a_whole_session_leaves_the_database_file_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let db = database_file(dir.path());
        {
            let options = sqlx::sqlite::SqliteConnectOptions::new().filename(&db).create_if_missing(true);
            let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
            test_library::seed(&pool).await;
            pool.close().await;
        }
        let before = std::fs::read(&db).unwrap();

        let pool = open_read_only(&db).await.unwrap();
        for line in [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_folders","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"recent_meetings","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"search_meetings","arguments":{"query":"tomato"}}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_meeting","arguments":{"id":"m-seeds"}}}"#,
        ] {
            protocol::handle_line(line, Some(&pool)).await;
        }
        let write = sqlx::query("DELETE FROM meetings").execute(&pool).await;
        assert!(write.is_err(), "the connection refuses writes");
        pool.close().await;

        assert_eq!(std::fs::read(&db).unwrap(), before, "not one byte changed");
    }
}
