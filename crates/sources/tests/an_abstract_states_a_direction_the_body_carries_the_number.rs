//! `OQ-13` / `D-041`: what text an effect size actually lives in.
//!
//! The fixture is a **real** `publications/export/biocjson?pmids=22028826&full=true`
//! response, trimmed to six passages with their original offsets and
//! annotations. It is raw API JSON on purpose: `D-038` survived a year because
//! every openFDA fixture was a struct literal, and a struct literal cannot be
//! misspelled against an API. The same argument applies to offsets — a
//! hand-written fixture would have whatever offsets made the test pass.
//!
//! PMID 22028826 is the right paper to pin this on. It is the known-answer case
//! for `OQ-13`: Layer 1 ranks UTRN first for BM-M001 (Duchenne), nabumetone is
//! an approved NSAID, and the pair is exactly the Slot 2 evidence that entry
//! lacks. What the paper shows about *extraction* is the finding:
//!
//! - its **abstract** says nabumetone "is able to upregulate endogenous
//!   utrophin mRNA and protein" — a direction and no magnitude;
//! - its **body** reports 1.8-fold (mRNA), 1.2-fold (protein) and 3.5-fold
//!   (promoter) for the same compound and the same gene;
//! - its **discussion** reports a 2-fold figure that belongs to earlier work
//!   and is a therapeutic threshold, not a measurement.
//!
//! So an extractor reading abstracts finds nothing, one reading the body finds
//! three different right answers, and one that ignores sections reports a
//! borrowed number as a result.

use dr_core::ids::Accession;
use dr_sources::bioc::{self, AnnotationKind, Grounding, Section};

fn fixture() -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/pubtator_biocjson_22028826.json");
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

fn doc() -> bioc::BiocDocument {
    let docs = bioc::parse_biocjson(&fixture()).expect("real API response must parse");
    assert_eq!(docs.len(), 1);
    docs.into_iter().next().unwrap()
}

/// Every magnitude in the document, paired with the section it sits in.
fn magnitudes(d: &bioc::BiocDocument) -> Vec<(Section, String)> {
    let mut out = Vec::new();
    for p in &d.passages {
        for s in p.sentences() {
            for tok in s.text.split_whitespace() {
                if let Some(num) = tok.strip_suffix("-fold").or_else(|| {
                    tok.strip_suffix("-fold,")
                        .or_else(|| tok.strip_suffix("-fold."))
                }) {
                    if num.parse::<f64>().is_ok() {
                        out.push((p.section.clone(), num.to_string()));
                    }
                }
            }
        }
    }
    out
}

#[test]
fn the_abstract_states_a_direction_and_never_a_magnitude() {
    let d = doc();
    let abstract_text: String = d
        .passages
        .iter()
        .filter(|p| p.section == Section::Abstract)
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");

    assert!(
        abstract_text.contains("upregulate endogenous utrophin mRNA and protein"),
        "precondition: the abstract claims the direction"
    );
    assert!(
        !abstract_text.contains("fold"),
        "the abstract carries no magnitude, so Slot 2 cannot be filled from it: {abstract_text:?}"
    );
}

#[test]
fn the_body_reports_three_magnitudes_for_one_compound_and_one_gene() {
    let d = doc();
    let found: Vec<String> = magnitudes(&d)
        .into_iter()
        .filter(|(s, _)| s.reports_a_measured_result())
        .map(|(_, n)| n)
        .collect();

    // 1.8 mRNA (figure caption) and 1.2 protein (results). Both are correct
    // measurements of nabumetone on utrophin, and they disagree by 50%.
    assert!(found.contains(&"1.8".to_string()), "mRNA fold: {found:?}");
    assert!(
        found.contains(&"1.2".to_string()),
        "protein fold: {found:?}"
    );
    assert!(
        found.len() >= 2,
        "a (compound, gene) pair with one effect size is the exception, not the rule: {found:?}"
    );
}

#[test]
fn a_borrowed_threshold_is_not_in_a_results_section() {
    // "Previous studies suggest that an increase of approximately 2-fold in
    // utrophin protein in muscle is sufficient for correction" — a real number,
    // a real citation, and not a measurement this paper made. The section is
    // the signal that separates it, which is why `Section` is a category.
    let d = doc();
    let discussion: Vec<String> = magnitudes(&d)
        .into_iter()
        .filter(|(s, _)| *s == Section::Discussion)
        .map(|(_, n)| n)
        .collect();
    assert!(
        discussion.contains(&"2".to_string()),
        "precondition: the borrowed 2-fold threshold is in the discussion: {discussion:?}"
    );
    assert!(
        !Section::Discussion.reports_a_measured_result(),
        "a magnitude quoted from another paper must not read as this paper's result"
    );
    assert!(
        !Section::Introduction.reports_a_measured_result()
            && !Section::Methods.reports_a_measured_result()
            && !Section::Reference.reports_a_measured_result(),
        "methods carry protocol quantities and references carry cited titles"
    );
    for s in [
        Section::Abstract,
        Section::Results,
        Section::FigureCaption,
        Section::TableCaption,
        Section::Supplementary,
    ] {
        assert!(s.reports_a_measured_result(), "{s:?} reports own results");
    }
}

#[test]
fn an_unknown_section_fails_closed() {
    // A section type this table has not seen is a claim about our vocabulary.
    // Reading it as a result would be `D-020`'s error: acting on a check that
    // was never performed.
    let s = Section::parse(Some("ACK_PRIVATE_COMMUNICATION"), None);
    assert!(matches!(s, Section::Unknown(_)));
    assert!(!s.reports_a_measured_result());
}

/// The known-answer sentence, located in the fixture.
fn the_known_answer_sentence() -> (bioc::BiocDocument, usize, bioc::Sentence) {
    let d = doc();
    let (i, s) = d
        .passages
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.sentences().into_iter().map(move |s| (i, s)))
        .find(|(_, s)| s.text.contains("1.8-fold increase in utrophin A mRNA"))
        .expect("the 1.8-fold sentence is in the fixture");
    (d, i, s)
}

#[test]
fn the_tagger_missed_the_gene_in_the_sentence_that_carries_the_number() {
    // This test exists because it failed first. The assertion it replaced
    // assumed the gene in the effect sentence was annotated; it is not, and a
    // gate built on that assumption would have discarded the known-answer case
    // for `OQ-13` while every test passed.
    let (d, pi, sentence) = the_known_answer_sentence();
    let p = &d.passages[pi];

    assert!(
        sentence.text.contains("utrophin"),
        "the sentence names the gene in prose: {:?}",
        sentence.text
    );
    let annotated_genes: Vec<_> = p
        .annotations_in(&sentence)
        .into_iter()
        .filter(|a| a.kind == AnnotationKind::Gene)
        .collect();
    assert!(
        annotated_genes.is_empty(),
        "PubTator annotated utrophin at three later offsets in this caption and \
         not this one; if that changes upstream, this test is how we find out: {annotated_genes:?}"
    );

    // The chemical, by contrast, is annotated here.
    let chems: Vec<_> = p
        .annotations_in(&sentence)
        .into_iter()
        .filter(|a| a.kind == AnnotationKind::Chemical && !a.is_vehicle())
        .collect();
    assert_eq!(chems.len(), 1, "one non-vehicle chemical: {chems:?}");
    assert_eq!(chems[0].identifier.as_deref(), Some("MESH:D000077430"));
    assert_eq!(chems[0].text, "Nabumetone");
}

#[test]
fn a_missed_mention_is_recovered_at_the_weaker_tier_and_labelled_as_such() {
    let (d, pi, sentence) = the_known_answer_sentence();
    let p = &d.passages[pi];

    let genes = p.resolve_in_sentence(&sentence, &AnnotationKind::Gene);
    assert_eq!(genes.len(), 1, "the missed mention is recovered: {genes:?}");
    assert_eq!(genes[0].annotation.identifier.as_deref(), Some("22288"));
    assert_eq!(
        genes[0].grounding,
        Grounding::SameFormInPassage,
        "recovered, and never reported as if the tagger had marked it"
    );
    assert!(!genes[0].grounding.is_annotated_here());

    // The chemical in the same sentence *was* annotated, so it keeps the
    // stronger tier. One sentence, two tiers, which is the point of having two.
    let chems: Vec<_> = p
        .resolve_in_sentence(&sentence, &AnnotationKind::Chemical)
        .into_iter()
        .filter(|m| !m.annotation.is_vehicle())
        .collect();
    assert_eq!(chems.len(), 1);
    assert_eq!(chems[0].grounding, Grounding::AnnotatedHere);
}

#[test]
fn resolution_never_leaves_the_passage_and_never_matches_inside_a_word() {
    let d = doc();
    // The title resolves `Utrophin` to human 7402; the body resolves it to
    // mouse 22288. Resolution is passage-scoped precisely so the title's
    // accession cannot leak into a body sentence.
    let title = d
        .passages
        .iter()
        .find(|p| p.section == Section::Title)
        .expect("fixture has a title");
    let title_gene = title
        .annotations
        .iter()
        .find(|a| a.kind == AnnotationKind::Gene)
        .expect("the title names a gene");
    assert_eq!(title_gene.identifier.as_deref(), Some("7402"), "human UTRN");

    let (d2, pi, sentence) = the_known_answer_sentence();
    let resolved = d2.passages[pi].resolve_in_sentence(&sentence, &AnnotationKind::Gene);
    assert_eq!(
        resolved[0].annotation.identifier.as_deref(),
        Some("22288"),
        "a body sentence resolves to the mouse gene its own passage names, \
         not to the human gene in the title"
    );

    // And a surface form inside a longer word is not a mention.
    let p = bioc::BiocPassage {
        section: Section::Results,
        document_offset: 0,
        text: "Dystrophin and dystrophinopathy differ.".to_string(),
        annotations: vec![bioc::BiocAnnotation {
            kind: AnnotationKind::Gene,
            identifier: Some("13405".to_string()),
            text: "Dystrophin".to_string(),
            offset_in_passage: 0,
            document_offset: 0,
            source: bioc::MentionSource::Tagger,
        }],
    };
    let s = p.sentences().remove(0);
    let hits = p.resolve_in_sentence(&s, &AnnotationKind::Gene);
    assert_eq!(
        hits.len(),
        1,
        "`dystrophinopathy` is not a mention of `dystrophin`: {hits:?}"
    );
    assert_eq!(hits[0].grounding, Grounding::AnnotatedHere);
}

#[test]
fn dmso_is_a_comparator_and_is_recognised_by_its_mesh_id() {
    let d = doc();
    let caption = d
        .passages
        .iter()
        .find(|p| p.section == Section::FigureCaption)
        .expect("fixture has a figure caption");
    let vehicles: Vec<_> = caption
        .annotations
        .iter()
        .filter(|a| a.is_vehicle())
        .collect();
    assert!(
        !vehicles.is_empty(),
        "the caption's control is DMSO: {:?}",
        caption.text
    );
    for v in vehicles {
        assert_eq!(v.identifier.as_deref(), Some("MESH:D004121"));
    }
    // And the test that matters: the rule keys on the identifier, so a chemical
    // merely *named* like a vehicle is not one (invariant 7's argument against
    // recognising a compound by the shape of its name).
    let named_like_a_vehicle = bioc::BiocAnnotation {
        kind: AnnotationKind::Chemical,
        identifier: Some("MESH:D000077430".to_string()),
        text: "dimethyl fumarate".to_string(),
        offset_in_passage: 0,
        document_offset: 0,
        source: bioc::MentionSource::Tagger,
    };
    assert!(!named_like_a_vehicle.is_vehicle());
}

#[test]
fn one_word_in_one_paper_resolves_to_two_species_accessions() {
    // The measured fact, and a sharp illustration of invariant 3: `Utrophin`
    // in the title is NCBI **7402** (human UTRN) and `utrophin` in the
    // abstract, figure, results and discussion is **22288** (mouse Utrn),
    // because the experiments are in C2C12 mouse myoblasts.
    //
    // So resolving the gene by symbol gives the human accession for a mouse
    // assay. The accession has to come from the mention that was quoted, which
    // is why extraction reads annotations and not names.
    let d = doc();
    let mut by_section: Vec<(Section, u32)> = Vec::new();
    for p in &d.passages {
        for a in &p.annotations {
            if a.kind == AnnotationKind::Gene {
                if let Ok(g) = a.to_gene_ref() {
                    if a.text.eq_ignore_ascii_case("utrophin") {
                        let id: u32 = a.identifier.as_deref().unwrap().parse().unwrap();
                        assert_eq!(*g.accession(), Accession::ncbi_gene(id).unwrap());
                        by_section.push((p.section.clone(), id));
                    }
                }
            }
        }
    }
    let title: Vec<u32> = by_section
        .iter()
        .filter(|(s, _)| *s == Section::Title)
        .map(|(_, i)| *i)
        .collect();
    let body: Vec<u32> = by_section
        .iter()
        .filter(|(s, _)| *s != Section::Title)
        .map(|(_, i)| *i)
        .collect();
    assert_eq!(title, vec![7402], "the title resolves to human UTRN");
    assert!(
        !body.is_empty() && body.iter().all(|i| *i == 22288),
        "every body mention resolves to mouse Utrn: {body:?}"
    );
}

#[test]
fn a_dash_identifier_means_unnormalised_and_not_an_accession() {
    // Real shape from the API: a Chemical PubTator recognised and could not
    // normalise carries `"identifier": "-"`. 20.0% of chemical mentions in
    // candidate sentences look like this, and `ss-adrenergic` — not a compound
    // at all — is one of them.
    let raw = r#"{"PubTator3":[{"id":"1","pmid":23533585,"passages":[
      {"infons":{"section_type":"ABSTRACT"},"offset":0,
       "text":"ss-adrenergic stimulation raised RyR activity.",
       "annotations":[
         {"infons":{"type":"Chemical","identifier":"-"},"text":"ss-adrenergic",
          "locations":[{"offset":0,"length":13}]},
         {"infons":{"type":"Gene","identifier":"689560"},"text":"RyR",
          "locations":[{"offset":33,"length":3}]}]}]}]}"#;
    let d = &bioc::parse_biocjson(raw).expect("parses")[0];
    let anns = &d.passages[0].annotations;
    let chem = anns
        .iter()
        .find(|a| a.kind == AnnotationKind::Chemical)
        .unwrap();
    assert_eq!(
        chem.identifier, None,
        "a dash is not an accession; it is the absence of one"
    );
    assert_eq!(chem.mesh_id(), None);
    assert!(
        !chem.is_vehicle(),
        "an unresolved mention is not a vehicle either"
    );

    // And it must not be recoverable by surface form: resolution only promotes
    // occurrences whose form PubTator *normalised* somewhere in the passage.
    let s = d.passages[0].sentences().remove(0);
    let resolved = d.passages[0].resolve_in_sentence(&s, &AnnotationKind::Chemical);
    assert!(
        resolved.iter().all(|m| m.annotation.identifier.is_none()),
        "nothing invents an identifier for it: {resolved:?}"
    );
    // The gene beside it did resolve, so the sentence is not wholly unusable —
    // what it lacks is a compound, which is a Slot 2 blocker and not a bug.
    let gene = anns
        .iter()
        .find(|a| a.kind == AnnotationKind::Gene)
        .unwrap();
    assert_eq!(gene.identifier.as_deref(), Some("689560"));
}

#[test]
fn an_unnormalised_mention_has_no_accession_and_no_fallback() {
    let unresolved = bioc::BiocAnnotation {
        kind: AnnotationKind::Gene,
        identifier: None,
        text: "utrophin".to_string(),
        offset_in_passage: 0,
        document_offset: 0,
        source: bioc::MentionSource::Tagger,
    };
    assert!(
        unresolved.to_gene_ref().is_err(),
        "a symbol is input, never identity"
    );
    let not_a_gene = bioc::BiocAnnotation {
        kind: AnnotationKind::Chemical,
        identifier: Some("MESH:D000077430".to_string()),
        text: "nabumetone".to_string(),
        offset_in_passage: 0,
        document_offset: 0,
        source: bioc::MentionSource::Tagger,
    };
    assert!(not_a_gene.to_gene_ref().is_err());
}

#[test]
fn a_quote_must_be_verbatim_in_the_retrieved_article() {
    let d = doc();

    // Real sentence, reflowed as a model would return it in JSON.
    let real = "Nabumetone   treatment resulted in a 1.2-fold\nincrease in utrophin protein";
    let loc = d
        .locate_verbatim(real)
        .expect("a real quote is found despite reflowed whitespace");
    // The claim appears twice: capitalised in the Figure 5 caption and
    // lower-cased in the results paragraph. The caption comes first.
    assert_eq!(loc.section, Section::FigureCaption);
    assert_eq!(
        d.locate_verbatim(
            "nabumetone treatment resulted in a 1.2-fold increase in utrophin protein"
        )
        .expect("the results paragraph states it too")
        .section,
        Section::Results
    );

    // Plausible, fluent, and not in the paper. This is the shape of a
    // fabricated citation, and the only defence that works is checking.
    for invented in [
        "Nabumetone treatment resulted in a 4.7-fold increase in utrophin protein",
        "Nabumetone increased utrophin protein levels by 20%",
        "Allopurinol treatment resulted in a 1.2-fold increase in utrophin protein",
    ] {
        assert!(
            d.locate_verbatim(invented).is_none(),
            "a quote not in the article must not locate: {invented:?}"
        );
    }
    assert!(d.locate_verbatim("").is_none());
    assert!(d.locate_verbatim("   ").is_none());
}

#[test]
fn an_offset_mismatch_fails_the_parse_rather_than_mislabelling() {
    // Move one annotation by a few characters. The accession is still valid and
    // the text still contains a gene, so nothing downstream could notice — the
    // claim would simply attach `22288` to whatever words sit at that index.
    let raw = fixture();
    let needle = "\"offset\": 26961";
    assert!(
        raw.contains(needle),
        "fixture must contain the utrophin annotation offset"
    );
    let corrupted = raw.replacen(needle, "\"offset\": 26965", 1);

    let err = bioc::parse_biocjson(&corrupted)
        .expect_err("a mention that is not at its recorded offset is not parseable");
    let msg = err.to_string();
    assert!(
        msg.contains("is not at offset"),
        "the error must name the mismatch, got {msg:?}"
    );
}

#[test]
fn the_fixture_is_a_full_text_response_and_knows_it() {
    let d = doc();
    assert_eq!(d.pmid.get(), 22028826);
    assert_eq!(d.pmcid.as_deref(), Some("PMC3197614"));
    assert!(
        d.has_body_text(),
        "results and figure passages are body text"
    );

    // And the counterpart: an abstract-only response must not claim otherwise.
    let abstract_only = r#"{"PubTator3":[{"id":"1","pmid":1,"passages":[
        {"infons":{"type":"title"},"offset":0,"text":"A title.","annotations":[]},
        {"infons":{"type":"abstract"},"offset":9,"text":"An abstract.","annotations":[]}]}]}"#;
    let docs = bioc::parse_biocjson(abstract_only).expect("abstract-only response parses");
    assert_eq!(docs[0].passages[0].section, Section::Title);
    assert_eq!(docs[0].passages[1].section, Section::Abstract);
    assert!(
        !docs[0].has_body_text(),
        "title plus abstract is not full text"
    );
    assert_eq!(docs[0].pmcid, None);
}

/// The candidate-statement funnel, and the species trap underneath it.
///
/// This fixture tags human `UTRN` (7402) in the **title** and *mouse* utrophin
/// (22288) in every body passage, because the experiments are in C2C12 cells
/// and mdx mice. So selecting result sentences by the human accession alone
/// finds none of them — and a probe doing that reports "no paper states a
/// magnitude for this pair" about the one paper that does, three times over
/// (`D-046`).
#[test]
fn the_body_tags_a_mouse_ortholog_so_the_human_accession_alone_selects_nothing() {
    let doc = doc();
    let candidates = doc.candidate_statements(false);
    assert!(
        candidates.iter().any(|c| c
            .sentence
            .text
            .contains("1.2-fold increase in utrophin protein")),
        "the known-answer sentence is a candidate"
    );

    // Every gene mention in a result section is the mouse ortholog.
    let body_ids: Vec<Option<&str>> = candidates
        .iter()
        .flat_map(|c| c.genes.iter())
        .map(|m| m.annotation.identifier.as_deref())
        .collect();
    assert!(!body_ids.is_empty(), "the result sentences name a gene");
    assert!(
        body_ids.iter().all(|id| *id == Some("22288")),
        "the body is mouse-tagged: {body_ids:?}"
    );

    let human_only = bioc::GeneVocabulary::new(Some(7402), Vec::new());
    assert!(
        candidates
            .iter()
            .all(|c| c.is_about("MESH:D000077430", &human_only).is_none()),
        "human UTRN alone matches no result sentence in this paper"
    );
}

/// With HGNC's own vocabulary for the gene, the same sentences match — on the
/// weak tier, which is reported rather than hidden.
#[test]
fn an_hgnc_sanctioned_name_selects_the_sentence_and_says_it_is_the_weak_tier() {
    let doc = doc();
    // As HGNC returns them for UTRN: approved symbol, approved name, aliases.
    let vocab = bioc::GeneVocabulary::new(
        Some(7402),
        ["UTRN", "utrophin", "DRP1", "DMDL"].map(String::from),
    );

    let matched: Vec<_> = doc
        .candidate_statements(false)
        .into_iter()
        .filter_map(|c| c.is_about("MESH:D000077430", &vocab).map(|m| (c, m)))
        .collect();
    assert!(
        matched.iter().any(|(c, _)| c
            .sentence
            .text
            .contains("1.2-fold increase in utrophin protein")),
        "the result sentence is selected"
    );
    assert!(
        matched.iter().all(|(_, m)| *m == bioc::GeneMatch::HgncName),
        "and every match is the name tier, never the accession one"
    );
}

/// The chemical is matched on its MeSH identifier and never on the word, so a
/// sentence about the vehicle is not a sentence about the compound.
#[test]
fn the_chemical_is_matched_on_its_accession_and_a_vehicle_is_not_an_agent() {
    let doc = doc();
    let vocab = bioc::GeneVocabulary::new(Some(7402), ["utrophin"].map(String::from));

    // DMSO is annotated in this paper and is the comparator, not the agent.
    assert!(
        doc.candidate_statements(false)
            .iter()
            .all(|c| c.chemicals.iter().all(|m| !m.annotation.is_vehicle())),
        "a vehicle is dropped before selection"
    );
    // A real MeSH id that is not this paper's compound selects nothing.
    assert!(
        doc.candidate_statements(false)
            .iter()
            .all(|c| c.is_about("MESH:D000493", &vocab).is_none()),
        "allopurinol's MeSH id does not match a nabumetone paper"
    );
}

#[test]
fn a_magnitude_is_a_fold_or_a_percent_and_a_p_value_is_neither() {
    for yes in [
        "a 1.2-fold increase in utrophin protein",
        "increased by 28% compared to control",
        "reduced to 57.66% of baseline",
    ] {
        assert!(bioc::states_a_magnitude(yes), "{yes:?}");
    }
    for no in [
        "the difference was significant (p < 0.05)",
        "as shown in Fig. 5B",
        "cells were treated for 24 h",
        "n = 12 biological replicates",
    ] {
        assert!(!bioc::states_a_magnitude(no), "{no:?}");
    }
}
