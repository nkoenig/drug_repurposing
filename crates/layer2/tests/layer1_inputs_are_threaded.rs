//! Regression guard for `D-028`.
//!
//! The defect was not a type error and no test could have caught it: Layer 2
//! called `dr_layer1::run_live`, the shortest of three overlapping entry
//! points, which filled dimension 2 and dimension 7 with `None`. Every
//! end-to-end command — `dr layer2 run`, `dr layer3 run`, `dr bench run
//! --live` — therefore scored CDKL5 at 5/7 while `dr layer1 run` with the same
//! flags scored it at 6/7. Two composites for one case, no error, and every
//! benchmark number in the repo was computed on the lower one.
//!
//! Making `l1_inputs` a required argument stops the original mistake. It does
//! not stop the next one: a caller inside the pipeline can satisfy the
//! compiler with the cheap constructor and reintroduce the same silent drop.
//! That is a source-level invariant, so this is a source-level test.
//!
//! The constructor to watch changed name in `D-072`. `Layer1Inputs` lost its
//! `Default` when it gained the weight vector — a default would have let an
//! inner layer pick the scale every composite is a share of, which is this
//! same defect one field over — and `Layer1Inputs::api_only(&weights)`
//! replaced it. Both spellings are checked, because the old one reappearing
//! would mean the `Default` came back.
//!
//! Scoped deliberately to the pipeline crates. Either constructor is the right
//! thing to write in a test, in a diagnostic probe, or in `run_live` itself —
//! the rule is that code on the path from a case to a candidate passes through
//! what it was given.

use std::path::{Path, PathBuf};

fn crate_src(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/ is the parent of a crate directory")
        .join(name)
        .join("src")
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let entries =
        std::fs::read_dir(dir).unwrap_or_else(|e| panic!("reading {}: {e}", dir.display()));
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            out.extend(rust_files(&path));
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// A `#[cfg(test)]` module inside a source file may legitimately default the
/// inputs; everything above the first one is pipeline code.
fn non_test_source(body: &str) -> &str {
    match body.find("#[cfg(test)]") {
        Some(i) => &body[..i],
        None => body,
    }
}

/// Prose is not a call. `run_live_case`'s own doc comment tells the caller how
/// to ask for the API-only path, and the first version of this test failed on
/// that sentence.
fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with("//")
}

#[test]
fn pipeline_crates_never_reach_for_the_cheap_layer1_inputs() {
    let mut offenders = Vec::new();

    // `run` and `console` since `D-080`: the shared run library and the
    // desktop app are entry points, and an entry point that defaulted these
    // inputs is the original defect.
    for krate in ["layer2", "layer3", "run", "console"] {
        let src = crate_src(krate);
        for file in rust_files(&src) {
            let body = std::fs::read_to_string(&file).expect("reading source");
            for (n, line) in non_test_source(&body).lines().enumerate() {
                let reaches_for_the_cheap_path = line.contains("Layer1Inputs::default()")
                    || line.contains("Layer1Inputs::api_only(");
                if !is_comment(line) && reaches_for_the_cheap_path {
                    offenders.push(format!("{}:{}", file.display(), n + 1));
                }
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "pipeline code must pass through the Layer 1 inputs it was given rather \
         than building its own — building its own is how dimensions 2 and 7 \
         silently stopped reaching Layer 1 (`D-028`), and since `D-072` it \
         would also pick the weight vector every composite is a share of. \
         Found at: {}",
        offenders.join(", ")
    );
}

/// The guard is only worth having if it can fail, and a wrong path would make
/// it vacuous: `rust_files` over an empty directory returns nothing and the
/// test above passes having read no source at all.
#[test]
fn the_guard_actually_reads_the_pipeline_sources() {
    for krate in ["layer2", "layer3", "run", "console"] {
        let files = rust_files(&crate_src(krate));
        assert!(
            files.len() >= 2,
            "expected several pipeline sources in {krate}, found {}",
            files.len()
        );
        assert!(
            files.iter().any(|f| f.ends_with("lib.rs")),
            "expected {krate}/src/lib.rs"
        );
    }
}
