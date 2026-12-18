//! A run's literature survey, offline: a seeded paper, a stand-in reader
//! tool and a seeded drug label (`D-084`). A drug a read paper reports
//! improving a model of the disease is a lead until a replication rule is
//! set, and only then a candidate. The reader's accuracy gates nothing.
#![cfg(unix)]

use dr_core::disease_model::{LiteratureEvidence, LiteratureReport, ModelSlot, Replication};
use dr_core::gene::known;
use dr_core::provenance::DbSource;
use dr_layer1::{CaseInput, MolecularConsequence, Zygosity};
use dr_layer3::Layer3Report;
use dr_run::{SurveyReader, SurveySpec, survey::survey_case};
use dr_sources::cache::{Cache, CacheKey};
use dr_sources::ema::EmaLookup;
use dr_sources::free_copy::FreeCopyRoute;
use dr_sources::http::{Fetcher, RetryPolicy};
use dr_sources::openfda;
use dr_sources::pubtator::{self, EntityId};
use dr_sources::reader::{Provider, ReaderModel};
use dr_survey::seed::{self, example};
use std::path::{Path, PathBuf};

const ALLOPURINOL_LABEL: &str =
    include_str!("../../layer3/tests/fixtures/openfda/allopurinol.json");
/// What `fetch_drug_label` caches for a 404.
const NO_LABEL: &str = r#"{"results":[]}"#;

fn case(tissues: &[&str]) -> CaseInput {
    CaseInput {
        case_id: "gene1".into(),
        disease_name: "GENE1 deficiency".into(),
        disease_id: None,
        gene_symbol: "GENE1".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::DeletionNoTranscript,
        zygosity: Zygosity::Heterozygous,
        sex: None,
        target_tissues: tissues.iter().map(|t| t.to_string()).collect(),
        phenotypes_hpo: vec!["HP:0001250".into()],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    }
}

/// A Layer 2 that retrieved no paper for any compound and target.
fn layer2(case: &CaseInput) -> dr_layer2::Layer2Report {
    dr_layer2::Layer2Report {
        case_id: case.case_id.clone(),
        disease_name: case.disease_name.clone(),
        disease_gene: known::cdkl5().unwrap(),
        target_reports: vec![],
        pathway_report: None,
        kg_prior_report: None,
    }
}

fn layer3(case: &CaseInput) -> Layer3Report {
    Layer3Report {
        case: case.clone(),
        disease_gene: known::cdkl5().unwrap(),
        hazard_keywords: vec!["seizure".into()],
        emitted_candidates: vec![],
        withheld_candidates: vec![],
        proposed_screens: vec![],
        layer1_targets: 0,
        targets_examined: 0,
        literature: Default::default(),
        outcomes: Default::default(),
    }
}

fn seed_label(cache: &Cache, compound: &str, label: &str) {
    cache
        .put(
            &CacheKey::today(
                DbSource::OpenFda,
                openfda::urls::label_by_generic_name(compound, 3),
            ),
            label,
        )
        .unwrap();
    let handle = format!(
        "@CHEMICAL_{}",
        openfda::normalize_drug_name(compound).replace(' ', "_")
    );
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::relations(&EntityId::parse(&handle).unwrap(), Some("cause"), None),
            ),
            "[]",
        )
        .unwrap();
}

/// The example paper with a real drug's name in it, HGNC's record, the
/// search that lists the paper, and both compounds' labels.
fn seeded(dir: &Path) -> Fetcher {
    let cache = Cache::new(dir.join("cache"));
    seed::hgnc(&cache, "GENE1", example::HGNC).unwrap();
    let found = vec![
        example::record(
            "101",
            "An example screen in GENE1 neurons",
            Some("PMC1"),
            true,
        ),
        example::record("102", "A GENE1 review with no PMC copy", None, false),
    ];
    seed::search_page(
        &cache,
        &example::topic().query(),
        "*",
        &example::page_body(2, "*", found),
    )
    .unwrap();
    seed::paper(
        &cache,
        "PMC1",
        2,
        example::METADATA,
        &example::XML.replace("Examplamine", "Allopurinol"),
        &[("fig1.png", example::PNG)],
    )
    .unwrap();
    seed_label(&cache, "Allopurinol", ALLOPURINOL_LABEL);
    seed_label(&cache, "Placebol", NO_LABEL);
    Fetcher::with_retry_policy(cache, RetryPolicy::none()).unwrap()
}

/// A tool that gives one answer to every piece; the check keeps a finding
/// only on the piece that bears it out.
fn tool(dir: &Path, effect: &str, tissue: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let answer = serde_json::json!({
        "describes": "An example result.", "compound_column": "", "result_columns": [],
        "findings": [
            {"intervention": "Allopurinol", "intervention_is_a_compound": true,
             "system": "GENE1-deficient neurons", "readout": "network activity",
             "effect": effect, "in_a_disease_model": true, "tissue": tissue, "value": "64%",
             "quote": "Allopurinol restored network activity to 64% of control", "where": ""},
            {"intervention": "Placebol", "intervention_is_a_compound": true,
             "system": "GENE1-deficient neurons", "readout": "recovery",
             "effect": "improved", "in_a_disease_model": true, "tissue": tissue, "value": "3",
             "quote": "Placebol", "where": "row 2"},
            {"intervention": "GENE1", "intervention_is_a_compound": false,
             "system": "GENE1-deficient neurons", "readout": "network activity",
             "effect": "improved", "in_a_disease_model": true, "tissue": tissue, "value": "",
             "quote": "In GENE1-deficient neurons", "where": ""}
        ]
    });
    let result = serde_json::json!({"type":"result","subtype":"success","is_error":false,
        "structured_output": answer})
    .to_string();
    let p = dir.join("claude");
    std::fs::write(
        &p,
        format!("#!/bin/sh\ncat > /dev/null\nprintf '%s\\n' '{result}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn spec() -> SurveySpec {
    let mut s = SurveySpec::new("literature");
    // The scratch cache holds Europe PMC's answer and no other index's.
    s.indexes = vec![dr_survey::Index::EuropePmc];
    s
}

async fn run(
    dir: &Path,
    tissues: &[&str],
    replication: Replication,
    answer: Option<(&str, &str)>,
) -> LiteratureReport {
    let fetcher = seeded(dir);
    let model = ReaderModel::new(Provider::ClaudeCode, "example-model");
    // With no answer the reader's tool is not installed.
    let reader = SurveyReader {
        model: &model,
        tool: answer.map(|(effect, tissue)| tool(dir, effect, tissue)),
    };
    let case = case(tissues);
    let got = survey_case(
        &fetcher,
        &spec(),
        dir,
        replication,
        &case,
        &layer2(&case),
        &layer3(&case),
        &reader,
        &EmaLookup::NotConfigured,
        &FreeCopyRoute::Off,
    )
    .await;
    match got {
        LiteratureEvidence::Ran(r) => *r,
        other => panic!("the survey did not run: {other:?}"),
    }
}

#[tokio::test]
async fn a_paper_the_model_could_not_read_is_reported_and_names_no_drug() {
    let dir = tempfile::tempdir().unwrap();
    let r = run(dir.path(), &["Brain_Cortex"], Replication::NotSet, None).await;
    assert_eq!((r.papers_matching, r.papers_listed), (2, 2));
    assert_eq!((r.papers_fetched, r.papers_read), (1, 0));
    assert!(r.emitted.is_empty() && r.leads.is_empty());
    // Every fetched paper is put to the model; one it could not read is
    // listed with the reason, not passed over.
    assert_eq!(r.not_fully_read.len(), 1);
    assert!(r.not_fully_read[0].pieces > 0);
    assert!(
        r.unread_note()
            .unwrap()
            .starts_with("1 of 1 fetched paper(s) not fully read")
    );
    assert_eq!(r.survey, "gene1");
    // The survey is kept where the Literature screen looks for it.
    assert!(dir.path().join("literature").is_dir());
}

#[tokio::test]
async fn an_approved_drug_a_paper_reports_is_a_lead_until_the_replication_rule_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let r = run(
        dir.path(),
        &["Brain_Cortex"],
        Replication::NotSet,
        Some(("improved", "brain")),
    )
    .await;
    assert_eq!(r.papers_read, 1);
    assert!(r.emitted.is_empty(), "nothing is emitted with no rule set");
    assert_eq!(r.not_compounds, 1, "the gene itself is not a compound");

    let drugs: Vec<_> = r.drug_leads().collect();
    assert_eq!(drugs.len(), 1);
    let allo = drugs[0];
    assert_eq!(allo.compound.name().to_lowercase(), "allopurinol");
    assert!(allo.compound.status().is_emittable());
    assert_eq!(allo.papers(), ["PMID:101"]);
    let blocked: Vec<ModelSlot> = allo.blocked().into_iter().map(|(s, _)| s).collect();
    // No replication rule is set, so the improvement is not established
    // and nothing is emitted; the other slots are filled.
    assert_eq!(blocked, [ModelSlot::MeasuredImprovement]);
    assert!(
        allo.state(ModelSlot::MeasuredImprovement)
            .unwrap()
            .describe()
            .contains("no replication rule")
    );
    assert!(
        allo.state(ModelSlot::SafetyDirection).unwrap().is_filled(),
        "{:?}",
        allo.state(ModelSlot::SafetyDirection)
    );

    // A name with no label is never a drug, whatever the paper says.
    let other: Vec<_> = r.leads.iter().filter(|l| l.not_an_approved_drug).collect();
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].compound.name(), "Placebol");
    // Drugs sort ahead of names that are not drugs.
    assert!(!r.leads[0].not_an_approved_drug);
}

#[tokio::test]
async fn with_a_replication_rule_the_drug_is_emitted_on_this_route_and_no_score_is_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let r = run(
        dir.path(),
        &["Brain_Cortex"],
        Replication::at_least(1).unwrap(),
        Some(("improved", "brain")),
    )
    .await;
    assert_eq!(r.emitted.len(), 1, "{:?}", r.leads);
    let c = &r.emitted[0];
    assert_eq!(c.compound().name().to_lowercase(), "allopurinol");
    assert_eq!(c.papers(), ["PMID:101"]);
    assert!(c.safety().direction_check_passed);
    // Placebol's evidence is the same and it is still not a drug.
    assert_eq!(r.leads.len(), 1);
    assert!(r.leads[0].not_an_approved_drug);

    // Two papers asked for, one found: a lead again.
    let dir = tempfile::tempdir().unwrap();
    let r = run(
        dir.path(),
        &["Brain_Cortex"],
        Replication::at_least(2).unwrap(),
        Some(("improved", "brain")),
    )
    .await;
    assert!(r.emitted.is_empty());
    let lead = r.drug_leads().next().unwrap();
    assert!(
        !lead
            .state(ModelSlot::MeasuredImprovement)
            .unwrap()
            .is_filled()
    );
}

#[tokio::test]
async fn a_result_in_another_tissue_or_a_worsening_is_not_emitted() {
    let rules = || Replication::at_least(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let r = run(
        dir.path(),
        &["Muscle_Skeletal"],
        rules(),
        Some(("improved", "brain")),
    )
    .await;
    assert!(r.emitted.is_empty());
    let lead = r.drug_leads().next().unwrap();
    assert!(!lead.state(ModelSlot::TissueContext).unwrap().is_filled());

    // A case that names no tissue is never credited one.
    let dir = tempfile::tempdir().unwrap();
    let r = run(dir.path(), &[], rules(), Some(("improved", "brain"))).await;
    assert!(r.emitted.is_empty());

    let dir = tempfile::tempdir().unwrap();
    let r = run(
        dir.path(),
        &["Brain_Cortex"],
        rules(),
        Some(("worsened", "brain")),
    )
    .await;
    assert!(r.emitted.is_empty());
    let lead = r.drug_leads().next().unwrap();
    assert!(lead.supporting.is_empty());
    assert!(
        !lead
            .state(ModelSlot::MeasuredImprovement)
            .unwrap()
            .is_filled()
    );
}

/// `D-092`: the papers Layer 2 fetched for a compound and a target join the
/// gene's own list, only their pieces naming the pair are read, and every
/// amount a reading holds is reported with the paper and piece it is from.
#[tokio::test]
async fn papers_for_a_compound_and_target_join_the_list_and_amounts_are_reported() {
    use dr_layer2::literature::{ExtractionFunnel, PairPaperRead};
    use std::os::unix::fs::PermissionsExt;
    const UTROPHIN: &str =
        include_str!("../../layer2/tests/fixtures/utrn/biocjson_22028826_trimmed.json");
    let dir = tempfile::tempdir().unwrap();
    let fetcher = seeded(dir.path());
    let cache = Cache::new(dir.path().join("cache"));
    let export = |pmid: u32| {
        CacheKey::today(
            DbSource::PubTator,
            pubtator::urls::export_biocjson(&[dr_core::Pmid::new(pmid).unwrap()], true),
        )
    };
    // One pair paper PubTator holds the text of, and one it holds nothing of.
    cache.put(&export(22028826), UTROPHIN).unwrap();
    cache.put(&export(303), r#"{"PubTator3":[]}"#).unwrap();

    let pair = |pmid: u32, pmcid: Option<&str>, pieces: &[&str]| PairPaperRead {
        pmid,
        title: format!("Paper {pmid}"),
        doi: None,
        pmcid: pmcid.map(str::to_string),
        compound: "Allopurinol".into(),
        pieces: pieces.iter().map(|p| p.to_string()).collect(),
    };
    let mut funnel = ExtractionFunnel::not_run();
    funnel.papers = vec![
        // Already one of the gene's own papers: one row, not two.
        pair(101, Some("PMC1"), &[dr_survey::fetch::RESULTS_LABEL]),
        pair(22028826, None, &[dr_survey::fetch::RESULTS_LABEL]),
        pair(303, None, &[dr_survey::fetch::ABSTRACT_LABEL]),
        // No piece names the pair: listed, and not fetched for it.
        pair(404, None, &[]),
    ];
    let target = known::cdkl2().unwrap();
    let case = case(&["Brain_Cortex"]);
    let mut l2 = layer2(&case);
    l2.target_reports = vec![dr_layer2::combine_target_engines(
        target.clone(),
        (dr_core::GeneClass::KinaseOrPhosphatase, None),
        dr_core::Direction::Up,
        None,
        vec![],
        funnel,
        dr_layer2::signature::TargetSignatureReport {
            target,
            direction: dr_core::Direction::Up,
            l1000_tier: dr_core::provenance::L1000Tier::Bing,
            l1000_matched_symbol: None,
            l1000_queried: false,
            hits: vec![],
            opposing_measurements: vec![],
            proposed_screen: None,
        },
        Default::default(),
    )];

    // One answer to every piece: an amount for the run's target, quoted from
    // the example paper's results text.
    let answer = serde_json::json!({"type":"result","subtype":"success","is_error":false,
    "structured_output": {
        "describes": "An example result.", "compound_column": "", "result_columns": [],
        "findings": [],
        "amounts": [{
            "agent": "Allopurinol", "agent_is_a_compound": true, "gene": "CDKL2",
            "measured_entity": "CDKL2 mRNA", "measured_entity_is_the_gene_product": true,
            "magnitude": 64, "magnitude_kind": "residual_level", "direction": "increase",
            "measurand": "transcript", "system": "GENE1-deficient neurons", "condition": "",
            "quote": "Allopurinol restored network activity to 64% of control"
        }]
    }})
    .to_string();
    let tool = dir.path().join("claude");
    std::fs::write(
        &tool,
        format!("#!/bin/sh\ncat > /dev/null\nprintf '%s\\n' '{answer}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let model = ReaderModel::new(Provider::ClaudeCode, "example-model");
    let got = survey_case(
        &fetcher,
        &spec(),
        dir.path(),
        Replication::NotSet,
        &case,
        &l2,
        &layer3(&case),
        &SurveyReader {
            model: &model,
            tool: Some(tool),
        },
        &EmaLookup::NotConfigured,
        &FreeCopyRoute::Off,
    )
    .await;
    let LiteratureEvidence::Ran(r) = got else {
        panic!("the literature was not read: {got:?}")
    };

    // Two from the gene's search, three more for the pair.
    assert_eq!((r.papers_listed, r.pair_papers), (5, 3));
    // The gene's paper, and the two pair papers with a piece naming the pair.
    assert_eq!(r.papers_fetched, 3);
    assert!(
        r.not_fully_read
            .iter()
            .any(|p| p.paper == "PMID:303" && p.why.contains("nothing fetched")),
        "{:?}",
        r.not_fully_read
    );
    // The amount is kept where the piece holds its quote, and nowhere else.
    assert!(!r.amounts.is_empty());
    for a in &r.amounts {
        assert_eq!(
            (a.paper.as_str(), a.compound.as_str(), a.gene.as_str()),
            ("PMID:101", "Allopurinol", "CDKL2")
        );
        assert_eq!(
            a.amount,
            "64% of control (a level, not a change) increase, mRNA"
        );
        assert_eq!(a.system, "GENE1-deficient neurons");
    }
    // An amount is not a disease-model finding: that route lists nothing.
    assert!(r.emitted.is_empty() && r.leads.is_empty());

    // The pair paper's page holds a reading of the piece naming the pair only.
    let store = dr_survey::store::SurveyStore::new(dir.path().join("literature"));
    let survey = store.load("gene1").unwrap().unwrap();
    assert_eq!(survey.genes.last().map(String::as_str), Some("CDKL2"));
    let row = survey.row("PMID:22028826").unwrap();
    assert_eq!(row.wanted_for.len(), 1);
    let page = store.load_page("gene1", row).unwrap().unwrap();
    let read: Vec<&str> = page
        .pieces
        .iter()
        .filter(|p| p.reading.is_some())
        .map(|p| p.label.as_str())
        .collect();
    assert_eq!(read, [dr_survey::fetch::RESULTS_LABEL]);
    assert!(page.amounts().next().is_none(), "its text lacks the quote");
}

#[tokio::test]
async fn a_survey_that_cannot_be_made_says_so_and_says_nothing_about_the_papers() {
    let dir = tempfile::tempdir().unwrap();
    let fetcher = seeded(dir.path());
    // The survey folder cannot be created under a file.
    std::fs::write(dir.path().join("literature"), "a file").unwrap();
    let case = case(&["Brain_Cortex"]);
    let got = survey_case(
        &fetcher,
        &spec(),
        dir.path(),
        Replication::NotSet,
        &case,
        &layer2(&case),
        &layer3(&case),
        &SurveyReader {
            model: &ReaderModel::new(Provider::ClaudeCode, "example-model"),
            tool: None,
        },
        &EmaLookup::NotConfigured,
        &FreeCopyRoute::Off,
    )
    .await;
    assert!(matches!(got, LiteratureEvidence::Failed { .. }), "{got:?}");
}

#[test]
fn a_spec_states_its_replication_rule_and_never_assumes_one() {
    let mut s = spec();
    assert_eq!(s.policy().unwrap(), Replication::NotSet);
    s.min_papers = Some(0);
    assert!(s.policy().is_err(), "zero papers is no rule");
    s.min_papers = Some(2);
    assert_eq!(s.policy().unwrap(), Replication::at_least(2).unwrap());
}

#[test]
fn the_equivalent_command_carries_the_survey_and_its_rule() {
    use dr_run::{EvidenceArm, InputSpec};
    let mut spec = InputSpec::new(PathBuf::new(), ".dr-cache", EvidenceArm::AllHeld);
    let plain = spec.equivalent_command(Path::new("c.yaml"), None);
    // A run that read no papers and listed none says so with the one switch.
    assert!(plain.contains("--no-literature"), "{plain}");

    spec.survey = Some(SurveySpec::new(".dr-console/literature"));
    spec.survey.as_mut().unwrap().indexes = vec![dr_survey::Index::EuropePmc];
    let c = spec.equivalent_command(Path::new("c.yaml"), None);
    assert!(
        c.contains(
            "--literature-dir .dr-console/literature --literature-index europe-pmc layer3 run"
        ) && !c.contains("--no-literature"),
        "{c}"
    );

    let s = spec.survey.as_mut().unwrap();
    s.fetch_top = 5;
    s.reader = Some(ReaderModel::new(Provider::ClaudeCode, "example-model"));
    s.min_papers = Some(2);
    let c = spec.equivalent_command(Path::new("c.yaml"), None);
    assert!(
        c.contains(
            "--literature-fetch 5 --reader claude-code:example-model \
             --literature-index europe-pmc --literature-min-papers 2 layer3 run"
        ),
        "{c}"
    );
    // The spec round-trips with its survey, less the machine's tool path.
    spec.survey.as_mut().unwrap().reader_tool = Some("/somewhere/claude".into());
    let back: InputSpec = serde_json::from_str(&serde_json::to_string(&spec).unwrap()).unwrap();
    let survey = back.survey.unwrap();
    assert_eq!((survey.fetch_top, survey.min_papers), (5, Some(2)));
    // A run recorded with a separate read count and a reader bar still
    // loads; neither is read.
    let old = r#"{"dir":"d","limit":10,"fetch_top":3,"read_top":0,"reader":null,"min_papers":null,"trust_score":"s.json","bar":{"min_precision":0.8,"min_proposed":10}}"#;
    let old: SurveySpec = serde_json::from_str(old).unwrap();
    assert_eq!((old.fetch_top, old.reader), (3, None));
    assert_eq!(survey.reader_tool, None);
}
