//! The atomic unit of the system: a claim with a source attached.

use crate::gene::GeneRef;
use crate::ids::EvidenceId;
use crate::provenance::{EvidenceTier, L1000Tier, Provenance};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Which way a perturbation pushes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
}

impl Direction {
    pub fn of_log2_fold_change(lfc: f64) -> Option<Self> {
        if lfc > 0.0 {
            Some(Self::Up)
        } else if lfc < 0.0 {
            Some(Self::Down)
        } else {
            None
        }
    }
}

/// A confidence in [0, 1]. Not a probability; a weight.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "f64", into = "f64")]
pub struct Confidence(f64);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("confidence must be within [0, 1]")]
pub struct ConfidenceOutOfRange;

impl Confidence {
    pub fn new(v: f64) -> Result<Self, ConfidenceOutOfRange> {
        if v.is_nan() || !(0.0..=1.0).contains(&v) {
            return Err(ConfidenceOutOfRange);
        }
        Ok(Self(v))
    }

    pub fn get(self) -> f64 {
        self.0
    }
}

impl TryFrom<f64> for Confidence {
    type Error = ConfidenceOutOfRange;
    fn try_from(v: f64) -> Result<Self, Self::Error> {
        Self::new(v)
    }
}

impl From<Confidence> for f64 {
    fn from(c: Confidence) -> f64 {
        c.0
    }
}

/// What kind of assertion a record makes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimType {
    ParalogOf,
    FunctionallyRedundantWith,
    RegulatesExpressionOf,
    ExpressedIn,
    PenetratesBbb,
    CausesPhenotype,
    TreatsPhenotype,
    AdverseEvent,
    UpregulationCeiling,
    Other(String),
}

/// An assertion, its source, and how much it is worth.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub id: EvidenceId,
    pub claim: ClaimType,
    /// Free-text subject and object. Typed endpoints land in later crates;
    /// this crate fixes the shape of the record, not the ontology.
    pub subject: String,
    pub object: String,
    pub provenance: Provenance,
    pub confidence: Confidence,
    /// Human-readable statement, for the evidence trace.
    pub statement: String,
}

impl Evidence {
    pub fn tier(&self) -> EvidenceTier {
        self.provenance.tier()
    }

    /// Reports must say whether a claim was stated by a source or reasoned to.
    pub fn is_inferred(&self) -> bool {
        self.provenance.is_inferred()
    }
}

/// What was measured, for a magnitude to mean anything.
///
/// # Why this is a type and not a string, and not absent
///
/// `D-041` measured it: PMID 22028826 reports nabumetone's effect on utrophin
/// as **1.8-fold (mRNA)**, **1.2-fold (protein)** and **3.5-fold (promoter
/// reporter)**. All three are correct readings of the same paper. Across the
/// full-text corpus, **152 of 869** distinct (pmid, chemical, gene) pairs carry
/// more than one magnitude and **62 differ only by measurand**. So a Slot 2
/// fill without this field is not merely incomplete — it is ambiguous between
/// numbers that contradict each other, and a report quoting one of them is
/// making a claim the source does not support.
///
/// It also cannot be guessed from nearby words, which is the other half of the
/// finding: a keyword heuristic labelled the 1.2-fold *protein* result "mRNA"
/// because the word appears in the trailing clause. It comes from the
/// extractor's own quote, checked against the article it claims to come from
/// ([`crate::Pmid`] plus `dr_sources::bioc::BiocDocument::locate_verbatim`).
///
/// Seven states because they are seven different claims, and three of them are
/// claims that Slot 2 cannot be filled. [`Measurand::NotAGeneProduct`] is the
/// largest single error class in the hand-read gold set — 5 of 40 rows, where
/// the number described a muscle mass, a current amplitude or a cell count
/// rather than anything the gene makes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measurand {
    /// Transcript abundance: qPCR, RNA-seq, northern blot, a transcriptomic
    /// screen.
    Transcript,
    /// Protein abundance: western blot, ELISA, mass spectrometry.
    Protein,
    /// The source measured both and reports a magnitude for both. This is a
    /// claim that they agree, **not** a choice between them when the reading
    /// was ambiguous — that is [`Measurand::Unspecified`].
    TranscriptAndProtein,
    /// A reporter construct's output. It measures the promoter, not the
    /// endogenous gene product, so it is evidence about regulation and not
    /// about how much of the product is present. Nabumetone's 3.5-fold is this.
    PromoterReporter,
    /// Catalytic or functional activity of the gene product. A real
    /// compound-on-target effect — allopurinol on xanthine dehydrogenase is
    /// one — and the state where the *sign* is easiest to get backwards: an
    /// n-fold increase in **inhibition** is a decrease in activity, whatever
    /// verb the sentence uses.
    Activity,
    /// The thing measured is not this gene's product at all. Carries what was
    /// measured instead, so a report can say so rather than just refusing.
    /// Never an identity (invariant 3) — a rejected label for the trace, the
    /// same shape as `dr_sources::bioc::Section::Unknown`.
    NotAGeneProduct(String),
    /// A magnitude with no stated measurand. An honest reading of 30 of the 40
    /// gold rows, and not a Slot 2 fill: see this type's own documentation for
    /// why "1.8-fold" alone is ambiguous rather than approximate.
    Unspecified,
}

impl Measurand {
    /// Whether a magnitude on this measurand can fill Slot 2.
    ///
    /// Slot 2 asks *by how much did this compound change this gene*. Transcript
    /// and protein abundance answer it; so does activity, which is how most
    /// approved drugs act on their targets. A promoter reporter answers a
    /// question about a construct, and an unspecified measurand answers nothing
    /// — both are real readings that do not fill the slot, exactly as
    /// `EffectEvidence::DirectionOnly` is after `D-033`.
    ///
    /// [`Measurand::NotAGeneProduct`] cannot reach here: [`MeasuredEffect::new`]
    /// refuses it, because such a reading is not a compound's effect on a gene
    /// and so is not this struct's subject.
    pub const fn can_fill_slot2(&self) -> bool {
        matches!(
            self,
            Self::Transcript | Self::Protein | Self::TranscriptAndProtein | Self::Activity
        )
    }

    /// Whether this measures how much of the gene product is present, as
    /// distinct from what it does. The paralog-compensation route this project
    /// is built on asks for abundance; `Activity` is true of the other case.
    pub const fn is_abundance(&self) -> bool {
        matches!(
            self,
            Self::Transcript | Self::Protein | Self::TranscriptAndProtein
        )
    }

    /// One short phrase, for a report line or a tally column.
    pub fn label(&self) -> &str {
        match self {
            Self::Transcript => "mRNA",
            Self::Protein => "protein",
            Self::TranscriptAndProtein => "mRNA and protein",
            Self::PromoterReporter => "promoter reporter",
            Self::Activity => "activity",
            Self::NotAGeneProduct(what) => what,
            Self::Unspecified => "unspecified",
        }
    }
}

impl fmt::Display for Measurand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAGeneProduct(what) => write!(f, "not a gene product ({what})"),
            other => f.write_str(other.label()),
        }
    }
}

/// A compound's measured effect on a gene.
///
/// # The invariant
///
/// This cannot exist without an effect size and a source. "Drug X upregulates
/// gene Y" with no number behind it is not a `MeasuredEffect` and cannot fill
/// slot 2 of the candidate contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasuredEffect {
    compound: String,
    target: GeneRef,
    direction: Direction,
    /// log2 fold change. Required.
    log2_fold_change: f64,
    /// What the magnitude is a magnitude *of*. Required, and deliberately not
    /// an `Option`: `D-041` found the same compound and gene honestly reporting
    /// 1.8x, 1.2x and 3.5x for three different measurands, so a number without
    /// one is ambiguous rather than merely thin. See [`Measurand`].
    measurand: Measurand,
    /// Adjusted p-value, where the source reports one.
    padj: Option<f64>,
    /// Cell type or tissue the measurement was made in. Required, because
    /// "measured somewhere" is the failure this project keeps hitting.
    context: String,
    /// For L1000-derived effects, which measurement tier the target sits in.
    l1000_tier: Option<L1000Tier>,
    provenance: Provenance,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EffectError {
    #[error("log2 fold change must be finite and non-zero, got {0}")]
    DegenerateEffectSize(String),
    #[error("measurement context must not be empty")]
    NoContext,
    #[error("target sits in the weakly-imputed L1000 tier; its values are noise")]
    UnusableL1000Tier,
    /// The reading is about something other than the gene's product, so it is
    /// not a compound's effect on a gene and this struct is the wrong home for
    /// it. The largest error class in the `D-041` gold set: 5 of 40 rows
    /// measured a muscle mass, a current amplitude or a cell count.
    #[error("measurand is not a gene product, it is {0}; this is not an effect on the target")]
    MeasurandIsNotAGeneProduct(String),
}

impl MeasuredEffect {
    pub fn new(
        compound: impl Into<String>,
        target: GeneRef,
        log2_fold_change: f64,
        measurand: Measurand,
        context: impl Into<String>,
        provenance: Provenance,
    ) -> Result<Self, EffectError> {
        if let Measurand::NotAGeneProduct(what) = &measurand {
            return Err(EffectError::MeasurandIsNotAGeneProduct(what.clone()));
        }
        if !log2_fold_change.is_finite() {
            return Err(EffectError::DegenerateEffectSize(format!(
                "{log2_fold_change}"
            )));
        }
        let direction = Direction::of_log2_fold_change(log2_fold_change)
            .ok_or_else(|| EffectError::DegenerateEffectSize(format!("{log2_fold_change}")))?;
        let context = context.into();
        if context.trim().is_empty() {
            return Err(EffectError::NoContext);
        }
        Ok(Self {
            compound: compound.into(),
            target,
            direction,
            log2_fold_change,
            measurand,
            padj: None,
            context,
            l1000_tier: None,
            provenance,
        })
    }

    pub fn with_padj(mut self, padj: f64) -> Self {
        self.padj = Some(padj);
        self
    }

    /// Attach the L1000 measurement tier. Refuses a weakly-imputed target,
    /// because such a value is noise and must not reach the ranking layer.
    pub fn with_l1000_tier(mut self, tier: L1000Tier) -> Result<Self, EffectError> {
        if !tier.is_usable() {
            return Err(EffectError::UnusableL1000Tier);
        }
        self.l1000_tier = Some(tier);
        Ok(self)
    }

    pub fn compound(&self) -> &str {
        &self.compound
    }
    pub fn target(&self) -> &GeneRef {
        &self.target
    }
    pub fn direction(&self) -> Direction {
        self.direction
    }
    pub fn log2_fold_change(&self) -> f64 {
        self.log2_fold_change
    }
    pub fn fold_change(&self) -> f64 {
        self.log2_fold_change.exp2()
    }
    pub fn measurand(&self) -> &Measurand {
        &self.measurand
    }
    /// Whether this effect can fill Slot 2 of the candidate contract. A
    /// `MeasuredEffect` that answers `false` is a real reading that does not
    /// satisfy invariant 1; `CandidateBuilder` reports it as that slot's own
    /// failure rather than as an absence (`D-037`).
    pub fn can_fill_slot2(&self) -> bool {
        self.measurand.can_fill_slot2()
    }
    pub fn padj(&self) -> Option<f64> {
        self.padj
    }
    pub fn context(&self) -> &str {
        &self.context
    }
    pub fn l1000_tier(&self) -> Option<L1000Tier> {
        self.l1000_tier
    }
    pub fn provenance(&self) -> &Provenance {
        &self.provenance
    }
    pub fn tier(&self) -> EvidenceTier {
        self.provenance.tier()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gene::known;
    use crate::ids::Pmid;

    fn rarebase_screen() -> Provenance {
        Provenance::primary(Pmid::new(38326557).unwrap(), Some("Rarebase screen".into()))
    }

    #[test]
    fn an_effect_needs_a_real_effect_size() {
        let e = MeasuredEffect::new(
            "Allopurinol",
            known::cdkl2().unwrap(),
            0.0,
            Measurand::Transcript,
            "NGN2 glutamatergic neurons",
            rarebase_screen(),
        );
        assert!(matches!(e, Err(EffectError::DegenerateEffectSize(_))));
    }

    #[test]
    fn an_effect_needs_a_measurement_context() {
        let e = MeasuredEffect::new(
            "Allopurinol",
            known::cdkl2().unwrap(),
            1.34,
            Measurand::Transcript,
            "   ",
            rarebase_screen(),
        );
        assert_eq!(e, Err(EffectError::NoContext));
    }

    #[test]
    fn the_cdkl2_allopurinol_result_types_correctly() {
        // 2.53-fold, q = 0.059, in NGN2 glutamatergic neurons.
        let e = MeasuredEffect::new(
            "Allopurinol",
            known::cdkl2().unwrap(),
            2.53_f64.log2(),
            Measurand::Transcript,
            "NGN2 glutamatergic neurons",
            rarebase_screen(),
        )
        .unwrap()
        .with_padj(0.059);

        assert_eq!(e.direction(), Direction::Up);
        assert!((e.fold_change() - 2.53).abs() < 1e-9);
        assert_eq!(e.tier(), EvidenceTier::Primary);
    }

    #[test]
    fn weakly_imputed_targets_are_refused() {
        // CDKL5 is lm=0, bing=0 -- not screenable via L1000.
        let e = MeasuredEffect::new(
            "SomeCompound",
            known::cdkl5().unwrap(),
            0.8,
            Measurand::Transcript,
            "L1000 panel",
            Provenance::computed("l1000", "GSE92742", 0),
        )
        .unwrap()
        .with_l1000_tier(L1000Tier::WeaklyImputed);
        assert_eq!(e, Err(EffectError::UnusableL1000Tier));
    }

    #[test]
    fn bing_targets_are_accepted_and_flagged() {
        // CDKL2 is lm=0, bing=1 -- usable, but the tier travels with the record.
        let e = MeasuredEffect::new(
            "SomeCompound",
            known::cdkl2().unwrap(),
            0.8,
            Measurand::Transcript,
            "L1000 panel",
            Provenance::computed("l1000", "GSE92742", 0),
        )
        .unwrap()
        .with_l1000_tier(L1000Tier::Bing)
        .unwrap();
        assert_eq!(e.l1000_tier(), Some(L1000Tier::Bing));
        assert_eq!(e.tier(), EvidenceTier::Computed);
    }

    #[test]
    fn confidence_is_bounded() {
        assert!(Confidence::new(-0.1).is_err());
        assert!(Confidence::new(1.1).is_err());
        assert!(Confidence::new(f64::NAN).is_err());
        let c = Confidence::try_from(0.5).unwrap();
        assert!((f64::from(c) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn negative_fold_change_and_effect_accessors_work() {
        assert!(
            MeasuredEffect::new(
                "X",
                known::cdkl2().unwrap(),
                f64::NAN,
                Measurand::Transcript,
                "ctx",
                rarebase_screen(),
            )
            .is_err()
        );
        let down = MeasuredEffect::new(
            "InhibitorX",
            known::cdkl2().unwrap(),
            -1.0,
            Measurand::Transcript,
            "neurons",
            rarebase_screen(),
        )
        .unwrap()
        .with_padj(0.01);
        assert_eq!(down.direction(), Direction::Down);
        assert_eq!(down.compound(), "InhibitorX");
        assert_eq!(down.target().symbol(), "CDKL2");
        assert!((down.log2_fold_change() - (-1.0)).abs() < 1e-9);
        assert_eq!(down.padj(), Some(0.01));
        assert_eq!(down.context(), "neurons");
        assert_eq!(down.l1000_tier(), None);
        assert_eq!(down.provenance().tier(), EvidenceTier::Primary);
    }
}
