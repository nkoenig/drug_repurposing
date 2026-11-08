# drug_repurposing

Finding already-approved drugs that may improve quality of life for people with rare monogenic disease. Internal research tool.

Anchor cases: **CDKL5 deficiency → CDKL2 → allopurinol** and **ADSS1 myopathy → ADSS2 → metformin**. Both were found by a measured screen or a specific paper; neither is findable by knowledge-graph methods, which is the result the current design is built around.

## Start here

| File | What it holds |
|---|---|
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | the design. Section "explained like you're five" is a fair summary if you only read one thing |
| [`CLAUDE.md`](CLAUDE.md) | operating rules for anyone — human or agent — writing code here |
| [`docs/decisions.md`](docs/decisions.md) | what was decided, when, why, and what would reverse it |
| [`docs/data-sources.md`](docs/data-sources.md) | every external source, its access status, and its traps |

## Install

Everything runs from one Rust binary, `dr`. It is developed and tested on Linux.

**1. Prerequisites.**

- **Rust 1.99**, through [rustup](https://rustup.rs). `rust-toolchain.toml` pins 1.99.1, so rustup installs it the first time you run `cargo` in the repository; you only need rustup itself.
- **A C compiler**: `build-essential` on Debian or Ubuntu, the Xcode command-line tools on macOS. One dependency (`ring`, for TLS) compiles C. OpenSSL is not needed.
- **git**, and **network access** for any query not already in the cache (below).

**2. Get the code and install `dr`.**

```
git clone git@github.com:nkoenig/drug_repurposing.git
cd drug_repurposing
cargo install --locked --path crates/cli
dr --help
```

`cargo install` builds a release binary and puts `dr` in `~/.cargo/bin`, which rustup adds to `PATH`. To build without installing, run `cargo build --release -p dr-cli` and use `target/release/dr`, or put `cargo run --release -p dr-cli --` wherever this file says `dr`.

**3. Check the build.**

```
cargo test --workspace     # 887 pass, 7 ignored
```

The tests run offline. The 7 ignored tests read the EMA register (see the data files below) and run with `cargo test --workspace -- --ignored` once it is in place.

**4. Optional tools and credentials.** A run works without any of these. Each one switches on something that otherwise reports as unscored, unread or unresolved, and the report says which.

| What | Switches on | Notes |
|---|---|---|
| `foldseek` on `PATH` | structural similarity, one of the seven paralog-scoring dimensions, under `--structures` | install from <https://github.com/steineggerlab/foldseek> |
| `pdftotext` at `/usr/bin/pdftotext` | reading PDF copies under `--free-copies` | Poppler's converter, `poppler-utils` on Debian and Ubuntu |
| `ANTHROPIC_API_KEY` in the environment | `--extract`, and `dr extract score` without `--dry-run` | the only credential, read from the environment and nowhere else. Without it these paths serve cached readings only. Every call costs money |
| `DR_UNPAYWALL_EMAIL` in the environment | the Unpaywall half of `--free-copies` | the contact address Unpaywall requires. Sent to Unpaywall only, and kept out of the cache, logs and errors |
| Python 3 with `duckdb` or `openpyxl` | regenerating files under `data/benchmark/` | data preparation only; no Python runs inside the pipeline |

**5. Optional data files.** Everything under `data/` is gitignored, so these are not in a fresh clone.

| File | Flag | What it adds | How to get it |
|---|---|---|---|
| `data/benchmark/flister2024/h1299_paralog_gi.tsv` | `--redundancy` | paralog-scoring dimension 7, functional redundancy, from a paralog double-knockout screen | download the supplement named in the docstring of `bench/extract/paralog_redundancy_flister2024.py`, then run that script |
| any writable directory, e.g. `data/structures` | `--structures` | dimension 2, structural similarity: AlphaFold models are downloaded here and compared with Foldseek | created on first use; about 70 MB for the benchmark |
| `data/ema/ema_medicines.xlsx` | `--ema` | non-US approval. Without it a drug with no US label stays unresolved, which is not evidence that it is unapproved everywhere | EMA's centralised medicines report, `medicines-output-medicines-report_en.xlsx`, saved under this name |
| `data/benchmark/matrix_baseline.csv` | `bench run --matrix-baseline` | the MATRIX baseline arm of the benchmark | `bench/README.md`, "Refreshing the data" |

Committed and read automatically: the case files in `cases/`, the labeled sets in `bench/`, the TxGNN baseline results in `txgnn/results/` and `txgnn/results-initial/`, and the L1000 gene-tier table in `tahoe_check/`. (L1000 is a large public assay of how drugs change gene expression in cell lines; the table says which genes it measures directly and which it only infers.)

**For contributors: hooks and CI.** Install the git hooks once per clone with `pre-commit install --install-hooks -t pre-commit -t pre-push`. A commit runs formatting and file checks, `cargo fmt --check` and `cargo clippy -D warnings`, and refuses anything under `data/` or `.dr-cache/` and anything that looks like an Anthropic API key; a push also runs `cargo test --workspace`. CI (`.github/workflows/ci.yml`) runs the same checks plus a coverage gate, `cargo llvm-cov --workspace --fail-under-lines 95`, on every pull request and on `main`. Dependabot proposes Cargo and GitHub Actions updates weekly; `txgnn/requirements.txt` is excluded because that environment is pinned.

## Run

Run `dr` from the repository root: the case files and the default cache, `./.dr-cache`, are relative paths.

**First run.** One case end to end, with no data files and no credentials:

```
dr layer3 run cases/cdkl5_n1.yaml
```

It queries the live sources (HGNC, Ensembl, GTEx, Open Targets, PubTator 3, UniProt, SigCom LINCS, OpenFDA), which took about 7 minutes for this case on an empty cache. It prints two lists. **Emitted four-slot candidates** are drugs with all four pieces of evidence; on this case that is allopurinol → CDKL2. **Withheld candidates** each show the evidence that blocked them.

Two terms used in the report. A **paralog** is a related gene in the same genome that may be able to do part of the broken gene's job. A **slot** is one of the four pieces of evidence a candidate needs before it is emitted: why this target (Slot 1), by how much the drug moves it (Slot 2), whether that happens in the right tissue (Slot 3), and whether the drug is safe for this phenotype (Slot 4). A candidate missing any slot is withheld, not down-ranked.

**The cache.** Every external response is saved under `./.dr-cache/<source>/<date>/<hash>.json`, keyed by source, query and date (`--cache` moves it). A re-run on the same day replays the cache and takes seconds; a run on a later day fetches again, because the source may have changed. So two runs are comparable only on the same date.

**A run whose result you intend to quote** needs the data files, because without `--structures` and `--redundancy` paralog dimensions 2 and 7 are unscored and every composite score is a wider interval than it needs to be (`D-028`):

```
dr --structures data/structures \
   --redundancy data/benchmark/flister2024/h1299_paralog_gi.tsv \
   --ema data/ema/ema_medicines.xlsx \
   layer3 run cases/cdkl5_n1.yaml
```

`--structures`, `--redundancy`, `--ema`, `--no-curated`, `--extract`, `--free-copies`, `--cache` and `--format` are global flags and work with every subcommand. Add `--format json` or `--format csv` for machine-readable output. Stop after an earlier layer with `layer1 run` or `layer2 run`. A new case is a YAML file shaped like `cases/adss1.yaml`. `dr <command> --help` describes every option.

**Other things to run.**

Check one drug's label against one disease phenotype:

```
dr layer3 direction Clozapine --disease "CDKL5 epilepsy" --target CDKL5
```

The benchmark. Without `--live` it scores offline and reports every entry as not attempted; with `--live` each runnable entry goes through all three layers first. `bench/labeled_set.yaml` (the default) holds the two hand-verified anchors, and `bench/labeled_set_matrix.yaml` the generated set, which took between 1 h 20 m and 2 h 35 m on an empty cache in recent runs:

```
dr bench run --matrix-baseline data/benchmark/matrix_baseline.csv --live
dr bench run --labeled-set bench/labeled_set_matrix.yaml \
   --matrix-baseline data/benchmark/matrix_baseline.csv --live
```

The blinded arm. Both anchors' key measurements are compiled into the binary, so the default anchor run is handed one of its own answers. `--no-curated` withholds them (`D-044`). Expect it to find less, and say which arm a number came from:

```
dr --no-curated \
   --structures data/structures \
   --redundancy data/benchmark/flister2024/h1299_paralog_gi.tsv \
   bench run --matrix-baseline data/benchmark/matrix_baseline.csv --live
```

Effect-size extraction without a credential or cost (`--dry-run` stops before the model is called). `--free-copies` also reads a paper PubTator has no full text for from an open copy that Europe PMC or Unpaywall lists (`D-064`); it is off by default:

```
dr extract score --dry-run
dr extract probe --chemical nabumetone --gene UTRN --dry-run
DR_UNPAYWALL_EMAIL=you@example.org dr --free-copies extract probe --chemical metformin --gene ADSS2 --dry-run
```

`bench/README.md` explains how to read the benchmark report. `CLAUDE.md` holds the full list of reproduce commands. The pipeline's steps and data sources are drawn in `ARCHITECTURE.md`, "How data flows through the system".

## What exists

- `txgnn/` — completed evaluation of Harvard's TxGNN against both anchor cases. **Do not modify**; pinned to Python 3.10 / torch 1.13 / DGL 0.9.1 against a removed DGL API. Results in `txgnn/results/` and `txgnn/results-initial/`.
- `tahoe_check/` — one-off probes for the open tissue-relevance question. Run on a workstation, not in a sandbox; they need bulk network access.
- `data/` — source documents.

- `crates/` — the platform: seven Rust crates (`core`, `sources`, `layer1`, `layer2`, `layer3`, `bench`, `cli`) building the `dr` binary. Phase 1 (all three layers and the benchmark harness) ships. `CLAUDE.md` describes each crate's current state, and `docs/worklog.md` records what was verified and when.

## The one-sentence version of the design

Separate **which gene to perturb and in which direction** (Layer 1, where paralog scoring lives) from **which approved compound measurably moves it** (Layer 2, where literature and signature engines live), verify adversarially (Layer 3), and refuse to emit a candidate whose four evidence slots are not all filled with a source.
