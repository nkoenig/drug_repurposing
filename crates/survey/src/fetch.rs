//! Fetching one paper: its text, tables, figure images and supplementary
//! tables, from PMC's open-access store.
//!
//! Fetching asks no model and costs nothing. A paper with no PMCID, or one
//! the store does not hold, keeps its abstract as its only piece and says
//! which of the two it was. [`fetch_text`] then looks for its text in two
//! more places (`D-092`): PubTator's export, and a free copy elsewhere.

use crate::{Content, Package, PaperPage, PaperRow, Piece, PieceKind, TextFrom};
use dr_sources::article::{self, Article};
use dr_sources::bioc::{self, BiocDocument, Section};
use dr_sources::cache::CacheKey;
use dr_sources::figures::ImageMediaType;
use dr_sources::free_copy::{self, FreeCopyRoute, FreeCopyVerdict};
use dr_sources::http::Fetcher;
use dr_sources::pmc_oa::{self, FileKind, PackageFile};
use dr_sources::pubtator;
use dr_sources::sheets::{self, Sheet};

/// Rows of a table kept on the page. The example paper's compound screen is
/// 1,118 rows; its proteomics sheets run to tens of thousands.
pub const KEPT_ROWS: usize = 2000;

/// Characters of results text kept in one piece.
pub const MAX_TEXT_CHARS: usize = 60_000;

pub const ABSTRACT_LABEL: &str = "Abstract";
pub const RESULTS_LABEL: &str = "Results text";
/// Figure and table legends from a copy that carries no images.
pub const LEGENDS_LABEL: &str = "Figure and table legends";

fn text_piece(label: &str, caption: String, text: String) -> Piece {
    Piece {
        kind: PieceKind::Text,
        label: label.to_string(),
        caption,
        content: Content::Text { text },
        reading: None,
    }
}

fn grid(
    kind: PieceKind,
    label: String,
    caption: String,
    columns: Vec<String>,
    mut rows: Vec<Vec<String>>,
) -> Piece {
    let total_rows = rows.len();
    rows.truncate(KEPT_ROWS);
    let width = rows
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0)
        .max(columns.len());
    let mut columns = columns;
    columns.resize(width, String::new());
    for r in &mut rows {
        r.resize(width, String::new());
    }
    Piece {
        kind,
        label,
        caption,
        content: Content::Grid {
            columns,
            rows,
            total_rows,
        },
        reading: None,
    }
}

/// Rows looked at to find a sheet's header row.
const HEADER_SEARCH: usize = 50;

/// Which row names the columns: the first that fills at least half the
/// width of the widest row near the top. A sheet often opens with a title or
/// notes in one or two cells, and the header is the first full row after.
fn header_row(rows: &[Vec<String>]) -> usize {
    let filled = |r: &Vec<String>| r.iter().filter(|c| !c.is_empty()).count();
    let widest = rows
        .iter()
        .take(HEADER_SEARCH)
        .map(filled)
        .max()
        .unwrap_or(0);
    rows.iter()
        .take(HEADER_SEARCH)
        .position(|r| filled(r) * 2 >= widest.max(1))
        .unwrap_or(0)
}

/// A sheet as a piece. What stands above the header row goes in the caption.
fn sheet_piece(file_label: &str, sheet: Sheet, many: bool) -> Option<Piece> {
    let at = header_row(&sheet.rows);
    let mut rows = sheet.rows.into_iter();
    let above: Vec<String> = rows
        .by_ref()
        .take(at)
        .map(|r| {
            r.into_iter()
                .filter(|c| !c.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let columns = rows.next()?;
    let rows: Vec<Vec<String>> = rows.collect();
    if rows.is_empty() {
        return None;
    }
    let label = if many {
        format!("{file_label}: {}", sheet.name)
    } else {
        file_label.to_string()
    };
    let caption = if above.is_empty() {
        "The first row is taken as the column names.".to_string()
    } else {
        format!(
            "Row {} is taken as the column names. Above it: {}",
            at + 1,
            above.join(" / ")
        )
    };
    Some(grid(PieceKind::Sheet, label, caption, columns, rows))
}

/// The package file an XML reference names: the name itself, or the name
/// with an extension the XML left off.
fn named<'a>(
    files: &'a [PackageFile],
    href: &str,
    kind: Option<FileKind>,
) -> Option<&'a PackageFile> {
    let fits = |f: &&PackageFile| kind.is_none_or(|k| FileKind::of(&f.name) == k);
    files
        .iter()
        .filter(fits)
        .find(|f| f.name == href)
        .or_else(|| {
            files.iter().filter(fits).find(|f| {
                f.name
                    .strip_prefix(href)
                    .is_some_and(|rest| rest.starts_with('.'))
            })
        })
}

struct Held<'a> {
    fetcher: &'a Fetcher,
    pmcid: &'a str,
    version: u32,
    files: &'a [PackageFile],
}

impl Held<'_> {
    async fn image(&self, label: &str, legend: &str, href: Option<&str>) -> Result<Piece, String> {
        let href = href.ok_or("the article names no image file for it")?;
        let file = named(self.files, href, Some(FileKind::Image))
            .ok_or_else(|| format!("its image {href:?} is not in the store"))?;
        let stored = pmc_oa::file(self.fetcher, self.pmcid, self.version, file)
            .await
            .map_err(|e| e.to_string())?;
        let mime = ImageMediaType::sniff(&stored.bytes)
            .ok_or("its file is not an image this program recognises")?
            .mime();
        Ok(Piece {
            kind: PieceKind::Figure,
            label: label.to_string(),
            caption: legend.to_string(),
            content: Content::Image {
                url: stored.url,
                mime: mime.to_string(),
                sha256: stored.sha256,
            },
            reading: None,
        })
    }

    async fn supplementary(&self, label: &str, href: &str) -> Result<Vec<Piece>, String> {
        let file = named(self.files, href, None)
            .ok_or_else(|| "the file is not in the store".to_string())?;
        let kind = FileKind::of(&file.name);
        if !matches!(kind, FileKind::Workbook | FileKind::Delimited) {
            return Err(format!("a {} is not read as a table", kind.label()));
        }
        let stored = pmc_oa::file(self.fetcher, self.pmcid, self.version, file)
            .await
            .map_err(|e| e.to_string())?;
        let sheets = match kind {
            FileKind::Workbook => sheets::read_workbook(&stored.bytes),
            _ => sheets::read_delimited(&stored.bytes, &file.name).map(|s| vec![s]),
        }
        .map_err(|e| e.to_string())?;
        let many = sheets.len() > 1;
        let pieces: Vec<Piece> = sheets
            .into_iter()
            .filter_map(|s| sheet_piece(label, s, many))
            .collect();
        if pieces.is_empty() {
            return Err("no sheet holds a header row and a data row".into());
        }
        Ok(pieces)
    }
}

async fn article_pieces(
    held: &Held<'_>,
    article: Article,
    pieces: &mut Vec<Piece>,
    not_read: &mut Vec<(String, String)>,
) {
    if pieces.is_empty() && !article.abstract_text.is_empty() {
        pieces.push(text_piece(
            ABSTRACT_LABEL,
            String::new(),
            article.abstract_text.clone(),
        ));
    }
    let results = article.results_text();
    if !results.is_empty() {
        let total = results.chars().count();
        let (text, caption) = if total > MAX_TEXT_CHARS {
            (
                results.chars().take(MAX_TEXT_CHARS).collect(),
                format!("The first {MAX_TEXT_CHARS} of {total} characters."),
            )
        } else {
            (results, String::new())
        };
        pieces.push(text_piece(RESULTS_LABEL, caption, text));
    }
    for (i, t) in article.tables.into_iter().enumerate() {
        let label = if t.label.is_empty() {
            format!("Table (unlabelled, {})", i + 1)
        } else {
            t.label
        };
        let caption = [t.caption.as_str(), t.footnotes.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !t.rows.is_empty() {
            pieces.push(grid(PieceKind::Table, label, caption, t.columns, t.rows));
            continue;
        }
        // Supplied as a picture: there are no cells, so it is read as a figure.
        let label = format!("{label} (an image of a table)");
        match held.image(&label, &caption, t.image.as_deref()).await {
            Ok(p) => pieces.push(p),
            Err(why) => not_read.push((label, why)),
        }
    }
    for (i, f) in article.figures.into_iter().enumerate() {
        let label = if f.label.is_empty() {
            format!("Figure (unlabelled, {})", i + 1)
        } else {
            f.label
        };
        match held.image(&label, &f.legend, f.image.as_deref()).await {
            Ok(p) => pieces.push(p),
            Err(why) => not_read.push((label, why)),
        }
    }
    for s in article.supplementary {
        let label = if s.label.is_empty() {
            s.file.clone()
        } else {
            s.label
        };
        match held.supplementary(&label, &s.file).await {
            Ok(mut found) => pieces.append(&mut found),
            Err(why) => not_read.push((format!("{label} ({})", s.file), why)),
        }
    }
}

/// Fetch everything readable for `row`. Never fails as a whole: what could
/// not be fetched is recorded on the page.
pub async fn fetch_page(fetcher: &Fetcher, row: &PaperRow) -> PaperPage {
    let mut pieces = Vec::new();
    let mut files_not_read = Vec::new();
    if let Some(a) = row.abstract_text.as_ref().filter(|a| !a.trim().is_empty()) {
        pieces.push(text_piece(ABSTRACT_LABEL, String::new(), a.clone()));
    }
    let package = match &row.pmcid {
        None => Package::NoPmcid,
        Some(pmcid) => match held(fetcher, pmcid, &mut pieces, &mut files_not_read).await {
            Ok(p) => p,
            Err(why) => Package::Failed { why },
        },
    };
    PaperPage {
        key: row.key.clone(),
        pmid: row.pmid,
        pmcid: row.pmcid.clone(),
        title: row.title.clone(),
        fetched_on: CacheKey::today(pmc_oa::source(), "").date,
        text_from: Some(if matches!(package, Package::Held { .. }) {
            TextFrom::PmcOpenAccess
        } else {
            TextFrom::AbstractOnly
        }),
        package,
        pieces,
        files_not_read,
    }
}

/// What looking for a paper's text beyond PMC's open-access store came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Elsewhere {
    /// PubTator's export could not be fetched or parsed, so whether it holds
    /// the text is unknown.
    pub pubtator_unavailable: bool,
    /// What the free-copy search found, when one was made.
    pub free_copy: Option<FreeCopyVerdict>,
}

fn has_results(pieces: &[Piece]) -> bool {
    pieces
        .iter()
        .any(|p| p.kind == PieceKind::Text && p.label == RESULTS_LABEL)
}

fn cut(text: String) -> (String, String) {
    let total = text.chars().count();
    if total > MAX_TEXT_CHARS {
        (
            text.chars().take(MAX_TEXT_CHARS).collect(),
            format!("The first {MAX_TEXT_CHARS} of {total} characters."),
        )
    } else {
        (text, String::new())
    }
}

/// The text pieces of a document that has no images: its abstract, the text
/// of the sections that report its own results, and its legends.
pub fn document_pieces(doc: &BiocDocument, pieces: &mut Vec<Piece>) {
    let joined = |wanted: &[Section]| {
        doc.passages
            .iter()
            .filter(|p| wanted.contains(&p.section))
            .map(|p| p.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    if pieces.is_empty() {
        let text = joined(&[Section::Abstract]);
        if !text.is_empty() {
            pieces.push(text_piece(ABSTRACT_LABEL, String::new(), text));
        }
    }
    let results = joined(&[Section::Results, Section::Supplementary]);
    if !results.is_empty() {
        let (text, caption) = cut(results);
        pieces.push(text_piece(RESULTS_LABEL, caption, text));
    }
    let legends = joined(&[Section::FigureCaption, Section::TableCaption]);
    if !legends.is_empty() {
        let (text, caption) = cut(legends);
        pieces.push(text_piece(LEGENDS_LABEL, caption, text));
    }
}

async fn pubtator_document(
    fetcher: &Fetcher,
    pmid: dr_core::Pmid,
) -> Result<Option<BiocDocument>, ()> {
    let url = pubtator::urls::export_biocjson(&[pmid], true);
    let key = CacheKey::today(dr_core::provenance::DbSource::PubTator, &url);
    let body = fetcher.get(&key).await.map_err(|_| ())?.body;
    let docs = bioc::parse_biocjson(&body).map_err(|_| ())?;
    Ok(docs.into_iter().find(|d| d.pmid == pmid))
}

/// [`fetch_page`], and where PMC's open-access store gave no results text,
/// the text from PubTator's export or, with `free_copies` on, from a free
/// copy found elsewhere. Such a page has text and legends and no images.
pub async fn fetch_text(
    fetcher: &Fetcher,
    row: &PaperRow,
    free_copies: &FreeCopyRoute,
) -> (PaperPage, Elsewhere) {
    let mut page = fetch_page(fetcher, row).await;
    let mut elsewhere = Elsewhere::default();
    let Some(pmid) = row.pmid.and_then(|p| dr_core::Pmid::new(p).ok()) else {
        return (page, elsewhere);
    };
    if has_results(&page.pieces) {
        return (page, elsewhere);
    }
    match pubtator_document(fetcher, pmid).await {
        Err(()) => {
            elsewhere.pubtator_unavailable = true;
            return (page, elsewhere);
        }
        Ok(Some(doc)) if doc.has_body_text() => {
            document_pieces(&doc, &mut page.pieces);
            if has_results(&page.pieces) || page.pieces.iter().any(|p| p.label == LEGENDS_LABEL) {
                page.text_from = Some(TextFrom::PubTator);
                return (page, elsewhere);
            }
        }
        Ok(found) => {
            // Title and abstract only: the abstract is still worth having
            // when the index returned none.
            if let Some(doc) = found {
                document_pieces(&doc, &mut page.pieces);
            }
        }
    }
    if let Some(reader) = free_copies.reader() {
        let search = free_copy::read(fetcher, reader, pmid, row.doi.as_deref()).await;
        elsewhere.free_copy = Some(search.verdict());
        if let Some(doc) = search.document {
            document_pieces(&doc, &mut page.pieces);
            if let Some(copy) = doc.origin.free_copy() {
                page.text_from = Some(TextFrom::FreeCopy(copy.clone()));
            }
        }
    }
    (page, elsewhere)
}

async fn held(
    fetcher: &Fetcher,
    pmcid: &str,
    pieces: &mut Vec<Piece>,
    not_read: &mut Vec<(String, String)>,
) -> Result<Package, String> {
    let (version, files) = match pmc_oa::package(fetcher, pmcid)
        .await
        .map_err(|e| e.to_string())?
    {
        pmc_oa::Package::NotInTheStore => return Ok(Package::NotInTheStore),
        pmc_oa::Package::Held { version, files } => (version, files),
    };
    let meta = pmc_oa::metadata(fetcher, pmcid, version)
        .await
        .map_err(|e| e.to_string())?;
    let xml = pmc_oa::article_xml(fetcher, pmcid, version)
        .await
        .map_err(|e| e.to_string())?;
    let article = article::parse(&xml).map_err(|e| e.to_string())?;
    let held = Held {
        fetcher,
        pmcid,
        version,
        files: &files,
    };
    article_pieces(&held, article, pieces, not_read).await;
    Ok(Package::Held {
        version,
        license: meta.license_code,
        retracted: meta.is_retracted,
        manuscript: meta.is_manuscript,
    })
}
