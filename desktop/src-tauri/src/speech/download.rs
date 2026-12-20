//! Downloading a model: one file after another into `<file>.part`, resuming from what is already on
//! disk, cancellable at any moment (the part stays, so the next start resumes), and checked against
//! its pinned size and SHA-256 before it takes its real name. Nothing is ever loaded unchecked.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use super::catalog::{ModelFile, ModelSpec};
use super::store::{file_size, sha256_of, ModelStore};

/// How far a model's download has come, over all its files
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DownloadError {
    /// Stopped on request; what was downloaded is kept for resuming
    Cancelled,
    /// Something went wrong; the message is for people
    Failed(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DownloadError::Cancelled => write!(f, "The download was cancelled."),
            DownloadError::Failed(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for DownloadError {}

fn failed(message: impl Into<String>) -> DownloadError {
    DownloadError::Failed(message.into())
}

type UrlFor = Arc<dyn Fn(&ModelFile) -> String + Send + Sync>;

/// Downloads models. Tests point it at a local server instead of the pinned addresses.
#[derive(Clone)]
pub struct Downloader {
    client: reqwest::Client,
    url_for: UrlFor,
}

impl Default for Downloader {
    fn default() -> Self {
        Self::with_urls(|file| file.url.clone())
    }
}

impl Downloader {
    pub fn with_urls(url_for: impl Fn(&ModelFile) -> String + Send + Sync + 'static) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            // A stalled connection fails instead of hanging; the next start resumes
            .read_timeout(Duration::from_secs(60))
            .user_agent("Chatterleaf")
            .build()
            .expect("an HTTP client");
        Self {
            client,
            url_for: Arc::new(url_for),
        }
    }

    /// Downloads every file of a model that is not already there and sound. `progress` is called as
    /// bytes arrive (at most about once per 0.1%), and once at the end.
    pub async fn download(
        &self,
        store: &ModelStore,
        spec: &ModelSpec,
        cancel: &CancellationToken,
        mut progress: impl FnMut(Progress) + Send,
    ) -> Result<(), DownloadError> {
        let _lock = store
            .lock(spec)
            .map_err(|_| failed(format!("{} is already downloading in another Chatterleaf window.", spec.label)))?;
        let total = spec.bytes();
        let mut finished = 0u64;
        let mut last_reported = u64::MAX;
        let mut report = |done: u64, force: bool| {
            let step = done.saturating_mul(1000) / total.max(1);
            if force || step != last_reported {
                last_reported = step;
                progress(Progress { done, total });
            }
        };
        for file in &spec.files {
            if cancel.is_cancelled() {
                return Err(DownloadError::Cancelled);
            }
            self.fetch_file(store, spec, file, cancel, &mut |bytes| report(finished + bytes, false))
                .await?;
            finished += file.bytes;
            report(finished, true);
        }
        Ok(())
    }

    async fn fetch_file(
        &self,
        store: &ModelStore,
        spec: &ModelSpec,
        file: &ModelFile,
        cancel: &CancellationToken,
        on_bytes: &mut (dyn FnMut(u64) + Send),
    ) -> Result<(), DownloadError> {
        let target = store.path_of(spec, file);
        let part = store.part_path(spec, file);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| failed(format!("Could not make the models folder: {e}")))?;
        }

        // A file under the real name is never changed until it is known: one that passes its
        // check is kept; one at the full size or larger that fails is set aside (as a check before
        // loading would do); a shorter one may be the earlier app's download still being written,
        // so it is left alone and replaced only once our own copy has passed its check.
        if let Some(size) = file_size(&target) {
            if size == file.bytes && hash_matches(&target, file).await {
                store.remember(&target);
                on_bytes(file.bytes);
                return Ok(());
            }
            if size >= file.bytes {
                store.set_aside(spec, file);
            }
        }

        let mut have = file_size(&part).unwrap_or(0);
        if have > file.bytes {
            let _ = tokio::fs::remove_file(&part).await;
            have = 0;
        }
        if have < file.bytes {
            have = self.receive(file, &part, have, cancel, on_bytes).await?;
        }
        on_bytes(have);

        // The check: exact size, then the pinned SHA-256
        if have != file.bytes || !hash_matches(&part, file).await {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(failed(format!(
                "{} did not match its published checksum, so it was deleted. Try the download again.",
                file.name
            )));
        }
        tokio::fs::rename(&part, &target)
            .await
            .map_err(|e| failed(format!("Could not finish {}: {e}", file.name)))?;
        store.remember(&target);
        // A copy set aside after failing its check is no longer needed
        let _ = tokio::fs::remove_file(store.set_aside_path(spec, file)).await;
        Ok(())
    }

    /// Appends the rest of a file to `part`, starting at `have` bytes. Returns the bytes on disk.
    async fn receive(
        &self,
        file: &ModelFile,
        part: &Path,
        mut have: u64,
        cancel: &CancellationToken,
        on_bytes: &mut (dyn FnMut(u64) + Send),
    ) -> Result<u64, DownloadError> {
        let url = (self.url_for)(file);
        let mut request = self.client.get(&url);
        if have > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
        }
        let response = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(DownloadError::Cancelled),
            // net: a model download the person starts on the Models page (pinned address and hash)
            sent = request.send() => sent.map_err(|e| failed(format!("Could not reach the download server: {}", without_url(&e))))?,
        };

        let status = response.status();
        let append = match status {
            reqwest::StatusCode::PARTIAL_CONTENT => {
                if content_range_start(&response) != Some(have) {
                    return Err(failed("The download server sent the wrong part of the file. Try again."));
                }
                true
            }
            reqwest::StatusCode::OK => {
                // The server ignored the resume request: start this file over
                have = 0;
                false
            }
            reqwest::StatusCode::RANGE_NOT_SATISFIABLE => {
                // The part on disk is not a prefix of this file: start it over next time
                let _ = tokio::fs::remove_file(part).await;
                return Err(failed(format!(
                    "{} could not be resumed, so it will start over. Try again.",
                    file.name
                )));
            }
            other => return Err(failed(format!("The download server answered {other}."))),
        };

        let mut out = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(part)
            .await
            .map_err(|e| failed(format!("Could not write {}: {e}", file.name)))?;
        let mut body = response.bytes_stream();
        loop {
            let next = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    let _ = out.flush().await;
                    return Err(DownloadError::Cancelled);
                }
                next = body.next() => next,
            };
            let Some(chunk) = next else { break };
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(e) => {
                    // Land what was received, so the next start resumes from the right place
                    let _ = out.flush().await;
                    return Err(failed(format!("The download stopped: {}. Start it again to resume.", without_url(&e))));
                }
            };
            if have + chunk.len() as u64 > file.bytes {
                drop(out);
                let _ = tokio::fs::remove_file(part).await;
                return Err(failed(format!("{} is larger than expected, so it was deleted.", file.name)));
            }
            out.write_all(&chunk)
                .await
                .map_err(|e| failed(format!("Could not write {}: {e}", file.name)))?;
            have += chunk.len() as u64;
            on_bytes(have);
        }
        out.flush()
            .await
            .map_err(|e| failed(format!("Could not write {}: {e}", file.name)))?;
        out.sync_all()
            .await
            .map_err(|e| failed(format!("Could not write {}: {e}", file.name)))?;
        if have < file.bytes {
            return Err(failed("The download stopped early. Start it again to resume."));
        }
        Ok(have)
    }
}

async fn hash_matches(path: &Path, file: &ModelFile) -> bool {
    let path = path.to_path_buf();
    let expected = file.sha256.clone();
    tokio::task::spawn_blocking(move || sha256_of(&path).map(|h| h == expected).unwrap_or(false))
        .await
        .unwrap_or(false)
}

fn content_range_start(response: &reqwest::Response) -> Option<u64> {
    let value = response.headers().get(reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    let range = value.strip_prefix("bytes ")?;
    range.split('-').next()?.trim().parse().ok()
}

/// An error without the address in it (addresses carry no secrets here, but keep messages short)
fn without_url(e: &reqwest::Error) -> String {
    let mut text = e.to_string();
    if let Some(url) = e.url() {
        text = text.replace(&format!(" ({url})"), "").replace(url.as_str(), "the server");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::catalog::EngineKind;
    use crate::speech::store::tests::made_up;
    use crate::speech::store::ModelState;
    use std::sync::Mutex;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    /// How the test server behaves
    #[derive(Clone, Default)]
    struct Behaviour {
        /// Answer every request in full, ignoring Range
        ignore_range: bool,
        /// Close the connection after this many body bytes (first request only)
        drop_after: Option<usize>,
        /// Wait this long between 1 KiB chunks
        slow: Option<Duration>,
    }

    /// Each request's file name and Range start
    type Seen = Arc<Mutex<Vec<(String, Option<String>)>>>;

    /// A tiny HTTP server on localhost that serves files by name and honours Range
    struct TestServer {
        base: String,
        /// The Range header of each request, by file name
        requests: Seen,
    }

    impl TestServer {
        async fn start(files: Vec<(&'static str, Vec<u8>)>, behaviour: Behaviour) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let requests: Seen = Arc::new(Mutex::new(Vec::new()));
            let seen = requests.clone();
            let files = Arc::new(files);
            tokio::spawn(async move {
                let mut first = true;
                loop {
                    let Ok((mut socket, _)) = listener.accept().await else { return };
                    let files = files.clone();
                    let seen = seen.clone();
                    let behaviour = behaviour.clone();
                    let drop_after = if first { behaviour.drop_after } else { None };
                    first = false;
                    tokio::spawn(async move {
                        let mut head = Vec::new();
                        let mut byte = [0u8; 1];
                        while !head.ends_with(b"\r\n\r\n") {
                            if socket.read(&mut byte).await.unwrap_or(0) == 0 {
                                return;
                            }
                            head.push(byte[0]);
                        }
                        let head = String::from_utf8_lossy(&head).to_string();
                        let name = head
                            .split_whitespace()
                            .nth(1)
                            .unwrap_or("/")
                            .rsplit('/')
                            .next()
                            .unwrap()
                            .to_string();
                        let range = head.lines().find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("range: bytes=")
                                .map(|r| r.trim_end_matches('-').to_string())
                        });
                        seen.lock().unwrap().push((name.clone(), range.clone()));
                        let Some((_, data)) = files.iter().find(|(n, _)| *n == name) else {
                            let _ = socket
                                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                                .await;
                            return;
                        };
                        let start = if behaviour.ignore_range {
                            0
                        } else {
                            range.and_then(|r| r.parse::<usize>().ok()).unwrap_or(0)
                        };
                        let head = if start > 0 {
                            if start >= data.len() {
                                let msg = format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", data.len());
                                let _ = socket.write_all(msg.as_bytes()).await;
                                return;
                            }
                            format!(
                                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                data.len() - 1,
                                data.len(),
                                data.len() - start
                            )
                        } else {
                            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len())
                        };
                        if socket.write_all(head.as_bytes()).await.is_err() {
                            return;
                        }
                        let body = &data[start..];
                        let limit = drop_after.unwrap_or(body.len()).min(body.len());
                        for chunk in body[..limit].chunks(1024) {
                            if socket.write_all(chunk).await.is_err() {
                                return;
                            }
                            if let Some(pause) = behaviour.slow {
                                tokio::time::sleep(pause).await;
                            }
                        }
                        let _ = socket.flush().await;
                    });
                }
            });
            Self { base, requests }
        }

        fn downloader(&self) -> Downloader {
            let base = self.base.clone();
            Downloader::with_urls(move |file| format!("{base}/rev/{}", file.name))
        }

        fn ranges(&self) -> Vec<(String, Option<String>)> {
            self.requests.lock().unwrap().clone()
        }
    }

    fn bytes(n: usize, seed: u8) -> Vec<u8> {
        (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
    }

    #[tokio::test]
    async fn downloads_every_file_checks_it_and_reports_progress() {
        let (a, b) = (bytes(50_000, 1), bytes(7_000, 2));
        let spec = made_up(EngineKind::Parakeet, &[("encoder.onnx", &a), ("vocab.txt", &b)]);
        let server = TestServer::start(vec![("encoder.onnx", a.clone()), ("vocab.txt", b.clone())], Behaviour::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let mut seen = Vec::new();
        server
            .downloader()
            .download(&store, &spec, &CancellationToken::new(), |p| seen.push(p))
            .await
            .unwrap();

        assert_eq!(store.state(&spec), ModelState::Installed);
        assert_eq!(store.verify(&spec), Ok(()));
        assert_eq!(std::fs::read(store.path_of(&spec, &spec.files[0])).unwrap(), a);
        assert!(!store.part_path(&spec, &spec.files[0]).exists());
        assert_eq!(
            seen.last(),
            Some(&Progress {
                done: 57_000,
                total: 57_000
            })
        );
        assert!(seen.windows(2).all(|w| w[0].done <= w[1].done), "progress only moves forward");
        assert!(seen.len() > 3);
    }

    #[tokio::test]
    async fn an_installed_model_is_not_downloaded_again() {
        let a = bytes(4_000, 3);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let server = TestServer::start(vec![("ggml-x.bin", a.clone())], Behaviour::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        std::fs::write(dir.path().join("ggml-x.bin"), &a).unwrap();
        server
            .downloader()
            .download(&store, &spec, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        assert!(server.ranges().is_empty());
    }

    #[tokio::test]
    async fn a_partial_download_resumes_where_it_stopped() {
        let a = bytes(30_000, 4);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let server = TestServer::start(vec![("ggml-x.bin", a.clone())], Behaviour::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        std::fs::write(store.part_path(&spec, &spec.files[0]), &a[..12_345]).unwrap();
        server
            .downloader()
            .download(&store, &spec, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        assert_eq!(server.ranges(), vec![("ggml-x.bin".to_string(), Some("12345".to_string()))]);
        assert_eq!(std::fs::read(store.path_of(&spec, &spec.files[0])).unwrap(), a);
    }

    #[tokio::test]
    async fn the_earlier_apps_partial_file_is_left_alone_until_ours_passes() {
        let a = bytes(30_000, 5);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let server = TestServer::start(
            vec![("ggml-x.bin", a.clone())],
            Behaviour {
                slow: Some(Duration::from_millis(1)),
                ..Default::default()
            },
        )
        .await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        // The earlier app downloads in place, under the real name, and may still be writing it
        let target = store.path_of(&spec, &spec.files[0]);
        std::fs::write(&target, &a[..20_000]).unwrap();
        let watched = target.clone();
        let mut untouched = true;
        server
            .downloader()
            .download(&store, &spec, &CancellationToken::new(), |p| {
                if p.done < 30_000 {
                    untouched &= file_size(&watched) == Some(20_000);
                }
            })
            .await
            .unwrap();
        assert!(untouched, "the real-named file changed before our copy passed its check");
        // Ours downloaded from the start into its own part file, then replaced it
        assert_eq!(server.ranges(), vec![("ggml-x.bin".to_string(), None)]);
        assert_eq!(std::fs::read(&target).unwrap(), a);
    }

    #[tokio::test]
    async fn a_full_size_file_that_fails_its_check_is_set_aside_not_deleted() {
        let a = bytes(6_000, 12);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let server = TestServer::start(vec![("ggml-x.bin", a.clone())], Behaviour::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let mut wrong = a.clone();
        wrong[0] ^= 1;
        std::fs::write(store.path_of(&spec, &spec.files[0]), &wrong).unwrap();
        // While another copy of the app holds the model, this one does not start
        let held = store.lock(&spec).unwrap();
        let busy = server.downloader().download(&store, &spec, &CancellationToken::new(), |_| {}).await;
        assert!(
            matches!(&busy, Err(DownloadError::Failed(m)) if m.contains("another Chatterleaf window")),
            "{busy:?}"
        );
        assert!(server.ranges().is_empty());
        assert_eq!(std::fs::read(store.path_of(&spec, &spec.files[0])).unwrap(), wrong);
        drop(held);

        server
            .downloader()
            .download(&store, &spec, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(store.path_of(&spec, &spec.files[0])).unwrap(), a);
        // Set aside during the download, then cleared once the good copy was in place
        assert!(!store.set_aside_path(&spec, &spec.files[0]).exists());
    }

    #[tokio::test]
    async fn a_server_that_ignores_resuming_gives_the_whole_file_again() {
        let a = bytes(30_000, 6);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let server = TestServer::start(
            vec![("ggml-x.bin", a.clone())],
            Behaviour {
                ignore_range: true,
                ..Default::default()
            },
        )
        .await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        std::fs::write(store.part_path(&spec, &spec.files[0]), &a[..9_000]).unwrap();
        server
            .downloader()
            .download(&store, &spec, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(store.path_of(&spec, &spec.files[0])).unwrap(), a);
    }

    #[tokio::test]
    async fn a_dropped_connection_keeps_the_part_and_the_next_start_finishes() {
        let a = bytes(40_000, 7);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let server = TestServer::start(
            vec![("ggml-x.bin", a.clone())],
            Behaviour {
                drop_after: Some(15_360),
                ..Default::default()
            },
        )
        .await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let first = server.downloader().download(&store, &spec, &CancellationToken::new(), |_| {}).await;
        assert!(matches!(first, Err(DownloadError::Failed(_))), "{first:?}");
        assert_eq!(file_size(&store.part_path(&spec, &spec.files[0])), Some(15_360));
        assert_eq!(store.state(&spec), ModelState::Partial { bytes: 15_360 });

        server
            .downloader()
            .download(&store, &spec, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        assert_eq!(server.ranges()[1], ("ggml-x.bin".to_string(), Some("15360".to_string())));
        assert_eq!(std::fs::read(store.path_of(&spec, &spec.files[0])).unwrap(), a);
    }

    #[tokio::test]
    async fn cancelling_stops_at_once_keeps_the_part_and_resumes_later() {
        let a = bytes(200_000, 8);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let server = TestServer::start(
            vec![("ggml-x.bin", a.clone())],
            Behaviour {
                slow: Some(Duration::from_millis(2)),
                ..Default::default()
            },
        )
        .await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let cancel = CancellationToken::new();
        let stopper = cancel.clone();
        let result = server
            .downloader()
            .download(&store, &spec, &cancel, move |p| {
                if p.done > 20_000 {
                    stopper.cancel();
                }
            })
            .await;
        assert_eq!(result, Err(DownloadError::Cancelled));
        let kept = file_size(&store.part_path(&spec, &spec.files[0])).unwrap();
        assert!(kept > 20_000 && kept < 200_000, "{kept}");
        assert!(!store.path_of(&spec, &spec.files[0]).exists());

        server
            .downloader()
            .download(&store, &spec, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        assert_eq!(server.ranges().last().unwrap().1, Some(kept.to_string()));
        assert_eq!(std::fs::read(store.path_of(&spec, &spec.files[0])).unwrap(), a);
    }

    #[tokio::test]
    async fn a_file_that_fails_its_check_is_deleted_and_never_installed() {
        let a = bytes(10_000, 9);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let mut tampered = a.clone();
        tampered[5_000] ^= 0xff;
        let server = TestServer::start(vec![("ggml-x.bin", tampered)], Behaviour::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let result = server.downloader().download(&store, &spec, &CancellationToken::new(), |_| {}).await;
        assert!(
            matches!(&result, Err(DownloadError::Failed(m)) if m.contains("checksum")),
            "{result:?}"
        );
        assert_eq!(store.state(&spec), ModelState::Missing);
    }

    #[tokio::test]
    async fn a_missing_file_on_the_server_is_a_clear_failure() {
        let a = bytes(1_000, 10);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let server = TestServer::start(vec![], Behaviour::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let result = server.downloader().download(&store, &spec, &CancellationToken::new(), |_| {}).await;
        assert!(matches!(&result, Err(DownloadError::Failed(m)) if m.contains("404")), "{result:?}");
    }

    #[tokio::test]
    async fn a_model_set_aside_after_failing_its_check_downloads_again_cleanly() {
        let a = bytes(8_000, 11);
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", &a)]);
        let server = TestServer::start(vec![("ggml-x.bin", a.clone())], Behaviour::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        std::fs::write(store.set_aside_path(&spec, &spec.files[0]), b"an old copy that failed").unwrap();
        assert_eq!(store.state(&spec), ModelState::SetAside);
        server
            .downloader()
            .download(&store, &spec, &CancellationToken::new(), |_| {})
            .await
            .unwrap();
        assert_eq!(store.state(&spec), ModelState::Installed);
        assert!(!store.set_aside_path(&spec, &spec.files[0]).exists());
    }
}
