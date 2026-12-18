//! Layer 1 — Target Selection (`ARCHITECTURE.md` §2 & §3).
//!
//! Answers: **"Which gene should we perturb, and in which direction?"**
//!
//! Output is a ranked list of [`TargetCandidate`]s (each carrying a Slot-1
//! [`dr_core::Evidence`] record, a 7-dimension [`ParalogDimensions`] breakdown,
//! and a [`CeilingAssessment`]) — or an explicit [`Layer1Verdict::Abstained`]
//! when no safe, mechanistically valid target exists.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod case;
pub mod ceiling;
pub mod paralog;

pub use case::{
    BiologicalSex, CaseError, CaseInput, MolecularConsequence, VariantAssessment, Zygosity,
};
pub use ceiling::{CeilingAssessment, CeilingFlag, evaluate_ceiling};
pub use paralog::{
    AbundancePrecision, CompositeScore, DimensionStatus, ParalogAbundance, ParalogDimensions,
    ParalogScoringInput, RankDecision, RedundancyEvidence, StructuralEvidence, score_paralog,
    score_paralog_abundance,
};

use chrono::Utc;
use dr_core::ids::EvidenceId;
use dr_core::provenance::DbSource;
use dr_core::{ClaimType, Confidence, Direction, Evidence, GeneClass, GeneRef, Provenance};
use dr_rank::WeightVector;
use dr_sources::cache::CacheKey;
use dr_sources::ensembl::{self, ParalogHomology};
use dr_sources::gtex::{self, TissueExpression};
use dr_sources::hgnc::{self, HgncDoc};
use dr_sources::http::{FetchError, Fetcher};
use dr_sources::opentargets::{self, TargetProfile};
use dr_sources::pubtator::{self, EntityId, Relation, SearchHit};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Layer1Error {
    #[error(transparent)]
    Case(#[from] CaseError),
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error(transparent)]
    Hgnc(#[from] hgnc::HgncError),
    #[error(transparent)]
    Ensembl(#[from] ensembl::EnsemblError),
    #[error(transparent)]
    Gtex(#[from] gtex::GtexError),
    #[error(transparent)]
    OpenTargets(#[from] opentargets::OpenTargetsError),
    #[error(transparent)]
    PubTator(#[from] pubtator::PubTatorError),
    #[error(transparent)]
    Id(#[from] dr_core::ids::IdError),
    #[error("HGNC could not resolve symbol {symbol:?} (tried current and prev_symbol)")]
    UnresolvedDiseaseGene { symbol: String },
}

/// Mechanistic role of a Layer 1 target recommendation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetRole {
    CompensatingParalog,
    DiseaseGeneResidualAllele,
    DiseaseGeneDirectInhibition,
}

/// One target gene recommended by Layer 1 to pass into Layer 2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TargetCandidate {
    pub target: GeneRef,
    pub role: TargetRole,
    pub direction: Direction,
    /// The weighted mean over the dimensions that were scored -- a point
    /// estimate under the assumption that the unscored ones resemble them, and
    /// the figure Slot 1's confidence carries. Read it next to `composite`,
    /// which says how much of it is arithmetic (`D-047`).
    pub composite_score: f64,
    /// The same composite as the interval the evidence pins it to. This is what
    /// compares between two candidates; `composite_score` does not, because
    /// measuring a dimension and getting a low number lowers it (`OQ-12`).
    pub composite: CompositeScore,
    pub scored_dimensions: usize,
    pub rationale: String,
    /// Slot-1 evidence record (`TargetJustification`) ready for [`dr_core::CandidateBuilder`].
    pub slot1_evidence: Evidence,
    pub ceiling: CeilingAssessment,
    pub dimensions: Option<ParalogDimensions>,
    /// How much of this paralog there is relative to the disease gene it would
    /// stand in for (`D-044`). Reported next to `composite_score`, never inside
    /// it: see [`ParalogAbundance`] for why it is not an eighth dimension.
    pub abundance: ParalogAbundance,
    /// What this target's product does (`D-044`), and the UniProt keyword that
    /// decided it. It sets the ceiling an abundance measurement can reach:
    /// for a kinase, no transcript measurement shows that substrates got
    /// phosphorylated, however large it is.
    pub class: GeneClass,
    pub class_source: Option<String>,
}

/// A paralog evaluated by Layer 1 and dropped before Layer 2 due to its upregulation ceiling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DroppedParalog {
    pub target: GeneRef,
    pub reason: String,
    pub ceiling: CeilingAssessment,
}

/// Layer 1's conclusion for a case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Layer1Verdict {
    Targets {
        candidates: Vec<TargetCandidate>,
        dropped: Vec<DroppedParalog>,
    },
    Abstained {
        reason: String,
        dropped: Vec<DroppedParalog>,
        would_change_this: Vec<String>,
    },
}

/// Whether the first row of the ranked candidate list is a finding (`D-047`).
///
/// The list is sorted by `composite_score`, which is a point estimate, so the
/// first row always exists and is always deterministic. Whether it *means*
/// anything is this type's question, and it is separate for `D-042`'s reason: a
/// list position is not an answer, and a report that quotes one as though it
/// were cannot say when it is wrong.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "top_rank", rename_all = "snake_case")]
pub enum TopRank {
    /// Layer 1 produced no candidates, so there is no first position.
    NoCandidates,
    /// The leader's composite floor clears every other candidate's ceiling: it
    /// is first whatever the unscored dimensions turn out to be.
    Decided {
        symbol: String,
        /// How far the leader's floor clears the highest rival ceiling. The
        /// tightest of the margins, not the average.
        margin: f64,
    },
    /// At least one other candidate's ceiling reaches the leader's floor, so
    /// values the unscored dimensions could take would reorder them. The lead
    /// is not a finding against the candidates in `contested_by`, however large
    /// the gap between their point estimates.
    Contested {
        symbol: String,
        /// Every candidate whose interval reaches the leader's floor, in list
        /// order.
        contested_by: Vec<String>,
        /// How many candidates the lead *is* decided against. Reported because
        /// "contested" alone understates a lead that holds against 24 of 25.
        decided_against: usize,
    },
}

impl Layer1Verdict {
    /// Whether this verdict's top-ranked candidate is first on the evidence or
    /// only first in the list (`D-047`).
    pub fn top_rank(&self) -> TopRank {
        let Self::Targets { candidates, .. } = self else {
            return TopRank::NoCandidates;
        };
        let Some(leader) = candidates.first() else {
            return TopRank::NoCandidates;
        };
        let symbol = leader.target.symbol().to_string();
        let mut contested_by = Vec::new();
        let mut tightest = f64::INFINITY;
        for other in &candidates[1..] {
            match leader.composite.outranks(&other.composite) {
                RankDecision::Decided { margin } => tightest = tightest.min(margin),
                RankDecision::Undecided { .. } => {
                    contested_by.push(other.target.symbol().to_string())
                }
            }
        }
        if contested_by.is_empty() {
            TopRank::Decided {
                symbol,
                // A sole candidate is decided against nothing, so there is no
                // margin to quote.
                margin: if tightest.is_finite() { tightest } else { 0.0 },
            }
        } else {
            TopRank::Contested {
                symbol,
                decided_against: candidates.len() - 1 - contested_by.len(),
                contested_by,
            }
        }
    }
}

/// Full structured report produced by Layer 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer1Report {
    pub case: CaseInput,
    pub disease_gene: GeneRef,
    pub variant_assessment: VariantAssessment,
    pub verdict: Layer1Verdict,
    /// The weight vector every composite in this report is a share of
    /// (`D-072`).
    ///
    /// A composite is a weighted mean, so a figure quoted without its weights
    /// cannot be reproduced and two reports' figures cannot be compared. It
    /// rides on the report rather than being looked up, for the reason
    /// `D-051` gives for diagnostics generally: a reader audits what the
    /// report carries, not what a global happened to hold at the time. It is
    /// also what `bench/ablation/dimension_ablation.py` reads, so the probe no
    /// longer keeps its own copy of seven numbers that can silently disagree
    /// with the run it is measuring.
    pub weights: dr_rank::WeightVector,
}

/// Pre-fetched bundle for one candidate paralog, used by [`evaluate_case`] so
/// the entire scoring, ceiling-gating, and ranking pipeline is deterministically
/// testable offline.
#[derive(Debug, Clone)]
pub struct ParalogBundle {
    /// What this paralog's product does, and the keyword that decided it
    /// (`D-044`). `Unclassified` when UniProt had no accession or no matching
    /// keyword -- an answer, not a failure.
    pub class: (GeneClass, Option<String>),
    pub gene: GeneRef,
    pub homology: ParalogHomology,
    pub homology_provenance: Provenance,
    pub hgnc: Option<(HgncDoc, Provenance)>,
    pub gtex: Option<(Vec<TissueExpression>, Provenance)>,
    pub opentargets: Option<(TargetProfile, Provenance)>,
    pub pubtator_relations: Vec<Relation>,
    pub pubtator_relations_provenance: Option<Provenance>,
    pub co_citations: Vec<SearchHit>,
    pub co_citations_provenance: Option<Provenance>,
    pub structure: StructuralEvidence,
    pub redundancy: RedundancyEvidence,
}

/// Is a cancer-cell proliferation readout relevant to this case's tissue?
///
/// Every published paralog double-knockout screen reads out fitness in cancer
/// lines. For a proliferative context that is the right question. For brain or
/// skeletal muscle it is not: CDKL5's relevant activity is substrate
/// phosphorylation in neurons, and A549's growth does not depend on it, so a
/// null interaction there says nothing about whether CDKL2 can cover for it
/// where it matters (`D-024`).
///
/// Deliberately conservative — unknown tissue counts as *not* relevant, so an
/// unrecognised context suppresses a negative rather than asserting one.
fn fitness_readout_is_relevant(target_tissues: &[String]) -> bool {
    // `D-032`: delegated to `dr_core::tissue`, which classifies by category
    // rather than substring. The previous rule listed brain, muscle, nerve and
    // neuro and so missed heart, whose cardiomyocytes are equally post-mitotic;
    // it also silently accepted a tissue name it could not interpret.
    dr_core::tissue::fitness_readout_is_relevant(target_tissues)
}

/// Everything already resolved about the disease gene itself, as one
/// argument.
///
/// The same reason [`Layer1Inputs`] is one struct: five positional arguments
/// of which three are borrowed and two are optional is a call nobody reads,
/// and the first thing that goes wrong in one is an argument landing in the
/// wrong slot.
#[derive(Debug, Clone, Copy)]
pub struct DiseaseContext<'a> {
    pub hgnc: &'a HgncDoc,
    pub hgnc_provenance: &'a Provenance,
    pub gtex: &'a [TissueExpression],
    /// `None` when Open Targets was not consulted, which leaves dimension 5
    /// `Unscored` rather than scoring it at the floor (`D-023`).
    pub opentargets: Option<&'a TargetProfile>,
}

/// Pure, deterministic Layer 1 evaluation over pre-fetched inputs.
pub fn evaluate_case(
    case: &CaseInput,
    disease_gene: GeneRef,
    disease: DiseaseContext<'_>,
    paralogs: Vec<ParalogBundle>,
    weights: &WeightVector,
) -> Layer1Report {
    let DiseaseContext {
        hgnc: disease_hgnc,
        hgnc_provenance: disease_hgnc_provenance,
        gtex: disease_gtex,
        opentargets: disease_ot,
    } = disease;
    let variant_assessment = VariantAssessment::evaluate(case, disease_hgnc.is_x_linked());
    let mut candidates = Vec::new();
    let mut dropped = Vec::new();

    // 1. If a functional/hypomorphic allele of the disease gene remains in affected cells,
    //    include direct upregulation of the disease gene itself.
    if variant_assessment.direct_upregulation_permitted {
        let base_score = if case.consequence == MolecularConsequence::HypomorphicMissense {
            0.75
        } else {
            0.55
        };
        let rationale = format!(
            "Direct upregulation of {} ({:?} retains an active wild-type or hypomorphic allele in affected cells)",
            disease_gene, case.consequence
        );
        let slot1 = Evidence {
            id: EvidenceId::new(format!("slot1-direct-{}", disease_gene.symbol())).unwrap(),
            claim: ClaimType::RegulatesExpressionOf,
            subject: disease_gene.symbol().to_string(),
            object: case.disease_name.clone(),
            provenance: disease_hgnc_provenance.clone(),
            confidence: Confidence::new(base_score).unwrap(),
            statement: rationale.clone(),
        };
        candidates.push(TargetCandidate {
            target: disease_gene.clone(),
            role: TargetRole::DiseaseGeneResidualAllele,
            direction: Direction::Up,
            composite_score: base_score,
            // A route prior, not a mean of the seven dimensions, which do not
            // describe the disease gene's own residual allele.
            composite: CompositeScore::NotApplicable,
            scored_dimensions: 0,
            rationale,
            slot1_evidence: slot1,
            ceiling: CeilingAssessment {
                risk_tier: dr_core::RiskTier::Low,
                flags: vec![],
            },
            dimensions: None,
            // This route targets the disease gene's own residual allele, so
            // there is no paralog and no ratio to take -- distinct from a
            // paralog whose abundance we failed to measure.
            abundance: ParalogAbundance::NotMeasured {
                reason: "target is the disease gene itself, not a paralog".into(),
            },
            class: GeneClass::Unclassified,
            class_source: None,
        });
    }

    // 2. If paralog upregulation is permitted, score and ceiling-gate each paralog.
    if variant_assessment.paralog_upregulation_permitted {
        for b in paralogs {
            let ot_pair = b.opentargets.as_ref().map(|(t, p)| (t, p));
            let ceiling = evaluate_ceiling(
                ot_pair,
                &b.pubtator_relations,
                b.pubtator_relations_provenance.as_ref(),
            );
            if ceiling.blocks_target() {
                let reason = ceiling
                    .flags
                    .iter()
                    .map(|f| f.summary.as_str())
                    .collect::<Vec<_>>()
                    .join("; ");
                dropped.push(DroppedParalog {
                    target: b.gene,
                    reason: format!("Blocked by prohibitive upregulation ceiling: {reason}"),
                    ceiling,
                });
                continue;
            }

            let co_cit_arg = b
                .co_citations_provenance
                .as_ref()
                .map(|p| (b.co_citations.as_slice(), p));

            let scoring_input = ParalogScoringInput {
                homology: (&b.homology, &b.homology_provenance),
                disease_hgnc: Some(disease_hgnc),
                paralog_hgnc: b.hgnc.as_ref().map(|(h, p)| (h, p)),
                target_tissues: &case.target_tissues,
                disease_gtex,
                paralog_gtex: b.gtex.as_ref().map(|(g, p)| (g.as_slice(), p)),
                disease_ot,
                paralog_ot: b.opentargets.as_ref().map(|(t, p)| (t, p)),
                co_citations: co_cit_arg,
                structure: b.structure,
                redundancy: b.redundancy,
            };
            let dims = score_paralog(&scoring_input);
            let abundance = score_paralog_abundance(&scoring_input);

            let composite = dims.composite_under(weights);
            let scored_count = dims.scored_count();
            // Two things have to hold for this reason to be true, and only
            // one of them used to. `score_paralog` scores dimension 1
            // unconditionally from the Compara homology it takes as an
            // argument -- and that is not enough, because `composite_under`
            // accumulates scored *weight*: under a vector that put 0.0 on
            // dimension 1, a candidate that measured it reported
            // `NothingMeasured` and was dropped here saying "no dimension
            // scored", which is the opposite of what happened.
            // `dr_rank::MIN_WEIGHT` now makes such a vector unconstructible,
            // so this branch means what it says. If one ever did arrive it
            // would have no Slot 1 claim to make, and a composite of `0.0`
            // would state a floor measurement nobody took.
            let Some(score) = composite.point_estimate() else {
                dropped.push(DroppedParalog {
                    target: b.gene,
                    reason: "no dimension scored, so there is no composite and no Slot 1 claim"
                        .into(),
                    ceiling,
                });
                continue;
            };
            // Prefer Primary provenance from a published compensation study when present,
            // otherwise use the Ensembl Compara homology Database provenance.
            let slot1_prov = paralog::best_compensation_hit(&b.co_citations)
                .map(|h| h.primary_provenance(None))
                .unwrap_or_else(|| b.homology_provenance.clone());
            let claim = if !b.co_citations.is_empty() {
                ClaimType::FunctionallyRedundantWith
            } else {
                ClaimType::ParalogOf
            };

            let ceiling_note = if ceiling.flags.is_empty() {
                "ceiling: low".to_string()
            } else {
                format!(
                    "ceiling: {:?} ({})",
                    ceiling.risk_tier,
                    ceiling
                        .flags
                        .iter()
                        .map(|f| f.summary.as_str())
                        .collect::<Vec<_>>()
                        .join("; ")
                )
            };
            let rationale = format!(
                "Compensating paralog {} for {} ({scored_count}/7 dimensions scored, composite {:.2}; {ceiling_note}; {})",
                b.gene,
                disease_gene,
                score,
                abundance.summary()
            );
            let slot1 = Evidence {
                id: EvidenceId::new(format!("slot1-paralog-{}", b.gene.symbol())).unwrap(),
                claim,
                subject: b.gene.symbol().to_string(),
                object: disease_gene.symbol().to_string(),
                provenance: slot1_prov,
                confidence: Confidence::new(score).unwrap(),
                statement: rationale.clone(),
            };

            candidates.push(TargetCandidate {
                target: b.gene,
                role: TargetRole::CompensatingParalog,
                direction: Direction::Up,
                composite_score: score,
                composite,
                scored_dimensions: scored_count,
                rationale,
                slot1_evidence: slot1,
                ceiling,
                dimensions: Some(dims),
                abundance,
                class: b.class.0,
                class_source: b.class.1,
            });
        }
    }

    // Sort descending by composite_score, breaking ties deterministically by symbol.
    candidates.sort_by(|a, b| {
        b.composite_score
            .partial_cmp(&a.composite_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.target.symbol().cmp(b.target.symbol()))
    });

    let verdict = if !candidates.is_empty() {
        Layer1Verdict::Targets {
            candidates,
            dropped,
        }
    } else if !variant_assessment.paralog_upregulation_permitted {
        Layer1Verdict::Abstained {
            reason: variant_assessment.rationale.clone(),
            dropped,
            would_change_this: vec![
                "Route to allele-specific knockdown/inhibition or Engine P downstream pathway modulation".into(),
            ],
        }
    } else {
        Layer1Verdict::Abstained {
            reason: format!(
                "No druggable human paralog survived Layer 1 for {} ({} dropped by ceiling)",
                disease_gene,
                dropped.len()
            ),
            dropped,
            would_change_this: vec![
                "Route to Engine P (downstream pathway repair) or Engine K (symptomatic formulary baseline)".into(),
            ],
        }
    };

    Layer1Report {
        case: case.clone(),
        disease_gene,
        variant_assessment,
        verdict,
        weights: weights.clone(),
    }
}

/// The local inputs Layer 1 cannot fetch for itself: dimensions 2 and 7 come
/// from a binary on `PATH` and a supplement file on disk, not from an API.
///
/// # Why this is one struct and not two arguments
///
/// It used to be two, threaded through a ladder of three entry points
/// (`run_live` → `run_live_with_redundancy` → `run_live_full`), each filling
/// the ones below it with `None`. Layer 2 called the top of the ladder, so
/// `dr layer2 run`, `dr layer3 run` and `dr bench run --live` scored every
/// case with dimensions 2 and 7 `Unscored` while `dr layer1 run` scored the
/// same case at 6/7 — two entry points, two composites, no error (`D-028`).
///
/// Bundling them means a caller that wants the cheap path says so explicitly
/// with [`Layer1Inputs::api_only`], rather than getting it by picking the
/// shorter function name.
///
/// # Why there is no `Default`
///
/// There was, until `D-072` added [`weights`](Self::weights). A composite is a
/// share of a weight vector, and a `Default` would let an inner layer pick
/// that scale on a caller's behalf -- which is `D-028`'s defect exactly, one
/// field over. [`api_only`](Self::api_only) is the replacement and it takes
/// the vector, so the cheap path is still one call and still cannot be reached
/// without naming the scale.
#[derive(Debug, Clone, Copy)]
pub struct Layer1Inputs<'a> {
    /// Functional-redundancy table supplying dimension 7 (a CRISPR
    /// double-knockout screen; see `dr_sources::paralog_redundancy`).
    ///
    /// Optional because it is a local file, not an API: when it is absent
    /// every pair reports `Unscored` with the reason, which is the honest
    /// state. Supplying it does **not** guarantee a score — a pair the screen
    /// never covered is still `Unscored`, because "not measured" and
    /// "measured, no buffering" are different claims (`D-016`, `D-022`).
    pub redundancy: Option<&'a dr_sources::paralog_redundancy::ParalogRedundancyLibrary>,
    /// Working directory for dimension 2: AlphaFold models are staged here and
    /// Foldseek is run over them. Absent leaves structural similarity
    /// `Unscored` — it is never estimated from sequence identity (`D-025`).
    pub structure_dir: Option<&'a Path>,
    /// The weight vector the seven dimensions are combined under (`D-072`).
    ///
    /// A reference and not an owned value so the same vector is demonstrably
    /// the one every layer of a run used: Layer 2 and Layer 3 pass their
    /// `Layer1Inputs` straight through, so there is one vector per run by
    /// construction rather than by convention.
    pub weights: &'a dr_rank::WeightVector,
}

impl<'a> Layer1Inputs<'a> {
    /// Layer 1 with no local inputs: dimensions 2 and 7 report `Unscored`.
    ///
    /// Replaces the old `Default`, which could not carry a weight vector. The
    /// name says what it gives up, which `default()` did not.
    pub fn api_only(weights: &'a dr_rank::WeightVector) -> Self {
        Self {
            redundancy: None,
            structure_dir: None,
            weights,
        }
    }
}

impl Layer1Inputs<'_> {
    /// Which dimensions this set of inputs makes computable, for logging.
    /// Does not promise they will be *scored*: coverage and expression gates
    /// still apply (`D-023`).
    pub fn computable_dimensions(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.structure_dir.is_some() {
            v.push("structural_similarity");
        }
        if self.redundancy.is_some() {
            v.push("functional_redundancy");
        }
        v
    }
}

/// Execute the full Layer 1 pipeline against live external APIs (cached via
/// `fetcher`), without the local inputs for dimensions 2 and 7.
///
/// Equivalent to [`run_live_full`] with [`Layer1Inputs::api_only`], and named
/// separately only for the callers that genuinely have neither — chiefly
/// tests. Pipeline code should call [`run_live_full`] and pass through
/// whatever inputs it was given.
pub async fn run_live(
    fetcher: &Fetcher,
    case: &CaseInput,
    weights: &dr_rank::WeightVector,
) -> Result<Layer1Report, Layer1Error> {
    run_live_full(fetcher, case, Layer1Inputs::api_only(weights)).await
}

/// Compute dimension 2 for one pair: fetch both AlphaFold models, write them
/// where the comparison can read them, and run the built-in TM-align.
///
/// Every failure is its own [`StructuralEvidence`] state rather than a silent
/// `None`. `ARCHITECTURE.md` §3.1b exists because v0.1 reported dimensions it
/// had never computed; "the binary is missing" and "these proteins share no
/// fold" must never render the same way.
async fn structural_evidence(
    fetcher: &Fetcher,
    work_dir: &Path,
    disease_uniprot: Option<&str>,
    paralog_uniprot: Option<&str>,
) -> StructuralEvidence {
    compare_structures(
        fetcher,
        work_dir,
        disease_uniprot,
        paralog_uniprot,
        &dr_sources::foldseek::built_in_tm_score,
    )
    .await
}

/// How dimension 2 turns two staged models into a TM-score.
type TmScore<'a> = dyn Fn(
        &Path,
        &Path,
        &Path,
    ) -> Result<dr_sources::foldseek::TmReading, dr_sources::foldseek::FoldseekError>
    + Sync
    + 'a;

/// Dimension 2: stage both models, carve
/// the shared domain, and map every outcome of `tm_score` to its own state.
///
/// `tm_score` is [`dr_sources::foldseek::built_in_tm_score`] in the pipeline. It is a
/// parameter so the staging, carving and outcome mapping are testable without
/// the binary.
async fn compare_structures(
    fetcher: &Fetcher,
    work_dir: &Path,
    disease_uniprot: Option<&str>,
    paralog_uniprot: Option<&str>,
    tm_score: &TmScore<'_>,
) -> StructuralEvidence {
    use dr_sources::{alphafold, foldseek, uniprot};

    let (Some(q_acc), Some(t_acc)) = (disease_uniprot, paralog_uniprot) else {
        return StructuralEvidence::NoStructure {
            reason: "no UniProt accession for one or both genes".into(),
        };
    };

    // Fetch both models as PDB. PDB rather than mmCIF because the domain carve
    // below filters on fixed columns (`D-027`).
    let mut full = Vec::new();
    for acc in [q_acc, t_acc] {
        match alphafold::fetch_pdb(fetcher, acc).await {
            Ok((sref, resp)) => {
                let path = work_dir.join(format!("{}-full.pdb", sref.entry_id));
                if let Err(e) = std::fs::write(&path, &resp.body) {
                    return StructuralEvidence::NoStructure {
                        reason: format!("could not stage {}: {e}", sref.entry_id),
                    };
                }
                full.push((sref.entry_id, path));
            }
            Err(e) => {
                return StructuralEvidence::NoStructure {
                    reason: format!("AlphaFold has no usable model for {acc}: {e}"),
                };
            }
        }
    }

    // Restrict to the shared annotated domain when both proteins have one.
    //
    // `D-027`: whole-protein `alntmscore` between multi-domain paralogs largely
    // reports what fraction of each protein is the shared domain, not how
    // similar the folds are. For CDKL5 vs CDKL2 that was the difference between
    // 0.632 (whole, and the lowest of the family) and 0.959 (kinase domain, and
    // third of nine). The whole-protein number is not wrong, it answers a
    // different question — so the basis is recorded either way.
    let mut domains = Vec::new();
    for acc in [q_acc, t_acc] {
        match uniprot::fetch_domains(fetcher, acc).await {
            Ok((ann, _)) => domains.push(ann.kinase_domain().cloned()),
            Err(_) => domains.push(None),
        }
    }

    let (q_path, t_path, basis) = match (&domains[0], &domains[1]) {
        (Some(qd), Some(td)) => {
            let qc = work_dir.join(format!("{}-dom.pdb", full[0].0));
            let tc = work_dir.join(format!("{}-dom.pdb", full[1].0));
            match (
                foldseek::carve_domain(&full[0].1, &qc, qd.start, qd.end),
                foldseek::carve_domain(&full[1].1, &tc, td.start, td.end),
            ) {
                (Ok(_), Ok(_)) => (
                    qc,
                    tc,
                    foldseek::ComparisonBasis::Domain {
                        description: qd.description.clone(),
                        query_range: (qd.start, qd.end),
                        target_range: (td.start, td.end),
                    },
                ),
                // A carve that produced nothing means the residue numbering did
                // not match. Fall back rather than compare empty files, and say
                // so through the basis.
                _ => (
                    full[0].1.clone(),
                    full[1].1.clone(),
                    foldseek::ComparisonBasis::WholeProtein,
                ),
            }
        }
        _ => (
            full[0].1.clone(),
            full[1].1.clone(),
            foldseek::ComparisonBasis::WholeProtein,
        ),
    };

    let tmp = work_dir.join("foldseek-tmp");
    if std::fs::create_dir_all(&tmp).is_err() {
        return StructuralEvidence::NotRun;
    }
    match tm_score(&q_path, &t_path, &tmp) {
        Ok(reading) => StructuralEvidence::Measured {
            tm_score: reading.tm,
            summary: foldseek::summarize(reading, &full[0].0, &full[1].0, &basis),
            provenance: foldseek::provenance(&full[0].0, &full[1].0, Utc::now()),
        },
        Err(foldseek::FoldseekError::NoAlignment { .. }) => StructuralEvidence::NoAlignment,
        Err(foldseek::FoldseekError::NotInstalled) => StructuralEvidence::NotRun,
        Err(e) => StructuralEvidence::NoStructure {
            reason: format!("structure comparison failed: {e}"),
        },
    }
}

/// Execute the full Layer 1 pipeline, computing dimension 7 from
/// `inputs.redundancy` and dimension 2 from `inputs.structure_dir` when each
/// is supplied and, for dimension 2, the Foldseek binary is on PATH.
///
/// This is the entry point every pipeline caller should use, including through
/// `dr_layer2::run_live_case` and `dr_layer3::run_live_case`, so that one case
/// scores identically whichever command ran it (`D-028`).
pub async fn run_live_full(
    fetcher: &Fetcher,
    case: &CaseInput,
    inputs: Layer1Inputs<'_>,
) -> Result<Layer1Report, Layer1Error> {
    case.validate()?;

    // 1. Resolve the disease gene via HGNC (current symbol first, then prev_symbol per D-008).
    let (disease_hgnc, disease_hgnc_prov) =
        fetch_hgnc_by_symbol(fetcher, &case.gene_symbol).await?;
    let disease_gene = disease_hgnc.to_gene_ref()?;

    // 2. If variant consequence blocks upregulation before any paralog lookup is needed,
    //    we can still evaluate cleanly if there is no Ensembl ID.
    let Some(disease_ens) = disease_hgnc.ensembl_gene_id.as_deref() else {
        return Ok(evaluate_case(
            case,
            disease_gene,
            DiseaseContext {
                hgnc: &disease_hgnc,
                hgnc_provenance: &disease_hgnc_prov,
                gtex: &[],
                opentargets: None,
            },
            vec![],
            inputs.weights,
        ));
    };

    let disease_gtex = fetch_gtex_expression(fetcher, disease_ens)
        .await?
        .map(|(v, _)| v)
        .unwrap_or_default();
    let disease_ot = fetch_opentargets(fetcher, disease_ens)
        .await?
        .map(|(t, _)| t);

    // 3. Fetch Ensembl Compara human paralogs.
    let hom_url = ensembl::urls::paralogues_by_id(disease_ens);
    let hom_resp = fetcher
        .get(&CacheKey::today(DbSource::Ensembl, &hom_url))
        .await?;
    let homologies = ensembl::parse_paralogues(&hom_resp.body)?;

    let mut bundles = Vec::new();
    for hom in homologies {
        let paralog_ens = &hom.target.id;
        let hgnc_pair = fetch_hgnc_by_ensembl(fetcher, paralog_ens).await?;
        let paralog_gene = match &hgnc_pair {
            Some((doc, _)) => doc.to_gene_ref()?,
            None => GeneRef::new(
                dr_core::Accession::ensembl(paralog_ens.clone())?,
                paralog_ens,
            ),
        };

        let gtex_pair = fetch_gtex_expression(fetcher, paralog_ens).await?;
        let ot_pair = fetch_opentargets(fetcher, paralog_ens).await?;

        // PubTator relations on the paralog (for ceiling check).
        // Per D-008, if the current HGNC symbol yields 0 relations in PubTator 3
        // and the paralog has a recorded prev_symbol (e.g. ADSS2 -> ADSS), also
        // check the pre-rename symbol handle.
        let mut paralog_pt_entity = EntityId::gene(paralog_gene.symbol());
        let pt_rel_url = pubtator::urls::relations(&paralog_pt_entity, None, None);
        let mut pt_rel_resp = fetcher
            .get(&CacheKey::today(DbSource::PubTator, &pt_rel_url))
            .await?;
        let mut pt_rels = pubtator::parse_relations(&pt_rel_resp.body)?;
        if pt_rels.is_empty()
            && let Some((doc, _)) = &hgnc_pair
            && let Some(prev) = doc.prev_symbol.first()
        {
            let prev_entity = EntityId::gene(prev);
            let prev_url = pubtator::urls::relations(&prev_entity, None, None);
            let prev_resp = fetcher
                .get(&CacheKey::today(DbSource::PubTator, &prev_url))
                .await?;
            let prev_rels = pubtator::parse_relations(&prev_resp.body)?;
            if !prev_rels.is_empty() {
                paralog_pt_entity = prev_entity;
                pt_rel_resp = prev_resp;
                pt_rels = prev_rels;
            }
        }

        // PubTator Step-2 co-citations between disease gene and paralog.
        let search_url = pubtator::urls::search_pair(
            &EntityId::gene(disease_gene.symbol()),
            &EntityId::gene(paralog_gene.symbol()),
            None,
            None,
        );
        let mut search_resp = fetcher
            .get(&CacheKey::today(DbSource::PubTator, &search_url))
            .await?;
        let mut co_citations = pubtator::parse_search(&search_resp.body)?.results;
        if co_citations.is_empty()
            && let Some((doc, _)) = &hgnc_pair
            && let Some(paralog_prev) = doc.prev_symbol.first()
        {
            let disease_pt_entity = disease_hgnc
                .prev_symbol
                .first()
                .map(|s| EntityId::gene(s))
                .unwrap_or_else(|| EntityId::gene(disease_gene.symbol()));
            let prev_search_url = pubtator::urls::search(
                &format!(
                    "{} AND {}",
                    disease_pt_entity.as_str(),
                    EntityId::gene(paralog_prev).as_str()
                ),
                None,
            );
            let prev_search_resp = fetcher
                .get(&CacheKey::today(DbSource::PubTator, &prev_search_url))
                .await?;
            co_citations = pubtator::parse_search(&prev_search_resp.body)?.results;
            search_resp = prev_search_resp;
        }

        // Dimension 7, resolved before the bundle takes ownership of the gene.
        // Looked up across every symbol either gene has been known by: these
        // screens publish symbols, and an HGNC rename makes a current-symbol
        // lookup return nothing while looking exactly like "this pair was never
        // screened" (`D-014`, `D-022`).
        let redundancy_evidence = match inputs.redundancy {
            None => RedundancyEvidence::NotLoaded,
            Some(lib) => match lib
                .lookup_with_aliases(&disease_gene.query_symbols(), &paralog_gene.query_symbols())
                .and_then(dr_sources::paralog_redundancy::score_from_records)
            {
                Some(dr_sources::paralog_redundancy::RedundancyReading::Measured {
                    score,
                    summary,
                    provenance,
                }) => RedundancyEvidence::Measured {
                    score,
                    summary,
                    provenance,
                },
                Some(dr_sources::paralog_redundancy::RedundancyReading::NotInformative {
                    reason,
                }) => RedundancyEvidence::NotInformative { reason },
                // A null from a proliferation screen. It can raise this
                // dimension but must not lower it for a target whose relevant
                // function is not cancer-cell fitness — the same asymmetry
                // `D-017` applies to cancer-line L1000 at Slot 3, and the
                // reason CDKL5/CDKL2 scoring +0.92 in A549 is not a refutation
                // of neuronal paralog compensation (`D-024`).
                Some(dr_sources::paralog_redundancy::RedundancyReading::NullResult {
                    score,
                    summary,
                    provenance,
                }) => {
                    if fitness_readout_is_relevant(&case.target_tissues) {
                        RedundancyEvidence::Measured {
                            score,
                            summary,
                            provenance,
                        }
                    } else {
                        RedundancyEvidence::NotInformative {
                            reason: format!(
                                "{summary} — but this is a proliferation screen in cancer \
                                 lines and the target tissue is {}, where the relevant \
                                 function is not cell fitness. A null here does not show \
                                 the paralogs fail to compensate.",
                                case.target_tissues.join("/")
                            ),
                        }
                    }
                }
                None => RedundancyEvidence::PairNotCovered {
                    dataset: lib.dataset_label(),
                    pairs: lib.len(),
                },
            },
        };

        // What the paralog's product does, which decides what counts as
        // showing it works (`D-044`). Reported, never gated: a proxy ceiling
        // is a lower-tier result, not a failed slot.
        let class = match hgnc_pair
            .as_ref()
            .and_then(|(h, _)| h.uniprot_ids.first().map(String::as_str))
        {
            Some(acc) => match dr_sources::uniprot::fetch_gene_class(fetcher, acc).await {
                Ok((c, basis, _)) => (c, basis),
                // A lookup that failed is not a classification. It reports as
                // `Unclassified`, which downstream renders `Undetermined`.
                Err(_) => (GeneClass::Unclassified, None),
            },
            None => (GeneClass::Unclassified, None),
        };

        // Dimension 2, when a working directory was supplied.
        let structure = match inputs.structure_dir {
            Some(dir) => {
                structural_evidence(
                    fetcher,
                    dir,
                    disease_hgnc.uniprot_ids.first().map(String::as_str),
                    hgnc_pair
                        .as_ref()
                        .and_then(|(h, _)| h.uniprot_ids.first().map(String::as_str)),
                )
                .await
            }
            None => StructuralEvidence::NotRun,
        };

        bundles.push(ParalogBundle {
            class,
            gene: paralog_gene,
            homology: hom,
            homology_provenance: hom_resp.provenance.clone(),
            hgnc: hgnc_pair,
            gtex: gtex_pair,
            opentargets: ot_pair,
            pubtator_relations: pt_rels,
            pubtator_relations_provenance: Some(pt_rel_resp.provenance),
            co_citations,
            co_citations_provenance: Some(search_resp.provenance),
            structure,
            redundancy: redundancy_evidence,
        });
    }

    Ok(evaluate_case(
        case,
        disease_gene,
        DiseaseContext {
            hgnc: &disease_hgnc,
            hgnc_provenance: &disease_hgnc_prov,
            gtex: &disease_gtex,
            opentargets: disease_ot.as_ref(),
        },
        bundles,
        inputs.weights,
    ))
}

async fn fetch_hgnc_by_symbol(
    fetcher: &Fetcher,
    symbol: &str,
) -> Result<(HgncDoc, Provenance), Layer1Error> {
    let url = hgnc::urls::fetch_symbol(symbol);
    let resp = fetcher.get(&CacheKey::today(DbSource::Hgnc, &url)).await?;
    let docs = hgnc::parse_fetch(&resp.body)?;
    if let Some(doc) = docs.into_iter().next() {
        return Ok((doc, resp.provenance));
    }

    // D-008: try prev_symbol before concluding the symbol does not exist.
    let prev_url = hgnc::urls::fetch_prev_symbol(symbol);
    let prev_resp = fetcher
        .get(&CacheKey::today(DbSource::Hgnc, &prev_url))
        .await?;
    let prev_docs = hgnc::parse_fetch(&prev_resp.body)?;
    if let Some(doc) = prev_docs.into_iter().next() {
        return Ok((doc, prev_resp.provenance));
    }

    Err(Layer1Error::UnresolvedDiseaseGene {
        symbol: symbol.to_string(),
    })
}

async fn fetch_hgnc_by_ensembl(
    fetcher: &Fetcher,
    ensembl_id: &str,
) -> Result<Option<(HgncDoc, Provenance)>, Layer1Error> {
    let url = hgnc::urls::fetch_ensembl(ensembl_id);
    let resp = fetcher.get(&CacheKey::today(DbSource::Hgnc, &url)).await?;
    let docs = hgnc::parse_fetch(&resp.body)?;
    Ok(docs.into_iter().next().map(|d| (d, resp.provenance)))
}

async fn fetch_gtex_expression(
    fetcher: &Fetcher,
    ensembl_id: &str,
) -> Result<Option<(Vec<TissueExpression>, Provenance)>, Layer1Error> {
    let ref_url = gtex::urls::reference_gene(ensembl_id);
    let ref_resp = fetcher
        .get(&CacheKey::today(DbSource::Gtex, &ref_url))
        .await?;
    let refs = gtex::parse_reference_genes(&ref_resp.body)?;
    let Some(first) = refs.first() else {
        return Ok(None);
    };

    let expr_url = gtex::urls::median_gene_expression(&first.gencode_id);
    let expr_resp = fetcher
        .get(&CacheKey::today(DbSource::Gtex, &expr_url))
        .await?;
    let expr = gtex::parse_median_expression(&expr_resp.body)?;
    Ok(Some((expr, expr_resp.provenance)))
}

async fn fetch_opentargets(
    fetcher: &Fetcher,
    ensembl_id: &str,
) -> Result<Option<(TargetProfile, Provenance)>, Layer1Error> {
    let key_str = opentargets::cache_query_key(ensembl_id);
    let body = opentargets::target_query_body(ensembl_id);
    let resp = fetcher
        .post_json(
            &CacheKey::today(DbSource::OpenTargets, key_str),
            opentargets::GRAPHQL_ENDPOINT,
            &body,
        )
        .await?;
    let profile = opentargets::parse_target_profile(&resp.body)?;
    Ok(profile.map(|p| (p, resp.provenance)))
}

#[cfg(test)]
mod tests {
    /// The disease side of a fixture case: an HGNC record and its provenance,
    /// with no GTEx profile and no Open Targets record, so dimensions 4 and 5
    /// report `Unscored` rather than a floor.
    fn fixture_context<'a>(hgnc: &'a HgncDoc, prov: &'a Provenance) -> DiseaseContext<'a> {
        DiseaseContext {
            hgnc,
            hgnc_provenance: prov,
            gtex: &[],
            opentargets: None,
        }
    }
    use super::*;
    use chrono::Utc;
    use dr_core::ids::{Accession, Pmid};
    use dr_sources::cache::Cache;
    use dr_sources::ensembl::HomologyMember;
    use dr_sources::opentargets::{SafetyEffect, SafetyLiability};
    use dr_sources::pubtator::RelationType;

    fn sample_prov(source: DbSource) -> Provenance {
        Provenance::database(source, "test", Utc::now())
    }

    fn cdkl5_case() -> CaseInput {
        CaseInput {
            case_id: "cdkl5_n1".into(),
            disease_name: "CDKL5 deficiency disorder".into(),
            disease_id: Some("MONDO:0010396".into()),
            gene_symbol: "CDKL5".into(),
            variant_hgvs: Some("10kb_del_exon1".into()),
            consequence: MolecularConsequence::DeletionNoTranscript,
            zygosity: Zygosity::Heterozygous,
            sex: Some(BiologicalSex::Female),
            target_tissues: vec!["Brain_Cortex".into()],
            phenotypes_hpo: vec!["HP:0001250".into()],
            current_medications_rxnorm: vec![],
            age_at_onset: None,
            prior_treatments: vec![],
        }
    }

    fn cdkl5_hgnc() -> HgncDoc {
        HgncDoc {
            hgnc_id: "HGNC:11411".into(),
            symbol: "CDKL5".into(),
            name: "cyclin dependent kinase like 5".into(),
            prev_symbol: vec!["STK9".into()],
            alias_symbol: vec![],
            ensembl_gene_id: Some("ENSG00000008086".into()),
            entrez_id: Some("6792".into()),
            uniprot_ids: vec!["O76039".into()],
            location: Some("Xp22.13".into()),
            enzyme_id: vec!["2.7.11.1".into()],
            gene_group: vec!["CDKL kinase family".into()],
            gene_group_id: vec![1800],
        }
    }

    fn cdkl2_bundle() -> ParalogBundle {
        let p = sample_prov(DbSource::Ensembl);
        ParalogBundle {
            // CDKL2 is a kinase, which is the whole point of the ceiling.
            class: (GeneClass::KinaseOrPhosphatase, Some("Kinase".into())),
            gene: GeneRef::new(Accession::ncbi_gene(8999).unwrap(), "CDKL2"),
            homology: ParalogHomology {
                homology_type: "other_paralog".into(),
                taxonomy_level: "Opisthokonta".into(),
                source: HomologyMember {
                    id: "ENSG00000008086".into(),
                    protein_id: "ENSP1".into(),
                    species: "homo_sapiens".into(),
                    taxon_id: 9606,
                    perc_id: 20.31,
                    perc_pos: 32.08,
                },
                target: HomologyMember {
                    id: "ENSG00000138769".into(),
                    protein_id: "ENSP2".into(),
                    species: "homo_sapiens".into(),
                    taxon_id: 9606,
                    perc_id: 46.70,
                    perc_pos: 65.10,
                },
            },
            homology_provenance: p.clone(),
            hgnc: Some((
                HgncDoc {
                    hgnc_id: "HGNC:1782".into(),
                    symbol: "CDKL2".into(),
                    name: "cyclin dependent kinase like 2".into(),
                    prev_symbol: vec![],
                    alias_symbol: vec![],
                    ensembl_gene_id: Some("ENSG00000138769".into()),
                    entrez_id: Some("8999".into()),
                    uniprot_ids: vec!["Q92772".into()],
                    location: Some("4q21.1".into()),
                    enzyme_id: vec!["2.7.11.1".into()],
                    gene_group: vec!["CDKL kinase family".into()],
                    gene_group_id: vec![1800],
                },
                p.clone(),
            )),
            gtex: Some((
                vec![TissueExpression {
                    median: 3.4,
                    tissue_site_detail_id: "Brain_Cortex".into(),
                    ontology_id: "UBERON:0001870".into(),
                    gencode_id: "ENSG00000138769.10".into(),
                    gene_symbol: "CDKL2".into(),
                    unit: "TPM".into(),
                }],
                p.clone(),
            )),
            opentargets: None,
            pubtator_relations: vec![Relation {
                relation: RelationType::Stimulate,
                source: "@DISEASE_Neoplasm_Metastasis".into(),
                target: "@GENE_CDKL2".into(),
                publications: 1,
            }],
            pubtator_relations_provenance: Some(sample_prov(DbSource::PubTator)),
            co_citations: vec![SearchHit {
                pmid: Pmid::new(38326557).unwrap(),
                title: "Cell type-specific expression, regulation and compensation of CDKL5 activity in mouse brain.".into(),
                journal: "Mol Psychiatry".into(),
                authors: vec!["Silvestre M".into()],
                date: Some("2024-02-08T00:00:00Z".into()),
                doi: None,
                pmcid: None,
                text_hl: "CDKL2 phosphorylates CDKL5 substrates in the brain.".into(),
            }],
            co_citations_provenance: Some(sample_prov(DbSource::PubTator)),
            structure: StructuralEvidence::default(),
            redundancy: RedundancyEvidence::default(),
        }
    }

    #[test]
    fn evaluates_cdkl5_case_and_ranks_cdkl2_with_slot1_primary_evidence() {
        let case = cdkl5_case();
        let d_hgnc = cdkl5_hgnc();
        let d_gene = d_hgnc.to_gene_ref().unwrap();
        let p = sample_prov(DbSource::Hgnc);

        let mut weaker = cdkl2_bundle();
        weaker.gene = GeneRef::new(Accession::ncbi_gene(8814).unwrap(), "CDKL1");
        weaker.homology.target.perc_id = 34.0;
        weaker.co_citations.clear();
        weaker.pubtator_relations.clear();

        let report = evaluate_case(
            &case,
            d_gene,
            fixture_context(&d_hgnc, &p),
            vec![weaker, cdkl2_bundle()],
            &WeightVector::designed(),
        );

        match &report.verdict {
            Layer1Verdict::Targets {
                candidates,
                dropped,
            } => {
                assert!(dropped.is_empty());
                assert_eq!(candidates.len(), 2);
                assert_eq!(candidates[0].target.symbol(), "CDKL2");
                assert_eq!(
                    candidates[0].slot1_evidence.tier(),
                    dr_core::EvidenceTier::Primary
                );
                assert_eq!(candidates[0].ceiling.risk_tier, dr_core::RiskTier::Moderate);
            }
            other => panic!("expected Targets, got {other:?}"),
        }
    }

    #[test]
    fn drops_paralog_with_prohibitive_ceiling_and_abstains_when_none_survive() {
        let case = cdkl5_case();
        let d_hgnc = cdkl5_hgnc();
        let d_gene = d_hgnc.to_gene_ref().unwrap();
        let p = sample_prov(DbSource::Hgnc);

        let mut blocked = cdkl2_bundle();
        blocked.opentargets = Some((
            TargetProfile {
                id: "ENSG00000138769".into(),
                approved_symbol: "CDKL2".into(),
                safety_liabilities: vec![SafetyLiability {
                    event: Some("Malignant carcinogenicity".into()),
                    event_id: None,
                    effects: vec![SafetyEffect {
                        direction: Some("Activation".into()),
                        dosing: None,
                    }],
                    biosamples: vec![],
                }],
                hallmarks: None,
                mouse_phenotypes: vec![],
            },
            sample_prov(DbSource::OpenTargets),
        ));

        let report = evaluate_case(
            &case,
            d_gene,
            fixture_context(&d_hgnc, &p),
            vec![blocked],
            &WeightVector::designed(),
        );
        match report.verdict {
            Layer1Verdict::Abstained { dropped, .. } => {
                assert_eq!(dropped.len(), 1);
                assert_eq!(dropped[0].target.symbol(), "CDKL2");
            }
            other => panic!("expected Abstained, got {other:?}"),
        }
    }

    #[test]
    fn includes_direct_disease_gene_upregulation_for_hypomorphic_missense_and_abstains_for_dominant_negative()
     {
        let mut case = cdkl5_case();
        case.consequence = MolecularConsequence::HypomorphicMissense;
        let d_hgnc = cdkl5_hgnc();
        let d_gene = d_hgnc.to_gene_ref().unwrap();
        let p = sample_prov(DbSource::Hgnc);

        let report = evaluate_case(
            &case,
            d_gene.clone(),
            fixture_context(&d_hgnc, &p),
            vec![],
            &WeightVector::designed(),
        );
        match report.verdict {
            Layer1Verdict::Targets { candidates, .. } => {
                assert_eq!(candidates.len(), 1);
                assert_eq!(candidates[0].role, TargetRole::DiseaseGeneResidualAllele);
            }
            other => panic!("expected direct disease-gene target, got {other:?}"),
        }

        case.consequence = MolecularConsequence::DominantNegative;
        let dn_report = evaluate_case(
            &case,
            d_gene,
            fixture_context(&d_hgnc, &p),
            vec![cdkl2_bundle()],
            &WeightVector::designed(),
        );
        assert!(matches!(dn_report.verdict, Layer1Verdict::Abstained { .. }));
    }

    #[tokio::test]
    async fn run_live_executes_against_cached_responses_including_prev_symbol_fallback() {
        let root = tempfile::Builder::new()
            .prefix("dr-layer1-live-")
            .tempdir()
            .unwrap();
        let cache = Cache::new(root.path());

        // Pre-populate the cache for a case using pre-2021 symbol `ADSS` -> resolves via prev_symbol to `ADSS2`.
        let sym_url = hgnc::urls::fetch_symbol("ADSS");
        cache
            .put(
                &CacheKey::today(DbSource::Hgnc, &sym_url),
                r#"{"response":{"numFound":0,"docs":[]}}"#,
            )
            .unwrap();
        let prev_url = hgnc::urls::fetch_prev_symbol("ADSS");
        cache
            .put(
                &CacheKey::today(DbSource::Hgnc, &prev_url),
                r#"{"response":{"numFound":1,"docs":[{"hgnc_id":"HGNC:292","symbol":"ADSS2","prev_symbol":["ADSS"],"ensembl_gene_id":"ENSG00000035687","entrez_id":"159","enzyme_id":["6.3.4.4"]}]}}"#,
            )
            .unwrap();

        // GTEx for ADSS2
        cache
            .put(
                &CacheKey::today(
                    DbSource::Gtex,
                    gtex::urls::reference_gene("ENSG00000035687"),
                ),
                r#"{"data":[{"gencodeId":"ENSG00000035687.13","geneSymbol":"ADSS2"}]}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::Gtex,
                    gtex::urls::median_gene_expression("ENSG00000035687.13"),
                ),
                r#"{"data":[{"median":15.2,"tissueSiteDetailId":"Muscle_Skeletal","ontologyId":"UBERON:0001134","gencodeId":"ENSG00000035687.13","geneSymbol":"ADSS2","unit":"TPM"}]}"#,
            )
            .unwrap();

        // Open Targets for ADSS2
        cache
            .put(
                &CacheKey::today(
                    DbSource::OpenTargets,
                    opentargets::cache_query_key("ENSG00000035687"),
                ),
                r#"{"data":{"target":{"id":"ENSG00000035687","approvedSymbol":"ADSS2","safetyLiabilities":[],"hallmarks":{"cancerHallmarks":[]},"mousePhenotypes":[]}}}"#,
            )
            .unwrap();

        // Ensembl Compara paralogues for ADSS2 -> ADSS1 (ENSG00000185100)
        cache
            .put(
                &CacheKey::today(
                    DbSource::Ensembl,
                    ensembl::urls::paralogues_by_id("ENSG00000035687"),
                ),
                r#"{"data":[{"homologies":[{"type":"within_species_paralog","taxonomy_level":"Vertebrata","source":{"id":"ENSG00000035687","perc_id":75.44,"perc_pos":86.62,"species":"homo_sapiens","taxon_id":9606},"target":{"id":"ENSG00000185100","perc_id":75.27,"perc_pos":86.43,"species":"homo_sapiens","taxon_id":9606}}]}]}"#,
            )
            .unwrap();

        // Paralog (ADSS1) HGNC, GTEx, Open Targets, PubTator
        cache
            .put(
                &CacheKey::today(
                    DbSource::Hgnc,
                    hgnc::urls::fetch_ensembl("ENSG00000185100"),
                ),
                r#"{"response":{"numFound":1,"docs":[{"hgnc_id":"HGNC:293","symbol":"ADSS1","prev_symbol":["ADSSL1"],"ensembl_gene_id":"ENSG00000185100","entrez_id":"122622","enzyme_id":["6.3.4.4"]}]}}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::Gtex,
                    gtex::urls::reference_gene("ENSG00000185100"),
                ),
                r#"{"data":[]}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::OpenTargets,
                    opentargets::cache_query_key("ENSG00000185100"),
                ),
                r#"{"data":{"target":null}}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::relations(&EntityId::gene("ADSS1"), None, None),
                ),
                "[]",
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::relations(&EntityId::gene("ADSSL1"), None, None),
                ),
                r#"[{"type":"associate","source":"@GENE_ADSSL1","target":"@DISEASE_Myopathy","publications":5}]"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::search_pair(
                        &EntityId::gene("ADSS2"),
                        &EntityId::gene("ADSS1"),
                        None,
                        None,
                    ),
                ),
                r#"{"results":[],"count":0,"page_size":10,"current":1,"total_pages":0}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::search("@GENE_ADSS AND @GENE_ADSSL1", None),
                ),
                r#"{"results":[{"pmid":41346369,"title":"Vertebrates have two ADSS genes","journal":null,"authors":null,"text_hl":null}],"count":1,"page_size":10,"current":1,"total_pages":1}"#,
            )
            .unwrap();

        let fetcher = Fetcher::new(cache).unwrap();
        let mut case = cdkl5_case();
        case.gene_symbol = "ADSS".into();
        case.consequence = MolecularConsequence::NonsenseOrFrameshiftWithNmd;
        case.zygosity = Zygosity::Homozygous;
        case.target_tissues = vec!["Muscle_Skeletal".into()];

        let report = run_live(&fetcher, &case, &WeightVector::designed())
            .await
            .unwrap();
        assert_eq!(report.disease_gene.symbol(), "ADSS2");
        match report.verdict {
            Layer1Verdict::Targets { candidates, .. } => {
                assert_eq!(candidates.len(), 1);
                assert_eq!(candidates[0].target.symbol(), "ADSS1");
            }
            other => panic!("expected Targets, got {other:?}"),
        }

        // A structure directory with no UniProt accession on either gene
        // cannot compute dimension 2, whether or not Foldseek is installed,
        // and nothing is fetched trying.
        let structures = root.path().join("structures");
        std::fs::create_dir_all(&structures).unwrap();
        let with_dir = run_live_full(
            &fetcher,
            &case,
            Layer1Inputs {
                weights: &WeightVector::designed(),
                redundancy: None,
                structure_dir: Some(&structures),
            },
        )
        .await
        .unwrap();
        let Layer1Verdict::Targets { candidates, .. } = &with_dir.verdict else {
            panic!("expected Targets");
        };
        let dims = candidates[0].dimensions.as_ref().unwrap();
        assert!(!dims.structural_similarity.is_scored());
        assert_eq!(fetcher.traffic().live_fetches, 0);

        // Also test unresolved symbol error path.
        cache_empty_symbol(&fetcher, "NOT_A_GENE");
        case.gene_symbol = "NOT_A_GENE".into();
        assert!(matches!(
            run_live(&fetcher, &case, &WeightVector::designed()).await,
            Err(Layer1Error::UnresolvedDiseaseGene { .. })
        ));
    }

    fn cache_empty_symbol(fetcher: &Fetcher, sym: &str) {
        fetcher
            .cache()
            .put(
                &CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol(sym)),
                r#"{"response":{"numFound":0,"docs":[]}}"#,
            )
            .unwrap();
        fetcher
            .cache()
            .put(
                &CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_prev_symbol(sym)),
                r#"{"response":{"numFound":0,"docs":[]}}"#,
            )
            .unwrap();
    }

    #[test]
    fn there_is_no_first_place_without_a_candidate_and_a_sole_candidate_leads_by_nothing() {
        let abstained = Layer1Verdict::Abstained {
            reason: "r".into(),
            dropped: vec![],
            would_change_this: vec![],
        };
        assert_eq!(abstained.top_rank(), TopRank::NoCandidates);
        let empty = Layer1Verdict::Targets {
            candidates: vec![],
            dropped: vec![],
        };
        assert_eq!(empty.top_rank(), TopRank::NoCandidates);

        let mut case = cdkl5_case();
        case.consequence = MolecularConsequence::HypomorphicMissense;
        let d_hgnc = cdkl5_hgnc();
        let report = evaluate_case(
            &case,
            d_hgnc.to_gene_ref().unwrap(),
            fixture_context(&d_hgnc, &sample_prov(DbSource::Hgnc)),
            vec![],
            &WeightVector::designed(),
        );
        assert_eq!(
            report.verdict.top_rank(),
            TopRank::Decided {
                symbol: "CDKL5".into(),
                margin: 0.0
            }
        );
    }

    #[test]
    fn an_autosomal_heterozygous_loss_keeps_a_wild_type_allele_at_the_lower_route_prior() {
        // Not X-linked, so a heterozygous nonsense variant leaves one intact
        // allele in every cell and the disease gene's own route opens, at the
        // prior for a null allele rather than a hypomorph's.
        let mut d_hgnc = cdkl5_hgnc();
        d_hgnc.location = Some("14q32.33".into());
        let mut case = cdkl5_case();
        case.consequence = MolecularConsequence::NonsenseOrFrameshiftWithNmd;
        let report = evaluate_case(
            &case,
            d_hgnc.to_gene_ref().unwrap(),
            fixture_context(&d_hgnc, &sample_prov(DbSource::Hgnc)),
            vec![cdkl2_bundle()],
            &WeightVector::designed(),
        );
        let Layer1Verdict::Targets { candidates, .. } = &report.verdict else {
            panic!("expected Targets");
        };
        let direct = candidates
            .iter()
            .find(|c| c.role == TargetRole::DiseaseGeneResidualAllele)
            .expect("a residual allele opens the direct route");
        assert_eq!(direct.composite_score, 0.55);
        // A route prior is not a dimension mean and is never decided against one.
        assert_eq!(direct.composite, CompositeScore::NotApplicable);
        assert!(direct.dimensions.is_none());
        assert!(direct.abundance.ratio().is_none());
        assert!(
            candidates
                .iter()
                .any(|c| c.role == TargetRole::CompensatingParalog)
        );
    }

    #[test]
    fn computable_dimensions_names_only_the_inputs_supplied() {
        assert!(
            Layer1Inputs::api_only(&WeightVector::designed())
                .computable_dimensions()
                .is_empty()
        );
        let lib = dr_sources::paralog_redundancy::ParalogRedundancyLibrary::default();
        let dir = std::env::temp_dir();
        let both = Layer1Inputs {
            weights: &WeightVector::designed(),
            redundancy: Some(&lib),
            structure_dir: Some(&dir),
        };
        assert_eq!(
            both.computable_dimensions(),
            vec!["structural_similarity", "functional_redundancy"]
        );
        // Unknown tissue suppresses a fitness negative rather than asserting one.
        assert!(!fitness_readout_is_relevant(&[]));
        assert!(fitness_readout_is_relevant(&["Lung".into()]));
    }

    // ---- dimension 2 without the Foldseek binary -------------------------

    const AF_PREDICTION_CDKL5: &str =
        include_str!("../tests/fixtures/structure/alphafold_prediction_O76039.json");
    const AF_PREDICTION_CDKL2: &str =
        include_str!("../tests/fixtures/structure/alphafold_prediction_Q92772.json");
    const AF_PDB_CDKL5: &str =
        include_str!("../tests/fixtures/structure/alphafold_O76039_ca_1-20.pdb");
    const AF_PDB_CDKL2: &str =
        include_str!("../tests/fixtures/structure/alphafold_Q92772_ca_1-20.pdb");
    const DOMAINS_CDKL5: &str =
        include_str!("../tests/fixtures/structure/uniprot_domains_O76039.json");
    const DOMAINS_CDKL2: &str =
        include_str!("../tests/fixtures/structure/uniprot_domains_Q92772.json");

    /// A fetcher over an empty cache and a staging directory beside it, both
    /// under a directory that is removed when the returned guard drops.
    fn structure_scratch(name: &str) -> (tempfile::TempDir, Fetcher, std::path::PathBuf) {
        let root = tempfile::Builder::new()
            .prefix(&format!("dr-layer1-dim2-{name}-"))
            .tempdir()
            .unwrap();
        let work = root.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let fetcher = Fetcher::new(Cache::new(root.path().join("cache"))).unwrap();
        (root, fetcher, work)
    }

    fn seed_model(fetcher: &Fetcher, acc: &str, prediction: &str, pdb: &str, domains: &str) {
        let af = dr_sources::alphafold::source();
        fetcher
            .cache()
            .put(
                &CacheKey::today(
                    af.clone(),
                    format!("https://alphafold.ebi.ac.uk/api/prediction/{acc}"),
                ),
                prediction,
            )
            .unwrap();
        let sref = dr_sources::alphafold::parse_prediction(prediction).unwrap();
        fetcher
            .cache()
            .put(
                &CacheKey::today(af, sref.cif_url.replace(".cif", ".pdb")),
                pdb,
            )
            .unwrap();
        fetcher
            .cache()
            .put(
                &CacheKey::today(
                    DbSource::UniProt,
                    format!(
                        "https://rest.uniprot.org/uniprotkb/{acc}.json?fields=ft_domain,length"
                    ),
                ),
                domains,
            )
            .unwrap();
    }

    fn seed_both(fetcher: &Fetcher) {
        seed_model(
            fetcher,
            "O76039",
            AF_PREDICTION_CDKL5,
            AF_PDB_CDKL5,
            DOMAINS_CDKL5,
        );
        seed_model(
            fetcher,
            "Q92772",
            AF_PREDICTION_CDKL2,
            AF_PDB_CDKL2,
            DOMAINS_CDKL2,
        );
    }

    /// Residues of a PDB fixture's CA records.
    fn residues(path: &Path) -> Vec<u32> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .filter(|l| l.starts_with("ATOM"))
            .map(|l| l[22..26].trim().parse().unwrap())
            .collect()
    }

    #[tokio::test]
    async fn two_kinase_domains_are_compared_over_the_domain_and_the_basis_says_so() {
        let (_tmp, fetcher, work) = structure_scratch("domain");
        seed_both(&fetcher);
        let seen = std::sync::Mutex::new(Vec::new());
        let ev = compare_structures(
            &fetcher,
            &work,
            Some("O76039"),
            Some("Q92772"),
            &|q, t, _| {
                seen.lock()
                    .unwrap()
                    .push((residues(q), residues(t), q.to_path_buf()));
                Ok(dr_sources::foldseek::TmReading {
                    tm: 0.959,
                    aligned: 8,
                    query_len: 8,
                    target_len: 8,
                })
            },
        )
        .await;

        // `D-027`: the carve keeps only each protein's annotated kinase
        // domain -- CDKL5 13-297, CDKL2 4-287 -- out of residues 1-20.
        let (q, t, q_path) = seen.lock().unwrap()[0].clone();
        assert!(q_path.to_string_lossy().ends_with("AF-O76039-F1-dom.pdb"));
        assert_eq!(q, (13..=20).collect::<Vec<_>>());
        assert_eq!(t, (4..=20).collect::<Vec<_>>());
        match ev {
            StructuralEvidence::Measured {
                tm_score,
                summary,
                provenance,
            } => {
                assert_eq!(tm_score, 0.959);
                assert!(
                    summary.contains("domain only, 13-297 vs 4-287"),
                    "{summary}"
                );
                assert!(provenance.citation().contains("AF-O76039-F1"));
                assert!(provenance.citation().contains("AF-Q92772-F1"));
            }
            other => panic!("expected a measurement, got {other:?}"),
        }
        assert_eq!(fetcher.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn a_carve_that_keeps_nothing_falls_back_to_the_whole_protein_and_says_so() {
        let (_tmp, fetcher, work) = structure_scratch("whole");
        // CDKL5 residues 1-3 only: none of them is in its 13-297 kinase domain.
        let n_terminal: String = AF_PDB_CDKL5
            .lines()
            .filter(|l| !l.starts_with("ATOM") || l[22..26].trim().parse::<u32>().unwrap() <= 3)
            .map(|l| format!("{l}\n"))
            .collect();
        seed_model(
            &fetcher,
            "O76039",
            AF_PREDICTION_CDKL5,
            &n_terminal,
            DOMAINS_CDKL5,
        );
        seed_model(
            &fetcher,
            "Q92772",
            AF_PREDICTION_CDKL2,
            AF_PDB_CDKL2,
            DOMAINS_CDKL2,
        );
        let ev = compare_structures(
            &fetcher,
            &work,
            Some("O76039"),
            Some("Q92772"),
            &|q, _, _| {
                assert!(q.to_string_lossy().ends_with("-full.pdb"));
                Ok(dr_sources::foldseek::TmReading {
                    tm: 0.632,
                    aligned: 8,
                    query_len: 8,
                    target_len: 8,
                })
            },
        )
        .await;
        let StructuralEvidence::Measured { summary, .. } = ev else {
            panic!("expected a measurement, got {ev:?}");
        };
        assert!(summary.contains("whole protein"), "{summary}");
    }

    #[tokio::test]
    async fn a_domain_lookup_that_fails_compares_whole_proteins() {
        let (_tmp, fetcher, work) = structure_scratch("no-domains");
        seed_both(&fetcher);
        fetcher
            .cache()
            .put(
                &CacheKey::today(
                    DbSource::UniProt,
                    "https://rest.uniprot.org/uniprotkb/Q92772.json?fields=ft_domain,length",
                ),
                "<html>503</html>",
            )
            .unwrap();
        let ev = compare_structures(
            &fetcher,
            &work,
            Some("O76039"),
            Some("Q92772"),
            &|_, t, _| {
                assert!(t.to_string_lossy().ends_with("AF-Q92772-F1-full.pdb"));
                Ok(dr_sources::foldseek::TmReading {
                    tm: 0.5,
                    aligned: 8,
                    query_len: 8,
                    target_len: 8,
                })
            },
        )
        .await;
        assert!(
            matches!(ev, StructuralEvidence::Measured { ref summary, .. } if summary.contains("whole protein"))
        );
    }

    #[tokio::test]
    async fn every_foldseek_outcome_is_its_own_state() {
        use dr_sources::foldseek::FoldseekError;
        let (_tmp, fetcher, work) = structure_scratch("outcomes");
        seed_both(&fetcher);
        let run = |f: fn() -> FoldseekError| {
            let fetcher = &fetcher;
            let work = &work;
            async move {
                compare_structures(
                    fetcher,
                    work,
                    Some("O76039"),
                    Some("Q92772"),
                    &move |_, _, _| Err(f()),
                )
                .await
            }
        };

        // Both structures exist and share no fold: a measurement at the floor.
        let none = run(|| FoldseekError::NoAlignment {
            query: "q".into(),
            target: "t".into(),
        })
        .await;
        assert_eq!(none, StructuralEvidence::NoAlignment);
        // A missing binary is a setup gap, not a finding about the proteins.
        assert_eq!(
            run(|| FoldseekError::NotInstalled).await,
            StructuralEvidence::NotRun
        );
        match run(|| FoldseekError::Failed {
            status: "exit status: 1".into(),
            stderr: "segfault".into(),
        })
        .await
        {
            StructuralEvidence::NoStructure { reason } => {
                assert!(
                    reason.starts_with("structure comparison failed"),
                    "{reason}"
                )
            }
            other => panic!("expected NoStructure, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn no_accession_or_no_model_is_no_structure_and_never_a_score() {
        let (_tmp, fetcher, work) = structure_scratch("missing");
        let never = |_: &Path,
                     _: &Path,
                     _: &Path|
         -> Result<
            dr_sources::foldseek::TmReading,
            dr_sources::foldseek::FoldseekError,
        > { panic!("no comparison may run without two models") };
        match compare_structures(&fetcher, &work, None, Some("Q92772"), &never).await {
            StructuralEvidence::NoStructure { reason } => assert!(reason.contains("UniProt")),
            other => panic!("expected NoStructure, got {other:?}"),
        }

        // AlphaFold answers with an empty prediction list.
        fetcher
            .cache()
            .put(
                &CacheKey::today(
                    dr_sources::alphafold::source(),
                    "https://alphafold.ebi.ac.uk/api/prediction/P21817",
                ),
                "[]",
            )
            .unwrap();
        match compare_structures(&fetcher, &work, Some("P21817"), Some("Q92772"), &never).await {
            StructuralEvidence::NoStructure { reason } => {
                assert!(
                    reason.contains("AlphaFold has no usable model for P21817"),
                    "{reason}"
                )
            }
            other => panic!("expected NoStructure, got {other:?}"),
        }
        assert_eq!(fetcher.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn a_work_directory_that_cannot_hold_the_models_does_not_run_foldseek() {
        let (_tmp, fetcher, work) = structure_scratch("staging");
        seed_both(&fetcher);
        let never = |_: &Path,
                     _: &Path,
                     _: &Path|
         -> Result<
            dr_sources::foldseek::TmReading,
            dr_sources::foldseek::FoldseekError,
        > { panic!("Foldseek must not run") };
        // The directory does not exist, so the first model cannot be written.
        let gone = work.join("does-not-exist");
        match compare_structures(&fetcher, &gone, Some("O76039"), Some("Q92772"), &never).await {
            StructuralEvidence::NoStructure { reason } => {
                assert!(
                    reason.starts_with("could not stage AF-O76039-F1"),
                    "{reason}"
                )
            }
            other => panic!("expected NoStructure, got {other:?}"),
        }
        // A file where Foldseek's scratch directory goes.
        std::fs::write(work.join("foldseek-tmp"), "").unwrap();
        assert_eq!(
            compare_structures(&fetcher, &work, Some("O76039"), Some("Q92772"), &never).await,
            StructuralEvidence::NotRun
        );
    }
}
