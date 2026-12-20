mod execute;
mod harness;
mod literature;
mod rank;
mod render;

use super::*;
use dr_core::ids::{Accession, Pmid};

/// The abstention line is the reader-facing artifact that `D-035` broke:
/// it printed `slot4 0` while Slot 4 was blocking 36 of 59 candidates.
/// It must now show both blocking states, both populations, and the
/// identity rejections that are not slots at all.
#[test]
fn the_abstention_line_shows_both_states_and_both_populations() {
    use dr_bench::metrics::{DrugCounts, SlotCounts, SlotTally};

    // One fixture, two values: the `None` case is its own stage rather than
    // a mutation of this one half way through the test (`D-078`).
    let stage_with = |drugs: DrugCounts| AbstentionStage::AllWithheld {
        considered: 59,
        eligible: 16,
        drugs,
        slots: Box::new(SlotTally {
            population: 59,
            compound_to_target: SlotCounts {
                unfilled: 59,
                failed: 0,
            },
            safety_direction: SlotCounts {
                unfilled: 0,
                failed: 36,
            },
            ..Default::default()
        }),
        eligible_slots: Box::new(SlotTally {
            population: 16,
            tissue_context: SlotCounts {
                unfilled: 16,
                failed: 0,
            },
            ..Default::default()
        }),
        hazard_keywords_missing: false,
    };
    let stage = stage_with(DrugCounts::Counted {
        considered: 57,
        eligible: 15,
    });
    let text = describe_abstention(&stage);

    // The failure that used to be invisible.
    assert!(text.contains("slot4 0/36"), "{text}");
    // The population that used to be silently folded in.
    assert!(
        text.contains("43 record(s) are not approved drugs"),
        "{text}"
    );
    // Records and drugs, both named: a reader asking how many drugs were
    // considered must not be handed a count of records (`D-078`).
    assert!(
        text.contains("59 candidate record(s) over 57 distinct drug(s)"),
        "{text}"
    );
    assert!(
        text.contains("16 record(s) over 15 distinct drug(s) eligible"),
        "{text}"
    );
    // A report written before those counts says so rather than printing a
    // zero nobody measured (`D-023`, `D-078`).
    let older = describe_abstention(&stage_with(DrugCounts::NotCarried));
    assert!(
        older.contains("over a drug count this report does not carry"),
        "{older}"
    );
    assert!(!older.contains("0 distinct drug(s)"), "{older}");
    // Both tallies, each labelled with which population it is over.
    assert!(text.contains("over the 16 ELIGIBLE record(s)"), "{text}");
    assert!(text.contains("over all 59 considered record(s)"), "{text}");
    assert!(text.contains("(unfilled/failed)"), "{text}");
    assert!(
        text.contains("0 slot2 failure(s) contradicted by the literature"),
        "{text}"
    );
}
use dr_core::{Confidence, Direction, GeneRef, Provenance, RiskTier};
use dr_layer1::{
    CeilingAssessment, CeilingFlag, DroppedParalog, ParalogDimensions, TargetCandidate, TargetRole,
    VariantAssessment,
};
use dr_sources::ensembl;
use dr_sources::gtex;
use dr_sources::hgnc;
use dr_sources::opentargets;

#[test]
fn cli_enums_map_cleanly_and_symbol_expansion_works() {
    assert_eq!(
        MolecularConsequence::from(CliConsequence::NonsenseOrFrameshiftWithNmd),
        MolecularConsequence::NonsenseOrFrameshiftWithNmd
    );
    assert_eq!(
        MolecularConsequence::from(CliConsequence::DeletionNoTranscript),
        MolecularConsequence::DeletionNoTranscript
    );
    assert_eq!(
        MolecularConsequence::from(CliConsequence::CanonicalSpliceLoss),
        MolecularConsequence::CanonicalSpliceLoss
    );
    assert_eq!(
        MolecularConsequence::from(CliConsequence::HypomorphicMissense),
        MolecularConsequence::HypomorphicMissense
    );
    assert_eq!(
        MolecularConsequence::from(CliConsequence::DominantNegative),
        MolecularConsequence::DominantNegative
    );
    assert_eq!(
        MolecularConsequence::from(CliConsequence::GainOfFunction),
        MolecularConsequence::GainOfFunction
    );

    assert_eq!(
        Zygosity::from(CliZygosity::Heterozygous),
        Zygosity::Heterozygous
    );
    assert_eq!(
        Zygosity::from(CliZygosity::Homozygous),
        Zygosity::Homozygous
    );
    assert_eq!(
        Zygosity::from(CliZygosity::CompoundHeterozygous),
        Zygosity::CompoundHeterozygous
    );
    assert_eq!(
        Zygosity::from(CliZygosity::Hemizygous),
        Zygosity::Hemizygous
    );
    assert_eq!(BiologicalSex::from(CliSex::Female), BiologicalSex::Female);
    assert_eq!(BiologicalSex::from(CliSex::Male), BiologicalSex::Male);

    assert_eq!(symbols_for_query("ADSS2", false), vec!["ADSS2", "ADSS"]);
    assert_eq!(symbols_for_query("ADSS2", true), vec!["ADSS2"]);
    assert_eq!(symbols_for_query("UNKNOWN_XYZ", false), vec!["UNKNOWN_XYZ"]);
}

#[test]
fn renderers_format_table_csv_and_json_cleanly() {
    let hits = vec![
        pubtator::EntityHit {
            id: "@GENE_CDKL2".into(),
            biotype: "gene".into(),
            db_id: "8999".into(),
            db: "ncbi_gene".into(),
            name: "CDKL2".into(),
            description: String::new(),
            r#match: String::new(),
        },
        pubtator::EntityHit {
            id: "@VARIANT_rs1".into(),
            biotype: "variant".into(),
            db_id: "rs1".into(),
            db: "litvar".into(),
            name: "rs1".into(),
            description: String::new(),
            r#match: String::new(),
        },
    ];
    for fmt in [Format::Table, Format::Csv, Format::Json] {
        let mut buf = Vec::new();
        render_entities(&hits, fmt, &mut buf).unwrap();
        harness::assert_write_errors_propagate(|w| render_entities(&hits, fmt, w));
        assert!(!buf.is_empty());
    }

    let rels = vec![pubtator::Relation {
        relation: pubtator::RelationType::PositiveCorrelate,
        source: "@CHEMICAL_Metformin".into(),
        target: "@GENE_ADSS".into(),
        publications: 1,
    }];
    for fmt in [Format::Table, Format::Csv, Format::Json] {
        let mut buf = Vec::new();
        render_relations(&rels, fmt, &mut buf).unwrap();
        harness::assert_write_errors_propagate(|w| render_relations(&rels, fmt, w));
        assert!(!buf.is_empty());
    }

    let search = pubtator::SearchResponse {
        results: vec![pubtator::SearchHit {
            pmid: Pmid::new(36058289).unwrap(),
            title: "Metformin study".into(),
            journal: "Eur J Pharmacol".into(),
            authors: vec![],
            date: Some("2022-10-15".into()),
            doi: Some("10.1016/test".into()),
            pmcid: None,
            text_hl: "regulated @<m>GENE_ADSS</m> @GENE_289276 @@@ADSS@@@ in muscle.".into(),
        }],
        count: 1,
        page_size: 10,
        current: 1,
        total_pages: 1,
    };
    for fmt in [Format::Table, Format::Csv, Format::Json] {
        let mut buf = Vec::new();
        render_search(&search, fmt, &mut buf).unwrap();
        harness::assert_write_errors_propagate(|w| render_search(&search, fmt, w));
        assert!(!buf.is_empty());
    }
}

#[test]
fn render_layer1_handles_targets_and_abstentions_across_all_formats() {
    let p = Provenance::primary(Pmid::new(38326557).unwrap(), None);
    let scored = DimensionStatus::Scored {
        score: Confidence::new(0.8).unwrap(),
        summary: "ok".into(),
        provenance: p.clone(),
    };
    let unscored = DimensionStatus::Unscored {
        reason: "not run".into(),
    };
    let dims = ParalogDimensions {
        sequence_similarity: scored.clone(),
        structural_similarity: unscored.clone(),
        substrate_overlap: scored.clone(),
        expression_overlap: scored.clone(),
        knockout_phenotype_overlap: unscored.clone(),
        published_compensation: scored.clone(),
        functional_redundancy: unscored,
    };
    let case = CaseInput {
        case_id: "c1".into(),
        disease_name: "CDKL5 disorder".into(),
        disease_id: None,
        gene_symbol: "CDKL5".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::DeletionNoTranscript,
        zygosity: Zygosity::Heterozygous,
        sex: Some(BiologicalSex::Female),
        target_tissues: vec!["Brain_Cortex".into()],
        phenotypes_hpo: vec![],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    };
    let va = VariantAssessment::evaluate(&case, true);
    let g_cdkl2 = GeneRef::new(Accession::ncbi_gene(8999).unwrap(), "CDKL2");
    let report = Layer1Report {
        weights: dr_rank::WeightVector::designed(),
        case: case.clone(),
        disease_gene: GeneRef::new(Accession::ncbi_gene(6792).unwrap(), "CDKL5"),
        variant_assessment: va.clone(),
        verdict: Layer1Verdict::Targets {
            candidates: vec![TargetCandidate {
                target: g_cdkl2.clone(),
                role: TargetRole::CompensatingParalog,
                direction: Direction::Up,
                composite_score: 0.8,
                composite: dr_layer1::CompositeScore::measured(0.8, 0.70).unwrap(),
                scored_dimensions: 4,
                rationale: "good paralog".into(),
                slot1_evidence: dr_core::Evidence {
                    id: dr_core::EvidenceId::new("ev-1").unwrap(),
                    claim: dr_core::ClaimType::FunctionallyRedundantWith,
                    subject: "CDKL2".into(),
                    object: "CDKL5".into(),
                    provenance: p.clone(),
                    confidence: Confidence::new(0.8).unwrap(),
                    statement: "good paralog".into(),
                },
                ceiling: CeilingAssessment {
                    risk_tier: RiskTier::Moderate,
                    flags: vec![CeilingFlag {
                        summary: "EMT flag".into(),
                        tier: RiskTier::Moderate,
                        provenance: p.clone(),
                    }],
                },
                dimensions: Some(dims),
                abundance: dr_layer1::ParalogAbundance::Measured {
                    ratio: 0.441,
                    tissue: "Brain_Cortex".into(),
                    paralog_tpm: 3.57879,
                    disease_tpm: 8.11125,
                    units: "TPM".into(),
                    precision: dr_layer1::AbundancePrecision::Coarse,
                    per_tissue: vec![("Brain_Cortex".into(), 0.441)],
                    provenance: p.clone(),
                },
                class: dr_core::GeneClass::KinaseOrPhosphatase,
                class_source: Some("Kinase".into()),
            }],
            dropped: vec![DroppedParalog {
                target: g_cdkl2.clone(),
                reason: "blocked".into(),
                ceiling: CeilingAssessment {
                    risk_tier: RiskTier::Prohibitive,
                    flags: vec![],
                },
            }],
        },
    };
    for fmt in [Format::Table, Format::Csv, Format::Json] {
        let mut buf = Vec::new();
        render_layer1(&report, fmt, &mut buf).unwrap();
        harness::assert_write_errors_propagate(|w| render_layer1(&report, fmt, w));
        assert!(!buf.is_empty());
    }

    let abstained = Layer1Report {
        weights: dr_rank::WeightVector::designed(),
        case,
        disease_gene: g_cdkl2.clone(),
        variant_assessment: va,
        verdict: Layer1Verdict::Abstained {
            reason: "none".into(),
            dropped: vec![DroppedParalog {
                target: g_cdkl2,
                reason: "blocked".into(),
                ceiling: CeilingAssessment {
                    risk_tier: RiskTier::Prohibitive,
                    flags: vec![],
                },
            }],
            would_change_this: vec!["run Engine P".into()],
        },
    };
    let mut buf = Vec::new();
    render_layer1(&abstained, Format::Table, &mut buf).unwrap();
    assert!(String::from_utf8(buf).unwrap().contains("ABSTAINED"));
}

#[tokio::test]
async fn execute_runs_pubtator_and_layer1_commands_against_cache() {
    let env = harness::Offline::new("exec");
    let root = env.root.clone();
    let cache = env.cache();

    // Seed PubTator cache entries
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::autocomplete("CDKL2", 10),
            ),
            r#"[{"_id":"@GENE_CDKL2","biotype":"gene","db_id":"8999","db":"ncbi_gene","name":"CDKL2"}]"#,
        )
        .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::relations(&EntityId::gene("ADSS2"), None, None),
            ),
            "[]",
        )
        .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::relations(&EntityId::gene("ADSS"), None, None),
            ),
            "[]",
        )
        .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::search_pair(
                    &EntityId::parse("@CHEMICAL_Metformin").unwrap(),
                    &EntityId::gene("ADSS"),
                    None,
                    None,
                ),
            ),
            r#"{"results":[],"count":0,"page_size":10,"current":1,"total_pages":0}"#,
        )
        .unwrap();

    // Seed Layer 1 cache entries for CDKL2
    cache
        .put(
            &CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol("CDKL2")),
            r#"{"response":{"numFound":1,"docs":[{"hgnc_id":"HGNC:1782","symbol":"CDKL2","ensembl_gene_id":"ENSG00000138769","entrez_id":"8999"}]}}"#,
        )
        .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::Gtex,
                gtex::urls::reference_gene("ENSG00000138769"),
            ),
            r#"{"data":[]}"#,
        )
        .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::OpenTargets,
                opentargets::cache_query_key("ENSG00000138769"),
            ),
            r#"{"data":{"target":null}}"#,
        )
        .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::Ensembl,
                ensembl::urls::paralogues_by_id("ENSG00000138769"),
            ),
            r#"{"data":[]}"#,
        )
        .unwrap();

    let mut out = Vec::new();
    env.run_into(&["pubtator", "entity", "CDKL2"], &mut out)
        .await
        .unwrap();

    env.run_into(&["pubtator", "relations", "ADSS2"], &mut out)
        .await
        .unwrap();

    env.run_into(
        &[
            "pubtator",
            "search",
            "--e1",
            "@CHEMICAL_Metformin",
            "--e2",
            "@GENE_ADSS",
        ],
        &mut out,
    )
    .await
    .unwrap();

    env.run_into(&["layer1", "gene", "CDKL2"], &mut out)
        .await
        .unwrap();

    let yaml_path = root.join("case.yaml");
    std::fs::write(
        &yaml_path,
        "case_id: t\ndisease_name: d\ngene_symbol: CDKL2\nconsequence: hypomorphic_missense\nzygosity: heterozygous\n",
    )
    .unwrap();
    env.run_into(&["layer1", "run", yaml_path.to_str().unwrap()], &mut out)
        .await
        .unwrap();

    // Seed PubTator relations and Open Targets pathway_drugs for CDKL2 Layer 2 run
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::relations(&EntityId::gene("CDKL2"), None, None),
            ),
            "[]",
        )
        .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::OpenTargets,
                opentargets::pathway_cache_query_key("ENSG00000138769"),
            ),
            r#"{"data":{"target":{"id":"ENSG00000138769","approvedSymbol":"CDKL2","pathways":[{"pathwayId":"R-HSA-1","pathway":"Kinase signaling","topLevelTerm":"Signal Transduction"}],"interactions":{"count":0,"rows":[]},"drugAndClinicalCandidates":{"count":0,"rows":[]}}}}"#,
        )
        .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::OpenTargets,
                opentargets::pathway_cache_query_key("ENSG00000158125"),
            ),
            r#"{"data":{"target":{"id":"ENSG00000158125","approvedSymbol":"XDH","pathways":[],"interactions":{"count":0,"rows":[]},"drugAndClinicalCandidates":{"count":1,"rows":[{"id":"r1","maxClinicalStage":"APPROVAL","drug":{"id":"CHEMBL1467","name":"ALLOPURINOL","drugType":"Small molecule","maximumClinicalStage":"APPROVAL","mechanismsOfAction":{"rows":[{"actionType":"INHIBITOR","mechanismOfAction":"XDH inhibitor"}]}}}]}}}}"#,
        )
        .unwrap();

    for fmt in ["table", "csv", "json"] {
        env.run_into(
            &[
                "--format",
                fmt,
                "layer2",
                "target",
                "CDKL2",
                "--direction",
                "up",
                "--sigcom-limit",
                "0",
            ],
            &mut out,
        )
        .await
        .unwrap();

        env.run_into(
            &[
                "--format",
                fmt,
                "layer2",
                "run",
                yaml_path.to_str().unwrap(),
                "--sigcom-limit",
                "0",
            ],
            &mut out,
        )
        .await
        .unwrap();
    }

    // Seed OpenFDA and PubTator chemical relations for Layer 3 direction & run
    cache
        .put(
            &CacheKey::today(
                DbSource::OpenFda,
                dr_sources::openfda::urls::label_by_generic_name("ALLOPURINOL", 3),
            ),
            r#"{"results":[]}"#,
        )
        .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::relations(
                    &EntityId::chemical_in_pubtator_casing("Allopurinol"),
                    Some("CAUSE"),
                    None,
                ),
            ),
            "[]",
        )
        .unwrap();
    // The direction check asks with the name as given and a lower-case type.
    env.seed_pubtator(
        pubtator::urls::relations(
            &EntityId::chemical_in_pubtator_casing("ALLOPURINOL"),
            Some("cause"),
            None,
        ),
        "[]",
    );

    for fmt in ["table", "csv", "json"] {
        env.run_into(
            &[
                "--format",
                fmt,
                "layer3",
                "direction",
                "ALLOPURINOL",
                "--disease",
                "CDKL5 deficiency disorder",
                "--target",
                "CDKL2",
            ],
            &mut out,
        )
        .await
        .unwrap();

        env.run_into(
            &[
                "--format",
                fmt,
                "layer3",
                "run",
                yaml_path.to_str().unwrap(),
                "--sigcom-limit",
                "0",
            ],
            &mut out,
        )
        .await
        .unwrap();
    }

    // The same run with a literature survey (`D-084`). The search is seeded
    // with no paper, so the survey runs and reports an empty list.
    let topic = dr_survey::search::topic_from_hgnc(
        &env.fetcher,
        "CDKL2",
        Some("d".into()),
        dr_survey::Scope::TitleOrAbstract,
    )
    .await
    .unwrap();
    dr_survey::seed::search_page(
        env.cache(),
        &topic.query(),
        "*",
        &dr_survey::seed::example::page_body(0, "*", vec![]),
    )
    .unwrap();
    let surveys = env.path("literature");
    let tool = env.write("claude", "");
    let mut surveyed = Vec::new();
    env.run_into(
        &[
            "--literature",
            "--reader",
            "claude-code:example-model",
            // A stand-in for the signed-in tool, so this does not depend on
            // one being installed. No paper is listed, so it is never run.
            "--reader-tool",
            tool.to_str().unwrap(),
            "--literature-dir",
            surveys.to_str().unwrap(),
            "--literature-index",
            "europe-pmc",
            "--literature-fetch",
            "3",
            "--literature-min-papers",
            "2",
            "layer3",
            "run",
            yaml_path.to_str().unwrap(),
            "--sigcom-limit",
            "0",
        ],
        &mut surveyed,
    )
    .await
    .unwrap();
    let surveyed = String::from_utf8(surveyed).unwrap();
    assert!(
        surveyed.contains("0 listed, 0 fetched, 0 read by a model"),
        "{surveyed}"
    );
    assert!(surveyed.contains("replication rule  at least 2 independent paper(s)"));
    assert!(surveyed.contains("EMITTED ON THIS ROUTE (0)"));
    assert!(surveys.join("cdkl2").exists(), "the survey is kept");

    // A survey reads every paper it fetches through a signed-in tool, so a
    // reader with none makes no survey and the run goes on.
    let mut unsurveyed = Vec::new();
    env.run_into(
        &[
            "--literature",
            "--reader",
            "google:example-model",
            "layer3",
            "run",
            yaml_path.to_str().unwrap(),
            "--sigcom-limit",
            "0",
        ],
        &mut unsurveyed,
    )
    .await
    .unwrap();
    assert!(
        !String::from_utf8(unsurveyed)
            .unwrap()
            .contains("replication rule")
    );

    assert_eq!(Direction::from(CliDirection::Up), Direction::Up);
    assert_eq!(Direction::from(CliDirection::Down), Direction::Down);
}

/// An ADSS1 Layer 2 report exercising every engine: a Slot-2-ready Engine L
/// hit and a relation-only one, a direction-only Engine S hit with a proposed
/// screen, Engine P and Engine K.
fn adss1_layer2_report() -> Layer2Report {
    use dr_core::evidence::{ExperimentalCondition, Levels, Measurand, MeasuredEffect};
    use dr_core::provenance::L1000Tier;
    use dr_layer2::kg_prior::{KgPriorReport, KgPriorRow};
    use dr_layer2::literature::{CitedLiteraturePaper, LiteratureCompoundHit};
    use dr_layer2::pathway::{PathwayDrugCandidate, PathwayNode, PathwayReport};
    use dr_layer2::signature::{
        ProposedScreen, SignatureCompoundHit, SignatureSourceKind, TargetSignatureReport,
    };
    use dr_sources::opentargets::PathwayEntry;

    let p = Provenance::primary(Pmid::new(36058289).unwrap(), None);
    let g_adss2 = GeneRef::new(Accession::ncbi_gene(159).unwrap(), "ADSS2");
    let eff = MeasuredEffect::new(
        "Metformin",
        g_adss2.clone(),
        2.12,
        Measurand::Transcript,
        "C57BL/6J mouse gastrocnemius, RT-qPCR",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        p.clone(),
    )
    .unwrap()
    .with_padj(0.01);

    let tr = TargetCompoundReport {
        extraction: dr_layer2::literature::ExtractionFunnel::not_run(),
        target: g_adss2.clone(),
        target_class: dr_core::GeneClass::MetabolicEnzyme,
        class_source: Some("Ligase".into()),
        direction: Direction::Up,
        slot1_justification: None,
        literature_hits: vec![
            LiteratureCompoundHit {
                compound: "Metformin, HCl".into(),
                chemical_entity_id: "@CHEMICAL_Metformin".into(),
                target: g_adss2.clone(),
                direction: Direction::Up,
                matched_gene_symbol: "ADSS".into(),
                relation_type: pubtator::RelationType::PositiveCorrelate,
                papers: vec![CitedLiteraturePaper {
                    pmid: Pmid::new(36058289).unwrap(),
                    title: "Metformin study".into(),
                    journal: "Eur J Pharmacol".into(),
                    date: Some("2022-10-15".into()),
                    snippet: "snippet".into(),
                    mentioned_ncbi_genes: vec![],
                    provenance: p.clone(),
                }],
                isoform_resolved: true,
                isoform_note: "curated".into(),
                measured_effect: Some(eff.clone()),
            },
            LiteratureCompoundHit {
                compound: "OtherCompound".into(),
                chemical_entity_id: "@CHEMICAL_Other".into(),
                target: g_adss2.clone(),
                direction: Direction::Up,
                matched_gene_symbol: "ADSS".into(),
                relation_type: pubtator::RelationType::PositiveCorrelate,
                papers: vec![],
                isoform_resolved: false,
                isoform_note: "unresolved".into(),
                measured_effect: None,
            },
        ],
        signature_report: TargetSignatureReport {
            target: g_adss2.clone(),
            direction: Direction::Up,
            l1000_tier: L1000Tier::Bing,
            l1000_matched_symbol: Some("ADSS".into()),
            l1000_queried: true,
            hits: vec![SignatureCompoundHit {
                compound: "pinitol".into(),
                source_kind: SignatureSourceKind::SigComLincsL1000,
                cell_line_or_model: "PC3".into(),
                dose: Some("1 uM".into()),
                timepoint: Some("24 h".into()),
                tissue_matched: false,
                // A SigCom LINCS hit: direction known, magnitude never
                // measured (`D-033`). This fixture exercises the CSV and
                // human-readable paths that must leave the effect-size
                // columns empty rather than print a rank statistic.
                effect: dr_layer2::signature::EffectEvidence::DirectionOnly {
                    direction: Direction::Up,
                    statistic: "SigCom LINCS L1000 PC3 single-gene rank enrichment \
                                z=1.7319 (not a fold change), L1000 tier Bing, \
                                dose=1 uM, time=24 h"
                        .into(),
                    provenance: eff.provenance().clone(),
                },
                tissue_replication: dr_layer2::replication::TissueReplication::NotApplicable,
                transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
            }],
            opposing_measurements: Vec::new(),
            proposed_screen: Some(ProposedScreen::new(
                g_adss2.clone(),
                Direction::Up,
                dr_core::GeneClass::MetabolicEnzyme,
                &["Muscle_Skeletal".into()],
                "confirm in muscle".into(),
            )),
        },
        slot2_effects: vec![eff],
        counter_literature: dr_layer2::literature::CounterLiterature::NotSearched,
    };

    let kg_row = KgPriorRow {
        rank: 1,
        drug_id: "DB001".into(),
        drug: "TestDrug".into(),
        score: 1.5,
        percentile: 99.9,
        promiscuous_hub: false,
        collapsed_embedding: false,
        adjusted_score: 1.5,
    };

    Layer2Report {
        case_id: "adss1-test".into(),
        disease_name: "ADSS1 myopathy".into(),
        disease_gene: GeneRef::new(Accession::ncbi_gene(122622).unwrap(), "ADSS1"),
        target_reports: vec![tr],
        pathway_report: Some(PathwayReport {
            seed_symbol: "ADSS1".into(),
            seed_ensembl_id: "ENSG00000185100".into(),
            pathways: vec![PathwayEntry {
                pathway_id: "R-HSA-73817".into(),
                pathway: "Purine biosynthesis".into(),
                top_level_term: Some("Metabolism".into()),
            }],
            inspected_nodes: vec![PathwayNode {
                ensembl_id: "ENSG00000116748".into(),
                symbol: "AMPD1".into(),
                interaction_score: None,
                relationship: "cycle partner".into(),
            }],
            drug_candidates: vec![PathwayDrugCandidate {
                compound: "D-ribose, oral".into(),
                chembl_id: "DB001".into(),
                max_clinical_stage: "APPROVAL".into(),
                action_type: "SUBSTRATE".into(),
                mechanism_of_action: "Purine pool substrate".into(),
                pathway_node_symbol: "AMPD1".into(),
                pathway_node_ensembl: "ENSG00000116748".into(),
                node_relationship: "cycle partner".into(),
                provenance: p,
            }],
        }),
        kg_prior_report: Some(KgPriorReport {
            total_drugs_scored: 10,
            promiscuous_hubs_flagged: 1,
            collapsed_embeddings_flagged: 0,
            top_indications: vec![kg_row.clone()],
            top_contraindications: vec![],
            audited_compounds: vec![kg_row],
        }),
    }
}

#[test]
fn render_layer2_formats_all_engines_across_table_csv_and_json() {
    let report = adss1_layer2_report();
    for fmt in [Format::Table, Format::Csv, Format::Json] {
        let mut buf = Vec::new();
        render_layer2(&report, fmt, &mut buf).unwrap();
        harness::assert_write_errors_propagate(|w| render_layer2(&report, fmt, w));
        let text = String::from_utf8(buf).unwrap();
        assert!(text.contains("Metformin"));
        assert!(text.contains("D-ribose"));
    }
}

#[test]
fn render_bench_formats_the_real_labeled_set_across_table_csv_and_json() {
    use dr_bench::Baselines;
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let set = LabeledSet::from_yaml_file(root.join("bench/labeled_set.yaml"))
        .expect("the committed labeled set loads");
    // No MATRIX extract: the data directory is gitignored, so the arm is
    // absent here. That is exactly the case the renderer must not dress up.
    let baselines = Baselines::load_for(&set, &root, None).expect("TxGNN arms load from txgnn/");
    let report = dr_bench::score_all(&set, &Default::default(), &baselines, 100);

    for fmt in [Format::Table, Format::Csv, Format::Json] {
        let mut buf = Vec::new();
        render_bench(&report, fmt, &mut buf).unwrap();
        harness::assert_write_errors_propagate(|w| render_bench(&report, fmt, w));
        let text = String::from_utf8(buf).unwrap();
        assert!(text.contains("BM-001"), "{fmt:?} names the entries");
        assert!(text.contains("Allopurinol"), "{fmt:?} names the labels");
        assert!(
            text.contains("txgnn:indication"),
            "{fmt:?} names the baseline arm it used"
        );
    }

    // The table must say "n/a" rather than print 0.0% for a rate nothing
    // was measured over, and must not claim a MATRIX comparison it lacks.
    let mut buf = Vec::new();
    render_bench(&report, Format::Table, &mut buf).unwrap();
    let table = String::from_utf8(buf).unwrap();
    assert!(table.contains("n/a"), "undefined rates render as n/a");
    assert!(table.contains("NOT ATTEMPTED"));
    assert!(
        table.contains("no labels: contributes behaviour, not scores"),
        "the unscorable ADSS1 entry is called out"
    );
    assert!(!table.contains("matrix #"), "no MATRIX arm was loaded");
}

#[test]
fn render_bench_reports_an_undefined_rate_as_n_a_not_zero() {
    // Guards the distinction directly: pct(None) and pct(Some(0.0)) must
    // never render the same, or a reader concludes we measured and failed.
    assert_eq!(pct(None), "n/a");
    assert_eq!(pct(Some(0.0)), "0.0%");
    assert_eq!(pct(Some(1.0)), "100.0%");
}

/// An ADSS1 Layer 3 report with one emitted candidate (metformin -> ADSS2),
/// one withheld (oxypurinol, Slot 2 unfilled) and one proposed screen.
fn adss1_layer3_report() -> Layer3Report {
    use dr_core::evidence::{ExperimentalCondition, Levels, Measurand, MeasuredEffect};
    use dr_core::{CandidateBuilder, ClaimType, Evidence, EvidenceId, SafetyVerdict};
    use dr_layer2::signature::ProposedScreen;
    use dr_layer3::counter_evidence::{
        CounterEvidenceItem, CounterEvidenceReport, CounterEvidenceSeverity, SourceType,
        TaggedSource,
    };
    use dr_layer3::isoform::{IsoformMethod, IsoformResolution};
    use dr_layer3::{VerifiedCandidate, WithheldCandidate, build_drugmech_path};

    let p = Provenance::primary(Pmid::new(36058289).unwrap(), None);
    let adss1 = GeneRef::new(Accession::ncbi_gene(122622).unwrap(), "ADSS1");
    let adss2 = GeneRef::new(Accession::ncbi_gene(159).unwrap(), "ADSS2");
    let s1 = Evidence {
        id: EvidenceId::new("s1").unwrap(),
        claim: ClaimType::ParalogOf,
        subject: "ADSS2".into(),
        object: "ADSS1".into(),
        provenance: p.clone(),
        confidence: Confidence::new(0.84).unwrap(),
        statement: "ADSS2 paralog".into(),
    };
    let eff = MeasuredEffect::new(
        "Metformin",
        adss2.clone(),
        0.85,
        Measurand::TranscriptAndProtein,
        "Rat skeletal muscle in vivo",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        p.clone(),
    )
    .unwrap();
    let s3 = Evidence {
        id: EvidenceId::new("s3").unwrap(),
        claim: ClaimType::ExpressedIn,
        subject: "ADSS2".into(),
        object: "Muscle_Skeletal".into(),
        provenance: p.clone(),
        confidence: Confidence::new(0.85).unwrap(),
        statement: "Muscle delivery verified".into(),
    };
    let safety = SafetyVerdict {
        direction_check_passed: true,
        risk: RiskTier::Low,
        supporting: vec![s3.clone()],
        flags: vec![dr_core::candidate::SafetyFlag::informational(
            "caution lactic acidosis",
        )],
    };
    let metformin = dr_core::compound::CompoundRef::new(
        "Metformin",
        dr_core::compound::RegulatoryStatus::Approved {
            pathway: dr_core::compound::ApprovalPathway::NewDrug,
            application_number: "NDA208026".into(),
            accession: dr_core::compound::CompoundAccession::unii("786Z46389E").unwrap(),
        },
    )
    .resolved_as("METFORMIN");
    let cand = CandidateBuilder::new(metformin, adss2.clone())
        .target_justification(s1)
        .compound_to_target(eff)
        .tissue_context(s3)
        .safety(safety)
        .build()
        .unwrap();
    let case = CaseInput {
        case_id: "adss1".into(),
        disease_name: "ADSS1 myopathy".into(),
        disease_id: None,
        gene_symbol: "ADSS1".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::HypomorphicMissense,
        zygosity: Zygosity::CompoundHeterozygous,
        sex: None,
        target_tissues: vec!["Muscle_Skeletal".into()],
        phenotypes_hpo: vec!["myopathy".into()],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    };
    let path = build_drugmech_path(&case, &adss1, &cand);
    let ce = CounterEvidenceReport {
        items: vec![CounterEvidenceItem {
            compound: "Metformin".into(),
            target_symbol: "ADSS2".into(),
            source_type: SourceType::PeerReviewed,
            severity: CounterEvidenceSeverity::WeakensMechanisticClaim,
            summary: "test counter-evidence".into(),
            contrasts_with: Some("Allopurinol".into()),
            provenance: p,
        }],
        literature: dr_layer3::counter_evidence::LiteratureSearch::NotSearched,
    };

    Layer3Report {
        case,
        disease_gene: adss1,
        hazard_keywords: vec!["myopathy".into()],
        layer1_targets: 1,
        targets_examined: 1,
        literature: Default::default(),
        outcomes: Default::default(),
        emitted_candidates: vec![VerifiedCandidate {
            candidate: cand,
            source_engine: "EngineL".into(),
            isoform_resolution: IsoformResolution::Resolved {
                accession: Accession::ncbi_gene(159).unwrap(),
                symbol: "ADSS2".into(),
                method: IsoformMethod::AntibodyImmunogenVerified,
                note: "ABclonal A6516 -> P30520".into(),
            },
            mechanism_path: path,
            counter_evidence: ce.clone(),
            source_tags: vec![TaggedSource {
                slot_or_role: "Slot 2".into(),
                source_type: SourceType::PeerReviewed,
                citation: "PMID:36058289".into(),
                is_inferred: false,
            }],
            rests_on_inference: false,
        }],
        withheld_candidates: vec![WithheldCandidate {
            compound_ref: dr_core::compound::CompoundRef::unresolved("Oxypurinol"),
            compound: "OXYPURINOL".into(),
            target: adss2.clone(),
            source_engine: "EngineP".into(),
            isoform_resolution: IsoformResolution::Unresolved {
                symbol_queried: "ADSS".into(),
                reason: "pathway".into(),
            },
            slots: dr_core::SlotReport {
                target_justification: dr_core::SlotState::Filled,
                compound_to_target: dr_core::SlotState::Unfilled,
                tissue_context: dr_core::SlotState::Filled,
                safety_direction: dr_core::SlotState::Filled,
            },
            // A passing Slot 4 sitting on a label that *does* warn about the
            // phenotype, with the match discounted because the drug's own
            // indication accounts for it (`D-039`). This is the case `D-076`
            // made visible, so the fixture carries it.
            safety: dr_core::WithheldSafety::Evaluated {
                risk: dr_core::candidate::RiskTier::Low,
                flags: vec![dr_core::candidate::SafetyFlag::discounted(
                    "myopathy named in this label's own indications",
                )],
            },
            build_error: "missing slots".into(),
            rationale: "no measured effect".into(),
            counter_evidence: ce,
        }],
        proposed_screens: vec![{
            let mut ps = ProposedScreen::new(
                adss2,
                Direction::Up,
                dr_core::GeneClass::MetabolicEnzyme,
                &["Muscle_Skeletal".into()],
                "confirm in muscle".into(),
            );
            // One approved drug waiting only on what this screen measures, and
            // one compound that is not a drug: the second is counted and not
            // listed (invariant 7), which is what the old `Vec<String>`
            // shortlist could not express.
            ps.assemble_shortlist([
                (
                    dr_core::compound::CompoundRef::new(
                        "Sirolimus",
                        dr_core::compound::RegulatoryStatus::Approved {
                            pathway: dr_core::compound::ApprovalPathway::NewDrug,
                            application_number: "NDA021083".into(),
                            accession: dr_core::compound::CompoundAccession::unii("W36ZG6FT64")
                                .unwrap(),
                        },
                    ),
                    vec![
                        dr_core::Slot::CompoundToTarget,
                        dr_core::Slot::TissueContext,
                    ],
                ),
                (
                    dr_core::compound::CompoundRef::unresolved("BRD-K18135438"),
                    vec![dr_core::Slot::CompoundToTarget],
                ),
            ]);
            ps
        }],
    }
}

#[test]
fn render_layer3_formats_emitted_withheld_and_screens_across_all_formats() {
    let report = adss1_layer3_report();
    for fmt in [Format::Table, Format::Csv, Format::Json] {
        let mut buf = Vec::new();
        render_layer3(&report, fmt, &mut buf).unwrap();
        harness::assert_write_errors_propagate(|w| render_layer3(&report, fmt, w));
        let text = String::from_utf8(buf).unwrap();
        assert!(text.contains("Metformin"));
        assert!(text.contains("OXYPURINOL"));
    }
}

/// `D-086`: a sorted report prints every record with every label, in the
/// table and in the CSV, and a caution is never folded into a label list.
#[test]
fn a_sorted_report_prints_every_label_in_the_table_and_the_csv() {
    use dr_core::SlotState;
    use dr_core::outcome::{
        DoseBasis, OutcomeContext, OutcomeFacts, OutcomeLists, OutcomeRecord, Proposal,
        RecordDetail, TissueSource, sort,
    };
    let mut report = adss1_layer3_report();
    let vc = &report.emitted_candidates[0];
    let unknown = dr_core::compound::CompoundRef::unresolved("BRD-EXAMPLE");
    let context = |proposal| OutcomeContext {
        dose_basis: DoseBasis::Unspecified,
        exposure: dr_core::exposure::Exposure::NotAssessed,
        tissue_source: TissueSource::EffectsOwnSystem,
        proposal,
    };
    let records = vec![
        OutcomeRecord {
            compound: vc.candidate.compound().clone(),
            target: vc.candidate.target().clone(),
            source_engine: vc.source_engine.clone(),
            detail: RecordDetail::Emitted { index: 0 },
            outcome: sort(&OutcomeFacts {
                compound: vc.candidate.compound(),
                target_justified: true,
                effect_state: SlotState::Filled,
                effect: Some(vc.candidate.compound_to_target()),
                tissue_state: SlotState::Filled,
                tissue_basis: None,
                safety_state: SlotState::Filled,
                context: context(Proposal::OnTarget),
            }),
        },
        OutcomeRecord {
            compound: unknown.clone(),
            target: report.disease_gene.clone(),
            source_engine: "Engine K (test)".into(),
            detail: RecordDetail::NotCarried,
            outcome: sort(&OutcomeFacts {
                compound: &unknown,
                target_justified: false,
                effect_state: SlotState::Unfilled,
                effect: None,
                tissue_state: SlotState::Unfilled,
                tissue_basis: None,
                safety_state: SlotState::Unfilled,
                context: context(Proposal::DiseasePrediction),
            }),
        },
        // The same measurement with a label peak above the tested figure.
        OutcomeRecord {
            compound: vc.candidate.compound().clone(),
            target: vc.candidate.target().clone(),
            source_engine: "Engine S (test)".into(),
            detail: RecordDetail::NotCarried,
            outcome: sort(&OutcomeFacts {
                compound: vc.candidate.compound(),
                target_justified: true,
                effect_state: SlotState::Filled,
                effect: Some(vc.candidate.compound_to_target()),
                tissue_state: SlotState::Filled,
                tissue_basis: None,
                safety_state: SlotState::Filled,
                context: OutcomeContext {
                    exposure: dr_core::exposure::Exposure::compare(
                        dr_core::exposure::Concentration::parse("10 uM").unwrap(),
                        dr_core::exposure::PlasmaPeak {
                            level: dr_core::exposure::Concentration::parse("20 uM").unwrap(),
                            dose: "500 mg".into(),
                            quote: "peak plasma levels of 20 uM after 500 mg".into(),
                            label: "TEST LABEL".into(),
                            read_by: "test reader, unscored".into(),
                        },
                        None,
                    ),
                    ..context(Proposal::OnTarget)
                },
            }),
        },
    ];
    report.outcomes = OutcomeLists::Sorted { records };

    let render = |fmt| {
        let mut buf = Vec::new();
        render_layer3(&report, fmt, &mut buf).unwrap();
        String::from_utf8(buf).unwrap()
    };
    let table = render(Format::Table);
    for want in [
        // The result in sentences comes first, before any count (`D-100`),
        // and the lists are named in words rather than in this program's own.
        "--- THE RESULT ---",
        "No drug can be recommended for this case.",
        "What next:",
        "worth trying next",
        "cannot be judged yet",
        "Nobody has measured the thing that would decide it",
        "0   next: candidate for further validation",
        "3   next: get the measurement each record names",
        "!! BLOOD LEVEL ONLY",
        "a dose on the drug's own label reaches the tested concentration in blood",
        "label peak blood level 20 uM after 500 mg = 20.000 uM, at or above the 10 uM tested",
        "read by test reader, unscored",
        "Not sorted here",
        "A passed safety check means only",
        "[gap: exposure]",
        "!! NOT AN APPROVED DRUG",
        "!! SAFETY NOT CHECKED",
        "identity: ",
        "source tier: ",
        "source: ",
        "measures ",
        "tissue matched",
        "dose basis unspecified",
        "no tissue evidence",
        "knowledge-graph prediction",
    ] {
        assert!(table.contains(want), "{want:?} missing from:\n{table}");
    }
    harness::assert_write_errors_propagate(|w| render_layer3(&report, Format::Table, w));

    let csv = render(Format::Csv);
    let mut lines = csv.lines();
    let header = lines.next().unwrap();
    assert!(header.starts_with("outcome_list,gap,compound,"));
    let columns = header.split(',').count();
    assert_eq!(columns, 29);
    assert!(header.contains(",dose_basis,exposure,safety,"));
    let rows: Vec<&str> = lines.collect();
    assert_eq!(rows.len(), 3, "one row per record");
    assert!(rows[2].contains("label peak blood level 20 uM after 500 mg"));
    assert!(rows[2].contains("BLOOD LEVEL ONLY"));
    assert!(rows[0].starts_with("unresolved,exposure,Metformin,"));
    assert!(rows[1].contains("NOT AN APPROVED DRUG"));
    harness::assert_write_errors_propagate(|w| render_layer3(&report, Format::Csv, w));
}

#[test]
fn a_run_that_surveyed_reports_the_disease_model_route_apart_from_the_paralog_route() {
    use dr_core::disease_model::LiteratureEvidence;
    let mut report = adss1_layer3_report();
    let table = |r: &Layer3Report| {
        let mut buf = Vec::new();
        render_layer3(r, Format::Table, &mut buf).unwrap();
        String::from_utf8(buf).unwrap()
    };
    // A run that made no survey prints nothing about one.
    assert!(!table(&report).contains("THE LITERATURE"));

    report.literature = LiteratureEvidence::Failed {
        why: "the search could not be reached".into(),
    };
    let text = table(&report);
    assert!(
        text.contains(
            "NOT LISTED OR READ, which says nothing about the literature: the search could"
        ),
        "{text}"
    );

    let mut lit = dr_survey::seed::example::literature_report();
    report.literature = LiteratureEvidence::Ran(Box::new(lit.clone()));
    harness::assert_write_errors_propagate(|w| render_layer3(&report, Format::Table, w));
    let text = table(&report);
    assert!(
        text.contains("2 listed, 1 fetched, 1 read by a model"),
        "{text}"
    );
    // Europe PMC's total is the only one of the six, so it is printed under
    // its own name and never as the whole search's.
    assert!(
        text.contains("Europe PMC reports 2 matching record(s)"),
        "{text}"
    );
    assert!(!text.contains("reader trust"), "{text}");
    assert!(text.contains("has not been measured"), "{text}");
    assert!(
        text.contains("replication rule  at least 1 independent paper(s)"),
        "{text}"
    );
    assert!(
        text.contains(
            "EMITTED ON THIS ROUTE (1). Not counted with the paralog route's candidates."
        ),
        "{text}"
    );
    assert!(text.contains("* Examplamine ["), "{text}");
    assert!(text.contains("- improved on network activity in GENE1-deficient neurons (64%)"));
    assert!(text.contains("[not a model of the disease]"), "{text}");
    assert!(text.contains("LEADS THAT ARE APPROVED DRUGS (2)"), "{text}");
    assert!(text.contains("boxed_warning names seizure"), "{text}");
    assert!(
        text.contains("reported by 1 paper(s), and the rule asks for 2"),
        "{text}"
    );
    assert!(
        text.contains("NAMED AND NOT AN APPROVED DRUG (1), so never emitted: Placebol"),
        "{text}"
    );
    assert!(text.contains("1 intervention(s) named are not compounds"));
    assert!(
        text.contains("Examplamine is also considered on the paralog route; named in PMID:101")
    );
    assert!(text.contains(dr_core::disease_model::WHAT_A_RESULT_IS));
    assert!(text.contains(dr_core::disease_model::WHAT_THE_SAFETY_CHECK_COVERS));
    // The paralog route's own section is unchanged beside it.
    assert!(text.contains("Metformin"));

    // The JSON carries the whole section.
    let mut buf = Vec::new();
    render_layer3(&report, Format::Json, &mut buf).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&buf).unwrap();
    assert_eq!(json["literature"]["state"], "ran");
    assert_eq!(json["literature"]["emitted"].as_array().unwrap().len(), 1);
    let back: Layer3Report = serde_json::from_slice(&buf).unwrap();
    assert_eq!(back.literature, report.literature);

    // With nothing read, the report says the zero is about what was read.
    lit.papers_read = 0;
    lit.emitted.clear();
    lit.leads.clear();
    lit.not_compounds = 0;
    lit.also_named.clear();
    report.literature = LiteratureEvidence::Ran(Box::new(lit));
    let text = table(&report);
    assert!(text.contains("No paper has been read by a model"), "{text}");
    assert!(!text.contains("not fully read"), "{text}");

    // A fetched paper the model did not get through is named with its reason.
    if let LiteratureEvidence::Ran(lit) = &mut report.literature {
        lit.not_fully_read = vec![
            dr_core::disease_model::PaperNotRead {
                paper: "PMID:1".into(),
                pieces: 3,
                why: "the tool is not installed".into(),
            },
            dr_core::disease_model::PaperNotRead {
                paper: "PMID:2".into(),
                pieces: 0,
                why: "nothing fetched for it can be shown to a model".into(),
            },
        ];
    }
    let text = table(&report);
    // Every such paper is listed, not the first.
    assert!(
        text.contains("2 of 1 fetched paper(s) not fully read by the model")
            && text.contains("PMID:1 (3 piece(s)): the tool is not installed")
            && text.contains("PMID:2: nothing fetched for it can be shown to a model"),
        "{text}"
    );
    assert!(!text.contains(dr_core::disease_model::WHAT_THE_SAFETY_CHECK_COVERS));
}

/// The label lookup is on unless turned off, through the reader's own
/// signed-in tool, and a run that cannot look anything up says why.
#[test]
fn the_label_lookup_is_on_by_default_and_says_why_when_it_cannot_run() {
    use dr_sources::reader::{Provider, ReaderModel};
    let default = Cli::parse_from(["dr", "layer3", "run", "case.yaml"]);
    assert!(!default.no_exposure);
    // Reading the literature is one switch, on unless turned off (`D-092`).
    assert!(!default.no_literature);
    let off = Cli::parse_from(["dr", "--no-literature", "layer3", "run", "c"]);
    assert!(off.no_literature);
    // Turned off and then named again, it is back on.
    let back_on = Cli::parse_from([
        "dr",
        "--no-literature",
        "--literature",
        "layer3",
        "run",
        "c",
    ]);
    assert!(!back_on.no_literature);
    for retired in ["--extract", "--no-extract", "--survey", "--no-free-copies"] {
        assert!(Cli::try_parse_from(["dr", retired, "layer3", "run", "c"]).is_err());
    }
    assert_eq!(
        exposure_reader(false, &default.reader, |_| true),
        Ok(ReaderModel::default_reader())
    );
    let codex = ReaderModel::new(Provider::OpenAi, "example-model");
    assert_eq!(
        exposure_reader(false, &codex, |_| true).unwrap().provider,
        Provider::Codex
    );
    let named = ReaderModel::new(Provider::ClaudeCode, "example-model");
    assert_eq!(exposure_reader(false, &named, |_| true), Ok(named.clone()));

    let off = Cli::parse_from(["dr", "--no-exposure", "layer3", "run", "case.yaml"]);
    assert!(off.no_exposure);
    assert!(
        exposure_reader(true, &named, |_| true)
            .unwrap_err()
            .contains("--no-exposure")
    );
    assert!(
        exposure_reader(false, &named, |_| false)
            .unwrap_err()
            .contains("not installed")
    );
    let gemini = ReaderModel::new(Provider::Google, "example-model");
    assert!(
        exposure_reader(false, &gemini, |_| true)
            .unwrap_err()
            .contains("no signed-in tool")
    );
}
