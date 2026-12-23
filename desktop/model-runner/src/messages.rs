//! What the app and this program say to each other

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Generate(Job),
    Ping,
    Shutdown,
}

/// One answer to write. The prompt is already in the model's own chat format.
#[derive(Debug, Deserialize)]
pub struct Job {
    pub model_path: PathBuf,
    pub prompt: String,
    /// The longest answer, in tokens
    pub max_tokens: usize,
    /// Room for the prompt and the answer together, in tokens
    pub context_size: u32,
    #[serde(default)]
    pub stop_tokens: Vec<String>,
    #[serde(flatten)]
    pub taste: Taste,
}

/// How the next word is picked. What is left out changes nothing about the model's own odds.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Taste {
    /// 0 always takes the likeliest word
    pub temperature: f32,
    pub top_k: i32,
    pub top_p: f32,
    pub repeat_penalty: f32,
    pub frequency_penalty: f32,
    pub presence_penalty: f32,
    /// How many of the last words the three penalties look back on; 0 turns them off
    pub penalty_last_n: i32,
}

impl Default for Taste {
    fn default() -> Taste {
        Taste { temperature: 0.0, top_k: 0, top_p: 1.0, repeat_penalty: 1.0, frequency_penalty: 0.0, presence_penalty: 0.0, penalty_last_n: 0 }
    }
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Answer {
    Response { text: String, error: Option<String> },
    Pong,
    Goodbye,
    Error { message: String },
}

impl From<Result<String, String>> for Answer {
    fn from(result: Result<String, String>) -> Answer {
        match result {
            Ok(text) => Answer::Response { text, error: None },
            Err(error) => Answer::Response { text: String::new(), error: Some(error) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_line_the_app_sends() {
        let line = r#"{"type":"generate","prompt":"Lou: seeds","model_path":"models/a.gguf","max_tokens":300,"context_size":4096,"temperature":0.5,"top_k":20,"top_p":0.8,"presence_penalty":0.3,"frequency_penalty":0.0,"repeat_penalty":1.05,"penalty_last_n":256,"stop_tokens":["<|im_end|>"]}"#;
        let Message::Generate(job) = serde_json::from_str(line).unwrap() else { panic!() };
        assert_eq!((job.max_tokens, job.context_size, job.stop_tokens.len()), (300, 4096, 1));
        assert_eq!(job.taste, Taste { temperature: 0.5, top_k: 20, top_p: 0.8, repeat_penalty: 1.05, frequency_penalty: 0.0, presence_penalty: 0.3, penalty_last_n: 256 });
        assert!(matches!(serde_json::from_str(r#"{"type":"ping"}"#), Ok(Message::Ping)));
        assert!(matches!(serde_json::from_str(r#"{"type":"shutdown"}"#), Ok(Message::Shutdown)));
    }

    #[test]
    fn answers_in_the_words_the_app_reads() {
        let said = |a: Answer| serde_json::to_string(&a).unwrap();
        assert_eq!(said(Ok("Seeds swap in May.".to_string()).into()), r#"{"type":"response","text":"Seeds swap in May.","error":null}"#);
        assert_eq!(said(Err("no".to_string()).into()), r#"{"type":"response","text":"","error":"no"}"#);
        assert_eq!(said(Answer::Pong), r#"{"type":"pong"}"#);
        assert_eq!(said(Answer::Goodbye), r#"{"type":"goodbye"}"#);
    }
}
