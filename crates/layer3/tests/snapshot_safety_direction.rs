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
//! `D-034` added the second half of the same defect: a *missing label* was
//! skipped silently, so Slot 4 reported a pass on a label it never read. That
//! is why the real drugs below carry a hand-built label — a fixture, not a
//! fetch, so the test stays offline — and why one case carries none.
//!
//! Runs offline. The label fixtures are literals and the OnSIDES builtin
//! library and PubTator relation path are deterministic, so no network and no
//! cache are involved.

use chrono::{DateTime, TimeZone, Utc};
use dr_core::candidate::SafetyVerdict;
use dr_core::provenance::{DbSource, Provenance};
use dr_layer3::direction::{OnSidesLibrary, evaluate_safety_direction};
use dr_sources::openfda::OpenFdaLabel;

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

/// A marketed drug's SPL label, as a fixture. `boxed` is the drug's real boxed
/// warning where it has one; an empty list is a label with none, which is a
/// different thing from no label at all.
fn label(compound: &str, boxed: &[&str]) -> (OpenFdaLabel, Provenance) {
    let id = format!("lbl-{}", compound.to_ascii_lowercase());
    (
        OpenFdaLabel {
            id: id.clone(),
            // `primary_name()` reads this; without it the snapshot says
            // "unknown" and a real defect in label resolution would be
            // indistinguishable from an under-specified fixture.
            openfda: dr_sources::openfda::OpenFdaBlock {
                generic_name: vec![compound.to_ascii_uppercase()],
                ..Default::default()
            },
            boxed_warning: boxed.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        },
        Provenance::database(DbSource::OpenFda, id, fixed_date()),
    )
}

/// `label: None` means the label was never retrieved, which blocks Slot 4
/// (`D-034`). Every compound that really has a label is given one.
fn verdict(
    compound: &str,
    target: &str,
    hazards: &[String],
    label: Option<&(OpenFdaLabel, Provenance)>,
) -> SafetyVerdict {
    evaluate_safety_direction(
        compound,
        target,
        None,
        hazards,
        label,
        &[],
        &OnSidesLibrary::builtin(),
        fixed_date(),
    )
}

#[test]
fn safety_direction_verdicts() {
    let epilepsy = epilepsy_hazards();
    let myopathy = myopathy_hazards();

    let cloz = label("Clozapine", &["WARNING: SEIZURE AND MYOCARDITIS"]);
    let allo = label("Allopurinol", &[]);
    let pen = label("Penicillamine", &[]);
    let met = label("Metformin", &["WARNING: LACTIC ACIDOSIS"]);
    let sevo = label("Sevoflurane", &[]);

    let cases = vec![
        // Must fail: clozapine lowers the seizure threshold, and the disease
        // being treated is an epileptic encephalopathy.
        (
            "clozapine / CDKL2 / epilepsy",
            verdict("Clozapine", "CDKL2", &epilepsy, Some(&cloz)),
        ),
        // Must pass: the anchor result the whole project reports. It passes on
        // a label that was read and holds no seizure hazard — not on a label
        // that was never fetched, which is what this case used to assert.
        (
            "allopurinol / CDKL2 / epilepsy",
            verdict("Allopurinol", "CDKL2", &epilepsy, Some(&allo)),
        ),
        // Must fail: penicillamine causes a drug-induced myopathy. Its label
        // here is clean, so the failure comes from OnSIDES, which is the point.
        (
            "penicillamine / ADSS2 / myopathy",
            verdict("Penicillamine", "ADSS2", &myopathy, Some(&pen)),
        ),
        // Must pass: the second anchor. Lactic acidosis is a real boxed warning
        // and not a myopathy hazard, so it is reported as a caution without
        // failing the phenotype direction.
        (
            "metformin / ADSS2 / myopathy",
            verdict("Metformin", "ADSS2", &myopathy, Some(&met)),
        ),
        // `D-020`: no hazard keywords derive, so the check tested nothing. It
        // must block the slot rather than clear the compound, and must not
        // record reassurance drawn from an empty query. The label is supplied
        // so that the empty keyword list is the only reason it fails.
        (
            "sevoflurane / RYR1 / no derivable hazards",
            verdict("Sevoflurane", "RYR1", &[], Some(&sevo)),
        ),
        // `D-034`: the mirror case. Hazard keywords derive fine, but no label
        // was retrieved, so nothing was scanned. Observed for real —
        // `BRD-A32241587` was emitted as a four-slot candidate with
        // `direction_check_passed=true` and four Slot 4 source tags that were
        // all PubTator *gene* relations. It is a screening-library identifier,
        // so no label exists and none ever will.
        (
            "BRD-A32241587 / CYP27B1 / no label retrieved",
            verdict("BRD-A32241587", "CYP27B1", &epilepsy, None),
        ),
    ];

    insta::assert_yaml_snapshot!(cases);
}
