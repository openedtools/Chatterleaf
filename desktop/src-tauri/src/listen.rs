//! Listening to a meeting (a prototype): its saved audio, handed to the window a stretch at a time.
//!
//! The window asks for a meeting by its id at an address of its own (`chatterleaf-audio:`), never
//! for a file: which file that is, is decided here, by the same checks as transcribing again.
//! Only the main window is answered. The file is opened for each stretch and closed again, so a
//! recording being played can still be deleted (Windows refuses that while a file is open).
//! Nothing leaves the computer: the address is answered by the app itself.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::Result;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::Manager;

use crate::import::APART;
use crate::library::Library;

/// The address the window asks at: `chatterleaf-audio://localhost/<meeting id>`, on Windows
/// `http://chatterleaf-audio.localhost/<meeting id>` (both are named in the window's CSP)
pub const SCHEME: &str = "chatterleaf-audio";
/// The most given at a time; the player asks again for what follows
const MOST: u64 = 1024 * 1024;

fn kind(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("mp4" | "m4a") => "audio/mp4",
        Some("wav") => "audio/wav",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("aac") => "audio/aac",
        Some("ogg") => "audio/ogg",
        Some("webm") => "audio/webm",
        _ => "application/octet-stream",
    }
}

/// The first and last byte to give for a `Range` header; None when it asks past the end or for
/// something that is no single range
fn stretch(asked: Option<&str>, len: u64) -> Option<(u64, u64)> {
    let (first, last) = match asked {
        None => (0, u64::MAX),
        Some(asked) => {
            let (a, b) = asked.trim().strip_prefix("bytes=")?.split_once('-')?;
            match (a.trim(), b.trim()) {
                ("", tail) => (len.saturating_sub(tail.parse().ok()?), u64::MAX),
                (a, "") => (a.parse().ok()?, u64::MAX),
                (a, b) => (a.parse().ok()?, b.parse().ok()?),
            }
        }
    };
    let last = last.min(first.saturating_add(MOST - 1)).min(len.checked_sub(1)?);
    (first <= last).then_some((first, last))
}

fn empty(status: StatusCode) -> Response<Vec<u8>> {
    let mut r = Response::new(Vec::new());
    *r.status_mut() = status;
    r
}

fn read(path: &Path, asked: Option<&str>) -> std::io::Result<Response<Vec<u8>>> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let Some((first, last)) = stretch(asked, len) else {
        return Ok(empty(StatusCode::RANGE_NOT_SATISFIABLE));
    };
    file.seek(SeekFrom::Start(first))?;
    let mut body = Vec::with_capacity((last - first + 1) as usize);
    file.take(last - first + 1).read_to_end(&mut body)?;
    let reply = Response::builder()
        .status(StatusCode::PARTIAL_CONTENT)
        .header(header::CONTENT_TYPE, kind(path))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, body.len())
        .header(header::CONTENT_RANGE, format!("bytes {first}-{last}/{len}"))
        // Deleted audio must not play on from a copy the window kept
        .header(header::CACHE_CONTROL, "no-store")
        .body(body);
    Ok(reply.unwrap_or_else(|_| empty(StatusCode::INTERNAL_SERVER_ERROR)))
}

impl Library {
    /// The file to play for a meeting; or, in plain words, why there is none
    pub async fn listen_source(&self, meeting_id: &str) -> Result<std::result::Result<PathBuf, String>> {
        Ok(match self.again_source(meeting_id).await? {
            Ok(again) => Ok(again.audio),
            Err(why) if why == APART => Err("Part of this meeting's audio is still kept apart, so it cannot be played yet.".into()),
            Err(why) => Err(why),
        })
    }

    async fn listen(&self, meeting_id: &str, asked: Option<String>) -> Response<Vec<u8>> {
        let path = match self.listen_source(meeting_id).await {
            Ok(Ok(path)) => path,
            Ok(Err(_)) => return empty(StatusCode::NOT_FOUND),
            Err(e) => {
                eprintln!("listen: the meeting could not be looked up: {e:#}");
                return empty(StatusCode::INTERNAL_SERVER_ERROR);
            }
        };
        match tauri::async_runtime::spawn_blocking(move || read(&path, asked.as_deref())).await {
            Ok(Ok(reply)) => reply,
            // Without the path: it carries the meeting's title
            Ok(Err(e)) => {
                eprintln!("listen: the audio could not be read ({:?})", e.kind());
                empty(StatusCode::NOT_FOUND)
            }
            Err(_) => empty(StatusCode::INTERNAL_SERVER_ERROR),
        }
    }
}

/// Answers the window's player
pub fn answer(ctx: tauri::UriSchemeContext<'_, tauri::Wry>, request: Request<Vec<u8>>, responder: tauri::UriSchemeResponder) {
    if ctx.webview_label() != "main" {
        return responder.respond(empty(StatusCode::FORBIDDEN));
    }
    let app = ctx.app_handle().clone();
    // Ids are letters, digits and dashes; anything else is no meeting
    let id = request.uri().path().trim_start_matches('/').to_string();
    let asked = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(String::from);
    tauri::async_runtime::spawn(async move {
        let library = app.try_state::<crate::State>().and_then(|s| s.0.as_ref().ok().cloned());
        responder.respond(match library {
            Some(library) => library.listen(&id, asked).await,
            None => empty(StatusCode::NOT_FOUND),
        });
    });
}

pub mod commands {
    /// Why a meeting's audio does not play, in plain words; None when it should
    #[tauri::command]
    pub async fn listen_problem(state: tauri::State<'_, crate::State>, meeting_id: String) -> Result<Option<String>, String> {
        let library = state.0.as_ref().map_err(Clone::clone)?;
        library.listen_source(&meeting_id).await.map(|r| r.err()).map_err(crate::people_links::commands::plainly)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::db::tests::raw;
    use crate::sample::{BEING_DELETED, PLANTING};

    #[test]
    fn a_range_is_read_as_players_write_it() {
        assert_eq!(stretch(Some("bytes=0-1"), 10), Some((0, 1)), "how the Mac's player begins");
        assert_eq!(stretch(Some("bytes=4-"), 10), Some((4, 9)));
        assert_eq!(stretch(Some("bytes=-3"), 10), Some((7, 9)));
        assert_eq!(stretch(Some("bytes=8-99"), 10), Some((8, 9)));
        assert_eq!(stretch(None, 10), Some((0, 9)));
        assert_eq!(stretch(Some("bytes=5-"), MOST * 3), Some((5, MOST + 4)), "no more than a stretch at a time");
        for wrong in ["bytes=10-", "bytes=5-4", "bytes=a-b", "0-1", "bytes=0-1,3-4", "bytes=18446744073709551615-"] {
            assert_eq!(stretch(Some(wrong), 10), None, "{wrong}");
        }
        assert_eq!(stretch(None, 0), None);
    }

    #[tokio::test]
    async fn a_meetings_own_audio_is_given_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(crate::data_dir::DATABASE_FILE);
        crate::sample::create(&db).await.unwrap();
        let folder = dir.path().join("Planting");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("audio.mp4"), b"0123456789").unwrap();
        for id in [PLANTING, BEING_DELETED] {
            sqlx::query("UPDATE meetings SET folder_path = ?, audio_state = 'present' WHERE id = ?")
                .bind(folder.to_string_lossy().to_string())
                .bind(id)
                .execute(&raw(&db).await)
                .await
                .unwrap();
        }
        let library = Library::open(&db).await.unwrap();
        let r = library.listen(PLANTING, Some("bytes=2-4".into())).await;
        assert_eq!((r.status(), r.body().as_slice()), (StatusCode::PARTIAL_CONTENT, b"234".as_slice()));
        assert_eq!(r.headers()[header::CONTENT_RANGE], "bytes 2-4/10");
        assert_eq!(r.headers()[header::CONTENT_TYPE], "audio/mp4");
        assert_eq!(library.listen(PLANTING, Some("bytes=10-".into())).await.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        // A meeting being deleted, no meeting at all, and a path in place of an id
        for id in [BEING_DELETED, "", "../library.sqlite", "/etc/hosts", "..%2F..%2Fetc%2Fhosts"] {
            let r = library.listen(id, None).await;
            assert_eq!((r.status(), r.body().len()), (StatusCode::NOT_FOUND, 0), "{id}");
        }
        // Deleted: it says so and no longer plays, even with the file still there
        sqlx::query("UPDATE meetings SET audio_state = 'deleted' WHERE id = ?").bind(PLANTING).execute(&raw(&db).await).await.unwrap();
        assert_eq!(library.listen(PLANTING, None).await.status(), StatusCode::NOT_FOUND);
        assert!(library.listen_source(PLANTING).await.unwrap().unwrap_err().contains("was deleted"));
    }
}
