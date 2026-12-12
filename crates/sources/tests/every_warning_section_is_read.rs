//! `OQ-19`: a label section the struct declares, the doc comment promises, and
//! nothing reads.
//!
//! `OpenFdaLabel` declared `warnings_and_precautions` and `find_warning_matches`
//! scanned it. openFDA calls that section `warnings_and_cautions`, so the field
//! deserialized empty on every modern label and the scan iterated an always-empty
//! vector for a year. Nothing failed: not a test, not a lint, not a type. The
//! hazard scan simply returned no matches, which is indistinguishable from a
//! clean label.
//!
//! Two different mistakes made that possible, so there are two kinds of test
//! here:
//!
//! 1. **A field name is only as real as the key the API sends.** A fixture in
//!    the API's own shape is the only thing that catches a misspelled key, which
//!    is why `a_real_shaped_label_is_read_through_every_section` uses raw JSON
//!    rather than struct literals. A struct literal would have passed happily
//!    for the whole life of the bug.
//! 2. **A declared section must be scanned.** The source scan below fails the
//!    build if someone adds a `Vec<String>` section to `OpenFdaLabel` without
//!    adding it to `find_warning_matches` — the house pattern from `D-028` and
//!    `D-033`, applied to the defect it was.

use dr_sources::openfda::{LabelSection, OpenFdaLabel};

/// Every section name below was observed in the live cache on 2026-10-30, with
/// the share of 5,902 cached label records carrying it. A name not on this list
/// is one we have never seen openFDA send.
const OBSERVED_SECTIONS: &[(&str, &str)] = &[
    ("adverse_reactions", "66.5%"),
    ("contraindications", "65.0%"),
    ("warnings", "57.6%"),
    ("warnings_and_cautions", "39.0%"),
    ("adverse_reactions_table", "35.1%"),
    ("precautions", "27.4%"),
    ("boxed_warning", "26.2%"),
    ("general_precautions", "13.8%"),
    ("warnings_and_cautions_table", "3.0%"),
    ("precautions_table", "2.5%"),
    ("safe_handling_warning", "1.5%"),
    ("warnings_table", "1.1%"),
    ("boxed_warning_table", "0.1%"),
    ("general_precautions_table", "0.1%"),
];

/// The one section that must never be scanned for a causal hazard: an
/// anti-epileptic's indication text names seizures.
const NEVER_SCANNED: &[&str] = &[
    "indications_and_usage",
    // Not warning sections: how the drug moves through the body and what it
    // is made of. Read for a peak blood level and a molecular weight
    // (`D-087`). All three are keys openFDA sends: on 2026-12-12, of 1,371
    // distinct cached labels, `pharmacokinetics` is on 658, and
    // `clinical_pharmacology` and `description` are on most of the rest
    // (`bench/extract/label_peak_coverage.py` reads all three).
    "pharmacokinetics",
    "clinical_pharmacology",
    "description",
];

fn source() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/openfda.rs"))
        .expect("read crates/sources/src/openfda.rs")
}

/// The body of `find_warning_matches`, so a field mentioned only in a doc
/// comment elsewhere in the file cannot satisfy the scan below.
fn scan_body(src: &str) -> String {
    let start = src
        .find("pub fn find_warning_matches")
        .expect("find_warning_matches still exists");
    let rest = &src[start..];
    let end = rest.find("\n    }\n").expect("function has an end");
    rest[..end].to_string()
}

#[test]
fn a_real_shaped_label_is_read_through_every_section() {
    // Deliberately raw JSON in the API's shape, one distinct keyword per
    // section. A struct literal cannot catch a misspelled serde key, and a
    // misspelled serde key is exactly what `OQ-19` was.
    let json = r#"{
      "id": "oq19-1",
      "openfda": {"generic_name": ["TESTDRUG"], "substance_name": ["TESTDRUG"]},
      "boxed_warning": ["WARNING: alpha"],
      "boxed_warning_table": ["<table>bravo</table>"],
      "contraindications": ["charlie"],
      "warnings_and_cautions": ["delta"],
      "warnings_and_cautions_table": ["<table>echo</table>"],
      "warnings": ["foxtrot"],
      "warnings_table": ["<table>golf</table>"],
      "precautions": ["hotel"],
      "precautions_table": ["<table>india</table>"],
      "general_precautions": ["juliett"],
      "general_precautions_table": ["<table>kilo</table>"],
      "safe_handling_warning": ["lima"],
      "adverse_reactions": ["mike"],
      "adverse_reactions_table": ["<table>november</table>"],
      "indications_and_usage": ["oscar"]
    }"#;

    let lbl: OpenFdaLabel = serde_json::from_str(json).expect("deserialize");

    // Warnings-only mode: this is how Layer 3 calls it in production.
    let warn_only = [
        "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india",
        "juliett", "kilo", "lima",
    ];
    for kw in warn_only {
        let hits = lbl.find_warning_matches(&[kw], false);
        assert_eq!(
            hits.len(),
            1,
            "keyword {kw:?} is in a declared section that find_warning_matches did not read"
        );
    }

    // Adverse reactions only when asked for.
    for kw in ["mike", "november"] {
        assert!(
            lbl.find_warning_matches(&[kw], false).is_empty(),
            "{kw:?} is in adverse_reactions and must not be read in warnings-only mode"
        );
        assert_eq!(
            lbl.find_warning_matches(&[kw], true).len(),
            1,
            "{kw:?} is in adverse_reactions and must be read when asked for"
        );
    }

    // The exclusion this scan exists to guarantee.
    for mode in [false, true] {
        assert!(
            lbl.find_warning_matches(&["oscar"], mode).is_empty(),
            "indications_and_usage must never be scanned for a causal hazard"
        );
    }
}

#[test]
fn the_plr_warnings_section_is_attributed_to_its_real_name() {
    // The regression proper. Before `OQ-19` this label scanned clean.
    let json = r#"{
      "id": "oq19-2",
      "openfda": {"generic_name": ["CANNABIDIOL"]},
      "warnings_and_cautions": ["Somnolence and sedation. Withdrawal of CBD may increase seizure frequency."]
    }"#;
    let lbl: OpenFdaLabel = serde_json::from_str(json).expect("deserialize");

    let hits = lbl.find_warning_matches(&["seizure"], false);
    assert_eq!(
        hits.len(),
        1,
        "a seizure warning in the PLR section is a hit"
    );
    assert_eq!(
        hits[0].section,
        LabelSection::WarningsAndCautions,
        "the match must name the section the API actually sent, not a prose synonym"
    );
    assert_eq!(hits[0].section.as_str(), "warnings_and_cautions");
}

#[test]
fn a_precautions_only_hazard_is_not_a_lesser_hazard() {
    // Pre-PLR labels split hazards across WARNINGS and PRECAUTIONS. 371 cached
    // records hide a hazard keyword in `precautions` with nothing in `warnings`.
    let json = r#"{
      "id": "oq19-3",
      "openfda": {"generic_name": ["OLDFORMAT"]},
      "warnings": ["Use with care in renal impairment."],
      "precautions": ["Cases of rhabdomyolysis have been reported."]
    }"#;
    let lbl: OpenFdaLabel = serde_json::from_str(json).expect("deserialize");

    let hits = lbl.find_warning_matches(&["rhabdomyolysis"], false);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].section, LabelSection::Precautions);
}

#[test]
fn occupational_handling_is_reported_as_its_own_claim() {
    // Scanned, because a Slot 4 that fails closed is the project's preferred
    // error — but distinguishable, because a hazard to the person preparing the
    // dose is not a hazard to the patient taking it.
    let json = r#"{
      "id": "oq19-4",
      "openfda": {"generic_name": ["CYTOTOXIC"]},
      "safe_handling_warning": ["Handle with care; may cause myopathy on exposure."]
    }"#;
    let lbl: OpenFdaLabel = serde_json::from_str(json).expect("deserialize");

    let hits = lbl.find_warning_matches(&["myopathy"], false);
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0].section,
        LabelSection::SafeHandlingWarning,
        "a handling hazard must not be indistinguishable from a patient hazard"
    );
}

#[test]
fn every_declared_section_is_scanned() {
    let src = source();
    let body = scan_body(&src);

    // Pull every `pub <name>: Vec<String>` field off the struct.
    let struct_start = src
        .find("pub struct OpenFdaLabel {")
        .expect("OpenFdaLabel still exists");
    let struct_body = &src[struct_start
        ..struct_start
            + src[struct_start..]
                .find("\n}\n")
                .expect("struct has an end")];

    let mut declared: Vec<String> = Vec::new();
    for line in struct_body.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("pub ")
            && let Some((name, ty)) = rest.split_once(": ")
            && ty.trim_end_matches(',') == "Vec<String>"
        {
            declared.push(name.to_string());
        }
    }

    assert!(
        declared.len() >= 14,
        "expected the full set of label sections, found {}: {declared:?}",
        declared.len()
    );

    for name in &declared {
        if NEVER_SCANNED.contains(&name.as_str()) {
            assert!(
                !body.contains(&format!("self.{name}")),
                "{name} must never be scanned for a causal hazard, but \
                 find_warning_matches reads it"
            );
            continue;
        }
        assert!(
            body.contains(&format!("self.{name}")),
            "OpenFdaLabel declares `{name}` and find_warning_matches never reads it. \
             That is OQ-19: a section the struct names and the scan silently skips. \
             Add it to the sections list, or add it to NEVER_SCANNED with a reason."
        );
    }
}

#[test]
fn no_section_is_named_by_a_key_openfda_does_not_send() {
    let src = source();
    let struct_start = src
        .find("pub struct OpenFdaLabel {")
        .expect("OpenFdaLabel still exists");
    let struct_body = &src[struct_start
        ..struct_start
            + src[struct_start..]
                .find("\n}\n")
                .expect("struct has an end")];

    let observed: Vec<&str> = OBSERVED_SECTIONS
        .iter()
        .map(|(n, _)| *n)
        .chain(NEVER_SCANNED.iter().copied())
        .collect();

    for line in struct_body.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("pub ")
            && let Some((name, ty)) = rest.split_once(": ")
            && ty.trim_end_matches(',') == "Vec<String>"
        {
            assert!(
                observed.contains(&name),
                "`{name}` is not a key openFDA has ever been observed to send. \
                 `warnings_and_precautions` was such a field: declared, scanned, \
                 and empty on all 5,902 cached label records. If openFDA really \
                 sends `{name}`, add it to OBSERVED_SECTIONS with its measured share."
            );
        }
    }

    // And the specific dead field does not come back as a field. The name is
    // still allowed in prose, because the comments explaining why it is gone
    // are the most useful thing in this module.
    assert!(
        !struct_body.contains("pub warnings_and_precautions:"),
        "`warnings_and_precautions` is not an openFDA key (0 of 5,902 cached \
         records). The PLR section is `warnings_and_cautions`."
    );
    assert!(
        !scan_body(&src).contains("self.warnings_and_precautions"),
        "find_warning_matches is reading `warnings_and_precautions` again, which \
         is a vector that is always empty"
    );
}

#[test]
fn a_drug_class_name_is_not_a_hazard() {
    // `OQ-19`: making `warnings_and_cautions` readable immediately started
    // matching `epilep` inside `antiepileptic`, which is a class name and the
    // opposite of a hazard. 19 of the 1,381 newly-exposed cached records are
    // this and nothing else.
    let json = r#"{
      "id": "oq19-5",
      "openfda": {"generic_name": ["SOMEDRUG"]},
      "warnings_and_cautions": ["Table 2: Risk of Suicidal Thoughts or Behaviors by Indication for Antiepileptic Drugs in the Pooled Analysis"]
    }"#;
    let lbl: OpenFdaLabel = serde_json::from_str(json).expect("deserialize");
    assert!(
        lbl.find_warning_matches(&["epilep"], false).is_empty(),
        "`antiepileptic` names a drug class, not a hazard"
    );

    // But a real mention in the same label still matches, so the rule removes
    // the artifact rather than the section.
    let json = r#"{
      "id": "oq19-6",
      "openfda": {"generic_name": ["SOMEDRUG"]},
      "warnings_and_cautions": ["Antiepileptic drugs were pooled. Cases of epilepsy have been reported."]
    }"#;
    let lbl: OpenFdaLabel = serde_json::from_str(json).expect("deserialize");
    assert_eq!(
        lbl.find_warning_matches(&["epilep"], false).len(),
        1,
        "a real mention after an anti- compound must still be found"
    );
}

#[test]
fn a_hazard_named_by_a_longer_word_is_still_a_hazard() {
    // Why the rule above is an `anti-` rule and not a word-boundary rule. A
    // boundary test would silently drop all three of these.
    for (text, kw) in [
        (
            "Progressive multifocal leukoencephalopathy has occurred.",
            "encephalopathy",
        ),
        ("Dermatomyositis was reported in two patients.", "myositis"),
        ("Dilated cardiomyopathy has been observed.", "myopathy"),
    ] {
        let json = format!(
            r#"{{"id":"oq19-7","openfda":{{"generic_name":["X"]}},"warnings_and_cautions":[{}]}}"#,
            serde_json::to_string(text).unwrap()
        );
        let lbl: OpenFdaLabel = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(
            lbl.find_warning_matches(&[kw], false).len(),
            1,
            "{kw:?} inside a longer clinical term is still a hazard: {text:?}"
        );
    }
}
