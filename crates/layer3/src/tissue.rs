//! Layer 3 Rule 3 — Tissue / Context Plausibility (`Slot::TissueContext`, `ARCHITECTURE.md` §6 & §10).
//!
//! Enforces two strict rules for filling Slot 3 (`TissueContext`):
//! 1. **Disease-relevant measurement context (`OQ-1`):** A compound whose only
//!    perturbation measurement comes from an unrelated cancer cell line in L1000
//!    (e.g. `PC3` prostate cancer, `THP1` leukemia, `HELA` cervical cancer) or
//!    an unrelated organ (e.g. pancreatic islets when the disease targets
//!    skeletal muscle) **cannot** fill Slot 3 (`TissueContext`). It is withheld
//!    from 4-slot candidate emission and surfaced in the `WithheldCandidates` /
//!    `ProposedScreen` audit table.
//! 2. **Target expression & tissue delivery (BBB / muscle uptake):** The target
//!    gene must be expressed in the case's `target_tissues` and the compound
//!    must reach that tissue compartment (e.g. Blood-Brain Barrier penetration
//!    for `Brain_*` CNS targets, or OCT3/`SLC22A3` skeletal muscle uptake for
//!    `Muscle_Skeletal`).

use dr_core::evidence::{ClaimType, Confidence, Evidence};
use dr_core::gene::GeneRef;
use dr_core::ids::EvidenceId;
use dr_core::provenance::Provenance;
use dr_core::transfer::TransferredTissue;
use dr_layer2::replication::TissueReplication;
use dr_layer2::signature::SignatureSourceKind;
use dr_layer2::transfer::TransferEvidence;
use serde::{Deserialize, Serialize};

/// Outcome of evaluating Slot 3 (`TissueContext`) for a compound->target effect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TissueEvaluation {
    /// Filled `Slot::TissueContext` evidence if the measurement and pharmacology
    /// match the case's target tissues; `None` when withheld.
    pub slot3_evidence: Option<Evidence>,
    /// Detailed explanation of why Slot 3 was filled or why it was withheld.
    pub rationale: String,
    /// True if withheld specifically because the measurement came from an
    /// unrelated cancer cell line or non-target tissue (`OQ-1`).
    pub needs_tissue_matched_screen: bool,
    /// Set when `slot3_evidence` is a tumour-line measurement carried to the
    /// case's tissue at a measured weight (`D-067`). Whether that is enough
    /// to fill Slot 3 is the run's policy, applied by the caller.
    pub transferred: Option<TransferredTissue>,
}

/// Curated tissue pharmacokinetic / blood-brain-barrier / transporter delivery profile
/// for known small-molecule candidates.
#[derive(Debug, Clone, Copy)]
struct DeliveryProfile {
    compound_upper: &'static str,
    crosses_bbb: bool,
    reaches_skeletal_muscle: bool,
    delivery_note: &'static str,
}

const KNOWN_DELIVERY_PROFILES: &[DeliveryProfile] = &[
    DeliveryProfile {
        compound_upper: "ALLOPURINOL",
        crosses_bbb: true,
        reaches_skeletal_muscle: true,
        delivery_note: "Allopurinol and its active metabolite oxypurinol cross the human blood-brain barrier (CSF:plasma ~0.3-0.5; Togha 2007 / Zagnoni 1994 clinical epilepsy RCTs) and distribute to CNS neurons.",
    },
    DeliveryProfile {
        compound_upper: "METFORMIN",
        crosses_bbb: true,
        reaches_skeletal_muscle: true,
        delivery_note: "Metformin is actively transported into skeletal muscle myofibers via OCT3 (SLC22A3) and activates skeletal muscle AMPK/ADSS2 in vivo (Cheng et al. 2022, PMID:36058289).",
    },
    DeliveryProfile {
        compound_upper: "D-RIBOSE",
        crosses_bbb: false,
        reaches_skeletal_muscle: true,
        delivery_note: "Oral D-ribose is rapidly absorbed and taken up by skeletal and cardiac muscle to replenish phosphoribosyl pyrophosphate (PRPP) pools.",
    },
];

/// Check whether `measurement_context` matches any of the case's `target_tissues`.
pub fn context_matches_target_tissues(
    measurement_context: &str,
    target_tissues: &[String],
) -> bool {
    // `D-032`. Three defects in the string version this replaces:
    //
    // 1. An empty `target_tissues` returned `true`, so a case whose target
    //    tissue we do not know had every measurement context accepted. That
    //    is `D-020`'s fail-open, and Slot 3 is the gate it matters most at.
    // 2. The target side tested `contains("cortex")`, which GTEx's
    //    `Kidney_Cortex` satisfies, so a kidney case wanted neurons.
    // 3. `wants_muscle` folded in `heart` and `myo`, so a cardiac case was
    //    satisfied by a skeletal-muscle measurement and the reverse.
    //
    // The target side is a vocabulary term, so it resolves through `classify`.
    // The context side is prose, so it is scanned for unambiguous cell-model
    // terms. Both sides must name the same tissue.
    let wanted = dr_core::tissue::resolve_all(target_tissues);
    if wanted.is_empty() {
        return false;
    }
    let measured = dr_core::tissue::mentioned_in(measurement_context);
    measured.iter().any(|m| wanted.contains(m))
}

/// Evaluate Slot 3 (`Slot::TissueContext`) for a candidate.
///
/// Takes the measurement *context* rather than the effect, because that is all
/// it ever read — and because a hit with a direction and no magnitude (`D-033`)
/// still has a context and must still be assessed for tissue plausibility.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_tissue_context(
    compound: &str,
    target: &GeneRef,
    measurement_context: &str,
    // Passed separately now that the effect size is no longer guaranteed to
    // exist (`D-033`). The retrieval and its query date always do.
    measurement_provenance: &Provenance,
    source_kind: Option<SignatureSourceKind>,
    tissue_matched_flag: bool,
    replication: &TissueReplication,
    transfer: &TransferEvidence,
    target_tissues: &[String],
) -> TissueEvaluation {
    // Rule 3a (OQ-1, `D-058`, `D-067`): a cancer-cell-line L1000 signature
    // fills Slot 3 only as a transfer at a weight `D-063` measured. Without
    // one it never does.
    let transferred = match transfer {
        TransferEvidence::Weighted(t)
            if source_kind == Some(SignatureSourceKind::SigComLincsL1000)
                && !tissue_matched_flag =>
        {
            Some(t.clone())
        }
        _ => None,
    };
    if source_kind == Some(SignatureSourceKind::SigComLincsL1000)
        && !tissue_matched_flag
        && transferred.is_none()
    {
        return TissueEvaluation {
            slot3_evidence: None,
            rationale: format!(
                "Withheld on Slot 3 (TissueContext): {} -> {} was measured only in an L1000 cell line outside the case's tissues ({}), with {}; demoted to ProposedScreen shortlist per OQ-1.",
                compound,
                target.symbol(),
                measurement_context,
                transfer.describe()
            ),
            needs_tissue_matched_screen: true,
            transferred: None,
        };
    }

    // Rule 3a' (`D-062`, deciding `OQ-27`): an L1000 signature in the target
    // tissue fills Slot 3 only when the drug's effect replicates across its
    // own signatures there. Among thousands of tissue signatures, one extreme
    // rank is what chance produces.
    if source_kind == Some(SignatureSourceKind::SigComLincsL1000)
        && tissue_matched_flag
        && !replication.replicated()
    {
        return TissueEvaluation {
            slot3_evidence: None,
            rationale: format!(
                "Withheld on Slot 3 (TissueContext): {} -> {} has an L1000 signature in the target tissue ({}), and the effect does not replicate across the drug's own signatures there: {}.",
                compound,
                target.symbol(),
                measurement_context,
                replication.describe()
            ),
            needs_tissue_matched_screen: true,
            transferred: None,
        };
    }

    // Rule 3b: Check whether the measurement context matches the disease's target tissues.
    let matches_tissue = tissue_matched_flag
        || transferred.is_some()
        || context_matches_target_tissues(measurement_context, target_tissues);
    if !matches_tissue {
        return TissueEvaluation {
            slot3_evidence: None,
            rationale: format!(
                "Withheld on Slot 3 (TissueContext): {} -> {} was measured in '{}', which does not match case target tissues {:?}; requires confirmation in a disease-relevant cell model.",
                compound,
                target.symbol(),
                measurement_context,
                target_tissues
            ),
            needs_tissue_matched_screen: true,
            transferred: None,
        };
    }

    // Rule 3c: Check tissue delivery (BBB for brain/CNS, skeletal muscle uptake for myopathy).
    let upper = compound.to_ascii_uppercase();
    let delivery = KNOWN_DELIVERY_PROFILES
        .iter()
        .find(|p| upper.contains(p.compound_upper));

    // `D-032`: categories, not substrings. `needs_bbb_penetration` is the
    // property that actually governs the delivery check below.
    let wanted = dr_core::tissue::resolve_all(target_tissues);
    let wants_brain = wanted
        .iter()
        .any(dr_core::tissue::Tissue::needs_bbb_penetration);
    let wants_muscle = wanted.contains(&dr_core::tissue::Tissue::SkeletalMuscle);

    if let Some(prof) = delivery {
        if wants_brain && !prof.crosses_bbb {
            return TissueEvaluation {
                slot3_evidence: None,
                rationale: format!(
                    "Withheld on Slot 3 (TissueContext): {} does not cross the blood-brain barrier for CNS target tissues {:?}.",
                    compound, target_tissues
                ),
                needs_tissue_matched_screen: false,
                transferred: None,
            };
        }
        if wants_muscle && !prof.reaches_skeletal_muscle {
            return TissueEvaluation {
                slot3_evidence: None,
                rationale: format!(
                    "Withheld on Slot 3 (TissueContext): {} lacks skeletal muscle bioavailability for target tissues {:?}.",
                    compound, target_tissues
                ),
                needs_tissue_matched_screen: false,
                transferred: None,
            };
        }
    }

    // A replicated L1000 hit is a gene's rank across signatures: it shows the
    // direction repeats in this cell type, not how much the target moves.
    if let Some(t) = &transferred {
        return transferred_evaluation(
            compound,
            target,
            measurement_context,
            measurement_provenance,
            target_tissues,
            delivery.map(|d| d.delivery_note),
            t,
        );
    }

    let default_note = if source_kind == Some(SignatureSourceKind::SigComLincsL1000) {
        "The direction replicates across the drug's signatures in this cell type; a rank is not a measured amount of target engagement."
    } else {
        "Direct measurement in disease-relevant tissue model confirms target engagement in context."
    };
    let delivery_note = delivery.map(|d| d.delivery_note).unwrap_or(default_note);
    let tissue_list = if target_tissues.is_empty() {
        "target tissue".to_string()
    } else {
        target_tissues.join(", ")
    };

    let statement = format!(
        "{} engages {} in disease-relevant context ({}) matching [{}]. {}",
        compound,
        target.symbol(),
        measurement_context,
        tissue_list,
        delivery_note
    );

    let ev_id_slug: String = format!("slot3-{}-{}", compound, target.symbol())
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();

    let ev = Evidence {
        id: EvidenceId::new(ev_id_slug).unwrap(),
        claim: ClaimType::ExpressedIn,
        subject: target.symbol().to_string(),
        object: tissue_list,
        provenance: measurement_provenance.clone(),
        confidence: Confidence::new(0.85).unwrap(),
        statement: statement.clone(),
    };

    TissueEvaluation {
        slot3_evidence: Some(ev),
        rationale: statement,
        needs_tissue_matched_screen: false,
        transferred: None,
    }
}

fn slug(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// Slot 3 evidence for a tumour-line hit carried to the case's tissue
/// (`D-067`). Its provenance is `Inferred`, because "the drug moves this gene
/// in neurons" is reasoned from a measurement somewhere else, and its
/// confidence is the measured transfer weight.
fn transferred_evaluation(
    compound: &str,
    target: &GeneRef,
    measurement_context: &str,
    measurement_provenance: &Provenance,
    target_tissues: &[String],
    delivery_note: Option<&str>,
    t: &TransferredTissue,
) -> TissueEvaluation {
    let statement = format!(
        "{} moves {} in the route's direction in {}; carried to [{}] from a tumour-line signature, {}.{}",
        compound,
        target.symbol(),
        measurement_context,
        target_tissues.join(", "),
        t.describe(),
        delivery_note.map(|n| format!(" {n}")).unwrap_or_default()
    );
    let source = EvidenceId::new(slug(&format!(
        "l1000-{}",
        measurement_provenance.citation()
    )))
    .expect("non-empty slug");
    let ev = Evidence {
        id: EvidenceId::new(slug(&format!(
            "slot3-transfer-{}-{}",
            compound,
            target.symbol()
        )))
        .expect("non-empty slug"),
        claim: ClaimType::ExpressedIn,
        subject: target.symbol().to_string(),
        object: t.transfer.to.label().to_string(),
        provenance: Provenance::inferred(
            vec![source],
            format!(
                "tissue transfer from {} at a weight measured in `D-063` ({})",
                measurement_provenance.citation(),
                dr_core::transfer::SOURCE
            ),
        ),
        confidence: Confidence::new(t.transfer.weight).expect("measured weight is in [0, 1]"),
        statement: statement.clone(),
    };
    TissueEvaluation {
        slot3_evidence: Some(ev),
        rationale: statement,
        needs_tissue_matched_screen: true,
        transferred: Some(t.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::evidence::{ExperimentalCondition, Levels, Measurand, MeasuredEffect};
    use dr_core::gene::known;
    use dr_core::ids::Pmid;
    use dr_core::provenance::Provenance;

    #[test]
    fn cancer_line_l1000_and_non_target_tissue_are_withheld_while_ngn2_and_muscle_pass() {
        let cdkl2 = known::cdkl2().unwrap();
        let adss2 = known::adss2().unwrap();
        let p = Provenance::primary(Pmid::new(36058289).unwrap(), None);

        // 1. Cancer cell line L1000 hit -> withheld on Slot 3
        let pc3_eff = MeasuredEffect::new(
            "pinitol",
            cdkl2.clone(),
            1.61,
            Measurand::Transcript,
            "SigCom LINCS L1000 PC3",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            p.clone(),
        )
        .unwrap();
        let eval_pc3 = evaluate_tissue_context(
            "pinitol",
            &cdkl2,
            pc3_eff.context(),
            pc3_eff.provenance(),
            Some(SignatureSourceKind::SigComLincsL1000),
            false,
            &TissueReplication::NotApplicable,
            &dr_layer2::transfer::TransferEvidence::NotApplicable,
            &["Brain_Cortex".into()],
        );
        assert!(eval_pc3.slot3_evidence.is_none());
        assert!(eval_pc3.needs_tissue_matched_screen);

        // 2. Pancreatic islets for a skeletal muscle disease -> withheld on Slot 3
        let islet_eff = MeasuredEffect::new(
            "imeglimin",
            adss2.clone(),
            0.75,
            Measurand::TranscriptAndProtein,
            "Pancreatic islets (mRNA and protein expression)",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            p.clone(),
        )
        .unwrap();
        let eval_islet = evaluate_tissue_context(
            "imeglimin",
            &adss2,
            islet_eff.context(),
            islet_eff.provenance(),
            None,
            false,
            &TissueReplication::NotApplicable,
            &dr_layer2::transfer::TransferEvidence::NotApplicable,
            &["Muscle_Skeletal".into()],
        );
        assert!(eval_islet.slot3_evidence.is_none());
        assert!(eval_islet.needs_tissue_matched_screen);

        // 3. Allopurinol in NGN2 cortical neurons for Brain_Cortex -> passes Slot 3
        let ngn2_eff = MeasuredEffect::new(
            "Allopurinol",
            cdkl2.clone(),
            1.34,
            Measurand::Transcript,
            "Human iPSC-derived NGN2 glutamatergic neurons",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            p.clone(),
        )
        .unwrap();
        let eval_ngn2 = evaluate_tissue_context(
            "Allopurinol",
            &cdkl2,
            ngn2_eff.context(),
            ngn2_eff.provenance(),
            Some(SignatureSourceKind::DirectCellScreen),
            true,
            &TissueReplication::NotApplicable,
            &dr_layer2::transfer::TransferEvidence::NotApplicable,
            &["Brain_Cortex".into()],
        );
        assert!(eval_ngn2.slot3_evidence.is_some());
        assert!(!eval_ngn2.needs_tissue_matched_screen);

        // 4. Metformin in rat skeletal muscle in vivo for Muscle_Skeletal -> passes Slot 3
        let met_eff = MeasuredEffect::new(
            "Metformin",
            adss2.clone(),
            0.85,
            Measurand::TranscriptAndProtein,
            "Rat skeletal muscle in vivo (qPCR + Western blot)",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            p,
        )
        .unwrap();
        let eval_met = evaluate_tissue_context(
            "Metformin",
            &adss2,
            met_eff.context(),
            met_eff.provenance(),
            None,
            false,
            &TissueReplication::NotApplicable,
            &dr_layer2::transfer::TransferEvidence::NotApplicable,
            &["Muscle_Skeletal".into()],
        );
        assert!(eval_met.slot3_evidence.is_some());
        assert!(!eval_met.needs_tissue_matched_screen);

        // 5. D-ribose does not cross BBB for Brain_Cortex -> withheld on Slot 3
        let rib_eff = MeasuredEffect::new(
            "D-ribose",
            cdkl2.clone(),
            0.50,
            Measurand::Transcript,
            "Brain cortex neuron culture",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            Provenance::primary(Pmid::new(36058289).unwrap(), None),
        )
        .unwrap();
        let eval_rib = evaluate_tissue_context(
            "D-ribose",
            &cdkl2,
            rib_eff.context(),
            rib_eff.provenance(),
            None,
            true,
            &TissueReplication::NotApplicable,
            &dr_layer2::transfer::TransferEvidence::NotApplicable,
            &["Brain_Cortex".into()],
        );
        assert!(eval_rib.slot3_evidence.is_none());
        assert!(eval_rib.rationale.contains("blood-brain barrier"));
    }

    /// `D-062`: a tissue-matched L1000 hit fills Slot 3 only when its drug's
    /// effect replicates. Untested and failed are both withheld, and say which.
    #[test]
    fn a_tissue_matched_l1000_hit_fills_slot_three_only_when_it_replicates() {
        use dr_layer2::replication::ReplicationTest;
        let cdkl2 = known::cdkl2().unwrap();
        let prov = Provenance::primary(Pmid::new(36058289).unwrap(), None);
        let test = |in_tail, q_value| {
            TissueReplication::Tested(ReplicationTest {
                cell_lines: vec!["NEU".into()],
                signatures: 6,
                in_tail,
                table_signatures: 4452,
                tail_cutoff_rank: 11_950,
                null_rate: 0.05,
                p_value: q_value,
                q_value,
                compounds_tested: 2417,
                tests_corrected: 2417,
            })
        };
        let eval = |replication: &TissueReplication| {
            evaluate_tissue_context(
                "Celecoxib",
                &cdkl2,
                "SigCom LINCS L1000 NEU gene rank 12326 of 12327",
                &prov,
                Some(SignatureSourceKind::SigComLincsL1000),
                true,
                replication,
                &dr_layer2::transfer::TransferEvidence::NotApplicable,
                &["Brain_Cortex".into()],
            )
        };

        let untested = eval(&TissueReplication::NotTested);
        assert!(untested.slot3_evidence.is_none());
        assert!(untested.rationale.contains("replication not tested"));

        let failed = eval(&test(1, 1.0));
        assert!(failed.slot3_evidence.is_none());
        assert!(
            failed
                .rationale
                .contains("in 1 of this drug's 6 signature(s)"),
            "{}",
            failed.rationale
        );

        let passed = eval(&test(5, 0.001));
        assert!(passed.slot3_evidence.is_some(), "{}", passed.rationale);
        assert!(
            passed
                .rationale
                .contains("not a measured amount of target engagement")
                && !passed.rationale.contains("confirms target engagement"),
            "a rank is not reported as measured engagement: {}",
            passed.rationale
        );

        // The bar is q <= 0.05, inclusive.
        assert!(eval(&test(4, 0.05)).slot3_evidence.is_some());
        assert!(eval(&test(4, 0.050_001)).slot3_evidence.is_none());
    }

    #[test]
    fn a_case_with_no_classifiable_tissue_matches_no_context() {
        // Never a match: crediting Slot 3 to a case whose target tissue we do
        // not know is `D-020`'s fail-open shape (invariant 6).
        assert!(!context_matches_target_tissues("NGN2 neurons", &[]));
        assert!(!context_matches_target_tissues(
            "NGN2 neurons",
            &["Not_A_Tissue".into()]
        ));
        assert!(context_matches_target_tissues(
            "NGN2 neurons",
            &["Brain_Cortex".into()]
        ));
    }

    #[test]
    fn a_literature_measurement_in_the_wrong_tissue_is_withheld_with_both_tissues_named() {
        let cdkl2 = known::cdkl2().unwrap();
        let p = Provenance::primary(Pmid::new(38326557).unwrap(), None);
        let eval = evaluate_tissue_context(
            "Allopurinol",
            &cdkl2,
            "primary hepatocytes",
            &p,
            None,
            false,
            &TissueReplication::NotApplicable,
            &dr_layer2::transfer::TransferEvidence::NotApplicable,
            &[],
        );
        assert!(eval.slot3_evidence.is_none());
        assert!(eval.needs_tissue_matched_screen);
        assert!(
            eval.rationale.contains("'primary hepatocytes'"),
            "{}",
            eval.rationale
        );
    }
}
