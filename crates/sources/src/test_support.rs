//! Helpers for this crate's unit tests: captured fixtures, a scratch cache
//! seeded with them, and a local HTTP server that serves canned responses.
//!
//! Nothing here reaches the network. A client whose URL is fixed is tested by
//! seeding the cache under the key it will ask for, which is the path a
//! re-run takes anyway (invariant 4); transport behaviour is tested against
//! [`serve`].

use crate::cache::{Cache, CacheKey};
use crate::http::{Fetcher, RetryPolicy};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// A captured response from `tests/fixtures`.
pub fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("fixture {name}: {e}"))
}

/// A path that does not exist yet, unique per call, inside a directory that
/// is removed with everything under it when the returned guard drops -- on
/// panic as well as on success. Keep the guard bound (`let (_tmp, p)`, never
/// `let (_, p)`) for as long as the path is used.
pub fn scratch(name: &str) -> (TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix(&format!("dr-unit-{name}-"))
        .tempdir()
        .unwrap();
    let path = dir.path().join(name);
    (dir, path)
}

/// A fetcher over a scratch cache, removed when dropped. No retries, so a
/// failure is reported on the first attempt.
#[derive(Debug)]
pub struct Seeded {
    pub cache: Cache,
    pub fetcher: Fetcher,
    _dir: TempDir,
}

impl Seeded {
    pub fn new(name: &str) -> Self {
        let (dir, root) = scratch(name);
        let cache = Cache::new(root);
        let fetcher = Fetcher::with_retry_policy(cache.clone(), RetryPolicy::none()).unwrap();
        Self {
            cache,
            fetcher,
            _dir: dir,
        }
    }

    /// Store `body` under `key`, as a run on that date would have.
    pub fn put(&self, key: &CacheKey, body: &str) -> &Self {
        self.cache.put(key, body).unwrap();
        self
    }
}

/// One canned response: status line (`"200 OK"`), extra header lines each
/// ending in `\r\n`, and the body.
pub type Canned = (&'static str, &'static str, String);

/// What a [`serve`] listener saw.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    hits: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Seen {
    pub fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    /// Every request, head and body, as text.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

/// Serve `script` in order on a local port, repeating the last entry once it
/// runs out. Returns `http://127.0.0.1:<port>` and a record of the requests.
pub async fn serve(script: Vec<Canned>) -> (String, Seen) {
    serve_raw(
        script
            .into_iter()
            .map(|(status, headers, body)| {
                format!(
                    "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                )
            })
            .collect(),
    )
    .await
}

/// As [`serve`], writing each response exactly as given, head and body.
pub async fn serve_raw(script: Vec<String>) -> (String, Seen) {
    assert!(!script.is_empty());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Seen::default();
    let record = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let n = record.hits.fetch_add(1, Ordering::SeqCst);
            let request = read_request(&mut stream).await;
            record.requests.lock().unwrap().push(request);
            let resp = &script[n.min(script.len() - 1)];
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });
    (format!("http://{addr}"), seen)
}

/// Read one request: the head, then as many body bytes as it declares.
async fn read_request(stream: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    while let Ok(n @ 1..) = stream.read(&mut chunk).await {
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf).to_ascii_lowercase();
        let declared = |head: &str| {
            head.lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0)
        };
        if let Some(head_end) = text.find("\r\n\r\n")
            && buf.len() >= head_end + 4 + declared(&text[..head_end])
        {
            break;
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}
