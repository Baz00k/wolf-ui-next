//! A stand-in Wolf API for tests: plain HTTP/1.1 on a loopback port, the repo's fixtures as
//! responses, a request log, and a server-sent event stream the test can push to.
//!
//! It exists to prove what the app does on the wire: how many requests a screen makes while
//! idle, and how many event-stream connections it holds.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Shared {
    /// `"GET /api/v1/profiles"` for every request, in arrival order.
    log: Vec<String>,
    /// Every event-stream connection ever opened (open or not).
    streams: Vec<TcpStream>,
    /// The `/api/v1/pair/pending` body.
    pending: String,
}

pub struct MockWolf {
    addr: std::net::SocketAddr,
    shared: Arc<Mutex<Shared>>,
}

impl MockWolf {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock Wolf");
        let addr = listener.local_addr().expect("mock Wolf address");
        let shared = Arc::new(Mutex::new(Shared {
            pending: r#"{"success":true,"requests":[]}"#.to_string(),
            ..Shared::default()
        }));
        let accept = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = accept.clone();
                std::thread::spawn(move || serve(stream, &shared));
            }
        });
        Self { addr, shared }
    }

    /// A Wolf API client pointed at this server.
    pub fn client(&self) -> wolf_api::WolfApi {
        wolf_api::client_with_config(
            wolf_api::ClientConfig::new()
                .transport(wolf_api::ApiTransport::Tcp)
                .base_url(format!("http://{}", self.addr)),
        )
        .expect("mock Wolf client")
    }

    /// A client whose requests the kernel accepts but nobody ever answers, so an action stays in
    /// flight for as long as the returned listener lives.
    pub fn unanswered() -> (TcpListener, wolf_api::WolfApi) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind silent Wolf");
        let addr = listener.local_addr().expect("silent Wolf address");
        let client = wolf_api::client_with_config(
            wolf_api::ClientConfig::new()
                .transport(wolf_api::ApiTransport::Tcp)
                .base_url(format!("http://{addr}")),
        )
        .expect("silent Wolf client");
        (listener, client)
    }

    /// Requests so far whose `METHOD /path` starts with `prefix`.
    pub fn count(&self, prefix: &str) -> usize {
        let shared = self.shared.lock().unwrap();
        shared.log.iter().filter(|r| r.starts_with(prefix)).count()
    }

    pub fn log(&self) -> Vec<String> {
        self.shared.lock().unwrap().log.clone()
    }

    /// Event-stream connections opened so far.
    pub fn event_streams(&self) -> usize {
        self.shared.lock().unwrap().streams.len()
    }

    pub fn set_pending(&self, body: &str) {
        self.shared.lock().unwrap().pending = body.to_string();
    }

    /// Send one event to every open event stream.
    pub fn push_event(&self, event: &str, data: &str) {
        let frame = format!("event: {event}\ndata: {data}\n\n");
        let mut shared = self.shared.lock().unwrap();
        for stream in &mut shared.streams {
            let _ = stream.write_all(frame.as_bytes());
            let _ = stream.flush();
        }
    }

    /// Poll `ready` for up to five seconds of real time.
    pub fn wait(&self, mut ready: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if ready() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

fn serve(stream: TcpStream, shared: &Mutex<Shared>) {
    let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let mut length = 0usize;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    let _ = reader.read_exact(&mut body);

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or_default();
    let path = target.split('?').next().unwrap_or_default();
    let mut stream = stream;
    let mut shared_guard = shared.lock().unwrap();
    shared_guard.log.push(format!("{method} {path}"));

    if path == "/api/v1/events" {
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\r\n",
        );
        let _ = stream.flush();
        shared_guard.streams.push(stream);
        return;
    }
    let (status, body) = match path {
        "/api/v1/profiles" => ("200 OK", crate::dev::fixtures::PROFILES_JSON.to_string()),
        "/api/v1/lobbies" => ("200 OK", r#"{"success":true,"lobbies":[]}"#.to_string()),
        "/api/v1/sessions" => ("200 OK", r#"{"success":true,"sessions":[]}"#.to_string()),
        "/api/v1/clients" => ("200 OK", r#"{"success":true,"clients":[]}"#.to_string()),
        "/api/v1/pair/pending" => ("200 OK", shared_guard.pending.clone()),
        "/api/v1/lobbies/stop" => ("200 OK", r#"{"success":true}"#.to_string()),
        "/api/v1/docker/images/inspect" => ("200 OK", "{}".to_string()),
        _ => (
            "404 Not Found",
            r#"{"success":false,"error":"not mocked"}"#.to_string(),
        ),
    };
    drop(shared_guard);
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}
