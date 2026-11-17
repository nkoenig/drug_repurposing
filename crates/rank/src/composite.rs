//! The composite a weight vector induces, and whether it decides an order.
//!
//! Moved here from `dr_layer1::paralog` by `D-072`, unchanged, because the
//! arithmetic and the weights it is a share of belong together: `D-047`'s
//! interval is defined over "the whole weight vector", and while that vector
//! was a private `const` in another crate the interval could not say which one.
//! `dr_layer1::paralog` re-exports both types, so every path that worked before
//! still does.
//!
//! Nothing here knows what a paralog is. The input is a
//! [`DimensionScores`] — seven optional numbers — which is what makes the
//! same arithmetic usable by the fitter in [`crate::fit`] without that module
//! depending on Layer 1.

use serde::{Deserialize, Serialize};

use crate::weights::{DIMENSIONS, WeightVector};

/// Seven dimension scores, each either measured in `[0, 1]` or unscored.
///
/// The honest shape of a Layer 1 candidate for ranking purposes: `None` is "not
/// measured", never "measured at zero" (`D-023`, `D-046`). Built from
/// `dr_layer1::paralog::ParalogDimensions` by that crate, and directly by
/// tests and by the fitter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DimensionScores(pub [Option<f64>; DIMENSIONS]);

impl DimensionScores {
    /// Nothing measured.
    pub fn none() -> Self {
        Self([None; DIMENSIONS])
    }

    /// How many of the seven carry a score.
    pub fn scored_count(&self) -> usize {
        self.0.iter().filter(|s| s.is_some()).count()
    }

    /// The composite interval these scores pin, under `weights`.
    ///
    /// The weight vector is an argument and not a default, for `D-028`'s
    /// reason: a default applied inside an inner layer produced reports whose
    /// figures were a share of a scale the caller had not chosen, and nothing
    /// errored.
    pub fn composite_under(&self, weights: &WeightVector) -> CompositeScore {
        let all: f64 = weights.weights().iter().sum();
        let mut contribution = 0.0;
        let mut scored = 0.0;
        for (s, &w) in self.0.iter().zip(weights.weights().iter()) {
            if let Some(s) = s {
                contribution += s.clamp(0.0, 1.0) * w;
                scored += w;
            }
        }
        // `scored` is zero only when no dimension carries a score: every
        // weight is at least `MIN_WEIGHT`, so a scored dimension always adds
        // to it. Without that floor a vector with a 0.0 weight made this
        // branch mean "no scored dimension can move this composite" while
        // reading as "nothing was measured", and Layer 1 dropped the candidate
        // with the second sentence.
        if scored == 0.0 {
            return CompositeScore::NothingMeasured;
        }
        CompositeScore::Measured {
            weighted_contribution: contribution / all,
            scored_weight: scored / all,
        }
    }
}

/// The seven-dimension composite as the interval the evidence pins it to,
/// rather than a single number (`D-047`, resolving `OQ-12`).
///
/// The quantity a reader wants is the weighted mean over all seven dimensions.
/// When a dimension is unscored that quantity is unknown, and what is knowable
/// is the interval it must lie in: the unscored weight contributes `0.0` at the
/// [`floor`](Self::floor) and `1.0` at the [`ceiling`](Self::ceiling), so the
/// interval's width **is** the unscored weight. Both bounds divide by the whole
/// weight vector, and that is what makes two candidates with different
/// dimensions measured comparable at all.
///
/// [`point_estimate`](Self::point_estimate) is the mean over the scored subset
/// alone -- where the composite lands if the unscored dimensions resemble the
/// scored ones. It is an assumption rather than a measurement, it is the figure
/// every report in this repo has quoted, and it is what Slot 1's confidence
/// carries. Ranking on it is what `OQ-12` was about: measuring a dimension and
/// getting a low number lowers the point estimate, so the candidate that was
/// investigated hardest loses to one nobody looked at, on a figure that is not
/// a comparison between them. [`outranks`](Self::outranks) is the comparison.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "composite", rename_all = "snake_case")]
pub enum CompositeScore {
    /// Not one of the seven dimensions carries a score, so there is no mean to
    /// take and the interval is the whole range.
    ///
    /// A separate state because the arithmetic this replaced returned `0.0`
    /// here, which reads as a paralog measured at the floor on all seven --
    /// `D-023`'s rule one layer up, that a zero from a measurement never taken
    /// is indistinguishable from a zero about the world. Unreachable through
    /// `dr_layer1::paralog::score_paralog`, which scores dimension 1
    /// unconditionally from the Compara homology it requires as an argument;
    /// reachable by building a `ParalogDimensions` directly, as the tests do.
    NothingMeasured,
    /// The seven dimensions do not describe this candidate, so there is no
    /// composite of them to bound.
    ///
    /// Layer 1's residual-allele route is the case: it is not a paralog, and
    /// its `composite_score` is a route prior (`0.75` for a hypomorphic
    /// missense, `0.55` otherwise) that lands on the same `[0, 1]` scale by
    /// coincidence rather than by measuring anything. Distinct from
    /// [`NothingMeasured`](Self::NothingMeasured) because the two say different
    /// things to a reader deciding what to go and measure: that one wants a
    /// dimension scored, this one cannot use one. Both bound to the whole
    /// range, so neither is ever
    /// [`Decided`](RankDecision::Decided) against a paralog -- which is the
    /// point, because a route prior and a dimension mean are not comparable.
    NotApplicable,
    /// At least one dimension carries a score.
    ///
    /// Two numbers rather than three because the bounds are derived from them:
    /// a stored `floor` and `ceiling` alongside a stored mean are three fields
    /// that can disagree.
    Measured {
        /// `sum(score * weight)` over the scored dimensions, divided by the
        /// whole weight vector. Also the [`floor`](CompositeScore::floor).
        weighted_contribution: f64,
        /// Share of the whole weight vector that was scored, in `(0, 1]`.
        scored_weight: f64,
    },
}

impl CompositeScore {
    /// Build a composite from a point estimate and the share of the weight
    /// vector that produced it.
    ///
    /// `ParalogDimensions::composite_under` is the pipeline's only source of a
    /// composite; this exists for fixtures in other crates, which would
    /// otherwise carry a struct-literal interval that cannot disagree with the
    /// `composite_score` it sits beside (`D-038`). Taking the point estimate
    /// rather than the weighted contribution is what makes that disagreement
    /// visible: the argument is the number the fixture already states.
    ///
    /// `None` unless `point_estimate` is in `[0, 1]` and `scored_weight` is in
    /// `(0, 1]`, so no caller can state an interval the arithmetic cannot
    /// produce.
    pub fn measured(point_estimate: f64, scored_weight: f64) -> Option<Self> {
        if !(0.0..=1.0).contains(&point_estimate)
            || scored_weight <= 0.0
            || scored_weight > 1.0
            || !point_estimate.is_finite()
            || !scored_weight.is_finite()
        {
            return None;
        }
        Some(Self::Measured {
            weighted_contribution: point_estimate * scored_weight,
            scored_weight,
        })
    }

    /// The lowest value the seven-dimension mean can take: every unscored
    /// dimension turns out to be `0.0`.
    pub fn floor(&self) -> f64 {
        match self {
            Self::NothingMeasured | Self::NotApplicable => 0.0,
            Self::Measured {
                weighted_contribution,
                ..
            } => *weighted_contribution,
        }
    }

    /// The highest value the seven-dimension mean can take: every unscored
    /// dimension turns out to be `1.0`.
    pub fn ceiling(&self) -> f64 {
        match self {
            Self::NothingMeasured | Self::NotApplicable => 1.0,
            Self::Measured {
                weighted_contribution,
                scored_weight,
            } => weighted_contribution + (1.0 - scored_weight),
        }
    }

    /// How much of the composite is unknown: the width of the interval, which
    /// is the share of the weight vector that was never measured.
    pub fn unknown_weight(&self) -> f64 {
        self.ceiling() - self.floor()
    }

    /// The weighted mean over the scored dimensions alone -- the composite
    /// under the assumption that the unscored dimensions resemble them.
    ///
    /// `None` when nothing was measured, because the mean of no values is not
    /// `0.0`.
    pub fn point_estimate(&self) -> Option<f64> {
        match self {
            Self::NothingMeasured | Self::NotApplicable => None,
            Self::Measured {
                weighted_contribution,
                scored_weight,
            } => Some((weighted_contribution / scored_weight).clamp(0.0, 1.0)),
        }
    }

    /// Does the evidence put `self` above `other`?
    ///
    /// [`RankDecision::Decided`] only when `self`'s floor clears `other`'s
    /// ceiling, which is to say no values the unscored dimensions could take
    /// would bring `other` level. Anything else is
    /// [`RankDecision::Undecided`], including an exact tie.
    pub fn outranks(&self, other: &Self) -> RankDecision {
        let margin = self.floor() - other.ceiling();
        if margin > 0.0 {
            RankDecision::Decided { margin }
        } else {
            let overlap =
                (self.ceiling().min(other.ceiling()) - self.floor().max(other.floor())).max(0.0);
            RankDecision::Undecided { overlap }
        }
    }
}

/// Whether the seven-dimension evidence decides an order between two
/// candidates (`D-047`).
///
/// Two states and not three: a candidate with nothing measured has the interval
/// `[0, 1]`, which overlaps everything, so "not comparable" is already
/// [`Undecided`](RankDecision::Undecided) with the widest possible overlap and
/// does not need a state of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RankDecision {
    /// The order is a finding: it holds whatever the unscored dimensions turn
    /// out to be.
    Decided {
        /// How far the winner's floor clears the loser's ceiling.
        margin: f64,
    },
    /// The intervals overlap, so the order is not a finding. The point
    /// estimates may still differ by a lot, and that difference is partly a
    /// statement about which dimensions each candidate had measured rather than
    /// about the genes.
    Undecided {
        /// How much of the two intervals is shared.
        overlap: f64,
    },
}

impl RankDecision {
    pub fn is_decided(&self) -> bool {
        matches!(self, Self::Decided { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weights::{Arm, FitProvenance, WeightBasis};

    fn fitted(w: [f64; DIMENSIONS]) -> WeightVector {
        WeightVector::try_new(
            w,
            WeightBasis::Fitted(Box::new(FitProvenance {
                fitted_on: chrono::NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
                labeled_set: "test".into(),
                arm: Arm::Blinded,
                train_rankings: 0,
                held_out_rankings: 0,
                train_loss: 0.0,
                held_out_loss: 0.0,
                designed_train_loss: 0.0,
                designed_held_out_loss: 0.0,
                train_pairs: 0,
                held_out_pairs: 0,
                coverage_fitting: 0.0,
            })),
        )
        .unwrap()
    }

    #[test]
    fn the_interval_width_is_the_unscored_weight_under_this_vector() {
        let designed = WeightVector::designed();
        // Dimension 1 alone, weight 0.20 under the designed vector.
        let one = DimensionScores([Some(0.8), None, None, None, None, None, None]);
        let c = one.composite_under(&designed);
        assert!((c.unknown_weight() - 0.80).abs() < 1e-12);
        assert!((c.floor() - 0.16).abs() < 1e-12);

        // The same evidence under a vector that puts most of the scale on the
        // dimension that was measured. Nothing new was measured and the
        // interval is four times narrower, which is the whole hazard in
        // fitting weights against coverage.
        let moved = fitted([0.80, 0.05, 0.05, 0.04, 0.03, 0.02, 0.01]);
        let c = one.composite_under(&moved);
        assert!((c.unknown_weight() - 0.20).abs() < 1e-12);
        assert!((c.floor() - 0.64).abs() < 1e-12);
    }

    #[test]
    fn the_sort_key_is_fittable_and_the_finding_is_not() {
        // The leader trails on dimension 1 and leads on dimension 7; the rival
        // is the mirror image. Both have the same two dimensions measured and
        // the same 0.70 of unscored weight.
        let leader = DimensionScores([Some(0.30), None, None, None, None, None, Some(0.95)]);
        let rival = DimensionScores([Some(0.95), None, None, None, None, None, Some(0.30)]);

        let designed = WeightVector::designed();
        let (l, r) = (
            leader.composite_under(&designed),
            rival.composite_under(&designed),
        );
        assert!(r.point_estimate().unwrap() > l.point_estimate().unwrap());

        // Swapping the two dimensions' weights swaps the sort order. Nothing
        // was measured in between, and `point_estimate` is Layer 1's sort key
        // and Slot 1's confidence -- so a weight vector moves the list.
        let swapped = fitted([0.10, 0.10, 0.15, 0.20, 0.10, 0.15, 0.20]);
        let (l, r) = (
            leader.composite_under(&swapped),
            rival.composite_under(&swapped),
        );
        assert!(l.point_estimate().unwrap() > r.point_estimate().unwrap());

        // And `outranks` -- the finding -- is fittable too, in the one way
        // that matters: concentrating the scale on dimensions both candidates
        // scored narrows both intervals, and an order that was undecided
        // becomes decided with nothing new measured.
        for v in [&WeightVector::designed(), &swapped] {
            let (l, r) = (leader.composite_under(v), rival.composite_under(v));
            assert!(!l.outranks(&r).is_decided());
            assert!(!r.outranks(&l).is_decided());
        }
        let concentrated = fitted([0.94, 0.01, 0.01, 0.01, 0.01, 0.01, 0.01]);
        let (l, r) = (
            leader.composite_under(&concentrated),
            rival.composite_under(&concentrated),
        );
        assert!(r.outranks(&l).is_decided());

        // So a `Decided` verdict is a share of a weight vector exactly as a
        // composite is, and quoting one without naming the vector states a
        // finding the evidence does not carry on its own.
    }

    #[test]
    fn one_sided_coverage_can_buy_a_decided_verdict() {
        // `D-072` first claimed the reassuring converse: that weight put on a
        // dimension only the *leader* scored can never decide an order,
        // "because unscored weight sits in the rival's ceiling by construction
        // and the move leaves that ceiling exactly where it was". The premise
        // is true and the conclusion does not follow from it -- the rival's
        // ceiling stays put and the *leader's floor* rises past it.
        let leader = DimensionScores([Some(0.9), Some(1.0), None, None, None, None, None]);
        let rival = DimensionScores([Some(0.1), None, None, None, None, None, None]);

        // Dimension 2, which only the leader scored, carries almost nothing.
        let spread = fitted([0.40, 0.01, 0.118, 0.118, 0.118, 0.118, 0.118]);
        let (l, r) = (
            leader.composite_under(&spread),
            rival.composite_under(&spread),
        );
        assert!((r.ceiling() - 0.64).abs() < 1e-12);
        assert!(!l.outranks(&r).is_decided());

        // Move weight onto dimension 2 from the five dimensions *neither*
        // candidate scored. Nothing was measured in between.
        let one_sided = fitted([0.40, 0.59, 0.002, 0.002, 0.002, 0.002, 0.002]);
        let (l, r) = (
            leader.composite_under(&one_sided),
            rival.composite_under(&one_sided),
        );
        // The rival's ceiling is untouched, exactly as the withdrawn claim said.
        assert!((r.ceiling() - 0.64).abs() < 1e-12);
        // And the order is now decided anyway.
        assert!(l.outranks(&r).is_decided());
    }

    #[test]
    fn a_decided_verdict_always_requires_a_shared_dimension_surplus() {
        // The half of the claim that does hold, and the reason: in
        //   floor(A) - ceiling(B)
        //     = sum_shared (s_A - s_B) w
        //     + sum_{A only} (s_A - 1) w
        //     - sum_{B only} s_B w
        //     - sum_{neither} w
        // only a shared dimension's coefficient can be positive. So with no
        // shared dimension at all, no weight vector decides the order -- which
        // is the case the withdrawn test pinned, and the only case it covered.
        let leader = DimensionScores([Some(1.0), None, None, None, None, None, None]);
        let disjoint = DimensionScores([None, None, None, None, None, None, Some(0.0)]);
        for w in [
            fitted([0.94, 0.01, 0.01, 0.01, 0.01, 0.01, 0.01]),
            fitted([0.01, 0.01, 0.01, 0.01, 0.01, 0.01, 0.94]),
            fitted([0.145, 0.145, 0.145, 0.145, 0.14, 0.14, 0.14]),
            WeightVector::designed(),
        ] {
            let (l, d) = (leader.composite_under(&w), disjoint.composite_under(&w));
            assert!(!l.outranks(&d).is_decided(), "{}", w.label());
            assert!(!d.outranks(&l).is_decided(), "{}", w.label());
        }

        // With a shared dimension the leader wins on, the same scale decides it
        // -- and that surplus is a measurement having been taken, not a weight
        // having been chosen.
        let shares = DimensionScores([Some(0.0), None, None, None, None, None, Some(0.0)]);
        let skewed = fitted([0.94, 0.01, 0.01, 0.01, 0.01, 0.01, 0.01]);
        assert!(
            leader
                .composite_under(&skewed)
                .outranks(&shares.composite_under(&skewed))
                .is_decided()
        );
    }

    #[test]
    fn a_weight_of_zero_is_not_a_legal_vector() {
        // A scored dimension carrying zero weight adds nothing to `scored`, so
        // `composite_under` would return `NothingMeasured` for a candidate that
        // measured something, and Layer 1 would drop it saying "no dimension
        // scored". The vector refuses the state instead.
        let err = WeightVector::try_new(
            [0.0, 0.2, 0.2, 0.2, 0.2, 0.1, 0.1],
            WeightBasis::Fitted(Box::new(FitProvenance {
                fitted_on: chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap(),
                labeled_set: "test".into(),
                arm: Arm::Blinded,
                train_rankings: 0,
                held_out_rankings: 0,
                train_loss: 0.0,
                held_out_loss: 0.0,
                designed_train_loss: 0.0,
                designed_held_out_loss: 0.0,
                train_pairs: 0,
                held_out_pairs: 0,
                coverage_fitting: 0.0,
            })),
        );
        assert!(matches!(
            err,
            Err(crate::weights::WeightError::WeightIsZero { index: 0, .. })
        ));
    }

    #[test]
    fn nothing_measured_is_not_a_floor_of_zero() {
        let c = DimensionScores::none().composite_under(&WeightVector::designed());
        assert_eq!(c, CompositeScore::NothingMeasured);
        assert_eq!(c.point_estimate(), None);
        assert_eq!(c.floor(), 0.0);
        assert_eq!(c.ceiling(), 1.0);
        assert_eq!(DimensionScores::none().scored_count(), 0);
    }

    #[test]
    fn all_seven_scored_is_a_point_and_not_an_interval() {
        let all = DimensionScores([Some(0.5); DIMENSIONS]);
        let c = all.composite_under(&WeightVector::designed());
        assert_eq!(c.unknown_weight(), 0.0);
        assert!((c.point_estimate().unwrap() - 0.5).abs() < 1e-12);
        assert_eq!(c.floor(), c.ceiling());
        assert_eq!(all.scored_count(), 7);
    }

    #[test]
    fn an_exact_tie_is_undecided() {
        let a = DimensionScores([Some(0.5); DIMENSIONS]);
        let d = WeightVector::designed();
        assert!(
            !a.composite_under(&d)
                .outranks(&a.composite_under(&d))
                .is_decided()
        );
    }
}
