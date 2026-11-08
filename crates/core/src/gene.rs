//! Genes are accessions. Symbols are input.
//!
//! # Why this type exists
//!
//! Two failure modes already cost this project real time:
//!
//! 1. A paper wrote "ADSS" without saying which isoform. Resolving it needed
//!    the antibody's immunogen -> `NP_001117.2` -> `P30520` -> ADSS2.
//! 2. HGNC renamed `ADSS`->`ADSS2` and `ADSSL1`->`ADSS1`. A modern-symbol
//!    lookup against a pre-2021 file matches nothing, and **the failure looks
//!    like absence rather than error** - the most dangerous shape a bug can
//!    take here.
//!
//! So [`GeneRef`] cannot be built from a symbol alone, and it carries the
//! historical symbols needed to match old sources. See decision D-008.

use crate::ids::{Accession, IdError};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A gene, identified by accession, with the symbols it has been known by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneRef {
    /// The accession. This is identity.
    accession: Accession,
    /// Current HGNC symbol, for display.
    symbol: String,
    /// Symbols this gene was previously filed under. Used for matching old
    /// sources; never for identity.
    prior_symbols: Vec<String>,
}

impl GeneRef {
    /// Build a gene reference. There is deliberately no constructor that takes
    /// a symbol without an accession.
    pub fn new(accession: Accession, symbol: impl Into<String>) -> Self {
        Self {
            accession,
            symbol: symbol.into(),
            prior_symbols: Vec::new(),
        }
    }

    /// Record a symbol this gene used to be called.
    pub fn with_prior_symbol(mut self, prior: impl Into<String>) -> Self {
        let prior = prior.into();
        if !prior.is_empty() && !self.prior_symbols.contains(&prior) {
            self.prior_symbols.push(prior);
        }
        self
    }

    pub fn accession(&self) -> &Accession {
        &self.accession
    }

    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    pub fn prior_symbols(&self) -> &[String] {
        &self.prior_symbols
    }

    /// Does `candidate` name this gene, in any era?
    ///
    /// Use when scanning a source that may predate a rename. Case-insensitive,
    /// because file conventions vary and a case mismatch is not a real miss.
    pub fn matches_symbol(&self, candidate: &str) -> bool {
        let c = candidate.trim();
        self.symbol.eq_ignore_ascii_case(c)
            || self.prior_symbols.iter().any(|p| p.eq_ignore_ascii_case(c))
    }

    /// Every symbol worth querying a source with, current first.
    pub fn query_symbols(&self) -> Vec<&str> {
        let mut v = vec![self.symbol.as_str()];
        v.extend(self.prior_symbols.iter().map(String::as_str));
        v
    }
}

impl fmt::Display for GeneRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} [{}]", self.symbol, self.accession)
    }
}

/// The genes this project keeps coming back to, with their real accessions and
/// rename history. Handy for tests and for the anchor cases.
pub mod known {
    use super::*;

    /// ADSS2, NCBI gene 159. Filed as `ADSS` before the 2021 HGNC rename, which
    /// is how it appears in LINCS and in Cheng 2022.
    pub fn adss2() -> Result<GeneRef, IdError> {
        Ok(GeneRef::new(Accession::ncbi_gene(159)?, "ADSS2").with_prior_symbol("ADSS"))
    }

    /// ADSS1, the disease gene. Filed as `ADSSL1` before the rename. Absent
    /// from the L1000 gene space entirely.
    pub fn adss1() -> Result<GeneRef, IdError> {
        Ok(GeneRef::new(Accession::uniprot("Q8N142")?, "ADSS1").with_prior_symbol("ADSSL1"))
    }

    /// CDKL2, NCBI gene 8999. The compensating paralog in the CDKL5 case.
    pub fn cdkl2() -> Result<GeneRef, IdError> {
        Ok(GeneRef::new(Accession::ncbi_gene(8999)?, "CDKL2"))
    }

    /// CDKL5, NCBI gene 6792. The disease gene.
    pub fn cdkl5() -> Result<GeneRef, IdError> {
        Ok(GeneRef::new(Accession::ncbi_gene(6792)?, "CDKL5"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symbol_alone_is_not_a_gene() {
        // There is no `GeneRef::from_symbol`. The only constructor takes an
        // accession, so this is enforced at compile time; the test documents it.
        let g = GeneRef::new(Accession::ncbi_gene(8999).unwrap(), "CDKL2");
        assert_eq!(g.accession(), &Accession::NcbiGene(8999));
    }

    #[test]
    fn historical_symbols_match_old_sources() {
        let adss2 = known::adss2().unwrap();
        // How a 2026 source names it:
        assert!(adss2.matches_symbol("ADSS2"));
        // How LINCS and Cheng 2022 name it:
        assert!(adss2.matches_symbol("ADSS"));
        // And it is NOT the disease gene, under either spelling:
        assert!(!adss2.matches_symbol("ADSS1"));
        assert!(!adss2.matches_symbol("ADSSL1"));
    }

    #[test]
    fn the_two_adss_genes_never_match_each_other() {
        let (a1, a2) = (known::adss1().unwrap(), known::adss2().unwrap());
        assert_ne!(a1.accession(), a2.accession());
        for s in a1.query_symbols() {
            assert!(!a2.matches_symbol(s), "{s} must not resolve to ADSS2");
        }
        for s in a2.query_symbols() {
            assert!(!a1.matches_symbol(s), "{s} must not resolve to ADSS1");
        }
    }

    #[test]
    fn query_symbols_lead_with_the_current_one() {
        assert_eq!(
            known::adss2().unwrap().query_symbols(),
            vec!["ADSS2", "ADSS"]
        );
    }

    #[test]
    fn symbol_matching_ignores_case_and_padding() {
        let g = known::cdkl2().unwrap();
        assert!(g.matches_symbol(" cdkl2 "));
    }

    #[test]
    fn a_gene_prints_its_accession_and_keeps_its_rename_history() {
        let adss1 = known::adss1().unwrap();
        assert_eq!(adss1.to_string(), "ADSS1 [UniProt:Q8N142]");
        assert_eq!(adss1.prior_symbols(), ["ADSSL1".to_string()]);
        // Recording the same prior symbol twice, or an empty one, adds nothing.
        let again = adss1.with_prior_symbol("ADSSL1").with_prior_symbol("");
        assert_eq!(again.prior_symbols(), ["ADSSL1".to_string()]);
        assert_eq!(known::cdkl5().unwrap().prior_symbols(), [] as [String; 0]);
    }
}
