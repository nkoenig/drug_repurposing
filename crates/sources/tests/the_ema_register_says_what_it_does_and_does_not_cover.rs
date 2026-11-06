//! `D-056`: EMA's centralised register, and the limits of what it establishes.
//!
//! The register is **not** "approved in the EU". It is the centralised
//! procedure only — new actives, biologics, orphan and advanced therapies —
//! and nationally authorised generics are absent. That distinction is the
//! whole reason this file exists rather than a line in `openfda.rs`, so it is
//! asserted rather than documented.
//!
//! The matcher is tested against a **committed fixture** in EMA's real layout,
//! because `data/` is gitignored and a test that needs an uncommitted file does
//! not pass on a clean clone. The assertions about the real register are marked
//! `#[ignore]` with their reason, so they show up as *ignored* rather than as a
//! silent pass — a test that quietly returns when its input is missing is the
//! same defect as a gate that reports a pass it never evaluated (`D-020`).
//!
//! Run those with:
//!
//! ```text
//! cargo test -p dr-sources --test the_ema_register_says_what_it_does_and_does_not_cover -- --ignored
//! ```

use dr_sources::ema::{EmaMiss, EmaRegister};
use std::path::Path;

/// The real register. Gitignored, so every user of this is `#[ignore]`d.
fn register() -> EmaRegister {
    EmaRegister::from_xlsx(Path::new("../../data/ema/ema_medicines.xlsx"))
        .expect("data/ema/ema_medicines.xlsx is present and parses")
}

/// A committed workbook in EMA's layout. See `bench/ema/make_fixture.py`.
fn fixture() -> EmaRegister {
    EmaRegister::from_xlsx(Path::new("tests/fixtures/ema_fixture.xlsx"))
        .expect("the committed fixture parses")
}

#[test]
fn the_loader_finds_the_header_below_emas_banner_rows() {
    let r = fixture();
    // 4 human rows; the veterinary one is excluded at load.
    assert_eq!(r.len(), 4, "veterinary products must not be loaded");
    assert_eq!(r.authorised_count(), 2, "Fixtamol and Combifix");
    assert_eq!(
        r.generated_on(),
        Some("06/11/2026 - 18:00"),
        "the file's own timestamp is what dates every claim from it"
    );
}

#[test]
fn a_single_substance_authorisation_resolves_and_is_emittable() {
    let status = fixture()
        .resolve("fixtamol")
        .expect("authorised, one substance");
    assert!(status.is_emittable());
    assert!(
        !status.is_approved(),
        "an EU authorisation is not an FDA approval"
    );
    assert_eq!(
        status.accession().map(|a| a.value()),
        Some("EMEA/H/C/000001")
    );
    assert!(status.summary().contains("NOT FDA-approved"));
}

#[test]
fn a_combination_yields_no_identity_even_when_authorised() {
    match fixture().resolve("fixtformin") {
        Err(EmaMiss::OnlyCombinations {
            products,
            substances,
        }) => {
            assert_eq!(products, 1);
            assert_eq!(substances, 3, "two INNs plus the salt form of one");
        }
        other => panic!("a combination must not establish one substance: {other:?}"),
    }
}

#[test]
fn withdrawn_and_refused_are_claims_about_the_compound() {
    for (name, expected) in [("gonefixin", "Withdrawn"), ("nopefixin", "Refused")] {
        match fixture().resolve(name) {
            Err(EmaMiss::PresentButNotAuthorised { status, product }) => {
                assert_eq!(status, expected);
                assert!(product.starts_with("EMEA/H/C/"));
            }
            other => panic!("{name} should be present-but-not-authorised: {other:?}"),
        }
    }
}

#[test]
fn a_veterinary_authorisation_never_resolves_for_a_candidate() {
    // Excluded at load, so it is indistinguishable from absence here — which
    // is correct: there is no human authorisation for it.
    assert_eq!(
        fixture().resolve("vetfixin"),
        Err(EmaMiss::NotInTheRegister),
        "400 of EMA's 2,759 product numbers are veterinary"
    );
}

#[test]
fn fixture_matching_is_whole_string_and_case_insensitive() {
    let r = fixture();
    assert!(r.resolve("  FIXTAMOL ").is_ok());
    assert_eq!(r.resolve("fixta"), Err(EmaMiss::NotInTheRegister));
    assert_eq!(r.resolve("fixtamol-x"), Err(EmaMiss::NotInTheRegister));
}

#[test]
#[ignore = "reads data/ema/ema_medicines.xlsx, which is gitignored; run with --ignored"]
fn the_register_loads_and_dates_itself() {
    let r = register();
    assert!(
        r.len() > 1_500,
        "only {} human products parsed; the header or column names moved",
        r.len()
    );
    assert!(
        r.authorised_count() > 1_000,
        "only {} authorised; a collapse here means the status column moved",
        r.authorised_count()
    );
    assert!(
        r.authorised_count() < r.len(),
        "every product authorised is implausible: withdrawn and refused rows exist"
    );
    assert!(
        r.generated_on().is_some(),
        "the file's own generation date is what dates every claim from it"
    );
}

#[test]
#[ignore = "reads data/ema/ema_medicines.xlsx, which is gitignored; run with --ignored"]
fn ganaxolone_is_the_positive_control_and_it_resolves() {
    // The CDKL5 positive label. If this stops resolving, the matcher broke —
    // it is a single-substance centrally authorised orphan drug, which is the
    // exact population this source exists to reach.
    let r = register();
    let status = r
        .resolve("ganaxolone")
        .expect("Ztalmy is centrally authorised");
    assert!(status.is_emittable(), "{}", status.summary());
    assert!(
        !status.is_approved(),
        "an EU authorisation is not an FDA approval, and is_approved() must keep saying so"
    );
    let acc = status.accession().expect("an authorisation has a number");
    assert!(acc.value().starts_with("EMEA/H/C/"), "got {}", acc.value());
    assert!(status.rejection_reason().is_none(), "it may be emitted");
    let summary = status.summary();
    assert!(
        summary.contains("NOT FDA-approved"),
        "a clinician reading this must not mistake it for an FDA approval: {summary}"
    );
}

#[test]
#[ignore = "reads data/ema/ema_medicines.xlsx, which is gitignored; run with --ignored"]
fn imeglimin_is_still_unreachable_and_that_is_the_point() {
    // `OQ-18`'s worked case. Imeglimin is approved in Japan and was never
    // filed centrally, so EMA cannot resolve it: adding this source did NOT
    // fix the case that motivated it (`OQ-25` wants PMDA).
    let r = register();
    assert_eq!(
        r.resolve("imeglimin"),
        Err(EmaMiss::NotInTheRegister),
        "if this now resolves, EMA has authorised imeglimin and OQ-25 may be closable"
    );
}

#[test]
#[ignore = "reads data/ema/ema_medicines.xlsx, which is gitignored; run with --ignored"]
fn a_generic_authorised_nationally_is_absent_rather_than_rejected() {
    // Nabumetone is a real, marketed drug with no centralised authorisation.
    // Absence here is a statement about the register and not about the drug,
    // which is why `EmaMiss` has three states.
    let r = register();
    assert_eq!(r.resolve("nabumetone"), Err(EmaMiss::NotInTheRegister));
}

#[test]
#[ignore = "reads data/ema/ema_medicines.xlsx, which is gitignored; run with --ignored"]
fn a_combination_authorisation_never_establishes_one_substances_approval() {
    // Metformin appears 24 times, every one a fixed-dose combination. Taking
    // any of them as metformin's own approval is `D-036`'s defect with an EMA
    // number in place of a UNII.
    let r = register();
    match r.resolve("metformin") {
        Err(EmaMiss::OnlyCombinations {
            products,
            substances,
        }) => {
            assert!(products >= 2, "expected several, got {products}");
            assert!(
                substances >= 2,
                "a combination has at least two substances, got {substances}"
            );
        }
        other => panic!("metformin must not yield an identity from a combination: {other:?}"),
    }
}

#[test]
#[ignore = "reads data/ema/ema_medicines.xlsx, which is gitignored; run with --ignored"]
fn matching_is_whole_string_and_never_a_substring() {
    // `D-049`'s rule, invariant 6's reasoning: a prefix of a real INN must not
    // match it. "ganaxo" is not a drug.
    let r = register();
    assert_eq!(r.resolve("ganaxo"), Err(EmaMiss::NotInTheRegister));
    assert_eq!(r.resolve("metform"), Err(EmaMiss::NotInTheRegister));
    // Case and surrounding whitespace are not identity.
    assert!(r.resolve("  GANAXOLONE  ").is_ok());
}

#[test]
#[ignore = "reads data/ema/ema_medicines.xlsx, which is gitignored; run with --ignored"]
fn an_unauthorised_product_is_not_the_same_claim_as_absence() {
    // Across the register there are withdrawn, refused, lapsed and revoked
    // rows. Whichever substance we pick, "present but not authorised" must be
    // reachable, because collapsing it into absence would lose a real finding:
    // the EU looked at this drug and said no.
    let r = register();
    let mut saw = false;
    for name in ["lesinurad", "sitaxentan", "rosiglitazone"] {
        if let Err(EmaMiss::PresentButNotAuthorised { status, .. }) = r.resolve(name) {
            assert!(!status.eq_ignore_ascii_case("authorised"));
            saw = true;
        }
    }
    assert!(
        saw,
        "no withdrawn/refused substance resolved to PresentButNotAuthorised; \
         the status check may have stopped distinguishing them"
    );
}
