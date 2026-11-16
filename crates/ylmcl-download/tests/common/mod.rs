use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

pub struct MockServer {
    base: String,
    state: Arc<State>,
    task: JoinHandle<()>,
}

struct State {
    hits: Mutex<HashMap<String, usize>>,
    last_range: Mutex<Option<String>>,
    active: AtomicUsize,
    max_active: AtomicUsize,
    slow_calls: AtomicUsize,
    body_started: Notify,
    finish_body: Notify,
    redirect_to: Mutex<Option<String>>,
}

impl MockServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(State {
            hits: Mutex::new(HashMap::new()),
            last_range: Mutex::new(None),
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
            slow_calls: AtomicUsize::new(0),
            body_started: Notify::new(),
            finish_body: Notify::new(),
            redirect_to: Mutex::new(None),
        });
        let task_state = Arc::clone(&state);
        let task = tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let state = Arc::clone(&task_state);
                tokio::spawn(async move {
                    let _ = handle(socket, state).await;
                });
            }
        });
        Self {
            base: format!("http://{addr}"),
            state,
            task,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    pub fn hits(&self, path: &str) -> usize {
        self.state
            .hits
            .lock()
            .unwrap()
            .get(path)
            .copied()
            .unwrap_or(0)
    }

    pub fn last_range(&self) -> Option<String> {
        self.state.last_range.lock().unwrap().clone()
    }

    pub fn max_active(&self) -> usize {
        self.state.max_active.load(Ordering::SeqCst)
    }

    pub async fn held_body_started(&self) {
        self.state.body_started.notified().await;
    }

    pub fn finish_held_body(&self) {
        self.state.finish_body.notify_one();
    }

    pub fn redirect_to(&self, url: String) {
        *self.state.redirect_to.lock().unwrap() = Some(url);
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle(mut socket: TcpStream, state: Arc<State>) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") || buffer.len() > 16 * 1024 {
            break;
        }
    }

    let request = String::from_utf8_lossy(&buffer);
    let mut lines = request.lines();
    let request_line = lines.next().unwrap_or_default();
    let path = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    let count = {
        let mut hits = state.hits.lock().unwrap();
        let count = hits.entry(path.clone()).or_insert(0);
        *count += 1;
        *count
    };

    let ok_body = b"hello world".to_vec();
    let range_body = range_body();
    let mut status = 200_u16;
    let mut body = ok_body.clone();
    let mut reply_headers = Vec::new();
    let mut prefix = None;
    let mut delay = None;
    let mut header_delay = None;
    let mut chunk_delay = None;

    match path.as_str() {
        "/ok" | "/ok?signature=test-only" | "/hold-body" => {}
        "/redirect" => {
            status = 302;
            reply_headers.push((
                "Location".into(),
                state.redirect_to.lock().unwrap().clone().unwrap(),
            ));
            body.clear();
        }
        "/identity" => {
            if headers.get("accept-encoding").map(String::as_str) != Some("identity") {
                status = 400;
                body = b"expected identity encoding".to_vec();
            }
        }
        "/missing" => {
            status = 404;
            body = b"not found".to_vec();
        }
        "/always-500" => {
            status = 500;
            body = b"server error".to_vec();
        }
        "/flaky" => {
            if count <= 2 {
                status = 500;
                body = b"try again".to_vec();
            }
        }
        "/rate" => {
            if count == 1 {
                status = 429;
                body = b"slow down".to_vec();
                reply_headers.push(("Retry-After".to_string(), "0".to_string()));
            }
        }
        "/rate-wait" => {
            if count == 1 {
                status = 429;
                body = b"slow down".to_vec();
                reply_headers.push(("Retry-After".to_string(), "1".to_string()));
            }
        }
        "/rate-long" => {
            status = 429;
            body = b"slow down".to_vec();
            reply_headers.push(("Retry-After".to_string(), "60".to_string()));
        }
        "/bad-sha" => {
            body = b"hello worle".to_vec();
        }
        "/bad-then-good" => {
            if count == 1 {
                body = b"hello worle".to_vec();
            }
        }
        "/empty" => {
            body = Vec::new();
        }
        "/mirror-primary" => {
            status = 404;
            body = b"missing primary".to_vec();
        }
        "/mirror-secondary" => {}
        "/concurrency" => {
            let active = state.active.fetch_add(1, Ordering::SeqCst) + 1;
            state.max_active.fetch_max(active, Ordering::SeqCst);
            delay = Some(Duration::from_millis(60));
        }
        "/slow" => {
            body = range_body.clone();
            if state.slow_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                prefix = Some(1024.min(body.len()));
                delay = Some(Duration::from_millis(350));
            }
        }
        "/stall-headers" => {
            header_delay = Some(Duration::from_millis(200));
        }
        "/slow-body" => {
            body = range_body.clone();
            chunk_delay = Some(Duration::from_millis(60));
        }
        "/cancel" => {
            body = range_body.clone();
            prefix = Some(1024.min(body.len()));
            delay = Some(Duration::from_millis(400));
        }
        "/range" | "/no-range" => {
            body = range_body.clone();
            let range = headers.get("range").cloned();
            if path == "/range" {
                *state.last_range.lock().unwrap() = range.clone();
                if let Some(value) = range {
                    if let Some(start) = value
                        .strip_prefix("bytes=")
                        .and_then(|rest| rest.trim_end_matches('-').parse::<usize>().ok())
                    {
                        if start >= body.len() {
                            status = 416;
                            reply_headers.push((
                                "Content-Range".to_string(),
                                format!("bytes */{}", body.len()),
                            ));
                            body = Vec::new();
                        } else {
                            status = 206;
                            reply_headers.push((
                                "Content-Range".to_string(),
                                format!("bytes {}-{}/{}", start, body.len() - 1, body.len()),
                            ));
                            body = body[start..].to_vec();
                        }
                    }
                }
            }
        }
        _ => {
            status = 404;
            body = b"unknown".to_vec();
        }
    }

    if let Some(duration) = header_delay {
        tokio::time::sleep(duration).await;
    }

    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
        reason(status),
        body.len(),
        reply_headers
            .iter()
            .map(|(key, value)| format!("{key}: {value}\r\n"))
            .collect::<String>(),
    );
    socket.write_all(head.as_bytes()).await?;

    if path == "/hold-body" {
        socket.write_all(&body[..1]).await?;
        state.body_started.notify_one();
        state.finish_body.notified().await;
        socket.write_all(&body[1..]).await?;
    } else if let Some(prefix_len) = prefix {
        let cut = prefix_len.min(body.len());
        socket.write_all(&body[..cut]).await?;
        socket.flush().await?;
        if let Some(duration) = delay {
            tokio::time::sleep(duration).await;
        }
        socket.write_all(&body[cut..]).await?;
    } else if let Some(duration) = chunk_delay {
        let piece = (body.len() / 8).max(1);
        for chunk in body.chunks(piece) {
            tokio::time::sleep(duration).await;
            socket.write_all(chunk).await?;
            socket.flush().await?;
        }
    } else {
        if let Some(duration) = delay {
            tokio::time::sleep(duration).await;
        }
        socket.write_all(&body).await?;
    }
    socket.flush().await?;

    if path == "/concurrency" {
        state.active.fetch_sub(1, Ordering::SeqCst);
    }
    Ok(())
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        302 => "Found",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Error",
    }
}

const RANGE_LEN: usize = 64 * 1024;

pub fn range_body() -> Vec<u8> {
    (0..RANGE_LEN).map(|index| (index % 251) as u8).collect()
}

pub fn sha1(bytes: &[u8]) -> String {
    ylmcl_storage::sha1_hex(bytes)
}

pub fn temp_dir() -> TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    std::fs::create_dir_all(&base).unwrap();
    tempfile::tempdir_in(base).unwrap()
}

pub use ylmcl_download::{part_meta_path as meta_of, part_path as part_of};
