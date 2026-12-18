//! A person's verdict on an amount a model read in a paper (`D-081`,
//! `D-092`). A review is a record for the team: it fills no slot and changes
//! no run.

use crate::workspace::Workspace;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The person agrees with what the reader returned.
    Agree,
    Disagree,
}

/// One person's verdict on one reading, appended to the workspace's
/// `.dr-console/reviews/readings.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewRecord {
    pub recorded_at: DateTime<Utc>,
    pub pmid: u32,
    pub chemical: String,
    pub gene: String,
    pub sentence: String,
    pub reader: String,
    /// What the reader and verification returned, in words.
    pub outcome: String,
    pub quote: Option<String>,
    pub fold_change: Option<f64>,
    pub measurand: Option<String>,
    pub verdict: Verdict,
    pub note: String,
}

pub fn load_reviews(ws: &Workspace) -> Result<Vec<ReviewRecord>, String> {
    let path = ws.reviews_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .enumerate()
        .map(|(i, l)| {
            serde_json::from_str(l).map_err(|e| format!("{} line {}: {e}", path.display(), i + 1))
        })
        .collect()
}

pub fn append_review(ws: &Workspace, record: &ReviewRecord) -> Result<(), String> {
    use std::io::Write;
    let path = ws.reviews_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let line = serde_json::to_string(record).map_err(|e| e.to_string())?;
    writeln!(f, "{line}").map_err(|e| format!("{}: {e}", path.display()))
}

/// A review of `amount`, read in `piece` of the paper with `pmid`.
pub fn of_amount(
    pmid: u32,
    piece: &dr_survey::Piece,
    amount: &dr_survey::Amount,
    reader: &str,
    verdict: Verdict,
) -> ReviewRecord {
    let magnitude = amount
        .magnitude
        .as_ref()
        .and_then(serde_json::Number::as_f64);
    ReviewRecord {
        recorded_at: Utc::now(),
        pmid,
        chemical: amount.agent.clone(),
        gene: amount.gene.clone(),
        sentence: piece.label.clone(),
        reader: reader.to_string(),
        outcome: amount.describe(),
        quote: Some(amount.quote.clone()),
        fold_change: magnitude,
        measurand: None,
        verdict,
        note: String::new(),
    }
}
