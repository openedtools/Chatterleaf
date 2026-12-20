//! Keeps a meeting's `updated_at` fresh while it is being recorded or saved. The earlier app's
//! sweep stamps (and with "right after save" deletes the audio of) a meeting it finds unstamped
//! and unchanged for 10 minutes; a recording this app is still making must never look like that.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tokio::runtime::Handle;

use crate::library::Library;

/// How often the meeting is touched: well inside the earlier app's 10 minutes
pub const EVERY: Duration = Duration::from_secs(30);

/// Touches a meeting on its own thread until stopped or dropped
pub struct Heartbeat {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Heartbeat {
    pub fn start(library: Arc<Library>, rt: Handle, meeting_id: String, every: Duration) -> Heartbeat {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::Builder::new()
            .name("recording-heartbeat".into())
            .spawn(move || {
                let mut last: Option<Instant> = None;
                while !stopping.load(Ordering::SeqCst) {
                    if last.is_none_or(|l| l.elapsed() >= every) {
                        if let Err(e) = rt.block_on(library.touch_meeting(&meeting_id)) {
                            eprintln!("recording: the meeting's time was not kept fresh: {e:#}");
                        }
                        last = Some(Instant::now());
                    }
                    std::thread::sleep(Duration::from_millis(50).min(every));
                }
            })
            .ok();
        Heartbeat { stop, thread }
    }

    /// Stops touching, and waits for the thread
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.halt();
    }
}

/// Runs `work`, touching the meeting now and every `every` until it ends (for async work such as
/// recovery's transcription of saved audio)
pub async fn touching<F: Future>(library: &Library, meeting_id: &str, every: Duration, work: F) -> F::Output {
    tokio::pin!(work);
    let mut tick = tokio::time::interval(every);
    loop {
        tokio::select! {
            out = &mut work => return out,
            _ = tick.tick() => {
                if let Err(e) = library.touch_meeting(meeting_id).await {
                    eprintln!("recording: the meeting's time was not kept fresh: {e:#}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    async fn updated(library: &Library, id: &str) -> String {
        let (t,): (String,) = sqlx::query_as("SELECT CAST(updated_at AS TEXT) FROM meetings WHERE id = ?")
            .bind(id)
            .fetch_one(&library.pool)
            .await
            .unwrap();
        t
    }

    async fn age(library: &Library, id: &str) {
        sqlx::query("UPDATE meetings SET updated_at = '2026-01-01T00:00:00Z' WHERE id = ?")
            .bind(id)
            .execute(library.writer().await.unwrap())
            .await
            .unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_meeting_being_recorded_or_saved_never_looks_left_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        sample::create(&path).await.unwrap();
        let library = Arc::new(Library::open(&path).await.unwrap());
        let id = sample::POND_MEETING;
        age(&library, id).await;

        // While recording: touched at once and again and again
        let beat = Heartbeat::start(library.clone(), Handle::current(), id.to_string(), Duration::from_millis(100));
        let lib = library.clone();
        tokio::time::timeout(Duration::from_secs(10), async move {
            while updated(&lib, id).await.starts_with("2026-01-01") {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("touched");
        age(&library, id).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!updated(&library, id).await.starts_with("2026-01-01"), "touched again");
        tokio::task::spawn_blocking(move || beat.stop()).await.unwrap();
        age(&library, id).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(updated(&library, id).await.starts_with("2026-01-01"), "stopped with the save");

        // While saving (joining and transcribing what is left)
        let out = touching(&library, id, Duration::from_millis(50), async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            7
        })
        .await;
        assert_eq!(out, 7);
        assert!(!updated(&library, id).await.starts_with("2026-01-01"));
    }
}
