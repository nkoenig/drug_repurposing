//! Regression guard for `D-033`.
//!
//! Slot 2 requires a compound→target effect size with a citation (invariant 1),
//! and for every SigCom LINCS candidate it was getting a single-gene rank
//! enrichment z-score exponentiated as a log2 fold change. The code said so in
//! a comment — *"convert z-score to an approximate log2 effect direction &
//! magnitude"* — and the direction half was right. There was no magnitude to
//! convert.
//!
//! What the numbers looked like, counted on 348 cached hits in
//! `.dr-cache/sigcomlincs` on 2026-10-24: **74 distinct values, every one in a
//! band near ±1.72–1.73**, just under √3 = 1.7320508, with
//! `±1.7319103045625566` recurring **42 times for each sign, identical to 16
//! decimal places**. A continuous statistic does not repeat exactly 42 times
//! unless rank position alone determines it. Exponentiated, every L1000
//! candidate in the system reported ≈3.3x.
//!
//! The type system now carries most of this: `EnrichmentZ` is a distinct type
//! from an `f64` fold change, so the original line no longer compiles. These
//! tests cover what the types cannot — that the producer yields
//! `DirectionOnly`, that such a hit cannot fill Slot 2, and that nobody
//! reintroduces the conversion in source.

use std::path::{Path, PathBuf};

use dr_layer2::signature::EffectEvidence;
use dr_sources::lincs::{EnrichmentZ, SigComRankHit};

fn signature_src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("signature.rs")
}

fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with("//")
}

/// The observed cache values, so the claim above is checkable rather than
/// merely asserted. These are real `zscore` values from cached responses.
const OBSERVED_ZSCORES: &[f64] = &[
    1.7319103045625566,
    -1.7319103045625566,
    1.7313482697403717,
    -1.730786234918187,
    1.7299431826849097,
    1.7310672523292794,
    1.7251658866963386,
    1.677392926810628,
];

#[test]
fn the_statistic_has_a_sign_and_no_magnitude() {
    // Every observed value sits in a band of width < 0.06 around |√3|. If this
    // were a fold change, perturbations with wildly different real effects
    // would have to differ by less than that, which is not how biology works.
    let spread = OBSERVED_ZSCORES
        .iter()
        .map(|z| z.abs())
        .fold(f64::NEG_INFINITY, f64::max)
        - OBSERVED_ZSCORES
            .iter()
            .map(|z| z.abs())
            .fold(f64::INFINITY, f64::min);
    assert!(
        spread < 0.06,
        "observed |z| spread is {spread}, which would make this a plausible magnitude"
    );
    for z in OBSERVED_ZSCORES {
        assert!(
            z.abs() < 3f64.sqrt(),
            "{z} should sit under sqrt(3), the saturation point for a one-gene query"
        );
    }

    // Exponentiating any of them lands on the same "effect size", which is the
    // output the pipeline used to publish.
    let as_fold_changes: Vec<f64> = OBSERVED_ZSCORES.iter().map(|z| z.exp2()).collect();
    let up: Vec<f64> = as_fold_changes
        .iter()
        .copied()
        .filter(|f| *f > 1.0)
        .collect();
    let max_up = up.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min_up = up.iter().copied().fold(f64::INFINITY, f64::min);
    assert!(
        max_up - min_up < 0.14,
        "every up hit reported essentially the same fold change: {min_up}..{max_up}"
    );
}

#[test]
fn a_rank_hit_yields_a_direction_and_declines_to_name_a_magnitude() {
    let hit = SigComRankHit {
        uuid: "u1".into(),
        zscore: EnrichmentZ::new(1.7319103045625566),
        p_value: Some(0.107),
        fdr: Some(0.99),
        direction: 1,
        hit_type: "up".into(),
    };

    // Direction comes from the API's own fields, not from the z-score's sign.
    assert_eq!(hit.direction(), Some(dr_core::evidence::Direction::Up));

    // And a hit with `direction: 0` and no usable `type` has no direction at
    // all, rather than defaulting to one.
    let undirected = SigComRankHit {
        direction: 0,
        hit_type: "ambiguous".into(),
        ..hit.clone()
    };
    assert_eq!(undirected.direction(), None);
}

#[test]
fn a_direction_only_hit_cannot_fill_slot_2() {
    let ev = EffectEvidence::DirectionOnly {
        direction: dr_core::evidence::Direction::Up,
        statistic: "SigCom LINCS L1000 NEU single-gene rank enrichment z=1.7319 \
                    (not a fold change), L1000 tier Bing, dose=10 uM, time=24 h"
            .into(),
        provenance: dr_core::provenance::Provenance::database(
            dr_core::provenance::DbSource::SigComLincs,
            "sig-1",
            chrono::Utc::now(),
        ),
    };

    assert!(
        ev.quantified().is_none(),
        "Slot 2 reads `quantified()`; a rank statistic must not satisfy it"
    );
    // It is not merely absent — it says what was retrieved, so a report can
    // explain the gap instead of just reporting one.
    assert!(ev.summary().contains("magnitude not measured"));
    assert!(ev.context().contains("not a fold change"));
    assert_eq!(ev.direction(), dr_core::evidence::Direction::Up);
}

#[test]
fn the_source_does_not_reintroduce_the_conversion() {
    let src = std::fs::read_to_string(signature_src()).expect("signature.rs is readable");

    for (n, line) in src.lines().enumerate() {
        if is_comment(line) {
            continue;
        }
        // The exact original defect: deriving a direction by treating the rank
        // statistic as a log2 fold change.
        assert!(
            !(line.contains("of_log2_fold_change") && line.contains("zscore")),
            "signature.rs:{} treats a rank z-score as a log2 fold change: {}",
            n + 1,
            line.trim()
        );
        // And the broader form: handing the raw statistic to anything that
        // builds a measured effect.
        assert!(
            !(line.contains("MeasuredEffect::new") && line.contains("zscore")),
            "signature.rs:{} builds a MeasuredEffect from a rank z-score: {}",
            n + 1,
            line.trim()
        );
    }

    // `.raw()` is the only way out of `EnrichmentZ`, and it exists for display
    // and for the sign. A substring search for it would fire on the legitimate
    // `format!` that builds the statistic string, so scan the actual argument
    // list of each `MeasuredEffect::new(` call instead, up to its matching
    // close paren.
    let code: String = src
        .lines()
        .filter(|l| !is_comment(l))
        .collect::<Vec<_>>()
        .join("\n");

    let needle = "MeasuredEffect::new(";
    let mut from = 0usize;
    let mut checked = 0usize;
    while let Some(rel) = code[from..].find(needle) {
        let open = from + rel + needle.len();
        let mut depth = 1i32;
        let mut end = open;
        for (i, c) in code[open..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let args = &code[open..end];
        assert!(
            !args.contains("zscore") && !args.contains(".raw()"),
            "a rank statistic is being passed to MeasuredEffect::new: {args}"
        );
        checked += 1;
        from = end;
    }
    assert!(
        checked > 0,
        "expected at least one MeasuredEffect::new call to vet; the guard has drifted"
    );
}
