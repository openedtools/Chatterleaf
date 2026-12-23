//! Ollama's own commands beside the chat (which goes through `openai`): what is downloaded and
//! how large, getting a model (`POST /api/pull`, answered by one JSON line per step) and deleting
//! one (`DELETE /api/delete`). The address is the person's; one on another computer needs cloud
//! services allowed, checked before any of these is called.
//!
//! An Ollama on this computer can also pass a request on to Ollama's own servers. Two things say
//! so (read in Ollama's documentation and source, December 2026): the model's name, whose tag is
//! `cloud` or ends in `-cloud` (docs.ollama.com/cloud/models, `internal/modelref/modelref.go`), and
//! `remote_host` with `remote_model` in what `/api/tags` and `/api/show` answer (`api/types.go`),
//! which also covers a model made from a cloud one under another name.

use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{client, error_message, http_error, or_cancel, AiError, Timeouts};

const LABEL: &str = "Ollama";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Local {
    pub name: String,
    /// Bytes on disk
    pub size: u64,
    /// Ollama runs it on its own servers, not on this computer
    pub elsewhere: bool,
}

/// True when Ollama would run this model somewhere else: by its name, or by what Ollama says about
/// it (`facts`, one model of `/api/tags` or the answer of `/api/show`). Only on evidence: a model
/// nothing is known about counts as being here, so ordinary models go on working offline.
pub fn runs_elsewhere(name: &str, facts: Option<&Value>) -> bool {
    let tag = name.trim().rsplit_once(':').map(|(_, tag)| tag.trim().to_ascii_lowercase());
    let named = tag.is_some_and(|t| t == "cloud" || (!t.contains('/') && t.ends_with("-cloud")));
    let said = |key: &str| facts.and_then(|f| f[key].as_str()).is_some_and(|v| !v.trim().is_empty());
    named || said("remote_host") || said("remote_model")
}

pub struct Ollama {
    base: String,
    key: Option<String>,
    client: reqwest::Client,
    timeouts: Timeouts,
}

/// Ollama's own address, from one that may end in `/v1`
pub fn native_base(address: &str) -> String {
    let trimmed = address.trim().trim_end_matches('/');
    trimmed.strip_suffix("/v1").unwrap_or(trimmed).to_string()
}

impl Ollama {
    pub fn new(address: &str, key: Option<String>, timeouts: Timeouts) -> Result<Ollama, AiError> {
        Ok(Ollama {
            base: native_base(address),
            key: key.filter(|k| !k.trim().is_empty()),
            client: client(&timeouts, address).map_err(|_| AiError::Unreachable(LABEL.into()))?,
            timeouts,
        })
    }

    fn with_key(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.key {
            Some(key) => request.bearer_auth(key.trim()),
            None => request,
        }
    }

    async fn refused(response: reqwest::Response) -> AiError {
        let status = response.status().as_u16();
        AiError::Refused {
            provider: LABEL.into(),
            status,
            message: error_message(&super::body_text(response).await.unwrap_or_default()),
        }
    }

    /// The models on that Ollama, by name
    pub async fn list(&self) -> Result<Vec<Local>, AiError> {
        // net: listing the person's Ollama models when they open Ollama in Settings
        let response = self
            .with_key(self.client.get(format!("{}/api/tags", self.base)))
            .send()
            .await
            .map_err(|e| http_error(LABEL, &e))?;
        if !response.status().is_success() {
            return Err(Self::refused(response).await);
        }
        let body = super::body_text(response).await.map_err(|e| http_error(LABEL, &e))?;
        let value: Value = serde_json::from_str(&body).map_err(|_| AiError::Unreachable(LABEL.into()))?;
        let mut models: Vec<Local> = value["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                Some(Local {
                    name: m["name"].as_str()?.to_string(),
                    size: m["size"].as_u64().unwrap_or(0),
                    elsewhere: runs_elsewhere(m["name"].as_str()?, Some(m)),
                })
            })
            .collect();
        models.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(models)
    }

    /// Whether Ollama runs this model on its own servers. Asks Ollama (the model's name is all that
    /// is sent) only when the name does not tell; no answer within `wait` is no evidence.
    pub async fn elsewhere(&self, name: &str, wait: std::time::Duration) -> bool {
        if runs_elsewhere(name, None) {
            return true;
        }
        let asked = async {
            // net: asks the Ollama on this computer what a model is, before it is used or shown in Settings
            let response = self
                .with_key(self.client.post(format!("{}/api/show", self.base)))
                .json(&json!({ "model": name.trim() }))
                .send()
                .await
                .ok()?;
            let body = super::body_text(response).await.ok()?;
            serde_json::from_str::<Value>(&body).ok()
        };
        let facts = tokio::time::timeout(wait, asked).await.ok().flatten();
        runs_elsewhere(name, facts.as_ref())
    }

    /// Downloads a model into Ollama. `progress` hears bytes done and in all, of the part being
    /// fetched. Ollama keeps what arrived when stopped, so pulling again goes on from there.
    pub async fn pull(&self, name: &str, cancel: &CancellationToken, progress: &mut (dyn FnMut(u64, u64) + Send)) -> Result<(), AiError> {
        let body = json!({ "model": name, "stream": true });
        // net: a model the person asks their Ollama to download, by the name they typed
        let sent = self
            .with_key(self.client.post(format!("{}/api/pull", self.base)))
            .json(&body)
            .send();
        let response = or_cancel(cancel, async { sent.await.map_err(|e| http_error(LABEL, &e)) }).await?;
        if !response.status().is_success() {
            return Err(Self::refused(response).await);
        }
        let mut stream = response.bytes_stream();
        let mut waiting: Vec<u8> = Vec::new();
        let mut done = false;
        loop {
            let next = or_cancel(cancel, async {
                tokio::time::timeout(self.timeouts.idle, stream.next())
                    .await
                    .map_err(|_| AiError::Timeout(LABEL.into()))
            })
            .await?;
            let ended = next.is_none();
            match next {
                // One step is one short line
                Some(Ok(_)) if waiting.len() > 1024 * 1024 => return Err(AiError::Unreachable(LABEL.into())),
                Some(Ok(bytes)) => waiting.extend_from_slice(&bytes),
                Some(Err(e)) => return Err(http_error(LABEL, &e)),
                // The last line may come without its line break
                None => waiting.push(b'\n'),
            }
            while let Some(at) = waiting.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = waiting.drain(..=at).collect();
                let Ok(step) = serde_json::from_slice::<Value>(&line) else {
                    continue;
                };
                if step.get("error").is_some() {
                    return Err(AiError::Other(
                        format!("Ollama could not get that model. {}", error_message(&step.to_string()))
                            .trim()
                            .to_string(),
                    ));
                }
                if let (Some(have), Some(total)) = (step["completed"].as_u64(), step["total"].as_u64()) {
                    progress(have, total);
                }
                done |= step["status"].as_str() == Some("success");
            }
            if ended {
                break;
            }
        }
        if done {
            Ok(())
        } else {
            Err(AiError::Other(
                "Ollama stopped before the model was downloaded. Try again; it goes on from where it was.".into(),
            ))
        }
    }

    pub async fn delete(&self, name: &str) -> Result<(), AiError> {
        // net: a model the person asks their Ollama to delete
        let response = self
            .with_key(self.client.delete(format!("{}/api/delete", self.base)))
            .json(&json!({ "model": name }))
            .send()
            .await
            .map_err(|e| http_error(LABEL, &e))?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(Self::refused(response).await)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::mock_server::{MockServer, Reply};
    use std::time::Duration;

    async fn ollama(reply: Reply) -> (MockServer, Ollama) {
        let server = MockServer::start(vec![reply]).await;
        let timeouts = Timeouts {
            connect: Duration::from_secs(2),
            idle: Duration::from_millis(800),
        };
        let ollama = Ollama::new(&format!("{}/v1/", server.address()), None, timeouts).unwrap();
        (server, ollama)
    }

    #[tokio::test]
    async fn lists_models_with_their_sizes() {
        let (server, ollama) = ollama(Reply::json(
            200,
            r#"{"models":[{"name":"qwen2.5:latest","size":4700},{"name":"llama3.2:latest","size":2000}]}"#,
        ))
        .await;
        let names: Vec<_> = ollama.list().await.unwrap().into_iter().map(|m| (m.name, m.size)).collect();
        assert_eq!(names, [("llama3.2:latest".to_string(), 2000), ("qwen2.5:latest".to_string(), 4700)]);
        assert_eq!(server.requests().await[0].path, "/api/tags");
    }

    #[tokio::test]
    async fn the_list_says_which_models_run_in_ollama_s_cloud() {
        let (_server, ollama) = ollama(Reply::json(
            200,
            r#"{"models":[{"name":"a:cloud","size":300},{"name":"b:20b-cloud","size":300},
                {"name":"c:latest","size":300,"remote_host":"https://ollama.com:443","remote_model":"b:20b"},
                {"name":"d:latest","size":2000}]}"#,
        ))
        .await;
        let list = serde_json::to_value(ollama.list().await.unwrap()).unwrap();
        let elsewhere: Vec<_> = list.as_array().unwrap().iter().map(|m| m["elsewhere"].as_bool()).collect();
        assert_eq!(elsewhere, [Some(true), Some(true), Some(true), Some(false)]);
    }

    #[tokio::test]
    async fn pulls_with_progress_even_when_lines_arrive_in_pieces() {
        let (server, ollama) = ollama(Reply::events(
            200,
            vec![
                "{\"status\":\"pulling manifest\"}\n{\"status\":\"pulling\",\"comple".into(),
                "ted\":50,\"total\":200}\n{\"completed\":200,\"total\":200}\n".into(),
                "{\"status\":\"success\"}".into(),
            ],
        ))
        .await;
        let mut seen = Vec::new();
        ollama
            .pull("garden:1b", &CancellationToken::new(), &mut |a, b| seen.push((a, b)))
            .await
            .unwrap();
        assert_eq!(seen, [(50, 200), (200, 200)]);
        let sent = &server.requests().await[0];
        assert_eq!((sent.method.as_str(), sent.path.as_str()), ("POST", "/api/pull"));
        assert!(sent.body.contains("garden:1b"));
    }

    #[tokio::test]
    async fn a_pull_that_fails_breaks_off_or_is_stopped_says_so() {
        let (_s, o) = ollama(Reply::events(
            200,
            vec!["{\"error\":\"pull model manifest: file does not exist\"}\n".into()],
        ))
        .await;
        let e = o.pull("no-such", &CancellationToken::new(), &mut |_, _| {}).await.unwrap_err();
        assert!(e.to_string().contains("could not get that model"), "{e}");
        let (_s, o) = ollama(Reply::events(200, vec!["{\"completed\":1,\"total\":2}\n".into()])).await;
        let e = o.pull("garden:1b", &CancellationToken::new(), &mut |_, _| {}).await.unwrap_err();
        assert!(e.to_string().contains("stopped before"), "{e}");
        let (_s, o) = ollama(Reply::events(200, vec!["{\"completed\":1,\"total\":2}\n".into()]).then_wait(Duration::from_secs(20))).await;
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let e = o.pull("garden:1b", &cancel, &mut |_, _| stop.cancel()).await.unwrap_err();
        assert_eq!(e, AiError::Cancelled);
    }

    #[tokio::test]
    async fn deletes_by_name() {
        let (server, ollama) = ollama(Reply::json(200, "")).await;
        ollama.delete("garden:1b").await.unwrap();
        let sent = &server.requests().await[0];
        assert_eq!((sent.method.as_str(), sent.path.as_str()), ("DELETE", "/api/delete"));
        assert!(sent.body.contains("garden:1b"));
        let (_s, o) = self::ollama(Reply::json(404, r#"{"error":"model not found"}"#)).await;
        assert!(o.delete("garden:1b").await.is_err());
    }
}
