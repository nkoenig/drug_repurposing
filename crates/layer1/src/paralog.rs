//! Layer 1b — Seven-dimension paralog candidate scoring (`ARCHITECTURE.md` §3.1b).
//!
//! # The honesty rule (`ARCHITECTURE.md` §3.1b)
//!
//! > "A dimension scored by proxy should report as unscored, not as moderate confidence."
//!
//! Every one of the seven dimensions is a [`DimensionStatus`]: either
//! [`DimensionStatus::Scored`] with a `[0, 1]` [`Confidence`] and a [`Provenance`],
//! or [`DimensionStatus::Unscored`] with the explicit reason it was not computed.
//! Never fabricate a number for Foldseek or enAsCas12a when the binary or
//! supplement file was not provided.

use dr_core::{Confidence, Provenance};
use dr_sources::ensembl::ParalogHomology;
use dr_sources::gtex::{TissueExpression, log_tpm_cosine_similarity, max_target_tissue_tpm};
use dr_sources::hgnc::HgncDoc;
use dr_sources::opentargets::{TargetProfile, mouse_phenotype_class_jaccard};
use dr_sources::pubtator::SearchHit;
use serde::{Deserialize, Serialize};

/// Status of a single paralog-evaluation dimension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DimensionStatus {
    Scored {
        score: Confidence,
        summary: String,
        provenance: Provenance,
    },
    Unscored {
        reason: String,
    },
}

impl DimensionStatus {
    pub fn is_scored(&self) -> bool {
        matches!(self, Self::Scored { .. })
    }

    pub fn score(&self) -> Option<f64> {
        match self {
            Self::Scored { score, .. } => Some(score.get()),
            Self::Unscored { .. } => None,
        }
    }
}

/// All seven paralog-scoring dimensions from `ARCHITECTURE.md` §3.1b.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParalogDimensions {
    /// 1. Sequence similarity (Ensembl Compara human protein alignment).
    pub sequence_similarity: DimensionStatus,
    /// 2. Structural similarity (AlphaFold / Foldseek TM-score).
    pub structural_similarity: DimensionStatus,
    /// 3. Substrate / enzymatic reaction overlap (HGNC EC number + primary literature).
    pub substrate_overlap: DimensionStatus,
    /// 4. Expression overlap in target tissues (real GTEx v8 TPM, never HPA categorical labels).
    pub expression_overlap: DimensionStatus,
    /// 5. Knockout phenotype overlap (Open Targets MGI/IMPC Mammalian Phenotype classes).
    pub knockout_phenotype_overlap: DimensionStatus,
    /// 6. Published compensation evidence (PubTator Step-2 cited articles).
    pub published_compensation: DimensionStatus,
    /// 7. Functional redundancy evidence (CRISPR double-KO buffering: enAsCas12a / De Kegel).
    pub functional_redundancy: DimensionStatus,
}

/// Relative weights for the seven dimensions when computing the composite rank score.
/// Unscored dimensions are excluded from the denominator rather than treated as zero,
/// while `scored_count()` reports how many of the 7 were actually measured.
const WEIGHTS: [f64; 7] = [
    0.20, // 1. Sequence similarity
    0.10, // 2. Structural similarity
    0.15, // 3. Substrate overlap
    0.20, // 4. Expression overlap (GTEx TPM in target tissue)
    0.10, // 5. Knockout phenotype overlap
    0.15, // 6. Published compensation evidence
    0.10, // 7. Functional redundancy (CRISPR double-KO)
];

impl ParalogDimensions {
    pub fn as_array(&self) -> [(&'static str, &DimensionStatus); 7] {
        [
            ("sequence_similarity", &self.sequence_similarity),
            ("structural_similarity", &self.structural_similarity),
            ("substrate_overlap", &self.substrate_overlap),
            ("expression_overlap", &self.expression_overlap),
            (
                "knockout_phenotype_overlap",
                &self.knockout_phenotype_overlap,
            ),
            ("published_compensation", &self.published_compensation),
            ("functional_redundancy", &self.functional_redundancy),
        ]
    }

    pub fn scored_count(&self) -> usize {
        self.as_array()
            .iter()
            .filter(|(_, d)| d.is_scored())
            .count()
    }

    /// The composite over all seven dimensions, as the interval the evidence
    /// pins it to (`D-047`). This is the comparison; [`CompositeScore`] says
    /// why a single number is not one.
    pub fn composite(&self) -> CompositeScore {
        let all: f64 = WEIGHTS.iter().sum();
        let mut contribution = 0.0;
        let mut scored = 0.0;
        for ((_, dim), &w) in self.as_array().iter().zip(WEIGHTS.iter()) {
            if let Some(s) = dim.score() {
                contribution += s.clamp(0.0, 1.0) * w;
                scored += w;
            }
        }
        if scored == 0.0 {
            return CompositeScore::NothingMeasured;
        }
        CompositeScore::Measured {
            weighted_contribution: contribution / all,
            scored_weight: scored / all,
        }
    }
}

/// The seven-dimension composite as the interval the evidence pins it to,
/// rather than a single number (`D-047`, resolving `OQ-12`).
///
/// The quantity a reader wants is the weighted mean over all seven dimensions.
/// When a dimension is unscored that quantity is unknown, and what is knowable
/// is the interval it must lie in: the unscored weight contributes `0.0` at the
/// [`floor`](Self::floor) and `1.0` at the [`ceiling`](Self::ceiling), so the
/// interval's width **is** the unscored weight. Both bounds divide by the whole
/// weight vector, and that is what makes two candidates with different
/// dimensions measured comparable at all.
///
/// [`point_estimate`](Self::point_estimate) is the mean over the scored subset
/// alone -- where the composite lands if the unscored dimensions resemble the
/// scored ones. It is an assumption rather than a measurement, it is the figure
/// every report in this repo has quoted, and it is what Slot 1's confidence
/// carries. Ranking on it is what `OQ-12` was about: measuring a dimension and
/// getting a low number lowers the point estimate, so the candidate that was
/// investigated hardest loses to one nobody looked at, on a figure that is not
/// a comparison between them. [`outranks`](Self::outranks) is the comparison.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "composite", rename_all = "snake_case")]
pub enum CompositeScore {
    /// Not one of the seven dimensions carries a score, so there is no mean to
    /// take and the interval is the whole range.
    ///
    /// A separate state because the arithmetic this replaced returned `0.0`
    /// here, which reads as a paralog measured at the floor on all seven --
    /// `D-023`'s rule one layer up, that a zero from a measurement never taken
    /// is indistinguishable from a zero about the world. Unreachable through
    /// [`score_paralog`], which scores dimension 1 unconditionally from the
    /// Compara homology it requires as an argument; reachable by building a
    /// [`ParalogDimensions`] directly, which the tests do.
    NothingMeasured,
    /// The seven dimensions do not describe this candidate, so there is no
    /// composite of them to bound.
    ///
    /// Layer 1's residual-allele route is the case: it is not a paralog, and
    /// its `composite_score` is a route prior (`0.75` for a hypomorphic
    /// missense, `0.55` otherwise) that lands on the same `[0, 1]` scale by
    /// coincidence rather than by measuring anything. Distinct from
    /// [`NothingMeasured`](Self::NothingMeasured) because the two say different
    /// things to a reader deciding what to go and measure: that one wants a
    /// dimension scored, this one cannot use one. Both bound to the whole
    /// range, so neither is ever
    /// [`Decided`](RankDecision::Decided) against a paralog -- which is the
    /// point, because a route prior and a dimension mean are not comparable.
    NotApplicable,
    /// At least one dimension carries a score.
    ///
    /// Two numbers rather than three because the bounds are derived from them:
    /// a stored `floor` and `ceiling` alongside a stored mean are three fields
    /// that can disagree.
    Measured {
        /// `sum(score * weight)` over the scored dimensions, divided by the
        /// whole weight vector. Also the [`floor`](CompositeScore::floor).
        weighted_contribution: f64,
        /// Share of the whole weight vector that was scored, in `(0, 1]`.
        scored_weight: f64,
    },
}

impl CompositeScore {
    /// Build a composite from a point estimate and the share of the weight
    /// vector that produced it.
    ///
    /// [`ParalogDimensions::composite`] is the pipeline's only source of a
    /// composite; this exists for fixtures in other crates, which would
    /// otherwise carry a struct-literal interval that cannot disagree with the
    /// `composite_score` it sits beside (`D-038`). Taking the point estimate
    /// rather than the weighted contribution is what makes that disagreement
    /// visible: the argument is the number the fixture already states.
    ///
    /// `None` unless `point_estimate` is in `[0, 1]` and `scored_weight` is in
    /// `(0, 1]`, so no caller can state an interval the arithmetic cannot
    /// produce.
    pub fn measured(point_estimate: f64, scored_weight: f64) -> Option<Self> {
        if !(0.0..=1.0).contains(&point_estimate)
            || scored_weight <= 0.0
            || scored_weight > 1.0
            || !point_estimate.is_finite()
            || !scored_weight.is_finite()
        {
            return None;
        }
        Some(Self::Measured {
            weighted_contribution: point_estimate * scored_weight,
            scored_weight,
        })
    }

    /// The lowest value the seven-dimension mean can take: every unscored
    /// dimension turns out to be `0.0`.
    pub fn floor(&self) -> f64 {
        match self {
            Self::NothingMeasured | Self::NotApplicable => 0.0,
            Self::Measured {
                weighted_contribution,
                ..
            } => *weighted_contribution,
        }
    }

    /// The highest value the seven-dimension mean can take: every unscored
    /// dimension turns out to be `1.0`.
    pub fn ceiling(&self) -> f64 {
        match self {
            Self::NothingMeasured | Self::NotApplicable => 1.0,
            Self::Measured {
                weighted_contribution,
                scored_weight,
            } => weighted_contribution + (1.0 - scored_weight),
        }
    }

    /// How much of the composite is unknown: the width of the interval, which
    /// is the share of the weight vector that was never measured.
    pub fn unknown_weight(&self) -> f64 {
        self.ceiling() - self.floor()
    }

    /// The weighted mean over the scored dimensions alone -- the composite
    /// under the assumption that the unscored dimensions resemble them.
    ///
    /// `None` when nothing was measured, because the mean of no values is not
    /// `0.0`.
    pub fn point_estimate(&self) -> Option<f64> {
        match self {
            Self::NothingMeasured | Self::NotApplicable => None,
            Self::Measured {
                weighted_contribution,
                scored_weight,
            } => Some((weighted_contribution / scored_weight).clamp(0.0, 1.0)),
        }
    }

    /// Does the evidence put `self` above `other`?
    ///
    /// [`RankDecision::Decided`] only when `self`'s floor clears `other`'s
    /// ceiling, which is to say no values the unscored dimensions could take
    /// would bring `other` level. Anything else is
    /// [`RankDecision::Undecided`], including an exact tie.
    pub fn outranks(&self, other: &Self) -> RankDecision {
        let margin = self.floor() - other.ceiling();
        if margin > 0.0 {
            RankDecision::Decided { margin }
        } else {
            let overlap =
                (self.ceiling().min(other.ceiling()) - self.floor().max(other.floor())).max(0.0);
            RankDecision::Undecided { overlap }
        }
    }
}

/// Whether the seven-dimension evidence decides an order between two
/// candidates (`D-047`).
///
/// Two states and not three: a candidate with nothing measured has the interval
/// `[0, 1]`, which overlaps everything, so "not comparable" is already
/// [`Undecided`](RankDecision::Undecided) with the widest possible overlap and
/// does not need a state of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RankDecision {
    /// The order is a finding: it holds whatever the unscored dimensions turn
    /// out to be.
    Decided {
        /// How far the winner's floor clears the loser's ceiling.
        margin: f64,
    },
    /// The intervals overlap, so the order is not a finding. The point
    /// estimates may still differ by a lot, and that difference is partly a
    /// statement about which dimensions each candidate had measured rather than
    /// about the genes.
    Undecided {
        /// How much of the two intervals is shared.
        overlap: f64,
    },
}

impl RankDecision {
    pub fn is_decided(&self) -> bool {
        matches!(self, Self::Decided { .. })
    }
}

/// What the structural comparison found. Four states, for the same reason
/// [`RedundancyEvidence`] has four: the ways of having no number are not
/// interchangeable, and `ARCHITECTURE.md` §3.1b exists because v0.1 reported a
/// dimension it had never computed.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum StructuralEvidence {
    /// Foldseek was not run — usually the binary is absent. A setup gap, not a
    /// fact about the proteins.
    #[default]
    NotRun,
    /// At least one of the two proteins has no AlphaFold model.
    NoStructure { reason: String },
    /// Both structures exist; Foldseek found no comparable fold. This *is* a
    /// finding — the two proteins do not share a fold — and unlike the two
    /// above it is scored, at the floor.
    NoAlignment,
    /// A TM-score.
    Measured {
        tm_score: f64,
        summary: String,
        provenance: Provenance,
    },
}

/// What the functional-redundancy lookup found, as three distinct states.
///
/// The middle one is the reason this is an enum and not an `Option`. "No screen
/// was consulted" and "a screen was consulted and does not contain this pair"
/// produce the same `Unscored` dimension but are different claims about the
/// world, and a reader deciding whether to go and run an assay needs to know
/// which one they are looking at. Collapsing them into `None` made the report
/// say "dataset not loaded" while a 403-pair dataset sat loaded in memory.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum RedundancyEvidence {
    /// No redundancy library was supplied.
    #[default]
    NotLoaded,
    /// The pair is in a screen, but no context could have detected buffering —
    /// the genes were not expressed there. Distinct from `PairNotCovered`: the
    /// experiment exists and says nothing, rather than not existing.
    NotInformative {
        /// Why the assay could not speak, with the expression values.
        reason: String,
    },
    /// A library was consulted; it does not cover this pair.
    PairNotCovered {
        /// What was consulted, so the gap is attributable.
        dataset: String,
        /// How many pairs it does cover, so the gap is quantifiable.
        pairs: usize,
    },
    /// A screen measured this pair.
    Measured {
        score: f64,
        summary: String,
        provenance: Provenance,
    },
}

/// Inputs collected from sources for scoring one paralog against the disease gene.
#[derive(Debug, Clone)]
pub struct ParalogScoringInput<'a> {
    pub homology: (&'a ParalogHomology, &'a Provenance),
    pub disease_hgnc: Option<&'a HgncDoc>,
    pub paralog_hgnc: Option<(&'a HgncDoc, &'a Provenance)>,
    pub target_tissues: &'a [String],
    pub disease_gtex: &'a [TissueExpression],
    pub paralog_gtex: Option<(&'a [TissueExpression], &'a Provenance)>,
    pub disease_ot: Option<&'a TargetProfile>,
    pub paralog_ot: Option<(&'a TargetProfile, &'a Provenance)>,
    /// `Some((hits, search_provenance))` when PubTator `/search/` was executed;
    /// `None` when literature search was not run.
    pub co_citations: Option<(&'a [SearchHit], &'a Provenance)>,
    pub structure: StructuralEvidence,
    pub redundancy: RedundancyEvidence,
}

/// How precisely the abundance ratio's context is known.
///
/// Bulk GTEx tissue is a mixture of cell types, so a ratio read from it is a
/// statement about the tissue and not about the cell the disease manifests in.
/// Nothing in this repo resolves a cell type yet, so nothing constructs
/// [`AbundancePrecision::CellType`]; the variant exists so that a later
/// resolved-context ratio is a different value and not the same number with a
/// better reputation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AbundancePrecision {
    /// Bulk tissue standing in for an unresolved cell type.
    Coarse,
    /// The resolved cell type's own profile.
    CellType,
}

/// How much paralog there is, relative to the disease gene it would stand in for.
///
/// This is a quantity, not a resemblance, and it is the question none of the
/// seven dimensions asks. A paralog can score well on every one of them and
/// still be present in amounts too small to compensate: dimension 4 scores the
/// paralog's own expression against a saturating curve and its pan-tissue
/// profile against the disease gene's shape, and neither of those is a ratio.
///
/// **Reported, never weighted.** It is deliberately not a [`DimensionStatus`]
/// and so cannot reach [`ParalogDimensions::composite`]. `OQ-12` was the stated
/// reason — a candidate measured low scored worse than one never measured, and
/// this measurement exists for some pairs and not others — and `D-047` removed
/// it: under the interval, an unmeasured dimension widens the bounds instead of
/// flattering the mean. What still blocks an eighth dimension is the weight.
/// `WEIGHTS` sums to 1.0 and every figure in `D-030`, `D-044` and `D-047` is a
/// share of that scale, so admitting an eighth entry means re-deriving all
/// eight and re-reading those records. That is a decision, not a refactor.
///
/// Numerator and denominator come from the same dataset, the same tissue and
/// the same units, because a ratio across sources describes neither of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "abundance", rename_all = "snake_case")]
pub enum ParalogAbundance {
    Measured {
        /// Paralog median TPM divided by the disease gene's, in `tissue`.
        ratio: f64,
        /// The tissue both were read in: of the case's target tissues, the one
        /// where the **disease gene** is highest. That is where the deficit is
        /// largest and so where a paralog has the most work to do; taking the
        /// maximum ratio instead would pick the tissue that flatters the
        /// paralog. `per_tissue` carries the rest so the choice is auditable.
        tissue: String,
        paralog_tpm: f64,
        disease_tpm: f64,
        units: String,
        precision: AbundancePrecision,
        /// Every target tissue where both genes were measured, in the order
        /// the case lists them. The losing lines are recorded, not discarded.
        per_tissue: Vec<(String, f64)>,
        provenance: Provenance,
    },
    /// No tissue where both genes were measured in one dataset.
    ///
    /// Not a ratio of zero and not a low score: an absent measurement. The
    /// same distinction `DimensionStatus::Unscored` draws, for the same reason.
    NotMeasured { reason: String },
}

impl ParalogAbundance {
    pub fn ratio(&self) -> Option<f64> {
        match self {
            Self::Measured { ratio, .. } => Some(*ratio),
            Self::NotMeasured { .. } => None,
        }
    }

    /// One line for a report, stating the basis rather than just the number.
    pub fn summary(&self) -> String {
        match self {
            Self::Measured {
                ratio,
                tissue,
                paralog_tpm,
                disease_tpm,
                units,
                precision,
                ..
            } => format!(
                "paralog is {ratio:.3}x the disease gene in {tissue} ({paralog_tpm:.2} vs {disease_tpm:.2} {units}, {})",
                match precision {
                    AbundancePrecision::Coarse => "bulk tissue, cell type unresolved",
                    AbundancePrecision::CellType => "resolved cell type",
                }
            ),
            Self::NotMeasured { reason } => format!("not measured: {reason}"),
        }
    }
}

/// Compute [`ParalogAbundance`] from the same GTEx records dimension 4 reads.
///
/// Requires both genes in one tissue from one dataset. Where the disease gene
/// is absent or zero there is no ratio to take, and the result says that
/// rather than returning a large number or a small one.
pub fn score_paralog_abundance(input: &ParalogScoringInput<'_>) -> ParalogAbundance {
    let Some((p_gtex, prov)) = input.paralog_gtex else {
        return ParalogAbundance::NotMeasured {
            reason: "GTEx v8 median expression not retrieved for paralog".into(),
        };
    };
    if input.target_tissues.is_empty() {
        return ParalogAbundance::NotMeasured {
            reason: "case states no target tissue, so there is no context to take a ratio in"
                .into(),
        };
    }

    let mut per_tissue: Vec<(String, f64)> = Vec::new();
    let mut best: Option<(String, f64, f64, f64, String)> = None;
    for q in input.target_tissues {
        let Some((p_tissue, p_tpm)) = max_target_tissue_tpm(p_gtex, std::slice::from_ref(q)) else {
            continue;
        };
        // Same tissue, same dataset: look the disease gene up by the exact
        // tissue id the paralog matched, never by the query string again.
        let Some(d) = input
            .disease_gtex
            .iter()
            .find(|r| r.tissue_site_detail_id == p_tissue)
        else {
            continue;
        };
        if d.median <= 0.0 {
            continue;
        }
        let ratio = p_tpm / d.median;
        per_tissue.push((p_tissue.clone(), ratio));
        let units = if d.unit.is_empty() {
            "TPM".to_string()
        } else {
            d.unit.clone()
        };
        match &best {
            Some((_, _, cur_disease, _, _)) if *cur_disease >= d.median => {}
            _ => best = Some((p_tissue, p_tpm, d.median, ratio, units)),
        }
    }

    match best {
        Some((tissue, paralog_tpm, disease_tpm, ratio, units)) => ParalogAbundance::Measured {
            ratio,
            tissue,
            paralog_tpm,
            disease_tpm,
            units,
            precision: AbundancePrecision::Coarse,
            per_tissue,
            provenance: prov.clone(),
        },
        None => ParalogAbundance::NotMeasured {
            reason: "no target tissue where both genes carry a non-zero GTEx v8 median".into(),
        },
    }
}

pub fn score_paralog(input: &ParalogScoringInput<'_>) -> ParalogDimensions {
    // 1. Sequence similarity (Ensembl Compara human protein alignment + HGNC family conservation).
    let (hom, hom_prov) = input.homology;
    let same_hgnc_family = match (input.disease_hgnc, input.paralog_hgnc) {
        (Some(d), Some((p, _))) => d
            .gene_group_id
            .iter()
            .any(|id| p.gene_group_id.contains(id)),
        _ => false,
    };
    let raw_seq = hom
        .mean_identity_fraction()
        .max(hom.target_identity_fraction());
    let seq_val = if same_hgnc_family {
        (raw_seq + 0.15).clamp(0.0, 1.0)
    } else {
        raw_seq
    };
    let family_note = if same_hgnc_family {
        " [same HGNC gene family]"
    } else {
        ""
    };
    let sequence_similarity = DimensionStatus::Scored {
        score: Confidence::new(seq_val).expect("clamped to [0, 1]"),
        summary: format!(
            "Ensembl Compara human protein alignment: query->paralog {:.1}% id ({:.1}% pos), paralog->query {:.1}% id ({:.1}% pos){family_note}",
            hom.source.perc_id, hom.source.perc_pos, hom.target.perc_id, hom.target.perc_pos
        ),
        provenance: hom_prov.clone(),
    };

    // 2. Structural similarity (Foldseek TM-align over AlphaFold models).
    let structural_similarity = match &input.structure {
        StructuralEvidence::Measured {
            tm_score,
            summary,
            provenance,
        } => DimensionStatus::Scored {
            score: Confidence::new(tm_score.clamp(0.0, 1.0)).expect("clamped"),
            summary: summary.clone(),
            provenance: provenance.clone(),
        },
        // Scored, at the floor: both structures existed and Foldseek found no
        // shared fold. That is a measurement, not a gap.
        StructuralEvidence::NoAlignment => DimensionStatus::Scored {
            score: Confidence::new(0.0).expect("in range"),
            summary: "Foldseek found no structural alignment between the two AlphaFold models"
                .into(),
            provenance: Provenance::inferred(
                vec![],
                "Foldseek TM-align returned no alignment for this pair",
            ),
        },
        StructuralEvidence::NoStructure { reason } => DimensionStatus::Unscored {
            reason: format!("no AlphaFold model to compare: {reason}"),
        },
        StructuralEvidence::NotRun => DimensionStatus::Unscored {
            reason: "Foldseek not run against AlphaFold structures (binary absent or \
                     --structures not supplied)"
                .into(),
        },
    };

    // 3. Substrate / enzymatic reaction overlap.
    let substrate_overlap = score_substrate_overlap(
        input.disease_hgnc,
        input.paralog_hgnc,
        input.co_citations.map(|(hits, _)| hits).unwrap_or(&[]),
    );

    // 4. Expression overlap in target tissues (real GTEx v8 TPM).
    let expression_overlap =
        score_expression_overlap(input.target_tissues, input.disease_gtex, input.paralog_gtex);

    // 5. Knockout phenotype overlap (Open Targets MGI/IMPC MP classes).
    let knockout_phenotype_overlap = match (input.disease_ot, input.paralog_ot) {
        (Some(d_ot), Some((p_ot, prov))) => {
            if let Some((jaccard, shared)) = mouse_phenotype_class_jaccard(d_ot, p_ot) {
                DimensionStatus::Scored {
                    score: Confidence::new(jaccard.clamp(0.0, 1.0)).expect("clamped"),
                    summary: format!(
                        "MGI/IMPC mouse phenotype class Jaccard = {jaccard:.2} ({} shared class(es): {})",
                        shared.len(),
                        if shared.is_empty() {
                            "none".to_string()
                        } else {
                            shared.join(", ")
                        }
                    ),
                    provenance: prov.clone(),
                }
            } else {
                DimensionStatus::Unscored {
                    reason: "One or both genes have no mouse knockout phenotype classes recorded in Open Targets".into(),
                }
            }
        }
        _ => DimensionStatus::Unscored {
            reason: "Open Targets mouse phenotype profile unavailable".into(),
        },
    };

    // 6. Published compensation / functional co-citation evidence (PubTator Step 2).
    // When PubTator `/search/` was actually queried and returned 0 hits, that is a
    // measured 0.0 (not `Unscored`), so a candidate with 0 papers is not rewarded by
    // shrinking its weight denominator.
    let published_compensation = match input.co_citations {
        Some((hits, search_prov)) => {
            if let Some(best) = best_compensation_hit(hits) {
                let raw = (0.55 + 0.15 * (hits.len() as f64)).clamp(0.0, 0.95);
                DimensionStatus::Scored {
                    score: Confidence::new(raw).expect("clamped"),
                    summary: format!(
                        "{} PubTator-indexed paper(s) linking disease gene and paralog; top hit {}: {:?}",
                        hits.len(),
                        best.pmid,
                        best.title
                    ),
                    provenance: best.primary_provenance(None),
                }
            } else {
                DimensionStatus::Scored {
                    score: Confidence::new(0.0).unwrap(),
                    summary: "0 co-publications linking disease gene and paralog in PubTator 3"
                        .into(),
                    provenance: search_prov.clone(),
                }
            }
        }
        None => DimensionStatus::Unscored {
            reason: "PubTator 3 co-citation search not executed".into(),
        },
    };

    // 7. Functional redundancy (CRISPR double-knockout screens: enAsCas12a / De Kegel).
    let functional_redundancy = match &input.redundancy {
        RedundancyEvidence::Measured {
            score,
            summary,
            provenance,
        } => DimensionStatus::Scored {
            score: Confidence::new(score.clamp(0.0, 1.0)).expect("clamped"),
            summary: summary.clone(),
            provenance: provenance.clone(),
        },
        RedundancyEvidence::NotInformative { reason } => DimensionStatus::Unscored {
            reason: reason.clone(),
        },
        RedundancyEvidence::PairNotCovered { dataset, pairs } => DimensionStatus::Unscored {
            reason: format!(
                "not screened: {dataset} covers {pairs} paralog pair(s) and this is not one of them"
            ),
        },
        RedundancyEvidence::NotLoaded => DimensionStatus::Unscored {
            reason: "CRISPR double-knockout paralog buffering dataset (enAsCas12a / De Kegel) not loaded".into(),
        },
    };

    ParalogDimensions {
        sequence_similarity,
        structural_similarity,
        substrate_overlap,
        expression_overlap,
        knockout_phenotype_overlap,
        published_compensation,
        functional_redundancy,
    }
}

/// Select the best primary co-citation paper from a PubTator search result list.
///
/// Prefers papers whose title or snippet explicitly discusses compensation,
/// paralog/isozyme redundancy, shared substrates, or deficiency over generic
/// multi-gene omics or acronym-collision hits.
pub fn best_compensation_hit(hits: &[SearchHit]) -> Option<&SearchHit> {
    const KEYWORDS: &[&str] = &[
        "compensat",
        "paralog",
        "isozyme",
        "isoform",
        "substrate",
        "phosphorylat",
        "redundant",
        "redundancy",
        "deficiency",
        "synthase",
        "synthetase",
        "kinase",
    ];
    hits.iter()
        .find(|h| {
            let text = format!("{} {}", h.title, h.clean_snippet()).to_ascii_lowercase();
            KEYWORDS.iter().any(|kw| text.contains(kw))
        })
        .or_else(|| hits.first())
}

fn score_substrate_overlap(
    disease_hgnc: Option<&HgncDoc>,
    paralog_hgnc: Option<(&HgncDoc, &Provenance)>,
    co_citations: &[SearchHit],
) -> DimensionStatus {
    // 1. Direct primary literature reporting shared substrate phosphorylation / compensation.
    if let Some(hit) = co_citations.iter().find(|h| {
        let s = h.clean_snippet().to_ascii_lowercase();
        s.contains("substrate") || s.contains("phosphorylat") || s.contains("compensat")
    }) {
        return DimensionStatus::Scored {
            score: Confidence::new(0.90).unwrap(),
            summary: format!(
                "Primary literature reports shared substrate/activity ({}): {}",
                hit.pmid,
                hit.clean_snippet()
            ),
            provenance: hit.primary_provenance(None),
        };
    }

    if let (Some(d), Some((p, prov))) = (disease_hgnc, paralog_hgnc) {
        let shared_ec: Vec<&String> = d
            .enzyme_id
            .iter()
            .filter(|ec| p.enzyme_id.contains(ec))
            .collect();
        let shared_group: Vec<&String> = d
            .gene_group
            .iter()
            .filter(|g| p.gene_group.contains(g))
            .collect();

        if !shared_ec.is_empty() {
            let score = if !shared_group.is_empty() { 0.85 } else { 0.75 };
            return DimensionStatus::Scored {
                score: Confidence::new(score).unwrap(),
                summary: format!(
                    "Shared Enzyme Commission classification in HGNC: EC {}",
                    shared_ec
                        .into_iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                provenance: prov.clone(),
            };
        }

        if !shared_group.is_empty() {
            return DimensionStatus::Scored {
                score: Confidence::new(0.50).unwrap(),
                summary: format!(
                    "Shared HGNC gene family ({}), specific substrate overlap unconfirmed",
                    shared_group
                        .into_iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                provenance: prov.clone(),
            };
        }

        // Both HGNC records were inspected and share neither EC number nor gene family.
        return DimensionStatus::Scored {
            score: Confidence::new(0.10).unwrap(),
            summary: "Distinct HGNC gene family and no shared EC number or substrate citation"
                .into(),
            provenance: prov.clone(),
        };
    }

    DimensionStatus::Unscored {
        reason: "HGNC enzyme/family annotations not available".into(),
    }
}

fn score_expression_overlap(
    target_tissues: &[String],
    disease_gtex: &[TissueExpression],
    paralog_gtex: Option<(&[TissueExpression], &Provenance)>,
) -> DimensionStatus {
    let Some((p_gtex, prov)) = paralog_gtex else {
        return DimensionStatus::Unscored {
            reason: "GTEx v8 median expression not retrieved for paralog".into(),
        };
    };
    if p_gtex.is_empty() {
        return DimensionStatus::Unscored {
            reason: "GTEx v8 returned 0 tissue expression rows for paralog".into(),
        };
    }

    let target_match = if target_tissues.is_empty() {
        None
    } else {
        max_target_tissue_tpm(p_gtex, target_tissues)
    };
    let cosine = log_tpm_cosine_similarity(disease_gtex, p_gtex);

    match (target_match, cosine) {
        (Some((tissue, tpm)), maybe_cos) => {
            // Convert target-tissue TPM into a [0, 1] expression adequacy score:
            // log2(1 + TPM) / log2(1 + 31) saturates around 31 TPM, combined with
            // pan-tissue cosine similarity when available.
            let tpm_score = ((1.0 + tpm.max(0.0)).log2() / 5.0).clamp(0.0, 1.0);
            let combined = match maybe_cos {
                Some(c) => (0.7 * tpm_score + 0.3 * c).clamp(0.0, 1.0),
                None => tpm_score,
            };
            let cos_note = maybe_cos
                .map(|c| format!(", pan-tissue log-TPM cosine = {c:.2}"))
                .unwrap_or_default();
            DimensionStatus::Scored {
                score: Confidence::new(combined).unwrap(),
                summary: format!("GTEx v8 median expression in {tissue} = {tpm:.2} TPM{cos_note}"),
                provenance: prov.clone(),
            }
        }
        (None, Some(c)) => DimensionStatus::Scored {
            score: Confidence::new(c).unwrap(),
            summary: format!("GTEx v8 pan-tissue log-TPM cosine similarity = {c:.2}"),
            provenance: prov.clone(),
        },
        (None, None) => DimensionStatus::Unscored {
            reason: "Target tissue not matched in GTEx v8 and no shared tissue profile".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use dr_core::ids::Pmid;
    use dr_core::provenance::DbSource;
    use dr_sources::ensembl::HomologyMember;

    fn sample_prov() -> Provenance {
        Provenance::database(DbSource::Ensembl, "ENSG00000185100", Utc::now())
    }

    fn sample_homology() -> ParalogHomology {
        ParalogHomology {
            homology_type: "within_species_paralog".into(),
            taxonomy_level: "Vertebrata".into(),
            source: HomologyMember {
                id: "ENSG00000185100".into(),
                protein_id: "ENSP1".into(),
                species: "homo_sapiens".into(),
                taxon_id: 9606,
                perc_id: 75.27,
                perc_pos: 86.43,
            },
            target: HomologyMember {
                id: "ENSG00000035687".into(),
                protein_id: "ENSP2".into(),
                species: "homo_sapiens".into(),
                taxon_id: 9606,
                perc_id: 75.44,
                perc_pos: 86.62,
            },
        }
    }

    #[test]
    fn unscored_dimensions_report_explicitly_and_do_not_drag_composite_to_zero() {
        let p = sample_prov();
        let hom = sample_homology();
        let dims = score_paralog(&ParalogScoringInput {
            homology: (&hom, &p),
            disease_hgnc: None,
            paralog_hgnc: None,
            target_tissues: &[],
            disease_gtex: &[],
            paralog_gtex: None,
            disease_ot: None,
            paralog_ot: None,
            co_citations: None,
            structure: StructuralEvidence::NotRun,
            redundancy: RedundancyEvidence::NotLoaded,
        });
        assert_eq!(dims.scored_count(), 1);
        assert!(!dims.structural_similarity.is_scored());
        assert!(!dims.functional_redundancy.is_scored());
        // One dimension of seven, at weight 0.20. The point estimate is 0.7544
        // and it is a statement about sequence similarity wearing the
        // composite's clothes: the interval the evidence actually pins the
        // seven-dimension mean to is 0.80 wide, four fifths of the scale.
        let c = dims.composite();
        assert!((c.point_estimate().unwrap() - 0.7544).abs() < 1e-4);
        assert!((c.floor() - 0.1509).abs() < 1e-4);
        assert!((c.ceiling() - 0.9509).abs() < 1e-4);
        assert!((c.unknown_weight() - 0.80).abs() < 1e-9);
    }

    #[test]
    fn scores_all_seven_dimensions_when_data_is_present() {
        let p = sample_prov();
        let hom = sample_homology();
        let d_hgnc = HgncDoc {
            hgnc_id: "HGNC:293".into(),
            symbol: "ADSS1".into(),
            name: String::new(),
            prev_symbol: vec!["ADSSL1".into()],
            alias_symbol: vec![],
            ensembl_gene_id: Some("ENSG00000185100".into()),
            entrez_id: Some("122622".into()),
            uniprot_ids: vec!["Q8N142".into()],
            location: Some("14q32.33".into()),
            enzyme_id: vec!["6.3.4.4".into()],
            gene_group: vec!["Adenylosuccinate synthase family".into()],
            gene_group_id: vec![4107],
        };
        let p_hgnc = HgncDoc {
            symbol: "ADSS2".into(),
            ..d_hgnc.clone()
        };
        let gtex = vec![TissueExpression {
            median: 12.5,
            tissue_site_detail_id: "Muscle_Skeletal".into(),
            ontology_id: "UBERON:0001134".into(),
            gencode_id: "ENSG00000035687.13".into(),
            gene_symbol: "ADSS2".into(),
            unit: "TPM".into(),
        }];
        let hits = [SearchHit {
            pmid: Pmid::new(38326557).unwrap(),
            title: "Compensation study".into(),
            journal: "Mol Psychiatry".into(),
            authors: vec![],
            date: None,
            doi: None,
            pmcid: None,
            text_hl: "CDKL2 phosphorylates CDKL5 substrates in the brain.".into(),
        }];
        let ot = TargetProfile {
            id: "ENSG00000185100".into(),
            approved_symbol: "ADSS1".into(),
            safety_liabilities: vec![],
            hallmarks: None,
            mouse_phenotypes: vec![dr_sources::opentargets::MousePhenotype {
                model_phenotype_id: "MP:0000751".into(),
                model_phenotype_label: "myopathy".into(),
                model_phenotype_classes: vec![dr_sources::opentargets::PhenotypeClass {
                    id: "MP:0005369".into(),
                    label: "muscle phenotype".into(),
                }],
            }],
        };

        let dims = score_paralog(&ParalogScoringInput {
            homology: (&hom, &p),
            disease_hgnc: Some(&d_hgnc),
            paralog_hgnc: Some((&p_hgnc, &p)),
            target_tissues: &["Muscle_Skeletal".to_string()],
            disease_gtex: &gtex,
            paralog_gtex: Some((&gtex, &p)),
            disease_ot: Some(&ot),
            paralog_ot: Some((&ot, &p)),
            co_citations: Some((&hits, &p)),
            structure: StructuralEvidence::Measured {
                tm_score: 0.88,
                summary: "fixture TM-score".into(),
                provenance: p.clone(),
            },
            redundancy: RedundancyEvidence::Measured {
                score: 0.91,
                summary: "enAsCas12a synthetic lethal hit".into(),
                provenance: p.clone(),
            },
        });
        assert_eq!(dims.scored_count(), 7);
        // All seven scored, so nothing is unknown and the interval is a point.
        let c = dims.composite();
        assert!(c.point_estimate().unwrap() > 0.8);
        assert_eq!(c.unknown_weight(), 0.0);
        assert_eq!(c.floor(), c.ceiling());

        // Also test EC fallback, shared family without EC, and distinct family.
        let dims_ec = score_paralog(&ParalogScoringInput {
            homology: (&hom, &p),
            disease_hgnc: Some(&d_hgnc),
            paralog_hgnc: Some((&p_hgnc, &p)),
            target_tissues: &[],
            disease_gtex: &gtex,
            paralog_gtex: Some((&gtex, &p)),
            disease_ot: Some(&ot),
            paralog_ot: Some((
                &TargetProfile {
                    mouse_phenotypes: vec![],
                    ..ot.clone()
                },
                &p,
            )),
            co_citations: Some((&[], &p)),
            structure: StructuralEvidence::NotRun,
            redundancy: RedundancyEvidence::NotLoaded,
        });
        assert!(dims_ec.substrate_overlap.is_scored());
        assert_eq!(dims_ec.published_compensation.score(), Some(0.0));
        assert!(!dims_ec.knockout_phenotype_overlap.is_scored());

        let mut family_only = p_hgnc.clone();
        family_only.enzyme_id.clear();
        let dims_fam = score_paralog(&ParalogScoringInput {
            homology: (&hom, &p),
            disease_hgnc: Some(&d_hgnc),
            paralog_hgnc: Some((&family_only, &p)),
            target_tissues: &["Brain".into()],
            disease_gtex: &[],
            paralog_gtex: Some((&[], &p)),
            disease_ot: None,
            paralog_ot: None,
            co_citations: None,
            structure: StructuralEvidence::NotRun,
            redundancy: RedundancyEvidence::NotLoaded,
        });
        assert_eq!(dims_fam.substrate_overlap.score(), Some(0.50));
        assert!(!dims_fam.expression_overlap.is_scored());

        let mut distinct = family_only;
        distinct.gene_group.clear();
        distinct.gene_group_id.clear();
        let dims_dist = score_paralog(&ParalogScoringInput {
            homology: (&hom, &p),
            disease_hgnc: Some(&d_hgnc),
            paralog_hgnc: Some((&distinct, &p)),
            target_tissues: &[],
            disease_gtex: &[],
            paralog_gtex: None,
            disease_ot: None,
            paralog_ot: None,
            co_citations: None,
            structure: StructuralEvidence::NotRun,
            redundancy: RedundancyEvidence::NotLoaded,
        });
        assert_eq!(dims_dist.substrate_overlap.score(), Some(0.10));
    }

    fn tx(tissue: &str, median: f64, unit: &str) -> TissueExpression {
        TissueExpression {
            median,
            tissue_site_detail_id: tissue.into(),
            ontology_id: String::new(),
            gencode_id: "ENSG00000000000.1".into(),
            gene_symbol: "G".into(),
            unit: unit.into(),
        }
    }

    fn scoring_input<'a>(
        hom: &'a ParalogHomology,
        p: &'a Provenance,
        tissues: &'a [String],
        disease_gtex: &'a [TissueExpression],
        paralog_gtex: Option<&'a [TissueExpression]>,
    ) -> ParalogScoringInput<'a> {
        ParalogScoringInput {
            homology: (hom, p),
            disease_hgnc: None,
            paralog_hgnc: None,
            target_tissues: tissues,
            disease_gtex,
            paralog_gtex: paralog_gtex.map(|g| (g, p)),
            disease_ot: None,
            paralog_ot: None,
            co_citations: None,
            structure: StructuralEvidence::NotRun,
            redundancy: RedundancyEvidence::NotLoaded,
        }
    }

    #[test]
    fn abundance_is_read_where_the_disease_gene_is_highest_and_every_tissue_is_kept() {
        let (p, hom) = (sample_prov(), sample_homology());
        let disease = vec![
            tx("Brain_Cerebellum", 20.0, ""),
            tx("Brain_Cortex", 8.0, ""),
        ];
        let paralog = vec![tx("Brain_Cerebellum", 1.0, ""), tx("Brain_Cortex", 4.0, "")];
        // Whichever order the case lists them in, the ratio is taken where
        // the deficit is largest, not where it flatters the paralog.
        for order in [
            ["Brain_Cerebellum".to_string(), "Brain_Cortex".to_string()],
            ["Brain_Cortex".to_string(), "Brain_Cerebellum".to_string()],
        ] {
            let a =
                score_paralog_abundance(&scoring_input(&hom, &p, &order, &disease, Some(&paralog)));
            let ParalogAbundance::Measured {
                ratio,
                tissue,
                units,
                per_tissue,
                precision,
                ..
            } = &a
            else {
                panic!("expected a measurement, got {a:?}");
            };
            assert_eq!(tissue, "Brain_Cerebellum");
            assert!((ratio - 0.05).abs() < 1e-12);
            // GTEx left the unit blank; the ratio's units are still stated.
            assert_eq!(units, "TPM");
            assert_eq!(*precision, AbundancePrecision::Coarse);
            assert_eq!(per_tissue.len(), 2);
            assert_eq!(per_tissue[0].0, order[0]);
            assert!(a.summary().contains("bulk tissue, cell type unresolved"));
        }
    }

    #[test]
    fn abundance_is_not_measured_rather_than_zero_or_infinite() {
        let (p, hom) = (sample_prov(), sample_homology());
        let cortex = ["Brain_Cortex".to_string()];
        let paralog = vec![tx("Brain_Cortex", 4.0, "TPM"), tx("Lung", 2.0, "TPM")];

        let reason = |a: ParalogAbundance| match a {
            ParalogAbundance::NotMeasured { reason } => reason,
            other => panic!("expected NotMeasured, got {other:?}"),
        };
        assert!(
            reason(score_paralog_abundance(&scoring_input(
                &hom,
                &p,
                &cortex,
                &[],
                None
            )))
            .contains("not retrieved")
        );
        assert!(
            reason(score_paralog_abundance(&scoring_input(
                &hom,
                &p,
                &[],
                &[],
                Some(&paralog)
            )))
            .contains("no target tissue")
        );
        // The paralog is measured in the tissue and the disease gene is not.
        let elsewhere = vec![tx("Lung", 3.0, "TPM")];
        let a = score_paralog_abundance(&scoring_input(
            &hom,
            &p,
            &cortex,
            &elsewhere,
            Some(&paralog),
        ));
        assert!(reason(a).contains("both genes"));
        // A disease gene at zero has no ratio to take, not an infinite one.
        let silent = vec![tx("Brain_Cortex", 0.0, "TPM")];
        let a = score_paralog_abundance(&scoring_input(&hom, &p, &cortex, &silent, Some(&paralog)));
        assert_eq!(a.ratio(), None);
        // A target tissue GTEx does not carry for the paralog.
        let a = score_paralog_abundance(&scoring_input(
            &hom,
            &p,
            &["Kidney_Cortex".to_string()],
            &silent,
            Some(&paralog),
        ));
        assert!(reason(a).contains("both genes"));
    }

    #[test]
    fn a_resolved_cell_type_says_so_in_its_summary() {
        let a = ParalogAbundance::Measured {
            ratio: 0.5,
            tissue: "NGN2 neurons".into(),
            paralog_tpm: 2.0,
            disease_tpm: 4.0,
            units: "TPM".into(),
            precision: AbundancePrecision::CellType,
            per_tissue: vec![],
            provenance: sample_prov(),
        };
        assert!(a.summary().contains("resolved cell type"));
        assert_eq!(a.ratio(), Some(0.5));
    }

    #[test]
    fn structure_evidence_maps_to_dimension_two_by_what_was_actually_done() {
        let (p, hom) = (sample_prov(), sample_homology());
        let with = |structure: StructuralEvidence| {
            let mut i = scoring_input(&hom, &p, &[], &[], None);
            i.structure = structure;
            score_paralog(&i).structural_similarity
        };
        // Both models existed and no fold was shared: a measurement at zero,
        // which narrows the interval like any other.
        assert_eq!(with(StructuralEvidence::NoAlignment).score(), Some(0.0));
        match with(StructuralEvidence::NoStructure {
            reason: "RYR1 has no AlphaFold model".into(),
        }) {
            DimensionStatus::Unscored { reason } => assert!(reason.contains("RYR1")),
            other => panic!("expected Unscored, got {other:?}"),
        }
        // An out-of-range TM-score is clamped, never passed through.
        assert_eq!(
            with(StructuralEvidence::Measured {
                tm_score: 1.2,
                summary: "s".into(),
                provenance: p.clone(),
            })
            .score(),
            Some(1.0)
        );
    }

    #[test]
    fn mouse_phenotypes_with_no_shared_class_score_zero_and_say_none() {
        let (p, hom) = (sample_prov(), sample_homology());
        let profile = |class: &str| TargetProfile {
            id: "ENSG0".into(),
            approved_symbol: "G".into(),
            safety_liabilities: vec![],
            hallmarks: None,
            mouse_phenotypes: vec![dr_sources::opentargets::MousePhenotype {
                model_phenotype_id: "MP:1".into(),
                model_phenotype_label: "l".into(),
                model_phenotype_classes: vec![dr_sources::opentargets::PhenotypeClass {
                    id: class.into(),
                    label: class.into(),
                }],
            }],
        };
        let (d, q) = (profile("MP:0005369"), profile("MP:0005376"));
        let mut i = scoring_input(&hom, &p, &[], &[], None);
        i.disease_ot = Some(&d);
        i.paralog_ot = Some((&q, &p));
        match score_paralog(&i).knockout_phenotype_overlap {
            DimensionStatus::Scored { score, summary, .. } => {
                assert_eq!(score.get(), 0.0);
                assert!(summary.contains("0 shared class(es): none"), "{summary}");
            }
            other => panic!("expected a scored zero, got {other:?}"),
        }
    }

    #[test]
    fn expression_with_no_matched_tissue_and_no_shared_profile_is_unscored() {
        let (p, hom) = (sample_prov(), sample_homology());
        let paralog = vec![tx("Lung", 2.0, "TPM")];
        let tissues = ["Brain_Cortex".to_string()];
        let dims = score_paralog(&scoring_input(&hom, &p, &tissues, &[], Some(&paralog)));
        match dims.expression_overlap {
            DimensionStatus::Unscored { reason } => {
                assert!(reason.contains("not matched"), "{reason}")
            }
            other => panic!("expected Unscored, got {other:?}"),
        }
        // With a shared profile and no target tissue, cosine alone scores it.
        let disease = vec![tx("Lung", 3.0, "TPM")];
        let dims = score_paralog(&scoring_input(&hom, &p, &tissues, &disease, Some(&paralog)));
        assert!(dims.expression_overlap.is_scored());
    }
}
