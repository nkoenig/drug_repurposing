//! AlphaFold DB structure retrieval, for paralog-scoring dimension 2.
//!
//! `ARCHITECTURE.md` §3.1b names structural similarity as a dimension and flags
//! that v0.1 never ran Foldseek. This module fetches the predicted structures;
//! [`crate::foldseek`] does the comparison.
//!
//! # Why structure is worth having here
//!
//! Dimension 1 is sequence identity from Ensembl Compara, and for the CDKL5
//! anchor it is *directional and low* — 20.3% one way, 34.2% the other. Short
//! kinase domains aligning into longer proteins do that. Structural similarity
//! is the check on whether a weak sequence alignment still describes two
//! proteins that fold the same way, which is what matters for whether one can
//! take over the other's substrates.
//!
//! # What a structure is and is not
//!
//! An AlphaFold model is a **prediction**, not a solved structure. The
//! provenance records which model and version, and the per-residue pLDDT is
//! available in the file for anyone who needs to judge a low-confidence region.
//! `D-014`'s lesson applies: the claim's tier travels with it.

use crate::cache::{CacheKey, CachedResponse};
use crate::http::{FetchError, Fetcher};
use dr_core::provenance::DbSource;
use serde::Deserialize;

/// Resolve the structure URL through AlphaFold's API rather than constructing
/// it from a pinned version.
///
/// The first version of this module built `.../AF-{acc}-F1-model_v4.cif`
/// directly. **Every such URL now returns HTTP 403**: AlphaFold DB has moved to
/// model v6 and retired the old paths. A hardcoded version is a time bomb that
/// detonates as a 403 served with an HTML body, which is why
/// [`looks_like_mmcif`] exists — without it that page reaches Foldseek and
/// fails several steps later as a confusing parse error.
///
/// `/api/prediction/{accession}` returns the current `cifUrl` and
/// `latestVersion`, both of which go into the provenance so a reader knows
/// exactly which model produced a score.
/// Source tag for the cache and provenance.
pub fn source() -> DbSource {
    DbSource::Other("AlphaFold".into())
}

/// Accession of the AlphaFold model for a UniProt entry, e.g. `AF-O76039-F1`.
///
/// `F1` is the first (and for most proteins only) fragment. Proteins longer
/// than 2,700 residues are split across fragments; none of this project's
/// targets are, and a caller that needs one will get a clear miss rather than
/// a silently wrong structure.
pub fn model_id(uniprot: &str) -> String {
    format!("AF-{}-F1", uniprot.trim().to_ascii_uppercase())
}

fn api_url(uniprot: &str) -> String {
    format!(
        "https://alphafold.ebi.ac.uk/api/prediction/{}",
        uniprot.trim().to_ascii_uppercase()
    )
}

#[derive(Debug, Deserialize)]
struct PredictionEntry {
    #[serde(rename = "entryId")]
    entry_id: String,
    #[serde(rename = "cifUrl")]
    cif_url: String,
    #[serde(rename = "latestVersion")]
    latest_version: u32,
}

/// What the API says about one structure, before fetching it.
#[derive(Debug, Clone, PartialEq)]
pub struct StructureRef {
    pub entry_id: String,
    pub cif_url: String,
    pub version: u32,
}

/// Parse the prediction API response. Separated from the fetch so the shape is
/// testable without the network.
pub fn parse_prediction(body: &str) -> Result<StructureRef, String> {
    let entries: Vec<PredictionEntry> =
        serde_json::from_str(body).map_err(|e| format!("not an AlphaFold prediction list: {e}"))?;
    let first = entries
        .into_iter()
        .next()
        .ok_or_else(|| "AlphaFold has no prediction for this accession".to_string())?;
    Ok(StructureRef {
        entry_id: first.entry_id,
        cif_url: first.cif_url,
        version: first.latest_version,
    })
}

/// Look up the current model for a UniProt accession.
pub async fn resolve_structure(
    fetcher: &Fetcher,
    uniprot: &str,
) -> Result<(StructureRef, CachedResponse), FetchError> {
    let resp = fetcher
        .get(&CacheKey::today(source(), api_url(uniprot)))
        .await?;
    let sref = parse_prediction(&resp.body).map_err(|reason| FetchError::Malformed {
        url: api_url(uniprot),
        reason,
    })?;
    Ok((sref, resp))
}

/// Fetch the predicted structure as mmCIF text, resolving the URL first.
///
/// Both requests are cached under `(AlphaFold, url, date)` like every other
/// external query (invariant 4), so a case re-run months later replays the
/// structure it actually used rather than whatever is current then.
pub async fn fetch_structure(
    fetcher: &Fetcher,
    uniprot: &str,
) -> Result<(StructureRef, CachedResponse), FetchError> {
    let (sref, _) = resolve_structure(fetcher, uniprot).await?;
    let resp = fetcher
        .get(&CacheKey::today(source(), sref.cif_url.clone()))
        .await?;
    // The guard that stops an HTML 403 body reaching Foldseek.
    if !looks_like_mmcif(&resp.body) {
        return Err(FetchError::Malformed {
            url: sref.cif_url.clone(),
            reason: "not mmCIF — AlphaFold served an error page".into(),
        });
    }
    Ok((sref, resp))
}

/// Fetch the predicted structure as **PDB** text.
///
/// Dimension 2 wants PDB rather than mmCIF because the domain carve filters on
/// PDB's fixed columns, which is unambiguous where an mmCIF `_atom_site` loop
/// would need real parsing (`D-027`).
pub async fn fetch_pdb(
    fetcher: &Fetcher,
    uniprot: &str,
) -> Result<(StructureRef, CachedResponse), FetchError> {
    let (sref, _) = resolve_structure(fetcher, uniprot).await?;
    // The API gives the cif URL; the pdb sits beside it.
    let pdb_url = sref.cif_url.replace(".cif", ".pdb");
    let resp = fetcher
        .get(&CacheKey::today(source(), pdb_url.clone()))
        .await?;
    if !looks_like_pdb(&resp.body) {
        return Err(FetchError::Malformed {
            url: pdb_url,
            reason: "not PDB — AlphaFold served an error page".into(),
        });
    }
    Ok((sref, resp))
}

/// Does this look like a PDB model rather than an error page?
pub fn looks_like_pdb(body: &str) -> bool {
    let head = &body[..body.len().min(4096)];
    head.contains("\nATOM ") || head.starts_with("ATOM ") || head.contains("HEADER")
}

/// Does this look like an mmCIF model rather than an error page?
///
/// Worth checking explicitly: AlphaFold serves an HTML 403/404 body for a
/// retired or missing path, and handing that to Foldseek produces a confusing
/// parse failure several steps later instead of a clear miss here.
pub fn looks_like_mmcif(body: &str) -> bool {
    let head = &body[..body.len().min(4096)];
    head.contains("data_AF-") || (head.starts_with("data_") && head.contains("_atom_site."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_ids_follow_the_alphafold_naming_scheme() {
        // Accessions verified against rest.uniprot.org on 2026-10-23, because
        // guessing one is exactly the failure invariant 3 exists to stop:
        // CDKL5 is O76039, and P51608 — easy to reach for — is MECP2.
        assert_eq!(model_id("O76039"), "AF-O76039-F1"); // CDKL5
        assert_eq!(model_id("q92772"), "AF-Q92772-F1"); // CDKL2, lowercase in
        assert_eq!(model_id("  P30520 "), "AF-P30520-F1"); // ADSS2, padded
        assert_eq!(model_id("Q8N142"), "AF-Q8N142-F1"); // ADSS1
    }

    #[test]
    fn the_api_response_yields_the_current_model_url_and_version() {
        // Verbatim shape of /api/prediction/O76039, trimmed. The version is
        // read from the response, never assumed: v4 URLs now return HTTP 403.
        let body = r#"[{"latestVersion":6,"uniprotAccession":"O76039",
          "cifUrl":"https://alphafold.ebi.ac.uk/files/AF-O76039-F1-model_v6.cif",
          "entryId":"AF-O76039-F1"}]"#;
        let r = parse_prediction(body).unwrap();
        assert_eq!(r.entry_id, "AF-O76039-F1");
        assert_eq!(r.version, 6);
        assert!(r.cif_url.ends_with("model_v6.cif"), "{}", r.cif_url);
    }

    #[test]
    fn an_empty_prediction_list_is_an_error_not_a_default() {
        // No structure for an accession is a real outcome; it must not become
        // a URL that 404s later.
        assert!(parse_prediction("[]").is_err());
        assert!(parse_prediction("<!doctype html>403").is_err());
    }

    #[test]
    fn a_pdb_body_is_told_apart_from_an_error_page() {
        assert!(!looks_like_pdb("<!doctype html><html>403"));
        assert!(looks_like_pdb(
            "HEADER    PREDICTED STRUCTURE\nATOM      1  N   MET A   1\n"
        ));
    }

    #[test]
    fn an_html_error_page_is_not_mistaken_for_a_structure() {
        assert!(!looks_like_mmcif("<!DOCTYPE html><html><body>404"));
        assert!(!looks_like_mmcif(""));
        assert!(looks_like_mmcif(
            "data_AF-P51608-F1\n#\n_entry.id AF-P51608-F1\n"
        ));
    }

    // Captured responses for CDKL2 (Q92772): the prediction API's answer, the
    // head of the v6 PDB and mmCIF models it points at, and the HTML page
    // AlphaFold serves for the retired v4 path.
    use crate::test_support::{Seeded, fixture};

    const CDKL2: &str = "Q92772";
    const CIF: &str = "https://alphafold.ebi.ac.uk/files/AF-Q92772-F1-model_v6.cif";
    const PDB: &str = "https://alphafold.ebi.ac.uk/files/AF-Q92772-F1-model_v6.pdb";

    fn seeded(name: &str, cif: Option<&str>, pdb: Option<&str>) -> Seeded {
        let s = Seeded::new(name);
        s.put(
            &CacheKey::today(source(), api_url(CDKL2)),
            &fixture("alphafold_prediction_Q92772.json"),
        );
        if let Some(body) = cif {
            s.put(&CacheKey::today(source(), CIF), body);
        }
        if let Some(body) = pdb {
            s.put(&CacheKey::today(source(), PDB), body);
        }
        s
    }

    #[test]
    fn the_source_is_alphafold_and_the_url_is_normalised() {
        assert_eq!(source(), DbSource::Other("AlphaFold".into()));
        assert_eq!(
            api_url(" q92772 "),
            "https://alphafold.ebi.ac.uk/api/prediction/Q92772"
        );
    }

    #[tokio::test]
    async fn the_model_is_resolved_through_the_api_and_read_back_with_its_version() {
        let s = seeded("af-resolve", None, None);
        let (sref, resp) = resolve_structure(&s.fetcher, "q92772").await.unwrap();
        assert_eq!(sref.entry_id, "AF-Q92772-F1");
        assert_eq!(sref.version, 6);
        assert_eq!(sref.cif_url, CIF);
        assert!(resp.from_cache);
        assert!(resp.provenance.citation().contains("AlphaFold"));
        assert_eq!(s.fetcher.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn the_pdb_sits_beside_the_cif_the_api_names() {
        let s = seeded(
            "af-pdb",
            None,
            Some(&fixture("alphafold_AF-Q92772-F1-model_v6_head.pdb")),
        );
        let (sref, resp) = fetch_pdb(&s.fetcher, CDKL2).await.unwrap();
        assert_eq!(sref.version, 6);
        assert!(looks_like_pdb(&resp.body));
        assert!(resp.provenance.citation().contains("model_v6.pdb"));
    }

    #[tokio::test]
    async fn the_mmcif_model_is_fetched_from_the_url_the_api_names() {
        let s = seeded(
            "af-cif",
            Some(&fixture("alphafold_AF-Q92772-F1-model_v6_head.cif")),
            None,
        );
        let (sref, resp) = fetch_structure(&s.fetcher, CDKL2).await.unwrap();
        assert_eq!(sref.entry_id, "AF-Q92772-F1");
        assert!(resp.body.starts_with("data_AF-Q92772-F1"));
    }

    #[tokio::test]
    async fn an_error_page_at_the_model_url_is_malformed_not_a_structure() {
        // The guard that keeps an HTML 403 from reaching Foldseek, where it
        // would fail several steps later as a confusing parse error.
        let page = fixture("alphafold_retired_v4_403.html");
        let s = seeded("af-403", Some(&page), Some(&page));
        match fetch_structure(&s.fetcher, CDKL2).await.unwrap_err() {
            FetchError::Malformed { url, reason } => {
                assert_eq!(url, CIF);
                assert!(reason.contains("not mmCIF"), "{reason}");
            }
            other => panic!("expected Malformed, got {other}"),
        }
        match fetch_pdb(&s.fetcher, CDKL2).await.unwrap_err() {
            FetchError::Malformed { url, reason } => {
                assert_eq!(url, PDB);
                assert!(reason.contains("not PDB"), "{reason}");
            }
            other => panic!("expected Malformed, got {other}"),
        }
    }

    #[tokio::test]
    async fn an_error_page_from_the_api_is_malformed_and_nothing_further_is_asked() {
        let s = Seeded::new("af-api-403");
        s.put(
            &CacheKey::today(source(), api_url(CDKL2)),
            &fixture("alphafold_retired_v4_403.html"),
        );
        for err in [
            resolve_structure(&s.fetcher, CDKL2).await.unwrap_err(),
            fetch_pdb(&s.fetcher, CDKL2).await.unwrap_err(),
            fetch_structure(&s.fetcher, CDKL2).await.unwrap_err(),
        ] {
            assert!(
                matches!(&err, FetchError::Malformed { url, reason }
                    if url.ends_with("/api/prediction/Q92772")
                        && reason.contains("not an AlphaFold prediction list")),
                "{err}"
            );
        }
        assert_eq!(s.fetcher.traffic().live_fetches, 0);
    }
}
