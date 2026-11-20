//! The benchmark harness (`ARCHITECTURE.md` §7, `D-004`).
//!
//! A system that never declines cannot be scored, and a system scored only on
//! the two cases it was built around cannot be trusted. This crate turns the
//! pipeline's output on a labeled set into numbers, and keeps three things
//! separate that are easy to blur:
//!
//! - what we **recovered** (emitted as four-slot-complete),
//! - what we **withheld** and why (the contract working as designed),
//! - what we **never attempted** (a coverage gap in the labeled set, not a miss).
//!
//! Scoring is deterministic and offline: [`score_all`] takes reports that were
//! already produced and computes metrics, so a refactor's effect on the numbers
//! is reproducible without touching the network. The reports themselves come
//! from `dr layer3`, which `dr bench run --live` drives per entry; nothing in
//! this crate fetches.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod baseline;
pub mod extract_gold;
pub mod figure_gold;
pub mod labels;
pub mod metrics;
pub mod rank_support;

use baseline::{BaselineRank, MatrixArm, TxgnnArm};
use chrono::{DateTime, Utc};
use dr_layer3::Layer3Report;
use labels::{BenchmarkEntry, LabeledSet};
use metrics::{
    AbstentionStage, BenchmarkMetrics, DrugCounts, EntryStatus, PairOutcome, RunOutcome,
    ScoredEntry, ScoredPair, ScreenSummary, SlotTally, aggregate,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Default cutoff for "the baseline ranked this poorly".
///
/// 100 of ~7,957 drugs is the top ~1.3%. The two measured anchors sit at
/// #7,077 and #7,408, so the result does not hinge on this number — but it is
/// explicit and reported rather than buried in a comparison.
pub const DEFAULT_BASELINE_TOP_K: usize = 100;

/// The baseline arms available for comparison.
#[derive(Debug, Default)]
pub struct Baselines {
    matrix: Option<MatrixArm>,
    /// TxGNN prediction files are per disease node, so arms are keyed by entry.
    txgnn: BTreeMap<String, Vec<TxgnnArm>>,
}

impl Baselines {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_matrix(mut self, matrix: MatrixArm) -> Self {
        self.matrix = Some(matrix);
        self
    }

    pub fn with_txgnn(mut self, entry_id: impl Into<String>, arm: TxgnnArm) -> Self {
        self.txgnn.entry(entry_id.into()).or_default().push(arm);
        self
    }

    pub fn matrix(&self) -> Option<&MatrixArm> {
        self.matrix.as_ref()
    }

    /// Load every arm the labeled set points at.
    ///
    /// `matrix_extract` is optional: without it the MATRIX arm is simply
    /// absent from the report, which is reported as absent rather than as an
    /// unfavourable comparison.
    pub fn load_for(
        set: &LabeledSet,
        repo_root: impl AsRef<std::path::Path>,
        matrix_extract: Option<&std::path::Path>,
    ) -> Result<Self, baseline::BaselineError> {
        let root = repo_root.as_ref();
        let mut baselines = Self::new();
        if let Some(path) = matrix_extract {
            baselines.matrix = Some(MatrixArm::load(path)?);
        }
        for entry in &set.entries {
            for file in &entry.txgnn_files {
                let arm = TxgnnArm::load(root.join(&file.path), file.arm.clone())?;
                baselines = baselines.with_txgnn(entry.entry_id.clone(), arm);
            }
        }
        Ok(baselines)
    }

    /// Every arm that scored this pair. An arm that does not cover it is
    /// simply absent; no default rank is invented (see [`baseline`]).
    pub fn ranks_for(&self, entry: &BenchmarkEntry, drug_name: &str) -> Vec<BaselineRank> {
        let mut out = Vec::new();
        if let Some(matrix) = &self.matrix
            && let Some(r) = matrix.lookup(&entry.disease.mondo_id, drug_name)
        {
            out.push(r);
        }
        if let Some(arms) = self.txgnn.get(&entry.entry_id) {
            for arm in arms {
                if let Some(r) = arm.lookup(drug_name) {
                    out.push(r);
                }
            }
        }
        out
    }
}

/// What the harness has for one entry.
#[derive(Debug)]
pub enum EntryRun<'a> {
    /// The pipeline ran and produced a Layer 3 report.
    Ran(&'a Layer3Report),
    /// Not attempted — no curated variant, so Layer 1's gate is unevaluable.
    NotAttempted { reason: String },
    /// Attempted and errored.
    Failed { error: String },
}

/// Work out where an abstaining run stopped (`D-031`).
///
/// Reads only the Layer 3 report, which now carries the Layer 1 target count
/// for exactly this purpose. The ordering matters: a run with no target cannot
/// have withheld anything, and a run that withheld candidates necessarily had
/// both targets and compounds, so the earliest applicable stage is the true
/// one.
pub fn classify_abstention(report: &dr_layer3::Layer3Report) -> AbstentionStage {
    if report.layer1_targets == 0 {
        return AbstentionStage::NoTarget;
    }
    if report.withheld_candidates.is_empty() {
        return AbstentionStage::NoCompound {
            targets_examined: report.targets_examined,
        };
    }

    // Two populations, deliberately (`D-037`). The slot tally over everything
    // considered answers "what did the gates do"; the tally over approved
    // drugs only answers "what evidence is missing", and they are different
    // questions because a compound that is not a drug was never eligible. On
    // BM-M011 43 of 59 considered candidates were not approved drugs, so the
    // undifferentiated tally is mostly a tally over things we would not emit
    // whatever the evidence said.
    let eligible: Vec<&dr_layer3::WithheldCandidate> = report
        .withheld_candidates
        .iter()
        // The eligible population is whatever invariant 7 would let us
        // emit, which since `D-056` includes a non-US approval. Using
        // `is_approved()` here would count an emittable candidate as
        // never-eligible and understate what evidence is missing.
        .filter(|w| w.compound_ref.is_emittable())
        .collect();

    // Records and drugs are different counts, and `OQ-36` was opened because
    // the report carried only the first (`D-078`). Keyed by accession where
    // there is one, so one drug reached through two engines or two pathway
    // nodes counts once (invariant 7). One pass, because the eligible
    // population is a subset and deriving its keys twice is work for nothing.
    let mut considered_drugs: BTreeSet<String> = BTreeSet::new();
    let mut eligible_drugs: BTreeSet<String> = BTreeSet::new();
    for w in &report.withheld_candidates {
        let key = w.compound_ref.identity_key();
        if w.compound_ref.is_emittable() {
            eligible_drugs.insert(key.clone());
        }
        considered_drugs.insert(key);
    }

    AbstentionStage::AllWithheld {
        considered: report.withheld_candidates.len(),
        eligible: eligible.len(),
        drugs: DrugCounts::Counted {
            considered: considered_drugs.len(),
            eligible: eligible_drugs.len(),
        },
        // Boxed because these two are most of this variant's size and a
        // `Box` serializes exactly as the value does, so the report's shape
        // is unchanged and the size lint has nothing to complain about.
        slots: Box::new(SlotTally::of(
            report.withheld_candidates.iter().map(|w| &w.slots),
        )),
        eligible_slots: Box::new(SlotTally::of(eligible.iter().map(|w| &w.slots))),
        hazard_keywords_missing: report.hazard_keywords.is_empty(),
    }
}

/// Score one entry against its labels.
pub fn score_entry(
    entry: &BenchmarkEntry,
    run: &EntryRun<'_>,
    baselines: &Baselines,
) -> ScoredEntry {
    let (status, emitted, withheld) = match run {
        EntryRun::Ran(report) => {
            // Rank is position in the emitted list, which Layer 3 already
            // ordered. 1-based so it reads like a leaderboard.
            let emitted: BTreeMap<String, usize> = report
                .emitted_candidates
                .iter()
                .enumerate()
                .map(|(i, c)| (normalize(c.candidate.compound().name()), i + 1))
                .collect();
            let withheld: BTreeMap<String, &dr_layer3::WithheldCandidate> = report
                .withheld_candidates
                .iter()
                .map(|w| (normalize(&w.compound), w))
                .collect();
            let status = EntryStatus::Ran {
                outcome: if report.emitted_candidates.is_empty() {
                    RunOutcome::Abstained {
                        stage: classify_abstention(report),
                    }
                } else {
                    RunOutcome::Emitted {
                        count: report.emitted_candidates.len(),
                    }
                },
            };
            (status, emitted, withheld)
        }
        EntryRun::NotAttempted { reason } => (
            EntryStatus::NotAttempted {
                reason: reason.clone(),
            },
            BTreeMap::new(),
            BTreeMap::new(),
        ),
        EntryRun::Failed { error } => (
            EntryStatus::Failed {
                error: error.clone(),
            },
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    };

    let not_run_reason = match &status {
        EntryStatus::Ran { .. } => None,
        EntryStatus::NotAttempted { reason } => Some(reason.clone()),
        EntryStatus::Failed { error } => Some(error.clone()),
    };

    let pairs = entry
        .labels
        .iter()
        .map(|label| {
            let key = normalize(&label.drug_name);
            let outcome = match &not_run_reason {
                Some(reason) => PairOutcome::NotRun {
                    reason: reason.clone(),
                },
                None => match emitted.get(&key) {
                    Some(rank) => PairOutcome::Emitted { rank: *rank },
                    None => match withheld.get(&key) {
                        Some(w) => PairOutcome::Withheld {
                            slots: w.slots,
                            rationale: w.rationale.clone(),
                        },
                        None => PairOutcome::NotSurfaced,
                    },
                },
            };
            ScoredPair {
                drug_name: label.drug_name.clone(),
                basis: label.basis.clone(),
                verdict: label.verdict(),
                outcome,
                baselines: baselines.ranks_for(entry, &label.drug_name),
            }
        })
        .collect();

    // Emissions with no label in this set. Not scored; counted, because the
    // number of unlabeled things a case emits is itself a behaviour worth
    // watching.
    let labeled: std::collections::BTreeSet<String> = entry
        .labels
        .iter()
        .map(|l| normalize(&l.drug_name))
        .collect();
    let mut unlabeled_emissions: Vec<String> = match run {
        EntryRun::Ran(report) => report
            .emitted_candidates
            .iter()
            // `.name()`, not the `Display` impl: `Display` appends the
            // accession (`ALLOPURINOL [UNII:63CZ7GJN5I]`), which matches no
            // label and would count a recovered positive as unlabeled too.
            .map(|c| c.candidate.compound().name().to_string())
            .filter(|c| !labeled.contains(&normalize(c)))
            .collect(),
        _ => vec![],
    };
    unlabeled_emissions.sort();

    let screens = match run {
        EntryRun::Ran(report) => ScreenSummary::of(&report.proposed_screens),
        _ => ScreenSummary::default(),
    };

    ScoredEntry {
        entry_id: entry.entry_id.clone(),
        disease_name: entry.disease.name.clone(),
        causal_gene_symbol: entry.causal_gene_symbol.clone(),
        status,
        pairs,
        unlabeled_emissions,
        screens,
    }
}

/// A full benchmark run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkReport {
    /// Provenance of the labeled set, carried into the report header.
    pub labeled_set: String,
    pub generated: DateTime<Utc>,
    /// The cutoff used for "the baseline ranked this poorly".
    pub baseline_top_k: usize,
    /// Which baseline arms were actually loaded. An empty list means every
    /// baseline comparison in this report is absent, not unfavourable.
    pub baseline_arms: Vec<String>,
    pub entries: Vec<ScoredEntry>,
    pub metrics: BenchmarkMetrics,
}

/// Score a whole labeled set from reports already in hand.
///
/// `runs` is keyed by `entry_id`. An entry with no run is scored as
/// `NotAttempted`, with the reason taken from its
/// [`labels::CaseAvailability`] when it has one.
pub fn score_all(
    set: &LabeledSet,
    runs: &BTreeMap<String, EntryRun<'_>>,
    baselines: &Baselines,
    baseline_top_k: usize,
) -> BenchmarkReport {
    let mut arms: Vec<String> = Vec::new();
    if let Some(m) = baselines.matrix()
        && !m.is_empty()
    {
        arms.push("matrix".to_string());
    }
    for list in baselines.txgnn.values() {
        for arm in list {
            if !arms.iter().any(|a| a == arm.arm()) {
                arms.push(arm.arm().to_string());
            }
        }
    }

    let entries: Vec<ScoredEntry> = set
        .entries
        .iter()
        .map(|entry| {
            let fallback = EntryRun::NotAttempted {
                reason: match &entry.case {
                    labels::CaseAvailability::Unavailable { reason } => reason.clone(),
                    labels::CaseAvailability::Runnable { case_path } => format!(
                        "runnable case {} was not executed in this run",
                        case_path.display()
                    ),
                },
            };
            let run = runs.get(&entry.entry_id).unwrap_or(&fallback);
            score_entry(entry, run, baselines)
        })
        .collect();

    let metrics = aggregate(&entries, baseline_top_k);
    BenchmarkReport {
        labeled_set: set.description.clone(),
        generated: Utc::now(),
        baseline_top_k,
        baseline_arms: arms,
        entries,
        metrics,
    }
}

fn normalize(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use dr_core::provenance::{DbSource, Provenance};
    use labels::{BenchmarkEntry, CaseAvailability, DiseaseRef, LabelBasis, LabeledSet, PairLabel};
    use std::path::PathBuf;

    fn prov() -> Provenance {
        Provenance::database(
            DbSource::MatrixEveryCure,
            "everycure/indications-list",
            Utc.with_ymd_and_hms(2026, 10, 22, 0, 0, 0).unwrap(),
        )
    }

    fn label(drug: &str, basis: LabelBasis) -> PairLabel {
        PairLabel {
            drug_name: drug.into(),
            drugbank_id: None,
            basis,
            provenance: prov(),
            untunable_effect: None,
        }
    }

    fn entry(id: &str, case: CaseAvailability, labels: Vec<PairLabel>) -> BenchmarkEntry {
        BenchmarkEntry {
            entry_id: id.into(),
            disease: DiseaseRef {
                mondo_id: "MONDO:0014877".into(),
                name: "ADSS1 myopathy".into(),
                orphanet_id: None,
            },
            causal_gene_symbol: "ADSS1".into(),
            case,
            labels,
            txgnn_files: vec![],
            unscorable_reason: None,
            notes: None,
            paralog_answer: None,
        }
    }

    #[test]
    fn an_entry_with_no_curated_variant_scores_as_not_attempted_with_its_reason() {
        let set = LabeledSet {
            description: "test".into(),
            entries: vec![entry(
                "BM-010",
                CaseAvailability::Unavailable {
                    reason: "MATRIX is disease-level; no curated variant".into(),
                },
                vec![label("Metformin", LabelBasis::MatrixOffLabel)],
            )],
        };
        let report = score_all(&set, &BTreeMap::new(), &Baselines::new(), 100);

        assert_eq!(report.metrics.entries_not_run, 1);
        assert_eq!(report.metrics.positives_scored, 0);
        // Recall over nothing attempted is undefined, not zero.
        assert_eq!(report.metrics.recall_at(1), None);
        assert!(matches!(
            report.entries[0].status,
            EntryStatus::NotAttempted { .. }
        ));
        match &report.entries[0].pairs[0].outcome {
            PairOutcome::NotRun { reason } => assert!(reason.contains("disease-level")),
            other => panic!("expected NotRun, got {other:?}"),
        }
    }

    #[test]
    fn a_runnable_entry_that_was_not_executed_says_so_rather_than_counting_as_a_miss() {
        let set = LabeledSet {
            description: "test".into(),
            entries: vec![entry(
                "BM-001",
                CaseAvailability::Runnable {
                    case_path: PathBuf::from("cases/adss1.yaml"),
                },
                vec![label("Metformin", LabelBasis::MatrixOffLabel)],
            )],
        };
        let report = score_all(&set, &BTreeMap::new(), &Baselines::new(), 100);
        assert_eq!(report.metrics.entries_not_run, 1);
        assert_eq!(report.metrics.positives_not_run, 1);
        match &report.entries[0].pairs[0].outcome {
            PairOutcome::NotRun { reason } => assert!(reason.contains("was not executed")),
            other => panic!("expected NotRun, got {other:?}"),
        }
    }

    #[test]
    fn baseline_arms_are_listed_so_an_absent_comparison_is_visible() {
        let set = LabeledSet {
            description: "test".into(),
            entries: vec![entry(
                "BM-001",
                CaseAvailability::Unavailable {
                    reason: "none".into(),
                },
                vec![label("Metformin", LabelBasis::MatrixOffLabel)],
            )],
        };
        // No arms loaded: the report says so explicitly.
        let report = score_all(&set, &BTreeMap::new(), &Baselines::new(), 100);
        assert!(report.baseline_arms.is_empty());
        assert!(report.entries[0].pairs[0].baselines.is_empty());

        // An empty MATRIX extract is not an arm either.
        let empty = MatrixArm::parse("", "t.csv").unwrap();
        let report = score_all(
            &set,
            &BTreeMap::new(),
            &Baselines::new().with_matrix(empty),
            100,
        );
        assert!(report.baseline_arms.is_empty());
    }

    #[test]
    fn matrix_ranks_are_attached_to_the_pairs_they_cover() {
        // Real values measured from everycure/matrix-scores on 2026-10-22.
        let extract = "\
mondo_id,drug_name,rank_drug,drugs_scored
MONDO:0014877,Metformin,857,1748
";
        let set = LabeledSet {
            description: "test".into(),
            entries: vec![entry(
                "BM-001",
                CaseAvailability::Unavailable {
                    reason: "none".into(),
                },
                vec![
                    label("Metformin", LabelBasis::MatrixOffLabel),
                    label("Allopurinol", LabelBasis::MatrixOffLabel),
                ],
            )],
        };
        let baselines = Baselines::new().with_matrix(MatrixArm::parse(extract, "t.csv").unwrap());
        let report = score_all(&set, &BTreeMap::new(), &baselines, 100);

        assert_eq!(report.baseline_arms, vec!["matrix".to_string()]);
        assert_eq!(report.entries[0].pairs[0].baselines[0].rank, 857);
        // Not covered by the extract: empty, not a fabricated worst rank.
        assert!(report.entries[0].pairs[1].baselines.is_empty());
    }
}
