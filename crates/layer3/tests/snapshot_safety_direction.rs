//! Snapshot of Slot 4, the safety direction check.
//!
//! This slot had a defect that `D-020` records: with no derivable hazard
//! keyword it reported a *pass* having searched for nothing, so sevoflurane
//! came back clean for malignant hyperthermia. The unit tests assert the
//! individual verdicts; this file pins the whole shape of the output, because
//! the defect was not in a verdict but in what the verdict was built from —
//! an `Evidence` record reading "found no warning for `[]`" that looked like
//! clearance to anything consuming it downstream.
//!
//! Runs offline. `openfda_label: None` exercises the OnSIDES builtin library
//! and the PubTator relation path, both deterministic, so no network and no
//! cache are involved.

use chrono::{DateTime, TimeZone, Utc};
use dr_core::candidate::SafetyVerdict;
use dr_layer3::direction::{OnSidesLibrary, evaluate_safety_direction};

fn fixed_date() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 22, 0, 0, 0).unwrap()
}

fn epilepsy_hazards() -> Vec<String> {
    [
        "seizure",
        "convulsion",
        "epilep",
        "status epilepticus",
        "encephalopathy",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn myopathy_hazards() -> Vec<String> {
    [
        "myopathy",
        "rhabdomyolysis",
        "myasthenia",
        "polymyositis",
        "myositis",
        "muscle necrosis",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn verdict(compound: &str, target: &str, hazards: &[String]) -> SafetyVerdict {
    evaluate_safety_direction(
        compound,
        target,
        None,
        hazards,
        None,
        &[],
        &OnSidesLibrary::builtin(),
        fixed_date(),
    )
}

#[test]
fn safety_direction_verdicts() {
    let epilepsy = epilepsy_hazards();
    let myopathy = myopathy_hazards();

    let cases = vec![
        // Must fail: clozapine lowers the seizure threshold, and the disease
        // being treated is an epileptic encephalopathy.
        (
            "clozapine / CDKL2 / epilepsy",
            verdict("Clozapine", "CDKL2", &epilepsy),
        ),
        // Must pass: the anchor result the whole project reports.
        (
            "allopurinol / CDKL2 / epilepsy",
            verdict("Allopurinol", "CDKL2", &epilepsy),
        ),
        // Must fail: penicillamine causes a drug-induced myopathy.
        (
            "penicillamine / ADSS2 / myopathy",
            verdict("Penicillamine", "ADSS2", &myopathy),
        ),
        // Must pass: the second anchor.
        (
            "metformin / ADSS2 / myopathy",
            verdict("Metformin", "ADSS2", &myopathy),
        ),
        // `D-020`: no hazard keywords derive, so the check tested nothing. It
        // must block the slot rather than clear the compound, and must not
        // record reassurance drawn from an empty query.
        (
            "sevoflurane / RYR1 / no derivable hazards",
            verdict("Sevoflurane", "RYR1", &[]),
        ),
    ];

    insta::assert_yaml_snapshot!(cases);
}
