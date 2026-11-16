//! Whether a tumour-line L1000 hit can be carried to the case's tissue, and at
//! what measured weight (`D-058`, `D-063`, `D-067`).
//!
//! `D-063` measured one thing, and a hit is weighted only when it is that
//! thing: a landmark gene in the extreme 5% of a tumour line's signature (GEO
//! `sample_type == "tumor"`), carried to brain or skeletal muscle. A second
//! tumour line putting the gene in the same 5% for the same drug at the same
//! dose and time is the other measured basis. Anything else is reported with
//! the reason it was not weighted, never weighted at a guess.
//!
//! This module decides the weight only. Whether that weight is enough to fill
//! Slot 3 is the run's [`dr_core::transfer::TransferPolicy`], applied in Layer 3.

use dr_core::evidence::Direction;
use dr_core::provenance::L1000Tier;
use dr_core::tissue::Tissue;
use dr_core::transfer::{TransferBasis, TransferredTissue, measured_weight};
use dr_sources::l1000_cells::{CellLines, SampleType};
use dr_sources::lincs::{SigComRankHit, SigComSignature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The tail `D-063` measured: `round(0.05 * maxrank)` ranks at each end.
pub const TAIL: f64 = 0.05;

/// What tissue transfer made of one L1000 hit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "transfer", rename_all = "snake_case")]
pub enum TransferEvidence {
    /// A direct screen, or a signature in the case's own tissue, whose Slot 3
    /// is decided on that tissue.
    #[default]
    NotApplicable,
    /// A hit outside the case's tissue that carries no measured weight.
    NotWeighted { gap: TransferGap },
    /// A tumour-line hit carried at a weight `D-063` measured.
    Weighted(TransferredTissue),
}

impl TransferEvidence {
    pub fn weighted(&self) -> Option<&TransferredTissue> {
        match self {
            Self::Weighted(t) => Some(t),
            _ => None,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::NotApplicable => "not a transfer".into(),
            Self::NotWeighted { gap } => format!("no transfer weight: {}", gap.describe()),
            Self::Weighted(t) => t.describe(),
        }
    }
}

/// Why a hit outside the case's tissue carries no measured weight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "gap", rename_all = "snake_case")]
pub enum TransferGap {
    /// No `--l1000-cell-info` register, so whether the line is a tumour line
    /// is unknown.
    NoCellLineRegister,
    /// None of the case's tissues has a measured weight (only brain and
    /// skeletal muscle do).
    NoWeightForCaseTissue,
    /// `D-063` measured landmark genes only.
    GeneNotLandmark { tier: L1000Tier },
    /// The register lists the line as something other than a tumour line, or
    /// does not list it.
    NotATumourLine {
        cell_line: String,
        sample_type: SampleType,
    },
    /// The gene is not in the signature's extreme 5% in the route's direction.
    NotInExtremeTail { rank: u32, maxrank: u32 },
    /// The gene's rank in this signature was not retrieved.
    NoRank,
    /// Engine S was given no transfer assessment for this hit.
    NotAssessed,
}

impl TransferGap {
    pub fn describe(&self) -> String {
        match self {
            Self::NoCellLineRegister => "no L1000 cell-line register loaded".into(),
            Self::NoWeightForCaseTissue => {
                "no transfer weight is measured for the case's tissues".into()
            }
            Self::GeneNotLandmark { tier } => {
                format!("weights are measured on landmark genes and this gene is {tier:?}")
            }
            Self::NotATumourLine {
                cell_line,
                sample_type,
            } => match sample_type {
                SampleType::NotListed => format!("{cell_line} is not in the cell-line register"),
                SampleType::Other { value } => {
                    format!("{cell_line} is a {value} cell line, not a tumour line")
                }
                SampleType::Tumour => format!("{cell_line} is a tumour line"),
            },
            Self::NotInExtremeTail { rank, maxrank } => {
                format!("gene rank {rank} of {maxrank} is outside the extreme 5%")
            }
            Self::NoRank => "the gene's rank in this signature was not retrieved".into(),
            Self::NotAssessed => "transfer was not assessed for this hit".into(),
        }
    }
}

/// Whether `rank` of `maxrank` is in the extreme 5% in `direction`. Rank 0 is
/// the most decreased gene (`dr_sources::lincs::SigComFetchRank`).
pub fn in_extreme_tail(rank: u32, maxrank: u32, direction: Direction) -> bool {
    let cut = (TAIL * f64::from(maxrank)).round() as u32;
    match direction {
        Direction::Down => rank < cut,
        Direction::Up => rank >= maxrank.saturating_sub(cut),
    }
}

/// The case tissue a transfer goes to: the one with a measured weight, and
/// the lower-weighted one if the case names both brain and muscle.
pub fn transfer_tissue(target_tissues: &[String]) -> Option<Tissue> {
    dr_core::tissue::resolve_all(target_tissues)
        .into_iter()
        .filter_map(|t| measured_weight(t, TransferBasis::OneTumourLine).map(|m| (t, m.weight)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(t, _)| t)
}

/// Whether a hit's signature is in the case's tissue. Same comparison as
/// Engine S's Slot 3 decision (invariant 6).
pub fn signature_in_case_tissue(target_tissues: &[String], sig: &SigComSignature) -> bool {
    match &sig.meta.tissue {
        Some(t) => dr_core::tissue::match_evidence(target_tissues, t).is_match(),
        None => false,
    }
}

/// The signatures whose gene rank transfer needs: hits outside the case's
/// tissue, from a listed tumour line, when a weight could apply at all.
pub fn needs_rank<'a>(
    hits: &'a [(
        SigComRankHit,
        SigComSignature,
        dr_core::provenance::Provenance,
    )],
    target_tissues: &[String],
    tier: L1000Tier,
    cell_lines: CellLines<'_>,
) -> Vec<&'a str> {
    let CellLines::Register(reg) = cell_lines else {
        return vec![];
    };
    if tier != L1000Tier::Landmark || transfer_tissue(target_tissues).is_none() {
        return vec![];
    }
    hits.iter()
        .filter(|(_, sig, _)| !signature_in_case_tissue(target_tissues, sig))
        .filter(|(_, sig, _)| {
            sig.meta
                .cell_line
                .as_deref()
                .is_some_and(|c| reg.sample_type(c) == SampleType::Tumour)
        })
        .map(|(h, _, _)| h.uuid.as_str())
        .collect()
}

/// Decide the transfer for every hit outside the case's tissue, keyed by the
/// hit's signature id. `ranks` maps a signature id to the gene's
/// `(rank, maxrank)` in it.
pub fn assess(
    hits: &[(
        SigComRankHit,
        SigComSignature,
        dr_core::provenance::Provenance,
    )],
    target_tissues: &[String],
    direction: Direction,
    tier: L1000Tier,
    cell_lines: CellLines<'_>,
    ranks: &BTreeMap<String, (u32, u32)>,
) -> BTreeMap<String, TransferEvidence> {
    let to = transfer_tissue(target_tissues);
    let mut out = BTreeMap::new();
    // Per hit: the tumour line it came from, when every condition but the
    // second-line agreement holds.
    // (signature id, cell line, compound, dose, time)
    #[allow(clippy::type_complexity)]
    let mut eligible: Vec<(&str, String, String, Option<String>, Option<String>)> = Vec::new();
    for (hit, sig, _) in hits {
        if signature_in_case_tissue(target_tissues, sig) {
            continue;
        }
        let cell = sig.meta.cell_line.clone().unwrap_or_default();
        let gap = match (cell_lines, to) {
            (CellLines::NotLoaded, _) => Some(TransferGap::NoCellLineRegister),
            (_, None) => Some(TransferGap::NoWeightForCaseTissue),
            _ if tier != L1000Tier::Landmark => Some(TransferGap::GeneNotLandmark { tier }),
            (CellLines::Register(reg), Some(_)) => match reg.sample_type(&cell) {
                SampleType::Tumour => match ranks.get(&hit.uuid) {
                    None => Some(TransferGap::NoRank),
                    Some(&(rank, maxrank)) if !in_extreme_tail(rank, maxrank, direction) => {
                        Some(TransferGap::NotInExtremeTail { rank, maxrank })
                    }
                    Some(_) => None,
                },
                st => Some(TransferGap::NotATumourLine {
                    cell_line: cell.clone(),
                    sample_type: st,
                }),
            },
        };
        match gap {
            Some(gap) => {
                out.insert(hit.uuid.clone(), TransferEvidence::NotWeighted { gap });
            }
            None => eligible.push((
                hit.uuid.as_str(),
                cell,
                sig.meta
                    .pert_name
                    .as_deref()
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_uppercase(),
                sig.meta.pert_dose.clone(),
                sig.meta.pert_time.clone(),
            )),
        }
    }
    let Some(to) = to else { return out };
    for (uuid, cell, compound, dose, time) in &eligible {
        // Same drug, dose and time in a different tumour line, also in the tail.
        let mut lines: Vec<String> = eligible
            .iter()
            .filter(|(_, c, n, d, t)| n == compound && d == dose && t == time && c != cell)
            .map(|(_, c, ..)| c.clone())
            .collect();
        lines.sort();
        lines.dedup();
        let basis = if lines.is_empty() || dose.is_none() || time.is_none() {
            TransferBasis::OneTumourLine
        } else {
            TransferBasis::TwoTumourLinesAgree
        };
        let mut from = vec![cell.clone()];
        if basis == TransferBasis::TwoTumourLinesAgree {
            from.extend(lines);
        }
        let transfer = measured_weight(to, basis).expect("transfer_tissue has a weight");
        out.insert(
            (*uuid).to_string(),
            TransferEvidence::Weighted(TransferredTissue {
                from_cell_lines: from,
                transfer,
            }),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::provenance::{DbSource, Provenance};
    use dr_sources::l1000_cells::CellLineRegister;
    use dr_sources::lincs::SigComSignatureMeta;

    fn register() -> CellLineRegister {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("cell_info.txt");
        std::fs::write(
            &p,
            "cell_id\tsample_type\nA549\ttumor\nPC3\ttumor\nHA1E\tnormal\nNEU\tnormal\n",
        )
        .unwrap();
        CellLineRegister::from_path(&p).unwrap()
    }

    fn hit(
        uuid: &str,
        cell: &str,
        tissue: &str,
        drug: &str,
    ) -> (SigComRankHit, SigComSignature, Provenance) {
        let h: SigComRankHit = serde_json::from_str(&format!(
            r#"{{"uuid":"{uuid}","zscore":1.73,"p-value":0.08,"fdr":0.9,"direction":1,"type":"up"}}"#
        ))
        .unwrap();
        let sig = SigComSignature {
            id: uuid.into(),
            meta: SigComSignatureMeta {
                pert_name: Some(drug.into()),
                pert_dose: Some("10 uM".into()),
                pert_time: Some("24 h".into()),
                cell_line: Some(cell.into()),
                tissue: Some(tissue.into()),
                ..Default::default()
            },
        };
        let prov = Provenance::database(DbSource::SigComLincs, uuid, chrono::Utc::now());
        (h, sig, prov)
    }

    fn brain() -> Vec<String> {
        vec!["Brain_Cortex".into()]
    }

    #[test]
    fn the_tail_is_five_percent_at_each_end_with_rank_zero_most_decreased() {
        assert!(in_extreme_tail(0, 1000, Direction::Down));
        assert!(in_extreme_tail(49, 1000, Direction::Down));
        assert!(!in_extreme_tail(50, 1000, Direction::Down));
        assert!(in_extreme_tail(950, 1000, Direction::Up));
        assert!(!in_extreme_tail(949, 1000, Direction::Up));
        assert!(!in_extreme_tail(0, 1000, Direction::Up));
    }

    #[test]
    fn a_landmark_gene_in_one_tumour_lines_tail_carries_the_one_line_brain_weight() {
        let reg = register();
        let hits = vec![hit("s1", "A549", "lung", "dexamethasone")];
        let ranks = BTreeMap::from([("s1".to_string(), (990, 1000))]);
        let out = assess(
            &hits,
            &brain(),
            Direction::Up,
            L1000Tier::Landmark,
            CellLines::Register(&reg),
            &ranks,
        );
        let t = out["s1"].weighted().expect("weighted");
        assert_eq!(t.from_cell_lines, vec!["A549"]);
        assert_eq!(t.transfer.basis, TransferBasis::OneTumourLine);
        assert_eq!(t.transfer.weight, 0.020);
    }

    #[test]
    fn a_second_tumour_line_at_the_same_dose_and_time_raises_the_basis() {
        let reg = register();
        let hits = vec![
            hit("s1", "A549", "lung", "Dexamethasone"),
            hit("s2", "PC3", "prostate", "dexamethasone"),
        ];
        let ranks = BTreeMap::from([
            ("s1".to_string(), (990, 1000)),
            ("s2".to_string(), (999, 1000)),
        ]);
        let out = assess(
            &hits,
            &brain(),
            Direction::Up,
            L1000Tier::Landmark,
            CellLines::Register(&reg),
            &ranks,
        );
        for id in ["s1", "s2"] {
            let t = out[id].weighted().unwrap();
            assert_eq!(t.transfer.basis, TransferBasis::TwoTumourLinesAgree);
            assert_eq!(t.transfer.weight, 0.053);
            assert_eq!(t.from_cell_lines.len(), 2);
        }
    }

    #[test]
    fn each_unmeasured_condition_is_reported_and_never_weighted() {
        let reg = register();
        let hits = vec![
            hit("normal", "HA1E", "kidney", "x"),
            hit("unlisted", "MCF7", "breast", "x"),
            hit("mid", "A549", "lung", "x"),
            hit("norank", "PC3", "prostate", "y"),
        ];
        let ranks = BTreeMap::from([("mid".to_string(), (500, 1000))]);
        let run = |tissues: &[String], tier, cells| {
            assess(&hits, tissues, Direction::Up, tier, cells, &ranks)
        };
        let out = run(&brain(), L1000Tier::Landmark, CellLines::Register(&reg));
        assert!(matches!(
            &out["normal"],
            TransferEvidence::NotWeighted {
                gap: TransferGap::NotATumourLine { .. }
            }
        ));
        assert!(matches!(
            &out["unlisted"],
            TransferEvidence::NotWeighted {
                gap: TransferGap::NotATumourLine {
                    sample_type: SampleType::NotListed,
                    ..
                }
            }
        ));
        assert!(matches!(
            &out["mid"],
            TransferEvidence::NotWeighted {
                gap: TransferGap::NotInExtremeTail { .. }
            }
        ));
        assert!(matches!(
            &out["norank"],
            TransferEvidence::NotWeighted {
                gap: TransferGap::NoRank
            }
        ));

        let out = run(&brain(), L1000Tier::Bing, CellLines::Register(&reg));
        assert!(out.values().all(|e| matches!(
            e,
            TransferEvidence::NotWeighted {
                gap: TransferGap::GeneNotLandmark { .. }
            }
        )));
        let out = run(
            &["Liver".into()],
            L1000Tier::Landmark,
            CellLines::Register(&reg),
        );
        assert!(out.values().all(|e| matches!(
            e,
            TransferEvidence::NotWeighted {
                gap: TransferGap::NoWeightForCaseTissue
            }
        )));
        let out = run(&brain(), L1000Tier::Landmark, CellLines::NotLoaded);
        assert!(out.values().all(|e| matches!(
            e,
            TransferEvidence::NotWeighted {
                gap: TransferGap::NoCellLineRegister
            }
        )));
    }

    #[test]
    fn a_signature_in_the_case_tissue_is_not_a_transfer() {
        let reg = register();
        let hits = vec![hit("s1", "NEU", "central nervous system", "x")];
        let out = assess(
            &hits,
            &brain(),
            Direction::Up,
            L1000Tier::Landmark,
            CellLines::Register(&reg),
            &BTreeMap::new(),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn only_tumour_line_hits_outside_the_case_tissue_need_a_rank() {
        let reg = register();
        let hits = vec![
            hit("t", "A549", "lung", "x"),
            hit("n", "HA1E", "kidney", "x"),
            hit("m", "NEU", "central nervous system", "x"),
        ];
        assert_eq!(
            needs_rank(
                &hits,
                &brain(),
                L1000Tier::Landmark,
                CellLines::Register(&reg)
            ),
            vec!["t"]
        );
        assert!(needs_rank(&hits, &brain(), L1000Tier::Landmark, CellLines::NotLoaded).is_empty());
        assert!(needs_rank(&hits, &brain(), L1000Tier::Bing, CellLines::Register(&reg)).is_empty());
    }
}
