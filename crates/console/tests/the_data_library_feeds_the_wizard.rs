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
    h.state_mut().wizard.evidence.cells.choice = Choice::Use;
    settle(&mut h);
    h.get_by_label("any name at all.dat").click();
    settle(&mut h);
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

    // The wizard offers it as the person's own measurements, unticked.
    h.get_by_label("Back to the run wizard").click();
    h.state_mut().wizard.workspace = Some(Workspace::new(project.path()));
    h.state_mut().wizard.step = Step::Evidence;
    settle(&mut h);
    assert!(has(&h, "YOUR OWN COMPOUND MEASUREMENTS"));
    assert!(has(&h, "ON TRIAL"));
    assert!(h.state().wizard.evidence.measurements.is_empty());
    h.get_by_label("screen.csv").click();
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
                && e.source.as_ref().unwrap().name == "Example screen")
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
