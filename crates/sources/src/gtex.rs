//! GTEx Portal v2 REST client (`https://gtexportal.org/api/v2`).
//!
//! Supplies real median tissue expression in **TPM** (gtex_v8) for Layer 1b
//! Dimension 4. See `ARCHITECTURE.md` §3.1b and `docs/data-sources.md`:
//! v0.1 substituted HPA categorical labels ("low tissue specificity") for GTEx;
//! this module fetches the quantitative GTEx v8 TPM distribution.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const API_ROOT: &str = "https://gtexportal.org/api/v2";

#[derive(Debug, thiserror::Error)]
pub enum GtexError {
    #[error("malformed JSON from GTEx: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct GtexEnvelope<T> {
    #[serde(default = "Vec::new")]
    pub data: Vec<T>,
}

/// Reference gene record mapping an unversioned Ensembl ID (`ENSG00000138769`)
/// to GTEx v8's versioned GENCODE ID (`ENSG00000138769.10`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct GtexGeneRef {
    #[serde(rename = "gencodeId")]
    pub gencode_id: String,
    #[serde(rename = "geneSymbol")]
    pub gene_symbol: String,
    #[serde(rename = "gencodeVersion", default)]
    pub gencode_version: String,
}

/// Median expression (TPM) of one gene in one GTEx tissue site.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct TissueExpression {
    pub median: f64,
    #[serde(rename = "tissueSiteDetailId")]
    pub tissue_site_detail_id: String,
    #[serde(rename = "ontologyId", default)]
    pub ontology_id: String,
    #[serde(rename = "gencodeId")]
    pub gencode_id: String,
    #[serde(rename = "geneSymbol")]
    pub gene_symbol: String,
    #[serde(default)]
    pub unit: String,
}

/// Filter `records` to tissues matching `query` (case-insensitive substring
/// on `tissue_site_detail_id` or `ontology_id`, e.g. `"Brain_Cortex"`,
/// `"Brain"`, or `"Muscle_Skeletal"`).
pub fn matching_tissues<'a>(
    records: &'a [TissueExpression],
    query: &str,
) -> Vec<&'a TissueExpression> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    records
        .iter()
        .filter(|r| {
            r.tissue_site_detail_id.to_ascii_lowercase().contains(&q)
                || r.ontology_id.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

/// Highest median TPM among the tissues matching any entry in `target_tissues`.
pub fn max_target_tissue_tpm(
    records: &[TissueExpression],
    target_tissues: &[String],
) -> Option<(String, f64)> {
    let mut best: Option<(String, f64)> = None;
    for q in target_tissues {
        for r in matching_tissues(records, q) {
            match &best {
                Some((_, cur)) if *cur >= r.median => {}
                _ => best = Some((r.tissue_site_detail_id.clone(), r.median)),
            }
        }
    }
    best
}

/// Cosine similarity in `[0.0, 1.0]` between two genes' `log2(1 + TPM)` tissue
/// expression profiles across all shared GTEx tissues.
pub fn log_tpm_cosine_similarity(a: &[TissueExpression], b: &[TissueExpression]) -> Option<f64> {
    let map_a: BTreeMap<&str, f64> = a
        .iter()
        .map(|r| {
            (
                r.tissue_site_detail_id.as_str(),
                (1.0 + r.median.max(0.0)).ln(),
            )
        })
        .collect();
    let mut dot = 0.0;
    let mut norm_a = 0.0;
    let mut norm_b = 0.0;
    let mut shared = 0usize;

    for rb in b {
        if let Some(&va) = map_a.get(rb.tissue_site_detail_id.as_str()) {
            let vb = (1.0 + rb.median.max(0.0)).ln();
            dot += va * vb;
            norm_a += va * va;
            norm_b += vb * vb;
            shared += 1;
        }
    }
    if shared == 0 || norm_a == 0.0 || norm_b == 0.0 {
        return None;
    }
    Some((dot / (norm_a.sqrt() * norm_b.sqrt())).clamp(0.0, 1.0))
}

pub mod urls {
    use super::API_ROOT;

    /// Resolve an unversioned Ensembl gene ID (e.g. `ENSG00000138769`) to its
    /// GTEx v8 GENCODE v26 versioned ID (`ENSG00000138769.10`).
    pub fn reference_gene(ensembl_id: &str) -> String {
        format!(
            "{API_ROOT}/reference/gene?geneId={}",
            urlencoding::encode(ensembl_id)
        )
    }

    /// Fetch median gene expression (TPM) across all GTEx v8 tissues for a
    /// versioned GENCODE ID (`ENSG00000138769.10`).
    pub fn median_gene_expression(gencode_id: &str) -> String {
        format!(
            "{API_ROOT}/expression/medianGeneExpression?gencodeId={}&datasetId=gtex_v8",
            urlencoding::encode(gencode_id)
        )
    }
}

pub fn parse_reference_genes(body: &str) -> Result<Vec<GtexGeneRef>, GtexError> {
    let env: GtexEnvelope<GtexGeneRef> = serde_json::from_str(body)?;
    Ok(env.data)
}

pub fn parse_median_expression(body: &str) -> Result<Vec<TissueExpression>, GtexError> {
    let env: GtexEnvelope<TissueExpression> = serde_json::from_str(body)?;
    Ok(env.data)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Transcribed from live GTEx v2 on 2026-10-18.
    const REF_CDKL2: &str = r#"{
      "data":[{
        "gencodeId":"ENSG00000138769.10",
        "gencodeVersion":"v26",
        "geneSymbol":"CDKL2"
      }]
    }"#;

    const EXPR_CDKL2: &str = r#"{
      "data":[
        {"median":0.0505532,"tissueSiteDetailId":"Adipose_Subcutaneous","ontologyId":"UBERON:0002190","datasetId":"gtex_v8","gencodeId":"ENSG00000138769.10","geneSymbol":"CDKL2","unit":"TPM"},
        {"median":2.51859,"tissueSiteDetailId":"Brain_Anterior_cingulate_cortex_BA24","ontologyId":"UBERON:0009835","datasetId":"gtex_v8","gencodeId":"ENSG00000138769.10","geneSymbol":"CDKL2","unit":"TPM"},
        {"median":7.66018,"tissueSiteDetailId":"Brain_Cerebellar_Hemisphere","ontologyId":"UBERON:0002037","datasetId":"gtex_v8","gencodeId":"ENSG00000138769.10","geneSymbol":"CDKL2","unit":"TPM"}
      ]
    }"#;

    #[test]
    fn parses_reference_gene_and_median_tpm() {
        let refs = parse_reference_genes(REF_CDKL2).unwrap();
        assert_eq!(refs[0].gencode_id, "ENSG00000138769.10");

        let expr = parse_median_expression(EXPR_CDKL2).unwrap();
        assert_eq!(expr.len(), 3);
        let (tissue, tpm) =
            max_target_tissue_tpm(&expr, &["Brain".to_string()]).expect("brain present");
        assert_eq!(tissue, "Brain_Cerebellar_Hemisphere");
        assert!((tpm - 7.66018).abs() < 1e-5);
        assert!(matching_tissues(&expr, "   ").is_empty());
        assert!(max_target_tissue_tpm(&expr, &["Muscle_Skeletal".into()]).is_none());
    }

    #[test]
    fn computes_cosine_similarity_across_shared_tissues() {
        let expr = parse_median_expression(EXPR_CDKL2).unwrap();
        let sim = log_tpm_cosine_similarity(&expr, &expr).unwrap();
        assert!((sim - 1.0).abs() < 1e-9);
        assert!(log_tpm_cosine_similarity(&[], &expr).is_none());
    }

    #[test]
    fn urls_encode_parameters() {
        assert!(urls::reference_gene("ENSG00000138769").contains("geneId=ENSG00000138769"));
        assert!(
            urls::median_gene_expression("ENSG00000138769.10")
                .contains("gencodeId=ENSG00000138769.10&datasetId=gtex_v8")
        );
    }
}
