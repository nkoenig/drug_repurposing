//! What a run was given, and the one place those inputs are loaded.

use crate::library::{Loaded, Role, SourceRef, load_source};
use anyhow::{Context, Result};
use chrono::Utc;
use dr_core::disease_model::{Replication, SurveyBar, SurveyTrust, SurveyTrustScore};
use dr_core::evidence::CuratedEvidence;
use dr_core::transfer::{TransferPolicy, TransferThreshold};
use dr_layer1::Layer1Inputs;
use dr_layer2::Layer2Inputs;
use dr_layer2::extract::{ReadingTrust, ReadingTrustScore};
use dr_layer2::signature::{ScreenLibrary, ScreenSource};
use dr_rank::WeightVector;
use dr_sources::ema::{EmaLookup, EmaRegister};
use dr_sources::l1000_cells::{CellLineRegister, CellLines};
use dr_sources::lincs::L1000Index;
use dr_sources::paralog_redundancy::ParalogRedundancyLibrary;
use dr_sources::reader::ReaderModel;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// `dr layer3 run --max-targets`'s default.
pub const DEFAULT_MAX_TARGETS: usize = 2;
/// `dr layer3 run --sigcom-limit`'s default.
pub const DEFAULT_SIGCOM_LIMIT: usize = 3;
/// `--extract-max-statements`'s default.
pub const DEFAULT_EXTRACT_MAX_STATEMENTS: usize = 3;

/// Whether a run held this project's hand-entered measurements (`D-044`).
///
/// The names say what each arm is for. Holding them is the ordinary run: the
/// Rarebase screen is a measurement, cited to the document and figure it came
/// from. Withholding them is a test of what the pipeline finds for a case
/// that has no such measurement, which is every new case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceArm {
    /// Every measurement the project holds, including the hand-entered ones.
    AllHeld,
    /// The hand-entered measurements withheld (`--no-curated`).
    BlindTest,
}

impl EvidenceArm {
    pub fn curated(self) -> CuratedEvidence {
        match self {
            Self::AllHeld => CuratedEvidence::Admitted,
            Self::BlindTest => CuratedEvidence::Withheld,
        }
    }

    /// The same fact in the vocabulary the evidence store records (`D-072`).
    pub fn arm(self) -> dr_rank::Arm {
        match self {
            Self::AllHeld => dr_rank::Arm::Curated,
            Self::BlindTest => dr_rank::Arm::Blinded,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AllHeld => "all evidence",
            Self::BlindTest => "blind test",
        }
    }
}

/// Everything a case run is given apart from the case, as data.
///
/// Recorded with every run (store schema 3), so a past run can be repeated
/// with the same inputs and a reader can see what was loaded without parsing
/// a command line. The data files are [`SourceRef`]s, one per role and
/// several for compound measurements. A role with no source was not given
/// one, and [`Resolved`] turns that into the state that says so
/// (`EmaLookup::NotConfigured`, `CellLines::NotLoaded`), never into a
/// silent default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "InputSpecWire")]
pub struct InputSpec {
    /// The folder relative paths resolve from. Empty means the current
    /// directory, which is what the command line has always used.
    pub workspace: PathBuf,
    pub cache: PathBuf,
    pub evidence: EvidenceArm,
    /// Working directory for AlphaFold models and Foldseek (dimension 2).
    pub structures: Option<PathBuf>,
    /// The data files the run reads, each named by role and, once the run
    /// has loaded it, by the hash of its contents.
    pub sources: Vec<SourceRef>,
    pub transfer_threshold: Option<f64>,
    pub max_targets: usize,
    pub sigcom_limit: usize,
    /// Whether the paid model-extraction route was on. `--free-copies`,
    /// `--figures` and `--figure-trust` are not recorded; the console never
    /// turns them on.
    pub extract: bool,
    /// The model that read, under `extract` (`D-081`). `None` on a run
    /// recorded before readers could be chosen, which read with
    /// [`ReaderModel::scored_default`]; see [`InputSpec::reader`].
    #[serde(default)]
    pub reader: Option<ReaderModel>,
    /// The reader's trust score file, if the run was given one.
    #[serde(default)]
    pub reader_trust: Option<PathBuf>,
    /// The trust score the run read under, as loaded from `reader_trust`.
    /// Recorded because that file is rewritten by every re-score, so the
    /// path alone does not say what the run was given. `None` when no score
    /// was loaded, and on a run recorded before this field.
    #[serde(default)]
    pub reader_trust_score: Option<ReadingTrustScore>,
    /// Sentences read per paper under `extract`. `None` on a run recorded
    /// before `D-081`, which did not record it (`D-023`).
    #[serde(default)]
    pub extract_max_statements: Option<usize>,
    /// The literature survey the run makes (`D-084`). `None` when the run
    /// makes none, and on a run recorded before surveys.
    #[serde(default)]
    pub survey: Option<SurveySpec>,
}

/// The literature survey of the case's gene a run makes, and what its
/// disease-model route is allowed to do (`D-084`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurveySpec {
    /// Where surveys are kept, so a later run reuses what was fetched and
    /// read.
    pub dir: PathBuf,
    /// Papers listed by the search.
    pub limit: usize,
    /// Papers whose files are fetched, taken in the search's order from
    /// those PMC holds.
    pub fetch_top: usize,
    /// Fetched papers a model reads. Zero reads none, and then the route
    /// rests on what earlier runs read.
    pub read_top: usize,
    /// The model that reads them, through its signed-in tool. With none,
    /// nothing is read.
    pub reader: Option<ReaderModel>,
    /// Where that reader's signed-in tool is on this machine. Not recorded:
    /// it describes the machine, not the run.
    #[serde(skip)]
    pub reader_tool: Option<PathBuf>,
    /// The replication rule: independent papers that must report the
    /// improvement. `None` is "not set", and then nothing is emitted.
    pub min_papers: Option<usize>,
    /// The reader's score on the survey gold set, written by
    /// `dr literature score --write-trust`.
    pub trust_score: Option<PathBuf>,
    /// The bar that score must clear. The team's; there is no default.
    pub bar: Option<SurveyBar>,
}

impl SurveySpec {
    pub const DEFAULT_LIMIT: usize = 1000;
    pub const DEFAULT_FETCH_TOP: usize = 20;

    /// What the disease-model route may do under this spec. Refuses a score
    /// with no bar and a bar with no score: either alone would read as a
    /// measured trust and is not one (`D-028`).
    pub fn policy(&self, workspace: &Path) -> Result<(SurveyTrust, Replication)> {
        let replication = match self.min_papers {
            None => Replication::NotSet,
            Some(n) => Replication::at_least(n)
                .context("the replication rule must ask for at least one paper")?,
        };
        let trust = match (&self.trust_score, self.bar) {
            (None, None) => SurveyTrust::Unmeasured,
            (Some(_), None) => anyhow::bail!(
                "a survey trust score was given with no bar to clear; set the minimum \
                 precision and the minimum number of findings"
            ),
            (None, Some(_)) => {
                anyhow::bail!("a survey bar was given with no trust score to hold to it")
            }
            (Some(path), Some(bar)) => {
                if !(bar.min_precision > 0.0 && bar.min_precision <= 1.0) {
                    anyhow::bail!("the survey bar's precision must be above 0 and at most 1");
                }
                let path = if path.is_absolute() {
                    path.clone()
                } else {
                    workspace.join(path)
                };
                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("reading survey trust score {}", path.display()))?;
                let score: SurveyTrustScore = serde_json::from_str(&text)
                    .with_context(|| format!("{} is not a survey trust score", path.display()))?;
                SurveyTrust::Measured { score, bar }
            }
        };
        Ok((trust, replication))
    }

    /// Search and fetch only: no model reads, no rule, no score.
    pub fn search_and_fetch(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            limit: Self::DEFAULT_LIMIT,
            fetch_top: Self::DEFAULT_FETCH_TOP,
            read_top: 0,
            reader: None,
            reader_tool: None,
            min_papers: None,
            trust_score: None,
            bar: None,
        }
    }
}

/// [`InputSpec`] as stored, including the four path fields a run recorded
/// before sources were a list. Those read back as sources with no hash and
/// no format, which is what such a run recorded about them (`D-023`).
#[derive(Deserialize)]
struct InputSpecWire {
    workspace: PathBuf,
    cache: PathBuf,
    evidence: EvidenceArm,
    structures: Option<PathBuf>,
    #[serde(default)]
    sources: Vec<SourceRef>,
    #[serde(default)]
    redundancy: Option<PathBuf>,
    #[serde(default)]
    ema: Option<PathBuf>,
    #[serde(default)]
    weights: Option<PathBuf>,
    #[serde(default)]
    l1000_cell_info: Option<PathBuf>,
    transfer_threshold: Option<f64>,
    max_targets: usize,
    sigcom_limit: usize,
    extract: bool,
    #[serde(default)]
    reader: Option<ReaderModel>,
    #[serde(default)]
    reader_trust: Option<PathBuf>,
    #[serde(default)]
    reader_trust_score: Option<ReadingTrustScore>,
    #[serde(default)]
    extract_max_statements: Option<usize>,
    #[serde(default)]
    survey: Option<SurveySpec>,
}

impl From<InputSpecWire> for InputSpec {
    fn from(w: InputSpecWire) -> Self {
        let mut sources = w.sources;
        for (role, path) in [
            (Role::ParalogScreen, w.redundancy),
            (Role::NonUsApprovals, w.ema),
            (Role::CellLineRegister, w.l1000_cell_info),
            (Role::Weights, w.weights),
        ] {
            if let Some(path) = path {
                sources.push(SourceRef::at(role, path));
            }
        }
        Self {
            workspace: w.workspace,
            cache: w.cache,
            evidence: w.evidence,
            structures: w.structures,
            sources,
            transfer_threshold: w.transfer_threshold,
            max_targets: w.max_targets,
            sigcom_limit: w.sigcom_limit,
            extract: w.extract,
            reader: w.reader,
            reader_trust: w.reader_trust,
            reader_trust_score: w.reader_trust_score,
            extract_max_statements: w.extract_max_statements,
            survey: w.survey,
        }
    }
}

impl InputSpec {
    /// A spec with every optional input unset, for `workspace`.
    pub fn new(
        workspace: impl Into<PathBuf>,
        cache: impl Into<PathBuf>,
        evidence: EvidenceArm,
    ) -> Self {
        Self {
            workspace: workspace.into(),
            cache: cache.into(),
            evidence,
            structures: None,
            sources: Vec::new(),
            transfer_threshold: None,
            max_targets: DEFAULT_MAX_TARGETS,
            sigcom_limit: DEFAULT_SIGCOM_LIMIT,
            extract: false,
            reader: None,
            reader_trust: None,
            reader_trust_score: None,
            extract_max_statements: Some(DEFAULT_EXTRACT_MAX_STATEMENTS),
            survey: None,
        }
    }

    /// The sources given in `role`, in the order they were given.
    pub fn sources_in(&self, role: Role) -> impl Iterator<Item = &SourceRef> {
        self.sources.iter().filter(move |s| s.role == role)
    }

    /// The path of the one source in `role`, if the run has one.
    pub fn path_of(&self, role: Role) -> Option<&Path> {
        self.sources_in(role).next().map(|s| s.path.as_path())
    }

    /// Whether two runs were given the same files in `role`: by contents
    /// where both recorded a hash, and by path where either did not.
    pub fn same_sources(&self, other: &Self, role: Role) -> bool {
        let a: Vec<&SourceRef> = self.sources_in(role).collect();
        let b: Vec<&SourceRef> = other.sources_in(role).collect();
        a.len() == b.len()
            && a.iter().zip(&b).all(|(x, y)| match (&x.sha256, &y.sha256) {
                (Some(h), Some(k)) => h == k,
                _ => x.path == y.path,
            })
    }

    /// Give the run `path` in `role`: added to the others for a role that
    /// takes several, and in place of the current one otherwise.
    pub fn set(&mut self, role: Role, path: impl Into<PathBuf>) {
        self.put(SourceRef::at(role, path));
    }

    /// [`InputSpec::set`] with a source that may already carry its hash.
    pub fn put(&mut self, source: SourceRef) {
        if !source.role.allows_many() {
            self.clear(source.role);
        }
        self.sources.push(source);
    }

    /// Give the run nothing in `role`.
    pub fn clear(&mut self, role: Role) {
        self.sources.retain(|s| s.role != role);
    }

    /// The model that reads under `extract`. A run recorded before readers
    /// could be chosen names none, and the only reader then was the scored
    /// default, so that is a fact about the run and not a default.
    pub fn reader(&self) -> Option<ReaderModel> {
        self.extract.then(|| {
            self.reader
                .clone()
                .unwrap_or_else(ReaderModel::scored_default)
        })
    }

    /// Whether this run read papers before `D-081`: its readings filled
    /// Slot 2 with no trust score, and its statement cap was not recorded,
    /// so no run today repeats it.
    pub fn read_before_readers_were_gated(&self) -> bool {
        self.extract && self.reader.is_none()
    }

    /// Where a path the spec names actually is. An absolute path is itself; a
    /// relative one is under the workspace.
    pub fn resolve_path(&self, p: &Path) -> PathBuf {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.workspace.join(p)
        }
    }

    /// The root the run reads bundled data from (the L1000 gene index).
    pub fn run_root(&self) -> PathBuf {
        if self.workspace.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            self.workspace.clone()
        }
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.resolve_path(&self.cache)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("an InputSpec always serializes")
    }

    pub fn from_json(json: &str) -> Result<Self> {
        serde_json::from_str(json).context("reading a recorded run's inputs")
    }

    /// The `dr` command that runs this spec on `case_file`, from the
    /// workspace directory. Every screen in the console has one, so nothing the
    /// console shows depends on the console to reproduce.
    pub fn equivalent_command(&self, case_file: &Path, store: Option<&Path>) -> String {
        let mut args: Vec<String> = vec!["dr".into()];
        let mut flag = |name: &str, value: &Path| {
            args.push(format!("--{name}"));
            args.push(quote(&value.display().to_string()));
        };
        flag("cache", &self.cache);
        if let Some(p) = &self.structures {
            flag("structures", p);
        }
        // A table read through a mapping is named by its library entry: a
        // path alone would lose the mapping.
        let mut entries = Vec::new();
        for role in Role::ALL {
            for source in self.sources_in(role) {
                match (&source.mapping, &source.sha256) {
                    (Some(_), Some(hash)) => entries.push(hash.as_str()[..12].to_string()),
                    _ => flag(role.flag(), &source.path),
                }
            }
        }
        if let Some(p) = store {
            flag("store", p);
        }
        for id in entries {
            args.push(format!("--source {id}"));
        }
        if let Some(t) = self.transfer_threshold {
            args.push(format!("--transfer-threshold {t}"));
        }
        if self.evidence == EvidenceArm::BlindTest {
            args.push("--no-curated".into());
        }
        if let Some(reader) = self.reader() {
            args.push("--extract".into());
            args.push(format!("--reader {reader}"));
            if let Some(p) = &self.reader_trust {
                args.push("--reader-trust".into());
                args.push(quote(&p.display().to_string()));
            }
            if let Some(n) = self
                .extract_max_statements
                .filter(|n| *n != DEFAULT_EXTRACT_MAX_STATEMENTS)
            {
                args.push(format!("--extract-max-statements {n}"));
            }
        }
        if let Some(survey) = &self.survey {
            args.push("--survey".into());
            args.push("--survey-dir".into());
            args.push(quote(&survey.dir.display().to_string()));
            if survey.fetch_top != SurveySpec::DEFAULT_FETCH_TOP {
                args.push(format!("--survey-fetch {}", survey.fetch_top));
            }
            if let (Some(reader), true) = (&survey.reader, survey.read_top > 0) {
                args.push(format!("--survey-read {}", survey.read_top));
                // One `--reader` serves both; a run that also extracts has
                // already named it.
                if self.reader().is_none() {
                    args.push(format!("--reader {reader}"));
                }
            }
            if let Some(n) = survey.min_papers {
                args.push(format!("--survey-min-papers {n}"));
            }
            if let (Some(score), Some(bar)) = (&survey.trust_score, survey.bar) {
                args.push("--survey-trust".into());
                args.push(quote(&score.display().to_string()));
                args.push(format!("--survey-bar {}", bar.min_precision));
                args.push(format!("--survey-min-proposed {}", bar.min_proposed));
            }
        }
        args.push("layer3 run".into());
        args.push(quote(&case_file.display().to_string()));
        if self.max_targets != DEFAULT_MAX_TARGETS {
            args.push(format!("--max-targets {}", self.max_targets));
        }
        if self.sigcom_limit != DEFAULT_SIGCOM_LIMIT {
            args.push(format!("--sigcom-limit {}", self.sigcom_limit));
        }
        args.join(" ")
    }
}

fn quote(s: &str) -> String {
    if s.chars().any(char::is_whitespace) {
        format!("\"{s}\"")
    } else {
        s.to_string()
    }
}

impl Resolved {
    /// `spec` as it should be recorded: with each source's contents hash and
    /// format, and the trust score this run actually loaded, not only the
    /// paths they came from.
    pub fn recorded(&self, spec: &InputSpec) -> InputSpec {
        let mut s = spec.clone();
        s.sources = self.sources.clone();
        s.reader_trust_score = match &self.reading_trust {
            ReadingTrust::Measured(score) => Some(score.clone()),
            ReadingTrust::Unmeasured => None,
        };
        s
    }
}

/// An [`InputSpec`] with its files loaded, ready to hand to a run.
pub struct Resolved {
    pub redundancy: Option<ParalogRedundancyLibrary>,
    pub structures: Option<PathBuf>,
    pub weights: WeightVector,
    pub ema: Option<EmaRegister>,
    pub cells: Option<CellLineRegister>,
    /// The L1000 gene index; `None` when the run was given none, and then
    /// [`Resolved::layer2_inputs`] passes an empty one and `notes` says so.
    pub l1000: Option<L1000Index>,
    l1000_or_empty: L1000Index,
    /// Every direct measurement the run may use: the project's own when the
    /// arm holds them, then each compound-measurement source in order.
    pub screens: ScreenLibrary,
    /// The spec's sources as loaded, each with its hash and format.
    pub sources: Vec<SourceRef>,
    kg_root: PathBuf,
    pub transfer: TransferPolicy,
    pub curated: CuratedEvidence,
    pub arm: dr_rank::Arm,
    /// Whether the reader's verified readings may fill Slot 2 (`D-081`).
    pub reading_trust: ReadingTrust,
    /// What loading said, in order, for the caller to show: the command line
    /// prints these to stderr and the console puts them on the review screen.
    pub notes: Vec<String>,
    /// What the survey's disease-model route may do; `None` when the run
    /// makes no survey.
    pub survey_policy: Option<(SurveyTrust, Replication)>,
}

/// Appended to the citation of every measurement read from a source that is
/// on trial, so a report that quotes the citation carries the label.
pub const ON_TRIAL_MARK: &str = " [supplied by the user; on trial]";

/// Make measurements read from a file the user gave say where they came
/// from, and drop the ones the file itself contradicts.
///
/// - An entry that names no source is cited to the file, never to a source
///   this project holds.
/// - While the file is on trial, every entry's citation carries
///   [`ON_TRIAL_MARK`], and a PMID the file states is quoted in that citation
///   and not used as the citation: nobody here has read that paper.
/// - Rows for one compound and gene that disagree in direction are all left
///   out. Picking the ones that agree with a route would be choosing the
///   answer.
///
/// Returns a note for each thing left out.
fn user_supplied(lib: &mut ScreenLibrary, source: &SourceRef) -> Vec<String> {
    let file = source.sha256.as_ref().map_or_else(
        || "a user file".to_string(),
        |h| format!("file {}", h.short()),
    );
    for e in &mut lib.entries {
        let cited = e.source.get_or_insert_with(|| ScreenSource {
            name: file.clone(),
            as_of: Utc::now(),
        });
        if source.on_trial {
            if let Some(pmid) = e.pmid.take() {
                cited.name.push_str(&format!(", which cites PMID {pmid}"));
            }
            cited.name.push_str(ON_TRIAL_MARK);
        }
    }
    let pair = |e: &dr_layer2::signature::ScreenEntry| {
        (
            e.compound.trim().to_lowercase(),
            e.target_ncbi_gene_id,
            e.target_symbol.clone(),
        )
    };
    let mut directions: BTreeMap<_, (usize, usize)> = BTreeMap::new();
    for e in &lib.entries {
        let d = directions.entry(pair(e)).or_default();
        if e.log2_fold_change > 0.0 {
            d.0 += 1;
        } else if e.log2_fold_change < 0.0 {
            d.1 += 1;
        }
    }
    let mut notes = Vec::new();
    for ((compound, gene_id, symbol), (up, down)) in &directions {
        if *up > 0 && *down > 0 {
            let gene = gene_id.map_or_else(|| symbol.clone(), |id| format!("gene {id}"));
            notes.push(format!(
                "note: {file} has {up} row(s) where {compound} raises {gene} and {down} where it lowers it. None of them was used"
            ));
        }
    }
    lib.entries.retain(|e| {
        let (up, down) = directions[&pair(e)];
        up == 0 || down == 0
    });
    notes
}

impl Resolved {
    pub fn load(spec: &InputSpec) -> Result<Self> {
        let mut notes = Vec::new();
        let mut redundancy = None;
        let mut ema = None;
        let mut cells = None;
        let mut l1000 = None;
        let mut weights = None;
        let mut screens = ScreenLibrary::for_run(spec.evidence.curated());
        let mut sources = Vec::new();
        for source in &spec.sources {
            if !source.role.allows_many() && spec.sources_in(source.role).count() > 1 {
                anyhow::bail!(
                    "the run names more than one {}; it takes one",
                    source.role.label()
                );
            }
            let (recorded, loaded, note) = load_source(source, &spec.resolve_path(&source.path))?;
            notes.push(note);
            match loaded {
                Loaded::ParalogScreen(l) => redundancy = Some(l),
                Loaded::NonUsApprovals(r) => ema = Some(r),
                Loaded::CellLineRegister(r) => cells = Some(r),
                Loaded::L1000GeneIndex(i) => l1000 = Some(i),
                Loaded::CompoundMeasurements(mut s) => {
                    notes.extend(user_supplied(&mut s, &recorded));
                    screens.entries.extend(s.entries);
                }
                Loaded::Weights(w) => weights = Some(w),
            }
            sources.push(recorded);
        }
        if l1000.is_none() {
            notes.push(format!(
                "note: no L1000 gene index was given. {}",
                Role::L1000GeneIndex.when_empty()
            ));
        }
        let structures = match &spec.structures {
            Some(p) => {
                let (dir, note) = prepare_structure_dir(&spec.resolve_path(p))?;
                notes.extend(note);
                Some(dir)
            }
            None => None,
        };
        let transfer = match spec.transfer_threshold {
            Some(v) => TransferPolicy::Threshold {
                at_least: TransferThreshold::new(v).map_err(|e| anyhow::anyhow!(e))?,
            },
            None => TransferPolicy::NotSet,
        };
        let reading_trust = match (spec.reader(), &spec.reader_trust) {
            (Some(reader), Some(p)) => {
                let path = spec.resolve_path(p);
                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("reading trust score {}", path.display()))?;
                let score: ReadingTrustScore = serde_json::from_str(&text)
                    .with_context(|| format!("parsing trust score {}", path.display()))?;
                ReadingTrust::measured(score, &reader)
                    .map_err(|e| anyhow::anyhow!(e))
                    .with_context(|| format!("trust score {}", path.display()))?
            }
            (None, Some(_)) => {
                notes.push("note: --reader-trust takes effect only with --extract".into());
                ReadingTrust::Unmeasured
            }
            (_, None) => ReadingTrust::Unmeasured,
        };
        let survey_policy = match &spec.survey {
            None => None,
            Some(s) => {
                let (trust, replication) = s.policy(&spec.workspace)?;
                notes.push(format!(
                    "literature survey: on. Disease-model route: reader trust {}; replication \
                     rule {}.",
                    trust.describe(),
                    replication.describe()
                ));
                Some((trust, replication))
            }
        };
        Ok(Self {
            survey_policy,
            reading_trust,
            redundancy,
            structures,
            weights: weights.unwrap_or_else(WeightVector::designed),
            ema,
            cells,
            l1000,
            l1000_or_empty: L1000Index::default(),
            screens,
            sources,
            kg_root: spec.run_root(),
            transfer,
            curated: spec.evidence.curated(),
            arm: spec.evidence.arm(),
            notes,
        })
    }

    pub fn layer1_inputs(&self) -> Layer1Inputs<'_> {
        Layer1Inputs {
            redundancy: self.redundancy.as_ref(),
            structure_dir: self.structures.as_deref(),
            weights: &self.weights,
        }
    }

    pub fn layer2_inputs(&self) -> Layer2Inputs<'_> {
        Layer2Inputs {
            l1000: self.l1000.as_ref().unwrap_or(&self.l1000_or_empty),
            screens: &self.screens,
            kg_root: &self.kg_root,
        }
    }

    pub fn ema_lookup(&self) -> EmaLookup<'_> {
        match self.ema.as_ref() {
            Some(r) => EmaLookup::Register(r),
            None => EmaLookup::NotConfigured,
        }
    }

    pub fn cell_lines(&self) -> CellLines<'_> {
        match self.cells.as_ref() {
            Some(r) => CellLines::Register(r),
            None => CellLines::NotLoaded,
        }
    }
}

/// Create the structure working directory, and say when Foldseek is missing:
/// dimension 2 then reports Unscored rather than being estimated.
pub fn prepare_structure_dir(dir: &Path) -> Result<(PathBuf, Option<String>)> {
    std::fs::create_dir_all(dir)
        .with_context(|| format!("creating structure working directory {}", dir.display()))?;
    let note = (!dr_sources::foldseek::is_available()).then(|| {
        "warning: --structures was given but the `foldseek` binary is not on PATH. \
         Dimension 2 (structural similarity) will report Unscored rather than being \
         estimated. Install from https://github.com/steineggerlab/foldseek."
            .to_string()
    });
    Ok((dir.to_path_buf(), note))
}
