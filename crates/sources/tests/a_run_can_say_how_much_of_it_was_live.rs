//! `D-052`: how much of a run came off disk, and whether it is still moving.
//!
//! Two questions that have each cost real time in this project and had no
//! instrument:
//!
//! 1. **Is a long run working or hung?** A live benchmark arm prints nothing
//!    for one to two hours. The only available check was counting files in
//!    `.dr-cache` by hand, which is how `D-032`'s fully-cold run was
//!    eventually diagnosed — and, on 2026-11-06, how a perfectly healthy run
//!    came to be reported as stalled.
//! 2. **How much of a figure was live?** `D-032`'s rule is that a cross-date
//!    comparison measures retrieval drift and code change together. Deciding
//!    whether a comparison is clean needs the cache-hit share, which nothing
//!    recorded.
//!
//! `OQ-21` asked what the output should be for before reaching for a logging
//! framework. These counters are the half that needs no dependency.

use dr_core::provenance::DbSource;
use dr_sources::{Cache, CacheKey, Fetcher, TrafficCounts};

/// A path that does not exist yet, inside a directory removed with
/// everything under it when the returned guard drops.
fn tmp(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix(&format!("dr-traffic-{name}-"))
        .tempdir()
        .unwrap();
    let dir = guard.path().join(name);
    (guard, dir)
}

#[tokio::test]
async fn a_cache_hit_is_counted_as_a_hit_and_not_as_a_fetch() {
    let (_tmp, dir) = tmp("hit");
    let cache = Cache::new(&dir);
    let key = CacheKey::today(DbSource::Hgnc, "https://example.invalid/one");
    cache.put(&key, r#"{"ok":true}"#).unwrap();

    let fetcher = Fetcher::new(cache).unwrap();
    assert_eq!(fetcher.traffic(), TrafficCounts::default());

    let before = fetcher.traffic();
    let resp = fetcher.get(&key).await.expect("served from disk");
    assert!(resp.from_cache);

    let t = fetcher.traffic().since(before);
    assert_eq!(t.cache_hits, 1);
    assert_eq!(t.live_fetches, 0);
    assert_eq!(t.failures, 0);
    assert_eq!(t.total(), 1);
    assert_eq!(t.cache_hit_rate(), Some(1.0));
}

/// A host that cannot be reached is a live attempt **and** a failure.
///
/// Both counters move, because "we tried and could not" is not the same claim
/// as "we did not try" — `D-023`'s rule, and `FetchError::Unavailable` exists
/// for the same reason: a report carrying one is short of data rather than
/// wrong about it.
#[tokio::test]
async fn an_unreachable_host_counts_as_a_live_attempt_and_a_failure() {
    use dr_sources::http::RetryPolicy;

    let (_tmp, dir) = tmp("miss");
    // No backoff: this test proves a counter moves, not that backoff works.
    let fetcher = Fetcher::with_retry_policy(Cache::new(&dir), RetryPolicy::none()).unwrap();
    let key = CacheKey::today(DbSource::Hgnc, "http://127.0.0.1:1/nothing-listens-here");

    let before = fetcher.traffic();
    assert!(fetcher.get(&key).await.is_err());

    let t = fetcher.traffic().since(before);
    assert_eq!(t.live_fetches, 1);
    assert_eq!(t.cache_hits, 0);
    assert_eq!(t.failures, 1);
    assert_eq!(t.cache_hit_rate(), Some(0.0));
}

/// A run that made no request is not a run whose cache missed everything.
///
/// `D-023`'s rule applied to a rate: `None` rather than `0.0`, so a report
/// cannot print "0% cached" for a stage that never ran.
#[test]
fn no_requests_has_no_hit_rate_rather_than_a_zero_one() {
    let t = TrafficCounts::default();
    assert_eq!(t.total(), 0);
    assert_eq!(t.cache_hit_rate(), None);

    let some = TrafficCounts {
        cache_hits: 0,
        live_fetches: 4,
        failures: 0,
        absent: 0,
    };
    assert_eq!(some.cache_hit_rate(), Some(0.0));
}

/// Per-entry traffic is a difference of two readings, so one entry's figure is
/// not the whole run's.
#[test]
fn subtracting_two_readings_gives_one_entrys_traffic() {
    let before = TrafficCounts {
        cache_hits: 100,
        live_fetches: 20,
        failures: 1,
        absent: 0,
    };
    let after = TrafficCounts {
        cache_hits: 140,
        live_fetches: 25,
        failures: 1,
        absent: 0,
    };
    let d = after.since(before);
    assert_eq!(d.cache_hits, 40);
    assert_eq!(d.live_fetches, 5);
    assert_eq!(d.failures, 0);
    assert_eq!(d.total(), 45);

    // Read out of order, the answer is zero and not a wrapped u64.
    let backwards = before.since(after);
    assert_eq!(backwards, TrafficCounts::default());
}

/// The line a reader sees names both populations, never a bare total.
#[test]
fn the_display_form_separates_cached_from_live() {
    let t = TrafficCounts {
        cache_hits: 37,
        live_fetches: 3,
        failures: 0,
        absent: 0,
    };
    let s = t.to_string();
    assert!(s.contains("40 request(s)"), "{s}");
    assert!(s.contains("37 cached"), "{s}");
    assert!(s.contains("3 live"), "{s}");
    // Silent about failures when there are none, loud when there are.
    assert!(!s.contains("failed"), "{s}");

    let f = TrafficCounts { failures: 2, ..t };
    assert!(f.to_string().contains("2 failed"), "{}", f.to_string());
}
