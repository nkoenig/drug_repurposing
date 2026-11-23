//! This project's own hand-entered measurements, read from the file that
//! ships inside the program (`D-082`).
//!
//! They are the two anchors' Slot 2 answers (`D-044`): one screen entry and
//! two paper readings. Keeping them in a file and not in Rust source means
//! they can be listed, hashed and read by a person the way any other source
//! a run is given can be. A blinded run sees none of them.

use std::sync::OnceLock;

use dr_core::evidence::Measurand;
use serde::{Deserialize, Serialize};

use crate::signature::ScreenEntry;

/// The shipped file, as written.
pub const MEASUREMENTS_YAML: &str = include_str!("../measurements/project.yaml");

/// A fold change a person read out of a paper.
///
/// It applies to whichever compound reaches `target_ncbi_gene_id` through a
/// relation citing `pmid`; the reading itself names no compound.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CuratedPaperMeasurement {
    pub pmid: u32,
    pub target_ncbi_gene_id: u32,
    pub log2_fold_change: f64,
    /// What the magnitude measures (`D-041`). Required, for `D-043`'s reason.
    pub measurand: Measurand,
    pub padj: Option<f64>,
    pub context: String,
    /// Which experiment inside `context` produced the magnitude (`D-048`):
    /// dose, duration, molecular form. Empty means the reading was entered
    /// without one, and is reported as unstated.
    pub condition: String,
    pub locus: String,
    pub isoform_resolution_note: String,
}

/// Everything the shipped file holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectMeasurements {
    pub screens: Vec<ScreenEntry>,
    pub papers: Vec<CuratedPaperMeasurement>,
}

impl ProjectMeasurements {
    pub fn from_yaml_str(yaml: &str) -> Result<Self, String> {
        let parsed: Self = serde_yml::from_str(yaml).map_err(|e| e.to_string())?;
        for (i, s) in parsed.screens.iter().enumerate() {
            s.check()
                .map_err(|e| format!("screen entry {}: {e}", i + 1))?;
        }
        for p in &parsed.papers {
            if dr_core::ids::Pmid::new(p.pmid).is_err() {
                return Err(format!("paper reading: {} is not a PMID", p.pmid));
            }
            if !p.measurand.can_fill_slot2() {
                return Err(format!(
                    "paper reading PMID {}: its measurand cannot fill Slot 2",
                    p.pmid
                ));
            }
            if !p.log2_fold_change.is_finite() || p.log2_fold_change == 0.0 {
                return Err(format!(
                    "paper reading PMID {}: the fold change states no effect",
                    p.pmid
                ));
            }
        }
        Ok(parsed)
    }
}

/// The shipped measurements. The file is part of the program, so one that
/// does not read is a build defect; a test reads it.
pub fn shipped() -> &'static ProjectMeasurements {
    static SHIPPED: OnceLock<ProjectMeasurements> = OnceLock::new();
    SHIPPED.get_or_init(|| {
        ProjectMeasurements::from_yaml_str(MEASUREMENTS_YAML)
            .expect("the shipped project measurements file reads")
    })
}
