//! Commands run end to end through `execute_with`, over a seeded cache.
//!
//! Every PubTator, HGNC and model response used here was captured from the
//! live service (`crates/cli/tests/fixtures/`), except where a test needs an empty
//! or malformed answer and says so. `Offline::run` fails a test that fetches
//! anything live.

use super::super::*;
use super::harness::{Offline, fixture, repo_path};

const NABUMETONE_UTROPHIN_PMID: u32 = 22028826;

fn pmid(n: u32) -> dr_core::Pmid {
    dr_core::Pmid::new(n).unwrap()
}

fn full_text_url(n: u32) -> String {
    pubtator::urls::export_biocjson(&[pmid(n)], true)
}

/// Everything `dr extract probe --chemical nabumetone --gene UTRN` asks for,
/// as PubTator and HGNC answered it. The two free-text searches are trimmed
/// to the records whose full text is seeded: the one paper that carries the
/// known answer, and none.
fn seed_nabumetone_utrn_probe(env: &Offline) {
    env.seed_pubtator(
        pubtator::urls::autocomplete("nabumetone", 10),
        &fixture("pubtator_autocomplete_nabumetone.json"),
    );
    env.seed_pubtator(
        hgnc::urls::fetch_symbol("UTRN"),
        &fixture("hgnc_fetch_symbol_utrn.json"),
    );
    env.seed_pubtator(
        pubtator::urls::search_pair(
            &EntityId::parse("@CHEMICAL_Nabumetone").unwrap(),
            &EntityId::gene("UTRN"),
            None,
            Some(1),
        ),
        &fixture("pubtator_search_pair_nabumetone_utrn.json"),
    );
    env.seed_pubtator(
        pubtator::urls::search("nabumetone UTRN", Some(1)),
        &fixture("pubtator_search_nabumetone_utrn.json"),
    );
    env.seed_pubtator(
        pubtator::urls::search("nabumetone utrophin", Some(1)),
        &fixture("pubtator_search_nabumetone_utrophin.json"),
    );
    env.seed_pubtator(
        full_text_url(NABUMETONE_UTROPHIN_PMID),
        &fixture("pubtator_biocjson_22028826.json"),
    );
}

/// The CDKL2 case and every response Layers 1-3 ask for to run it. Ensembl
/// returns no paralogs, so the case runs to an abstention without a single
/// live request.
fn seed_cdkl2_case(env: &Offline) -> PathBuf {
    env.seed(
        DbSource::Hgnc,
        hgnc::urls::fetch_symbol("CDKL2"),
        r#"{"response":{"numFound":1,"docs":[{"hgnc_id":"HGNC:1782","symbol":"CDKL2","ensembl_gene_id":"ENSG00000138769","entrez_id":"8999"}]}}"#,
    );
    env.seed(
        DbSource::Gtex,
        dr_sources::gtex::urls::reference_gene("ENSG00000138769"),
        r#"{"data":[]}"#,
    );
    env.seed(
        DbSource::OpenTargets,
        dr_sources::opentargets::cache_query_key("ENSG00000138769"),
        r#"{"data":{"target":null}}"#,
    );
    env.seed(
        DbSource::Ensembl,
        dr_sources::ensembl::urls::paralogues_by_id("ENSG00000138769"),
        r#"{"data":[]}"#,
    );
    env.seed_pubtator(
        pubtator::urls::relations(&EntityId::gene("CDKL2"), None, None),
        "[]",
    );
    env.seed(
        DbSource::OpenTargets,
        dr_sources::opentargets::pathway_cache_query_key("ENSG00000138769"),
        r#"{"data":{"target":{"id":"ENSG00000138769","approvedSymbol":"CDKL2","pathways":[],"interactions":{"count":0,"rows":[]},"drugAndClinicalCandidates":{"count":0,"rows":[]}}}}"#,
    );
    // Engine P's second seed is XDH, through which allopurinol is proposed
    // and then checked by Layer 3.
    env.seed(
        DbSource::OpenTargets,
        dr_sources::opentargets::pathway_cache_query_key("ENSG00000158125"),
        r#"{"data":{"target":{"id":"ENSG00000158125","approvedSymbol":"XDH","pathways":[],"interactions":{"count":0,"rows":[]},"drugAndClinicalCandidates":{"count":1,"rows":[{"id":"r1","maxClinicalStage":"APPROVAL","drug":{"id":"CHEMBL1467","name":"ALLOPURINOL","drugType":"Small molecule","maximumClinicalStage":"APPROVAL","mechanismsOfAction":{"rows":[{"actionType":"INHIBITOR","mechanismOfAction":"XDH inhibitor"}]}}}]}}}}"#,
    );
    env.seed(
        DbSource::OpenFda,
        dr_sources::openfda::urls::label_by_generic_name("ALLOPURINOL", 3),
        r#"{"results":[]}"#,
    );
    env.seed_pubtator(
        pubtator::urls::relations(
            &EntityId::chemical_in_pubtator_casing("ALLOPURINOL"),
            Some("cause"),
            None,
        ),
        "[]",
    );
    env.write(
        "cdkl2.yaml",
        "case_id: t\ndisease_name: d\ngene_symbol: CDKL2\nconsequence: hypomorphic_missense\nzygosity: heterozygous\n",
    )
}

// ---------------------------------------------------------------------------
// dr pubtator
// ---------------------------------------------------------------------------

#[tokio::test]
async fn fulltext_prints_each_magnitude_sentence_with_its_grounded_mentions() {
    let env = Offline::new("fulltext");
    env.seed_pubtator(
        full_text_url(NABUMETONE_UTROPHIN_PMID),
        &fixture("pubtator_biocjson_22028826.json"),
    );

    let table = env
        .ok(&["pubtator", "fulltext", "22028826", "--full"])
        .await;
    assert!(
        table.starts_with("PMID:22028826  pmcid PMC3197614"),
        "header names the PMID and PMC id:\n{table}"
    );
    assert!(table.contains("body_text true"), "{table}");
    // The result PMID 22028826 is known for, with the gene grounded.
    assert!(table.contains("1.8-fold increase"), "{table}");
    assert!(table.contains("gene: "), "{table}");
    assert!(table.contains("grounding="), "{table}");
    assert!(
        !table.contains("NOT-A-RESULT"),
        "sections that cannot hold a result stay hidden by default:\n{table}"
    );

    let every = env
        .ok(&[
            "pubtator",
            "fulltext",
            "22028826",
            "--full",
            "--all-sections",
        ])
        .await;
    assert!(every.len() > table.len(), "--all-sections shows more");
    assert!(every.contains("NOT-A-RESULT"), "{every}");

    let json = env
        .ok(&[
            "--format", "json", "pubtator", "fulltext", "22028826", "--full",
        ])
        .await;
    let docs: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(docs[0]["pmid"], 22028826);
}

#[tokio::test]
async fn fulltext_refuses_a_pmid_of_zero_before_fetching() {
    let env = Offline::new("fulltext-zero");
    let err = env.err(&["pubtator", "fulltext", "0"]).await;
    assert!(err.contains("a PMID must be a positive integer"), "{err}");

    // The same through `execute`, which builds its own fetcher: the PMID is
    // refused before that fetcher is asked for anything.
    let cli = Cli::try_parse_from([
        "dr",
        "--cache",
        env.root.to_str().unwrap(),
        "pubtator",
        "fulltext",
        "0",
    ])
    .unwrap();
    let err = execute(cli, &mut Vec::new()).await.unwrap_err();
    assert!(
        format!("{err:#}").contains("a PMID must be a positive integer"),
        "{err:#}"
    );
}

#[tokio::test]
async fn search_takes_a_raw_query_or_an_entity_pair_and_nothing_else() {
    let env = Offline::new("search");
    let url = pubtator::urls::search_pair(
        &EntityId::parse("@CHEMICAL_Nabumetone").unwrap(),
        &EntityId::gene("UTRN"),
        None,
        Some(1),
    );
    env.seed_pubtator(&url, &fixture("pubtator_search_pair_nabumetone_utrn.json"));

    let table = env
        .ok(&[
            "pubtator",
            "search",
            "relations:ANY|@CHEMICAL_Nabumetone|@GENE_UTRN",
            "--page",
            "1",
        ])
        .await;
    assert!(table.starts_with("total hits: 1 (page 1/1)"), "{table}");
    assert!(table.contains("PMID:22028826  PLoS One"), "{table}");
    assert!(
        table.contains("  title:   Drug Discovery for Duchenne"),
        "{table}"
    );

    // The same URL by the other route, as CSV.
    let csv = env
        .ok(&[
            "--format",
            "csv",
            "pubtator",
            "search",
            "--e1",
            "@CHEMICAL_Nabumetone",
            "--e2",
            "@GENE_UTRN",
            "--page",
            "1",
        ])
        .await;
    let mut lines = csv.lines();
    assert_eq!(
        lines.next(),
        Some("pmid,date,journal,doi,genes,title,snippet")
    );
    assert!(lines.next().unwrap().starts_with("PMID:22028826,"), "{csv}");

    let neither = env.err(&["pubtator", "search"]).await;
    assert!(
        neither.contains("provide either a positional <QUERY>"),
        "{neither}"
    );
    let both = env
        .err(&["pubtator", "search", "q", "--e1", "@GENE_UTRN"])
        .await;
    assert!(
        both.contains("provide either a positional <QUERY>"),
        "{both}"
    );
    let bad = env
        .err(&["pubtator", "search", "--e1", "UTRN", "--e2", "@GENE_UTRN"])
        .await;
    assert!(bad.contains("parsing --e1"), "{bad}");
}

#[tokio::test]
async fn entity_reports_a_malformed_response_as_a_parse_error() {
    let env = Offline::new("entity-bad");
    env.seed_pubtator(pubtator::urls::autocomplete("CDKL2", 10), "not json");
    let err = env.err(&["pubtator", "entity", "CDKL2"]).await;
    assert!(err.contains("parsing entities"), "{err}");
}

// ---------------------------------------------------------------------------
// dr extract probe
// ---------------------------------------------------------------------------

#[tokio::test]
async fn probe_dry_run_reports_the_funnel_and_reads_nothing() {
    let env = Offline::new("probe-dry");
    seed_nabumetone_utrn_probe(&env);

    let table = env
        .ok(&[
            "extract",
            "probe",
            "--chemical",
            "nabumetone",
            "--gene",
            "UTRN",
            "--dry-run",
        ])
        .await;
    assert!(
        table.starts_with("LITERATURE PROBE  nabumetone (MESH:D000077430) -> UTRN (NCBIGene:7402)"),
        "{table}"
    );
    // One paper, found by both routes, so it counts once.
    assert!(
        table.contains("records linking them 1 (1 in the relation index, 0 only by free text)"),
        "{table}"
    );
    assert!(
        table.contains("full text reachable  1 with a PMCID, 1 read"),
        "{table}"
    );
    // The body tags mouse utrophin, so every match is on a name HGNC
    // sanctions and none on the human accession (`D-046`).
    assert!(table.contains("0 on its accession"), "{table}");
    assert!(table.contains("NO VERIFIED EFFECT SIZE"), "{table}");
    assert!(table.contains("dry run: not read"), "{table}");
    assert!(table.contains("1.8-fold increase in"), "{table}");
    assert!(
        table.contains("A verified reading is NOT a Slot 2 fill"),
        "{table}"
    );

    let json = env
        .ok(&[
            "--format",
            "json",
            "extract",
            "probe",
            "--chemical",
            "nabumetone",
            "--gene",
            "UTRN",
            "--dry-run",
            "--max-statements",
            "2",
        ])
        .await;
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(doc["funnel"]["records"], 1);
    assert_eq!(doc["funnel"]["full_text_read"], 1);
    assert_eq!(doc["funnel"]["read"], 2, "capped by --max-statements");
    assert_eq!(doc["funnel"]["verified"], 0);
    assert_eq!(doc["symbols_queried"], serde_json::json!(["UTRN"]));
    assert_eq!(doc["not_verified"].as_array().unwrap().len(), 2);
    assert_eq!(doc["not_verified"][0]["why"], "dry run: not read");
}

#[tokio::test]
async fn probe_without_a_credential_reports_sentences_as_unread_not_as_absent() {
    let env = Offline::new("probe-nokey");
    seed_nabumetone_utrn_probe(&env);

    let table = env
        .ok(&[
            "extract",
            "probe",
            "--chemical",
            "nabumetone",
            "--gene",
            "UTRN",
            "--exact-symbol",
            "--max-statements",
            "1",
        ])
        .await;
    assert!(
        table.contains("read by the model    1 -> 0 verified"),
        "{table}"
    );
    assert!(table.contains("NOT VERIFIED  1"), "{table}");
    assert!(
        table.contains("ANTHROPIC_API_KEY"),
        "the reason names the missing credential:\n{table}"
    );
}

#[tokio::test]
async fn probe_says_which_identity_failed_to_resolve() {
    let env = Offline::new("probe-unresolved");
    seed_nabumetone_utrn_probe(&env);
    // Asked for a gene name, autocomplete returns only a gene.
    env.seed_pubtator(
        pubtator::urls::autocomplete("UTRN", 10),
        r#"[{"_id":"@GENE_UTRN","biotype":"gene","db_id":"7402","db":"ncbi_gene","name":"UTRN"}]"#,
    );
    let err = env
        .err(&["extract", "probe", "--chemical", "UTRN", "--gene", "UTRN"])
        .await;
    assert!(
        err.contains("PubTator has no chemical entity for \"UTRN\""),
        "{err}"
    );

    env.seed_pubtator(
        hgnc::urls::fetch_symbol("NOTAGENE"),
        r#"{"responseHeader":{"status":0,"QTime":0},"response":{"numFound":0,"start":0,"numFoundExact":true,"docs":[]}}"#,
    );
    let err = env
        .err(&[
            "extract",
            "probe",
            "--chemical",
            "nabumetone",
            "--gene",
            "NOTAGENE",
        ])
        .await;
    assert!(err.contains("HGNC has no record for \"NOTAGENE\""), "{err}");
}

// ---------------------------------------------------------------------------
// dr extract score
// ---------------------------------------------------------------------------

fn gold() -> String {
    repo_path("bench/extract/effect_size_gold.yaml")
        .to_str()
        .unwrap()
        .to_string()
}

/// The 2026-11-06 reading of gold row 5 (nabumetone -> utrophin protein,
/// 1.2-fold), placed where `--as-of 2026-11-06` looks for it. The file name is
/// the digest of the request body, so a change to the prompt, schema or model
/// moves it and this reading stops matching -- which the scorer then reports
/// as "not attempted", never as a paid call, because no credential is given.
/// A reading of gold row 5's piece, as the signed-in tool gave it on
/// 2026-11-06: one amount, quoted from the piece.
async fn seed_row5_reading(env: &Offline) {
    let set =
        dr_bench::extract_gold::GoldSet::from_yaml_file(std::path::Path::new(&gold())).unwrap();
    let row = set.rows.iter().find(|r| r.n == 5).unwrap();
    let (doc, _) = dr_bench::extract_gold::prepare_row(&env.fetcher, row)
        .await
        .unwrap();
    let q = dr_bench::extract_gold::row_question(&doc, row).unwrap();
    let answer = serde_json::json!({
        "describes": "Nabumetone and utrophin in muscle cells.",
        "compound_column": "", "result_columns": [], "findings": [],
        "amounts": [{
            "agent": row.chemical.text, "agent_is_a_compound": true, "gene": row.gene.text,
            "measured_entity": "utrophin", "measured_entity_is_the_gene_product": true,
            "magnitude": 1.2, "magnitude_kind": "fold", "direction": "increase",
            "measurand": "protein", "system": "C2C12 cells", "condition": "4 days",
            "quote": row.quote
        }]
    });
    let reader = dr_sources::reader::ReaderModel::scored_default()
        .as_signed_in_tool()
        .unwrap();
    dr_survey::seed::reading_on(
        &env.fetcher,
        &reader,
        &q.topic,
        &q.genes,
        &q.page,
        q.index,
        &answer,
        "2026-11-06".parse().unwrap(),
    )
    .unwrap();
}

#[tokio::test]
async fn score_dry_run_separates_reachable_rows_from_retrieval_failures() {
    let env = Offline::new("score-dry");
    let gold = gold();
    env.seed_pubtator(
        full_text_url(NABUMETONE_UTROPHIN_PMID),
        &fixture("pubtator_biocjson_22028826.json"),
    );
    // Row 4's request answered with a different article, and row 1's with a
    // body that is not BioC JSON: two different retrieval failures.
    env.seed_pubtator(
        full_text_url(21188136),
        &fixture("pubtator_biocjson_22028826.json"),
    );
    env.seed_pubtator(full_text_url(8972391), "not json");

    let table = env
        .ok(&[
            "extract",
            "score",
            "--gold",
            &gold,
            "--rows",
            "1,4,5",
            "--dry-run",
        ])
        .await;
    assert!(
        table.contains("1 of 3 rows have full text and a locatable quote"),
        "{table}"
    );
    assert!(
        table.contains("1 of those carry a `usable` label"),
        "{table}"
    );
    assert!(table.contains("UNREACHABLE"), "{table}");
    assert!(
        table.contains("row  4  gold wrong   PMID 21188136 is not in the response"),
        "{table}"
    );
    assert!(
        table.contains("row  1  gold wrong   parsing full text for PMID 8972391"),
        "{table}"
    );

    let json = env
        .ok(&[
            "--format",
            "json",
            "extract",
            "score",
            "--gold",
            &gold,
            "--rows",
            "1,4,5",
            "--dry-run",
        ])
        .await;
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(doc["rows"], 3);
    assert_eq!(doc["reachable"], 1);
    assert_eq!(doc["reachable_usable"], 1);
    assert_eq!(doc["unreachable"].as_array().unwrap().len(), 2);
}

/// `D-093`: the model on this computer is a reader like any other. With no
/// engine to run, a row with no cached reading is not attempted, and nothing
/// is downloaded or started.
#[tokio::test]
async fn score_with_the_local_model_and_no_engine_attempts_nothing() {
    let env = Offline::new("score-local");
    let gold = gold();
    env.seed_pubtator(
        full_text_url(NABUMETONE_UTROPHIN_PMID),
        &fixture("pubtator_biocjson_22028826.json"),
    );
    let table = env
        .ok(&[
            "--reader",
            "local:qwen3.8-27b",
            "extract",
            "score",
            "--gold",
            &gold,
            "--rows",
            "5",
            "--verbose",
        ])
        .await;
    assert!(
        table.contains("model route     0 attempted | 40 not attempted"),
        "{table}"
    );
    assert!(
        table.contains("row  5  gold usable  not attempted"),
        "{table}"
    );
}

/// `D-094`: a score for the local model is for the llama.cpp build the
/// program downloads. Through another build named with `--reader-tool` no
/// score is written and none is accepted.
#[tokio::test]
async fn a_score_for_the_local_model_is_never_another_engines() {
    let env = Offline::new("score-local-named");
    let gold = gold();
    env.seed_pubtator(
        full_text_url(NABUMETONE_UTROPHIN_PMID),
        &fixture("pubtator_biocjson_22028826.json"),
    );
    let engine = env.write("llama-server", "");
    let engine = engine.to_str().unwrap();
    let trust_path = env.write("trust.json", "{}");
    let trust = trust_path.to_str().unwrap();
    let local = ["--reader", "local:qwen3.8-27b", "--reader-tool", engine];

    let mut args = local.to_vec();
    args.extend(["extract", "score", "--gold", &gold]);
    args.extend(["--write-trust", trust]);
    let err = env.err(&args).await;
    assert!(err.contains("no trust score would be written"), "{err}");
    assert!(
        err.contains("the llama.cpp build the program downloads"),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(&trust_path).unwrap(), "{}");

    let mut args = local.to_vec();
    args.extend(["--reader-trust", trust, "extract", "score", "--dry-run"]);
    let err = env.err(&args).await;
    assert!(
        err.contains("--reader-trust cannot be used with --reader-tool"),
        "{err}"
    );

    // The program's own engine is not "another build", and neither is a
    // tool named for a reader that is not the local model.
    let own = dr_sources::local_model::engine_path().unwrap();
    let own = own.to_str().unwrap();
    for (argv, named) in [
        (
            vec!["dr", "--reader-tool", own, "layer3", "run", "c"],
            false,
        ),
        (
            vec!["dr", "--reader-tool", engine, "layer3", "run", "c"],
            true,
        ),
        (vec!["dr", "layer3", "run", "c"], false),
        (
            vec![
                "dr",
                "--reader",
                "codex:m",
                "--reader-tool",
                engine,
                "layer3",
                "run",
                "c",
            ],
            false,
        ),
    ] {
        let cli = Cli::parse_from(&argv);
        // The shipped score is dropped for a named engine, once, and said.
        //
        // `shipped_through` and not `shipped`: the latter hashes the engine
        // on this computer, so the assertion below held only on a machine
        // that had downloaded it and failed on every clean checkout. That is
        // what the second argument exists for.
        let reader = dr_sources::reader::ReaderModel::default_reader();
        let mut trust = dr_layer2::extract::ReadingTrust::shipped_through(&reader, true);
        assert!(trust.admits());
        let note = unscored_through(Path::new(engine), &reader, &mut trust).unwrap();
        assert!(note.contains("another build"), "{note}");
        assert_eq!(trust, dr_layer2::extract::ReadingTrust::Unmeasured);
        assert_eq!(
            unscored_through(Path::new(engine), &reader, &mut trust),
            None
        );
        assert_eq!(
            engine_named_by_the_person(&cli).is_some(),
            named,
            "{argv:?}"
        );
    }
}

#[tokio::test]
async fn score_rescoring_a_dated_run_needs_no_credential() {
    let env = Offline::new("score-asof");
    let gold = gold();
    env.seed_pubtator(
        full_text_url(NABUMETONE_UTROPHIN_PMID),
        &fixture("pubtator_biocjson_22028826.json"),
    );
    seed_row5_reading(&env).await;

    let table = env
        .ok(&[
            "extract",
            "score",
            "--gold",
            &gold,
            "--rows",
            "5",
            "--as-of",
            "2026-11-06",
            "--verbose",
        ])
        .await;
    assert!(
        table.contains("model route     1 attempted | 39 not attempted"),
        "the cached reading was found:\n{table}"
    );
    assert!(
        table.contains(
            "proposed      1 = 1 agreed + 0 on an alternate reading + 0 disagreed + 0 false positive"
        ),
        "{table}"
    );
    assert!(
        table.contains("precision     100.0% against this row"),
        "{table}"
    );
    assert!(table.contains("measurand     100.0% right"), "{table}");
    assert!(table.contains("PER ROW"), "{table}");
    assert!(
        table.contains("row  5  gold usable  agreed, measurand right"),
        "{table}"
    );
    // The gold set's own baseline is printed beside the route.
    assert!(
        table.contains("gold set        40 rows, 18 usable (22 wrong)"),
        "{table}"
    );

    let json = env
        .ok(&[
            "--format",
            "json",
            "extract",
            "score",
            "--gold",
            &gold,
            "--rows",
            "5",
            "--as-of",
            "2026-11-06",
        ])
        .await;
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(doc["model_route"]["attempted"], 1);
    assert_eq!(doc["model_route"]["agreed"], 1);
    assert_eq!(doc["model_route"]["false_positives"], 0);
    assert_eq!(doc["baseline"]["rows"], 40);
    let row5 = doc["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["row"] == 5)
        .unwrap();
    assert_eq!(row5["gold_verdict"], "usable");
    assert_eq!(row5["proposed"], true);
}

#[tokio::test]
async fn score_without_a_reading_or_a_credential_reports_not_attempted() {
    let env = Offline::new("score-nokey");
    let gold = gold();
    env.seed_pubtator(
        full_text_url(NABUMETONE_UTROPHIN_PMID),
        &fixture("pubtator_biocjson_22028826.json"),
    );

    let table = env
        .ok(&["extract", "score", "--gold", &gold, "--rows", "5"])
        .await;
    assert!(
        table.contains("model route     0 attempted | 40 not attempted"),
        "{table}"
    );
    assert!(
        table.contains("precision     n/a — nothing proposed"),
        "{table}"
    );
    assert!(table.contains("recall        n/a"), "{table}");
    assert!(
        table.contains("measurand     n/a — no agreed row carries one"),
        "{table}"
    );

    let err = env
        .err(&["extract", "score", "--gold", "/nonexistent/gold.yaml"])
        .await;
    assert!(err.contains("loading the gold set"), "{err}");
}

// ---------------------------------------------------------------------------
// dr bench run
// ---------------------------------------------------------------------------

/// A labeled set with one runnable entry, one whose case file is missing, and
/// one with no curated variant. Synthetic: it exists to drive the CLI, and its
/// labels are not findings.
fn write_labeled_set(env: &Offline, case: &Path) -> PathBuf {
    let missing = env.path("missing-case.yaml");
    env.write(
        "labeled_set.yaml",
        &format!(
            r#"description: CLI test fixture, not a benchmark
entries:
  - entry_id: T-001
    disease: {{ mondo_id: "MONDO:0000001", name: Test disorder one }}
    causal_gene_symbol: CDKL2
    case: {{ case: runnable, case_path: "{case}" }}
    labels: []
    unscorable_reason: test entry with no labels
  - entry_id: T-002
    disease: {{ mondo_id: "MONDO:0000002", name: Test disorder two }}
    causal_gene_symbol: CDKL2
    case: {{ case: runnable, case_path: "{missing}" }}
    labels: []
    unscorable_reason: test entry with no labels
  - entry_id: T-003
    disease: {{ mondo_id: "MONDO:0000003", name: Test disorder three }}
    causal_gene_symbol: CDKL5
    case: {{ case: unavailable, reason: "no curated variant for this test entry" }}
    labels:
      - drug_name: Allopurinol
        basis: {{ basis: uncontrolled_open_label_cohort }}
        provenance:
          kind: database
          source: {{ other: cli-test-fixture }}
          accession: "cli test fixture"
          queried: "2026-10-22T00:00:00Z"
"#,
            case = case.display(),
            missing = missing.display(),
        ),
    )
}

#[tokio::test]
async fn bench_without_live_reports_entries_as_not_attempted() {
    let env = Offline::new("bench-static");
    let case = seed_cdkl2_case(&env);
    let set = write_labeled_set(&env, &case);
    let matrix = env.write(
        "matrix.csv",
        "mondo_id,drug_name,rank_drug,drugs_scored\nMONDO:0000003,Allopurinol,56,1748\n",
    );

    let table = env
        .ok(&[
            "bench",
            "run",
            "--labeled-set",
            set.to_str().unwrap(),
            "--matrix-baseline",
            matrix.to_str().unwrap(),
        ])
        .await;
    assert!(
        table.contains("T-001  Test disorder one [CDKL2]"),
        "{table}"
    );
    assert!(table.contains("status: NOT ATTEMPTED"), "{table}");
    assert!(
        table.contains("matrix"),
        "the loaded arm is named:\n{table}"
    );
    assert!(table.contains("#56/1748"), "{table}");
    assert!(table.contains("entries         3 total"), "{table}");

    let csv = env
        .ok(&[
            "--format",
            "csv",
            "bench",
            "run",
            "--labeled-set",
            set.to_str().unwrap(),
        ])
        .await;
    assert!(
        csv.starts_with(
            "entry_id,disease,gene,entry_status,drug,verdict,basis,outcome,our_rank,baseline_arms,detail\n"
        ),
        "{csv}"
    );
    // An entry with no labels still gets a row.
    assert!(
        csv.contains("T-001,Test disorder one,CDKL2,not_attempted,,,,NO LABELS"),
        "{csv}"
    );
    assert!(
        csv.contains("T-003,Test disorder three,CDKL5,not_attempted,Allopurinol"),
        "{csv}"
    );

    let err = env
        .err(&["bench", "run", "--labeled-set", "/nonexistent/set.yaml"])
        .await;
    assert!(err.contains("loading labeled set"), "{err}");
    let err = env
        .err(&[
            "bench",
            "run",
            "--labeled-set",
            set.to_str().unwrap(),
            "--matrix-baseline",
            "/nonexistent/matrix.csv",
        ])
        .await;
    assert!(err.contains("loading baseline arms"), "{err}");
}

#[tokio::test]
async fn bench_live_runs_each_runnable_entry_and_reports_a_failed_one_as_failed() {
    let env = Offline::new("bench-live");
    let case = seed_cdkl2_case(&env);
    let set = write_labeled_set(&env, &case);

    let table = env
        .ok(&[
            "bench",
            "run",
            "--labeled-set",
            set.to_str().unwrap(),
            "--live",
            "--sigcom-limit",
            "0",
        ])
        .await;
    assert!(
        table.contains("T-001  Test disorder one [CDKL2]\n    status: ran"),
        "{table}"
    );
    assert!(
        table.contains("T-002  Test disorder two [CDKL2]\n    status: FAILED — loading case"),
        "a missing case file is a failed entry, not an abstention:\n{table}"
    );
    assert!(table.contains("1 failed"), "{table}");

    let csv = env
        .ok(&[
            "--format",
            "csv",
            "bench",
            "run",
            "--labeled-set",
            set.to_str().unwrap(),
            "--live",
            "--sigcom-limit",
            "0",
        ])
        .await;
    assert!(
        csv.contains("T-002,Test disorder two,CDKL2,failed,,,,NO LABELS,,,"),
        "{csv}"
    );
    assert!(
        csv.contains("T-001,Test disorder one,CDKL2,ran:abstained:"),
        "{csv}"
    );
}

// ---------------------------------------------------------------------------
// Layer commands and global inputs
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_case_command_names_the_case_file_it_could_not_load() {
    let env = Offline::new("missing-case");
    for cmd in ["layer1", "layer2", "layer3"] {
        let err = env.err(&[cmd, "run", "/nonexistent/case.yaml"]).await;
        assert!(
            err.contains("loading case /nonexistent/case.yaml"),
            "{cmd}: {err}"
        );
    }
}

#[tokio::test]
async fn global_inputs_load_from_their_files_and_fail_loudly_on_a_bad_path() {
    let env = Offline::new("globals");
    env.seed_pubtator(
        pubtator::urls::autocomplete("CDKL2", 10),
        r#"[{"_id":"@GENE_CDKL2","biotype":"gene","db_id":"8999","db":"ncbi_gene","name":"CDKL2"}]"#,
    );
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let ema = fixtures.join("ema_fixture.xlsx");
    let flister = fixtures.join("flister2024_h1299_excerpt.tsv");
    // Dede 2020 is picked by any extension other than `.tsv`.
    let dede = env.write("dede2020.txt", &fixture("dede2020_zdlfc_excerpt.tsv"));

    for redundancy in [&flister, &dede] {
        let out = env
            .ok(&[
                "--ema",
                ema.to_str().unwrap(),
                "--redundancy",
                redundancy.to_str().unwrap(),
                "--literature",
                "pubtator",
                "entity",
                "CDKL2",
            ])
            .await;
        assert!(out.contains("@GENE_CDKL2"), "{out}");
    }

    let err = env
        .err(&[
            "--redundancy",
            "/nonexistent/gi.tsv",
            "pubtator",
            "entity",
            "CDKL2",
        ])
        .await;
    assert!(err.contains("loading the paralog screen"), "{err}");
    let err = env
        .err(&[
            "--ema",
            "/nonexistent/ema.xlsx",
            "pubtator",
            "entity",
            "CDKL2",
        ])
        .await;
    assert!(err.contains("loading the non-US approvals"), "{err}");
}

#[test]
fn a_new_run_stages_structures_in_scratch_and_an_old_record_keeps_its_own_choice() {
    let env = Offline::new("structures");
    let mut spec = dr_run::InputSpec::new(std::path::PathBuf::new(), env.path("cache"));
    let scratch = {
        let r = dr_run::Resolved::load(&spec).unwrap();
        let dir = r.structures.clone().expect("a new run compares structures");
        assert!(dir.is_dir());
        dir
    };
    assert!(
        !scratch.exists(),
        "the scratch folder goes when the run ends"
    );
    // A run recorded before `D-091` that compared none still compares none.
    spec.structure_comparison = false;
    assert_eq!(dr_run::Resolved::load(&spec).unwrap().structures, None);
    // One that named a folder still uses it.
    let dir = env.path("structures/nested");
    spec.structures = Some(dir.clone());
    assert_eq!(
        dr_run::Resolved::load(&spec).unwrap().structures,
        Some(dir.clone())
    );
    assert!(dir.is_dir());
}

#[tokio::test]
async fn a_gene_resolves_through_its_previous_symbol_when_the_current_one_misses() {
    let env = Offline::new("resolve-gene");
    let none = r#"{"responseHeader":{"status":0,"QTime":0},"response":{"numFound":0,"start":0,"numFoundExact":true,"docs":[]}}"#;
    env.seed(DbSource::Hgnc, hgnc::urls::fetch_symbol("DMDL"), none);
    env.seed(
        DbSource::Hgnc,
        hgnc::urls::fetch_prev_symbol("DMDL"),
        &fixture("hgnc_fetch_symbol_utrn.json"),
    );
    let g = resolve_gene_for_cli(&env.fetcher, "DMDL").await.unwrap();
    assert_eq!(g.symbol(), "UTRN");

    env.seed(DbSource::Hgnc, hgnc::urls::fetch_symbol("NOTAGENE"), none);
    env.seed(
        DbSource::Hgnc,
        hgnc::urls::fetch_prev_symbol("NOTAGENE"),
        none,
    );
    let err = resolve_gene_for_cli(&env.fetcher, "NOTAGENE")
        .await
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("could not resolve gene symbol \"NOTAGENE\" in HGNC"),
        "{err}"
    );
    env.assert_offline();
}

#[tokio::test]
async fn probe_skips_records_it_cannot_read_and_counts_only_the_ones_it_did() {
    let env = Offline::new("probe-skips");
    // A MeSH id already carrying its prefix is used as given.
    env.seed_pubtator(
        pubtator::urls::autocomplete("metformin", 10),
        r#"[{"_id":"@CHEMICAL_Metformin","biotype":"chemical","db_id":"MESH:D008687","db":"ncbi_mesh","name":"Metformin"}]"#,
    );
    // An HGNC record with no approved name: the free-text route then has
    // only the symbol to search on.
    env.seed_pubtator(
        hgnc::urls::fetch_symbol("ADSS2"),
        r#"{"response":{"numFound":1,"docs":[{"hgnc_id":"HGNC:292","symbol":"ADSS2","entrez_id":"159","prev_symbol":["ADSS"]}]}}"#,
    );
    let chem = EntityId::parse("@CHEMICAL_Metformin").unwrap();
    let empty = r#"{"results":[],"count":0,"page_size":10,"current":1,"total_pages":0}"#;
    // Three records the relation index returns under the current symbol: one
    // with no PMC copy, one whose full text is not BioC JSON, and one whose
    // full text is another article.
    env.seed_pubtator(
        pubtator::urls::search_pair(&chem, &EntityId::gene("ADSS2"), None, Some(1)),
        r#"{"results":[{"pmid":36058289,"title":"a"},{"pmid":40638403,"pmcid":"PMC1","title":"b"},{"pmid":11111111,"pmcid":"PMC2","title":"c"}],"count":3,"page_size":10,"current":1,"total_pages":1}"#,
    );
    env.seed_pubtator(
        pubtator::urls::search_pair(&chem, &EntityId::gene("ADSS2"), None, Some(2)),
        empty,
    );
    env.seed_pubtator(
        pubtator::urls::search_pair(&chem, &EntityId::gene("ADSS"), None, Some(1)),
        empty,
    );
    env.seed_pubtator(pubtator::urls::search("metformin ADSS2", Some(1)), empty);
    env.seed_pubtator(full_text_url(40638403), "not json");
    env.seed_pubtator(
        full_text_url(11111111),
        &fixture("pubtator_biocjson_22028826.json"),
    );

    let table = env
        .ok(&[
            "extract",
            "probe",
            "--chemical",
            "metformin",
            "--gene",
            "ADSS2",
            "--pages",
            "2",
            "--dry-run",
        ])
        .await;
    assert!(
        table.contains("LITERATURE PROBE  metformin (MESH:D008687) -> ADSS2 (NCBIGene:159)"),
        "{table}"
    );
    assert!(
        table.contains("symbols queried      [\"ADSS2\", \"ADSS\"] (D-008)"),
        "{table}"
    );
    assert!(
        table.contains("records linking them 3 (3 in the relation index, 0 only by free text)"),
        "{table}"
    );
    assert!(
        table.contains("full text reachable  2 with a PMCID, 0 read"),
        "neither unreadable article counts as read:\n{table}"
    );
    assert!(table.contains("NO VERIFIED EFFECT SIZE"), "{table}");
}

#[tokio::test]
async fn score_dry_run_reports_a_quote_missing_from_the_retrieved_article() {
    let env = Offline::new("score-quote");
    // Row 4's PMID, answered with an article that carries that PMID and not
    // that quote.
    env.seed_pubtator(
        full_text_url(21188136),
        &fixture("pubtator_biocjson_22028826.json")
            .replace("\"pmid\": 22028826", "\"pmid\": 21188136"),
    );
    let table = env
        .ok(&[
            "extract",
            "score",
            "--gold",
            &gold(),
            "--rows",
            "4",
            "--dry-run",
        ])
        .await;
    assert!(
        table.contains("the gold quote for row 4 is not in the retrieved full text"),
        "{table}"
    );
}

#[tokio::test]
async fn a_direction_check_on_a_disease_with_no_hazard_family_is_not_cleared() {
    let env = Offline::new("direction-no-keywords");
    env.seed(
        DbSource::OpenFda,
        dr_sources::openfda::urls::label_by_generic_name("ALLOPURINOL", 3),
        r#"{"results":[]}"#,
    );
    env.seed_pubtator(
        pubtator::urls::relations(
            &EntityId::chemical_in_pubtator_casing("ALLOPURINOL"),
            Some("cause"),
            None,
        ),
        "[]",
    );
    let table = env
        .ok(&["layer3", "direction", "ALLOPURINOL", "--disease", "gout"])
        .await;
    assert!(
        table.contains("=== Layer 3 Direction & Safety Check: ALLOPURINOL -> TARGET (gout) ==="),
        "{table}"
    );
    assert!(
        table.contains("Direction check passed: false"),
        "no keyword derives from `gout`, so the check fails closed:\n{table}"
    );
}

/// The probe's third route. PMID 22028826 stands in for a paper outside PMC:
/// PubTator's full-text key is seeded with its real abstract-only export, so
/// the paper has no body and goes to `--free-copies`. Europe PMC's record and
/// JATS text, Unpaywall's record and `pdftotext`'s output for the PDF it
/// lists are all seeded as captured, so the route reads a copy offline
/// whether or not `DR_UNPAYWALL_EMAIL` is set where the test runs.
#[tokio::test]
async fn probe_reads_a_free_copy_of_a_paper_pubtator_has_no_body_for() {
    let env = Offline::new("probe-free");
    seed_nabumetone_utrn_probe(&env);
    env.seed_pubtator(
        full_text_url(NABUMETONE_UTROPHIN_PMID),
        &fixture("pubtator_biocjson_abstract_22028826.json"),
    );
    let europepmc = DbSource::Other("europepmc".into());
    env.seed(
        europepmc.clone(),
        dr_sources::europepmc::urls::core_record(NABUMETONE_UTROPHIN_PMID),
        &fixture("europepmc_core_22028826.json"),
    );
    env.seed(
        europepmc,
        dr_sources::europepmc::urls::full_text_xml("PMC3197614"),
        &fixture("europepmc_fulltext_PMC3197614.xml"),
    );
    env.cache()
        .put(
            &dr_sources::unpaywall::cache_key("10.1371/journal.pone.0026169"),
            &fixture("unpaywall_journal.pone.0026169.json"),
        )
        .unwrap();
    env.seed(
        dr_sources::free_copy::text_source(),
        "https://journals.plos.org/plosone/article/file?id=10.1371/journal.pone.0026169&type=printable",
        &fixture("pdftotext_22028826.txt"),
    );

    let args = [
        "--literature",
        "extract",
        "probe",
        "--chemical",
        "nabumetone",
        "--gene",
        "UTRN",
        "--dry-run",
    ];
    let table = env.ok(&args).await;
    assert!(
        table.contains("full text reachable  1 with a PMCID, 1 read"),
        "{table}"
    );
    assert!(
        table.contains("free copies          1 without PubTator full text -> "),
        "{table}"
    );
    assert!(table.contains(" 1 text extracted"), "{table}");
    assert!(table.contains("    PMID 22028826 "), "{table}");
    // The copy's sentences about the pair are new: the abstract carried none.
    let line = table
        .lines()
        .find(|l| l.contains("magnitude sentences") && l.contains("not already"))
        .unwrap();
    assert!(!line.contains("0 about this pair"), "{line}");

    let mut json_args = vec!["--format", "json"];
    json_args.extend_from_slice(&args);
    let doc: serde_json::Value = serde_json::from_str(&env.ok(&json_args).await).unwrap();
    let fc = &doc["free_copies"];
    assert_eq!(fc["without_pubtator_full_text"], 1);
    assert_eq!(fc["text_extracted"], 1);
    assert_eq!(fc["papers"][0]["pmid"], NABUMETONE_UTROPHIN_PMID);
    assert_eq!(fc["papers"][0]["verdict"], "Read");
    assert!(fc["new_statements_this_pair"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn free_copies_outside_extraction_say_they_do_nothing() {
    let env = Offline::new("free-noop");
    env.seed_pubtator(
        pubtator::urls::autocomplete("CDKL2", 10),
        r#"[{"_id":"@GENE_CDKL2","biotype":"gene","db_id":"8999","db":"ncbi_gene","name":"CDKL2"}]"#,
    );
    let out = env
        .ok(&["--literature", "pubtator", "entity", "CDKL2"])
        .await;
    assert!(out.contains("@GENE_CDKL2"), "{out}");
}

// --- figures (`D-068`) -----------------------------------------------------
//
// SYNTHETIC FIXTURES: the paper, PMCID, compound, MeSH id, gene, image and
// reading below are made up and describe no real measurement.

const FIG_LEGEND: &str =
    "Figure 2. compoundx raises GENE1. (A) GENE1 mRNA in C2C12 myotubes treated for 24 h.";
const FIG_FILE: &str = "fixture.g002.gif";
const FIG_IMAGE: &[u8] = b"GIF89a fixture image bytes";

async fn seed_figure_fixture(env: &Offline) {
    let chem_at = FIG_LEGEND.find("compoundx").unwrap();
    let gene_at = FIG_LEGEND.find("GENE1").unwrap();
    let export = serde_json::json!({ "PubTator3": [{
        "pmid": 1, "pmcid": "PMC1",
        "passages": [{
            "infons": { "section_type": "FIG", "type": "fig_caption", "id": "fig2", "file": FIG_FILE },
            "offset": 0, "text": FIG_LEGEND,
            "annotations": [
                { "infons": { "type": "Chemical", "identifier": "MESH:D000001" }, "text": "compoundx",
                  "locations": [{ "offset": chem_at, "length": 9 }] },
                { "infons": { "type": "Gene", "identifier": "7402" }, "text": "GENE1",
                  "locations": [{ "offset": gene_at, "length": 5 }] }
            ]
        }]
    }]});
    env.seed_pubtator(full_text_url(1), &export.to_string());
    let url = dr_sources::figures::pmc_figure_url("PMC1", FIG_FILE).unwrap();
    env.seed(
        dr_sources::figures::image_source(),
        &url,
        &dr_sources::figures::cached_image_body(&url, FIG_IMAGE),
    );
    let image = dr_sources::figures::fetch_image(&env.fetcher, &url)
        .await
        .unwrap();
    let request = dr_sources::figures::FigureRequest {
        pmid: 1,
        figure: "fig2",
        legend: FIG_LEGEND,
        chemical: "compoundx",
        gene: "GENE1",
        image: &image,
    };
    let reading = serde_json::json!({
        "supports_effect_size": true, "panel": "A", "agent": "compoundx",
        "agent_is_a_compound": true, "measured_entity": "GENE1 mRNA",
        "measured_entity_is_the_gene_product": true, "axis_quantity": "Relative GENE1 mRNA",
        "reading_basis": "read_against_axis", "control_value": 1.0, "treated_value": 1.8,
        "magnitude": 1.8, "magnitude_kind": "fold", "direction": "increase",
        "measurand": "transcript", "system": "C2C12 myotubes", "condition": "24 h",
        "rejection_reason": ""
    });
    let envelope = serde_json::json!({
        "stop_reason": "end_turn",
        "content": [{ "type": "text", "text": reading.to_string() }]
    });
    env.cache()
        .put(
            &dr_sources::figures::reading_cache_key(&request),
            &envelope.to_string(),
        )
        .unwrap();
}

const FIG_GOLD: &str = r#"version: 1
rows:
  - id: 1
    pmid: 1
    figure_id: fig2
    chemical: compoundx
    chemical_mesh: MESH:D000001
    gene: GENE1
    ncbi_gene: 7402
    verdict: usable
    panel: A
    fold_low: 1.6
    fold_high: 2.0
    direction: increase
    measurand: transcript
    read_by: fixture
    read_on: 2026-11-14
"#;

#[tokio::test]
async fn the_shipped_figure_gold_set_is_empty_and_says_the_trust_stays_unmeasured() {
    let env = Offline::new("fig-empty");
    let gold = repo_path("bench/extract/figure_gold.yaml");
    let out = env
        .ok(&["extract", "figures", "--gold", gold.to_str().unwrap()])
        .await;
    assert!(out.contains("has no rows"), "{out}");
    assert!(out.contains("stays unmeasured"), "{out}");
}

#[tokio::test]
async fn a_scored_figure_gold_set_writes_a_trust_score_the_route_accepts() {
    let env = Offline::new("fig-score");
    seed_figure_fixture(&env).await;
    let gold = env.write("figure_gold.yaml", FIG_GOLD);
    let trust = env.path("trust.json");
    let out = env
        .ok(&[
            "extract",
            "figures",
            "--gold",
            gold.to_str().unwrap(),
            "--write-trust",
            trust.to_str().unwrap(),
        ])
        .await;
    assert!(
        out.contains("1 rows, 0 not attempted, 1 proposed, 1 agreed, precision 1.000"),
        "{out}"
    );
    let score: dr_layer2::figure::FigureTrustScore =
        serde_json::from_str(&std::fs::read_to_string(&trust).unwrap()).unwrap();
    assert_eq!((score.proposed, score.correct, score.gold_rows), (1, 1, 1));
    assert_eq!(
        score.gold_sha256,
        dr_sources::figures::sha256_hex(FIG_GOLD.as_bytes())
    );

    // The route accepts a score for this reader; one for another is refused.
    let ok = env
        .ok(&[
            "--figures",
            "--figure-trust",
            trust.to_str().unwrap(),
            "--figure-bar",
            "0.9",
            "--figure-min-proposed",
            "1",
            "extract",
            "figures",
            "--gold",
            gold.to_str().unwrap(),
        ])
        .await;
    assert!(ok.contains("precision 1.000"), "{ok}");
    let mut other = score.clone();
    other.reader = "00".repeat(32);
    let bad = env.write("other.json", &serde_json::to_string(&other).unwrap());
    let err = env
        .err(&[
            "--figures",
            "--figure-trust",
            bad.to_str().unwrap(),
            "--figure-bar",
            "0.9",
            "--figure-min-proposed",
            "1",
            "extract",
            "figures",
            "--gold",
            gold.to_str().unwrap(),
        ])
        .await;
    assert!(err.contains("re-score the gold set"), "{err}");
}

#[tokio::test]
async fn a_figure_gold_row_that_cannot_be_read_writes_no_trust() {
    let env = Offline::new("fig-partial");
    seed_figure_fixture(&env).await;
    let gold = env.write(
        "figure_gold.yaml",
        &FIG_GOLD.replace("figure_id: fig2", "figure_id: fig9"),
    );
    let trust = env.path("trust.json");
    let err = env
        .err(&[
            "extract",
            "figures",
            "--gold",
            gold.to_str().unwrap(),
            "--write-trust",
            trust.to_str().unwrap(),
        ])
        .await;
    assert!(err.contains("not attempted"), "{err}");
    assert!(!trust.exists());
}

/// `dr store` over a store seeded from the ADSS1 anchor's real report
/// (`D-069`). The two refusals matter as much as the answers: a query with no
/// store, or with a mistyped path, must fail rather than report "nothing
/// recorded" about a store that does not exist.
#[tokio::test]
async fn store_queries_answer_from_a_recorded_report_and_refuse_a_missing_store() {
    let env = Offline::new("store");
    let path = env.path("evidence.sqlite");
    let text =
        std::fs::read_to_string(repo_path("crates/store/tests/fixtures/adss1.json")).unwrap();
    let report: Layer3Report = serde_json::from_str(&text).unwrap();
    {
        let store = dr_store::EvidenceStore::open(&path).await.unwrap();
        let run = store
            .begin_run(&dr_store::RunMeta {
                started_at: "2026-11-16T05:29:00Z".parse().unwrap(),
                command: "dr layer3 run cases/adss1.yaml".into(),
                dr_version: "0.1.0".into(),
                cache_dir: "./.dr-cache".into(),
                cache_date: "2026-11-16".parse().unwrap(),
                arm: dr_rank::Arm::Curated,
                weights: dr_rank::WeightVector::designed(),
                inputs: None,
            })
            .await
            .unwrap();
        store.record_case(run, None, &report).await.unwrap();
        store
            .finish_run(run, "2026-11-16T05:31:00Z".parse().unwrap())
            .await
            .unwrap();
    }
    let p = path.to_str().unwrap();

    let runs = env.ok(&["--store", p, "store", "runs"]).await;
    assert!(
        runs.starts_with(
            "run 1  2026-11-16T05:29:00+00:00  cache 2026-11-16  curated arm  1 case(s)"
        ),
        "{runs}"
    );
    assert!(runs.contains("dr layer3 run cases/adss1.yaml"), "{runs}");
    // The arm and the scale, as values rather than as substrings of the
    // command line (`D-072`).
    assert!(
        runs.contains("weights: designed (hand-set; `D-072`, `OQ-33`)"),
        "{runs}"
    );

    // What the file holds about a person, before anyone shares it (`OQ-32`).
    let disclosure = env.ok(&["--store", p, "store", "disclosure"]).await;
    assert!(disclosure.contains("1 case report(s)"), "{disclosure}");
    assert!(
        disclosure.contains("1 of 1 case report(s) hold personal detail beyond the diagnosis."),
        "the ADSS1 anchor case carries three phenotype accessions and a \
         variant, and all of it travels into the store inside the report: \
         {disclosure}"
    );
    // And the diagnosis is reported separately, because `gene_symbol`,
    // `disease_name`, `consequence` and `zygosity` are required on `CaseInput`
    // and so are present on every readable report -- counting them as personal
    // detail made the headline count identical to "is this report readable".
    assert!(
        disclosure
            .contains("diagnosis (present on every readable report): gene_symbol, disease_name"),
        "{disclosure}"
    );
    assert!(
        disclosure.contains("1 of 1 name a gene and a disease"),
        "{disclosure}"
    );
    assert!(
        disclosure.contains("3 HPO, 0 prior treatment(s)"),
        "counts, never values: {disclosure}"
    );
    assert!(
        !disclosure.contains("HP:"),
        "the instrument must not print the detail it warns about: {disclosure}"
    );
    let disclosure_csv = env
        .ok(&["--store", p, "--format", "csv", "store", "disclosure"])
        .await;
    assert!(
        disclosure_csv.starts_with("case_report_id,run_id,case_id,entry_id,case_recorded,"),
        "{disclosure_csv}"
    );
    let disclosure_json = env
        .ok(&["--store", p, "--format", "json", "store", "disclosure"])
        .await;
    let rows: serde_json::Value = serde_json::from_str(&disclosure_json).unwrap();
    assert_eq!(rows[0]["case_recorded"], true);

    // The retired symbol resolves to ADSS2's accession and says it is retired.
    let gene = env.ok(&["--store", p, "store", "gene", "ADSS"]).await;
    assert!(gene.contains("(a retired symbol)"), "{gene}");

    let csv = env
        .ok(&["--store", p, "--format", "csv", "store", "gene", "ADSS1"])
        .await;
    let mut lines = csv.lines();
    assert_eq!(lines.next(), Some(CANDIDATE_CSV_HEADER));
    assert_eq!(
        lines.count(),
        report.emitted_candidates.len() + report.withheld_candidates.len(),
        "every candidate of the ADSS1 case is reachable through its disease gene"
    );

    let json = env.ok(&["--store", p, "store", "report", "1"]).await;
    let back: Layer3Report = serde_json::from_str(json.trim()).unwrap();
    assert_eq!(back, report);

    let no_flag = env.err(&["store", "runs"]).await;
    assert!(no_flag.contains("needs --store"), "{no_flag}");
    let missing = env.path("typo.sqlite");
    let err = env
        .err(&["--store", missing.to_str().unwrap(), "store", "runs"])
        .await;
    assert!(err.contains("no evidence store at"), "{err}");
    assert!(!missing.exists(), "a query must not create a store");
    assert!(
        env.err(&["--store", p, "store", "pmid", "PMC123"])
            .await
            .contains("not a PMID")
    );
}

/// `dr data`: a file is added by what it holds, a table in its own layout
/// needs a mapping, and a run is given a library entry by id.
#[tokio::test]
async fn the_data_library_adds_inspects_and_hands_a_run_its_sources() {
    let env = Offline::new("data");
    let lib = env.path("library.json");
    let lib = lib.to_str().unwrap();
    let out = env.ok(&["--library", lib, "data", "list"]).await;
    assert!(out.contains("is empty"), "{out}");
    // The measurements that ship with the program are listed with their
    // hash even when the user has added nothing.
    assert!(out.contains("The project's own measurements"), "{out}");
    assert!(out.contains("1 screen entry and 2 paper readings"), "{out}");
    assert!(out.contains("read by no run"), "{out}");

    // A known layout, under a name that says nothing about it.
    let screen = env.path("anything.dat");
    std::fs::copy(
        repo_path("crates/cli/tests/fixtures/flister2024_h1299_excerpt.tsv"),
        &screen,
    )
    .unwrap();
    let screen = screen.to_str().unwrap();
    let out = env.ok(&["data", "inspect", screen]).await;
    assert!(
        out.contains("Flister 2024 paralog screen (paralog screen), 3 gene pairs"),
        "{out}"
    );
    let out = env.ok(&["--library", lib, "data", "add", screen]).await;
    let id = out.split_whitespace().next().unwrap().to_string();
    assert_eq!(id.len(), 12, "{out}");

    // A table in a layout of its own: profiled, refused without a mapping,
    // checked and added with one. The rows are examples, not measurements.
    let table = env.write(
        "screen.csv",
        "drug,gene,log2fc\nExample A,CDKL2,1.0\nExample B,CDKL2,n/a\n",
    );
    let table = table.to_str().unwrap();
    let out = env.ok(&["data", "inspect", table]).await;
    assert!(
        out.contains("in no layout this version reads. 2 rows"),
        "{out}"
    );
    assert!(out.contains("log2fc") && out.contains("Mixed"), "{out}");
    let err = env.err(&["--library", lib, "data", "add", table]).await;
    assert!(err.contains("--mapping <FILE>"), "{err}");
    let mapping = env.write(
        "mapping.yaml",
        "compound: drug\ngene: gene\ngene_naming: symbol\neffect: log2fc\n\
         effect_unit: log2_fold_change\nmeasurand: transcript\ncell_model: Example cells\n\
         tissues: [brain]\ncitation: Example screen\nas_of: 2026-11-22T00:00:00Z\n\
         proposed_by: {by: person}\n",
    );
    let mapping = mapping.to_str().unwrap();
    let out = env
        .ok(&["data", "check", table, "--mapping", mapping])
        .await;
    assert!(out.contains("1 measurements read, 1 rows skipped"), "{out}");
    assert!(out.contains("Example A on CDKL2, 2.00x"), "{out}");
    assert!(
        out.contains("row 3 skipped: \"n/a\" is not a number"),
        "{out}"
    );
    let out = env
        .ok(&[
            "--library",
            lib,
            "data",
            "add",
            table,
            "--mapping",
            mapping,
            "--name",
            "Mine",
        ])
        .await;
    let mapped = out.split_whitespace().next().unwrap().to_string();

    let out = env.ok(&["--library", lib, "data", "list"]).await;
    assert!(
        out.contains("[ready]") && out.contains("[ready, on trial]"),
        "{out}"
    );
    assert!(out.contains("Mine"), "{out}");

    // A run takes both by id, and an unknown id is an error.
    env.ok(&[
        "--library",
        lib,
        "--source",
        &id,
        "--source",
        &mapped,
        "rank",
        "weights",
    ])
    .await;
    let err = env
        .err(&["--library", lib, "--source", "nope", "rank", "weights"])
        .await;
    assert!(err.contains("has no entry nope"), "{err}");

    // Edited after it was added, the file is refused by a run that names it.
    std::fs::write(table, "drug,gene,log2fc\nExample A,CDKL2,3.0\n").unwrap();
    let out = env.ok(&["--library", lib, "data", "list"]).await;
    assert!(out.contains("FILE CHANGED"), "{out}");
    let err = env
        .err(&["--library", lib, "--source", &mapped, "rank", "weights"])
        .await;
    assert!(err.contains("has changed since it was recorded"), "{err}");

    env.ok(&["--library", lib, "data", "accept", &mapped]).await;
    let out = env.ok(&["--library", lib, "data", "remove", &mapped]).await;
    assert!(out.contains("The file is still at"), "{out}");
    let held = env.write("other.csv", "a,b\n1,2\n");
    env.ok(&[
        "--library",
        lib,
        "data",
        "add",
        held.to_str().unwrap(),
        "--hold",
        "no role",
    ])
    .await;
    let out = env.ok(&["--library", lib, "data", "list"]).await;
    assert!(out.contains("[held, not used]"), "{out}");
}

#[tokio::test]
async fn the_data_commands_say_what_went_wrong_and_print_json_when_asked() {
    let env = Offline::new("data-edges");
    let lib = env.path("library.json");
    let lib = lib.to_str().unwrap();
    let cells = env.write("cells.txt", "cell_id\tsample_type\nA549\ttumor\n");
    let cells = cells.to_str().unwrap();
    let id = env
        .ok(&["--library", lib, "data", "add", cells])
        .await
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    let again = env.ok(&["--library", lib, "data", "add", cells]).await;
    assert!(again.contains("Already in the library"), "{again}");

    let json = env
        .ok(&["--library", lib, "--format", "json", "data", "list"])
        .await;
    let entries: Vec<dr_run::registry::Entry> = serde_json::from_str(&json).unwrap();
    assert_eq!(entries[0].id, id);

    // Moved: the list says so, and relink takes only the same contents.
    let moved = env.path("moved.txt");
    std::fs::rename(cells, &moved).unwrap();
    let out = env.ok(&["--library", lib, "data", "list"]).await;
    assert!(out.contains("FILE MISSING"), "{out}");
    let other = env.write("other.txt", "cell_id\tsample_type\nHT29\ttumor\n");
    let err = env
        .err(&[
            "--library",
            lib,
            "data",
            "relink",
            &id,
            other.to_str().unwrap(),
        ])
        .await;
    assert!(err.contains("its contents differ"), "{err}");
    let out = env
        .ok(&[
            "--library",
            lib,
            "data",
            "relink",
            &id,
            moved.to_str().unwrap(),
        ])
        .await;
    assert!(out.contains("now points at"), "{out}");

    // A table's profile as JSON, and a held file refused as a run's source.
    let table = env.write("t.csv", "a,b\n1,x\n");
    let table = table.to_str().unwrap();
    let json = env
        .ok(&["--format", "json", "data", "inspect", table])
        .await;
    let profile: dr_run::table::TableProfile = serde_json::from_str(&json).unwrap();
    assert_eq!(profile.rows, 1);
    let held = env
        .ok(&[
            "--library",
            lib,
            "data",
            "add",
            table,
            "--hold",
            "not measurements",
        ])
        .await
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    let err = env
        .err(&["--library", lib, "--source", &held, "rank", "weights"])
        .await;
    assert!(err.contains("is held and not used by any run"), "{err}");

    for args in [
        vec!["data", "inspect", "/nonexistent/file"],
        vec!["data", "check", table, "--mapping", "/nonexistent/m.yaml"],
        vec!["--library", lib, "data", "remove", "nope"],
        vec!["--library", lib, "data", "accept", "nope"],
    ] {
        env.err(&args).await;
    }
    let bad = env.write("bad.yaml", "compound: [1]\n");
    let err = env
        .err(&["data", "check", table, "--mapping", bad.to_str().unwrap()])
        .await;
    assert!(err.contains("parsing mapping"), "{err}");
}

/// `dr data propose`: the dry run prints what a model would be shown and
/// sends nothing; a real one prints a draft that names what is still owed.
#[cfg(unix)]
#[tokio::test]
async fn a_proposed_mapping_is_a_draft_that_says_what_is_still_owed() {
    use dr_run::review::Sharing;
    use dr_sources::reader::{Provider, ReaderModel};
    use std::os::unix::fs::PermissionsExt;

    let env = Offline::new("propose");
    let file = env.path("screen.csv");
    // Example rows, not measurements.
    std::fs::write(
        &file,
        "drug,gene,log2FC_RNAseq,zscore\nExample A,CDKL2,1.0,2.0\nExample B,ADSS2,-0.5,0.1\n",
    )
    .unwrap();
    let f = file.to_str().unwrap();

    let shown = env.ok(&["data", "propose", f, "--names-only"]).await;
    assert!(shown.contains("\"log2FC_RNAseq\": numbers"), "{shown}");
    assert!(!shown.contains("Example A"), "{shown}");
    // Without --send the command shows the message and says nothing went.
    let shown = env.ok(&["data", "propose", f]).await;
    assert!(shown.contains("Example A\tCDKL2\t1.0\t2.0"), "{shown}");
    assert!(shown.contains("# Nothing was sent."), "{shown}");

    // The default reader is an API model; this question takes a signed-in tool.
    let err = env.err(&["data", "propose", f, "--send"]).await;
    assert!(err.contains("signed-in tool"), "{err}");

    let answer = serde_json::json!({"type":"result","subtype":"success","is_error":false,
        "structured_output": {
            "fits": true, "reason": "Rows are compound and gene with a log2 fold change.",
            "compound_column": "drug", "gene_column": "gene", "gene_naming": "symbol",
            "effect_column": "log2FC_RNAseq", "effect_unit": "log2_fold_change",
            "padj_column": "", "measurand": "transcript", "measurand_basis": "log2FC_RNAseq",
            "cell_model": "HepG2", "cell_model_basis": "known from the dataset",
            "tissues": [], "tissues_basis": "", "dose": "", "dose_basis": "",
            "timepoint": "", "timepoint_basis": ""}})
    .to_string();
    let tool = env.path("claude");
    std::fs::write(
        &tool,
        format!("#!/bin/sh\ncat > /dev/null\nprintf '%s' '{answer}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let reader = ReaderModel::new(Provider::ClaudeCode, "claude-haiku-5-5");
    let mut out = Vec::new();
    propose_mapping(
        &file,
        None,
        Sharing::SampleRows,
        true,
        &reader,
        Some(tool),
        &mut out,
    )
    .await
    .unwrap();
    let draft = String::from_utf8(out).unwrap();
    for needle in [
        "# A draft from claude-code:claude-haiku-5-5",
        "#   - citation: how a report should cite this source",
        "#   - cell_model: the cells or tissue measured",
        "# measurand rests on this text in the table: \"log2FC_RNAseq\"",
        "# Not kept: cells or tissue measured: the text it rests on",
        "compound: drug",
        "effect_unit: log2_fold_change",
        "measurand: transcript",
        "reader: \"claude-code:claude-haiku-5-5\"",
    ] {
        assert!(draft.contains(needle), "{needle} missing from:\n{draft}");
    }
    assert!(!draft.contains("#   - compound:"), "{draft}");

    // The draft parses, and is refused until the person completes it.
    let mapping = env.path("draft.yaml");
    std::fs::write(&mapping, &draft).unwrap();
    let err = env
        .err(&["data", "check", f, "--mapping", mapping.to_str().unwrap()])
        .await;
    assert!(err.contains("cell") || err.contains("citation"), "{err}");

    // A proposal that kept little: the draft owes every column.
    let answer = serde_json::json!({"type":"result","subtype":"success","is_error":false,
        "structured_output": {
            "fits": true, "reason": "The effect column is a z-score.",
            "compound_column": "", "gene_column": "gene", "gene_naming": "hgnc_id",
            "effect_column": "zscore", "effect_unit": "not_a_fold_change",
            "padj_column": "", "measurand": "not_stated", "measurand_basis": "",
            "cell_model": "", "cell_model_basis": "",
            "tissues": ["liver"], "tissues_basis": "gene", "dose": "10 uM", "dose_basis": "drug",
            "timepoint": "24 h", "timepoint_basis": "gene"}})
    .to_string();
    let tool = env.path("claude-no-fit");
    std::fs::write(
        &tool,
        format!("#!/bin/sh\ncat > /dev/null\nprintf '%s' '{answer}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut out = Vec::new();
    propose_mapping(
        &file,
        None,
        Sharing::NamesOnly,
        true,
        &reader,
        Some(tool),
        &mut out,
    )
    .await
    .unwrap();
    let draft = String::from_utf8(out).unwrap();
    for needle in [
        "shown column names and types only",
        "#   - compound: the column naming the compound",
        "#   - gene_naming: symbol or ncbi_gene_id",
        "#   - effect and effect_unit",
        "#   - measurand: what was measured",
        "# tissues rests on this text in the table: \"gene\"",
        "# Not kept: dose: \"10 uM\" is in no column name, and no cell was shown",
        "# Not kept: timepoint: \"24 h\" is in no column name, and no cell was shown",
        "# Not kept: fold-change column \"zscore\": the model says it is not a fold change",
    ] {
        assert!(draft.contains(needle), "{needle} missing from:\n{draft}");
    }
    // A table the model says does not fit gets its reason and no mapping.
    let tool = env.path("claude-not-a-fit");
    std::fs::write(
        &tool,
        format!(
            "#!/bin/sh\ncat > /dev/null\nprintf '%s' '{}'\n",
            answer.replace("\"fits\":true", "\"fits\":false")
        ),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut out = Vec::new();
    propose_mapping(
        &file,
        None,
        Sharing::NamesOnly,
        true,
        &reader,
        Some(tool),
        &mut out,
    )
    .await
    .unwrap();
    let said = String::from_utf8(out).unwrap();
    assert!(
        said.contains("NOT compound measurements, so no mapping is drafted"),
        "{said}"
    );
    assert!(!said.contains("compound:"), "{said}");

    // A file with no header row is not sent as "names only": its first row
    // is data.
    let bare = env.path("bare.csv");
    std::fs::write(&bare, "Example A,CDKL2,1.0\nExample B,ADSS2,-0.5\n").unwrap();
    let err = env
        .err(&["data", "propose", bare.to_str().unwrap(), "--names-only"])
        .await;
    assert!(err.contains("looks like a row of data"), "{err}");

    // A tool that fails is an error naming the reader, not a draft.
    let err = propose_mapping(
        &file,
        None,
        Sharing::NamesOnly,
        true,
        &reader,
        None,
        &mut Vec::new(),
    )
    .await
    .unwrap_err();
    assert!(
        format!("{err:#}").contains("asking claude-code:claude-haiku-5-5"),
        "{err:#}"
    );
}
