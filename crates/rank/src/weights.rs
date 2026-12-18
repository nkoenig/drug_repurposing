//! The dimension weight vector, and where its numbers came from.
//!
//! A weight is the share of the composite scale one dimension controls. Before
//! `D-072` the seven weights were a private `const` in `dr_layer1::paralog`, so
//! every figure this repository quotes is a share of a scale nothing names and
//! no report prints. That is survivable while there is exactly one vector. It
//! stops being survivable the moment a second one exists, which is what Phase 3
//! asks for: a fitted vector and a designed one produce different numbers on
//! the same evidence, and a figure that does not say which vector produced it
//! is not reproducible.
//!
//! So a [`WeightVector`] carries its [`WeightBasis`] and nothing constructs one
//! without stating it. The two bases do not convert into one another, which is
//! invariant 2's shape applied to a weight: `Designed` is a judgement a person
//! defended in `D-030`, `D-044` and `D-047`, `Fitted` is the output of a
//! recorded fit over named labels, and promoting the second to the first would
//! make a number measured on 1 label indistinguishable from one argued for.

use serde::{Deserialize, Serialize};

/// How many dimensions the paralog composite has (`ARCHITECTURE.md` §3.1b).
pub const DIMENSIONS: usize = 7;

/// The dimension names, in weight-vector order. The same order as
/// `dr_layer1::paralog::ParalogDimensions::as_array`, and a test in that crate
/// pins the two together.
pub const DIMENSION_NAMES: [&str; DIMENSIONS] = [
    "sequence_similarity",
    "structural_similarity",
    "substrate_overlap",
    "expression_overlap",
    "knockout_phenotype_overlap",
    "published_compensation",
    "functional_redundancy",
];

/// The hand-set weights every composite figure in this repository is a share of.
///
/// **This file is their only source.** `ARCHITECTURE.md` §3.1b argues for the
/// seven *dimensions* and states no weight at all; no decision record derives
/// these seven values. So "designed" means hand-set and never re-derived, not
/// "argued for in the design doc" -- an earlier version of this comment and of
/// [`WeightVector::label`] claimed the latter, which is `D-057`'s rule (a
/// constant is sourced only if you can name the file it came from) broken by
/// the module built to enforce it. Writing the derivation down is `OQ-33`.
///
/// Every composite figure in `CLAUDE.md`, `D-030`, `D-044` and `D-047` is a
/// share of this vector. Changing a number here invalidates all of them, which
/// is why [`WeightBasis::Designed`] is only valid for exactly these values.
const DESIGNED: [f64; DIMENSIONS] = [
    0.20, // 1. Sequence similarity (Ensembl Compara human protein alignment)
    0.10, // 2. Structural similarity (AlphaFold / Foldseek TM-score)
    0.15, // 3. Substrate overlap (HGNC EC number + primary literature)
    0.20, // 4. Expression overlap (GTEx v8 TPM in the target tissue)
    0.10, // 5. Knockout phenotype overlap (Open Targets MGI/IMPC)
    0.15, // 6. Published compensation evidence (PubTator cited articles)
    0.10, // 7. Functional redundancy (CRISPR double-knockout buffering)
];

/// How close to 1.0 a weight vector must sum. Tight enough that no plausible
/// hand-written vector drifts through, loose enough that a fitted vector's
/// floating-point residue does not have to be renormalised into a lie.
const SUM_TOLERANCE: f64 = 1e-9;

/// The least weight a dimension may carry.
///
/// A weight of `0.0` says no measurement on that dimension can ever change any
/// composite, which silently turns a *scored* dimension into an unscored one:
/// `DimensionScores::composite_under` accumulates scored weight, so a candidate
/// whose only scored dimension carries zero weight reports `NothingMeasured`
/// and Layer 1 drops it with the reason "no dimension scored" -- a sentence
/// that is the opposite of what happened. That is `D-023`'s rule (an unmeasured
/// thing is not a zero) with the sign reversed, so the vector refuses the state
/// instead of the composite having to carry a fourth way of having no value.
/// The descent in [`crate::fit`] respects the same floor.
///
/// Seven dimensions means seven; a vector that wants six is a different
/// composite and `D-047`'s figures would all need re-deriving.
pub const MIN_WEIGHT: f64 = 1e-4;

/// Which labeled-set arm a fit ran against (`D-044`).
///
/// A fit on the curated arm trains against `ScreenLibrary::builtin()` and
/// `CURATED_LITERATURE_MEASUREMENTS` — the two anchors' own answers, compiled
/// into the binary. Weights fitted there would be fitted to the measurements
/// the pipeline is supposed to find, so the arm is part of a fit's identity
/// rather than a detail of how it was run.
///
/// Three states, and since `D-099` only two of them can be produced. No run
/// holds those measurements any more, so a run records `Blinded`; `Curated`
/// survives because a store written before then holds runs that did, and a
/// figure quoted off one of them is a figure off a pipeline that was handed
/// part of its answer.
///
/// The third is the one that matters for a Layer 1 report, and it always did:
/// the withholding never reached Layer 1. Measured 2026-11-16 by `D-072`, no
/// file under `crates/layer1/src` consulted it, so the seven paralog
/// dimensions score identically either way and a Layer 1 report cannot say
/// which arm produced it. Claiming `Blinded` for one would be asserting a
/// property nothing measured, which is `D-023`'s rule. `NotRecorded` says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    /// The run held the hand-entered anchor measurements. Recorded before
    /// `D-099`; no run produces it now.
    Curated,
    /// The measurements were withheld. Every run since `D-099`.
    Blinded,
    /// The rankings come from a stage the flag does not reach, so the arm is
    /// not a property of them. Not a refusal: a paralog ranking is the same in
    /// both arms, so there is nothing for the arm to disqualify.
    NotRecorded,
}

impl Arm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Curated => "curated",
            Self::Blinded => "blinded",
            Self::NotRecorded => "arm not recorded",
        }
    }
}

/// What a fit was fitted on, recorded so a fitted weight can be audited the way
/// a cached response can (invariant 4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FitProvenance {
    /// The date the fit ran.
    pub fitted_on: chrono::NaiveDate,
    /// The labeled set the training rankings came from. One set, never two:
    /// `bench/labeled_set.yaml` and `bench/labeled_set_matrix.yaml` measure
    /// different things and averaging them reports one misleading figure
    /// (`D-019`).
    pub labeled_set: String,
    /// Whether the run held its own answers.
    pub arm: Arm,
    /// Informative training rankings — not entries, and not labels. `D-019`'s
    /// population rule: a ranking contributes to a fit only if it names an
    /// answer and holds a rival to compare it against.
    pub train_rankings: usize,
    /// Informative held-out rankings, disjoint from the training ones.
    pub held_out_rankings: usize,
    /// Pairwise rank loss on the training rankings.
    pub train_loss: f64,
    /// Pairwise rank loss on the held-out rankings. The figure to quote --
    /// next to [`designed_held_out_loss`](Self::designed_held_out_loss), which
    /// is what it has to beat, and
    /// [`held_out_pairs`](Self::held_out_pairs), which is what it is over.
    pub held_out_loss: f64,
    /// The same two losses under the designed vector, carried here and not only
    /// printed, so the file a `--weights` run loads months later still states
    /// what the fit was worth. Without them the written vector is the printed
    /// line minus its comparison.
    pub designed_train_loss: f64,
    pub designed_held_out_loss: f64,
    /// How many (answer, rival) pairs each loss was actually computed over.
    ///
    /// Not the ranking counts: a pair is comparable only when both candidates
    /// have a point estimate under this vector, so a ranking of entirely
    /// unscored candidates contributes a ranking and no pair. A loss of 0.0000
    /// over 0 pairs is not a perfect fit (`D-023`), and `train_rankings`
    /// without this is `D-019`'s population error -- the population the label
    /// names is not the population the figure is over.
    pub train_pairs: usize,
    pub held_out_pairs: usize,
    /// How much of the fit is explained by moving weight onto dimensions the
    /// answers happen to have scored and the rivals do not. See
    /// [`crate::fit::Fit::coverage_fitting`].
    pub coverage_fitting: f64,
}

/// Where a weight vector's numbers came from.
///
/// No method converts one variant into the other, and
/// [`WeightVector::try_new`] rejects a `Designed` basis whose weights are not
/// [`DESIGNED`]. So "these are the designed weights" is a claim the type can
/// check rather than a label a file can assert.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "basis", rename_all = "snake_case")]
pub enum WeightBasis {
    /// Hand-set, and valid only for exactly the weights in
    /// [`WeightVector::designed`]. Their derivation is not written down
    /// anywhere (`OQ-33`); see [`DESIGNED`].
    Designed,
    /// Produced by a recorded fit over named labels.
    Fitted(Box<FitProvenance>),
}

/// Why a weight vector could not be built.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum WeightError {
    #[error("weight {index} ({name}) is {value}, which is not a finite number in [0, 1]")]
    OutOfRange {
        index: usize,
        name: &'static str,
        value: f64,
    },
    #[error("weights sum to {sum}, not 1.0; every composite figure is a share of that scale")]
    DoesNotSumToOne { sum: f64 },
    #[error(
        "weight {index} ({name}) is {value}, under the {minimum} floor; a dimension \
         that cannot move a composite is an unscored dimension wearing a score"
    )]
    WeightIsZero {
        index: usize,
        name: &'static str,
        value: f64,
        minimum: f64,
    },
    #[error(
        "basis says `designed`, but the weights are not the designed ones \
         (differs at {index}, {name}: {value} vs {designed})"
    )]
    NotTheDesignedWeights {
        index: usize,
        name: &'static str,
        value: f64,
        designed: f64,
    },
}

/// Seven weights summing to 1.0, plus the basis that produced them.
///
/// There is no `Default`. `D-028` is the reason: `Layer1Inputs::default()`
/// reached inner layers that silently scored two dimensions `Unscored`, no
/// error either way, and every figure those runs produced was wrong about its
/// own support. A weight vector defaulting itself inside Layer 1 would be the
/// same shape with a wider blast radius — a report whose composites came from
/// two different scales.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "WeightVectorRepr", into = "WeightVectorRepr")]
pub struct WeightVector {
    weights: [f64; DIMENSIONS],
    basis: WeightBasis,
}

impl WeightVector {
    /// The hand-set vector every figure in this repository is a share of.
    pub fn designed() -> Self {
        Self {
            weights: DESIGNED,
            basis: WeightBasis::Designed,
        }
    }

    /// Build a vector, checking the weights against the basis.
    ///
    /// The only public constructor, and the one `serde` goes through, so a
    /// vector read from a file is checked exactly as one built in code is.
    pub fn try_new(weights: [f64; DIMENSIONS], basis: WeightBasis) -> Result<Self, WeightError> {
        for (index, (&value, &name)) in weights.iter().zip(DIMENSION_NAMES.iter()).enumerate() {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err(WeightError::OutOfRange { index, name, value });
            }
            if value < MIN_WEIGHT {
                return Err(WeightError::WeightIsZero {
                    index,
                    name,
                    value,
                    minimum: MIN_WEIGHT,
                });
            }
        }
        let sum: f64 = weights.iter().sum();
        if (sum - 1.0).abs() > SUM_TOLERANCE {
            return Err(WeightError::DoesNotSumToOne { sum });
        }
        if matches!(basis, WeightBasis::Designed)
            && let Some((index, (&value, &designed))) = weights
                .iter()
                .zip(DESIGNED.iter())
                .enumerate()
                .find(|(_, (a, b))| (**a - **b).abs() > SUM_TOLERANCE)
        {
            return Err(WeightError::NotTheDesignedWeights {
                index,
                name: DIMENSION_NAMES[index],
                value,
                designed,
            });
        }
        Ok(Self { weights, basis })
    }

    pub fn weights(&self) -> &[f64; DIMENSIONS] {
        &self.weights
    }

    pub fn basis(&self) -> &WeightBasis {
        &self.basis
    }

    pub fn is_designed(&self) -> bool {
        matches!(self.basis, WeightBasis::Designed)
    }

    /// How far this vector is from the designed one, as the total weight moved.
    ///
    /// Half the L1 distance, which is the share of the scale that changed
    /// hands: 0.0 for the designed vector, 1.0 for one that moved every unit of
    /// weight somewhere else.
    pub fn weight_moved(&self) -> f64 {
        self.weights
            .iter()
            .zip(DESIGNED.iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f64>()
            / 2.0
    }

    /// One line naming the vector, for every report that prints a composite.
    ///
    /// A figure without this line cannot be reproduced, because the scale it is
    /// a share of is not stated.
    pub fn label(&self) -> String {
        match &self.basis {
            WeightBasis::Designed => "designed (hand-set; `D-072`, `OQ-33`)".to_string(),
            WeightBasis::Fitted(p) => format!(
                "fitted {} on {} ({} arm, {} train / {} held-out rankings, \
                 held-out loss {:.4} over {} pair(s) against designed {:.4}, \
                 coverage fitting {:+.4}, {:.3} of the scale moved)",
                p.fitted_on,
                p.labeled_set,
                p.arm.as_str(),
                p.train_rankings,
                p.held_out_rankings,
                p.held_out_loss,
                p.held_out_pairs,
                p.designed_held_out_loss,
                p.coverage_fitting,
                self.weight_moved(),
            ),
        }
    }
}

/// The serialized shape. Separate from [`WeightVector`] so `serde` cannot build
/// one around the constructor's checks.
#[derive(Serialize, Deserialize)]
struct WeightVectorRepr {
    weights: [f64; DIMENSIONS],
    #[serde(flatten)]
    basis: WeightBasis,
}

impl TryFrom<WeightVectorRepr> for WeightVector {
    type Error = WeightError;
    fn try_from(r: WeightVectorRepr) -> Result<Self, WeightError> {
        Self::try_new(r.weights, r.basis)
    }
}

impl From<WeightVector> for WeightVectorRepr {
    fn from(v: WeightVector) -> Self {
        Self {
            weights: v.weights,
            basis: v.basis,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fit_prov() -> FitProvenance {
        FitProvenance {
            fitted_on: chrono::NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
            labeled_set: "bench/labeled_set.yaml".into(),
            arm: Arm::Blinded,
            train_rankings: 6,
            held_out_rankings: 6,
            train_loss: 0.1,
            held_out_loss: 0.2,
            designed_train_loss: 0.3,
            designed_held_out_loss: 0.4,
            train_pairs: 30,
            held_out_pairs: 28,
            coverage_fitting: 0.0,
        }
    }

    #[test]
    fn the_designed_vector_sums_to_one() {
        let v = WeightVector::designed();
        assert!((v.weights().iter().sum::<f64>() - 1.0).abs() < SUM_TOLERANCE);
        assert_eq!(v.weight_moved(), 0.0);
        assert!(v.is_designed());
    }

    #[test]
    fn a_basis_of_designed_is_only_valid_for_the_designed_weights() {
        let mut w = DESIGNED;
        w[0] += 0.05;
        w[1] -= 0.05;
        let err = WeightVector::try_new(w, WeightBasis::Designed).unwrap_err();
        assert!(matches!(err, WeightError::NotTheDesignedWeights { .. }));
        // The same weights are fine once they say where they came from.
        WeightVector::try_new(w, WeightBasis::Fitted(Box::new(fit_prov()))).unwrap();
    }

    #[test]
    fn weights_must_sum_to_one_and_stay_in_range() {
        let mut w = DESIGNED;
        w[0] = 0.5;
        let err = WeightVector::try_new(w, WeightBasis::Fitted(Box::new(fit_prov()))).unwrap_err();
        assert!(matches!(err, WeightError::DoesNotSumToOne { .. }));

        let mut w = DESIGNED;
        w[0] = f64::NAN;
        let err = WeightVector::try_new(w, WeightBasis::Fitted(Box::new(fit_prov()))).unwrap_err();
        assert!(matches!(err, WeightError::OutOfRange { index: 0, .. }));
    }

    #[test]
    fn a_vector_read_from_a_file_goes_through_the_same_checks() {
        // The exact shape a `--weights` file carries, with a basis it has not
        // earned. Deserialization must refuse it rather than hand Layer 1 a
        // scale no decision record defends.
        let forged = serde_json::json!({
            "weights": [0.70, 0.05, 0.05, 0.05, 0.05, 0.05, 0.05],
            "basis": "designed",
        });
        let err = serde_json::from_value::<WeightVector>(forged).unwrap_err();
        assert!(err.to_string().contains("not the designed ones"), "{err}");

        // And a file cannot switch a dimension off, whatever basis it claims.
        let zeroed = serde_json::json!({
            "weights": [0.90, 0.0, 0.0, 0.10, 0.0, 0.0, 0.0],
            "basis": "designed",
        });
        let err = serde_json::from_value::<WeightVector>(zeroed).unwrap_err();
        assert!(err.to_string().contains("under the"), "{err}");

        let round = serde_json::to_string(&WeightVector::designed()).unwrap();
        let back: WeightVector = serde_json::from_str(&round).unwrap();
        assert_eq!(back, WeightVector::designed());
    }

    #[test]
    fn weight_moved_is_the_share_of_the_scale_that_changed_hands() {
        let mut w = DESIGNED;
        w[0] -= 0.10;
        w[6] += 0.10;
        let v = WeightVector::try_new(w, WeightBasis::Fitted(Box::new(fit_prov()))).unwrap();
        assert!((v.weight_moved() - 0.10).abs() < 1e-12);
        assert!(!v.is_designed());
        assert!(v.label().starts_with("fitted 2026-11-16"));
    }
}
