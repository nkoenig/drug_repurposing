//! Transport, with the cache in front of it.
//!
//! Kept deliberately thin. Everything interesting — URL construction, parsing,
//! provenance — lives in modules that need no network and are fully tested
//! offline. This module is the part that cannot be exercised from a sandbox
//! with no egress, so it is small enough to read in one sitting.

use crate::cache::{Cache, CacheError, CacheKey, CachedResponse};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("http: {0}")]
    Http(#[from] reqwest::Error),
    #[error("{url} returned {status}")]
    Status { url: String, status: u16 },
    #[error(transparent)]
    Cache(#[from] CacheError),
    /// The request succeeded but the body is not what the endpoint promises —
    /// an HTML error page where JSON or mmCIF was expected, for instance.
    /// Distinct from a transport failure because the fix is different.
    #[error("{url} returned a body this client cannot use: {reason}")]
    Malformed { url: String, reason: String },
}

/// Fetches URLs, consulting the cache first.
#[derive(Debug, Clone)]
pub struct Fetcher {
    client: reqwest::Client,
    cache: Cache,
}

impl Fetcher {
    pub fn new(cache: Cache) -> Result<Self, FetchError> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::ACCEPT,
            reqwest::header::HeaderValue::from_static("application/json"),
        );
        let client = reqwest::Client::builder()
            // NCBI and EBI ask for an identifying agent; be honest about who we are.
            .user_agent(concat!("dr-sources/", env!("CARGO_PKG_VERSION")))
            .default_headers(headers)
            .timeout(Duration::from_secs(60))
            .build()?;
        Ok(Self { client, cache })
    }

    pub fn cache(&self) -> &Cache {
        &self.cache
    }

    /// Return the cached body for `key` if present, otherwise fetch `key.query`
    /// as a GET URL and store it.
    ///
    /// The returned [`CachedResponse`] always carries the provenance for the
    /// query, whichever path it took.
    pub async fn get(&self, key: &CacheKey) -> Result<CachedResponse, FetchError> {
        if let Some(hit) = self.cache.get(key)? {
            return Ok(hit);
        }
        let resp = self.client.get(&key.query).send().await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(FetchError::Status {
                url: key.query.clone(),
                status: status.as_u16(),
            });
        }
        let body = resp.text().await?;
        Ok(self.cache.put(key, &body)?)
    }

    /// Return the cached body for `key` if present, otherwise POST `json_body`
    /// to `url` (e.g. Open Targets GraphQL) and store the response under `key`.
    pub async fn post_json(
        &self,
        key: &CacheKey,
        url: &str,
        json_body: &str,
    ) -> Result<CachedResponse, FetchError> {
        if let Some(hit) = self.cache.get(key)? {
            return Ok(hit);
        }
        let resp = self
            .client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(json_body.to_string())
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(FetchError::Status {
                url: url.to_string(),
                status: status.as_u16(),
            });
        }
        let body = resp.text().await?;
        Ok(self.cache.put(key, &body)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use dr_core::provenance::DbSource;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn serve_once(status_line: &'static str, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });
        format!("http://{addr}/test")
    }

    #[tokio::test]
    async fn a_cached_entry_is_served_without_a_request() {
        // The whole point: a second run of a case does not re-query, and the
        // provenance it reports is the ORIGINAL query date, not today. The URL
        // here is deliberately unreachable -- if the cache were bypassed this
        // test would fail rather than quietly hit the network.
        let root = std::env::temp_dir().join(format!("dr-fetch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache = Cache::new(&root);
        let key = CacheKey::new(
            DbSource::PubTator,
            "http://127.0.0.1:1/unreachable",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        );
        cache.put(&key, "[]").unwrap();

        let f = Fetcher::new(cache).unwrap();
        assert_eq!(f.cache().root(), root.as_path());
        let got = f.get(&key).await.expect("cache hit, no network needed");
        assert!(got.from_cache, "must not have hit the network");
        assert!(got.provenance.citation().contains("2026-10-17"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_miss_against_an_unreachable_host_is_an_error_not_a_silent_empty() {
        let root = std::env::temp_dir().join(format!("dr-fetch-miss-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let f = Fetcher::new(Cache::new(&root)).unwrap();
        let key = CacheKey::new(
            DbSource::PubTator,
            "http://127.0.0.1:1/unreachable",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        );
        assert!(f.get(&key).await.is_err(), "absence must look like error");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn get_fetches_and_caches_on_miss_and_rejects_error_status() {
        let root = std::env::temp_dir().join(format!("dr-fetch-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let f = Fetcher::new(Cache::new(&root)).unwrap();

        let url = serve_once("200 OK", r#"{"ok":true}"#).await;
        let key = CacheKey::today(DbSource::Hgnc, &url);
        let fresh = f.get(&key).await.unwrap();
        assert!(!fresh.from_cache);
        assert_eq!(fresh.body, r#"{"ok":true}"#);

        // Second call hits the cache even though `serve_once` has closed.
        let cached = f.get(&key).await.unwrap();
        assert!(cached.from_cache);
        assert_eq!(cached.body, r#"{"ok":true}"#);

        // Non-2xx returns FetchError::Status rather than caching an error page.
        let bad_url = serve_once("503 Service Unavailable", "down").await;
        let bad_key = CacheKey::today(DbSource::Hgnc, &bad_url);
        let err = f.get(&bad_key).await.unwrap_err();
        assert!(matches!(err, FetchError::Status { status: 503, .. }));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn post_json_fetches_caches_and_rejects_error_status() {
        let root = std::env::temp_dir().join(format!("dr-post-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let f = Fetcher::new(Cache::new(&root)).unwrap();

        let url = serve_once("200 OK", r#"{"data":{"target":null}}"#).await;
        let body = r#"{"query":"{ target { id } }"}"#;
        let key = CacheKey::today(DbSource::OpenTargets, format!("{url}:{body}"));
        let fresh = f.post_json(&key, &url, body).await.unwrap();
        assert!(!fresh.from_cache);
        assert_eq!(fresh.body, r#"{"data":{"target":null}}"#);

        let cached = f.post_json(&key, &url, body).await.unwrap();
        assert!(cached.from_cache);

        let bad_url = serve_once("400 Bad Request", "bad graphql").await;
        let bad_key = CacheKey::today(DbSource::OpenTargets, format!("{bad_url}:{body}"));
        let err = f.post_json(&bad_key, &bad_url, body).await.unwrap_err();
        assert!(matches!(err, FetchError::Status { status: 400, .. }));
        let _ = std::fs::remove_dir_all(&root);
    }
}
