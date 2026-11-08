//! `dr` — command line entry point.
//!
//! Every stage is runnable standalone and can dump a tidy CSV. That is the
//! stated mitigation for not having notebooks (see `CLAUDE.md`).

use anyhow::{Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand, ValueEnum};
use dr_bench::labels::LabeledSet;
use dr_bench::metrics::{AbstentionStage, EntryStatus, PairOutcome, RunOutcome, SlotTally};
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
use dr_sources::hgnc;
use dr_sources::lincs::{DEFAULT_GENE_INFO_GZ_PATH, L1000Index};
use dr_sources::pubtator::{self, EntityId};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Parser, Debug)]
#[command(name = "dr", about = "Rare-disease drug repurposing platform", version)]
struct Cli {
    /// Where cached query responses live. Every entry is keyed by source,
    /// date and query, so a case stays reproducible.
    #[arg(long, default_value = "./.dr-cache", global = true)]
    cache: PathBuf,

    /// Output format.
    #[arg(long, value_enum, default_value_t = Format::Table, global = true)]
    format: Format,

    /// Working directory for dimension 2: AlphaFold models are staged here and
    /// Foldseek is run over them. Omit to leave structural similarity
    /// `Unscored` — it is never estimated from sequence identity.
    #[arg(long, global = true)]
    structures: Option<PathBuf>,

    /// Paralog functional-redundancy table (Dede 2020 Additional file 3,
    /// enCas12a zdLFC) supplying paralog-scoring dimension 7. Optional: without
    /// it the dimension reports `Unscored` rather than guessing, and a pair the
    /// table does not cover stays `Unscored` even with it.
    #[arg(long, global = true)]
    redundancy: Option<PathBuf>,

    /// EMA's centralised medicines report
    /// (`medicines-output-medicines-report_en.xlsx`, `data/ema/`), supplying
    /// non-US approval (`D-056`). Omit and a compound with no US label stays
    /// `Unresolved`, which is **not** evidence that it is unapproved
    /// everywhere. Covers the centralised procedure only: generics authorised
    /// nationally are absent, and so is imeglimin, which is Japanese.
    #[arg(long, global = true)]
    ema: Option<PathBuf>,

    /// Withhold this project's hand-curated anchor measurements: the Rarebase
    /// allopurinol -> CDKL2 screen entry and the two curated ADSS2 papers
    /// (`D-044`). Both anchors' Slot 2 is otherwise supplied by the binary, so
    /// a run that finds them has not demonstrated that the method can. Expect
    /// a withheld run to find less; what it misses is the measurement.
    #[arg(long, global = true)]
    no_curated: bool,

    /// Let Engine L read the full text of the papers it retrieves and fill
    /// Slot 2 from a verified reading (`D-048`). Off by default, because every
    /// benchmark figure in this repository was measured with it off and
    /// because it costs one model call per magnitude-bearing sentence about
    /// each pair -- which on a benchmark run is thousands.
    ///
    /// Without `ANTHROPIC_API_KEY` this serves cached readings only. A sentence
    /// that is neither cached nor readable is reported as unread, never as a
    /// pair the literature says nothing about (`D-046`).
    #[arg(long, global = true)]
    extract: bool,

    /// Cap on sentences put to the model per paper, under `--extract`.
    #[arg(long, global = true, default_value_t = 3)]
    extract_max_statements: usize,

    /// Read a paper PubTator has no full text for from a free copy instead:
    /// Europe PMC's open-access XML, or an open PDF that Europe PMC or
    /// Unpaywall lists, converted with `pdftotext` (`D-058`). Off by default,
    /// so every existing figure stays valid. Takes effect under `--extract`
    /// and in `dr extract probe`.
    ///
    /// Unpaywall is asked only when `DR_UNPAYWALL_EMAIL` is set; the address
    /// is sent to Unpaywall and nowhere else. Without it only Europe PMC is
    /// asked, and the run says so rather than reporting that no copy exists.
    #[arg(long, global = true)]
    free_copies: bool,

    #[command(subcommand)]
    command: Command,
}

/// Create the dimension-2 working directory, and say plainly when Foldseek is
/// missing rather than letting the dimension quietly report `Unscored`.
fn prepare_structure_dir(dir: Option<&Path>) -> Result<Option<PathBuf>> {
    let Some(dir) = dir else { return Ok(None) };
    std::fs::create_dir_all(dir)
        .with_context(|| format!("creating structure working directory {}", dir.display()))?;
    if !dr_sources::foldseek::is_available() {
        eprintln!(
            "warning: --structures was given but the `foldseek` binary is not on PATH. \
             Dimension 2 (structural similarity) will report Unscored rather than being \
             estimated. Install from https://github.com/steineggerlab/foldseek."
        );
    }
    Ok(Some(dir.to_path_buf()))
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

/// Load EMA's centralised medicines report if a path was given.
fn load_ema(path: Option<&Path>) -> Result<Option<dr_sources::ema::EmaRegister>> {
    let Some(path) = path else { return Ok(None) };
    let reg = dr_sources::ema::EmaRegister::from_xlsx(path)
        .with_context(|| format!("loading EMA medicines report {}", path.display()))?;
    Ok(Some(reg))
}

/// Load the redundancy library if a path was given.
///
/// Failing loudly rather than falling back to `None` on a bad path: a silent
/// fallback would report every pair `Unscored` with the reason "dataset not
/// loaded", which is indistinguishable from not passing the flag at all. The
/// user asked for dimension 7; a typo in the path should say so.
fn load_redundancy(
    path: Option<&Path>,
) -> Result<Option<dr_sources::paralog_redundancy::ParalogRedundancyLibrary>> {
    let Some(path) = path else { return Ok(None) };
    // Two formats, picked by extension: the Flister 2024 TSV emitted by
    // bench/extract/paralog_redundancy_flister2024.py, or Dede 2020's raw
    // Additional file 3.
    use dr_sources::paralog_redundancy::ParalogRedundancyLibrary as Lib;
    let lib = if path.extension().and_then(|e| e.to_str()) == Some("tsv") {
        Lib::load_flister_2024_gi(path)
    } else {
        Lib::load_dede_2020_zdlfc(path, Utc::now())
    }
    .with_context(|| format!("loading paralog redundancy table {}", path.display()))?;
    eprintln!(
        "redundancy: {} paralog pairs loaded from {}",
        lib.len(),
        path.display()
    );
    Ok(Some(lib))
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
}

#[derive(Subcommand, Debug)]
enum ExtractCmd {
    /// Score the model extraction route against `bench/extract/effect_size_gold.yaml`.
    ///
    /// Needs `ANTHROPIC_API_KEY`. Readings cache by request body and date, so a
    /// re-score is free and a prompt change misses the cache by construction.
    Score {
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
    execute(cli, &mut out).await
}

async fn execute(cli: Cli, out: &mut dyn Write) -> Result<()> {
    let fetcher = Fetcher::new(Cache::new(&cli.cache)).context("building http client")?;

    // Resolved once, here, and passed to every command that runs Layer 1 —
    // including through Layer 2, Layer 3 and the benchmark. Both flags are
    // `global = true`, so before `D-028` they parsed on `dr layer3 run` and
    // `dr bench run` and were then silently dropped: the redundancy table even
    // logged "35108 paralog pairs loaded" before being thrown away.
    let redundancy = load_redundancy(cli.redundancy.as_deref())?;
    let structures = prepare_structure_dir(cli.structures.as_deref())?;
    let l1_inputs = dr_layer1::Layer1Inputs {
        redundancy: redundancy.as_ref(),
        structure_dir: structures.as_deref(),
    };
    // Same treatment and the same reason (`D-028`). The provenance line always
    // prints, including when the file is absent: "no non-US approval found"
    // and "no non-US register loaded" are different claims, and a report that
    // cannot tell them apart asserts the first from the second (`D-023`).
    let ema_register = load_ema(cli.ema.as_deref())?;
    let ema = match ema_register.as_ref() {
        Some(r) => dr_sources::ema::EmaLookup::Register(r),
        None => dr_sources::ema::EmaLookup::NotConfigured,
    };
    eprintln!("{}", ema.provenance());
    // Resolved once, next to the other two global inputs and for the same
    // reason: a run mode that reaches some commands and not others reports
    // different answers for the same case without saying so (`D-028`).
    let curated = if cli.no_curated {
        CuratedEvidence::Withheld
    } else {
        CuratedEvidence::Admitted
    };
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
    let extract_key = if cli.extract {
        let k = dr_sources::anthropic::api_key_from_env().ok();
        if k.is_none() {
            eprintln!(
                "note: --extract without ANTHROPIC_API_KEY -- cached readings only; \
                 an uncached sentence reports as unread, not as an absent effect size"
            );
        }
        k
    } else {
        None
    };
    // Resolved once and threaded down for `D-028`'s reason. The provenance
    // line says which indexes will be asked, because a run without Unpaywall
    // finds fewer copies and must not read as a literature with fewer.
    let free_copies = free_copy_route(cli.free_copies);
    if cli.free_copies && !cli.extract && !matches!(cli.command, Command::Extract { .. }) {
        eprintln!("note: --free-copies takes effect only with --extract or in `dr extract probe`");
    }
    let route = if cli.extract {
        dr_layer2::extract::ExtractionRoute::On {
            model: &model_fetcher,
            api_key: extract_key.as_deref(),
            max_statements_per_paper: cli.extract_max_statements,
            free_copies: &free_copies,
        }
    } else {
        dr_layer2::extract::ExtractionRoute::Off
    };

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

            let report = dr_layer1::run_live_full(&fetcher, &case, l1_inputs).await?;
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
                    &fetcher,
                    Path::new("."),
                    &case,
                    &config,
                    l1_inputs,
                    &route,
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
                let target = resolve_gene_for_cli(&fetcher, &symbol).await?;
                let l1000_path = Path::new(DEFAULT_GENE_INFO_GZ_PATH);
                let l1000_index = if l1000_path.exists() {
                    L1000Index::from_gzip_path(l1000_path)?
                } else {
                    L1000Index::default()
                };
                let screens = dr_layer2::signature::ScreenLibrary::for_run(curated);
                let rep = dr_layer2::run_for_target(
                    &fetcher,
                    &target,
                    direction.into(),
                    &tissues,
                    None,
                    &l1000_index,
                    &screens,
                    sigcom_limit,
                    curated,
                    // This arm has no Layer 1 report to take a class from and
                    // no HGNC lookup in hand, so the ceiling reports
                    // `undetermined` rather than guessing one.
                    (dr_core::GeneClass::Unclassified, None),
                    &route,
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
                let config = Layer2Config {
                    max_targets,
                    sigcom_limit,
                    curated,
                    ..Layer2Config::default()
                };
                let (_l1, _l2, l3) = dr_layer3::run_live_case(
                    &fetcher,
                    Path::new("."),
                    &case,
                    &config,
                    l1_inputs,
                    &route,
                    &ema,
                )
                .await?;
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
                    &fetcher, &compound, &target, None, &kws, &onsides, &ema,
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
                let resp = fetch(&fetcher, &url).await?;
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
                    let resp = fetch(&fetcher, &url).await?;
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

                let resp = fetch(&fetcher, &url).await?;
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
                let resp = fetch(&fetcher, &url).await?;
                let docs = dr_sources::bioc::parse_biocjson(&resp)
                    .context("parsing BioC JSON full-text response")?;
                render_fulltext(&docs, all_sections, cli.format, out)?;
            }
        },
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
                    let config = Layer2Config {
                        max_targets,
                        sigcom_limit,
                        curated,
                        ..Layer2Config::default()
                    };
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
                                &fetcher,
                                Path::new("."),
                                &case,
                                &config,
                                l1_inputs,
                                &route,
                                &ema,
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
                        reports.push((entry.entry_id.clone(), outcome));
                    }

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
                gold,
                rows,
                verbose,
                as_of,
                dry_run,
            } => {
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
                        prepared.push((row.n, prepare_row(&fetcher, row).await.map(|_| ())));
                    }
                    render_extraction_dry_run(&prepared, &set, cli.format, out)?;
                    return Ok(());
                }

                // Absent is not fatal: every reading already cached is
                // served from disk, so a re-score after a change to the
                // scorer costs nothing and needs no credential.
                let api_key = dr_sources::anthropic::api_key_from_env().ok();
                if api_key.is_none() {
                    eprintln!(
                        "ANTHROPIC_API_KEY is not set: scoring cached readings only. \
                         A row with no cached reading will report as not attempted."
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
                    "extracting {} of {} gold rows with {} (effort high){}",
                    selected.len(),
                    set.rows.len(),
                    dr_sources::anthropic::MODEL,
                    match as_of {
                        Some(d) => format!(", reading readings cached on {d}"),
                        None => String::new(),
                    }
                );

                let mut outcomes = Vec::with_capacity(selected.len());
                for row in &selected {
                    outcomes.push((
                        row.n,
                        extract_one_row(&fetcher, &model_fetcher, api_key.as_deref(), row, as_of)
                            .await,
                    ));
                }

                let card = dr_bench::extract_gold::score(&set, &outcomes);
                render_extraction_scorecard(&card, &set, verbose, cli.format, out)?;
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
                let resp = fetch(&fetcher, &ac).await?;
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
                        let resp = fetch(&fetcher, &url).await?;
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
                        let resp = fetch(&fetcher, &url).await?;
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
                        let resp = fetch(&fetcher, &url).await?;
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
                    let k = dr_sources::anthropic::api_key_from_env().ok();
                    if k.is_none() {
                        eprintln!(
                            "ANTHROPIC_API_KEY is not set: cached readings only. \
                             An uncached candidate will report as unread."
                        );
                    }
                    k
                };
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
                            &model_fetcher,
                            api_key.as_deref(),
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
                            &fetcher,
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
                                &model_fetcher,
                                api_key.as_deref(),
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

/// Put one gold row to the model and verify the answer.
///
/// `Err` is "this row could not be asked", which the scorer counts as not
/// attempted rather than as a miss. A model refusal is not an error here — it
/// is a reading, and `verify` turns it into an outcome.
/// Retrieve a row's article and find the passage its hand-read quote sits in.
///
/// Separate from [`extract_one_row`] so the coverage ceiling can be measured
/// without a credential: a row that fails here would never have reached the
/// model, and counting it as a miss would blame extraction for retrieval.
async fn prepare_row(
    fetcher: &Fetcher,
    row: &dr_bench::extract_gold::GoldRow,
) -> Result<(dr_sources::bioc::BiocDocument, usize), String> {
    let pmid = dr_core::Pmid::new(row.pmid).map_err(|e| e.to_string())?;
    let url = pubtator::urls::export_biocjson(&[pmid], true);
    let key = CacheKey::new(DbSource::PubTator, &url, Utc::now().date_naive());
    let resp = fetcher
        .get(&key)
        .await
        .map_err(|e| format!("fetching full text for PMID {}: {e}", row.pmid))?;
    let docs = dr_sources::bioc::parse_biocjson(&resp.body)
        .map_err(|e| format!("parsing full text for PMID {}: {e}", row.pmid))?;
    let doc = docs
        .into_iter()
        .find(|d| d.pmid.get() == row.pmid)
        .ok_or_else(|| format!("PMID {} is not in the response", row.pmid))?;

    // The passage the hand-read quote sits in. Not the sentence: rule 2 — whose
    // number is this — cannot be applied without the surrounding experiment.
    let location = doc.locate_verbatim(&row.quote).ok_or_else(|| {
        format!(
            "the gold quote for row {} is not in the retrieved full text",
            row.n
        )
    })?;
    if location.passage_index >= doc.passages.len() {
        return Err(format!("row {}: passage index out of range", row.n));
    }
    Ok((doc, location.passage_index))
}

async fn extract_one_row(
    fetcher: &Fetcher,
    model_fetcher: &Fetcher,
    api_key: Option<&str>,
    row: &dr_bench::extract_gold::GoldRow,
    as_of: Option<chrono::NaiveDate>,
) -> Result<dr_layer2::extract::ExtractionOutcome, String> {
    let (doc, passage_index) = prepare_row(fetcher, row).await?;
    let passage = &doc.passages[passage_index];

    let request = dr_sources::anthropic::ExtractionRequest {
        pmid: row.pmid,
        section: passage.section.as_str(),
        passage: &passage.text,
        chemical: &row.chemical.text,
        gene: &row.gene.text,
    };
    let (proposal, _response) =
        dr_sources::anthropic::extract_as_of(model_fetcher, api_key, &request, as_of)
            .await
            .map_err(|e| format!("row {}: {e}", row.n))?;
    Ok(dr_layer2::extract::verify(
        &proposal,
        &doc,
        &row.chemical.text,
        &row.gene.text,
    ))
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
async fn probe_read(
    model_fetcher: &Fetcher,
    api_key: Option<&str>,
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
    match dr_sources::anthropic::extract(model_fetcher, api_key, &request).await {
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
    card: &dr_bench::extract_gold::Scorecard,
    set: &dr_bench::extract_gold::GoldSet,
    verbose: bool,
    format: Format,
    out: &mut dyn Write,
) -> Result<()> {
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
            "model": dr_sources::anthropic::MODEL,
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
    writeln!(
        out,
        "EXTRACTION SCORECARD  {}",
        dr_sources::anthropic::MODEL
    )?;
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
fn top_rank_summary(top: &TopRank) -> String {
    match top {
        TopRank::NoCandidates => "TOP RANK: no candidates.".to_string(),
        TopRank::Decided { symbol, margin } => format!(
            "TOP RANK: {symbol}, decided. Its composite floor clears every rival ceiling by \
             {margin:.3}, so no values the unscored dimensions could take reorder it."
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
             it.",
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
                "Gate rationale: {}\n",
                report.variant_assessment.rationale
            )?;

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
                    writeln!(out, "\n{}", top_rank_summary(&report.verdict.top_rank()))?;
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
    let url = hgnc::urls::fetch_symbol(symbol);
    let resp = fetcher.get(&CacheKey::today(DbSource::Hgnc, &url)).await?;
    let docs = hgnc::parse_fetch(&resp.body)?;
    if let Some(doc) = docs.into_iter().next() {
        return Ok(doc.to_gene_ref()?);
    }
    let prev_url = hgnc::urls::fetch_prev_symbol(symbol);
    let prev_resp = fetcher
        .get(&CacheKey::today(DbSource::Hgnc, &prev_url))
        .await?;
    let prev_docs = hgnc::parse_fetch(&prev_resp.body)?;
    if let Some(doc) = prev_docs.into_iter().next() {
        return Ok(doc.to_gene_ref()?);
    }
    anyhow::bail!("could not resolve gene symbol {symbol:?} in HGNC")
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
             | {} paper(s) read | {} statement(s) about a pair | {} read by the model \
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
                 -> {} read, {} statement(s) about a pair [{}]",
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
            "  [Proposed Screen] Model: {} | Readout: {}",
            prop.recommended_cell_model, prop.recommended_readout
        )?;
        writeln!(out, "                    Why:   {}", prop.rationale)?;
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
            // Blocking flags first and labelled, so the reason for a failure
            // cannot be read off a discounted match (`D-042`).
            for f in verdict.flags.iter().filter(|f| f.blocks()) {
                writeln!(out, "  ! [{}] {f}", f.kind.label())?;
            }
            for f in verdict.flags.iter().filter(|f| !f.blocks()) {
                writeln!(out, "  - [{}] {f}", f.kind.label())?;
            }
            for s in &verdict.supporting {
                writeln!(out, "  + [{}] {}", s.provenance.citation(), s.statement)?;
            }
        }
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

fn render_layer3(report: &Layer3Report, format: Format, out: &mut dyn Write) -> Result<()> {
    match format {
        Format::Json => writeln!(out, "{}", serde_json::to_string_pretty(report)?)?,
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
                writeln!(
                    out,
                    "    Slot 4 (SafetyDirection):     direction_check_passed={}, risk={:?}",
                    c.safety().direction_check_passed,
                    c.safety().risk
                )?;
                for flag in &c.safety().flags {
                    writeln!(out, "      ! safety flag [{}]: {flag}", flag.kind.label())?;
                }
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
                    writeln!(
                        out,
                        "  * Target: {} ({:?}) | Cell model: {} | Readout: {}",
                        ps.target, ps.direction, ps.recommended_cell_model, ps.recommended_readout
                    )?;
                    writeln!(out, "    Rationale: {}", ps.rationale)?;
                    if !ps.shortlist_compounds.is_empty() {
                        writeln!(
                            out,
                            "    Shortlist compounds: {}",
                            ps.shortlist_compounds.join(", ")
                        )?;
                    }
                }
            }
        }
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
        "{} (unfilled/failed); {} slot2 failure(s) contradicted by the literature",
        parts.join(", "),
        t.contradicted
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
            slots,
            eligible_slots,
            hazard_keywords_missing,
        } => {
            let mut s = format!(
                "{considered} compound(s) considered, all rejected. {} of them are not approved \
                 drugs and were never eligible (invariant 7), leaving {eligible} eligible.\n      \
                 slots over the {eligible} ELIGIBLE: {}\n      \
                 slots over all {considered} considered: {}",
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
mod tests {
    use super::*;
    use dr_core::ids::{Accession, Pmid};

    /// The abstention line is the reader-facing artifact that `D-035` broke:
    /// it printed `slot4 0` while Slot 4 was blocking 36 of 59 candidates.
    /// It must now show both blocking states, both populations, and the
    /// identity rejections that are not slots at all.
    #[test]
    fn the_abstention_line_shows_both_states_and_both_populations() {
        use dr_bench::metrics::{SlotCounts, SlotTally};

        let stage = AbstentionStage::AllWithheld {
            considered: 59,
            eligible: 16,
            slots: SlotTally {
                population: 59,
                compound_to_target: SlotCounts {
                    unfilled: 59,
                    failed: 0,
                },
                safety_direction: SlotCounts {
                    unfilled: 0,
                    failed: 36,
                },
                ..Default::default()
            },
            eligible_slots: SlotTally {
                population: 16,
                tissue_context: SlotCounts {
                    unfilled: 16,
                    failed: 0,
                },
                ..Default::default()
            },
            hazard_keywords_missing: false,
        };
        let text = describe_abstention(&stage);

        // The failure that used to be invisible.
        assert!(text.contains("slot4 0/36"), "{text}");
        // The population that used to be silently folded in.
        assert!(text.contains("43 of them are not approved drugs"), "{text}");
        assert!(text.contains("16 eligible"), "{text}");
        // Both tallies, each labelled with which population it is over.
        assert!(text.contains("over the 16 ELIGIBLE"), "{text}");
        assert!(text.contains("over all 59 considered"), "{text}");
        assert!(text.contains("(unfilled/failed)"), "{text}");
        assert!(
            text.contains("0 slot2 failure(s) contradicted by the literature"),
            "{text}"
        );
    }
    use dr_core::{Confidence, Direction, GeneRef, Provenance, RiskTier};
    use dr_layer1::{
        CeilingAssessment, CeilingFlag, DroppedParalog, ParalogDimensions, TargetCandidate,
        TargetRole, VariantAssessment,
    };
    use dr_sources::ensembl;
    use dr_sources::gtex;
    use dr_sources::hgnc;
    use dr_sources::opentargets;

    #[test]
    fn cli_enums_map_cleanly_and_symbol_expansion_works() {
        assert_eq!(
            MolecularConsequence::from(CliConsequence::NonsenseOrFrameshiftWithNmd),
            MolecularConsequence::NonsenseOrFrameshiftWithNmd
        );
        assert_eq!(
            MolecularConsequence::from(CliConsequence::DeletionNoTranscript),
            MolecularConsequence::DeletionNoTranscript
        );
        assert_eq!(
            MolecularConsequence::from(CliConsequence::CanonicalSpliceLoss),
            MolecularConsequence::CanonicalSpliceLoss
        );
        assert_eq!(
            MolecularConsequence::from(CliConsequence::HypomorphicMissense),
            MolecularConsequence::HypomorphicMissense
        );
        assert_eq!(
            MolecularConsequence::from(CliConsequence::DominantNegative),
            MolecularConsequence::DominantNegative
        );
        assert_eq!(
            MolecularConsequence::from(CliConsequence::GainOfFunction),
            MolecularConsequence::GainOfFunction
        );

        assert_eq!(
            Zygosity::from(CliZygosity::Heterozygous),
            Zygosity::Heterozygous
        );
        assert_eq!(
            Zygosity::from(CliZygosity::Homozygous),
            Zygosity::Homozygous
        );
        assert_eq!(
            Zygosity::from(CliZygosity::CompoundHeterozygous),
            Zygosity::CompoundHeterozygous
        );
        assert_eq!(
            Zygosity::from(CliZygosity::Hemizygous),
            Zygosity::Hemizygous
        );
        assert_eq!(BiologicalSex::from(CliSex::Female), BiologicalSex::Female);
        assert_eq!(BiologicalSex::from(CliSex::Male), BiologicalSex::Male);

        assert_eq!(symbols_for_query("ADSS2", false), vec!["ADSS2", "ADSS"]);
        assert_eq!(symbols_for_query("ADSS2", true), vec!["ADSS2"]);
        assert_eq!(symbols_for_query("UNKNOWN_XYZ", false), vec!["UNKNOWN_XYZ"]);
    }

    #[test]
    fn renderers_format_table_csv_and_json_cleanly() {
        let hits = vec![
            pubtator::EntityHit {
                id: "@GENE_CDKL2".into(),
                biotype: "gene".into(),
                db_id: "8999".into(),
                db: "ncbi_gene".into(),
                name: "CDKL2".into(),
                description: String::new(),
                r#match: String::new(),
            },
            pubtator::EntityHit {
                id: "@VARIANT_rs1".into(),
                biotype: "variant".into(),
                db_id: "rs1".into(),
                db: "litvar".into(),
                name: "rs1".into(),
                description: String::new(),
                r#match: String::new(),
            },
        ];
        for fmt in [Format::Table, Format::Csv, Format::Json] {
            let mut buf = Vec::new();
            render_entities(&hits, fmt, &mut buf).unwrap();
            assert!(!buf.is_empty());
        }

        let rels = vec![pubtator::Relation {
            relation: pubtator::RelationType::PositiveCorrelate,
            source: "@CHEMICAL_Metformin".into(),
            target: "@GENE_ADSS".into(),
            publications: 1,
        }];
        for fmt in [Format::Table, Format::Csv, Format::Json] {
            let mut buf = Vec::new();
            render_relations(&rels, fmt, &mut buf).unwrap();
            assert!(!buf.is_empty());
        }

        let search = pubtator::SearchResponse {
            results: vec![pubtator::SearchHit {
                pmid: Pmid::new(36058289).unwrap(),
                title: "Metformin study".into(),
                journal: "Eur J Pharmacol".into(),
                authors: vec![],
                date: Some("2022-10-15".into()),
                doi: Some("10.1016/test".into()),
                pmcid: None,
                text_hl: "regulated @<m>GENE_ADSS</m> @GENE_289276 @@@ADSS@@@ in muscle.".into(),
            }],
            count: 1,
            page_size: 10,
            current: 1,
            total_pages: 1,
        };
        for fmt in [Format::Table, Format::Csv, Format::Json] {
            let mut buf = Vec::new();
            render_search(&search, fmt, &mut buf).unwrap();
            assert!(!buf.is_empty());
        }
    }

    #[test]
    fn render_layer1_handles_targets_and_abstentions_across_all_formats() {
        let p = Provenance::primary(Pmid::new(38326557).unwrap(), None);
        let scored = DimensionStatus::Scored {
            score: Confidence::new(0.8).unwrap(),
            summary: "ok".into(),
            provenance: p.clone(),
        };
        let unscored = DimensionStatus::Unscored {
            reason: "not run".into(),
        };
        let dims = ParalogDimensions {
            sequence_similarity: scored.clone(),
            structural_similarity: unscored.clone(),
            substrate_overlap: scored.clone(),
            expression_overlap: scored.clone(),
            knockout_phenotype_overlap: unscored.clone(),
            published_compensation: scored.clone(),
            functional_redundancy: unscored,
        };
        let case = CaseInput {
            case_id: "c1".into(),
            disease_name: "CDKL5 disorder".into(),
            disease_id: None,
            gene_symbol: "CDKL5".into(),
            variant_hgvs: None,
            consequence: MolecularConsequence::DeletionNoTranscript,
            zygosity: Zygosity::Heterozygous,
            sex: Some(BiologicalSex::Female),
            target_tissues: vec!["Brain_Cortex".into()],
            phenotypes_hpo: vec![],
            current_medications_rxnorm: vec![],
            age_at_onset: None,
            prior_treatments: vec![],
        };
        let va = VariantAssessment::evaluate(&case, true);
        let g_cdkl2 = GeneRef::new(Accession::ncbi_gene(8999).unwrap(), "CDKL2");
        let report = Layer1Report {
            case: case.clone(),
            disease_gene: GeneRef::new(Accession::ncbi_gene(6792).unwrap(), "CDKL5"),
            variant_assessment: va.clone(),
            verdict: Layer1Verdict::Targets {
                candidates: vec![TargetCandidate {
                    target: g_cdkl2.clone(),
                    role: TargetRole::CompensatingParalog,
                    direction: Direction::Up,
                    composite_score: 0.8,
                    composite: dr_layer1::CompositeScore::measured(0.8, 0.70).unwrap(),
                    scored_dimensions: 4,
                    rationale: "good paralog".into(),
                    slot1_evidence: dr_core::Evidence {
                        id: dr_core::EvidenceId::new("ev-1").unwrap(),
                        claim: dr_core::ClaimType::FunctionallyRedundantWith,
                        subject: "CDKL2".into(),
                        object: "CDKL5".into(),
                        provenance: p.clone(),
                        confidence: Confidence::new(0.8).unwrap(),
                        statement: "good paralog".into(),
                    },
                    ceiling: CeilingAssessment {
                        risk_tier: RiskTier::Moderate,
                        flags: vec![CeilingFlag {
                            summary: "EMT flag".into(),
                            tier: RiskTier::Moderate,
                            provenance: p.clone(),
                        }],
                    },
                    dimensions: Some(dims),
                    abundance: dr_layer1::ParalogAbundance::Measured {
                        ratio: 0.441,
                        tissue: "Brain_Cortex".into(),
                        paralog_tpm: 3.57879,
                        disease_tpm: 8.11125,
                        units: "TPM".into(),
                        precision: dr_layer1::AbundancePrecision::Coarse,
                        per_tissue: vec![("Brain_Cortex".into(), 0.441)],
                        provenance: p.clone(),
                    },
                    class: dr_core::GeneClass::KinaseOrPhosphatase,
                    class_source: Some("Kinase".into()),
                }],
                dropped: vec![DroppedParalog {
                    target: g_cdkl2.clone(),
                    reason: "blocked".into(),
                    ceiling: CeilingAssessment {
                        risk_tier: RiskTier::Prohibitive,
                        flags: vec![],
                    },
                }],
            },
        };
        for fmt in [Format::Table, Format::Csv, Format::Json] {
            let mut buf = Vec::new();
            render_layer1(&report, fmt, &mut buf).unwrap();
            assert!(!buf.is_empty());
        }

        let abstained = Layer1Report {
            case,
            disease_gene: g_cdkl2.clone(),
            variant_assessment: va,
            verdict: Layer1Verdict::Abstained {
                reason: "none".into(),
                dropped: vec![DroppedParalog {
                    target: g_cdkl2,
                    reason: "blocked".into(),
                    ceiling: CeilingAssessment {
                        risk_tier: RiskTier::Prohibitive,
                        flags: vec![],
                    },
                }],
                would_change_this: vec!["run Engine P".into()],
            },
        };
        let mut buf = Vec::new();
        render_layer1(&abstained, Format::Table, &mut buf).unwrap();
        assert!(String::from_utf8(buf).unwrap().contains("ABSTAINED"));
    }

    #[tokio::test]
    async fn execute_runs_pubtator_and_layer1_commands_against_cache() {
        let root = std::env::temp_dir().join(format!("dr-cli-exec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache = Cache::new(&root);

        // Seed PubTator cache entries
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::autocomplete("CDKL2", 10),
                ),
                r#"[{"_id":"@GENE_CDKL2","biotype":"gene","db_id":"8999","db":"ncbi_gene","name":"CDKL2"}]"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::relations(&EntityId::gene("ADSS2"), None, None),
                ),
                "[]",
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::relations(&EntityId::gene("ADSS"), None, None),
                ),
                "[]",
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::search_pair(
                        &EntityId::parse("@CHEMICAL_Metformin").unwrap(),
                        &EntityId::gene("ADSS"),
                        None,
                        None,
                    ),
                ),
                r#"{"results":[],"count":0,"page_size":10,"current":1,"total_pages":0}"#,
            )
            .unwrap();

        // Seed Layer 1 cache entries for CDKL2
        cache
            .put(
                &CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol("CDKL2")),
                r#"{"response":{"numFound":1,"docs":[{"hgnc_id":"HGNC:1782","symbol":"CDKL2","ensembl_gene_id":"ENSG00000138769","entrez_id":"8999"}]}}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::Gtex,
                    gtex::urls::reference_gene("ENSG00000138769"),
                ),
                r#"{"data":[]}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::OpenTargets,
                    opentargets::cache_query_key("ENSG00000138769"),
                ),
                r#"{"data":{"target":null}}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::Ensembl,
                    ensembl::urls::paralogues_by_id("ENSG00000138769"),
                ),
                r#"{"data":[]}"#,
            )
            .unwrap();

        let mut out = Vec::new();
        execute(
            Cli::parse_from([
                "dr",
                "--cache",
                root.to_str().unwrap(),
                "pubtator",
                "entity",
                "CDKL2",
            ]),
            &mut out,
        )
        .await
        .unwrap();

        execute(
            Cli::parse_from([
                "dr",
                "--cache",
                root.to_str().unwrap(),
                "pubtator",
                "relations",
                "ADSS2",
            ]),
            &mut out,
        )
        .await
        .unwrap();

        execute(
            Cli::parse_from([
                "dr",
                "--cache",
                root.to_str().unwrap(),
                "pubtator",
                "search",
                "--e1",
                "@CHEMICAL_Metformin",
                "--e2",
                "@GENE_ADSS",
            ]),
            &mut out,
        )
        .await
        .unwrap();

        execute(
            Cli::parse_from([
                "dr",
                "--cache",
                root.to_str().unwrap(),
                "layer1",
                "gene",
                "CDKL2",
            ]),
            &mut out,
        )
        .await
        .unwrap();

        let yaml_path = root.join("case.yaml");
        std::fs::write(
            &yaml_path,
            "case_id: t\ndisease_name: d\ngene_symbol: CDKL2\nconsequence: hypomorphic_missense\nzygosity: heterozygous\n",
        )
        .unwrap();
        execute(
            Cli::parse_from([
                "dr",
                "--cache",
                root.to_str().unwrap(),
                "layer1",
                "run",
                yaml_path.to_str().unwrap(),
            ]),
            &mut out,
        )
        .await
        .unwrap();

        // Seed PubTator relations and Open Targets pathway_drugs for CDKL2 Layer 2 run
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::relations(&EntityId::gene("CDKL2"), None, None),
                ),
                "[]",
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::OpenTargets,
                    opentargets::pathway_cache_query_key("ENSG00000138769"),
                ),
                r#"{"data":{"target":{"id":"ENSG00000138769","approvedSymbol":"CDKL2","pathways":[{"pathwayId":"R-HSA-1","pathway":"Kinase signaling","topLevelTerm":"Signal Transduction"}],"interactions":{"count":0,"rows":[]},"drugAndClinicalCandidates":{"count":0,"rows":[]}}}}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::OpenTargets,
                    opentargets::pathway_cache_query_key("ENSG00000158125"),
                ),
                r#"{"data":{"target":{"id":"ENSG00000158125","approvedSymbol":"XDH","pathways":[],"interactions":{"count":0,"rows":[]},"drugAndClinicalCandidates":{"count":1,"rows":[{"id":"r1","maxClinicalStage":"APPROVAL","drug":{"id":"CHEMBL1467","name":"ALLOPURINOL","drugType":"Small molecule","maximumClinicalStage":"APPROVAL","mechanismsOfAction":{"rows":[{"actionType":"INHIBITOR","mechanismOfAction":"XDH inhibitor"}]}}}]}}}}"#,
            )
            .unwrap();

        for fmt in ["table", "csv", "json"] {
            execute(
                Cli::parse_from([
                    "dr",
                    "--cache",
                    root.to_str().unwrap(),
                    "--format",
                    fmt,
                    "layer2",
                    "target",
                    "CDKL2",
                    "--direction",
                    "up",
                    "--sigcom-limit",
                    "0",
                ]),
                &mut out,
            )
            .await
            .unwrap();

            execute(
                Cli::parse_from([
                    "dr",
                    "--cache",
                    root.to_str().unwrap(),
                    "--format",
                    fmt,
                    "layer2",
                    "run",
                    yaml_path.to_str().unwrap(),
                    "--sigcom-limit",
                    "0",
                ]),
                &mut out,
            )
            .await
            .unwrap();
        }

        // Seed OpenFDA and PubTator chemical relations for Layer 3 direction & run
        cache
            .put(
                &CacheKey::today(
                    DbSource::OpenFda,
                    dr_sources::openfda::urls::label_by_generic_name("ALLOPURINOL", 3),
                ),
                r#"{"results":[]}"#,
            )
            .unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    pubtator::urls::relations(
                        &EntityId::chemical_in_pubtator_casing("Allopurinol"),
                        Some("CAUSE"),
                        None,
                    ),
                ),
                "[]",
            )
            .unwrap();

        for fmt in ["table", "csv", "json"] {
            execute(
                Cli::parse_from([
                    "dr",
                    "--cache",
                    root.to_str().unwrap(),
                    "--format",
                    fmt,
                    "layer3",
                    "direction",
                    "ALLOPURINOL",
                    "--disease",
                    "CDKL5 deficiency disorder",
                    "--target",
                    "CDKL2",
                ]),
                &mut out,
            )
            .await
            .unwrap();

            execute(
                Cli::parse_from([
                    "dr",
                    "--cache",
                    root.to_str().unwrap(),
                    "--format",
                    fmt,
                    "layer3",
                    "run",
                    yaml_path.to_str().unwrap(),
                    "--sigcom-limit",
                    "0",
                ]),
                &mut out,
            )
            .await
            .unwrap();
        }

        assert_eq!(Direction::from(CliDirection::Up), Direction::Up);
        assert_eq!(Direction::from(CliDirection::Down), Direction::Down);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn render_layer2_formats_all_engines_across_table_csv_and_json() {
        use dr_core::evidence::{ExperimentalCondition, Levels, Measurand, MeasuredEffect};
        use dr_core::provenance::L1000Tier;
        use dr_layer2::kg_prior::{KgPriorReport, KgPriorRow};
        use dr_layer2::literature::{CitedLiteraturePaper, LiteratureCompoundHit};
        use dr_layer2::pathway::{PathwayDrugCandidate, PathwayNode, PathwayReport};
        use dr_layer2::signature::{
            ProposedScreen, SignatureCompoundHit, SignatureSourceKind, TargetSignatureReport,
        };
        use dr_sources::opentargets::PathwayEntry;

        let p = Provenance::primary(Pmid::new(36058289).unwrap(), None);
        let g_adss2 = GeneRef::new(Accession::ncbi_gene(159).unwrap(), "ADSS2");
        let eff = MeasuredEffect::new(
            "Metformin",
            g_adss2.clone(),
            2.12,
            Measurand::Transcript,
            "C57BL/6J mouse gastrocnemius, RT-qPCR",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            p.clone(),
        )
        .unwrap()
        .with_padj(0.01);

        let tr = TargetCompoundReport {
            extraction: dr_layer2::literature::ExtractionFunnel::not_run(),
            target: g_adss2.clone(),
            target_class: dr_core::GeneClass::MetabolicEnzyme,
            class_source: Some("Ligase".into()),
            direction: Direction::Up,
            slot1_justification: None,
            literature_hits: vec![
                LiteratureCompoundHit {
                    compound: "Metformin, HCl".into(),
                    chemical_entity_id: "@CHEMICAL_Metformin".into(),
                    target: g_adss2.clone(),
                    direction: Direction::Up,
                    matched_gene_symbol: "ADSS".into(),
                    relation_type: pubtator::RelationType::PositiveCorrelate,
                    papers: vec![CitedLiteraturePaper {
                        pmid: Pmid::new(36058289).unwrap(),
                        title: "Metformin study".into(),
                        journal: "Eur J Pharmacol".into(),
                        date: Some("2022-10-15".into()),
                        snippet: "snippet".into(),
                        mentioned_ncbi_genes: vec![],
                        provenance: p.clone(),
                    }],
                    isoform_resolved: true,
                    isoform_note: "curated".into(),
                    measured_effect: Some(eff.clone()),
                },
                LiteratureCompoundHit {
                    compound: "OtherCompound".into(),
                    chemical_entity_id: "@CHEMICAL_Other".into(),
                    target: g_adss2.clone(),
                    direction: Direction::Up,
                    matched_gene_symbol: "ADSS".into(),
                    relation_type: pubtator::RelationType::PositiveCorrelate,
                    papers: vec![],
                    isoform_resolved: false,
                    isoform_note: "unresolved".into(),
                    measured_effect: None,
                },
            ],
            signature_report: TargetSignatureReport {
                target: g_adss2.clone(),
                direction: Direction::Up,
                l1000_tier: L1000Tier::Bing,
                l1000_matched_symbol: Some("ADSS".into()),
                l1000_queried: true,
                hits: vec![SignatureCompoundHit {
                    compound: "pinitol".into(),
                    source_kind: SignatureSourceKind::SigComLincsL1000,
                    cell_line_or_model: "PC3".into(),
                    dose: Some("1 uM".into()),
                    timepoint: Some("24 h".into()),
                    tissue_matched: false,
                    // A SigCom LINCS hit: direction known, magnitude never
                    // measured (`D-033`). This fixture exercises the CSV and
                    // human-readable paths that must leave the effect-size
                    // columns empty rather than print a rank statistic.
                    effect: dr_layer2::signature::EffectEvidence::DirectionOnly {
                        direction: Direction::Up,
                        statistic: "SigCom LINCS L1000 PC3 single-gene rank enrichment \
                                    z=1.7319 (not a fold change), L1000 tier Bing, \
                                    dose=1 uM, time=24 h"
                            .into(),
                        provenance: eff.provenance().clone(),
                    },
                    tissue_replication: dr_layer2::replication::TissueReplication::NotApplicable,
                }],
                proposed_screen: Some(ProposedScreen {
                    target: g_adss2.clone(),
                    direction: Direction::Up,
                    recommended_cell_model: "Myotubes".into(),
                    recommended_readout: "qPCR".into(),
                    rationale: "confirm in muscle".into(),
                    shortlist_compounds: vec!["pinitol".into()],
                }),
            },
            slot2_effects: vec![eff],
            counter_literature: dr_layer2::literature::CounterLiterature::NotSearched,
        };

        let kg_row = KgPriorRow {
            rank: 1,
            drug_id: "DB001".into(),
            drug: "TestDrug".into(),
            score: 1.5,
            percentile: 99.9,
            promiscuous_hub: false,
            collapsed_embedding: false,
            adjusted_score: 1.5,
        };

        let report = Layer2Report {
            case_id: "adss1-test".into(),
            disease_name: "ADSS1 myopathy".into(),
            disease_gene: GeneRef::new(Accession::ncbi_gene(122622).unwrap(), "ADSS1"),
            target_reports: vec![tr],
            pathway_report: Some(PathwayReport {
                seed_symbol: "ADSS1".into(),
                seed_ensembl_id: "ENSG00000185100".into(),
                pathways: vec![PathwayEntry {
                    pathway_id: "R-HSA-73817".into(),
                    pathway: "Purine biosynthesis".into(),
                    top_level_term: Some("Metabolism".into()),
                }],
                inspected_nodes: vec![PathwayNode {
                    ensembl_id: "ENSG00000116748".into(),
                    symbol: "AMPD1".into(),
                    interaction_score: None,
                    relationship: "cycle partner".into(),
                }],
                drug_candidates: vec![PathwayDrugCandidate {
                    compound: "D-ribose, oral".into(),
                    chembl_id: "DB001".into(),
                    max_clinical_stage: "APPROVAL".into(),
                    action_type: "SUBSTRATE".into(),
                    mechanism_of_action: "Purine pool substrate".into(),
                    pathway_node_symbol: "AMPD1".into(),
                    pathway_node_ensembl: "ENSG00000116748".into(),
                    node_relationship: "cycle partner".into(),
                    provenance: p,
                }],
            }),
            kg_prior_report: Some(KgPriorReport {
                total_drugs_scored: 10,
                promiscuous_hubs_flagged: 1,
                collapsed_embeddings_flagged: 0,
                top_indications: vec![kg_row.clone()],
                top_contraindications: vec![],
                audited_compounds: vec![kg_row],
            }),
        };

        for fmt in [Format::Table, Format::Csv, Format::Json] {
            let mut buf = Vec::new();
            render_layer2(&report, fmt, &mut buf).unwrap();
            let text = String::from_utf8(buf).unwrap();
            assert!(text.contains("Metformin"));
            assert!(text.contains("D-ribose"));
        }
    }

    #[test]
    fn render_bench_formats_the_real_labeled_set_across_table_csv_and_json() {
        use dr_bench::Baselines;
        use std::path::Path;

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let set = LabeledSet::from_yaml_file(root.join("bench/labeled_set.yaml"))
            .expect("the committed labeled set loads");
        // No MATRIX extract: the data directory is gitignored, so the arm is
        // absent here. That is exactly the case the renderer must not dress up.
        let baselines =
            Baselines::load_for(&set, &root, None).expect("TxGNN arms load from txgnn/");
        let report = dr_bench::score_all(&set, &Default::default(), &baselines, 100);

        for fmt in [Format::Table, Format::Csv, Format::Json] {
            let mut buf = Vec::new();
            render_bench(&report, fmt, &mut buf).unwrap();
            let text = String::from_utf8(buf).unwrap();
            assert!(text.contains("BM-001"), "{fmt:?} names the entries");
            assert!(text.contains("Allopurinol"), "{fmt:?} names the labels");
            assert!(
                text.contains("txgnn:indication"),
                "{fmt:?} names the baseline arm it used"
            );
        }

        // The table must say "n/a" rather than print 0.0% for a rate nothing
        // was measured over, and must not claim a MATRIX comparison it lacks.
        let mut buf = Vec::new();
        render_bench(&report, Format::Table, &mut buf).unwrap();
        let table = String::from_utf8(buf).unwrap();
        assert!(table.contains("n/a"), "undefined rates render as n/a");
        assert!(table.contains("NOT ATTEMPTED"));
        assert!(
            table.contains("no labels: contributes behaviour, not scores"),
            "the unscorable ADSS1 entry is called out"
        );
        assert!(!table.contains("matrix #"), "no MATRIX arm was loaded");
    }

    #[test]
    fn render_bench_reports_an_undefined_rate_as_n_a_not_zero() {
        // Guards the distinction directly: pct(None) and pct(Some(0.0)) must
        // never render the same, or a reader concludes we measured and failed.
        assert_eq!(pct(None), "n/a");
        assert_eq!(pct(Some(0.0)), "0.0%");
        assert_eq!(pct(Some(1.0)), "100.0%");
    }

    #[test]
    fn render_layer3_formats_emitted_withheld_and_screens_across_all_formats() {
        use dr_core::evidence::{ExperimentalCondition, Levels, Measurand, MeasuredEffect};
        use dr_core::{CandidateBuilder, ClaimType, Evidence, EvidenceId, SafetyVerdict};
        use dr_layer2::signature::ProposedScreen;
        use dr_layer3::counter_evidence::{
            CounterEvidenceItem, CounterEvidenceReport, CounterEvidenceSeverity, SourceType,
            TaggedSource,
        };
        use dr_layer3::isoform::{IsoformMethod, IsoformResolution};
        use dr_layer3::{VerifiedCandidate, WithheldCandidate, build_drugmech_path};

        let p = Provenance::primary(Pmid::new(36058289).unwrap(), None);
        let adss1 = GeneRef::new(Accession::ncbi_gene(122622).unwrap(), "ADSS1");
        let adss2 = GeneRef::new(Accession::ncbi_gene(159).unwrap(), "ADSS2");
        let s1 = Evidence {
            id: EvidenceId::new("s1").unwrap(),
            claim: ClaimType::ParalogOf,
            subject: "ADSS2".into(),
            object: "ADSS1".into(),
            provenance: p.clone(),
            confidence: Confidence::new(0.84).unwrap(),
            statement: "ADSS2 paralog".into(),
        };
        let eff = MeasuredEffect::new(
            "Metformin",
            adss2.clone(),
            0.85,
            Measurand::TranscriptAndProtein,
            "Rat skeletal muscle in vivo",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            p.clone(),
        )
        .unwrap();
        let s3 = Evidence {
            id: EvidenceId::new("s3").unwrap(),
            claim: ClaimType::ExpressedIn,
            subject: "ADSS2".into(),
            object: "Muscle_Skeletal".into(),
            provenance: p.clone(),
            confidence: Confidence::new(0.85).unwrap(),
            statement: "Muscle delivery verified".into(),
        };
        let safety = SafetyVerdict {
            direction_check_passed: true,
            risk: RiskTier::Low,
            supporting: vec![s3.clone()],
            flags: vec![dr_core::candidate::SafetyFlag::informational(
                "caution lactic acidosis",
            )],
        };
        let metformin = dr_core::compound::CompoundRef::new(
            "Metformin",
            dr_core::compound::RegulatoryStatus::Approved {
                pathway: dr_core::compound::ApprovalPathway::NewDrug,
                application_number: "NDA208026".into(),
                accession: dr_core::compound::CompoundAccession::unii("786Z46389E").unwrap(),
            },
        );
        let cand = CandidateBuilder::new(metformin, adss2.clone())
            .target_justification(s1)
            .compound_to_target(eff)
            .tissue_context(s3)
            .safety(safety)
            .build()
            .unwrap();
        let case = CaseInput {
            case_id: "adss1".into(),
            disease_name: "ADSS1 myopathy".into(),
            disease_id: None,
            gene_symbol: "ADSS1".into(),
            variant_hgvs: None,
            consequence: MolecularConsequence::HypomorphicMissense,
            zygosity: Zygosity::CompoundHeterozygous,
            sex: None,
            target_tissues: vec!["Muscle_Skeletal".into()],
            phenotypes_hpo: vec!["myopathy".into()],
            current_medications_rxnorm: vec![],
            age_at_onset: None,
            prior_treatments: vec![],
        };
        let path = build_drugmech_path(&case, &adss1, &cand);
        let ce = CounterEvidenceReport {
            items: vec![CounterEvidenceItem {
                compound: "Metformin".into(),
                target_symbol: "ADSS2".into(),
                source_type: SourceType::PeerReviewed,
                severity: CounterEvidenceSeverity::WeakensMechanisticClaim,
                summary: "test counter-evidence".into(),
                contrasts_with: Some("Allopurinol".into()),
                provenance: p,
            }],
            literature: dr_layer3::counter_evidence::LiteratureSearch::NotSearched,
        };

        let report = Layer3Report {
            case,
            disease_gene: adss1,
            hazard_keywords: vec!["myopathy".into()],
            layer1_targets: 1,
            targets_examined: 1,
            emitted_candidates: vec![VerifiedCandidate {
                candidate: cand,
                source_engine: "EngineL".into(),
                isoform_resolution: IsoformResolution::Resolved {
                    accession: Accession::ncbi_gene(159).unwrap(),
                    symbol: "ADSS2".into(),
                    method: IsoformMethod::AntibodyImmunogenVerified,
                    note: "ABclonal A6516 -> P30520".into(),
                },
                mechanism_path: path,
                counter_evidence: ce.clone(),
                source_tags: vec![TaggedSource {
                    slot_or_role: "Slot 2".into(),
                    source_type: SourceType::PeerReviewed,
                    citation: "PMID:36058289".into(),
                    is_inferred: false,
                }],
                rests_on_inference: false,
            }],
            withheld_candidates: vec![WithheldCandidate {
                compound_ref: dr_core::compound::CompoundRef::unresolved("Oxypurinol"),
                compound: "OXYPURINOL".into(),
                target: adss2.clone(),
                source_engine: "EngineP".into(),
                isoform_resolution: IsoformResolution::Unresolved {
                    symbol_queried: "ADSS".into(),
                    reason: "pathway".into(),
                },
                slots: dr_core::SlotReport {
                    target_justification: dr_core::SlotState::Filled,
                    compound_to_target: dr_core::SlotState::Unfilled,
                    tissue_context: dr_core::SlotState::Filled,
                    safety_direction: dr_core::SlotState::Filled,
                },
                build_error: "missing slots".into(),
                rationale: "no measured effect".into(),
                counter_evidence: ce,
            }],
            proposed_screens: vec![ProposedScreen {
                target: adss2,
                direction: Direction::Up,
                recommended_cell_model: "Myotubes".into(),
                recommended_readout: "qPCR".into(),
                rationale: "confirm in muscle".into(),
                shortlist_compounds: vec!["sirolimus".into()],
            }],
        };

        for fmt in [Format::Table, Format::Csv, Format::Json] {
            let mut buf = Vec::new();
            render_layer3(&report, fmt, &mut buf).unwrap();
            let text = String::from_utf8(buf).unwrap();
            assert!(text.contains("Metformin"));
            assert!(text.contains("OXYPURINOL"));
        }
    }
}
