//! `D-094`: the reader a run uses by default is the open model on this
//! computer, and the program ships the gold-set score it earned, so a
//! default run's amounts can fill Slot 2. The score is tied to the reader's
//! fingerprint: when the prompt, the schema or the model's settings change,
//! this test fails until the gold set is scored again and the new file is
//! put in `crates/layer2/trust/`.

use dr_layer2::extract::ReadingTrust;
use dr_sources::reader::{Provider, ReaderModel};

#[test]
fn the_shipped_score_is_the_default_readers_and_clears_the_bar() {
    let reader = ReaderModel::default_reader();
    assert_eq!(reader.to_string(), "local:qwen3.8-27b");
    let ReadingTrust::Measured(score) = ReadingTrust::shipped_through(&reader, true) else {
        panic!(
            "the shipped score no longer matches {reader}: run `dr --reader {reader} extract \
             score --write-trust crates/layer2/trust/local__qwen3.8-27b.json`"
        );
    };
    assert_eq!(score.reader, reader);
    assert_eq!((score.gold_rows, score.attempted), (40, 40));
    assert_eq!(
        (score.proposed, score.agreed, score.false_positives),
        (12, 11, 0)
    );
    assert_eq!(score.shortfall(), None, "it clears the bar");
}

/// The score was taken on the llama.cpp build the program downloads, so the
/// server at that path must still be that build. Without this the score is
/// pinned to a file name.
#[test]
fn another_engine_at_the_programs_own_path_does_not_borrow_the_score() {
    let reader = ReaderModel::default_reader();
    assert_eq!(
        ReadingTrust::shipped_through(&reader, false),
        ReadingTrust::Unmeasured
    );
}

#[test]
fn no_other_reader_borrows_the_shipped_score() {
    for other in [
        ReaderModel::new(Provider::Local, "another-model"),
        ReaderModel::new(Provider::ClaudeCode, "claude-opus-5-5"),
        ReaderModel::scored_default(),
    ] {
        assert_eq!(
            ReadingTrust::shipped_through(&other, true),
            ReadingTrust::Unmeasured,
            "{other}"
        );
    }
}

/// The score holds for the weights, engine build, window and thinking cap it
/// was taken under: they are in the fingerprint a score is checked against,
/// so changing one makes the shipped score stale instead of carrying it over.
#[test]
fn the_models_settings_are_in_the_fingerprint_the_score_is_checked_against() {
    let local = ReaderModel::default_reader();
    let settings = local
        .local_settings()
        .expect("the built-in model has settings");
    for key in ["weights_sha256", "engine", "context", "thinking_budget"] {
        assert!(settings.get(key).is_some(), "{key} is not in {settings}");
    }
    // The same prompt and schema under a reader with other settings, or
    // none, is another fingerprint.
    let (_, with_settings) = dr_layer2::extract::reading_fingerprint(&local);
    let unknown = ReaderModel::new(Provider::Local, "qwen3.8-27b-other");
    assert_eq!(unknown.local_settings(), None);
    let bare = dr_sources::figures::sha256_hex(
        format!(
            "{local}\n{}\n{}",
            dr_survey::read::system(),
            dr_survey::read::schema()
        )
        .as_bytes(),
    );
    assert_ne!(with_settings, bare, "the settings change the fingerprint");
}
