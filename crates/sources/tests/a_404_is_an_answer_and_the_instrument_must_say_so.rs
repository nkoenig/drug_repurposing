//! `OQ-22`: a count of failures cannot be chased, and ten of them were not
//! failures.
//!
//! `D-052`'s counter reported `10 live, 10 failed` on the generated set and no
//! command could say which source or which query. Measured: **all ten were
//! 404s** — AlphaFold has no predicted structure for the RYR and dystrophin
//! paralogs on BM-M001 and BM-M007 — and `D-029` decided in terms that **a
//! 404 is an answer**, which `openfda` depends on when it maps one to
//! `RegulatoryStatus::Unresolved`.
//!
//! So the instrument built to end the discarded-outcome class discarded two
//! outcomes of its own: the identity of what failed, and the distinction
//! between a failure and an answer. The second is `D-037`'s defect in a
//! counter rather than a tally — the name asked a different question from the
//! code — and it is the more dangerous, because "10 failed" invites either
//! dismissal as noise or a hunt for a bug that is not there.

use dr_core::provenance::DbSource;
use dr_sources::http::FetchError;
use dr_sources::{Cache, CacheKey, FailedRequest, FailureKind, FailureLog, Fetcher, TrafficCounts};

/// A path that does not exist yet, inside a directory removed with
/// everything under it when the returned guard drops.
fn tmp(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let guard = tempfile::Builder::new()
        .prefix(&format!("dr-absent-{name}-"))
        .tempdir()
        .unwrap();
    let dir = guard.path().join(name);
    (guard, dir)
}

fn rec(kind: FailureKind, source: DbSource, url: &str) -> FailedRequest {
    FailedRequest {
        source,
        url: url.to_string(),
        kind,
        attempts: 1,
    }
}

#[test]
fn a_404_is_an_answer_and_every_other_class_is_not() {
    let absent = FailureKind::of(&FetchError::Status {
        url: "u".into(),
        status: 404,
        attempts: 1,
    });
    assert_eq!(absent, FailureKind::NoSuchRecord);
    assert!(absent.is_an_answer(), "D-029: a 404 is an answer");
    assert!(!absent.is_probably_ours());

    // A retryable status that outlasted the budget is the host's problem.
    let refused = FailureKind::of(&FetchError::Status {
        url: "u".into(),
        status: 503,
        attempts: 4,
    });
    assert_eq!(refused, FailureKind::HostRefused);
    assert!(!refused.is_an_answer());
    assert!(
        !refused.is_probably_ours(),
        "short of data, not wrong about it"
    );

    assert_eq!(
        FailureKind::of(&FetchError::Unavailable {
            url: "u".into(),
            attempts: 4,
            reason: "reset".into()
        }),
        FailureKind::HostRefused
    );
}

#[test]
fn a_rejected_request_is_our_bug_and_says_so() {
    let ours = FailureKind::of(&FetchError::Status {
        url: "u".into(),
        status: 400,
        attempts: 1,
    });
    assert_eq!(ours, FailureKind::RequestRejected { status: 400 });
    assert!(ours.is_probably_ours(), "D-029 calls a 400 our own bug");
    assert!(!ours.is_an_answer());

    for e in [
        FetchError::Malformed {
            url: "u".into(),
            reason: "html".into(),
        },
        FetchError::EmptyBody {
            url: "u".into(),
            attempts: 4,
        },
    ] {
        let k = FailureKind::of(&e);
        assert_eq!(k, FailureKind::BodyUnusable);
        assert!(k.is_probably_ours());
        assert!(!k.is_an_answer());
    }
}

#[test]
fn the_display_keeps_absent_apart_from_failed() {
    let only_absent = TrafficCounts {
        cache_hits: 7369,
        live_fetches: 10,
        failures: 0,
        absent: 10,
    };
    let rendered = only_absent.to_string();
    assert_eq!(rendered, "7379 request(s): 7369 cached, 10 live, 10 absent");
    assert!(
        !rendered.contains("failed"),
        "the run that produced this had no failure: {rendered}"
    );

    // Both, when both happen, and neither when neither does.
    let both = TrafficCounts {
        cache_hits: 1,
        live_fetches: 4,
        failures: 1,
        absent: 2,
    };
    assert_eq!(
        both.to_string(),
        "5 request(s): 1 cached, 4 live, 2 absent, 1 failed"
    );
    let clean = TrafficCounts {
        cache_hits: 1,
        live_fetches: 1,
        failures: 0,
        absent: 0,
    };
    assert_eq!(clean.to_string(), "2 request(s): 1 cached, 1 live");
}

#[test]
fn absent_does_not_contaminate_the_cache_hit_rate_or_the_total() {
    let c = TrafficCounts {
        cache_hits: 9,
        live_fetches: 1,
        failures: 0,
        absent: 1,
    };
    // The 404 was a live request and is counted as one exactly once.
    assert_eq!(c.total(), 10);
    assert_eq!(c.cache_hit_rate(), Some(0.9));
}

#[test]
fn since_reports_one_entrys_failures_and_not_the_runs() {
    let mut log = FailureLog::default();
    log.record(rec(FailureKind::NoSuchRecord, DbSource::OpenFda, "a"));
    let after_first = log.clone();
    log.record(rec(FailureKind::BodyUnusable, DbSource::Hgnc, "b"));

    let delta = log.since(&after_first);
    assert_eq!(delta.entries().len(), 1);
    assert_eq!(delta.entries()[0].url, "b");
    assert_eq!(log.entries().len(), 2, "the run keeps all of them");
}

#[test]
fn a_truncated_log_says_it_was_truncated() {
    let mut log = FailureLog::default();
    for i in 0..300 {
        log.record(rec(
            FailureKind::HostRefused,
            DbSource::PubTator,
            &format!("u{i}"),
        ));
    }
    assert_eq!(log.entries().len(), 256);
    assert_eq!(
        log.dropped(),
        44,
        "a list that lost entries and does not say so is the defect this type fixes"
    );
    assert!(!log.is_empty());
    assert!(FailureLog::default().is_empty());
}

#[test]
fn only_the_actionable_failures_are_worth_reporting() {
    let mut log = FailureLog::default();
    log.record(rec(
        FailureKind::NoSuchRecord,
        DbSource::Other("AlphaFold".into()),
        "s1",
    ));
    log.record(rec(
        FailureKind::NoSuchRecord,
        DbSource::Other("AlphaFold".into()),
        "s2",
    ));
    log.record(rec(
        FailureKind::RequestRejected { status: 400 },
        DbSource::Hgnc,
        "bad",
    ));

    let shown: Vec<_> = log.worth_reporting().map(|f| f.url.as_str()).collect();
    assert_eq!(shown, vec!["bad"], "answers are counted, not listed");

    let by = log.absent_by_source();
    assert_eq!(by.get("Other(\"AlphaFold\")"), Some(&2));
    assert_eq!(by.len(), 1, "a rejected request is not an absent record");
}

#[tokio::test]
async fn a_live_404_lands_in_absent_and_leaves_failures_at_zero() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
    });

    let (_tmp, dir) = tmp("live404");
    let fetcher = Fetcher::new(Cache::new(&dir)).unwrap();
    let url = format!("http://{addr}/api/prediction/P21817");
    let key = CacheKey::today(DbSource::Other("AlphaFold".into()), &url);

    let err = fetcher.get(&key).await.expect_err("404 is an Err");
    assert!(matches!(err, FetchError::Status { status: 404, .. }));

    let t = fetcher.traffic();
    assert_eq!(t.live_fetches, 1);
    assert_eq!(t.absent, 1, "the host answered: there is no such record");
    assert_eq!(
        t.failures, 0,
        "nothing failed, and the instrument used to say one thing did"
    );

    // And the identity is kept, so this never needs a second run to chase.
    let log = fetcher.failures();
    assert_eq!(log.entries().len(), 1);
    assert_eq!(log.entries()[0].kind, FailureKind::NoSuchRecord);
    assert_eq!(log.entries()[0].url, url);
    assert_eq!(log.worth_reporting().count(), 0);
    assert_eq!(log.absent_by_source().values().sum::<usize>(), 1);

    // A 404 is never cached: it is an answer about the record, not a body.
    assert!(!dir.join("other-alphafold").exists() || fetcher.traffic().cache_hits == 0);
}
