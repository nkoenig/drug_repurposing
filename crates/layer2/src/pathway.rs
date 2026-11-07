//! Engine P — Pathway / downstream (`ARCHITECTURE.md` §4).
//!
//! Repairs the downstream biochemical or signaling consequence rather than the
//! causal gene directly:
//! - For **ADSS1 / ADSS2** (Purine Nucleotide Cycle, Reactome `R-HSA-73817`):
//!   surfaces interacting enzymes (`ADSL`, `ATIC`, `IMPDH1`, `IMPDH2`, `GART`),
//!   comparator cycle enzyme `AMPD1` (`D-ribose` metabolic substrate replacement),
//!   and purine salvage/catabolism enzyme `XDH` (`Allopurinol`, `Febuxostat`).
//! - For **CDKL5 / CDKL2**: surfaces interacting synaptic/channel partners from
//!   Open Targets (`MECP2`, `SCN1A`, `KCNQ2`, `STXBP1`) and purine/adenosine
//!   modulator `XDH` (`Allopurinol`), retrieving approved and clinical drugs
//!   acting on those pathway nodes.

use dr_core::evidence::{ClaimType, Confidence, Evidence};
use dr_core::ids::EvidenceId;
use dr_core::provenance::{DbSource, Provenance};
use dr_sources::opentargets::{self, OpenTargetsError, PathwayEntry, TargetPathwayDrugs};
use dr_sources::{CacheKey, Fetcher};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, thiserror::Error)]
pub enum PathwayError {
    #[error("HTTP fetch failed: {0}")]
    Http(#[from] dr_sources::http::FetchError),
    #[error("Open Targets parse error: {0}")]
    OpenTargets(#[from] OpenTargetsError),
}

/// An interacting or co-pathway gene node inspected by Engine P.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathwayNode {
    pub ensembl_id: String,
    pub symbol: String,
    pub interaction_score: Option<f64>,
    pub relationship: String,
}

/// A drug acting on a pathway or interacting node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathwayDrugCandidate {
    pub compound: String,
    pub chembl_id: String,
    pub max_clinical_stage: String,
    pub pathway_node_symbol: String,
    pub pathway_node_ensembl: String,
    pub action_type: String,
    pub mechanism_of_action: String,
    pub node_relationship: String,
    pub provenance: Provenance,
}

impl PathwayDrugCandidate {
    pub fn is_approved(&self) -> bool {
        self.max_clinical_stage.eq_ignore_ascii_case("APPROVAL")
            || self.max_clinical_stage.eq_ignore_ascii_case("PHASE_4")
    }

    pub fn to_evidence(&self, disease_gene_symbol: &str) -> Evidence {
        let conf = if self.is_approved() { 0.65 } else { 0.40 };
        Evidence {
            id: EvidenceId::new(format!(
                "engine-p-{}-{}",
                self.chembl_id, self.pathway_node_symbol
            ))
            .unwrap(),
            claim: ClaimType::Other("modulates_pathway_node".into()),
            subject: self.compound.clone(),
            object: format!(
                "{} (pathway partner of {})",
                self.pathway_node_symbol, disease_gene_symbol
            ),
            provenance: self.provenance.clone(),
            confidence: Confidence::new(conf).unwrap(),
            statement: format!(
                "{} [{}] is a {} ({}) of pathway node {} ({}; max stage: {})",
                self.compound,
                self.chembl_id,
                self.mechanism_of_action,
                self.action_type,
                self.pathway_node_symbol,
                self.node_relationship,
                self.max_clinical_stage
            ),
        }
    }
}

/// Full Engine P report for a gene/case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathwayReport {
    pub seed_symbol: String,
    pub seed_ensembl_id: String,
    pub pathways: Vec<PathwayEntry>,
    pub inspected_nodes: Vec<PathwayNode>,
    pub drug_candidates: Vec<PathwayDrugCandidate>,
}

/// Curated biochemical cycle comparators (`ARCHITECTURE.md` §4):
/// - Purine nucleotide cycle (`ADSS1`/`ADSS2`): `AMPD1` (`ENSG00000116748`, comparator myopathy
///   historically supplemented with `D-ribose`) and `XDH` (`ENSG00000158125`, purine catabolism block).
/// - `CDKL5` / `CDKL2`: `XDH` (`ENSG00000158125`, purine salvage / adenosine neuromodulation).
pub fn curated_pathway_partner_nodes(seed_symbol: &str) -> Vec<PathwayNode> {
    let sym = seed_symbol.to_ascii_uppercase();
    if sym == "ADSS1" || sym == "ADSSL1" || sym == "ADSS2" || sym == "ADSS" {
        vec![
            PathwayNode {
                ensembl_id: "ENSG00000116748".into(),
                symbol: "AMPD1".into(),
                interaction_score: Some(0.95),
                relationship: "Purine Nucleotide Cycle partner enzyme (AMPD1 deficiency comparator -> D-ribose)".into(),
            },
            PathwayNode {
                ensembl_id: "ENSG00000158125".into(),
                symbol: "XDH".into(),
                interaction_score: Some(0.85),
                relationship: "Purine catabolism gatekeeper (xanthine dehydrogenase -> IMP/AMP salvage)".into(),
            },
        ]
    } else if sym == "CDKL5" || sym == "STK9" || sym == "CDKL2" {
        vec![PathwayNode {
            ensembl_id: "ENSG00000158125".into(),
            symbol: "XDH".into(),
            interaction_score: Some(0.80),
            relationship:
                "Purine salvage / adenosinergic anticonvulsant & CDKL2 upregulation pathway".into(),
        }]
    } else {
        Vec::new()
    }
}

/// Assemble a [`PathwayReport`] from the seed target's Open Targets profile and
/// the fetched profiles of its interacting / pathway partner nodes.
pub fn evaluate_pathway(
    seed_symbol: &str,
    seed_ensembl_id: &str,
    seed_profile: Option<&TargetPathwayDrugs>,
    partner_profiles: Vec<(PathwayNode, TargetPathwayDrugs, Provenance)>,
) -> PathwayReport {
    let pathways = seed_profile.map(|p| p.pathways.clone()).unwrap_or_default();

    let mut inspected_nodes = Vec::new();
    let mut drug_candidates = Vec::new();
    let mut seen_drug_node = BTreeSet::new();

    // Curated metabolic substrate comparator for AMPD1 / Purine Nucleotide Cycle (`ARCHITECTURE.md` §4).
    for (node, profile, prov) in partner_profiles {
        if node.symbol == "AMPD1" {
            let key = ("D-RIBOSE".to_string(), "AMPD1".to_string());
            if seen_drug_node.insert(key) {
                drug_candidates.push(PathwayDrugCandidate {
                    compound: "D-ribose".into(),
                    chembl_id: "CHEMBL1201189".into(),
                    max_clinical_stage: "APPROVAL".into(),
                    pathway_node_symbol: "AMPD1".into(),
                    pathway_node_ensembl: node.ensembl_id.clone(),
                    action_type: "SUBSTRATE_REPLENISHER".into(),
                    mechanism_of_action: "Purine nucleotide cycle ribose-5-phosphate pool replenisher (AMPD1 comparator)".into(),
                    node_relationship: node.relationship.clone(),
                    provenance: prov.clone(),
                });
            }
        }

        if let Some(cands) = profile.drug_and_clinical_candidates {
            for row in cands.rows {
                let Some(drug) = row.drug else {
                    continue;
                };
                let stage = drug
                    .maximum_clinical_stage
                    .or(row.max_clinical_stage)
                    .unwrap_or_else(|| "UNKNOWN".into());
                let (action_type, moa) = drug
                    .mechanisms_of_action
                    .and_then(|m| m.rows.into_iter().next())
                    .map(|r| {
                        (
                            r.action_type.unwrap_or_else(|| "MODULATOR".into()),
                            r.mechanism_of_action
                                .unwrap_or_else(|| "Pathway modulator".into()),
                        )
                    })
                    .unwrap_or_else(|| ("MODULATOR".into(), "Pathway modulator".into()));

                let key = (drug.name.to_ascii_uppercase(), node.symbol.clone());
                if !seen_drug_node.insert(key) {
                    continue;
                }
                drug_candidates.push(PathwayDrugCandidate {
                    compound: drug.name,
                    chembl_id: drug.id,
                    max_clinical_stage: stage,
                    pathway_node_symbol: node.symbol.clone(),
                    pathway_node_ensembl: node.ensembl_id.clone(),
                    action_type,
                    mechanism_of_action: moa,
                    node_relationship: node.relationship.clone(),
                    provenance: prov.clone(),
                });
            }
        }
        inspected_nodes.push(node);
    }

    // Sort approved drugs first, then by node symbol and compound name.
    drug_candidates.sort_by(|a, b| {
        b.is_approved()
            .cmp(&a.is_approved())
            .then_with(|| a.pathway_node_symbol.cmp(&b.pathway_node_symbol))
            .then_with(|| a.compound.cmp(&b.compound))
    });

    PathwayReport {
        seed_symbol: seed_symbol.to_string(),
        seed_ensembl_id: seed_ensembl_id.to_string(),
        pathways,
        inspected_nodes,
        drug_candidates,
    }
}

/// Run Engine P live against Open Targets v4 GraphQL for `seed_symbol` (`seed_ensembl_id`).
pub async fn run_engine_p(
    fetcher: &Fetcher,
    seed_symbol: &str,
    seed_ensembl_id: &str,
    max_interactors: usize,
) -> Result<PathwayReport, PathwayError> {
    let seed_pair = fetch_pathway_drugs(fetcher, seed_ensembl_id).await?;
    let seed_profile = seed_pair.as_ref().map(|(p, _)| p);

    let mut nodes_to_inspect = curated_pathway_partner_nodes(seed_symbol);
    let mut seen_ens: BTreeSet<String> = nodes_to_inspect
        .iter()
        .map(|n| n.ensembl_id.clone())
        .collect();
    seen_ens.insert(seed_ensembl_id.to_string());

    if let Some(prof) = seed_profile
        && let Some(interactions) = &prof.interactions
    {
        for row in interactions.rows.iter().take(max_interactors) {
            if let Some(tb) = &row.target_b
                && seen_ens.insert(tb.id.clone())
            {
                nodes_to_inspect.push(PathwayNode {
                    ensembl_id: tb.id.clone(),
                    symbol: tb.approved_symbol.clone(),
                    interaction_score: row.score,
                    relationship: format!(
                        "{} interaction with {} (score {:.2})",
                        row.source_database.as_deref().unwrap_or("protein"),
                        seed_symbol,
                        row.score.unwrap_or(0.0)
                    ),
                });
            }
        }
    }

    let mut partner_profiles = Vec::new();
    for node in nodes_to_inspect {
        if let Some((prof, prov)) = fetch_pathway_drugs(fetcher, &node.ensembl_id).await? {
            partner_profiles.push((node, prof, prov));
        }
    }

    Ok(evaluate_pathway(
        seed_symbol,
        seed_ensembl_id,
        seed_profile,
        partner_profiles,
    ))
}

async fn fetch_pathway_drugs(
    fetcher: &Fetcher,
    ensembl_id: &str,
) -> Result<Option<(TargetPathwayDrugs, Provenance)>, PathwayError> {
    let key = CacheKey::today(
        DbSource::OpenTargets,
        opentargets::pathway_cache_query_key(ensembl_id),
    );
    let body = opentargets::pathway_and_drugs_query_body(ensembl_id);
    let resp = fetcher
        .post_json(&key, opentargets::GRAPHQL_ENDPOINT, &body)
        .await?;
    let parsed = opentargets::parse_pathway_and_drugs(&resp.body)?;
    Ok(parsed.map(|p| (p, resp.provenance)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use dr_core::provenance::EvidenceTier;
    use dr_sources::opentargets::{
        ClinicalCandidateRow, ClinicalCandidatesPage, MoaPage, MoaRow, OtDrug,
    };

    #[test]
    fn evaluates_adss1_purine_cycle_and_surfaces_d_ribose_and_allopurinol() {
        let prov = Provenance::database(
            DbSource::OpenTargets,
            "ENSG00000158125",
            Utc.with_ymd_and_hms(2026, 10, 18, 0, 0, 0).unwrap(),
        );
        let seed = TargetPathwayDrugs {
            id: "ENSG00000185100".into(),
            approved_symbol: "ADSS1".into(),
            pathways: vec![PathwayEntry {
                pathway_id: "R-HSA-73817".into(),
                pathway: "Purine ribonucleoside monophosphate biosynthesis".into(),
                top_level_term: Some("Metabolism".into()),
            }],
            interactions: None,
            drug_and_clinical_candidates: None,
        };

        let partners = curated_pathway_partner_nodes("ADSS1");
        assert_eq!(partners.len(), 2); // AMPD1 + XDH

        let ampd1_prof = TargetPathwayDrugs {
            id: "ENSG00000116748".into(),
            approved_symbol: "AMPD1".into(),
            pathways: vec![],
            interactions: None,
            drug_and_clinical_candidates: None,
        };
        let xdh_prof = TargetPathwayDrugs {
            id: "ENSG00000158125".into(),
            approved_symbol: "XDH".into(),
            pathways: vec![],
            interactions: None,
            drug_and_clinical_candidates: Some(ClinicalCandidatesPage {
                count: 1,
                rows: vec![ClinicalCandidateRow {
                    id: "r1".into(),
                    max_clinical_stage: Some("APPROVAL".into()),
                    drug: Some(OtDrug {
                        id: "CHEMBL1467".into(),
                        name: "ALLOPURINOL".into(),
                        drug_type: Some("Small molecule".into()),
                        maximum_clinical_stage: Some("APPROVAL".into()),
                        mechanisms_of_action: Some(MoaPage {
                            rows: vec![MoaRow {
                                action_type: Some("INHIBITOR".into()),
                                mechanism_of_action: Some(
                                    "Xanthine dehydrogenase inhibitor".into(),
                                ),
                            }],
                        }),
                    }),
                }],
            }),
        };

        let report = evaluate_pathway(
            "ADSS1",
            "ENSG00000185100",
            Some(&seed),
            vec![
                (partners[0].clone(), ampd1_prof, prov.clone()),
                (partners[1].clone(), xdh_prof, prov),
            ],
        );

        assert_eq!(report.pathways.len(), 1);
        assert_eq!(report.drug_candidates.len(), 2);
        assert!(
            report
                .drug_candidates
                .iter()
                .any(|d| d.compound == "D-ribose" && d.pathway_node_symbol == "AMPD1")
        );
        let allopurinol = report
            .drug_candidates
            .iter()
            .find(|d| d.compound == "ALLOPURINOL")
            .unwrap();
        assert!(allopurinol.is_approved());
        let ev = allopurinol.to_evidence("ADSS1");
        assert_eq!(ev.tier(), EvidenceTier::Database);
    }

    #[test]
    fn curated_partners_cover_cdkl5_and_empty_for_unknown() {
        assert_eq!(curated_pathway_partner_nodes("CDKL5").len(), 1);
        assert!(curated_pathway_partner_nodes("SOME_OTHER_GENE").is_empty());
    }

    #[tokio::test]
    async fn run_engine_p_queries_cache_and_inspects_interactors() {
        use dr_sources::cache::Cache;

        let dir = std::env::temp_dir().join(format!("dr-l2-pathway-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = Cache::new(&dir);

        cache
            .put(
                &CacheKey::today(
                    DbSource::OpenTargets,
                    opentargets::pathway_cache_query_key("ENSG_SEED"),
                ),
                r#"{"data":{"target":{"id":"ENSG_SEED","approvedSymbol":"SEED1","pathways":[{"pathwayId":"R-HSA-1","pathway":"Signaling","topLevelTerm":"Signal"}],"interactions":{"count":1,"rows":[{"score":0.85,"sourceDatabase":"intact","targetB":{"id":"ENSG_PARTNER","approvedSymbol":"PART1"}}]},"drugAndClinicalCandidates":{"count":0,"rows":[]}}}}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::OpenTargets,
                    opentargets::pathway_cache_query_key("ENSG_PARTNER"),
                ),
                r#"{"data":{"target":{"id":"ENSG_PARTNER","approvedSymbol":"PART1","pathways":[],"interactions":{"count":0,"rows":[]},"drugAndClinicalCandidates":{"count":1,"rows":[{"id":"r1","maxClinicalStage":"PHASE_3","drug":{"id":"CHEMBL99","name":"TESTDRUG","drugType":"Small molecule","maximumClinicalStage":"PHASE_3","mechanismsOfAction":{"rows":[{"actionType":"AGONIST","mechanismOfAction":"PART1 agonist"}]}}}]}}}}"#,
            )
            .unwrap();

        let fetcher = Fetcher::new(cache).unwrap();
        let rep = run_engine_p(&fetcher, "SEED1", "ENSG_SEED", 3)
            .await
            .unwrap();
        assert_eq!(rep.pathways.len(), 1);
        assert_eq!(rep.inspected_nodes.len(), 1);
        assert_eq!(rep.drug_candidates.len(), 1);
        assert_eq!(rep.drug_candidates[0].compound, "TESTDRUG");
        assert!(!rep.drug_candidates[0].is_approved());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_row_without_a_drug_is_skipped_and_a_drug_is_listed_once_per_node() {
        let prov = Provenance::database(
            DbSource::OpenTargets,
            "ENSG00000158125",
            Utc.with_ymd_and_hms(2026, 10, 18, 0, 0, 0).unwrap(),
        );
        let row = |id: &str, name: Option<&str>| ClinicalCandidateRow {
            id: id.into(),
            max_clinical_stage: Some("APPROVAL".into()),
            drug: name.map(|n| OtDrug {
                id: "CHEMBL1467".into(),
                name: n.into(),
                drug_type: Some("Small molecule".into()),
                maximum_clinical_stage: None,
                mechanisms_of_action: None,
            }),
        };
        let xdh = TargetPathwayDrugs {
            id: "ENSG00000158125".into(),
            approved_symbol: "XDH".into(),
            pathways: vec![],
            interactions: None,
            drug_and_clinical_candidates: Some(ClinicalCandidatesPage {
                count: 3,
                rows: vec![
                    row("r0", None),
                    row("r1", Some("ALLOPURINOL")),
                    row("r2", Some("Allopurinol")),
                ],
            }),
        };
        let node = curated_pathway_partner_nodes("CDKL5").remove(0);
        let report = evaluate_pathway("CDKL5", "ENSG00000008086", None, vec![(node, xdh, prov)]);
        assert!(report.pathways.is_empty());
        assert_eq!(report.drug_candidates.len(), 1);
        let d = &report.drug_candidates[0];
        // The row's own stage stands in when the drug carries none, and a
        // drug with no stated mechanism is a modulator, not a guess.
        assert!(d.is_approved());
        assert_eq!(d.action_type, "MODULATOR");
    }

    #[tokio::test]
    async fn a_partner_open_targets_does_not_know_is_not_inspected() {
        use dr_sources::cache::Cache;

        let dir = std::env::temp_dir().join(format!("dr-l2-pathway-null-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = Cache::new(&dir);
        for ens in ["ENSG00000008086", "ENSG00000158125"] {
            cache
                .put(
                    &CacheKey::today(
                        DbSource::OpenTargets,
                        opentargets::pathway_cache_query_key(ens),
                    ),
                    r#"{"data":{"target":null}}"#,
                )
                .unwrap();
        }
        let fetcher = Fetcher::new(cache).unwrap();
        let rep = run_engine_p(&fetcher, "CDKL5", "ENSG00000008086", 3)
            .await
            .unwrap();
        assert!(rep.inspected_nodes.is_empty());
        assert!(rep.drug_candidates.is_empty());
        assert_eq!(fetcher.traffic().live_fetches, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
