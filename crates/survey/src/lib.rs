//! A literature survey for one gene (`D-083`).
//!
//! A run's Engine L asks one narrow question of the literature: did a
//! compound change a gene's product by a stated amount. A survey asks the
//! wide one a person starts with: what has been published about this gene and
//! its disease, and what did each paper test and find. It lists every paper
//! Europe PMC returns for the gene's names, fetches a paper's text, tables,
//! figure images and supplementary spreadsheets from PMC's open-access store,
//! and has a signed-in model read each piece for interventions and their
//! results.
//!
//! **A survey is for a person to read. It fills no slot and scores nothing.**
//! Nothing here is a [`dr_core`] evidence type: a [`Finding`] names its
//! intervention as the paper writes it, resolved to no compound (invariant 7),
//! and is a model's reading (invariant 5). What the program checks is narrow
//! and stated per finding in [`Located`]: that the words the model quoted are
//! in the piece it was shown, or that the table row it named holds them. A
//! reading off a figure's image alone is kept and labelled as checked against
//! nothing.

pub mod fetch;
pub mod read;
pub mod search;
pub mod seed;
pub mod store;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

/// Where in a record the topic's names must appear for it to be listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Title or abstract. Papers about the gene.
    TitleOrAbstract,
    /// Anywhere Europe PMC indexes, body text included. Several times as
    /// many papers, most of which mention the gene in passing.
    Anywhere,
}

/// What a survey is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    /// The approved symbol, as typed or as HGNC returned it.
    pub gene: String,
    /// Every name searched for, the symbol first.
    pub names: Vec<String>,
    /// A disease name searched for beside the gene's names.
    pub disease: Option<String>,
    pub scope: Scope,
}

impl Topic {
    /// Every phrase searched for.
    pub fn phrases(&self) -> Vec<&str> {
        self.names
            .iter()
            .map(String::as_str)
            .chain(self.disease.as_deref())
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect()
    }

    /// The Europe PMC query: any of the phrases, each quoted.
    pub fn query(&self) -> String {
        let any = self
            .phrases()
            .iter()
            .map(|p| format!("\"{}\"", p.replace('"', " ")))
            .collect::<Vec<_>>()
            .join(" OR ");
        match self.scope {
            Scope::TitleOrAbstract => format!("TITLE_ABS:({any})"),
            Scope::Anywhere => format!("({any})"),
        }
    }

    /// A folder name for this topic.
    pub fn slug(&self) -> String {
        let gene: String = self
            .gene
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        match self.scope {
            Scope::TitleOrAbstract => gene,
            Scope::Anywhere => format!("{gene}-anywhere"),
        }
    }
}

/// Where a record names the topic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mention {
    Title,
    Abstract,
    /// In neither: the search matched the body, a keyword or an index term.
    Elsewhere,
}

impl Mention {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Abstract => "abstract",
            Self::Elsewhere => "elsewhere",
        }
    }
}

/// What can be fetched for a record, from Europe PMC's own flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// In PMC and open access: its files should be in the store.
    Open,
    /// In PMC without an open licence. An author manuscript may still be in
    /// the store.
    InPmc,
    /// No PMC copy: the abstract is all that is read.
    AbstractOnly,
}

impl Access {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Open => "open access",
            Self::InPmc => "in PMC",
            Self::AbstractOnly => "abstract only",
        }
    }
}

/// What has been fetched and read for one paper.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Counts {
    pub full_text: bool,
    pub tables: usize,
    pub figures: usize,
    /// Sheets of supplementary spreadsheets and delimited files.
    pub sheets: usize,
    /// Supplementary files named and not read, with the reason on the page.
    pub files_not_read: usize,
    pub pieces: usize,
    pub pieces_read: usize,
    pub findings: usize,
    /// Distinct interventions the findings name as compounds, as written.
    pub compounds: Vec<String>,
}

/// One paper in the overview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaperRow {
    /// `PMID:n`, or Europe PMC's `source:id` for a record without one.
    pub key: String,
    pub pmid: Option<u32>,
    pub pmcid: Option<String>,
    pub doi: Option<String>,
    pub title: String,
    pub authors: String,
    pub journal: Option<String>,
    pub year: Option<u16>,
    pub kinds: Vec<String>,
    pub substances: Vec<String>,
    pub cited_by: u32,
    pub mention: Mention,
    pub access: Access,
    pub has_supplementary: bool,
    pub abstract_text: Option<String>,
    /// `None` until the paper is fetched.
    pub counts: Option<Counts>,
}

impl PaperRow {
    /// A file name for this paper's page.
    pub fn file_stem(&self) -> String {
        self.key
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    }

    pub fn is_review(&self) -> bool {
        self.kinds.iter().any(|k| k.eq_ignore_ascii_case("review"))
    }
}

/// The overview: a search and every paper it listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Survey {
    pub topic: Topic,
    pub query: String,
    pub searched_on: NaiveDate,
    /// Records matching the query. More than `papers` when a limit cut the
    /// listing short.
    pub hit_count: u64,
    pub papers: Vec<PaperRow>,
}

impl Survey {
    pub fn row(&self, key: &str) -> Option<&PaperRow> {
        self.papers.iter().find(|p| p.key == key)
    }

    /// Record on its row what `page` now holds.
    pub fn absorb(&mut self, page: &PaperPage) {
        if let Some(row) = self.papers.iter_mut().find(|p| p.key == page.key) {
            row.counts = Some(page.counts());
        }
    }

    /// Every compound the read papers' findings name, with the papers naming
    /// it, most papers first. Names are compared as written, case ignored:
    /// two spellings of one drug are two rows.
    pub fn compounds(&self) -> Vec<CompoundRow> {
        let mut out: Vec<CompoundRow> = Vec::new();
        for paper in &self.papers {
            for name in paper.counts.iter().flat_map(|c| &c.compounds) {
                match out.iter_mut().find(|r| r.name.eq_ignore_ascii_case(name)) {
                    Some(r) => r.papers.push(paper.key.clone()),
                    None => out.push(CompoundRow {
                        name: name.clone(),
                        papers: vec![paper.key.clone()],
                    }),
                }
            }
        }
        out.sort_by(|a, b| {
            b.papers
                .len()
                .cmp(&a.papers.len())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        out
    }
}

/// One compound name and the papers whose findings carry it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompoundRow {
    pub name: String,
    pub papers: Vec<String>,
}

/// Whether PMC's open-access store held the paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Package {
    Held {
        version: u32,
        license: Option<String>,
        retracted: bool,
        /// An author manuscript, not the published version.
        manuscript: bool,
    },
    /// The record has no PMCID, so there is nothing to look up.
    NoPmcid,
    /// The store has no folder for this PMCID. About the store, not the paper.
    NotInTheStore,
    /// The store could not be read. Not an answer about the paper.
    Failed { why: String },
}

/// What kind of piece of a paper a [`Piece`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceKind {
    Text,
    Table,
    Figure,
    /// One sheet of a supplementary file.
    Sheet,
}

impl PieceKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Table => "table",
            Self::Figure => "figure",
            Self::Sheet => "supplementary table",
        }
    }
}

/// What a piece holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Content {
    Text {
        text: String,
    },
    Grid {
        columns: Vec<String>,
        /// The first [`fetch::KEPT_ROWS`] rows.
        rows: Vec<Vec<String>>,
        /// Rows in the source, kept or not.
        total_rows: usize,
    },
    /// An image in the cache, named by the URL and date it is kept under.
    Image {
        url: String,
        mime: String,
        sha256: String,
    },
}

/// One readable piece of a paper: its abstract, its results text, one table,
/// one figure, or one sheet of a supplementary file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub kind: PieceKind,
    /// `Table 1`, `Fig. 5`, `Supplemental Table S7: Sheet2`.
    pub label: String,
    /// The caption or legend. Empty for text.
    pub caption: String,
    pub content: Content,
    pub reading: Option<Reading>,
}

/// What an intervention did to the readout, in the model's reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Improved,
    Worsened,
    NoEffect,
    /// Changed, with no statement of whether that is better.
    Changed,
    NotStated,
}

impl Effect {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Improved => "improved",
            Self::Worsened => "worsened",
            Self::NoEffect => "no effect",
            Self::Changed => "changed",
            Self::NotStated => "not stated",
        }
    }
}

/// What the program checked a finding against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "checked", rename_all = "snake_case")]
pub enum Located {
    /// These words are verbatim in the text, caption or legend shown.
    Quote { quote: String },
    /// This cell is in this row of the table shown (1-based, header apart).
    TableRow { row: usize, cell: String },
    /// Read off the image. Nothing in the legend was quoted, so nothing was
    /// checked.
    ImageOnly { panel: String },
}

impl Located {
    pub fn describe(&self) -> String {
        match self {
            Self::Quote { quote } => format!("quoted from the paper: \u{201c}{quote}\u{201d}"),
            Self::TableRow { row, cell } => format!("table row {row}, cell \u{201c}{cell}\u{201d}"),
            Self::ImageOnly { panel } if panel.is_empty() => {
                "read off the image; checked against nothing".into()
            }
            Self::ImageOnly { panel } => {
                format!("read off the image ({panel}); checked against nothing")
            }
        }
    }
}

/// One result a model read out of one piece.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// What was tested, as the paper writes it. Not resolved to a compound.
    pub intervention: String,
    pub is_compound: bool,
    /// The cells, animals or patients it was tested in.
    pub system: String,
    pub readout: String,
    pub effect: Effect,
    /// The result as the paper prints it: `64% recovery`. May be empty.
    pub value: String,
    pub located: Located,
}

/// A model's reading of one piece, after checking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub reader: String,
    pub read_at: DateTime<Utc>,
    /// One sentence on what the piece shows.
    pub describes: String,
    /// The table column that names the compounds, when the model named one
    /// the table has, with how many distinct names the kept rows hold.
    pub compound_column: Option<CompoundColumn>,
    /// The table columns that hold what was measured, of those the model
    /// named and the table has.
    #[serde(default)]
    pub result_columns: Vec<String>,
    pub findings: Vec<Finding>,
    /// What the model returned and the check refused, each with its reason.
    pub dropped: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompoundColumn {
    pub column: String,
    pub distinct_names: usize,
}

/// Everything fetched and read for one paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaperPage {
    pub key: String,
    pub pmid: Option<u32>,
    pub pmcid: Option<String>,
    pub title: String,
    /// The cache date its files are kept under.
    pub fetched_on: NaiveDate,
    pub package: Package,
    pub pieces: Vec<Piece>,
    /// Supplementary files named and not read: `(file, why)`.
    pub files_not_read: Vec<(String, String)>,
}

impl PaperPage {
    /// Fetched again: a piece that is still the same piece keeps what was
    /// read in it.
    pub fn keep_readings_from(&mut self, old: &PaperPage) {
        for piece in &mut self.pieces {
            piece.reading = old
                .pieces
                .iter()
                .find(|o| o.label == piece.label && o.content == piece.content)
                .and_then(|o| o.reading.clone());
        }
    }

    pub fn findings(&self) -> impl Iterator<Item = (&Piece, &Finding)> {
        self.pieces.iter().flat_map(|p| {
            p.reading
                .iter()
                .flat_map(move |r| r.findings.iter().map(move |f| (p, f)))
        })
    }

    pub fn counts(&self) -> Counts {
        let of = |k: PieceKind| self.pieces.iter().filter(|p| p.kind == k).count();
        let mut compounds: Vec<String> = Vec::new();
        for (_, f) in self.findings().filter(|(_, f)| f.is_compound) {
            if !compounds
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&f.intervention))
            {
                compounds.push(f.intervention.clone());
            }
        }
        Counts {
            full_text: self
                .pieces
                .iter()
                .any(|p| p.kind == PieceKind::Text && p.label == fetch::RESULTS_LABEL),
            tables: of(PieceKind::Table),
            figures: of(PieceKind::Figure),
            sheets: of(PieceKind::Sheet),
            files_not_read: self.files_not_read.len(),
            pieces: self.pieces.len(),
            pieces_read: self.pieces.iter().filter(|p| p.reading.is_some()).count(),
            findings: self.findings().count(),
            compounds,
        }
    }
}

/// Whether `text` holds `name` as a whole word or phrase, case ignored.
pub fn names(text: &str, name: &str) -> bool {
    let (text, name) = (text.to_lowercase(), name.trim().to_lowercase());
    if name.is_empty() {
        return false;
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    text.match_indices(&name).any(|(at, m)| {
        edge(text[..at].chars().next_back()) && edge(text[at + m.len()..].chars().next())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn topic(scope: Scope) -> Topic {
        Topic {
            gene: "CDKL5".into(),
            names: vec!["CDKL5".into(), "STK9".into(), " ".into()],
            disease: Some("CDKL5 deficiency \"disorder\"".into()),
            scope,
        }
    }

    #[test]
    fn a_topic_searches_every_phrase_quoted_in_the_scope_chosen() {
        assert_eq!(
            topic(Scope::TitleOrAbstract).query(),
            "TITLE_ABS:(\"CDKL5\" OR \"STK9\" OR \"CDKL5 deficiency  disorder \")"
        );
        assert!(topic(Scope::Anywhere).query().starts_with("(\"CDKL5\""));
        assert_eq!(topic(Scope::TitleOrAbstract).slug(), "cdkl5");
        assert_eq!(topic(Scope::Anywhere).slug(), "cdkl5-anywhere");
    }

    #[test]
    fn a_name_is_matched_as_a_whole_word() {
        assert!(names("Loss of cdkl5 in neurons", "CDKL5"));
        assert!(names("CDKL5-deficient mice (CDKL5)", "CDKL5"));
        assert!(!names("CDKL50 is another thing", "CDKL5"));
        assert!(!names("xCDKL5", "CDKL5"));
        assert!(!names("anything", " "));
    }

    #[test]
    fn labels_say_what_each_state_is() {
        for m in [Mention::Title, Mention::Abstract, Mention::Elsewhere] {
            assert!(!m.label().is_empty());
        }
        for a in [Access::Open, Access::InPmc, Access::AbstractOnly] {
            assert!(!a.label().is_empty());
        }
        for k in [
            PieceKind::Text,
            PieceKind::Table,
            PieceKind::Figure,
            PieceKind::Sheet,
        ] {
            assert!(!k.label().is_empty());
        }
        for e in [
            Effect::Improved,
            Effect::Worsened,
            Effect::NoEffect,
            Effect::Changed,
            Effect::NotStated,
        ] {
            assert!(!e.label().is_empty());
        }
        let image = Located::ImageOnly {
            panel: String::new(),
        };
        assert!(image.describe().contains("checked against nothing"));
        let panel = Located::ImageOnly { panel: "m".into() };
        assert!(panel.describe().contains("(m)"));
        let row = Located::TableRow {
            row: 3,
            cell: "X".into(),
        };
        assert!(row.describe().contains("row 3"));
        let quote = Located::Quote { quote: "q".into() };
        assert!(quote.describe().contains("quoted"));
    }
}
