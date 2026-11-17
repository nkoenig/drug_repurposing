//! `D-047` over the CDKL5 anchor's own numbers.
//!
//! The dimension scores below are the reading `dr --structures ... --redundancy
//! ... layer1 run cases/cdkl5_n1.yaml` produced on **2026-11-05**, copied
//! verbatim. They are a fixture, not a live call: this file pins the arithmetic
//! over a recorded reading, the way `bench/extract/effect_size_gold.yaml` pins
//! extraction over hand-read articles. Retrieval drifts (`D-032`), so a later
//! run producing different scores is not a failure of this test — but a
//! different *conclusion* from the same scores would be.
//!
//! The conclusion: CDKL2's first place is decided against 24 of its 25 rivals
//! and contested by exactly one, CDKL1. `D-030` reported CDKL1 beating CDKL2
//! on a computed-evidence ablation and read that as the Phase 2 criterion
//! being unmet. On the interval it is not unmet, it is **not decidable by this
//! instrument** — and this file names the two measurements that would decide
//! it.

use dr_core::{Confidence, Provenance};
use dr_layer1::{DimensionStatus, ParalogDimensions, RankDecision};
use dr_rank::WeightVector;

fn build(dims: [Option<f64>; 7]) -> ParalogDimensions {
    let s = |i: usize| match dims[i] {
        Some(v) => DimensionStatus::Scored {
            score: Confidence::new(v).unwrap(),
            summary: "2026-11-05 reading".into(),
            provenance: Provenance::Inferred {
                from: vec![],
                reasoning: "fixture".into(),
            },
        },
        None => DimensionStatus::Unscored {
            reason: "2026-11-05 reading: unscored".into(),
        },
    };
    ParalogDimensions {
        sequence_similarity: s(0),
        structural_similarity: s(1),
        substrate_overlap: s(2),
        expression_overlap: s(3),
        knockout_phenotype_overlap: s(4),
        published_compensation: s(5),
        functional_redundancy: s(6),
    }
}

/// `knockout_phenotype_overlap` measured at 0.125; `functional_redundancy`
/// unscored because the AbbVie screen's readout is proliferation (`D-024`).
const CDKL2: [Option<f64>; 7] = [
    Some(0.492105),
    Some(0.9594),
    Some(0.9),
    Some(0.5925728845582268),
    Some(0.125),
    Some(0.8500000000000001),
    None,
];

/// `knockout_phenotype_overlap` unscored — no mouse knockout phenotype classes
/// in Open Targets. This is the one dimension where its coverage differs from
/// CDKL2's, and the whole of `OQ-12`'s instance.
const CDKL1: [Option<f64>; 7] = [
    Some(0.5785710000000001),
    Some(0.9798),
    Some(0.5),
    Some(0.45365172348576477),
    None,
    Some(0.7000000000000001),
    None,
];

const CDK5: [Option<f64>; 7] = [
    Some(0.380137),
    Some(0.9127),
    Some(0.1),
    Some(0.9877076731018624),
    Some(0.5714285714285714),
    Some(0.0),
    None,
];

#[test]
fn the_lead_over_cdkl1_is_not_a_finding_and_the_lead_over_cdk5_is() {
    let cdkl2 = build(CDKL2).composite_under(&WeightVector::designed());
    let cdkl1 = build(CDKL1).composite_under(&WeightVector::designed());
    let cdk5 = build(CDK5).composite_under(&WeightVector::designed());

    // The figure every report in this repo has quoted.
    assert!((cdkl2.point_estimate().unwrap() - 0.6532).abs() < 1e-4);
    assert!((cdkl1.point_estimate().unwrap() - 0.6055).abs() < 1e-4);

    // CDKL2 is missing one dimension (weight 0.10), CDKL1 two (0.20), so
    // CDKL1's interval is twice as wide and reaches over CDKL2's floor.
    assert!((cdkl2.floor() - 0.5879).abs() < 1e-4);
    assert!((cdkl2.ceiling() - 0.6879).abs() < 1e-4);
    assert!((cdkl1.floor() - 0.4844).abs() < 1e-4);
    assert!((cdkl1.ceiling() - 0.6844).abs() < 1e-4);
    assert!((cdkl2.unknown_weight() - 0.10).abs() < 1e-9);
    assert!((cdkl1.unknown_weight() - 0.20).abs() < 1e-9);

    // So the 0.048 gap in point estimates is not an ordering.
    assert!(matches!(
        cdkl2.outranks(&cdkl1),
        RankDecision::Undecided { .. }
    ));

    // CDK5's ceiling is 0.537, below CDKL2's floor of 0.588: that order holds
    // whatever dimension 7 turns out to be, for either gene.
    assert!(matches!(
        cdkl2.outranks(&cdk5),
        RankDecision::Decided { margin } if margin > 0.05
    ));
}

#[test]
fn settling_the_contested_pair_takes_two_measurements_and_not_one() {
    // The actionable half. Scoring CDKL1's knockout phenotype overlap is the
    // obvious next measurement, since it is the only dimension whose coverage
    // differs between the two. It is not enough on its own: the value has to
    // come back at or below 0.034 for CDKL2's floor to clear CDKL1's ceiling,
    // and 0.034 is far below every score in either candidate's vector — the
    // lowest is CDKL2's own 0.125 on that very dimension.
    let cdkl2 = build(CDKL2).composite_under(&WeightVector::designed());
    let decided_at = |v: f64| {
        let mut with = CDKL1;
        with[4] = Some(v);
        cdkl2
            .outranks(&build(with).composite_under(&WeightVector::designed()))
            .is_decided()
    };
    assert!(
        decided_at(0.0),
        "a floor measurement must leave CDKL2 ahead"
    );
    let highest_still_decided = (0..=1000)
        .map(|i| i as f64 / 1000.0)
        .rfind(|&v| decided_at(v))
        .unwrap();
    assert!(
        (highest_still_decided - 0.034).abs() < 1e-9,
        "the bound moved to {highest_still_decided}"
    );
    assert!(
        !decided_at(0.125),
        "at the value CDKL2 itself scored, the pair is still contested"
    );

    // What settles it either way is dimension 7 on both genes — `OQ-9`'s
    // assay — because that is the dimension both are missing. With it scored
    // on both, every interval is a point and the order is whatever the
    // arithmetic says.
    for (a, b) in [(0.0, 0.0), (1.0, 1.0), (0.0, 1.0), (1.0, 0.0)] {
        let mut x = CDKL2;
        let mut y = CDKL1;
        x[6] = Some(a);
        y[4] = Some(0.125); // give CDKL1 the same value CDKL2 measured
        y[6] = Some(b);
        let (xc, yc) = (
            build(x).composite_under(&WeightVector::designed()),
            build(y).composite_under(&WeightVector::designed()),
        );
        assert_eq!(xc.unknown_weight(), 0.0);
        assert_eq!(yc.unknown_weight(), 0.0);
        assert!(
            xc.outranks(&yc).is_decided() || yc.outranks(&xc).is_decided(),
            "two fully scored candidates must be ordered: {a} vs {b}"
        );
    }
}
