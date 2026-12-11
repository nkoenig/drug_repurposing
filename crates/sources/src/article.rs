//! One JATS article as its parts: text by section, tables as grids, figures
//! with their image file, and the supplementary files it names (`D-083`).
//!
//! [`crate::free_copy::jats`] reads the same XML into labelled passages for
//! Engine L and deliberately places a table or a legend where it cannot be
//! admitted as a result. This reader keeps them: a table is rows and columns,
//! a figure is a legend and the name of its image, and a supplementary file is
//! a name to look up in the article's package ([`crate::pmc_oa`]).
//!
//! A table is expanded to a rectangle: a cell spanning several columns or rows
//! is repeated in each, so every row has a value under every header.

use crate::bioc::Section;
use roxmltree::{Document, Node, ParsingOptions};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum ArticleError {
    #[error("the article is not well-formed XML: {0}")]
    Xml(String),
    #[error("the XML holds no <article>")]
    NoArticle,
}

/// One table of the article.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArticleTable {
    /// `Table 1`, as the article labels it. Empty when it gives none.
    pub label: String,
    pub caption: String,
    /// One name per column: the header rows joined top to bottom.
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub footnotes: String,
    /// The image file, when the publisher supplied the table as a picture
    /// and no cells.
    pub image: Option<String>,
}

/// One figure of the article.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArticleFigure {
    pub label: String,
    pub legend: String,
    /// The image file's name as the XML gives it, often without an extension.
    pub image: Option<String>,
}

/// One supplementary file the article names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupplementaryFile {
    /// What the article calls it: `Supplemental Table S7`.
    pub label: String,
    pub file: String,
}

/// One run of body text under one heading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    pub section: Section,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Article {
    pub title: String,
    pub abstract_text: String,
    pub passages: Vec<Passage>,
    pub tables: Vec<ArticleTable>,
    pub figures: Vec<ArticleFigure>,
    pub supplementary: Vec<SupplementaryFile>,
}

impl Article {
    /// The text of every passage a result can be reported in, in order.
    pub fn results_text(&self) -> String {
        self.passages
            .iter()
            .filter(|p| p.section.reports_a_measured_result())
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// All text under `node`, whitespace collapsed, skipping `skip` elements.
fn text_without(node: Node<'_, '_>, skip: &[&str]) -> String {
    fn walk(n: Node<'_, '_>, skip: &[&str], out: &mut String) {
        for c in n.children() {
            if c.is_text() {
                out.push_str(c.text().unwrap_or(""));
            } else if c.is_element() && !skip.contains(&c.tag_name().name()) {
                walk(c, skip, out);
                // A block ends a word: "<p>a</p><p>b</p>" is "a b".
                out.push(' ');
            }
        }
    }
    let mut out = String::new();
    walk(node, skip, &mut out);
    squash(&out)
}

fn text(node: Node<'_, '_>) -> String {
    text_without(node, &[])
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| c.has_tag_name(name))
}

fn descendant<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.descendants().find(|c| c.has_tag_name(name))
}

/// The `href` of a `<graphic>` or `<media>`, whatever namespace prefix it has.
fn href(node: Node<'_, '_>) -> Option<String> {
    node.attributes()
        .find(|a| a.name() == "href")
        .map(|a| a.value().trim().to_string())
        .filter(|v| !v.is_empty())
}

fn span(cell: Node<'_, '_>, name: &str) -> usize {
    cell.attribute(name)
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 200)
}

/// The rows under `rows_parent` as a rectangle, spans repeated.
fn grid(trs: &[Node<'_, '_>]) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    // Cells still owed to later rows by a rowspan: (column, rows left, text).
    let mut carried: Vec<(usize, usize, String)> = Vec::new();
    for tr in trs {
        let mut row: Vec<Option<String>> = Vec::new();
        let place = |row: &mut Vec<Option<String>>, at: usize, value: String| {
            if row.len() <= at {
                row.resize(at + 1, None);
            }
            row[at] = Some(value);
        };
        for (col, left, value) in &mut carried {
            place(&mut row, *col, value.clone());
            *left -= 1;
        }
        carried.retain(|(_, left, _)| *left > 0);
        let mut at = 0;
        for cell in tr
            .children()
            .filter(|c| c.has_tag_name("td") || c.has_tag_name("th"))
        {
            while row.get(at).is_some_and(Option::is_some) {
                at += 1;
            }
            let value = text(cell);
            let (cols, rows) = (span(cell, "colspan"), span(cell, "rowspan"));
            for c in at..at + cols {
                place(&mut row, c, value.clone());
                if rows > 1 {
                    carried.push((c, rows - 1, value.clone()));
                }
            }
            at += cols;
        }
        out.push(row.into_iter().map(Option::unwrap_or_default).collect());
    }
    let width = out.iter().map(Vec::len).max().unwrap_or(0);
    for row in &mut out {
        row.resize(width, String::new());
    }
    out
}

fn trs_under<'a, 'i>(parent: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    parent.children().filter(|c| c.has_tag_name("tr")).collect()
}

fn table(wrap: Node<'_, '_>) -> ArticleTable {
    let mut head: Vec<Vec<String>> = Vec::new();
    let mut body: Vec<Vec<String>> = Vec::new();
    if let Some(t) = descendant(wrap, "table") {
        let mut head_rows = Vec::new();
        let mut body_rows = trs_under(t);
        for part in t.children().filter(Node::is_element) {
            match part.tag_name().name() {
                "thead" => head_rows.extend(trs_under(part)),
                "tbody" | "tfoot" => body_rows.extend(trs_under(part)),
                _ => {}
            }
        }
        // No <thead>: a first row made of <th> cells is the header.
        if head_rows.is_empty()
            && body_rows.first().is_some_and(|r| {
                r.children()
                    .filter(Node::is_element)
                    .all(|c| c.has_tag_name("th"))
            })
        {
            head_rows.push(body_rows.remove(0));
        }
        // One grid, so a header cell's rowspan cannot leak into the body's
        // column count and the two halves share a width.
        let all: Vec<Node<'_, '_>> = head_rows.iter().chain(&body_rows).copied().collect();
        let mut cells = grid(&all);
        body = cells.split_off(head_rows.len().min(cells.len()));
        head = cells;
    }
    let width = body
        .iter()
        .chain(&head)
        .map(Vec::len)
        .max()
        .unwrap_or_default();
    let columns = (0..width)
        .map(|c| {
            let mut parts: Vec<&str> = Vec::new();
            for row in &head {
                let v = row.get(c).map(String::as_str).unwrap_or("");
                if !v.is_empty() && parts.last() != Some(&v) {
                    parts.push(v);
                }
            }
            parts.join(" / ")
        })
        .collect();
    ArticleTable {
        label: child(wrap, "label").map(text).unwrap_or_default(),
        caption: child(wrap, "caption").map(text).unwrap_or_default(),
        columns,
        rows: body
            .into_iter()
            .filter(|r| r.iter().any(|c| !c.is_empty()))
            .collect(),
        footnotes: child(wrap, "table-wrap-foot").map(text).unwrap_or_default(),
        image: descendant(wrap, "graphic").and_then(href),
    }
}

fn figure(fig: Node<'_, '_>) -> ArticleFigure {
    ArticleFigure {
        label: child(fig, "label").map(text).unwrap_or_default(),
        legend: child(fig, "caption").map(text).unwrap_or_default(),
        image: descendant(fig, "graphic").and_then(href),
    }
}

/// Elements whose text is not the running text of a section.
const NOT_PROSE: &[&str] = &[
    "table-wrap",
    "fig",
    "fig-group",
    "supplementary-material",
    "sec",
    "title",
    "label",
    "xref",
    "disp-formula",
    "inline-formula",
];

/// The placement of a body section: its `sec-type`, or what its title names.
fn placement(sec: Node<'_, '_>, inherited: &Section) -> Section {
    let by_type = sec.attribute("sec-type").map(|t| {
        let t = t.to_ascii_lowercase();
        match t.split('|').next().unwrap_or("") {
            "intro" | "introduction" | "background" => Section::Introduction,
            "results" | "findings" => Section::Results,
            "methods" | "materials" | "materials|methods" | "subjects" => Section::Methods,
            "discussion" => Section::Discussion,
            "conclusions" | "conclusion" => Section::Conclusion,
            "supplementary-material" => Section::Supplementary,
            _ => Section::Unknown(t),
        }
    });
    let title = child(sec, "title").map(text).unwrap_or_default();
    let by_title = crate::free_copy::sections::heading(&title);
    match (by_type, by_title) {
        (Some(s), _) if !matches!(s, Section::Unknown(_)) => s,
        (_, Some(s)) => s,
        // A subsection keeps its parent's placement.
        _ if !matches!(inherited, Section::Unknown(_)) => inherited.clone(),
        _ => Section::Unknown(title),
    }
}

fn passages(node: Node<'_, '_>, inherited: &Section, out: &mut Vec<Passage>) {
    let mut own = String::new();
    for c in node.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "sec" => {
                let placed = placement(c, inherited);
                passages(c, &placed, out);
            }
            "p" => {
                let t = text_without(c, NOT_PROSE);
                if !t.is_empty() {
                    own.push_str(&t);
                    own.push('\n');
                }
            }
            _ => {}
        }
    }
    let own = own.trim();
    if !own.is_empty() {
        out.push(Passage {
            section: inherited.clone(),
            text: own.to_string(),
        });
    }
}

/// Read one JATS article. `xml` may wrap it in `<pmc-articleset>`.
pub fn parse(xml: &str) -> Result<Article, ArticleError> {
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let doc =
        Document::parse_with_options(xml, options).map_err(|e| ArticleError::Xml(e.to_string()))?;
    let article = doc
        .descendants()
        .find(|n| n.has_tag_name("article"))
        .ok_or(ArticleError::NoArticle)?;
    let front = child(article, "front");
    let mut out = Article {
        title: front
            .and_then(|f| descendant(f, "article-title"))
            .map(text)
            .unwrap_or_default(),
        abstract_text: front
            .and_then(|f| descendant(f, "abstract"))
            .map(|a| text_without(a, &["title", "label"]))
            .unwrap_or_default(),
        ..Article::default()
    };
    if let Some(body) = child(article, "body") {
        // Collected after their children, so reverse into reading order per
        // section: a section's own text follows its subsections' here, which
        // is acceptable because each passage carries its own placement.
        passages(body, &Section::Unknown(String::new()), &mut out.passages);
    }
    for n in article.descendants().filter(Node::is_element) {
        match n.tag_name().name() {
            "table-wrap" => out.tables.push(table(n)),
            "fig" => out.figures.push(figure(n)),
            "supplementary-material" => {
                let file = n
                    .descendants()
                    .filter(|d| d.has_tag_name("media") || d.has_tag_name("graphic"))
                    .find_map(href)
                    .or_else(|| href(n));
                if let Some(file) = file {
                    let label = [child(n, "label"), descendant(n, "caption")]
                        .into_iter()
                        .flatten()
                        .map(text)
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    out.supplementary.push(SupplementaryFile { label, file });
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARTICLE: &str = r#"<?xml version="1.0"?>
<!DOCTYPE pmc-articleset PUBLIC "-//NLM//DTD ARTICLE SET 2.0//EN" "https://dtd.nlm.nih.gov/x.dtd">
<pmc-articleset><article xmlns:xlink="http://www.w3.org/1999/xlink">
<front><article-meta><title-group><article-title>Rescue of <italic>CDKL5</italic> neurons</article-title></title-group>
<abstract><title>Abstract</title><p>Neurons were   hyperexcitable.</p></abstract></article-meta></front>
<body>
<sec sec-type="intro"><title>Introduction</title><p>CDD is severe <xref>1</xref>.</p></sec>
<sec><title>Results</title>
  <sec><title>A screen of 1112 compounds</title><p>Ivabradine restored network activity.</p>
    <fig id="F5"><label>Fig. 5</label><caption><title>Screening.</title><p>m Dose-response.</p></caption>
      <graphic xlink:href="41380_Fig5_HTML"/></fig>
    <table-wrap id="T1"><label>Table 1</label><caption><p>Selected compounds.</p></caption>
      <table><thead>
        <tr><th rowspan="2">Compound</th><th colspan="2">Recovery</th></tr>
        <tr><th>%</th><th>n</th></tr></thead>
        <tbody><tr><td rowspan="2">Ivabradine</td><td>64</td><td>4</td></tr>
               <tr><td>71</td><td>4</td></tr>
               <tr><td></td><td></td><td></td></tr></tbody></table>
      <table-wrap-foot><p>Mean of four spheroids.</p></table-wrap-foot></table-wrap>
  </sec>
  <p>Together these show rescue.</p>
</sec>
<sec><title>Discussion</title><p>Others reported 2-fold changes.</p></sec>
<sec><title>Odd heading</title><p>Unplaced text.</p></sec>
<sec sec-type="supplementary-material"><title>Supplementary information</title>
  <supplementary-material id="M7"><media xlink:href="MOESM12_ESM.xlsx"><caption><p>Supplemental Table S7</p></caption></media></supplementary-material>
  <supplementary-material id="M0"><caption><p>No file</p></caption></supplementary-material>
</sec>
</body></article></pmc-articleset>"#;

    #[test]
    fn an_article_is_read_into_text_tables_figures_and_supplementary_files() {
        let a = parse(ARTICLE).unwrap();
        assert_eq!(a.title, "Rescue of CDKL5 neurons");
        assert_eq!(a.abstract_text, "Neurons were hyperexcitable.");
        assert_eq!(
            a.results_text(),
            "Ivabradine restored network activity.\n\nTogether these show rescue."
        );
        let placed: Vec<&str> = a.passages.iter().map(|p| p.section.as_str()).collect();
        assert!(
            placed.contains(&"introduction") && placed.contains(&"discussion"),
            "{placed:?}"
        );
        assert!(
            a.passages
                .iter()
                .any(|p| p.text == "Unplaced text." && !p.section.reports_a_measured_result())
        );
        // A citation marker is not prose.
        assert!(a.passages.iter().any(|p| p.text == "CDD is severe ."));

        assert_eq!(a.figures.len(), 1);
        assert_eq!(a.figures[0].label, "Fig. 5");
        assert_eq!(a.figures[0].legend, "Screening. m Dose-response.");
        assert_eq!(a.figures[0].image.as_deref(), Some("41380_Fig5_HTML"));

        assert_eq!(
            a.supplementary,
            [SupplementaryFile {
                label: "Supplemental Table S7".into(),
                file: "MOESM12_ESM.xlsx".into()
            }]
        );
    }

    #[test]
    fn a_table_is_a_rectangle_with_spans_repeated_and_headers_joined() {
        let a = parse(ARTICLE).unwrap();
        let t = &a.tables[0];
        assert_eq!(t.label, "Table 1");
        assert_eq!(t.caption, "Selected compounds.");
        assert_eq!(t.columns, ["Compound", "Recovery / %", "Recovery / n"]);
        assert_eq!(
            t.rows,
            [["Ivabradine", "64", "4"], ["Ivabradine", "71", "4"]]
        );
        assert_eq!(t.footnotes, "Mean of four spheroids.");
        assert_eq!(t.image, None);
    }

    #[test]
    fn a_table_without_a_head_takes_a_first_row_of_header_cells_and_a_picture_is_kept() {
        let xml = r#"<article><body><sec><title>Results</title>
            <table-wrap><table><tr><th>Drug</th><th>Effect</th></tr><tr><td>A</td><td>up</td></tr></table></table-wrap>
            <table-wrap><label>Table 2</label><graphic href="t2.jpg"/></table-wrap>
            <table-wrap><table><tr><td>x</td></tr></table></table-wrap>
            </sec></body></article>"#;
        let a = parse(xml).unwrap();
        assert_eq!(a.tables[0].columns, ["Drug", "Effect"]);
        assert_eq!(a.tables[0].rows, [["A", "up"]]);
        assert_eq!(a.tables[1].image.as_deref(), Some("t2.jpg"));
        assert!(a.tables[1].rows.is_empty() && a.tables[1].columns.is_empty());
        assert_eq!(a.tables[2].columns, [""]);
        assert_eq!(a.tables[2].rows, [["x"]]);
    }

    #[test]
    fn what_is_not_an_article_is_an_error() {
        assert!(matches!(parse("<html>"), Err(ArticleError::Xml(_))));
        assert!(matches!(parse("<set/>"), Err(ArticleError::NoArticle)));
        assert!(parse("<article/>").unwrap().passages.is_empty());
    }

    #[test]
    fn a_section_is_placed_by_its_type_before_its_title() {
        let xml = r#"<article><body>
            <sec sec-type="methods"><title>Results of the pilot</title><p>m</p></sec>
            <sec sec-type="results|discussion"><title>x</title><p>r</p></sec>
            <sec sec-type="other7"><title>Conclusions</title><p>c</p></sec>
            </body></article>"#;
        let a = parse(xml).unwrap();
        let by: Vec<(&str, &str)> = a
            .passages
            .iter()
            .map(|p| (p.text.as_str(), p.section.as_str()))
            .collect();
        assert_eq!(
            by,
            [("m", "methods"), ("r", "results"), ("c", "conclusion")]
        );
    }
}
