//! Soniox against a stand-in on this computer that speaks the documented protocol. Nothing here
//! reaches the internet, so the real service itself is not covered.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};

use super::*;

/// What the stand-in saw
#[derive(Debug, PartialEq)]
enum Saw {
    Key(String),
    Text(serde_json::Value),
    Sound(usize),
}

/// How the stand-in behaves at each "finalize": the messages it answers with, or a hang-up
type Script = Vec<Option<Vec<serde_json::Value>>>;

#[allow(clippy::result_large_err)]
fn stand_in(script: Script) -> (Endpoint, Receiver<Saw>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx): (Sender<Saw>, _) = channel();
    std::thread::spawn(move || {
        let (tcp, _) = listener.accept().unwrap();
        let keys = tx.clone();
        let look = move |req: &tungstenite::handshake::server::Request, res| {
            assert_eq!(req.uri().path(), "/transcribe-websocket");
            keys.send(Saw::Key(req.headers()["authorization"].to_str().unwrap().into()))
                .unwrap();
            Ok(res)
        };
        let mut socket = tungstenite::accept_hdr(tcp, look).unwrap();
        let mut script = script.into_iter();
        let mut sound = 0;
        while let Ok(message) = socket.read() {
            match message {
                Message::Binary(b) => sound += b.len() / 2,
                Message::Text(t) => {
                    let v: serde_json::Value = serde_json::from_str(&t).unwrap();
                    let finalize = v["type"] == "finalize";
                    if finalize {
                        let _ = tx.send(Saw::Sound(std::mem::take(&mut sound)));
                    }
                    let _ = tx.send(Saw::Text(v));
                    if finalize {
                        let Some(Some(answers)) = script.next() else { return };
                        for a in answers {
                            socket.send(Message::Text(a.to_string())).unwrap();
                        }
                    }
                }
                _ => {}
            }
        }
    });
    let at = Endpoint {
        host: "127.0.0.1".into(),
        port,
        secure: false,
    };
    (at, rx)
}

fn token(text: &str, start: u32, end: u32, who: &str, sure: f32) -> serde_json::Value {
    serde_json::json!({ "text": text, "start_ms": start, "end_ms": end, "confidence": sure, "is_final": true, "speaker": who })
}

fn fin() -> serde_json::Value {
    serde_json::json!({ "text": "<fin>", "is_final": true })
}

struct Here;
impl Engine for Here {
    fn model_id(&self) -> &str {
        "here"
    }
    fn transcribe(&mut self, audio: &[f32], _: Option<&str>) -> Result<Transcript> {
        Ok(Transcript {
            text: format!("here {}", audio.len()),
            ..Default::default()
        })
    }
}

fn later() -> Local {
    Local::Later(Box::new(|| Ok(Box::new(Here))))
}

#[test]
fn pieces_go_over_one_connection_and_come_back_as_words_times_and_speakers() {
    let (at, saw) = stand_in(vec![
        Some(vec![
            // Words still changing are left out; the final ones may come in several messages
            serde_json::json!({ "tokens": [{ "text": "Bench", "is_final": false }] }),
            serde_json::json!({ "tokens": [token("Two", 100, 300, "1", 0.9), token(" ben", 320, 400, "1", 0.8)] }),
            serde_json::json!({ "tokens": [token("ches.", 400, 600, "1", 1.0), token(" Yes.", 700, 800, "2", 0.9), fin()] }),
        ]),
        Some(vec![
            serde_json::json!({ "tokens": [token(" Agreed.", 1300, 1500, "2", 0.6), fin()] }),
        ]),
    ]);
    let mut s = Soniox::new(at, "a-made-up-key".into(), Box::new(|| true), later());
    let first = s.transcribe(&vec![0.1; 16_000], Some("de")).unwrap();
    assert_eq!(first.text, "Two benches. Yes.");
    let words: Vec<_> = first.pieces.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(words, ["Two", "benches.", "Yes."]);
    assert_eq!(first.speaker.as_deref(), Some("1"), "whoever spoke longest");
    assert!((first.confidence.unwrap() - 0.9).abs() < 1e-5);
    s.idle();
    let second = s.transcribe(&vec![0.1; 8_000], Some("de")).unwrap();
    assert_eq!((second.text.as_str(), second.speaker.as_deref()), ("Agreed.", Some("2")));
    // Its times count from the piece's own start: 1.2 s of sound went before it
    assert!((second.pieces[0].start_s - 0.1).abs() < 1e-3, "{:?}", second.pieces);
    assert_eq!(s.note(), None);
    drop(s);

    let saw: Vec<Saw> = saw.iter().collect();
    assert_eq!(saw[0], Saw::Key("Bearer a-made-up-key".into()));
    let Saw::Text(start) = &saw[1] else { panic!("{saw:?}") };
    assert_eq!(start["model"], MODEL);
    assert_eq!(start["audio_format"], "s16le");
    assert_eq!(start["sample_rate"], 16_000);
    assert_eq!(start["enable_speaker_diarization"], true);
    assert_eq!(start["language_hints"], serde_json::json!(["de"]));
    assert!(start.get("api_key").is_none(), "the key goes only in the header");
    assert_eq!(saw[2], Saw::Sound(16_000 + 3_200));
    assert_eq!(saw[4], Saw::Text(serde_json::json!({ "type": "keepalive" })));
    assert_eq!(saw[5], Saw::Sound(8_000 + 3_200));
}

#[test]
fn a_connection_lost_part_way_gives_the_same_piece_to_the_local_model_and_says_so_once() {
    let (at, _saw) = stand_in(vec![
        Some(vec![serde_json::json!({ "tokens": [token("One.", 0, 100, "1", 1.0), fin()] })]),
        None,
    ]);
    let mut s = Soniox::new(at, "k".into(), Box::new(|| true), later());
    assert_eq!(s.transcribe(&[0.1; 1000], None).unwrap().text, "One.");
    assert_eq!(
        s.preview(&[0.1; 900], None).unwrap(),
        Transcript::default(),
        "nothing is sent twice"
    );
    let lost = s.transcribe(&[0.1; 2000], None).unwrap();
    assert_eq!((lost.text.as_str(), lost.speaker), ("here 2000", None));
    assert_eq!(s.note().unwrap(), Stop::Unreachable.told());
    assert_eq!(s.transcribe(&[0.1; 3000], None).unwrap().text, "here 3000");
    assert_eq!(s.preview(&[0.1; 900], None).unwrap().text, "here 900");
    assert_eq!(s.note(), None, "told once");
}

#[test]
fn an_error_from_the_service_is_told_in_plain_words() {
    for (code, stop) in [(401, Stop::KeyRefused), (402, Stop::NoBalance), (503, Stop::Unreachable)] {
        let (at, _saw) = stand_in(vec![Some(vec![
            serde_json::json!({ "error_code": code, "error_message": "made up" }),
        ])]);
        let mut s = Soniox::new(at, "k".into(), Box::new(|| true), later());
        assert_eq!(s.transcribe(&[0.1; 500], None).unwrap().text, "here 500");
        assert_eq!(s.note().unwrap(), stop.told());
    }
}

#[test]
fn nothing_is_sent_once_cloud_services_are_off() {
    let (at, saw) = stand_in(vec![Some(vec![
        serde_json::json!({ "tokens": [token("One.", 0, 100, "1", 1.0), fin()] }),
    ])]);
    let on = Arc::new(AtomicBool::new(true));
    let asked = on.clone();
    let mut s = Soniox::new(
        at,
        "k".into(),
        Box::new(move || asked.load(Ordering::SeqCst)),
        Local::Loaded(Box::new(Here)),
    );
    s.transcribe(&[0.1; 1000], None).unwrap();
    on.store(false, Ordering::SeqCst);
    assert_eq!(s.transcribe(&[0.1; 2000], None).unwrap().text, "here 2000");
    assert_eq!(s.note().unwrap(), Stop::CloudOff.told());
    assert_eq!(saw.iter().filter(|s| matches!(s, Saw::Sound(_))).count(), 1);
}

#[test]
fn with_nobody_answering_the_local_model_does_it_all() {
    // A port just let go: nothing listens there
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let at = Endpoint {
        host: "127.0.0.1".into(),
        port,
        secure: false,
    };
    let mut s = Soniox::new(at, "k".into(), Box::new(|| true), later());
    assert_eq!(s.transcribe(&[0.1; 500], None).unwrap().text, "here 500");
    assert!(s.note().is_some());
}

#[test]
fn the_secure_connection_can_be_made_ready_without_a_network() {
    // Names the TLS provider and the system's certificate check; no byte is sent
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    // net: a test's own listener, on this computer
    let tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    assert!(secure("stt-rt.soniox.com", tcp).is_ok());
}
