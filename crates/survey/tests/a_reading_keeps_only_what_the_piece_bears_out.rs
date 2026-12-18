//! What a model returns is kept only where the piece it was shown bears it
//! out, and every kept finding says what it was checked against.

mod common;

use common::*;
use dr_sources::reader::{Provider, ReaderModel};
use dr_survey::read::{self, RawFinding, RawReading};
use dr_survey::{
    Content, Effect, Located, PaperPage, Piece, PieceKind, Survey, fetch, search, seed,
};

fn reader() -> ReaderModel {
    ReaderModel::new(Provider::ClaudeCode, "example-model")
}

fn finding(intervention: &str, quote: &str) -> RawFinding {
    RawFinding {
        intervention: intervention.into(),
        intervention_is_a_compound: true,
        system: "GENE1  neurons".into(),
        readout: "network activity".into(),
        effect: Effect::Improved,
        in_a_disease_model: true,
        tissue: "brain".into(),
        value: "64%".into(),
        quote: quote.into(),
        place: String::new(),
    }
}

fn raw(findings: Vec<RawFinding>) -> RawReading {
    RawReading {
        describes: " An  example. ".into(),
        compound_column: String::new(),
        result_columns: vec![],
        findings,
        amounts: vec![],
    }
}

async fn page() -> (Scratch, Survey, PaperPage) {
    let s = scratch();
    seed_paper(&s.cache);
    seed::search_page(
        &s.cache,
        &topic().query(),
        "*",
        &page_body(
            1,
            "*",
            vec![record(
                "101",
                "An example screen in GENE1 neurons",
                Some("PMC1"),
                true,
            )],
        ),
    )
    .unwrap();
    let survey = search::search(
        &s.fetcher,
        &topic(),
        10,
        None,
        &[dr_survey::Index::EuropePmc],
    )
    .await
    .unwrap();
    let page = fetch::fetch_page(&s.fetcher, &survey.papers[0]).await;
    (s, survey, page)
}

fn piece<'a>(page: &'a PaperPage, label: &str) -> &'a Piece {
    page.pieces.iter().find(|p| p.label == label).unwrap()
}

#[tokio::test]
async fn in_text_a_finding_needs_its_quote_and_its_intervention_in_the_text_shown() {
    let (_s, _, page) = page().await;
    let text = piece(&page, "Results text");
    let r = read::check(
        raw(vec![
            finding(
                "Examplamine",
                "Examplamine restored  network activity to 64% of control",
            ),
            finding("Examplamine", "Examplamine cured every patient"),
            finding("Otherol", "restored network activity to 64% of control"),
            finding("Examplamine", "restored"),
            finding("  ", "restored network activity to 64% of control"),
        ]),
        text,
        &[],
        &reader(),
    );
    assert_eq!(r.findings.len(), 1);
    let f = &r.findings[0];
    assert_eq!(
        f.located,
        Located::Quote {
            quote: "Examplamine restored network activity to 64% of control".into()
        }
    );
    assert_eq!(
        (f.system.as_str(), f.value.as_str()),
        ("GENE1 neurons", "64%")
    );
    assert_eq!(r.describes, "An example.");
    assert_eq!(r.reader, "claude-code:example-model");
    assert_eq!(r.dropped.len(), 4);
    assert!(
        r.dropped[0].contains("is not in the text shown"),
        "{:?}",
        r.dropped
    );
    assert!(r.dropped[1].contains("Otherol: the text shown does not name it"));
    assert!(
        r.dropped[2].contains("\"restored\" is not in the text shown"),
        "too short to place"
    );
    assert_eq!(r.dropped[3], "a result naming no intervention");
    assert!(r.compound_column.is_none() && r.result_columns.is_empty());
}

/// `D-092`: an amount is kept only for a gene that was asked about, with its
/// quote and its agent in the text shown, and never from a table's rows.
#[tokio::test]
async fn an_amount_needs_an_asked_gene_its_quote_and_its_agent_in_the_text_shown() {
    let (_s, _, page) = page().await;
    let amount = |agent: &str, gene: &str, quote: &str| -> read::RawAmount {
        serde_json::from_value(serde_json::json!({
            "agent": agent, "agent_is_a_compound": true, "gene": gene,
            "measured_entity": "GENE2 mRNA", "measured_entity_is_the_gene_product": true,
            "magnitude": 64, "magnitude_kind": "residual_level", "direction": "increase",
            "measurand": "transcript", "system": " GENE1-deficient  neurons ", "condition": "",
            "quote": quote
        }))
        .unwrap()
    };
    const QUOTE: &str = "Examplamine restored network activity to 64% of control";
    let genes = ["GENE1".to_string(), "GENE2".to_string()];
    let mut reading = raw(vec![]);
    reading.amounts = vec![
        amount("Examplamine", "gene2", QUOTE),
        amount("Examplamine", "GENE9", QUOTE),
        amount("Examplamine", "GENE2", "Examplamine doubled GENE2 mRNA"),
        amount(
            "Otherol",
            "GENE2",
            "restored network activity to 64% of control",
        ),
        amount(" ", "GENE2", QUOTE),
    ];
    let r = read::check(
        reading.clone(),
        piece(&page, "Results text"),
        &genes,
        &reader(),
    );
    assert_eq!(r.amounts.len(), 1);
    let a = &r.amounts[0];
    // The gene is kept as it was asked for, and spacing is squashed.
    assert_eq!(
        (a.gene.as_str(), a.system.as_str()),
        ("GENE2", "GENE1-deficient neurons")
    );
    assert_eq!(a.quote, QUOTE);
    let dropped = r.dropped.join("\n");
    for why in [
        "its gene \"GENE9\" is not one that was asked about",
        "is not in the text shown",
        "amount for Otherol: the text shown does not name its agent",
        "amount for ?: an amount naming no agent",
    ] {
        assert!(dropped.contains(why), "{why}: {dropped}");
    }

    // With no gene asked about, nothing is kept.
    let r = read::check(
        reading.clone(),
        piece(&page, "Results text"),
        &[],
        &reader(),
    );
    assert!(r.amounts.is_empty());
    // A table's rows state no amount.
    let r = read::check(reading, piece(&page, "Table S1"), &genes, &reader());
    assert!(r.amounts.is_empty());
    assert!(
        r.dropped
            .iter()
            .any(|d| d.contains("an amount is not read from a table's rows"))
    );
}

#[tokio::test]
async fn in_a_table_a_finding_is_a_row_and_its_value_is_the_tables_own() {
    let (_s, _, page) = page().await;
    let table = piece(&page, "Table S1");
    let mut reading = raw(vec![
        finding("Examplamine", "Examplamine"),
        finding("Madeupol", "Madeupol"),
        finding("Example library", "Row 2 is taken as the column names"),
    ]);
    reading.compound_column = "Product Name".into();
    reading.result_columns = vec!["Recovery".into(), "Recovery".into(), "Potency".into()];
    let r = read::check(reading, table, &[], &reader());
    assert_eq!(r.findings.len(), 2);
    assert_eq!(
        r.findings[0].located,
        Located::TableRow {
            row: 1,
            cell: "Examplamine".into()
        }
    );
    assert_eq!(
        r.findings[0].value, "Recovery = 0.64",
        "not the model's 64%"
    );
    // Words from the caption place a finding too, as a quote.
    assert!(matches!(r.findings[1].located, Located::Quote { .. }));
    let c = r.compound_column.unwrap();
    assert_eq!((c.column.as_str(), c.distinct_names), ("Product Name", 2));
    assert_eq!(r.result_columns, ["Recovery"]);
    assert_eq!(
        r.dropped,
        [
            "result column \"Potency\": the table has no such column",
            "Madeupol: no cell shown is exactly \"Madeupol\"",
        ]
    );

    let mut wrong = raw(vec![finding("Examplamine", "Examplamine")]);
    wrong.compound_column = "Drug".into();
    let r = read::check(wrong, table, &[], &reader());
    assert!(r.compound_column.is_none());
    assert_eq!(
        r.findings[0].value, "",
        "no result column, so no value is taken from the model"
    );
    assert!(r.dropped[0].contains("compound column \"Drug\""));
}

#[tokio::test]
async fn in_a_figure_a_quote_must_be_in_the_legend_and_an_image_only_reading_is_labelled() {
    let (_s, _, page) = page().await;
    let fig = piece(&page, "Fig. 1");
    let mut seen = finding("Examplamine", "");
    seen.place = " panel  m ".into();
    let r = read::check(
        raw(vec![
            finding("Examplamine", "Dose-response of Examplamine"),
            seen,
            finding("Examplamine", "a sentence the legend does not hold"),
        ]),
        fig,
        &[],
        &reader(),
    );
    assert_eq!(r.findings.len(), 2);
    assert!(matches!(r.findings[0].located, Located::Quote { .. }));
    assert_eq!(
        r.findings[1].located,
        Located::ImageOnly {
            panel: "panel m".into()
        }
    );
    assert!(r.dropped[0].contains("is not in the legend"));
}

#[tokio::test]
async fn the_model_is_shown_the_topic_and_the_piece_and_no_more_rows_than_the_limit() {
    let (_s, survey, mut page) = page().await;
    let shown = read::message(&survey.topic, &[], &page, piece(&page, "Table S1"));
    assert!(shown.starts_with(
        "Gene: GENE1 (also written: OLD1, example gene 1)\nDisease: GENE1 deficiency"
    ));
    assert!(shown.contains("Piece: Table S1 (supplementary table)"));
    assert!(shown.contains("Rows shown: 3 of 3."));
    assert!(shown.contains("columns: Catalog | Product Name | Recovery"));
    assert!(shown.contains("row 3: X3 | Examplamine | 0.61"));
    let fig = read::message(&survey.topic, &[], &page, piece(&page, "Fig. 1"));
    assert!(fig.contains("Legend:\nDose-response") && fig.ends_with("The image is attached."));
    let text = read::message(&survey.topic, &[], &page, piece(&page, "Results text"));
    assert!(text.ends_with("64% of control."));
    let mut bare = survey.topic.clone();
    bare.names.truncate(1);
    bare.disease = None;
    assert!(
        read::message(&bare, &[], &page, piece(&page, "Table 1"))
            .starts_with("Gene: GENE1\nArticle:")
    );

    let rows = (0..90).map(|i| vec![format!("C{i}")]).collect();
    page.pieces.push(Piece {
        kind: PieceKind::Sheet,
        label: "Big".into(),
        caption: String::new(),
        content: Content::Grid {
            columns: vec!["name".into()],
            rows,
            total_rows: 5000,
        },
        reading: None,
    });
    let big = read::message(&survey.topic, &[], &page, piece(&page, "Big"));
    assert!(big.contains("Rows shown: 40 of 5000."));
    assert!(big.contains("row 40: C39") && !big.contains("row 41"));
    // A row past the ones shown cannot place a finding.
    let r = read::check(
        raw(vec![finding("C80", "C80")]),
        piece(&page, "Big"),
        &[],
        &reader(),
    );
    assert!(r.findings.is_empty());

    // The abstract is skipped when the results text is there; empty pieces are refused.
    page.pieces.push(Piece {
        kind: PieceKind::Text,
        label: "Empty".into(),
        caption: String::new(),
        content: Content::Text { text: "  ".into() },
        reading: None,
    });
    page.pieces.push(Piece {
        kind: PieceKind::Table,
        label: "No rows".into(),
        caption: String::new(),
        content: Content::Grid {
            columns: vec![],
            rows: vec![],
            total_rows: 0,
        },
        reading: None,
    });
    let readable = read::readable(&page);
    assert!(!readable.contains(&0), "the abstract");
    assert_eq!(readable.len(), page.pieces.len() - 3);
    let n = page.pieces.len();
    assert_eq!(
        read::refusal(&page.pieces[n - 1]).as_deref(),
        Some("it holds no rows")
    );
    assert_eq!(
        read::refusal(&page.pieces[n - 2]).as_deref(),
        Some("it holds no text")
    );
    page.pieces.retain(|p| p.label != "Results text");
    assert!(
        read::readable(&page).contains(&0),
        "with no results text the abstract is read"
    );
}

#[cfg(unix)]
fn stand_in(dir: &std::path::Path, name: &str, script: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[cfg(unix)]
fn answering(
    dir: &std::path::Path,
    name: &str,
    structured: serde_json::Value,
) -> std::path::PathBuf {
    let result = serde_json::json!({"type":"result","subtype":"success","is_error":false,
        "structured_output": structured})
    .to_string();
    let log = dir.join(format!("{name}.log"));
    stand_in(
        dir,
        name,
        &format!("cat > '{}'\nprintf '%s\\n' '{result}'", log.display()),
    )
}

#[cfg(unix)]
#[tokio::test]
async fn a_piece_is_put_to_the_tool_checked_and_kept_on_the_page() {
    let (s, survey, mut page) = page().await;
    let answer = serde_json::json!({
        "describes": "An example result.", "compound_column": "", "result_columns": [],
        "findings": [{
            "intervention": "Examplamine", "intervention_is_a_compound": true,
            "system": "GENE1 spheroids", "readout": "recovery", "effect": "improved",
            "value": "", "quote": "Dose-response of Examplamine", "where": "m"
        }]
    });
    let tool = answering(s.dir.path(), "claude", answer);
    let fig = page
        .pieces
        .iter()
        .position(|p| p.label == "Fig. 1")
        .unwrap();
    read::read_piece(
        &s.fetcher,
        &reader(),
        Some(tool.clone()),
        &survey.topic,
        &[],
        &mut page,
        fig,
    )
    .await
    .unwrap();
    let reading = page.pieces[fig].reading.as_ref().unwrap();
    assert_eq!(reading.findings.len(), 1);
    // The image went with the legend.
    let sent = std::fs::read_to_string(s.dir.path().join("claude.log")).unwrap();
    assert!(sent.contains("\"media_type\":\"image/png\""), "{sent}");
    assert!(sent.contains("Dose-response of Examplamine"));

    let c = page.counts();
    assert_eq!((c.pieces_read, c.findings), (1, 1));
    assert_eq!(c.compounds, ["Examplamine"]);
    let (piece, f) = page.findings().next().unwrap();
    assert_eq!(
        (piece.label.as_str(), f.effect.label()),
        ("Fig. 1", "improved")
    );

    // On the overview the paper's row now says what was found.
    let mut survey = survey;
    survey.absorb(&page);
    let mut other = survey.papers[0].clone();
    other.key = "PMID:202".into();
    other.counts.as_mut().unwrap().compounds = vec!["examplamine".into(), "Placebol".into()];
    survey.papers.push(other);
    let compounds = survey.compounds();
    assert_eq!(compounds[0].name, "Examplamine");
    assert_eq!(compounds[0].papers, ["PMID:101", "PMID:202"]);
    assert_eq!(compounds[1].name, "Placebol");

    // An answer without the expected fields is not a reading.
    let odd = answering(s.dir.path(), "odd", serde_json::json!({"describes": 3}));
    let err = read::read_piece(
        &s.fetcher,
        &reader(),
        Some(odd),
        &survey.topic,
        &[],
        &mut page,
        1,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("expected fields"), "{err}");
    assert!(page.pieces[1].reading.is_none());

    // No tool, no such piece, an empty piece, an image gone from the cache.
    let err = read::read_piece(
        &s.fetcher,
        &reader(),
        None,
        &survey.topic,
        &[],
        &mut page,
        1,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("not installed"), "{err}");
    let err = read::read_piece(
        &s.fetcher,
        &reader(),
        Some(tool.clone()),
        &survey.topic,
        &[],
        &mut page,
        99,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("no piece 99"), "{err}");
    page.pieces[0].content = Content::Text {
        text: String::new(),
    };
    let err = read::read_piece(
        &s.fetcher,
        &reader(),
        Some(tool.clone()),
        &survey.topic,
        &[],
        &mut page,
        0,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("it holds no text"), "{err}");
    page.fetched_on = chrono::NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
    let err = read::read_piece(
        &s.fetcher,
        &reader(),
        Some(tool),
        &survey.topic,
        &[],
        &mut page,
        fig,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("no longer in the cache"), "{err}");
}

#[test]
fn the_question_names_every_field_the_check_reads() {
    let schema = read::schema();
    let required: Vec<&str> = schema["properties"]["findings"]["items"]["required"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    for field in [
        "intervention",
        "quote",
        "where",
        "effect",
        "value",
        "in_a_disease_model",
        "tissue",
    ] {
        assert!(required.contains(&field), "{field}");
        assert!(
            read::system().contains(field),
            "the prompt explains {field}"
        );
    }
    assert!(read::system().contains("An empty findings list is a correct and common answer"));
}
