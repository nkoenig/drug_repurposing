# Changelog

What changed in each release, for the people who use `dr` and the Evidence
Console. Versions follow [semantic versioning](https://semver.org). Below
1.0.0 the command line, the case and input files and the run store may change
in any release; a change that breaks one of them is listed under **Changed**
or **Removed** and raises the middle number.

Every pull request that changes what a user sees adds a line under
**Unreleased**. `docs/releasing.md` says how a release is cut.

## [Unreleased]

### Added

- **A model that runs on your own computer can read the papers.**
  `--reader local:qwen3.8-27b` reads with Qwen3.8-27B, an open model, on this
  computer's graphics card: no account, no key, and no paper leaves the
  machine. The first use downloads the model (16.6 GB) and llama.cpp. It
  needs a graphics card with about 24 GB of memory and takes about a minute
  per piece. On the 40 hand-read rows it scored 91.7% with no false
  positives, against 92.3% for Claude Opus 5.5. It does not read figure
  images yet. The program downloads llama.cpp for Linux only; elsewhere,
  install llama.cpp and name its `llama-server` with `--reader-tool`. The
  Evidence Console offers it under **Models**.
- **A drug can now be *reachable*.** `dr layer3 run` and `bench run --live` read the
  peak blood level off the FDA label of each drug a screen tested at
  one stated concentration, and compares the two. If the label's level is at
  or above the tested one and nothing else is missing, the record moves to
  *reachable* and says "blood level only": nothing shows the drug reaches
  that level in the affected tissue, and the label was read by a model whose
  readings are not scored. Nothing checks that the label's dose is an
  ordinary adult oral one. `--format csv` gains an `exposure` column. On by
  default (`--no-exposure` turns it off). It reads through `--reader`'s signed-in
  tool, or the same model through Claude Code or the Codex CLI when `--reader` is
  reached by API key; where no such tool is installed the run says so and
  looks nothing up. Not yet in the Evidence Console.

### Changed

- **A label is read more strictly, so fewer drugs come out *reachable*.** The
  quoted sentence must be exactly one sentence of the label, and a sentence
  that states two doses or two levels, a quote cut at an abbreviation's full
  stop, and a figure that is really an AUC (`45 ng/mL hr`) are refused. A
  label stating two molecular weights in one clause now gives none. Each of
  these was previously kept and could print a wrong dose or overstate a level
  by a quarter.
- **The score that lets the local model's amounts fill Slot 2 now applies
  only to the llama.cpp build the program downloads**, checked by that file's
  own hash on each run. Another build at the same path reads unscored and
  says so. On macOS and Windows a hand-installed `llama-server` therefore
  reads but fills nothing.
- **A structure comparison says what it was taken over.** A TM-score is
  normalised by the part of the two proteins that lines up, so the summary
  now prints how many residues that was out of each chain, and says "the
  aligned part only" when it is under four fifths. No score changes.
- **Runs report the optional inputs they really used.** The Review step, the
  Inputs tab and the run comparison said "not used" for the built-in paralog
  screen, the EMA download and the two L1000 files; the command printed for
  a run now also turns off what that run had off.
- A paper whose PMC copy could not be read is no longer counted the same as
  one that was read and says nothing, and the "papers match" figure is now
  labelled as Europe PMC's own, because no other index reports one.
- **The model on your own computer is now the default reader.** A run with
  no `--reader` finds papers and has Qwen3.8-27B read them here, and its
  amounts can fill Slot 2 under the gold-set score that ships with the
  program (91.7% over 12 readings, one run). The first run downloads 16.6 GB
  and needs a graphics card with about 24 GB of memory; without one, name
  another reader with `--reader`, or turn reading off with `--no-literature`.
  In the Evidence Console "Read the literature" now starts switched on, with
  this model. `--figures` still reads with Claude and needs
  `--reader anthropic:<model>`.
- **Reading papers and the literature survey are now one step, "read the
  literature".** One switch, `--no-literature`, turns it off; the old
  `--extract`, `--survey` and `--free-copies` switches and their `--no-`
  forms are gone. `--extract-max-statements` is now
  `--literature-max-pieces`, and `--survey-dir`, `--survey-fetch` and
  `--survey-min-papers` are `--literature-dir`, `--literature-fetch` and
  `--literature-min-papers`. `dr literature` no longer takes its own `--dir`.
  A model reads each piece of a paper once and answers both questions: by
  how much a drug changed a target gene, and which drugs improved a model of
  the disease. The two results are still reported apart.
- **Papers are found in six indexes, not one:** Europe PMC, PubMed, PMC,
  PubTator, Crossref and DOAJ. Each paper is listed once.
  `--literature-index` narrows the list.
- **A model's score must be taken again.** The earlier gold-set scores were
  for the old reader. Until the model is scored again (`dr extract score
  --write-trust`), nothing it reads from a paper counts as a measured effect,
  and an old score file is refused. Claude Opus 5.5 through Claude Code
  scored 92.3% on the new reader.
- **A run's papers are read only through a signed-in tool** (Claude Code or
  the Codex CLI; `--reader-tool` names it). An API key no longer reads a
  run's papers or scores a model; `dr extract probe` and `dr extract figures`
  still use one.
- **Evidence Console:** the Evidence step asks once, "Read the literature".
  The Papers screen is gone; a paper's page on the Literature screen now
  shows the amounts read from it, each with Agree and Disagree.

- **Protein structures are always compared, and `--structures` is removed.** The comparison is built in, so the Foldseek program is no longer needed; models are staged in a scratch folder the run removes. Every run now scores paralog dimension 2, so composites differ from runs made without it. Not yet run on Windows. Scores over a shared domain match Foldseek to three decimals; whole-protein scores can differ in the second decimal (`D-090`).
- **Four inputs no longer have to be supplied, and the transfer threshold has
  a default.** The paralog screen (AbbVie 36K) is carried inside the program
  (`--no-redundancy` turns it off). The transfer threshold defaults to 0.05,
  which counts a cancer-line result only when two cell lines agree
  (`--no-transfer-threshold` sets none). The European approvals
  list is downloaded from EMA each day it is used (`--no-ema` turns that
  off; `--ema <file>` still names your own copy), and the two L1000 reference
  files (cell lines and gene index) are carried inside the program. In the
  Evidence Console these are no longer choices on the Evidence step; a file
  of the same kind in your data library can still be picked in their place,
  and the transfer threshold is always shown.

- **Four routes are now on by default** in `dr`: reading papers' full text
  (`--no-extract` turns it off), looking for free copies of papers
  (`--no-free-copies`), the literature survey in `layer3 run` (`--no-survey`)
  and the label blood-level lookup (`--no-exposure`). A plain run now makes
  many model calls and takes much longer; all four `--no-` switches together
  give the run earlier versions made. The Evidence Console is unchanged.

- **A screen measurement that moved the gene the wrong way is now shown, in
  the *rejected* list.** Before, such a row in a supplied screen table was
  dropped without a trace. It appears with its amount and labels, and any
  other row for the same drug and gene carries a caution pointing to it.
- **Every drug record is sorted into one of four lists, and none is withheld.**
  `dr layer3 run` and the Evidence Console's Summary and Candidates tabs
  now show *reachable*, *delivery gap*, *unresolved* and *rejected*. How far
  a drug gets the gene is a reach score, the resulting amount as a fraction
  of normal, and not a pass or fail. Each row gives the amounts, the measurement that is
  missing, and its labels: whether it is an approved drug, what the safety
  check said, where the amount comes from, tissue, and dose basis. A compound that
  is not an approved drug, or whose safety check failed, appears in the lists
  with that label. A run recorded earlier is shown as before. `dr layer3 run
  --format csv` now writes one row per sorted record. The run history,
  comparison, the console's export, the benchmark and the evidence store
  still count reported and withheld.

## [0.2.0] - 2026-12-11

The first tagged release, and the first with binaries to download.

### Added

- **Evidence Console** (`dr-console`), a desktop app for Linux and Windows:
  a run wizard, a history of every recorded run, and a results view with
  seven tabs.
- **Literature survey**: every paper Europe PMC lists for a gene, with the
  text, tables, figures and supplementary sheets of each open-access paper,
  read piece by piece by a signed-in model.
- **Disease-model route**: a run can survey the literature and report drugs
  a paper says improved a model of the disease, apart from the paralog
  route's candidates. It reports nothing until a replication rule is set.
- **Data library**: data files are added once, known by their contents, and
  chosen by role in a run. A table in a layout of its own is read through a
  mapping.
- **Choice of reader model** for papers: Claude, ChatGPT or Gemini over
  their APIs, or Claude Code and the Codex CLI as signed-in tools.
- **Evidence store** (`--store`, `dr store`): every run's reports in one
  SQLite file, queryable by paper, gene and compound.
- Release archives for Linux and Windows holding `dr`, `dr-console` and an
  install script, with SHA-256 checksums.

### Changed

- A survey inside a run has the model read every paper it fetches.
- The accuracy of the model reading survey papers is not measured and does
  not gate the disease-model route.
- Label text quoted from openFDA tables is shown without its HTML tags.

[Unreleased]: https://github.com/nkoenig/drug_repurposing/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/nkoenig/drug_repurposing/releases/tag/v0.2.0
