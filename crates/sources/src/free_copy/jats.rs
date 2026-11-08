//! Europe PMC's open-access full text, as JATS XML, into labelled passages.
//!
//! A paper in Europe PMC's open-access subset has its full text at
//! `rest/{PMCID}/fullTextXML`, with the publisher's own section markup. That is
//! a better text than any PDF: sections come from `<sec sec-type>` or the
//! section's title rather than from layout, and figures and tables are marked
//! elements rather than guessed blocks. PubTator often has not indexed it yet:
//! measured 2026-11-07, PMIDs 41612427 and 39202360 are in Europe PMC's
//! open-access subset with a PMCID while PubTator's search returned neither
//! with one.
//!
//! Placement follows the PDF splitter's rules where they apply: a top-level
//! body section is named by its `sec-type` or by [`super::sections::heading`]
//! on its title, and anything else is [`Section::Unknown`]. A nested section
//! inherits its parent's placement unless its type or title names a section
//! that reports no result, so a `Discussion` nested inside Results is
//! Discussion, and a body-level `Summary` is not the abstract. Figure and
//! table content, a table outside its wrapper, and any caption are
//! [`Section::FreeCopyLegend`] — placed, not admitted — for the same reason as
//! in a PDF (`D-058`); a boxed sidebar is [`Section::Unknown`]. Front matter
//! other than the abstract is dropped.
//!
//! This is a tag scanner, not an XML parser: it reads element names,
//! `sec-type` and text, decodes the five named entities and numeric character
//! references, and ignores everything else.

use super::sections::heading;
use crate::bioc::Section;

const UNTITLED: &str = "untitled section (free copy)";
const BOXED: &str = "boxed text (free copy)";

#[derive(Debug)]
struct Frame {
    name: String,
    /// The section this element places its text in, when it decides one.
    section: Option<Section>,
    /// A body section waiting for its title to be named.
    awaiting_title: bool,
    /// A section directly under `body` or `back`, which its title places
    /// whatever it says. A nested one is placed by its title only when the
    /// title names a section that reports no result.
    top_level: bool,
}

/// Elements whose text is never prose: maths markup and processing detail.
fn is_skipped(name: &str) -> bool {
    name.starts_with("mml:") || matches!(name, "tex-math" | "object-id" | "alternatives")
}

/// Elements whose end closes a passage.
fn ends_a_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "title"
            | "caption"
            | "td"
            | "th"
            | "tr"
            | "ref"
            | "list-item"
            | "label"
            | "def-item"
            | "disp-quote"
            | "fn"
            | "table"
            | "boxed-text"
            | "table-wrap-foot"
    )
}

fn from_sec_type(t: &str) -> Option<Section> {
    let t = t.trim().to_ascii_lowercase();
    Some(match t.as_str() {
        "intro" | "introduction" | "background" => Section::Introduction,
        "methods" | "materials|methods" | "materials" | "materials-methods"
        | "methods-materials" | "subjects" | "cases" => Section::Methods,
        "results" => Section::Results,
        "discussion" => Section::Discussion,
        "conclusions" | "conclusion" => Section::Conclusion,
        "history"
        | "funding-information"
        | "coi-statement"
        | "data-availability"
        | "author-contributions"
        | "abbreviations"
        | "ethics-statement" => Section::FrontOrBackMatter,
        "supplementary-material" | "display-objects" => Section::FreeCopyLegend,
        _ => return None,
    })
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!("{name}=\""))?;
    let rest = &tag[at + name.len() + 2..];
    rest.split('"').next()
}

/// Decode the five named XML entities and numeric character references.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|&e| e <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

struct Splitter {
    stack: Vec<Frame>,
    out: Vec<(Section, String)>,
    buf: String,
}

impl Splitter {
    fn inside(&self, name: &str) -> bool {
        self.stack.iter().any(|f| f.name == name)
    }

    /// Where text at this point goes, or `None` when it is dropped.
    fn current(&self) -> Option<Section> {
        if self.stack.iter().any(|f| is_skipped(&f.name)) {
            return None;
        }
        if let Some(s) = self.stack.iter().rev().find_map(|f| f.section.clone()) {
            return Some(s);
        }
        if self.inside("front") {
            return None;
        }
        if self.inside("back") {
            return Some(Section::FrontOrBackMatter);
        }
        if self.inside("body") {
            return Some(Section::Unknown(super::sections::UNPLACED.to_string()));
        }
        None
    }

    fn flush(&mut self) {
        let text = self.buf.split_whitespace().collect::<Vec<_>>().join(" ");
        self.buf.clear();
        if text.is_empty() {
            return;
        }
        if let Some(s) = self.current() {
            self.out.push((s, text));
        }
    }

    fn open(&mut self, tag: &str) {
        let name = tag.split_whitespace().next().unwrap_or("").to_string();
        let mut frame = Frame {
            section: None,
            awaiting_title: false,
            top_level: false,
            name: name.clone(),
        };
        match name.as_str() {
            "abstract" => frame.section = Some(Section::Abstract),
            "fig"
            | "table-wrap"
            | "fig-group"
            | "table-wrap-group"
            | "supplementary-material"
            | "table"
            | "caption"
            | "table-wrap-foot"
            | "chem-struct-wrap"
            | "media"
            | "array" => frame.section = Some(Section::FreeCopyLegend),
            "boxed-text" => frame.section = Some(Section::Unknown(BOXED.to_string())),
            "ref-list" => frame.section = Some(Section::Reference),
            "ack" | "fn-group" => frame.section = Some(Section::FrontOrBackMatter),
            "sec" => {
                let typed = attr(tag, "sec-type").and_then(from_sec_type);
                let in_body =
                    (self.inside("body") || self.inside("back")) && !self.inside("abstract");
                let top_level = in_body && !self.stack.iter().any(|f| f.name == "sec");
                if let Some(s) = typed.clone() {
                    if top_level || !s.reports_a_measured_result() {
                        frame.section = Some(s);
                    }
                }
                if in_body && typed.is_none() {
                    frame.awaiting_title = true;
                    frame.top_level = top_level;
                }
            }
            _ => {}
        }
        self.stack.push(frame);
    }

    fn close(&mut self, name: &str) {
        let Some(pos) = self.stack.iter().rposition(|f| f.name == name) else {
            return;
        };
        if name == "title" && pos > 0 && self.stack[pos - 1].awaiting_title {
            let title = self.buf.split_whitespace().collect::<Vec<_>>().join(" ");
            let named = heading(&title);
            let parent = &mut self.stack[pos - 1];
            parent.awaiting_title = false;
            parent.section = if parent.top_level {
                Some(named.unwrap_or_else(|| Section::Unknown(UNTITLED.to_string())))
            } else {
                named.filter(|s| !s.reports_a_measured_result())
            };
            self.buf.clear();
            self.stack.truncate(pos);
            return;
        }
        if ends_a_block(name)
            || matches!(
                name,
                "sec" | "abstract" | "fig" | "table-wrap" | "caption" | "boxed-text"
            )
        {
            self.flush();
        }
        self.stack.truncate(pos);
    }
}

/// Split one JATS article into labelled passages.
pub fn split(xml: &str) -> Vec<(Section, String)> {
    let mut s = Splitter {
        stack: Vec::new(),
        out: Vec::new(),
        buf: String::new(),
    };
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        let text = &rest[..lt];
        if !text.is_empty() && s.current().is_some() {
            s.buf.push_str(&decode(text));
        }
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else {
            break;
        };
        let tag = &rest[1..gt];
        rest = &rest[gt + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            s.close(name.trim());
        } else if tag.ends_with('/') {
            // Self-closing: a break between words, nothing more.
            s.buf.push(' ');
        } else {
            let name = tag.split_whitespace().next().unwrap_or("");
            if ends_a_block(name) {
                s.flush();
            }
            s.open(tag);
        }
        // Element boundaries separate words: `<td>1</td><td>2</td>`.
        if !s.buf.ends_with(' ') {
            s.buf.push(' ');
        }
    }
    s.flush();
    s.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_are_decoded() {
        assert_eq!(
            decode("a &amp; b &lt;5&gt; &#956;M &#x3bc;M"),
            "a & b <5> μM μM"
        );
        assert_eq!(decode("R&D"), "R&D");
    }

    #[test]
    fn a_body_section_is_named_by_its_type_or_its_title() {
        let xml = r#"<article><front><article-meta><title-group><article-title>T</article-title></title-group><abstract><p>Drug X raised G 2-fold.</p></abstract></article-meta></front><body><sec sec-type="intro"><title>Intro</title><p>Others saw 3-fold.</p></sec><sec><title>3. Results</title><p>X raised G 1.5-fold.</p><sec><title>Sub</title><p>More 20%.</p></sec><fig><caption><p>Fig legend 4-fold.</p></caption></fig></sec><sec><title>Results and Discussion</title><p>Mixed 5-fold.</p></sec></body><back><ref-list><ref><mixed-citation>Ref 6-fold.</mixed-citation></ref></ref-list></back></article>"#;
        let got = split(xml);
        let find = |needle: &str| {
            got.iter()
                .find(|(_, t)| t.contains(needle))
                .map(|(s, _)| s.clone())
                .unwrap_or_else(|| panic!("{needle} missing from {got:?}"))
        };
        assert_eq!(find("Drug X raised"), Section::Abstract);
        assert_eq!(find("Others saw"), Section::Introduction);
        assert_eq!(find("X raised G 1.5-fold"), Section::Results);
        assert_eq!(find("More 20%"), Section::Results);
        assert_eq!(find("Fig legend"), Section::FreeCopyLegend);
        assert!(!find("Mixed 5-fold").reports_a_measured_result());
        assert_eq!(find("Ref 6-fold"), Section::Reference);
        assert!(
            got.iter().all(|(_, t)| !t.contains("T ")),
            "front matter dropped"
        );
    }

    #[test]
    fn an_entity_this_decoder_does_not_know_is_kept_as_written() {
        assert_eq!(decode("p &nbsp; 0.05"), "p &nbsp; 0.05");
        assert_eq!(decode("&#xZZ; &#;"), "&#xZZ; &#;");
    }

    #[test]
    fn back_matter_outside_the_reference_list_is_labelled_and_not_admitted() {
        let xml = "<article><body><sec sec-type=\"results\"><p>X raised G 2-fold.</p></sec></body>\
                   <back><ack><p>Funded by grant 3-fold.</p></ack></back></article>";
        let got = split(xml);
        let ack = got.iter().find(|(_, t)| t.contains("Funded")).unwrap();
        assert_eq!(ack.0, Section::FrontOrBackMatter);
        assert!(!ack.0.reports_a_measured_result());
    }

    #[test]
    fn markup_inside_an_alternatives_block_is_dropped() {
        // `<alternatives>` holds the same formula twice (MathML and TeX);
        // reading both would duplicate it into the sentence.
        let xml = "<article><body><sec sec-type=\"results\"><p>Ratio <alternatives>\
                   <mml:math><mml:mn>2</mml:mn></mml:math><tex-math>2</tex-math>\
                   </alternatives> fold.</p></sec></body></article>";
        let got = split(xml);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].1, "Ratio fold.");
    }

    #[test]
    fn text_outside_the_article_a_stray_close_and_a_cut_off_tag_are_survived() {
        let xml = "preamble <article></p><body><sec sec-type=\"results\"><p>X raised G 2-fold.</p>\
                   </sec></body></article> trailing <p";
        let got = split(xml);
        assert_eq!(
            got,
            vec![(Section::Results, "X raised G 2-fold.".to_string())]
        );
    }
}
