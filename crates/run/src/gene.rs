//! Resolving a gene symbol to an accession before a run starts (invariant 3).

use anyhow::Result;
use dr_core::GeneRef;
use dr_core::provenance::DbSource;
use dr_sources::Fetcher;
use dr_sources::cache::CacheKey;
use dr_sources::hgnc;

/// A symbol resolved through HGNC.
#[derive(Debug, Clone)]
pub struct ResolvedGene {
    pub gene: GeneRef,
    /// The approved symbol HGNC returned, which differs from the input when
    /// the input was a retired symbol.
    pub approved_symbol: String,
    /// True when the symbol matched only as a previous symbol. `ADSS` is
    /// ADSS2's old name and not ADSS1's, and a pre-2021 paper's spelling
    /// fails a modern lookup in a way that looks like absence (invariant 3).
    pub via_previous_symbol: bool,
    /// From HGNC's chromosomal location; decides the X-linked mosaicism check
    /// in Layer 1a.
    pub x_linked: bool,
    pub location: Option<String>,
}

/// Resolve `symbol` by approved symbol first and previous symbol second.
pub async fn resolve_gene(fetcher: &Fetcher, symbol: &str) -> Result<ResolvedGene> {
    let url = hgnc::urls::fetch_symbol(symbol);
    let resp = fetcher.get(&CacheKey::today(DbSource::Hgnc, &url)).await?;
    if let Some(doc) = hgnc::parse_fetch(&resp.body)?.into_iter().next() {
        return finish(doc, false);
    }
    let prev_url = hgnc::urls::fetch_prev_symbol(symbol);
    let prev = fetcher
        .get(&CacheKey::today(DbSource::Hgnc, &prev_url))
        .await?;
    if let Some(doc) = hgnc::parse_fetch(&prev.body)?.into_iter().next() {
        return finish(doc, true);
    }
    anyhow::bail!("could not resolve gene symbol {symbol:?} in HGNC")
}

fn finish(doc: hgnc::HgncDoc, via_previous_symbol: bool) -> Result<ResolvedGene> {
    Ok(ResolvedGene {
        gene: doc.to_gene_ref()?,
        approved_symbol: doc.symbol.clone(),
        via_previous_symbol,
        x_linked: doc.is_x_linked(),
        location: doc.location.clone(),
    })
}
