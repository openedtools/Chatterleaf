//! Claude, through Anthropic's Messages API: `POST {base}/v1/messages` with `"stream": true`.
//! The answer streams as server-sent events; text arrives in `content_block_delta` events whose
//! delta is a `text_delta`. Thinking blocks (on by default in current models) are skipped, and
//! errors can arrive inside the stream as an `error` event. Current models refuse `temperature`
//! and `top_p`, so none are sent. Facts from Anthropic's documentation, December 2026.

use std::sync::Arc;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{error_message, http_error, or_cancel, sse, AiError, Request, Timeouts};

/// The API version this code was written against
pub const API_VERSION: &str = "2026-10-21";
/// Used until the person picks another
pub const DEFAULT_MODEL: &str = "claude-sonnet-5-6";
/// Offered before the model list has been fetched, best value first
pub const KNOWN_MODELS: &[&str] = &["claude-sonnet-5-6", "claude-opus-5-6", "claude-haiku-5-5"];

const LABEL: &str = "Claude";

/// The longest answer asked for, thinking included (current models allow far more; streaming
/// keeps long answers safe from timeouts)
pub const ANSWER_TOKENS: u32 = 32_000;

/// Summaries and names are plain work: low effort keeps thinking short and the answer quick.
/// Thinking stays adaptive (Opus 5.5 and later, and Sonnet 5.6, refuse it switched off).
const EFFORT: &str = "low";

/// Models that take `output_config.effort` (Anthropic's effort page, December 2026). Others,
/// such as an older model typed by hand, get the request without it.
fn takes_effort(model: &str) -> bool {
    const FAMILIES: &[&str] = &[
        "claude-opus-5", "claude-sonnet-5", "claude-haiku-5", "claude-fable-", "claude-mythos-",
        "claude-opus-4-5", "claude-opus-4-6", "claude-opus-4-7", "claude-opus-4-8", "claude-sonnet-4-6",
    ];
    FAMILIES.iter().any(|f| model.starts_with(f))
}

pub struct ClaudeConnection {
    pub base: String,
    key: String,
    pub model: String,
    pub timeouts: Timeouts,
    /// See `Leave`
    pub leave: Option<Arc<super::Leave>>,
    client: reqwest::Client,
}

impl ClaudeConnection {
    pub fn new(base: &str, key: String, model: &str, timeouts: Timeouts) -> Result<Self, AiError> {
        if key.trim().is_empty() {
            return Err(AiError::NoKey(LABEL.into()));
        }
        let client = super::client(&timeouts, base).map_err(|_| AiError::Unreachable(LABEL.into()))?;
        let model = model.trim();
        Ok(ClaudeConnection {
            base: base.trim().trim_end_matches('/').to_string(),
            key: key.trim().to_string(),
            model: if model.is_empty() { DEFAULT_MODEL.to_string() } else { model.to_string() },
            timeouts,
            leave: None,
            client,
        })
    }

    fn signed(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        builder.header("x-api-key", &self.key).header("anthropic-version", API_VERSION)
    }

    pub fn body(&self, request: &Request) -> Value {
        let mut body = json!({
            "model": self.model,
            "max_tokens": request.max_tokens,
            "system": request.system,
            "messages": [{ "role": "user", "content": request.user }],
            "stream": true,
        });
        if takes_effort(&self.model) {
            body["output_config"] = json!({ "effort": EFFORT });
        }
        body
    }

    pub async fn complete(&self, request: &Request, cancel: &CancellationToken, on_text: &mut (dyn FnMut(&str) + Send)) -> Result<String, AiError> {
        let url = format!("{}/v1/messages", self.base);
        // net: a summary or name the person asks for, sent to Claude after they chose it and turned cloud on
        let sent = self.signed(self.client.post(&url)).json(&self.body(request)).send();
        let response = or_cancel(cancel, async { sent.await.map_err(|e| http_error(LABEL, &e)) }).await?;
        let status = response.status();
        if !status.is_success() {
            let body = or_cancel(cancel, async { Ok::<String, AiError>(super::body_text(response).await.unwrap_or_default()) }).await?;
            return Err(AiError::Refused {
                provider: LABEL.into(),
                status: status.as_u16(),
                message: error_message(&body),
            });
        }
        let mut answer = String::new();
        let mut stop_reason: Option<String> = None;
        let mut finished = false;
        sse::read_events(response, LABEL, self.timeouts.idle, cancel, |event| {
            let Ok(value) = serde_json::from_str::<Value>(&event.data) else {
                return Ok(true);
            };
            match value.get("type").and_then(Value::as_str).unwrap_or(event.name.as_str()) {
                "content_block_delta" => {
                    if value.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta") {
                        if let Some(piece) = value.pointer("/delta/text").and_then(Value::as_str) {
                            answer.push_str(piece);
                            on_text(piece);
                        }
                    }
                    Ok(true)
                }
                "message_delta" => {
                    if let Some(reason) = value.pointer("/delta/stop_reason").and_then(Value::as_str) {
                        stop_reason = Some(reason.to_string());
                    }
                    Ok(true)
                }
                "message_stop" => {
                    finished = true;
                    Ok(false)
                }
                "error" => {
                    let kind = value.pointer("/error/type").and_then(Value::as_str).unwrap_or_default();
                    let status = match kind {
                        "overloaded_error" => 529,
                        "rate_limit_error" => 429,
                        "authentication_error" => 401,
                        _ => 500,
                    };
                    Err(AiError::Refused { provider: LABEL.into(), status, message: error_message(&event.data) })
                }
                _ => Ok(true),
            }
        })
        .await?;
        // A cut-off answer must never be saved as the summary
        if !finished || stop_reason.as_deref() == Some("max_tokens") {
            return Err(AiError::Cut(LABEL.into()));
        }
        if answer.trim().is_empty() && stop_reason.as_deref() == Some("refusal") {
            return Err(AiError::Refused {
                provider: LABEL.into(),
                status: 200,
                message: "It declined to answer.".into(),
            });
        }
        Ok(answer)
    }

    /// The models this key can use, newest first as the API lists them
    pub async fn models(&self, cancel: &CancellationToken) -> Result<Vec<String>, AiError> {
        let url = format!("{}/v1/models?limit=100", self.base);
        // net: listing Claude's models when the person opens Claude on the Models page
        let sent = self.signed(self.client.get(&url)).send();
        let response = or_cancel(cancel, async { sent.await.map_err(|e| http_error(LABEL, &e)) }).await?;
        let status = response.status();
        let body = or_cancel(cancel, async { super::body_text(response).await.map_err(|e| http_error(LABEL, &e)) }).await?;
        if !status.is_success() {
            return Err(AiError::Refused { provider: LABEL.into(), status: status.as_u16(), message: error_message(&body) });
        }
        let value: Value = serde_json::from_str(&body).map_err(|_| AiError::Unreachable(LABEL.into()))?;
        Ok(value
            .get("data")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::mock_server::{MockServer, Reply};
    use std::time::Duration;

    fn request() -> Request {
        Request { system: "You summarise.".into(), user: "Priya: a tap by the pond.".into(), max_tokens: 4000 }
    }

    fn connection(server: &MockServer) -> ClaudeConnection {
        let timeouts = Timeouts { connect: Duration::from_secs(2), idle: Duration::from_millis(800) };
        ClaudeConnection::new(server.address(), "test-key-not-real".into(), "", timeouts).unwrap()
    }

    fn event(name: &str, data: Value) -> String {
        format!("event: {name}\ndata: {data}\n\n")
    }

    #[tokio::test]
    async fn streams_text_and_skips_thinking() {
        let server = MockServer::start(vec![Reply::events(200, vec![
            event("message_start", json!({"type":"message_start","message":{"id":"m","content":[]}})),
            event("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}})),
            event("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":""}})),
            event("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"x"}})),
            event("ping", json!({"type":"ping"})),
            event("content_block_delta", json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"A tap "}})),
            event("content_block_delta", json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"by the pond."}})),
            event("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":9}})),
            event("message_stop", json!({"type":"message_stop"})),
        ])])
        .await;
        let mut seen = String::new();
        let answer = connection(&server).complete(&request(), &CancellationToken::new(), &mut |t| seen.push_str(t)).await.unwrap();
        assert_eq!(answer, "A tap by the pond.");
        assert_eq!(seen, answer);

        let sent = &server.requests().await[0];
        assert_eq!(sent.path, "/v1/messages");
        assert_eq!(sent.header("x-api-key").as_deref(), Some("test-key-not-real"));
        assert_eq!(sent.header("anthropic-version").as_deref(), Some(API_VERSION));
        let body: Value = serde_json::from_str(&sent.body).unwrap();
        assert_eq!(body["model"], DEFAULT_MODEL);
        assert_eq!(body["system"], "You summarise.");
        assert_eq!(body["max_tokens"], 4000);
        assert!(body.get("temperature").is_none() && body.get("top_p").is_none());
    }

    fn text(t: &str) -> String {
        event("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":t}}))
    }

    #[tokio::test]
    async fn an_answer_cut_off_at_max_tokens_is_a_failure_not_a_summary() {
        let server = MockServer::start(vec![Reply::events(200, vec![
            text("## Summary\nTwo ben"),
            event("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"}})),
            event("message_stop", json!({"type":"message_stop"})),
        ])])
        .await;
        let err = connection(&server).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert_eq!(err, AiError::Cut("Claude".into()));
        assert!(err.to_string().contains("earlier one was kept"));
    }

    #[tokio::test]
    async fn a_stream_that_breaks_off_before_message_stop_is_a_failure() {
        let server = MockServer::start(vec![Reply::events(200, vec![text("## Summary\nTwo ben")])]).await;
        let err = connection(&server).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert_eq!(err, AiError::Cut("Claude".into()));
    }

    #[test]
    fn current_models_are_asked_for_low_effort_and_older_ones_are_not() {
        let mut c = ClaudeConnection::new("http://127.0.0.1:9", "test-key-not-real".into(), "", Timeouts::default()).unwrap();
        for model in KNOWN_MODELS {
            c.model = model.to_string();
            let body = c.body(&request());
            assert_eq!(body["output_config"]["effort"], "low", "{model}");
            assert!(body.get("thinking").is_none(), "{model}: thinking stays adaptive");
        }
        c.model = "claude-3-5-haiku-20241022".into();
        assert!(c.body(&request()).get("output_config").is_none());
    }

    #[tokio::test]
    async fn a_redirect_is_never_followed() {
        let elsewhere = MockServer::start(vec![Reply::events(200, vec![text("x"), event("message_stop", json!({"type":"message_stop"}))])]).await;
        let server = MockServer::start(vec![Reply::redirect(&format!("{}/v1/messages", elsewhere.address()))]).await;
        let err = connection(&server).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert!(matches!(err, AiError::Refused { status: 307, .. }), "{err:?}");
        assert!(elsewhere.requests().await.is_empty(), "the transcript went on to another address");
    }

    #[tokio::test]
    async fn an_error_event_in_the_stream_is_reported() {
        let server = MockServer::start(vec![Reply::events(200, vec![event(
            "error",
            json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}),
        )])])
        .await;
        let err = connection(&server).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert!(matches!(err, AiError::Refused { status: 529, .. }), "{err:?}");
        assert!(err.to_string().contains("Overloaded"));
    }

    #[tokio::test]
    async fn a_bad_key_is_named_as_the_problem() {
        let server = MockServer::start(vec![Reply::json(401, r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#)]).await;
        let err = connection(&server).complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert!(err.to_string().contains("did not accept the API key"));
    }

    #[test]
    fn no_key_is_refused_before_anything_is_sent() {
        let err = ClaudeConnection::new("http://127.0.0.1:9", " ".into(), "", Timeouts::default()).err().unwrap();
        assert_eq!(err, AiError::NoKey("Claude".into()));
    }

    #[tokio::test]
    async fn cancel_stops_the_stream() {
        let server = MockServer::start(vec![Reply::events(200, vec![event(
            "content_block_delta",
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"A"}}),
        )])
        .then_wait(Duration::from_secs(30))])
        .await;
        let mut c = connection(&server);
        c.timeouts.idle = Duration::from_secs(60);
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let err = c.complete(&request(), &cancel, &mut |_| stop.cancel()).await.unwrap_err();
        assert_eq!(err, AiError::Cancelled);
    }

    #[tokio::test]
    async fn lists_models() {
        let server = MockServer::start(vec![Reply::json(200, r#"{"data":[{"id":"claude-sonnet-5-5"},{"id":"claude-haiku-5-5"}],"has_more":false}"#)]).await;
        let models = connection(&server).models(&CancellationToken::new()).await.unwrap();
        assert_eq!(models, ["claude-sonnet-5-5", "claude-haiku-5-5"]);
        assert_eq!(server.requests().await[0].path, "/v1/models?limit=100");
    }
}
