//! `D-072`: a composite is a weighted mean, so a figure quoted without its
//! weight vector cannot be reproduced.
//!
//! Before this, the seven weights were a private `const` in
//! `dr_layer1::paralog`. Every composite in `CLAUDE.md`, `D-030`, `D-044` and
//! `D-047` is a share of them and no report has ever printed them. That is
//! survivable with exactly one vector and stops being survivable the moment a
//! second exists, which is what Phase 3's "trainable weights" asks for.
//!
//! These tests pin the four things that make the second vector safe: the
//! report carries the one it used, a report that does not carry one is refused
//! rather than assumed, the weight order and the dimension order are the same
//! order, and no second copy of the numbers survives in Layer 1.

use std::path::{Path, PathBuf};

use dr_layer1::paralog::{DimensionStatus, ParalogDimensions};
use dr_layer1::{Layer1Inputs, Layer1Report};
use dr_rank::{DIMENSION_NAMES, WeightVector};

fn scored(v: f64) -> DimensionStatus {
    DimensionStatus::Scored {
        score: dr_core::Confidence::new(v).unwrap(),
        summary: "fixture".into(),
        provenance: dr_core::Provenance::database(
            dr_core::provenance::DbSource::Hgnc,
            "HGNC:1",
            chrono::Utc::now(),
        ),
    }
}

fn unscored() -> DimensionStatus {
    DimensionStatus::Unscored {
        reason: "fixture".into(),
    }
}

#[test]
fn the_weight_order_and_the_dimension_order_are_the_same_order() {
    let dims = ParalogDimensions {
        sequence_similarity: scored(0.1),
        structural_similarity: scored(0.2),
        substrate_overlap: scored(0.3),
        expression_overlap: scored(0.4),
        knockout_phenotype_overlap: scored(0.5),
        published_compensation: scored(0.6),
        functional_redundancy: scored(0.7),
    };
    let names: Vec<&str> = dims.as_array().iter().map(|(n, _)| *n).collect();
    assert_eq!(names, DIMENSION_NAMES.to_vec());

    // And `scores()` preserves it, which is what makes a weight apply to the
    // dimension it was argued for rather than to its neighbour.
    let s = dims.scores();
    assert_eq!(
        s.0,
        [
            Some(0.1),
            Some(0.2),
            Some(0.3),
            Some(0.4),
            Some(0.5),
            Some(0.6),
            Some(0.7)
        ]
    );
}

#[test]
fn an_unscored_dimension_is_none_and_never_a_zero() {
    let dims = ParalogDimensions {
        sequence_similarity: scored(0.8),
        structural_similarity: unscored(),
        substrate_overlap: unscored(),
        expression_overlap: unscored(),
        knockout_phenotype_overlap: unscored(),
        published_compensation: unscored(),
        functional_redundancy: unscored(),
    };
    assert_eq!(dims.scores().0[1], None);
    let c = dims.composite_under(&WeightVector::designed());
    // 0.20 of the scale measured at 0.8: floor 0.16, ceiling 0.96.
    assert!((c.floor() - 0.16).abs() < 1e-12);
    assert!((c.ceiling() - 0.96).abs() < 1e-12);
}

#[test]
fn a_report_carries_the_vector_its_composites_are_shares_of() {
    let json = serde_json::to_value(sample_report()).unwrap();
    assert_eq!(json["weights"]["basis"], "designed");
    assert_eq!(json["weights"]["weights"][0], 0.20);
}

#[test]
fn a_report_written_before_this_vector_existed_is_refused_not_assumed() {
    // A `serde(default)` here would hand every pre-`D-072` report the designed
    // vector, which is a guess about the scale its numbers are shares of --
    // and the guess would be invisible, because a designed vector is what the
    // reader expects to see. `D-028`'s defect exactly.
    let mut json = serde_json::to_value(sample_report()).unwrap();
    json.as_object_mut().unwrap().remove("weights");
    let err = serde_json::from_value::<Layer1Report>(json).unwrap_err();
    assert!(err.to_string().contains("weights"), "{err}");
}

/// Every `.rs` file under a directory, recursively.
///
/// Recursive and asserted non-empty because a flat `read_dir` guard is
/// vacuous the day `paralog.rs` becomes `paralog/mod.rs`: it would pass having
/// read nothing, and `the_curated_flag_does_not_reach_layer_one` is the test
/// `crates/bench/src/rank_support.rs`'s `Arm::NotRecorded` rests on.
/// `crates/layer2/tests/layer1_inputs_are_threaded.rs` carries the equivalent
/// guard and these two did not.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("reading {}: {e}", dir.display()))
    {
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

fn layer1_sources() -> Vec<PathBuf> {
    let files = rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    assert!(
        files.len() >= 3 && files.iter().any(|f| f.ends_with("lib.rs")),
        "expected several Layer 1 sources including lib.rs, found {}; a scan that \
         reads nothing passes without checking anything",
        files.len()
    );
    files
}

#[test]
fn layer_one_keeps_no_second_copy_of_the_weights() {
    // `D-038`'s habit: naming an invariant does not find its violations, so
    // grep for the pattern. A seven-element `f64` array literal in Layer 1 is
    // almost certainly a weight vector that will drift from `dr_rank`'s.
    let mut offenders = Vec::new();
    for path in layer1_sources() {
        let text = std::fs::read_to_string(&path).unwrap();
        for (n, line) in text.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") {
                continue;
            }
            if line.contains("[f64; 7]") || line.contains("const WEIGHTS") {
                offenders.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "Layer 1 holds what looks like its own weight vector; the one vector is \
         `dr_rank::WeightVector`:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn withholding_the_hand_entered_measurements_does_not_reach_layer_one() {
    // Why `dr_rank::Arm::NotRecorded` is the honest arm for a paralog ranking.
    // The hand-entered anchor measurements (`D-044`, withheld from every run
    // since `D-099`) are consumed by Layer 2 and Layer 3 and not by Layer 1,
    // so the seven dimensions score identically either way and a Layer 1
    // report cannot say which arm produced it.
    //
    // If this ever fails, the withholding has started reaching Layer 1 and
    // `crates/bench/src/rank_support.rs` must stop claiming the arm is not a
    // property of a ranking.
    for path in layer1_sources() {
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("CuratedEvidence"),
            "{} now reads the curated flag; see this test's comment",
            path.display()
        );
    }
}

#[test]
fn the_cheap_path_still_has_to_name_the_scale() {
    // `Layer1Inputs::api_only` replaced `Default`. The point is that it takes
    // the vector: a caller can still ask for the API-only path in one call and
    // cannot reach it without choosing a scale.
    let w = WeightVector::designed();
    let inputs = Layer1Inputs::api_only(&w);
    assert!(inputs.computable_dimensions().is_empty());
    assert!(std::ptr::eq(inputs.weights, &w));
}

fn sample_report() -> Layer1Report {
    let case = dr_layer1::CaseInput {
        case_id: "fixture".into(),
        disease_name: "fixture".into(),
        disease_id: Some("MONDO:1".into()),
        gene_symbol: "CDKL5".into(),
        variant_hgvs: Some("NC_000023.11:g.1del".into()),
        consequence: dr_layer1::MolecularConsequence::DeletionNoTranscript,
        zygosity: dr_layer1::Zygosity::Heterozygous,
        sex: Some(dr_layer1::BiologicalSex::Female),
        age_at_onset: None,
        target_tissues: vec!["Brain_Cortex".into()],
        phenotypes_hpo: vec![],
        prior_treatments: vec![],
        current_medications_rxnorm: vec![],
    };
    let variant_assessment = dr_layer1::VariantAssessment::evaluate(&case, true);
    Layer1Report {
        case,
        disease_gene: dr_core::GeneRef::new(dr_core::Accession::ncbi_gene(6792).unwrap(), "CDKL5"),
        variant_assessment,
        verdict: dr_layer1::Layer1Verdict::Abstained {
            reason: "fixture".into(),
            dropped: vec![],
            would_change_this: vec![],
        },
        weights: WeightVector::designed(),
    }
}
