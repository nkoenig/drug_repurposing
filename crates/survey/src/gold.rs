//! Scoring a survey reader against pieces a person read (`D-084`, `OQ-40`).
//!
//! The gold file lists pieces and, for each, every result a person found in
//! it. A reader's checked reading of a listed piece is scored finding by
//! finding. The score is what [`SurveyTrust`] is measured from; with no gold
//! piece read there is no score.
//!
//! [`SurveyTrust`]: dr_core::disease_model::SurveyTrust

use crate::{Effect, PaperPage};
use chrono::NaiveDate;
use dr_core::disease_model::SurveyTrustScore;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum GoldError {
    #[error("reading the gold set {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("the gold set {path} is not in the expected layout: {why}")]
    Layout { path: String, why: String },
    #[error("the gold set lists {paper}, piece {piece:?}, twice")]
    ListedTwice { paper: String, piece: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldFinding {
    pub intervention: String,
    pub effect: Effect,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldPiece {
    pub paper: String,
    pub piece: String,
    pub read_by: String,
    pub read_on: NaiveDate,
    pub findings: Vec<GoldFinding>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[allow(dead_code)]
    version: u32,
    pieces: Vec<GoldPiece>,
}

/// The hand-read pieces, and the hash of the file they came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldSet {
    pub pieces: Vec<GoldPiece>,
    pub sha256: String,
}

impl GoldSet {
    pub fn parse(text: &str, path: &str) -> Result<Self, GoldError> {
        let file: File = serde_yml::from_str(text).map_err(|e| GoldError::Layout {
            path: path.to_string(),
            why: e.to_string(),
        })?;
        let mut seen = BTreeMap::new();
        for p in &file.pieces {
            if seen
                .insert((p.paper.as_str(), p.piece.as_str()), ())
                .is_some()
            {
                return Err(GoldError::ListedTwice {
                    paper: p.paper.clone(),
                    piece: p.piece.clone(),
                });
            }
        }
        Ok(Self {
            pieces: file.pieces,
            sha256: dr_sources::figures::sha256_hex(text.as_bytes()),
        })
    }

    pub fn load(path: &Path) -> Result<Self, GoldError> {
        let shown = path.display().to_string();
        let text = std::fs::read_to_string(path).map_err(|source| GoldError::Io {
            path: shown.clone(),
            source,
        })?;
        Self::parse(&text, &shown)
    }
}

/// One finding a reader's reading holds on a gold piece, and whether the
/// person's reading holds it too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoredFinding {
    pub paper: String,
    pub piece: String,
    pub intervention: String,
    pub effect: Effect,
    pub correct: bool,
}

/// A reader's score, or why there is none.
#[derive(Debug, Clone, PartialEq)]
pub enum Scored {
    /// The gold set lists no piece. Nothing can be measured.
    EmptyGoldSet,
    /// Gold pieces exist and `reader` has not read every one: scoring a
    /// subset would let a reader skip the pieces it reads badly.
    NotAllRead { unread: Vec<(String, String)> },
    Score {
        score: SurveyTrustScore,
        findings: Vec<ScoredFinding>,
        /// Results a person found that the reader's reading does not hold.
        missed: usize,
    },
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Score `reader` over the gold pieces, reading its findings from `pages`.
pub fn score(gold: &GoldSet, pages: &[PaperPage], reader: &str, on: NaiveDate) -> Scored {
    if gold.pieces.is_empty() {
        return Scored::EmptyGoldSet;
    }
    let mut unread = Vec::new();
    let mut findings = Vec::new();
    let mut missed = 0;
    for g in &gold.pieces {
        let reading = pages
            .iter()
            .filter(|p| p.key == g.paper)
            .flat_map(|p| &p.pieces)
            .find(|p| p.label == g.piece)
            .and_then(|p| p.reading.as_ref())
            .filter(|r| r.reader == reader);
        let Some(reading) = reading else {
            unread.push((g.paper.clone(), g.piece.clone()));
            continue;
        };
        for f in &reading.findings {
            findings.push(ScoredFinding {
                paper: g.paper.clone(),
                piece: g.piece.clone(),
                intervention: f.intervention.clone(),
                effect: f.effect,
                correct: g
                    .findings
                    .iter()
                    .any(|h| same(&h.intervention, &f.intervention) && h.effect == f.effect),
            });
        }
        missed += g
            .findings
            .iter()
            .filter(|h| {
                !reading
                    .findings
                    .iter()
                    .any(|f| same(&h.intervention, &f.intervention) && h.effect == f.effect)
            })
            .count();
    }
    if !unread.is_empty() {
        return Scored::NotAllRead { unread };
    }
    Scored::Score {
        score: SurveyTrustScore {
            reader: reader.to_string(),
            gold_sha256: gold.sha256.clone(),
            pieces: gold.pieces.len(),
            proposed: findings.len(),
            correct: findings.iter().filter(|f| f.correct).count(),
            scored_on: on,
        },
        findings,
        missed,
    }
}
