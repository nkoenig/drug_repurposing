//! `D-056`, closing `OQ-18`'s scope half: a drug approved abroad is a drug.
//!
//! Before this, the approval gate resolved only against OpenFDA SPL labels, so
//! a medicine approved outside the US landed in `Unresolved` — whose own
//! rejection reason says it "may not be a drug at all". For imeglimin, which
//! is approved in Japan and already appears in Engine L's ADSS1 literature
//! hits, that was simply false.
//!
//! The decision was to admit non-US approvals **to emission**, which makes the
//! separation of the two questions load-bearing: `is_approved()` answers "did
//! the FDA approve this" and `is_emittable()` answers "does invariant 7 permit
//! emitting it". `D-034` is the record of what happened when two questions
//! shared one method.

use dr_core::compound::{CompoundAccession, NonUsJurisdiction, RegulatoryStatus};

fn eu(product: &str, number: &str, inn: &str) -> RegulatoryStatus {
    RegulatoryStatus::ApprovedOutsideUs {
        jurisdiction: NonUsJurisdiction::EuropeanUnion,
        product_name: product.to_string(),
        matched_inn: inn.to_string(),
        accession: CompoundAccession::ema_product(number).expect("a human EMA number"),
    }
}

#[test]
fn an_ema_product_number_is_human_only_by_construction() {
    assert!(CompoundAccession::ema_product("EMEA/H/C/005825").is_ok());
    // Case and surrounding space are normalised, not identity.
    let a = CompoundAccession::ema_product("  emea/h/c/005825 ").unwrap();
    assert_eq!(a.value(), "EMEA/H/C/005825");
    assert_eq!(a.vocabulary(), "EMA product number");

    // A veterinary authorisation must not become a candidate's identity.
    assert!(
        CompoundAccession::ema_product("EMEA/V/C/000123").is_err(),
        "400 of the 2,759 EMA product numbers are veterinary"
    );
    for bad in ["", "EMEA/H/C/", "EMEA/H/C/abc", "005825", "EMEA/H/A/005825"] {
        assert!(
            CompoundAccession::ema_product(bad).is_err(),
            "{bad:?} must not parse"
        );
    }
}

#[test]
fn an_eu_approval_is_emittable_and_is_not_an_fda_approval() {
    let s = eu("Ztalmy", "EMEA/H/C/005825", "ganaxolone");
    assert!(s.is_emittable(), "D-056 admits it to emission");
    assert!(
        !s.is_approved(),
        "is_approved() must keep meaning FDA-approved; widening it would have \
         silently changed Engine P's weighting and the benchmark's eligible population"
    );
    assert!(
        s.rejection_reason().is_none(),
        "the emission gate reads rejection_reason(), so None is what admits it"
    );
    assert_eq!(s.jurisdiction(), Some(NonUsJurisdiction::EuropeanUnion));
    assert!(
        s.accession().is_some(),
        "invariant 7: it holds an accession"
    );
}

#[test]
fn the_summary_tells_a_clinician_the_fda_has_not_approved_it() {
    let s = eu("Ztalmy", "EMEA/H/C/005825", "ganaxolone");
    let text = s.summary();
    assert!(text.contains("NOT FDA-approved"), "{text}");
    assert!(text.contains("European Union"), "{text}");
    assert!(text.contains("EMA"), "{text}");
    assert!(text.contains("Ztalmy"), "{text}");
    assert!(
        text.contains("ganaxolone"),
        "the substance, not only the brand: {text}"
    );
}

#[test]
fn the_jurisdiction_cannot_contradict_itself() {
    // There is no US variant, so `ApprovedOutsideUs` in the US is not a value
    // that can be written. The compile-time argument is the test; this pins
    // the behaviour that depends on it.
    let j = NonUsJurisdiction::EuropeanUnion;
    assert!(!j.is_prescribable_in_the_us());
    assert_eq!(j.regulator(), "EMA");
    assert_eq!(j.to_string(), "European Union");
}

#[test]
fn a_monograph_product_is_still_not_emittable() {
    // `OQ-15` stands: an OTC monograph drug is lawfully marketed and not
    // approved. `D-056` widened emission to non-US *approvals* only.
    let s = RegulatoryStatus::MarketedUnderMonograph {
        reference: "part 341".to_string(),
        accession: CompoundAccession::unii("ABCDEFGHIJ").unwrap(),
    };
    assert!(!s.is_emittable());
    assert!(!s.is_approved());
    assert!(s.rejection_reason().is_some());
}

#[test]
fn an_unresolved_compound_is_still_not_emittable_and_says_the_gate_is_us_only() {
    let s = RegulatoryStatus::Unresolved {
        queried_as: "imeglimin".to_string(),
    };
    assert!(!s.is_emittable());
    assert_eq!(s.jurisdiction(), None);
    assert!(s.accession().is_none());
    let why = s.rejection_reason().expect("blocked");
    assert!(
        why.contains("OQ-18"),
        "an absence here must not read as 'not a drug anywhere': {why}"
    );
}

#[test]
fn the_status_round_trips_through_serde_with_its_jurisdiction() {
    // The status rides on the report, so a jurisdiction that vanished in
    // serialisation would let a reader see an emission with no idea the FDA
    // never approved it.
    let s = eu("Ztalmy", "EMEA/H/C/005825", "ganaxolone");
    let json = serde_json::to_string(&s).unwrap();
    assert!(json.contains("approved_outside_us"), "{json}");
    assert!(json.contains("european_union"), "{json}");
    let back: RegulatoryStatus = serde_json::from_str(&json).unwrap();
    assert_eq!(back, s);
    assert!(back.is_emittable() && !back.is_approved());
}
