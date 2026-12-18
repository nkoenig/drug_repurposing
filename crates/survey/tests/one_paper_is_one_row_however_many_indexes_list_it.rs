//! A survey asks six publication indexes and folds their answers into one
//! list (`D-092`). One paper is one row; an index that could not be asked is
//! reported as that.

mod common;

use common::*;
use dr_sources::paper_lists::{crossref, doaj, eutils};
use dr_sources::pubtator;
use dr_survey::{Index, IndexState, Mention, Survey, search, seed};
use serde_json::json;

fn europe_pmc(s: &Scratch) {
    let found = vec![
        record(
            "101",
            "An example screen in GENE1 neurons",
            Some("PMC1"),
            true,
        ),
        record("102", "A GENE1 review with no PMC copy", None, false),
    ];
    seed::search_page(&s.cache, &topic().query(), "*", &page_body(2, "*", found)).unwrap();
}

/// A uid, its title and its `(idtype, value)` identifiers.
type Record<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

fn summary(db_ids: &[Record<'_>]) -> String {
    let mut result = serde_json::Map::new();
    result.insert(
        "uids".into(),
        json!(db_ids.iter().map(|(uid, _, _)| *uid).collect::<Vec<_>>()),
    );
    for (uid, title, ids) in db_ids {
        result.insert(
            (*uid).into(),
            json!({
                "uid": uid, "title": title, "pubdate": "2020 Jan", "source": "J Ex",
                "authors": [{"name": "Example A"}], "pubtype": ["Journal Article"],
                "articleids": ids.iter()
                    .map(|(k, v)| json!({"idtype": k, "value": v})).collect::<Vec<_>>()
            }),
        );
    }
    json!({ "result": result }).to_string()
}

fn pubmed(s: &Scratch, limit: usize) {
    let term = eutils::term(&topic().phrases(), true);
    seed::index_answer(
        &s.cache,
        Index::PubMed,
        &eutils::search_url(eutils::Db::PubMed, &term, 0, limit),
        &json!({"esearchresult": {"count": "12", "idlist": ["101", "103"]}}).to_string(),
    )
    .unwrap();
    seed::index_answer(
        &s.cache,
        Index::PubMed,
        &eutils::summary_url(eutils::Db::PubMed, &["101".into(), "103".into()]),
        &summary(&[
            (
                "101",
                "An example screen in GENE1 neurons",
                &[("pubmed", "101"), ("pmc", "PMC1"), ("doi", "10.1/ONE")],
            ),
            // Named in the abstract only, which PubMed does not return.
            (
                "103",
                "A third paper",
                &[("pubmed", "103"), ("doi", "10.1/three")],
            ),
        ]),
    )
    .unwrap();
}

fn pmc(s: &Scratch, limit: usize) {
    let term = eutils::term(&topic().phrases(), true);
    seed::index_answer(
        &s.cache,
        Index::Pmc,
        &eutils::search_url(eutils::Db::Pmc, &term, 0, limit),
        &json!({"esearchresult": {"count": "3", "idlist": ["4"]}}).to_string(),
    )
    .unwrap();
    seed::index_answer(
        &s.cache,
        Index::Pmc,
        &eutils::summary_url(eutils::Db::Pmc, &["4".into()]),
        // In PMC with no PMID: known by its PMCID.
        &summary(&[("4", "GENE1 in a PMC-only paper", &[("pmcid", "PMC4")])]),
    )
    .unwrap();
}

fn pubtator_answer(s: &Scratch) {
    let query = topic()
        .phrases()
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(" OR ");
    seed::index_answer(
        &s.cache,
        Index::PubTator,
        &pubtator::urls::search(&query, Some(1)),
        &json!({"count": 2, "total_pages": 1, "results": [
            {"pmid": 103, "title": "A third paper", "journal": "J Ex",
             "authors": ["Example A"], "date": "2020-01-02T00:00:00Z"},
            {"pmid": 104, "title": "GENE1 seen by the tagger", "journal": "J Ex",
             "authors": [], "date": null, "pmcid": "PMC104"}
        ]})
        .to_string(),
    )
    .unwrap();
}

fn crossref_answer(s: &Scratch, limit: usize, body: &str) {
    seed::index_answer(
        &s.cache,
        Index::Crossref,
        &crossref::url("GENE1 GENE1 deficiency", 0, limit.min(100)),
        body,
    )
    .unwrap();
}

fn doaj_answer(s: &Scratch, limit: usize) {
    seed::index_answer(
        &s.cache,
        Index::Doaj,
        &doaj::url(&topic().phrases(), 1, limit.min(100)),
        &json!({"total": 1, "results": [{"bibjson": {
            "title": "An open-access paper",
            "abstract": "We study example gene 1 in mice.",
            "identifier": [{"type": "doi", "id": "10.9/OA"}],
            "journal": {"title": "Open Examples"}, "year": "2022",
            "author": [{"name": "Open A"}]
        }}]})
        .to_string(),
    )
    .unwrap();
}

async fn list(s: &Scratch, limit: usize) -> Survey {
    search::search(&s.fetcher, &topic(), limit, None, &Index::ALL)
        .await
        .unwrap()
}

#[tokio::test]
async fn six_indexes_make_one_list_with_one_row_per_paper() {
    let s = scratch();
    let limit = 50;
    europe_pmc(&s);
    pubmed(&s, limit);
    pmc(&s, limit);
    pubtator_answer(&s);
    crossref_answer(
        &s,
        limit,
        &json!({"status": "ok", "message": {"total-results": 900, "items": [
            // The first paper again, known here by its DOI alone.
            {"DOI": "10.1/one", "title": ["An example screen in GENE1 neurons"],
             "container-title": ["Journal of Examples"], "issued": {"date-parts": [[2021]]}},
            // Crossref matches loosely: this names the topic nowhere.
            {"DOI": "10.1/elsewhere", "title": ["Something about another gene"]},
            {"DOI": "10.1/five", "title": ["GENE1 deficiency in a journal PubMed does not index"]}
        ]}})
        .to_string(),
    );
    doaj_answer(&s, limit);

    let survey = list(&s, limit).await;
    let keys: Vec<&str> = survey.papers.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "PMID:101",
            "PMC:PMC4",
            "PMID:104",
            "DOI:10.9/oa",
            "PMID:102",
            "PMID:103",
            "DOI:10.1/five"
        ],
        "each index's first paper, then each index's second"
    );

    let first = survey.row("PMID:101").unwrap();
    assert_eq!(
        first.listed_by,
        [Index::EuropePmc, Index::PubMed, Index::Crossref],
        "matched by PMID to PubMed's record and by DOI to Crossref's"
    );
    assert_eq!(first.doi.as_deref(), Some("10.1/one"));
    assert_eq!(first.cited_by, 7, "Europe PMC's fuller record is kept");

    let third = survey.row("PMID:103").unwrap();
    assert_eq!(
        third.listed_by,
        [Index::PubMed],
        "PubTator's copy named the topic nowhere it returned and was left out"
    );
    assert_eq!(
        third.mention,
        Mention::Abstract,
        "PubMed matched the title or abstract and the title does not name it"
    );
    assert_eq!(
        survey.row("PMID:104").unwrap().pmcid.as_deref(),
        Some("PMC104")
    );
    assert_eq!(
        survey.row("DOI:10.9/oa").unwrap().mention,
        Mention::Abstract
    );

    assert_eq!(survey.indexes.len(), 6);
    assert_eq!(survey.hit_count, 2, "Europe PMC's own count");
    let crossref = &survey.indexes[4];
    assert_eq!(crossref.index, Index::Crossref);
    assert!(
        matches!(
            crossref.state,
            IndexState::Listed {
                matching: 900,
                returned: 3,
                off_topic: 1,
                ..
            }
        ),
        "{crossref:?}"
    );
    assert!(crossref.describe().contains("1 left out as off topic"));
    // PubTator returned the third paper under a title that names no phrase,
    // and returns no abstract to check.
    assert!(matches!(
        survey.indexes[3].state,
        IndexState::Listed {
            returned: 2,
            off_topic: 1,
            ..
        }
    ));
}

#[tokio::test]
async fn an_index_that_cannot_be_read_is_reported_and_the_rest_still_list() {
    let s = scratch();
    let limit = 10;
    europe_pmc(&s);
    pubmed(&s, limit);
    pmc(&s, limit);
    pubtator_answer(&s);
    doaj_answer(&s, limit);
    crossref_answer(&s, limit, "<html>rate limited</html>");

    let survey = list(&s, limit).await;
    assert!(survey.row("PMID:101").is_some());
    let crossref = &survey.indexes[4];
    assert!(matches!(crossref.state, IndexState::Failed { .. }));
    assert!(
        crossref
            .describe()
            .starts_with("Crossref: could not be asked"),
        "{}",
        crossref.describe()
    );
}

#[tokio::test]
async fn when_no_index_can_be_asked_the_search_fails_and_names_each() {
    let s = scratch();
    seed::search_page(&s.cache, &topic().query(), "*", "<html>").unwrap();
    crossref_answer(&s, 10, "not json");
    let err = search::search(
        &s.fetcher,
        &topic(),
        10,
        None,
        &[Index::EuropePmc, Index::Crossref],
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("Europe PMC:") && err.contains("Crossref:"),
        "{err}"
    );
}

/// "Is the same paper" is not transitive as the rows stand: a PMC row with a
/// PMCID and no PMID shares nothing with a Crossref row carrying only a DOI,
/// so the two stay apart until an index returns both — and then they must
/// become one row, not stay two with the third folded into whichever matched
/// first.
#[test]
fn rows_that_share_nothing_become_one_once_an_index_lists_both_names() {
    use dr_survey::Index;
    let row = |pmid: Option<u32>, pmcid: Option<&str>, doi: Option<&str>, by: Index| {
        let mut r =
            dr_survey::PaperRow::of_pmid(pmid.unwrap_or(0), "One paper", doi, pmcid, vec![]);
        if pmid.is_none() {
            r.pmid = None;
            r.key = pmcid
                .map(|p| format!("PMC:{p}"))
                .or_else(|| doi.map(|d| format!("DOI:{d}")))
                .unwrap();
        }
        r.listed_by = vec![by];
        r
    };
    let mut papers = Vec::new();
    dr_survey::search::merge(&mut papers, row(None, Some("PMC4"), None, Index::Pmc));
    dr_survey::search::merge(
        &mut papers,
        row(None, None, Some("10.x/y"), Index::Crossref),
    );
    assert_eq!(papers.len(), 2, "nothing yet links the two");
    // PubMed returns the paper under both names.
    dr_survey::search::merge(
        &mut papers,
        row(Some(99), Some("PMC4"), Some("10.x/y"), Index::PubMed),
    );
    assert_eq!(papers.len(), 1, "one paper is one row");
    let one = &papers[0];
    assert_eq!(one.key, "PMID:99");
    assert_eq!(one.pmcid.as_deref(), Some("PMC4"));
    assert_eq!(one.doi.as_deref(), Some("10.x/y"));
    let mut by = one.listed_by.clone();
    by.sort_by_key(|i| format!("{i:?}"));
    assert_eq!(by, vec![Index::Crossref, Index::Pmc, Index::PubMed]);
}

#[test]
fn every_index_says_what_it_is_and_what_it_covers() {
    for index in Index::ALL {
        assert!(!index.label().is_empty() && !index.covers().is_empty());
    }
}
