//! `D-050`: the extraction funnel was computed and discarded.
//!
//! `PairReadings` was built to carry the stages behind a reading, for
//! `D-046`'s reason — a zero from a retrieval that never ran looks exactly
//! like a zero about the world. The first `read_retrieved_papers` kept
//! `readings` and dropped `full_text_read`, `statements_about_pair`,
//! `attempted`, `refused` and `unread`, so the report could say "no effect
//! size" and a reader could not tell whether that meant the literature is
//! silent, no paper had full text, or there was no credential.
//!
//! That is the class this repository keeps finding: a check that ran and whose
//! outcome never reached the reader — `D-028`, `D-031` through `D-035`,
//! `D-038`, `D-039`, `D-041`, `D-042`, `D-044`, and now this.

use dr_layer2::literature::{ExtractionFunnel, GeneVocabularyBasis};

fn ran(vocab_names: usize) -> ExtractionFunnel {
    ExtractionFunnel {
        vocabulary: GeneVocabularyBasis::HgncRecord {
            symbol: "UTRN".into(),
            names: vocab_names,
        },
        compounds_considered: 3,
        compounds_unresolved: 0,
        papers_read: 4,
        papers_whose_full_text_failed: 0,
        statements_about_a_pair: 6,
        sentences_attempted: 6,
        readings_verified: 1,
        refused_by_rule: Default::default(),
        sentences_unread: 0,
        free_copies: Default::default(),
        figures: Default::default(),
        reader: None,
        reader_trust: None,
        readings_not_admitted: 0,
        papers: Vec::new(),
    }
}

/// The default is "we did not look", and it must not read as a result.
#[test]
fn a_route_that_never_ran_is_not_a_literature_that_says_nothing() {
    let f = ExtractionFunnel::not_run();
    assert!(!f.was_run());
    assert!(
        !f.zero_is_about_the_literature(),
        "the route was off; a zero here is about us"
    );
    assert_eq!(
        f.why_no_reading().as_deref(),
        Some("the extraction route was off")
    );
}

/// A full funnel with a reading has nothing to explain.
#[test]
fn a_funnel_that_produced_a_reading_offers_no_excuse() {
    let f = ran(5);
    assert!(f.was_run());
    assert!(f.zero_is_about_the_literature());
    assert_eq!(f.why_no_reading(), None);
}

/// Each stage, when it is the one that emptied, is the one named.
///
/// The point of keeping the funnel: the same visible outcome — no reading —
/// has six different causes and they are not interchangeable.
#[test]
fn the_stage_that_emptied_is_the_stage_the_report_names() {
    // No compound survived the direction filter.
    let mut f = ran(5);
    f.readings_verified = 0;
    f.compounds_considered = 0;
    assert!(f.why_no_reading().unwrap().contains("direction filter"));

    // A paper read from its abstract alone because PMC could not be reached
    // is not a paper that says nothing (`D-023`).
    let mut f = ran(5);
    f.readings_verified = 0;
    f.statements_about_a_pair = 0;
    f.papers_whose_full_text_failed = 3;
    let why = f.why_no_reading().unwrap();
    assert!(why.contains("4 paper(s) were read"), "{why}");
    assert!(why.contains("3 of them from the abstract alone"), "{why}");

    // Every compound failed to resolve (invariant 7).
    let mut f = ran(5);
    f.readings_verified = 0;
    f.compounds_unresolved = f.compounds_considered;
    assert!(f.why_no_reading().unwrap().contains("MeSH id"));

    // No paper had any piece at all, full text or abstract.
    let mut f = ran(5);
    f.readings_verified = 0;
    f.papers_read = 0;
    assert!(
        f.why_no_reading()
            .unwrap()
            .contains("no paper had a piece to read")
    );

    // Papers read, nothing about the pair — the `D-046` result for both anchors.
    let mut f = ran(5);
    f.readings_verified = 0;
    f.statements_about_a_pair = 0;
    let why = f.why_no_reading().unwrap();
    assert!(
        why.contains("none has a piece naming both a compound and the target"),
        "{why}"
    );

    // Sentences selected, none readable: a missing credential.
    let mut f = ran(5);
    f.readings_verified = 0;
    f.sentences_attempted = 0;
    f.sentences_unread = 6;
    let why = f.why_no_reading().unwrap();
    assert!(why.contains("signed-in tool"), "{why}");

    // Everything read and refused: the only one that is about the papers.
    let mut f = ran(5);
    f.readings_verified = 0;
    let why = f.why_no_reading().unwrap();
    assert!(why.contains("no amount in them passed the checks"), "{why}");
}

/// A thin vocabulary makes a zero a claim about our words.
///
/// `D-049`'s finding carried into the predicate: the funnel can be complete at
/// every other stage and still not license a conclusion, because selection
/// used a list that cannot match how the paper writes the gene.
#[test]
fn a_thin_vocabulary_disqualifies_a_zero_however_full_the_rest_is() {
    let mut f = ran(5);
    f.vocabulary = GeneVocabularyBasis::SymbolsOnly { names: 1 };
    f.readings_verified = 0;

    assert!(f.was_run());
    assert!(!f.zero_is_about_the_literature());
    let why = f.why_no_reading().unwrap();
    assert!(why.contains("our words"), "{why}");
    assert!(why.contains("symbols only"), "{why}");
}

/// An unread sentence never counts as an absent effect size.
#[test]
fn an_unread_sentence_disqualifies_a_zero() {
    let mut f = ran(5);
    f.sentences_unread = 1;
    assert!(
        !f.zero_is_about_the_literature(),
        "one unread sentence is enough: the run is short of data, not of effects"
    );
}

/// Refusals are counted per rule, so a report can name what decided.
///
/// `D-042`: a flat list whose first entry gets quoted explained a clozapine
/// failure with the one match held not to be a hazard. Counting by rule means
/// the reader sees the distribution rather than whichever came first.
#[test]
fn refusals_are_counted_by_the_rule_that_decided() {
    let mut f = ran(5);
    f.readings_verified = 0;
    f.refused_by_rule.insert("roles swapped".into(), 4);
    f.refused_by_rule.insert("not an effect size".into(), 2);

    assert_eq!(f.refused_by_rule.values().sum::<usize>(), 6);
    assert_eq!(f.refused_by_rule.len(), 2);
    // Ordered, so a snapshot of the report is stable.
    let keys: Vec<&String> = f.refused_by_rule.keys().collect();
    assert!(keys[0] < keys[1]);
}

/// The funnel survives a round trip, so an emitted report carries it.
#[test]
fn the_funnel_is_in_the_emitted_json() {
    let f = ran(5);
    let json = serde_json::to_string(&f).unwrap();
    assert!(json.contains("papers_read"), "{json}");
    assert!(json.contains("hgnc_record"), "{json}");
    let back: ExtractionFunnel = serde_json::from_str(&json).unwrap();
    assert_eq!(back, f);
}
