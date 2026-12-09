//! Listing every paper Europe PMC returns for a topic.

use crate::{Access, Mention, PaperRow, Scope, Survey, Topic, names};
use dr_core::provenance::DbSource;
use dr_sources::cache::CacheKey;
use dr_sources::europepmc::EuropePmcError;
use dr_sources::europepmc::search::{self, SearchRecord};
use dr_sources::hgnc;
use dr_sources::http::{FetchError, Fetcher};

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
}

pub fn source() -> DbSource {
    DbSource::Other("europepmc-search".into())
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

fn row(r: SearchRecord, topic: &Topic) -> PaperRow {
    let phrases = topic.phrases();
    let in_text = |t: &str| phrases.iter().any(|p| names(t, p));
    let mention = if in_text(&r.title) {
        Mention::Title
    } else if r.abstract_text.as_deref().is_some_and(in_text) {
        Mention::Abstract
    } else {
        Mention::Elsewhere
    };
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
        doi: r.doi,
        title: r.title,
        authors: r.authors,
        journal: r.journal,
        year: r.year,
        kinds: r.publication_types,
        substances: r.substances,
        cited_by: r.cited_by,
        mention,
        access,
        has_supplementary: r.has_supplementary,
        abstract_text: r.abstract_text,
        counts: None,
    }
}

/// List up to `limit` papers for `topic`, in Europe PMC's relevance order.
///
/// `earlier` is the survey this replaces, if any: a paper it had fetched
/// keeps its counts, so searching again does not forget what was read.
pub async fn search(
    fetcher: &Fetcher,
    topic: &Topic,
    limit: usize,
    earlier: Option<&Survey>,
) -> Result<Survey, SearchError> {
    if topic.phrases().is_empty() {
        return Err(SearchError::Empty);
    }
    let query = topic.query();
    let mut cursor = "*".to_string();
    let mut papers: Vec<PaperRow> = Vec::new();
    let mut hit_count = 0;
    let mut searched_on = None;
    while papers.len() < limit {
        let key = CacheKey::today(source(), search::url(&query, &cursor));
        let hit = fetcher.get(&key).await?;
        searched_on.get_or_insert(key.date);
        let page = search::parse(&hit.body, &cursor)?;
        hit_count = page.hit_count;
        for r in page.records {
            let mut row = row(r, topic);
            // One paper can be returned as its PubMed record and its preprint;
            // a repeated key is the same record on a second page.
            if papers.iter().any(|p| p.key == row.key) {
                continue;
            }
            row.counts = earlier
                .and_then(|e| e.row(&row.key))
                .and_then(|e| e.counts.clone());
            papers.push(row);
        }
        match page.next_cursor {
            Some(next) => cursor = next,
            None => break,
        }
    }
    papers.truncate(limit);
    Ok(Survey {
        topic: topic.clone(),
        query,
        searched_on: searched_on.unwrap_or_else(|| CacheKey::today(source(), "").date),
        hit_count,
        papers,
    })
}
