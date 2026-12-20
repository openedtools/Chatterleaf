//! A small HTTP server on localhost for the providers' tests: it answers each request with the
//! next reply in its list (the last one repeats) and remembers what was sent. Replies can stream
//! in pieces and then hang, to test cancel and timeouts. Tests never reach the internet.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;

#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    /// Sent one after another, flushed each time
    pub pieces: Vec<String>,
    /// After the pieces, wait this long before closing (a server that goes quiet)
    pub wait: Option<Duration>,
    /// Sent as a `location` header (a redirect)
    pub location: Option<String>,
}

impl Reply {
    pub fn events(status: u16, pieces: Vec<String>) -> Reply {
        Reply { status, content_type: "text/event-stream", pieces, wait: None, location: None }
    }

    pub fn json(status: u16, body: &str) -> Reply {
        Reply { status, content_type: "application/json", pieces: vec![body.to_string()], wait: None, location: None }
    }

    /// A redirect to `to`
    pub fn redirect(to: &str) -> Reply {
        Reply { status: 307, content_type: "text/plain", pieces: Vec::new(), wait: None, location: Some(to.to_string()) }
    }

    pub fn then_wait(mut self, wait: Duration) -> Reply {
        self.wait = Some(wait);
        self
    }
}

#[derive(Debug, Clone)]
pub struct Sent {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Sent {
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone())
    }
}

pub struct MockServer {
    address: String,
    sent: Arc<Mutex<Vec<Sent>>>,
}

impl MockServer {
    pub async fn start(replies: Vec<Reply>) -> MockServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let sent = Arc::new(Mutex::new(Vec::new()));
        let log = sent.clone();
        tokio::spawn(async move {
            let mut n = 0usize;
            loop {
                let Ok((socket, _)) = listener.accept().await else { return };
                let reply = replies[n.min(replies.len() - 1)].clone();
                n += 1;
                let log = log.clone();
                tokio::spawn(async move {
                    let _ = serve(socket, reply, log).await;
                });
            }
        });
        MockServer { address, sent }
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub async fn requests(&self) -> Vec<Sent> {
        self.sent.lock().await.clone()
    }
}

async fn serve(mut socket: TcpStream, reply: Reply, log: Arc<Mutex<Vec<Sent>>>) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = socket.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(i) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or_default();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':').map(|(n, v)| (n.trim().to_string(), v.trim().to_string())))
        .collect();
    let length: usize = headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    while buffer.len() < head_end + length {
        let n = socket.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buffer[head_end..]).to_string();
    log.lock().await.push(Sent { method, path, headers, body });

    let location = reply.location.as_deref().map(|l| format!("location: {l}\r\n")).unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {} X\r\ncontent-type: {}\r\n{location}transfer-encoding: chunked\r\nconnection: close\r\n\r\n",
        reply.status, reply.content_type
    );
    socket.write_all(head.as_bytes()).await?;
    for piece in &reply.pieces {
        socket.write_all(format!("{:x}\r\n", piece.len()).as_bytes()).await?;
        socket.write_all(piece.as_bytes()).await?;
        socket.write_all(b"\r\n").await?;
        socket.flush().await?;
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    if let Some(wait) = reply.wait {
        tokio::time::sleep(wait).await;
    }
    socket.write_all(b"0\r\n\r\n").await?;
    socket.flush().await
}
