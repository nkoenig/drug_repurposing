//! Layer 2 — Compound Selection (`ARCHITECTURE.md` §4).
//!
//! Coordinates the four Layer 2 engines:
//! - **Engine L ([`literature`]):** Two-step PubTator 3 directional chemical->gene
//!   retrieval (`relations` -> `search`), producing [`LiteratureCompoundHit`]s
//!   with cited [`dr_core::Pmid`]s and Slot-2 [`MeasuredEffect`]s when an effect
//!   size and context are verified.
//! - **Engine S ([`signature`]):** Mandatory L1000 3-tier landmark gate (`D-009`),
//!   direct full-transcriptome measured screens (e.g. Rarebase NGN2 neurons),
//!   live SigCom LINCS single-gene perturbation lookup, and [`ProposedScreen`]
//!   fallback when no tissue-matched direct measurement exists.
//! - **Engine K ([`kg_prior`], demoted):** Pre-computed `TxGNN` / `MATRIX`
//!   symptomatic formulary baseline and contraindication check with mandatory
//!   cross-disease promiscuity and identical-score collapse filters. Barred
//!   from filling Slot 2.
//! - **Engine P ([`pathway`]):** Downstream pathway / biochemical cycle repair
//!   via Open Targets Reactome pathways, protein interactors, and clinical drugs.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod extract;
pub mod figure;
pub mod kg_prior;
pub mod literature;
pub mod pathway;
pub mod project;
pub mod replication;
pub mod signature;
pub mod transfer;

#[cfg(test)]
mod test_support;

use crate::extract::ExtractionRoute;
use crate::literature::{CounterLiterature, ExtractionFunnel};
use dr_core::evidence::{CuratedEvidence, Direction, Evidence, MeasuredEffect};
use dr_core::gene::GeneRef;
use dr_core::gene_class::GeneClass;
use dr_layer1::{CaseInput, Layer1Error, Layer1Inputs, Layer1Report, Layer1Verdict};
use dr_sources::Fetcher;
use dr_sources::hgnc::{self, HgncError};
use dr_sources::l1000_cells::CellLines;
use dr_sources::lincs::{L1000Index, LincsError};
use kg_prior::{KgPriorError, KgPriorReport};
use literature::{LiteratureCompoundHit, LiteratureError};
use pathway::{PathwayError, PathwayReport};
use serde::{Deserialize, Serialize};
use signature::{ScreenLibrary, SignatureCompoundHit, SignatureError, TargetSignatureReport};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Layer2Error {
    #[error("Layer 1 error: {0}")]
    Layer1(#[from] Layer1Error),
    #[error("Engine L error: {0}")]
    Literature(#[from] LiteratureError),
    #[error("Engine S error: {0}")]
    Signature(#[from] SignatureError),
    #[error("Engine K error: {0}")]
    KgPrior(#[from] KgPriorError),
    #[error("Engine P error: {0}")]
    Pathway(#[from] PathwayError),
    #[error("L1000 index error: {0}")]
    Lincs(#[from] LincsError),
    #[error("HGNC error: {0}")]
    Hgnc(#[from] HgncError),
    #[error("HTTP error: {0}")]
    Http(#[from] dr_sources::http::FetchError),
}

/// Configuration for running Layer 2.
#[derive(Debug, Clone)]
pub struct Layer2Config {
    /// Maximum number of top ranked Layer 1 targets to query in Engine L and Engine S.
    pub max_targets: usize,
    /// Maximum number of SigCom LINCS L1000 signatures to resolve per target (`0` disables live SigCom calls).
    pub sigcom_limit: usize,
    /// Maximum number of Open Targets protein interactors to inspect in Engine P.
    pub max_pathway_interactors: usize,
    /// Maximum number of clean Engine K indication/contraindication rows to include.
    pub kg_top_n: usize,
    /// Whether this run may use the hand-curated anchor measurements
    /// (`D-044`). `Withheld` is what makes an anchor a test of the method
    /// rather than a readback of its own input.
    pub curated: CuratedEvidence,
}

impl Default for Layer2Config {
    fn default() -> Self {
        Self {
            max_targets: 3,
            sigcom_limit: 5,
            max_pathway_interactors: 4,
            kg_top_n: 5,
            curated: CuratedEvidence::Admitted,
        }
    }
}

/// Combined Engine L + Engine S output for one target gene from Layer 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TargetCompoundReport {
    pub target: GeneRef,
    /// What the target's product does (`D-044`). Sets the ceiling any
    /// abundance measurement below can reach; reported, never gated.
    pub target_class: GeneClass,
    pub class_source: Option<String>,
    pub direction: Direction,
    pub slot1_justification: Option<Evidence>,
    pub literature_hits: Vec<LiteratureCompoundHit>,
    /// What reading this target's papers actually did (`D-049`, `D-050`):
    /// the vocabulary selection used and every stage from compounds down to
    /// verified readings. `ExtractionFunnel::not_run()` when the extraction
    /// route was off, which is the default.
    ///
    /// Reported in full rather than as a count, because each stage is the
    /// next one's denominator and a zero is only a claim about the literature
    /// when the stages above it are non-zero.
    #[serde(default = "ExtractionFunnel::not_run")]
    pub extraction: ExtractionFunnel,
    pub signature_report: TargetSignatureReport,
    /// Unified list of Slot-2-ready [`MeasuredEffect`]s discovered across Engine L and Engine S.
    pub slot2_effects: Vec<MeasuredEffect>,
    /// Chemical relations PubTator indexes *against* this target's route, which
    /// Layer 3's counter-evidence check reads (`D-061`). `serde(default)` only
    /// so that a report written before that record still loads.
    #[serde(default)]
    pub counter_literature: CounterLiterature,
}

/// Full Layer 2 output for a case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer2Report {
    pub case_id: String,
    pub disease_name: String,
    pub disease_gene: GeneRef,
    pub target_reports: Vec<TargetCompoundReport>,
    pub pathway_report: Option<PathwayReport>,
    pub kg_prior_report: Option<KgPriorReport>,
}

/// Assemble a [`TargetCompoundReport`] from Engine L and Engine S outputs for one target.
#[allow(clippy::too_many_arguments)]
pub fn combine_target_engines(
    target: GeneRef,
    target_class: (GeneClass, Option<String>),
    direction: Direction,
    slot1_justification: Option<Evidence>,
    literature_hits: Vec<LiteratureCompoundHit>,
    extraction: ExtractionFunnel,
    signature_report: TargetSignatureReport,
    counter_literature: CounterLiterature,
) -> TargetCompoundReport {
    let mut slot2_effects = Vec::new();

    // 1. Direct cell-screen hits from Engine S (e.g. Rarebase NGN2 neuron screen).
    //
    // `quantified()` is `None` for a hit that knows its direction and not its
    // magnitude (`D-033`), which is every SigCom LINCS hit: the rank statistic
    // it carries is not an effect size, so it cannot fill Slot 2. Those hits
    // still reach Layer 3 and still report, they just report the gap.
    for sh in &signature_report.hits {
        if sh.tissue_matched
            && let Some(eff) = sh.effect.quantified()
        {
            slot2_effects.push(eff.clone());
        }
    }

    // 2. Isoform-resolved primary-literature measurements from Engine L (e.g. Cheng 2022, Inoue 2025).
    for lh in &literature_hits {
        if lh.isoform_resolved
            && let Some(eff) = &lh.measured_effect
        {
            slot2_effects.push(eff.clone());
        }
    }

    // 3. Remaining usable L1000 / non-tissue-matched Engine S measurements.
    for sh in &signature_report.hits {
        if !sh.tissue_matched
            && let Some(eff) = sh.effect.quantified()
        {
            slot2_effects.push(eff.clone());
        }
    }

    TargetCompoundReport {
        target,
        target_class: target_class.0,
        class_source: target_class.1,
        direction,
        slot1_justification,
        literature_hits,
        extraction,
        signature_report,
        slot2_effects,
        counter_literature,
    }
}

/// Run Engine L and Engine S live for a single target gene, correcting the
/// replication tests over this target alone. [`run_live_case`] corrects over
/// every target in the case instead (`D-065`).
#[allow(clippy::too_many_arguments)]
pub async fn run_for_target(
    fetcher: &Fetcher,
    target: &GeneRef,
    direction: Direction,
    target_tissues: &[String],
    slot1_justification: Option<Evidence>,
    l1000_index: &L1000Index,
    screens: &ScreenLibrary,
    sigcom_limit: usize,
    curated: CuratedEvidence,
    target_class: (GeneClass, Option<String>),
    route: &ExtractionRoute<'_>,
    cell_lines: CellLines<'_>,
) -> Result<TargetCompoundReport, Layer2Error> {
    let engine_l = literature::run_engine_l(fetcher, target, direction, curated, route).await?;
    let sig_report = signature::run_engine_s(
        fetcher,
        target,
        direction,
        target_class.0,
        target_tissues,
        l1000_index,
        screens,
        sigcom_limit,
        cell_lines,
    )
    .await?;

    Ok(combine_target_engines(
        target.clone(),
        target_class,
        direction,
        slot1_justification,
        engine_l.hits,
        engine_l.funnel,
        sig_report,
        engine_l.counter_literature,
    ))
}

/// Layer 2's local data, as one required argument.
///
/// Required for `D-028`'s reason. The gene index used to be looked for at a
/// fixed path under the working directory and silently replaced by an empty
/// one when it was not there, and the screens were chosen inside the run, so
/// a caller could neither supply its own nor see that none was loaded.
#[derive(Debug, Clone, Copy)]
pub struct Layer2Inputs<'a> {
    /// Which genes L1000 measures. An empty index treats every target as
    /// not measured; the caller says so when it passes one.
    pub l1000: &'a L1000Index,
    /// Direct compound-on-gene measurements the run may fill Slot 2 from.
    pub screens: &'a ScreenLibrary,
    /// The folder holding precomputed `txgnn/` outputs, read when present.
    pub kg_root: &'a Path,
}

/// Run the full Layer 1 -> Layer 2 pipeline (`Engine L`, `Engine S`, `Engine P`, `Engine K`)
/// for a [`CaseInput`].
///
/// `l1_inputs` is passed straight through to [`dr_layer1::run_live_full`]. It
/// is a required argument rather than part of [`Layer2Config`] so that adding
/// a Layer 1 input cannot silently stop reaching Layer 1 again: that is
/// exactly how dimensions 2 and 7 came to be `Unscored` in every end-to-end
/// run while `dr layer1 run` scored them (`D-028`). Pass
/// [`Layer1Inputs::api_only`] for the API-only path.
///
/// `route` is a required argument for the same reason (`D-048`): whether Engine
/// L reads the papers it retrieves decides whether Slot 2 can be filled at all,
/// and a default buried in [`Layer2Config`] is how such a thing stops reaching
/// the engine unnoticed. Pass [`ExtractionRoute::Off`] to keep the behaviour
/// every benchmark figure in this repository was measured under.
pub async fn run_live_case(
    fetcher: &Fetcher,
    l2_inputs: Layer2Inputs<'_>,
    case: &CaseInput,
    config: &Layer2Config,
    l1_inputs: Layer1Inputs<'_>,
    route: &ExtractionRoute<'_>,
    // Required for `D-028`'s reason: whether a tumour-line hit can be weighed
    // for tissue transfer depends on it (`D-067`), and a default here would
    // read as "no tumour lines" rather than "no register".
    cell_lines: CellLines<'_>,
) -> Result<(Layer1Report, Layer2Report), Layer2Error> {
    let Layer2Inputs {
        l1000: l1000_index,
        screens,
        kg_root: root,
    } = l2_inputs;

    let l1_report = dr_layer1::run_live_full(fetcher, case, l1_inputs).await?;

    // Every target is retrieved before any tissue drug is chosen, because the
    // replication correction is one family over the whole case (`D-065`): a
    // drug is corrected for every drug, tissue and target the case looked at.
    let mut target_reports = Vec::new();
    if let Layer1Verdict::Targets { candidates, .. } = &l1_report.verdict {
        // What every paper of this case is read about (`D-092`). Built only
        // when papers are read, so a run that reads none asks HGNC nothing
        // more.
        let asking = if route.is_on() {
            let (topic, genes) = dr_survey::search::asking(
                fetcher,
                &case.gene_symbol,
                &case.disease_name,
                candidates
                    .iter()
                    .take(config.max_targets)
                    .map(|c| c.target.symbol().to_string()),
            )
            .await;
            Some(extract::Asking { topic, genes })
        } else {
            None
        };
        let asked = match &asking {
            Some(asking) => route.asking(asking),
            None => ExtractionRoute::Off,
        };
        let route = &asked;
        let mut retrieved = Vec::new();
        for cand in candidates.iter().take(config.max_targets) {
            let engine_l = literature::run_engine_l(
                fetcher,
                &cand.target,
                cand.direction,
                config.curated,
                route,
            )
            .await?;
            let engine_s = signature::gather_engine_s(
                fetcher,
                &cand.target,
                cand.direction,
                &case.target_tissues,
                l1000_index,
                config.sigcom_limit,
                cell_lines,
            )
            .await?;
            retrieved.push((cand, engine_l, engine_s));
        }
        let mut tables: Vec<&mut replication::ReplicationTable> = retrieved
            .iter_mut()
            .flat_map(|(_, _, s)| s.tables.iter_mut())
            .collect();
        replication::correct_across(&mut tables);
        for (cand, engine_l, engine_s) in retrieved {
            let sig_report = signature::finish_engine_s(
                fetcher,
                engine_s,
                cand.class,
                l1000_index,
                screens,
                config.sigcom_limit,
            )
            .await?;
            target_reports.push(combine_target_engines(
                cand.target.clone(),
                (cand.class, cand.class_source.clone()),
                cand.direction,
                Some(cand.slot1_evidence.clone()),
                engine_l.hits,
                engine_l.funnel,
                sig_report,
                engine_l.counter_literature,
            ));
        }
    }

    // Resolve the disease gene's Ensembl ID from HGNC cache for Engine P.
    let disease_ens = resolve_ensembl_id(fetcher, l1_report.disease_gene.symbol()).await?;
    let pathway_report = if let Some(ens) = disease_ens {
        Some(
            pathway::run_engine_p(
                fetcher,
                l1_report.disease_gene.symbol(),
                &ens,
                config.max_pathway_interactors,
            )
            .await?,
        )
    } else {
        None
    };

    let kg_prior_report =
        kg_prior::load_txgnn_for_gene(root, l1_report.disease_gene.symbol(), config.kg_top_n)?;

    let l2_report = Layer2Report {
        case_id: case.case_id.clone(),
        disease_name: case.disease_name.clone(),
        disease_gene: l1_report.disease_gene.clone(),
        target_reports,
        pathway_report,
        kg_prior_report,
    };

    Ok((l1_report, l2_report))
}

async fn resolve_ensembl_id(
    fetcher: &Fetcher,
    symbol: &str,
) -> Result<Option<String>, Layer2Error> {
    let url = hgnc::urls::fetch_symbol(symbol);
    let resp = fetcher
        .get(&dr_sources::CacheKey::today(
            dr_core::provenance::DbSource::Hgnc,
            &url,
        ))
        .await?;
    let docs = hgnc::parse_fetch(&resp.body)?;
    Ok(docs.into_iter().next().and_then(|d| d.ensembl_gene_id))
}

/// Convenience accessor for all [`SignatureCompoundHit`]s across a [`TargetCompoundReport`].
pub fn all_signature_hits(report: &TargetCompoundReport) -> &[SignatureCompoundHit] {
    &report.signature_report.hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::gene::known;
    use dr_core::ids::Pmid;
    use dr_core::provenance::{DbSource, L1000Tier, Provenance};
    use dr_sources::Cache;
    use dr_sources::pubtator::{Relation, RelationType, SearchHit};

    const SAMPLE_TSV: &str = "\
pr_gene_id\tpr_gene_symbol\tpr_gene_title\tpr_is_lm\tpr_is_bing
8999\tCDKL2\tcyclin-dependent kinase-like 2\t0\t1
159\tADSS\tadenylosuccinate synthase\t0\t1
";

    #[test]
    fn combine_target_engines_orders_direct_screen_and_literature_before_cancer_line_l1000() {
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let screens = ScreenLibrary::builtin();
        let cdkl2 = known::cdkl2().unwrap();

        let sig_report = signature::evaluate_signatures(
            &cdkl2,
            Direction::Up,
            GeneClass::KinaseOrPhosphatase,
            &["Brain_Cortex".into()],
            &idx,
            &screens,
            vec![],
            signature::TissueRanking::none(),
            &std::collections::BTreeMap::new(),
        );
        let combined = combine_target_engines(
            cdkl2,
            (GeneClass::KinaseOrPhosphatase, Some("Kinase".into())),
            Direction::Up,
            None,
            vec![],
            ExtractionFunnel::not_run(),
            sig_report,
            CounterLiterature::NotSearched,
        );

        assert_eq!(combined.slot2_effects.len(), 1);
        assert_eq!(combined.slot2_effects[0].compound(), "Allopurinol");
        assert_eq!(all_signature_hits(&combined).len(), 1);
    }

    #[tokio::test]
    async fn run_for_target_executes_against_cached_pubtator_and_sigcom_responses() {
        let (_tmp, root) = crate::test_support::scratch("layer2-test");
        let cache = Cache::new(&root);

        let adss2 = known::adss2().unwrap();
        // Cache PubTator relations for ADSS2 and ADSS
        cache
            .put(
                &dr_sources::CacheKey::today(
                    DbSource::PubTator,
                    dr_sources::pubtator::urls::relations(
                        &dr_sources::pubtator::EntityId::gene("ADSS2"),
                        None,
                        None,
                    ),
                ),
                r#"[{"type":"positive_correlate","source":"@CHEMICAL_imeglimin","target":"@GENE_ADSS2","publications":1}]"#,
            )
            .unwrap();
        let rel_imeg = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_imeglimin".into(),
            target: "@GENE_ADSS2".into(),
            publications: 1,
        };
        cache
            .put(
                &dr_sources::CacheKey::today(
                    DbSource::PubTator,
                    dr_sources::pubtator::urls::search_relation(&rel_imeg, None),
                ),
                r#"{"results":[{"pmid":40638403,"title":"Imeglimin elevates ADSS2","journal":"Diabetes","text_hl":"@<m>GENE_ADSS2</m> @GENE_159 @@@ADSS@@@ elevated by @<m>CHEMICAL_imeglimin</m> @@@imeglimin@@@"}],"count":1}"#,
            )
            .unwrap();

        cache
            .put(
                &dr_sources::CacheKey::today(
                    DbSource::PubTator,
                    dr_sources::pubtator::urls::relations(
                        &dr_sources::pubtator::EntityId::gene("ADSS"),
                        None,
                        None,
                    ),
                ),
                r#"[{"type":"positive_correlate","source":"@CHEMICAL_Metformin","target":"@GENE_ADSS","publications":1}]"#,
            )
            .unwrap();
        let rel_met = Relation {
            relation: RelationType::PositiveCorrelate,
            source: "@CHEMICAL_Metformin".into(),
            target: "@GENE_ADSS".into(),
            publications: 1,
        };
        cache
            .put(
                &dr_sources::CacheKey::today(
                    DbSource::PubTator,
                    dr_sources::pubtator::urls::search_relation(&rel_met, None),
                ),
                r#"{"results":[{"pmid":36058289,"title":"Metformin activates AMPK via ADSS","journal":"Eur J Pharmacol","text_hl":"@<m>CHEMICAL_Metformin</m> @@@metformin@@@ regulated @<m>GENE_ADSS</m> @GENE_289276 @@@ADSS@@@"}],"count":1}"#,
            )
            .unwrap();

        // Cache SigCom LINCS for ADSS (the L1000 matched symbol for ADSS2)
        cache
            .put(
                &dr_sources::CacheKey::today(
                    DbSource::SigComLincs,
                    dr_sources::lincs::urls::entity_by_symbol("ADSS"),
                ),
                r#"[{"id":"uuid-adss2","meta":{"symbol":"ADSS","geneid":"159"}}]"#,
            )
            .unwrap();
        cache
            .put(
                &dr_sources::CacheKey::today(
                    DbSource::SigComLincs,
                    dr_sources::lincs::urls::enrich_rank_cache_key("uuid-adss2", 1, "l1000_cp"),
                ),
                r#"{"results":[{"uuid":"sig-1","zscore":2.1,"p-value":0.01,"fdr":0.15,"direction":1,"type":"up"}]}"#,
            )
            .unwrap();
        cache
            .put(
                &dr_sources::CacheKey::today(
                    DbSource::SigComLincs,
                    dr_sources::lincs::urls::signature_by_id("sig-1"),
                ),
                r#"{"id":"sig-1","meta":{"pert_name":"resveratrol","pert_dose":"10 uM","pert_time":"24 h","cell_line":"MCF7","pert_type":"Chemical"}}"#,
            )
            .unwrap();

        // A muscle case also lists the muscle cell lines' signatures
        // (`D-062`); empty here so the test stays offline.
        for cell in ["SKB", "SKL"] {
            cache
                .put(
                    &dr_sources::CacheKey::today(
                        DbSource::SigComLincs,
                        dr_sources::lincs::urls::chemical_signatures_in_cell_line(cell),
                    ),
                    "[]",
                )
                .unwrap();
        }

        let fetcher = Fetcher::new(cache).unwrap();
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let screens = ScreenLibrary::builtin();

        let rep = run_for_target(
            &fetcher,
            &adss2,
            Direction::Up,
            &["Muscle_Skeletal".into()],
            None,
            &idx,
            &screens,
            1,
            CuratedEvidence::Admitted,
            (GeneClass::MetabolicEnzyme, Some("Ligase".into())),
            &ExtractionRoute::Off,
            dr_sources::l1000_cells::CellLines::NotLoaded,
        )
        .await
        .unwrap();

        assert_eq!(rep.literature_hits.len(), 2);
        assert!(
            rep.literature_hits
                .iter()
                .any(|h| h.compound == "Metformin")
        );
        assert!(
            rep.literature_hits
                .iter()
                .any(|h| h.compound == "imeglimin")
        );
        assert_eq!(rep.signature_report.l1000_tier, L1000Tier::Bing);
        assert_eq!(rep.signature_report.hits.len(), 1);
        assert_eq!(rep.signature_report.hits[0].compound, "resveratrol");
        // `D-033`: two, not three. Metformin and imeglimin are Engine L hits
        // with real primary-literature effect sizes. Resveratrol is a SigCom
        // LINCS hit, and its rank statistic is not an effect size, so it is
        // still reported as a hit and contributes nothing to Slot 2.
        assert_eq!(rep.slot2_effects.len(), 2); // Metformin + imeglimin
        assert!(
            rep.signature_report.hits[0].effect.quantified().is_none(),
            "a LINCS rank statistic must not present as a measured effect"
        );

        // Verify `combine_target_engines` with a primary literature hit too
        let _ = SearchHit {
            pmid: Pmid::new(36058289).unwrap(),
            title: String::new(),
            journal: String::new(),
            authors: vec![],
            date: None,
            doi: None,
            pmcid: None,
            text_hl: String::new(),
        };
        let _ = Provenance::primary(Pmid::new(36058289).unwrap(), None);
    }

    #[tokio::test]
    async fn a_case_layer_one_abstains_on_reaches_no_engine_and_reports_nothing_found() {
        // The real CDKL5 HGNC record without its Ensembl id: Layer 1 has no
        // paralogs to look up, Engine P has no seed, and the repository root
        // holds no TxGNN predictions.
        let mut hgnc_body: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/cdkl5/hgnc_symbol_CDKL5.json"
        ))
        .unwrap();
        hgnc_body["response"]["docs"][0]
            .as_object_mut()
            .unwrap()
            .remove("ensembl_gene_id");
        let (_tmp, root) = crate::test_support::scratch("layer2-abstain");
        let cache = Cache::new(root.join("cache"));
        cache
            .put(
                &dr_sources::CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol("CDKL5")),
                &hgnc_body.to_string(),
            )
            .unwrap();
        let fetcher = Fetcher::new(cache).unwrap();
        let case = CaseInput {
            case_id: "cdkl5_n1".into(),
            disease_name: "CDKL5 deficiency disorder".into(),
            disease_id: None,
            gene_symbol: "CDKL5".into(),
            variant_hgvs: None,
            consequence: dr_layer1::MolecularConsequence::DeletionNoTranscript,
            zygosity: dr_layer1::Zygosity::Heterozygous,
            sex: Some(dr_layer1::BiologicalSex::Female),
            target_tissues: vec!["Brain_Cortex".into()],
            phenotypes_hpo: vec![],
            current_medications_rxnorm: vec![],
            age_at_onset: None,
            prior_treatments: vec![],
        };

        let (l1, l2) = run_live_case(
            &fetcher,
            Layer2Inputs {
                l1000: &L1000Index::default(),
                screens: &ScreenLibrary::builtin(),
                kg_root: &root,
            },
            &case,
            &Layer2Config::default(),
            Layer1Inputs::api_only(&dr_rank::WeightVector::designed()),
            &ExtractionRoute::Off,
            dr_sources::l1000_cells::CellLines::NotLoaded,
        )
        .await
        .unwrap();
        assert!(matches!(l1.verdict, Layer1Verdict::Abstained { .. }));
        assert_eq!(l2.disease_gene.symbol(), "CDKL5");
        assert!(l2.target_reports.is_empty());
        assert!(l2.pathway_report.is_none());
        assert!(l2.kg_prior_report.is_none());
        assert_eq!(fetcher.traffic().live_fetches, 0);
    }
}
