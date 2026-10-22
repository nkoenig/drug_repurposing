//! The atomic unit of the system: a claim with a source attached.

use crate::gene::GeneRef;
use crate::ids::EvidenceId;
use crate::provenance::{EvidenceTier, L1000Tier, Provenance};
use serde::{Deserialize, Serialize};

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
}

impl MeasuredEffect {
    pub fn new(
        compound: impl Into<String>,
        target: GeneRef,
        log2_fold_change: f64,
        context: impl Into<String>,
        provenance: Provenance,
    ) -> Result<Self, EffectError> {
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
                "ctx",
                rarebase_screen()
            )
            .is_err()
        );
        let down = MeasuredEffect::new(
            "InhibitorX",
            known::cdkl2().unwrap(),
            -1.0,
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
