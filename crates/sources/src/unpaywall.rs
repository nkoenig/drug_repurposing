//! Unpaywall: where a DOI's free copies are, and which version each one is.
//!
//! `GET https://api.unpaywall.org/v2/{doi}?email=...` returns every legal open
//! copy it knows of — publisher, repository, preprint server — with its
//! `version` (`publishedVersion`, `acceptedVersion`, `submittedVersion`),
//! `license` and `url_for_pdf`.
//!
//! # The contact address
//!
//! Unpaywall requires a contact email on every request. It is read from
//! `DR_UNPAYWALL_EMAIL`, sent to Unpaywall and to **no other service**, and
//! kept out of cache keys, file names, failure logs and error messages: the
//! request is keyed on the DOI ([`cache_key`]) and sent through
//! [`crate::Fetcher::get_keyed_privately`], which follows no redirect, sends
//! no `Referer`, and scrubs the address from a response body before caching
//! it. [`UnpaywallEmail`]'s `Debug` prints nothing of it.
//!
//! # What counts as an answer
//!
//! A body is Unpaywall's answer only if it carries `doi`, `is_oa` and
//! `oa_locations` and its `doi` is the one asked about. Anything else — `{}`,
//! an error object sent with a `200`, a record for another DOI — is
//! [`UnpaywallLookup::Unavailable`] and is never cached, because reading it as
//! "no open copy" would turn a failed request into a claim about the paper.
//! A 404 is [`UnpaywallLookup::NoRecord`]: a statement about Unpaywall's
//! coverage of the DOI, not about whether a copy exists.
//!
//! Without the variable the route is [`UnpaywallAccess::NotConfigured`] and
//! says so. That is a state and not a silent skip, because a zero from an index
//! that was never asked is not a zero about the literature (`D-023`, `D-046`).
//!
//! Measured 2026-11-07: DOIs `10.1016/j.ejphar.2022.175234` (PMID 36058289)
//! and `10.2337/db24-1090` (PMID 40638403) are both `is_oa: false`,
//! `oa_status: closed`, with no location.

use crate::cache::CacheKey;
use crate::free_copy::CopyVersion;
use dr_core::provenance::DbSource;
use serde::Deserialize;

pub const API_ROOT: &str = "https://api.unpaywall.org/v2";

/// The environment variable holding the contact address.
pub const EMAIL_VAR: &str = "DR_UNPAYWALL_EMAIL";

/// The source every Unpaywall response is cached under.
pub fn source() -> DbSource {
    DbSource::Other("unpaywall".into())
}

/// A contact address for Unpaywall. Printed by nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct UnpaywallEmail(String);

impl std::fmt::Debug for UnpaywallEmail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UnpaywallEmail(<redacted>)")
    }
}

impl UnpaywallEmail {
    /// Accepts something shaped like an address: one `@` with text on both
    /// sides and no whitespace. Anything else is refused rather than sent.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let (local, domain) = s.split_once('@')?;
        let ok = !local.is_empty()
            && !domain.is_empty()
            && !domain.contains('@')
            && !s.chars().any(char::is_whitespace);
        ok.then(|| Self(s.to_string()))
    }

    fn expose(&self) -> &str {
        &self.0
    }
}

/// Whether Unpaywall can be asked at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnpaywallAccess {
    Configured(UnpaywallEmail),
    /// `DR_UNPAYWALL_EMAIL` is unset, empty, or not an address.
    NotConfigured,
}

impl UnpaywallAccess {
    pub fn from_env() -> Self {
        std::env::var(EMAIL_VAR)
            .ok()
            .and_then(|v| UnpaywallEmail::parse(&v))
            .map_or(Self::NotConfigured, Self::Configured)
    }

    pub const fn is_configured(&self) -> bool {
        matches!(self, Self::Configured(_))
    }
}

/// A DOI as Unpaywall keys it: trimmed, any `doi:` or resolver prefix removed,
/// lower-cased (DOIs are case-insensitive).
pub fn normalise_doi(doi: &str) -> Option<String> {
    let d = doi.trim();
    let lower = d.to_ascii_lowercase();
    let stripped = [
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "doi:",
    ]
    .iter()
    .find_map(|p| lower.strip_prefix(p))
    .unwrap_or(&lower)
    .trim();
    (stripped.starts_with("10.") && stripped.contains('/')).then(|| stripped.to_string())
}

/// The cache key for one DOI. Holds the DOI and nothing else.
pub fn cache_key(doi: &str) -> CacheKey {
    CacheKey::today(source(), format!("unpaywall:v2:doi:{doi}"))
}

/// The request URL. Carries the address, so it is only ever sent.
fn request_url(root: &str, doi: &str, email: &UnpaywallEmail) -> String {
    // A DOI's `/` is part of the path Unpaywall expects; everything else that
    // could break a URL is escaped.
    let path = urlencoding::encode(doi).replace("%2F", "/");
    format!(
        "{root}/{path}?email={}",
        urlencoding::encode(email.expose())
    )
}

#[derive(Debug, thiserror::Error)]
pub enum UnpaywallError {
    /// Not JSON, or JSON without the fields every Unpaywall record carries.
    #[error("malformed Unpaywall JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Unpaywall's record has an empty DOI")]
    NoDoi,
    #[error("Unpaywall answered for DOI {got}, not {asked}")]
    OtherDoi { asked: String, got: String },
}

/// One free copy Unpaywall knows of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OaLocation {
    pub url: Option<String>,
    pub url_for_pdf: Option<String>,
    /// `publisher` or `repository`.
    pub host_type: Option<String>,
    pub version: CopyVersion,
    pub license: Option<String>,
    pub is_best: bool,
}

/// What Unpaywall says about one DOI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnpaywallRecord {
    pub doi: String,
    pub is_oa: bool,
    /// `gold`, `green`, `hybrid`, `bronze`, `closed`.
    pub oa_status: Option<String>,
    /// Every location, best first.
    pub locations: Vec<OaLocation>,
}

impl UnpaywallRecord {
    /// Locations with a direct PDF link, best first.
    pub fn pdf_locations(&self) -> impl Iterator<Item = &OaLocation> {
        self.locations.iter().filter(|l| l.url_for_pdf.is_some())
    }
}

/// `doi`, `is_oa` and `oa_locations` are required: they are what makes a body
/// a record rather than an error object or `{}`.
#[derive(Deserialize)]
struct RawRecord {
    doi: String,
    is_oa: bool,
    #[serde(default)]
    oa_status: Option<String>,
    #[serde(default)]
    best_oa_location: Option<RawLocation>,
    oa_locations: Vec<RawLocation>,
}

#[derive(Deserialize, Clone)]
struct RawLocation {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    url_for_pdf: Option<String>,
    #[serde(default)]
    host_type: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    is_best: bool,
}

fn clean(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

impl From<RawLocation> for OaLocation {
    fn from(l: RawLocation) -> Self {
        Self {
            url: clean(l.url),
            url_for_pdf: clean(l.url_for_pdf),
            host_type: clean(l.host_type),
            version: CopyVersion::from_unpaywall(l.version.as_deref()),
            license: clean(l.license),
            is_best: l.is_best,
        }
    }
}

pub fn parse_record(body: &str) -> Result<UnpaywallRecord, UnpaywallError> {
    let r: RawRecord = serde_json::from_str(body)?;
    let mut locations: Vec<OaLocation> = Vec::new();
    // `best_oa_location` first; it is also repeated inside `oa_locations`.
    for l in r.best_oa_location.into_iter().chain(r.oa_locations) {
        let l = OaLocation::from(l);
        if !locations
            .iter()
            .any(|x| x.url == l.url && x.url_for_pdf == l.url_for_pdf)
        {
            locations.push(l);
        }
    }
    let doi = r.doi.trim().to_string();
    if doi.is_empty() {
        return Err(UnpaywallError::NoDoi);
    }
    Ok(UnpaywallRecord {
        doi,
        is_oa: r.is_oa,
        oa_status: clean(r.oa_status),
        locations,
    })
}

/// Parse `body` as Unpaywall's record for `doi`, refusing a record for any
/// other DOI. DOIs compare case-insensitively.
pub fn parse_record_for(body: &str, doi: &str) -> Result<UnpaywallRecord, UnpaywallError> {
    let record = parse_record(body)?;
    let asked = normalise_doi(doi).unwrap_or_else(|| doi.to_ascii_lowercase());
    let got = normalise_doi(&record.doi).unwrap_or_else(|| record.doi.to_ascii_lowercase());
    if asked != got {
        return Err(UnpaywallError::OtherDoi {
            asked,
            got: record.doi,
        });
    }
    Ok(record)
}

/// The outcome of asking Unpaywall about one paper. Every way of having no
/// copy is its own state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnpaywallLookup {
    /// `DR_UNPAYWALL_EMAIL` is not set, so Unpaywall was not asked.
    NotConfigured,
    /// The paper has no DOI to ask about.
    NoDoi,
    /// Unpaywall answered 404: it has no record of this DOI. A statement
    /// about Unpaywall's coverage, **not** that no copy exists.
    NoRecord { doi: String },
    /// Unpaywall knows the DOI and lists no open copy at all.
    NoPdfCopy {
        doi: String,
        oa_status: Option<String>,
    },
    /// Unpaywall lists an open copy, but only as a web page: no location has
    /// a PDF link. A copy exists; this route cannot read it. Measured
    /// 2026-11-07: PMID 39706642 (`gold`) and PMID 40523327 (`hybrid`).
    OpenWithoutPdf {
        doi: String,
        oa_status: Option<String>,
    },
    /// Copies with a PDF link, best first.
    Located { record: UnpaywallRecord },
    /// The request failed, was redirected, or the body was not a record for
    /// this DOI. Not evidence that no copy exists.
    Unavailable { doi: String, reason: String },
}

/// Ask Unpaywall about `doi`, through the cache.
pub async fn lookup(
    fetcher: &crate::Fetcher,
    access: &UnpaywallAccess,
    doi: Option<&str>,
) -> UnpaywallLookup {
    lookup_at(fetcher, API_ROOT, access, doi).await
}

/// [`lookup`] against `root` instead of [`API_ROOT`]. Exists so the request
/// path can be tested against a local server; everything else calls
/// [`lookup`].
#[doc(hidden)]
pub async fn lookup_at(
    fetcher: &crate::Fetcher,
    root: &str,
    access: &UnpaywallAccess,
    doi: Option<&str>,
) -> UnpaywallLookup {
    let UnpaywallAccess::Configured(email) = access else {
        return UnpaywallLookup::NotConfigured;
    };
    let Some(doi) = doi.and_then(normalise_doi) else {
        return UnpaywallLookup::NoDoi;
    };
    let key = cache_key(&doi);
    let url = request_url(root, &doi, email);
    let check = |body: &str| {
        parse_record_for(body, &doi)
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    let response = fetcher
        .get_keyed_privately(&key, &url, email.expose(), &check)
        .await;
    classify(doi, response)
}

/// Turn one response for `doi` into a lookup state. A 404 is an answer
/// (`D-029`): Unpaywall has no record of the DOI.
pub fn classify(
    doi: String,
    response: Result<crate::CachedResponse, crate::http::FetchError>,
) -> UnpaywallLookup {
    match response {
        Ok(resp) => match parse_record_for(&resp.body, &doi) {
            Ok(record) if record.pdf_locations().next().is_some() => {
                UnpaywallLookup::Located { record }
            }
            Ok(record) if record.is_oa => UnpaywallLookup::OpenWithoutPdf {
                doi,
                oa_status: record.oa_status,
            },
            Ok(record) => UnpaywallLookup::NoPdfCopy {
                doi,
                oa_status: record.oa_status,
            },
            Err(e) => UnpaywallLookup::Unavailable {
                doi,
                reason: e.to_string(),
            },
        },
        Err(crate::http::FetchError::Status { status: 404, .. }) => {
            UnpaywallLookup::NoRecord { doi }
        }
        Err(e) => UnpaywallLookup::Unavailable {
            doi,
            reason: e.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_is_never_printed() {
        let e = UnpaywallEmail::parse("someone@example.org").unwrap();
        let shown = format!("{e:?} {:?}", UnpaywallAccess::Configured(e.clone()));
        assert!(!shown.contains("someone"), "{shown}");
        assert!(!shown.contains("example.org"), "{shown}");
    }

    #[test]
    fn something_that_is_not_an_address_is_refused() {
        for bad in [
            "",
            "   ",
            "no-at-sign",
            "@example.org",
            "me@",
            "a b@c.d",
            "a@b@c",
        ] {
            assert!(UnpaywallEmail::parse(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn the_cache_key_holds_the_doi_and_not_the_address() {
        let e = UnpaywallEmail::parse("someone@example.org").unwrap();
        let k = cache_key("10.1371/journal.pone.0026169");
        assert!(!k.query.contains("someone"));
        assert!(!k.relative_path().to_string_lossy().contains("someone"));
        assert!(k.query.contains("10.1371/journal.pone.0026169"));
        // The address is in the request and only there.
        assert!(
            request_url(API_ROOT, "10.1371/journal.pone.0026169", &e)
                .contains("someone%40example.org")
        );
    }

    #[test]
    fn a_doi_is_normalised_and_a_non_doi_is_refused() {
        assert_eq!(
            normalise_doi(" https://doi.org/10.2337/DB24-1090 ").as_deref(),
            Some("10.2337/db24-1090")
        );
        assert_eq!(normalise_doi("doi:10.1/x").as_deref(), Some("10.1/x"));
        assert_eq!(normalise_doi("PMC3197614"), None);
        assert_eq!(normalise_doi(""), None);
    }

    #[test]
    fn a_slash_in_the_doi_stays_a_path_separator() {
        let e = UnpaywallEmail::parse("a@b.c").unwrap();
        let u = request_url(API_ROOT, "10.1016/j.ejphar.2022.175234", &e);
        assert!(
            u.starts_with("https://api.unpaywall.org/v2/10.1016/j.ejphar.2022.175234?email="),
            "{u}"
        );
    }
}
