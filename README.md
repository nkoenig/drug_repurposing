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

Two terms used throughout. A **paralog** is a related gene in the same genome that may be able to do part of the broken gene's job. A **slot** is one of the four pieces of evidence a candidate needs before it is emitted: why this target, by how much the drug moves it, whether that happens in the right tissue, and whether the drug is safe for this phenotype. A candidate missing any slot is withheld, not down-ranked.

Everything runs from one Rust binary, `dr`. Prerequisites:

| What | Needed for | Notes |
|---|---|---|
| Rust 1.85 or newer | everything | the workspace uses edition 2024 (`Cargo.toml`) |
| Network access | any run not already in the cache | live sources: HGNC, Ensembl, GTEx, Open Targets, PubTator 3, UniProt, AlphaFold, SigCom LINCS, OpenFDA; under `--free-copies` also Europe PMC, Unpaywall and the hosts their PDF links point to |
| `foldseek` on `PATH` | structural similarity, one of the seven paralog-scoring dimensions, under `--structures` | Without it that dimension reports unscored rather than guessing. Install from <https://github.com/steineggerlab/foldseek> |
| `pdftotext` at `/usr/bin/pdftotext` | `--free-copies` | Poppler's converter (`poppler-utils` on Debian and Ubuntu). Without it every free copy reports as unreadable |
| `ANTHROPIC_API_KEY` in the environment | `--extract`, and `dr extract score` without `--dry-run` | the only credential, read from the environment and nowhere else. Without it these paths serve cached readings only |
| `DR_UNPAYWALL_EMAIL` in the environment | `--free-copies` | the contact address Unpaywall requires. Sent to Unpaywall only, and kept out of the cache, logs and errors. Without it only Europe PMC is asked, and the run says so |
| Python 3 with `duckdb` or `openpyxl` | regenerating files under `data/benchmark/` | data preparation only; no Python runs inside the pipeline |

Build and test from the repo root:

```
cargo build -p dr-cli      # binary at target/debug/dr
cargo test --workspace     # 885 pass, 7 ignored
```

The 7 ignored tests read the EMA register (below) and run with `cargo test --workspace -- --ignored` once it is in place.

**Hooks and CI.** Install the git hooks once per clone with `pre-commit install --install-hooks -t pre-commit -t pre-push`. A commit runs formatting and file checks, `cargo fmt --check` and `cargo clippy -D warnings`, and refuses anything under `data/` or `.dr-cache/` and anything that looks like an Anthropic API key; a push also runs `cargo test --workspace`. CI (`.github/workflows/ci.yml`) runs the same checks plus a coverage gate, `cargo llvm-cov --workspace --fail-under-lines 95`, on every pull request and on `main`. Dependabot proposes Cargo and GitHub Actions updates weekly; `txgnn/requirements.txt` is excluded because that environment is pinned.

### Data files

A case runs with none of these. Each one fills in something that otherwise reports as unscored or unresolved. Everything under `data/` is gitignored.

| File | Flag | What it adds | How to get it |
|---|---|---|---|
| `data/benchmark/flister2024/h1299_paralog_gi.tsv` | `--redundancy` | paralog-scoring dimension 7, functional redundancy, from a paralog double-knockout screen | download the supplement named in the docstring of `bench/extract/paralog_redundancy_flister2024.py`, then run that script |
| any writable directory, e.g. `/tmp/dr-structures` | `--structures` | dimension 2, structural similarity: AlphaFold models are downloaded here and compared with Foldseek | created on first use |
| `data/ema/ema_medicines.xlsx` | `--ema` | non-US approval. Without it a drug with no US label stays unresolved, which is not evidence that it is unapproved everywhere | EMA's centralised medicines report, `medicines-output-medicines-report_en.xlsx`, saved under this name |
| `data/benchmark/matrix_baseline.csv` | `bench run --matrix-baseline` | the MATRIX baseline arm of the benchmark | `bench/README.md`, "Refreshing the data" |

Committed and read automatically: the case files in `cases/`, the labeled sets in `bench/`, the TxGNN baseline results in `txgnn/results/` and `txgnn/results-initial/`, and the L1000 gene-tier table in `tahoe_check/`. (L1000 is a large public assay of how drugs change gene expression in cell lines; the table says which genes it measures directly and which it only infers.)

**The cache.** Every external response is saved under `./.dr-cache/<source>/<date>/<hash>.json` (`--cache` moves it), keyed by source, query and date. A re-run on the same day replays the cache; a run on a later day fetches again, because the source may have changed. The directory is created on first use.

## Run

`--structures`, `--redundancy`, `--ema`, `--no-curated`, `--extract`, `--free-copies`, `--cache` and `--format` are global flags and reach every subcommand. `--free-copies` reads a paper PubTator has no full text for from an open copy that Europe PMC or Unpaywall lists (`D-058`); it is off by default, and takes effect under `--extract` and in `dr extract probe`. **Pass `--structures` and `--redundancy` to any run whose result you intend to quote.** Without them dimensions 2 and 7 are unscored, so every composite score is a wider interval than it needs to be (`D-028`).

One case, end to end (Layer 1 target selection, Layer 2 compound selection, Layer 3 verification):

```
cargo run -p dr-cli -- \
    --structures /tmp/dr-structures \
    --redundancy data/benchmark/flister2024/h1299_paralog_gi.tsv \
    --ema data/ema/ema_medicines.xlsx \
    layer3 run cases/cdkl5_n1.yaml
```

The report lists emitted candidates, withheld candidates with the slot that blocked each, and proposed screens. Stop after an earlier layer with `layer1 run` or `layer2 run`; add `--format json` or `--format csv` for machine-readable output. A new case is a YAML file shaped like `cases/adss1.yaml`.

Check one drug's label against one disease phenotype:

```
cargo run -p dr-cli -- layer3 direction Clozapine --disease "CDKL5 epilepsy" --target CDKL5
```

The benchmark. Without `--live` it scores offline and reports every entry as not attempted; with `--live` each runnable entry goes through all three layers first. `bench/labeled_set.yaml` (the default) holds the two hand-verified anchors and `bench/labeled_set_matrix.yaml` the generated set.

```
cargo run -p dr-cli -- bench run --matrix-baseline data/benchmark/matrix_baseline.csv --live
cargo run -p dr-cli -- bench run --labeled-set bench/labeled_set_matrix.yaml \
    --matrix-baseline data/benchmark/matrix_baseline.csv --live
```

The blinded arm. Both anchors' key measurements are compiled into the binary, so the default anchor run is handed one of its own answers. `--no-curated` withholds them (`D-044`). Expect it to find less, and say which arm a number came from:

```
cargo run -p dr-cli -- --no-curated \
    --structures /tmp/dr-structures \
    --redundancy data/benchmark/flister2024/h1299_paralog_gi.tsv \
    bench run --matrix-baseline data/benchmark/matrix_baseline.csv --live
```

Effect-size extraction without a credential or cost (`--dry-run` stops before the model is called):

```
cargo run -p dr-cli -- extract score --dry-run
cargo run -p dr-cli -- extract probe --chemical nabumetone --gene UTRN --dry-run
DR_UNPAYWALL_EMAIL=you@example.org cargo run -p dr-cli -- --free-copies extract probe --chemical metformin --gene ADSS2 --dry-run
```

`bench/README.md` explains how to read the benchmark report. `CLAUDE.md` holds the full list of reproduce commands. The pipeline's steps and data sources are drawn in `ARCHITECTURE.md`, "How data flows through the system".

## What exists

- `txgnn/` — completed evaluation of Harvard's TxGNN against both anchor cases. **Do not modify**; pinned to Python 3.10 / torch 1.13 / DGL 0.9.1 against a removed DGL API. Results in `txgnn/results/` and `txgnn/results-initial/`.
- `tahoe_check/` — one-off probes for the open tissue-relevance question. Run on a workstation, not in a sandbox; they need bulk network access.
- `data/` — source documents.

- `crates/` — the platform: seven Rust crates (`core`, `sources`, `layer1`, `layer2`, `layer3`, `bench`, `cli`) building the `dr` binary. Phase 1 (all three layers and the benchmark harness) ships. `CLAUDE.md` describes each crate's current state, and `docs/worklog.md` records what was verified and when.

## The one-sentence version of the design

Separate **which gene to perturb and in which direction** (Layer 1, where paralog scoring lives) from **which approved compound measurably moves it** (Layer 2, where literature and signature engines live), verify adversarially (Layer 3), and refuse to emit a candidate whose four evidence slots are not all filled with a source.
