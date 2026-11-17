//! `dr rank ...` end to end, offline (`D-072`).
//!
//! Three things are worth testing through the CLI rather than through
//! `dr_rank`'s own unit tests. A weight vector loaded from a file goes through
//! the constructor's checks, so a hand-written re-weighting cannot arrive
//! wearing the designed vector's label. The support command's arithmetic is
//! reported to the reader, not just computed. And a fit refuses in a way that
//! names the shortfall, because "refused" with no number is the shape of
//! report this repository keeps finding wrong.

use super::harness::{Offline, repo_path};

fn env() -> Offline {
    Offline::new("rank")
}

#[tokio::test]
async fn weights_prints_the_vector_every_composite_is_a_share_of() {
    let out = env().ok(&["rank", "weights"]).await;
    assert!(out.contains("designed (ARCHITECTURE.md §3.1b)"), "{out}");
    assert!(out.contains("0.200  sequence_similarity"), "{out}");
    assert!(out.contains("1.000  total"), "{out}");

    let json = env().ok(&["rank", "weights", "--format", "json"]).await;
    let v: dr_rank::WeightVector = serde_json::from_str(&json).unwrap();
    assert_eq!(v, dr_rank::WeightVector::designed());
}

#[tokio::test]
async fn a_hand_written_reweighting_cannot_borrow_the_designed_label() {
    let e = env();
    let path = e.root.join("forged.json");
    std::fs::write(
        &path,
        r#"{"weights":[0.9,0.0,0.0,0.1,0.0,0.0,0.0],"basis":"designed"}"#,
    )
    .unwrap();
    let err = e
        .err(&["--weights", path.to_str().unwrap(), "rank", "weights"])
        .await;
    assert!(err.contains("not the designed ones"), "{err}");

    // The same numbers, declaring where they came from, load -- and every
    // report then prints that declaration.
    let honest = e.root.join("fitted.json");
    std::fs::write(
        &honest,
        r#"{"weights":[0.9,0.0,0.0,0.1,0.0,0.0,0.0],"basis":"fitted",
            "fitted_on":"2026-11-16","labeled_set":"fixture","arm":"blinded",
            "train_rankings":6,"held_out_rankings":6,"train_loss":0.1,
            "held_out_loss":0.2,"coverage_fitting":0.0}"#,
    )
    .unwrap();
    let out = e
        .ok(&["--weights", honest.to_str().unwrap(), "rank", "weights"])
        .await;
    assert!(out.contains("fitted 2026-11-16 on fixture"), "{out}");
    assert!(out.contains("blinded arm"), "{out}");
}

#[tokio::test]
async fn a_missing_or_unparseable_weight_file_fails_rather_than_falling_back() {
    let e = env();
    let err = e
        .err(&["--weights", "/nonexistent/weights.json", "rank", "weights"])
        .await;
    assert!(err.contains("reading weight vector"), "{err}");

    let bad = e.root.join("bad.json");
    std::fs::write(&bad, "{ not json").unwrap();
    let err = e
        .err(&["--weights", bad.to_str().unwrap(), "rank", "weights"])
        .await;
    assert!(err.contains("parsing weight vector"), "{err}");
}

#[tokio::test]
async fn support_counts_the_population_that_can_move_a_weight() {
    let set = repo_path("bench/labeled_set_matrix.yaml");
    let out = env()
        .ok(&["rank", "support", "--labeled-set", set.to_str().unwrap()])
        .await;
    assert!(out.contains("entries                    32"), "{out}");
    assert!(out.contains("INFORMATIVE               0"), "{out}");
    assert!(out.contains("short by 12"), "{out}");

    let json = env()
        .ok(&[
            "rank",
            "support",
            "--labeled-set",
            set.to_str().unwrap(),
            "--format",
            "json",
        ])
        .await;
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["support"]["no_answer"], 32);
    assert_eq!(v["sufficiency"]["required"], 12);
}

#[tokio::test]
async fn support_names_each_entry_and_the_circular_answers() {
    let set = repo_path("bench/labeled_set.yaml");
    let out = env()
        .ok(&[
            "rank",
            "support",
            "--labeled-set",
            set.to_str().unwrap(),
            "--verbose",
        ])
        .await;
    assert!(out.contains("BM-001     ADSS2: no ranking run"), "{out}");
    assert!(out.contains("BM-002     CDKL2: no ranking run"), "{out}");
    assert!(
        out.contains("circular: 2 answer(s)"),
        "the answers rest on a paper that also feeds a scored dimension: {out}"
    );
}

#[tokio::test]
async fn a_fit_refuses_and_says_by_how_much() {
    let set = repo_path("bench/labeled_set.yaml");
    let out = env()
        .ok(&["rank", "fit", "--labeled-set", set.to_str().unwrap()])
        .await;
    assert!(out.contains("FIT REFUSED  [insufficient_labels]"), "{out}");
    assert!(
        out.contains("0 informative ranking(s) for 6 free parameters"),
        "{out}"
    );
    assert!(out.contains("so 12 more"), "{out}");
}

#[tokio::test]
async fn a_layer_one_report_from_before_the_vector_existed_is_refused() {
    // The support command reads recorded runs. One written by a pre-`D-072`
    // build has no `weights`, so the scale its composites are shares of is
    // unknown, and scoring it under the designed vector would be a guess.
    let e = env();
    let path = e.root.join("old_layer1.json");
    std::fs::write(&path, r#"{"case":{},"verdict":{"verdict":"abstained"}}"#).unwrap();
    let set = repo_path("bench/labeled_set.yaml");
    let err = e
        .err(&[
            "rank",
            "support",
            "--labeled-set",
            set.to_str().unwrap(),
            "--layer1",
            path.to_str().unwrap(),
        ])
        .await;
    assert!(err.contains("parsing Layer 1 report"), "{err}");

    let err = e
        .err(&[
            "rank",
            "support",
            "--labeled-set",
            set.to_str().unwrap(),
            "--layer1",
            "/nonexistent/l1.json",
        ])
        .await;
    assert!(err.contains("reading Layer 1 report"), "{err}");
}

/// A Layer 1 report whose ranking puts `answer` and `rival` on dimensions 1
/// and 7, mirrored, so the designed vector orders them the wrong way round and
/// only a reweighting toward dimension 7 can fix it.
fn synthetic_report(gene: &str, answer: &str, rival: &str) -> dr_layer1::Layer1Report {
    use dr_core::{Accession, ClaimType, Confidence, Direction, Evidence, EvidenceId, GeneRef};
    use dr_layer1::paralog::{DimensionStatus, ParalogDimensions};
    use dr_layer1::{
        BiologicalSex, CaseInput, CeilingAssessment, Layer1Report, Layer1Verdict,
        MolecularConsequence, TargetCandidate, TargetRole, VariantAssessment, Zygosity,
    };

    let prov = dr_core::Provenance::database(
        dr_core::provenance::DbSource::Hgnc,
        "HGNC:1",
        chrono::Utc::now(),
    );
    let scored = |v: f64| DimensionStatus::Scored {
        score: Confidence::new(v).unwrap(),
        summary: "synthetic".into(),
        provenance: prov.clone(),
    };
    let dims = |d1: f64, d7: f64| ParalogDimensions {
        sequence_similarity: scored(d1),
        structural_similarity: scored(0.5),
        substrate_overlap: scored(0.5),
        expression_overlap: scored(0.5),
        knockout_phenotype_overlap: scored(0.5),
        published_compensation: scored(0.5),
        functional_redundancy: scored(d7),
    };
    let candidate = |symbol: &str, ncbi: u32, d: ParalogDimensions| TargetCandidate {
        target: GeneRef::new(Accession::ncbi_gene(ncbi).unwrap(), symbol),
        role: TargetRole::CompensatingParalog,
        direction: Direction::Up,
        composite_score: 0.5,
        composite: dr_layer1::CompositeScore::measured(0.5, 1.0).unwrap(),
        scored_dimensions: 7,
        rationale: "synthetic".into(),
        slot1_evidence: Evidence {
            id: EvidenceId::new("ev-1").unwrap(),
            claim: ClaimType::ParalogOf,
            subject: symbol.into(),
            object: gene.into(),
            provenance: prov.clone(),
            confidence: Confidence::new(0.5).unwrap(),
            statement: "synthetic".into(),
        },
        ceiling: CeilingAssessment {
            risk_tier: dr_core::RiskTier::Low,
            flags: vec![],
        },
        dimensions: Some(d),
        abundance: dr_layer1::ParalogAbundance::NotMeasured {
            reason: "synthetic".into(),
        },
        class: dr_core::GeneClass::Unclassified,
        class_source: None,
    };

    let case = CaseInput {
        case_id: format!("{gene}_synthetic"),
        disease_name: "synthetic".into(),
        disease_id: None,
        gene_symbol: gene.into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::DeletionNoTranscript,
        zygosity: Zygosity::Heterozygous,
        sex: Some(BiologicalSex::Female),
        target_tissues: vec!["Brain_Cortex".into()],
        phenotypes_hpo: vec![],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    };
    let variant_assessment = VariantAssessment::evaluate(&case, true);
    Layer1Report {
        weights: dr_rank::WeightVector::designed(),
        case,
        disease_gene: GeneRef::new(Accession::ncbi_gene(6792).unwrap(), gene),
        variant_assessment,
        verdict: Layer1Verdict::Targets {
            candidates: vec![
                candidate(answer, 8999, dims(0.30, 0.95)),
                candidate(rival, 8814, dims(0.95, 0.30)),
            ],
            dropped: vec![],
        },
    }
}

#[tokio::test]
async fn a_set_that_clears_the_bar_fits_writes_and_loads_back() {
    // The whole Phase 3 loop over twelve synthetic rankings, which is the only
    // way to exercise it: this repository's labeled sets carry one. Each
    // ranking mirrors its answer and its rival on dimensions 1 and 7, so the
    // designed vector orders every one of them wrong and only a reweighting
    // toward dimension 7 fixes it.
    let e = env();
    let mut entries = String::from("description: synthetic\nentries:\n");
    let mut args: Vec<String> = Vec::new();
    for i in 0..12 {
        let gene = format!("GENE{i:02}");
        let report = synthetic_report(&gene, "ANSWER", "RIVAL");
        let path = e.root.join(format!("l1_{i:02}.json"));
        std::fs::write(&path, serde_json::to_string(&report).unwrap()).unwrap();
        args.push("--layer1".into());
        args.push(path.to_str().unwrap().to_string());
        entries.push_str(&format!(
            "  - entry_id: E{i:02}\n\
             \x20   disease: {{ mondo_id: \"MONDO:{i}\", name: synthetic }}\n\
             \x20   causal_gene_symbol: {gene}\n\
             \x20   case: {{ case: unavailable, reason: synthetic }}\n\
             \x20   labels: []\n\
             \x20   unscorable_reason: synthetic\n\
             \x20   paralog_answer:\n\
             \x20     symbol: ANSWER\n\
             \x20     basis: synthetic\n\
             \x20     provenance:\n\
             \x20       kind: database\n\
             \x20       source: hgnc\n\
             \x20       accession: \"HGNC:1\"\n\
             \x20       queried: \"2026-11-16T00:00:00Z\"\n"
        ));
    }
    let set = e.root.join("synthetic_set.yaml");
    std::fs::write(&set, entries).unwrap();
    let fitted = e.root.join("fitted.json");

    let mut argv: Vec<String> = vec![
        "rank".into(),
        "fit".into(),
        "--labeled-set".into(),
        set.to_str().unwrap().into(),
        "--out".into(),
        fitted.to_str().unwrap().into(),
    ];
    argv.extend(args);
    let refs: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
    let out = e.ok(&refs).await;

    assert!(out.contains("INFORMATIVE              12"), "{out}");
    assert!(out.contains("FIT  fitted "), "{out}");
    assert!(
        out.contains("held out 0.0000 (designed 1.0000)"),
        "the designed vector gets every pair wrong and the fit gets them all \
         right, held out: {out}"
    );
    assert!(
        out.contains("coverage fitting    +0.0000"),
        "every dimension is scored on both candidates, so none of the fit is coverage: {out}"
    );
    assert!(out.contains("written to"), "{out}");

    // And the file loads back as a vector that says where it came from, which
    // every report then prints.
    let back = e
        .ok(&["--weights", fitted.to_str().unwrap(), "rank", "weights"])
        .await;
    assert!(back.contains("fitted "), "{back}");
    assert!(back.contains("of the scale moved"), "{back}");
    let v: dr_rank::WeightVector =
        serde_json::from_str(&std::fs::read_to_string(&fitted).unwrap()).unwrap();
    assert!(!v.is_designed());
    assert!(v.weights()[6] > v.weights()[0], "{:?}", v.weights());
}
