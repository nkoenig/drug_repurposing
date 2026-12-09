//! The run wizard: Workspace → Case → Evidence → Review → Run → Results.
//!
//! Each step states what keeps Next disabled, and nothing has a silent
//! default. The command line's `D-028` happened when a second entry point
//! defaulted `--structures` away; this is a third entry point, so every
//! optional input is an explicit choice and the review step shows the exact
//! `dr` command the run is equivalent to.

use crate::bg::Task;
use crate::inspect::{self, CaseView};
use crate::runner::{Outcome, RunHandle};
use crate::theme::{Palette, space};
use crate::widgets::{self, Tone, badge, card, kv, mono, muted, section, title};
use crate::workspace::{CaseFile, Workspace, WorkspaceCheck};
use dr_core::tissue::{Classified, classify};
use dr_layer1::{BiologicalSex, CaseInput, MolecularConsequence, Zygosity};
use dr_layer3::RunStage;
use dr_run::{EvidenceArm, InputSpec, ResolvedGene};
use dr_sources::Fetcher;
use dr_sources::cache::Cache;
use dr_sources::reader::ReaderModel;
use egui::{RichText, ScrollArea, TextEdit, Ui};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Workspace,
    Case,
    Evidence,
    Review,
    Run,
    Results,
}

impl Step {
    pub const ALL: [Step; 6] = [
        Step::Workspace,
        Step::Case,
        Step::Evidence,
        Step::Review,
        Step::Run,
        Step::Results,
    ];
    pub fn number(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap() + 1
    }
    pub fn label(self) -> &'static str {
        match self {
            Step::Workspace => "Workspace",
            Step::Case => "Case",
            Step::Evidence => "Evidence",
            Step::Review => "Review",
            Step::Run => "Run",
            Step::Results => "Results",
        }
    }
}

/// What the wizard asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum WizardAction {
    WorkspaceChosen(PathBuf),
    /// A run ended (finished, failed or cancelled): reload the history.
    /// `notice` says how it ended when it was not the run on screen.
    RunEnded {
        run_id: Option<i64>,
        notice: Option<(Tone, String)>,
    },
    OpenRun(i64),
    /// Show the Models screen, to sign in or choose a reader.
    OpenModels,
    ComparePrevious {
        run_id: i64,
        case_id: String,
    },
}

// ---------------------------------------------------------------- case step

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseSource {
    Saved,
    New,
}

pub enum GeneState {
    NotAsked,
    Resolving(String, Task<Result<ResolvedGene, String>>),
    Resolved(String, ResolvedGene),
    Failed(String, String),
}

/// A new case, as typed. The consequence and zygosity start unchosen: the
/// variant gate reads both, and a default would be a claim about a patient.
#[derive(Debug, Clone, Default)]
pub struct CaseForm {
    pub case_id: String,
    pub disease_name: String,
    pub gene_symbol: String,
    pub variant_hgvs: String,
    pub consequence: Option<MolecularConsequence>,
    pub zygosity: Option<Zygosity>,
    pub sex: Option<BiologicalSex>,
    pub tissues: String,
    pub hpo: String,
    pub age_at_onset: String,
    pub prior_treatments: String,
    pub medications: String,
}

fn list(s: &str) -> Vec<String> {
    s.split([',', '\n'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

impl CaseForm {
    pub fn build(&self) -> Result<CaseInput, Vec<String>> {
        let mut problems = Vec::new();
        let id = self.case_id.trim();
        if id.is_empty() {
            problems.push("Give the case an id.".to_string());
        } else if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            problems.push(
                "A case id may use letters, digits, '-' and '_' only (it becomes a file name)."
                    .into(),
            );
        }
        if self.disease_name.trim().is_empty() {
            problems.push("Name the disease.".into());
        }
        if self.gene_symbol.trim().is_empty() {
            problems.push("Enter the disease gene's symbol.".into());
        }
        if self.consequence.is_none() {
            problems.push("Choose the variant's molecular consequence.".into());
        }
        if self.zygosity.is_none() {
            problems.push("Choose the zygosity.".into());
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        let opt = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        Ok(CaseInput {
            case_id: id.to_string(),
            disease_name: self.disease_name.trim().to_string(),
            disease_id: None,
            gene_symbol: self.gene_symbol.trim().to_string(),
            variant_hgvs: opt(&self.variant_hgvs),
            consequence: self.consequence.expect("checked above"),
            zygosity: self.zygosity.expect("checked above"),
            sex: self.sex,
            target_tissues: list(&self.tissues),
            phenotypes_hpo: list(&self.hpo),
            current_medications_rxnorm: list(&self.medications),
            age_at_onset: opt(&self.age_at_onset),
            prior_treatments: list(&self.prior_treatments),
        })
    }
}

pub struct CaseStep {
    pub source: CaseSource,
    pub files: Vec<CaseFile>,
    pub selected: Option<usize>,
    loaded: Option<Result<CaseInput, String>>,
    pub form: CaseForm,
    pub gene: GeneState,
    /// Patient fields are masked on screen until revealed.
    pub reveal: bool,
    saved_note: Option<String>,
    /// The private case file this session saved, which it may update.
    saved_path: Option<PathBuf>,
}

impl Default for CaseStep {
    fn default() -> Self {
        Self {
            source: CaseSource::Saved,
            files: Vec::new(),
            selected: None,
            loaded: None,
            form: CaseForm::default(),
            gene: GeneState::NotAsked,
            reveal: false,
            saved_note: None,
            saved_path: None,
        }
    }
}

impl CaseStep {
    /// The case the run will use, if the step holds a valid one.
    pub fn case(&self) -> Option<CaseInput> {
        match self.source {
            CaseSource::Saved => self.loaded.as_ref().and_then(|r| r.as_ref().ok()).cloned(),
            CaseSource::New => self.form.build().ok(),
        }
    }

    /// Choose the `i`th case file, as the case picker does.
    pub fn select_for_test(&mut self, i: usize) {
        self.select(i);
    }

    fn select(&mut self, i: usize) {
        self.selected = Some(i);
        self.loaded = self.files.get(i).map(|f| {
            CaseInput::from_yaml_file(&f.path).map_err(|e| format!("{}: {e}", f.path.display()))
        });
    }

    pub fn resolved_gene(&self) -> Option<&ResolvedGene> {
        let symbol = self.case()?.gene_symbol;
        match &self.gene {
            GeneState::Resolved(s, g) if *s == symbol => Some(g),
            _ => None,
        }
    }

    fn lookup(&mut self, ctx: &egui::Context, ws: &Workspace) {
        let Some(case) = self.case() else { return };
        let symbol = case.gene_symbol.clone();
        let cache = ws.cache_dir();
        let s2 = symbol.clone();
        self.gene = GeneState::Resolving(
            symbol,
            Task::spawn(ctx, move || async move {
                let f = Fetcher::new(Cache::new(cache)).map_err(|e| e.to_string())?;
                dr_run::resolve_gene(&f, &s2)
                    .await
                    .map_err(|e| format!("{e:#}"))
            }),
        );
    }

    /// A saved case is looked up as soon as it is chosen; a typed one when
    /// the user asks, so a lookup is not fired for every keystroke.
    fn ensure_lookup(&mut self, ctx: &egui::Context, ws: &Workspace) {
        if let GeneState::Resolving(s, task) = &mut self.gene {
            if let Some(r) = task.take() {
                self.gene = match r {
                    Ok(g) => GeneState::Resolved(s.clone(), g),
                    Err(e) => GeneState::Failed(s.clone(), e),
                };
            }
            return;
        }
        if self.source == CaseSource::Saved {
            let Some(case) = self.case() else { return };
            let current = match &self.gene {
                GeneState::Resolved(s, _) | GeneState::Failed(s, _) => Some(s.as_str()),
                _ => None,
            };
            if current != Some(case.gene_symbol.as_str()) {
                self.lookup(ctx, ws);
            }
        }
    }

    /// Why Next is disabled, or `None` when it is not.
    pub fn blocks(&self) -> Option<String> {
        let case = match self.source {
            CaseSource::Saved => match &self.loaded {
                None => return Some("Choose a case file.".into()),
                Some(Err(e)) => return Some(format!("That case file cannot be read: {e}")),
                Some(Ok(c)) => c.clone(),
            },
            CaseSource::New => match self.form.build() {
                Ok(c) => c,
                Err(p) => return Some(p.join(" ")),
            },
        };
        if self.resolved_gene().is_none() {
            return Some(match &self.gene {
                GeneState::Resolving(..) => "Looking up the gene in HGNC…".into(),
                GeneState::Failed(_, e) => format!("The gene did not resolve: {e}"),
                _ => format!(
                    "Look up {} in HGNC first: a symbol is never the identity.",
                    case.gene_symbol
                ),
            });
        }
        let unknown: Vec<&String> = case
            .target_tissues
            .iter()
            .filter(|t| !matches!(classify(t), Classified::Known(_)))
            .collect();
        if !unknown.is_empty() {
            return Some(format!(
                "Not a recognised tissue: {}. An unrecognised tissue never matches evidence, so it would block Slot 3 without saying so.",
                unknown
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        None
    }
}

// ------------------------------------------------------------ evidence step

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Unset,
    Use,
    Skip,
}

#[derive(Debug, Clone)]
pub struct InputRow {
    pub choice: Choice,
    pub path: String,
}

impl InputRow {
    fn new(path: &str) -> Self {
        Self {
            choice: Choice::Unset,
            path: path.into(),
        }
    }
    fn chosen(choice: Choice, path: Option<&Path>, fallback: &str) -> Self {
        Self {
            choice,
            path: path
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| fallback.into()),
        }
    }
    fn value(&self) -> Option<PathBuf> {
        (self.choice == Choice::Use && !self.path.trim().is_empty())
            .then(|| PathBuf::from(self.path.trim()))
    }
}

/// A data library entry a run can be given, as the wizard offers it.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryChoice {
    pub name: String,
    pub summary: String,
    pub on_trial: bool,
    /// Whether the file is where it was added and unchanged.
    pub ready: bool,
    pub source: dr_run::library::SourceRef,
}

impl LibraryChoice {
    /// The usable entries of `library`, in the order they were added.
    pub fn all(library: &dr_run::registry::DataLibrary) -> Vec<Self> {
        library
            .entries
            .iter()
            .filter_map(|e| {
                Some(Self {
                    name: e.name.clone(),
                    summary: e.summary.clone(),
                    on_trial: e.on_trial,
                    ready: e.status() == dr_run::registry::Status::Ready,
                    source: e.source_ref()?,
                })
            })
            .collect()
    }
}

pub struct EvidenceStep {
    pub arm: EvidenceArm,
    /// What the data library offers. Set by the app.
    pub library: Vec<LibraryChoice>,
    pub structures: InputRow,
    pub redundancy: InputRow,
    pub ema: InputRow,
    pub cells: InputRow,
    /// The L1000 gene index.
    pub genes: InputRow,
    /// Compound-measurement sources given to the run, beside the project's
    /// own: library entries ticked here, and a repeated run's recorded ones.
    pub measurements: Vec<dr_run::library::SourceRef>,
    pub threshold: String,
    pub weights: InputRow,
    pub max_targets: usize,
    pub sigcom_limit: usize,
    /// Whether a model reads papers for this run (`D-081`). Unset until
    /// chosen, like every optional input.
    pub reading: Choice,
    /// The model that reads: the one chosen under Models, or a recorded
    /// run's when it is repeated.
    pub reader: Option<ReaderModel>,
    /// Whether that reader's provider is signed in. Set by the app.
    pub reader_signed_in: bool,
    /// The trust score a repeated run read under, as recorded with it.
    pub repeated_trust: Option<dr_layer2::extract::ReadingTrustScore>,
    /// Sentences put to the model per paper.
    pub reading_max: usize,
    /// Whether the run surveys the literature on the case's gene (`D-084`).
    /// Unset until chosen, like every optional input.
    pub survey: Choice,
    /// Papers whose files the survey fetches.
    pub survey_fetch: usize,
    /// Fetched papers the chosen model reads; 0 reads none.
    pub survey_read: usize,
    /// The disease-model route's replication rule; 0 is "not set".
    pub survey_min_papers: usize,
    /// The bar a survey reader's score must clear, as a percentage; empty
    /// is "no bar", and then readings fill nothing.
    pub survey_bar: String,
    /// The findings that score must be over.
    pub survey_min_proposed: usize,
    /// Where the reader's signed-in tool is. Set by the app.
    pub reader_tool: Option<PathBuf>,
}

impl Default for EvidenceStep {
    fn default() -> Self {
        Self {
            // The ordinary run holds every measurement the project has. The
            // blind test is offered as a test, named for what it checks.
            arm: EvidenceArm::AllHeld,
            structures: InputRow::new(".dr-console/structures"),
            library: Vec::new(),
            redundancy: InputRow::new(""),
            ema: InputRow::new(""),
            cells: InputRow::new(""),
            genes: InputRow::new(""),
            measurements: Vec::new(),
            threshold: String::new(),
            weights: InputRow {
                choice: Choice::Skip,
                path: String::new(),
            },
            max_targets: dr_run::DEFAULT_MAX_TARGETS,
            sigcom_limit: dr_run::DEFAULT_SIGCOM_LIMIT,
            reading: Choice::Unset,
            reader: None,
            reader_signed_in: false,
            repeated_trust: None,
            reading_max: dr_run::DEFAULT_EXTRACT_MAX_STATEMENTS,
            survey: Choice::Unset,
            survey_fetch: dr_run::SurveySpec::DEFAULT_FETCH_TOP,
            survey_read: 0,
            survey_min_papers: 0,
            survey_bar: String::new(),
            survey_min_proposed: 10,
            reader_tool: None,
        }
    }
}

impl EvidenceStep {
    pub fn from_spec(spec: &InputSpec) -> Self {
        use dr_run::library::Role;
        let pick = |p: Option<&Path>| {
            if p.is_some() {
                Choice::Use
            } else {
                Choice::Skip
            }
        };
        let row = |role: Role, fallback: &str| {
            InputRow::chosen(pick(spec.path_of(role)), spec.path_of(role), fallback)
        };
        Self {
            arm: spec.evidence,
            structures: InputRow::chosen(
                pick(spec.structures.as_deref()),
                spec.structures.as_deref(),
                ".dr-console/structures",
            ),
            library: Vec::new(),
            redundancy: row(Role::ParalogScreen, ""),
            ema: row(Role::NonUsApprovals, ""),
            cells: row(Role::CellLineRegister, ""),
            genes: row(Role::L1000GeneIndex, ""),
            measurements: spec
                .sources_in(Role::CompoundMeasurements)
                .cloned()
                .collect(),
            threshold: spec
                .transfer_threshold
                .map(|t| t.to_string())
                .unwrap_or_default(),
            weights: row(Role::Weights, ""),
            max_targets: spec.max_targets,
            sigcom_limit: spec.sigcom_limit,
            reading: if spec.extract {
                Choice::Use
            } else {
                Choice::Skip
            },
            reader: spec.reader(),
            reader_signed_in: false,
            repeated_trust: spec.reader_trust_score.clone(),
            reading_max: spec
                .extract_max_statements
                .unwrap_or(dr_run::DEFAULT_EXTRACT_MAX_STATEMENTS),
            survey: if spec.survey.is_some() {
                Choice::Use
            } else {
                Choice::Skip
            },
            survey_fetch: spec
                .survey
                .as_ref()
                .map_or(dr_run::SurveySpec::DEFAULT_FETCH_TOP, |s| s.fetch_top),
            survey_read: spec.survey.as_ref().map_or(0, |s| s.read_top),
            survey_min_papers: spec.survey.as_ref().and_then(|s| s.min_papers).unwrap_or(0),
            survey_bar: spec
                .survey
                .as_ref()
                .and_then(|s| s.bar)
                .map(|b| format!("{}", b.min_precision * 100.0))
                .unwrap_or_default(),
            survey_min_proposed: spec
                .survey
                .as_ref()
                .and_then(|s| s.bar)
                .map_or(10, |b| b.min_proposed),
            reader_tool: None,
        }
    }

    /// When repeating a run, a note if the reader's trust score is not the
    /// one that run read under: the file is rewritten by every re-score.
    pub fn trust_changed_note(&self, ws: &Workspace, reader: &ReaderModel) -> String {
        let Some(then) = &self.repeated_trust else {
            return String::new();
        };
        let now = match ws.reading_trust(reader) {
            Ok(dr_layer2::extract::ReadingTrust::Measured(s)) => Some(s),
            _ => None,
        };
        if now.as_ref() == Some(then) {
            String::new()
        } else {
            format!(
                " The run being repeated read under the score taken {}; the current score is \
                 different or missing, so this run may fill Slot 2 differently.",
                then.scored_on
            )
        }
    }

    pub fn blocks(&self, ws: &Workspace, foldseek: bool) -> Option<String> {
        if self.structures.choice == Choice::Use && !foldseek {
            return Some(
                "Foldseek is not available on this machine, so protein structures cannot be used."
                    .into(),
            );
        }
        for (name, row) in [
            ("protein structures", &self.structures),
            ("the paralog screen", &self.redundancy),
            ("the EMA register", &self.ema),
            ("the L1000 cell-line register", &self.cells),
            ("the L1000 gene index", &self.genes),
        ] {
            if row.choice == Choice::Unset {
                return Some(format!(
                    "Choose whether to use {name}. No input is used or skipped without a choice."
                ));
            }
        }
        for (name, row, must_be_file) in [
            ("The paralog screen", &self.redundancy, true),
            ("The EMA register", &self.ema, true),
            ("The L1000 cell-line register", &self.cells, true),
            ("The L1000 gene index", &self.genes, true),
            ("The weight vector file", &self.weights, true),
            ("The structures folder", &self.structures, false),
        ] {
            if row.choice == Choice::Use {
                let Some(p) = row.value() else {
                    return Some(format!(
                        "{name}: choose it from your data library or give its path."
                    ));
                };
                let full = if p.is_absolute() { p } else { ws.root.join(p) };
                if must_be_file && !full.is_file() {
                    return Some(format!("{name} is not at {}.", full.display()));
                }
            }
        }
        match (self.reading, &self.reader) {
            (Choice::Unset, _) => {
                return Some(
                    "Choose whether a model reads papers for this run. No input is used or skipped without a choice."
                        .into(),
                );
            }
            (Choice::Use, None) => {
                return Some("Choose the model that reads papers under Models first.".into());
            }
            (Choice::Use, Some(r)) => {
                if r.provider.cli_binary().is_none() {
                    return Some(format!(
                        "{r} reads with an API key, which only the command line uses. Choose Claude Code or Codex under Models."
                    ));
                }
                if !self.reader_signed_in {
                    return Some(format!(
                        "Sign in to {} under Models first.",
                        r.provider.label()
                    ));
                }
                if let Err(e) = ws.reading_trust(r) {
                    return Some(format!(
                        "{r}'s gold-set score cannot be used: {e}. Score it again under Models."
                    ));
                }
            }
            (Choice::Skip, _) => {}
        }
        match self.survey {
            Choice::Unset => {
                return Some(
                    "Choose whether the run surveys the literature. No input is used or skipped without a choice."
                        .into(),
                );
            }
            Choice::Skip => {}
            Choice::Use => {
                if self.survey_read > 0 {
                    match &self.reader {
                        None => {
                            return Some(
                                "The survey is set to read papers: choose the model that reads under Models first, or set papers read to 0."
                                    .into(),
                            );
                        }
                        Some(r) if !self.reader_signed_in => {
                            return Some(format!(
                                "The survey is set to read papers: sign in to {} under Models first, or set papers read to 0.",
                                r.provider.label()
                            ));
                        }
                        Some(_) => {}
                    }
                }
                match self.survey_bar_value() {
                    Err(e) => return Some(e),
                    Ok(Some(_)) => {
                        let scored = self
                            .reader
                            .as_ref()
                            .is_some_and(|r| ws.survey_trust_path(r).is_file());
                        if !scored {
                            return Some(
                                "A survey bar is set and the chosen model has no survey score. Score it with `dr literature score --write-trust`, or clear the bar."
                                    .into(),
                            );
                        }
                    }
                    Ok(None) => {}
                }
            }
        }
        if let Some(t) = self.threshold_text() {
            match t.parse::<f64>() {
                Ok(v) if dr_core::transfer::TransferThreshold::new(v).is_ok() => {}
                _ => {
                    return Some(
                        "A transfer threshold is a number greater than 0 and at most 1.".into(),
                    );
                }
            }
        }
        None
    }

    /// The threshold as typed, only while the register it needs is in use.
    /// Its field is drawn only then, so a value left in it after choosing
    /// not to use the register is neither applied nor allowed to block.
    fn threshold_text(&self) -> Option<&str> {
        let t = self.threshold.trim();
        (self.cells.choice == Choice::Use && !t.is_empty()).then_some(t)
    }

    /// The survey bar as typed: a percentage above 0 and at most 100, or
    /// nothing.
    fn survey_bar_value(&self) -> Result<Option<dr_core::disease_model::SurveyBar>, String> {
        let t = self.survey_bar.trim().trim_end_matches('%').trim();
        if t.is_empty() {
            return Ok(None);
        }
        match t.parse::<f64>() {
            Ok(v) if v > 0.0 && v <= 100.0 => Ok(Some(dr_core::disease_model::SurveyBar {
                min_precision: v / 100.0,
                min_proposed: self.survey_min_proposed,
            })),
            _ => Err("A survey bar is a percentage above 0 and at most 100.".into()),
        }
    }

    pub fn spec(&self, ws: &Workspace) -> InputSpec {
        let mut s = InputSpec::new(ws.root.clone(), ".dr-cache", self.arm);
        s.structures = self.structures.value();
        use dr_run::library::Role;
        for (role, row) in [
            (Role::ParalogScreen, &self.redundancy),
            (Role::NonUsApprovals, &self.ema),
            (Role::CellLineRegister, &self.cells),
            (Role::L1000GeneIndex, &self.genes),
            (Role::Weights, &self.weights),
        ] {
            let Some(path) = row.value() else { continue };
            // A path the library holds is given with its hash, so the run
            // refuses the file if it has changed since it was added.
            match self
                .library
                .iter()
                .find(|c| c.source.role == role && c.source.path == path)
            {
                Some(choice) => s.put(choice.source.clone()),
                None => s.set(role, path),
            }
        }
        for source in &self.measurements {
            s.put(source.clone());
        }
        s.transfer_threshold = self.threshold_text().and_then(|t| t.parse().ok());
        s.max_targets = self.max_targets;
        s.sigcom_limit = self.sigcom_limit;
        if self.reading == Choice::Use
            && let Some(r) = &self.reader
        {
            s.extract = true;
            s.reader = Some(r.clone());
            let trust = ws.reader_trust_path(r);
            s.reader_trust = trust.is_file().then(|| relative_to(&trust, &ws.root));
            s.extract_max_statements = Some(self.reading_max);
        }
        if self.survey == Choice::Use {
            let mut survey = dr_run::SurveySpec::search_and_fetch(".dr-console/literature");
            survey.fetch_top = self.survey_fetch;
            if self.survey_read > 0 && self.reader_signed_in {
                survey.read_top = self.survey_read;
                survey.reader = self.reader.clone();
                survey.reader_tool = self.reader_tool.clone();
            }
            survey.min_papers = (self.survey_min_papers > 0).then_some(self.survey_min_papers);
            if let (Ok(Some(bar)), Some(r)) = (self.survey_bar_value(), &self.reader) {
                let score = ws.survey_trust_path(r);
                if score.is_file() {
                    survey.bar = Some(bar);
                    survey.trust_score = Some(relative_to(&score, &ws.root));
                }
            }
            s.survey = Some(survey);
        }
        s
    }
}

// ------------------------------------------------------------------ wizard

/// A run the wizard started: going, or ended and still on screen.
pub struct TrackedRun {
    /// Local to this window, so a run can be named before the store has
    /// given it a row.
    pub id: u64,
    pub case_id: String,
    pub handle: RunHandle,
    /// Why it ended without a result, once it has.
    pub error: Option<String>,
}

pub struct Wizard {
    pub step: Step,
    pub ws_text: String,
    pub workspace: Option<Workspace>,
    pub check: Option<WorkspaceCheck>,
    checked_text: String,
    pub case: CaseStep,
    pub evidence: EvidenceStep,
    /// Every run started in this window that is still going, plus the one
    /// on the Run step after it ends. Runs go side by side: starting one
    /// never waits for, replaces or cancels another.
    pub runs: Vec<TrackedRun>,
    /// The run the Run step shows. Cleared on leaving that step, so a run
    /// ending in the background never pulls the wizard away from setup.
    pub watching: Option<u64>,
    next_run: u64,
    pub result: Option<(Option<i64>, CaseView)>,
    pub error: Option<String>,
    /// The case file the run uses (saved there for a typed case).
    case_file: Option<PathBuf>,
}

impl Wizard {
    pub fn new(workspace: Option<PathBuf>) -> Self {
        let mut w = Self {
            step: Step::Workspace,
            ws_text: workspace
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            workspace: None,
            check: None,
            checked_text: String::new(),
            case: CaseStep::default(),
            evidence: EvidenceStep::default(),
            runs: Vec::new(),
            watching: None,
            next_run: 1,
            result: None,
            error: None,
            case_file: None,
        };
        w.recheck();
        w
    }

    /// Whether any run is going.
    pub fn is_running(&self) -> bool {
        self.runs.iter().any(|r| r.handle.is_running())
    }

    /// The runs still going, oldest first.
    pub fn running(&self) -> impl Iterator<Item = &TrackedRun> {
        self.runs.iter().filter(|r| r.handle.is_running())
    }

    /// The run on the Run step.
    pub fn watched(&self) -> Option<&TrackedRun> {
        self.runs.iter().find(|r| Some(r.id) == self.watching)
    }

    /// Track a started run and show it on the Run step.
    pub fn track(&mut self, handle: RunHandle, case_id: String) -> u64 {
        let id = self.next_run;
        self.next_run += 1;
        self.runs.push(TrackedRun {
            id,
            case_id,
            handle,
            error: None,
        });
        self.watch(id);
        id
    }

    /// Show a tracked run on the Run step. The setup steps keep what was
    /// entered in them.
    pub fn watch(&mut self, id: u64) {
        self.leave_run_view();
        self.watching = Some(id);
        self.result = None;
        self.error = None;
        self.step = Step::Run;
    }

    /// Stop showing a run: what ended gives way, what is going keeps going.
    fn leave_run_view(&mut self) {
        self.watching = None;
        self.runs.retain(|r| r.handle.is_running());
    }

    fn recheck(&mut self) {
        if self.checked_text == self.ws_text && self.check.is_some() {
            return;
        }
        self.checked_text = self.ws_text.clone();
        let text = self.ws_text.trim();
        if text.is_empty() {
            self.check = None;
            return;
        }
        self.check = Some(Workspace::new(text).check());
    }

    /// Start a fresh run in the same workspace, keeping the evidence choices.
    pub fn restart(&mut self) {
        self.step = if self.workspace.is_some() {
            Step::Case
        } else {
            Step::Workspace
        };
        self.leave_run_view();
        self.result = None;
        self.error = None;
        self.case_file = None;
        if let Some(ws) = &self.workspace {
            self.case.files = ws.case_files();
        }
    }

    /// Fill the wizard from a recorded run and open it at Review.
    pub fn prefill(
        &mut self,
        spec: &InputSpec,
        case: &CaseInput,
        ws: &Workspace,
    ) -> Result<(), String> {
        // Runs in progress are kept: they are tracked apart from the setup
        // this replaces.
        self.workspace = Some(ws.clone());
        self.ws_text = ws.root.display().to_string();
        self.recheck();
        self.evidence = EvidenceStep::from_spec(spec);
        self.case = CaseStep {
            files: ws.case_files(),
            ..CaseStep::default()
        };
        // Reuse the case file that holds exactly this case; otherwise save
        // it to the private folder, never to the committed `cases/`.
        let found = self
            .case
            .files
            .iter()
            .position(|f| CaseInput::from_yaml_file(&f.path).is_ok_and(|c| c == *case));
        let index = match found {
            Some(i) => i,
            None => {
                let path = save_private_case(ws, case, None)?;
                self.case.files = ws.case_files();
                self.case
                    .files
                    .iter()
                    .position(|f| f.path == path)
                    .ok_or("the saved case file did not appear")?
            }
        };
        self.case.select(index);
        self.leave_run_view();
        self.result = None;
        self.error = None;
        self.step = Step::Review;
        Ok(())
    }

    /// Read every run's progress and the gene lookup. The app calls this
    /// every frame whatever is on screen, so a run ending while something
    /// else is shown is still read when it ends.
    /// `visible` is whether the wizard is the screen being shown: a run
    /// that ends while a past run, Models or Papers is open gives a notice.
    pub fn poll(&mut self, ctx: &egui::Context, visible: bool) -> Vec<WizardAction> {
        if let Some(ws) = self.workspace.clone() {
            self.case.ensure_lookup(ctx, &ws);
        }
        let mut actions = Vec::new();
        for r in &mut self.runs {
            if !r.handle.pump() {
                continue;
            }
            let run_id = r.handle.run_id;
            let watched = self.watching == Some(r.id) && self.step == Step::Run;
            let on_screen = watched && visible;
            let named = match run_id {
                Some(id) => format!("Run {id} ({})", r.case_id),
                None => format!("The run of {}", r.case_id),
            };
            let mut notice = None;
            match r.handle.outcome.take() {
                Some(Outcome::Finished(f)) => {
                    if watched {
                        self.result =
                            Some((f.run_id, CaseView::new(f.run.layer3, Some(f.run.layer1))));
                        self.step = Step::Results;
                    }
                    if !on_screen {
                        notice = Some((
                            Tone::Good,
                            format!("{named} finished and is in the history."),
                        ));
                    }
                }
                Some(Outcome::Failed(e)) => {
                    if !on_screen {
                        notice = Some((Tone::Bad, format!("{named} failed: {e}")));
                    }
                    r.error = Some(e);
                }
                Some(Outcome::Cancelled) => {
                    r.error = Some(
                        "Cancelled. The run is in the history as unfinished, not as a result."
                            .into(),
                    );
                }
                None => {}
            }
            actions.push(WizardAction::RunEnded { run_id, notice });
        }
        // An ended run stays only while it is the one on screen.
        let watching = self.watching;
        self.runs
            .retain(|r| r.handle.is_running() || Some(r.id) == watching);
        if self.is_running() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        actions
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<WizardAction> {
        let mut action = None;
        self.stepper(ui);
        ui.add_space(space::S4);
        let footer_h = 64.0;
        let body_h = (ui.available_height() - footer_h).max(120.0);
        ScrollArea::vertical()
            .max_height(body_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let a = match self.step {
                    Step::Workspace => {
                        self.workspace_step(ui);
                        None
                    }
                    Step::Case => {
                        self.case_step(ui);
                        None
                    }
                    Step::Evidence => self.evidence_step(ui).then_some(WizardAction::OpenModels),
                    Step::Review => {
                        self.review_step(ui);
                        None
                    }
                    Step::Run => {
                        self.run_step(ui);
                        None
                    }
                    Step::Results => self.results_step(ui),
                };
                if a.is_some() {
                    action = a;
                }
            });
        if let Some(a) = self.footer(ui) {
            action = Some(a);
        }
        action
    }

    fn stepper(&mut self, ui: &mut Ui) {
        let p = Palette::current(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            for s in Step::ALL {
                let (color, done) = if s == self.step {
                    (p.fg, false)
                } else if s < self.step {
                    (p.success, true)
                } else {
                    (p.fg_dim, false)
                };
                let mut text = RichText::new(format!("{}  {}", s.number(), s.label())).color(color);
                if s == self.step {
                    text = text.family(crate::theme::sans_semibold()).underline();
                }
                // An earlier step can be reopened while runs go on: they are
                // tracked apart from the setup. The workspace is the
                // exception, since a run records to the workspace it began in.
                let can_go =
                    done && s <= Step::Review && !(s == Step::Workspace && self.is_running());
                let r = ui.add_enabled(
                    can_go || s == self.step,
                    egui::Button::new(text).frame(false),
                );
                if r.clicked() && can_go {
                    self.leave_run_view();
                    self.step = s;
                    self.error = None;
                }
                if s != Step::Results {
                    ui.label(RichText::new("›").color(p.fg_dim));
                }
            }
        });
    }

    fn next_blocked(&self) -> Option<String> {
        match self.step {
            Step::Workspace if self.is_running() => Some(
                "A run is going in this workspace. Choose another once every run has ended.".into(),
            ),
            Step::Workspace => match &self.check {
                None => Some("Choose the workspace folder.".into()),
                Some(c) => c.blocks(),
            },
            Step::Case => self.case.blocks(),
            Step::Evidence => {
                let ws = self.workspace.as_ref()?;
                let foldseek = self
                    .check
                    .as_ref()
                    .and_then(|c| c.capabilities.first())
                    .is_some_and(|c| c.available);
                self.evidence.blocks(ws, foldseek)
            }
            Step::Review => self.case.blocks().or_else(|| {
                let ws = self.workspace.as_ref()?;
                let foldseek = self
                    .check
                    .as_ref()
                    .and_then(|c| c.capabilities.first())
                    .is_some_and(|c| c.available);
                self.evidence.blocks(ws, foldseek)
            }),
            Step::Run | Step::Results => None,
        }
    }

    fn footer(&mut self, ui: &mut Ui) -> Option<WizardAction> {
        let mut action = None;
        ui.separator();
        ui.horizontal(|ui| {
            let blocked = self.next_blocked();
            match self.step {
                Step::Run | Step::Results => {}
                _ => {
                    if let Some(why) = &blocked {
                        ui.label(muted(why.clone()));
                    } else {
                        ui.label(muted(match self.step {
                            Step::Review => match self.running().count() {
                                0 => "Running records the run in the history, whatever it finds."
                                    .to_string(),
                                1 => "One run is already going; this one runs beside it.".into(),
                                n => format!(
                                    "{n} runs are already going; this one runs beside them."
                                ),
                            },
                            _ => "Ready.".into(),
                        }));
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match self.step {
                    Step::Workspace | Step::Case | Step::Evidence => {
                        if widgets::primary(ui, blocked.is_none(), "Next")
                            .on_hover_text("Go on to the next step")
                            .clicked()
                        {
                            action = self.advance();
                        }
                    }
                    Step::Review => {
                        if widgets::primary(ui, blocked.is_none(), "Run")
                            .on_hover_text(
                                "Start the run; it is recorded in the history whatever it finds",
                            )
                            .clicked()
                        {
                            self.start_run(ui.ctx());
                        }
                    }
                    Step::Run => {
                        let watching = self.watching;
                        let going = self
                            .runs
                            .iter_mut()
                            .find(|r| Some(r.id) == watching && r.handle.is_running());
                        if let Some(r) = going {
                            if widgets::danger(ui, true, "Cancel run")
                                .on_hover_text(
                                    "Stop the run; it stays in the history as unfinished",
                                )
                                .clicked()
                            {
                                r.handle.cancel();
                            }
                        } else if widgets::secondary(ui, true, "Back to review")
                            .on_hover_text("Return to the review to change something and run again")
                            .clicked()
                        {
                            self.leave_run_view();
                            self.step = Step::Review;
                        }
                    }
                    Step::Results => {
                        if widgets::primary(ui, true, "Start another run")
                            .on_hover_text("Set up a new run in this workspace")
                            .clicked()
                        {
                            self.restart();
                        }
                    }
                }
                // Never back to the workspace while a run is going: its
                // results are recorded in this workspace's store.
                let back_ok = matches!(self.step, Step::Evidence | Step::Review)
                    || (self.step == Step::Case && !self.is_running());
                if back_ok
                    && widgets::ghost(ui, true, "Back")
                        .on_hover_text("Go back one step")
                        .clicked()
                {
                    self.step = Step::ALL[self.step.number() - 2];
                    self.error = None;
                }
            });
        });
        action
    }

    fn advance(&mut self) -> Option<WizardAction> {
        match self.step {
            Step::Workspace => {
                // Stored absolute: a relative path would resolve against
                // wherever the app starts next time, which is the failure
                // this step exists to prevent. `absolute` adds no `\\?\`
                // prefix on Windows, unlike `canonicalize`.
                let root = std::path::absolute(self.ws_text.trim())
                    .unwrap_or_else(|_| PathBuf::from(self.ws_text.trim()));
                self.ws_text = root.display().to_string();
                self.recheck();
                let ws = Workspace::new(root.clone());
                self.case.files = ws.case_files();
                if let Some(i) = self.case.selected.filter(|i| *i < self.case.files.len()) {
                    self.case.select(i);
                }
                self.workspace = Some(ws);
                self.step = Step::Case;
                Some(WizardAction::WorkspaceChosen(root))
            }
            Step::Case => {
                if self.case.source == CaseSource::New {
                    let (Some(ws), Some(case)) = (self.workspace.clone(), self.case.case()) else {
                        return None;
                    };
                    match save_private_case(&ws, &case, self.case.saved_path.as_deref()) {
                        Ok(p) => {
                            self.case.saved_note = Some(format!("Saved to {}", p.display()));
                            self.case.saved_path = Some(p);
                        }
                        Err(e) => {
                            self.error = Some(e);
                            return None;
                        }
                    }
                }
                self.step = Step::Evidence;
                None
            }
            Step::Evidence => {
                self.step = Step::Review;
                None
            }
            _ => None,
        }
    }

    fn case_file_for_run(&self) -> Option<PathBuf> {
        let ws = self.workspace.as_ref()?;
        match self.case.source {
            CaseSource::Saved => self
                .case
                .selected
                .and_then(|i| self.case.files.get(i))
                .map(|f| f.path.clone()),
            CaseSource::New => self.case.case().map(|c| private_case_path(ws, &c)),
        }
    }

    fn start_run(&mut self, ctx: &egui::Context) {
        let (Some(ws), Some(case), Some(file)) = (
            self.workspace.clone(),
            self.case.case(),
            self.case_file_for_run(),
        ) else {
            return;
        };
        let spec = self.evidence.spec(&ws);
        let file = relative_to(&file, &ws.root);
        let case_id = case.case_id.clone();
        match RunHandle::start(spec, case, file.clone(), ws.store_path(), ctx.clone()) {
            Ok(h) => {
                self.case_file = Some(file);
                self.track(h, case_id);
            }
            Err(e) => self.error = Some(e),
        }
    }

    // -------------------------------------------------------------- steps

    fn workspace_step(&mut self, ui: &mut Ui) {
        widgets::headline(ui, "Where is the data?");
        ui.label(muted("The folder that holds the cache, the cases and the data files. The console resolves every path from here, never from the folder it was started in."));
        ui.add_space(space::S3);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.ws_text)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(420.0)
                    .hint_text("folder path"),
            )
            .on_hover_text("The folder every path is read from and every run is written to");
            if widgets::secondary(ui, true, "Browse…")
                .on_hover_text("Pick the workspace folder")
                .clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                self.ws_text = dir.display().to_string();
            }
            crate::help::button(ui, crate::help::Help::Workspace);
        });
        self.recheck();
        ui.add_space(space::S3);
        let Some(check) = &self.check else { return };
        card(ui, |ui| {
            section(ui, "This folder");
            ui.horizontal_wrapped(|ui| {
                if !check.exists {
                    badge(ui, "not found", Tone::Bad);
                } else if check.location.is_safe_for_a_store() {
                    badge(ui, "local disk", Tone::Good);
                } else {
                    badge(ui, "unsafe for the store", Tone::Bad);
                }
                ui.label(check.location.describe());
            });
            if check.exists {
                kv(
                    ui,
                    "Cache",
                    if check.cache_responses == 0 {
                        "empty: every request will be fetched live".to_string()
                    } else {
                        format!(
                            "{} responses across {} dates",
                            check.cache_responses, check.cache_dates
                        )
                    },
                );
                kv(
                    ui,
                    "Evidence store",
                    if check.store_exists {
                        "found; past runs are on the left"
                    } else {
                        "none yet; the first run creates it"
                    },
                );
            }
            ui.label(muted("Network paths, and OneDrive, Dropbox, Google Drive or iCloud folders, are detected by path and folder name. A network share or sync client mounted as a drive letter (Google Drive's G:, for one) is not."));
        });
        if check.exists {
            ui.add_space(space::S3);
            card(ui, |ui| {
                section(ui, "What this machine can do");
                for c in &check.capabilities {
                    ui.horizontal_wrapped(|ui| {
                        badge(
                            ui,
                            if c.available {
                                "available"
                            } else {
                                "not available"
                            },
                            if c.available { Tone::Good } else { Tone::Warn },
                        );
                        ui.label(RichText::new(c.name).family(crate::theme::sans_medium()));
                        ui.label(muted(c.detail.clone()));
                    });
                }
            });
        }
    }

    fn case_step(&mut self, ui: &mut Ui) {
        widgets::headline(ui, "Which case?");
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.case.source, CaseSource::Saved, "Saved case")
                .on_hover_text("Run a case file already in the workspace");
            ui.radio_value(&mut self.case.source, CaseSource::New, "New case")
                .on_hover_text("Type in a new patient's case");
            crate::help::button(ui, crate::help::Help::CaseSource);
        });
        ui.add_space(space::S3);
        match self.case.source {
            CaseSource::Saved => {
                if self.case.files.is_empty() {
                    widgets::callout(ui, Tone::Neutral, |ui| {
                        ui.label("No case files in this workspace's cases/ folder or the console's own folder. Enter a new case instead.");
                    });
                } else {
                    let selected = self
                        .case
                        .selected
                        .and_then(|i| self.case.files.get(i))
                        .map(|f| f.label())
                        .unwrap_or_else(|| "choose a case file".into());
                    let mut pick = None;
                    egui::ComboBox::from_id_salt("case-file")
                        .selected_text(selected)
                        .width(360.0)
                        .show_ui(ui, |ui| {
                            for (i, f) in self.case.files.iter().enumerate() {
                                if ui
                                    .selectable_label(self.case.selected == Some(i), f.label())
                                    .clicked()
                                {
                                    pick = Some(i);
                                }
                            }
                        })
                        .response
                        .on_hover_text("The case file to run");
                    if let Some(i) = pick {
                        self.case.select(i);
                    }
                }
            }
            CaseSource::New => self.case_form(ui),
        }
        let Some(case) = self.case.case() else { return };
        ui.add_space(space::S3);
        card(ui, |ui| {
            section(ui, "Disease gene");
            ui.horizontal_wrapped(|ui| {
                ui.label(mono(case.gene_symbol.clone()));
                match &self.case.gene {
                    GeneState::Resolved(s, g) if *s == case.gene_symbol => {
                        badge(ui, "resolved", Tone::Good);
                        ui.label(mono(format!(
                            "{} · {}",
                            g.approved_symbol,
                            g.gene.accession()
                        )));
                    }
                    GeneState::Resolving(..) => {
                        ui.spinner();
                        ui.label(muted("looking up in HGNC"));
                    }
                    GeneState::Failed(s, e) if *s == case.gene_symbol => {
                        badge(ui, "did not resolve", Tone::Bad);
                        ui.label(muted(e.clone()));
                    }
                    _ => {
                        badge(ui, "not looked up", Tone::Neutral);
                    }
                }
                if self.case.source == CaseSource::New
                    && !matches!(self.case.gene, GeneState::Resolving(..))
                    && let Some(ws) = self.workspace.clone()
                    && widgets::secondary(ui, true, "Look up")
                        .on_hover_text("Resolve the gene symbol to its HGNC record")
                        .clicked()
                {
                    self.case.lookup(ui.ctx(), &ws);
                }
            });
            if let GeneState::Resolved(s, g) = &self.case.gene
                && *s == case.gene_symbol
            {
                if g.via_previous_symbol {
                    widgets::callout(ui, Tone::Warn, |ui| {
                        ui.label(format!(
                                "{} is a retired symbol. HGNC resolves it to {}. Check this is the gene you mean: a renamed symbol matches its new name, not its paralog.",
                                case.gene_symbol, g.approved_symbol
                            ));
                    });
                }
                ui.label(muted(format!(
                    "A symbol is only input; the run uses this accession. {}",
                    if g.x_linked {
                        "X-linked, so Layer 1a checks for mosaicism."
                    } else {
                        ""
                    }
                )));
            }
        });
        ui.add_space(space::S3);
        card(ui, |ui| {
            section(ui, "Tissues");
            if case.target_tissues.is_empty() {
                widgets::callout(ui, Tone::Warn, |ui| {
                    ui.label("No target tissue. Slot 3 (tissue context) cannot be filled for any candidate.");
                });
            }
            for t in &case.target_tissues {
                ui.horizontal_wrapped(|ui| {
                    ui.label(mono(t.clone()));
                    match classify(t) {
                        Classified::Known(tissue) => {
                            ui.label(format!("category: {}", tissue.label()));
                            badge(ui, "recognised", Tone::Good);
                        }
                        Classified::TooCoarse => {
                            badge(ui, "too coarse", Tone::Bad);
                        }
                        Classified::Unknown => {
                            badge(ui, "not recognised", Tone::Bad);
                        }
                    }
                });
            }
        });
        ui.add_space(space::S3);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section(ui, "Patient details");
                ui.checkbox(&mut self.case.reveal, "Show on screen")
                    .on_hover_text("Show this patient's details instead of masking them");
            });
            let mask = |s: String| {
                if self.case.reveal {
                    s
                } else {
                    "•••".into()
                }
            };
            kv(
                ui,
                "Variant",
                mask(format!(
                    "{} · {:?} · {:?}",
                    case.variant_hgvs
                        .clone()
                        .unwrap_or_else(|| "no HGVS".into()),
                    case.consequence,
                    case.zygosity
                )),
            );
            kv(
                ui,
                "Sex · age at onset",
                mask(format!(
                    "{} · {}",
                    case.sex
                        .map(|s| format!("{s:?}"))
                        .unwrap_or_else(|| "not stated".into()),
                    case.age_at_onset
                        .clone()
                        .unwrap_or_else(|| "not stated".into())
                )),
            );
            kv(
                ui,
                "HPO terms",
                if self.case.reveal {
                    case.phenotypes_hpo.join(", ")
                } else {
                    format!("{} term(s)", case.phenotypes_hpo.len())
                },
            );
            kv(
                ui,
                "Prior treatments",
                if self.case.reveal {
                    case.prior_treatments.join(", ")
                } else {
                    format!("{} recorded", case.prior_treatments.len())
                },
            );
            kv(
                ui,
                "Medications",
                if self.case.reveal {
                    case.current_medications_rxnorm.join(", ")
                } else {
                    format!("{} recorded", case.current_medications_rxnorm.len())
                },
            );
        });
        if let Some(n) = &self.case.saved_note {
            ui.label(muted(n.clone()));
        }
        if let Some(e) = &self.error {
            widgets::callout(ui, Tone::Bad, |ui| {
                ui.label(e.as_str());
            });
        }
    }

    fn case_form(&mut self, ui: &mut Ui) {
        let reveal = self.case.reveal;
        let f = &mut self.case.form;
        card(ui, |ui| {
            section(ui, "New case");
            ui.label(muted("Saved to the workspace's .dr-console/cases folder, which is never committed. Patient fields are masked unless 'Show on screen' is ticked below."));
            egui::Grid::new("case-form")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    let field =
                        |ui: &mut Ui, label: &str, v: &mut String, hint: &str, secret: bool| {
                            ui.label(label);
                            let tip = match label {
                                "Case id" => "A short name for this case, used in file names",
                                "Disease" => "The diagnosis, as the clinical report names it",
                                "Gene symbol" => {
                                    "The disease gene, looked up in HGNC before the run"
                                }
                                "Variant (HGVS)" => "The variant as the genetic report writes it",
                                "Target tissues" => {
                                    "Where the disease acts; decides which evidence matches"
                                }
                                "HPO terms" => "The patient's phenotypes, as HPO accessions",
                                "Age at onset" => "When symptoms began",
                                "Prior treatments" => {
                                    "Treatments already tried, recorded with the case"
                                }
                                _ => "Current medications, recorded with the case (no interaction check is run)",
                            };
                            ui.add(
                                TextEdit::singleline(v)
                                    .hint_text(hint)
                                    .password(secret && !reveal)
                                    .desired_width(360.0),
                            )
                            .on_hover_text(tip);
                            ui.end_row();
                        };
                    field(ui, "Case id", &mut f.case_id, "e.g. smith_n1", false);
                    field(
                        ui,
                        "Disease",
                        &mut f.disease_name,
                        "CDKL5 deficiency disorder",
                        false,
                    );
                    field(ui, "Gene symbol", &mut f.gene_symbol, "CDKL5", false);
                    field(ui, "Variant (HGVS)", &mut f.variant_hgvs, "optional", true);
                    ui.horizontal(|ui| {
                        ui.label("Consequence");
                        crate::help::button(ui, crate::help::Help::Variant);
                    });
                    egui::ComboBox::from_id_salt("consequence")
                        .selected_text(
                            f.consequence
                                .map(|c| format!("{c:?}"))
                                .unwrap_or_else(|| "choose…".into()),
                        )
                        .show_ui(ui, |ui| {
                            for c in [
                                MolecularConsequence::NonsenseOrFrameshiftWithNmd,
                                MolecularConsequence::DeletionNoTranscript,
                                MolecularConsequence::CanonicalSpliceLoss,
                                MolecularConsequence::HypomorphicMissense,
                                MolecularConsequence::DominantNegative,
                                MolecularConsequence::GainOfFunction,
                            ] {
                                ui.selectable_value(&mut f.consequence, Some(c), format!("{c:?}"));
                            }
                        })
                        .response
                        .on_hover_text("What the variant does to the gene's product");
                    ui.end_row();
                    ui.horizontal(|ui| {
                        ui.label("Zygosity");
                        crate::help::button(ui, crate::help::Help::Variant);
                    });
                    egui::ComboBox::from_id_salt("zygosity")
                        .selected_text(
                            f.zygosity
                                .map(|z| format!("{z:?}"))
                                .unwrap_or_else(|| "choose…".into()),
                        )
                        .show_ui(ui, |ui| {
                            for z in [
                                Zygosity::Heterozygous,
                                Zygosity::Homozygous,
                                Zygosity::CompoundHeterozygous,
                                Zygosity::Hemizygous,
                            ] {
                                ui.selectable_value(&mut f.zygosity, Some(z), format!("{z:?}"));
                            }
                        })
                        .response
                        .on_hover_text("How many copies of the gene carry the variant");
                    ui.end_row();
                    ui.label("Sex");
                    egui::ComboBox::from_id_salt("sex")
                        .selected_text(if reveal {
                            f.sex
                                .map(|s| format!("{s:?}"))
                                .unwrap_or_else(|| "not stated".into())
                        } else {
                            "•••".into()
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut f.sex, None, "not stated");
                            ui.selectable_value(&mut f.sex, Some(BiologicalSex::Female), "Female");
                            ui.selectable_value(&mut f.sex, Some(BiologicalSex::Male), "Male");
                        })
                        .response
                        .on_hover_text("Biological sex, which matters for X-linked genes");
                    ui.end_row();
                    field(
                        ui,
                        "Target tissues",
                        &mut f.tissues,
                        "Brain_Cortex, Muscle_Skeletal",
                        false,
                    );
                    field(ui, "HPO terms", &mut f.hpo, "HP:0001250, …", true);
                    field(ui, "Age at onset", &mut f.age_at_onset, "optional", true);
                    field(
                        ui,
                        "Prior treatments",
                        &mut f.prior_treatments,
                        "comma-separated",
                        true,
                    );
                    field(
                        ui,
                        "Medications (RxNorm)",
                        &mut f.medications,
                        "comma-separated",
                        true,
                    );
                });
        });
    }

    /// Draws the step; returns whether the Models screen was asked for.
    fn evidence_step(&mut self, ui: &mut Ui) -> bool {
        widgets::headline(ui, "What evidence goes in?");
        ui.add_space(space::S2);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section(ui, "Hand-entered measurements");
                crate::help::button(ui, crate::help::Help::EvidenceArm);
            });
            ui.radio_value(
                &mut self.evidence.arm,
                EvidenceArm::AllHeld,
                "Use all evidence we hold",
            )
            .on_hover_text("Include the project's hand-entered measurements");
            ui.label(muted("Includes the measurements entered from this project's own documents, each cited to the document and figure it came from."));
            ui.radio_value(
                &mut self.evidence.arm,
                EvidenceArm::BlindTest,
                "Blind test: hide them",
            )
            .on_hover_text("Hide them, to see what the pipeline finds on its own");
            ui.label(muted("Checks what the pipeline finds without them, which is the situation for a new case that has no such measurement."));
        });
        ui.add_space(space::S3);
        let foldseek = self
            .check
            .as_ref()
            .and_then(|c| c.capabilities.first())
            .is_some_and(|c| c.available);
        let root = self
            .workspace
            .as_ref()
            .map(|w| w.root.clone())
            .unwrap_or_default();
        let library = self.evidence.library.clone();
        let offered = |role: Option<dr_run::library::Role>| -> Vec<&LibraryChoice> {
            library
                .iter()
                .filter(|c| Some(c.source.role) == role)
                .collect()
        };
        card(ui, |ui| {
            section(ui, "Optional inputs: each needs a choice");
            input_row(
                ui,
                "Protein structures (Foldseek)",
                "Whether to compare protein structures (dimension 2)",
                crate::help::Help::Structures,
                "Dimension 2: structural similarity over the shared domain.",
                "Dimension 2 is left unscored and every composite is 0.10 of the scale wider.",
                &mut self.evidence.structures,
                foldseek,
                true,
                &root,
                &offered(None),
            );
            input_row(
                ui,
                "Paralog screen",
                "Whether to use measured knockout buffering (dimension 7)",
                crate::help::Help::ParalogScreen,
                "Dimension 7: measured double-knockout buffering (AbbVie 36K).",
                "Dimension 7 is left unscored.",
                &mut self.evidence.redundancy,
                true,
                false,
                &root,
                &offered(Some(dr_run::library::Role::ParalogScreen)),
            );
            input_row(
                ui,
                "EMA register",
                "Whether to count EU approvals as approvals",
                crate::help::Help::EmaRegister,
                "Non-US approvals. Without it a drug approved only abroad stays unresolved.",
                "A drug approved only outside the US cannot be emitted, and the report says the register was not loaded.",
                &mut self.evidence.ema,
                true,
                false,
                &root,
                &offered(Some(dr_run::library::Role::NonUsApprovals)),
            );
            input_row(
                ui,
                "L1000 cell-line register",
                "Whether to weigh cancer-line signatures for the case's tissue",
                crate::help::Help::TumourLineTransfer,
                "Lets a tumour-line signature be weighed for tissue transfer.",
                "No tumour-line hit can be weighed for transfer.",
                &mut self.evidence.cells,
                true,
                false,
                &root,
                &offered(Some(dr_run::library::Role::CellLineRegister)),
            );
            input_row(
                ui,
                "L1000 gene index",
                "Whether to say how well L1000 measures each target gene",
                crate::help::Help::L1000GeneIndex,
                "Says which genes L1000 measures directly, infers well, or does not measure.",
                "Every target is treated as not measured by L1000, so no L1000 signature is used.",
                &mut self.evidence.genes,
                true,
                false,
                &root,
                &offered(Some(dr_run::library::Role::L1000GeneIndex)),
            );
            if self.evidence.cells.choice == Choice::Use {
                ui.horizontal(|ui| {
                    ui.label("Transfer threshold");
                    ui.add(
                        TextEdit::singleline(&mut self.evidence.threshold)
                            .hint_text("not set")
                            .desired_width(80.0),
                    )
                    .on_hover_text("The smallest carry-over that lets a cancer-line result count");
                    crate::help::button(ui, crate::help::Help::TumourLineTransfer);
                    ui.label(muted("between 0 and 1; empty leaves transfer unset"));
                });
            }
        });
        ui.add_space(space::S3);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section(ui, "Your own compound measurements");
                crate::help::button(ui, crate::help::Help::OwnMeasurements);
            });
            ui.label(muted("Measurements you added under Data. Each ticked source can fill Slot 2 for the compounds and genes it measured, cited to the name you gave it. They are read whether or not the project's own measurements are hidden."));
            let offered = offered(Some(dr_run::library::Role::CompoundMeasurements));
            if offered.is_empty() && self.evidence.measurements.is_empty() {
                ui.label(muted("None in your data library."));
            }
            for choice in offered {
                let at = self
                    .evidence
                    .measurements
                    .iter()
                    .position(|m| m.sha256 == choice.source.sha256);
                let mut on = at.is_some();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .checkbox(&mut on, &choice.name)
                        .on_hover_text("Give this source to the run")
                        .changed()
                    {
                        match at {
                            Some(i) => {
                                self.evidence.measurements.remove(i);
                            }
                            None => self.evidence.measurements.push(choice.source.clone()),
                        }
                    }
                    ui.label(muted(choice.summary.clone()));
                    if choice.on_trial {
                        badge(ui, "on trial", Tone::Warn);
                    }
                    if !choice.ready {
                        badge(ui, "file moved or changed", Tone::Warn);
                    }
                });
            }
            // A repeated run's sources that the library does not hold.
            let known: Vec<_> = library.iter().map(|c| c.source.sha256.clone()).collect();
            let mut drop = None;
            for (i, m) in self.evidence.measurements.iter().enumerate() {
                if known.contains(&m.sha256) {
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(mono(m.path.display().to_string()));
                    ui.label(muted(
                        "from the run being repeated; not in your data library",
                    ));
                    if widgets::ghost(ui, true, "Leave out")
                        .on_hover_text("Do not give this file to the run")
                        .clicked()
                    {
                        drop = Some(i);
                    }
                });
            }
            if let Some(i) = drop {
                self.evidence.measurements.remove(i);
            }
        });
        ui.add_space(space::S3);
        card(ui, |ui| {
            section(ui, "Scoring");
            ui.horizontal(|ui| {
                ui.radio_value(
                    &mut self.evidence.weights.choice,
                    Choice::Skip,
                    "Designed weights",
                )
                .on_hover_text("Score paralogs with the hand-set weights");
                ui.radio_value(
                    &mut self.evidence.weights.choice,
                    Choice::Use,
                    "Weight file",
                )
                .on_hover_text("Score paralogs with a fitted weight file");
                crate::help::button(ui, crate::help::Help::Weights);
            });
            if self.evidence.weights.choice == Choice::Use {
                path_field(ui, &mut self.evidence.weights.path, false, &root);
            }
            ui.label(muted("The designed vector is hand-set and has no recorded derivation (OQ-33). There is no slider: adjusting weights until a chosen drug wins is barred."));
            ui.horizontal(|ui| {
                ui.label("Targets examined");
                ui.add(egui::DragValue::new(&mut self.evidence.max_targets).range(1..=10))
                    .on_hover_text("How many top-ranked genes to search for compounds");
                ui.label("Signatures per target");
                ui.add(egui::DragValue::new(&mut self.evidence.sigcom_limit).range(1..=20))
                    .on_hover_text("How many L1000 signature hits to take per gene");
                crate::help::button(ui, crate::help::Help::SearchBreadth);
            });
        });
        ui.add_space(space::S3);
        let open = self.reading_card(ui);
        ui.add_space(space::S3);
        self.survey_card(ui);
        open
    }

    /// The literature-survey choice and the disease-model route's rules
    /// (`D-084`).
    fn survey_card(&mut self, ui: &mut Ui) {
        let e = &mut self.evidence;
        card(ui, |ui| {
            section(ui, "Literature survey");
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Survey the literature on the case's gene")
                        .family(crate::theme::sans_medium()),
                );
                match e.survey {
                    Choice::Unset => badge(ui, "choose", Tone::Warn),
                    Choice::Use => badge(ui, "use", Tone::Good),
                    Choice::Skip => badge(ui, "don't use", Tone::Neutral),
                };
            });
            ui.label(muted("The run lists every paper on the gene and disease, fetches the text, tables, figures and supplementary tables of the first ones PMC holds, and reports each drug a read paper says improved a model of the disease. That is a second route beside the paralog route, reported apart from it."));
            ui.horizontal(|ui| {
                if ui
                    .radio(e.survey == Choice::Use, "Use")
                    .on_hover_text("Whether the run surveys the literature")
                    .clicked()
                {
                    e.survey = Choice::Use;
                }
                if ui
                    .radio(e.survey == Choice::Skip, "Don't use")
                    .on_hover_text("Whether the run surveys the literature")
                    .clicked()
                {
                    e.survey = Choice::Skip;
                }
            });
            match e.survey {
                Choice::Use => {
                    ui.horizontal(|ui| {
                        ui.label("Papers fetched");
                        ui.add(egui::DragValue::new(&mut e.survey_fetch).range(1..=200))
                            .on_hover_text("How many papers' files the run fetches. Asks no model");
                        ui.label("Papers read by the model");
                        ui.add(egui::DragValue::new(&mut e.survey_read).range(0..=50))
                            .on_hover_text(
                                "How many fetched papers the chosen model reads, one call per piece. 0 reads none",
                            );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Papers that must report an improvement");
                        ui.add(egui::DragValue::new(&mut e.survey_min_papers).range(0..=10))
                            .on_hover_text(
                                "The replication rule. 0 is not set, and then this route emits nothing",
                            );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Reader's precision bar, %");
                        ui.add(
                            egui::TextEdit::singleline(&mut e.survey_bar)
                                .hint_text("not set")
                                .desired_width(70.0),
                        )
                        .on_hover_text(
                            "The precision the model's survey readings must have scored on the hand-read gold set. Empty: readings fill nothing",
                        );
                        ui.label("over at least");
                        ui.add(egui::DragValue::new(&mut e.survey_min_proposed).range(1..=1000))
                            .on_hover_text("The findings that precision must be measured over");
                        ui.label("findings");
                    });
                    ui.label(muted("Both rules are the team's and neither has a default. Until a model is scored on a hand-read gold set and a replication rule is set, every drug found is listed as a lead and none is emitted."));
                }
                Choice::Skip => {
                    ui.label(muted(
                        "If not used: the run reports the paralog route only, as before.",
                    ));
                }
                Choice::Unset => {}
            }
        });
    }

    /// The paper-reading choice (`D-081`). Returns whether Models was asked for.
    fn reading_card(&mut self, ui: &mut Ui) -> bool {
        let mut open = false;
        let ws = self.workspace.clone();
        let e = &mut self.evidence;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section(ui, "Paper reading by a model");
                crate::help::button(ui, crate::help::Help::PaperReading);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Read papers with a model").family(crate::theme::sans_medium()),
                );
                match e.reading {
                    Choice::Unset => badge(ui, "choose", Tone::Warn),
                    Choice::Use => badge(ui, "use", Tone::Good),
                    Choice::Skip => badge(ui, "don't use", Tone::Neutral),
                };
            });
            ui.label(muted("Engine L puts each sentence that states a magnitude for a candidate pair to the model, and checks every answer against the article. A reading fills Slot 2 only when this model has been scored on the gold set and cleared the bar."));
            ui.horizontal(|ui| {
                if ui
                    .radio(e.reading == Choice::Use, "Use")
                    .on_hover_text("Whether a model reads the papers for effect sizes")
                    .clicked()
                {
                    e.reading = Choice::Use;
                }
                if ui
                    .radio(e.reading == Choice::Skip, "Don't use")
                    .on_hover_text("Whether a model reads the papers for effect sizes")
                    .clicked()
                {
                    e.reading = Choice::Skip;
                }
            });
            match e.reading {
                Choice::Use => {
                    ui.horizontal(|ui| {
                        kv(
                            ui,
                            "Model",
                            match &e.reader {
                                Some(r) => mono(r.to_string()),
                                None => muted("none chosen"),
                            },
                        );
                        if widgets::ghost(ui, true, "Models…")
                            .on_hover_text("Sign in and choose the model that reads")
                            .clicked()
                        {
                            open = true;
                        }
                        crate::help::button(ui, crate::help::Help::ReaderModel);
                    });
                    if let Some(r) = &e.reader {
                        kv(
                            ui,
                            "Signed in",
                            if e.reader_signed_in {
                                RichText::new("yes")
                            } else {
                                muted(format!(
                                    "no: sign in to {} under Models",
                                    r.provider.label()
                                ))
                            },
                        );
                        if let Some(ws) = &ws {
                            kv(
                                ui,
                                "Gold-set score",
                                match ws.reading_trust(r) {
                                    Ok(t) => RichText::new(t.label()),
                                    Err(err) => muted(err),
                                },
                            );
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.label("Sentences per paper");
                        ui.add(egui::DragValue::new(&mut e.reading_max).range(1..=10))
                            .on_hover_text("The most sentences per paper put to the model");
                    });
                    ui.label(muted(match &e.reader {
                        Some(r) => format!("Each sentence read is one model call on your {} account. Readings already cached are not asked again.", r.provider.label()),
                        None => "Each sentence read is one model call on the signed-in account.".into(),
                    }));
                }
                Choice::Skip => {
                    ui.label(muted("If not used: no paper is read by a model, and Slot 2 comes only from the hand-entered measurements and direct screens."));
                }
                Choice::Unset => {}
            }
        });
        open
    }

    fn review_step(&mut self, ui: &mut Ui) {
        widgets::headline(ui, "Review");
        let (Some(ws), Some(case)) = (self.workspace.clone(), self.case.case()) else {
            ui.label(muted("Choose a workspace and a case first."));
            return;
        };
        let spec = self.evidence.spec(&ws);
        let file = self
            .case_file_for_run()
            .map(|f| relative_to(&f, &ws.root))
            .unwrap_or_default();
        card(ui, |ui| {
            section(ui, "This run");
            kv(
                ui,
                "Case",
                format!("{} · {}", case.case_id, case.disease_name),
            );
            kv(
                ui,
                "Gene",
                match self.case.resolved_gene() {
                    Some(g) => mono(format!("{} · {}", g.approved_symbol, g.gene.accession())),
                    None => muted("not resolved yet"),
                },
            );
            kv(
                ui,
                "Evidence",
                match spec.evidence {
                    EvidenceArm::AllHeld => "all evidence we hold",
                    EvidenceArm::BlindTest => "blind test: hand-entered measurements hidden",
                },
            );
            let used = |p: &Option<PathBuf>| {
                p.as_ref()
                    .map(|p| mono(p.display().to_string()))
                    .unwrap_or_else(|| muted("not used"))
            };
            kv(ui, "Protein structures", used(&spec.structures));
            {
                use dr_run::library::Role;
                let of = |role| used(&spec.path_of(role).map(Path::to_path_buf));
                kv(ui, "Paralog screen", of(Role::ParalogScreen));
                kv(ui, "EMA register", of(Role::NonUsApprovals));
                kv(ui, "L1000 cell lines", of(Role::CellLineRegister));
                kv(ui, "L1000 gene index", of(Role::L1000GeneIndex));
                let own: Vec<String> = spec
                    .sources_in(Role::CompoundMeasurements)
                    .map(|s| {
                        format!(
                            "{}{}",
                            s.path.display(),
                            if s.on_trial { " (on trial)" } else { "" }
                        )
                    })
                    .collect();
                kv(
                    ui,
                    "Your measurements",
                    if own.is_empty() {
                        muted("none")
                    } else {
                        mono(own.join("\n"))
                    },
                );
            }
            kv(
                ui,
                "Paper reading",
                match spec.reader() {
                    Some(r) => {
                        let trust = ws
                            .reading_trust(&r)
                            .map(|t| t.label())
                            .unwrap_or_else(|e| e);
                        mono(format!(
                            "{r}, up to {} sentence(s) per paper. {trust}{}",
                            spec.extract_max_statements
                                .map_or("an unrecorded number of".to_string(), |n| n.to_string()),
                            self.evidence.trust_changed_note(&ws, &r)
                        ))
                    }
                    None => muted("off"),
                },
            );
            kv(
                ui,
                "Literature survey",
                match &spec.survey {
                    Some(s) => mono(format!(
                        "fetch {} paper(s), read {}; replication rule {}; reader bar {}",
                        s.fetch_top,
                        s.read_top,
                        s.min_papers
                            .map_or("not set".to_string(), |n| format!("{n} paper(s)")),
                        s.bar.map_or("not set".to_string(), |b| format!(
                            "{:.1}% over {}",
                            b.min_precision * 100.0,
                            b.min_proposed
                        )),
                    )),
                    None => muted("off"),
                },
            );
            kv(
                ui,
                "Weights",
                match spec.path_of(dr_run::library::Role::Weights) {
                    Some(p) => mono(p.display().to_string()),
                    None => muted("the designed vector (hand-set; OQ-33)"),
                },
            );
            kv(
                ui,
                "Cache date",
                mono(format!(
                    "{} (UTC, which is what the cache keys on)",
                    chrono::Utc::now().date_naive()
                )),
            );
            ui.label(muted("Responses already cached under that date are replayed; anything else is fetched live and saved under it."));
            kv(
                ui,
                "Recorded to",
                mono(ws.store_path().display().to_string()),
            );
        });
        ui.add_space(space::S3);
        card(ui, |ui| {
            section(ui, "Equivalent command");
            let cmd = format!(
                "{} \"{}\"\n{}",
                if cfg!(windows) { "cd /d" } else { "cd" },
                ws.root.display(),
                spec.equivalent_command(&file, Some(&relative_to(&ws.store_path(), &ws.root)))
            );
            ui.label(mono(cmd.clone()));
            widgets::copy_button(ui, &cmd);
        });
        if let Some(e) = &self.error {
            ui.add_space(space::S3);
            widgets::callout(ui, Tone::Bad, |ui| {
                ui.label(e.as_str());
            });
        }
    }

    fn run_step(&mut self, ui: &mut Ui) {
        let Some(tracked) = self.watched() else {
            widgets::headline(ui, "Running");
            return;
        };
        widgets::headline(ui, &format!("Running {}", tracked.case_id));
        let run = &tracked.handle;
        let p = Palette::current(ui.ctx());
        card(ui, |ui| {
            for (stage, label) in [
                (
                    RunStage::SelectingTargetsAndCompounds,
                    "Layers 1–2 · choosing targets and compounds",
                ),
                (
                    RunStage::Verifying,
                    "Layer 3 · identity, direction, tissue and counter-evidence checks",
                ),
                (
                    RunStage::SurveyingLiterature,
                    "Literature survey · papers on the gene, and the disease-model route",
                ),
            ] {
                // Shown only for a run that surveys.
                if stage == RunStage::SurveyingLiterature && !run.surveys {
                    continue;
                }
                let order = |s: RunStage| match s {
                    RunStage::SelectingTargetsAndCompounds => 0,
                    RunStage::Verifying => 1,
                    RunStage::SurveyingLiterature => 2,
                };
                ui.horizontal(|ui| {
                    let state = match (run.stage, stage) {
                        (Some(s), t) if order(s) > order(t) => Some(true),
                        (Some(s), t) if s == t => None,
                        _ => Some(false),
                    };
                    match state {
                        Some(true) => {
                            badge(ui, "done", Tone::Good);
                        }
                        None if run.is_running() => {
                            ui.spinner();
                        }
                        None => {
                            badge(ui, "stopped", Tone::Warn);
                        }
                        Some(false) => {
                            badge(ui, "waiting", Tone::Neutral);
                        }
                    }
                    ui.label(RichText::new(label).color(p.fg));
                });
            }
        });
        ui.add_space(space::S3);
        card(ui, |ui| {
            section(ui, "Requests");
            let t = run.traffic();
            ui.label(mono(format!(
                "{} cached · {} live · {} absent · {} failed · {:.0}s",
                t.cache_hits,
                t.live_fetches,
                t.absent,
                t.failures,
                run.elapsed().as_secs_f32()
            )));
            ui.label(muted("A 404 is an answer and counts as absent. Failures are counted, never hidden: a run with any is recorded as short of data."));
            if let Some(id) = run.run_id {
                kv(ui, "Recording as run", mono(id.to_string()));
            }
        });
        if !run.notes.is_empty() {
            ui.add_space(space::S3);
            card(ui, |ui| {
                section(ui, "Loading said");
                for n in &run.notes {
                    ui.label(muted(n.clone()));
                }
            });
        }
        if let Some(e) = &tracked.error {
            ui.add_space(space::S3);
            widgets::callout(ui, Tone::Bad, |ui| {
                ui.label(e.as_str());
            });
        }
    }

    fn results_step(&mut self, ui: &mut Ui) -> Option<WizardAction> {
        let mut action = None;
        let Some((run_id, view)) = &self.result else {
            return None;
        };
        widgets::headline(ui, "Results");
        ui.horizontal_wrapped(|ui| {
            if let Some(id) = run_id {
                ui.label(muted(format!(
                    "Recorded as run {id}, now in the history on the left."
                )));
                if widgets::secondary(ui, true, "Inspect")
                    .on_hover_text("Open this run in the inspector")
                    .clicked()
                {
                    action = Some(WizardAction::OpenRun(*id));
                }
                if widgets::secondary(ui, true, "Compare with this case's previous run")
                    .on_hover_text("See what changed since this case last ran")
                    .clicked()
                {
                    action = Some(WizardAction::ComparePrevious {
                        run_id: *id,
                        case_id: view.report.case.case_id.clone(),
                    });
                }
            }
        });
        ui.add_space(space::S3);
        inspect::summary(ui, view);
        if view.abstention.is_some() {
            ui.add_space(space::S3);
            title(ui, "Proposed experiment");
            inspect::experiments(ui, &view.report);
        }
        action
    }
}

#[allow(clippy::too_many_arguments)]
fn input_row(
    ui: &mut Ui,
    name: &str,
    tip: &str,
    help: crate::help::Help,
    what: &str,
    if_skipped: &str,
    row: &mut InputRow,
    usable: bool,
    is_folder: bool,
    root: &Path,
    library: &[&LibraryChoice],
) {
    ui.add_space(space::S2);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(name).family(crate::theme::sans_medium()));
        match row.choice {
            Choice::Unset => {
                badge(ui, "choose", Tone::Warn);
            }
            Choice::Use => {
                badge(ui, "use", Tone::Good);
            }
            Choice::Skip => {
                badge(ui, "don't use", Tone::Neutral);
            }
        }
        crate::help::button(ui, help);
    });
    ui.label(muted(what.to_string()));
    ui.horizontal(|ui| {
        let r = ui
            .add_enabled(
                usable,
                egui::RadioButton::new(row.choice == Choice::Use, "Use"),
            )
            .on_hover_text(tip);
        if r.clicked() {
            row.choice = Choice::Use;
        }
        if !usable {
            r.on_disabled_hover_text("Not available on this machine.");
        }
        if ui
            .radio(row.choice == Choice::Skip, "Don't use")
            .on_hover_text(tip)
            .clicked()
        {
            row.choice = Choice::Skip;
        }
    });
    if !usable && row.choice != Choice::Skip {
        ui.label(muted(
            "Not available on this machine, so the only choice is not to use it.",
        ));
    }
    match row.choice {
        Choice::Use => {
            if !is_folder {
                if library.is_empty() {
                    ui.label(muted(
                        "Nothing in your data library for this yet. Add the file under Data, \
                         or point at it here.",
                    ));
                }
                for choice in library {
                    let path = choice.source.path.display().to_string();
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .radio(row.path == path, &choice.name)
                            .on_hover_text("Use this file from your data library")
                            .clicked()
                        {
                            row.path = path.clone();
                        }
                        ui.label(muted(choice.summary.clone()));
                        if !choice.ready {
                            badge(ui, "file moved or changed", Tone::Warn);
                        }
                    });
                }
            }
            path_field(ui, &mut row.path, is_folder, root);
        }
        Choice::Skip => {
            ui.label(muted(format!("If not used: {if_skipped}")));
        }
        Choice::Unset => {}
    }
}

fn path_field(ui: &mut Ui, path: &mut String, folder: bool, root: &Path) {
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(path)
                .font(egui::TextStyle::Monospace)
                .desired_width(380.0)
                .hint_text("path, relative to the workspace or absolute"),
        )
        .on_hover_text("Where the file is, relative to the workspace or absolute");
        if widgets::secondary(ui, true, "Browse…")
            .on_hover_text(if folder {
                "Pick the folder"
            } else {
                "Pick the file"
            })
            .clicked()
        {
            let d = rfd::FileDialog::new().set_directory(root);
            let picked = if folder {
                d.pick_folder()
            } else {
                d.pick_file()
            };
            if let Some(p) = picked {
                *path = relative_to(&p, root).display().to_string();
            }
        }
    });
}

/// `path` relative to `root` when it is inside it, so a recorded run's
/// inputs read the same on another machine with the workspace elsewhere.
pub fn relative_to(path: &Path, root: &Path) -> PathBuf {
    path.strip_prefix(root)
        .map(Path::to_path_buf)
        .unwrap_or_else(|_| path.to_path_buf())
}

pub fn private_case_path(ws: &Workspace, case: &CaseInput) -> PathBuf {
    ws.private_cases_dir()
        .join(format!("{}.yaml", case.case_id))
}

/// Write a case to the workspace's private folder (never `cases/`).
///
/// A file already holding a *different* case under that id is refused, not
/// overwritten: the earlier file may be another patient's case. `ours` is the
/// file this wizard session saved itself, which it may update.
pub fn save_private_case(
    ws: &Workspace,
    case: &CaseInput,
    ours: Option<&Path>,
) -> Result<PathBuf, String> {
    let dir = ws.private_cases_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let path = private_case_path(ws, case);
    if path.is_file() && ours != Some(path.as_path()) {
        match CaseInput::from_yaml_file(&path) {
            Ok(existing) if existing == *case => return Ok(path),
            _ => {
                return Err(format!(
                    "A different case is already saved as {}. Choose another case id; nothing was overwritten.",
                    path.display()
                ));
            }
        }
    }
    let yaml = serde_yml::to_string(case).map_err(|e| e.to_string())?;
    std::fs::write(&path, yaml).map_err(|e| format!("writing {}: {e}", path.display()))?;
    Ok(path)
}
