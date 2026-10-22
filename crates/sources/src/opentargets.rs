//! Open Targets Platform v4 GraphQL client (`https://api.platform.opentargets.org/api/v4/graphql`).
//!
//! Supplies two critical Layer 1 inputs per Ensembl gene ID:
//! 1. **Curated target safety liabilities & cancer hallmarks** for the Layer 1c
//!    upregulation ceiling (`ARCHITECTURE.md` §3.1c).
//! 2. **Mouse knockout phenotypes** (`mousePhenotypes`) for Layer 1b Dimension 5
//!    (knockout phenotype overlap).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const GRAPHQL_ENDPOINT: &str = "https://api.platform.opentargets.org/api/v4/graphql";

#[derive(Debug, thiserror::Error)]
pub enum OpenTargetsError {
    #[error("malformed JSON from Open Targets: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct GraphQlEnvelope {
    pub data: Option<TargetData>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct TargetData {
    pub target: Option<TargetProfile>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct TargetProfile {
    pub id: String,
    #[serde(rename = "approvedSymbol")]
    pub approved_symbol: String,
    #[serde(rename = "safetyLiabilities", default)]
    pub safety_liabilities: Vec<SafetyLiability>,
    #[serde(default)]
    pub hallmarks: Option<Hallmarks>,
    #[serde(rename = "mousePhenotypes", default)]
    pub mouse_phenotypes: Vec<MousePhenotype>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SafetyLiability {
    pub event: Option<String>,
    #[serde(rename = "eventId")]
    pub event_id: Option<String>,
    #[serde(default)]
    pub effects: Vec<SafetyEffect>,
    #[serde(default)]
    pub biosamples: Vec<Biosample>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SafetyEffect {
    pub direction: Option<String>,
    pub dosing: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Biosample {
    #[serde(rename = "tissueLabel")]
    pub tissue_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Hallmarks {
    #[serde(rename = "cancerHallmarks", default)]
    pub cancer_hallmarks: Vec<CancerHallmark>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct CancerHallmark {
    pub label: String,
    #[serde(default)]
    pub description: String,
    pub impact: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct MousePhenotype {
    #[serde(rename = "modelPhenotypeId")]
    pub model_phenotype_id: String,
    #[serde(rename = "modelPhenotypeLabel")]
    pub model_phenotype_label: String,
    #[serde(rename = "modelPhenotypeClasses", default)]
    pub model_phenotype_classes: Vec<PhenotypeClass>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PhenotypeClass {
    pub id: String,
    pub label: String,
}

impl TargetProfile {
    pub fn cancer_hallmarks(&self) -> &[CancerHallmark] {
        self.hallmarks
            .as_ref()
            .map(|h| h.cancer_hallmarks.as_slice())
            .unwrap_or(&[])
    }

    /// High-level Mammalian Phenotype (MP) class IDs (e.g. `MP:0005376`)
    /// observed across mouse models of this gene.
    pub fn phenotype_class_ids(&self) -> BTreeSet<String> {
        self.mouse_phenotypes
            .iter()
            .flat_map(|mp| mp.model_phenotype_classes.iter().map(|c| c.id.clone()))
            .collect()
    }
}

/// Jaccard overlap in `[0.0, 1.0]` between the high-level Mammalian Phenotype
/// classes of two targets. Returns `None` if either target has no recorded
/// mouse phenotypes in Open Targets (so the caller marks Dimension 5 `Unscored`
/// rather than `0.0`).
pub fn mouse_phenotype_class_jaccard(
    a: &TargetProfile,
    b: &TargetProfile,
) -> Option<(f64, Vec<String>)> {
    let classes_a = a.phenotype_class_ids();
    let classes_b = b.phenotype_class_ids();
    if classes_a.is_empty() || classes_b.is_empty() {
        return None;
    }
    let inter: BTreeSet<_> = classes_a.intersection(&classes_b).cloned().collect();
    let union_len = classes_a.union(&classes_b).count();
    let shared_labels: Vec<String> = a
        .mouse_phenotypes
        .iter()
        .flat_map(|mp| &mp.model_phenotype_classes)
        .filter(|c| inter.contains(&c.id))
        .map(|c| c.label.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Some((inter.len() as f64 / union_len as f64, shared_labels))
}

/// Build the JSON POST body for querying a target by Ensembl gene ID.
pub fn target_query_body(ensembl_id: &str) -> String {
    serde_json::json!({
        "query": format!(
            "query {{ target(ensemblId: {ensembl_id:?}) {{ id approvedSymbol safetyLiabilities {{ event eventId effects {{ direction dosing }} biosamples {{ tissueLabel }} }} hallmarks {{ cancerHallmarks {{ label description impact }} }} mousePhenotypes {{ modelPhenotypeId modelPhenotypeLabel modelPhenotypeClasses {{ id label }} }} }} }}"
        )
    })
    .to_string()
}

/// Canonical cache query string for an Open Targets target request.
pub fn cache_query_key(ensembl_id: &str) -> String {
    format!("{GRAPHQL_ENDPOINT}#target={ensembl_id}")
}

pub fn parse_target_profile(body: &str) -> Result<Option<TargetProfile>, OpenTargetsError> {
    let env: GraphQlEnvelope = serde_json::from_str(body)?;
    Ok(env.data.and_then(|d| d.target))
}

/// Layer 2 (Engine P) Open Targets payload: Reactome pathways, top protein
/// interactors, and clinical/approved drug candidates targeting this gene.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PathwayDrugsEnvelope {
    pub data: Option<PathwayDrugsData>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PathwayDrugsData {
    pub target: Option<TargetPathwayDrugs>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct TargetPathwayDrugs {
    pub id: String,
    #[serde(rename = "approvedSymbol")]
    pub approved_symbol: String,
    #[serde(default)]
    pub pathways: Vec<PathwayEntry>,
    #[serde(default)]
    pub interactions: Option<InteractionsPage>,
    #[serde(rename = "drugAndClinicalCandidates", default)]
    pub drug_and_clinical_candidates: Option<ClinicalCandidatesPage>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PathwayEntry {
    #[serde(rename = "pathwayId")]
    pub pathway_id: String,
    pub pathway: String,
    #[serde(rename = "topLevelTerm")]
    pub top_level_term: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct InteractionsPage {
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub rows: Vec<InteractionRow>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct InteractionRow {
    #[serde(default)]
    pub score: Option<f64>,
    #[serde(rename = "sourceDatabase")]
    pub source_database: Option<String>,
    #[serde(rename = "targetB")]
    pub target_b: Option<InteractorTarget>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct InteractorTarget {
    pub id: String,
    #[serde(rename = "approvedSymbol")]
    pub approved_symbol: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ClinicalCandidatesPage {
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub rows: Vec<ClinicalCandidateRow>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ClinicalCandidateRow {
    pub id: String,
    #[serde(rename = "maxClinicalStage")]
    pub max_clinical_stage: Option<String>,
    pub drug: Option<OtDrug>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct OtDrug {
    pub id: String,
    pub name: String,
    #[serde(rename = "drugType")]
    pub drug_type: Option<String>,
    #[serde(rename = "maximumClinicalStage")]
    pub maximum_clinical_stage: Option<String>,
    #[serde(rename = "mechanismsOfAction")]
    pub mechanisms_of_action: Option<MoaPage>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct MoaPage {
    #[serde(default)]
    pub rows: Vec<MoaRow>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct MoaRow {
    #[serde(rename = "actionType")]
    pub action_type: Option<String>,
    #[serde(rename = "mechanismOfAction")]
    pub mechanism_of_action: Option<String>,
}

/// Build the JSON POST body for Layer 2 Engine P (pathways, top interactors,
/// and clinical/approved drugs on `ensembl_id`).
pub fn pathway_and_drugs_query_body(ensembl_id: &str) -> String {
    serde_json::json!({
        "query": format!(
            "query {{ target(ensemblId: {ensembl_id:?}) {{ id approvedSymbol pathways {{ pathwayId pathway topLevelTerm }} interactions(page: {{index: 0, size: 8}}) {{ count rows {{ score sourceDatabase targetB {{ id approvedSymbol }} }} }} drugAndClinicalCandidates {{ count rows {{ id maxClinicalStage drug {{ id name drugType maximumClinicalStage mechanismsOfAction {{ rows {{ actionType mechanismOfAction }} }} }} }} }} }} }}"
        )
    })
    .to_string()
}

/// Canonical cache query string for a Layer 2 pathway + clinical drugs request.
pub fn pathway_cache_query_key(ensembl_id: &str) -> String {
    format!("{GRAPHQL_ENDPOINT}#pathway_drugs={ensembl_id}")
}

pub fn parse_pathway_and_drugs(body: &str) -> Result<Option<TargetPathwayDrugs>, OpenTargetsError> {
    let env: PathwayDrugsEnvelope = serde_json::from_str(body)?;
    Ok(env.data.and_then(|d| d.target))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Transcribed from live Open Targets v4 GraphQL for `ENSG00000138769` (`CDKL2`) on 2026-10-18.
    const OT_CDKL2: &str = r#"{
      "data":{"target":{
        "id":"ENSG00000138769",
        "approvedSymbol":"CDKL2",
        "safetyLiabilities":[],
        "hallmarks":{"cancerHallmarks":[]},
        "mousePhenotypes":[
          {"modelPhenotypeId":"MP:0005632","modelPhenotypeLabel":"decreased circulating aspartate transaminase level","modelPhenotypeClasses":[{"id":"MP:0005376","label":"homeostasis/metabolism phenotype"}]},
          {"modelPhenotypeId":"MP:0000689","modelPhenotypeLabel":"abnormal spleen morphology","modelPhenotypeClasses":[{"id":"MP:0005397","label":"hematopoietic system phenotype"},{"id":"MP:0005387","label":"immune system phenotype"}]}
        ]
      }}
    }"#;

    const OT_OTHER: &str = r#"{
      "data":{"target":{
        "id":"ENSG00000008086",
        "approvedSymbol":"CDKL5",
        "safetyLiabilities":[{"event":"convulsions","eventId":"EFO:0001","effects":[{"direction":"Activation","dosing":"acute"}],"biosamples":[{"tissueLabel":"brain"}]}],
        "hallmarks":{"cancerHallmarks":[{"label":"invasion and metastasis","description":"EMT","impact":"promotes"}]},
        "mousePhenotypes":[
          {"modelPhenotypeId":"MP:0002063","modelPhenotypeLabel":"seizures","modelPhenotypeClasses":[{"id":"MP:0005386","label":"behavior/neurological phenotype"},{"id":"MP:0005376","label":"homeostasis/metabolism phenotype"}]}
        ]
      }}
    }"#;

    #[test]
    fn parses_target_profile_and_computes_phenotype_jaccard() {
        let cdkl2 = parse_target_profile(OT_CDKL2).unwrap().unwrap();
        let cdkl5 = parse_target_profile(OT_OTHER).unwrap().unwrap();
        assert_eq!(cdkl2.approved_symbol, "CDKL2");
        assert!(cdkl2.cancer_hallmarks().is_empty());
        assert_eq!(cdkl5.cancer_hallmarks().len(), 1);
        assert_eq!(cdkl5.safety_liabilities.len(), 1);

        let (jaccard, shared) = mouse_phenotype_class_jaccard(&cdkl2, &cdkl5).unwrap();
        // classes_a = {5376, 5397, 5387}, classes_b = {5386, 5376} -> 1 / 4 = 0.25
        assert!((jaccard - 0.25).abs() < 1e-9);
        assert_eq!(shared, vec!["homeostasis/metabolism phenotype"]);
    }

    #[test]
    fn returns_none_when_either_target_lacks_mouse_phenotypes() {
        let mut empty = parse_target_profile(OT_CDKL2).unwrap().unwrap();
        let other = empty.clone();
        empty.mouse_phenotypes.clear();
        assert!(mouse_phenotype_class_jaccard(&empty, &other).is_none());
    }

    #[test]
    fn builds_query_body_and_cache_key() {
        let body = target_query_body("ENSG00000138769");
        assert!(body.contains("ENSG00000138769"));
        assert!(cache_query_key("ENSG00000138769").contains("#target=ENSG00000138769"));
    }

    #[test]
    fn parses_pathway_and_drugs_payload() {
        let raw = r#"{"data":{"target":{"id":"ENSG00000158125","approvedSymbol":"XDH","pathways":[{"pathwayId":"R-HSA-73817","pathway":"Purine ribonucleoside monophosphate biosynthesis","topLevelTerm":"Metabolism"}],"interactions":{"count":1,"rows":[{"score":0.99,"sourceDatabase":"string","targetB":{"id":"ENSG00000239900","approvedSymbol":"ADSL"}}]},"drugAndClinicalCandidates":{"count":1,"rows":[{"id":"row1","maxClinicalStage":"APPROVAL","drug":{"id":"CHEMBL1467","name":"ALLOPURINOL","drugType":"Small molecule","maximumClinicalStage":"APPROVAL","mechanismsOfAction":{"rows":[{"actionType":"INHIBITOR","mechanismOfAction":"Xanthine dehydrogenase inhibitor"}]}}}]}}}}"#;
        let parsed = parse_pathway_and_drugs(raw).unwrap().unwrap();
        assert_eq!(parsed.approved_symbol, "XDH");
        assert_eq!(parsed.pathways.len(), 1);
        assert_eq!(parsed.interactions.unwrap().rows.len(), 1);
        let cands = parsed.drug_and_clinical_candidates.unwrap();
        assert_eq!(cands.rows[0].drug.as_ref().unwrap().name, "ALLOPURINOL");
        assert!(
            pathway_and_drugs_query_body("ENSG00000158125").contains("drugAndClinicalCandidates")
        );
        assert!(
            pathway_cache_query_key("ENSG00000158125").contains("#pathway_drugs=ENSG00000158125")
        );
    }
}
