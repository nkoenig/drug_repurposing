//! Transport, with the cache in front of it.
//!
//! Kept deliberately thin. Everything interesting — URL construction, parsing,
//! provenance — lives in modules that need no network and are fully tested
//! offline. This module is the part that cannot be exercised from a sandbox
//! with no egress, so it is small enough to read in one sitting.
//!
//! # Retries (`D-029`, resolving `OQ-11`)
//!
//! Every request is retried with exponential backoff on a transport failure or
//! a retryable status. Without that, a host refusing connections for a few
//! seconds turned into a hard `FAILED` benchmark entry: three runs of the same
//! 16-entry set on 2026-10-23 ran **0, 14 and 15** entries, every failure at
//! the first HGNC call, where a direct `curl` of the same URL returned 200.
//! Coverage depended on the weather, and the derived figures — negatives
//! scored, abstention rate — moved with it.
//!
//! Three properties this must not break:
//!
//! - **Invariant 4 is untouched.** A retry re-sends the same request under the
//!   same `(source, query, date)` cache key. Nothing about a retry changes what
//!   a response is filed as, and a failed attempt is never written to the cache.
//! - **A real answer is never retried.** 404 means "no such record" and is a
//!   result, not a failure; `openfda` depends on that. Only transport failures
//!   and the statuses in [`status_is_retryable`] are retried — plus a `200`
//!   with a zero-length body, which is the host answering with nothing
//!   (`OQ-17`). An unparseable *non-empty* body is not retried: that is
//!   [`FetchError::Malformed`] and almost certainly our bug.
//! - **No stale-cache fallback.** Serving yesterday's response because today's
//!   host is down would make a run's provenance silently disagree with its
//!   query date. If the host is unreachable, the run fails and says so.

use crate::cache::{Cache, CacheError, CacheKey, CachedResponse};
use dr_core::provenance::DbSource;
use std::fmt;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("http: {0}")]
    Http(#[from] reqwest::Error),
    #[error("{url} returned {status} after {attempts} attempt(s)")]
    Status {
        url: String,
        status: u16,
        attempts: u32,
    },
    /// Retryable transport failures that did not stop. Separate from
    /// [`FetchError::Http`] because the distinction is actionable: this one
    /// says the host was reachable-in-principle and we gave up, so a report
    /// carrying it is short of data rather than wrong about it (`D-029`).
    #[error("{url} unreachable after {attempts} attempt(s): {reason}")]
    Unavailable {
        url: String,
        attempts: u32,
        reason: String,
    },
    #[error(transparent)]
    Cache(#[from] CacheError),
    /// The request succeeded but the body is not what the endpoint promises —
    /// an HTML error page where JSON or mmCIF was expected, for instance.
    /// Distinct from a transport failure because the fix is different.
    #[error("{url} returned a body this client cannot use: {reason}")]
    Malformed { url: String, reason: String },
    /// A `200` with a zero-length body, after the retries (`OQ-17`).
    ///
    /// Deliberately separate from [`FetchError::Malformed`]. "The host
    /// answered with nothing" is the host's problem and is transient; "the
    /// host answered with something we cannot read" is very likely ours, and
    /// re-sending the same request four times cannot fix it. That is `D-029`'s
    /// "a 404 is an answer" argument run in the other direction.
    ///
    /// Found by `D-033`'s measurement run: BM-M032 died on
    /// `malformed JSON from SigCom LINCS: EOF while parsing a value at line 1
    /// column 0`, which is an empty body reaching a JSON parser, and the entry
    /// was simply absent from that run's coverage. Worse than it looked —
    /// [`crate::cache::Cache::put`] would have stored the empty string and
    /// [`crate::cache::Cache::get`] serves it back as a hit, so the failure
    /// was sticky for the whole of that cache date. Returning an error here
    /// means nothing is cached, because `get` and `post_json` only reach `put`
    /// on success.
    #[error("{url} returned an empty body after {attempts} attempt(s)")]
    EmptyBody { url: String, attempts: u32 },
    /// The body outgrew the limit the caller set, and reading stopped there.
    ///
    /// Only [`Fetcher::get_bytes`] sets a limit: a downloaded document is
    /// untrusted, and an unbounded read is a way for one URL to exhaust the
    /// disk or the memory of a run.
    #[error("{url} sent more than {limit} bytes; reading stopped")]
    TooLarge { url: String, limit: usize },
    /// A download was redirected somewhere [`Fetcher::get_bytes`] does not
    /// follow: a plain-http URL, a loopback, private or link-local address,
    /// or past [`MAX_DOWNLOAD_REDIRECTS`] hops.
    #[error("{url} redirected to a URL this client does not follow: {reason}")]
    RedirectRefused { url: String, reason: String },
}

/// Redirect hops a document download may take before it is refused.
pub const MAX_DOWNLOAD_REDIRECTS: usize = 5;

/// A body check run before anything is cached: `Err` names what is wrong with
/// the body, and the response becomes [`FetchError::Malformed`].
pub type BodyCheck<'a> = &'a (dyn Fn(&str) -> Result<(), String> + Send + Sync);

/// Why a document download may not be sent to `url`, or `None` when it may.
///
/// A downloaded document's URL comes from a third-party index and every
/// redirect after it from the host serving it, so neither is trusted to point
/// somewhere this machine should send a request: only `https`, and never a
/// loopback, private, link-local, unspecified or shared address, or a
/// `localhost` name. A public name that resolves to a private address is not
/// caught here.
pub fn refusal_to_download(url: &reqwest::Url) -> Option<String> {
    if url.scheme() != "https" {
        return Some(format!("scheme {} is not https", url.scheme()));
    }
    refusal_of_host(url.host_str().unwrap_or(""))
}

/// Why a request may not be sent to `host`, or `None`. The address half of
/// [`refusal_to_download`].
pub fn refusal_of_host(host: &str) -> Option<String> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() {
        return Some("no host".into());
    }
    let lower = host.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") {
        return Some(format!("{host} is this machine"));
    }
    let ip: std::net::IpAddr = host.parse().ok()?;
    let local = match ip {
        std::net::IpAddr::V4(v4) => ipv4_is_local(v4),
        std::net::IpAddr::V6(v6) => {
            let seg = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || (seg[0] & 0xfe00) == 0xfc00 // unique local
                || (seg[0] & 0xffc0) == 0xfe80 // link-local
                || v6.to_ipv4_mapped().is_some_and(ipv4_is_local)
        }
    };
    local.then(|| format!("{host} is a loopback, private or link-local address"))
}

fn ipv4_is_local(v4: std::net::Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // shared address space
}

/// The redirect policy for document downloads: [`refusal_to_download`] on
/// every hop, at most [`MAX_DOWNLOAD_REDIRECTS`] of them.
fn download_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > MAX_DOWNLOAD_REDIRECTS {
            return attempt.error(format!("more than {MAX_DOWNLOAD_REDIRECTS} redirects"));
        }
        match refusal_to_download(attempt.url()) {
            Some(why) => attempt.error(why),
            None => attempt.follow(),
        }
    })
}

/// Replace every spelling of `secret` a response could carry: as sent, in
/// any ASCII case, percent-encoded, JSON- or HTML-escaped.
pub fn scrub(body: &str, secret: &str) -> String {
    if secret.is_empty() {
        return body.to_string();
    }
    let mut forms: Vec<String> = vec![
        secret.to_string(),
        urlencoding::encode(secret).into_owned(),
        secret.replace('@', "%40"),
        secret.replace('@', "\\u0040"),
        secret.replace('@', "&#64;"),
        secret.replace('@', "&#x40;"),
    ];
    if let Ok(json) = serde_json::to_string(secret) {
        forms.push(json.trim_matches('"').to_string());
    }
    // Longest first, so a form that contains another is replaced whole.
    forms.sort_by_key(|f| std::cmp::Reverse(f.len()));
    forms.dedup();
    let mut out = body.to_string();
    for f in &forms {
        out = replace_ignoring_ascii_case(&out, f, "<redacted>");
    }
    out
}

fn replace_ignoring_ascii_case(haystack: &str, needle: &str, with: &str) -> String {
    // ASCII lower-casing keeps every byte offset, so a match in the lowered
    // copy is a match at the same offsets in the original.
    let lower = haystack.to_ascii_lowercase();
    let needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(haystack.len());
    let mut last = 0;
    for (i, _) in lower.match_indices(&needle) {
        out.push_str(&haystack[last..i]);
        out.push_str(with);
        last = i + needle.len();
    }
    out.push_str(&haystack[last..]);
    out
}

/// Statuses worth retrying: the host is saying "not now", not "no".
///
/// Deliberately excludes every other 4xx. A 404 is an answer — `openfda`
/// treats it as "this drug has no SPL label" — and retrying it would turn a
/// result into a delay. 400 and 422 mean the request itself is wrong, so
/// re-sending it unchanged cannot help.
pub fn status_is_retryable(status: u16) -> bool {
    matches!(
        status,
        408 // request timeout
        | 425 // too early
        | 429 // rate limited
        | 500 | 502 | 503 | 504 // server-side, transient by convention
    )
}

/// Transport failures worth retrying — no response was received, so the
/// request is not known to have been processed. All our requests are reads
/// (the only POST is an Open Targets GraphQL query), so re-sending is safe.
fn transport_is_retryable(e: &reqwest::Error) -> bool {
    // `is_builder` is a bug in our own URL construction; retrying hides it.
    !e.is_builder() && (e.is_timeout() || e.is_connect() || e.is_request())
}

/// How hard to try before reporting a source unreachable.
///
/// Backoff is plain exponential with no jitter, which is unusual and
/// deliberate: requests here are issued sequentially by one process, so there
/// is no fan-out to de-synchronise, and a deterministic schedule is one less
/// source of run-to-run variation in a project whose cache is keyed on
/// reproducibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Total attempts, including the first. `1` disables retrying.
    pub max_attempts: u32,
    /// Wait before the second attempt; doubles each time after.
    pub initial_backoff: Duration,
    /// Ceiling for any single wait, including a server's `Retry-After`.
    pub max_backoff: Duration,
}

impl Default for RetryPolicy {
    /// 4 attempts, waiting 0.5 s, 1 s then 2 s — 3.5 s of patience, which
    /// covers the HGNC refusals observed on 2026-10-23 without making a failed
    /// 16-entry run take appreciably longer to report.
    fn default() -> Self {
        Self {
            max_attempts: 4,
            initial_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(8),
        }
    }
}

impl RetryPolicy {
    /// No retrying: one attempt, and report whatever happened.
    pub const fn none() -> Self {
        Self {
            max_attempts: 1,
            initial_backoff: Duration::ZERO,
            max_backoff: Duration::ZERO,
        }
    }

    /// Wait after a failed `attempt` (1-based), capped at `max_backoff`.
    fn backoff_after(&self, attempt: u32) -> Duration {
        let shift = attempt.saturating_sub(1).min(16);
        self.initial_backoff
            .saturating_mul(1u32 << shift)
            .min(self.max_backoff)
    }
}

/// A server's `Retry-After`, in seconds. The HTTP-date form is not parsed; the
/// caller falls back to its own backoff, which is never worse than ignoring
/// the header entirely.
fn retry_after_seconds(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .map(Duration::from_secs)
}

/// Fetches URLs, consulting the cache first.
/// Request timeout for the REST sources this crate mostly speaks to.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct Fetcher {
    client: reqwest::Client,
    /// For a request whose URL carries something private: follows no
    /// redirect and sends no `Referer`, so the URL reaches its own host only.
    private_client: reqwest::Client,
    /// For downloading a document an index listed: redirects restricted by
    /// [`refusal_to_download`], no `Referer`.
    download_client: reqwest::Client,
    cache: Cache,
    retry: RetryPolicy,
    /// How much of a run came off disk and how much went to a host (`D-052`).
    ///
    /// Shared and atomic because a `Fetcher` is passed by reference through
    /// every layer and a run has no other place to put this. It answers two
    /// questions that have each cost real time: whether a long run is working
    /// or hung, and what fraction of a figure was live — `D-032`'s rule that a
    /// cross-date comparison measures retrieval drift and code change
    /// together, which previously had to be settled by counting files in
    /// `.dr-cache` by hand.
    traffic: Arc<Traffic>,
}

/// Cache hits and live fetches since a [`Fetcher`] was built.
#[derive(Debug, Default)]
struct Traffic {
    cache_hits: AtomicU64,
    live_fetches: AtomicU64,
    failures: AtomicU64,
    absent: AtomicU64,
    /// Live fetches that were runs of a command-line tool.
    tool_runs: AtomicU64,
    /// What failed, not just how often (`OQ-22`). A count cannot be chased:
    /// `D-052`'s counter reported `10 failed` on the generated set and no
    /// command could say which source or which query, which is the
    /// discarded-outcome class inside the instrument built to end it.
    failed: Mutex<FailureLog>,
}

/// A reading of a [`Fetcher`]'s traffic counters.
///
/// Taken as a snapshot and subtracted, so a caller can report one entry's
/// traffic rather than the whole run's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrafficCounts {
    pub cache_hits: u64,
    pub live_fetches: u64,
    /// Requests that did not produce a usable body. **A 404 is not one of
    /// these** — see `absent`.
    pub failures: u64,
    /// Requests the host answered by saying the record does not exist.
    ///
    /// Counted apart from `failures` because `D-029` already decided that **a
    /// 404 is an answer** — `openfda` depends on it, mapping one to
    /// `RegulatoryStatus::Unresolved`. Folding the two together made the
    /// instrument report a successful "no such drug" as a failure, which is
    /// `D-037`'s defect in a counter instead of a tally: the name asked a
    /// different question from the code (`OQ-22`).
    pub absent: u64,
}

impl TrafficCounts {
    pub const fn total(&self) -> u64 {
        self.cache_hits + self.live_fetches
    }

    /// Traffic since `earlier`. Saturating, so a counter read out of order
    /// reports zero rather than a wrapped figure.
    pub const fn since(&self, earlier: Self) -> Self {
        Self {
            cache_hits: self.cache_hits.saturating_sub(earlier.cache_hits),
            live_fetches: self.live_fetches.saturating_sub(earlier.live_fetches),
            failures: self.failures.saturating_sub(earlier.failures),
            absent: self.absent.saturating_sub(earlier.absent),
        }
    }

    /// Share of requests served from disk, or `None` when there were none.
    ///
    /// `None` rather than 0.0: a run that made no request is not a run whose
    /// cache missed everything, which is `D-023`'s rule about a zero from a
    /// measurement never taken.
    pub fn cache_hit_rate(&self) -> Option<f64> {
        (self.total() > 0).then(|| self.cache_hits as f64 / self.total() as f64)
    }
}

impl fmt::Display for TrafficCounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} request(s): {} cached, {} live",
            self.total(),
            self.cache_hits,
            self.live_fetches
        )?;
        if self.absent > 0 {
            write!(f, ", {} absent", self.absent)?;
        }
        if self.failures > 0 {
            write!(f, ", {} failed", self.failures)?;
        }
        Ok(())
    }
}

/// What a live fetch that produced no usable body actually was (`OQ-22`).
///
/// Four states rather than a message, because `D-029` already split these
/// classes by **who owns the fix** and the counter threw that distinction
/// away. The split is the point: one of these is not a failure at all, one is
/// the host's problem, and two are ours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// The host answered, and the answer is that there is no such record.
    ///
    /// **Not a failure.** `D-029`: "a 404 is an answer, which `openfda`
    /// depends on" — it maps one to `RegulatoryStatus::Unresolved`, which is a
    /// result about the compound. Counted in [`TrafficCounts::absent`].
    NoSuchRecord,
    /// The host was reachable in principle and we gave up inside the retry
    /// budget. A report carrying this is **short of data rather than wrong
    /// about it**, so it costs coverage and never correctness.
    HostRefused,
    /// The host rejected the request itself — a 4xx that is not a 404.
    ///
    /// `D-029` calls this our own bug and never retries it. It is the one
    /// state that should make a reader go and look at the URL.
    RequestRejected { status: u16 },
    /// A response arrived and this client cannot use it: an HTML error page
    /// where JSON was expected, or an empty `200` that outlasted its retries.
    BodyUnusable,
}

impl FailureKind {
    /// Classify a [`FetchError`].
    pub fn of(error: &FetchError) -> Self {
        match error {
            FetchError::Status { status: 404, .. } => Self::NoSuchRecord,
            FetchError::Status { status, .. } => {
                if status_is_retryable(*status) {
                    Self::HostRefused
                } else {
                    Self::RequestRejected { status: *status }
                }
            }
            FetchError::Unavailable { .. } | FetchError::RedirectRefused { .. } => {
                Self::HostRefused
            }
            FetchError::EmptyBody { .. }
            | FetchError::Malformed { .. }
            | FetchError::TooLarge { .. } => Self::BodyUnusable,
            FetchError::Http(_) | FetchError::Cache(_) => Self::BodyUnusable,
        }
    }

    /// Whether this outcome is a statement about the world rather than about
    /// the run. Only [`FailureKind::NoSuchRecord`] is.
    pub const fn is_an_answer(&self) -> bool {
        matches!(self, Self::NoSuchRecord)
    }

    /// Whether our own request or client is the likely cause.
    pub const fn is_probably_ours(&self) -> bool {
        matches!(self, Self::RequestRejected { .. } | Self::BodyUnusable)
    }
}

impl fmt::Display for FailureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchRecord => write!(f, "no such record (404, an answer)"),
            Self::HostRefused => write!(f, "host refused"),
            Self::RequestRejected { status } => {
                write!(f, "request rejected ({status}, likely ours)")
            }
            Self::BodyUnusable => write!(f, "body unusable (likely ours)"),
        }
    }
}

/// One live fetch that produced no usable body, with enough to go and look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedRequest {
    pub source: DbSource,
    pub url: String,
    pub kind: FailureKind,
    pub attempts: u32,
}

impl fmt::Display for FailedRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {} — {}", self.source, self.kind, self.url)?;
        if self.attempts > 1 {
            write!(f, " (after {} attempts)", self.attempts)?;
        }
        Ok(())
    }
}

/// The failed requests of a run, bounded.
///
/// Bounded because a cohort-scale run must not accumulate one string per
/// request, and `dropped` is carried rather than silently truncating: a list
/// that has lost entries and does not say so is the defect this whole type
/// exists to fix.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FailureLog {
    recorded: Vec<FailedRequest>,
    dropped: u64,
}

/// How many failed requests one [`Fetcher`] keeps the identity of.
const FAILURE_LOG_CAPACITY: usize = 256;

impl FailureLog {
    pub fn record(&mut self, failure: FailedRequest) {
        if self.recorded.len() < FAILURE_LOG_CAPACITY {
            self.recorded.push(failure);
        } else {
            self.dropped += 1;
        }
    }

    pub fn entries(&self) -> &[FailedRequest] {
        &self.recorded
    }

    /// Failures recorded after `earlier` was taken, so a caller can report one
    /// benchmark entry's failures. Mirrors [`TrafficCounts::since`].
    pub fn since(&self, earlier: &Self) -> Self {
        let from = earlier.recorded.len().min(self.recorded.len());
        Self {
            recorded: self.recorded[from..].to_vec(),
            dropped: self.dropped.saturating_sub(earlier.dropped),
        }
    }

    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn is_empty(&self) -> bool {
        self.recorded.is_empty() && self.dropped == 0
    }

    /// The failures that are not answers — the ones worth a reader's time.
    pub fn worth_reporting(&self) -> impl Iterator<Item = &FailedRequest> {
        self.recorded.iter().filter(|f| !f.kind.is_an_answer())
    }

    /// How many records each source said it does not have.
    ///
    /// Reported next to the count because the count alone invites the reading
    /// that a source is broken. These are answers, and for `openfda` an
    /// answer of "no such label" is a compound resolving to
    /// `RegulatoryStatus::Unresolved` — a result, and `OQ-18`'s population.
    pub fn absent_by_source(&self) -> std::collections::BTreeMap<String, usize> {
        let mut by = std::collections::BTreeMap::new();
        for f in self.recorded.iter().filter(|f| f.kind.is_an_answer()) {
            *by.entry(format!("{:?}", f.source)).or_insert(0) += 1;
        }
        by
    }
}

/// How [`Fetcher::send_retrying_as`] reads a successful body.
#[derive(Debug, Clone, Copy)]
enum BodyMode {
    Text,
    /// Raw bytes, stopping with [`FetchError::TooLarge`] past `limit`.
    Bytes {
        limit: usize,
    },
}

enum Body {
    Text(String),
    Bytes(Vec<u8>),
}

impl Body {
    fn is_blank(&self) -> bool {
        match self {
            Self::Text(t) => t.trim().is_empty(),
            Self::Bytes(b) => b.is_empty(),
        }
    }
}

async fn read_body(
    mut resp: reqwest::Response,
    mode: BodyMode,
    url: &str,
) -> Result<Body, FetchError> {
    match mode {
        BodyMode::Text => Ok(Body::Text(resp.text().await.map_err(FetchError::Http)?)),
        BodyMode::Bytes { limit } => {
            let too_large = || FetchError::TooLarge {
                url: url.to_string(),
                limit,
            };
            if resp.content_length().is_some_and(|n| n > limit as u64) {
                return Err(too_large());
            }
            let mut out = Vec::new();
            while let Some(chunk) = resp.chunk().await.map_err(FetchError::Http)? {
                if out.len() + chunk.len() > limit {
                    return Err(too_large());
                }
                out.extend_from_slice(&chunk);
            }
            Ok(Body::Bytes(out))
        }
    }
}

/// Replace `url` with `shown` in an error, so a URL carrying a credential or
/// a contact address never reaches a message, a log or a report.
fn with_url_shown_as(error: FetchError, shown: &str) -> FetchError {
    let shown = shown.to_string();
    match error {
        FetchError::Http(e) => FetchError::Http(e.without_url()),
        FetchError::Status {
            status, attempts, ..
        } => FetchError::Status {
            url: shown,
            status,
            attempts,
        },
        // A transport error's text can quote the URL, so it is replaced.
        FetchError::Unavailable { attempts, .. } => FetchError::Unavailable {
            url: shown,
            attempts,
            reason: "transport failure; detail withheld because the request URL carries a \
                     contact address"
                .to_string(),
        },
        FetchError::Malformed { reason, .. } => FetchError::Malformed { url: shown, reason },
        FetchError::EmptyBody { attempts, .. } => FetchError::EmptyBody {
            url: shown,
            attempts,
        },
        FetchError::TooLarge { limit, .. } => FetchError::TooLarge { url: shown, limit },
        FetchError::RedirectRefused { .. } => FetchError::RedirectRefused {
            url: shown,
            reason: "detail withheld because the request URL carries a contact address".into(),
        },
        FetchError::Cache(c) => FetchError::Cache(c),
    }
}

impl Fetcher {
    pub fn new(cache: Cache) -> Result<Self, FetchError> {
        Self::with_retry_policy(cache, RetryPolicy::default())
    }

    /// As [`Fetcher::new`] with an explicit [`RetryPolicy`] — used by tests,
    /// which must not spend the default 3.5 s of backoff proving that a
    /// failure is reported.
    pub fn with_retry_policy(cache: Cache, retry: RetryPolicy) -> Result<Self, FetchError> {
        Self::with_timeout(cache, retry, DEFAULT_TIMEOUT)
    }

    /// As [`Fetcher::with_retry_policy`] with an explicit request timeout.
    ///
    /// [`DEFAULT_TIMEOUT`] suits the REST sources this crate mostly speaks to
    /// and is far too short for a model call, which runs in minutes. A timeout
    /// that fires is indistinguishable from a host refusing, so the retry
    /// policy would then spend three more attempts on a request that was going
    /// to succeed.
    pub fn with_timeout(
        cache: Cache,
        retry: RetryPolicy,
        timeout: Duration,
    ) -> Result<Self, FetchError> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::ACCEPT,
            reqwest::header::HeaderValue::from_static("application/json"),
        );
        let builder = || {
            reqwest::Client::builder()
                // NCBI and EBI ask for an identifying agent; be honest about who we are.
                .user_agent(concat!("dr-sources/", env!("CARGO_PKG_VERSION")))
                .default_headers(headers.clone())
                .timeout(timeout)
        };
        let client = builder().build()?;
        let private_client = builder()
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .build()?;
        let download_client = builder()
            .redirect(download_redirects())
            .referer(false)
            .build()?;
        Ok(Self {
            client,
            private_client,
            download_client,
            cache,
            retry,
            traffic: Arc::new(Traffic::default()),
        })
    }

    pub fn cache(&self) -> &Cache {
        &self.cache
    }

    pub fn retry_policy(&self) -> RetryPolicy {
        self.retry
    }

    /// Send `make()` until it yields a body, a non-retryable failure, or the
    /// policy runs out. `make` builds a fresh request per attempt rather than
    /// cloning one, so there is no way for a retry to re-send a partially
    /// consumed body.
    async fn send_retrying<F>(&self, url: &str, make: F) -> Result<String, FetchError>
    where
        F: Fn() -> reqwest::RequestBuilder,
    {
        match self.send_retrying_as(url, BodyMode::Text, make).await?.0 {
            Body::Text(t) => Ok(t),
            Body::Bytes(_) => unreachable!("text mode returns text"),
        }
    }

    /// [`Fetcher::send_retrying`] with the body read as `mode` asks, and the
    /// URL the body came from after any redirects.
    async fn send_retrying_as<F>(
        &self,
        url: &str,
        mode: BodyMode,
        make: F,
    ) -> Result<(Body, String), FetchError>
    where
        F: Fn() -> reqwest::RequestBuilder,
    {
        let mut attempt: u32 = 1;
        loop {
            let wait = match make().send().await {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        // A body-read failure is not retried: the request was
                        // processed and re-sending it answers a different
                        // question than "did this work".
                        let final_url = resp.url().to_string();
                        let body = read_body(resp, mode, url).await?;
                        // An empty `200` is retried (`OQ-17`). Restricted to
                        // 200 on purpose: a `204 No Content` is an answer and
                        // its empty body is the answer, so retrying it would
                        // be the mistake `status_is_retryable` avoids.
                        if status.as_u16() != 200 || !body.is_blank() {
                            return Ok((body, final_url));
                        }
                        if attempt >= self.retry.max_attempts {
                            return Err(FetchError::EmptyBody {
                                url: url.to_string(),
                                attempts: attempt,
                            });
                        }
                        self.retry.backoff_after(attempt)
                    } else {
                        let code = status.as_u16();
                        if !status_is_retryable(code) || attempt >= self.retry.max_attempts {
                            return Err(FetchError::Status {
                                url: url.to_string(),
                                status: code,
                                attempts: attempt,
                            });
                        }
                        retry_after_seconds(resp.headers())
                            .map(|d| d.min(self.retry.max_backoff))
                            .unwrap_or_else(|| self.retry.backoff_after(attempt))
                    }
                }
                Err(e) => {
                    if e.is_redirect() {
                        let reason = std::error::Error::source(&e)
                            .map_or_else(|| "redirect refused".to_string(), |s| s.to_string());
                        return Err(FetchError::RedirectRefused {
                            url: url.to_string(),
                            reason,
                        });
                    }
                    if !transport_is_retryable(&e) {
                        return Err(FetchError::Http(e));
                    }
                    if attempt >= self.retry.max_attempts {
                        return Err(FetchError::Unavailable {
                            url: url.to_string(),
                            attempts: attempt,
                            reason: e.to_string(),
                        });
                    }
                    self.retry.backoff_after(attempt)
                }
            };
            tokio::time::sleep(wait).await;
            attempt += 1;
        }
    }

    /// Return the cached body for `key` if present, otherwise fetch `key.query`
    /// as a GET URL and store it.
    ///
    /// The returned [`CachedResponse`] always carries the provenance for the
    /// query, whichever path it took.
    pub async fn get(&self, key: &CacheKey) -> Result<CachedResponse, FetchError> {
        if let Some(hit) = self.cache.get(key)? {
            self.traffic.cache_hits.fetch_add(1, Ordering::Relaxed);
            return Ok(hit);
        }
        self.traffic.live_fetches.fetch_add(1, Ordering::Relaxed);
        let body = self
            .send_retrying(&key.query, || self.client.get(&key.query))
            .await
            .inspect_err(|e| self.record_failure(key, &key.query, e))?;
        Ok(self.cache.put(key, &body)?)
    }

    /// As [`Fetcher::get`], asking for `accept` instead of JSON. Europe PMC's
    /// full-text endpoint answers a JSON-only `Accept` with 406.
    pub async fn get_accepting(
        &self,
        key: &CacheKey,
        accept: &'static str,
    ) -> Result<CachedResponse, FetchError> {
        if let Some(hit) = self.cache.get(key)? {
            self.traffic.cache_hits.fetch_add(1, Ordering::Relaxed);
            return Ok(hit);
        }
        self.traffic.live_fetches.fetch_add(1, Ordering::Relaxed);
        let body = self
            .send_retrying(&key.query, || {
                self.client
                    .get(&key.query)
                    .header(reqwest::header::ACCEPT, accept)
            })
            .await
            .inspect_err(|e| self.record_failure(key, &key.query, e))?;
        Ok(self.cache.put(key, &body)?)
    }

    /// As [`Fetcher::get`], refusing a body `check` rejects before it can be
    /// cached, and asking for `accept` when given.
    ///
    /// For an endpoint that can answer `200` with something other than an
    /// answer (an error object, an HTML page): caching that body would serve
    /// the failure back as a hit for the rest of the cache date.
    pub async fn get_checked(
        &self,
        key: &CacheKey,
        accept: Option<&'static str>,
        check: BodyCheck<'_>,
    ) -> Result<CachedResponse, FetchError> {
        if let Some(hit) = self.cache.get(key)? {
            self.traffic.cache_hits.fetch_add(1, Ordering::Relaxed);
            check(&hit.body).map_err(|reason| FetchError::Malformed {
                url: key.query.clone(),
                reason,
            })?;
            return Ok(hit);
        }
        self.traffic.live_fetches.fetch_add(1, Ordering::Relaxed);
        let body = self
            .send_retrying(&key.query, || {
                let req = self.client.get(&key.query);
                match accept {
                    Some(a) => req.header(reqwest::header::ACCEPT, a),
                    None => req,
                }
            })
            .await
            .and_then(|body| {
                check(&body).map_err(|reason| FetchError::Malformed {
                    url: key.query.clone(),
                    reason,
                })?;
                Ok(body)
            })
            .inspect_err(|e| self.record_failure(key, &key.query, e))?;
        Ok(self.cache.put(key, &body)?)
    }

    /// As [`Fetcher::get`], for a request URL that carries something which
    /// must stay out of the cache, the failure log and every error message.
    ///
    /// `key.query` names the request on its own and is what is stored, logged
    /// and reported; `url` is only sent. Every spelling of `secret` is
    /// scrubbed from the body ([`scrub`]) before it is checked or cached, so a
    /// service that echoes it back cannot write it to disk, and a body `check`
    /// rejects is never cached. Unpaywall is the reason: it requires a contact
    /// address on every request, and that address goes to Unpaywall and
    /// nowhere else.
    ///
    /// Sent with no redirects followed and no `Referer`: a redirect would
    /// carry the URL, secret included, to whichever host the response names,
    /// and file that host's answer under this key. A `3xx` is
    /// [`FetchError::Unavailable`].
    pub async fn get_keyed_privately(
        &self,
        key: &CacheKey,
        url: &str,
        secret: &str,
        check: BodyCheck<'_>,
    ) -> Result<CachedResponse, FetchError> {
        if let Some(hit) = self.cache.get(key)? {
            self.traffic.cache_hits.fetch_add(1, Ordering::Relaxed);
            check(&hit.body).map_err(|reason| FetchError::Malformed {
                url: key.query.clone(),
                reason,
            })?;
            return Ok(hit);
        }
        self.traffic.live_fetches.fetch_add(1, Ordering::Relaxed);
        let body = self
            .send_retrying(url, || self.private_client.get(url))
            .await
            .map_err(|e| match e {
                FetchError::Status {
                    status, attempts, ..
                } if (300..400).contains(&status) => FetchError::Unavailable {
                    url: key.query.clone(),
                    attempts,
                    reason: format!("answered {status} (a redirect, which is not followed)"),
                },
                e => with_url_shown_as(e, &key.query),
            })
            .map(|body| scrub(&body, secret))
            .and_then(|body| {
                check(&body).map_err(|reason| FetchError::Malformed {
                    url: key.query.clone(),
                    reason,
                })?;
                Ok(body)
            })
            .inspect_err(|e| self.record_failure(key, &key.query, e))?;
        Ok(self.cache.put(key, &body)?)
    }

    /// Download `url` as raw bytes, at most `limit` of them, **without
    /// caching**.
    ///
    /// For documents whose bytes are not what is kept: a PDF is converted to
    /// text and the text is cached under its own key (see [`Fetcher::cached`]
    /// and [`Fetcher::store`]), so the bytes are needed once and never stored.
    /// Retried and counted as [`Fetcher::get`] is, and recorded under `source`
    /// when it fails.
    ///
    /// Returns the bytes and the URL they came from after redirects, which is
    /// the provenance of anything read from them. Redirects are followed only
    /// as [`refusal_to_download`] allows, and no `Referer` is sent.
    pub async fn get_bytes(
        &self,
        source: &DbSource,
        url: &str,
        accept: &'static str,
        limit: usize,
    ) -> Result<(Vec<u8>, String), FetchError> {
        self.traffic.live_fetches.fetch_add(1, Ordering::Relaxed);
        let key = CacheKey::today(source.clone(), url);
        let (body, final_url) = self
            .send_retrying_as(url, BodyMode::Bytes { limit }, || {
                self.download_client
                    .get(url)
                    .header(reqwest::header::ACCEPT, accept)
            })
            .await
            .inspect_err(|e| self.record_failure(&key, url, e))?;
        Ok((
            match body {
                Body::Bytes(b) => b,
                Body::Text(t) => t.into_bytes(),
            },
            final_url,
        ))
    }

    /// The cached body for `key`, counted as a cache hit, or `None`.
    ///
    /// For a payload this crate derives rather than downloads -- the text of
    /// a PDF -- where [`Fetcher::get`]'s fetch-on-miss does not apply.
    pub fn cached(&self, key: &CacheKey) -> Result<Option<CachedResponse>, FetchError> {
        let hit = self.cache.get(key)?;
        if hit.is_some() {
            self.traffic.cache_hits.fetch_add(1, Ordering::Relaxed);
        }
        Ok(hit)
    }

    /// Store a derived payload under `key`. The other half of
    /// [`Fetcher::cached`].
    pub fn store(&self, key: &CacheKey, body: &str) -> Result<CachedResponse, FetchError> {
        Ok(self.cache.put(key, body)?)
    }

    /// A reading made by running a command-line tool rather than fetching a
    /// URL, counted as a live fetch so a run's traffic says it was not a
    /// replay (`D-032`).
    pub fn count_tool_run(&self) {
        self.traffic.live_fetches.fetch_add(1, Ordering::Relaxed);
        self.traffic.tool_runs.fetch_add(1, Ordering::Relaxed);
    }

    /// How many of the live fetches were runs of a command-line tool and
    /// not requests to a host.
    pub fn tool_runs(&self) -> u64 {
        self.traffic.tool_runs.load(Ordering::Relaxed)
    }

    /// A command-line tool run that produced no usable reading, counted and
    /// logged as a failure with the tool's name where a URL would be.
    pub fn record_tool_failure(&self, key: &CacheKey, tool: &str) {
        self.traffic.failures.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut log) = self.traffic.failed.lock() {
            log.record(FailedRequest {
                source: key.source.clone(),
                url: format!("{tool} (command-line tool)"),
                kind: FailureKind::BodyUnusable,
                attempts: 1,
            });
        }
    }

    /// Classify a failed live fetch and keep its identity (`OQ-22`).
    ///
    /// A 404 lands in `absent` and not in `failures`, because `D-029` decided
    /// it is an answer. Every other class is a failure and is recorded with
    /// its source and URL, so a run that is short of data can say what it is
    /// short of without a second run to find out.
    fn record_failure(&self, key: &CacheKey, url: &str, error: &FetchError) {
        let kind = FailureKind::of(error);
        if kind.is_an_answer() {
            self.traffic.absent.fetch_add(1, Ordering::Relaxed);
        } else {
            self.traffic.failures.fetch_add(1, Ordering::Relaxed);
        }
        let attempts = match error {
            FetchError::Status { attempts, .. }
            | FetchError::Unavailable { attempts, .. }
            | FetchError::EmptyBody { attempts, .. } => *attempts,
            _ => 1,
        };
        if let Ok(mut log) = self.traffic.failed.lock() {
            log.record(FailedRequest {
                source: key.source.clone(),
                url: url.to_string(),
                kind,
                attempts,
            });
        }
    }

    /// What failed, with identities. See [`FailureLog::since`] to scope it.
    pub fn failures(&self) -> FailureLog {
        self.traffic
            .failed
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default()
    }

    /// Cache hits and live fetches so far.
    ///
    /// Subtract two readings to get one entry's traffic; see
    /// [`TrafficCounts::since`].
    pub fn traffic(&self) -> TrafficCounts {
        TrafficCounts {
            cache_hits: self.traffic.cache_hits.load(Ordering::Relaxed),
            live_fetches: self.traffic.live_fetches.load(Ordering::Relaxed),
            failures: self.traffic.failures.load(Ordering::Relaxed),
            absent: self.traffic.absent.load(Ordering::Relaxed),
        }
    }

    /// Return the cached body for `key` if present, otherwise POST `json_body`
    /// to `url` (e.g. Open Targets GraphQL) and store the response under `key`.
    pub async fn post_json(
        &self,
        key: &CacheKey,
        url: &str,
        json_body: &str,
    ) -> Result<CachedResponse, FetchError> {
        self.post_json_with_headers(key, url, json_body, &[]).await
    }

    /// As [`Fetcher::post_json`], with extra request headers.
    ///
    /// Headers are deliberately **not** part of the cache key: `key.query` has
    /// to identify the request on its own. Services that authenticate by header
    /// are the reason this exists, and a credential must never be able to reach
    /// a cache path — two machines with different keys asking the same question
    /// are asking the same question.
    pub async fn post_json_with_headers(
        &self,
        key: &CacheKey,
        url: &str,
        json_body: &str,
        headers: &[(&str, String)],
    ) -> Result<CachedResponse, FetchError> {
        if let Some(hit) = self.cache.get(key)? {
            self.traffic.cache_hits.fetch_add(1, Ordering::Relaxed);
            return Ok(hit);
        }
        self.traffic.live_fetches.fetch_add(1, Ordering::Relaxed);
        let body = self
            .send_retrying(url, || {
                let mut req = self
                    .client
                    .post(url)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(json_body.to_string());
                for (name, value) in headers {
                    req = req.header(*name, value);
                }
                req
            })
            .await
            .inspect_err(|e| self.record_failure(key, url, e))?;
        Ok(self.cache.put(key, &body)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::scratch;
    use chrono::NaiveDate;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// A test policy that retries as the default does but without the waiting,
    /// so a test proves the *behaviour* rather than the wall clock.
    const FAST: RetryPolicy = RetryPolicy {
        max_attempts: 3,
        initial_backoff: Duration::ZERO,
        max_backoff: Duration::ZERO,
    };

    /// Serves a scripted sequence of responses and counts requests. Once the
    /// script runs out the last entry repeats, so `[(503, ..)]` is "always
    /// 503" and `[(503, ..), (200, ..)]` is "fails once, then works".
    ///
    /// Counting is the point: "did this retry" and "did this give up" are
    /// invisible in the returned value and only observable at the server.
    async fn serve_script(
        script: Vec<(&'static str, &'static str, &'static str)>,
    ) -> (String, Arc<AtomicUsize>) {
        assert!(!script.is_empty());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&hits);
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let n = counter.fetch_add(1, Ordering::SeqCst);
                let (status_line, extra_headers, body) = script[n.min(script.len() - 1)];
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\n\
                     {extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });
        (format!("http://{addr}/test"), hits)
    }

    #[tokio::test]
    async fn a_cached_entry_is_served_without_a_request() {
        // The whole point: a second run of a case does not re-query, and the
        // provenance it reports is the ORIGINAL query date, not today. The URL
        // here is deliberately unreachable -- if the cache were bypassed this
        // test would fail rather than quietly hit the network.
        let (_tmp, root) = scratch("fetch-test");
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
    }

    #[tokio::test]
    async fn a_miss_against_an_unreachable_host_is_an_error_not_a_silent_empty() {
        let (_tmp, root) = scratch("fetch-miss");
        let f = Fetcher::with_retry_policy(Cache::new(&root), RetryPolicy::none()).unwrap();
        let key = CacheKey::new(
            DbSource::PubTator,
            "http://127.0.0.1:1/unreachable",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        );
        assert!(f.get(&key).await.is_err(), "absence must look like error");
    }

    #[tokio::test]
    async fn get_fetches_and_caches_on_miss() {
        let (_tmp, root) = scratch("fetch-live");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();

        let (url, hits) = serve_script(vec![("200 OK", "", r#"{"ok":true}"#)]).await;
        let key = CacheKey::today(DbSource::Hgnc, &url);
        let fresh = f.get(&key).await.unwrap();
        assert!(!fresh.from_cache);
        assert_eq!(fresh.body, r#"{"ok":true}"#);
        assert_eq!(hits.load(Ordering::SeqCst), 1, "no retry on success");

        // Second call hits the cache rather than the server.
        let cached = f.get(&key).await.unwrap();
        assert!(cached.from_cache);
        assert_eq!(cached.body, r#"{"ok":true}"#);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_transient_503_is_retried_and_the_run_survives_it() {
        // This is `OQ-11` in miniature. Before `D-029` the first 503 ended the
        // entry, and a benchmark run's coverage depended on which second it
        // started in.
        let (_tmp, root) = scratch("retry-503");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();
        let (url, hits) = serve_script(vec![
            ("503 Service Unavailable", "", "down"),
            ("200 OK", "", r#"{"ok":true}"#),
        ])
        .await;
        let key = CacheKey::today(DbSource::Hgnc, &url);

        let got = f.get(&key).await.expect("second attempt succeeds");
        assert_eq!(got.body, r#"{"ok":true}"#);
        assert_eq!(hits.load(Ordering::SeqCst), 2, "exactly one retry");
    }

    #[tokio::test]
    async fn a_status_that_never_clears_is_reported_with_its_attempt_count() {
        let (_tmp, root) = scratch("retry-exhaust");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();
        let (url, hits) = serve_script(vec![("503 Service Unavailable", "", "down")]).await;
        let key = CacheKey::today(DbSource::Hgnc, &url);

        let err = f.get(&key).await.unwrap_err();
        assert!(
            matches!(
                err,
                FetchError::Status {
                    status: 503,
                    attempts: 3,
                    ..
                }
            ),
            "{err}"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 3, "tried exactly max_attempts");
    }

    #[tokio::test]
    async fn an_empty_200_is_retried_and_the_run_survives_it() {
        // `OQ-17`. SigCom LINCS answered BM-M032 with a 200 and a zero-length
        // body during `D-033`'s measurement run; the JSON parser reported
        // "EOF while parsing a value at line 1 column 0" and the entry was
        // dropped from that run's coverage, moving the generated-set
        // denominator for a reason that had nothing to do with the code under
        // test.
        let (_tmp, root) = scratch("retry-empty");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();
        let (url, hits) =
            serve_script(vec![("200 OK", "", ""), ("200 OK", "", r#"{"ok":true}"#)]).await;
        let key = CacheKey::today(DbSource::SigComLincs, &url);

        let got = f.get(&key).await.expect("second attempt answers");
        assert_eq!(got.body, r#"{"ok":true}"#);
        assert_eq!(hits.load(Ordering::SeqCst), 2, "exactly one retry");
    }

    #[tokio::test]
    async fn an_empty_200_that_never_clears_is_an_error_and_is_never_cached() {
        // The second half matters more than the first. `Cache::put` writes
        // whatever it is handed and `Cache::get` serves a zero-length file
        // back as a hit, so caching one empty body would make the failure
        // permanent for that cache date -- a transient outage frozen into the
        // provenance record. `get` reaches `put` only on success, so the error
        // is what keeps the cache clean; this asserts it stays that way.
        let (_tmp, root) = scratch("retry-empty-exhaust");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();
        let (url, hits) = serve_script(vec![("200 OK", "", "")]).await;
        let key = CacheKey::today(DbSource::SigComLincs, &url);

        let err = f.get(&key).await.unwrap_err();
        assert!(
            matches!(err, FetchError::EmptyBody { attempts: 3, .. }),
            "{err}"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 3, "tried exactly max_attempts");
        assert!(
            !f.cache().path_for(&key).exists(),
            "an empty body must not be cached: it would be served as a hit              for the rest of the day"
        );
    }

    #[tokio::test]
    async fn a_non_empty_body_we_cannot_parse_is_not_retried() {
        // The other side of the `OQ-17` line. An HTML error page where JSON
        // was expected is `Malformed` at the caller, and re-sending the same
        // request cannot change it -- that is `D-029`'s "a 400 is our own bug"
        // argument. Only *nothing* is treated as weather.
        let (_tmp, root) = scratch("retry-html");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();
        let (url, hits) = serve_script(vec![("200 OK", "", "<html>error</html>")]).await;
        let key = CacheKey::today(DbSource::SigComLincs, &url);

        let got = f.get(&key).await.expect("a body is a body");
        assert_eq!(got.body, "<html>error</html>");
        assert_eq!(hits.load(Ordering::SeqCst), 1, "no retry");
    }

    #[tokio::test]
    async fn a_404_is_an_answer_and_is_never_retried() {
        // `openfda` reads 404 as "this drug has no SPL label" and falls back.
        // Retrying it would turn a result into three times the latency and
        // still produce the same answer.
        let (_tmp, root) = scratch("retry-404");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();
        let (url, hits) = serve_script(vec![("404 Not Found", "", "no such record")]).await;
        let key = CacheKey::today(DbSource::OpenFda, &url);

        let err = f.get(&key).await.unwrap_err();
        assert!(
            matches!(
                err,
                FetchError::Status {
                    status: 404,
                    attempts: 1,
                    ..
                }
            ),
            "{err}"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1, "404 must not be retried");
    }

    #[tokio::test]
    async fn a_malformed_request_is_not_retried_either() {
        let (_tmp, root) = scratch("retry-400");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();
        let (url, hits) = serve_script(vec![("400 Bad Request", "", "bad graphql")]).await;
        let body = r#"{"query":"{ target { id } }"}"#;
        let key = CacheKey::today(DbSource::OpenTargets, format!("{url}:{body}"));

        let err = f.post_json(&key, &url, body).await.unwrap_err();
        assert!(
            matches!(err, FetchError::Status { status: 400, .. }),
            "{err}"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1, "our bug, not theirs");
    }

    #[tokio::test]
    async fn a_refused_connection_is_retried_then_reported_unavailable() {
        let (_tmp, root) = scratch("retry-refused");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();
        let key = CacheKey::today(DbSource::Hgnc, "http://127.0.0.1:1/unreachable");

        let err = f.get(&key).await.unwrap_err();
        match err {
            FetchError::Unavailable { attempts, .. } => assert_eq!(attempts, 3),
            other => panic!("expected Unavailable, got {other}"),
        }
    }

    #[tokio::test]
    async fn a_failed_fetch_is_never_written_to_the_cache() {
        // Invariant 4 says a response is filed under `(source, query, date)`.
        // An error page filed there would be served to every later run as
        // though it were the answer.
        let (_tmp, root) = scratch("retry-nocache");
        let cache = Cache::new(&root);
        let f = Fetcher::with_retry_policy(cache.clone(), FAST).unwrap();
        let (url, _) = serve_script(vec![("503 Service Unavailable", "", "down")]).await;
        let key = CacheKey::today(DbSource::Hgnc, &url);

        assert!(f.get(&key).await.is_err());
        assert!(
            cache.get(&key).unwrap().is_none(),
            "a failure must leave no cache entry"
        );
    }

    #[tokio::test]
    async fn post_json_fetches_and_caches() {
        let (_tmp, root) = scratch("post-live");
        let f = Fetcher::with_retry_policy(Cache::new(&root), FAST).unwrap();

        let (url, _) = serve_script(vec![("200 OK", "", r#"{"data":{"target":null}}"#)]).await;
        let body = r#"{"query":"{ target { id } }"}"#;
        let key = CacheKey::today(DbSource::OpenTargets, format!("{url}:{body}"));
        let fresh = f.post_json(&key, &url, body).await.unwrap();
        assert!(!fresh.from_cache);
        assert_eq!(fresh.body, r#"{"data":{"target":null}}"#);

        let cached = f.post_json(&key, &url, body).await.unwrap();
        assert!(cached.from_cache);
    }

    #[test]
    fn backoff_doubles_and_is_capped() {
        let p = RetryPolicy {
            max_attempts: 8,
            initial_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(2),
        };
        assert_eq!(p.backoff_after(1), Duration::from_millis(500));
        assert_eq!(p.backoff_after(2), Duration::from_secs(1));
        assert_eq!(p.backoff_after(3), Duration::from_secs(2));
        // Capped, and a large attempt number must not overflow the shift.
        assert_eq!(p.backoff_after(60), Duration::from_secs(2));
    }

    #[test]
    fn the_default_policy_waits_three_and_a_half_seconds_in_total() {
        // Stated as a test because it is the number that decides whether a
        // transient refusal is survivable, and it should not drift silently.
        let p = RetryPolicy::default();
        let total: Duration = (1..p.max_attempts).map(|a| p.backoff_after(a)).sum();
        assert_eq!(total, Duration::from_millis(3500));
        assert_eq!(RetryPolicy::none().max_attempts, 1);
    }

    #[test]
    fn retry_after_is_read_in_seconds_and_an_http_date_is_declined() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(reqwest::header::RETRY_AFTER, "7".parse().unwrap());
        assert_eq!(retry_after_seconds(&h), Some(Duration::from_secs(7)));

        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::RETRY_AFTER,
            "Wed, 21 Oct 2026 07:28:00 GMT".parse().unwrap(),
        );
        assert_eq!(retry_after_seconds(&h), None, "falls back to our backoff");

        assert_eq!(
            retry_after_seconds(&reqwest::header::HeaderMap::new()),
            None
        );
    }

    #[tokio::test]
    async fn a_server_asking_us_to_wait_is_obeyed_within_the_cap() {
        let (_tmp, root) = scratch("retry-after");
        let f = Fetcher::with_retry_policy(
            Cache::new(&root),
            RetryPolicy {
                max_attempts: 2,
                initial_backoff: Duration::ZERO,
                // A hostile or confused `Retry-After: 3600` must not stall a run.
                max_backoff: Duration::from_millis(10),
            },
        )
        .unwrap();
        let (url, hits) = serve_script(vec![
            (
                "429 Too Many Requests",
                "Retry-After: 3600\r\n",
                "slow down",
            ),
            ("200 OK", "", r#"{"ok":true}"#),
        ])
        .await;
        let key = CacheKey::today(DbSource::Hgnc, &url);

        let started = std::time::Instant::now();
        let got = f.get(&key).await.expect("retried after the 429");
        assert_eq!(got.body, r#"{"ok":true}"#);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "Retry-After must be capped by max_backoff, waited {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn only_not_now_statuses_are_retried() {
        for s in [408, 425, 429, 500, 502, 503, 504] {
            assert!(status_is_retryable(s), "{s} should be retried");
        }
        for s in [200, 301, 400, 401, 403, 404, 410, 422, 451] {
            assert!(!status_is_retryable(s), "{s} must not be retried");
        }
    }

    use crate::test_support::{Seeded, serve, serve_raw};

    fn fast(name: &str) -> (Seeded, Fetcher) {
        let s = Seeded::new(name);
        let f = Fetcher::with_retry_policy(s.cache.clone(), FAST).unwrap();
        (s, f)
    }

    #[test]
    fn the_counters_say_absent_and_failed_only_when_there_were_some() {
        let t = TrafficCounts {
            cache_hits: 1,
            live_fetches: 3,
            failures: 1,
            absent: 1,
        };
        assert_eq!(
            t.to_string(),
            "4 request(s): 1 cached, 3 live, 1 absent, 1 failed"
        );
    }

    #[test]
    fn each_failure_kind_says_who_owns_the_fix() {
        assert_eq!(
            FailureKind::NoSuchRecord.to_string(),
            "no such record (404, an answer)"
        );
        assert_eq!(FailureKind::HostRefused.to_string(), "host refused");
        assert_eq!(
            FailureKind::RequestRejected { status: 400 }.to_string(),
            "request rejected (400, likely ours)"
        );
        assert_eq!(
            FailureKind::BodyUnusable.to_string(),
            "body unusable (likely ours)"
        );
        let once = FailedRequest {
            source: DbSource::Hgnc,
            url: "http://h/x".into(),
            kind: FailureKind::HostRefused,
            attempts: 1,
        };
        assert_eq!(once.to_string(), "Hgnc: host refused — http://h/x");
        let thrice = FailedRequest {
            attempts: 3,
            ..once
        };
        assert!(thrice.to_string().ends_with(" (after 3 attempts)"));
    }

    #[tokio::test]
    async fn a_url_we_built_wrong_is_not_retried_and_is_ours() {
        // `is_builder` is our bug: retrying it would hide it behind a delay.
        let (s, f) = fast("builder");
        let key = CacheKey::today(DbSource::Hgnc, "not a url");
        let err = f.get(&key).await.unwrap_err();
        assert!(matches!(err, FetchError::Http(_)), "{err}");
        assert_eq!(FailureKind::of(&err), FailureKind::BodyUnusable);
        let log = f.failures();
        assert_eq!(log.entries()[0].attempts, 1);
        assert!(log.entries()[0].kind.is_probably_ours());
        assert!(s.cache.get(&key).unwrap().is_none());
    }

    #[test]
    fn a_cache_failure_is_classified_as_ours() {
        let err = FetchError::Cache(CacheError::Io {
            path: "/x".into(),
            source: std::io::Error::other("disk full"),
        });
        assert_eq!(FailureKind::of(&err), FailureKind::BodyUnusable);
    }

    #[test]
    fn a_shown_url_replaces_the_real_one_in_every_error() {
        let shown = "unpaywall:10.1/x";
        let secret = "http://h/v2/10.1/x?email=someone@example.org";
        let cases = [
            FetchError::Status {
                url: secret.into(),
                status: 503,
                attempts: 4,
            },
            FetchError::Unavailable {
                url: secret.into(),
                attempts: 4,
                reason: format!("error sending request for url ({secret})"),
            },
            FetchError::Malformed {
                url: secret.into(),
                reason: "html".into(),
            },
            FetchError::EmptyBody {
                url: secret.into(),
                attempts: 4,
            },
            FetchError::TooLarge {
                url: secret.into(),
                limit: 8,
            },
        ];
        for err in cases {
            let kind = FailureKind::of(&err);
            let scrubbed = with_url_shown_as(err, shown);
            let text = scrubbed.to_string();
            assert!(!text.contains("someone"), "{text}");
            assert!(text.contains(shown), "{text}");
            assert_eq!(FailureKind::of(&scrubbed), kind, "the class survives");
        }
        let cache = FetchError::Cache(CacheError::Io {
            path: "/x".into(),
            source: std::io::Error::other("disk full"),
        });
        assert!(matches!(
            with_url_shown_as(cache, shown),
            FetchError::Cache(_)
        ));
    }

    #[tokio::test]
    async fn a_transport_error_on_a_private_request_carries_no_address() {
        let (s, f) = fast("private-transport");
        let key = CacheKey::today(DbSource::Other("unpaywall".into()), "unpaywall:10.1/x");
        let err = f
            .get_keyed_privately(
                &key,
                "http://127.0.0.1:1/v2/x?email=someone@example.org",
                "someone@example.org",
                &|_| Ok(()),
            )
            .await
            .unwrap_err();
        let shown = format!("{err} {err:?}");
        assert!(!shown.contains("someone"), "{shown}");
        assert!(
            matches!(err, FetchError::Unavailable { attempts: 3, .. }),
            "{err}"
        );
        // A builder error's text can quote the URL too; it is stripped.
        let err = f
            .get_keyed_privately(
                &key,
                "someone@example.org is not a url",
                "someone@example.org",
                &|_| Ok(()),
            )
            .await
            .unwrap_err();
        assert!(matches!(err, FetchError::Http(_)), "{err}");
        assert!(!format!("{err}").contains("someone"), "{err}");
        drop(s);
    }

    #[tokio::test]
    async fn a_private_request_with_no_secret_caches_the_body_as_sent() {
        let (root, _) = serve(vec![("200 OK", "", r#"{"ok":true}"#.into())]).await;
        let (s, f) = fast("private-no-secret");
        let key = CacheKey::today(DbSource::Hgnc, "hgnc:x");
        let got = f
            .get_keyed_privately(&key, &format!("{root}/x"), "", &|_| Ok(()))
            .await
            .unwrap();
        assert_eq!(got.body, r#"{"ok":true}"#);
        assert_eq!(s.cache.get(&key).unwrap().unwrap().body, r#"{"ok":true}"#);
        assert!(
            f.get_keyed_privately(&key, "unused", "", &|_| Ok(()))
                .await
                .unwrap()
                .from_cache
        );
    }

    #[tokio::test]
    async fn a_download_returns_its_bytes_and_is_never_cached() {
        let (root, seen) = serve(vec![("200 OK", "", "%PDF-1.4 bytes".into())]).await;
        let (s, f) = fast("bytes");
        let url = format!("{root}/paper.pdf");
        let got = f
            .get_bytes(&DbSource::Hgnc, &url, "application/pdf", 1024)
            .await
            .unwrap();
        assert_eq!(got.0, b"%PDF-1.4 bytes");
        assert_eq!(
            got.1, url,
            "no redirect, so the bytes came from the URL asked"
        );
        assert!(
            seen.requests()[0]
                .to_ascii_lowercase()
                .contains("accept: application/pdf")
        );
        assert_eq!(f.traffic().live_fetches, 1);
        assert!(
            s.cache
                .get(&CacheKey::today(DbSource::Hgnc, &url))
                .unwrap()
                .is_none(),
            "the bytes are needed once and never stored"
        );
    }

    #[tokio::test]
    async fn a_download_over_its_declared_limit_stops_before_reading() {
        let (root, _) = serve(vec![("200 OK", "", "x".repeat(64))]).await;
        let (_s, f) = fast("bytes-declared");
        let url = format!("{root}/big.pdf");
        let err = f
            .get_bytes(&DbSource::Hgnc, &url, "application/pdf", 16)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FetchError::TooLarge { limit: 16, .. }),
            "{err}"
        );
        assert!(err.to_string().contains("more than 16 bytes"));
        let log = f.failures();
        let failed = &log.entries()[0];
        assert_eq!(failed.source, DbSource::Hgnc);
        assert_eq!(failed.url, url);
        assert_eq!(failed.kind, FailureKind::BodyUnusable);
    }

    #[tokio::test]
    async fn a_download_with_no_declared_length_is_cut_off_at_its_limit() {
        // Chunked, so the limit is enforced while reading, not from a header.
        let chunk = "x".repeat(10);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n\
             a\r\n{chunk}\r\na\r\n{chunk}\r\na\r\n{chunk}\r\n0\r\n\r\n"
        );
        let (root, _) = serve_raw(vec![resp.clone()]).await;
        let (_s, f) = fast("bytes-chunked");
        let err = f
            .get_bytes(&DbSource::Hgnc, &format!("{root}/x"), "*/*", 16)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FetchError::TooLarge { limit: 16, .. }),
            "{err}"
        );

        // Under the limit, every chunk arrives.
        let (root, _) = serve_raw(vec![resp]).await;
        let got = f
            .get_bytes(&DbSource::Hgnc, &format!("{root}/x"), "*/*", 64)
            .await
            .unwrap();
        assert_eq!(got.0.len(), 30);
    }

    #[tokio::test]
    async fn an_empty_download_is_retried_like_any_empty_200() {
        let (root, seen) = serve(vec![("200 OK", "", String::new())]).await;
        let (_s, f) = fast("bytes-empty");
        let err = f
            .get_bytes(&DbSource::Hgnc, &format!("{root}/x"), "*/*", 64)
            .await
            .unwrap_err();
        assert!(
            matches!(err, FetchError::EmptyBody { attempts: 3, .. }),
            "{err}"
        );
        assert_eq!(seen.hits(), 3);
        assert_eq!(f.failures().entries()[0].attempts, 3);
    }

    #[tokio::test]
    async fn a_derived_payload_is_stored_and_read_back_as_a_hit() {
        let (_s, f) = fast("store");
        assert_eq!(f.retry_policy(), FAST);
        let key = CacheKey::today(DbSource::Other("free-copy-text".into()), "https://x/p.pdf");
        assert!(f.cached(&key).unwrap().is_none());
        assert_eq!(f.traffic().cache_hits, 0, "a miss is not a hit");
        let stored = f.store(&key, "Results").unwrap();
        assert!(!stored.from_cache);
        let hit = f.cached(&key).unwrap().unwrap();
        assert_eq!(hit.body, "Results");
        assert_eq!(f.traffic().cache_hits, 1);
        assert_eq!(f.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn extra_headers_are_sent_and_never_reach_the_cache_key() {
        let (root, seen) = serve(vec![("200 OK", "", r#"{"ok":true}"#.into())]).await;
        let (s, f) = fast("headers");
        let key = CacheKey::today(DbSource::Other("anthropic".into()), "model:request-body");
        f.post_json_with_headers(
            &key,
            &format!("{root}/v1/messages"),
            r#"{"q":1}"#,
            &[("x-api-key", "sk-test-not-a-key".to_string())],
        )
        .await
        .unwrap();
        let req = seen.requests()[0].to_ascii_lowercase();
        assert!(req.contains("x-api-key: sk-test-not-a-key"), "{req}");
        assert!(req.contains("content-type: application/json"), "{req}");
        assert!(req.ends_with(r#"{"q":1}"#), "{req}");
        assert!(!key.relative_path().to_string_lossy().contains("sk-test"));
        assert!(s.cache.get(&key).unwrap().is_some());
    }
}
