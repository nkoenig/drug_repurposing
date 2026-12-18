//! The Data screen and the wizard's use of it. A project folder holds no
//! data files; what a run can be given is whatever is in the data library,
//! wherever those files are kept.

mod common;

use common::{app, harness, settle, workspace};
use dr_console::ConsoleApp;
use dr_console::app::View;
use dr_console::wizard::{Choice, Step};
use dr_console::workspace::Workspace;
use dr_core::evidence::Measurand;
use dr_core::tissue::Tissue;
use dr_run::library::Role;
use dr_run::registry::{DataLibrary, Status};
use egui_kittest::kittest::Queryable;
use std::path::Path;

fn has(h: &egui_kittest::Harness<'_, ConsoleApp>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

const CELLS: &str = "cell_id\tsample_type\nA549\ttumor\nNEU\tnormal\n";
/// Example rows, not measurements.
const SCREEN: &str = "drug,gene,fold\nExample A,CDKL2,2.0\nExample B,CDKL2,oops\n";

fn write(dir: &Path, name: &str, text: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

#[test]
fn a_known_file_is_added_by_its_contents_and_offered_to_the_wizard() {
    let project = workspace();
    let elsewhere = tempfile::tempdir().unwrap();
    let cells = write(elsewhere.path(), "any name at all.dat", CELLS);

    let mut h = harness(app(Some(project.path())));
    h.state_mut()
        .set_library(DataLibrary::open(elsewhere.path().join("library.json")).unwrap());
    h.state_mut().show_screen(View::Data);
    settle(&mut h);
    assert!(has(&h, "Nothing yet. Add the files you have"));
    assert!(has(&h, "Cell-line register"), "what is not added is named");
    assert!(
        has(&h, "The project's own measurements")
            && has(&h, "1 screen entry and 2 paper readings")
            && has(&h, "No run reads them"),
        "what ships with the app is listed, and that no run reads it"
    );

    h.state_mut().data.path = cells.display().to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);
    assert!(has(&h, "Added any name at all.dat: 2 cell lines."));
    assert!(has(&h, "GEO L1000 cell-line table"));
    assert!(has(&h, "READY"));
    assert!(
        elsewhere.path().join("library.json").is_file(),
        "the library is saved when it changes"
    );

    // The wizard offers it, and a run built from it carries its hash.
    let choices = h.state().wizard.evidence.library.clone();
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].source.role, Role::CellLineRegister);
    h.get_by_label("Back to the run wizard").click();
    h.state_mut().wizard.workspace = Some(Workspace::new(project.path()));
    h.state_mut().wizard.step = Step::Evidence;
    // The Evidence step no longer offers the built-in files (`D-097`); what
    // the wizard still has to do is carry a named file into the spec with
    // the library's hash.
    {
        let cells_row = &mut h.state_mut().wizard.evidence.cells;
        cells_row.choice = Choice::Use;
        cells_row.path = choices[0].source.path.display().to_string();
    }
    settle(&mut h);
    assert!(!has(&h, "BUILT IN"));
    let spec = h
        .state()
        .wizard
        .evidence
        .spec(&Workspace::new(project.path()));
    let source = spec.sources_in(Role::CellLineRegister).next().unwrap();
    assert_eq!(source.path, cells);
    assert!(
        source.sha256.is_some(),
        "the library's hash travels with it"
    );
    assert_eq!(spec.path_of(Role::NonUsApprovals), None);

    // Moved away, the entry says so and offers to find it.
    std::fs::rename(&cells, elsewhere.path().join("moved.dat")).unwrap();
    h.state_mut().show_screen(View::Data);
    settle(&mut h);
    h.get_by_label("Check files").click();
    settle(&mut h);
    assert!(has(&h, "FILE NOT FOUND"));
    assert!(has(&h, "Find file"));
    let id = h.state().library.entries[0].id.clone();
    h.state_mut()
        .library
        .relink(&id, &elsewhere.path().join("moved.dat"))
        .unwrap();
    assert_eq!(h.state().library.entries[0].status(), Status::Ready);

    h.get_by_label("Remove").click();
    settle(&mut h);
    assert!(h.state().library.entries.is_empty());
    assert!(
        elsewhere.path().join("moved.dat").is_file(),
        "removing an entry never deletes the file"
    );
}

#[test]
fn an_unseen_table_is_mapped_checked_and_added_on_trial() {
    let project = workspace();
    let elsewhere = tempfile::tempdir().unwrap();
    let screen = write(elsewhere.path(), "screen.csv", SCREEN);

    let mut h = harness(app(Some(project.path())));
    h.state_mut()
        .set_library(DataLibrary::open(elsewhere.path().join("library.json")).unwrap());
    h.state_mut().show_screen(View::Data);
    h.state_mut().data.path = screen.display().to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);
    assert!(has(&h, "A TABLE THE APP HAS NOT SEEN BEFORE"));
    assert!(has(&h, "with 2 rows, in no layout the app knows"));
    assert!(has(&h, "numbers and text"), "the fold column's profile");
    assert!(h.state().library.entries.is_empty(), "nothing is added yet");
    // Nothing is assumed: the check waits for every statement.
    assert!(has(&h, "Choose the column that holds the compound."));

    {
        let d = &mut h.state_mut().data.flow.as_mut().unwrap().draft;
        d.compound = Some(0);
        d.gene = Some(1);
        d.effect = Some(2);
        d.effect_unit = dr_run::table::EffectUnit::FoldChange;
    }
    settle(&mut h);
    assert!(has(&h, "Say what was measured, or choose not stated."));
    {
        let d = &mut h.state_mut().data.flow.as_mut().unwrap().draft;
        d.measurand = Some(Measurand::Transcript);
        d.cell_model = "Example neurons".into();
        d.tissues = vec![Tissue::Brain];
        d.citation = "Example screen".into();
    }
    settle(&mut h);
    h.get_by_label("Read the table this way").click();
    settle(&mut h);
    assert!(has(&h, "1 of 2 rows read. 1 skipped."));
    assert!(has(&h, "Example A changed CDKL2 to 2.00"));
    assert!(has(&h, "row 3: \"oops\" is not a number"));

    // Changing a statement withdraws the check.
    h.state_mut().data.flow.as_mut().unwrap().draft.dose = "10 uM".into();
    settle(&mut h);
    assert!(!has(&h, "Add to library"));
    h.get_by_label("Read the table this way").click();
    settle(&mut h);
    h.get_by_label("Add to library").click();
    settle(&mut h);
    assert!(has(&h, "Added screen.csv on trial"));
    let entry = &h.state().library.entries[0];
    assert!(entry.on_trial);
    assert_eq!(entry.role(), Some(Role::CompoundMeasurements));

    // The Evidence step no longer offers it (`D-097`): a run is given one
    // with `--source`, and a repeated run keeps the ones it was given. What
    // the wizard still has to do is carry such a source into the spec and
    // cite it as on trial.
    h.get_by_label("Back to the run wizard").click();
    h.state_mut().wizard.workspace = Some(Workspace::new(project.path()));
    h.state_mut().wizard.step = Step::Evidence;
    settle(&mut h);
    assert!(!has(&h, "YOUR OWN COMPOUND MEASUREMENTS"));
    assert!(h.state().wizard.evidence.measurements.is_empty());
    let theirs = h.state().library.entries[0].source_ref().unwrap();
    h.state_mut().wizard.evidence.measurements.push(theirs);
    settle(&mut h);
    let ws = Workspace::new(project.path());
    let spec = h.state().wizard.evidence.spec(&ws);
    let given: Vec<_> = spec.sources_in(Role::CompoundMeasurements).collect();
    assert_eq!(given.len(), 1);
    assert!(given[0].mapping.is_some());
    let resolved = dr_run::Resolved::load(&spec).unwrap();
    assert!(
        resolved
            .screens
            .entries
            .iter()
            .any(|e| e.compound == "Example A"
                && e.source.as_ref().unwrap().name
                    == "Example screen [supplied by the user; on trial]"),
        "a run from the wizard cites an on-trial source as on trial"
    );
}

#[test]
fn a_file_no_step_can_use_is_kept_as_held_and_never_offered() {
    let project = workspace();
    let elsewhere = tempfile::tempdir().unwrap();
    let other = write(elsewhere.path(), "abundance.csv", "sample,protein\nS1,P1\n");
    let mut h = harness(app(Some(project.path())));
    h.state_mut().show_screen(View::Data);
    h.state_mut().data.path = other.display().to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);
    h.state_mut().data.flow.as_mut().unwrap().hold_note = "protein abundance by sample".into();
    settle(&mut h);
    h.get_by_label("Keep as held").click();
    settle(&mut h);
    assert!(has(&h, "HELD, NOT USED"));
    assert!(has(&h, "protein abundance by sample"));
    assert!(h.state().wizard.evidence.library.is_empty());

    // A file that is not a table at all is refused with what it looked like.
    let prose = write(elsewhere.path(), "notes.txt", "some notes\n");
    h.state_mut().data.path = prose.display().to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);
    assert!(has(&h, "which the app cannot read as a table"));
    assert_eq!(h.state().library.entries.len(), 1);
}

#[test]
fn an_edited_file_is_refused_until_added_again_and_a_trial_can_be_ended() {
    let project = workspace();
    let elsewhere = tempfile::tempdir().unwrap();
    let cells = write(elsewhere.path(), "cells.txt", CELLS);
    let screen = write(elsewhere.path(), "screen.csv", SCREEN);
    let mut lib = DataLibrary::open(elsewhere.path().join("library.json")).unwrap();
    lib.add(&cells).unwrap();
    let mapping = dr_run::table::Mapping {
        sheet: None,
        compound: "drug".into(),
        gene: "gene".into(),
        gene_naming: dr_run::table::GeneNaming::Symbol,
        effect: "fold".into(),
        effect_unit: dr_run::table::EffectUnit::FoldChange,
        padj: None,
        measurand: Measurand::Protein,
        cell_model: "Example cells".into(),
        tissues: vec![],
        dose: None,
        timepoint: None,
        citation: "Example screen".into(),
        as_of: chrono::Utc::now(),
        proposed_by: dr_run::table::Proposer::Person,
    };
    lib.add_mapped(&screen, mapping).unwrap();

    let mut h = harness(app(Some(project.path())));
    h.state_mut().set_library(lib);
    h.state_mut().show_screen(View::Data);
    settle(&mut h);
    assert!(has(&h, "ON TRIAL"));
    assert!(has(&h, "Cited as: Example screen."));

    // Adding the same file again says so and adds nothing.
    h.state_mut().data.path = cells.display().to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);
    assert!(has(&h, "already in the library as cells.txt"));
    assert_eq!(h.state().library.entries.len(), 2);

    h.get_by_label("End trial").click();
    settle(&mut h);
    assert!(h.state().library.entries.iter().all(|e| !e.on_trial));

    // Edited where it sits: the wizard marks it, and the Data screen offers
    // to add the file as it now is.
    std::fs::write(&cells, format!("{CELLS}HT29\ttumor\n")).unwrap();
    h.get_by_label("Check files").click();
    settle(&mut h);
    assert!(has(&h, "FILE HAS CHANGED"));
    let before = h.state().library.entries[0].sha256.clone();
    h.get_by_label("Add as it is now").click();
    settle(&mut h);
    let now = h
        .state()
        .library
        .entries
        .iter()
        .find(|e| e.name == "cells.txt")
        .unwrap();
    assert_ne!(now.sha256, before);
    assert_eq!(now.summary, "3 cell lines");
    assert_eq!(now.status(), Status::Ready);

    // A mapped table added again keeps its mapping, and is on trial again.
    std::fs::write(&screen, format!("{SCREEN}Example Z,CDKL2,2.0,0.01\n")).unwrap();
    h.get_by_label("Check files").click();
    settle(&mut h);
    h.get_by_label("Add as it is now").click();
    settle(&mut h);
    assert_eq!(h.state().library.entries.len(), 2);
    let now = h
        .state()
        .library
        .entries
        .iter()
        .find(|e| e.name == "screen.csv")
        .unwrap();
    assert_eq!(now.status(), Status::Ready);
    assert!(now.on_trial);
    match &now.use_as {
        dr_run::registry::Use::Mapped { mapping } => assert_eq!(mapping.citation, "Example screen"),
        other => panic!("the mapping was lost: {other:?}"),
    }

    // `dr data` changes the library while the app is open: the screen shows
    // what is there now and does not save its own copy over it.
    let file = h.state().library.file().to_path_buf();
    let mut other = DataLibrary::open(&file).unwrap();
    let id = other.entries[0].id.clone();
    other.remove(&id).unwrap();
    other.save().unwrap();
    settle(&mut h);
    assert_eq!(h.state().library.entries.len(), 1);
}

#[test]
fn the_wizard_marks_a_moved_file_and_keeps_a_repeated_runs_own_sources() {
    let project = workspace();
    let elsewhere = tempfile::tempdir().unwrap();
    let cells = write(elsewhere.path(), "cells.txt", CELLS);
    let mut lib = DataLibrary::open(elsewhere.path().join("library.json")).unwrap();
    lib.add(&cells).unwrap();
    std::fs::remove_file(&cells).unwrap();

    let mut h = harness(app(Some(project.path())));
    h.state_mut().set_library(lib);
    h.state_mut().wizard.workspace = Some(Workspace::new(project.path()));
    h.state_mut().wizard.step = Step::Evidence;
    h.state_mut().wizard.evidence.cells.choice = Choice::Use;
    // A run being repeated named a measurement file the library does not hold.
    let mut theirs = dr_run::library::SourceRef::at(Role::CompoundMeasurements, "old/screen.yaml");
    theirs.on_trial = true;
    h.state_mut().wizard.evidence.measurements.push(theirs);
    settle(&mut h);
    // A file that moved is reported on the Data screen, which is where files
    // are kept; the Evidence step no longer lists them (`D-097`).
    assert!(!has(&h, "FILE MOVED OR CHANGED"));
    // The repeated run's own measurement source is not shown on this step
    // (`D-097`) and still reaches what the run is given; the Review step is
    // where it is listed, so it is carried and not silent.
    assert!(!has(
        &h,
        "from the run being repeated; not in your data library"
    ));
    let ws = Workspace::new(project.path());
    let spec = h.state().wizard.evidence.spec(&ws);
    assert_eq!(spec.sources_in(Role::CompoundMeasurements).count(), 1);

    // A file a repeated run named, which has moved, is the one thing the
    // step still shows for a built-in role -- without it the run is blocked
    // with no way back to the program's own copy (`D-097`).
    {
        let screen = &mut h.state_mut().wizard.evidence.redundancy;
        screen.choice = Choice::Use;
        screen.path = "gone/screen.tsv".into();
    }
    settle(&mut h);
    assert!(has(&h, "gone/screen.tsv"));
    assert!(has(&h, "FILE NOT FOUND"));
    assert!(has(&h, "named by the run being repeated"));
    h.get_by_label("Use the built-in copy").click();
    settle(&mut h);
    assert_eq!(
        h.state().wizard.evidence.redundancy.choice,
        Choice::Skip,
        "the way out puts the run back on the program's own copy"
    );
    assert!(!has(&h, "gone/screen.tsv"));

    // The paralog screen is built in and asks for nothing. The Evidence step
    // no longer lists it (`D-097`); the run is still told which dataset it
    // read, and that is what the Review step prints.
    assert!(!has(&h, "AbbVie 36K, Flister 2024"));
    assert_eq!(
        spec.instead_of_a_file(Role::ParalogScreen),
        Some("the program's own copy (AbbVie 36K, Flister 2024)")
    );
}

#[test]
fn a_workbook_sheet_is_mapped_by_name_and_a_draft_says_what_it_still_needs() {
    let book = common::repo().join("crates/cli/tests/fixtures/ema_fixture.xlsx");
    let table = dr_run::table::read_table(&book, None).unwrap();
    let mut d = dr_console::data::Draft::default();
    assert!(d.mapping(&table).unwrap_err().contains("compound"));
    d.compound = Some(0);
    assert!(d.mapping(&table).unwrap_err().contains("gene"));
    d.gene = Some(1);
    assert!(d.mapping(&table).unwrap_err().contains("fold change"));
    d.effect = Some(2);
    d.measurand = Some(Measurand::Unspecified);
    assert!(d.mapping(&table).unwrap_err().contains("cells or tissue"));
    d.cell_model = "Example cells".into();
    assert!(d.mapping(&table).unwrap_err().contains("cite"));
    d.citation = "Example".into();
    d.padj = Some(0);
    d.dose = " 10 uM ".into();
    let m = d.mapping(&table).unwrap();
    assert!(m.sheet.is_some(), "a workbook's mapping names its sheet");
    assert_eq!(m.dose.as_deref(), Some("10 uM"));
    assert_eq!(m.timepoint, None);
    assert_eq!(m.padj.as_deref(), Some(table.columns[0].as_str()));
}

#[test]
fn the_mapping_form_takes_clicks_and_says_when_nothing_can_be_read() {
    let project = workspace();
    let elsewhere = tempfile::tempdir().unwrap();
    let screen = write(elsewhere.path(), "screen.csv", SCREEN);
    let mut h = harness(app(Some(project.path())));
    // A library whose file cannot be written: the change is kept on screen
    // and the failure to save is said.
    let blocker = elsewhere.path().join("not a folder");
    h.state_mut()
        .set_library(DataLibrary::open(blocker.join("library.json")).unwrap());
    std::fs::write(&blocker, "x").unwrap();
    h.state_mut().show_screen(View::Data);

    // A file that is not there is refused with the reason.
    h.state_mut().data.path = elsewhere.path().join("absent.csv").display().to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);
    assert!(h.state().data.message.is_some());
    assert!(h.state().data.flow.is_none());

    h.state_mut().data.path = screen.display().to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);
    for label in ["Not stated", "brain", "fold change", "as an NCBI gene id"] {
        h.get_by_label(label).click();
        settle(&mut h);
    }
    assert!(has(
        &h,
        "Not stated: the rows are kept and cannot fill Slot 2."
    ));
    {
        let d = &h.state().data.flow.as_ref().unwrap().draft;
        assert_eq!(d.measurand, Some(Measurand::Unspecified));
        assert_eq!(d.tissues, [Tissue::Brain]);
        assert_eq!(d.effect_unit, dr_run::table::EffectUnit::FoldChange);
    }
    h.get_by_label("brain").click();
    settle(&mut h);
    {
        let d = &mut h.state_mut().data.flow.as_mut().unwrap().draft;
        assert!(d.tissues.is_empty());
        d.compound = Some(0);
        d.gene = Some(1);
        d.effect = Some(2);
        d.cell_model = "Example cells".into();
        d.citation = "Example".into();
    }
    settle(&mut h);
    // The gene column holds symbols, so read as gene ids nothing is read.
    h.get_by_label("Read the table this way").click();
    settle(&mut h);
    assert!(has(&h, "Nothing could be read this way"));

    h.get_by_label("as a symbol").click();
    settle(&mut h);
    h.get_by_label("Read the table this way").click();
    settle(&mut h);
    h.get_by_label("Add to library").click();
    settle(&mut h);
    assert_eq!(h.state().library.entries.len(), 1, "kept for this session");
    assert!(has(&h, "The data library could not be saved"));

    // Cancel closes the steps without adding.
    h.state_mut().data.path = write(elsewhere.path(), "t2.csv", "a,b\n1,2\n")
        .display()
        .to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);
    h.get_by_label("Cancel").click();
    settle(&mut h);
    assert!(h.state().data.flow.is_none());
    assert_eq!(h.state().library.entries.len(), 1);
}

fn proposal(
    table: &dr_run::table::Table,
    sharing: dr_run::review::Sharing,
) -> dr_run::review::Proposal {
    use dr_run::review::{self, RawProposal};
    let raw = RawProposal {
        fits: true,
        reason: "Rows pair a compound with a gene and a fold change.".into(),
        compound_column: "drug".into(),
        gene_column: "gene".into(),
        gene_naming: "symbol".into(),
        effect_column: "fold".into(),
        effect_unit: "fold_change".into(),
        padj_column: "padj".into(),
        measurand: "transcript".into(),
        // Outside knowledge: nothing shown says RNA.
        measurand_basis: "RNA-seq".into(),
        cell_model: "CDKL2".into(),
        cell_model_basis: "CDKL2".into(),
        tissues: vec![],
        tissues_basis: String::new(),
        dose: String::new(),
        dose_basis: String::new(),
        timepoint: String::new(),
        timepoint_basis: String::new(),
    };
    let reader = dr_sources::reader::ReaderModel::new(
        dr_sources::reader::Provider::ClaudeCode,
        "claude-haiku-5-5",
    );
    review::check(raw, table, &dr_run::table::profile(table), &reader, sharing)
}

#[test]
fn a_model_is_shown_only_what_the_person_previewed_and_its_proposal_fills_the_form() {
    use dr_console::bg::Task;
    use dr_run::review::Sharing;
    use dr_sources::reader::{Provider, ReaderModel};

    let project = workspace();
    let elsewhere = tempfile::tempdir().unwrap();
    let screen = write(elsewhere.path(), "screen.csv", SCREEN);
    let mut h = harness(app(Some(project.path())));
    h.state_mut()
        .set_library(DataLibrary::open(elsewhere.path().join("library.json")).unwrap());
    h.state_mut().show_screen(View::Data);
    h.state_mut().data.path = screen.display().to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);

    // With no signed-in model chosen, nothing can be asked.
    h.state_mut().config.reader = None;
    settle(&mut h);
    assert!(has(&h, "Ask a model to propose this"));
    assert!(has(&h, "choose a model under Models that signs in"));
    h.state_mut().config.reader = Some(ReaderModel::new(Provider::Anthropic, "claude-opus-5-5"));
    settle(&mut h);
    assert!(
        has(&h, "choose a model under Models that signs in"),
        "an API model is not a signed-in tool"
    );

    h.state_mut().config.reader = Some(ReaderModel::new(Provider::ClaudeCode, "claude-haiku-5-5"));
    settle(&mut h);
    assert!(has(
        &h,
        "claude-code:claude-haiku-5-5 is shown a description of the table"
    ));

    // The preview is the message itself, and backing out sends nothing.
    h.get_by_label("Ask with column names only").click();
    settle(&mut h);
    assert!(has(&h, "This is everything the model will be shown"));
    assert!(has(&h, "No cell value is shown"));
    assert!(!has(&h, "Example A\tCDKL2"));
    h.get_by_label("Do not send").click();
    settle(&mut h);
    assert!(!has(&h, "This is everything the model will be shown"));
    h.get_by_label("Ask with sample rows").click();
    settle(&mut h);
    assert!(has(&h, "Example A\tCDKL2\t2.0"));
    {
        let flow = h.state().data.flow.as_ref().unwrap();
        assert!(flow.asking.is_none() && flow.proposal.is_none());
    }

    // An answer arrives: what the table bears out goes into the form.
    {
        let flow = h.state_mut().data.flow.as_mut().unwrap();
        flow.preview = None;
        let p = proposal(&flow.table, Sharing::SampleRows);
        flow.asking = Some(Task::ready(Ok(p)));
    }
    settle(&mut h);
    assert!(has(&h, "The model's proposal is in the form below"));
    assert!(has(
        &h,
        "Its reason: Rows pair a compound with a gene and a fold change."
    ));
    assert!(has(
        &h,
        "Cells or tissue rests on this text in the table: CDKL2"
    ));
    assert!(has(
        &h,
        "Not used: adjusted p-value column \"padj\": the table has no column with that name"
    ));
    assert!(has(
        &h,
        "Not used: what was measured: the text it rests on, \"RNA-seq\""
    ));
    {
        let flow = h.state().data.flow.as_ref().unwrap();
        let d = &flow.draft;
        assert_eq!(
            (d.compound, d.gene, d.effect, d.padj),
            (Some(0), Some(1), Some(2), None)
        );
        assert_eq!(d.effect_unit, dr_run::table::EffectUnit::FoldChange);
        assert_eq!(d.measurand, None, "an unsupported claim is not prefilled");
        assert_eq!(d.cell_model, "CDKL2");
        assert!(flow.asking.is_none());
    }
    // The person still owes what the model could not show, and the mapping
    // records who proposed it.
    assert!(has(&h, "Say what was measured, or choose not stated."));
    {
        let flow = h.state_mut().data.flow.as_mut().unwrap();
        flow.draft.measurand = Some(Measurand::Transcript);
        flow.draft.citation = "Example screen".into();
        let m = flow.draft.mapping(&flow.table).unwrap();
        assert_eq!(
            m.proposed_by,
            dr_run::table::Proposer::Model {
                reader: "claude-code:claude-haiku-5-5".into()
            }
        );
    }
    assert!(
        h.state().library.entries.is_empty(),
        "a proposal adds nothing"
    );

    // A table the model says does not fit, and a failed question.
    {
        let flow = h.state_mut().data.flow.as_mut().unwrap();
        let mut p = proposal(&flow.table, Sharing::NamesOnly);
        p.fits = false;
        flow.draft.compound = None;
        flow.asking = Some(Task::ready(Ok(p)));
    }
    settle(&mut h);
    assert!(has(
        &h,
        "The model says this table is not compound measurements"
    ));
    assert_eq!(
        h.state().data.flow.as_ref().unwrap().draft.compound,
        None,
        "a table that does not fit fills nothing in"
    );

    // A file with no header row: names-only would send its first row.
    let bare = write(
        elsewhere.path(),
        "bare.csv",
        "Example A,CDKL2,1.0\nExample B,ADSS2,2.0\n",
    );
    h.state_mut().data.path = bare.display().to_string();
    settle(&mut h);
    h.get_by_label("Add").click();
    settle(&mut h);
    h.get_by_label("Ask with column names only").click();
    settle(&mut h);
    assert!(has(&h, "nothing was sent, because the first row holds"));
    assert!(!has(&h, "This is everything the model will be shown"));
    {
        let flow = h.state_mut().data.flow.as_mut().unwrap();
        flow.asking = Some(Task::ready(Err("the tool is not signed in".into())));
    }
    settle(&mut h);
    assert!(has(
        &h,
        "The model gave no usable answer: the tool is not signed in."
    ));
}
