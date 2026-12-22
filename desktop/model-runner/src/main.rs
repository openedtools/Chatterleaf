//! The program that runs Chatterleaf's built-in summary models. It is separate from the app so a
//! model's memory goes back to the computer when the program leaves, and so an answer can be
//! stopped by ending it.
//!
//! The app writes one JSON message per line and reads one per line back (the app's side is
//! `providers/builtin.rs`):
//!
//! * `generate` answers `response`, with the text or the error;
//! * `ping` answers `pong`;
//! * `shutdown` answers `goodbye`, and the program leaves. It says the same by itself after
//!   `LLAMA_IDLE_TIMEOUT` seconds with nothing to do, and leaves in silence when the app is gone.
//!
//! Nothing it is sent is written anywhere, and errors never name a file.

mod engine;
mod messages;

use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use messages::{Answer, Message};

const IDLE: Duration = Duration::from_secs(300);

fn main() {
    let idle = std::env::var("LLAMA_IDLE_TIMEOUT").ok().and_then(|s| s.parse().ok()).map_or(IDLE, Duration::from_secs);
    // Reading has a thread of its own, so a closed input (the app quit or crashed) is noticed even
    // in the middle of an answer
    let app_gone = Arc::new(AtomicBool::new(false));
    let (sender, lines) = mpsc::channel();
    let gone = app_gone.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
        gone.store(true, Ordering::Relaxed);
    });

    let mut engine = None;
    loop {
        let answer = match lines.recv_timeout(idle) {
            Ok(line) if line.trim().is_empty() => continue,
            Ok(line) => match serde_json::from_str(&line) {
                Ok(Message::Generate(job)) => Answer::from(engine::answer(&mut engine, &job, &app_gone)),
                Ok(Message::Ping) => Answer::Pong,
                Ok(Message::Shutdown) => Answer::Goodbye,
                Err(_) => Answer::Error { message: "That message was not understood.".into() },
            },
            Err(RecvTimeoutError::Timeout) => Answer::Goodbye,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if say(&answer).is_err() || matches!(answer, Answer::Goodbye) {
            return;
        }
    }
}

fn say(answer: &Answer) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, answer)?;
    out.write_all(b"\n")?;
    out.flush()
}
