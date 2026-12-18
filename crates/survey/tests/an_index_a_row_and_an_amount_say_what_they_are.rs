//! `D-092`: the six indexes by name, one paper as one row whichever way it
//! was first listed, and an amount in words.

use dr_survey::search::merge;
use dr_survey::{Access, Amount, Index, Mention, Pair, PaperRow};

#[test]
fn an_index_is_named_on_the_command_line_and_an_unknown_name_lists_them() {
    for index in Index::ALL {
        assert_eq!(index.slug().parse::<Index>(), Ok(index));
        assert!(!index.label().is_empty() && !index.covers().is_empty());
    }
    assert_eq!(" PubMed ".parse::<Index>(), Ok(Index::PubMed));
    let err = "scopus".parse::<Index>().unwrap_err();
    assert!(
        err.contains("\"scopus\" is not a publication index")
            && err.contains("europe-pmc, pubmed, pmc, pubtator, crossref, doaj"),
        "{err}"
    );
}

#[test]
fn a_row_first_listed_by_doi_takes_what_a_later_index_knows() {
    let mut by_doi = PaperRow::of_pmid(1, "A paper", Some("10.1000/example"), None, vec![]);
    // As Crossref lists it: a DOI and no PMID.
    by_doi.pmid = None;
    by_doi.key = "DOI:10.1000/example".into();
    by_doi.listed_by = vec![Index::Crossref];
    let mut papers = vec![by_doi];

    let pair = Pair {
        compound: "Examplamine".into(),
        gene: "GENE2".into(),
    };
    let mut fuller = PaperRow::of_pmid(
        77,
        "A paper",
        Some("https://doi.org/10.1000/EXAMPLE"),
        Some("PMC9"),
        vec![pair.clone()],
    );
    fuller.access = Access::Open;
    fuller.authors = "A. Author".into();
    fuller.journal = Some("A Journal".into());
    fuller.year = Some(2024);
    fuller.kinds = vec!["Research".into()];
    fuller.abstract_text = Some("An abstract.".into());
    fuller.mention = Mention::Abstract;
    merge(&mut papers, fuller.clone());
    // The same paper again adds nothing.
    merge(&mut papers, fuller);

    assert_eq!(papers.len(), 1, "one paper, one row");
    let row = &papers[0];
    assert_eq!((row.key.as_str(), row.pmid), ("PMID:77", Some(77)));
    assert_eq!(row.pmcid.as_deref(), Some("PMC9"));
    assert_eq!(row.access, Access::Open);
    assert_eq!(row.listed_by, [Index::Crossref, Index::PubTator]);
    assert_eq!(row.wanted_for, [pair]);
    assert_eq!(
        (row.authors.as_str(), row.journal.as_deref(), row.year),
        ("A. Author", Some("A Journal"), Some(2024))
    );
    assert_eq!(row.kinds, ["Research"]);
    assert_eq!(row.abstract_text.as_deref(), Some("An abstract."));
    assert_eq!(row.mention, Mention::Abstract);

    // A different paper is its own row.
    merge(
        &mut papers,
        PaperRow::of_pmid(78, "Another", None, None, vec![]),
    );
    assert_eq!(papers.len(), 2);
    assert!(papers[1].listed_by.is_empty(), "no index listed it");
}

#[test]
fn an_amount_says_its_number_kind_direction_and_what_was_measured() {
    let amount = |magnitude: serde_json::Value, kind: &str, direction: &str, measurand: &str| {
        let a: Amount = serde_json::from_value(serde_json::json!({
            "agent": "Examplamine", "agent_is_a_compound": true, "gene": "GENE2",
            "measured_entity": "GENE2", "measured_entity_is_the_gene_product": true,
            "magnitude": magnitude, "magnitude_kind": kind, "direction": direction,
            "measurand": measurand, "system": "neurons", "condition": "",
            "quote": "a quote"
        }))
        .unwrap();
        a.describe()
    };
    let n = |x: f64| serde_json::json!(x);
    assert_eq!(
        amount(n(1.8), "fold", "increase", "transcript"),
        "1.8-fold increase, mRNA"
    );
    assert_eq!(
        amount(n(40.0), "percent_change", "decrease", "protein"),
        "40.0% decrease, protein"
    );
    assert_eq!(
        amount(
            n(83.0),
            "residual_level",
            "no_change",
            "transcript_and_protein"
        ),
        "83.0% of control (a level, not a change) no change, mRNA and protein"
    );
    assert_eq!(
        amount(
            n(3.5),
            "not_a_magnitude_of_change",
            "not_stated",
            "promoter_reporter"
        ),
        "3.5 (not a change) direction not stated, promoter reporter"
    );
    assert_eq!(
        amount(serde_json::Value::Null, "none", "increase", "activity"),
        "no number (not a change) increase, activity"
    );
    assert!(
        amount(n(2.0), "fold", "increase", "not_a_gene_product")
            .ends_with("not the gene's product")
    );
    assert!(amount(n(2.0), "fold", "increase", "unspecified").ends_with("measurand not stated"));

    // The proposal the check reads carries the same fields.
    let a: Amount = serde_json::from_value(serde_json::json!({
        "agent": "Examplamine", "agent_is_a_compound": true, "gene": "GENE2",
        "measured_entity": "GENE2 mRNA", "measured_entity_is_the_gene_product": true,
        "magnitude": 1.8, "magnitude_kind": "fold", "direction": "increase",
        "measurand": "transcript", "system": "neurons", "condition": "10 uM",
        "quote": "a quote"
    }))
    .unwrap();
    let p = a.proposal();
    assert!(p.supports_effect_size);
    assert_eq!((p.agent.as_str(), p.magnitude), ("Examplamine", Some(1.8)));
    assert_eq!(
        (p.system.as_str(), p.condition.as_str()),
        ("neurons", "10 uM")
    );
}
