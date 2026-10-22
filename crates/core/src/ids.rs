//! Identifiers that cannot be constructed from nothing.
//!
//! Every type here refuses an empty or obviously-invalid value at construction.
//! That is the point: a citation that does not exist should fail to be typed,
//! not fail to be noticed.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Something was wrong with an identifier's value.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdError {
    #[error("PMID must be a positive integer, got 0")]
    ZeroPmid,
    #[error("{kind} accession must not be empty")]
    EmptyAccession { kind: &'static str },
    #[error("{kind} accession {value:?} is not well formed")]
    MalformedAccession { kind: &'static str, value: String },
    #[error("evidence id must not be empty")]
    EmptyEvidenceId,
}

/// A PubMed identifier. Zero is not a PMID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct Pmid(u32);

impl Pmid {
    pub fn new(value: u32) -> Result<Self, IdError> {
        if value == 0 {
            return Err(IdError::ZeroPmid);
        }
        Ok(Self(value))
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for Pmid {
    type Error = IdError;
    fn try_from(v: u32) -> Result<Self, Self::Error> {
        Self::new(v)
    }
}

impl From<Pmid> for u32 {
    fn from(p: Pmid) -> u32 {
        p.0
    }
}

impl fmt::Display for Pmid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PMID:{}", self.0)
    }
}

/// A stable biological accession.
///
/// Gene *symbols* are deliberately absent from this type. Symbols are input;
/// accessions are identity. See `GeneRef` and decision D-008.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "namespace", content = "id", rename_all = "snake_case")]
pub enum Accession {
    /// e.g. `P30520`
    UniProt(String),
    /// e.g. `ENSG00000138769`
    Ensembl(String),
    /// e.g. `159`
    NcbiGene(u32),
}

impl Accession {
    pub fn uniprot(id: impl Into<String>) -> Result<Self, IdError> {
        let id = id.into();
        let kind = "UniProt";
        if id.is_empty() {
            return Err(IdError::EmptyAccession { kind });
        }
        // Accessions are 6 or 10 alphanumeric characters, uppercase.
        let ok = (id.len() == 6 || id.len() == 10)
            && id
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if !ok {
            return Err(IdError::MalformedAccession { kind, value: id });
        }
        Ok(Self::UniProt(id))
    }

    pub fn ensembl(id: impl Into<String>) -> Result<Self, IdError> {
        let id = id.into();
        let kind = "Ensembl";
        if id.is_empty() {
            return Err(IdError::EmptyAccession { kind });
        }
        if !id.starts_with("ENS") {
            return Err(IdError::MalformedAccession { kind, value: id });
        }
        Ok(Self::Ensembl(id))
    }

    pub fn ncbi_gene(id: u32) -> Result<Self, IdError> {
        if id == 0 {
            return Err(IdError::MalformedAccession {
                kind: "NCBI Gene",
                value: "0".into(),
            });
        }
        Ok(Self::NcbiGene(id))
    }
}

impl fmt::Display for Accession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UniProt(id) => write!(f, "UniProt:{id}"),
            Self::Ensembl(id) => write!(f, "Ensembl:{id}"),
            Self::NcbiGene(id) => write!(f, "NCBIGene:{id}"),
        }
    }
}

/// Opaque handle to a stored evidence record.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EvidenceId(String);

impl EvidenceId {
    pub fn new(id: impl Into<String>) -> Result<Self, IdError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(IdError::EmptyEvidenceId);
        }
        Ok(Self(id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EvidenceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_not_a_pmid() {
        assert_eq!(Pmid::new(0), Err(IdError::ZeroPmid));
        assert!(Pmid::new(38326557).is_ok());
    }

    #[test]
    fn uniprot_accessions_are_shape_checked() {
        assert!(Accession::uniprot("P30520").is_ok());
        assert!(Accession::uniprot("").is_err());
        assert!(Accession::uniprot("p30520").is_err(), "must be uppercase");
        assert!(
            Accession::uniprot("ADSS2").is_err(),
            "a symbol is not an accession"
        );
    }

    #[test]
    fn empty_evidence_ids_are_rejected() {
        assert!(EvidenceId::new("   ").is_err());
        assert!(EvidenceId::new("ev-1").is_ok());
    }

    #[test]
    fn pmid_rejects_zero_through_serde() {
        let err = serde_json::from_str::<Pmid>("0");
        assert!(err.is_err(), "deserialization must not bypass validation");
        let p = Pmid::try_from(42u32).unwrap();
        assert_eq!(p.get(), 42);
        assert_eq!(u32::from(p), 42);
        assert_eq!(p.to_string(), "PMID:42");
    }

    #[test]
    fn ensembl_and_ncbi_accessions_and_evidence_ids_validate_and_display() {
        assert!(Accession::ensembl("").is_err());
        assert!(Accession::ensembl("BAD123").is_err());
        let ens = Accession::ensembl("ENSG00000138769").unwrap();
        assert_eq!(ens.to_string(), "Ensembl:ENSG00000138769");

        assert!(Accession::ncbi_gene(0).is_err());
        let ncbi = Accession::ncbi_gene(159).unwrap();
        assert_eq!(ncbi.to_string(), "NCBIGene:159");

        let up = Accession::uniprot("P30520").unwrap();
        assert_eq!(up.to_string(), "UniProt:P30520");

        let eid = EvidenceId::new("ev-42").unwrap();
        assert_eq!(eid.as_str(), "ev-42");
        assert_eq!(eid.to_string(), "ev-42");
    }
}
