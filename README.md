# drug_repurposing

Finding already-approved drugs that may improve quality of life for people with a rare disease caused by one gene. An internal research tool for the team; nothing it produces goes to a patient or family except through their clinician.

Given a confirmed case (the gene, the variant and the clinical picture), it returns a list of approved drugs, each backed by evidence, or says plainly why it found none. The two cases it was built around are **CDKL5 deficiency → CDKL2 → allopurinol** and **ADSS1 myopathy → ADSS2 → metformin**. In both, the drug acts on a **paralog**: a related gene that may be able to do part of the broken gene's job. Knowledge-graph methods cannot find either one, and that result is what the design is built around.

The design in one sentence: decide **which gene to act on** (Layer 1, where paralogs are scored), then **which approved drug measurably moves it** (Layer 2, from the literature and from gene-expression data), check every candidate adversarially (Layer 3), and refuse to report a drug unless all four pieces of evidence are in hand: why this gene, by how much the drug moves it, whether that happens in the right tissue, and whether the drug is safe for this condition.

It ships as two programs:

- **Evidence Console** (`dr-console`): a desktop app for Linux and Windows. It sets up and runs a case, keeps a history of every run, shows the results and the evidence behind them, and surveys the literature on a gene.
- **`dr`**: the command-line tool. It does everything the console does and more, including the benchmark.

## Install

### From a release (recommended)

Each [release](https://github.com/nkoenig/drug_repurposing/releases) offers an archive for Linux (`.tar.gz`) and Windows (`.zip`). Each holds both programs, an install script and a short readme.

**Linux** (x86-64, glibc 2.39 or newer, e.g. Ubuntu 24.04):

```
tar -xzf drug-repurposing-X.Y.Z-linux-x86_64.tar.gz
cd drug-repurposing-X.Y.Z-linux-x86_64
./install-dr-console.sh
```

This copies `dr` and `dr-console` to `~/.local/bin` and adds "Evidence Console" to the applications menu.

**Windows** (x86-64): unzip the archive, then in that folder run:

```
powershell -ExecutionPolicy Bypass -File .\install-dr-console.ps1
```

This copies both programs to `%LOCALAPPDATA%\Programs\Evidence Console` and adds desktop and Start-menu shortcuts. The programs are not code-signed, so Windows shows "Windows protected your PC" the first time: choose **More info**, then **Run anyway**.

Neither script needs administrator rights, and both programs also run straight from the unpacked folder. To check a download, compare it with the release's `SHA256SUMS` (`sha256sum -c --ignore-missing SHA256SUMS` on Linux).

### From source

You need:

- **Rust**, through [rustup](https://rustup.rs). `rust-toolchain.toml` pins 1.99.1, and rustup installs it the first time you run `cargo` here.
- **A C compiler**: `build-essential` on Debian or Ubuntu.
- **git**.

```
git clone git@github.com:nkoenig/drug_repurposing.git
cd drug_repurposing
cargo install --locked --path crates/cli       # dr
cargo install --locked --path crates/console   # dr-console
```

Both land in `~/.cargo/bin`. To build without installing, use `cargo run --release -p dr-console` and `cargo run --release -p dr-cli -- <args>`.

### Optional tools, credentials and data

A run works without any of these. Each one switches on something that otherwise reports as unscored, unread or unresolved, and the report says which.

| What | Switches on | Notes |
|---|---|---|
| Claude Code, signed in | reading papers with a model: the literature survey, and the console's **Papers** and **Models** screens | the console's **Models** screen signs in with your own account. The Codex CLI also works |
| `foldseek` on `PATH` | structural similarity, one of the seven paralog-scoring dimensions, under `--structures` | <https://github.com/steineggerlab/foldseek> |
| `pdftotext` and `pdftoppm` at `/usr/bin` | reading PDF copies of papers and their figures | `poppler-utils` on Debian and Ubuntu |
| `ANTHROPIC_API_KEY` in the environment | `--extract` over the API, and `dr extract score` without `--dry-run` | read from the environment and nowhere else. Every call costs money |
| `DR_UNPAYWALL_EMAIL` in the environment | the Unpaywall half of `--free-copies` | the contact address Unpaywall requires, sent to Unpaywall only |

Data files live under `data/`, which is never committed. In the console, add them on the **Data** screen from wherever they are. On the command line, pass them by flag:

| File | Flag | What it adds | How to get it |
|---|---|---|---|
| `data/benchmark/flister2024/h1299_paralog_gi.tsv` | `--redundancy` | paralog dimension 7, functional redundancy, from a double-knockout screen | the supplement named in `bench/extract/paralog_redundancy_flister2024.py`, then run that script |
| any writable folder, e.g. `data/structures` | `--structures` | paralog dimension 2, structural similarity: AlphaFold models are downloaded here and compared with Foldseek | created on first use, about 70 MB for the benchmark |
| `data/ema/ema_medicines.xlsx` | `--ema` | approval outside the US. Without it a drug with no US label stays unresolved, which is not evidence it is unapproved everywhere | EMA's centralised medicines report, `medicines-output-medicines-report_en.xlsx` |
| `data/benchmark/matrix_baseline.csv` | `bench run --matrix-baseline` | the MATRIX baseline arm of the benchmark | `bench/README.md`, "Refreshing the data" |

## Run

### The Evidence Console

Start **Evidence Console** from the applications or Start menu, or run `dr-console`. The first time, it asks for a **workspace**: any local folder. Its response cache goes in `.dr-cache/` there, and its run history and saved cases in `.dr-console/`. Choosing this repository's folder gives it the two anchor cases in `cases/`.

Then:

1. **+ New run** opens a six-step wizard: workspace, case, evidence, review, run, results. Pick `cases/cdkl5_n1.yaml` to start. Every optional input is an explicit choice, and the **Review** step shows what the run will use.
2. The first run of a case queries the live sources and takes several minutes. A repeat on the same day replays the cache and takes seconds.
3. **Results** shows the verdict and why, every drug considered with the evidence it has and lacks, the literature survey if the run made one, the paralog ranking, and the lab experiment that would change the answer.
4. Every run is kept in the run history. Open one to inspect it, compare it with another, run it again, or export its candidates to CSV.

**Literature** surveys the papers on a gene, one page per paper. **Data** keeps your data files. **Models** signs in a model for reading papers.

### The command line

Run `dr` from the repository root: the case files and the default cache, `./.dr-cache`, are relative paths. One case end to end, with no data files and no credentials:

```
dr layer3 run cases/cdkl5_n1.yaml
```

It queries the live sources (HGNC, Ensembl, GTEx, Open Targets, PubTator 3, UniProt, SigCom LINCS, OpenFDA), which takes about 7 minutes on an empty cache. It first prints every drug record sorted into four lists: **reachable**, **delivery gap**, **unresolved** and **rejected**. Each row says what is missing and carries its labels, including whether the compound is an approved drug and what the safety check said; nothing is dropped for either. A record is reachable only with `--exposure --reader claude-code:<model>` (a signed-in Claude Code), which reads the peak blood level off a drug's own FDA label and compares it with the concentration a screen tested; such a record says "blood level only", because nothing shows the drug reaches that level in the affected tissue. Below that it prints the four-slot detail: **emitted candidates** have all four pieces of evidence and **withheld candidates** show which are missing.

A result you intend to quote needs the data files, because without `--structures` and `--redundancy` two paralog dimensions go unscored and every composite score is a wider interval than it needs to be:

```
dr --structures data/structures \
   --redundancy data/benchmark/flister2024/h1299_paralog_gi.tsv \
   --ema data/ema/ema_medicines.xlsx \
   layer3 run cases/cdkl5_n1.yaml
```

Other things to run:

```
dr layer3 direction Clozapine --disease "CDKL5 epilepsy" --target CDKL5   # one drug's label against one phenotype
dr bench run --matrix-baseline data/benchmark/matrix_baseline.csv --live  # the benchmark on the two anchors
dr literature search CDKL5 --disease "CDKL5 deficiency disorder"          # list the papers on a gene
dr --store ./evidence.sqlite store runs                                    # runs recorded with --store
```

Flags placed before the subcommand (`--structures`, `--redundancy`, `--ema`, `--no-curated`, `--cache`, `--format` and others) work with every subcommand. `--format json` or `--format csv` gives machine-readable output. A new case is a YAML file shaped like `cases/adss1.yaml`. `dr <command> --help` describes every option.

**The cache.** Every external response is saved under `<source>/<date>/<hash>.json` in the cache folder, keyed by source, query and date. A re-run on the same day replays it; a run on a later day fetches again, because the source may have changed. Two runs are comparable only on the same cache date.

**Two arms.** The anchors' key measurements are compiled into the program, so a default anchor run is handed one of its own answers. `--no-curated` (on the command line) or the **blind test** (in the console) withholds them. Expect it to find less, and say which arm a number came from.

`bench/README.md` explains the benchmark report. `CLAUDE.md` lists every reproduce command.

## Contribute

**Read first.**

| File | What it holds |
|---|---|
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | the design. The section "explained like you're five" is the short version |
| [`CLAUDE.md`](CLAUDE.md) | the operating rules for anyone, human or agent, writing code here, including seven invariants that are correctness rules, not style |
| [`docs/decisions.md`](docs/decisions.md) | what was decided, when, why, and what would reverse it |
| [`docs/data-sources.md`](docs/data-sources.md) | every external source, its access status and its traps |
| [`docs/worklog.md`](docs/worklog.md) | what was done when, and what was **not** verified |

**Rules that matter most.** Never fabricate a citation, accession or effect size. Never commit anything under `data/` or `.dr-cache/`; `data/` holds unpublished patient material. Write a design decision into `docs/decisions.md` with its reason, and log substantive work in `docs/worklog.md` with what was and was not verified. Platform code is Rust; Python is allowed only in `txgnn/` (pinned, do not modify) and in one-off probes under `bench/` and `tahoe_check/`.

**Check your change.**

```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace     # offline; 12 tests are ignored and say why
```

Install the git hooks once per clone with `pre-commit install --install-hooks -t pre-commit -t pre-push`. A commit runs formatting, lint and file checks and refuses anything under `data/` or `.dr-cache/` and anything that looks like an API key; a push also runs the tests.

**Pull requests.**

- Branch from `main` and open the pull request against `main`. Never stack a pull request on another branch.
- If the change is something a user would notice, add a plain-language line under `## [Unreleased]` in [`CHANGELOG.md`](CHANGELOG.md). If it is not (a refactor, a test, a CI change), label the pull request `skip-changelog`.
- CI (`.github/workflows/ci.yml`) runs format, lint, tests, a 95% line-coverage gate, a Windows build with the console's tests, and the pre-commit hooks. All must pass.
- Dependabot proposes dependency updates weekly. eframe, egui, egui_extras and egui_kittest must move together.

**Releases.** A release is a version tag on `main`; pushing it runs CI on the tag, builds the Linux and Windows archives and publishes the release. Versions follow semantic versioning, one number for the whole workspace. [`docs/releasing.md`](docs/releasing.md) is the runbook.
