//! Server-sent events, the way both cloud formats stream an answer: lines of `event: name` and
//! `data: ...`, with a blank line closing each event. Bytes arrive in pieces of any size, so a
//! line, or a character, can be split across pieces.

use futures_util::StreamExt;
use tokio_util::sync::CancellationToken;

use super::AiError;

/// One event: its name (empty when the stream gives none) and its data lines joined by newlines
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Event {
    pub name: String,
    pub data: String,
}

/// Collects bytes and hands back whole events
#[derive(Default)]
pub struct Reader {
    pending: Vec<u8>,
    event: Event,
    has_data: bool,
}

impl Reader {
    /// Adds a piece of the stream and returns the events it completed
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Event> {
        // What was waiting holds no line break, so only the new bytes are looked through
        let mut from = self.pending.len();
        self.pending.extend_from_slice(bytes);
        let mut done = Vec::new();
        while let Some(end) = self.pending[from..].iter().position(|&b| b == b'\n').map(|at| from + at) {
            from = 0;
            let raw: Vec<u8> = self.pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&raw);
            let line = line.trim_end_matches(['\n', '\r']);
            self.line(line, &mut done);
        }
        done
    }

    /// The stream ended: an event without its closing blank line still counts
    pub fn finish(&mut self) -> Option<Event> {
        if !self.pending.is_empty() {
            let raw = std::mem::take(&mut self.pending);
            let line = String::from_utf8_lossy(&raw).trim_end_matches('\r').to_string();
            let mut done = Vec::new();
            self.line(&line, &mut done);
            if let Some(e) = done.pop() {
                return Some(e);
            }
        }
        self.has_data.then(|| {
            self.has_data = false;
            std::mem::take(&mut self.event)
        })
    }

    fn line(&mut self, line: &str, done: &mut Vec<Event>) {
        if line.is_empty() {
            if self.has_data {
                done.push(std::mem::take(&mut self.event));
                self.has_data = false;
            } else {
                self.event = Event::default();
            }
            return;
        }
        if line.starts_with(':') {
            return; // a comment, used to keep the connection open
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event.name = value.to_string(),
            "data" => {
                if self.has_data {
                    self.event.data.push('\n');
                }
                self.event.data.push_str(value);
                self.has_data = true;
            }
            _ => {}
        }
    }
}

/// The most read of one answer: far more than any summary, and never all of the memory
const MOST_ANSWER: usize = 64 * 1024 * 1024;

/// Reads a streaming response to its end, calling `handle` with each event. `handle` returns
/// false to stop early (the answer is complete). Stops on cancel, and when nothing arrives for
/// the idle time.
pub async fn read_events(
    response: reqwest::Response,
    provider: &str,
    idle: std::time::Duration,
    cancel: &CancellationToken,
    mut handle: impl FnMut(Event) -> Result<bool, AiError>,
) -> Result<(), AiError> {
    let mut stream = response.bytes_stream();
    let mut reader = Reader::default();
    let mut read = 0;
    loop {
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(AiError::Cancelled),
            next = tokio::time::timeout(idle, stream.next()) => next,
        };
        match next {
            Err(_) => return Err(AiError::Timeout(provider.to_string())),
            Ok(None) => {
                if let Some(event) = reader.finish() {
                    handle(event)?;
                }
                return Ok(());
            }
            Ok(Some(Err(e))) => return Err(super::http_error(provider, &e)),
            Ok(Some(Ok(bytes))) => {
                read += bytes.len();
                if read > MOST_ANSWER {
                    return Err(AiError::Other(format!("{provider} sent far more than an answer, so it was stopped.")));
                }
                for event in reader.push(&bytes) {
                    if !handle(event)? {
                        return Ok(());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_events_split_across_pieces() {
        let mut r = Reader::default();
        assert!(r.push(b"event: ping\nda").is_empty());
        let events = r.push(b"ta: {\"a\":1}\n\nevent: x\r\ndata: one\ndata: two\r\n\r\n");
        assert_eq!(
            events,
            [
                Event { name: "ping".into(), data: "{\"a\":1}".into() },
                Event { name: "x".into(), data: "one\ntwo".into() },
            ]
        );
    }

    #[test]
    fn keeps_a_character_split_between_pieces_whole() {
        let mut r = Reader::default();
        let bytes = "data: café\n\n".as_bytes();
        let cut = bytes.iter().position(|&b| b == 0xC3).unwrap() + 1;
        assert!(r.push(&bytes[..cut]).is_empty());
        assert_eq!(r.push(&bytes[cut..])[0].data, "café");
    }

    #[test]
    fn skips_comments_and_keeps_a_last_event_without_its_blank_line() {
        let mut r = Reader::default();
        assert!(r.push(b": keep-alive\n\n").is_empty());
        assert!(r.push(b"data: [DONE]").is_empty());
        assert_eq!(r.finish().unwrap().data, "[DONE]");
        assert_eq!(r.finish(), None);
    }

    #[test]
    fn a_long_line_in_many_pieces_is_read_once() {
        let mut r = Reader::default();
        assert!(r.push(b"data: ").is_empty());
        for _ in 0..1000 {
            assert!(r.push(b"abc").is_empty());
        }
        assert_eq!(r.push(b"\n\ndata: x\n\n").iter().map(|e| e.data.len()).collect::<Vec<_>>(), [3000, 1]);
    }
}
