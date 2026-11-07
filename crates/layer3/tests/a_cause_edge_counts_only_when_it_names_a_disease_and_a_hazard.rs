//! Slot 4's PubTator `CAUSE` scan, the disease-name fallback for phenotype
//! families, and the OnSIDES file loader.
//!
//! The allopurinol label is a real cached OpenFDA response, trimmed (see
//! `a_live_verification_checks_every_pair_once_and_offline.rs`).

use chrono::{DateTime, TimeZone, Utc};
use dr_core::PhenotypeFamily;
use dr_core::candidate::SafetyVerdict;
use dr_core::provenance::{DbSource, Provenance};
use dr_layer1::{CaseInput, MolecularConsequence, Zygosity};
use dr_layer3::direction::{
    DirectionError, OnSidesLibrary, derive_phenotype_families, evaluate_safety_direction,
};
use dr_sources::openfda::{OpenFdaLabel, parse_best_label};
use dr_sources::pubtator::{Relation, RelationType};

const ALLOPURINOL_LABEL: &str = include_str!("fixtures/openfda/allopurinol.json");

fn when() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 30, 0, 0, 0).unwrap()
}

fn allopurinol() -> (OpenFdaLabel, Provenance) {
    let lbl = parse_best_label(ALLOPURINOL_LABEL)
        .expect("parses")
        .expect("one record");
    let id = lbl.id.clone();
    (lbl, Provenance::database(DbSource::OpenFda, id, when()))
}

fn rel(relation: RelationType, source: &str, target: &str, publications: u32) -> Relation {
    Relation {
        relation,
        source: source.into(),
        target: target.into(),
        publications,
    }
}

fn check(label: Option<&(OpenFdaLabel, Provenance)>, relations: &[Relation]) -> SafetyVerdict {
    evaluate_safety_direction(
        "Allopurinol",
        "CDKL2",
        None,
        &["seizure".to_string()],
        label,
        relations,
        &OnSidesLibrary::default(),
        when(),
    )
}

#[test]
fn edges_that_are_not_cause_or_name_no_disease_or_no_hazard_are_ignored() {
    let label = allopurinol();
    let relations = [
        rel(
            RelationType::Associate,
            "@CHEMICAL_Allopurinol",
            "@DISEASE_Seizures",
            40,
        ),
        rel(
            RelationType::Cause,
            "@CHEMICAL_Allopurinol",
            "@CHEMICAL_Oxypurinol",
            40,
        ),
        rel(
            RelationType::Cause,
            "@CHEMICAL_Allopurinol",
            "@DISEASE_Stevens_Johnson_Syndrome",
            40,
        ),
    ];
    let v = check(Some(&label), &relations);
    assert!(v.direction_check_passed, "{:?}", v.flags);
    assert!(
        v.supporting
            .iter()
            .all(|e| !e.id.as_str().starts_with("pubtator-cause")),
        "{:?}",
        v.supporting
    );
}

#[test]
fn a_disease_on_either_side_of_a_cause_edge_is_read() {
    // Without a label, any matching CAUSE edge fails the check: there is no
    // read label to weigh it against.
    let reversed = rel(
        RelationType::Cause,
        "@DISEASE_Seizures",
        "@CHEMICAL_Allopurinol",
        3,
    );
    let v = check(None, std::slice::from_ref(&reversed));
    assert!(!v.direction_check_passed);
    let edge = v
        .supporting
        .iter()
        .find(|e| e.id.as_str().starts_with("pubtator-cause"))
        .expect("the edge is recorded as supporting evidence");
    assert_eq!(edge.object, "@DISEASE_Seizures");
    assert!(
        edge.provenance
            .citation()
            .contains("@DISEASE_Seizures|cause|@CHEMICAL_Allopurinol"),
        "{}",
        edge.provenance.citation()
    );
}

#[test]
fn a_thinly_supported_edge_does_not_overturn_a_label_that_was_read_clean() {
    // Below 10 publications, a CAUSE edge against a label that passed is
    // recorded, not decisive. At 10 it decides.
    let label = allopurinol();
    let thin = rel(
        RelationType::Cause,
        "@CHEMICAL_Allopurinol",
        "@DISEASE_Seizures",
        9,
    );
    let v = check(Some(&label), std::slice::from_ref(&thin));
    assert!(v.direction_check_passed);
    assert!(
        v.supporting
            .iter()
            .any(|e| e.id.as_str().starts_with("pubtator-cause"))
    );

    let strong = Relation {
        publications: 10,
        ..thin
    };
    let v = check(Some(&label), &[strong]);
    assert!(!v.direction_check_passed);
}

fn named(disease_name: &str) -> CaseInput {
    CaseInput {
        case_id: "by-name".into(),
        disease_name: disease_name.into(),
        disease_id: None,
        gene_symbol: "GENE1".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::DeletionNoTranscript,
        zygosity: Zygosity::Heterozygous,
        sex: None,
        target_tissues: vec![],
        phenotypes_hpo: vec![],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    }
}

#[test]
fn a_case_with_only_a_disease_name_still_derives_its_family() {
    // The weakest signal, and the only one a case with no HPO terms and no
    // tissue carries.
    assert_eq!(
        derive_phenotype_families(&named("Young-onset Parkinson disease")),
        vec![PhenotypeFamily::Parkinsonism]
    );
    assert_eq!(
        derive_phenotype_families(&named("Hereditary antithrombin deficiency")),
        vec![PhenotypeFamily::Thrombosis]
    );
    // Asserted as membership: every cardiomyopathy name also contains
    // "myopath", which the skeletal-myopathy name test reads.
    assert!(
        derive_phenotype_families(&named("Dilated cardiomyopathy 1A"))
            .contains(&PhenotypeFamily::Cardiomyopathy)
    );
    assert_eq!(derive_phenotype_families(&named("an inert name")), vec![]);
}

#[test]
fn an_onsides_file_that_cannot_be_read_or_parsed_says_which_and_where() {
    let dir = std::env::temp_dir().join(format!("dr-l3-onsides-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let missing = dir.join("absent.yaml");
    let err = OnSidesLibrary::from_yaml_file(&missing).unwrap_err();
    assert!(matches!(err, DirectionError::Io { .. }), "{err:?}");
    assert!(err.to_string().contains("absent.yaml"), "{err}");

    let malformed = dir.join("malformed.yaml");
    std::fs::write(&malformed, "entries: [ {ingredient: 1, \n").unwrap();
    let err = OnSidesLibrary::from_yaml_file(&malformed).unwrap_err();
    assert!(matches!(err, DirectionError::Yaml { .. }), "{err:?}");
    assert!(err.to_string().contains("malformed.yaml"), "{err}");

    let _ = std::fs::remove_dir_all(&dir);
}
