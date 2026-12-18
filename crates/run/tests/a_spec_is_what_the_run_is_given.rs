//! `InputSpec` is recorded with every run and read back to repeat one, so
//! what it says must be what the run used.

use dr_run::library::Role;
use dr_run::{DEFAULT_MAX_TARGETS, DEFAULT_SIGCOM_LIMIT, InputSpec, Resolved};
use std::path::{Path, PathBuf};

#[test]
fn the_layer2_configuration_is_built_from_the_spec_and_nothing_else() {
    let mut s = InputSpec::new(PathBuf::new(), "./.dr-cache");
    s.max_targets = 5;
    s.sigcom_limit = 7;
    let c = dr_run::layer2_config(&s);
    assert_eq!((c.max_targets, c.sigcom_limit), (5, 7));
}

/// Every run this program records is the blinded arm (`D-099`).
///
/// Asserted where the arm is written rather than on an intermediate copy of
/// it: `Recording::begin` is the one writer, and a second field holding the
/// same fact is what `D-042` says drifts.
#[tokio::test]
async fn a_recorded_run_names_the_blinded_arm() {
    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join("evidence.sqlite");
    let spec = InputSpec::new(dir.path(), ".dr-cache");
    let rec = dr_run::Recording::begin(
        Some(&store_path),
        &spec,
        "dr layer3 run cases/cdkl5_n1.yaml".into(),
        &dr_rank::WeightVector::designed(),
    )
    .await
    .unwrap();
    rec.finish(Default::default()).await.unwrap();

    let store = dr_store::EvidenceStore::open(&store_path).await.unwrap();
    let runs = store.runs().await.unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].arm, "blinded",
        "no run holds this project's hand-entered measurements"
    );
}

#[test]
fn a_spec_round_trips_and_an_older_shape_is_refused_not_guessed() {
    let mut s = InputSpec::new("/w", ".dr-cache");
    s.set(Role::NonUsApprovals, "data/ema/ema_medicines.xlsx");
    s.transfer_threshold = Some(0.6);
    assert_eq!(InputSpec::from_json(&s.to_json()).unwrap(), s);
    // A field missing from a recorded spec is not read as "not used".
    assert!(InputSpec::from_json(r#"{"workspace":"/w"}"#).is_err());
}

/// A spec recorded before `D-099` still reads back.
///
/// Those runs recorded an `evidence` arm, and the field is gone. The console's
/// history offers to repeat any recorded run, so a spec that no longer parses
/// would make every run made before today unrepeatable -- and the failure
/// would look like a corrupt store rather than a removed field. The arm itself
/// is deliberately not recovered: there is no arm to put it in.
#[test]
fn a_spec_recorded_before_the_arm_was_removed_still_reads() {
    let before = r#"{
        "workspace": "/w",
        "cache": ".dr-cache",
        "evidence": "all_held",
        "structures": null,
        "sources": [],
        "transfer_threshold": 0.05,
        "max_targets": 3,
        "sigcom_limit": 3,
        "extract": true
    }"#;
    let spec = InputSpec::from_json(before).expect("a pre-`D-099` spec still reads");
    assert_eq!(spec.workspace, Path::new("/w"));
    assert_eq!(spec.max_targets, 3);
    assert_eq!(spec.transfer_threshold, Some(0.05));
}

#[test]
fn paths_resolve_from_the_workspace_and_an_empty_workspace_is_the_current_folder() {
    let ws = InputSpec::new("/w", ".dr-cache");
    assert_eq!(ws.cache_dir(), Path::new("/w").join(".dr-cache"));
    assert_eq!(ws.run_root(), PathBuf::from("/w"));
    let cli = InputSpec::new(PathBuf::new(), "./.dr-cache");
    assert_eq!(cli.cache_dir(), PathBuf::from("./.dr-cache"));
    assert_eq!(cli.run_root(), PathBuf::from("."));
    let abs = std::env::temp_dir();
    assert_eq!(ws.resolve_path(&abs), abs);
}

#[test]
fn the_equivalent_command_names_every_input_and_only_non_default_limits() {
    let mut s = InputSpec::new("/w", ".dr-cache");
    s.set(Role::ParalogScreen, "data/my screen.tsv");
    s.transfer_threshold = Some(0.5);
    let c = s.equivalent_command(
        Path::new("cases/x.yaml"),
        Some(Path::new(".dr-console/e.sqlite")),
    );
    assert!(c.starts_with("dr --cache .dr-cache"));
    assert!(!c.contains("--structures"), "there is no such option: {c}");
    assert!(
        c.contains("--redundancy \"data/my screen.tsv\""),
        "a path with a space is quoted: {c}"
    );
    assert!(c.contains("--transfer-threshold 0.5"));
    assert!(
        !c.contains("--no-curated"),
        "there is no such option: every run is blinded (`D-099`): {c}"
    );
    assert!(c.contains("--store .dr-console/e.sqlite"));
    assert!(c.ends_with("layer3 run cases/x.yaml"), "{c}");
    s.max_targets = DEFAULT_MAX_TARGETS + 1;
    s.sigcom_limit = DEFAULT_SIGCOM_LIMIT + 1;
    let c = s.equivalent_command(Path::new("cases/x.yaml"), None);
    assert!(
        c.contains("--max-targets 3") && c.contains("--sigcom-limit 4"),
        "{c}"
    );
}

/// A recorded run is reproduced from the command the console prints, so
/// every default that can be off has to be emitted when it was off. A run
/// recorded before `D-089`/`D-091` had none of them.
#[test]
fn the_command_for_a_run_recorded_before_these_defaults_does_not_turn_them_on() {
    let mut s = InputSpec::new("/w", ".dr-cache");
    s.built_in_paralog_screen = false;
    s.built_in_l1000 = false;
    s.fetch_ema = false;
    s.transfer_threshold = None;
    s.structure_comparison = false;
    let c = s.equivalent_command(Path::new("cases/x.yaml"), None);
    assert!(c.contains("--no-transfer-threshold"), "{c}");
    assert!(c.contains("--no-redundancy"), "{c}");
    assert!(c.contains("--no-ema"), "{c}");
    // There is no switch for this one, so the command says so rather than
    // printing a line that scores a dimension the run did not.
    assert!(c.contains("compared no structures"), "{c}");

    // A run that did have them says none of that. `new` leaves EMA to the
    // caller, so only the two it does default are checked here.
    let mut now = InputSpec::new("/w", ".dr-cache");
    now.fetch_ema = true;
    let c = now.equivalent_command(Path::new("cases/x.yaml"), None);
    for off in ["--no-redundancy", "--no-ema", "compared no structures"] {
        assert!(!c.contains(off), "{off} in {c}");
    }
}

#[test]
fn a_missing_input_file_fails_loading_and_names_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = InputSpec::new(dir.path(), ".dr-cache");
    s.set(Role::NonUsApprovals, "nope.xlsx");
    let e = format!("{:#}", Resolved::load(&s).err().unwrap());
    assert!(
        e.contains("loading the non-US approvals") && e.contains("nope.xlsx"),
        "{e}"
    );
    s.clear(Role::NonUsApprovals);
    s.transfer_threshold = Some(2.0);
    assert!(
        Resolved::load(&s).is_err(),
        "an out-of-range threshold is refused"
    );
    s.transfer_threshold = None;
    let r = Resolved::load(&s).unwrap();
    assert!(r.weights.is_designed());
    // The paralog screen and the two L1000 files are the program's own
    // unless the spec says not.
    assert!(r.l1000.is_some() && r.cells.is_some() && r.redundancy.is_some());
    assert_eq!(r.notes.len(), 3, "{:?}", r.notes);
    assert!(r.notes.iter().all(|n| n.contains("the program's own copy")));
    s.built_in_l1000 = false;
    s.built_in_paralog_screen = false;
    let r = Resolved::load(&s).unwrap();
    assert!(r.l1000.is_none() && r.cells.is_none() && r.redundancy.is_none());
    assert_eq!(r.notes.len(), 1, "{:?}", r.notes);
    assert!(r.notes[0].contains("no L1000 gene index was given"));
}

/// `D-094`: with no trust file named, the default reader reads under the
/// score the program ships for it, and the run says so. No other reader does.
#[test]
fn the_default_reader_needs_no_trust_file_and_no_other_reader_borrows_its_score() {
    use dr_layer2::extract::ReadingTrust;
    use dr_sources::reader::{Provider, ReaderModel};
    let dir = tempfile::tempdir().unwrap();
    let mut s = InputSpec::new(dir.path(), ".dr-cache");
    s.extract = true;
    s.reader = Some(ReaderModel::default_reader());
    let r = Resolved::load(&s).unwrap();
    // The score is for the llama.cpp build the program downloads, so whether
    // it applies depends on that engine being installed here. Both answers
    // have to say which they are.
    if dr_sources::local_model::engine_is_the_pinned_build() {
        assert!(r.reading_trust.admits(), "{}", r.reading_trust.label());
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("the program's own score for local:qwen3.8-27b")),
            "{:?}",
            r.notes
        );
    } else {
        assert_eq!(r.reading_trust, ReadingTrust::Unmeasured);
        assert!(
            r.notes.iter().any(|n| n.contains("is not that build")),
            "{:?}",
            r.notes
        );
    }

    s.reader = Some(ReaderModel::new(Provider::ClaudeCode, "claude-opus-5-5"));
    let r = Resolved::load(&s).unwrap();
    assert_eq!(r.reading_trust, ReadingTrust::Unmeasured);
    assert!(
        !r.notes
            .iter()
            .any(|n| n.contains("the program's own score"))
    );
}

/// `D-081`: the reader and its trust file are part of what a run is given,
/// and a score that is not this reader's is an error, never "no score".
#[test]
fn a_readers_trust_file_is_loaded_for_that_reader_only() {
    use dr_layer2::extract::{ReadingTrust, ReadingTrustScore};
    use dr_sources::reader::{Provider, ReaderModel};
    let dir = tempfile::tempdir().unwrap();
    let reader = ReaderModel::new(Provider::Google, "gemini-test");
    let score = ReadingTrustScore {
        reader: reader.clone(),
        fingerprint: dr_layer2::extract::reading_fingerprint(&reader).1,
        gold_sha256: dr_layer2::extract::GOLD_SET_SHA256.into(),
        gold_rows: 40,
        attempted: 40,
        proposed: 12,
        agreed: 8,
        agreed_on_alternate: 1,
        false_positives: 0,
        wrong_measurand: 0,
        scored_on: "2026-11-21".parse().unwrap(),
        readings_from: None,
    };
    std::fs::write(
        dir.path().join("trust.json"),
        serde_json::to_string(&score).unwrap(),
    )
    .unwrap();

    let mut s = InputSpec::new(dir.path(), ".dr-cache");
    s.extract = true;
    s.reader = Some(reader.clone());
    s.reader_trust = Some("trust.json".into());
    s.extract_max_statements = Some(5);
    let r = Resolved::load(&s).unwrap();
    assert!(r.reading_trust.admits(), "{}", r.reading_trust.label());
    assert_eq!(InputSpec::from_json(&s.to_json()).unwrap(), s);
    let cmd = s.equivalent_command(Path::new("cases/x.yaml"), None);
    assert!(
        cmd.contains(
            "--reader google:gemini-test --reader-trust trust.json --literature-max-pieces 5"
        ),
        "{cmd}"
    );

    // Another reader's score is refused, not ignored.
    s.reader = Some(ReaderModel::new(Provider::OpenAi, "gpt-test"));
    let err = Resolved::load(&s)
        .err()
        .expect("another reader's score is an error");
    assert!(format!("{err:#}").contains("google:gemini-test"), "{err:#}");

    // Without extraction the file has nothing to gate, and loading says so.
    s.extract = false;
    let r = Resolved::load(&s).unwrap();
    assert_eq!(r.reading_trust, ReadingTrust::Unmeasured);
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("--reader-trust takes effect only"))
    );

    // A run recorded before readers could be chosen read with the default.
    let mut old = InputSpec::new(dir.path(), ".dr-cache");
    old.extract = true;
    assert_eq!(old.reader(), Some(ReaderModel::scored_default()));
}

/// A spec recorded before readers could be chosen reads back with the
/// reader it actually used, its cap as not recorded (`D-023`), and as a run
/// whose readings were not gated.
#[test]
fn a_spec_recorded_before_readers_reads_back_with_what_it_used() {
    let mut s = InputSpec::new("/w", ".dr-cache");
    s.extract = true;
    let mut v: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
    let o = v.as_object_mut().unwrap();
    o.remove("reader");
    o.remove("reader_trust");
    o.remove("extract_max_statements");
    let old = InputSpec::from_json(&v.to_string()).unwrap();
    assert_eq!(old.extract_max_statements, None, "not recorded, not 3");
    assert!(old.read_before_readers_were_gated());
    assert!(
        !old.equivalent_command(std::path::Path::new("c.yaml"), None)
            .contains("--extract-max-statements")
    );
    assert_eq!(
        old.reader(),
        Some(dr_sources::reader::ReaderModel::scored_default())
    );
}
