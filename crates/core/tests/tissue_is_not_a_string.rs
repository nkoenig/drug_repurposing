//! `D-032` — tissue identity is a category, not a string.
//!
//! Invariant 3 already says this about genes: "Symbol strings are input, never
//! identity." Tissue had the identical defect and no invariant named it, so six
//! places across three crates each wrote their own `to_ascii_lowercase()` plus
//! `contains(...)` against their own vocabulary, and two of them were wrong in
//! ways no test noticed.
//!
//! These tests are the two real failures plus the fail-open pattern, written as
//! cases that must never come back.

use dr_core::tissue::{self, Classified, Tissue, TissueMatch};

/// The failure that made the whole exercise necessary.
///
/// GTEx names brain tissue `Brain_Cortex`. LINCS labels the same thing
/// `central nervous system`. The old check asked whether the target label
/// contained the evidence label, and `"brain_cortex".contains("central nervous
/// system")` is false for all time — so no brain case could ever accept a LINCS
/// measurement, whatever had been measured. Slot 3 blocked 1,242 of 1,242
/// candidates on the generated set (`D-031`) with this in the path.
#[test]
fn two_vocabularies_for_the_same_tissue_must_agree() {
    let pairs = [
        ("Brain_Cortex", "central nervous system"),
        ("Brain_Hippocampus", "central nervous system"),
        ("Brain_Frontal_Cortex_BA9", "cns"),
        ("Muscle_Skeletal", "skeletal muscle"),
        ("Muscle_Skeletal", "myotube"),
        ("Heart_Left_Ventricle", "cardiomyocyte"),
        ("Whole_Blood", "blood"),
        ("Nerve_Tibial", "sciatic nerve"),
    ];
    for (gtex, other) in pairs {
        let m = tissue::match_evidence(&[gtex.to_string()], other);
        assert!(
            m.is_match(),
            "{gtex} and {other} name the same tissue but did not match: {m:?}"
        );
    }
}

/// The second real bug: `contains("cortex")` on the target label.
///
/// GTEx has a `Kidney_Cortex` subregion, so two call sites classified a kidney
/// case as neuronal — one of them then recommended iPSC-derived cortical
/// neurons as the screen to run.
#[test]
fn a_subregion_name_shared_between_organs_resolves_to_the_right_organ() {
    assert_eq!(
        tissue::classify("Kidney_Cortex"),
        Classified::Known(Tissue::Kidney)
    );
    assert_eq!(
        tissue::classify("Brain_Cortex"),
        Classified::Known(Tissue::Brain)
    );
    assert!(!tissue::match_evidence(&["Kidney_Cortex".into()], "neurons").is_match());
    assert!(tissue::match_evidence(&["Brain_Cortex".into()], "neurons").is_match());
    // And in prose, where a bare "cortex" cannot be attributed at all.
    assert_eq!(tissue::mentioned_in("renal cortex"), vec![]);
}

/// Unknown tissue must never be credited.
///
/// Two of the six string checks returned `true` when the case named no target
/// tissue, which passes Slot 3 for a case whose target tissue nobody knows.
/// `D-020` is the same mistake at Slot 4: an unevaluated check must not report
/// a pass.
#[test]
fn an_unknown_target_tissue_is_never_a_match() {
    assert!(!tissue::match_evidence(&[], "central nervous system").is_match());
    assert!(!tissue::match_evidence(&[], "anything at all").is_match());
    assert!(!tissue::match_evidence(&["not a tissue".into()], "blood").is_match());
    assert!(!tissue::fitness_readout_is_relevant(&[]));
}

/// An unrecognised vocabulary term must announce itself.
///
/// The `central nervous system` problem survived because the code had no way
/// to say "I was handed a label I do not understand" — it just reported "not
/// tissue matched", which is indistinguishable from a real mismatch.
#[test]
fn an_unrecognised_term_is_distinguishable_from_a_real_mismatch() {
    let unknown = tissue::match_evidence(&["Brain_Cortex".into()], "pineal gland");
    let mismatch = tissue::match_evidence(&["Brain_Cortex".into()], "lung");

    assert!(matches!(unknown, TissueMatch::UnknownEvidence { .. }));
    assert!(matches!(mismatch, TissueMatch::Mismatch { .. }));
    assert!(!unknown.is_match() && !mismatch.is_match());
    assert_ne!(
        std::mem::discriminant(&unknown),
        std::mem::discriminant(&mismatch),
        "a vocabulary gap and a biological mismatch must not be the same state"
    );
    assert!(unknown.reason().contains("pineal gland"));
}

/// A term that names no organ must not satisfy an organ.
#[test]
fn a_term_too_coarse_to_name_an_organ_cannot_match_one() {
    for coarse in ["epithelium", "connective tissue", "muscle organ", "tissue"] {
        assert_eq!(tissue::classify(coarse), Classified::TooCoarse, "{coarse}");
        let m = tissue::match_evidence(&["Muscle_Skeletal".into()], coarse);
        assert!(!m.is_match(), "{coarse} must not satisfy skeletal muscle");
        assert!(matches!(m, TissueMatch::EvidenceTooCoarse { .. }), "{m:?}");
    }
}

/// Heart and skeletal muscle are different tissues.
///
/// One check folded `heart` into `wants_muscle`, so a cardiac case was
/// satisfied by a skeletal-muscle measurement and vice versa.
#[test]
fn heart_and_skeletal_muscle_do_not_satisfy_each_other() {
    assert!(!tissue::match_evidence(&["Heart_Left_Ventricle".into()], "myotube").is_match());
    assert!(!tissue::match_evidence(&["Muscle_Skeletal".into()], "cardiomyocyte").is_match());
    // Both are post-mitotic, so a growth assay is silent on either.
    assert!(!Tissue::Heart.fitness_readout_is_informative());
    assert!(!Tissue::SkeletalMuscle.fitness_readout_is_informative());
}

/// Brain and peripheral nerve are different tissues.
#[test]
fn brain_and_peripheral_nerve_do_not_satisfy_each_other() {
    assert!(!tissue::match_evidence(&["Brain_Cortex".into()], "sciatic nerve").is_match());
    assert!(!tissue::match_evidence(&["Nerve_Tibial".into()], "neurons").is_match());
    assert!(Tissue::Brain.needs_bbb_penetration());
    assert!(!Tissue::PeripheralNerve.needs_bbb_penetration());
}

/// Matching must not depend on which side a label arrives on. The original bug
/// was precisely an asymmetric containment test, where swapping the arguments
/// changed the answer.
#[test]
fn matching_does_not_depend_on_which_side_a_label_arrives_on() {
    let labels = [
        "Brain_Cortex",
        "central nervous system",
        "neurons",
        "Muscle_Skeletal",
        "myotube",
        "lung",
    ];
    for a in labels {
        for b in labels {
            let ab = tissue::match_evidence(&[a.to_string()], b).is_match();
            let ba = tissue::match_evidence(&[b.to_string()], a).is_match();
            assert_eq!(ab, ba, "asymmetric result for {a:?} vs {b:?}");
        }
    }
}

/// The tissue vocabulary actually present in `.dr-cache/sigcomlincs`, counted on
/// 2026-10-24: 156 cached SigCom LINCS signature objects carrying 15 distinct
/// `meta.tissue` labels. This is not a hypothetical table — it is what the live
/// benchmark reads.
const CACHED_LINCS_TISSUES: &[(&str, usize)] = &[
    ("lung", 33),
    ("breast", 26),
    ("blood", 21),
    ("prostate gland", 20),
    ("intestine", 10),
    ("uterine cervix", 8),
    ("kidney", 8),
    ("lymphoid system", 7),
    ("skin of body", 6),
    ("central nervous system", 6),
    ("epithelium", 4),
    ("pancreas", 3),
    ("connective tissue", 2),
    ("endometrium", 1),
    ("bone tissue", 1),
];

/// Every `target_tissues` string that appears in any case file under `cases/`
/// or `bench/cases/`, counted the same day. Five distinct strings over 18 cases.
const CASE_TARGET_TISSUES: &[&str] = &[
    "Brain_Cortex",
    "Brain_Frontal_Cortex_BA9",
    "Brain_Hippocampus",
    "Muscle_Skeletal",
    "Heart_Left_Ventricle",
];

/// The rule this module replaced, reproduced exactly as it stood in
/// `layer2/src/signature.rs` before `D-032`: the GTEx target string was asked
/// whether it *contains* the LINCS label.
fn old_substring_rule(target_tissues: &[&str], evidence: &str) -> bool {
    let st = evidence.to_ascii_lowercase();
    target_tissues
        .iter()
        .any(|t| t.to_ascii_lowercase().contains(&st))
}

#[test]
fn the_old_rule_could_not_match_one_single_cached_signature() {
    // Not "matched rarely" — matched never. Two vocabularies with no shared
    // spelling, compared by substring, is a check that is structurally
    // incapable of returning true.
    let mut reachable = 0usize;
    for (label, count) in CACHED_LINCS_TISSUES {
        if old_substring_rule(CASE_TARGET_TISSUES, label) {
            reachable += *count;
        }
    }
    assert_eq!(
        reachable, 0,
        "the pre-D-032 rule matched {reachable} of 156 cached signatures; \
         if this is no longer 0 the inventory changed, not the bug"
    );
}

#[test]
fn the_new_rule_reaches_the_neuronal_signatures_the_old_one_could_not() {
    let brain_case: Vec<String> = CASE_TARGET_TISSUES[..3]
        .iter()
        .map(|s| s.to_string())
        .collect();

    let matched: usize = CACHED_LINCS_TISSUES
        .iter()
        .filter(|(label, _)| tissue::match_evidence(&brain_case, label).is_match())
        .map(|(_, count)| *count)
        .sum();

    // The 6 `central nervous system` signatures, and nothing else. A brain case
    // must not be satisfied by the 33 lung or 26 breast ones.
    assert_eq!(
        matched, 6,
        "a brain case should reach exactly the 6 CNS signatures"
    );
    assert!(!old_substring_rule(
        &["Brain_Cortex"],
        "central nervous system"
    ));
    assert!(tissue::match_evidence(&brain_case, "central nervous system").is_match());
}

#[test]
fn every_label_the_cache_actually_holds_is_in_the_vocabulary() {
    // An `Unknown` here is the failure mode that hid the bug: a label nobody
    // taught the matcher looks identical to a genuine biological mismatch.
    for (label, _) in CACHED_LINCS_TISSUES {
        match tissue::classify(label) {
            tissue::Classified::Known(_) | tissue::Classified::TooCoarse => {}
            tissue::Classified::Unknown => {
                panic!("{label} is in the cache and unknown to the vocabulary")
            }
        }
    }
}

#[test]
fn the_coarse_labels_match_nothing_rather_than_everything() {
    // `epithelium` (4 signatures) and `connective tissue` (2) are real LINCS
    // values that name no organ. They must not satisfy Slot 3 for any case.
    for coarse in ["epithelium", "connective tissue"] {
        for target in CASE_TARGET_TISSUES {
            let m = tissue::match_evidence(&[target.to_string()], coarse);
            assert!(
                !m.is_match(),
                "{coarse} must not match {target}: {}",
                m.reason()
            );
        }
    }
}
