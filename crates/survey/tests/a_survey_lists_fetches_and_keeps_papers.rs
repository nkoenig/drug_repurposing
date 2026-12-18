//! Searching, fetching and saving, over a seeded cache: nothing here reaches
//! the network or a model.

mod common;

use common::*;
use dr_survey::store::SurveyStore;
use dr_survey::{
    Access, Content, Counts, Mention, Package, PieceKind, Scope, Survey, fetch, search, seed,
};

async fn searched(s: &Scratch, limit: usize, earlier: Option<&Survey>) -> Survey {
    let q = topic().query();
    seed::search_page(
        &s.cache,
        &q,
        "*",
        &page_body(
            4,
            "c2",
            vec![
                record(
                    "101",
                    "An example screen in GENE1 neurons",
                    Some("PMC1"),
                    true,
                ),
                record(
                    "102",
                    "A review that names it only in the abstract",
                    Some("PMC2"),
                    false,
                ),
            ],
        ),
    )
    .unwrap();
    let mut elsewhere = record("103", "Unrelated title", None, false);
    elsewhere["abstractText"] = serde_json::Value::Null;
    let mut preprint = record("PPR9", "A GENE1 preprint", None, false);
    preprint["source"] = "PPR".into();
    preprint["pmid"] = serde_json::Value::Null;
    seed::search_page(
        &s.cache,
        &q,
        "c2",
        &page_body(
            4,
            "c3",
            vec![
                elsewhere,
                record(
                    "101",
                    "An example screen in GENE1 neurons",
                    Some("PMC1"),
                    true,
                ),
                preprint,
            ],
        ),
    )
    .unwrap();
    seed::search_page(&s.cache, &q, "c3", &page_body(4, "c3", vec![])).unwrap();
    search::search(
        &s.fetcher,
        &topic(),
        limit,
        earlier,
        &[dr_survey::Index::EuropePmc],
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn a_search_pages_through_every_record_once_and_says_where_each_names_the_topic() {
    let s = scratch();
    let survey = searched(&s, 100, None).await;
    assert_eq!(survey.hit_count, 4);
    let keys: Vec<&str> = survey.papers.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(keys, ["PMID:101", "PMID:102", "PMID:103", "PPR:PPR9"]);
    let by: Vec<(Mention, Access)> = survey
        .papers
        .iter()
        .map(|p| (p.mention, p.access))
        .collect();
    assert_eq!(
        by,
        [
            (Mention::Title, Access::Open),
            (Mention::Abstract, Access::InPmc),
            (Mention::Elsewhere, Access::AbstractOnly),
            (Mention::Title, Access::AbstractOnly),
        ]
    );
    assert_eq!(
        survey.papers[0].journal.as_deref(),
        Some("Journal of Examples")
    );
    assert_eq!(survey.papers[3].file_stem(), "PPR_PPR9");
    assert!(survey.row("PMID:102").is_some() && survey.row("PMID:9").is_none());
    assert_eq!(s.fetcher.traffic().live_fetches, 0, "all from the cache");

    // A limit cuts the listing, and the count of matches still says how many there are.
    let short = searched(&s, 1, None).await;
    assert_eq!((short.papers.len(), short.hit_count), (1, 4));
}

#[tokio::test]
async fn searching_again_keeps_what_was_fetched_before() {
    let s = scratch();
    let mut first = searched(&s, 100, None).await;
    first.papers[1].counts = Some(Counts {
        findings: 3,
        ..Counts::default()
    });
    let again = searched(&s, 100, Some(&first)).await;
    assert_eq!(again.papers[1].counts.as_ref().unwrap().findings, 3);
    assert!(again.papers[0].counts.is_none());
}

#[tokio::test]
async fn a_topic_takes_every_name_hgnc_records_and_an_unknown_symbol_is_an_error() {
    let s = scratch();
    seed::hgnc(&s.cache, "GENE1", HGNC).unwrap();
    let t = search::topic_from_hgnc(&s.fetcher, " GENE1 ", Some("  ".into()), Scope::Anywhere)
        .await
        .unwrap();
    assert_eq!(t.names, ["GENE1", "OLD1", "example gene 1"]);
    assert_eq!((t.disease, t.scope), (None, Scope::Anywhere));

    seed::hgnc(&s.cache, "NOPE", r#"{"response":{"numFound":0,"docs":[]}}"#).unwrap();
    let err = search::topic_from_hgnc(&s.fetcher, "NOPE", None, Scope::Anywhere)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("no gene with the approved symbol"),
        "{err}"
    );
    seed::hgnc(&s.cache, "BAD", "<html>").unwrap();
    let err = search::topic_from_hgnc(&s.fetcher, "BAD", None, Scope::Anywhere)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("HGNC's answer"), "{err}");

    let mut empty = topic();
    empty.names.clear();
    empty.disease = None;
    let err = search::search(&s.fetcher, &empty, 10, None, &[dr_survey::Index::EuropePmc])
        .await
        .unwrap_err();
    assert!(err.to_string().contains("nothing to search for"), "{err}");

    // An error object sent with a 200 is not an empty result.
    seed::search_page(&s.cache, &topic().query(), "*", r#"{"errCode":500}"#).unwrap();
    let err = search::search(
        &s.fetcher,
        &topic(),
        10,
        None,
        &[dr_survey::Index::EuropePmc],
    )
    .await
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("no index could be asked: Europe PMC:"),
        "{err}"
    );
}

#[tokio::test]
async fn a_paper_is_fetched_as_text_tables_figures_and_supplementary_sheets() {
    let s = scratch();
    seed_paper(&s.cache);
    let survey = searched(&s, 100, None).await;
    let page = fetch::fetch_page(&s.fetcher, &survey.papers[0]).await;
    assert_eq!(
        page.package,
        Package::Held {
            version: 2,
            license: Some("CC BY".into()),
            retracted: false,
            manuscript: true
        }
    );
    let labels: Vec<(&str, PieceKind)> = page
        .pieces
        .iter()
        .map(|p| (p.label.as_str(), p.kind))
        .collect();
    assert_eq!(
        labels,
        [
            ("Abstract", PieceKind::Text),
            ("Results text", PieceKind::Text),
            ("Table 1", PieceKind::Table),
            (
                "Table (unlabelled, 2) (an image of a table)",
                PieceKind::Figure
            ),
            ("Fig. 1", PieceKind::Figure),
            ("Table S1", PieceKind::Sheet),
            ("Table S2", PieceKind::Sheet),
        ],
    );
    // The abstract is the search record's; the article's own is not a second piece.
    let Content::Text { text } = &page.pieces[0].content else {
        panic!("text")
    };
    assert!(text.contains("gene1 and compound A"));

    let Content::Grid {
        columns,
        rows,
        total_rows,
    } = &page.pieces[2].content
    else {
        panic!("grid")
    };
    assert_eq!(columns, &["Compound", "Recovery"]);
    assert_eq!((rows.len(), *total_rows), (2, 2));
    assert_eq!(
        page.pieces[2].caption,
        "Selected compounds. Percent of control."
    );

    let Content::Image { url, mime, sha256 } = &page.pieces[4].content else {
        panic!("image")
    };
    assert!(url.ends_with("/PMC1.2/fig1.png") && mime == "image/png" && sha256.len() == 64);

    // The sheet's header is its first full row; the title above it is kept as a note.
    let s1 = &page.pieces[5];
    let Content::Grid {
        columns,
        rows,
        total_rows,
    } = &s1.content
    else {
        panic!("grid")
    };
    assert_eq!(columns, &["Catalog", "Product Name", "Recovery"]);
    assert_eq!((rows.len(), *total_rows), (3, 3));
    assert!(
        s1.caption.contains("Row 2 is taken as the column names"),
        "{}",
        s1.caption
    );
    assert!(s1.caption.contains("Example library"));

    let not_read: Vec<String> = page
        .files_not_read
        .iter()
        .map(|(f, why)| format!("{f}: {why}"))
        .collect();
    let expected = [
        "Table 3 (an image of a table): its image \"gone\" is not in the store",
        "Fig. 2: its image \"fig2\" is not in the store",
        "Figure (unlabelled, 3): its file is not an image this program recognises",
        "Fig. 4: the article names no image file for it",
        "Methods (methods.pdf): a PDF is not read as a table",
        "absent.csv (absent.csv): the file is not in the store",
        "Table S3 (empty.csv): no sheet holds a header row and a data row",
    ];
    for e in expected {
        assert!(
            not_read.iter().any(|n| n == e),
            "{e} missing from {not_read:#?}"
        );
    }
    assert!(
        not_read
            .iter()
            .any(|n| n.starts_with("Table S4 (bad.xlsx): not a workbook"))
    );

    let c = page.counts();
    assert!(c.full_text);
    assert_eq!(
        (c.tables, c.figures, c.sheets, c.files_not_read),
        (1, 2, 2, 8)
    );
    assert_eq!((c.pieces, c.pieces_read, c.findings), (7, 0, 0));
    assert_eq!(s.fetcher.traffic().live_fetches, 0);
}

#[tokio::test]
async fn a_paper_the_store_lacks_keeps_its_abstract_and_says_which_reason_it_was() {
    let s = scratch();
    let survey = searched(&s, 100, None).await;

    // No PMCID: nothing to look up.
    let none = fetch::fetch_page(&s.fetcher, &survey.papers[3]).await;
    assert_eq!(none.package, Package::NoPmcid);
    assert_eq!(none.pieces.len(), 1);
    assert!(!none.counts().full_text);

    // A PMCID the store has no folder for.
    seed::listing(&s.cache, "PMC2", "<ListBucketResult></ListBucketResult>").unwrap();
    let absent = fetch::fetch_page(&s.fetcher, &survey.papers[1]).await;
    assert_eq!(absent.package, Package::NotInTheStore);

    // A listing that could not be read is a failure, not an absence.
    seed::listing(&s.cache, "PMC1", "<html>busy</html>").unwrap();
    let failed = fetch::fetch_page(&s.fetcher, &survey.papers[0]).await;
    assert!(
        matches!(&failed.package, Package::Failed { why } if why.contains("could not be read")),
        "{:?}",
        failed.package
    );
    assert_eq!(failed.pieces.len(), 1, "the abstract is still there");

    // Held, with XML that is not an article.
    seed::paper(&s.cache, "PMC1", 1, METADATA, "<article><body><sec>", &[]).unwrap();
    let broken = fetch::fetch_page(&s.fetcher, &survey.papers[0]).await;
    assert!(matches!(broken.package, Package::Failed { .. }));

    // A paper whose search record had no abstract takes the article's.
    seed_paper(&s.cache);
    let mut row = survey.papers[0].clone();
    row.abstract_text = None;
    let page = fetch::fetch_page(&s.fetcher, &row).await;
    let Content::Text { text } = &page.pieces[0].content else {
        panic!("text")
    };
    assert_eq!(text, "Example abstract: compound A helped.");
}

#[tokio::test]
async fn long_results_text_and_long_tables_are_cut_and_say_so() {
    let s = scratch();
    let long = "Examplamine helped. ".repeat(4000);
    let rows: String = (0..2100).map(|i| format!("C{i},{i}\n")).collect();
    let xml = format!(
        r#"<article><body><sec><title>Results</title><p>{long}</p></sec>
        <supplementary-material><media href="big.csv"/></supplementary-material></body></article>"#
    );
    seed::paper(
        &s.cache,
        "PMC1",
        1,
        METADATA,
        &xml,
        &[("big.csv", format!("name,value\n{rows}").as_bytes())],
    )
    .unwrap();
    let survey = searched(&s, 1, None).await;
    let page = fetch::fetch_page(&s.fetcher, &survey.papers[0]).await;
    let results = &page.pieces[1];
    let Content::Text { text } = &results.content else {
        panic!("text")
    };
    assert_eq!(text.chars().count(), fetch::MAX_TEXT_CHARS);
    assert!(
        results.caption.starts_with("The first 60000 of 79999"),
        "{}",
        results.caption
    );
    let Content::Grid {
        rows, total_rows, ..
    } = &page.pieces[2].content
    else {
        panic!("grid")
    };
    assert_eq!((rows.len(), *total_rows), (fetch::KEPT_ROWS, 2100));
    assert_eq!(page.pieces[2].label, "big.csv");
}

#[test]
fn a_survey_and_its_pages_are_kept_on_disk_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = SurveyStore::new(dir.path().join("literature"));
    assert!(store.slugs().is_empty());
    assert_eq!(store.load("gene1").unwrap(), None);

    let survey = Survey {
        topic: topic(),
        query: topic().query(),
        searched_on: chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
        hit_count: 1,
        dropped_by_the_limit: 0,
        papers: vec![
            serde_json::from_value(serde_json::json!({
                "key": "PMID:101", "pmid": 101, "pmcid": "PMC1", "doi": null, "title": "T",
                "authors": "A", "journal": null, "year": 2021, "kinds": ["Review"],
                "substances": [], "cited_by": 0, "mention": "title", "access": "open",
                "has_supplementary": false, "abstract_text": null, "counts": null
            }))
            .unwrap(),
        ],
        indexes: Vec::new(),
        genes: vec![],
    };
    assert!(survey.papers[0].is_review());
    store.save(&survey).unwrap();
    assert_eq!(store.slugs(), ["gene1"]);
    assert_eq!(store.load("gene1").unwrap().as_ref(), Some(&survey));

    let row = &survey.papers[0];
    assert_eq!(store.load_page("gene1", row).unwrap(), None);
    let page = dr_survey::PaperPage {
        key: row.key.clone(),
        pmid: row.pmid,
        pmcid: row.pmcid.clone(),
        title: row.title.clone(),
        fetched_on: survey.searched_on,
        package: Package::NoPmcid,
        pieces: vec![],
        files_not_read: vec![("f".into(), "why".into())],
        text_from: None,
    };
    store.save_page("gene1", row, &page).unwrap();
    assert_eq!(store.load_page("gene1", row).unwrap(), Some(page));

    // A file that is not a survey is an error, never an empty survey.
    std::fs::write(store.root().join("gene1/survey.json"), "{").unwrap();
    let err = store.load("gene1").unwrap_err();
    assert!(
        err.to_string()
            .contains("is not a survey this version reads"),
        "{err}"
    );
    // A folder where the file should be cannot be read or written.
    let blocked = SurveyStore::new(store.root().join("gene1/survey.json"));
    assert!(blocked.save(&survey).is_err());
    std::fs::remove_file(store.root().join("gene1/survey.json")).unwrap();
    std::fs::create_dir(store.root().join("gene1/survey.json")).unwrap();
    assert!(store.load("gene1").is_err());
}
