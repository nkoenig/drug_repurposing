//! A query cache that carries its own provenance.
//!
//! Invariant 4: every external query is stored with its result and the date it
//! was made, so a case is reproducible and auditable months later. The cache
//! key *is* `(source, query, date)`, and reading from the cache yields the
//! [`Provenance`] for whatever you got — you cannot hold the payload without
//! also holding where and when it came from.
//!
//! Deliberately a filesystem cache, not SQLite. The evidence store and the
//! HTTP cache are different problems: this one wants to be inspectable with
//! `cat`, diffable, and trivially deletable per-source. See decision D-012.

use chrono::{DateTime, NaiveDate, Utc};
use dr_core::Provenance;
use dr_core::provenance::DbSource;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("cache io at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Identifies one external query on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheKey {
    pub source: DbSource,
    /// The full request, canonicalized enough that the same question hashes
    /// the same way. For HTTP this is the URL.
    pub query: String,
    pub date: NaiveDate,
}

impl CacheKey {
    pub fn new(source: DbSource, query: impl Into<String>, date: NaiveDate) -> Self {
        Self {
            source,
            query: query.into(),
            date,
        }
    }

    /// Today's query against `source`.
    pub fn today(source: DbSource, query: impl Into<String>) -> Self {
        Self::new(source, query, Utc::now().date_naive())
    }

    fn source_slug(&self) -> String {
        match &self.source {
            DbSource::Other(name) => format!("other-{}", slugify(name)),
            other => slugify(&format!("{other:?}")),
        }
    }

    fn digest(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.query.as_bytes());
        format!("{:x}", h.finalize())[..32].to_string()
    }

    /// Relative path this key occupies under the cache root.
    pub fn relative_path(&self) -> PathBuf {
        PathBuf::from(self.source_slug())
            .join(self.date.format("%Y-%m-%d").to_string())
            .join(format!("{}.json", self.digest()))
    }
}

fn slugify(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// What came back, and the provenance that must travel with it.
#[derive(Debug, Clone, PartialEq)]
pub struct CachedResponse {
    pub body: String,
    pub provenance: Provenance,
    /// False when this was fetched fresh rather than read from disk. Useful in
    /// tests and for reporting how much of a case was served from cache.
    pub from_cache: bool,
}

/// A content-addressed cache rooted at a directory.
#[derive(Debug, Clone)]
pub struct Cache {
    root: PathBuf,
}

impl Cache {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path_for(&self, key: &CacheKey) -> PathBuf {
        self.root.join(key.relative_path())
    }

    /// Provenance for a payload obtained under `key`.
    ///
    /// Always [`Provenance::Database`] — a database read is a database read.
    /// Turning a retrieved record into a `Primary` claim requires an actual
    /// citation, which is a separate step and a separate type.
    pub fn provenance_for(key: &CacheKey) -> Provenance {
        let queried: DateTime<Utc> = key
            .date
            .and_hms_opt(0, 0, 0)
            .expect("midnight is a valid time")
            .and_utc();
        Provenance::database(key.source.clone(), key.query.clone(), queried)
    }

    pub fn get(&self, key: &CacheKey) -> Result<Option<CachedResponse>, CacheError> {
        let path = self.path_for(key);
        match fs::read_to_string(&path) {
            Ok(body) => Ok(Some(CachedResponse {
                body,
                provenance: Self::provenance_for(key),
                from_cache: true,
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(CacheError::Io { path, source }),
        }
    }

    pub fn put(&self, key: &CacheKey, body: &str) -> Result<CachedResponse, CacheError> {
        let path = self.path_for(key);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| CacheError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        fs::write(&path, body).map_err(|source| CacheError::Io {
            path: path.clone(),
            source,
        })?;
        Ok(CachedResponse {
            body: body.to_string(),
            provenance: Self::provenance_for(key),
            from_cache: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::EvidenceTier;

    fn tmp() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "dr-cache-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&p);
        p
    }

    fn key() -> CacheKey {
        CacheKey::new(
            DbSource::PubTator,
            "https://example.invalid/relations?e1=%40GENE_CDKL2",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        )
    }

    #[test]
    fn the_date_is_part_of_the_path() {
        let rel = key().relative_path();
        let s = rel.to_string_lossy();
        assert!(s.contains("2026-10-17"), "got {s}");
        assert!(s.starts_with("pubtator"), "got {s}");
    }

    #[test]
    fn the_same_query_on_a_different_day_is_a_different_entry() {
        let mut later = key();
        later.date = NaiveDate::from_ymd_opt(2026, 10, 18).unwrap();
        assert_ne!(key().relative_path(), later.relative_path());
    }

    #[test]
    fn different_queries_do_not_collide() {
        let mut other = key();
        other.query = "https://example.invalid/relations?e1=%40GENE_ADSS2".into();
        assert_ne!(key().relative_path(), other.relative_path());
    }

    #[test]
    fn a_payload_cannot_be_held_without_its_query_date() {
        let c = Cache::new(tmp());
        let stored = c.put(&key(), r#"[{"type":"associate"}]"#).unwrap();
        assert!(!stored.from_cache);
        assert_eq!(stored.provenance.tier(), EvidenceTier::Database);
        assert!(stored.provenance.citation().contains("2026-10-17"));

        let read = c.get(&key()).unwrap().expect("should be present");
        assert!(read.from_cache);
        assert_eq!(read.body, stored.body);
        assert_eq!(read.provenance, stored.provenance);
        let _ = fs::remove_dir_all(c.root());
    }

    #[test]
    fn a_miss_is_none_not_an_error() {
        let c = Cache::new(tmp());
        assert!(c.get(&key()).unwrap().is_none());
    }

    #[test]
    fn cached_reads_are_never_primary() {
        // A retrieval is a database read. Promotion to a cited claim is a
        // separate step with a separate type. See invariant 2.
        assert_eq!(Cache::provenance_for(&key()).tier(), EvidenceTier::Database);
    }

    fn scratch(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("dr-cache-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        let _ = fs::remove_file(&p);
        p
    }

    #[test]
    fn a_named_source_gets_its_own_slugged_directory() {
        let k = CacheKey::new(
            DbSource::Other("AlphaFold+Foldseek".into()),
            "q",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        );
        assert!(
            k.relative_path()
                .starts_with("other-alphafold-foldseek/2026-10-17"),
            "{:?}",
            k.relative_path()
        );
    }

    #[test]
    fn an_unreadable_entry_is_an_error_not_a_miss() {
        // A miss would send the run back to the network and file a second
        // answer for the same day; an entry that exists and cannot be read
        // has to stop the run instead.
        let root = scratch("unreadable");
        let c = Cache::new(&root);
        fs::create_dir_all(c.path_for(&key())).unwrap();
        let err = c.get(&key()).unwrap_err();
        let CacheError::Io { path, .. } = &err;
        assert_eq!(path, &c.path_for(&key()));
        assert!(err.to_string().starts_with("cache io at"), "{err}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_cache_root_that_is_a_file_cannot_be_written_and_says_where() {
        let root = scratch("root-is-a-file");
        fs::write(&root, "not a directory").unwrap();
        let err = Cache::new(&root).put(&key(), "[]").unwrap_err();
        let CacheError::Io { path, .. } = &err;
        assert!(path.starts_with(&root), "{path:?}");
        assert_ne!(
            path,
            &Cache::new(&root).path_for(&key()),
            "the parent failed"
        );
        let _ = fs::remove_file(root);
    }

    #[test]
    fn an_entry_path_taken_by_a_directory_cannot_be_written() {
        let root = scratch("entry-is-a-dir");
        let c = Cache::new(&root);
        fs::create_dir_all(c.path_for(&key())).unwrap();
        let err = c.put(&key(), "[]").unwrap_err();
        let CacheError::Io { path, .. } = &err;
        assert_eq!(path, &c.path_for(&key()));
        let _ = fs::remove_dir_all(root);
    }
}
