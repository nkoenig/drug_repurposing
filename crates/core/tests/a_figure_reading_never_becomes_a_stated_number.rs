//! Invariant 2 for the figure tier (`D-068`): a number a model read off a
//! chart never becomes a number the paper states.
//!
//! The type has no transition, so this guards the places a transition could
//! be written by hand: a `From` impl into `Provenance`, and the two modules
//! that handle figure readings constructing a `Primary` provenance.

use std::path::{Path, PathBuf};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            rust_sources(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// The source with `#[cfg(test)]` modules and comments removed, which is
/// what ships.
fn shipped(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let body = text.split("#[cfg(test)]").next().unwrap_or("").to_string();
    body.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn nothing_converts_into_a_provenance_by_from() {
    let mut files = Vec::new();
    for c in [
        "core", "sources", "layer1", "layer2", "layer3", "bench", "cli",
    ] {
        rust_sources(&workspace().join("crates").join(c).join("src"), &mut files);
    }
    assert!(files.len() > 20, "found only {} source files", files.len());
    for f in &files {
        let s = shipped(f);
        assert!(
            !s.contains("for Provenance") || !s.contains("impl From<"),
            "{} implements a conversion into Provenance",
            f.display()
        );
    }
}

#[test]
fn the_figure_modules_never_build_a_primary_provenance() {
    for f in [
        "crates/layer2/src/figure.rs",
        "crates/sources/src/figures.rs",
    ] {
        let s = shipped(&workspace().join(f));
        assert!(!s.is_empty(), "{f} is missing");
        for banned in [
            "Provenance::primary",
            "Provenance::Primary",
            "EvidenceTier::Primary",
        ] {
            assert!(!s.contains(banned), "{f} contains {banned}");
        }
    }
    // And the one place that builds the figure tier is the trust-gated one.
    let figure = shipped(&workspace().join("crates/layer2/src/figure.rs"));
    assert_eq!(figure.matches("Provenance::figure_reading(").count(), 1);
}
