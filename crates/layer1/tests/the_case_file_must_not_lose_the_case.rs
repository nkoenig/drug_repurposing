//! `D-044` — the input contract was discarding part of the case.
//!
//! `D-042` was information the case files carried and the code never read.
//! This is one step further upstream: information the referring document
//! carried and the case file never admitted. The Stage 4 blinded run packet
//! states the CDKL5 anchor patient with nine HPO accessions, an age at onset
//! and seven failed antiepileptics; `cases/cdkl5_n1.yaml` held three
//! accessions and nothing else.
//!
//! Three of the six missing terms — constipation, sleep disturbance, drooling
//! — are quality-of-life targets this project explicitly treats as in scope.
//! With no term for them the pipeline could not propose a GI or sleep
//! candidate for this patient however good the evidence was. That is a ceiling
//! on what the system can say, imposed by a file, and invisible from inside
//! the pipeline.
//!
//! These tests pin the anchor case against silently shrinking again.

use dr_core::PhenotypeFamily;
use dr_layer1::CaseInput;

fn anchor() -> CaseInput {
    CaseInput::from_yaml_file("../../cases/cdkl5_n1.yaml")
        .expect("the CDKL5 anchor case must parse")
}

#[test]
fn the_anchor_case_carries_every_phenotype_the_referring_document_states() {
    let c = anchor();
    assert_eq!(
        c.phenotypes_hpo.len(),
        9,
        "the packet states nine HPO accessions; dropping any is a ceiling on what we can propose"
    );

    // Named individually rather than counted, so a swap is caught too.
    for hpo in [
        "HP:0011097", // epileptic spasms
        "HP:0001344", // absent speech development
        "HP:0001290", // generalized hypotonia
        "HP:0012758", // neurodevelopmental delay
        "HP:0000505", // visual impairment
        "HP:0002019", // constipation
        "HP:0002360", // sleep disturbance
        "HP:0002307", // drooling
        "HP:0002371", // loss of ability to walk
    ] {
        assert!(
            c.phenotypes_hpo.iter().any(|p| p.starts_with(hpo)),
            "{hpo} is missing from the anchor case"
        );
    }
}

#[test]
fn the_specific_seizure_term_derives_the_seizure_family() {
    // The blind spot this change found. `HP:0011097` (epileptic spasms) was
    // not in `PhenotypeFamily`'s table, so a case written the way a clinician
    // writes it -- the specific term, not the generic `HP:0001250` -- derived
    // **no seizure family at all**, and the Slot 4 hazard scan would then run
    // with an empty keyword list and fail closed on a label it never read.
    // That is `D-020`'s defect reached by a different route.
    assert_eq!(
        PhenotypeFamily::from_hpo("HP:0011097"),
        Some(PhenotypeFamily::Seizure)
    );

    // And the anchor case exercises that path, because its seizure term is
    // now the specific one. If someone re-generalises the case file this still
    // passes; if someone removes `HP:0011097` from the family table it fails.
    let c = anchor();
    assert!(
        c.phenotypes_hpo
            .iter()
            .filter_map(|p| PhenotypeFamily::from_hpo(p.split_whitespace().next().unwrap_or(p)))
            .any(|f| f == PhenotypeFamily::Seizure),
        "the CDKL5 anchor must derive the seizure family, or Slot 4 is unevaluable for it"
    );
}

#[test]
fn onset_and_prior_treatments_are_carried_even_though_nothing_reads_them_yet() {
    // Carried-not-read is deliberate and is the point: information discarded
    // at the input boundary can never be recovered downstream, so the file
    // records it now and a later stage can read it. `age_at_onset` is what a
    // developmental window resolves from, and a basal expression profile with
    // no window is matched to the wrong life stage with nothing saying so.
    let c = anchor();
    assert!(
        c.age_at_onset.is_some(),
        "the packet states onset at ~20 days of life"
    );
    assert_eq!(
        c.prior_treatments.len(),
        7,
        "seven antiepileptics have already failed for this patient"
    );

    // Names, not accessions, and that is not an oversight: only two of the
    // seven resolve to a single-ingredient label in the OpenFDA cache, and
    // inventing RxCUIs for the rest is the fabrication CLAUDE.md forbids.
    // Invariant 3 applies the moment anything reads this field.
    assert!(
        c.current_medications_rxnorm.is_empty(),
        "unresolved drug names must not be parked in an accession-typed field"
    );
    for name in ["levetiracetam", "vigabatrin", "cannabidiol"] {
        assert!(
            c.prior_treatments.iter().any(|t| t == name),
            "{name} is missing from prior treatments"
        );
    }
}

#[test]
fn the_anchor_still_states_its_tissues_and_its_variant() {
    // Guards against an enrichment that adds fields and quietly drops the ones
    // Layer 1 actually gates on.
    let c = anchor();
    assert_eq!(c.gene_symbol, "CDKL5");
    assert_eq!(c.target_tissues.len(), 3);
    assert!(c.variant_hgvs.is_some());
    assert_eq!(c.disease_id.as_deref(), Some("MONDO:0010396"));
}
