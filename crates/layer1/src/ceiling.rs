//! Layer 1c — The upregulation ceiling (`ARCHITECTURE.md` §3.1c).
//!
//! Because paralog compensation deliberately pushes a gene **up**, oncogenic
//! and gain-of-function toxicity liabilities are a gating constraint in Layer 1,
//! not an afterthought. A paralog with a [`RiskTier::Prohibitive`] ceiling is
//! dropped before Layer 2 spends anything on it; a paralog with a
//! [`RiskTier::Moderate`] ceiling (like CDKL2's EMT/neoplasm flag) survives
//! with its ceiling flags explicitly attached for Slot 4.

use dr_core::{Provenance, RiskTier};
use dr_sources::opentargets::TargetProfile;
use dr_sources::pubtator::{Relation, RelationType};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CeilingFlag {
    pub summary: String,
    pub tier: RiskTier,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CeilingAssessment {
    pub risk_tier: RiskTier,
    pub flags: Vec<CeilingFlag>,
}

impl CeilingAssessment {
    /// True when this gene cannot be safely upregulated and must be dropped by Layer 1.
    pub fn blocks_target(&self) -> bool {
        self.risk_tier == RiskTier::Prohibitive
    }
}

/// Evaluate the upregulation ceiling for a candidate gene from Open Targets
/// safety liabilities / cancer hallmarks and PubTator directional disease relations.
pub fn evaluate_ceiling(
    ot_profile: Option<(&TargetProfile, &Provenance)>,
    pubtator_relations: &[Relation],
    pubtator_provenance: Option<&Provenance>,
) -> CeilingAssessment {
    let mut flags = Vec::new();

    if let Some((profile, prov)) = ot_profile {
        for hallmark in profile.cancer_hallmarks() {
            let promotes = hallmark
                .impact
                .as_deref()
                .map(|i| i.eq_ignore_ascii_case("promotes"))
                .unwrap_or(false);
            let tier = if promotes {
                RiskTier::Moderate
            } else {
                RiskTier::Low
            };
            if tier > RiskTier::Low {
                flags.push(CeilingFlag {
                    summary: format!(
                        "Open Targets cancer hallmark: {} ({})",
                        hallmark.label,
                        hallmark.impact.as_deref().unwrap_or("unspecified")
                    ),
                    tier,
                    provenance: prov.clone(),
                });
            }
        }

        for liab in &profile.safety_liabilities {
            let has_activation_hazard = liab.effects.iter().any(|e| {
                e.direction
                    .as_deref()
                    .map(|d| d.eq_ignore_ascii_case("Activation"))
                    .unwrap_or(false)
            });
            let event_name = liab.event.as_deref().unwrap_or("unspecified safety event");
            let is_severe_oncogenic = event_name.to_ascii_lowercase().contains("carcinogen")
                || event_name.to_ascii_lowercase().contains("malignant");
            let tier = if has_activation_hazard && is_severe_oncogenic {
                RiskTier::Prohibitive
            } else if has_activation_hazard {
                RiskTier::Moderate
            } else {
                RiskTier::Low
            };
            if tier > RiskTier::Low {
                flags.push(CeilingFlag {
                    summary: format!("Open Targets safety liability: {event_name}"),
                    tier,
                    provenance: prov.clone(),
                });
            }
        }
    }

    if let Some(prov) = pubtator_provenance {
        for rel in pubtator_relations {
            let is_up_disease =
                matches!(rel.relation, RelationType::Stimulate | RelationType::Cause)
                    && (rel.source.starts_with("@DISEASE_") || rel.target.starts_with("@DISEASE_"));
            if is_up_disease {
                let disease = if rel.source.starts_with("@DISEASE_") {
                    &rel.source
                } else {
                    &rel.target
                };
                let lower = disease.to_ascii_lowercase();
                if lower.contains("neoplasm")
                    || lower.contains("cancer")
                    || lower.contains("carcinoma")
                    || lower.contains("tumor")
                    || lower.contains("metastasis")
                {
                    flags.push(CeilingFlag {
                        summary: format!(
                            "PubTator directional oncogenic relation: {:?} {} ({} pub(s))",
                            rel.relation, disease, rel.publications
                        ),
                        tier: RiskTier::Moderate,
                        provenance: prov.clone(),
                    });
                }
            }
        }
    }

    let risk_tier = flags.iter().map(|f| f.tier).max().unwrap_or(RiskTier::Low);

    CeilingAssessment { risk_tier, flags }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use dr_core::provenance::DbSource;
    use dr_sources::opentargets::{CancerHallmark, Hallmarks, SafetyEffect, SafetyLiability};

    fn db_prov(source: DbSource) -> Provenance {
        Provenance::database(source, "test", Utc::now())
    }

    #[test]
    fn cdkl2_pubtator_neoplasm_stimulate_flags_moderate_ceiling() {
        // Verified against live PubTator `/relations?e1=@GENE_CDKL2` on 2026-10-18:
        // `stimulate, @DISEASE_Neoplasm_Metastasis, @GENE_CDKL2, 1`
        let rels = vec![Relation {
            relation: RelationType::Stimulate,
            source: "@DISEASE_Neoplasm_Metastasis".into(),
            target: "@GENE_CDKL2".into(),
            publications: 1,
        }];
        let p = db_prov(DbSource::PubTator);
        let c = evaluate_ceiling(None, &rels, Some(&p));
        assert_eq!(c.risk_tier, RiskTier::Moderate);
        assert!(!c.blocks_target());
        assert_eq!(c.flags.len(), 1);
    }

    #[test]
    fn activation_carcinogenicity_liability_blocks_target() {
        let profile = TargetProfile {
            id: "ENSG00000000001".into(),
            approved_symbol: "ONCO1".into(),
            safety_liabilities: vec![SafetyLiability {
                event: Some("Malignant carcinogenicity".into()),
                event_id: None,
                effects: vec![SafetyEffect {
                    direction: Some("Activation".into()),
                    dosing: None,
                }],
                biosamples: vec![],
            }],
            hallmarks: Some(Hallmarks {
                cancer_hallmarks: vec![CancerHallmark {
                    label: "proliferative signalling".into(),
                    description: String::new(),
                    impact: Some("promotes".into()),
                }],
            }),
            mouse_phenotypes: vec![],
        };
        let p = db_prov(DbSource::OpenTargets);
        let c = evaluate_ceiling(Some((&profile, &p)), &[], None);
        assert_eq!(c.risk_tier, RiskTier::Prohibitive);
        assert!(c.blocks_target());
    }

    fn liability(event: Option<&str>, direction: Option<&str>) -> SafetyLiability {
        SafetyLiability {
            event: event.map(String::from),
            event_id: None,
            effects: vec![SafetyEffect {
                direction: direction.map(String::from),
                dosing: None,
            }],
            biosamples: vec![],
        }
    }

    #[test]
    fn only_activation_hazards_flag_and_only_oncogenic_ones_block() {
        let profile = TargetProfile {
            id: "ENSG00000000002".into(),
            approved_symbol: "GENE2".into(),
            safety_liabilities: vec![
                // Raising the gene is the intervention, so an activation hazard
                // matters and an inhibition hazard does not.
                liability(Some("cardiac arrhythmia"), Some("Activation")),
                liability(Some("hepatotoxicity"), Some("Inhibition")),
                liability(None, None),
            ],
            hallmarks: Some(Hallmarks {
                cancer_hallmarks: vec![CancerHallmark {
                    label: "evading growth suppressors".into(),
                    description: String::new(),
                    impact: Some("suppresses".into()),
                }],
            }),
            mouse_phenotypes: vec![],
        };
        let p = db_prov(DbSource::OpenTargets);
        let c = evaluate_ceiling(Some((&profile, &p)), &[], None);
        assert_eq!(c.risk_tier, RiskTier::Moderate);
        assert!(!c.blocks_target());
        assert_eq!(c.flags.len(), 1);
        assert_eq!(
            c.flags[0].summary,
            "Open Targets safety liability: cardiac arrhythmia"
        );
    }

    #[test]
    fn a_pubtator_relation_flags_only_when_it_raises_an_oncogenic_disease() {
        let rel = |relation, source: &str, target: &str| Relation {
            relation,
            source: source.into(),
            target: target.into(),
            publications: 2,
        };
        let rels = vec![
            // Disease on the target side, named by any of the oncogenic terms.
            rel(
                RelationType::Cause,
                "@GENE_X",
                "@DISEASE_Carcinoma_Hepatocellular",
            ),
            rel(RelationType::Stimulate, "@DISEASE_Breast_Cancer", "@GENE_X"),
            rel(RelationType::Stimulate, "@DISEASE_Brain_Tumor", "@GENE_X"),
            // A disease, but not an oncogenic one.
            rel(RelationType::Stimulate, "@DISEASE_Epilepsy", "@GENE_X"),
            // Not a disease at all, and not a raising relation.
            rel(RelationType::Stimulate, "@GENE_Y", "@GENE_X"),
            rel(RelationType::Associate, "@DISEASE_Neoplasms", "@GENE_X"),
        ];
        let p = db_prov(DbSource::PubTator);
        let c = evaluate_ceiling(None, &rels, Some(&p));
        assert_eq!(c.flags.len(), 3);
        assert_eq!(c.risk_tier, RiskTier::Moderate);
        assert!(c.flags[0].summary.contains("Carcinoma_Hepatocellular"));

        // Relations whose provenance was never recorded are not read.
        assert!(evaluate_ceiling(None, &rels, None).flags.is_empty());
    }
}
