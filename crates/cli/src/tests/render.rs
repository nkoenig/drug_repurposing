//! Renderer branches the end-to-end tests do not reach, and write-error
//! propagation for the renderers those tests do not already cover.

use super::super::*;
use super::harness::{assert_write_errors_propagate, fixture, repo_path};
use super::{adss1_layer2_report, adss1_layer3_report};
use dr_bench::extract_gold::GoldSet;
use dr_core::evidence::{
    ContextMatch, ExperimentalCondition, LevelUnits, Levels, Measurand, MeasuredEffect,
};
use dr_core::ids::{Accession, Pmid};
use dr_core::{GeneRef, Provenance, RiskTier, SafetyVerdict};
use dr_layer2::extract::ExtractionOutcome;

const FORMATS: [Format; 3] = [Format::Table, Format::Csv, Format::Json];

fn render_to_string(render: impl FnOnce(&mut dyn Write) -> Result<()>) -> String {
    let mut buf = Vec::new();
    render(&mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

fn nabumetone_utrophin_doc() -> dr_sources::bioc::BiocDocument {
    dr_sources::bioc::parse_biocjson(&fixture("pubtator_biocjson_22028826.json"))
        .unwrap()
        .remove(0)
}

/// Gold row 5 as the model read it on 2026-11-06, verified against the
/// article: nabumetone -> utrophin protein, 1.2-fold.
fn row5_outcome() -> ExtractionOutcome {
    let proposal = dr_sources::anthropic::parse_response(&fixture(
        "anthropic_reading_22028826_nabumetone_utrophin_2026-11-06.json",
    ))
    .unwrap();
    dr_layer2::extract::verify(
        &proposal,
        &nabumetone_utrophin_doc(),
        "nabumetone",
        "utrophin",
    )
}

fn gold_set() -> GoldSet {
    GoldSet::from_yaml_file(&repo_path("bench/extract/effect_size_gold.yaml")).unwrap()
}

// ---------------------------------------------------------------------------
// Extraction
// ---------------------------------------------------------------------------

fn probe_funnel(outcomes: Vec<(u32, String, Result<ExtractionOutcome, String>)>) -> ProbeFunnel {
    ProbeFunnel {
        chemical: "nabumetone (MESH:D000077430)".into(),
        gene: "UTRN (NCBIGene:7402)".into(),
        symbols: vec!["UTRN".into(), "DMDL".into()],
        records: 2,
        from_relations: 1,
        with_pmcid: 1,
        full_text_read: 1,
        full_text_unavailable: 0,
        statements_any_pair: 6,
        statements_this_pair: 4,
        by_accession: 1,
        outcomes,
        free: None,
    }
}

#[test]
fn the_probe_prints_a_verified_reading_with_its_quote_and_every_unread_sentence() {
    let verified = row5_outcome();
    assert!(
        matches!(verified, ExtractionOutcome::Verified(_)),
        "the fixture reading verifies against its own article: {verified:?}"
    );
    let f = probe_funnel(vec![
        (22028826, "the 1.2-fold sentence".into(), Ok(verified)),
        (
            22028826,
            "a sentence the model read and refused".into(),
            Ok(ExtractionOutcome::NoEffectSize {
                reason: "rule 2: another agent owns the number".into(),
            }),
        ),
        (
            22028826,
            "x".repeat(200),
            Err("no ANTHROPIC_API_KEY, and no cached reading".into()),
        ),
    ]);

    let table = render_to_string(|w| render_extraction_probe(&f, Format::Table, w));
    assert!(
        table.contains("symbols queried      [\"UTRN\", \"DMDL\"] (D-008)"),
        "{table}"
    );
    assert!(
        table.contains("records linking them 2 (1 in the relation index, 1 only by free text)"),
        "{table}"
    );
    assert!(
        table.contains("4 about this pair (1 on its accession, 3 on an HGNC name)"),
        "{table}"
    );
    assert!(
        table.contains("read by the model    3 -> 1 verified"),
        "{table}"
    );
    assert!(
        table.contains("PMID 22028826  1.2000x Up  measurand Protein"),
        "{table}"
    );
    assert!(
        !table.contains("(cannot fill Slot 2)"),
        "protein fills Slot 2"
    );
    assert!(table.contains("agent    nabumetone"), "{table}");
    assert!(
        table.contains(
            "quote    nabumetone treatment resulted in a 1.2-fold increase in utrophin protein"
        ),
        "{table}"
    );
    assert!(!table.contains("NO VERIFIED EFFECT SIZE"), "{table}");
    assert!(table.contains("NOT VERIFIED  2"), "{table}");
    assert!(
        table.contains("rule 2: another agent owns the number"),
        "{table}"
    );
    // A long sentence is cut at 160 characters.
    assert!(
        table.contains(&format!("      {}\n", "x".repeat(160))),
        "{table}"
    );
    assert!(!table.contains(&"x".repeat(161)), "{table}");

    let json: serde_json::Value = serde_json::from_str(&render_to_string(|w| {
        render_extraction_probe(&f, Format::Json, w)
    }))
    .unwrap();
    assert_eq!(json["funnel"]["verified"], 1);
    assert_eq!(json["readings"][0]["fold_change"], 1.2);
    assert_eq!(json["readings"][0]["measurand"], "Protein");
    assert_eq!(json["readings"][0]["fills_slot2_measurand"], true);
    assert_eq!(json["not_verified"].as_array().unwrap().len(), 2);
    assert_eq!(
        json["not_verified"][1]["why"],
        "no ANTHROPIC_API_KEY, and no cached reading"
    );

    for fmt in [Format::Table, Format::Json] {
        assert_write_errors_propagate(|w| render_extraction_probe(&f, fmt, w));
    }
}

#[test]
fn a_probe_with_no_records_says_the_index_is_empty_not_the_literature() {
    let mut f = probe_funnel(vec![]);
    f.symbols = vec!["UTRN".into()];
    f.records = 0;
    f.from_relations = 0;
    let table = render_to_string(|w| render_extraction_probe(&f, Format::Table, w));
    assert!(!table.contains("symbols queried"), "{table}");
    assert!(table.contains("NO PAPER LINKS THIS PAIR"), "{table}");
    assert!(
        table.trim_end().ends_with("concluding anything (`D-041`)."),
        "nothing follows the empty-index note:\n{table}"
    );
    assert_write_errors_propagate(|w| render_extraction_probe(&f, Format::Table, w));
}

#[test]
fn the_dry_run_report_names_each_unreachable_row_and_its_gold_verdict() {
    let set = gold_set();
    let prepared = vec![
        (5, Ok(())),
        (4, Err("PMID 21188136 is not in the response".to_string())),
        (99, Err("no such row".to_string())),
    ];
    let table = render_to_string(|w| render_extraction_dry_run(&prepared, &set, Format::Table, w));
    assert!(
        table.contains("1 of 3 rows have full text and a locatable quote"),
        "{table}"
    );
    assert!(
        table.contains("row  4  gold wrong   PMID 21188136 is not in the response"),
        "{table}"
    );
    // A row number the gold set does not hold prints `?`, not a verdict.
    assert!(
        table.contains("row 99  gold ?       no such row"),
        "{table}"
    );

    let all_ok = vec![(5, Ok(()))];
    let table = render_to_string(|w| render_extraction_dry_run(&all_ok, &set, Format::Table, w));
    assert!(!table.contains("UNREACHABLE"), "{table}");

    for fmt in [Format::Table, Format::Json] {
        assert_write_errors_propagate(|w| render_extraction_dry_run(&prepared, &set, fmt, w));
    }
}

#[test]
fn a_magnitude_the_hand_read_does_not_carry_is_sent_to_a_human() {
    let set = gold_set();
    // The row-5 reading put against rows it is not about: row 2 is usable at
    // 4.8-fold, so 1.2 disagrees on magnitude; row 4 is wrong, so proposing
    // anything is a false positive.
    let outcomes = vec![
        (5, Ok(row5_outcome())),
        (2, Ok(row5_outcome())),
        (4, Ok(row5_outcome())),
    ];
    let card = dr_bench::extract_gold::score(&set, &outcomes);
    assert_eq!(card.disagreed(), 1);
    assert_eq!(card.false_positives(), 1);

    let table = render_to_string(|w| {
        render_extraction_scorecard(
            &dr_sources::reader::ReaderModel::scored_default(),
            &card,
            &set,
            true,
            Format::Table,
            w,
        )
    });
    assert!(
        table.contains("proposed      3 = 1 agreed + 0 on an alternate reading + 1 disagreed + 1 false positive"),
        "{table}"
    );
    assert!(
        table
            .contains("NEEDS A HUMAN  1 row(s) proposed a magnitude the hand-read does not carry."),
        "{table}"
    );
    assert!(table.contains("row  2  "), "{table}");
    assert!(table.contains("gold note: "), "{table}");
    assert!(table.contains("PER ROW"), "{table}");

    let terse = render_to_string(|w| {
        render_extraction_scorecard(
            &dr_sources::reader::ReaderModel::scored_default(),
            &card,
            &set,
            false,
            Format::Table,
            w,
        )
    });
    assert!(!terse.contains("PER ROW"), "{terse}");
    assert!(terse.contains("NEEDS A HUMAN"), "{terse}");

    let json: serde_json::Value = serde_json::from_str(&render_to_string(|w| {
        render_extraction_scorecard(
            &dr_sources::reader::ReaderModel::scored_default(),
            &card,
            &set,
            false,
            Format::Json,
            w,
        )
    }))
    .unwrap();
    assert_eq!(json["model_route"]["disagreed_on_magnitude"], 1);
    assert_eq!(json["model_route"]["false_positives"], 1);

    for (verbose, fmt) in [(true, Format::Table), (false, Format::Json)] {
        assert_write_errors_propagate(|w| {
            render_extraction_scorecard(
                &dr_sources::reader::ReaderModel::scored_default(),
                &card,
                &set,
                verbose,
                fmt,
                w,
            )
        });
    }
}

#[test]
fn fulltext_rendering_stops_at_the_first_failed_write() {
    let docs = vec![nabumetone_utrophin_doc()];
    for (all_sections, fmt) in [(true, Format::Table), (false, Format::Json)] {
        assert_write_errors_propagate(|w| render_fulltext(&docs, all_sections, fmt, w));
    }
}

#[test]
fn a_search_hit_with_no_genes_and_no_snippet_prints_neither_line() {
    let search = pubtator::SearchResponse {
        results: vec![pubtator::SearchHit {
            pmid: Pmid::new(22028826).unwrap(),
            title: "Drug Discovery for Duchenne Muscular Dystrophy".into(),
            journal: "PLoS One".into(),
            authors: vec![],
            date: None,
            doi: None,
            pmcid: None,
            text_hl: String::new(),
        }],
        count: 1,
        page_size: 10,
        current: 1,
        total_pages: 1,
    };
    let table = render_to_string(|w| render_search(&search, Format::Table, w));
    assert!(table.contains("PMID:22028826  PLoS One (n.d.)"), "{table}");
    assert!(!table.contains("genes:"), "{table}");
    assert!(!table.contains("snippet:"), "{table}");
    let csv = render_to_string(|w| render_search(&search, Format::Csv, w));
    assert!(csv.contains("PMID:22028826,-,PLoS One,-,,"), "{csv}");
}

// ---------------------------------------------------------------------------
// Layer 1 summaries
// ---------------------------------------------------------------------------

#[test]
fn a_composite_reads_as_an_interval_and_a_missing_one_says_why() {
    let measured = dr_layer1::CompositeScore::measured(0.8, 0.70).unwrap();
    let s = composite_summary(&measured);
    assert!(s.starts_with("composite: ["), "{s}");
    assert!(s.contains("over all seven"), "{s}");
    assert!(s.contains("is unmeasured"), "{s}");

    let nothing = composite_summary(&CompositeScore::NothingMeasured);
    assert!(nothing.contains("anywhere in [0.000, 1.000]"), "{nothing}");
    let na = composite_summary(&CompositeScore::NotApplicable);
    assert!(na.contains("a route prior"), "{na}");
}

#[test]
fn a_top_rank_says_whether_it_is_decided_contested_or_absent() {
    let designed = dr_rank::WeightVector::designed();
    assert_eq!(
        top_rank_summary(&TopRank::NoCandidates, &designed),
        "TOP RANK: no candidates."
    );
    let decided = top_rank_summary(
        &TopRank::Decided {
            symbol: "ADSS2".into(),
            margin: 0.125,
        },
        &designed,
    );
    assert!(
        decided.starts_with("TOP RANK: ADSS2, decided."),
        "{decided}"
    );
    assert!(decided.contains("by 0.125"), "{decided}");
    let contested = top_rank_summary(
        &TopRank::Contested {
            symbol: "CDKL2".into(),
            contested_by: vec!["CDKL1".into()],
            decided_against: 24,
        },
        &designed,
    );
    assert!(
        contested.contains(
            "TOP RANK: CDKL2 leads the list and the lead is CONTESTED by 1 of 25: CDKL1."
        ),
        "{contested}"
    );
    assert!(
        contested.contains("Decided against the other 24."),
        "{contested}"
    );

    // Both verdicts name the scale they are a verdict on (`D-072`). The JSON
    // report and the evidence store carried the vector and this line did not,
    // which left the one a person actually reads stating a finding without
    // naming what it is a finding on -- and a `Decided` verdict is a share of
    // the vector exactly as a composite is.
    for line in [&decided, &contested] {
        assert!(
            line.contains("Under weights: designed (hand-set; `D-072`, `OQ-33`)."),
            "{line}"
        );
        assert!(line.contains("D-072"), "{line}");
    }

    // And a fitted vector says so here rather than reading as the designed one.
    let fitted = dr_rank::WeightVector::try_new(
        [0.50, 0.08, 0.08, 0.10, 0.08, 0.08, 0.08],
        dr_rank::WeightBasis::Fitted(Box::new(dr_rank::FitProvenance {
            fitted_on: chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap(),
            labeled_set: "fixture".into(),
            arm: dr_rank::Arm::Blinded,
            train_rankings: 6,
            held_out_rankings: 6,
            train_loss: 0.1,
            held_out_loss: 0.2,
            designed_train_loss: 0.3,
            designed_held_out_loss: 0.4,
            train_pairs: 30,
            held_out_pairs: 28,
            coverage_fitting: 0.0,
        })),
    )
    .unwrap();
    let under_fit = top_rank_summary(
        &TopRank::Decided {
            symbol: "ADSS2".into(),
            margin: 0.125,
        },
        &fitted,
    );
    assert!(
        under_fit.contains("Under weights: fitted 2026-11-17"),
        "{under_fit}"
    );
    assert!(
        under_fit.contains("against designed 0.4000"),
        "a fitted verdict must carry the baseline its fit had to beat: {under_fit}"
    );
}

#[test]
fn elapsed_time_reads_at_a_glance() {
    use std::time::Duration;
    assert_eq!(human_elapsed(Duration::from_millis(3400)), "3.4s");
    assert_eq!(human_elapsed(Duration::from_secs(65)), "1m 05s");
    assert_eq!(human_elapsed(Duration::from_secs(6720)), "1h 52m");
}

// ---------------------------------------------------------------------------
// Layer 2
// ---------------------------------------------------------------------------

fn cdkl2() -> GeneRef {
    GeneRef::new(Accession::ncbi_gene(8999).unwrap(), "CDKL2")
}

fn effect(
    measurand: Measurand,
    condition: ExperimentalCondition,
    levels: Levels,
) -> MeasuredEffect {
    MeasuredEffect::new(
        "Allopurinol",
        cdkl2(),
        // `MeasuredEffect` takes a log2 fold change.
        2.53f64.log2(),
        measurand,
        "NGN2 glutamatergic neurons",
        condition,
        levels,
        Provenance::primary(Pmid::new(22028826).unwrap(), None),
    )
    .unwrap()
}

#[test]
fn every_effect_carries_its_ceiling_condition_and_levels() {
    use dr_core::GeneClass;

    let activity = effect(
        Measurand::Activity,
        ExperimentalCondition::stated("10 uM, 24 h"),
        Levels::NotAvailable,
    );
    assert_eq!(
        ceiling_note(&activity, GeneClass::KinaseOrPhosphatase),
        " [ceiling: functional, kinase_or_phosphatase]".replace(
            "kinase_or_phosphatase",
            &GeneClass::KinaseOrPhosphatase.to_string()
        )
    );
    assert!(
        ceiling_note(&activity, GeneClass::Unclassified).contains("undetermined"),
        "an unresolved class is never guessed"
    );
    let transcript = effect(
        Measurand::Transcript,
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
    );
    assert!(
        ceiling_note(&transcript, GeneClass::KinaseOrPhosphatase).contains("expression_proxy"),
        "a kinase's transcript is a proxy for its function"
    );

    assert_eq!(condition_note(&activity), ", condition: 10 uM, 24 h");
    assert_eq!(condition_note(&transcript), ", condition not stated");
    assert_eq!(levels_note(&transcript), "", "no levels, no line");

    // A zero reference has no ratio to report, and the ratio is omitted
    // rather than printed as infinity.
    let no_reference = effect(
        Measurand::Transcript,
        ExperimentalCondition::Unstated,
        Levels::Known {
            baseline: 2.0,
            reference: 0.0,
            units: LevelUnits::Tpm,
            source: "GTEx v8 median, Brain_Cortex".into(),
            context_match: ContextMatch::Transferred,
        },
    );
    let note = levels_note(&no_reference);
    assert!(note.contains("levels: 2.00 -> 5.06"), "{note}");
    assert!(!note.contains("of reference)"), "{note}");
    let with_reference = effect(
        Measurand::Transcript,
        ExperimentalCondition::Unstated,
        Levels::Known {
            baseline: 2.0,
            reference: 10.0,
            units: LevelUnits::Tpm,
            source: "GTEx v8 median, Brain_Cortex".into(),
            context_match: ContextMatch::Transferred,
        },
    );
    assert!(levels_note(&with_reference).contains("(0.51x of reference)"));
}

/// A target whose extraction route ran, read papers, and was refused; whose
/// one literature effect cannot fill Slot 2; and whose signature engine
/// returned one quantified hit.
fn cdkl2_target_report() -> TargetCompoundReport {
    use dr_layer2::literature::{
        CitedLiteraturePaper, ExtractionFunnel, GeneVocabularyBasis, LiteratureCompoundHit,
    };
    use dr_layer2::signature::{EffectEvidence, SignatureCompoundHit, SignatureSourceKind};

    let mut extraction = ExtractionFunnel::not_run();
    extraction.vocabulary = GeneVocabularyBasis::HgncRecord {
        symbol: "CDKL2".into(),
        names: 4,
    };
    extraction.compounds_considered = 2;
    extraction.papers_read = 3;
    extraction.statements_about_a_pair = 2;
    extraction.sentences_attempted = 2;
    extraction.free_copies.route_on = true;
    extraction.free_copies.papers_without_full_text = 2;
    extraction
        .free_copies
        .by_verdict
        .insert(dr_sources::free_copy::FreeCopyVerdict::Read, 1);
    extraction
        .free_copies
        .by_verdict
        .insert(dr_sources::free_copy::FreeCopyVerdict::NoDoi, 1);
    extraction.free_copies.statements_about_pair = 3;
    extraction
        .refused_by_rule
        .insert("rule 4: measurand".into(), 2);

    let reporter = effect(
        Measurand::PromoterReporter,
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
    );
    let screen = effect(
        Measurand::Transcript,
        ExperimentalCondition::stated("10 uM, 24 h"),
        Levels::NotAvailable,
    );
    let p = Provenance::primary(Pmid::new(22028826).unwrap(), None);
    TargetCompoundReport {
        extraction,
        target: cdkl2(),
        target_class: dr_core::GeneClass::KinaseOrPhosphatase,
        class_source: Some("Kinase".into()),
        direction: Direction::Up,
        slot1_justification: None,
        literature_hits: vec![LiteratureCompoundHit {
            compound: "Allopurinol".into(),
            chemical_entity_id: "@CHEMICAL_Allopurinol".into(),
            target: cdkl2(),
            direction: Direction::Up,
            matched_gene_symbol: "CDKL2".into(),
            relation_type: pubtator::RelationType::PositiveCorrelate,
            papers: vec![CitedLiteraturePaper {
                pmid: Pmid::new(22028826).unwrap(),
                title: "t".into(),
                journal: "j".into(),
                date: None,
                snippet: String::new(),
                mentioned_ncbi_genes: vec![],
                provenance: p,
            }],
            isoform_resolved: true,
            isoform_note: "resolved".into(),
            measured_effect: Some(reporter),
        }],
        signature_report: dr_layer2::signature::TargetSignatureReport {
            target: cdkl2(),
            direction: Direction::Up,
            l1000_tier: dr_core::provenance::L1000Tier::Bing,
            l1000_matched_symbol: Some("CDKL2".into()),
            l1000_queried: true,
            hits: vec![SignatureCompoundHit {
                compound: "Allopurinol".into(),
                source_kind: SignatureSourceKind::SigComLincsL1000,
                cell_line_or_model: "NGN2".into(),
                dose: Some("10 uM".into()),
                timepoint: Some("24 h".into()),
                tissue_matched: true,
                effect: EffectEvidence::Quantified(Box::new(screen.clone())),
                tissue_replication: dr_layer2::replication::TissueReplication::NotApplicable,
                transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
            }],
            opposing_measurements: Vec::new(),
            proposed_screen: None,
        },
        slot2_effects: vec![screen],
        counter_literature: dr_layer2::literature::CounterLiterature::NotSearched,
    }
}

#[test]
fn a_target_report_shows_the_extraction_funnel_and_never_dresses_up_a_reporter_assay() {
    let tr = cdkl2_target_report();
    let table = render_to_string(|w| render_target_compound_report(&tr, Format::Table, w));
    assert!(
        table.contains("[Engine L] extraction funnel: vocabulary"),
        "{table}"
    );
    assert!(table.contains("refused x2: rule 4: measurand"), "{table}");
    assert!(
        table.contains("free copies: 2 paper(s) without PubTator full text -> 1 read, 3 piece(s) naming a pair ["),
        "{table}"
    );
    assert!(
        table.contains(
            "no reading, because 2 piece(s) were read and no amount in them passed the checks"
        ),
        "{table}"
    );
    assert!(
        !table.contains("NOTE: a zero from this funnel is NOT a claim"),
        "every selected sentence was read, so the zero is about the literature:\n{table}"
    );
    assert!(
        table.contains("effect size present but NOT Slot-2 eligible (2.53x"),
        "{table}"
    );
    assert!(!table.contains("SLOT-2 READY"), "{table}");
    assert!(table.contains("[Engine S] Allopurinol"), "{table}");
    assert!(table.contains(", condition: 10 uM, 24 h"), "{table}");
    assert!(table.contains("[ceiling: expression_proxy"), "{table}");

    // A quantified hit fills the effect-size columns; with no L1000 tier on
    // the effect, the tier column says it came from a direct measurement.
    let csv = render_to_string(|w| render_target_compound_report(&tr, Format::Csv, w));
    let engine_s = csv.lines().find(|l| l.contains(",EngineS,")).unwrap();
    assert!(
        engine_s.contains(",Allopurinol,1.339,2.53,,direct_rnaseq,true,"),
        "{engine_s}"
    );

    // With nothing read, the funnel says its zero is not about the papers.
    let mut unread = tr.clone();
    unread.extraction.sentences_attempted = 0;
    unread.extraction.sentences_unread = 2;
    unread.extraction.refused_by_rule.clear();
    unread.signature_report.hits.clear();
    let table = render_to_string(|w| render_target_compound_report(&unread, Format::Table, w));
    assert!(
        table.contains("NOTE: a zero from this funnel is NOT a claim"),
        "{table}"
    );
    assert!(
        table.contains("signed-in tool is not installed or did not answer"),
        "{table}"
    );
    assert!(
        table.contains("[Engine S] No measured perturbation hits returned"),
        "{table}"
    );

    for fmt in FORMATS {
        assert_write_errors_propagate(|w| render_target_compound_report(&tr, fmt, w));
    }
}

#[test]
fn layer2_without_pathways_or_a_kg_prior_prints_only_what_ran() {
    let mut report = adss1_layer2_report();
    report.kg_prior_report = None;
    if let Some(pr) = report.pathway_report.as_mut() {
        pr.pathways.clear();
    }
    let table = render_to_string(|w| render_layer2(&report, Format::Table, w));
    assert!(!table.contains("Reactome pathways"), "{table}");
    assert!(!table.contains("Engine K"), "{table}");
    assert!(table.contains("[Engine P] D-ribose, oral"), "{table}");

    report.pathway_report = None;
    let table = render_to_string(|w| render_layer2(&report, Format::Table, w));
    assert!(!table.contains("Engine P"), "{table}");
    let csv = render_to_string(|w| render_layer2(&report, Format::Csv, w));
    assert!(!csv.contains("EngineP"), "{csv}");
}

// ---------------------------------------------------------------------------
// Layer 3
// ---------------------------------------------------------------------------

#[test]
fn a_safety_verdict_lists_blocking_flags_before_reported_ones() {
    use dr_core::candidate::SafetyFlag;

    let verdict = SafetyVerdict {
        direction_check_passed: false,
        risk: RiskTier::Prohibitive,
        supporting: vec![dr_core::Evidence {
            id: dr_core::EvidenceId::new("s4").unwrap(),
            claim: dr_core::ClaimType::ExpressedIn,
            subject: "Clozapine".into(),
            object: "label".into(),
            provenance: Provenance::primary(Pmid::new(22028826).unwrap(), None),
            confidence: dr_core::Confidence::new(0.5).unwrap(),
            statement: "label read".into(),
        }],
        flags: vec![
            SafetyFlag::discounted(
                "seizure in warnings_and_cautions, treated as the clinical setting",
            ),
            SafetyFlag::hazard("boxed_warning: seizures"),
        ],
    };
    let table = render_to_string(|w| {
        render_safety_verdict(
            "Clozapine",
            "CDKL5",
            "CDKL5 epilepsy",
            &verdict,
            Format::Table,
            w,
        )
    });
    let blocking = table.find("  ! [").expect("the blocking flag is printed");
    let reported = table.find("  - [").expect("the discounted flag is printed");
    assert!(
        blocking < reported,
        "the reason for a failure comes first:\n{table}"
    );
    assert!(table.contains("boxed_warning: seizures"), "{table}");
    assert!(table.contains("  + [PMID:22028826] label read"), "{table}");

    let csv = render_to_string(|w| {
        render_safety_verdict(
            "Clozapine",
            "CDKL5",
            "CDKL5, epilepsy",
            &verdict,
            Format::Csv,
            w,
        )
    });
    let mut lines = csv.lines();
    assert_eq!(
        lines.next(),
        Some("compound,target,disease,direction_check_passed,risk_tier,flags")
    );
    let row = lines.next().unwrap();
    assert!(
        row.starts_with("Clozapine,CDKL5,\"CDKL5, epilepsy\",false,Prohibitive,"),
        "{row}"
    );

    for fmt in FORMATS {
        assert_write_errors_propagate(|w| {
            render_safety_verdict("Clozapine", "CDKL5", "CDKL5 epilepsy", &verdict, fmt, w)
        });
    }
}

#[test]
fn layer3_with_nothing_emitted_says_so_and_omits_empty_details() {
    let mut report = adss1_layer3_report();
    report.emitted_candidates.clear();
    for wc in &mut report.withheld_candidates {
        for ce in &mut wc.counter_evidence.items {
            ce.contrasts_with = None;
        }
    }
    for ps in &mut report.proposed_screens {
        ps.shortlist = dr_core::screen::Shortlist::NotAssembled;
    }
    let table = render_to_string(|w| render_layer3(&report, Format::Table, w));
    assert!(
        table.contains("(No candidates satisfied all 4 slots of the evidence contract)"),
        "{table}"
    );
    assert!(!table.contains("contrasts_with"), "{table}");
    // An unassembled shortlist says so rather than printing an empty list,
    // because the two are different claims (`D-023`).
    assert!(table.contains("Shortlist: not assembled"), "{table}");
    assert!(!table.contains("blocked by:"), "{table}");
    // Oxypurinol did not resolve, so the report says it may not be emitted.
    assert!(table.contains("not a drug we may emit"), "{table}");

    report.proposed_screens.clear();
    let table = render_to_string(|w| render_layer3(&report, Format::Table, w));
    assert!(!table.contains("PROPOSED WET-LAB SCREENS"), "{table}");
}

/// An emitted candidate's safety flags are printed by the same writer as a
/// withheld one's, so a flag that only *reports* something keeps the `-` glyph
/// instead of the `!` the blocking ones get (`D-042`). The loop this replaced
/// marked every flag `!`, and allopurinol emits carrying two `TargetCeiling`
/// flags.
#[test]
fn an_emitted_candidate_marks_a_reported_flag_apart_from_a_blocking_one() {
    let report = adss1_layer3_report();
    let table = render_to_string(|w| render_layer3(&report, Format::Table, w));
    assert!(
        table.contains("- [informational] caution lactic acidosis"),
        "{table}"
    );
    assert!(
        !table.contains("! [informational]"),
        "a reported flag must not wear the blocking glyph:\n{table}"
    );
}

/// A shortlisted drug whose Slot 4 passed is a drug this system has cleared on
/// safety, and the mark saying the screen is the only thing missing reads as a
/// clearance. `D-075` decided the output says what that clearance covers; this
/// asserts it is said exactly when there is something to say it about.
#[test]
fn a_shortlisted_drug_with_a_passing_safety_slot_carries_what_that_slot_asked() {
    let report = adss1_layer3_report();
    let table = render_to_string(|w| render_layer3(&report, Format::Table, w));
    // Sirolimus is blocked by Slots 2 and 3, so its Slot 4 passed.
    assert!(
        table.contains("Sirolimus [UNII:W36ZG6FT64] -- blocked by:"),
        "{table}"
    );
    assert!(
        table.contains("<= this screen is the only thing missing"),
        "{table}"
    );
    assert!(
        table.contains("nothing asked whether the drug's own risk is proportionate"),
        "{table}"
    );
    // And the note points at the withheld record rather than hedging, so the
    // record has to carry it (`D-076`): this fixture's withheld candidate has
    // a passing Slot 4 and a label that names the phenotype, discounted
    // because its own indication accounts for it.
    assert!(
        table.contains("is listed on that drug's withheld record"),
        "{table}"
    );
    assert!(table.contains("      safety: risk Low"), "{table}");
    assert!(
        table.contains("- [clinical setting, discounted] myopathy named in this label's own"),
        "{table}"
    );

    // With Slot 4 among its blockers there is no clearance to qualify, and the
    // note is not printed at a drug the system has not cleared.
    let mut report = adss1_layer3_report();
    for ps in &mut report.proposed_screens {
        if let dr_core::screen::Shortlist::Assembled(a) = &mut ps.shortlist {
            for e in &mut a.entries {
                e.blocked_by.push(dr_core::Slot::SafetyDirection);
                e.unblocked_by_this_screen = false;
            }
        }
    }
    let table = render_to_string(|w| render_layer3(&report, Format::Table, w));
    assert!(
        table.contains("Sirolimus [UNII:W36ZG6FT64] -- blocked by:"),
        "{table}"
    );
    assert!(
        !table.contains("nothing asked whether the drug's own risk is proportionate"),
        "{table}"
    );
}

// ---------------------------------------------------------------------------
// Benchmark
// ---------------------------------------------------------------------------

/// Two entries over the same ADSS1 Layer 3 report, plus one that failed.
/// Synthetic labels, there to put every pair outcome in one report.
fn bench_report() -> BenchmarkReport {
    let provenance = r#"
        provenance:
          kind: database
          source: { other: cli-test-fixture }
          accession: "cli test fixture"
          queried: "2026-10-22T00:00:00Z""#;
    let yaml = format!(
        r#"description: CLI rendering fixture, not a benchmark
entries:
  - entry_id: T-001
    disease: {{ mondo_id: "MONDO:0014877", name: ADSS1 myopathy }}
    causal_gene_symbol: ADSS1
    case: {{ case: runnable, case_path: cases/adss1.yaml }}
    labels:
      - drug_name: Metformin
        basis: {{ basis: matrix_off_label }}{provenance}
      - drug_name: Oxypurinol
        basis: {{ basis: matrix_known_negative }}{provenance}
      - drug_name: Ganaxolone
        basis: {{ basis: matrix_on_label }}{provenance}
  - entry_id: T-002
    disease: {{ mondo_id: "MONDO:0000002", name: Second disorder }}
    causal_gene_symbol: ADSS1
    case: {{ case: runnable, case_path: cases/adss1.yaml }}
    labels:
      - drug_name: Ganaxolone
        basis: {{ basis: matrix_on_label }}{provenance}
  - entry_id: T-003
    disease: {{ mondo_id: "MONDO:0000003", name: Third disorder }}
    causal_gene_symbol: ADSS1
    case: {{ case: runnable, case_path: cases/adss1.yaml }}
    labels: []
    unscorable_reason: test entry with no labels
"#
    );
    let set = LabeledSet::from_yaml_str(&yaml).unwrap();
    let dir = super::harness::Offline::new("bench-render");
    let matrix = dir.write(
        "matrix.csv",
        "mondo_id,drug_name,rank_drug,drugs_scored\n\
         MONDO:0014877,Metformin,857,1748\n\
         MONDO:0014877,Oxypurinol,12,\n",
    );
    let baselines = Baselines::load_for(&set, &dir.root, Some(&matrix)).unwrap();
    let l3 = adss1_layer3_report();
    let runs: std::collections::BTreeMap<String, EntryRun<'_>> = [
        ("T-001".to_string(), EntryRun::Ran(&l3)),
        ("T-002".to_string(), EntryRun::Ran(&l3)),
        (
            "T-003".to_string(),
            EntryRun::Failed {
                error: "loading case: no such file".into(),
            },
        ),
    ]
    .into_iter()
    .collect();
    dr_bench::score_all(&set, &runs, &baselines, 100)
}

#[test]
fn the_bench_report_shows_every_pair_outcome_and_the_differentiating_pair() {
    let report = bench_report();
    let table = render_to_string(|w| render_bench(&report, Format::Table, w));
    assert!(table.contains("ours: EMITTED #1"), "{table}");
    assert!(table.contains("matrix #857/1748"), "{table}");
    // A rank with no stated denominator prints without one.
    assert!(table.contains("matrix #12"), "{table}");
    assert!(table.contains("ours: WITHHELD ["), "{table}");
    assert!(table.contains("ours: NOT SURFACED"), "{table}");
    assert!(
        table.contains("unlabeled emissions (1): Metformin"),
        "{table}"
    );
    // What the run proposed measuring, per entry and over the run (`D-074`).
    // A run that emits nothing and proposes nothing is not the same result as
    // one that emits nothing and names a measurement.
    assert!(
        table.contains(
            "proposed screens: 1 | 1 approved drug(s) waiting, 1 unblocked by one of them"
        ),
        "{table}"
    );
    assert!(
        table.contains(
            "screens         2 proposed | 2 (entry, drug) pair(s) waiting | 2 unblocked by one \
             screen"
        ),
        "{table}"
    );
    // The run total sums per-entry counts that are each distinct by name, so it
    // counts pairs and not drugs. Saying which is the whole of `D-019`.
    assert!(
        table.contains("a drug is counted once per entry it waits in, so these are pairs"),
        "{table}"
    );
    // The unblocked figure counts drugs whose Slot 4 passed, so the scoreboard
    // carries what that passage covers, in the same words the shortlist uses
    // (`D-075`).
    assert!(
        table.contains("nothing asked whether the drug's own risk is proportionate"),
        "{table}"
    );
    assert!(
        table.contains("status: FAILED — loading case: no such file"),
        "{table}"
    );
    assert!(
        table.contains(
            "DIFFERENTIATING PAIRS  1 — emitted by us, buried by every covering baseline"
        ),
        "{table}"
    );
    assert!(
        table.contains("T-001 ADSS1 myopathy -> Metformin (ours #1) vs matrix #857/1748"),
        "{table}"
    );

    let csv = render_to_string(|w| render_bench(&report, Format::Csv, w));
    assert!(
        csv.contains("T-001,ADSS1 myopathy,ADSS1,ran,Metformin,Positive,MatrixOffLabel,EMITTED #1,1,matrix#857/1748,"),
        "{csv}"
    );
    let withheld = csv.lines().find(|l| l.contains(",Oxypurinol,")).unwrap();
    assert!(withheld.contains("matrix#12"), "{withheld}");
    assert!(
        withheld.ends_with("no measured effect"),
        "the rationale is the detail: {withheld}"
    );
    assert!(
        csv.contains("T-003,Third disorder,ADSS1,failed,,,,NO LABELS,,,loading case: no such file"),
        "{csv}"
    );

    for fmt in FORMATS {
        assert_write_errors_propagate(|w| render_bench(&report, fmt, w));
    }
}

#[test]
fn every_abstention_stage_explains_itself() {
    assert!(
        describe_abstention(&AbstentionStage::NoTarget).starts_with("Layer 1 ranked no target")
    );
    assert_eq!(
        describe_abstention(&AbstentionStage::NoCompound {
            targets_examined: 2
        }),
        "2 target(s) believed in, but no engine proposed a single compound"
    );
    let ours = describe_abstention(&AbstentionStage::AllWithheld {
        considered: 3,
        eligible: 1,
        // Three records over two drugs: one compound reached this target
        // through two engines (`D-078`).
        // Three records over two drugs: one compound reached this target
        // through two engines (`D-078`).
        drugs: DrugCounts::Counted {
            considered: 2,
            eligible: 1,
        },
        slots: Box::new(SlotTally::default()),
        eligible_slots: Box::new(SlotTally::default()),
        hazard_keywords_missing: true,
    });
    assert!(
        ours.contains("reflects our keyword table, not the evidence (OQ-6)"),
        "{ours}"
    );
}

#[test]
fn csv_cells_with_separators_or_quotes_are_quoted() {
    assert_eq!(csv_escape("plain"), "plain");
    assert_eq!(csv_escape("a,b"), "\"a,b\"");
    assert_eq!(csv_escape("say \"hi\""), "\"say \"\"hi\"\"\"");
    assert_eq!(csv_escape("two\nlines"), "\"two\nlines\"");
}

#[test]
fn a_target_report_says_what_the_figure_route_did_and_whether_it_could_count() {
    // `D-068`: a verified figure reading that the unmeasured trust refuses
    // must read as refused, not as a missing figure.
    let mut tr = cdkl2_target_report();
    let g = &mut tr.extraction.figures;
    g.route_on = true;
    g.trust = dr_layer2::figure::FigureTrust::Unmeasured.label();
    g.legends_about_pair = 2;
    g.images_read = 1;
    g.attempted = 1;
    g.verified = 1;
    g.images_unavailable
        .insert("the caption names no image file".into(), 1);
    let table = render_to_string(|w| render_target_compound_report(&tr, Format::Table, w));
    assert!(
        table.contains(
            "figures: 2 legend(s) about a pair -> 1 image(s) read, 1 read by the model, 0 unread, 1 verified, 0 admitted to Slot 2"
        ),
        "{table}"
    );
    assert!(table.contains("figure trust: unmeasured"), "{table}");
    assert!(
        table.contains("no image: 1 the caption names no image file"),
        "{table}"
    );

    let mut off = cdkl2_target_report();
    off.extraction.figures = Default::default();
    let table = render_to_string(|w| render_target_compound_report(&off, Format::Table, w));
    assert!(!table.contains("figures:"), "{table}");
}
