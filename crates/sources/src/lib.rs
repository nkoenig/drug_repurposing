//! Typed clients for external biomedical sources.
//!
//! Two rules shape every module here:
//!
//! 1. **Nothing is retrieved without its query date.** [`cache::Cache`] returns
//!    the payload and its [`dr_core::Provenance`] together, so a response
//!    cannot be held without the record of where and when it came from
//!    (invariant 4).
//! 2. **A retrieval is a `Database` claim, never a `Primary` one.** Reaching a
//!    citation is a separate, explicit step. Where a source reports support
//!    counts rather than identifiers — as PubTator's relations endpoint does —
//!    the type refuses to pretend otherwise.
//!
//! URL construction and response parsing are kept separate from transport so
//! the whole surface is testable without network access.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod alphafold;
pub mod anthropic;
pub mod article;
pub mod bioc;
pub mod cache;
pub mod ema;
pub mod ensembl;
pub mod europepmc;
pub mod figures;
pub mod foldseek;
pub mod free_copy;
pub mod gtex;
pub mod hgnc;
pub mod http;
pub mod l1000_cells;
pub mod label_peak;
pub mod lincs;
pub mod local_model;
pub mod openfda;
pub mod opentargets;
pub mod paper_lists;
pub mod paralog_redundancy;
pub mod pdftotext;
pub mod pmc_oa;
pub mod pubtator;
pub mod reader;
pub mod sheets;
pub mod tm_align;
pub mod uniprot;
pub mod unpaywall;

#[cfg(test)]
mod test_support;

pub use cache::{Cache, CacheKey, CachedResponse};
pub use http::{FailedRequest, FailureKind, FailureLog, Fetcher, TrafficCounts};
