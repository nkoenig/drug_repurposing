//! Lists of papers from the publication indexes a run can ask without a key
//! (`D-092`): PubMed and PMC through NCBI's E-utilities, Crossref and DOAJ.
//! Europe PMC ([`crate::europepmc::search`]) and PubTator
//! ([`crate::pubtator`]) have clients of their own.
//!
//! Each index answers a different question. PubMed searches titles and
//! abstracts of what MEDLINE indexes. PMC searches the body text of the
//! papers it holds. Crossref lists every registered DOI, including journals
//! PubMed does not index, and matches loosely. DOAJ lists open-access
//! journals. None of them is the literature, and a paper one lists is the
//! same paper another lists under a different identifier, so every record
//! carries all three identifiers it has.
//!
//! Measured 2026-12-17: OpenAlex, Semantic Scholar and CORE answer only with
//! an API key, bioRxiv has no keyword search (Europe PMC indexes its
//! preprints), and OpenAIRE's search was not wired.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum PaperListError {
    #[error("the answer is not JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the answer has no {0}")]
    Missing(&'static str),
    #[error("the index answered with an error: {0}")]
    Refused(String),
}

/// One paper as an index lists it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ListedPaper {
    pub pmid: Option<u32>,
    /// With its `PMC` prefix.
    pub pmcid: Option<String>,
    /// Lower case, without a resolver prefix.
    pub doi: Option<String>,
    pub title: String,
    pub authors: String,
    pub journal: Option<String>,
    pub year: Option<u16>,
    /// `None` when the index does not return one, which says nothing about
    /// whether the paper has one.
    pub abstract_text: Option<String>,
    pub publication_types: Vec<String>,
}

fn string(v: &Value) -> Option<String> {
    v.as_str()
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
}

/// A DOI in the one spelling records are compared by.
pub fn normal_doi(doi: &str) -> Option<String> {
    let d = doi.trim().to_lowercase();
    // Every prefix a register writes a DOI with. One missing spelling drops
    // the record: a DOI that does not normalise is no identifier at all, and
    // the row is dropped before any index's count sees it.
    let d = d
        .trim_start_matches("https://doi.org/")
        .trim_start_matches("http://doi.org/")
        .trim_start_matches("https://dx.doi.org/")
        .trim_start_matches("http://dx.doi.org/")
        .trim_start_matches("dx.doi.org/")
        .trim_start_matches("doi.org/")
        .trim_start_matches("doi:")
        .trim();
    d.starts_with("10.").then(|| d.to_string())
}

/// A PMCID in the one spelling records are compared by.
pub fn normal_pmcid(id: &str) -> Option<String> {
    let digits: String = id
        .trim()
        .trim_start_matches("pmc-id:")
        .trim()
        .trim_end_matches(';')
        .trim_start_matches("PMC")
        .trim_start_matches("pmc")
        .to_string();
    (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
        .then(|| format!("PMC{digits}"))
}

/// Markup some indexes leave in titles and abstracts.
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

fn year_in(text: &str) -> Option<u16> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|t| t.len() == 4)
        .filter_map(|t| t.parse::<u16>().ok())
        .find(|y| (1800..=2100).contains(y))
}

/// NCBI's E-utilities, for PubMed and PMC.
pub mod eutils {
    use super::*;

    pub const API_ROOT: &str = "https://eutils.ncbi.nlm.nih.gov/entrez/eutils";

    /// Which NCBI database is asked.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Db {
        PubMed,
        Pmc,
    }

    impl Db {
        pub const fn slug(self) -> &'static str {
            match self {
                Self::PubMed => "pubmed",
                Self::Pmc => "pmc",
            }
        }
    }

    /// Any of `phrases`, each quoted. `in_title_or_abstract` restricts the
    /// match to those fields; without it PMC matches the body text too.
    pub fn term(phrases: &[&str], in_title_or_abstract: bool) -> String {
        phrases
            .iter()
            .map(|p| {
                let p = p.replace('"', " ");
                if in_title_or_abstract {
                    format!("\"{p}\"[tiab]")
                } else {
                    format!("\"{p}\"")
                }
            })
            .collect::<Vec<_>>()
            .join(" OR ")
    }

    /// The ids matching `term`, most relevant first.
    pub fn search_url(db: Db, term: &str, start: usize, max: usize) -> String {
        format!(
            "{API_ROOT}/esearch.fcgi?db={}&term={}&retmode=json&sort=relevance&retstart={start}&retmax={max}",
            db.slug(),
            urlencoding::encode(term)
        )
    }

    /// The records for `ids`.
    pub fn summary_url(db: Db, ids: &[String]) -> String {
        format!(
            "{API_ROOT}/esummary.fcgi?db={}&id={}&retmode=json",
            db.slug(),
            ids.join(",")
        )
    }

    /// How many records match, and this page's ids.
    pub fn parse_search(body: &str) -> Result<(u64, Vec<String>), PaperListError> {
        let v: Value = serde_json::from_str(body)?;
        let r = &v["esearchresult"];
        if let Some(e) = string(&r["ERROR"]).or_else(|| string(&v["error"])) {
            return Err(PaperListError::Refused(e));
        }
        let count = string(&r["count"])
            .and_then(|c| c.parse().ok())
            .ok_or(PaperListError::Missing("esearchresult.count"))?;
        let ids = r["idlist"]
            .as_array()
            .ok_or(PaperListError::Missing("esearchresult.idlist"))?
            .iter()
            .filter_map(string)
            .collect();
        Ok((count, ids))
    }

    /// The records of a summary answer, in the order the answer lists them.
    pub fn parse_summary(body: &str) -> Result<Vec<ListedPaper>, PaperListError> {
        let v: Value = serde_json::from_str(body)?;
        if let Some(e) = string(&v["error"]) {
            return Err(PaperListError::Refused(e));
        }
        let result = &v["result"];
        let uids = result["uids"]
            .as_array()
            .ok_or(PaperListError::Missing("result.uids"))?;
        let mut out = Vec::new();
        for uid in uids.iter().filter_map(string) {
            let r = &result[&uid];
            let Some(title) = string(&r["title"]).map(plain) else {
                continue;
            };
            let mut paper = ListedPaper {
                title,
                authors: r["authors"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| string(&x["name"]))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default(),
                journal: string(&r["fulljournalname"]).or_else(|| string(&r["source"])),
                year: string(&r["pubdate"]).and_then(|d| year_in(&d)),
                publication_types: r["pubtype"]
                    .as_array()
                    .map(|a| a.iter().filter_map(string).collect())
                    .unwrap_or_default(),
                ..ListedPaper::default()
            };
            for id in r["articleids"].as_array().into_iter().flatten() {
                let (Some(kind), Some(value)) = (string(&id["idtype"]), string(&id["value"]))
                else {
                    continue;
                };
                match kind.as_str() {
                    "pubmed" | "pmid" => paper.pmid = value.parse().ok().filter(|p| *p > 0),
                    "pmc" | "pmcid" if paper.pmcid.is_none() => paper.pmcid = normal_pmcid(&value),
                    "doi" => paper.doi = normal_doi(&value),
                    _ => {}
                }
            }
            out.push(paper);
        }
        Ok(out)
    }
}

/// Crossref's register of DOIs.
pub mod crossref {
    use super::*;

    pub const API_ROOT: &str = "https://api.crossref.org";

    /// Journal articles matching `words`, most relevant first. Crossref
    /// matches any of the words anywhere in the record, so a caller checks
    /// each record's title and abstract itself.
    pub fn url(words: &str, offset: usize, rows: usize) -> String {
        format!(
            "{API_ROOT}/works?query.bibliographic={}&filter=type:journal-article&rows={rows}&offset={offset}\
             &select=DOI,title,author,container-title,issued,type,abstract",
            urlencoding::encode(words)
        )
    }

    pub fn parse(body: &str) -> Result<(u64, Vec<ListedPaper>), PaperListError> {
        let v: Value = serde_json::from_str(body)?;
        if string(&v["status"]).as_deref() != Some("ok") {
            return Err(PaperListError::Refused(
                string(&v["message"][0]["message"]).unwrap_or_else(|| "status not ok".into()),
            ));
        }
        let m = &v["message"];
        let total = m["total-results"]
            .as_u64()
            .ok_or(PaperListError::Missing("message.total-results"))?;
        let items = m["items"]
            .as_array()
            .ok_or(PaperListError::Missing("message.items"))?;
        let papers = items
            .iter()
            .filter_map(|r| {
                Some(ListedPaper {
                    doi: Some(normal_doi(&string(&r["DOI"])?)?),
                    title: plain(string(&r["title"][0])?),
                    authors: r["author"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| match (string(&x["family"]), string(&x["given"])) {
                                    (Some(f), Some(g)) => Some(format!("{f} {g}")),
                                    (Some(f), None) => Some(f),
                                    _ => string(&x["name"]),
                                })
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default(),
                    journal: string(&r["container-title"][0]),
                    year: r["issued"]["date-parts"][0][0]
                        .as_u64()
                        .and_then(|y| u16::try_from(y).ok()),
                    abstract_text: string(&r["abstract"]).map(plain),
                    publication_types: string(&r["type"]).into_iter().collect(),
                    ..ListedPaper::default()
                })
            })
            .collect();
        Ok((total, papers))
    }
}

/// The Directory of Open Access Journals.
pub mod doaj {
    use super::*;

    pub const API_ROOT: &str = "https://doaj.org/api";
    /// DOAJ's largest page.
    pub const MAX_PAGE: usize = 100;

    /// Articles naming any of `phrases` in the title or abstract.
    pub fn url(phrases: &[&str], page: usize, size: usize) -> String {
        let q = phrases
            .iter()
            .map(|p| {
                let p = p.replace('"', " ");
                format!("bibjson.title:\"{p}\" OR bibjson.abstract:\"{p}\"")
            })
            .collect::<Vec<_>>()
            .join(" OR ");
        format!(
            "{API_ROOT}/search/articles/{}?page={page}&pageSize={size}",
            urlencoding::encode(&q)
        )
    }

    pub fn parse(body: &str) -> Result<(u64, Vec<ListedPaper>), PaperListError> {
        let v: Value = serde_json::from_str(body)?;
        if let Some(e) = string(&v["error"]) {
            return Err(PaperListError::Refused(e));
        }
        let total = v["total"]
            .as_u64()
            .ok_or(PaperListError::Missing("total"))?;
        let results = v["results"]
            .as_array()
            .ok_or(PaperListError::Missing("results"))?;
        let papers = results
            .iter()
            .filter_map(|r| {
                let b = &r["bibjson"];
                let mut authors: Vec<String> = Vec::new();
                for a in b["author"].as_array().into_iter().flatten() {
                    if let Some(n) = string(&a["name"])
                        && !authors.contains(&n)
                    {
                        authors.push(n);
                    }
                }
                Some(ListedPaper {
                    doi: b["identifier"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|i| string(&i["type"]).as_deref() == Some("doi"))
                        .find_map(|i| normal_doi(&string(&i["id"])?)),
                    title: plain(string(&b["title"])?),
                    authors: authors.join(", "),
                    journal: string(&b["journal"]["title"]),
                    year: string(&b["year"]).and_then(|y| y.parse().ok()),
                    abstract_text: string(&b["abstract"]).map(plain),
                    ..ListedPaper::default()
                })
            })
            .collect();
        Ok((total, papers))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    #[test]
    fn a_pubmed_search_and_its_summary_are_read_from_captured_answers() {
        let (count, ids) = eutils::parse_search(&fixture("paperlist_pubmed_esearch.json")).unwrap();
        assert!(count > 700, "{count}");
        assert_eq!(ids.len(), 2);
        let papers = eutils::parse_summary(&fixture("paperlist_pubmed_esummary.json")).unwrap();
        assert_eq!(papers.len(), 2);
        let utrophin = &papers[1];
        assert_eq!(utrophin.pmid, Some(22028826));
        assert_eq!(utrophin.pmcid.as_deref(), Some("PMC3197614"));
        assert_eq!(
            utrophin.doi.as_deref(),
            Some("10.1371/journal.pone.0026169")
        );
        assert_eq!(utrophin.year, Some(2011));
        assert!(utrophin.title.contains("utrophin"));
        assert!(utrophin.authors.contains(", "));
        assert!(
            utrophin
                .publication_types
                .iter()
                .any(|t| t == "Journal Article")
        );
    }

    #[test]
    fn a_pmc_summary_names_the_pmid_under_its_own_key() {
        let papers = eutils::parse_summary(&fixture("paperlist_pmc_esummary.json")).unwrap();
        assert_eq!(papers.len(), 2);
        assert_eq!(papers[0].pmid, Some(36109452));
        assert_eq!(papers[0].pmcid.as_deref(), Some("PMC9723029"));
        assert!(
            papers[0]
                .doi
                .as_deref()
                .is_some_and(|d| d.starts_with("10."))
        );
    }

    #[test]
    fn crossref_and_doaj_records_carry_a_doi_and_no_pmid() {
        let (total, papers) = crossref::parse(&fixture("paperlist_crossref.json")).unwrap();
        assert!(total > 2);
        assert_eq!(papers.len(), 2);
        assert_eq!(papers[1].doi.as_deref(), Some("10.1038/s41598-022-13364-1"));
        assert_eq!(papers[1].year, Some(2022));
        assert!(papers[1].authors.starts_with("Varela Tatiana"));
        assert_eq!(papers[1].pmid, None);

        let (total, papers) = doaj::parse(&fixture("paperlist_doaj.json")).unwrap();
        assert!(total > 100);
        assert_eq!(papers.len(), 2);
        assert!(
            papers[0]
                .doi
                .as_deref()
                .is_some_and(|d| d.starts_with("10."))
        );
        assert!(papers[0].abstract_text.is_some());
        assert_eq!(papers[0].journal.as_deref(), Some("Frontiers in Neurology"));
    }

    #[test]
    fn an_error_answer_is_an_error_and_never_an_empty_list() {
        assert!(eutils::parse_search(r#"{"esearchresult":{"ERROR":"bad term"}}"#).is_err());
        assert!(eutils::parse_search(r#"{"esearchresult":{}}"#).is_err());
        assert!(eutils::parse_summary(r#"{"error":"too many"}"#).is_err());
        assert!(eutils::parse_summary("<html>").is_err());
        assert!(crossref::parse(r#"{"status":"failed","message":[{"message":"no"}]}"#).is_err());
        assert!(crossref::parse(r#"{"status":"ok","message":{}}"#).is_err());
        assert!(doaj::parse(r#"{"error":"bad query"}"#).is_err());
        assert!(doaj::parse(r#"{"total":1}"#).is_err());
    }

    #[test]
    fn identifiers_are_compared_in_one_spelling() {
        assert_eq!(
            normal_doi("https://doi.org/10.1038/S41598").as_deref(),
            Some("10.1038/s41598")
        );
        assert_eq!(normal_doi("not a doi"), None);
        assert_eq!(
            normal_pmcid("pmc-id: PMC3197614;").as_deref(),
            Some("PMC3197614")
        );
        assert_eq!(normal_pmcid("9723029").as_deref(), Some("PMC9723029"));
        assert_eq!(normal_pmcid("PMC"), None);
    }

    #[test]
    fn urls_quote_each_phrase_and_say_where_to_look() {
        let t = eutils::term(&["CDKL5", "STK9"], true);
        assert_eq!(t, "\"CDKL5\"[tiab] OR \"STK9\"[tiab]");
        assert_eq!(eutils::term(&["CDKL5"], false), "\"CDKL5\"");
        let u = eutils::search_url(eutils::Db::Pmc, &t, 0, 50);
        assert!(u.contains("db=pmc") && u.contains("retmax=50"), "{u}");
        assert!(
            eutils::summary_url(eutils::Db::PubMed, &["1".into(), "2".into()])
                .ends_with("id=1,2&retmode=json")
        );
        assert!(crossref::url("CDKL5 deficiency", 0, 20).contains("type:journal-article"));
        assert!(doaj::url(&["CDKL5"], 1, 20).contains("bibjson.title"));
    }
}
