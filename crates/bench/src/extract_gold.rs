//! Scoring an extraction route against `bench/extract/effect_size_gold.yaml`.
//!
//! `OQ-13` cannot be answered by building an extractor, only by measuring one
//! (`D-041`). The gold set is the fixed target and this module is the ruler.
//! It is deliberately **offline and deterministic**: outcomes are produced
//! first, by whatever route is being measured, and scored second, so a score is
//! reproducible from a saved run and a model never touches the arithmetic
//! (invariant 5).
//!
//! # The figures to beat
//!
//! The deterministic route proposes all 40 rows and is right on 18 — **45%**.
//! Requiring a stated measurand leaves 10 proposals of which 8 are right —
//! **80%**. Both are pinned by `tests/the_gold_set_is_the_target_not_a_dial.rs`
//! against being edited into agreement, and 80% is the number that matters:
//! `Measurand` has been a required argument since `D-043`, so a route that
//! cannot say what it measured cannot fill Slot 2 whatever its precision.
//!
//! # What a row's label does and does not say
//!
//! `verdict: usable` means the quadruple (agent, gene, magnitude, direction) is
//! what the sentence says. It does **not** say the row may fill Slot 2:
//! invariant 7 still has to resolve the compound and find it approved, Slot 3
//! still asks about tissue, and `D-044` still wants levels. Two of the 18
//! usable rows carry no compound accession at all, so "usable" and "reachable"
//! are different counts.
//!
//! # Why the row type is duplicated from the guard test
//!
//! `tests/the_gold_set_is_the_target_not_a_dial.rs` declares its own. That is
//! deliberate: it guards the *file*, and a guard that parses through the same
//! code it is guarding would follow a parser that quietly grew lenient. The
//! duplication is the independence.

use serde::Deserialize;

use dr_layer2::extract::ExtractionOutcome;

#[derive(Debug, Clone, Deserialize)]
pub struct GoldSet {
    pub rows: Vec<GoldRow>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GoldRow {
    pub n: usize,
    pub pmid: u32,
    pub section: String,
    pub chemical: Entity,
    pub gene: Entity,
    pub extracted: Extracted,
    pub still_proposed: bool,
    pub verdict: String,
    #[serde(default)]
    pub error_class: Option<String>,
    pub note: String,
    pub quote: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Entity {
    #[serde(default)]
    pub mesh: Option<String>,
    #[serde(default)]
    pub ncbi: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Extracted {
    pub magnitude: f64,
    pub unit: String,
    pub measurand: String,
}

impl GoldRow {
    pub fn is_usable(&self) -> bool {
        self.verdict == "usable"
    }

    /// The hand-read magnitude as a fold change, so it can be compared with a
    /// route that reports one. A percent change is a change *from* control, so
    /// 78% is 1.78x — the same conversion `dr_layer2::extract` applies.
    pub fn fold_change(&self) -> Option<f64> {
        match self.unit() {
            "fold" => Some(self.extracted.magnitude.abs()),
            "percent" => Some(1.0 + self.extracted.magnitude.abs() / 100.0),
            _ => None,
        }
    }

    fn unit(&self) -> &str {
        self.extracted.unit.as_str()
    }

    /// Whether the deterministic route's measurand label is known wrong on this
    /// row. The quadruple is still right, which is why it is tracked apart from
    /// `verdict`.
    pub fn measurand_label_is_wrong(&self) -> bool {
        self.error_class.as_deref() == Some("measurand_label_wrong")
    }

    /// Whether the hand-read measurand can fill Slot 2. `unspecified` cannot
    /// (`D-043`), and the gold set records no promoter-reporter rows.
    pub fn measurand_fills_slot2(&self) -> bool {
        matches!(
            self.extracted.measurand.as_str(),
            "mrna" | "protein" | "activity"
        )
    }

    /// `dr_core::Measurand`'s spelling of this row's label, for comparison with
    /// a route's answer. `None` where the row states none.
    pub fn measurand_key(&self) -> Option<&'static str> {
        match self.extracted.measurand.as_str() {
            "mrna" => Some("transcript"),
            "protein" => Some("protein"),
            "activity" => Some("activity"),
            "promoter_reporter" => Some("promoter_reporter"),
            _ => None,
        }
    }
}

impl GoldSet {
    pub fn from_yaml_file(path: &std::path::Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("reading {}: {e}", path.display()))?;
        serde_yml::from_str(&raw).map_err(|e| format!("parsing {}: {e}", path.display()))
    }

    pub fn row(&self, n: usize) -> Option<&GoldRow> {
        self.rows.iter().find(|r| r.n == n)
    }

    /// The deterministic route's own precision, recomputed from the file
    /// rather than quoted. A scorecard that cannot reproduce the baseline it is
    /// comparing against is measuring something else.
    pub fn deterministic_baseline(&self) -> Baseline {
        let usable = self.rows.iter().filter(|r| r.is_usable()).count();
        let stated: Vec<&GoldRow> = self
            .rows
            .iter()
            .filter(|r| r.measurand_fills_slot2())
            .collect();
        Baseline {
            rows: self.rows.len(),
            usable,
            measurand_stated: stated.len(),
            measurand_stated_usable: stated.iter().filter(|r| r.is_usable()).count(),
        }
    }
}

/// The published figures, recomputed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Baseline {
    pub rows: usize,
    pub usable: usize,
    pub measurand_stated: usize,
    pub measurand_stated_usable: usize,
}

impl Baseline {
    /// Precision over everything the deterministic route proposes: 45%.
    pub fn precision(&self) -> f64 {
        ratio(self.usable, self.rows)
    }

    /// Precision over the rows where it states an eligible measurand: 80%.
    /// The figure a model route has to beat (`D-043`).
    pub fn precision_with_measurand(&self) -> f64 {
        ratio(self.measurand_stated_usable, self.measurand_stated)
    }
}

/// What happened on one row.
#[derive(Debug, Clone, PartialEq)]
pub enum RowScore {
    /// Gold says usable; the route proposed the same magnitude.
    Agreed { measurand_matches: Option<bool> },
    /// Gold says usable; the route proposed a *different* magnitude.
    ///
    /// Its own state and **never counted as correct**. The route may be right
    /// and the hand-read wrong, or the route may have read a second number in
    /// the same passage. Either way it needs a human, and folding it into
    /// either column would be the `D-019` population error in miniature.
    DisagreedOnMagnitude { gold: f64, proposed: f64 },
    /// Gold says usable; the route found nothing. A false negative.
    Missed { why: String },
    /// Gold says wrong; the route found nothing. A true negative, and the
    /// outcome 22 of the 40 rows should have.
    CorrectlyDeclined { why: String },
    /// Gold says wrong; the route proposed anyway. A false positive.
    FalsePositive { proposed: f64, why: String },
    /// The row could not be put to the route at all — no full text, no passage
    /// holding the quote, a failed call. Never scored as either, and reported,
    /// because a precision figure over a silently shrunken denominator is the
    /// `coverage` trap `D-029` left behind.
    NotAttempted { why: String },
}

impl RowScore {
    pub const fn was_proposed(&self) -> bool {
        matches!(
            self,
            Self::Agreed { .. } | Self::DisagreedOnMagnitude { .. } | Self::FalsePositive { .. }
        )
    }

    pub const fn was_attempted(&self) -> bool {
        !matches!(self, Self::NotAttempted { .. })
    }

    pub fn label(&self) -> String {
        match self {
            Self::Agreed {
                measurand_matches: Some(true),
            } => "agreed, measurand right".into(),
            Self::Agreed {
                measurand_matches: Some(false),
            } => "agreed, measurand wrong".into(),
            Self::Agreed {
                measurand_matches: None,
            } => "agreed".into(),
            Self::DisagreedOnMagnitude { gold, proposed } => {
                format!("NEEDS A HUMAN: gold {gold:.4}x, proposed {proposed:.4}x")
            }
            Self::Missed { why } => format!("missed: {why}"),
            Self::CorrectlyDeclined { why } => format!("declined: {why}"),
            Self::FalsePositive { proposed, why } => {
                format!("FALSE POSITIVE: proposed {proposed:.4}x — {why}")
            }
            Self::NotAttempted { why } => format!("not attempted: {why}"),
        }
    }
}

/// One route's result over the gold set.
#[derive(Debug, Clone)]
pub struct Scorecard {
    pub baseline: Baseline,
    pub scores: Vec<(usize, RowScore)>,
}

impl Scorecard {
    fn count(&self, f: impl Fn(&RowScore) -> bool) -> usize {
        self.scores.iter().filter(|(_, s)| f(s)).count()
    }

    pub fn attempted(&self) -> usize {
        self.count(RowScore::was_attempted)
    }
    pub fn not_attempted(&self) -> usize {
        self.count(|s| !s.was_attempted())
    }
    pub fn proposed(&self) -> usize {
        self.count(RowScore::was_proposed)
    }
    pub fn agreed(&self) -> usize {
        self.count(|s| matches!(s, RowScore::Agreed { .. }))
    }
    pub fn disagreed(&self) -> usize {
        self.count(|s| matches!(s, RowScore::DisagreedOnMagnitude { .. }))
    }
    pub fn missed(&self) -> usize {
        self.count(|s| matches!(s, RowScore::Missed { .. }))
    }
    pub fn correctly_declined(&self) -> usize {
        self.count(|s| matches!(s, RowScore::CorrectlyDeclined { .. }))
    }
    pub fn false_positives(&self) -> usize {
        self.count(|s| matches!(s, RowScore::FalsePositive { .. }))
    }

    /// Of everything the route proposed, how much is right.
    ///
    /// The denominator includes [`RowScore::DisagreedOnMagnitude`], so an
    /// unresolved disagreement counts against precision until a human settles
    /// it. The alternative — excluding it — lets a route improve its score by
    /// being unintelligible.
    pub fn precision(&self) -> Option<f64> {
        (self.proposed() > 0).then(|| ratio(self.agreed(), self.proposed()))
    }

    /// Of the usable rows it was given, how many it found.
    pub fn recall(&self) -> Option<f64> {
        let usable_attempted = self.agreed() + self.disagreed() + self.missed();
        (usable_attempted > 0).then(|| ratio(self.agreed(), usable_attempted))
    }

    /// Of the agreed rows that state a measurand to check against, how many the
    /// route labelled correctly.
    ///
    /// `None` when no agreed row carries a checkable label. Only rows whose
    /// hand-read label is itself known right are counted: the two
    /// `measurand_label_wrong` rows have no machine-readable truth, so they are
    /// reported separately rather than scored.
    pub fn measurand_precision(&self) -> Option<f64> {
        let checked: Vec<bool> = self
            .scores
            .iter()
            .filter_map(|(_, s)| match s {
                RowScore::Agreed {
                    measurand_matches: Some(m),
                } => Some(*m),
                _ => None,
            })
            .collect();
        (!checked.is_empty()).then(|| ratio(checked.iter().filter(|m| **m).count(), checked.len()))
    }

    /// Rows that need a human before any figure here is final.
    pub fn needs_a_human(&self) -> Vec<(usize, &RowScore)> {
        self.scores
            .iter()
            .filter(|(_, s)| matches!(s, RowScore::DisagreedOnMagnitude { .. }))
            .map(|(n, s)| (*n, s))
            .collect()
    }
}

/// Relative tolerance for comparing a proposed magnitude with a hand-read one.
///
/// Loose enough to absorb the conversion from a percentage, tight enough that
/// 1.2x and 1.8x — the same compound and gene on different measurands in PMID
/// 22028826 — can never be confused for each other.
const MAGNITUDE_TOLERANCE: f64 = 1e-3;

fn magnitudes_agree(a: f64, b: f64) -> bool {
    if !a.is_finite() || !b.is_finite() || a <= 0.0 || b <= 0.0 {
        return false;
    }
    (a - b).abs() / a.max(b) < MAGNITUDE_TOLERANCE
}

/// Score one row's outcome against its label.
pub fn score_row(row: &GoldRow, outcome: &ExtractionOutcome) -> RowScore {
    let why = outcome.reason();
    match outcome {
        ExtractionOutcome::Verified(reading) => {
            let proposed = reading.fold_change;
            let Some(gold) = row.fold_change() else {
                return RowScore::NotAttempted {
                    why: format!("gold row {} has unit {:?}", row.n, row.extracted.unit),
                };
            };
            if !row.is_usable() {
                return RowScore::FalsePositive { proposed, why };
            }
            if !magnitudes_agree(gold, proposed) {
                return RowScore::DisagreedOnMagnitude { gold, proposed };
            }
            // Only rows whose own measurand label is known right can grade a
            // route's label. `measurand_label_wrong` rows cannot, and
            // `unspecified` rows state nothing to compare.
            let measurand_matches = if row.measurand_label_is_wrong() {
                None
            } else {
                row.measurand_key()
                    .map(|k| k == measurand_key(&reading.measurand))
            };
            RowScore::Agreed { measurand_matches }
        }
        ExtractionOutcome::NoEffectSize { .. } | ExtractionOutcome::Rejected { .. } => {
            if row.is_usable() {
                RowScore::Missed { why }
            } else {
                RowScore::CorrectlyDeclined { why }
            }
        }
    }
}

/// The gold set's spelling of a [`dr_core::evidence::Measurand`].
fn measurand_key(m: &dr_core::evidence::Measurand) -> &'static str {
    use dr_core::evidence::Measurand as M;
    match m {
        M::Transcript => "transcript",
        M::Protein => "protein",
        M::TranscriptAndProtein => "transcript_and_protein",
        M::PromoterReporter => "promoter_reporter",
        M::Activity => "activity",
        M::NotAGeneProduct(_) => "not_a_gene_product",
        M::Unspecified => "unspecified",
    }
}

/// Score a whole run.
///
/// `outcomes` is keyed by row number; a row with no entry is
/// [`RowScore::NotAttempted`], so a partial run reports a partial denominator
/// rather than a flattering one.
pub fn score(gold: &GoldSet, outcomes: &[(usize, Result<ExtractionOutcome, String>)]) -> Scorecard {
    let mut scores = Vec::with_capacity(gold.rows.len());
    for row in &gold.rows {
        let entry = outcomes.iter().find(|(n, _)| *n == row.n);
        let s = match entry {
            None => RowScore::NotAttempted {
                why: "no outcome recorded for this row".into(),
            },
            Some((_, Err(e))) => RowScore::NotAttempted { why: e.clone() },
            Some((_, Ok(o))) => score_row(row, o),
        };
        scores.push((row.n, s));
    }
    Scorecard {
        baseline: gold.deterministic_baseline(),
        scores,
    }
}

fn ratio(num: usize, den: usize) -> f64 {
    if den == 0 {
        0.0
    } else {
        num as f64 / den as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::evidence::{Direction, Measurand};
    use dr_layer2::extract::{Rejection, VerifiedReading};
    use dr_sources::bioc::{QuoteLocation, Section};

    fn gold_path() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../bench/extract/effect_size_gold.yaml")
    }

    fn gold() -> GoldSet {
        GoldSet::from_yaml_file(&gold_path()).expect("gold set must parse")
    }

    fn reading(fold: f64, measurand: Measurand) -> ExtractionOutcome {
        ExtractionOutcome::Verified(Box::new(VerifiedReading {
            pmid: 22028826,
            location: QuoteLocation {
                section: Section::Results,
                passage_index: 0,
                offset_in_passage: 0,
            },
            quote: "q".into(),
            agent: "nabumetone".into(),
            measured_entity: "utrophin protein".into(),
            fold_change: fold,
            direction: Direction::Up,
            measurand,
        }))
    }

    #[test]
    fn the_scorer_reproduces_the_published_baseline() {
        // If this fails, this module is reading the file differently from the
        // guard test and every figure it prints is about something else.
        let b = gold().deterministic_baseline();
        assert_eq!(b.rows, 40);
        assert_eq!(b.usable, 18);
        assert_eq!(b.measurand_stated, 10);
        assert_eq!(b.measurand_stated_usable, 8);
        assert!((b.precision() - 0.45).abs() < 1e-9, "{}", b.precision());
        assert!(
            (b.precision_with_measurand() - 0.80).abs() < 1e-9,
            "{}",
            b.precision_with_measurand()
        );
    }

    #[test]
    fn a_perfect_run_declines_every_wrong_row_and_agrees_on_every_usable_one() {
        let g = gold();
        let outcomes: Vec<(usize, Result<ExtractionOutcome, String>)> = g
            .rows
            .iter()
            .map(|r| {
                let o = if r.is_usable() {
                    let m = match r.measurand_key() {
                        Some("transcript") => Measurand::Transcript,
                        Some("protein") => Measurand::Protein,
                        Some("activity") => Measurand::Activity,
                        _ => Measurand::Unspecified,
                    };
                    reading(r.fold_change().unwrap(), m)
                } else {
                    ExtractionOutcome::NoEffectSize {
                        reason: "rule 3".into(),
                    }
                };
                (r.n, Ok(o))
            })
            .collect();
        let card = score(&g, &outcomes);
        assert_eq!(card.agreed(), 18);
        assert_eq!(card.correctly_declined(), 22);
        assert_eq!(card.false_positives(), 0);
        assert_eq!(card.missed(), 0);
        assert_eq!(card.not_attempted(), 0);
        assert_eq!(card.precision(), Some(1.0));
        assert_eq!(card.recall(), Some(1.0));
        // Only the 16 usable rows whose own label is known right are graded,
        // and a perfect run matches all of them.
        assert_eq!(card.measurand_precision(), Some(1.0));
    }

    #[test]
    fn the_deterministic_route_reproduces_its_own_45_percent_through_this_scorer() {
        // The route proposes every row with the magnitude it extracted, so the
        // scorer should return exactly the published figure. This is the check
        // that the scorer is comparable to the baseline it prints.
        let g = gold();
        let outcomes: Vec<(usize, Result<ExtractionOutcome, String>)> = g
            .rows
            .iter()
            .map(|r| {
                (
                    r.n,
                    Ok(reading(r.fold_change().unwrap(), Measurand::Unspecified)),
                )
            })
            .collect();
        let card = score(&g, &outcomes);
        assert_eq!(card.proposed(), 40);
        assert_eq!(card.agreed(), 18);
        assert_eq!(card.false_positives(), 22);
        assert_eq!(card.precision(), Some(0.45));
    }

    #[test]
    fn a_different_magnitude_on_a_usable_row_is_not_scored_as_either() {
        // PMID 22028826 reports 1.8x for mRNA and 1.2x for protein. A route
        // returning 1.8 where the row says 1.2 may be reading the other
        // sentence; the scorer must not decide that for us.
        let g = gold();
        let row = g.rows.iter().find(|r| r.pmid == 22028826).unwrap();
        assert_eq!(row.extracted.magnitude, 1.2);
        let s = score_row(row, &reading(1.8, Measurand::Transcript));
        match s {
            RowScore::DisagreedOnMagnitude { gold, proposed } => {
                assert!((gold - 1.2).abs() < 1e-9);
                assert!((proposed - 1.8).abs() < 1e-9);
            }
            other => panic!("expected a disagreement, got {other:?}"),
        }
        // And it counts against precision rather than being dropped.
        let card = score(&g, &[(row.n, Ok(reading(1.8, Measurand::Transcript)))]);
        assert_eq!(card.proposed(), 1);
        assert_eq!(card.agreed(), 0);
        assert_eq!(card.precision(), Some(0.0));
        assert_eq!(card.needs_a_human().len(), 1);
    }

    #[test]
    fn an_unattempted_row_shrinks_no_denominator_silently() {
        let g = gold();
        let card = score(&g, &[]);
        assert_eq!(card.not_attempted(), 40);
        assert_eq!(card.attempted(), 0);
        assert_eq!(card.precision(), None, "no proposals, no precision");
        assert_eq!(card.recall(), None);
    }

    #[test]
    fn a_percent_row_converts_the_same_way_both_sides_do() {
        let g = gold();
        let row = g
            .rows
            .iter()
            .find(|r| r.extracted.unit == "percent" && r.is_usable())
            .expect("the sample has usable percent rows");
        let expected = 1.0 + row.extracted.magnitude.abs() / 100.0;
        assert!((row.fold_change().unwrap() - expected).abs() < 1e-12);
        assert!(matches!(
            score_row(row, &reading(expected, Measurand::Unspecified)),
            RowScore::Agreed { .. }
        ));
    }

    #[test]
    fn a_rejection_on_a_wrong_row_is_a_true_negative_and_names_its_reason() {
        let g = gold();
        let row = g.rows.iter().find(|r| !r.is_usable()).unwrap();
        let out = ExtractionOutcome::Rejected {
            rejection: Rejection::QuoteNotInArticle,
        };
        match score_row(row, &out) {
            RowScore::CorrectlyDeclined { why } => {
                assert!(why.contains("not in the retrieved article"), "{why}");
            }
            other => panic!("expected a true negative, got {other:?}"),
        }
    }

    #[test]
    fn the_measurand_grade_skips_rows_whose_own_label_is_known_wrong() {
        let g = gold();
        let row = g
            .rows
            .iter()
            .find(|r| r.measurand_label_is_wrong())
            .unwrap();
        // Gold says `mrna` and the sentence says protein, so neither answer can
        // be graded automatically — the row still agrees on the magnitude.
        let s = score_row(
            row,
            &reading(row.fold_change().unwrap(), Measurand::Protein),
        );
        assert_eq!(
            s,
            RowScore::Agreed {
                measurand_matches: None
            }
        );
    }
}
