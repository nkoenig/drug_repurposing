//! `OQ-20` (`D-039`): telling "causes the phenotype" from "is used in the
//! clinical setting of the phenotype".
//!
//! `OQ-6`'s fix created this problem and could not ship without it. Adding a
//! malignant-hyperthermia vocabulary makes the three canonical triggering
//! agents fail Slot 4 — and also makes **dantrolene** fail, which is the
//! treatment for MH and the one labeled positive in BM-M007 that reaches
//! Layer 3. A hazard rule that vetoes the antidote is worse than no rule.
//!
//! Three real labels decided the shape of the rule, and each rules out an
//! alternative:
//!
//! - **Isoflurane** names MH in `contraindications`. Nothing about a drug's
//!   indications may explain away a regulatory prohibition.
//! - **Clozapine** names seizure in its `boxed_warning` *and* in its
//!   `indications_and_usage` — the latter reads "because of the risks of
//!   severe neutropenia and of seizure associated with its use". So
//!   discounting on indication overlap **alone** would clear this project's
//!   canonical seizure hazard. That rules out the simple rule.
//! - **Dantrolene** names MH only in `warnings`, in the sentence "during the
//!   management of malignant hyperthermia", and in its indications. It is the
//!   treatment.
//!
//! Hence the conjunction: discount only a match that is **not** a regulatory
//! prohibition **and** whose keyword the label's own indication names. These
//! tests are built from the real label text, abbreviated, so they pin the rule
//! against the cases that produced it.

use dr_sources::openfda::{LabelSection, OpenFdaLabel};

fn label(json: &str) -> OpenFdaLabel {
    serde_json::from_str(json).expect("deserialize")
}

/// Which matches survive the discount, mirroring `evaluate_safety_direction`.
fn hazards(lbl: &OpenFdaLabel, kws: &[&str]) -> Vec<(LabelSection, String)> {
    lbl.find_warning_matches(kws, false)
        .into_iter()
        .filter(|m| m.section.is_regulatory_prohibition() || !lbl.indication_mentions(&m.keyword))
        .map(|m| (m.section, m.keyword))
        .collect()
}

fn discounted(lbl: &OpenFdaLabel, kws: &[&str]) -> Vec<(LabelSection, String)> {
    lbl.find_warning_matches(kws, false)
        .into_iter()
        .filter(|m| !m.section.is_regulatory_prohibition() && lbl.indication_mentions(&m.keyword))
        .map(|m| (m.section, m.keyword))
        .collect()
}

#[test]
fn a_triggering_agent_is_a_hazard_even_though_mh_is_all_over_its_label() {
    // Real text, abbreviated, from the cached sevoflurane/isoflurane labels.
    let lbl = label(
        r#"{
          "id": "sevo",
          "openfda": {"generic_name": ["SEVOFLURANE"]},
          "contraindications": ["Known or suspected genetic susceptibility to malignant hyperthermia."],
          "warnings": ["Malignant Hyperthermia In susceptible individuals, volatile anesthetic agents including sevoflurane may trigger malignant hyperthermia, a skeletal muscle hypermetabolic state."],
          "indications_and_usage": ["Sevoflurane is indicated for induction and maintenance of general anesthesia in adult and pediatric patients."]
        }"#,
    );
    let h = hazards(&lbl, &["malignant hyperthermia", "hypermetabolic"]);
    assert!(
        h.iter().any(|(s, _)| *s == LabelSection::Contraindications),
        "a contraindication for the treated phenotype is a hazard: {h:?}"
    );
    assert!(
        discounted(&lbl, &["malignant hyperthermia"]).is_empty(),
        "sevoflurane is not indicated for MH, so nothing may be discounted"
    );
}

#[test]
fn the_treatment_for_the_phenotype_is_not_a_hazard() {
    // The case that makes OQ-6 unshippable on its own. Real dantrolene text.
    let lbl = label(
        r#"{
          "id": "dant",
          "openfda": {"generic_name": ["DANTROLENE SODIUM"]},
          "warnings": ["The combination of Dantrolene Sodium and calcium channel blockers is not recommended during the management of malignant hyperthermia."],
          "indications_and_usage": ["Dantrolene sodium is indicated for the management of the fulminant hypermetabolism of skeletal muscle characteristic of malignant hyperthermia crises."]
        }"#,
    );
    assert!(
        hazards(&lbl, &["malignant hyperthermia"]).is_empty(),
        "dantrolene is the treatment for MH; vetoing it is worse than no rule"
    );
    // Reported, not dropped. A reason that exists only as an absence cannot be
    // counted (`D-037`).
    assert_eq!(
        discounted(&lbl, &["malignant hyperthermia"]).len(),
        1,
        "the match must still be visible, labelled as clinical setting"
    );
}

#[test]
fn indication_overlap_alone_must_not_clear_the_canonical_seizure_hazard() {
    // The control that rules out the simpler rule. Clozapine's own indication
    // text names seizure *as a risk*, so "the indication mentions it" is true
    // for the wrong reason.
    let lbl = label(
        r#"{
          "id": "cloz",
          "openfda": {"generic_name": ["CLOZAPINE"]},
          "boxed_warning": ["WARNING: SEVERE NEUTROPENIA; ORTHOSTATIC HYPOTENSION, BRADYCARDIA, AND SYNCOPE; SEIZURE; MYOCARDITIS"],
          "warnings_and_cautions": ["5.4 Seizures Seizure has been estimated to occur in association with clozapine use at a cumulative incidence at one year of approximately 5%."],
          "indications_and_usage": ["Clozapine is indicated for treatment-resistant schizophrenia. Because of the risks of severe neutropenia and of seizure associated with its use, clozapine should be used only in patients who have failed standard treatment."]
        }"#,
    );

    // The naive rule would be satisfied here, and would be wrong.
    assert!(
        lbl.indication_mentions("seizure"),
        "precondition: clozapine's indication text does name seizure"
    );

    let h = hazards(&lbl, &["seizure"]);
    assert!(
        h.iter().any(|(s, _)| *s == LabelSection::BoxedWarning),
        "clozapine must remain a seizure hazard: {h:?}"
    );
    // And the mixed-prose match is the one that gets discounted, which is why
    // the conjunction and not either half alone.
    let d = discounted(&lbl, &["seizure"]);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].0, LabelSection::WarningsAndCautions);
}

#[test]
fn a_regulatory_prohibition_is_never_discounted() {
    for section in [LabelSection::BoxedWarning, LabelSection::Contraindications] {
        assert!(
            section.is_regulatory_prohibition(),
            "{section:?} states the drug must not be used in a situation"
        );
    }
    for section in [
        LabelSection::WarningsAndCautions,
        LabelSection::Warnings,
        LabelSection::Precautions,
        LabelSection::SafeHandlingWarning,
        LabelSection::AdverseReactions,
    ] {
        assert!(
            !section.is_regulatory_prohibition(),
            "{section:?} is mixed clinical prose: hazards, management advice, \
             interactions and efficacy text all appear in it"
        );
    }
}

#[test]
fn the_discount_needs_both_halves() {
    // Same label text, four combinations, so the conjunction is pinned rather
    // than inferred from the three real cases above.
    let mixed_and_indicated = label(
        r#"{"id":"a","openfda":{"generic_name":["X"]},
            "warnings":["seen during the management of myopathy"],
            "indications_and_usage":["indicated for myopathy"]}"#,
    );
    let mixed_not_indicated = label(
        r#"{"id":"b","openfda":{"generic_name":["X"]},
            "warnings":["may cause myopathy"],
            "indications_and_usage":["indicated for hypertension"]}"#,
    );
    let prohibited_and_indicated = label(
        r#"{"id":"c","openfda":{"generic_name":["X"]},
            "contraindications":["contraindicated in myopathy"],
            "indications_and_usage":["indicated for myopathy"]}"#,
    );
    let prohibited_not_indicated = label(
        r#"{"id":"d","openfda":{"generic_name":["X"]},
            "contraindications":["contraindicated in myopathy"],
            "indications_and_usage":["indicated for hypertension"]}"#,
    );

    assert!(
        hazards(&mixed_and_indicated, &["myopathy"]).is_empty(),
        "discounted"
    );
    assert_eq!(
        hazards(&mixed_not_indicated, &["myopathy"]).len(),
        1,
        "hazard"
    );
    assert_eq!(
        hazards(&prohibited_and_indicated, &["myopathy"]).len(),
        1,
        "hazard"
    );
    assert_eq!(
        hazards(&prohibited_not_indicated, &["myopathy"]).len(),
        1,
        "hazard"
    );
}

#[test]
fn no_indication_text_means_nothing_to_discount_with() {
    // An absent indication section is not evidence the drug is indicated for
    // anything. Failing closed is the preferred error here.
    let lbl = label(
        r#"{"id":"e","openfda":{"generic_name":["X"]},
            "warnings":["may cause rhabdomyolysis"]}"#,
    );
    assert!(!lbl.indication_mentions("rhabdomyolysis"));
    assert_eq!(hazards(&lbl, &["rhabdomyolysis"]).len(), 1);
}
