//! Core types for the rare-disease repurposing platform.
//!
//! This crate exists to make three project rules impossible to break, rather
//! than merely documented. See `ARCHITECTURE.md` and `CLAUDE.md` at the repo
//! root; the short version:
//!
//! 1. **Inferred never becomes stated.** [`provenance::Provenance::Inferred`]
//!    has no transition into any other variant, and neither has
//!    [`provenance::Provenance::FigureReading`]: a number a model read off a
//!    chart is never relabelled as one the paper states (`D-068`).
//! 2. **Genes are accessions, not symbols.** [`gene::GeneRef`] cannot be built
//!    from a symbol, and carries rename history so pre-2021 sources still match.
//! 3. **Four slots or nothing.** [`candidate::Candidate`] has no public
//!    constructor; [`candidate::CandidateBuilder::build`] returns the missing
//!    slots instead of a partial value.
//!
//! Everything downstream compiles against these.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod candidate;
pub mod compound;
pub mod disease_model;
pub mod evidence;
pub mod exposure;
pub mod gene;
pub mod gene_class;
pub mod ids;
pub mod markup;
pub mod outcome;
pub mod phenotype;
pub mod provenance;
pub mod screen;
pub mod tissue;
pub mod transfer;

pub use candidate::{
    BuildError, Candidate, CandidateBuilder, RiskTier, SafetyFlag, SafetyFlagKind, SafetyVerdict,
    Slot, SlotFailure, SlotReport, SlotState, WithheldSafety,
};
pub use compound::{
    ApprovalPathway, CompoundAccession, CompoundRef, NonUsJurisdiction, RegulatoryStatus,
};
pub use evidence::{
    ClaimType, Confidence, ContextMatch, CuratedEvidence, Direction, Evidence,
    ExperimentalCondition, LevelUnits, Levels, Measurand, MeasuredEffect,
};
pub use gene::GeneRef;
pub use gene_class::{EvidenceCeiling, GeneClass, TranscriptReach};
pub use ids::{Accession, EvidenceId, Pmid};
pub use phenotype::PhenotypeFamily;
pub use provenance::{DbSource, EvidenceTier, FigureDocument, FigureLocus, L1000Tier, Provenance};
pub use screen::{
    AssembledShortlist, CellModel, ScreenArm, ScreenReadouts, Shortlist, ShortlistEntry,
};

/// What the platform concluded for one case.
///
/// Abstention is a first-class verdict, not an absence of one. Every case
/// produces a report; negatives run the same pipeline. See decision D-010.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum CaseVerdict {
    /// Candidates cleared the contract, best first.
    Candidates(Vec<Candidate>),
    /// Nothing cleared it. Says what was missing and what would change it.
    Abstained {
        /// Plain statement of why, e.g. "no druggable paralog: CDKL2 carries an
        /// oncogenic ceiling; ICK is not expressed in cortex".
        reason: String,
        /// Which slots could not be filled, across all attempted candidates.
        unfilled: Vec<Slot>,
        /// The experiment that would resolve it — often a proposed screen.
        would_change_this: Vec<String>,
    },
}

impl CaseVerdict {
    pub fn abstained(&self) -> bool {
        matches!(self, Self::Abstained { .. })
    }

    pub fn candidate_count(&self) -> usize {
        match self {
            Self::Candidates(c) => c.len(),
            Self::Abstained { .. } => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abstention_carries_a_reason_and_a_next_step() {
        let v = CaseVerdict::Abstained {
            reason: "no measured upregulator in a tissue-relevant system".into(),
            unfilled: vec![Slot::CompoundToTarget],
            would_change_this: vec![
                "screen the 20-compound shortlist in NGN2 neurons with RNA-seq readout".into(),
            ],
        };
        assert!(v.abstained());
        assert_eq!(v.candidate_count(), 0);

        // An abstention must survive serialization intact; it is a deliverable.
        let json = serde_json::to_string(&v).unwrap();
        let back: CaseVerdict = serde_json::from_str(&json).unwrap();
        assert_eq!(back, v);
    }

    #[test]
    fn an_empty_candidate_list_is_not_an_abstention() {
        // Distinguishable on purpose: "we found none" and "we did not conclude"
        // are different claims.
        let v = CaseVerdict::Candidates(vec![]);
        assert!(!v.abstained());
        assert_eq!(v.candidate_count(), 0);
    }
}
