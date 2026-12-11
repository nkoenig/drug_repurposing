//! A scratch cache for the made-up paper in `dr_survey::seed::example`.
#![allow(dead_code)]

use dr_sources::cache::Cache;
use dr_sources::http::{Fetcher, RetryPolicy};
pub use dr_survey::seed::example::*;

pub struct Scratch {
    pub cache: Cache,
    pub fetcher: Fetcher,
    pub dir: tempfile::TempDir,
}

pub fn scratch() -> Scratch {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path().join("cache"));
    let fetcher = Fetcher::with_retry_policy(cache.clone(), RetryPolicy::none()).unwrap();
    Scratch {
        cache,
        fetcher,
        dir,
    }
}
