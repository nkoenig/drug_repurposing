//! Tissue identity as a category, not a string.
//!
//! # Why this exists
//!
//! Invariant 3 says genes are accessions, not strings, because a symbol
//! comparison silently fails when two sources spell the same gene differently.
//! Tissue had exactly the same defect and nobody had named it: before `D-032`
//! six places across three crates each did their own `to_ascii_lowercase()`
//! plus `contains(...)` against their own vocabulary.
//!
//! Two concrete failures that cost us:
//!
//! 1. **A brain case could never accept LINCS evidence.** GTEx spells it
//!    `Brain_Cortex`; LINCS spells it `central nervous system`. The match was
//!    `target.to_lowercase().contains(&evidence.to_lowercase())`, and
//!    `"brain_cortex".contains("central nervous system")` is false forever. We
//!    hold cached `NEU` / `central nervous system` signatures that were
//!    silently filed as "unrelated cancer cell line".
//! 2. **`Kidney_Cortex` read as brain.** Two call sites tested
//!    `tissue.contains("cortex")`. GTEx has a kidney subregion by that name, so
//!    a kidney case was treated as neuronal.
//!
//! # The rules this module enforces
//!
//! - **An unrecognised label never matches.** It reports itself as unknown so
//!   the drop is visible, instead of resolving to a default.
//! - **A label too coarse to name an organ never matches.** `epithelium` and
//!   bare `muscle` are recognised terms that cannot establish that evidence
//!   came from the target organ.
//! - **No target tissue never matches.** The screen path used to return
//!   `tissue_matched = true` when the case named no tissue, which credits Slot
//!   3 for a case whose target tissue is unknown — `D-020`'s fail-open shape.
//! - **Matching uses each vocabulary's structure, not substrings.** GTEx names
//!   are `Organ_Subregion`, so the organ is the first token. That is what makes
//!   `Kidney_Cortex` resolve to kidney rather than to brain.

use serde::{Deserialize, Serialize};
use std::fmt;

/// A tissue coarse enough that two source vocabularies can agree on it, and
/// specific enough to decide whether a measurement is relevant to a case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tissue {
    Brain,
    /// Kept separate from [`Tissue::Brain`]. A sciatic-nerve measurement is not
    /// a cortical one, and the project's own guidance lists nerve beside brain
    /// without conflating them.
    PeripheralNerve,
    SkeletalMuscle,
    Heart,
    Blood,
    Bone,
    Breast,
    Cervix,
    Endometrium,
    Intestine,
    Kidney,
    Liver,
    Lung,
    LymphoidSystem,
    Pancreas,
    Prostate,
    Skin,
}

impl Tissue {
    /// Every category, in the order they are declared.
    pub const ALL: [Tissue; 17] = [
        Self::Brain,
        Self::PeripheralNerve,
        Self::SkeletalMuscle,
        Self::Heart,
        Self::Blood,
        Self::Bone,
        Self::Breast,
        Self::Cervix,
        Self::Endometrium,
        Self::Intestine,
        Self::Kidney,
        Self::Liver,
        Self::Lung,
        Self::LymphoidSystem,
        Self::Pancreas,
        Self::Prostate,
        Self::Skin,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Brain => "brain",
            Self::PeripheralNerve => "peripheral nerve",
            Self::SkeletalMuscle => "skeletal muscle",
            Self::Heart => "heart",
            Self::Blood => "blood",
            Self::Bone => "bone",
            Self::Breast => "breast",
            Self::Cervix => "cervix",
            Self::Endometrium => "endometrium",
            Self::Intestine => "intestine",
            Self::Kidney => "kidney",
            Self::Liver => "liver",
            Self::Lung => "lung",
            Self::LymphoidSystem => "lymphoid system",
            Self::Pancreas => "pancreas",
            Self::Prostate => "prostate",
            Self::Skin => "skin",
        }
    }

    /// Whether a proliferation / fitness readout can speak to this tissue's
    /// function.
    ///
    /// False for the post-mitotic and differentiated-function tissues. This is
    /// `D-024`'s rule made typed: a double-knockout screen scoring cell growth
    /// is silent on whether one gene buffers another in a neuron, so a null
    /// from it must not count against a neuronal target. Heart is included on
    /// the same reasoning — cardiomyocytes do not divide — which the previous
    /// string rule missed.
    pub fn fitness_readout_is_informative(&self) -> bool {
        !matches!(
            self,
            Self::Brain | Self::PeripheralNerve | Self::SkeletalMuscle | Self::Heart
        )
    }

    /// Whether reaching this tissue requires crossing the blood-brain barrier.
    pub fn needs_bbb_penetration(&self) -> bool {
        matches!(self, Self::Brain)
    }
}

impl fmt::Display for Tissue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// What a vocabulary term resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Classified {
    Known(Tissue),
    /// A recognised term that names a tissue *type* or a whole system rather
    /// than an organ (`epithelium`, bare `muscle`). Recognising it matters:
    /// "we know this term and it is not specific enough" is a different state
    /// from "we have never seen this term", and only the second is a gap to
    /// close.
    TooCoarse,
    Unknown,
}

/// Normalise a label from any of our vocabularies: GTEx `Brain_Cortex`,
/// LINCS `central nervous system`, a screen's `iPSC-derived NGN2 neurons`.
fn normalize(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut last_space = true;
    for ch in label.chars() {
        let c = if ch == '_' || ch == '-' || ch.is_whitespace() {
            ' '
        } else {
            ch.to_ascii_lowercase()
        };
        if c == ' ' {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(c);
            last_space = false;
        }
    }
    out.trim().to_string()
}

/// Exact lookup over terms observed in the vocabularies we actually consume.
///
/// Every entry is a term seen in GTEx tissue names, in LINCS signature
/// metadata (enumerated from our own response cache), or in a screen entry in
/// this repo. Adding a term means having seen it, not having imagined it.
fn exact(term: &str) -> Option<Tissue> {
    Some(match term {
        // GTEx names the organ first, so `brain` also catches every subregion
        // via the first-token rule in `classify`.
        "brain"
        | "central nervous system"
        | "cns"
        | "cerebral cortex"
        | "neuron"
        | "neurons"
        | "cortical neuron"
        | "cortical neurons"
        | "glutamatergic neuron"
        | "glutamatergic neurons"
        | "ngn2 neuron"
        | "ngn2 neurons" => Tissue::Brain,
        "nerve" | "peripheral nerve" | "sciatic nerve" | "nerve tibial" => Tissue::PeripheralNerve,
        // `muscle skeletal` is GTEx's spelling and must resolve here, before
        // the first-token rule sees bare `muscle` and calls it too coarse.
        "muscle skeletal"
        | "skeletal muscle"
        | "skeletal muscle tissue"
        // SigCom LINCS's label for the SKB and SKL primary muscle lines, seen
        // in a live response on 2026-11-06 (`D-060`). Without it every muscle
        // signature is `UnknownEvidence` and fails Slot 3 on our vocabulary.
        | "skeletal muscle organ"
        | "myotube"
        | "myotubes"
        | "myoblast"
        | "myoblasts" => Tissue::SkeletalMuscle,
        "heart" | "cardiac muscle" | "cardiomyocyte" | "cardiomyocytes" => Tissue::Heart,
        "blood" | "whole blood" => Tissue::Blood,
        "bone" | "bone tissue" => Tissue::Bone,
        "breast" | "mammary gland" => Tissue::Breast,
        "cervix" | "uterine cervix" => Tissue::Cervix,
        "endometrium" | "uterus" => Tissue::Endometrium,
        "intestine" | "small intestine" | "large intestine" | "colon" => Tissue::Intestine,
        "kidney" => Tissue::Kidney,
        "liver" => Tissue::Liver,
        "lung" => Tissue::Lung,
        "lymphoid system" | "lymph node" => Tissue::LymphoidSystem,
        "pancreas" => Tissue::Pancreas,
        "prostate" | "prostate gland" => Tissue::Prostate,
        "skin" | "skin of body" => Tissue::Skin,
        _ => return None,
    })
}

/// Terms that name a tissue type or a whole system, not an organ.
fn too_coarse(term: &str) -> bool {
    matches!(
        term,
        "epithelium"
            | "epithelial"
            | "connective tissue"
            | "mesenchyme"
            | "muscle"
            | "muscle organ"
            | "smooth muscle"
            | "tissue"
            | "cell line"
    )
}

/// Resolve one vocabulary term.
pub fn classify(label: &str) -> Classified {
    let n = normalize(label);
    if n.is_empty() {
        return Classified::Unknown;
    }
    if let Some(t) = exact(&n) {
        return Classified::Known(t);
    }
    if too_coarse(&n) {
        return Classified::TooCoarse;
    }
    // GTEx tissue names are `Organ_Subregion`; the organ is the first token.
    // This uses the vocabulary's own structure rather than searching for a
    // substring anywhere in the string, which is what made `Kidney_Cortex`
    // resolve to brain.
    if let Some(first) = n.split(' ').next()
        && let Some(t) = exact(first)
    {
        return Classified::Known(t);
    }
    Classified::Unknown
}

/// Whether a measurement's tissue satisfies a case's target tissue, and if not,
/// precisely why.
///
/// Six states rather than a bool, for the same reason `StructuralEvidence` and
/// `RedundancyEvidence` have four: the ways of not matching are not
/// interchangeable, and only [`TissueMatch::Mismatch`] is a statement about the
/// biology. The rest are statements about our vocabulary coverage, and they are
/// the ones worth fixing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TissueMatch {
    Match {
        tissue: Tissue,
    },
    Mismatch {
        target: Tissue,
        evidence: Tissue,
    },
    /// The evidence's term is recognised but names no organ, so it cannot
    /// establish that the measurement came from the target tissue.
    EvidenceTooCoarse {
        label: String,
    },
    /// We do not recognise the evidence's term. A gap in this module, and the
    /// state that hid the LINCS `central nervous system` problem.
    UnknownEvidence {
        label: String,
    },
    /// We do not recognise any of the case's target-tissue terms.
    UnknownTarget {
        label: String,
    },
    /// The case names no target tissue. Never a match: crediting it would pass
    /// Slot 3 for a case whose target tissue we do not know.
    NoTargetTissue,
}

impl TissueMatch {
    pub fn is_match(&self) -> bool {
        matches!(self, Self::Match { .. })
    }

    /// Human-readable reason, for a withheld candidate's rationale.
    pub fn reason(&self) -> String {
        match self {
            Self::Match { tissue } => format!("measured in {tissue}, the case's target tissue"),
            Self::Mismatch { target, evidence } => {
                format!("measured in {evidence}, but the case's target tissue is {target}")
            }
            Self::EvidenceTooCoarse { label } => format!(
                "the measurement's tissue is given as {label:?}, which names no specific organ, \
                 so it cannot establish relevance to the target tissue"
            ),
            Self::UnknownEvidence { label } => format!(
                "the measurement's tissue {label:?} is not in dr_core::tissue's vocabulary, so it \
                 is withheld rather than guessed at — add the term if it is a real tissue"
            ),
            Self::UnknownTarget { label } => {
                format!("the case's target tissue {label:?} is not in dr_core::tissue's vocabulary")
            }
            Self::NoTargetTissue => {
                "the case names no target tissue, so no measurement can be shown relevant to it"
                    .to_string()
            }
        }
    }
}

/// Decide whether `evidence_tissue` satisfies any of `target_tissues`.
///
/// A match against any one target tissue is a match. When there is none, the
/// most actionable diagnosis wins: an unrecognised or too-coarse evidence term
/// is a gap in this module and is reported ahead of a plain mismatch, because
/// it is the one a reader can close.
pub fn match_evidence(target_tissues: &[String], evidence_tissue: &str) -> TissueMatch {
    if target_tissues.is_empty() {
        return TissueMatch::NoTargetTissue;
    }
    let evidence = match classify(evidence_tissue) {
        Classified::Known(t) => t,
        Classified::TooCoarse => {
            return TissueMatch::EvidenceTooCoarse {
                label: evidence_tissue.to_string(),
            };
        }
        Classified::Unknown => {
            return TissueMatch::UnknownEvidence {
                label: evidence_tissue.to_string(),
            };
        }
    };

    let mut first_known_target = None;
    for t in target_tissues {
        match classify(t) {
            Classified::Known(target) => {
                if target == evidence {
                    return TissueMatch::Match { tissue: evidence };
                }
                first_known_target.get_or_insert(target);
            }
            Classified::TooCoarse | Classified::Unknown => {}
        }
    }

    match first_known_target {
        Some(target) => TissueMatch::Mismatch { target, evidence },
        None => TissueMatch::UnknownTarget {
            label: target_tissues[0].clone(),
        },
    }
}

/// Tissues named in a free-text measurement context.
///
/// Distinct from [`classify`], which resolves one vocabulary *term*. A
/// measurement context is prose — `"Human iPSC-derived NGN2 glutamatergic
/// neurons (Rarebase Function screen)"` or `"SigCom LINCS L1000 A549 (z=1.73,
/// dose=10 uM)"` — so this scans for cell-model terms inside it.
///
/// The term list is deliberately narrow: only words that name one tissue
/// unambiguously. Bare `cortex` is **excluded** even though it appears in
/// neuronal contexts, because it is also a kidney and an adrenal subregion,
/// and reading it as brain is the bug this module was written for. A context
/// that says only "cortex" yields nothing, and the caller withholds.
pub fn mentioned_in(text: &str) -> Vec<Tissue> {
    let n = normalize(text);
    let mut out = Vec::new();
    for (term, tissue) in CELL_MODEL_TERMS {
        if n.contains(term) {
            out.push(*tissue);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Cell-model and anatomical terms that name one tissue unambiguously, for
/// scanning prose. Each is a substring test, so each must be a word that
/// cannot denote another organ.
const CELL_MODEL_TERMS: &[(&str, Tissue)] = &[
    ("neuron", Tissue::Brain),
    ("neuronal", Tissue::Brain),
    ("ngn2", Tissue::Brain),
    ("astrocyte", Tissue::Brain),
    ("microglia", Tissue::Brain),
    ("hippocamp", Tissue::Brain),
    ("cerebral", Tissue::Brain),
    ("brain", Tissue::Brain),
    ("myotube", Tissue::SkeletalMuscle),
    ("myoblast", Tissue::SkeletalMuscle),
    ("skeletal muscle", Tissue::SkeletalMuscle),
    ("gastrocnemius", Tissue::SkeletalMuscle),
    ("soleus", Tissue::SkeletalMuscle),
    ("cardiomyocyte", Tissue::Heart),
    ("cardiac", Tissue::Heart),
    ("hepatocyte", Tissue::Liver),
    ("sciatic", Tissue::PeripheralNerve),
    ("schwann", Tissue::PeripheralNerve),
];

/// Resolve a case's target tissues to categories, dropping what we cannot
/// classify. Callers that need to know what was dropped should use
/// [`classify`] directly.
pub fn resolve_all(target_tissues: &[String]) -> Vec<Tissue> {
    let mut out: Vec<Tissue> = target_tissues
        .iter()
        .filter_map(|t| match classify(t) {
            Classified::Known(x) => Some(x),
            _ => None,
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether a fitness / proliferation readout can speak to this case.
///
/// Unknown or unclassifiable target tissue returns `false` — the conservative
/// direction, matching how Layer 1 already treated an empty tissue list. A
/// screen is informative only if **every** target tissue is one whose function
/// a growth assay can see; one neuronal tissue in the list is enough to make
/// the readout silent on the thing that matters.
pub fn fitness_readout_is_relevant(target_tissues: &[String]) -> bool {
    let resolved = resolve_all(target_tissues);
    if resolved.len() != target_tissues.len() || resolved.is_empty() {
        return false;
    }
    resolved.iter().all(Tissue::fitness_readout_is_informative)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bug_this_module_exists_for_is_fixed() {
        // GTEx says `Brain_Cortex`, LINCS says `central nervous system`.
        // The old test was `"brain_cortex".contains("central nervous system")`,
        // which is false for all time, so a brain case could never accept any
        // LINCS evidence no matter what had been measured.
        let m = match_evidence(&["Brain_Cortex".into()], "central nervous system");
        assert_eq!(
            m,
            TissueMatch::Match {
                tissue: Tissue::Brain
            }
        );
        assert!(m.is_match());
    }

    #[test]
    fn kidney_cortex_is_kidney_and_not_brain() {
        // GTEx has a `Kidney_Cortex` subregion, and two call sites used to test
        // `contains("cortex")`, so a kidney case was read as neuronal.
        assert_eq!(classify("Kidney_Cortex"), Classified::Known(Tissue::Kidney));
        assert_eq!(
            match_evidence(&["Kidney_Cortex".into()], "central nervous system"),
            TissueMatch::Mismatch {
                target: Tissue::Kidney,
                evidence: Tissue::Brain
            }
        );
    }

    #[test]
    fn gtex_subregions_resolve_through_their_organ_token() {
        for (label, want) in [
            ("Brain_Cortex", Tissue::Brain),
            ("Brain_Frontal_Cortex_BA9", Tissue::Brain),
            ("Brain_Hippocampus", Tissue::Brain),
            ("Heart_Left_Ventricle", Tissue::Heart),
            ("Heart_Atrial_Appendage", Tissue::Heart),
            ("Muscle_Skeletal", Tissue::SkeletalMuscle),
            ("Nerve_Tibial", Tissue::PeripheralNerve),
            ("Whole_Blood", Tissue::Blood),
        ] {
            assert_eq!(classify(label), Classified::Known(want), "{label}");
        }
    }

    #[test]
    fn every_lincs_tissue_label_we_have_ever_received_is_classified() {
        // Enumerated from `.dr-cache/sigcomlincs` on 2026-10-24. An unknown
        // here is evidence being dropped silently, which is the failure this
        // module exists to make visible.
        for label in [
            "blood",
            "bone tissue",
            "breast",
            "central nervous system",
            "endometrium",
            "intestine",
            "kidney",
            "lung",
            "lymphoid system",
            "pancreas",
            "prostate gland",
            "skin of body",
            "uterine cervix",
        ] {
            assert!(
                matches!(classify(label), Classified::Known(_)),
                "LINCS sends {label:?} and we do not classify it"
            );
        }
        // These two are real LINCS labels that name no organ. Recognised, and
        // deliberately never a match.
        for label in ["epithelium", "connective tissue"] {
            assert_eq!(classify(label), Classified::TooCoarse, "{label}");
        }
    }

    #[test]
    fn bare_muscle_is_too_coarse_but_gtex_skeletal_muscle_is_not() {
        // "muscle organ" could be smooth muscle; crediting it for a skeletal
        // muscle case would be a guess. GTEx's own `Muscle_Skeletal` is exact
        // and must resolve before the first-token rule sees "muscle".
        assert_eq!(classify("muscle"), Classified::TooCoarse);
        assert_eq!(classify("muscle organ"), Classified::TooCoarse);
        // ... but SigCom's "skeletal muscle organ" names the organ, and is the
        // label on every SKB/SKL signature (`D-060`).
        assert_eq!(
            classify("skeletal muscle organ"),
            Classified::Known(Tissue::SkeletalMuscle)
        );
        assert!(match_evidence(&["Muscle_Skeletal".into()], "skeletal muscle organ").is_match());
        assert_eq!(
            classify("Muscle_Skeletal"),
            Classified::Known(Tissue::SkeletalMuscle)
        );
        assert!(matches!(
            match_evidence(&["Muscle_Skeletal".into()], "muscle organ"),
            TissueMatch::EvidenceTooCoarse { .. }
        ));
    }

    #[test]
    fn an_unknown_evidence_term_is_reported_not_guessed() {
        let m = match_evidence(&["Brain_Cortex".into()], "pineal gland");
        assert!(matches!(m, TissueMatch::UnknownEvidence { .. }));
        assert!(!m.is_match());
        assert!(m.reason().contains("pineal gland"));
    }

    #[test]
    fn no_target_tissue_never_matches() {
        // The screen path used to return `tissue_matched = true` here, which
        // credits Slot 3 for a case whose target tissue is unknown — the
        // fail-open shape `D-020` was about.
        let m = match_evidence(&[], "central nervous system");
        assert_eq!(m, TissueMatch::NoTargetTissue);
        assert!(!m.is_match());
    }

    #[test]
    fn any_one_target_tissue_matching_is_enough() {
        let targets = vec![
            "Brain_Cortex".into(),
            "Brain_Hippocampus".into(),
            "Muscle_Skeletal".into(),
        ];
        assert!(match_evidence(&targets, "myotube").is_match());
        assert!(match_evidence(&targets, "neurons").is_match());
        assert!(!match_evidence(&targets, "lung").is_match());
    }

    #[test]
    fn a_mismatch_names_both_sides_so_the_rationale_is_checkable() {
        let m = match_evidence(&["Brain_Cortex".into()], "lung");
        assert_eq!(
            m,
            TissueMatch::Mismatch {
                target: Tissue::Brain,
                evidence: Tissue::Lung
            }
        );
        let r = m.reason();
        assert!(r.contains("lung") && r.contains("brain"), "{r}");
    }

    #[test]
    fn a_fitness_readout_is_silent_on_post_mitotic_tissue() {
        assert!(!Tissue::Brain.fitness_readout_is_informative());
        assert!(!Tissue::SkeletalMuscle.fitness_readout_is_informative());
        assert!(!Tissue::PeripheralNerve.fitness_readout_is_informative());
        // Cardiomyocytes do not divide either; the previous string rule
        // listed brain, muscle, nerve and neuro, and missed heart.
        assert!(!Tissue::Heart.fitness_readout_is_informative());
        assert!(Tissue::Blood.fitness_readout_is_informative());
        assert!(Tissue::Intestine.fitness_readout_is_informative());
    }

    #[test]
    fn fitness_relevance_is_conservative_about_what_it_cannot_classify() {
        assert!(!fitness_readout_is_relevant(&[]));
        assert!(!fitness_readout_is_relevant(&["Brain_Cortex".into()]));
        assert!(!fitness_readout_is_relevant(&["pineal gland".into()]));
        // One unclassifiable entry withholds the whole judgement rather than
        // being quietly dropped from the list.
        assert!(!fitness_readout_is_relevant(&[
            "Lung".into(),
            "pineal gland".into()
        ]));
        assert!(fitness_readout_is_relevant(&["Lung".into()]));
        // A neuronal tissue anywhere in the list makes the readout silent.
        assert!(!fitness_readout_is_relevant(&[
            "Lung".into(),
            "Brain_Cortex".into()
        ]));
    }

    #[test]
    fn normalization_handles_each_vocabularys_punctuation() {
        assert_eq!(
            normalize("Brain_Frontal_Cortex_BA9"),
            "brain frontal cortex ba9"
        );
        assert_eq!(
            normalize("  central   nervous  system "),
            "central nervous system"
        );
        assert_eq!(normalize("iPSC-derived"), "ipsc derived");
        assert_eq!(normalize(""), "");
        assert_eq!(classify(""), Classified::Unknown);
    }

    #[test]
    fn resolve_all_dedupes_and_drops_the_unclassifiable() {
        let got = resolve_all(&[
            "Brain_Cortex".into(),
            "Brain_Hippocampus".into(),
            "pineal gland".into(),
            "Muscle_Skeletal".into(),
        ]);
        assert_eq!(got, vec![Tissue::Brain, Tissue::SkeletalMuscle]);
    }

    #[test]
    fn prose_contexts_are_scanned_for_unambiguous_cell_model_terms() {
        assert_eq!(
            mentioned_in(
                "Human iPSC-derived NGN2 glutamatergic neurons (Rarebase Function screen)"
            ),
            vec![Tissue::Brain]
        );
        assert_eq!(
            mentioned_in("primary human skeletal myotubes, 48 h"),
            vec![Tissue::SkeletalMuscle]
        );
        assert_eq!(
            mentioned_in("SigCom LINCS L1000 A549 (z=1.73, dose=10 uM, time=24 h)"),
            vec![]
        );
    }

    #[test]
    fn bare_cortex_in_prose_names_nothing() {
        // Excluded on purpose: `cortex` is a kidney and an adrenal subregion
        // as well as a brain one, and reading it as brain is exactly the bug
        // this module exists for. A context that says only "cortex" yields
        // nothing and the caller withholds rather than guessing.
        assert_eq!(mentioned_in("cortex homogenate"), vec![]);
        assert_eq!(mentioned_in("renal cortex biopsy"), vec![]);
        // But an unambiguous neuronal term in the same sentence is found.
        assert_eq!(mentioned_in("cortical neurons"), vec![Tissue::Brain]);
    }

    #[test]
    fn a_context_naming_two_tissues_reports_both() {
        let got = mentioned_in("co-culture of iPSC neurons and cardiomyocytes");
        assert_eq!(got, vec![Tissue::Brain, Tissue::Heart]);
    }

    #[test]
    fn bbb_penetration_is_required_only_for_brain() {
        assert!(Tissue::Brain.needs_bbb_penetration());
        assert!(!Tissue::SkeletalMuscle.needs_bbb_penetration());
        assert!(!Tissue::PeripheralNerve.needs_bbb_penetration());
    }

    const EVERY_TISSUE: [Tissue; 17] = [
        Tissue::Brain,
        Tissue::PeripheralNerve,
        Tissue::SkeletalMuscle,
        Tissue::Heart,
        Tissue::Blood,
        Tissue::Bone,
        Tissue::Breast,
        Tissue::Cervix,
        Tissue::Endometrium,
        Tissue::Intestine,
        Tissue::Kidney,
        Tissue::Liver,
        Tissue::Lung,
        Tissue::LymphoidSystem,
        Tissue::Pancreas,
        Tissue::Prostate,
        Tissue::Skin,
    ];

    #[test]
    fn every_category_label_classifies_back_to_its_own_category() {
        // A report prints `label()`; if that string did not resolve to the
        // same category, a label written by this module could not be read by
        // it, and the round trip would land in `Unknown`.
        for t in EVERY_TISSUE {
            assert_eq!(classify(t.label()), Classified::Known(t), "{t:?}");
            assert_eq!(t.to_string(), t.label());
        }
    }

    #[test]
    fn a_growth_readout_speaks_only_to_dividing_tissues() {
        let silent: Vec<Tissue> = EVERY_TISSUE
            .into_iter()
            .filter(|t| !t.fitness_readout_is_informative())
            .collect();
        assert_eq!(
            silent,
            vec![
                Tissue::Brain,
                Tissue::PeripheralNerve,
                Tissue::SkeletalMuscle,
                Tissue::Heart
            ]
        );
        assert!(fitness_readout_is_relevant(&["Liver".into()]));
        // One unclassifiable tissue makes the whole case unknown, and unknown
        // is the conservative direction.
        assert!(!fitness_readout_is_relevant(&[
            "Liver".into(),
            "Not_A_Tissue".into()
        ]));
        assert!(!fitness_readout_is_relevant(&[]));
    }

    #[test]
    fn every_way_of_not_matching_gives_its_own_reason() {
        let brain = vec!["Brain_Cortex".to_string()];
        let cases = [
            (
                match_evidence(&brain, "NGN2 neurons"),
                "measured in brain, the case's target tissue",
            ),
            (
                match_evidence(&brain, "Liver"),
                "measured in liver, but the case's target tissue is brain",
            ),
            (
                match_evidence(&brain, "epithelium"),
                "names no specific organ",
            ),
            (
                match_evidence(&brain, ""),
                "is not in dr_core::tissue's vocabulary",
            ),
            (
                match_evidence(&["Not_A_Tissue".into()], "Liver"),
                "the case's target tissue \"Not_A_Tissue\" is not in",
            ),
            (match_evidence(&[], "Liver"), "names no target tissue"),
        ];
        for (m, expected) in &cases {
            assert!(m.reason().contains(expected), "{m:?}: {}", m.reason());
        }
        // Only the first is a match; the other five block Slot 3.
        let matched: Vec<bool> = cases.iter().map(|(m, _)| m.is_match()).collect();
        assert_eq!(matched, vec![true, false, false, false, false, false]);
        assert!(matches!(cases[3].0, TissueMatch::UnknownEvidence { .. }));
        assert!(matches!(cases[4].0, TissueMatch::UnknownTarget { .. }));
    }
}
