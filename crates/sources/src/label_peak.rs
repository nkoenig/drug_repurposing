//! A drug's peak blood level at a dose its label states, read from that label
//! (`D-087`).
//!
//! openFDA carries pharmacokinetics as prose. A signed-in model proposes the
//! sentence that states a peak and the figures in it; [`check`] keeps the
//! proposal only where the label bears it out: the quote is verbatim in the
//! pharmacokinetics text, and the number, its unit and the dose stand in
//! that sentence as [`check`] describes. The model never
//! compares anything (invariant 5). Its readings are not scored against a
//! gold set, and every record that rests on one says so.
//!
//! The molecular weight is read from the label's description section by a
//! fixed phrase, with no model.

use dr_core::exposure::{Concentration, ConcentrationUnit, PlasmaPeak};
use serde::Deserialize;
use serde_json::json;

use crate::http::Fetcher;
use crate::openfda::OpenFdaLabel;
use crate::reader::{ReaderModel, cli};

/// The cache purpose a peak reading is kept under.
pub const PURPOSE: &str = "label-peak";

pub const SYSTEM_PROMPT: &str = "You read the pharmacokinetics text of one FDA drug label. Find a sentence that states \
     the peak (maximum) plasma, serum or blood concentration of the drug itself, in adults, \
     after a stated dose within the label's recommended dosing. Do not report a metabolite's \
     level, a level in children or in organ impairment, a trough or average level, an AUC, or a \
     level after an overdose. If the text states several, report the one for the highest \
     recommended dose. Copy the sentence exactly as written. Give the number and the unit \
     exactly as the sentence writes them, and the dose exactly as the text writes it. If the \
     text states no such level, or only a range, answer found=false.";

/// What the model is asked to return.
pub fn response_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["found", "quote", "value", "unit", "dose"],
        "properties": {
            "found": { "type": "boolean" },
            "quote": { "type": "string" },
            "value": { "type": "string" },
            "unit": { "type": "string" },
            "dose": { "type": "string" }
        }
    })
}

/// A model's proposal. A reading, not evidence, until [`check`] passes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeakProposal {
    pub found: bool,
    #[serde(default)]
    pub quote: String,
    /// The number as the sentence writes it, so it can be found there.
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub dose: String,
}

/// The label text a peak is read from: section 12.3, or the older
/// clinical-pharmacology section when the label has no 12.3. `None` when the
/// label has neither.
pub fn pharmacokinetics_text(label: &OpenFdaLabel) -> Option<String> {
    [&label.pharmacokinetics, &label.clinical_pharmacology]
        .into_iter()
        .find(|section| section.iter().any(|t| !t.trim().is_empty()))
        .map(|section| section.join("\n"))
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A number directly followed by a concentration unit, as a sentence
/// writes it.
#[derive(Debug, Clone, PartialEq)]
struct Figure {
    /// The number as written, thousands separators included.
    number: String,
    unit: ConcentrationUnit,
    /// Byte offsets of the number's start and the unit's end.
    start: usize,
    end: usize,
}

/// Every concentration figure in `sentence`: a whole number token, at most
/// one space, and a unit [`ConcentrationUnit::parse`] reads, compared whole.
/// `300 mg` is not one, and neither is the `200` inside `3,200 ng/mL`.
fn figures(sentence: &str) -> Vec<Figure> {
    let chars: Vec<(usize, char)> = sentence.char_indices().collect();
    let at = |k: usize| chars.get(k).map(|(_, c)| *c);
    let byte = |k: usize| chars.get(k).map_or(sentence.len(), |(b, _)| *b);
    let mut out = Vec::new();
    let mut k = 0;
    while k < chars.len() {
        if !chars[k].1.is_ascii_digit() {
            k += 1;
            continue;
        }
        let start = k;
        while at(k).is_some_and(|c| c.is_ascii_digit())
            || (matches!(at(k), Some('.' | ',')) && at(k + 1).is_some_and(|c| c.is_ascii_digit()))
        {
            k += 1;
        }
        let number_end = k;
        let mut u = k;
        if at(u) == Some(' ') {
            u += 1;
        }
        let unit_start = u;
        while at(u).is_some_and(|c| c.is_alphabetic() || c == '/') {
            u += 1;
        }
        if let Some(unit) = ConcentrationUnit::parse(&sentence[byte(unit_start)..byte(u)]) {
            out.push(Figure {
                number: sentence[byte(start)..byte(number_end)].to_string(),
                unit,
                start: byte(start),
                end: byte(u),
            });
            k = u;
        }
    }
    out
}

/// Whether `before` ends, or `after` begins, in a way that makes the figure
/// between them one end of a range.
fn is_one_end_of_a_range(before: &str, after: &str) -> bool {
    const JOINERS: [&str; 4] = ["to", "-", "\u{2013}", "\u{2014}"];
    let b = before.trim_end();
    let ends_a_range = JOINERS.iter().any(|j| {
        b.strip_suffix(j).is_some_and(|rest| {
            // `to` must be the word, and a number or a unit must precede it.
            let rest_trimmed = rest.trim_end();
            (*j != "to" || rest.len() != rest_trimmed.len())
                && rest_trimmed
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric())
                && rest_trimmed.chars().any(|c| c.is_ascii_digit())
        })
    });
    let a = after.trim_start();
    let starts_a_range = JOINERS.iter().any(|j| {
        a.strip_prefix(j).is_some_and(|rest| {
            rest.trim_start()
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
        })
    });
    ends_a_range || starts_a_range
}

/// Keep a proposal only where the label bears it out. `Err` says which
/// check it failed.
///
/// The quote must be verbatim in `text`; the value and unit must stand
/// together in it as one figure, exactly once; that figure must not be one
/// end of a range; when the sentence states more than one level, the figure
/// must be followed by `of <drug_name>`, so a metabolite's level is refused;
/// and the dose must be in the same sentence. None of this shows the
/// sentence is about adults at a recommended dose: that rests on the reader.
pub fn check(
    proposal: &PeakProposal,
    text: &str,
    drug_name: &str,
    label_name: &str,
    read_by: &str,
) -> Result<PlasmaPeak, String> {
    if !proposal.found {
        return Err("the reader found no peak level in the label's pharmacokinetics text".into());
    }
    let hay = squeeze(text);
    let quote = squeeze(&proposal.quote);
    if quote.is_empty() || !hay.contains(&quote) {
        return Err("the reader's quote is not in the label verbatim".into());
    }
    let value = proposal.value.trim();
    let unit = ConcentrationUnit::parse(&proposal.unit)
        .ok_or_else(|| format!("`{}` is not a concentration unit this reads", proposal.unit))?;
    let all = figures(&quote);
    let mut matching = all.iter().filter(|f| f.number == value && f.unit == unit);
    let (Some(figure), None) = (matching.next(), matching.next()) else {
        return Err(format!(
            "`{value} {}` is not in the quoted sentence as one figure, exactly once",
            proposal.unit
        ));
    };
    if is_one_end_of_a_range(&quote[..figure.start], &quote[figure.end..]) {
        return Err(format!(
            "`{value} {}` is one end of a range, and a range is not a peak",
            proposal.unit
        ));
    }
    if all.len() > 1 {
        let after = quote[figure.end..].trim_start().to_lowercase();
        let drug = drug_name.trim().to_lowercase();
        let named = after
            .strip_prefix("of ")
            .and_then(|rest| rest.strip_prefix(drug.as_str()))
            .is_some_and(|rest| !rest.chars().next().is_some_and(char::is_alphanumeric));
        if drug.is_empty() || !named {
            return Err(format!(
                "the sentence states more than one level and does not say this one is of {drug_name}"
            ));
        }
    }
    let number: f64 = value
        .replace(',', "")
        .parse()
        .map_err(|_| format!("the reader's value `{value}` is not a number"))?;
    let dose = squeeze(&proposal.dose);
    if dose.is_empty() || !quote.contains(&dose) {
        return Err("the dose the reader gave is not in the quoted sentence".into());
    }
    let level = Concentration::new(number, unit)
        .ok_or_else(|| format!("`{value}` is not a positive concentration"))?;
    Ok(PlasmaPeak {
        level,
        dose,
        quote,
        label: label_name.to_string(),
        read_by: read_by.to_string(),
    })
}

/// The molecular weight a label's description states, in g/mol, when it
/// states exactly one. A label stating two (a salt and its base, say) gives
/// `None`: nothing here can say which one the peak level is of. So does a
/// figure with a thousands separator, in kilodaltons, or given as a range:
/// those are proteins and polymers, and reading `149,000` as 149 would
/// inflate a molar level a thousandfold.
pub fn stated_molecular_weight(label: &OpenFdaLabel) -> Option<f64> {
    const PHRASE: &str = "molecular weight";
    let text = squeeze(&label.description.join(" ")).to_lowercase();
    let mut found: Vec<f64> = Vec::new();
    for (at, _) in text.match_indices(PHRASE) {
        let rest = text[at + PHRASE.len()..].trim_start();
        let rest = ["is", "of", ":", "="]
            .iter()
            .find_map(|w| rest.strip_prefix(w))
            .unwrap_or(rest)
            .trim_start();
        let rest = ["approximately", "about"]
            .iter()
            .find_map(|w| rest.strip_prefix(w))
            .unwrap_or(rest)
            .trim_start();
        let digits: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let digits = digits.trim_end_matches('.');
        let Ok(mw) = digits.parse::<f64>() else {
            continue;
        };
        let after = &rest[digits.len()..];
        let next_is_digit = |s: &str| {
            s.trim_start()
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
        };
        let not_a_small_molecule = after
            .strip_prefix(',')
            .is_some_and(|s| s.chars().next().is_some_and(|c| c.is_ascii_digit()))
            || after.trim_start().starts_with('k')
            || ["to", "-", "\u{2013}", "\u{2014}"].iter().any(|j| {
                after
                    .trim_start()
                    .strip_prefix(j)
                    .is_some_and(next_is_digit)
            });
        if not_a_small_molecule {
            return None;
        }
        if mw >= 10.0 && !found.iter().any(|f| (f - mw).abs() < 0.05) {
            found.push(mw);
        }
    }
    match found.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

/// Read a label's peak blood level. `Err` is the reason no peak is in hand,
/// which is a claim about the label or the reading and never about the drug.
pub async fn read_peak(
    fetcher: &Fetcher,
    reader: &ReaderModel,
    label: &OpenFdaLabel,
) -> Result<PlasmaPeak, String> {
    read_peak_with(fetcher, reader, label, cli::find(reader.provider)).await
}

/// [`read_peak`] with the tool at `bin`, or none installed.
pub async fn read_peak_with(
    fetcher: &Fetcher,
    reader: &ReaderModel,
    label: &OpenFdaLabel,
    bin: Option<std::path::PathBuf>,
) -> Result<PlasmaPeak, String> {
    if !label.is_single_ingredient() {
        return Err(
            "the label is a combination product, so a level cannot be pinned to one drug".into(),
        );
    }
    let Some(text) = pharmacokinetics_text(label) else {
        return Err("the label has no pharmacokinetics or clinical-pharmacology section".into());
    };
    let question = cli::ToolQuestion {
        system: SYSTEM_PROMPT,
        schema: response_schema(),
        user: &text,
        image: None,
    };
    let (answer, _) = cli::ask_cached_with(fetcher, reader, &question, PURPOSE, bin)
        .await
        .map_err(|e| format!("the reader could not be asked: {e}"))?;
    let proposal: PeakProposal = serde_json::from_value(answer)
        .map_err(|e| format!("the reader's answer does not fit the question: {e}"))?;
    let name = format!(
        "{} (SPL set {})",
        label.primary_name(),
        label.set_id.as_deref().unwrap_or("not stated")
    );
    check(
        &proposal,
        &text,
        label.primary_name(),
        &name,
        &format!("{reader}, unscored"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "Allopurinol is approximately 90% absorbed. After a single oral dose of 300 mg \
         allopurinol, maximum plasma levels of about 3 mcg/mL of allopurinol and 6.5 mcg/mL of \
         oxipurinol are produced.";

    fn proposal() -> PeakProposal {
        PeakProposal {
            found: true,
            quote: "After a single oral dose of 300 mg allopurinol, maximum plasma levels of about 3 mcg/mL of allopurinol and 6.5 mcg/mL of oxipurinol are produced.".into(),
            value: "3".into(),
            unit: "mcg/mL".into(),
            dose: "300 mg".into(),
        }
    }

    /// A shell script standing in for Claude Code: it counts its runs and
    /// answers with `answer` as structured output.
    #[cfg(unix)]
    fn stand_in(dir: &std::path::Path, answer: &serde_json::Value) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let result = json!({"type":"result","subtype":"success","is_error":false,
            "structured_output": answer})
        .to_string();
        let p = dir.join("claude");
        std::fs::write(
            &p,
            format!(
                "#!/bin/sh\ncat > /dev/null\necho run >> '{}'\nprintf '%s' '{result}'\n",
                dir.join("runs").display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_label_is_read_once_checked_and_a_wrong_reading_is_refused() {
        use crate::reader::Provider;
        let label = OpenFdaLabel {
            pharmacokinetics: vec![TEXT.into()],
            openfda: crate::openfda::OpenFdaBlock {
                generic_name: vec!["ALLOPURINOL".into()],
                substance_name: vec!["ALLOPURINOL".into()],
                ..Default::default()
            },
            ..OpenFdaLabel::default()
        };
        let reader = ReaderModel::new(Provider::ClaudeCode, "claude-test");
        let (tmp, root) = crate::test_support::scratch("label-peak");
        let fetcher = Fetcher::new(crate::Cache::new(&root)).unwrap();
        let p = proposal();
        let good = json!({"found": true, "quote": p.quote, "value": "3", "unit": "mcg/mL", "dose": "300 mg"});
        let bin = stand_in(tmp.path(), &good);
        for _ in 0..2 {
            let peak = read_peak_with(&fetcher, &reader, &label, Some(bin.clone()))
                .await
                .unwrap();
            assert_eq!(peak.level.value, 3.0);
            assert!(peak.label.starts_with("ALLOPURINOL"));
            assert!(peak.read_by.contains("unscored"));
        }
        // The second reading came from the cache.
        let runs = std::fs::read_to_string(tmp.path().join("runs")).unwrap();
        assert_eq!(runs.lines().count(), 1);

        // A reader that returns the metabolite's level is refused.
        let (tmp, root) = crate::test_support::scratch("label-peak-wrong");
        let fetcher = Fetcher::new(crate::Cache::new(&root)).unwrap();
        let wrong = json!({"found": true, "quote": p.quote, "value": "6.5", "unit": "mcg/mL", "dose": "300 mg"});
        let err = read_peak_with(
            &fetcher,
            &reader,
            &label,
            Some(stand_in(tmp.path(), &wrong)),
        )
        .await
        .unwrap_err();
        assert!(err.contains("does not say this one is of"), "{err}");

        // No tool, no section and a combination are each their own reason.
        let err = read_peak_with(
            &fetcher,
            &ReaderModel::new(Provider::ClaudeCode, "other"),
            &label,
            None,
        )
        .await
        .unwrap_err();
        assert!(err.contains("could not be asked"), "{err}");
        let err = read_peak_with(&fetcher, &reader, &OpenFdaLabel::default(), None)
            .await
            .unwrap_err();
        assert!(err.contains("no pharmacokinetics"), "{err}");
        let mut combination = label.clone();
        combination.openfda.substance_name.push("OTHER".into());
        let err = read_peak_with(&fetcher, &reader, &combination, None)
            .await
            .unwrap_err();
        assert!(err.contains("combination"), "{err}");
    }

    #[test]
    fn a_proposal_the_label_bears_out_becomes_a_peak() {
        let peak = check(&proposal(), TEXT, "ALLOPURINOL", "ALLOPURINOL", "test").unwrap();
        assert_eq!(peak.level.value, 3.0);
        assert_eq!(peak.level.unit, ConcentrationUnit::MicrogramPerMl);
        assert_eq!(peak.dose, "300 mg");
    }

    #[test]
    fn each_check_refuses_with_its_own_reason() {
        let refuse = |edit: fn(&mut PeakProposal), why: &str| {
            let mut p = proposal();
            edit(&mut p);
            let err = check(&p, TEXT, "ALLOPURINOL", "ALLOPURINOL", "test").unwrap_err();
            assert!(err.contains(why), "{err}");
        };
        refuse(|p| p.found = false, "found no peak");
        refuse(
            |p| p.quote = "maximum plasma levels of 30 mcg/mL".into(),
            "not in the label verbatim",
        );
        refuse(|p| p.value = "about 3".into(), "exactly once");
        refuse(|p| p.unit = "units/mL".into(), "not a concentration unit");
        refuse(|p| p.unit = "ng/mL".into(), "exactly once");
        refuse(|p| p.dose = "600 mg".into(), "not in the quoted sentence");
        // The metabolite's level, which the sentence says is of oxipurinol.
        refuse(|p| p.value = "6.5".into(), "does not say this one is of");
        // The dose's number is not a concentration figure, and neither is
        // a number that only stands inside another.
        refuse(|p| p.value = "300".into(), "exactly once");
        refuse(|p| p.value = "30".into(), "exactly once");
        // A unit that only appears inside words (`maximum`) or inside
        // another unit (`g/L` in `mcg/mL`) is not the figure's unit.
        refuse(|p| p.unit = "uM".into(), "exactly once");
        refuse(|p| p.unit = "g/L".into(), "exactly once");
    }

    fn one_sentence(text: &str, value: &str, unit: &str, dose: &str) -> Result<PlasmaPeak, String> {
        let p = PeakProposal {
            found: true,
            quote: text.into(),
            value: value.into(),
            unit: unit.into(),
            dose: dose.into(),
        };
        check(&p, text, "DRUGOL", "DRUGOL", "test")
    }

    #[test]
    fn a_range_a_percentage_and_a_figure_from_another_dose_are_refused() {
        let range = "After 10 mg, Cmax ranged from 3 to 30 \u{3bc}g/mL.";
        assert!(
            one_sentence(range, "30", "\u{3bc}g/mL", "10 mg")
                .unwrap_err()
                .contains("range")
        );
        assert!(one_sentence(range, "3", "\u{3bc}g/mL", "10 mg").is_err());
        let dashed = "After 10 mg, peak levels were 3-30 ng/mL.";
        assert!(
            one_sentence(dashed, "30", "ng/mL", "10 mg")
                .unwrap_err()
                .contains("range")
        );
        let percent = "Drugol is 90% absorbed and after 10 mg peaks at 5 mg/L.";
        assert!(one_sentence(percent, "90", "mg/L", "10 mg").is_err());
        // Two figures and neither tied to the drug by name.
        let overdose = "Peak levels are 5 mg/L after a 10 mg dose; in overdose (500 mg) levels of 3,200 ng/mL occur.";
        assert!(
            one_sentence(overdose, "5", "mg/L", "10 mg")
                .unwrap_err()
                .contains("more than one level")
        );
        assert!(one_sentence(overdose, "200", "ng/mL", "500 mg").is_err());
        // One figure, with its dose in the same sentence, is kept.
        let plain = "After 10 mg, the peak plasma level is 5 mg/L at 2 hours.";
        let peak = one_sentence(plain, "5", "mg/L", "10 mg").unwrap();
        assert_eq!(peak.level.unit, ConcentrationUnit::MicrogramPerMl);
        // A thousands separator is read whole.
        let big = "After 10 mg, the peak plasma level is 3,200 ng/mL.";
        assert_eq!(
            one_sentence(big, "3,200", "ng/mL", "10 mg")
                .unwrap()
                .level
                .value,
            3200.0
        );
    }

    #[test]
    fn a_protein_or_polymer_weight_is_not_read_as_a_small_molecule() {
        let label = |description: &str| OpenFdaLabel {
            description: vec![description.into()],
            ..OpenFdaLabel::default()
        };
        for big in [
            "a molecular weight of approximately 149,000 daltons",
            "molecular weight of 149 kDa",
            "molecular weight of 30.5 kilodaltons",
            "an average molecular weight of 12,000 to 15,000",
            "molecular weight of 400 to 600",
            "molecular weight is 136.11 and the conjugate has a molecular weight of 40 kDa",
        ] {
            assert_eq!(stated_molecular_weight(&label(big)), None, "{big}");
        }
        // Two different figures, however close, are two.
        assert_eq!(
            stated_molecular_weight(&label("molecular weight 165.63; molecular weight 165.2")),
            None
        );
    }

    #[test]
    fn a_molecular_weight_is_read_only_when_the_label_states_exactly_one() {
        let label = |description: &str| OpenFdaLabel {
            description: vec![description.into()],
            ..OpenFdaLabel::default()
        };
        assert_eq!(
            stated_molecular_weight(&label("Its molecular weight is 136.11. It is a powder.")),
            Some(136.11)
        );
        assert_eq!(
            stated_molecular_weight(&label("a molecular weight of approximately 165.63")),
            Some(165.63)
        );
        // The same figure twice is one figure.
        assert_eq!(
            stated_molecular_weight(&label("molecular weight 136.11; molecular weight: 136.11")),
            Some(136.11)
        );
        assert_eq!(
            stated_molecular_weight(&label(
                "The salt has a molecular weight of 165.63 and the base a molecular weight of 129.16."
            )),
            None
        );
        assert_eq!(stated_molecular_weight(&label("A white powder.")), None);
    }

    #[test]
    fn the_older_section_is_read_only_when_there_is_no_12_3() {
        let both = OpenFdaLabel {
            pharmacokinetics: vec!["new".into()],
            clinical_pharmacology: vec!["old".into()],
            ..OpenFdaLabel::default()
        };
        assert_eq!(pharmacokinetics_text(&both).as_deref(), Some("new"));
        let old = OpenFdaLabel {
            clinical_pharmacology: vec!["old".into()],
            ..OpenFdaLabel::default()
        };
        assert_eq!(pharmacokinetics_text(&old).as_deref(), Some("old"));
        assert_eq!(pharmacokinetics_text(&OpenFdaLabel::default()), None);
    }
}
