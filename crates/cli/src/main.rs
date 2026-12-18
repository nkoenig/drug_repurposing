//! `dr` — command line entry point.
//!
//! Every stage is runnable standalone and can dump a tidy CSV. That is the
//! stated mitigation for not having notebooks (see `CLAUDE.md`).

use anyhow::{Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand, ValueEnum};
use dr_bench::labels::LabeledSet;
use dr_bench::metrics::{
    AbstentionStage, DrugCounts, EntryStatus, PairOutcome, RunOutcome, SlotTally,
};
use dr_bench::{Baselines, BenchmarkReport, EntryRun};
use dr_core::evidence::{CuratedEvidence, Direction};
use dr_core::provenance::DbSource;
use dr_layer1::{
    BiologicalSex, CaseInput, CompositeScore, DimensionStatus, Layer1Report, Layer1Verdict,
    MolecularConsequence, TopRank, Zygosity,
};
use dr_layer2::{Layer2Config, Layer2Report, TargetCompoundReport};
use dr_layer3::Layer3Report;
use dr_sources::Fetcher;
use dr_sources::cache::{Cache, CacheKey};
#[cfg(test)]
use dr_sources::hgnc;
use dr_sources::pubtator::{self, EntityId};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

mod literature;

#[derive(Parser, Debug)]
#[command(name = "dr", about = "Rare-disease drug repurposing platform", version = dr_run::VERSION)]
struct Cli {
    /// Where cached query responses live. Every entry is keyed by source,
    /// date and query, so a case stays reproducible.
    #[arg(long, default_value = "./.dr-cache", global = true)]
    cache: PathBuf,

    /// Output format.
    #[arg(long, value_enum, default_value_t = Format::Table, global = true)]
    format: Format,

    /// A paralog functional-redundancy table supplying paralog-scoring
    /// dimension 7, in place of the program's own copy of the AbbVie 36K
    /// screen (`D-089`). A pair the table does not cover stays `Unscored`.
    #[arg(long, global = true, overrides_with = "no_redundancy")]
    redundancy: Option<PathBuf>,

    /// Use no paralog screen: dimension 7 is left unscored.
    #[arg(long, global = true, overrides_with = "redundancy")]
    no_redundancy: bool,

    /// EMA's centralised medicines report
    /// (`medicines-output-medicines-report_en.xlsx`, `data/ema/`), supplying
    /// non-US approval (`D-056`). Omit and a compound with no US label stays
    /// `Unresolved`, which is **not** evidence that it is unapproved
    /// everywhere. Covers the centralised procedure only: generics authorised
    /// nationally are absent, and so is imeglimin, which is Japanese.
    #[arg(long, global = true)]
    ema: Option<PathBuf>,

    /// Do not download EMA's report. Without `--ema`, `layer3` and `bench`
    /// commands download today's copy and keep it in the cache.
    #[arg(long, global = true)]
    no_ema: bool,

    /// Withhold this project's hand-curated anchor measurements: the Rarebase
    /// allopurinol -> CDKL2 screen entry and the two curated ADSS2 papers
    /// (`D-044`). Both anchors' Slot 2 is otherwise supplied by the binary, so
    /// a run that finds them has not demonstrated that the method can. Expect
    /// a withheld run to find less; what it misses is the measurement.
    #[arg(long, global = true)]
    no_curated: bool,

    /// Rank the seven paralog dimensions under the weight vector in this JSON
    /// file instead of the designed one (`D-072`).
    ///
    /// The file must state where its numbers came from. A vector whose basis
    /// is `designed` is accepted only if its weights *are* the designed ones,
    /// so a hand-written re-weighting has to declare itself `fitted` and carry
    /// the labeled set, arm and held-out loss it was fitted on -- which every
    /// report then prints. `dr rank fit` is the only thing that writes one,
    /// and on this repository's labeled sets it refuses.
    #[arg(long, global = true, value_name = "PATH")]
    weights: Option<PathBuf>,

    /// Do not read the literature (`D-092`). Reading it is on by default
    /// and is one step with two parts. For each compound and target, the
    /// papers PubTator links them by are fetched and a model reads the
    /// pieces that name both; a verified amount can fill Slot 2 when
    /// `--reader-trust` clears the bar. Then, on `layer3 run`, six
    /// publication indexes are asked for the case's own gene, the first
    /// papers are fetched and read whole, and every compound the readings
    /// name is assessed on the disease-model route.
    ///
    /// A paper's text comes from PMC's open-access store, else PubTator's
    /// copy, else a free copy that Europe PMC or Unpaywall lists. Unpaywall
    /// is asked only when `DR_UNPAYWALL_EMAIL` is set; the address is sent
    /// to Unpaywall and nowhere else.
    ///
    /// Papers are read through `--reader`'s signed-in tool. Where none is
    /// installed only readings already cached are used, and a piece with
    /// none is reported as unread, never as a paper that says nothing
    /// (`D-046`). Every benchmark figure measured before 2026-12-16 was
    /// measured with this off.
    #[arg(long, global = true, overrides_with = "literature")]
    no_literature: bool,

    /// Read the literature, which is the default. Given after
    /// `--no-literature` it turns reading back on.
    #[arg(long, global = true, overrides_with = "no_literature")]
    literature: bool,

    /// Set from `no_literature`, per command.
    #[arg(skip)]
    extract: bool,
    #[arg(skip)]
    free_copies: bool,
    #[arg(skip)]
    with_survey: bool,

    /// Cap on the pieces of one paper put to the model for one compound and
    /// target.
    #[arg(long, global = true, default_value_t = 3)]
    literature_max_pieces: usize,

    /// Where `--reader`'s signed-in tool is, when it is not on `PATH`.
    #[arg(long, global = true, value_name = "PATH")]
    reader_tool: Option<PathBuf>,

    /// Look for no signed-in tool on this machine: only `--reader-tool`
    /// counts. Set by tests, so none runs the machine's real tool.
    #[arg(skip)]
    no_installed_tools: bool,

    /// The model that reads papers, as `provider:model`, where provider is
    /// `local`, `claude-code`, `codex`, `anthropic`, `openai` or `google`
    /// (`D-081`). The default is the open model that runs on this computer
    /// (`D-094`): its first use downloads 16.6 GB and it needs a graphics
    /// card with about 24 GB of memory.
    /// A run's papers and `dr extract score` are otherwise read through a
    /// signed-in tool: Claude Code for `claude-code` and `anthropic`, the
    /// Codex CLI for `codex` and `openai`; `google` has none and reads
    /// nothing there.
    /// `dr extract probe` reads through the local model or a signed-in tool
    /// the same way, and through an API provider with the key from
    /// `ANTHROPIC_API_KEY`, `OPENAI_API_KEY` or `GEMINI_API_KEY`.
    #[arg(long, global = true, default_value = "local:qwen3.8-27b")]
    reader: dr_sources::reader::ReaderModel,

    /// A trust score `dr extract score --write-trust` wrote for this reader.
    /// A verified reading of a paper fills Slot 2 only when this
    /// score clears the bar: precision 60% as a true reading of the article,
    /// over at least 10 proposals, with no proposal on a row a person judged
    /// unusable (`D-081`). Without it, the default reader reads under the
    /// score that ships with the program (`D-094`), and any other reader's
    /// readings are reported and fill nothing.
    #[arg(long, global = true, value_name = "PATH")]
    reader_trust: Option<PathBuf>,

    /// Record every Layer 3 report this run produces in an SQLite evidence
    /// store at this path, created if absent (`D-069`, `OQ-7`). Applies to
    /// `layer3 run` and `bench run --live`; `dr store ...` queries it. A sink
    /// only: nothing a run scores is read back from it.
    #[arg(long, global = true)]
    store: Option<PathBuf>,
    /// L1000's GEO cell-line register (`GSE92742_Broad_LINCS_cell_info.txt.gz`,
    /// `data/benchmark/l1000_meta/`), which says which cell lines are tumour
    /// lines (`D-067`). A tumour-line L1000 hit is weighed for tissue transfer
    /// only with it, because `D-063`'s weights were measured on that file's
    /// `sample_type == "tumor"` lines. Without the flag the program's own
    /// copy of that file is used.
    #[arg(long, global = true)]
    l1000_cell_info: Option<PathBuf>,

    /// The L1000 gene table (`GSE92742_Broad_LINCS_gene_info.txt.gz`), which
    /// says how well L1000 measures each gene. Without the flag the
    /// program's own copy is used.
    #[arg(long, global = true)]
    l1000_gene_info: Option<PathBuf>,

    /// A file of direct compound-on-gene measurements a run may fill Slot 2
    /// from, in the screen-library YAML layout. Repeatable. These are read
    /// in addition to the project's own, which `--no-curated` withholds.
    #[arg(long, global = true)]
    screens: Vec<PathBuf>,

    /// The data library file `dr data` keeps and `--source` reads. Defaults
    /// to this user's, which the desktop console shares.
    #[arg(long, global = true)]
    library: Option<PathBuf>,

    /// A library entry to give the run, by the id `dr data list` prints.
    /// Repeatable. The run refuses an entry whose file has changed since it
    /// was added.
    #[arg(long, global = true)]
    source: Vec<String>,

    /// The smallest measured transfer weight at which a tumour-line L1000 hit
    /// may fill Slot 3 for a brain or muscle case (`D-058`, `D-067`).
    /// Defaults to 0.05 (`D-089`), which admits a hit only where a second
    /// tumour line agrees. `D-063`'s weights are 0.020 (brain, one tumour line),
    /// 0.053 (brain, two agreeing), 0.035 and 0.089 (skeletal muscle).
    #[arg(
        long,
        global = true,
        value_parser = parse_transfer_threshold,
        overrides_with = "no_transfer_threshold"
    )]
    transfer_threshold: Option<dr_core::transfer::TransferThreshold>,

    /// Set no transfer threshold: no tumour-line hit fills Slot 3 and each
    /// weighted one is reported as a screen lead.
    #[arg(long, global = true, overrides_with = "transfer_threshold")]
    no_transfer_threshold: bool,

    /// Read the figures whose legends name a candidate pair, with Claude over
    /// its API, where the literature is read (`D-068`). Off by default. Each
    /// figure is one model call with an image.
    ///
    /// Without `--figure-trust`, readings are reported on the funnel and fill
    /// nothing: the figure reader's precision has not been measured.
    #[arg(long, global = true)]
    figures: bool,

    /// A trust score written by `dr extract figures --write-trust`. With
    /// `--figure-bar` and `--figure-min-proposed`, decides whether verified
    /// figure readings may fill Slot 2, at the figure tier.
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        requires_all = ["figure_bar", "figure_min_proposed"]
    )]
    figure_trust: Option<PathBuf>,

    /// The precision a figure trust score must reach, in (0, 1]. No default:
    /// the bar is the team's to set (`D-058`).
    #[arg(long, global = true, requires = "figure_trust")]
    figure_bar: Option<f64>,

    /// The proposed gold rows that precision must be measured over, at least 1.
    #[arg(long, global = true, requires = "figure_trust")]
    figure_min_proposed: Option<usize>,

    /// Do not look up each tested drug's peak blood level on its FDA label
    /// (`D-087`). The lookup is on by default for `layer3 run` and
    /// `bench run --live`: it asks a signed-in tool once per drug a screen
    /// tested at one stated concentration, and a level at or above that
    /// concentration makes a record reachable, labelled as a blood level.
    /// The tool is `--reader`'s, or the same model through Claude Code or the
    /// Codex CLI when `--reader` is reached by API key. Where no such tool is
    /// installed the run says so and looks nothing up.
    #[arg(long = "no-exposure", global = true, overrides_with = "with_exposure")]
    no_exposure: bool,

    /// The label lookup is on by default; this is accepted and changes
    /// nothing.
    #[arg(long = "exposure", global = true, overrides_with = "no_exposure")]
    with_exposure: bool,

    /// A publication index to ask for papers; give it once per index. With
    /// none given all six are asked: `europe-pmc`, `pubmed`, `pmc`,
    /// `pubtator`, `crossref`, `doaj`. Applies to a run's paper list and to
    /// `dr literature search`.
    #[arg(long = "literature-index", global = true, value_name = "INDEX")]
    literature_indexes: Vec<dr_survey::Index>,

    /// Where the paper lists and fetched papers are kept between runs.
    #[arg(long, global = true, default_value = ".dr-console/literature")]
    literature_dir: PathBuf,

    /// Papers on the case's own gene that are fetched and read whole, one
    /// model call per piece. Papers retrieved for a compound and a target
    /// are fetched besides, and only their pieces naming both are read.
    #[arg(long, global = true, default_value_t = dr_run::SurveySpec::DEFAULT_FETCH_TOP)]
    literature_fetch: usize,

    /// The disease-model route's replication rule: independent papers that
    /// must report the improvement. The team's to set; with none, the route
    /// emits nothing. The reader's accuracy on that route is not measured
    /// and does not gate.
    #[arg(long, global = true)]
    literature_min_papers: Option<usize>,

    #[command(subcommand)]
    command: Command,
}

/// The signed-in tool that reads label peaks (`D-087`), or why none does.
/// `installed` says whether a provider's tool is on this machine.
fn exposure_reader(
    turned_off: bool,
    reader: &dr_sources::reader::ReaderModel,
    installed: impl Fn(dr_sources::reader::Provider) -> bool,
) -> Result<dr_sources::reader::ReaderModel, String> {
    if turned_off {
        return Err("turned off with --no-exposure".into());
    }
    signed_in_reader(reader, installed)
}

/// `reader` as a signed-in tool installed on this machine, or why not.
fn signed_in_reader(
    reader: &dr_sources::reader::ReaderModel,
    installed: impl Fn(dr_sources::reader::Provider) -> bool,
) -> Result<dr_sources::reader::ReaderModel, String> {
    let Some(tool) = reader.as_signed_in_tool() else {
        return Err(format!(
            "{reader} has no signed-in tool; give --reader claude-code:<model>, codex:<model> or local:<model>"
        ));
    };
    if !installed(tool.provider) {
        return Err(format!(
            "{} is not installed on this machine",
            tool.provider.label()
        ));
    }
    Ok(tool)
}

/// The figure route (`D-068`), with a line on stderr saying whether its
/// readings can count.
fn figure_route(cli: &Cli) -> Result<dr_layer2::figure::FigureRoute> {
    use dr_layer2::figure::{
        FigureReader, FigureRoute, FigureTrust, FigureTrustScore, PrecisionBar,
    };
    if !cli.figures {
        if cli.figure_trust.is_some() {
            eprintln!("note: --figure-trust takes effect only with --figures");
        }
        return Ok(FigureRoute::Off);
    }
    let trust = match (&cli.figure_trust, cli.figure_bar, cli.figure_min_proposed) {
        (Some(path), Some(bar), Some(min)) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            let score: FigureTrustScore = serde_json::from_str(&text)
                .with_context(|| format!("parsing {}", path.display()))?;
            let bar = PrecisionBar::new(bar, min).map_err(|e| anyhow::anyhow!(e))?;
            FigureTrust::measured(score, bar).map_err(|e| anyhow::anyhow!(e))?
        }
        _ => FigureTrust::Unmeasured,
    };
    let reader = FigureReader::new(trust);
    eprintln!(
        "figures: trust {}; pdftoppm {}",
        reader.trust.label(),
        if reader.renderer.is_available() {
            format!("at {}", reader.renderer.binary.display())
        } else {
            format!(
                "MISSING at {} -- free-copy figures will report as unavailable",
                reader.renderer.binary.display()
            )
        }
    );
    Ok(FigureRoute::On(reader))
}

/// The free-copy route, with a line on stderr saying what it will ask.
fn free_copy_route(on: bool) -> dr_sources::free_copy::FreeCopyRoute {
    use dr_sources::free_copy::{FreeCopyReader, FreeCopyRoute};
    if !on {
        return FreeCopyRoute::Off;
    }
    let reader = FreeCopyReader::from_env();
    eprintln!(
        "free copies: Europe PMC{}; pdftotext {}",
        if reader.unpaywall.is_configured() {
            " and Unpaywall"
        } else {
            " only -- Unpaywall NOT asked (DR_UNPAYWALL_EMAIL unset or not an address)"
        },
        if reader.pdf.is_available() {
            format!("at {}", reader.pdf.binary.display())
        } else {
            format!(
                "MISSING at {} -- every PDF copy will report as unreadable",
                reader.pdf.binary.display()
            )
        }
    );
    FreeCopyRoute::On(reader)
}

fn parse_transfer_threshold(
    raw: &str,
) -> std::result::Result<dr_core::transfer::TransferThreshold, String> {
    let v: f64 = raw.parse().map_err(|e| format!("{raw}: {e}"))?;
    dr_core::transfer::TransferThreshold::new(v).map_err(|e| e.to_string())
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
enum Format {
    Table,
    Csv,
    Json,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Layer 1 — Target selection (case normalization, 7-dimension paralog scoring, ceiling).
    Layer1 {
        #[command(subcommand)]
        what: Layer1Cmd,
    },
    /// Layer 2 — Compound selection across Engine L, Engine S, Engine P, and Engine K.
    Layer2 {
        #[command(subcommand)]
        what: Layer2Cmd,
    },
    /// Layer 3 — Adversarial verification, four-slot contract assembly, and DrugMechDB paths.
    Layer3 {
        #[command(subcommand)]
        what: Layer3Cmd,
    },
    /// Query PubTator 3 (Engine L building block).
    Pubtator {
        #[command(subcommand)]
        what: PubTatorCmd,
    },
    /// Query the evidence store (`--store`): past runs, and the candidates
    /// that rested on a PMID, targeted a gene or named a compound (`D-069`).
    Store {
        #[command(subcommand)]
        what: StoreCmd,
    },
    /// The dimension weight vector: what it is, and whether the labeled set
    /// can fit one (`D-072`).
    Rank {
        #[command(subcommand)]
        what: RankCmd,
    },
    /// Benchmark harness — score the pipeline against the labeled set.
    Bench {
        #[command(subcommand)]
        what: BenchCmd,
    },
    /// Effect-size extraction (`OQ-13`) — the model proposes, code verifies.
    Extract {
        #[command(subcommand)]
        what: ExtractCmd,
    },
    /// The data library: the files a run can be given, known by their
    /// contents and not by where they are kept.
    Data {
        #[command(subcommand)]
        what: DataCmd,
    },
    /// The papers on one gene, by hand: every paper the indexes list, and
    /// what its text, tables, figures and supplementary tables report
    /// (`D-083`). A run does this itself; this is for looking. Kept under
    /// `--literature-dir`.
    Literature {
        #[command(subcommand)]
        what: literature::LiteratureCmd,
    },
}

#[derive(Subcommand, Debug)]
enum DataCmd {
    /// What the library holds, and whether each file is still as added.
    List,
    /// What a file is, without adding it: its format and contents hash, or
    /// for a table in a layout of its own, what each column holds.
    Inspect {
        file: PathBuf,
        /// The workbook sheet to profile; the first without it.
        #[arg(long)]
        sheet: Option<String>,
    },
    /// Read a table through a mapping without adding it, and print what
    /// was read and every row that was not, with the reason.
    Check {
        file: PathBuf,
        #[arg(long)]
        mapping: PathBuf,
        /// How many read rows to print beside their source row.
        #[arg(long, default_value_t = 6)]
        show: usize,
    },
    /// Ask a signed-in model how to read a table in a layout of its own,
    /// and print a draft mapping. The draft keeps only what the table bears
    /// out; complete it, then `data check` and `data add` it.
    ///
    /// Without `--send` it prints exactly what the model would be shown and
    /// sends nothing. Read that, then repeat the command with `--send`,
    /// which needs `--reader claude-code:<model>` or `--reader codex:<model>`.
    Propose {
        file: PathBuf,
        /// The workbook sheet; the first without it.
        #[arg(long)]
        sheet: Option<String>,
        /// Send column names, types and counts only, and no cell value. For
        /// a file that may hold patient information.
        #[arg(long)]
        names_only: bool,
        /// Send what the command printed without it.
        #[arg(long)]
        send: bool,
    },
    /// Add a file. One in a known layout needs nothing else; a table in a
    /// layout of its own needs `--mapping`, or `--hold` to keep it unused.
    Add {
        file: PathBuf,
        /// A YAML mapping saying how to read the table as compound
        /// measurements. The entry starts on trial.
        #[arg(long, conflicts_with = "hold")]
        mapping: Option<PathBuf>,
        /// Keep the file without using it, with this note.
        #[arg(long)]
        hold: Option<String>,
        #[arg(long)]
        name: Option<String>,
    },
    /// Point an entry at where its file now is. The contents must match.
    Relink { id: String, file: PathBuf },
    /// Stop marking runs that use this entry as on trial.
    Accept { id: String },
    /// Forget an entry. The file is left where it is.
    Remove { id: String },
}

#[derive(Subcommand, Debug)]
enum ExtractCmd {
    /// Score the model extraction route against `bench/extract/effect_size_gold.yaml`.
    ///
    /// Reads with `--reader` and needs that provider's key. Readings cache by
    /// request body and date, so a re-score is free and a prompt change
    /// misses the cache by construction.
    Score {
        /// Write the reader's trust score here, for `--reader-trust`. Refused
        /// unless every gold row was attempted (`D-081`).
        #[arg(long, value_name = "PATH", conflicts_with_all = ["rows", "dry_run"])]
        write_trust: Option<PathBuf>,
        /// Path to the hand-labeled gold set.
        #[arg(long, default_value = "bench/extract/effect_size_gold.yaml")]
        gold: PathBuf,
        /// Score only these row numbers. Without it, all 40 run.
        #[arg(long, value_delimiter = ',')]
        rows: Option<Vec<usize>>,
        /// Print every row's outcome, not just the summary.
        #[arg(long)]
        verbose: bool,
        /// Re-score the readings cached on this date (`YYYY-MM-DD`) instead of
        /// today's.
        ///
        /// A reading is immutable -- the same prompt, passage and model gave
        /// that answer -- but the date is part of the cache key, so without
        /// this a measured run stops being re-scoreable the day after it ran
        /// (`D-048`). Use it to re-read a dated run after changing the scorer.
        /// A row with no reading on that date falls back to today's and then
        /// reports as not attempted; nothing is ever back-dated.
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<chrono::NaiveDate>,
        /// Retrieve and locate every row without calling the model.
        ///
        /// Measures this route's coverage ceiling — how many rows have full
        /// text and a locatable quote — for free and without a credential.
        /// `D-041`: check what the retrieval returns before concluding
        /// anything about extraction.
        #[arg(long)]
        dry_run: bool,
    },
    /// Score the figure reader against a hand-read figure gold set (`D-068`).
    ///
    /// Each row is one figure panel a person read. Readings cache by request
    /// body, image included, so a re-score is free. `--write-trust` records the
    /// measured precision for `--figure-trust`, and refuses when any row was
    /// not read: a partial run is not the gold set's precision.
    Figures {
        #[arg(long, default_value = "bench/extract/figure_gold.yaml")]
        gold: PathBuf,
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<chrono::NaiveDate>,
        /// Write the trust score here.
        #[arg(long, value_name = "PATH")]
        write_trust: Option<PathBuf>,
        #[arg(long)]
        verbose: bool,
    },
    /// Ask whether the literature reports one compound changing one gene by a
    /// stated amount, and by how much.
    ///
    /// The gold set measures how well the route reads a passage someone
    /// already found. This asks the prior question — whether the passage
    /// exists — for an arbitrary pair, and prints the funnel: records
    /// returned, articles whose full text is reachable, sentences stating a
    /// magnitude about this pair, and verified readings.
    ///
    /// Opened for the anchors (`D-046`). Nothing in this repo has ever checked
    /// whether a paper reports allopurinol changing CDKL2 by some amount; both
    /// anchors' Slot 2 comes from a hand-entered screen or paper that
    /// `--no-curated` withholds, and if no such paper exists the blinded arm
    /// cannot exceed 0% recall however good extraction gets.
    ///
    /// `--dry-run` stops before the model and needs no credential.
    Probe {
        /// Compound name as the literature writes it, e.g. allopurinol.
        #[arg(long)]
        chemical: String,
        /// Gene symbol, e.g. CDKL2. Historical HGNC symbols are queried too
        /// (`D-008`) unless `--exact-symbol` is given: `ADSS2` was `ADSS`, and
        /// a pre-2021 paper using the old spelling fails a modern lookup in a
        /// way that looks like absence rather than error (invariant 3).
        #[arg(long)]
        gene: String,
        /// Do not expand historical HGNC symbols.
        #[arg(long)]
        exact_symbol: bool,
        /// Search result pages to walk. Each is one cached query.
        #[arg(long, default_value_t = 1)]
        pages: u32,
        /// Also read methods, introduction and discussion. Off by default: a
        /// magnitude there is a protocol quantity or another paper's result.
        #[arg(long)]
        all_sections: bool,
        /// Stop after this many candidate sentences, so a broad pair cannot
        /// spend an unbounded amount.
        #[arg(long, default_value_t = 25)]
        max_statements: usize,
        /// Retrieve and select without calling the model.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand, Debug)]
enum BenchCmd {
    /// Score the labeled set. Without `--live`, entries are reported as not
    /// attempted rather than as misses.
    Run {
        /// Path to the labeled set YAML.
        #[arg(long, default_value = "bench/labeled_set.yaml")]
        labeled_set: PathBuf,
        /// Tidy CSV extract of the MATRIX baseline arm. Absent means the arm
        /// is reported as absent, not as unfavourable.
        #[arg(long)]
        matrix_baseline: Option<PathBuf>,
        /// Actually run Layer 1 -> 3 against live sources for each runnable entry.
        #[arg(long)]
        live: bool,
        /// Rank cutoff for "the baseline ranked this poorly".
        #[arg(long, default_value_t = dr_bench::DEFAULT_BASELINE_TOP_K)]
        baseline_top_k: usize,
        /// Maximum number of top Layer 1 targets to feed into Layer 2.
        #[arg(long, default_value_t = 2)]
        max_targets: usize,
        /// SigCom LINCS signatures to resolve per target (`0` skips live SigCom).
        #[arg(long, default_value_t = 3)]
        sigcom_limit: usize,
    },
}

#[derive(Subcommand, Debug)]
enum Layer3Cmd {
    /// Run Layer 1 -> Layer 2 -> Layer 3 end-to-end from a case YAML file.
    Run {
        /// Path to the case YAML file (e.g. `cases/cdkl5_n1.yaml` or `cases/adss1.yaml`).
        case_file: PathBuf,
        /// Maximum number of top Layer 1 targets to feed into Layer 2.
        #[arg(long, default_value_t = 2)]
        max_targets: usize,
        /// Number of SigCom LINCS L1000 chemical signatures to resolve per target (`0` skips live SigCom).
        #[arg(long, default_value_t = 3)]
        sigcom_limit: usize,
    },
    /// Standalone regulatory label & PubTator direction check for one drug against a disease.
    Direction {
        /// Drug / compound name (e.g. `Clozapine`, `Penicillamine`, `Allopurinol`, `Metformin`).
        compound: String,
        /// Target gene symbol (default `TARGET`).
        #[arg(long, default_value = "TARGET")]
        target: String,
        /// Disease name or phenotype description (e.g. `"CDKL5 epilepsy"` or `"ADSS1 myopathy"`).
        #[arg(long, default_value = "epilepsy seizure disorder")]
        disease: String,
    },
}

#[derive(Subcommand, Debug)]
enum StoreCmd {
    /// Every recorded run, newest first, with its case and candidate counts.
    Runs,
    /// Every recorded candidate citing this PMID (`38326557` or `PMID:38326557`),
    /// and in which slot or role. Emitted candidates carry all four slots'
    /// citations; a withheld one carries its counter-evidence only.
    Pmid { pmid: String },
    /// Every recorded candidate targeting this gene, or produced for a case
    /// about it. Takes a symbol, a retired symbol or an accession.
    Gene { gene: String },
    /// Every recorded candidate naming this compound (name or accession).
    Compound { compound: String },
    /// One case report exactly as recorded, as JSON.
    Report { case_report_id: i64 },
    /// What personal detail about a patient this store holds, per case report
    /// (`D-072`, `OQ-32`).
    ///
    /// Counts and field names, never values. Run it before handing the file to
    /// anyone: a store is one file holding every run's reports verbatim, and
    /// a report embeds its whole case -- for `cases/cdkl5_n1.yaml` that is a
    /// real N=1 patient's sex, age at onset, phenotype accessions and failed
    /// treatments. This reports the boundary; it does not police it.
    Disclosure,
}

#[derive(Subcommand, Debug)]
enum RankCmd {
    /// Print the weight vector this run ranks under, and where its numbers
    /// came from.
    ///
    /// Every composite figure is a share of this vector. Reads `--weights` if
    /// given, and the designed vector otherwise.
    Weights,
    /// Count what a labeled set can constrain in a weight vector.
    ///
    /// Offline and deterministic. The unit counted is an **informative
    /// ranking** -- a named correct paralog with at least one rival -- not an
    /// entry and not a label, because neither of those can move a weight
    /// (`D-019`'s population rule applied to training data).
    Support {
        /// Labeled set to count. One set, never two: they measure different
        /// things and a figure over both is misleading.
        #[arg(long, default_value = "bench/labeled_set.yaml")]
        labeled_set: PathBuf,
        /// A Layer 1 report, as written by `dr layer1 run --format json`.
        /// Repeatable, matched to entries by disease gene symbol. Without one
        /// for an entry, that entry's field size is unknown and it is counted
        /// apart rather than as a zero (`D-046`).
        #[arg(long = "layer1", value_name = "PATH")]
        layer1: Vec<PathBuf>,
        /// Print one line per entry, not just the totals.
        #[arg(long)]
        verbose: bool,
    },
    /// Fit the weight vector to a labeled set, or say why not.
    ///
    /// There is no `--force`. An insufficient set is a refusal and not a
    /// warning, because a warning leaves a fitted vector behind that nothing
    /// downstream can tell from a designed one.
    Fit {
        #[arg(long, default_value = "bench/labeled_set.yaml")]
        labeled_set: PathBuf,
        #[arg(long = "layer1", value_name = "PATH")]
        layer1: Vec<PathBuf>,
        /// Seed for the train/held-out split. Recorded with the fit, so the
        /// split is reproducible (invariant 4's habit, applied to a split).
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Write the fitted vector here, for `--weights` to read back.
        #[arg(long, value_name = "PATH")]
        out: Option<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
enum Layer2Cmd {
    /// Run Layer 1 -> Layer 2 (Engines L, S, P, K) end-to-end from a case YAML file.
    Run {
        /// Path to the case YAML file (e.g. `cases/cdkl5_n1.yaml` or `cases/adss1.yaml`).
        case_file: PathBuf,
        /// Maximum number of top Layer 1 targets to feed into Engine L and Engine S.
        #[arg(long, default_value_t = 2)]
        max_targets: usize,
        /// Number of SigCom LINCS L1000 chemical signatures to resolve per target (`0` skips live SigCom).
        #[arg(long, default_value_t = 3)]
        sigcom_limit: usize,
    },
    /// Run Layer 2 (Engine L + Engine S) standalone for a single target gene symbol.
    Target {
        /// Target gene symbol (e.g. `CDKL2`, `ADSS2`, `CDKL5`).
        symbol: String,
        /// Desired perturbation direction (`up` or `down`).
        #[arg(long, value_enum, default_value_t = CliDirection::Up)]
        direction: CliDirection,
        /// Target GTEx tissue substring(s), repeatable (e.g. `--tissue Brain_Cortex`).
        #[arg(long = "tissue")]
        tissues: Vec<String>,
        /// Number of SigCom LINCS L1000 chemical signatures to resolve (`0` skips live SigCom).
        #[arg(long, default_value_t = 3)]
        sigcom_limit: usize,
    },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
enum CliDirection {
    Up,
    Down,
}

impl From<CliDirection> for Direction {
    fn from(d: CliDirection) -> Self {
        match d {
            CliDirection::Up => Self::Up,
            CliDirection::Down => Self::Down,
        }
    }
}

#[derive(Subcommand, Debug)]
enum Layer1Cmd {
    /// Run Layer 1 from a normalized case YAML file (e.g. `cases/cdkl5_n1.yaml`).
    Run {
        /// Path to the case YAML file.
        case_file: PathBuf,
    },
    /// Run Layer 1 ad-hoc for a single gene without writing a YAML file first.
    Gene {
        /// Disease gene symbol (current or historical, e.g. `CDKL5`, `ADSS1`, `ADSSL1`).
        symbol: String,
        /// Variant molecular consequence.
        #[arg(long, value_enum, default_value_t = CliConsequence::NonsenseOrFrameshiftWithNmd)]
        consequence: CliConsequence,
        /// Variant zygosity.
        #[arg(long, value_enum, default_value_t = CliZygosity::Homozygous)]
        zygosity: CliZygosity,
        /// Biological sex (relevant for X-linked mosaicism in heterozygous females).
        #[arg(long, value_enum)]
        sex: Option<CliSex>,
        /// Target GTEx tissue substring(s), repeatable (e.g. `--tissue Brain_Cortex`).
        #[arg(long = "tissue")]
        tissues: Vec<String>,
        /// Optional disease name for the report header.
        #[arg(long)]
        disease: Option<String>,
    },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
enum CliConsequence {
    NonsenseOrFrameshiftWithNmd,
    DeletionNoTranscript,
    CanonicalSpliceLoss,
    HypomorphicMissense,
    DominantNegative,
    GainOfFunction,
}

impl From<CliConsequence> for MolecularConsequence {
    fn from(c: CliConsequence) -> Self {
        match c {
            CliConsequence::NonsenseOrFrameshiftWithNmd => Self::NonsenseOrFrameshiftWithNmd,
            CliConsequence::DeletionNoTranscript => Self::DeletionNoTranscript,
            CliConsequence::CanonicalSpliceLoss => Self::CanonicalSpliceLoss,
            CliConsequence::HypomorphicMissense => Self::HypomorphicMissense,
            CliConsequence::DominantNegative => Self::DominantNegative,
            CliConsequence::GainOfFunction => Self::GainOfFunction,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
enum CliZygosity {
    Heterozygous,
    Homozygous,
    CompoundHeterozygous,
    Hemizygous,
}

impl From<CliZygosity> for Zygosity {
    fn from(z: CliZygosity) -> Self {
        match z {
            CliZygosity::Heterozygous => Self::Heterozygous,
            CliZygosity::Homozygous => Self::Homozygous,
            CliZygosity::CompoundHeterozygous => Self::CompoundHeterozygous,
            CliZygosity::Hemizygous => Self::Hemizygous,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
enum CliSex {
    Female,
    Male,
}

impl From<CliSex> for BiologicalSex {
    fn from(s: CliSex) -> Self {
        match s {
            CliSex::Female => Self::Female,
            CliSex::Male => Self::Male,
        }
    }
}

#[derive(Subcommand, Debug)]
enum PubTatorCmd {
    /// Resolve a name to PubTator entities (and, for genes, to an accession).
    Entity {
        /// Gene symbol or other name, e.g. CDKL2
        query: String,
        #[arg(long, default_value_t = 10)]
        limit: u32,
    },
    /// Typed, directional relations for an entity.
    ///
    /// When the gene matches a known rename in `dr_core::gene::known` (e.g.
    /// `ADSS2` -> `ADSS2`, `ADSS`), queries all historical symbols by default
    /// (D-008). Pass `--exact-symbol` to query only the literal string given.
    Relations {
        /// Gene symbol, e.g. CDKL2 or ADSS2
        gene: String,
        /// Narrow to one relation type, e.g. stimulate, positive_correlate
        #[arg(long)]
        r#type: Option<String>,
        /// Do not expand historical HGNC symbols (D-008).
        #[arg(long)]
        exact_symbol: bool,
    },
    /// Annotated article text for one or more PMIDs (`OQ-13`, `D-041`).
    ///
    /// The `/search/` endpoint returns one query-matched highlight sentence per
    /// paper and no abstract, which is why `D-040` measured extraction against
    /// 4,134 single sentences and concluded the method was the problem. This
    /// fetches the article: with `--full` the PMC body, where the magnitudes
    /// actually live. An abstract states a direction — PMID 22028826's says
    /// nabumetone "is able to upregulate endogenous utrophin mRNA and protein"
    /// and never says by how much.
    ///
    /// Prints, per passage, the sentences carrying a magnitude together with
    /// the gene and chemical mentions grounded at those offsets.
    Fulltext {
        /// One or more PMIDs.
        #[arg(required = true)]
        pmids: Vec<u32>,
        /// Request the PMC full text, not just title and abstract.
        #[arg(long)]
        full: bool,
        /// Also show sections that cannot hold this paper's own result —
        /// methods (protocol quantities), introduction and discussion (numbers
        /// quoted from other papers). Off by default because methods is the
        /// largest single source of magnitudes in the corpus and none of them
        /// is an effect.
        #[arg(long)]
        all_sections: bool,
    },
    /// Step-2 search: resolve a relation or entity pair into cited papers (PMIDs).
    ///
    /// Either provide `--e1` and `--e2` (e.g. `--e1 @CHEMICAL_Metformin --e2 @GENE_ADSS`)
    /// or provide a raw query string as `query`.
    Search {
        /// Free-text or structured query (e.g. `relations:ANY|@GENE_CDKL5|@GENE_CDKL2`).
        /// Optional when `--e1` and `--e2` are given.
        query: Option<String>,
        /// First entity handle (e.g. `@CHEMICAL_Metformin` or `@GENE_CDKL5`).
        #[arg(long)]
        e1: Option<String>,
        /// Second entity handle (e.g. `@GENE_ADSS` or `@GENE_CDKL2`).
        #[arg(long)]
        e2: Option<String>,
        /// Optional relation type filter when using `--e1` and `--e2` (defaults to `ANY`).
        #[arg(long)]
        r#type: Option<String>,
        /// Page number (1-indexed).
        #[arg(long)]
        page: Option<u32>,
    },
}

/// Expand a gene symbol through `dr_core::gene::known` if it has recorded
/// rename history (D-008).
fn symbols_for_query(gene: &str, exact_symbol: bool) -> Vec<String> {
    if exact_symbol {
        return vec![gene.to_string()];
    }
    let known_genes = [
        dr_core::gene::known::adss2(),
        dr_core::gene::known::adss1(),
        dr_core::gene::known::cdkl2(),
        dr_core::gene::known::cdkl5(),
    ];
    for g in known_genes.into_iter().flatten() {
        if g.matches_symbol(gene) {
            return g.query_symbols().into_iter().map(String::from).collect();
        }
    }
    vec![gene.to_string()]
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut out = std::io::stdout();
    let result = execute(cli, &mut out).await;
    // A local model this run started is stopped with it.
    dr_sources::local_model::stop_all().await;
    result
}

async fn execute(cli: Cli, out: &mut dyn Write) -> Result<()> {
    let fetcher = Fetcher::new(Cache::new(&cli.cache)).context("building http client")?;
    // The chosen reader's key, and only that one: a key is sent to the
    // provider it belongs to and nowhere else.
    let api_key = dr_sources::reader::api_key_from_env(cli.reader.provider);
    execute_with(cli, &fetcher, api_key, out).await
}

/// The llama.cpp server `--reader-tool` names for the local model, when it
/// is not the program's own. The gold-set score was taken on the program's
/// own pinned build, and the reader's fingerprint says so, so a reading
/// through another build is an unscored reader's (`D-094`).
fn engine_named_by_the_person(cli: &Cli) -> Option<&PathBuf> {
    (cli.reader.provider == dr_sources::reader::Provider::Local)
        .then_some(cli.reader_tool.as_ref())
        .flatten()
        .filter(|p| Some(p.as_path()) != dr_sources::local_model::engine_path().as_deref())
}

/// Drop a measured trust for a reading that goes through `engine`, a build
/// the score was not taken on, and say so.
fn unscored_through(
    engine: &std::path::Path,
    reader: &dr_sources::reader::ReaderModel,
    trust: &mut dr_layer2::extract::ReadingTrust,
) -> Option<String> {
    use dr_layer2::extract::ReadingTrust;
    if *trust == ReadingTrust::Unmeasured {
        return None;
    }
    *trust = ReadingTrust::Unmeasured;
    Some(format!(
        "reader trust: not used. The program's score for {reader} was taken on the \
         llama.cpp build it downloads; {} is another build, so its readings are \
         reported and fill nothing",
        engine.display()
    ))
}

/// The signed-in tool for `provider`: the one `--reader-tool` names, else
/// the one installed on this machine.
fn signed_in_tool(
    reader_tool: Option<&PathBuf>,
    no_installed_tools: bool,
    provider: dr_sources::reader::Provider,
) -> Option<PathBuf> {
    reader_tool.cloned().or_else(|| {
        if no_installed_tools {
            None
        } else {
            dr_sources::reader::cli::find(provider)
        }
    })
}

/// [`execute`] with the REST fetcher and the model credential supplied by the
/// caller, so a test can run any command over a seeded cache with retries off,
/// check afterwards that nothing was fetched live, and be certain no model call
/// is paid for whatever its environment holds.
async fn execute_with(
    cli: Cli,
    fetcher: &Fetcher,
    api_key: Option<String>,
    out: &mut dyn Write,
) -> Result<()> {
    // Reading the literature is one switch, on unless turned off (`D-092`).
    let mut cli = cli;
    cli.extract = !cli.no_literature;
    cli.with_survey = !cli.no_literature;
    // Free copies are looked for only where papers are read.
    cli.free_copies = cli.extract
        && matches!(
            cli.command,
            Command::Extract { .. }
                | Command::Layer2 { .. }
                | Command::Layer3 { .. }
                | Command::Bench { .. }
        );
    // Resolved once, here, and passed to every command that runs Layer 1 —
    // including through Layer 2, Layer 3 and the benchmark. Both flags are
    // `global = true`, so before `D-028` they parsed on `dr layer3 run` and
    // `dr bench run` and were then silently dropped: the redundancy table even
    // logged "35108 paralog pairs loaded" before being thrown away.
    // Every input below comes from one `dr_run::InputSpec`, resolved by the
    // same code the desktop console uses (`D-080`), so the two entry points
    // cannot load a run differently.
    let cli = match cli {
        Cli {
            command:
                Command::Data {
                    what:
                        DataCmd::Propose {
                            file,
                            sheet,
                            names_only,
                            send,
                        },
                },
            reader,
            reader_tool,
            no_installed_tools,
            ..
        } => {
            let sharing = if names_only {
                dr_run::review::Sharing::NamesOnly
            } else {
                dr_run::review::Sharing::SampleRows
            };
            let tool = signed_in_tool(reader_tool.as_ref(), no_installed_tools, reader.provider);
            return propose_mapping(&file, sheet.as_deref(), sharing, send, &reader, tool, out)
                .await;
        }
        Cli {
            command: Command::Data { what },
            library,
            format,
            ..
        } => return run_data(what, library, format, out),
        Cli {
            command: Command::Literature { what },
            reader,
            reader_tool,
            no_installed_tools,
            literature_dir,
            literature_indexes,
            format,
            ..
        } => {
            let tool = signed_in_tool(reader_tool.as_ref(), no_installed_tools, reader.provider);
            let indexes = if literature_indexes.is_empty() {
                dr_survey::Index::ALL.to_vec()
            } else {
                literature_indexes
            };
            return literature::run(
                what,
                literature_dir,
                fetcher,
                literature::Reader {
                    model: &reader,
                    tool,
                },
                &indexes,
                format,
                out,
            )
            .await;
        }
        other => other,
    };
    let mut spec = input_spec(&cli)?;
    let mut resolved = dr_run::Resolved::load_fetching(&spec, fetcher).await?;
    let named_engine = engine_named_by_the_person(&cli).cloned();
    if let Some(engine) = &named_engine {
        if cli.reader_trust.is_some() {
            anyhow::bail!(
                "--reader-trust cannot be used with --reader-tool {}: a score for {} is for \
                 the llama.cpp build the program downloads, and another build is unscored",
                engine.display(),
                cli.reader
            );
        }
        if let Some(note) = unscored_through(engine, &cli.reader, &mut resolved.reading_trust) {
            resolved.notes.push(note);
        }
    }
    // Recorded with the trust score it loaded: the file can be re-scored.
    spec = resolved.recorded(&spec);
    for note in &resolved.notes {
        eprintln!("{note}");
    }
    // The scale every composite in this run is a share of. Resolved once and
    // passed down with the other Layer 1 inputs, so one run cannot report
    // figures from two vectors (`D-072`), and announced on stderr for the same
    // reason `--ema` and `--no-curated` are: a figure whose scale is not
    // stated cannot be reproduced.
    let weights = resolved.weights.clone();
    if !weights.is_designed() {
        eprintln!("note: weights -- {}", weights.label());
    }
    let l1_inputs = resolved.layer1_inputs();
    // Same treatment and the same reason (`D-028`). The provenance line always
    // prints, including when the file is absent: "no non-US approval found"
    // and "no non-US register loaded" are different claims, and a report that
    // cannot tell them apart asserts the first from the second (`D-023`).
    let ema = resolved.ema_lookup();
    // A store query runs no engine and consults no register, so the register
    // provenance lines would describe inputs it never used.
    let querying_store = matches!(cli.command, Command::Store { .. });
    if !querying_store {
        eprintln!("{}", ema.provenance());
    }
    // Both resolved here and threaded down for `D-028`'s reason. The two
    // lines always print, because "no transfer admitted" means something
    // different under each setting (`D-067`).
    let cell_lines = resolved.cell_lines();
    let transfer = resolved.transfer;
    if matches!(
        cli.command,
        Command::Layer2 { .. } | Command::Layer3 { .. } | Command::Bench { .. }
    ) {
        eprintln!("{}", cell_lines.provenance());
        eprintln!("{}", transfer.provenance());
    }
    // Resolved once, next to the other two global inputs and for the same
    // reason: a run mode that reaches some commands and not others reports
    // different answers for the same case without saying so (`D-028`).
    let curated = resolved.curated;
    if cli.no_curated {
        eprintln!(
            "note: {} -- hand-entered anchor measurements are not available to this run",
            CuratedEvidence::Withheld
        );
    }

    // Built once, next to `curated`, and passed down every path for `D-028`'s
    // reason. `Off` costs nothing and is what the benchmarks measured.
    let model_fetcher = Fetcher::with_timeout(
        Cache::new(&cli.cache),
        dr_sources::http::RetryPolicy::default(),
        dr_sources::anthropic::TIMEOUT,
    )
    .context("building the extraction http client")?;
    // Papers are read through a signed-in tool: the reader's own, or its
    // provider's for a reader reached by API key.
    let reader_tool: Option<PathBuf> = cli
        .reader
        .as_signed_in_tool()
        .and_then(|r| signed_in_tool(cli.reader_tool.as_ref(), cli.no_installed_tools, r.provider));
    let extract_key = if cli.extract {
        if matches!(
            cli.command,
            Command::Layer2 { .. } | Command::Layer3 { .. } | Command::Bench { .. }
        ) {
            match (cli.reader.as_signed_in_tool(), &reader_tool) {
                (Some(tool), Some(_)) => eprintln!(
                    "literature: papers read by {tool} -- trust {}",
                    resolved.reading_trust.label()
                ),
                (Some(tool), None) => eprintln!(
                    "literature: {} is not installed, so only readings already cached are \
                     used; a piece with none reports as unread, not as a paper that says nothing",
                    tool.provider.label()
                ),
                (None, _) => eprintln!(
                    "literature: {} has no signed-in tool, so no paper is read; give \
                     --reader local:<model>, claude-code:<model> or codex:<model>",
                    cli.reader
                ),
            }
        }
        api_key.clone()
    } else {
        None
    };
    if cli.figures && cli.reader.provider != dr_sources::reader::Provider::Anthropic {
        anyhow::bail!(
            "--figures reads figures with Claude only; it cannot be combined with --reader {}",
            cli.reader
        );
    }
    // Resolved once and threaded down for `D-028`'s reason. The provenance
    // line says which indexes will be asked, because a run without Unpaywall
    // finds fewer copies and must not read as a literature with fewer.
    let free_copies = free_copy_route(cli.free_copies);
    let figure_route = figure_route(&cli)?;
    if cli.figures && !cli.extract {
        eprintln!("note: --figures takes effect only where the literature is read");
    }
    // On unless turned off (`D-087`). Named on stderr either way, for the
    // commands that read it, so a run that looked nothing up says why.
    let reads_exposure = matches!(
        &cli.command,
        Command::Layer3 {
            what: Layer3Cmd::Run { .. }
        } | Command::Bench {
            what: BenchCmd::Run { live: true, .. }
        }
    );
    let exposure_reader = exposure_reader(cli.no_exposure, &cli.reader, |p| {
        signed_in_tool(cli.reader_tool.as_ref(), cli.no_installed_tools, p).is_some()
    });
    if reads_exposure {
        match &exposure_reader {
            Ok(reader) => {
                eprintln!("exposure: label peak blood levels read by {reader} -- unscored")
            }
            Err(why) => eprintln!("exposure: label blood levels not looked up -- {why}"),
        }
    }
    let exposure_tool = exposure_reader
        .as_ref()
        .ok()
        .and_then(|r| signed_in_tool(cli.reader_tool.as_ref(), cli.no_installed_tools, r.provider));
    let exposure = match &exposure_reader {
        Ok(reader) => dr_layer3::exposure::ExposureRoute::On {
            reader,
            tool: exposure_tool.as_deref(),
        },
        Err(_) => dr_layer3::exposure::ExposureRoute::Off,
    };
    let route = if cli.extract {
        dr_layer2::extract::ExtractionRoute::On {
            model: &model_fetcher,
            reader: &cli.reader,
            trust: &resolved.reading_trust,
            api_key: extract_key.as_deref(),
            max_statements_per_paper: cli.literature_max_pieces,
            free_copies: &free_copies,
            figures: &figure_route,
            tool: reader_tool.as_deref(),
            // Layer 2 says what the papers are read about, once Layer 1 has
            // chosen the targets.
            asking: None,
        }
    } else {
        dr_layer2::extract::ExtractionRoute::Off
    };

    let store_path = cli.store.clone();
    if store_path.is_some()
        && !matches!(
            &cli.command,
            Command::Layer3 {
                what: Layer3Cmd::Run { .. }
            } | Command::Bench {
                what: BenchCmd::Run { live: true, .. }
            } | Command::Store { .. }
        )
    {
        eprintln!(
            "evidence store: --store records the Layer 3 reports of `layer3 run` and \
             `bench run --live`; this command produces none and records nothing"
        );
    }
    match cli.command {
        Command::Layer1 { what } => {
            let case = match what {
                Layer1Cmd::Run { case_file } => CaseInput::from_yaml_file(&case_file)
                    .with_context(|| format!("loading case {}", case_file.display()))?,
                Layer1Cmd::Gene {
                    symbol,
                    consequence,
                    zygosity,
                    sex,
                    tissues,
                    disease,
                } => CaseInput {
                    case_id: format!("adhoc-{}", symbol.to_ascii_lowercase()),
                    disease_name: disease.unwrap_or_else(|| format!("{symbol}-related disorder")),
                    disease_id: None,
                    gene_symbol: symbol,
                    variant_hgvs: None,
                    consequence: consequence.into(),
                    zygosity: zygosity.into(),
                    sex: sex.map(Into::into),
                    target_tissues: tissues,
                    phenotypes_hpo: vec![],
                    current_medications_rxnorm: vec![],
                    age_at_onset: None,
                    prior_treatments: vec![],
                },
            };

            let report = dr_layer1::run_live_full(fetcher, &case, l1_inputs).await?;
            render_layer1(&report, cli.format, out)?;
        }

        Command::Layer2 { what } => match what {
            Layer2Cmd::Run {
                case_file,
                max_targets,
                sigcom_limit,
            } => {
                let case = CaseInput::from_yaml_file(&case_file)
                    .with_context(|| format!("loading case {}", case_file.display()))?;
                let config = Layer2Config {
                    max_targets,
                    sigcom_limit,
                    curated,
                    ..Layer2Config::default()
                };
                let (_l1, l2) = dr_layer2::run_live_case(
                    fetcher,
                    resolved.layer2_inputs(),
                    &case,
                    &config,
                    l1_inputs,
                    &route,
                    cell_lines,
                )
                .await?;
                render_layer2(&l2, cli.format, out)?;
            }
            Layer2Cmd::Target {
                symbol,
                direction,
                tissues,
                sigcom_limit,
            } => {
                let target = resolve_gene_for_cli(fetcher, &symbol).await?;
                let dr_layer2::Layer2Inputs {
                    l1000: l1000_index,
                    screens,
                    ..
                } = resolved.layer2_inputs();
                let rep = dr_layer2::run_for_target(
                    fetcher,
                    &target,
                    direction.into(),
                    &tissues,
                    None,
                    l1000_index,
                    screens,
                    sigcom_limit,
                    curated,
                    // This arm has no Layer 1 report to take a class from and
                    // no HGNC lookup in hand, so the ceiling reports
                    // `undetermined` rather than guessing one.
                    (dr_core::GeneClass::Unclassified, None),
                    &route,
                    cell_lines,
                )
                .await?;
                render_target_compound_report(&rep, cli.format, out)?;
            }
        },

        Command::Layer3 { what } => match what {
            Layer3Cmd::Run {
                case_file,
                max_targets,
                sigcom_limit,
            } => {
                let case = CaseInput::from_yaml_file(&case_file)
                    .with_context(|| format!("loading case {}", case_file.display()))?;
                // The Layer 2 configuration is `dr_run::layer2_config(&spec)`,
                // built from these two and the arm, as the console builds it.
                spec.max_targets = max_targets;
                spec.sigcom_limit = sigcom_limit;
                let before = fetcher.traffic();
                let recording = begin_recording(store_path.as_deref(), &spec, &weights).await?;
                let run = dr_run::run_case(
                    fetcher,
                    &spec,
                    &resolved,
                    &case,
                    &route,
                    &exposure,
                    &mut |_| {},
                )
                .await?;
                recording.case(None, &run.layer3, Some(&run.layer1)).await?;
                recording.finish(fetcher.traffic().since(before)).await?;
                let l3 = run.layer3;
                render_layer3(&l3, cli.format, out)?;
            }
            Layer3Cmd::Direction {
                compound,
                target,
                disease,
            } => {
                let synthetic_case = CaseInput {
                    case_id: "adhoc-direction".into(),
                    disease_name: disease.clone(),
                    disease_id: None,
                    gene_symbol: target.clone(),
                    variant_hgvs: None,
                    consequence: MolecularConsequence::DeletionNoTranscript,
                    zygosity: Zygosity::Heterozygous,
                    sex: None,
                    target_tissues: vec![],
                    phenotypes_hpo: vec![],
                    current_medications_rxnorm: vec![],
                    age_at_onset: None,
                    prior_treatments: vec![],
                };
                let kws = dr_layer3::direction::derive_phenotype_hazard_keywords(&synthetic_case);
                if kws.is_empty() {
                    // The synthetic case carries no tissue and no HPO terms, so
                    // only a disease *name* in the seizure or myopathy family
                    // derives keywords. Everything else tests nothing, and the
                    // verdict below will correctly refuse to clear the compound
                    // — but say why, rather than letting it look like a finding.
                    eprintln!(
                        "warning: no phenotype hazard keywords derive from --disease {disease:?}. \
                         derive_phenotype_hazard_keywords covers the seizure and myopathy families \
                         only; Slot 4 is reported unfilled rather than passed. Run a full case \
                         (`dr layer3 run <case.yaml>`) to evaluate the direction check properly."
                    );
                }
                let onsides = dr_layer3::direction::OnSidesLibrary::builtin();
                let verdict = dr_layer3::direction::run_direction_check(
                    fetcher, &compound, &target, None, &kws, &onsides, &ema,
                )
                .await?;
                let (verdict, compound_ref) = verdict;
                // `D-036`: say what the compound resolved to even on the ad-hoc
                // path, where no candidate is assembled. A verdict on something
                // that is not an approved drug is not a finding about a drug.
                eprintln!("compound identity: {}", compound_ref.status().summary());
                render_safety_verdict(&compound, &target, &disease, &verdict, cli.format, out)?;
            }
        },

        Command::Pubtator { what } => match what {
            PubTatorCmd::Entity { query, limit } => {
                let url = pubtator::urls::autocomplete(&query, limit);
                let resp = fetch(fetcher, &url).await?;
                let hits = pubtator::parse_entities(&resp).context("parsing entities")?;
                render_entities(&hits, cli.format, out)?;
            }

            PubTatorCmd::Relations {
                gene,
                r#type,
                exact_symbol,
            } => {
                let symbols = symbols_for_query(&gene, exact_symbol);
                if symbols.len() > 1 {
                    eprintln!(
                        "(D-008 symbol history expansion for {gene}: querying {:?})",
                        symbols
                    );
                }

                let mut rels = Vec::new();
                for sym in &symbols {
                    let e1 = EntityId::gene(sym);
                    let url = pubtator::urls::relations(&e1, r#type.as_deref(), None);
                    let resp = fetch(fetcher, &url).await?;
                    let mut parsed =
                        pubtator::parse_relations(&resp).context("parsing relations")?;
                    rels.append(&mut parsed);
                }
                render_relations(&rels, cli.format, out)?;
            }

            PubTatorCmd::Search {
                query,
                e1,
                e2,
                r#type,
                page,
            } => {
                let url = match (query, e1, e2) {
                    (None, Some(raw1), Some(raw2)) => {
                        let id1 = EntityId::parse(raw1).context("parsing --e1")?;
                        let id2 = EntityId::parse(raw2).context("parsing --e2")?;
                        pubtator::urls::search_pair(&id1, &id2, r#type.as_deref(), page)
                    }
                    (Some(q), None, None) => pubtator::urls::search(&q, page),
                    _ => anyhow::bail!(
                        "provide either a positional <QUERY> or both `--e1 <ENTITY>` and `--e2 <ENTITY>`"
                    ),
                };

                let resp = fetch(fetcher, &url).await?;
                let parsed = pubtator::parse_search(&resp).context("parsing search response")?;
                render_search(&parsed, cli.format, out)?;
            }
            PubTatorCmd::Fulltext {
                pmids,
                full,
                all_sections,
            } => {
                let ids = pmids
                    .into_iter()
                    .map(dr_core::Pmid::new)
                    .collect::<Result<Vec<_>, _>>()
                    .context("a PMID must be a positive integer")?;
                let url = pubtator::urls::export_biocjson(&ids, full);
                let resp = fetch(fetcher, &url).await?;
                let docs = dr_sources::bioc::parse_biocjson(&resp)
                    .context("parsing BioC JSON full-text response")?;
                render_fulltext(&docs, all_sections, cli.format, out)?;
            }
        },
        Command::Store { what } => {
            let Some(path) = store_path.as_deref() else {
                anyhow::bail!("`dr store` needs --store <PATH>, the store to query");
            };
            let store = dr_store::EvidenceStore::open_existing(path).await?;
            render_store_query(&store, what, cli.format, out).await?;
        }

        Command::Rank { what } => render_rank(what, &weights, cli.format, out)?,

        Command::Data { .. } => unreachable!("handled before the run's inputs are loaded"),
        Command::Literature { .. } => {
            unreachable!("handled before the run's inputs are loaded")
        }

        Command::Bench { what } => match what {
            BenchCmd::Run {
                labeled_set,
                matrix_baseline,
                live,
                baseline_top_k,
                max_targets,
                sigcom_limit,
            } => {
                let set = LabeledSet::from_yaml_file(&labeled_set)
                    .with_context(|| format!("loading labeled set {}", labeled_set.display()))?;
                let baselines =
                    Baselines::load_for(&set, Path::new("."), matrix_baseline.as_deref())
                        .context("loading baseline arms")?;

                // Reports are produced first and scored second, so scoring
                // stays deterministic and offline.
                let mut reports: Vec<(String, Result<Layer3Report, String>)> = Vec::new();
                if live {
                    // The configuration the entries run under and the inputs
                    // the store records come from one value, so they cannot
                    // disagree: the recorded spec used to keep the defaults
                    // whatever `--max-targets` was.
                    spec.max_targets = max_targets;
                    spec.sigcom_limit = sigcom_limit;
                    let config = dr_run::layer2_config(&spec);
                    // Progress to stderr, one line per entry, before and
                    // after (`D-052`). A live run is 1-2 hours and used to
                    // print nothing until it finished, so a slow run and a
                    // hung one were indistinguishable and the only instrument
                    // was counting files in `.dr-cache` by hand. stderr, so a
                    // redirected stdout report is unchanged byte for byte.
                    let entries: Vec<_> = set.runnable().collect();
                    let total = entries.len();
                    let run_started = std::time::Instant::now();
                    let run_traffic_before = fetcher.traffic();
                    let run_failed_before = fetcher.failures();
                    let recording = begin_recording(store_path.as_deref(), &spec, &weights).await?;

                    for (i, entry) in entries.into_iter().enumerate() {
                        let case_path = entry
                            .case
                            .case_path()
                            .expect("runnable entries carry a case path");
                        eprintln!(
                            "[{}/{}] {} ({}) starting",
                            i + 1,
                            total,
                            entry.entry_id,
                            entry.causal_gene_symbol
                        );
                        let started = std::time::Instant::now();
                        let before = fetcher.traffic();
                        let failed_before = fetcher.failures();

                        let outcome = match CaseInput::from_yaml_file(case_path) {
                            Ok(case) => dr_layer3::run_live_case(
                                fetcher,
                                resolved.layer2_inputs(),
                                &case,
                                &config,
                                l1_inputs,
                                &route,
                                &ema,
                                cell_lines,
                                &transfer,
                                &exposure,
                            )
                            .await
                            .map(|(_l1, _l2, l3)| l3)
                            .map_err(|e| e.to_string()),
                            Err(e) => Err(format!("loading case {}: {e}", case_path.display())),
                        };

                        let traffic = fetcher.traffic().since(before);
                        eprintln!(
                            "[{}/{}] {} {} in {} | {}{}",
                            i + 1,
                            total,
                            entry.entry_id,
                            match &outcome {
                                Ok(_) => "ran",
                                Err(_) => "FAILED",
                            },
                            human_elapsed(started.elapsed()),
                            traffic,
                            match traffic.cache_hit_rate() {
                                Some(r) => format!(" ({:.0}% cached)", r * 100.0),
                                None => String::new(),
                            }
                        );
                        if let Err(e) = &outcome {
                            eprintln!("        {e}");
                        }
                        // Which requests failed, not just how many (`OQ-22`).
                        // A 404 is an answer (`D-029`) and is counted as
                        // `absent` rather than listed, so what prints here is
                        // only what a reader could act on.
                        let failed = fetcher.failures().since(&failed_before);
                        for failure in failed.worth_reporting() {
                            eprintln!("        ! {failure}");
                        }
                        if failed.dropped() > 0 {
                            eprintln!(
                                "        ! and {} more, identity not recorded",
                                failed.dropped()
                            );
                        }
                        match &outcome {
                            Ok(l3) => recording.case(Some(&entry.entry_id), l3, None).await?,
                            Err(e) => {
                                recording
                                    .failure(
                                        Some(&entry.entry_id),
                                        &case_path.display().to_string(),
                                        e,
                                    )
                                    .await?
                            }
                        }
                        reports.push((entry.entry_id.clone(), outcome));
                    }
                    recording
                        .finish(fetcher.traffic().since(run_traffic_before))
                        .await?;

                    // The run-level figure a reader needs next to any metric
                    // (`D-032`): how much of this was live rather than replayed.
                    let run_traffic = fetcher.traffic().since(run_traffic_before);
                    eprintln!(
                        "{} entr(ies) in {} | {}{}",
                        total,
                        human_elapsed(run_started.elapsed()),
                        run_traffic,
                        match run_traffic.cache_hit_rate() {
                            Some(r) => format!(" ({:.0}% cached)", r * 100.0),
                            None => String::new(),
                        }
                    );
                    let run_failed = fetcher.failures().since(&run_failed_before);
                    let absent = run_failed.absent_by_source();
                    if !absent.is_empty() {
                        let by: Vec<String> =
                            absent.iter().map(|(s, n)| format!("{s} {n}")).collect();
                        eprintln!(
                            "absent (the host has no such record, an answer): {}",
                            by.join(", ")
                        );
                    }
                    let ours = run_failed
                        .worth_reporting()
                        .filter(|f| f.kind.is_probably_ours())
                        .count();
                    if ours > 0 {
                        eprintln!(
                            "{ours} failed request(s) are probably ours, not the host's — see the ! lines above"
                        );
                    }
                }

                let runs: std::collections::BTreeMap<String, EntryRun<'_>> = reports
                    .iter()
                    .map(|(id, outcome)| {
                        let run = match outcome {
                            Ok(report) => EntryRun::Ran(report),
                            Err(error) => EntryRun::Failed {
                                error: error.clone(),
                            },
                        };
                        (id.clone(), run)
                    })
                    .collect();

                let report = dr_bench::score_all(&set, &runs, &baselines, baseline_top_k);
                render_bench(&report, cli.format, out)?;
            }
        },
        Command::Extract { what } => match what {
            ExtractCmd::Score {
                write_trust,
                gold,
                rows,
                verbose,
                as_of,
                dry_run,
            } => {
                // Said before an hour of reading, not after it.
                if write_trust.is_some()
                    && let Some(engine) = &named_engine
                {
                    anyhow::bail!(
                        "no trust score would be written: {} is read through {}, and a \
                         score for it is for the llama.cpp build the program downloads",
                        cli.reader,
                        engine.display()
                    );
                }
                let set = dr_bench::extract_gold::GoldSet::from_yaml_file(&gold)
                    .map_err(|e| anyhow::anyhow!(e))
                    .context("loading the gold set")?;
                let selected: Vec<&dr_bench::extract_gold::GoldRow> = set
                    .rows
                    .iter()
                    .filter(|r| rows.as_ref().is_none_or(|w| w.contains(&r.n)))
                    .collect();

                if dry_run {
                    let mut prepared = Vec::with_capacity(selected.len());
                    for row in &selected {
                        prepared.push((
                            row.n,
                            dr_bench::extract_gold::prepare_row(fetcher, row)
                                .await
                                .map(|_| ()),
                        ));
                    }
                    render_extraction_dry_run(&prepared, &set, cli.format, out)?;
                    return Ok(());
                }

                // Absent is not fatal: every reading already cached is
                // served from disk, so a re-score after a change to the
                // scorer costs nothing and needs no credential.
                if cli.reader.provider == dr_sources::reader::Provider::Local {
                    eprintln!(
                        "reading with {} on this computer; the model and llama.cpp are \
                         downloaded on first use",
                        cli.reader
                    );
                } else if let Some(tool) = cli.reader.provider.cli_binary() {
                    eprintln!(
                        "reading with the `{tool}` command-line tool, signed in to your account"
                    );
                } else if api_key.is_none() {
                    eprintln!(
                        "{} is not set: scoring cached readings only. \
                         A row with no cached reading will report as not attempted.",
                        cli.reader.provider.env_var()
                    );
                }
                // A separate fetcher over the same cache: the shared one holds
                // the 60 s timeout the REST sources want, which a model call at
                // effort `high` would trip on its way to a correct answer.
                let model_fetcher = Fetcher::with_timeout(
                    Cache::new(&cli.cache),
                    dr_sources::http::RetryPolicy::default(),
                    dr_sources::anthropic::TIMEOUT,
                )
                .context("building the extraction http client")?;
                eprintln!(
                    "extracting {} of {} gold rows with {}{}",
                    selected.len(),
                    set.rows.len(),
                    cli.reader,
                    match as_of {
                        Some(d) => format!(", reading readings cached on {d}"),
                        None => String::new(),
                    }
                );

                let mut outcomes = Vec::with_capacity(selected.len());
                for row in &selected {
                    outcomes.push((
                        row.n,
                        dr_bench::extract_gold::read_row(
                            fetcher,
                            &model_fetcher,
                            &cli.reader,
                            reader_tool.clone(),
                            row,
                            as_of,
                        )
                        .await,
                    ));
                }

                let card = dr_bench::extract_gold::score(&set, &outcomes);
                render_extraction_scorecard(&cli.reader, &card, &set, verbose, cli.format, out)?;
                if let Some(path) = write_trust {
                    let text = std::fs::read(&gold)
                        .with_context(|| format!("reading {}", gold.display()))?;
                    let score = card
                        .reading_trust_score(
                            &cli.reader,
                            &dr_layer2::extract::gold_set_sha256(&text),
                            chrono::Utc::now().date_naive(),
                            as_of,
                        )
                        .map_err(|e| anyhow::anyhow!(e))
                        .context("no trust score written")?;
                    let verdict = dr_layer2::extract::ReadingTrust::Measured(score.clone());
                    std::fs::write(&path, serde_json::to_string_pretty(&score)?)
                        .with_context(|| format!("writing {}", path.display()))?;
                    writeln!(
                        out,
                        "trust score written to {}: {}",
                        path.display(),
                        verdict.label()
                    )?;
                }
            }
            ExtractCmd::Figures {
                gold,
                as_of,
                write_trust,
                verbose,
            } => {
                let text = std::fs::read_to_string(&gold)
                    .with_context(|| format!("reading {}", gold.display()))?;
                let set = dr_bench::figure_gold::FigureGoldSet::from_yaml_str(&text)
                    .map_err(|e| anyhow::anyhow!(e))
                    .context("loading the figure gold set")?;
                if set.rows.is_empty() {
                    writeln!(
                        out,
                        "{} has no rows: nothing to score, and the figure trust stays unmeasured. \
                         A row is a figure panel a person read; see the file's header.",
                        gold.display()
                    )?;
                    return Ok(());
                }
                if api_key.is_none() {
                    eprintln!(
                        "ANTHROPIC_API_KEY is not set: scoring cached readings only. \
                         A row with no cached reading reports as not attempted."
                    );
                }
                let reader = dr_layer2::figure::FigureReader::new(
                    dr_layer2::figure::FigureTrust::Unmeasured,
                );
                let card = dr_bench::figure_gold::score(
                    fetcher,
                    &model_fetcher,
                    api_key.as_deref(),
                    as_of,
                    &reader,
                    &set,
                )
                .await;
                if verbose {
                    for (id, row) in &card.rows {
                        writeln!(out, "row {id}: {row:?}")?;
                    }
                }
                writeln!(
                    out,
                    "figure gold set: {} rows, {} not attempted, {} proposed, {} agreed, precision {}",
                    card.rows.len(),
                    card.not_attempted(),
                    card.proposed(),
                    card.agreed(),
                    card.precision()
                        .map_or("undefined (nothing proposed)".to_string(), |p| format!(
                            "{p:.3}"
                        ))
                )?;
                if let Some(path) = write_trust {
                    let score = card
                        .trust_score(
                            &dr_sources::figures::sha256_hex(text.as_bytes()),
                            chrono::Utc::now().date_naive(),
                        )
                        .map_err(|e| anyhow::anyhow!(e))
                        .context("no trust score written")?;
                    std::fs::write(&path, serde_json::to_string_pretty(&score)?)
                        .with_context(|| format!("writing {}", path.display()))?;
                    writeln!(out, "trust score written to {}", path.display())?;
                }
            }
            ExtractCmd::Probe {
                chemical,
                gene,
                exact_symbol,
                pages,
                all_sections,
                max_statements,
                dry_run,
            } => {
                let symbols = symbols_for_query(&gene, exact_symbol);
                if symbols.len() > 1 {
                    eprintln!(
                        "(D-008 symbol history expansion for {gene}: querying {:?})",
                        symbols
                    );
                }

                // Resolve the compound to PubTator's own handle before asking
                // anything. These handles are case-sensitive and a guessed
                // casing returns an empty 200, which is indistinguishable from
                // a literature that reports nothing (`D-046`).
                let ac = pubtator::urls::autocomplete(&chemical, 10);
                let resp = fetch(fetcher, &ac).await?;
                let entities =
                    pubtator::parse_entities(&resp).context("resolving the compound name")?;
                let chem_hit = entities
                    .iter()
                    .find(|h| h.biotype == "chemical")
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "PubTator has no chemical entity for {chemical:?}; \
                             `dr pubtator entity {chemical}` shows what it does have"
                        )
                    })?;
                let e_chem = chem_hit
                    .entity_id()
                    .context("the resolved chemical has a malformed handle")?;
                // The MeSH id, not the name: a sentence is selected by what its
                // mentions resolved to (invariants 3 and 7). The names are for
                // free copies, which no tagger has read, and come from the
                // builder Engine L uses.
                let chem_names =
                    dr_sources::free_copy::ChemicalNames::from_entity(&chemical, chem_hit)
                        .context("the resolved entity is not a chemical")?;
                let mesh = chem_names.mesh().to_string();

                // The gene, through HGNC rather than PubTator autocomplete.
                // Autocomplete is not species-aware: asked for `XDH` it returns
                // NCBIGene:708046, a non-human ortholog, and human XDH (7498)
                // is not in the first eight hits. HGNC is human by definition
                // and also supplies the approved *name* and the aliases a paper
                // may use instead of the symbol.
                let hgnc_doc = {
                    let mut found = None;
                    for sym in &symbols {
                        let url = dr_sources::hgnc::urls::fetch_symbol(sym);
                        let resp = fetch(fetcher, &url).await?;
                        let docs = dr_sources::hgnc::parse_fetch(&resp)
                            .context("parsing the HGNC record")?;
                        if let Some(d) = docs.into_iter().next() {
                            found = Some(d);
                            break;
                        }
                    }
                    found.ok_or_else(|| {
                        anyhow::anyhow!(
                            "HGNC has no record for {gene:?} (tried {symbols:?}); a symbol \
                             is not an identity (invariant 3)"
                        )
                    })?
                };
                let ncbi_gene = hgnc_doc
                    .entrez_id
                    .as_deref()
                    .and_then(|e| e.parse::<u32>().ok());
                let vocab = dr_sources::bioc::GeneVocabulary::new(
                    ncbi_gene,
                    std::iter::once(hgnc_doc.symbol.clone())
                        .chain(std::iter::once(hgnc_doc.name.clone()))
                        .chain(hgnc_doc.prev_symbol.iter().cloned())
                        .chain(hgnc_doc.alias_symbol.iter().cloned()),
                );
                eprintln!(
                    "(resolved {chemical:?} to {} / {mesh}; {gene:?} to {} NCBIGene:{} under {:?})",
                    e_chem.as_str(),
                    hgnc_doc.symbol,
                    ncbi_gene.map_or("-".to_string(), |n| n.to_string()),
                    vocab.names()
                );

                // Stage 1: which papers does PubTator link this pair in.
                let mut hits: Vec<pubtator::SearchHit> = Vec::new();
                for sym in &symbols {
                    let e_gene = EntityId::gene(sym);
                    for page in 1..=pages.max(1) {
                        let url = pubtator::urls::search_pair(&e_chem, &e_gene, None, Some(page));
                        let resp = fetch(fetcher, &url).await?;
                        let parsed =
                            pubtator::parse_search(&resp).context("parsing pair search")?;
                        let empty = parsed.results.is_empty();
                        hits.extend(parsed.results);
                        if empty {
                            break;
                        }
                    }
                }
                let from_relations = {
                    let mut p: Vec<u32> = hits.iter().map(|h| h.pmid.get()).collect();
                    p.sort_unstable();
                    p.dedup();
                    p.len()
                };

                // A second retrieval route, because the first one is a query
                // type and not the literature. `relations:ANY|@CHEMICAL_X|
                // @GENE_Y` is an index of typed relations keyed on the gene
                // *symbol*; free text on the gene's approved **name** finds
                // papers it does not. Measured: metformin + `ADSS2` returns 1
                // record and metformin + "adenylosuccinate synthase" returns
                // 30. `D-041`: before concluding a source lacks something,
                // check which endpoint you asked.
                for term in [hgnc_doc.symbol.as_str(), hgnc_doc.name.as_str()] {
                    if term.trim().is_empty() {
                        continue;
                    }
                    for page in 1..=pages.max(1) {
                        let url = pubtator::urls::search(&format!("{chemical} {term}"), Some(page));
                        let resp = fetch(fetcher, &url).await?;
                        let parsed =
                            pubtator::parse_search(&resp).context("parsing free-text search")?;
                        let empty = parsed.results.is_empty();
                        hits.extend(parsed.results);
                        if empty {
                            break;
                        }
                    }
                }

                hits.sort_by_key(|h| h.pmid.get());
                hits.dedup_by_key(|h| h.pmid.get());

                let api_key = if dry_run {
                    None
                } else {
                    let k = api_key.clone();
                    let var = cli.reader.provider.env_var();
                    if k.is_none() && !var.is_empty() {
                        eprintln!(
                            "{var} is not set: cached readings only. \
                             An uncached candidate will report as unread."
                        );
                    }
                    k
                };
                let probe_tool = signed_in_tool(
                    cli.reader_tool.as_ref(),
                    cli.no_installed_tools,
                    cli.reader.provider,
                );
                let model_fetcher = Fetcher::with_timeout(
                    Cache::new(&cli.cache),
                    dr_sources::http::RetryPolicy::default(),
                    dr_sources::anthropic::TIMEOUT,
                )
                .context("building the extraction http client")?;

                // Stages 2-4: full text, candidate sentences about this pair,
                // then one reading each.
                let mut funnel = ProbeFunnel {
                    chemical: format!("{chemical} ({mesh})"),
                    gene: format!(
                        "{} (NCBIGene:{})",
                        hgnc_doc.symbol,
                        ncbi_gene.map_or("-".to_string(), |n| n.to_string())
                    ),
                    symbols: symbols.clone(),
                    records: hits.len(),
                    from_relations,
                    with_pmcid: 0,
                    full_text_unavailable: 0,
                    full_text_read: 0,
                    statements_any_pair: 0,
                    statements_this_pair: 0,
                    by_accession: 0,
                    outcomes: Vec::new(),
                    free: None,
                };

                // Route 2: PubTator's full text, for papers in PMC. A paper
                // this route cannot give a body for is the third route's.
                let mut lacking: Vec<&pubtator::SearchHit> = Vec::new();
                let mut seen_about: BTreeMap<u32, BTreeSet<String>> = BTreeMap::new();
                for hit in &hits {
                    if hit.pmcid.is_none() {
                        lacking.push(hit);
                        continue;
                    }
                    funnel.with_pmcid += 1;
                    let url = pubtator::urls::export_biocjson(&[hit.pmid], true);
                    let key = CacheKey::new(DbSource::PubTator, &url, Utc::now().date_naive());
                    // A failed fetch or parse says nothing about whether
                    // PubTator has the paper's full text, so the paper is
                    // counted apart and not handed to the free-copy route.
                    let parsed = match fetcher.get(&key).await {
                        Ok(resp) => dr_sources::bioc::parse_biocjson(&resp.body).ok(),
                        Err(_) => None,
                    };
                    let Some(docs) = parsed else {
                        funnel.full_text_unavailable += 1;
                        continue;
                    };
                    let Some(doc) = docs.into_iter().find(|d| d.pmid == hit.pmid) else {
                        lacking.push(hit);
                        continue;
                    };
                    funnel.full_text_read += 1;
                    if !doc.has_body_text() {
                        lacking.push(hit);
                    }

                    let all = doc.candidate_statements(all_sections);
                    funnel.statements_any_pair += all.len();
                    let about: Vec<_> = all
                        .into_iter()
                        .filter_map(|c| c.is_about(&mesh, &vocab).map(|m| (c, m)))
                        .collect();
                    funnel.statements_this_pair += about.len();
                    funnel.by_accession += about
                        .iter()
                        .filter(|(_, m)| *m == dr_sources::bioc::GeneMatch::Accession)
                        .count();
                    seen_about.entry(hit.pmid.get()).or_default().extend(
                        about
                            .iter()
                            .map(|(c, _)| normalised_sentence(&c.sentence.text)),
                    );

                    for (c, _basis) in about {
                        if funnel.outcomes.len() >= max_statements {
                            break;
                        }
                        let outcome = probe_read(
                            &ProbeReader {
                                reader: &cli.reader,
                                model_fetcher: &model_fetcher,
                                api_key: api_key.as_deref(),
                                tool: probe_tool.clone(),
                            },
                            dry_run,
                            &doc,
                            &c,
                            &chemical,
                            &gene,
                        )
                        .await;
                        funnel.outcomes.push((
                            hit.pmid.get(),
                            c.sentence.text.trim().to_string(),
                            outcome,
                        ));
                    }
                }

                // Route 3: free copies, for every paper route 2 could not
                // give a body for (`D-058`). Off unless `--free-copies`.
                if let Some(reader) = free_copies.reader() {
                    let mut fc = FreeCopyProbe {
                        unpaywall_configured: reader.unpaywall.is_configured(),
                        ..FreeCopyProbe::default()
                    };
                    for hit in lacking {
                        fc.without_full_text += 1;
                        let search = dr_sources::free_copy::read(
                            fetcher,
                            reader,
                            hit.pmid,
                            hit.doi.as_deref(),
                        )
                        .await;
                        let verdict = search.verdict();
                        *fc.by_verdict.entry(verdict).or_insert(0) += 1;
                        fc.papers
                            .push((hit.pmid.get(), verdict, free_copy_detail(&search)));
                        let Some(mut doc) = search.document else {
                            continue;
                        };
                        dr_sources::free_copy::ground(&mut doc, &vocab, &chem_names);

                        let all = doc.candidate_statements(all_sections);
                        fc.statements_any_pair += all.len();
                        let about: Vec<_> = all
                            .into_iter()
                            .filter(|c| c.is_about(&mesh, &vocab).is_some())
                            .collect();
                        fc.statements_this_pair += about.len();
                        let already = seen_about.get(&hit.pmid.get());
                        fc.new_this_pair += about
                            .iter()
                            .filter(|c| {
                                already.is_none_or(|s| {
                                    !s.contains(&normalised_sentence(&c.sentence.text))
                                })
                            })
                            .count();

                        for c in about {
                            if funnel.outcomes.len() >= max_statements {
                                break;
                            }
                            let outcome = probe_read(
                                &ProbeReader {
                                    reader: &cli.reader,
                                    model_fetcher: &model_fetcher,
                                    api_key: api_key.as_deref(),
                                    tool: probe_tool.clone(),
                                },
                                dry_run,
                                &doc,
                                &c,
                                &chemical,
                                &gene,
                            )
                            .await;
                            funnel.outcomes.push((
                                hit.pmid.get(),
                                c.sentence.text.trim().to_string(),
                                outcome,
                            ));
                        }
                    }
                    funnel.free = Some(fc);
                }

                render_extraction_probe(&funnel, cli.format, out)?;
            }
        },
    }
    Ok(())
}

/// What one pair's probe found at each stage.
///
/// Reported as a funnel rather than a verdict, because the stages fail for
/// different reasons and collapsing them is the `D-019` population error:
/// "no effect size" and "no full text" and "no paper" are three different
/// claims about the world, and only the last one is about the biology.
struct ProbeFunnel {
    chemical: String,
    gene: String,
    symbols: Vec<String>,
    records: usize,
    /// Of those, found by the typed relation index rather than only by free
    /// text on the gene's name.
    from_relations: usize,
    with_pmcid: usize,
    /// Of those, papers whose PubTator export could not be fetched or parsed.
    /// Not "no full text", and not read from a free copy.
    full_text_unavailable: usize,
    full_text_read: usize,
    statements_any_pair: usize,
    statements_this_pair: usize,
    /// Of those, matched on the gene's own accession rather than on a name
    /// HGNC sanctions for it — usually the difference is a non-human ortholog.
    by_accession: usize,
    outcomes: Vec<(
        u32,
        String,
        Result<dr_layer2::extract::ExtractionOutcome, String>,
    )>,
    /// The third route, when `--free-copies` is on.
    free: Option<FreeCopyProbe>,
}

/// What the free-copy route found for the papers PubTator had no body for.
#[derive(Default)]
struct FreeCopyProbe {
    unpaywall_configured: bool,
    /// No PMCID, or PubTator's export had no body text: the route's
    /// denominator.
    without_full_text: usize,
    by_verdict: BTreeMap<dr_sources::free_copy::FreeCopyVerdict, usize>,
    statements_any_pair: usize,
    statements_this_pair: usize,
    /// Of those, not already selected from PubTator's text of the same paper.
    new_this_pair: usize,
    papers: Vec<(u32, dr_sources::free_copy::FreeCopyVerdict, String)>,
}

impl FreeCopyProbe {
    fn count(&self, v: dr_sources::free_copy::FreeCopyVerdict) -> usize {
        self.by_verdict.get(&v).copied().unwrap_or(0)
    }

    /// Papers for which some index listed a copy.
    fn found(&self) -> usize {
        use dr_sources::free_copy::FreeCopyVerdict as V;
        self.count(V::Read) + self.count(V::CopyUnreadable) + self.count(V::CopyNotThePaper)
    }
}

/// One line on what the free-copy route did for a paper.
fn free_copy_detail(s: &dr_sources::free_copy::FreeCopySearch) -> String {
    use dr_sources::free_copy::{EuropePmcLookup, FreeCopyVerdict as V};
    use dr_sources::unpaywall::UnpaywallLookup as U;
    let epmc = match &s.europepmc {
        EuropePmcLookup::Record(r) => {
            format!("Europe PMC {} free PDF(s)", r.free_pdf_links().count())
        }
        EuropePmcLookup::NoRecord => "Europe PMC no record".into(),
        EuropePmcLookup::Unavailable { reason } => format!("Europe PMC unavailable ({reason})"),
    };
    let upw = match &s.unpaywall {
        U::NotConfigured => "Unpaywall not configured".into(),
        U::NoDoi => "no DOI".into(),
        U::NoRecord { .. } => "Unpaywall no record".into(),
        U::NoPdfCopy { oa_status, .. } => format!(
            "Unpaywall no PDF copy (oa_status {})",
            oa_status.as_deref().unwrap_or("not stated")
        ),
        U::OpenWithoutPdf { oa_status, .. } => format!(
            "Unpaywall open as a web page only (oa_status {})",
            oa_status.as_deref().unwrap_or("not stated")
        ),
        U::Located { record } => {
            format!("Unpaywall {} PDF copy(ies)", record.pdf_locations().count())
        }
        U::Unavailable { reason, .. } => format!("Unpaywall unavailable ({reason})"),
    };
    let doi = s.doi.as_deref().unwrap_or("no DOI");
    match s.verdict() {
        V::Read => format!(
            "{doi}: read {}",
            s.document
                .as_ref()
                .and_then(|d| d.origin.free_copy())
                .map_or_else(String::new, |c| c.to_string())
        ),
        V::CopyUnreadable | V::CopyNotThePaper => format!(
            "{doi}: {}",
            s.tried
                .iter()
                .map(|(c, r)| match r {
                    Ok(_) => format!("{} ok", c.host),
                    Err(e) => format!("{}: {e}", c.host),
                })
                .collect::<Vec<_>>()
                .join("; ")
        ),
        _ => format!("{doi}: {epmc}; {upw}"),
    }
}

/// A sentence as compared across the two texts of one paper: whitespace
/// collapsed, nothing else.
fn normalised_sentence(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Put one candidate sentence's passage to the model and verify the answer,
/// or report that the dry run stopped before it.
/// The model a probe reads with: which one, its client and its key.
struct ProbeReader<'a> {
    reader: &'a dr_sources::reader::ReaderModel,
    model_fetcher: &'a Fetcher,
    api_key: Option<&'a str>,
    /// The signed-in tool or local engine, for a reader that runs one.
    tool: Option<PathBuf>,
}

async fn probe_read(
    model: &ProbeReader<'_>,
    dry_run: bool,
    doc: &dr_sources::bioc::BiocDocument,
    c: &dr_sources::bioc::CandidateStatement<'_>,
    chemical: &str,
    gene: &str,
) -> Result<dr_layer2::extract::ExtractionOutcome, String> {
    if dry_run {
        return Err("dry run: not read".into());
    }
    let passage = &doc.passages[c.passage_index];
    let request = dr_sources::anthropic::ExtractionRequest {
        pmid: doc.pmid.get(),
        section: passage.section.as_str(),
        passage: &passage.text,
        chemical,
        gene,
    };
    match dr_sources::reader::extract_with_tool(
        model.model_fetcher,
        model.reader,
        model.api_key,
        &request,
        None,
        model.tool.clone(),
    )
    .await
    {
        Ok((proposal, _)) => Ok(dr_layer2::extract::verify(&proposal, doc, chemical, gene)),
        Err(e) => Err(e.to_string()),
    }
}

fn render_extraction_probe(f: &ProbeFunnel, format: Format, out: &mut dyn Write) -> Result<()> {
    use dr_layer2::extract::ExtractionOutcome;

    let verified: Vec<_> = f
        .outcomes
        .iter()
        .filter_map(|(pmid, _, o)| match o {
            Ok(ExtractionOutcome::Verified(r)) => Some((*pmid, r)),
            _ => None,
        })
        .collect();

    if matches!(format, Format::Json) {
        let doc = serde_json::json!({
            "chemical": f.chemical,
            "gene": f.gene,
            "symbols_queried": f.symbols,
            "funnel": {
                "records": f.records,
                "from_relation_index": f.from_relations,
                "with_pmcid": f.with_pmcid,
                "full_text_unavailable": f.full_text_unavailable,
                "full_text_read": f.full_text_read,
                "statements_any_pair": f.statements_any_pair,
                "statements_this_pair": f.statements_this_pair,
                "matched_on_accession": f.by_accession,
                "read": f.outcomes.len(),
                "verified": verified.len(),
            },
            "free_copies": f.free.as_ref().map(|fc| serde_json::json!({
                "unpaywall_configured": fc.unpaywall_configured,
                "without_pubtator_full_text": fc.without_full_text,
                "copy_found": fc.found(),
                "text_extracted": fc.count(dr_sources::free_copy::FreeCopyVerdict::Read),
                "by_verdict": fc.by_verdict.iter().map(|(v, n)| (format!("{v:?}"), *n)).collect::<BTreeMap<_, _>>(),
                "statements_any_pair": fc.statements_any_pair,
                "statements_this_pair": fc.statements_this_pair,
                "new_statements_this_pair": fc.new_this_pair,
                "papers": fc.papers.iter().map(|(pmid, v, d)| serde_json::json!({
                    "pmid": pmid, "verdict": format!("{v:?}"), "detail": d,
                })).collect::<Vec<_>>(),
            })),
            "readings": verified.iter().map(|(pmid, r)| serde_json::json!({
                "pmid": pmid,
                "fold_change": r.fold_change,
                "log2_fold_change": r.log2_fold_change(),
                "direction": format!("{:?}", r.direction),
                "measurand": format!("{:?}", r.measurand),
                "fills_slot2_measurand": r.measurand_can_fill_slot2(),
                "agent": r.agent,
                "measured_entity": r.measured_entity,
                "quote": r.quote,
                "text": r.text.free_copy().map_or_else(|| "pubtator".to_string(), |c| c.to_string()),
            })).collect::<Vec<_>>(),
            "not_verified": f.outcomes.iter().filter(|(_, _, o)| !matches!(o, Ok(ExtractionOutcome::Verified(_))))
                .map(|(pmid, sentence, o)| serde_json::json!({
                    "pmid": pmid,
                    "sentence": sentence,
                    "why": match o {
                        Ok(x) => x.reason(),
                        Err(e) => e.clone(),
                    },
                })).collect::<Vec<_>>(),
        });
        writeln!(out, "{}", serde_json::to_string_pretty(&doc)?)?;
        return Ok(());
    }

    writeln!(out, "LITERATURE PROBE  {} -> {}", f.chemical, f.gene)?;
    if f.symbols.len() > 1 {
        writeln!(out, "  symbols queried      {:?} (D-008)", f.symbols)?;
    }
    writeln!(
        out,
        "  records linking them {} ({} in the relation index, {} only by free text)",
        f.records,
        f.from_relations,
        f.records - f.from_relations
    )?;
    writeln!(
        out,
        "  full text reachable  {} with a PMCID, {} read{}",
        f.with_pmcid,
        f.full_text_read,
        if f.full_text_unavailable > 0 {
            format!(
                ", {} could not be fetched or parsed (not \"no full text\")",
                f.full_text_unavailable
            )
        } else {
            String::new()
        }
    )?;
    writeln!(
        out,
        "  magnitude sentences  {} for any pair, {} about this pair ({} on its accession, {} on an HGNC name)",
        f.statements_any_pair,
        f.statements_this_pair,
        f.by_accession,
        f.statements_this_pair - f.by_accession
    )?;
    if let Some(fc) = &f.free {
        use dr_sources::free_copy::FreeCopyVerdict as V;
        writeln!(
            out,
            "  free copies          {} without PubTator full text -> {} with a PDF or XML copy listed, \
             {} text extracted{}",
            fc.without_full_text,
            fc.found(),
            fc.count(V::Read),
            if fc.unpaywall_configured {
                ""
            } else {
                " (Unpaywall NOT asked)"
            }
        )?;
        writeln!(
            out,
            "    no text            {} no open copy listed, {} open only as a web page, {} no \
             DOI, {} Unpaywall not configured, {} not in Unpaywall, {} index unreachable, {} \
             listed but unreadable, {} listed but another paper",
            fc.count(V::NoOpenCopy),
            fc.count(V::OpenCopyNotReadable),
            fc.count(V::NoDoi),
            fc.count(V::UnpaywallNotConfigured),
            fc.count(V::UnpaywallNoRecord),
            fc.count(V::IndexUnavailable),
            fc.count(V::CopyUnreadable),
            fc.count(V::CopyNotThePaper),
        )?;
        writeln!(
            out,
            "    magnitude sentences {} for any pair, {} about this pair ({} not already \
             in PubTator's text; mentions matched by name, not tagged)",
            fc.statements_any_pair, fc.statements_this_pair, fc.new_this_pair
        )?;
        for (pmid, v, d) in &fc.papers {
            writeln!(out, "    PMID {pmid:<9} {:<32} {d}", v.label())?;
        }
    }
    writeln!(
        out,
        "  read by the model    {} -> {} verified",
        f.outcomes.len(),
        verified.len()
    )?;

    if f.records == 0 {
        writeln!(out)?;
        writeln!(
            out,
            "  NO PAPER LINKS THIS PAIR. That is a claim about PubTator's index, not"
        )?;
        writeln!(
            out,
            "  about the literature: check the compound and gene spellings before"
        )?;
        writeln!(out, "  concluding anything (`D-041`).")?;
        return Ok(());
    }

    if verified.is_empty() {
        writeln!(out)?;
        writeln!(
            out,
            "  NO VERIFIED EFFECT SIZE. Slot 2 cannot be filled from literature for"
        )?;
        writeln!(
            out,
            "  this pair today. Which stage emptied matters: no PMCID is a retrieval"
        )?;
        writeln!(
            out,
            "  limit, no sentence about the pair is a reporting limit, and a rejected"
        )?;
        writeln!(out, "  reading is an extraction limit.")?;
    }

    for (pmid, r) in &verified {
        writeln!(out)?;
        writeln!(
            out,
            "  PMID {pmid}  {:.4}x {:?}  measurand {:?}{}",
            r.fold_change,
            r.direction,
            r.measurand,
            if r.measurand_can_fill_slot2() {
                ""
            } else {
                "  (cannot fill Slot 2)"
            }
        )?;
        writeln!(out, "    agent    {}", r.agent)?;
        writeln!(out, "    measured {}", r.measured_entity)?;
        writeln!(out, "    quote    {}", r.quote)?;
        if let Some(copy) = r.text.free_copy() {
            writeln!(out, "    text     {copy}")?;
        }
    }

    let unread: Vec<_> = f
        .outcomes
        .iter()
        .filter(|(_, _, o)| !matches!(o, Ok(ExtractionOutcome::Verified(_))))
        .collect();
    if !unread.is_empty() {
        writeln!(out)?;
        writeln!(out, "  NOT VERIFIED  {}", unread.len())?;
        for (pmid, sentence, o) in unread.iter().take(20) {
            let why = match o {
                Ok(x) => x.reason(),
                Err(e) => e.clone(),
            };
            writeln!(out, "    PMID {pmid}  {why}")?;
            writeln!(
                out,
                "      {}",
                sentence.chars().take(160).collect::<String>()
            )?;
        }
    }

    writeln!(out)?;
    writeln!(
        out,
        "  A verified reading is NOT a Slot 2 fill: a CompoundRef (invariant 7), a"
    )?;
    writeln!(
        out,
        "  GeneRef (invariant 3) and Levels (`D-044`) are all still missing."
    )?;
    Ok(())
}

fn render_extraction_dry_run(
    prepared: &[(usize, Result<(), String>)],
    set: &dr_bench::extract_gold::GoldSet,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    let ok = prepared.iter().filter(|(_, r)| r.is_ok()).count();
    let failed: Vec<(usize, &String)> = prepared
        .iter()
        .filter_map(|(n, r)| r.as_ref().err().map(|e| (*n, e)))
        .collect();
    let reachable_usable = prepared
        .iter()
        .filter(|(n, r)| r.is_ok() && set.row(*n).is_some_and(|g| g.is_usable()))
        .count();

    if matches!(format, Format::Json) {
        let doc = serde_json::json!({
            "rows": prepared.len(),
            "reachable": ok,
            "reachable_usable": reachable_usable,
            "unreachable": failed.iter().map(|(n, e)| serde_json::json!({ "row": n, "why": e }))
                .collect::<Vec<_>>(),
        });
        writeln!(out, "{}", serde_json::to_string_pretty(&doc)?)?;
        return Ok(());
    }

    writeln!(out, "EXTRACTION DRY RUN  (no model call, no credential)")?;
    writeln!(
        out,
        "  {ok} of {} rows have full text and a locatable quote",
        prepared.len()
    )?;
    writeln!(
        out,
        "  {reachable_usable} of those carry a `usable` label, so that is the most this route can recover"
    )?;
    if !failed.is_empty() {
        writeln!(out)?;
        writeln!(out, "  UNREACHABLE — these never reach the model:")?;
        for (n, why) in &failed {
            let verdict = set.row(*n).map(|r| r.verdict.as_str()).unwrap_or("?");
            writeln!(out, "    row {n:>2}  gold {verdict:<7} {why}")?;
        }
    }
    Ok(())
}

fn render_extraction_scorecard(
    reader: &dr_sources::reader::ReaderModel,
    card: &dr_bench::extract_gold::Scorecard,
    set: &dr_bench::extract_gold::GoldSet,
    verbose: bool,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    // The API reader prints its bare model id, as every recorded scorecard
    // has; a command-line or other provider's reader prints which it is.
    let reader_name = if reader.provider == dr_sources::reader::Provider::Anthropic {
        reader.model.clone()
    } else {
        reader.to_string()
    };
    if matches!(format, Format::Json) {
        let rows: Vec<serde_json::Value> = card
            .scores
            .iter()
            .map(|(n, s)| {
                serde_json::json!({
                    "row": n,
                    "gold_verdict": set.row(*n).map(|r| r.verdict.clone()),
                    "outcome": s.label(),
                    "proposed": s.was_proposed(),
                    "attempted": s.was_attempted(),
                })
            })
            .collect();
        let doc = serde_json::json!({
            "model": reader_name,
            "baseline": {
                "rows": card.baseline.rows,
                "usable": card.baseline.usable,
                "precision": card.baseline.precision(),
                "measurand_stated": card.baseline.measurand_stated,
                "measurand_stated_usable": card.baseline.measurand_stated_usable,
                "measurand_stated_and_labelled_right": card.baseline.measurand_stated_and_labelled_right,
                "precision_with_measurand": card.baseline.precision_with_measurand(),
                "precision_measurand_correct": card.baseline.precision_measurand_correct(),
            },
            "model_route": {
                "attempted": card.attempted(),
                "not_attempted": card.not_attempted(),
                "proposed": card.proposed(),
                "agreed": card.agreed(),
                "agreed_on_alternate": card.agreed_on_alternate(),
                "disagreed_on_magnitude": card.disagreed(),
                "missed": card.missed(),
                "correctly_declined": card.correctly_declined(),
                "false_positives": card.false_positives(),
                "precision": card.precision(),
                "precision_article_true": card.precision_article_true(),
                "recall": card.recall(),
                "recall_article_true": card.recall_article_true(),
                "measurand_precision": card.measurand_precision(),
            },
            "rows": rows,
        });
        writeln!(out, "{}", serde_json::to_string_pretty(&doc)?)?;
        return Ok(());
    }

    let b = card.baseline;
    writeln!(out, "EXTRACTION SCORECARD  {}", reader_name)?;
    writeln!(
        out,
        "  gold set        {} rows, {} usable ({} wrong)",
        b.rows,
        b.usable,
        b.rows - b.usable
    )?;
    writeln!(
        out,
        "  deterministic   {:.1}% over all {} rows | {:.1}% over the {} stating a measurand | {:.1}% with that measurand right",
        b.precision() * 100.0,
        b.rows,
        b.precision_with_measurand() * 100.0,
        b.measurand_stated,
        b.precision_measurand_correct() * 100.0
    )?;
    writeln!(
        out,
        "                  {:.1}% is the Slot 2 bar: a required `Measurand` that is wrong is not a fill (`D-043`)",
        b.precision_measurand_correct() * 100.0
    )?;
    writeln!(out)?;
    writeln!(
        out,
        "  model route     {} attempted | {} not attempted",
        card.attempted(),
        card.not_attempted()
    )?;
    writeln!(
        out,
        "    proposed      {} = {} agreed + {} on an alternate reading + {} disagreed + {} false positive",
        card.proposed(),
        card.agreed(),
        card.agreed_on_alternate(),
        card.disagreed(),
        card.false_positives()
    )?;
    writeln!(
        out,
        "    declined      {} correctly | {} missed a usable row",
        card.correctly_declined(),
        card.missed()
    )?;
    match (card.precision(), card.precision_article_true()) {
        (Some(p), Some(t)) => {
            writeln!(
                out,
                "    precision     {:.1}% against this row | {:.1}% as a true reading of the article",
                p * 100.0,
                t * 100.0
            )?;
            writeln!(
                out,
                "                  deterministic: {:.1}% all rows, {:.1}% with a measurand, {:.1}% measurand right",
                b.precision() * 100.0,
                b.precision_with_measurand() * 100.0,
                b.precision_measurand_correct() * 100.0
            )?;
        }
        _ => writeln!(out, "    precision     n/a — nothing proposed")?,
    }
    match (card.recall(), card.recall_article_true()) {
        (Some(r), Some(t)) => writeln!(
            out,
            "    recall        {:.1}% of usable rows matched exactly | {:.1}% read truthfully",
            r * 100.0,
            t * 100.0
        )?,
        _ => writeln!(out, "    recall        n/a")?,
    }
    match card.measurand_precision() {
        Some(m) => writeln!(
            out,
            "    measurand     {:.1}% right, over agreed rows with a checkable label",
            m * 100.0
        )?,
        None => writeln!(out, "    measurand     n/a — no agreed row carries one")?,
    }

    let human = card.needs_a_human();
    if !human.is_empty() {
        writeln!(out)?;
        writeln!(
            out,
            "  NEEDS A HUMAN  {} row(s) proposed a magnitude the hand-read does not carry.",
            human.len()
        )?;
        writeln!(
            out,
            "                 Counted against precision until someone reads them."
        )?;
        for (n, s) in human {
            let note = set.row(n).map(|r| r.note.as_str()).unwrap_or("");
            writeln!(
                out,
                "    row {n:>2}  {}
            gold note: {note}",
                s.label()
            )?;
        }
    }

    if verbose {
        writeln!(out)?;
        writeln!(out, "  PER ROW")?;
        for (n, s) in &card.scores {
            let gold = set.row(*n);
            writeln!(
                out,
                "    row {n:>2}  gold {:<7} {}",
                gold.map(|r| r.verdict.as_str()).unwrap_or("?"),
                s.label()
            )?;
        }
    }
    Ok(())
}

fn render_entities(
    hits: &[pubtator::EntityHit],
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(hits)?)?,
        Format::Csv => {
            writeln!(out, "id,biotype,db,db_id,name,accession")?;
            for h in hits {
                let acc = h
                    .to_gene_ref()
                    .map(|g| g.accession().to_string())
                    .unwrap_or_else(|_| "-".into());
                writeln!(
                    out,
                    "{},{},{},{},{},{}",
                    h.id, h.biotype, h.db, h.db_id, h.name, acc
                )?;
            }
        }
        Format::Table => {
            for h in hits {
                let acc = h
                    .to_gene_ref()
                    .map(|g| g.accession().to_string())
                    .unwrap_or_else(|_| "(not a gene)".into());
                writeln!(out, "{:<24} {:<10} {:<28} {}", h.id, h.biotype, acc, h.name)?;
            }
        }
    }
    Ok(())
}

fn render_relations(
    rels: &[pubtator::Relation],
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(rels)?)?,
        Format::Csv => {
            writeln!(out, "relation,source,target,publications,direction")?;
            for r in rels {
                writeln!(
                    out,
                    "{},{},{},{},{}",
                    String::from(r.relation.clone()),
                    r.source,
                    r.target,
                    r.publications,
                    r.direction()
                        .map(|d| format!("{d:?}"))
                        .unwrap_or_else(|| "none".into())
                )?;
            }
        }
        Format::Table => {
            writeln!(
                out,
                "{:<20} {:<30} {:<24} {:>6}  DIR",
                "RELATION", "SOURCE", "TARGET", "PUBS"
            )?;
            for r in rels {
                writeln!(
                    out,
                    "{:<20} {:<30} {:<24} {:>6}  {}",
                    String::from(r.relation.clone()),
                    r.source,
                    r.target,
                    r.publications,
                    r.direction()
                        .map(|d| format!("{d:?}"))
                        .unwrap_or_else(|| "-".into())
                )?;
            }
            eprintln!(
                "\nnote: `publications` is a COUNT, not citations. These are \
                 Database-tier claims and cannot fill the compound->target slot. \
                 Run `dr pubtator search --e1 <SOURCE> --e2 <TARGET>` for PMIDs."
            );
        }
    }
    Ok(())
}

/// Per-passage view of an article, with the mentions grounded at each offset.
///
/// The `grounding` column is the point: `annotated` means PubTator marked that
/// occurrence, `same-form` means it did not and the identical surface form is
/// normalised elsewhere in the passage. In PMID 22028826 the gene in the
/// sentence that carries the 1.8-fold result is `same-form`, which is why the
/// weaker tier exists and why it stays visible.
fn render_fulltext(
    docs: &[dr_sources::bioc::BiocDocument],
    all_sections: bool,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    if format == Format::Json {
        writeln!(out, "{}", serde_json::to_string_pretty(docs)?)?;
        return Ok(());
    }

    for d in docs {
        writeln!(
            out,
            "{}  pmcid {}  passages {}  body_text {}",
            d.pmid,
            d.pmcid.as_deref().unwrap_or("-"),
            d.passages.len(),
            d.has_body_text()
        )?;
        for c in d.candidate_statements(all_sections) {
            writeln!(
                out,
                "  [{}{}] {}",
                c.section.as_str(),
                if c.section.reports_a_measured_result() {
                    ""
                } else {
                    " NOT-A-RESULT"
                },
                c.sentence.text.trim()
            )?;
            for (label, set) in [("gene", &c.genes), ("chem", &c.chemicals)] {
                for m in set.iter() {
                    writeln!(
                        out,
                        "      {label}: {:?} {} grounding={}",
                        m.annotation.text,
                        m.annotation.identifier.as_deref().unwrap_or("unnormalised"),
                        if m.grounding.is_annotated_here() {
                            "annotated"
                        } else {
                            "same-form"
                        }
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn render_search(
    parsed: &pubtator::SearchResponse,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(parsed)?)?,
        Format::Csv => {
            writeln!(out, "pmid,date,journal,doi,genes,title,snippet")?;
            for h in &parsed.results {
                let genes = h
                    .mentioned_ncbi_genes()
                    .into_iter()
                    .map(|(sym, acc)| format!("{sym}={acc}"))
                    .collect::<Vec<_>>()
                    .join(";");
                writeln!(
                    out,
                    "{},{},{},{},{},{:?},{:?}",
                    h.pmid,
                    h.date.as_deref().unwrap_or("-"),
                    h.journal,
                    h.doi.as_deref().unwrap_or("-"),
                    genes,
                    h.title,
                    h.clean_snippet()
                )?;
            }
        }
        Format::Table => {
            writeln!(
                out,
                "total hits: {} (page {}/{})\n",
                parsed.count, parsed.current, parsed.total_pages
            )?;
            for h in &parsed.results {
                let genes = h
                    .mentioned_ncbi_genes()
                    .into_iter()
                    .map(|(sym, acc)| format!("{sym} [{acc}]"))
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(
                    out,
                    "{}  {} ({})",
                    h.pmid,
                    h.journal,
                    h.date.as_deref().unwrap_or("n.d.")
                )?;
                writeln!(out, "  title:   {}", h.title)?;
                if !genes.is_empty() {
                    writeln!(out, "  genes:   {genes}")?;
                }
                let snippet = h.clean_snippet();
                if !snippet.is_empty() {
                    writeln!(out, "  snippet: {snippet}")?;
                }
                writeln!(out)?;
            }
        }
    }
    Ok(())
}

/// One line saying how much of a candidate's composite is arithmetic and how
/// much is the assumption that unscored dimensions resemble the scored ones
/// (`D-047`).
fn composite_summary(c: &CompositeScore) -> String {
    match c {
        CompositeScore::NotApplicable => {
            "composite: n/a -- the seven dimensions do not describe this route, so its score is \
             a route prior and does not compare with a paralog's"
                .to_string()
        }
        CompositeScore::NothingMeasured => {
            "composite: no dimension scored, so the seven-dimension mean is anywhere in \
             [0.000, 1.000]"
                .to_string()
        }
        CompositeScore::Measured { .. } => format!(
            "composite: [{:.3}, {:.3}] over all seven, point estimate {:.3} over the {:.0}% \
             that was scored; {:.0}% of the weight is unmeasured",
            c.floor(),
            c.ceiling(),
            c.point_estimate().unwrap_or_default(),
            (1.0 - c.unknown_weight()) * 100.0,
            c.unknown_weight() * 100.0
        ),
    }
}

/// Whether the first row of the ranked list is a finding, in one paragraph
/// (`D-047`). `D-042`'s rule: a list position is not an answer, so the report
/// says which it is.
///
/// Takes the weight vector because a `Decided` verdict is a share of it
/// exactly as a composite is (`D-072`): concentrating the scale on dimensions
/// two candidates both scored, or moving it onto one only the leader scored,
/// turns an undecided order into a decided one with nothing new measured. The
/// machine-readable report and the evidence store carried the vector from
/// `D-072` and this line did not, which left the verdict a human actually
/// reads stating a finding without naming the scale it is a finding on.
fn top_rank_summary(top: &TopRank, weights: &dr_rank::WeightVector) -> String {
    let under = format!("Under weights: {}.", weights.label());
    match top {
        TopRank::NoCandidates => "TOP RANK: no candidates.".to_string(),
        TopRank::Decided { symbol, margin } => format!(
            "TOP RANK: {symbol}, decided. Its composite floor clears every rival ceiling by \
             {margin:.3}, so no values the unscored dimensions could take reorder it. \
             {under} Decidability is a property of the evidence AND the scale, so a \
             different vector can withdraw this verdict without anything being remeasured \
             (`D-072`)."
        ),
        TopRank::Contested {
            symbol,
            contested_by,
            decided_against,
        } => format!(
            "TOP RANK: {symbol} leads the list and the lead is CONTESTED by {} of {}: {}. \
             Decided against the other {decided_against}. A contested pair's gap in point \
             estimates is partly a statement about which dimensions each had measured, not \
             about the genes (OQ-12); scoring the unscored dimensions on both is what settles \
             it. {under} Reweighting alone can also decide it, which is not a measurement \
             (`D-072`).",
            contested_by.len(),
            contested_by.len() + decided_against,
            contested_by.join(", ")
        ),
    }
}

fn render_layer1(report: &Layer1Report, format: Format, out: &mut dyn Write) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(report)?)?,
        Format::Csv => {
            writeln!(
                out,
                "rank,target_symbol,target_accession,role,direction,composite_score,composite_floor,composite_ceiling,scored_dimensions,abundance_ratio,abundance_tissue,ceiling_risk,slot1_tier,slot1_citation"
            )?;
            if let Layer1Verdict::Targets { candidates, .. } = &report.verdict {
                for (i, c) in candidates.iter().enumerate() {
                    writeln!(
                        out,
                        "{},{},{},{:?},{:?},{:.4},{:.4},{:.4},{},{},{},{:?},{:?},{:?}",
                        i + 1,
                        c.target.symbol(),
                        c.target.accession(),
                        c.role,
                        c.direction,
                        c.composite_score,
                        // The bounds travel with the point estimate: a CSV
                        // reader sorting on `composite_score` alone is making
                        // `OQ-12`'s comparison.
                        c.composite.floor(),
                        c.composite.ceiling(),
                        c.scored_dimensions,
                        // Empty, never 0: a missing ratio is not a ratio of zero.
                        c.abundance
                            .ratio()
                            .map(|r| format!("{r:.4}"))
                            .unwrap_or_default(),
                        match &c.abundance {
                            dr_layer1::ParalogAbundance::Measured { tissue, .. } => tissue.as_str(),
                            dr_layer1::ParalogAbundance::NotMeasured { .. } => "",
                        },
                        c.ceiling.risk_tier,
                        c.slot1_evidence.tier(),
                        c.slot1_evidence.provenance.citation()
                    )?;
                }
            }
        }
        Format::Table => {
            writeln!(
                out,
                "=== Layer 1 Target Selection: {} ({}) ===",
                report.case.disease_name, report.case.case_id
            )?;
            writeln!(
                out,
                "Disease gene: {} (aliases: {:?})",
                report.disease_gene,
                report.disease_gene.prior_symbols()
            )?;
            writeln!(
                out,
                "Variant gate: {:?} | X-linked: {} (mosaic: {}) | Endogenous adaptation (Falcucci 2025): {}",
                report.variant_assessment.consequence,
                report.variant_assessment.is_x_linked,
                report.variant_assessment.x_linked_mosaic,
                report.variant_assessment.endogenous_adaptation_plausible
            )?;
            writeln!(
                out,
                "Gate rationale: {}",
                report.variant_assessment.rationale
            )?;
            // Every SCORE below is a share of this vector (`D-072`). The JSON
            // report and the evidence store have carried it since that record;
            // the table is the one a person reads and it did not.
            writeln!(out, "Weights: {}\n", report.weights.label())?;

            match &report.verdict {
                Layer1Verdict::Targets {
                    candidates,
                    dropped,
                } => {
                    writeln!(
                        out,
                        "{:<4} {:<26} {:<24} {:<6} {:>7} {:>6}  {:<10}  SLOT-1 EVIDENCE",
                        "RANK", "TARGET", "ROLE", "DIR", "SCORE", "DIMS", "CEILING"
                    )?;
                    for (i, c) in candidates.iter().enumerate() {
                        writeln!(
                            out,
                            "#{:<3} {:<26} {:<24} {:<6} {:>7.3} {:>4}/7  {:<10}  {:?} ({})",
                            i + 1,
                            c.target.to_string(),
                            format!("{:?}", c.role),
                            format!("{:?}", c.direction),
                            c.composite_score,
                            c.scored_dimensions,
                            format!("{:?}", c.ceiling.risk_tier),
                            c.slot1_evidence.tier(),
                            c.slot1_evidence.provenance.citation()
                        )?;
                        if let Some(dims) = &c.dimensions {
                            for (name, status) in dims.as_array() {
                                match status {
                                    DimensionStatus::Scored { score, summary, .. } => {
                                        writeln!(
                                            out,
                                            "       + {:<28} {:>5.2}  {}",
                                            name,
                                            score.get(),
                                            summary
                                        )?;
                                    }
                                    DimensionStatus::Unscored { reason } => {
                                        writeln!(
                                            out,
                                            "       - {:<28}  ---   unscored: {}",
                                            name, reason
                                        )?;
                                    }
                                }
                            }
                        }
                        // Printed with `~` rather than `+`, and outside the
                        // seven, because it is reported and not weighted.
                        writeln!(
                            out,
                            "       ~ {:<28}  n/w   {}",
                            "paralog_abundance",
                            c.abundance.summary()
                        )?;
                        writeln!(out, "       = {}", composite_summary(&c.composite))?;
                        for flag in &c.ceiling.flags {
                            writeln!(out, "       ! ceiling [{:?}]: {}", flag.tier, flag.summary)?;
                        }
                    }
                    writeln!(
                        out,
                        "\n{}",
                        top_rank_summary(&report.verdict.top_rank(), &report.weights)
                    )?;
                    if !dropped.is_empty() {
                        writeln!(out, "\nDropped by ceiling:")?;
                        for d in dropped {
                            writeln!(out, "  x {}: {}", d.target, d.reason)?;
                        }
                    }
                }
                Layer1Verdict::Abstained {
                    reason,
                    dropped,
                    would_change_this,
                } => {
                    writeln!(out, "VERDICT: ABSTAINED")?;
                    writeln!(out, "  reason: {reason}")?;
                    for d in dropped {
                        writeln!(out, "  dropped {}: {}", d.target, d.reason)?;
                    }
                    for w in would_change_this {
                        writeln!(out, "  next:   {w}")?;
                    }
                }
            }
        }
    }
    Ok(())
}

async fn resolve_gene_for_cli(fetcher: &Fetcher, symbol: &str) -> Result<dr_core::GeneRef> {
    Ok(dr_run::resolve_gene(fetcher, symbol).await?.gene)
}

fn render_target_compound_report(
    rep: &TargetCompoundReport,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    match format {
        Format::Json => {
            writeln!(out, "{}", serde_json::to_string_pretty(rep)?)?;
        }
        Format::Csv => {
            writeln!(
                out,
                "target_symbol,target_accession,direction,engine,compound,log2_fc,fold_change,padj,l1000_tier,isoform_resolved,context_or_note,condition,provenance"
            )?;
            write_target_compound_csv_rows(rep, out)?;
        }
        Format::Table => {
            write_target_compound_table(rep, out)?;
        }
    }
    Ok(())
}

/// How close an effect gets to showing the target's product works.
///
/// Printed for every Slot-2-ready effect, including the ones that read well.
/// A ceiling that is only mentioned when it is bad is a ceiling a reader
/// learns to skip.
fn ceiling_note(eff: &dr_core::MeasuredEffect, class: dr_core::GeneClass) -> String {
    use dr_core::EvidenceCeiling;
    match eff.evidence_ceiling(class) {
        EvidenceCeiling::Functional => format!(" [ceiling: functional, {class}]"),
        EvidenceCeiling::ExpressionProxy => format!(
            " [ceiling: expression_proxy -- {class}, so \"working\" means {}; this measures {}]",
            class.functional_readout(),
            eff.measurand()
        ),
        EvidenceCeiling::Undetermined => " [ceiling: undetermined -- gene class unresolved]".into(),
    }
}

/// Which experiment produced the magnitude (`D-048`).
///
/// Printed next to every effect for the same reason the measurand is: one
/// article reports the same compound and gene at several conditions and is
/// right about all of them, so a reader comparing two numbers has to be able
/// to see whether they are about the same experiment. An unstated condition
/// prints as such rather than being omitted, because a blank reads as
/// "nothing to say" and an absent field reads as "never asked".
fn condition_note(eff: &dr_core::MeasuredEffect) -> String {
    match eff.condition().description() {
        Some(d) => format!(", condition: {d}"),
        None => ", condition not stated".to_string(),
    }
}

/// A duration a human reads at a glance rather than one they parse.
///
/// `1h 52m` and `3.4s`, not `6720.148s`: the figure exists so someone can tell
/// a slow run from a hung one, and seconds past four digits do not help.
fn human_elapsed(d: std::time::Duration) -> String {
    let secs = d.as_secs();
    match secs {
        0..=59 => format!("{:.1}s", d.as_secs_f64()),
        60..=3599 => format!("{}m {:02}s", secs / 60, secs % 60),
        _ => format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60),
    }
}

/// Absolute levels, where the effect carries them.
///
/// A fold change with no baseline cannot distinguish a meaningful rise from a
/// large multiple of nearly nothing, so where levels exist the resulting level
/// and its fraction of the reference are printed next to the ratio.
fn levels_note(eff: &dr_core::MeasuredEffect) -> String {
    use dr_core::Levels;
    match eff.levels() {
        Levels::Known {
            baseline,
            reference,
            units,
            source,
            context_match,
        } => {
            let resulting = eff.resulting_level().unwrap_or(f64::NAN);
            let ratio = eff.reference_ratio();
            format!(
                "\n              levels: {baseline:.2} -> {resulting:.2} {units} against reference {reference:.2}{} [{source}; context {context_match}]",
                match ratio {
                    Some(r) => format!(" ({r:.2}x of reference)"),
                    None => String::new(),
                }
            )
        }
        Levels::NotAvailable => String::new(),
    }
}

fn render_layer2(report: &Layer2Report, format: Format, out: &mut dyn Write) -> Result<()> {
    match format {
        Format::Json => {
            writeln!(out, "{}", serde_json::to_string_pretty(report)?)?;
        }
        Format::Csv => {
            writeln!(
                out,
                "target_symbol,target_accession,direction,engine,compound,log2_fc,fold_change,padj,l1000_tier,isoform_resolved,context_or_note,condition,provenance"
            )?;
            for tr in &report.target_reports {
                write_target_compound_csv_rows(tr, out)?;
            }
            if let Some(pr) = &report.pathway_report {
                for d in &pr.drug_candidates {
                    writeln!(
                        out,
                        "{},-,Up,EngineP,{},,,,n/a,true,{},{}",
                        d.pathway_node_symbol,
                        csv_escape(&d.compound),
                        csv_escape(&format!(
                            "{} ({}, stage={})",
                            d.mechanism_of_action, d.action_type, d.max_clinical_stage
                        )),
                        csv_escape(&d.provenance.citation())
                    )?;
                }
            }
        }
        Format::Table => {
            writeln!(
                out,
                "=== Layer 2 Compound Selection: {} ({}) ===",
                report.disease_name, report.case_id
            )?;
            writeln!(out, "Disease gene: {}", report.disease_gene)?;
            for tr in &report.target_reports {
                writeln!(out)?;
                write_target_compound_table(tr, out)?;
            }
            if let Some(pr) = &report.pathway_report {
                writeln!(
                    out,
                    "\n--- Engine P (Pathway / Downstream for {} [{}]) ---",
                    pr.seed_symbol, pr.seed_ensembl_id
                )?;
                if !pr.pathways.is_empty() {
                    let p_names: Vec<String> = pr
                        .pathways
                        .iter()
                        .map(|p| format!("{} ({})", p.pathway, p.pathway_id))
                        .collect();
                    writeln!(out, "Reactome pathways: {}", p_names.join("; "))?;
                }
                for d in pr.drug_candidates.iter().take(10) {
                    writeln!(
                        out,
                        "  [Engine P] {:<22} -> {:<8} | {:<10} | {} ({})",
                        d.compound,
                        d.pathway_node_symbol,
                        d.max_clinical_stage,
                        d.mechanism_of_action,
                        d.chembl_id
                    )?;
                }
            }
            if let Some(kg) = &report.kg_prior_report {
                writeln!(
                    out,
                    "\n--- Engine K (Demoted KG Prior — TxGNN; barred from Slot 2) ---"
                )?;
                writeln!(
                    out,
                    "Total scored: {} | Promiscuous hubs flagged: {} | Identical-score collapsed: {}",
                    kg.total_drugs_scored,
                    kg.promiscuous_hubs_flagged,
                    kg.collapsed_embeddings_flagged
                )?;
                for row in &kg.top_indications {
                    writeln!(
                        out,
                        "  [Formulary prior]      #{:<5} {:<20} ({}) score={:.3} ({:.1}%ile)",
                        row.rank, row.drug, row.drug_id, row.score, row.percentile
                    )?;
                }
                for row in &kg.audited_compounds {
                    writeln!(
                        out,
                        "  [Anchor audit]         #{:<5} {:<20} ({}) score={:.3} ({:.1}%ile)",
                        row.rank, row.drug, row.drug_id, row.score, row.percentile
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn write_target_compound_csv_rows(
    tr: &TargetCompoundReport,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    for lh in &tr.literature_hits {
        let (lfc, fc, padj, ctx, cond, prov) = match &lh.measured_effect {
            Some(eff) => (
                format!("{:.3}", eff.log2_fold_change()),
                format!("{:.2}", eff.fold_change()),
                eff.padj().map(|p| format!("{p:.4}")).unwrap_or_default(),
                eff.context().to_string(),
                // Empty where the source does not state it. A reader
                // comparing two rows needs to see that the cell was asked and
                // came back blank, which is why the column is always present.
                eff.condition()
                    .description()
                    .unwrap_or_default()
                    .to_string(),
                eff.provenance().citation(),
            ),
            None => {
                let first_pmid = lh
                    .papers
                    .first()
                    .map(|p| p.pmid.to_string())
                    .unwrap_or_default();
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    lh.isoform_note.clone(),
                    String::new(),
                    first_pmid,
                )
            }
        };
        writeln!(
            out,
            "{},{},{:?},EngineL,{},{},{},{},n/a,{},{},{},{}",
            tr.target.symbol(),
            tr.target.accession(),
            tr.direction,
            csv_escape(&lh.compound),
            lfc,
            fc,
            padj,
            lh.isoform_resolved,
            csv_escape(&ctx),
            csv_escape(&cond),
            csv_escape(&prov)
        )?;
    }
    for sh in &tr.signature_report.hits {
        // `D-033`: the effect-size columns are left empty for a hit that has a
        // direction and no magnitude, rather than filled with a rank statistic
        // that a reader would take for a fold change. An empty cell is a
        // truthful answer to "what was the effect size"; 3.32x was not.
        let (log2fc, foldchange, padj, tier_str) = match sh.effect.quantified() {
            Some(eff) => (
                format!("{:.3}", eff.log2_fold_change()),
                format!("{:.2}", eff.fold_change()),
                eff.padj().map(|p| format!("{p:.4}")).unwrap_or_default(),
                eff.l1000_tier()
                    .map(|t| format!("{t:?}"))
                    .unwrap_or_else(|| "direct_rnaseq".into()),
            ),
            None => (
                String::new(),
                String::new(),
                String::new(),
                "direction_only_no_effect_size".into(),
            ),
        };
        writeln!(
            out,
            "{},{},{:?},EngineS,{},{},{},{},{},true,{},{},{}",
            tr.target.symbol(),
            tr.target.accession(),
            tr.direction,
            csv_escape(&sh.compound),
            log2fc,
            foldchange,
            padj,
            tier_str,
            csv_escape(sh.effect.context()),
            csv_escape(sh.effect.condition().description().unwrap_or_default()),
            csv_escape(&sh.effect.provenance().citation())
        )?;
    }
    Ok(())
}

fn write_target_compound_table(
    tr: &TargetCompoundReport,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    writeln!(
        out,
        "--- Target: {} ({:?}) | L1000 tier: {:?} (matched {:?}) | Slot-2 ready effects: {} ---",
        tr.target,
        tr.direction,
        tr.signature_report.l1000_tier,
        tr.signature_report.l1000_matched_symbol,
        tr.slot2_effects.len()
    )?;
    // The whole funnel, whenever papers were read (`D-050`). Each stage is
    // the next one's denominator, so a zero only means something about the
    // literature when the stages above it are not zero. Nothing prints when
    // the route was off: it is off by default and a line per target saying so
    // would be noise.
    let f = &tr.extraction;
    if f.was_run() {
        writeln!(
            out,
            "  [Engine L] extraction funnel: vocabulary {} | {} compound(s), {} unresolved \
             | {} paper(s) read | {} piece(s) naming a pair | {} read by the model \
             | {} verified | {} unread",
            f.vocabulary,
            f.compounds_considered,
            f.compounds_unresolved,
            f.papers_read,
            f.statements_about_a_pair,
            f.sentences_attempted,
            f.readings_verified,
            f.sentences_unread,
        )?;
        if let Some(reader) = &f.reader {
            writeln!(
                out,
                "               reader {reader}: {} | {} verified reading(s) kept out of Slot 2",
                f.reader_trust.as_deref().unwrap_or("trust not recorded"),
                f.readings_not_admitted
            )?;
        }
        if f.free_copies.route_on {
            let fc = &f.free_copies;
            let verdicts: Vec<String> = fc
                .by_verdict
                .iter()
                .map(|(v, n)| format!("{n} {}", v.label()))
                .collect();
            writeln!(
                out,
                "               free copies: {} paper(s) without PubTator full text \
                 -> {} read, {} piece(s) naming a pair [{}]",
                fc.papers_without_full_text,
                fc.read(),
                fc.statements_about_pair,
                verdicts.join(", ")
            )?;
        }
        if f.free_copies.pubtator_unavailable > 0 {
            writeln!(
                out,
                "               {} paper(s) whose PubTator export could not be fetched or \
                 parsed: not counted as lacking full text",
                f.free_copies.pubtator_unavailable
            )?;
        }
        if f.figures.route_on {
            let g = &f.figures;
            let missing: Vec<String> = g
                .images_unavailable
                .iter()
                .map(|(why, n)| format!("{n} {why}"))
                .collect();
            writeln!(
                out,
                "               figures: {} legend(s) about a pair -> {} image(s) read, \
                 {} read by the model, {} unread, {} verified, {} admitted to Slot 2",
                g.legends_about_pair, g.images_read, g.attempted, g.unread, g.verified, g.admitted
            )?;
            writeln!(out, "               figure trust: {}", g.trust)?;
            if !missing.is_empty() {
                writeln!(out, "               no image: {}", missing.join(", "))?;
            }
            for (rule, n) in &g.refused_by_rule {
                writeln!(out, "               figure refused x{n}: {rule}")?;
            }
        }
        for (rule, n) in &f.refused_by_rule {
            writeln!(out, "               refused x{n}: {rule}")?;
        }
        if let Some(why) = f.why_no_reading() {
            writeln!(out, "               no reading, because {why}")?;
        }
        if !f.zero_is_about_the_literature() {
            writeln!(
                out,
                "               NOTE: a zero from this funnel is NOT a claim about the \
                 literature (`D-046`)"
            )?;
        }
    }
    if tr.literature_hits.is_empty() {
        writeln!(
            out,
            "  [Engine L] No directional chemical->gene relations in PubTator 3"
        )?;
    } else {
        for lh in &tr.literature_hits {
            let pmids: Vec<String> = lh.papers.iter().map(|p| p.pmid.to_string()).collect();
            let slot2_tag = match &lh.measured_effect {
                // The measurand is printed next to the magnitude, never
                // omitted: `D-041` found one paper reporting 1.8x, 1.2x and
                // 3.5x for one compound and gene, so a bare fold change does
                // not identify which result is being quoted. An effect whose
                // measurand cannot answer Slot 2 is labelled as such rather
                // than as ready.
                Some(eff) if eff.can_fill_slot2() => format!(
                    "SLOT-2 READY ({:.2}x {}, log2FC={:+.2}, context: {}{}){}{}",
                    eff.fold_change(),
                    eff.measurand(),
                    eff.log2_fold_change(),
                    eff.context(),
                    condition_note(eff),
                    // The ceiling says whether this measurand could ever show
                    // the target's product *working*, given what the gene does
                    // (`D-044`). It labels; it does not withhold the hit.
                    ceiling_note(eff, tr.target_class),
                    levels_note(eff),
                ),
                Some(eff) => format!(
                    "effect size present but NOT Slot-2 eligible ({:.2}x {}, context: {}{})",
                    eff.fold_change(),
                    eff.measurand(),
                    eff.context(),
                    condition_note(eff)
                ),
                None => format!(
                    "relation {:?} via {} (isoform_resolved={}: {})",
                    lh.relation_type, lh.matched_gene_symbol, lh.isoform_resolved, lh.isoform_note
                ),
            };
            writeln!(
                out,
                "  [Engine L] {:<22} | {} paper(s) [{}] | {}",
                lh.compound,
                lh.papers.len(),
                pmids.join(", "),
                slot2_tag
            )?;
        }
    }

    if tr.signature_report.hits.is_empty() {
        writeln!(out, "  [Engine S] No measured perturbation hits returned")?;
    } else {
        for sh in &tr.signature_report.hits {
            // The ceiling and the absolute levels belong on this line as much
            // as on Engine L's: the CDKL5 anchor's Slot 2 comes from here, and
            // it is the fill whose ceiling the reader most needs to see.
            // The condition belongs here for the same reason: this is where
            // the CDKL5 anchor's 2.53x is printed, and a screen states the
            // dose and duration it was run at (`D-048`). A direction-only hit
            // has no magnitude, so it has no condition and prints none.
            let (ceiling, levels, condition) = match sh.effect.quantified() {
                Some(eff) => (
                    ceiling_note(eff, tr.target_class),
                    levels_note(eff),
                    condition_note(eff),
                ),
                None => (String::new(), String::new(), String::new()),
            };
            writeln!(
                out,
                "  [Engine S] {:<22} | {:?} (tissue_matched={}) | {} | {}{}{}{}",
                sh.compound,
                sh.source_kind,
                sh.tissue_matched,
                sh.effect.summary(),
                sh.effect.context(),
                condition,
                ceiling,
                levels
            )?;
        }
    }

    if let Some(prop) = &tr.signature_report.proposed_screen {
        writeln!(
            out,
            "  [Proposed Screen] Model: {} | Measure: {} [ceiling: {}]",
            prop.cell_model.model,
            prop.readouts.abundance.measurand,
            prop.readouts.abundance_ceiling()
        )?;
        if let Some(f) = &prop.readouts.functional {
            writeln!(
                out,
                "                    And:   {} -- {}",
                f.measurand, f.assay
            )?;
        }
        writeln!(out, "                    Why:   {}", prop.rationale)?;
    }
    Ok(())
}

/// One proposed screen, in the form someone designing the experiment needs
/// (`D-074`): what to measure, how close the measurement gets to showing the
/// product works, which slots a result could fill, and which approved drugs
/// are waiting on it.
///
/// Since `D-073` this is the output that can change a verdict, so every line
/// here is derived from the run rather than fixed: the readouts come from the
/// target's gene class (`D-044`), the model from the case's tissue category
/// (invariant 6), and the shortlist from the candidates the run actually
/// considered and could not emit.
fn render_proposed_screen(
    ps: &dr_layer2::signature::ProposedScreen,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    use dr_core::screen::Shortlist;

    const SHOWN: usize = 10;

    writeln!(
        out,
        "  * Target: {} ({:?}) | class: {}",
        ps.target, ps.direction, ps.target_class
    )?;
    let basis = match ps.cell_model.basis {
        Some(t) => format!("chosen by tissue category: {}", t.label()),
        None if ps.cell_model.resolved.is_empty() => {
            "generic: this case names no tissue the vocabulary resolves".to_string()
        }
        None => format!(
            "generic: no model for {} in the table",
            ps.cell_model
                .resolved
                .iter()
                .map(|t| t.label())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    writeln!(out, "    Model:     {} ({basis})", ps.cell_model.model)?;
    let r = &ps.readouts;
    writeln!(
        out,
        "    Measure:   {} -- {} [ceiling: {}]",
        r.abundance.measurand,
        r.abundance.assay,
        r.abundance_ceiling()
    )?;
    if let Some(f) = &r.functional {
        writeln!(
            out,
            "    And:       {} -- {} [ceiling: {}]",
            f.measurand,
            f.assay,
            f.ceiling(r.class)
        )?;
    }
    if let Some(why) = r.why_functional() {
        writeln!(out, "               {why}")?;
    }
    let fills = ps.fills();
    if fills.is_empty() {
        writeln!(
            out,
            "    Fills:     no slot -- this screen confirms a direction and cannot complete a \
             candidate on its own"
        )?;
    } else {
        writeln!(
            out,
            "    Fills:     {}",
            fills
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join("; ")
        )?;
        if fills.contains(&dr_core::Slot::CompoundToTarget) {
            writeln!(
                out,
                "               a result fills that slot only if it carries:"
            )?;
            for req in dr_core::screen::SLOT2_RESULT_REQUIREMENTS {
                writeln!(out, "                 - {req}")?;
            }
        }
    }
    writeln!(out, "    Rationale: {}", ps.rationale)?;
    match &ps.shortlist {
        Shortlist::NotAssembled => writeln!(
            out,
            "    Shortlist: not assembled -- no compound has been resolved for this target, \
             which is not the same claim as no drug waiting on this screen (`D-023`)"
        )?,
        Shortlist::Assembled(a) => {
            let by_kind = if a.not_approved_by_kind.is_empty() {
                String::new()
            } else {
                format!(
                    " [{}]",
                    a.not_approved_by_kind
                        .iter()
                        .map(|(k, n)| format!("{n} {k}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            writeln!(
                out,
                "    Shortlist: {} approved drug(s), of {} record(s) considered for this \
                 target; {} record(s) did not clear invariant 7 and are not listed{by_kind}; \
                 {} would be unblocked by this screen alone",
                a.entries.len(),
                a.considered,
                a.not_approved,
                a.unblocked_count()
            )?;
            for e in a.entries.iter().take(SHOWN) {
                let blocked = if e.blocked_by.is_empty() {
                    "nothing".to_string()
                } else {
                    e.blocked_by
                        .iter()
                        .map(|s| s.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let mark = if e.unblocked_by_this_screen {
                    "   <= this screen is the only thing missing"
                } else {
                    ""
                };
                writeln!(
                    out,
                    "                 {} -- blocked by: {blocked}{mark}",
                    e.compound
                )?;
            }
            if a.entries.len() > SHOWN {
                writeln!(
                    out,
                    "                 ({} of {} shown, closest to emittable first -- a position \
                     here is not a rank; the rest are in --format json)",
                    SHOWN,
                    a.entries.len()
                )?;
            }
            // What a cleared Slot 4 on a listed drug does and does not
            // establish (`D-075`). Printed only when a listed drug carries a
            // passing one, because that is when the mark above reads as a
            // clearance.
            if a.lists_a_drug_whose_safety_check_passed() {
                writeln!(
                    out,
                    "               NOTE: {}",
                    dr_core::screen::SLOT4_ON_A_SHORTLISTED_DRUG
                )?;
            }
        }
    }
    for lead in &ps.transfer_leads {
        let why = match lead.decision {
            dr_core::transfer::TransferDecision::BelowThreshold { threshold } => {
                format!("below threshold {threshold:.3}")
            }
            dr_core::transfer::TransferDecision::ThresholdNotSet => "no threshold set".to_string(),
            dr_core::transfer::TransferDecision::Admitted => "admitted".to_string(),
        };
        writeln!(
            out,
            "    Transfer lead: {} -- {} ({why})",
            lead.compound,
            lead.transferred.describe()
        )?;
    }
    Ok(())
}

fn render_safety_verdict(
    compound: &str,
    target: &str,
    disease: &str,
    verdict: &dr_core::SafetyVerdict,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(verdict)?)?,
        Format::Csv => {
            writeln!(
                out,
                "compound,target,disease,direction_check_passed,risk_tier,flags"
            )?;
            writeln!(
                out,
                "{},{},{},{},{:?},{}",
                csv_escape(compound),
                csv_escape(target),
                csv_escape(disease),
                verdict.direction_check_passed,
                verdict.risk,
                csv_escape(
                    &verdict
                        .flags
                        .iter()
                        .map(|f| format!("[{}] {}", f.kind.label(), f.message))
                        .collect::<Vec<_>>()
                        .join(" | ")
                )
            )?;
        }
        Format::Table => {
            writeln!(
                out,
                "=== Layer 3 Direction & Safety Check: {} -> {} ({}) ===",
                compound, target, disease
            )?;
            writeln!(
                out,
                "Direction check passed: {} | Risk tier: {:?}",
                verdict.direction_check_passed, verdict.risk
            )?;
            render_safety_flags(&verdict.flags, "  ", out)?;
            for s in &verdict.supporting {
                writeln!(out, "  + [{}] {}", s.provenance.citation(), s.statement)?;
            }
        }
    }
    Ok(())
}

/// Flags from a safety pass: blocking first and labelled, so the reason for a
/// failure cannot be read off a discounted match (`D-042`).
///
/// One writer for both the verdict view and a withheld candidate's, because
/// the ordering *is* `D-042`'s decision and two copies of it drift.
fn render_safety_flags(
    flags: &[dr_core::candidate::SafetyFlag],
    indent: &str,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    for f in flags.iter().filter(|f| f.blocks()) {
        writeln!(out, "{indent}! [{}] {f}", f.kind.label())?;
    }
    for f in flags.iter().filter(|f| !f.blocks()) {
        writeln!(out, "{indent}- [{}] {f}", f.kind.label())?;
    }
    Ok(())
}

/// Render a rate that may be undefined.
///
/// A rate over an empty denominator prints `n/a`, never `0.00`. "Nothing was
/// measured" and "measured, and it was zero" must not look the same.
fn pct(v: Option<f64>) -> String {
    match v {
        Some(v) => format!("{:.1}%", v * 100.0),
        None => "n/a".to_string(),
    }
}

fn outcome_label(outcome: &PairOutcome) -> String {
    match outcome {
        PairOutcome::Emitted { rank } => format!("EMITTED #{rank}"),
        PairOutcome::Withheld { slots, .. } => {
            // Every blocked slot, with its state. A pair withheld on a failed
            // Slot 4 used to render as `WITHHELD []` (`D-037`).
            let blocked: Vec<String> = slots
                .blocked()
                .iter()
                .map(|(slot, state)| format!("{slot}: {state}"))
                .collect();
            format!("WITHHELD [{}]", blocked.join("; "))
        }
        PairOutcome::NotSurfaced => "NOT SURFACED".to_string(),
        PairOutcome::NotRun { .. } => "NOT RUN".to_string(),
    }
}

fn render_bench(report: &BenchmarkReport, format: Format, out: &mut dyn Write) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(report)?)?,
        Format::Csv => {
            writeln!(
                out,
                "entry_id,disease,gene,entry_status,drug,verdict,basis,outcome,our_rank,baseline_arms,detail"
            )?;
            for e in &report.entries {
                let status = match &e.status {
                    EntryStatus::Ran { outcome } => match outcome {
                        RunOutcome::Emitted { .. } => "ran".to_string(),
                        RunOutcome::Abstained { stage } => {
                            format!("ran:abstained:{}", stage.label().replace(' ', "_"))
                        }
                    },
                    EntryStatus::NotAttempted { .. } => "not_attempted".to_string(),
                    EntryStatus::Failed { .. } => "failed".to_string(),
                };
                // An entry with no labels still gets a row. Emitting only
                // labeled pairs would make a declared-unscorable entry vanish
                // from the CSV, which is the silent-omission failure mode this
                // project keeps tripping over.
                if e.pairs.is_empty() {
                    let detail = match &e.status {
                        EntryStatus::NotAttempted { reason } => reason.clone(),
                        EntryStatus::Failed { error } => error.clone(),
                        EntryStatus::Ran { .. } => "no labels".to_string(),
                    };
                    writeln!(
                        out,
                        "{},{},{},{},,,,NO LABELS,,,{}",
                        csv_escape(&e.entry_id),
                        csv_escape(&e.disease_name),
                        csv_escape(&e.causal_gene_symbol),
                        status,
                        csv_escape(&detail),
                    )?;
                }
                for p in &e.pairs {
                    let arms: Vec<String> = p
                        .baselines
                        .iter()
                        .map(|b| match b.of_total {
                            Some(t) => format!("{}#{}/{}", b.arm, b.rank, t),
                            None => format!("{}#{}", b.arm, b.rank),
                        })
                        .collect();
                    let detail = match &p.outcome {
                        PairOutcome::Withheld { rationale, .. } => rationale.clone(),
                        PairOutcome::NotRun { reason } => reason.clone(),
                        _ => String::new(),
                    };
                    writeln!(
                        out,
                        "{},{},{},{},{},{:?},{:?},{},{},{},{}",
                        csv_escape(&e.entry_id),
                        csv_escape(&e.disease_name),
                        csv_escape(&e.causal_gene_symbol),
                        status,
                        csv_escape(&p.drug_name),
                        p.verdict,
                        p.basis,
                        csv_escape(&outcome_label(&p.outcome)),
                        p.outcome
                            .emitted_rank()
                            .map(|r| r.to_string())
                            .unwrap_or_default(),
                        csv_escape(&arms.join(" | ")),
                        csv_escape(&detail),
                    )?;
                }
            }
        }
        Format::Table => {
            let m = &report.metrics;
            writeln!(out, "LABELED SET  {}", report.labeled_set.trim())?;
            writeln!(
                out,
                "BASELINE     arms: {} | poorly-ranked cutoff: top {}",
                if report.baseline_arms.is_empty() {
                    "none loaded (comparisons absent, not unfavourable)".to_string()
                } else {
                    report.baseline_arms.join(", ")
                },
                report.baseline_top_k
            )?;
            writeln!(out)?;

            for e in &report.entries {
                let status = match &e.status {
                    EntryStatus::Ran { outcome } => match outcome {
                        RunOutcome::Emitted { .. } => "ran".to_string(),
                        RunOutcome::Abstained { stage } => format!(
                            "ran, ABSTAINED at {} — {}",
                            stage.label(),
                            describe_abstention(stage)
                        ),
                    },
                    EntryStatus::NotAttempted { reason } => {
                        format!("NOT ATTEMPTED — {}", reason.trim())
                    }
                    EntryStatus::Failed { error } => format!("FAILED — {error}"),
                };
                writeln!(
                    out,
                    "{}  {} [{}]\n    status: {}",
                    e.entry_id, e.disease_name, e.causal_gene_symbol, status
                )?;
                if e.pairs.is_empty() {
                    writeln!(out, "    (no labels: contributes behaviour, not scores)")?;
                }
                for p in &e.pairs {
                    let arms: Vec<String> = p
                        .baselines
                        .iter()
                        .map(|b| match b.of_total {
                            Some(t) => format!("{} #{}/{}", b.arm, b.rank, t),
                            None => format!("{} #{}", b.arm, b.rank),
                        })
                        .collect();
                    writeln!(
                        out,
                        "    {:<16} {:?} / {:?}\n        ours: {:<28} baseline: {}",
                        p.drug_name,
                        p.verdict,
                        p.basis,
                        outcome_label(&p.outcome),
                        if arms.is_empty() {
                            "not covered".to_string()
                        } else {
                            arms.join(", ")
                        }
                    )?;
                }
                if !e.unlabeled_emissions.is_empty() {
                    writeln!(
                        out,
                        "    unlabeled emissions ({}): {}",
                        e.unlabeled_emissions.len(),
                        e.unlabeled_emissions.join(", ")
                    )?;
                }
                if e.screens.screens > 0 {
                    writeln!(
                        out,
                        "    proposed screens: {} | {} approved drug(s) waiting, {} unblocked by \
                         one of them | {} considered record(s) did not clear invariant 7{}",
                        e.screens.screens,
                        e.screens.drugs_waiting,
                        e.screens.unblocked_by_a_screen,
                        e.screens.not_approved,
                        if e.screens.shortlist_not_assembled > 0 {
                            format!(
                                " | {} shortlist(s) NOT ASSEMBLED",
                                e.screens.shortlist_not_assembled
                            )
                        } else {
                            String::new()
                        }
                    )?;
                }
                writeln!(out)?;
            }

            writeln!(out, "METRICS")?;
            writeln!(
                out,
                "  entries         {} total | {} ran | {} not attempted | {} failed",
                m.entries_total, m.entries_runnable, m.entries_not_run, m.entries_failed
            )?;
            writeln!(
                out,
                "  abstention      {} of {} ran = {}",
                m.entries_abstained,
                m.entries_runnable,
                pct(m.abstention_rate())
            )?;
            if m.entries_abstained > 0 {
                writeln!(
                    out,
                    "    where it stopped   {} no target | {} no compound | {} all withheld",
                    m.abstained_no_target, m.abstained_no_compound, m.abstained_all_withheld
                )?;
                // Printed whether or not it is zero, because the number being
                // zero is the thing that makes the abstention rate readable
                // as a finding (`D-031`).
                writeln!(
                    out,
                    "    of those, {} caused by OUR OWN gap, not the evidence (no hazard keywords for the disease, so Slot 4 fails closed for every compound — OQ-6)",
                    m.abstained_on_our_gap
                )?;
            }
            writeln!(
                out,
                "  positives       {} scored ({} confirmatory) | {} recovered | {} withheld | {} not surfaced | {} not run",
                m.positives_scored,
                m.confirmatory_positives_scored,
                m.positive_ranks.len(),
                m.positives_withheld,
                m.positives_not_surfaced,
                m.positives_not_run
            )?;
            writeln!(
                out,
                "  recall          @1 {} | @5 {} | @10 {} | MRR {}",
                pct(m.recall_at(1)),
                pct(m.recall_at(5)),
                pct(m.recall_at(10)),
                m.mrr()
                    .map(|v| format!("{v:.3}"))
                    .unwrap_or_else(|| "n/a".into())
            )?;
            writeln!(
                out,
                "  negatives       {} scored | {} rejected | {} false positives = {}",
                m.negatives_scored,
                m.negatives_rejected,
                m.false_positives,
                pct(m.false_positive_rate())
            )?;
            writeln!(
                out,
                "  coverage        {} of labeled pairs attempted",
                pct(m.coverage())
            )?;
            writeln!(out, "  unlabeled       {} emissions", m.unlabeled_emissions)?;
            {
                // What the run proposed measuring (`D-074`). Printed next to
                // the emission count because since `D-073` this is the output
                // that can change a case, and a run that emits nothing and
                // proposes nothing is not the same result as a run that emits
                // nothing and names eight measurements.
                let mut total = dr_bench::metrics::ScreenSummary::default();
                for e in &report.entries {
                    total.add(&e.screens);
                }
                writeln!(
                    out,
                    "  screens         {} proposed | {} (entry, drug) pair(s) waiting | {} \
                     unblocked by one screen | {} considered record(s) did not clear \
                     invariant 7",
                    total.screens,
                    total.drugs_waiting,
                    total.unblocked_by_a_screen,
                    total.not_approved
                )?;
                if total.drugs_waiting > 0 {
                    writeln!(
                        out,
                        "                  a drug is counted once per entry it waits in, so \
                         these are pairs and not distinct drugs (`D-019`)"
                    )?;
                }
                if total.unblocked_by_a_screen > 0 {
                    // The unblocked figure counts exactly the drugs whose
                    // Slot 4 passed, so the scoreboard carries the same
                    // sentence the shortlist does (`D-075`). One statement,
                    // two sites.
                    writeln!(
                        out,
                        "                  {}",
                        dr_core::screen::SLOT4_ON_A_SHORTLISTED_DRUG
                    )?;
                }
                if total.shortlist_not_assembled > 0 {
                    writeln!(
                        out,
                        "                  {} shortlist(s) NOT ASSEMBLED -- Layer 3 did not apply \
                         the approval gate, which is a defect and not a finding",
                        total.shortlist_not_assembled
                    )?;
                }
            }

            writeln!(out)?;
            if m.differentiating_pairs.is_empty() {
                writeln!(
                    out,
                    "DIFFERENTIATING PAIRS  none (a positive we emit that every covering baseline buries)"
                )?;
            } else {
                writeln!(
                    out,
                    "DIFFERENTIATING PAIRS  {} — emitted by us, buried by every covering baseline",
                    m.differentiating_pairs.len()
                )?;
                for d in &m.differentiating_pairs {
                    let arms: Vec<String> = d
                        .baselines
                        .iter()
                        .map(|b| match b.of_total {
                            Some(t) => format!("{} #{}/{}", b.arm, b.rank, t),
                            None => format!("{} #{}", b.arm, b.rank),
                        })
                        .collect();
                    writeln!(
                        out,
                        "  {} {} -> {} (ours #{}) vs {}",
                        d.entry_id,
                        d.disease_name,
                        d.drug_name,
                        d.our_rank,
                        arms.join(", ")
                    )?;
                }
            }
        }
    }
    Ok(())
}

/// The four outcome lists (`D-086`), each record with its amounts, what is
/// missing and every label. The labels are printed on every row because
/// nothing is left out of the lists, so they are all that separates a
/// well-supported record from a barely supported one.
fn render_outcome_lists(lists: &dr_core::outcome::OutcomeLists, out: &mut dyn Write) -> Result<()> {
    use dr_core::outcome::OutcomeList;
    let Some(counts) = lists.counts() else {
        writeln!(
            out,
            "--- OUTCOME LISTS ---\n  (This report was written before records were sorted into lists.)\n"
        )?;
        return Ok(());
    };
    writeln!(
        out,
        "--- OUTCOME LISTS ({} records, each in exactly one list; records, not distinct drugs) ---",
        counts.iter().sum::<usize>()
    )?;
    for (list, n) in OutcomeList::ALL.iter().zip(counts) {
        writeln!(
            out,
            "  {:<13}{:>5}   next: {}",
            list.label(),
            n,
            list.next_step()
        )?;
    }
    writeln!(
        out,
        "  Approval and safety are labels on a row, not a reason to drop it.\n  {}",
        dr_core::outcome::NOT_SORTED_HERE
    )?;
    let any_passed = lists
        .records()
        .unwrap_or_default()
        .iter()
        .any(|r| r.outcome.labels.safety.is_passed());
    if any_passed {
        writeln!(out, "  {}", dr_core::outcome::SAFETY_PASS_SCOPE)?;
    }
    for list in OutcomeList::ALL {
        let records = lists.in_list(list);
        writeln!(
            out,
            "\n  {} ({})",
            list.label().to_uppercase(),
            records.len()
        )?;
        for r in records {
            let o = &r.outcome;
            let l = &o.labels;
            let amount = match &o.amounts {
                Some(a) => match (
                    a.baseline_level,
                    a.resulting_level,
                    a.reference_level,
                    a.units,
                ) {
                    (Some(b), Some(res), Some(reference), Some(u)) => format!(
                        "{:.2}x, {b:.2} -> {res:.2} {u} against {reference:.2} for the disease gene (levels: {}){}",
                        a.fold_change,
                        a.levels_source.as_deref().unwrap_or("source not recorded"),
                        a.reach_sentence(l.levels_context)
                            .map(|s| format!("; {s}"))
                            .unwrap_or_default()
                    ),
                    _ => format!("{:.2}x, levels not known", a.fold_change),
                },
                None => "no amount".to_string(),
            };
            writeln!(
                out,
                "    {} -> {} | {} | {}{}",
                r.compound.name(),
                r.target.symbol(),
                amount,
                o.reason,
                o.gap
                    .map(|g| format!(" [gap: {}]", g.label()))
                    .unwrap_or_default()
            )?;
            if let Some(missing) = &o.missing {
                writeln!(out, "        missing: {missing}")?;
            }
            for caution in l.cautions() {
                writeln!(out, "        !! {caution}")?;
            }
            writeln!(
                out,
                "        labels: {} | via {}",
                l.all().join("; "),
                r.source_engine
            )?;
        }
    }
    writeln!(out)?;
    Ok(())
}

/// The sorted records as CSV: one row per record, every label in a column.
fn render_outcome_csv(
    records: &[dr_core::outcome::OutcomeRecord],
    out: &mut dyn Write,
) -> Result<()> {
    writeln!(
        out,
        "outcome_list,gap,compound,compound_accession,approved_drug,regulatory_status,target_symbol,target_accession,source_engine,fold_change,baseline_level,resulting_level,reference_level,units,levels_source,levels_context,reach,evidence_class,source_tier,source,measurand,condition,tissue,dose_basis,exposure,safety,cautions,reason,missing"
    )?;
    let num = |v: Option<f64>| v.map(|x| format!("{x:.4}")).unwrap_or_default();
    for r in records {
        let o = &r.outcome;
        let l = &o.labels;
        let a = o.amounts.as_ref();
        let fields = [
            o.list.label().to_string(),
            o.gap.map(|g| g.label().to_string()).unwrap_or_default(),
            r.compound.name().to_string(),
            r.compound
                .accession()
                .map(|x| x.to_string())
                .unwrap_or_default(),
            l.approved_drug.to_string(),
            l.regulatory_status.clone(),
            r.target.symbol().to_string(),
            r.target.accession().to_string(),
            r.source_engine.clone(),
            num(a.map(|a| a.fold_change)),
            num(a.and_then(|a| a.baseline_level)),
            num(a.and_then(|a| a.resulting_level)),
            num(a.and_then(|a| a.reference_level)),
            a.and_then(|a| a.units)
                .map(|u| u.to_string())
                .unwrap_or_default(),
            a.and_then(|a| a.levels_source.clone()).unwrap_or_default(),
            l.levels_context.map(|c| c.to_string()).unwrap_or_default(),
            num(a.and_then(|a| a.reach)),
            l.evidence_class.label().to_string(),
            l.evidence_tier
                .map(|t| dr_core::outcome::tier_label(t).to_string())
                .unwrap_or_default(),
            l.effect_source.clone().unwrap_or_default(),
            l.measurand
                .as_ref()
                .map(|m| m.to_string())
                .unwrap_or_default(),
            l.condition.clone().unwrap_or_default(),
            l.tissue.label().to_string(),
            l.dose_basis.label().to_string(),
            l.exposure.describe(),
            l.safety.label(),
            l.cautions().join(" | "),
            o.reason.clone(),
            o.missing.clone().unwrap_or_default(),
        ];
        let row: Vec<String> = fields.iter().map(|f| csv_escape(f)).collect();
        writeln!(out, "{}", row.join(","))?;
    }
    Ok(())
}

fn render_layer3(report: &Layer3Report, format: Format, out: &mut dyn Write) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(report)?)?,
        Format::Csv if report.outcomes.records().is_some() => {
            render_outcome_csv(report.outcomes.records().unwrap_or_default(), out)?;
        }
        Format::Csv => {
            writeln!(
                out,
                "status,compound,compound_accession,regulatory_status,target_symbol,target_accession,source_engine,fold_change,log2_fc,risk_tier,slot4_state,rests_on_inference,blocked_slots_or_path,rationale_or_counter_evidence"
            )?;
            for vc in &report.emitted_candidates {
                let c = &vc.candidate;
                let eff = c.compound_to_target();
                let ce_summary = vc
                    .counter_evidence
                    .items
                    .iter()
                    .map(|i| i.summary.as_str())
                    .collect::<Vec<_>>()
                    .join(" | ");
                writeln!(
                    out,
                    "EMITTED,{},{},{},{},{},{},{:.2},{:.3},{:?},{},{},{},{}",
                    csv_escape(c.compound().name()),
                    c.compound()
                        .accession()
                        .map(|a| a.to_string())
                        .unwrap_or_default(),
                    csv_escape(&c.compound().status().summary()),
                    c.target().symbol(),
                    c.target().accession(),
                    csv_escape(&vc.source_engine),
                    eff.fold_change(),
                    eff.log2_fold_change(),
                    c.safety().risk,
                    c.safety().direction_check_passed,
                    vc.rests_on_inference,
                    csv_escape(&vc.mechanism_path.summary_chain),
                    csv_escape(&ce_summary)
                )?;
            }
            for wc in &report.withheld_candidates {
                let slots: Vec<String> = wc
                    .slots
                    .blocked()
                    .iter()
                    .map(|(slot, state)| format!("{slot} [{}]", state.label()))
                    .collect();
                writeln!(
                    out,
                    "WITHHELD,{},{},{},{},{},{},,,{},{},,{},{}",
                    csv_escape(&wc.compound),
                    wc.compound_ref
                        .accession()
                        .map(|a| a.to_string())
                        .unwrap_or_default(),
                    csv_escape(&wc.compound_ref.status().summary()),
                    wc.target.symbol(),
                    wc.target.accession(),
                    csv_escape(&wc.source_engine),
                    csv_escape(&wc.build_error),
                    wc.slots.safety_direction.label(),
                    csv_escape(&slots.join("; ")),
                    csv_escape(&wc.rationale)
                )?;
            }
        }
        Format::Table => {
            writeln!(
                out,
                "=== Layer 3 Verification & Four-Slot Contract: {} ({}) ===",
                report.case.disease_name, report.case.case_id
            )?;
            writeln!(
                out,
                "Disease gene: {} | Phenotype hazard keywords: {:?}\n",
                report.disease_gene, report.hazard_keywords
            )?;

            render_outcome_lists(&report.outcomes, out)?;

            writeln!(
                out,
                "--- EMITTED FOUR-SLOT CANDIDATES ({}) ---",
                report.emitted_candidates.len()
            )?;
            if report.emitted_candidates.is_empty() {
                writeln!(
                    out,
                    "  (No candidates satisfied all 4 slots of the evidence contract)"
                )?;
            }
            for (idx, vc) in report.emitted_candidates.iter().enumerate() {
                let c = &vc.candidate;
                let eff = c.compound_to_target();
                writeln!(
                    out,
                    "#{:<2} {} -> {} [{}] | {:.2}x (log2FC={:+.2}) | Risk: {:?} | Inferred: {} | Via: {}",
                    idx + 1,
                    c.compound(),
                    c.target().symbol(),
                    c.target().accession(),
                    eff.fold_change(),
                    eff.log2_fold_change(),
                    c.safety().risk,
                    vc.rests_on_inference,
                    vc.source_engine
                )?;
                // `D-036`: an emitted candidate is an approved drug by
                // construction, so say which approval it rests on rather than
                // leaving the reader to assume one.
                writeln!(out, "     Identity: {}", c.compound().status().summary())?;
                writeln!(
                    out,
                    "    Slot 1 (TargetJustification): {} [{}]",
                    c.target_justification().statement,
                    c.target_justification().provenance.citation()
                )?;
                writeln!(
                    out,
                    "    Slot 2 (CompoundToTarget):    {:.2}x in {} [{}] (Isoform: {})",
                    eff.fold_change(),
                    eff.context(),
                    eff.provenance().citation(),
                    vc.isoform_resolution.summary()
                )?;
                writeln!(
                    out,
                    "    Slot 3 (TissueContext):       {} [{}]",
                    c.tissue_context().statement,
                    c.tissue_context().provenance.citation()
                )?;
                if let dr_core::transfer::TissueBasis::Transferred(t) = c.tissue_basis() {
                    writeln!(
                        out,
                        "      ! Slot 3 is a transfer, not a measurement in the case's tissue: {}",
                        t.describe()
                    )?;
                }
                writeln!(
                    out,
                    "    Slot 4 (SafetyDirection):     direction_check_passed={}, risk={:?}",
                    c.safety().direction_check_passed,
                    c.safety().risk
                )?;
                // `!` for the flags that block and `-` for the ones that are
                // only reported, through the one writer of that ordering
                // (`D-042`). This loop used to mark every flag `!`, so the
                // two `TargetCeiling` flags allopurinol emits with read as
                // reasons it nearly failed.
                render_safety_flags(&c.safety().flags, "      ", out)?;
                writeln!(
                    out,
                    "    DrugMechDB Path ({}):\n      {}",
                    vc.mechanism_path.path_id, vc.mechanism_path.summary_chain
                )?;
                for tag in &vc.source_tags {
                    writeln!(
                        out,
                        "    Source Tag: {:<28} -> {:?} ({})",
                        tag.slot_or_role, tag.source_type, tag.citation
                    )?;
                }
                for ce in &vc.counter_evidence.items {
                    writeln!(
                        out,
                        "    Counter-Evidence [{:?} | {:?}]: {}",
                        ce.severity, ce.source_type, ce.summary
                    )?;
                    if let Some(cw) = &ce.contrasts_with {
                        writeln!(out, "      contrasts_with: {cw}")?;
                    }
                }
                writeln!(out)?;
            }

            writeln!(
                out,
                "--- WITHHELD / REJECTED CANDIDATES ({}) ---",
                report.withheld_candidates.len()
            )?;
            for wc in &report.withheld_candidates {
                writeln!(
                    out,
                    "  x {:<24} -> {:<8} | {:<30} | slot4={} | {}",
                    wc.compound,
                    wc.target.symbol(),
                    wc.source_engine,
                    wc.slots.safety_direction.label(),
                    wc.build_error
                )?;
                writeln!(out, "      slots: {}", wc.slots)?;
                writeln!(out, "      why: {}", wc.rationale)?;
                // What Slot 4's state was built from (`D-076`). A passing
                // Slot 4 can sit on a label that warns about the phenotype,
                // if the label's own indication accounts for the match
                // (`D-039`), and nothing used to say so. The words are the
                // record's own, like every other state printed here.
                writeln!(out, "      safety: {}", wc.safety_summary())?;
                render_safety_flags(wc.safety.flags(), "      ", out)?;
                // Only when it blocks, so an approved drug withheld on
                // evidence grounds does not get a line implying otherwise.
                if let Some(reason) = wc.compound_ref.status().rejection_reason() {
                    writeln!(out, "      not a drug we may emit: {reason}")?;
                }
                for ce in &wc.counter_evidence.items {
                    writeln!(
                        out,
                        "      counter-evidence [{:?} | {:?}]: {}",
                        ce.severity, ce.source_type, ce.summary
                    )?;
                    if let Some(cw) = &ce.contrasts_with {
                        writeln!(out, "      contrasts_with: {cw}")?;
                    }
                }
            }

            if !report.proposed_screens.is_empty() {
                writeln!(
                    out,
                    "\n--- PROPOSED WET-LAB SCREENS ({}) ---",
                    report.proposed_screens.len()
                )?;
                for ps in &report.proposed_screens {
                    render_proposed_screen(ps, out)?;
                }
            }
            render_literature(&report.literature, out)?;
        }
    }
    Ok(())
}

/// One result on the disease-model route, as a line a reader can trace.
fn render_model_result(
    r: &dr_core::disease_model::ModelResult,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    writeln!(
        out,
        "      - {} on {} in {}{}{}",
        r.effect.label(),
        r.readout,
        r.system,
        if r.value.is_empty() {
            String::new()
        } else {
            format!(" ({})", r.value)
        },
        if r.in_a_disease_model {
            ""
        } else {
            " [not a model of the disease]"
        },
    )?;
    writeln!(
        out,
        "        {}, {}; {}; read by {}",
        r.paper, r.piece, r.checked, r.reader
    )
}

/// What the run's literature survey found: the disease-model route's
/// candidates and leads, apart from the paralog route's (`D-084`).
fn render_literature(
    literature: &dr_core::disease_model::LiteratureEvidence,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    use dr_core::disease_model::{
        LiteratureEvidence, WHAT_A_RESULT_IS, WHAT_THE_SAFETY_CHECK_COVERS,
    };
    let r = match literature {
        // A run that made no survey says nothing here, as before surveys.
        LiteratureEvidence::NotRun => return Ok(()),
        LiteratureEvidence::Failed { why } => {
            return writeln!(
                out,
                "\n--- THE LITERATURE ---\n  The gene's own papers were NOT LISTED OR READ, which says nothing about the literature: {why}"
            );
        }
        LiteratureEvidence::Ran(r) => r,
    };
    writeln!(out, "\n--- THE LITERATURE (D-092) ---")?;
    for index in &r.indexes {
        writeln!(out, "  index  {index}")?;
    }
    writeln!(
        out,
        "  {} listed, {} fetched, {} read by a model. Searched {}. Survey {:?}.",
        r.papers_listed, r.papers_fetched, r.papers_read, r.searched_on, r.survey
    )?;
    // Europe PMC's own total, under its own name: the other five indexes
    // return no total, so this is not a figure the listing is a cut of.
    if r.papers_matching > 0 {
        writeln!(
            out,
            "  Europe PMC reports {} matching record(s); the other indexes report no total.",
            r.papers_matching
        )?;
    }
    if r.pair_papers > 0 {
        writeln!(
            out,
            "  {} more paper(s) are listed because a search for a compound and a target \
             returned them.",
            r.pair_papers
        )?;
    }
    writeln!(
        out,
        "\n  AMOUNTS READ ({}): a compound changing one of the run's genes by a stated amount.",
        r.amounts.len()
    )?;
    if !r.amounts.is_empty() {
        writeln!(out, "  {}", dr_core::disease_model::WHAT_AN_AMOUNT_IS)?;
    }
    for a in &r.amounts {
        writeln!(out, "  * {}", a.describe())?;
    }
    writeln!(
        out,
        "\n  DISEASE-MODEL ROUTE (D-084): drugs the papers report improving a model of the \
         disease."
    )?;
    writeln!(out, "  replication rule  {}", r.replication.describe())?;
    writeln!(out, "  {WHAT_A_RESULT_IS}")?;
    if r.papers_read == 0 {
        writeln!(
            out,
            "  No paper has been read by a model, so no result is listed. That is about what \
             was read, not about the papers."
        )?;
    }
    if let Some(note) = r.unread_note() {
        writeln!(out, "  {note}")?;
    }
    writeln!(
        out,
        "\n  EMITTED ON THIS ROUTE ({}). Not counted with the paralog route's candidates.",
        r.emitted.len()
    )?;
    for c in &r.emitted {
        writeln!(
            out,
            "  * {} [{}]: improvement reported by {} paper(s), in {}",
            c.compound().name(),
            c.compound().status().summary(),
            c.papers().len(),
            c.tissue().label()
        )?;
        for res in c.supporting().iter().chain(c.other()) {
            render_model_result(res, out)?;
        }
        render_safety_flags(&c.safety().flags, "      ", out)?;
    }
    let drugs: Vec<_> = r.drug_leads().collect();
    writeln!(
        out,
        "\n  LEADS THAT ARE APPROVED DRUGS ({}). Not emitted; each says what is short.",
        drugs.len()
    )?;
    for l in &drugs {
        writeln!(
            out,
            "  - {} [{}]: improvement reported by {} paper(s)",
            l.compound.name(),
            l.compound.status().summary(),
            l.papers().len()
        )?;
        for (slot, state) in l.blocked() {
            writeln!(out, "      {slot}: {}", state.describe())?;
        }
        for res in l.supporting.iter().chain(&l.other) {
            render_model_result(res, out)?;
        }
        render_safety_flags(l.safety.flags(), "      ", out)?;
    }
    let others = r.leads.len() - drugs.len();
    if others > 0 {
        let names: Vec<&str> = r
            .leads
            .iter()
            .filter(|l| l.not_an_approved_drug)
            .map(|l| l.compound.name())
            .collect();
        writeln!(
            out,
            "\n  NAMED AND NOT AN APPROVED DRUG ({others}), so never emitted: {}",
            names.join(", ")
        )?;
    }
    if r.not_compounds > 0 {
        writeln!(
            out,
            "  {} intervention(s) named are not compounds and are not listed.",
            r.not_compounds
        )?;
    }
    for m in &r.also_named {
        writeln!(
            out,
            "  {} is also considered on the paralog route; named in {}",
            m.compound,
            m.papers.join(", ")
        )?;
    }
    if r.emitted.iter().any(|c| c.safety().direction_check_passed)
        || drugs.iter().any(|l| {
            l.state(dr_core::disease_model::ModelSlot::SafetyDirection)
                .is_some_and(|s| s.is_filled())
        })
    {
        writeln!(out, "  {WHAT_THE_SAFETY_CHECK_COVERS}")?;
    }
    Ok(())
}

/// `slot1 0/0, slot2 16/0, ...` as `unfilled/failed` per slot.
///
/// Both numbers are printed for every slot, always. A single "missing" column
/// is what `D-035` was: Slot 4 blocked 36 of 59 candidates on BM-M011 by
/// failing, and failing is not missing, so the column read zero.
fn tally_line(t: &SlotTally) -> String {
    let parts: Vec<String> = t
        .all()
        .iter()
        .enumerate()
        .map(|(i, (_, c))| format!("slot{} {}/{}", i + 1, c.unfilled, c.failed))
        .collect();
    // `D-062`: a contradiction is a Slot 2 failure, named so it cannot be
    // mistaken for an effect size that measures the wrong thing.
    format!(
        "{} (unfilled/failed); {} slot2 failure(s) contradicted by the literature; \
         {} slot3 failure(s) a tumour-line transfer the threshold did not admit",
        parts.join(", "),
        t.contradicted,
        t.transfer_not_admitted
    )
}

/// One line saying what an abstention actually means, so a reader does not
/// have to infer it from an empty candidate list (`D-031`).
fn describe_abstention(stage: &AbstentionStage) -> String {
    match stage {
        AbstentionStage::NoTarget => {
            "Layer 1 ranked no target: the variant gate blocked it, or no paralog survived scoring"
                .to_string()
        }
        AbstentionStage::NoCompound { targets_examined } => format!(
            "{targets_examined} target(s) believed in, but no engine proposed a single compound"
        ),
        AbstentionStage::AllWithheld {
            considered,
            eligible,
            drugs,
            slots,
            eligible_slots,
            hazard_keywords_missing,
        } => {
            // Records and drugs, both named, because one compound reaches a
            // target through more than one engine and every figure here used
            // to be a record count a reader would read as a drug count
            // (`D-078`, `D-019`). A report written before those counts says
            // so rather than printing a zero nobody measured (`D-023`).
            let (considered_drugs, eligible_drugs) = match drugs {
                DrugCounts::Counted {
                    considered,
                    eligible,
                } => (
                    format!("{considered} distinct drug(s)"),
                    format!("{eligible} distinct drug(s)"),
                ),
                DrugCounts::NotCarried => {
                    let s = "a drug count this report does not carry".to_string();
                    (s.clone(), s)
                }
            };
            let mut s = format!(
                "{considered} candidate record(s) over {considered_drugs}, all rejected. {} \
                 record(s) are not approved drugs and were never eligible (invariant 7), \
                 leaving {eligible} record(s) over {eligible_drugs} eligible.\n      \
                 slots over the {eligible} ELIGIBLE record(s): {}\n      \
                 slots over all {considered} considered record(s): {}",
                stage.not_approved(),
                tally_line(eligible_slots),
                tally_line(slots),
            );
            if *hazard_keywords_missing {
                s.push_str(
                    ". NOTE: no hazard keyword could be derived for this disease, so slot 4 \
                     could not be evaluated for ANY compound — this abstention reflects our \
                     keyword table, not the evidence (OQ-6)",
                );
            }
            s
        }
    }
}

/// The run this command line describes, as the data the console also builds
/// (`D-080`). `workspace` is empty, so every path stays relative to the
/// current directory exactly as it always has.
fn input_spec(cli: &Cli) -> Result<dr_run::InputSpec> {
    let mut spec = dr_run::InputSpec::new(
        PathBuf::new(),
        cli.cache.clone(),
        if cli.no_curated {
            dr_run::EvidenceArm::BlindTest
        } else {
            dr_run::EvidenceArm::AllHeld
        },
    );
    use dr_run::library::Role;
    let gene_info = cli.l1000_gene_info.clone();
    // EMA's report is downloaded only for the commands that ask it.
    spec.fetch_ema =
        !cli.no_ema && matches!(cli.command, Command::Layer3 { .. } | Command::Bench { .. });
    for (role, path) in [
        (Role::ParalogScreen, cli.redundancy.clone()),
        (Role::NonUsApprovals, cli.ema.clone()),
        (Role::Weights, cli.weights.clone()),
        (Role::CellLineRegister, cli.l1000_cell_info.clone()),
        (Role::L1000GeneIndex, gene_info),
    ] {
        if let Some(path) = path {
            spec.set(role, path);
        }
    }
    for path in &cli.screens {
        spec.set(Role::CompoundMeasurements, path.clone());
    }
    if !cli.source.is_empty() {
        let library = open_library(cli.library.as_deref())?;
        for id in &cli.source {
            let entry = library
                .get(id)
                .with_context(|| format!("the data library has no entry {id}"))?;
            let source = entry.source_ref().with_context(|| {
                format!("{} ({id}) is held and not used by any run", entry.name)
            })?;
            if entry.on_trial {
                eprintln!("note: {} ({id}) is on trial", entry.name);
            }
            spec.put(source);
        }
    }
    if cli.no_transfer_threshold {
        spec.transfer_threshold = None;
    } else if let Some(t) = cli.transfer_threshold {
        spec.transfer_threshold = Some(t.get());
    }
    spec.built_in_paralog_screen = !cli.no_redundancy;
    spec.extract = cli.extract;
    spec.reader = cli.extract.then(|| cli.reader.clone());
    spec.reader_trust = cli.reader_trust.clone();
    spec.extract_max_statements = Some(cli.literature_max_pieces);
    let surveys = matches!(
        cli.command,
        Command::Layer3 {
            what: Layer3Cmd::Run { .. }
        }
    );
    if !cli.with_survey && cli.literature_min_papers.is_some() {
        eprintln!("note: the --literature-* options take effect only where the literature is read");
    }
    if cli.with_survey && surveys {
        // The gene's own papers are read whole, through a signed-in tool.
        let tool = |p| signed_in_tool(cli.reader_tool.as_ref(), cli.no_installed_tools, p);
        let installed = |p| tool(p).is_some();
        match signed_in_reader(&cli.reader, installed) {
            Ok(reader) => {
                let mut survey = dr_run::SurveySpec::new(&cli.literature_dir);
                survey.fetch_top = cli.literature_fetch;
                survey.reader_tool = tool(reader.provider);
                survey.reader = Some(reader);
                survey.min_papers = cli.literature_min_papers;
                if !cli.literature_indexes.is_empty() {
                    survey.indexes = cli.literature_indexes.clone();
                }
                spec.survey = Some(survey);
            }
            Err(why) => {
                eprintln!("literature: the gene's own papers are not listed or read -- {why}")
            }
        }
    }
    Ok(spec)
}

/// Begin recording to the evidence store, and say so on stderr either way
/// (`D-023`).
async fn begin_recording(
    store: Option<&Path>,
    spec: &dr_run::InputSpec,
    weights: &dr_rank::WeightVector,
) -> Result<dr_run::Recording> {
    let recording = dr_run::Recording::begin(store, spec, command_line(), weights).await?;
    match (&recording, recording.run_id(), recording.store_path()) {
        (dr_run::Recording::On { .. }, Some(run), Some(path)) => eprintln!(
            "evidence store: recording run {} to {}",
            run.0,
            path.display()
        ),
        _ => eprintln!("evidence store: not recording (--store)"),
    }
    Ok(recording)
}

/// The command line as given, each argument quoted when it holds whitespace.
fn command_line() -> String {
    std::env::args()
        .map(|a| {
            if a.chars().any(char::is_whitespace) {
                format!("{a:?}")
            } else {
                a
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

async fn render_store_query(
    store: &dr_store::EvidenceStore,
    what: StoreCmd,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    match what {
        StoreCmd::Runs => {
            let runs = store.runs().await?;
            match format {
                Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(&runs)?)?,
                Format::Csv => {
                    writeln!(
                        out,
                        "run_id,started_at,finished_at,cache_date,arm,cases,failed_cases,emitted,withheld,dr_version,weights,command"
                    )?;
                    for r in &runs {
                        writeln!(
                            out,
                            "{},{},{},{},{},{},{},{},{},{},{},{}",
                            r.run_id,
                            csv_escape(&r.started_at),
                            csv_escape(r.finished_at.as_deref().unwrap_or("")),
                            csv_escape(&r.cache_date),
                            csv_escape(&r.arm),
                            r.cases,
                            r.failed_cases,
                            r.emitted,
                            r.withheld,
                            csv_escape(&r.dr_version),
                            csv_escape(&weights_label(&r.weights)),
                            csv_escape(&r.command)
                        )?;
                    }
                }
                Format::Table => {
                    if runs.is_empty() {
                        writeln!(out, "no runs recorded in {}", store.path().display())?;
                    }
                    for r in &runs {
                        writeln!(
                            out,
                            "run {}  {}  cache {}  {} arm  {} case(s){}  {} emitted, {} withheld{}",
                            r.run_id,
                            r.started_at,
                            r.cache_date,
                            r.arm,
                            r.cases,
                            if r.failed_cases > 0 {
                                format!(" ({} failed)", r.failed_cases)
                            } else {
                                String::new()
                            },
                            r.emitted,
                            r.withheld,
                            if r.finished_at.is_none() {
                                "  [did not finish]"
                            } else {
                                ""
                            }
                        )?;
                        writeln!(out, "    weights: {}", weights_label(&r.weights))?;
                        writeln!(out, "    {}", r.command)?;
                    }
                }
            }
        }
        StoreCmd::Disclosure => {
            let rows = store.disclosure().await?;
            match format {
                Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(&rows)?)?,
                Format::Csv => {
                    writeln!(
                        out,
                        "case_report_id,run_id,case_id,entry_id,case_recorded,personal_fields,diagnosis_fields,hpo_terms,prior_treatments,current_medications"
                    )?;
                    for r in &rows {
                        writeln!(
                            out,
                            "{},{},{},{},{},{},{},{},{},{}",
                            r.case_report_id,
                            r.run_id,
                            csv_escape(&r.case_id),
                            csv_escape(r.entry_id.as_deref().unwrap_or("")),
                            r.case_recorded,
                            csv_escape(&r.personal_fields.join(" ")),
                            csv_escape(&r.diagnosis_fields.join(" ")),
                            r.hpo_terms,
                            r.prior_treatments,
                            r.current_medications
                        )?;
                    }
                }
                Format::Table => {
                    writeln!(
                        out,
                        "DISCLOSURE  {}  ({} case report(s))",
                        store.path().display(),
                        rows.len()
                    )?;
                    writeln!(
                        out,
                        "  Field names and counts only. This says what the file holds; \
                         it does not decide who may read it (`OQ-32`)."
                    )?;
                    let carrying = rows.iter().filter(|r| r.holds_personal_detail()).count();
                    for r in &rows {
                        if !r.case_recorded {
                            writeln!(
                                out,
                                "  case report {} ({}): no readable report stored -- \
                                 unexamined, not empty",
                                r.case_report_id, r.case_id
                            )?;
                            continue;
                        }
                        writeln!(
                            out,
                            "  case report {:<4} run {:<3} {:<22} {} HPO, {} prior treatment(s), \
                             {} medication(s){}{}",
                            r.case_report_id,
                            r.run_id,
                            r.case_id,
                            r.hpo_terms,
                            r.prior_treatments,
                            r.current_medications,
                            if r.personal_fields.is_empty() {
                                ""
                            } else {
                                "  fields: "
                            },
                            r.personal_fields.join(", ")
                        )?;
                        if !r.diagnosis_fields.is_empty() {
                            writeln!(
                                out,
                                "      diagnosis (present on every readable report): {}",
                                r.diagnosis_fields.join(", ")
                            )?;
                        }
                    }
                    let diagnosed = rows.iter().filter(|r| r.identifies_a_diagnosis()).count();
                    writeln!(
                        out,
                        "  {} of {} case report(s) hold personal detail beyond the diagnosis.",
                        carrying,
                        rows.len()
                    )?;
                    writeln!(
                        out,
                        "  {} of {} name a gene and a disease, which for a single rare-disease \
                         case is identifying on its own.",
                        diagnosed,
                        rows.len()
                    )?;
                }
            }
        }
        StoreCmd::Pmid { pmid } => {
            let n = dr_store::parse_pmid(&pmid)?;
            let hits = store.by_pmid(n).await?;
            match format {
                Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(&hits)?)?,
                Format::Csv => {
                    writeln!(out, "{},role,tier,citation", CANDIDATE_CSV_HEADER)?;
                    for h in &hits {
                        writeln!(
                            out,
                            "{},{},{},{}",
                            candidate_csv(&h.candidate),
                            csv_escape(&h.role),
                            csv_escape(&h.tier),
                            csv_escape(&h.citation)
                        )?;
                    }
                }
                Format::Table => {
                    writeln!(out, "PMID:{n}: {} citation(s) recorded", hits.len())?;
                    for h in &hits {
                        writeln!(out, "  {}", candidate_line(&h.candidate))?;
                        writeln!(out, "      as {} ({}): {}", h.role, h.tier, h.citation)?;
                    }
                    if !hits.iter().any(|h| h.candidate.outcome == "emitted") {
                        writeln!(
                            out,
                            "  note: a withheld candidate records its counter-evidence only, \
                             so this does not say no withheld candidate used the paper"
                        )?;
                    }
                }
            }
        }
        StoreCmd::Gene { gene } => {
            let ans = store.by_gene(&gene).await?;
            match format {
                Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(&ans)?)?,
                Format::Csv => {
                    writeln!(out, "{CANDIDATE_CSV_HEADER}")?;
                    for c in &ans.candidates {
                        writeln!(out, "{}", candidate_csv(c))?;
                    }
                }
                Format::Table => {
                    if ans.matches.is_empty() {
                        writeln!(
                            out,
                            "{gene:?} matches no recorded gene: no recorded report names it"
                        )?;
                    }
                    for m in &ans.matches {
                        writeln!(
                            out,
                            "{gene:?} -> {} via {}{}",
                            m.accession,
                            m.matched_name,
                            if m.is_current_symbol {
                                ""
                            } else {
                                " (a retired symbol)"
                            }
                        )?;
                    }
                    for c in &ans.candidates {
                        writeln!(out, "  {}", candidate_line(c))?;
                    }
                }
            }
        }
        StoreCmd::Compound { compound } => {
            let rows = store.by_compound(&compound).await?;
            match format {
                Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(&rows)?)?,
                Format::Csv => {
                    writeln!(out, "{CANDIDATE_CSV_HEADER}")?;
                    for c in &rows {
                        writeln!(out, "{}", candidate_csv(c))?;
                    }
                }
                Format::Table => {
                    writeln!(out, "{compound:?}: {} recorded candidate(s)", rows.len())?;
                    for c in &rows {
                        writeln!(out, "  {}", candidate_line(c))?;
                    }
                }
            }
        }
        StoreCmd::Report { case_report_id } => match store.report_json(case_report_id).await? {
            Some(json) => writeln!(out, "{json}")?,
            None => anyhow::bail!(
                "case report {case_report_id} has no stored report (no such id, or the case failed)"
            ),
        },
    }
    Ok(())
}

const CANDIDATE_CSV_HEADER: &str = "run_id,run_started_at,cache_date,case_id,entry_id,disease_gene,outcome,compound,compound_accession,regulatory_status,target,target_accession,source_engine,slot1,slot2,slot3,slot4,build_error";

fn candidate_csv(c: &dr_store::CandidateRow) -> String {
    [
        c.run_id.to_string(),
        csv_escape(&c.run_started_at),
        csv_escape(&c.cache_date),
        csv_escape(&c.case_id),
        csv_escape(c.entry_id.as_deref().unwrap_or("")),
        csv_escape(c.disease_gene_symbol.as_deref().unwrap_or("")),
        csv_escape(&c.outcome),
        csv_escape(&c.compound_name),
        csv_escape(c.compound_accession.as_deref().unwrap_or("")),
        csv_escape(&c.regulatory_status),
        csv_escape(&c.target_symbol),
        csv_escape(&c.target_accession),
        csv_escape(&c.source_engine),
        csv_escape(&c.slot1),
        csv_escape(&c.slot2),
        csv_escape(&c.slot3),
        csv_escape(&c.slot4),
        csv_escape(c.build_error.as_deref().unwrap_or("")),
    ]
    .join(",")
}

fn candidate_line(c: &dr_store::CandidateRow) -> String {
    format!(
        "run {} ({}) {}{}: {} {} -> {} [{}] via {}",
        c.run_id,
        c.cache_date,
        c.case_id,
        c.entry_id
            .as_deref()
            .map(|e| format!(" / {e}"))
            .unwrap_or_default(),
        c.outcome,
        c.compound_name,
        c.target_symbol,
        c.regulatory_status,
        c.source_engine
    )
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

async fn fetch(fetcher: &Fetcher, url: &str) -> Result<String> {
    let key = CacheKey::new(DbSource::PubTator, url, Utc::now().date_naive());
    let resp = fetcher
        .get(&key)
        .await
        .with_context(|| format!("fetching {url}"))?;
    if resp.from_cache {
        eprintln!(
            "(served from cache: {})",
            fetcher.cache().path_for(&key).display()
        );
    }
    Ok(resp.body)
}

#[cfg(test)]
mod tests;

/// Load the Layer 1 reports a rank measurement is read against.
///
/// Failing loudly on a bad path, as everywhere else: a skipped report turns an
/// entry's field size from measured into unknown, which silently changes the
/// population the support figure is over.
fn load_layer1_reports(paths: &[PathBuf]) -> Result<Vec<dr_layer1::Layer1Report>> {
    paths
        .iter()
        .map(|p| {
            let text = std::fs::read_to_string(p)
                .with_context(|| format!("reading Layer 1 report {}", p.display()))?;
            serde_json::from_str(&text)
                .with_context(|| format!("parsing Layer 1 report {}", p.display()))
        })
        .collect()
}

/// `dr rank ...`.
fn render_rank(
    what: RankCmd,
    weights: &dr_rank::WeightVector,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    match what {
        RankCmd::Weights => {
            if format == Format::Json {
                writeln!(out, "{}", serde_json::to_string_pretty(weights)?)?;
                return Ok(());
            }
            writeln!(out, "WEIGHT VECTOR  {}", weights.label())?;
            writeln!(
                out,
                "Every composite figure this build prints is a share of these seven numbers."
            )?;
            writeln!(out)?;
            for (name, w) in dr_rank::DIMENSION_NAMES
                .iter()
                .zip(weights.weights().iter())
            {
                writeln!(out, "  {w:>6.3}  {name}")?;
            }
            writeln!(
                out,
                "  {:>6.3}  total",
                weights.weights().iter().sum::<f64>()
            )?;
        }

        RankCmd::Support {
            labeled_set,
            layer1,
            verbose,
        } => {
            let support = measure_rank_support(&labeled_set, &layer1)?;
            if format == Format::Json {
                writeln!(out, "{}", serde_json::to_string_pretty(&support)?)?;
                return Ok(());
            }
            render_rank_support(&support, verbose, out)?;
        }

        RankCmd::Fit {
            labeled_set,
            layer1,
            seed,
            out: out_path,
        } => {
            let support = measure_rank_support(&labeled_set, &layer1)?;
            render_rank_support(&support, false, out)?;
            writeln!(out)?;

            let splits = match dr_rank::split(support.rankings().to_vec(), seed) {
                Ok(s) => s,
                Err(refusal) => {
                    writeln!(out, "FIT REFUSED  [{}]", refusal.kind())?;
                    writeln!(out, "  {refusal}")?;
                    return Ok(());
                }
            };
            let fit = match dr_rank::fit(&splits, Utc::now().date_naive()) {
                Ok(f) => f,
                Err(refusal) => {
                    writeln!(out, "FIT REFUSED  [{}]", refusal.kind())?;
                    writeln!(out, "  {refusal}")?;
                    return Ok(());
                }
            };
            writeln!(out, "FIT  {}", fit.vector.label())?;
            writeln!(
                out,
                "  pairwise rank loss  train {:.4} (designed {:.4})  held out {:.4} (designed {:.4})",
                fit.train_loss,
                fit.designed_train_loss,
                fit.held_out_loss,
                fit.designed_held_out_loss
            )?;
            writeln!(
                out,
                "  coverage fitting    {:+.4}  -- positive means the fit leaned on dimensions the \
                 answers were likelier to have measured",
                fit.coverage_fitting
            )?;
            for ((name, w), d) in dr_rank::DIMENSION_NAMES
                .iter()
                .zip(fit.vector.weights().iter())
                .zip(dr_rank::WeightVector::designed().weights().iter())
            {
                writeln!(out, "  {w:>6.3}  ({:+.3})  {name}", w - d)?;
            }
            if let Some(path) = out_path {
                std::fs::write(&path, serde_json::to_string_pretty(&fit.vector)?)
                    .with_context(|| format!("writing weight vector {}", path.display()))?;
                writeln!(out, "  written to {}", path.display())?;
            }
        }
    }
    Ok(())
}

fn measure_rank_support(
    labeled_set: &Path,
    layer1: &[PathBuf],
) -> Result<dr_bench::rank_support::RankSupport> {
    let set = LabeledSet::from_yaml_file(labeled_set)
        .with_context(|| format!("loading labeled set {}", labeled_set.display()))?;
    let reports = load_layer1_reports(layer1)?;
    // Not this process's `--no-curated`, and not `Blinded`. A Layer 1 report
    // cannot say which arm produced it, because the flag never reaches Layer 1
    // (`D-072`): no file under `crates/layer1/src` mentions `CuratedEvidence`,
    // and the seven dimensions score the same either way. Asserting an arm
    // here would be stating a property nothing measured.
    let arm = dr_rank::Arm::NotRecorded;
    Ok(dr_bench::rank_support::measure(
        &set,
        &labeled_set.display().to_string(),
        arm,
        &reports,
    ))
}

fn render_rank_support(
    s: &dr_bench::rank_support::RankSupport,
    verbose: bool,
    out: &mut dyn Write,
) -> Result<()> {
    writeln!(out, "RANK SUPPORT  {}", s.labeled_set)?;
    writeln!(
        out,
        "  Layer 1 reports: {} supplied, {} matched an entry",
        s.reports_supplied, s.reports_matched
    )?;
    writeln!(out, "  entries                  {:>4}", s.support.entries)?;
    writeln!(
        out,
        "    no paralog answer      {:>4}   (a drug label does not name a target)",
        s.support.no_answer
    )?;
    writeln!(
        out,
        "    answer, no ranking run {:>4}   (field size unknown, not zero)",
        s.support.field_not_measured
    )?;
    writeln!(
        out,
        "    answer not retrieved   {:>4}   (Layer 1 never offered it)",
        s.support.answer_not_retrieved
    )?;
    writeln!(
        out,
        "    field of one           {:>4}   (every weight vector ranks it first)",
        s.support.degenerate
    )?;
    writeln!(
        out,
        "    INFORMATIVE            {:>4}   ({} pairwise constraints)",
        s.support.informative, s.support.pairwise_constraints
    )?;
    if !s.answers_sharing_a_source.is_empty() {
        writeln!(
            out,
            "  circular: {} of {} checked answer(s) are cited to a source that also scores one \
             of the ranked dimensions",
            s.answers_sharing_a_source.len(),
            s.answers_sharing_a_source.len() + s.answers_with_an_independent_source.len()
        )?;
        for c in &s.answers_sharing_a_source {
            writeln!(
                out,
                "    {:<10} {} also scores {}",
                c.entry_id,
                c.answer_source,
                c.dimensions.join(", ")
            )?;
        }
    }
    for id in &s.answers_with_an_independent_source {
        writeln!(
            out,
            "  independent: {id}'s answer citation scores none of the ranked dimensions"
        )?;
    }
    if !s.reports_unmatched.is_empty() {
        writeln!(
            out,
            "  unmatched: {} supplied report(s) no entry asked for: {}",
            s.reports_unmatched.len(),
            s.reports_unmatched.join(", ")
        )?;
    }
    if s.support.shares_a_causal_gene > 0 {
        writeln!(
            out,
            "  {} entry(s) repeat a disease gene an earlier entry already claimed, so their \
             ranking would be the same Layer 1 run counted again",
            s.support.shares_a_causal_gene
        )?;
    }
    let suf = s.sufficiency;
    writeln!(
        out,
        "  VERDICT  {} informative of {} needed for {} free parameters ({} to fit, {} held out){}",
        suf.have,
        suf.required,
        suf.free_parameters,
        suf.free_parameters,
        suf.free_parameters,
        if suf.is_sufficient() {
            String::new()
        } else {
            format!(" -- short by {}", suf.shortfall())
        }
    )?;
    if verbose {
        writeln!(out)?;
        for l in &s.labels {
            writeln!(out, "  {:<10} {}", l.entry_id(), rank_label_summary(l))?;
        }
    }
    Ok(())
}

fn rank_label_summary(l: &dr_rank::RankingLabel) -> String {
    use dr_rank::RankingLabel as R;
    match l {
        R::NoAnswer { .. } => "no paralog answer".into(),
        R::FieldNotMeasured { answer, .. } => format!("{answer}: no ranking run"),
        R::AnswerNotRetrieved {
            answer, candidates, ..
        } => format!("{answer}: not among {candidates} candidates"),
        R::Degenerate { answer, .. } => format!("{answer}: field of one"),
        R::Informative {
            answer, candidates, ..
        } => format!("{answer}: informative, {candidates} candidates"),
        R::SharesACausalGene {
            answer,
            gene,
            first_entry_id,
            ..
        } => format!("{answer}: {gene} already claimed by {first_entry_id}"),
    }
}

/// One line for a weight vector stored as JSON.
///
/// Reports the stored text rather than silently substituting the designed
/// vector when it will not parse: a run recorded under weights this build
/// cannot read is a run whose figures this build cannot reproduce, and saying
/// so is the answer (`D-023`).
fn weights_label(stored: &str) -> String {
    match serde_json::from_str::<dr_rank::WeightVector>(stored) {
        Ok(v) => v.label(),
        Err(e) => format!("unreadable by this build ({e}): {stored}"),
    }
}

fn open_library(path: Option<&Path>) -> Result<dr_run::registry::DataLibrary> {
    let file = match path {
        Some(p) => p.to_path_buf(),
        None => dr_run::registry::DataLibrary::default_path()
            .context("no home directory to keep a data library in; pass --library <PATH>")?,
    };
    dr_run::registry::DataLibrary::open(file)
}

fn read_mapping(path: &Path) -> Result<dr_run::table::Mapping> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading mapping {}", path.display()))?;
    dr_run::table::Mapping::from_yaml(&text)
        .with_context(|| format!("parsing mapping {}", path.display()))
}

/// `dr data ...`. Runs before any run input is loaded: it reads the library
/// and the named file and nothing else.
/// `dr data propose`: what a model would be shown, or its checked proposal
/// as a draft mapping.
async fn propose_mapping(
    file: &Path,
    sheet: Option<&str>,
    sharing: dr_run::review::Sharing,
    send: bool,
    reader: &dr_sources::reader::ReaderModel,
    tool: Option<PathBuf>,
    out: &mut dyn Write,
) -> Result<()> {
    use dr_run::{review, table};
    let t = table::read_table(file, sheet)?;
    let profile = table::profile(&t);
    if let Some(why) = review::refusal(&t, sharing) {
        anyhow::bail!("{}: {why}", file.display());
    }
    if !send {
        writeln!(out, "{}", review::message(&t, &profile, sharing))?;
        writeln!(
            out,
            "# Nothing was sent. The text above is all a model would be shown; repeat with --send to send it."
        )?;
        return Ok(());
    }
    let p = review::propose_with(reader, &t, &profile, sharing, tool)
        .await
        .map_err(|e| anyhow::anyhow!("asking {reader}: {e}"))?;
    let column = |i: Option<usize>| i.map(|i| t.columns[i].clone()).unwrap_or_default();
    let draft = table::Mapping {
        sheet: match &t.kind {
            table::TableKind::Workbook { sheet, .. } => Some(sheet.clone()),
            table::TableKind::Delimited { .. } => None,
        },
        compound: column(p.compound),
        gene: column(p.gene),
        gene_naming: p.gene_naming.unwrap_or(table::GeneNaming::Symbol),
        effect: column(p.effect),
        effect_unit: p.effect_unit.unwrap_or(table::EffectUnit::Log2FoldChange),
        padj: p.padj.map(|i| t.columns[i].clone()),
        measurand: p
            .measurand
            .as_ref()
            .map_or(dr_core::evidence::Measurand::Unspecified, |m| {
                m.value.clone()
            }),
        cell_model: p
            .cell_model
            .as_ref()
            .map(|c| c.value.clone())
            .unwrap_or_default(),
        tissues: p
            .tissues
            .as_ref()
            .map(|c| c.value.clone())
            .unwrap_or_default(),
        dose: p.dose.as_ref().map(|c| c.value.clone()),
        timepoint: p.timepoint.as_ref().map(|c| c.value.clone()),
        citation: String::new(),
        as_of: chrono::Utc::now(),
        proposed_by: table::Proposer::Model {
            reader: p.reader.clone(),
        },
    };
    let mut notes = vec![format!(
        "A draft from {}, shown {}. It is not usable until you complete and check it.",
        p.reader,
        match p.sharing {
            review::Sharing::SampleRows => "the table's profile and its first rows",
            review::Sharing::NamesOnly => "column names and types only",
        }
    )];
    notes.push(format!("The model's reason: {}", p.reason));
    if !p.fits {
        writeln!(
            out,
            "# {} says this table is NOT compound measurements, so no mapping is drafted.",
            p.reader
        )?;
        writeln!(out, "# The model's reason: {}", p.reason)?;
        return Ok(());
    }
    let mut todo = Vec::new();
    for (missing, what) in [
        (
            p.compound.is_none(),
            "compound: the column naming the compound",
        ),
        (p.gene.is_none(), "gene: the column naming the gene"),
        (
            p.gene.is_some() && p.gene_naming.is_none(),
            "gene_naming: symbol or ncbi_gene_id (symbol is a placeholder)",
        ),
        (
            p.effect.is_none(),
            "effect and effect_unit: the fold-change column and whether it is log2 (the unit is a placeholder)",
        ),
        (
            p.measurand.is_none(),
            "measurand: what was measured; `unspecified` cannot fill Slot 2",
        ),
        (
            p.cell_model.is_none(),
            "cell_model: the cells or tissue measured",
        ),
        (
            p.tissues.is_none(),
            "tissues: the tissue categories it speaks to",
        ),
        (true, "citation: how a report should cite this source"),
    ] {
        if missing {
            todo.push(what);
        }
    }
    notes.push("State these yourself:".into());
    notes.extend(todo.iter().map(|t| format!("  - {t}")));
    for (what, basis) in [
        ("measurand", p.measurand.as_ref().map(|s| &s.basis)),
        ("cell_model", p.cell_model.as_ref().map(|s| &s.basis)),
        ("tissues", p.tissues.as_ref().map(|s| &s.basis)),
        ("dose", p.dose.as_ref().map(|s| &s.basis)),
        ("timepoint", p.timepoint.as_ref().map(|s| &s.basis)),
    ] {
        if let Some(basis) = basis {
            notes.push(format!("{what} rests on this text in the table: {basis:?}"));
        }
    }
    for d in &p.dropped {
        notes.push(format!("Not kept: {d}"));
    }
    for n in notes {
        writeln!(out, "# {n}")?;
    }
    writeln!(out, "{}", draft.to_yaml().trim_end())?;
    Ok(())
}

fn run_data(
    what: DataCmd,
    library: Option<PathBuf>,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
    use dr_run::library::{InspectError, inspect};
    use dr_run::registry::{Added, Status, Use};
    use dr_run::table;
    match what {
        DataCmd::List => {
            let lib = open_library(library.as_deref())?;
            if format == Format::Json {
                writeln!(out, "{}", serde_json::to_string_pretty(&lib.entries)?)?;
                return Ok(());
            }
            let shipped = dr_run::library::shipped_project_measurements();
            writeln!(out, "shipped   {}  [used unless withheld]", shipped.name)?;
            writeln!(
                out,
                "    {} | sha256 {} | withheld by {}",
                shipped.summary,
                shipped.sha256.short(),
                shipped.withheld_by
            )?;
            if lib.entries.is_empty() {
                writeln!(
                    out,
                    "The data library at {} is empty.",
                    lib.file().display()
                )?;
                return Ok(());
            }
            for e in &lib.entries {
                let state = match e.status() {
                    Status::Ready if e.on_trial => "ready, on trial".to_string(),
                    Status::Ready => "ready".to_string(),
                    Status::Missing => "FILE MISSING".to_string(),
                    Status::Changed { now } => {
                        format!("FILE CHANGED (now {})", now.short())
                    }
                    Status::Held => "held, not used".to_string(),
                };
                let used = match &e.use_as {
                    Use::Known { format } => {
                        format!("{} ({})", format.role().label(), format.label())
                    }
                    Use::Mapped { mapping } => format!(
                        "compound measurements (mapped; cited as {:?})",
                        mapping.citation
                    ),
                    Use::Held { looked_like, note } => format!("{looked_like}: {note}"),
                };
                writeln!(out, "{}  {}  [{state}]", e.id, e.name)?;
                writeln!(out, "    {used}")?;
                writeln!(out, "    {} | {}", e.summary, e.path.display())?;
            }
        }
        DataCmd::Inspect { file, sheet } => match inspect(&file) {
            Ok(found) => {
                writeln!(
                    out,
                    "{}: {} ({}), {}. sha256 {}",
                    file.display(),
                    found.format.label(),
                    found.format.role().label(),
                    found.summary,
                    found.sha256
                )?;
            }
            Err(InspectError::Unrecognised { looked_like, .. }) => {
                let t = table::read_table(&file, sheet.as_deref())?;
                let p = table::profile(&t);
                if format == Format::Json {
                    writeln!(out, "{}", serde_json::to_string_pretty(&p)?)?;
                    return Ok(());
                }
                writeln!(
                    out,
                    "{}: {looked_like}, in no layout this version reads. {} rows.",
                    file.display(),
                    p.rows
                )?;
                writeln!(out, "To use it as compound measurements, write a mapping.")?;
                for c in &p.columns {
                    let range = c
                        .range
                        .map(|(lo, hi)| format!(", {lo} to {hi}"))
                        .unwrap_or_default();
                    writeln!(
                        out,
                        "  {:<24} {:?}, {} filled, {} distinct{range}; e.g. {}",
                        c.name,
                        c.kind,
                        c.filled,
                        c.distinct,
                        c.examples.join(" | ")
                    )?;
                }
            }
            Err(e) => return Err(e.into()),
        },
        DataCmd::Propose { .. } => unreachable!("handled before the library is opened"),
        DataCmd::Check {
            file,
            mapping,
            show,
        } => {
            let mapping = read_mapping(&mapping)?;
            let bytes =
                std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;
            let hash = dr_run::library::ContentHash::of_bytes(&bytes);
            let t = table::read_table(&file, mapping.sheet.as_deref())?;
            let applied = table::apply(&t, &mapping, &hash)?;
            writeln!(out, "{}: {}", file.display(), applied.summary())?;
            for (entry, row) in applied.library.entries.iter().zip(&applied.rows).take(show) {
                writeln!(
                    out,
                    "  row {row}: {}  ->  {} on {}, {:.2}x",
                    t.rows[row - 2].join(", "),
                    entry.compound,
                    entry
                        .target_ncbi_gene_id
                        .map_or(entry.target_symbol.clone(), |id| format!("NCBIGene:{id}")),
                    entry.log2_fold_change.exp2()
                )?;
            }
            for s in &applied.skipped {
                writeln!(out, "  row {} skipped: {}", s.row, s.reason)?;
            }
        }
        DataCmd::Add {
            file,
            mapping,
            hold,
            name,
        } => {
            let mut lib = open_library(library.as_deref())?;
            let id = if let Some(m) = mapping {
                lib.add_mapped(&file, read_mapping(&m)?)?
            } else {
                match lib.add(&file)? {
                    Added::Entry(id) => id,
                    Added::AlreadyHeld(id) => {
                        writeln!(out, "Already in the library as {id}; its path is updated.")?;
                        id
                    }
                    Added::NeedsMapping { looked_like } => match hold {
                        Some(note) => lib.hold(&file, looked_like, note)?,
                        None => anyhow::bail!(
                            "{} is {looked_like}, in no layout this version reads. \
                             Run `dr data inspect` to see its columns, then add it with \
                             --mapping <FILE>, or keep it unused with --hold <NOTE>",
                            file.display()
                        ),
                    },
                }
            };
            if let Some(name) = name {
                lib.rename(&id, &name)?;
            }
            lib.save()?;
            let e = lib.get(&id).expect("just added");
            writeln!(out, "{}  {}: {}", e.id, e.name, e.summary)?;
        }
        DataCmd::Relink { id, file } => {
            let mut lib = open_library(library.as_deref())?;
            lib.relink(&id, &file)?;
            lib.save()?;
            writeln!(out, "{id} now points at {}", file.display())?;
        }
        DataCmd::Accept { id } => {
            let mut lib = open_library(library.as_deref())?;
            lib.clear_trial(&id)?;
            lib.save()?;
            writeln!(out, "{id} is no longer on trial")?;
        }
        DataCmd::Remove { id } => {
            let mut lib = open_library(library.as_deref())?;
            let e = lib.remove(&id)?;
            lib.save()?;
            writeln!(
                out,
                "Forgot {} ({id}). The file is still at {}.",
                e.name,
                e.path.display()
            )?;
        }
    }
    Ok(())
}
