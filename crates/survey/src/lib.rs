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
pub mod gold;
pub mod read;
pub mod route;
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

/// A publication index a survey asks (`D-092`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Index {
    EuropePmc,
    PubMed,
    Pmc,
    PubTator,
    Crossref,
    Doaj,
}

impl Index {
    /// Every index, in the order they are asked.
    pub const ALL: [Self; 6] = [
        Self::EuropePmc,
        Self::PubMed,
        Self::Pmc,
        Self::PubTator,
        Self::Crossref,
        Self::Doaj,
    ];

    /// The index's name on the command line.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::EuropePmc => "europe-pmc",
            Self::PubMed => "pubmed",
            Self::Pmc => "pmc",
            Self::PubTator => "pubtator",
            Self::Crossref => "crossref",
            Self::Doaj => "doaj",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::EuropePmc => "Europe PMC",
            Self::PubMed => "PubMed",
            Self::Pmc => "PMC",
            Self::PubTator => "PubTator",
            Self::Crossref => "Crossref",
            Self::Doaj => "DOAJ",
        }
    }

    /// What the index covers, in a phrase.
    pub const fn covers(self) -> &'static str {
        match self {
            Self::EuropePmc => "PubMed, PMC full text and preprints",
            Self::PubMed => "titles and abstracts MEDLINE indexes",
            Self::Pmc => "the papers PubMed Central holds",
            Self::PubTator => "PubMed records with tagged genes and chemicals",
            Self::Crossref => "every registered DOI, loosely matched",
            Self::Doaj => "open-access journals",
        }
    }
}

impl std::str::FromStr for Index {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|i| i.slug() == s.trim().to_ascii_lowercase())
            .ok_or_else(|| {
                format!(
                    "{s:?} is not a publication index; the indexes are {}",
                    Self::ALL.map(Self::slug).join(", ")
                )
            })
    }
}

/// What asking one index came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum IndexState {
    Listed {
        /// Records the index says match.
        matching: u64,
        /// Records it returned for this list.
        returned: usize,
        /// Returned records left out because neither the title nor the
        /// returned abstract names the topic.
        off_topic: usize,
        query: String,
    },
    /// The index could not be asked. Not a finding of no papers.
    Failed { why: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexReport {
    pub index: Index,
    #[serde(flatten)]
    pub state: IndexState,
}

impl IndexReport {
    pub fn describe(&self) -> String {
        match &self.state {
            IndexState::Listed {
                matching,
                returned,
                off_topic,
                ..
            } => format!(
                "{}: {matching} matching, {returned} returned{}",
                self.index.label(),
                if *off_topic > 0 {
                    format!(", {off_topic} left out as off topic")
                } else {
                    String::new()
                }
            ),
            IndexState::Failed { why } => {
                format!("{}: could not be asked ({why})", self.index.label())
            }
        }
    }
}

/// Why a paper is in a list beyond matching the topic: Engine L retrieved it
/// for a compound and a target gene (`D-092`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub compound: String,
    pub gene: String,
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
    /// The indexes that listed it. Empty on a survey made before `D-092`,
    /// which asked Europe PMC alone.
    #[serde(default)]
    pub listed_by: Vec<Index>,
    /// The compound and target pairs it was retrieved for, if any.
    #[serde(default)]
    pub wanted_for: Vec<Pair>,
}

impl PaperRow {
    /// A paper known by its PMID and nothing an index returned about it:
    /// one a compound-and-target search retrieved, or a gold row's.
    pub fn of_pmid(
        pmid: u32,
        title: &str,
        doi: Option<&str>,
        pmcid: Option<&str>,
        wanted_for: Vec<Pair>,
    ) -> Self {
        Self {
            key: format!("PMID:{pmid}"),
            pmid: Some(pmid),
            pmcid: pmcid.and_then(dr_sources::paper_lists::normal_pmcid),
            doi: doi.and_then(dr_sources::paper_lists::normal_doi),
            title: title.to_string(),
            authors: String::new(),
            journal: None,
            year: None,
            kinds: Vec::new(),
            substances: Vec::new(),
            cited_by: 0,
            mention: Mention::Elsewhere,
            access: Access::AbstractOnly,
            has_supplementary: false,
            abstract_text: None,
            counts: None,
            listed_by: if wanted_for.is_empty() {
                Vec::new()
            } else {
                vec![Index::PubTator]
            },
            wanted_for,
        }
    }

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
    /// Records **Europe PMC** reports as matching the query, and no other
    /// index: it is the one of the six that returns a total. 0 when Europe
    /// PMC was not asked or did not answer, which is not a claim about the
    /// other five. Print it under that name or not at all.
    pub hit_count: u64,
    /// Papers the union held that `limit` cut off. Each index returns up to
    /// the limit and the merged list is then cut to it, so the papers only
    /// the later indexes listed are the ones lost.
    #[serde(default)]
    pub dropped_by_the_limit: usize,
    pub papers: Vec<PaperRow>,
    /// What each index asked came to. Empty on a survey made before `D-092`.
    #[serde(default)]
    pub indexes: Vec<IndexReport>,
    /// The genes whose amounts a reader is asked for: a run's targets. A
    /// piece read again is asked the same question, so today's answer is
    /// reused. Empty on a survey no run made.
    #[serde(default)]
    pub genes: Vec<String>,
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

pub use dr_core::disease_model::Effect;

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
    /// The model's word that the system carries the disease: a patient's
    /// cells, or cells or animals lacking the gene.
    #[serde(default)]
    pub in_a_disease_model: bool,
    /// The tissue the system is, in the model's word, when it named one of
    /// the project's categories.
    #[serde(default)]
    pub tissue: Option<dr_core::tissue::Tissue>,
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
    /// Amounts by which a compound changed a gene's product (`D-092`). Empty
    /// on a reading made before the reader was asked for them.
    #[serde(default)]
    pub amounts: Vec<Amount>,
    /// What the model returned and the check refused, each with its reason.
    pub dropped: Vec<String>,
}

/// One amount by which a compound changed a gene's product, as a model read
/// it and [`read::check`] located it in the piece (`D-092`).
///
/// A reading and not evidence: it has no provenance and no accession, and
/// `dr_layer2::extract::verify` decides whether it can become a measured
/// effect. `gene` is the model's choice among the genes it was asked about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Amount {
    pub agent: String,
    pub agent_is_a_compound: bool,
    pub gene: String,
    pub measured_entity: String,
    pub measured_entity_is_the_gene_product: bool,
    /// The number as printed, without its unit.
    pub magnitude: Option<serde_json::Number>,
    pub magnitude_kind: dr_sources::anthropic::MagnitudeKind,
    pub direction: dr_sources::anthropic::ProposedDirection,
    pub measurand: dr_sources::anthropic::ProposedMeasurand,
    pub system: String,
    pub condition: String,
    /// Verbatim in the piece's text or legend.
    pub quote: String,
}

impl Amount {
    /// The amount as one phrase: the number, its kind, its direction and
    /// what was measured, each as the model gave it.
    pub fn describe(&self) -> String {
        use dr_sources::anthropic::{MagnitudeKind, ProposedDirection, ProposedMeasurand};
        let number = self
            .magnitude
            .as_ref()
            .map_or("no number".to_string(), ToString::to_string);
        let kind = match self.magnitude_kind {
            MagnitudeKind::Fold => "-fold",
            MagnitudeKind::PercentChange => "%",
            MagnitudeKind::ResidualLevel => "% of control (a level, not a change)",
            MagnitudeKind::NotAMagnitudeOfChange | MagnitudeKind::None => " (not a change)",
        };
        let direction = match self.direction {
            ProposedDirection::Increase => "increase",
            ProposedDirection::Decrease => "decrease",
            ProposedDirection::NoChange => "no change",
            ProposedDirection::NotStated => "direction not stated",
        };
        let measured = match self.measurand {
            ProposedMeasurand::Transcript => "mRNA",
            ProposedMeasurand::Protein => "protein",
            ProposedMeasurand::TranscriptAndProtein => "mRNA and protein",
            ProposedMeasurand::PromoterReporter => "promoter reporter",
            ProposedMeasurand::Activity => "activity",
            ProposedMeasurand::NotAGeneProduct => "not the gene's product",
            ProposedMeasurand::Unspecified => "measurand not stated",
        };
        format!("{number}{kind} {direction}, {measured}")
    }

    /// This amount as the proposal `dr_layer2::extract::verify` checks.
    pub fn proposal(&self) -> dr_sources::anthropic::RawProposal {
        dr_sources::anthropic::RawProposal {
            supports_effect_size: true,
            agent: self.agent.clone(),
            agent_is_a_compound: self.agent_is_a_compound,
            measured_entity: self.measured_entity.clone(),
            measured_entity_is_the_gene_product: self.measured_entity_is_the_gene_product,
            magnitude: self.magnitude.as_ref().and_then(serde_json::Number::as_f64),
            magnitude_kind: self.magnitude_kind,
            direction: self.direction,
            measurand: self.measurand.clone(),
            system: self.system.clone(),
            condition: self.condition.clone(),
            quote: self.quote.clone(),
            rejection_reason: String::new(),
        }
    }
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
    /// Where the text pieces came from. `None` on a page fetched before
    /// `D-092`, whose text was PMC's or the search record's abstract.
    #[serde(default)]
    pub text_from: Option<TextFrom>,
}

/// Where a page's text came from (`D-092`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum TextFrom {
    /// PMC's open-access copy of the article.
    PmcOpenAccess,
    /// PubTator's export of the article's text.
    PubTator,
    /// A free copy found elsewhere and converted from PDF.
    FreeCopy(dr_sources::free_copy::FreeCopyCitation),
    /// Only the abstract an index returned.
    AbstractOnly,
}

impl TextFrom {
    pub fn label(&self) -> String {
        match self {
            Self::PmcOpenAccess => "PMC's open-access copy".into(),
            Self::PubTator => "PubTator's copy of the text".into(),
            Self::FreeCopy(c) => format!("a free copy ({})", c.url),
            Self::AbstractOnly => "the abstract only".into(),
        }
    }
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

    /// Every amount a model read on this page, with its piece.
    pub fn amounts(&self) -> impl Iterator<Item = (&Piece, &Amount)> {
        self.pieces.iter().flat_map(|p| {
            p.reading
                .iter()
                .flat_map(move |r| r.amounts.iter().map(move |a| (p, a)))
        })
    }

    /// The page's text as the document a quote is located in and whose
    /// sections decide whether a number can be this paper's own result.
    /// `None` for a page with no PMID, which no reading can cite.
    pub fn document(&self) -> Option<dr_sources::bioc::BiocDocument> {
        use dr_sources::bioc::{BiocDocument, BiocPassage, Section, TextOrigin};
        let pmid = dr_core::Pmid::new(self.pmid?).ok()?;
        let mut passages = Vec::new();
        let mut offset = 0;
        let mut push = |section: Section, text: &str| {
            if text.trim().is_empty() {
                return;
            }
            passages.push(BiocPassage {
                section,
                document_offset: offset,
                text: text.to_string(),
                annotations: Vec::new(),
                figure: None,
            });
            offset += text.len() + 1;
        };
        for piece in &self.pieces {
            match (&piece.kind, &piece.content) {
                (PieceKind::Text, Content::Text { text }) => {
                    let section = if piece.label == fetch::ABSTRACT_LABEL {
                        Section::Abstract
                    } else if piece.label == fetch::LEGENDS_LABEL {
                        Section::FigureCaption
                    } else {
                        Section::Results
                    };
                    push(section, text);
                }
                (PieceKind::Figure, _) => push(Section::FigureCaption, &piece.caption),
                (PieceKind::Table, _) => push(Section::TableCaption, &piece.caption),
                _ => {}
            }
        }
        Some(BiocDocument {
            pmid,
            pmcid: self.pmcid.clone(),
            passages,
            origin: match &self.text_from {
                Some(TextFrom::FreeCopy(c)) => TextOrigin::FreeCopy(c.clone()),
                Some(TextFrom::PmcOpenAccess) => TextOrigin::PmcOpenAccess,
                _ => TextOrigin::PubTator,
            },
        })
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

/// [`names`], in the name's own case: for a gene symbol that is also a word.
pub fn names_exactly(text: &str, name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    text.match_indices(name).any(|(at, m)| {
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
        assert!(names_exactly("the REST gene", "REST"));
        assert!(!names_exactly("the rest of the cells", "REST"));
        assert!(!names_exactly("anything", " "));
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
