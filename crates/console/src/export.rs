//! Saving a case's candidates to a CSV, behind the disclosure check.
//!
//! A stored report carries the whole case: for the CDKL5 anchor that is a
//! real patient's sex, age at onset, nine HPO accessions and seven prior
//! treatments. The export says what the file will hold about the person, in
//! field names and counts and never values, and writes nothing until that has
//! been acknowledged (`D-072`, `OQ-32`).

use dr_layer3::Layer3Report;

/// The CSV a spreadsheet opens cleanly: CRLF and a byte-order mark on
/// Windows, where Excel otherwise misreads UTF-8 and mangles the rows.
pub fn candidates_csv(report: &Layer3Report) -> String {
    let nl = if cfg!(windows) { "\r\n" } else { "\n" };
    let mut out = String::new();
    if cfg!(windows) {
        out.push('\u{feff}');
    }
    let header = [
        "outcome",
        "compound",
        "accession",
        "regulatory_status",
        "target",
        "target_accession",
        "engine",
        "slot1_target",
        "slot2_effect",
        "slot3_tissue",
        "slot4_safety",
    ];
    out.push_str(&header.join(","));
    out.push_str(nl);
    for v in &report.emitted_candidates {
        let c = &v.candidate;
        let row = [
            "emitted".to_string(),
            c.compound().name().to_string(),
            c.compound()
                .status()
                .accession()
                .map(|a| a.to_string())
                .unwrap_or_default(),
            status_tag(c.compound().status()),
            c.target().symbol().to_string(),
            c.target().accession().to_string(),
            v.source_engine.clone(),
            "filled".into(),
            "filled".into(),
            "filled".into(),
            "filled".into(),
        ];
        push_row(&mut out, &row, nl);
    }
    for w in &report.withheld_candidates {
        let row = [
            "withheld".to_string(),
            w.compound.clone(),
            w.compound_ref
                .status()
                .accession()
                .map(|a| a.to_string())
                .unwrap_or_default(),
            status_tag(w.compound_ref.status()),
            w.target.symbol().to_string(),
            w.target.accession().to_string(),
            w.source_engine.clone(),
            w.slots.target_justification.label().into(),
            w.slots.compound_to_target.label().into(),
            w.slots.tissue_context.label().into(),
            w.slots.safety_direction.label().into(),
        ];
        push_row(&mut out, &row, nl);
    }
    out
}

/// The status word the evidence store also records (`approved`,
/// `unresolved`, ...), from the type's own serialized tag.
fn status_tag(s: &dr_core::compound::RegulatoryStatus) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.get("status").and_then(|t| t.as_str()).map(str::to_string))
        .unwrap_or_else(|| "unknown".into())
}

fn push_row(out: &mut String, fields: &[String], nl: &str) {
    let cells: Vec<String> = fields.iter().map(|f| csv_field(f)).collect();
    out.push_str(&cells.join(","));
    out.push_str(nl);
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// What the CSV [`candidates_csv`] writes says about the person the case is
/// about, read off the file being written and nothing else.
///
/// The case's own fields (variant, sex, age at onset, HPO terms, treatments,
/// medications) are not in it. What is: the case id in the file name, and
/// targets that name the disease gene's paralogs, which imply the diagnosis.
/// This used to list the stored report's patient fields as the file's
/// contents, which described a file other than the one being written.
pub fn csv_disclosure(report: &Layer3Report, file_name: &str) -> Vec<String> {
    vec![
        format!(
            "{} emitted and {} withheld candidate row(s): compound, accession, regulatory status, target, engine and the four slot states.",
            report.emitted_candidates.len(),
            report.withheld_candidates.len()
        ),
        "No field of the case is written: not the variant, sex, age at onset, HPO terms, treatments or medications.".into(),
        format!("The file name, {file_name}, carries the case id."),
        format!(
            "The targets are {}'s paralogs, so the file implies the diagnosis. For a rare monogenic case that can identify a person.",
            report.disease_gene.symbol()
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_with_a_comma_or_quote_is_quoted() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a, b"), "\"a, b\"");
        assert_eq!(csv_field("say \"x\""), "\"say \"\"x\"\"\"");
    }
}
