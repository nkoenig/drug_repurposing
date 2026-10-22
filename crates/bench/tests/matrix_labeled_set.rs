//! The generated MATRIX-derived benchmark set (`bench/labeled_set_matrix.yaml`).
//!
//! `ARCHITECTURE.md` §7 asks for 20-50 entries; `OQ-4` recorded the blocker as
//! "our input is a variant, MATRIX is disease-level". These tests assert the
//! properties that make the generated set trustworthy, so that re-running
//! `bench/extract/benchmark_entries.py` against a refreshed MATRIX / Orphanet /
//! ClinVar cannot quietly regress them.
//!
//! The one that matters most is `no_runnable_case_has_empty_target_tissues`:
//! `dr_layer3::tissue::context_matches_target_tissues` returns `true` when
//! `target_tissues` is empty, so a generated case with no tissue would make
//! Slot 3 trivially satisfiable and inflate every emission count in the set.

use dr_bench::labels::{CaseAvailability, LabelVerdict, LabeledSet};
use dr_layer1::case::CaseInput;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root resolves")
}

fn load() -> LabeledSet {
    LabeledSet::from_yaml_file(repo_root().join("bench/labeled_set_matrix.yaml"))
        .expect("generated MATRIX labeled set loads and validates")
}

#[test]
fn the_generated_set_meets_the_section_7_floor() {
    let set = load();
    assert!(
        set.entries.len() >= 20,
        "ARCHITECTURE.md §7 asks for 20-50 entries, found {}",
        set.entries.len()
    );
}

#[test]
fn every_runnable_case_file_exists_and_parses() {
    let set = load();
    let mut runnable = 0;
    for entry in &set.entries {
        if let CaseAvailability::Runnable { case_path } = &entry.case {
            let full = repo_root().join(case_path);
            assert!(
                full.exists(),
                "{} missing for {}",
                case_path.display(),
                entry.entry_id
            );
            let case = CaseInput::from_yaml_file(&full)
                .unwrap_or_else(|e| panic!("{} failed to parse: {e}", case_path.display()));
            assert_eq!(
                case.gene_symbol, entry.causal_gene_symbol,
                "{} case gene disagrees with the entry's causal gene",
                entry.entry_id
            );
            runnable += 1;
        }
    }
    assert!(runnable > 0, "no runnable entries at all");
}

#[test]
fn no_runnable_case_has_empty_target_tissues() {
    // An empty target_tissues makes context_matches_target_tissues return true,
    // which would let any measurement context fill Slot 3.
    let set = load();
    for entry in &set.entries {
        if let CaseAvailability::Runnable { case_path } = &entry.case {
            let case = CaseInput::from_yaml_file(repo_root().join(case_path)).unwrap();
            assert!(
                !case.target_tissues.is_empty(),
                "{} ({}) declares no target tissue; Slot 3 would be trivially satisfiable",
                entry.entry_id,
                case_path.display()
            );
        }
    }
}

#[test]
fn every_runnable_case_derives_at_least_one_hazard_keyword() {
    // Slot 4 searches *for* hazard keywords, so a case that derives none has an
    // unevaluated direction check — which now blocks emission rather than
    // clearing it (`dr_layer3::direction`). Either way the entry would measure
    // nothing about safety, so the set must not contain one.
    let set = load();
    for entry in &set.entries {
        if let CaseAvailability::Runnable { case_path } = &entry.case {
            let case = CaseInput::from_yaml_file(repo_root().join(case_path)).unwrap();
            let kws = dr_layer3::direction::derive_phenotype_hazard_keywords(&case);
            assert!(
                !kws.is_empty(),
                "{} ({}) derives no hazard keywords; its direction check would test nothing",
                entry.entry_id,
                case_path.display()
            );
        }
    }
}

#[test]
fn every_unavailable_entry_states_why() {
    let set = load();
    let mut unavailable = 0;
    for entry in &set.entries {
        if let CaseAvailability::Unavailable { reason } = &entry.case {
            assert!(
                reason.trim().len() > 20,
                "{} is unavailable without a usable reason",
                entry.entry_id
            );
            unavailable += 1;
        }
    }
    assert!(
        unavailable > 0,
        "the generator is expected to decline some diseases rather than invent a variant for them"
    );
}

#[test]
fn an_entry_with_labels_never_declares_itself_unscorable() {
    // unscorable_reason means "no labels on purpose". An unavailable case still
    // has labels, scored as NotRun, which do count toward coverage.
    let set = load();
    for entry in &set.entries {
        if !entry.labels.is_empty() {
            assert!(
                entry.unscorable_reason.is_none(),
                "{} has {} labels and also an unscorable_reason",
                entry.entry_id,
                entry.labels.len()
            );
        }
    }
}

#[test]
fn every_label_carries_a_dated_matrix_provenance() {
    let set = load();
    let mut positives = 0;
    let mut negatives = 0;
    for entry in &set.entries {
        for label in &entry.labels {
            let rendered = format!("{:?}", label.provenance);
            assert!(
                rendered.contains("2026"),
                "{} / {} has no query date (invariant 4)",
                entry.entry_id,
                label.drug_name
            );
            match label.basis.verdict() {
                LabelVerdict::Positive => positives += 1,
                LabelVerdict::Negative => negatives += 1,
            }
        }
    }
    assert!(
        positives > 0 && negatives > 0,
        "{positives} positives, {negatives} negatives"
    );
    // The anchors could measure no specificity at all: zero curated negatives
    // existed across all three anchor MONDO terms. This set exists to fix that.
    assert!(
        negatives >= 20,
        "the point of this set is measurable specificity, found {negatives} negatives"
    );
}

#[test]
fn gain_of_function_diseases_are_declined_rather_than_given_a_variant() {
    // Paralog upregulation is contraindicated for gain-of-function lesions
    // (CLAUDE.md invariants, dr_layer1::case). Emitting a representative
    // loss-of-function variant for one would misstate the mechanism.
    let set = load();
    for gene in ["SCN4A", "FGFR3", "HTT"] {
        let entry = set
            .entries
            .iter()
            .find(|e| e.causal_gene_symbol == gene)
            .unwrap_or_else(|| panic!("{gene} entry expected in the generated set"));
        match &entry.case {
            CaseAvailability::Unavailable { reason } => assert!(
                reason.contains("gain of function"),
                "{gene} declined for the wrong reason: {reason}"
            ),
            CaseAvailability::Runnable { case_path } => panic!(
                "{gene} is annotated gain-of-function by Orphanet but got a runnable case at {}",
                case_path.display()
            ),
        }
    }
}

#[test]
fn generated_cases_are_marked_as_representative_not_real_patients() {
    let set = load();
    for entry in &set.entries {
        if let CaseAvailability::Runnable { case_path } = &entry.case {
            let text = std::fs::read_to_string(repo_root().join(case_path)).unwrap();
            assert!(
                text.contains("REPRESENTATIVE case, not a real patient"),
                "{} lacks the representative-case header",
                case_path.display()
            );
            assert!(
                text.contains("ClinVar VariationID"),
                "{} does not cite the variant it was built from",
                case_path.display()
            );
        }
    }
}

#[test]
fn the_anchor_set_and_the_generated_set_stay_separate() {
    // They measure different things and carry different evidence; merging them
    // would average a deep hand-verified route into a broad shallow one.
    let anchors = LabeledSet::from_yaml_file(repo_root().join("bench/labeled_set.yaml")).unwrap();
    let generated = load();
    for a in &anchors.entries {
        assert!(
            !generated.entries.iter().any(|g| g.entry_id == a.entry_id),
            "{} appears in both sets",
            a.entry_id
        );
    }
    assert!(
        generated
            .entries
            .iter()
            .all(|e| e.entry_id.starts_with("BM-M")),
        "generated entry ids should be namespaced BM-M*"
    );
    // The generated cases live in their own directory, never mixed into the
    // hand-written cases/.
    for entry in &generated.entries {
        if let CaseAvailability::Runnable { case_path } = &entry.case {
            assert!(
                case_path.starts_with(Path::new("bench/cases")),
                "{} writes outside bench/cases",
                case_path.display()
            );
        }
    }
}
