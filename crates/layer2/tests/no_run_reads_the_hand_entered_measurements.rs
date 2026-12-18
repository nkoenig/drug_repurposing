//! `D-099` — no run reads this project's hand-entered measurements.
//!
//! They used to be an input: `ScreenLibrary::builtin()` carried the Rarebase
//! allopurinol -> CDKL2 measurement with its accession and the paper table
//! carried the two ADSS2 readings, and a run held both unless `--no-curated`
//! withheld them. `D-044` made the withholding sayable; the human's decision
//! of 2026-12-18 made it the only mode, because the result the run is asked to
//! find must not be one of its inputs.
//!
//! The file still ships, as this project's record of what it measured. These
//! tests pin both halves: the record still reads, and nothing in a run's path
//! reads it. A run's direct screen measurements come only from a `--screens`
//! file a person named.

use dr_core::evidence::Measurand;
use dr_layer2::signature::{ScreenLibrary, SignatureSourceKind};

#[test]
fn a_run_starts_with_no_screens_at_all() {
    // The state a run resolves to. Empty, not reduced: the only entry in the
    // shipped file *is* the CDKL5 anchor's answer, so there was never a
    // partial version of this library to fall back to.
    assert!(ScreenLibrary::default().entries.is_empty());
}

#[test]
fn the_shipped_record_still_reads_and_is_the_cdkl5_anchors_answer() {
    // Read by no run. Kept so the measurement this project made is not lost,
    // and asserted so the file cannot rot unnoticed.
    let lib = ScreenLibrary::builtin();
    assert_eq!(lib.entries.len(), 1);

    let e = &lib.entries[0];
    assert_eq!(e.compound, "Allopurinol");
    assert_eq!(e.target_symbol, "CDKL2");
    assert_eq!(e.measurand, Measurand::Transcript);
    assert_eq!(e.source_kind, SignatureSourceKind::DirectCellScreen);
    assert!(
        (e.log2_fold_change - 2.53_f64.log2()).abs() < 1e-12,
        "the 2.53-fold is the anchor's headline number"
    );
    assert!(
        e.levels.is_known(),
        "the anchor states what its fold change was a fold of (`D-044`)"
    );
}

#[test]
fn the_shipped_paper_readings_still_read_and_are_the_adss2_anchors_answer() {
    let papers = &dr_layer2::project::shipped().papers;

    // Two rows, both ADSS2, both typed in by hand, and read by no run. The
    // metformin result is not something Engine L extracted, and neither of
    // these two magnitudes traces to any document in this repository
    // (`D-057`, `OQ-24`) — which is part of why they are no longer an input.
    assert_eq!(papers.len(), 2);
    for c in papers {
        assert_eq!(
            c.target_ncbi_gene_id, 159,
            "every hand-entered row is ADSS2 [NCBIGene:159]"
        );
        assert_eq!(c.measurand, Measurand::TranscriptAndProtein);
    }
    assert!(
        papers.iter().any(|c| c.pmid == 36058289),
        "Cheng 2022 is the metformin -> ADSS2 reading the anchor used to rest on"
    );
}

/// The symbols that would put a hand-entered measurement back into a run.
///
/// `project::shipped()` itself is not here: `dr_run::library` reads it to
/// *list* the record for a person, with its hash, which is the opposite of
/// scoring from it.
const READMISSION: &[&str] = &[
    "ScreenLibrary::builtin",
    "ScreenLibrary::for_run",
    "curated_literature_measurements",
    "shipped().papers",
];

/// Line numbers (1-indexed) in `text` that name a readmission symbol.
///
/// With `exempt_tests`, lines inside a `#[cfg(test)]` block are skipped: the
/// shipped row is a legitimate fixture and several test modules read it on
/// purpose. The exemption tracks brace depth, because `#[cfg(test)] mod x;`
/// is a *declaration* with no block after it -- the first version of this
/// scan treated it as the start of one and so exempted the whole of
/// `crates/layer2/src/lib.rs` from line 32 down, which is the file a
/// readmission would most plausibly land in.
fn offenders(text: &str, exempt_tests: bool) -> Vec<usize> {
    let mut out = Vec::new();
    let mut pending_cfg_test = false;
    let mut depth: i32 = 0;
    let mut test_block_until: Option<i32> = None;
    for (i, raw) in text.lines().enumerate() {
        let line = raw.split("//").next().unwrap_or("");
        let trimmed = line.trim();

        if exempt_tests {
            if pending_cfg_test && !trimmed.is_empty() {
                pending_cfg_test = false;
                if line.contains('{') {
                    // A block: exempt until depth returns to where it opened.
                    test_block_until = Some(depth);
                }
                // Otherwise `mod x;` -- a declaration, nothing to exempt.
            }
            if trimmed.starts_with("#[cfg(test)]") {
                pending_cfg_test = true;
            }
        }

        let inside_test = test_block_until.is_some();
        if !inside_test && READMISSION.iter().any(|sym| line.contains(sym)) {
            out.push(i + 1);
        }

        depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
        if let Some(opened_at) = test_block_until
            && depth <= opened_at
        {
            test_block_until = None;
        }
    }
    out
}

#[test]
fn the_scan_tells_a_production_call_from_a_test_one() {
    // The detector is self-tested, because a source scan that matches nothing
    // passes exactly like a source scan that finds nothing wrong.
    let planted = "fn run() {\n    let s = ScreenLibrary::builtin();\n}\n";
    assert_eq!(
        offenders(planted, true),
        vec![2],
        "a production call is found"
    );

    let in_a_test = "#[cfg(test)]\nmod tests {\n    fn f() { ScreenLibrary::builtin(); }\n}\n";
    assert!(
        offenders(in_a_test, true).is_empty(),
        "a call inside a test module is not an offence"
    );

    // The case that made the first version of this scan vacuous: a bare
    // `#[cfg(test)] mod x;` declaration near the top of a crate root, followed
    // much later by production code.
    let declaration =
        "#[cfg(test)]\nmod test_support;\n\nfn run() {\n    ScreenLibrary::builtin();\n}\n";
    assert_eq!(
        offenders(declaration, true),
        vec![5],
        "a `mod x;` declaration opens no block and exempts nothing after it"
    );
}

#[test]
fn no_run_path_reaches_the_shipped_measurements() {
    // A source scan, in the shape `rank_statistic_is_not_an_effect_size.rs`
    // uses: a type system cannot say "this function exists and nothing on a
    // run's path may call it".
    //
    // Every crate that can reach `dr_layer2` is scanned, which is all six that
    // depend on it -- `bench` included, since a readmission there would change
    // a recall figure, which is the most damaging place for one to land.
    //
    // What this does not catch is a call spelled some other way, such as
    // binding `project::shipped()` and reading `.papers` off the binding. The
    // guard against that is that the consuming code is deleted, not this scan.
    let crates_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/");
    let mut files = Vec::new();
    for name in ["layer2", "layer3", "run", "console", "cli", "bench"] {
        let dir = crates_dir.join(name).join("src");
        assert!(dir.is_dir(), "{} is not a directory", dir.display());
        files.extend(walk(&dir));
    }
    assert!(
        files.len() > 40,
        "the scan read only {} files; a scan that reads nothing passes trivially",
        files.len()
    );

    let mut found = Vec::new();
    let mut anywhere = 0;
    for path in &files {
        let text = std::fs::read_to_string(path).unwrap();
        anywhere += offenders(&text, false).len();
        for line in offenders(&text, true) {
            found.push(format!("{}:{}", path.display(), line));
        }
    }
    // Two-sided, so neither half can go quiet unnoticed: the symbols really do
    // occur in this tree (in test modules), and none of them occurs outside one.
    assert!(
        anywhere > 0,
        "no file names any readmission symbol at all -- the patterns have gone stale"
    );
    assert!(
        found.is_empty(),
        "no run may read this project's hand-entered measurements (`D-099`); found:\n{}",
        found.join("\n")
    );
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
    out
}
