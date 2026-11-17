//! `OQ-12`, resolved by `D-047`.
//!
//! The seven-dimension composite was a weighted mean over whichever dimensions
//! happened to be scored. Two candidates measured on different subsets produced
//! means over different denominators, so the numbers were not comparable — and
//! worse than incomparable, they were biased: scoring a dimension and getting a
//! low value lowered the mean, while never scoring it left the mean at the
//! average of the rest. The candidate investigated hardest lost to the one
//! nobody looked at, and `D-030` measured that happening to the CDKL5 anchor.
//!
//! `CompositeScore` is the interval over all seven dimensions instead, bounded
//! by what the unscored ones could be. These tests pin the two properties that
//! make it a comparison: measuring a dimension can only **narrow** the
//! interval, whatever value comes back, and an order between two candidates is
//! `Decided` only when no values the unscored dimensions could take would
//! reverse it.

use dr_core::ids::EvidenceId;
use dr_core::{
    Accession, ClaimType, Confidence, Direction, Evidence, GeneClass, GeneRef, Provenance, RiskTier,
};
use dr_layer1::{
    CeilingAssessment, CompositeScore, DimensionStatus, Layer1Verdict, ParalogAbundance,
    ParalogDimensions, RankDecision, TargetCandidate, TargetRole, TopRank,
};
use dr_rank::WeightVector;

/// The weight vector from `ARCHITECTURE.md` §3.1b, in `as_array` order.
const WEIGHTS: [f64; 7] = [0.20, 0.10, 0.15, 0.20, 0.10, 0.15, 0.10];

fn scored(v: f64) -> DimensionStatus {
    DimensionStatus::Scored {
        score: Confidence::new(v).unwrap(),
        summary: "fixture".into(),
        provenance: Provenance::Inferred {
            from: vec![],
            reasoning: "fixture".into(),
        },
    }
}

fn unscored() -> DimensionStatus {
    DimensionStatus::Unscored {
        reason: "fixture: not measured".into(),
    }
}

/// `dims[i]` in `ParalogDimensions::as_array` order.
fn build(dims: [Option<f64>; 7]) -> ParalogDimensions {
    let s = |i: usize| dims[i].map(scored).unwrap_or_else(unscored);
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

#[test]
fn measuring_a_dimension_can_only_narrow_the_interval_whatever_the_value_turns_out_to_be() {
    // The theorem that resolves `OQ-12`. For every dimension and every value it
    // could take, scoring it moves the floor up (or leaves it) and the ceiling
    // down (or leaves it). An investigated candidate therefore cannot be
    // punished for having been investigated: there is no value of a new
    // measurement that widens its interval or lowers its floor.
    let base = [Some(0.6), None, Some(0.5), Some(0.4), None, Some(0.7), None];
    let before = build(base).composite_under(&WeightVector::designed());

    for slot in [1usize, 4, 6] {
        for step in 0..=20 {
            let v = step as f64 / 20.0;
            let mut after_dims = base;
            after_dims[slot] = Some(v);
            let after = build(after_dims).composite_under(&WeightVector::designed());

            assert!(
                after.floor() >= before.floor() - 1e-12,
                "scoring dimension {slot} at {v} lowered the floor: {} -> {}",
                before.floor(),
                after.floor()
            );
            assert!(
                after.ceiling() <= before.ceiling() + 1e-12,
                "scoring dimension {slot} at {v} raised the ceiling: {} -> {}",
                before.ceiling(),
                after.ceiling()
            );
            assert!(
                after.unknown_weight() < before.unknown_weight(),
                "scoring dimension {slot} at {v} did not narrow the interval"
            );
            // And the width shrinks by exactly that dimension's weight.
            assert!(
                (before.unknown_weight() - after.unknown_weight() - WEIGHTS[slot]).abs() < 1e-12,
                "dimension {slot} is weight {}, interval narrowed by {}",
                WEIGHTS[slot],
                before.unknown_weight() - after.unknown_weight()
            );
        }
    }
}

#[test]
fn the_point_estimate_still_punishes_the_investigated_candidate_which_is_why_it_is_not_the_ranking()
{
    // `OQ-12`'s instance, reduced: two candidates alike on five dimensions,
    // differing only in that the first had a sixth measured and it came back
    // low. The point estimate puts the *unmeasured* candidate first by 0.083.
    let investigated = build([
        Some(0.6),
        Some(0.9),
        Some(0.5),
        Some(0.4),
        Some(0.1), // measured, and low
        Some(0.7),
        None,
    ]);
    let unexamined = build([
        Some(0.6),
        Some(0.9),
        Some(0.5),
        Some(0.4),
        None, // nobody looked
        Some(0.7),
        None,
    ]);

    let a = investigated.composite_under(&WeightVector::designed());
    let b = unexamined.composite_under(&WeightVector::designed());

    let pa = a.point_estimate().unwrap();
    let pb = b.point_estimate().unwrap();
    assert!(
        pb > pa,
        "the point estimate should rank the unexamined candidate first — that is the defect, \
         and if this assertion fails the fixture no longer demonstrates it"
    );
    // 0.47 over 80% of the weight beats 0.48 over 90% of it.
    assert!((pa - 0.5333).abs() < 1e-4, "{pa}");
    assert!((pb - 0.5875).abs() < 1e-4, "{pb}");

    // The interval does not. The investigated candidate's floor is *higher*,
    // because a low measurement is still 0.1 of something rather than possibly
    // 0.0, and the two intervals overlap, so neither order is a finding.
    assert!(a.floor() > b.floor());
    assert_eq!(a.outranks(&b), b.outranks(&a));
    assert!(matches!(
        a.outranks(&b),
        RankDecision::Undecided { overlap } if overlap > 0.0
    ));
}

#[test]
fn an_order_is_decided_only_when_no_unscored_dimension_could_reverse_it() {
    let strong = build([
        Some(0.9),
        Some(0.9),
        Some(0.9),
        Some(0.9),
        Some(0.9),
        Some(0.9),
        None,
    ]);
    let weak = build([
        Some(0.1),
        Some(0.1),
        Some(0.1),
        Some(0.1),
        Some(0.1),
        Some(0.1),
        None,
    ]);
    let s = strong.composite_under(&WeightVector::designed());
    let w = weak.composite_under(&WeightVector::designed());

    // 0.9 over 90% of the weight floors at 0.81; 0.1 over the same ceilings at
    // 0.19. Disjoint, so the order holds however dimension 7 turns out.
    assert!(matches!(
        s.outranks(&w),
        RankDecision::Decided { margin } if (margin - 0.62).abs() < 1e-9
    ));
    assert!(s.outranks(&w).is_decided());
    assert!(matches!(w.outranks(&s), RankDecision::Undecided { .. }));

    // A candidate with one dimension of seven scored, even at 1.0, cannot be
    // ordered against a well-measured one in *either* direction: 20% of the
    // weight leaves an interval 0.80 wide, which swallows the other's.
    let thin = build([Some(1.0), None, None, None, None, None, None])
        .composite_under(&WeightVector::designed());
    assert!((thin.unknown_weight() - 0.80).abs() < 1e-9);
    assert!(matches!(thin.outranks(&s), RankDecision::Undecided { .. }));
    assert!(matches!(s.outranks(&thin), RankDecision::Undecided { .. }));

    // It is decided against the weak one, and the margin says how narrowly:
    // a floor of 0.20 over a ceiling of 0.19. Being barely decided is still a
    // finding, and the margin is what tells a reader how barely.
    assert!(matches!(
        thin.outranks(&w),
        RankDecision::Decided { margin } if (margin - 0.01).abs() < 1e-9
    ));
}

#[test]
fn a_tie_is_undecided_rather_than_decided_both_ways() {
    // Two identical fully-scored candidates. `Decided` in both directions would
    // be a contradiction a report could print, so the strict comparison makes
    // an exact tie `Undecided` with zero overlap.
    let all = [Some(0.5); 7];
    let a = build(all).composite_under(&WeightVector::designed());
    let b = build(all).composite_under(&WeightVector::designed());
    assert!(matches!(
        a.outranks(&b),
        RankDecision::Undecided { overlap } if overlap == 0.0
    ));
    assert!(matches!(b.outranks(&a), RankDecision::Undecided { .. }));
}

#[test]
fn a_fully_scored_composite_is_a_point_and_an_unscored_one_is_not_a_zero() {
    let full = build([Some(0.4); 7]).composite_under(&WeightVector::designed());
    assert_eq!(full.unknown_weight(), 0.0);
    assert_eq!(full.floor(), full.ceiling());
    assert!((full.point_estimate().unwrap() - 0.4).abs() < 1e-12);

    // `D-023` one layer up: the arithmetic this replaced returned 0.0 here,
    // which reads as a paralog measured at the floor on all seven dimensions.
    let nothing = build([None; 7]).composite_under(&WeightVector::designed());
    assert_eq!(nothing, CompositeScore::NothingMeasured);
    assert_eq!(nothing.point_estimate(), None);
    assert_eq!(nothing.floor(), 0.0);
    assert_eq!(nothing.ceiling(), 1.0);
}

#[test]
fn a_route_prior_is_never_decided_against_a_paralog_because_it_is_not_the_same_quantity() {
    // Layer 1's residual-allele route carries a hard-coded 0.75 or 0.55 in the
    // same `composite_score` field and the same sorted list as a dimension
    // mean. It is not a mean of anything, so the instrument must not claim an
    // order either way.
    let route = CompositeScore::NotApplicable;
    let paralog = build([Some(0.95); 7]).composite_under(&WeightVector::designed());
    assert_eq!(route.point_estimate(), None);
    assert!(matches!(
        route.outranks(&paralog),
        RankDecision::Undecided { .. }
    ));
    assert!(matches!(
        paralog.outranks(&route),
        RankDecision::Undecided { .. }
    ));
    // And it is a distinct state from `NothingMeasured`: "the dimensions do not
    // describe this" and "the dimensions describe it and scored none of it"
    // tell a reader to do different things.
    assert_ne!(route, CompositeScore::NothingMeasured);
}

#[test]
fn a_fixture_cannot_state_an_interval_the_arithmetic_could_not_produce() {
    assert!(CompositeScore::measured(0.615, 0.80).is_some());
    assert!(CompositeScore::measured(0.0, 1.0).is_some());

    assert!(CompositeScore::measured(1.1, 0.8).is_none(), "score > 1");
    assert!(CompositeScore::measured(-0.1, 0.8).is_none(), "score < 0");
    assert!(
        CompositeScore::measured(0.5, 0.0).is_none(),
        "no weight scored is NothingMeasured, not a Measured with a zero denominator"
    );
    assert!(CompositeScore::measured(0.5, 1.2).is_none(), "weight > 1");
    assert!(CompositeScore::measured(f64::NAN, 0.5).is_none());
    assert!(CompositeScore::measured(0.5, f64::INFINITY).is_none());

    // And what it builds agrees with the point estimate it was handed.
    let c = CompositeScore::measured(0.615, 0.80).unwrap();
    assert!((c.point_estimate().unwrap() - 0.615).abs() < 1e-12);
    assert!((c.floor() - 0.492).abs() < 1e-12);
    assert!((c.ceiling() - 0.692).abs() < 1e-12);
}

#[test]
fn the_weight_vector_sums_to_one_so_a_bound_is_a_share_of_the_whole() {
    // Both bounds divide by the whole vector. If the weights stopped summing to
    // 1.0 the arithmetic would still be internally consistent, but this test's
    // sibling fixtures — and every figure in `D-047` — are written as
    // percentages of the scale, so a change here needs that record revisited.
    assert!((WEIGHTS.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    let one_each = build([Some(1.0); 7]).composite_under(&WeightVector::designed());
    assert!((one_each.point_estimate().unwrap() - 1.0).abs() < 1e-12);
    assert!((one_each.floor() - 1.0).abs() < 1e-12);
}

/// A candidate carrying nothing but a composite and a symbol. Every other field
/// is inert: `top_rank` reads the composite and the symbol and nothing else.
fn candidate(symbol: &str, ncbi: u32, composite: CompositeScore) -> TargetCandidate {
    let gene = GeneRef::new(Accession::ncbi_gene(ncbi).unwrap(), symbol);
    TargetCandidate {
        target: gene,
        role: TargetRole::CompensatingParalog,
        direction: Direction::Up,
        composite_score: composite.point_estimate().unwrap_or(0.0),
        composite,
        scored_dimensions: 0,
        rationale: "fixture".into(),
        slot1_evidence: Evidence {
            id: EvidenceId::new(format!("ev-{symbol}")).unwrap(),
            claim: ClaimType::ParalogOf,
            subject: symbol.into(),
            object: "CDKL5".into(),
            provenance: Provenance::Inferred {
                from: vec![],
                reasoning: "fixture".into(),
            },
            confidence: Confidence::new(0.5).unwrap(),
            statement: "fixture".into(),
        },
        ceiling: CeilingAssessment {
            risk_tier: RiskTier::Low,
            flags: vec![],
        },
        dimensions: None,
        abundance: ParalogAbundance::NotMeasured {
            reason: "fixture".into(),
        },
        class: GeneClass::Unclassified,
        class_source: None,
    }
}

#[test]
fn the_top_of_the_list_reports_whether_it_is_a_finding_and_what_contests_it() {
    // Leader's floor 0.50; one rival reaches over it, two do not.
    let verdict = Layer1Verdict::Targets {
        candidates: vec![
            candidate("A", 1, CompositeScore::measured(0.625, 0.80).unwrap()),
            candidate("B", 2, CompositeScore::measured(0.600, 0.50).unwrap()),
            candidate("C", 3, CompositeScore::measured(0.400, 0.90).unwrap()),
            candidate("D", 4, CompositeScore::measured(0.300, 1.00).unwrap()),
        ],
        dropped: vec![],
    };
    // A: [0.500, 0.700]  B: [0.300, 0.800]  C: [0.360, 0.460]  D: [0.300, 0.300]
    match verdict.top_rank() {
        TopRank::Contested {
            symbol,
            contested_by,
            decided_against,
        } => {
            assert_eq!(symbol, "A");
            assert_eq!(contested_by, vec!["B".to_string()]);
            assert_eq!(decided_against, 2);
        }
        other => panic!("expected Contested, got {other:?}"),
    }

    // Drop the one rival whose interval reaches, and the lead becomes a
    // finding — with the margin against the *tightest* rival, C's 0.460
    // ceiling, not against the weakest.
    let verdict = Layer1Verdict::Targets {
        candidates: vec![
            candidate("A", 1, CompositeScore::measured(0.625, 0.80).unwrap()),
            candidate("C", 3, CompositeScore::measured(0.400, 0.90).unwrap()),
            candidate("D", 4, CompositeScore::measured(0.300, 1.00).unwrap()),
        ],
        dropped: vec![],
    };
    match verdict.top_rank() {
        TopRank::Decided { symbol, margin } => {
            assert_eq!(symbol, "A");
            assert!((margin - 0.04).abs() < 1e-9, "margin {margin}");
        }
        other => panic!("expected Decided, got {other:?}"),
    }
}

#[test]
fn a_sole_candidate_is_decided_with_no_margin_and_an_abstention_has_no_top() {
    // ADSS1's shape: Ensembl returns exactly one human paralog, so ADSS2 is
    // first in a field of one. That is decided — nothing contests it — and the
    // margin is 0.0 because there is no rival ceiling to clear. `D-030` makes
    // the same point about the Phase 2 criterion: a rank in a field of one is
    // not a ranking.
    let verdict = Layer1Verdict::Targets {
        candidates: vec![candidate(
            "ADSS2",
            159,
            CompositeScore::measured(0.802, 0.90).unwrap(),
        )],
        dropped: vec![],
    };
    assert_eq!(
        verdict.top_rank(),
        TopRank::Decided {
            symbol: "ADSS2".into(),
            margin: 0.0
        }
    );

    let abstained = Layer1Verdict::Abstained {
        reason: "fixture".into(),
        dropped: vec![],
        would_change_this: vec![],
    };
    assert_eq!(abstained.top_rank(), TopRank::NoCandidates);
}

#[test]
fn a_route_prior_at_the_top_of_the_list_contests_everything_below_it() {
    // The residual-allele route's hard-coded 0.75 sorts above every paralog
    // composite, and it is not a mean of the seven dimensions. The verdict must
    // not report that as a decided first place.
    let verdict = Layer1Verdict::Targets {
        candidates: vec![
            candidate("CDKL5", 6792, CompositeScore::NotApplicable),
            candidate(
                "CDKL2",
                8999,
                CompositeScore::measured(0.653, 0.90).unwrap(),
            ),
        ],
        dropped: vec![],
    };
    match verdict.top_rank() {
        TopRank::Contested {
            symbol,
            contested_by,
            decided_against,
        } => {
            assert_eq!(symbol, "CDKL5");
            assert_eq!(contested_by, vec!["CDKL2".to_string()]);
            assert_eq!(decided_against, 0);
        }
        other => panic!("expected Contested, got {other:?}"),
    }
}
