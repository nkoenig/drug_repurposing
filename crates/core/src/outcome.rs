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
use crate::evidence::{ContextMatch, Direction, LevelUnits, Levels, Measurand, MeasuredEffect};
use crate::exposure::{BLOOD_LEVEL_ONLY, Exposure};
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

    /// The list's name for a person, in words that say what it means
    /// without this program's vocabulary.
    ///
    /// [`Self::label`] stays the stored word: it is what a report, a CSV and
    /// the run store carry, and renaming that would orphan every record
    /// already written. These two are the same four lists said twice, and a
    /// human-facing renderer uses this one.
    pub const fn plain_label(&self) -> &'static str {
        match self {
            Self::Reachable => "worth trying next",
            Self::DeliveryGap => "needs more than a drug can deliver",
            Self::Unresolved => "cannot be judged yet",
            Self::Rejected => "ruled out",
        }
    }

    /// What being in this list claims, in one sentence and no jargon.
    pub const fn plain_meaning(&self) -> &'static str {
        match self {
            Self::Reachable => {
                "Somebody measured this drug changing this gene, in the kind of tissue the disease affects, at a strength the drug reaches in the blood at an approved dose. That is the strongest thing this program can say, and it is still a reason to test the drug rather than to give it."
            }
            Self::DeliveryGap => {
                "The gene responds to the drug, but the change needed is bigger than any approved dose of it delivers. Nothing lands here yet: deciding it needs a measured ceiling on how much change a drug can produce, which nobody has published."
            }
            Self::Unresolved => {
                "Nobody has measured the thing that would decide it. The row names the missing measurement. This is not a negative result -- it means the question is open, and almost everything lands here."
            }
            Self::Rejected => {
                "The evidence says this drug moves the gene the wrong way, or does not move it. Further work on this drug for this gene is not worth doing unless new data appears."
            }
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
    /// The compound acts, and whether a dose on its label reaches the tested
    /// concentration in blood is unknown or short.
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
/// [`Self::ApprovedHuman`] is produced only by [`sort`], from an
/// [`Exposure`] whose label peak blood level is at or above the tested
/// concentration (`D-087`). It is a statement about blood, and every record
/// carrying it says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoseBasis {
    /// A dose stated on the drug's own label reaches the tested
    /// concentration in blood. Nothing checks that the dose is a
    /// recommended one: that rests on the reader (`D-087`).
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
            Self::ApprovedHuman => {
                "a dose on the drug's own label reaches the tested concentration in blood; tissue level not shown"
            }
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
pub const NOT_SORTED_HERE: &str = "Every record this run built is in exactly one list. Not sorted here, among others: a pathway \
     comparator for a compound already emitted on a measured amount, a signature that ranks the \
     target the wrong way or names no compound, a screen row that measured no change, an amount \
     read from a paper that moves the target the wrong way (its record says no amount), \
     knowledge-graph predictions past the audited top few, and the disease-model route, which \
     reports its own lists.";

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
    /// What is known about a label dose's blood level against the tested
    /// concentration (`D-087`).
    #[serde(default)]
    pub exposure: Exposure,
    /// Direct measurements of this compound on this target that moved it
    /// against the route, each sorted as its own rejected record.
    #[serde(default)]
    pub opposing_measurements: usize,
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
        if self.dose_basis == DoseBasis::ApprovedHuman {
            out.push(BLOOD_LEVEL_ONLY.to_uppercase());
        }
        if self.opposing_measurements > 0 {
            out.push(format!(
                "{} DIRECT MEASUREMENT(S) OF THIS COMPOUND MOVED THE TARGET THE OPPOSITE WAY; see the rejected list",
                self.opposing_measurements
            ));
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
        if self.exposure != Exposure::NotAssessed {
            out.push(self.exposure.describe());
        }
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
#[derive(Debug, Clone, PartialEq)]
pub struct OutcomeContext {
    /// What the experiment says of its own dose. [`sort`] never takes
    /// [`DoseBasis::ApprovedHuman`] from here: only `exposure` earns it.
    pub dose_basis: DoseBasis,
    /// The label's peak blood level against the tested concentration.
    pub exposure: Exposure,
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
    /// A measurement kept because it may move the target against the route,
    /// which needs the target moved in `route`'s direction.
    MeasuredAgainstRoute { route: Direction },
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
    // A peak from another product's label says nothing of this compound
    // (`D-078`). Approval is not asked here: it is a label on the row and
    // chooses no list (`D-086`).
    // A compound no label matched has no label of its own either.
    let label_is_this_drugs = f
        .compound
        .label_name()
        .is_some_and(|l| l.eq_ignore_ascii_case(f.compound.name()));
    let dose_basis = match (
        f.context.exposure.reaches() && label_is_this_drugs,
        f.context.dose_basis,
    ) {
        (true, _) => DoseBasis::ApprovedHuman,
        (false, DoseBasis::ApprovedHuman) => DoseBasis::Screening,
        (false, stated) => stated,
    };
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
        dose_basis,
        exposure: f.context.exposure.clone(),
        opposing_measurements: 0,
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
        // Checked here and not taken from the caller: the record is rejected
        // only when the amount in hand does oppose the route.
        // A measurement that could not have counted for the compound does
        // not count against it: the measurand must be one Slot 2 accepts.
        Proposal::MeasuredAgainstRoute { route }
            if f.effect
                .is_some_and(|e| e.direction() != *route && e.can_fill_slot2()) =>
        {
            let place = match tissue {
                TissueLabel::Matched => "in the disease's tissue",
                _ => "in a system that is not shown to be the disease's tissue",
            };
            return done(
                OutcomeList::Rejected,
                None,
                format!(
                    "a direct measurement {place} moved the target the opposite way to what the disease needs"
                ),
                None,
            );
        }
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
    if let Exposure::Compared { tested, peak, .. } = &f.context.exposure
        && dose_basis != DoseBasis::ApprovedHuman
    {
        return unresolved(
            GapType::Exposure,
            &format!(
                "the amount is measured in the right tissue at {tested}; the label's peak blood level after {} is {}, which {}",
                peak.dose,
                peak.level,
                if f.context.exposure.reaches() {
                    "was not read off a label of this compound's own name"
                } else {
                    "is below it"
                }
            ),
            "the effect measured at a concentration a dose on the drug's own label reaches, or a dose that reaches the tested one",
        );
    }
    if dose_basis != DoseBasis::ApprovedHuman {
        return unresolved(
            GapType::Exposure,
            "the amount is measured in the right tissue; whether a dose on the drug's label reaches the tested concentration in blood is not established",
            "a peak blood level from the drug's own label, at or above the concentration tested",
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
            "moves the target in the right tissue at a concentration a dose on the drug's label reaches in blood; the reach score says how far"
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

/// A run's result in words a reader who knows the disease, and not this
/// program, can act on.
///
/// Built from the sorted records by [`OutcomeLists::plain`] so that the
/// console and `dr` say the same thing, and so that what it claims can be
/// tested without drawing anything. It states only what the records already
/// say: no threshold of its own, no ranking, and no drug named that is not
/// in the list it is named from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plain {
    /// The result, in one or two sentences. Always a complete statement, so
    /// a reader who reads nothing else is not misled.
    pub result: String,
    /// What to do next, in one sentence.
    pub next: String,
    /// Whether anything came through. Decides how the result is drawn, never
    /// what it says.
    pub anything_found: bool,
}

/// How many distinct approved drugs a set of records names, by the one rule
/// for "the same drug" ([`CompoundRef::identity_key`]).
///
/// Public because both renderers need it and a second copy of this rule is
/// how a count of records gets quoted as a count of drugs (`D-019`).
pub fn distinct_approved_drugs(records: &[&OutcomeRecord]) -> usize {
    let mut keys: Vec<String> = records
        .iter()
        .filter(|r| r.outcome.labels.approved_drug)
        .map(|r| r.compound.identity_key())
        .collect();
    keys.sort();
    keys.dedup();
    keys.len()
}

/// `a`, `a and b`, `a, b and c`, and `a, b and 4 others` past three.
fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} others", rest.len()),
    }
}

/// The distinct approved drugs of a list, in the list's own order.
fn drug_names(records: &[&OutcomeRecord]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for r in records {
        if !r.outcome.labels.approved_drug {
            continue;
        }
        let key = r.compound.identity_key();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(r.compound.name().to_string());
    }
    out
}

/// One of a number: "1 drug" / "3 drugs".
fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {many}")
    }
}

impl OutcomeLists {
    /// What this run found, in plain words.
    ///
    /// `None` for a report written before records were sorted: that is not
    /// the same claim as a run that found nothing (`D-023`), and a reader
    /// must not be told "nothing came through" about a report that was never
    /// asked the question.
    pub fn plain(&self) -> Option<Plain> {
        let records = self.records()?;
        let total = records.len();
        let reachable = self.in_list(OutcomeList::Reachable);
        let gap = self.in_list(OutcomeList::DeliveryGap);
        let unresolved = self.in_list(OutcomeList::Unresolved);
        let rejected = self.in_list(OutcomeList::Rejected);
        let drugs = distinct_approved_drugs(&records.iter().collect::<Vec<_>>());

        if total == 0 {
            return Some(Plain {
                result: "This run produced nothing to sort: it reached no compound for any target, so there is no result for or against any drug.".into(),
                next: "The case section says how far the run got before it stopped.".into(),
                anything_found: false,
            });
        }

        // Something came through. Name it, and say what the claim covers.
        if !reachable.is_empty() {
            let names = drug_names(&reachable);
            let n = names.len();
            let result = if n == 0 {
                format!(
                    "{} came through as worth trying next, and not one of them is an approved drug, so none can be given to a patient.",
                    plural(reachable.len(), "result", "results")
                )
            } else {
                format!(
                    "{} worth trying next: {}. Each one has been measured changing its target gene in the kind of tissue this disease affects, at a strength an approved dose reaches in the blood.",
                    plural(n, "drug looks", "drugs look"),
                    and_list(&names)
                )
            };
            return Some(Plain {
                result,
                next: "Read each one's row for what was measured and where. Reaching the blood is not the same as reaching the tissue, which nothing here has shown.".into(),
                anything_found: true,
            });
        }

        if !gap.is_empty() {
            return Some(Plain {
                result: format!(
                    "{} the right way, by less than this disease needs.",
                    plural(
                        gap.len(),
                        "result moves its target",
                        "results move their targets"
                    )
                ),
                next:
                    "A higher dose, a different formulation, or another drug on the same pathway."
                        .into(),
                anything_found: true,
            });
        }

        if !unresolved.is_empty() {
            // The commonest missing measurement, named rather than counted:
            // it is the one fact that tells a reader what to do.
            let mut tally: Vec<(&str, usize)> = Vec::new();
            for r in &unresolved {
                let what = r.outcome.missing.as_deref().unwrap_or("not stated");
                match tally.iter_mut().find(|(m, _)| *m == what) {
                    Some(row) => row.1 += 1,
                    None => tally.push((what, 1)),
                }
            }
            tally.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            let (commonest, how_many) = tally[0];
            // Only the unresolved records are unmeasured. Nothing but
            // unresolved and rejected can be here, so "the other N" is exact
            // -- and saying "every one" of the whole run would be false the
            // moment anything was ruled out.
            let ruled_out = if rejected.is_empty() {
                String::new()
            } else {
                format!(
                    " The other {} ruled out: something was measured and it points the wrong way.",
                    plural(rejected.len(), "was", "were")
                )
            };
            let open = unresolved.len();
            return Some(Plain {
                result: format!(
                    "No drug can be recommended for this case. The run examined {} a drug might act on this disease's targets, naming {} between them. For {open} of those ways the measurement that would settle it has never been published.{ruled_out}",
                    plural(total, "way", "ways"),
                    plural(drugs, "approved drug", "approved drugs"),
                ),
                next: format!(
                    "For {how_many} of those {open}, what is missing is the same thing: {commonest}. Nothing in the published literature closes that, so the answer is an experiment -- see the proposed experiment."
                ),
                anything_found: false,
            });
        }

        // Only rejected left.
        Some(Plain {
            result: format!(
                "Every drug this run examined was ruled out. {} the wrong way: the drug does not move its target in the direction this disease needs.",
                plural(total, "result points", "results point")
            ),
            next: "Nothing, for these drugs on these targets, unless new measurements appear."
                .into(),
            anything_found: false,
        })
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
        .resolved_as("ALLOPURINOL")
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

    /// A label peak of 20 uM against 10 uM tested.
    fn reaching() -> Exposure {
        use crate::exposure::{Concentration, ConcentrationUnit, PlasmaPeak};
        Exposure::compare(
            Concentration::parse("10 uM").unwrap(),
            PlasmaPeak {
                level: Concentration::new(20.0, ConcentrationUnit::Micromolar).unwrap(),
                dose: "300 mg".into(),
                quote: "peak plasma levels of 20 uM".into(),
                label: "TEST LABEL".into(),
                read_by: "test".into(),
            },
            None,
        )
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
                exposure: if dose == DoseBasis::ApprovedHuman {
                    reaching()
                } else {
                    Exposure::NotAssessed
                },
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
    fn a_measurement_against_the_route_is_rejected_and_one_with_it_is_not() {
        let d = drug();
        let lowers = effect(-1.0, levels(5.0, 10.0));
        let mut f = facts(&d, Some(&lowers), SlotState::Filled, DoseBasis::Screening);
        f.context.proposal = Proposal::MeasuredAgainstRoute {
            route: Direction::Up,
        };
        let o = sort(&f);
        assert_eq!((o.list, o.gap), (OutcomeList::Rejected, None));
        assert!(o.reason.contains("opposite way"));
        assert!((o.amounts.unwrap().fold_change - 0.5).abs() < 1e-9);

        // Approval chooses no list: an unapproved compound with a reaching
        // blood level is sorted as an approved one is, and says what it is.
        let not_a_drug = CompoundRef::unresolved("BRD-EXAMPLE").resolved_as("BRD-EXAMPLE");
        let e = effect(1.0, levels(5.0, 10.0));
        let mut f = facts(
            &not_a_drug,
            Some(&e),
            SlotState::Filled,
            DoseBasis::Screening,
        );
        f.context.exposure = reaching();
        let o = sort(&f);
        assert_eq!(o.list, OutcomeList::Reachable);
        assert!(
            o.labels
                .cautions()
                .iter()
                .any(|c| c.contains("NOT AN APPROVED DRUG"))
        );

        // The rule checks the amount: one that moves with the route is
        // sorted as any other record.
        let raises = effect(1.0, levels(5.0, 10.0));
        let mut f = facts(&d, Some(&raises), SlotState::Filled, DoseBasis::Screening);
        f.context.proposal = Proposal::MeasuredAgainstRoute {
            route: Direction::Up,
        };
        assert_eq!(sort(&f).list, OutcomeList::Unresolved);
    }

    #[test]
    fn only_a_blood_level_at_or_above_the_tested_one_earns_an_approved_dose_basis() {
        use crate::exposure::{Concentration, ConcentrationUnit, PlasmaPeak};
        let d = drug();
        let e = effect(1.0, levels(5.0, 10.0));
        // Asserting it without a comparison earns nothing.
        let mut f = facts(&d, Some(&e), SlotState::Filled, DoseBasis::ApprovedHuman);
        f.context.exposure = Exposure::NotAssessed;
        let o = sort(&f);
        assert_eq!(o.gap, Some(GapType::Exposure));
        assert_eq!(o.labels.dose_basis, DoseBasis::Screening);

        // A comparison that reaches does, with the blood-only caution.
        let mut f = facts(&d, Some(&e), SlotState::Filled, DoseBasis::Screening);
        f.context.exposure = reaching();
        let o = sort(&f);
        assert_eq!(o.list, OutcomeList::Reachable);
        assert_eq!(o.labels.dose_basis, DoseBasis::ApprovedHuman);
        assert!(
            o.labels
                .cautions()
                .iter()
                .any(|c| c.contains("BLOOD LEVEL ONLY"))
        );
        assert!(o.labels.all().iter().any(|l| l.contains("at or above")));

        // A peak below the tested concentration stays an exposure gap and
        // says both figures.
        f.context.exposure = Exposure::compare(
            Concentration::parse("10 uM").unwrap(),
            PlasmaPeak {
                level: Concentration::new(2.0, ConcentrationUnit::Micromolar).unwrap(),
                dose: "300 mg".into(),
                quote: "q".into(),
                label: "TEST LABEL".into(),
                read_by: "test".into(),
            },
            None,
        );
        let o = sort(&f);
        assert_eq!(
            (o.list, o.gap),
            (OutcomeList::Unresolved, Some(GapType::Exposure))
        );
        assert!(o.reason.contains("below"));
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
        let not_a_drug = CompoundRef::unresolved("BRD-EXAMPLE").resolved_as("BRD-EXAMPLE");
        let e = effect(1.0, levels(5.0, 10.0));
        let base = sort(&facts(
            &approved,
            Some(&e),
            SlotState::Filled,
            DoseBasis::ApprovedHuman,
        ));
        // A reachable record's one caution is that its dose basis is blood.
        assert_eq!(
            base.labels.cautions(),
            vec![BLOOD_LEVEL_ONLY.to_uppercase()]
        );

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

    /// The plain statement says the result, names the drugs it is about, and
    /// never says "nothing came through" about a report never asked.
    #[test]
    fn the_plain_statement_answers_the_question_a_reader_asked() {
        let d = drug();
        let rec = |f: OutcomeFacts| OutcomeRecord {
            compound: d.clone(),
            target: gene(),
            source_engine: "test".into(),
            detail: RecordDetail::NotCarried,
            outcome: sort(&f),
        };
        let e = effect(1.0, levels(5.0, 10.0));

        // A report written before sorting is not a report that found nothing.
        assert_eq!(OutcomeLists::NotSorted.plain(), None);

        // A run that sorted nothing says so, and says nothing for or against.
        let empty = OutcomeLists::Sorted { records: vec![] }.plain().unwrap();
        assert!(!empty.anything_found);
        assert!(
            empty.result.contains("no result for or against any drug"),
            "{}",
            empty.result
        );

        // Nothing but unresolved: the result is that nothing can be
        // recommended, with the commonest missing measurement named.
        let unresolved = OutcomeLists::Sorted {
            records: vec![
                rec(facts(&d, None, SlotState::Unfilled, DoseBasis::Unspecified)),
                rec(facts(&d, None, SlotState::Unfilled, DoseBasis::Unspecified)),
            ],
        }
        .plain()
        .unwrap();
        assert!(!unresolved.anything_found);
        assert!(
            unresolved
                .result
                .starts_with("No drug can be recommended for this case."),
            "{}",
            unresolved.result
        );
        assert!(
            unresolved.result.contains("2 ways"),
            "{}",
            unresolved.result
        );
        assert!(
            unresolved
                .result
                .contains("naming 1 approved drug between them"),
            "a count of drugs is not a count of ways (`D-019`): {}",
            unresolved.result
        );
        assert!(
            unresolved
                .result
                .contains("For 2 of those ways the measurement"),
            "{}",
            unresolved.result
        );
        assert!(
            unresolved.next.contains("For 2 of those 2"),
            "{}",
            unresolved.next
        );

        // Something reachable: the drug is named, in a sentence.
        let found = OutcomeLists::Sorted {
            records: vec![rec(facts(
                &d,
                Some(&e),
                SlotState::Filled,
                DoseBasis::ApprovedHuman,
            ))],
        }
        .plain()
        .unwrap();
        assert!(found.anything_found);
        assert!(
            found
                .result
                .starts_with("1 drug looks worth trying next: Allopurinol"),
            "{}",
            found.result
        );
        // And the claim is bounded: blood is not tissue.
        assert!(found.next.contains("not the same as reaching the tissue"));

        // Nothing but rejected: a real negative, said as one.
        let mut against = facts(&d, Some(&e), SlotState::Filled, DoseBasis::ApprovedHuman);
        against.effect_state = SlotState::FilledButFailed {
            failure: SlotFailure::ContradictedByLiterature,
        };
        let ruled = OutcomeLists::Sorted {
            records: vec![rec(against)],
        }
        .plain()
        .unwrap();
        assert!(!ruled.anything_found);
        assert!(
            ruled
                .result
                .starts_with("Every drug this run examined was ruled out."),
            "{}",
            ruled.result
        );
        assert!(
            ruled.result.contains("1 result points the wrong way"),
            "{}",
            ruled.result
        );

        // Unresolved and rejected together: the unmeasured claim covers the
        // open ways only. Saying it of every record would contradict the very
        // next sentence, which says some were decided.
        let mut against = facts(&d, Some(&e), SlotState::Filled, DoseBasis::ApprovedHuman);
        against.effect_state = SlotState::FilledButFailed {
            failure: SlotFailure::ContradictedByLiterature,
        };
        let mixed = OutcomeLists::Sorted {
            records: vec![
                rec(facts(&d, None, SlotState::Unfilled, DoseBasis::Unspecified)),
                rec(facts(&d, None, SlotState::Unfilled, DoseBasis::Unspecified)),
                rec(against),
            ],
        }
        .plain()
        .unwrap();
        assert!(
            mixed.result.contains("3 ways"),
            "the run examined all three: {}",
            mixed.result
        );
        assert!(
            mixed.result.contains(
                "For 2 of those ways the measurement that would settle it has never been published."
            ),
            "only the open ways are unmeasured: {}",
            mixed.result
        );
        assert!(
            mixed.result.contains("The other 1 was ruled out"),
            "{}",
            mixed.result
        );
        assert!(
            mixed.next.contains("For 2 of those 2"),
            "the next step is over the open ways, not the run: {}",
            mixed.next
        );
    }

    /// No statement a reader sees uses this program's own vocabulary.
    #[test]
    fn the_plain_words_are_plain() {
        let jargon = [
            "slot",
            "reachable",
            "unresolved",
            "delivery gap",
            "rejected",
            "provenance",
            "invariant",
            "engine l",
            "layer 1",
            "layer 2",
            "layer 3",
            "oq-",
            "d-0",
        ];
        let mut texts: Vec<String> = Vec::new();
        for list in OutcomeList::ALL {
            texts.push(list.plain_label().to_string());
            texts.push(list.plain_meaning().to_string());
        }
        let d = drug();
        let e = effect(1.0, levels(5.0, 10.0));
        let rec = |o: Outcome| OutcomeRecord {
            compound: d.clone(),
            target: gene(),
            source_engine: "test".into(),
            detail: RecordDetail::NotCarried,
            outcome: o,
        };
        let open = || {
            sort(&facts(
                &d,
                None,
                SlotState::Unfilled,
                DoseBasis::Unspecified,
            ))
        };
        let reachable = || {
            sort(&facts(
                &d,
                Some(&e),
                SlotState::Filled,
                DoseBasis::ApprovedHuman,
            ))
        };
        let ruled_out = || {
            let mut f = facts(&d, Some(&e), SlotState::Filled, DoseBasis::ApprovedHuman);
            f.effect_state = SlotState::FilledButFailed {
                failure: SlotFailure::ContradictedByLiterature,
            };
            sort(&f)
        };
        // Nothing sorts into the delivery gap (`OQ-42` closed: reach is a
        // score, not a bar), so the one branch no run can reach is built by
        // hand rather than left unread.
        let short_of_the_dose = || {
            let mut o = reachable();
            o.list = OutcomeList::DeliveryGap;
            o
        };
        // Every branch of `plain`, not only the two a run usually takes.
        for lists in [
            OutcomeLists::Sorted { records: vec![] },
            OutcomeLists::Sorted {
                records: vec![rec(open())],
            },
            OutcomeLists::Sorted {
                records: vec![rec(open()), rec(ruled_out())],
            },
            OutcomeLists::Sorted {
                records: vec![rec(reachable())],
            },
            OutcomeLists::Sorted {
                records: vec![rec(ruled_out())],
            },
            OutcomeLists::Sorted {
                records: vec![rec(short_of_the_dose())],
            },
        ] {
            let p = lists.plain().unwrap();
            texts.push(p.result);
            texts.push(p.next);
        }
        for t in &texts {
            let lower = t.to_lowercase();
            for word in jargon {
                assert!(
                    !lower.contains(word),
                    "{word:?} is this program's word, not a reader's: {t:?}"
                );
            }
            // A statement is a sentence, not a label.
            assert!(!t.is_empty());
        }
    }

    #[test]
    fn a_list_of_names_reads_as_english_however_many_there_are() {
        let n = |xs: &[&str]| and_list(&xs.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(n(&[]), "");
        assert_eq!(n(&["a"]), "a");
        assert_eq!(n(&["a", "b"]), "a and b");
        assert_eq!(n(&["a", "b", "c"]), "a, b and c");
        assert_eq!(n(&["a", "b", "c", "d"]), "a, b and 2 others");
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
