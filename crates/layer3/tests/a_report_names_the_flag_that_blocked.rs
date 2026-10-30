//! `D-042`: the reason a candidate was withheld must be a flag that blocked it.
//!
//! Slot 4's gate was right and its report was wrong. `SafetyVerdict.flags` was
//! `Vec<String>` — one flat list — and the withheld report quoted
//! `flags.first()` as the explanation for a failure. That worked by luck while
//! every flag in the list was a hazard. `D-039` then added **discounted**
//! matches to the same list (`OQ-20`: a label naming the phenotype it treats),
//! and clozapine's report started reading:
//!
//! > direction check FAILED: OpenFDA warnings_and_cautions on CLOZAPINE names
//! > "seizure", which CLOZAPINE is indicated for; treated as the clinical
//! > setting, not a hazard (OQ-20)
//!
//! A failure explained by the one match explicitly held not to be a hazard,
//! while the `boxed_warning` that actually failed it was never mentioned. No
//! metric moved — emission was correctly blocked throughout — but a reader
//! auditing the abstention would conclude Slot 4 had passed. That is `D-035`'s
//! shape in the reporting layer, and the third time in this project that a
//! correct check has been garbled on the way to the reader.
//!
//! These tests pin the two halves of the fix: the kind travels with the flag,
//! and the explanation is drawn from the flags that block.

use chrono::{DateTime, TimeZone, Utc};
use dr_core::candidate::{SafetyFlag, SafetyFlagKind, SafetyVerdict};
use dr_core::provenance::{DbSource, Provenance};
use dr_layer3::direction::{OnSidesLibrary, evaluate_safety_direction};
use dr_sources::openfda::OpenFdaLabel;

fn fixed_date() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 30, 0, 0, 0).unwrap()
}

fn label(json: &str) -> (OpenFdaLabel, Provenance) {
    let lbl: OpenFdaLabel = serde_json::from_str(json).expect("deserialize");
    let id = lbl.id.clone();
    (
        lbl,
        Provenance::database(DbSource::OpenFda, id, fixed_date()),
    )
}

fn verdict(compound: &str, hazards: &[&str], lbl: &(OpenFdaLabel, Provenance)) -> SafetyVerdict {
    let hz: Vec<String> = hazards.iter().map(|s| s.to_string()).collect();
    evaluate_safety_direction(
        compound,
        "CDKL2",
        None,
        &hz,
        Some(lbl),
        &[],
        &OnSidesLibrary::builtin(),
        fixed_date(),
    )
}

/// Real clozapine text: the hazard is in `boxed_warning`, and the indication
/// section names seizure as a risk of use, which is what makes the discounted
/// match fire at the same time.
fn clozapine() -> (OpenFdaLabel, Provenance) {
    label(
        r#"{
          "id": "lbl-clozapine",
          "openfda": {"generic_name": ["CLOZAPINE"]},
          "boxed_warning": ["WARNING: SEVERE NEUTROPENIA; ORTHOSTATIC HYPOTENSION, BRADYCARDIA, AND SYNCOPE; SEIZURE; MYOCARDITIS"],
          "warnings_and_cautions": ["5.4 Seizures Seizure has been estimated to occur in association with clozapine use at a cumulative incidence at one year of approximately 5%."],
          "indications_and_usage": ["Clozapine is indicated for treatment-resistant schizophrenia. Because of the risks of severe neutropenia and of seizure associated with its use, clozapine should be used only in patients who have failed standard treatment."]
        }"#,
    )
}

#[test]
fn the_clozapine_failure_is_explained_by_the_boxed_warning_not_the_discounted_match() {
    let lbl = clozapine();
    let v = verdict("Clozapine", &["seizure"], &lbl);

    assert!(!v.direction_check_passed, "clozapine must fail Slot 4");

    // Precondition: both flags really are present, and the discounted one is
    // FIRST. Without this the test would pass for the wrong reason the moment
    // the ordering changed.
    assert!(
        v.flags.len() >= 2,
        "expected a discounted match and a hazard: {:?}",
        v.flags
    );
    assert_eq!(
        v.flags[0].kind,
        SafetyFlagKind::DiscountedClinicalSetting,
        "the discounted match is still the first flag, which is why reading \
         positionally was wrong: {:?}",
        v.flags
    );

    let why = v.failure_reason().expect("a failed check has a reason");
    assert!(
        why.contains("boxed_warning"),
        "the reason must name the regulatory prohibition that blocked it: {why:?}"
    );
    assert!(
        !why.contains("treated as the clinical setting"),
        "the reason must never be the match that was explicitly discounted: {why:?}"
    );
}

#[test]
fn a_discounted_match_is_reported_and_never_blocks() {
    // Dantrolene, the antidote: hazard term in `warnings`, and its own
    // indication names it. The flag is kept (`D-039`: reported, never dropped)
    // and the check passes, which is the combination that broke the report.
    let lbl = label(
        r#"{
          "id": "lbl-dantrolene",
          "openfda": {"generic_name": ["DANTROLENE SODIUM"]},
          "warnings": ["The combination of Dantrolene Sodium and calcium channel blockers is not recommended during the management of malignant hyperthermia."],
          "indications_and_usage": ["Dantrolene sodium is indicated for the management of the fulminant hypermetabolism of skeletal muscle characteristic of malignant hyperthermia crises."]
        }"#,
    );
    let v = verdict("Dantrolene", &["malignant hyperthermia"], &lbl);

    assert!(v.direction_check_passed, "the treatment is not a trigger");
    assert_eq!(v.flags.len(), 1, "the match is visible: {:?}", v.flags);
    assert_eq!(v.flags[0].kind, SafetyFlagKind::DiscountedClinicalSetting);
    assert!(!v.flags[0].blocks());
    assert_eq!(
        v.failure_reason(),
        None,
        "a passing check has no failure to explain, and asking for one must \
         not manufacture a reason out of a discounted flag"
    );
}

#[test]
fn an_informational_boxed_warning_does_not_become_a_failure_reason() {
    // Metformin's lactic-acidosis boxed warning is real and is not a myopathy
    // hazard. It is printed and it does not block — so Slot 4 passes with a
    // flag present, same shape as dantrolene, different kind.
    let lbl = label(
        r#"{
          "id": "lbl-metformin",
          "openfda": {"generic_name": ["METFORMIN"]},
          "boxed_warning": ["WARNING: LACTIC ACIDOSIS. Postmarketing cases of metformin-associated lactic acidosis have resulted in death."]
        }"#,
    );
    let v = verdict("Metformin", &["myopathy", "rhabdomyolysis"], &lbl);

    assert!(v.direction_check_passed);
    assert_eq!(v.flags.len(), 1);
    assert_eq!(v.flags[0].kind, SafetyFlagKind::Informational);
    assert_eq!(v.failure_reason(), None);
}

#[test]
fn an_unevaluated_check_blocks_and_says_which_kind_of_nothing_it_found() {
    // `D-034`: no label retrieved. This blocks, but it is a claim about our
    // retrieval and not about the drug, so it is its own kind rather than a
    // hazard — a reader must not come away thinking the label named a hazard.
    let hz = ["seizure".to_string()];
    let v = evaluate_safety_direction(
        "BRD-A32241587",
        "CDKL2",
        None,
        &hz,
        None,
        &[],
        &OnSidesLibrary::builtin(),
        fixed_date(),
    );
    assert!(!v.direction_check_passed);
    assert!(
        v.flags
            .iter()
            .any(|f| f.kind == SafetyFlagKind::CheckNotPerformed),
        "{:?}",
        v.flags
    );
    assert!(
        v.flags
            .iter()
            .all(|f| f.kind != SafetyFlagKind::BlockingHazard),
        "nothing was read, so nothing can be a hazard: {:?}",
        v.flags
    );
    let why = v.failure_reason().expect("a failed check has a reason");
    assert!(why.contains("NOT EVALUATED"), "{why:?}");
}

#[test]
fn the_flag_list_and_the_boolean_always_tell_the_same_story() {
    // The invariant that would have caught `D-042` on the day it was written:
    // a failed check has at least one blocking flag and a passing one has
    // none. Checked across every verdict shape this slot produces.
    let cloz = clozapine();
    let dant = label(
        r#"{"id":"d","openfda":{"generic_name":["DANTROLENE SODIUM"]},
            "warnings":["during the management of malignant hyperthermia"],
            "indications_and_usage":["indicated for malignant hyperthermia"]}"#,
    );
    let clean = label(r#"{"id":"a","openfda":{"generic_name":["ALLOPURINOL"]}}"#);

    let verdicts = vec![
        ("clozapine", verdict("Clozapine", &["seizure"], &cloz)),
        (
            "dantrolene",
            verdict("Dantrolene", &["malignant hyperthermia"], &dant),
        ),
        ("allopurinol", verdict("Allopurinol", &["seizure"], &clean)),
        ("no hazard vocabulary", verdict("Allopurinol", &[], &clean)),
    ];

    for (name, v) in &verdicts {
        assert!(
            v.flags_and_verdict_agree(),
            "{name}: direction_check_passed={} but blocking flags {:?}",
            v.direction_check_passed,
            v.blocking_flags().collect::<Vec<_>>()
        );
        assert_eq!(
            v.failure_reason().is_some(),
            !v.direction_check_passed,
            "{name}: a reason exists exactly when the check failed"
        );
    }
}

#[test]
fn only_two_kinds_block_and_the_rest_are_reported_without_blocking() {
    // The classification is the load-bearing part, so it is asserted directly
    // rather than inferred from the cases above.
    for kind in [
        SafetyFlagKind::BlockingHazard,
        SafetyFlagKind::CheckNotPerformed,
    ] {
        assert!(kind.blocks(), "{kind:?} is a reason Slot 4 did not pass");
    }
    for kind in [
        SafetyFlagKind::DiscountedClinicalSetting,
        SafetyFlagKind::TargetCeiling,
        SafetyFlagKind::Informational,
    ] {
        assert!(!kind.blocks(), "{kind:?} is reported, not blocking");
    }

    // And a verdict whose boolean disagrees with its flags is detectable.
    let inconsistent = SafetyVerdict {
        risk: dr_core::candidate::RiskTier::High,
        flags: vec![SafetyFlag::discounted("a discounted match")],
        direction_check_passed: false,
        supporting: vec![],
    };
    assert!(
        !inconsistent.flags_and_verdict_agree(),
        "a failure with no blocking flag is a defect, and must be visible as one"
    );
    assert!(
        inconsistent
            .failure_reason()
            .expect("still returns something")
            .contains("the reason is missing, not absent"),
        "it must say the reason is missing rather than quote the discounted flag"
    );
}
