//! `dr literature`: a literature survey for one gene (`D-083`).
//!
//! Search lists papers, fetch brings a paper's text, tables, figure images
//! and supplementary tables, and read has a signed-in model read them. A
//! survey is for a person; it reaches no run.

use crate::{Format, csv_escape};
use anyhow::{Context, Result, anyhow, bail};
use clap::Subcommand;
use dr_sources::http::Fetcher;
use dr_sources::reader::ReaderModel;
use dr_survey::store::SurveyStore;
use dr_survey::{Content, PaperPage, PaperRow, Scope, Survey, Topic, fetch, read, search};
use std::io::Write;
use std::path::PathBuf;

#[derive(Subcommand, Debug)]
pub enum LiteratureCmd {
    /// List the papers six publication indexes return for a gene's names
    /// (Europe PMC, PubMed, PMC, PubTator, Crossref, DOAJ), and save the
    /// list as a survey. Asks no model.
    Search {
        /// The gene's approved symbol. Its earlier symbols, aliases and
        /// approved name are looked up at HGNC and searched for too.
        gene: String,
        /// A disease name to search for beside the gene's names.
        #[arg(long)]
        disease: Option<String>,
        /// Another name to search for. Repeatable.
        #[arg(long = "name")]
        names: Vec<String>,
        /// Search only the names typed here, without asking HGNC.
        #[arg(long)]
        no_hgnc: bool,
        /// Match anywhere an index looks, body text included, and not
        /// only the title and abstract.
        #[arg(long)]
        anywhere: bool,
        /// The most papers to list from each index and in all, taking the
        /// indexes' own orders in turn.
        #[arg(long, default_value_t = 1000)]
        limit: usize,
    },
    /// The saved surveys, or one survey's papers.
    List { survey: Option<String> },
    /// Fetch papers' text, tables, figure images and supplementary tables
    /// from PMC's open-access store. Asks no model.
    Fetch {
        survey: String,
        /// A paper: `PMID:33888873`, a bare PMID or a PMCID. Repeatable.
        #[arg(long = "paper")]
        papers: Vec<String>,
        /// Instead of naming papers: the first N listed that are in PMC and
        /// not yet fetched.
        #[arg(long)]
        top: Option<usize>,
    },
    /// Have a signed-in model read a fetched paper, piece by piece.
    ///
    /// Without `--send` it prints what the model would be shown for each
    /// piece and sends nothing. With `--send` it needs
    /// `--reader claude-code:<model>`; a figure's image is sent with its
    /// legend.
    Read {
        survey: String,
        #[arg(long)]
        paper: String,
        /// One piece by its number in `show`; every readable piece without it.
        #[arg(long)]
        piece: Option<usize>,
        #[arg(long)]
        send: bool,
    },
    /// One paper's page: what was fetched and what was read in it.
    Show { survey: String, paper: String },
    /// Every compound the read papers' findings name, with the papers.
    Compounds { survey: String },
    /// Score `--reader`'s readings in a survey against the hand-read gold
    /// set (`D-084`). A measurement to read: it does not decide what a run
    /// reports.
    Score {
        survey: String,
        #[arg(long, default_value = "bench/extract/survey_gold.yaml")]
        gold: PathBuf,
    },
}

fn load(store: &SurveyStore, slug: &str) -> Result<Survey> {
    store.load(slug)?.ok_or_else(|| {
        anyhow!(
            "no survey {slug:?} under {}; `dr literature list` names the ones kept there",
            store.root().display()
        )
    })
}

fn find<'a>(survey: &'a Survey, paper: &str) -> Result<&'a PaperRow> {
    let p = paper.trim();
    survey
        .papers
        .iter()
        .find(|r| {
            r.key.eq_ignore_ascii_case(p)
                || r.pmid.is_some_and(|n| n.to_string() == p)
                || r.pmcid
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(p))
        })
        .ok_or_else(|| anyhow!("the survey lists no paper {paper:?}"))
}

fn page_of(store: &SurveyStore, slug: &str, row: &PaperRow) -> Result<PaperPage> {
    store.load_page(slug, row)?.ok_or_else(|| {
        anyhow!(
            "{} has not been fetched; run `dr literature fetch {slug} --paper {}`",
            row.key,
            row.key
        )
    })
}

fn depth(row: &PaperRow) -> String {
    match &row.counts {
        None => "listed".into(),
        Some(c) if c.pieces_read == 0 => "fetched".into(),
        Some(c) => format!("read {}/{}", c.pieces_read, c.pieces),
    }
}

pub(crate) fn overview(survey: &Survey, format: Format, out: &mut dyn Write) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(survey)?)?,
        Format::Csv => {
            writeln!(
                out,
                "key,pmcid,year,journal,title,kinds,names_the_topic_in,access,has_supplementary,cited_by,depth,full_text,tables,figures,supplementary_sheets,files_not_read,findings,compounds"
            )?;
            for r in &survey.papers {
                let c = r.counts.clone().unwrap_or_default();
                let cells = [
                    r.key.clone(),
                    r.pmcid.clone().unwrap_or_default(),
                    r.year.map(|y| y.to_string()).unwrap_or_default(),
                    r.journal.clone().unwrap_or_default(),
                    r.title.clone(),
                    r.kinds.join("; "),
                    r.mention.label().into(),
                    r.access.label().into(),
                    r.has_supplementary.to_string(),
                    r.cited_by.to_string(),
                    depth(r),
                    c.full_text.to_string(),
                    c.tables.to_string(),
                    c.figures.to_string(),
                    c.sheets.to_string(),
                    c.files_not_read.to_string(),
                    c.findings.to_string(),
                    c.compounds.join("; "),
                ];
                let line: Vec<String> = cells.iter().map(|c| csv_escape(c)).collect();
                writeln!(out, "{}", line.join(","))?;
            }
        }
        Format::Table => {
            writeln!(out, "LITERATURE SURVEY: {}", survey.topic.gene)?;
            writeln!(out, "  searched     {}", survey.searched_on)?;
            writeln!(out, "  query        {}", survey.query)?;
            if survey.indexes.is_empty() {
                writeln!(
                    out,
                    "  index        Europe PMC: {} matching",
                    survey.hit_count
                )?;
            }
            for index in &survey.indexes {
                writeln!(out, "  index        {}", index.describe())?;
            }
            writeln!(
                out,
                "  papers       {} listed, each once however many indexes list it",
                survey.papers.len()
            )?;
            let fetched = survey.papers.iter().filter(|p| p.counts.is_some()).count();
            let read = survey
                .papers
                .iter()
                .filter(|p| p.counts.as_ref().is_some_and(|c| c.pieces_read > 0))
                .count();
            writeln!(out, "  fetched      {fetched}; read by a model {read}")?;
            writeln!(out)?;
            writeln!(
                out,
                "{:<15} {:<4} {:<13} {:<10} {:>3} {:>3} {:>3} {:>4}  TITLE",
                "PAPER", "YEAR", "ACCESS", "DEPTH", "TAB", "FIG", "SUP", "FIND"
            )?;
            for r in &survey.papers {
                let c = r.counts.clone().unwrap_or_default();
                let n = |v: usize| match r.counts {
                    Some(_) => v.to_string(),
                    None => "-".into(),
                };
                let title: String = r.title.chars().take(70).collect();
                writeln!(
                    out,
                    "{:<15} {:<4} {:<13} {:<10} {:>3} {:>3} {:>3} {:>4}  {title}",
                    r.key,
                    r.year.map(|y| y.to_string()).unwrap_or_default(),
                    r.access.label(),
                    depth(r),
                    n(c.tables),
                    n(c.figures),
                    n(c.sheets),
                    n(c.findings),
                )?;
            }
            writeln!(out)?;
            writeln!(
                out,
                "A survey is for reading. Nothing in it reaches a run or fills a slot."
            )?;
        }
    }
    Ok(())
}

pub(crate) fn show(
    page: &PaperPage,
    row: &PaperRow,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(page)?)?,
        Format::Csv => {
            writeln!(
                out,
                "paper,piece,piece_kind,intervention,is_compound,system,readout,effect,value,checked,reader"
            )?;
            for (piece, f) in page.findings() {
                let reader = piece.reading.as_ref().map(|r| r.reader.clone());
                let cells = [
                    page.key.clone(),
                    piece.label.clone(),
                    piece.kind.label().into(),
                    f.intervention.clone(),
                    f.is_compound.to_string(),
                    f.system.clone(),
                    f.readout.clone(),
                    f.effect.label().into(),
                    f.value.clone(),
                    f.located.describe(),
                    reader.unwrap_or_default(),
                ];
                let line: Vec<String> = cells.iter().map(|c| csv_escape(c)).collect();
                writeln!(out, "{}", line.join(","))?;
            }
        }
        Format::Table => {
            writeln!(out, "{}  {}", page.key, page.title)?;
            writeln!(
                out,
                "  {} {}; {}",
                row.journal.as_deref().unwrap_or("journal not given"),
                row.year.map(|y| y.to_string()).unwrap_or_default(),
                row.authors
            )?;
            writeln!(out, "  files        {}", package_line(page))?;
            writeln!(out, "  fetched on   {}", page.fetched_on)?;
            writeln!(out)?;
            for (i, piece) in page.pieces.iter().enumerate() {
                let holds = match &piece.content {
                    Content::Text { text } => format!("{} characters", text.chars().count()),
                    Content::Grid {
                        columns,
                        total_rows,
                        ..
                    } => format!("{total_rows} rows x {} columns", columns.len()),
                    Content::Image { mime, .. } => format!("image ({mime})"),
                };
                writeln!(
                    out,
                    "[{i}] {} -- {}, {holds}",
                    piece.label,
                    piece.kind.label()
                )?;
                let Some(r) = &piece.reading else {
                    writeln!(out, "      not read by a model")?;
                    continue;
                };
                writeln!(
                    out,
                    "      read by {} on {}",
                    r.reader,
                    r.read_at.date_naive()
                )?;
                if !r.describes.is_empty() {
                    writeln!(out, "      {}", r.describes)?;
                }
                if let Some(c) = &r.compound_column {
                    writeln!(
                        out,
                        "      compounds are named in column {:?}: {} distinct in the rows kept",
                        c.column, c.distinct_names
                    )?;
                }
                if !r.result_columns.is_empty() {
                    writeln!(
                        out,
                        "      what was measured is in: {}",
                        r.result_columns.join(", ")
                    )?;
                }
                for f in &r.findings {
                    writeln!(
                        out,
                        "      - {}: {} on {} in {}{}",
                        f.intervention,
                        f.effect.label(),
                        f.readout,
                        f.system,
                        if f.value.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", f.value)
                        }
                    )?;
                    writeln!(out, "        {}", f.located.describe())?;
                }
                for d in &r.dropped {
                    writeln!(out, "      dropped: {d}")?;
                }
            }
            if !page.files_not_read.is_empty() {
                writeln!(out)?;
                writeln!(out, "NOT READ")?;
                for (file, why) in &page.files_not_read {
                    writeln!(out, "  {file}: {why}")?;
                }
            }
        }
    }
    Ok(())
}

fn package_line(page: &PaperPage) -> String {
    match &page.package {
        dr_survey::Package::Held {
            version,
            license,
            retracted,
            manuscript,
        } => format!(
            "PMC open-access store, version {version}, licence {}{}{}",
            license.as_deref().unwrap_or("not stated"),
            if *manuscript {
                ", author manuscript"
            } else {
                ""
            },
            if *retracted { ", RETRACTED" } else { "" },
        ),
        dr_survey::Package::NoPmcid => {
            "none: the record has no PMC copy, so only its abstract is here".into()
        }
        dr_survey::Package::NotInTheStore => {
            "none: PMC's open-access store does not hold this paper, so only its abstract is here"
                .into()
        }
        dr_survey::Package::Failed { why } => {
            format!("NOT FETCHED, which says nothing about the paper: {why}")
        }
    }
}

/// The model that reads, and where its signed-in tool is when one is
/// installed.
pub struct Reader<'a> {
    pub model: &'a ReaderModel,
    pub tool: Option<PathBuf>,
}

pub async fn run(
    cmd: LiteratureCmd,
    dir: PathBuf,
    fetcher: &Fetcher,
    reader: Reader<'_>,
    indexes: &[dr_survey::Index],
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    let Reader {
        model: reader,
        tool,
    } = reader;
    let store = SurveyStore::new(dir);
    match cmd {
        LiteratureCmd::Search {
            gene,
            disease,
            names,
            no_hgnc,
            anywhere,
            limit,
        } => {
            let scope = if anywhere {
                Scope::Anywhere
            } else {
                Scope::TitleOrAbstract
            };
            let mut topic = if no_hgnc {
                Topic {
                    gene: gene.trim().to_string(),
                    names: vec![gene.trim().to_string()],
                    disease,
                    scope,
                }
            } else {
                search::topic_from_hgnc(fetcher, &gene, disease, scope).await?
            };
            for n in names {
                if !topic.names.iter().any(|have| have.eq_ignore_ascii_case(&n)) {
                    topic.names.push(n);
                }
            }
            let earlier = store.load(&topic.slug())?;
            let survey = search::search(fetcher, &topic, limit, earlier.as_ref(), indexes).await?;
            store.save(&survey)?;
            eprintln!(
                "saved as {:?} under {}",
                topic.slug(),
                store.root().display()
            );
            overview(&survey, format, out)
        }
        LiteratureCmd::List { survey: None } => {
            let slugs = store.slugs();
            if slugs.is_empty() {
                writeln!(
                    out,
                    "no survey is kept under {}; `dr literature search <GENE>` makes one",
                    store.root().display()
                )?;
            }
            for slug in slugs {
                let s = load(&store, &slug)?;
                writeln!(
                    out,
                    "{slug}: {} papers listed of {}, searched {}",
                    s.papers.len(),
                    s.hit_count,
                    s.searched_on
                )?;
            }
            Ok(())
        }
        LiteratureCmd::List { survey: Some(slug) } => overview(&load(&store, &slug)?, format, out),
        LiteratureCmd::Fetch {
            survey: slug,
            papers,
            top,
        } => {
            let mut survey = load(&store, &slug)?;
            let mut rows: Vec<PaperRow> = Vec::new();
            for p in &papers {
                rows.push(find(&survey, p)?.clone());
            }
            if let Some(n) = top {
                rows.extend(
                    survey
                        .papers
                        .iter()
                        .filter(|r| r.pmcid.is_some() && r.counts.is_none())
                        .take(n)
                        .cloned(),
                );
            }
            if rows.is_empty() {
                bail!("name a paper with --paper, or take the first unfetched ones with --top N");
            }
            for row in rows {
                let mut page = fetch::fetch_page(fetcher, &row).await;
                if let Some(old) = store.load_page(&slug, &row)? {
                    page.keep_readings_from(&old);
                }
                store.save_page(&slug, &row, &page)?;
                survey.absorb(&page);
                store.save(&survey)?;
                let c = page.counts();
                writeln!(
                    out,
                    "{}: {}; full text {}, {} tables, {} figures, {} supplementary sheets, {} files not read",
                    row.key,
                    package_line(&page),
                    if c.full_text { "yes" } else { "no" },
                    c.tables,
                    c.figures,
                    c.sheets,
                    c.files_not_read
                )?;
            }
            Ok(())
        }
        LiteratureCmd::Read {
            survey: slug,
            paper,
            piece,
            send,
        } => {
            let mut survey = load(&store, &slug)?;
            let row = find(&survey, &paper)?.clone();
            let mut page = page_of(&store, &slug, &row)?;
            let which = match piece {
                Some(i) if i < page.pieces.len() => vec![i],
                Some(i) => bail!("{} has no piece {i}; `show` numbers them", row.key),
                None => read::readable(&page),
            };
            if !send {
                for &i in &which {
                    let p = &page.pieces[i];
                    writeln!(out, "# ---- piece {i}: what the model would be shown ----")?;
                    writeln!(out, "{}", read::message(&survey.topic, &[], &page, p))?;
                    if let Content::Image { url, .. } = &p.content {
                        writeln!(out, "# with the image at {url}")?;
                    }
                }
                writeln!(
                    out,
                    "# Nothing was sent. {} piece(s) would be, one question each. Repeat with --send.",
                    which.len()
                )?;
                return Ok(());
            }
            for i in which {
                let label = page.pieces[i].label.clone();
                match read::read_piece(
                    fetcher,
                    reader,
                    tool.clone(),
                    &survey.topic,
                    &[],
                    &mut page,
                    i,
                )
                .await
                {
                    Ok(()) => {
                        let r = page.pieces[i].reading.as_ref().expect("just read");
                        writeln!(
                            out,
                            "[{i}] {label}: {} finding(s), {} dropped",
                            r.findings.len(),
                            r.dropped.len()
                        )?;
                        store.save_page(&slug, &row, &page)?;
                    }
                    Err(e) => writeln!(out, "[{i}] {label}: NOT READ -- {e}")?,
                }
            }
            survey.absorb(&page);
            store.save(&survey).context("saving the survey")?;
            Ok(())
        }
        LiteratureCmd::Show {
            survey: slug,
            paper,
        } => {
            let survey = load(&store, &slug)?;
            let row = find(&survey, &paper)?;
            show(&page_of(&store, &slug, row)?, row, format, out)
        }
        LiteratureCmd::Score { survey: slug, gold } => {
            use dr_survey::gold::{GoldSet, Scored, score};
            let survey = load(&store, &slug)?;
            let gold = GoldSet::load(&gold)?;
            let mut pages = Vec::new();
            for row in &survey.papers {
                if let Some(page) = store.load_page(&slug, row)? {
                    pages.push(page);
                }
            }
            let reader = reader.to_string();
            match score(&gold, &pages, &reader, chrono::Utc::now().date_naive()) {
                Scored::EmptyGoldSet => {
                    writeln!(
                        out,
                        "The gold set lists no piece, so nothing can be scored and the reader's \
                         accuracy stays unmeasured. Every piece in it must be one a person read."
                    )?;
                }
                Scored::NotAllRead { unread } => {
                    writeln!(
                        out,
                        "{reader} has not read {} of the gold set's {} piece(s), so it is not \
                         scored:",
                        unread.len(),
                        gold.pieces.len()
                    )?;
                    for (paper, piece) in &unread {
                        writeln!(out, "  {paper}, {piece}")?;
                    }
                }
                Scored::Score {
                    score,
                    findings,
                    missed,
                } => {
                    writeln!(
                        out,
                        "{reader}: {} of {} finding(s) correct on {} gold piece(s){}; {missed} \
                         result(s) a person found were not read.",
                        score.correct,
                        score.proposed,
                        score.pieces,
                        match score.precision() {
                            Some(p) => format!(", precision {:.1}%", p * 100.0),
                            None => String::new(),
                        }
                    )?;
                    for f in findings.iter().filter(|f| !f.correct) {
                        writeln!(
                            out,
                            "  WRONG  {}, {}: {} {}",
                            f.paper,
                            f.piece,
                            f.intervention,
                            f.effect.label()
                        )?;
                    }
                }
            }
            Ok(())
        }
        LiteratureCmd::Compounds { survey: slug } => {
            let survey = load(&store, &slug)?;
            let rows = survey.compounds();
            if format == Format::Csv {
                writeln!(out, "compound_as_written,papers,paper_keys")?;
            } else if rows.is_empty() {
                writeln!(
                    out,
                    "no read paper's findings name a compound yet; `dr literature read` reads one"
                )?;
            } else {
                writeln!(
                    out,
                    "Names as the papers write them, not resolved to a drug. Two spellings are two rows."
                )?;
            }
            for r in rows {
                if format == Format::Csv {
                    writeln!(
                        out,
                        "{},{},{}",
                        csv_escape(&r.name),
                        r.papers.len(),
                        csv_escape(&r.papers.join("; "))
                    )?;
                } else {
                    writeln!(
                        out,
                        "{:<32} {:>3}  {}",
                        r.name,
                        r.papers.len(),
                        r.papers.join(", ")
                    )?;
                }
            }
            Ok(())
        }
    }
}
