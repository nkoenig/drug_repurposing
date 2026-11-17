//! The labeled set (`ARCHITECTURE.md` §7).
//!
//! Three things here are load-bearing, and all three exist because of a
//! specific way this project could lie to itself:
//!
//! 1. **An effect size from an uncontrolled cohort cannot be read back as a
//!    number.** [`UntunableEffect`] records the n=9 allopurinol pilot's
//!    −63.2% median for audit and has no accessor returning `f64`. A ranker
//!    cannot be tuned against a value it cannot obtain. See the clinical-anchor
//!    rule in `CLAUDE.md`.
//! 2. **A disease without a curated variant is not runnable.** Layer 1 gates on
//!    molecular consequence, which MATRIX does not carry. [`CaseAvailability`]
//!    makes "we have no variant for this disease" an explicit state that is
//!    counted and reported, so nobody defaults a `consequence` to make a
//!    denominator look better.
//! 3. **Positives and negatives carry their basis and their provenance.** A
//!    label is a claim like any other; it travels with where it came from and
//!    when it was queried (invariant 4).
//!
//! # Why there is no ORDON negative basis
//!
//! `ARCHITECTURE.md` §7 and `D-004` name ORDON as the negative set. Its counts
//! are right (793 diseases, 5,000 maximally-distant pairs from ORDO) but its
//! shape is not what those documents assume. Downloaded and checked on
//! 2026-10-22 (Zenodo record 20694608, `ORDON_df.csv`, md5
//! `e3370694421bb5dd2c2dea218bc662c7`), the columns are:
//!
//! ```text
//! d1_disease_id,d1_disease_label,d2_disease_id,d2_disease_label,unique_key
//! ```
//!
//! There is **no drug axis** — it is a disease×disease network for a
//! disease-association proxy task, keyed on `ORPHA_` codes, and it cannot
//! label a drug×disease pair at all. Negatives come from MATRIX's own
//! `is_known_negative` instead (`D-018`), which is drug×disease and shares the
//! positives' identifier space. Do not add an ORDON variant back without
//! reading that file first.

use dr_core::provenance::Provenance;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A disease as the labeled set identifies it.
///
/// MONDO is the join key: Every Cure's indications list is MONDO-coded, and the
/// disease list carries the Orphanet cross-references §7 filters on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiseaseRef {
    /// e.g. `MONDO:0014877`.
    pub mondo_id: String,
    pub name: String,
    /// Orphanet code from the MATRIX disease list's `crossreferences`, when present.
    #[serde(default)]
    pub orphanet_id: Option<String>,
}

/// An effect size recorded for the audit trail and structurally barred from
/// being read back as a number.
///
/// The n=9 allopurinol pilot is a positive *label*. Its −63.2% median 28-day
/// major motor seizure frequency is not a calibrated effect size: uncontrolled,
/// open-label, off-label, caregiver-reported diaries, 8 evaluable patients. If a
/// ranker could read it as `f64` someone would eventually fit to it, and the
/// Phase IIb is likely to regress toward a smaller number.
///
/// So: there is no `value()`, no `as_f64()`, no `Deref`. The magnitude survives
/// as prose for a human reading the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UntunableEffect {
    reported: String,
    design: String,
    evaluable_n: u32,
}

impl UntunableEffect {
    pub fn new(reported: impl Into<String>, design: impl Into<String>, evaluable_n: u32) -> Self {
        Self {
            reported: reported.into(),
            design: design.into(),
            evaluable_n,
        }
    }

    /// The reported change, as prose: `"-63.2% median 28-day major motor seizure frequency"`.
    pub fn reported(&self) -> &str {
        &self.reported
    }

    /// Why the number is not a target: `"uncontrolled, open-label, caregiver-reported diaries"`.
    pub fn design(&self) -> &str {
        &self.design
    }

    /// Cohort size is a study fact, not an effect size, so it is readable.
    pub fn evaluable_n(&self) -> u32 {
        self.evaluable_n
    }
}

/// Which way a labeled pair points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelVerdict {
    /// This drug is believed to help this disease.
    Positive,
    /// This drug is believed not to help this disease.
    Negative,
}

/// What makes a pair a positive or a negative.
///
/// Kept separate from [`LabelVerdict`] because the strength of a positive
/// varies enormously — an on-label approval and an n=9 open-label cohort are
/// both `Positive` and should never be weighted alike.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "basis", rename_all = "snake_case")]
pub enum LabelBasis {
    /// Every Cure MATRIX curated indication, on-label (regulatory approval).
    MatrixOnLabel,
    /// Every Cure MATRIX curated indication, off-label but curated as real.
    MatrixOffLabel,
    /// Every Cure MATRIX explicit `is_known_negative`. 38,408 such pairs ship
    /// in `everycure/matrix-scores`, in the same identifier space as the
    /// positives — which is why there is no ORDON variant here. See the module
    /// docs and `D-018`.
    MatrixKnownNegative,
    /// A registered trial with a reported outcome.
    RegisteredTrial { registry_id: String },
    /// An uncontrolled open-label cohort. Positive label, effect size unusable.
    UncontrolledOpenLabelCohort,
}

impl LabelBasis {
    /// The verdict this basis implies. Basis determines direction; a caller
    /// cannot set a `Negative` verdict on an on-label approval.
    pub fn verdict(&self) -> LabelVerdict {
        match self {
            Self::MatrixOnLabel
            | Self::MatrixOffLabel
            | Self::RegisteredTrial { .. }
            | Self::UncontrolledOpenLabelCohort => LabelVerdict::Positive,
            Self::MatrixKnownNegative => LabelVerdict::Negative,
        }
    }

    /// Whether a scored metric may treat this as a confirmed indication.
    ///
    /// The open-label cohort is a positive worth recovering but is not
    /// confirmatory, so headline precision/recall report it separately.
    pub fn is_confirmatory(&self) -> bool {
        matches!(self, Self::MatrixOnLabel | Self::MatrixOffLabel)
    }
}

/// One labeled (drug, disease) pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairLabel {
    pub drug_name: String,
    #[serde(default)]
    pub drugbank_id: Option<String>,
    pub basis: LabelBasis,
    /// Where the label was read, and when (invariant 4).
    pub provenance: Provenance,
    /// Present only for cohort-derived positives; never readable as a number.
    #[serde(default)]
    pub untunable_effect: Option<UntunableEffect>,
}

impl PairLabel {
    pub fn verdict(&self) -> LabelVerdict {
        self.basis.verdict()
    }

    pub fn is_positive(&self) -> bool {
        self.verdict() == LabelVerdict::Positive
    }

    /// Case-insensitive match against a compound name the pipeline emitted.
    ///
    /// Engines return names in whatever case the source used (`OXYPURINOL`,
    /// `Allopurinol`, `imeglimin`), so comparison is normalized.
    pub fn matches_compound(&self, compound: &str) -> bool {
        self.drug_name.eq_ignore_ascii_case(compound.trim())
    }
}

/// Whether the full Layer 1 → 3 pipeline can be run for an entry.
///
/// Layer 1a gates on molecular consequence and zygosity. Every Cure's
/// indications list is disease-level and carries neither, so most labeled
/// diseases cannot be run end-to-end without a curated variant. That is a
/// coverage fact about the labeled set, and it is recorded rather than papered
/// over: a guessed `consequence` would silently decide whether paralog
/// upregulation is even on the table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "case", rename_all = "snake_case")]
pub enum CaseAvailability {
    /// A curated variant-level case file exists.
    Runnable { case_path: PathBuf },
    /// No curated variant. Counted, reported, never run on a default.
    Unavailable { reason: String },
}

impl CaseAvailability {
    pub fn is_runnable(&self) -> bool {
        matches!(self, Self::Runnable { .. })
    }

    pub fn case_path(&self) -> Option<&std::path::Path> {
        match self {
            Self::Runnable { case_path } => Some(case_path.as_path()),
            Self::Unavailable { .. } => None,
        }
    }
}

/// A knowledge-graph prediction file covering this entry's disease node.
///
/// Lives in the labeled set rather than in code so that adding an entry does
/// not mean editing a match arm, and so the report can say exactly which file
/// a baseline number came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxgnnFile {
    /// Arm name as it appears in the report, e.g. `txgnn:indication`.
    pub arm: String,
    /// Repo-relative path to the prediction CSV.
    pub path: PathBuf,
}

/// One disease in the labeled set, with its labeled drugs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkEntry {
    /// Stable id, e.g. `BM-001`. §7 asks that the two TxGNN runs be filed as
    /// entries #1 and #2, so ids are assigned by hand, not by load order.
    pub entry_id: String,
    pub disease: DiseaseRef,
    /// Causal gene symbol. A symbol is input only — Layer 1 resolves it to a
    /// `GeneRef` with an accession (invariant 3).
    pub causal_gene_symbol: String,
    pub case: CaseAvailability,
    pub labels: Vec<PairLabel>,
    /// Knowledge-graph prediction files covering this disease node.
    #[serde(default)]
    pub txgnn_files: Vec<TxgnnFile>,
    /// Set when the entry deliberately carries no labels, with the reason.
    ///
    /// Measured 2026-10-22: Every Cure's indications list holds exactly one
    /// curated pair across all three anchor MONDO terms (Ganaxolone × CDKL5
    /// disorder, on-label) and `matrix-scores` holds no `is_known_negative`
    /// row for any of them. ADSS1 myopathy therefore has nothing to score
    /// against, but running it still measures abstention and emission
    /// behaviour. Opting in explicitly keeps an empty label list from ever
    /// being an accident.
    #[serde(default)]
    pub unscorable_reason: Option<String>,
    /// Free text for anything a later reader needs, e.g. why a case is a
    /// positive control with a masked edge.
    #[serde(default)]
    pub notes: Option<String>,
    /// Which paralog Layer 1 should have ranked first for this disease gene
    /// (`D-072`).
    ///
    /// A **ranking** label, and deliberately not a [`PairLabel`]: those name a
    /// drug and say nothing about which target the drug should have been found
    /// through. The seven dimension weights are the only trainable parameters
    /// in this system and `labels` cannot constrain one of them, which is the
    /// measurement `dr rank support` reports.
    ///
    /// Optional because almost nothing has one. Supplying it is hand-curation:
    /// unlike the drug labels, which `D-019` sourced from Every Cure at scale,
    /// no resource publishes "the paralog that compensates for gene X".
    #[serde(default)]
    pub paralog_answer: Option<ParalogAnswer>,
}

/// Which paralog is the right first-ranked target for a disease gene.
///
/// Carries its source for the same reason every other claim in this repository
/// does: an answer with no citation is the fabrication `CLAUDE.md` forbids, and
/// an answer whose source is also one of the dimensions being ranked is
/// circular in a way a reader has to be able to see.
///
/// There is deliberately no `shares_a_source_with_a_dimension` flag here. There
/// was one, set by hand in the YAML, read straight through by
/// `dr rank support` and printed as a measurement -- and it was wrong on one of
/// the two answers in the file, because nothing compared it against the report
/// whose dimension provenances would have falsified it.
/// `crate::rank_support::measure` now derives it from
/// [`provenance`](Self::provenance) and the answer candidate's own dimensions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParalogAnswer {
    /// HGNC symbol. A symbol is input only; Layer 1 resolves it (invariant 3),
    /// and the comparison against a ranking is case-insensitive on the symbol
    /// because that is what a Layer 1 report prints.
    pub symbol: String,
    /// Why this is the answer, in prose, naming what it was read from.
    pub basis: String,
    pub provenance: dr_core::Provenance,
}

impl BenchmarkEntry {
    pub fn positives(&self) -> impl Iterator<Item = &PairLabel> {
        self.labels.iter().filter(|l| l.is_positive())
    }

    pub fn negatives(&self) -> impl Iterator<Item = &PairLabel> {
        self.labels.iter().filter(|l| !l.is_positive())
    }

    /// The label for a compound the pipeline named, if the set has one.
    pub fn label_for(&self, compound: &str) -> Option<&PairLabel> {
        self.labels.iter().find(|l| l.matches_compound(compound))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LabelSetError {
    #[error("reading labeled set at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("parsing labeled set YAML: {0}")]
    Yaml(#[from] serde_yml::Error),
    #[error("entry {entry_id:?} has no labels; set unscorable_reason to declare that on purpose")]
    NoLabels { entry_id: String },
    #[error("duplicate entry id {entry_id:?}")]
    DuplicateEntryId { entry_id: String },
    #[error("entry {entry_id:?} has an empty causal_gene_symbol")]
    EmptyGeneSymbol { entry_id: String },
}

/// The labeled set: every entry the harness scores against.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LabeledSet {
    /// Where these labels came from, in prose, for the report header.
    pub description: String,
    pub entries: Vec<BenchmarkEntry>,
}

impl LabeledSet {
    pub fn from_yaml_str(yaml: &str) -> Result<Self, LabelSetError> {
        let set: Self = serde_yml::from_str(yaml)?;
        set.validate()?;
        Ok(set)
    }

    pub fn from_yaml_file(path: impl AsRef<std::path::Path>) -> Result<Self, LabelSetError> {
        let p = path.as_ref();
        let raw = std::fs::read_to_string(p).map_err(|source| LabelSetError::Io {
            path: p.display().to_string(),
            source,
        })?;
        Self::from_yaml_str(&raw)
    }

    pub fn validate(&self) -> Result<(), LabelSetError> {
        let mut seen = std::collections::BTreeSet::new();
        for entry in &self.entries {
            if !seen.insert(entry.entry_id.clone()) {
                return Err(LabelSetError::DuplicateEntryId {
                    entry_id: entry.entry_id.clone(),
                });
            }
            if entry.labels.is_empty() && entry.unscorable_reason.is_none() {
                return Err(LabelSetError::NoLabels {
                    entry_id: entry.entry_id.clone(),
                });
            }
            if entry.causal_gene_symbol.trim().is_empty() {
                return Err(LabelSetError::EmptyGeneSymbol {
                    entry_id: entry.entry_id.clone(),
                });
            }
        }
        Ok(())
    }

    pub fn runnable(&self) -> impl Iterator<Item = &BenchmarkEntry> {
        self.entries.iter().filter(|e| e.case.is_runnable())
    }

    /// Entries that cannot be run end-to-end, with their stated reason.
    /// Reported next to every metric so coverage is never implied.
    pub fn not_runnable(&self) -> impl Iterator<Item = &BenchmarkEntry> {
        self.entries.iter().filter(|e| !e.case.is_runnable())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use dr_core::provenance::DbSource;

    fn matrix_prov() -> Provenance {
        Provenance::database(
            DbSource::MatrixEveryCure,
            "everycure/indications-list",
            Utc.with_ymd_and_hms(2026, 10, 22, 0, 0, 0).unwrap(),
        )
    }

    #[test]
    fn basis_determines_verdict_so_a_caller_cannot_flip_an_approval() {
        assert_eq!(LabelBasis::MatrixOnLabel.verdict(), LabelVerdict::Positive);
        assert_eq!(LabelBasis::MatrixOffLabel.verdict(), LabelVerdict::Positive);
        assert_eq!(
            LabelBasis::UncontrolledOpenLabelCohort.verdict(),
            LabelVerdict::Positive
        );
        assert_eq!(
            LabelBasis::MatrixKnownNegative.verdict(),
            LabelVerdict::Negative
        );
    }

    #[test]
    fn an_open_label_cohort_is_a_positive_but_not_confirmatory() {
        // Both are positives; only one may drive headline precision.
        assert!(LabelBasis::MatrixOnLabel.is_confirmatory());
        assert!(!LabelBasis::UncontrolledOpenLabelCohort.is_confirmatory());
        assert!(
            !LabelBasis::RegisteredTrial {
                registry_id: "NCT00000000".into()
            }
            .is_confirmatory()
        );
    }

    #[test]
    fn the_pilot_effect_size_is_prose_and_has_no_numeric_accessor() {
        let e = UntunableEffect::new(
            "-63.2% median change in 28-day major motor seizure frequency",
            "uncontrolled, open-label, off-label, caregiver-reported seizure diaries",
            8,
        );
        // Readable as text and as a cohort size...
        assert!(e.reported().contains("63.2"));
        assert!(e.design().contains("open-label"));
        assert_eq!(e.evaluable_n(), 8);

        // ...and there is deliberately no accessor yielding -63.2 as a number.
        // This test documents the absence; adding `value() -> f64` would make
        // the pilot tunable and must not be done (see CLAUDE.md).
        let json = serde_json::to_string(&e).unwrap();
        let back: UntunableEffect = serde_json::from_str(&json).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn compound_matching_is_case_insensitive_across_source_spellings() {
        let label = PairLabel {
            drug_name: "Allopurinol".into(),
            drugbank_id: Some("DB00437".into()),
            basis: LabelBasis::MatrixOffLabel,
            provenance: matrix_prov(),
            untunable_effect: None,
        };
        // Engines emit whatever case the source used.
        assert!(label.matches_compound("allopurinol"));
        assert!(label.matches_compound("ALLOPURINOL"));
        assert!(label.matches_compound("  Allopurinol "));
        assert!(!label.matches_compound("Oxypurinol"));
    }

    #[test]
    fn an_unavailable_case_is_not_runnable_and_keeps_its_reason() {
        let c = CaseAvailability::Unavailable {
            reason: "MATRIX is disease-level; no curated variant for this MONDO term".into(),
        };
        assert!(!c.is_runnable());
        assert!(c.case_path().is_none());

        let r = CaseAvailability::Runnable {
            case_path: PathBuf::from("cases/adss1.yaml"),
        };
        assert!(r.is_runnable());
        assert_eq!(r.case_path().unwrap().to_str().unwrap(), "cases/adss1.yaml");
    }

    #[test]
    fn a_labeled_set_rejects_duplicate_ids_and_empty_entries() {
        let entry = BenchmarkEntry {
            entry_id: "BM-001".into(),
            disease: DiseaseRef {
                mondo_id: "MONDO:0014877".into(),
                name: "Adenylosuccinate Synthetase 1 (ADSS1) Myopathy".into(),
                orphanet_id: None,
            },
            causal_gene_symbol: "ADSS1".into(),
            case: CaseAvailability::Runnable {
                case_path: PathBuf::from("cases/adss1.yaml"),
            },
            labels: vec![PairLabel {
                drug_name: "Metformin".into(),
                drugbank_id: Some("DB00331".into()),
                basis: LabelBasis::RegisteredTrial {
                    registry_id: "NCT00000000".into(),
                },
                provenance: matrix_prov(),
                untunable_effect: None,
            }],
            txgnn_files: vec![],
            unscorable_reason: None,
            notes: None,
            paralog_answer: None,
        };

        let dup = LabeledSet {
            description: "test".into(),
            entries: vec![entry.clone(), entry.clone()],
        };
        assert!(matches!(
            dup.validate(),
            Err(LabelSetError::DuplicateEntryId { .. })
        ));

        let mut no_labels = entry.clone();
        no_labels.labels.clear();
        let set = LabeledSet {
            description: "test".into(),
            entries: vec![no_labels],
        };
        assert!(matches!(
            set.validate(),
            Err(LabelSetError::NoLabels { .. })
        ));

        let mut no_gene = entry.clone();
        no_gene.causal_gene_symbol = "   ".into();
        let set = LabeledSet {
            description: "test".into(),
            entries: vec![no_gene],
        };
        assert!(matches!(
            set.validate(),
            Err(LabelSetError::EmptyGeneSymbol { .. })
        ));

        let ok = LabeledSet {
            description: "test".into(),
            entries: vec![entry],
        };
        assert!(ok.validate().is_ok());
        assert_eq!(ok.runnable().count(), 1);
        assert_eq!(ok.not_runnable().count(), 0);
    }

    #[test]
    fn an_entry_may_carry_no_labels_only_by_declaring_why() {
        let mut e = BenchmarkEntry {
            entry_id: "BM-001".into(),
            disease: DiseaseRef {
                mondo_id: "MONDO:0014877".into(),
                name: "Adenylosuccinate Synthetase 1 (ADSS1) Myopathy".into(),
                orphanet_id: Some("482601".into()),
            },
            causal_gene_symbol: "ADSS1".into(),
            case: CaseAvailability::Runnable {
                case_path: PathBuf::from("cases/adss1.yaml"),
            },
            labels: vec![],
            txgnn_files: vec![],
            unscorable_reason: None,
            notes: None,
            paralog_answer: None,
        };

        // Silence is not consent: an empty label list is an error by default.
        let set = LabeledSet {
            description: "t".into(),
            entries: vec![e.clone()],
        };
        assert!(matches!(
            set.validate(),
            Err(LabelSetError::NoLabels { .. })
        ));

        // Declared on purpose, it loads — and stays runnable, so abstention and
        // emission behaviour are still measured.
        e.unscorable_reason =
            Some("no curated indication or known-negative in MATRIX for this MONDO term".into());
        let set = LabeledSet {
            description: "t".into(),
            entries: vec![e],
        };
        assert!(set.validate().is_ok());
        assert_eq!(set.runnable().count(), 1);
    }
}
