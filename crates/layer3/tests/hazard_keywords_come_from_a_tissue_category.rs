//! `OQ-19`, second half: the gate that decides whether Slot 4 is *evaluable*
//! was comparing tissue as a string.
//!
//! `derive_phenotype_hazard_keywords` tested `tissues.contains("brain")` and
//! `contains("muscle")` on the joined raw labels. Invariant 6 forbids exactly
//! that, and `D-032` fixed the Slot 3 gate while missing this one — the more
//! dangerous of the two, because an empty keyword list makes Slot 4 fail closed
//! on a drug whose label it never read (`D-020`), and a *wrong* keyword list
//! makes it pass one it read with the wrong words.
//!
//! These tests pin the contract between the case files and the hazard gate: the
//! spellings the repo's own cases actually use must derive the family they mean.
//! A substring test passed the first two of these and failed the third and
//! fourth.

use dr_layer1::{CaseInput, MolecularConsequence, Zygosity};
use dr_layer3::direction::derive_phenotype_hazard_keywords;

/// Only the tissue list varies; nothing else may contribute a keyword, or the
/// test would pass for the wrong reason. In particular the disease name and
/// gene symbol are deliberately inert, and `phenotypes_hpo` is empty so the
/// HPO branch cannot supply the family the tissue branch is being tested for.
fn case_with_tissues(tissues: &[&str]) -> CaseInput {
    CaseInput {
        case_id: "oq19-tissue".into(),
        disease_name: "an inert disease name".into(),
        disease_id: None,
        gene_symbol: "XYZ1".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::DeletionNoTranscript,
        zygosity: Zygosity::Heterozygous,
        sex: None,
        target_tissues: tissues.iter().map(|s| s.to_string()).collect(),
        phenotypes_hpo: vec![],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    }
}

fn kws(tissues: &[&str]) -> Vec<String> {
    derive_phenotype_hazard_keywords(&case_with_tissues(tissues))
}

#[test]
fn every_gtex_spelling_the_case_files_use_derives_its_family() {
    // Enumerated from `cases/*.yaml` and `bench/cases/*.yaml` on 2026-10-30.
    for t in [
        "Brain_Cortex",
        "Brain_Hippocampus",
        "Brain_Frontal_Cortex_BA9",
    ] {
        let k = kws(&[t]);
        assert!(
            k.iter().any(|w| w == "seizure"),
            "{t} is a brain tissue and must derive the seizure family, got {k:?}"
        );
        assert!(
            !k.iter().any(|w| w == "myopathy"),
            "{t} must not derive the myopathy family, got {k:?}"
        );
    }

    let k = kws(&["Muscle_Skeletal"]);
    assert!(
        k.iter().any(|w| w == "myopathy") && k.iter().any(|w| w == "rhabdomyolysis"),
        "Muscle_Skeletal must derive the myopathy family, got {k:?}"
    );
    assert!(
        !k.iter().any(|w| w == "seizure"),
        "Muscle_Skeletal must not derive the seizure family, got {k:?}"
    );
}

#[test]
fn a_vocabulary_that_is_not_gtex_classifies_the_same_way() {
    // The whole point of invariant 6. LINCS writes `central nervous system`;
    // `"central nervous system".contains("brain")` is false forever, so under
    // the old substring test this case derived **no keywords at all** and Slot 4
    // would have failed closed on every compound in it.
    let k = kws(&["central nervous system"]);
    assert!(
        k.iter().any(|w| w == "seizure"),
        "a LINCS-spelled CNS tissue must derive the seizure family, got {k:?}"
    );
}

#[test]
fn cardiac_tissue_does_not_derive_myopathy_keywords() {
    // `"heart_left_ventricle".contains("muscle")` is false, so this one was
    // already right by accident; `"cardiac muscle".contains("muscle")` is true,
    // so it was wrong for any vocabulary that spells it that way. `D-032` found
    // the same conflation in the Slot 3 gate: heart folded into skeletal muscle.
    for t in ["Heart_Left_Ventricle", "cardiac muscle", "heart"] {
        let k = kws(&[t]);
        assert!(
            !k.iter().any(|w| w == "myopathy"),
            "{t} is cardiac, not skeletal muscle, and must not derive the \
             myopathy family, got {k:?}"
        );
    }
}

#[test]
fn the_adss1_anchor_derives_myopathy_from_its_real_tissue_list() {
    // `cases/adss1.yaml` carries both, and the myopathy family has to survive
    // the presence of a second, cardiac tissue.
    let k = kws(&["Muscle_Skeletal", "Heart_Left_Ventricle"]);
    assert!(
        k.iter().any(|w| w == "myopathy"),
        "the ADSS1 anchor's tissue list must derive the myopathy family, got {k:?}"
    );
}

#[test]
fn an_unrecognised_tissue_derives_nothing_and_says_so_by_omission() {
    // Not a silent pass: an empty keyword list is what makes Slot 4 report
    // `Unfilled` rather than a pass (`D-020`). This asserts the failing-closed
    // precondition still holds, so a tissue we cannot classify cannot be
    // mistaken for one that carries no hazard.
    let k = kws(&["Adrenal_Gland"]);
    assert!(
        k.is_empty(),
        "an unmatched tissue category must derive no keywords rather than a \
         plausible-looking set, got {k:?}"
    );

    // `muscle` bare is `TooCoarse`, not `SkeletalMuscle`: "we know this term and
    // it is not specific enough" is a different claim from "this is skeletal
    // muscle", and only the typed vocabulary can tell them apart. The old
    // substring test read it as skeletal muscle.
    assert!(
        kws(&["muscle"]).is_empty(),
        "a too-coarse tissue term must not be promoted to a specific category"
    );
}

#[test]
fn no_tissue_string_comparison_survives_in_the_hazard_gate() {
    // The house guard pattern (`D-028`, `D-033`, `D-037`): the specific shape
    // of this bug must not come back under another name.
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/direction.rs"))
        .expect("read crates/layer3/src/direction.rs");

    // `D-039` moved tissue classification into `derive_phenotype_families`,
    // which `derive_phenotype_hazard_keywords` now delegates to. Scan the
    // function that does the work, or this guard passes by looking in the
    // wrong place.
    let start = src
        .find("pub fn derive_phenotype_families")
        .expect("derive_phenotype_families still exists");
    let whole = &src[start..start + src[start..].find("\n}\n").expect("function has an end")];

    // Code only. The comments in this function quote the banned forms in order
    // to explain why they are banned, and a guard that cannot tell a comment
    // from a comparison would forbid writing that down.
    let body: String = whole
        .lines()
        .map(|l| match l.find("//") {
            Some(i) => &l[..i],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n");

    for banned in [
        r#"contains("brain")"#,
        r#"contains("muscle")"#,
        r#"contains("nerve")"#,
        r#"contains("heart")"#,
        "target_tissues.join",
    ] {
        assert!(
            !body.contains(banned),
            "`{banned}` is a tissue string comparison, which invariant 6 forbids. \
             Use dr_core::tissue::classify and match on a Tissue category."
        );
    }

    assert!(
        body.contains("tissue::classify"),
        "the hazard gate must classify tissue through the single vocabulary"
    );

    // And the keyword list must be derived from the families rather than
    // rebuilt alongside them, or the two can disagree.
    let kw_start = src
        .find("pub fn derive_phenotype_hazard_keywords")
        .expect("derive_phenotype_hazard_keywords still exists");
    let kw_body =
        &src[kw_start..kw_start + src[kw_start..].find("\n}\n").expect("function has an end")];
    assert!(
        kw_body.contains("derive_phenotype_families"),
        "hazard keywords must come from the families, not a second list"
    );
}
