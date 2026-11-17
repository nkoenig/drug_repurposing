//! `run_live_full` on the CDKL5 anchor against a seeded cache: every paralog
//! Ensembl returns is resolved, scored, ceiling-checked and classified, and
//! dimension 7 is read from a redundancy table with the tissue gate applied
//! (`D-024`, `D-028`).
//!
//! The fixtures under `tests/fixtures/cdkl5/` are real cached responses,
//! trimmed: four of CDKL5's 26 Compara paralogs (CDKL2, CDKL1, CDKL3, CDK5),
//! GTEx medians for five tissues, and the first rows of each PubTator relation
//! list plus its first directional disease relation. CDK5's HGNC response has
//! its documents emptied, to stand for an Ensembl id HGNC has no record of.
//!
//! Every test asserts nothing was fetched live.

use dr_core::Direction;
use dr_core::gene_class::GeneClass;
use dr_core::ids::Accession;
use dr_core::provenance::DbSource;
use dr_layer1::{
    BiologicalSex, CaseInput, DimensionStatus, Layer1Inputs, Layer1Report, Layer1Verdict,
    MolecularConsequence, TargetCandidate, TargetRole, Zygosity, run_live, run_live_full,
};
use dr_rank::WeightVector;
use dr_sources::paralog_redundancy::ParalogRedundancyLibrary;
use dr_sources::pubtator::{self, EntityId};
use dr_sources::{Cache, CacheKey, Fetcher, ensembl, gtex, hgnc, opentargets};
use tempfile::TempDir;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("fixtures/cdkl5/", $name))
    };
}

const CDKL5_ENS: &str = "ENSG00000008086";
const CDK5_ENS: &str = "ENSG00000164885";

/// Dimension 7 as the Flister 2024 table spells it. One row per pair, each
/// chosen for the reading it produces: CDKL2 screened with both genes on and no
/// interaction (a null), CDKL1 synthetic lethal, CDKL3 screened with both genes
/// below the expression floor. CDK5 is absent, so it is not covered.
const REDUNDANCY_TSV: &str = "\
# columns as emitted by bench/extract/paralog_redundancy_flister2024.py
pair\tgene_a\tgene_b\tcontext\tdiff_z\texpr_a\texpr_b
CDKL5_CDKL2\tCDKL5\tCDKL2\tA549\t0.92\t4.10\t3.20
CDKL5_CDKL1\tCDKL1\tCDKL5\tA549\t-3.40\t5.00\t4.10
CDKL5_CDKL3\tCDKL5\tCDKL3\tNCI-H1299\t0.10\t0.33\t0.20
";

/// An empty directory, removed with everything under it when dropped.
fn scratch(name: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("dr-layer1-{name}-"))
        .tempdir()
        .unwrap()
}

fn put(cache: &Cache, source: DbSource, query: impl Into<String>, body: &str) {
    cache.put(&CacheKey::today(source, query), body).unwrap();
}

fn gtex_pair(cache: &Cache, ens: &str, reference: &str, median: &str) {
    put(
        cache,
        DbSource::Gtex,
        gtex::urls::reference_gene(ens),
        reference,
    );
    let gencode = gtex::parse_reference_genes(reference).unwrap()[0]
        .gencode_id
        .clone();
    put(
        cache,
        DbSource::Gtex,
        gtex::urls::median_gene_expression(&gencode),
        median,
    );
}

fn opentargets(cache: &Cache, ens: &str, body: &str) {
    put(
        cache,
        DbSource::OpenTargets,
        opentargets::cache_query_key(ens),
        body,
    );
}

fn keywords(cache: &Cache, accession: &str, body: &str) {
    put(
        cache,
        DbSource::UniProt,
        format!("https://rest.uniprot.org/uniprotkb/{accession}.json?fields=keyword"),
        body,
    );
}

fn pubtator_for(cache: &Cache, symbol: &str, relations: &str, co_citations: &str) {
    put(
        cache,
        DbSource::PubTator,
        pubtator::urls::relations(&EntityId::gene(symbol), None, None),
        relations,
    );
    put(
        cache,
        DbSource::PubTator,
        pubtator::urls::search_pair(
            &EntityId::gene("CDKL5"),
            &EntityId::gene(symbol),
            None,
            None,
        ),
        co_citations,
    );
}

/// A fetcher over a seeded cache, and the guard that removes the cache.
fn seeded(name: &str) -> (TempDir, Fetcher) {
    let dir = scratch(name);
    let cache = Cache::new(dir.path().join("cache"));
    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_symbol("CDKL5"),
        fixture!("hgnc_symbol_CDKL5.json"),
    );
    gtex_pair(
        &cache,
        CDKL5_ENS,
        fixture!("gtex_reference_CDKL5.json"),
        fixture!("gtex_median_CDKL5.json"),
    );
    opentargets(&cache, CDKL5_ENS, fixture!("opentargets_CDKL5.json"));
    put(
        &cache,
        DbSource::Ensembl,
        ensembl::urls::paralogues_by_id(CDKL5_ENS),
        fixture!("ensembl_paralogues_CDKL5.json"),
    );

    for (ens, sym, hgnc_doc, reference, median, ot, rels, search) in [
        (
            "ENSG00000138769",
            "CDKL2",
            fixture!("hgnc_ensembl_CDKL2.json"),
            fixture!("gtex_reference_CDKL2.json"),
            fixture!("gtex_median_CDKL2.json"),
            fixture!("opentargets_CDKL2.json"),
            fixture!("pubtator_relations_CDKL2.json"),
            fixture!("pubtator_search_CDKL5_CDKL2.json"),
        ),
        (
            "ENSG00000100490",
            "CDKL1",
            fixture!("hgnc_ensembl_CDKL1.json"),
            fixture!("gtex_reference_CDKL1.json"),
            fixture!("gtex_median_CDKL1.json"),
            fixture!("opentargets_CDKL1.json"),
            fixture!("pubtator_relations_CDKL1.json"),
            fixture!("pubtator_search_CDKL5_CDKL1.json"),
        ),
        (
            "ENSG00000006837",
            "CDKL3",
            fixture!("hgnc_ensembl_CDKL3.json"),
            fixture!("gtex_reference_CDKL3.json"),
            fixture!("gtex_median_CDKL3.json"),
            fixture!("opentargets_CDKL3.json"),
            fixture!("pubtator_relations_CDKL3.json"),
            fixture!("pubtator_search_CDKL5_CDKL3.json"),
        ),
    ] {
        put(
            &cache,
            DbSource::Hgnc,
            hgnc::urls::fetch_ensembl(ens),
            hgnc_doc,
        );
        gtex_pair(&cache, ens, reference, median);
        opentargets(&cache, ens, ot);
        pubtator_for(&cache, sym, rels, search);
    }
    keywords(&cache, "Q92772", fixture!("uniprot_keywords_Q92772.json"));
    keywords(&cache, "Q00532", fixture!("uniprot_keywords_Q00532.json"));
    keywords(&cache, "Q8IVW4", fixture!("uniprot_keywords_Q8IVW4.json"));

    // CDK5: no HGNC record, so it is named by its Ensembl id everywhere.
    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_ensembl(CDK5_ENS),
        fixture!("hgnc_ensembl_empty.json"),
    );
    gtex_pair(
        &cache,
        CDK5_ENS,
        fixture!("gtex_reference_CDK5.json"),
        fixture!("gtex_median_CDK5.json"),
    );
    opentargets(&cache, CDK5_ENS, fixture!("opentargets_CDK5.json"));
    pubtator_for(
        &cache,
        CDK5_ENS,
        "[]",
        fixture!("pubtator_search_CDKL5_CDKL3.json"),
    );

    (dir, Fetcher::new(cache).unwrap())
}

fn cdkl5_case(tissues: &[&str]) -> CaseInput {
    CaseInput {
        case_id: "cdkl5_n1".into(),
        disease_name: "CDKL5 deficiency disorder".into(),
        disease_id: Some("MONDO:0010396".into()),
        gene_symbol: "CDKL5".into(),
        variant_hgvs: Some("NC_000023.11:g.(?_18443700)_(18453700_?)del".into()),
        consequence: MolecularConsequence::DeletionNoTranscript,
        zygosity: Zygosity::Heterozygous,
        sex: Some(BiologicalSex::Female),
        target_tissues: tissues.iter().map(|t| t.to_string()).collect(),
        phenotypes_hpo: vec!["HP:0001250".into()],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    }
}

fn library(dir: &std::path::Path) -> ParalogRedundancyLibrary {
    let path = dir.join("flister_excerpt.tsv");
    std::fs::write(&path, REDUNDANCY_TSV).unwrap();
    ParalogRedundancyLibrary::load_flister_2024_gi(&path).unwrap()
}

async fn run(fetcher: &Fetcher, case: &CaseInput, inputs: Layer1Inputs<'_>) -> Layer1Report {
    let report = run_live_full(fetcher, case, inputs).await.unwrap();
    assert_eq!(
        fetcher.traffic().live_fetches,
        0,
        "every request must be served from the seeded cache"
    );
    report
}

fn candidates(report: &Layer1Report) -> &[TargetCandidate] {
    match &report.verdict {
        Layer1Verdict::Targets { candidates, .. } => candidates,
        other => panic!("expected targets, got {other:?}"),
    }
}

fn by_symbol<'a>(cands: &'a [TargetCandidate], symbol: &str) -> &'a TargetCandidate {
    cands
        .iter()
        .find(|c| c.target.symbol() == symbol)
        .unwrap_or_else(|| panic!("{symbol} is not a candidate"))
}

fn redundancy(c: &TargetCandidate) -> &DimensionStatus {
    &c.dimensions.as_ref().unwrap().functional_redundancy
}

#[tokio::test]
async fn every_retrieved_paralog_is_scored_and_a_null_fitness_screen_never_counts_against_brain() {
    let dir = scratch("cdkl5-brain-lib");
    let lib = library(dir.path());
    let (_cache_dir, fetcher) = seeded("cdkl5-brain");
    let report = run(
        &fetcher,
        &cdkl5_case(&["Brain_Cortex"]),
        Layer1Inputs {
            weights: &WeightVector::designed(),
            redundancy: Some(&lib),
            structure_dir: None,
        },
    )
    .await;

    assert_eq!(report.disease_gene.symbol(), "CDKL5");
    // X-linked heterozygous deletion: mosaic, no residual allele to raise.
    assert!(!report.variant_assessment.direct_upregulation_permitted);
    let cands = candidates(&report);
    assert_eq!(cands.len(), 4);
    assert!(
        cands
            .iter()
            .all(|c| c.role == TargetRole::CompensatingParalog && c.direction == Direction::Up)
    );

    // CDKL2: screened, both genes expressed, no interaction. A549's growth
    // does not depend on CDKL5's neuronal substrates, so that null is no
    // information about brain (`D-024`).
    let cdkl2 = by_symbol(cands, "CDKL2");
    match redundancy(cdkl2) {
        DimensionStatus::Unscored { reason } => {
            assert!(reason.contains("proliferation screen"), "{reason}");
            assert!(reason.contains("Brain_Cortex"), "{reason}");
        }
        other => panic!("a null fitness screen must not score brain: {other:?}"),
    }
    // A co-citation is a primary-literature claim, and CDKL2's directional
    // neoplasm relation is carried as a moderate ceiling rather than dropped.
    assert_eq!(cdkl2.slot1_evidence.tier(), dr_core::EvidenceTier::Primary);
    assert_eq!(
        cdkl2.slot1_evidence.claim,
        dr_core::ClaimType::FunctionallyRedundantWith
    );
    assert_eq!(cdkl2.ceiling.risk_tier, dr_core::RiskTier::Moderate);
    assert!(
        cdkl2.rationale.contains("ceiling: Moderate"),
        "{}",
        cdkl2.rationale
    );
    assert_eq!(cdkl2.class, GeneClass::KinaseOrPhosphatase);
    assert!(cdkl2.class_source.is_some());

    // CDKL1: synthetic lethal, which raises the dimension whatever the tissue.
    let cdkl1 = by_symbol(cands, "CDKL1");
    assert_eq!(redundancy(cdkl1).score(), Some(0.95));

    // CDKL3: screened where neither gene is on, which is no information.
    match redundancy(by_symbol(cands, "CDKL3")) {
        DimensionStatus::Unscored { reason } => {
            assert!(reason.contains("expression floor"), "{reason}")
        }
        other => panic!("an unexpressed pair must not score: {other:?}"),
    }

    // CDK5: no HGNC record, so its identity is the Ensembl accession and the
    // screen, which publishes symbols, cannot have covered it.
    let cdk5 = by_symbol(cands, CDK5_ENS);
    assert!(matches!(cdk5.target.accession(), Accession::Ensembl(_)));
    assert_eq!(cdk5.class, GeneClass::Unclassified);
    match redundancy(cdk5) {
        DimensionStatus::Unscored { reason } => {
            assert!(reason.starts_with("not screened"), "{reason}")
        }
        other => panic!("an uncovered pair must not score: {other:?}"),
    }
    assert_eq!(cdk5.slot1_evidence.claim, dr_core::ClaimType::ParalogOf);
}

#[tokio::test]
async fn the_same_null_counts_where_the_target_tissue_is_proliferative() {
    let dir = scratch("cdkl5-lung-lib");
    let lib = library(dir.path());
    let (_cache_dir, fetcher) = seeded("cdkl5-lung");
    let report = run(
        &fetcher,
        &cdkl5_case(&["Lung"]),
        Layer1Inputs {
            weights: &WeightVector::designed(),
            redundancy: Some(&lib),
            structure_dir: None,
        },
    )
    .await;
    // The asymmetry is the tissue's, not the screen's: in lung, cell fitness
    // is the relevant readout and the null is a measured low score.
    let cdkl2 = by_symbol(candidates(&report), "CDKL2");
    assert_eq!(redundancy(cdkl2).score(), Some(0.05));
}

#[tokio::test]
async fn measuring_dimension_seven_narrows_the_interval_and_never_moves_a_bound_outward() {
    let dir = scratch("cdkl5-narrow-lib");
    let lib = library(dir.path());
    let (_cache_dir, fetcher) = seeded("cdkl5-narrow");
    let case = cdkl5_case(&["Brain_Cortex"]);

    // `run_live` is the no-local-inputs path and must score like it.
    let without = run_live(&fetcher, &case, &WeightVector::designed())
        .await
        .unwrap();
    assert_eq!(
        without,
        run(
            &fetcher,
            &case,
            Layer1Inputs::api_only(&WeightVector::designed())
        )
        .await
    );
    let inputs = Layer1Inputs {
        weights: &WeightVector::designed(),
        redundancy: Some(&lib),
        structure_dir: None,
    };
    assert_eq!(
        inputs.computable_dimensions(),
        vec!["functional_redundancy"]
    );
    let with = run(&fetcher, &case, inputs).await;

    let before = &by_symbol(candidates(&without), "CDKL1").composite;
    let after = &by_symbol(candidates(&with), "CDKL1").composite;
    assert!((before.unknown_weight() - after.unknown_weight() - 0.10).abs() < 1e-9);
    assert!(after.floor() >= before.floor());
    assert!(after.ceiling() <= before.ceiling());

    // A pair the table could not inform leaves its interval exactly as wide.
    let before = &by_symbol(candidates(&without), "CDKL3").composite;
    let after = &by_symbol(candidates(&with), "CDKL3").composite;
    assert_eq!(before.unknown_weight(), after.unknown_weight());
}

#[tokio::test]
async fn a_disease_gene_with_no_ensembl_id_has_no_paralogs_to_score() {
    let mut hgnc_body: serde_json::Value =
        serde_json::from_str(fixture!("hgnc_symbol_CDKL5.json")).unwrap();
    hgnc_body["response"]["docs"][0]
        .as_object_mut()
        .unwrap()
        .remove("ensembl_gene_id");
    let dir = scratch("cdkl5-no-ensembl");
    let cache = Cache::new(dir.path());
    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_symbol("CDKL5"),
        &hgnc_body.to_string(),
    );
    let fetcher = Fetcher::new(cache).unwrap();

    // Without a Compara lookup there is nothing to compensate with, and the
    // abstention says which route is left.
    let report = run(
        &fetcher,
        &cdkl5_case(&["Brain_Cortex"]),
        Layer1Inputs::api_only(&WeightVector::designed()),
    )
    .await;
    match &report.verdict {
        Layer1Verdict::Abstained {
            reason,
            dropped,
            would_change_this,
        } => {
            assert!(reason.contains("No druggable human paralog"), "{reason}");
            assert!(dropped.is_empty());
            assert!(would_change_this[0].contains("Engine P"));
        }
        other => panic!("expected an abstention, got {other:?}"),
    }

    // A hypomorphic allele still leaves the disease gene's own route open.
    let mut case = cdkl5_case(&["Brain_Cortex"]);
    case.consequence = MolecularConsequence::HypomorphicMissense;
    let report = run(
        &fetcher,
        &case,
        Layer1Inputs::api_only(&WeightVector::designed()),
    )
    .await;
    let cands = candidates(&report);
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].role, TargetRole::DiseaseGeneResidualAllele);
}
