//! `dr literature`, over a seeded cache and a stand-in for the signed-in tool.

use super::super::literature::{self, LiteratureCmd};
use super::super::*;
use super::harness::*;
use dr_sources::reader::{Provider, ReaderModel};
use dr_survey::seed;

/// The scratch cache holds Europe PMC's answer and no other index's.
const EPMC: [dr_survey::Index; 1] = [dr_survey::Index::EuropePmc];

struct Lit {
    off: Offline,
    dir: String,
}

impl Lit {
    fn new(tag: &str) -> Self {
        let off = Offline::new(tag);
        seed::example::seed_all(off.cache()).unwrap();
        let dir = off.path("literature").to_str().unwrap().to_string();
        Self { off, dir }
    }

    fn args<'a>(&'a self, rest: &[&'a str]) -> Vec<&'a str> {
        // The scratch cache holds Europe PMC's answer and no other index's.
        let mut v = vec![
            "--literature-dir",
            self.dir.as_str(),
            "--literature-index",
            "europe-pmc",
            "literature",
        ];
        v.extend_from_slice(rest);
        v
    }

    async fn ok(&self, rest: &[&str]) -> String {
        self.off.ok(&self.args(rest)).await
    }

    async fn fmt(&self, format: &str, rest: &[&str]) -> String {
        let mut v = vec!["--format", format];
        v.extend(self.args(rest));
        self.off.ok(&v).await
    }

    async fn err(&self, rest: &[&str]) -> String {
        self.off.err(&self.args(rest)).await
    }

    async fn searched(tag: &str) -> Self {
        let l = Self::new(tag);
        l.ok(&["search", "GENE1", "--disease", "GENE1 deficiency"])
            .await;
        l
    }
}

#[tokio::test]
async fn a_search_is_saved_and_listed_as_an_overview_in_every_format() {
    let l = Lit::new("lit-search");
    assert!(l.ok(&["list"]).await.contains("no survey is kept under"));
    let out = l
        .ok(&["search", "GENE1", "--disease", "GENE1 deficiency"])
        .await;
    assert!(out.contains("LITERATURE SURVEY: GENE1"), "{out}");
    assert!(
        out.contains("index        Europe PMC: 2 matching, 2 returned"),
        "{out}"
    );
    assert!(out.contains("papers       2 listed"), "{out}");
    assert!(out.contains("PMID:101") && out.contains("An example screen in GENE1 neurons"));
    assert!(out.contains("fetched      0; read by a model 0"), "{out}");

    assert!(
        l.ok(&["list"])
            .await
            .starts_with("gene1: 2 papers listed of 2, searched ")
    );
    assert_eq!(l.ok(&["list", "gene1"]).await, out);
    let csv = l.fmt("csv", &["list", "gene1"]).await;
    assert!(csv.starts_with("key,pmcid,year,"), "{csv}");
    assert_eq!(csv.lines().count(), 3);
    let json: serde_json::Value =
        serde_json::from_str(&l.fmt("json", &["list", "gene1"]).await).unwrap();
    assert_eq!(json["papers"][0]["key"], "PMID:101");

    assert!(
        l.err(&["list", "nope"])
            .await
            .contains("no survey \"nope\"")
    );
    assert!(
        l.err(&["show", "gene1", "999"])
            .await
            .contains("lists no paper \"999\"")
    );
    let not_fetched = l.err(&["show", "gene1", "101"]).await;
    assert!(
        not_fetched.contains("has not been fetched"),
        "{not_fetched}"
    );
    assert!(
        l.fmt("csv", &["compounds", "gene1"]).await.trim()
            == "compound_as_written,papers,paper_keys"
    );
    assert!(
        l.ok(&["compounds", "gene1"])
            .await
            .contains("no read paper")
    );
}

#[tokio::test]
async fn a_search_without_hgnc_takes_the_names_it_is_given() {
    let l = Lit::new("lit-names");
    // The same query as the seeded one, built from names typed in.
    let out = l
        .ok(&[
            "search",
            "GENE1",
            "--no-hgnc",
            "--name",
            "OLD1",
            "--name",
            "example gene 1",
            "--name",
            "gene1",
            "--disease",
            "GENE1 deficiency",
            "--limit",
            "1",
        ])
        .await;
    assert!(
        out.contains("index        Europe PMC: 2 matching, 1 returned"),
        "{out}"
    );
    assert!(out.contains("papers       1 listed"), "{out}");
}

#[tokio::test]
async fn a_paper_is_fetched_shown_and_put_to_the_model_only_with_send() {
    let l = Lit::searched("lit-fetch").await;
    assert!(
        l.err(&["fetch", "gene1"])
            .await
            .contains("name a paper with --paper")
    );
    let out = l
        .ok(&["fetch", "gene1", "--top", "5", "--paper", "102"])
        .await;
    assert!(
        out.contains("PMID:102: none: the record has no PMC copy, so only its abstract is here; full text no, 0 tables"),
        "{out}"
    );
    assert!(
        out.contains(
            "PMID:101: PMC open-access store, version 2, licence CC BY, author manuscript; \
             full text yes, 1 tables, 2 figures, 2 supplementary sheets, 8 files not read"
        ),
        "{out}"
    );
    let shown = l.ok(&["show", "gene1", "PMC1"]).await;
    assert!(
        shown.contains("[2] Table 1 -- table, 2 rows x 2 columns"),
        "{shown}"
    );
    assert!(
        shown.contains("[4] Fig. 1 -- figure, image (image/png)"),
        "{shown}"
    );
    assert!(shown.contains("      not read by a model"));
    assert!(shown.contains("NOT READ\n") && shown.contains("a PDF is not read as a table"));
    assert!(
        l.fmt("csv", &["show", "gene1", "101"])
            .await
            .lines()
            .count()
            == 1
    );

    let dry = l
        .ok(&["read", "gene1", "--paper", "101", "--piece", "4"])
        .await;
    assert!(
        dry.contains("# ---- piece 4: what the model would be shown ----"),
        "{dry}"
    );
    assert!(dry.contains("# with the image at https://"));
    assert!(dry.contains("# Nothing was sent. 1 piece(s) would be"));
    let all = l.ok(&["read", "gene1", "--paper", "101"]).await;
    assert!(
        all.contains("# Nothing was sent. 6 piece(s) would be"),
        "{all}"
    );
    assert!(
        l.err(&["read", "gene1", "--paper", "101", "--piece", "40"])
            .await
            .contains("has no piece 40")
    );

    // Fetching again changes nothing a person would see.
    l.ok(&["fetch", "gene1", "--paper", "101"]).await;
    assert_eq!(l.ok(&["show", "gene1", "101"]).await, shown);
    let listed = l.ok(&["list", "gene1"]).await;
    assert!(
        listed.contains("fetched      2; read by a model 0"),
        "{listed}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_reading_is_kept_shown_and_counted_and_a_failed_one_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let l = Lit::searched("lit-read").await;
    l.ok(&["fetch", "gene1", "--paper", "101"]).await;

    let answer = serde_json::json!({"type":"result","subtype":"success","is_error":false,
    "structured_output": {
        "describes": "An example table.", "compound_column": "Product Name",
        "result_columns": ["Recovery"],
        "findings": [
            {"intervention": "Examplamine", "intervention_is_a_compound": true,
             "system": "GENE1 neurons", "readout": "recovery", "effect": "improved",
             "value": "", "quote": "Examplamine", "where": ""},
            {"intervention": "Madeupol", "intervention_is_a_compound": true,
             "system": "", "readout": "", "effect": "improved",
             "value": "", "quote": "Madeupol", "where": ""}
        ]}});
    let tool = l.off.path("claude");
    std::fs::write(
        &tool,
        format!("#!/bin/sh\ncat >/dev/null\nprintf '%s\\n' '{answer}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let reader = ReaderModel::new(Provider::ClaudeCode, "example-model");
    let run = |cmd: LiteratureCmd, tool: Option<PathBuf>, format: Format| {
        let (dir, fetcher, reader) = (PathBuf::from(&l.dir), &l.off.fetcher, reader.clone());
        async move {
            let mut out = Vec::new();
            literature::run(
                cmd,
                dir,
                fetcher,
                literature::Reader {
                    model: &reader,
                    tool,
                },
                &EPMC,
                format,
                &mut out,
            )
            .await
            .unwrap();
            String::from_utf8(out).unwrap()
        }
    };
    let read = |piece| LiteratureCmd::Read {
        survey: "gene1".into(),
        paper: "101".into(),
        piece: Some(piece),
        send: true,
    };
    let out = run(read(5), Some(tool), Format::Table).await;
    assert_eq!(out, "[5] Table S1: 1 finding(s), 1 dropped\n");
    let out = run(read(2), None, Format::Table).await;
    assert!(out.starts_with("[2] Table 1: NOT READ -- "), "{out}");

    let shown = l.ok(&["show", "gene1", "101"]).await;
    assert!(
        shown.contains("read by claude-code:example-model on "),
        "{shown}"
    );
    assert!(
        shown.contains("compounds are named in column \"Product Name\": 2 distinct"),
        "{shown}"
    );
    assert!(shown.contains("what was measured is in: Recovery"));
    assert!(
        shown.contains("- Examplamine: improved on recovery in GENE1 neurons (Recovery = 0.64)"),
        "{shown}"
    );
    assert!(shown.contains("table row 1, cell “Examplamine”"), "{shown}");
    assert!(shown.contains("dropped: Madeupol: no cell shown is exactly"));
    let csv = l.fmt("csv", &["show", "gene1", "101"]).await;
    assert!(
        csv.lines()
            .nth(1)
            .unwrap()
            .starts_with("PMID:101,Table S1,supplementary table,Examplamine,true,"),
        "{csv}"
    );
    let json: serde_json::Value =
        serde_json::from_str(&l.fmt("json", &["show", "gene1", "101"]).await).unwrap();
    assert_eq!(
        json["pieces"][5]["reading"]["findings"][0]["value"],
        "Recovery = 0.64"
    );

    let compounds = l.ok(&["compounds", "gene1"]).await;
    assert!(
        compounds.contains("Examplamine") && compounds.contains("PMID:101"),
        "{compounds}"
    );
    assert!(compounds.contains("not resolved to a drug"), "{compounds}");
    let csv = l.fmt("csv", &["compounds", "gene1"]).await;
    assert_eq!(csv.lines().nth(1), Some("Examplamine,1,PMID:101"));
    let listed = l.ok(&["list", "gene1"]).await;
    assert!(
        listed.contains("fetched      1; read by a model 1"),
        "{listed}"
    );
    assert!(
        l.fmt("csv", &["list", "gene1"])
            .await
            .contains("Examplamine")
    );

    // The reading outlives a second fetch of the same paper.
    l.ok(&["fetch", "gene1", "--paper", "101"]).await;
    assert_eq!(l.ok(&["show", "gene1", "101"]).await, shown);

    let survey = dr_survey::store::SurveyStore::new(PathBuf::from(&l.dir))
        .load("gene1")
        .unwrap()
        .unwrap();
    let page = dr_survey::store::SurveyStore::new(PathBuf::from(&l.dir))
        .load_page("gene1", &survey.papers[0])
        .unwrap()
        .unwrap();
    for format in [Format::Table, Format::Csv, Format::Json] {
        assert_write_errors_propagate(|w| literature::overview(&survey, format, w));
        assert_write_errors_propagate(|w| literature::show(&page, &survey.papers[0], format, w));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_reader_is_scored_only_against_pieces_a_person_read_and_only_when_it_read_them_all() {
    use std::os::unix::fs::PermissionsExt;
    let l = Lit::searched("lit-score").await;
    l.ok(&["fetch", "gene1", "--paper", "101"]).await;
    let reader = ReaderModel::new(Provider::ClaudeCode, "example-model");
    let run = |cmd: LiteratureCmd, tool: Option<PathBuf>| {
        let (dir, fetcher, reader) = (PathBuf::from(&l.dir), &l.off.fetcher, reader.clone());
        async move {
            let mut out = Vec::new();
            let r = literature::run(
                cmd,
                dir,
                fetcher,
                literature::Reader {
                    model: &reader,
                    tool,
                },
                &EPMC,
                Format::Table,
                &mut out,
            )
            .await;
            (
                String::from_utf8(out).unwrap(),
                r.map_err(|e| format!("{e:#}")),
            )
        }
    };
    let score = |gold: &Path| LiteratureCmd::Score {
        survey: "gene1".into(),
        gold: gold.to_path_buf(),
    };

    // The shipped gold set is empty: nothing is scored.
    let shipped =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/extract/survey_gold.yaml");
    let (out, r) = run(score(&shipped), None).await;
    assert!(
        r.is_ok() && out.contains("The gold set lists no piece"),
        "{out}"
    );

    // A test gold set for the made-up paper. Not a real one: a real row is a
    // piece a person read.
    let gold = l.off.path("gold.yaml");
    std::fs::write(
        &gold,
        "version: 1\npieces:\n  - paper: \"PMID:101\"\n    piece: \"Results text\"\n    read_by: a test\n    read_on: 2026-12-09\n    findings:\n      - intervention: examplamine\n        effect: improved\n      - intervention: Missedol\n        effect: worsened\n",
    )
    .unwrap();
    let (out, r) = run(score(&gold), None).await;
    assert!(
        out.contains("has not read 1 of the gold set's 1 piece(s)"),
        "{out}"
    );
    assert!(out.contains("PMID:101, Results text"), "{out}");
    r.unwrap();

    let answer = serde_json::json!({"type":"result","subtype":"success","is_error":false,
    "structured_output": {
        "describes": "An example result.", "compound_column": "", "result_columns": [],
        "findings": [
            {"intervention": "Examplamine", "intervention_is_a_compound": true,
             "system": "GENE1-deficient neurons", "readout": "network activity",
             "effect": "improved", "in_a_disease_model": true, "tissue": "brain", "value": "64%",
             "quote": "Examplamine restored network activity to 64% of control", "where": ""},
            {"intervention": "GENE1", "intervention_is_a_compound": false,
             "system": "neurons", "readout": "network activity",
             "effect": "worsened", "in_a_disease_model": true, "tissue": "", "value": "",
             "quote": "In GENE1-deficient neurons", "where": ""}
        ]}});
    let tool = l.off.path("claude");
    std::fs::write(
        &tool,
        format!("#!/bin/sh\ncat >/dev/null\nprintf '%s\\n' '{answer}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (out, r) = run(
        LiteratureCmd::Read {
            survey: "gene1".into(),
            paper: "101".into(),
            piece: Some(1),
            send: true,
        },
        Some(tool),
    )
    .await;
    assert!(
        r.is_ok() && out.contains("Results text: 2 finding(s)"),
        "{out}"
    );

    let (out, r) = run(score(&gold), None).await;
    r.unwrap();
    assert!(
        out.contains("1 of 2 finding(s) correct on 1 gold piece(s), precision 50.0%; 1 result(s) a person found were not read."),
        "{out}"
    );
    assert!(
        out.contains("WRONG  PMID:101, Results text: GENE1 worsened"),
        "{out}"
    );

    // A gold file in another layout, or listing a piece twice, is refused.
    std::fs::write(&gold, "version: 1\nrows: []\n").unwrap();
    let (_, r) = run(score(&gold), None).await;
    assert!(r.unwrap_err().contains("not in the expected layout"));
    let (_, r) = run(score(&l.off.path("absent.yaml")), None).await;
    assert!(r.unwrap_err().contains("reading the gold set"));
}
