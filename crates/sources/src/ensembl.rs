//! Ensembl Compara REST client (`https://rest.ensembl.org`).
//!
//! Supplies human paralog pairs and their protein alignment sequence identity
//! (`perc_id`) and positive similarity (`perc_pos`) for Layer 1b Dimension 1.
//! Remember `ARCHITECTURE.md` §3.1b: no knowledge graph carries paralog edges,
//! and v0.1's ADSS1 writeup substituted a mouse literature proxy for human
//! sequence alignment. Ensembl Compara gives the direct human-to-human protein
//! alignment.

use serde::{Deserialize, Serialize};

pub const API_ROOT: &str = "https://rest.ensembl.org";

#[derive(Debug, thiserror::Error)]
pub enum EnsemblError {
    #[error("malformed JSON from Ensembl: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct HomologyEnvelope {
    #[serde(default)]
    pub data: Vec<HomologyGroup>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct HomologyGroup {
    #[serde(default)]
    pub homologies: Vec<ParalogHomology>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ParalogHomology {
    #[serde(rename = "type")]
    pub homology_type: String,
    #[serde(default)]
    pub taxonomy_level: String,
    pub source: HomologyMember,
    pub target: HomologyMember,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct HomologyMember {
    /// Ensembl gene ID, e.g. `ENSG00000035687`.
    pub id: String,
    #[serde(default)]
    pub protein_id: String,
    #[serde(default)]
    pub species: String,
    #[serde(default)]
    pub taxon_id: u32,
    /// Percentage of identical residues (`[0, 100]`).
    pub perc_id: f64,
    /// Percentage of positive-scoring (similar) residues (`[0, 100]`).
    pub perc_pos: f64,
}

impl ParalogHomology {
    /// True when the target side is a human gene (`homo_sapiens`, taxon 9606).
    pub fn is_human_target(&self) -> bool {
        self.target.species == "homo_sapiens" || self.target.taxon_id == 9606
    }

    /// Mean sequence identity across `(source -> target)` and `(target -> source)`
    /// normalized to `[0.0, 1.0]`.
    pub fn mean_identity_fraction(&self) -> f64 {
        ((self.source.perc_id + self.target.perc_id) / 200.0).clamp(0.0, 1.0)
    }

    /// Target-side sequence identity (`target.perc_id / 100.0`), which measures
    /// how much of the paralog's protein sequence is identical to the query gene
    /// (typically capturing the conserved catalytic/kinase domain when the
    /// disease gene has a long C-terminal tail, as in `CDKL5` -> `CDKL2`).
    pub fn target_identity_fraction(&self) -> f64 {
        (self.target.perc_id / 100.0).clamp(0.0, 1.0)
    }
}

pub mod urls {
    use super::API_ROOT;

    /// Human paralogues for an Ensembl gene ID, omitting bulky sequence strings.
    pub fn paralogues_by_id(ensembl_id: &str) -> String {
        format!(
            "{API_ROOT}/homology/id/human/{}?type=paralogues&target_species=homo_sapiens&sequence=none&aligned=0",
            urlencoding::encode(ensembl_id)
        )
    }
}

/// Parse an Ensembl `/homology/id/human/<id>` response and return human paralog entries.
pub fn parse_paralogues(body: &str) -> Result<Vec<ParalogHomology>, EnsemblError> {
    let env: HomologyEnvelope = serde_json::from_str(body)?;
    Ok(env
        .data
        .into_iter()
        .flat_map(|g| g.homologies)
        .filter(ParalogHomology::is_human_target)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Transcribed from live Ensembl Compara `/homology/id/human/ENSG00000185100`
    /// (`ADSS1` -> `ADSS2`) on 2026-10-18.
    const ADSS1_PARALOGUES: &str = r#"{
      "data":[{
        "id":"ENSG00000185100",
        "homologies":[{
          "taxonomy_level":"Vertebrata",
          "type":"within_species_paralog",
          "method_link_type":"ENSEMBL_PARALOGUES",
          "source":{
            "id":"ENSG00000185100",
            "protein_id":"ENSP00000331260",
            "species":"homo_sapiens",
            "taxon_id":9606,
            "perc_id":75.2735,
            "perc_pos":86.4333
          },
          "target":{
            "id":"ENSG00000035687",
            "protein_id":"ENSP00000355493",
            "species":"homo_sapiens",
            "taxon_id":9606,
            "perc_id":75.4386,
            "perc_pos":86.6228
          }
        }]
      }]
    }"#;

    #[test]
    fn parses_adss1_to_adss2_human_paralog_identity() {
        let hits = parse_paralogues(ADSS1_PARALOGUES).unwrap();
        assert_eq!(hits.len(), 1);
        let h = &hits[0];
        assert_eq!(h.target.id, "ENSG00000035687");
        assert!((h.mean_identity_fraction() - 0.7535605).abs() < 1e-6);
        assert!((h.target_identity_fraction() - 0.754386).abs() < 1e-6);
    }

    #[test]
    fn urls_request_human_paralogues_without_alignments() {
        let u = urls::paralogues_by_id("ENSG00000008086");
        assert!(u.contains("ENSG00000008086"));
        assert!(u.contains("type=paralogues"));
        assert!(u.contains("target_species=homo_sapiens"));
    }
}
