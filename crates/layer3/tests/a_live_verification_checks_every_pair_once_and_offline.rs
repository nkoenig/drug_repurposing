//! `verify_live`: the Layer 3 half of a live run, driven from a seeded cache.
//!
//! Every pair Layer 2 names gets one direction check and one identity
//! resolution, both read from the same OpenFDA label (`D-036`), and a non-US
//! register is consulted only when the US label establishes no approval
//! (`D-056`). The test asserts the run was served entirely from disk, so a
//! pair whose URL the test forgot to seed fails here rather than reaching the
//! network.
//!
//! The OpenFDA bodies under `tests/fixtures/openfda/` are real cached
//! `/drug/label.json` responses for allopurinol, clozapine and cytarabine,
//! cut to their first record, the identity fields and the sections the
//! direction check reads, each section truncated at 600 characters. A name
//! with no label is seeded with `{"results":[]}`, which is exactly what
//! `openfda::fetch_drug_label` caches when the API answers 404.

use dr_core::candidate::{SlotFailure, SlotState};
use dr_core::compound::{NonUsJurisdiction, RegulatoryStatus};
use dr_core::evidence::{
    ClaimType, Confidence, Direction, Evidence, ExperimentalCondition, Levels, Measurand,
    MeasuredEffect,
};
use dr_core::gene::known;
use dr_core::ids::{EvidenceId, Pmid};
use dr_core::provenance::{DbSource, L1000Tier, Provenance};
use dr_core::{GeneClass, RiskTier};
use dr_layer1::{
    CaseInput, CeilingAssessment, CeilingFlag, CompositeScore, Layer1Report, Layer1Verdict,
    MolecularConsequence, ParalogAbundance, TargetCandidate, TargetRole, VariantAssessment,
    Zygosity,
};
use dr_layer2::kg_prior::{KgPriorReport, KgPriorRow};
use dr_layer2::literature::{CounterLiterature, ExtractionFunnel, LiteratureCompoundHit};
use dr_layer2::pathway::{PathwayDrugCandidate, PathwayReport};
use dr_layer2::replication::TissueReplication;
use dr_layer2::signature::{
    EffectEvidence, SignatureCompoundHit, SignatureSourceKind, TargetSignatureReport,
};
use dr_layer2::{Layer2Report, TargetCompoundReport};
use dr_layer3::{Layer3Report, verify_live};
use dr_sources::cache::Cache;
use dr_sources::ema::{EmaLookup, EmaRegister};
use dr_sources::pubtator::{self, EntityId, RelationType};
use dr_sources::{CacheKey, Fetcher, openfda};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const ALLOPURINOL_LABEL: &str = include_str!("fixtures/openfda/allopurinol.json");
const CLOZAPINE_LABEL: &str = include_str!("fixtures/openfda/clozapine.json");
const CYTARABINE_LABEL: &str = include_str!("fixtures/openfda/cytarabine.json");
/// What `fetch_drug_label` caches for a 404.
const NO_LABEL: &str = r#"{"results":[]}"#;

fn case() -> CaseInput {
    CaseInput {
        case_id: "cdkl5_live".into(),
        disease_name: "CDKL5 deficiency disorder".into(),
        disease_id: Some("MONDO:0010396".into()),
        gene_symbol: "CDKL5".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::DeletionNoTranscript,
        zygosity: Zygosity::Heterozygous,
        sex: None,
        target_tissues: vec!["Brain_Cortex".into()],
        phenotypes_hpo: vec!["HP:0001250".into()],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    }
}

fn rarebase() -> Provenance {
    Provenance::primary(Pmid::new(38326557).unwrap(), Some("Rarebase screen".into()))
}

fn slot1() -> Evidence {
    Evidence {
        id: EvidenceId::new("slot1-cdkl2").unwrap(),
        claim: ClaimType::FunctionallyRedundantWith,
        subject: "CDKL2".into(),
        object: "CDKL5".into(),
        provenance: rarebase(),
        confidence: Confidence::new(0.85).unwrap(),
        statement: "CDKL2 is a CDKL5 paralog".into(),
    }
}

fn ceiling() -> CeilingAssessment {
    CeilingAssessment {
        risk_tier: RiskTier::Moderate,
        flags: vec![CeilingFlag {
            summary: "CDKL2 has an EMT role in breast cancer".into(),
            tier: RiskTier::Moderate,
            provenance: Provenance::primary(Pmid::new(25187166).unwrap(), None),
        }],
    }
}

fn layer1(case: &CaseInput) -> Layer1Report {
    Layer1Report {
        weights: dr_rank::WeightVector::designed(),
        case: case.clone(),
        disease_gene: known::cdkl5().unwrap(),
        variant_assessment: VariantAssessment::evaluate(case, true),
        verdict: Layer1Verdict::Targets {
            candidates: vec![TargetCandidate {
                target: known::cdkl2().unwrap(),
                role: TargetRole::CompensatingParalog,
                direction: Direction::Up,
                composite_score: 0.615,
                composite: CompositeScore::measured(0.615, 0.80).unwrap(),
                scored_dimensions: 5,
                rationale: "top paralog".into(),
                slot1_evidence: slot1(),
                ceiling: ceiling(),
                dimensions: None,
                abundance: ParalogAbundance::NotMeasured {
                    reason: "test fixture".into(),
                },
                class: GeneClass::KinaseOrPhosphatase,
                class_source: Some("Kinase".into()),
            }],
            dropped: vec![],
        },
    }
}

fn allopurinol_effect() -> MeasuredEffect {
    MeasuredEffect::new(
        "Allopurinol",
        known::cdkl2().unwrap(),
        2.53_f64.log2(),
        Measurand::Transcript,
        "Human iPSC-derived NGN2 glutamatergic neurons (Rarebase Function screen)",
        ExperimentalCondition::stated("10 uM, 24 h"),
        Levels::NotAvailable,
        rarebase(),
    )
    .unwrap()
}

fn literature_hit(compound: &str, effect: Option<MeasuredEffect>) -> LiteratureCompoundHit {
    LiteratureCompoundHit {
        compound: compound.into(),
        chemical_entity_id: format!("@CHEMICAL_{compound}"),
        target: known::cdkl2().unwrap(),
        direction: Direction::Up,
        relation_type: RelationType::PositiveCorrelate,
        matched_gene_symbol: "CDKL2".into(),
        isoform_resolved: true,
        isoform_note: "inline NCBIGene:8999".into(),
        papers: vec![],
        measured_effect: effect,
    }
}

fn layer2() -> Layer2Report {
    let cdkl2 = known::cdkl2().unwrap();
    Layer2Report {
        case_id: "cdkl5_live".into(),
        disease_name: "CDKL5 deficiency disorder".into(),
        disease_gene: known::cdkl5().unwrap(),
        target_reports: vec![TargetCompoundReport {
            extraction: ExtractionFunnel::not_run(),
            target: cdkl2.clone(),
            target_class: GeneClass::KinaseOrPhosphatase,
            class_source: Some("Kinase".into()),
            direction: Direction::Up,
            slot1_justification: Some(slot1()),
            // Allopurinol appears twice for the same target, once per engine:
            // one direction check, and one emission.
            literature_hits: vec![
                literature_hit("Cytarabine", None),
                literature_hit("Allopurinol", Some(allopurinol_effect())),
            ],
            signature_report: TargetSignatureReport {
                target: cdkl2.clone(),
                direction: Direction::Up,
                l1000_tier: L1000Tier::Bing,
                l1000_matched_symbol: Some("CDKL2".into()),
                l1000_queried: true,
                hits: vec![
                    SignatureCompoundHit {
                        compound: "Allopurinol".into(),
                        source_kind: SignatureSourceKind::DirectCellScreen,
                        cell_line_or_model: "NGN2 neurons".into(),
                        dose: Some("10 uM".into()),
                        timepoint: Some("24 h".into()),
                        tissue_matched: true,
                        tissue_replication: TissueReplication::NotApplicable,
                        transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
                        effect: EffectEvidence::Quantified(Box::new(allopurinol_effect())),
                    },
                    // In the committed EMA fixture as a single-substance
                    // authorised product, and with no US label.
                    SignatureCompoundHit {
                        compound: "Fixtamol".into(),
                        source_kind: SignatureSourceKind::SigComLincsL1000,
                        cell_line_or_model: "NEU".into(),
                        dose: Some("10 uM".into()),
                        timepoint: Some("24 h".into()),
                        tissue_matched: true,
                        // No replication test ran for this hit.
                        tissue_replication: TissueReplication::NotTested,
                        transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
                        effect: EffectEvidence::DirectionOnly {
                            direction: Direction::Up,
                            statistic: "rank enrichment z=1.73 (not a fold change)".into(),
                            provenance: rarebase(),
                        },
                    },
                ],
                opposing_measurements: Vec::new(),
                proposed_screen: None,
            },
            slot2_effects: vec![allopurinol_effect()],
            counter_literature: CounterLiterature::NotSearched,
        }],
        pathway_report: Some(PathwayReport {
            seed_symbol: "CDKL5".into(),
            seed_ensembl_id: "ENSG00000008086".into(),
            pathways: vec![],
            inspected_nodes: vec![],
            drug_candidates: vec![
                pathway_drug("OXYPURINOL", "CHEMBL859"),
                // Not one of the audited comparators, so it is never checked
                // and never reported.
                pathway_drug("Febuxostat", "CHEMBL1164729"),
            ],
        }),
        kg_prior_report: Some(KgPriorReport {
            total_drugs_scored: 7957,
            promiscuous_hubs_flagged: 4,
            collapsed_embeddings_flagged: 2496,
            top_indications: vec![KgPriorRow {
                rank: 1,
                drug_id: "DB00363".into(),
                drug: "Clozapine".into(),
                score: 3.548,
                percentile: 100.0,
                promiscuous_hub: false,
                collapsed_embedding: false,
                adjusted_score: 3.548,
            }],
            top_contraindications: vec![],
            audited_compounds: vec![],
        }),
    }
}

fn pathway_drug(compound: &str, chembl: &str) -> PathwayDrugCandidate {
    PathwayDrugCandidate {
        compound: compound.into(),
        chembl_id: chembl.into(),
        max_clinical_stage: "PHASE_2_3".into(),
        action_type: "INHIBITOR".into(),
        mechanism_of_action: "Xanthine dehydrogenase inhibitor".into(),
        pathway_node_symbol: "XDH".into(),
        pathway_node_ensembl: "ENSG00000158125".into(),
        node_relationship: "purine salvage partner".into(),
        provenance: rarebase(),
    }
}

fn seed(cache: &Cache, compound: &str, label: &str) {
    cache
        .put(
            &CacheKey::today(
                DbSource::OpenFda,
                openfda::urls::label_by_generic_name(compound, 3),
            ),
            label,
        )
        .unwrap();
    let handle = format!(
        "@CHEMICAL_{}",
        openfda::normalize_drug_name(compound).replace(' ', "_")
    );
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::relations(&EntityId::parse(&handle).unwrap(), Some("cause"), None),
            ),
            "[]",
        )
        .unwrap();
}

/// A new empty directory per call, removed with everything under it when the
/// returned guard drops.
fn scratch_dir(tag: &str) -> (TempDir, PathBuf) {
    let tmp = tempfile::Builder::new()
        .prefix(&format!("dr-l3-{tag}-"))
        .tempdir()
        .unwrap();
    let dir = tmp.path().to_path_buf();
    (tmp, dir)
}

fn ema_fixture() -> EmaRegister {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../sources/tests/fixtures/ema_fixture.xlsx");
    EmaRegister::from_xlsx(&path).expect("the committed EMA fixture loads")
}

async fn run() -> (Layer3Report, dr_sources::http::TrafficCounts) {
    run_with(&dr_layer3::exposure::ExposureRoute::Off).await
}

async fn run_with(
    exposure: &dr_layer3::exposure::ExposureRoute<'_>,
) -> (Layer3Report, dr_sources::http::TrafficCounts) {
    let (_tmp, dir) = scratch_dir("verify-live");
    let cache = Cache::new(&dir);
    seed(&cache, "Allopurinol", ALLOPURINOL_LABEL);
    seed(&cache, "Clozapine", CLOZAPINE_LABEL);
    seed(&cache, "Cytarabine", CYTARABINE_LABEL);
    seed(&cache, "Fixtamol", NO_LABEL);
    seed(&cache, "OXYPURINOL", NO_LABEL);
    // Febuxostat is the Engine P comparator the two-name allowlist skipped
    // before any evidence was read (`OQ-31`, `D-077`). Seeded with no label,
    // because this fixture has no captured openFDA response for it -- so what
    // this test pins is that the check *runs and leaves a record*, not a claim
    // about febuxostat's approval status.
    seed(&cache, "Febuxostat", NO_LABEL);
    let fetcher = Fetcher::new(cache).unwrap();
    let register = ema_fixture();

    let case = case();
    let l3 = verify_live(
        &fetcher,
        &case,
        &layer1(&case),
        &layer2(),
        &EmaLookup::Register(&register),
        &dr_core::transfer::TransferPolicy::NotSet,
        exposure,
    )
    .await
    .expect("every URL is seeded");
    let traffic = fetcher.traffic();
    (l3, traffic)
}

#[tokio::test]
async fn every_pair_is_checked_once_and_from_the_cache() {
    let (l3, traffic) = run().await;
    // Six distinct (compound, target) pairs, two requests each: the label and
    // the PubTator CAUSE relations. Allopurinol's second engine does not cost
    // a second check. Febuxostat is the sixth, and asking about it is the
    // whole of `D-077`: the pair it adds is the cost of not deciding by name.
    assert_eq!(traffic.live_fetches, 0, "{traffic:?}");
    assert_eq!(traffic.cache_hits, 12, "{traffic:?}");
    assert_eq!(l3.layer1_targets, 1);
    assert_eq!(l3.targets_examined, 1);
    assert!(l3.hazard_keywords.iter().any(|k| k == "seizure"));
}

#[tokio::test]
async fn allopurinol_is_emitted_once_with_its_label_accession_and_its_ceiling() {
    let (l3, _) = run().await;
    assert_eq!(
        l3.emitted_candidates.len(),
        1,
        "{:#?}",
        l3.withheld_candidates
    );
    let vc = &l3.emitted_candidates[0];
    let compound = vc.candidate.compound();
    assert_eq!(compound.name(), "Allopurinol");
    assert_eq!(compound.label_name(), Some("ALLOPURINOL"));
    assert!(compound.is_approved());
    assert_eq!(
        compound.accession().map(ToString::to_string),
        Some("UNII:63CZ7GJN5I".to_string())
    );
    // The Layer 1c ceiling travels into Slot 4 and sets its tier.
    let safety = vc.candidate.safety();
    assert_eq!(safety.risk, RiskTier::Moderate);
    assert!(safety.direction_check_passed);
    assert!(
        safety
            .flags
            .iter()
            .any(|f| f.message.contains("EMT role in breast cancer")),
        "{:?}",
        safety.flags
    );
    assert!(vc.source_engine.starts_with("Engine S"));
}

#[tokio::test]
async fn a_drug_with_no_us_label_resolves_through_the_eu_register_and_still_fails_slot_four() {
    let (l3, _) = run().await;
    let fixtamol = l3
        .withheld_candidates
        .iter()
        .find(|w| w.compound == "Fixtamol")
        .expect("withheld");
    // The identity is an EU approval: emittable as a compound...
    assert!(matches!(
        fixtamol.compound_ref.status(),
        RegulatoryStatus::ApprovedOutsideUs {
            jurisdiction: NonUsJurisdiction::EuropeanUnion,
            ..
        }
    ));
    assert!(fixtamol.compound_ref.is_emittable());
    // ...but no US label was read, so Slot 4 fails closed, and a rank
    // statistic leaves Slot 2 unfilled.
    assert_eq!(
        fixtamol.slots.safety_direction,
        SlotState::FilledButFailed {
            failure: SlotFailure::DirectionCheckNotPassed
        }
    );
    assert!(fixtamol.slots.compound_to_target.is_unfilled());
}

#[tokio::test]
async fn a_name_neither_register_knows_stays_unresolved() {
    let (l3, _) = run().await;
    let oxy = l3
        .withheld_candidates
        .iter()
        .find(|w| w.compound == "OXYPURINOL")
        .expect("withheld");
    assert!(matches!(
        oxy.compound_ref.status(),
        RegulatoryStatus::Unresolved { .. }
    ));
    assert_eq!(oxy.source_engine, "Engine P (Pathway -> XDH)");
}

/// Every Engine P comparator is audited, not the two the code could name
/// (`D-077`, closing `OQ-31`). This test asserted the opposite until then: it
/// pinned Febuxostat's absence, which was a property of an allowlist and not
/// of the evidence (`D-020`), under a name check invariant 7 bans.
#[tokio::test]
async fn an_engine_p_comparator_the_code_cannot_name_is_still_audited() {
    let (l3, _) = run().await;
    let feb = l3
        .withheld_candidates
        .iter()
        .find(|w| w.compound == "Febuxostat")
        .expect("audited and recorded, whatever its identity resolves to");
    assert_eq!(feb.source_engine, "Engine P (Pathway -> XDH)");
    // Engine P hands the builder a target justification and a safety verdict
    // and never a `MeasuredEffect`, so Slot 2 blocks every comparator: this
    // widening can add withheld records and can never add an emission.
    assert!(feb.slots.compound_to_target.is_unfilled());
    assert!(!l3.emitted_candidates.iter().any(|v| {
        v.candidate
            .compound()
            .name()
            .eq_ignore_ascii_case("febuxostat")
    }));
    // The check ran, so the record says what it found rather than nothing
    // (`D-076`) -- this fixture seeds no label for it, so what it found is a
    // `CheckNotPerformed` flag and a Slot 4 that fails closed (`D-034`).
    assert_ne!(feb.safety, dr_core::WithheldSafety::NotRecorded);
    assert!(feb.safety.flags().iter().any(|f| f.blocks()), "{feb:?}");
}

#[tokio::test]
async fn clozapine_is_withheld_for_the_boxed_warning_and_not_for_the_indication() {
    let (l3, _) = run().await;
    let cloz = l3
        .withheld_candidates
        .iter()
        .find(|w| w.compound == "Clozapine")
        .expect("withheld");
    assert!(cloz.compound_ref.is_approved());
    assert_eq!(
        cloz.slots.safety_direction,
        SlotState::FilledButFailed {
            failure: SlotFailure::DirectionCheckNotPassed
        }
    );
    assert!(
        cloz.rationale.contains("direction check FAILED"),
        "{}",
        cloz.rationale
    );
    assert!(
        cloz.rationale.contains("boxed_warning"),
        "{}",
        cloz.rationale
    );
    assert!(
        !cloz.rationale.contains("clinical setting"),
        "{}",
        cloz.rationale
    );

    let cytarabine = l3
        .withheld_candidates
        .iter()
        .find(|w| w.compound == "Cytarabine")
        .expect("withheld");
    assert!(cytarabine.compound_ref.is_approved());
    assert!(cytarabine.slots.compound_to_target.is_unfilled());
}

#[tokio::test]
async fn an_abstained_case_with_nothing_to_check_makes_no_request() {
    let (_tmp, dir) = scratch_dir("verify-live-abstained");
    let fetcher = Fetcher::new(Cache::new(&dir)).unwrap();
    let case = case();
    let l1 = Layer1Report {
        verdict: Layer1Verdict::Abstained {
            reason: "no usable paralog".into(),
            dropped: vec![],
            would_change_this: vec![],
        },
        ..layer1(&case)
    };
    let l2 = Layer2Report {
        target_reports: vec![],
        pathway_report: None,
        kg_prior_report: None,
        ..layer2()
    };
    let l3 = verify_live(
        &fetcher,
        &case,
        &l1,
        &l2,
        &EmaLookup::NotConfigured,
        &dr_core::transfer::TransferPolicy::NotSet,
        &dr_layer3::exposure::ExposureRoute::Off,
    )
    .await
    .unwrap();
    assert_eq!(fetcher.traffic().total(), 0);
    assert_eq!(l3.layer1_targets, 0);
    assert!(l3.emitted_candidates.is_empty() && l3.withheld_candidates.is_empty());
}

/// `D-087`: with the lookup on, a label is asked about only for a compound
/// with a screen measurement at one stated concentration, the label comes
/// from the cache, and a label with no pharmacokinetics section is its own
/// stated reason. No model is run, because there is nothing to show one.
#[tokio::test]
async fn a_label_with_no_pharmacokinetics_section_is_a_stated_reason_and_asks_no_model() {
    use dr_core::exposure::Exposure;
    let reader = dr_sources::reader::ReaderModel::new(
        dr_sources::reader::Provider::ClaudeCode,
        "claude-test",
    );
    let (l3, traffic) = run_with(&dr_layer3::exposure::ExposureRoute::On {
        reader: &reader,
        tool: None,
    })
    .await;
    assert_eq!(traffic.live_fetches, 0, "{traffic:?}");
    // The allopurinol label is read once more, for its peak.
    assert_eq!(traffic.cache_hits, 13, "{traffic:?}");

    let records = l3.outcomes.records().expect("the run sorted its records");
    let screen = records
        .iter()
        .find(|r| {
            r.compound.name() == "Allopurinol"
                && matches!(&r.outcome.labels.exposure, Exposure::NoPeakRead { .. })
        })
        .expect("allopurinol's screen record says why no peak was read");
    let Exposure::NoPeakRead { reason } = &screen.outcome.labels.exposure else {
        unreachable!()
    };
    assert!(reason.contains("no pharmacokinetics"), "{reason}");
    assert_ne!(
        screen.outcome.list,
        dr_core::outcome::OutcomeList::Reachable
    );
    // Fixtamol's signature states a concentration and no amount, so no label
    // is asked about and its record says nothing was compared.
    assert!(records.iter().any(|r| r.compound.name() == "Fixtamol"
        && !matches!(r.outcome.labels.exposure, Exposure::NoPeakRead { .. })));
    // The emitted and withheld lists do not depend on the lookup.
    let (off, _) = run().await;
    assert_eq!(l3.emitted_candidates, off.emitted_candidates);
    assert_eq!(l3.withheld_candidates.len(), off.withheld_candidates.len());
}

/// A compound the run did not resolve is not asked about: its label could be
/// another product's (`D-078`). And a run with the lookup off asks nothing.
#[tokio::test]
async fn an_unresolved_compound_is_refused_before_any_label_is_fetched() {
    use dr_layer3::exposure::{ExposureRoute, LabelPeaks, gather};
    let (_tmp, dir) = scratch_dir("gather");
    let fetcher = Fetcher::new(Cache::new(&dir)).unwrap();
    let none = std::collections::BTreeMap::new();
    let off = gather(&fetcher, &ExposureRoute::Off, &layer2(), &none)
        .await
        .unwrap();
    assert_eq!(off, LabelPeaks::NotAsked);

    let reader = dr_sources::reader::ReaderModel::new(
        dr_sources::reader::Provider::ClaudeCode,
        "claude-test",
    );
    let on = gather(
        &fetcher,
        &ExposureRoute::On {
            reader: &reader,
            tool: None,
        },
        &layer2(),
        &none,
    )
    .await
    .unwrap();
    let LabelPeaks::Asked(peaks) = on else {
        panic!("the lookup was on")
    };
    // Only the screen row is comparable; the signature has no amount.
    assert_eq!(peaks.len(), 1);
    let reason = peaks["ALLOPURINOL"].peak.as_ref().unwrap_err();
    assert!(reason.contains("not resolved"), "{reason}");
    let traffic = fetcher.traffic();
    assert_eq!(traffic.live_fetches + traffic.cache_hits, 0, "{traffic:?}");
}
