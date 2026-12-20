# Changelog

What changed in each release, for the people who use `dr` and the Evidence
Console. Versions follow [semantic versioning](https://semver.org). Below
1.0.0 the command line, the case and input files and the run store may change
in any release; a change that breaks one of them is listed under **Changed**
or **Removed** and raises the middle number.

Every pull request that changes what a user sees adds a line under
**Unreleased**. `docs/releasing.md` says how a release is cut.

## [Unreleased]

### Changed

- **A run's result now starts with a sentence saying what it found.** Both
  `dr layer3 run` and the Evidence Console used to lead with four counts --
  "0 reachable, 0 delivery gap, 37 unresolved, 0 rejected" -- which say
  nothing to anyone who has not read this project's own vocabulary. The
  result is now stated first, in one or two sentences, naming the drugs when
  there are any and saying plainly that nothing can be recommended when there
  are not, followed by one line on what to do next.
- **The four groups are named in words.** "Worth trying next", "needs more
  than a drug can deliver", "cannot be judged yet" and "ruled out", wherever
  a person reads them, with a sentence under each saying what being in it
  claims. The old words are still what a report, a CSV and the run store
  carry, so nothing already recorded changes.
- **A count now says how many drugs as well as how many pairings.** A count
  was always of one compound paired with one gene, so one drug could be
  counted several times; the number of distinct approved drugs is now printed
  beside it.

### Added

- **Every figure on a results screen has a "?" that explains it.** Eight new
  explanations in the Evidence Console: one per group, plus what the groups
  are counted over, what the "what is missing" table means, what the labels
  on a row claim, and what the four-slot check is. A results explanation is
  headed "How to read it" rather than "How to choose".

- **The Evidence Console's "Read the literature" help explains each of that
  card's settings.** Its "?" now has a section per setting -- papers on the
  gene read whole, pieces per paper for a drug and a target, and papers that
  must report an improvement -- saying what each one does, what raising it
  costs and what it is set to begin with. The last of those three has no
  sensible default and starts at 0, meaning not set, and the help now says so
  plainly: at 0 the disease-model route reads papers and lists no result.

### Fixed

- **The console no longer says Slot 2 can come from the hand-entered
  measurements when the literature is not read.** No run has read them since
  0.3.0; with reading off, Slot 2 comes from a direct screen measurement only.

## [0.3.0] - 2026-12-18

### Added

- **A model that runs on your own computer can read the papers.**
  `--reader local:qwen3.8-27b` reads with Qwen3.8-27B, an open model, on this
  computer's graphics card: no account, no key, and no paper leaves the
  machine. The first use downloads the model (16.6 GB) and llama.cpp. It
  needs a graphics card with about 24 GB of memory and takes about a minute
  per piece. On the 40 hand-read rows it scored 91.7% with no false
  positives, against 92.3% for Claude Opus 5.5. It does not read figure
  images yet. The program downloads llama.cpp for Linux only; elsewhere,
  install llama.cpp and name its `llama-server` with `--reader-tool`. It is
  the reader a run uses unless `--reader` names another, and the only one the
  Evidence Console uses.
- **A drug can now be *reachable*.** `dr layer3 run` and `bench run --live` read the
  peak blood level off the FDA label of each drug a screen tested at
  one stated concentration, and compares the two. If the label's level is at
  or above the tested one and nothing else is missing, the record moves to
  *reachable* and says "blood level only": nothing shows the drug reaches
  that level in the affected tissue, and the label was read by a model whose
  readings are not scored. Nothing checks that the label's dose is an
  ordinary adult oral one. `--format csv` gains an `exposure` column. On by
  default (`--no-exposure` turns it off). The label is read by whichever
  reader the run uses -- by default the model on your own computer, so this
  needs no account; with `--reader` naming a model reached by API key, it is
  read through Claude Code or the Codex CLI instead. Where no reader is
  available the run says so and looks nothing up. **The Evidence Console
  never looks a blood level up**, so a run started from the console has an
  empty *reachable* list whatever its evidence; those records are
  *unresolved* instead.

### Changed

- **Every run is now a blind test, and the choice is gone.** A run no longer
  holds the measurements this project typed in by hand -- the Rarebase
  allopurinol result for CDKL2 and the two ADSS2 paper readings. They were the
  answer for the two anchor cases, so a run that used them could not show that
  the method finds anything. The Evidence step's "Use all evidence we hold"
  toggle and the `--no-curated` option are both removed, every run says on
  startup that the measurements are withheld, and a drug's effect size must
  now come from a paper the program read or from a measurements file you give
  it. Expect both anchor cases to abstain where they used to name a drug;
  what they are missing is the measurement, not the software. The file itself
  still ships and is listed on the Data screen, marked as read by no run. A
  run recorded earlier that did hold them is now flagged in the history with
  "HAND-ENTERED ANSWERS HELD".
- **Reading PDFs needs nothing installed.** Free copies that arrive as a PDF
  are now read inside the program, so poppler-utils (`pdftotext`) is no
  longer needed and a machine without it reads papers instead of reporting
  every PDF copy unreadable. The text is not identical to what Poppler gave:
  measured against it on four open-access articles, 99.0-99.7% of word
  occurrences agree and every figure legend and table survives, but blocks
  can come out in a different order and a word broken across a line stays two
  words. A PDF copy already cached is served unchanged. Showing a model a
  figure still needs `pdftoppm` installed, and a run says which tool is
  missing.
- **Which project folder** is what the console's first screen now asks, in
  place of "Where is the data?", and it no longer lists what this machine can
  do. The folder holds the cache, the run store and typed-in cases; data
  files live wherever you keep them and are added under **Data**.
- **The Evidence Console always reads papers with the model on your own
  computer, and no longer asks you to pick one.** The "Read the literature"
  step names the model and nothing else; a model picked under Models before
  this (Claude Code, say) is no longer the one that reads, and repeating an
  older run reads with the local model too. Models is still where you sign
  in, score a model on the gold set, and choose the model that proposes a
  mapping for a data table. To read with another model, use the command
  line's `--reader`. The step no longer names the model or shows its
  gold-set score; it warns, in words, only when amounts read from papers
  will not count as evidence.
- **The Evidence step is shorter.** "Your own compound measurements" is gone
  from it -- add a measurement file under Data and give it to a run with
  `--source`; a repeated run keeps the ones it was given, and the Review step
  lists them. The explanations of what reading the literature does, what a
  reading is worth and where it runs have moved into that card's "?". The
  "Built in" card is gone too -- those four files are built in or downloaded
  either way, and the Review step names each dataset -- and **Transfer
  threshold** has moved to **Scoring**. If a run you repeat names a file for
  one of those inputs and the file has moved, a row appears with a button
  that puts the run back on the program's own copy.
- **What a control means is in its "?", not beside it.** The notes under the
  weights choice and the transfer threshold have moved into those two help
  topics.
- **The two either-or choices in the Evidence step are switches.** Use all
  evidence or run a blind test, and designed weights or a weight file, are
  each one switch with both options named either side of it.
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

[Unreleased]: https://github.com/nkoenig/drug_repurposing/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/nkoenig/drug_repurposing/releases/tag/v0.3.0
[0.2.0]: https://github.com/nkoenig/drug_repurposing/releases/tag/v0.2.0
