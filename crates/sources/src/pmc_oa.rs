//! PMC's open-access file store: one article's text, figure images and
//! supplementary files (`D-083`).
//!
//! NCBI publishes the PMC Open Access subset and the author-manuscript
//! collection as a public bucket, one folder per article version:
//! `PMC8531162.2/` holds `PMC8531162.2.xml` (JATS), a metadata record, every
//! figure image and every supplementary file under the name the XML refers to
//! it by. PMC's own article pages answer an automated request with a browser
//! check, and Europe PMC's `supplementaryFiles` endpoint returned `500` for
//! the paper this was built against, so this is the one route that serves the
//! figures and the spreadsheets as well as the text.
//!
//! It covers what PMC may redistribute and nothing else. A paper that is in
//! PubMed and not in this store has no folder here, which is
//! [`Package::NotInTheStore`]: a statement about the store, never about the
//! paper.
//!
//! A file is cached base64-encoded with its SHA-256 under
//! `(pmc-open-access-file, URL, date)`, so anything read from it can be traced
//! to the bytes (invariant 4).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::cache::CacheKey;
use crate::figures::sha256_hex;
use crate::http::{FetchError, Fetcher};
use dr_core::provenance::DbSource;

pub const BUCKET: &str = "https://pmc-oa-opendata.s3.amazonaws.com";

/// The largest file read from a package. The example paper's largest
/// spreadsheet is 3.1 MB and its largest supplementary PDF 6.9 MB.
pub const MAX_FILE_BYTES: usize = 25 * 1024 * 1024;

/// Listings, metadata records and article XML.
pub fn source() -> DbSource {
    DbSource::Other("pmc-open-access".into())
}

/// Figure images and supplementary files, cached base64-encoded.
pub fn file_source() -> DbSource {
    DbSource::Other("pmc-open-access-file".into())
}

pub mod urls {
    use super::BUCKET;

    /// Every file of every version of one article. The trailing `.` keeps
    /// `PMC853116` from listing `PMC8531162`.
    pub fn listing(pmcid: &str) -> String {
        format!(
            "{BUCKET}/?list-type=2&prefix={}.",
            urlencoding::encode(pmcid)
        )
    }

    /// One file of one version.
    pub fn file(pmcid: &str, version: u32, name: &str) -> String {
        format!(
            "{BUCKET}/{}.{version}/{}",
            urlencoding::encode(pmcid),
            urlencoding::encode(name)
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PmcOaError {
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// A `200` that is not what the store sends for this request. Not an
    /// answer about the article.
    #[error("the open-access store's answer could not be read: {0}")]
    Malformed(String),
    #[error("{name} is {size} bytes, over the {limit}-byte limit, and was not downloaded")]
    TooLarge {
        name: String,
        size: u64,
        limit: usize,
    },
}

/// One file in a package, as the listing names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFile {
    pub name: String,
    pub size: u64,
}

/// What kind of file a name says it is. Decided by extension, because that is
/// all a listing gives; a file whose bytes disagree fails when it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Image,
    Workbook,
    /// Comma- or tab-separated text.
    Delimited,
    Pdf,
    Word,
    Xml,
    Other,
}

impl FileKind {
    pub fn of(name: &str) -> Self {
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "jpg" | "jpeg" | "png" | "gif" | "webp" => Self::Image,
            "xlsx" | "xls" | "xlsm" | "xlsb" | "ods" => Self::Workbook,
            "csv" | "tsv" | "tab" => Self::Delimited,
            "pdf" => Self::Pdf,
            "doc" | "docx" => Self::Word,
            "xml" => Self::Xml,
            _ => Self::Other,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Workbook => "spreadsheet",
            Self::Delimited => "delimited text",
            Self::Pdf => "PDF",
            Self::Word => "Word document",
            Self::Xml => "XML",
            Self::Other => "other file",
        }
    }
}

/// Whether the store holds an article.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Package {
    /// The newest version and its files.
    Held {
        version: u32,
        files: Vec<PackageFile>,
    },
    /// No folder under this PMCID. The article is not in what PMC may
    /// redistribute; it may still be free to read elsewhere.
    NotInTheStore,
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{name}>"))? + start;
    Some(&xml[start..end])
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Read a bucket listing for `pmcid` into its newest version.
///
/// A truncated listing is refused: the newest version sorts last, so reading
/// the first page alone could name an older one.
pub fn parse_listing(body: &str, pmcid: &str) -> Result<Package, PmcOaError> {
    if !body.contains("<ListBucketResult") {
        return Err(PmcOaError::Malformed("not a bucket listing".into()));
    }
    if tag(body, "IsTruncated").map(str::trim) == Some("true") {
        return Err(PmcOaError::Malformed(
            "the listing is truncated, so its newest version cannot be named".into(),
        ));
    }
    let mut versions: BTreeMap<u32, Vec<PackageFile>> = BTreeMap::new();
    for entry in body.split("<Contents>").skip(1) {
        let (Some(key), Some(size)) = (tag(entry, "Key"), tag(entry, "Size")) else {
            return Err(PmcOaError::Malformed(
                "an entry without a key or size".into(),
            ));
        };
        let key = unescape(key);
        let Some((folder, name)) = key.split_once('/') else {
            continue;
        };
        let Some(version) = folder
            .strip_prefix(pmcid)
            .and_then(|v| v.strip_prefix('.'))
            .and_then(|v| v.parse::<u32>().ok())
        else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        versions.entry(version).or_default().push(PackageFile {
            name: name.to_string(),
            size: size.trim().parse().unwrap_or(0),
        });
    }
    Ok(match versions.pop_last() {
        Some((version, files)) => Package::Held { version, files },
        None => Package::NotInTheStore,
    })
}

/// The store's own record of one article version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageMetadata {
    pub pmcid: String,
    pub version: u32,
    #[serde(default)]
    pub pmid: Option<u32>,
    #[serde(default)]
    pub doi: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub citation: Option<String>,
    #[serde(default)]
    pub license_code: Option<String>,
    #[serde(default)]
    pub is_retracted: bool,
    /// An author manuscript and not the published version.
    #[serde(default)]
    pub is_manuscript: bool,
}

pub fn parse_metadata(body: &str) -> Result<PackageMetadata, PmcOaError> {
    serde_json::from_str(body).map_err(|e| PmcOaError::Malformed(format!("metadata record: {e}")))
}

/// Which package the store holds for `pmcid`.
pub async fn package(fetcher: &Fetcher, pmcid: &str) -> Result<Package, PmcOaError> {
    let key = CacheKey::today(source(), urls::listing(pmcid));
    let hit = fetcher.get_accepting(&key, "application/xml").await?;
    parse_listing(&hit.body, pmcid)
}

/// The metadata record of one version.
pub async fn metadata(
    fetcher: &Fetcher,
    pmcid: &str,
    version: u32,
) -> Result<PackageMetadata, PmcOaError> {
    let name = format!("{pmcid}.{version}.json");
    let key = CacheKey::today(source(), urls::file(pmcid, version, &name));
    parse_metadata(&fetcher.get(&key).await?.body)
}

/// The article's JATS XML.
pub async fn article_xml(
    fetcher: &Fetcher,
    pmcid: &str,
    version: u32,
) -> Result<String, PmcOaError> {
    let name = format!("{pmcid}.{version}.xml");
    let key = CacheKey::today(source(), urls::file(pmcid, version, &name));
    let hit = fetcher.get_accepting(&key, "application/xml").await?;
    if !hit.body.contains("<article") {
        return Err(PmcOaError::Malformed("not a JATS article".into()));
    }
    Ok(hit.body)
}

/// A downloaded file and where its bytes came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFile {
    pub url: String,
    pub bytes: Vec<u8>,
    pub sha256: String,
    /// The cache date the bytes are kept under.
    pub fetched_on: NaiveDate,
}

#[derive(Serialize, Deserialize)]
struct CachedFile {
    sha256: String,
    base64: String,
}

/// The cache body for a file, for seeding a cache in tests and tools.
pub fn cached_file_body(bytes: &[u8]) -> String {
    serde_json::to_string(&CachedFile {
        sha256: sha256_hex(bytes),
        base64: BASE64.encode(bytes),
    })
    .unwrap_or_default()
}

/// A file kept under `key` in [`cached_file_body`]'s form, if it is there
/// and still has the hash it was kept with.
pub fn file_in_cache(fetcher: &Fetcher, key: &CacheKey) -> Option<StoredFile> {
    from_cache(fetcher, key)
}

fn from_cache(fetcher: &Fetcher, key: &CacheKey) -> Option<StoredFile> {
    let hit = fetcher.cached(key).ok()??;
    let kept: CachedFile = serde_json::from_str(&hit.body).ok()?;
    let bytes = BASE64.decode(kept.base64).ok()?;
    // A cache file edited or cut short is not the file that was read.
    (sha256_hex(&bytes) == kept.sha256).then(|| StoredFile {
        url: key.query.clone(),
        bytes,
        sha256: kept.sha256,
        fetched_on: key.date,
    })
}

/// The bytes of a file fetched on `on`, from the cache alone. For opening
/// again what a survey already read, on a later day.
pub fn file_as_of(fetcher: &Fetcher, url: &str, on: NaiveDate) -> Option<StoredFile> {
    from_cache(fetcher, &CacheKey::new(file_source(), url, on))
}

/// One file of a package, from today's cache or by downloading it.
pub async fn file(
    fetcher: &Fetcher,
    pmcid: &str,
    version: u32,
    file: &PackageFile,
) -> Result<StoredFile, PmcOaError> {
    if file.size > MAX_FILE_BYTES as u64 {
        return Err(PmcOaError::TooLarge {
            name: file.name.clone(),
            size: file.size,
            limit: MAX_FILE_BYTES,
        });
    }
    let url = urls::file(pmcid, version, &file.name);
    let key = CacheKey::today(file_source(), url.clone());
    if let Some(hit) = from_cache(fetcher, &key) {
        return Ok(hit);
    }
    let (bytes, _) = fetcher
        .get_bytes(&file_source(), &url, "*/*", MAX_FILE_BYTES + 1)
        .await?;
    fetcher.store(&key, &cached_file_body(&bytes))?;
    Ok(StoredFile {
        sha256: sha256_hex(&bytes),
        url,
        bytes,
        fetched_on: key.date,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Seeded;

    const LISTING: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Name>pmc-oa-opendata</Name><Prefix>PMC8531162.</Prefix><KeyCount>5</KeyCount><IsTruncated>false</IsTruncated>
<Contents><Key>PMC8531162.1/PMC8531162.1.xml</Key><Size>198340</Size></Contents>
<Contents><Key>PMC8531162.2/41380_2021_1104_Fig5_HTML.jpg</Key><Size>192018</Size></Contents>
<Contents><Key>PMC8531162.2/A &amp; B.xlsx</Key><Size>151789</Size></Contents>
<Contents><Key>PMC8531162.2/PMC8531162.2.xml</Key><Size>203923</Size></Contents>
<Contents><Key>PMC8531162.2/</Key><Size>0</Size></Contents>
<Contents><Key>stray</Key><Size>1</Size></Contents>
<Contents><Key>PMC85311620.1/other.xml</Key><Size>1</Size></Contents>
</ListBucketResult>"#;

    #[test]
    fn the_newest_version_is_the_package() {
        let Package::Held { version, files } = parse_listing(LISTING, "PMC8531162").unwrap() else {
            panic!("held")
        };
        assert_eq!(version, 2);
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "41380_2021_1104_Fig5_HTML.jpg",
                "A & B.xlsx",
                "PMC8531162.2.xml"
            ]
        );
        assert_eq!(files[0].size, 192_018);
    }

    #[test]
    fn an_empty_listing_is_about_the_store_and_a_bad_one_is_an_error() {
        let empty = "<ListBucketResult><KeyCount>0</KeyCount></ListBucketResult>";
        assert_eq!(
            parse_listing(empty, "PMC1").unwrap(),
            Package::NotInTheStore
        );
        assert!(parse_listing("<html>busy</html>", "PMC1").is_err());
        let cut = "<ListBucketResult><IsTruncated>true</IsTruncated></ListBucketResult>";
        assert!(
            parse_listing(cut, "PMC1")
                .unwrap_err()
                .to_string()
                .contains("truncated")
        );
        let no_size = "<ListBucketResult><Contents><Key>PMC1.1/a</Key></Contents>";
        assert!(parse_listing(no_size, "PMC1").is_err());
    }

    #[test]
    fn a_file_kind_comes_from_its_extension() {
        for (name, kind) in [
            ("a.JPG", FileKind::Image),
            ("a.xlsx", FileKind::Workbook),
            ("a.tsv", FileKind::Delimited),
            ("a.pdf", FileKind::Pdf),
            ("a.docx", FileKind::Word),
            ("a.xml", FileKind::Xml),
            ("a.mp4", FileKind::Other),
            ("noextension", FileKind::Other),
        ] {
            assert_eq!(FileKind::of(name), kind, "{name}");
            assert!(!kind.label().is_empty());
        }
    }

    #[test]
    fn metadata_reads_the_licence_and_the_retraction_flag() {
        let m = parse_metadata(
            r#"{"pmcid":"PMC8531162","version":2,"pmid":33888873,"doi":"10.1038/x","mid":null,
                "title":"T","citation":"C","is_retracted":false,"is_manuscript":false,
                "license_code":"CC BY","media_urls":[]}"#,
        )
        .unwrap();
        assert_eq!(m.license_code.as_deref(), Some("CC BY"));
        assert_eq!(m.pmid, Some(33_888_873));
        assert!(!m.is_retracted);
        assert!(parse_metadata("<html>").is_err());
    }

    #[tokio::test]
    async fn a_package_its_metadata_and_its_text_are_read_from_the_cache() {
        let s = Seeded::new("pmc-oa");
        s.put(
            &CacheKey::today(source(), urls::listing("PMC8531162")),
            LISTING,
        );
        let held = package(&s.fetcher, "PMC8531162").await.unwrap();
        assert!(matches!(held, Package::Held { version: 2, .. }));

        let meta_url = urls::file("PMC8531162", 2, "PMC8531162.2.json");
        s.put(
            &CacheKey::today(source(), meta_url),
            r#"{"pmcid":"PMC8531162","version":2}"#,
        );
        assert_eq!(
            metadata(&s.fetcher, "PMC8531162", 2).await.unwrap().version,
            2
        );

        let xml_url = urls::file("PMC8531162", 2, "PMC8531162.2.xml");
        s.put(&CacheKey::today(source(), xml_url.clone()), "<html/>");
        assert!(article_xml(&s.fetcher, "PMC8531162", 2).await.is_err());
        s.put(&CacheKey::today(source(), xml_url), "<article/>");
        assert_eq!(
            article_xml(&s.fetcher, "PMC8531162", 2).await.unwrap(),
            "<article/>"
        );
    }

    #[tokio::test]
    async fn a_file_is_served_from_the_cache_only_when_its_hash_still_matches() {
        let s = Seeded::new("pmc-oa-file");
        let f = PackageFile {
            name: "t.csv".into(),
            size: 7,
        };
        let url = urls::file("PMC1", 1, "t.csv");
        let key = CacheKey::today(file_source(), url.clone());
        s.put(&key, &cached_file_body(b"a,b\n1,2"));
        let got = file(&s.fetcher, "PMC1", 1, &f).await.unwrap();
        assert_eq!(got.bytes, b"a,b\n1,2");
        assert_eq!(got.url, url);
        assert_eq!(file_as_of(&s.fetcher, &url, key.date).unwrap(), got);

        // Edited on disk: the stored hash no longer names these bytes.
        let other = urls::file("PMC1", 1, "u.csv");
        let edited = cached_file_body(b"x").replace(&sha256_hex(b"x"), "00");
        s.put(&CacheKey::today(file_source(), other.clone()), &edited);
        assert!(file_as_of(&s.fetcher, &other, key.date).is_none());

        let big = PackageFile {
            name: "big.xlsx".into(),
            size: MAX_FILE_BYTES as u64 + 1,
        };
        let err = file(&s.fetcher, "PMC1", 1, &big).await.unwrap_err();
        assert!(err.to_string().contains("was not downloaded"), "{err}");
    }
}
