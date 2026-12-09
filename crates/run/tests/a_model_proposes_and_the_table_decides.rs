//! A model may propose how to read an unseen table (`OQ-39`). What it says
//! is kept only where the table bears it out, and it is shown no more than
//! the person allowed.

use dr_core::evidence::Measurand;
use dr_core::tissue::Tissue;
use dr_run::review::{self, Proposal, RawProposal, Sharing};
use dr_run::table::{EffectUnit, GeneNaming, profile, read_table};
use dr_sources::reader::{Provider, ReaderModel};
use std::path::{Path, PathBuf};

/// Example rows, not measurements.
const TABLE: &str = "drug,gene,log2FC_RNAseq,FDR,cells,zscore\n\
Example A,CDKL2,1.0,0.01,HepG2,2.1\n\
Example B,ADSS2,-0.5,0.20,HepG2,-0.3\n";

fn table(dir: &Path) -> dr_run::table::Table {
    let p = dir.join("t.csv");
    std::fs::write(&p, TABLE).unwrap();
    read_table(&p, None).unwrap()
}

fn raw() -> RawProposal {
    RawProposal {
        fits: true,
        reason: "One row per compound and gene with a log2 fold change.".into(),
        compound_column: "drug".into(),
        gene_column: "gene".into(),
        gene_naming: "symbol".into(),
        effect_column: "log2FC_RNAseq".into(),
        effect_unit: "log2_fold_change".into(),
        padj_column: "FDR".into(),
        measurand: "transcript".into(),
        measurand_basis: "log2FC_RNAseq".into(),
        cell_model: "HepG2".into(),
        cell_model_basis: "HepG2".into(),
        tissues: vec!["liver".into()],
        tissues_basis: "HepG2".into(),
        dose: String::new(),
        dose_basis: String::new(),
        timepoint: String::new(),
        timepoint_basis: String::new(),
    }
}

fn reader() -> ReaderModel {
    ReaderModel::new(Provider::ClaudeCode, "claude-haiku-5-5")
}

fn checked(raw: RawProposal, sharing: Sharing) -> Proposal {
    let dir = tempfile::tempdir().unwrap();
    let t = table(dir.path());
    review::check(raw, &t, &profile(&t), &reader(), sharing)
}

#[test]
fn what_the_table_bears_out_is_kept_with_the_text_it_rests_on() {
    let p = checked(raw(), Sharing::SampleRows);
    assert!(p.fits);
    assert_eq!(
        (p.compound, p.gene, p.effect, p.padj),
        (Some(0), Some(1), Some(2), Some(3))
    );
    assert_eq!(p.gene_naming, Some(GeneNaming::Symbol));
    assert_eq!(p.effect_unit, Some(EffectUnit::Log2FoldChange));
    let m = p.measurand.unwrap();
    assert_eq!(
        (m.value, m.basis.as_str()),
        (Measurand::Transcript, "log2FC_RNAseq")
    );
    assert_eq!(p.cell_model.unwrap().value, "HepG2");
    assert_eq!(p.tissues.unwrap().value, vec![Tissue::Liver]);
    assert!(p.dose.is_none() && p.timepoint.is_none());
    assert!(p.dropped.is_empty(), "{:?}", p.dropped);
    assert_eq!(p.reader, "claude-code:claude-haiku-5-5");
}

#[test]
fn a_column_the_table_lacks_and_a_claim_with_no_text_are_dropped_with_reasons() {
    let mut r = raw();
    r.compound_column = "compound_name".into();
    r.gene_naming = "ensembl".into();
    // Outside knowledge: nothing in the table says 24 h.
    r.timepoint = "24 h".into();
    r.timepoint_basis = "treated for 24 h".into();
    // A claim with no text at all.
    r.dose = "10 uM".into();
    r.tissues = vec!["liver".into(), "liver".into(), "spleenish".into()];
    let p = checked(r, Sharing::SampleRows);
    assert_eq!(p.compound, None);
    assert_eq!(p.gene_naming, None);
    assert!(p.timepoint.is_none() && p.dose.is_none());
    assert_eq!(p.tissues.unwrap().value, vec![Tissue::Liver]);
    let all = p.dropped.join("\n");
    for needle in [
        "compound column \"compound_name\": the table has no column",
        "gene naming \"ensembl\"",
        "timepoint: the text it rests on, \"treated for 24 h\", is not a column name or a cell the model was shown",
        "dose: the model gave no text",
        "tissue \"spleenish\": not a tissue category",
    ] {
        assert!(all.contains(needle), "{needle} missing from:\n{all}");
    }
}

#[test]
fn a_statistic_is_never_taken_as_the_fold_change() {
    let mut r = raw();
    r.effect_column = "zscore".into();
    r.effect_unit = "not_a_fold_change".into();
    let p = checked(r, Sharing::SampleRows);
    assert_eq!((p.effect, p.effect_unit), (None, None));
    assert!(p.dropped[0].contains("\"zscore\": the model says it is not a fold change"));

    let mut r = raw();
    r.effect_unit = "z".into();
    let p = checked(r, Sharing::SampleRows);
    assert_eq!((p.effect, p.effect_unit), (None, None));
    assert!(p.dropped[0].contains("unit \"z\" is not one this software reads"));
}

#[test]
fn names_only_shows_no_cell_value_and_so_keeps_no_claim_resting_on_one() {
    let dir = tempfile::tempdir().unwrap();
    let t = table(dir.path());
    let names = review::message(&t, &profile(&t), Sharing::NamesOnly);
    for value in ["Example A", "HepG2", "CDKL2", "0.01", "2.1"] {
        assert!(!names.contains(value), "{value} leaked into:\n{names}");
    }
    assert!(names.contains("\"log2FC_RNAseq\": numbers, 2 filled, 2 distinct"));
    assert!(!names.contains("t.csv"), "the file's name is never sent");

    let rows = review::message(&t, &profile(&t), Sharing::SampleRows);
    assert!(rows.contains("Example A\tCDKL2\t1.0\t0.01\tHepG2\t2.1"));
    assert!(!rows.contains("t.csv"));

    // The same answer, checked against what was shown: the cell line was
    // not, so it is not kept. The column name was, so the measurand is.
    let p = checked(raw(), Sharing::NamesOnly);
    assert!(p.cell_model.is_none() && p.tissues.is_none());
    assert_eq!(p.measurand.unwrap().value, Measurand::Transcript);
    assert_eq!(p.dropped.len(), 2);
}

#[test]
fn only_the_first_twenty_rows_are_shown() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("long.csv");
    let mut text = String::from("drug,gene,fold\n");
    for i in 0..30 {
        text.push_str(&format!("Example {i},GENE{i},1.5\n"));
    }
    std::fs::write(&p, text).unwrap();
    let t = read_table(&p, None).unwrap();
    let shown = review::message(&t, &profile(&t), Sharing::SampleRows);
    assert!(shown.contains("The first 20 rows"));
    assert!(shown.contains("Example 19\tGENE19"));
    assert!(!shown.contains("GENE20\t") && !shown.contains("GENE29"));
}

#[cfg(unix)]
fn stand_in(dir: &Path, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("claude");
    std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[cfg(unix)]
#[tokio::test]
async fn the_signed_in_tool_is_sent_the_message_and_its_answer_is_checked() {
    let dir = tempfile::tempdir().unwrap();
    let t = table(dir.path());
    let mut answer = raw();
    answer.compound_column = "nope".into();
    let result = serde_json::json!({"type":"result","subtype":"success","is_error":false,
        "structured_output": answer})
    .to_string();
    let log = dir.path().join("sent.log");
    let tool = stand_in(
        dir.path(),
        &format!(
            "printf '%s\\n' \"$@\" > '{0}'\ncat >> '{0}'\nprintf '%s' '{result}'",
            log.display()
        ),
    );
    let p = review::propose_with(&reader(), &t, &profile(&t), Sharing::NamesOnly, Some(tool))
        .await
        .unwrap();
    assert_eq!(p.compound, None, "the answer went through the check");
    assert_eq!(p.gene, Some(1));
    assert_eq!(p.sharing, Sharing::NamesOnly);
    let sent = std::fs::read_to_string(&log).unwrap();
    assert!(sent.contains("--json-schema") && sent.contains("claude-haiku-5-5"));
    assert!(sent.contains("No cell value is shown"));
    assert!(!sent.contains("HepG2\t"), "no row was sent");
}

#[cfg(unix)]
#[tokio::test]
async fn a_tool_that_is_missing_fails_or_answers_off_schema_is_an_error_not_a_proposal() {
    let dir = tempfile::tempdir().unwrap();
    let t = table(dir.path());
    let prof = profile(&t);
    let none = review::propose_with(&reader(), &t, &prof, Sharing::NamesOnly, None)
        .await
        .unwrap_err();
    assert!(none.to_string().contains("not installed"), "{none}");

    let api = ReaderModel::new(Provider::Anthropic, "claude-opus-5-5");
    let e = review::propose_with(&api, &t, &prof, Sharing::NamesOnly, None)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("signed-in tool"), "{e}");
    // The same refusal through the entry points that look the tool up.
    let e = review::propose(&api, &t, &prof, Sharing::NamesOnly)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("signed-in tool"), "{e}");
    let e = dr_sources::reader::cli::ask(
        &api,
        &dr_sources::reader::cli::ToolQuestion {
            system: review::SYSTEM,
            schema: review::schema(),
            user: "",
            image: None,
        },
    )
    .await
    .unwrap_err();
    assert!(e.to_string().contains("signed-in tool"), "{e}");

    let off = stand_in(
        dir.path(),
        r#"cat > /dev/null; printf '%s' '{"type":"result","subtype":"success","is_error":false,"structured_output":{"fits":true}}'"#,
    );
    let e = review::propose_with(&reader(), &t, &prof, Sharing::NamesOnly, Some(off))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("expected fields"), "{e}");

    let prose = stand_in(
        dir.path(),
        r#"cat > /dev/null; printf '%s' '{"type":"result","subtype":"success","is_error":false,"result":"I think it fits"}'"#,
    );
    let e = review::propose_with(&reader(), &t, &prof, Sharing::NamesOnly, Some(prose))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("not JSON"), "{e}");
}

#[test]
fn the_schema_requires_every_field_and_allows_no_other() {
    let s = review::schema();
    let props = s["properties"].as_object().unwrap();
    assert_eq!(s["required"].as_array().unwrap().len(), props.len());
    assert_eq!(s["additionalProperties"], false);
    // Every key the answer type has, and no nullable type anywhere.
    let example = serde_json::to_value(raw()).unwrap();
    for key in example.as_object().unwrap().keys() {
        assert!(props.contains_key(key), "{key}");
    }
    assert!(!s.to_string().contains("null"));
    assert!(
        s["properties"]["effect_unit"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "not_a_fold_change")
    );
}

#[test]
fn a_basis_must_be_table_text_and_not_the_wording_around_it() {
    // Every one of these is in the message the model is sent, as wording
    // the software wrote around the table. None is a column name or a cell.
    for basis in [
        "numbers", "text", "rows", "filled", "distinct", "under", "2",
    ] {
        let mut r = raw();
        r.cell_model_basis = basis.into();
        let p = checked(r, Sharing::SampleRows);
        assert!(p.cell_model.is_none(), "{basis:?} was accepted as a basis");
    }
    // With names only, a column called "cells" does not say which cells.
    let mut r = raw();
    r.cell_model_basis = "cells".into();
    let p = checked(r, Sharing::NamesOnly);
    assert!(p.cell_model.is_none());
    assert!(
        p.dropped
            .iter()
            .any(|d| d.contains("\"HepG2\" is in no column name")),
        "{:?}",
        p.dropped
    );
    // A piece of a cell counts when it is long enough to mean something; a
    // short one must be the whole cell or column name.
    let mut r = raw();
    r.cell_model_basis = "Hep".into();
    assert!(checked(r, Sharing::SampleRows).cell_model.is_some());
    let mut r = raw();
    r.cell_model_basis = "G2".into();
    assert!(checked(r, Sharing::SampleRows).cell_model.is_none());
    let mut r = raw();
    r.tissues_basis = "FDR".into();
    assert!(checked(r, Sharing::NamesOnly).tissues.is_some());
}

#[test]
fn a_column_is_one_thing_and_the_effect_column_holds_numbers() {
    let mut r = raw();
    r.effect_column = "cells".into();
    let p = checked(r, Sharing::SampleRows);
    assert_eq!(p.effect, None);
    assert!(
        p.dropped
            .iter()
            .any(|d| d.contains("fold-change column \"cells\": it holds no numbers")),
        "{:?}",
        p.dropped
    );

    // A p-value column offered as the fold change too is `D-033`'s shape.
    let mut r = raw();
    r.padj_column = "log2FC_RNAseq".into();
    let p = checked(r, Sharing::SampleRows);
    assert_eq!((p.effect, p.padj), (Some(2), None));
    let mut r = raw();
    r.gene_column = "drug".into();
    let p = checked(r, Sharing::SampleRows);
    assert_eq!((p.compound, p.gene), (Some(0), None));
    assert!(
        p.dropped
            .iter()
            .any(|d| d.contains("already named for something else"))
    );
}

#[test]
fn a_file_with_no_header_row_is_not_shared_as_names_only() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("bare.csv");
    std::fs::write(&p, "Example A,CDKL2,1.0\nExample B,ADSS2,-0.5\n").unwrap();
    let t = read_table(&p, None).unwrap();
    let why = review::refusal(&t, Sharing::NamesOnly).unwrap();
    assert!(
        why.contains("\"1.0\"") && why.contains("row of data"),
        "{why}"
    );
    assert_eq!(review::refusal(&t, Sharing::SampleRows), None);
    assert_eq!(
        review::refusal(&table(dir.path()), Sharing::NamesOnly),
        None
    );
}
