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
    /// A model's reading of a figure in a peer-reviewed paper (`D-068`). Not
    /// `PeerReviewed`: the paper never states the number.
    ModelReadFigure,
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
            Provenance::FigureReading { .. } => Self::ModelReadFigure,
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
/// A direct measurement of the compound moving the target in the route's
/// direction, such as a screen row. It counts as one supporting unit against
/// opposing publications (`D-065`), so a screen-backed candidate is not
/// contradicted by a single opposing record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportingMeasurement {
    /// What was measured, where, as the report should name it.
    pub label: String,
}

pub fn evaluate_counter_evidence(
    compound: &str,
    target_symbol: &str,
    desired_direction: Direction,
    literature: &CounterLiterature,
    measured_support: &[SupportingMeasurement],
) -> CounterEvidenceReport {
    let mut items = Vec::new();
    let comp_upper = compound.to_ascii_uppercase();
    let sym_upper = target_symbol.to_ascii_uppercase();

    let (supporting, opposing, search_state): (&[SourcedRelation], &[SourcedRelation], _) =
        match literature {
            CounterLiterature::Searched {
                supporting,
                opposing,
            } => (
                supporting.as_slice(),
                opposing.as_slice(),
                LiteratureSearch::Searched {
                    opposing_on_target: opposing.len(),
                },
            ),
            CounterLiterature::NotSearched => (&[][..], &[][..], LiteratureSearch::NotSearched),
        };

    // 1. Weigh PubTator 3's relations between this compound and the target, in
    // both directions (`D-062`). Any single opposing relation used to block,
    // so one paper outweighed any number on the other side; on the generated
    // set that blocked 253 of 479 eligible candidates (`D-061`).
    let for_route = PublicationTally::of(supporting, &comp_upper, |d| d == desired_direction);
    let against_route = PublicationTally::of(opposing, &comp_upper, |d| d != desired_direction);
    if let Some(provenance) = against_route
        .provenance
        .clone()
        .filter(|_| against_route.publications > 0)
    {
        // `D-065`: a direct measurement in the route's direction counts as one
        // supporting unit, on the same side as the supporting publications.
        let support = for_route.publications + measured_support.len() as u32;
        let contradicts = against_route.publications > support;
        let measured = if measured_support.is_empty() {
            String::new()
        } else {
            let labels: Vec<&str> = measured_support.iter().map(|m| m.label.as_str()).collect();
            format!(
                ", plus {} direct measurement(s) for it ({})",
                measured_support.len(),
                labels.join("; ")
            )
        };
        items.push(CounterEvidenceItem {
            compound: compound.to_string(),
            target_symbol: target_symbol.to_string(),
            severity: if contradicts {
                CounterEvidenceSeverity::ContradictsDirection
            } else {
                CounterEvidenceSeverity::WeakensMechanisticClaim
            },
            summary: format!(
                "PubTator 3 indexes {} publication(s) for {compound} moving {target_symbol} against the route ({}) and {} for it ({}){measured}; {}",
                against_route.publications,
                against_route.describe(),
                for_route.publications,
                for_route.describe(),
                if contradicts {
                    "the opposing literature outnumbers the support"
                } else {
                    "mixed evidence, reported and not blocking"
                },
            ),
            source_type: SourceType::CuratedDatabase,
            // The response's own provenance, carrying its query date, so two
            // runs of the same cache agree (`D-061`).
            provenance,
            contrasts_with: None,
        });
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

/// Publications PubTator indexes for one compound and one direction.
///
/// `publications` sums PubTator's relation-level counts over relation types.
/// It is not a count of distinct papers: a paper indexed under two relation
/// types (`positive_correlate` and `stimulate`, say) counts twice, on
/// whichever side it falls, and PubTator need not type papers equally often
/// on both sides. The relations endpoint returns counts and no PMIDs, so
/// distinct papers cannot be counted from it.
struct PublicationTally {
    publications: u32,
    relations: Vec<String>,
    provenance: Option<Provenance>,
}

impl PublicationTally {
    /// Relations naming `compound_upper` as the chemical partner, with a
    /// direction `keep` accepts. PubTator names the gene endpoint after the
    /// symbol queried, so one chemical and relation type returned under two
    /// of a gene's symbols (`ADSS2` and its former `ADSS`) is one relation
    /// and counts once, at the larger of its counts.
    fn of(
        relations: &[SourcedRelation],
        compound_upper: &str,
        keep: impl Fn(Direction) -> bool,
    ) -> Self {
        let mut by_type: std::collections::BTreeMap<String, u32> = Default::default();
        let mut provenance_seen = None;
        for SourcedRelation {
            relation: rel,
            provenance,
        } in relations
        {
            let Some(dir) = rel.direction() else {
                continue;
            };
            if !keep(dir) || chemical_partner(rel).as_deref() != Some(compound_upper) {
                continue;
            }
            let count = by_type.entry(format!("{:?}", rel.relation)).or_default();
            *count = (*count).max(rel.publications);
            provenance_seen.get_or_insert_with(|| provenance.clone());
        }
        Self {
            publications: by_type.values().sum(),
            relations: by_type
                .iter()
                .map(|(kind, n)| format!("{kind} x{n}"))
                .collect(),
            provenance: provenance_seen,
        }
    }

    fn describe(&self) -> String {
        if self.relations.is_empty() {
            "none".to_string()
        } else {
            self.relations.join(", ")
        }
    }
}

/// The chemical endpoint of a relation, as an upper-case name.
fn chemical_partner(rel: &dr_sources::pubtator::Relation) -> Option<String> {
    [&rel.source, &rel.target]
        .into_iter()
        .find_map(|h| h.strip_prefix("@CHEMICAL_"))
        .map(|c| c.replace('_', " ").to_ascii_uppercase())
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

    fn sourced(relations: Vec<Relation>) -> Vec<SourcedRelation> {
        relations
            .into_iter()
            .map(|relation| SourcedRelation {
                relation,
                provenance: Provenance::database(
                    DbSource::PubTator,
                    "relations?e1=@GENE_CDKL2",
                    chrono::Utc.with_ymd_and_hms(2026, 11, 6, 0, 0, 0).unwrap(),
                ),
            })
            .collect()
    }

    fn searched(opposing: Vec<Relation>) -> CounterLiterature {
        CounterLiterature::Searched {
            supporting: vec![],
            opposing: sourced(opposing),
        }
    }

    fn rel(kind: RelationType, chem: &str, publications: u32) -> Relation {
        Relation {
            relation: kind,
            source: format!("@CHEMICAL_{chem}"),
            target: "@GENE_CDKL2".into(),
            publications,
        }
    }

    /// `D-062`: opposing literature blocks only when it outnumbers the
    /// supporting literature; a mixed record is reported and does not block.
    #[test]
    fn opposing_literature_blocks_only_when_it_outnumbers_the_supporting_literature() {
        let lit = |for_route: u32, against: u32| CounterLiterature::Searched {
            supporting: sourced(vec![rel(
                RelationType::PositiveCorrelate,
                "TestChem",
                for_route,
            )]),
            opposing: sourced(vec![rel(
                RelationType::NegativeCorrelate,
                "TestChem",
                against,
            )]),
        };

        let mixed = evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &lit(5, 3), &[]);
        assert!(!mixed.has_contradiction());
        assert!(
            mixed.has_mechanistic_weakness(),
            "a mixed record is still reported"
        );
        assert_eq!(
            mixed.items[0].severity,
            CounterEvidenceSeverity::WeakensMechanisticClaim
        );

        let tie = evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &lit(3, 3), &[]);
        assert!(!tie.has_contradiction(), "a tie does not outnumber");

        let outnumbered =
            evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &lit(1, 4), &[]);
        assert!(outnumbered.has_contradiction());
        assert!(outnumbered.items[0].summary.contains("4 publication(s)"));

        // Supporting literature about another compound does not count.
        let other = CounterLiterature::Searched {
            supporting: sourced(vec![rel(RelationType::PositiveCorrelate, "OtherChem", 50)]),
            opposing: sourced(vec![rel(RelationType::NegativeCorrelate, "TestChem", 1)]),
        };
        assert!(
            evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &other, &[])
                .has_contradiction()
        );

        // PubTator names the gene endpoint after the symbol queried, so the
        // same relation comes back as `@GENE_ADSS2` and `@GENE_ADSS` (the
        // shape cached on 2026-11-06 for hadacidin). It counts once, at the
        // larger count: 2 against 3 is mixed, not 4 against 3.
        let under = |kind, gene: &str, n| Relation {
            relation: kind,
            source: "@CHEMICAL_TestChem".into(),
            target: format!("@GENE_{gene}"),
            publications: n,
        };
        let two_symbols = CounterLiterature::Searched {
            supporting: sourced(vec![under(RelationType::PositiveCorrelate, "ADSS2", 3)]),
            opposing: sourced(vec![
                under(RelationType::NegativeCorrelate, "ADSS2", 2),
                under(RelationType::NegativeCorrelate, "ADSS", 2),
            ]),
        };
        let r = evaluate_counter_evidence("TestChem", "ADSS2", Direction::Up, &two_symbols, &[]);
        assert!(!r.has_contradiction(), "{:?}", r.items);
        assert!(
            r.items[0].summary.contains("2 publication(s)"),
            "{}",
            r.items[0].summary
        );

        // Two relation types are two relations and both count.
        let two_types = CounterLiterature::Searched {
            supporting: sourced(vec![under(RelationType::PositiveCorrelate, "ADSS2", 3)]),
            opposing: sourced(vec![
                under(RelationType::NegativeCorrelate, "ADSS2", 2),
                under(RelationType::Inhibit, "ADSS", 2),
            ]),
        };
        assert!(
            evaluate_counter_evidence("TestChem", "ADSS2", Direction::Up, &two_types, &[])
                .has_contradiction()
        );
    }

    /// `D-065`: a direct measurement in the route's direction counts as one
    /// supporting unit, so one opposing record no longer contradicts a
    /// screen-backed candidate that PubTator has nothing in favour of.
    #[test]
    fn a_direct_measurement_counts_as_support_against_one_opposing_record() {
        let one_against = searched(vec![rel(RelationType::NegativeCorrelate, "TestChem", 1)]);
        let screen = [SupportingMeasurement {
            label: "2.53x in NGN2 neurons (Rarebase)".into(),
        }];
        assert!(
            evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &one_against, &[])
                .has_contradiction()
        );
        let with_screen =
            evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &one_against, &screen);
        assert!(!with_screen.has_contradiction(), "1 against 1 is a tie");
        assert!(
            with_screen.items[0]
                .summary
                .contains("plus 1 direct measurement(s) for it (2.53x in NGN2 neurons (Rarebase))"),
            "{}",
            with_screen.items[0].summary
        );
        let two_against = searched(vec![rel(RelationType::NegativeCorrelate, "TestChem", 2)]);
        assert!(
            evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &two_against, &screen)
                .has_contradiction(),
            "it counts once, not as a veto"
        );
    }

    /// A report written before supporting relations were recorded must not
    /// read as "none supporting": any one opposing relation would then block.
    #[test]
    fn a_report_without_supporting_relations_does_not_deserialize() {
        let old = r#"{"state":"searched","opposing":[]}"#;
        assert!(serde_json::from_str::<CounterLiterature>(old).is_err());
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

        let hit = evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &lit, &[]);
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
                CounterLiterature::Searched { opposing, .. } => opposing[0].provenance.clone(),
                CounterLiterature::NotSearched => unreachable!(),
            },
            "a finding is dated by its query, not by the print run"
        );

        // A different compound on the same target is not contradicted.
        let other = evaluate_counter_evidence("OtherChem", "CDKL2", Direction::Up, &lit, &[]);
        assert!(!other.has_contradiction());

        let never = evaluate_counter_evidence(
            "TestChem",
            "CDKL2",
            Direction::Up,
            &CounterLiterature::NotSearched,
            &[],
        );
        assert!(!never.has_contradiction());
        assert_eq!(never.literature, LiteratureSearch::NotSearched);
    }

    #[test]
    fn oxypurinol_surfaces_sekine_2023_counter_evidence_and_opposing_pubtator_edges_are_flagged() {
        let none = CounterLiterature::Searched {
            supporting: vec![],
            opposing: vec![],
        };
        let oxy = evaluate_counter_evidence("Oxypurinol", "XDH", Direction::Down, &none, &[]);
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
            &[],
        );
        assert!(opp.has_contradiction());

        let allo = evaluate_counter_evidence("Allopurinol", "CDKL2", Direction::Up, &none, &[]);
        assert_eq!(allo.items.len(), 1);
        assert_eq!(
            allo.items[0].severity,
            CounterEvidenceSeverity::Informational
        );

        let met = evaluate_counter_evidence("Metformin", "ADSS2", Direction::Up, &none, &[]);
        assert_eq!(met.items.len(), 1);
        assert_eq!(met.items[0].source_type, SourceType::PeerReviewed);
    }

    #[test]
    fn every_provenance_tier_is_tagged_with_the_kind_of_source_it_is() {
        let when = chrono::Utc.with_ymd_and_hms(2026, 10, 30, 0, 0, 0).unwrap();
        let db = |s: DbSource| Provenance::database(s, "x", when);
        let cases = [
            (db(DbSource::OpenFda), SourceType::RegulatoryLabel),
            (db(DbSource::OnSides), SourceType::RegulatoryLabel),
            (db(DbSource::DrugCentral), SourceType::RegulatoryLabel),
            (
                db(DbSource::SigComLincs),
                SourceType::ComputationalPrediction,
            ),
            (db(DbSource::Lincs), SourceType::ComputationalPrediction),
            (
                db(DbSource::MatrixEveryCure),
                SourceType::ComputationalPrediction,
            ),
            (db(DbSource::Gtex), SourceType::CuratedDatabase),
            (db(DbSource::PubTator), SourceType::CuratedDatabase),
            (
                Provenance::computed("foldseek", "9", 0),
                SourceType::ComputationalPrediction,
            ),
            // An inference is tagged at the lowest tier there is, beside a
            // slide-deck assertion, never beside a paper.
            (
                Provenance::inferred(vec![], "pathway logic"),
                SourceType::ExpertCorrespondence,
            ),
            (
                Provenance::primary(Pmid::new(36058289).unwrap(), None),
                SourceType::PeerReviewed,
            ),
        ];
        for (prov, want) in cases {
            assert_eq!(SourceType::from_provenance(&prov), want, "{prov:?}");
        }
    }

    #[test]
    fn only_a_directed_opposing_relation_naming_this_compound_is_weighed() {
        let rel = |relation: RelationType, source: &str, target: &str| Relation {
            relation,
            source: source.into(),
            target: target.into(),
            publications: 4,
        };
        let ignored = searched(vec![
            // No direction at all.
            rel(RelationType::Cause, "@CHEMICAL_TestChem", "@GENE_CDKL2"),
            // Filed as opposing but pointing the route's way.
            rel(
                RelationType::PositiveCorrelate,
                "@CHEMICAL_TestChem",
                "@GENE_CDKL2",
            ),
            // Opposing, but no chemical on either side.
            rel(
                RelationType::NegativeCorrelate,
                "@GENE_CDKL5",
                "@GENE_CDKL2",
            ),
            // Opposing, about a different chemical.
            rel(RelationType::Inhibit, "@CHEMICAL_OtherChem", "@GENE_CDKL2"),
        ]);
        let r = evaluate_counter_evidence("TestChem", "CDKL2", Direction::Up, &ignored, &[]);
        assert!(r.items.is_empty(), "{:?}", r.items);
        // The search still ran, and says how many opposing relations it read.
        assert_eq!(
            r.literature,
            LiteratureSearch::Searched {
                opposing_on_target: 4
            }
        );

        // The chemical may sit on either side of the relation, and its
        // PubTator underscores read as spaces.
        let reversed = searched(vec![rel(
            RelationType::Inhibit,
            "@GENE_CDKL2",
            "@CHEMICAL_Test_Chem",
        )]);
        let r = evaluate_counter_evidence("Test Chem", "CDKL2", Direction::Up, &reversed, &[]);
        assert!(r.has_contradiction());
        assert!(
            r.items[0]
                .summary
                .contains("4 publication(s) for Test Chem moving CDKL2 against the route (Inhibit x4) and 0 for it (none)"),
            "{}",
            r.items[0].summary
        );
    }
}
