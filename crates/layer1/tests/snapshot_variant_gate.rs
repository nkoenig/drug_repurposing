//! Snapshot of Layer 1a's variant gate across every consequence it recognises.
//!
//! `CLAUDE.md` names the question these exist to answer: *did this refactor
//! change what we emit for CDKL5?* The gate is the sharpest place to ask it.
//! It is pure — `CaseInput` plus one boolean — and it decides
//! `paralog_upregulation_permitted`, which determines whether Layer 2 ever
//! runs. A refactor that silently flips one of these booleans would route a
//! gain-of-function lesion into paralog upregulation, which `ARCHITECTURE.md`
//! §3.1a calls contraindicated. No assertion in the codebase would catch it;
//! a snapshot diff is unmissable.
//!
//! Review a diff here by reading the booleans, not the prose. The `rationale`
//! string is explanatory; the flags are the contract.

use dr_layer1::case::{
    BiologicalSex, CaseInput, MolecularConsequence, VariantAssessment, Zygosity,
};

/// Deliberately not derived from a case file: a fixture that reads the YAML
/// would start failing when the YAML changes for unrelated reasons, and the
/// point is to pin the *function*, not the anchor cases.
fn case(
    consequence: MolecularConsequence,
    zygosity: Zygosity,
    sex: Option<BiologicalSex>,
) -> CaseInput {
    CaseInput {
        case_id: "fixture".into(),
        disease_name: "fixture disorder".into(),
        disease_id: None,
        gene_symbol: "GENE".into(),
        variant_hgvs: None,
        consequence,
        zygosity,
        sex,
        target_tissues: vec!["Brain_Cortex".into()],
        phenotypes_hpo: vec![],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    }
}

/// `(label, assessment)` pairs, so a snapshot diff names the scenario that moved.
fn matrix() -> Vec<(String, VariantAssessment)> {
    use MolecularConsequence::*;
    let consequences = [
        (
            "nonsense_or_frameshift_with_nmd",
            NonsenseOrFrameshiftWithNmd,
        ),
        ("deletion_no_transcript", DeletionNoTranscript),
        ("canonical_splice_loss", CanonicalSpliceLoss),
        ("hypomorphic_missense", HypomorphicMissense),
        ("dominant_negative", DominantNegative),
        ("gain_of_function", GainOfFunction),
    ];
    let zygosities = [
        ("heterozygous", Zygosity::Heterozygous),
        ("homozygous", Zygosity::Homozygous),
        ("compound_heterozygous", Zygosity::CompoundHeterozygous),
        ("hemizygous", Zygosity::Hemizygous),
    ];

    let mut out = Vec::new();
    for (cname, c) in consequences {
        for (zname, z) in zygosities {
            // Autosomal, then the X-linked branch in both sexes. The X-linked
            // heterozygous female is the case `OQ-2` flags: random X
            // inactivation makes "is a functional allele left" mosaic and
            // cell-by-cell rather than a single boolean for the patient.
            for (xname, x_linked, sex) in [
                ("autosomal", false, Some(BiologicalSex::Female)),
                ("x_linked_female", true, Some(BiologicalSex::Female)),
                ("x_linked_male", true, Some(BiologicalSex::Male)),
            ] {
                let c = case(c, z, sex);
                out.push((
                    format!("{cname} / {zname} / {xname}"),
                    VariantAssessment::evaluate(&c, x_linked),
                ));
            }
        }
    }
    out
}

#[test]
fn variant_gate_matrix() {
    insta::assert_yaml_snapshot!(matrix());
}

// The snapshot pins *what* the gate does. These pin *why*, and they fail loudly
// rather than waiting for a human to spot a changed line in 72 scenarios.

#[test]
fn paralog_upregulation_is_never_permitted_for_a_gain_of_function_or_dominant_negative_lesion() {
    // ARCHITECTURE.md §3.1a: raising a paralog of a gene whose product is
    // actively harmful adds more of the harm. The generated benchmark set
    // declines these diseases outright for the same reason (`D-019`).
    for (label, a) in matrix() {
        if matches!(
            a.consequence,
            MolecularConsequence::GainOfFunction | MolecularConsequence::DominantNegative
        ) {
            assert!(
                !a.paralog_upregulation_permitted,
                "{label}: paralog upregulation permitted for a {:?} lesion",
                a.consequence
            );
            assert!(
                a.direct_inhibition_permitted,
                "{label}: {:?} should route to inhibition instead",
                a.consequence
            );
        }
    }
}

#[test]
fn endogenous_adaptation_requires_a_premature_termination_codon() {
    // Falcucci 2025's mechanism is UPF1/SMG6-dependent and needs a PTC-bearing
    // transcript. A whole-gene deletion produces no transcript at all, so there
    // is nothing to adapt to — this is exactly why the CDKL5 anchor reports
    // `endogenous_adaptation_plausible: false` despite being a clean LoF case.
    for (label, a) in matrix() {
        if a.endogenous_adaptation_plausible {
            assert!(
                matches!(
                    a.consequence,
                    MolecularConsequence::NonsenseOrFrameshiftWithNmd
                        | MolecularConsequence::CanonicalSpliceLoss
                ),
                "{label}: adaptation claimed for {:?}, which produces no PTC",
                a.consequence
            );
        }
    }
}

#[test]
fn x_linked_mosaicism_is_claimed_only_for_a_heterozygous_female_on_the_x() {
    // `OQ-2`'s wrinkle. A hemizygous male has one X and is not mosaic; an
    // autosomal case cannot be. Over-claiming mosaicism would assert that
    // affected cells lack a wild-type allele when they may not.
    for (label, a) in matrix() {
        if a.x_linked_mosaic {
            assert!(
                a.is_x_linked,
                "{label}: mosaic claimed for an autosomal case"
            );
            assert!(
                label.contains("x_linked_female") && label.contains("/ heterozygous /"),
                "{label}: mosaic claimed outside the heterozygous-female branch"
            );
        }
    }
}

/// The two anchors, pinned separately and by name, because these are the cases
/// every result in `docs/` is reported against.
#[test]
fn anchor_cases_gate_as_documented() {
    // CDKL5: 10 kB deletion of exon 1, heterozygous female, X-linked (Xp22.13).
    // No active wild-type allele in affected cells and no PTC-bearing
    // transcript, so no endogenous adaptation to measure (ARCHITECTURE.md §3.1a).
    let cdkl5 = VariantAssessment::evaluate(
        &case(
            MolecularConsequence::DeletionNoTranscript,
            Zygosity::Heterozygous,
            Some(BiologicalSex::Female),
        ),
        true,
    );
    // ADSS1 myopathy: autosomal recessive, PTC-bearing, so adaptation is live.
    let adss1 = VariantAssessment::evaluate(
        &case(
            MolecularConsequence::NonsenseOrFrameshiftWithNmd,
            Zygosity::Homozygous,
            Some(BiologicalSex::Male),
        ),
        false,
    );
    insta::assert_yaml_snapshot!(vec![("cdkl5_anchor", cdkl5), ("adss1_anchor", adss1)]);
}
