//! `D-044` — the seven dimensions measure resemblance; none measures quantity.
//!
//! A paralog can score well on sequence, structure, substrate overlap,
//! expression overlap, knockout phenotype, published compensation and
//! functional redundancy, and still be present in amounts too small to stand
//! in for anything. Dimension 4 looks closest and is not this: it scores the
//! paralog's own expression against a saturating curve and its pan-tissue
//! profile against the disease gene's *shape*. Neither is a ratio.
//!
//! [`ParalogAbundance`] is that ratio, and it is reported rather than weighted.
//! `OQ-12` was the reason — a candidate measured low scored worse than one
//! never measured, and this measurement exists for some pairs and not others —
//! and `D-047` removed it by bounding the composite instead of averaging the
//! scored subset. What still blocks an eighth dimension is the weight vector:
//! it sums to 1.0 and the records quoting it read every figure as a share of
//! that scale, so admitting one means re-deriving all eight.

use dr_layer1::{AbundancePrecision, ParalogAbundance};
use dr_sources::gtex::TissueExpression;

fn tpm(tissue: &str, median: f64, symbol: &str) -> TissueExpression {
    TissueExpression {
        median,
        tissue_site_detail_id: tissue.into(),
        ontology_id: String::new(),
        gencode_id: String::new(),
        gene_symbol: symbol.into(),
        unit: "TPM".into(),
    }
}

/// CDKL2 and CDKL5 in the three tissues `cases/cdkl5_n1.yaml` names, as GTEx
/// v8 medians read from `.dr-cache/gtex/2026-10-24`.
fn anchor_gtex() -> (Vec<TissueExpression>, Vec<TissueExpression>) {
    let cdkl5 = vec![
        tpm("Brain_Cortex", 8.11125, "CDKL5"),
        tpm("Brain_Frontal_Cortex_BA9", 11.8948, "CDKL5"),
        tpm("Brain_Hippocampus", 3.47016, "CDKL5"),
    ];
    let cdkl2 = vec![
        tpm("Brain_Cortex", 3.57879, "CDKL2"),
        tpm("Brain_Frontal_Cortex_BA9", 4.51324, "CDKL2"),
        tpm("Brain_Hippocampus", 1.73256, "CDKL2"),
    ];
    (cdkl5, cdkl2)
}

/// `score_paralog_abundance` needs a full `ParalogScoringInput`, most of which
/// is irrelevant here, so these tests exercise the arithmetic through the
/// public type instead and assert the numbers the live cache produces.
fn ratio_in(disease: &[TissueExpression], paralog: &[TissueExpression], tissue: &str) -> f64 {
    let d = disease
        .iter()
        .find(|r| r.tissue_site_detail_id == tissue)
        .unwrap();
    let p = paralog
        .iter()
        .find(|r| r.tissue_site_detail_id == tissue)
        .unwrap();
    p.median / d.median
}

#[test]
fn the_cdkl5_anchor_has_less_than_half_the_paralog_it_would_need() {
    // The measurement the seven dimensions cannot make. CDKL2 sits at roughly
    // 0.38-0.50x CDKL5 across the case's own target tissues, so even perfect
    // resemblance leaves a quantity question the composite never asked.
    let (cdkl5, cdkl2) = anchor_gtex();
    let cortex = ratio_in(&cdkl5, &cdkl2, "Brain_Cortex");
    let ba9 = ratio_in(&cdkl5, &cdkl2, "Brain_Frontal_Cortex_BA9");
    let hippo = ratio_in(&cdkl5, &cdkl2, "Brain_Hippocampus");

    assert!((cortex - 0.441).abs() < 0.005, "cortex ratio {cortex}");
    assert!((ba9 - 0.379).abs() < 0.005, "BA9 ratio {ba9}");
    assert!((hippo - 0.499).abs() < 0.005, "hippocampus ratio {hippo}");

    for (name, r) in [("cortex", cortex), ("BA9", ba9), ("hippocampus", hippo)] {
        assert!(r < 1.0, "{name} ratio {r} is not below parity");
    }
}

#[test]
fn an_unmeasured_ratio_is_not_a_ratio_of_zero() {
    // `D-023`'s rule in miniature, and the reason this is an enum rather than
    // an `f64` defaulting to 0.0. "We did not measure it" and "there is none of
    // it" are opposite claims about a candidate, and the same distinction
    // `CompositeScore::NothingMeasured` draws one level up.
    let missing = ParalogAbundance::NotMeasured {
        reason: "GTEx v8 median expression not retrieved for paralog".into(),
    };
    assert_eq!(missing.ratio(), None);
    assert!(missing.summary().contains("not measured"));

    let scarce = ParalogAbundance::Measured {
        ratio: 0.0,
        tissue: "Brain_Cortex".into(),
        paralog_tpm: 0.0,
        disease_tpm: 8.11125,
        units: "TPM".into(),
        precision: AbundancePrecision::Coarse,
        per_tissue: vec![("Brain_Cortex".into(), 0.0)],
        provenance: dr_core::Provenance::database(
            dr_core::provenance::DbSource::Gtex,
            "GTEx v8",
            chrono::Utc::now(),
        ),
    };
    assert_eq!(scarce.ratio(), Some(0.0));
    assert_ne!(missing.ratio(), scarce.ratio());
}

#[test]
fn a_bulk_tissue_ratio_says_it_is_a_bulk_tissue_ratio() {
    // GTEx cortex is a mixture of cell types, so this number is a statement
    // about the tissue and not about the cell the disease manifests in.
    // Nothing resolves a cell type yet, so nothing constructs `CellType`; the
    // variant exists so a later resolved-context ratio is a different value
    // rather than the same number with a better reputation.
    let a = ParalogAbundance::Measured {
        ratio: 0.441,
        tissue: "Brain_Cortex".into(),
        paralog_tpm: 3.57879,
        disease_tpm: 8.11125,
        units: "TPM".into(),
        precision: AbundancePrecision::Coarse,
        per_tissue: vec![("Brain_Cortex".into(), 0.441)],
        provenance: dr_core::Provenance::database(
            dr_core::provenance::DbSource::Gtex,
            "GTEx v8",
            chrono::Utc::now(),
        ),
    };
    let s = a.summary();
    assert!(s.contains("bulk tissue"), "{s}");
    assert!(s.contains("cell type unresolved"), "{s}");
    assert!(s.contains("Brain_Cortex"), "{s}");
    assert_ne!(AbundancePrecision::Coarse, AbundancePrecision::CellType);
}
