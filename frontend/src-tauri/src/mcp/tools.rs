//! The connector's four read-only tools (spec F-MCP-1).

use serde_json::Value;
use sqlx::SqlitePool;

pub const INSTRUCTIONS: &str = "";

pub fn definitions() -> Value {
    todo!("tool definitions")
}

/// Runs a tool. None when there is no tool by that name; Err is a tool error shown to the model.
pub async fn call(_name: &str, _arguments: &Value, _library: Option<&SqlitePool>) -> Option<Result<String, String>> {
    todo!("tool calls")
}
