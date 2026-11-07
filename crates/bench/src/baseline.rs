//! Baseline arms: what a knowledge graph says about the same pairs.
//!
//! Two arms, both `Provenance::Computed`-tier at best and both structurally
//! barred from filling Slot 2 (`D-007`, `D-016`):
//!
//! - **TxGNN** — the runs already on disk under `txgnn/`. §7 asks that these be
//!   filed as benchmark entries #1 and #2 with "verdict = miss (expected)", so
//!   the arm reads the real prediction CSVs rather than restating their summary.
//! - **MATRIX** — Every Cure's 39.5M drug×disease scores (`D-003`). The scores
//!   ship as 11 Parquet shards; the harness reads a tidy CSV extract of just
//!   the benchmark's pairs, because the whole table is ~3.8 GB and the join is
//!   the only part that matters.
//!
//! A baseline that does not cover a pair yields `None`. It never yields a
//! default rank: "the baseline ranked this last" and "the baseline never scored
//! this" are different claims, and conflating them would manufacture a
//! differentiating result.
//!
//! # The column trap in `matrix-scores`
//!
//! The scores table carries both `rank_drug` and `rank_disease`, and the names
//! invite exactly the wrong choice. Measured on the real table 2026-10-22, for
//! `MONDO:0100039` (1,748 scored drugs):
//!
//! - `rank_drug` runs 1..1,748 — **the rank of each drug for this disease**,
//!   which is what a repurposing baseline means.
//! - `rank_disease` runs 1,363..18,925 — the rank of this *disease* for that
//!   drug, across the 24,371 diseases.
//!
//! So the extract must supply `rank_drug`. Reading `rank_disease` instead
//! silently produces four-figure "ranks" that make every baseline look buried
//! and every result look differentiating.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum BaselineError {
    #[error("reading baseline file at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("parsing TxGNN CSV at {path}: {source}")]
    Txgnn {
        path: String,
        #[source]
        source: dr_layer2::kg_prior::KgPriorError,
    },
    #[error("MATRIX extract {path} is missing required column {column:?}")]
    MissingColumn { path: String, column: String },
    #[error("MATRIX extract {path} has a malformed row at line {line}: {reason}")]
    MalformedRow {
        path: String,
        line: usize,
        reason: String,
    },
}

/// Where a baseline placed one (drug, disease) pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselineRank {
    /// Which arm, e.g. `"txgnn:indication"` or `"matrix"`.
    pub arm: String,
    /// 1-based rank among the drugs the arm scored for this disease.
    pub rank: usize,
    /// How many drugs the arm scored, when known.
    #[serde(default)]
    pub of_total: Option<usize>,
    /// Percentile as the source reports it (TxGNN: 100.0 is best).
    #[serde(default)]
    pub percentile: Option<f64>,
}

impl BaselineRank {
    /// Whether the baseline buried this pair outside its top `k`.
    ///
    /// This is the predicate behind [`crate::metrics::DifferentiatingPair`].
    pub fn is_poorly_ranked(&self, top_k: usize) -> bool {
        self.rank > top_k
    }

    /// Fraction of scored drugs ranked at or above this one, when the total is
    /// known. Lets a reader compare arms whose candidate pools differ in size.
    pub fn quantile(&self) -> Option<f64> {
        let total = self.of_total?;
        if total == 0 {
            return None;
        }
        Some(self.rank as f64 / total as f64)
    }
}

/// A TxGNN prediction file for one disease node, indexed by drug name.
#[derive(Debug, Clone)]
pub struct TxgnnArm {
    arm: String,
    of_total: usize,
    by_drug: BTreeMap<String, (usize, f64)>,
}

impl TxgnnArm {
    /// Load one `txgnn/` prediction CSV (`rank,drug_id,drug,score,percentile`).
    ///
    /// `arm` names the relation the file scored, e.g. `"txgnn:indication"`.
    pub fn load(path: impl AsRef<Path>, arm: impl Into<String>) -> Result<Self, BaselineError> {
        let p = path.as_ref();
        let text = std::fs::read_to_string(p).map_err(|source| BaselineError::Io {
            path: p.display().to_string(),
            source,
        })?;
        let rows =
            dr_layer2::kg_prior::parse_txgnn_csv(&text).map_err(|source| BaselineError::Txgnn {
                path: p.display().to_string(),
                source,
            })?;

        let mut by_drug = BTreeMap::new();
        for row in &rows {
            by_drug.insert(normalize(&row.drug), (row.rank, row.percentile));
        }
        Ok(Self {
            arm: arm.into(),
            of_total: rows.len(),
            by_drug,
        })
    }

    pub fn arm(&self) -> &str {
        &self.arm
    }

    pub fn of_total(&self) -> usize {
        self.of_total
    }

    pub fn lookup(&self, drug_name: &str) -> Option<BaselineRank> {
        let (rank, percentile) = self.by_drug.get(&normalize(drug_name))?;
        Some(BaselineRank {
            arm: self.arm.clone(),
            rank: *rank,
            of_total: Some(self.of_total),
            percentile: Some(*percentile),
        })
    }
}

/// MATRIX scores for the benchmark's pairs, keyed by `(MONDO id, drug name)`.
///
/// Built from a tidy CSV extract of `everycure/matrix-scores` with a header
/// naming at least `mondo_id`, `drug_name` and `rank_drug` (see the module
/// docs on why it must be `rank_drug` and not `rank_disease`).
#[derive(Debug, Clone, Default)]
pub struct MatrixArm {
    by_pair: BTreeMap<(String, String), BaselineRank>,
    diseases_covered: usize,
}

impl MatrixArm {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, BaselineError> {
        let p = path.as_ref();
        let text = std::fs::read_to_string(p).map_err(|source| BaselineError::Io {
            path: p.display().to_string(),
            source,
        })?;
        Self::parse(&text, &p.display().to_string())
    }

    pub fn parse(text: &str, path: &str) -> Result<Self, BaselineError> {
        let mut lines = text.lines().enumerate();
        let header = loop {
            match lines.next() {
                Some((_, l)) if l.trim().is_empty() => continue,
                Some((_, l)) => break split_csv_line(l),
                None => return Ok(Self::default()),
            }
        };

        let col = |name: &str| -> Result<usize, BaselineError> {
            header
                .iter()
                .position(|h| h.eq_ignore_ascii_case(name))
                .ok_or_else(|| BaselineError::MissingColumn {
                    path: path.to_string(),
                    column: name.to_string(),
                })
        };
        let i_mondo = col("mondo_id")?;
        let i_drug = col("drug_name")?;
        // `rank_drug`, never `rank_disease` — see the module docs.
        let i_rank = col("rank_drug")?;
        // Optional columns; absent is fine, malformed is not.
        let i_total = header
            .iter()
            .position(|h| h.eq_ignore_ascii_case("drugs_scored"));
        let i_quantile = header
            .iter()
            .position(|h| h.eq_ignore_ascii_case("quantile_drug"));

        let mut by_pair = BTreeMap::new();
        let mut diseases = std::collections::BTreeSet::new();
        for (idx, raw) in lines {
            let line_no = idx + 1;
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let cols = split_csv_line(line);
            let get = |i: usize| -> Result<&str, BaselineError> {
                cols.get(i)
                    .map(|s| s.as_str())
                    .ok_or_else(|| BaselineError::MalformedRow {
                        path: path.to_string(),
                        line: line_no,
                        reason: format!("expected at least {} columns, got {}", i + 1, cols.len()),
                    })
            };

            let mondo = get(i_mondo)?.to_string();
            let drug = get(i_drug)?.to_string();
            let rank: usize = get(i_rank)?
                .parse()
                .map_err(|_| BaselineError::MalformedRow {
                    path: path.to_string(),
                    line: line_no,
                    reason: format!("invalid rank_drug {:?}", get(i_rank).unwrap_or("")),
                })?;
            let of_total = match i_total {
                Some(i) => cols.get(i).and_then(|s| s.parse::<usize>().ok()),
                None => None,
            };
            let percentile = match i_quantile {
                Some(i) => cols.get(i).and_then(|s| s.parse::<f64>().ok()),
                None => None,
            };

            diseases.insert(mondo.clone());
            by_pair.insert(
                (mondo, normalize(&drug)),
                BaselineRank {
                    arm: "matrix".to_string(),
                    rank,
                    of_total,
                    percentile,
                },
            );
        }

        Ok(Self {
            by_pair,
            diseases_covered: diseases.len(),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.by_pair.is_empty()
    }

    pub fn pairs_covered(&self) -> usize {
        self.by_pair.len()
    }

    pub fn diseases_covered(&self) -> usize {
        self.diseases_covered
    }

    pub fn lookup(&self, mondo_id: &str, drug_name: &str) -> Option<BaselineRank> {
        self.by_pair
            .get(&(mondo_id.to_string(), normalize(drug_name)))
            .cloned()
    }
}

fn normalize(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut cols = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in line.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                cols.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    cols.push(cur.trim().to_string());
    cols
}

#[cfg(test)]
mod tests {
    use super::*;

    const MATRIX_EXTRACT: &str = "\
mondo_id,drug_name,drugbank_id,rank_drug,drugs_scored,quantile_drug
MONDO:0014877,Metformin,DB00331,5812,6241,0.9313
MONDO:0014877,\"Prednisone, delayed release\",DB00635,42,6241,0.0067
MONDO:0100039,Allopurinol,DB00437,5903,6241,0.9458
";

    #[test]
    fn a_baseline_that_does_not_cover_a_pair_yields_none_not_a_default_rank() {
        let arm = MatrixArm::parse(MATRIX_EXTRACT, "test.csv").unwrap();
        assert!(arm.lookup("MONDO:0014877", "Metformin").is_some());
        // Unscored pair: absent, not "ranked last".
        assert!(arm.lookup("MONDO:0014877", "Allopurinol").is_none());
        assert!(arm.lookup("MONDO:9999999", "Metformin").is_none());
    }

    #[test]
    fn matrix_extract_parses_by_header_name_and_handles_quoted_drug_names() {
        let arm = MatrixArm::parse(MATRIX_EXTRACT, "test.csv").unwrap();
        assert_eq!(arm.pairs_covered(), 3);
        assert_eq!(arm.diseases_covered(), 2);

        let r = arm.lookup("MONDO:0014877", "metformin").unwrap();
        assert_eq!(r.arm, "matrix");
        assert_eq!(r.rank, 5812);
        assert_eq!(r.of_total, Some(6241));
        assert_eq!(r.percentile, Some(0.9313));

        // A comma inside a quoted name must not shift the columns.
        let r = arm
            .lookup("MONDO:0014877", "Prednisone, delayed release")
            .unwrap();
        assert_eq!(r.rank, 42);
    }

    #[test]
    fn column_order_does_not_matter_but_a_missing_required_column_is_an_error() {
        let reordered = "\
drug_name,rank_drug,mondo_id
Metformin,7,MONDO:0014877
";
        let arm = MatrixArm::parse(reordered, "t.csv").unwrap();
        assert_eq!(arm.lookup("MONDO:0014877", "Metformin").unwrap().rank, 7);

        let missing = "mondo_id,drug_name\nMONDO:1,Aspirin\n";
        assert!(matches!(
            MatrixArm::parse(missing, "t.csv"),
            Err(BaselineError::MissingColumn { .. })
        ));
    }

    #[test]
    fn a_malformed_rank_is_an_error_rather_than_a_silent_skip() {
        let bad = "mondo_id,drug_name,rank_drug\nMONDO:1,Aspirin,not-a-number\n";
        assert!(matches!(
            MatrixArm::parse(bad, "t.csv"),
            Err(BaselineError::MalformedRow { .. })
        ));
    }

    #[test]
    fn poor_ranking_is_relative_to_an_explicit_cutoff() {
        let r = BaselineRank {
            arm: "txgnn:indication".into(),
            rank: 7077,
            of_total: Some(7957),
            percentile: Some(11.06),
        };
        assert!(r.is_poorly_ranked(100));
        assert!(!r.is_poorly_ranked(8000));
        let q = r.quantile().unwrap();
        assert!((q - 0.8893).abs() < 1e-3, "quantile was {q}");
    }

    #[test]
    fn an_empty_extract_loads_as_an_empty_arm() {
        let arm = MatrixArm::parse("", "t.csv").unwrap();
        assert!(arm.is_empty());
        assert_eq!(arm.pairs_covered(), 0);
    }

    #[test]
    fn a_quantile_needs_a_nonzero_total() {
        let r = BaselineRank {
            arm: "matrix".into(),
            rank: 1,
            of_total: Some(0),
            percentile: None,
        };
        assert_eq!(r.quantile(), None);
        let unknown = BaselineRank {
            of_total: None,
            ..r
        };
        assert_eq!(unknown.quantile(), None);
    }

    #[test]
    fn a_short_matrix_row_is_an_error_naming_its_line() {
        let short = "mondo_id,drug_name,rank_drug\nMONDO:1,Aspirin,3\nMONDO:1,Ibuprofen\n";
        match MatrixArm::parse(short, "t.csv") {
            Err(BaselineError::MalformedRow { line, reason, .. }) => {
                assert_eq!(line, 3);
                assert!(reason.contains("got 2"), "{reason}");
            }
            other => panic!("expected a malformed row, got {other:?}"),
        }
    }

    #[test]
    fn a_txgnn_file_that_is_absent_or_malformed_is_an_error_naming_it() {
        let dir = std::env::temp_dir().join(format!("dr-bench-txgnn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let absent = dir.join("absent.csv");
        let err = TxgnnArm::load(&absent, "txgnn:indication").unwrap_err();
        assert!(matches!(err, BaselineError::Io { .. }), "{err:?}");
        assert!(err.to_string().contains("absent.csv"), "{err}");

        // TxGNN's header, then a row with three of its five columns.
        let malformed = dir.join("malformed.csv");
        std::fs::write(
            &malformed,
            "rank,drug_id,drug,score,percentile\n1,DB06823,Tiopronin\n",
        )
        .unwrap();
        let err = TxgnnArm::load(&malformed, "txgnn:indication").unwrap_err();
        assert!(matches!(err, BaselineError::Txgnn { .. }), "{err:?}");
        assert!(err.to_string().contains("malformed.csv"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
