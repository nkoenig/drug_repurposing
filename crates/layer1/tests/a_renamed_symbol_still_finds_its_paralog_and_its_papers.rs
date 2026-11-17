//! `D-008` through `run_live_full`: a case filed under the pre-2021 symbol
//! `ADSS` resolves to ADSS2 through HGNC's `prev_symbol`, and the paralog's
//! PubTator relations and co-citations are found under the old spellings when
//! the new ones return nothing. A rename that silently returned nothing would
//! look exactly like a gene with no literature (invariant 3).

use dr_core::provenance::DbSource;
use dr_layer1::{
    BiologicalSex, CaseInput, Layer1Error, Layer1Inputs, Layer1Verdict, MolecularConsequence,
    TopRank, Zygosity, run_live_full,
};
use dr_rank::WeightVector;
use dr_sources::pubtator::{self, EntityId};
use dr_sources::{Cache, CacheKey, Fetcher, ensembl, gtex, hgnc, opentargets};

fn put(cache: &Cache, source: DbSource, query: impl Into<String>, body: &str) {
    cache.put(&CacheKey::today(source, query), body).unwrap();
}

/// A fetcher over a seeded cache inside a directory that is removed when
/// the returned guard drops.
fn seeded(name: &str) -> (Fetcher, tempfile::TempDir) {
    let root = tempfile::Builder::new()
        .prefix(&format!("dr-layer1-{name}-"))
        .tempdir()
        .unwrap();
    let cache = Cache::new(root.path().join("cache"));
    let empty_hgnc = r#"{"response":{"numFound":0,"docs":[]}}"#;

    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_symbol("ADSS"),
        empty_hgnc,
    );
    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_prev_symbol("ADSS"),
        r#"{"response":{"numFound":1,"docs":[{"hgnc_id":"HGNC:292","symbol":"ADSS2","prev_symbol":["ADSS"],"ensembl_gene_id":"ENSG00000035687","entrez_id":"159","enzyme_id":["6.3.4.4"]}]}}"#,
    );
    put(
        &cache,
        DbSource::Gtex,
        gtex::urls::reference_gene("ENSG00000035687"),
        r#"{"data":[{"gencodeId":"ENSG00000035687.13","geneSymbol":"ADSS2"}]}"#,
    );
    put(
        &cache,
        DbSource::Gtex,
        gtex::urls::median_gene_expression("ENSG00000035687.13"),
        r#"{"data":[{"median":15.2,"tissueSiteDetailId":"Muscle_Skeletal","ontologyId":"UBERON:0001134","gencodeId":"ENSG00000035687.13","geneSymbol":"ADSS2","unit":"TPM"}]}"#,
    );
    put(
        &cache,
        DbSource::OpenTargets,
        opentargets::cache_query_key("ENSG00000035687"),
        r#"{"data":{"target":{"id":"ENSG00000035687","approvedSymbol":"ADSS2","safetyLiabilities":[],"hallmarks":{"cancerHallmarks":[]},"mousePhenotypes":[]}}}"#,
    );
    put(
        &cache,
        DbSource::Ensembl,
        ensembl::urls::paralogues_by_id("ENSG00000035687"),
        r#"{"data":[{"homologies":[{"type":"within_species_paralog","taxonomy_level":"Vertebrata","source":{"id":"ENSG00000035687","perc_id":75.44,"perc_pos":86.62,"species":"homo_sapiens","taxon_id":9606},"target":{"id":"ENSG00000185100","perc_id":75.27,"perc_pos":86.43,"species":"homo_sapiens","taxon_id":9606}}]}]}"#,
    );
    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_ensembl("ENSG00000185100"),
        r#"{"response":{"numFound":1,"docs":[{"hgnc_id":"HGNC:293","symbol":"ADSS1","prev_symbol":["ADSSL1"],"ensembl_gene_id":"ENSG00000185100","entrez_id":"122622","enzyme_id":["6.3.4.4"]}]}}"#,
    );
    put(
        &cache,
        DbSource::Gtex,
        gtex::urls::reference_gene("ENSG00000185100"),
        r#"{"data":[]}"#,
    );
    put(
        &cache,
        DbSource::OpenTargets,
        opentargets::cache_query_key("ENSG00000185100"),
        r#"{"data":{"target":null}}"#,
    );
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::relations(&EntityId::gene("ADSS1"), None, None),
        "[]",
    );
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::relations(&EntityId::gene("ADSSL1"), None, None),
        r#"[{"type":"associate","source":"@GENE_ADSSL1","target":"@DISEASE_Myopathy","publications":5}]"#,
    );
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::search_pair(
            &EntityId::gene("ADSS2"),
            &EntityId::gene("ADSS1"),
            None,
            None,
        ),
        r#"{"results":[],"count":0,"page_size":10,"current":1,"total_pages":0}"#,
    );
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::search("@GENE_ADSS AND @GENE_ADSSL1", None),
        r#"{"results":[{"pmid":41346369,"title":"Vertebrates have two ADSS genes","journal":null,"authors":null,"text_hl":null}],"count":1,"page_size":10,"current":1,"total_pages":1}"#,
    );
    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_symbol("NOT_A_GENE"),
        empty_hgnc,
    );
    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_prev_symbol("NOT_A_GENE"),
        empty_hgnc,
    );
    (Fetcher::new(cache).unwrap(), root)
}

fn adss_case() -> CaseInput {
    CaseInput {
        case_id: "adss1".into(),
        disease_name: "ADSS1 myopathy".into(),
        disease_id: None,
        gene_symbol: "ADSS".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::NonsenseOrFrameshiftWithNmd,
        zygosity: Zygosity::Homozygous,
        sex: Some(BiologicalSex::Male),
        target_tissues: vec!["Muscle_Skeletal".into()],
        phenotypes_hpo: vec![],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    }
}

#[tokio::test]
async fn old_spellings_are_tried_for_the_gene_its_relations_and_its_co_citations() {
    let (fetcher, root) = seeded("renamed");
    let structures = root.path().join("structures");
    std::fs::create_dir_all(&structures).unwrap();

    let report = run_live_full(
        &fetcher,
        &adss_case(),
        Layer1Inputs {
            weights: &WeightVector::designed(),
            redundancy: None,
            structure_dir: Some(&structures),
        },
    )
    .await
    .unwrap();
    assert_eq!(report.disease_gene.symbol(), "ADSS2");
    let Layer1Verdict::Targets { candidates, .. } = &report.verdict else {
        panic!("expected targets, got {:?}", report.verdict);
    };
    assert_eq!(candidates.len(), 1);
    let adss1 = &candidates[0];
    assert_eq!(adss1.target.symbol(), "ADSS1");
    let dims = adss1.dimensions.as_ref().unwrap();
    // The co-citation exists only under the old symbols: one paper, scored.
    assert!(dims.published_compensation.score().unwrap() > 0.0);
    // Neither gene carries a UniProt accession here, so dimension 2 has no
    // models to compare whether or not Foldseek is installed.
    assert!(!dims.structural_similarity.is_scored());
    assert!(matches!(
        report.verdict.top_rank(),
        TopRank::Decided { ref symbol, .. } if symbol == "ADSS1"
    ));
    assert_eq!(fetcher.traffic().live_fetches, 0);

    // A symbol HGNC knows under neither spelling is an error, not an empty
    // case.
    let mut case = adss_case();
    case.gene_symbol = "NOT_A_GENE".into();
    assert!(matches!(
        run_live_full(
            &fetcher,
            &case,
            Layer1Inputs::api_only(&WeightVector::designed())
        )
        .await,
        Err(Layer1Error::UnresolvedDiseaseGene { .. })
    ));
    assert_eq!(
        Layer1Verdict::Targets {
            candidates: vec![],
            dropped: vec![],
        }
        .top_rank(),
        TopRank::NoCandidates
    );
}
