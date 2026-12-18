//! Scoring an extraction route against `bench/extract/effect_size_gold.yaml`.
//!
//! `OQ-13` cannot be answered by building an extractor, only by measuring one
//! (`D-041`). The gold set is the fixed target and this module is the ruler.
//! It is deliberately **offline and deterministic**: outcomes are produced
//! first, by whatever route is being measured, and scored second, so a score is
//! reproducible from a saved run and a model never touches the arithmetic
//! (invariant 5).
//!
//! # The figures to beat, and there are three
//!
//! The deterministic route proposes all 40 rows and is right on 18 — **45%**.
//! Requiring a stated measurand leaves 10 proposals of which 8 have the right
//! quadruple — **80%**. Of those 8, two carry a measurand that is known wrong,
//! so the route states an eligible measurand *and gets it right* on 6 of 10 —
//! **60%**. All three are pinned by
//! `tests/the_gold_set_is_the_target_not_a_dial.rs` against being edited into
//! agreement.
//!
//! **60% is the Slot 2 bar.** `Measurand` has been a required argument since
//! `D-043` and `D-041` found 62 pairs differing *only* by measurand, so a fill
//! with the right magnitude and the wrong label is ambiguous between
//! contradictory numbers rather than merely incomplete. 80% answers a
//! different question — whether the quadruple is right — and quoting it as the
//! bar credits a route for a label nobody checked.
//!
//! # One article, several true answers
//!
//! A gold row is one hand-read reading of one (pmid, chemical, gene) triple,
//! and an article routinely carries more than one: a second dose, a second
//! cell system, a figure panel, total versus phosphorylated protein. A route
//! returning one of those has read the paper correctly and has not reproduced
//! this row. [`RowScore::AgreedOnAnAlternate`] is that third outcome, counted
//! apart from both `Agreed` and `DisagreedOnMagnitude`, and a row admits only
//! the alternates a human verified against the retrieved full text and wrote
//! into the file with their own quote and condition.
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

use chrono::NaiveDate;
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
    /// The hand-read measurand where the row's own label is known wrong, so a
    /// route can be graded against the sentence rather than against the
    /// heuristic's mistake. Both `measurand_label_wrong` rows carry one.
    #[serde(default)]
    pub correct_measurand: Option<String>,
    /// The experimental condition this reading belongs to — dose, cell system,
    /// figure panel, phospho versus total. Present where the article reports
    /// the same compound and gene at more than one.
    #[serde(default)]
    pub condition: Option<String>,
    /// Other readings of this same pair that are *also* true of this article,
    /// each hand-verified against the retrieved full text.
    ///
    /// A route that returns one of these has read the paper correctly and has
    /// not matched this row. That is a third outcome, not a win and not an
    /// error, and collapsing it into either would make the ruler lie in one
    /// direction or the other.
    #[serde(default)]
    pub alternates: Vec<Alternate>,
}

/// A second true reading of the same pair, with the condition that separates it.
#[derive(Debug, Clone, Deserialize)]
pub struct Alternate {
    pub magnitude: f64,
    pub unit: String,
    pub measurand: String,
    pub condition: String,
    pub quote: String,
}

impl Alternate {
    /// This reading as a fold change, by the same conversion as [`GoldRow`].
    pub fn fold_change(&self) -> Option<f64> {
        fold_change(self.magnitude, &self.unit)
    }

    pub fn measurand_key(&self) -> Option<&'static str> {
        measurand_label_key(&self.measurand)
    }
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

/// How much of the gold set the experimental-condition axis reaches (`D-048`).
///
/// Computed from the hand-read labels, offline and deterministically, so the
/// size of the axis is a tested figure rather than a sentence in a decision
/// record. `D-045` reported it as "four of five disagreements" — a statement
/// about one run's errors, which says nothing about how often the axis is
/// live in the set as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConditionCoverage {
    /// Rows whose hand-read reading records which experiment it belongs to.
    pub rows_with_condition: usize,
    /// Rows the article reports more than once for the same pair, so a correct
    /// reading of this paper need not be a match for this row.
    pub rows_with_alternates: usize,
    /// Alternates carrying the **same measurand** as their row and a different
    /// condition.
    ///
    /// The sharpest figure, and the one that justifies the type: neither
    /// `Measurand` nor `context` separates these readings, because both are a
    /// transcript or both a protein in the same system. Only the condition
    /// does.
    pub alternates_only_condition_differs: usize,
    /// Every alternate, whatever separates it.
    pub alternates_total: usize,
}

impl GoldSet {
    /// Measure the condition axis over the hand-read labels.
    pub fn condition_coverage(&self) -> ConditionCoverage {
        let mut c = ConditionCoverage {
            rows_with_condition: 0,
            rows_with_alternates: 0,
            alternates_only_condition_differs: 0,
            alternates_total: 0,
        };
        for row in &self.rows {
            if row.condition.is_some() {
                c.rows_with_condition += 1;
            }
            if !row.alternates.is_empty() {
                c.rows_with_alternates += 1;
            }
            c.alternates_total += row.alternates.len();
            let row_measurand = row
                .correct_measurand
                .as_deref()
                .unwrap_or(&row.extracted.measurand);
            for alt in &row.alternates {
                let same_measurand = alt.measurand.eq_ignore_ascii_case(row_measurand);
                let other_condition = row
                    .condition
                    .as_deref()
                    .is_none_or(|rc| !alt.condition.eq_ignore_ascii_case(rc));
                if same_measurand && other_condition {
                    c.alternates_only_condition_differs += 1;
                }
            }
        }
        c
    }
}

impl GoldRow {
    pub fn is_usable(&self) -> bool {
        self.verdict == "usable"
    }

    /// The hand-read magnitude as a fold change, so it can be compared with a
    /// route that reports one. A percent change is a change *from* control, so
    /// 78% is 1.78x — the same conversion `dr_layer2::extract` applies.
    pub fn fold_change(&self) -> Option<f64> {
        fold_change(self.extracted.magnitude, &self.extracted.unit)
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
        measurand_label_key(&self.extracted.measurand)
    }

    /// The measurand to grade a route against on this row.
    ///
    /// `correct_measurand` where the file records one, the row's own label
    /// otherwise, and `None` where the label is known wrong and no correction
    /// is recorded — a known-wrong label cannot grade anything, which is why
    /// `D-045`'s first run reported `measurand n/a` on exactly the two rows
    /// where the question was live.
    pub fn measurand_truth_key(&self) -> Option<&'static str> {
        match self.correct_measurand.as_deref() {
            Some(c) => measurand_label_key(c),
            None if self.measurand_label_is_wrong() => None,
            None => self.measurand_key(),
        }
    }
}

/// A percent change is a change *from* control, so 78% is 1.78x — the same
/// conversion `dr_layer2::extract` applies.
fn fold_change(magnitude: f64, unit: &str) -> Option<f64> {
    match unit {
        "fold" => Some(magnitude.abs()),
        "percent" => Some(1.0 + magnitude.abs() / 100.0),
        _ => None,
    }
}

/// The gold set's measurand spelling as `dr_core::Measurand`'s.
fn measurand_label_key(label: &str) -> Option<&'static str> {
    match label {
        "mrna" => Some("transcript"),
        "protein" => Some("protein"),
        "activity" => Some("activity"),
        "promoter_reporter" => Some("promoter_reporter"),
        _ => None,
    }
}

impl GoldSet {
    pub fn from_yaml_file(path: &std::path::Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("reading {}: {e}", path.display()))?;
        serde_yml::from_str(&raw).map_err(|e| format!("parsing {}: {e}", path.display()))
    }

    pub fn from_yaml_bytes(bytes: &[u8]) -> Result<Self, String> {
        let raw = std::str::from_utf8(bytes).map_err(|e| format!("the gold set: {e}"))?;
        serde_yml::from_str(raw).map_err(|e| format!("parsing the gold set: {e}"))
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
            measurand_stated_and_labelled_right: stated
                .iter()
                .filter(|r| r.is_usable() && !r.measurand_label_is_wrong())
                .count(),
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
    /// Of those, the rows whose measurand label is also right.
    pub measurand_stated_and_labelled_right: usize,
}

impl Baseline {
    /// Precision over everything the deterministic route proposes: 45%.
    pub fn precision(&self) -> f64 {
        ratio(self.usable, self.rows)
    }

    /// Precision over the rows where it states an eligible measurand: 80%.
    ///
    /// This counts a row usable when the *quadruple* is right. It says nothing
    /// about whether the measurand it stated was the correct one, and two of
    /// its eight numerator rows carry a measurand that is known wrong.
    pub fn precision_with_measurand(&self) -> f64 {
        ratio(self.measurand_stated_usable, self.measurand_stated)
    }

    /// Precision over the same rows, requiring the measurand to be right too:
    /// **60%**. The figure a route has to beat to fill Slot 2.
    ///
    /// `Measurand` is a required argument (`D-043`) and `D-041` found 62 pairs
    /// differing *only* by measurand, so a fill with the right magnitude and
    /// the wrong label is ambiguous between contradictory numbers rather than
    /// merely incomplete. 80% is the quadruple figure and this is the Slot 2
    /// one; they are different questions and both are reported.
    pub fn precision_measurand_correct(&self) -> f64 {
        ratio(
            self.measurand_stated_and_labelled_right,
            self.measurand_stated,
        )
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
    /// Gold says usable; the route proposed a magnitude this article does
    /// carry, under a condition this row is not about — a different dose, cell
    /// system, figure panel, or total versus phosphorylated protein.
    ///
    /// The route read the paper correctly and did not match this row. Counted
    /// in its own column and never folded into `Agreed`, so the strict figure
    /// stays strict; `Scorecard::precision_article_true` reports the other
    /// reading. Every alternate was hand-verified against the retrieved full
    /// text before it was written into the file.
    AgreedOnAnAlternate {
        gold: f64,
        proposed: f64,
        condition: String,
        measurand_matches: Option<bool>,
    },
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
            Self::Agreed { .. }
                | Self::AgreedOnAnAlternate { .. }
                | Self::DisagreedOnMagnitude { .. }
                | Self::FalsePositive { .. }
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
            Self::AgreedOnAnAlternate {
                gold,
                proposed,
                condition,
                measurand_matches,
            } => {
                let m = match measurand_matches {
                    Some(true) => ", measurand right",
                    Some(false) => ", measurand wrong",
                    None => "",
                };
                format!(
                    "alternate reading{m}: proposed {proposed:.4}x ({condition}); this row is {gold:.4}x"
                )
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
    pub fn agreed_on_alternate(&self) -> usize {
        self.count(|s| matches!(s, RowScore::AgreedOnAnAlternate { .. }))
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
    /// Agreed proposals, on the row or an alternate, whose measurand the
    /// gold set knows to be wrong.
    pub fn wrong_measurand(&self) -> usize {
        self.count(|s| {
            matches!(
                s,
                RowScore::Agreed {
                    measurand_matches: Some(false)
                } | RowScore::AgreedOnAnAlternate {
                    measurand_matches: Some(false),
                    ..
                }
            )
        })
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

    /// Of everything it proposed, how much is a true reading of its article —
    /// counting a hand-verified alternate as read correctly.
    ///
    /// Reported *next to* [`Self::precision`] and never instead of it. The
    /// strict figure answers "did it reproduce the hand-read row"; this one
    /// answers "did it read the paper". A route that cannot be pinned to a
    /// condition scores well here and still cannot fill Slot 2, because a
    /// `MeasuredEffect` needs one number.
    pub fn precision_article_true(&self) -> Option<f64> {
        (self.proposed() > 0)
            .then(|| ratio(self.agreed() + self.agreed_on_alternate(), self.proposed()))
    }

    /// Of the usable rows it was given, how many it matched exactly.
    pub fn recall(&self) -> Option<f64> {
        (self.usable_attempted() > 0).then(|| ratio(self.agreed(), self.usable_attempted()))
    }

    /// Of the usable rows it was given, how many it read truthfully.
    pub fn recall_article_true(&self) -> Option<f64> {
        (self.usable_attempted() > 0).then(|| {
            ratio(
                self.agreed() + self.agreed_on_alternate(),
                self.usable_attempted(),
            )
        })
    }

    fn usable_attempted(&self) -> usize {
        self.agreed() + self.agreed_on_alternate() + self.disagreed() + self.missed()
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
                }
                | RowScore::AgreedOnAnAlternate {
                    measurand_matches: Some(m),
                    ..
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
            let proposed_measurand = measurand_key(&reading.measurand);
            if !magnitudes_agree(gold, proposed) {
                // A number this article carries under another condition is a
                // correct reading of the paper and a miss against this row.
                if let Some(alt) = row.alternates.iter().find(|a| {
                    a.fold_change()
                        .is_some_and(|f| magnitudes_agree(f, proposed))
                }) {
                    return RowScore::AgreedOnAnAlternate {
                        gold,
                        proposed,
                        condition: alt.condition.clone(),
                        measurand_matches: alt.measurand_key().map(|k| k == proposed_measurand),
                    };
                }
                return RowScore::DisagreedOnMagnitude { gold, proposed };
            }
            RowScore::Agreed {
                measurand_matches: row.measurand_truth_key().map(|k| k == proposed_measurand),
            }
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

impl Scorecard {
    /// The trust score a reader earned on this scorecard (`D-081`), or why
    /// none can be written. A score over part of the set, or with any row
    /// not attempted, is refused: it is not the reader's precision on the
    /// gold set.
    pub fn reading_trust_score(
        &self,
        reader: &dr_sources::reader::ReaderModel,
        gold_sha256: &str,
        scored_on: NaiveDate,
        readings_from: Option<NaiveDate>,
    ) -> Result<dr_layer2::extract::ReadingTrustScore, String> {
        if self.not_attempted() > 0 {
            return Err(format!(
                "{} of {} gold rows were not attempted, so this is not a precision over the \
                 gold set",
                self.not_attempted(),
                self.scores.len()
            ));
        }
        if gold_sha256 != dr_layer2::extract::GOLD_SET_SHA256
            || self.scores.len() != dr_layer2::extract::GOLD_SET_ROWS
        {
            return Err(
                "this gold set is not bench/extract/effect_size_gold.yaml, so a score over it \
                 is not this reader's precision on the gold set"
                    .into(),
            );
        }
        let (reads_as, fingerprint) = dr_layer2::extract::reading_fingerprint(reader);
        Ok(dr_layer2::extract::ReadingTrustScore {
            reader: reads_as,
            fingerprint,
            gold_sha256: gold_sha256.to_string(),
            gold_rows: self.scores.len(),
            attempted: self.attempted(),
            proposed: self.proposed(),
            agreed: self.agreed(),
            agreed_on_alternate: self.agreed_on_alternate(),
            false_positives: self.false_positives(),
            wrong_measurand: self.wrong_measurand(),
            scored_on,
            readings_from,
        })
    }
}

/// Retrieve a row's article and find the passage its hand-read quote sits in.
///
/// Separate from [`read_row`] so the coverage ceiling can be measured
/// without a credential: a row that fails here would never have reached the
/// model, and counting it as a miss would blame extraction for retrieval.
pub async fn prepare_row(
    fetcher: &dr_sources::http::Fetcher,
    row: &GoldRow,
) -> Result<(dr_sources::bioc::BiocDocument, usize), String> {
    let pmid = dr_core::Pmid::new(row.pmid).map_err(|e| e.to_string())?;
    let url = dr_sources::pubtator::urls::export_biocjson(&[pmid], true);
    let key = dr_sources::cache::CacheKey::new(
        dr_core::provenance::DbSource::PubTator,
        &url,
        chrono::Utc::now().date_naive(),
    );
    let resp = fetcher
        .get(&key)
        .await
        .map_err(|e| format!("fetching full text for PMID {}: {e}", row.pmid))?;
    let docs = dr_sources::bioc::parse_biocjson(&resp.body)
        .map_err(|e| format!("parsing full text for PMID {}: {e}", row.pmid))?;
    let doc = docs
        .into_iter()
        .find(|d| d.pmid.get() == row.pmid)
        .ok_or_else(|| format!("PMID {} is not in the response", row.pmid))?;

    // The passage the hand-read quote sits in. Not the sentence: rule 2 — whose
    // number is this — cannot be applied without the surrounding experiment.
    let location = doc.locate_verbatim(&row.quote).ok_or_else(|| {
        format!(
            "the gold quote for row {} is not in the retrieved full text",
            row.n
        )
    })?;
    if location.passage_index >= doc.passages.len() {
        return Err(format!("row {}: passage index out of range", row.n));
    }
    Ok((doc, location.passage_index))
}

/// What a reader is asked for one gold row: a piece of the paper's page and
/// the gene whose amounts are wanted.
#[derive(Debug)]
pub struct RowQuestion {
    pub page: dr_survey::PaperPage,
    pub index: usize,
    pub topic: dr_survey::Topic,
    pub genes: Vec<String>,
}

/// The question for `row` over `doc`, PubTator's text of its paper, or
/// `None` when the row's quote is in no piece a run reads.
pub fn row_question(doc: &dr_sources::bioc::BiocDocument, row: &GoldRow) -> Option<RowQuestion> {
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let wanted = squash(&row.quote);
    // The page a run builds from PubTator's text: the row's quote was read
    // in that text.
    let mut pieces = Vec::new();
    dr_survey::fetch::document_pieces(doc, &mut pieces);
    let page = dr_survey::PaperPage {
        key: format!("PMID:{}", row.pmid),
        pmid: Some(row.pmid),
        pmcid: None,
        title: String::new(),
        fetched_on: chrono::Utc::now().date_naive(),
        package: dr_survey::Package::NoPmcid,
        pieces,
        files_not_read: Vec::new(),
        text_from: Some(dr_survey::TextFrom::PubTator),
    };
    let index = dr_survey::read::readable(&page).into_iter().find(|i| {
        let piece = &page.pieces[*i];
        !matches!(piece.content, dr_survey::Content::Grid { .. })
            && squash(dr_survey::read::quotable(piece)).contains(&wanted)
    })?;
    Some(RowQuestion {
        page,
        index,
        topic: dr_survey::Topic {
            gene: row.gene.text.clone(),
            names: vec![row.gene.text.clone()],
            disease: None,
            scope: dr_survey::Scope::TitleOrAbstract,
        },
        genes: vec![row.gene.text.clone()],
    })
}

/// Put the piece of the article that holds one gold row to `reader`, and
/// verify the amount it gives for the row's compound and gene (`D-092`).
///
/// The page is built from PubTator's text as a run builds it, since the
/// row's quote was read in that text, and the piece is the one that holds
/// the quote. A row whose quote sits in a section no run reads (methods,
/// introduction, discussion) is answered "no effect size" without asking:
/// that is what the route does with it.
///
/// Of the amounts the reader gives for the pair, the row's is the one whose
/// quote overlaps the row's own. An amount elsewhere in the piece is another
/// statement and is not scored here.
///
/// `Err` is "this row could not be asked", which the scorer counts as not
/// attempted rather than as a miss. A piece is read through `reader`'s
/// signed-in tool at `bin`; with none, only an answer already cached is
/// used.
pub async fn read_row(
    fetcher: &dr_sources::http::Fetcher,
    model_fetcher: &dr_sources::http::Fetcher,
    reader: &dr_sources::reader::ReaderModel,
    bin: Option<std::path::PathBuf>,
    row: &GoldRow,
    as_of: Option<NaiveDate>,
) -> Result<ExtractionOutcome, String> {
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (doc, _) = prepare_row(fetcher, row).await?;
    let tool_reader = reader.as_signed_in_tool().ok_or_else(|| {
        format!(
            "row {}: {reader} has no signed-in tool, and a paper is read through one",
            row.n
        )
    })?;
    let wanted = squash(&row.quote);
    let Some(RowQuestion {
        page,
        index,
        topic,
        genes,
    }) = row_question(&doc, row)
    else {
        return Ok(ExtractionOutcome::NoEffectSize {
            reason: "the row's text is in a section no run reads".into(),
        });
    };
    let reading = dr_survey::read::ask(
        model_fetcher,
        &tool_reader,
        bin,
        &topic,
        &genes,
        &page,
        index,
        as_of,
    )
    .await
    .map_err(|e| format!("row {}: {e}", row.n))?;
    let document = page
        .document()
        .ok_or_else(|| format!("row {}: the page has no PMID", row.n))?;
    let norm = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let chemical = norm(&row.chemical.text);
    let mine = reading.amounts.iter().find(|a| {
        let (agent, quote) = (norm(&a.agent), squash(&a.quote));
        !agent.is_empty()
            && (agent.contains(&chemical) || chemical.contains(&agent))
            && (wanted.contains(&quote) || quote.contains(&wanted))
    });
    Ok(match mine {
        Some(amount) => dr_layer2::extract::verify(
            &amount.proposal(),
            &document,
            &row.chemical.text,
            &row.gene.text,
        ),
        None => ExtractionOutcome::NoEffectSize {
            reason: "the reader gave no amount for this compound and gene in the row's text".into(),
        },
    })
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
    use dr_core::evidence::ExperimentalCondition;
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
            system: "mdx mouse muscle".into(),
            condition: ExperimentalCondition::Unstated,
            text: dr_sources::bioc::TextOrigin::PubTator,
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
        assert_eq!(b.measurand_stated_and_labelled_right, 6);
        assert!((b.precision() - 0.45).abs() < 1e-9, "{}", b.precision());
        assert!(
            (b.precision_with_measurand() - 0.80).abs() < 1e-9,
            "{}",
            b.precision_with_measurand()
        );
        // The Slot 2 bar, two rows below the quadruple figure.
        assert!(
            (b.precision_measurand_correct() - 0.60).abs() < 1e-9,
            "{}",
            b.precision_measurand_correct()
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
                    // The *truth*, not the row's own label: on the two
                    // `measurand_label_wrong` rows those differ, and a run
                    // that reproduced the label would be reproducing the
                    // heuristic's mistake.
                    let m = match r.measurand_truth_key() {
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
        assert_eq!(
            card.agreed_on_alternate(),
            0,
            "a perfect run matches the row"
        );
        assert_eq!(card.precision_article_true(), Some(1.0));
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
    fn a_row_whose_own_label_is_wrong_is_graded_against_the_correction() {
        let g = gold();
        let row = g
            .rows
            .iter()
            .find(|r| r.measurand_label_is_wrong())
            .unwrap();
        assert_eq!(row.extracted.measurand, "mrna");
        assert_eq!(row.measurand_truth_key(), Some("protein"));

        // Reading the sentence is right, and reproducing the row's own label is
        // wrong. Before `correct_measurand` both returned `None`, so the only
        // two rows where the measurand question is live were the two the ruler
        // could not see.
        assert_eq!(
            score_row(
                row,
                &reading(row.fold_change().unwrap(), Measurand::Protein)
            ),
            RowScore::Agreed {
                measurand_matches: Some(true)
            }
        );
        assert_eq!(
            score_row(
                row,
                &reading(row.fold_change().unwrap(), Measurand::Transcript)
            ),
            RowScore::Agreed {
                measurand_matches: Some(false)
            }
        );
    }

    #[test]
    fn a_number_this_article_carries_under_another_condition_is_its_own_outcome() {
        let g = gold();
        let row = g
            .rows
            .iter()
            .find(|r| !r.alternates.is_empty())
            .expect("the gold set records hand-verified alternates");
        let alt = &row.alternates[0];

        // Read correctly, matched to the wrong row: neither a win nor an error.
        let s = score_row(
            row,
            &reading(alt.fold_change().unwrap(), Measurand::Protein),
        );
        match &s {
            RowScore::AgreedOnAnAlternate { condition, .. } => {
                assert_eq!(condition, &alt.condition);
            }
            other => panic!("expected an alternate reading, got {other:?}"),
        }
        assert!(s.was_proposed());

        // And it never improves the strict figure.
        let card = score(
            &g,
            &[(
                row.n,
                Ok(reading(alt.fold_change().unwrap(), Measurand::Protein)),
            )],
        );
        assert_eq!(card.agreed(), 0);
        assert_eq!(card.agreed_on_alternate(), 1);
        assert_eq!(card.precision(), Some(0.0));
        assert_eq!(card.precision_article_true(), Some(1.0));
    }

    #[test]
    fn a_magnitude_in_no_reading_of_the_article_is_still_a_disagreement() {
        let g = gold();
        let row = g.rows.iter().find(|r| !r.alternates.is_empty()).unwrap();
        // 7.77x is neither this row's reading nor any alternate's, so the
        // alternates cannot be used to absorb an arbitrary number.
        assert!(matches!(
            score_row(row, &reading(7.77, Measurand::Protein)),
            RowScore::DisagreedOnMagnitude { .. }
        ));
    }

    #[test]
    fn every_outcome_prints_a_label_that_says_which_it_is() {
        let labels: Vec<String> = [
            RowScore::Agreed {
                measurand_matches: Some(true),
            },
            RowScore::Agreed {
                measurand_matches: Some(false),
            },
            RowScore::Agreed {
                measurand_matches: None,
            },
            RowScore::DisagreedOnMagnitude {
                gold: 1.2,
                proposed: 1.8,
            },
            RowScore::AgreedOnAnAlternate {
                gold: 1.2,
                proposed: 3.5,
                condition: "promoter reporter".into(),
                measurand_matches: Some(true),
            },
            RowScore::AgreedOnAnAlternate {
                gold: 1.2,
                proposed: 3.5,
                condition: "c".into(),
                measurand_matches: Some(false),
            },
            RowScore::AgreedOnAnAlternate {
                gold: 1.2,
                proposed: 3.5,
                condition: "c".into(),
                measurand_matches: None,
            },
            RowScore::Missed {
                why: "rule 3".into(),
            },
            RowScore::CorrectlyDeclined {
                why: "rule 1".into(),
            },
            RowScore::FalsePositive {
                proposed: 2.0,
                why: "verified".into(),
            },
            RowScore::NotAttempted {
                why: "no outcome".into(),
            },
        ]
        .iter()
        .map(RowScore::label)
        .collect();
        assert_eq!(
            labels,
            [
                "agreed, measurand right",
                "agreed, measurand wrong",
                "agreed",
                "NEEDS A HUMAN: gold 1.2000x, proposed 1.8000x",
                "alternate reading, measurand right: proposed 3.5000x (promoter reporter); this row is 1.2000x",
                "alternate reading, measurand wrong: proposed 3.5000x (c); this row is 1.2000x",
                "alternate reading: proposed 3.5000x (c); this row is 1.2000x",
                "missed: rule 3",
                "declined: rule 1",
                "FALSE POSITIVE: proposed 2.0000x — verified",
                "not attempted: no outcome",
            ]
        );
    }

    #[test]
    fn a_usable_row_the_route_declined_is_a_miss_and_counts_against_recall_only() {
        let g = gold();
        let row = g.rows.iter().find(|r| r.is_usable()).unwrap();
        let declined = ExtractionOutcome::NoEffectSize {
            reason: "rule 3".into(),
        };
        assert!(matches!(score_row(row, &declined), RowScore::Missed { .. }));
        let card = score(&g, &[(row.n, Ok(declined))]);
        assert_eq!(card.missed(), 1);
        assert_eq!(card.proposed(), 0);
        assert_eq!(card.precision(), None, "declining proposes nothing");
        assert_eq!(card.recall(), Some(0.0));
        assert_eq!(card.recall_article_true(), Some(0.0));
        assert_eq!(card.measurand_precision(), None);
    }

    #[test]
    fn an_errored_row_is_not_attempted_and_keeps_its_error() {
        let g = gold();
        let n = g.rows[0].n;
        let card = score(&g, &[(n, Err("api.anthropic.com 529".into()))]);
        assert_eq!(
            card.scores.iter().find(|(m, _)| *m == n).unwrap().1,
            RowScore::NotAttempted {
                why: "api.anthropic.com 529".into()
            }
        );
        assert_eq!(card.attempted(), 0);
        assert_eq!(g.row(n).map(|r| r.n), Some(n));
        assert!(g.row(usize::MAX).is_none());
    }

    #[test]
    fn a_row_in_a_unit_with_no_fold_change_cannot_be_scored() {
        let g = gold();
        let mut row = g.rows.iter().find(|r| r.is_usable()).unwrap().clone();
        row.extracted.unit = "cells per field".into();
        assert_eq!(row.fold_change(), None);
        match score_row(&row, &reading(1.5, Measurand::Protein)) {
            RowScore::NotAttempted { why } => assert!(why.contains("cells per field"), "{why}"),
            other => panic!("expected not attempted, got {other:?}"),
        }
    }

    #[test]
    fn a_non_finite_or_non_positive_proposal_never_agrees() {
        let g = gold();
        let row = g.rows.iter().find(|r| r.is_usable()).unwrap();
        for bad in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            assert!(
                matches!(
                    score_row(row, &reading(bad, Measurand::Protein)),
                    RowScore::DisagreedOnMagnitude { .. }
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_measurand_outside_the_gold_vocabulary_is_never_counted_right() {
        let g = gold();
        let row = g
            .rows
            .iter()
            .find(|r| r.is_usable() && r.measurand_truth_key().is_some())
            .expect("a usable row with a checkable measurand");
        let fold = row.fold_change().unwrap();
        for m in [
            Measurand::TranscriptAndProtein,
            Measurand::PromoterReporter,
            Measurand::NotAGeneProduct("muscle mass".into()),
            Measurand::Unspecified,
        ] {
            if Some(super::measurand_key(&m)) == row.measurand_truth_key() {
                continue;
            }
            assert_eq!(
                score_row(row, &reading(fold, m.clone())),
                RowScore::Agreed {
                    measurand_matches: Some(false)
                },
                "{m:?}"
            );
        }
    }

    #[test]
    fn an_alternate_with_a_checkable_measurand_enters_measurand_precision() {
        let g = gold();
        let (row, alt) = g
            .rows
            .iter()
            .find_map(|r| {
                r.alternates
                    .iter()
                    .find(|a| a.measurand_key().is_some())
                    .map(|a| (r, a))
            })
            .expect("an alternate with a gold-vocabulary measurand");
        let card = score(
            &g,
            &[(
                row.n,
                Ok(reading(alt.fold_change().unwrap(), Measurand::Activity)),
            )],
        );
        let right = alt.measurand_key() == Some("activity");
        assert_eq!(
            card.measurand_precision(),
            Some(if right { 1.0 } else { 0.0 })
        );
    }

    #[test]
    fn an_empty_baseline_reports_zero_rather_than_dividing_by_it() {
        let b = Baseline {
            rows: 0,
            usable: 0,
            measurand_stated: 0,
            measurand_stated_usable: 0,
            measurand_stated_and_labelled_right: 0,
        };
        assert_eq!(b.precision(), 0.0);
        assert_eq!(b.precision_with_measurand(), 0.0);
    }

    #[test]
    fn a_gold_file_that_cannot_be_read_or_parsed_names_the_path() {
        let tmp = tempfile::Builder::new()
            .prefix("dr-bench-gold-")
            .tempdir()
            .unwrap();
        let dir = tmp.path().to_path_buf();
        let missing = dir.join("absent.yaml");
        let err = GoldSet::from_yaml_file(&missing).unwrap_err();
        assert!(
            err.starts_with("reading ") && err.contains("absent.yaml"),
            "{err}"
        );

        let malformed = dir.join("malformed.yaml");
        std::fs::write(&malformed, "rows: [ { n: one } ]\n").unwrap();
        let err = GoldSet::from_yaml_file(&malformed).unwrap_err();
        assert!(
            err.starts_with("parsing ") && err.contains("malformed.yaml"),
            "{err}"
        );
    }
}
