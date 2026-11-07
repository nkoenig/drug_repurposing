//! UniProt feature lookup — currently domain boundaries, for dimension 2.
//!
//! # Why dimension 2 needs this
//!
//! `D-026` scored whole AlphaFold models against each other and concluded that
//! CDKL2 was the *least* structurally similar of CDKL5's paralogs. `D-027`
//! showed that was an artifact: `alntmscore` is normalised by alignment length,
//! so the number was largely reporting **what fraction of each protein is
//! kinase domain** rather than how similar the folds are.
//!
//! The evidence is the correlation between the whole→domain score change and
//! kinase fraction, measured on 2026-10-23:
//!
//! ```text
//! CDK5   97% kinase   0.912 -> 0.913   +0.001
//! CDK3   93%          0.884 -> 0.889   +0.005
//! CDKL1  80%          0.851 -> 0.980   +0.129
//! CDKL2  58%          0.632 -> 0.959   +0.327
//! CDKL3  48%          0.523 -> 0.960   +0.437
//! ```
//!
//! A protein that is almost all kinase domain barely moves; one with large
//! non-kinase regions gains enormously. So a structural comparison between
//! multi-domain paralogs has to be restricted to the shared domain, and the
//! summary has to say which basis was used — the two numbers are not
//! comparable.

use crate::cache::{CacheKey, CachedResponse};
use crate::http::{FetchError, Fetcher};
use dr_core::gene_class::GeneClass;
use dr_core::provenance::DbSource;
use serde::Deserialize;

pub fn source() -> DbSource {
    DbSource::UniProt
}

/// One annotated domain, in 1-based inclusive residue coordinates — the same
/// convention UniProt and PDB residue numbering use, so no conversion.
#[derive(Debug, Clone, PartialEq)]
pub struct Domain {
    pub start: u32,
    pub end: u32,
    pub description: String,
}

impl Domain {
    pub fn len(&self) -> u32 {
        self.end.saturating_sub(self.start) + 1
    }

    pub fn is_empty(&self) -> bool {
        self.end < self.start
    }

    /// Fraction of a protein of `total` residues this domain covers. The
    /// quantity that made `D-026`'s whole-protein scores misleading.
    pub fn fraction_of(&self, total: u32) -> Option<f64> {
        (total > 0).then(|| f64::from(self.len()) / f64::from(total))
    }
}

/// Domains plus the sequence length they sit in.
#[derive(Debug, Clone, PartialEq)]
pub struct DomainAnnotation {
    pub accession: String,
    pub sequence_length: u32,
    pub domains: Vec<Domain>,
}

impl DomainAnnotation {
    /// The protein-kinase domain, if UniProt annotates one.
    ///
    /// Matched on the description rather than assuming the first domain: these
    /// proteins have other domains, and picking the wrong one would carve out
    /// the wrong residues and produce a confident, wrong TM-score.
    pub fn kinase_domain(&self) -> Option<&Domain> {
        self.domains
            .iter()
            .find(|d| d.description.to_ascii_lowercase().contains("kinase"))
    }
}

#[derive(Debug, Deserialize)]
struct Entry {
    sequence: Sequence,
    #[serde(default)]
    features: Vec<Feature>,
}

#[derive(Debug, Deserialize)]
struct Sequence {
    length: u32,
}

#[derive(Debug, Deserialize)]
struct Feature {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    description: String,
    location: Location,
}

#[derive(Debug, Deserialize)]
struct Location {
    start: Position,
    end: Position,
}

#[derive(Debug, Deserialize)]
struct Position {
    /// Absent for an unknown boundary, which is why this is an `Option` and
    /// such a feature is skipped rather than defaulted to 0.
    value: Option<u32>,
}

fn url(accession: &str) -> String {
    format!(
        "https://rest.uniprot.org/uniprotkb/{}.json?fields=ft_domain,length",
        accession.trim().to_ascii_uppercase()
    )
}

/// Parse the UniProt entry JSON. Separate from the fetch so the shape is
/// testable without the network.
pub fn parse_domains(accession: &str, body: &str) -> Result<DomainAnnotation, String> {
    let entry: Entry =
        serde_json::from_str(body).map_err(|e| format!("not a UniProt entry: {e}"))?;
    let domains = entry
        .features
        .into_iter()
        .filter(|f| f.kind == "Domain")
        .filter_map(|f| {
            // A feature with an unknown boundary is dropped, not guessed at.
            Some(Domain {
                start: f.location.start.value?,
                end: f.location.end.value?,
                description: f.description,
            })
        })
        .filter(|d| !d.is_empty())
        .collect();
    Ok(DomainAnnotation {
        accession: accession.trim().to_ascii_uppercase(),
        sequence_length: entry.sequence.length,
        domains,
    })
}

/// Keyword lookup URL.
///
/// A separate request from [`url`] on purpose: adding a field to that one
/// would change its cache key and silently orphan every domain response
/// already cached, which is dimension 2's entire evidence base.
fn keywords_url(accession: &str) -> String {
    format!(
        "https://rest.uniprot.org/uniprotkb/{}.json?fields=keyword",
        accession.trim().to_ascii_uppercase()
    )
}

#[derive(Debug, Deserialize)]
struct KeywordEntry {
    #[serde(default)]
    keywords: Vec<Keyword>,
}

#[derive(Debug, Deserialize)]
struct Keyword {
    #[serde(default)]
    name: String,
    #[serde(default)]
    category: String,
}

/// Parse UniProt keyword names, molecular-function and biological-process
/// keywords first.
///
/// The order decides **which keyword is reported as the basis** when more than
/// one matches the same classification rule, not which rule fires — rule order
/// does that. Function keywords sort first so the recorded basis is a
/// statement about what the protein does rather than where it sits or what is
/// done to it. Verified against the live responses for `Q92772` (CDKL2),
/// `O76039` (CDKL5) and `P30520` (ADSS2) on 2026-10-31: the first two carry
/// `Kinase`, `Serine/threonine-protein kinase` and `Transferase` under
/// `Molecular function`, the third carries `Ligase` there and
/// `Purine biosynthesis` under `Biological process`.
pub fn parse_keywords(body: &str) -> Result<Vec<String>, String> {
    let entry: KeywordEntry =
        serde_json::from_str(body).map_err(|e| format!("not a UniProt entry: {e}"))?;
    let rank = |c: &str| match c {
        "Molecular function" => 0,
        "Biological process" => 1,
        _ => 2,
    };
    let mut kws: Vec<&Keyword> = entry.keywords.iter().collect();
    kws.sort_by_key(|k| rank(&k.category));
    Ok(kws.iter().map(|k| k.name.clone()).collect())
}

/// Fetch a gene's UniProt keywords and classify what its product does.
///
/// Returns the class, the keyword that decided it, and the cached response so
/// the caller keeps the provenance. An accession with no matching keyword is
/// [`GeneClass::Unclassified`], which is an answer and not an error.
pub async fn fetch_gene_class(
    fetcher: &Fetcher,
    accession: &str,
) -> Result<(GeneClass, Option<String>, CachedResponse), FetchError> {
    let resp = fetcher
        .get(&CacheKey::today(source(), keywords_url(accession)))
        .await?;
    let kws = parse_keywords(&resp.body).map_err(|reason| FetchError::Malformed {
        url: keywords_url(accession),
        reason,
    })?;
    let (class, basis) = GeneClass::from_uniprot_keywords(&kws);
    Ok((class, basis, resp))
}

/// Fetch domain annotations for a UniProt accession.
pub async fn fetch_domains(
    fetcher: &Fetcher,
    accession: &str,
) -> Result<(DomainAnnotation, CachedResponse), FetchError> {
    let resp = fetcher
        .get(&CacheKey::today(source(), url(accession)))
        .await?;
    let ann = parse_domains(accession, &resp.body).map_err(|reason| FetchError::Malformed {
        url: url(accession),
        reason,
    })?;
    Ok((ann, resp))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trimmed from the live response for CDKL5 on 2026-10-23.
    const CDKL5: &str = r#"{
      "sequence": {"length": 960},
      "features": [
        {"type": "Domain", "description": "Protein kinase",
         "location": {"start": {"value": 13}, "end": {"value": 297}}}
      ]
    }"#;

    #[test]
    fn reads_the_kinase_domain_and_its_fraction_of_the_protein() {
        let a = parse_domains("O76039", CDKL5).unwrap();
        assert_eq!(a.sequence_length, 960);
        let k = a
            .kinase_domain()
            .expect("CDKL5 has an annotated kinase domain");
        assert_eq!((k.start, k.end), (13, 297));
        assert_eq!(k.len(), 285);
        // 30% — the number that made whole-protein TM-score misleading.
        let frac = k.fraction_of(960).unwrap();
        assert!((frac - 0.297).abs() < 0.01, "{frac}");
    }

    #[test]
    fn the_kinase_domain_is_matched_by_description_not_position() {
        // A protein whose kinase domain is not listed first. Taking domains[0]
        // would carve out the wrong residues and yield a confident wrong score.
        let body = r#"{
          "sequence": {"length": 523},
          "features": [
            {"type": "Domain", "description": "SH3", "location": {"start": {"value": 10}, "end": {"value": 60}}},
            {"type": "Domain", "description": "Protein kinase", "location": {"start": {"value": 192}, "end": {"value": 473}}}
          ]
        }"#;
        let a = parse_domains("Q00537", body).unwrap();
        let k = a.kinase_domain().unwrap();
        assert_eq!((k.start, k.end), (192, 473));
    }

    #[test]
    fn a_feature_with_an_unknown_boundary_is_dropped_not_defaulted() {
        // UniProt omits `value` for an uncertain boundary. Defaulting it to 0
        // would carve from residue 0 and silently include the wrong region.
        let body = r#"{
          "sequence": {"length": 100},
          "features": [
            {"type": "Domain", "description": "Protein kinase", "location": {"start": {}, "end": {"value": 90}}}
          ]
        }"#;
        let a = parse_domains("X", body).unwrap();
        assert!(a.domains.is_empty());
        assert!(a.kinase_domain().is_none());
    }

    #[test]
    fn a_protein_with_no_annotated_domain_reports_none_rather_than_erroring() {
        // Absence of annotation is a normal outcome; the caller falls back to
        // whole-protein comparison and says so.
        let a = parse_domains("X", r#"{"sequence":{"length":200},"features":[]}"#).unwrap();
        assert!(a.kinase_domain().is_none());
        assert_eq!(a.sequence_length, 200);
    }

    #[test]
    fn an_html_error_page_is_a_parse_failure() {
        assert!(parse_domains("X", "<!doctype html>404").is_err());
    }

    // Captured from rest.uniprot.org for CDKL2 (Q92772) on 2026-11-07, at the
    // two URLs this module builds.
    use crate::test_support::{Seeded, fixture};

    fn seeded(name: &str, domains: &str, keywords: &str) -> Seeded {
        let s = Seeded::new(name);
        s.put(&CacheKey::today(source(), url("Q92772")), domains);
        s.put(&CacheKey::today(source(), keywords_url("Q92772")), keywords);
        s
    }

    #[test]
    fn the_two_requests_are_separate_urls_so_neither_orphans_the_other() {
        assert_eq!(source(), DbSource::UniProt);
        assert_eq!(
            url(" q92772"),
            "https://rest.uniprot.org/uniprotkb/Q92772.json?fields=ft_domain,length"
        );
        assert_eq!(
            keywords_url("q92772 "),
            "https://rest.uniprot.org/uniprotkb/Q92772.json?fields=keyword"
        );
    }

    #[test]
    fn a_domain_with_a_boundary_before_its_start_is_dropped() {
        let d = Domain {
            start: 10,
            end: 9,
            description: "Protein kinase".into(),
        };
        assert!(d.is_empty());
        assert_eq!(d.fraction_of(0), None, "no length, no fraction");
    }

    #[tokio::test]
    async fn the_kinase_domain_is_read_from_the_real_entry() {
        let s = seeded(
            "uniprot-domains",
            &fixture("uniprot_domains_Q92772.json"),
            &fixture("uniprot_keywords_Q92772.json"),
        );
        let (ann, resp) = fetch_domains(&s.fetcher, "q92772").await.unwrap();
        assert_eq!(ann.accession, "Q92772");
        assert_eq!(ann.sequence_length, 493);
        let k = ann.kinase_domain().unwrap();
        assert_eq!((k.start, k.end), (4, 287));
        assert!(resp.from_cache);
        assert_eq!(s.fetcher.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn a_kinase_is_classified_by_its_molecular_function_keyword() {
        let s = seeded(
            "uniprot-keywords",
            &fixture("uniprot_domains_Q92772.json"),
            &fixture("uniprot_keywords_Q92772.json"),
        );
        let kws = parse_keywords(&fixture("uniprot_keywords_Q92772.json")).unwrap();
        // Function keywords first, whatever order UniProt listed them in.
        assert_eq!(kws[0], "Kinase");
        assert!(kws.iter().any(|k| k == "3D-structure"));

        let (class, basis, _) = fetch_gene_class(&s.fetcher, "Q92772").await.unwrap();
        assert_eq!(class, GeneClass::KinaseOrPhosphatase);
        assert_eq!(basis.as_deref(), Some("Kinase"));
    }

    #[tokio::test]
    async fn an_error_page_is_malformed_naming_the_url_asked() {
        let page = "<!doctype html><title>404</title>";
        let s = seeded("uniprot-html", page, page);
        match fetch_domains(&s.fetcher, "Q92772").await.unwrap_err() {
            FetchError::Malformed { url, reason } => {
                assert!(url.ends_with("fields=ft_domain,length"), "{url}");
                assert!(reason.contains("not a UniProt entry"), "{reason}");
            }
            other => panic!("expected Malformed, got {other}"),
        }
        match fetch_gene_class(&s.fetcher, "Q92772").await.unwrap_err() {
            FetchError::Malformed { url, reason } => {
                assert!(url.ends_with("fields=keyword"), "{url}");
                assert!(reason.contains("not a UniProt entry"), "{reason}");
            }
            other => panic!("expected Malformed, got {other}"),
        }
    }
}
