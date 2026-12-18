//! Listing the papers the publication indexes return for a topic (`D-092`).
//!
//! Six indexes are asked: Europe PMC, PubMed, PMC, PubTator, Crossref and
//! DOAJ. One paper is one row however many indexes list it, matched by PMID,
//! PMCID or DOI, and the row says which indexes listed it. An index that
//! could not be asked is reported as that and never as an index that found
//! nothing (`D-023`).

use crate::{
    Access, Index, IndexReport, IndexState, Mention, PaperRow, Scope, Survey, Topic, names,
};
use dr_core::provenance::DbSource;
use dr_sources::cache::CacheKey;
use dr_sources::europepmc::EuropePmcError;
use dr_sources::europepmc::search::{self, SearchRecord};
use dr_sources::hgnc;
use dr_sources::http::{FetchError, Fetcher};
use dr_sources::paper_lists::{self, ListedPaper, crossref, doaj, eutils};
use dr_sources::pubtator;

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("Europe PMC's answer could not be read: {0}")]
    EuropePmc(#[from] EuropePmcError),
    #[error("HGNC's answer could not be read: {0}")]
    Hgnc(String),
    #[error(
        "HGNC has no gene with the approved symbol {0:?}; check the spelling, or search with the names you type"
    )]
    UnknownGene(String),
    #[error("nothing to search for: the topic names no gene and no disease")]
    Empty,
    #[error("no index could be asked: {0}")]
    EveryIndexFailed(String),
}

pub fn source() -> DbSource {
    DbSource::Other("europepmc-search".into())
}

/// What a run's papers are read about: the case's gene as a topic, and the
/// genes whose amounts are wanted, which are that gene and every target, each
/// once and in the order given (`D-092`). Engine L and the survey both build
/// theirs here, so a piece both read is put to the model as one question.
///
/// When HGNC has no record the topic carries the symbol alone.
pub async fn asking(
    fetcher: &Fetcher,
    gene: &str,
    disease: &str,
    targets: impl IntoIterator<Item = String>,
) -> (Topic, Vec<String>) {
    let disease = Some(disease.trim().to_string()).filter(|d| !d.is_empty());
    let topic = match topic_from_hgnc(fetcher, gene, disease.clone(), Scope::TitleOrAbstract).await
    {
        Ok(topic) => topic,
        Err(_) => Topic {
            gene: gene.trim().to_string(),
            names: vec![gene.trim().to_string()],
            disease,
            scope: Scope::TitleOrAbstract,
        },
    };
    let mut genes = vec![topic.gene.clone()];
    for t in targets {
        let t = t.trim().to_string();
        if !t.is_empty() && !genes.iter().any(|g| g.eq_ignore_ascii_case(&t)) {
            genes.push(t);
        }
    }
    (topic, genes)
}

/// The cache source a list from `index` is kept under.
pub fn source_of(index: Index) -> DbSource {
    match index {
        Index::EuropePmc => source(),
        Index::PubMed => DbSource::Other("pubmed-search".into()),
        Index::Pmc => DbSource::Other("pmc-search".into()),
        Index::PubTator => DbSource::PubTator,
        Index::Crossref => DbSource::Other("crossref-search".into()),
        Index::Doaj => DbSource::Other("doaj-search".into()),
    }
}

/// A topic for `symbol` with every name HGNC records for it: the approved
/// symbol, earlier symbols, aliases and the approved name.
///
/// A paper written before a rename uses the old symbol (invariant 3), and a
/// search on the current one alone does not find it.
pub async fn topic_from_hgnc(
    fetcher: &Fetcher,
    symbol: &str,
    disease: Option<String>,
    scope: Scope,
) -> Result<Topic, SearchError> {
    let symbol = symbol.trim();
    let key = CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol(symbol));
    let body = fetcher.get(&key).await?.body;
    let docs = hgnc::parse_fetch(&body).map_err(|e| SearchError::Hgnc(e.to_string()))?;
    let doc = docs
        .into_iter()
        .next()
        .ok_or_else(|| SearchError::UnknownGene(symbol.to_string()))?;
    let mut all = vec![doc.symbol.clone()];
    for n in doc
        .prev_symbol
        .iter()
        .chain(&doc.alias_symbol)
        .chain(std::iter::once(&doc.name))
    {
        let n = n.trim();
        if !n.is_empty() && !all.iter().any(|a| a.eq_ignore_ascii_case(n)) {
            all.push(n.to_string());
        }
    }
    Ok(Topic {
        gene: doc.symbol,
        names: all,
        disease: disease
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty()),
        scope,
    })
}

fn mention(title: &str, abstract_text: Option<&str>, topic: &Topic) -> Mention {
    let phrases = topic.phrases();
    let in_text = |t: &str| phrases.iter().any(|p| names(t, p));
    if in_text(title) {
        Mention::Title
    } else if abstract_text.is_some_and(in_text) {
        Mention::Abstract
    } else {
        Mention::Elsewhere
    }
}

fn row(r: SearchRecord, topic: &Topic) -> PaperRow {
    let access = match (&r.pmcid, r.is_open_access) {
        (Some(_), true) => Access::Open,
        (Some(_), false) => Access::InPmc,
        (None, _) => Access::AbstractOnly,
    };
    PaperRow {
        key: match r.pmid {
            Some(p) => format!("PMID:{p}"),
            None => format!("{}:{}", r.source, r.id),
        },
        pmid: r.pmid,
        pmcid: r.pmcid,
        doi: r.doi.as_deref().and_then(paper_lists::normal_doi),
        mention: mention(&r.title, r.abstract_text.as_deref(), topic),
        title: r.title,
        authors: r.authors,
        journal: r.journal,
        year: r.year,
        kinds: r.publication_types,
        substances: r.substances,
        cited_by: r.cited_by,
        access,
        has_supplementary: r.has_supplementary,
        abstract_text: r.abstract_text,
        counts: None,
        listed_by: vec![Index::EuropePmc],
        wanted_for: Vec::new(),
    }
}

/// A row for a paper an index other than Europe PMC listed. `None` when the
/// record carries no identifier to know the paper by.
fn listed_row(p: ListedPaper, index: Index, topic: &Topic) -> Option<PaperRow> {
    let key = match (&p.pmid, &p.pmcid, &p.doi) {
        (Some(pmid), _, _) => format!("PMID:{pmid}"),
        (None, Some(pmcid), _) => format!("PMC:{pmcid}"),
        (None, None, Some(doi)) => format!("DOI:{doi}"),
        (None, None, None) => return None,
    };
    Some(PaperRow {
        key,
        mention: mention(&p.title, p.abstract_text.as_deref(), topic),
        // Whether PMC's copy is open is not something these indexes say; the
        // fetch finds out.
        access: if p.pmcid.is_some() {
            Access::InPmc
        } else {
            Access::AbstractOnly
        },
        pmid: p.pmid,
        pmcid: p.pmcid,
        doi: p.doi,
        title: p.title,
        authors: p.authors,
        journal: p.journal,
        year: p.year,
        kinds: p.publication_types,
        substances: Vec::new(),
        cited_by: 0,
        has_supplementary: false,
        abstract_text: p.abstract_text,
        counts: None,
        listed_by: vec![index],
        wanted_for: Vec::new(),
    })
}

/// Whether two rows are one paper: any identifier both carry and agree on.
fn same_paper(a: &PaperRow, b: &PaperRow) -> bool {
    let both = |x: &Option<String>, y: &Option<String>| match (x, y) {
        (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
        _ => false,
    };
    (a.pmid.is_some() && a.pmid == b.pmid) || both(&a.pmcid, &b.pmcid) || both(&a.doi, &b.doi)
}

/// Add `new` to `papers`, or fold it into the row that is the same paper.
///
/// Folding can give a row an identifier it lacked, and that identifier may be
/// the one another row is keyed by: PMC lists a paper with a PMCID and no
/// PMID, Crossref lists it by DOI alone, and the two rows share nothing until
/// a third index returns both. "Is the same paper" is therefore not
/// transitive as the rows stand, and taking the first match alone left the
/// list reporting two papers where there is one.
pub fn merge(papers: &mut Vec<PaperRow>, new: PaperRow) {
    let Some(mut at) = papers.iter().position(|p| same_paper(p, &new)) else {
        papers.push(new);
        return;
    };
    fold_into(&mut papers[at], new);
    while let Some(other) =
        (0..papers.len()).find(|&j| j != at && same_paper(&papers[j], &papers[at]))
    {
        let row = papers.remove(other);
        if other < at {
            at -= 1;
        }
        fold_into(&mut papers[at], row);
    }
}

/// Fold `new`'s fields into `have`, which is the same paper.
fn fold_into(have: &mut PaperRow, new: PaperRow) {
    for index in new.listed_by {
        if !have.listed_by.contains(&index) {
            have.listed_by.push(index);
        }
    }
    for want in new.wanted_for {
        if !have.wanted_for.contains(&want) {
            have.wanted_for.push(want);
        }
    }
    // A PMID names a paper better than a DOI does, so a row first listed by
    // DOI takes the PMID's key once an index supplies one.
    if have.pmid.is_none()
        && let Some(pmid) = new.pmid
    {
        have.pmid = Some(pmid);
        have.key = format!("PMID:{pmid}");
    }
    if have.pmcid.is_none() && new.pmcid.is_some() {
        have.pmcid = new.pmcid;
        if have.access == Access::AbstractOnly {
            have.access = new.access;
        }
    }
    have.doi = have.doi.take().or(new.doi);
    have.journal = have.journal.take().or(new.journal);
    have.year = have.year.or(new.year);
    if have.authors.is_empty() {
        have.authors = new.authors;
    }
    if have.abstract_text.is_none() && new.abstract_text.is_some() {
        have.abstract_text = new.abstract_text;
        have.mention = have.mention.min(new.mention);
    }
    if have.kinds.is_empty() {
        have.kinds = new.kinds;
    }
}

/// What one index returned: how many records match there, and up to `limit`
/// of them.
struct Listed {
    matching: u64,
    rows: Vec<PaperRow>,
    query: String,
}

type ListResult = Result<Listed, String>;

async fn europe_pmc(fetcher: &Fetcher, topic: &Topic, limit: usize) -> ListResult {
    let query = topic.query();
    let mut cursor = "*".to_string();
    let mut rows: Vec<PaperRow> = Vec::new();
    let mut matching = 0;
    while rows.len() < limit {
        let key = CacheKey::today(source(), search::url(&query, &cursor));
        let hit = fetcher.get(&key).await.map_err(|e| e.to_string())?;
        let page = search::parse(&hit.body, &cursor).map_err(|e| e.to_string())?;
        matching = page.hit_count;
        for r in page.records {
            let row = row(r, topic);
            // One paper can be returned as its PubMed record and its preprint;
            // a repeated key is the same record on a second page.
            if !rows.iter().any(|p| p.key == row.key) {
                rows.push(row);
            }
        }
        match page.next_cursor {
            Some(next) => cursor = next,
            None => break,
        }
    }
    rows.truncate(limit);
    Ok(Listed {
        matching,
        rows,
        query,
    })
}

/// Ids per summary request. NCBI accepts a few hundred in a URL.
const SUMMARY_BATCH: usize = 100;

async fn ncbi(fetcher: &Fetcher, db: eutils::Db, topic: &Topic, limit: usize) -> ListResult {
    let index = match db {
        eutils::Db::PubMed => Index::PubMed,
        eutils::Db::Pmc => Index::Pmc,
    };
    let term = eutils::term(&topic.phrases(), topic.scope == Scope::TitleOrAbstract);
    let key = CacheKey::today(source_of(index), eutils::search_url(db, &term, 0, limit));
    let body = fetcher.get(&key).await.map_err(|e| e.to_string())?.body;
    let (matching, ids) = eutils::parse_search(&body).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for batch in ids.chunks(SUMMARY_BATCH) {
        let key = CacheKey::today(source_of(index), eutils::summary_url(db, batch));
        let body = fetcher.get(&key).await.map_err(|e| e.to_string())?.body;
        let papers = eutils::parse_summary(&body).map_err(|e| e.to_string())?;
        rows.extend(papers.into_iter().filter_map(|p| {
            let mut row = listed_row(p, index, topic)?;
            // NCBI matched the title or abstract and returns no abstract to
            // check it against, so a miss in the title is taken as the
            // abstract on the index's word.
            if topic.scope == Scope::TitleOrAbstract && row.mention == Mention::Elsewhere {
                row.mention = Mention::Abstract;
            }
            Some(row)
        }));
    }
    Ok(Listed {
        matching,
        rows,
        query: term,
    })
}

/// PubTator returns ten records a page; this many pages are asked at most.
const PUBTATOR_PAGES: u32 = 5;

async fn pubtator_list(fetcher: &Fetcher, topic: &Topic, limit: usize) -> ListResult {
    let query = topic
        .phrases()
        .iter()
        .map(|p| format!("\"{}\"", p.replace('"', " ")))
        .collect::<Vec<_>>()
        .join(" OR ");
    let mut rows = Vec::new();
    let mut matching = 0;
    for page in 1..=PUBTATOR_PAGES {
        if rows.len() >= limit {
            break;
        }
        let key = CacheKey::today(
            DbSource::PubTator,
            pubtator::urls::search(&query, Some(page)),
        );
        let body = fetcher.get(&key).await.map_err(|e| e.to_string())?.body;
        let answer = pubtator::parse_search(&body).map_err(|e| e.to_string())?;
        matching = u64::from(answer.count);
        let last = answer.results.is_empty() || page >= answer.total_pages;
        for h in answer.results {
            let listed = ListedPaper {
                pmid: Some(h.pmid.get()),
                pmcid: h.pmcid.as_deref().and_then(paper_lists::normal_pmcid),
                doi: h.doi.as_deref().and_then(paper_lists::normal_doi),
                title: h.title,
                authors: h.authors.join(", "),
                journal: Some(h.journal).filter(|j| !j.is_empty()),
                year: h
                    .date
                    .as_deref()
                    .and_then(|d| d.get(..4))
                    .and_then(|y| y.parse().ok()),
                ..ListedPaper::default()
            };
            rows.extend(listed_row(listed, Index::PubTator, topic));
        }
        if last {
            break;
        }
    }
    rows.truncate(limit);
    Ok(Listed {
        matching,
        rows,
        query,
    })
}

/// Crossref's and DOAJ's largest useful page here.
const DOI_INDEX_PAGE: usize = 100;

async fn crossref_list(fetcher: &Fetcher, topic: &Topic, limit: usize) -> ListResult {
    // Crossref matches words, not phrases: the gene's symbol and the disease
    // are the words that pick the topic out.
    let words = std::iter::once(topic.gene.as_str())
        .chain(topic.disease.as_deref())
        .collect::<Vec<_>>()
        .join(" ");
    let url = crossref::url(&words, 0, limit.min(DOI_INDEX_PAGE));
    let key = CacheKey::today(source_of(Index::Crossref), url);
    let body = fetcher.get(&key).await.map_err(|e| e.to_string())?.body;
    let (matching, papers) = crossref::parse(&body).map_err(|e| e.to_string())?;
    Ok(Listed {
        matching,
        rows: papers
            .into_iter()
            .filter_map(|p| listed_row(p, Index::Crossref, topic))
            .collect(),
        query: words,
    })
}

async fn doaj_list(fetcher: &Fetcher, topic: &Topic, limit: usize) -> ListResult {
    let url = doaj::url(
        &topic.phrases(),
        1,
        limit.min(DOI_INDEX_PAGE).min(doaj::MAX_PAGE),
    );
    let key = CacheKey::today(source_of(Index::Doaj), &url);
    let body = fetcher.get(&key).await.map_err(|e| e.to_string())?.body;
    let (matching, papers) = doaj::parse(&body).map_err(|e| e.to_string())?;
    Ok(Listed {
        matching,
        rows: papers
            .into_iter()
            .filter_map(|p| listed_row(p, Index::Doaj, topic))
            .collect(),
        query: url,
    })
}

/// List up to `limit` papers for `topic` from each of `indexes`, as one list
/// with one row per paper.
///
/// The list takes the indexes' own orders in turn: every index's first
/// paper, then every index's second. With the scope on titles and abstracts,
/// a Crossref or PubTator record whose title and returned abstract name none
/// of the topic's phrases is left out, because those two match more loosely
/// than that; the report counts how many each lost this way.
///
/// `earlier` is the survey this replaces, if any: a paper it had fetched
/// keeps its counts, so searching again does not forget what was read.
pub async fn search(
    fetcher: &Fetcher,
    topic: &Topic,
    limit: usize,
    earlier: Option<&Survey>,
    indexes: &[Index],
) -> Result<Survey, SearchError> {
    if topic.phrases().is_empty() {
        return Err(SearchError::Empty);
    }
    let mut reports: Vec<IndexReport> = Vec::new();
    let mut lists: Vec<Vec<PaperRow>> = Vec::new();
    let mut hit_count = 0;
    let mut failures: Vec<String> = Vec::new();
    for &index in indexes {
        let listed = match index {
            Index::EuropePmc => europe_pmc(fetcher, topic, limit).await,
            Index::PubMed => ncbi(fetcher, eutils::Db::PubMed, topic, limit).await,
            Index::Pmc => ncbi(fetcher, eutils::Db::Pmc, topic, limit).await,
            Index::PubTator => pubtator_list(fetcher, topic, limit).await,
            Index::Crossref => crossref_list(fetcher, topic, limit).await,
            Index::Doaj => doaj_list(fetcher, topic, limit).await,
        };
        match listed {
            Ok(l) => {
                if index == Index::EuropePmc {
                    hit_count = l.matching;
                }
                let returned = l.rows.len();
                let rows: Vec<PaperRow> = l
                    .rows
                    .into_iter()
                    .filter(|r| {
                        // Only the two indexes that match more loosely than
                        // the scope asked are checked here; the others
                        // applied the scope themselves.
                        !(matches!(index, Index::Crossref | Index::PubTator)
                            && topic.scope == Scope::TitleOrAbstract
                            && r.mention == Mention::Elsewhere)
                    })
                    .collect();
                reports.push(IndexReport {
                    index,
                    state: IndexState::Listed {
                        matching: l.matching,
                        returned,
                        off_topic: returned - rows.len(),
                        query: l.query,
                    },
                });
                lists.push(rows);
            }
            Err(why) => {
                failures.push(format!("{}: {why}", index.label()));
                reports.push(IndexReport {
                    index,
                    state: IndexState::Failed { why },
                });
            }
        }
    }
    if lists.is_empty() {
        return Err(SearchError::EveryIndexFailed(failures.join("; ")));
    }

    let mut papers: Vec<PaperRow> = Vec::new();
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut lists: Vec<_> = lists.into_iter().map(|l| l.into_iter()).collect();
    for _ in 0..longest {
        for list in &mut lists {
            if let Some(row) = list.next() {
                merge(&mut papers, row);
            }
        }
    }
    // What the limit cut off. Without it the only counts a reader has are
    // each index's own `returned`, which say nothing about the union.
    let dropped_by_the_limit = papers.len().saturating_sub(limit);
    papers.truncate(limit);
    for row in &mut papers {
        row.counts = earlier
            .and_then(|e| e.row(&row.key))
            .and_then(|e| e.counts.clone());
    }
    Ok(Survey {
        topic: topic.clone(),
        query: topic.query(),
        searched_on: CacheKey::today(source(), "").date,
        hit_count,
        dropped_by_the_limit,
        papers,
        indexes: reports,
        genes: earlier.map(|e| e.genes.clone()).unwrap_or_default(),
    })
}
