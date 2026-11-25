//! A table in a layout of its own becomes compound measurements only
//! through a mapping, every value comes from a row of the file, and a row
//! the mapping cannot read is reported with its reason.

use dr_core::evidence::{Levels, Measurand};
use dr_core::tissue::Tissue;
use dr_run::library::{ContentHash, Format, Role, SourceRef};
use dr_run::registry::{Added, DataLibrary, Status, Use};
use dr_run::table::{
    ColumnKind, EffectUnit, GeneNaming, Mapping, MappingError, Proposer, TableKind, apply, profile,
    read_table,
};
use dr_run::{EvidenceArm, InputSpec, Resolved};
use std::path::Path;

/// Example rows, not measurements: the numbers are made up for the test.
const SCREEN: &str = "\
cmpd_name,gene,fold,padj,plate
\"Example, compound A\",CDKL2,2.0,0.01,P1
Example compound B,ADSS2,0.5,,P1
Example compound C,CDKL2,not measured,0.2,P2
Example compound D,CDKL2,-1,0.2,P2
Example compound E,CDKL2,4,1.7,P2
,CDKL2,3,0.1,P2
";

fn mapping() -> Mapping {
    Mapping {
        sheet: None,
        compound: "cmpd_name".into(),
        gene: "gene".into(),
        gene_naming: GeneNaming::Symbol,
        effect: "fold".into(),
        effect_unit: EffectUnit::FoldChange,
        padj: Some("padj".into()),
        measurand: Measurand::Transcript,
        cell_model: "Example neurons".into(),
        tissues: vec![Tissue::Brain],
        dose: Some("10 uM".into()),
        timepoint: None,
        citation: "Example screen, unpublished".into(),
        as_of: "2026-11-22T00:00:00Z".parse().unwrap(),
        proposed_by: Proposer::Person,
    }
}

fn write(dir: &Path, name: &str, text: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

#[test]
fn the_profile_says_what_each_column_holds() {
    let dir = tempfile::tempdir().unwrap();
    let table = read_table(&write(dir.path(), "s.csv", SCREEN), None).unwrap();
    assert_eq!(table.kind, TableKind::Delimited { delimiter: ',' });
    assert_eq!(table.rows.len(), 6);
    assert_eq!(
        table.rows[0][0], "Example, compound A",
        "a quoted comma is kept"
    );
    let p = profile(&table);
    let col = |n: &str| p.columns.iter().find(|c| c.name == n).unwrap();
    assert_eq!(col("gene").kind, ColumnKind::Text);
    assert_eq!(col("gene").distinct, 2);
    assert_eq!(col("fold").kind, ColumnKind::Mixed);
    assert_eq!(col("padj").kind, ColumnKind::Number);
    assert_eq!(col("padj").filled, 5);
    assert_eq!(col("padj").range, Some((0.01, 1.7)));
    assert_eq!(col("plate").examples, ["P1", "P2"]);

    // Tabs, a byte-order mark and comment lines are all a table too.
    let tsv = "\u{feff}# exported\na\tb\n1\t2\n";
    let t = read_table(&write(dir.path(), "t.txt", tsv), None).unwrap();
    assert_eq!(t.columns, ["a", "b"]);
    assert!(read_table(&write(dir.path(), "x.txt", "just words\n"), None).is_err());
    assert!(read_table(&write(dir.path(), "d.csv", "a,a\n1,2\n"), None).is_err());
}

#[test]
fn every_entry_is_a_row_of_the_file_and_every_unread_row_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let table = read_table(&write(dir.path(), "s.csv", SCREEN), None).unwrap();
    let hash = ContentHash::of_bytes(SCREEN.as_bytes());
    let got = apply(&table, &mapping(), &hash).unwrap();

    assert_eq!(got.rows, [2, 3]);
    let a = &got.library.entries[0];
    assert_eq!(a.compound, "Example, compound A");
    assert_eq!(a.target_symbol, "CDKL2");
    assert_eq!(a.target_ncbi_gene_id, None, "the file names no accession");
    assert_eq!(a.log2_fold_change, 1.0, "a fold change of 2 is log2 1");
    assert_eq!(a.padj, Some(0.01));
    assert_eq!(a.levels, Levels::NotAvailable, "the file states no levels");
    assert_eq!(a.dataset_accession, format!("file:{}:row2", hash.short()));
    assert_eq!(
        a.source.as_ref().unwrap().name,
        "Example screen, unpublished"
    );
    assert_eq!(got.library.entries[1].log2_fold_change, -1.0);
    assert_eq!(
        got.library.entries[1].padj, None,
        "an empty cell is no value"
    );

    let why: Vec<(usize, &str)> = got
        .skipped
        .iter()
        .map(|s| (s.row, s.reason.as_str()))
        .collect();
    assert_eq!(why[0], (4, "\"not measured\" is not a number"));
    assert_eq!(why[1], (5, "a fold change of -1 is not greater than zero"));
    assert_eq!(why[2], (6, "\"1.7\" is not a p-value between 0 and 1"));
    assert_eq!(why[3], (7, "no compound"));
    assert_eq!(got.summary(), "2 measurements read, 4 rows skipped");
}

#[test]
fn a_mapping_cannot_name_a_missing_column_omit_what_it_must_state_or_read_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let table = read_table(&write(dir.path(), "s.csv", SCREEN), None).unwrap();
    let hash = ContentHash::of_bytes(SCREEN.as_bytes());
    let mut m = mapping();
    m.effect = "log2FC".into();
    assert_eq!(
        apply(&table, &m, &hash),
        Err(MappingError::NoSuchColumn("log2FC".into()))
    );
    let mut m = mapping();
    m.cell_model = " ".into();
    assert_eq!(
        apply(&table, &m, &hash),
        Err(MappingError::NotStated("cell model"))
    );
    // What is measured is not this gene's product: no row can be an effect.
    let mut m = mapping();
    m.measurand = Measurand::NotAGeneProduct("cell count".into());
    assert!(matches!(
        apply(&table, &m, &hash),
        Err(MappingError::Invalid(_))
    ));
    // A gene id column that holds symbols reads nothing.
    let mut m = mapping();
    m.gene_naming = GeneNaming::NcbiGeneId;
    assert!(matches!(
        apply(&table, &m, &hash),
        Err(MappingError::Invalid(_))
    ));
}

#[test]
fn a_run_reads_a_mapped_table_and_records_the_mapping_with_it() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "s.csv", SCREEN);
    let mut spec = InputSpec::new(dir.path(), ".dr-cache", EvidenceArm::BlindTest);
    spec.put(SourceRef::mapped("s.csv", mapping()));
    let r = Resolved::load(&spec).unwrap();
    assert_eq!(r.screens.entries.len(), 2);
    let recorded = r.recorded(&spec);
    assert_eq!(recorded.sources[0].format, Some(Format::MappedTable));
    assert_eq!(recorded.sources[0].mapping, Some(mapping()));
    assert_eq!(InputSpec::from_json(&recorded.to_json()).unwrap(), recorded);
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("2 measurements read, 4 rows skipped")),
        "{:?}",
        r.notes
    );

    // On trial, every measurement's own citation says so; once the trial
    // is ended it is cited as the person wrote it.
    let mut source = SourceRef::mapped("s.csv", mapping());
    for (on_trial, cited) in [
        (
            true,
            "Example screen, unpublished [supplied by the user; on trial]",
        ),
        (false, "Example screen, unpublished"),
    ] {
        source.on_trial = on_trial;
        let mut spec = InputSpec::new(dir.path(), ".dr-cache", EvidenceArm::BlindTest);
        spec.put(source.clone());
        let r = Resolved::load(&spec).unwrap();
        for e in &r.screens.entries {
            assert_eq!(e.source.as_ref().unwrap().name, cited);
        }
    }
}

#[test]
fn the_library_keeps_what_was_added_and_notices_a_moved_or_edited_file() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let file = d.join("lib/library.json");
    let mut lib = DataLibrary::open(&file).unwrap();
    assert!(lib.entries.is_empty(), "no file yet is an empty library");

    let cells = write(d, "cells.txt", "cell_id\tsample_type\nA549\ttumor\n");
    let Added::Entry(cells_id) = lib.add(&cells).unwrap() else {
        panic!("a known layout is added")
    };
    let screen = write(d, "s.csv", SCREEN);
    assert!(matches!(
        lib.add(&screen).unwrap(),
        Added::NeedsMapping { .. }
    ));
    let screen_id = lib.add_mapped(&screen, mapping()).unwrap();
    let other = write(d, "notes.csv", "a,b\n1,2\n");
    let held_id = lib
        .hold(
            &other,
            "a comma-separated table".into(),
            "no role fits".into(),
        )
        .unwrap();
    lib.save().unwrap();

    let mut lib = DataLibrary::open(&file).unwrap();
    assert_eq!(lib.entries.len(), 3);
    let e = lib.get(&cells_id).unwrap();
    assert_eq!(e.role(), Some(Role::CellLineRegister));
    assert!(!e.on_trial);
    assert_eq!(e.status(), Status::Ready);
    assert_eq!(e.source_ref().unwrap().sha256, Some(e.sha256.clone()));
    let s = lib.get(&screen_id).unwrap();
    assert!(s.on_trial, "a mapped table starts on trial");
    assert!(matches!(s.use_as, Use::Mapped { .. }));
    assert_eq!(s.source_ref().unwrap().mapping, Some(mapping()));
    assert!(
        s.source_ref().unwrap().on_trial,
        "and the run's record says so"
    );
    let h = lib.get(&held_id).unwrap();
    assert_eq!(
        (h.role(), h.source_ref(), h.status()),
        (None, None, Status::Held)
    );
    assert_eq!(lib.in_role(Role::CompoundMeasurements).count(), 1);

    // Moved: missing, then found again by its contents.
    let moved = d.join("elsewhere.txt");
    std::fs::rename(&cells, &moved).unwrap();
    assert_eq!(lib.get(&cells_id).unwrap().status(), Status::Missing);
    assert!(lib.relink(&cells_id, &screen).is_err(), "not the same file");
    lib.relink(&cells_id, &moved).unwrap();
    assert_eq!(lib.get(&cells_id).unwrap().status(), Status::Ready);
    // Adding the same contents again does not make a second entry.
    assert!(matches!(lib.add(&moved).unwrap(), Added::AlreadyHeld(_)));
    assert_eq!(lib.entries.len(), 3);

    // Edited: the entry says so, and a run given it is refused.
    std::fs::write(&moved, "cell_id\tsample_type\nA549\tnormal\n").unwrap();
    assert!(matches!(
        lib.get(&cells_id).unwrap().status(),
        Status::Changed { .. }
    ));
    let mut spec = InputSpec::new(d, ".dr-cache", EvidenceArm::AllHeld);
    spec.put(lib.get(&cells_id).unwrap().source_ref().unwrap());
    assert!(Resolved::load(&spec).is_err());

    lib.clear_trial(&screen_id).unwrap();
    lib.rename(&screen_id, "Example screen").unwrap();
    assert!(lib.rename(&screen_id, " ").is_err());
    assert!(lib.remove(&held_id).is_ok());
    assert!(lib.remove(&held_id).is_err());
    assert!(
        screen.is_file() && other.is_file(),
        "removing forgets, never deletes"
    );

    // A library file that cannot be read is an error, not an empty library.
    std::fs::write(&file, "{ not json").unwrap();
    assert!(DataLibrary::open(&file).is_err());
}

#[test]
fn a_workbook_a_gzipped_file_and_odd_delimiters_are_all_tables() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // A workbook: the first sheet without a name, a named one, and a wrong name.
    let book = Path::new(env!("CARGO_MANIFEST_DIR")).join("../cli/tests/fixtures/ema_fixture.xlsx");
    let t = read_table(&book, None).unwrap();
    let TableKind::Workbook { sheet, sheets } = &t.kind else {
        panic!("a workbook")
    };
    assert!(sheets.contains(sheet));
    assert!(!profile(&t).columns.is_empty());
    assert!(read_table(&book, Some(sheet)).is_ok());
    let e = read_table(&book, Some("no such sheet"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("no sheet named"), "{e}");

    // Gzip, semicolons, and a doubled quote inside a quoted field.
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, b"a;b\n\"say \"\"hi\"\"\";2\n").unwrap();
    let p = d.join("t.gz");
    std::fs::write(&p, gz.finish().unwrap()).unwrap();
    let t = read_table(&p, None).unwrap();
    assert_eq!(t.kind, TableKind::Delimited { delimiter: ';' });
    assert_eq!(t.rows[0], ["say \"hi\"", "2"]);
    // A last row with no newline and a short row are both kept whole.
    let t = read_table(&write(d, "s.csv", "a,b,c\n1,2\n3,4,5"), None).unwrap();
    assert_eq!(t.rows, [vec!["1", "2", ""], vec!["3", "4", "5"]]);

    for (name, bytes, why) in [
        ("bin", &[0xff_u8, 0xfe, 0x00][..], "not text"),
        ("empty.csv", b"", "empty"),
        ("one.csv", b"only\n1\n", "no tab, comma or semicolon"),
        ("bad.gz", &[0x1f, 0x8b, 0x00][..], "reading"),
    ] {
        let p = d.join(name);
        std::fs::write(&p, bytes).unwrap();
        let e = read_table(&p, None).unwrap_err().to_string();
        assert!(e.contains(why), "{name}: {e}");
    }
    assert!(read_table(&d.join("absent.csv"), None).is_err());
    assert!(read_table(&write(d, "zip.xlsx", "PK\x03\x04 not a workbook"), None).is_err());
}

#[test]
fn a_gene_id_column_and_a_log2_column_are_read_as_stated_and_a_mapping_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let text = "c,g,l,p\nExample A,8999,1.5,0.04\nExample B,0,1.0,0.5\n";
    let table = read_table(&write(dir.path(), "t.csv", text), None).unwrap();
    let mut m = mapping();
    m.compound = "c".into();
    m.gene = "g".into();
    m.gene_naming = GeneNaming::NcbiGeneId;
    m.effect = "l".into();
    m.effect_unit = EffectUnit::Log2FoldChange;
    m.padj = Some("p".into());
    m.measurand = Measurand::Unspecified;
    let got = apply(&table, &m, &ContentHash::of_bytes(text.as_bytes())).unwrap();
    let e = &got.library.entries[0];
    assert_eq!(
        (e.target_ncbi_gene_id, e.log2_fold_change),
        (Some(8999), 1.5)
    );
    assert_eq!(e.target_symbol, "");
    assert_eq!(
        e.measurand,
        Measurand::Unspecified,
        "kept, and cannot fill Slot 2"
    );
    assert_eq!(got.skipped[0].reason, "\"0\" is not an NCBI gene id");

    assert_eq!(Mapping::from_yaml(&m.to_yaml()).unwrap(), m);
    assert!(matches!(
        Mapping::from_yaml("compound: [not, a, mapping]"),
        Err(MappingError::Invalid(_))
    ));
    let mut none = m.clone();
    none.citation = String::new();
    assert_eq!(
        apply(&table, &none, &ContentHash::of_bytes(b"")),
        Err(MappingError::NotStated("citation"))
    );
    let mut bad = m.clone();
    bad.padj = Some("nope".into());
    assert_eq!(
        apply(&table, &bad, &ContentHash::of_bytes(b"")),
        Err(MappingError::NoSuchColumn("nope".into()))
    );
}

#[test]
fn every_role_and_format_says_what_it_is_and_odd_files_say_what_they_looked_like() {
    use dr_run::library::{InspectError, inspect};
    for role in Role::ALL {
        for text in [
            role.label(),
            role.used_for(),
            role.when_empty(),
            role.flag(),
        ] {
            assert!(!text.is_empty());
        }
    }
    assert!(Role::CompoundMeasurements.allows_many() && !Role::Weights.allows_many());
    for f in [
        Format::Flister2024,
        Format::Dede2020,
        Format::EmaMedicinesReport,
        Format::GeoCellInfo,
        Format::GeoGeneInfo,
        Format::ScreenLibrary,
        Format::WeightVector,
        Format::MappedTable,
    ] {
        assert!(!f.label().is_empty());
        assert!(Role::ALL.contains(&f.role()));
    }
    let h = ContentHash::of_bytes(b"x");
    assert_eq!(h.to_string(), h.as_str());
    assert_eq!(h.short().len(), 8);

    let dir = tempfile::tempdir().unwrap();
    let looked = |name: &str, bytes: &[u8]| {
        let p = dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        match inspect(&p) {
            Err(InspectError::Unrecognised { looked_like, .. }) => looked_like,
            other => panic!("{name}: {other:?}"),
        }
    };
    assert_eq!(looked("b", &[0xff, 0xfe]), "a binary file");
    assert_eq!(looked("e", b"\n\n"), "an empty file");
    assert_eq!(looked("w", b"some words\n"), "text");
    assert_eq!(
        looked("t", b"a\tb\tc\n1\t2\t3\n"),
        "a table with 3 tab-separated columns"
    );

    // A measurement file with an entry that cannot be an effect is refused
    // when it is loaded, with the entry named.
    let mut lib = dr_layer2::signature::ScreenLibrary::builtin();
    lib.entries[0].cell_model = String::new();
    let p = dir.path().join("screens.yaml");
    std::fs::write(&p, serde_yml::to_string(&lib).unwrap()).unwrap();
    let e = inspect(&p).unwrap_err().to_string();
    assert!(e.contains("entry 1"), "{e}");
    // Read as a mapped table, that same file is not one.
    assert!(dr_run::library::open_mapped(&p, &mapping()).is_err());
}

#[test]
fn the_library_refuses_what_it_cannot_find_or_read() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    assert!(DataLibrary::default_path().is_some());
    // A library path that is a folder cannot be read, and is not "empty".
    assert!(DataLibrary::open(d).is_err());
    let mut lib = DataLibrary::open(d.join("l.json")).unwrap();
    assert_eq!(lib.file(), d.join("l.json"));
    assert!(lib.add(&d.join("absent")).is_err());
    assert!(lib.hold(&d.join("absent"), "x".into(), "y".into()).is_err());
    assert!(lib.add_mapped(&d.join("absent"), mapping()).is_err());
    for missing in [
        lib.relink("nope", &write(d, "f", "x")).is_err(),
        lib.clear_trial("nope").is_err(),
        lib.rename("nope", "n").is_err(),
        lib.relink("nope", &d.join("absent")).is_err(),
    ] {
        assert!(missing);
    }
    assert!(lib.get("nope").is_none());
}

#[test]
fn a_row_is_cited_by_where_it_is_in_the_file() {
    // Comment lines, a blank line and a quoted cell that runs over two lines
    // all sit above rows a citation has to name.
    let text = "# exported 2026-11-25\n# example rows\ncmpd_name,gene,fold,padj,plate\n\n\
                Example A,CDKL2,2.0,0.01,P1\n\"Example\nB\",CDKL2,x,0.01,P1\nExample C,ADSS2,4.0,0.01,P1\n";
    let dir = tempfile::tempdir().unwrap();
    let table = read_table(&write(dir.path(), "s.csv", text), None).unwrap();
    assert_eq!(table.row_numbers, [5, 6, 8]);
    let hash = ContentHash::of_bytes(text.as_bytes());
    let got = apply(&table, &mapping(), &hash).unwrap();
    assert_eq!(got.rows, [5, 8]);
    assert_eq!(
        got.library.entries[1].dataset_accession,
        format!("file:{}:row8", hash.short())
    );
    assert_eq!(got.skipped[0].row, 6);
}

#[test]
fn one_column_cannot_be_two_things_and_an_unnamed_column_cannot_be_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let table = read_table(&write(dir.path(), "s.csv", SCREEN), None).unwrap();
    let hash = ContentHash::of_bytes(SCREEN.as_bytes());
    // The p-value column read as the fold change is D-033's substitution.
    let mut m = mapping();
    m.effect = "padj".into();
    let e = apply(&table, &m, &hash).unwrap_err().to_string();
    assert!(e.contains("one column is named for two things"), "{e}");

    // A table whose first column has no name, as a data-frame export writes
    // its index. An empty column name in a mapping does not reach it.
    let text = ",cmpd_name,gene,fold,padj\n0,Example A,CDKL2,2.0,0.01\n";
    let table = read_table(&write(dir.path(), "i.csv", text), None).unwrap();
    let mut m = mapping();
    m.effect = String::new();
    assert!(apply(&table, &m, &ContentHash::of_bytes(text.as_bytes())).is_err());
}

#[test]
fn a_library_changed_by_another_program_is_not_saved_over() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("library.json");
    let screen = write(dir.path(), "s.csv", SCREEN);
    let mut here = DataLibrary::open(&file).unwrap();
    let mut there = DataLibrary::open(&file).unwrap();
    there.add_mapped(&screen, mapping()).unwrap();
    there.save().unwrap();
    assert!(!there.stale());

    assert!(here.stale());
    here.add_mapped(&screen, mapping()).unwrap();
    let e = format!("{:#}", here.save().unwrap_err());
    assert!(e.contains("changed by another program"), "{e}");
    assert_eq!(DataLibrary::open(&file).unwrap().entries.len(), 1);
    // A second save from the copy that is current goes through.
    there.save().unwrap();
}
