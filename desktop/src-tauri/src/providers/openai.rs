//! Services that speak the OpenAI chat format: `POST {base}/chat/completions` with
//! `"stream": true`, answered by server-sent events whose `choices[0].delta.content` carry the
//! text, ending with `data: [DONE]`. Models are listed by `GET {base}/models`. OpenAI, Groq,
//! OpenRouter, Gemini's compatible address, Ollama (at `/v1`) and LM Studio all work this way.

use std::sync::Arc;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{error_message, http_error, or_cancel, sse, AiError, Request, Timeouts};

/// Settings only a custom server takes; the services use their own defaults
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tuning {
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
}

pub struct OpenAiConnection {
    /// The provider's name for messages ("OpenAI", "Ollama")
    pub label: String,
    /// The address up to and including the version (`https://api.openai.com/v1`)
    pub base: String,
    pub key: Option<String>,
    pub model: String,
    pub tuning: Tuning,
    /// OpenAI's own service wants `max_completion_tokens`; the others take `max_tokens`
    pub completion_tokens_field: bool,
    pub chunk_tokens: usize,
    /// The longest answer to ask for (services refuse more than their models allow)
    pub answer_tokens: u32,
    pub timeouts: Timeouts,
    /// Held when the model is not on this computer (see `Leave`)
    pub leave: Option<Arc<super::Leave>>,
    client: reqwest::Client,
}

impl OpenAiConnection {
    pub fn new(label: &str, base: &str, key: Option<String>, model: &str, timeouts: Timeouts) -> Result<Self, AiError> {
        let client = super::client(&timeouts, base).map_err(|_| AiError::Unreachable(label.to_string()))?;
        Ok(OpenAiConnection {
            label: label.to_string(),
            base: base.trim().trim_end_matches('/').to_string(),
            key: key.filter(|k| !k.trim().is_empty()),
            model: model.trim().to_string(),
            tuning: Tuning::default(),
            completion_tokens_field: false,
            chunk_tokens: 6_000,
            answer_tokens: 4_096,
            timeouts,
            leave: None,
            client,
        })
    }

    fn authorised(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.key {
            Some(key) => builder.bearer_auth(key.trim()),
            None => builder,
        }
    }

    /// The request body: the system prompt, the work, streaming on
    pub fn body(&self, request: &Request) -> Value {
        let mut body = json!({
            "model": self.model,
            "stream": true,
            "messages": [
                { "role": "system", "content": request.system },
                { "role": "user", "content": request.user },
            ],
        });
        let max = self.tuning.max_tokens.unwrap_or(request.max_tokens);
        let field = if self.completion_tokens_field { "max_completion_tokens" } else { "max_tokens" };
        body[field] = json!(max);
        if let Some(t) = self.tuning.temperature {
            body["temperature"] = json!(t);
        }
        if let Some(p) = self.tuning.top_p {
            body["top_p"] = json!(p);
        }
        body
    }

    pub async fn complete(&self, request: &Request, cancel: &CancellationToken, on_text: &mut (dyn FnMut(&str) + Send)) -> Result<String, AiError> {
        if self.model.is_empty() {
            return Err(AiError::NoModel(self.label.clone()));
        }
        let url = format!("{}/chat/completions", self.base);
        // net: a summary or name the person asks for, sent to the provider they chose on the Models page
        let sent = self.authorised(self.client.post(&url)).json(&self.body(request)).send();
        let response = or_cancel(cancel, async { sent.await.map_err(|e| http_error(&self.label, &e)) }).await?;
        let status = response.status();
        if !status.is_success() {
            let body = or_cancel(cancel, async { Ok::<String, AiError>(super::body_text(response).await.unwrap_or_default()) }).await?;
            return Err(AiError::Refused {
                provider: self.label.clone(),
                status: status.as_u16(),
                message: error_message(&body),
            });
        }
        let mut answer = String::new();
        // How the answer ended: "stop" is whole; "length" ran out of room. No ending at all
        // means the stream broke off.
        let mut finish: Option<String> = None;
        let mut done = false;
        sse::read_events(response, &self.label, self.timeouts.idle, cancel, |event| {
            let data = event.data.trim();
            if data == "[DONE]" {
                done = true;
                return Ok(false);
            }
            let Ok(value) = serde_json::from_str::<Value>(data) else {
                return Ok(true); // a line this reader does not need
            };
            if value.get("error").is_some() {
                return Err(AiError::Refused {
                    provider: self.label.clone(),
                    status: 500,
                    message: error_message(data),
                });
            }
            if let Some(piece) = value.pointer("/choices/0/delta/content").and_then(Value::as_str) {
                if !piece.is_empty() {
                    answer.push_str(piece);
                    on_text(piece);
                }
            }
            if let Some(reason) = value.pointer("/choices/0/finish_reason").and_then(Value::as_str) {
                finish = Some(reason.to_string());
            }
            Ok(true)
        })
        .await?;
        // A cut-off answer must never be saved as the summary
        match finish.as_deref() {
            Some("length") => Err(AiError::Cut(self.label.clone())),
            Some(_) => Ok(answer),
            None if done => Ok(answer),
            None => Err(AiError::Cut(self.label.clone())),
        }
    }

    /// The models the service offers, sorted
    pub async fn models(&self, cancel: &CancellationToken) -> Result<Vec<String>, AiError> {
        let url = format!("{}/models", self.base);
        // net: listing models when the person opens a provider on the Models page
        let sent = self.authorised(self.client.get(&url)).send();
        let response = or_cancel(cancel, async { sent.await.map_err(|e| http_error(&self.label, &e)) }).await?;
        let status = response.status();
        let body = or_cancel(cancel, async { super::body_text(response).await.map_err(|e| http_error(&self.label, &e)) }).await?;
        if !status.is_success() {
            return Err(AiError::Refused {
                provider: self.label.clone(),
                status: status.as_u16(),
                message: error_message(&body),
            });
        }
        let value: Value = serde_json::from_str(&body).map_err(|_| AiError::Unreachable(self.label.clone()))?;
        let mut ids: Vec<String> = value
            .get("data")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| m.get("id").and_then(Value::as_str))
            // Gemini names its models "models/<name>" here, but wants the bare name back
            .map(|id| id.strip_prefix("models/").unwrap_or(id).to_string())
            .collect();
        ids.sort();
        ids.dedup();
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::mock_server::{MockServer, Reply};
    use std::time::Duration;

    fn request() -> Request {
        Request {
            system: "You summarise.".into(),
            user: "Sam: two benches.".into(),
            max_tokens: 500,
        }
    }

    fn connection(server: &MockServer, key: Option<&str>) -> OpenAiConnection {
        let timeouts = Timeouts {
            connect: Duration::from_secs(2),
            idle: Duration::from_millis(800),
        };
        OpenAiConnection::new("Test server", &format!("{}/v1/", server.address()), key.map(str::to_string), "garden-model", timeouts).unwrap()
    }

    fn piece(text: &str) -> String {
        format!("data: {}\n\n", json!({ "choices": [{ "delta": { "content": text } }] }))
    }

    #[tokio::test]
    async fn streams_the_answer_piece_by_piece() {
        let server = MockServer::start(vec![Reply::events(200, vec![
            ": keep-alive\n\n".into(),
            piece("Two "),
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n".into(),
            piece("benches."),
            "data: [DONE]\n\n".into(),
        ])])
        .await;
        let c = connection(&server, Some("test-key-not-real"));
        let mut seen = Vec::new();
        let answer = c.complete(&request(), &CancellationToken::new(), &mut |t| seen.push(t.to_string())).await.unwrap();
        assert_eq!(answer, "Two benches.");
        assert_eq!(seen, ["Two ", "benches."]);

        let sent = server.requests().await;
        assert_eq!(sent[0].path, "/v1/chat/completions");
        assert_eq!(sent[0].header("authorization").as_deref(), Some("Bearer test-key-not-real"));
        let body: Value = serde_json::from_str(&sent[0].body).unwrap();
        assert_eq!(body["model"], "garden-model");
        assert_eq!(body["stream"], true);
        assert_eq!(body["max_tokens"], 500);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "Sam: two benches.");
    }

    #[tokio::test]
    async fn an_answer_cut_off_for_length_is_a_failure_not_a_summary() {
        let server = MockServer::start(vec![Reply::events(200, vec![
            piece("## Summary\nTwo ben"),
            format!("data: {}\n\n", json!({ "choices": [{ "delta": {}, "finish_reason": "length" }] })),
            "data: [DONE]\n\n".into(),
        ])])
        .await;
        let err = connection(&server, None).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert_eq!(err, AiError::Cut("Test server".into()));
    }

    #[tokio::test]
    async fn a_stream_that_breaks_off_without_done_is_a_failure() {
        let server = MockServer::start(vec![Reply::events(200, vec![piece("## Summary\nTwo ben")])]).await;
        let err = connection(&server, None).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert_eq!(err, AiError::Cut("Test server".into()));
    }

    #[tokio::test]
    async fn a_finished_answer_counts_even_when_the_server_sends_no_done() {
        let server = MockServer::start(vec![Reply::events(200, vec![
            piece("Two benches."),
            format!("data: {}\n\n", json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }] })),
        ])])
        .await;
        let answer = connection(&server, None).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap();
        assert_eq!(answer, "Two benches.");
    }

    #[tokio::test]
    async fn a_redirect_to_another_address_is_never_followed() {
        let elsewhere = MockServer::start(vec![Reply::events(200, vec![piece("x"), "data: [DONE]\n\n".into()])]).await;
        let server = MockServer::start(vec![Reply::redirect(&format!("{}/v1/chat/completions", elsewhere.address()))]).await;
        let err = connection(&server, None).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert!(matches!(err, AiError::Refused { status: 307, .. }), "{err:?}");
        assert!(elsewhere.requests().await.is_empty(), "the transcript went on to another address");
    }

    #[tokio::test]
    async fn sends_no_key_when_none_is_saved_and_uses_the_tuning() {
        let server = MockServer::start(vec![Reply::events(200, vec![piece("ok"), "data: [DONE]\n\n".into()])]).await;
        let mut c = connection(&server, None);
        c.tuning = Tuning { max_tokens: Some(100), temperature: Some(0.2), top_p: Some(0.9) };
        c.completion_tokens_field = true;
        c.complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap();
        let sent = server.requests().await;
        assert_eq!(sent[0].header("authorization"), None);
        let body: Value = serde_json::from_str(&sent[0].body).unwrap();
        assert_eq!(body["max_completion_tokens"], 100);
        assert!(body.get("max_tokens").is_none());
        assert!((body["temperature"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    }

    #[tokio::test]
    async fn a_refusal_says_what_to_do_without_the_request() {
        let server = MockServer::start(vec![Reply::json(401, r#"{"error":{"message":"Incorrect API key provided"}}"#)]).await;
        let c = connection(&server, Some("wrong"));
        let err = c.complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert!(matches!(err, AiError::Refused { status: 401, .. }));
        let text = err.to_string();
        assert!(text.contains("did not accept the API key"), "{text}");
        assert!(!text.contains("wrong") && !text.contains("benches"), "{text}");
    }

    #[tokio::test]
    async fn an_error_inside_the_stream_fails_the_request() {
        let server = MockServer::start(vec![Reply::events(200, vec![piece("Two"), "data: {\"error\":{\"message\":\"overloaded\"}}\n\n".into()])]).await;
        let err = connection(&server, None).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert!(err.to_string().contains("overloaded"), "{err}");
    }

    #[tokio::test]
    async fn cancel_stops_a_stream_at_once() {
        let server = MockServer::start(vec![Reply::events(200, vec![piece("Two")]).then_wait(Duration::from_secs(30))]).await;
        let mut c = connection(&server, None);
        c.timeouts.idle = Duration::from_secs(60);
        let cancel = CancellationToken::new();
        let stopper = cancel.clone();
        let started = std::time::Instant::now();
        let mut first = false;
        let err = c
            .complete(&request(), &cancel, &mut |_| {
                first = true;
                stopper.cancel();
            })
            .await
            .unwrap_err();
        assert_eq!(err, AiError::Cancelled);
        assert!(first);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn silence_past_the_idle_time_is_a_timeout() {
        let server = MockServer::start(vec![Reply::events(200, vec![piece("Two")]).then_wait(Duration::from_secs(30))]).await;
        let err = connection(&server, None).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert_eq!(err, AiError::Timeout("Test server".into()));
    }

    #[tokio::test]
    async fn a_server_that_is_not_there_is_unreachable() {
        let c = OpenAiConnection::new("Ollama", "http://127.0.0.1:9", None, "m", Timeouts::default()).unwrap();
        let err = c.complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert_eq!(err, AiError::Unreachable("Ollama".into()));
    }

    #[tokio::test]
    async fn lists_models_sorted_without_gemini_prefixes() {
        let server = MockServer::start(vec![Reply::json(200, r#"{"data":[{"id":"models/zeta"},{"id":"alpha"},{"id":"alpha"}]}"#)]).await;
        let models = connection(&server, Some("k")).models(&CancellationToken::new()).await.unwrap();
        assert_eq!(models, ["alpha", "zeta"]);
        assert_eq!(server.requests().await[0].path, "/v1/models");
    }

    #[tokio::test]
    async fn no_model_chosen_is_said_plainly() {
        let c = OpenAiConnection::new("OpenAI", "http://127.0.0.1:9", None, " ", Timeouts::default()).unwrap();
        let err = c.complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert_eq!(err, AiError::NoModel("OpenAI".into()));
    }
}
