//! The Model Context Protocol, the small part of it the connector needs: one JSON-RPC message per
//! line on standard input, one answer per line on standard output (spec F-MCP-1, F-MCP-3).
//!
//! Written directly over `serde_json` rather than with an SDK: the connector only answers
//! `initialize`, `ping`, `tools/list` and `tools/call`, and no new dependency is needed.

use serde_json::{json, Value};
use sqlx::SqlitePool;

use super::tools;

/// Protocol versions this connector speaks, newest first. A client asking for one of them gets
/// it back; any other gets the newest.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// Answers one line of input. None when the line needs no answer (a notification or a blank).
pub async fn handle_line(line: &str, library: Option<&SqlitePool>) -> Option<String> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let answer = match serde_json::from_str::<Value>(line) {
        Ok(message) => handle(message, library).await?,
        Err(_) => error(Value::Null, PARSE_ERROR, "Could not read that message as JSON."),
    };
    // serde_json writes one line with no raw line breaks, as the transport needs
    Some(answer.to_string())
}

/// Answers one message. None for notifications, which get no answer.
pub async fn handle(message: Value, library: Option<&SqlitePool>) -> Option<Value> {
    let Some(object) = message.as_object() else {
        return Some(error(Value::Null, INVALID_REQUEST, "A message must be a JSON object."));
    };
    let id = object.get("id").cloned();
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        // A response from the client is never answered (JSON-RPC); anything else without a method is an error
        if object.contains_key("result") || object.contains_key("error") {
            return None;
        }
        return id.map(|id| error(id, INVALID_REQUEST, "The message has no method."));
    };
    // Notifications (no id) never get an answer, whatever they are
    let id = id?;
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => ok(id, initialize(&params)),
        "ping" => ok(id, json!({})),
        "tools/list" => ok(id, json!({ "tools": tools::definitions() })),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error(id, INVALID_PARAMS, "tools/call needs a tool name."));
            };
            let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match tools::call(name, &arguments, library).await {
                Some(Ok(text)) => ok(id, json!({ "content": [{ "type": "text", "text": text }], "isError": false })),
                Some(Err(message)) => ok(id, json!({ "content": [{ "type": "text", "text": message }], "isError": true })),
                None => error(id, INVALID_PARAMS, &format!("There is no tool called {name}.")),
            }
        }
        _ => error(id, METHOD_NOT_FOUND, "This connector does not offer that method."),
    })
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = asked.filter(|v| PROTOCOL_VERSIONS.contains(v)).unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "quire",
            "title": format!("{} meetings", crate::brand_generated::NAME),
            "version": env!("CARGO_PKG_VERSION"),
        },
        "instructions": tools::INSTRUCTIONS,
    })
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::test_library;

    async fn ask(pool: Option<&SqlitePool>, method: &str, params: Value) -> Value {
        handle(json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }), pool).await.expect("an answer")
    }

    async fn call(pool: Option<&SqlitePool>, name: &str, arguments: Value) -> (bool, String) {
        let answer = ask(pool, "tools/call", json!({ "name": name, "arguments": arguments })).await;
        let result = &answer["result"];
        assert!(result.is_object(), "a tool result, not a protocol error: {answer}");
        (result["isError"].as_bool().unwrap(), result["content"][0]["text"].as_str().unwrap().to_string())
    }

    #[tokio::test]
    async fn initialize_names_the_server_and_offers_tools() {
        let answer = ask(None, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {} })).await;
        assert_eq!(answer["id"], 7);
        assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(answer["result"]["serverInfo"]["name"], "quire");
        assert!(answer["result"]["capabilities"]["tools"].is_object());
        let unknown = ask(None, "initialize", json!({ "protocolVersion": "1999-01-01" })).await;
        assert_eq!(unknown["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[tokio::test]
    async fn notifications_and_blank_lines_get_no_answer() {
        assert!(handle(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), None).await.is_none());
        assert!(handle_line("   ", None).await.is_none());
    }

    #[tokio::test]
    async fn bad_input_gets_an_error_never_a_crash() {
        let parse: Value = serde_json::from_str(&handle_line("{not json", None).await.unwrap()).unwrap();
        assert_eq!(parse["error"]["code"], PARSE_ERROR);
        let unknown = ask(None, "resources/list", json!({})).await;
        assert_eq!(unknown["error"]["code"], METHOD_NOT_FOUND);
        let no_tool = ask(None, "tools/call", json!({ "name": "delete_everything" })).await;
        assert_eq!(no_tool["error"]["code"], INVALID_PARAMS);
        let array = handle(json!([1, 2]), None).await.unwrap();
        assert_eq!(array["error"]["code"], INVALID_REQUEST);
    }

    #[tokio::test]
    async fn answers_are_single_lines() {
        let pool = test_library::memory().await;
        let line = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_meeting","arguments":{"id":"m-seeds"}}}"#;
        let answer = handle_line(line, Some(&pool)).await.unwrap();
        assert!(!answer.contains('\n') && !answer.contains('\r'));
    }

    #[tokio::test]
    async fn four_tools_all_marked_read_only() {
        let answer = ask(None, "tools/list", json!({})).await;
        let tools = answer["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["list_folders", "recent_meetings", "search_meetings", "get_meeting"]);
        for tool in tools {
            assert_eq!(tool["annotations"]["readOnlyHint"], true, "{}", tool["name"]);
            assert_eq!(tool["inputSchema"]["type"], "object");
            assert!(tool["description"].as_str().unwrap().len() > 20);
        }
    }

    #[tokio::test]
    async fn without_a_library_every_tool_says_so() {
        for name in ["list_folders", "recent_meetings", "get_meeting", "search_meetings"] {
            let (is_error, text) = call(None, name, json!({ "id": "x", "query": "x" })).await;
            assert!(is_error, "{name}");
            assert!(text.contains("No Chatterleaf library"), "{name}: {text}");
        }
    }

    #[tokio::test]
    async fn folders_are_counted_without_meetings_being_deleted() {
        let pool = test_library::memory().await;
        let (is_error, text) = call(Some(&pool), "list_folders", json!({})).await;
        assert!(!is_error);
        assert!(text.contains("Garden club (2 meetings)"), "{text}");
        assert!(text.contains("Band practice (1 meeting)"), "{text}");
        assert!(text.contains("Unfiled (1 meeting)"), "{text}");
    }

    #[tokio::test]
    async fn recent_meetings_are_newest_first_and_skip_deleted_ones() {
        let pool = test_library::memory().await;
        let (_, text) = call(Some(&pool), "recent_meetings", json!({ "limit": 3 })).await;
        let order: Vec<usize> = ["m-loose", "m-compost", "m-setlist"].iter().map(|id| text.find(id).expect(id)).collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{text}");
        assert!(!text.contains("m-seeds"), "limit respected: {text}");
        assert!(!text.contains("m-gone"), "{text}");
        let (_, garden) = call(Some(&pool), "recent_meetings", json!({ "folder": "garden CLUB" })).await;
        assert!(garden.contains("m-seeds") && garden.contains("m-compost") && !garden.contains("m-setlist"), "{garden}");
    }

    #[tokio::test]
    async fn search_looks_everywhere_ignores_case_and_needs_every_word() {
        let pool = test_library::memory().await;
        let (_, tomato) = call(Some(&pool), "search_meetings", json!({ "query": "TOMATO" })).await;
        assert!(tomato.contains("m-seeds") && tomato.contains("m-setlist"), "{tomato}");
        assert!(!tomato.contains("m-gone"), "deleted meetings never appear: {tomato}");
        let (_, both) = call(Some(&pool), "search_meetings", json!({ "query": "tomato labels" })).await;
        assert!(both.contains("m-seeds") && !both.contains("m-setlist"), "{both}");
        let (_, summary) = call(Some(&pool), "search_meetings", json!({ "query": "rotate" })).await;
        assert!(summary.contains("m-compost"), "summaries are searched: {summary}");
        let (_, notes) = call(Some(&pool), "search_meetings", json!({ "query": "capo" })).await;
        assert!(notes.contains("m-setlist"), "notes are searched: {notes}");
        let (_, title) = call(Some(&pool), "search_meetings", json!({ "query": "rota" })).await;
        assert!(title.contains("m-compost"), "titles are searched: {title}");
        let (_, percent) = call(Some(&pool), "search_meetings", json!({ "query": "100%" })).await;
        assert!(percent.contains("m-loose") && !percent.contains("m-seeds"), "% is a plain character: {percent}");
        let (_, none) = call(Some(&pool), "search_meetings", json!({ "query": "zucchini" })).await;
        assert!(none.contains("No meetings match"), "{none}");
    }

    #[tokio::test]
    async fn search_without_words_is_a_tool_error() {
        let pool = test_library::memory().await;
        let (is_error, _) = call(Some(&pool), "search_meetings", json!({ "query": "   " })).await;
        assert!(is_error);
        let (is_error, _) = call(Some(&pool), "search_meetings", json!({})).await;
        assert!(is_error);
    }

    #[tokio::test]
    async fn a_meeting_comes_back_as_the_export_markdown() {
        let pool = test_library::memory().await;
        let (is_error, text) = call(Some(&pool), "get_meeting", json!({ "id": "m-compost" })).await;
        assert!(!is_error, "{text}");
        let expected = crate::markdown_export::render::render(
            &crate::markdown_export::store::load_meeting(&pool, "m-compost").await.unwrap().unwrap(),
        );
        assert!(text.contains(&expected), "{text}");
        assert!(text.contains("## Summary") && text.contains("## Transcript"), "{text}");
        assert!(text.contains("Folder: Garden club"), "{text}");
        let (_, short) = call(Some(&pool), "get_meeting", json!({ "id": "m-compost", "include_transcript": false })).await;
        assert!(short.contains("## Summary") && !short.contains("## Transcript"), "{short}");
    }

    #[tokio::test]
    async fn unknown_and_deleted_meetings_are_tool_errors() {
        let pool = test_library::memory().await;
        for id in ["m-nope", "m-gone"] {
            let (is_error, text) = call(Some(&pool), "get_meeting", json!({ "id": id })).await;
            assert!(is_error, "{id}");
            assert!(!text.contains("blight"), "{text}");
        }
        let (is_error, _) = call(Some(&pool), "get_meeting", json!({})).await;
        assert!(is_error);
    }

    #[tokio::test]
    async fn responses_from_the_client_get_no_answer() {
        assert_eq!(handle_line(r#"{"jsonrpc":"2.0","id":7,"result":{}}"#, None).await, None);
        assert_eq!(handle_line(r#"{"jsonrpc":"2.0","id":8,"error":{"code":1,"message":"x"}}"#, None).await, None);
    }

}
