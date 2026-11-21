//! `InputSpec` is recorded with every run and read back to repeat one, so
//! what it says must be what the run used.

use dr_run::{DEFAULT_MAX_TARGETS, DEFAULT_SIGCOM_LIMIT, EvidenceArm, InputSpec, Resolved};
use std::path::{Path, PathBuf};

#[test]
fn the_layer2_configuration_is_built_from_the_spec_and_nothing_else() {
    let mut s = InputSpec::new(PathBuf::new(), "./.dr-cache", EvidenceArm::BlindTest);
    s.max_targets = 5;
    s.sigcom_limit = 7;
    let c = dr_run::layer2_config(&s);
    assert_eq!((c.max_targets, c.sigcom_limit), (5, 7));
    assert_eq!(c.curated, dr_core::evidence::CuratedEvidence::Withheld);
    assert_eq!(EvidenceArm::AllHeld.arm(), dr_rank::Arm::Curated);
    assert_eq!(EvidenceArm::BlindTest.label(), "blind test");
}

#[test]
fn a_spec_round_trips_and_an_older_shape_is_refused_not_guessed() {
    let mut s = InputSpec::new("/w", ".dr-cache", EvidenceArm::AllHeld);
    s.ema = Some("data/ema/ema_medicines.xlsx".into());
    s.transfer_threshold = Some(0.6);
    assert_eq!(InputSpec::from_json(&s.to_json()).unwrap(), s);
    // A field missing from a recorded spec is not read as "not used".
    assert!(InputSpec::from_json(r#"{"workspace":"/w"}"#).is_err());
}

#[test]
fn paths_resolve_from_the_workspace_and_an_empty_workspace_is_the_current_folder() {
    let ws = InputSpec::new("/w", ".dr-cache", EvidenceArm::AllHeld);
    assert_eq!(ws.cache_dir(), Path::new("/w").join(".dr-cache"));
    assert_eq!(ws.run_root(), PathBuf::from("/w"));
    let cli = InputSpec::new(PathBuf::new(), "./.dr-cache", EvidenceArm::AllHeld);
    assert_eq!(cli.cache_dir(), PathBuf::from("./.dr-cache"));
    assert_eq!(cli.run_root(), PathBuf::from("."));
    let abs = std::env::temp_dir();
    assert_eq!(ws.resolve_path(&abs), abs);
}

#[test]
fn the_equivalent_command_names_every_input_and_only_non_default_limits() {
    let mut s = InputSpec::new("/w", ".dr-cache", EvidenceArm::BlindTest);
    s.redundancy = Some("data/screen.tsv".into());
    s.structures = Some("my structures".into());
    s.transfer_threshold = Some(0.5);
    let c = s.equivalent_command(
        Path::new("cases/x.yaml"),
        Some(Path::new(".dr-console/e.sqlite")),
    );
    assert!(c.starts_with("dr --cache .dr-cache"));
    assert!(c.contains("--redundancy data/screen.tsv"));
    assert!(
        c.contains("--structures \"my structures\""),
        "a path with a space is quoted: {c}"
    );
    assert!(c.contains("--transfer-threshold 0.5"));
    assert!(c.contains("--no-curated"));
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

#[test]
fn a_missing_input_file_fails_loading_and_names_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = InputSpec::new(dir.path(), ".dr-cache", EvidenceArm::AllHeld);
    s.ema = Some("nope.xlsx".into());
    let e = format!("{:#}", Resolved::load(&s).err().unwrap());
    assert!(
        e.contains("loading EMA medicines report") && e.contains("nope.xlsx"),
        "{e}"
    );
    s.ema = None;
    s.transfer_threshold = Some(2.0);
    assert!(
        Resolved::load(&s).is_err(),
        "an out-of-range threshold is refused"
    );
    s.transfer_threshold = None;
    let r = Resolved::load(&s).unwrap();
    assert!(r.weights.is_designed());
    assert!(r.notes.is_empty());
}
