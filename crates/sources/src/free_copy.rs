//! Free copies: reading a paper PubMed Central does not carry, from a legal
//! open copy elsewhere (`D-058`, step 3).
//!
//! Engine L reads full text through PubTator's export, which covers PMC. A
//! paper outside PMC often has a free copy anyway: an open-access PDF on the
//! publisher's site, an accepted manuscript in a repository, a preprint.
//! Europe PMC and Unpaywall index those. This module asks both and reads the
//! best-ranked copy that yields text: Europe PMC's own JATS XML when it holds
//! the article open access ([`jats`]), otherwise a PDF converted with
//! `pdftotext` ([`sections`]). Copies closer to the published version come
//! first and a preprint last. The text is returned as a [`BiocDocument`] so
//! the rest of the funnel — magnitude sentences,
//! [`BiocDocument::locate_verbatim`], `verify` — runs unchanged.
//!
//! Four things keep a free copy from passing for PubTator's text:
//!
//! - **The document names the copy** ([`TextOrigin::FreeCopy`]): URL, the URL
//!   the bytes finally came from, host, version and licence, so a preprint is
//!   never read as the published paper.
//! - **The copy must be the paper.** Its text has to carry the paper's DOI or
//!   title (or, for JATS, its PMID) before the reference list; a copy that
//!   does not is [`CopyFailure::NotThePaper`], which says nothing about
//!   whether the paper has an open copy.
//! - **Mentions are name matches, not tagger annotations.** [`ground`] adds
//!   [`MentionSource::NameMatch`] annotations, which resolve as
//!   [`Grounding::NameMatchOnly`], never as either tagger tier. A gene symbol
//!   is matched in its own case, so `REST` is not the word "rest".
//! - **Sections are placed conservatively**, from markup where there is some
//!   and by a heading splitter where there is not, and figure and table
//!   legends are labelled but not admitted.
//!
//! Off by default (`--free-copies`), so no existing figure moves.
//!
//! [`Grounding::NameMatchOnly`]: crate::bioc::Grounding::NameMatchOnly

pub mod jats;
pub mod sections;

use crate::bioc::{
    AnnotationKind, BiocAnnotation, BiocDocument, BiocPassage, GeneVocabulary, MentionSource,
    TextOrigin, whole_word_occurrences,
};
use crate::cache::CacheKey;
use crate::europepmc::{self, EuropePmcRecord};
use crate::http::{Fetcher, refusal_of_host};
use crate::pdftotext::{PdfError, PdfToText};
use crate::unpaywall::{self, UnpaywallAccess, UnpaywallLookup};
use chrono::NaiveDate;
use dr_core::Pmid;
use dr_core::provenance::DbSource;
use serde::{Deserialize, Serialize};

/// Which version of the paper a copy is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyVersion {
    /// The publisher's version of record.
    Published,
    /// The peer-reviewed manuscript before the publisher's typesetting.
    AcceptedManuscript,
    /// Submitted, not yet peer reviewed. **Not the published paper**: its
    /// numbers may have changed in review.
    Preprint,
    /// The index that listed the copy did not say.
    NotStated,
}

impl CopyVersion {
    /// From Unpaywall's `version` field.
    pub fn from_unpaywall(v: Option<&str>) -> Self {
        match v.map(str::trim) {
            Some("publishedVersion") => Self::Published,
            Some("acceptedVersion") => Self::AcceptedManuscript,
            Some("submittedVersion") => Self::Preprint,
            _ => Self::NotStated,
        }
    }

    /// Order of preference when a paper has several copies. A preprint is
    /// read only when nothing closer to the published paper is available.
    const fn rank(self) -> u8 {
        match self {
            Self::Published => 0,
            Self::AcceptedManuscript => 1,
            Self::NotStated => 2,
            Self::Preprint => 3,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Published => "published version",
            Self::AcceptedManuscript => "accepted manuscript",
            Self::Preprint => "preprint",
            Self::NotStated => "version not stated",
        }
    }
}

/// What a copy's bytes are, which decides how its text is extracted and
/// how its sections are placed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyFormat {
    /// A PDF, converted with `pdftotext`; sections guessed by [`sections`].
    #[default]
    Pdf,
    /// Europe PMC's JATS XML; sections from the publisher's markup ([`jats`]).
    JatsXml,
}

/// Which index listed a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyIndex {
    EuropePmc,
    Unpaywall,
}

/// The copy a free-copy text was read from. Travels on the document and on
/// every reading made from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeCopyCitation {
    pub url: String,
    /// The URL's host, e.g. `journals.plos.org`.
    pub host: String,
    /// `publisher` or `repository`, when the index says.
    pub host_type: Option<String>,
    pub version: CopyVersion,
    pub license: Option<String>,
    pub found_by: CopyIndex,
    #[serde(default)]
    pub format: CopyFormat,
    /// The date the text was extracted, which is the date in its cache key.
    pub retrieved: Option<NaiveDate>,
    /// The URL the text came from after redirects, when it was read. `url` is
    /// what the index listed; this is the provenance of the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_from: Option<String>,
}

impl std::fmt::Display for FreeCopyCitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "free copy {} ({}, {}{}, licence {}",
            self.url,
            self.host,
            self.version.label(),
            match self.format {
                CopyFormat::Pdf => "",
                CopyFormat::JatsXml => ", JATS XML",
            },
            self.license.as_deref().unwrap_or("not stated")
        )?;
        if let Some(from) = self.fetched_from.as_deref().filter(|u| *u != self.url) {
            write!(f, ", fetched from {from}")?;
        }
        if let Some(d) = self.retrieved {
            write!(f, ", retrieved {d}")?;
        }
        write!(f, ")")
    }
}

/// The host part of a URL, or the empty string.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    host.split(':').next().unwrap_or("").to_ascii_lowercase()
}

/// The names a compound is matched by in text no tagger has read, and the
/// MeSH identifier those names were resolved to.
///
/// Built from the name the caller asked about and the name PubTator's entity
/// index resolved it to, so the pipeline and the probe match the same words
/// (`D-049`'s rule for genes, applied to chemicals). Matching is whole-word
/// and case-insensitive; brand names and salts not in this list are missed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChemicalNames {
    mesh: String,
    names: Vec<String>,
}

impl ChemicalNames {
    /// Names shorter than three characters are dropped: as whole words in
    /// running text they match abbreviations far more often than the drug.
    pub fn new(mesh: impl Into<String>, names: impl IntoIterator<Item = String>) -> Self {
        let mut names: Vec<String> = names
            .into_iter()
            .map(|n| n.trim().to_ascii_lowercase())
            .filter(|n| n.chars().count() >= 3)
            .collect();
        names.sort();
        names.dedup();
        Self {
            mesh: mesh.into(),
            names,
        }
    }

    /// From PubTator's entity index: the name the caller asked about, the
    /// entity's own name, and its MeSH id. `None` for an entity that is not a
    /// chemical. The one builder the pipeline and the probe share.
    pub fn from_entity(query: &str, hit: &crate::pubtator::EntityHit) -> Option<Self> {
        if hit.biotype != "chemical" {
            return None;
        }
        let mesh = if hit.db_id.starts_with("MESH:") {
            hit.db_id.clone()
        } else {
            format!("MESH:{}", hit.db_id)
        };
        Some(Self::new(mesh, [query.to_string(), hit.name.clone()]))
    }

    pub fn mesh(&self) -> &str {
        &self.mesh
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }
}

/// Build a free copy's document from its extracted text: `pdftotext` output
/// or JATS XML, as `copy.format` says.
pub fn to_document(
    pmid: Pmid,
    pmcid: Option<String>,
    text: &str,
    copy: FreeCopyCitation,
) -> BiocDocument {
    let mut offset = 0usize;
    let placed = match copy.format {
        CopyFormat::Pdf => sections::split(text),
        CopyFormat::JatsXml => jats::split(text),
    };
    let passages = placed
        .into_iter()
        .map(|(section, text)| {
            let p = BiocPassage {
                section,
                document_offset: offset,
                annotations: Vec::new(),
                text,
            };
            offset += p.text.len() + 1;
            p
        })
        .collect();
    BiocDocument {
        pmid,
        pmcid,
        passages,
        origin: TextOrigin::FreeCopy(copy),
    }
}

/// Whether a gene name is a symbol, matched in its own case: no space, and a
/// capital or a digit in it (`UTRN`, `REST`, `DRP1`, `c-Myc`).
fn is_symbol(name: &str) -> bool {
    !name.contains(char::is_whitespace)
        && name.chars().any(|c| c.is_uppercase() || c.is_ascii_digit())
}

/// Mark every whole-word occurrence of the gene's and the compound's names in
/// a free copy, as [`MentionSource::NameMatch`] annotations.
///
/// A gene symbol is matched case-sensitively and every other name, gene or
/// compound, in any case: `REST`, `CLOCK`, `MAX` and `SET` are symbols and
/// also words a sentence uses without naming a gene.
///
/// A gene mention carries **no identifier**: the name matched, and nothing
/// resolved this occurrence to an accession, so [`GeneVocabulary::match_of`]
/// reports it as a name match and never as the accession. A compound mention
/// carries the MeSH id its names were resolved to, which is what
/// [`crate::bioc::CandidateStatement::is_about`] selects on.
///
/// Does nothing to a PubTator document: its tagger already did this, better.
pub fn ground(doc: &mut BiocDocument, gene: &GeneVocabulary, chemical: &ChemicalNames) {
    if !matches!(doc.origin, TextOrigin::FreeCopy(_)) {
        return;
    }
    // (name to find, whether to find it in its own case)
    let gene_names: Vec<(String, bool)> = gene
        .names_as_written()
        .iter()
        .filter(|n| n.chars().count() >= 3)
        .map(|n| {
            if is_symbol(n) {
                (n.clone(), true)
            } else {
                (n.to_ascii_lowercase(), false)
            }
        })
        .collect();
    let chem: Vec<(String, bool)> = chemical
        .names()
        .iter()
        .map(|n| (n.clone(), false))
        .collect();
    for p in &mut doc.passages {
        let lower = p.text.to_ascii_lowercase();
        let mut found: Vec<BiocAnnotation> = Vec::new();
        let mut add =
            |kind: AnnotationKind, identifier: Option<String>, names: &[(String, bool)]| {
                let mut names: Vec<&(String, bool)> = names.iter().collect();
                names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
                for (name, exact) in names {
                    let haystack = if *exact { &p.text } else { &lower };
                    for pos in whole_word_occurrences(haystack, name) {
                        let end = pos + name.len();
                        let overlaps = found.iter().any(|a| {
                            pos < a.offset_in_passage + a.text.len() && a.offset_in_passage < end
                        });
                        let Some(text) = p.text.get(pos..end) else {
                            continue;
                        };
                        if overlaps {
                            continue;
                        }
                        found.push(BiocAnnotation {
                            kind: kind.clone(),
                            identifier: identifier.clone(),
                            text: text.to_string(),
                            offset_in_passage: pos,
                            document_offset: p.document_offset + pos,
                            source: MentionSource::NameMatch,
                        });
                    }
                }
            };
        add(
            AnnotationKind::Chemical,
            Some(chemical.mesh().to_string()),
            &chem,
        );
        add(AnnotationKind::Gene, None, &gene_names);
        found.sort_by_key(|a| a.offset_in_passage);
        p.annotations.extend(found);
    }
}

/// Whether, and how, free copies are read.
#[derive(Debug, Clone, Default)]
pub enum FreeCopyRoute {
    /// The default. Every figure in this repository was measured with it off.
    #[default]
    Off,
    On(FreeCopyReader),
}

impl FreeCopyRoute {
    pub const fn is_on(&self) -> bool {
        matches!(self, Self::On(_))
    }

    pub fn reader(&self) -> Option<&FreeCopyReader> {
        match self {
            Self::On(r) => Some(r),
            Self::Off => None,
        }
    }
}

/// The free-copy route's configuration.
#[derive(Debug, Clone)]
pub struct FreeCopyReader {
    pub unpaywall: UnpaywallAccess,
    pub pdf: PdfToText,
    /// Copies downloaded per paper before giving up. Each is a live download
    /// and a conversion on a cold cache.
    pub max_copies_tried: usize,
}

impl FreeCopyReader {
    pub fn from_env() -> Self {
        Self {
            unpaywall: UnpaywallAccess::from_env(),
            pdf: PdfToText::default(),
            max_copies_tried: 3,
        }
    }
}

/// The source extracted free-copy text is cached under, keyed on the PDF URL.
pub fn text_source() -> DbSource {
    DbSource::Other("free-copy-text".into())
}

/// What Europe PMC said about one paper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EuropePmcLookup {
    NoRecord,
    Record(Box<EuropePmcRecord>),
    /// The request or its parse failed. Not evidence that no copy exists.
    Unavailable {
        reason: String,
    },
}

/// Why one listed copy yielded no text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopyFailure {
    /// The download failed: a refused host, a 403, a body over the limit, a
    /// redirect this route does not follow.
    Download { reason: String },
    /// Text was extracted and it carries neither the paper's DOI nor its
    /// title: another paper, a landing page, a cover sheet. Says nothing about
    /// whether this paper has an open copy.
    NotThePaper { reason: String },
    /// The download arrived and could not be converted.
    Pdf(PdfError),
    /// The text was extracted and could not be cached.
    Cache { reason: String },
}

impl std::fmt::Display for CopyFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Download { reason } => write!(f, "download failed: {reason}"),
            Self::NotThePaper { reason } => write!(f, "not this paper: {reason}"),
            Self::Pdf(e) => write!(f, "{e}"),
            Self::Cache { reason } => write!(f, "cache: {reason}"),
        }
    }
}

/// Everything the free-copy route did for one paper.
#[derive(Debug, Clone, PartialEq)]
pub struct FreeCopySearch {
    pub pmid: Pmid,
    pub doi: Option<String>,
    pub europepmc: EuropePmcLookup,
    pub unpaywall: UnpaywallLookup,
    /// Every copy tried, in order, and what came of it.
    pub tried: Vec<(FreeCopyCitation, Result<usize, CopyFailure>)>,
    /// The first copy whose text was extracted, sectioned and ungrounded.
    pub document: Option<BiocDocument>,
}

/// The free-copy route's answer for one paper. Each way of having no text is
/// its own state, and only one of them is a claim that no free copy exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FreeCopyVerdict {
    /// A copy's text was extracted.
    Read,
    /// Copies were listed and none yielded text.
    CopyUnreadable,
    /// An index lists an open copy only as a web page, which this route does
    /// not read. A copy exists; the zero is about the route.
    OpenCopyNotReadable,
    /// Both indexes answered and neither lists an open copy.
    NoOpenCopy,
    /// Europe PMC lists none, and Unpaywall could not be asked for want of a
    /// DOI.
    NoDoi,
    /// Europe PMC lists none, and Unpaywall was not asked because
    /// `DR_UNPAYWALL_EMAIL` is not set.
    UnpaywallNotConfigured,
    /// An index could not be reached and the other lists none.
    IndexUnavailable,
    /// Europe PMC lists none, and Unpaywall answered 404 for the DOI. A
    /// statement about Unpaywall's coverage, not about the paper.
    UnpaywallNoRecord,
    /// Every copy tried was text that is not this paper.
    CopyNotThePaper,
}

impl FreeCopyVerdict {
    /// Whether this is a statement about the paper's availability rather
    /// than about this run (`D-023`).
    pub const fn is_about_the_paper(self) -> bool {
        matches!(self, Self::Read | Self::NoOpenCopy)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Read => "text extracted",
            Self::CopyUnreadable => "copy listed, no text extracted",
            Self::OpenCopyNotReadable => "open only as a web page",
            Self::NoOpenCopy => "no open copy listed",
            Self::NoDoi => "no DOI, Unpaywall not asked",
            Self::UnpaywallNotConfigured => "Unpaywall not configured",
            Self::IndexUnavailable => "an index was unreachable",
            Self::UnpaywallNoRecord => "Unpaywall has no record of the DOI",
            Self::CopyNotThePaper => "copy listed, text is another paper",
        }
    }
}

impl FreeCopySearch {
    pub fn verdict(&self) -> FreeCopyVerdict {
        if self.document.is_some() {
            return FreeCopyVerdict::Read;
        }
        if !self.tried.is_empty() {
            let all_other_papers = self
                .tried
                .iter()
                .all(|(_, r)| matches!(r, Err(CopyFailure::NotThePaper { .. })));
            return if all_other_papers {
                FreeCopyVerdict::CopyNotThePaper
            } else {
                FreeCopyVerdict::CopyUnreadable
            };
        }
        let europepmc_lists_a_free_page = matches!(
            &self.europepmc,
            EuropePmcLookup::Record(r) if r.links.iter().any(|l| l.availability.is_free())
        );
        if europepmc_lists_a_free_page
            || matches!(self.unpaywall, UnpaywallLookup::OpenWithoutPdf { .. })
        {
            return FreeCopyVerdict::OpenCopyNotReadable;
        }
        if matches!(self.europepmc, EuropePmcLookup::Unavailable { .. })
            || matches!(self.unpaywall, UnpaywallLookup::Unavailable { .. })
        {
            return FreeCopyVerdict::IndexUnavailable;
        }
        match self.unpaywall {
            UnpaywallLookup::NotConfigured => FreeCopyVerdict::UnpaywallNotConfigured,
            UnpaywallLookup::NoDoi => FreeCopyVerdict::NoDoi,
            UnpaywallLookup::NoRecord { .. } => FreeCopyVerdict::UnpaywallNoRecord,
            UnpaywallLookup::NoPdfCopy { .. } => FreeCopyVerdict::NoOpenCopy,
            UnpaywallLookup::OpenWithoutPdf { .. } => FreeCopyVerdict::OpenCopyNotReadable,
            // Located with nothing tried cannot happen: a located record has
            // a PDF link and every listed link is tried up to the cap.
            UnpaywallLookup::Located { .. } => FreeCopyVerdict::CopyUnreadable,
            UnpaywallLookup::Unavailable { .. } => FreeCopyVerdict::IndexUnavailable,
        }
    }
}

/// The copies both indexes list for one paper, best first.
pub fn candidates(
    europepmc: &EuropePmcLookup,
    unpaywall: &UnpaywallLookup,
) -> Vec<FreeCopyCitation> {
    let mut out: Vec<FreeCopyCitation> = Vec::new();
    // Europe PMC's own full text first: the publisher's section markup rather
    // than a layout guess, and no PDF host to refuse the download.
    if let EuropePmcLookup::Record(r) = europepmc {
        if let Some(url) = r.full_text_xml_url() {
            out.push(FreeCopyCitation {
                host: host_of(&url),
                version: if r.author_manuscript {
                    CopyVersion::AcceptedManuscript
                } else {
                    CopyVersion::Published
                },
                license: r.license.clone(),
                found_by: CopyIndex::EuropePmc,
                format: CopyFormat::JatsXml,
                host_type: Some("repository".into()),
                retrieved: None,
                fetched_from: None,
                url,
            });
        }
    }
    if let UnpaywallLookup::Located { record } = unpaywall {
        for l in record.pdf_locations() {
            let Some(url) = l.url_for_pdf.clone() else {
                continue;
            };
            out.push(FreeCopyCitation {
                host: host_of(&url),
                url,
                host_type: l.host_type.clone(),
                version: l.version,
                license: l.license.clone(),
                found_by: CopyIndex::Unpaywall,
                format: CopyFormat::Pdf,
                retrieved: None,
                fetched_from: None,
            });
        }
    }
    if let EuropePmcLookup::Record(r) = europepmc {
        for l in r.free_pdf_links() {
            out.push(FreeCopyCitation {
                host: host_of(&l.url),
                url: l.url.clone(),
                host_type: None,
                version: r.version_of(l),
                license: r.license_of(l),
                found_by: CopyIndex::EuropePmc,
                format: CopyFormat::Pdf,
                retrieved: None,
                fetched_from: None,
            });
        }
    }
    // Unpaywall's entry for a URL comes first and states a version, so the
    // first occurrence is the better-described one.
    let mut seen = std::collections::HashSet::new();
    out.retain(|c| seen.insert(c.url.clone()));
    out.sort_by_key(|c| (c.version.rank(), c.format != CopyFormat::JatsXml));
    out
}

/// Ask Europe PMC about one paper.
///
/// A body that is not a `core` search result is refused before it is cached
/// and reported as [`EuropePmcLookup::Unavailable`], never as
/// [`EuropePmcLookup::NoRecord`].
pub async fn europepmc_lookup(fetcher: &Fetcher, pmid: Pmid) -> EuropePmcLookup {
    let url = europepmc::urls::core_record(pmid.get());
    let key = CacheKey::today(DbSource::Other("europepmc".into()), &url);
    let check = |body: &str| {
        europepmc::parse_core_record(body, pmid.get())
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    match fetcher.get_checked(&key, None, &check).await {
        Ok(resp) => match europepmc::parse_core_record(&resp.body, pmid.get()) {
            Ok(Some(r)) => EuropePmcLookup::Record(Box::new(r)),
            Ok(None) => EuropePmcLookup::NoRecord,
            Err(e) => EuropePmcLookup::Unavailable {
                reason: e.to_string(),
            },
        },
        Err(e) => EuropePmcLookup::Unavailable {
            reason: e.to_string(),
        },
    }
}

/// Whether a full-text response is a JATS article: an `<article>` root
/// element with `<article-meta>` in it. An HTML page has `<article>` elements
/// too, and no `<article-meta>`.
pub fn is_jats_article(body: &str) -> Result<(), String> {
    let head = body.trim_start_matches('\u{feff}').trim_start();
    let root_ok = head.starts_with("<?xml")
        || head.starts_with("<!DOCTYPE article")
        || head.starts_with("<article");
    if root_ok && body.contains("<article") && body.contains("<article-meta") {
        Ok(())
    } else {
        Err("the full-text response is not a JATS article".into())
    }
}

/// What a copy is checked against before its text is read: the identifiers
/// this route already holds for the paper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperIdentity {
    pub pmid: Pmid,
    pub doi: Option<String>,
    pub title: Option<String>,
}

/// How far into a copy's text the DOI or title must appear. Both are printed
/// on the first page; a reference list, where another paper's DOI and title
/// also appear, starts later.
const IDENTITY_SPAN: usize = 20_000;

/// Fewest title words a title match may rest on.
const MIN_TITLE_WORDS: usize = 4;

impl PaperIdentity {
    /// Whether extracted text is this paper: its DOI or its title appears in
    /// the first [`IDENTITY_SPAN`] bytes and before a references heading.
    pub fn check_text(&self, text: &str) -> Result<(), String> {
        let mut end = text.len().min(IDENTITY_SPAN);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let mut head = &text[..end];
        let mut at = 0;
        for line in head.split_inclusive('\n') {
            if sections::heading(line.trim()) == Some(crate::bioc::Section::Reference) {
                head = &head[..at];
                break;
            }
            at += line.len();
        }
        self.check_head(head)
    }

    /// Whether a JATS article is this paper: its PMID or DOI in an
    /// `<article-id>`, or its title, in the front matter.
    pub fn check_jats(&self, xml: &str) -> Result<(), String> {
        let front = xml.split("<body").next().unwrap_or(xml);
        let pmid = format!(">{}</article-id>", self.pmid.get());
        if front.contains("pub-id-type=\"pmid\"") && front.contains(&pmid) {
            return Ok(());
        }
        let mut text = String::with_capacity(front.len());
        let mut in_tag = false;
        for c in front.chars() {
            match c {
                '<' => in_tag = true,
                '>' => {
                    in_tag = false;
                    text.push(' ');
                }
                c if !in_tag => text.push(c),
                _ => {}
            }
        }
        self.check_head(&text)
    }

    fn check_head(&self, head: &str) -> Result<(), String> {
        let doi = self.doi.as_deref().and_then(unpaywall::normalise_doi);
        let title = self
            .title
            .as_deref()
            .map(words)
            .filter(|w| w.len() >= MIN_TITLE_WORDS);
        if doi.is_none() && title.is_none() {
            return Err("no DOI or title to check the copy against".into());
        }
        if let Some(doi) = &doi {
            if contains_doi(head, doi) {
                return Ok(());
            }
        }
        if let Some(title) = &title {
            // A word broken across lines by a hyphen is one word.
            let joined = head.replace("-\n", "");
            let body = words(&joined);
            if body.windows(title.len()).any(|w| w == title.as_slice()) {
                return Ok(());
            }
        }
        Err(format!(
            "neither the DOI ({}) nor the title is on the copy's first pages",
            doi.as_deref().unwrap_or("none held")
        ))
    }
}

/// Lower-case alphanumeric words.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether `text` carries `doi` (lower-case) as a whole DOI: not followed by
/// more DOI characters, so `10.1/abc` does not match `10.1/abc.12` or
/// `10.1/abc.g001`.
fn contains_doi(text: &str, doi: &str) -> bool {
    let lower = text.to_lowercase();
    let mut from = 0;
    while let Some(rel) = lower.get(from..).and_then(|h| h.find(doi)) {
        let pos = from + rel;
        from = pos + doi.len();
        let before = lower[..pos].chars().next_back();
        let mut after = lower[pos + doi.len()..].chars();
        let next = after.next();
        let then = after.next();
        let before_ok = before.is_none_or(|c| !c.is_alphanumeric());
        let after_ok = match next {
            None => true,
            Some(c) if c.is_alphanumeric() => false,
            Some('.' | '-' | '_' | '/') => then.is_none_or(|c| !c.is_alphanumeric()),
            Some(_) => true,
        };
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

/// The cached form of a free copy's extracted text: the text and the URL its
/// bytes came from.
#[derive(Debug, Serialize, Deserialize)]
struct CachedText {
    fetched_from: String,
    text: String,
}

/// One copy's text, the date in its cache key, and where its bytes came from.
struct CopyText {
    text: String,
    date: NaiveDate,
    fetched_from: String,
}

/// Why `url` will not be downloaded, or `None`. An index's listing is not
/// trusted to name a host this machine should send a request to.
fn refusal_to_list(url: &str) -> Option<String> {
    let Ok(u) = reqwest::Url::parse(url) else {
        return Some("not a URL".into());
    };
    if !matches!(u.scheme(), "http" | "https") {
        return Some(format!("scheme {} is not http or https", u.scheme()));
    }
    refusal_of_host(u.host_str().unwrap_or(""))
}

/// The text of one copy, from the cache or by downloading and converting it,
/// once it is shown to be this paper. Nothing that fails a check is cached.
async fn copy_text(
    fetcher: &Fetcher,
    pdf: &PdfToText,
    copy: &FreeCopyCitation,
    identity: &PaperIdentity,
) -> Result<CopyText, CopyFailure> {
    let url = copy.url.as_str();
    let not_this = |reason| CopyFailure::NotThePaper { reason };
    if copy.format == CopyFormat::JatsXml {
        let key = CacheKey::today(DbSource::Other("europepmc".into()), url);
        let check = |body: &str| is_jats_article(body);
        let body = fetcher
            .get_checked(&key, Some("application/xml"), &check)
            .await
            .map_err(|e| CopyFailure::Download {
                reason: e.to_string(),
            })?
            .body;
        identity.check_jats(&body).map_err(not_this)?;
        return Ok(CopyText {
            text: body,
            date: key.date,
            fetched_from: url.to_string(),
        });
    }
    let key = CacheKey::today(text_source(), url);
    if let Ok(Some(hit)) = fetcher.cached(&key) {
        if let Ok(c) = serde_json::from_str::<CachedText>(&hit.body) {
            identity.check_text(&c.text).map_err(not_this)?;
            return Ok(CopyText {
                text: c.text,
                date: key.date,
                fetched_from: c.fetched_from,
            });
        }
    }
    if let Some(reason) = refusal_to_list(url) {
        return Err(CopyFailure::Download { reason });
    }
    let (bytes, fetched_from) = fetcher
        .get_bytes(
            &text_source(),
            url,
            "application/pdf,*/*;q=0.5",
            pdf.max_input_bytes,
        )
        .await
        .map_err(|e| CopyFailure::Download {
            reason: e.to_string(),
        })?;
    let text = pdf.convert(&bytes).await.map_err(CopyFailure::Pdf)?;
    identity.check_text(&text).map_err(not_this)?;
    let cached = CachedText {
        fetched_from: fetched_from.clone(),
        text,
    };
    let body = serde_json::to_string(&cached).map_err(|e| CopyFailure::Cache {
        reason: e.to_string(),
    })?;
    fetcher.store(&key, &body).map_err(|e| CopyFailure::Cache {
        reason: e.to_string(),
    })?;
    Ok(CopyText {
        text: cached.text,
        date: key.date,
        fetched_from,
    })
}

/// The cached body of a PDF copy's text, for seeding a cache in tests and
/// tools: `text` as extracted from bytes that came from `fetched_from`.
pub fn cached_text_body(fetched_from: &str, text: &str) -> String {
    serde_json::to_string(&CachedText {
        fetched_from: fetched_from.to_string(),
        text: text.to_string(),
    })
    .unwrap_or_default()
}

/// Find and read a free copy of one paper.
///
/// `doi_hint` is used when Europe PMC has no DOI for the record (PubTator's
/// search results carry one). The document comes back ungrounded; call
/// [`ground`] with the pair being read.
pub async fn read(
    fetcher: &Fetcher,
    reader: &FreeCopyReader,
    pmid: Pmid,
    doi_hint: Option<&str>,
) -> FreeCopySearch {
    let europepmc = europepmc_lookup(fetcher, pmid).await;
    let (doi, pmcid, title) = match &europepmc {
        EuropePmcLookup::Record(r) => (r.doi.clone(), r.pmcid.clone(), r.title.clone()),
        _ => (None, None, None),
    };
    let doi = doi.or_else(|| {
        doi_hint
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_string)
    });
    let unpaywall = unpaywall::lookup(fetcher, &reader.unpaywall, doi.as_deref()).await;
    let identity = PaperIdentity {
        pmid,
        doi: doi.clone(),
        title,
    };

    let mut search = FreeCopySearch {
        pmid,
        doi,
        tried: Vec::new(),
        document: None,
        europepmc,
        unpaywall,
    };
    for mut copy in candidates(&search.europepmc, &search.unpaywall)
        .into_iter()
        .take(reader.max_copies_tried)
    {
        match copy_text(fetcher, &reader.pdf, &copy, &identity).await {
            Ok(got) => {
                copy.retrieved = Some(got.date);
                copy.fetched_from = Some(got.fetched_from);
                search.tried.push((copy.clone(), Ok(got.text.len())));
                search.document = Some(to_document(pmid, pmcid.clone(), &got.text, copy));
                break;
            }
            Err(e) => search.tried.push((copy, Err(e))),
        }
    }
    search
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_read_off_the_url() {
        assert_eq!(
            host_of("https://journals.plos.org/plosone/article/file?id=1"),
            "journals.plos.org"
        );
        assert_eq!(host_of("http://user@Example.ORG:8080/x"), "example.org");
        assert_eq!(host_of("not a url"), "not a url");
    }

    #[test]
    fn a_preprint_is_read_last() {
        let mk = |v| FreeCopyCitation {
            url: format!("https://x/{v:?}"),
            host: "x".into(),
            host_type: None,
            version: v,
            license: None,
            found_by: CopyIndex::Unpaywall,
            format: CopyFormat::Pdf,
            retrieved: None,
            fetched_from: None,
        };
        let mut v = [
            mk(CopyVersion::Preprint),
            mk(CopyVersion::NotStated),
            mk(CopyVersion::Published),
            mk(CopyVersion::AcceptedManuscript),
        ];
        v.sort_by_key(|c| c.version.rank());
        assert_eq!(v[0].version, CopyVersion::Published);
        assert_eq!(v[3].version, CopyVersion::Preprint);
    }

    #[test]
    fn a_short_chemical_name_is_not_matched() {
        let c = ChemicalNames::new("MESH:D1", ["Li".to_string(), "Nabumetone".to_string()]);
        assert_eq!(c.names(), ["nabumetone"]);
    }
}
