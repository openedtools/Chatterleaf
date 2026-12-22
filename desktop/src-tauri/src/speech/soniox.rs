//! Soniox, the one cloud service that can transcribe a live recording (spec PQ2). Used only while
//! cloud services are allowed and a key is saved; whatever goes wrong, the local model takes over
//! with the very piece that failed, for the rest of the recording, and the person is told once.
//!
//! Written from Soniox's public description of its real-time WebSocket API (soniox.com/docs, read
//! 2026-12-22): a first message says what is coming, sound follows as binary messages, "finalize"
//! asks for everything so far as final words and is answered with a `<fin>` mark, and "keepalive"
//! holds the connection through silence. The key goes only in the connection's Authorization
//! header. One connection lasts the whole recording, because its speaker numbers mean the same
//! person only within one connection.
//!
//! Nothing here logs words or the key.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::Deserialize;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::header::{HeaderValue, AUTHORIZATION};
use tungstenite::{Message, WebSocket};

use super::audio::SAMPLE_RATE;
use super::{Engine, Piece, Transcript};

/// The id kept in the speech settings, and the name in the credential store's account
pub const ID: &str = "soniox";
pub const LABEL: &str = "Soniox";
const MODEL: &str = "stt-rt-v6";
/// Where the earlier app keeps the key, so one saved in either works in the other
pub const KEY_ACCOUNT: &str = "transcript:soniox";

const CONNECT: Duration = Duration::from_secs(8);
/// How long the final words of a piece may take
const ANSWER: Duration = Duration::from_secs(12);
/// Soniox ends a stream after 300 minutes: a new one is opened before that
const LONGEST: Duration = Duration::from_secs(285 * 60);
/// Quiet sent after a piece, as Soniox advises before asking for the final words
const TAIL_MS: usize = 200;
/// Sound per message: one second of 16-bit samples
const MESSAGE_SAMPLES: usize = SAMPLE_RATE as usize;

/// Where to connect
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub secure: bool,
}

impl Default for Endpoint {
    fn default() -> Self {
        Self {
            host: "stt-rt.soniox.com".into(),
            port: 443,
            secure: true,
        }
    }
}

/// Why Soniox stopped being used
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    CloudOff,
    KeyRefused,
    NoBalance,
    /// Not reached, cut off, too slow, or an answer that makes no sense
    Unreachable,
}

impl Stop {
    /// What the person is told, once
    pub fn told(self) -> String {
        let why = match self {
            Stop::CloudOff => "Cloud services were turned off",
            Stop::KeyRefused => "Soniox did not accept the key",
            Stop::NoBalance => "The Soniox account has no credit left",
            Stop::Unreachable => "Soniox could not be reached or stopped answering",
        };
        format!("{why}, so from here this recording is transcribed on this computer. No words are lost.")
    }

    fn of_status(code: u16) -> Stop {
        match code {
            401 | 403 => Stop::KeyRefused,
            402 => Stop::NoBalance,
            _ => Stop::Unreachable,
        }
    }
}

trait Wire: Read + Write + Send {}
impl<T: Read + Write + Send> Wire for T {}

#[derive(Debug, Deserialize)]
struct Token {
    #[serde(default)]
    text: String,
    start_ms: Option<f64>,
    end_ms: Option<f64>,
    confidence: Option<f32>,
    #[serde(default)]
    is_final: bool,
    speaker: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Answer {
    #[serde(default)]
    tokens: Vec<Token>,
    error_code: Option<u16>,
    #[serde(default)]
    finished: bool,
}

/// One open stream
struct Stream {
    socket: WebSocket<Box<dyn Wire>>,
    /// The same connection, to set how long a read may wait
    tcp: TcpStream,
    /// Samples sent so far: where the next piece starts on the stream's own clock
    sent: usize,
    opened: Instant,
}

fn gone<E>(_: E) -> Stop {
    Stop::Unreachable
}

impl Stream {
    fn open(at: &Endpoint, key: &str, language: Option<&str>) -> std::result::Result<Stream, Stop> {
        let address = (at.host.as_str(), at.port).to_socket_addrs().map_err(gone)?;
        let mut tcp = None;
        for a in address {
            // net: live transcription by Soniox, only while cloud services are on and it is chosen
            if let Ok(t) = TcpStream::connect_timeout(&a, CONNECT) {
                tcp = Some(t);
                break;
            }
        }
        let tcp = tcp.ok_or(Stop::Unreachable)?;
        tcp.set_nodelay(true).map_err(gone)?;
        tcp.set_read_timeout(Some(CONNECT)).map_err(gone)?;
        tcp.set_write_timeout(Some(CONNECT)).map_err(gone)?;
        let handle = tcp.try_clone().map_err(gone)?;
        let wire: Box<dyn Wire> = if at.secure {
            Box::new(secure(&at.host, tcp)?)
        } else {
            Box::new(tcp)
        };
        let scheme = if at.secure { "wss" } else { "ws" };
        let mut request = format!("{scheme}://{}/transcribe-websocket", at.host)
            .into_client_request()
            .map_err(gone)?;
        let mut bearer = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| Stop::KeyRefused)?;
        bearer.set_sensitive(true);
        request.headers_mut().insert(AUTHORIZATION, bearer);
        let (socket, _) = tungstenite::client(request, wire).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => Stop::of_status(r.status().as_u16()),
            _ => Stop::Unreachable,
        })?;
        let mut stream = Stream {
            socket,
            tcp: handle,
            sent: 0,
            opened: Instant::now(),
        };
        let mut start = serde_json::json!({
            "model": MODEL,
            "audio_format": "s16le",
            "sample_rate": SAMPLE_RATE,
            "num_channels": 1,
            "enable_speaker_diarization": true,
        });
        if let Some(l) = language {
            start["language_hints"] = serde_json::json!([l]);
        }
        stream.say(start)?;
        Ok(stream)
    }

    fn say(&mut self, message: serde_json::Value) -> std::result::Result<(), Stop> {
        // net: a message on the connection opened above
        self.socket.send(Message::Text(message.to_string())).map_err(gone)
    }

    /// Sends one piece and waits for its final words
    fn hear(&mut self, audio: &[f32]) -> std::result::Result<Vec<Token>, Stop> {
        let tail = vec![0.0; SAMPLE_RATE as usize * TAIL_MS / 1000];
        for block in audio.chunks(MESSAGE_SAMPLES).chain([tail.as_slice()]) {
            let bytes: Vec<u8> = block
                .iter()
                .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
                .collect();
            // net: sound of the recording, on the connection opened above
            self.socket.send(Message::Binary(bytes)).map_err(gone)?;
            self.sent += block.len();
        }
        self.say(serde_json::json!({ "type": "finalize" }))?;
        let until = Instant::now() + ANSWER;
        let mut heard = Vec::new();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Stop::Unreachable);
            }
            self.tcp.set_read_timeout(Some(left)).map_err(gone)?;
            let text = match self.socket.read().map_err(gone)? {
                Message::Text(t) => t,
                Message::Close(_) => return Err(Stop::Unreachable),
                _ => continue,
            };
            let answer: Answer = serde_json::from_str(&text).map_err(gone)?;
            if let Some(code) = answer.error_code {
                return Err(Stop::of_status(code));
            }
            for token in answer.tokens.into_iter().filter(|t| t.is_final) {
                match token.text.as_str() {
                    "<fin>" => return Ok(heard),
                    "<end>" => {}
                    _ => heard.push(token),
                }
            }
            if answer.finished {
                return Err(Stop::Unreachable);
            }
        }
    }
}

fn secure(host: &str, tcp: TcpStream) -> std::result::Result<rustls::StreamOwned<rustls::ClientConnection, TcpStream>, Stop> {
    // The provider is named, as two are linked in and rustls would not choose
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = rustls_platform_verifier::Verifier::new(provider.clone()).map_err(gone)?;
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(gone)?
        // "dangerous" only names a verifier of one's own: this one is the system's
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(gone)?;
    let connection = rustls::ClientConnection::new(Arc::new(config), name).map_err(gone)?;
    Ok(rustls::StreamOwned::new(connection, tcp))
}

/// The piece's transcript from its tokens; `from_ms` is where the piece starts on the stream's clock
fn assemble(tokens: &[Token], from_ms: f64) -> Transcript {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut time_of: Vec<(&str, f64)> = Vec::new();
    for t in tokens {
        let at = |ms: Option<f64>| ms.map_or(0.0, |ms| ((ms - from_ms) / 1000.0).max(0.0)) as f32;
        let (start_s, end_s) = (at(t.start_ms), at(t.end_ms.or(t.start_ms)));
        match pieces.last_mut() {
            Some(word) if !t.text.starts_with(char::is_whitespace) => {
                word.text.push_str(&t.text);
                word.end_s = end_s;
            }
            _ => pieces.push(Piece {
                start_s,
                end_s,
                text: t.text.trim_start().to_string(),
            }),
        }
        if let Some(who) = t.speaker.as_deref().filter(|w| !w.is_empty()) {
            // By time spoken, with a little for each token, so one with no length still counts
            let secs = f64::from((end_s - start_s).max(0.0)) + 0.01;
            match time_of.iter_mut().find(|(w, _)| *w == who) {
                Some((_, total)) => *total += secs,
                None => time_of.push((who, secs)),
            }
        }
    }
    pieces.retain(|p| !p.text.trim().is_empty());
    let speaker = time_of
        .iter()
        .fold(None::<&(&str, f64)>, |best, who| match best {
            Some(b) if b.1 >= who.1 => best,
            _ => Some(who),
        })
        .map(|(who, _)| who.to_string());
    Transcript {
        text: tokens.iter().map(|t| t.text.as_str()).collect::<String>().trim().to_string(),
        pieces,
        confidence: super::mean(tokens.iter().filter_map(|t| t.confidence)),
        speaker,
    }
}

pub type LoadLocal = Box<dyn FnOnce() -> Result<Box<dyn Engine>> + Send>;

/// The model on this computer that takes over
pub enum Local {
    Loaded(Box<dyn Engine>),
    /// Loaded when it is needed
    Later(LoadLocal),
}

pub struct Soniox {
    at: Endpoint,
    key: String,
    /// Asked before every piece, so turning cloud services off stops the sending at once
    allowed: Box<dyn Fn() -> bool + Send>,
    local: Option<Local>,
    stream: Option<Stream>,
    /// Streams opened: speaker numbers are used only from the first, as each starts its own
    streams: usize,
    stopped: Option<Stop>,
    note: Option<String>,
}

impl Soniox {
    pub fn new(at: Endpoint, key: String, allowed: Box<dyn Fn() -> bool + Send>, local: Local) -> Self {
        Self {
            at,
            key,
            allowed,
            local: Some(local),
            stream: None,
            streams: 0,
            stopped: None,
            note: None,
        }
    }

    fn online(&mut self, audio: &[f32], language: Option<&str>) -> std::result::Result<Transcript, Stop> {
        if !(self.allowed)() {
            return Err(Stop::CloudOff);
        }
        if self.stream.as_ref().is_some_and(|s| s.opened.elapsed() > LONGEST) {
            self.close();
        }
        if self.stream.is_none() {
            self.stream = Some(Stream::open(&self.at, &self.key, language)?);
            self.streams += 1;
        }
        let stream = self.stream.as_mut().expect("opened above");
        let from_ms = stream.sent as f64 * 1000.0 / f64::from(SAMPLE_RATE);
        let mut heard = assemble(&stream.hear(audio)?, from_ms);
        if self.streams > 1 {
            heard.speaker = None;
        }
        Ok(heard)
    }

    fn close(&mut self) {
        if let Some(mut s) = self.stream.take() {
            let _ = s.tcp.set_write_timeout(Some(Duration::from_secs(1)));
            let _ = s.socket.close(None);
        }
    }

    fn stop(&mut self, why: Stop) {
        eprintln!("speech: Soniox is not used for the rest of this recording: {why:?}");
        self.close();
        self.stopped = Some(why);
        self.note = Some(why.told());
    }

    fn local(&mut self) -> Result<&mut Box<dyn Engine>> {
        if let Some(Local::Later(_)) = &self.local {
            if let Some(Local::Later(load)) = self.local.take() {
                self.local = Some(Local::Loaded(load()?));
            }
        }
        match &mut self.local {
            Some(Local::Loaded(engine)) => Ok(engine),
            _ => anyhow::bail!("the model on this computer could not be loaded"),
        }
    }
}

impl Drop for Soniox {
    fn drop(&mut self) {
        self.close();
    }
}

impl Engine for Soniox {
    fn model_id(&self) -> &str {
        ID
    }

    fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<Transcript> {
        super::check_piece(audio)?;
        if audio.is_empty() {
            return Ok(Transcript::default());
        }
        if self.stopped.is_none() {
            match self.online(audio, language) {
                Ok(heard) => return Ok(heard),
                Err(why) => self.stop(why),
            }
        }
        self.local()?.transcribe(audio, language)
    }

    /// Words still being spoken are not sent: the same sound would go, and be paid for, twice
    fn preview(&mut self, audio: &[f32], language: Option<&str>) -> Result<Transcript> {
        if self.stopped.is_none() {
            return Ok(Transcript::default());
        }
        self.local()?.transcribe(audio, language)
    }

    fn idle(&mut self) {
        if self.stream.is_none() {
            return;
        }
        if !(self.allowed)() {
            self.stop(Stop::CloudOff);
        } else if let Some(Err(why)) = self.stream.as_mut().map(|s| s.say(serde_json::json!({ "type": "keepalive" }))) {
            self.stop(why);
        }
    }

    fn note(&mut self) -> Option<String> {
        self.note.take()
    }
}

#[cfg(test)]
#[path = "soniox_tests.rs"]
mod tests;
