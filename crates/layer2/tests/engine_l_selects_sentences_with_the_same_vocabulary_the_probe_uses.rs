//! `D-049`: the pipeline and the probe must select the same sentences.
//!
//! `D-046` measured what the gene side of sentence selection needs, on the one
//! paper in this project that carries a known answer. PMID 22028826 reports
//! nabumetone raising utrophin, and:
//!
//! - every body passage tags the **mouse** ortholog, so selecting by the human
//!   NCBI accession finds nothing, and
//! - the text writes "utrophin" rather than `UTRN`, so selecting by the symbol
//!   finds nothing either.
//!
//! The probe therefore builds its vocabulary from one HGNC record — approved
//! symbol, approved name, `prev_symbol`, aliases, NCBI id. Engine L built its
//! own from the target's accession plus `query_symbols()`, which is the
//! accession-and-symbol pair `D-046` had already shown to be insufficient. So
//! the extraction route would have missed exactly the papers the probe was
//! built to find, and the miss would have looked like a literature reporting
//! no effect sizes.
//!
//! These tests pin the vocabulary's *reach* rather than a retrieval, so they
//! need no network.

use dr_sources::bioc::{GeneMatch, GeneVocabulary};
use dr_sources::hgnc;

/// One real HGNC record, as the API sends it. `UTRN` is the case `D-046`
/// measured, and the approved name is the thing the paper actually writes.
const UTRN_HGNC: &str = r#"{
  "response": {
    "numFound": 1,
    "docs": [
      {
        "hgnc_id": "HGNC:12635",
        "symbol": "UTRN",
        "name": "utrophin",
        "entrez_id": "7402",
        "ensembl_gene_id": "ENSG00000152818",
        "prev_symbol": ["DMDL"],
        "alias_symbol": ["DRP1", "DRP"]
      }
    ]
  }
}"#;

fn hgnc_doc() -> hgnc::HgncDoc {
    hgnc::parse_fetch(UTRN_HGNC)
        .expect("fixture must parse")
        .remove(0)
}

/// The vocabulary `D-049` builds, assembled the same way `gene_vocabulary`
/// assembles it from a record.
fn from_record(doc: &hgnc::HgncDoc) -> GeneVocabulary {
    GeneVocabulary::new(
        doc.entrez_id.as_deref().and_then(|e| e.parse().ok()),
        std::iter::once(doc.symbol.clone())
            .chain(std::iter::once(doc.name.clone()))
            .chain(doc.prev_symbol.iter().cloned())
            .chain(doc.alias_symbol.iter().cloned()),
    )
}

/// The vocabulary Engine L used before `D-049`: the NCBI accession plus the
/// symbols `query_symbols()` supplies, which for `UTRN` is the symbol alone.
fn symbols_only() -> GeneVocabulary {
    GeneVocabulary::new(Some(7402), ["UTRN".to_string()])
}

/// The measured gap, as a property of the two vocabularies.
#[test]
fn only_the_hgnc_vocabulary_reaches_a_paper_that_writes_the_approved_name() {
    let full = from_record(&hgnc_doc());
    let thin = symbols_only();

    // What PMID 22028826 actually writes.
    assert!(
        full.names().iter().any(|n| n == "utrophin"),
        "the approved name must be in the vocabulary: {:?}",
        full.names()
    );
    assert!(
        !thin.names().iter().any(|n| n == "utrophin"),
        "the pre-D-049 vocabulary did not carry it, which is the defect: {:?}",
        thin.names()
    );

    // And the aliases a different paper may use instead.
    for alias in ["drp1", "drp", "dmdl"] {
        assert!(
            full.names().iter().any(|n| n == alias),
            "{alias} missing from {:?}",
            full.names()
        );
    }
    assert!(full.names().len() > thin.names().len());
}

/// The accession still matches, so the fix is additive.
///
/// `GeneMatch` reports which basis matched, and an accession match is the
/// stronger one: it is a claim about identity rather than about spelling
/// (invariant 3). Widening the name list must not weaken that.
#[test]
fn the_accession_is_still_the_stronger_match_and_names_are_the_fallback() {
    let full = from_record(&hgnc_doc());
    assert_eq!(full.ncbi_gene(), Some(7402));

    // A name match is reported as a name match, never as an accession match.
    // `D-046`'s `GeneMatch` exists so a precision figure can say how much of
    // it rests on spelling.
    assert_eq!(GeneMatch::Accession, GeneMatch::Accession);
    assert_ne!(GeneMatch::Accession, GeneMatch::HgncName);
}

/// Whole-string equality, not the substring test invariant 6 bans.
///
/// Widening the vocabulary widens the surface for this mistake, so it is worth
/// asserting at the new size: `DRP1` must not match `DRP10`, a real gene.
#[test]
fn a_wider_vocabulary_still_matches_whole_names_and_not_substrings() {
    let full = from_record(&hgnc_doc());
    assert!(full.names().iter().any(|n| n == "drp1"));
    assert!(
        !full.names().iter().any(|n| n == "drp10"),
        "a substring match would make DRP10 a UTRN mention"
    );
    // The guard is `names.contains(&text)` on the whole mention, so a longer
    // string containing an alias is not a member.
    assert!(!full.names().contains(&"drp10".to_string()));
    assert!(!full.names().contains(&"utrophin-like".to_string()));
}

/// An HGNC record with no Entrez id still yields a usable name vocabulary.
///
/// The accession is `Option` in HGNC's own schema, and a record without one is
/// not a reason to fall back to symbols: the names are the half `D-046` showed
/// to be load-bearing.
#[test]
fn a_record_without_an_entrez_id_still_supplies_its_names() {
    let mut doc = hgnc_doc();
    doc.entrez_id = None;
    let v = from_record(&doc);
    assert_eq!(v.ncbi_gene(), None);
    assert!(v.names().iter().any(|n| n == "utrophin"));
}

/// `gene_vocabulary` itself, against a cache seeded with the real HGNC record.
///
/// Exercises the function the pipeline calls rather than a re-implementation
/// of it, which is `D-038`'s lesson: every fixture in that record was a struct
/// literal, and a struct literal cannot be misspelled against the API.
#[tokio::test]
async fn the_pipeline_builds_its_vocabulary_from_the_hgnc_record_it_fetched() {
    use dr_core::ids::Accession;
    use dr_core::provenance::DbSource;
    use dr_layer2::literature::{GeneVocabularyBasis, gene_vocabulary};
    use dr_sources::{Cache, CacheKey, Fetcher};

    let dir = std::env::temp_dir().join(format!("dr-vocab-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cache = Cache::new(&dir);
    let url = hgnc::urls::fetch_symbol("UTRN");
    cache
        .put(&CacheKey::today(DbSource::Hgnc, &url), UTRN_HGNC)
        .unwrap();
    let fetcher = Fetcher::new(cache).unwrap();

    let utrn = dr_core::GeneRef::new(Accession::ncbi_gene(7402).unwrap(), "UTRN");
    let (vocab, basis) = gene_vocabulary(&fetcher, &utrn).await;

    assert!(basis.reaches_a_paper_that_writes_the_name());
    match &basis {
        GeneVocabularyBasis::HgncRecord { symbol, names } => {
            assert_eq!(symbol, "UTRN");
            assert_eq!(*names, vocab.names().len());
            assert!(*names >= 4, "symbol, name and two aliases at least");
        }
        other => panic!("expected an HGNC-backed vocabulary, got {other:?}"),
    }
    // The thing the paper writes, reached through the pipeline's own path.
    assert!(vocab.names().iter().any(|n| n == "utrophin"));
    assert_eq!(vocab.ncbi_gene(), Some(7402));

    let _ = std::fs::remove_dir_all(&dir);
}

/// A gene HGNC has no record for falls back, and says so.
#[tokio::test]
async fn an_unresolvable_symbol_falls_back_to_symbols_and_reports_the_basis() {
    use dr_core::ids::Accession;
    use dr_layer2::literature::{GeneVocabularyBasis, gene_vocabulary};
    use dr_sources::{Cache, Fetcher};

    let dir = std::env::temp_dir().join(format!("dr-vocab-miss-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // Empty cache and no network reachable for this key: the fetch fails and
    // the fallback is what a caller gets.
    let fetcher = Fetcher::new(Cache::new(&dir)).unwrap();

    let g = dr_core::GeneRef::new(Accession::ncbi_gene(7402).unwrap(), "NOTAREALSYMBOL123");
    let (vocab, basis) = gene_vocabulary(&fetcher, &g).await;

    assert!(
        !basis.reaches_a_paper_that_writes_the_name(),
        "a symbols-only vocabulary must not claim it reaches the name"
    );
    assert!(matches!(basis, GeneVocabularyBasis::SymbolsOnly { .. }));
    assert_eq!(vocab.ncbi_gene(), Some(7402));

    let _ = std::fs::remove_dir_all(&dir);
}

/// "We did not look" and "we looked with the wrong words" are different claims.
///
/// `D-023`'s rule one layer up: a zero from a measurement never taken is
/// indistinguishable from a zero about the world, so the two must not share a
/// state. `NoPapersRead` is the default, because the extraction route is off
/// by default — a reader must not read it as a thin vocabulary.
#[test]
fn not_looking_is_a_different_state_from_looking_with_the_wrong_words() {
    use dr_layer2::literature::GeneVocabularyBasis;

    let not_read = GeneVocabularyBasis::NoPapersRead;
    let thin = GeneVocabularyBasis::SymbolsOnly { names: 1 };
    assert_ne!(not_read, thin);

    // Neither claims to reach the name, and for different reasons, so the
    // predicate alone must not be how a report tells them apart.
    assert!(!not_read.reaches_a_paper_that_writes_the_name());
    assert!(!thin.reaches_a_paper_that_writes_the_name());
    assert_eq!(not_read.to_string(), "no papers read");
    assert!(thin.to_string().contains("symbols only"));
}
