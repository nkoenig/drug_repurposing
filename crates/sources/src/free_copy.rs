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
//! Three things keep a free copy from passing for PubTator's text:
//!
//! - **The document names the copy** ([`TextOrigin::FreeCopy`]): URL, host,
//!   version and licence, so a preprint is never read as the published paper.
//! - **Mentions are name matches, not tagger annotations.** [`ground`] adds
//!   [`MentionSource::NameMatch`] annotations, which resolve as
//!   [`Grounding::NameMatchOnly`], never as either tagger tier.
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
use crate::http::Fetcher;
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

/// Mark every whole-word occurrence of the gene's and the compound's names in
/// a free copy, as [`MentionSource::NameMatch`] annotations.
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
    let gene_names: Vec<&String> = gene
        .names()
        .iter()
        .filter(|n| n.chars().count() >= 3)
        .collect();
    for p in &mut doc.passages {
        let lower = p.text.to_ascii_lowercase();
        let mut found: Vec<BiocAnnotation> = Vec::new();
        let mut add = |kind: AnnotationKind, identifier: Option<String>, names: &[&String]| {
            let mut names: Vec<&&String> = names.iter().collect();
            names.sort_by_key(|n| std::cmp::Reverse(n.len()));
            for name in names {
                for pos in whole_word_occurrences(&lower, name) {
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
        let chem: Vec<&String> = chemical.names().iter().collect();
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
    /// The download failed: a refused host, a 403, a body over the limit.
    Download { reason: String },
    /// The download arrived and could not be converted.
    Pdf(PdfError),
    /// The text was extracted and could not be cached.
    Cache { reason: String },
}

impl std::fmt::Display for CopyFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Download { reason } => write!(f, "download failed: {reason}"),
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
        }
    }
}

impl FreeCopySearch {
    pub fn verdict(&self) -> FreeCopyVerdict {
        if self.document.is_some() {
            return FreeCopyVerdict::Read;
        }
        if !self.tried.is_empty() {
            return FreeCopyVerdict::CopyUnreadable;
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
            UnpaywallLookup::NoRecord { .. } | UnpaywallLookup::NoPdfCopy { .. } => {
                FreeCopyVerdict::NoOpenCopy
            }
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
pub async fn europepmc_lookup(fetcher: &Fetcher, pmid: Pmid) -> EuropePmcLookup {
    let url = europepmc::urls::core_record(pmid.get());
    let key = CacheKey::today(DbSource::Other("europepmc".into()), &url);
    match fetcher.get(&key).await {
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

/// The text of one copy, from the cache or by downloading and converting it.
async fn copy_text(
    fetcher: &Fetcher,
    pdf: &PdfToText,
    copy: &FreeCopyCitation,
) -> Result<(String, NaiveDate), CopyFailure> {
    let url = copy.url.as_str();
    if copy.format == CopyFormat::JatsXml {
        let key = CacheKey::today(DbSource::Other("europepmc".into()), url);
        let body = fetcher
            .get_accepting(&key, "application/xml")
            .await
            .map_err(|e| CopyFailure::Download {
                reason: e.to_string(),
            })?
            .body;
        if !body.contains("<article") {
            return Err(CopyFailure::Download {
                reason: "the full-text response is not a JATS article".into(),
            });
        }
        return Ok((body, key.date));
    }
    let key = CacheKey::today(text_source(), url);
    if let Ok(Some(hit)) = fetcher.cached(&key) {
        return Ok((hit.body, key.date));
    }
    let bytes = fetcher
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
    fetcher.store(&key, &text).map_err(|e| CopyFailure::Cache {
        reason: e.to_string(),
    })?;
    Ok((text, key.date))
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
    let (doi, pmcid) = match &europepmc {
        EuropePmcLookup::Record(r) => (r.doi.clone(), r.pmcid.clone()),
        _ => (None, None),
    };
    let doi = doi.or_else(|| {
        doi_hint
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_string)
    });
    let unpaywall = unpaywall::lookup(fetcher, &reader.unpaywall, doi.as_deref()).await;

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
        match copy_text(fetcher, &reader.pdf, &copy).await {
            Ok((text, date)) => {
                copy.retrieved = Some(date);
                search.tried.push((copy.clone(), Ok(text.len())));
                search.document = Some(to_document(pmid, pmcid.clone(), &text, copy));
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

    // The reading route end to end, offline. Every index response is a
    // captured one seeded into the cache under the key the route asks for;
    // where a test needs a copy this machine can download, the captured
    // Unpaywall record's PDF link is pointed at a local server, and the PDF
    // is converted by `tests/fixtures/bin/fake-pdftotext`.
    use crate::test_support::{Seeded, fixture, serve};
    use crate::unpaywall::UnpaywallEmail;

    const PLOS_DOI: &str = "10.1371/journal.pone.0026169";
    const PLOS_PDF: &str = "https://journals.plos.org/plosone/article/file?id=10.1371/journal.pone.0026169&type=printable";

    fn pmid(n: u32) -> Pmid {
        Pmid::new(n).unwrap()
    }

    fn europepmc_key(url: String) -> CacheKey {
        CacheKey::today(DbSource::Other("europepmc".into()), url)
    }

    fn reader(max_copies_tried: usize) -> FreeCopyReader {
        FreeCopyReader {
            unpaywall: UnpaywallAccess::Configured(UnpaywallEmail::parse("a@b.example").unwrap()),
            pdf: PdfToText {
                binary: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/bin/fake-pdftotext"),
                ..PdfToText::default()
            },
            max_copies_tried,
        }
    }

    /// The captured Europe PMC record with `inEPMC` set to N, so the first
    /// copy is the PDF Unpaywall lists rather than Europe PMC's own XML.
    fn record_without_xml() -> String {
        fixture("europepmc_core_22028826.json").replace(r#""inEPMC":"Y""#, r#""inEPMC":"N""#)
    }

    /// A cache holding both index answers, with Unpaywall's PDF link at `pdf`.
    fn seeded(name: &str, pdf: &str) -> Seeded {
        let s = Seeded::new(name);
        s.put(
            &europepmc_key(europepmc::urls::core_record(22028826)),
            &record_without_xml(),
        );
        s.put(
            &unpaywall::cache_key(PLOS_DOI),
            &fixture("unpaywall_journal.pone.0026169.json").replace(PLOS_PDF, pdf),
        );
        s
    }

    #[test]
    fn every_version_and_state_names_itself() {
        assert_eq!(
            CopyVersion::from_unpaywall(Some(" submittedVersion ")),
            CopyVersion::Preprint
        );
        assert_eq!(
            CopyVersion::from_unpaywall(Some("acceptedVersion")),
            CopyVersion::AcceptedManuscript
        );
        assert_eq!(CopyVersion::from_unpaywall(None), CopyVersion::NotStated);
        assert_eq!(CopyVersion::Preprint.label(), "preprint");
        assert_eq!(CopyVersion::NotStated.label(), "version not stated");
        assert_eq!(
            CopyVersion::AcceptedManuscript.label(),
            "accepted manuscript"
        );

        use FreeCopyVerdict as V;
        let labels = [
            (V::Read, "text extracted"),
            (V::CopyUnreadable, "copy listed, no text extracted"),
            (V::OpenCopyNotReadable, "open only as a web page"),
            (V::NoOpenCopy, "no open copy listed"),
            (V::NoDoi, "no DOI, Unpaywall not asked"),
            (V::UnpaywallNotConfigured, "Unpaywall not configured"),
            (V::IndexUnavailable, "an index was unreachable"),
        ];
        for (v, label) in labels {
            assert_eq!(v.label(), label);
        }

        assert_eq!(
            CopyFailure::Download {
                reason: "403".into()
            }
            .to_string(),
            "download failed: 403"
        );
        assert_eq!(
            CopyFailure::Pdf(PdfError::NotAPdf).to_string(),
            PdfError::NotAPdf.to_string()
        );
        assert_eq!(
            CopyFailure::Cache {
                reason: "disk".into()
            }
            .to_string(),
            "cache: disk"
        );
    }

    #[test]
    fn the_route_is_off_unless_turned_on() {
        let off = FreeCopyRoute::default();
        assert!(!off.is_on());
        assert!(off.reader().is_none());
        let on = FreeCopyRoute::On(FreeCopyReader::from_env());
        assert!(on.is_on());
        let r = on.reader().unwrap();
        assert_eq!(r.max_copies_tried, 3);
        assert_eq!(r.pdf.binary, PdfToText::default().binary);
    }

    #[test]
    fn only_a_chemical_entity_names_a_compound_and_a_mesh_prefix_is_not_doubled() {
        let hits =
            crate::pubtator::parse_entities(&fixture("pubtator_autocomplete_nabumetone.json"))
                .unwrap();
        let mut hit = hits[0].clone();
        hit.db_id = format!("MESH:{}", hit.db_id.trim_start_matches("MESH:"));
        let names = ChemicalNames::from_entity("nabumetone", &hit).unwrap();
        assert_eq!(names.mesh(), "MESH:D000077430");
        hit.biotype = "gene".into();
        assert_eq!(ChemicalNames::from_entity("nabumetone", &hit), None);
    }

    #[test]
    fn the_longer_of_two_overlapping_names_is_the_one_marked() {
        let rec = unpaywall::parse_record(&fixture("unpaywall_journal.pone.0026169.json")).unwrap();
        let loc = rec.pdf_locations().next().unwrap().clone();
        let copy = FreeCopyCitation {
            url: PLOS_PDF.into(),
            host: host_of(PLOS_PDF),
            host_type: loc.host_type,
            version: loc.version,
            license: loc.license,
            found_by: CopyIndex::Unpaywall,
            format: CopyFormat::Pdf,
            retrieved: None,
        };
        let mut doc = to_document(
            pmid(22028826),
            None,
            &fixture("pdftotext_22028826.txt"),
            copy,
        );
        let vocab = GeneVocabulary::new(None, ["utrophin".into(), "utrophin a".into()]);
        ground(
            &mut doc,
            &vocab,
            &ChemicalNames::new("MESH:D000077430", ["nabumetone".into()]),
        );
        let genes: Vec<&BiocAnnotation> = doc
            .passages
            .iter()
            .flat_map(|p| &p.annotations)
            .filter(|a| a.kind == AnnotationKind::Gene)
            .collect();
        assert!(genes.iter().any(|a| a.text == "utrophin A"));
        for p in &doc.passages {
            for (i, a) in p.annotations.iter().enumerate() {
                for b in &p.annotations[i + 1..] {
                    assert!(
                        a.end_in_passage() <= b.offset_in_passage,
                        "overlapping marks {a:?} {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn an_author_manuscript_is_not_the_published_version() {
        let body =
            fixture("europepmc_core_22028826.json").replace(r#""authMan":"N""#, r#""authMan":"Y""#);
        assert_ne!(body, fixture("europepmc_core_22028826.json"), "edited");
        let r = europepmc::parse_core_record(&body, 22028826)
            .unwrap()
            .unwrap();
        let c = candidates(
            &EuropePmcLookup::Record(Box::new(r)),
            &UnpaywallLookup::NotConfigured,
        );
        assert_eq!(c[0].format, CopyFormat::JatsXml);
        assert_eq!(c[0].version, CopyVersion::AcceptedManuscript);
        assert!(c.iter().all(|x| x.version != CopyVersion::Published));
    }

    #[test]
    fn a_located_record_with_nothing_tried_is_unreadable_not_absent() {
        let s = FreeCopySearch {
            pmid: pmid(22028826),
            doi: Some(PLOS_DOI.into()),
            europepmc: EuropePmcLookup::NoRecord,
            unpaywall: UnpaywallLookup::Located {
                record: unpaywall::parse_record(&fixture("unpaywall_journal.pone.0026169.json"))
                    .unwrap(),
            },
            tried: Vec::new(),
            document: None,
        };
        assert_eq!(s.verdict(), FreeCopyVerdict::CopyUnreadable);
        let s = FreeCopySearch {
            unpaywall: UnpaywallLookup::Unavailable {
                doi: PLOS_DOI.into(),
                reason: "503".into(),
            },
            ..s
        };
        assert_eq!(s.verdict(), FreeCopyVerdict::IndexUnavailable);
    }

    #[tokio::test]
    async fn europe_pmc_states_no_record_a_bad_body_and_a_failed_read_apart() {
        let s = Seeded::new("epmc-lookup");
        // The captured record for another PMID: Europe PMC answered, and the
        // answer is not this paper.
        s.put(
            &europepmc_key(europepmc::urls::core_record(36058289)),
            &fixture("europepmc_core_22028826.json"),
        );
        assert_eq!(
            europepmc_lookup(&s.fetcher, pmid(36058289)).await,
            EuropePmcLookup::NoRecord
        );

        s.put(
            &europepmc_key(europepmc::urls::core_record(1)),
            "<html>maintenance</html>",
        );
        assert!(matches!(
            europepmc_lookup(&s.fetcher, pmid(1)).await,
            EuropePmcLookup::Unavailable { .. }
        ));

        // A cache entry that cannot be read is a failed read, not no record.
        std::fs::create_dir_all(
            s.cache
                .path_for(&europepmc_key(europepmc::urls::core_record(2))),
        )
        .unwrap();
        match europepmc_lookup(&s.fetcher, pmid(2)).await {
            EuropePmcLookup::Unavailable { reason } => {
                assert!(reason.contains("cache io"), "{reason}")
            }
            other => panic!("expected Unavailable, got {other:?}"),
        }
        assert_eq!(s.fetcher.traffic().live_fetches, 0);
    }

    #[tokio::test]
    async fn a_full_text_response_that_is_not_an_article_is_not_read() {
        let s = Seeded::new("jats-not-article");
        s.put(
            &europepmc_key(europepmc::urls::core_record(22028826)),
            &fixture("europepmc_core_22028826.json"),
        );
        s.put(
            &europepmc_key(europepmc::urls::full_text_xml("PMC3197614")),
            "<responseWrapper><error>not found</error></responseWrapper>",
        );
        let got = read(&s.fetcher, &reader(1), pmid(22028826), None).await;
        assert_eq!(got.verdict(), FreeCopyVerdict::CopyUnreadable);
        assert_eq!(got.tried.len(), 1);
        assert_eq!(got.tried[0].0.format, CopyFormat::JatsXml);
        assert!(
            matches!(&got.tried[0].1, Err(CopyFailure::Download { reason })
                if reason.contains("not a JATS article")),
            "{:?}",
            got.tried[0].1
        );

        // And one that cannot be fetched at all is a download failure.
        let s = Seeded::new("jats-unreadable");
        s.put(
            &europepmc_key(europepmc::urls::core_record(22028826)),
            &fixture("europepmc_core_22028826.json"),
        );
        std::fs::create_dir_all(
            s.cache
                .path_for(&europepmc_key(europepmc::urls::full_text_xml("PMC3197614"))),
        )
        .unwrap();
        let got = read(&s.fetcher, &reader(1), pmid(22028826), None).await;
        assert!(matches!(&got.tried[0].1, Err(CopyFailure::Download { .. })));
    }

    #[tokio::test]
    async fn a_pdf_copy_is_downloaded_converted_and_its_text_cached() {
        let (root, seen) = serve(vec![(
            "200 OK",
            "Content-Type: application/pdf\r\n",
            "%PDF-1.4\n%fixture\n".into(),
        )])
        .await;
        let url = format!("{root}/plosone/article/file");
        let s = seeded("pdf-download", &url);
        let got = read(&s.fetcher, &reader(1), pmid(22028826), None).await;
        assert_eq!(got.verdict(), FreeCopyVerdict::Read, "{:?}", got.tried);
        assert_eq!(got.tried[0].0.url, url);
        assert_eq!(got.tried[0].1, Ok("Results\n".len()));
        let doc = got.document.unwrap();
        assert_eq!(
            doc.origin.free_copy().unwrap().found_by,
            CopyIndex::Unpaywall
        );
        assert!(
            seen.requests()[0]
                .to_ascii_lowercase()
                .contains("accept: application/pdf")
        );

        // The text is what is cached, under the PDF's URL; a second read
        // downloads nothing.
        let text = s
            .cache
            .get(&CacheKey::today(text_source(), &url))
            .unwrap()
            .unwrap();
        assert_eq!(text.body, "Results\n");
        let again = read(&s.fetcher, &reader(1), pmid(22028826), None).await;
        assert_eq!(again.verdict(), FreeCopyVerdict::Read);
        assert_eq!(seen.hits(), 1);
    }

    #[tokio::test]
    async fn a_refused_download_and_a_paywall_page_are_each_their_own_failure() {
        let (root, _) = serve(vec![("403 Forbidden", "", "<html>403</html>".into())]).await;
        let s = seeded("pdf-403", &format!("{root}/pdf"));
        let got = read(&s.fetcher, &reader(1), pmid(22028826), None).await;
        assert_eq!(got.verdict(), FreeCopyVerdict::CopyUnreadable);
        assert!(
            matches!(&got.tried[0].1, Err(CopyFailure::Download { reason }) if reason.contains("403")),
            "{:?}",
            got.tried[0].1
        );

        let (root, _) = serve(vec![(
            "200 OK",
            "Content-Type: text/html\r\n",
            fixture("unpaywall_404.html"),
        )])
        .await;
        let s = seeded("pdf-html", &format!("{root}/pdf"));
        let got = read(&s.fetcher, &reader(1), pmid(22028826), None).await;
        assert_eq!(got.tried[0].1, Err(CopyFailure::Pdf(PdfError::NotAPdf)));
        assert!(
            s.cache
                .get(&CacheKey::today(text_source(), format!("{root}/pdf")))
                .unwrap()
                .is_none(),
            "nothing is cached for a copy that yielded no text"
        );
    }

    #[tokio::test]
    async fn text_that_cannot_be_cached_is_a_cache_failure_not_a_reading() {
        let (root, _) = serve(vec![("200 OK", "", "%PDF-1.4\n".into())]).await;
        let url = format!("{root}/pdf");
        let s = seeded("pdf-cache-blocked", &url);
        // A file where the text's cache directory would go.
        let dir = s.cache.path_for(&CacheKey::today(text_source(), &url));
        let date_dir = dir.parent().unwrap();
        std::fs::create_dir_all(date_dir.parent().unwrap()).unwrap();
        std::fs::write(date_dir, "not a directory").unwrap();
        let got = read(&s.fetcher, &reader(1), pmid(22028826), None).await;
        assert!(
            matches!(&got.tried[0].1, Err(CopyFailure::Cache { .. })),
            "{:?}",
            got.tried[0].1
        );
        assert_eq!(got.verdict(), FreeCopyVerdict::CopyUnreadable);
    }

    #[tokio::test]
    async fn with_no_europe_pmc_record_the_callers_doi_is_used() {
        let (root, _) = serve(vec![("200 OK", "", "%PDF-1.4\n".into())]).await;
        let s = Seeded::new("doi-hint");
        s.put(
            &europepmc_key(europepmc::urls::core_record(22028826)),
            &fixture("europepmc_core_36058289.json"),
        );
        s.put(
            &unpaywall::cache_key(PLOS_DOI),
            &fixture("unpaywall_journal.pone.0026169.json")
                .replace(PLOS_PDF, &format!("{root}/pdf")),
        );
        let got = read(
            &s.fetcher,
            &reader(1),
            pmid(22028826),
            Some(" https://doi.org/10.1371/journal.pone.0026169 "),
        )
        .await;
        assert_eq!(got.europepmc, EuropePmcLookup::NoRecord);
        assert_eq!(
            got.doi.as_deref(),
            Some("https://doi.org/10.1371/journal.pone.0026169")
        );
        assert_eq!(got.verdict(), FreeCopyVerdict::Read);
        assert_eq!(got.document.unwrap().pmcid, None);

        // A blank hint is no DOI.
        let got = read(&s.fetcher, &reader(1), pmid(22028826), Some("  ")).await;
        assert_eq!(got.doi, None);
        assert_eq!(got.verdict(), FreeCopyVerdict::NoDoi);
    }
}
