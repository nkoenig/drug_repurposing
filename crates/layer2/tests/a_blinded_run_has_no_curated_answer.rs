//! `D-044` — the anchors' answers are compiled into the binary.
//!
//! `ScreenLibrary::builtin()` carries the Rarebase allopurinol -> CDKL2
//! measurement with its accession, and `CURATED_LITERATURE_MEASUREMENTS`
//! carries the two ADSS2 papers. Both are legitimate evidence: a human read
//! those sources and the readings carry provenance. Both also make the anchors
//! useless as a test of the *method*, because the result the run is asked to
//! find is one of its inputs.
//!
//! That is not a defect to fix by deleting them. It is a defect to fix by
//! making it possible to say which kind of run produced a number, which is
//! what [`CuratedEvidence`] does and what these tests pin.
//!
//! A withheld run is expected to find less. The question it answers is not
//! "does the pipeline work" but "what, specifically, does retrieval fail to
//! reach" — and that is a measurement, not a grade.

use dr_core::evidence::{CuratedEvidence, Measurand};
use dr_layer2::signature::{ScreenLibrary, SignatureSourceKind};

#[test]
fn the_builtin_library_is_exactly_the_cdkl5_anchors_answer() {
    // Stated as a test because it is easy to assume the built-in screens are a
    // general resource. They are one row, and that row is the result.
    let lib = ScreenLibrary::for_run(CuratedEvidence::Admitted);
    assert_eq!(lib.entries.len(), 1);

    let e = &lib.entries[0];
    assert_eq!(e.compound, "Allopurinol");
    assert_eq!(e.target_symbol, "CDKL2");
    assert_eq!(e.measurand, Measurand::Transcript);
    assert_eq!(e.source_kind, SignatureSourceKind::DirectCellScreen);
    assert!(
        (e.log2_fold_change - 2.53_f64.log2()).abs() < 1e-12,
        "the 2.53-fold is the anchor's headline number"
    );
    assert!(
        e.levels.is_known(),
        "the anchor states what its fold change was a fold of (`D-044`)"
    );
}

#[test]
fn withholding_removes_it_entirely_rather_than_weakening_it() {
    // Empty, not reduced: the only built-in entry *is* the answer, so there is
    // no partial version of this library to fall back to.
    let blinded = ScreenLibrary::for_run(CuratedEvidence::Withheld);
    assert!(blinded.entries.is_empty());

    // And the two modes are not interchangeable.
    let normal = ScreenLibrary::for_run(CuratedEvidence::Admitted);
    assert_ne!(normal.entries.len(), blinded.entries.len());
}

#[test]
fn a_screen_library_loaded_from_yaml_must_state_its_measurand_and_its_levels() {
    // `D-043` made the measurand impossible to omit; `D-044` does the same for
    // levels. Neither carries a serde default, so a YAML screen library that
    // reports a bare ratio fails to load rather than loading as `Unspecified`
    // and `NotAvailable` — the states that exist for honest readings, not for
    // silence in a file somebody wrote.
    let no_measurand = r#"
entries:
  - compound: Allopurinol
    target_symbol: CDKL2
    target_ncbi_gene_id: 8999
    log2_fold_change: 1.3391
    padj: 0.059
    cell_model: NGN2 neurons
    tissues: [brain]
    source_kind: direct_cell_screen
    dataset_accession: TEST:1
"#;
    assert!(
        ScreenLibrary::from_yaml_str(no_measurand).is_err(),
        "a screen entry without a measurand must not load"
    );

    let no_levels = r#"
entries:
  - compound: Allopurinol
    target_symbol: CDKL2
    target_ncbi_gene_id: 8999
    log2_fold_change: 1.3391
    measurand: transcript
    padj: 0.059
    cell_model: NGN2 neurons
    tissues: [brain]
    source_kind: direct_cell_screen
    dataset_accession: TEST:1
"#;
    assert!(
        ScreenLibrary::from_yaml_str(no_levels).is_err(),
        "a screen entry without levels must not load"
    );
}

#[test]
fn the_curated_literature_table_is_the_adss2_anchors_answer() {
    use dr_layer2::literature::CURATED_LITERATURE_MEASUREMENTS;

    // Two rows, both ADSS2, both typed in by hand. The same situation as the
    // screen library and for the same reason: the metformin result is not
    // something Engine L extracted. It is not the same in provenance — the
    // screen row traces to this project's own study PDF and neither of these
    // two magnitudes traces anywhere (`D-057`, `OQ-24`).
    assert_eq!(CURATED_LITERATURE_MEASUREMENTS.len(), 2);
    for c in CURATED_LITERATURE_MEASUREMENTS {
        assert_eq!(
            c.target_ncbi_gene_id, 159,
            "every curated row is ADSS2 [NCBIGene:159]"
        );
        assert_eq!(c.measurand, Measurand::TranscriptAndProtein);
    }
    assert!(
        CURATED_LITERATURE_MEASUREMENTS
            .iter()
            .any(|c| c.pmid == 36058289),
        "Cheng 2022 is the metformin -> ADSS2 reading the anchor rests on"
    );
}
