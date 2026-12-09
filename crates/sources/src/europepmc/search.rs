//! Europe PMC's search: every record matching a query, a page at a time
//! (`D-083`).
//!
//! Europe PMC indexes PubMed, PMC full text and preprints, and searches the
//! body of the papers it holds full text for, which PubTator's search does
//! not. The `core` result carries the abstract, the publication types, MeSH
//! substances and the flags that say whether the paper's files are in PMC's
//! open-access store.
//!
//! Paging is by cursor: the first page is asked for with `*` and each answer
//! names the next. A page whose cursor equals the one it was asked with is
//! the end.

use super::{API_ROOT, EuropePmcError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Records per page. Europe PMC's maximum is 1,000.
pub const PAGE_SIZE: u32 = 200;

/// The search URL for one page of `query`.
pub fn url(query: &str, cursor: &str) -> String {
    format!(
        "{API_ROOT}/search?query={}&resultType=core&format=json&pageSize={PAGE_SIZE}&cursorMark={}",
        urlencoding::encode(query),
        urlencoding::encode(cursor)
    )
}

/// One search result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchRecord {
    /// Europe PMC's own id and source (`MED`, `PMC`, `PPR`), which together
    /// name the record even when it has no PMID.
    pub id: String,
    pub source: String,
    pub pmid: Option<u32>,
    pub pmcid: Option<String>,
    pub doi: Option<String>,
    pub title: String,
    pub authors: String,
    pub journal: Option<String>,
    pub year: Option<u16>,
    pub abstract_text: Option<String>,
    pub publication_types: Vec<String>,
    /// MeSH substances the indexers attached. Empty for a record MEDLINE has
    /// not indexed, which says nothing about the paper.
    pub substances: Vec<String>,
    pub cited_by: u32,
    pub is_open_access: bool,
    pub in_pmc: bool,
    pub has_supplementary: bool,
    pub license: Option<String>,
}

/// One page of results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPage {
    /// Every record matching the query, not the number on this page.
    pub hit_count: u64,
    /// The cursor for the next page, or `None` at the end.
    pub next_cursor: Option<String>,
    pub records: Vec<SearchRecord>,
}

fn string(v: &Value) -> Option<String> {
    v.as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn yes(v: &Value) -> bool {
    v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("Y"))
}

fn strings(list: &Value) -> Vec<String> {
    list.as_array()
        .map(|a| a.iter().filter_map(string).collect())
        .unwrap_or_default()
}

/// Europe PMC wraps title and abstract highlights in tags; drop them.
fn plain(s: String) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Read one page. `asked_with` is the cursor the page was requested with.
pub fn parse(body: &str, asked_with: &str) -> Result<SearchPage, EuropePmcError> {
    let v: Value = serde_json::from_str(body)?;
    let missing = |what: &str| {
        EuropePmcError::Json(<serde_json::Error as serde::de::Error>::custom(format!(
            "a search answer without {what}"
        )))
    };
    let hit_count = v["hitCount"].as_u64().ok_or_else(|| missing("hitCount"))?;
    let results = v["resultList"]["result"]
        .as_array()
        .ok_or_else(|| missing("resultList.result"))?;
    let records = results
        .iter()
        .filter_map(|r| {
            Some(SearchRecord {
                id: string(&r["id"])?,
                source: string(&r["source"])?,
                pmid: string(&r["pmid"]).and_then(|p| p.parse().ok()),
                pmcid: string(&r["pmcid"]),
                doi: string(&r["doi"]),
                title: string(&r["title"]).map(plain).unwrap_or_default(),
                authors: string(&r["authorString"]).unwrap_or_default(),
                journal: string(&r["journalInfo"]["journal"]["title"])
                    .or_else(|| string(&r["bookOrReportDetails"]["publisher"])),
                year: string(&r["pubYear"]).and_then(|y| y.parse().ok()),
                abstract_text: string(&r["abstractText"]).map(plain),
                publication_types: strings(&r["pubTypeList"]["pubType"]),
                substances: r["chemicalList"]["chemical"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|c| string(&c["name"])).collect())
                    .unwrap_or_default(),
                cited_by: r["citedByCount"].as_u64().unwrap_or(0) as u32,
                is_open_access: yes(&r["isOpenAccess"]),
                in_pmc: yes(&r["inPMC"]),
                has_supplementary: yes(&r["hasSuppl"]),
                license: string(&r["license"]),
            })
        })
        .collect::<Vec<_>>();
    let next_cursor =
        string(&v["nextCursorMark"]).filter(|c| c != asked_with && !records.is_empty());
    Ok(SearchPage {
        hit_count,
        next_cursor,
        records,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    #[test]
    fn a_captured_page_is_read_field_by_field() {
        let page = parse(&fixture("europepmc_search_cdkl5.json"), "*").unwrap();
        assert!(page.hit_count > 700, "{}", page.hit_count);
        assert!(page.next_cursor.is_some());
        assert_eq!(page.records.len(), 2);
        let r = &page.records[0];
        assert_eq!(r.source, "MED");
        assert_eq!(r.pmid.map(|p| p.to_string()), Some(r.id.clone()));
        assert!(r.title.contains("CDKL5"), "{}", r.title);
        assert!(!r.title.contains('<'));
        assert!(r.year.is_some_and(|y| y > 2000));
        assert!(r.journal.is_some());
        assert!(!r.authors.is_empty());
        assert!(!r.publication_types.is_empty());
        assert!(r.abstract_text.as_deref().is_some_and(|a| a.len() > 100));
    }

    #[test]
    fn the_last_page_names_no_next_and_an_error_object_is_not_a_page() {
        let end = r#"{"hitCount":1,"nextCursorMark":"abc","resultList":{"result":[
            {"id":"PPR1","source":"PPR","title":"A <i>preprint</i>","hasSuppl":"Y",
             "chemicalList":{"chemical":[{"name":"Allopurinol"}]}},
            {"source":"MED"}]}}"#;
        let page = parse(end, "abc").unwrap();
        assert_eq!(page.next_cursor, None);
        assert_eq!(page.records.len(), 1, "a record without an id is not one");
        let r = &page.records[0];
        assert_eq!((r.pmid, r.title.as_str()), (None, "A preprint"));
        assert!(r.has_supplementary && !r.is_open_access);
        assert_eq!(r.substances, ["Allopurinol"]);

        let empty = r#"{"hitCount":0,"nextCursorMark":"x","resultList":{"result":[]}}"#;
        assert_eq!(parse(empty, "*").unwrap().next_cursor, None);
        assert!(parse(r#"{"errCode":400}"#, "*").is_err());
        assert!(parse(r#"{"hitCount":3}"#, "*").is_err());
        assert!(parse("<html>", "*").is_err());
    }

    #[test]
    fn the_url_encodes_the_query_and_the_cursor() {
        let u = url("TITLE_ABS:(\"CDKL5\")", "A+b=");
        assert!(u.contains("TITLE_ABS%3A%28%22CDKL5%22%29"), "{u}");
        assert!(u.ends_with("cursorMark=A%2Bb%3D"), "{u}");
    }
}
