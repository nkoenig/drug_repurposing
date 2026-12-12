//! The four outcome lists (`D-086`): every candidate record is sorted, none
//! is withheld.
//!
//! A record lands in exactly one of [`OutcomeList::Reachable`],
//! [`OutcomeList::DeliveryGap`], [`OutcomeList::Unresolved`] or
//! [`OutcomeList::Rejected`], and each list has a different next step. What
//! used to block emission -- an unapproved compound, a failed safety check --
//! is a label on the record instead. A list says what is known; the labels
//! say how far to trust it, so every renderer prints every one of them.
//!
//! [`sort`] is the one rule. It takes facts and returns a list, and it holds
//! no threshold: how far a compound gets the target is the **reach score**,
//! a number on the record, never a pass or a fail (`OQ-42`, the human's
//! decision).

use crate::candidate::{SlotFailure, SlotState};
use crate::compound::CompoundRef;
use crate::evidence::{ContextMatch, LevelUnits, Levels, Measurand, MeasuredEffect};
use crate::gene::GeneRef;
use crate::provenance::EvidenceTier;
use crate::transfer::TissueBasis;
use serde::{Deserialize, Serialize};

/// Which list a record is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeList {
    /// The effect is measured or predicted in the disease's tissue, at a dose
    /// a patient receives, with a reach score saying how far it gets.
    Reachable,
    /// The target responds and the effect needed is beyond what approved
    /// drugs deliver. Nothing produces this yet: it waits on the measured
    /// ceiling of achievable effects. A low reach score is not a delivery
    /// gap; it is a low score in `reachable`.
    DeliveryGap,
    /// Cannot be judged. The record names the missing measurement.
    Unresolved,
    /// The evidence says the compound does not move the target the right way.
    Rejected,
}

impl OutcomeList {
    pub const ALL: [Self; 4] = [
        Self::Reachable,
        Self::DeliveryGap,
        Self::Unresolved,
        Self::Rejected,
    ];

    pub const fn label(&self) -> &'static str {
        match self {
            Self::Reachable => "reachable",
            Self::DeliveryGap => "delivery gap",
            Self::Unresolved => "unresolved",
            Self::Rejected => "rejected",
        }
    }

    /// What a reader does with a record in this list.
    pub const fn next_step(&self) -> &'static str {
        match self {
            Self::Reachable => "candidate for further validation",
            Self::DeliveryGap => {
                "dose optimisation, formulation, or another compound on the same pathway"
            }
            Self::Unresolved => "get the measurement each record names",
            Self::Rejected => "none, unless new data appears",
        }
    }
}

/// Why a record is not reachable, in the three kinds that have different
/// next steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapType {
    /// The compound acts, and whether an approved dose delivers that effect
    /// in the tissue is unknown or short.
    Exposure,
    /// No evidence in the tissue the disease affects.
    Context,
    /// No measured amount for this compound on this target at all.
    NoData,
}

impl GapType {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Exposure => "exposure",
            Self::Context => "context",
            Self::NoData => "no data",
        }
    }
}

/// Whether the effect was measured or predicted.
///
/// Nothing produces [`Self::Predicted`] yet: no compound-response model is
/// wired in. The state exists so that a prediction, when one arrives, cannot
/// be recorded as anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceClass {
    Measured,
    Predicted,
    /// No amount, measured or predicted.
    None,
}

impl EvidenceClass {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Predicted => "predicted",
            Self::None => "none",
        }
    }
}

/// The dose an effect was observed at, against what a patient receives.
///
/// Nothing produces [`Self::ApprovedHuman`] yet (`OQ-43`): it needs a source
/// linking an approved dose to a concentration in the tissue, and this
/// repository holds none. Until one exists no record can be reachable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoseBasis {
    /// Shown to be reached in the tissue at an approved human dose.
    ApprovedHuman,
    /// The experiment states its dose, and nothing links that dose to what
    /// a patient receives.
    Screening,
    /// The source does not say, or nobody has linked it to a human dose.
    Unspecified,
}

impl DoseBasis {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::ApprovedHuman => "approved human dose",
            Self::Screening => "experimental dose, not shown to be an approved human dose",
            Self::Unspecified => "dose basis unspecified",
        }
    }
}

/// What a passed safety check covers, printed wherever one is shown
/// (`D-075`): a narrow pass must not read as a clearance.
pub const SAFETY_PASS_SCOPE: &str = "A passed safety check means only that the phenotype-hazard check found nothing blocking \
     on the drug's label. Nothing asked whether the drug's own risk is proportionate to a \
     quality-of-life indication; that judgement is the clinician's.";

/// What the lists cover, printed with them: the records that are not sorted.
pub const NOT_SORTED_HERE: &str = "Every record this run built is in exactly one list. Not sorted here: a pathway comparator \
     for a compound already listed on a measured amount, a screen row that moves the target \
     the wrong way, knowledge-graph predictions past the audited top few, and the \
     disease-model route, which reports its own lists.";

/// What the safety check said, as a label. It does not choose the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "safety", rename_all = "snake_case")]
pub enum SafetyLabel {
    Passed,
    /// The check ran and came back against the compound.
    Flagged {
        failure: SlotFailure,
    },
    /// No verdict was reached for this pair. Not a pass.
    NotChecked,
}

impl SafetyLabel {
    pub fn of(slot: SlotState) -> Self {
        match slot {
            SlotState::Filled => Self::Passed,
            SlotState::FilledButFailed { failure } => Self::Flagged { failure },
            SlotState::Unfilled => Self::NotChecked,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Passed => {
                "safety check passed (label warnings about the treated phenotype only)".into()
            }
            Self::Flagged { failure } => format!("SAFETY FLAG: {failure}"),
            Self::NotChecked => "SAFETY NOT CHECKED".into(),
        }
    }

    pub const fn is_passed(&self) -> bool {
        matches!(self, Self::Passed)
    }
}

/// Where the tissue evidence stands, as a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TissueLabel {
    /// Measured in the case's own tissue.
    Matched,
    /// Carried from a tumour line at a weight the run's policy admitted.
    Transferred,
    /// A tumour-line transfer the run's policy did not admit.
    TransferNotAdmitted,
    /// The tissue evidence stands, and it comes from a different experiment
    /// from the one that measured the amount. The amount itself was not
    /// measured in the disease's tissue.
    OtherExperiment,
    /// No tissue evidence.
    None,
}

impl TissueLabel {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Matched => "tissue matched",
            Self::Transferred => "tissue transferred from a tumour line",
            Self::TransferNotAdmitted => "tumour-line transfer not admitted",
            Self::OtherExperiment => "tissue evidence from another experiment than the amount",
            Self::None => "no tissue evidence",
        }
    }

    /// Whether the amount itself stands in the disease's tissue, matched or
    /// admitted.
    pub const fn stands(&self) -> bool {
        matches!(self, Self::Matched | Self::Transferred)
    }
}

/// The labels a record carries into every report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutcomeLabels {
    /// The compound's regulatory status, as `CompoundRef` words it.
    pub regulatory_status: String,
    /// Whether the compound is an approved drug.
    pub approved_drug: bool,
    pub safety: SafetyLabel,
    pub evidence_class: EvidenceClass,
    pub tissue: TissueLabel,
    pub dose_basis: DoseBasis,
    /// What the effect measured, when there is one.
    pub measurand: Option<Measurand>,
    /// Whether the levels were read in the same context as the fold change.
    pub levels_context: Option<ContextMatch>,
    /// The tier of the source behind the amount (invariant 2).
    #[serde(default)]
    pub evidence_tier: Option<EvidenceTier>,
    /// Where the amount comes from, as its provenance cites it.
    #[serde(default)]
    pub effect_source: Option<String>,
    /// The experiment the amount holds under, when the source states it.
    #[serde(default)]
    pub condition: Option<String>,
    /// The product whose label the identity and safety check were read from,
    /// when it is not the name asked for (`D-078`).
    #[serde(default)]
    pub identity_from_label_of: Option<String>,
}

/// A source tier in words.
pub const fn tier_label(tier: EvidenceTier) -> &'static str {
    match tier {
        EvidenceTier::Inferred => "inferred, not stated by a source",
        EvidenceTier::FigureReading => "read from a figure by a model",
        EvidenceTier::Computed => "computed",
        EvidenceTier::Database => "database",
        EvidenceTier::Primary => "primary source",
    }
}

impl OutcomeLabels {
    /// The labels that argue against acting on the record, in words. Empty
    /// when none does.
    pub fn cautions(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.approved_drug {
            out.push(format!("NOT AN APPROVED DRUG ({})", self.regulatory_status));
        }
        if !self.safety.is_passed() {
            out.push(self.safety.label());
        }
        if let Some(label) = &self.identity_from_label_of {
            out.push(format!(
                "IDENTITY AND SAFETY READ FROM THE LABEL OF {label}, not the name asked for"
            ));
        }
        if self.evidence_class == EvidenceClass::Predicted {
            out.push("PREDICTED, not measured".into());
        }
        if self.evidence_tier == Some(EvidenceTier::Inferred) {
            out.push("AMOUNT INFERRED, not stated by a source".into());
        }
        out
    }

    /// Every label, in the order a row prints them. One writer, so no
    /// renderer can leave one out.
    pub fn all(&self) -> Vec<String> {
        let mut out = vec![
            format!("identity: {}", self.regulatory_status),
            self.safety.label(),
            match self.evidence_class {
                EvidenceClass::None => "no amount".to_string(),
                c => c.label().to_string(),
            },
        ];
        if let Some(t) = self.evidence_tier {
            out.push(format!("source tier: {}", tier_label(t)));
        }
        if let Some(src) = &self.effect_source {
            out.push(format!("source: {src}"));
        }
        if let Some(m) = &self.measurand {
            out.push(format!("measures {m}"));
        }
        out.push(match &self.condition {
            Some(c) => format!("condition: {c}"),
            None => "condition not stated".to_string(),
        });
        out.push(self.tissue.label().to_string());
        out.push(self.dose_basis.label().to_string());
        if let Some(c) = self.levels_context {
            out.push(format!("levels context {c}"));
        }
        out
    }
}

/// The amounts behind a record, where they are known.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutcomeAmounts {
    pub fold_change: f64,
    pub baseline_level: Option<f64>,
    pub resulting_level: Option<f64>,
    pub reference_level: Option<f64>,
    pub units: Option<LevelUnits>,
    pub levels_source: Option<String>,
    /// The reach score: the resulting level as a fraction of the disease
    /// gene's reference level. `0.5` is half of normal, `1.0` is parity, and
    /// it may exceed `1.0`. A number to read and sort by; nothing compares it
    /// to a bar.
    pub reach: Option<f64>,
}

impl OutcomeAmounts {
    /// The reach score in words, with the context it holds under in the same
    /// sentence, so it cannot be quoted without it (`D-044`).
    pub fn reach_sentence(&self, context: Option<ContextMatch>) -> Option<String> {
        let reach = self.reach?;
        let pct = reach * 100.0;
        Some(match context {
            Some(ContextMatch::Exact) => format!(
                "reach {reach:.2}: the resulting level is {pct:.0}% of the disease gene's normal level, both read in the effect's own system"
            ),
            _ => format!(
                "reach {reach:.2}: {pct:.0}% of the disease gene's normal level, with the levels carried from a different system than the effect, so NOT a context-matched figure"
            ),
        })
    }
}

/// Where one record was sorted and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub list: OutcomeList,
    /// `None` exactly when the record is reachable or rejected.
    pub gap: Option<GapType>,
    /// One sentence: what decided the list.
    pub reason: String,
    /// The measurement that would move the record, when one would.
    pub missing: Option<String>,
    pub amounts: Option<OutcomeAmounts>,
    pub labels: OutcomeLabels,
}

/// The facts [`sort`] decides on. Built by `CandidateBuilder::outcome`.
#[derive(Debug, Clone)]
pub struct OutcomeFacts<'a> {
    pub compound: &'a CompoundRef,
    pub target_justified: bool,
    /// Slot 2's state, and the effect when one was supplied.
    pub effect_state: SlotState,
    pub effect: Option<&'a MeasuredEffect>,
    pub tissue_state: SlotState,
    pub tissue_basis: Option<&'a TissueBasis>,
    pub safety_state: SlotState,
    pub context: OutcomeContext,
}

/// What the caller knows about a record and the builder cannot. Every field
/// is required: a default would decide it (`D-028`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeContext {
    pub dose_basis: DoseBasis,
    pub tissue_source: TissueSource,
    pub proposal: Proposal,
}

/// Whether the tissue evidence is the amount's own experiment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TissueSource {
    EffectsOwnSystem,
    AnotherExperiment,
}

/// What kind of proposal a record is, which decides the words for what it
/// is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Proposal {
    /// A compound proposed to change the record's target gene.
    OnTarget,
    /// A compound acting on a pathway node, listed against the disease gene.
    PathwayNode { node: String },
    /// A knowledge-graph prediction for the disease. It names no target.
    DiseasePrediction,
}

/// Sort one record into its list.
///
/// The order of the checks is the order of what must be known first: whether
/// the target is justified, whether the compound moves it, where, at what
/// dose, and to what level. Approval and safety choose no list.
pub fn sort(f: &OutcomeFacts<'_>) -> Outcome {
    let tissue = match (f.tissue_state, f.tissue_basis) {
        (SlotState::Filled, _)
            if f.effect.is_some() && f.context.tissue_source == TissueSource::AnotherExperiment =>
        {
            TissueLabel::OtherExperiment
        }
        (SlotState::Filled, Some(TissueBasis::Transferred(_))) => TissueLabel::Transferred,
        (SlotState::Filled, _) => TissueLabel::Matched,
        (SlotState::FilledButFailed { .. }, _) => TissueLabel::TransferNotAdmitted,
        (SlotState::Unfilled, _) => TissueLabel::None,
    };
    let usable_effect = f.effect.filter(|_| f.effect_state.is_filled());
    let context_match = f.effect.and_then(|e| match e.levels() {
        Levels::Known { context_match, .. } => Some(*context_match),
        Levels::NotAvailable => None,
    });
    let labels = OutcomeLabels {
        regulatory_status: f.compound.status().summary(),
        approved_drug: f.compound.is_emittable(),
        safety: SafetyLabel::of(f.safety_state),
        // An amount in hand is measured whether or not it can be used: a
        // contradicted or wrong-measurand reading is still a measurement.
        evidence_class: if f.effect.is_some() {
            EvidenceClass::Measured
        } else {
            EvidenceClass::None
        },
        tissue,
        dose_basis: f.context.dose_basis,
        measurand: f.effect.map(|e| e.measurand().clone()),
        levels_context: context_match,
        evidence_tier: f.effect.map(MeasuredEffect::tier),
        effect_source: f.effect.map(|e| e.provenance().citation()),
        condition: f
            .effect
            .and_then(|e| e.condition().description().map(str::to_string)),
        identity_from_label_of: f
            .compound
            .name_differs_from_label()
            .then(|| f.compound.label_name().map(str::to_string))
            .flatten(),
    };
    let amounts = f.effect.map(|e| {
        let (baseline, reference, units, source) = match e.levels() {
            Levels::Known {
                baseline,
                reference,
                units,
                source,
                ..
            } => (
                Some(*baseline),
                Some(*reference),
                Some(*units),
                Some(source.clone()),
            ),
            Levels::NotAvailable => (None, None, None, None),
        };
        OutcomeAmounts {
            fold_change: e.fold_change(),
            baseline_level: baseline,
            resulting_level: e.resulting_level(),
            reference_level: reference,
            units,
            levels_source: source,
            // Levels known not to correspond to the effect's system support
            // no fraction of normal at all.
            reach: e
                .reference_ratio()
                .filter(|_| context_match != Some(ContextMatch::Mismatched)),
        }
    });
    let done = |list, gap, reason: String, missing: Option<String>| Outcome {
        list,
        gap,
        reason,
        missing,
        amounts: amounts.clone(),
        labels: labels.clone(),
    };
    let unresolved = |gap, reason: &str, missing: &str| {
        done(
            OutcomeList::Unresolved,
            Some(gap),
            reason.to_string(),
            Some(missing.to_string()),
        )
    };

    if let SlotState::FilledButFailed {
        failure: SlotFailure::ContradictedByLiterature,
    } = f.effect_state
    {
        return done(
            OutcomeList::Rejected,
            None,
            "more publications report the opposite direction than this one".into(),
            None,
        );
    }
    match &f.context.proposal {
        Proposal::DiseasePrediction => {
            return unresolved(
                GapType::NoData,
                "a knowledge-graph prediction for the disease: it names no target and measures nothing",
                "a target the compound acts on, and a measured amount of that effect",
            );
        }
        Proposal::PathwayNode { node } if usable_effect.is_none() => {
            return unresolved(
                GapType::NoData,
                &format!(
                    "a pathway comparator acting on {node}, not on a compensating gene; no amount of its effect is measured"
                ),
                &format!("a measured effect of the compound on {node} in the disease's tissue"),
            );
        }
        _ => {}
    }
    if !f.target_justified {
        return unresolved(
            GapType::NoData,
            "nothing justifies acting on this target",
            "a reason to act on this target",
        );
    }
    let Some(effect) = usable_effect else {
        return match f.effect_state {
            SlotState::FilledButFailed { .. } => unresolved(
                GapType::NoData,
                "an amount was found and it does not measure the gene's product",
                "how much the compound changes the target's transcript, protein or activity",
            ),
            _ => unresolved(
                GapType::NoData,
                "proposed, with no measured or predicted amount",
                "how much the compound changes the target",
            ),
        };
    };
    match tissue {
        TissueLabel::Matched | TissueLabel::Transferred => {}
        TissueLabel::OtherExperiment => {
            return unresolved(
                GapType::Context,
                "the amount is measured in one system and the tissue evidence comes from another experiment",
                "the same amount measured in the disease's tissue",
            );
        }
        TissueLabel::TransferNotAdmitted => {
            return match f.tissue_state {
                SlotState::FilledButFailed {
                    failure: SlotFailure::TransferThresholdNotSet,
                } => unresolved(
                    GapType::Context,
                    "the amount is measured in a tumour line, and this run set no threshold for carrying it to the disease's tissue",
                    "a transfer threshold for the run, which is the team's to set, or the same amount in the disease's tissue",
                ),
                _ => unresolved(
                    GapType::Context,
                    "the amount is measured in a tumour line whose transfer to the disease's tissue is below the run's threshold",
                    "the same amount measured in the disease's tissue",
                ),
            };
        }
        TissueLabel::None => {
            return unresolved(
                GapType::Context,
                "the amount is measured, and not in the tissue the disease affects",
                "the same amount measured in the disease's tissue",
            );
        }
    }
    if f.context.dose_basis != DoseBasis::ApprovedHuman {
        return unresolved(
            GapType::Exposure,
            "the amount is measured in the right tissue; whether an approved dose delivers it there is not established",
            "whether an approved human dose reaches the tested concentration in the tissue",
        );
    }
    match (effect.levels(), context_match) {
        (Levels::NotAvailable, _) => unresolved(
            GapType::NoData,
            "the fold change is known and the level it starts from is not",
            "the target's level and the disease gene's normal level, from one dataset",
        ),
        (_, Some(ContextMatch::Mismatched)) => unresolved(
            GapType::NoData,
            "the levels in hand come from a system known not to correspond to the effect's",
            "the target's level and the disease gene's normal level in the effect's own system",
        ),
        _ if effect.reference_ratio().is_none() => unresolved(
            GapType::NoData,
            "the disease gene's normal level reads zero in the levels' dataset, so no fraction of normal can be stated",
            "a dataset in which the disease gene's normal level is measurable",
        ),
        _ => done(
            OutcomeList::Reachable,
            None,
            "moves the target in the right tissue at an approved dose; the reach score says how far"
                .into(),
            None,
        ),
    }
}

/// One sorted record of a report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutcomeRecord {
    pub compound: CompoundRef,
    pub target: GeneRef,
    pub source_engine: String,
    pub outcome: Outcome,
    /// The four-slot record behind this one, by position in the same report.
    #[serde(default)]
    pub detail: RecordDetail,
}

/// Where a sorted record's four-slot detail sits in its report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "detail", rename_all = "snake_case")]
pub enum RecordDetail {
    /// `emitted_candidates[index]`.
    Emitted { index: usize },
    /// `withheld_candidates[index]`.
    Withheld { index: usize },
    /// The report carries no four-slot record for this one: the same pair
    /// already has one from another engine.
    #[default]
    NotCarried,
}

/// A report's sorted records.
///
/// Two states, because a report written before `D-086` carries no sorting and
/// that is not the same claim as a run that sorted nothing (`D-023`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "sorted", rename_all = "snake_case")]
pub enum OutcomeLists {
    /// The report predates the four lists.
    #[default]
    NotSorted,
    Sorted {
        records: Vec<OutcomeRecord>,
    },
}

impl OutcomeLists {
    /// Every record, or `None` when the report was never sorted.
    pub fn records(&self) -> Option<&[OutcomeRecord]> {
        match self {
            Self::NotSorted => None,
            Self::Sorted { records } => Some(records),
        }
    }

    /// The records of one list, in the order that list is read.
    ///
    /// `reachable` is ordered by reach score, highest first. Every other list
    /// is ordered by the size of the change in either direction, largest
    /// first, records with no amount last. Neither order is a rank of merit: the labels still decide how
    /// far a record can be trusted.
    pub fn in_list(&self, list: OutcomeList) -> Vec<&OutcomeRecord> {
        let mut out: Vec<&OutcomeRecord> = self
            .records()
            .unwrap_or_default()
            .iter()
            .filter(|r| r.outcome.list == list)
            .collect();
        let fold = |r: &OutcomeRecord| r.outcome.amounts.as_ref().map(|a| a.fold_change.ln().abs());
        let reach = |r: &OutcomeRecord| r.outcome.amounts.as_ref().and_then(|a| a.reach);
        out.sort_by(|a, b| match list {
            OutcomeList::Reachable => reach(b)
                .unwrap_or(f64::NEG_INFINITY)
                .total_cmp(&reach(a).unwrap_or(f64::NEG_INFINITY)),
            _ => fold(b)
                .unwrap_or(f64::NEG_INFINITY)
                .total_cmp(&fold(a).unwrap_or(f64::NEG_INFINITY)),
        });
        out
    }

    /// How many records each list holds, in [`OutcomeList::ALL`] order.
    pub fn counts(&self) -> Option<[usize; 4]> {
        let records = self.records()?;
        let mut n = [0; 4];
        for r in records {
            n[OutcomeList::ALL
                .iter()
                .position(|l| *l == r.outcome.list)
                .expect("ALL names every list")] += 1;
        }
        Some(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compound::{ApprovalPathway, CompoundAccession, RegulatoryStatus};
    use crate::evidence::ExperimentalCondition;
    use crate::gene::known;
    use crate::provenance::Provenance;

    fn drug() -> CompoundRef {
        CompoundRef::new(
            "Allopurinol",
            RegulatoryStatus::Approved {
                pathway: ApprovalPathway::AbbreviatedNewDrug,
                application_number: "ANDA075798".into(),
                accession: CompoundAccession::unii("63CZ7GJN5I").unwrap(),
            },
        )
    }

    fn gene() -> GeneRef {
        known::cdkl2().unwrap()
    }

    fn effect(log2: f64, levels: Levels) -> MeasuredEffect {
        MeasuredEffect::new(
            "Allopurinol",
            gene(),
            log2,
            Measurand::Transcript,
            "test neurons",
            ExperimentalCondition::Unstated,
            levels,
            Provenance::computed("test", "0", 0),
        )
        .expect("a valid effect")
    }

    fn levels(baseline: f64, reference: f64) -> Levels {
        Levels::Known {
            baseline,
            reference,
            units: LevelUnits::Tpm,
            source: "test atlas".into(),
            context_match: ContextMatch::Exact,
        }
    }

    fn facts<'a>(
        compound: &'a CompoundRef,
        effect: Option<&'a MeasuredEffect>,
        tissue: SlotState,
        dose: DoseBasis,
    ) -> OutcomeFacts<'a> {
        OutcomeFacts {
            compound,
            target_justified: true,
            effect_state: if effect.is_some() {
                SlotState::Filled
            } else {
                SlotState::Unfilled
            },
            effect,
            tissue_state: tissue,
            tissue_basis: None,
            safety_state: SlotState::Filled,
            context: OutcomeContext {
                dose_basis: dose,
                tissue_source: TissueSource::EffectsOwnSystem,
                proposal: Proposal::OnTarget,
            },
        }
    }

    #[test]
    fn a_proposal_with_no_amount_is_unresolved_and_names_the_amount() {
        let d = drug();
        let o = sort(&facts(
            &d,
            None,
            SlotState::Unfilled,
            DoseBasis::Unspecified,
        ));
        assert_eq!(o.list, OutcomeList::Unresolved);
        assert_eq!(o.gap, Some(GapType::NoData));
        assert!(o.missing.unwrap().contains("how much"));
        assert_eq!(o.labels.evidence_class, EvidenceClass::None);
        assert!(o.amounts.is_none());
    }

    #[test]
    fn a_measured_effect_outside_the_tissue_is_a_context_gap() {
        let d = drug();
        let e = effect(1.0, Levels::NotAvailable);
        let o = sort(&facts(
            &d,
            Some(&e),
            SlotState::Unfilled,
            DoseBasis::Screening,
        ));
        assert_eq!(
            (o.list, o.gap),
            (OutcomeList::Unresolved, Some(GapType::Context))
        );
    }

    #[test]
    fn a_screening_concentration_is_never_reachable_however_large_the_effect() {
        let d = drug();
        let e = effect(3.0, levels(10.0, 10.0));
        let o = sort(&facts(
            &d,
            Some(&e),
            SlotState::Filled,
            DoseBasis::Screening,
        ));
        assert_eq!(
            (o.list, o.gap),
            (OutcomeList::Unresolved, Some(GapType::Exposure))
        );
        assert_eq!(o.amounts.unwrap().resulting_level, Some(80.0));
    }

    #[test]
    fn at_an_approved_dose_reach_is_a_score_and_never_a_bar() {
        let d = drug();
        let reaches = effect(1.0, levels(5.0, 10.0));
        let o = sort(&facts(
            &d,
            Some(&reaches),
            SlotState::Filled,
            DoseBasis::ApprovedHuman,
        ));
        assert_eq!((o.list, o.gap), (OutcomeList::Reachable, None));

        let short = effect(1.0, levels(1.0, 10.0));
        let o = sort(&facts(
            &d,
            Some(&short),
            SlotState::Filled,
            DoseBasis::ApprovedHuman,
        ));
        // A fifth of normal is a low score in the same list, not another list.
        assert_eq!(o.list, OutcomeList::Reachable);
        assert!((o.amounts.unwrap().reach.unwrap() - 0.2).abs() < 1e-9);

        let unscaled = effect(1.0, Levels::NotAvailable);
        let o = sort(&facts(
            &d,
            Some(&unscaled),
            SlotState::Filled,
            DoseBasis::ApprovedHuman,
        ));
        assert_eq!(
            (o.list, o.gap),
            (OutcomeList::Unresolved, Some(GapType::NoData))
        );
    }

    #[test]
    fn a_contradicted_effect_is_rejected_whatever_else_is_known() {
        let d = drug();
        let e = effect(1.0, levels(5.0, 10.0));
        let mut f = facts(&d, Some(&e), SlotState::Filled, DoseBasis::ApprovedHuman);
        f.effect_state = SlotState::FilledButFailed {
            failure: SlotFailure::ContradictedByLiterature,
        };
        let o = sort(&f);
        assert_eq!((o.list, o.gap), (OutcomeList::Rejected, None));
        // The measurement it contradicts is still shown.
        assert_eq!(o.labels.evidence_class, EvidenceClass::Measured);
        assert!((o.amounts.unwrap().fold_change - 2.0).abs() < 1e-9);
    }

    #[test]
    fn tissue_evidence_from_another_experiment_is_a_context_gap() {
        let d = drug();
        let e = effect(1.0, levels(5.0, 10.0));
        let mut f = facts(&d, Some(&e), SlotState::Filled, DoseBasis::ApprovedHuman);
        f.context.tissue_source = TissueSource::AnotherExperiment;
        let o = sort(&f);
        assert_eq!(
            (o.list, o.gap),
            (OutcomeList::Unresolved, Some(GapType::Context))
        );
        assert_eq!(o.labels.tissue, TissueLabel::OtherExperiment);
        assert!(!o.reason.contains("right tissue"));
    }

    #[test]
    fn a_refused_transfer_names_the_threshold_when_none_was_set() {
        let d = drug();
        let e = effect(1.0, levels(5.0, 10.0));
        let unset = SlotState::FilledButFailed {
            failure: SlotFailure::TransferThresholdNotSet,
        };
        let o = sort(&facts(&d, Some(&e), unset, DoseBasis::ApprovedHuman));
        assert_eq!(o.gap, Some(GapType::Context));
        assert!(o.missing.unwrap().contains("transfer threshold"));
        let below = SlotState::FilledButFailed {
            failure: SlotFailure::TransferBelowThreshold,
        };
        let o = sort(&facts(&d, Some(&e), below, DoseBasis::ApprovedHuman));
        assert!(!o.missing.unwrap().contains("threshold"));
    }

    #[test]
    fn reach_is_never_stated_without_its_context() {
        let d = drug();
        let with = |context_match, reference| {
            effect(
                1.0,
                Levels::Known {
                    baseline: 5.0,
                    reference,
                    units: LevelUnits::Tpm,
                    source: "test atlas".into(),
                    context_match,
                },
            )
        };
        let sorted = |e: &MeasuredEffect| {
            sort(&facts(
                &d,
                Some(e),
                SlotState::Filled,
                DoseBasis::ApprovedHuman,
            ))
        };

        let o = sorted(&with(ContextMatch::Transferred, 10.0));
        assert_eq!(o.list, OutcomeList::Reachable);
        let sentence = o
            .amounts
            .unwrap()
            .reach_sentence(o.labels.levels_context)
            .unwrap();
        assert!(
            sentence.contains("NOT a context-matched figure"),
            "{sentence}"
        );

        // Levels known not to correspond give no score and no place.
        let o = sorted(&with(ContextMatch::Mismatched, 10.0));
        assert_eq!(
            (o.list, o.gap),
            (OutcomeList::Unresolved, Some(GapType::NoData))
        );
        assert_eq!(o.amounts.unwrap().reach, None);

        // A zero reference is known levels, and says so.
        let o = sorted(&with(ContextMatch::Exact, 0.0));
        assert_eq!(o.list, OutcomeList::Unresolved);
        assert!(o.reason.contains("reads zero"), "{}", o.reason);
    }

    #[test]
    fn a_pathway_comparator_and_a_disease_prediction_say_what_they_are() {
        let d = drug();
        let mut f = facts(&d, None, SlotState::Unfilled, DoseBasis::Unspecified);
        f.context.proposal = Proposal::PathwayNode { node: "XDH".into() };
        let o = sort(&f);
        assert!(o.reason.contains("XDH") && o.missing.unwrap().contains("XDH"));

        f.context.proposal = Proposal::DiseasePrediction;
        f.target_justified = false;
        let o = sort(&f);
        assert!(o.reason.contains("knowledge-graph prediction"));
        assert!(!o.reason.contains("nothing justifies"));
    }

    #[test]
    fn every_label_prints_and_another_products_label_is_a_caution() {
        let d = drug().resolved_as("ALLOPURINOL SODIUM");
        let e = effect(1.0, levels(5.0, 10.0));
        let o = sort(&facts(
            &d,
            Some(&e),
            SlotState::Filled,
            DoseBasis::Screening,
        ));
        let all = o.labels.all().join("; ");
        for want in [
            "identity: ",
            "safety check passed",
            "measured",
            "source tier: computed",
            "source: ",
            "measures mRNA",
            "condition not stated",
            "tissue matched",
            "experimental dose",
            "levels context exact",
        ] {
            assert!(all.contains(want), "{want} missing from {all}");
        }
        assert!(
            o.labels
                .cautions()
                .iter()
                .any(|c| c.contains("ALLOPURINOL SODIUM"))
        );
        // A record with no amount still prints tissue, dose and safety.
        let o = sort(&facts(
            &d,
            None,
            SlotState::Unfilled,
            DoseBasis::Unspecified,
        ));
        let all = o.labels.all().join("; ");
        assert!(all.contains("no amount") && all.contains("no tissue evidence"));
        assert!(all.contains("dose basis unspecified"));
    }

    #[test]
    fn the_other_lists_read_largest_change_first_in_either_direction() {
        let d = drug();
        let rec = |log2: f64| OutcomeRecord {
            compound: d.clone(),
            target: gene(),
            source_engine: "test".into(),
            detail: RecordDetail::NotCarried,
            outcome: sort(&facts(
                &d,
                Some(&effect(log2, Levels::NotAvailable)),
                SlotState::Unfilled,
                DoseBasis::Unspecified,
            )),
        };
        let lists = OutcomeLists::Sorted {
            records: vec![rec(0.5), rec(-3.0), rec(1.0)],
        };
        let folds: Vec<f64> = lists
            .in_list(OutcomeList::Unresolved)
            .iter()
            .map(|r| r.outcome.amounts.as_ref().unwrap().fold_change)
            .collect();
        assert!(
            folds[0] < 0.2 && folds[1] > 1.9 && folds[2] < 1.5,
            "{folds:?}"
        );
    }

    #[test]
    fn approval_and_safety_label_a_record_and_never_move_it() {
        let approved = drug();
        let not_a_drug = CompoundRef::unresolved("BRD-EXAMPLE");
        let e = effect(1.0, levels(5.0, 10.0));
        let base = sort(&facts(
            &approved,
            Some(&e),
            SlotState::Filled,
            DoseBasis::ApprovedHuman,
        ));
        assert!(base.labels.cautions().is_empty());

        let mut f = facts(
            &not_a_drug,
            Some(&e),
            SlotState::Filled,
            DoseBasis::ApprovedHuman,
        );
        f.safety_state = SlotState::FilledButFailed {
            failure: SlotFailure::DirectionCheckNotPassed,
        };
        let o = sort(&f);
        assert_eq!(o.list, base.list);
        let cautions = o.labels.cautions();
        assert!(
            cautions
                .iter()
                .any(|c| c.starts_with("NOT AN APPROVED DRUG"))
        );
        assert!(cautions.iter().any(|c| c.starts_with("SAFETY FLAG")));

        f.safety_state = SlotState::Unfilled;
        assert_eq!(sort(&f).labels.safety, SafetyLabel::NotChecked);
    }

    #[test]
    fn reachable_reads_highest_reach_first_and_an_old_report_is_not_sorted() {
        let d = drug();
        let rec = |baseline: f64| OutcomeRecord {
            compound: d.clone(),
            target: gene(),
            source_engine: "test".into(),
            detail: RecordDetail::NotCarried,
            outcome: sort(&facts(
                &d,
                Some(&effect(1.0, levels(baseline, 100.0))),
                SlotState::Filled,
                DoseBasis::ApprovedHuman,
            )),
        };
        let lists = OutcomeLists::Sorted {
            records: vec![rec(1.0), rec(25.0), rec(60.0)],
        };
        let reach: Vec<f64> = lists
            .in_list(OutcomeList::Reachable)
            .iter()
            .map(|r| r.outcome.amounts.as_ref().unwrap().reach.unwrap())
            .collect();
        assert_eq!(reach, vec![1.2, 0.5, 0.02]);
        assert_eq!(lists.counts(), Some([3, 0, 0, 0]));
        assert_eq!(OutcomeLists::default().counts(), None);
        assert!(
            OutcomeLists::default()
                .in_list(OutcomeList::Reachable)
                .is_empty()
        );
    }
}
