//! Scoring the labeled set (`ARCHITECTURE.md` §7, `D-004`, `D-010`).
//!
//! # Two rules about denominators
//!
//! 1. **A pair that was never run is not a miss.** An entry with no curated
//!    variant ([`crate::labels::CaseAvailability::Unavailable`]) produces
//!    [`PairOutcome::NotRun`], which is excluded from every scored denominator
//!    and reported as its own count. Folding it in as a miss would understate
//!    recall; folding it in as a hit would be a lie.
//! 2. **An empty denominator yields `None`, never `0.0`.** A rate over nothing
//!    measured is not zero, and a report that prints `0.00` for it invites
//!    exactly the wrong conclusion. Every rate here returns [`Option<f64>`].
//!
//! # The metric the project exists to produce
//!
//! [`DifferentiatingPair`] — a labeled positive that the mechanistic route
//! emitted as four-slot-complete *and* the knowledge-graph baseline ranked
//! poorly. §7: "that comparison is the entire scientific argument for the
//! platform."

use crate::baseline::BaselineRank;
use crate::labels::{LabelBasis, LabelVerdict};
use dr_core::{Slot, SlotFailure, SlotReport};
use serde::{Deserialize, Serialize};

/// What the pipeline did with one labeled pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum PairOutcome {
    /// Emitted as a four-slot-complete candidate, at this 1-based rank.
    Emitted { rank: usize },
    /// Surfaced by an engine but withheld, with the state of all four slots.
    /// For a negative this is the correct behaviour, not a failure.
    ///
    /// Carries the whole [`SlotReport`] rather than a list of empty slots
    /// (`D-037`): a slot that was filled and failed blocked this pair just as
    /// firmly, and reading it out of a list of absences was impossible.
    Withheld {
        slots: SlotReport,
        rationale: String,
    },
    /// No engine surfaced this compound at all.
    NotSurfaced,
    /// The entry had no runnable case, so nothing was attempted.
    /// Excluded from every scored denominator.
    NotRun { reason: String },
}

impl PairOutcome {
    pub fn was_run(&self) -> bool {
        !matches!(self, Self::NotRun { .. })
    }

    pub fn emitted_rank(&self) -> Option<usize> {
        match self {
            Self::Emitted { rank } => Some(*rank),
            _ => None,
        }
    }
}

/// One labeled pair after the pipeline ran, with the baseline for comparison.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredPair {
    pub drug_name: String,
    pub basis: LabelBasis,
    pub verdict: LabelVerdict,
    pub outcome: PairOutcome,
    /// Every baseline arm that scored this pair. Empty means no arm covered it,
    /// which is not the same as the arms ranking it badly.
    #[serde(default)]
    pub baselines: Vec<BaselineRank>,
}

/// A labeled positive we emitted that every covering baseline ranked poorly.
///
/// Requiring *all* covering arms to bury the pair, rather than any one of
/// them, keeps the headline result from being manufactured by picking the
/// least favourable arm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DifferentiatingPair {
    pub entry_id: String,
    pub disease_name: String,
    pub drug_name: String,
    pub our_rank: usize,
    pub baselines: Vec<BaselineRank>,
}

/// What happened when the harness tried to run an entry.
///
/// `NotAttempted` and `Failed` are kept apart on purpose. The first is a
/// coverage gap in the labeled set; the second is a bug or an outage in our
/// own pipeline. Collapsing them would let a crash masquerade as missing data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EntryStatus {
    /// The pipeline ran to completion. See [`RunOutcome`].
    Ran { outcome: RunOutcome },
    /// No curated variant, so Layer 1's gate could not be evaluated.
    NotAttempted { reason: String },
    /// The pipeline errored. Scored as neither hit nor miss, counted on its own.
    Failed { error: String },
}

impl EntryStatus {
    pub fn ran(&self) -> bool {
        matches!(self, Self::Ran { .. })
    }

    pub fn abstained(&self) -> bool {
        matches!(
            self,
            Self::Ran {
                outcome: RunOutcome::Abstained { .. }
            }
        )
    }

    pub fn abstention_stage(&self) -> Option<&AbstentionStage> {
        match self {
            Self::Ran {
                outcome: RunOutcome::Abstained { stage },
            } => Some(stage),
            _ => None,
        }
    }
}

/// What a completed run produced.
///
/// This replaced a bare `abstained: bool` (`D-031`). Abstention is a
/// first-class verdict (`D-010`), and a verdict that cannot say why it was
/// reached is not reportable: "no usable paralog exists" and "we found one and
/// our own safety table could not evaluate it" are opposite findings, and both
/// arrived as `true`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RunOutcome {
    Emitted { count: usize },
    Abstained { stage: AbstentionStage },
}

/// How many candidates each state of one slot accounts for.
///
/// Two counters, not one, because `D-035` is what a single "missing" counter
/// costs: on BM-M011 36 of 59 withheld candidates had a failed Slot 4 verdict
/// and the report said `slot4 0`. `unfilled` is a statement about what we
/// could retrieve; `failed` is a statement about the candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SlotCounts {
    pub unfilled: usize,
    pub failed: usize,
}

impl SlotCounts {
    /// Candidates this slot blocked, by either route.
    pub fn blocked(&self) -> usize {
        self.unfilled + self.failed
    }
}

/// The four-slot tally over one population of withheld candidates.
///
/// `population` is carried with the counts on purpose. A count without its
/// denominator is the error `D-019` made and `D-031` repeated, and this struct
/// is reported twice over two different populations (`D-037`), so a reader who
/// loses track of which is which gets the wrong answer rather than no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SlotTally {
    pub population: usize,
    pub target_justification: SlotCounts,
    pub compound_to_target: SlotCounts,
    pub tissue_context: SlotCounts,
    pub safety_direction: SlotCounts,
    /// Of `compound_to_target.failed`, those failed because the literature
    /// contradicts the route (`D-062`). Named apart because the other Slot 2
    /// failure, an effect size measuring the wrong thing, calls for different
    /// work.
    #[serde(default)]
    pub contradicted: usize,
    /// Of `tissue_context.failed`, every one: Slot 3 fails only when its
    /// evidence is a tumour-line transfer the run's policy did not admit
    /// (`D-067`). Named so a reader can see the threshold's cost.
    #[serde(default)]
    pub transfer_not_admitted: usize,
}

impl SlotTally {
    /// Tally the states of every slot over `reports`.
    pub fn of<'a>(reports: impl Iterator<Item = &'a SlotReport>) -> Self {
        let mut t = Self::default();
        for r in reports {
            t.population += 1;
            for (slot, state) in r.all() {
                let c = match slot {
                    Slot::TargetJustification => &mut t.target_justification,
                    Slot::CompoundToTarget => &mut t.compound_to_target,
                    Slot::TissueContext => &mut t.tissue_context,
                    Slot::SafetyDirection => &mut t.safety_direction,
                };
                if state.is_unfilled() {
                    c.unfilled += 1;
                } else if let Some(failure) = state.failure() {
                    c.failed += 1;
                    if failure == SlotFailure::ContradictedByLiterature {
                        t.contradicted += 1;
                    }
                    if matches!(
                        failure,
                        SlotFailure::TransferBelowThreshold | SlotFailure::TransferThresholdNotSet
                    ) {
                        t.transfer_not_admitted += 1;
                    }
                }
            }
        }
        t
    }

    pub fn counts(&self, slot: Slot) -> SlotCounts {
        match slot {
            Slot::TargetJustification => self.target_justification,
            Slot::CompoundToTarget => self.compound_to_target,
            Slot::TissueContext => self.tissue_context,
            Slot::SafetyDirection => self.safety_direction,
        }
    }

    /// All four, in contract order, for printing.
    pub fn all(&self) -> [(Slot, SlotCounts); 4] {
        [
            (Slot::TargetJustification, self.target_justification),
            (Slot::CompoundToTarget, self.compound_to_target),
            (Slot::TissueContext, self.tissue_context),
            (Slot::SafetyDirection, self.safety_direction),
        ]
    }
}

/// Where an abstaining run stopped.
///
/// The three variants are three different claims about the world, and only
/// the first is a statement about the disease. [`AbstentionStage::NoCompound`]
/// says our engines had nothing to offer a target we believed in;
/// How many distinct drugs an `AllWithheld` abstention's records are
/// (`D-078`, closing `OQ-36`).
///
/// A `WithheldCandidate` is one **record**, not one drug: the same compound
/// reaches a target through more than one engine, and since `D-077` through
/// more than one pathway node — on the ADSS1 anchor seven drugs each arrive
/// through both IMPDH1 and IMPDH2, paralogs for which Open Targets lists the
/// same inhibitors. The record counts answer "how many records" and these
/// answer "how many drugs", which is `D-019`'s question and usually the one a
/// reader means. Keyed by
/// [`dr_core::compound::CompoundRef::identity_key`].
///
/// One state rather than two `Option`s, for `D-076`'s reason: a report either
/// carries these counts or does not, and a `Some`/`None` mixture was a shape
/// nothing produces. `NotCarried` is the serde default, because a drug count
/// of 0 beside a non-zero record count is a measurement nobody made (`D-023`)
/// -- the argument that also keeps `Layer3Report::layer1_targets` undefaulted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DrugCounts {
    #[default]
    NotCarried,
    Counted {
        considered: usize,
        eligible: usize,
    },
}

/// [`AbstentionStage::AllWithheld`] says we had candidates and the four-slot
/// contract rejected every one, which may be the contract working or may be a
/// gap in our own tables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum AbstentionStage {
    /// Layer 1 ranked no target at all: the variant gate blocked it, or no
    /// paralog survived scoring.
    NoTarget,
    /// Layer 1 produced targets; no engine proposed a single compound.
    NoCompound { targets_examined: usize },
    /// Compounds were proposed and every one failed the four-slot contract.
    AllWithheld {
        considered: usize,
        /// Of `considered`, those that resolve to an approved drug (`D-036`,
        /// invariant 7). The rest were never eligible on identity grounds, so
        /// a slot tally over all of `considered` is partly a tally over things
        /// that are not drugs — on BM-M011 that was 43 of 59.
        eligible: usize,
        /// How many **drugs** those records are (`D-078`, closing `OQ-36`).
        #[serde(default)]
        drugs: DrugCounts,
        /// The slot tally over every candidate considered. Useful for
        /// comparing runs; **not** the figure that says what evidence is
        /// missing.
        slots: Box<SlotTally>,
        /// The slot tally over the eligible population only. This is the one
        /// that answers "what would it take to emit something", because every
        /// candidate in it is a drug a clinician could prescribe.
        eligible_slots: Box<SlotTally>,
        /// No hazard keyword could be derived for this disease, so Slot 4
        /// could not be evaluated for **any** compound and fails closed
        /// (`D-020`, `OQ-6`). When this is true the abstention says more about
        /// our keyword table than about the disease, and the entry must not be
        /// read as evidence that no treatment was reachable.
        hazard_keywords_missing: bool,
    },
}

impl AbstentionStage {
    /// Short label for a report line.
    pub fn label(&self) -> &'static str {
        match self {
            Self::NoTarget => "no target",
            Self::NoCompound { .. } => "no compound",
            Self::AllWithheld { .. } => "all withheld",
        }
    }

    /// Candidates considered that are not approved drugs: rejected on
    /// identity rather than on evidence (`D-036`). Not a slot — invariant 7 is
    /// explicit that an unapproved compound is not a *missing slot* — so it
    /// has to be counted here or it is counted nowhere.
    pub fn not_approved(&self) -> usize {
        match self {
            Self::AllWithheld {
                considered,
                eligible,
                ..
            } => considered.saturating_sub(*eligible),
            _ => 0,
        }
    }

    /// True when this abstention is attributable to a gap in our own tables
    /// rather than to an absence of evidence about the disease. Counted
    /// separately in the metrics because it inflates the abstention rate
    /// without being a finding.
    pub fn is_our_gap(&self) -> bool {
        matches!(
            self,
            Self::AllWithheld {
                hazard_keywords_missing: true,
                ..
            }
        )
    }
}

/// One entry's result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredEntry {
    pub entry_id: String,
    pub disease_name: String,
    pub causal_gene_symbol: String,
    pub status: EntryStatus,
    pub pairs: Vec<ScoredPair>,
    /// Compounds the pipeline emitted that carry no label at all. Not scored —
    /// an unlabeled emission is neither right nor wrong against this set — but
    /// counted, because a system emitting 50 unlabeled compounds per case is
    /// behaving differently from one emitting two.
    #[serde(default)]
    pub unlabeled_emissions: Vec<String>,
    /// What this entry proposed measuring (`D-074`).
    #[serde(default)]
    pub screens: ScreenSummary,
}

/// What a run proposed measuring for one entry, in counts.
///
/// `BenchmarkReport` carried no screens at all, so an entry that abstained and
/// proposed two screens with four drugs waiting on them read identically to one
/// that proposed none — `D-050`'s class, in the output `D-073` leaves as the
/// deliverable. Counts rather than the screens themselves: the screens are in
/// the Layer 3 report, and a benchmark report is a scoreboard.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScreenSummary {
    pub screens: usize,
    /// Distinct approved drugs on those shortlists, by
    /// [`dr_core::compound::CompoundRef::identity_key`] — a drug reaching two
    /// of the entry's targets is one drug (`D-019`, `D-078`). That key is the
    /// rule for every "distinct drug" figure in this file.
    pub drugs_waiting: usize,
    /// Of those, the ones every blocking slot of which one of these screens
    /// would fill. The figure that says what running them buys.
    pub unblocked_by_a_screen: usize,
    /// Compounds considered for those targets that are not approved drugs, so
    /// are counted and not listed (invariant 7).
    pub not_approved: usize,
    /// Screens whose shortlist was never assembled. Not the same as a screen
    /// with nothing waiting on it (`D-023`); non-zero here means Layer 3 did
    /// not apply the gate, which is a defect and not a finding.
    pub shortlist_not_assembled: usize,
    /// Distinct approved pathway comparators on those screens, by the same
    /// key (`D-079`).
    ///
    /// A **separate** population from `drugs_waiting`, never added into it: a
    /// comparator acts on the disease gene's pathway and was never considered
    /// for the screen's target, so it has no blocking slots and cannot be
    /// "unblocked by a screen". Folding the two would move a published figure
    /// by counting drugs that are not waiting on anything.
    #[serde(default)]
    pub comparators: usize,
}

impl ScreenSummary {
    pub fn of(screens: &[dr_layer2::signature::ProposedScreen]) -> Self {
        use dr_core::screen::Shortlist;
        let mut out = Self {
            screens: screens.len(),
            ..Default::default()
        };
        let mut waiting: std::collections::BTreeSet<String> = Default::default();
        let mut unblocked: std::collections::BTreeSet<String> = Default::default();
        let mut comparators: std::collections::BTreeSet<String> = Default::default();
        for ps in screens {
            match &ps.shortlist {
                Shortlist::NotAssembled => out.shortlist_not_assembled += 1,
                Shortlist::Assembled(a) => {
                    out.not_approved += a.not_approved;
                    for e in &a.entries {
                        // One statement of what counts as the same drug,
                        // shared with the abstention tally (`D-078`): the
                        // accession where there is one, never a bare name.
                        let key = e.compound.identity_key();
                        if e.unblocked_by_this_screen {
                            unblocked.insert(key.clone());
                        }
                        waiting.insert(key);
                    }
                    for c in &a.comparators.entries {
                        comparators.insert(c.compound.identity_key());
                    }
                }
            }
        }
        out.drugs_waiting = waiting.len();
        out.unblocked_by_a_screen = unblocked.len();
        out.comparators = comparators.len();
        out
    }

    /// Sums two entries' counts. `drugs_waiting` and `unblocked_by_a_screen`
    /// are distinct **within** an entry by the key named on `drugs_waiting`,
    /// so a sum over entries counts a drug once per entry it waits in: a run
    /// total is a count of `(entry, drug)` pairs and not of distinct drugs
    /// (`D-019`). Say which wherever it is printed.
    pub fn add(&mut self, other: &Self) {
        self.screens += other.screens;
        self.drugs_waiting += other.drugs_waiting;
        self.unblocked_by_a_screen += other.unblocked_by_a_screen;
        self.not_approved += other.not_approved;
        self.shortlist_not_assembled += other.shortlist_not_assembled;
        self.comparators += other.comparators;
    }
}

/// Aggregate scores over the labeled set.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BenchmarkMetrics {
    pub entries_total: usize,
    pub entries_runnable: usize,
    /// Entries skipped for want of a curated variant. Reported, never scored.
    pub entries_not_run: usize,
    /// Entries where our own pipeline errored. Not a miss, not a hit, not hidden.
    pub entries_failed: usize,
    pub entries_abstained: usize,
    /// Abstentions split by where they stopped (`D-031`). These sum to
    /// `entries_abstained`.
    #[serde(default)]
    pub abstained_no_target: usize,
    #[serde(default)]
    pub abstained_no_compound: usize,
    #[serde(default)]
    pub abstained_all_withheld: usize,
    /// Of the above, those attributable to a gap in our own tables rather than
    /// to the evidence — today, a disease whose hazard keywords we cannot
    /// derive, so Slot 4 fails closed for every compound (`OQ-6`). An
    /// abstention rate is not a finding until this number is subtracted from
    /// it.
    #[serde(default)]
    pub abstained_on_our_gap: usize,

    /// Positives that were actually attempted.
    pub positives_scored: usize,
    /// Of those, the subset from confirmatory bases (on/off-label curation).
    pub confirmatory_positives_scored: usize,
    /// 1-based ranks at which positives were emitted. Length is the hit count.
    pub positive_ranks: Vec<usize>,
    pub positives_withheld: usize,
    pub positives_not_surfaced: usize,
    /// Positives that were never attempted, for coverage reporting.
    pub positives_not_run: usize,

    pub negatives_scored: usize,
    /// Negatives emitted as four-slot-complete candidates. These are the
    /// expensive errors: a clinician could act on one.
    pub false_positives: usize,
    /// Negatives correctly withheld or never surfaced.
    pub negatives_rejected: usize,
    pub negatives_not_run: usize,

    pub unlabeled_emissions: usize,
    pub differentiating_pairs: Vec<DifferentiatingPair>,
}

impl BenchmarkMetrics {
    /// Fraction of *runnable* entries that ended in an abstention (`D-010`).
    /// `None` when nothing was runnable.
    pub fn abstention_rate(&self) -> Option<f64> {
        if self.entries_runnable == 0 {
            return None;
        }
        Some(self.entries_abstained as f64 / self.entries_runnable as f64)
    }

    /// Fraction of attempted positives emitted at rank ≤ `k`.
    pub fn recall_at(&self, k: usize) -> Option<f64> {
        if self.positives_scored == 0 {
            return None;
        }
        let hits = self.positive_ranks.iter().filter(|r| **r <= k).count();
        Some(hits as f64 / self.positives_scored as f64)
    }

    /// Mean reciprocal rank over attempted positives. A positive that was
    /// withheld or never surfaced contributes 0, which is the honest treatment:
    /// it was attempted and not returned.
    pub fn mrr(&self) -> Option<f64> {
        if self.positives_scored == 0 {
            return None;
        }
        let sum: f64 = self.positive_ranks.iter().map(|r| 1.0 / (*r as f64)).sum();
        // `+ 0.0` normalizes the sign of zero. f64's `Sum` identity is `-0.0`,
        // so a run that surfaced no positive at all renders as "-0.000", which
        // reads like an arithmetic bug in a report whose whole job is to be
        // read literally. -0.0 + 0.0 == +0.0 exactly; no other value moves.
        Some(sum / self.positives_scored as f64 + 0.0)
    }

    /// Fraction of attempted negatives that were wrongly emitted.
    pub fn false_positive_rate(&self) -> Option<f64> {
        if self.negatives_scored == 0 {
            return None;
        }
        Some(self.false_positives as f64 / self.negatives_scored as f64)
    }

    /// Fraction of labeled pairs the harness could even attempt.
    pub fn coverage(&self) -> Option<f64> {
        let attempted = self.positives_scored + self.negatives_scored;
        let total = attempted + self.positives_not_run + self.negatives_not_run;
        if total == 0 {
            return None;
        }
        Some(attempted as f64 / total as f64)
    }
}

/// Aggregate a set of scored entries.
pub fn aggregate(entries: &[ScoredEntry], baseline_top_k: usize) -> BenchmarkMetrics {
    let mut m = BenchmarkMetrics {
        entries_total: entries.len(),
        ..Default::default()
    };

    for entry in entries {
        match &entry.status {
            EntryStatus::Ran { outcome } => {
                m.entries_runnable += 1;
                if let RunOutcome::Abstained { stage } = outcome {
                    m.entries_abstained += 1;
                    match stage {
                        AbstentionStage::NoTarget => m.abstained_no_target += 1,
                        AbstentionStage::NoCompound { .. } => m.abstained_no_compound += 1,
                        AbstentionStage::AllWithheld { .. } => m.abstained_all_withheld += 1,
                    }
                    if stage.is_our_gap() {
                        m.abstained_on_our_gap += 1;
                    }
                }
            }
            EntryStatus::NotAttempted { .. } => m.entries_not_run += 1,
            EntryStatus::Failed { .. } => m.entries_failed += 1,
        }
        m.unlabeled_emissions += entry.unlabeled_emissions.len();

        for pair in &entry.pairs {
            let positive = pair.verdict == LabelVerdict::Positive;
            if !pair.outcome.was_run() {
                if positive {
                    m.positives_not_run += 1;
                } else {
                    m.negatives_not_run += 1;
                }
                continue;
            }

            if positive {
                m.positives_scored += 1;
                if pair.basis.is_confirmatory() {
                    m.confirmatory_positives_scored += 1;
                }
                match &pair.outcome {
                    PairOutcome::Emitted { rank } => {
                        m.positive_ranks.push(*rank);
                        let buried_by_all = !pair.baselines.is_empty()
                            && pair
                                .baselines
                                .iter()
                                .all(|b| b.is_poorly_ranked(baseline_top_k));
                        if buried_by_all {
                            m.differentiating_pairs.push(DifferentiatingPair {
                                entry_id: entry.entry_id.clone(),
                                disease_name: entry.disease_name.clone(),
                                drug_name: pair.drug_name.clone(),
                                our_rank: *rank,
                                baselines: pair.baselines.clone(),
                            });
                        }
                    }
                    PairOutcome::Withheld { .. } => m.positives_withheld += 1,
                    PairOutcome::NotSurfaced => m.positives_not_surfaced += 1,
                    PairOutcome::NotRun { .. } => unreachable!("filtered above"),
                }
            } else {
                m.negatives_scored += 1;
                match &pair.outcome {
                    PairOutcome::Emitted { .. } => m.false_positives += 1,
                    PairOutcome::Withheld { .. } | PairOutcome::NotSurfaced => {
                        m.negatives_rejected += 1
                    }
                    PairOutcome::NotRun { .. } => unreachable!("filtered above"),
                }
            }
        }
    }

    m.positive_ranks.sort_unstable();
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::SlotState;

    fn pair(drug: &str, basis: LabelBasis, outcome: PairOutcome) -> ScoredPair {
        ScoredPair {
            drug_name: drug.into(),
            verdict: basis.verdict(),
            basis,
            outcome,
            baselines: vec![],
        }
    }

    fn rank(arm: &str, rank: usize) -> BaselineRank {
        BaselineRank {
            arm: arm.into(),
            rank,
            of_total: Some(7957),
            percentile: None,
        }
    }

    /// `Some(abstained)` means the pipeline ran; `None` means no curated variant.
    fn entry(id: &str, abstained: Option<bool>, pairs: Vec<ScoredPair>) -> ScoredEntry {
        let status = match abstained {
            Some(true) => EntryStatus::Ran {
                outcome: RunOutcome::Abstained {
                    stage: AbstentionStage::NoTarget,
                },
            },
            Some(false) => EntryStatus::Ran {
                outcome: RunOutcome::Emitted { count: 1 },
            },
            None => EntryStatus::NotAttempted {
                reason: "no curated variant".into(),
            },
        };
        ScoredEntry {
            entry_id: id.into(),
            disease_name: format!("disease for {id}"),
            causal_gene_symbol: "GENE1".into(),
            status,
            pairs,
            unlabeled_emissions: vec![],
            screens: ScreenSummary::default(),
        }
    }

    #[test]
    fn a_screen_summary_counts_one_drug_once_and_an_unassembled_shortlist_apart() {
        use dr_core::compound::{
            ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus,
        };
        use dr_core::{Direction, GeneClass, Slot};
        use dr_layer2::signature::ProposedScreen;

        let approved = |name: &str| {
            CompoundRef::new(
                name,
                RegulatoryStatus::Approved {
                    pathway: ApprovalPathway::NewDrug,
                    application_number: "NDA021083".into(),
                    accession: CompoundAccession::unii("W36ZG6FT64").unwrap(),
                },
            )
        };
        let screen = |target: &str, id: u32, considered: Vec<(CompoundRef, Vec<Slot>)>| {
            let mut ps = ProposedScreen::new(
                dr_core::gene::GeneRef::new(dr_core::ids::Accession::NcbiGene(id), target),
                Direction::Up,
                GeneClass::MetabolicEnzyme,
                &["Muscle_Skeletal".into()],
                "confirm".into(),
            );
            ps.assemble_shortlist(considered, []);
            ps
        };

        // The same drug reaches both of the entry's targets. One drug.
        let a = screen(
            "ADSS2",
            159,
            vec![
                (approved("Sirolimus"), vec![Slot::CompoundToTarget]),
                (CompoundRef::unresolved("BRD-K18135438"), vec![]),
            ],
        );
        let b = screen(
            "ADSS1",
            122622,
            vec![(approved("sirolimus"), vec![Slot::SafetyDirection])],
        );
        let s = ScreenSummary::of(&[a, b]);
        assert_eq!(s.screens, 2);
        assert_eq!(s.drugs_waiting, 1, "one drug, two shortlists");
        // Blocked by safety on the second target, so a screen does not unblock
        // it there; it does on the first, and one of them is enough.
        assert_eq!(s.unblocked_by_a_screen, 1);
        assert_eq!(s.not_approved, 1);
        assert_eq!(s.shortlist_not_assembled, 0);

        // An unassembled shortlist is counted apart from a screen with nothing
        // waiting on it (`D-023`).
        let bare = ProposedScreen::new(
            dr_core::gene::GeneRef::new(dr_core::ids::Accession::NcbiGene(159), "ADSS2"),
            Direction::Up,
            GeneClass::MetabolicEnzyme,
            &["Muscle_Skeletal".into()],
            "confirm".into(),
        );
        let s = ScreenSummary::of(&[bare]);
        assert_eq!(s.shortlist_not_assembled, 1);
        assert_eq!((s.drugs_waiting, s.not_approved), (0, 0));
    }

    #[test]
    fn a_pair_that_was_never_run_is_not_counted_as_a_miss() {
        let entries = vec![
            entry(
                "BM-001",
                Some(false),
                vec![pair(
                    "Metformin",
                    LabelBasis::MatrixOffLabel,
                    PairOutcome::Emitted { rank: 1 },
                )],
            ),
            entry(
                "BM-002",
                None,
                vec![pair(
                    "Riluzole",
                    LabelBasis::MatrixOnLabel,
                    PairOutcome::NotRun {
                        reason: "no curated variant".into(),
                    },
                )],
            ),
        ];
        let m = aggregate(&entries, 100);

        // One positive attempted and recovered: recall is 1.0, not 0.5.
        assert_eq!(m.positives_scored, 1);
        assert_eq!(m.positives_not_run, 1);
        assert_eq!(m.recall_at(1), Some(1.0));
        // And coverage says plainly that half the labeled pairs were skipped.
        assert_eq!(m.coverage(), Some(0.5));
        assert_eq!(m.entries_runnable, 1);
        assert_eq!(m.entries_not_run, 1);
    }

    #[test]
    fn rates_over_an_empty_denominator_are_none_not_zero() {
        let m = aggregate(&[], 100);
        assert_eq!(m.abstention_rate(), None);
        assert_eq!(m.recall_at(10), None);
        assert_eq!(m.mrr(), None);
        assert_eq!(m.false_positive_rate(), None);
        assert_eq!(m.coverage(), None);
    }

    #[test]
    fn a_withheld_negative_counts_as_a_correct_rejection() {
        let entries = vec![entry(
            "BM-003",
            Some(false),
            vec![
                pair(
                    "Clozapine",
                    LabelBasis::MatrixKnownNegative,
                    PairOutcome::Withheld {
                        // Clozapine's Slot 4 is *filled and failed*, not
                        // empty: its label carries the seizure warning, which
                        // is why it is withheld. The fixture said "unfilled"
                        // before `D-037`, which was the same collapse the
                        // report made.
                        slots: SlotReport {
                            target_justification: SlotState::Filled,
                            compound_to_target: SlotState::Filled,
                            tissue_context: SlotState::Filled,
                            safety_direction: SlotState::FilledButFailed {
                                failure: dr_core::SlotFailure::DirectionCheckNotPassed,
                            },
                        },
                        rationale: "FDA Boxed Warning for dose-related seizures".into(),
                    },
                ),
                pair(
                    "Penicillamine",
                    LabelBasis::MatrixKnownNegative,
                    PairOutcome::NotSurfaced,
                ),
                pair(
                    "SomeHarmfulDrug",
                    LabelBasis::MatrixKnownNegative,
                    PairOutcome::Emitted { rank: 2 },
                ),
            ],
        )];
        let m = aggregate(&entries, 100);
        assert_eq!(m.negatives_scored, 3);
        assert_eq!(m.negatives_rejected, 2);
        assert_eq!(m.false_positives, 1);
        assert_eq!(m.false_positive_rate(), Some(1.0 / 3.0));
    }

    #[test]
    fn abstention_rate_is_over_runnable_entries_only() {
        let entries = vec![
            entry(
                "BM-001",
                Some(true),
                vec![pair(
                    "A",
                    LabelBasis::MatrixOnLabel,
                    PairOutcome::NotSurfaced,
                )],
            ),
            entry(
                "BM-002",
                Some(false),
                vec![pair(
                    "B",
                    LabelBasis::MatrixOnLabel,
                    PairOutcome::Emitted { rank: 3 },
                )],
            ),
            entry(
                "BM-003",
                None,
                vec![pair(
                    "C",
                    LabelBasis::MatrixOnLabel,
                    PairOutcome::NotRun {
                        reason: "no variant".into(),
                    },
                )],
            ),
        ];
        let m = aggregate(&entries, 100);
        // 1 abstention out of 2 runnable; the un-runnable entry is not in the denominator.
        assert_eq!(m.abstention_rate(), Some(0.5));
    }

    #[test]
    fn mrr_and_recall_treat_an_attempted_miss_as_zero() {
        let entries = vec![entry(
            "BM-004",
            Some(false),
            vec![
                pair(
                    "Hit",
                    LabelBasis::MatrixOnLabel,
                    PairOutcome::Emitted { rank: 2 },
                ),
                pair("Miss", LabelBasis::MatrixOnLabel, PairOutcome::NotSurfaced),
            ],
        )];
        let m = aggregate(&entries, 100);
        assert_eq!(m.positives_scored, 2);
        assert_eq!(m.recall_at(1), Some(0.0));
        assert_eq!(m.recall_at(2), Some(0.5));
        assert_eq!(m.mrr(), Some(0.25)); // (1/2 + 0) / 2
        assert_eq!(m.positives_not_surfaced, 1);
    }

    #[test]
    fn an_mrr_of_zero_is_positive_zero() {
        // A fully abstaining run surfaces no positive, so the reciprocal-rank
        // sum is empty. f64's Sum identity is -0.0, which formats as "-0.000"
        // and reads like a bug in the report. It must print as 0.000.
        let entries = vec![entry(
            "BM-005",
            Some(true),
            vec![pair(
                "Missed",
                LabelBasis::MatrixOnLabel,
                PairOutcome::NotSurfaced,
            )],
        )];
        let m = aggregate(&entries, 100);
        let mrr = m.mrr().expect("one attempted positive");
        assert_eq!(mrr, 0.0);
        assert!(
            mrr.is_sign_positive(),
            "MRR rendered as a negative zero: {mrr:.3}"
        );
    }

    #[test]
    fn a_positive_we_emit_that_the_baseline_buries_is_the_headline_result() {
        let mut p = pair(
            "Allopurinol",
            LabelBasis::UncontrolledOpenLabelCohort,
            PairOutcome::Emitted { rank: 1 },
        );
        p.baselines = vec![rank("txgnn:indication", 7077), rank("matrix", 5903)];
        let entries = vec![entry("BM-001", Some(false), vec![p])];

        let m = aggregate(&entries, 100);
        assert_eq!(m.differentiating_pairs.len(), 1);
        let d = &m.differentiating_pairs[0];
        assert_eq!(d.drug_name, "Allopurinol");
        assert_eq!(d.our_rank, 1);
        assert_eq!(d.baselines.len(), 2);

        // A positive the baseline also ranks well is not differentiating.
        let mut q = pair(
            "Ganaxolone",
            LabelBasis::MatrixOnLabel,
            PairOutcome::Emitted { rank: 1 },
        );
        q.baselines = vec![rank("txgnn:indication", 3)];
        let m = aggregate(&[entry("BM-005", Some(false), vec![q])], 100);
        assert!(m.differentiating_pairs.is_empty());
    }

    #[test]
    fn a_pipeline_failure_is_counted_separately_from_a_coverage_gap() {
        let mut failed = entry(
            "BM-006",
            Some(false),
            vec![pair(
                "Metformin",
                LabelBasis::MatrixOffLabel,
                PairOutcome::NotRun {
                    reason: "Layer 2 error: SigCom LINCS 504".into(),
                },
            )],
        );
        failed.status = EntryStatus::Failed {
            error: "Layer 2 error: SigCom LINCS 504".into(),
        };
        let m = aggregate(&[failed], 100);
        assert_eq!(m.entries_failed, 1);
        assert_eq!(m.entries_not_run, 0);
        assert_eq!(m.entries_runnable, 0);
        // The pair is excluded from scoring, so recall is undefined, not zero.
        assert_eq!(m.recall_at(10), None);
        assert_eq!(m.abstention_rate(), None);
    }

    #[test]
    fn an_uncovered_pair_is_not_a_differentiating_result() {
        // No baseline scored this pair. "The baseline never saw it" must not be
        // reported as "the baseline got it wrong".
        let p = pair(
            "Allopurinol",
            LabelBasis::UncontrolledOpenLabelCohort,
            PairOutcome::Emitted { rank: 1 },
        );
        assert!(p.baselines.is_empty());
        let m = aggregate(&[entry("BM-001", Some(false), vec![p])], 100);
        assert_eq!(m.positive_ranks.len(), 1);
        assert!(m.differentiating_pairs.is_empty());
    }

    #[test]
    fn one_favourable_arm_is_enough_to_disqualify_a_differentiating_claim() {
        // MATRIX buries it but TxGNN ranks it 12th: not a clean win, so it is
        // not counted. Requiring all covering arms to agree prevents
        // cherry-picking the worst baseline.
        let mut p = pair(
            "Metformin",
            LabelBasis::MatrixOffLabel,
            PairOutcome::Emitted { rank: 1 },
        );
        p.baselines = vec![rank("matrix", 5812), rank("txgnn:indication", 12)];
        let m = aggregate(&[entry("BM-002", Some(false), vec![p])], 100);
        assert!(m.differentiating_pairs.is_empty());
    }
}
