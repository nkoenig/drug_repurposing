//! HGNC REST client (`https://rest.genenames.org`).
//!
//! Used by Layer 1a and Layer 1b to:
//! 1. Resolve an input gene symbol (current or pre-rename, e.g. `ADSS` -> `ADSS2`)
//!    into stable accessions (`UniProt`, `Ensembl`, `NCBIGene`) and a [`GeneRef`]
//!    carrying its full `prev_symbol` history (D-008).
//! 2. Inspect chromosomal location (`Xp22.13` -> X-linked mosaicism check, OQ-2).
//! 3. Read enzyme commission numbers (`enzyme_id`, e.g. `6.3.4.4`) and gene
//!    family memberships (`gene_group_id`) for Dimension 3 substrate/reaction
//!    overlap.

use dr_core::gene::GeneRef;
use dr_core::ids::{Accession, IdError};
use serde::{Deserialize, Serialize};

pub const API_ROOT: &str = "https://rest.genenames.org";

#[derive(Debug, thiserror::Error)]
pub enum HgncError {
    #[error("malformed JSON from HGNC: {0}")]
    Json(#[from] serde_json::Error),
    #[error("HGNC record for {symbol:?} carries no usable UniProt, Ensembl or NCBI Gene accession")]
    NoUsableAccession { symbol: String },
    #[error("bad accession in HGNC record: {0}")]
    Accession(#[from] IdError),
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct HgncEnvelope {
    pub response: HgncResponseBody,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct HgncResponseBody {
    #[serde(rename = "numFound")]
    pub num_found: u32,
    #[serde(default)]
    pub docs: Vec<HgncDoc>,
}

/// One gene document from HGNC `/fetch/symbol/<sym>`, `/fetch/prev_symbol/<sym>`,
/// or `/fetch/ensembl_gene_id/<id>`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct HgncDoc {
    pub hgnc_id: String,
    pub symbol: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub prev_symbol: Vec<String>,
    #[serde(default)]
    pub alias_symbol: Vec<String>,
    #[serde(default)]
    pub ensembl_gene_id: Option<String>,
    #[serde(default)]
    pub entrez_id: Option<String>,
    #[serde(default)]
    pub uniprot_ids: Vec<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub enzyme_id: Vec<String>,
    #[serde(default)]
    pub gene_group: Vec<String>,
    #[serde(default)]
    pub gene_group_id: Vec<u32>,
}

impl HgncDoc {
    /// Convert this HGNC record into a [`GeneRef`] with its primary accession
    /// and all historical `prev_symbol` entries attached (D-008).
    ///
    /// Preference order for the identity accession: NCBI Gene ID, then Ensembl,
    /// then UniProt.
    pub fn to_gene_ref(&self) -> Result<GeneRef, HgncError> {
        let acc = if let Some(entrez) = &self.entrez_id
            && let Ok(id) = entrez.parse::<u32>()
            && let Ok(a) = Accession::ncbi_gene(id)
        {
            a
        } else if let Some(ens) = &self.ensembl_gene_id
            && let Ok(a) = Accession::ensembl(ens.clone())
        {
            a
        } else if let Some(up) = self.uniprot_ids.first()
            && let Ok(a) = Accession::uniprot(up.clone())
        {
            a
        } else {
            return Err(HgncError::NoUsableAccession {
                symbol: self.symbol.clone(),
            });
        };

        let mut g = GeneRef::new(acc, &self.symbol);
        for prev in &self.prev_symbol {
            g = g.with_prior_symbol(prev);
        }
        Ok(g)
    }

    /// True when the cytogenetic band is on the X chromosome (e.g. `Xp22.13` for `CDKL5`).
    pub fn is_x_linked(&self) -> bool {
        self.location
            .as_deref()
            .map(|loc| {
                let trimmed = loc.trim();
                trimmed.starts_with('X') || trimmed.starts_with('x')
            })
            .unwrap_or(false)
    }
}

pub mod urls {
    use super::API_ROOT;

    pub fn fetch_symbol(symbol: &str) -> String {
        format!("{API_ROOT}/fetch/symbol/{}", urlencoding::encode(symbol))
    }

    pub fn fetch_prev_symbol(symbol: &str) -> String {
        format!(
            "{API_ROOT}/fetch/prev_symbol/{}",
            urlencoding::encode(symbol)
        )
    }

    pub fn fetch_ensembl(ensembl_id: &str) -> String {
        format!(
            "{API_ROOT}/fetch/ensembl_gene_id/{}",
            urlencoding::encode(ensembl_id)
        )
    }
}

pub fn parse_fetch(body: &str) -> Result<Vec<HgncDoc>, HgncError> {
    let env: HgncEnvelope = serde_json::from_str(body)?;
    Ok(env.response.docs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Transcribed from `https://rest.genenames.org/fetch/symbol/ADSS2` on 2026-10-18.
    const ADSS2_FETCH: &str = r#"{
      "responseHeader":{"status":0,"QTime":1},
      "response":{"numFound":1,"start":0,"numFoundExact":true,"docs":[{
        "hgnc_id":"HGNC:292",
        "symbol":"ADSS2",
        "name":"adenylosuccinate synthase 2",
        "prev_symbol":["ADSS"],
        "uniprot_ids":["P30520"],
        "location":"1q44",
        "enzyme_id":["6.3.4.4"],
        "ensembl_gene_id":"ENSG00000035687",
        "gene_group":["Adenylosuccinate synthase family"],
        "gene_group_id":[4107],
        "entrez_id":"159"
      }]}
    }"#;

    const CDKL5_FETCH: &str = r#"{
      "responseHeader":{"status":0,"QTime":1},
      "response":{"numFound":1,"start":0,"numFoundExact":true,"docs":[{
        "hgnc_id":"HGNC:11411",
        "symbol":"CDKL5",
        "name":"cyclin dependent kinase like 5",
        "prev_symbol":["STK9"],
        "uniprot_ids":["O76039"],
        "location":"Xp22.13",
        "enzyme_id":["2.7.11.1"],
        "ensembl_gene_id":"ENSG00000008086",
        "gene_group":["CDKL kinase family"],
        "gene_group_id":[1800],
        "entrez_id":"6792"
      }]}
    }"#;

    #[test]
    fn parses_adss2_and_preserves_symbol_rename_history() {
        let docs = parse_fetch(ADSS2_FETCH).unwrap();
        assert_eq!(docs.len(), 1);
        let d = &docs[0];
        assert_eq!(d.symbol, "ADSS2");
        assert_eq!(d.prev_symbol, vec!["ADSS"]);
        assert_eq!(d.enzyme_id, vec!["6.3.4.4"]);
        assert!(!d.is_x_linked());

        let g = d.to_gene_ref().unwrap();
        assert_eq!(g.accession(), &Accession::NcbiGene(159));
        assert!(g.matches_symbol("ADSS2"));
        assert!(g.matches_symbol("ADSS"));
    }

    #[test]
    fn detects_x_linked_location_for_cdkl5() {
        let docs = parse_fetch(CDKL5_FETCH).unwrap();
        assert!(docs[0].is_x_linked());
        let g = docs[0].to_gene_ref().unwrap();
        assert_eq!(g.query_symbols(), vec!["CDKL5", "STK9"]);
    }

    #[test]
    fn falls_back_through_ensembl_and_uniprot_when_entrez_missing() {
        let ensembl_only = HgncDoc {
            hgnc_id: "HGNC:1".into(),
            symbol: "TEST1".into(),
            name: String::new(),
            prev_symbol: vec![],
            alias_symbol: vec![],
            ensembl_gene_id: Some("ENSG00000138769".into()),
            entrez_id: None,
            uniprot_ids: vec![],
            location: None,
            enzyme_id: vec![],
            gene_group: vec![],
            gene_group_id: vec![],
        };
        assert_eq!(
            ensembl_only.to_gene_ref().unwrap().accession(),
            &Accession::Ensembl("ENSG00000138769".into())
        );

        let uniprot_only = HgncDoc {
            ensembl_gene_id: None,
            uniprot_ids: vec!["P30520".into()],
            ..ensembl_only.clone()
        };
        assert_eq!(
            uniprot_only.to_gene_ref().unwrap().accession(),
            &Accession::UniProt("P30520".into())
        );

        let none_at_all = HgncDoc {
            ensembl_gene_id: None,
            uniprot_ids: vec![],
            ..ensembl_only
        };
        assert!(matches!(
            none_at_all.to_gene_ref(),
            Err(HgncError::NoUsableAccession { .. })
        ));
    }

    #[test]
    fn urls_are_well_formed() {
        assert_eq!(
            urls::fetch_symbol("ADSS2"),
            "https://rest.genenames.org/fetch/symbol/ADSS2"
        );
        assert_eq!(
            urls::fetch_prev_symbol("ADSS"),
            "https://rest.genenames.org/fetch/prev_symbol/ADSS"
        );
        assert_eq!(
            urls::fetch_ensembl("ENSG00000035687"),
            "https://rest.genenames.org/fetch/ensembl_gene_id/ENSG00000035687"
        );
    }
}
