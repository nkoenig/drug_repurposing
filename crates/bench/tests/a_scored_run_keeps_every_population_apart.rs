//! `score_all` over reports in hand: which pair outcome each label gets, which
//! population each metric is over, and which baseline arms a comparison used.
//!
//! The anchor test reads the committed `bench/labeled_set.yaml` and the
//! committed TxGNN CSVs it points at. MATRIX ranks come from
//! `tests/fixtures/matrix_anchor_excerpt.csv`: four real rows of
//! `data/benchmark/matrix_baseline.csv` (gitignored), with a blank line the
//! parser must skip.

use chrono::{TimeZone, Utc};
use dr_bench::labels::{
    BenchmarkEntry, CaseAvailability, DiseaseRef, LabelBasis, LabelSetError, LabeledSet, PairLabel,
};
use dr_bench::metrics::{AbstentionStage, EntryStatus, PairOutcome, RunOutcome};
use dr_bench::{Baselines, EntryRun, score_all};
use dr_core::candidate::{CandidateBuilder, RiskTier, SafetyVerdict, Slot, SlotReport, SlotState};
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
use dr_core::evidence::{
    ClaimType, Confidence, Evidence, ExperimentalCondition, Levels, Measurand, MeasuredEffect,
};
use dr_core::gene::known;
use dr_core::ids::{EvidenceId, Pmid};
use dr_core::provenance::{DbSource, Provenance};
use dr_layer1::case::{CaseInput, MolecularConsequence, Zygosity};
use dr_layer3::isoform::{IsoformMethod, IsoformResolution};
use dr_layer3::{Layer3Report, VerifiedCandidate, WithheldCandidate, build_drugmech_path};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn matrix_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/matrix_anchor_excerpt.csv")
}

fn case() -> CaseInput {
    CaseInput {
        case_id: "cdkl5_n1".into(),
        disease_name: "CDKL5 disorder".into(),
        disease_id: Some("MONDO:0100039".into()),
        gene_symbol: "CDKL5".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::DeletionNoTranscript,
        zygosity: Zygosity::Heterozygous,
        sex: None,
        target_tissues: vec!["Brain_Cortex".into()],
        phenotypes_hpo: vec!["HP:0001250".into()],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    }
}

fn evidence(id: &str) -> Evidence {
    Evidence {
        id: EvidenceId::new(id).unwrap(),
        claim: ClaimType::ParalogOf,
        subject: "CDKL2".into(),
        object: "CDKL5".into(),
        provenance: Provenance::primary(Pmid::new(38326557).unwrap(), None),
        confidence: Confidence::new(0.8).unwrap(),
        statement: id.into(),
    }
}

/// An approved drug with an accession of its own.
///
/// One accession for every name would make this fixture say that all of its
/// drugs are the same drug, which the tally's drug count now reads
/// (`D-078`) — and deriving one from the name is the constructor invariant 7
/// forbids, so each is named. Allopurinol's and cytarabine's are the values
/// already in `crates/layer3/tests/fixtures/openfda/`; the rest are plainly
/// synthetic, and nothing here asserts on a value.
fn approved(name: &str) -> CompoundRef {
    let unii = match name {
        "Allopurinol" => "63CZ7GJN5I",
        "Cytarabine" => "04079A1RDZ",
        "Clozapine" => "J60AR2IKIC",
        "Ganaxolone" => "GANAX00001",
        "Emitted" => "EMITTED001",
        "Withheld" => "WITHHELD01",
        other => panic!("give {other} its own accession in this fixture's table"),
    };
    CompoundRef::new(
        name,
        RegulatoryStatus::Approved {
            pathway: ApprovalPathway::AbbreviatedNewDrug,
            application_number: "ANDA075798".into(),
            accession: CompoundAccession::unii(unii).unwrap(),
        },
    )
}

fn emitted(name: &str) -> VerifiedCandidate {
    let effect = MeasuredEffect::new(
        name,
        known::cdkl2().unwrap(),
        2.53_f64.log2(),
        Measurand::Transcript,
        "NGN2 glutamatergic neurons",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        Provenance::primary(Pmid::new(38326557).unwrap(), None),
    )
    .unwrap();
    let candidate = CandidateBuilder::new(approved(name), known::cdkl2().unwrap())
        .target_justification(evidence("slot1"))
        .compound_to_target(effect)
        .tissue_context(evidence("slot3"))
        .safety(SafetyVerdict {
            risk: RiskTier::Low,
            flags: vec![],
            direction_check_passed: true,
            supporting: vec![],
        })
        .build()
        .unwrap();
    VerifiedCandidate {
        mechanism_path: build_drugmech_path(&case(), &known::cdkl5().unwrap(), &candidate),
        candidate,
        source_engine: "test".into(),
        isoform_resolution: IsoformResolution::Resolved {
            accession: known::cdkl2().unwrap().accession().clone(),
            symbol: "CDKL2".into(),
            method: IsoformMethod::DirectCellScreenAccession,
            note: "test".into(),
        },
        counter_evidence: Default::default(),
        source_tags: vec![],
        rests_on_inference: false,
    }
}

fn withheld(name: &str, slots: SlotReport, emittable: bool) -> WithheldCandidate {
    WithheldCandidate {
        compound: name.into(),
        compound_ref: if emittable {
            approved(name)
        } else {
            CompoundRef::unresolved(name)
        },
        target: known::cdkl2().unwrap(),
        source_engine: "test".into(),
        build_error: "withheld".into(),
        // This fixture models no safety pass, and nothing here asserts on the
        // reading. Inventing an `Evaluated` with no flags for a slot that
        // failed would be a verdict with no blocking reason -- `D-035`'s
        // clozapine fixture again.
        safety: dr_core::WithheldSafety::NotRecorded,
        slots,
        isoform_resolution: IsoformResolution::Unresolved {
            symbol_queried: "CDKL2".into(),
            reason: "test".into(),
        },
        rationale: format!("{name}: no effect size"),
        counter_evidence: Default::default(),
    }
}

/// Slot 2 unfilled, Slot 4 as given, the rest filled.
fn slots(safety: SlotState) -> SlotReport {
    SlotReport {
        target_justification: SlotState::Filled,
        compound_to_target: SlotState::Unfilled,
        tissue_context: SlotState::Filled,
        safety_direction: safety,
    }
}

fn report(emitted: Vec<VerifiedCandidate>, withheld: Vec<WithheldCandidate>) -> Layer3Report {
    Layer3Report {
        case: case(),
        disease_gene: known::cdkl5().unwrap(),
        hazard_keywords: vec!["seizure".into()],
        emitted_candidates: emitted,
        withheld_candidates: withheld,
        proposed_screens: vec![],
        layer1_targets: 1,
        targets_examined: 1,
        literature: Default::default(),
        outcomes: Default::default(),
    }
}

#[test]
fn the_anchor_pair_is_differentiating_against_txgnn_and_not_against_matrix() {
    let set = LabeledSet::from_yaml_file(repo_root().join("bench/labeled_set.yaml")).unwrap();
    let baselines =
        Baselines::load_for(&set, repo_root(), Some(matrix_fixture().as_path())).unwrap();

    let bm002 = report(
        vec![emitted("Allopurinol"), emitted("Cytarabine")],
        vec![withheld("Ganaxolone", slots(SlotState::Filled), true)],
    );
    let mut runs = BTreeMap::new();
    runs.insert("BM-002".to_string(), EntryRun::Ran(&bm002));
    runs.insert(
        "BM-001".to_string(),
        EntryRun::Failed {
            error: "api.fda.gov 500".into(),
        },
    );
    let report = score_all(&set, &runs, &baselines, 100);

    assert_eq!(
        report.baseline_arms,
        vec!["matrix".to_string(), "txgnn:indication".to_string()]
    );

    let bm002 = report
        .entries
        .iter()
        .find(|e| e.entry_id == "BM-002")
        .unwrap();
    assert_eq!(
        bm002.status,
        EntryStatus::Ran {
            outcome: RunOutcome::Emitted { count: 2 }
        }
    );
    assert!(!bm002.status.abstained());
    assert_eq!(bm002.status.abstention_stage(), None);
    // Emitted without a label: counted, not scored.
    assert_eq!(bm002.unlabeled_emissions, vec!["Cytarabine".to_string()]);

    let allo = bm002
        .pairs
        .iter()
        .find(|p| p.drug_name == "Allopurinol")
        .unwrap();
    assert_eq!(allo.outcome.emitted_rank(), Some(1));
    let ranks: Vec<(&str, usize)> = allo
        .baselines
        .iter()
        .map(|b| (b.arm.as_str(), b.rank))
        .collect();
    assert_eq!(ranks, [("matrix", 56), ("txgnn:indication", 7077)]);

    let gan = bm002
        .pairs
        .iter()
        .find(|p| p.drug_name == "Ganaxolone")
        .unwrap();
    assert!(matches!(
        &gan.outcome,
        PairOutcome::Withheld { rationale, .. } if rationale.starts_with("Ganaxolone")
    ));
    assert_eq!(gan.outcome.emitted_rank(), None);

    // BM-001 failed: a failure, not a coverage gap and not a miss.
    let bm001 = report
        .entries
        .iter()
        .find(|e| e.entry_id == "BM-001")
        .unwrap();
    assert!(matches!(bm001.status, EntryStatus::Failed { .. }));
    assert!(!bm001.status.ran());

    let m = &report.metrics;
    assert_eq!(m.entries_failed, 1);
    assert_eq!(m.entries_runnable, 1);
    assert_eq!(m.positives_scored, 2);
    assert_eq!(m.confirmatory_positives_scored, 1, "the n=9 cohort is not");
    assert_eq!(m.positives_withheld, 1);
    assert_eq!(m.recall_at(1), Some(0.5));
    assert_eq!(m.mrr(), Some(0.5));
    assert_eq!(m.abstention_rate(), Some(0.0));
    // MATRIX ranks allopurinol #56, inside the top 100: every covering arm
    // must bury a pair before it counts.
    assert!(m.differentiating_pairs.is_empty());

    // At a top-50 cutoff both arms bury it, and the cutoff is what changed.
    let at_50 = score_all(&set, &runs, &baselines, 50);
    assert_eq!(at_50.metrics.differentiating_pairs.len(), 1);
    assert_eq!(
        at_50.metrics.differentiating_pairs[0].drug_name,
        "Allopurinol"
    );
    assert_eq!(at_50.metrics.differentiating_pairs[0].our_rank, 1);
}

fn label(drug: &str, basis: LabelBasis) -> PairLabel {
    PairLabel {
        drug_name: drug.into(),
        drugbank_id: None,
        basis,
        provenance: Provenance::database(
            DbSource::MatrixEveryCure,
            "everycure/matrix-scores",
            Utc.with_ymd_and_hms(2026, 10, 22, 0, 0, 0).unwrap(),
        ),
        untunable_effect: None,
    }
}

fn entry(id: &str, labels: Vec<PairLabel>) -> BenchmarkEntry {
    BenchmarkEntry {
        entry_id: id.into(),
        disease: DiseaseRef {
            mondo_id: "MONDO:0100039".into(),
            name: "CDKL5 disorder".into(),
            orphanet_id: None,
        },
        causal_gene_symbol: "CDKL5".into(),
        case: CaseAvailability::Runnable {
            case_path: PathBuf::from("cases/cdkl5_n1.yaml"),
        },
        labels,
        txgnn_files: vec![],
        unscorable_reason: None,
        notes: None,
        paralog_answer: None,
    }
}

#[test]
fn negatives_are_scored_over_the_entries_that_ran_and_coverage_says_how_many_did() {
    let neg = || LabelBasis::MatrixKnownNegative;
    let set = LabeledSet {
        description: "negatives".into(),
        entries: vec![
            entry(
                "N-1",
                vec![
                    label("Emitted", neg()),
                    label("Withheld", neg()),
                    label("Absent", neg()),
                    label("Missing", LabelBasis::MatrixOnLabel),
                ],
            ),
            // Abstains with every candidate withheld and no hazard keyword:
            // the stage that is a gap in our own table, not a finding.
            entry("N-2", vec![label("Clozapine", neg())]),
            // Never run: its negative is outside every scored denominator.
            entry("N-3", vec![label("Skipped", neg())]),
        ],
    };

    let n1 = report(
        vec![emitted("Emitted")],
        vec![withheld("Withheld", slots(SlotState::Filled), true)],
    );
    let mut n2 = report(
        vec![],
        vec![
            withheld(
                "Clozapine",
                slots(SlotState::FilledButFailed {
                    failure: dr_core::candidate::SlotFailure::DirectionCheckNotPassed,
                }),
                true,
            ),
            withheld("BRD-A32241587", slots(SlotState::Unfilled), false),
        ],
    );
    n2.hazard_keywords.clear();
    let mut runs = BTreeMap::new();
    runs.insert("N-1".to_string(), EntryRun::Ran(&n1));
    runs.insert("N-2".to_string(), EntryRun::Ran(&n2));
    let report = score_all(&set, &runs, &Baselines::new(), 100);
    let m = &report.metrics;

    assert_eq!(m.negatives_scored, 4);
    assert_eq!(m.false_positives, 1);
    assert_eq!(m.negatives_rejected, 3);
    assert_eq!(m.negatives_not_run, 1);
    assert_eq!(m.false_positive_rate(), Some(0.25));
    assert_eq!(m.positives_not_surfaced, 1);
    assert_eq!(m.recall_at(10), Some(0.0));
    // 5 pairs attempted of 6 labeled.
    assert_eq!(m.coverage(), Some(5.0 / 6.0));

    assert_eq!(m.entries_abstained, 1);
    assert_eq!(m.abstained_all_withheld, 1);
    assert_eq!(m.abstained_on_our_gap, 1);
    assert_eq!(m.abstention_rate(), Some(0.5));

    let n2 = report.entries.iter().find(|e| e.entry_id == "N-2").unwrap();
    let stage = n2.status.abstention_stage().expect("abstained");
    assert_eq!(stage.label(), "all withheld");
    assert_eq!(stage.not_approved(), 1);
    // The eligible tally is over the one approved drug; the considered tally
    // is over both.
    let AbstentionStage::AllWithheld {
        slots: all,
        eligible_slots,
        ..
    } = stage
    else {
        panic!("{stage:?}")
    };
    assert_eq!(all.population, 2);
    assert_eq!(eligible_slots.population, 1);
    assert_eq!(eligible_slots.counts(Slot::SafetyDirection).failed, 1);
    assert_eq!(all.counts(Slot::SafetyDirection).blocked(), 2);
    let order: Vec<Slot> = all.all().iter().map(|(s, _)| *s).collect();
    assert_eq!(
        order,
        [
            Slot::TargetJustification,
            Slot::CompoundToTarget,
            Slot::TissueContext,
            Slot::SafetyDirection
        ]
    );
    assert_eq!(all.counts(Slot::TargetJustification).blocked(), 0);
    assert_eq!(all.counts(Slot::TissueContext).blocked(), 0);
    // Slot 2 is unfilled on both, and the tally keeps "unfilled" apart from
    // "failed" (`D-037`).
    assert_eq!(all.counts(Slot::CompoundToTarget).unfilled, 2);
    assert_eq!(all.counts(Slot::CompoundToTarget).failed, 0);
}

#[test]
fn a_baseline_or_labeled_set_file_that_cannot_be_read_says_which() {
    let missing = repo_root().join("bench/does-not-exist.yaml");
    assert!(matches!(
        LabeledSet::from_yaml_file(&missing),
        Err(LabelSetError::Io { .. })
    ));
    let set = LabeledSet {
        description: "t".into(),
        entries: vec![],
    };
    let err = Baselines::load_for(&set, repo_root(), Some(missing.as_path())).unwrap_err();
    assert!(err.to_string().contains("does-not-exist.yaml"), "{err}");
}

#[test]
fn a_run_with_targets_and_nothing_to_withhold_abstains_at_no_compound() {
    let set = LabeledSet {
        description: "no compound".into(),
        entries: vec![entry(
            "C-1",
            vec![label("Ganaxolone", LabelBasis::MatrixOnLabel)],
        )],
    };
    let run = report(vec![], vec![]);
    let mut runs = BTreeMap::new();
    runs.insert("C-1".to_string(), EntryRun::Ran(&run));
    // No MATRIX extract: the arm is absent, not an empty comparison.
    let baselines = Baselines::load_for(&set, repo_root(), None).unwrap();
    assert!(baselines.matrix().is_none());

    let scored = score_all(&set, &runs, &baselines, 100);
    let m = &scored.metrics;
    assert_eq!(m.abstained_no_compound, 1);
    assert_eq!(m.abstained_on_our_gap, 0);
    assert_eq!(
        scored.entries[0].status.abstention_stage(),
        Some(&AbstentionStage::NoCompound {
            targets_examined: 1
        })
    );
    assert_eq!(scored.entries[0].pairs[0].outcome, PairOutcome::NotSurfaced);
    assert!(scored.baseline_arms.is_empty());
}
