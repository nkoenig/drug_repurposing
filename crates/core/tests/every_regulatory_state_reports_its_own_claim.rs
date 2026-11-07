//! Invariant 7: a compound is an accession with one of six regulatory states,
//! and each state is a different claim. These tests pin what each state says
//! about itself in a report line and in a withheld record, because those two
//! strings are what a reader sees in place of the state.

use dr_core::compound::{
    ApprovalPathway, CompoundAccession, CompoundRef, NonUsJurisdiction, RegulatoryStatus,
};
use dr_core::ids::IdError;

fn unii(id: &str) -> CompoundAccession {
    CompoundAccession::unii(id).expect("a well-formed UNII")
}

fn six_states() -> Vec<RegulatoryStatus> {
    vec![
        RegulatoryStatus::Approved {
            pathway: ApprovalPathway::AbbreviatedNewDrug,
            application_number: "ANDA075798".into(),
            accession: unii("63CZ7GJN5I"),
        },
        RegulatoryStatus::ApprovedOutsideUs {
            jurisdiction: NonUsJurisdiction::EuropeanUnion,
            product_name: "Ztalmy".into(),
            matched_inn: "ganaxolone".into(),
            accession: CompoundAccession::ema_product("EMEA/H/C/005825").unwrap(),
        },
        RegulatoryStatus::MarketedUnderMonograph {
            reference: "M003".into(),
            accession: unii("BBX060AN9V"),
        },
        RegulatoryStatus::MarketedWithoutApproval {
            accession: unii("U14A832J8D"),
        },
        RegulatoryStatus::AmbiguousCombination {
            label_name: "PRENATAL MULTIVITAMIN".into(),
            substance_count: 10,
        },
        RegulatoryStatus::Unresolved {
            queried_as: "BRD-A32241587".into(),
        },
    ]
}

#[test]
fn exactly_the_two_approvals_are_emittable_and_only_one_is_fda() {
    let states = six_states();
    let emittable: Vec<bool> = states.iter().map(RegulatoryStatus::is_emittable).collect();
    let approved: Vec<bool> = states.iter().map(RegulatoryStatus::is_approved).collect();
    let has_accession: Vec<bool> = states.iter().map(|s| s.accession().is_some()).collect();
    assert_eq!(emittable, [true, true, false, false, false, false]);
    assert_eq!(approved, [true, false, false, false, false, false]);
    // Every state that claims the compound is a regulated substance holds an
    // accession; the two that do not are exactly the two that cannot.
    assert_eq!(has_accession, [true, true, true, true, false, false]);
    // A status that blocks emission says why, and one that does not, does not.
    for s in &states {
        assert_eq!(s.rejection_reason().is_none(), s.is_emittable(), "{s:?}");
    }
}

#[test]
fn each_state_summarises_as_a_different_claim() {
    let summaries: Vec<String> = six_states().iter().map(RegulatoryStatus::summary).collect();
    assert_eq!(summaries[0], "approved (ANDA ANDA075798), UNII:63CZ7GJN5I");
    assert!(summaries[1].starts_with("approved in the European Union by EMA as Ztalmy"));
    assert!(summaries[1].contains("NOT FDA-approved"));
    assert_eq!(
        summaries[2],
        "marketed under OTC monograph M003 (not approved), UNII:BBX060AN9V"
    );
    assert_eq!(
        summaries[3],
        "marketed with no approval or monograph on its label, UNII:U14A832J8D"
    );
    assert!(summaries[4].starts_with("only a 10-ingredient combination label matched"));
    assert_eq!(
        summaries[5],
        "no drug record resolved for \"BRD-A32241587\""
    );
    // Never empty: "" in a status column reads as "fine".
    assert!(summaries.iter().all(|s| !s.is_empty()));
}

#[test]
fn a_combination_is_rejected_for_attributing_an_approval_to_one_ingredient() {
    let states = six_states();
    let reason = states[4].rejection_reason().unwrap();
    assert!(reason.contains("10-ingredient combination"), "{reason}");
    assert!(reason.contains("one ingredient"), "{reason}");
    // And an unresolved name is not asserted to be "not a drug anywhere".
    let reason = states[5].rejection_reason().unwrap();
    assert!(reason.contains("US drug record"), "{reason}");
    assert!(
        reason.contains("non-US approval") && reason.contains("would also land here"),
        "{reason}"
    );
}

#[test]
fn a_pathway_label_is_the_prefix_fda_uses() {
    let labels: Vec<String> = ["NDA021234", "ANDA075798", "BLA125057", "BN123456"]
        .iter()
        .map(|a| ApprovalPathway::from_application_number(a).unwrap().label())
        .collect();
    assert_eq!(labels, ["NDA", "ANDA", "BLA", "BN"]);
    // A value with no alphabetic prefix and no monograph shape names no
    // pathway; it is not guessed into one.
    assert_eq!(ApprovalPathway::from_application_number("123456"), None);
    assert_eq!(ApprovalPathway::from_application_number(""), None);
}

#[test]
fn rxcui_and_chembl_are_validated_like_every_other_accession() {
    let rx = CompoundAccession::rxcui("519").unwrap();
    assert_eq!(rx.vocabulary(), "RxCUI");
    assert_eq!(rx.to_string(), "RxCUI:519");
    assert!(matches!(
        CompoundAccession::rxcui(""),
        Err(IdError::EmptyAccession { kind: "RxCUI" })
    ));
    assert!(matches!(
        CompoundAccession::rxcui("519a"),
        Err(IdError::MalformedAccession { kind: "RxCUI", .. })
    ));

    let ch = CompoundAccession::chembl("CHEMBL1467").unwrap();
    assert_eq!(ch.vocabulary(), "ChEMBL");
    assert_eq!(ch.value(), "CHEMBL1467");
    assert!(matches!(
        CompoundAccession::chembl(""),
        Err(IdError::EmptyAccession { kind: "ChEMBL" })
    ));
    for bad in ["CHEMBL", "chembl1467", "1467", "CHEMBL14x"] {
        assert!(
            matches!(
                CompoundAccession::chembl(bad),
                Err(IdError::MalformedAccession { kind: "ChEMBL", .. })
            ),
            "{bad}"
        );
    }
}

#[test]
fn a_salt_form_label_is_kept_beside_the_searched_name_not_in_place_of_it() {
    let states = six_states();
    let metformin =
        CompoundRef::new("Metformin", states[0].clone()).resolved_as("METFORMIN HYDROCHLORIDE");
    assert_eq!(metformin.name(), "Metformin");
    assert_eq!(metformin.label_name(), Some("METFORMIN HYDROCHLORIDE"));
    assert!(metformin.name_differs_from_label());
    assert_eq!(metformin.jurisdiction(), None);

    // Case is not a difference.
    let same = CompoundRef::new("Allopurinol", states[0].clone()).resolved_as("ALLOPURINOL");
    assert!(!same.name_differs_from_label());

    // No label matched, so there is nothing to differ from.
    let brd = CompoundRef::unresolved("BRD-A32241587");
    assert_eq!(brd.label_name(), None);
    assert!(!brd.name_differs_from_label());
    assert_eq!(brd.to_string(), "BRD-A32241587 [unresolved]");
    assert!(!brd.is_emittable());

    let ztalmy = CompoundRef::new("ganaxolone", states[1].clone());
    assert_eq!(
        ztalmy.jurisdiction(),
        Some(NonUsJurisdiction::EuropeanUnion)
    );
    assert!(ztalmy.is_emittable());
    assert!(!ztalmy.is_approved());
    assert_eq!(
        ztalmy.to_string(),
        "ganaxolone [EMA product number:EMEA/H/C/005825]"
    );
}
