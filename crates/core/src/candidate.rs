//! The four-slot contract.
//!
//! A candidate is not emitted unless all four slots are filled, each with a
//! source. An empty slot **blocks emission**; it does not lower a score.
//!
//! The precedent for not doing this: the 2017 *npj Genomic Medicine* study
//! filled only slot 2 and reported validation rates of 5-11%.
//!
//! [`Candidate`] has private fields and no public constructor. The only way to
//! make one is [`CandidateBuilder::build`], which returns the list of missing
//! slots rather than a partially-populated value.

use crate::compound::CompoundRef;
use crate::evidence::{Evidence, MeasuredEffect};
use crate::gene::GeneRef;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Which of the four slots a candidate is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    /// Why this gene, in this direction.
    TargetJustification,
    /// What moves it, with an effect size and a citation.
    CompoundToTarget,
    /// Whether it reaches the right tissue.
    TissueContext,
    /// Whether pushing this direction is safe.
    SafetyDirection,
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::TargetJustification => "target justification",
            Self::CompoundToTarget => "compound -> target effect",
            Self::TissueContext => "tissue/context plausibility",
            Self::SafetyDirection => "safety direction",
        };
        f.write_str(s)
    }
}

/// A candidate could not be emitted because slots were empty.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct MissingSlots(pub Vec<Slot>);

impl fmt::Display for MissingSlots {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<String> = self.0.iter().map(|s| s.to_string()).collect();
        write!(
            f,
            "candidate withheld; {} of 4 slots unfilled: {}",
            self.0.len(),
            names.join(", ")
        )
    }
}

/// How risky pushing this target in this direction looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskTier {
    Low,
    Moderate,
    High,
    /// Known to be unsafe. A candidate carrying this is never emitted.
    Prohibitive,
}

/// The outcome of the safety pass for one candidate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SafetyVerdict {
    pub risk: RiskTier,
    /// e.g. "CDKL2 has a documented EMT role in breast cancer".
    pub flags: Vec<String>,
    /// Did the label-based direction check pass? A drug that *causes* the
    /// phenotype we are treating fails here (clozapine for epilepsy).
    pub direction_check_passed: bool,
    pub supporting: Vec<Evidence>,
}

/// A candidate that satisfied the contract. Construct via [`CandidateBuilder`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    compound: CompoundRef,
    target: GeneRef,
    target_justification: Evidence,
    compound_to_target: MeasuredEffect,
    tissue_context: Evidence,
    safety: SafetyVerdict,
}

impl Candidate {
    /// The resolved compound. `compound().name()` for display; the accession
    /// is identity (`D-036`).
    pub fn compound(&self) -> &CompoundRef {
        &self.compound
    }
    pub fn target(&self) -> &GeneRef {
        &self.target
    }
    pub fn target_justification(&self) -> &Evidence {
        &self.target_justification
    }
    pub fn compound_to_target(&self) -> &MeasuredEffect {
        &self.compound_to_target
    }
    pub fn tissue_context(&self) -> &Evidence {
        &self.tissue_context
    }
    pub fn safety(&self) -> &SafetyVerdict {
        &self.safety
    }

    /// True when any supporting claim was reasoned to rather than read.
    /// Reports must surface this.
    pub fn rests_on_inference(&self) -> bool {
        self.target_justification.is_inferred()
            || self.compound_to_target.provenance().is_inferred()
            || self.tissue_context.is_inferred()
    }
}

/// Accumulates slots. Nothing is emitted until all four are present.
#[derive(Debug, Clone, Default)]
pub struct CandidateBuilder {
    compound: Option<CompoundRef>,
    target: Option<GeneRef>,
    target_justification: Option<Evidence>,
    compound_to_target: Option<MeasuredEffect>,
    tissue_context: Option<Evidence>,
    safety: Option<SafetyVerdict>,
}

/// Why a candidate was not emitted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    #[error("{0}")]
    Missing(MissingSlots),
    #[error("compound and target must both be named before building")]
    Unidentified,
    #[error("safety verdict is prohibitive; candidate must not be emitted")]
    ProhibitiveRisk,
    #[error("direction check failed: this compound is associated with causing the phenotype")]
    DirectionCheckFailed,
    /// `OQ-15`: a candidate must resolve to a drug with regulatory approval.
    /// Anything else is a `proposed_screens` output. This is **not** a missing
    /// slot — the evidence may be complete and the thing still not be a drug.
    #[error("compound is not an approved drug: {reason}")]
    NotApproved { reason: String },
}

impl CandidateBuilder {
    /// Both identities are required up front. There is deliberately no
    /// constructor taking a compound *name*: `D-034` found `BRD-A32241587`
    /// emitted as a four-slot candidate because `compound` was a bare
    /// `String`, so a screening-library identifier was indistinguishable from
    /// a drug. See [`CompoundRef`].
    pub fn new(compound: CompoundRef, target: GeneRef) -> Self {
        Self {
            compound: Some(compound),
            target: Some(target),
            ..Default::default()
        }
    }

    pub fn target_justification(mut self, e: Evidence) -> Self {
        self.target_justification = Some(e);
        self
    }

    pub fn compound_to_target(mut self, e: MeasuredEffect) -> Self {
        self.compound_to_target = Some(e);
        self
    }

    pub fn tissue_context(mut self, e: Evidence) -> Self {
        self.tissue_context = Some(e);
        self
    }

    pub fn safety(mut self, v: SafetyVerdict) -> Self {
        self.safety = Some(v);
        self
    }

    /// Which slots are still empty. Useful for the abstention report: "we got
    /// three of four, here is the one we could not fill".
    pub fn missing(&self) -> Vec<Slot> {
        let mut m = Vec::new();
        if self.target_justification.is_none() {
            m.push(Slot::TargetJustification);
        }
        if self.compound_to_target.is_none() {
            m.push(Slot::CompoundToTarget);
        }
        if self.tissue_context.is_none() {
            m.push(Slot::TissueContext);
        }
        if self.safety.is_none() {
            m.push(Slot::SafetyDirection);
        }
        m
    }

    /// Emit the candidate, or say exactly why not.
    pub fn build(self) -> Result<Candidate, BuildError> {
        let missing = self.missing();
        if !missing.is_empty() {
            return Err(BuildError::Missing(MissingSlots(missing)));
        }
        let (Some(compound), Some(target)) = (self.compound, self.target) else {
            return Err(BuildError::Unidentified);
        };
        // Unwraps are sound: `missing()` just proved all four are present.
        let safety = self.safety.expect("checked by missing()");
        if safety.risk == RiskTier::Prohibitive {
            return Err(BuildError::ProhibitiveRisk);
        }
        if !safety.direction_check_passed {
            return Err(BuildError::DirectionCheckFailed);
        }
        // `OQ-15`, decided 2026-10-29: approved only. Checked last of the three
        // non-slot rejections so that a prohibitive-risk or wrong-direction
        // finding -- both statements about the biology -- is reported ahead of
        // a statement about the compound's paperwork.
        if let Some(reason) = compound.status().rejection_reason() {
            return Err(BuildError::NotApproved { reason });
        }
        Ok(Candidate {
            compound,
            target,
            target_justification: self.target_justification.expect("checked by missing()"),
            compound_to_target: self.compound_to_target.expect("checked by missing()"),
            tissue_context: self.tissue_context.expect("checked by missing()"),
            safety,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compound::{ApprovalPathway, CompoundAccession, RegulatoryStatus};
    use crate::evidence::{ClaimType, Confidence};
    use crate::gene::known;
    use crate::ids::{EvidenceId, Pmid};
    use crate::provenance::Provenance;

    fn ev(id: &str, statement: &str) -> Evidence {
        Evidence {
            id: EvidenceId::new(id).unwrap(),
            claim: ClaimType::ParalogOf,
            subject: "CDKL2".into(),
            object: "CDKL5".into(),
            provenance: Provenance::primary(Pmid::new(38326557).unwrap(), None),
            confidence: Confidence::new(0.8).unwrap(),
            statement: statement.into(),
        }
    }

    fn effect() -> MeasuredEffect {
        MeasuredEffect::new(
            "Allopurinol",
            known::cdkl2().unwrap(),
            2.53_f64.log2(),
            "NGN2 glutamatergic neurons",
            Provenance::primary(Pmid::new(38326557).unwrap(), Some("Rarebase".into())),
        )
        .unwrap()
        .with_padj(0.059)
    }

    fn safe() -> SafetyVerdict {
        SafetyVerdict {
            risk: RiskTier::Moderate,
            flags: vec!["CDKL2 has an EMT role in breast cancer".into()],
            direction_check_passed: true,
            supporting: vec![],
        }
    }

    /// Allopurinol as the live pipeline resolves it, from its real cached SPL
    /// label: UNII `63CZ7GJN5I`, approved under `ANDA075798`.
    fn allopurinol() -> CompoundRef {
        CompoundRef::new(
            "Allopurinol",
            RegulatoryStatus::Approved {
                pathway: ApprovalPathway::AbbreviatedNewDrug,
                application_number: "ANDA075798".into(),
                accession: CompoundAccession::unii("63CZ7GJN5I").unwrap(),
            },
        )
    }

    fn full() -> CandidateBuilder {
        CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
            .target_justification(ev("ev-1", "CDKL2 phosphorylates EB2, a CDKL5 substrate"))
            .compound_to_target(effect())
            .tissue_context(ev("ev-2", "CDKL2 is expressed in cortex and hippocampus"))
            .safety(safe())
    }

    #[test]
    fn three_of_four_slots_emits_nothing() {
        let err = CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
            .target_justification(ev("ev-1", "paralog"))
            .compound_to_target(effect())
            .tissue_context(ev("ev-2", "expressed in cortex"))
            .build()
            .unwrap_err();

        match err {
            BuildError::Missing(MissingSlots(slots)) => {
                assert_eq!(slots, vec![Slot::SafetyDirection]);
            }
            other => panic!("expected a missing-slot error, got {other:?}"),
        }
    }

    #[test]
    fn an_empty_builder_names_all_four() {
        let err = CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
            .build()
            .unwrap_err();
        let BuildError::Missing(MissingSlots(slots)) = err else {
            panic!("expected missing slots");
        };
        assert_eq!(slots.len(), 4);
        // The message has to be usable in an abstention report.
        assert!(MissingSlots(slots).to_string().contains("4 of 4"));
    }

    #[test]
    fn all_four_slots_emit_a_candidate() {
        let c = full().build().unwrap();
        assert_eq!(c.compound().name(), "Allopurinol");
        assert_eq!(
            c.compound().accession().map(|a| a.to_string()),
            Some("UNII:63CZ7GJN5I".to_string()),
            "a candidate carries a resolved accession, not just a name"
        );
        assert_eq!(c.target().symbol(), "CDKL2");
        assert!((c.compound_to_target().fold_change() - 2.53).abs() < 1e-9);
        assert!(!c.rests_on_inference());
    }

    #[test]
    fn a_failed_direction_check_blocks_emission() {
        // The clozapine-for-epilepsy case: everything present, but the drug
        // is associated with causing the phenotype.
        let v = SafetyVerdict {
            direction_check_passed: false,
            ..safe()
        };
        assert_eq!(
            full().safety(v).build().unwrap_err(),
            BuildError::DirectionCheckFailed
        );
    }

    #[test]
    fn prohibitive_risk_blocks_emission() {
        let v = SafetyVerdict {
            risk: RiskTier::Prohibitive,
            ..safe()
        };
        assert_eq!(
            full().safety(v).build().unwrap_err(),
            BuildError::ProhibitiveRisk
        );
    }

    #[test]
    fn inference_anywhere_is_surfaced() {
        let inferred = Evidence {
            provenance: Provenance::inferred(vec![], "AMPK logic only"),
            ..ev("ev-3", "plausible pathway link")
        };
        let c = full().tissue_context(inferred).build().unwrap();
        assert!(
            c.rests_on_inference(),
            "a report must not present this as fully stated"
        );
    }

    #[test]
    fn missing_lists_slots_without_consuming_the_builder() {
        let b = CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
            .compound_to_target(effect());
        assert_eq!(b.missing().len(), 3);
        assert_eq!(b.missing().len(), 3, "missing() must not be destructive");

        let c = full().build().unwrap();
        assert_eq!(c.target_justification().subject, "CDKL2");
        assert_eq!(c.tissue_context().subject, "CDKL2");
        assert_eq!(c.safety().risk, RiskTier::Moderate);

        let unid = CandidateBuilder::default()
            .target_justification(ev("ev-1", "a"))
            .compound_to_target(effect())
            .tissue_context(ev("ev-2", "b"))
            .safety(safe())
            .build()
            .unwrap_err();
        assert_eq!(unid, BuildError::Unidentified);
    }

    #[test]
    fn an_unapproved_compound_blocks_emission_even_with_four_full_slots() {
        // `OQ-15`. The evidence can be complete and the thing still not be a
        // drug: `BRD-A32241587` was emitted as a four-slot candidate before
        // `D-036`, and it is a Broad screening-library identifier.
        let brd = CompoundRef::unresolved("BRD-A32241587");
        let err = CandidateBuilder::new(brd, known::cdkl2().unwrap())
            .target_justification(ev("ev-1", "paralog"))
            .compound_to_target(effect())
            .tissue_context(ev("ev-2", "expressed in cortex"))
            .safety(safe())
            .build()
            .unwrap_err();
        let BuildError::NotApproved { reason } = err else {
            panic!("expected NotApproved, got {err:?}");
        };
        assert!(reason.contains("BRD-A32241587"), "{reason}");
        assert!(reason.contains("did not resolve"), "{reason}");
    }

    #[test]
    fn a_missing_slot_is_reported_ahead_of_an_unapproved_compound() {
        // Ordering matters for the abstention report: "we had no effect size"
        // is a statement about the evidence and must not be hidden behind a
        // statement about the compound's paperwork. `missing()` is also
        // unaffected by approval, because an unapproved compound is not a
        // missing slot.
        let brd = CompoundRef::unresolved("PD-0325901");
        let builder = CandidateBuilder::new(brd, known::cdkl2().unwrap())
            .target_justification(ev("ev-1", "paralog"))
            .tissue_context(ev("ev-2", "cortex"))
            .safety(safe());
        assert_eq!(builder.missing(), vec![Slot::CompoundToTarget]);
        assert!(matches!(
            builder.build().unwrap_err(),
            BuildError::Missing(_)
        ));
    }

    #[test]
    fn a_marketed_but_unapproved_compound_is_rejected_and_says_which_kind() {
        // The homeopathic case, measured: 429 of 1,705 cached SPL labels carry
        // no application number. They have real labels and clear a hazard scan
        // exactly as allopurinol does, so only this gate separates them.
        let homeopathic = CompoundRef::new(
            "LACHESIS MUTA VENOM",
            RegulatoryStatus::MarketedWithoutApproval {
                accession: CompoundAccession::unii("U14A832J8D").unwrap(),
            },
        );
        let err = CandidateBuilder::new(homeopathic, known::cdkl2().unwrap())
            .target_justification(ev("ev-1", "paralog"))
            .compound_to_target(effect())
            .tissue_context(ev("ev-2", "cortex"))
            .safety(safe())
            .build()
            .unwrap_err();
        let BuildError::NotApproved { reason } = err else {
            panic!("expected NotApproved, got {err:?}");
        };
        assert!(reason.contains("no application number"), "{reason}");

        // And a monograph drug is rejected for a *different* stated reason,
        // because "lawfully marketed OTC" and "no approval at all" are not the
        // same claim.
        let mono = CompoundRef::new(
            "HYDROGEN PEROXIDE",
            RegulatoryStatus::MarketedUnderMonograph {
                reference: "M003".into(),
                accession: CompoundAccession::unii("BBX060AN9V").unwrap(),
            },
        );
        let err = CandidateBuilder::new(mono, known::cdkl2().unwrap())
            .target_justification(ev("ev-1", "paralog"))
            .compound_to_target(effect())
            .tissue_context(ev("ev-2", "cortex"))
            .safety(safe())
            .build()
            .unwrap_err();
        let BuildError::NotApproved { reason } = err else {
            panic!("expected NotApproved, got {err:?}");
        };
        assert!(reason.contains("monograph M003"), "{reason}");
        assert!(reason.contains("proposed_screens"), "{reason}");
    }
}
