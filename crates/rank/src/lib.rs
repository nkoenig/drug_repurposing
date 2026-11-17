//! Deterministic ranking: the weight vector, the composite interval it
//! induces, and whether a labeled set can fit one (`ARCHITECTURE.md` §8's
//! `rank/`, built in `D-072`).
//!
//! This crate knows nothing about paralogs, genes or compounds. It holds seven
//! weights, the arithmetic that turns seven optional scores into the interval
//! `D-047` defines, and the gate that decides whether a set of labeled rankings
//! is large enough to fit those weights to. `dr_layer1` supplies the scores and
//! re-exports [`CompositeScore`] and [`RankDecision`], so every path that
//! existed before this crate still resolves.
//!
//! # Why the weights moved out of Layer 1
//!
//! They were a private `const WEIGHTS: [f64; 7]`. Every composite figure in
//! `CLAUDE.md` and in `D-030`, `D-044` and `D-047` is a share of that constant,
//! and no report has ever printed it. One vector makes that survivable; Phase 3
//! asks for a second, and a fitted vector and a designed one produce different
//! numbers from identical evidence. A [`WeightVector`] therefore carries its
//! own [`WeightBasis`], the two bases do not convert into one another, and
//! `Designed` is only valid for exactly the weights `ARCHITECTURE.md` §3.1b
//! argues for — so "these are the designed weights" is checkable rather than
//! assertable.
//!
//! # What this crate concludes about trainable weights
//!
//! Nothing by itself; [`fit`] produces a vector whenever it is handed enough
//! labeled rankings, and the synthetic tests in that module show it recovering
//! a weight the designed vector gets wrong. The conclusion is in the gate: on
//! this repository's labeled sets, [`fit::split`] refuses before the fitter is
//! reached, and `dr rank support` is how that is measured rather than asserted.

pub mod composite;
pub mod fit;
pub mod support;
pub mod weights;

pub use composite::{CompositeScore, DimensionScores, RankDecision};
pub use fit::{Fit, FitRefusal, HeldOut, LabeledRanking, Splits, TrainSplit, fit, split};
pub use support::{
    FREE_PARAMETERS, LabelSupport, REQUIRED_INFORMATIVE_RANKINGS, RankingLabel, Sufficiency,
};
pub use weights::{
    Arm, DIMENSION_NAMES, DIMENSIONS, FitProvenance, WeightBasis, WeightError, WeightVector,
};
