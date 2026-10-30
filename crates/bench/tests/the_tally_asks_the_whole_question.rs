//! Regression guard for `D-035` / `D-037`.
//!
//! The abstention breakdown is the instrument this project uses to decide what
//! to build next: `OQ-13` (effect-size extraction) and `OQ-14` (a tissue-matched
//! signature source) are both weeks of work, and the per-slot tally is the only
//! thing that says which one is binding. So the tally being wrong is not a
//! cosmetic defect — it is a defect in how the project chooses its work.
//!
//! It was wrong in two ways at once:
//!
//! 1. It counted **empty** slots, so a Slot 4 verdict that existed and failed
//!    was counted as a filled slot (`D-035`). 36 of 59 on BM-M011, reported as
//!    `slot4 0`.
//! 2. It counted over **every** candidate considered, including compounds that
//!    are not approved drugs and so were never eligible (`D-036`). 43 of 59 on
//!    BM-M011, which means the tally was mostly measuring things we would not
//!    emit however good the evidence was.
//!
//! The behavioural assertions live in `abstention_stage.rs`. This file stops
//! the source from quietly reverting to the narrow question, which is the
//! specific thing that happened: `missing()` was a reasonable name for what it
//! did and an unreasonable name for what it was used for.

use std::path::{Path, PathBuf};

fn bench_src(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file)
}

fn code_lines(path: &PathBuf) -> Vec<(usize, String)> {
    let text = std::fs::read_to_string(path).expect("source file must be readable");
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim_start().starts_with("//"))
        .map(|(i, l)| (i + 1, l.to_string()))
        .collect()
}

#[test]
fn the_tally_is_not_built_from_the_unfilled_list_alone() {
    // `SlotReport::unfilled()` is the narrow question and still has honest
    // uses -- `CandidateBuilder::build` is one. It must not be what a *tally*
    // reads, because a tally built from it cannot see a failed slot.
    for file in ["lib.rs", "metrics.rs"] {
        let path = bench_src(file);
        for (line_no, line) in code_lines(&path) {
            assert!(
                !line.contains(".unfilled()"),
                "{file}:{line_no} builds a slot figure from the unfilled list: {}\n\
                 Count states with `SlotTally::of`, which sees `FilledButFailed` (D-035).",
                line.trim()
            );
            assert!(
                !line.contains("missing_slots"),
                "{file}:{line_no} refers to `missing_slots`, removed in D-037: {}",
                line.trim()
            );
        }
    }
}

#[test]
fn the_classifier_reads_both_populations() {
    // A tally over an undifferentiated population answered a question nobody
    // asked. If `is_approved` ever stops being consulted here, the eligible
    // figure silently becomes a copy of the other one -- and a copy is worse
    // than an absence, because it looks like corroboration.
    let text = std::fs::read_to_string(bench_src("lib.rs")).unwrap();
    assert!(
        text.contains("is_approved()"),
        "classify_abstention must split the eligible population (D-036/D-037)"
    );
    assert!(
        text.contains("eligible_slots"),
        "the eligible tally must be reported, not merely computed"
    );
}
