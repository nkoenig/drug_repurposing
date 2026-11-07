//! Layer 3 Rules 4 & 5 — Counter-Evidence Search & Source-Type Tagging (`ARCHITECTURE.md` §5).
//!
//! - **Counter-evidence search:** Actively looks for contradicting directional
//!   claims before ranking, not after. The Oxypurinol vs. Allopurinol case is
//!   the template: Dr. Frame's physician letter calls oxypurinol a potent XDH
//!   inhibitor, whereas Sekine et al. 2023 (*J Biol Chem*, `PMID:36642191`)
//!   demonstrated that standalone oxypurinol is measurably *less* effective
//!   than allopurinol because spontaneous re-oxidation of the `Mo(IV)` cofactor
//!   weakens oxypurinol binding, and allopurinol's own electron transfer is
//!   required to regenerate the tight `Mo(IV)-oxypurinol` complex.
//! - **Source-type tagging:** Distinguishes `PeerReviewed`, `Preprint`,
//!   `RegulatoryLabel`, `CuratedDatabase`, `ComputationalPrediction`, and
//!   `ExpertCorrespondence` structurally.

use dr_core::evidence::{Direction, Evidence};
use dr_core::ids::Pmid;
use dr_core::provenance::{DbSource, Provenance};
use dr_layer2::literature::{CounterLiterature, SourcedRelation};
use serde::{Deserialize, Serialize};

/// Structural tag classifying the nature of a source (`ARCHITECTURE.md` §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    /// Peer-reviewed journal publication with a PubMed ID (`PMID`).
    PeerReviewed,
    /// Preprint server manuscript (`bioRxiv` / `medRxiv`).
    Preprint,
    /// Official regulatory prescribing label (`OpenFDA` SPL / `OnSIDES`).
    RegulatoryLabel,
    /// Curated biomedical database or primary high-throughput screen (`Ensembl`, `GTEx`, `OpenTargets`, `Rarebase`).
    CuratedDatabase,
    /// Computational model output (`TxGNN`, `SigCom LINCS` BING inference, `MATRIX`).
    ComputationalPrediction,
    /// Unreviewed expert correspondence, clinical letter, or slide deck assertion.
    ExpertCorrespondence,
}

impl SourceType {
    /// Classify a [`Provenance`] record into its [`SourceType`].
    pub fn from_provenance(prov: &Provenance) -> Self {
        match prov {
            Provenance::Primary { .. } => Self::PeerReviewed,
            Provenance::Database { source, .. } => match source {
                DbSource::OpenFda | DbSource::OnSides | DbSource::DrugCentral => {
                    Self::RegulatoryLabel
                }
                DbSource::SigComLincs | DbSource::Lincs | DbSource::MatrixEveryCure => {
                    Self::ComputationalPrediction
                }
                _ => Self::CuratedDatabase,
            },
            Provenance::Computed { .. } => Self::ComputationalPrediction,
            Provenance::Inferred { .. } => Self::ExpertCorrespondence,
        }
    }
}

/// One tagged evidence citation attached to a candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaggedSource {
    pub slot_or_role: String,
    pub source_type: SourceType,
    pub citation: String,
    pub is_inferred: bool,
}

/// How severely a counter-evidence finding affects a candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CounterEvidenceSeverity {
    /// Contextual nuance or dose/formulation consideration; does not block emission.
    Informational,
    /// Directly weakens the proposed mechanism or shows an alternative drug is superior
    /// (e.g. Sekine 2023 showing standalone oxypurinol is inferior to allopurinol).
    WeakensMechanisticClaim,
    /// Contradicts the required perturbation direction in the target tissue.
    ContradictsDirection,
}

/// One piece of counter-evidence or conflicting literature surfaced for a compound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterEvidenceItem {
    pub compound: String,
    pub target_symbol: String,
    pub severity: CounterEvidenceSeverity,
    pub summary: String,
    pub source_type: SourceType,
    pub provenance: Provenance,
    /// Optional contrasting source (e.g. `ExpertCorrespondence` vs `PeerReviewed`).
    pub contrasts_with: Option<String>,
}

/// Whether this audit read the literature or only the compiled-in audits (`D-061`).
///
/// Until `D-061` every production call passed an empty relation list, so every
/// report looked like a literature search that found nothing. It never ran.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum LiteratureSearch {
    /// PubTator's relations on the target were read; `opposing_on_target`
    /// opposed the route, for any compound.
    Searched { opposing_on_target: usize },
    /// No relation search exists for this pair, so only the compiled-in audits
    /// ran. Not a clean result.
    #[default]
    NotSearched,
}

/// Full counter-evidence audit for one `(compound, target)` pair.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterEvidenceReport {
    pub items: Vec<CounterEvidenceItem>,
    #[serde(default)]
    pub literature: LiteratureSearch,
}

impl CounterEvidenceReport {
    pub fn has_contradiction(&self) -> bool {
        self.items
            .iter()
            .any(|i| i.severity == CounterEvidenceSeverity::ContradictsDirection)
    }

    pub fn has_mechanistic_weakness(&self) -> bool {
        self.items
            .iter()
            .any(|i| i.severity >= CounterEvidenceSeverity::WeakensMechanisticClaim)
    }
}

/// Evaluate counter-evidence for `(compound, target_symbol, desired_direction)`
/// from PubTator 3 relations on the target gene plus curated primary-literature audits.
///
/// `literature` is a required argument and a state rather than a slice: an
/// empty slice was the only thing any caller ever passed, and it read exactly
/// like a search that found nothing (`D-061`).
pub fn evaluate_counter_evidence(
    compound: &str,
    target_symbol: &str,
    desired_direction: Direction,
    literature: &CounterLiterature,
) -> CounterEvidenceReport {
    let mut items = Vec::new();
    let comp_upper = compound.to_ascii_uppercase();
    let sym_upper = target_symbol.to_ascii_uppercase();

    let (opposing, search_state): (&[SourcedRelation], LiteratureSearch) = match literature {
        CounterLiterature::Searched { opposing } => (
            opposing,
            LiteratureSearch::Searched {
                opposing_on_target: opposing.len(),
            },
        ),
        CounterLiterature::NotSearched => (&[], LiteratureSearch::NotSearched),
    };

    // 1. Check PubTator 3 relations for opposing chemical->gene direction on the same target.
    for SourcedRelation {
        relation: rel,
        provenance,
    } in opposing
    {
        let Some(rel_dir) = rel.direction() else {
            continue;
        };
        if rel_dir == desired_direction {
            continue;
        }
        let chem_handle = if rel.source.starts_with("@CHEMICAL_") {
            &rel.source
        } else if rel.target.starts_with("@CHEMICAL_") {
            &rel.target
        } else {
            continue;
        };
        let chem_clean = chem_handle
            .strip_prefix("@CHEMICAL_")
            .unwrap_or(chem_handle)
            .replace('_', " ")
            .to_ascii_uppercase();
        if chem_clean == comp_upper {
            items.push(CounterEvidenceItem {
                compound: compound.to_string(),
                target_symbol: target_symbol.to_string(),
                severity: CounterEvidenceSeverity::ContradictsDirection,
                summary: format!(
                    "PubTator 3 indexes {} opposing {:?} relation ({:?}) between {} and {} ({} publication(s))",
                    rel.publications, rel_dir, rel.relation, compound, target_symbol, rel.publications
                ),
                source_type: SourceType::CuratedDatabase,
                // The response's own provenance, carrying its query date. This
                // was `Utc::now()`, which dated the claim to the print run and
                // made two runs of the same cache differ (`D-061`).
                provenance: provenance.clone(),
                contrasts_with: None,
            });
        }
    }

    // 2. Curated primary-literature counter-evidence & source-type audits (`ARCHITECTURE.md` §5).
    if comp_upper.contains("OXYPURINOL") {
        // Sekine et al. 2023 (J Biol Chem, PMID:36642191) vs Dr. Frame expert letter
        items.push(CounterEvidenceItem {
            compound: compound.to_string(),
            target_symbol: target_symbol.to_string(),
            severity: CounterEvidenceSeverity::WeakensMechanisticClaim,
            summary: "Sekine et al. 2023 (J Biol Chem) demonstrated that standalone oxypurinol is measurably less potent than allopurinol at inhibiting XDH: spontaneous re-oxidation of the Mo(IV) cofactor to Mo(VI) causes oxypurinol dissociation, whereas allopurinol's own catalytic hydroxylation reduces Mo(VI)->Mo(IV) to continuously regenerate the tight inhibit complex. In addition, Rarebase NGN2 neuron screening tested allopurinol (2.53x CDKL2 upregulation), not standalone oxypurinol.".into(),
            source_type: SourceType::PeerReviewed,
            provenance: Provenance::primary(
                Pmid::new(36642191).expect("valid Sekine 2023 PMID"),
                Some("Sekine et al. 2023 J Biol Chem 299(2):102899".into()),
            ),
            contrasts_with: Some(
                "ExpertCorrespondence: Dr. Frame physician letter proposing standalone oxypurinol as equivalent/superior XO inhibitor".into(),
            ),
        });
    }

    if comp_upper.contains("ALLOPURINOL") && sym_upper == "CDKL2" {
        items.push(CounterEvidenceItem {
            compound: compound.to_string(),
            target_symbol: target_symbol.to_string(),
            severity: CounterEvidenceSeverity::Informational,
            summary: "Rarebase Function NGN2 neuron screen (2.53-fold CDKL2 upregulation, q=0.059) is borderline FDR-significant (q<0.10 threshold) and the proximal transcriptional mechanism linking XDH inhibition / purine salvage to CDKL2 transcription remains uncharacterized; clinical anchor (n=9 open-label pilot, -63.2% median seizure reduction) is unblinded caregiver diary data and must not be treated as a calibrated effect size.".into(),
            source_type: SourceType::CuratedDatabase,
            provenance: Provenance::primary(
                Pmid::new(38326557).expect("valid Silvestre 2024 PMID"),
                Some("ARCHITECTURE.md §1 & §7 counter-evidence note".into()),
            ),
            contrasts_with: Some(
                "ExpertCorrespondence: CDKL5 Primary Discussion Slide Deck comparison of open-label -63.2% vs blinded RCT ganaxolone ~38%".into(),
            ),
        });
    }

    if comp_upper.contains("METFORMIN") && sym_upper == "ADSS2" {
        items.push(CounterEvidenceItem {
            compound: compound.to_string(),
            target_symbol: target_symbol.to_string(),
            severity: CounterEvidenceSeverity::Informational,
            summary: "Cheng et al. 2022 (PMID:36058289) measured Metformin -> ADSS2 upregulation (1.80-fold mRNA/protein) in healthy rat gastrocnemius muscle in vivo; supratherapeutic metformin concentrations can mildly inhibit mitochondrial Complex I and elevate lactate, so renal function (eGFR) and plasma lactate should be monitored in myopathy patients.".into(),
            source_type: SourceType::PeerReviewed,
            provenance: Provenance::primary(
                Pmid::new(36058289).expect("valid Cheng 2022 PMID"),
                Some("Cheng et al. 2022 Fig 3 & FDA SPL Boxed Warning".into()),
            ),
            contrasts_with: None,
        });
    }

    CounterEvidenceReport {
        items,
        literature: search_state,
    }
}

/// Tag all four slots of an emitted candidate with their structural [`SourceType`]s.
pub fn tag_candidate_sources(
    slot1: &Evidence,
    slot2_prov: &Provenance,
    slot3: &Evidence,
    safety_supporting: &[Evidence],
) -> Vec<TaggedSource> {
    let mut tags = vec![
        TaggedSource {
            slot_or_role: "Slot 1 (TargetJustification)".into(),
            source_type: SourceType::from_provenance(&slot1.provenance),
            citation: slot1.provenance.citation(),
            is_inferred: slot1.is_inferred(),
        },
        TaggedSource {
            slot_or_role: "Slot 2 (CompoundToTarget)".into(),
            source_type: SourceType::from_provenance(slot2_prov),
            citation: slot2_prov.citation(),
            is_inferred: slot2_prov.is_inferred(),
        },
        TaggedSource {
            slot_or_role: "Slot 3 (TissueContext)".into(),
            source_type: SourceType::from_provenance(&slot3.provenance),
            citation: slot3.provenance.citation(),
            is_inferred: slot3.is_inferred(),
        },
    ];
    for ev in safety_supporting {
        tags.push(TaggedSource {
            slot_or_role: "Slot 4 (SafetyDirection)".into(),
            source_type: SourceType::from_provenance(&ev.provenance),
            citation: ev.provenance.citation(),
            is_inferred: ev.is_inferred(),
        });
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    use dr_sources::pubtator::{Relation, RelationType};

    fn searched(opposing: Vec<Relation>) -> CounterLiterature {
        CounterLiterature::Searched {
            opposing: opposing
                .into_iter()
                .map(|relation| SourcedRelation {
                    relation,
                    provenance: Provenance::database(
                        DbSource::PubTator,
                        "relations?e1=@GENE_CDKL2",
                        chrono::Utc.with_ymd_and_hms(2026, 11, 6, 0, 0, 0).unwrap(),
                    ),
                })
                .collect(),
        }
    }

    use chrono::TimeZone;

    /// `D-061`: the opposing relations reach the check, the finding carries
    /// the query's date rather than the clock's, and a pair nobody searched
    /// says so instead of reading as clean.
    #[test]
    fn an_opposing_relation_blocks_and_an_unsearched_pair_says_it_was_not_searched() {
        let rel = Relation {
            relation: RelationType::NegativeCorrelate,
            source: "@CHEMICAL_TestChem".into(),
            target: "@GENE_CDKL2".into(),
            publications: 3,
        };
        let lit = searched(vec![rel]);

        let hit = evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &lit);
        assert!(hit.has_contradiction());
        assert_eq!(
            hit.literature,
            LiteratureSearch::Searched {
                opposing_on_target: 1
            }
        );
        assert_eq!(
            hit.items[0].provenance,
            match &lit {
                CounterLiterature::Searched { opposing } => opposing[0].provenance.clone(),
                CounterLiterature::NotSearched => unreachable!(),
            },
            "a finding is dated by its query, not by the print run"
        );

        // A different compound on the same target is not contradicted.
        let other = evaluate_counter_evidence("OtherChem", "CDKL2", Direction::Up, &lit);
        assert!(!other.has_contradiction());

        let never = evaluate_counter_evidence(
            "TestChem",
            "CDKL2",
            Direction::Up,
            &CounterLiterature::NotSearched,
        );
        assert!(!never.has_contradiction());
        assert_eq!(never.literature, LiteratureSearch::NotSearched);
    }

    #[test]
    fn oxypurinol_surfaces_sekine_2023_counter_evidence_and_opposing_pubtator_edges_are_flagged() {
        let none = CounterLiterature::Searched { opposing: vec![] };
        let oxy = evaluate_counter_evidence("Oxypurinol", "XDH", Direction::Down, &none);
        assert!(oxy.has_mechanistic_weakness());
        assert!(!oxy.has_contradiction());
        assert!(oxy.items[0].summary.contains("Sekine et al. 2023"));
        assert!(
            oxy.items[0]
                .contrasts_with
                .as_deref()
                .unwrap()
                .contains("ExpertCorrespondence")
        );

        let opposing_rel = Relation {
            relation: RelationType::NegativeCorrelate,
            source: "@CHEMICAL_TestChem".into(),
            target: "@GENE_CDKL2".into(),
            publications: 3,
        };
        let opp = evaluate_counter_evidence(
            "TestChem",
            "CDKL2",
            Direction::Up,
            &searched(vec![opposing_rel]),
        );
        assert!(opp.has_contradiction());

        let allo = evaluate_counter_evidence("Allopurinol", "CDKL2", Direction::Up, &none);
        assert_eq!(allo.items.len(), 1);
        assert_eq!(
            allo.items[0].severity,
            CounterEvidenceSeverity::Informational
        );

        let met = evaluate_counter_evidence("Metformin", "ADSS2", Direction::Up, &none);
        assert_eq!(met.items.len(), 1);
        assert_eq!(met.items[0].source_type, SourceType::PeerReviewed);
    }
}
