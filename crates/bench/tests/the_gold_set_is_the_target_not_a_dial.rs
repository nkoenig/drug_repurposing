//! `bench/extract/effect_size_gold.yaml` is ground truth for `OQ-13`, so it
//! must not be editable into agreement with whatever extractor we build next.
//!
//! The measured baseline is 18 usable of 40. That number is the thing a model
//! extraction route has to beat, and the cheapest way to "beat" it is to
//! relabel a few rows. These tests pin the counts and the shape so that
//! changing a verdict is a deliberate, visible act with a failing test attached
//! — the same reasoning as `D-030`'s "do not tune weights until CDKL2 wins".
//!
//! They also check the one thing a hand-read can get wrong by accident: that
//! each recorded magnitude actually occurs in the quote it came from.

use std::collections::BTreeMap;

#[derive(Debug, serde::Deserialize)]
struct GoldSet {
    rows: Vec<Row>,
}

#[derive(Debug, serde::Deserialize)]
struct Row {
    n: usize,
    pmid: u32,
    section: String,
    chemical: Entity,
    gene: Entity,
    extracted: Extracted,
    still_proposed: bool,
    verdict: String,
    error_class: Option<String>,
    note: String,
    quote: String,
    #[serde(default)]
    correct_measurand: Option<String>,
    #[serde(default)]
    condition: Option<String>,
    #[serde(default)]
    alternates: Vec<Alternate>,
}

#[derive(Debug, serde::Deserialize)]
struct Alternate {
    magnitude: f64,
    unit: String,
    measurand: String,
    condition: String,
    quote: String,
}

#[derive(Debug, serde::Deserialize)]
struct Entity {
    #[serde(default)]
    mesh: Option<String>,
    #[serde(default)]
    ncbi: Option<u32>,
    text: String,
}

#[derive(Debug, serde::Deserialize)]
struct Extracted {
    magnitude: f64,
    unit: String,
    measurand: String,
}

/// The closed vocabulary. A new class is a new finding and belongs in
/// `docs/decisions.md`, not in a quietly widened enum.
const ERROR_CLASSES: [&str; 6] = [
    "agent_measurand_swap",
    "another_agent_owns_the_number",
    "not_an_effect_size",
    "measurand_is_not_a_gene_product",
    "agent_is_a_control_or_not_a_compound",
    // Not a wrong row: the quadruple is right and only the measurand label is
    // wrong, which is why it is tracked separately.
    "measurand_label_wrong",
];

fn gold() -> GoldSet {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../bench/extract/effect_size_gold.yaml");
    let raw = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()));
    serde_yml::from_str(&raw).expect("gold set must parse")
}

#[test]
fn the_measured_baseline_is_pinned() {
    let g = gold();
    assert_eq!(g.rows.len(), 40, "the sample is 40 rows");

    let usable = g.rows.iter().filter(|r| r.verdict == "usable").count();
    let wrong = g.rows.iter().filter(|r| r.verdict == "wrong").count();
    assert_eq!(usable, 18, "18 of 40 usable — the number to beat");
    assert_eq!(wrong, 22);
    assert_eq!(usable + wrong, g.rows.len(), "verdict is usable or wrong");

    // Of the usable rows, two carry the right quadruple and the wrong
    // measurand. Slot 2 needs both, so the figure that matters for emission is
    // 16, not 18, and both are reported rather than the flattering one.
    let measurand_wrong = g
        .rows
        .iter()
        .filter(|r| {
            r.verdict == "usable" && r.error_class.as_deref() == Some("measurand_label_wrong")
        })
        .count();
    assert_eq!(measurand_wrong, 2);
    assert_eq!(usable - measurand_wrong, 16);

    // The second reading. Five rows are no longer proposed by the corrected
    // funnel, because their only chemical carried no accession. Keeping them
    // labelled rather than deleting them is the point: a sample that silently
    // loses its hardest rows reports a better baseline than it earned.
    let dropped: Vec<usize> = g
        .rows
        .iter()
        .filter(|r| !r.still_proposed)
        .map(|r| r.n)
        .collect();
    assert_eq!(dropped, vec![7, 8, 15, 30, 34]);
    let live: Vec<&Row> = g.rows.iter().filter(|r| r.still_proposed).collect();
    let live_usable = live.iter().filter(|r| r.verdict == "usable").count();
    assert_eq!(live.len(), 35);
    assert_eq!(live_usable, 16, "16 of 35 — the two readings agree at ~45%");
}

#[test]
fn every_error_class_is_in_the_closed_vocabulary() {
    let g = gold();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for r in &g.rows {
        if let Some(c) = &r.error_class {
            assert!(
                ERROR_CLASSES.contains(&c.as_str()),
                "row {}: unknown error class {c:?}; a new class is a new finding",
                r.n
            );
            *counts.entry(c.clone()).or_default() += 1;
        } else {
            assert_eq!(
                r.verdict, "usable",
                "row {}: a wrong row must say why it is wrong",
                r.n
            );
        }
    }
    // The distribution is nearly flat, which is the argument of `D-041`: there
    // is no single dominant bug to patch, there are five different questions
    // about experimental structure.
    assert_eq!(counts.get("agent_measurand_swap"), Some(&5));
    assert_eq!(counts.get("another_agent_owns_the_number"), Some(&5));
    assert_eq!(counts.get("not_an_effect_size"), Some(&5));
    assert_eq!(counts.get("measurand_is_not_a_gene_product"), Some(&5));
    assert_eq!(counts.get("agent_is_a_control_or_not_a_compound"), Some(&2));
}

#[test]
fn the_measurand_is_a_closed_vocabulary_and_a_keyword_guess_gets_it_wrong() {
    let g = gold();
    const MEASURANDS: [&str; 5] = [
        "mrna",
        "protein",
        "promoter_reporter",
        "activity",
        "unspecified",
    ];
    for r in &g.rows {
        assert!(
            MEASURANDS.contains(&r.extracted.measurand.as_str()),
            "row {}: measurand {:?}",
            r.n,
            r.extracted.measurand
        );
    }

    // Both `measurand_label_wrong` rows fail the same way: the probe's keyword
    // heuristic read "mRNA" from a neighbouring clause while the sentence
    // reports protein. One of them is the known-answer case for `OQ-13`.
    //
    // This is why `Measurand` cannot be inferred from words near the number.
    // It has to come from the extractor's own quote and be checked against it,
    // which is the same argument as `D-039`'s "ask which section said it".
    for r in g
        .rows
        .iter()
        .filter(|r| r.error_class.as_deref() == Some("measurand_label_wrong"))
    {
        assert_eq!(r.extracted.measurand, "mrna", "row {}", r.n);
        assert!(
            r.quote.to_lowercase().contains("protein"),
            "row {}: the sentence reports protein: {:?}",
            r.n,
            r.quote
        );
    }

    // And the measurand actually disagrees with the magnitude often enough to
    // matter: PMID 22028826 reports 1.8-fold for mRNA and 1.2-fold for protein
    // on the same compound and gene, so a pair without a measurand is a pair
    // with two contradictory effect sizes.
    let nabumetone: Vec<&Row> = g.rows.iter().filter(|r| r.pmid == 22028826).collect();
    assert_eq!(nabumetone.len(), 1);
    assert_eq!(nabumetone[0].extracted.magnitude, 1.2);
}

#[test]
fn every_recorded_magnitude_occurs_in_its_own_quote() {
    // The check a hand-read can fail by accident. A magnitude that is not in
    // the quote means the label was transcribed, not read.
    let g = gold();
    for r in &g.rows {
        let whole = format!("{}", r.extracted.magnitude);
        let trimmed = whole.trim_end_matches(".0").to_string();
        assert!(
            r.quote.contains(&whole) || r.quote.contains(&trimmed),
            "row {} (PMID {}): magnitude {} is not in its quote {:?}",
            r.n,
            r.pmid,
            r.extracted.magnitude,
            r.quote
        );
    }
}

#[test]
fn every_row_is_grounded_in_an_accession_and_a_section() {
    let g = gold();
    let mut seen = Vec::new();
    let mut unresolved: Vec<usize> = Vec::new();
    for r in &g.rows {
        assert!(r.n >= 1 && r.n <= 40);
        assert!(!seen.contains(&r.n), "duplicate row number {}", r.n);
        seen.push(r.n);
        assert!(r.pmid > 0, "row {}: a PMID is a positive integer", r.n);
        assert!(
            r.gene.ncbi.is_some_and(|i| i > 0),
            "row {}: the gene is an NCBI accession, not a symbol (invariant 3)",
            r.n
        );
        // A chemical is a MeSH identifier or explicitly nothing. `-`, the
        // string the API actually sends for an unnormalised mention, must never
        // survive as if it were an accession (invariant 7).
        match r.chemical.mesh.as_deref() {
            Some(m) => assert!(
                m.starts_with("MESH:"),
                "row {}: chemical identifier {m:?} is neither a MeSH id nor absent",
                r.n
            ),
            None => unresolved.push(r.n),
        }
        assert!(!r.gene.text.is_empty() && !r.chemical.text.is_empty());
        assert!(
            !r.note.trim().is_empty(),
            "row {}: every label has a reason",
            r.n
        );
        assert!(
            matches!(r.extracted.unit.as_str(), "fold" | "percent"),
            "row {}: unit {:?}",
            r.n,
            r.extracted.unit
        );
        // Only sections that can hold the paper's own result were sampled.
        assert!(
            matches!(
                r.section.as_str(),
                "results" | "fig" | "table" | "abstract" | "suppl"
            ),
            "row {}: section {:?} cannot report this paper's own measurement",
            r.n,
            r.section
        );
    }

    // Five mentions PubTator could not normalise, two of them on usable rows.
    // A correct extraction with no compound accession is still unemittable, so
    // "usable" and "reachable" are different counts and both are pinned.
    assert_eq!(
        unresolved,
        vec![7, 8, 15, 30, 34],
        "the unnormalised chemicals are a measured property of the sample"
    );
    let usable_but_unreachable = g
        .rows
        .iter()
        .filter(|r| r.verdict == "usable" && r.chemical.mesh.is_none())
        .count();
    assert_eq!(
        usable_but_unreachable, 2,
        "PS3 and I3C: read correctly, and no accession to carry them into Slot 2"
    );
}

/// What requiring a measurand costs, and what it buys, over the fixed target.
///
/// `dr_core::Measurand` makes the field mandatory and refuses to fill Slot 2
/// from `Unspecified` (`D-041`). Measured here against the gold set rather than
/// asserted:
///
/// * the deterministic route states a measurand on **10 of 40** rows;
/// * **8 of those 10 are usable** — 80% precision;
/// * against **18 of 40** usable overall — 45% precision.
///
/// So the requirement trades volume for precision: a quarter of the proposals
/// at nearly double the hit rate, and the 10 usable rows it blocks are blocked
/// because the extractor never said what it measured, not because the reading
/// was wrong. That is the right direction for a gate whose output a clinician
/// may act on — invariant 1 blocks on an empty slot rather than discounting a
/// score — and it is the number a model extraction route has to beat.
#[test]
fn requiring_a_measurand_trades_volume_for_precision_on_the_gold_set() {
    let gold = gold();

    // The gold set's own vocabulary must be a subset of the type's, or the two
    // are measuring different things (`D-038`: check the client against what
    // the source actually sends).
    let fills_slot2 = |m: &str| matches!(m, "mrna" | "protein" | "activity");
    for row in &gold.rows {
        assert!(
            matches!(
                row.extracted.measurand.as_str(),
                "mrna" | "protein" | "activity" | "unspecified"
            ),
            "row {} carries measurand {:?}, which is not in dr_core::Measurand's \
             vocabulary; widen the type deliberately or fix the row",
            row.n,
            row.extracted.measurand
        );
    }

    let stated: Vec<&Row> = gold
        .rows
        .iter()
        .filter(|r| fills_slot2(&r.extracted.measurand))
        .collect();
    let stated_usable = stated.iter().filter(|r| r.verdict == "usable").count();
    let usable_total = gold.rows.iter().filter(|r| r.verdict == "usable").count();
    let blocked_usable = gold
        .rows
        .iter()
        .filter(|r| r.verdict == "usable" && !fills_slot2(&r.extracted.measurand))
        .count();

    assert_eq!(stated.len(), 10, "rows stating a Slot-2-eligible measurand");
    assert_eq!(stated_usable, 8, "of those, usable");
    assert_eq!(usable_total, 18, "usable overall — the published baseline");
    assert_eq!(
        blocked_usable, 10,
        "usable readings blocked for want of a stated measurand"
    );
    assert_eq!(
        stated_usable + blocked_usable,
        usable_total,
        "the two populations must partition the usable rows"
    );

    // Every row the measurand gate blocks is blocked, not silently downgraded.
    // 30 of 40 is the volume this costs, and naming it here keeps it from being
    // rediscovered as a surprise.
    assert_eq!(gold.rows.len() - stated.len(), 30);
}

/// The three baseline figures, pinned apart.
///
/// 45% is over everything, 80% is over the rows stating an eligible measurand,
/// and 60% is over those same rows requiring the measurand to be right. Only
/// the last one is the Slot 2 bar (`D-043`), and the gap between it and 80% is
/// two rows — so a route could beat 80% while filling Slot 2 with a label that
/// contradicts the paper.
#[test]
fn the_slot2_bar_is_sixty_percent_and_is_not_the_eighty_percent_figure() {
    let g = gold();
    const ELIGIBLE: [&str; 3] = ["mrna", "protein", "activity"];
    let stated: Vec<&Row> = g
        .rows
        .iter()
        .filter(|r| ELIGIBLE.contains(&r.extracted.measurand.as_str()))
        .collect();
    assert_eq!(stated.len(), 10, "10 rows state an eligible measurand");

    let quadruple_right = stated.iter().filter(|r| r.verdict == "usable").count();
    assert_eq!(quadruple_right, 8, "80% — the quadruple figure");

    let also_labelled_right = stated
        .iter()
        .filter(|r| {
            r.verdict == "usable" && r.error_class.as_deref() != Some("measurand_label_wrong")
        })
        .count();
    assert_eq!(also_labelled_right, 6, "60% — the Slot 2 figure");
    assert_eq!(
        quadruple_right - also_labelled_right,
        2,
        "the two rows that separate the figures are the measurand_label_wrong ones"
    );
}

/// Every row whose own measurand label is known wrong records the right one.
///
/// Without this the ruler is blind on exactly the rows where the measurand
/// question is live: the first `D-045` run reported `measurand n/a` on both of
/// them while the route had in fact corrected both.
#[test]
fn a_known_wrong_measurand_label_carries_the_hand_read_correction() {
    let g = gold();
    let wrong: Vec<&Row> = g
        .rows
        .iter()
        .filter(|r| r.error_class.as_deref() == Some("measurand_label_wrong"))
        .collect();
    assert_eq!(wrong.len(), 2);
    for r in &wrong {
        let c = r
            .correct_measurand
            .as_deref()
            .unwrap_or_else(|| panic!("row {}: no correct_measurand", r.n));
        assert_eq!(c, "protein", "row {}", r.n);
        assert_ne!(
            c, r.extracted.measurand,
            "row {}: a correction equal to the label corrects nothing",
            r.n
        );
        assert!(
            r.quote.to_lowercase().contains(c),
            "row {}: the correction must be readable in the quote",
            r.n
        );
    }
    // And nowhere else, so the field cannot be used to retrofit a label onto a
    // row whose own reading was never questioned.
    let carriers: Vec<usize> = g
        .rows
        .iter()
        .filter(|r| r.correct_measurand.is_some())
        .map(|r| r.n)
        .collect();
    assert_eq!(carriers, vec![5, 13]);
}

/// Alternates are hand-verified second readings, and the pins keep them that
/// way.
///
/// An alternate widens what counts as reading the article correctly, so it is
/// the single most tempting field in this file to add to. Each one must name a
/// condition, quote its own sentence, carry its own magnitude in that quote,
/// and differ from the row's own reading.
#[test]
fn an_alternate_is_a_verified_second_reading_and_never_the_rows_own() {
    let g = gold();
    const MEASURANDS: [&str; 5] = [
        "mrna",
        "protein",
        "promoter_reporter",
        "activity",
        "unspecified",
    ];
    let carriers: Vec<usize> = g
        .rows
        .iter()
        .filter(|r| !r.alternates.is_empty())
        .map(|r| r.n)
        .collect();
    assert_eq!(
        carriers,
        vec![20, 24, 26, 36],
        "the four rows a human read against the article for `D-045`"
    );

    for r in g.rows.iter().filter(|r| !r.alternates.is_empty()) {
        assert_eq!(r.alternates.len(), 1, "row {}", r.n);
        assert!(
            r.condition.is_some(),
            "row {}: a row with an alternate must say which condition its own reading is",
            r.n
        );
        for a in &r.alternates {
            assert!(MEASURANDS.contains(&a.measurand.as_str()), "row {}", r.n);
            assert!(
                ["fold", "percent"].contains(&a.unit.as_str()),
                "row {}",
                r.n
            );
            assert!(!a.condition.trim().is_empty(), "row {}", r.n);
            assert_ne!(
                a.condition,
                *r.condition.as_ref().unwrap(),
                "row {}: an alternate under the same condition is not an alternate",
                r.n
            );
            let whole = format!("{}", a.magnitude);
            let trimmed = whole.trim_end_matches(".0").to_string();
            assert!(
                a.quote.contains(&whole) || a.quote.contains(&trimmed),
                "row {}: alternate magnitude {} is not in its own quote {:?}",
                r.n,
                a.magnitude,
                a.quote
            );
            let same =
                (a.magnitude - r.extracted.magnitude).abs() < 1e-9 && a.unit == r.extracted.unit;
            assert!(
                !same,
                "row {}: an alternate equal to the row's own reading widens agreement for free",
                r.n
            );
        }
    }
}
