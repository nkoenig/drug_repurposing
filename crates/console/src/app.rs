//! The window: a top bar, the run history on the left, and the wizard, an
//! inspected run or a comparison in the centre (Halyard's left-rail and
//! top-bar shell, with its reduced 1100px reading column).

use crate::bg::Task;
use crate::compare::Comparison;
use crate::config::Config;
use crate::history::{self, RunSummary};
use crate::inspect::{InspectAction, Inspector};
use crate::theme::{self, Palette, radius, space};
use crate::widgets::{self, Tone, badge, muted};
use crate::wizard::{Wizard, WizardAction};
use crate::workspace::Workspace;
use egui::{CornerRadius, Frame, Margin, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder};

pub enum View {
    Wizard,
    Inspect(Box<Inspector>),
    Compare(Box<Comparison>),
    /// Sign in to a provider and choose the reader (`D-081`).
    Models,
    /// Read and review one paper (`D-081`).
    Papers,
    /// The data library: add, check and remove the files runs choose from.
    Data,
    /// A literature survey: papers found for a gene, and each paper's page.
    Literature,
}

struct ExportDialog {
    case_report_id: i64,
    file_name: String,
    lines: Vec<String>,
    csv: Option<String>,
    status: Option<String>,
}

pub struct ConsoleApp {
    pub config: Config,
    pub wizard: Wizard,
    pub history: Vec<RunSummary>,
    history_error: Option<String>,
    history_task: Option<Task<Result<Vec<RunSummary>, String>>>,
    pub filter: String,
    pub view: View,
    export: Option<ExportDialog>,
    notice: Option<(Tone, String)>,
    /// Whether to write the config file. Off in tests, which must not touch
    /// the user's real settings.
    persist: bool,
    theme_installed: bool,
    /// Signed-in model providers (`D-081`).
    pub accounts: crate::accounts::Accounts,
    /// A gold-set scoring, going or finished.
    pub scoring: Option<crate::score::ScoreRun>,
    /// The data library every run chooses its files from.
    pub library: dr_run::registry::DataLibrary,
    /// Why the library file could not be read, when it could not. Nothing
    /// is saved over an unreadable library.
    library_error: Option<String>,
    /// The Data screen, kept between visits.
    pub data: crate::data::DataScreen,
    /// The Papers screen, kept between visits.
    pub papers: crate::papers::PaperReview,
    /// The Literature screen, kept between visits.
    pub literature: crate::literature::LiteratureScreen,
    models: crate::models::ModelsState,
    /// The screen Models or Papers was opened from, for their Back button.
    back: Option<View>,
}

impl ConsoleApp {
    pub fn new(ctx: &egui::Context) -> Self {
        let config = Config::load();
        let mut app = Self::with_config(config, true);
        theme::install(ctx, app.config.theme_preference());
        app.theme_installed = true;
        if Config::path().is_none() {
            app.notice = Some((Tone::Warn, "This machine reports no configuration folder, so the workspace and theme are not remembered between launches.".into()));
        }
        app
    }

    /// An app over `config`. The theme is installed on the first frame, so a
    /// test harness that owns its own context gets it too.
    pub fn with_config(config: Config, persist: bool) -> Self {
        // A test never runs the machine's own command-line tools.
        let tools: std::sync::Arc<dyn crate::accounts::Tools> = if persist {
            std::sync::Arc::new(crate::accounts::SystemTools)
        } else {
            std::sync::Arc::new(crate::accounts::NoTools)
        };
        let accounts = crate::accounts::Accounts::new(tools);
        Self::with_accounts(config, persist, accounts)
    }

    /// An app over `config` with the given accounts.
    pub fn with_accounts(
        config: Config,
        persist: bool,
        accounts: crate::accounts::Accounts,
    ) -> Self {
        let mut wizard = Wizard::new(config.workspace.clone());
        wizard.evidence.reader = config.reader.clone();
        // A test keeps its library in memory; `set_library` gives it a file.
        let (library, library_error) = match persist
            .then(dr_run::registry::DataLibrary::default_path)
            .flatten()
        {
            Some(file) => match dr_run::registry::DataLibrary::open(file) {
                Ok(lib) => (lib, None),
                Err(e) => (Default::default(), Some(format!("{e:#}"))),
            },
            None => (Default::default(), None),
        };
        let mut app = Self {
            library,
            library_error,
            data: crate::data::DataScreen::default(),
            accounts,
            scoring: None,
            papers: crate::papers::PaperReview::default(),
            literature: crate::literature::LiteratureScreen::default(),
            models: crate::models::ModelsState::default(),
            back: None,
            config,
            wizard,
            history: Vec::new(),
            history_error: None,
            history_task: None,
            filter: String::new(),
            view: View::Wizard,
            export: None,
            notice: None,
            persist,
            theme_installed: false,
        };
        app.reload_history_now();
        app.library_changed(false);
        app
    }

    /// Use `library` as the data library, as a test or a fresh profile does.
    pub fn set_library(&mut self, library: dr_run::registry::DataLibrary) {
        self.library = library;
        self.library_error = None;
        self.library_changed(false);
    }

    /// Tell the wizard and the Data screen what the library now holds, and
    /// write it when `save` is set and it has a file.
    fn library_changed(&mut self, save: bool) {
        if save
            && !self.library.file().as_os_str().is_empty()
            && let Err(e) = self.library.save()
        {
            self.notice = Some((
                Tone::Warn,
                format!("The data library could not be saved: {e:#}"),
            ));
        }
        self.wizard.evidence.library = crate::wizard::LibraryChoice::all(&self.library);
        self.data.refresh(&self.library);
    }

    pub fn workspace(&self) -> Option<Workspace> {
        self.wizard
            .workspace
            .clone()
            .or_else(|| self.config.workspace.clone().map(Workspace::new))
    }

    fn save_config(&mut self) {
        if self.persist
            && let Err(e) = self.config.save()
        {
            self.notice = Some((Tone::Warn, format!("Settings could not be saved: {e}")));
        }
    }

    /// Read the history synchronously: a store read takes milliseconds, and
    /// the list must be current the moment a run ends.
    pub fn reload_history_now(&mut self) {
        let Some(ws) = self.workspace() else {
            self.history.clear();
            return;
        };
        match crate::bg::block_on(history::load(&ws.store_path())) {
            Ok(h) => {
                self.history = h;
                self.history_error = None;
            }
            Err(e) => self.history_error = Some(e),
        }
    }

    fn reload_history(&mut self, ctx: &egui::Context) {
        if let Some(ws) = self.workspace() {
            let path = ws.store_path();
            self.history_task = Some(Task::spawn(ctx, move || async move {
                history::load(&path).await
            }));
        }
    }

    pub fn open_run(&mut self, run_id: i64) {
        let (Some(ws), Some(run)) = (
            self.workspace(),
            self.history
                .iter()
                .find(|r| r.row.run_id == run_id)
                .cloned(),
        ) else {
            self.notice = Some((
                Tone::Warn,
                format!("Run {run_id} is not in this workspace's history."),
            ));
            return;
        };
        self.view = View::Inspect(Box::new(Inspector::open(run, &ws.store_path())));
    }

    pub fn view_is_inspect(&self) -> bool {
        matches!(self.view, View::Inspect(_))
    }

    /// Open the comparison of two recorded runs.
    pub fn compare_runs(&mut self, a: i64, b: i64) {
        let Some(ws) = self.workspace() else { return };
        let find = |id: i64| self.history.iter().find(|r| r.row.run_id == id).cloned();
        if let (Some(ra), Some(rb)) = (find(a), find(b)) {
            self.view = View::Compare(Box::new(Comparison::open(ra, rb, &ws.store_path())));
        }
    }

    /// Everything inside the window; the eframe `App` calls this, and tests
    /// drive it directly.
    pub fn show(&mut self, ui: &mut Ui) {
        self.accounts.poll(ui.ctx());
        self.papers.poll(self.workspace().as_ref());
        if let Some(s) = &mut self.scoring {
            s.pump();
            if s.is_running() {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        self.wizard.evidence.reader_tool = self
            .wizard
            .evidence
            .reader
            .as_ref()
            .and_then(|r| self.accounts.get(r.provider))
            .and_then(|a| a.bin.clone());
        // The wizard learns whether its reader's tool is signed in.
        self.wizard.evidence.reader_signed_in = self
            .wizard
            .evidence
            .reader
            .as_ref()
            .is_some_and(|r| self.accounts.is_signed_in(r.provider));
        if self.theme_installed {
            let visible = matches!(self.view, View::Wizard);
            for a in self.wizard.poll(ui.ctx(), visible) {
                self.wizard_action(a, ui.ctx());
            }
        }
        if !self.theme_installed {
            // The fonts and styles take effect from the next frame, so this
            // one is skipped rather than drawn half-themed.
            theme::install(ui.ctx(), self.config.theme_preference());
            self.theme_installed = true;
            ui.ctx().request_repaint();
            return;
        }
        if let Some(t) = &mut self.history_task
            && let Some(r) = t.take()
        {
            match r {
                Ok(h) => {
                    self.history = h;
                    self.history_error = None;
                }
                Err(e) => self.history_error = Some(e),
            }
            self.history_task = None;
        }
        let p = Palette::current(ui.ctx());
        egui::Panel::top("top-bar")
            .exact_size(56.0)
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::symmetric(space::S4 as i8, 0)),
            )
            .show(ui, |ui| self.top_bar(ui));
        egui::Panel::left("history")
            .resizable(true)
            .default_size(300.0)
            .size_range(240.0..=460.0)
            .frame(
                Frame::new()
                    .fill(p.surface2)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::same(space::S3 as i8)),
            )
            .show(ui, |ui| self.history_panel(ui));
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin {
                left: 40,
                right: 40,
                top: 28,
                bottom: 16,
            }))
            .show(ui, |ui| {
                // Halyard's reduced reading width, as a cap: `set_max_width`
                // also widens a narrower column, past the window's edge.
                let w = ui.available_width().min(1100.0);
                ui.set_max_width(w);
                if let Some((tone, msg)) = self.notice.clone() {
                    widgets::callout(ui, tone, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(msg.as_str());
                            if widgets::ghost(ui, true, "Dismiss")
                                .on_hover_text("Hide this message")
                                .clicked()
                            {
                                self.notice = None;
                            }
                        });
                    });
                    ui.add_space(space::S3);
                }
                self.central(ui);
            });
        self.export_dialog(ui.ctx());
        crate::help::show(ui.ctx());
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let p = Palette::current(ui.ctx());
        ui.horizontal_centered(|ui| {
            brand_mark(ui, 22.0);
            ui.label(
                RichText::new("Evidence Console")
                    .family(theme::sans_semibold())
                    .size(16.0)
                    .color(p.fg),
            );
            if let Some(ws) = self.workspace() {
                ui.add_space(space::S4);
                ui.label(widgets::mono(ws.root.display().to_string()).color(p.fg_muted));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::ghost(ui, true, "Models")
                    .on_hover_text("Sign in and choose the model that reads papers")
                    .clicked()
                {
                    self.show_screen(View::Models);
                }
                if widgets::ghost(ui, true, "Data")
                    .on_hover_text("The files you have given the app, and adding more")
                    .clicked()
                {
                    self.show_screen(View::Data);
                }
                if widgets::ghost(ui, true, "Literature")
                    .on_hover_text("Survey what has been published on a gene, paper by paper")
                    .clicked()
                {
                    self.show_screen(View::Literature);
                }
                if widgets::ghost(ui, true, "Papers")
                    .on_hover_text("Read and review one paper with the chosen model")
                    .clicked()
                {
                    self.open_papers();
                }
                // The theme on screen, whether chosen or the system's.
                let on_screen = crate::config::ThemeChoice::of(ui.ctx().theme());
                let label = match on_screen {
                    crate::config::ThemeChoice::Dark => "Light theme",
                    crate::config::ThemeChoice::Light => "Dark theme",
                };
                if widgets::ghost(ui, true, label)
                    .on_hover_text("Switch between light and dark")
                    .clicked()
                {
                    let chosen = on_screen.toggled();
                    self.config.theme = Some(chosen);
                    ui.ctx().set_theme(chosen.egui());
                    self.save_config();
                }
            });
        });
    }

    fn history_panel(&mut self, ui: &mut Ui) {
        let p = Palette::current(ui.ctx());
        let new_run = matches!(self.view, View::Wizard);
        let r = ui
            .add_sized(
                [ui.available_width(), 36.0],
                egui::Button::new(
                    RichText::new("+  New run")
                        .family(theme::sans_medium())
                        .color(p.accent),
                )
                .fill(if new_run {
                    p.accent_soft
                } else {
                    egui::Color32::TRANSPARENT
                })
                .stroke(Stroke::new(1.0, p.accent))
                .corner_radius(CornerRadius::same(radius::MD)),
            )
            .on_hover_text("Set up a new run; runs in progress keep going");
        if r.clicked() {
            // Setup in progress is shown as it was left; a run on screen,
            // going or ended, gives way to a fresh setup and keeps going.
            if matches!(
                self.wizard.step,
                crate::wizard::Step::Run | crate::wizard::Step::Results
            ) {
                self.wizard.restart();
            }
            self.view = View::Wizard;
        }
        // A run in progress is not in the store's list until it ends, so each
        // one is shown here, and clicking it shows its progress.
        let mut watch = None;
        for run in self.wizard.running() {
            ui.add_space(space::S2);
            let r = ui
                .add_sized(
                    [ui.available_width(), 30.0],
                    egui::Button::new(
                        RichText::new(format!(
                            "Running {} · {:.0}s",
                            run.case_id,
                            run.handle.elapsed().as_secs_f32()
                        ))
                        .color(p.warning),
                    )
                    .fill(p.warning_soft)
                    .corner_radius(CornerRadius::same(radius::MD)),
                )
                .on_hover_text("Show this run's progress");
            if r.clicked() {
                watch = Some(run.id);
            }
        }
        if self.wizard.is_running() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
        }
        if let Some(id) = watch {
            self.wizard.watch(id);
            self.view = View::Wizard;
        }
        ui.add_space(space::S2);
        ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text("filter: case, gene, arm…")
                .desired_width(f32::INFINITY),
        )
        .on_hover_text("Show only runs matching a case, gene or arm");
        ui.add_space(space::S2);
        if let Some(e) = &self.history_error {
            widgets::callout(ui, Tone::Bad, |ui| {
                ui.label(format!("The evidence store could not be read: {e}"));
            });
        }
        if self.workspace().is_none() {
            ui.label(muted("Choose a workspace to see its past runs."));
            return;
        }
        if self.history.is_empty() && self.history_error.is_none() {
            ui.label(muted(
                "No runs recorded yet. Every run the wizard makes appears here.",
            ));
            return;
        }
        let today = chrono::Local::now().date_naive();
        let selected = match &self.view {
            View::Inspect(i) => Some(i.run.row.run_id),
            _ => None,
        };
        let mut open = None;
        let filtered: Vec<&RunSummary> = self
            .history
            .iter()
            .filter(|r| r.matches(&self.filter))
            .collect();
        if filtered.is_empty() {
            ui.label(muted("No run matches that filter."));
        }
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (day, runs) in history::by_day(filtered) {
                    ui.add_space(space::S2);
                    widgets::section(ui, &history::day_heading(day, today));
                    for run in runs {
                        if history_row(ui, run, selected == Some(run.row.run_id))
                            .on_hover_text("Open this run in the inspector")
                            .clicked()
                        {
                            open = Some(run.row.run_id);
                        }
                    }
                }
            });
        if let Some(id) = open {
            self.open_run(id);
        }
    }

    fn central(&mut self, ui: &mut Ui) {
        let store = self.workspace().map(|w| w.store_path());
        if matches!(
            self.view,
            View::Models | View::Papers | View::Data | View::Literature
        ) {
            if widgets::ghost(ui, true, &self.back_label())
                .on_hover_text("Return to the screen you came from")
                .clicked()
            {
                self.go_back();
                return;
            }
            ui.add_space(space::S2);
        }
        match &mut self.view {
            View::Wizard => {
                if let Some(a) = self.wizard.show(ui) {
                    self.wizard_action(a, ui.ctx());
                }
            }
            View::Inspect(insp) => {
                let Some(store) = store else { return };
                if let Some(a) = insp.show(ui, &store, &self.history) {
                    self.inspect_action(a);
                }
            }
            View::Compare(c) => c.show(ui),
            View::Models => {
                let ws = self.workspace();
                let a = crate::models::show(
                    ui,
                    &mut self.models,
                    &mut self.accounts,
                    self.config.reader.as_ref(),
                    ws.as_ref(),
                    &mut self.scoring,
                );
                if let Some(r) = a.chose {
                    self.choose_reader(r);
                }
                if a.score {
                    self.start_scoring(ui.ctx());
                }
            }
            View::Data => {
                if let Some(e) = &self.library_error {
                    widgets::callout(ui, Tone::Bad, |ui| {
                        ui.label(format!(
                            "Your data library could not be read, so it is shown empty and \
                             nothing will be saved over it: {e}"
                        ));
                    });
                }
                // `dr data` may have changed the library while this app
                // was open; show what is there now.
                if self.library.stale()
                    && let Ok(lib) = dr_run::registry::DataLibrary::open(self.library.file())
                {
                    self.library = lib;
                    self.library_changed(false);
                }
                self.data.reader = self.config.reader.clone();
                if self.data.show(ui, &mut self.library) {
                    self.library_changed(self.library_error.is_none());
                }
            }
            View::Literature => {
                let ws = self.workspace();
                let reader = self.config.reader.clone();
                let signed_in = reader
                    .as_ref()
                    .is_some_and(|r| self.accounts.is_signed_in(r.provider));
                self.literature.tool = reader
                    .as_ref()
                    .and_then(|r| self.accounts.get(r.provider))
                    .and_then(|a| a.bin.clone());
                if self
                    .literature
                    .show(ui, ws.as_ref(), reader.as_ref(), signed_in)
                {
                    self.show_screen(View::Models);
                }
            }
            View::Papers => {
                let ws = self.workspace();
                let reader = self.config.reader.clone();
                let signed_in = reader
                    .as_ref()
                    .is_some_and(|r| self.accounts.is_signed_in(r.provider));
                if self
                    .papers
                    .show(ui, ws.as_ref(), reader.as_ref(), signed_in)
                {
                    self.show_screen(View::Models);
                }
            }
        }
    }

    /// Show Models or Papers, remembering the screen they were opened from.
    /// Pressing the screen's own button again goes back.
    pub fn show_screen(&mut self, to: View) {
        let same = matches!(
            (&self.view, &to),
            (View::Models, View::Models)
                | (View::Papers, View::Papers)
                | (View::Data, View::Data)
                | (View::Literature, View::Literature)
        );
        if same {
            self.go_back();
        } else if matches!(
            self.view,
            View::Models | View::Papers | View::Data | View::Literature
        ) {
            self.view = to;
        } else {
            self.back = Some(std::mem::replace(&mut self.view, to));
        }
    }

    /// Return from Models or Papers to the screen they were opened from.
    pub fn go_back(&mut self) {
        self.view = self.back.take().unwrap_or(View::Wizard);
    }

    fn back_label(&self) -> String {
        match &self.back {
            Some(View::Inspect(i)) => format!("Back to run {}", i.run.row.run_id),
            Some(View::Compare(_)) => "Back to the comparison".into(),
            _ => "Back to the run wizard".into(),
        }
    }

    /// Make `reader` the model that reads papers, here and in the wizard.
    pub fn choose_reader(&mut self, reader: dr_sources::reader::ReaderModel) {
        self.wizard.evidence.reader = Some(reader.clone());
        self.config.reader = Some(reader);
        self.save_config();
    }

    /// Score the chosen reader on the workspace's gold set.
    pub fn start_scoring(&mut self, ctx: &egui::Context) {
        let (Some(ws), Some(reader)) = (self.workspace(), self.config.reader.clone()) else {
            return;
        };
        match crate::score::ScoreRun::start(&ws, reader, ctx.clone()) {
            Ok(s) => self.scoring = Some(s),
            Err(e) => self.notice = Some((Tone::Bad, format!("Scoring could not start: {e}"))),
        }
    }

    /// Show the Papers screen, offering the papers the run on screen cites.
    pub fn open_papers(&mut self) {
        if let (View::Inspect(insp), Some(ws)) = (&self.view, self.workspace()) {
            let run = insp.run.row.run_id;
            let cited = crate::bg::block_on(async {
                dr_store::EvidenceStore::open_existing(ws.store_path())
                    .await?
                    .cited_pmids(dr_store::RunId(run))
                    .await
            });
            match cited {
                Ok(p) => self.papers.cited = Some((run, p)),
                Err(e) => {
                    self.notice = Some((
                        Tone::Warn,
                        format!("Run {run}'s papers could not be listed: {e}"),
                    ))
                }
            }
        }
        self.show_screen(View::Papers);
    }

    fn wizard_action(&mut self, a: WizardAction, ctx: &egui::Context) {
        match a {
            WizardAction::WorkspaceChosen(root) => {
                self.config.workspace = Some(root);
                self.save_config();
                self.reload_history(ctx);
            }
            WizardAction::RunEnded { notice, .. } => {
                self.reload_history_now();
                // Runs end independently, so a second ending joins the
                // notice rather than hiding the first; a failure keeps the
                // notice red.
                self.notice = match (self.notice.take(), notice) {
                    (Some((t0, m0)), Some((t1, m1))) => Some((
                        if t0 == Tone::Bad || t1 == Tone::Bad {
                            Tone::Bad
                        } else {
                            t1
                        },
                        format!("{m0} {m1}"),
                    )),
                    (old, new) => new.or(old),
                };
            }
            WizardAction::OpenModels => self.show_screen(View::Models),
            WizardAction::OpenRun(id) => {
                self.reload_history_now();
                self.open_run(id);
            }
            WizardAction::ComparePrevious { run_id, case_id } => {
                self.reload_history_now();
                let previous = self
                    .history
                    .iter()
                    .filter(|r| {
                        r.row.run_id < run_id && r.cases.iter().any(|c| c.case_id == case_id)
                    })
                    .map(|r| r.row.run_id)
                    .max();
                match previous {
                    Some(prev) => self.compare_runs(prev, run_id),
                    None => {
                        self.notice = Some((
                            Tone::Neutral,
                            format!(
                                "There is no earlier run of {case_id} in this workspace to compare with."
                            ),
                        ))
                    }
                }
            }
        }
    }

    fn inspect_action(&mut self, a: InspectAction) {
        let View::Inspect(insp) = &self.view else {
            return;
        };
        match a {
            InspectAction::CompareWith(other) => {
                let this = insp.run.row.run_id;
                self.compare_runs(other.0.min(this), other.0.max(this));
            }
            InspectAction::OpenSurvey(slug) => {
                if let Some(ws) = self.workspace() {
                    self.literature.open_survey(&ws, &slug);
                }
                self.show_screen(View::Literature);
            }
            InspectAction::RunAgain => {
                let (Some(ws), Some(view)) = (self.workspace(), insp.view()) else {
                    return;
                };
                let crate::history::Inputs::Recorded(spec) = &insp.run.inputs else {
                    return;
                };
                let (spec, case) = (spec.as_ref().clone(), view.report.case.clone());
                match self.wizard.prefill(&spec, &case, &ws) {
                    Ok(()) => {
                        // A run that did not read papers names no reader;
                        // the one chosen under Models stays chosen.
                        if self.wizard.evidence.reader.is_none() {
                            self.wizard.evidence.reader = self.config.reader.clone();
                        }
                        self.view = View::Wizard;
                    }
                    Err(e) => self.notice = Some((Tone::Bad, e)),
                }
            }
            InspectAction::Export { case_report_id } => {
                let Some(view) = insp.view() else { return };
                let file_name = format!(
                    "{}-run{}-candidates.csv",
                    view.report.case.case_id, insp.run.row.run_id
                );
                self.export = Some(ExportDialog {
                    case_report_id,
                    lines: crate::export::csv_disclosure(&view.report, &file_name),
                    csv: Some(crate::export::candidates_csv(&view.report)),
                    file_name,
                    status: None,
                });
            }
        }
    }

    fn export_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.export else { return };
        let mut close = false;
        egui::Modal::new(egui::Id::unique(("export", d.case_report_id))).show(ctx, |ui| {
            ui.set_width(520.0);
            widgets::title(ui, "Before you export");
            ui.label("What this file says about the person the case is about:");
            ui.add_space(space::S2);
            for l in &d.lines {
                ui.label(format!("• {l}"));
            }
            ui.add_space(space::S2);
            ui.label(muted("Who may read a stored run is not decided yet (OQ-32). Share it only inside the research team."));
            if let Some(s) = &d.status {
                ui.label(s.as_str());
            }
            ui.add_space(space::S3);
            ui.horizontal(|ui| {
                let can = d.csv.is_some();
                if widgets::primary(ui, can, "I understand. Save CSV…")
                    .on_hover_text("Choose where to save the candidate rows")
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new().set_file_name(&d.file_name).save_file() {
                        match std::fs::write(&path, d.csv.as_deref().unwrap_or_default()) {
                            Ok(()) => {
                                d.status = Some(format!("Saved to {}", path.display()));
                            }
                            Err(e) => d.status = Some(format!("Could not save: {e}")),
                        }
                    }
                if widgets::ghost(ui, true, "Close")
                    .on_hover_text("Close without saving")
                    .clicked()
                {
                    close = true;
                }
            });
        });
        if close {
            self.export = None;
        }
    }
}

impl eframe::App for ConsoleApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

/// One history row: case, time, arm and verdict, as a single click target.
fn history_row(ui: &mut Ui, run: &RunSummary, selected: bool) -> egui::Response {
    let p = Palette::current(ui.ctx());
    let label = format!(
        "{} {} {} {}",
        run.title(),
        run.time(),
        run.arm_label(),
        run.verdict().label()
    );
    let inner = ui.scope_builder(UiBuilder::new().sense(Sense::click()), |ui| {
        let hovered = ui.response().hovered();
        Frame::new()
            .fill(if selected {
                p.surface3
            } else if hovered {
                p.surface
            } else {
                egui::Color32::TRANSPARENT
            })
            .stroke(Stroke::new(
                1.0,
                if selected {
                    p.border_strong
                } else {
                    egui::Color32::TRANSPARENT
                },
            ))
            .corner_radius(CornerRadius::same(radius::MD))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(run.title())
                            .family(theme::sans_medium())
                            .color(p.fg),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(widgets::mono(run.time()).color(p.fg_dim));
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    badge(
                        ui,
                        run.arm_label(),
                        if run.is_blind_test() {
                            Tone::Warn
                        } else {
                            Tone::Neutral
                        },
                    );
                    let v = run.verdict();
                    badge(ui, v.label(), v.tone());
                });
            });
    });
    let r = inner.response;
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    r.on_hover_text(format!(
        "Run {} · cache {}",
        run.row.run_id, run.row.cache_date
    ))
}

/// The app's mark in the top bar: the four slots, filled.
fn brand_mark(ui: &mut Ui, size: f32) {
    let p = Palette::current(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    let tile = size * 0.42;
    let gap = size * 0.16;
    for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let min = rect.min + egui::vec2(i * (tile + gap), j * (tile + gap));
        ui.painter().rect_filled(
            egui::Rect::from_min_size(min, egui::vec2(tile, tile)),
            CornerRadius::same(2),
            p.accent_bg,
        );
    }
}
