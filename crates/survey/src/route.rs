//! Gathering what a survey's readings say about each compound, for the
//! disease-model route (`D-084`).
//!
//! Deterministic: it copies checked findings into
//! [`ModelResult`]s and groups them by the name the papers write. It decides
//! nothing; `dr_core::disease_model::DiseaseModelBuilder` does.

use crate::{Located, Mention, PaperPage, PaperRow};
use dr_core::disease_model::ModelResult;
use std::collections::{BTreeMap, BTreeSet};

/// Every compound the readings name, with its results.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gathered {
    /// Keyed by the name lower-cased, holding the name as first written.
    pub compounds: BTreeMap<String, (String, Vec<ModelResult>)>,
    /// Distinct interventions that are not compounds.
    pub not_compounds: usize,
    /// Papers with at least one piece read by a model.
    pub papers_read: usize,
}

pub fn gather(papers: &[(PaperRow, PaperPage)]) -> Gathered {
    let mut out = Gathered::default();
    let mut others = BTreeSet::new();
    for (row, page) in papers {
        if page.pieces.iter().any(|p| p.reading.is_some()) {
            out.papers_read += 1;
        }
        for piece in &page.pieces {
            let Some(reading) = &piece.reading else {
                continue;
            };
            for f in &reading.findings {
                let key = f.intervention.trim().to_lowercase();
                if !f.is_compound {
                    others.insert(key);
                    continue;
                }
                let result = ModelResult {
                    paper: row.key.clone(),
                    title: row.title.clone(),
                    pmid: row.pmid.map(u64::from),
                    pmcid: row.pmcid.clone(),
                    paper_names_the_disease: row.mention != Mention::Elsewhere,
                    piece: piece.label.clone(),
                    system: f.system.clone(),
                    readout: f.readout.clone(),
                    effect: f.effect,
                    value: f.value.clone(),
                    checked: f.located.describe(),
                    image_only: matches!(f.located, Located::ImageOnly { .. }),
                    in_a_disease_model: f.in_a_disease_model,
                    tissue: f.tissue,
                    reader: reading.reader.clone(),
                    fetched_on: page.fetched_on,
                };
                out.compounds
                    .entry(key)
                    .or_insert_with(|| (f.intervention.trim().to_string(), Vec::new()))
                    .1
                    .push(result);
            }
        }
    }
    out.not_compounds = others.len();
    out
}
