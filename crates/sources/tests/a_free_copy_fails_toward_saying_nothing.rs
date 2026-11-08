//! The free-copy splitters' failure direction: a section, legend or summary
//! they cannot vouch for reports nothing.
//!
//! Text written inline here is written to exercise one rule and is labelled
//! as such.

use dr_sources::bioc::Section;
use dr_sources::free_copy::{jats, sections};

// --- Sections in PDF text ------------------------------------------------------
//
// Each text below is written for the rule it tests: a Results paragraph that
// is this paper's result, then the construct under test carrying a number
// that must not be admitted.

const RESULTS: &str =
    "Results\nNabumetone raised utrophin mRNA 1.5-fold in C2C12 cells treated for 24 hours.\n\n";
const BORROWED: &str =
    "Smith et al. reported a 4.2-fold increase in utrophin in mice given another drug.";

fn placed(text: &str, needle: &str) -> Section {
    sections::split(text)
        .into_iter()
        .find(|(_, t)| t.contains(needle))
        .map(|(s, _)| s)
        .unwrap_or_else(|| panic!("{needle:?} not placed in {:?}", sections::split(text)))
}

#[test]
fn every_spelling_of_a_closing_heading_ends_results() {
    for h in [
        "4. Discussion and conclusions",
        "Discussion and Conclusion",
        "D ISCUSSION",
        "DISCUSSION AND CONCLUSIONS",
        "Discussions",
        "Comment",
        "Conclusions and Perspectives",
        "Limitations",
    ] {
        let text = format!("{RESULTS}{h}\n{BORROWED}\n");
        let s = placed(&text, "4.2-fold");
        assert!(!s.reports_a_measured_result(), "{h:?} left {s:?}");
        assert_eq!(placed(&text, "1.5-fold"), Section::Results, "{h:?}");
    }
}

#[test]
fn a_heading_run_into_its_first_sentence_ends_results() {
    for text in [
        format!("{RESULTS}Discussion {BORROWED}\n"),
        format!("{RESULTS}D ISCUSSION {BORROWED}\n"),
        format!("{RESULTS}4. DISCUSSION {BORROWED}\n"),
        // No blank line between the results paragraph and the heading.
        format!("{}\nDiscussion {BORROWED}\n", RESULTS.trim_end()),
    ] {
        let s = placed(&text, "4.2-fold");
        assert!(!s.reports_a_measured_result(), "{text:?} left {s:?}");
        assert_eq!(placed(&text, "1.5-fold"), Section::Results);
    }
}

#[test]
fn a_heading_the_splitter_does_not_know_ends_results_when_it_reads_as_a_section() {
    for h in [
        "Overview",
        "CLINICAL RELEVANCE",
        "Study limitations",
        "Perspectives and Future Directions",
    ] {
        let text = format!("{RESULTS}{h}\n{BORROWED}\n");
        let s = placed(&text, "4.2-fold");
        assert!(!s.reports_a_measured_result(), "{h:?} left {s:?}");
    }
    // A section number past the Results heading's own is the next section.
    let text = format!(
        "3. Results\nNabumetone raised utrophin mRNA 1.5-fold in C2C12 cells.\n\n\
         4. Clinical Relevance\n{BORROWED}\n"
    );
    assert!(!placed(&text, "4.2-fold").reports_a_measured_result());
}

#[test]
fn a_results_subsection_stays_results() {
    let sub = "C2C12 cells treated with nabumetone showed a 1.2-fold rise in utrophin protein.";
    for text in [
        format!("{RESULTS}Nabumetone Raises Utrophin Protein\n{sub}\n"),
        format!(
            "3. Results\nNabumetone raised utrophin mRNA 1.5-fold in C2C12 cells.\n\n\
             3.2. Nabumetone Raises Utrophin Protein\n{sub}\n"
        ),
    ] {
        assert_eq!(placed(&text, "1.2-fold"), Section::Results, "{text:?}");
    }
}

#[test]
fn a_legend_split_by_a_blank_line_stays_a_legend() {
    let text = format!(
        "{RESULTS}Figure 2. Nabumetone raises utrophin. (A) Western blot of C2C12 lysates.\n\n\
         (B) Quantification showed a 2.4-fold increase in utrophin protein.\n\n\
         Data are mean ± SEM of three experiments with a 1.9-fold maximum.\n\n\
         C2C12 cells treated with nabumetone for four days showed a 1.3-fold rise in utrophin.\n"
    );
    assert_eq!(placed(&text, "2.4-fold"), Section::FreeCopyLegend);
    assert_eq!(placed(&text, "1.9-fold"), Section::FreeCopyLegend);
    assert_eq!(
        placed(&text, "1.3-fold"),
        Section::Results,
        "the body resumes"
    );
}

#[test]
fn every_spelling_of_a_legend_start_is_a_legend() {
    for line in [
        "Figure 2 – Nabumetone raised utrophin 2.4-fold in C2C12 cells.",
        "Figure 2—Nabumetone raised utrophin 2.4-fold in C2C12 cells.",
        "Figure 2—figure supplement 1. Nabumetone raised utrophin 2.4-fold.",
        "Fig. 2 nabumetone raised utrophin 2.4-fold in C2C12 cells.",
    ] {
        assert!(sections::starts_a_legend(line), "{line}");
        let text = format!("{RESULTS}{line}\n");
        assert_eq!(placed(&text, "2.4-fold"), Section::FreeCopyLegend, "{line}");
    }
    // A sentence citing a figure is still a sentence.
    for line in [
        "Fig. 5B–C, nabumetone treatment resulted",
        "Figure 2B shows the response",
        "Fig. 4 for the dose response",
        "Figure 2-4 show the dose response",
        "Fig. 3 and Table 3). These included",
    ] {
        assert!(!sections::starts_a_legend(line), "{line}");
    }
}

#[test]
fn a_table_body_after_its_caption_is_not_results() {
    let text = format!(
        "{RESULTS}Table 1. Utrophin expression after treatment.\n\n\
         Nabumetone 25 uM utrophin A mRNA fold change 1.8 0.2 3 0.01\n\
         Chrysin 0.5 uM utrophin A mRNA fold change 1.5 0.1 3 0.02\n"
    );
    assert_eq!(placed(&text, "Chrysin"), Section::FreeCopyLegend);
}

#[test]
fn a_summary_in_the_body_is_not_the_abstract() {
    let text = "Introduction\nUtrophin is a paralog of dystrophin studied in many labs.\n\n\
                Summary\nThese data show a 3-fold rise in utrophin with nabumetone in every model.\n";
    assert!(!placed(text, "3-fold").reports_a_measured_result());
    // Before the body, a paper's only `Summary` is its abstract.
    let text = "Summary\nNabumetone raised utrophin 2-fold in C2C12 cells and in mdx mice.\n\n\
                Introduction\nUtrophin is a paralog of dystrophin.\n";
    assert_eq!(placed(text, "2-fold"), Section::Abstract);
}

#[test]
fn an_abstract_that_runs_into_the_introduction_is_bounded() {
    let mut text = String::from("Abstract\nNabumetone raised utrophin 2-fold in C2C12 cells.\n");
    // Distinct lines: a line repeated on every page is a running head.
    for i in 0..30 {
        text.push_str(&format!(
            "the abstract goes on at length about utrophin and paralog number {i}\n"
        ));
    }
    text.push_str(
        "Utrophin was raised 3-fold in another laboratory's study of a different drug.\n",
    );
    assert_eq!(placed(&text, "2-fold"), Section::Abstract);
    assert!(!placed(&text, "3-fold").reports_a_measured_result());
}

// --- Sections in JATS ----------------------------------------------------------

#[test]
fn jats_markup_inside_results_that_is_not_results_is_not_admitted() {
    // Written for these rules: a nested Discussion, a bare table, a boxed
    // sidebar with a caption, and Summaries nested and at the top level.
    let xml = r#"<article><front><article-meta><title-group><article-title>T</article-title></title-group></article-meta></front><body><sec sec-type="results"><title>Results</title><p>X raised G 1.5-fold.</p><sec><title>Discussion</title><p>Others saw 4.2-fold.</p></sec><sec><title>Sub</title><p>More 2.2-fold.</p></sec><table><tr><td>Drug X 3.3-fold</td></tr></table><boxed-text><caption><p>Box 5.5-fold</p></caption><p>Box body 6.6-fold</p></boxed-text><sec><title>Summary</title><p>Nested summary 7.7-fold.</p></sec></sec><sec><title>Summary</title><p>Body summary 8.8-fold.</p></sec></body></article>"#;
    let got = jats::split(xml);
    let find = |needle: &str| {
        got.iter()
            .find(|(_, t)| t.contains(needle))
            .map(|(s, _)| s.clone())
            .unwrap_or_else(|| panic!("{needle} missing from {got:?}"))
    };
    assert_eq!(find("1.5-fold"), Section::Results);
    assert_eq!(find("2.2-fold"), Section::Results, "a subsection inherits");
    for n in [
        "4.2-fold", "3.3-fold", "5.5-fold", "6.6-fold", "7.7-fold", "8.8-fold",
    ] {
        assert!(!find(n).reports_a_measured_result(), "{n}: {:?}", find(n));
    }
    assert_eq!(find("3.3-fold"), Section::FreeCopyLegend);
    assert_eq!(find("5.5-fold"), Section::FreeCopyLegend);
}
