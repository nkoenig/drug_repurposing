//! Regression guard for `D-051`.
//!
//! `CLAUDE.md` said *"`tracing` spans are the provenance trace; structure them
//! accordingly"* and `ARCHITECTURE.md` §8 said *"the span tree **is** the
//! provenance trace"*. **No crate in this workspace has ever depended on
//! `tracing`.** The claim survived every review because nothing executes a
//! document: no test, no lint and no type reads it, so a sentence describing a
//! mechanism that does not exist is indistinguishable from one describing a
//! mechanism that does.
//!
//! It is worse than a stale note. `CLAUDE.md`'s own working conventions say
//! stale guidance has already misled a session in this repository, and an
//! unimplemented plan invites someone to implement it — in this case to wire a
//! logging framework and believe they had built the audit trail, when
//! provenance is `dr_core::provenance::Provenance` on each claim (invariant 2)
//! plus the `(source, query, date)` cache (invariant 4), and a span is neither
//! attached to a claim nor persisted.
//!
//! So this test executes the document. It is cheap, and it is the only thing
//! in the repository that reads these two files at all.

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repo root must resolve")
}

fn read(rel: &str) -> String {
    let p = repo_root().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("reading {}: {e}", p.display()))
}

/// Every `Cargo.toml` in the workspace, manifest and crates alike.
fn manifests() -> Vec<(String, String)> {
    let root = repo_root();
    let mut out = vec![("Cargo.toml".to_string(), read("Cargo.toml"))];
    let crates = root.join("crates");
    for entry in std::fs::read_dir(&crates).expect("crates/ must exist") {
        let dir = entry.expect("readable entry").path();
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file() {
            out.push((
                format!(
                    "crates/{}/Cargo.toml",
                    dir.file_name().unwrap().to_string_lossy()
                ),
                std::fs::read_to_string(&manifest).expect("readable manifest"),
            ));
        }
    }
    out
}

/// Whether any manifest declares a dependency on `tracing`.
///
/// Deliberately crude — a line mentioning `tracing` in a manifest is enough.
/// A false positive here makes the test *more* permissive, and the failure
/// this guards against is a doc claim with no dependency at all.
fn depends_on_tracing() -> Option<String> {
    manifests().into_iter().find_map(|(name, body)| {
        body.lines()
            .find(|l| {
                let l = l.trim();
                !l.starts_with('#') && l.contains("tracing")
            })
            .map(|l| format!("{name}: {}", l.trim()))
    })
}

/// The claim the two documents used to make.
fn claims_spans_are_provenance(doc: &str) -> Vec<String> {
    doc.lines()
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            low.contains("provenance trace")
                && (low.contains("span") || low.contains("tracing"))
                // The withdrawal itself names both, so exclude a line that is
                // explicitly denying the claim rather than making it.
                && !low.contains("is not the provenance trace")
                && !low.contains("not by a log")
                && !low.contains("withdraw")
                && !low.contains("previously said")
                && !low.contains("was named in this file")
        })
        .map(|l| l.trim().to_string())
        .collect()
}

#[test]
fn no_document_calls_a_span_tree_the_provenance_trace_while_tracing_is_absent() {
    let dep = depends_on_tracing();
    let mut offences = Vec::new();
    for doc in ["CLAUDE.md", "ARCHITECTURE.md"] {
        for line in claims_spans_are_provenance(&read(doc)) {
            offences.push(format!("{doc}: {line}"));
        }
    }

    if dep.is_none() {
        assert!(
            offences.is_empty(),
            "no crate depends on `tracing`, so these lines promise a mechanism that \
             does not exist (`D-051`):\n  {}",
            offences.join("\n  ")
        );
    }

    // And if someone does wire it, `D-051`'s conceptual half still stands:
    // a span is not attached to a claim and is not persisted, so provenance
    // stays in the types. Re-read that record before restoring the sentence.
    if let Some(d) = dep {
        assert!(
            offences.is_empty(),
            "`tracing` is now a dependency ({d}), which does not make a span tree the \
             provenance trace — see `D-051`. Provenance is `Provenance` on each claim \
             (invariant 2) plus the dated cache (invariant 4)."
        );
    }
}

/// The replacement claim is present, so the correction cannot be silently lost.
#[test]
fn the_docs_say_where_provenance_actually_lives() {
    let claude = read("CLAUDE.md");
    assert!(
        claude.contains("Provenance is carried by types and by the cache"),
        "`CLAUDE.md` must state where provenance lives; `D-051` replaced the span claim \
         with it and a future edit must not drop both"
    );
    let arch = read("ARCHITECTURE.md");
    assert!(
        arch.contains("The span tree is not the provenance trace"),
        "`ARCHITECTURE.md` §8's stack table must keep the correction"
    );
}

/// What `D-051` opened instead is recorded as a question, not as a plan.
#[test]
fn runtime_observability_is_an_open_question_rather_than_an_assumed_design() {
    let decisions = read("docs/decisions.md");
    assert!(
        decisions.contains("Runtime observability (OQ-21)"),
        "the real gap `D-051` found must stay open and visible"
    );
}
