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
     recommended dose. Copy the sentence exactly as written, its final full stop included. Give the number and the unit \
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

/// Whether `number` is written as one number: digits, an optional decimal
/// part, and commas only as thousands separators. `3,5` is not.
fn is_one_number(number: &str) -> bool {
    let (whole, fraction) = number.split_once('.').unwrap_or((number, "0"));
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or("");
    let digits = |g: &str| !g.is_empty() && g.bytes().all(|b| b.is_ascii_digit());
    digits(fraction)
        && digits(first)
        && (!whole.contains(',') || first.len() <= 3)
        && groups.all(|g| g.len() == 3 && digits(g))
}

/// Whether the text after a unit makes it a different quantity: a
/// concentration times a time (an AUC) or per unit of dose.
fn unit_continues(after: &str) -> bool {
    let a = after.trim_start();
    let time = |s: &str| {
        let s = s.trim_start().to_lowercase();
        ["h", "hr", "hour", "min", "day"].iter().any(|t| {
            s.strip_prefix(t).is_some_and(|rest| {
                !rest.chars().next().is_some_and(|c| c.is_alphabetic())
                    || rest.starts_with('s')
                    || rest.starts_with('r')
            })
        })
    };
    if a.to_lowercase().starts_with("per ") {
        return true;
    }
    // A time abbreviation after a space: `45 ng/mL hr` is an AUC. Only the
    // abbreviations, because a spelled-out `3 mcg/mL hours after dosing` is
    // prose about when the level was reached, not part of the unit.
    if after.starts_with(char::is_whitespace)
        && a.split_whitespace().next().is_some_and(|w| {
            ["h", "h.", "hr", "hr.", "hrs", "min", "mins"].contains(&w.to_lowercase().as_str())
        })
    {
        return true;
    }
    let mut chars = a.chars();
    match chars.next() {
        Some('\u{b7}' | '*' | '\u{2022}' | '\u{22c5}' | '\u{2219}' | '\u{d7}' | '/') => true,
        // `x` as a multiplication sign, and a full stop or hyphen used as one.
        Some('x' | 'X') => time(chars.as_str()),
        Some('.' | '-') => !after.starts_with(' ') && time(chars.as_str()),
        _ => false,
    }
}

/// Every concentration figure in `sentence`: a whole number token, at most
/// one space, and a unit [`ConcentrationUnit::parse`] reads, compared whole.
/// `300 mg` is not one, and neither is the `200` inside `3,200 ng/mL`, a
/// number written `.5` or `12 500`, a length (`200 nm`), or a unit carried
/// on into another quantity (`45 ng/mL·h`).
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
        let number = &sentence[byte(start)..byte(number_end)];
        let written = &sentence[byte(unit_start)..byte(u)];
        // Part of a longer number: `.5`, `1,5` cut short, or `12 500`.
        let before = &sentence[..byte(start)];
        let continues_a_number = before.ends_with(['.', ','])
            || before
                .strip_suffix(' ')
                .is_some_and(|b| b.ends_with(|c: char| c.is_ascii_digit()));
        // A molar unit is written with a capital M; `nm` and `mm` are lengths.
        let a_length = !written.contains('/') && written.ends_with('m');
        if let Some(unit) = ConcentrationUnit::parse(written)
            && is_one_number(number)
            && !continues_a_number
            && !a_length
            && !unit_continues(&sentence[byte(u)..])
        {
            out.push(Figure {
                number: number.to_string(),
                unit,
                start: byte(start),
                end: byte(u),
            });
            k = u;
        }
    }
    out
}

/// Hyphens and dashes a range is written with.
const DASHES: [&str; 7] = [
    "-", "\u{2010}", "\u{2011}", "\u{2012}", "\u{2013}", "\u{2014}", "\u{2212}",
];

/// Whether `text` ends in a number, or a number and its unit.
fn ends_in_a_number(text: &str) -> bool {
    let mut words = text.split_whitespace().rev();
    let starts_with_digit = |w: &str| w.starts_with(|c: char| c.is_ascii_digit());
    match words.next() {
        Some(last) if starts_with_digit(last) => true,
        Some(last) if ConcentrationUnit::parse(last).is_some() => {
            words.next().is_some_and(starts_with_digit)
        }
        _ => false,
    }
}

/// Whether the figure between `before` and `after` is one end of a range, a
/// bound, or a spread, and so not a level.
fn is_not_a_single_level(before: &str, after: &str) -> bool {
    let b = before.trim_end();
    let lower = b.to_lowercase();
    let after_a_word = |word: &str| {
        lower
            .strip_suffix(word)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with(|c: char| !c.is_alphanumeric()))
    };
    let ends_a_range = DASHES
        .iter()
        .any(|j| b.strip_suffix(j).is_some_and(ends_in_a_number))
        || (after_a_word("to") && ends_in_a_number(&b[..b.len() - 2]))
        || (after_a_word("and")
            && ends_in_a_number(&b[..b.len() - 3])
            && lower.contains("between"));
    let a = after.trim_start();
    let then_a_digit = |rest: &str| {
        rest.trim_start()
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    };
    let starts_a_range = DASHES
        .iter()
        .chain(&["to ", "and "])
        .any(|j| a.strip_prefix(j).is_some_and(then_a_digit))
        && (!a.starts_with("and ") || lower.contains("between"));
    const BOUNDS: [&str; 14] = [
        "<",
        ">",
        "\u{2264}",
        "\u{2265}",
        "\u{b1}",
        "+/-",
        "less than",
        "more than",
        "greater than",
        "up to",
        "at least",
        "at most",
        "below",
        "above",
    ];
    let a_bound = BOUNDS.iter().any(|w| {
        if w.chars().all(char::is_alphabetic) || w.contains(' ') {
            after_a_word(w)
        } else {
            lower.ends_with(w)
        }
    });
    ends_a_range || starts_a_range || a_bound
}

/// The sentences of `text`. One ends at a full stop, question mark,
/// exclamation mark or colon that is followed by a space or by the text's
/// end, and carries that mark.
///
/// A full stop used as an abbreviation (`vs. `) therefore ends a sentence
/// here too, so such a label is **refused** by [`is_one_sentence_of`] rather
/// than read across the break (`D-087`): reading across it is how a quote cut
/// at `vs` drops the second level in `30 mcg/mL vs. 3 mcg/mL` and turns a
/// refusal into an acceptance.
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (k, c) in text.char_indices() {
        if !matches!(c, '.' | '?' | '!' | ':') {
            continue;
        }
        let end = k + c.len_utf8();
        let next = text[end..].chars().next();
        if next.is_none_or(char::is_whitespace) {
            out.push(text[start..end].trim());
            start = end;
        }
    }
    if start < text.len() {
        out.push(text[start..].trim());
    }
    out.retain(|s| !s.is_empty());
    out
}

/// Whether `quote` is exactly one sentence of `hay`, its end mark included.
///
/// Both halves of "one whole sentence" are this one comparison, because the
/// two checks this replaced disagreed: a quote running over a sentence's end
/// was caught only where the next sentence began with a capital letter, so
/// `... after 5 g.` run on from a dose sentence was kept and printed that
/// dose against this sentence's level.
fn is_one_sentence_of(hay: &str, quote: &str) -> bool {
    let q = quote.trim();
    sentences(hay).into_iter().any(|s| s == q)
}

/// The units an amount of drug is written in.
const DOSE_UNITS: [&str; 7] = ["mg", "g", "mcg", "ug", "\u{b5}g", "\u{3bc}g", "ng"];

/// Whether `unit`, as written after a number, is an amount of drug: a mass,
/// on its own or per kilogram or square metre.
fn is_a_dose_unit(unit: &str) -> bool {
    let unit = unit.trim_start().to_lowercase();
    let base = ["/kg", "/m2", "/m\u{b2}"]
        .iter()
        .find_map(|per| unit.strip_suffix(per))
        .unwrap_or(&unit);
    DOSE_UNITS.contains(&base)
}

/// How many amounts of drug `sentence` states.
///
/// A sentence stating two is refused, because nothing here can say which of
/// them produced the level: `doses of 100 mg and 300 mg ... peak plasma
/// concentrations of 1.1 and 3.3 mcg/mL` would otherwise print 3.3 mcg/mL
/// against 100 mg, and the dose is the whole of what the record shows a
/// person about where the level came from.
fn doses_stated(sentence: &str) -> usize {
    let chars: Vec<(usize, char)> = sentence.char_indices().collect();
    let at = |k: usize| chars.get(k).map(|(_, c)| *c);
    let byte = |k: usize| chars.get(k).map_or(sentence.len(), |(b, _)| *b);
    let mut found = 0;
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
        while at(u)
            .is_some_and(|c| c.is_alphabetic() || c == '/' || c.is_ascii_digit() || c == '\u{b2}')
        {
            u += 1;
        }
        let number = &sentence[byte(start)..byte(number_end)];
        let written = &sentence[byte(unit_start)..byte(u)];
        let before = &sentence[..byte(start)];
        let continues_a_number = before.ends_with(['.', ','])
            || before
                .strip_suffix(' ')
                .is_some_and(|b| b.ends_with(|c: char| c.is_ascii_digit()));
        if is_a_dose_unit(written) && is_one_number(number) && !continues_a_number {
            found += 1;
            k = u;
        }
    }
    found
}

/// Whether `dose` is written as an amount (`300 mg`, `5 mg/kg`) and stands
/// in `quote` whole, not inside a longer number or unit.
fn dose_stands_whole(quote: &str, dose: &str) -> bool {
    const UNITS: [&str; 7] = DOSE_UNITS;
    let split = dose
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(dose.len());
    let (number, unit) = dose.split_at(split);
    let unit = unit.trim_start().to_lowercase();
    let base = ["/kg", "/m2", "/m\u{b2}"]
        .iter()
        .find_map(|per| unit.strip_suffix(per))
        .unwrap_or(&unit);
    if !is_one_number(number) || !UNITS.contains(&base) {
        return false;
    }
    quote.match_indices(dose).any(|(at, _)| {
        let before = &quote[..at];
        let after = &quote[at + dose.len()..];
        !before.ends_with(|c: char| c.is_alphanumeric() || c == '.' || c == ',')
            && !after.starts_with(|c: char| c.is_alphanumeric() || c == '/')
    })
}

/// Words that may follow the drug's name when a level is said to be "of" it.
/// Anything else (`glucuronide`, `sulfoxide`) may name another compound.
const AFTER_THE_DRUG: [&str; 15] = [
    "and", "or", "are", "is", "was", "were", "occur", "occurs", "occurred", "tablet", "tablets",
    "capsule", "capsules", "in", "after",
];

/// Whether `text` begins with `drug` as a whole name, not the first part of
/// another compound's.
fn begins_with_the_drug(text: &str, drug: &str) -> bool {
    text.strip_prefix(drug).is_some_and(|rest| {
        if rest.starts_with(|c: char| c.is_alphanumeric() || c == '-') {
            return false;
        }
        let next: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '-')
            .collect();
        next.is_empty() || AFTER_THE_DRUG.contains(&next.as_str())
    })
}

/// Keep a proposal only where the label bears it out. `Err` says which
/// check it failed.
///
/// - The quote is whole sentences of `text`, verbatim, and one sentence.
/// - It says peak or maximum, names the drug, and does not say metabolite.
/// - The value and unit stand together in it as one figure, exactly once,
///   and that figure is not a range's end, a bound or a spread.
/// - When it states more than one level, the figure is followed by
///   `of <drug_name>`.
/// - The dose is an amount standing whole in the same sentence.
///
/// None of this shows the sentence is about adults at a recommended dose by
/// the route a patient would take: that rests on the reader.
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
    if !is_one_sentence_of(&hay, &quote) {
        return Err("the reader's quote is not one whole sentence of the label".into());
    }
    let lower = quote.to_lowercase();
    if !["peak", "maximum", "maximal", "cmax", "c max"]
        .iter()
        .any(|w| lower.contains(w))
    {
        return Err("the quoted sentence does not say the level is a peak or maximum".into());
    }
    let drug = drug_name.trim().to_lowercase();
    let names_the_drug = !drug.is_empty()
        && lower.match_indices(&drug).any(|(at, _)| {
            !lower[..at].ends_with(|c: char| c.is_alphanumeric())
                && !lower[at + drug.len()..].starts_with(|c: char| c.is_alphanumeric())
        });
    if !names_the_drug {
        return Err(format!("the quoted sentence does not name {drug_name}"));
    }
    if lower.contains("metabolite") {
        return Err(
            "the quoted sentence speaks of a metabolite, so the level may not be the drug's".into(),
        );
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
    if is_not_a_single_level(&quote[..figure.start], &quote[figure.end..]) {
        return Err(format!(
            "`{value} {}` is one end of a range, a bound or a spread, not a level",
            proposal.unit
        ));
    }
    if all.len() > 1 {
        let after = lower[figure.end..].trim_start();
        let named = after
            .strip_prefix("of ")
            .is_some_and(|rest| begins_with_the_drug(rest, &drug));
        if !named {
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
    if !dose_stands_whole(&quote, &dose) {
        return Err("the dose the reader gave is not an amount in the quoted sentence".into());
    }
    if doses_stated(&quote) > 1 {
        return Err(
            "the quoted sentence states more than one dose, so it does not say which produced \
             this level"
                .into(),
        );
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
/// states exactly one. A label stating two gives `None`, whether the two
/// stand in one clause (a salt and its base, say) or under two mentions of
/// the phrase: nothing here can say which one the peak level is of. So does a
/// figure with a thousands separator, in kilodaltons, or given as a range:
/// those are proteins and polymers, and reading `149,000` as 149 would
/// inflate a molar level a thousandfold.
///
/// The weight is the first number in the clause after the phrase that
/// follows `is`, `of`, `:` or `=`, so `The molecular weight of allopurinol
/// is 136.11` is read, and a number inside a chemical name (`of 4H-...`) is
/// not.
pub fn stated_molecular_weight(label: &OpenFdaLabel) -> Option<f64> {
    const PHRASE: &str = "molecular weight";
    let text = squeeze(&label.description.join(" ")).to_lowercase();
    let mut found: Vec<f64> = Vec::new();
    for (at, _) in text.match_indices(PHRASE) {
        let rest = &text[at + PHRASE.len()..];
        // The clause: up to a semicolon, or a full stop that ends a sentence.
        let end = rest
            .char_indices()
            .find(|(k, c)| {
                *c == ';' || (*c == '.' && !rest[k + 1..].starts_with(|n: char| n.is_ascii_digit()))
            })
            .map_or(rest.len(), |(k, _)| k);
        let clause = &rest[..end];
        // Two weights in one clause: a salt's and its base's, an anhydrate's
        // and a monohydrate's, or one in brackets after the other. Which the
        // peak level is of is not stated, and taking the smaller overstates a
        // molar level by the difference (129.16 against 165.63 is 28%), so the
        // whole label gives none. The loop below reads the clause's *first*
        // weight, which is why the count cannot be left to it.
        let plainly_a_number = |t: &str| {
            let t = t.trim_end_matches('.');
            !t.is_empty()
                && t.chars().all(|c| c.is_ascii_digit() || c == '.')
                && t.parse::<f64>().is_ok_and(|n| n >= 10.0)
        };
        if clause
            .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ','))
            .filter(|t| plainly_a_number(t))
            .count()
            > 1
        {
            return None;
        }
        let mut weight: Option<(f64, &str)> = None;
        let mut prev = "";
        let mut offset = 0;
        for word in clause.split(' ') {
            let here = offset;
            offset += word.len() + 1;
            let bare = word.trim_start_matches('(');
            let introduced = here == 0
                || bare.len() < word.len()
                || ["is", "of", ":", "=", "approximately", "about", "weight"]
                    .contains(&prev.trim_end_matches(':'))
                || prev.ends_with(':');
            prev = word;
            let digits: String = bare
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let digits = digits.trim_end_matches('.');
            let Ok(mw) = digits.parse::<f64>() else {
                continue;
            };
            if !introduced {
                continue;
            }
            let after_in_word = &bare[digits.len()..];
            // `4h-pyrazolo`, `17-alpha`: a number inside a chemical name.
            if after_in_word.starts_with(|c: char| c.is_alphabetic() && c != 'k')
                || (after_in_word.starts_with('-')
                    && after_in_word[1..].starts_with(|c: char| c.is_alphabetic()))
            {
                continue;
            }
            let tail =
                &clause[(here + (word.len() - bare.len()) + digits.len()).min(clause.len())..];
            weight = Some((mw, tail));
            break;
        }
        let Some((mw, after)) = weight else {
            continue;
        };
        let next_is_digit = |s: &str| {
            s.trim_start()
                .trim_start_matches('(')
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
        };
        let not_one_small_molecule = after
            .strip_prefix(',')
            .is_some_and(|s| s.chars().next().is_some_and(|c| c.is_ascii_digit()))
            || after.trim_start().starts_with('k')
            || DASHES
                .iter()
                .chain(&["to"])
                .any(|j| after.trim_start().strip_prefix(j).is_some_and(next_is_digit))
            // A second figure in brackets: `400.0 (363.5 as the free base)`.
            || (after.trim_start().starts_with('(') && next_is_digit(after));
        if not_one_small_molecule {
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
        refuse(
            |p| p.dose = "600 mg".into(),
            "not an amount in the quoted sentence",
        );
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
        quoted(text, text, value, unit, dose)
    }

    fn quoted(
        text: &str,
        quote: &str,
        value: &str,
        unit: &str,
        dose: &str,
    ) -> Result<PlasmaPeak, String> {
        let p = PeakProposal {
            found: true,
            quote: quote.into(),
            value: value.into(),
            unit: unit.into(),
            dose: dose.into(),
        };
        check(&p, text, "DRUGOL", "DRUGOL", "test")
    }

    /// Each of these was kept by an earlier version of the checks and each
    /// puts a wrong figure or a wrong dose on a `reachable` record.
    #[test]
    fn a_second_sentence_an_auc_two_doses_and_two_weights_are_refused() {
        // A second sentence beginning with a figure, run on from the first.
        let two = "Drugol is well absorbed. The recommended dose of drugol is 10 mg daily. \
                   90 mcg/mL is the maximum plasma level after 5 g.";
        let run_on = "The recommended dose of drugol is 10 mg daily. 90 mcg/mL is the maximum \
                      plasma level after 5 g.";
        let why = quoted(two, run_on, "90", "mcg/mL", "10 mg").unwrap_err();
        assert!(why.contains("one whole sentence"), "{why}");

        // An AUC whose time unit follows a space.
        let auc = "After 10 mg of drugol, the maximum exposure was 45 ng/mL hr in adults.";
        let why = quoted(auc, auc, "45", "ng/mL", "10 mg").unwrap_err();
        assert!(why.contains("exactly once"), "{why}");
        // The same sentence without the time unit is a level.
        let level = "After 10 mg of drugol, the maximum level was 45 ng/mL in adults.";
        assert!(quoted(level, level, "45", "ng/mL", "10 mg").is_ok());
        // A time spelled out is prose about when the level was reached.
        let when = "After 10 mg of drugol, the maximum level was 45 ng/mL hours after dosing.";
        assert!(quoted(when, when, "45", "ng/mL", "10 mg").is_ok());

        // Two doses in one sentence: which produced the level is not stated.
        let both = "Following single oral doses of 100 mg and 300 mg of drugol, mean peak \
                    plasma concentrations of 3.3 mcg/mL were achieved.";
        for dose in ["100 mg", "300 mg"] {
            let why = quoted(both, both, "3.3", "mcg/mL", dose).unwrap_err();
            assert!(why.contains("more than one dose"), "{why}");
        }

        // Two weights in one clause, in each of the three ways a label writes
        // them. Taking the smaller overstates a molar level by 28%.
        for description in [
            "The free base has a molecular weight of 129.16 and the hydrochloride salt 165.63.",
            "Molecular weight: 165.63 (salt), 129.16 (base).",
            "The molecular weight of the anhydrous free base is 129.16 while that of the \
             monohydrate is 147.17.",
        ] {
            let label = OpenFdaLabel {
                description: vec![description.into()],
                ..OpenFdaLabel::default()
            };
            assert_eq!(stated_molecular_weight(&label), None, "{description}");
        }
    }

    #[test]
    fn a_range_a_percentage_and_a_figure_from_another_dose_are_refused() {
        let range = "After 10 mg of drugol, Cmax ranged from 3 to 30 \u{3bc}g/mL.";
        assert!(
            one_sentence(range, "30", "\u{3bc}g/mL", "10 mg")
                .unwrap_err()
                .contains("range")
        );
        assert!(one_sentence(range, "3", "\u{3bc}g/mL", "10 mg").is_err());
        for dashed in [
            "After 10 mg of drugol, peak levels were 3-30 ng/mL.",
            "After 10 mg of drugol, peak levels were 3\u{2010}30 ng/mL.",
            "After 10 mg of drugol, peak levels were 3\u{2212}30 ng/mL.",
            "After 10 mg of drugol, peak levels were between 3 and 30 ng/mL.",
        ] {
            assert!(
                one_sentence(dashed, "30", "ng/mL", "10 mg")
                    .unwrap_err()
                    .contains("range"),
                "{dashed}"
            );
        }
        let percent = "Drugol is 90% absorbed and after 10 mg peaks at 5 mg/L.";
        assert!(one_sentence(percent, "90", "mg/L", "10 mg").is_err());
        // Two figures and neither tied to the drug by name.
        let overdose = "Peak levels of drugol are 5 mg/L after a 10 mg dose; in overdose (500 mg) levels of 3,200 ng/mL occur.";
        assert!(
            one_sentence(overdose, "5", "mg/L", "10 mg")
                .unwrap_err()
                .contains("more than one level")
        );
        assert!(one_sentence(overdose, "200", "ng/mL", "500 mg").is_err());
        // One figure, with its dose in the same sentence, is kept.
        let plain = "After 10 mg of drugol, the peak plasma level is 5 mg/L at 2 hours.";
        let peak = one_sentence(plain, "5", "mg/L", "10 mg").unwrap();
        assert_eq!(peak.level.unit, ConcentrationUnit::MicrogramPerMl);
        // "to" after a verb is not a range.
        let rose = "After 10 mg of drugol, peak plasma levels rose to 3 mcg/mL.";
        assert_eq!(
            one_sentence(rose, "3", "mcg/mL", "10 mg")
                .unwrap()
                .level
                .value,
            3.0
        );
        // A thousands separator is read whole.
        let big = "After 10 mg of drugol, the peak plasma level is 3,200 ng/mL.";
        assert_eq!(
            one_sentence(big, "3,200", "ng/mL", "10 mg")
                .unwrap()
                .level
                .value,
            3200.0
        );
    }

    #[test]
    fn a_fragment_of_a_sentence_or_more_than_one_sentence_is_refused() {
        let text = "Drugol is well absorbed. After 300 mg of drugol, maximum plasma levels of \
                    13 mcg/mL of drugol and 6.5 mcg/mL of oxidrugol are produced. The recommended \
                    dose of drugol is 10 mg daily. In children given 50 mg/kg, peak levels were 90 mcg/mL.";
        let whole = "After 300 mg of drugol, maximum plasma levels of 13 mcg/mL of drugol and 6.5 mcg/mL of oxidrugol are produced.";
        assert_eq!(
            quoted(text, whole, "13", "mcg/mL", "300 mg")
                .unwrap()
                .level
                .value,
            13.0
        );
        // The sentence without its full stop is a fragment. Requiring the
        // mark is what refuses a quote cut at an abbreviation's full stop,
        // which is how dropping a second figure turns a refusal into an
        // acceptance.
        assert!(quoted(text, whole.trim_end_matches('.'), "13", "mcg/mL", "300 mg").is_err());
        for (fragment, value, dose) in [
            // Cut to drop the first figure, so the metabolite stands alone.
            ("6.5 mcg/mL of oxidrugol are produced.", "6.5", "oxidrugol"),
            // Cut inside a number.
            (
                "3 mcg/mL of drugol and 6.5 mcg/mL of oxidrugol are produced.",
                "3",
                "300 mg",
            ),
            // Cut before the sentence's end.
            (
                "After 300 mg of drugol, maximum plasma levels of 13 mcg/mL of drugol",
                "13",
                "300 mg",
            ),
        ] {
            let err = quoted(text, fragment, value, "mcg/mL", dose).unwrap_err();
            assert!(err.contains("not one whole sentence"), "{fragment}: {err}");
        }
        // Two sentences: another dose's level under this dose.
        let two = "The recommended dose of drugol is 10 mg daily. In children given 50 mg/kg, peak levels were 90 mcg/mL.";
        let err = quoted(text, two, "90", "mcg/mL", "10 mg").unwrap_err();
        assert!(err.contains("not one whole sentence"), "{err}");
    }

    #[test]
    fn a_dose_must_be_an_amount_standing_whole() {
        let text = "After 150 mg of drugol, the peak plasma level is 5 mg/L.";
        assert!(one_sentence(text, "5", "mg/L", "150 mg").is_ok());
        for dose in ["50 mg", "0 mg", "peak", "mg", "drugol", ""] {
            let err = one_sentence(text, "5", "mg/L", dose).unwrap_err();
            assert!(err.contains("not an amount"), "{dose}: {err}");
        }
        let per_kg = "After 5 mg/kg of drugol, the peak plasma level is 5 mg/L.";
        assert!(one_sentence(per_kg, "5", "mg/L", "5 mg/kg").is_ok());
        assert!(one_sentence(per_kg, "5", "mg/L", "5 mg").is_err());
    }

    #[test]
    fn a_figure_that_is_not_a_peak_level_is_refused() {
        // An AUC, however its unit is written, is not a concentration.
        for auc in [
            "45 ng/mL\u{b7}h",
            "45 mcg/mL*hr",
            "45 mcg/mL\u{2022}hr",
            "45 ng/mL.h",
            "45 ng/mL-hr",
            "45 mcg/mL x hr",
            "45 ng/mL per mg",
            "45 ng/mL/mg",
        ] {
            let text = format!("After 10 mg of drugol, the maximum exposure was {auc} in adults.");
            let unit = if auc.contains("ng/") {
                "ng/mL"
            } else {
                "mcg/mL"
            };
            let err = one_sentence(&text, "45", unit, "10 mg").unwrap_err();
            assert!(err.contains("exactly once"), "{auc}: {err}");
        }
        // No word says the level is a peak: a trough, an in-vitro figure.
        for text in [
            "After 10 mg of drugol, trough levels were 45 ng/mL.",
            "Drugol at 100 \u{3bc}M did not inhibit CYP3A4 after 10 mg.",
        ] {
            let (value, unit) = if text.contains("ng/mL") {
                ("45", "ng/mL")
            } else {
                ("100", "\u{3bc}M")
            };
            let err = one_sentence(text, value, unit, "10 mg").unwrap_err();
            assert!(err.contains("peak or maximum"), "{err}");
        }
        // A length is not a molar level.
        let nm = "After 10 mg of drugol, peak absorbance is at 200 nm.";
        assert!(
            one_sentence(nm, "200", "nM", "10 mg")
                .unwrap_err()
                .contains("exactly once")
        );
        // Bounds and spreads.
        for (text, value) in [
            (
                "After 10 mg of drugol, peak levels were less than 3 mcg/mL.",
                "3",
            ),
            ("After 10 mg of drugol, peak levels were <3 mcg/mL.", "3"),
            (
                "After 10 mg of drugol, peak levels were \u{2264}3 mcg/mL.",
                "3",
            ),
            (
                "After 10 mg of drugol, peak levels were 3 \u{b1} 1.2 mcg/mL.",
                "1.2",
            ),
        ] {
            let err = one_sentence(text, value, "mcg/mL", "10 mg").unwrap_err();
            assert!(err.contains("bound or a spread"), "{text}: {err}");
        }
        // Numbers that are part of another number.
        for (text, value) in [
            ("After 10 mg of drugol, peak levels were .5 mcg/mL.", "5"),
            (
                "After 10 mg of drugol, peak levels were 12 500 mcg/mL.",
                "500",
            ),
            ("After 10 mg of drugol, peak levels were 3,5 mcg/mL.", "3,5"),
        ] {
            let err = one_sentence(text, value, "mcg/mL", "10 mg").unwrap_err();
            assert!(err.contains("exactly once"), "{text}: {err}");
        }
    }

    #[test]
    fn a_level_of_another_compound_is_refused() {
        // One figure, and the sentence says it is a metabolite's.
        let alone = "After a 300 mg dose of drugol, peak plasma levels of its metabolite oxidrugol are 6.5 mcg/mL.";
        assert!(
            one_sentence(alone, "6.5", "mcg/mL", "300 mg")
                .unwrap_err()
                .contains("metabolite")
        );
        // The drug is not named at all.
        let unnamed = "After a 300 mg dose, peak plasma levels are 6.5 mcg/mL.";
        assert!(
            one_sentence(unnamed, "6.5", "mcg/mL", "300 mg")
                .unwrap_err()
                .contains("does not name")
        );
        // The drug's name is the first part of another compound's.
        for other in ["drugol glucuronide", "drugol-N-oxide", "drugolate"] {
            let text = format!(
                "After 300 mg of drugol, maximum levels of 9 mcg/mL of {other} and 2 mcg/mL of oxidrugol occur."
            );
            let err = one_sentence(&text, "9", "mcg/mL", "300 mg").unwrap_err();
            assert!(err.contains("more than one level"), "{other}: {err}");
        }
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
        // The commonest phrasing, with a chemical name between.
        assert_eq!(
            stated_molecular_weight(&label(
                "The molecular weight of allopurinol is 136.11. It is 1,5-dihydro-4H-pyrazolo[3,4-d]pyrimidin-4-one."
            )),
            Some(136.11)
        );
        assert_eq!(
            stated_molecular_weight(&label(
                "Its molecular formula is C5H4N4O and its molecular weight of 4H-pyrazolo is 136.11."
            )),
            Some(136.11)
        );
        // Two weights, however the second is introduced.
        for two in [
            "The molecular weight of drugol hydrochloride is 400.0. The free base has a molecular weight of 363.5.",
            "molecular weight (anhydrous) 300.2; molecular weight 318.2",
            "a molecular weight of 400.0 (363.5 as the free base)",
        ] {
            assert_eq!(stated_molecular_weight(&label(two)), None, "{two}");
        }
        // A sentence that speaks of the weight and states none says nothing.
        assert_eq!(
            stated_molecular_weight(&label(
                "The molecular weight and formula are shown below. Its molecular weight is 136.11."
            )),
            Some(136.11)
        );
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
