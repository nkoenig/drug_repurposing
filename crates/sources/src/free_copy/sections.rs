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
//!   `Results`) is recognised only by exact name, honoured only as the
//!   **first line of a block** (after a blank line), and only if it occurs
//!   **once** in the document. A running head that repeats `RESULTS` on every
//!   page is ignored rather than allowed to re-open results inside the
//!   discussion. An `Abstract` or `Summary` heading after the body has started
//!   is not an abstract.
//! - **A heading into any other section** is honoured on any line, any number
//!   of times, and is recognised loosely: `4. Discussion and conclusions`,
//!   `Discussions`, `Comment`, small capitals split by pdftotext
//!   (`D ISCUSSION`), and a heading run into its first sentence
//!   (`Discussion Smith et al. reported…`). Leaving results early is always
//!   safe.
//! - **Inside Results, a heading this module does not know ends Results**
//!   when it looks like a section rather than a subsection: a single word,
//!   all capitals, a section number above the Results heading's own, or a
//!   word such as `limitations` or `perspectives`. What follows is
//!   [`Section::Unknown`]. A multi-word heading in mixed case is read as a
//!   results subsection (`Utrophin Promoter Activation Assay Development`),
//!   because that is what journals that do not number their sections print.
//! - **An abstract closes at its first paragraph break**, at front matter
//!   (`Citation:`, `Received`, `Copyright`, `Funding:` and the like), or after
//!   [`ABSTRACT_MAX_WORDS`] words, whichever comes first. Two-column layouts
//!   put the first column of the introduction straight after it, sometimes
//!   with no blank line between.
//! - Text before the first heading, and after an abstract closes, is
//!   [`Section::Unknown`] until a heading places it.
//!
//! # Legends
//!
//! A line beginning `Figure 3.`, `Fig. 2:`, `Figure 2 – …`, `Figure 2—figure
//! supplement 1.`, `Table 1 Effect…`, `Fig. 2 nabumetone…` or a bare
//! `Figure 4` starts a legend, labelled [`Section::FreeCopyLegend`]: placed,
//! and **not admitted**, because `D-058` makes figure-derived numbers their own
//! tier and that tier needs a gold set first. A body sentence that cites a
//! figure (`Fig. 3 and Table 3)`, `Figure 2B shows`) does not start one.
//!
//! A legend runs to the end of its block and **on into the next block** when
//! that block reads as more of it: a panel label (`(B) Quantification…`), a
//! legend's closing formula (`Data are mean ± SEM`, `Scale bar`), a
//! lower-case line after a legend that had not finished its sentence, or,
//! after a table caption, rows of cells. A block
//! of short or mostly numeric lines (axis labels, table cells, panel letters)
//! is labelled the same way wherever it falls.
//!
//! # What it cannot do
//!
//! A results subsection whose heading is a single word, and a top-level
//! section whose heading reads like a subsection, are both misplaced, the
//! first toward [`Section::Unknown`]. These rules were measured only on the
//! papers in this crate's tests.

use crate::bioc::Section;
use std::collections::HashMap;

/// The label for text no heading placed.
pub const UNPLACED: &str = "unplaced (free copy)";
const COMBINED: &str = "results and discussion (free copy)";
const SUPPLEMENT: &str = "supplementary (free copy)";
/// A `Summary` heading that is not the abstract: one after the body started,
/// or one of several.
const SUMMARY: &str = "summary (free copy)";
/// A closing section this module has no label for: `Comment`, `Limitations`,
/// `Perspectives`.
const CLOSING: &str = "closing section (free copy)";

/// How long an abstract may run before the text after it is no longer
/// treated as abstract. Journals cap abstracts at 150 to 300 words; a
/// structured one runs a little longer.
pub const ABSTRACT_MAX_WORDS: usize = 350;

/// Words that name a closing section when they lead a heading.
const CLOSING_WORDS: [&str; 13] = [
    "discussion",
    "discussions",
    "conclusion",
    "conclusions",
    "concluding",
    "comment",
    "comments",
    "limitations",
    "limitation",
    "perspectives",
    "perspective",
    "outlook",
    "implications",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LegendKind {
    Figure,
    Table,
}

/// Split PDF text into labelled passages, each a paragraph block or part of
/// one, with its lines joined by single spaces.
pub fn split(text: &str) -> Vec<(Section, String)> {
    let lines = drop_page_furniture(text);
    let admitting_counts = count_admitting_headings(&lines);
    let summaries = lines
        .iter()
        .filter(|l| heading(l.trim()) == Some(summary()))
        .count();
    // `Summary` is the abstract only in a paper with no `Abstract` heading and
    // one `Summary`, and only before the body starts.
    let abstracts = admitting_counts
        .get(&Section::Abstract)
        .copied()
        .unwrap_or(0);
    let summary_is_abstract = abstracts == 0 && summaries == 1;

    let mut out: Vec<(Section, String)> = Vec::new();
    let mut cur = unplaced();
    let mut seen_body = false;
    let mut abstract_words = 0usize;
    // The section number the Results heading carried, if any.
    let mut results_number: Option<u32> = None;
    // A legend open at the end of the previous block, and whether its last
    // line closed it.
    let mut open_legend: Option<(LegendKind, bool)> = None;

    for block in lines.split(|l| l.trim().is_empty()) {
        if block.is_empty() {
            continue;
        }
        let mut in_legend = open_legend
            .take()
            .filter(|(k, closed)| continues_a_legend(*k, *closed, block))
            .map(|(k, _)| k);
        let mut passage: Vec<&str> = Vec::new();
        let mut passage_section = if in_legend.is_some() {
            Section::FreeCopyLegend
        } else {
            cur.clone()
        };

        for (i, raw) in block.iter().enumerate() {
            let mut line = raw.trim();
            if let Some(h) = heading(line) {
                let h = if h == summary() && summary_is_abstract && !seen_body {
                    Section::Abstract
                } else {
                    h
                };
                let occurrences = if h == Section::Abstract {
                    abstracts.max(usize::from(summary_is_abstract))
                } else {
                    admitting_counts.get(&h).copied().unwrap_or(0)
                };
                let honoured = !h.reports_a_measured_result()
                    || (i == 0 && occurrences == 1 && !(h == Section::Abstract && seen_body));
                if honoured {
                    flush(&mut out, &passage_section, &mut passage);
                    if h == Section::Results {
                        results_number = section_number(line);
                    }
                    seen_body |= opens_the_body(&h);
                    cur = h;
                    in_legend = None;
                    abstract_words = 0;
                    passage_section = cur.clone();
                    continue;
                }
            }
            let run_in = (cur != Section::Abstract)
                .then(|| run_in_heading(line))
                .flatten();
            if let Some((h, rest)) = run_in {
                flush(&mut out, &passage_section, &mut passage);
                seen_body = true;
                cur = h;
                in_legend = None;
                passage_section = cur.clone();
                line = rest;
            } else if i == 0 && cur == Section::Results && ends_results(block, results_number) {
                flush(&mut out, &passage_section, &mut passage);
                cur = unplaced();
                in_legend = None;
                passage_section = cur.clone();
            }
            let before_the_body = cur == Section::Abstract || cur == unplaced();
            if before_the_body && !seen_body && starts_front_matter(line) {
                cur = Section::FrontOrBackMatter;
            }
            if starts_a_legend(line) {
                flush(&mut out, &passage_section, &mut passage);
                in_legend = Some(legend_kind(line));
                passage_section = Section::FreeCopyLegend;
            }
            if cur == Section::Abstract {
                abstract_words += line.split_whitespace().count();
                if abstract_words > ABSTRACT_MAX_WORDS {
                    cur = unplaced();
                }
            }
            if in_legend.is_none() && passage_section != cur {
                flush(&mut out, &passage_section, &mut passage);
                passage_section = cur.clone();
            }
            passage.push(line);
        }
        let closed = passage.last().is_some_and(|l| closes_a_legend(l));
        flush(&mut out, &passage_section, &mut passage);
        open_legend = in_legend.map(|k| (k, closed));
        if cur == Section::Abstract && abstract_words > 0 {
            cur = unplaced();
        }
    }
    out
}

fn unplaced() -> Section {
    Section::Unknown(UNPLACED.to_string())
}

fn summary() -> Section {
    Section::Unknown(SUMMARY.to_string())
}

/// Whether a heading names a section of the article's body, after which a
/// `Summary` or `Abstract` heading is no longer the abstract.
fn opens_the_body(s: &Section) -> bool {
    !matches!(s, Section::Abstract | Section::FrontOrBackMatter) && *s != unplaced()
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

fn ends_a_sentence(line: &str) -> bool {
    line.trim_end().ends_with(['.', '?', '!'])
}

/// Whether at least a third of a passage's words carry a digit, which is a
/// table row and not prose.
fn mostly_numeric(lines: &[&str]) -> bool {
    let words: Vec<&str> = lines.iter().flat_map(|l| l.split_whitespace()).collect();
    let numeric = words
        .iter()
        .filter(|w| w.chars().any(|c| c.is_ascii_digit()))
        .count();
    !words.is_empty() && numeric * 3 >= words.len()
}

/// Table cells, axis labels and panel letters, which pdftotext emits as short
/// lines of their own: three or more lines averaging under 25 characters, a
/// passage of short lines that does not end a sentence, or a mostly numeric
/// passage that does not end one. A subheading matches the second rule too,
/// and carries no number to lose.
fn is_debris(lines: &[&str]) -> bool {
    let many_short =
        lines.len() >= 3 && lines.iter().map(|l| l.len()).sum::<usize>() < 25 * lines.len();
    let ends = lines.last().is_some_and(|l| ends_a_sentence(l));
    let all_short = lines.iter().all(|l| l.len() < 40);
    many_short || (!ends && (all_short || mostly_numeric(lines)))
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

/// A line's words, with two pdftotext renderings of a heading rejoined:
/// letter-spacing (`A B S T R A C T`) and small capitals, which come out as
/// the capital split from the rest of its word (`D ISCUSSION`).
fn heading_words(line: &str) -> Vec<String> {
    let raw: Vec<&str> = line.split_whitespace().collect();
    if raw.len() >= 4 && raw.iter().all(|w| w.chars().count() == 1) {
        return vec![raw.concat()];
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let w = raw[i];
        let single_capital = w.len() == 1 && w.bytes().all(|b| b.is_ascii_uppercase());
        if single_capital && raw.get(i + 1).is_some_and(|n| is_capitals(n)) {
            out.push(format!("{w}{}", raw[i + 1]));
            i += 2;
        } else {
            out.push(w.to_string());
            i += 1;
        }
    }
    out
}

/// A word of two or more letters, every letter a capital.
fn is_capitals(w: &str) -> bool {
    let letters: Vec<char> = w.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase())
}

/// The section a line names, when the whole line is a heading.
///
/// Tolerates a leading section number (`3.`, `3`, `IV.`), a trailing colon or
/// full stop, upper case, letter-spaced and small-capital headings. A
/// numbered subsection (`3.1.`) is not a heading here. `Results` and
/// `Abstract` are matched exactly; every other section also by its leading
/// word (`Discussion and conclusions`, `Concluding remarks and outlook`),
/// because a loose match can only end a section that reports results early.
pub fn heading(line: &str) -> Option<Section> {
    let t = line.trim();
    if t.is_empty() || t.len() > 60 {
        return None;
    }
    let words = heading_words(t);
    let joined = words.join(" ");
    let t = strip_number(&joined)?;
    let t = t.trim_end_matches([':', '.']).trim();
    let norm = t
        .to_ascii_lowercase()
        .replace('&', "and")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let s = match norm.as_str() {
        "abstract" => Section::Abstract,
        "summary" => summary(),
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
        "results and discussion" | "results and discussions" => {
            Section::Unknown(COMBINED.to_string())
        }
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
        _ => {
            let capitalised = t.starts_with(|c: char| c.is_uppercase());
            let n_words = norm.split(' ').count();
            if !capitalised || n_words > 6 {
                return None;
            }
            if norm.split(' ').any(|w| w == "results") {
                // `Results and discussion` spelled some other way: combined,
                // and never Results.
                return norm
                    .split(' ')
                    .any(|w| CLOSING_WORDS.contains(&w))
                    .then(|| Section::Unknown(COMBINED.to_string()));
            }
            closing_section(norm.split(' ').next().unwrap_or(""))?
        }
    };
    Some(s)
}

/// The section a closing word leads, or `None` for any other word.
fn closing_section(word: &str) -> Option<Section> {
    let w = word.trim_end_matches([':', '.']).to_ascii_lowercase();
    if !CLOSING_WORDS.contains(&w.as_str()) {
        return None;
    }
    Some(match w.as_str() {
        "discussion" | "discussions" => Section::Discussion,
        "conclusion" | "conclusions" | "concluding" => Section::Conclusion,
        _ => Section::Unknown(CLOSING.to_string()),
    })
}

/// A closing-section heading pdftotext ran into the sentence after it, as in
/// `Discussion Smith et al. reported a 4.2-fold…` or `4. DISCUSSION The…`:
/// the section, and the rest of the line.
fn run_in_heading(line: &str) -> Option<(Section, &str)> {
    let raw: Vec<&str> = line.split_whitespace().collect();
    let mut i = 0;
    if raw.first().is_some_and(|w| is_section_number(w)) {
        i += 1;
    }
    let first = *raw.get(i)?;
    let (word, used) = match raw.get(i + 1) {
        Some(next) if first.len() == 1 && first.bytes().all(|b| b.is_ascii_uppercase()) => {
            if !is_capitals(next) {
                return None;
            }
            (format!("{first}{next}"), 2)
        }
        _ => (first.to_string(), 1),
    };
    if !word.starts_with(|c: char| c.is_uppercase()) {
        return None;
    }
    let section = closing_section(&word)?;
    let after = *raw.get(i + used)?;
    let separated = word.ends_with([':', '.']);
    if !(separated || after.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())) {
        return None;
    }
    // The rest of the line, from the first word after the heading.
    let mut from = 0;
    for w in &raw[..i + used] {
        from = line[from..].find(w).map_or(from, |p| from + p + w.len());
    }
    Some((section, line[from..].trim_start()))
}

/// `3`, `3.`, `IV`, `IV.`: a top-level section number on its own.
fn is_section_number(w: &str) -> bool {
    let w = w.strip_suffix('.').unwrap_or(w);
    !w.is_empty()
        && (w.bytes().all(|b| b.is_ascii_digit()) && w.len() <= 2
            || w.len() <= 4 && w.chars().all(|c| "IVX".contains(c)))
}

/// The top-level section number leading a heading line, arabic or roman.
fn section_number(line: &str) -> Option<u32> {
    let first = line.split_whitespace().next()?;
    let w = first.strip_suffix('.').unwrap_or(first);
    if !is_section_number(first) {
        return None;
    }
    if let Ok(n) = w.parse::<u32>() {
        return Some(n);
    }
    let value = |c| match c {
        'I' => 1,
        'V' => 5,
        'X' => 10,
        _ => 0,
    };
    let digits: Vec<u32> = w.chars().map(value).collect();
    let mut n = 0u32;
    for (k, d) in digits.iter().enumerate() {
        if digits.get(k + 1).is_some_and(|next| next > d) {
            n = n.saturating_sub(*d);
        } else {
            n += d;
        }
    }
    Some(n)
}

/// Whether a block inside Results opens with a heading this module does not
/// know that ends Results: one followed by a paragraph, and shaped like a
/// section rather than a subsection.
fn ends_results(block: &[&str], results_number: Option<u32>) -> bool {
    let first = block[0].trim();
    let followed_by_prose = block
        .get(1)
        .is_some_and(|n| n.trim().len() >= 40 && n.trim_start().starts_with(char::is_uppercase));
    if !followed_by_prose
        || first.len() > 80
        || ends_a_sentence(first)
        || first.ends_with([',', ';'])
        || starts_a_legend(first)
        || !first.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
    {
        return false;
    }
    let words = heading_words(first);
    let numbered = words.first().is_some_and(|w| is_section_number(w));
    let title: Vec<&String> = words.iter().skip(usize::from(numbered)).collect();
    if title.is_empty() || title.len() > 10 {
        return false;
    }
    let past_results = numbered
        && match (section_number(first), results_number) {
            (Some(n), Some(r)) => n > r,
            _ => false,
        };
    let capitals = title.iter().all(|w| {
        w.chars()
            .filter(|c| c.is_alphabetic())
            .all(char::is_uppercase)
    }) && title.iter().any(|w| is_capitals(w));
    let one_word = title.len() == 1;
    let names_a_closing_section = title.iter().any(|w| {
        CLOSING_WORDS.contains(&w.trim_end_matches([':', '.']).to_ascii_lowercase().as_str())
            || w.eq_ignore_ascii_case("summary")
    });
    past_results || capitals || one_word || names_a_closing_section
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

/// Words that continue a sentence after a figure number: `Fig. 4 for the dose
/// response`, `Figure 2 shows`. A legend's title does not start with one.
const CITING_WORDS: [&str; 64] = [
    "a",
    "after",
    "also",
    "an",
    "and",
    "are",
    "as",
    "at",
    "before",
    "below",
    "above",
    "both",
    "but",
    "by",
    "compared",
    "confirms",
    "contains",
    "demonstrate",
    "demonstrates",
    "depicts",
    "describes",
    "displays",
    "during",
    "for",
    "from",
    "gives",
    "had",
    "has",
    "have",
    "here",
    "highlights",
    "illustrates",
    "in",
    "indicate",
    "indicates",
    "is",
    "it",
    "lists",
    "of",
    "on",
    "or",
    "outlines",
    "presents",
    "provides",
    "represents",
    "respectively",
    "reveals",
    "see",
    "show",
    "showed",
    "shown",
    "shows",
    "suggests",
    "summarises",
    "summarizes",
    "than",
    "that",
    "the",
    "then",
    "to",
    "versus",
    "vs",
    "was",
    "were",
];

fn legend_kind(line: &str) -> LegendKind {
    let t = line.trim_start();
    if t.starts_with("Table") || t.starts_with("TABLE") {
        LegendKind::Table
    } else {
        LegendKind::Figure
    }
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
    // A dash straight after the number is a range (`Fig. 5B–C`, `Figure
    // 2-4`) unless a word follows it (`Figure 2—figure supplement 1.`); a
    // spaced dash is a separator (`Figure 2 – Title`) unless a number follows.
    if let Some(after) = strip_dash(rest) {
        let mut chars = after.chars();
        return chars.next().is_some_and(char::is_alphabetic)
            && chars.next().is_some_and(char::is_alphabetic);
    }
    if !rest.starts_with(char::is_whitespace) {
        return false;
    }
    let after = rest.trim_start();
    if let Some(after) = strip_dash(after) {
        return !after.trim_start().starts_with(|c: char| c.is_ascii_digit());
    }
    // A title word: capitalised, a symbol with a capital or a digit in it
    // (`cGAS-STING`, `mTORC1`), or a lower-case word that does not continue
    // a sentence (`Fig. 2 nabumetone…`). A sentence citing a figure goes on
    // with `and`, `shows`, `for`.
    let word = after.split_whitespace().next().unwrap_or("");
    let bare = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase();
    word.starts_with(|c: char| c.is_alphabetic())
        && (word.chars().any(|c| c.is_uppercase() || c.is_ascii_digit())
            || !CITING_WORDS.contains(&bare.as_str()))
}

fn strip_dash(s: &str) -> Option<&str> {
    ['–', '—', '-'].iter().find_map(|d| s.strip_prefix(*d))
}

/// Whether a legend's last line finishes it: a full stop, or the figure DOI
/// PLOS and others print under a legend.
fn closes_a_legend(line: &str) -> bool {
    let t = line.trim();
    ends_a_sentence(t) || t.starts_with("doi:") || t.contains("doi.org/")
}

/// Whether a block continues the legend the previous block left open.
/// `closed` says the previous block's last line finished the legend, after
/// which a lower-case line is the body resuming around the figure rather
/// than more of the legend.
fn continues_a_legend(kind: LegendKind, closed: bool, block: &[&str]) -> bool {
    let first = block[0].trim();
    if heading(first).is_some() || run_in_heading(first).is_some() {
        return false;
    }
    if !closed && first.starts_with(|c: char| c.is_lowercase()) {
        return true;
    }
    if starts_with_a_panel_label(first) || starts_with_a_legend_formula(first) {
        return true;
    }
    kind == LegendKind::Table
        && (block.iter().all(|l| !ends_a_sentence(l)) || mostly_numeric(block))
}

/// `(B)`, `(a)`, `(A, B)`, `(C–E)`, `A.`, `B:` at the start of a line.
fn starts_with_a_panel_label(line: &str) -> bool {
    if let Some(inner) = line
        .strip_prefix('(')
        .and_then(|r| r.split_once(')'))
        .map(|(inner, _)| inner)
    {
        let letters = inner.chars().filter(|c| c.is_alphabetic()).count();
        return letters >= 1
            && inner.len() <= 12
            && inner
                .split(|c: char| c == ',' || c == '–' || c == '-' || c.is_whitespace())
                .filter(|w| !w.is_empty())
                .all(|w| w.chars().count() == 1 || w == "and");
    }
    let mut chars = line.chars();
    matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(a), Some('.' | ':' | ')' | ','), Some(' ') | None) if a.is_ascii_alphabetic()
    )
}

/// The formulae legends end with: statistics, scale bars, symbol keys.
fn starts_with_a_legend_formula(line: &str) -> bool {
    const OPENINGS: [&str; 22] = [
        "Scale bar",
        "Data are",
        "Data represent",
        "Data shown",
        "Values are",
        "Values represent",
        "Error bars",
        "Bars represent",
        "Bars show",
        "Results are expressed",
        "Results are presented",
        "Mean ±",
        "Means ±",
        "n =",
        "n=",
        "*",
        "†",
        "‡",
        "§",
        "¶",
        "Abbreviations",
        "Note",
    ];
    OPENINGS.iter().any(|o| line.starts_with(o))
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
