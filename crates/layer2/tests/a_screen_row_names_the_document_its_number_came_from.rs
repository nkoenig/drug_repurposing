//! The CDKL5 anchor's Slot 2 measurement is a loaded row, not a literal
//! (`D-079`), and every row has to name the document carrying its number
//! (`D-057`).
//!
//! `D-057` traced all three hand-entered anchor measurements through every
//! file in `data/` and found that two of them had no source anywhere. That is
//! possible exactly as long as nothing requires a row to name one, so the
//! requirement is a field with no serde default and a load that refuses a
//! blank.

use dr_core::evidence::{CuratedEvidence, Direction};
use dr_core::gene::known;
use dr_layer2::signature::{
    BUILTIN_SCREENS_FILE, EffectEvidence, ScreenInputs, ScreenLibrary, TissueRanking,
    evaluate_signatures,
};
use dr_sources::lincs::L1000Index;
use std::collections::BTreeMap;

/// The repository root, from this crate's manifest directory.
fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn builtin_path() -> std::path::PathBuf {
    repo_root().join(BUILTIN_SCREENS_FILE)
}

#[test]
fn the_builtin_library_is_the_file_in_the_tree_and_states_the_ratio_its_document_states() {
    let lib = ScreenLibrary::builtin();
    assert_eq!(lib.entries.len(), 1);
    let e = &lib.entries[0];
    assert_eq!(e.compound, "Allopurinol");
    assert_eq!(e.target_symbol, "CDKL2");

    // The document states a ratio and the pipeline's unit is its log, so the
    // YAML carries a hand-typed log and this is what checks the typing. A
    // transcription error here is invisible to every other test: a wrong
    // magnitude is still a valid magnitude.
    assert_eq!(e.log2_fold_change, 2.53_f64.log2());
    assert!((e.log2_fold_change.exp2() - 2.53).abs() < 1e-12);

    // Internally sourced and externally unverifiable (`D-057`), which is
    // exactly why the row has to say where it is.
    assert!(e.pmid.is_none());
    assert!(e.source_document.document.contains("data/"));
    assert!(e.source_document.locus.contains("Figure 1"));

    // Parsed from the file rather than written twice.
    let from_file = ScreenLibrary::from_yaml_file(builtin_path()).unwrap();
    assert_eq!(from_file, lib);
}

#[test]
fn a_screen_row_with_no_source_document_is_refused_at_load() {
    // Everything else about this row is well formed, so nothing but the
    // requirement itself stops it.
    let yaml = r#"
entries:
  - compound: Metformin
    target_symbol: ADSS2
    target_ncbi_gene_id: 159
    log2_fold_change: 0.8479969065549501
    measurand: transcript
    levels:
      levels: not_available
    padj: null
    cell_model: Primary human myotubes
    dose: null
    timepoint: null
    tissues:
      - skeletal_muscle
    source_kind: direct_cell_screen
    pmid: null
    dataset_accession: "Example:ADSS2-Metformin"
    source_document:
      document: "  "
      locus: ""
"#;
    match ScreenLibrary::from_yaml_str(yaml) {
        Err(dr_layer2::signature::SignatureError::UnsourcedScreenEntry {
            compound,
            target_symbol,
        }) => {
            assert_eq!(compound, "Metformin");
            assert_eq!(target_symbol, "ADSS2");
        }
        other => panic!("expected an unsourced-entry refusal, got {other:?}"),
    }
}

#[test]
fn a_row_with_no_source_document_field_at_all_does_not_deserialize() {
    // No serde default, for the same reason as `measurand` and `levels`
    // (`D-043`): a row that omits it is a parse error and not a row with an
    // empty source.
    let yaml = r#"
entries:
  - compound: Metformin
    target_symbol: ADSS2
    target_ncbi_gene_id: 159
    log2_fold_change: 0.8479969065549501
    measurand: transcript
    levels:
      levels: not_available
    padj: null
    cell_model: Primary human myotubes
    dose: null
    timepoint: null
    tissues:
      - skeletal_muscle
    source_kind: direct_cell_screen
    pmid: null
    dataset_accession: "Example:ADSS2-Metformin"
"#;
    assert!(matches!(
        ScreenLibrary::from_yaml_str(yaml),
        Err(dr_layer2::signature::SignatureError::Yaml(_))
    ));
}

#[test]
fn a_loaded_file_survives_no_curated_and_a_row_already_held_is_dropped() {
    let path = builtin_path();

    // Blinding withholds what the binary carries and nothing else: the whole
    // point of the flag is that a run can state this measurement on the
    // command line instead of having it compiled in (`D-044`, `D-079`).
    let withheld = ScreenInputs::resolve(CuratedEvidence::Withheld, &[&path]).unwrap();
    assert_eq!(withheld.library().entries.len(), 1);
    assert_eq!(withheld.loaded()[0].added, 1);
    assert_eq!(withheld.loaded()[0].duplicates, 0);
    assert!(withheld.provenance().contains("withheld by --no-curated"));

    // Passing the file the binary already parsed is the obvious accident, and
    // two copies of one row would be two Slot 2 hits for one measurement.
    let both = ScreenInputs::resolve(CuratedEvidence::Admitted, &[&path]).unwrap();
    assert_eq!(both.library().entries.len(), 1);
    assert_eq!(both.loaded()[0].added, 0);
    assert_eq!(both.loaded()[0].duplicates, 1);
    assert!(both.provenance().contains("1 already held"));

    // And a blinded run given nothing holds nothing, which is the arm every
    // `--no-curated` figure in this repository was measured under.
    let blind =
        ScreenInputs::resolve(CuratedEvidence::Withheld, &[] as &[&std::path::Path]).unwrap();
    assert!(blind.library().entries.is_empty());
    assert!(blind.provenance().contains("no --screens file given"));
}

#[test]
fn the_slot_two_effect_a_screen_fills_cites_the_document_and_the_place_in_it() {
    let lib = ScreenLibrary::builtin();
    let report = evaluate_signatures(
        &known::cdkl2().unwrap(),
        Direction::Up,
        dr_core::GeneClass::KinaseOrPhosphatase,
        &["Brain_Cortex".to_string()],
        &L1000Index::default(),
        &lib,
        vec![],
        TissueRanking::none(),
        &BTreeMap::new(),
    );
    let hit = report
        .hits
        .iter()
        .find(|h| h.compound == "Allopurinol")
        .expect("the screen row is a hit for its own target");
    let EffectEvidence::Quantified(eff) = &hit.effect else {
        panic!("a direct screen is quantified");
    };
    // Before `D-079` this line printed the dataset accession and nothing
    // about the file that carries the figure, so the one load-bearing
    // measurement in the system cited something no reader could open.
    let citation = eff.provenance().citation();
    assert!(citation.contains("Figure 1"), "{citation}");
    assert!(citation.contains(".pdf"), "{citation}");
}
