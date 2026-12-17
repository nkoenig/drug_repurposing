//! Tissue-context evidence carried from a tumour cell line to a brain or
//! muscle case at a measured weight (`D-058`, `D-063`, `D-067`).
//!
//! Slot 3 asks whether a compound's effect holds in the tissue the case is
//! about. A tumour-line L1000 signature answers that only by transfer: the
//! claim "this drug moves this gene the same way in neurons" is an inference
//! from a measurement in another tissue. `D-058` admits it only at a weight
//! measured from data, and `D-063` measured that weight. This module holds
//! those weights, the policy that decides whether a weighted transfer may fill
//! Slot 3, and the basis an emitted candidate's Slot 3 rests on.
//!
//! **The threshold is a policy choice and the team's to set** (`D-058` step 5).
//! [`TransferPolicy::NotSet`] is a state rather than a default value, so a run
//! that has not chosen one admits no transfer and says so.

use crate::tissue::Tissue;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The threshold a run uses unless it names another or turns transfer off
/// (the human's choice, 2026-12-17, `D-089`). Of `D-063`'s weights it admits
/// a tumour-line hit only where a second tumour line agrees: brain 0.053 and
/// skeletal muscle 0.089, and not the single-line 0.020 and 0.035.
pub const DEFAULT_TRANSFER_THRESHOLD: f64 = 0.05;

/// How many tumour lines put the gene in the same extreme 5% for the drug at
/// one dose and time. `D-063` measured each basis separately, and requiring
/// a second line raised the weight two to three times.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferBasis {
    OneTumourLine,
    TwoTumourLinesAgree,
}

impl fmt::Display for TransferBasis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OneTumourLine => "one tumour line",
            Self::TwoTumourLinesAgree => "two tumour lines agreeing",
        })
    }
}

/// A transfer weight `D-063` measured: how far above an empirical null a
/// tumour-line extreme-5% hit on a landmark gene predicts the same direction
/// (same side of the median) in the target tissue's L1000 cell line.
///
/// `w = (agree - null) / (1 - null)`, so 0 is chance and 1 is certainty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasuredTransfer {
    pub to: Tissue,
    pub basis: TransferBasis,
    pub weight: f64,
    /// 95% bootstrap interval over compounds, where `D-063` reports one.
    pub interval: Option<(f64, f64)>,
    /// The L1000 cell line the weight was measured in.
    pub cell_line: String,
}

impl MeasuredTransfer {
    pub fn describe(&self) -> String {
        let ci = match self.interval {
            Some((lo, hi)) => format!(" [95% {lo:.3}, {hi:.3}]"),
            None => String::new(),
        };
        format!(
            "transfer weight {:.3}{} to {} ({}, {}; `D-063`)",
            self.weight,
            ci,
            self.to.label(),
            self.cell_line,
            self.basis
        )
    }
}

/// Where these figures come from. Each is a row of `D-063`'s table in
/// `docs/decisions.md`, produced by `bench/calibration/l1000_tissue_transfer.py`
/// on 2026-11-07 (SigCom LINCS, 978 landmark genes, seed 26), same-side `w`
/// against the empirical null.
pub const SOURCE: &str =
    "docs/decisions.md D-063, from bench/calibration/l1000_tissue_transfer.py (2026-11-07)";

/// Brain cases rank in NEU (`dr_sources::lincs::tissue_matched_cell_lines`),
/// so a brain transfer uses NEU's weights. Muscle cases rank in SKB and SKL,
/// so a muscle transfer uses the lower of the two in each row: SKL's
/// single-line 0.035 under SKB's 0.039, and SKB's two-line 0.089 under SKL's
/// 0.102.
struct Row {
    to: Tissue,
    basis: TransferBasis,
    weight: f64,
    interval: Option<(f64, f64)>,
    cell_line: &'static str,
}

const MEASURED: &[Row] = &[
    Row {
        to: Tissue::Brain,
        basis: TransferBasis::OneTumourLine,
        weight: 0.020,
        interval: Some((0.014, 0.026)),
        cell_line: "NEU",
    },
    Row {
        to: Tissue::Brain,
        basis: TransferBasis::TwoTumourLinesAgree,
        weight: 0.053,
        interval: None,
        cell_line: "NEU",
    },
    Row {
        to: Tissue::SkeletalMuscle,
        basis: TransferBasis::OneTumourLine,
        weight: 0.035,
        interval: Some((0.022, 0.046)),
        cell_line: "SKL",
    },
    Row {
        to: Tissue::SkeletalMuscle,
        basis: TransferBasis::TwoTumourLinesAgree,
        weight: 0.089,
        interval: None,
        cell_line: "SKB",
    },
];

/// The measured weight for carrying a tumour-line hit to `to`, or `None`
/// when no weight was measured for that tissue. `None` means the transfer
/// is not admissible at all, never that it has weight zero.
pub fn measured_weight(to: Tissue, basis: TransferBasis) -> Option<MeasuredTransfer> {
    MEASURED
        .iter()
        .find(|m| m.to == to && m.basis == basis)
        .map(|m| MeasuredTransfer {
            to: m.to,
            basis: m.basis,
            weight: m.weight,
            interval: m.interval,
            cell_line: m.cell_line.to_string(),
        })
}

/// The smallest weight at which a transfer may fill Slot 3. Within (0, 1].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TransferThreshold(f64);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a transfer threshold must be greater than 0 and at most 1, got {0}")]
pub struct ThresholdOutOfRange(pub String);

impl TransferThreshold {
    pub fn new(v: f64) -> Result<Self, ThresholdOutOfRange> {
        if v.is_nan() || v <= 0.0 || v > 1.0 {
            return Err(ThresholdOutOfRange(v.to_string()));
        }
        Ok(Self(v))
    }
    pub fn get(self) -> f64 {
        self.0
    }
}

/// Whether a weighted transfer may fill Slot 3 (`D-058`: above the
/// threshold, an emitted candidate labelled with the tissue its evidence came
/// from; below it, a `proposed_screens` entry).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "policy", rename_all = "snake_case")]
pub enum TransferPolicy {
    /// No threshold chosen. No transfer fills Slot 3, and every weighted one
    /// is reported as a screen lead.
    NotSet,
    Threshold {
        at_least: TransferThreshold,
    },
}

impl TransferPolicy {
    pub fn decide(&self, weight: f64) -> TransferDecision {
        match self {
            Self::NotSet => TransferDecision::ThresholdNotSet,
            Self::Threshold { at_least } if weight >= at_least.get() => TransferDecision::Admitted,
            Self::Threshold { at_least } => TransferDecision::BelowThreshold {
                threshold: at_least.get(),
            },
        }
    }

    /// The line a run prints about this policy, so a report without
    /// transfers says whether that was the evidence or the setting.
    pub fn provenance(&self) -> String {
        match self {
            Self::NotSet => "tissue transfer: no threshold set (--transfer-threshold); \
                 cancer-line evidence never fills Slot 3 and is reported as screen leads"
                .into(),
            Self::Threshold { at_least } => format!(
                "tissue transfer: threshold {:.3}; measured weights are 0.020-0.089 (`D-063`)",
                at_least.get()
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum TransferDecision {
    Admitted,
    BelowThreshold { threshold: f64 },
    ThresholdNotSet,
}

/// A tumour-line hit carried to the case's tissue: what was measured, where,
/// and the weight that carries it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferredTissue {
    /// The tumour lines whose signatures put the gene in the extreme 5%.
    pub from_cell_lines: Vec<String>,
    pub transfer: MeasuredTransfer,
}

impl TransferredTissue {
    pub fn describe(&self) -> String {
        format!(
            "measured in tumour line(s) {}, carried to {} at {}",
            self.from_cell_lines.join(", "),
            self.transfer.to.label(),
            self.transfer.describe()
        )
    }
}

/// What an emitted candidate's Slot 3 rests on. Reported with the candidate,
/// because a transferred Slot 3 is a weaker claim than a matched one and a
/// reader must be able to see which they hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "basis", rename_all = "snake_case")]
pub enum TissueBasis {
    /// Measured in the case's own tissue.
    Matched,
    /// Measured in a tumour line and carried at a measured weight.
    Transferred(TransferredTissue),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_brain_and_skeletal_muscle_have_measured_weights() {
        for basis in [
            TransferBasis::OneTumourLine,
            TransferBasis::TwoTumourLinesAgree,
        ] {
            assert!(measured_weight(Tissue::Brain, basis).is_some());
            assert!(measured_weight(Tissue::SkeletalMuscle, basis).is_some());
            assert!(measured_weight(Tissue::Kidney, basis).is_none());
            assert!(measured_weight(Tissue::PeripheralNerve, basis).is_none());
        }
    }

    #[test]
    fn a_second_agreeing_tumour_line_carries_more_weight_in_every_tissue() {
        for to in [Tissue::Brain, Tissue::SkeletalMuscle] {
            let one = measured_weight(to, TransferBasis::OneTumourLine).unwrap();
            let two = measured_weight(to, TransferBasis::TwoTumourLinesAgree).unwrap();
            assert!(two.weight > one.weight);
        }
    }

    #[test]
    fn every_measured_weight_is_above_chance_and_far_below_certainty() {
        for m in MEASURED {
            assert!(m.weight > 0.0 && m.weight < 0.2, "{}", m.weight);
            if let Some((lo, hi)) = m.interval {
                assert!(lo > 0.0 && lo <= m.weight && m.weight <= hi);
            }
        }
    }

    #[test]
    fn no_threshold_admits_nothing_and_a_threshold_admits_at_or_above_it() {
        assert_eq!(
            TransferPolicy::NotSet.decide(1.0),
            TransferDecision::ThresholdNotSet
        );
        let p = TransferPolicy::Threshold {
            at_least: TransferThreshold::new(0.05).unwrap(),
        };
        assert_eq!(p.decide(0.053), TransferDecision::Admitted);
        assert_eq!(p.decide(0.05), TransferDecision::Admitted);
        assert_eq!(
            p.decide(0.020),
            TransferDecision::BelowThreshold { threshold: 0.05 }
        );
    }

    #[test]
    fn a_threshold_outside_zero_to_one_is_refused() {
        for v in [0.0, -0.1, 1.01, f64::NAN] {
            assert!(TransferThreshold::new(v).is_err(), "{v}");
        }
        assert!(TransferThreshold::new(1.0).is_ok());
    }
}
