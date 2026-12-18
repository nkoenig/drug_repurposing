//! A data file is identified by what it holds, never by where it is kept or
//! what it is called, and a run records the hash of what it read.

use dr_run::library::{ContentHash, Format, InspectError, Role, SourceRef, inspect};
use dr_run::{InputSpec, Resolved};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../cli/tests/fixtures")
        .join(name)
}

const CELL_INFO: &str =
    "cell_id\tcell_type\tsample_type\nA549\tcell line\ttumor\nNEU\tprimary\tnormal\n";
const GENE_INFO: &str =
    "pr_gene_id\tpr_gene_symbol\tpr_gene_title\tpr_is_lm\tpr_is_bing\n780\tDDR1\tdiscoidin\t1\t1\n";

/// A copy of `from` under a name and extension that say nothing about it.
fn disguised(dir: &Path, from: &Path, name: &str) -> PathBuf {
    let to = dir.join(name);
    std::fs::copy(from, &to).unwrap();
    to
}

#[test]
fn every_known_format_is_recognised_under_any_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let flister = disguised(d, &fixture("flister2024_h1299_excerpt.tsv"), "a.dat");
    let dede = disguised(d, &fixture("dede2020_zdlfc_excerpt.tsv"), "b.tsv");
    let ema = disguised(d, &fixture("ema_fixture.xlsx"), "c.bin");
    let cells = d.join("d.csv");
    std::fs::write(&cells, CELL_INFO).unwrap();
    let genes = d.join("e");
    std::fs::write(&genes, GENE_INFO).unwrap();
    let weights = d.join("f.txt");
    std::fs::write(
        &weights,
        serde_json::to_string(&dr_rank::WeightVector::designed()).unwrap(),
    )
    .unwrap();
    let screens = d.join("g.notyaml");
    std::fs::write(&screens, "entries: []\n").unwrap();

    for (path, format, role) in [
        (&flister, Format::Flister2024, Role::ParalogScreen),
        (&dede, Format::Dede2020, Role::ParalogScreen),
        (&ema, Format::EmaMedicinesReport, Role::NonUsApprovals),
        (&cells, Format::GeoCellInfo, Role::CellLineRegister),
        (&genes, Format::GeoGeneInfo, Role::L1000GeneIndex),
        (&weights, Format::WeightVector, Role::Weights),
        (&screens, Format::ScreenLibrary, Role::CompoundMeasurements),
    ] {
        let found = inspect(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(found.format, format, "{}", path.display());
        assert_eq!(found.format.role(), role);
        assert!(!found.summary.is_empty());
    }
    assert_eq!(inspect(&cells).unwrap().summary, "2 cell lines");
    // Gzipped, as GEO serves it, the gene table is the same table.
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, GENE_INFO.as_bytes()).unwrap();
    let zipped = d.join("genes.bin");
    std::fs::write(&zipped, gz.finish().unwrap()).unwrap();
    let found = inspect(&zipped).unwrap();
    assert_eq!(
        (found.format, found.summary.as_str()),
        (Format::GeoGeneInfo, "1 genes")
    );
}

#[test]
fn a_table_in_no_known_layout_is_unrecognised_and_says_what_it_looked_like() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("screen.csv");
    std::fs::write(&p, "cmpd,gene,log2FC\nallopurinol,CDKL2,1.34\n").unwrap();
    match inspect(&p) {
        Err(InspectError::Unrecognised { looked_like, .. }) => {
            assert_eq!(looked_like, "a comma-separated table")
        }
        other => panic!("{other:?}"),
    }
    // A workbook that is not the EMA report is a table to map, not a broken
    // EMA report.
    let bad = fixture("../../../sources/tests/fixtures/ema_no_header.xlsx");
    match inspect(&bad) {
        Err(InspectError::Unrecognised { looked_like, .. }) => {
            assert_eq!(
                looked_like,
                "a workbook that is not the EMA medicines report"
            )
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        inspect(&dir.path().join("absent")),
        Err(InspectError::Io { .. })
    ));
}

#[test]
fn a_run_records_each_sources_hash_and_refuses_a_file_that_changed() {
    let dir = tempfile::tempdir().unwrap();
    let cells = dir.path().join("cells.txt");
    std::fs::write(&cells, CELL_INFO).unwrap();
    let mut spec = InputSpec::new(dir.path(), ".dr-cache");
    spec.set(Role::CellLineRegister, "cells.txt");
    assert_eq!(spec.sources[0].sha256, None, "not hashed until loaded");

    let resolved = Resolved::load(&spec).unwrap();
    assert!(resolved.cells.is_some());
    let recorded = resolved.recorded(&spec);
    let source = &recorded.sources[0];
    assert_eq!(
        source.sha256,
        Some(ContentHash::of_bytes(CELL_INFO.as_bytes()))
    );
    assert_eq!(source.format, Some(Format::GeoCellInfo));
    assert_eq!(InputSpec::from_json(&recorded.to_json()).unwrap(), recorded);
    assert!(
        resolved
            .notes
            .iter()
            .any(|n| n.starts_with("cell-line register: 2 cell lines"))
    );

    // The recorded spec repeats while the file is the same, wherever it is.
    let moved = dir.path().join("elsewhere.gz.txt");
    std::fs::rename(&cells, &moved).unwrap();
    let mut repeat = recorded.clone();
    repeat.sources[0].path = "elsewhere.gz.txt".into();
    assert!(Resolved::load(&repeat).is_ok());
    assert!(recorded.same_sources(&repeat, Role::CellLineRegister));

    // Edited, it is a different source and the repeat is refused.
    std::fs::write(&moved, format!("{CELL_INFO}HT29\tcell line\ttumor\n")).unwrap();
    let e = format!("{:#}", Resolved::load(&repeat).err().unwrap());
    assert!(e.contains("has changed since it was recorded"), "{e}");
}

#[test]
fn a_file_given_in_the_wrong_role_is_refused_and_one_role_takes_one_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("genes.txt"), GENE_INFO).unwrap();
    std::fs::write(dir.path().join("cells.txt"), CELL_INFO).unwrap();
    let mut spec = InputSpec::new(dir.path(), ".dr-cache");
    spec.set(Role::CellLineRegister, "genes.txt");
    let e = format!("{:#}", Resolved::load(&spec).err().unwrap());
    assert!(
        e.contains("GEO L1000 gene table")
            && e.contains("cannot be used as the cell-line register"),
        "{e}"
    );

    // `set` replaces in a role that takes one file; pushing a second by hand
    // is refused at load rather than letting the later one win.
    spec.set(Role::CellLineRegister, "cells.txt");
    assert_eq!(spec.sources.len(), 1);
    spec.sources
        .push(SourceRef::at(Role::CellLineRegister, "cells.txt"));
    let e = format!("{:#}", Resolved::load(&spec).err().unwrap());
    assert!(e.contains("more than one cell-line register"), "{e}");
}

#[test]
fn a_run_recorded_with_named_paths_reads_back_as_sources_with_no_hash() {
    let old = r#"{"workspace":"/w","cache":".dr-cache","evidence":"all_held",
        "structures":null,"redundancy":"data/screen.tsv","ema":"data/ema.xlsx",
        "weights":null,"l1000_cell_info":null,"transfer_threshold":null,
        "max_targets":2,"sigcom_limit":3,"extract":false}"#;
    let spec = InputSpec::from_json(old).unwrap();
    assert_eq!(
        spec.path_of(Role::ParalogScreen),
        Some(Path::new("data/screen.tsv"))
    );
    assert_eq!(
        spec.path_of(Role::NonUsApprovals),
        Some(Path::new("data/ema.xlsx"))
    );
    assert_eq!(spec.path_of(Role::CellLineRegister), None);
    assert!(
        spec.sources
            .iter()
            .all(|s| s.sha256.is_none() && s.format.is_none()),
        "what that run read was not hashed, and is not hashed now"
    );
    let c = spec.equivalent_command(Path::new("c.yaml"), None);
    assert!(
        c.contains("--redundancy data/screen.tsv --ema data/ema.xlsx"),
        "{c}"
    );
}

#[test]
fn compound_measurements_come_only_from_the_files_the_run_was_given() {
    let dir = tempfile::tempdir().unwrap();
    // The shipped record is a fixture here and nothing else: no run reads it
    // (`D-099`), so the only screens a run holds are the ones it was given.
    let own = dr_layer2::signature::ScreenLibrary::builtin();
    let mut theirs = own.clone();
    theirs.entries[0].compound = "Example compound".into();
    std::fs::write(
        dir.path().join("a.yaml"),
        serde_yml::to_string(&theirs).unwrap(),
    )
    .unwrap();
    let mut spec = InputSpec::new(dir.path(), ".dr-cache");
    spec.set(Role::CompoundMeasurements, "a.yaml");
    spec.set(Role::CompoundMeasurements, "a.yaml");
    assert_eq!(spec.sources.len(), 2, "this role takes several");
    let r = Resolved::load(&spec).unwrap();
    assert_eq!(
        r.screens.entries.len(),
        2,
        "two files given, and none of the project's own"
    );

    spec.sources.truncate(1);
    let r = Resolved::load(&spec).unwrap();
    assert_eq!(r.screens.entries.len(), 1);

    // A file named by path was cleared by nobody: it is on trial, and an
    // entry that names no source is cited to the file, never to a source the
    // project holds. A PMID the file states is quoted, not used as the
    // citation.
    let e = &r.screens.entries[0];
    assert!(spec.sources[0].on_trial);
    let cited = e.source.as_ref().unwrap();
    assert!(cited.name.starts_with("file "), "{}", cited.name);
    assert!(
        cited.name.ends_with(dr_run::inputs::ON_TRIAL_MARK),
        "{}",
        cited.name
    );
    assert!(!cited.name.contains("Rarebase"));

    let mut cites = theirs.clone();
    cites.entries[0].pmid = Some(12345);
    std::fs::write(
        dir.path().join("a.yaml"),
        serde_yml::to_string(&cites).unwrap(),
    )
    .unwrap();
    let r = Resolved::load(&spec).unwrap();
    let e = &r.screens.entries[0];
    assert_eq!(e.pmid, None);
    assert!(
        e.source
            .as_ref()
            .unwrap()
            .name
            .contains("which cites PMID 12345"),
        "{:?}",
        e.source
    );

    // Rows that disagree in direction for one compound and gene are all
    // left out, and the run says so.
    let mut split = theirs.clone();
    let mut down = split.entries[0].clone();
    down.log2_fold_change = -1.0;
    let mut other = split.entries[0].clone();
    other.compound = "Another example".into();
    split.entries.extend([down, other]);
    std::fs::write(
        dir.path().join("a.yaml"),
        serde_yml::to_string(&split).unwrap(),
    )
    .unwrap();
    let r = Resolved::load(&spec).unwrap();
    let kept: Vec<&str> = r
        .screens
        .entries
        .iter()
        .map(|e| e.compound.as_str())
        .collect();
    assert_eq!(kept, ["Another example"]);
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("1 row(s) where example compound raises")
                && n.contains("1 where it lowers it. None of them was used")),
        "{:?}",
        r.notes
    );
    assert_eq!(r.layer2_inputs().screens.entries.len(), 1);
}
