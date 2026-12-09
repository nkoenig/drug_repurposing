//! Europe PMC: one PubMed record's open-access status, identifiers and
//! full-text links.
//!
//! Asked for one thing: given a PMID, where is a free copy of the paper, if
//! anywhere (`D-058`)? The `core` result carries the DOI (which Unpaywall is
//! keyed on), the PMCID, the open-access flags and `fullTextUrlList`, whose
//! entries say for each link whether it is open access, free, or behind a
//! subscription.
//!
//! Measured 2026-11-07: PMID 22028826 lists four links, three open access
//! (two PDFs, one HTML); PMIDs 36058289 and 40638403 each list one link,
//! `Subscription required`, with `isOpenAccess`, `inPMC` and `hasPDF` all
//! `N`. Europe PMC also indexes preprints, but under their own `PPR`
//! identifiers and not under the PMID of the paper they became, so a
//! PMID-keyed lookup does not find them; Unpaywall's repository locations do.

use crate::free_copy::CopyVersion;
use serde::Deserialize;

pub mod search;

pub const API_ROOT: &str = "https://www.ebi.ac.uk/europepmc/webservices/rest";

pub mod urls {
    use super::API_ROOT;

    /// The `core` search result for one PubMed record.
    pub fn core_record(pmid: u32) -> String {
        format!(
            "{API_ROOT}/search?query={}&resultType=core&format=json",
            urlencoding::encode(&format!("EXT_ID:{pmid} AND SRC:MED"))
        )
    }

    /// The open-access full text of one PMC article, as JATS XML.
    pub fn full_text_xml(pmcid: &str) -> String {
        format!("{API_ROOT}/{}/fullTextXML", urlencoding::encode(pmcid))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EuropePmcError {
    /// Not JSON, or JSON without `resultList.result`: an error object or `{}`
    /// sent with a `200` is not an answer, and reading it as "no record"
    /// would turn a failed request into a claim about the paper.
    #[error("malformed Europe PMC JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// Whether a link is readable without paying, in Europe PMC's own codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// `OA`: open access.
    OpenAccess,
    /// `F`: free to read, not necessarily under an open licence.
    Free,
    /// `S`: subscription required.
    Subscription,
    /// A code this table does not know. Not readable, by default: a guess
    /// that it is free would send a paywall page to the PDF converter.
    Other(String),
}

impl Availability {
    pub fn parse(code: &str) -> Self {
        match code.trim() {
            "OA" => Self::OpenAccess,
            "F" => Self::Free,
            "S" => Self::Subscription,
            other => Self::Other(other.to_string()),
        }
    }

    pub const fn is_free(&self) -> bool {
        matches!(self, Self::OpenAccess | Self::Free)
    }
}

/// One entry of `fullTextUrlList`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullTextLink {
    pub url: String,
    pub availability: Availability,
    /// `pdf`, `html` or `doi`.
    pub document_style: String,
    /// Who supplied the link: `Europe_PMC`, `Unpaywall`, `DOI`, a publisher.
    pub site: String,
}

impl FullTextLink {
    pub fn is_free_pdf(&self) -> bool {
        self.availability.is_free() && self.document_style.eq_ignore_ascii_case("pdf")
    }
}

/// What Europe PMC says about one PubMed record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EuropePmcRecord {
    pub pmid: u32,
    pub doi: Option<String>,
    /// The article's title, which a downloaded copy is checked against.
    pub title: Option<String>,
    pub pmcid: Option<String>,
    pub is_open_access: bool,
    pub in_pmc: bool,
    /// Europe PMC holds the full text itself.
    pub in_epmc: bool,
    /// `authMan`, `epmcAuthMan` or `nihAuthMan`: the copy Europe PMC holds is
    /// an author manuscript rather than the publisher's version.
    pub author_manuscript: bool,
    /// The record's licence, e.g. `cc by`, when it states one.
    pub license: Option<String>,
    pub links: Vec<FullTextLink>,
}

impl EuropePmcRecord {
    /// The URL of Europe PMC's own open-access full text, when it has one:
    /// open access, held by Europe PMC, and with a PMCID to ask under.
    pub fn full_text_xml_url(&self) -> Option<String> {
        if !(self.is_open_access && self.in_epmc) {
            return None;
        }
        self.pmcid.as_deref().map(urls::full_text_xml)
    }

    /// Links to a PDF that is free to read.
    pub fn free_pdf_links(&self) -> impl Iterator<Item = &FullTextLink> {
        self.links.iter().filter(|l| l.is_free_pdf())
    }

    /// The version a link from this record serves, as far as Europe PMC
    /// says. Only its own rendering is described by the record's flags; a
    /// link it relays from elsewhere states no version.
    pub fn version_of(&self, link: &FullTextLink) -> CopyVersion {
        if link.site != "Europe_PMC" {
            return CopyVersion::NotStated;
        }
        if self.author_manuscript {
            CopyVersion::AcceptedManuscript
        } else {
            CopyVersion::Published
        }
    }

    /// The licence a link from this record is under, as far as Europe PMC
    /// says: the record's own, for its own rendering only.
    pub fn license_of(&self, link: &FullTextLink) -> Option<String> {
        (link.site == "Europe_PMC")
            .then(|| self.license.clone())
            .flatten()
    }
}

#[derive(Deserialize)]
struct RawEnvelope {
    #[serde(rename = "resultList")]
    result_list: RawResultList,
}

#[derive(Deserialize)]
struct RawResultList {
    result: Vec<RawRecord>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRecord {
    #[serde(default)]
    pmid: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    doi: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    pmcid: Option<String>,
    #[serde(default)]
    is_open_access: Option<String>,
    #[serde(default, rename = "inPMC")]
    in_pmc: Option<String>,
    #[serde(default, rename = "inEPMC")]
    in_epmc: Option<String>,
    #[serde(default)]
    auth_man: Option<String>,
    #[serde(default)]
    epmc_auth_man: Option<String>,
    #[serde(default)]
    nih_auth_man: Option<String>,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    full_text_url_list: Option<RawLinkList>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLinkList {
    #[serde(default)]
    full_text_url: Vec<RawLink>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLink {
    #[serde(default)]
    availability_code: String,
    #[serde(default)]
    document_style: String,
    #[serde(default)]
    site: String,
    #[serde(default)]
    url: String,
}

fn yes(flag: &Option<String>) -> bool {
    flag.as_deref()
        .is_some_and(|f| f.trim().eq_ignore_ascii_case("Y"))
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// The record for `pmid` in a `core` search response, or `None` when Europe
/// PMC has no MEDLINE record by that number.
///
/// Matched on the PMID and the `MED` source rather than taken as the first
/// result, so a response for a different query cannot be read as this one.
pub fn parse_core_record(body: &str, pmid: u32) -> Result<Option<EuropePmcRecord>, EuropePmcError> {
    let env: RawEnvelope = serde_json::from_str(body)?;
    let want = pmid.to_string();
    let Some(r) = env.result_list.result.into_iter().find(|r| {
        r.pmid.as_deref().map(str::trim) == Some(want.as_str())
            && r.source.as_deref().is_none_or(|s| s == "MED")
    }) else {
        return Ok(None);
    };
    let links = r
        .full_text_url_list
        .map(|l| l.full_text_url)
        .unwrap_or_default()
        .into_iter()
        .filter(|l| !l.url.trim().is_empty())
        .map(|l| FullTextLink {
            url: l.url.trim().to_string(),
            availability: Availability::parse(&l.availability_code),
            document_style: l.document_style,
            site: l.site,
        })
        .collect();
    Ok(Some(EuropePmcRecord {
        pmid,
        author_manuscript: yes(&r.auth_man) || yes(&r.epmc_auth_man) || yes(&r.nih_auth_man),
        is_open_access: yes(&r.is_open_access),
        in_pmc: yes(&r.in_pmc),
        in_epmc: yes(&r.in_epmc),
        doi: non_empty(r.doi),
        title: non_empty(r.title),
        pmcid: non_empty(r.pmcid),
        license: non_empty(r.license),
        links,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_is_keyed_on_the_pmid_and_the_medline_source() {
        let u = urls::core_record(22028826);
        assert!(u.contains("EXT_ID%3A22028826%20AND%20SRC%3AMED"), "{u}");
        assert!(u.contains("resultType=core"));
    }

    #[test]
    fn an_empty_result_list_is_no_record_not_an_error() {
        let body = r#"{"version":"6.9","hitCount":0,"resultList":{"result":[]}}"#;
        assert_eq!(parse_core_record(body, 1).unwrap(), None);
    }

    #[test]
    fn a_body_without_a_result_list_is_malformed_not_no_record() {
        for body in [
            "{}",
            r#"{"errCode":500,"errMsg":"internal error"}"#,
            r#"{"resultList":{}}"#,
        ] {
            assert!(parse_core_record(body, 1).is_err(), "{body}");
        }
    }

    #[test]
    fn an_unknown_availability_code_is_not_free() {
        assert!(!Availability::parse("R").is_free());
        assert!(Availability::parse("OA").is_free());
        assert!(Availability::parse("F").is_free());
    }
}
