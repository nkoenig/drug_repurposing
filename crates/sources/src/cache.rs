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

/// Lowercase hex, two characters a byte.
///
/// Written out because `sha2` 0.11 returns a `hybrid_array::Array`, which does
/// not implement `LowerHex`; `format!("{:x}", ..)` compiled until that bump and
/// does not now. The encoding must stay byte-for-byte what it was: this feeds
/// [`CacheKey::digest`], so a different string is a different cache key, and
/// every response already on disk under invariant 4 would be unreachable
/// without one byte of it changing. The test below pins it to a real file.
pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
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
        hex_lower(&h.finalize())[..32].to_string()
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

/// Distinguishes this process's temporary files from each other.
static PUT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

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
        // Written whole and renamed into place, so a concurrent reader never
        // sees a partly written file: `get` serves a truncated one as a hit,
        // and an empty one as a hit with no body. Two runs side by side, or
        // two processes, fetch the same query on the same day routinely.
        let tmp = path.with_extension(format!(
            "{}.{}.tmp",
            std::process::id(),
            PUT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::write(&tmp, body).map_err(|source| CacheError::Io {
            path: tmp.clone(),
            source,
        })?;
        fs::rename(&tmp, &path).map_err(|source| CacheError::Io {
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
    /// The cache key is the first 32 characters of the lowercase SHA-256 hex
    /// of the query, and this pins that encoding to a response already on
    /// disk: `.dr-cache/hgnc/2026-10-18/0a6a9ac6dbc31c26dc43f8937b219455.json`
    /// is the HGNC record for CDKL5, fetched on that date.
    ///
    /// It exists because `sha2` 0.11 removed the `LowerHex` impl this used to
    /// format through, so the encoding had to be rewritten by hand. Rewriting
    /// it wrongly -- uppercase, unpadded, truncated differently -- compiles,
    /// passes every other test, and silently orphans every cached response in
    /// the repository, which invariant 4 exists to keep reachable. A run would
    /// then re-fetch everything and look merely slow.
    #[test]
    fn the_cache_key_encoding_still_finds_a_response_already_on_disk() {
        let key = super::CacheKey::new(
            super::DbSource::Hgnc,
            "https://rest.genenames.org/fetch/symbol/CDKL5",
            "2026-10-18".parse().expect("a valid date"),
        );
        assert_eq!(
            key.relative_path(),
            std::path::Path::new("hgnc/2026-10-18/0a6a9ac6dbc31c26dc43f8937b219455.json"),
        );
    }

    use super::*;
    use crate::test_support::scratch;
    use dr_core::EvidenceTier;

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
        let (_tmp, root) = scratch("roundtrip");
        let c = Cache::new(&root);
        let stored = c.put(&key(), r#"[{"type":"associate"}]"#).unwrap();
        assert!(!stored.from_cache);
        assert_eq!(stored.provenance.tier(), EvidenceTier::Database);
        assert!(stored.provenance.citation().contains("2026-10-17"));

        let read = c.get(&key()).unwrap().expect("should be present");
        assert!(read.from_cache);
        assert_eq!(read.body, stored.body);
        assert_eq!(read.provenance, stored.provenance);
    }

    #[test]
    fn a_reader_beside_a_writer_sees_a_whole_response_or_none() {
        // Two runs side by side fetch the same query on the same day, and a
        // partly written file would be served as a hit. Writers race readers
        // here; every read must be one of the whole bodies.
        let (_tmp, root) = scratch("concurrent");
        let c = Cache::new(&root);
        let bodies: Vec<String> = (0..4).map(|i| format!("{i}").repeat(64 * 1024)).collect();
        std::thread::scope(|s| {
            for b in &bodies {
                let c = c.clone();
                s.spawn(move || {
                    for _ in 0..20 {
                        c.put(&key(), b).unwrap();
                    }
                });
            }
            for _ in 0..200 {
                if let Some(r) = c.get(&key()).unwrap() {
                    assert!(
                        bodies.contains(&r.body),
                        "a partly written response was read"
                    );
                }
            }
        });
        let dir = c.path_for(&key()).parent().unwrap().to_path_buf();
        let names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            names.len(),
            1,
            "no temporary file is left behind: {names:?}"
        );
    }

    #[test]
    fn a_miss_is_none_not_an_error() {
        let (_tmp, root) = scratch("miss");
        let c = Cache::new(&root);
        assert!(c.get(&key()).unwrap().is_none());
    }

    #[test]
    fn cached_reads_are_never_primary() {
        // A retrieval is a database read. Promotion to a cited claim is a
        // separate step with a separate type. See invariant 2.
        assert_eq!(Cache::provenance_for(&key()).tier(), EvidenceTier::Database);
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
        let (_tmp, root) = scratch("unreadable");
        let c = Cache::new(&root);
        fs::create_dir_all(c.path_for(&key())).unwrap();
        let err = c.get(&key()).unwrap_err();
        let CacheError::Io { path, .. } = &err;
        assert_eq!(path, &c.path_for(&key()));
        assert!(err.to_string().starts_with("cache io at"), "{err}");
    }

    #[test]
    fn a_cache_root_that_is_a_file_cannot_be_written_and_says_where() {
        let (_tmp, root) = scratch("root-is-a-file");
        fs::write(&root, "not a directory").unwrap();
        let err = Cache::new(&root).put(&key(), "[]").unwrap_err();
        let CacheError::Io { path, .. } = &err;
        assert!(path.starts_with(&root), "{path:?}");
        assert_ne!(
            path,
            &Cache::new(&root).path_for(&key()),
            "the parent failed"
        );
    }

    #[test]
    fn an_entry_path_taken_by_a_directory_cannot_be_written() {
        let (_tmp, root) = scratch("entry-is-a-dir");
        let c = Cache::new(&root);
        fs::create_dir_all(c.path_for(&key())).unwrap();
        let err = c.put(&key(), "[]").unwrap_err();
        let CacheError::Io { path, .. } = &err;
        assert_eq!(path, &c.path_for(&key()));
    }
}
