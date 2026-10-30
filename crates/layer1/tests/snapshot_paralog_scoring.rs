//! Snapshot of the seven-dimension paralog scorer (`ARCHITECTURE.md` §3.1b).
//!
//! This is the file to watch while Phase 2 lands. Phase 2's success criterion
//! is that *CDKL2 ranks top paralog on computed evidence rather than cited
//! evidence*, and the two dimensions that would make that true —
//! `structural_similarity` (Foldseek) and `functional_redundancy` (CRISPR
//! double-knockout buffering) — are the two currently reported `Unscored`.
//! When a producer for either one lands, the diff here shows precisely what it
//! moved and by how much, for both an anchor-shaped paralog and a bare one.
//!
//! Every provenance in these fixtures carries a **fixed** date. `Utc::now()`
//! would re-write the snapshot on every run and train reviewers to accept
//! diffs without reading them, which defeats the purpose.
//!
//! **These snapshots are not results and must not be cited as any.** Only the
//! Ensembl Compara alignment percentages and `PMID:38326557` are real, carried
//! over from the live run of 2026-10-22. The GTEx TPMs, the mouse phenotype
//! classes, and the Foldseek and CRISPR values are invented to exercise the
//! scorer's arithmetic — chosen specifically so no dimension lands on a
//! degenerate 1.00, because a fixture that computes nothing tests nothing. The
//! live figures for this pair differ (`cargo run -p dr-cli -- layer1 run
//! cases/cdkl5_n1.yaml`): expression overlap 0.59 at cosine 0.83, knockout
//! phenotype overlap 0.12.

use chrono::{DateTime, TimeZone, Utc};
use dr_core::ids::Pmid;
use dr_core::provenance::{DbSource, Provenance};
use dr_layer1::paralog::{
    ParalogScoringInput, RedundancyEvidence, StructuralEvidence, score_paralog,
};
use dr_sources::ensembl::{HomologyMember, ParalogHomology};
use dr_sources::gtex::TissueExpression;
use dr_sources::hgnc::HgncDoc;
use dr_sources::opentargets::{MousePhenotype, PhenotypeClass, TargetProfile};
use dr_sources::pubtator::SearchHit;

fn fixed_date() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 22, 0, 0, 0).unwrap()
}

fn prov(accession: &str) -> Provenance {
    Provenance::database(DbSource::Ensembl, accession, fixed_date())
}

/// CDKL5 -> CDKL2, with the real Ensembl Compara alignment percentages from the
/// live run on 2026-10-22. Low identity in one direction and much higher in the
/// other is characteristic of a short kinase domain aligning into a longer
/// protein, and it is why dimension 1 is directional.
fn cdkl5_to_cdkl2_homology() -> ParalogHomology {
    ParalogHomology {
        homology_type: "within_species_paralog".into(),
        taxonomy_level: "Vertebrata".into(),
        source: HomologyMember {
            id: "ENSG00000008086".into(),
            protein_id: "ENSP00000379108".into(),
            species: "homo_sapiens".into(),
            taxon_id: 9606,
            perc_id: 20.3,
            perc_pos: 32.1,
        },
        target: HomologyMember {
            id: "ENSG00000138769".into(),
            protein_id: "ENSP00000296440".into(),
            species: "homo_sapiens".into(),
            taxon_id: 9606,
            perc_id: 34.2,
            perc_pos: 54.0,
        },
    }
}

fn hgnc(symbol: &str, ensembl: &str, entrez: &str) -> HgncDoc {
    HgncDoc {
        hgnc_id: format!("HGNC:{symbol}"),
        symbol: symbol.into(),
        name: String::new(),
        prev_symbol: vec![],
        alias_symbol: vec![],
        ensembl_gene_id: Some(ensembl.into()),
        entrez_id: Some(entrez.into()),
        uniprot_ids: vec![],
        location: Some("Xp22.13".into()),
        enzyme_id: vec![],
        // Same HGNC family for both genes: this is what dimension 3 falls back
        // to when no EC number and no substrate citation is available.
        gene_group: vec!["Cyclin dependent kinase like family".into()],
        gene_group_id: vec![CDKL_GENE_GROUP_ID],
    }
}

/// HGNC gene-group id for the cyclin-dependent-kinase-like family.
const CDKL_GENE_GROUP_ID: u32 = 486;

/// Several tissues with differing profiles, so the pan-tissue cosine is an
/// actual computation. A single-tissue fixture yields cosine 1.00 by
/// construction, which exercises none of the arithmetic and reads like a
/// finding.
fn expression(symbol: &str, gencode: &str, medians: [f64; 4]) -> Vec<TissueExpression> {
    const TISSUES: [(&str, &str); 4] = [
        ("Brain_Frontal_Cortex_BA9", "UBERON:0009834"),
        ("Brain_Cortex", "UBERON:0001851"),
        ("Muscle_Skeletal", "UBERON:0001134"),
        ("Liver", "UBERON:0002107"),
    ];
    TISSUES
        .iter()
        .zip(medians)
        .map(|((tissue, ontology), median)| TissueExpression {
            median,
            tissue_site_detail_id: (*tissue).into(),
            ontology_id: (*ontology).into(),
            gencode_id: gencode.into(),
            gene_symbol: symbol.into(),
            unit: "TPM".into(),
        })
        .collect()
}

fn phenotype(id: &str, label: &str, class_id: &str, class_label: &str) -> MousePhenotype {
    MousePhenotype {
        model_phenotype_id: id.into(),
        model_phenotype_label: label.into(),
        model_phenotype_classes: vec![PhenotypeClass {
            id: class_id.into(),
            label: class_label.into(),
        }],
    }
}

/// Partially overlapping phenotype classes, so the Jaccard is a real fraction
/// rather than 1.00 from two identical singletons.
fn neuro_profile(id: &str, symbol: &str, phenotypes: Vec<MousePhenotype>) -> TargetProfile {
    TargetProfile {
        id: id.into(),
        approved_symbol: symbol.into(),
        safety_liabilities: vec![],
        hallmarks: None,
        mouse_phenotypes: phenotypes,
    }
}

/// Shared by both genes.
fn neuro_class() -> MousePhenotype {
    phenotype(
        "MP:0002064",
        "seizures",
        "MP:0005386",
        "behavior/neurological phenotype",
    )
}

/// Disease gene only.
fn growth_class() -> MousePhenotype {
    phenotype(
        "MP:0001265",
        "decreased body size",
        "MP:0005378",
        "growth/size/body region phenotype",
    )
}

/// Paralog only.
fn homeostasis_class() -> MousePhenotype {
    phenotype(
        "MP:0005564",
        "increased blood chemistry",
        "MP:0005376",
        "homeostasis/metabolism phenotype",
    )
}

fn silvestre_hit() -> SearchHit {
    SearchHit {
        pmid: Pmid::new(38326557).unwrap(),
        title: "Cell type-specific expression, regulation and compensation of CDKL5 activity in mouse brain.".into(),
        journal: "Mol Psychiatry".into(),
        authors: vec![],
        date: None,
        doi: None,
        pmcid: None,
        text_hl: "CDKL2 phosphorylates CDKL5 substrates in the brain.".into(),
    }
}

/// What Layer 1 can compute for CDKL5 -> CDKL2 **today**: five of seven
/// dimensions, with Foldseek and the CRISPR screen absent.
#[test]
fn cdkl2_as_scored_today_with_two_dimensions_missing() {
    let hom = cdkl5_to_cdkl2_homology();
    let p = prov("ENSG00000008086");
    let d_hgnc = hgnc("CDKL5", "ENSG00000008086", "6792");
    let p_hgnc = hgnc("CDKL2", "ENSG00000138769", "8999");
    let d_gtex = expression("CDKL5", "ENSG00000008086.18", [3.82, 3.10, 0.41, 0.22]);
    let p_gtex = expression("CDKL2", "ENSG00000138769.10", [4.51, 3.90, 1.84, 2.60]);
    let d_ot = neuro_profile(
        "ENSG00000008086",
        "CDKL5",
        vec![neuro_class(), growth_class()],
    );
    let p_ot = neuro_profile(
        "ENSG00000138769",
        "CDKL2",
        vec![neuro_class(), homeostasis_class()],
    );
    let hits = [silvestre_hit()];

    let dims = score_paralog(&ParalogScoringInput {
        homology: (&hom, &p),
        disease_hgnc: Some(&d_hgnc),
        paralog_hgnc: Some((&p_hgnc, &p)),
        target_tissues: &["Brain_Frontal_Cortex_BA9".to_string()],
        disease_gtex: &d_gtex,
        paralog_gtex: Some((&p_gtex, &p)),
        disease_ot: Some(&d_ot),
        paralog_ot: Some((&p_ot, &p)),
        co_citations: Some((&hits, &p)),
        structure: StructuralEvidence::NotRun,
        redundancy: RedundancyEvidence::NotLoaded,
    });

    assert_eq!(
        dims.scored_count(),
        5,
        "two dimensions are expected missing"
    );
    insta::assert_yaml_snapshot!(dims);
}

/// The same pair with both missing producers supplied. This is the shape Phase 2
/// is aiming at; the snapshot records what a 7/7 score looks like so the real
/// producers can be compared against it rather than against nothing.
#[test]
fn cdkl2_with_foldseek_and_crispr_supplied() {
    let hom = cdkl5_to_cdkl2_homology();
    let p = prov("ENSG00000008086");
    let d_hgnc = hgnc("CDKL5", "ENSG00000008086", "6792");
    let p_hgnc = hgnc("CDKL2", "ENSG00000138769", "8999");
    let d_gtex = expression("CDKL5", "ENSG00000008086.18", [3.82, 3.10, 0.41, 0.22]);
    let p_gtex = expression("CDKL2", "ENSG00000138769.10", [4.51, 3.90, 1.84, 2.60]);
    let d_ot = neuro_profile(
        "ENSG00000008086",
        "CDKL5",
        vec![neuro_class(), growth_class()],
    );
    let p_ot = neuro_profile(
        "ENSG00000138769",
        "CDKL2",
        vec![neuro_class(), homeostasis_class()],
    );
    let hits = [silvestre_hit()];

    let dims = score_paralog(&ParalogScoringInput {
        homology: (&hom, &p),
        disease_hgnc: Some(&d_hgnc),
        paralog_hgnc: Some((&p_hgnc, &p)),
        target_tissues: &["Brain_Frontal_Cortex_BA9".to_string()],
        disease_gtex: &d_gtex,
        paralog_gtex: Some((&p_gtex, &p)),
        disease_ot: Some(&d_ot),
        paralog_ot: Some((&p_ot, &p)),
        co_citations: Some((&hits, &p)),
        // Plainly synthetic. NOT measurements, and must not be cited as any:
        // the point is the scorer's arithmetic.
        structure: StructuralEvidence::Measured {
            tm_score: 0.72,
            summary: "fixture TM-score, not a measurement".into(),
            provenance: prov("fixture-not-a-measurement"),
        },
        redundancy: RedundancyEvidence::Measured {
            score: 0.40,
            summary: "fixture buffering score, not a measurement".into(),
            provenance: prov("fixture-not-a-measurement"),
        },
    });

    assert_eq!(dims.scored_count(), 7);
    insta::assert_yaml_snapshot!(dims);
}

/// The state the CDKL5 anchor is actually in after `D-022`: a redundancy
/// library **was** consulted and does not contain this pair. Dimension 7 is
/// `Unscored` either way, but the reason must say which, because "go and find
/// the dataset" and "nobody has run this experiment" are different next steps.
#[test]
fn cdkl2_when_the_screen_was_consulted_and_does_not_cover_the_pair() {
    let hom = cdkl5_to_cdkl2_homology();
    let p = prov("ENSG00000008086");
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
        redundancy: RedundancyEvidence::PairNotCovered {
            dataset: "Dede 2020 enCas12a double-knockout screen".into(),
            pairs: 403,
        },
    });
    assert!(!dims.functional_redundancy.is_scored());
    insta::assert_yaml_snapshot!(dims.functional_redundancy);
}

/// A paralog with nothing but a homology record. Pins the behaviour that makes
/// the composite honest: unscored dimensions leave the denominator rather than
/// scoring zero, so a bare candidate is not silently punished into the floor —
/// and `scored_count` is what tells a reader how much was actually measured.
#[test]
fn a_bare_homology_record_scores_one_dimension_and_says_so() {
    let hom = cdkl5_to_cdkl2_homology();
    let p = prov("ENSG00000008086");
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
    insta::assert_yaml_snapshot!(dims);
}

/// `D-024`: a null from a cancer-cell proliferation screen may raise dimension
/// 7 but must not lower it for a neuronal or muscular target.
///
/// CDKL5/CDKL2 scores +0.92 in A549 — the opposite of buffering — and Tahoe
/// confirms A549 expresses both genes (CDKL5 baseMean 427, CDKL2 19.7), so the
/// expression gate does not catch it. What makes it uninformative is the
/// readout: A549's growth does not depend on CDKL5 phosphorylating neuronal
/// substrates, so its fitness is silent on whether CDKL2 can cover that.
#[test]
fn a_null_from_a_fitness_screen_does_not_count_against_a_brain_target() {
    use dr_core::provenance::DbSource;

    let hom = cdkl5_to_cdkl2_homology();
    let p = prov("ENSG00000008086");
    let null_reading = RedundancyEvidence::NotInformative {
        reason: "screened in 20 informative context(s), no interaction detected — but this \
                 is a proliferation screen in cancer lines and the target tissue is \
                 Brain_Cortex, where the relevant function is not cell fitness."
            .into(),
    };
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
        redundancy: null_reading,
    });
    assert!(
        !dims.functional_redundancy.is_scored(),
        "a fitness null must not score against a brain target"
    );

    // The same screen finding a real hit still scores: the asymmetry is
    // one-directional, not a blanket dismissal of the dataset.
    let hit = score_paralog(&ParalogScoringInput {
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
        redundancy: RedundancyEvidence::Measured {
            score: 0.95,
            summary: "synthetic lethal in 3/3 informative context(s)".into(),
            provenance: Provenance::database(
                DbSource::Other("bioRxiv".into()),
                "fixture",
                fixed_date(),
            ),
        },
    });
    assert!(
        hit.functional_redundancy.is_scored(),
        "a positive hit from the same screen must still count"
    );
}
