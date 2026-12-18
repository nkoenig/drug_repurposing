//! Fitting a weight vector, and the five reasons not to.
//!
//! The fitter is deterministic and it is the whole of Phase 3's "trainable
//! weights". It is also, on this repository's labeled sets, unreachable: every
//! path into [`fit`] runs through a refusal first. That is the point. A fit
//! that silently succeeds on one labeled ranking would produce seven numbers
//! with the same type, the same serialization and the same report line as seven
//! numbers a person argued for in `D-030`, `D-044` and `D-047`, and no later
//! reader could tell them apart.
//!
//! # Why the refusals are types and not warnings
//!
//! `CLAUDE.md` records eleven instances of a check that ran whose outcome never
//! reached the reader. A warning printed next to a fitted vector is the twelfth:
//! the vector would still be returned, still be serializable, and still be
//! loadable by `--weights` a week later with the warning long gone. So
//! insufficiency is a [`FitRefusal`] and there is no `--force`.
//!
//! # What the fit optimises, and what that cannot see
//!
//! Pairwise rank loss over [`CompositeScore::point_estimate`], because the
//! point estimate is Layer 1's sort key and Slot 1's confidence. It is **not**
//! `D-047`'s decidability, and that is deliberate: a weight vector can turn an
//! undecided order into a decided one without a single new measurement, by
//! moving the scale onto a dimension the leader happens to have scored (there
//! is a test for exactly this in [`crate::composite`]). Optimising decidability
//! would reward that directly. Optimising the point estimate only rewards it
//! indirectly, which is why every [`Fit`] reports
//! [`coverage_fitting`](Fit::coverage_fitting) next to its loss.

use crate::composite::DimensionScores;
use crate::support::{LabelSupport, RankingLabel, Sufficiency};
use crate::weights::{Arm, DIMENSIONS, FitProvenance, MIN_WEIGHT, WeightBasis, WeightVector};

/// One disease gene's candidate ranking with the correct answer marked.
#[derive(Debug, Clone, PartialEq)]
pub struct LabeledRanking {
    pub entry_id: String,
    /// Which labeled set this came from. Carried per ranking rather than per
    /// request so a split can refuse a mixture instead of trusting a caller's
    /// summary of one.
    pub labeled_set: String,
    /// Whether the run that produced the candidate scores held this project's
    /// hand-curated anchor measurements (`D-044`).
    pub arm: Arm,
    /// Index into `candidates` of the correct paralog.
    pub answer: usize,
    pub candidates: Vec<DimensionScores>,
}

impl LabeledRanking {
    fn rivals(&self) -> impl Iterator<Item = &DimensionScores> {
        self.candidates
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.answer)
            .map(|(_, c)| c)
    }

    /// How this ranking counts toward [`LabelSupport`]. Only the two
    /// field-size states are reachable from here; the other three are reached
    /// when a labeled set is read, before a ranking exists.
    ///
    /// This does not index `candidates`, so it cannot speak for
    /// [`answer`](Self::answer) being in range. The fields are public and
    /// nothing enforces that, so [`split`] checks it and refuses -- it used to
    /// be asserted in this comment and then indexed unchecked in [`fit`],
    /// which panicked.
    fn label(&self) -> RankingLabel {
        if self.candidates.len() < 2 {
            RankingLabel::Degenerate {
                entry_id: self.entry_id.clone(),
                answer: self.answer.to_string(),
            }
        } else {
            RankingLabel::Informative {
                entry_id: self.entry_id.clone(),
                answer: self.answer.to_string(),
                candidates: self.candidates.len(),
            }
        }
    }
}

/// Training rankings. A distinct type from [`HeldOut`] with no conversion
/// between them, so no caller can fit on the set it then reports a score over.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainSplit(Vec<LabeledRanking>);

/// Held-out rankings, never seen by [`fit`].
#[derive(Debug, Clone, PartialEq)]
pub struct HeldOut(Vec<LabeledRanking>);

impl TrainSplit {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl HeldOut {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A train/held-out pair, which is the only way to obtain either half.
///
/// The fields are private and there is no constructor but [`split`]. Distinct
/// `TrainSplit` and `HeldOut` types with no conversion between them stop a
/// caller *converting* one half into the other, and stopped nothing else: with
/// public fields, `Splits { held_out: b.held_out, ..a }` crosses one split's
/// training half with a different split's held-out half, about half of which
/// it trained on, and `fit` then reports a clean held-out loss over it. It also
/// read `arm` and `labeled_set` from the `..a` side only, so the same
/// expression walked past [`FitRefusal::MixedArms`] and
/// [`FitRefusal::MixedLabeledSets`]. Disjointness is a property of how the two
/// halves were produced together, so it has to be the constructor that owns it.
#[derive(Debug, Clone, PartialEq)]
pub struct Splits {
    train: TrainSplit,
    held_out: HeldOut,
    labeled_set: String,
    arm: Arm,
    support: LabelSupport,
}

impl Splits {
    pub fn train(&self) -> &TrainSplit {
        &self.train
    }
    pub fn held_out(&self) -> &HeldOut {
        &self.held_out
    }
    /// The labeled set both halves came from.
    pub fn labeled_set(&self) -> &str {
        &self.labeled_set
    }
    pub fn arm(&self) -> Arm {
        self.arm
    }
    pub fn support(&self) -> &LabelSupport {
        &self.support
    }
}

/// Why no fit was produced.
///
/// "The held-out half is empty" is not among them, because it cannot happen:
/// [`Splits`] is obtainable only from [`split`], whose sufficiency bar is twice
/// the free-parameter count and whose alternating assignment therefore leaves
/// at least six rankings on each side. A refusal for a state the types rule out
/// would be the dead defensive branch this repository prefers not to carry.
///
/// The last three exist because each was reachable and each produced a vector
/// that read like a fit and was not one. There is no `--force` past any of
/// them, for the reason in this module's header: a warning leaves a fitted
/// vector on disk that nothing downstream can tell from a designed one.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum FitRefusal {
    #[error(
        "{have} informative ranking(s) for {free_parameters} free parameters; \
         a fit needs {required} ({free_parameters} to train and {free_parameters} held out), \
         so {shortfall} more"
    )]
    InsufficientLabels {
        have: usize,
        required: usize,
        free_parameters: usize,
        shortfall: usize,
        support: Box<LabelSupport>,
    },
    #[error(
        "rankings come from {} labeled sets ({}); they measure different things and \
         a fit over both reports one misleading number (`D-019`)",
        sets.len(),
        sets.join(", ")
    )]
    MixedLabeledSets { sets: Vec<String> },
    #[error(
        "rankings come from both the curated and the blinded arm; a composite scored \
         with the built-in anchor measurements and one scored without them are not the \
         same measurement (`D-044`)"
    )]
    MixedArms,
    #[error(
        "the rankings were scored on the curated arm, which held both anchors' own \
         answers (`D-044`); re-score them with a current build, which holds none \
         (`D-099`), or the weights are fitted to the measurements the pipeline is \
         supposed to find"
    )]
    CuratedArm,
    #[error(
        "ranking {entry_id} marks candidate {answer} as the answer, but it has only \
         {candidates} candidate(s)"
    )]
    AnswerOutOfRange {
        entry_id: String,
        answer: usize,
        candidates: usize,
    },
    #[error(
        "{half} rankings yield 0 comparable (answer, rival) pairs under the designed \
         vector: a pair counts only when both candidates have a point estimate, so a \
         loss over them would be a figure about nothing (`D-023`)"
    )]
    NoComparablePairs { half: &'static str },
    #[error(
        "the fitted vector moved {moved:.3} of the scale and scores {held_out_loss:.4} \
         on the held-out half against the designed vector's {designed_held_out_loss:.4}, \
         so it is not better than the weights it would replace"
    )]
    NoImprovement {
        moved: f64,
        held_out_loss: f64,
        designed_held_out_loss: f64,
    },
}

impl FitRefusal {
    /// A short machine-readable tag, so a report can name the refusal without
    /// parsing its prose.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::InsufficientLabels { .. } => "insufficient_labels",
            Self::MixedLabeledSets { .. } => "mixed_labeled_sets",
            Self::MixedArms => "mixed_arms",
            Self::CuratedArm => "curated_arm",
            Self::AnswerOutOfRange { .. } => "answer_out_of_range",
            Self::NoComparablePairs { .. } => "no_comparable_pairs",
            Self::NoImprovement { .. } => "no_improvement",
        }
    }
}

/// Split informative rankings into a training and a held-out half.
///
/// Deterministic given `seed`: the same rankings and seed always produce the
/// same split, so a fit is reproducible the way a cached query is (invariant
/// 4). Non-informative rankings are dropped here rather than in the fitter,
/// and the dropped population is reported in [`Splits::support`].
pub fn split(rankings: Vec<LabeledRanking>, seed: u64) -> Result<Splits, FitRefusal> {
    for r in &rankings {
        if r.answer >= r.candidates.len() {
            return Err(FitRefusal::AnswerOutOfRange {
                entry_id: r.entry_id.clone(),
                answer: r.answer,
                candidates: r.candidates.len(),
            });
        }
    }

    let support = LabelSupport::over(&rankings.iter().map(|r| r.label()).collect::<Vec<_>>());

    let mut sets: Vec<String> = rankings.iter().map(|r| r.labeled_set.clone()).collect();
    sets.sort();
    sets.dedup();
    if sets.len() > 1 {
        return Err(FitRefusal::MixedLabeledSets { sets });
    }
    let mut arms: Vec<Arm> = rankings.iter().map(|r| r.arm).collect();
    arms.sort_by_key(|a| a.as_str());
    arms.dedup();
    if arms.len() > 1 {
        return Err(FitRefusal::MixedArms);
    }

    let mut informative: Vec<LabeledRanking> = rankings
        .into_iter()
        .filter(|r| r.label().is_informative())
        .collect();

    let Sufficiency {
        free_parameters,
        required,
        have,
    } = support.sufficiency();
    if have < required {
        return Err(FitRefusal::InsufficientLabels {
            have,
            required,
            free_parameters,
            shortfall: required - have,
            support: Box::new(support),
        });
    }

    // A seeded order, then alternate. Alternating rather than cutting in half
    // keeps both halves balanced in whatever the shuffled order correlates
    // with, and costs nothing.
    informative.sort_by(|a, b| a.entry_id.cmp(&b.entry_id));
    let mut keyed: Vec<(u64, LabeledRanking)> = informative
        .into_iter()
        .enumerate()
        .map(|(i, r)| {
            (
                splitmix64(seed ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
                r,
            )
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.entry_id.cmp(&b.1.entry_id)));

    let mut train = Vec::new();
    let mut held = Vec::new();
    for (i, (_, r)) in keyed.into_iter().enumerate() {
        if i % 2 == 0 {
            train.push(r)
        } else {
            held.push(r)
        }
    }
    debug_assert!(
        !held.is_empty(),
        "clearing the sufficiency bar guarantees both halves are non-empty"
    );

    let labeled_set = sets.into_iter().next().unwrap_or_default();
    let arm = arms.into_iter().next().unwrap_or(Arm::Curated);
    Ok(Splits {
        train: TrainSplit(train),
        held_out: HeldOut(held),
        labeled_set,
        arm,
        support,
    })
}

/// A completed fit: the vector, both losses, and what the fit may have been
/// fitting instead of biology.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    pub vector: WeightVector,
    pub train_loss: f64,
    pub held_out_loss: f64,
    /// The same two losses under the designed vector, so the fit's value is
    /// stated as a difference rather than as a number with no comparison.
    pub designed_train_loss: f64,
    pub designed_held_out_loss: f64,
    /// Per dimension, how much more often the correct answers carry a score on
    /// it than the rivals do, in `[-1, 1]`.
    pub coverage_gap: [f64; DIMENSIONS],
    /// How many (answer, rival) pairs each loss above is over. Quoted with the
    /// loss, always: the ranking counts say how much labelled data there is and
    /// these say how much of it the vector could actually compare.
    pub train_pairs: usize,
    pub held_out_pairs: usize,
    /// `sum((fitted - designed) * coverage_gap)`. Positive means the fit moved
    /// the scale toward dimensions the answers were more likely to have
    /// measured — which lowers rank loss by exploiting who was looked at
    /// hardest, not by learning which dimension matters. A fit with a large
    /// positive value is measuring the retrieval, not the biology.
    pub coverage_fitting: f64,
}

impl Fit {
    /// How much held-out loss the fit removed, relative to the designed
    /// vector. Negative means the fit is worse than the weights it replaced.
    pub fn improvement(&self) -> f64 {
        self.designed_held_out_loss - self.held_out_loss
    }
}

/// Fit a weight vector to the training half and score it on the held-out half.
///
/// `today` is an argument rather than read from the clock so a fit is
/// reproducible.
pub fn fit(splits: &Splits, today: chrono::NaiveDate) -> Result<Fit, FitRefusal> {
    if splits.arm == Arm::Curated {
        return Err(FitRefusal::CuratedArm);
    }

    let designed = WeightVector::designed();
    let start = *designed.weights();

    // Under the designed vector, before anything is fitted: if nothing is
    // comparable then every loss below would be a figure about no comparison.
    let (_, designed_train_pairs) = loss(&splits.train.0, &designed);
    let (_, designed_held_out_pairs) = loss(&splits.held_out.0, &designed);
    if designed_train_pairs == 0 {
        return Err(FitRefusal::NoComparablePairs { half: "training" });
    }
    if designed_held_out_pairs == 0 {
        return Err(FitRefusal::NoComparablePairs { half: "held-out" });
    }

    let best = descend(&splits.train.0, start);
    let best_vector = vector_of(best).ok_or(FitRefusal::NoComparablePairs { half: "training" })?;

    let (train_loss, train_pairs) = loss(&splits.train.0, &best_vector);
    let (held_out_loss, held_out_pairs) = loss(&splits.held_out.0, &best_vector);
    let (designed_train_loss, _) = loss(&splits.train.0, &designed);
    let (designed_held_out_loss, _) = loss(&splits.held_out.0, &designed);

    // A vector that moved weight and did not beat the weights it would replace
    // is not a fit. Printing both losses side by side is not enough: `--out`
    // writes the vector either way and a `--weights` run a week later has only
    // the file, so the refusal has to be the type.
    let moved = best_vector.weight_moved();
    if moved > 0.0 && held_out_loss >= designed_held_out_loss {
        return Err(FitRefusal::NoImprovement {
            moved,
            held_out_loss,
            designed_held_out_loss,
        });
    }

    let coverage_gap = coverage_gap(&splits.train.0);
    let coverage_fitting = best
        .iter()
        .zip(start.iter())
        .zip(coverage_gap.iter())
        .map(|((f, d), g)| (f - d) * g)
        .sum();

    let vector = WeightVector::try_new(
        best,
        WeightBasis::Fitted(Box::new(FitProvenance {
            fitted_on: today,
            labeled_set: splits.labeled_set.clone(),
            arm: splits.arm,
            train_rankings: splits.train.len(),
            held_out_rankings: splits.held_out.len(),
            train_loss,
            held_out_loss,
            designed_train_loss,
            designed_held_out_loss,
            train_pairs,
            held_out_pairs,
            coverage_fitting,
        })),
    )
    .expect("the descent only ever moves weight between two dimensions of a valid vector");

    Ok(Fit {
        vector,
        train_loss,
        held_out_loss,
        designed_train_loss,
        designed_held_out_loss,
        coverage_gap,
        train_pairs,
        held_out_pairs,
        coverage_fitting,
    })
}

/// Fraction of (answer, rival) pairs the vector gets wrong, **and how many
/// pairs that is over**. A rival tying the answer counts as wrong: an order
/// that is not a strict preference is not a ranking, which is `D-047`'s rule
/// for [`crate::RankDecision`] applied to the sort key.
///
/// A pair is skipped when either candidate has no point estimate under this
/// vector, so the pair count is not derivable from the ranking count and the
/// two are different populations (`D-019`). This returned a bare `0.0` when
/// nothing was comparable -- a perfect score over zero comparisons, which is
/// `D-023`'s rule inside the module that cites it, and which
/// [`crate::WeightVector::label`] then published as "the figure to quote". The
/// count is returned so no caller can quote the fraction without it, and
/// `NaN` rather than `0.0` so an arithmetic use fails loudly;
/// [`fit`] refuses before it can reach a report.
fn loss(rankings: &[LabeledRanking], vector: &WeightVector) -> (f64, usize) {
    let mut wrong = 0usize;
    let mut total = 0usize;
    for r in rankings {
        let Some(answer) = r.candidates[r.answer]
            .composite_under(vector)
            .point_estimate()
        else {
            continue;
        };
        for rival in r.rivals() {
            let Some(p) = rival.composite_under(vector).point_estimate() else {
                continue;
            };
            total += 1;
            if p >= answer {
                wrong += 1;
            }
        }
    }
    if total == 0 {
        return (f64::NAN, 0);
    }
    (wrong as f64 / total as f64, total)
}

/// Per dimension, `P(scored | answer) - P(scored | rival)`.
fn coverage_gap(rankings: &[LabeledRanking]) -> [f64; DIMENSIONS] {
    let mut answer_scored = [0usize; DIMENSIONS];
    let mut rival_scored = [0usize; DIMENSIONS];
    let mut answers = 0usize;
    let mut rivals = 0usize;
    for r in rankings {
        answers += 1;
        for (d, s) in r.candidates[r.answer].0.iter().enumerate() {
            if s.is_some() {
                answer_scored[d] += 1;
            }
        }
        for rival in r.rivals() {
            rivals += 1;
            for (d, s) in rival.0.iter().enumerate() {
                if s.is_some() {
                    rival_scored[d] += 1;
                }
            }
        }
    }
    let mut gap = [0.0; DIMENSIONS];
    for d in 0..DIMENSIONS {
        let a = if answers == 0 {
            0.0
        } else {
            answer_scored[d] as f64 / answers as f64
        };
        let b = if rivals == 0 {
            0.0
        } else {
            rival_scored[d] as f64 / rivals as f64
        };
        gap[d] = a - b;
    }
    gap
}

/// Mean hinge on the ranking margin: `max(0, rival - answer)` over every
/// (answer, rival) pair.
///
/// The descent optimises this and [`loss`] is what gets reported. The reason
/// is a plateau: pairwise 0/1 loss is flat until a weight transfer crosses the
/// point where an order flips, so a greedy descent on it stops at the first
/// step that does not flip anything and reports the designed vector back as
/// the fit. The hinge moves whenever the margin moves, so the descent can
/// cross a plateau that the reported figure is blind to — and a fit whose
/// hinge improved while its 0/1 loss did not is a fit that changed nothing,
/// which is exactly what the reported figure should say.
fn hinge(rankings: &[LabeledRanking], vector: &WeightVector) -> f64 {
    let mut total = 0.0;
    let mut pairs = 0usize;
    for r in rankings {
        let Some(answer) = r.candidates[r.answer]
            .composite_under(vector)
            .point_estimate()
        else {
            continue;
        };
        for rival in r.rivals() {
            let Some(p) = rival.composite_under(vector).point_estimate() else {
                continue;
            };
            pairs += 1;
            total += (p - answer).max(0.0);
        }
    }
    if pairs == 0 {
        return 0.0;
    }
    total / pairs as f64
}

/// Deterministic descent on the simplex: move a fixed step of weight from one
/// dimension to another whenever that strictly lowers the [`hinge`], over a
/// shrinking ladder of step sizes.
///
/// Not an optimiser anyone should be impressed by. It is deterministic, it
/// terminates, and every move it makes is a weight transfer between two named
/// dimensions, which is what makes a fitted vector explainable as a diff
/// against the designed one. A better optimiser is pointless while the gate in
/// [`split`] is the binding constraint.
fn descend(rankings: &[LabeledRanking], start: [f64; DIMENSIONS]) -> [f64; DIMENSIONS] {
    const STEPS: [f64; 5] = [0.08, 0.04, 0.02, 0.01, 0.005];
    const MAX_MOVES: usize = 10_000;

    let mut current = start;
    let mut current_loss = hinge(
        rankings,
        &vector_of(current).expect("the designed vector is valid"),
    );
    let mut moves = 0usize;
    for step in STEPS {
        loop {
            let mut improved = false;
            for to in 0..DIMENSIONS {
                for from in 0..DIMENSIONS {
                    // Leaving the source dimension on or under the floor would
                    // make a scored dimension unable to move a composite; see
                    // `MIN_WEIGHT`. The margin is slack against the rounding
                    // `renormalise` then does.
                    if to == from || current[from] - step < MIN_WEIGHT * 2.0 {
                        continue;
                    }
                    let mut trial = current;
                    trial[from] -= step;
                    trial[to] += step;
                    renormalise(&mut trial);
                    let Some(trial_vector) = vector_of(trial) else {
                        continue;
                    };
                    let l = hinge(rankings, &trial_vector);
                    if l < current_loss - 1e-12 {
                        current = trial;
                        current_loss = l;
                        improved = true;
                        moves += 1;
                    }
                }
            }
            if !improved || moves >= MAX_MOVES {
                break;
            }
        }
    }
    current
}

/// Clamp to `[0, 1]` and restore the sum to 1.0 after a transfer's rounding.
fn renormalise(w: &mut [f64; DIMENSIONS]) {
    for v in w.iter_mut() {
        *v = v.clamp(0.0, 1.0);
    }
    let sum: f64 = w.iter().sum();
    if sum > 0.0 {
        for v in w.iter_mut() {
            *v /= sum;
        }
    }
}

/// A vector for loss evaluation only, inside the descent, where the basis is
/// meaningless.
///
/// `None` when the candidate weights are not a legal vector -- which the
/// descent treats as "do not take this step" rather than panicking, because
/// `MIN_WEIGHT` makes some transfers illegal and the alternative is an
/// `expect` that holds only as long as the guard above it is exactly right.
fn vector_of(w: [f64; DIMENSIONS]) -> Option<WeightVector> {
    WeightVector::try_new(
        w,
        WeightBasis::Fitted(Box::new(FitProvenance {
            fitted_on: chrono::NaiveDate::from_ymd_opt(1970, 1, 1).expect("valid"),
            labeled_set: String::new(),
            arm: Arm::Blinded,
            train_rankings: 0,
            held_out_rankings: 0,
            train_loss: f64::NAN,
            held_out_loss: f64::NAN,
            designed_train_loss: f64::NAN,
            designed_held_out_loss: f64::NAN,
            train_pairs: 0,
            held_out_pairs: 0,
            coverage_fitting: f64::NAN,
        })),
    )
    .ok()
}

/// SplitMix64. Three lines, no dependency, and the same sequence on every
/// platform — which is what a reproducible split needs.
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranking(id: &str, answer: usize, candidates: Vec<DimensionScores>) -> LabeledRanking {
        LabeledRanking {
            entry_id: id.into(),
            labeled_set: "synthetic".into(),
            arm: Arm::Blinded,
            answer,
            candidates,
        }
    }

    /// Rankings a known weight vector gets right and the designed one does not:
    /// the answer leads on dimension 7 and trails on dimension 1, so the only
    /// way to order them correctly is to move weight to 7.
    fn recoverable(n: usize) -> Vec<LabeledRanking> {
        (0..n)
            .map(|i| {
                let answer = DimensionScores([
                    Some(0.30),
                    Some(0.5),
                    Some(0.5),
                    Some(0.5),
                    Some(0.5),
                    Some(0.5),
                    Some(0.95),
                ]);
                let rival = DimensionScores([
                    Some(0.95),
                    Some(0.5),
                    Some(0.5),
                    Some(0.5),
                    Some(0.5),
                    Some(0.5),
                    Some(0.30),
                ]);
                ranking(&format!("e{i:02}"), 0, vec![answer, rival])
            })
            .collect()
    }

    fn today() -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 16).unwrap()
    }

    #[test]
    fn one_ranking_is_refused_with_the_arithmetic_stated() {
        let err = split(recoverable(1), 7).unwrap_err();
        match err {
            FitRefusal::InsufficientLabels {
                have,
                required,
                free_parameters,
                shortfall,
                ..
            } => {
                assert_eq!((have, required, free_parameters, shortfall), (1, 12, 6, 11));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            split(recoverable(1), 7).unwrap_err().kind(),
            "insufficient_labels"
        );
    }

    #[test]
    fn two_labeled_sets_are_refused_before_anything_is_counted() {
        let mut rs = recoverable(12);
        rs[0].labeled_set = "other".into();
        assert!(matches!(
            split(rs, 1).unwrap_err(),
            FitRefusal::MixedLabeledSets { .. }
        ));
    }

    #[test]
    fn two_arms_are_refused_and_a_curated_fit_is_refused() {
        let mut rs = recoverable(12);
        rs[0].arm = Arm::Curated;
        assert_eq!(split(rs, 1).unwrap_err(), FitRefusal::MixedArms);

        let curated: Vec<_> = recoverable(12)
            .into_iter()
            .map(|mut r| {
                r.arm = Arm::Curated;
                r
            })
            .collect();
        let splits = split(curated, 1).unwrap();
        assert_eq!(fit(&splits, today()).unwrap_err(), FitRefusal::CuratedArm);
    }

    #[test]
    fn the_split_is_deterministic_disjoint_and_balanced() {
        let a = split(recoverable(12), 42).unwrap();
        let b = split(recoverable(12), 42).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.train.len() + a.held_out.len(), 12);
        assert!(a.train.len().abs_diff(a.held_out.len()) <= 1);

        let train: Vec<&str> = a.train.0.iter().map(|r| r.entry_id.as_str()).collect();
        for h in &a.held_out.0 {
            assert!(
                !train.contains(&h.entry_id.as_str()),
                "{} leaked",
                h.entry_id
            );
        }

        // A different seed is a different split, or the seed does nothing.
        let c = split(recoverable(12), 43).unwrap();
        assert!(a != c || a.train.len() != c.train.len() || a.train.0 != c.train.0);
    }

    #[test]
    fn the_fitter_recovers_a_weight_the_designed_vector_gets_wrong() {
        let splits = split(recoverable(12), 42).unwrap();
        let f = fit(&splits, today()).unwrap();

        // The designed vector puts 0.20 on dimension 1 and 0.10 on dimension 7,
        // so it ranks every rival above every answer.
        assert_eq!(f.designed_train_loss, 1.0);
        assert_eq!(f.designed_held_out_loss, 1.0);
        // The fit moves weight to 7 and gets them all right, held out too.
        assert_eq!(f.train_loss, 0.0);
        assert_eq!(f.held_out_loss, 0.0);
        assert!(f.improvement() > 0.9);
        assert!(
            f.vector.weights()[6] > f.vector.weights()[0],
            "{:?}",
            f.vector.weights()
        );
        assert!(!f.vector.is_designed());
        assert!(f.vector.label().contains("blinded arm"));
    }

    #[test]
    fn the_fit_is_reproducible() {
        let a = fit(&split(recoverable(12), 42).unwrap(), today()).unwrap();
        let b = fit(&split(recoverable(12), 42).unwrap(), today()).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn coverage_fitting_is_positive_when_the_answers_are_the_ones_that_were_measured() {
        // Nobody scored dimension 7 on a rival. The only way to separate the
        // answers is to lean on a dimension only they carry, which is a fact
        // about who was looked at rather than about the genes.
        let rs: Vec<_> = (0..12)
            .map(|i| {
                let answer = DimensionScores([Some(0.4), None, None, None, None, None, Some(0.99)]);
                let rival = DimensionScores([Some(0.9), None, None, None, None, None, None]);
                ranking(&format!("e{i:02}"), 0, vec![answer, rival])
            })
            .collect();
        let f = fit(&split(rs, 5).unwrap(), today()).unwrap();
        assert!(
            (f.coverage_gap[6] - 1.0).abs() < 1e-12,
            "{:?}",
            f.coverage_gap
        );
        assert!(
            f.coverage_fitting > 0.0,
            "a fit that leans on an answer-only dimension must say so: {}",
            f.coverage_fitting
        );
    }

    #[test]
    fn a_tie_counts_against_the_answer() {
        let same = DimensionScores([Some(0.5); DIMENSIONS]);
        let rs = vec![ranking("e", 0, vec![same, same])];
        assert_eq!(loss(&rs, &WeightVector::designed()), (1.0, 1));
    }

    #[test]
    fn a_loss_over_no_comparable_pair_is_refused_and_never_reported_as_zero() {
        // Twelve rankings of entirely unscored candidates clear the
        // sufficiency bar: twelve informative rankings, each with a rival.
        // Nothing in them is comparable, so `loss` has no pair to score and
        // used to return a flat 0.0 -- a perfect held-out figure over zero
        // comparisons, published by `WeightVector::label` as "the figure to
        // quote" (`D-023`).
        let blind: Vec<LabeledRanking> = (0..12)
            .map(|i| {
                ranking(
                    &format!("e{i}"),
                    0,
                    vec![DimensionScores::none(), DimensionScores::none()],
                )
            })
            .collect();
        let (l, pairs) = loss(&blind, &WeightVector::designed());
        assert_eq!(pairs, 0);
        assert!(l.is_nan(), "{l}");

        let splits = split(blind, 7).expect("twelve informative rankings clear the bar");
        let err = fit(&splits, today()).expect_err("a fit over no comparison is not a fit");
        assert_eq!(err.kind(), "no_comparable_pairs");
    }

    #[test]
    fn a_fit_that_loses_to_the_designed_vector_is_refused_rather_than_written() {
        // Rankings whose answer cannot win: it ties or trails every rival on
        // every dimension, so no reweighting beats the designed vector on the
        // reported 0/1 loss, while the hinge still shrinks as weight moves.
        // The descent therefore returns a moved vector that is no better, and
        // `--out` used to write it with no designed baseline recorded.
        let answer = DimensionScores([Some(0.2); DIMENSIONS]);
        let rival = DimensionScores([Some(0.9); DIMENSIONS]);
        let rs: Vec<LabeledRanking> = (0..12)
            .map(|i| ranking(&format!("e{i}"), 0, vec![answer, rival]))
            .collect();
        let splits = split(rs, 3).unwrap();
        let (designed_held, _) = loss(&splits.held_out().0, &WeightVector::designed());
        assert_eq!(designed_held, 1.0);
        match fit(&splits, today()) {
            Err(FitRefusal::NoImprovement {
                held_out_loss,
                designed_held_out_loss,
                ..
            }) => assert!(held_out_loss >= designed_held_out_loss),
            // Nothing can improve on these rankings, so the only honest
            // outcomes are this refusal or a vector that did not move.
            Ok(f) => assert_eq!(f.vector.weight_moved(), 0.0),
            Err(other) => panic!("unexpected refusal: {other}"),
        }
    }

    #[test]
    fn an_answer_index_out_of_range_is_refused_and_does_not_panic() {
        let mut rs = recoverable(12);
        rs[0].answer = 99;
        let err = split(rs, 1).expect_err("an out-of-range answer is not a ranking");
        assert_eq!(err.kind(), "answer_out_of_range");
    }

    #[test]
    fn the_fitted_vector_still_sums_to_one() {
        let f = fit(&split(recoverable(12), 42).unwrap(), today()).unwrap();
        let sum: f64 = f.vector.weights().iter().sum();
        assert!((sum - 1.0).abs() < 1e-9, "{sum}");
        assert!(f.vector.weights().iter().all(|w| (0.0..=1.0).contains(w)));
    }
}
