//! The atomic unit of the system: a claim with a source attached.

use crate::gene::GeneRef;
use crate::gene_class::{EvidenceCeiling, GeneClass};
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

    /// How close this measurand gets to showing the gene product works, given
    /// what the gene does (`D-044`).
    ///
    /// Abundance is a proxy for every class, because how much product exists
    /// is not what any of these classes' functional readout asks. Activity
    /// reads the product doing its job and so is functional. A promoter
    /// reporter is further away than abundance, not closer -- it measures a
    /// construct -- and shares the proxy ceiling rather than earning its own.
    ///
    /// Returns [`EvidenceCeiling::Undetermined`] when either side is unknown.
    /// That is not a quiet `Functional`: a ceiling nobody could compute must
    /// not read as one that came out well.
    pub fn ceiling_for(&self, class: GeneClass) -> EvidenceCeiling {
        if matches!(class, GeneClass::Unclassified) {
            return EvidenceCeiling::Undetermined;
        }
        match self {
            Self::Activity => EvidenceCeiling::Functional,
            Self::Transcript
            | Self::Protein
            | Self::TranscriptAndProtein
            | Self::PromoterReporter => EvidenceCeiling::ExpressionProxy,
            Self::Unspecified | Self::NotAGeneProduct(_) => EvidenceCeiling::Undetermined,
        }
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

/// Whether a run may use this project's hand-curated anchor measurements.
///
/// Both anchors' Slot 2 is entered by hand and compiled into the binary:
/// `ScreenLibrary::builtin()` carries the Rarebase allopurinol -> CDKL2
/// measurement with its accession, and `CURATED_LITERATURE_MEASUREMENTS`
/// carries the two ADSS2 papers. Either way the anchors are useless as a test
/// of the *method*, because the answer the run is asked to find is an input to
/// it. **Only the screen row is sourced** -- it is in this project's own study
/// PDF -- while neither ADSS2 magnitude has a source in the repository at all
/// (`D-057`, `OQ-24`), so `Admitted` is not a statement that the readings are
/// evidenced.
///
/// `Withheld` removes both, so a result has to come from retrieval. It is not
/// a quality setting: a withheld run is expected to find less, and what it
/// fails to find is the measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CuratedEvidence {
    /// Normal operation: hand-entered anchor measurements are available.
    #[default]
    Admitted,
    /// Blinded run: hand-curated entries are withheld.
    Withheld,
}

impl CuratedEvidence {
    pub const fn admits_curated(&self) -> bool {
        matches!(self, Self::Admitted)
    }

    /// One word for a report header, so a reader can never mistake which kind
    /// of run produced a number.
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Admitted => "curated evidence admitted",
            Self::Withheld => "curated evidence withheld (blinded)",
        }
    }
}

impl fmt::Display for CuratedEvidence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// The unit absolute levels are expressed in.
///
/// Carried rather than assumed because a ratio of a TPM to a protein
/// concentration is not a number about anything, and because the three are not
/// interconvertible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelUnits {
    Tpm,
    Counts,
    Protein,
}

impl LevelUnits {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Tpm => "TPM",
            Self::Counts => "counts",
            Self::Protein => "protein",
        }
    }
}

impl fmt::Display for LevelUnits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Whether the absolute levels were read in the same context as the fold change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextMatch {
    /// Levels and fold change come from the same context.
    Exact,
    /// Levels come from a different context and are being carried across.
    /// The anchor is here: a Rarebase NGN2 neuron fold change against GTEx
    /// adult bulk cortex levels is a transfer, and saying so is the difference
    /// between a reported number and an unreported assumption.
    Transferred,
    /// The two contexts are known not to correspond.
    Mismatched,
}

impl ContextMatch {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Transferred => "transferred",
            Self::Mismatched => "mismatched",
        }
    }
}

impl fmt::Display for ContextMatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Where the gene sits in absolute terms, against what it would have to match.
///
/// A fold change alone is uninterpretable. A paralog at 0.001 tripled to 0.003
/// is a strong relative effect and a negligible absolute one, and nothing in
/// `MeasuredEffect` could tell those apart before this type: `log2_fold_change`
/// says how much it moved and never how much there was.
///
/// Required, and a two-state enum rather than an `Option`, for `D-043`'s
/// reason: a field that can be silently absent is a field that will be
/// silently wrong. [`Levels::NotAvailable`] is constructible and honest; what
/// is not constructible is forgetting to say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "levels", rename_all = "snake_case")]
pub enum Levels {
    Known {
        /// The gene's level before the compound, in `units`.
        baseline: f64,
        /// What it would have to reach: the disease gene's normal level in the
        /// same context, from the same dataset. Comparability is the only
        /// reason this field exists, so a reference from another source is
        /// worse than no reference.
        reference: f64,
        units: LevelUnits,
        /// Dataset identity, e.g. `GTEx v8 median, Brain_Cortex`.
        source: String,
        context_match: ContextMatch,
    },
    /// No absolute levels for this effect. The common case, and not a defect:
    /// most published fold changes do not report what they were a fold of.
    NotAvailable,
}

impl Levels {
    /// Where the gene ends up: `baseline * fold_change`.
    ///
    /// Takes the linear fold change, not log2, because this is the one place
    /// the two are easy to confuse and the error is silent.
    pub fn resulting_level(&self, fold_change: f64) -> Option<f64> {
        match self {
            Self::Known { baseline, .. } => Some(baseline * fold_change),
            Self::NotAvailable => None,
        }
    }

    /// The resulting level as a fraction of the reference. `1.0` is parity.
    pub fn reference_ratio(&self, fold_change: f64) -> Option<f64> {
        match self {
            Self::Known {
                baseline,
                reference,
                ..
            } if *reference > 0.0 => Some((baseline * fold_change) / reference),
            _ => None,
        }
    }

    pub const fn is_known(&self) -> bool {
        matches!(self, Self::Known { .. })
    }
}

/// Which experiment inside the system a magnitude came from (`D-048`).
///
/// [`MeasuredEffect::context`] names the *system* — "C2C12 myotubes", "rat
/// skeletal muscle in vivo". This names the experiment run in it: the dose or
/// concentration, the duration, and the molecular form or panel where the
/// paper distinguishes them. The two are different axes and a number is
/// ambiguous without both.
///
/// `D-045` measured the cost of leaving this out. Four of the five scored
/// disagreements in the `OQ-13` run were a *correct* reading of a different
/// experiment, so the route's precision reads 64.3% against the hand-read row
/// and 92.9% as a true reading of the article. The clean case is PMID 37545508:
/// GL26 glioma cells, temozolomide, 48 h, in one figure panel — and the article
/// reports the magnitude twice, once for phosphorylated NKCC1 and once for
/// total NKCC1. Both readings are right. Neither [`Measurand`] nor `context`
/// separates them, because both readings are a protein in the same cells.
///
/// This is [`Measurand`]'s argument on a second axis (`D-041`): the same
/// compound and gene honestly report several magnitudes, so a number without
/// the experiment is ambiguous between contradictory true values rather than
/// merely thin.
///
/// # Reported, never gated
///
/// Unlike [`Measurand`], [`Self::Unstated`] does **not** block Slot 2, and that
/// is measured rather than preferred: both `CURATED_LITERATURE_MEASUREMENTS`
/// rows were entered from papers this repository does not hold, so gating on a
/// stated condition would withdraw the ADSS1 anchor's emission for want of a
/// field nobody had re-read rather than for want of evidence. One emission,
/// not two: the CDKL5 anchor's screen row states its own dose and timepoint
/// (`D-057`). `D-044`'s `EvidenceCeiling` is the
/// precedent — it labels and does not gate. What this type buys is that a Slot
/// 2 fill can *name* the experiment it came from, which is the defect `D-045`
/// found and `D-042`'s rule one layer down: a report must name what decided.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "condition", rename_all = "snake_case")]
pub enum ExperimentalCondition {
    /// The source names the experiment, verbatim as it states it.
    Stated { description: String },
    /// The source reports a magnitude without naming the experiment it holds
    /// under. The common case in an abstract, and honest: see this type's own
    /// documentation for why it is reported rather than refused.
    Unstated,
}

impl ExperimentalCondition {
    /// The condition as the source states it, or `None` when it does not.
    ///
    /// A blank or whitespace-only description is [`Self::Unstated`] by
    /// construction (see [`Self::stated`]), so a caller never has to decide
    /// whether an empty string meant "no condition" or "forgot the field".
    pub fn description(&self) -> Option<&str> {
        match self {
            Self::Stated { description } => Some(description),
            Self::Unstated => None,
        }
    }

    /// Build from a source's own text. Blank text is [`Self::Unstated`].
    ///
    /// The one constructor, so "the empty string" cannot become a condition
    /// that reads as stated — `D-038`'s lesson, where a field that was always
    /// empty was indistinguishable from a field that had been read.
    pub fn stated(description: impl Into<String>) -> Self {
        let d = description.into();
        if d.trim().is_empty() {
            return Self::Unstated;
        }
        Self::Stated {
            description: d.trim().to_string(),
        }
    }

    pub const fn is_stated(&self) -> bool {
        matches!(self, Self::Stated { .. })
    }
}

impl fmt::Display for ExperimentalCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stated { description } => write!(f, "{description}"),
            Self::Unstated => write!(f, "condition not stated"),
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
    /// Which experiment inside `context` the magnitude came from (`D-048`).
    /// Required and not an `Option`: see [`ExperimentalCondition`].
    condition: ExperimentalCondition,
    /// Where the gene sits in absolute terms (`D-044`). Required and not an
    /// `Option`: see [`Levels`].
    levels: Levels,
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
    #[error("absolute levels are not usable numbers: {0}")]
    DegenerateLevels(String),
}

impl MeasuredEffect {
    /// Every argument is required, and that is the design rather than an
    /// oversight: `D-043` made `measurand` mandatory, `D-044` made `levels`
    /// mandatory and `D-048` made `condition` mandatory, each because the
    /// field being absent was indistinguishable from the field being unread.
    /// Grouping them into a parameter struct would move the same eight facts
    /// and add a construction site that can omit one.
    ///
    /// The one real hazard the count brings is that `compound` and `context`
    /// are both `impl Into<String>` and so can be transposed. Nothing in the
    /// type system catches that; the `compound()` / `context()` assertions in
    /// `crates/core/tests/a_magnitude_needs_a_measurand.rs` are what do.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        compound: impl Into<String>,
        target: GeneRef,
        log2_fold_change: f64,
        measurand: Measurand,
        context: impl Into<String>,
        condition: ExperimentalCondition,
        levels: Levels,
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
        if let Levels::Known {
            baseline,
            reference,
            ..
        } = &levels
            && (!baseline.is_finite()
                || !reference.is_finite()
                || *baseline < 0.0
                || *reference < 0.0)
        {
            return Err(EffectError::DegenerateLevels(format!(
                "baseline {baseline}, reference {reference}"
            )));
        }
        Ok(Self {
            compound: compound.into(),
            target,
            direction,
            log2_fold_change,
            measurand,
            padj: None,
            context,
            condition,
            levels,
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
    pub fn levels(&self) -> &Levels {
        &self.levels
    }
    /// Where the gene ends up in absolute terms, if levels are known.
    pub fn resulting_level(&self) -> Option<f64> {
        self.levels.resulting_level(self.fold_change())
    }
    /// The resulting level as a fraction of the reference; `1.0` is parity.
    pub fn reference_ratio(&self) -> Option<f64> {
        self.levels.reference_ratio(self.fold_change())
    }
    /// How close this effect gets to showing the target's product works, given
    /// what the gene does (`D-044`). Reported, never gated.
    pub fn evidence_ceiling(&self, class: GeneClass) -> EvidenceCeiling {
        self.measurand.ceiling_for(class)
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
    /// Which experiment inside [`Self::context`] the magnitude came from.
    pub fn condition(&self) -> &ExperimentalCondition {
        &self.condition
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
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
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
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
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
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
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
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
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
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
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
                ExperimentalCondition::Unstated,
                Levels::NotAvailable,
                rarebase_screen()
            )
            .is_err()
        );
        let down = MeasuredEffect::new(
            "InhibitorX",
            known::cdkl2().unwrap(),
            -1.0,
            Measurand::Transcript,
            "neurons",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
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

    #[test]
    fn each_measurand_prints_what_it_measured() {
        let labels: Vec<String> = [
            Measurand::Transcript,
            Measurand::Protein,
            Measurand::TranscriptAndProtein,
            Measurand::PromoterReporter,
            Measurand::Activity,
            Measurand::Unspecified,
        ]
        .iter()
        .map(|m| m.to_string())
        .collect();
        assert_eq!(
            labels,
            [
                "mRNA",
                "protein",
                "mRNA and protein",
                "promoter reporter",
                "activity",
                "unspecified"
            ]
        );
        // Something that is not the gene's product says so in the display and
        // carries only its own words in the label.
        let mass = Measurand::NotAGeneProduct("muscle mass".into());
        assert_eq!(mass.label(), "muscle mass");
        assert_eq!(mass.to_string(), "not a gene product (muscle mass)");
        assert!(!mass.can_fill_slot2());
    }

    #[test]
    fn levels_vocabulary_prints_its_own_words() {
        assert_eq!(
            [LevelUnits::Tpm, LevelUnits::Counts, LevelUnits::Protein].map(|u| u.to_string()),
            ["TPM", "counts", "protein"]
        );
        assert_eq!(
            [
                ContextMatch::Exact,
                ContextMatch::Transferred,
                ContextMatch::Mismatched
            ]
            .map(|c| c.to_string()),
            ["exact", "transferred", "mismatched"]
        );
        // The blinded arm is the one that must never be mistaken for the
        // default, so its label names the blinding.
        assert_eq!(
            CuratedEvidence::Withheld.to_string(),
            "curated evidence withheld (blinded)"
        );
        assert_eq!(CuratedEvidence::default(), CuratedEvidence::Admitted);
        assert_eq!(
            CuratedEvidence::Admitted.to_string(),
            "curated evidence admitted"
        );
        assert!(CuratedEvidence::Admitted.admits_curated());
        assert!(!CuratedEvidence::Withheld.admits_curated());
    }

    #[test]
    fn a_blank_condition_is_unstated_rather_than_an_empty_statement() {
        let c = ExperimentalCondition::stated("  10 uM, 24 h ");
        assert!(c.is_stated());
        assert_eq!(c.description(), Some("10 uM, 24 h"));
        assert_eq!(c.to_string(), "10 uM, 24 h");

        let blank = ExperimentalCondition::stated("   ");
        assert_eq!(blank, ExperimentalCondition::Unstated);
        assert!(!blank.is_stated());
        assert_eq!(blank.description(), None);
        assert_eq!(blank.to_string(), "condition not stated");
    }

    #[test]
    fn an_effect_exposes_what_it_was_built_from() {
        let e = MeasuredEffect::new(
            "Allopurinol",
            known::cdkl2().unwrap(),
            2.53_f64.log2(),
            Measurand::Transcript,
            "NGN2 glutamatergic neurons",
            ExperimentalCondition::stated("10 uM, 24 h"),
            Levels::NotAvailable,
            rarebase_screen(),
        )
        .unwrap();
        assert_eq!(e.condition().description(), Some("10 uM, 24 h"));
        assert_eq!(e.tier(), EvidenceTier::Primary);

        let ev = Evidence {
            id: crate::ids::EvidenceId::new("ev-1").unwrap(),
            claim: ClaimType::ParalogOf,
            subject: "CDKL2".into(),
            object: "CDKL5".into(),
            provenance: rarebase_screen(),
            confidence: Confidence::new(0.8).unwrap(),
            statement: "paralog".into(),
        };
        assert_eq!(ev.tier(), EvidenceTier::Primary);
        assert_eq!(ev.confidence.get(), 0.8);
        assert_eq!(f64::from(ev.confidence), 0.8);
    }
}
