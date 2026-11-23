//! The project's own hand-entered measurements are a file that ships inside
//! the program (`D-082`), and moving them there changed no value.

use dr_core::evidence::{ContextMatch, ExperimentalCondition, Levels, Measurand};
use dr_core::tissue::Tissue;
use dr_layer2::project::{MEASUREMENTS_YAML, ProjectMeasurements, shipped};
use dr_layer2::signature::{ScreenLibrary, SignatureSourceKind};

#[test]
fn the_screen_entry_is_the_value_the_program_used_to_compile_in() {
    let lib = ScreenLibrary::builtin();
    assert_eq!(lib.entries.len(), 1);
    let e = &lib.entries[0];
    assert_eq!(e.compound, "Allopurinol");
    assert_eq!(e.target_symbol, "CDKL2");
    assert_eq!(e.target_ncbi_gene_id, Some(8999));
    // Bit for bit: a report quotes this number.
    assert_eq!(e.log2_fold_change.to_bits(), 2.53_f64.log2().to_bits());
    assert_eq!(e.measurand, Measurand::Transcript);
    assert_eq!(e.padj, Some(0.059));
    assert_eq!(e.dose.as_deref(), Some("10 uM"));
    assert_eq!(e.timepoint.as_deref(), Some("24 h"));
    assert_eq!(e.tissues, vec![Tissue::Brain]);
    assert_eq!(e.source_kind, SignatureSourceKind::DirectCellScreen);
    assert_eq!(e.pmid, None);
    assert_eq!(
        e.dataset_accession,
        "Rarebase:NGN2-CDKL2-Allopurinol-2.53x-q0.059"
    );
    assert_eq!(
        e.cell_model,
        "Human iPSC-derived NGN2 glutamatergic neurons (Rarebase Function screen)"
    );
    assert!(e.source.is_none());
    match &e.levels {
        Levels::Known {
            baseline,
            reference,
            source,
            context_match,
            ..
        } => {
            assert_eq!(*baseline, 3.57879);
            assert_eq!(*reference, 8.11125);
            assert_eq!(
                source,
                "GTEx v8 median TPM, Brain_Cortex (cache 2026-10-24)"
            );
            assert_eq!(*context_match, ContextMatch::Transferred);
        }
        Levels::NotAvailable => panic!("the screen entry states its levels"),
    }
}

#[test]
fn the_paper_readings_are_the_values_the_program_used_to_compile_in() {
    let papers = &shipped().papers;
    assert_eq!(papers.len(), 2);
    let cheng = &papers[0];
    assert_eq!(cheng.pmid, 36058289);
    assert_eq!(cheng.target_ncbi_gene_id, 159);
    assert_eq!(cheng.log2_fold_change, 0.85);
    assert_eq!(cheng.padj, Some(0.03));
    assert_eq!(
        cheng.context,
        "Rat skeletal muscle in vivo (qPCR + Western blot ABclonal A6516 -> P30520 ADSS2)"
    );
    assert_eq!(
        cheng.locus,
        "Fig 4 & Methods (ABclonal A6516 -> NP_001117.2 / P30520)"
    );
    assert_eq!(
        cheng.isoform_resolution_note,
        "Resolved via antibody immunogen ABclonal A6516 -> residues 1-280 of NP_001117.2 -> UniProt P30520 -> ADSS2 [NCBIGene:159]"
    );
    let inoue = &papers[1];
    assert_eq!(inoue.pmid, 40638403);
    assert_eq!(inoue.target_ncbi_gene_id, 159);
    assert_eq!(inoue.log2_fold_change, 0.75);
    assert_eq!(inoue.padj, Some(0.04));
    assert_eq!(
        inoue.context,
        "Pancreatic islets (mRNA and protein expression)"
    );
    assert_eq!(inoue.locus, "Abstract & Results");
    assert_eq!(
        inoue.isoform_resolution_note,
        "Resolved inline by PubTator 3 to human ADSS2 [NCBIGene:159]"
    );
    for p in papers {
        assert_eq!(p.measurand, Measurand::TranscriptAndProtein);
        assert_eq!(
            ExperimentalCondition::stated(p.condition.clone()),
            ExperimentalCondition::Unstated
        );
    }
}

#[test]
fn a_file_that_cannot_fill_slot_two_is_refused_with_its_reason() {
    let swap = |from: &str, to: &str| {
        assert!(MEASUREMENTS_YAML.contains(from), "fixture drifted: {from}");
        ProjectMeasurements::from_yaml_str(&MEASUREMENTS_YAML.replacen(from, to, 1)).unwrap_err()
    };
    assert!(swap("pmid: 36058289", "pmid: 0").contains("not a PMID"));
    assert!(swap("log2_fold_change: 0.85", "log2_fold_change: 0.0").contains("no effect"));
    assert!(
        swap(
            "measurand: transcript_and_protein",
            "measurand: promoter_reporter"
        )
        .contains("cannot fill Slot 2")
    );
    assert!(swap("compound: Allopurinol", "compound: \"\"").contains("screen entry 1"));
    // An unknown key is a typo, not an extension.
    assert!(
        ProjectMeasurements::from_yaml_str(&format!("{MEASUREMENTS_YAML}\nextra: 1\n")).is_err()
    );
    // A reading with no measurand does not default to one.
    assert!(
        ProjectMeasurements::from_yaml_str(&MEASUREMENTS_YAML.replacen(
            "    measurand: transcript_and_protein\n",
            "",
            1
        ))
        .is_err()
    );
}
