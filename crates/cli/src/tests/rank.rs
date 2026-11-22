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
    assert!(
        out.contains("designed (hand-set; `D-072`, `OQ-33`)"),
        "{out}"
    );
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
        r#"{"weights":[0.7,0.05,0.05,0.05,0.05,0.05,0.05],"basis":"designed"}"#,
    )
    .unwrap();
    let err = e
        .err(&["--weights", path.to_str().unwrap(), "rank", "weights"])
        .await;
    assert!(err.contains("not the designed ones"), "{err}");

    // And a file cannot switch a dimension off: a scored dimension under zero
    // weight makes `composite_under` report `NothingMeasured`, which Layer 1
    // renders as "no dimension scored" for a candidate that measured one.
    let zeroed = e.root.join("zeroed.json");
    std::fs::write(
        &zeroed,
        r#"{"weights":[0.9,0.0,0.0,0.1,0.0,0.0,0.0],"basis":"fitted",
            "fitted_on":"2026-11-16","labeled_set":"x","arm":"blinded",
            "train_rankings":6,"held_out_rankings":6,"train_loss":0.1,
            "held_out_loss":0.2,"designed_train_loss":0.3,
            "designed_held_out_loss":0.4,"train_pairs":30,"held_out_pairs":28,
            "coverage_fitting":0.0}"#,
    )
    .unwrap();
    let err = e
        .err(&["--weights", zeroed.to_str().unwrap(), "rank", "weights"])
        .await;
    assert!(err.contains("under the"), "{err}");

    // A legal reweighting, declaring where it came from, loads -- and every
    // machine-readable report then prints that declaration, including the
    // designed baseline the fit has to beat and the pairs it was scored over.
    let honest = e.root.join("fitted.json");
    std::fs::write(
        &honest,
        r#"{"weights":[0.50,0.08,0.08,0.10,0.08,0.08,0.08],"basis":"fitted",
            "fitted_on":"2026-11-16","labeled_set":"fixture","arm":"blinded",
            "train_rankings":6,"held_out_rankings":6,"train_loss":0.1,
            "held_out_loss":0.2,"designed_train_loss":0.3,
            "designed_held_out_loss":0.4,"train_pairs":30,"held_out_pairs":28,
            "coverage_fitting":0.0}"#,
    )
    .unwrap();
    let out = e
        .ok(&["--weights", honest.to_str().unwrap(), "rank", "weights"])
        .await;
    assert!(out.contains("fitted 2026-11-16 on fixture"), "{out}");
    assert!(out.contains("blinded arm"), "{out}");
    assert!(
        out.contains("held-out loss 0.2000 over 28 pair(s) against designed 0.4000"),
        "a loss with no baseline and no pair count is not a figure: {out}"
    );
    assert!(out.contains("coverage fitting +0.0000"), "{out}");
}

#[tokio::test]
async fn a_missing_or_unparseable_weight_file_fails_rather_than_falling_back() {
    let e = env();
    let err = e
        .err(&["--weights", "/nonexistent/weights.json", "rank", "weights"])
        .await;
    assert!(err.contains("loading the weights"), "{err}");

    let bad = e.root.join("bad.json");
    std::fs::write(&bad, "{ not json").unwrap();
    let err = e
        .err(&["--weights", bad.to_str().unwrap(), "rank", "weights"])
        .await;
    assert!(
        err.contains("looks like a weight vector but could not be read"),
        "{err}"
    );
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
    // Circularity is measured against the report, so with no ranking run
    // nothing is claimed either way (`D-023`). It used to print "circular: 2"
    // off a hand-set YAML boolean that nothing checked -- and that boolean was
    // wrong on BM-001.
    assert!(!out.contains("circular:"), "{out}");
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

/// A labeled set naming `genes`, each with the same paralog answer, so a
/// repeated gene symbol is what differs between fixtures.
fn set_naming(genes: &[&str], answer: &str) -> String {
    let mut y = String::from("description: fixture\nentries:\n");
    for (i, g) in genes.iter().enumerate() {
        y.push_str(&format!(
            "  - entry_id: BM-{i}\n    \
             disease: {{ mondo_id: \"MONDO:{i}\", name: D{i} }}\n    \
             causal_gene_symbol: {g}\n    \
             case: {{ case: unavailable, reason: fixture }}\n    \
             labels: []\n    unscorable_reason: fixture\n    \
             paralog_answer:\n      symbol: {answer}\n      basis: fixture\n      \
             provenance:\n        kind: database\n        source: hgnc\n        \
             accession: \"HGNC:1\"\n        queried: \"2026-11-16T00:00:00Z\"\n"
        ));
    }
    y
}

#[test]
fn one_run_of_one_gene_is_one_informative_ranking_however_many_entries_name_it() {
    // `bench/labeled_set_matrix.yaml` carries IDUA three times and MECP2
    // twice, and reports are matched to entries by gene symbol, so one Layer 1
    // run arrived as three independent constraints toward the bar of twelve.
    // The bar exists to require curated answers; duplicating a gene must not
    // clear it.
    let set =
        dr_bench::labels::LabeledSet::from_yaml_str(&set_naming(&["IDUA", "idua", "IDUA"], "GOOD"))
            .unwrap();
    let report = synthetic_report("IDUA", "GOOD", "BAD");
    let s = dr_bench::rank_support::measure(
        &set,
        "fixture.yaml",
        dr_rank::Arm::NotRecorded,
        std::slice::from_ref(&report),
    );

    assert_eq!(s.reports_supplied, 1);
    // Counts reports, not entries that found one. This read 3.
    assert_eq!(s.reports_matched, 1);
    assert_eq!(s.support.entries, 3);
    assert_eq!(s.support.informative, 1, "{:?}", s.labels);
    assert_eq!(s.support.shares_a_causal_gene, 2);
    assert_eq!(s.rankings().len(), 1);
    assert!(!s.sufficiency.is_sufficient());
}

#[test]
fn a_supplied_report_no_entry_asked_for_is_named_rather_than_dropped() {
    let set =
        dr_bench::labels::LabeledSet::from_yaml_str(&set_naming(&["CDKL5"], "CDKL2")).unwrap();
    let report = synthetic_report("IDUA", "GOOD", "BAD");
    let s = dr_bench::rank_support::measure(
        &set,
        "fixture.yaml",
        dr_rank::Arm::NotRecorded,
        std::slice::from_ref(&report),
    );
    assert_eq!(s.reports_matched, 0);
    assert_eq!(s.reports_unmatched, vec!["IDUA".to_string()]);
}

#[test]
fn circularity_is_measured_against_the_report_and_not_read_from_the_labeled_set() {
    // The flag this replaced was hand-set in the YAML and read straight
    // through, so it could not disagree with the dimensions it was about --
    // and on one of the two real answers it did.
    let set = dr_bench::labels::LabeledSet::from_yaml_str(&set_naming(&["CDKL5"], "GOOD")).unwrap();
    let report = synthetic_report("CDKL5", "GOOD", "BAD");
    let s = dr_bench::rank_support::measure(
        &set,
        "fixture.yaml",
        dr_rank::Arm::NotRecorded,
        std::slice::from_ref(&report),
    );
    // `set_naming` cites the answer to HGNC, and every dimension in
    // `synthetic_report` is cited to HGNC too -- but a database citation is not
    // a shared *paper*, so nothing is circular and the answer is measured
    // independent rather than left unexamined.
    assert_eq!(s.support.informative, 1);
    assert!(s.answers_sharing_a_source.is_empty());
    assert!(
        s.answers_with_an_independent_source.is_empty(),
        "a database-cited answer carries no PMID to compare"
    );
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
