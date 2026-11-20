//! Engine S — Measured signature (`ARCHITECTURE.md` §4).
//!
//! Enforces three architectural rules:
//! 1. **The landmark check goes first (`D-009`):** Before querying any L1000-derived
//!    source (SigCom LINCS), check the target gene against [`L1000Index`]
//!    (`GSE92742_Broad_LINCS_gene_info.txt.gz`). Targets in [`L1000Tier::WeaklyImputed`]
//!    (`lm=0, bing=0` or absent, such as `CDKL5` and `ADSS1`) are blocked from
//!    L1000 querying so imputed noise never enters ranking.
//! 2. **Full-transcriptome measured screens (`Rarebase NGN2 neurons`, `Tahoe-100M`)**
//!    are evaluated independently of L1000 imputation and carry their cell-type context.
//! 3. **Where no tissue-relevant measured source covers a target, emit a
//!    [`ProposedScreen`]** rather than a fabricated or weakly-imputed score.

use crate::replication::{GeneRankObservation, Nomination, ReplicationTable, TissueReplication};
use crate::transfer::{TransferEvidence, TransferGap};
use chrono::{TimeZone, Utc};
use dr_core::candidate::Slot;
use dr_core::compound::CompoundRef;
use dr_core::evidence::{
    CuratedEvidence, Direction, EffectError, ExperimentalCondition, Levels, Measurand,
    MeasuredEffect,
};
use dr_core::gene::GeneRef;
use dr_core::gene_class::GeneClass;
use dr_core::ids::{Accession, Pmid};
use dr_core::provenance::{DbSource, L1000Tier, Provenance};
use dr_core::screen::{
    AssembledShortlist, CellModel, PathwayComparator, ScreenReadouts, Shortlist,
};
use dr_core::tissue::Tissue;
use dr_sources::l1000_cells::CellLines;
use dr_sources::lincs::{self, L1000Index, LincsError, SigComRankHit, SigComSignature};
use dr_sources::{CacheKey, Fetcher};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum SignatureError {
    #[error("HTTP fetch failed: {0}")]
    Http(#[from] dr_sources::http::FetchError),
    #[error("LINCS/SigCom error: {0}")]
    Lincs(#[from] LincsError),
    #[error("invalid measured effect: {0}")]
    Effect(#[from] EffectError),
    #[error("reading screen YAML at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("parsing screen YAML: {0}")]
    Yaml(#[from] serde_yml::Error),
    #[error(
        "SigCom returned {limit} signatures for cell line {cell_line}, the request's ceiling; \
         the list may be truncated, so it is refused rather than used partially"
    )]
    SignatureListTruncated { cell_line: String, limit: usize },
    #[error(
        "screen entry {compound} -> {target_symbol} names no source document; a magnitude \
         whose document nobody recorded is how two of this project's three hand-entered anchor \
         measurements came to have no source anywhere (`D-057`)"
    )]
    UnsourcedScreenEntry {
        compound: String,
        target_symbol: String,
    },
}

/// Source class of a signature measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureSourceKind {
    /// Direct RNA-seq / qPCR screen in a disease-relevant cell model (e.g. Rarebase NGN2 neurons).
    DirectCellScreen,
    /// Full-transcriptome scRNA-seq perturbation in cancer cell lines (Tahoe-100M).
    /// Demoted to a shortlist prior for non-oncology tissues per `OQ-1`.
    CancerLineFullTranscriptome,
    /// L1000-derived perturbation signature from SigCom LINCS (must be `Landmark` or `Bing`).
    SigComLincsL1000,
}

/// What a perturbation hit knows about its own magnitude.
///
/// Two states, not an `Option`, because the second one carries something: a
/// direction we trust and a named statistic that is *not* an effect size
/// (`D-033`). Collapsing it to `None` would throw away the direction; collapsing
/// it to a `MeasuredEffect` — which is what the code did — invents a magnitude.
///
/// Only [`Self::Quantified`] can fill Slot 2. Invariant 1 wants an effect size
/// with a citation, and an unfilled slot blocks emission by design, so a
/// plausible-looking number is strictly worse here than no number at all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectEvidence {
    /// A real measured effect size: a fold change from a screen or an assay.
    Quantified(Box<MeasuredEffect>),
    /// The perturbation moved the target in this direction, and nothing in the
    /// retrieved data says by how much. `statistic` names what we do have, so
    /// the report can say why Slot 2 is unfilled rather than merely that it is.
    ///
    /// `provenance` is carried even though no effect size is: the retrieval
    /// happened, it has a source and a query date, and invariant 4 is about the
    /// query rather than about whether we liked the answer. Dropping it here
    /// would make "we asked and got no magnitude" indistinguishable from "we
    /// never asked".
    DirectionOnly {
        direction: Direction,
        statistic: String,
        provenance: Provenance,
    },
}

impl EffectEvidence {
    /// The measured effect, if there is one. `None` is Slot 2 unfilled.
    pub fn quantified(&self) -> Option<&MeasuredEffect> {
        match self {
            Self::Quantified(e) => Some(e.as_ref()),
            Self::DirectionOnly { .. } => None,
        }
    }

    pub fn direction(&self) -> Direction {
        match self {
            Self::Quantified(e) => e.direction(),
            Self::DirectionOnly { direction, .. } => *direction,
        }
    }

    /// The measurement *system* — the cell line or model — which exists for
    /// both states. Slot 3 reads this and never needs the magnitude.
    ///
    /// The dose and timepoint are not here: they are the experiment inside the
    /// system and live in [`Self::condition`] (`D-048`).
    pub fn context(&self) -> &str {
        match self {
            Self::Quantified(e) => e.context(),
            Self::DirectionOnly { statistic, .. } => statistic,
        }
    }

    /// Which experiment inside [`Self::context`] produced the magnitude.
    ///
    /// [`ExperimentalCondition::Unstated`] for a direction-only hit, which has
    /// no magnitude for a condition to qualify.
    pub fn condition(&self) -> ExperimentalCondition {
        match self {
            Self::Quantified(e) => e.condition().clone(),
            Self::DirectionOnly { .. } => ExperimentalCondition::Unstated,
        }
    }

    /// The provenance of the retrieval this came from, in either state.
    pub fn provenance(&self) -> &Provenance {
        match self {
            Self::Quantified(e) => e.provenance(),
            Self::DirectionOnly { provenance, .. } => provenance,
        }
    }

    /// One line for a report, naming the gap where there is one.
    pub fn summary(&self) -> String {
        match self {
            Self::Quantified(e) => format!(
                "{:.2}x (log2FC={:+.2})",
                e.fold_change(),
                e.log2_fold_change()
            ),
            Self::DirectionOnly {
                direction,
                statistic,
                ..
            } => format!("{direction:?}, magnitude not measured ({statistic})"),
        }
    }
}

/// One compound perturbation hit from Engine S.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignatureCompoundHit {
    pub compound: String,
    pub source_kind: SignatureSourceKind,
    pub cell_line_or_model: String,
    pub dose: Option<String>,
    pub timepoint: Option<String>,
    /// True when measured in a cell type matching the disease target tissue
    /// (e.g. NGN2 neurons for brain, myotubes for skeletal muscle), false when
    /// measured in an unrelated cancer cell line (e.g. PC3 prostate cancer).
    pub tissue_matched: bool,
    pub effect: EffectEvidence,
    /// Whether the drug's effect replicates across its own signatures in the
    /// target tissue (`D-062`). A tissue-matched L1000 hit fills Slot 3 only
    /// when it does.
    #[serde(default)]
    pub tissue_replication: TissueReplication,
    /// For a hit outside the case's tissue: whether it can be carried there,
    /// and at what measured weight (`D-067`).
    #[serde(default)]
    pub transfer: TransferEvidence,
}

/// What Engine S's tissue route found (`D-062`): a replication test for every
/// drug profiled in each target tissue's cell lines, and the drugs it reports.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TissueRanking {
    pub tables: Vec<ReplicationTable>,
    pub hits: Vec<TissueRankHit>,
}

impl TissueRanking {
    /// No tissue route ran: the case has no tissue with L1000 cell lines, or
    /// the gene is outside L1000's usable tiers.
    pub fn none() -> Self {
        Self::default()
    }

    fn replication_for(&self, compound: &str, cell_line: &str) -> TissueReplication {
        self.tables
            .iter()
            .filter(|t| t.covers_cell_line(cell_line))
            .find_map(|t| t.test_for(compound))
            .map_or(TissueReplication::NotTested, |t| {
                TissueReplication::Tested(t.clone())
            })
    }
}

/// A drug the tissue route reports, with its most extreme signature.
#[derive(Debug, Clone, PartialEq)]
pub struct TissueRankHit {
    pub nomination: Nomination,
    pub maxrank: u32,
    pub signature: SigComSignature,
    pub provenance: Provenance,
}

/// Recommended wet-lab screen when no tissue-matched direct measurement covers
/// a target.
///
/// Since `D-073` this is the output that can change a verdict: no corroboration
/// between the sources this project can reach fills Slot 2, so what moves a
/// case is a new measurement, and this names it. `D-074` makes it say what the
/// measurement would reach and which drugs are waiting on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposedScreen {
    pub target: GeneRef,
    pub direction: Direction,
    /// What the target's product does, and therefore what counts as showing it
    /// works (`D-044`). A required *constructor* argument, so no code path can
    /// build a screen without one; the serde default exists only so a report
    /// written before `D-074` still loads, and it loads as
    /// [`GeneClass::Unclassified`] rather than as a class nobody recorded.
    #[serde(default)]
    pub target_class: GeneClass,
    /// The model to run in, and the tissue category that chose it.
    #[serde(default = "CellModel::not_recorded")]
    pub cell_model: CellModel,
    /// What to measure, in Slot 2's vocabulary, and what each arm reaches.
    #[serde(default = "ScreenReadouts::not_recorded")]
    pub readouts: ScreenReadouts,
    pub rationale: String,
    /// Approved drugs this run already considered for this target, with what
    /// blocks each. [`Shortlist::NotAssembled`] until Layer 3 applies the
    /// approval gate, which is not the same as an empty shortlist (`D-023`).
    #[serde(default)]
    pub shortlist: Shortlist,
    /// Approved drugs whose Slot 3 rests on a tumour-line transfer the run's
    /// policy did not admit (`D-058`: below the threshold, a screen entry).
    /// Filled by Layer 3, which applies the policy.
    #[serde(default)]
    pub transfer_leads: Vec<TransferLead>,
}

/// A drug worth testing in the case's tissue because a tumour line moved the
/// target its way, at a weight too low to fill Slot 3 (`D-067`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferLead {
    pub compound: String,
    pub transferred: dr_core::transfer::TransferredTissue,
    pub decision: dr_core::transfer::TransferDecision,
}

impl ProposedScreen {
    /// A screen for `target`, with the cell model derived from the case's
    /// tissues and both readout arms derived from `class`.
    pub fn new(
        target: GeneRef,
        direction: Direction,
        class: GeneClass,
        target_tissues: &[String],
        rationale: String,
    ) -> Self {
        Self {
            target,
            direction,
            target_class: class,
            cell_model: CellModel::for_tissues(target_tissues),
            readouts: ScreenReadouts::for_class(class),
            rationale,
            shortlist: Shortlist::NotAssembled,
            transfer_leads: Vec::new(),
        }
    }

    /// A screen for `target` that exists only to carry transfer leads: the
    /// target has a tissue-matched direct measurement, so Engine S proposed
    /// none, and a lead for another drug still wants testing.
    pub fn for_transfer_leads(
        target: GeneRef,
        direction: Direction,
        class: GeneClass,
        target_tissues: &[String],
    ) -> Self {
        Self::new(
            target,
            direction,
            class,
            target_tissues,
            "Drugs a tumour-line signature moved this target's way, at a transfer weight below \
             the run's threshold (`D-067`); confirm in the case's tissue."
                .into(),
        )
    }

    /// The slots a result from this screen could fill.
    ///
    /// Slot 2 when the abundance arm's measurand can fill it *and* the result
    /// carries [`dr_core::screen::SLOT2_RESULT_REQUIREMENTS`] — which is why
    /// the report prints them. Slot 3 only when a tissue category chose the
    /// cell model: tissue context is a match between two categories
    /// (invariant 6), and a generic model has no category to match. Never
    /// Slot 1 or Slot 4, because neither is a question about a measurement in
    /// a cell.
    pub fn fills(&self) -> Vec<Slot> {
        let mut slots = Vec::new();
        if self.readouts.abundance.fills_slot2() {
            slots.push(Slot::CompoundToTarget);
        }
        if self.cell_model.can_satisfy_tissue_context() {
            slots.push(Slot::TissueContext);
        }
        slots.sort_unstable();
        slots
    }

    /// Assemble the shortlist from what the run already holds: one
    /// `(compound, blocking slots)` pair per candidate it considered for this
    /// target (`D-074`), plus the case's pathway comparators (`D-079`).
    ///
    /// Both populations arrive here together because both are known only in
    /// Layer 3, which is where invariant 7 resolves a compound — and they
    /// stay apart inside, because a comparator was never considered for this
    /// target.
    pub fn assemble_shortlist(
        &mut self,
        considered: impl IntoIterator<Item = (CompoundRef, Vec<Slot>)>,
        comparators: impl IntoIterator<Item = PathwayComparator>,
    ) {
        let fills = self.fills();
        self.shortlist = Shortlist::Assembled(AssembledShortlist::assemble(
            considered,
            &fills,
            comparators,
        ));
    }
}

/// Full Engine S output for a single target gene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TargetSignatureReport {
    pub target: GeneRef,
    pub direction: Direction,
    pub l1000_tier: L1000Tier,
    pub l1000_matched_symbol: Option<String>,
    pub l1000_queried: bool,
    pub hits: Vec<SignatureCompoundHit>,
    pub proposed_screen: Option<ProposedScreen>,
}

/// One entry in a local/curated measured screen YAML file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenEntry {
    pub compound: String,
    pub target_symbol: String,
    pub target_ncbi_gene_id: u32,
    pub log2_fold_change: f64,
    /// What the fold change measures (`D-041`). No serde default: a screen
    /// library loaded from YAML must state it, because a magnitude whose
    /// measurand we assumed is the defect this field exists to prevent.
    pub measurand: Measurand,
    /// Where the target sits in absolute terms (`D-044`). No serde default,
    /// for `D-043`'s reason: a screen library that does not say what its fold
    /// change was a fold *of* has stated a ratio and nothing else.
    pub levels: Levels,
    pub padj: Option<f64>,
    pub cell_model: String,
    pub dose: Option<String>,
    pub timepoint: Option<String>,
    /// Tissues this measurement speaks to, as categories (`D-032`).
    /// Was `tissue_keywords: Vec<String>` matched by substring, which is how
    /// `Kidney_Cortex` came to satisfy a `cortex` keyword.
    pub tissues: Vec<Tissue>,
    pub source_kind: SignatureSourceKind,
    pub pmid: Option<u32>,
    pub dataset_accession: String,
    /// The document this number can be checked against, and where inside it
    /// (`D-079`). No serde default, for the same reason as `measurand` and
    /// `levels`: `D-057` traced all three hand-entered anchor measurements
    /// through every file in `data/` and found that **two of them had no
    /// source anywhere**, which is possible exactly as long as nothing
    /// requires a row to name one.
    pub source_document: ScreenSource,
}

/// Where a screen entry's magnitude can be checked (`D-079`).
///
/// Both halves are required and neither may be blank -- [`ScreenLibrary::from_yaml_str`]
/// refuses a row with an empty document or locus -- because a field that can
/// hold the empty string is the `Option` this type exists to replace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenSource {
    /// The document: a path in this repository, or a citation for one that is
    /// not in it.
    pub document: String,
    /// Where inside the document: a figure, a table, a page. The same thing
    /// [`Provenance::Primary`]'s `locus` records for a paper.
    pub locus: String,
}

impl ScreenSource {
    pub fn new(document: impl Into<String>, locus: impl Into<String>) -> Self {
        Self {
            document: document.into(),
            locus: locus.into(),
        }
    }

    /// `document, locus` -- what a report prints next to the number.
    pub fn citation(&self) -> String {
        format!("{}, {}", self.document, self.locus)
    }
}

impl ScreenEntry {
    /// The experiment this entry's magnitude came from (`D-048`).
    ///
    /// Built from `dose` and `timepoint`, which this struct has carried since
    /// it was written and which previously reached the report without reaching
    /// the [`MeasuredEffect`]. An entry stating neither is
    /// [`ExperimentalCondition::Unstated`] rather than an empty description.
    pub fn condition(&self) -> ExperimentalCondition {
        let parts: Vec<&str> = [self.dose.as_deref(), self.timepoint.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        ExperimentalCondition::stated(parts.join(", "))
    }
}

/// Collection of direct measured screen entries.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScreenLibrary {
    pub entries: Vec<ScreenEntry>,
}

impl ScreenLibrary {
    /// The project's own verified screen measurements, parsed from
    /// [`BUILTIN_SCREENS_FILE`].
    ///
    /// Parsed rather than written as a struct literal (`D-079`) so that there
    /// is exactly one copy of the number and it sits in a file an auditor can
    /// read, next to the document locus `D-057` requires. A YAML file in the
    /// tree and a `--screens` path are then the same input arriving two ways,
    /// which is what makes `--no-curated --screens <path>` a run that states
    /// its own evidence rather than one that happens to have it compiled in.
    pub fn builtin() -> Self {
        Self::from_yaml_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../bench/screens/rarebase_cdkl5.yaml"
        )))
        .expect("the compiled-in screen library must parse and name its sources")
    }

    /// The curated screen library a run of this mode may see (`D-044`).
    ///
    /// Under [`CuratedEvidence::Withheld`] this is empty, not reduced: the
    /// only built-in entry *is* the CDKL5 anchor's answer, so a blinded run
    /// has no curated screens at all. A `--screens` file is a separate input
    /// and is unaffected -- see [`ScreenInputs`], which is what the two halves
    /// go through. This doc comment claimed that flag existed for the whole
    /// time it did not (`D-079`).
    pub fn for_run(curated: CuratedEvidence) -> Self {
        match curated {
            CuratedEvidence::Admitted => Self::builtin(),
            CuratedEvidence::Withheld => Self::default(),
        }
    }

    /// Parse a screen library, refusing any row that does not name its source.
    pub fn from_yaml_str(yaml: &str) -> Result<Self, SignatureError> {
        let lib: Self = serde_yml::from_str(yaml)?;
        for e in &lib.entries {
            if e.source_document.document.trim().is_empty()
                || e.source_document.locus.trim().is_empty()
            {
                return Err(SignatureError::UnsourcedScreenEntry {
                    compound: e.compound.clone(),
                    target_symbol: e.target_symbol.clone(),
                });
            }
        }
        Ok(lib)
    }

    pub fn from_yaml_file(path: impl AsRef<Path>) -> Result<Self, SignatureError> {
        let p = path.as_ref();
        let raw = std::fs::read_to_string(p).map_err(|source| SignatureError::Io {
            path: p.display().to_string(),
            source,
        })?;
        Self::from_yaml_str(&raw)
    }

    /// What identifies a row for the duplicate check in [`ScreenInputs`]:
    /// the compound, the target and the dataset the magnitude came from.
    fn row_keys(&self) -> Vec<(String, u32, String)> {
        self.entries
            .iter()
            .map(|e| {
                (
                    e.compound.to_ascii_uppercase(),
                    e.target_ncbi_gene_id,
                    e.dataset_accession.clone(),
                )
            })
            .collect()
    }
}

/// The file [`ScreenLibrary::builtin`] is parsed from, relative to the
/// repository root. Named so a report can say where the rows came from.
pub const BUILTIN_SCREENS_FILE: &str = "bench/screens/rarebase_cdkl5.yaml";

/// One `--screens` file that was loaded, and how much of it was new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedScreenFile {
    pub path: String,
    /// Rows this file contributed.
    pub added: usize,
    /// Rows it repeated from a file already loaded or from the built-in
    /// library. Counted and dropped: the same row twice is two Slot 2 hits
    /// for one measurement, and passing `--screens bench/screens/...` to a
    /// curated run is the obvious way to do it by accident.
    pub duplicates: usize,
}

/// The screen library a run holds, with where each half of it came from.
///
/// Two halves answering to different rules: the built-in rows are curated
/// evidence and `--no-curated` withholds them (`D-044`), while a `--screens`
/// file is an input the operator named on the command line and is unaffected.
/// Resolved once per run beside the other global inputs and passed down, for
/// `D-028`'s reason -- Engine S used to build its own library from
/// `CuratedEvidence` three layers in, where no command-line path could reach
/// it.
///
/// **No `Default`**, for `dr_rank::WeightVector`'s reason: the only honest
/// empty value is `Withheld` with nothing loaded, and a derived default would
/// pair `Admitted` with an empty library and then print "0 built-in row(s)
/// from <file>" -- a provenance line stating the opposite of what happened.
/// [`ScreenInputs::resolve`] is the only constructor.
#[derive(Debug, Clone)]
pub struct ScreenInputs {
    curated: CuratedEvidence,
    /// Rows the run mode admitted, counted at resolution. Held rather than
    /// recomputed, so printing the provenance line cannot reparse the
    /// compiled-in file or panic on it.
    curated_rows: usize,
    loaded: Vec<LoadedScreenFile>,
    library: ScreenLibrary,
}

impl ScreenInputs {
    /// Resolve the library from the run mode and the `--screens` paths, in
    /// that order, dropping rows a previous file or the built-in library
    /// already carries.
    pub fn resolve(
        curated: CuratedEvidence,
        paths: &[impl AsRef<Path>],
    ) -> Result<Self, SignatureError> {
        let mut library = ScreenLibrary::for_run(curated);
        let curated_rows = library.entries.len();
        let mut seen: Vec<(String, u32, String)> = library.row_keys();
        let mut loaded = Vec::new();
        for path in paths {
            let file = ScreenLibrary::from_yaml_file(path.as_ref())?;
            let mut added = 0usize;
            let mut duplicates = 0usize;
            for entry in file.entries {
                let k = (
                    entry.compound.to_ascii_uppercase(),
                    entry.target_ncbi_gene_id,
                    entry.dataset_accession.clone(),
                );
                if seen.contains(&k) {
                    duplicates += 1;
                    continue;
                }
                seen.push(k);
                library.entries.push(entry);
                added += 1;
            }
            loaded.push(LoadedScreenFile {
                path: path.as_ref().display().to_string(),
                added,
                duplicates,
            });
        }
        Ok(Self {
            curated,
            curated_rows,
            loaded,
            library,
        })
    }

    /// The rows Engine S may read.
    pub fn library(&self) -> &ScreenLibrary {
        &self.library
    }

    pub fn loaded(&self) -> &[LoadedScreenFile] {
        &self.loaded
    }

    /// A one-line provenance note for the top of a report, so a run that
    /// found no screen measurement is read against what it was given.
    pub fn provenance(&self) -> String {
        let builtin = match self.curated {
            CuratedEvidence::Admitted => format!(
                "{} built-in row(s) from {BUILTIN_SCREENS_FILE}",
                self.curated_rows
            ),
            CuratedEvidence::Withheld => "0 built-in rows (withheld by --no-curated)".to_string(),
        };
        if self.loaded.is_empty() {
            format!("screens: {builtin}, no --screens file given")
        } else {
            let files: Vec<String> = self
                .loaded
                .iter()
                .map(|f| {
                    if f.duplicates > 0 {
                        format!(
                            "{} (+{} row(s), {} already held)",
                            f.path, f.added, f.duplicates
                        )
                    } else {
                        format!("{} (+{} row(s))", f.path, f.added)
                    }
                })
                .collect();
            format!("screens: {builtin}, loaded {}", files.join(", "))
        }
    }
}

/// Evaluate Engine S for `target` and `desired_direction` given the L1000 index,
/// curated/local screen library, and optional pre-fetched SigCom LINCS hits.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_signatures(
    target: &GeneRef,
    desired_direction: Direction,
    // Required rather than defaulted for `D-028`'s reason: the screen's
    // readouts are derived from it, and a default would silently recommend an
    // abundance assay for every gene again (`D-074`).
    target_class: GeneClass,
    target_tissues: &[String],
    l1000_index: &L1000Index,
    screens: &ScreenLibrary,
    sigcom_hits: Vec<(SigComRankHit, SigComSignature, Provenance)>,
    tissue: TissueRanking,
    transfer: &BTreeMap<String, TransferEvidence>,
) -> TargetSignatureReport {
    let (l1000_tier, l1000_rec) = l1000_index.lookup(target);
    let l1000_matched_symbol = l1000_rec.map(|r| r.pr_gene_symbol.clone());

    let mut hits = Vec::new();

    // 1. Check direct measured screens (independent of L1000 landmark tier).
    for entry in &screens.entries {
        let matches_gene = target.accession() == &Accession::NcbiGene(entry.target_ncbi_gene_id)
            || target
                .query_symbols()
                .iter()
                .any(|s| s.eq_ignore_ascii_case(&entry.target_symbol));
        if !matches_gene {
            continue;
        }
        let Some(dir) = Direction::of_log2_fold_change(entry.log2_fold_change) else {
            continue;
        };
        if dir != desired_direction {
            continue;
        }

        // Either way the claim names where it can be checked (`D-079`): a
        // published row through `Primary`'s locus, an unpublished one through
        // the document the entry had to state. Before this, an emitted
        // candidate's Slot 2 line printed the dataset accession and nothing
        // about the file carrying the figure.
        let prov = match entry.pmid.and_then(|n| Pmid::new(n).ok()) {
            Some(pmid) => Provenance::primary(pmid, Some(entry.source_document.locus.clone())),
            None => Provenance::database_at_locus(
                DbSource::Other("Rarebase".into()),
                entry.dataset_accession.clone(),
                Utc.with_ymd_and_hms(2026, 10, 18, 0, 0, 0).unwrap(),
                entry.source_document.citation(),
            ),
        };
        let mut eff = MeasuredEffect::new(
            entry.compound.clone(),
            target.clone(),
            entry.log2_fold_change,
            entry.measurand.clone(),
            entry.cell_model.clone(),
            entry.condition(),
            entry.levels.clone(),
            prov,
        )
        .expect("valid screen entry");
        if let Some(q) = entry.padj {
            eff = eff.with_padj(q);
        }

        // A screen entry declares the tissues it speaks to, so the match is
        // category against category. Previously an empty `target_tissues`
        // returned `true` here, crediting Slot 3 for a case whose target
        // tissue is unknown (`D-032`); `resolve_all` of an empty list is
        // empty, so it now returns false.
        let case_tissues = dr_core::tissue::resolve_all(target_tissues);
        let tissue_matched =
            !case_tissues.is_empty() && entry.tissues.iter().any(|t| case_tissues.contains(t));

        hits.push(SignatureCompoundHit {
            compound: entry.compound.clone(),
            source_kind: entry.source_kind,
            cell_line_or_model: entry.cell_model.clone(),
            dose: entry.dose.clone(),
            timepoint: entry.timepoint.clone(),
            tissue_matched,
            // A direct screen reports a real log2 fold change, so this one is
            // genuinely quantified. The Rarebase NGN2 entry is why the CDKL5
            // anchor can fill Slot 2 at all.
            effect: EffectEvidence::Quantified(Box::new(eff)),
            tissue_replication: TissueReplication::NotApplicable,
            transfer: TransferEvidence::NotApplicable,
        });
    }

    // 2. Process SigCom LINCS L1000 signatures ONLY if `l1000_tier.is_usable()`.
    let l1000_queried =
        l1000_tier.is_usable() && (!sigcom_hits.is_empty() || !tissue.hits.is_empty());
    if l1000_tier.is_usable() {
        for (rank_hit, sig, prov) in sigcom_hits {
            let Some(pert_name) = sig.meta.pert_name.as_deref() else {
                continue;
            };
            if pert_name.trim().is_empty() {
                continue;
            }
            // `D-033`: this used to read "convert z-score to an approximate
            // log2 effect direction & magnitude" and call
            // `Direction::of_log2_fold_change(rank_hit.zscore)`. The direction
            // was right and the magnitude was never there — the statistic is a
            // single-gene rank enrichment, so it has a sign and nothing else.
            // Direction now comes from the API's own `direction` / `type`
            // fields, which say the same thing without the pretence.
            let Some(dir) = rank_hit.direction() else {
                continue;
            };
            if dir != desired_direction {
                continue;
            }
            let cell_line = sig
                .meta
                .cell_line
                .clone()
                .unwrap_or_else(|| "L1000 cell line".into());
            // No `MeasuredEffect` is built here, because there is no measured
            // effect to build one from (`D-033`). The L1000 tier and the FDR
            // still matter and are named in the statistic string, so the report
            // says what was retrieved and what was missing from it; they have
            // nowhere else to live until a route that returns per-gene
            // fold changes exists (`OQ-14`, and now `OQ-16`).
            let fdr_note = match rank_hit.fdr {
                Some(fdr) => format!(", FDR={fdr:.3}"),
                None => String::new(),
            };
            let statistic = format!(
                "SigCom LINCS L1000 {} single-gene rank enrichment z={:.4} \
                 (not a fold change){}, L1000 tier {:?}, dose={}, time={}",
                cell_line,
                rank_hit.zscore.raw(),
                fdr_note,
                l1000_tier,
                sig.meta.pert_dose.as_deref().unwrap_or("n/a"),
                sig.meta.pert_time.as_deref().unwrap_or("n/a")
            );
            let eff = EffectEvidence::DirectionOnly {
                direction: dir,
                statistic,
                provenance: prov,
            };
            // `D-032`: GTEx spells it `Brain_Cortex` and LINCS spells it
            // `central nervous system`, so the old substring test could never
            // be true for a brain case. The match now goes through categories,
            // and an unrecognised label is reported rather than silently
            // treated as unrelated.
            let tissue_match = match &sig.meta.tissue {
                Some(sig_tissue) => dr_core::tissue::match_evidence(target_tissues, sig_tissue),
                None => dr_core::tissue::TissueMatch::UnknownEvidence {
                    label: "(no tissue in signature metadata)".into(),
                },
            };
            let tissue_matched = tissue_match.is_match();
            // A single signature, however extreme, does not fill Slot 3. If
            // this one is in the target tissue, its drug's replication test
            // decides (`D-062`).
            let tissue_replication = if tissue_matched {
                tissue.replication_for(pert_name, &cell_line)
            } else {
                TissueReplication::NotApplicable
            };
            let transfer = if tissue_matched {
                TransferEvidence::NotApplicable
            } else {
                transfer
                    .get(&rank_hit.uuid)
                    .cloned()
                    .unwrap_or(TransferEvidence::NotWeighted {
                        gap: TransferGap::NotAssessed,
                    })
            };

            hits.push(SignatureCompoundHit {
                compound: pert_name.trim().to_string(),
                source_kind: SignatureSourceKind::SigComLincsL1000,
                cell_line_or_model: cell_line,
                dose: sig.meta.pert_dose,
                timepoint: sig.meta.pert_time,
                tissue_matched,
                effect: eff,
                tissue_replication,
                transfer,
            });
        }

        // 2b. The tissue route (`D-062`): drugs tested for replication across
        // their own signatures in the target tissue's cell lines.
        let seen: std::collections::BTreeSet<(String, String)> = hits
            .iter()
            .map(|h| {
                (
                    h.compound.to_ascii_uppercase(),
                    h.cell_line_or_model.clone(),
                )
            })
            .collect();
        for TissueRankHit {
            nomination,
            maxrank,
            signature: sig,
            provenance,
        } in tissue.hits
        {
            let cell_line = sig
                .meta
                .cell_line
                .clone()
                .unwrap_or_else(|| "L1000 cell line".into());
            if seen.contains(&(nomination.compound.to_ascii_uppercase(), cell_line.clone())) {
                continue;
            }
            let statistic = format!(
                "SigCom LINCS L1000 {} gene rank {} of {} in the drug's most extreme signature there (not a fold change); {}; L1000 tier {:?}, that signature's dose={}, time={}",
                cell_line,
                nomination.rank,
                maxrank,
                nomination.test.describe(),
                l1000_tier,
                sig.meta.pert_dose.as_deref().unwrap_or("n/a"),
                sig.meta.pert_time.as_deref().unwrap_or("n/a")
            );
            let tissue_match = match &sig.meta.tissue {
                Some(sig_tissue) => dr_core::tissue::match_evidence(target_tissues, sig_tissue),
                None => dr_core::tissue::TissueMatch::UnknownEvidence {
                    label: "(no tissue in signature metadata)".into(),
                },
            };
            hits.push(SignatureCompoundHit {
                compound: nomination.compound.clone(),
                source_kind: SignatureSourceKind::SigComLincsL1000,
                cell_line_or_model: cell_line,
                dose: sig.meta.pert_dose,
                timepoint: sig.meta.pert_time,
                tissue_matched: tissue_match.is_match(),
                effect: EffectEvidence::DirectionOnly {
                    direction: desired_direction,
                    statistic,
                    provenance,
                },
                tissue_replication: TissueReplication::Tested(nomination.test),
                transfer: TransferEvidence::NotApplicable,
            });
        }
    }

    // 3. Check if any tissue-matched direct measurement exists; if not, propose a screen.
    let has_tissue_matched_direct = hits
        .iter()
        .any(|h| h.source_kind == SignatureSourceKind::DirectCellScreen && h.tissue_matched);

    let proposed_screen = if !has_tissue_matched_direct {
        let cell_model = CellModel::for_tissues(target_tissues);
        // No shortlist here. The drugs worth putting in a screen are the
        // approved ones already blocked by what it would measure, and neither
        // half of that is known yet: this function has not resolved a compound
        // (invariant 7) and has not seen the other three slots. Layer 3 holds
        // both and calls `assemble_shortlist`. The previous version took the
        // first five `hits` in vector order, which on the CDKL5 anchor put two
        // Broad screening-library ids and a cytotoxic chemotherapeutic in front
        // of a reader as drugs to screen, and on the ADSS1 anchor spent one of
        // its five slots on a repeat of another (`D-074`).
        let rationale = match l1000_tier {
            L1000Tier::WeaklyImputed => format!(
                "{target} is weakly imputed in L1000 (lm=0, bing=0 or absent) and has no direct \
                 tissue-matched RNA-seq screen; L1000 values are refused as imputed noise \
                 (`D-009`)."
            ),
            L1000Tier::Bing | L1000Tier::Landmark => format!(
                "{target} sits in L1000 tier {l1000_tier:?}, but its signatures here come from \
                 cancer cell lines rather than {}, and `D-063` measured that a tumour-line \
                 direction predicts the one in brain or muscle barely above chance.",
                cell_model.model
            ),
        };
        Some(ProposedScreen::new(
            target.clone(),
            desired_direction,
            target_class,
            target_tissues,
            rationale,
        ))
    } else {
        None
    };

    TargetSignatureReport {
        target: target.clone(),
        direction: desired_direction,
        l1000_tier,
        l1000_matched_symbol,
        l1000_queried,
        hits,
        proposed_screen,
    }
}

/// Run Engine S live for `target` and `desired_direction`, with the
/// replication correction over this target's own tissue tables.
///
/// A case with several targets corrects over all of them instead (`D-065`):
/// it calls [`gather_engine_s`] for every target, then
/// [`crate::replication::correct_across`], then [`finish_engine_s`].
///
/// Only queries SigCom LINCS when `l1000_tier.is_usable()` and `sigcom_limit > 0`.
#[allow(clippy::too_many_arguments)]
pub async fn run_engine_s(
    fetcher: &Fetcher,
    target: &GeneRef,
    desired_direction: Direction,
    target_class: GeneClass,
    target_tissues: &[String],
    l1000_index: &L1000Index,
    screens: &ScreenLibrary,
    sigcom_limit: usize,
    cell_lines: CellLines<'_>,
) -> Result<TargetSignatureReport, SignatureError> {
    let mut gathered = gather_engine_s(
        fetcher,
        target,
        desired_direction,
        target_tissues,
        l1000_index,
        sigcom_limit,
        cell_lines,
    )
    .await?;
    let mut tables: Vec<&mut ReplicationTable> = gathered.tables.iter_mut().collect();
    crate::replication::correct_across(&mut tables);
    finish_engine_s(
        fetcher,
        gathered,
        target_class,
        l1000_index,
        screens,
        sigcom_limit,
    )
    .await
}

/// What Engine S retrieved for one target before any tissue drug is chosen:
/// the cross-cell-type hits and one replication table per target tissue.
/// The tables' q-values are not final until the case's correction has run.
#[derive(Debug, Clone)]
pub struct EngineSGathered {
    pub target: GeneRef,
    pub desired_direction: Direction,
    pub target_tissues: Vec<String>,
    sigcom_hits: Vec<(SigComRankHit, SigComSignature, Provenance)>,
    pub tables: Vec<ReplicationTable>,
    /// Tissue transfer for each hit outside the case's tissue, by signature id.
    pub transfer: BTreeMap<String, TransferEvidence>,
}

/// Engine S's retrieval for one target: everything except choosing which
/// tissue drugs to report, which waits for the case-wide correction.
pub async fn gather_engine_s(
    fetcher: &Fetcher,
    target: &GeneRef,
    desired_direction: Direction,
    target_tissues: &[String],
    l1000_index: &L1000Index,
    sigcom_limit: usize,
    cell_lines: CellLines<'_>,
) -> Result<EngineSGathered, SignatureError> {
    let (l1000_tier, l1000_matched_sym) = l1000_index.lookup(target);
    let mut sigcom_hits = Vec::new();
    let mut tables = Vec::new();
    let mut ranks: BTreeMap<String, (u32, u32)> = BTreeMap::new();

    if l1000_tier.is_usable() && sigcom_limit > 0 {
        // Order candidate symbols with the L1000-matched symbol first (e.g. `ADSS`
        // for `ADSS2`), followed by `target.query_symbols()`. Note (`D-008` in
        // SigCom LINCS): SigCom LINCS `metadata-api/entities` can contain BOTH a
        // post-rename entity UUID (`ADSS2`, 0 signatures) and a pre-rename entity
        // UUID (`ADSS`, 693k signatures), so we only stop once `enrich/rank`
        // returns non-empty results.
        let mut candidate_symbols: Vec<String> = Vec::new();
        if let Some(ms) = l1000_matched_sym {
            candidate_symbols.push(ms.pr_gene_symbol.clone());
        }
        for sym in target.query_symbols() {
            if !candidate_symbols
                .iter()
                .any(|s| s.eq_ignore_ascii_case(sym))
            {
                candidate_symbols.push(sym.to_string());
            }
        }

        for sym in &candidate_symbols {
            let ent_url = lincs::urls::entity_by_symbol(sym);
            let ent_resp = fetcher
                .get(&CacheKey::today(DbSource::SigComLincs, &ent_url))
                .await?;
            let entities = lincs::parse_entities(&ent_resp.body)?;
            let Some(first) = entities.into_iter().next() else {
                continue;
            };
            let uuid = first.id;

            let rank_url = lincs::urls::enrich_rank();
            let body = lincs::urls::enrich_rank_body(&uuid, sigcom_limit, "l1000_cp");
            let cache_key_str = lincs::urls::enrich_rank_cache_key(&uuid, sigcom_limit, "l1000_cp");
            let rank_resp = fetcher
                .post_json(
                    &CacheKey::today(DbSource::SigComLincs, &cache_key_str),
                    &rank_url,
                    &body,
                )
                .await?;
            let parsed_rank = lincs::parse_enrich_rank(&rank_resp.body)?;
            if parsed_rank.results.is_empty() {
                continue;
            }

            let want_dir = match desired_direction {
                Direction::Up => 1,
                Direction::Down => -1,
            };
            for hit in parsed_rank
                .results
                .into_iter()
                .filter(|h| h.direction == want_dir)
                .take(sigcom_limit)
            {
                let sig_url = lincs::urls::signature_by_id(&hit.uuid);
                let sig_resp = fetcher
                    .get(&CacheKey::today(DbSource::SigComLincs, &sig_url))
                    .await?;
                let sig = lincs::parse_signature(&sig_resp.body)?;
                sigcom_hits.push((hit, sig, sig_resp.provenance));
            }

            // `D-067`: the gene's rank in each tumour-line hit, because the
            // transfer weight `D-063` measured holds only for a gene in the
            // signature's extreme 5%. Asked only when a weight could apply.
            let need: Vec<String> =
                crate::transfer::needs_rank(&sigcom_hits, target_tissues, l1000_tier, cell_lines)
                    .into_iter()
                    .map(str::to_string)
                    .collect();
            for chunk in need.chunks(lincs::FETCH_RANK_BATCH) {
                let key =
                    lincs::urls::fetch_rank_cache_key(&uuid, "l1000_cp", &["enrich-hits"], chunk);
                let resp = fetcher
                    .post_json(
                        &CacheKey::today(DbSource::SigComLincs, &key),
                        &lincs::urls::fetch_rank(),
                        &lincs::urls::fetch_rank_body(&uuid, chunk, "l1000_cp"),
                    )
                    .await?;
                let ranked = lincs::parse_fetch_rank(&resp.body, chunk)?;
                for row in ranked.signatures {
                    if let Some(&r) = row.ranks.first() {
                        ranks.insert(row.uid, (r, ranked.maxrank));
                    }
                }
            }

            // `D-060`/`D-062`: the ranking above is over every cell type and
            // its top few are nearly always cancer lines. For each target
            // tissue with L1000 cell lines, rank the gene in every signature
            // there and test each drug for replication across its own
            // signatures. Slot 3 is still decided by each hit's own tissue
            // label; this decides which drugs are reported and with what test.
            for tissue_cat in dr_core::tissue::resolve_all(target_tissues) {
                let cells = lincs::tissue_matched_cell_lines(tissue_cat);
                if cells.is_empty() {
                    continue;
                }
                let mut listed = Vec::new();
                for cell in cells {
                    let url = lincs::urls::chemical_signatures_in_cell_line(cell);
                    let resp = fetcher
                        .get(&CacheKey::today(DbSource::SigComLincs, &url))
                        .await?;
                    let parsed = lincs::parse_signature_ids(&resp.body)?;
                    if parsed.len() >= lincs::SIGNATURE_LIST_LIMIT {
                        return Err(SignatureError::SignatureListTruncated {
                            cell_line: (*cell).to_string(),
                            limit: lincs::SIGNATURE_LIST_LIMIT,
                        });
                    }
                    listed.extend(parsed);
                }
                // A signature with no perturbagen name cannot be attributed
                // to a drug, so it cannot enter any drug's test.
                let named: Vec<(String, String)> = listed
                    .into_iter()
                    .filter_map(|s| {
                        let name = s.meta.pert_name?.trim().to_string();
                        (!name.is_empty()).then_some((s.id, name))
                    })
                    .collect();
                if named.is_empty() {
                    continue;
                }
                let name_of: std::collections::BTreeMap<&str, &str> = named
                    .iter()
                    .map(|(id, n)| (id.as_str(), n.as_str()))
                    .collect();
                let ids: Vec<String> = named.iter().map(|(id, _)| id.clone()).collect();

                let mut observations = Vec::with_capacity(ids.len());
                let mut maxrank = 0;
                for chunk in ids.chunks(lincs::FETCH_RANK_BATCH) {
                    let key = lincs::urls::fetch_rank_cache_key(&uuid, "l1000_cp", cells, chunk);
                    let resp = fetcher
                        .post_json(
                            &CacheKey::today(DbSource::SigComLincs, &key),
                            &lincs::urls::fetch_rank(),
                            &lincs::urls::fetch_rank_body(&uuid, chunk, "l1000_cp"),
                        )
                        .await?;
                    let ranked = lincs::parse_fetch_rank(&resp.body, chunk)?;
                    maxrank = ranked.maxrank;
                    for row in ranked.signatures {
                        let (Some(&rank), Some(compound)) =
                            (row.ranks.first(), name_of.get(row.uid.as_str()))
                        else {
                            continue;
                        };
                        observations.push(GeneRankObservation {
                            signature_id: row.uid,
                            compound: (*compound).to_string(),
                            rank,
                        });
                    }
                }
                tables.push(ReplicationTable::build(
                    desired_direction,
                    cells,
                    maxrank,
                    &observations,
                ));
            }
            break;
        }
    }

    let transfer = crate::transfer::assess(
        &sigcom_hits,
        target_tissues,
        desired_direction,
        l1000_tier,
        cell_lines,
        &ranks,
    );
    Ok(EngineSGathered {
        target: target.clone(),
        desired_direction,
        target_tissues: target_tissues.to_vec(),
        sigcom_hits,
        tables,
        transfer,
    })
}

/// Choose the tissue drugs to report from corrected tables, fetch each one's
/// most extreme signature, and evaluate every hit.
pub async fn finish_engine_s(
    fetcher: &Fetcher,
    gathered: EngineSGathered,
    target_class: GeneClass,
    l1000_index: &L1000Index,
    screens: &ScreenLibrary,
    sigcom_limit: usize,
) -> Result<TargetSignatureReport, SignatureError> {
    let mut tissue = TissueRanking::none();
    for table in &gathered.tables {
        for nomination in table.nominate(sigcom_limit) {
            let sig_url = lincs::urls::signature_by_id(&nomination.signature_id);
            let sig_resp = fetcher
                .get(&CacheKey::today(DbSource::SigComLincs, &sig_url))
                .await?;
            let signature = lincs::parse_signature(&sig_resp.body)?;
            tissue.hits.push(TissueRankHit {
                nomination,
                maxrank: table.maxrank,
                signature,
                provenance: sig_resp.provenance,
            });
        }
    }
    tissue.tables = gathered.tables;
    Ok(evaluate_signatures(
        &gathered.target,
        gathered.desired_direction,
        target_class,
        &gathered.target_tissues,
        l1000_index,
        screens,
        gathered.sigcom_hits,
        tissue,
        &gathered.transfer,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::gene::known;
    use dr_sources::lincs::EnrichmentZ;

    const SAMPLE_TSV: &str = "\
pr_gene_id\tpr_gene_symbol\tpr_gene_title\tpr_is_lm\tpr_is_bing
8999\tCDKL2\tcyclin-dependent kinase-like 2\t0\t1
159\tADSS\tadenylosuccinate synthase\t0\t1
6792\tCDKL5\tcyclin-dependent kinase-like 5\t0\t0
";

    #[test]
    fn cdkl2_surfaces_rarebase_allopurinol_and_no_proposed_screen_needed() {
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let screens = ScreenLibrary::builtin();
        let cdkl2 = known::cdkl2().unwrap();

        let report = evaluate_signatures(
            &cdkl2,
            Direction::Up,
            GeneClass::KinaseOrPhosphatase,
            &["Brain_Cortex".into()],
            &idx,
            &screens,
            vec![],
            TissueRanking::none(),
            &std::collections::BTreeMap::new(),
        );

        assert_eq!(report.l1000_tier, L1000Tier::Bing);
        assert_eq!(report.hits.len(), 1);
        assert_eq!(report.hits[0].compound, "Allopurinol");
        assert!(report.hits[0].tissue_matched);
        // A direct screen really has a fold change, so this one is `Quantified`.
        let eff = report.hits[0]
            .effect
            .quantified()
            .expect("a direct cell screen reports a real fold change");
        assert!((eff.fold_change() - 2.53).abs() < 1e-3);
        assert!(report.proposed_screen.is_none());
    }

    #[test]
    fn cdkl5_is_blocked_from_l1000_and_emits_proposed_screen() {
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let screens = ScreenLibrary::builtin();
        let cdkl5 = known::cdkl5().unwrap();

        // Even if someone passes a fake SigCom hit for CDKL5, `l1000_tier.is_usable()` is false
        // and blocks it.
        let fake_hit = SigComRankHit {
            uuid: "u1".into(),
            zscore: EnrichmentZ::new(3.5),
            p_value: Some(0.001),
            fdr: Some(0.05),
            direction: 1,
            hit_type: "up".into(),
        };
        let fake_sig = SigComSignature {
            id: "u1".into(),
            meta: lincs::SigComSignatureMeta {
                pert_name: Some("actinomycin-d".into()),
                pert_type: Some("Chemical".into()),
                pert_dose: Some("10 uM".into()),
                pert_time: Some("24 h".into()),
                cell_line: Some("MCF7".into()),
                tissue: None,
                cmap_id: None,
                pubchem_id: None,
            },
        };
        let prov = Provenance::database(
            DbSource::SigComLincs,
            "u1",
            Utc.with_ymd_and_hms(2026, 10, 18, 0, 0, 0).unwrap(),
        );

        let report = evaluate_signatures(
            &cdkl5,
            Direction::Up,
            GeneClass::KinaseOrPhosphatase,
            &["Brain_Cortex".into()],
            &idx,
            &screens,
            vec![(fake_hit, fake_sig, prov)],
            TissueRanking::none(),
            &std::collections::BTreeMap::new(),
        );

        assert_eq!(report.l1000_tier, L1000Tier::WeaklyImputed);
        assert!(!report.l1000_queried);
        assert!(report.hits.is_empty());
        let prop = report.proposed_screen.unwrap();
        assert!(prop.cell_model.model.contains("NGN2"));
        assert!(prop.rationale.contains("weakly imputed"));
        // CDKL5 is a kinase, so the abundance arm is a proxy and the screen
        // says which assay is not (`D-074`).
        assert_eq!(
            prop.readouts.abundance_ceiling(),
            dr_core::EvidenceCeiling::ExpressionProxy
        );
        assert!(
            prop.readouts
                .functional
                .as_ref()
                .unwrap()
                .assay
                .contains("phospho-occupancy")
        );
    }

    #[test]
    fn adss2_accepts_bing_sigcom_hits_and_proposes_myotube_confirmation_screen() {
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let screens = ScreenLibrary::default();
        let adss2 = known::adss2().unwrap();

        let hit = SigComRankHit {
            uuid: "u2".into(),
            zscore: EnrichmentZ::new(1.85),
            p_value: Some(0.03),
            fdr: Some(0.25),
            direction: 1,
            hit_type: "up".into(),
        };
        let sig = SigComSignature {
            id: "u2".into(),
            meta: lincs::SigComSignatureMeta {
                pert_name: Some("pinitol".into()),
                pert_type: Some("Chemical".into()),
                pert_dose: Some("0.125 uM".into()),
                pert_time: Some("24 h".into()),
                cell_line: Some("PC3".into()),
                tissue: Some("prostate gland".into()),
                cmap_id: None,
                pubchem_id: None,
            },
        };
        let prov = Provenance::database(
            DbSource::SigComLincs,
            "u2",
            Utc.with_ymd_and_hms(2026, 10, 18, 0, 0, 0).unwrap(),
        );

        let report = evaluate_signatures(
            &adss2,
            Direction::Up,
            GeneClass::MetabolicEnzyme,
            &["Muscle_Skeletal".into()],
            &idx,
            &screens,
            vec![(hit, sig, prov)],
            TissueRanking::none(),
            &std::collections::BTreeMap::new(),
        );

        assert_eq!(report.l1000_tier, L1000Tier::Bing);
        assert_eq!(report.l1000_matched_symbol.as_deref(), Some("ADSS"));
        assert!(report.l1000_queried);
        assert_eq!(report.hits.len(), 1);
        assert_eq!(report.hits[0].compound, "pinitol");
        // `D-033`: a SigCom LINCS hit carries a direction and no magnitude, so
        // it cannot fill Slot 2. The L1000 tier must still be recorded — losing
        // it while removing the bogus effect size would trade one silent gap
        // for another.
        assert!(
            report.hits[0].effect.quantified().is_none(),
            "a rank statistic must never present as a measured effect"
        );
        assert!(
            matches!(
                &report.hits[0].effect,
                EffectEvidence::DirectionOnly { statistic, .. }
                    if statistic.contains("Bing") && statistic.contains("not a fold change")
            ),
            "the statistic must name the L1000 tier and disclaim being a fold change: {:?}",
            report.hits[0].effect
        );
        assert!(!report.hits[0].tissue_matched);

        let prop = report.proposed_screen.unwrap();
        assert!(prop.cell_model.model.contains("myotubes"));
        // Engine S proposes no shortlist: the drugs worth screening are the
        // approved ones blocked by what this screen measures, and neither half
        // is known here. `NotAssembled` is distinguishable from an empty list
        // (`D-023`), and Layer 3 fills it.
        assert_eq!(prop.shortlist, Shortlist::NotAssembled);
        assert!(prop.shortlist.entries().is_empty());
    }

    #[tokio::test]
    async fn run_engine_s_queries_cached_sigcom_and_yaml_screen_loader_works() {
        use dr_sources::cache::Cache;

        let (_tmp, dir) = crate::test_support::scratch("l2-sig");
        let cache = Cache::new(&dir);

        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let adss2 = known::adss2().unwrap();

        let yaml_path = dir.join("screens.yaml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&yaml_path, "entries: []\n").unwrap();
        let screens = ScreenLibrary::from_yaml_file(&yaml_path).unwrap();
        assert!(screens.entries.is_empty());

        let uuid = "00000000-0000-0000-0000-000000000159";
        cache
            .put(
                &CacheKey::today(
                    DbSource::SigComLincs,
                    lincs::urls::entity_by_symbol("ADSS2"),
                ),
                "[]",
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(DbSource::SigComLincs, lincs::urls::entity_by_symbol("ADSS")),
                &format!(r#"[{{"id":"{uuid}","meta":{{"symbol":"ADSS"}}}}]"#),
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::SigComLincs,
                    lincs::urls::enrich_rank_cache_key(uuid, 1, "l1000_cp"),
                ),
                r#"{"results":[{"uuid":"sig-1","zscore":2.1,"p-value":0.01,"fdr":0.1,"direction":1,"type":"up"}]}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(DbSource::SigComLincs, lincs::urls::signature_by_id("sig-1")),
                r#"{"id":"sig-1","meta":{"pert_name":"pinitol","pert_type":"Chemical","pert_dose":"1 uM","pert_time":"24 h","cell_line":"PC3","tissue":"prostate"}}"#,
            )
            .unwrap();

        let fetcher = Fetcher::new(cache).unwrap();
        let rep = run_engine_s(
            &fetcher,
            &adss2,
            Direction::Up,
            GeneClass::MetabolicEnzyme,
            &["Liver".into()],
            &idx,
            &screens,
            1,
            dr_sources::l1000_cells::CellLines::NotLoaded,
        )
        .await
        .unwrap();

        assert_eq!(rep.hits.len(), 1);
        assert_eq!(rep.hits[0].compound, "pinitol");
        let prop = rep.proposed_screen.unwrap();
        assert!(prop.cell_model.model.contains("Patient-derived iPSC"));
        // A liver case: the model table covers no liver, so this screen
        // cannot promise Slot 3 and says so.
        assert_eq!(prop.cell_model.basis, None);
        assert_eq!(prop.fills(), vec![dr_core::Slot::CompoundToTarget]);
    }

    /// `D-067`: for a brain case, a tumour-line hit on a landmark gene is
    /// ranked and weighted; a hit from a listed non-tumour line is reported
    /// and never weighted.
    #[tokio::test]
    async fn a_brain_case_weighs_a_tumour_line_hit_for_transfer_and_not_a_normal_line() {
        use dr_sources::cache::Cache;
        use dr_sources::l1000_cells::CellLineRegister;

        let (_tmp, dir) = crate::test_support::scratch("l2-sig-transfer");
        let cache = Cache::new(&dir);
        // CDKL2 is `bing` in L1000; this fixture marks it a landmark so the
        // measured weight can apply.
        let idx = L1000Index::from_tsv_str(
            "pr_gene_id\tpr_gene_symbol\tpr_gene_title\tpr_is_lm\tpr_is_bing\n8999\tCDKL2\tfixture\t1\t1\n",
        )
        .unwrap();
        let cdkl2 = known::cdkl2().unwrap();
        let uuid = "00000000-0000-0000-0000-000000008999";
        let put = |key: CacheKey, body: &str| cache.put(&key, body).unwrap();
        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::entity_by_symbol("CDKL2"),
            ),
            &format!(r#"[{{"id":"{uuid}","meta":{{"symbol":"CDKL2"}}}}]"#),
        );
        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::enrich_rank_cache_key(uuid, 2, "l1000_cp"),
            ),
            r#"{"results":[{"uuid":"sig-pc3","zscore":1.73,"p-value":0.08,"fdr":0.9,"direction":1,"type":"up"},{"uuid":"sig-ha1e","zscore":1.73,"p-value":0.08,"fdr":0.9,"direction":1,"type":"up"}]}"#,
        );
        for (id, cell, tissue) in [
            ("sig-pc3", "PC3", "prostate"),
            ("sig-ha1e", "HA1E", "kidney"),
        ] {
            put(
                CacheKey::today(DbSource::SigComLincs, lincs::urls::signature_by_id(id)),
                &format!(
                    r#"{{"id":"{id}","meta":{{"pert_name":"pinitol","pert_dose":"10 uM","pert_time":"24 h","cell_line":"{cell}","tissue":"{tissue}"}}}}"#
                ),
            );
        }
        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::chemical_signatures_in_cell_line("NEU"),
            ),
            "[]",
        );
        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::fetch_rank_cache_key(
                    uuid,
                    "l1000_cp",
                    &["enrich-hits"],
                    &["sig-pc3".to_string()],
                ),
            ),
            r#"{"maxrank":12327,"signatures":[{"uid":"sig-pc3","ranks":[12320]}]}"#,
        );
        let reg_path = dir.join("cell_info.txt");
        std::fs::write(
            &reg_path,
            "cell_id\tsample_type\nPC3\ttumor\nHA1E\tnormal\n",
        )
        .unwrap();
        let register = CellLineRegister::from_path(&reg_path).unwrap();

        let fetcher = Fetcher::new(cache).unwrap();
        let rep = run_engine_s(
            &fetcher,
            &cdkl2,
            Direction::Up,
            GeneClass::KinaseOrPhosphatase,
            &["Brain_Cortex".into()],
            &idx,
            &ScreenLibrary::default(),
            2,
            CellLines::Register(&register),
        )
        .await
        .expect("every request is seeded");

        let by_cell = |c: &str| rep.hits.iter().find(|h| h.cell_line_or_model == c).unwrap();
        let pc3 = by_cell("PC3").transfer.weighted().expect("PC3 is weighted");
        assert_eq!(pc3.from_cell_lines, vec!["PC3"]);
        assert_eq!(pc3.transfer.weight, 0.020);
        assert!(matches!(
            &by_cell("HA1E").transfer,
            TransferEvidence::NotWeighted {
                gap: TransferGap::NotATumourLine { .. }
            }
        ));
        assert!(!by_cell("PC3").tissue_matched);
    }

    /// `D-062`: a muscle case ranks the gene in every muscle signature and
    /// tests each drug for replication. A drug consistently in the tail is
    /// reported as replicated; one extreme signature is reported as a near
    /// miss that did not; and the tissue gate, not this table, decides Slot 3.
    #[tokio::test]
    async fn a_muscle_case_tests_each_drug_for_replication_in_muscle_cell_lines() {
        use dr_sources::cache::Cache;

        let (_tmp, dir) = crate::test_support::scratch("l2-sig-muscle");
        let cache = Cache::new(&dir);
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let adss2 = known::adss2().unwrap();
        let screens = ScreenLibrary::default();
        let uuid = "00000000-0000-0000-0000-000000000159";
        let put = |key: CacheKey, body: &str| cache.put(&key, body).unwrap();

        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::entity_by_symbol("ADSS2"),
            ),
            "[]",
        );
        put(
            CacheKey::today(DbSource::SigComLincs, lincs::urls::entity_by_symbol("ADSS")),
            &format!(r#"[{{"id":"{uuid}","meta":{{"symbol":"ADSS"}}}}]"#),
        );
        // Unrestricted: the top hit is a cancer line, as it nearly always is.
        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::enrich_rank_cache_key(uuid, 1, "l1000_cp"),
            ),
            r#"{"results":[{"uuid":"sig-pc3","zscore":1.73,"p-value":0.08,"fdr":0.5,"direction":1,"type":"up"}]}"#,
        );

        // SKB: metformin in six signatures, all in the top 5%; one lucky
        // signature for a one-shot drug; 400 background drugs mid-ranked.
        let maxrank = 12327u32;
        let mut listing = Vec::new();
        let mut ranks = Vec::new();
        for i in 0..6 {
            listing.push(format!(
                r#"{{"id":"met-{i}","meta":{{"pert_name":"metformin"}}}}"#
            ));
            ranks.push(format!(
                r#"{{"uid":"met-{i}","ranks":[{}]}}"#,
                12326 - i * 10
            ));
        }
        listing.push(r#"{"id":"lucky","meta":{"pert_name":"oneshot"}}"#.to_string());
        ranks.push(r#"{"uid":"lucky","ranks":[12326]}"#.to_string());
        for i in 0..400 {
            listing.push(format!(
                r#"{{"id":"bg-{i}","meta":{{"pert_name":"background{i}"}}}}"#
            ));
            ranks.push(format!(r#"{{"uid":"bg-{i}","ranks":[{}]}}"#, 5000 + i));
        }
        let ids: Vec<String> = listing
            .iter()
            .map(|l| {
                serde_json::from_str::<serde_json::Value>(l).unwrap()["id"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::chemical_signatures_in_cell_line("SKB"),
            ),
            &format!("[{}]", listing.join(",")),
        );
        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::chemical_signatures_in_cell_line("SKL"),
            ),
            "[]",
        );
        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::fetch_rank_cache_key(uuid, "l1000_cp", &["SKB", "SKL"], &ids),
            ),
            &format!(
                r#"{{"entities":["{uuid}"],"maxrank":{maxrank},"signatures":[{}]}}"#,
                ranks.join(",")
            ),
        );
        put(
            CacheKey::today(
                DbSource::SigComLincs,
                lincs::urls::signature_by_id("sig-pc3"),
            ),
            r#"{"id":"sig-pc3","meta":{"pert_name":"pinitol","pert_type":"Chemical","cell_line":"PC3","tissue":"prostate"}}"#,
        );
        for (id, name) in [("met-0", "metformin"), ("lucky", "oneshot")] {
            put(
                CacheKey::today(DbSource::SigComLincs, lincs::urls::signature_by_id(id)),
                &format!(
                    r#"{{"id":"{id}","meta":{{"pert_name":"{name}","pert_type":"Chemical","pert_dose":"10 uM","pert_time":"24 h","cell_line":"SKB","tissue":"skeletal muscle organ"}}}}"#
                ),
            );
        }

        let fetcher = Fetcher::new(cache).unwrap();
        let rep = run_engine_s(
            &fetcher,
            &adss2,
            Direction::Up,
            GeneClass::MetabolicEnzyme,
            &["Muscle_Skeletal".into()],
            &idx,
            &screens,
            1,
            dr_sources::l1000_cells::CellLines::NotLoaded,
        )
        .await
        .unwrap();

        let seen: Vec<(&str, &str, bool, bool)> = rep
            .hits
            .iter()
            .map(|h| {
                (
                    h.compound.as_str(),
                    h.cell_line_or_model.as_str(),
                    h.tissue_matched,
                    h.tissue_replication.replicated(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                ("pinitol", "PC3", false, false),
                ("metformin", "SKB", true, true),
                ("oneshot", "SKB", true, false),
            ]
        );
        let TissueReplication::Tested(t) = &rep.hits[1].tissue_replication else {
            panic!("metformin was tested");
        };
        assert_eq!((t.signatures, t.in_tail, t.compounds_tested), (6, 6, 402));
        assert!(
            rep.hits[1]
                .effect
                .context()
                .contains("gene rank 12326 of 12327")
        );
        assert_eq!(
            rep.hits[0].tissue_replication,
            TissueReplication::NotApplicable
        );
    }

    fn rank_hit(direction: i32, hit_type: &str, fdr: Option<f64>) -> SigComRankHit {
        SigComRankHit {
            uuid: "u3".into(),
            zscore: EnrichmentZ::new(-1.7),
            p_value: Some(0.02),
            fdr,
            direction,
            hit_type: hit_type.into(),
        }
    }

    fn signature(pert_name: Option<&str>) -> SigComSignature {
        SigComSignature {
            id: "u3".into(),
            meta: lincs::SigComSignatureMeta {
                pert_name: pert_name.map(String::from),
                pert_type: Some("Chemical".into()),
                pert_dose: None,
                pert_time: None,
                cell_line: None,
                tissue: None,
                cmap_id: None,
                pubchem_id: None,
            },
        }
    }

    fn prov() -> Provenance {
        Provenance::database(
            DbSource::SigComLincs,
            "u3",
            Utc.with_ymd_and_hms(2026, 10, 18, 0, 0, 0).unwrap(),
        )
    }

    #[test]
    fn a_signature_with_no_name_or_no_direction_or_the_wrong_one_is_not_a_hit() {
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let adss2 = known::adss2().unwrap();
        let report = evaluate_signatures(
            &adss2,
            Direction::Down,
            GeneClass::MetabolicEnzyme,
            &["Muscle_Skeletal".into()],
            &idx,
            &ScreenLibrary::default(),
            vec![
                (rank_hit(-1, "down", None), signature(None), prov()),
                (rank_hit(-1, "down", None), signature(Some("  ")), prov()),
                (rank_hit(0, "", None), signature(Some("noisy")), prov()),
                (rank_hit(1, "up", None), signature(Some("raises")), prov()),
                (
                    rank_hit(-1, "down", None),
                    signature(Some("lowers")),
                    prov(),
                ),
            ],
            TissueRanking::none(),
            &std::collections::BTreeMap::new(),
        );
        assert!(report.l1000_queried);
        assert_eq!(report.hits.len(), 1);
        let hit = &report.hits[0];
        assert_eq!(hit.compound, "lowers");
        assert_eq!(hit.cell_line_or_model, "L1000 cell line");
        assert_eq!(hit.effect.direction(), Direction::Down);
        // No FDR in the response: the statistic says nothing about one rather
        // than printing a placeholder.
        let EffectEvidence::DirectionOnly { statistic, .. } = &hit.effect else {
            panic!("a rank hit is direction-only");
        };
        assert!(!statistic.contains("FDR"), "{statistic}");
        assert!(statistic.contains("dose=n/a, time=n/a"), "{statistic}");
        // A signature with no tissue never satisfies Slot 3.
        assert!(!hit.tissue_matched);
    }

    #[test]
    fn a_direct_screen_entry_is_admitted_only_for_its_gene_and_the_route_direction() {
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let cdkl2 = known::cdkl2().unwrap();
        let base = ScreenLibrary::builtin().entries.remove(0);
        let cited = ScreenEntry {
            compound: "Cited".into(),
            pmid: Some(22028826),
            padj: None,
            dose: None,
            timepoint: None,
            ..base.clone()
        };
        let library = ScreenLibrary {
            entries: vec![
                // Another gene by both accession and symbol.
                ScreenEntry {
                    compound: "OtherGene".into(),
                    target_symbol: "CDKL1".into(),
                    target_ncbi_gene_id: 8814,
                    ..base.clone()
                },
                // A zero fold change states no direction at all.
                ScreenEntry {
                    compound: "Flat".into(),
                    log2_fold_change: 0.0,
                    ..base.clone()
                },
                // Measured, but it moved the gene the wrong way for this route.
                ScreenEntry {
                    compound: "Lowers".into(),
                    log2_fold_change: -1.0,
                    ..base.clone()
                },
                cited,
            ],
        };
        let report = evaluate_signatures(
            &cdkl2,
            Direction::Up,
            GeneClass::KinaseOrPhosphatase,
            &["Brain_Cortex".into()],
            &idx,
            &library,
            vec![],
            TissueRanking::none(),
            &std::collections::BTreeMap::new(),
        );
        assert_eq!(report.hits.len(), 1);
        let hit = &report.hits[0];
        assert_eq!(hit.compound, "Cited");
        let eff = hit.effect.quantified().unwrap();
        assert_eq!(hit.effect.direction(), Direction::Up);
        // A published screen is cited by its PMID, not by a dataset label.
        assert_eq!(
            eff.provenance().tier(),
            dr_core::provenance::EvidenceTier::Primary
        );
        assert!(eff.padj().is_none());
        assert_eq!(eff.condition(), &ExperimentalCondition::Unstated);
    }

    #[test]
    fn a_screen_from_a_report_written_before_d074_loads_and_names_the_gap() {
        // `crates/store/tests/fixtures/adss1.json` is such a report, and the
        // evidence store embeds whole reports, so these three fields have
        // serde defaults. They must load as "not recorded" rather than as a
        // class, a model and a ceiling nobody wrote down (`D-023`): the old
        // record did make a recommendation, under fields these types do not
        // read, and reconstructing it from the string would be a guess.
        let old = r#"{
            "target": {"accession": {"namespace": "ncbi_gene", "id": 159},
                       "symbol": "ADSS2", "prior_symbols": ["ADSS"]},
            "direction": "up",
            "recommended_cell_model": "Human iPSC-derived skeletal myotubes",
            "recommended_readout": "Drug-treated qPCR / bulk RNA-seq",
            "rationale": "confirm in muscle",
            "shortlist_compounds": ["sirolimus"]
        }"#;
        let ps: ProposedScreen = serde_json::from_str(old).unwrap();
        assert_eq!(ps.target_class, GeneClass::Unclassified);
        assert_eq!(ps.cell_model.model, dr_core::screen::NOT_RECORDED);
        assert!(ps.readouts.functional.is_none());
        assert_eq!(
            ps.readouts.abundance_ceiling(),
            dr_core::EvidenceCeiling::Undetermined
        );
        assert!(
            ps.fills().is_empty(),
            "a readout nobody recorded fills no slot"
        );
        assert_eq!(ps.shortlist, Shortlist::NotAssembled);
    }

    #[test]
    fn the_proposed_cell_model_follows_the_tissue_category() {
        // The table itself is `dr_core::screen::CellModel`; this is Engine S's
        // end of it, that a screen gets the model its case's tissue chose.
        assert!(
            CellModel::for_tissues(&["Heart_Left_Ventricle".into()])
                .model
                .contains("cardiomyocytes")
        );
        assert!(
            CellModel::for_tissues(&["Nerve_Tibial".into()])
                .model
                .contains("peripheral")
        );
        // A kidney cortex is not a brain cortex (`D-032`).
        let kidney = CellModel::for_tissues(&["Kidney_Cortex".into()]);
        assert!(kidney.model.contains("Patient-derived"));
        assert!(!kidney.can_satisfy_tissue_context());
    }

    #[test]
    fn a_screen_file_that_cannot_be_read_is_an_io_error_naming_it() {
        let path = std::env::temp_dir().join("dr-l2-no-such-screens-file.yaml");
        let _ = std::fs::remove_file(&path);
        match ScreenLibrary::from_yaml_file(&path) {
            Err(SignatureError::Io { path: p, .. }) => assert!(p.ends_with(".yaml"), "{p}"),
            other => panic!("expected an IO error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn run_engine_s_moves_past_a_symbol_with_no_entity_or_no_ranked_signatures() {
        use dr_sources::cache::Cache;

        let (_tmp, dir) = crate::test_support::scratch("l2-sig-down");
        let cache = Cache::new(&dir);
        let idx = L1000Index::from_tsv_str(SAMPLE_TSV).unwrap();
        let adss2 = known::adss2().unwrap();

        // `ADSS` (the L1000 symbol) resolves to an entity with no ranked
        // signatures; `ADSS2` resolves to nothing. Neither yields a hit, and
        // neither is mistaken for one.
        let uuid = "00000000-0000-0000-0000-000000000160";
        cache
            .put(
                &CacheKey::today(DbSource::SigComLincs, lincs::urls::entity_by_symbol("ADSS")),
                &format!(r#"[{{"id":"{uuid}","meta":{{"symbol":"ADSS"}}}}]"#),
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::SigComLincs,
                    lincs::urls::enrich_rank_cache_key(uuid, 2, "l1000_cp"),
                ),
                r#"{"results":[]}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::SigComLincs,
                    lincs::urls::entity_by_symbol("ADSS2"),
                ),
                "[]",
            )
            .unwrap();

        let fetcher = Fetcher::new(cache).unwrap();
        let rep = run_engine_s(
            &fetcher,
            &adss2,
            Direction::Down,
            GeneClass::MetabolicEnzyme,
            &["Muscle_Skeletal".into()],
            &idx,
            &ScreenLibrary::default(),
            2,
            dr_sources::l1000_cells::CellLines::NotLoaded,
        )
        .await
        .unwrap();
        assert!(rep.hits.is_empty());
        assert!(!rep.l1000_queried);
        assert_eq!(rep.direction, Direction::Down);
        assert_eq!(fetcher.traffic().live_fetches, 0);
    }
}
