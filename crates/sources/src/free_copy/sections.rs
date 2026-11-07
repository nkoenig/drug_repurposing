//! A conservative heading splitter for PDF text.
//!
//! PubTator's export labels every passage with a section type, and
//! [`Section::reports_a_measured_result`] is what stops an introduction's
//! number counting as this paper's own result. `pdftotext` output has no
//! labels, so this module guesses them from layout and fails toward
//! [`Section::Unknown`], which reports nothing.
//!
//! # The asymmetry
//!
//! The two mistakes are not equally bad. Labelling a results paragraph as
//! methods loses a sentence; labelling a discussion paragraph as results
//! admits another paper's number as this one's. So:
//!
//! - **A heading into a section that can report a result** (`Abstract`,
//!   `Results`) is honoured only as the **first line of a block** (after a
//!   blank line) and only if it occurs **once** in the document. A running
//!   head that repeats `RESULTS` on every page is ignored rather than allowed
//!   to re-open results inside the discussion.
//! - **A heading into any other section** is honoured on any line, any number
//!   of times. Leaving results early is always safe.
//! - **An abstract closes at its first paragraph break.** Two-column layouts
//!   put the first column of the introduction straight after it, before the
//!   `Introduction` heading.
//! - **Front matter closes it too.** Before the body starts, a line opening
//!   with `Citation:`, `Received`, `Copyright`, `Funding:` and the like moves
//!   to [`Section::FrontOrBackMatter`]; journals print that block directly
//!   under the abstract with no blank line between.
//! - Text before the first heading, and after an abstract closes, is
//!   [`Section::Unknown`] until a heading places it.
//!
//! # Legends
//!
//! A line beginning `Figure 3.`, `Fig. 2:`, `Table 1 Effect…` or a bare
//! `Figure 4` starts a legend, which runs to the end of its block and is
//! labelled [`Section::FreeCopyLegend`]: placed, and **not admitted**, because
//! `D-058` makes figure-derived numbers their own tier and that tier needs a
//! gold set first. A body sentence that cites a figure (`Fig. 3 and Table 3)`)
//! does not start one, because a lower-case word or a bracket follows the
//! number. A block of short lines (axis labels, table cells, panel letters) is
//! labelled the same way.
//!
//! # What it cannot do
//!
//! A legend that pdftotext splits across a blank line returns to the enclosing
//! section after the break. A heading that pdftotext runs into the following
//! sentence on one line is not recognised. Both are layout-dependent and were
//! not measured beyond the papers in this crate's tests.

use crate::bioc::Section;
use std::collections::HashMap;

/// The label for text no heading placed.
pub const UNPLACED: &str = "unplaced (free copy)";
const COMBINED: &str = "results and discussion (free copy)";
const SUPPLEMENT: &str = "supplementary (free copy)";

/// Split PDF text into labelled passages, each a paragraph block or part of
/// one, with its lines joined by single spaces.
pub fn split(text: &str) -> Vec<(Section, String)> {
    let lines = drop_page_furniture(text);
    let admitting_counts = count_admitting_headings(&lines);

    let mut out: Vec<(Section, String)> = Vec::new();
    let mut cur = unplaced();
    let mut abstract_has_text = false;

    for block in lines.split(|l| l.trim().is_empty()) {
        if block.is_empty() {
            continue;
        }
        let mut in_legend = false;
        let mut passage: Vec<&str> = Vec::new();
        let mut passage_section = cur.clone();

        for (i, raw) in block.iter().enumerate() {
            let line = raw.trim();
            if let Some(h) = heading(line) {
                let admitting = h.reports_a_measured_result();
                let honoured =
                    !admitting || (i == 0 && admitting_counts.get(&h).copied().unwrap_or(0) == 1);
                if honoured {
                    flush(&mut out, &passage_section, &mut passage);
                    cur = h;
                    in_legend = false;
                    abstract_has_text = false;
                    passage_section = cur.clone();
                    continue;
                }
            }
            let before_the_body = cur == Section::Abstract || cur == unplaced();
            if before_the_body && starts_front_matter(line) {
                cur = Section::FrontOrBackMatter;
                abstract_has_text = false;
            }
            if starts_a_legend(line) {
                flush(&mut out, &passage_section, &mut passage);
                in_legend = true;
                passage_section = Section::FreeCopyLegend;
            }
            if !in_legend && passage_section != cur {
                flush(&mut out, &passage_section, &mut passage);
                passage_section = cur.clone();
            }
            passage.push(line);
            if cur == Section::Abstract {
                abstract_has_text = true;
            }
        }
        flush(&mut out, &passage_section, &mut passage);
        if cur == Section::Abstract && abstract_has_text {
            cur = unplaced();
            abstract_has_text = false;
        }
    }
    out
}

fn unplaced() -> Section {
    Section::Unknown(UNPLACED.to_string())
}

/// A line that opens the article's front matter: the citation, editor, dates,
/// copyright, funding and correspondence block a journal prints under the
/// abstract, often with no blank line between them. Only consulted before the
/// body starts, where it can close an abstract early and never open one.
fn starts_front_matter(line: &str) -> bool {
    const LABELS: [&str; 22] = [
        "Citation:",
        "Editor:",
        "Academic Editor:",
        "Received:",
        "Received ",
        "Accepted:",
        "Published:",
        "Copyright",
        "©",
        "Funding:",
        "Competing Interests:",
        "Competing interests:",
        "Conflict of interest",
        "Conflicts of interest",
        "Keywords:",
        "Key words:",
        "KEYWORDS",
        "Abbreviations:",
        "* E-mail:",
        "*Correspondence",
        "Correspondence:",
        "Data Availability:",
    ];
    LABELS.iter().any(|l| line.starts_with(l))
}

fn flush(out: &mut Vec<(Section, String)>, section: &Section, lines: &mut Vec<&str>) {
    if lines.is_empty() {
        return;
    }
    let section = if is_debris(lines) {
        Section::FreeCopyLegend
    } else {
        section.clone()
    };
    out.push((section, lines.join(" ")));
    lines.clear();
}

/// Table cells, axis labels and panel letters, which pdftotext emits as short
/// lines of their own: three or more lines averaging under 25 characters, or
/// a passage of short lines that does not end a sentence. A subheading
/// matches the second rule too, and carries no number to lose.
fn is_debris(lines: &[&str]) -> bool {
    let many_short =
        lines.len() >= 3 && lines.iter().map(|l| l.len()).sum::<usize>() < 25 * lines.len();
    let ends_a_sentence = lines
        .last()
        .is_some_and(|l| l.trim_end().ends_with(['.', '?', '!']));
    let all_short = lines.iter().all(|l| l.len() < 40);
    many_short || (all_short && !ends_a_sentence)
}

/// Remove running heads, running feet and page numbers: a non-heading line
/// repeated three or more times, or a line of at most four digits.
fn drop_page_furniture(text: &str) -> Vec<&str> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for l in text.lines() {
        let t = l.trim();
        if !t.is_empty() && t.len() <= 120 {
            *counts.entry(t).or_insert(0) += 1;
        }
    }
    text.lines()
        .map(|l| l.trim_end_matches('\u{c}'))
        .filter(|l| {
            let t = l.trim();
            if t.is_empty() {
                return true;
            }
            let page_number = t.len() <= 4 && t.bytes().all(|b| b.is_ascii_digit());
            let repeated = counts.get(t).copied().unwrap_or(0) >= 3 && heading(t).is_none();
            !page_number && !repeated
        })
        .collect()
}

fn count_admitting_headings(lines: &[&str]) -> HashMap<Section, usize> {
    let mut c = HashMap::new();
    for l in lines {
        if let Some(h) = heading(l.trim()) {
            if h.reports_a_measured_result() {
                *c.entry(h).or_insert(0) += 1;
            }
        }
    }
    c
}

/// The section a line names, when the whole line is a known heading.
///
/// Tolerates a leading section number (`3.`, `3`, `IV.`), a trailing colon or
/// full stop, upper case, and letter-spaced headings (`A B S T R A C T`). A
/// numbered subsection (`3.1.`) is not a heading here.
pub fn heading(line: &str) -> Option<Section> {
    let t = line.trim();
    if t.is_empty() || t.len() > 60 {
        return None;
    }
    let tokens: Vec<&str> = t.split_whitespace().collect();
    let joined;
    let t = if tokens.len() >= 4 && tokens.iter().all(|w| w.chars().count() == 1) {
        joined = tokens.concat();
        joined.as_str()
    } else {
        t
    };
    let t = strip_number(t)?;
    let t = t.trim_end_matches([':', '.']).trim();
    let norm = t
        .to_ascii_lowercase()
        .replace('&', "and")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let s = match norm.as_str() {
        "abstract" | "summary" => Section::Abstract,
        "introduction" | "background" => Section::Introduction,
        "methods"
        | "method"
        | "materials and methods"
        | "material and methods"
        | "methods and materials"
        | "experimental procedures"
        | "experimental section"
        | "experimental"
        | "star methods"
        | "star★methods"
        | "online methods"
        | "patients and methods"
        | "subjects and methods"
        | "methods summary" => Section::Methods,
        "results" => Section::Results,
        "results and discussion" => Section::Unknown(COMBINED.to_string()),
        "discussion" | "general discussion" => Section::Discussion,
        "conclusion" | "conclusions" | "concluding remarks" => Section::Conclusion,
        "references"
        | "bibliography"
        | "literature cited"
        | "references and notes"
        | "works cited"
        | "reference" => Section::Reference,
        "acknowledgments"
        | "acknowledgements"
        | "acknowledgment"
        | "acknowledgement"
        | "funding"
        | "author contributions"
        | "competing interests"
        | "conflict of interest"
        | "conflicts of interest"
        | "declaration of competing interest"
        | "abbreviations"
        | "data availability"
        | "data availability statement"
        | "ethics statement"
        | "author information"
        | "keywords"
        | "articleinfo"
        | "highlights"
        | "graphical abstract"
        | "disclosures" => Section::FrontOrBackMatter,
        "figure legends" | "figure captions" | "legends to figures" | "legends" | "figures"
        | "tables" => Section::FreeCopyLegend,
        "supporting information"
        | "supplementary material"
        | "supplementary materials"
        | "supplementary data"
        | "supplementary information"
        | "appendix"
        | "supplementary figures" => Section::Unknown(SUPPLEMENT.to_string()),
        _ => return None,
    };
    Some(s)
}

/// Remove a leading section number. `None` for a numbered subsection.
fn strip_number(t: &str) -> Option<&str> {
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        let rest = &t[digits..];
        if rest.starts_with('.') && rest[1..].starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let rest = rest.strip_prefix('.').unwrap_or(rest);
        return rest.starts_with(' ').then(|| rest.trim_start());
    }
    if let Some((num, rest)) = t.split_once(". ") {
        if !num.is_empty() && num.len() <= 4 && num.chars().all(|c| "IVX".contains(c)) {
            return Some(rest.trim_start());
        }
    }
    Some(t)
}

/// Whether a line begins a figure or table legend.
pub fn starts_a_legend(line: &str) -> bool {
    const PREFIXES: [&str; 11] = [
        "Supplementary Figure",
        "Supplemental Figure",
        "Extended Data Fig.",
        "Extended Data Figure",
        "Figure",
        "FIGURE",
        "Fig.",
        "FIG.",
        "Fig",
        "Table",
        "TABLE",
    ];
    // Springer and BMC continue a legend across pages behind this marker.
    let t = line.trim_start();
    let t = t
        .strip_prefix("(See figure on previous page.)")
        .map_or(t, str::trim_start);
    let Some(rest) = PREFIXES.iter().find_map(|p| t.strip_prefix(p)) else {
        return false;
    };
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('S').unwrap_or(rest);
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return false;
    }
    let mut rest = &rest[digits..];
    if rest.starts_with(|c: char| c.is_ascii_alphabetic())
        && !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic())
    {
        rest = &rest[1..];
    }
    if rest.is_empty() {
        return true;
    }
    if rest.starts_with(['.', ':', '|']) {
        return true;
    }
    // A title word: capitalised, or a symbol with a capital or a digit in it
    // (`cGAS-STING`, `mTORC1`). A sentence citing a figure continues with a
    // lower-case word (`Fig. 3 and`, `Figure 2 shows`).
    let after = rest.trim_start();
    let word = after.split_whitespace().next().unwrap_or("");
    rest.starts_with(char::is_whitespace)
        && (word.starts_with(|c: char| c.is_uppercase())
            || word.chars().any(|c| c.is_uppercase() || c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_is_the_whole_line() {
        assert_eq!(heading("Results"), Some(Section::Results));
        assert_eq!(heading("3. Results"), Some(Section::Results));
        assert_eq!(heading("RESULTS"), Some(Section::Results));
        assert_eq!(heading("2. Materials and methods"), Some(Section::Methods));
        assert_eq!(heading("A B S T R A C T"), Some(Section::Abstract));
        assert_eq!(heading("IV. Discussion"), Some(Section::Discussion));
        assert_eq!(heading("results, a compound exposure time"), None);
        assert_eq!(heading("3.1. Metformin raised ADSS2"), None);
    }

    #[test]
    fn a_combined_results_and_discussion_reports_nothing() {
        let s = heading("Results and Discussion").unwrap();
        assert!(!s.reports_a_measured_result());
    }

    #[test]
    fn a_figure_citation_in_a_sentence_does_not_start_a_legend() {
        assert!(starts_a_legend("Figure 1. Evaluation of positive controls"));
        assert!(starts_a_legend("Fig. 2: Dose response"));
        assert!(starts_a_legend("Table 1 Effect of nabumetone"));
        assert!(starts_a_legend(
            "Figure S1 Development of utrophin promoter activation"
        ));
        assert!(starts_a_legend("FIGURE 4"));
        assert!(!starts_a_legend(
            "Fig. 3 and Table 3). These included 7 approved drugs"
        ));
        assert!(!starts_a_legend("Fig. 5B–C, nabumetone treatment resulted"));
        assert!(!starts_a_legend("Figure 2B shows the response"));
        assert!(!starts_a_legend("Figures were prepared in ImageJ"));
        assert!(starts_a_legend("Fig. 1 cGAS-STING signaling pathway"));
        assert!(starts_a_legend(
            "(See figure on previous page.) Fig. 2 cGAS-STING signaling pathway"
        ));
        assert!(!starts_a_legend("Fig. 4 for the dose response"));
    }
}
