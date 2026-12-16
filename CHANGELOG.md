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

- **`--exposure`: a drug can now be *reachable*.** With it, `dr` reads the
  peak blood level off the FDA label of each drug a screen tested at
  one stated concentration, and compares the two. If the label's level is at
  or above the tested one and nothing else is missing, the record moves to
  *reachable* and says "blood level only": nothing shows the drug reaches
  that level in the affected tissue, and the label was read by a model whose
  readings are not scored. Nothing checks that the label's dose is an
  ordinary adult oral one. `--format csv` gains an `exposure` column. Off by
  default, needs `--reader claude-code:<model>` with Claude Code signed in, and
  is not yet in the Evidence Console.

### Changed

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
