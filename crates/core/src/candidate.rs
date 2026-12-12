//! The four-slot contract.
//!
//! A candidate is not emitted unless all four slots are filled, each with a
//! source. An empty slot **blocks emission**; it does not lower a score.
//!
//! The precedent for not doing this: the 2017 *npj Genomic Medicine* study
//! filled only slot 2 and reported validation rates of 5-11%.
//!
//! [`Candidate`] has private fields and no public constructor. The only way to
//! make one is [`CandidateBuilder::build`], which returns why it refused
//! rather than a partially-populated value.
//!
//! A slot has **three** states, not two ([`SlotState`]). "Nothing filled this
//! slot" and "something filled it and the check failed" both block emission
//! and are different claims — the first about what we could retrieve, the
//! second about the candidate. Collapsing them is `D-035`: the gate was right
//! and the report said `slot4 0` while Slot 4 was blocking 36 of 59
//! candidates. Read a slot through [`CandidateBuilder::slot_report`];
//! [`CandidateBuilder::unfilled`] answers the narrower question and says so.

use crate::compound::CompoundRef;
use crate::evidence::{Evidence, MeasuredEffect};
use crate::gene::GeneRef;
use crate::outcome::{Outcome, OutcomeContext, OutcomeFacts};
use crate::transfer::{TissueBasis, TransferDecision, TransferPolicy, TransferredTissue};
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

/// Why a slot that *was* filled nevertheless blocks emission.
///
/// Typed rather than a prose string because a reason that exists only as prose
/// cannot be counted, and `D-035` is exactly what that costs: the reason was
/// on the record as text and every tally read past it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotFailure {
    /// The safety verdict's risk tier is [`RiskTier::Prohibitive`].
    ProhibitiveRisk,
    /// The direction check returned a negative verdict — either the compound is
    /// associated with causing the phenotype being treated (clozapine for
    /// epilepsy), or the check could not be evaluated and fails closed
    /// (`D-020`, `D-034`). The verdict's own `flags` say which; this state says
    /// only that it did not pass.
    DirectionCheckNotPassed,
    /// An effect size was retrieved and what it measures cannot answer Slot 2:
    /// a promoter reporter, or no stated measurand at all (`D-041`). The
    /// effect's own [`crate::Measurand`] says which. This is a *failure* and
    /// not an absence because the retrieval succeeded — the number is in hand
    /// and it does not mean what the slot asks.
    MeasurandCannotAnswerSlot2,
    /// More indexed publications say the compound moves the target the wrong
    /// way than say it moves it the right way (`D-062`). A failure whether or
    /// not an effect size is in hand: the literature has answered Slot 2's
    /// question, and the answer is the opposite direction.
    ContradictedByLiterature,
    /// Slot 3's only evidence is a tumour-line measurement carried to the
    /// case's tissue, and its measured weight is below the run's threshold
    /// (`D-058`, `D-067`). The candidate becomes a screen lead instead.
    TransferBelowThreshold,
    /// As [`SlotFailure::TransferBelowThreshold`], with no threshold set for
    /// the run. A statement about the run's policy, not about the weight.
    TransferThresholdNotSet,
}

impl fmt::Display for SlotFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::ProhibitiveRisk => "risk tier is prohibitive",
            Self::DirectionCheckNotPassed => "direction check did not pass",
            Self::MeasurandCannotAnswerSlot2 => {
                "effect size does not measure the gene product's abundance or activity"
            }
            Self::ContradictedByLiterature => {
                "more publications report the opposite direction than the route's"
            }
            Self::TransferBelowThreshold => {
                "tissue context is carried from a tumour line at a weight below the threshold"
            }
            Self::TransferThresholdNotSet => {
                "tissue context is carried from a tumour line and no transfer threshold is set"
            }
        };
        f.write_str(s)
    }
}

/// What one slot's evidence amounts to.
///
/// Three states, not two, because **a slot that was filled and failed is not a
/// filled slot** and was indistinguishable from one (`D-035`). The gate was
/// always right — [`CandidateBuilder::build`] has blocked a failed safety
/// verdict since `D-020` — but the abstention report asked
/// `self.safety.is_none()`, so on BM-M011 36 of 59 withheld candidates had a
/// failed direction check and **none** was counted against Slot 4. A correct
/// check whose outcome is discarded on the way to the reader is the same defect
/// class as `D-028`, `D-031`, `D-032`, `D-033` and `D-034`, one step further
/// downstream.
///
/// Only [`SlotState::Filled`] satisfies invariant 1. The other two block
/// emission identically and mean different things.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SlotState {
    /// Nothing was supplied. A statement about what we could retrieve.
    Unfilled,
    /// Supplied and satisfied.
    Filled,
    /// Supplied, and the check it carries came back negative. A statement
    /// about the candidate.
    FilledButFailed { failure: SlotFailure },
}

impl SlotState {
    pub fn is_filled(&self) -> bool {
        matches!(self, Self::Filled)
    }
    pub fn is_unfilled(&self) -> bool {
        matches!(self, Self::Unfilled)
    }
    pub fn failure(&self) -> Option<SlotFailure> {
        match self {
            Self::FilledButFailed { failure } => Some(*failure),
            _ => None,
        }
    }
    /// One word for a tally column.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Unfilled => "unfilled",
            Self::Filled => "filled",
            Self::FilledButFailed { .. } => "failed",
        }
    }
}

impl fmt::Display for SlotState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unfilled => f.write_str("unfilled"),
            Self::Filled => f.write_str("filled"),
            Self::FilledButFailed { failure } => write!(f, "failed ({failure})"),
        }
    }
}

/// The state of all four slots for one candidate.
///
/// Four named fields rather than a map or a `Vec`, so that the contract is
/// visible in the type and a fifth slot cannot be added by accident — and so
/// that no slot can be omitted from a report by forgetting to push it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SlotReport {
    pub target_justification: SlotState,
    pub compound_to_target: SlotState,
    pub tissue_context: SlotState,
    pub safety_direction: SlotState,
}

impl SlotReport {
    pub fn state(&self, slot: Slot) -> SlotState {
        match slot {
            Slot::TargetJustification => self.target_justification,
            Slot::CompoundToTarget => self.compound_to_target,
            Slot::TissueContext => self.tissue_context,
            Slot::SafetyDirection => self.safety_direction,
        }
    }

    /// All four, in contract order.
    pub fn all(&self) -> [(Slot, SlotState); 4] {
        [
            (Slot::TargetJustification, self.target_justification),
            (Slot::CompoundToTarget, self.compound_to_target),
            (Slot::TissueContext, self.tissue_context),
            (Slot::SafetyDirection, self.safety_direction),
        ]
    }

    /// The slots that block emission, whether unfilled or failed.
    pub fn blocked(&self) -> Vec<(Slot, SlotState)> {
        self.all()
            .into_iter()
            .filter(|(_, s)| !s.is_filled())
            .collect()
    }

    /// Unfilled only: the narrow question, under a name that says so. A
    /// report wants [`CandidateBuilder::slot_report`], because a slot that
    /// ran and failed is blocked and not empty (`D-037`).
    pub fn unfilled(&self) -> Vec<Slot> {
        self.all()
            .into_iter()
            .filter(|(_, s)| s.is_unfilled())
            .map(|(slot, _)| slot)
            .collect()
    }

    /// Filled-but-failed only.
    pub fn failed(&self) -> Vec<(Slot, SlotFailure)> {
        self.all()
            .into_iter()
            .filter_map(|(slot, s)| s.failure().map(|f| (slot, f)))
            .collect()
    }

    pub fn all_filled(&self) -> bool {
        self.blocked().is_empty()
    }
}

impl fmt::Display for SlotReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let blocked = self.blocked();
        if blocked.is_empty() {
            return f.write_str("all four slots filled");
        }
        let parts: Vec<String> = blocked
            .iter()
            .map(|(slot, state)| format!("{slot}: {state}"))
            .collect();
        write!(
            f,
            "{} of 4 slots blocked: {}",
            blocked.len(),
            parts.join("; ")
        )
    }
}

fn also_unfilled_suffix(slots: &[Slot]) -> String {
    if slots.is_empty() {
        String::new()
    } else {
        let names: Vec<String> = slots.iter().map(|s| s.to_string()).collect();
        format!("; also unfilled: {}", names.join(", "))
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

/// What a safety flag is a claim about.
///
/// This is a category and not a prefix on a string because a reader — and the
/// report generator — has to be able to ask *which flag failed the check*.
/// Before `D-042` every flag was a bare `String` in one list, and the withheld
/// report quoted `flags.first()` as the reason for a failure. After `D-039`
/// added discounted matches to that same list, clozapine's report read:
///
/// > direction check FAILED: OpenFDA warnings_and_cautions on CLOZAPINE names
/// > "seizure", which CLOZAPINE is indicated for; **treated as the clinical
/// > setting, not a hazard** (OQ-20)
///
/// — the failure explained by the one match that was explicitly not a hazard,
/// while the `boxed_warning` that actually failed it went unmentioned. The gate
/// was right and the report was wrong, which is `D-035`'s shape in the
/// reporting layer.
///
/// The fix is not to sort the strings or to grep them for "hazard". `D-039`'s
/// own lesson is to ask which section said it rather than to reach for another
/// keyword rule; this carries that answer in the type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyFlagKind {
    /// The drug can cause or worsen the phenotype being treated — a label
    /// hazard, an OnSIDES extraction, or a PubTator `CAUSE` edge. This is a
    /// reason Slot 4 did not pass.
    BlockingHazard,
    /// The check could not be run: no hazard vocabulary derived from the case
    /// (`D-020`), or no SPL label retrieved (`D-034`). An unevaluated check
    /// must never report a pass, so this blocks too — and it is a different
    /// claim from a hazard, because it says nothing about the drug.
    CheckNotPerformed,
    /// A hazard-keyword match the label's own indication accounts for
    /// (`OQ-20`, `D-039`) — dantrolene naming malignant hyperthermia because it
    /// treats it. Reported, never dropped, and **never** a reason for failure.
    DiscountedClinicalSetting,
    /// A Layer 1c target upregulation ceiling carried forward. About the
    /// target, not the compound; allopurinol emits carrying two of these.
    TargetCeiling,
    /// Observed, and not about the phenotype being treated — metformin's
    /// lactic-acidosis boxed warning. Worth printing, does not block.
    Informational,
}

impl SafetyFlagKind {
    /// Whether a flag of this kind is a reason the direction check did not
    /// pass. Exactly the two states that set `direction_check_passed = false`.
    pub const fn blocks(self) -> bool {
        matches!(self, Self::BlockingHazard | Self::CheckNotPerformed)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::BlockingHazard => "hazard",
            Self::CheckNotPerformed => "not evaluated",
            Self::DiscountedClinicalSetting => "clinical setting, discounted",
            Self::TargetCeiling => "target ceiling",
            Self::Informational => "informational",
        }
    }
}

/// One observation from the safety pass, with what kind of claim it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyFlag {
    pub kind: SafetyFlagKind,
    pub message: String,
}

impl SafetyFlag {
    pub fn new(kind: SafetyFlagKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn hazard(message: impl Into<String>) -> Self {
        Self::new(SafetyFlagKind::BlockingHazard, message)
    }

    pub fn not_performed(message: impl Into<String>) -> Self {
        Self::new(SafetyFlagKind::CheckNotPerformed, message)
    }

    pub fn discounted(message: impl Into<String>) -> Self {
        Self::new(SafetyFlagKind::DiscountedClinicalSetting, message)
    }

    pub fn target_ceiling(message: impl Into<String>) -> Self {
        Self::new(SafetyFlagKind::TargetCeiling, message)
    }

    pub fn informational(message: impl Into<String>) -> Self {
        Self::new(SafetyFlagKind::Informational, message)
    }

    pub fn blocks(&self) -> bool {
        self.kind.blocks()
    }
}

impl fmt::Display for SafetyFlag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

/// The outcome of the safety pass for one candidate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SafetyVerdict {
    pub risk: RiskTier,
    /// Every observation the pass made, each carrying what kind of claim it is.
    /// Discounted matches live here too and are never silently dropped
    /// (`D-039`) — which is exactly why reading this list positionally was
    /// wrong (`D-042`).
    pub flags: Vec<SafetyFlag>,
    /// Did the label-based direction check pass? A drug that *causes* the
    /// phenotype we are treating fails here (clozapine for epilepsy).
    pub direction_check_passed: bool,
    pub supporting: Vec<Evidence>,
}

/// What a withheld candidate's Slot 4 state was built from (`D-076`).
///
/// A [`SlotReport`] says whether Slot 4 blocked; it cannot say what the pass
/// found. A hazard match the label's own indication accounts for is
/// [`SafetyFlagKind::DiscountedClinicalSetting`] and **never blocks**
/// (`D-039`), so a withheld drug can carry a label that warns about the very
/// phenotype being treated *and* a Slot 4 that passed — dantrolene's shape —
/// and a report without this cannot show it.
///
/// **Two states, not three.** "No verdict was reached" is not stored here:
/// [`SlotReport::safety_direction`] is `Unfilled` exactly when the builder was
/// given no verdict, and one bit written twice drifts, which is the reason
/// this type also omits `direction_check_passed` (`D-035`). `NotRecorded`
/// means "no verdict is carried here", which is true both of a candidate no
/// pass reached and of a report written before this field existed — so the
/// serde default asserts nothing either way, unlike a default that would
/// claim a check ran (`D-034`) or that Layer 1 abstained.
///
/// Carries the tier and the flags and **not** `supporting`: a run holds
/// hundreds of withheld candidates, and the evidence records behind each
/// verdict would be copied onto every one of them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
// Internally tagged, like every other state in these reports (`SlotState` as
// `{"state": ...}`, `RegulatoryStatus` and `IsoformResolution` as
// `{"status": ...}`): one key says which state a consumer has.
#[serde(tag = "state", rename_all = "snake_case")]
pub enum WithheldSafety {
    #[default]
    NotRecorded,
    Evaluated {
        risk: RiskTier,
        flags: Vec<SafetyFlag>,
    },
}

impl WithheldSafety {
    /// Every flag the pass recorded, blocking and reported alike; empty when
    /// no verdict is carried. What a reader of a withheld record needs, since
    /// a discounted match is a flag and not a state (`D-039`).
    pub fn flags(&self) -> &[SafetyFlag] {
        match self {
            Self::Evaluated { flags, .. } => flags,
            Self::NotRecorded => &[],
        }
    }
}

impl SafetyVerdict {
    /// The flags that are reasons the direction check did not pass.
    pub fn blocking_flags(&self) -> impl Iterator<Item = &SafetyFlag> {
        self.flags.iter().filter(|f| f.blocks())
    }

    /// What to quote when explaining why Slot 4 failed.
    ///
    /// `None` when the check passed — a passing check has no failure to
    /// explain, and asking for one is the caller's bug.
    ///
    /// When the check failed and **no** flag blocks, this says so rather than
    /// substituting an unrelated flag. That case is a defect in the pass
    /// itself, and `D-035`'s habit applies: a report must never invent a reason
    /// it cannot source. `flags_and_verdict_agree` asserts it never happens.
    pub fn failure_reason(&self) -> Option<String> {
        if self.direction_check_passed {
            return None;
        }
        let reasons: Vec<&str> = self.blocking_flags().map(|f| f.message.as_str()).collect();
        if reasons.is_empty() {
            return Some(
                "direction check did not pass and no blocking flag was recorded;                  the reason is missing, not absent"
                    .to_string(),
            );
        }
        Some(reasons.join(" AND "))
    }

    /// Whether the flag list and the boolean tell the same story: a failed
    /// check has at least one blocking flag, a passed check has none.
    pub fn flags_and_verdict_agree(&self) -> bool {
        self.blocking_flags().next().is_some() != self.direction_check_passed
    }
}

/// A candidate that satisfied the contract. Construct via [`CandidateBuilder`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    compound: CompoundRef,
    target: GeneRef,
    target_justification: Evidence,
    compound_to_target: MeasuredEffect,
    tissue_context: Evidence,
    tissue_basis: TissueBasis,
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
    /// Whether Slot 3 was measured in the case's tissue or carried from a
    /// tumour line (`D-067`).
    pub fn tissue_basis(&self) -> &TissueBasis {
        &self.tissue_basis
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
    tissue_basis: Option<TissueBasis>,
    /// Set when Slot 3's evidence was a transfer the policy refused.
    tissue_transfer_refused: Option<SlotFailure>,
    safety: Option<SafetyVerdict>,
    contradicted_by_literature: bool,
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
    /// `D-041`: the effect size is in hand and measures the wrong thing. Kept
    /// distinct from [`BuildError::Missing`] because "we have no number" and
    /// "we have a number for something else" are different statements about
    /// what work would close the gap.
    #[error(
        "Slot 2 effect size measures {measurand}, which is not the gene product's abundance or activity"
    )]
    MeasurandCannotAnswerSlot2 { measurand: String },
    /// `D-062`: the opposing literature outnumbers the supporting literature.
    /// Reported whatever else is missing, so a contradiction is never hidden
    /// behind an unfilled slot, and the unfilled slots are named with it.
    #[error(
        "Slot 2 is contradicted: more publications report the opposite direction than the route's{}",
        also_unfilled_suffix(.also_unfilled)
    )]
    ContradictedByLiterature { also_unfilled: Vec<Slot> },
    /// `OQ-15`: a candidate must resolve to a drug with regulatory approval.
    /// Anything else is a `proposed_screens` output. This is **not** a missing
    /// slot — the evidence may be complete and the thing still not be a drug.
    #[error("compound is not an approved drug: {reason}")]
    NotApproved { reason: String },
    /// `D-067`: Slot 3 rests on a tumour-line transfer the run's policy does
    /// not admit. A failure rather than an absence, since the evidence is in
    /// hand at a measured weight.
    #[error("Slot 3 {failure}")]
    TissueTransferNotAdmitted { failure: SlotFailure },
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

    /// Slot 3 measured in the case's own tissue.
    pub fn tissue_context(mut self, e: Evidence) -> Self {
        self.tissue_context = Some(e);
        self.tissue_basis = Some(TissueBasis::Matched);
        self.tissue_transfer_refused = None;
        self
    }

    /// Slot 3 carried from a tumour line at a measured weight (`D-067`).
    /// `policy` decides: an admitted transfer fills the slot and labels the
    /// candidate with its basis; a refused one fails the slot. A matched
    /// Slot 3 already supplied is never replaced by a transfer.
    pub fn tissue_context_transferred(
        mut self,
        e: Evidence,
        transferred: TransferredTissue,
        policy: &TransferPolicy,
    ) -> Self {
        if matches!(self.tissue_basis, Some(TissueBasis::Matched)) {
            return self;
        }
        match policy.decide(transferred.transfer.weight) {
            TransferDecision::Admitted => {
                self.tissue_context = Some(e);
                self.tissue_basis = Some(TissueBasis::Transferred(transferred));
                self.tissue_transfer_refused = None;
            }
            TransferDecision::BelowThreshold { .. } => {
                self.tissue_transfer_refused = Some(SlotFailure::TransferBelowThreshold);
            }
            TransferDecision::ThresholdNotSet => {
                self.tissue_transfer_refused = Some(SlotFailure::TransferThresholdNotSet);
            }
        }
        self
    }

    pub fn safety(mut self, v: SafetyVerdict) -> Self {
        self.safety = Some(v);
        self
    }

    /// Record that the literature contradicts the route (`D-062`). Slot 2 then
    /// fails whether or not an effect size was supplied.
    pub fn contradicted_by_literature(mut self) -> Self {
        self.contradicted_by_literature = true;
        self
    }

    /// The state of all four slots.
    ///
    /// This is what an abstention report must read. The predecessor,
    /// `missing()`, returned only the empty ones and was the whole of `D-035`:
    /// a safety verdict that *existed* and *failed* satisfied it, so the report
    /// said `slot4 0` while `build()` was correctly refusing to emit.
    pub fn slot_report(&self) -> SlotReport {
        let filled_or_not = |present: bool| {
            if present {
                SlotState::Filled
            } else {
                SlotState::Unfilled
            }
        };
        SlotReport {
            target_justification: filled_or_not(self.target_justification.is_some()),
            // Slot 2 can be filled and still fail, since `D-041`: an effect
            // size whose measurand is a promoter reporter or unstated is
            // retrieved, present, and unable to answer what the slot asks. It
            // is reported as this slot's own failure for the same reason
            // `D-037` gave for Slot 4 — a gate that is right and a tally that
            // is silent is the defect, not the gate.
            compound_to_target: match &self.compound_to_target {
                _ if self.contradicted_by_literature => SlotState::FilledButFailed {
                    failure: SlotFailure::ContradictedByLiterature,
                },
                None => SlotState::Unfilled,
                Some(e) if !e.can_fill_slot2() => SlotState::FilledButFailed {
                    failure: SlotFailure::MeasurandCannotAnswerSlot2,
                },
                Some(_) => SlotState::Filled,
            },
            tissue_context: match (&self.tissue_context, self.tissue_transfer_refused) {
                (Some(_), _) => SlotState::Filled,
                (None, Some(failure)) => SlotState::FilledButFailed { failure },
                (None, None) => SlotState::Unfilled,
            },
            // The ordering matches `build()`: a prohibitive tier is reported
            // ahead of a failed direction check.
            safety_direction: match &self.safety {
                None => SlotState::Unfilled,
                Some(v) if v.risk == RiskTier::Prohibitive => SlotState::FilledButFailed {
                    failure: SlotFailure::ProhibitiveRisk,
                },
                Some(v) if !v.direction_check_passed => SlotState::FilledButFailed {
                    failure: SlotFailure::DirectionCheckNotPassed,
                },
                Some(_) => SlotState::Filled,
            },
        }
    }

    /// The safety reading to record on a withheld candidate (`D-076`), taken
    /// from the same verdict [`CandidateBuilder::slot_report`] projects.
    ///
    /// One owner for both projections. A caller that assembled this itself
    /// could disagree with the slot report about whether a check ran, and
    /// then the agreement would be kept by a reader's diligence — which is
    /// what `D-037` replaced `missing()` to stop doing.
    pub fn withheld_safety(&self) -> WithheldSafety {
        match &self.safety {
            None => WithheldSafety::NotRecorded,
            Some(v) => WithheldSafety::Evaluated {
                risk: v.risk,
                flags: v.flags.clone(),
            },
        }
    }

    /// Where this record sorts among the four outcome lists (`D-086`), from
    /// the same fields [`CandidateBuilder::slot_report`] projects, so the two
    /// cannot disagree. `context` is an argument because nothing here can
    /// know it and a default would decide it (`D-028`). `None` only when the
    /// builder names no compound.
    pub fn outcome(&self, context: OutcomeContext) -> Option<Outcome> {
        let slots = self.slot_report();
        Some(crate::outcome::sort(&OutcomeFacts {
            compound: self.compound.as_ref()?,
            target_justified: slots.target_justification.is_filled(),
            effect_state: slots.compound_to_target,
            effect: self.compound_to_target.as_ref(),
            tissue_state: slots.tissue_context,
            tissue_basis: self.tissue_basis.as_ref(),
            safety_state: slots.safety_direction,
            context,
        }))
    }

    /// Which slots are still empty — the narrow question, under a name that
    /// says so. [`CandidateBuilder::slot_report`] is what a report wants.
    pub fn unfilled(&self) -> Vec<Slot> {
        self.slot_report().unfilled()
    }

    /// Emit the candidate, or say exactly why not.
    pub fn build(self) -> Result<Candidate, BuildError> {
        let missing = self.unfilled();
        // A contradicted Slot 2 is failed, not unfilled, so `unfilled()` does
        // not list it and it must be checked before the unwraps below.
        if self.contradicted_by_literature {
            return Err(BuildError::ContradictedByLiterature {
                also_unfilled: missing,
            });
        }
        if !missing.is_empty() {
            return Err(BuildError::Missing(MissingSlots(missing)));
        }
        // Slot 2 before Slot 4, matching contract order. `unfilled()` cannot
        // have caught this: the slot is filled.
        if let Some(e) = &self.compound_to_target
            && !e.can_fill_slot2()
        {
            return Err(BuildError::MeasurandCannotAnswerSlot2 {
                measurand: e.measurand().to_string(),
            });
        }
        if self.tissue_context.is_none()
            && let Some(failure) = self.tissue_transfer_refused
        {
            return Err(BuildError::TissueTransferNotAdmitted { failure });
        }
        let (Some(compound), Some(target)) = (self.compound, self.target) else {
            return Err(BuildError::Unidentified);
        };
        // Unwraps are sound: `unfilled()` just proved all four are present.
        let safety = self.safety.expect("checked by unfilled()");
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
            target_justification: self.target_justification.expect("checked by unfilled()"),
            compound_to_target: self.compound_to_target.expect("checked by unfilled()"),
            tissue_context: self.tissue_context.expect("checked by unfilled()"),
            tissue_basis: self.tissue_basis.unwrap_or(TissueBasis::Matched),
            safety,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compound::{ApprovalPathway, CompoundAccession, RegulatoryStatus};
    use crate::evidence::{ClaimType, Confidence, ExperimentalCondition, Levels, Measurand};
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
            Measurand::Transcript,
            "NGN2 glutamatergic neurons",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            Provenance::primary(Pmid::new(38326557).unwrap(), Some("Rarebase".into())),
        )
        .unwrap()
        .with_padj(0.059)
    }

    fn safe() -> SafetyVerdict {
        SafetyVerdict {
            risk: RiskTier::Moderate,
            flags: vec![SafetyFlag::target_ceiling(
                "CDKL2 has an EMT role in breast cancer",
            )],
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

    /// `D-062`: a contradiction blocks with four slots supplied, and it is
    /// Slot 2's own failure whether or not an effect size was supplied, so a
    /// tally counts it rather than reading an empty slot.
    #[test]
    fn a_contradiction_fails_slot_two_with_or_without_an_effect_size() {
        let with_effect = full().contradicted_by_literature();
        assert_eq!(
            with_effect.slot_report().compound_to_target.failure(),
            Some(SlotFailure::ContradictedByLiterature)
        );
        assert_eq!(
            with_effect.build().unwrap_err(),
            BuildError::ContradictedByLiterature {
                also_unfilled: vec![]
            }
        );

        let without_effect = CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
            .target_justification(ev("ev-1", "paralog"))
            .tissue_context(ev("ev-2", "expressed in cortex"))
            .safety(safe())
            .contradicted_by_literature();
        let report = without_effect.slot_report();
        assert_eq!(
            report.compound_to_target.failure(),
            Some(SlotFailure::ContradictedByLiterature)
        );
        assert!(report.unfilled().is_empty());
        assert_eq!(
            without_effect.build().unwrap_err(),
            BuildError::ContradictedByLiterature {
                also_unfilled: vec![]
            }
        );

        // With another slot unfilled the error still names Slot 2.
        let also_missing = CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
            .target_justification(ev("ev-1", "paralog"))
            .safety(safe())
            .contradicted_by_literature();
        let err = also_missing.build().unwrap_err();
        assert_eq!(
            err,
            BuildError::ContradictedByLiterature {
                also_unfilled: vec![Slot::TissueContext]
            }
        );
        let text = err.to_string();
        assert!(text.starts_with("Slot 2 is contradicted"), "{text}");
        assert!(text.contains("also unfilled: tissue"), "{text}");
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
    fn unfilled_lists_slots_without_consuming_the_builder() {
        let b = CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
            .compound_to_target(effect());
        assert_eq!(b.unfilled().len(), 3);
        assert_eq!(b.unfilled().len(), 3, "unfilled() must not be destructive");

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
        assert_eq!(builder.unfilled(), vec![Slot::CompoundToTarget]);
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

    #[test]
    fn a_prohibitive_tier_is_reported_ahead_of_a_failed_direction_check() {
        // Both halves of the verdict fail. `slot_report` and `build` must name
        // the same one, or the tally and the gate tell different stories.
        let both = SafetyVerdict {
            risk: RiskTier::Prohibitive,
            flags: vec![SafetyFlag::hazard("boxed warning: seizures")],
            direction_check_passed: false,
            supporting: vec![],
        };
        let builder = full().safety(both);
        let report = builder.slot_report();
        assert_eq!(
            report.safety_direction,
            SlotState::FilledButFailed {
                failure: SlotFailure::ProhibitiveRisk
            }
        );
        assert_eq!(report.safety_direction.label(), "failed");
        assert_eq!(
            report.to_string(),
            "1 of 4 slots blocked: safety direction: failed (risk tier is prohibitive)"
        );
        // Failed is not unfilled: the narrow question still finds nothing.
        assert!(builder.unfilled().is_empty());
        assert_eq!(builder.build().unwrap_err(), BuildError::ProhibitiveRisk);
    }

    #[test]
    fn a_full_report_says_so_and_every_state_has_its_own_word() {
        let report = full().slot_report();
        assert!(report.all_filled());
        assert_eq!(report.to_string(), "all four slots filled");
        assert_eq!(SlotState::Unfilled.label(), "unfilled");
        assert_eq!(SlotState::Filled.label(), "filled");
        assert_eq!(SlotState::Filled.to_string(), "filled");
        assert_eq!(SlotState::Unfilled.failure(), None);
        assert_eq!(
            SlotState::FilledButFailed {
                failure: SlotFailure::MeasurandCannotAnswerSlot2
            }
            .to_string(),
            "failed (effect size does not measure the gene product's abundance or activity)"
        );
    }

    #[test]
    fn only_a_hazard_or_an_unperformed_check_blocks() {
        let cases = [
            (SafetyFlag::hazard("h"), true, "hazard"),
            (SafetyFlag::not_performed("n"), true, "not evaluated"),
            (
                SafetyFlag::discounted("d"),
                false,
                "clinical setting, discounted",
            ),
            (SafetyFlag::target_ceiling("t"), false, "target ceiling"),
            (SafetyFlag::informational("i"), false, "informational"),
        ];
        for (flag, blocks, label) in cases {
            assert_eq!(flag.blocks(), blocks, "{label}");
            assert_eq!(flag.kind.label(), label);
            // A flag displays as its message and nothing else, because the
            // message is what a withheld record quotes.
            assert_eq!(flag.to_string(), flag.message);
        }
    }

    #[test]
    fn a_failure_reason_quotes_every_blocking_flag_and_never_a_discounted_one() {
        // Clozapine's shape (`D-042`): one discounted match and one hazard on
        // the same label. The reason must be the hazard, whatever the order.
        let clozapine = SafetyVerdict {
            risk: RiskTier::High,
            flags: vec![
                SafetyFlag::discounted("seizure in warnings: treated as the clinical setting"),
                SafetyFlag::hazard("boxed_warning: seizure"),
                SafetyFlag::not_performed("no hazard keywords for this case"),
            ],
            direction_check_passed: false,
            supporting: vec![],
        };
        assert!(clozapine.flags_and_verdict_agree());
        assert_eq!(
            clozapine.failure_reason().unwrap(),
            "boxed_warning: seizure AND no hazard keywords for this case"
        );
        // A passing check has no failure to explain.
        assert_eq!(safe().failure_reason(), None);
        assert!(safe().flags_and_verdict_agree());
    }

    #[test]
    fn a_failed_check_with_no_blocking_flag_says_its_reason_is_missing() {
        let unsourced = SafetyVerdict {
            risk: RiskTier::Moderate,
            flags: vec![SafetyFlag::informational("label consulted")],
            direction_check_passed: false,
            supporting: vec![],
        };
        // The flags and the boolean disagree, and the report must not paper
        // over that by quoting the nearest string.
        assert!(!unsourced.flags_and_verdict_agree());
        let reason = unsourced.failure_reason().unwrap();
        assert!(reason.contains("no blocking flag was recorded"), "{reason}");
        assert!(
            reason.contains("the reason is missing, not absent"),
            "{reason}"
        );
        assert!(!reason.contains("label consulted"), "{reason}");

        // And a passed check carrying a blocking flag disagrees the other way.
        let contradictory = SafetyVerdict {
            direction_check_passed: true,
            flags: vec![SafetyFlag::hazard("myopathy")],
            ..unsourced
        };
        assert!(!contradictory.flags_and_verdict_agree());
    }

    fn transferred() -> TransferredTissue {
        TransferredTissue {
            from_cell_lines: vec!["A549".into()],
            transfer: crate::transfer::measured_weight(
                crate::tissue::Tissue::Brain,
                crate::transfer::TransferBasis::OneTumourLine,
            )
            .unwrap(),
        }
    }

    fn at_least(v: f64) -> TransferPolicy {
        TransferPolicy::Threshold {
            at_least: crate::transfer::TransferThreshold::new(v).unwrap(),
        }
    }

    fn three_slots() -> CandidateBuilder {
        CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
            .target_justification(ev("s1", "paralog"))
            .compound_to_target(effect())
            .safety(safe())
    }

    #[test]
    fn an_admitted_transfer_fills_slot_three_and_the_candidate_names_it() {
        let c = three_slots()
            .tissue_context_transferred(ev("s3", "A549"), transferred(), &at_least(0.02))
            .build()
            .unwrap();
        assert_eq!(c.tissue_basis(), &TissueBasis::Transferred(transferred()));
    }

    #[test]
    fn a_refused_transfer_fails_slot_three_and_blocks_emission() {
        for (policy, failure) in [
            (TransferPolicy::NotSet, SlotFailure::TransferThresholdNotSet),
            (at_least(0.05), SlotFailure::TransferBelowThreshold),
        ] {
            let b =
                three_slots().tissue_context_transferred(ev("s3", "A549"), transferred(), &policy);
            assert_eq!(
                b.slot_report().tissue_context,
                SlotState::FilledButFailed { failure }
            );
            assert!(b.unfilled().is_empty());
            assert_eq!(
                b.build().unwrap_err(),
                BuildError::TissueTransferNotAdmitted { failure }
            );
        }
    }

    #[test]
    fn a_matched_slot_three_is_kept_whichever_order_the_two_arrive_in() {
        let first = three_slots()
            .tissue_context(ev("s3", "NGN2"))
            .tissue_context_transferred(ev("t", "A549"), transferred(), &TransferPolicy::NotSet)
            .build()
            .unwrap();
        assert_eq!(first.tissue_basis(), &TissueBasis::Matched);
        let second = three_slots()
            .tissue_context_transferred(ev("t", "A549"), transferred(), &TransferPolicy::NotSet)
            .tissue_context(ev("s3", "NGN2"))
            .build()
            .unwrap();
        assert_eq!(second.tissue_basis(), &TissueBasis::Matched);
    }
}
