//! Literature: a survey of what has been published on a gene, as an overview
//! table of papers, each opening a page of what its text, tables, figures and
//! supplementary tables hold and what a model read in them (`D-083`).
//!
//! A survey is for reading. Nothing on this screen reaches a run or fills a
//! slot, and the screen says so.

use crate::bg::Task;
use crate::theme::space;
use crate::widgets::{self, Tone, badge, callout, card, kv, mono, muted, section};
use crate::workspace::Workspace;
use dr_sources::reader::ReaderModel;
use dr_survey::store::SurveyStore;
use dr_survey::{
    Content, Package, PaperPage, PaperRow, Piece, PieceKind, Scope, Survey, fetch, read, search,
};
use egui::{RichText, ScrollArea, TextEdit, Ui};
use egui_extras::{Column, TableBuilder};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

/// Papers listed by one search.
pub const SEARCH_LIMIT: usize = 2000;
/// Papers one press of "Fetch the next" fetches.
pub const FETCH_BATCH: usize = 20;
/// Table rows drawn before a person asks for all of them.
const PREVIEW_ROWS: usize = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// The order the indexes returned them in.
    Relevance,
    Newest,
    MostCited,
    MostFindings,
}

impl Sort {
    const ALL: [Self; 4] = [
        Self::Relevance,
        Self::Newest,
        Self::MostCited,
        Self::MostFindings,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Relevance => "the indexes' order",
            Self::Newest => "Newest first",
            Self::MostCited => "Most cited first",
            Self::MostFindings => "Most findings first",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Papers,
    Compounds,
}

/// The page as the reading left it, and whether the piece was read.
type ReadDone = (PaperPage, Result<(), String>);

/// One paper's page.
pub struct OpenPaper {
    pub row: PaperRow,
    pub page: Option<PaperPage>,
    fetching: Option<Task<PaperPage>>,
    /// The piece a model is reading, and the page it will hand back.
    reading: Option<(usize, Task<ReadDone>)>,
    /// Pieces waiting their turn.
    queue: VecDeque<usize>,
    /// Figure images, loaded from the cache when first drawn. `None` when the
    /// cache no longer holds one.
    images: BTreeMap<usize, Option<Arc<[u8]>>>,
    /// Tables a person asked to see every kept row of.
    all_rows: Vec<usize>,
    /// Pieces whose contents a person opened, or for a figure, which is
    /// open to begin with, closed.
    pub toggled: Vec<usize>,
    /// Tables sorted by a column: piece, then `(column, largest first)`.
    pub sorted: BTreeMap<usize, (usize, bool)>,
    pub problem: Option<String>,
    /// What became of the last agree or disagree recorded on this page.
    pub review: Option<(Tone, String)>,
}

impl OpenPaper {
    fn new(row: PaperRow, page: Option<PaperPage>) -> Self {
        Self {
            row,
            page,
            fetching: None,
            reading: None,
            queue: VecDeque::new(),
            images: BTreeMap::new(),
            all_rows: Vec::new(),
            toggled: Vec::new(),
            sorted: BTreeMap::new(),
            problem: None,
            review: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.fetching.is_some() || self.reading.is_some()
    }
}

pub struct LiteratureScreen {
    /// The publication indexes a search asks. Every one, unless a test
    /// narrows it to what its cache holds.
    pub indexes: Vec<dr_survey::Index>,
    pub gene: String,
    pub disease: String,
    pub anywhere: bool,
    pub survey: Option<Survey>,
    slugs: Vec<String>,
    searching: Option<Task<Result<Survey, String>>>,
    batch: Option<Task<Vec<(PaperRow, PaperPage)>>>,
    pub status: Option<(Tone, String)>,
    pub filter: String,
    pub only_full_text: bool,
    pub hide_reviews: bool,
    pub sort: Sort,
    pub tab: Tab,
    pub open: Option<OpenPaper>,
    /// The folder the saved surveys were last listed from.
    listed_from: Option<PathBuf>,
    /// Where the chosen reader's signed-in tool is, as Models found it.
    pub tool: Option<PathBuf>,
}

impl Default for LiteratureScreen {
    fn default() -> Self {
        Self {
            indexes: dr_survey::Index::ALL.to_vec(),
            gene: String::new(),
            disease: String::new(),
            anywhere: false,
            survey: None,
            slugs: Vec::new(),
            searching: None,
            batch: None,
            status: None,
            filter: String::new(),
            only_full_text: false,
            hide_reviews: false,
            sort: Sort::Relevance,
            tab: Tab::Papers,
            open: None,
            listed_from: None,
            tool: None,
        }
    }
}

fn store(ws: &Workspace) -> SurveyStore {
    SurveyStore::new(ws.console_dir().join("literature"))
}

fn fetcher(cache: PathBuf) -> Result<dr_sources::Fetcher, String> {
    dr_sources::Fetcher::new(dr_sources::cache::Cache::new(cache)).map_err(|e| e.to_string())
}

fn depth_badge(ui: &mut Ui, row: &PaperRow) {
    match &row.counts {
        None => badge(ui, "listed", Tone::Neutral),
        Some(c) if c.pieces_read == 0 => badge(ui, "fetched", Tone::Accent),
        Some(c) => badge(
            ui,
            format!("read {}/{}", c.pieces_read, c.pieces),
            Tone::Good,
        ),
    };
}

fn package_words(package: &Package) -> (Tone, String) {
    match package {
        Package::Held {
            version,
            license,
            manuscript,
            ..
        } => (
            Tone::Good,
            format!(
                "PMC open-access store, version {version}, licence {}{}",
                license.as_deref().unwrap_or("not stated"),
                if *manuscript {
                    "; an author manuscript, not the published version"
                } else {
                    ""
                }
            ),
        ),
        Package::NoPmcid => (
            Tone::Neutral,
            "This record has no PMC copy, so only its abstract is here.".into(),
        ),
        Package::NotInTheStore => (
            Tone::Neutral,
            "PMC's open-access store does not hold this paper, so only its abstract is here. \
             That is about the store, not the paper: it may be free to read elsewhere."
                .into(),
        ),
        Package::Failed { why } => (
            Tone::Bad,
            format!(
                "The paper's files could not be fetched, which says nothing about the paper: {why}"
            ),
        ),
    }
}

impl LiteratureScreen {
    /// Show `survey`, as if it had just been searched or loaded.
    pub fn set_survey(&mut self, survey: Survey) {
        self.gene = survey.topic.gene.clone();
        self.disease = survey.topic.disease.clone().unwrap_or_default();
        self.anywhere = survey.topic.scope == Scope::Anywhere;
        self.survey = Some(survey);
        self.open = None;
    }

    /// Show the saved survey `slug`, as a run's Literature tab asks.
    pub fn open_survey(&mut self, ws: &Workspace, slug: &str) {
        self.load(ws, slug);
    }

    fn load(&mut self, ws: &Workspace, slug: &str) {
        match store(ws).load(slug) {
            Ok(Some(s)) => self.set_survey(s),
            Ok(None) => self.status = Some((Tone::Warn, format!("No survey {slug:?} is saved."))),
            Err(e) => self.status = Some((Tone::Bad, e.to_string())),
        }
    }

    /// Ask the publication indexes for the gene typed in.
    pub fn search(&mut self, ws: &Workspace, ctx: &egui::Context) {
        let gene = self.gene.trim().to_string();
        if gene.is_empty() {
            self.status = Some((Tone::Warn, "Type a gene symbol to search for.".into()));
            return;
        }
        let disease = Some(self.disease.trim().to_string()).filter(|d| !d.is_empty());
        let scope = if self.anywhere {
            Scope::Anywhere
        } else {
            Scope::TitleOrAbstract
        };
        let (cache, st) = (ws.cache_dir(), store(ws));
        let indexes = self.indexes.clone();
        self.status = None;
        self.searching = Some(Task::spawn(ctx, move || async move {
            let f = fetcher(cache)?;
            let topic = search::topic_from_hgnc(&f, &gene, disease, scope)
                .await
                .map_err(|e| e.to_string())?;
            let earlier = st.load(&topic.slug()).map_err(|e| e.to_string())?;
            let survey = search::search(&f, &topic, SEARCH_LIMIT, earlier.as_ref(), &indexes)
                .await
                .map_err(|e| e.to_string())?;
            st.save(&survey).map_err(|e| e.to_string())?;
            Ok(survey)
        }));
    }

    /// Open one paper's page, from disk if it was fetched before.
    pub fn open_paper(&mut self, ws: &Workspace, key: &str) {
        let Some(survey) = &self.survey else { return };
        let Some(row) = survey.row(key).cloned() else {
            return;
        };
        let page = store(ws).load_page(&survey.topic.slug(), &row);
        let mut open = OpenPaper::new(row, None);
        match page {
            Ok(p) => open.page = p,
            Err(e) => open.problem = Some(e.to_string()),
        }
        self.open = Some(open);
    }

    /// Fetch the open paper's text, tables, figures and supplementary tables.
    pub fn fetch_open(&mut self, ws: &Workspace, ctx: &egui::Context) {
        let Some(open) = &mut self.open else { return };
        let (cache, row) = (ws.cache_dir(), open.row.clone());
        open.problem = None;
        open.fetching = Some(Task::spawn(ctx, move || async move {
            match fetcher(cache) {
                Ok(f) => fetch::fetch_page(&f, &row).await,
                Err(why) => PaperPage {
                    key: row.key.clone(),
                    pmid: row.pmid,
                    pmcid: row.pmcid.clone(),
                    title: row.title.clone(),
                    fetched_on: chrono::Utc::now().date_naive(),
                    package: Package::Failed { why },
                    pieces: Vec::new(),
                    files_not_read: Vec::new(),
                    text_from: None,
                },
            }
        }));
    }

    /// Queue pieces of the open paper for `reader`.
    pub fn read_pieces(
        &mut self,
        pieces: Vec<usize>,
        ws: &Workspace,
        reader: &ReaderModel,
        ctx: &egui::Context,
    ) {
        if let Some(open) = &mut self.open {
            open.queue.extend(pieces);
        }
        self.start_next_reading(ws, reader, ctx);
    }

    fn start_next_reading(&mut self, ws: &Workspace, reader: &ReaderModel, ctx: &egui::Context) {
        let (Some(open), Some(survey)) = (&mut self.open, &self.survey) else {
            return;
        };
        if open.reading.is_some() {
            return;
        }
        let (Some(index), Some(page)) = (open.queue.pop_front(), open.page.clone()) else {
            return;
        };
        let (cache, topic, reader) = (ws.cache_dir(), survey.topic.clone(), reader.clone());
        let genes = survey.genes.clone();
        let tool = self.tool.clone();
        let task = Task::spawn(ctx, move || async move {
            let mut page = page;
            let result = match fetcher(cache) {
                Ok(f) => read::read_piece(&f, &reader, tool, &topic, &genes, &mut page, index)
                    .await
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e),
            };
            (page, result)
        });
        open.reading = Some((index, task));
    }

    /// Fetch the first unfetched papers in view that PMC holds.
    pub fn fetch_batch(&mut self, keys: Vec<String>, ws: &Workspace, ctx: &egui::Context) {
        let Some(survey) = &self.survey else { return };
        let rows: Vec<PaperRow> = keys.iter().filter_map(|k| survey.row(k).cloned()).collect();
        let cache = ws.cache_dir();
        self.batch = Some(Task::spawn(ctx, move || async move {
            let Ok(f) = fetcher(cache) else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for row in rows {
                let page = fetch::fetch_page(&f, &row).await;
                out.push((row, page));
            }
            out
        }));
    }

    /// Keep a page and its row's counts, on screen and on disk.
    fn keep(&mut self, ws: &Workspace, row: &PaperRow, page: &PaperPage) {
        let Some(survey) = &mut self.survey else {
            return;
        };
        let st = store(ws);
        survey.absorb(page);
        let saved = st
            .save_page(&survey.topic.slug(), row, page)
            .and_then(|()| st.save(survey));
        if let Err(e) = saved {
            self.status = Some((Tone::Bad, format!("Could not be saved: {e}")));
        }
    }

    /// Take finished searches, fetches and readings. Called every frame.
    pub fn poll(&mut self, ws: &Workspace, reader: Option<&ReaderModel>, ctx: &egui::Context) {
        if let Some(done) = self.searching.as_mut().and_then(Task::take) {
            self.searching = None;
            match done {
                Ok(s) => {
                    self.status = Some((
                        Tone::Good,
                        format!(
                            "{} papers listed of {} matching.",
                            s.papers.len(),
                            s.hit_count
                        ),
                    ));
                    self.set_survey(s);
                    self.listed_from = None;
                }
                Err(e) => self.status = Some((Tone::Bad, format!("The search failed: {e}"))),
            }
        }
        if let Some(done) = self.batch.as_mut().and_then(Task::take) {
            self.batch = None;
            let n = done.len();
            for (row, page) in &done {
                self.keep(ws, row, page);
            }
            self.status = Some((Tone::Good, format!("Fetched {n} paper(s).")));
        }
        let fetched = self
            .open
            .as_mut()
            .and_then(|o| o.fetching.as_mut().and_then(Task::take));
        if let Some(mut page) = fetched
            && let Some(open) = &mut self.open
        {
            open.fetching = None;
            if let Some(old) = &open.page {
                page.keep_readings_from(old);
            }
            open.images.clear();
            open.page = Some(page.clone());
            let row = open.row.clone();
            self.keep(ws, &row, &page);
        }
        let read = self.open.as_mut().and_then(|o| {
            let (index, task) = o.reading.as_mut()?;
            task.take().map(|done| (*index, done))
        });
        if let Some((index, (page, result))) = read
            && let Some(open) = &mut self.open
        {
            open.reading = None;
            match result {
                Ok(()) => {
                    open.page = Some(page.clone());
                    let row = open.row.clone();
                    self.keep(ws, &row, &page);
                }
                Err(e) => {
                    let label = page.pieces.get(index).map(|p| p.label.clone());
                    open.problem = Some(format!(
                        "{} was not read: {e}",
                        label.unwrap_or_else(|| format!("Piece {index}"))
                    ));
                    // One failure is usually the tool, so the rest would
                    // fail the same way.
                    open.queue.clear();
                }
            }
            if let Some(r) = reader {
                self.start_next_reading(ws, r, ctx);
            }
        }
        if let (Some(open), Some(survey)) = (&mut self.open, &self.survey)
            && let Some(row) = survey.row(&open.row.key)
        {
            open.row = row.clone();
        }
    }

    /// Draw the screen. Returns whether the person asked for Models.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        ws: Option<&Workspace>,
        reader: Option<&ReaderModel>,
        signed_in: bool,
    ) -> bool {
        let Some(ws) = ws else {
            callout(ui, Tone::Warn, |ui| {
                ui.label("Choose a workspace first: a survey is saved in it.");
            });
            return false;
        };
        egui_extras::install_image_loaders(ui.ctx());
        let ctx = ui.ctx().clone();
        self.poll(ws, reader, &ctx);
        let root = store(ws).root().to_path_buf();
        if self.listed_from.as_ref() != Some(&root) {
            self.slugs = store(ws).slugs();
            self.listed_from = Some(root);
            if self.survey.is_none()
                && let [only] = self.slugs.as_slice()
            {
                let only = only.clone();
                self.load(ws, &only);
            }
        }
        if self.open.is_some() {
            return self.paper(ui, ws, reader, signed_in);
        }
        self.overview(ui, ws);
        false
    }

    fn overview(&mut self, ui: &mut Ui, ws: &Workspace) {
        let ctx = ui.ctx().clone();
        widgets::headline(ui, "Literature");
        ui.label(muted(
            "A survey lists what has been published on a gene and, for each paper, what its \
             text, tables, figures and supplementary tables report. It is for reading: nothing \
             here reaches a run or fills a slot.",
        ));
        ui.add_space(space::S3);
        let mut search = false;
        let mut load = None;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Gene");
                ui.add(
                    TextEdit::singleline(&mut self.gene)
                        .hint_text("CDKL5")
                        .desired_width(110.0),
                )
                .on_hover_text(
                    "The approved symbol. Earlier symbols, aliases and the full name are searched too",
                );
                ui.label("Disease");
                ui.add(
                    TextEdit::singleline(&mut self.disease)
                        .hint_text("optional: CDKL5 deficiency disorder")
                        .desired_width(280.0),
                )
                .on_hover_text("A disease name to search for beside the gene's names");
                ui.checkbox(&mut self.anywhere, "Search the body text too")
                    .on_hover_text(
                        "Also list papers that name the gene only in their body. Several times \
                         as many papers, most mentioning it in passing",
                    );
                if widgets::primary(ui, self.searching.is_none(), "Search")
                    .on_hover_text("List every matching paper from six publication indexes. Asks no model")
                    .clicked()
                {
                    search = true;
                }
                if self.searching.is_some() {
                    ui.spinner();
                    ui.label(muted("Asking the publication indexes; a long list takes a minute or two…"));
                }
            });
            if !self.slugs.is_empty() {
                ui.add_space(space::S2);
                ui.horizontal_wrapped(|ui| {
                    ui.label(muted("Saved surveys:"));
                    for slug in &self.slugs {
                        if widgets::ghost(ui, true, slug)
                            .on_hover_text("Open this saved survey")
                            .clicked()
                        {
                            load = Some(slug.clone());
                        }
                    }
                });
            }
        });
        if search {
            self.search(ws, &ctx);
        }
        if let Some(slug) = load {
            self.load(ws, &slug);
        }
        if let Some((tone, msg)) = self.status.clone() {
            ui.add_space(space::S2);
            callout(ui, tone, |ui| {
                ui.label(msg);
            });
        }
        let Some(survey) = &self.survey else { return };
        ui.add_space(space::S3);
        let fetched = survey.papers.iter().filter(|p| p.counts.is_some()).count();
        ui.label(format!(
            "{}: {} papers listed of {} matching, searched {}. {} fetched.",
            survey.topic.gene,
            survey.papers.len(),
            survey.hit_count,
            survey.searched_on,
            fetched
        ));
        ui.label(mono(survey.query.clone()));
        ui.add_space(space::S2);
        ui.horizontal(|ui| {
            for (tab, label) in [
                (Tab::Papers, "Papers found"),
                (Tab::Compounds, "Compounds found"),
            ] {
                if ui.selectable_label(self.tab == tab, label).clicked() {
                    self.tab = tab;
                }
            }
        });
        ui.add_space(space::S2);
        match self.tab {
            Tab::Papers => self.papers_table(ui, ws),
            Tab::Compounds => self.compounds_table(ui, ws),
        }
    }

    /// The rows in view, filtered and sorted, as indices into the survey.
    pub fn visible(&self) -> Vec<usize> {
        let Some(survey) = &self.survey else {
            return Vec::new();
        };
        let needle = self.filter.trim().to_lowercase();
        let mut rows: Vec<usize> = survey
            .papers
            .iter()
            .enumerate()
            .filter(|(_, r)| !self.only_full_text || r.pmcid.is_some())
            .filter(|(_, r)| !self.hide_reviews || !r.is_review())
            .filter(|(_, r)| {
                needle.is_empty()
                    || [
                        r.title.as_str(),
                        r.authors.as_str(),
                        r.journal.as_deref().unwrap_or(""),
                        r.key.as_str(),
                    ]
                    .iter()
                    .chain(
                        r.substances
                            .iter()
                            .map(|s| s.as_str())
                            .collect::<Vec<_>>()
                            .iter(),
                    )
                    .chain(
                        r.counts
                            .iter()
                            .flat_map(|c| c.compounds.iter().map(String::as_str))
                            .collect::<Vec<_>>()
                            .iter(),
                    )
                    .any(|t| t.to_lowercase().contains(&needle))
            })
            .map(|(i, _)| i)
            .collect();
        let findings = |i: &usize| survey.papers[*i].counts.as_ref().map_or(0, |c| c.findings);
        match self.sort {
            Sort::Relevance => {}
            Sort::Newest => rows.sort_by_key(|i| std::cmp::Reverse(survey.papers[*i].year)),
            Sort::MostCited => rows.sort_by_key(|i| std::cmp::Reverse(survey.papers[*i].cited_by)),
            Sort::MostFindings => rows.sort_by_key(|i| std::cmp::Reverse(findings(i))),
        }
        rows
    }

    fn papers_table(&mut self, ui: &mut Ui, ws: &Workspace) {
        let ctx = ui.ctx().clone();
        let rows = self.visible();
        let Some(survey) = &self.survey else { return };
        let next: Vec<String> = rows
            .iter()
            .map(|i| &survey.papers[*i])
            .filter(|r| r.pmcid.is_some() && r.counts.is_none())
            .take(FETCH_BATCH)
            .map(|r| r.key.clone())
            .collect();
        let mut fetch_next = false;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.filter)
                    .hint_text("filter by title, author, journal or compound")
                    .desired_width(300.0),
            );
            ui.checkbox(&mut self.only_full_text, "In PMC only")
                .on_hover_text(
                    "Hide papers with no PMC copy, of which only the abstract can be read",
                );
            ui.checkbox(&mut self.hide_reviews, "Hide reviews");
            egui::ComboBox::from_label("Order")
                .selected_text(self.sort.label())
                .show_ui(ui, |ui| {
                    for s in Sort::ALL {
                        ui.selectable_value(&mut self.sort, s, s.label());
                    }
                });
            let label = format!("Fetch the next {}", next.len());
            if widgets::secondary(ui, !next.is_empty() && self.batch.is_none(), &label)
                .on_hover_text(
                    "Fetch text, tables, figures and supplementary tables for the first papers \
                     in view that PMC holds and that are not fetched yet. Asks no model",
                )
                .clicked()
            {
                fetch_next = true;
            }
            if self.batch.is_some() {
                ui.spinner();
            }
        });
        ui.label(muted(format!(
            "{} of {} papers in view. Click a paper to open its page.",
            rows.len(),
            survey.papers.len()
        )));
        ui.add_space(space::S2);
        let mut open = None;
        let n = |row: &PaperRow, pick: fn(&dr_survey::Counts) -> usize| match &row.counts {
            Some(c) => pick(c).to_string(),
            None => "–".into(),
        };
        TableBuilder::new(ui)
            .striped(true)
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(44.0))
            .column(Column::remainder().at_least(320.0).clip(true))
            .column(Column::exact(104.0))
            .column(Column::exact(96.0))
            .columns(Column::exact(54.0), 4)
            .column(Column::exact(200.0).clip(true))
            .header(24.0, |mut h| {
                for name in [
                    "Year",
                    "Paper",
                    "Access",
                    "Depth",
                    "Tables",
                    "Figures",
                    "Suppl.",
                    "Findings",
                    "Compounds",
                ] {
                    h.col(|ui| {
                        ui.label(RichText::new(name).strong());
                    });
                }
            })
            .body(|body| {
                body.rows(40.0, rows.len(), |mut tr| {
                    let row = &survey.papers[rows[tr.index()]];
                    tr.col(|ui| {
                        ui.label(row.year.map(|y| y.to_string()).unwrap_or_default());
                    });
                    tr.col(|ui| {
                        ui.vertical(|ui| {
                            let title = egui::Label::new(row.title.as_str())
                                .truncate()
                                .sense(egui::Sense::click());
                            if ui
                                .add(title)
                                .on_hover_text("Open this paper's page")
                                .clicked()
                            {
                                open = Some(row.key.clone());
                            }
                            ui.label(muted(format!(
                                "{} · {}{}",
                                row.journal.as_deref().unwrap_or("journal not given"),
                                row.key,
                                if row.is_review() { " · review" } else { "" }
                            )));
                        });
                    });
                    tr.col(|ui| {
                        ui.label(row.access.label());
                    });
                    tr.col(|ui| depth_badge(ui, row));
                    for pick in [
                        (|c| c.tables) as fn(&dr_survey::Counts) -> usize,
                        |c| c.figures,
                        |c| c.sheets,
                        |c| c.findings,
                    ] {
                        tr.col(|ui| {
                            ui.label(n(row, pick));
                        });
                    }
                    tr.col(|ui| {
                        let found = row.counts.as_ref().map(|c| c.compounds.join(", "));
                        ui.label(found.unwrap_or_default());
                    });
                    if tr.response().clicked() {
                        open = Some(row.key.clone());
                    }
                });
            });
        if fetch_next {
            self.fetch_batch(next, ws, &ctx);
        }
        if let Some(key) = open {
            self.open_paper(ws, &key);
        }
    }

    fn compounds_table(&mut self, ui: &mut Ui, ws: &Workspace) {
        let Some(survey) = &self.survey else { return };
        let rows = survey.compounds();
        if rows.is_empty() {
            ui.label(muted(
                "No read paper's findings name a compound yet. Open a paper, fetch it and have \
                 a model read it.",
            ));
            return;
        }
        ui.label(muted(
            "Names as the papers write them, not resolved to a drug: two spellings of one drug \
             are two rows, and a name here says nothing about approval.",
        ));
        ui.add_space(space::S2);
        let mut open = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("literature-compounds")
                    .striped(true)
                    .num_columns(3)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Compound").strong());
                        ui.label(RichText::new("Papers").strong());
                        ui.label(RichText::new("Found in").strong());
                        ui.end_row();
                        for r in &rows {
                            ui.label(r.name.as_str());
                            ui.label(r.papers.len().to_string());
                            ui.horizontal_wrapped(|ui| {
                                for key in &r.papers {
                                    if widgets::ghost(ui, true, key)
                                        .on_hover_text("Open this paper's page")
                                        .clicked()
                                    {
                                        open = Some(key.clone());
                                    }
                                }
                            });
                            ui.end_row();
                        }
                    });
            });
        if let Some(key) = open {
            self.open_paper(ws, &key);
        }
    }

    fn paper(
        &mut self,
        ui: &mut Ui,
        ws: &Workspace,
        reader: Option<&ReaderModel>,
        signed_in: bool,
    ) -> bool {
        let ctx = ui.ctx().clone();
        let mut close = false;
        let mut fetch = false;
        let mut read: Vec<usize> = Vec::new();
        let mut models = false;
        let Some(open) = &mut self.open else {
            return false;
        };
        if widgets::ghost(ui, true, "Back to the survey")
            .on_hover_text("Return to the list of papers")
            .clicked()
        {
            close = true;
        }
        let row = &open.row;
        widgets::title(ui, row.title.clone());
        ui.label(muted(format!(
            "{} {} · {}",
            row.journal.as_deref().unwrap_or("journal not given"),
            row.year.map(|y| y.to_string()).unwrap_or_default(),
            row.authors
        )));
        ui.horizontal_wrapped(|ui| {
            ui.label(mono(row.key.clone()));
            if let Some(p) = &row.pmcid {
                ui.label(mono(p.clone()));
            }
            if let Some(d) = &row.doi {
                ui.label(mono(format!("doi:{d}")));
            }
            badge(ui, row.access.label(), Tone::Neutral);
            for k in &row.kinds {
                badge(ui, k.as_str(), Tone::Neutral);
            }
        });
        ui.add_space(space::S2);
        if let Some(p) = &open.page {
            let (tone, words) = package_words(&p.package);
            if matches!(
                p.package,
                Package::Held {
                    retracted: true,
                    ..
                }
            ) {
                callout(ui, Tone::Bad, |ui| {
                    ui.label("PMC marks this paper as retracted.");
                });
            }
            kv(ui, "Files", words);
            if tone == Tone::Bad {
                ui.label(muted("Fetching again may succeed."));
            }
            kv(ui, "Fetched on", mono(p.fetched_on.to_string()));
        }
        let can_read = reader.is_some() && signed_in;
        let busy = open.is_busy();
        let todo: Vec<usize> = open
            .page
            .as_ref()
            .map(|p| {
                read::readable(p)
                    .into_iter()
                    .filter(|i| p.pieces[*i].reading.is_none())
                    .collect()
            })
            .unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            let label = if open.page.is_some() {
                "Fetch again"
            } else {
                "Fetch this paper"
            };
            if widgets::secondary(ui, !busy, label)
                .on_hover_text(
                    "Fetch its text, tables, figure images and supplementary tables from PMC's \
                     open-access store. Asks no model",
                )
                .clicked()
            {
                fetch = true;
            }
            if open.page.is_some() {
                let label = match reader {
                    Some(r) => format!("Read {} unread piece(s) with {}", todo.len(), r.model),
                    None => format!("Read {} unread piece(s)", todo.len()),
                };
                if widgets::primary(ui, can_read && !busy && !todo.is_empty(), &label)
                    .on_hover_text(
                        "Put each unread piece to the model, one question each. A figure's image \
                         is sent with its legend",
                    )
                    .clicked()
                {
                    read = todo.clone();
                }
            }
            if !can_read
                && widgets::ghost(ui, true, "Models…")
                    .on_hover_text("Sign in and choose the model that reads")
                    .clicked()
            {
                models = true;
            }
            if open.fetching.is_some() {
                ui.spinner();
                ui.label(muted("Fetching…"));
            }
            if let Some((i, _)) = &open.reading {
                ui.spinner();
                let label = open
                    .page
                    .as_ref()
                    .and_then(|p| p.pieces.get(*i))
                    .map(|p| p.label.clone())
                    .unwrap_or_default();
                ui.label(muted(format!(
                    "Reading {label}; {} more waiting…",
                    open.queue.len()
                )));
            }
        });
        if !can_read && open.page.is_some() {
            ui.label(muted(match reader {
                None => "No model is chosen, so nothing here can be read by one.".to_string(),
                Some(r) => format!("{r} is not signed in, so nothing here can be read by it."),
            }));
        }
        if let Some(e) = &open.problem {
            callout(ui, Tone::Bad, |ui| {
                ui.label(e.as_str());
            });
        }
        ui.add_space(space::S3);
        let OpenPaper {
            page,
            images,
            all_rows,
            toggled,
            sorted,
            row,
            review,
            ..
        } = open;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match page {
                None => {
                    if let Some(a) = &row.abstract_text {
                        section(ui, "Abstract");
                        ui.label(a.as_str());
                    }
                    ui.add_space(space::S2);
                    ui.label(muted(
                        "Not fetched yet. Fetching brings the paper's text, tables, figures and \
                         supplementary tables, where PMC's open-access store holds them.",
                    ));
                }
                Some(page) => {
                    findings_summary(ui, page);
                    if let Some(record) = amounts_summary(ui, page) {
                        *review = Some(match crate::reviews::append_review(ws, &record) {
                            Ok(()) => (
                                Tone::Good,
                                format!("Review recorded to {}.", ws.reviews_path().display()),
                            ),
                            Err(e) => (Tone::Bad, format!("The review was not recorded: {e}")),
                        });
                    }
                    if let Some((tone, words)) = review.as_ref() {
                        callout(ui, *tone, |ui| {
                            ui.label(words.as_str());
                        });
                    }
                    for (i, piece) in page.pieces.iter().enumerate() {
                        ui.add_space(space::S2);
                        let unread = piece.reading.is_none() && read::refusal(piece).is_none();
                        let mut view = PieceView {
                            images,
                            all_rows,
                            toggled,
                            sorted,
                        };
                        if piece_card(
                            ui,
                            ws,
                            page,
                            i,
                            piece,
                            &mut view,
                            can_read && !busy && unread,
                        ) {
                            read.push(i);
                        }
                    }
                    if !page.files_not_read.is_empty() {
                        ui.add_space(space::S3);
                        section(ui, "Not read");
                        for (file, why) in &page.files_not_read {
                            ui.label(format!("{file}: {why}"));
                        }
                    }
                }
            });
        if close {
            self.open = None;
            return false;
        }
        if fetch {
            self.fetch_open(ws, &ctx);
        }
        if !read.is_empty()
            && let Some(r) = reader
        {
            self.read_pieces(read, ws, r, &ctx);
        }
        models
    }
}

/// Every finding on the page in one table, before the pieces themselves.
fn findings_summary(ui: &mut Ui, page: &PaperPage) {
    let c = page.counts();
    section(ui, "What was found");
    if c.pieces_read == 0 {
        ui.label(muted(format!(
            "No piece has been read by a model yet. The paper has {} piece(s): {} table(s), {} \
             figure(s), {} supplementary sheet(s).",
            c.pieces, c.tables, c.figures, c.sheets
        )));
        return;
    }
    ui.label(muted(format!(
        "{} finding(s) in {} of {} piece(s) read. Each is a model's reading; the last column \
         says what the program checked it against.",
        c.findings, c.pieces_read, c.pieces
    )));
    if c.findings == 0 {
        return;
    }
    egui::Grid::new(("literature-findings", &page.key))
        .striped(true)
        .num_columns(6)
        .max_col_width(260.0)
        .show(ui, |ui| {
            for h in [
                "Intervention",
                "Effect",
                "Readout",
                "Tested in",
                "Value",
                "From",
                "Checked",
            ] {
                ui.label(RichText::new(h).strong());
            }
            ui.end_row();
            for (piece, f) in page.findings() {
                ui.add(egui::Label::new(f.intervention.as_str()).wrap());
                ui.label(f.effect.label());
                ui.add(egui::Label::new(f.readout.as_str()).wrap());
                ui.add(egui::Label::new(f.system.as_str()).wrap());
                ui.add(egui::Label::new(f.value.as_str()).wrap());
                ui.add(egui::Label::new(piece.label.as_str()).wrap());
                ui.add(egui::Label::new(f.located.describe()).wrap());
                ui.end_row();
            }
        });
}

/// Every amount on the page: a compound changing a gene's product by a
/// stated number (`D-092`). Returns a person's verdict on one, to record.
fn amounts_summary(ui: &mut Ui, page: &PaperPage) -> Option<crate::reviews::ReviewRecord> {
    use crate::reviews::Verdict;
    let amounts: Vec<_> = page.amounts().collect();
    if amounts.is_empty() {
        return None;
    }
    let mut record = None;
    ui.add_space(space::S3);
    section(ui, "Amounts read");
    ui.label(muted(format!(
        "{} amount(s) by which a compound changed one of the run's genes. Each is a model's \
         reading, kept only where its quote is in the piece. Your agree or disagree is a record \
         for the team: it fills no slot and changes no run.",
        amounts.len()
    )));
    egui::Grid::new(("literature-amounts", &page.key))
        .striped(true)
        .num_columns(6)
        .max_col_width(260.0)
        .show(ui, |ui| {
            for h in [
                "Compound",
                "Gene",
                "Amount",
                "Tested in",
                "From",
                "Your verdict",
            ] {
                ui.label(RichText::new(h).strong());
            }
            ui.end_row();
            for (piece, a) in amounts {
                ui.add(egui::Label::new(a.agent.as_str()).wrap());
                ui.label(a.gene.as_str());
                ui.add(egui::Label::new(a.describe()).wrap())
                    .on_hover_text(a.quote.as_str());
                ui.add(egui::Label::new(a.system.as_str()).wrap());
                ui.add(egui::Label::new(piece.label.as_str()).wrap());
                ui.horizontal(|ui| {
                    let reader = piece.reading.as_ref().map_or("", |r| r.reader.as_str());
                    for (label, verdict) in
                        [("Agree", Verdict::Agree), ("Disagree", Verdict::Disagree)]
                    {
                        if widgets::ghost(ui, page.pmid.is_some(), label)
                            .on_hover_text("Record whether you read the paper the same way")
                            .clicked()
                            && let Some(pmid) = page.pmid
                        {
                            record =
                                Some(crate::reviews::of_amount(pmid, piece, a, reader, verdict));
                        }
                    }
                });
                ui.end_row();
            }
        });
    record
}

/// How one page's pieces are being looked at.
struct PieceView<'a> {
    images: &'a mut BTreeMap<usize, Option<Arc<[u8]>>>,
    all_rows: &'a mut Vec<usize>,
    toggled: &'a mut Vec<usize>,
    sorted: &'a mut BTreeMap<usize, (usize, bool)>,
}

/// The order to draw `rows` in when sorted by `column`: numbers as numbers,
/// anything else as text, empty cells last either way.
pub fn sorted_order(rows: &[Vec<String>], column: usize, largest_first: bool) -> Vec<usize> {
    let cell = |i: usize| rows[i].get(column).map(String::as_str).unwrap_or("").trim();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (cell(a), cell(b));
        match (x.is_empty(), y.is_empty()) {
            (true, true) => return std::cmp::Ordering::Equal,
            (true, false) => return std::cmp::Ordering::Greater,
            (false, true) => return std::cmp::Ordering::Less,
            _ => {}
        }
        let by = match (x.parse::<f64>(), y.parse::<f64>()) {
            (Ok(p), Ok(q)) => p.partial_cmp(&q).unwrap_or(std::cmp::Ordering::Equal),
            (Ok(_), Err(_)) => std::cmp::Ordering::Less,
            (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
            _ => x.to_lowercase().cmp(&y.to_lowercase()),
        };
        if largest_first { by.reverse() } else { by }
    });
    order
}

/// One piece: what it holds, and what was read in it. Returns whether the
/// person asked for it to be read.
fn piece_card(
    ui: &mut Ui,
    ws: &Workspace,
    page: &PaperPage,
    index: usize,
    piece: &Piece,
    view: &mut PieceView<'_>,
    can_read: bool,
) -> bool {
    let PieceView {
        images,
        all_rows,
        toggled,
        sorted,
    } = view;
    let mut read = false;
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            badge(ui, piece.kind.label(), Tone::Accent);
            ui.label(RichText::new(piece.label.as_str()).strong());
            match &piece.reading {
                Some(r) => {
                    badge(ui, format!("{} finding(s)", r.findings.len()), Tone::Good);
                }
                None => {
                    if widgets::secondary(ui, can_read, "Read")
                        .on_hover_text("Put this piece to the model and check its answer")
                        .clicked()
                    {
                        read = true;
                    }
                }
            }
        });
        if !piece.caption.is_empty() && piece.kind != PieceKind::Text {
            ui.label(muted(piece.caption.clone()));
        }
        let shown = (piece.kind == PieceKind::Figure) != toggled.contains(&index);
        let label = if shown { "Hide it" } else { "Show it" };
        if widgets::ghost(ui, true, label)
            .on_hover_text("Show or hide what this piece holds")
            .clicked()
        {
            match toggled.iter().position(|i| *i == index) {
                Some(at) => {
                    toggled.remove(at);
                }
                None => toggled.push(index),
            }
        }
        if shown {
            match &piece.content {
                Content::Text { text } => {
                    if !piece.caption.is_empty() {
                        ui.label(muted(piece.caption.clone()));
                    }
                    ui.label(text.as_str());
                }
                Content::Grid {
                    columns,
                    rows,
                    total_rows,
                } => {
                    let all = all_rows.contains(&index);
                    let shown = if all {
                        rows.len()
                    } else {
                        rows.len().min(PREVIEW_ROWS)
                    };
                    ui.horizontal(|ui| {
                        ui.label(muted(format!(
                            "{shown} of {total_rows} rows, {} columns{}",
                            columns.len(),
                            if rows.len() < *total_rows {
                                format!("; the first {} are kept", rows.len())
                            } else {
                                String::new()
                            }
                        )));
                        if !all
                            && rows.len() > PREVIEW_ROWS
                            && widgets::ghost(ui, true, "Show all kept rows").clicked()
                        {
                            all_rows.push(index);
                        }
                    });
                    ui.label(muted(
                        "Click a column name to sort the kept rows by it; click again to reverse.",
                    ));
                    let order = match sorted.get(&index) {
                        Some((column, largest_first)) => {
                            sorted_order(rows, *column, *largest_first)
                        }
                        None => (0..rows.len()).collect(),
                    };
                    let mut clicked = None;
                    ScrollArea::both()
                        .id_salt(("literature-grid-scroll", &page.key, index))
                        .max_height(420.0)
                        .show(ui, |ui| {
                            egui::Grid::new(("literature-grid", &page.key, index))
                                .striped(true)
                                .max_col_width(220.0)
                                .show(ui, |ui| {
                                    for (at, c) in columns.iter().enumerate() {
                                        let mark = match sorted.get(&index) {
                                            Some((col, true)) if *col == at => " (largest first)",
                                            Some((col, false)) if *col == at => " (smallest first)",
                                            _ => "",
                                        };
                                        let name = if c.is_empty() {
                                            "(unnamed)"
                                        } else {
                                            c.as_str()
                                        };
                                        let head = RichText::new(format!("{name}{mark}")).strong();
                                        if ui
                                            .add(egui::Label::new(head).sense(egui::Sense::click()))
                                            .on_hover_text("Sort by this column")
                                            .clicked()
                                        {
                                            clicked = Some(at);
                                        }
                                    }
                                    ui.end_row();
                                    for row in order.iter().take(shown).map(|i| &rows[*i]) {
                                        for cell in row {
                                            ui.add(egui::Label::new(cell.as_str()).truncate());
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                    if let Some(at) = clicked {
                        // First click: largest first. Again: reversed.
                        let next = match sorted.get(&index) {
                            Some((col, largest_first)) if *col == at => !largest_first,
                            _ => true,
                        };
                        sorted.insert(index, (at, next));
                    }
                }
                Content::Image { url, .. } => {
                    let bytes = images.entry(index).or_insert_with(|| {
                        fetcher(ws.cache_dir())
                            .ok()
                            .and_then(|f| dr_sources::pmc_oa::file_as_of(&f, url, page.fetched_on))
                            .map(|f| Arc::from(f.bytes))
                    });
                    match bytes {
                        Some(b) => {
                            let image =
                                egui::Image::from_bytes(format!("bytes://{url}"), b.clone())
                                    .alt_text(piece.label.clone())
                                    .max_width(ui.available_width().min(900.0))
                                    .corner_radius(4.0);
                            match image.load_for_size(ui.ctx(), ui.available_size()) {
                                Ok(egui::load::TexturePoll::Ready { .. }) => {
                                    ui.add(image);
                                }
                                Ok(egui::load::TexturePoll::Pending { .. }) => {
                                    ui.spinner();
                                }
                                Err(e) => {
                                    ui.label(muted(format!(
                                        "The image was fetched and cannot be drawn here: {e}"
                                    )));
                                }
                            }
                        }
                        None => {
                            ui.label(muted(format!(
                                "The image fetched on {} is no longer in the cache. Fetch the \
                                 paper again to see it.",
                                page.fetched_on
                            )));
                        }
                    }
                    ui.label(mono(url.clone()));
                }
            }
        }
        if let Some(r) = &piece.reading {
            ui.add_space(space::S1);
            ui.label(muted(format!(
                "Read by {} on {}.",
                r.reader,
                r.read_at.date_naive()
            )));
            if !r.describes.is_empty() {
                ui.label(r.describes.as_str());
            }
            if let Some(c) = &r.compound_column {
                ui.label(format!(
                    "Compounds are named in column “{}”: {} distinct names in the rows kept.",
                    c.column, c.distinct_names
                ));
            }
            if !r.result_columns.is_empty() {
                ui.label(format!(
                    "What was measured is in: {}.",
                    r.result_columns.join(", ")
                ));
            }
            for f in &r.findings {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(f.intervention.as_str()).strong());
                    badge(
                        ui,
                        f.effect.label(),
                        match f.effect {
                            dr_survey::Effect::Improved => Tone::Good,
                            dr_survey::Effect::Worsened => Tone::Bad,
                            _ => Tone::Neutral,
                        },
                    );
                    ui.label(format!("{} in {}", f.readout, f.system));
                    if !f.value.is_empty() {
                        ui.label(mono(f.value.clone()));
                    }
                });
                ui.label(muted(f.located.describe()));
            }
            if !r.dropped.is_empty() {
                ui.label(muted(format!(
                    "{} thing(s) the model returned were not kept, because the piece does not \
                     bear them out:",
                    r.dropped.len()
                )));
                for d in &r.dropped {
                    ui.label(muted(format!("– {d}")));
                }
            }
        }
    });
    read
}
