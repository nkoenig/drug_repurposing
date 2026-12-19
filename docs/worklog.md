# Worklog

What was actually done, when, and — importantly — what was *not* verified. Newest first.

Entries record outcomes and their evidence status, not effort. If something was asserted but not checked, it says so; a later session should be able to tell at a glance which claims here are safe to build on.

---

## 2026-12-19 (latest) — A result says what it found before it counts anything (`D-100`)

The human, reading a real run: *"The results that come out of a run are not
intuitive at all... Things like '0 reachable, 0 delivery gap, 37 unresolved
and 0 rejected' are completely unintuitive and meaningless."*

Done: `OutcomeLists::plain` in `dr_core::outcome` states a run's result in one
or two sentences, naming the drugs when any are worth trying and saying
plainly that none can be recommended when they are not, plus one line on what
to do next. It lives beside `sort` rather than in a renderer so `dr` and the
console say the same thing and so the claim is testable without drawing
anything. `OutcomeList::plain_label` and `plain_meaning` name the four groups
in English; `label()` stays the stored word, because renaming that orphans
every record already written. Eight help topics cover the figures on a result
screen, and `help::Kind` heads a result's bullets "How to read it" instead of
"How to choose".

`sort` is untouched, so no record moved between groups and no figure in any
report changed. Nothing was removed from the screen; the counts, the tally and
the per-row labels sit below the statement instead of in front of it.

**Verified:** a jargon test asserts no sentence these produce contains "slot",
"reachable", "unresolved", "delivery gap", "rejected", "provenance",
"invariant", a layer number or a `D-`/`OQ-` identifier — it passed first run,
so the wording was already clean rather than cleaned to fit. A console test
opens all eight topics and asserts each draws its title under "How to read
it" and never "How to choose", and that each group's "?" is about that group.
The sorted-run test now asserts the result names the drug. fmt and clippy
clean, `cargo test --workspace` 102 suites with no failures.

**Not verified:** the coverage gate, which is **failing** at 94.91% of lines
against a bar of 95% and was already failing before this change (see below).
How any of it looks on screen — no screenshot, console not launched. And whether a reader finds the new wording clear, which only a
person reading it can tell; this is a first attempt at the words, not a
measured one.

---

## 2026-12-19 — The literature help explains its own settings

The human: *"The 'Read the literature' help modal should have a short section
on each of the parameters."*

Done: `Topic` carries `settings`, a name and an explanation per setting, drawn
in the modal under "The settings". `Help::PaperReading` fills it for the
card's three numbers — papers on the gene read whole (1–200, 20 to begin
with), pieces per paper for a drug and a target (1–10, 3), and papers that
must report an improvement (0–10, 0 meaning not set). Each says what the
setting governs, what raising it costs in model calls, and which route it
feeds; the third says that at 0 the disease-model route reads papers and lists
nothing, and that the number is the team's call because it is the whole of
that route's evidence bar. The "two counts cap the work" bullet under *How to
choose* became the comparability warning instead, since the sections now carry
the counts.

Found while reading the card: its "if not used" line still said Slot 2 would
come from "the hand-entered measurements and direct screens". No run has read
the hand-entered measurements since `D-099`. Corrected to the direct screen
alone.

**Correction:** this entry and the one above it first said the coverage gate
passed. It does not and did not: the command being run was
`cargo llvm-cov ... | tail -3; echo $?`, which reports the exit code of `tail`
rather than of the gate. Measured properly, line coverage is **94.91%**
against a bar of 95%. CI reports 94.94% and has failed this job on every
`main` commit since `D-099`'s pull request; the last green coverage job on
`main` is `3caa5aa`, so `D-099` took it under and the faulty check is why no
session noticed.

**Verified:** the new test is two halves, because either alone passes while
the text drifts. The harness half asserts each setting's name is drawn on the
step and its explanation is *not* (it belongs in the modal, `D-097`), then
opens the modal and asserts each section renders. The source half reads the
card's own `DragValue` labels out of `literature_card` and asserts the topic
covers every one — **proved by planting a fourth, undocumented setting, which
failed naming it**, then restoring the file (`git diff` clean). fmt and clippy
clean, `cargo test --workspace` 102 suites with no failures, coverage gate
exit 0.

**Not verified:** how the sections look on screen. This is a layout change in
a modal and no screenshot was taken.

---

## 2026-12-18 — A run never holds its own answer (`D-099`)

The human: *"We should always run blind. I don't think it makes sense to use
the desired result as input into the model."* Then: *"Yes, drop the evidence
toggle and make it only blind."*

Done: `--no-curated` and the console's "Use all evidence we hold" toggle are
gone, `CuratedEvidence` and `EvidenceArm` are deleted, `ScreenLibrary::for_run`
is gone, and Engine L's hand-entered-reading branch is deleted. Slot 2 is
filled by a verified reading, a figure reading, or nothing. The shipped
`project.yaml` is kept as this project's record and read by no run, guarded by
a source scan. `Arm::Curated` is kept so a store written earlier still reads,
and the history badge is inverted: "retrieval only" is neutral, "HAND-ENTERED
ANSWERS HELD" is the warning.

**An adversarial review of this change found six defects and all are fixed.**
Worth naming because two of them were in the guard itself, and a guard that
passes vacuously is indistinguishable from one that finds nothing wrong:

1. **The source scan was vacuous over the file that matters most.** Its
   test-module exemption treated any line after a `#[cfg(test)]` as exempt, and
   `crates/layer2/src/lib.rs:32` is a bare `#[cfg(test)] mod test_support;`
   *declaration* -- so the whole crate root, where `run_for_target` lives, was
   exempt from line 32 down. The exemption now counts braces, and the detector
   is self-tested on that exact shape.
2. **The scan could read zero files and pass.** It used paths relative to the
   test's working directory and a `walk` that returns empty on error. It now
   resolves from `CARGO_MANIFEST_DIR`, asserts the directories exist and that
   it read more than 40 files, and asserts two-sided: the symbols must still
   occur *somewhere* in the tree, so stale patterns cannot read as a clean
   result. Checked by planting a call in `crates/bench/src/lib.rs` and
   confirming the scan fails on it.
3. **The scan missed `bench/src`.** Six crates depend on `dr_layer2` and five
   were scanned; a readmission in `bench` would move a recall figure, which is
   the most damaging place for one. All six are scanned now.
4. **`Resolved.arm` was dead and duplicated `record.rs`.** Nothing read it and
   both hard-coded `Arm::Blinded` -- `D-042`'s one-bit-written-twice. Deleted;
   `Recording::begin` is the one writer, asserted by a new test that reads the
   arm back out of a real store.
5. **The stderr note printed for commands that score nothing** -- `dr store`,
   `dr data`, `dr rank`. Gated to Layer 2 / Layer 3 / bench like the three
   provenance lines above it, and checked by running both.
6. **A mangled `--help` string.** An earlier edit left `--screens` reading
   "These are read" followed by a new sentence, and the new sentence claimed
   `--screens` was the *only* route when `--source` with a
   compound-measurements entry is a second one. Rewritten and checked against
   rendered `--help`.

Also added rather than fixed: a test that a spec recorded **before** `D-099`
still reads back (the console offers to repeat any recorded run, and a spec
that stopped parsing would make every earlier run unrepeatable while looking
like a corrupt store), and a line on the console's Review step saying the
measurements are never used -- the command line said so on stderr and the
console said nothing, which is the two-entry-point drift `D-080` exists to
prevent.

**Verified.** 102 test suites pass; clippy clean under `-D warnings`; fmt
clean; the 95% line-coverage gate passes. `run_for_target` against the cached
ADSS2 responses reports **0** Slot 2 effects where it reported 2, with both
compounds still surfaced as literature hits and the isoform unresolved -- the
isoform note travelled with the hand-entered reading. The escape hatch is
tested end to end: two `--screens` files give a run two screen entries and the
project's own none.

**Not verified.** No live run. Both anchors' and the generated set's figures
under this build are unmeasured: the cost quoted in `D-099` comes from that
unit test and from `D-044`'s earlier `--no-curated` arm, not from a run made
today. The console has not been launched; Windows is CI's job. Coverage was
not re-run.

---

## 2026-12-18 — Reading a PDF moved into the program, and step 1 stopped calling itself the data (`D-098`)

The human: "pdftotext should be built into the application, not a system
dependency." Done: `PdfToText` reads with `pdf-extract` (MIT, pure Rust over
`lopdf`) instead of running `/usr/bin/pdftotext`; it lost `binary` and
`is_available()`, and `PdfError::Unreadable` is the new state for a PDF this
program cannot parse.

**Verified.** 102 test suites and clippy clean under `-D warnings`.
`bench/extract/pdf_text_agreement.py` against Poppler on four open-access
articles: word occurrences agreeing **0.9900-0.9973**, word sequence
**0.7118-0.8148**, every figure legend and table present in both. The low
figure is reading order (blocks reordered, `dose-response` left as two tokens,
`99 th` split) and not lost text; the probe prints both so the two cannot be
confused. Reproduce with `cargo build --release -p dr-sources --example
pdftext` and `DR_PDF_PROBE=...`.

**Found and fixed on the way.** The page renderer returned from a timeout
relying on `kill_on_drop`, so `render` could return with `pdftoppm` still
running. It now kills and waits and drains the error stream as it is written;
the new test failed before the fix.

**Tests stopped being skippable.** `tests/fixtures/bin/fake-pdftotext` and
`DR_SKIP_PDFTOTEXT` meant the conversion was never exercised on a machine
without Poppler. Both are gone; `pdftotext::tiny_pdf` builds a real valid PDF
and every test reads one. `fake-pdftotext` and `fake-missing-interpreter` are
now unreferenced files on disk.

**Not verified.** A real scanned PDF (only a page with no text); no benchmark
or anchor re-measured through the new reader, so no figure in `CLAUDE.md`
changed; the console not launched; Windows not run.

**Also, in the console's step 1.** The headline is "Which project folder?"
rather than "Where is the data?", which was wrong twice over -- data files are
in the data library and the folder holds the cache, the store and typed-in
cases. The "What this machine can do" card is gone with it (the human's call),
and `WorkspaceCheck::capabilities` and `Capability` with it, since one of its
two rows was the pdftotext check this change deleted.

**Still a system dependency: `pdftoppm`.** Rendering a page to an image is not
text extraction; the alternatives are a C++ library (pdfium) or an AGPL one
(MuPDF), and nothing was decided. Where it is absent the figure route reports
the page unavailable, and `ToolMissing` now names the tool.

## 2026-12-18 — The console reads with the model on this computer, and the choice is gone (`D-096`)

The human restarted the app and still saw Claude named in Evidence -> "Read the
literature". Cause: `D-094` made the local model the default *where none was
chosen*, and the chosen model is saved in the console's config, so anyone who
had picked Claude Code before kept it.

Done: the wizard's reader is `ReaderModel::default_reader()`, always -- a fresh
step, a repeated run, and whatever `config.reader` holds. The Evidence step
names it ("Read by: local:qwen3.8-27b, on this computer") and has no Model row,
no "Models..." button and no account line; the gold-set score row stays. The
only gate left is that the model cannot run here. The Models screen keeps
sign-in, scoring and the Data screen's proposer, and its wording no longer
claims to choose the reader. `Help::ReaderModel` rewritten.

Verified: `cargo test --workspace` (1,318 + the reworked console tests) and
`cargo clippy --workspace --all-targets -- -D warnings` both clean. Four console
tests that encoded the old choice were re-aimed, one renamed.

Then, the same day and on the human's word, the Evidence step was cut back
further (`D-097`): the model's name and gold-set score, the "Your own compound
measurements" card, the "Built in" card and four paragraphs of explanation are
gone; **Transfer threshold** moved to **Scoring**; what the run does with
papers and what a reading is worth moved into the card's "?", with a test
asserting each sentence is in that topic rather than merely deleted; and
`InputSpec::instead_of_a_file` now names each built-in dataset, since the
Review step is the only place left that says which one a run read. Removing
the "Built in" card took away the only way out of a repeated run whose named
file has moved, so one row comes back for exactly that case, with a button
that restores the built-in copy -- found by reading the rendered step, not by
a failing test. The two either-or choices are now `widgets::toggle`
switches.

**Not verified:** the console was not launched. The screenshot test renders the
Evidence step above this card, so no screenshot shows the new row; the text is
asserted through the egui harness instead. Not committed at time of writing.

## 2026-12-18 — Four reviews of PR 62, and what each check actually checked (`D-095`)

**Done.** Fixed what an adversarial review of the whole of PR 62 found — my own read plus four independent readers, one per part of the diff. The label checks kept three readings that put a wrong figure or a wrong dose on a `reachable` record (a run-on second sentence, a quote cut at an abbreviation's full stop, two doses in one sentence, a clause stating two molecular weights, an AUC written with a space). The shipped gold-set score was pinned to a **file name**: the unpacked `llama-server` was never hashed, so any llama.cpp at that path read under 91.7%, on any computer — `EngineSpec::server_sha256` and `engine_is_the_pinned_build()` now pin it, and the score is dropped with a note saying why. Dimension 2's coverage was computed and discarded, so a pair sharing half its length read 1.000 with nothing saying so. One non-finite coordinate hung a run for ever. Three console readers said "not used" for inputs every run uses, and the run comparison called a pre-`D-089` run "Same optional inputs". A failed PMC fetch counted as a paper read. `merge` was not transitive, so one paper could stay two rows. Full list, with what was left, in `D-095`.

**Verified.** 1,318 tests pass; clippy clean under `-D warnings`; the 95% coverage gate passes. Each of the label failures and the half-coverage structure score was reproduced before the fix and is now a test. **The Windows CI job was red on this branch** — a test I added during the previous review used a `cfg(unix)` helper without the gate — and is fixed.

**Not verified.** No run of the pipeline since these changes: no anchor run, no benchmark, the console not launched, Windows and macOS not run. The coverage figure a human might plan on (`D-087`'s 15%) comes from a probe that models none of these refusals, so it reads high; the probe's two-weight bug is fixed but the figure has not been re-measured. The score's remaining mismatch with the route — it is per-row-span precision, taken on a differently built question — is recorded, not closed.

## 2026-12-17 — The local model is the default reader and its score ships (`D-094`)

**Done.** `--reader` defaults to `local:qwen3.8-27b`; `ReadingTrust::shipped` gives it the gold-set score kept in `crates/layer2/trust/`; the console defaults to it and to reading. `dr extract probe` takes `--reader-tool`. A test that ran `extract probe` with the default reader started the real model once and left it running; it was stopped, and the probe now runs no engine a test did not name.

**Verified.** Clippy clean. 1,312 tests pass after the review fixes, coverage gate passes. `dr layer3 run cases/adss1.yaml` with no reader flag, once, on this machine (RTX 5090): exit 0 in 32 min 34 s; 76 papers listed, 22 fetched, 22 read by `local:qwen3.8-27b` under the shipped score; 5 amounts read; 14 of the 22 papers had figure pieces the model could not be shown; 0 reachable; no model process left running afterwards.

**Reviewed and fixed.** An adversarial review found the shipped score's fingerprint did not cover the model's settings, another engine named with `--reader-tool` read under the shipped score and shared its cache, the default printed "papers read by" on computers with no engine, a slow computer waited ten minutes on every piece, the label lookup ignored `--reader-tool`, and the console's scoring passed the local model no engine. All fixed; the list and what was left is in `D-094`. The shipped score was re-written from the same cached readings.

**Not verified.** See `D-094`.

## 2026-12-17 — An open model on this computer reads the literature (`D-093`)

**Done.** `dr_sources::local_model`: Qwen3.8-27B (4-bit) run by a pinned llama.cpp the program downloads, checks, starts and stops. `Provider::Local`, `--reader local:qwen3.8-27b`. Console: offered under Models with no sign-in.

**Verified.** Clippy clean. 1,305 tests pass, coverage gate passes. Gold set through the program itself, one run: 91.7% over 12 proposals, 0 false positives, 40 of 40 attempted; row 24 needs a person. The server was gone and the graphics card free after the command ended. Trials before building: Gemma 4 31B 75.0% with 1 false positive; Qwen with thinking capped at 512, 1 false positive; thinking off, 88.9%.

**Not verified.** See `D-093`. The trust file is in session scratch and is not installed anywhere.

## 2026-12-17 — Paper reading and the survey are one step, over six indexes (`D-092`)

**Done.** One reader (`dr_survey::read`) answers both questions from one reading of a piece; Engine L and the survey both use it. One switch, `--no-literature`. Paper lists come from Europe PMC, PubMed, PMC, PubTator, Crossref and DOAJ (`dr_sources::paper_lists`). `dr extract score` scores the merged reader. The console has one "Read the literature" card and no Papers screen; `crates/console/src/papers.rs` is no longer part of the program and its file is still on disk.

**Verified.** Clippy clean under `-D warnings`. Tests: see the count in `CLAUDE.md`. Live once: `dr literature search CDKL5 --disease "CDKL5 deficiency disorder" --limit 60` returned one merged list with PMID, DOI-only and preprint rows.

Gold set, one run: `claude-code:claude-opus-5-5` 92.3% over 13 proposals, 0 false positives, 40 of 40 attempted; row 24 needs a person (gold 2.0x, read 1.7x). Coverage 95.00%, at the gate with no margin.

**Not verified.** No case has been run live with the step on. Benchmark, console launched, Windows. Before the tests were given a stand-in tool, two test runs asked this machine's real Claude Code a few questions.

## 2026-12-17 — `--structures` is removed; structures are always compared (`D-091`)

**Done.** The option is gone from `dr` and the console. A run stages models in a scratch folder it removes.

**Verified.** Clippy clean; the whole suite passes. Live: a default `layer1 run` on CDKL5 scores 26 structure pairs; `--structures` is rejected as unknown.

**Not verified.** Benchmark under the new default, cold-cache duration, console launched, coverage.

## 2026-12-17 — Structure comparison is built in (`D-090`)

**Done.** `crates/sources/src/tm_align.rs`: TM-align in Rust. Layer 1's dimension 2 calls it; the Foldseek binary is no longer needed and is kept as a cross-check. The console no longer blocks protein structures on a missing Foldseek.

**Verified.** Clippy clean; the whole suite passes (count in `CLAUDE.md`). Against Foldseek on real AlphaFold models: 153 of 156 domain pairs within 0.001 (largest 0.0012). The CDKL5 Layer 1 run reproduces 0.980 / 0.960 / 0.959 for CDKL1 / CDKL3 / CDKL2.

**Not verified.** Whole-protein pairs agree less well (table in `D-090`). No benchmark re-run, console not launched, coverage not re-measured.

## 2026-12-17 — EMA's report is downloaded and two L1000 files are built in (`D-089`)

**Done.** `dr_sources::ema::download`, `CellLineRegister::built_in`, `L1000Index::built_in`, `Resolved::load_fetching`; the console's Evidence step lists the three under "Built in" and asks nothing about them.

**Verified.** Clippy clean under `-D warnings`; the whole suite passes (count in `CLAUDE.md`). Live once: `dr layer3 direction` downloaded EMA's report (2,329 human products, 1,575 authorised, generated 2026-12-17) and read both built-in files (98 cell lines, 70 tumour).

**Not verified.** No full run; the console was not launched; GEO's redistribution terms.

---

## 2026-12-16 — Four routes are on by default (`D-088`)

**Done.** `dr` reads papers, looks for free copies, surveys the literature in `layer3 run` and looks up label blood levels unless told not to; `--no-extract`, `--no-free-copies`, `--no-survey` and `--no-exposure` turn each off. The survey and the label lookup fall back from an API reader to the same model's signed-in tool, and go without when none is installed. The command-line tests pass all four `--no-` switches so they never run the machine's real tool.

**Verified.** Clippy clean under `-D warnings`; the whole suite passes (count in `CLAUDE.md`).

**Not verified.** No default run was made: its duration, its number of model calls and its output are unmeasured.

---

## 2026-12-12 — A label's peak blood level makes a record reachable; wrong-direction screen rows are rejected (`D-087`, `D-086`, closing `OQ-43`)

**Done.** The human ruled that a blood level at or above the tested concentration is enough. `dr_core::exposure` compares two concentrations; `dr_sources::label_peak` has a signed-in model propose the label's peak and checks it against the label's text; `dr_layer3::exposure` looks one up per compound with a screen measurement at one stated concentration; `sort` is the only code that produces `DoseBasis::ApprovedHuman`. It is on by default since 2026-12-16 (the human's ruling); `--no-exposure` turns it off, and a machine with no signed-in tool looks nothing up and says so. Separately, Engine S keeps a screen row that measured the target moving against the route, and Layer 3 sorts it as `rejected`.

**Reviewed adversarially and corrected the same day.** Two independent reviews found: `check` accepted the metabolite's level, the dose's own number, a percentage, the top of a range and a unit found only inside a word; a protein's weight with a thousands separator or in kilodaltons read as a small molecule's; a peak read off another product's label; two mass figures reported as needing a weight; the CSV without the exposure; an opposing row rejected on a measurand that could not have counted for it, and invisible from the same compound's other records; coverage figures from an unrecorded pass that did not match what the code does; and stale text. All are fixed, each with a test, and the figures now come from `bench/extract/label_peak_coverage.py`.

**Reviewed a second time on 2026-12-16 and corrected.** `check` took any fragment the reader quoted, so a quote cut to one figure or cut inside a number passed, as did a dose that was any text in the quote, an AUC, a trough, a length, a bound, a spread and a sentence about a metabolite alone; equal levels in two units read as below in about a fifth of cases; the weight reader could take one of two weights; and a compound no label matched could be reachable by the rule alone. `check` now takes one whole sentence that says peak or maximum and names the drug, the comparison allows for rounding, the weight reader reads the clause after its phrase, and `sort` requires a matched label. Each has a test. Rerun live on 2026-12-16 with the stricter check, a fresh reading: allopurinol → CDKL2 is still reachable on the same sentence, 1 reachable and 36 unresolved of 37.

**Verified.** Clippy clean under `-D warnings`; the whole suite passes (count in `CLAUDE.md`). Live, CDKL5 anchor, default arm, same binary and cache date with the lookup on and off: allopurinol → CDKL2 reachable (label 3 mcg/mL after 300 mg = 22.0 uM against 10 uM tested); 1 reachable and 36 unresolved of 37 with the flag, 0 and 37 without; emitted and withheld sections byte-identical.

**Not done, not verified.** One label has been read and the reader's accuracy is unmeasured. Whether the label's dose is a recommended adult oral dose is not checked. ADSS1 not rerun: its metformin amount states no concentration. No shipped measurement opposes its route, so no live run has a rejected row. An opposing screen row is not counted in `D-062`'s majority rule, and an opposing amount read from a paper is still not sorted as rejected. `gather`'s path to a kept peak has no offline test. The console does not offer the lookup. The 16-entry set was not run.

## 2026-12-11 — The four outcome lists, first step (`D-086`)

**Done.** `dr_core::outcome` sorts every record a run builds into reachable, delivery gap, unresolved or rejected, names what would move it, and carries its labels; `OutcomeLabels::all` is the one writer both renderers print whole. `CandidateBuilder::outcome` is the one producer and takes an `OutcomeContext` for what only the caller knows. `Layer3Report.outcomes` carries the result with a link from each record to its four-slot detail. `dr layer3 run` prints the lists first and `--format csv` writes one row per record; the console's Summary and Candidates tabs draw them, and the earlier view for a run recorded before. Reach is a score on the record (the human's decision, closing `OQ-42` the day it opened), so `delivery_gap` has no producer. `OQ-43` is open.

**Reviewed adversarially and corrected the same day.** Two independent reviews found: tissue evidence from another experiment labelled "tissue matched"; "screening concentration" asserted for every direct-screen row whether or not it stated a dose; a reach score printed without its context match and computed for mismatched levels; a contradicted or wrong-measurand reading losing its measured amount; the console hiding tissue and dose on rows with no amount; no tier, citation, condition or other-product-label warning on any row; a passed safety check shown with no statement of what a pass covers (`D-075`); the console's detail lookup matching the wrong record; knowledge-graph and pathway records explained in words about the wrong thing; the Summary tab dropping the abstention stage breakdown; a second record for an already-listed pair dropped unsorted; and "no record is left out" printed while four kinds of thing are never built as records. All are fixed except the last, which is now stated where the lists print and in `D-086`.

**Verified.** Clippy clean under `-D warnings`; 1,252 tests pass, 12 ignored. Live runs of both anchors, cache date 2026-12-11, default arm, no `--ema`, `--structures` or `--redundancy`, each 37 records and each 0 reachable, 0 delivery gap, 37 unresolved, 0 rejected. ADSS1: 34 no data, 2 context, 1 exposure (metformin on ADSS2, 1.80x, levels not known); 17 rows not an approved drug. CDKL5: 36 no data, 1 exposure (allopurinol on CDKL2, 2.53x, reach 1.12 printed as not context-matched); 24 rows not an approved drug. The emitted lists are unchanged (1 each).

**Not verified, not done.** The 16-entry set was not run. The console's views were drawn headlessly in tests and never looked at on a screen. Not sorted: a pathway comparator for a compound already listed on a measured amount, wrong-direction screen rows (Layer 2 discards them), knowledge-graph predictions past the audited few, and the disease-model route. The console's history, comparison and export, the benchmark metrics, the store and the wiki still present emitted and withheld; `ARCHITECTURE.md` carries a note and its diagrams are not redrawn. An article's dose is not read, so every Engine L record is `dose basis unspecified`. `EvidenceCeiling` is not on a record. No source roles, ceiling, context resolution, prediction model or wider candidate retrieval. Nothing produces `DoseBasis::ApprovedHuman` or `EvidenceClass::Predicted`, so the reachable list is empty by construction today.

## 2026-12-11 — A release process (`D-085`)

**Done.** One workspace version, set to 0.2.0. `CHANGELOG.md` with a 0.2.0 section. `.github/workflows/release.yml`: a pushed `v*` tag is checked against the version and changelog, runs all of `ci.yml`, builds `dr` and `dr-console` for Linux and Windows, and publishes a GitHub release with checksums. A Linux install script, and the Windows one now copies `dr.exe` too. A `Changelog` workflow fails a pull request with no changelog line unless labelled `skip-changelog`. `dr_run::VERSION` is what a build reports, and a release candidate reports its own tag's version. The console's window title carries it. `docs/releasing.md` is the runbook.

**Verified.** `actionlint` passes on both workflows. `packaging/release-notes.sh` prints the 0.2.0 section and refuses a wrong version and a malformed tag. The Linux install script ran against stand-in binaries in a scratch home. Tests, clippy and fmt as counted in `CLAUDE.md`. **Not verified.** No tag has been pushed, so the release workflow has never run: the draft, upload and publish steps, the Windows packaging step and the reusable call into `ci.yml` are unexercised. The Windows install script has never been run.

## 2026-12-11 — The run's Literature tab is laid out per drug and per paper

**Done.** On a run's Literature tab each drug is a numbered heading with its content indented, and its findings sit under a bullet per paper: the title, then the PMID as a link to PubMed (PMC when there is no PMID). `ModelResult.title` carries the title; a report written before it shows the PMID alone. Compounds that are not approved drugs get their own card with the same detail and are still never emitted (invariant 7). openFDA's `*_table` label sections are HTML, so `dr_core::markup` strips the tags from a quoted excerpt, at the source and when a recorded flag is drawn. The console is built with eframe's `links` feature, without which a clicked hyperlink opened nothing. The "?" buttons beside Compare, Run again and Export are removed with their three help topics. A fetched paper with no piece a model can be shown is listed as not read, and every unread paper is listed, not the first. `dr --survey` on a command that makes no survey no longer stops on the reader check.

**Changes what a comparison sees.** A label excerpt from a `*_table` section now reads differently from one recorded earlier, so a same-cache A/B across this change is not byte-identical in Slot 4 flag text (`D-032`). The gate reads the raw text and is unchanged.

**Verified.** 1,237 tests pass, clippy `-D warnings` and fmt clean. **Not verified.** A survey still tries every piece of every paper when the reader tool is signed out; The console was not launched on a display, so no layout was seen and no link was clicked; no run has recorded a title yet.

## 2026-12-10 — A survey reads every paper it fetches, and the reader gate is removed (`D-084`, amended)

**Done.** Removed the separate count of papers a model reads: `SurveySpec.read_top`, `--survey-read`, the console's "Papers read by the model". A survey needs a signed-in reader; the wizard blocks without one and `dr --survey` refuses an API-only `--reader`. Papers the model did not get through are listed on the report (`not_fully_read`).

**Also done, same day.** The reader-accuracy gate is removed by the human's decision: a drug is emitted on the disease-model route once the replication rule is met and the other slots are filled, with the reader unscored. `--survey-trust`, `--survey-bar`, `--survey-min-proposed` and `--write-trust` on `literature score` are gone. The Review step's "Equivalent command" box is gone.

**Verified.** 1,233 tests pass, clippy `-D warnings` and fmt clean. **Not verified.** No live run since these changes; coverage not re-measured; the console was not launched on a display; no candidate has been emitted on this route from real papers.

---

## 2026-12-09 — A run surveys the literature, and a disease-model evidence route (`D-084`)

**Done.** `dr_core::disease_model` (the route's candidate, lead, four slots, trust and replication gates), `dr_survey::{gold, route}`, `dr_run::survey` called from `run_case`, the `--survey*` flags, `dr literature score`, the report's literature section, the console's Evidence-step choice, run stage and Literature tab. The survey prompt now asks whether a result is in a model of the disease and in which tissue. `bench/extract/survey_gold.yaml` ships empty.

**Verified, live, 2026-12-09, one run.** `dr --survey --survey-fetch 1 --survey-min-papers 1 --ema … layer3 run cases/cdkl5_n1.yaml`: 822 papers listed, 1 fetched, 1 read; 0 emitted on the route; ivabradine and solifenacin are approved-drug leads blocked only by "no reader has been scored"; AZD1080 and crenigacestat are not approved drugs. Offline: `cargo test --workspace` 1,233 passed, 0 failed, 12 ignored; clippy clean; line coverage 95.17%.

**Not verified.** No gold piece exists, so no reader is scored and **the route has never emitted on real data**; its emitting path is tested only on a made-up paper with a stand-in tool. The paralog section of the surveyed run was not diffed against a run without `--survey`. The console was exercised headless and not launched. `bench run --live` does not survey. Only one paper has been read by a model.

## 2026-12-09 — A literature survey that reads tables, figures and supplementary files (`D-083`)

**Done.** `dr_sources::{pmc_oa, article, sheets, europepmc::search}`, the `dr-survey` crate, `dr literature`, and the console's Literature screen. `reader::cli` can send an image to Claude Code. A survey fills no slot and reaches no run.

**Verified, live, 2026-12-09.** CDKL5 search: 822 papers. PMID 33888873 fetched: 5 figures, 21 supplementary sheets, 6 files listed as not read. Claude Code read four pieces; counts are in `D-083`. Offline, over a seeded cache and a stand-in tool: `cargo test --workspace` 1,214 passed, 0 failed, 12 ignored; clippy clean; line coverage 95.12%.

**Not verified.** No finding was checked by a person, and no reading is scored (`OQ-40`). The Literature screen was exercised headless and never launched on a display. Only one paper was read by a model. Codex and the API readers were not tried for a survey. Windows: built in CI only.

---

## 2026-11-25 — PR #49 reviewed adversarially and its defects fixed (`D-082`)

**Done.** Three independent reviews of `origin/evidence-console...data-library`: the data path and invariants, the model-proposal path and privacy, and claims against code. No blocker. Twelve defects fixed; `D-082` lists each. The ones that changed what a run emits or cites: a user's screen-library YAML was unlabelled and could be cited to Rarebase; opposing rows of one file were dropped while agreeing rows each counted as support; row citations named the wrong row after comment lines; the model's basis check accepted the software's own wording; `dr data propose` sent without a preview.

**Changed interface.** `dr data propose` prints what would be sent and stops; `--send` sends it. `--dry-run` is gone. `review::check` takes the table's profile, not the message text. `Table` carries `row_numbers`.

**Verified.** `cargo test --workspace`: 1,170 passed, 0 failed, 12 ignored. Clippy clean. Line coverage 95.01%. Each fix has a test that fails without it.

**Not verified.** The anchor A/B was not re-run after these fixes: the warm cache is dated UTC 2026-11-23 and a run today would fetch live. The support label is unchanged for the shipped screen entry (its cell model already names its source) and gains the source's name for any other. The real Claude Code was not re-run against the tightened check. The Codex route, the 16-entry benchmark, Windows and a mouse on the Data screen remain as before.

**Not fixed, recorded in `D-082`.** A person's declaration that a column is a fold change is believed; `padj` is not gated (`OQ-27`); an NCBI-id row matches only an NCBI-accession target; one file holds one mapping.

---

## 2026-11-23 — A mapped table fills Slot 2 end to end, and says it is on trial (`D-082`)

**Done.** Measurements read from a source on trial carry `[supplied by the user; on trial]` in their citation, so an emitted candidate resting on one says so in the report.

**Verified.** One cache (UTC 2026-11-23), `--no-curated --redundancy --ema layer3 run cases/cdkl5_n1.yaml`: without a table, 0 emitted and 37 withheld; with `--source <id>` naming a two-row mapped table (one readable row, the project's own allopurinol and CDKL2 value; one unreadable row, reported), 1 emitted and 36 withheld, Slots 2 and 3 cited to the file's row, the other slots identical to the curated arm's. `cargo test --workspace`: 1,163 passed, 0 failed, 12 ignored. Clippy clean. Line coverage 95.05%.

**Not verified.** The same through a run started from the console (a test loads the wizard's spec and checks the label, but starts no run). The ADSS1 anchor. The generated benchmark.

---

## 2026-11-23 — A model can propose how to read an unseen table (`D-082`, `OQ-39`)

**Done.** On branch `data-library`:
- `dr_sources::reader::cli::ask`: one structured question to a signed-in tool, outside paper reading. Not cached.
- `dr_run::review`: the message a model is shown (profile plus 20 rows, or names and types only; never the file name), the answer's schema, and `check`, which keeps a column only if the table has it and an experiment field only if its basis text is verbatim in the message.
- `dr data propose <file> [--names-only] [--dry-run]` prints a draft mapping with what is still owed and what was not kept.
- Data screen: "Ask a model to propose this", with a preview of the exact message before sending. The checked answer fills the form; the mapping records the model as proposer.

**Verified.** `cargo test --workspace`: 1,163 passed, 0 failed, 11 ignored. Clippy clean. Line coverage 95.05%. Run once against real Claude Code (`claude-haiku-5-5`) on a synthetic seven-column table in both sharing modes: columns right, z-score column refused, dose and timepoint split from one cell with their basis.

**Not verified.**
- How often a proposal is right. There is no gold set of tables; one synthetic table is an anecdote.
- The Codex CLI route was never run. Its schema rules (every property required, no nullable type) are followed from its reference and tested only for shape.
- The Data screen's "Send to the model" button was not clicked in a test, because it would run the machine's real tool. Everything after the answer arrives is tested.
- The Data screen was rendered off-screen in both themes and the images read (`render_the_data_screen` in `crates/console/tests/screenshots.rs`, ignored by default). That found a callout's coloured edge drawn the height of the whole page inside a scrolling screen; `widgets::callout` now draws it after its content is laid out. Nobody has used the screen with a mouse.

**Not built.** A proposal for a new role when a table fits none.

---

## 2026-11-23 — The project's own measurements ship as a file (`D-082`, step 4)

**Done.** On branch `data-library`:
- `crates/layer2/measurements/project.yaml` holds the Rarebase screen entry and the two hand-entered paper readings. It is embedded in the program; `dr_layer2::project` reads and checks it. `ScreenLibrary::builtin()` and `curated_literature_measurements()` (was the const `CURATED_LITERATURE_MEASUREMENTS`) return its contents.
- `dr data list` and the console's Data screen list it with its SHA-256 and say the blind test withholds it.

**Verified.** `cargo test --workspace`: 1,153 passed, 0 failed, 11 ignored. Clippy clean. Line coverage 95.02%. A test pins every value in the file against what the source used to hold, the screen fold change bit for bit. **Anchor A/B, one cache (UTC 2026-11-23), only the binary differing:** `--redundancy --ema layer3 run` on `cases/cdkl5_n1.yaml` and `cases/adss1.yaml`, this branch fetching live and `evidence-console` (`f8d849f`) replaying: both reports byte-identical.

**Not verified.** The blind arm and the generated benchmark were not re-run. The Data screen's new card was driven through the test harness only.

**Not changed.** A user cannot replace or add to the shipped file, and there is still no route in for a user's hand-read paper result.

---

## 2026-11-22 — A data library in place of fixed data paths (`D-082`)

**Done.** On branch `data-library`, off `evidence-console` (PR #47, still open):
- A run's data files are `SourceRef`s: a role, a path and, once loaded, the SHA-256 of the contents and the format recognised from them. `InputSpec`'s four path fields are gone; old recorded runs read back as sources with no hash.
- `Resolved::load` refuses a file in the wrong role, two files in a one-file role, and a file whose contents differ from the hash the spec names.
- Layer 2 takes its L1000 gene index and screens as a required `Layer2Inputs`. A run with no gene index says so. New flags: `--l1000-gene-info`, `--screens`, `--library`, `--source`.
- `dr_run::table`: read a delimited file or workbook sheet, profile it, and read it as compound measurements through a `Mapping`. `ScreenEntry` can name a gene by symbol only and cites its own source.
- `dr_run::registry::DataLibrary`: per-user, entries `Known`, `Mapped` (on trial) or `Held`, with `Missing` and `Changed` detection and relinking by contents.
- `dr data list | inspect | check | add | relink | accept | remove`.
- Console: a Data screen; the wizard's optional inputs choose from the library and assume no path; the gene index is a choice; own measurements are ticked per run; the gold set ships in the program; four new help topics.

**Verified.** `cargo test --workspace`: 1,150 passed, 0 failed, 11 ignored. `cargo clippy --workspace --all-targets -- -D warnings` clean. Line coverage 95.03% (`cargo llvm-cov --workspace`). **Anchor A/B, one cache (UTC 2026-11-22), only the binary differing:** `--redundancy --ema layer3 run` on `cases/cdkl5_n1.yaml` and `cases/adss1.yaml`, this branch fetching live and `evidence-console` (`f8d849f`) replaying the same cache. Both JSON reports are byte-identical (one emitted and 36 withheld candidates each). `--structures` was not passed in either arm. The real files load through the new path with the counts they had: Flister 35,108 pairs, EMA 2,310 products (1,564 authorised), GEO cell info 98 lines, GEO gene info 12,328 genes.

**Not verified.**
- The generated 16-entry benchmark was not re-run, and no run was made with a mapped table as a source beyond loading it. The blind arm and `--structures` were not in the A/B.
- The Data screen was driven through the test harness only. Nobody has looked at it.
- Not built on Windows. `std::path::absolute` and the user data folder are the new platform-dependent parts.

**Not built** (`D-082`): agent review of an unseen table (`OQ-39`); moving the project's own measurements out of the binary; a route in for a user's hand-read paper results; downloading public files; `txgnn/` still read from the run's root.

---

## 2026-11-21 — An adversarial review of the reader and the console, and its fixes (`D-081`)

**Done.** Three independent reviews of the work since the last review found these defects, each now fixed with a test:
- **The trust gate admitted a score taken on any gold file.** A 35-row copy with five rows removed wrote a trust file that would admit its reader. `GOLD_SET_SHA256` now pins `bench/extract/effect_size_gold.yaml`, with CRLF read as LF, and both the writer and the gate refuse any other file.
- **The bar never checked the measurand.** A reader that got magnitudes right on the wrong measurand could clear 60%. An agreement on a known-wrong measurand now refuses, and it does not count as right. The field is required, so older trust files do not parse.
- **Claude Code billed an exported `ANTHROPIC_API_KEY`, and the screen called that signed in.** Tool runs and sign-in checks now drop the API-key variables, and a status that reports an API key reads as signed out.
- **On Windows an npm install (`claude.cmd`) could not be started**, because the prompt has newlines. The prompt is now passed as a file.
- **Tool readings were missing from a run's traffic record**, so a run that called Claude Code live 40 times recorded as a replay. Tool runs now count as live traffic, and a failed or missing tool counts as a failure.
- **Two runs read by different models compared clean.** The comparison now checks the reader, the cap per paper and the trust score. A run records the score it loaded, since a re-score rewrites the file. A repeat says when the current score differs from the one recorded.
- **A cap a run never recorded was read back as 3.** It now reads back as not recorded (`D-023`).
- **Back reached the Workspace step during a run**, so the run's results then pointed at another store. The workspace is now locked while any run is going.
- Smaller fixes:
  - A run that ended while another screen was open gave no notice.
  - A second notice hid the first.
  - Run again lost the chosen reader.
  - A failed status check left Sign in disabled.
  - Two case tooltips claimed checks no code runs.
  - The scoring result did not name its reader.
  - The trust file is now written atomically.
  - Claude Code's error category and stderr are now kept.

**Verified.**
- `cargo test --workspace`: 1,126 passed, 0 failed, 11 ignored. Clippy is clean, and coverage is 95.02%.
- The real Claude Code accepts `--system-prompt-file` in `-p` mode.
- Both workspace trust files were re-scored from cache with no tool on `PATH` and no key set: Claude Opus 5.5 over the API at 81.8% over 11, and through Claude Code at 91.7% over 12. Each has 0 false positives and 0 wrong measurands.

**Not verified.**
- None of the Windows fixes has run on Windows.
- Codex still reads `~/.codex/config.toml` and `AGENTS.md` under the same fingerprint.
- A tool's version is not in the fingerprint.
- Still open from the review, and recorded in `D-081`:
  - Readings under `--as-of` that miss the cache are read live and keep the `--as-of` date.
  - Sign-out blocks the window.
  - An expired sign-in is not re-checked.
  - The Papers screen's request is not the one a run sends.

---

## 2026-11-21 — Every decision in the console says what it is about

**Done.** Every control where a person decides something has a one-phrase tooltip. The 18 harder decisions also have a "?" that opens a short explainer: what the decision is, and how to choose. Examples: the evidence arm, each optional input, the transfer threshold, the weights, paper reading, the reader model, gold-set scoring, signing out, a review verdict, comparing, repeating and exporting. Models and Papers gained a Back button. A run that read papers through Claude Code or Codex can now be repeated from the inspector; only an API-key reader is left to the command line.

**Verified.** `cargo test --workspace`: 1,121 passed, 0 failed, 11 ignored. Clippy is clean, and coverage is 95.08%. A headless test hovers a choice and sees its tooltip, then opens a "?" and closes its explainer.

**Not verified.** The explainer text has not been reviewed by the team.

---

## 2026-11-21 — The console signs in through Claude Code or the Codex CLI, not with an API key (`D-081`)

**Done.** The Models screen finds `claude` and `codex` on `PATH`, shows whether each is signed in, signs in by running the tool's own browser login, and signs out through the tool. Readings run the tool once (`claude -p --json-schema …`, `codex exec --output-schema …`) with the same prompt and schema as every reader, and are cached per tool. API keys and the keychain are gone from the console; the command line keeps them. Gemini is left out: its CLI no longer serves personal Google accounts and cannot constrain its answer to a schema.

**Verified.** `cargo test --workspace`: 1,117 passed, 0 failed, 11 ignored. Clippy is clean, and line coverage is 95.05%. The real Claude Code read gold row 5 through `dr --reader claude-code:claude-haiku-5-5 extract score --rows 5`; the reading was verified and agreed with the hand-read row. The real `claude auth status --json` is read correctly, and the email it reports is not kept. Status, login, logout and reading for both tools are tested against stand-in scripts.

**Not verified.** The console's browser login has not been completed from the app: started without a terminal, `claude auth login` printed nothing within ten seconds. Codex is not installed here and has never run. A Claude Code reader is unmeasured until its 40 gold rows are scored.

---

## 2026-11-21 — Papers are read by a chosen model, and only a measured one fills Slot 2 (`D-081`)

**Done.** `dr_sources::reader` asks Claude, ChatGPT or Gemini the extraction question under one prompt and schema. `ReadingTrust` gates Slot 2 on a gold-set score: every row attempted, 0 false positives, at least 10 proposals, and 60% true-reading precision. The same gate applies on the command line (`--reader`, `--reader-trust`, `extract score --write-trust`) and in the console. The console gains **Models** (API keys in the OS keychain, model choice, gold-set scoring), paper reading as an evidence-step input, and **Papers** (read one paper statement by statement and record agree or disagree, which fills no slot). `--extract` without a trust file now fills nothing.

**Verified.** `cargo test --workspace`: 1,107 passed, 0 failed, 11 ignored. Clippy is clean. Line coverage 95.01%. Claude Opus 5.5's trust file was re-scored for free from the 2026-11-06 readings and reproduced `D-053` exactly: 11 proposed, 0 false positives, 81.8%. The real keychain saves, reads back and deletes a key on this Linux machine. Headless tests cover sign-in with a refused and an accepted key, choosing a model, and reading and reviewing a paper from a cached reading.

**Not verified.** No OpenAI or Gemini request has been sent, and no real model list has been read; both formats follow the published references only. The console's scoring screen has not run all 40 rows. The keychain has not run on Windows.

---

## 2026-11-21 (latest) — Evidence Console: runs go side by side, and the evidence step no longer blocks on a hidden field (`D-080`)

**Done.** A second run can be set up and started while one is going (`D-080` Decision 6). Each running run has a history row, and one that ends off screen is read and announced. The cache writes through a temporary file and a rename, and a new store's schema is created before a run's worker starts. Separately, a transfer threshold left in its field after the L1000 register was switched to "Don't use" kept Next disabled with no field on screen to clear. It now counts only while the register is in use. The register's path also defaults to the workspace's GSE92742 file.

**Verified.** `cargo test --workspace`: 1,077 passed, 0 failed, 10 ignored. Clippy is clean under `-D warnings`. A headless test drives two runs at once through starting, failing off screen, a new setup and cancelling on screen. The cache race test fails three times out of three against a direct write. The hidden-threshold bug was found by reading the open window's accessibility tree.

**Not verified.** No two real runs have been run at once against live hosts, so rate limiting under concurrency is unmeasured. Not tried on Windows.

---

## 2026-11-20 — Evidence Console: a desktop app that runs a case step by step and keeps every run inspectable (`D-080`)

**What was asked.** A Rust-native desktop UI, launched from an icon and working on Windows, styled after the human's Halyard project. It walks a run through the pipeline like a wizard and lists past runs on the left for inspection.

**Built.** `crates/console` (`dr-console`, egui/eframe 0.37) with a six-step wizard (Workspace → Case → Evidence → Review → Run → Results), a history panel over the evidence store, a six-tab inspector, a run comparison that checks whether the comparison is clean before showing differences, and an export gated by the disclosure check. `crates/run` (`dr-run`) is the one wiring both binaries use: inputs, resolution, run and recording moved out of `crates/cli/src/main.rs`, and `dr layer3 run` goes through it. The store is at schema 3 (inputs, request counts and Layer 1 report per run), and schema 2 stores migrate in place. A Windows CI job, an install script with desktop and Start-menu shortcuts, and an icon generated from code and embedded on Windows.

**Verified, on Linux, cache date 2026-11-20:**
- A curated CDKL5 run through the console's runner: 477 requests, all cached, 0 failed. It emitted `ALLOPURINOL` for CDKL2, was recorded with its inputs, counts and Layer 1 report, and read back through the history and the inspector.
- The blind test: 475 cached, 0 failed, nothing emitted, 2 screens proposed. The comparison view calls the pair clean, with the evidence arm as the only difference.
- The Layer 1 tab shows CDKL2 0.653 in [0.588, 0.688], decided against 24 and contested by CDKL1, which is the documented anchor figure.
- A run clicked through the GUI with protein structures skipped scored CDKL2 on 5 of 7 dimensions (0.61) instead of 6 of 7 (0.65), which is `D-028`'s difference reached by an explicit, explained choice.
- Every screen was rendered off-screen in both themes and looked at. 27 headless tests drive the app with no GPU and no network.

**Fixed along the way:** `pdftotext.rs` read `/dev/urandom` ungated, which failed every PDF conversion on Windows; it now uses `getrandom`. A finished run reported itself as running again once its outcome was taken. A width cap that widened a narrow column instead of capping it.

**Adversarial review of PR #47, and its fixes.** Seven real defects were found, none caught by the tests that existed, and all are now fixed and tested:
- the export dialog described the stored case rather than the CSV being written;
- the Raw tab showed every patient field;
- "run again" silently cancelled a run in progress;
- a run that ended while a past run was on screen went unread;
- `bench run --live` recorded default limits;
- a typed case could overwrite another patient's;
- a relative workspace path was stored as typed.

Also: Space Grotesk's copyright notice, an "unfinished" label in place of "stopped part-way", a theme that follows the OS until chosen, and a comparison that fails when the two runs were given different inputs. The last was found in the PR's own compare screenshot. Details in `D-080`.

**Windows:** on PR #47 the Windows job builds the workspace, passes the console, run and store tests, and uploads `dr-console.exe` (11 MB, icon embedded). Its first run caught two Unix-only spots in `pdftotext.rs`'s tests. **NOT verified:** the `.exe` has not been launched. Also untested: the install script, the renderer fallback, Remote Desktop, and a window on a real desktop (all rendering was off-screen). The success path of a run needs a warm cache and is an `#[ignore]`d test, not CI. Paper reading by model is deliberately not in the console.

---

## 2026-11-20 — records and drugs are now counted apart, and the resolver was handing out borrowed identities

**What was done.** `D-077` left `OQ-36` open: a `WithheldCandidate` is a record and not a drug, the abstention tally counted records, and every population figure this repository publishes about that tally reads as a drug count. `D-078` reports both counts and names which is which.

**Built.** `considered_compounds` and `eligible_compounds` on `AbstentionStage::AllWithheld`, serde-defaulted so older reports still load, computed by `CompoundRef::identity_key()` — one rule for "the same drug", now shared with `ScreenSummary`, which had been deduping shortlists on bare names. The report line reads `43 candidate record(s) over 28 distinct drug(s) … leaving 18 record(s) over 12 drug(s) eligible`, and every slot tally says `record(s)` out loud.

**Measured, same UTC cache date as `D-077`'s A/B, warm, 16 of 16, 0 failed.** Every scored figure identical to the merged arm (abstention 16/16, 13 positives, 19 negatives, 0 false positives, recall @1 0.0%) and the screen block identical too (19 screens, 466 pairs waiting, 288 unblocked, 1,510 not clearing invariant 7). Added: **considered 2,111 records over 2,030 drugs** (+4.0%), **eligible 530 records over 500 drugs** (+6.0%). The gap sits where `D-077` widened the audit — the two Rett entries are 43 records over 28 drugs each, BM-M020 is 821 over 798, and four of the eleven entries have no duplicates at all. **`D-077`'s conclusion survives either count:** Slot 2 and Slot 3 each block 100% of the eligible population, 530 records and 500 drugs alike.

**And the detour found a defect worth more than the counting (`OQ-38`).** Keying on the accession alone merged products that are not the same drug: `MYCOPHENOLATE SODIUM` and `MYCOPHENOLATE MOFETIL HYDROCHLORIDE` both carry mycophenolate mofetil's UNII **9242ECW6R0**, and `ALLOPURINOL SODIUM` carries allopurinol's **63CZ7GJN5I**. `identity_key()` therefore uses the accession **only when the label agrees with the name we searched for**, which over-counts a true synonym and never merges two products; keying on the accession alone moved the published screen totals 466 → 459 and 288 → 281, and the label-agreement rule restores both.

**The cause is ours, which the review of this work established and this entry's first draft got wrong.** `openfda::normalize_drug_name` strips ` SODIUM`, ` HYDROCHLORIDE` and four more suffixes, and `urls::label_by_generic_name` normalises **before** building the URL — so `MYCOPHENOLATE SODIUM` asks openFDA for `MYCOPHENOLATE`, and openFDA answers the question we asked. **65 of the 483 openFDA responses that returned a label on 2026-11-20 (13.5%) name a product whose suffix that list strips.** Three consequences beyond the count, none fixed here: **Slot 4's hazard scan reads the base product's label sections**, so a salt's own warnings are never seen; the cache key is the normalised URL, so invariant 4 records one query for two compounds; and the evidence store writes the accession with no discrepancy marker, so `dr store compound 9242ECW6R0` returns two products' rows as one drug's evidence. **The emission consequence is the one that matters:** an emitted candidate can carry another product's accession and approval, unbitten only because Slots 2 and 3 block every eligible candidate — the masking `D-034` records.

**What a four-angle cleanup review of this change produced.** The counts survived unchanged; the shape did not. Two parallel `Option<usize>` became one `DrugCounts` state, because a `Some`/`None` mixture was representable and nothing produced it — `WithheldSafety::NotRecorded`'s rule from the commit before. Three enums tripped clippy's size lint and the first fix was three `#[allow]`s; boxing the two `SlotTally`s fixes all three, is serde-transparent, and leaves no allow in the tree (`AbstentionStage` 232 → 72 bytes). The dedup scan was deriving a key for every existing entry on every record, quadratic in allocations (~6,200 per run against 466); each entry's key is now held beside it. And **three fixtures were asserting that different drugs are one drug** by handing every name one accession — including **one UNII in this work's first draft that was typed from memory and wrong** (metformin's is `786Z46389E`, as two other files already said). A fixture that mints an accession *from a name* was refused too: it is the constructor invariant 7 forbids, and it collides on this decision's own motivating pair.

**Recorded, not fixed:** the emitted-candidate dedup still keys on an uppercased name, so the one rule covers the withheld tally and the shortlist but not the list a clinician reads; `AssembledShortlist`'s `considered`/`not_approved` are record counts, so **`D-074`'s 1,510 is a record count** and the renderer now says `record(s)`; and `identity_key()` returns a `String`, which erases whether an accession or a name produced it.

**NOT verified.** Nothing about emissions changed and nothing was re-run beyond the one 16-entry set; the drug counts are as good as the resolution behind them, which `OQ-38` is now open about. `cargo test --workspace` is **1,040 passed, 0 failed, 7 ignored**, clippy clean under `-D warnings`.

---

## 2026-11-20 — the Engine P allowlist is gone, and it had been hiding allopurinol

**What was done.** Layer 3 ran its Engine P counter-evidence audit only for the names `OXYPURINOL` and `D-RIBOSE`, and asked openFDA and PubTator about exactly those two. `D-077` audits every comparator, and the A/B says what that was costing.

**Measured by a controlled A/B, one UTC cache date, only the binary differing.** An instrument note worth keeping: the cache keys its date in **UTC**, so a fetch made before 16:00 local lands in the next day's directory — both arms ran against the same one, and the generated set replayed **100% cached in both arms, 16 of 16 entries, 0 failed**.

**Nothing a reader scores moved.** Abstention 16 of 16 (5 no target, 11 all withheld), 13 positives scored, 19 negatives rejected, 0 false positives, 0 unlabeled emissions, recall @1 0.0%, and the entire screen block identical (19 screens, 466 pairs waiting, 288 unblocked, 1,510 not clearing invariant 7). The screen figures *cannot* move: an Engine P record carries the disease gene as its target, and a shortlist is filtered by its own screen's target.

**What moved is the tally this repository tells readers to quote.** Over the 11 `AllWithheld` entries: considered **1,991 → 2,111**, eligible **481 → 530**, not clearing invariant 7 **1,510 → 1,581**. Five entries changed (BM-M016 and BM-M025 both 13 → 43, BM-M020 770 → 821, BM-M030 149 → 152, BM-M032 574 → 580). **And the binding claim survives the wider population:** over the eligible set, Slot 1 blocks 0 of 530, Slot 2 **530 of 530**, Slot 3 **530 of 530**, Slot 4 fails 203 of 530 (38.3%, against 38.9% before) — so `D-031`'s "closing either alone moves emissions from 0 to 0" now holds over candidates this gate used to skip.

**`D-071`'s claim, re-measured.** In the blinded CDKL5 run `ALLOPURINOL` is now a withheld record against XDH — identity resolved as `Approved`, **Slot 4 passed**, blocked by Slots 2 and 3 — where the report previously held **no record of it at all**. `ALLOPURINOL SODIUM` sits beside it with its own UNII, as a separate Open Targets drug. **No emission changed anywhere.** Engine P fills no Slot 2, so this can add records and can never add an emission, which is asserted in a test as well as measured.

**Cost.** +240 requests on the generated set (+3.1%), **every one a cache hit**, 3m04s → 3m14s: the comparators were already fetched by other engines in the same run. Across all five runs the change caused 138 new cache entries (69 openFDA labels, 69 PubTator `CAUSE` queries), almost all from the anchors.

**What the wider audit did NOT find.** `evaluate_counter_evidence` still reads only the four hand-written audits (`D-061`), so **27 of the 28 new records carry zero counter-evidence items**. What this bought is the record, not a new contradiction: the skip is gone and the silence is now an explicit "nothing found" instead of an absence. Auditing over fetched relations is `OQ-28`.

**Found by a four-angle cleanup review of this work, and worth more than the cleanups it produced.** The allowlist did not go away — it moved one function deeper and got looser: with no literature search, the only counter-evidence a comparator can reach is one of three curated blocks gated on `contains("OXYPURINOL")`, `contains("ALLOPURINOL") && sym == "CDKL2"` and `contains("METFORMIN") && sym == "ADSS2"`. **A substring test on a name is a weaker version of the equality test this change deleted**, which is why 27 of 28 new records are empty, and it is `OQ-37`. The same review found Engine K's `take(3)` written twice in the same function (now one named constant, because a disagreement would make the new `D-076` field report "no verdict" for a pair nobody asked about), and one more decide-by-name upstream in `crates/layer2/src/pathway.rs`, which synthesises the D-ribose comparator from a gene symbol and writes `"APPROVAL"` as a literal. Measured and deliberately not fixed: the same compound reached through two pathway nodes re-reads and re-parses its label and relations (7 duplicate pairs and ~800 KB on the ADSS1 anchor), because the memo that would fix it would change what `TrafficCounts::cache_hits` means — an instrument this entry quotes.

**Found by the measurement, and left open as `OQ-36`.** The ADSS1 anchor's 23 Engine P records are **16 distinct compounds** — seven drugs appear twice, each reached through both IMPDH1 and IMPDH2, paralogs for which Open Targets lists the same inhibitors. The withheld list has always counted records rather than drugs, and the abstention tally counts records, so `considered` double-counts those seven. `D-019`'s population error in a new place; not fixed here, because each of the three fixes costs something a decision has to choose. **Quote the distinct count when asking how many drugs were considered.**

---

## 2026-11-20 — the withheld record now carries the safety verdict it was hedging about

**What was done.** `D-075`'s sentence had to tell the reader that a discounted hazard match "is not shown here", because `WithheldCandidate` carried no `SafetyVerdict` at all. `D-076` carries it, and the sentence now points at it.

**Why it mattered.** `slots.safety_direction` says whether Slot 4 blocked and cannot say what the pass was built from. A hazard match the label's own indication accounts for never blocks (`D-039`), so a withheld drug can have a label that warns about the very phenotype being treated **and** a Slot 4 that passed — dantrolene's shape — and nothing in the report said so.

**Built.** `dr_core::candidate::WithheldSafety` is two states, not an `Option`: `NotRecorded` (the serde default — "no verdict is carried here", true of a candidate no pass reached and of a report written before the field) and `Evaluated { risk, flags }`. It carries the tier and every flag and **not** `supporting` (574 withheld candidates on BM-M032 would each copy their evidence records) and **not** `direction_check_passed` (the slot report already says it). `CandidateBuilder::withheld_safety()` sits beside `slot_report()`, so both projections of the same verdict come from one owner and cannot disagree. `render_safety_flags` is now the one writer of the blocking-first ordering, which is `D-042`'s decision and not a formatting choice.

**Verified.** Over every withheld candidate of the offline Layer 3 run, a reading is carried **iff** Slot 4 was reached — what the field adds over `slots` is the flags, never the fact that a pass happened. Clozapine's record shows `RiskTier::High` and its blocking flag; a pre-`D-076` record (shapes copied from the store fixture, not invented) loads as `NotRecorded` and says the report does not carry the reading rather than that no pass ran; and the wire shape is round-tripped, since an internally tagged enum is the one serde form with runtime failure modes. `cargo test --workspace` is **1,038 passed, 0 failed, 7 ignored**, clippy clean under `-D warnings`, and `dr-core` documents clean under `-D warnings`.

**NOT verified.** Report-only: no gate changed, nothing was re-run, no figure moves. What this looks like over hundreds of records on a live run is unmeasured here.

---

## 2026-11-19 — `OQ-35` answered without a rule, and the screen output now says what Slot 4 asked

**What was done.** `D-074` surfaced a question and `D-075` answers it. On the CDKL5 anchor the two approved drugs blocked only by what the proposed screen would measure are a glioma-surgery photosensitiser and a vinca-alkaloid chemotherapeutic, and both cleared Slot 4 — correctly, because Slot 4 asks whether the label warns about the phenotype being treated in a section that blocks (`D-039`), and neither does.

**Decided.** Proportionality does **not** enter Slot 4. A drug-class keyword list is the shape `D-039` measured dead twice and is what invariants 6 and 7 forbid; an ATC- or indication-derived signal needs a source this repository does not hold, and a gate we cannot source fails in an unknown direction. The judgement stays with the clinician, where `D-001` already puts it.

**Built, because the decision was not true of the output yet.** A drug marked `<= this screen is the only thing missing` read as one experiment from a recommendation. `dr_core::screen::SLOT4_ON_A_SHORTLISTED_DRUG` now prints under the shortlist exactly when `lists_a_drug_whose_safety_check_passed()` holds, and says that a passing `safety_direction` means the label does not warn about this case's phenotype — not that the drug's own risk is proportionate to a quality-of-life indication. **That is `D-035` with the sign reversed**: there a gate failed closed and the report could not say so; here a gate passed narrowly and the report presented it as a clearance.

**Verified.** Two tests couple the sentence to the predicate instead of restating it: the core test asserts true for a drug whose Slot 4 passed, false when Slot 4 blocks, false for a list with no drug on it; the render test asserts the sentence appears on the ADSS1 fixture and **disappears** when Slot 4 is pushed onto every entry's blockers, and the benchmark render test asserts the scoreboard carries it too. Clippy clean under `-D warnings`.

**Three defects the adversarial review of this change found, all fixed.** (a) The first wording of the sentence asserted what the *label* contains — and a hazard match the label's own indication accounts for never blocks (`D-039`), so a cleared label may warn about the very phenotype being treated. That is `D-042`'s error, a report speaking for a flag it did not read. It now says what the check asked, and that such a match does not block and **is not shown** — because `WithheldCandidate` carries no `SafetyVerdict` at all, so on a shortlisted drug a discounted match is invisible everywhere in the report. Plumbing it through is worth doing and is not done here. (b) The benchmark scoreboard had the same misreading at population scale: `unblocked_by_a_screen` counts exactly the drugs whose Slot 4 passed, and the run total printed `288 unblocked by one screen` unqualified. The same sentence now prints there — one statement, two sites. (c) An equal-distance tie between two engine routes to one drug was resolved by **iteration order**, so whether a drug read as one screen away depended on which engine was pushed first; the tie now keeps the record this screen completes. **Measured on both anchors: that pattern does not occur** (ADSS1's `sirolimus` is considered twice and its blocking sets are nested, not equal), so no published figure moves, and the rule can only move a drug from not-unblocked to unblocked — `D-074`'s 288 of 466 is a floor under it. Two tests came out of the review, plus one locking the guard that stops a drug with *nothing* blocking it being marked as needing only this screen. `cargo test --workspace` is **1,035 passed, 0 failed, 7 ignored**.

**NOT verified, and a named limit.** Nothing here measures the world: no run was repeated, no gate changed, no figure moves. A note is not a gate, and nothing establishes that a reader reads it. And **the system cannot detect the trigger that reopens this** — the decision reopens if such a drug reaches emission, but `vinorelbine` is `Approved { pathway: NewDrug }`, the same status allopurinol holds, and `RiskTier` comes from hazard matches rather than from what kind of drug it is. A human has to notice.

---

## 2026-11-19 — the screen proposal, which `D-073` leaves as the deliverable, measured and rebuilt

**What was done.** `D-073` stopped with the conclusion that the system's abstention is not a software defect and that what changes a case is a new measurement. The output that names the measurement is `proposed_screens`, so it stopped being a side channel and became the part of the report a reader acts on — and it had never been measured. It is measured here and rebuilt (`D-074`).

**What the measurement found, on both anchors, warm cache, `--structures --redundancy --ema`.** The shortlist was `hits.iter().take(5)` over an unsorted vector of bare name strings. On the CDKL5 anchor the five "drugs to screen" were `aminolevulinic-acid`, `BRD-A47364545`, `oncrasin-1`, `vinorelbine`, `BRD-K18135438` — **two Broad screening-library ids that name no drug, one tool compound, and a vinca-alkaloid chemotherapeutic**. On the ADSS1 anchor they were `sirolimus`, `fmk`, `sirolimus`, `wortmannin`, `garcinol` — three tool compounds, and one name **listed twice**, which spent a slot. That is `D-036`'s defect (a candidate is a resolved, approved drug, not a string) fixed for `Candidate` on 2026-10-29 and left standing in this output. The recommended readout was one hand-written string for every case and every gene, so for a kinase it proposed an abundance assay and said nothing about `D-044`'s ceiling; nothing said which slot a result would fill or what the result had to carry; and the rationale cited `OQ-1`, resolved on 2026-10-22.

**Built.** `dr_core::screen` — `ScreenReadouts::for_class` (two arms, abundance and functional, each stating its `Measurand` with the ceiling computed by `Measurand::ceiling_for` rather than restated), `CellModel` (the tissue table, carrying both the categories a case resolved to and the one that chose the model), and `Shortlist`/`AssembledShortlist` (approved drugs the run already could not emit, with the slots that blocked each, non-drugs counted and not listed, ordered by distance from emission and labelled as not a rank). `ProposedScreen` takes the gene class as a required constructor argument, `fills()` names the slots a result could fill, and Layer 3 assembles the shortlist because Layer 3 is where compound resolution and the other three slots live. 13 new tests; `cargo test --workspace` is **1,031 passed, 0 failed, 7 ignored**, clippy clean under `-D warnings`.

**Verified: a controlled A/B, same cache date, only the binary differing — the two anchor reports are byte-identical outside the screen block.** Emitted 1 / withheld 32 on CDKL5 and 1 / 15 on ADSS1 in both arms. This changes what the output says, not what it decides, and that is deliberate.

**What the corrected output says.** CDKL5 anchor, CDKL1 screen: 2 approved drugs of 9 considered for that target, 7 not approved and counted, both approved ones blocked only by what this screen would measure — and they are the photosensitiser and the chemotherapeutic, both of which cleared Slot 4 correctly by the rule Slot 4 has. That is now one visible line instead of three unresolved strings, and it is `OQ-35`. ADSS1 anchor, ADSS2 screen: 2 approved of 10, 8 not approved, and **none unblocked by this screen alone** — `sirolimus`, which the old list printed first and twice, is also blocked by `safety_direction`. So the honest number of drugs that screen would unblock is **zero** where the old output implied five.

**One thing the corrected output found by itself.** Of the 7 compounds considered for CDKL1 that do not clear invariant 7, 6 are `unresolved` and 1 is `ambiguous_combination`: `Adenosine`, whose only matching SPL label is a two-ingredient topical product. Adenosine **is** an approved drug — what failed is our query, the `unii[0]`-on-a-combination trap `CLAUDE.md` already documents — so a single "not approved" count would have said the opposite of what is true. The count is split by state for that reason.

**Verified at population scale too, by the same controlled A/B over the 16-entry generated set.** One cache date, both arms fully warm and reporting identical traffic (`7,618 request(s): 7,608 cached, 10 live, 10 absent, 0 failed`), 16 of 16 entries run — the first attempt did not count, because the before arm hit SigCom LINCS 503s on six entries and covered 10 of 16, and a failed fetch is never cached, so an after arm would have re-fetched them and the comparison would have measured coverage rather than code (`D-032`). On the warm pair, **all 32 entry reports are identical field for field apart from the new `screens` block** and every headline metric is unchanged: abstention 100.0% (5 no target, 11 all withheld), recall @1 0.0%, MRR 0.000, 19 negatives rejected, 0 false positives, 0 unlabeled emissions. The figures the run could not report before: **19 screens proposed** across the 11 `AllWithheld` entries, **466 `(entry, drug)` pairs waiting on one**, **288 of them (61.8%) unblocked by a single screen**, **1,510 considered compounds that did not clear invariant 7** (76.4% of 1,976 considered), and **`shortlist_not_assembled` 0**, so every one of those figures went through the approval gate. The 466 sums per-entry counts that are each distinct by name, so a drug waiting on two diseases counts twice — pairs, not distinct drugs (`D-019`), and the renderer says so on its own line.

**NOT verified.** Nothing was run with `--l1000-cell-info` or `--transfer-threshold`, so `transfer_leads` is empty in every arm and nothing here measures that half of the output. One cache date. **61.8% counts drugs, not drugs worth screening** — each cleared invariant 7 and Slot 4 and nothing else, which is `OQ-35`. And the cell-model table and the assay strings are still hand-written: they are now derived per class and printed with their basis, which is **not** the same as being sourced — no protocol in this repository is cited for any of them.

---

## 2026-11-19 — `D-073` decided, pre-registered, run, and then corrected by two adversarial reviews

Four same-day entries were consolidated into this one and the next. **Read the result below, not the earlier drafts: two reviews found four instrument defects that had each moved a published number, and the first write-up's figures are withdrawn.**

**The result.** The Lead tier is **not built**, and the reason is sharper than the first draft's "the sources disagree".

| | agreement | bootstrap over compounds | compounds | pairs | null |
|---|---|---|---|---|---|
| **arm 2, any-tissue** | **0.5484** | [0.5355, 0.5610] | 155 | 623,133 | 0.5113 |
| positive control, arm 2 scope | **0.6470** | [0.6279, 0.6665] | 158 | 1,692,873 | 0.5022 |
| arm 1, tissue-matched | 0.5293 | [0.5079, 0.5541] | 23 | 56,312 | 0.4994 |
| positive control, arm 1 scope | **0.5470 — FAILS the 0.58 floor** | [0.4886, 0.6082] | 17 | 170,560 | 0.4610 |

**Verified: arm 2 is sound and says no.** 155 compounds, a plate-disjoint positive control at 0.6470 whose interval does not overlap the cross-source estimate's. **Verified: arm 1 is not quotable** — its control fails, so in neural and muscle lines the probe measures its own resolution limit as much as the sources, and the pre-registered arm-1-versus-arm-2 comparison cannot be made cleanly.

**The finding that settles it: the bar is above the ceiling.** The best agreement anywhere here is one source against itself at **0.6470**, and the bar is **0.80**. Two sources cannot agree better than one agrees with itself, so no amount of corroboration between these sources could reach the bar — a statement that does not depend on the second source at all. In neural and muscle lines the ceiling is **0.5470**, barely above chance, which is `D-066`'s 10.0% NEU QC pass rate arriving by another route: **the tissue-matched signal this project most needs is the least reproducible part of L1000.**

**Measured and reported, never gated:** 65.2% of arm 1's pairs are genes with mean |z| under 0.5, where no agreement is possible in principle. Agreement rises with |z| to **0.7644** above 4 — but that band is **75% digoxin** on 225 pairs, so it is near enough an observation about one cardiac glycoside and is **not** evidence the rule is wrong. It is a hypothesis for a differently pre-registered test; selecting it as a result would be the knob-turning `D-073` exists to prevent.

**Withdrawn from the first write-up**, each in place in `D-073`: that `D-066`'s 0.634 measures the same quantity as the control (four differences — level 3 vs 5, ≥2-fold genes vs all, NEU vs pooled, well vs plate split); that cross-source falling below within-source shows corroboration to be absent (a within-source split shares platform, line, dose and often plate, so the gap is expected anyway); and arm 1's clean-fail framing.

**NOT verified:** no three-source test, since none was found; nothing about a *measured* tissue-matched direction from a new assay, the one route left open and the one needing a wet lab; nothing about rates — one run, one cache date. The Tahoe negative control is still unimplemented. And **invariant 4's precondition this record set for itself was not met**: the data went to session scratch, not a dated cache key, so a re-run re-fetches.

---

## 2026-11-19 (earlier) — what the reviews found, and the two traps worth keeping

**Instrument defects, each of which had moved a published number.** The GMT's comma-joined accession field was keyed on its first accession; measured, 3,963 of 16,920 metadata keys contain a comma and are keyed by the **full** joined string, and of 45,353 comma-joined sets all resolve under the full key while only 103 resolve under the first — and those 103 resolve to a **different study's** group indices, so the old key silently mismatched rather than merely losing 25.3% of sets. With two sources, holding each out in turn evaluates the same comparison twice, so `scored` was double the effective n and the Wilson interval was √2 too narrow. The null was one fixed cyclic shift that never touched `rng`, with no interval, and arm 2's single draw sat at the 26th percentile of the random distribution in the flattering direction. The compound universe came from GSE92742 (2017) while directions came from the LINCS2020 beta, and stayed tissue-gated even in the any-tissue arm. The positive control split by index parity, and 35% of its groups shared a plate across the two halves.

**Claims that were wrong and are corrected in place.** The per-claim independence check `D-073` described was **never implemented** and is not computable from these inputs — a RummaGEO claim names its GSE and an L1000 claim does not; it is now a source-level check that LINCS's own series are absent from RummaGEO, which they are. CREEDS publishes **two** single-drug files and only one was read: 875 manual plus 4,295 automated, so "875 in total" was wrong and the overlap called "an upper bound" was a lower one. Its brain/muscle slice is **87% rodent** — 81 drugs, 13 human — and the human qualifier had been dropped only where it cost an 8x; three-way overlap is 3 all-organism and **1** human. The PharmOmics supplements **are** reachable in one Europe PMC request (3,054,882-byte zip, summary tables not signature matrices), so claiming them unreachable was `D-023`'s error made in the file documenting it. "1 of 13,875 signatures resolves to a name" was the wrong funnel stage — the untrimmed join names 1,446 and leaves 1 after the shared-compound filter. "Four candidates retrieved and measured" printed five rows and at most three were retrieved.

**Disclosed rather than left implicit:** the verdict rule was rewritten **40 seconds after arm 1's first scored figure** to print NO-GO on a missed bar without the negative control. The substance was already in `D-073`'s Decision 4, written before any run, so the edit brought the code to the record rather than the record to the result — but it happened after a figure was seen. And `CONTROL_FLOOR = 0.58` is the probe author's choice and appears in no decision record.

**Two traps worth keeping, both caught by funnel counters rather than totals, either alone sufficient to fake a result.** LINCS level-5 column ids carry a batch suffix (`BRD-A01960364-001-01-9`) that `compoundinfo_beta.txt` trims. And RummaGEO's `up` means higher in the **second** group of an `A-vs-B` comparison, settled by a glucocorticoid positive control at 645 to 34; the naive reading inverts every claim and reports anti-agreement, which reads like a finding about the world. Both are in `docs/data-sources.md`, with the level-5 range-read route.

**Also withdrawn:** an exploratory count of 40 shared compounds, which matched `dimethyl sulfoxide` as a drug and used `sh` as a brain token where `sh` matches shRNA. The filtered figure is 24 tissue-matched.

---

## 2026-11-17 — two adversarial reviews of the Phase 3 commit, and four real defects fixed

Two reviews were run against `8d10850` before it was offered for merge, one over the code and one over every claim its prose makes, each told to assume the author was overconfident. Four findings mattered; all four are fixed in the same commit and recorded where they happened (`D-072`, revised). Each was reproduced independently before being accepted — one reported finding (a test count of 1,015) was **rejected**, because it counted the other reviewer's probe test binaries, which were sitting in the worktree while both ran.

**Wrong, and published:** `D-072` claimed that weight put on a dimension only the *leader* scored can never decide an order. It can. The rival's ceiling does stay exactly where the record says it does, and the leader's **floor** rises past it: moving 0.58 of the scale out of five dimensions neither candidate scored and onto one only the leader scored takes an order from `Undecided` (overlap 0.280) to `Decided` (margin 0.320), rival ceiling 0.640 throughout. The test behind the claim pinned one fixture where the two candidates shared no dimension at all, so nothing could have decided it. What holds is narrower — a `Decided` verdict always requires a surplus on a dimension both scored — and both halves are now tested.

**A citation attached to a claim its paper does not make.** `bench/labeled_set.yaml`'s ADSS1 answer cited PMID 36058289 at `primary` tier for "metformin raising ADSS2 in an ADSS1-deficient context". The paper is *"Metformin alleviates long-term high-fructose diet-induced skeletal muscle insulin resistance in **rats**"*; it measures rat Adss in fructose-fed rat muscle, there is no ADSS1-deficient model in it, and `data/`'s own ADSS1 summary records Kim 2026 finding Adss2 **not** upregulated in Adss1-KO tissue. `D-057`'s class, in the commit that cites `D-057`. The entry now cites the HGNC/Compara isoform pair at `database` tier, which is what actually makes ADSS2 the answer.

**The circularity flag was asserted, not measured, and was wrong.** `shares_a_source_with_a_dimension` was a hand-set YAML boolean that `dr rank support` printed as a measurement while holding the `Layer1Report` that would have falsified it. Measured now: BM-002 is circular through **two** dimensions (PMID 38326557 is the provenance of `substrate_overlap` 0.900 and `published_compensation` 0.850, 0.30 of the scale), and BM-001 is **not** circular at all — its citation feeds `CURATED_LITERATURE_MEASUREMENTS`, Layer 2's Slot 2, and no ranked dimension. The flag is gone; the field is derived.

**`dr store disclosure` did not measure anything** — the worst of the four, because it is the line read immediately before sharing a file of patient data. `holds_personal_detail()` scanned five fields, two of which (`consequence`, `zygosity`) are not `Option` on `CaseInput` and so are present on every readable report, making the predicate identically "is this report readable". On a `bench run --live --store` it would have printed "16 of 16 case report(s) hold personal detail about a patient" for sixteen cases that are explicitly not real patients, and it omitted `gene_symbol` and `disease_name` entirely. Now two populations, both reported.

**Also fixed, each reachable and each producing something that read like a fit and was not one:** `fit` returned a vector whose held-out loss was **1.0000 against the designed vector's 0.5000** with no comparison made and `--out` writing it anyway (now `FitRefusal::NoImprovement`, and `FitProvenance` carries both designed losses); `loss` returned a flat `0.0` over **zero** comparable pairs, which twelve rankings of unscored candidates reach while clearing the sufficiency bar (now returns its pair count, `NoComparablePairs` refuses, and the label prints the loss over the pairs it is over — `D-023` inside the module citing it); one Layer 1 report counted as several informative rankings when entries repeat a gene, which `bench/labeled_set_matrix.yaml` does three times for IDUA and twice for MECP2 (now `RankingLabel::SharesACausalGene`, and `reports_matched` counts reports); `Splits`'s public fields let `Splits { held_out: b.held_out, ..a }` cross two splits and report a clean held-out loss over examples it trained on (fields private); a weight of `0.0` made a scored candidate report `NothingMeasured` and get dropped saying "no dimension scored" (`MIN_WEIGHT` refuses it); an out-of-range answer index panicked in `fit` behind a doc comment asserting it could not (`split` checks); and the SQL-injection test passed **vacuously** on the one query site whose interpolated text is not a `const`, because a hostile gene name resolves to nothing and `by_gene` returns before building it.

**Opened:** `OQ-33` — the seven designed weights have no derivation anywhere. `ARCHITECTURE.md` §3.1b argues for the seven *dimensions* and states no weight; no decision record states one; the constructor checks them against the constant in its own file. By `D-057`'s rule they are unsourced. Not a reason to change them, a reason to write the argument down. The printed label no longer cites §3.1b.

**Also closed, after the first round of fixes:** the `TOP RANK` line in the table report stated a `Decided` verdict without naming the weight vector it is a verdict under, which was left open in the first pass and is the report a person actually reads. The table header now names the vector every `SCORE` is a share of, and the verdict line says a different vector can withdraw it with nothing remeasured. Pinned by a test that also checks a fitted vector reports its designed baseline there.

**Not verified:** nothing in this round is a new measurement of the pipeline. Every prior figure was re-run and reproduces exactly — CDKL2 0.653 `[0.588, 0.688]` #1 contested by CDKL1 alone and decided against 24, run B CDKL1 0.584 over CDKL2 0.542 with a 0.346 overlap, 22 of 25 contested, the ±0.034 settlement bound, and `1 informative of 12 -- short by 11`. **1,018 tests pass, 7 ignored, lint clean.** The fitter has still never run on real data.

---

## 2026-11-16 — Phase 3 built; the trainable-weights precondition measured and NOT met (`D-072`)

All figures from one run on cache date **2026-11-16**, branched from `main` at `c63f697`, both `--structures` and `--redundancy` passed (`D-028`).

**Found before anything else: `main` did not compile.** Dependabot `#40` bumped `sqlx` 0.8.6 → 0.9.0, which requires every constructed query to be audited (`SqlSafeStr`), and `dr-store` has four. Fixed with the audit wrapper the API asks for — all four interpolate only this crate's own `const` fragments and a `?, ?, ?` placeholder list, and every caller value was already bound — plus a test that sends hostile accession and compound strings through both query paths.

**Built:** `crates/rank` (`ARCHITECTURE.md` §8's `rank/`, never built until now). `WeightVector` is the one weight vector, carrying whether its seven numbers were **designed** or **fitted**; the two bases do not convert, and `Designed` is valid only for exactly §3.1b's numbers, so a file cannot claim the label without the numbers. `CompositeScore` and `RankDecision` moved here from `dr_layer1::paralog`, which re-exports them; `composite()` became `composite_under(&WeightVector)` at all 22 call sites, with no defaulting overload and no `Default` on `Layer1Inputs`, for `D-028`'s reason. `Layer1Report`, `dr layer1 run --format json`, `bench/ablation/dimension_ablation.py` and the evidence store (schema 1 → 2, with typed `arm` and `weights` columns) all now name the vector a figure is a share of.

**Measured — the Phase 3 precondition §9 never evaluated.** The unit that can move a weight is an *informative ranking*: a named correct paralog with at least one rival. `bench/labeled_set_matrix.yaml` names **0** paralog answers across 32 entries (its labels are drugs); `bench/labeled_set.yaml` names **2**, of which ADSS1 → ADSS2 is first in a field of one and constrains nothing. **1 informative ranking against a bar of 12** — one per free parameter to fit, one per free parameter held out. `dr rank fit` refuses, with the arithmetic printed, through one of four typed refusals and with no `--force`.

**Measured — a `Decided` verdict is a share of the weight vector, which `D-047` did not say.** Two candidates measured on the same two of seven dimensions are `Undecided` under the designed vector and `Decided` once the scale is concentrated on the two they both scored, with nothing new measured. ~~Weight on a dimension only the leader scored never decides an order, because unscored weight sits in the rival's ceiling by construction.~~ **That sentence is withdrawn — see the 2026-11-17 entry above.** It can decide an order; the ceiling stays put and the leader's floor rises past it.

**Measured — `--no-curated` does not reach Layer 1.** No file under `crates/layer1/src` mentions `CuratedEvidence`, so the seven dimensions score identically in both arms and a Layer 1 report cannot state an arm. `dr rank support` records `Arm::NotRecorded`; the evidence store refuses that state, because there the flag *is* known. A source-scanning test holds this, and names what to change if it stops being true.

**Built:** `dr store disclosure` — what a recorded run holds about a patient, in field names and counts and never values, before the file is shared. Measured on the CDKL5 anchor: 9 HPO accessions, 7 prior treatments, sex, age at onset, variant, zygosity, consequence; on the ADSS1 anchor, 3 HPO accessions and a variant.

**Deliberately not built:** access control itself. Opened as `OQ-32`. `D-001` scopes this to an internal tool with no access control and says that reverses when the Foundation work needs one; the next move is a question to them about what will be sent, not a commit. A redaction nobody specified would read as a guarantee.

**Not verified:**
- whether the fitter's descent finds a *good* vector on a real labeled set. It recovers a known vector from synthetic rankings and is reproducible; nothing larger has ever run through it, and nothing can until the eleven missing answers exist. If the gate ever clears, read `coverage_fitting` before reading the loss;
- the bar of 12 is a parameter count, not a statistical one. It is the point below which a fit is underdetermined by counting alone. Clearing it would make a fit possible, not trustworthy, and this entry does not claim otherwise;
- ~~both paralog answers rest on a paper that also feeds `published_compensation`~~ — **withdrawn 2026-11-17**: one does, through two dimensions, and the other does not. The flag this rested on was hand-set and unchecked; it is now derived from the report.

**Unchanged by all of this:** every existing figure. Same cache date, same arm — CDKL5 still ranks CDKL2 #1 at 0.653 contested by CDKL1 alone, and run B of the ablation still puts CDKL1 0.584 over CDKL2 0.542 with a 0.346 overlap. 1,008 tests pass at this point in the work, 7 ignored, lint clean (1,018 after the 2026-11-17 fixes).

---

## 2026-11-16 (later) — Phase 2 audited and its criterion measured in both halves (`D-071`)

All figures from one run on cache date **2026-11-16**, `main` at `4332d1d`, both `--structures` and `--redundancy` passed (`D-028`).

**Audited:** every item in `ARCHITECTURE.md` §9's Phase 2 build list. All ship except one: `--structures` staged **27 distinct AlphaFold models** (54 PDB files, two per protein; the directory holds 55 entries and that is not the same count), `--redundancy` loaded 35,108 pairs, the upregulation ceiling and Engine P are in. **Engine K's `degree normalization` is not built** — there is a promiscuity filter and an identical-score collapse detector that down-weights, which is a different thing. Dimension 1 is Ensembl Compara's alignment identity plus a hand-coded +0.15 same-family bonus, not a local BLASTP, which is not installed.

**Measured, the criterion's two halves:**
- **computed-evidence ranking — not decidable**, reproducing `D-047` exactly: CDKL1 0.584 over CDKL2 0.542, intervals overlapping by 0.346, lead contested by 22 of 25. **And no experiment settles it**: a cited dimension is dropped in that arm *because* it is cited, so its weight is permanently in the ceiling; CDKL2's best achievable floor is 0.425 against CDKL1's best achievable ceiling of 0.529, short by 0.104, with the reverse order unreachable too;
- **reaching allopurinol** — the paralog clause is met (Layer 1 puts CDKL2 first unaided, decided against 24 of 25) and the compound clause is not: blinded, **the paralog route** does not reach allopurinol among the 13 literature and 6 signature compounds for CDKL2. Curated, it arrives through the compiled-in Rarebase row that names the pair.

**Built:** `bench/ablation/dimension_ablation.py` now prints what would settle a contested order — in both directions, for the baseline and for the criterion's arm separately, hardest rival first, with the count of rivals shown out of the total and each unscored dimension's own reason beside it. It carries a self-check that fails the run if the arithmetic, the boundary cases or the rounding direction is wrong; mutation-tested against three deliberate errors.

**Corrected in this entry, after review.** Three claims in the first draft were wrong and are retracted here rather than quietly edited:
- the ±0.034 settlement was filed under half 1. It is about the **baseline** order, which is half 2's paralog clause. Half 1 cannot be settled by any assay (above). This is `D-019`'s population error;
- "allopurinol is absent from the candidate set" is **false** for the blinded run: `[Engine P] ALLOPURINOL -> XDH | APPROVAL` is printed by the same command, and Engine K's audit lists it at #7077. The true claim is the narrower one about the paralog route;
- "0.035 matches `D-047`'s 0.034 independently" was neither independent (same formula, same quantity) nor correctly rounded. The exact value is 0.0345103; `<` bounds now round down and `>` bounds up so a printed rule is never looser than the real one, which restores 0.034.

**Not verified:**
- whether a local BLASTP would place dimension 1 differently. It would change dimension 1 for every pair, so every composite in `D-030`/`D-044`/`D-047` would need re-measuring before being quoted again. Flagged for a human rather than done. The earlier reason given here — that every figure is a share of a weight vector summing to 1.0 — is `CLAUDE.md`'s argument against an **eighth dimension** and does not apply; retracted;
- `WEIGHTS` in the ablation script is a hard-coded copy of `crates/layer1/src/paralog.rs`, **not** recomputed from the JSON as this entry first said. What is recomputed per run is each composite, and the script aborts if the copy fails to reproduce the Rust.

**Opened:** `OQ-31` — Layer 3 audits Engine P comparators only when the compound is named `OXYPURINOL` or `D-RIBOSE`, so allopurinol's absence downstream is partly that allowlist and not the evidence. Not changed here; it moves Layer 3's output and needs its own A/B.

**Not done, and not doable in code:** the criterion itself. Half 1 needs a computed (non-`primary`) source for `substrate_overlap` and `published_compensation` — not a wet lab. Half 2's compound clause needs the Rarebase screen published; **`OQ-24` is not the lever** and citing it here was wrong, since `OQ-24` is the two ADSS2 papers (`D-057`) and allopurinol → CDKL2 is already sourced to this project's own screen document. Tuning weights until CDKL2 wins stays barred.

---

## 2026-11-16 — `main` did not compile, and the fix had to preserve every cache key

Found while merging `main` into `graded-slot3-transfer` to resolve `#35`'s conflicts.

**`origin/main` does not build.** The dependabot bump to `sha2` 0.11.1 (`#31`) was merged without the breaking change it carries: `finalize()` now returns a `hybrid_array::Array`, which does not implement `LowerHex`, so the `format!("{:x}", ..)` in `CacheKey::digest` stops compiling. `cargo check -p dr-sources` on `origin/main` fails. This is not a conflict between the branches — `cache.rs` is byte-identical on both — and it equally blocks `#36`.

**The fix had to reproduce the old bytes exactly.** `digest` builds the cache key, so the encoding is part of invariant 4: a replacement that is merely plausible — uppercase, unpadded, truncated elsewhere — compiles, passes every other test, and silently orphans every response in `.dr-cache`, after which a run re-fetches everything and reads as slow rather than broken. `hex_lower` writes `{b:02x}` per byte, which is what the dropped impl wrote.

**Verified against data already on disk, not against a recomputed expectation.** The query `https://rest.genenames.org/fetch/symbol/CDKL5` must key to `hgnc/2026-10-18/0a6a9ac6dbc31c26dc43f8937b219455.json`, which is a real cached HGNC record; a second URL (`ADSS1`) matched its own file by the same construction. `the_cache_key_encoding_still_finds_a_response_already_on_disk` pins it.

**Verified:** 888 tests pass, 7 ignored; clippy clean under `-D warnings`; fmt clean.

**Not verified:** whether any other crate formats a digest through a trait the bump removed. `format!("{:x}"` appears once in the workspace, and `cargo clippy --workspace --all-targets` is clean, so a second site would have to be unreachable from a build to hide.

---

---

## 2026-11-16 — the evidence store, and Phase 1's criterion measured in both arms (`D-069`, `D-070`)

**Built:** `crates/store`, the `sqlx` + SQLite evidence store `ARCHITECTURE.md` §8 specified and `D-021` deferred as `OQ-7` — §8's last unbuilt Phase 1 row. `--store <path>` records every Layer 3 report produced by `layer3 run` and `bench run --live`: the whole report as JSON, one row per candidate with its accessions, regulatory status and four slot states, and one row per citation. `dr store runs|pmid|gene|compound|report` reads it back, in table, CSV or JSON. Genes are indexed under every name they have carried, so a query by a retired symbol resolves and says so.

**Verified:** 898 tests pass (11 new), 7 ignored; clippy clean under `-D warnings`; fmt clean. The store tests run over **two real anchor reports captured from live runs** rather than struct literals, which is `D-038`'s lesson applied to a new component. Measured 2026-11-16, both anchor arms recorded into one store, 100% cached in both, only `--no-curated` differing:
- curated: 2 emitted and 47 withheld candidates; `store pmid 36058289` returns 4 citations, naming Slot 2, Slot 3 and counter-evidence on the emitted metformin -> ADSS2;
- blind: 0 emitted, 48 withheld; the same PMID returns the counter-evidence record only;
- `store gene ADSS` resolves to `NCBIGene:159` and reports the match as a retired symbol.

**Measured, Phase 1's §9 success criterion (`D-070`), the first time it has been checked as four separate claims:**
- surfacing Cheng 2022 and Silvestre 2024 — **met blind**, retrieved by Engine L with no hints;
- resolving the ADSS isoform ambiguity — **detected blind, resolved only curated**; blind it reports `unresolved`, "matched via pre-rename/alias symbol ADSS";
- emitting both anchors four-slot-complete — **curated only**; blind both abstain `AllWithheld` with Slot 2 empty, reproducing `D-044`;
- scoring against MATRIX — the instrument works in both arms, `differentiating_pairs` empty in both (`OQ-5` unchanged).

**Found by adversarially reviewing the change, and fixed before merge (`D-069`):** a gene query returned a candidate once per accession it matched, so a case whose disease gene and target both answered to the queried name reported **27 rows for 16 recorded candidates**; and `pmid_of` indexed any `pmid` found anywhere inside a provenance record, which would index a cited contradicting paper as the source of a claim. Both are the "a count that looks like a finding" class. The first is now one `IN` query keeping row identity (two real records for one pair must both survive), the second an exhaustive match with no catch-all, so a new `Provenance` variant cannot inherit a guess.

**Merged with `D-067`/`D-068` on 2026-11-16, which the tests caught twice.** `pmid_of`'s exhaustive match stopped compiling on the new `Provenance::FigureReading`, which is what it was written to do; it is now indexed by the paper the figure came from. And `D-067` added a required `tissue_basis` to `Candidate`, so the captured anchor fixtures no longer deserialized. They were **re-captured from live runs** rather than given a serde default: the fixture's value is that it is a real report, and defaulting a required field to keep an old capture readable would have made the type lie about what was measured. Both anchors still emit, each with `tissue_basis: matched`, so the transfer path does not touch them.

**Not verified:**
- no cohort or cross-run queries (`OQ-3`), and a store written by a later schema is refused rather than migrated;
- a withheld candidate records only its counter-evidence, so a PMID count is **complete for emitted candidates and partial for withheld ones**; the table output prints that caveat and a reader should not quote it as "everything that used this paper";
- whether re-reading the two anchor PDFs (`OQ-24`) would close the emission half blind. Nothing here predicts it.

**Also corrected:** `CLAUDE.md` and `ARCHITECTURE.md` both still listed `sidecar/paperqa/` as a planned Python boundary. `D-021` made it moot on 2026-10-22 — Engine L passed its week-one test without it — so the documents promised a dependency the project had already decided against. Python is allowed in two places, not three.

---

**Verified:** 944 tests pass, 7 ignored; clippy clean under `-D warnings`; fmt clean. The merge itself was two documentation conflicts, both "keep both entries" in newest-first order: `D-068`/`D-067` above `main`'s `D-066` in `docs/decisions.md`, and the two 2026-11-14 entries above `main`'s 2026-11-08 entry here.

**Not verified:** no benchmark was re-run on the merged tree, so `D-067`'s A/B figures remain the ones measured on the pre-merge binary. Nothing in `D-066` touches the transfer path, so they should hold; that is reasoning, not a measurement.

---

## 2026-11-14 — a tumour-line L1000 hit fills Slot 3 at its measured weight, above a threshold the run sets (`D-067`, `D-058` steps 1 and 5)

**Built:** `dr_core::transfer` holds `D-063`'s weight table, `TransferThreshold`, `TransferPolicy` and `TissueBasis`. `SlotFailure` gains `TransferBelowThreshold` and `TransferThresholdNotSet`, and `Candidate` carries its tissue basis. `dr_sources::l1000_cells` loads GEO `cell_info` (`--l1000-cell-info`). `dr_layer2::transfer` decides whether a hit carries a weight and reports a `TransferGap` when it does not; for landmark hits in tumour lines it fetches the gene's rank with SigCom `fetch/rank`. Slot 3 rule 3a admits a weighted transfer under `--transfer-threshold`. Refused transfers become `transfer_leads` on the target's proposed screen. An Engine L candidate takes Slot 3 from Engine S's evidence for the same pair. The bench tally gains `transfer_not_admitted`.

**Verified:** 943 tests pass, 7 ignored. Clippy is clean under `-D warnings` and fmt is clean. Three-arm controlled A/B on 2026-11-14 (`D-067`):
- the anchor reports are identical across all arms;
- generated-set metrics are identical, and 31 of 32 entry reports match apart from the new field;
- 46 distinct tumour-line hits reach a Slot 3 decision, 2 carry a weight (both on BM-M032 at 0.020), and 1 is on an approved drug (pivmecillinam);
- with the threshold at 0.020 that drug's Slot 3 fills, and it stays withheld on Slots 2 and 4.

Arms A and C replayed arm B's cache in full.

**Not verified:**
- weights for `bing` genes (41 of the 46 hits);
- weights for lines GSE92742 does not list (2 hits: TMD8 and NCIH1573);
- weights on strong hits rather than all compounds;
- the threshold, which is the team's (`D-058` step 5).

The A/B ran on the pre-merge binary. The figure tier merged afterwards is off by default and was not exercised.

**Observed, not fixed:** on long `bench run --live` entries, stderr prints "! and N more, identity not recorded" once the run has recorded 256 absent answers. On this run the first 256 were recorded and every later absent counted as dropped (BM-M020: 41 recorded, 372 dropped). N therefore counts answers, not failures, while reading as failures.

**Status:** in review as PR #35, together with `D-068`. Not merged. It conflicts with #34 (`D-066`) at the top of `docs/decisions.md`; the fix is to keep both entries. The A/B's raw JSON was kept only in session scratch space, so these figures can be rechecked only by re-running the three arms on a single cache. The commands are in `CLAUDE.md`'s reproduce block.

---

## 2026-11-14 — figure readings as their own tier (`D-068`, `D-058` step 4)

**Built:** `Provenance::FigureReading` and `EvidenceTier::FigureReading`, above `Inferred` and below `Computed`, with no transition to `Primary`. The figure reader in `dr_sources::figures`: PMC figure files via BioC's `file` infon, free-copy PDF pages via `pdftoppm`, images cached with their hash, and a schema-constrained model reading cached by the whole request. Verification and the trust gate in `dr_layer2::figure`, wired into Engine L under `--extract --figures`. The figure gold-set format and scorer: `dr_bench::figure_gold`, `bench/extract/figure_gold.yaml` and `dr extract figures`.

**Verified:** 922 tests pass, 7 ignored, and clippy is clean under `-D warnings`. End-to-end offline tests run read_pair → image → reading → verify → gate over a seeded cache. With trust unmeasured, the reading is reported and not admitted; with a measured trust above the bar, it fills Slot 2 at `FigureReading`. The CLI scores a synthetic gold row, writes a trust score, and refuses a score for another reader. The PMC figure URL pattern was checked by one `HEAD` request (PMC10689064, 301 then 200 `image/jpeg`).

**Not verified:** no live image download and no live model call, so the prompt has never read a real figure. No gold rows exist (`OQ-30`), so the trust is unmeasured and no figure reading can fill Slot 2. The bar has no default and is the team's to set. Panel detection is a legend-text heuristic. JATS free-copy figures are not read.

---

## 2026-11-08 (session 9v, third pass) — L1000's only fold change, measured (`D-066`)

**Measured** with `bench/calibration/l1000_level3_fold_change.py`. It made 2.31 GB of range reads of the LINCS 2020 level-3 files for NEU, NPC, SKB and SKL, and streamed `instinfo_beta.txt`, keeping those tissues' rows.
- In NEU, NPC and SKB, two halves of one experiment on an approved drug disagree on a 2-fold move by a median 2.4-fold, and agree on its sign 63–65% of the time against 52–56% for a different compound.
- SKL replicates well only because its multi-plate conditions are potent anticancer drugs.
- Neither anchor drug is profiled in usable wells.
- The recommendation is not to build a Slot 2 route on level 3. The human agreed on 2026-11-13, which closes `OQ-16`.

**Verified:** the consolidated script reproduces every figure from the three exploratory scripts it replaced, over the same plate files.

**Not verified:**
- other baselines than the plates' vehicle median;
- more than one seed;
- whether replicate plates share a batch;
- whether neurons express enough glucocorticoid receptor for the dexamethasone control to be fair.

The 2.31 GB of plate files sit in `target/l1000-probe/`, outside the repository and `.dr-cache`.

---

## 2026-11-08 (session 9v, second pass) — the human's three answers to `D-062`'s open items (`D-065`)

**Decided by the human:** a failed replication test leaves Slot 3 unfilled; a direct-screen measurement counts as support under the majority rule; the replication correction is one family across the whole case.

**Built:** `evaluate_counter_evidence` takes the direct measurements of the pair, each counting as one supporting unit and named in the summary; Engine S splits into `gather_engine_s` and `finish_engine_s`, and `run_live_case` runs `replication::correct_across` over every target's tables before any tissue drug is chosen. Two new tests. 887 pass, 0 fail, 7 ignored; clippy and fmt clean on Rust 1.99.1.

**Verified by controlled A/B, 2026-11-08, only the binary differing:** generated-set report byte-identical and anchor report identical, because no tissue drug replicated before and the one direct screen has no opposing relation (`D-065`).

**Not verified:** that one screen measurement should weigh the same as one publication, which is the plain reading of the decision and not something measured.

---

## 2026-11-08 (session 9v) — the two rules the human chose, reviewed and corrected; the tissue weight; free copies (`D-062`, `D-063`, `D-064`)

**Reviewed before any PR.** Four independent reviews, one per piece, and every finding below is fixed and tested:
- **Replication** used a fixed 5% chance rate. Genes are not equally variable, so AGT (19.6% of neuron signatures in that tail) "replicated" by chance and CDKL2 (0%) never could. The tail is now each gene's own most extreme 5% and the chance rate its actual share. A `fetch/rank` reply must carry one rank per requested signature, the cache key carries a digest of the batch's ids, and `passes()` compares against `MAX_Q` and not a threshold in the data.
- **Contradiction** counted a relation twice when PubTator returned it under two of a gene's symbols (`ADSS2` and `ADSS`). The build error now names a contradiction even when other slots are unfilled. A report without the supporting relations does not deserialize.
- **Free copies** had 15 findings, the worst two being that an Unpaywall redirect could carry the contact address to another host, and that common heading and legend layouts let a Discussion or legend number through as Results. All are fixed (`D-064` lists what the route now does).
- **The records** overstated several things; `D-062`, `D-063` and `D-064` are rewritten against the evidence.

**Verified by controlled A/B, 2026-11-08, one cache date, only the binary differing, 16 of 16 entries in every arm:** every METRICS line and the anchor report identical; 143 of 479 eligible candidates contradicted with and without the one-relation-once fix; eligible Slot 3 fills 8 → 0 under the reviewed replication rule (`D-062`).

**Also verified:** 885 pass, 0 fail, 7 ignored, in three consecutive full runs; clippy and fmt clean; a full test run leaves nothing in /tmp, because every test's temporary directory is now removed when it ends. `D-064`'s 8-pair measurement re-run on 2026-11-08 with the fixed code. `D-063`'s figures checked against the probe's output by a reviewer.

**Not verified:** that repeat signatures are independent, which `D-063` measures to be optimistic; the PDF splitter beyond three PDFs and the eight probe pairs; the two ADSS2 numbers and the "Cheng et al. 2022 Fig 3" attribution, which wait on the human pass (`OQ-24`). **Not changed:** the items under `D-062`'s "Open for review", which are the human's to decide.

**Resume here.** Five PRs, stacked, opened 2026-11-08 at the human's request:

| PR | Branch | Base | Holds |
|---|---|---|---|
| #19 | `opposing-literature-blocks-only-when-it-outnumbers` | `readme-install-and-architecture-diagram` | majority rule and its review fixes |
| #20 | `tissue-hit-fills-slot3-only-when-it-replicates` | #19 | replication and its review fixes |
| #21 | `measure-cancer-line-transfer-to-neurons-and-muscle` | #20 | the `D-063` calibration probe |
| #22 | `read-free-copies-of-papers` | #21 | free copies and their review fixes |
| #23 | `contradiction-majority-and-replicated-tissue-hits` | `ci-coverage-dependabot` | the merged #18, #19–#22 merged with the CI tests updated, the temp-dir fix, these docs |

1. **Review and merge is the human's.** A fix to a lower PR goes on its branch and is merged up the stack, as the review fixes were.
2. **`main` holds only #13.** PRs #14–#18 were merged into each other's branches, so `main` lacks `D-058` onward. That is the human's to resolve.

---

## 2026-11-06 (session 9u, fourteenth pass) — counter-evidence reads the literature it was always handed empty (`D-061`)

**Verified:** all three production calls of `evaluate_counter_evidence` passed `&[]`, and `run_engine_l` dropped the opposing relations at its direction filter. Fixed by carrying them as `CounterLiterature` on the Layer 2 report, with the response's provenance replacing `Utc::now()`. One new test, plus the existing ones migrated to the state. 500 pass, 0 fail, 7 ignored. clippy and fmt clean.

**Verified by controlled A/B on top of `D-060`, same UTC date, 100% cache replay:** both labeled sets' reports byte-identical. From per-case JSON: 909 of 1,989 candidates contradicted (45.7%), 253 of 479 eligible, anchors not contradicted.

**Not decided:** whether one opposing relation should outweigh many supporting ones, and how the tally should show a contradiction (`OQ-28`). **Not changed:** the four hand-written audits, which still match compounds by name, and the pathway call site, which now reports `NotSearched` rather than fetching relations for pathway nodes.

---

## 2026-11-06 (session 9u, thirteenth pass) — Engine S asks for neuron and muscle signatures (`D-060`)

**Verified before building:** SigCom serves NEU (4,452 chemical signatures), SKB (2,517, matching GEO) and SKL. It labels SKB and SKL `skeletal muscle organ`. `/enrich/rank` accepts a `signatures` list, and on CDKL2 the restricted call returns neuron hits that the unrestricted ranking puts at 212th and below.

**Built:** `lincs::tissue_matched_cell_lines` (brain: NEU; muscle: SKB, SKL), the signature-list URL, the restricted body and a cache key distinct from the unrestricted one, a refusal for a list at its ceiling, a second ranking in `run_engine_s`, and the term `skeletal muscle organ` in `classify`. Two new tests. 499 pass, 0 fail, 7 ignored. clippy and fmt clean.

**Verified by controlled A/B, both arms on UTC date 2026-11-06:** arm A was a 100% cache replay with metrics identical to the `D-056` run; arm B made 159 live requests, all new queries. Considered 1,937 → 1,989, eligible 471 → 479, eligible with Slot 3 filled **0 → 8**, METRICS identical on both sets. The 8 were named from per-case `layer3 run --format json`.

**Not verified / open:** all 8 rest on hits with FDR 0.48–0.89 (`OQ-27`), so the Slot 3 fills are retrieval working and not yet evidence. Whether neurons agree with brain biology better than cancer lines is `OQ-26`'s measurement, not done.

---

## 2026-11-06 (session 9u, twelfth pass) — the calibration survey, which found the tissue data `OQ-14` said did not exist

The human approved step 1 of `D-058`: survey what calibration data L1000 already has. Result recorded as `D-059`.

**Verified, from L1000's GEO metadata** (`GSE92742`/`GSE70138` `cell_info` + `sig_info`, 13 MB, fetched 2026-11-06 into the gitignored `data/benchmark/l1000_meta/` with a `FETCHED_ON` stamp): non-cancer iPSC neurons carry **2,659** compounds, neural progenitors **3,651**, primary skeletal muscle **2,570**; of those, **2,260 / 3,265 / 2,569** also have a tumour-line profile at the same dose and time; at least **200 / 424 / 386** are on Every Cure's US-approved list, and **179 / 404 / 386** of the approved ones are calibratable. One command reproduces every figure: `bench/calibration/l1000_tissue_overlap.py` (new throwaway probe; `duckdb` for the drug-list read).

**Verified — this withdraws `OQ-14`'s premise.** "L1000's panel has no brain or skeletal-muscle line" rested on cache counts (0 muscle, 19 brain/CNS records). The neuron lines have no `primary_site` in GEO's metadata; SigCom labels them `central nervous system` and the cache already holds 14 NEU signatures, one of them `D-032`'s spurious `BRD-A32241587` emission. Engine S simply never asks for these cell lines.

**Verified — per-signature level-5 files are fetchable per query, and are directions.** One file fetched to the session scratchpad: HTTP 200, 217,071 bytes, 12,327 genes, values are characteristic-direction coefficients (−0.058 to +0.045). Fine for calibration and Slot 3; cannot fill Slot 2.

**Not verified:** that SigCom serves the SKB/SKL muscle signatures GEO lists (none in our cache); the transfer weight itself (no expression values read beyond one file); how many of the generated set's 471 eligible candidates have a neuron or muscle signature. The approved counts are a name-match lower bound, not identities. Not done: no pipeline code changed.

---

## 2026-11-06 (session 9u, eleventh pass) — nearby evidence at a measured weight: decided, not built

The human proposed better paper reading and graded use of evidence from less relevant tissues, and decided four questions (`D-058`): free copies outside PMC, figure numbers counted at a lower trust tier, tissue-transferred evidence emitted above a threshold and screened below it, and **weights measured from data, never chosen**. Recorded only. **No code was written.**

**Verified — the chosen paper route does not reach `OQ-24`'s two papers.** Europe PMC REST, 2026-11-06: PMID 36058289 and 40638403 both `isOpenAccess=N`, `inPMC=N`, `hasPDF=N`, only link "Subscription required". Probe JSON was written to the session scratchpad, not to `.dr-cache`.

**Not verified:** Unpaywall, which needs a contact email per request and none has been agreed; whether any dataset overlaps enough compounds across tissues to measure a weight (`OQ-26`); the size of L1000's neural-cell coverage beyond the 19 cached records.

---

## 2026-11-06 (session 9u, tenth pass) — where the three built-in anchor numbers actually came from

Asked by the human while reviewing a status report: are the hand-entered anchor measurements from data they supplied, or from something a session found online? Traced all three (`D-057`).

**Verified — one of three has a source in this repository, and it is the human's own study document.**

| number | site | source |
|---|---|---|
| allopurinol → CDKL2 **2.53x** | `ScreenLibrary::builtin()` | **`data/Edited Potential N=1 … Allopurinol in CDKL5 Deficiency Disorder.pdf`**, Figure 1 caption, verbatim. Same PDF gives the glutamatergic-neuron model, `10 uM`, `24 h`, Rarebase PBC |
| metformin → ADSS2 **1.80x** | `CURATED_LITERATURE_MEASUREMENTS[0]` | **none found.** The ADSS1 summary names PMID 36058289 and the `ABclonal A6516` antibody check, states the direction and the mRNA/protein concordance, and gives no magnitude, no p-value, no figure number |
| imeglimin → ADSS2 **1.68x** | `CURATED_LITERATURE_MEASUREMENTS[1]` | **none found.** Neither `imeglimin` nor PMID 40638403 appears in any file in `data/` |

Method: `unzip -p` plus `sed` over the six Office files' XML, `pdftotext` over the two PDFs, grepped for each magnitude, each PMID, `log2`, each padj, `0.059`, `10 uM`, `24 h`, `NGN2`, `ABclonal`, `A6516`. `git log -S` dates all three to `6ceedb5`, 2026-10-22.

**Verified — `D-055`'s "a human plainly did read the full paper" is withdrawn.** It argued from the antibody catalogue number in the curated comment. That detail is in the ADSS1 summary document, which cites the paper's Methods sections 2.10 and 2.11 for it, so it evidences a document we hold rather than the paper's figure. The code's `locus: "Fig 4 & Methods"` has no source I can find: "Methods" matches the summary, "Fig 4" appears nowhere. **So the two ADSS2 numbers are unsourced, not merely unauditable.**

**Verified — "both anchor emissions rest on those two numbers" was wrong in seven places.** The CDKL5 emission rests on the screen row. One consequence is load-bearing and corrected: `D-048` justified `Unstated` being reported rather than gated by saying gating costs "two emissions"; `ScreenEntry` has always carried `dose` and `timepoint`, so it costs **one**. The decision stands with its cost halved.

Corrected: `D-048`, `D-055`, `OQ-24` (widened — confirm each number against its figure or delete it; the screen row needs the collaborator to publish instead), `CLAUDE.md` (three claims plus a new rule under "Never fabricate a citation"), this worklog in two places, `crates/layer2/src/literature.rs`, `crates/core/src/evidence.rs`, and two tests.

**Not verified — whether the two numbers are right.** Nothing here says they are wrong, and the direction each asserts is in both abstracts. What is established is that this repository cannot say where either magnitude came from. **Also not done:** no code behaviour changed, so no figure in this file moves; the 497/0/7 test state and every benchmark number are unaffected.

---

## 2026-11-06 (session 9u, ninth pass) — non-US approvals, and the source that did not fix the case that motivated it

Both halves of `OQ-18` were decided by the human and implemented (`D-056`): **non-US approvals resolve and are emittable; OTC monograph products stay non-emittable.**

**Verified — and measured before building, which changed what I could promise.** EMA's centralised register does **not** mean "approved in the EU". 2,310 human products, 1,564 authorised, weighted to new actives, biologics, orphan and advanced therapies; old generics are authorised nationally and are absent:

| query | centralised register |
|---|---|
| ganaxolone | **authorised** (Ztalmy, `EMEA/H/C/005825`) |
| metformin | 24 rows, every one a **combination** |
| allopurinol | 1 row, a **withdrawn** combination |
| nabumetone | absent |
| **imeglimin** | **absent** |

**So EMA did not fix imeglimin**, which is the case `OQ-18` was opened about: it was never filed centrally, so it is still `Unresolved` while carrying a curated Slot 2 effect on ADSS2. Opened as `OQ-25` (PMDA). I reported this before writing the loader rather than after.

**Verified by controlled A/B, same cache date, only `--ema` differing:**

- **eligible population 453 → 471**, +18 across 8 of 11 entries — eighteen compounds the tally called "not approved drugs and never eligible" are drugs the EU authorised
- **every METRICS line identical**: abstention 100%, emissions 0, recall `@1 0.0%`, negatives 19/19/0. Slots 2 and 3 still block all of them, as `D-037` predicts
- **anchors unchanged**: recall `@1 50.0%`, MRR 0.500, 1 emission

So this corrects what the per-slot tally *claims*, not what is emitted.

Built: `RegulatoryStatus::ApprovedOutsideUs`, `NonUsJurisdiction` (**no US variant**, so the state cannot contradict itself), `CompoundAccession::ema_product` (`EMEA/H/C/` only — 400 of 2,759 product numbers are veterinary), `is_emittable()` kept **separate** from `is_approved()` so the three callers asking about FDA approval were not silently moved (`D-034`), `dr_sources::ema` with a three-state `EmaMiss`, and `EmaLookup` as a required argument and a state rather than an `Option` (`D-028`). EMA publishes no per-query API, so the register loads from a path like the paralog screen and the file's own timestamp dates the claim; the provenance line prints on every run, because "no non-US approval found" and "no non-US register loaded" are different claims (`D-023`).

**Not verified — an emitted non-US candidate has never been read by a clinician.** That is the cost of the decision: a candidate may now be a drug no US prescriber can write for. The mitigation is that `summary()` leads with the jurisdiction and contains `NOT FDA-approved`, and that `is_prescribable_in_the_us()` is a method rather than a comment. Whether that is loud enough is unmeasured.

**State:** 497 tests (was 484), 0 failures, plus **7 `#[ignore]`d** because they read the gitignored `data/ema/` register — they pass under `--ignored`, and the matcher itself is covered by a committed fixture in EMA's real layout (`bench/ema/make_fixture.py`), because a test that silently returns when its input is missing is `D-020`'s defect in a test harness. clippy `-D warnings` clean; fmt clean. New dependency: `calamine` (Rust, xlsx reader) in `dr-sources`.

---

## 2026-11-06 (session 9u, eighth pass) — the two unread ADSS1 sentences, read

**Verified — both sentences are the same sentence, and both refusals are right** (`D-055`). `D-050`'s funnel surfaced 2 magnitude-bearing statements about a pair on ADSS1 that nothing had read. Read now with `--extract` on `cases/adss1.yaml`: `2 statement(s) about a pair | 2 read by the model | 0 verified`, and `why_no_reading()` correctly attributes the zero to refusals rather than to the literature.

Both are PMID 40638403's one sentence — *"Adenylosuccinate (S-AMP) … increased 2.98-fold after treatment with imeglimin"* — offered under two pairings, because PubTator tags `Adenylosuccinate` as a chemical and the funnel therefore tried the metabolite as a candidate **agent**:

- imeglimin → ADSS: refused, **Rule 4** — "the only magnitude belongs to the metabolite adenylosuccinate (S-AMP), not to ADSS transcript, protein or activity".
- adenylosuccinate → ADSS: refused, **Rule 1** — "adenylosuccinate is not the agent here", plus Rule 4.

This is the measurand requirement (`D-043`) working on live anchor data, in the one paper where accepting the number would have built an anchor's Slot 2 out of a metabolite pool.

**Verified — and chasing that refusal found something larger.** Both curated Slot 2 measurements are unauditable from inside the system. `pubtator fulltext` on both PMIDs returns `pmcid -`, `body_text false`:

| | metformin, 1.80x (36058289) | imeglimin, 1.68x (40638403) |
|---|---|---|
| PMC full text | none | none |
| magnitudes in retrievable text | **0** | 1: `2.98-fold`, the metabolite |
| abstract | "up-regulated … ADSS" | "elevated" |

Neither 1.80x nor 1.68x appears anywhere the pipeline can reach. **Not an accusation** — the metformin curated comment names the antibody by catalogue number (`ABclonal A6516`, residues 1–280), which is methods detail, so a human did read the full paper. It is an auditability finding: the only record of either number is a PDF nobody in this system can open, which also means `OQ-13` can never rescue these two pairs. Opened as `OQ-24`; one human pass closes it and `D-048`'s two `Unstated` conditions together, since they are the same two measurements.

**State:** 484 tests, 0 failures; clippy `-D warnings` clean; fmt clean. Docs only in this pass.

---

## 2026-11-06 (session 9u, seventh pass) — the extraction run `D-048` owed, and ten failures that were not failures

**Verified — the extraction route re-measured under `D-048`'s two new schema fields** (`D-053`). 40 of 40 gold rows, `claude-opus-5-5` at effort `high`. **0 false positives on 22 of 22 wrong rows, for the second independent run under a changed prompt**, and measurand 100%. Precision **54.5% against the hand-read row, 81.8% as a true reading**, against `D-045`'s 64.3%/92.9%; recall 33.3% exact, 50.0% truthful.

Precision fell because proposed volume dropped 14 → 11, not because anything became wrong — the same numerator of disagreements over a smaller denominator. The cost is attributable by reading the per-row refusals rather than by the aggregate: rows **12, 13 and 37** are declined **solely** for stating no system, which is `D-048`'s rule 7 and did not exist in the old prompt. That is exactly the +3 misses.

**Not verified — those three refusals cannot be scored as correct** (`OQ-23`). `MeasuredEffect::context` is required and non-empty, so refusing a magnitude with no stated system is the contract working; but the gold set's `verdict: usable` is the quadruple and records no system, so it counts a correct refusal as a miss. **Recall from this gold set is a floor, not a rate.** The fix is what `D-045` already did for the condition axis and it needs a human to re-read 40 passages.

**Row 21 reproduced**, which promotes it from noise to a failure mode: both runs pick the article's ~2-fold preliminary n=3 value over the n=12 replication the gold row quotes. Nothing in the schema asks which of two magnitudes for one experiment supersedes the other.

Both runs are one run on one cache date. Two point estimates, not two rates.

**Verified — `D-052`'s "10 failed" were ten answers** (`D-054`, closing `OQ-22`). All ten are 404s from AlphaFold, five each on BM-M001 (DMD) and BM-M007 (RYR1), and `D-029` had already decided that a 404 is an answer — `openfda` depends on it. `get()`'s `inspect_err` bumped `failures` on every `Err`, so a successful "no such record" was reported as a failure: `D-037`'s defect in a counter rather than a tally, where the name asked a different question from the code. The instrument built to end the discarded-outcome class had discarded two outcomes of its own — the identity of what failed, and whether it was a failure.

```
16 entr(ies) in 1m 12s | 7379 request(s): 7369 cached, 10 live, 10 absent (100% cached)
absent (the host has no such record, an answer): Other("AlphaFold") 10
```

**Verified — and the real cost was underneath, and is permanent.** `P21817` (RYR1, 5,038 aa) returns 404 from AlphaFold while `P11532` (DMD) and `P46939` (UTRN) return 200; the RYR family is ~5,000 aa throughout and AlphaFold DB excludes sequences that long. So dimension 2 is **unscorable** for the RYR paralogs, and by `D-047` those candidates carry 0.10 of composite weight that can never be narrowed — a structure that does not exist, not missing data. An unscorable dimension and an unscored one are different claims and the interval cannot tell them apart.

Built: `FailureKind` (4 states, split by who owns the fix, which is `D-029`'s reasoning as a type), `TrafficCounts::absent`, `FailedRequest`, `FailureLog` capped at 256 with `dropped` carried. Answers are counted, not listed. The generated-set report is **byte-identical** to the pre-change binary.

**`OQ-21` is closed as "no framework"** (`D-054`). Three questions have ever been asked of this output — is the run hung, how much was live, what failed — and typed records on the instrument answer all three. A span tree would have recorded all three and surfaced none, because nothing consumes it; `D-051`'s finding was that the missing thing was a reader, not a framework.

**State:** 484 tests (was 476), 0 failures; clippy `-D warnings` clean; fmt clean.

---

## 2026-11-06 (session 9u, sixth pass) — the controlled A/B, and the new counter's first finding

Closed the comparison `D-048` was quoted without, and the instrument built in the fifth pass paid for itself twice on its first real run.

**Verified — `D-048` moves no metric, now measured rather than argued.** Two live runs of the 32-entry generated set against **one cache date, same flags, only the binary differing** (`D-032`'s requirement for a controlled A/B): arm A a worktree at `1219337` (pre-`D-048`), arm B carrying `D-048`/`D-049`/`D-050`. **All 31 shared entry reports are byte-identical.** Recall `@1 0.0%`, MRR 0.000, negatives 19 scored / 19 rejected / 0 false positives, 0 unlabelled emissions, 100% abstention — identical in both arms. Arm A 1 h 52 m, arm B 4 m 39 s on the cache arm A warmed.

**The single difference is weather.** BM-M020 failed in arm A (`api.fda.gov` 500 on `openfda.generic_name:"PROLINE"`, all 4 `D-029` attempts exhausted) and ran in arm B, which propagates as entries ran 15→16, failed 1→0, all-withheld 10→11, positives scored 12→13, coverage 33.7%→34.8% (30→31 of 89 pairs). The query returns 200 on re-send. It moved toward the arm holding the warm cache, which is the direction the design predicted — so coverage is read first and the metric differences are read only against identical coverage.

**Verified — `D-051` and `D-052` change no report.** Arm B's binary was built at 06:11:52 and predates both. Re-running the same set on current `main` against the same cache is byte-identical to arm B. Checked rather than assumed: the arms were identified by the strings in the binaries (`condition not stated` present in arm B, absent in arm A), not by when they were built.

**Verified — `D-052`'s progress output works, and its first run corrected me.** The live anchor arm prints per-entry and run-total lines on stderr with the report unchanged on stdout:

```
[1/2] BM-001 ran in 0.6s | 63 request(s): 63 cached, 0 live (100% cached)
[2/2] BM-002 ran in 14.7s | 447 request(s): 447 cached, 0 live (100% cached)
2 entr(ies) in 15.3s | 510 request(s): 510 cached, 0 live (100% cached)
```

**510 of 510 cached, 0 live** — that `--live` anchor run was a complete replay, and without the counter I would have reported it as a live measurement. That is exactly `D-032`'s missing figure.

**Not verified — 10 requests per run fail non-retryably and nothing says which** (`OQ-22`). The generated-set run reports `7379 request(s): 7369 cached, 10 live, 10 failed`, all 10 confined to BM-M001 (DMD) and BM-M007 (RYR1), 5 each. Reproducible: two consecutive warm runs give the same counts and byte-identical reports, and a failed fetch is never cached (`D-029`) so the same requests are re-attempted every run. **BM-M007 completes in 0.3s**, which rules out a retried transport failure — `D-029`'s backoff is 0.5s/1s/2s over 4 attempts — so these fail on the first attempt, leaving a 4xx or an unparseable body. Which source and which query is **unknown**: the counter is a total, `bench run --live` is the only command that prints it, and no diagnostic names the request. The report is identical whether they fail or not, so either they are on a path already blocked upstream or this is another discarded outcome; I cannot tell which yet, and 0.14% of requests failing silently is small enough to misread as noise and wrong enough to be worth naming.

**State:** 476 tests, 0 failures; clippy `-D warnings` clean; fmt clean. `main` at `fcc3cf6`.

---

## 2026-11-06 (session 9u, fifth pass) — a live run now says what it is doing, and I had just got that wrong by hand

Built `OQ-21`'s no-dependency half, prompted by getting the diagnosis wrong myself an hour earlier.

**Verified — the instrument was the problem.** A live benchmark arm prints one line and then nothing for one to two hours. Checking on the `D-048` A/B, I reported a run **"stalled on I/O"** — 41 minutes elapsed, 1 second of CPU, blocked in `futex_do_wait`. It was healthy: cache timestamps showed a PubTator write every 2.8 seconds, and my `find -newermt "-10 minutes"` check had silently matched nothing. `D-032`'s fully-cold run was diagnosed the same way, by counting files in `.dr-cache` by hand. Three times today the only available instruments were file counts, `/proc/<pid>` CPU time and open socket lists.

**What shipped.** `Fetcher` carries three atomic counters — cache hits, live fetches, failures — incremented on both the GET and POST paths and read as a `TrafficCounts` snapshot. `since()` makes a per-entry figure a difference of two readings, saturating so an out-of-order reading reports zero rather than a wrapped `u64`. `cache_hit_rate()` is `Option`: `None` when nothing was requested, because a stage that never asked is not a stage whose cache missed everything (`D-023`'s rule applied to a rate). A live failure increments **both** `live_fetches` and `failures`, since "we tried and could not" is not "we did not try".

`bench run --live` now prints a line per entry before and after with elapsed time and that entry's traffic, then a run total. This also answers the second question `D-032` left without an instrument: **how much of a figure was live rather than replayed.**

**Verified — stdout is untouched.** Every progress line is `eprintln!`, and the offline bench arm's stdout is **byte-identical** to the pre-`D-048` binary's output, diffed. So no report, snapshot or redirect changes.

**Not verified / not done.**

- **The progress output has not been seen on a live run.** The A/B occupying the cache and the network was launched with the old binaries, so it cannot show the new lines, and starting a second live run alongside it would have warmed arm B's cache beyond arm A's. Worth doing once the A/B finishes: run the 2-entry anchor arm and read the lines.
- **The framework half of `OQ-21` is still open** and deliberately untouched — a structured event stream wants a schema and a consumer before it earns a dependency in the main pipeline. What changed is that the case that was costing time is covered for free, so that decision is no longer under pressure.
- These counters are **not** provenance (`D-051`): attached to no claim, not persisted, an operator's instrument about the run rather than about the evidence.

**State:** 476 tests (was 471), 0 failures; clippy `-D warnings` clean; fmt clean.

---

## 2026-11-06 (session 9u, fourth pass) — two documents promised a provenance mechanism that has never existed

**Verified.** `CLAUDE.md` said *"`tracing` spans are the provenance trace; structure them accordingly"* and `ARCHITECTURE.md` §8 said *"the span tree **is** the provenance trace"*. **No crate in this workspace has ever depended on `tracing`.** Found by writing a `tracing::warn!` in `D-049` and watching it fail to compile. Nothing configures a subscriber either, so even with the dependency the warning would have gone nowhere.

**The claim is also wrong on the concept**, which is the half that matters, because an unimplemented plan invites someone to implement it and believe they had built the audit trail. Provenance here is `dr_core::provenance::Provenance` on each claim — invariant 2 is what forbids promoting a tier — plus invariant 4's `(source, query, date)` cache, which is what makes a case auditable months later. A span is **not attached to a claim** and **not persisted**, so it cannot do either job. Diagnostics belong on the report types, where `AbstentionStage`, `SlotTally` and now `ExtractionFunnel` already put them, and are then in the emitted JSON.

**What shipped.** Both lines corrected. `D-051` records the withdrawal with the reasoning. A guard test executes the documents — `crates/core/tests/the_docs_do_not_promise_a_mechanism_the_workspace_lacks.rs` fails if either file calls a span tree the provenance trace while no manifest depends on `tracing`, and asserts the replacement claims are still present so a later edit cannot drop both. **Verified it can fail**: re-appending the original sentence makes it fail naming that line, and removing it passes again. The claim survived every review because nothing executes a document; this is now the only thing in the repository that reads these two files.

**What is genuinely missing is a different thing, and it is open as `OQ-21`.** Runtime observability: a live benchmark arm prints one line — `redundancy: 35108 paralog pairs loaded` — and then runs silently for an hour or more, so a slow run and a hung run are indistinguishable, and `D-032`'s fully-cold run was diagnosed by counting files in `.dr-cache` by hand. **Not built here**, because it needs a dependency in the main pipeline and a decision about what the output is for — a progress line a human watches during a two-hour run is a different artifact from a structured event stream, and the second wants a schema and a consumer first. Noted in the question: a `--verbose` progress line on `bench run` needs no dependency at all and covers the "is it hung" case, which is the one that has actually cost time.

**State:** 471 tests (was 468), 0 failures; clippy `-D warnings` clean; fmt clean.

---

## 2026-11-06 (session 9u, third pass) — the extraction funnel was computed and thrown away, and keeping it found two sentences

**Verified — a defect I shipped two commits earlier.** `PairReadings` was built to carry the stages behind a reading, with a doc comment saying exactly why: a zero from a retrieval that never ran looks like a zero about the world. `read_retrieved_papers` kept `readings` and dropped `full_text_read`, `statements_about_pair`, `attempted`, `refused` and `unread`. The report could say "no extracted effect size" and a reader could not tell which of six causes produced it. **Twelfth instance of the class this repo keeps finding** — a check that ran whose outcome never reached the reader. Writing the type that exists to prevent it did not prevent it.

**What shipped.** `ExtractionFunnel` on `TargetCompoundReport`, absorbing `D-049`'s standalone vocabulary field so the two are one object. `why_no_reading()` names the stage that emptied — of its six causes **only two are claims about the papers**. `zero_is_about_the_literature()` is `D-046`'s rule as a predicate, false when nothing ran, any sentence went unread, or the vocabulary was symbols-only; the report prints a note when it is false. Refusals counted per rule, not listed, on `D-042`'s lesson.

**Verified — and the funnel earned its keep on the first run.** `dr --extract ... layer2 run cases/adss1.yaml`, no credential:

```
vocabulary HGNC record for ADSS2 (3 names) | 5 compound(s), 0 unresolved
| 5 paper(s) read | 2 statement(s) about a pair | 0 read by the model
| 0 verified | 2 unread
```

**Two magnitude-bearing sentences about a pair on the ADSS1 anchor, where `D-046` measured zero.** Not a contradiction: `D-046` probed three *named* pairs and found 0 each; Engine L considers every compound the direction filter leaves — five here — so these two belong to a pair that was never tested.

**Not verified, and this matters.** Both sentences are **unread**; nothing is known about what they say and any of the ten rejection rules may refuse them. The claim is only that the route has something to read on this anchor, which the probe could not have told us. **Whether `D-049`'s wider vocabulary is what surfaced them is untested** — that needs the pre-`D-049` binary on the same cache date. This is the first concrete thing the ~$0.61 would buy beyond re-scoring the gold set.

**State:** 468 tests (was 461), 0 failures; clippy `-D warnings` clean; fmt clean.

---

## 2026-11-06 (session 9u, later) — Engine L was selecting sentences with the vocabulary `D-046` had already measured as insufficient

Took the gap the previous entry recorded, because it was the one piece of merged code with a known false-negative source in it.

**Verified — this was not a thoroughness difference.** `D-048`'s extraction stage built its `GeneVocabulary` from the target's accession plus `query_symbols()`. That is the exact pair `D-046` measured as selecting **nothing** on PMID 22028826, the one paper in this project with a known answer: every body passage tags the *mouse* ortholog, so the human accession matches no mention, and the text writes "utrophin", so the symbol `UTRN` matches none either. `D-046` found both defects with a positive control and fixed them in the probe; `D-048` then shipped a production path with the same two inputs. **The miss would have looked like a literature reporting no effect sizes.**

**Verified — what the fix buys, over the cached HGNC records:**

| target | names before | names after | gained |
|---|---|---|---|
| CDKL2 | 1 | **4** | `cyclin dependent kinase like 2`, `KKIAMRE`, `p56` |
| CDKL5 | 1 | **5** | `cyclin dependent kinase like 5`, `STK9`, `EIEE2`, `CFAP247` |
| UTRN | 1 | **5** | **`utrophin`**, `DRP1`, `DRP`, `DMDL` |
| ADSS2 | 2 | **3** | `adenylosuccinate synthase 2` |

Real spellings, not hypothetical ones: `STK9` is CDKL5 in any paper before the 2003 rename, `KKIAMRE` is CDKL2 in the kinase literature, and `utrophin` is the word the paper with the known answer uses. Confirmed live — `dr --extract ... layer2 run cases/adss1.yaml` prints `gene vocabulary: HGNC record for ADSS2 (3 names)` and the record's approved name is in the list.

**What shipped.** `gene_vocabulary` is the one builder and reads the same HGNC record the probe reads, so when the pipeline and the probe disagree about a funnel it is because the code differs and not because they were asking about different genes. `GeneVocabularyBasis` has three states and travels on `TargetCompoundReport`: `HgncRecord`, `SymbolsOnly` (the report prints a warning — a zero there is about our words, not the literature), and `NoPapersRead`, kept separate on `D-023`'s rule that "we did not look" and "we looked with the wrong words" are different claims.

**Why the basis is on the report and not in a log.** `CLAUDE.md` names `tracing` as the provenance trace and **no crate in this workspace depends on it**; nothing configures a subscriber. A warning routed there would go nowhere, which is indistinguishable from no warning. Adding the dependency to carry one line was the wrong trade. Worth deciding properly at some point — the architecture names a mechanism that does not exist.

**Not verified / not done.**

- **Still no measured extraction run**, so the vocabulary's effect on precision and recall is unknown. It cannot be otherwise without the ~$0.61 and a credential. The figures above are vocabulary *sizes*, not sentences selected or papers read.
- **Whole-string matching is unchanged and that is deliberate.** `match_of` compares the whole mention against the name list (invariant 6), so "adenylosuccinate synthase" without the `2`, or "utrophin protein" as one mention, still selects nothing. The fix closes the symbol-versus-name gap only. **The answer to the rest is not a substring test.**
- No benchmark figure moves: the vocabulary is only reached under `--extract`, which is off by default.

**State:** 461 tests (was 454), 0 failures; clippy `-D warnings` clean; fmt clean.

---

## 2026-11-06 (session 9u) — extraction reaches Slot 2, a magnitude names its experiment, and a documented free re-score had quietly expired

Worked the plan from the end of session 9t: make the experimental condition structural, then wire `D-045`'s extraction route to the slot it was built for. Both are done. A third thing turned up on the way and is the most immediately useful finding here.

**Verified — Engine L's Slot 2 had one source and it was a hard-coded table.** `crates/layer2/src/literature.rs` produced a `MeasuredEffect` only from `CURATED_LITERATURE_MEASUREMENTS`, the two compiled-in anchor papers. Every other retrieved paper took a branch returning `None` — the `1,194 of 1,242` Slot 2 failures `OQ-13` records. Meanwhile the `D-045` route ran, scored 0 false positives on 22 of 22 wrong rows, and was consumed by nothing but `crates/bench/src/extract_gold.rs`. `grep` for `VerifiedReading` outside its own module returned two hits, both in that scorer.

**What shipped for that.** `VerifiedReading::to_measured_effect` takes the compound and the `GeneRef` as arguments (invariants 3 and 7 are the caller's), fills `Levels::NotAvailable` (the article states a ratio, not what it was a ratio of), and **refuses a reading that opposes the route rather than re-signing it** — the curated branch does `log2_fold_change.abs()` for an `Up` route, and doing that to an extracted decrease would fabricate an increase, which is `D-033`'s shape. `ExtractionRoute` is a **required argument** of `run_for_target`, `dr_layer2::run_live_case` and `dr_layer3::run_live_case`, not a `Layer2Config` field, for `D-028`'s reason verbatim. `--extract` turns it on; it is off everywhere else.

**Verified — the condition axis, measured over the gold set's own labels** rather than asserted from `D-045`'s "four of five disagreements", which was a statement about one run's errors:

| | count |
|---|---|
| rows whose reading records its experiment | 5 of 40 |
| rows the article reports more than once for the same pair | 4 |
| alternates in total | 4 |
| **alternates with the same measurand as their row, differing only by condition** | **3** |

Three of four rival readings are separable by neither `Measurand` nor `context`. PMID 37545508 is the clean case: GL26 glioma cells, temozolomide, 48 h, one panel, phosphorylated NKCC1 and total NKCC1 reported separately, both right. `ExperimentalCondition` is now a required argument of `MeasuredEffect::new`.

**Verified — the anchors do not record their own conditions.** Both entries in `CURATED_LITERATURE_MEASUREMENTS` were entered without dose or duration, and neither paper is in this repository. That is why `Unstated` is **reported and not gated**: gating would withdraw the ADSS1 anchor's emission for want of a field nobody had re-read, not for want of evidence (`D-044`'s `EvidenceCeiling` precedent). A test asserts the gap stays visible. **The metformin row carries that emission and the CDKL5 anchor rests on the screen row, which does state its condition (`D-057` correcting "both emissions" here); re-reading those two papers is a cheap, real improvement and is not done.**

**Verified — `ScreenEntry` had the data all along.** It has carried `dose: "10 uM"` and `timepoint: "24 h"` since it was written, and both reached the report without reaching the `MeasuredEffect`. `D-044`(c)'s shape: information the source carried and the code never read.

**Verified, and this one is a defect in what this repo believed about itself.** `CLAUDE.md` said re-scoring the 2026-11-04 extraction run was free because the readings were cached. **True on 2026-11-04, false from 2026-11-05.** The extraction cache key is `CacheKey::today`, `Cache::get` is one exact `(source, query, date)` path lookup, and all 40 readings live under `.dr-cache/other-anthropic-extraction/2026-11-04/`. Run today, `dr extract score --verbose` reports **40 of 40 rows "not attempted"** with the readings on disk. Provable independently of anything I changed: the `2026-11-06` directory does not exist, so no request body could have hit it. Fixed narrowly with `extract score --as-of <date>` — two keys, read may be dated because a reading is immutable, **write is always today** so nothing is back-dated. Not `D-029`'s rejected stale-cache fallback: the caller names the date. **The general case is unfixed and should stay that way without a decision** — every source keys by `today`, so this is how the cache behaves everywhere.

**Not verified / not done — read this before quoting anything above.**

- **The extraction route's precision under the current prompt is unmeasured.** `system` and `condition` are new required schema fields, the cache key is the whole request body, so all 40 of `D-045`'s readings miss by construction — which `--as-of` cannot recover, because the body differs rather than the date. Re-measuring costs **~$0.61** and needs a credential this environment does not have. `D-045`'s 64.3%/92.9% describes the pre-`D-048` prompt and **must not be quoted as this route's precision**.
- **The wiring has never run end to end against a real paper.** `read_pair` and `read_retrieved_papers` are covered by unit tests over fixtures and by the `evaluate_literature_relations` join tests; the retrieval→model→verify→Slot 2 path has not been exercised live, for the same credential reason. Its retrieval half is `D-046`'s proven code, its reading half is `D-045`'s, and the join between them is the new, untested part.
- ~~**The gene vocabulary inside Engine L is narrower than the probe's.**~~ **Closed the same day in `D-049`** — see the entry above. Original text: `read_retrieved_papers` builds `GeneVocabulary` from the target's accession plus `query_symbols()`. The probe builds it from the full HGNC record — approved name, `prev_symbol`, aliases — which is what `D-046` found necessary when a paper writes "utrophin" rather than `UTRN`. So Engine L will miss papers the probe finds, and that gap is a known false-negative source, not a measured one.
- **No emission moves.** Slot 2 and Slot 3 are still jointly unfilled on 449 of 449 eligible candidates (`D-037`). Closing `OQ-13` end to end still takes emissions from 0 to 0 while Slot 3 blocks; `OQ-14` is untouched and still a data-acquisition problem.
- **`ParalogAbundance` is still not an eighth dimension**, and I did not add it. `D-047` removed `OQ-12` as the blocker; what remains is that `WEIGHTS` sums to 1.0 and every figure in `D-030`/`D-044`/`D-047` is a share of that scale, so admitting one means re-deriving all eight. Those eight numbers are a judgement about the relative weight of evidence types, not a refactor, and inventing them to make the arithmetic close would be fitting the scorer.
- **`OQ-18` is half-addressed and not resolved.** `RegulatoryStatus::Unresolved` now names the jurisdiction and says the gate cannot distinguish a non-US approval from a non-drug. Whether to add EMA/PMDA, and whether an OTC monograph drug should be emittable, are scope decisions and are still open.

**Verified — one defect found by writing the code, never shipped.** `read_retrieved_papers` asked each relation for the partner of the canonical symbol. `other_endpoint` returns `source` whenever `source` is not the queried handle, so a relation retrieved under `ADSS` with `@GENE_ADSS` as its source returns the *gene* when asked about `@GENE_ADSS2`, and the `@CHEMICAL_` filter then drops the pair without a word. Fixed to use the matched symbol the retrieval tuple already carries. **Fourth time the pre-rename symbol has broken something here in a way nothing reports.**

**Hygiene.** `bench/ablation/__pycache__/dimension_ablation.cpython-314.pyc` is untracked and `__pycache__/` + `*.pyc` are in `.gitignore`; the file stays on disk. Importing a probe no longer dirties the tree.

**Verified live — the anchor arm reproduces, and both emissions survive.** `dr --structures ... --redundancy ... bench run --matrix-baseline ... --live`, 2026-11-06:

```
entries     2 total | 2 ran | 0 not attempted | 0 failed
recall      @1 50.0% | @5 50.0% | @10 50.0% | MRR 0.500
positives   2 scored (1 confirmatory) | 1 recovered | 1 not surfaced
unlabeled   1 emissions          abstention 0 of 2 = 0.0%
```

Allopurinol **EMITTED #1** on CDKL5, Metformin emitted on ADSS1, Ganaxolone not surfaced. Identical to the documented figures. This is the check that mattered: making `ExperimentalCondition` a required argument did **not** withdraw either anchor emission, which is what "reported, never gated" had to mean.

And the reader-facing result, which is the point of the field:

```
[Engine S] Allopurinol  | DirectCellScreen (tissue_matched=true) | 2.53x (log2FC=+1.34)
           | Human iPSC-derived NGN2 glutamatergic neurons (Rarebase Function screen),
             condition: 10 uM, 24 h [ceiling: expression_proxy ...]
[Engine L] Metformin    | SLOT-2 READY (1.80x mRNA and protein, log2FC=+0.85,
             context: Rat skeletal muscle in vivo (...), condition not stated) [...]
```

The screen's dose and duration were in `ScreenEntry` all along and now print next to the number; the hand-read literature entry says plainly that it does not know. That is the gap made visible rather than closed.

**Verified by controlled A/B on 2026-11-06 — see the sixth pass below.** Nothing moved: 31 of 31 shared entry reports byte-identical, every metric identical, the one differing entry an OpenFDA outage. The structural argument that follows is what the A/B then confirmed, and it was the only evidence at the time.

**Not verified — this is not a clean before/after.** The argument that nothing moved is structural: the route is off unless asked, a test asserts Engine L's unchanged behaviour with no readings, and a second test asserts the condition changes nothing a gate decides (all six non-test readers are a report line, a CSV cell, or the accessor). The live run above was **fully cold**, because every source keys by `CacheKey::today` — it wrote ~470 fresh cache files for 2026-11-06. So its figures measure retrieval drift as well as this change (`D-032`); that the headline metrics land on the documented numbers is a strong positive signal and not a controlled comparison. A real A/B needs two runs on one cache date.

**State:** 454 tests (was 432), 0 failures; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo fmt --all --check` clean. `MeasuredEffect::new` now takes 8 arguments and carries an `#[allow(clippy::too_many_arguments)]` whose comment names the three decision records that made each one mandatory and the one real hazard the count brings (`compound` and `context` are both `impl Into<String>` and so transposable).

---

## 2026-11-05 (session 9t) — the composite is an interval, `OQ-12` is resolved, and `D-030`'s conclusion does not survive it

Took `OQ-12`, the oldest open scoring question, because it needs no credential and it gates how every ranking in the repo is read. The answer turned out to be that the question had a false premise: there was nothing for an unmeasured dimension to *beat*, because a mean over whichever dimensions a candidate happened to have scored is not a quantity two candidates can be compared on at all.

**Verified — the arithmetic, on the anchor's own numbers.** `D-030`'s figures reproduce exactly on the 2026-11-05 reading. What they mean does not:

| CDKL2, computed evidence only | point | floor | ceiling | width |
|---|---|---|---|---|
| as scored, `knockout_phenotype_overlap` = 0.125 | 0.5423 | 0.3254 | 0.7254 | 0.400 |
| that measurement **forgotten** | **0.6258** | **0.3129** | 0.8129 | 0.500 |

Forgetting a measurement raised the printed score 0.083 while the floor **fell** and a fifth more of the scale went unknown. The number that moved up was the one that is not a comparison.

**What shipped.** `CompositeScore` is the seven-dimension mean as the interval the evidence pins it to — unscored weight contributes 0.0 at the floor and 1.0 at the ceiling, both bounds over the whole weight vector, so the interval's width *is* the unmeasured weight. Two properties, both pinned by tests over the full value range: **measuring a dimension can only narrow the interval** (floor never falls, ceiling never rises, width shrinks by exactly that dimension's weight), and an order is `Decided` only when the higher floor clears the lower ceiling — a partial order, with `RankDecision::Undecided` carrying the overlap. `point_estimate()` survives as what it always was, the sort key and Slot 1's `Confidence`, now labelled an assumption everywhere it prints.

**Verified — what it says about CDKL5** (`dr --structures ... --redundancy ... layer1 run cases/cdkl5_n1.yaml`, 26 paralogs):

| | point | interval | unmeasured |
|---|---|---|---|
| CDKL2 | 0.653 | [0.588, 0.688] | 10% |
| CDKL1 | 0.606 | [0.484, 0.684] | 20% |
| CDK5 | 0.486 | [0.437, 0.537] | 10% |

**CDKL2's first place is decided against 24 of its 25 rivals and contested by exactly one, CDKL1.** That is a stronger positive claim about the anchor than this repo has been able to make before — the old figure supported no claim about whether 0.653 over 0.486 was a finding — and a sharper negative one, because the single contested pair is the pair that matters. The two differ in coverage on exactly one dimension, `knockout_phenotype_overlap`; both are missing dimension 7. **Measuring CDKL1's knockout phenotype would not settle it:** the value has to come back at or below **0.034**, under CDKL2's own 0.125 on that dimension. It takes `OQ-9`'s assay on both genes.

**Verified — `D-030`'s conclusion is withdrawn in part.** §9's criterion was recorded as *measured and not met* on CDKL1 0.5837 over CDKL2 0.5423. Those intervals are [0.3794, 0.7294] and [0.3254, 0.7254], **overlapping by 0.346** — a third of the scale — and in that arm the leader's lead is contested by 22 of 25. Removing each candidate's cited dimensions removes so much coverage that the ablation orders almost nothing, so the criterion is **not decidable by this instrument**, which is a different and more actionable claim than not met. `D-030`'s operative conclusions stand: dimension 7 is what would settle CDKL5, it is an experiment not a download, ADSS1 cannot exercise the criterion (ADSS2 0.791, [0.712, 0.812], "decided, in a field of one"), and weights must not be tuned until a preferred candidate wins.

**Two more numbers that were not what they looked like**, both closed by the type rather than patched:

- `composite_score()` returned **`0.0`** when nothing was scored, which reads as a paralog measured at the floor on all seven dimensions. Now `NothingMeasured`, no point estimate, interval `[0, 1]`. Unreachable through `score_paralog` (dimension 1 is scored unconditionally from the Compara homology it requires), so this is a hole closed, not a bug fixed.
- Layer 1's **residual-allele route** carries a hard-coded 0.75 or 0.55 in the same `composite_score` field and the same sorted list as a dimension mean. `NotApplicable` bounds it to the whole range, so it is never `Decided` against a paralog either way — a route prior and a seven-dimension mean are not the same quantity.

**Also changed.** `bench/ablation/dimension_ablation.py` reports every ranking twice, by point estimate and by decidability, and its leave-one-out now prints how much each drop *widens* the interval — the row `without knockout_phenotype_overlap  CDKL2 #1  point +0.066  interval +0.10 wide` is `OQ-12` in one line of live output. Its self-check against the Rust composites still passes on all 26 candidates. `dr layer1 run` prints a per-candidate interval line and a `TOP RANK:` verdict; the CSV gained `composite_floor` and `composite_ceiling` next to `composite_score`, because a CSV reader sorting on the point estimate alone is making the comparison `OQ-12` was about.

**Not verified / not done.**
- **No benchmark arm was re-run.** The sort key is unchanged, so emitted orderings and every headline metric are unaffected by construction — but that is an argument, not a measurement, and `bench run --live` was not executed.
- **Retrieval has drifted since `D-030`.** That record describes 9 CDKL5 paralogs and this run finds **26**; ADSS2's composite reads 0.791 where the earlier record says 0.802. Cross-date candidate counts are not comparable (`D-032`), so only within-run figures above are quoted, all from one cache date.
- **The partial order has not been exercised at scale.** It is measured on two anchors. What it does to the 16-entry generated set — where Slot 2 and Slot 3 block all 449 eligible candidates anyway — is unmeasured.
- `TopRank` is a method on `Layer1Verdict` rather than a stored field, so it is not in the emitted JSON. A JSON consumer has the bounds and can compute it; nothing does yet.

432 tests (419 → 432), `cargo clippy --workspace --all-targets -- -D warnings` clean, `cargo fmt --all --check` clean.

---

## 2026-11-04 (session 9s) — the anchors' Slot 2 is not in the literature, and two probes' worth of retrieval bugs found by one control

Asked what to build next and then to build it. The answer was the cheapest unknown left: `D-045` measured how well the route reads a passage someone already found, and nobody had asked whether the anchors' passages exist. Built `dr extract probe --chemical X --gene Y`, which answers it as a funnel.

**Verified.** Two retrieval routes, all sections, one cache date:

| pair | records | full text read | magnitude sentences | about this pair |
|---|---|---|---|---|
| nabumetone → UTRN (**control**) | 12 | 12 | 175 | **6** |
| allopurinol → CDKL2 | 10 | 9 | 65 | **0** |
| metformin → ADSS2 | 12 | 11 | 81 | **0** |
| metformin → ADSS1 | 10 | 10 | 77 | **0** |

**Neither anchor is recoverable from literature, and the empty stage is reporting — not retrieval, not extraction.** The papers exist and were read; none of their magnitude-bearing sentences names the compound by MeSH id together with the gene by accession or any HGNC name. The model is never reached, so this result cost nothing and needed no credential.

**The control is what makes those zeros a result**, and it earned its keep twice by failing first:

1. **`EntityId::chemical` lower-cased its argument**, and PubTator handles are case-sensitive: `@CHEMICAL_Nabumetone` finds PMID 22028826, `@CHEMICAL_nabumetone` returns a 200 with an empty list. The probe's first run reported 0 records for the known-answer pair. A unit test had pinned the defect by asserting the lower-cased string. Only this probe and one test build chemical handles, so the pipeline was unaffected — Engine L uses `EntityId::gene` and HGNC symbols are upper-case by definition.
2. **Selecting by the human accession finds none of the result sentences.** PMID 22028826 tags human UTRN (7402) in the title and *mouse* utrophin (22288) in every body passage, and writes "utrophin" throughout, never "UTRN". Accession-only matches nothing; symbol-string matches nothing. `GeneVocabulary` now comes from one HGNC record (symbol, approved name, `prev_symbol`, aliases, human NCBI id) and `GeneMatch` says whether a sentence matched on accession or on a sanctioned name — all 6 control sentences are the name tier, which is the honest description of a mouse-tagged paper.

**PubTator autocomplete must not resolve a gene**: asked for `XDH` it returns NCBIGene:708046, a non-human ortholog, with human 7498 absent from the first eight hits; `ADSS2` gives 550502 rather than 159. HGNC is the only resolver in this path now.

**A typed relation query is not the literature.** `relations:ANY|@CHEMICAL_Metformin|@GENE_ADSS2` returns 1 record; free text on the approved name "metformin adenylosuccinate synthase" returns 30. Across the four pairs the relation index gave 0/0/1/1 records and free text gave 10/11/11/10. The probe runs both and reports them apart — `D-041`'s rule at a second endpoint.

Also lifted the magnitude-sentence selector out of `render_fulltext`, where it was a display closure, into `bioc::candidate_statements` so the probe and the renderer cannot drift. The new tests pin the species trap against the real API fixture.

**Not verified.**

- **The probe's model half has never run.** The anchors need no model call, so the conclusion stands without it, but sentence → `VerifiedReading` is exercised only by `extract score`. The control's 6 sentences would cost ~6 cents.
- **"No paper reports it" is a claim about PubTator**, not a systematic review. Two endpoints and all sections agree, and it is the corpus Engine L can ever see, but a paper PubTator has not annotated is invisible here.
- **Three pairs and a control.** `OQ-13`'s value for unseen cases is not measured by this, and none of the generated set's 449 eligible candidates was probed.
- **No pipeline metric moved.** Nothing is wired to Slot 2; Slot 3 still blocks all 449.

**What it decides:** do not wire extraction to Slot 2 to recover the anchors — the sentences are not there. The blinded `--no-curated` arm's recall @1 0.0% is now explained rather than outstanding, and `D-044`'s decision to withhold the curated measurements is the measurement behind it.

419 tests (+5), clippy clean under `-D warnings`, fmt clean.

## 2026-11-04 (session 9r) — `OQ-13`'s extraction route measured: 0 false positives, and the ruler was wrong in three ways

`ANTHROPIC_API_KEY` supplied, so the route built in session 9q ran for the first time. All 40 gold rows, `claude-opus-5-5` at effort `high`, **$0.61** (85,875 input + 13,206 output tokens). Adaptive thinking spent 0 to 454 tokens per row, 3,417 total — nothing on the easy rows, real effort on the ambiguous ones.

**Verified.**

| | deterministic | model route |
|---|---|---|
| proposed | 40 | 14 |
| false positives on the 22 wrong rows | 22 | **0** |
| precision, strict | 45.0% | 64.3% |
| precision, as a true reading of the article | — | **92.9%** |
| measurand right, where checkable | 6 of 10 | **5 of 5** |

**0 false positives is the result.** The model declined all 22 wrong rows, each citing the rule that decides it; `D-041`'s five error classes were nearly flat at ~5 apiece and are each now zero. For a project whose failure mode is a confident wrong candidate, that matters more than precision.

**All five magnitude disagreements were read against the cached full text before any figure was quoted.** Both quotes verbatim in the article in every case:

| row | verdict | what separates the numbers |
|---|---|---|
| 20 | both true | 2.5x in C2C12 cells (Fig 1a) vs 1.4x in *mdx* primary myoblasts (Fig 1b), same 1 nM dose |
| 21 | **gold right, route wrong** | ~2x is Fig S1b at n=3, superseded by the n=12 replication in Fig 3a. One experiment, not two conditions |
| 24 | both true | 2.6x in RL-14 cells vs 2x in H9c2 cells, two near-identical sentences |
| 26 | both true | 32.0% is total NKCC1, 28.3% is phospho-NKCC1, same sentence |
| 36 | both true | 22.9x at 0.5 mM vs 37.3x at 0.75 mM, same PBT24 cells |

**Three defects in the ruler, all found by running it** (`D-045`):

1. **A second axis nobody had named.** `D-041` found that one (pmid, chemical, gene) triple honestly reports several magnitudes and identified measurand as the axis. **Experimental condition is the other** — dose, cell system, figure panel, total versus phospho — and neither the extraction contract nor the gold set carried it, so a correct reading of a different condition scored as an extraction error. That is 4 of the 5 disagreements.
2. **The gold set recorded the wrong measurand and the right one nowhere but prose.** On both `measurand_label_wrong` rows the ruler returned "no checkable label" — on exactly the two rows where the measurand question is live, while the route had corrected both.
3. **80% was never the Slot 2 bar.** `verdict: usable` is the quadruple and excludes the measurand, so two of that figure's eight numerator rows carry a wrong label. **The bar is 60%.**

**Fixed, additively, with the counts still pinned.** `correct_measurand` on rows 5 and 13; `condition` on the five disputed rows; hand-verified `alternates` on rows 20, 24, 26 and 36, each with its own quote and condition. `RowScore::AgreedOnAnAlternate` is a third outcome counted apart from both `Agreed` and `DisagreedOnMagnitude`, so `precision` stays strict and `precision_article_true` reports the other reading. Three new guard tests pin the Slot 2 bar at 60%, require a correction wherever a label is known wrong, and forbid an alternate that duplicates its row's own reading or omits a condition. The 45%/80% baseline is unchanged because it reads `extracted`, which still holds what the deterministic route produced.

**A fully cached re-score now needs no credential.** `anthropic::extract` takes `Option<&str>` and serves a cached reading before asking for a key — the same argument as `--dry-run`. The re-score that produced the figures above cost nothing.

**Not verified.**

- **One run, one cache date.** No re-ask, no second prompt, so this is a point estimate quoted as if it were a rate. Variance between runs is unmeasured.
- **Row 21 is the only unexplained error and n=1 says nothing about its class.** Preferring a preliminary value over its own replication is a plausible failure mode to look for more of; one instance is not evidence of one.
- **The 4 missed usable rows were not adjudicated** (11, 15, 22, 30). All four carry `measurand: unspecified`, so none could fill Slot 2 even if extracted perfectly (`D-043`), and the stated reasons are structural — a PK paper citing an in-vitro benchmark from earlier work, a cofactor potentiation, serum Ang 1-8 in pg/mL, a kidney peptide level. **Recall 50% is over a denominator that includes 10 usable rows the pipeline cannot use**; over the 8 usable rows stating a Slot-2-eligible measurand the route attempted 8 of 8.
- **Nothing is wired to Slot 2** and nothing changed in any pipeline metric. Closing `OQ-13` alone still moves generated-set emissions 0 → 0: Slot 3 is unfilled on 449 of 449 eligible candidates (`D-044`).
- **A credential was pasted into the session transcript** and the user was told to revoke it. Not a code defect; recorded because the key reached disk in a conversation log.

414 tests (+5), clippy clean under `-D warnings`, fmt clean.

## 2026-11-03 (session 9q) — `OQ-13`'s extraction half is built and unscored (`D-045`)

Asked to work on `OQ-13`'s extraction half. Built end to end; **the model route has never been run**, because this machine has no `ANTHROPIC_API_KEY` and no `ant` CLI. Every figure below is either from the file or from the retrieval half.

### What was built

`dr_sources::anthropic` (the model proposes), `dr_layer2::extract` (code verifies), `dr_bench::extract_gold` (code scores), `dr extract score` with `--dry-run`, `--rows` and `--verbose`.

Three decisions carry the design, all recorded in `D-045`:

1. **The schema makes the model name the roles before it gives a number.** `agent`, `measured_entity`, `agent_is_a_compound`, `measured_entity_is_the_gene_product` and `magnitude_kind` are required fields, aimed one-for-one at `D-041`'s five error classes. Asking for a magnitude and trusting it reproduces the deterministic route's failure with a larger bill.
2. **Only two of ten rejection states are checked against the article** — the quote is in the retrieved text, and its section can report this paper's own result. `Rejection::checked_against_the_article()` says which, so a precision figure can state how much of it rests on the model's word.
3. **A verified reading is not a `MeasuredEffect`.** `VerifiedReading` is its own type: identity (invariants 3 and 7) and `Levels` (`D-044`) are still missing, and `D-033` is what happens when a thing that looks like an effect size reaches the parameter named for one.

The scorer carries a state the obvious design omits: `DisagreedOnMagnitude`, for a row proposed with a number the hand-read does not carry. Never counted correct, always counted against precision, and listed under `NEEDS A HUMAN` in the report. Folding it either way would let a route score better by being unintelligible.

### Measured

**The retrieval half covers the whole target: 40 of 40 gold rows have full text and a locatable quote.** `cargo run -q -p dr-cli -- extract score --dry-run`, no credential needed, no cost. So the model route's denominator is the full 40, its precision will be directly comparable to the 45% baseline, and there is no coverage caveat to attach. It also exercises `locate_verbatim` against 40 hand-typed quotes in live cached full text, and whitespace normalisation holds on all 40.

**`dr_bench::extract_gold` reproduces the published baseline from the file**: 40 rows, 18 usable, 10 stating a Slot-2-eligible measurand, 8 of those usable — 45.0% and 80.0%, matching `tests/the_gold_set_is_the_target_not_a_dial.rs`. The two parsers are deliberately independent: the guard test declares its own row type, because a guard that parses through the code it is guarding would follow a parser that quietly grew lenient.

409 tests pass (28 new), clippy clean under `-D warnings`, `cargo fmt --check` clean.

### Not verified / limitations

- **The model route has never been run.** The request shape is written from the documented wire format and has never received a real response. **No precision figure for it exists and none is claimed here.** To run it: `ANTHROPIC_API_KEY=... cargo run -q -p dr-cli -- extract score --verbose`. Readings cache by request body and date, so a re-score is free and a prompt edit misses the cache by construction.
- **80% is the bar, not 45%.** `Measurand` is a required argument (`D-043`), so a route that cannot say what it measured cannot fill Slot 2 whatever its precision.
- **Closing `OQ-13` alone moves generated-set emissions from 0 to 0.** Slot 3 is unfilled on 449 of 449 eligible candidates regardless (`D-044`). The measurable win is the blinded anchor arm.
- **Whether the anchors are recoverable from literature at all is unknown.** Nothing establishes that a paper reports allopurinol on CDKL2 with a magnitude. If none does, the blinded arm stays at 0.0% however good extraction gets.
- **Nothing is wired to Slot 2**, and nothing should be until a measured run beats 80%.
- **The measurand grade skips the two `measurand_label_wrong` rows.** Their hand-read label is known wrong and the correct one is in prose, so there is no machine-readable truth to grade against; they are reported, not scored.
- **`Fetcher` gained a configurable timeout** because the shared 60 s would have cut a model call at effort `high` mid-answer and the retry policy would then have spent three more attempts on a request that was going to succeed. REST callers are unchanged at `DEFAULT_TIMEOUT`.

---

## 2026-10-31 (session 9p) — the anchors were being handed one of their two answers, and now we can say so (`D-044`)

Asked to review the architecture against a coworker's *"Stage 4 — blinded run packet"*, say what it is for, and then implement five changes drawn from it.

**What the packet is.** A stage-by-stage execution spec for one case — the CDKL5 anchor patient — in the v0.1 *Stage* vocabulary, written imperatively enough to be a model prompt. Not a test set: no labels, no answer key, no metric. What makes it blind is that it never names CDKL2 or allopurinol. Its value is as a field-completeness spec, and three of its four Stage 4 sub-stages have no counterpart in this repo at all.

### What was built

1. **`CuratedEvidence::{Admitted, Withheld}`** and a global `--no-curated`. Both anchors' Slot 2 was compiled into the binary — `ScreenLibrary::builtin()` and `CURATED_LITERATURE_MEASUREMENTS` — with no way to turn either off. Withheld empties the screen library rather than reducing it, because the only built-in entry *is* the answer.
2. **`ParalogAbundance`** — paralog level over disease-gene level, one dataset, one tissue, one unit. Reported next to the composite, **never inside it** (`OQ-12`).
3. **`Levels`** on `MeasuredEffect`, a required argument like `Measurand` (`D-043`), carrying baseline, reference, units, source and a `ContextMatch`.
4. **`GeneClass` + `EvidenceCeiling`**, classified from UniProt keywords with the deciding keyword recorded. **Labels, does not gate.**
5. **`cases/cdkl5_n1.yaml` enriched** from the packet's §0: nine HPO accessions rather than three, `age_at_onset`, seven failed antiepileptics.

### Measured

**The headline.** Same cache, only `--no-curated` differing:

| | admitted | withheld |
|---|---|---|
| recall @1 | 50.0% | **0.0%** |
| MRR | 0.500 | **0.000** |
| abstention | 0 of 2 | **2 of 2** |
| emissions | 2 | **0** |

**Slot 2 unfilled on 15 of 15 eligible candidates** across both anchors (ADSS1 6/6, CDKL5 9/9); Slot 1 fills, Slot 4 evaluates. The only non-zero recall figure this project has produced rests entirely on two hand-read measurements. That was knowable yesterday and not measurable; it is now an arm of the benchmark.

**The cost of gating on the ceiling**, which is why it does not gate: allopurinol → CDKL2 is `Transcript` on a kinase, metformin → ADSS2 is `TranscriptAndProtein` on a metabolic enzyme, so both are `ExpressionProxy`. Gating removes **2 of 2 emissions** and changes nothing on the generated set, where Slot 2 is unfilled on 449/449 anyway.

**Abundance over the CDKL5 paralogs**, which was not in the packet: the composite and the quantity are nearly inverted at the top. CDKL2 ranks #1 at **0.379×** CDKL5, CDKL1 #2 at **0.138×**, and CDK5 — at **6.996×** — ranks #3. It does not make CDK5 a better target (different substrate specificity, which dimension 3 scores) and it does not unseat CDKL2, whose 2.53× carries it to roughly parity. It says the composite was never measuring quantity.

**The anchor's own arithmetic, now visible in the report:**

```
[ceiling: expression_proxy -- kinase / phosphatase, so "working" means substrate phospho-occupancy; this measures mRNA]
levels: 3.58 -> 9.05 TPM against reference 8.11 (1.12x of reference) [GTEx v8 median TPM, Brain_Cortex (cache 2026-10-24); context transferred]
```

Near parity — and `context transferred`, because the 2.53× is NGN2 neurons and the levels are GTEx adult bulk cortex. **That number must not be quoted as a context-matched result.**

**A live Slot 4 blind spot, found by enriching the case file.** `HP:0011097` (epileptic spasms) was not in `PhenotypeFamily`'s seizure table, so a case written with the clinically specific term derived **no seizure family at all** and the hazard scan would fail closed on a label it never read — `D-020` by a different route. Added, and the anchor now exercises that path.

**Anchors with curated admitted: byte-identical** to the pre-change run, as predicted.

**The generated set did not move, and that is now measured rather than predicted.** Full live run against `bench/labeled_set_matrix.yaml`, diffed per entry against `data/benchmark/runs/generated_set_2026-10-30_post_D-039.json`: 16 of 16 ran, 100% abstention, 5 `NoTarget` / 0 `NoCompound` / 11 `AllWithheld`, recall 0%, 19 negatives rejected, 0 false positives, 0 emissions — every metric identical. Over the **eligible** population the per-slot tally is identical too: **449 eligible, Slot 1 unfilled 0, Slot 2 unfilled 449, Slot 3 unfilled 449, Slot 4 failed 185.** One cell differs anywhere in the report: BM-M032 considered 569 against 568, one extra unapproved candidate carrying one extra Slot 3 unfilled and one extra Slot 4 failure. That is retrieval drift in the not-approved population, which `D-032` says is not comparable across cache dates; the eligible population is unchanged.

The run is saved as `data/benchmark/runs/generated_set_2026-10-31_post_D-044.json` so the next change has something to diff against. `/data/` is gitignored, so that file and the three it sits beside are local artifacts, not in a fresh clone — regenerate with `--format json` off a warm cache (about a minute) rather than assuming it is there.

Two figures the diff produced that nothing else records, both belonging to earlier decisions rather than to this one, because the artifact diffed against predates `D-042`:

- **`D-042`'s defect was not rare.** Of the 5 withheld labeled pairs carrying a rationale, **3 named a non-blocking `TargetCeiling` flag** as the reason Slot 4 failed — desflurane and sevoflurane on BM-M007 and haloperidol on BM-M032 each explained a `contraindications` failure with a PubTator oncogenic relation on an unrelated target. **0 of 5 do now.** `D-042` recorded clozapine's shape and that no metric moved; this is the frequency it did not have. Added to that record.
- **Slot 4 fails 185 of 449 eligible (41.2%)** post-`D-039`. `D-038`'s A/B measured 8.5% → 32.5%; the phenotype-family rewrite took it further.

### Not verified / limitations

- **`age_at_onset`, `prior_treatments` and `AbundancePrecision::CellType` are carried and unread.** Nothing resolves a developmental window or a cell type.
- **Levels are hand-supplied for the one anchor that has them.** The type forbids omitting the field; it does not obtain the numbers. Same limit as `D-043`.
- **`prior_treatments` holds names, not accessions.** Only cannabidiol and phenobarbital resolve to a single-ingredient OpenFDA label in cache; inventing RxCUIs for the other five was refused.
- **The gene-class rule table is a keyword heuristic.** Verified against live UniProt for `Q92772` (CDKL2 → kinase), `O76039` (CDKL5 → kinase) and `P30520` (ADSS2 → ligase); the deciding keyword is recorded on every classification so a wrong one is checkable rather than merely suspected. Rule order decides multi-function genes and is the part most likely to need revisiting.
- **Stage 4a was not built**, and the packet's 0.3 coverage threshold was deliberately not adopted: a scalar cutoff on a four-component score with no derivation, which is `OQ-12`'s shape.

381 tests pass (24 new), clippy clean under `-D warnings`, `cargo fmt --check` clean.

---

## 2026-10-30 (session 9o) — a magnitude without a measurand cannot fill Slot 2, and the type makes it impossible (`D-043`)

Asked for the next development step and told to start it. `D-041` had named this and deliberately not built it; it is the prerequisite for every later extraction change, so it goes first.

### What was built

`dr_core::evidence::Measurand`, seven states, **a required argument of `MeasuredEffect::new`** rather than an `Option` or a `serde`-defaulted field. `Transcript`, `Protein`, `TranscriptAndProtein` and `Activity` fill Slot 2; `PromoterReporter` and `Unspecified` do not; `NotAGeneProduct(String)` is an `EffectError` and cannot be constructed, because a muscle mass or a current amplitude is not a compound's effect on a gene.

`Slot 2 is now the second slot that can be filled and fail` — `SlotFailure::MeasurandCannotAnswerSlot2`, following `D-037`'s contract rather than a parallel mechanism. **The per-slot tally needed no change at all**: it already counts `unfilled` and `failed` separately per slot, so the new state appears in `slot2 N/M` automatically. That is `D-037`'s design paying off, which is worth recording because it is the first time one of this project's reporting fixes has absorbed a new case for free.

`ScreenEntry` and `CuratedPaperMeasurement` both gained the field with **no default**, so a screen library loaded from YAML must state it.

### Measured, over the gold set

| | rows | usable | precision |
|---|---|---|---|
| everything the deterministic route proposes | 40 | 18 | **45.0%** |
| rows stating a Slot-2-eligible measurand | **10** | **8** | **80.0%** |

The requirement trades volume for precision: a quarter of the proposals at nearly double the hit rate. **10 usable readings are blocked**, and they are blocked for not saying what they measured, not for being wrong. **80% is now the figure a model extraction route has to beat, not 45%** — pinned by a test, along with the assertion that the gold set's measurand vocabulary is a subset of the type's so the two cannot drift into measuring different things.

### Measured, over both benchmarks

**Anchors byte-identical.** Allopurinol EMITTED #1, metformin the one unlabeled emission, 0% abstention, recall @1 50.0%, MRR 0.500. **Generated set byte-identical to the pre-change run** — not merely equal in metrics: `diff` over the whole 24 KB report is empty, all 11 withheld entries reporting the same 1,936 considered / 449 eligible and the same per-slot counts.

Both were predicted before running, and the reasons are the point. The anchors never rested on an unstated measurand: allopurinol's Slot 2 is the Rarebase NGN2 RNA-seq screen (`Transcript`) and metformin's is Cheng 2022, which measures ADSS2 by qPCR **and** western blot and reports ~1.8-fold for both (`TranscriptAndProtein`). The generated set had Slot 2 unfilled on 449 of 449 eligible already, so a type that gates a fill cannot move a population where nothing fills.

### Not verified, and the honest limit

**Both production measurands were supplied by hand**, exactly as the magnitudes were. This change makes the field impossible to omit; it does **not** make it possible to obtain automatically. The extraction half of `OQ-13` — a model extraction scored against the 40 gold rows through the `sidecar/paperqa/` contract — is still open and still **blocked in this environment**: no `ANTHROPIC_API_KEY`, no `anthropic` package, and `sidecar/` does not exist yet.

The `Activity`-fills-Slot-2 decision is a judgement, not a measurement. The gold set's two `activity` rows are both `wrong` for unrelated reasons (agent attribution), so the hand-read does not settle it; I allowed it because inhibiting an enzyme is how most approved drugs act on a target and allopurinol on XDH is the project's own example. The sign hazard is documented on the variant rather than guarded: an n-fold increase in *inhibition* is a decrease in activity, whatever verb the sentence uses.

357 tests pass (+10), clippy and fmt clean under `-D warnings`.

---

## 2026-10-30 (session 9n) — ran the anchors to check `D-041`, found the report lying about why clozapine failed (`D-042`)

Asked to re-run the anchors and the baselines. **Nothing had regressed** — and the run surfaced a defect `D-039` had introduced hours earlier.

### The anchors, unchanged

recall **@1 50.0%** / @5 50.0% / @10 50.0%, **MRR 0.500**, coverage 100%, 2 of 2 ran, 0 failed. Allopurinol **emitted #1** (matrix #56/1748, txgnn #7077/7957); ganaxolone not surfaced (symptomatic, `D-007` assigns it to the formulary baseline); metformin the one unlabeled emission on ADSS1. **0 negatives exist** across the anchor MONDO terms, so specificity is still unmeasurable here. **No differentiating pairs** — allopurinol sits inside MATRIX's top 100, so `OQ-5` stays at zero.

Targets: **CDKL2 #1 of 9, composite 0.653, 6/7 dimensions**; ADSS2 #1 at 0.802, 6/7, in a field of one. Both caveats stand and are worth repeating because the rank alone flatters them: CDKL2's margin over CDKL1 (0.606) is partly `OQ-12`'s artifact — CDKL2's `knockout_phenotype_overlap` is **0.12 measured** where CDKL1's is **unscored**, so the investigated candidate is penalised — and on computed-evidence-only ablation CDKL1 still wins (`D-030`), so §9's criterion remains unmet. Dimension 7 is `unscored` for the CDKL pair because both genes sit under the expression floor in NCI-H1299: no information, not a negative (`D-023`).

Slot 2 for metformin reads **"1.80x mRNA/protein"** — one number for two measurands, which is `D-041`'s measurand finding appearing in the shipped anchor, where a human read the figure.

### The defect

The withheld line for clozapine said: *direction check FAILED: OpenFDA warnings_and_cautions names "seizure", which CLOZAPINE is indicated for; **treated as the clinical setting, not a hazard** (OQ-20)*. It explained a failure with the match that was explicitly not a hazard, and never mentioned the `boxed_warning` that failed it.

`SafetyVerdict.flags` was a flat `Vec<String>` and two sites quoted `flags.first()`. Fine while every flag was a hazard; wrong the moment `D-039` added discounted matches to the same list — correctly, since they must be reported and not dropped. Clozapine carries both at once, discounted first.

Fixed by typing it rather than sorting or grepping it: `SafetyFlagKind` with five states, `blocks()` being exactly the two that set `direction_check_passed = false`, and `failure_reason()` drawn from those. A passing check returns `None`; a failed check with no blocking flag says **"the reason is missing, not absent"** instead of substituting a string. See `D-042`.

### Not verified

**No metric moved and none is claimed** — anchors byte-identical before and after, and emission never depended on the summary text. The snapshot diff was purely structural (messages byte-identical, kinds added, no verdict altered) and I read it line by line before accepting. It gained a **dantrolene** case because the snapshot held no discounted flag at all and so could not have caught this. The generated set was **not** re-run for `D-042`: nothing in the scoring path changed, only report text. 347 tests pass, clippy and fmt clean.

---

## 2026-10-30 (session 9m) — `OQ-13` started: the blocker was retrieval, and I had measured the wrong corpus (`D-041`)

Asked to start `OQ-13`. Session 9l (`D-040`), hours earlier, measured deterministic extraction at "~2 in 10" over "21,086 cached PubTator documents" and recommended a model that extracts and cites. **The recommendation holds and is now measured against a gold set. The funnel it rested on does not hold** — I had never retrieved the text I claimed to have parsed.

### The corpus was 4,134 single sentences

`/search/` returns `text_hl`: one query-matched highlight per paper. Measured on the live cache: 21,086 result records are **4,134 distinct PMIDs** (the same papers re-returned by different queries), **0** carry an abstract, and **666 (16.1%)** have a PMCID. So `D-040`'s denominator double-counted papers and its numerator counted relevance highlights, not documents. "0.6% of sentences carry a magnitude" is a fact about highlighting. `D-019`'s population error, fifth instance, committed inside the record that warns about it.

The field that would have shown this — `pmcid` — was in every response and in none of our structs. `D-038` with the sign reversed: there the struct named a key the API never sends; here the API sent a key the struct never named. **Ninth instance** of the project's recurring class.

### Over real full text

`publications/export/biocjson?pmids=…&full=true`. All 666 fetched, 0 failures, 178 MB. (`pmcids=` is not a parameter — 400, `["pmids is a mandatory parameter."]`.)

| | snippet | full text |
|---|---|---|
| papers | 4,134 | 666 |
| sentences | 4,134 | **213,096** |
| with a magnitude | 126 | **8,028** |
| candidate effect statements | 60 | **407** |

6.8× the candidates from 16% of the corpus. **The text was never the limit.**

PMID 22028826 shows why in one paper: the **abstract** says nabumetone "is able to upregulate endogenous utrophin mRNA and protein" — direction, no number. The **body** reports 1.8-fold (mRNA), 1.2-fold (protein) and 3.5-fold (promoter). The **discussion** reports a 2-fold figure borrowed from earlier work as a therapeutic threshold. `METHODS` alone holds 4,307 of the 8,028 magnitudes and none is an effect, which is why `Section` is a category with `reports_a_measured_result()` and an unknown section answers `false`.

### Measured precision, and a gold set

`bench/extract/effect_size_gold.yaml`: 40 candidates drawn deterministically from the 177 single-chemical single-gene ones, **read by hand**. There was no ground truth before, so every prior claim about extraction quality here — including my own "2 of 10" — was an unreproducible sample.

**18/40 (45%)** carry the right (agent, gene, magnitude, direction); **16/40** also get the measurand right. Double the snippet route, still unshippable. The 22 failures are five near-flat classes: `agent_measurand_swap` 5, `another_agent_owns_the_number` 5, `not_an_effect_size` 5, `measurand_is_not_a_gene_product` 5, `agent_is_a_control_or_not_a_compound` 2. Every one is a question about the sentence's experimental structure — which noun was administered, which number is a standard deviation, whether muscle mass is a gene product. No pattern answers those, because the answer is not near the number. `crates/bench/tests/the_gold_set_is_the_target_not_a_dial.rs` pins the counts so the target cannot be edited into agreement with a future extractor.

### Three defects found by tests failing on a real fixture

The fixture is raw API JSON (`D-038`'s lesson). All three would have passed against struct literals.

1. **The tagger missed the gene in the sentence carrying the number.** In PMID 22028826's figure caption `utrophin` occurs at offsets 154, 441, 586, 733 and is annotated at 441, 586, 733 — **not 154**, the one in "1.8-fold increase in utrophin A mRNA". Every chemical in the same caption was annotated. A gate requiring an annotated gene in the sentence **discards the known-answer case for `OQ-13`**. Hence `Grounding::{AnnotatedHere, SameFormInPassage}`: the weaker tier resolves an unannotated occurrence against a mention PubTator itself normalised in the same passage with the same surface form, and never passes for the stronger. Aggregate recovery is small (36 gene, 62 chemical of 407) and includes the case that matters most; both figures are reported because the average and the case disagree.
2. **One word, one paper, two species.** `Utrophin` in the title is NCBI 7402 (human *UTRN*); every body mention is 22288 (mouse *Utrn*) — the experiments are in C2C12 mouse myoblasts. Resolving by symbol returns the human accession for a mouse assay. Invariant 3 sharpened: a symbol is not an identity *even within one paper*. Resolution is passage-scoped for exactly this reason.
3. **`-` is not an accession.** PubTator writes the string `"-"` for a mention it recognised and could not normalise: **148 of 741 (20.0%)** chemical mentions in candidate sentences. The parser passed it through, which is how `ss-adrenergic` — not a compound — gets an identifier. Fixed to `None`; the funnel drops 458 → **407**. Five gold rows stop being proposed, **two of them labelled usable**: a correct reading with no accession is still unemittable, because invariant 7 says a name is not a fallback. Both readings are kept and agree — 18/40 (45.0%) sampled, 16/35 (45.7%) still-proposed.

### Shipped

`crates/sources/src/bioc.rs` (`Section`, `AnnotationKind`, `Grounding`, offset-grounded mentions, `locate_verbatim`), `pmcid` on `SearchHit`, `urls::export_biocjson`, `dr pubtator fulltext <PMID> --full [--all-sections]`, the gold set, two probes, 19 new tests. **341 tests pass**, clippy and fmt clean. Responses cache under `.dr-cache/pubtator/<date>/` like every other retrieval.

`parse_biocjson` **fails** rather than degrades when a mention is not at its recorded offset or the reported length disagrees with the byte length. Across 68,385 annotations in 120 articles the offsets matched in 100% of cases and **0** passages held a non-ASCII byte (PubTator normalises `μM`→`muM`, `±`→`+-`), so character and byte offsets coincide — a measured property of today's responses, not a guarantee. A silent drift would attach a valid accession to whatever words sit at that index, which is the worst shape of bug available here.

### Not shipped, deliberately

**Nothing touches Slot 2.** At 45% this route would fabricate the majority of its fills. `MeasuredEffect` is unchanged and no `Candidate` can be built from an extracted sentence. A `Measurand` type is now *justified* — 152 of 869 (pmid, chemical, gene) pairs carry more than one magnitude, 62 differing only by measurand — and is not built, because it must come from an extractor's quote and there is no extractor yet. The probe's keyword guess is itself the argument: it labelled the 1.2-fold **protein** result "mrna" because the word appears in a trailing clause, and it did that on the known-answer case.

### Not verified

No benchmark re-run — nothing in the scoring path changed, so **no metric is claimed** and the 449/449 figures stand. The 45% is a hand-read of 40 rows by one reader (me), on the single-chemical single-gene subset, which is the *easiest* subset — precision over the 2+-chemical candidates (37% of the pool) is **unmeasured** and should be assumed worse. Whether a model does better on these 40 rows is **untested**; that is the next measurement and the gold set exists to make it checkable. Three utrophin upregulators surfaced in the corpus (nabumetone, SMT C1100, anisomycin), which is encouraging for BM-M001 and proves nothing: two are not approved, and the nabumetone result is mouse *Utrn* in C2C12 cells, so Slot 3 still has to judge the tissue. No approval status was checked for any gold row — that is invariant 7's job and it was not run.

---

## 2026-10-30 (session 9l) — `OQ-13` and `OQ-14` scoped with numbers; neither shipped, and that is the result (`D-040`)

Asked to work both in parallel. These are the two slots `D-037` found **jointly** binding — Slot 2 and Slot 3 each unfilled on 449 of 449 eligible — so this session asked what each actually costs. **No pipeline change.** Two throwaway probes under `bench/extract/` (the third Python exemption); nothing imports them.

### `OQ-13`: the gene side works, the agent side does not

`python3 -I bench/extract/effect_size_ceiling.py` over 21,086 cached PubTator documents: **1,147** quantitative sentences → **73** where the number modifies a phrase that *is a gene* → **60** after rejecting negation wording and chemical-free sentences.

The strict pattern was necessary. On loose in-sentence co-occurrence **96.8%** of quantitative sentences name both a gene and a chemical, and the attributions are mostly wrong: PMID 2879843 reads *"**Neither** dibutyryl cAMP **nor** glucocorticoids affected glucagon mRNA, while inducing a 5-fold increase in **somatostatin**"*, from which a co-occurrence extractor reports a 5-fold increase in glucagon — the inverse of the sentence, on a gene it says was unaffected.

Requiring the gene to be the subject fixes the gene side and **not** the agent side. Hand-read of 10 of the 60, 2 usable:

- **Right**: PMID 20109533 `memantine → SERPINF1 3.5-fold`; PMID 22028826 `nabumetone → UTRN 1.2-fold`. The second is the interesting one — UTRN is the target Layer 1 ranked **first** for BM-M001 (Duchenne) and nabumetone is an approved NSAID, so it is exactly the Slot 2 evidence that entry lacks.
- **Wrong, each differently**: PMID 15534073, the 47-fold belongs to *low sodium* and the extractor credits the nearest chemical, valsartan. PMID 10942735, the agent is a cRNA injection and `furosemide-sensitive` is an adjective. PMID 9453327, self-referential. PMID 12560337, *"1.9 **+/-** 0.1-fold"* extracted **0.1** — the standard deviation; a real parsing bug, repaired in the probe, and a reminder the magnitude is as easy to get wrong as the attribution.

**Not shipped.** At ~2 in 10 it would put a fabricated effect size behind four of every five Slot 2 fills — the one thing `CLAUDE.md` says destroys the project's value, and `D-033`'s error a third time. The gate holding Slot 2 shut is working correctly. What the numbers argue for is the route invariant 5 already permits, a model that extracts and cites while deterministic code scores: the `sidecar/paperqa/` question `D-021` closed on two anchors whose papers a human had already read, so it never tested extraction.

### `OQ-14`: the experiment does not exist

`python3 -I bench/extract/tissue_signature_ceiling.py` over 477 cached SigCom LINCS files, 285 co-located (tissue, cell, perturbation) records:

**skeletal muscle 0 records** — absent, not scarce. **brain/CNS 19 records, 4 distinct perturbations, 1 named compound** (`dehydrocholate`; the other three are screening-library IDs invariant 7 rejects anyway). Meanwhile lung 58, breast 53, prostate 37, blood 33. The cached panel is a cancer-cell-line panel and **the two tissues this project is built around are the two it has least of.**

No parser or gate change reaches that. `OQ-14` is confirmed a **data-acquisition project** and `OQ-9`'s non-fitness assay in a disease-relevant cell model is what would settle it — the same conclusion `D-030` reached from the Layer 1 side, arriving independently. `CLAUDE.md`'s rule is now measured rather than asserted: **Slot 3 is right and the evidence is missing.**

### What follows

They are **not** two halves of one project. `OQ-13` is a method problem with a reachable answer and a first test case whose correct output is already known; `OQ-14` has no answer short of a wet lab. **Do `OQ-13` first** — not because it unblocks emission on its own, which it cannot while Slot 3 blocks all 449, but because until Slot 2 can be filled there is no way to tell whether Slot 3 is the *last* thing missing or only the next.

### Not verified

No benchmark re-run, because nothing in the pipeline changed — no metric is claimed. The 2-of-10 precision figure is a **hand-read of 10 of the 60**, not a full audit, and is deliberately quoted that way; it is enough to decide not to ship and not enough to quote as a precision number. Whether an LLM extraction would do materially better on the same 60 sentences is **untested** — that is the next measurement, and it has a known-answer case to start from.

## 2026-10-30 (session 9k) — a phenotype family is a category, and a treatment is not a trigger (`D-039`, resolving `OQ-6` and `OQ-20`)

Asked to work both in parallel; they turned out to be one change. **`OQ-6`'s fix is what creates `OQ-20`'s problem**: adding a malignant-hyperthermia vocabulary makes the three canonical triggering agents fail Slot 4 and **also makes dantrolene fail**, which is the treatment for MH and the one labeled positive in BM-M007 that reaches Layer 3. A hazard rule that vetoes the antidote is worse than no rule, so neither shipped alone.

### `OQ-6`: the typed signal had been in the case files all along

The gate covered seizure and myopathy, keyed off disease-name substrings, gene symbol, tissue, and **4 HPO codes**. Across this repo's case files there are **155 distinct HPO accessions**. `bench/cases/bench_ryr1_0018493.yaml` line 29 has carried `HP:0002047 # Malignant hyperthermia` since the generator wrote it, while the gate searched isoflurane's label for `myopathy`. The cases name their phenotypes in a controlled ontology and the gate guessed from prose — invariant 3 never applied to phenotypes.

**Built.** `dr_core::phenotype::PhenotypeFamily`, seven families the corpus actually asks for, each owning its hazard terms; `derive_phenotype_families` reads HPO accessions first, `Tissue` categories second, prose last. Keywords are derived from the families and never assembled beside them, with a guard asserting the delegation. MH is **its own family**, not a myopathy, because the triggering agents name it in `contraindications` and say nothing of `myopathy`; `HP:0003552` (muscle stiffness) maps to `Myopathy` and deliberately not to MH, or every myopathy case would become an MH case.

**Every term is grounded in a cached label with its record count in the source.** `hypercoagulable` and `prothrombotic` were in my first draft and appear in **0 of 5,902** records, so they are not in the vocabulary and a test stops them returning. Bare `rigidity` (316 records) is also out: its commonest use is `nuchal rigidity`, which is meningeal.

### `OQ-20`: my own proposed rule was wrong, and measuring it is the finding

The record opening `OQ-20` proposed consulting the indication to discount a hazard. **Clozapine kills that rule.** Its `indications_and_usage` reads *"because of the risks of severe neutropenia and of seizure associated with its use"* — a risk statement inside indication text — so indication overlap is true for clozapine and the rule would have **cleared this project's canonical seizure hazard**. The **3.4% / 47-record figure I recorded yesterday is withdrawn**: it measured keyword co-occurrence, which conflates at least three unrelated things.

Withdrawal attribution was the other candidate and fits the cannabidiol case that motivated the question. **Measured: 4 records, 0.2%, one drug.** Cannabidiol has several seizure mentions and only one is withdrawal-related; skipping the `anti-` compound just moved the match onto a table row labelled `Epilepsy`. Two string rules, two dead ends — which is what told me the answer is not a string rule.

**The rule that works is about sections.** Discount only a match that is **not** a regulatory prohibition (`boxed_warning`/`contraindications`) **and** whose keyword the label's own indication names. Both halves are load-bearing, and clozapine shows it twice: the same label yields one discounted `warnings_and_cautions` match and one `boxed_warning` hazard, and the hazard wins. Discounted matches are **reported, not dropped**, and the pass evidence now says a prohibition was absent rather than claiming a clean read it did not perform.

### Measured — third arm of the same-cache A/B

All three arms on cache date 2026-10-30, only the binary differing, population identical in every entry (1,936 considered, 449 eligible).

| arm | slot 4 failed / 449 eligible |
|---|---|
| `D-037` | 38 — 8.5% |
| `D-038` | 146 — 32.5% |
| **`D-039`** | **185 — 41.2%** |

**Every headline metric identical across all three.** Slots 1–3 unmoved. Anchor benchmark unchanged: both emit, allopurinol rank 1, recall @1 50.0%, MRR 0.500.

**BM-M007's labeled pairs came out exactly right, and they are the only labeled pairs in the set whose Slot 4 changed:** desflurane, isoflurane and sevoflurane (all curated negatives) `filled` → `filled_but_failed` on their `contraindications`; **dantrolene** (the positive) `filled` throughout. 322 tests (18 new), clippy clean, fmt clean.

This closes the thread `D-020` opened two weeks ago, whose worked example was `dr layer3 direction Sevoflurane --disease "Malignant hyperthermia of anesthesia"` returning *passed, Low risk* for a canonical triggering agent. It took a fail-closed fix (`D-020`), a section fix (`D-038`) and a vocabulary (`D-039`), and the first two were necessary and silent.

### Not verified / the honest headline

**The benchmark cannot show any of this.** Emissions are 0 in all three arms because Slots 2 and 3 block all 449 regardless, and `negatives_rejected` was already 19 of 19 with 0 false positives — earned by the missing-evidence slots, not by Slot 4. Slot 4 is now four to five times more discriminating than the instrument could see two days ago and **the aggregate is blind to it**. `OQ-5` is unchanged: still no differentiating result against MATRIX.

Also unmeasured: whether `heart failure` (1,298 cached records) and `arrhythmia` (1,042) over-trigger. They are the two broadest terms in the new vocabulary and no case in the current corpus exercises the `Cardiomyopathy` or `Arrhythmia` families as its primary phenotype, so their precision is untested. First place to look if the eligible tally starts reading wrong.

## 2026-10-30 (session 9j) — the hazard scan was reading a field openFDA does not send (`D-038`, resolving `OQ-19`, opening `OQ-20`)

`OpenFdaLabel` declared `warnings_and_precautions`. openFDA calls that section **`warnings_and_cautions`**. No serde alias, so the field deserialized empty on every modern-format label and `find_warning_matches` iterated an always-empty vector — while its own doc comment listed the section as scanned and the module doc listed it as a basis for establishing causal drug-induced phenotypes.

**Why nothing caught it.** No test, no lint, no type. A hazard scan returning no matches is indistinguishable from a clean label, and every fixture in the suite was a **struct literal** — which cannot be misspelled against the API, so the tests exercised the scan and never the key. The lesson is narrow and transferable: **when a client declares a field, check it against a response the API actually sent.**

**Measured over 5,902 cached label records**, and the gap was wider than `OQ-19` recorded. The declared field is present on **0**. `warnings_and_cautions` on **2,301 (39.0%)**, `precautions` on **1,620 (27.4%)**, `general_precautions` on **813 (13.8%)** — the last two never read either, because pre-PLR labels split hazards across WARNINGS and PRECAUTIONS and the second is not a weaker claim. **1,472 records (24.9%) carried a seizure or myopathy hazard keyword the old field list could not see.**

**Built.** Every warning-bearing section openFDA actually sends is read and attributed to its real name; `LabelSection` gains `WarningsAndCautions`, `Warnings`, `Precautions` and `SafeHandlingWarning`, replacing one variant that conflated two formats under a name belonging to neither. `safe_handling_warning` is read but kept distinct, because a hazard to the person preparing a dose is not a hazard to the patient taking it. `indications_and_usage` stays unscanned — that exclusion is the one thing this scan exists to guarantee. **310 tests** (16 new), clippy clean under `-D warnings`, fmt clean.

**The second defect, in the same function.** `derive_phenotype_hazard_keywords` decided whether Slot 4 is evaluable at all by testing `tissues.contains("brain")` / `contains("muscle")` on the joined raw case labels — the `contains` **invariant 6** forbids. `D-032` named that invariant and fixed the Slot 3 gate; this site sat in the same crate. It is the more dangerous of the two: a `central nervous system` case derived **no keywords at all** and so failed Slot 4 closed on every compound, and `cardiac muscle` derived the myopathy family. Now classified through `dr_core::tissue`; a bare `muscle` is `TooCoarse` and derives nothing, where the substring test promoted it.

### The controlled A/B, which `D-032` demanded and this one could finally have

Both arms on the **same cache date**, only the binary differing — pre-fix 04:32–06:22 cold, post-fix **9 minutes** warm. Population identical in every entry (1,936 considered, 449 eligible), so none of this is retrieval drift.

**Every headline metric unchanged**: 16/16 ran, 0 failed, 100% abstention, 0 emissions, 19 negatives rejected, 0 false positives.

**Slot 4's eligible failure rate: 8.5% → 32.5%** — 38 of 449 approved drugs to **146**. It moved in 10 of the 11 withheld entries; BM-M020 14→46, BM-M032 7→40, BM-M011 1→9. No other slot moved. **108 approved drugs whose label warns about the phenotype being treated were being cleared by a check reading a field that does not exist.**

**And no metric moved, which is the uncomfortable part.** Slots 2 and 3 already block all 449, so Slot 4 failing four times as often changes no emission decision — only what the report says is wrong. The defect was harmless *only* because of an unrelated upstream blockage, and would cost a third of eligible candidates the moment `OQ-13`/`OQ-14` closed. `D-034` found two gates broken so as to cancel out; this is that shape with the sign flipped — a broken gate concealed by a working one.

**The labeled pair that moved** is BM-M032's **haloperidol**, a curated MATRIX *negative*: `filled` → `filled_but_failed`, risk tier **High**, on a `precautions` hit reading *"haloperidol may lower the convulsive threshold"*. A known negative now rejected by the safety gate on its own merits rather than only by Slots 2 and 3 — specificity the aggregate cannot show while emissions are 0.

### Predicted and confirmed: the MH case did not change

BM-M007 still withholds desflurane, isoflurane and sevoflurane with Slot 4 **`filled`**. Isoflurane's label names malignant hyperthermia 13 times in `contraindications` and `warnings_and_cautions`, both now read; it passes because the scan is searching for `myopathy` and `rhabdomyolysis`. **The section was the wrong place and the words are still the wrong words.** That half is `OQ-6`, now measured rather than inferred, and "19 negatives rejected, 0 false positives" is still earned by Slots 2 and 3 on that entry.

### What the fix exposed and I did not patch (`OQ-20`)

With the section readable, `epilep` immediately matched **`antiepileptic`** — a drug class name, the opposite of a hazard. 19 of the 1,381 newly-exposed records are that and nothing else; a match preceded by `anti`/`anti-` is now skipped. Deliberately **not** a word-boundary rule, which would also drop `leukoencephalopathy`, `dermatomyositis` and `cardiomyopathy` — trading 19 measured false hazards for an unknown number of missed real ones.

The deeper confound is not fixable this way. **47 records (3.4%, 6 drugs — cannabidiol, phenytoin, phenytoin sodium, pregabalin, two topiramate labels) name the hazard keyword in their own `indications_and_usage` too.** Cannabidiol is the worked case: its hit is *"withdrawal of EPIDIOLEX should be gradual to minimize the risk of increased seizure frequency and status epilepticus"* — a real labeled risk, not evidence the drug causes seizures. Skipping the `anti`-compound just moved the match onto a table row labelled `Epilepsy`, the indication population. That is the keyword-list treadmill `CLAUDE.md` warns about, so the next attempt should not be another string rule. Opened as `OQ-20` with options, to decide beside `OQ-6`.

**Not verified:** how many of the 146 eligible Slot 4 failures are `OQ-20` confounds. None of the 6 drugs appears in the generated set's labeled pairs, but the bench report carries per-slot aggregates and not the withheld candidate names, so the 3.4% bound is over cached label records and is **not** a claim about this run. Also unmeasured: whether enabling `adverse_reactions` in production would help the MH case — isoflurane's `rhabdomyolysis` mention sits there, and Layer 3 passes `false`.

## 2026-10-30 (session 9i) — the abstention tally is repaired before it is used to choose the next project (`D-037`, fixing `D-035` and resolving `OQ-17`)

`OQ-13` (effect-size extraction) and `OQ-14` (tissue-matched signatures) are the two things actually blocking emission, both weeks of work, and the per-slot abstention tally is the only instrument for choosing between them. It was wrong in three ways at once, so this session fixed the instrument rather than picking a project on a bad reading of it.

**A slot now has three states.** `SlotState` is `Unfilled | Filled | FilledButFailed { failure }`, with a typed `SlotFailure` (`ProhibitiveRisk` | `DirectionCheckNotPassed`), and only `Filled` satisfies invariant 1. `CandidateBuilder::slot_report()` replaces `missing()`; the narrow question survives as `unfilled()`, under a name that answers for itself. The user chose the slot over the alternative of a separate rejection list, and the reason holds: a reader of a slot tally would still have seen `slot4 0` and would have had to know to look elsewhere. **Verified:** 296 tests pass (17 new), clippy clean under `-D warnings`, fmt clean.

**Three ways the tally was wrong.** (a) It counted *empty* slots, so a Slot 4 verdict that existed and failed counted as filled — 36 of 59 on BM-M011, reported as `slot4 0` (`D-035`). (b) It could not see a `NotApproved` rejection at all, so the gate built the previous day was invisible to every metric (`D-036`). (c) Its denominator was the wrong population: 43 of 59 BM-M011 candidates are not approved drugs, so most of the slot tally was a tally over things that would not be emitted however good the evidence was. `AllWithheld` now carries the tally **twice**, over `considered` and over `eligible`, plus a derived `not_approved()`.

**`SlotFailure` is typed, not a string, for the reason this record exists.** `WithheldCandidate.build_error` was a `String` saying exactly the right thing, and every tally read past it. A reason that only exists as prose cannot be counted.

**Two more instances of the same class, found while fixing it.** `WithheldCandidate.direction_check_passed` was `unwrap_or(true)` on an absent verdict, so the withheld record reported a **passed** direction check for precisely the case `D-034` existed to catch; the field is deleted, since `slots.safety_direction` answers without a default. And the clozapine fixture in `crates/bench/src/metrics.rs` asserted an *unfilled* Slot 4 — clozapine's Slot 4 is filled and failed, its label carries the seizure warning — so the test fixture had made the same collapse the report made. That is part of why the report's version survived review.

**`OQ-17` resolved, and it was stickier than recorded.** An empty body on a `200` now joins the retry set and returns `FetchError::EmptyBody { url, attempts }` if it never clears; a non-empty unparseable body is still not retried, because that is `Malformed` and almost certainly ours. The part the open question missed: **`Cache::put` writes whatever it is handed and `Cache::get` serves a zero-length file back as a cache hit**, so one empty body would have been frozen into that cache date and re-served all day. Returning an error is what keeps it out — `get` reaches `put` only on success — and a test now asserts no file is written. Checked across 24,092 cached responses: **0 are zero-length**, so nothing is poisoned today. Whether such a file was written on 2026-10-29 and aged out with its date cannot be determined after the fact and is not claimed.

**Guard tests, both aimed at the way this recurs.** `crates/core/tests/a_failed_slot_is_not_a_filled_slot.rs` (8 tests) asserts the reporting contract rather than the gate — including the *reverse* collapse, that no verdict at all is `Unfilled` and never `FilledButFailed`, because reporting "we have no information" as "the drug is unsafe" would be the same mistake pointing the other way. `crates/bench/tests/the_tally_asks_the_whole_question.rs` scans `crates/bench/src` and fails if a slot figure is built from `unfilled()` alone or if `classify_abstention` stops consulting `is_approved()`.

### The measurement the instrument was built for

Live generated-set run, 04:32–06:22 (1 h 50 m, cold cache date, `--structures` and `--redundancy` both passed). Report JSON kept at `data/benchmark/runs/generated_set_2026-10-30.json` — **untracked**, since `/data/` is gitignored; the figures below are the committed record and the file is a local artifact only. **Nothing moved**: 16 of 16 ran, 0 failed, 100% abstention, 5 `NoTarget` / 0 `NoCompound` / 11 `AllWithheld`, 0 emissions, 19 negatives rejected, 0 false positives, 0 differentiating pairs. `D-037` changed the report, not the conclusion — which is the claim worth asserting, since the anchors also moved no metric.

**The figure nobody had**: 1,936 considered, **449 eligible**, 1,487 (76.8%) not approved. Over the eligible population Slot 1 blocks **0 of 449**, Slot 2 **449 of 449**, Slot 3 **449 of 449**, Slot 4 fails **38 of 449 (8.5%)** — against 63.5% over everything considered, a gap that is almost entirely unlabelled non-drugs failing closed. BM-M011 reproduced its hand-measured 59/16/43 and 36 Slot 4 failures exactly, which is the best evidence available that the new counter asks the question it claims to.

**And the answer is not the one this session expected.** `OQ-13` and `OQ-14` are *both* binding on **every** eligible candidate — Slot 2 and Slot 3 are each unfilled on 449 of 449 — so closing either one alone moves emissions from 0 to 0. The instrument was built to choose between two projects and it says the choice is false. Slot 1 blocking 0 is now measured rather than assumed, and the only three Slot 3 fills in the entire run went to compounds invariant 7 rejects.

### Found while reading the run, unfixed: the hazard scan cannot see a modern label's warnings section

`OpenFdaLabel` declares `warnings_and_precautions`. The OpenFDA SPL field is **`warnings_and_cautions`**. There is no serde alias, so the field deserializes empty on every modern-format label, and `find_warning_matches` iterates a vector that is always empty while its own doc comment names the section as scanned.

**Measured over 5,902 cached label records**: `warnings_and_precautions` present on **0**; `warnings_and_cautions` present on **2,301 (39.0%)**; and **995 records (16.9%) carry a seizure or myopathy hazard keyword that appears *only* there** and nowhere the scan looks. Named instances, all invisible to Slot 4 today: cannabidiol (`epilep`, `seizure`, `status epilepticus`), pregabalin (`epilep`, `myopathy`, `rhabdomyolysis`, `seizure`), phenytoin, baclofen, fluoxetine, lithium carbonate, sirolimus.

Visible in this run: BM-M007 (RYR1, malignant hyperthermia) withheld **dantrolene** — the canonical treatment, MATRIX rank 262/1740 — on Slots 2 and 3 with Slot 4 **filled**, and withheld desflurane, isoflurane and sevoflurane, three canonical MH triggering agents, also with Slot 4 **filled**. Isoflurane's label names malignant hyperthermia 13 times across `contraindications` and `warnings_and_cautions`, and `rhabdomyolysis` once in `adverse_reactions`. Two independent gaps are needed to let that pass: `derive_phenotype_hazard_keywords` has no MH vocabulary (`OQ-6`, known), and the warnings section is unread (new). **Those three negatives were rejected by Slots 2 and 3, not by the safety gate** — so "19 negatives rejected, 0 false positives" is not evidence that Slot 4 works, which is the fourth time in this project a gate's apparent result has been earned by something downstream.

Checked before claiming impact: **neither anchor drug is affected.** Allopurinol and metformin carry no seizure or myopathy keyword in `warnings_and_cautions`, so the field name cannot explain away either anchor emission. Not fixed in this session — it changes safety behaviour and wants its own record.

Also still open, same family: `derive_phenotype_hazard_keywords` tests tissue with `tissues.contains("brain")` and `contains("muscle")` on raw case strings (`crates/layer3/src/direction.rs:149–152`), the `contains` that **invariant 6** forbids. `D-032` fixed the Slot 3 gate and missed this site, and this one decides whether Slot 4 is evaluable at all.

## 2026-10-29 (session 9h, part 3) — a candidate is a resolved, approved drug (`D-036`, closing `D-034` item 2 and implementing `OQ-15`)

Built `dr_core::compound`: `CompoundAccession` (UNII / RxCUI / ChEMBL, validated), `RegulatoryStatus` (five states), `CompoundRef`. `Candidate.compound` is a `CompoundRef`, not a `String`, and `CandidateBuilder::build` returns `BuildError::NotApproved` — a non-slot rejection alongside `ProhibitiveRisk` and `DirectionCheckFailed`, **not** a fifth slot, because an unapproved compound is not missing evidence. **Verified:** 279 tests pass (17 new), clippy clean under `-D warnings`, fmt clean, **anchor benchmark byte-identical**.

**The surprise was not the `BRD-…` identifiers.** Measured over the 1,705 cached OpenFDA responses with results: 1,164 approved (769 ANDA, 363 NDA, 32 biologic), 147 OTC monograph, and **394 with no application number at all** — overwhelmingly homeopathic preparations (`LACHESIS MUTA VENOM`, `ARSENICUM`, `AGARICUS MUSCARIUS`). They carry real SPL labels, so Slot 4 scans them, finds no hazard keyword, and clears them exactly as it clears allopurinol. **Slot 4 cannot tell a homeopathic product from a drug and was never meant to**; nothing else was looking.

**`D-034` said the identity data was "already in hand". It was in the payload, not in the struct** — `OpenFdaBlock` parsed `rxcui` but never `unii` or `application_number`. Resolution now happens off the label `run_direction_check` already fetches for Slot 4, so the hazard scan and the approval check are two questions asked of one retrieval and cannot disagree. No new network call.

**A measured near-miss, and the reason the fifth state exists.** `parse_best_label` prefers a single-ingredient label and falls back to a combination; 561 of 1,705 cached labels (32.9%) are combinations. Querying **`Cholecalciferol`** matches a 10-ingredient prenatal multivitamin whose `unii[0]` is `PQ6CK8PD0R` — **ascorbic acid**. Cholecalciferol's own UNII sits at index 1. Taking `unii[0]` would have stamped vitamin C's accession and the multivitamin's approval onto a vitamin D candidate: a **false** identity, not a vague one. `AmbiguousCombination` blocks it and names the label.

**Two reporting defects found by my own first run, fixed before measuring anything.** (a) `CompoundRef`'s `Display` appends the accession and `dr_bench` matched unlabeled emissions on `to_string()`, so **allopurinol was counted as both a recovered positive and an unlabeled emission**. (b) The first cut used the label's `primary_name()` as the compound name, renaming `Metformin` to `METFORMIN HYDROCHLORIDE` across the report and re-keying it against the labeled set. Hence `resolved_as`, which keeps the matched label's name without displacing the queried one.

**Reach, measured on BM-M011:** of 59 candidates, **16 approved, 34 unresolved, 6 ambiguous combination, 3 monograph** — **43 of 59 (73%) are not approved drugs**, and only 19 carry a resolved accession. All 43 were eligible on identity grounds before today.

**No benchmark metric moved**, on either set, and that is the expected result: Slot 2 and Slot 3 already block every generated-set candidate, so the gate's reach is latent rather than visible. Abstention stays 100%, emissions 0. The anchors stay byte-identical with allopurinol recovered at rank 1.

**Not verified / limitations:** "approved" means **US**-approved, because OpenFDA is the source — imeglimin (approved in Japan, no SPL label) resolves to `Unresolved`. Nothing regressed, since it was not being emitted anyway, but the scope claim is unstated; opened as `OQ-18` together with the undecided monograph boundary. The abstention breakdown still cannot see a `NotApproved` rejection, for the same reason it cannot see a Slot 4 failure (`D-035`) — the per-candidate CSV and withheld record both carry it, only the aggregate is blind. BM-M032 ran this time (568 candidates, slot2 568), so `OQ-17`'s empty-body failure is confirmed transient; BM-M020 moved 832 → 764 candidates, retrieval drift again.

## 2026-10-29 (session 9h, part 2) — the L1000 rank statistic is no longer writable as an effect size (`D-033`); the Slot 4 *report* turns out to lie (`D-035`)

Rejected the SigCom `enrich_rank` z-score as an effect size, per the user's choice of "stop the misuse now" over hunting real fold changes in this pass. **Verified:** 259 tests pass (4 new), clippy clean under `-D warnings`, fmt clean, anchor benchmark byte-identical.

**The load-bearing part is a compile error on the source, not the destination.** `SigComRankHit.zscore` is an `EnrichmentZ` newtype; reintroducing the original line verbatim now fails with `expected f64, found EnrichmentZ`. Typing `MeasuredEffect`'s parameter instead would have left `Log2FoldChange::new(zscore)` writable. `EffectEvidence` (`Quantified` | `DirectionOnly`) replaces the bare `MeasuredEffect` on a signature hit, and only `Quantified` can fill Slot 2 — the `TissueMatch`/`AbstentionStage` pattern again. `DirectionOnly` carries provenance, because the compiler flagging `prov` as unused was the only warning that we were about to drop a query date.

**Measured, and more completely than predicted.** Anchors byte-identical, as predicted and for the stated reason (both anchors' Slot 2 comes from a direct screen or hand-read literature, neither touching the rank path). On the generated set, **every Slot 2 fill was the artifact — 42 of them, not a subset.** `slot2_missing == considered` in all 10 entries afterwards; beforehand it was 3 or 6 per entry, exactly `--sigcom-limit 3` × targets, so each L1000 signature produced precisely one fake fill. Spot-checked on BM-M011: 0 of 59 withheld candidates carry a non-empty `fold_change`. The claim "Slot 2 has never held a real L1000 effect size" is now measured at benchmark level, not inferred from the cache.

**Headline metrics did not move, because `D-034` had already taken emissions to zero.** The two fixes are independently sufficient to stop all three of `D-032`'s emissions. What this one changes is attribution: Engine S candidates were previously not counted against Slot 2 at all, so `D-031`'s 1,194-of-1,242 figure understated the Slot 2 gap.

**Found while measuring it: the abstention breakdown cannot see a Slot 4 failure (`D-035`, unfixed).** `missing()` asks whether a verdict *exists*; `build()` asks whether it *passed*. Emission is correctly blocked, but the per-slot tally reports `slot4 0` regardless. On BM-M011, **36 of 59** withheld candidates have `direction_check_passed=false` and **none** lists `SafetyDirection` as missing. This invalidates `CLAUDE.md`'s and `D-031`'s *"Slots 1 and 4 blocked none"* — that sentence was read off this counter. Sixth instance of the class, and the first where the gate is right and only the report is wrong.

**Not verified / regressed:** BM-M032 failed on `malformed JSON from SigCom LINCS: EOF while parsing a value at line 1 column 0` — a 200 with an empty body, which `D-029` does not retry. Retrieval weather, not this change (the same entry ran 568 candidates in the previous arm), but it means the two generated-set arms ran 16 and 15 entries. Opened as `OQ-17`. Also opened `OQ-16` for a real per-gene fold-change route, which a code comment already referenced and which did not exist.

## 2026-10-29 (session 9h) — Slot 4 fails closed on a missing label (`D-034` item 1), and all three of yesterday's emissions were resting on it

Added the `else` that `evaluate_safety_direction`'s OpenFDA block never had. A label that was never retrieved now sets `direction_check_passed = false` and records that nothing was scanned, mirroring the empty-keyword branch `D-020` added fifteen lines above it. **Verified:** 255 tests pass (1 new), clippy clean under `-D warnings`, fmt clean.

**The fix found a second defect in the same function.** The guard that back-fills `supporting` was `if supporting.is_empty() && !hazard_keywords.is_empty()` while its own comment read *"when direction check passed"* — it never checked that, so a **failed** check still wrote a "no phenotype-inducing adverse event found" record. `direction_check_passed` was false by then, but anything reading `supporting` saw clearance. That is precisely `D-020`'s objection, and it is why `D-020`'s own sevoflurane case leaves `supporting` empty. Now gated on the flag as well.

**Three existing tests had the defect encoded as their expectation** — each passed `None` for the label and asserted a pass. They were fixed by supplying label fixtures, not by weakening the assertions. The snapshot module doc had justified `None` as "runs offline"; a label fixture is a literal, so determinism was never the reason the label had to be absent.

**Measured on the generated set**, same warm cache as `D-032`'s post-fix arm, this fix the only code change: abstention **81.2% → 100%** (16 of 16 ran, 0 failed), `AllWithheld` 8 → 11, emissions **3 → 0**. All three of `D-032`'s emissions — `BRD-A32241587`, `PD-0325901`, `BRD-K36651625` — die on this gate alone. They are screening-library and tool-compound identifiers with no SPL label, so the only thing that had been clearing them was a check that reported a pass without running. Anchor benchmark byte-identical; neither anchor's Slot 4 ever depended on a missing label, so that is the expected result rather than evidence the fix is inert.

**Not verified:** whether the hazard-keyword table is right for any disease outside the two anchor families (`OQ-6`, unchanged). This fix changes what happens when a label is *absent*; it does not widen what is looked for when one is present.

---

## 2026-10-24 (session 9g) — tissue was a string in six places, and it could not match a single cached signature (`D-032`)

Promoted tissue to a typed concept in `crates/core/src/tissue.rs` and replaced six ad-hoc string comparisons across `layer1`, `layer2` and `layer3`. **Verified:** 254 tests pass (24 new), clippy clean under `-D warnings`, fmt clean, anchor benchmark byte-identical to the `D-031` run.

### What it found, measured before it was claimed

GTEx spells a tissue `Organ_Subregion` and SigCom LINCS spells it with a UBERON label. Nothing in one vocabulary is a substring of anything in the other, and the Slot 3 gate was a substring test.

Counted on the live cache: **156** cached LINCS signature objects, **15** distinct `meta.tissue` labels, against the **5** distinct `target_tissues` strings in all 18 case files. **The old rule matched 0 of 156.** Never, not rarely. `crates/core/tests/tissue_is_not_a_string.rs` pins the inventory and the zero, so a future change to either vocabulary trips a test rather than a silent false.

Two more bugs came out of the same rewrite, neither of which I went looking for:

- **`Kidney_Cortex` was read as brain.** Two sites tested `contains("cortex")`; GTEx has a kidney subregion by that name. A renal case would have been told to screen in cortical neurons and to require blood-brain-barrier penetration.
- **Heart and skeletal muscle were the same tissue** in `layer3/src/tissue.rs`, by `contains("muscle")` in one direction and `cardiac muscle` matching a `Muscle_Skeletal` case in the other. One case in the set names `Heart_Left_Ventricle`.

And two fail-opens of the `D-020` shape: the screen rule began `target_tissues.is_empty() ||` and `context_matches_target_tissues` returned `true` on an empty list, so **a case whose target tissue is unknown was credited with tissue context**. Slot 3 had an unnoticed twin of the Slot 4 defect `D-020` fixed two days earlier.

### Not verified, and it is the thing I most wanted

**No post-fix generated-set measurement.** The live re-run was killed by the harness for host memory pressure before it wrote anything past the redundancy-load line, and the instruction with that kill says not to restart it unasked. So `D-031`'s breakdown — 1,242 candidates, Slot 3 blocking 100% — remains the current figure, and whether a working comparison changes any Slot 3 outcome is **unmeasured**. `OQ-14` now records the measurement as owed.

I also could not show the bug costs a specific emission today, and said so rather than implying otherwise: the cached `NEU` signatures name their perturbations by `BRD-…` broad IDs, so Engine S drops them before the tissue gate, and the three Engine S candidates withheld for Duchenne in `D-031` were genuine cancer lines correctly rejected. This is a verified bug and a precondition, not a win.

### What nothing breaking tells us

**No pre-existing test failed** while three wrong behaviours were corrected. The snapshot suite had no kidney case, no cardiac case and no empty tissue list, so none of the three was visible to it. Worth reading as a statement about the test suite's coverage, not about the change's safety.

### The measurement, after the user asked for the re-run

Controlled A/B, same warm cache, only the binary differs: **abstention 100% → 81.2%, emissions 0 → 3.** My "it is not an emission" in the first draft of `D-032` was wrong — I had reasoned that Engine S discards `BRD-…` signatures before the tissue gate, and it does not.

But the three emissions are `BRD-A32241587`, `PD-0325901` and `BRD-K36651625`, and chasing *why those* found two further defects that 100% abstention had been concealing: **`D-033`**, Slot 2's L1000 effect size is a single-gene enrichment z-score exponentiated as a log2 fold change, so every L1000 candidate reports ≈3.3x and the number cannot vary with the effect; and **`D-034`**, nothing anywhere checks that a candidate is a drug, and Slot 4's OpenFDA block has no `else`, so a compound with no label passes the safety check. Both are unfixed and both are recorded with their fix options.

The honest reading of this run: **the tissue fix worked exactly as designed, and what it let through shows two more gates are broken.** The emission count went up and the system did not get better.

### The pattern, now at three instances

`D-028` (Layer 1 inputs defaulted away by an entry-point ladder), `D-031` (abstention reduced to one bit while `missing_slots` existed), `D-032` (tissue identity as strings). Each is information that exists at runtime being discarded, or distinct ways of having no answer collapsed into one value. Each was fixed the same way: a required argument or a multi-state enum, plus a test pinning the specific failure. `CLAUDE.md` gains **invariant 6** so tissue does not need rediscovering — invariant 3 had already said this about genes, and the omission of tissue cost three bugs.

---

## 2026-10-23 (session 9f) — abstention now says where it stopped, and the answer corrects our own explanation (`D-031`)

**The defect.** The harness reduced every abstention to `abstained: report.emitted_candidates.is_empty()` — one bit. `WithheldCandidate::missing_slots` already recorded which slot failed and `run_live_case` already returned `(l1, l2, l3)` while the CLI kept only `l3`. The diagnosis existed at runtime and was discarded: `D-028` again, one layer up. `D-010` made abstention a first-class verdict and the harness reported it as a verdict that could not say why.

**Built.** `Layer3Report` carries `layer1_targets` and `targets_examined` (no `serde(default)` — a 0 default would silently reclassify an old report as "Layer 1 abstained"). `EntryStatus::Ran { abstained: bool }` → `Ran { outcome: RunOutcome }` over `Emitted { count }` / `Abstained { stage }`, with `AbstentionStage::{NoTarget, NoCompound, AllWithheld}` carrying per-slot counts and a `hazard_keywords_missing` flag. Benchmark table, metrics block and CSV all report the stage. **225 tests** (7 new, pinning the classifier including the per-slot counting and the our-gap flag), clippy clean under `-D warnings`, fmt clean.

**Measured live on the generated set.** Same headline — 16 of 16 ran, 100% abstention — now with a cause:

| where it stopped | entries |
|---|---|
| `NoTarget` | 5 — IDUA ×3, FXN, PIGT |
| `NoCompound` | **0** |
| `AllWithheld` | **11** |

Across those 11, **1,242** candidates considered:

| slot | missing | share |
|---|---|---|
| 1 target justification | 0 | 0.0% |
| 2 compound→target | 1,194 | 96.1% |
| **3 tissue context** | **1,242** | **100.0%** |
| 4 safety direction | 0 | 0.0% |

Slot 3 blocked **every** candidate in **all 11** entries.

> **Superseded 2026-10-30 (`D-035`, `D-037`).** The Slot 4 row above reads `0 / 0.0%` because `missing()` counted only *empty* slots; a Slot 4 verdict that existed and failed was counted as filled. Re-measured through the three-state tally: **1,229 of 1,936 failed** over everything considered, **38 of 449 (8.5%)** over approved compounds only. The whole table is also over the undifferentiated population, which `D-036` showed is 76.8% non-drugs. Read the session-9i entry at the top of this file for the current figures.

**Correction to this log and to `CLAUDE.md`.** Both said recall is 0% because the set's positives are curated indications unreachable by a paralog route. True about the labels, and it does not explain the run: we emitted nothing at all and unlabeled emissions were 0, so the label-mismatch question was never reached. Two populations in one explanation — `D-019`'s error a third time, in prose this time.

**What actually happens, worked through BM-M001 (Duchenne).** Layer 1 ranked **36** targets and put **UTRN** first — the textbook compensating paralog for dystrophin, so the biology was right. 99 compounds considered, all 99 withheld: 96 on Slot 2 (*"PubTator 3 relation PositiveCorrelate on UTRN has 1 paper(s) but no extracted quantitative fold-change / effect size"*), the remaining 3 on Slot 3 (real L1000 effect sizes, cancer-cell-line only, target tissue skeletal muscle). **The two engines fail in complementary ways and neither can finish four slots without a human.** The anchors pass only because someone read Cheng 2022 and Silvestre 2024 and because a Rarebase NGN2 neuron screen exists for CDKL5 — `D-030`'s conclusion arriving by an independent route.

Opened **`OQ-13`** (effect-size extraction; reopens the PaperQA2 question `D-021` closed as moot, which was decided on two anchors whose papers a human had already read, so it never tested extraction) and **`OQ-14`** (a tissue-matched signature source for brain and muscle; the binding constraint on emission — and **do not relax Slot 3 to make the benchmark emit**).

**A hypothesis of mine, wrong, and the blind spot it exposed.** I predicted Slot 4 was the hidden cause, since it fails closed outside the seizure and myopathy families. **Measured 0 of 1,242.** Checking it found something better: `derive_phenotype_hazard_keywords` triggers on brain or muscle tissue, and the generator admits only cases with one of those (14 brain + 2 skeletal muscle; it declined 5 for having neither). **The only cases this benchmark admits are exactly the two families the hazard table covers, so it cannot exercise `OQ-6` at all.** "19 negatives rejected, 0 false positives" stands but is narrower than it read, and nothing in the repo said so.

---

## 2026-10-23 (session 9e) — retries land (`D-029`); the Phase 2 criterion is measured for the first time and **fails** (`D-030`)

### `OQ-11` resolved — retry with backoff (`D-029`)

`OQ-11` offered three mitigations. The evidence picks one: requests are issued **sequentially**, so concurrency was never the problem. A host refusing for a few seconds was turning into permanent silent coverage loss — three runs of the same 16-entry set ran 0, 14 and 15 entries.

**Built.** `RetryPolicy` on `Fetcher`: 4 attempts, 0.5 s / 1 s / 2 s backoff, `Retry-After` honoured in seconds and capped by `max_backoff`. Plain exponential, **no jitter** — nothing concurrent to de-synchronise, and determinism is worth more here. `FetchError::Status` now carries `attempts`, and a new `FetchError::Unavailable` says "unreachable after N attempts" rather than implying the record does not exist.

### Verified, after the fix

The same 16-entry generated set, live, with the retry in place: **16 of 16 ran, 0 failed.** Four runs of the identical set on 2026-10-23:

| | entries run | failed |
|---|---|---|
| no retry, attempt 1 | 0 | 16 |
| no retry, attempt 2 | 14 | 2 |
| no retry, attempt 3 | 15 | 1 |
| **with retry (`D-029`)** | **16** | **0** |

Coverage went from "depends on the weather" to complete, and the derived figures stopped moving with it: 13 positives scored and 19 negatives, against 12 and 18 on the best pre-fix run. Abstention stays 100% and recall@1 stays 0.0% — the retry fixed *whether the pipeline got to run*, not what it concluded, which is the correct scope for a transport fix.

**Rejected and why, both recorded:** a politeness delay (would tax every cold run for an intermittent fault, and the *first* request of a run failed, so the failures were not rate-shaped); a stale-cache fallback (would make provenance disagree with the query date while still claiming invariant 4).

**15 http tests**, up from 4, each pinning one property: a 503 then 200 succeeds in exactly 2 requests; a never-clearing 503 makes exactly `max_attempts` requests and reports them; a **404 is requested exactly once** because `openfda` reads it as "no SPL label"; a 400 is never retried; a failed fetch leaves **no cache entry**; `Retry-After: 3600` is capped so it cannot stall a run. Tests inject a zero-delay policy, so they assert behaviour and not the clock. **218 tests pass workspace-wide**, clippy clean under `-D warnings`.

### Phase 2's criterion, measured — and not met (`D-030`)

`ARCHITECTURE.md` §9 has said since v0.2: *"on CDKL5 input, CDKL2 ranks top paralog on **computed** evidence rather than **cited** evidence."* Everything in sessions 8–9 aimed at it; nothing had tested it.

`bench/ablation/dimension_ablation.py` recomputes `composite_score()` over the emitted Layer 1 JSON with dimensions withheld. It **self-checks first** — all 26 CDKL5 composites must reproduce the Rust exactly or it refuses to print, so a drifted copy of `WEIGHTS` cannot produce a confident wrong answer.

CDKL2 turns out to have **two** cited dimensions, not one: `substrate_overlap` 0.900 and `published_compensation` 0.850 — its two highest.

| test | CDKL2 |
|---|---|
| drop `published_compensation` for all | **holds #1**, 0.614 |
| **each candidate keeps only its own non-cited dimensions** | **falls to #2** — CDKL1 0.584 vs CDKL2 0.542 |
| drop dimensions 3 and 6 for all | falls to #15, CDK5 #1 |

**The criterion is the middle row and the answer is no.** On computed evidence the pipeline prefers **CDKL1**. The load-bearing cited dimension is `substrate_overlap`, not the co-citation one — dropping dimension 6 alone leaves CDKL2 #1 because its rivals lose theirs too.

**My first ablation design was wrong and I caught it before writing it up.** The bottom row was my original test: drop the same two dimensions for everyone. That discards *computed* evidence — CDK5's `published_compensation` is **0.0000 at `database` tier**, a queried negative that `D-015` makes `Scored`, not absent — and inflates CDK5 from 0.486 to 0.703 because unscored dimensions leave the denominator. Publishing "CDKL2 is #15 on computed evidence" would have been a worse error than `D-026`. It is kept in the script, labelled, because "what if we had never built these" is a fair question; it is not this one.

### The margin is a scoring artifact, and that is the bigger finding

CDKL1's lead is **0.042**, and it exists because CDKL2's `knockout_phenotype_overlap` was *measured* at 0.125 while CDKL1's was never measured:

| CDKL2, computed only | composite | rank |
|---|---|---|
| as scored (knockout 0.125) | 0.5423 | #2 |
| with knockout **unmeasured** | **0.6258** | **#1** |

Measuring it and getting a low number costs CDKL2 0.0835 and the top slot. Excluding unscored dimensions from the denominator was right against fabricating zeros, but it makes **a measured-low dimension strictly worse than an unmeasured one** — the rule rewards ignorance about whichever candidate was investigated hardest. Opened as **`OQ-12`** with three unattractive options and an explicit prohibition on tuning weights until the preferred candidate wins.

### ADSS1 cannot exercise the criterion at all

Ensembl returns **one** human paralog for ADSS1, so ADSS2 is #1 in a field of one under every ablation. It does hold **0.772 on computed evidence alone** — a meaningful score, not a meaningful ranking. The anchor that looked like the easy case tests nothing here. Not previously noticed, and it means half of Phase 2's criterion was never measurable.

**Where Phase 2 stands:** half the criterion untestable, half failing. The dimension that could settle it is 7, and it needs `OQ-9`'s neuronal assay — an experiment, not a download. Nothing else in the current design moves CDKL2 above CDKL1 on computed evidence.

---

## 2026-10-23 (session 9d) — Dimensions 2 and 7 were unreachable from every command that emits a candidate (`D-028`)

**Found by reading, not by a test.** Looking for the next piece of work, I traced `crates/layer2/src/lib.rs:200` and found it calling `dr_layer1::run_live` — the shortest of three overlapping Layer 1 entry points, each of which filled the next one's extra arguments with `None`. Layer 2 is on the path to every candidate, so **`dr layer2 run`, `dr layer3 run` and `dr bench run --live` all scored every case with dimensions 2 and 7 `Unscored`** while `dr layer1 run` with the same flags scored them.

Measured, same case, same day, before the fix:

| command | CDKL2 | scored |
|---|---|---|
| `dr layer1 run --structures --redundancy` | 0.653 | 6/7 |
| `dr layer3 run --structures --redundancy` | 0.615 | 5/7 |

Both flags are `global = true` on the clap `Cli` but were read only in the `layer1 run` arm, so the second command parsed them, printed `redundancy: 35108 paralog pairs loaded from ...`, and threw them away. A flag that logs success and does nothing is worse than one that does not exist.

**Where it showed up.** Slot 1. The emitted CDKL5 candidate's target justification read `(5/7 dimensions scored, composite 0.61)` with `confidence: 0.6149`, against 6/7 and 0.6532 for the same case through Layer 1. Nothing was fabricated and no uncomputed dimension was reported — the §3.1b honesty rule held. The failure is the mirror image: **computed evidence was dropped on the way to the report.**

**Fixed.** One `Layer1Inputs<'a>` struct, threaded as a required argument through `run_live_full` → `dr_layer2::run_live_case` → `dr_layer3::run_live_case`. `run_live_with_redundancy` deleted. The CLI resolves both inputs once in `execute`, before the command match, so every arm shares one bundle. Deliberately *not* a field on `Layer2Config`, which is `Default`-constructed in several places — a defaulted field is the mechanism that caused this.

**Guarded.** `crates/layer2/tests/layer1_inputs_are_threaded.rs` asserts no `Layer1Inputs::default()` in non-test code under `layer2/src` or `layer3/src`, because a required argument stops this mistake but not the next one. Mutation-checked both ways: it failed on an injected `let _mutation = Layer1Inputs::default();` at `layer2/src/lib.rs:207` and passed once reverted. Its first version failed on `run_live_case`'s own doc comment, which is why it now skips comment lines. A second test asserts it actually reads the sources — a wrong path would make it pass having read nothing.

**Verified.**
- `cargo test --workspace`: **207 passed, 0 failed** (205 + the 2 new guards). clippy clean under `-D warnings`, fmt clean.
- Layer 3 JSON diffed with and without the flags: exactly 4 changed lines, all in the emitted candidate's Slot 1 confidence and statement. 1 emission both ways.
- Paralog ordering below rank 4 moves: CDK17 #7 → #5, once its domain-restricted TM-score (0.927) counts.
- **Anchor benchmark is unchanged.** `dr bench run --matrix-baseline ... --live` is byte-identical with and without the flags: 2 ran, 0 abstentions, recall@1 50.0%, MRR 0.500, 0 differentiating pairs. The harness scores compound emission and ranking; dimensions 2 and 7 move a *target's* composite, and here they change neither the top-3 target set nor which compounds clear four slots.

**Correction to my own framing.** Before doing the work I told the user "every benchmark number in the repo was computed with dimensions 2 and 7 `Unscored`." True, and misleading: it implies the numbers were wrong. They are the same numbers. What was wrong is the Slot 1 evidence statement inside the candidates.

**Also did not change: the generated set.** Run both ways on 2026-10-23, 100% abstention, recall@1 0.0%, MRR 0.000, 19 negatives rejected, 0 false positives, 0 emissions, 0 differentiating pairs — the same figures either way. `--structures` staged 97 files, so dimension 2 genuinely ran across the set through the `bench` path rather than being skipped. The two runs did not attempt the same entries (14 ran without the flags, 15 with), but the with-flags set is a strict superset and **every entry that ran in both returned the same status**, so the comparison holds: dimensions 2 and 7 move a target's composite and change no metric the harness reports.

**The entry-count difference is itself the `OQ-11` problem.** `dr_sources::http` builds one `reqwest::Client` with a 60 s timeout and **no retry, no backoff and no concurrency cap**. Three live runs of the identical 16-entry set on 2026-10-23 produced **0, 14 and 15 entries run**, the failures all at the first HGNC call (`error sending request for url (https://rest.genenames.org/fetch/symbol/...)`), against 16 of 16 on 2026-10-22. A direct `curl` of a failing URL returns 200 in 1.3 s.

The first of those runs failed all 16, and I checked rather than assumed that this change was not the cause: entry BM-M001 (DMD) failed at HGNC before any structure or redundancy work could run, and its `--structures` directory was still empty afterwards — no AlphaFold model was ever fetched. The anchor set runs clean with the flags.

So **the generated-set result is not currently reproducible run to run**, and that is independent of this change. Opened as **`OQ-11`**: coverage depends on whether an upstream host felt like answering, and a transient refusal becomes a hard `FAILED` entry. Blocks cohort-scale work (`OQ-3`) and any specificity claim resting on a particular negative count.

---

## 2026-10-23 (session 9c) — `OQ-10` resolved: yesterday's structural finding was an artifact, and I had published it

**The test.** Cut each protein down to its UniProt-annotated kinase domain and re-score. Result:

| paralog | whole | domain | Δ | % kinase |
|---|---|---|---|---|
| CDK5 | 0.912 | 0.913 | **+0.001** | 97% |
| CDK3 | 0.884 | 0.889 | +0.005 | 93% |
| CDK4 | 0.901 | 0.913 | +0.012 | 96% |
| CDK20 | 0.851 | 0.921 | +0.070 | 82% |
| CDK9 | 0.811 | 0.911 | +0.100 | 80% |
| CDK17 | 0.806 | 0.927 | +0.121 | 54% |
| CDKL1 | 0.851 | **0.980** | +0.129 | 80% |
| **CDKL2** | **0.632** | **0.959** | **+0.327** | 58% |
| CDKL3 | 0.523 | 0.960 | **+0.437** | 48% |

**Δ tracks kinase fraction, not fold similarity.** CDKL5 is only 30% kinase domain (285 of 960 residues), so every whole-protein comparison was dominated by how much non-kinase bulk the *other* protein carried. `alntmscore` is normalised by alignment length; that is what it was reporting.

**So `D-026` was wrong, and I had written it up with a nine-row table and a plain-language section in `phase1-status.md` saying the project's central gene "turns out to be the least shape-similar of its whole family".** Domain-restricted, the three CDKL paralogs are the top three — CDKL1 0.980, CDKL3 0.960, CDKL2 0.959 — exactly as biology predicts. `D-026` amended in place with a withdrawal pointer; the log stays append-only. I did flag the caveat as a hypothesis at the time, which is the only thing that stops this being worse: the right move would have been to run the hour-long test before publishing the finding, not after.

**What survives, and it is narrower than either story.** Domain-restricted, all nine paralogs score **0.889–0.980** — a 0.09 spread, all far above the 0.5 same-fold threshold. **Dimension 2 cannot discriminate within a kinase family.** It is a useful filter (it would catch a paralog that does not share the fold) and a poor discriminator among ones that do. Phase 2's criterion is therefore not "computed evidence points away from CDKL2" (the artifact) nor "it supports CDKL2" — it is that **this dimension cannot carry that weight**. ADSS1→ADSS2 at 0.990 is a different case: near-identical fold, and that anchor has computed support on both new dimensions.

**Built** (`D-027`): `dr_sources::uniprot` domain lookup (matched by description, not position; unknown boundaries dropped rather than defaulted to 0); `foldseek::carve_domain` (PDB fixed-column filter — an empty carve is an error, because wrong numbering would otherwise hand Foldseek two empty files and report "no shared fold" for two identical proteins); `foldseek::ComparisonBasis`, so every summary names whether it is domain-restricted or whole-protein with the ranges. Layer 1 restricts when both proteins have an annotation and falls back to whole-protein, labelled, when not.

**Not fixed.** The domain comes from UniProt curation, not a structural alignment, so a pair annotated inconsistently is compared over slightly different regions. The ranges are printed so that is visible.

Workspace **205 tests**, clippy clean under `-D warnings`, fmt clean.

---

## 2026-10-23 (session 9b) — Foldseek installed; dimension 2 computed; it does not support CDKL2

**The binary went on and `D-025`'s integration ran for real.** Three invocation facts, verified against foldseek `463739e`, all of which produced a *wrong but plausible* answer first:

- **`easy-search`'s third positional is an output path, not a stream.** Passing `stdout` creates a file called `stdout` in the working directory and prints only progress chatter. My first run read that as "no alignment found" — and it had in fact computed the answer and written it to a stray file in the repo root. Fixed to write and read a real result file.
- **`-e inf` is needed for pairwise use.** Default E-value is a database-search threshold.
- **Output is scientific notation** (`6.320E-01`).

I also initially blamed the E-value for the empty result. That was wrong — the default threshold passes this pair fine. The output path was the only bug.

**The result, and it is not what the project would have wanted.**

| anchor | TM-score | dimension 7 | composite |
|---|---|---|---|
| ADSS1 → **ADSS2** | **0.990** | measured, −1.134 | 0.802, 6/7 |
| CDKL5 → **CDKL2** | **0.632** | uninformative | 0.617, 6/7 |

**ADSS1 is now supported by computed evidence on both new dimensions.** Near-identical fold plus a measured double-knockout interaction.

**CDKL2 has the lowest TM-score of CDKL5's family.** CDK5 0.912, CDK4 0.901, CDK3 0.884, CDKL1 0.851, CDK20 0.851, CDK9 0.811, CDK17 0.806 — then CDKL2 at 0.632. It still ranks #1 overall **only because `substrate_overlap` 0.90 and `published_compensation` 0.85 both come from `PMID:38326557`**, the paper that already says CDKL2 compensates for CDKL5. The one computed dimension added since Phase 2 began ranks it near the bottom of its own family.

**Not a refutation, and the caveat must not be used to wave it away.** The published evidence is substrate-level (Silvestre: CDKL2 phosphorylates CDKL5 substrates in mouse brain), which TM-score cannot address. And `alntmscore` is alignment-length-normalised while these proteins differ sharply in architecture — CDKL5 is ~960 aa with a large disordered C-terminus, CDK5 ~292 aa and almost all kinase domain — so this may be measuring "how much of this protein is a clean kinase domain" rather than functional substitutability. That is a hypothesis about the metric, testable by scoring kinase domains alone (`OQ-10`), not a reason to discount the number.

**Where Phase 2 stands.** Success criterion still not met, and the position is now *worse specified* than before: it is no longer that computed evidence is missing for CDKL2, but that the computed evidence now available points elsewhere. The project's central pairing rests today on one paper.

**Verified:** `cargo run -p dr-cli -- --structures <dir> layer1 run cases/{cdkl5_n1,adss1}.yaml`, both anchors 6/7 dimensions. Workspace **197 tests**, clippy clean under `-D warnings`, fmt clean.

---

## 2026-10-23 (session 9) — dimension 2 built end to end except the binary; two retrieval traps; a wrong accession caught

**Built `dr_sources::alphafold` and `dr_sources::foldseek`** (`D-025`), wired through `dr_layer1::run_live_full` and `dr --structures <dir>`. This is §3.1b's last computable dimension — the one that could add **computed** evidence for CDKL5→CDKL2, where dimension 7 cannot (`D-023`) and where the current #1 ranking rests on two cited dimensions from `PMID:38326557`.

**`StructuralEvidence` has four states**, matching dimension 7's pattern: `NotRun` (binary absent / not requested) and `NoStructure` are gaps and report `Unscored`; `NoAlignment` is **scored at 0.0**, because both models existed and were compared and the answer is that they share no fold; `Measured` carries the TM-score. §3.1b names this exact failure in v0.1 — BLASTP never executed, Foldseek never run, GTEx substituted with categorical labels, all three reporting as scored.

**Verified live.** All four anchor structures fetch: CDKL5 `O76039`, CDKL2 `Q92772`, ADSS1 `Q8N142`, ADSS2 `P30520`, 420–870 kB of mmCIF each.

**Two traps, both returning HTML where mmCIF is expected.**
- **A pinned model version rots into a 403.** I first built `.../AF-{acc}-F1-model_v4.cif` directly; every such URL now returns HTTP 403 because AlphaFold DB has moved to **v6**. Now resolved through `/api/prediction/{accession}`, with the returned `cifUrl` and `latestVersion` recorded in provenance.
- **The file host rejects curl-shaped User-Agents.** No UA or `curl/8.0 ...` → 403; the project's own `dr-sources/0.1.0` → 200. The Rust client needed no change, but a shell reproduction fails misleadingly without `-A`, which looks exactly like the service being down.

`alphafold::looks_like_mmcif` guards both; without it a 403 page reaches Foldseek and fails three steps later as an opaque parse error.

**An accession error, caught and worth recording.** A fixture used `P51608` labelled "CDKL5". `P51608` is **MECP2**; CDKL5 is `O76039`. All four verified against `rest.uniprot.org`. It was only a test comment, but invariant 3 exists because this substitution is silent — and `P51608` genuinely appears in this repo as MECP2 in a generated benchmark case, which is what made the mistake plausible.

**A bug the compiler caught.** The computed `structure` value was being dropped and the bundle built with `StructuralEvidence::default()` — dimension 2 would have reported `NotRun` even after a successful Foldseek run. Surfaced only as an unused-variable warning.

**Not done, and it is the headline limit: Foldseek is not installed in this environment.** The integration is complete and its parser tested against recorded output, but **no TM-score has been computed**, so dimension 2 is still `Unscored` for both anchors and **Phase 2's success criterion is unchanged**. Installing a third-party executable is not something to do unasked. `dr --structures` warns and the dimension abstains rather than estimating from sequence identity.

Workspace **197 tests**, clippy clean under `-D warnings`, fmt clean.

---

## 2026-10-22 (session 8c) — `OQ-1` resolved by finally running the probe; my prediction was wrong, and the right answer is better

**Ran `tahoe_check/tahoe_probe.py`**, open and unrun since before any code existed. Two operational problems first: Tahoe's layout had moved (DE tables and metadata now under `metadata/`; the probe's paths 404), and DuckDB `httpfs` against remote parquet issues thousands of range requests, which exhausts HuggingFace's anonymous limit of 3,000 per 300s and fails as a `SerializationException` rather than anything network-shaped. Fixed both: paths updated, and `--local` added so shards are fetched whole (one request each) and queried off disk.

**The answer, and it is not what I predicted.** `OQ-1` asked whether Tahoe's all-cancer-line data can serve as a prior for neuronally-biased targets; the pre-check was "is CDKL2 expressed at all?". In A549 (2 shards, 90 drugs, DESeq2 `baseMean`):

| gene | median baseMean | expressed |
|---|---|---|
| CDKL5 | **427.3** | 128/128 |
| ADSS2 | 101.3 | 128/128 |
| CDKL2 | **19.7** | 122/128 |
| ADSS1 | 9.9 | 117/127 |

I had predicted non-expression, extrapolating from the single H1299 data point `D-023` rests on (CDKL5 0.33, CDKL2 0.68). One cell line, different normalisation, and it does not generalise. **Tahoe is usable as a shortlisting prior for these targets.**

**Which made Flister Table S5 readable, and it says something uncomfortable.** 20 cell lines including A549:

```
CDKL2_CDKL5   every context >= -0.24;  A549 = +0.92
CDKL1_CDKL5   strongest -0.62
CDKL3_CDKL5   strongest -0.91
```

In a line that demonstrably expresses both genes, CDKL5 and CDKL2 show **no buffering at all** — A549 is positive, the opposite direction. At face value that is evidence against this project's central hypothesis.

**It should not be taken at face value, and the reason is not the one I gave yesterday.** These screens read out proliferation. A549 is a lung adenocarcinoma line whose growth does not depend on CDKL5 phosphorylating neuronal substrates, so its fitness says nothing about whether CDKL2 covers that function where it matters. `D-023` argued the CDKL5 question needs a neuronal assay *because the genes are not expressed*; they are. The correct argument is the **readout**, and it is a stronger claim — no further cancer-line screening resolves it, and expression data cannot detect the problem.

**Decided (`D-024`).** A null from a fitness-readout screen may raise dimension 7 but never lower it for a target whose relevant function is not cell fitness. `RedundancyReading::NullResult` carries the null to Layer 1, which holds `case.target_tissues` and decides: proliferative → scored 0.05; brain/muscle/nerve/**unknown** → `NotInformative` with the readout stated. Unknown counts as not-relevant so an unrecognised context suppresses a negative rather than asserting one. Positive hits from the same screen still count in full — the dataset is not dismissed, only its nulls, and only for targets it cannot speak to. This is `D-017`'s asymmetry one layer down, pointing at a false negative.

**Not verified / limits.** The expression read is **one cell line (A549)** from 2 of 1,000 shards, not the 50-line panel — enough to refute "not expressed", not enough to characterise the panel. `baseMean` is a normalised count, not TPM, and is not directly comparable to Flister's log2 expression column. Table S5's 20 contexts are still not loaded into the pipeline: with the new rule every one of its CDKL5 nulls is discarded for a brain target anyway, so loading them would add volume and no information.

Workspace **187 tests**, clippy clean under `-D warnings`, fmt clean.

---

## 2026-10-22 (session 8b) — the AbbVie 36K paralog screen, obtained in a browser; and a correction I had written with confidence and no evidence

**Got the dataset.** `curl` and automated fetches were blocked (HTTP 403/429); the bioRxiv supplementary page loaded first try in a browser and served the link. 59 MB zip, eight supplemental tables. Flister MJ, Verduzco D, Petiwala S, Ghekas C, Shi X, Lu C, Dezso Z, *"Mapping Genetic Interactions of All Paralogs in the Human Genome"*, bioRxiv `10.1101/2024.07.16.603642`. Extracted to 35,108 pairs via `bench/extract/paralog_redundancy_flister2024.py`; loads through `ParalogRedundancyLibrary::load_flister_2024_gi`. **Both anchor pairs are in it.**

**I had to withdraw a correction.** `D-022`, written earlier the same day, "corrected" `ARCHITECTURE.md` §3.1b for attributing a 36,648-pair screen to AbbVie. The paper's authors are AbbVie and its Table S1 is named `36K_paralog_enCas12_library`. §3.1b was right in every particular. What I actually had was a failed download, and I wrote it up as a fact about the literature. Recorded in `D-023`, and the general form is in `CLAUDE.md`: *"I could not fetch it" is not evidence about what exists.*

**The finding, and it is the important part of this session.** The screen covers CDKL5/CDKL2 — and cannot say anything about it.

| pair | diff_z | expression (NCI-H1299) | reading |
|---|---|---|---|
| ADSS1 / ADSS2 | −1.134 | 4.25, 5.13 — both on | **measured**: weak buffering, dimension 7 = 0.35 |
| CDKL2 / CDKL5 | −0.711 | 0.68, **0.33** — neither on | **no information** |
| CDKL1 / CDKL5 | −1.531 | 2.15, **0.33** | **no information**, despite looking like buffering |

A fitness screen cannot show that one gene covers for another when neither is transcribed. The near-zero CDKL2/CDKL5 score is what an unexpressed pair always produces. **Scoring it as "measured, no buffering" would have retired this project's central hypothesis on the strength of an experiment incapable of testing it** — and the scoring bands as written in `D-022` would have done exactly that, putting CDKL1/CDKL5 at 0.60 "sub-threshold buffering" off a gene sitting at 0.33. `RedundancyEvidence` gained a fourth state, `NotInformative`, and `ContextScore::is_informative` gates on `EXPRESSION_FLOOR = 1.0`. Pinned by `a_buffering_looking_score_is_still_suppressed_when_the_gene_is_off`.

This is `D-017`'s tissue-relevance problem one layer down and pointing the other way. `D-017` withholds cancer-line L1000 from Slot 2 because it might assert something false *for* a drug. Here the same bias threatened to assert a false *negative* about the mechanism — harder to catch, because a negative reads as rigour.

**Phase 2's success criterion: half met, and the other half is not a data problem.** ADSS1 → ADSS2 now carries measured double-knockout evidence (5/7 dimensions, composite 0.778). CDKL5 → CDKL2 is unchanged at 5/7 / 0.615 and still rests on `PMID:38326557` for its two strongest dimensions. No existing screen fixes that: every published paralog double-knockout screen is a proliferation assay in cancer lines, and CDKL5 is a neuronal gene none of them express. The ask is now specific enough to cost — a CDKL5×CDKL2 knockout in a neuronal model, plausibly the Rarebase NGN2 line `D-017` already uses, with a readout that is not proliferation. Tracked as `OQ-9`; `OQ-8` is resolved.

**Not verified.** The expression floor of 1.0 is a judgement call on a log2 scale; the evidence it is in the right neighbourhood is that anything between ~1 and ~3 separates the two anchors identically. Table S5's ~20 additional cell lines are **not** loaded, because that table carries no expression columns and loading it would reintroduce exactly the ungated nulls this session removed. One interpretable context beats twenty ambiguous ones.

Workspace **186 tests**, clippy clean under `-D warnings`, fmt clean.

---

## 2026-10-22 (session 8) — Phase 1 gaps closed; Phase 2 dimension 7 built; the anchors turn out not to be in any obtainable screen

**Snapshot tests, finally** (`D-021`). `ARCHITECTURE.md` §8 has asked since v0.2 for an answer to "did this refactor change what we emit for CDKL5?" and nothing could answer it. Three offline, deterministic files: the variant gate across all 72 consequence × zygosity × inheritance combinations; the seven-dimension paralog scorer; Slot 4 including the `D-020` case. Fixtures carry fixed dates so snapshots do not churn, and values are chosen to avoid degenerate results — a single-tissue expression fixture gives cosine 1.00 by construction and tests nothing. Three gate invariants are asserted as well as snapshotted, because a snapshot needs a human to read it.

**The PaperQA2 sidecar is moot** (`D-021`). §8 said "sidecar first, reimplement in Phase 2 if Engine L survives the week-one test". Engine L survived on 2026-10-18 (`D-014`) **without the sidecar ever being built**. The conditional resolved and nobody wrote it down; now recorded. No Python in the critical path.

**The evidence store is not built, and is now visible** (`OQ-7`). `sqlx` + SQLite appears nowhere. The file cache satisfies invariant 4 but holds raw responses, not derived evidence: nothing can answer "every candidate that ever rested on `PMID:38326557`". Deferred deliberately, not forgotten.

**Phase 2, dimension 7: built and wired** (`D-022`). `dr_sources::paralog_redundancy` loads Dede et al. 2020 Additional file 3 (`PMID:33059726`, CC BY) — an enCas12a combinatorial double-knockout screen, 403 paralog pairs × 3 cancer lines, zdLFC. `dr --redundancy <path>`, threaded through `run_live_with_redundancy`. Verified against the real file: 403 pairs parse, 24 fall below the authors' −3 synthetic-lethal threshold, reproducing their published count. A committed 5-row verbatim excerpt tests the parser against real bytes rather than only synthetic fixtures.

**The lookup has three outcomes, not two.** First version used `Option`, and the report said *"dataset not loaded"* while a 403-pair dataset sat loaded in memory. "Nothing was consulted" and "something was consulted and does not cover this pair" are different claims that happen to produce the same `Unscored` dimension, and they imply different next steps — find the data, versus run the experiment. Now a three-state enum; the report reads *"not screened: Dede 2020 enCas12a double-knockout screen covers 403 paralog pair(s) and this is not one of them"*.

**Verified, and it is the finding of the session: neither anchor pair is in the screen.** Not CDKL5/CDKL2, not ADSS1/ADSS2, not under the pre-rename spellings. Dede et al. selected pairs for essentiality in cancer cell lines, which is a different criterion from "causes a rare monogenic disease". So **Phase 2's success criterion cannot currently be met**: CDKL2's #1 rank still rests on `substrate_overlap` 0.90 and `published_compensation` 0.85, both from `PMID:38326557` — a paper that already says CDKL2 compensates for CDKL5. The circularity Phase 2 exists to break is intact, and no amount of further building removes it without data. Asserted in a test, so it cannot quietly stop being true.

**Correction to `ARCHITECTURE.md` §3.1b.** It described "the AbbVie enAsCas12a double-knockout screen covering all 36,648 human paralog pairs". The obtainable enCas12a screen covers **403**. The 36,648 figure belongs to a later genome-scale study (2024 bioRxiv `10.1101/2024.07.16.603642` / 2025 *Cell Reports*). **Not verified** — publisher returned HTTP 403 and bioRxiv HTTP 429, so whether that data is downloadable, and whether it covers our anchors, is unknown. No URL recorded, because a plausible-looking one is worse than none. Tracked as `OQ-8`, the highest-value acquisition for Phase 2.

**Also fixed.** `MRR -0.000` in the benchmark report (`f64`'s `Sum` identity is `-0.0`). The baseline denominator counted unranked rows — the same two-populations error `D-019` exists to correct, surviving in `matrix_extract.py`; DMD read `#680/1748` where 1,742 drugs were ranked. The generator was non-deterministic (DuckDB row order); now byte-identical across runs.

**Regression check:** anchors unchanged — allopurinol emitted #1 for CDKL5, metformin for ADSS1. Workspace **181 tests**, clippy clean under `-D warnings`, fmt clean.

---

## 2026-10-22 (session 7) — `OQ-4` resolved: ClinVar supplies the variant; labeled set grows 2 → 32; `D-018`'s negatives claim corrected

**Resolved the open decision rather than taking either option it offered.** `OQ-4` framed scaling the labeled set as a choice between hand-curating ~20 variants and scoring a disease-level arm that skips Layer 1a. Neither was needed: Layer 1a needs a *molecular consequence*, and ClinVar publishes pathogenic variants with a review status and an HGVS name from which the consequence class is readable. Every entry now carries a real, cited, dated variant and the variant gate stays intact (`D-019`).

**Built.** `bench/extract/benchmark_entries.py` — one-off generator joining six sources: `everycure/disease-list` (MONDO + Orphanet xref + speciality flags) → Orphanet `en_product6` (causal gene + HGNC/Ensembl/SwissProt) → ClinVar `variant_summary` (variant + HGVS + review status) → Orphanet `en_product9_ages` (inheritance → zygosity) → Orphanet `en_product4` (HPO → tissue) → `everycure/matrix-scores` (labels). Output: `bench/labeled_set_matrix.yaml` (32 entries, 16 runnable, 26 positives, 66 negatives) and `bench/cases/` (16 generated cases). Plus `crates/bench/tests/matrix_labeled_set.rs`, 10 tests. Workspace: **161 tests** (was 149), clippy clean under `-D warnings`, fmt clean.

**Verified, by reading the data rather than the column names.**

- **`matrix-scores` holds two row populations, and `D-018` got this wrong.** 39,444,648 rows are scored (`rank_drug` + `source_ec_id` present) and carry the `ec_indications_list_*` labels. 63,454 rows have **neither**, and hold **all** 25,046 `is_known_positive` and **all** 38,408 `is_known_negative` flags. Not one known-positive or known-negative row is scored; the two label families are mutually exclusive. `D-018` proposed those 38,408 negatives as ORDON's replacement without noticing they have no drug name and no rank. They resolve to a name only through `drug-list.translator_id` (27,175 of 38,408, 71%, 1,435 diseases) and **can never carry a MATRIX baseline rank**. `D-018` amended in place with a forward pointer; the log stays append-only.
- **My own first pass was wrong in the same direction.** Counting labels without splitting the populations reported 97 candidate diseases averaging ~20 labels each. The true figure is 32 candidates whose positives come from a different column family. Caught by joining to `drug-list` and getting NULL names on every DMD label.
- **ClinVar pools a gene's variants across every disorder it causes.** Gating on `PhenotypeIDS` naming the entry's MONDO id or Orphanet code caught a real error: RYR1 malignant hyperthermia (`MONDO:0018493`) is a gain-of-function channelopathy whose ClinVar variants are all missense, but the gene's best-reviewed derivable variant is a frameshift annotated to *central core myopathy*. Without the gate the entry would have run the pipeline against a variant causing a different disease.
- **An empty `target_tissues` is not neutral.** `dr_layer3::tissue::context_matches_target_tissues` returns **`true`** when the list is empty, so a generated case with no tissue would make Slot 3 trivially satisfiable and inflate every emission count. Tissue is now required; 5 diseases are declined for lacking one. Asserted by a test.

**What the generator refuses to do.** 16 of 32 entries are declined with the reason recorded rather than guessed around: 5 no brain/muscle tissue, 4 no ClinVar variant linked to that disease, 4 no disease-linked variant whose consequence is readable from its HGVS name (missense and in-frame indels excluded — hypomorphic / dominant-negative / gain-of-function are not distinguishable from the string, and they decide whether paralog upregulation is permitted at all), 3 gain-of-function genes where paralog upregulation is contraindicated.

**Not verified / stated limits.**

- **NMD is assumed, not checked.** PTC variants are emitted as `nonsense_or_frameshift_with_nmd`; `variant_summary.txt` carries no exon structure, so a PTC in the final exon would escape NMD. Affects `endogenous_adaptation_plausible` only — `paralog_upregulation_permitted` is driven by loss of function, which the Orphanet association type and the variant class together establish. Recorded in each affected entry's `notes`.
- **Generated cases are representative, not real patients.** The variant is real and cited; pairing it with a patient context is constructed. Every case file says so and a test asserts the header is present.
- **The phenotype gate is the submitters' annotation**, not an independent judgement, and is weaker where one variant is annotated to several disorders at once.
- **MATRIX's own curation is not clean.** It lists olipudase alfa (an ASMD drug) as an on-label indication for achondroplasia. Labels are taken as given rather than silently corrected.

**Two labeled sets, deliberately not merged.** `bench/labeled_set.yaml` keeps the two hand-verified anchors; `bench/labeled_set_matrix.yaml` holds the generated 32. They carry different evidence and measure different things — merging would average a deep hand-verified mechanistic route into a broad shallow one and report a single misleading recall figure. A test asserts they stay disjoint.

**The live run, reported as it came out.** `dr bench run --labeled-set bench/labeled_set_matrix.yaml --matrix-baseline data/benchmark/matrix_baseline.csv --live`, 2026-10-22, against live PubTator / Ensembl / GTEx / Open Targets / LINCS / OpenFDA:

```
entries     32 total | 16 ran | 16 not attempted | 0 failed
abstention  16 of 16 ran = 100.0%
positives   13 scored (13 confirmatory) | 0 recovered | 1 withheld | 12 not surfaced | 13 not run
recall      @1 0.0% | @5 0.0% | @10 0.0% | MRR 0.000
negatives   19 scored | 19 rejected | 0 false positives = 0.0%
coverage    34.8% of labeled pairs attempted
unlabeled   0 emissions
DIFFERENTIATING PAIRS  none
```

**Read it this way, because three of those lines are easy to over-read.**

- **Recall is 0%, and that was the expected result, not a regression.** All 13 scored positives are curated MATRIX *indications* — trofinetide for Rett, laronidase for Hurler, omaveloxolone for Friedreich ataxia, belzutifan for VHL, three DMD therapies. These are enzyme replacement, gene therapy and symptomatic agents. **None of them is reachable by a paralog-compensation route**, which is the only route this pipeline has. `D-007` assigns exactly this half of the problem to the formulary baseline. A recall figure against this label set measures whether we are a formulary, and we are not one. It is reported because hiding it would be worse, not because it is the number to improve.
- **0 false positives on 19 negatives is not evidence of specificity.** Abstention was 100%: a system that emits nothing has a perfect false-positive rate trivially. Specificity is only informative *conditional on emitting something*, and that condition did not occur once in this run. The negatives are still worth having — they are the first in the repo, and they will start measuring something the moment emission is non-zero — but today they measure nothing. Noted in `bench/README.md` so a later reader does not quote the 0.0% as a result.
- **100% abstention is the four-slot contract working, not the pipeline failing.** Five candidates reached slot evaluation and all five were withheld on the same two slots — compound→target effect and tissue/context plausibility. Nothing was emitted on three slots.

**What the run actually demonstrates.** 16 of 16 runnable entries completed against live sources with zero crashes; the declined 16 carry their reasons through to the report; nothing was emitted that should not have been; and `unlabeled emissions: 0` means the pipeline invented nothing outside the label set. That is a working harness over a broad set, which is what `OQ-4` was for. It is not evidence that the scientific route works at breadth, and `OQ-5` remains at zero.

**A near-miss worth recording.** Three of the five withheld candidates were desflurane, isoflurane and sevoflurane, proposed for *malignant hyperthermia* — the canonical triggering agents for that disease. They were blocked by two empty slots, not by the safety check. Pulling on that produced `D-020`: the safety slot was clearing compounds it had never tested whenever no hazard keyword could be derived from the case. It now fails closed. The benchmark path was never affected, but a contraindicated drug was getting a clean safety record from the ad-hoc CLI, which is the worst direction for this project to be wrong in.

**Two defects in the benchmark machinery itself, both found by regenerating rather than by a test.**

- **The baseline denominator counted unranked rows.** `matrix_extract.py` computed `drugs_scored` over *all* of a disease's `matrix-scores` rows, so the unscored residue sat in the denominator of a rank drawn only from the scored rows: DMD read `#680/1748` where 1,742 drugs were ranked. Ranks were always right; `BaselineRank::percentile` was slightly flattering. **This is the same two-populations error `D-019` was written to correct, surviving in a second script** — which is the real lesson, not the six-row discrepancy.
- **The generator was not deterministic.** Positives were emitted in DuckDB row order, so regenerating shuffled Viltolarsen against Givinostat for no reason and buried any real diff in noise. Now ordered by rank then name; two consecutive runs verified byte-identical, including the cases.

Also fixed: `MRR -0.000` in the report. `f64`'s `Sum` identity is `-0.0`, so a fully abstaining run rendered a negative zero — harmless arithmetic, but it reads as a bug in a report whose whole purpose is to be taken literally.

**Regression check on the anchors:** unchanged. Allopurinol still emitted #1 for CDKL5 (MATRIX #56, TxGNN #7,077), metformin still emitted for ADSS1. Workspace **161 tests**, clippy clean under `-D warnings`, fmt clean.

---

## 2026-10-22 (session 6) — §7 benchmark harness built; ORDON rejected as a negative set; MATRIX measured as a much stronger baseline than TxGNN

**Built.** `crates/bench` (`dr-bench`), the last outstanding Phase 1 component in `ARCHITECTURE.md` §9.
- `labels.rs`: `LabeledSet` / `BenchmarkEntry` / `PairLabel`, `LabelBasis` (basis determines verdict, so a caller cannot mark an on-label approval negative), `CaseAvailability` (`Runnable` vs `Unavailable { reason }`), `TxgnnFile`, and `UntunableEffect` — which holds the n=9 pilot's −63.2% as prose with **no accessor returning `f64`**, so a ranker cannot be tuned against it.
- `metrics.rs`: `PairOutcome` (`Emitted` / `Withheld` / `NotSurfaced` / `NotRun`), `EntryStatus` (`Ran { abstained }` / `NotAttempted` / `Failed` — a pipeline crash is counted separately from a coverage gap), `aggregate`, and `DifferentiatingPair`.
- `baseline.rs`: `BaselineRank`, `TxgnnArm` over the committed `txgnn/` CSVs, `MatrixArm` over a tidy CSV extract. An uncovered pair returns `None`, never a default rank.
- `lib.rs`: `Baselines::load_for`, `score_entry`, `score_all`, `BenchmarkReport`.
- `bench/labeled_set.yaml`, `bench/extract/matrix_extract.py`, `bench/README.md`.
- `crates/cli`: `dr bench run [--live] [--matrix-baseline <csv>]`, `--format table|csv|json`.

**Verified by downloading and reading the real files (not inferred):**
- **ORDON cannot supply negatives — `ARCHITECTURE.md` §7 and `D-004` were wrong about its shape.** Zenodo record `20694608`, `ORDON_df.csv`, md5 `e3370694421bb5dd2c2dea218bc662c7`, 5,000 rows. Columns: `d1_disease_id, d1_disease_label, d2_disease_id, d2_disease_label, unique_key` — **no drug axis**, `ORPHA_` ids. The 793-diseases / 5,000-pairs figures in our notes were right; the description "negative set (true non-indications)" was not. Corrected in `ARCHITECTURE.md` §7, `docs/data-sources.md` and `D-018`.
- **Negatives come from MATRIX instead.** `everycure/matrix-scores`: 39,508,102 rows (matching the advertised 39.5M), 24,371 diseases × 3,432 drugs, **38,408 `is_known_negative`** and 25,046 `is_known_positive`, in the positives' own identifier space. All 11 shards downloaded (3.6 GB, gitignored under `data/benchmark/`).
- **`rank_drug`, not `rank_disease`.** On `MONDO:0100039` (1,748 scored drugs) `rank_drug` runs 1..1,748 and ranks drugs within the disease; `rank_disease` runs 1,363..18,925 and ranks diseases within the drug. The first version of `MatrixArm` read the wrong one. Also: `scores.source` is a CHEBI CURIE while `drug-list.id` is an `EC:` id — the join key is `scores.source_ec_id`, and getting it wrong returns zero rows silently.
- **MATRIX is a far stronger baseline than TxGNN on the CDKL5 anchor.** MATRIX `rank_drug` of 1,748 vs TxGNN of 7,957:

  | disease | drug | MATRIX | TxGNN |
  |---|---|---|---|
  | CDKL5 disorder (`MONDO:0100039`) | Allopurinol | **56** | **7,077** |
  | CDKL5 disorder | Clozapine | 31 | 1 |
  | CDKL5 disorder | Ganaxolone (on-label) | 650 | 3,515 |
  | ADSS1 myopathy (`MONDO:0014877`) | Metformin | **857** | **7,408** |

  Allopurinol/CDKL5 is a differentiating pair against TxGNN and **not** against MATRIX (#56 is the top 3.2%). `DifferentiatingPair` therefore requires *every* covering arm to bury a pair; scoring against the least favourable arm would manufacture this project's headline claim. MATRIX's own weaknesses are visible too: it ranks clozapine #31 for an epilepsy disorder and its own curated on-label pair #650.
- **The labeled set does not cover the anchor cases.** Across `MONDO:0014877`, `MONDO:0100039` and `MONDO:0010396` there is exactly **one** curated indication in `everycure/indications-list` (Ganaxolone × CDKL5 disorder, on-label) and **zero** `is_known_negative` rows. Specificity is unmeasurable on the anchors. ADSS1 myopathy carries no labels at all and is marked `unscorable_reason`.
- **TxGNN entries #1 and #2 filed against the real CSVs** (`crates/bench/tests/txgnn_baseline.rs`), asserting Metformin #7,408/7,957 (percentile 6.912) on ADSS1 and Allopurinol #7,077/7,957 with Clozapine #1 on CDKL5, read from `txgnn/results*/` rather than restated from the summaries.
- **Extract produced:** `data/benchmark/matrix_baseline.csv`, 5,244 rows over the three anchor MONDO terms, 1,748/1,748 drugs name-resolved per disease.
- **Test coverage:** 149 tests across the workspace (was 113), clippy clean (`0` warnings) under `-D warnings`, `cargo fmt --check` clean. Workspace line coverage is **91.46%**, down from `96.13%` — the new `render_bench` CSV/table formatter is the largest untested surface remaining; its format test covers all three formats but not every branch.

**Deliberately not done, and why.**
- **No fabricated labels.** Metformin is *not* a labeled positive for ADSS1 myopathy: the supporting evidence (Cheng 2022, `PMID:36058289`) is a mechanistic measurement, not an indication, and labeling our own hypothesis would make the benchmark score the pipeline against its own premise. Asserted by a test in `crates/bench/tests/labeled_set.rs`.
- **No circular negatives.** Clozapine (CDKL5) and penicillamine (ADSS1) are the obvious negative candidates, and both are excluded: Layer 3 rejects them by reading the same FDA labels a negative label would come from, so scoring them would measure wiring, not generalisation.
- **The labeled set has two entries, not the 20–50 §7 asks for.** The blocker is that our input is a variant and MATRIX is disease-level; see `OQ-4` in `docs/decisions.md`.

**Verified live** (`dr bench run --matrix-baseline data/benchmark/matrix_baseline.csv --live`, both anchors through Layers 1→3 against live APIs with a fresh date-keyed cache). Both entries ran; `0` failed; `coverage 100.0%` of labeled pairs attempted. Three results, two of them unwelcome:

| metric | value |
|---|---|
| positives scored | 2 (1 confirmatory) |
| recovered | 1 — `Allopurinol` emitted **#1** on CDKL5 |
| not surfaced | 1 — `Ganaxolone`, the only confirmatory positive |
| recall @1 / @5 / @10 | 50.0% / 50.0% / 50.0%, MRR 0.500 |
| abstention rate | 0.0% of 2 runnable |
| negatives | none exist, so specificity is `n/a` |
| unlabeled emissions | 1 — `Metformin` on ADSS1 (the hypothesis, correctly unlabeled) |
| **differentiating pairs** | **none** |

1. **The headline claim does not survive the stronger baseline.** Zero differentiating pairs, because the one positive we recover — allopurinol on CDKL5 — is ranked #56/1,748 by MATRIX, inside the top-100 cutoff. Against TxGNN alone it would have counted. The project's central argument ("pairs the mechanistic route recovers and the baseline ranks poorly") is **not yet demonstrated on the anchors against the best available baseline.** That is the single most important number produced this session.
2. **Confirmatory recall on the anchors is 0/1.** The pipeline did not surface `Ganaxolone`, the FDA-approved CDKL5 therapy. This is structural rather than a bug: ganaxolone is a symptomatic GABA-A modulator with no paralog-compensation mechanism, and Layer 1 selects a paralog target before Layer 2 ever looks for a compound. It is the exact division of labour `D-007` describes — knowledge-graph methods recover the standard formulary, the mechanistic route does not, and the two are complementary. Worth stating plainly: **this harness measures a narrow route, and a 50% recall figure on two positives should not be read as a system-level score.**
3. **Abstention rate is 0.0% on two cases.** Too small to mean anything yet, but it is now tracked (`D-010`), and both anchors emitting a candidate is consistent with the 2026-10-18 Layer 3 runs.

---

## 2026-10-18 (session 5) — Layer 3 (Adversarial Verification, Four-Slot Contract Assembly & DrugMechDB Paths) completed and verified on both anchor cases (`96.13%` line coverage)

**Built.**
- `crates/core/src/provenance.rs`: added `DbSource::OpenFda`.
- `crates/sources/src/openfda.rs`: OpenFDA `/drug/label.json` client (`OpenFdaLabel`, `parse_best_label` selecting single-ingredient labels over combination products across `limit=3` results, `find_warning_matches` scanning `boxed_warning`, `contraindications`, `warnings_and_precautions`, `warnings`, and `adverse_reactions` while excluding `indications_and_usage`, and `fetch_drug_label` caching HTTP 404 responses as `{"results":[]}`).
- `crates/layer3` (`dr-layer3`):
  - `isoform.rs` (Rule 1): `IsoformResolution` (`Resolved` vs `Unresolved`), `IsoformMethod` (`DirectCellScreenAccession`, `AntibodyImmunogenVerified`, `InlinePubTatorGeneAccession`, `L1000ProbeGeneId`), blocking unresolved alias claims from filling Slot 2 (`D-008`, `D-017`).
  - `direction.rs` (Rule 2): `OnSidesLibrary` (`builtin` + YAML/CSV loader), `derive_phenotype_hazard_keywords`, `evaluate_safety_direction`, and `run_direction_check` combining OpenFDA SPL prescribing labels, OnSIDES v3.1.0 warnings, PubTator 3 `@CHEMICAL_* -[CAUSE]-> @DISEASE_*` edges, and Layer 1 target ceiling risk tiers.
  - `tissue.rs` (Rule 3): `evaluate_tissue_context` and `context_matches_target_tissues`, enforcing strict withholding of cancer-cell-line-only SigCom LINCS L1000 hits (`tissue_matched == false`) and non-target-tissue measurements (such as pancreatic islets for skeletal muscle disease) at Slot 3 (`OQ-1`, `D-017`).
  - `counter_evidence.rs` (Rules 4 & 5): `SourceType` (`PeerReviewed`, `Preprint`, `RegulatoryLabel`, `CuratedDatabase`, `ComputationalPrediction`, `ExpertCorrespondence`), `TaggedSource`, `CounterEvidenceReport`, and `evaluate_counter_evidence` (surfacing Sekine et al. 2023 `PMID:36642191` on standalone `Oxypurinol` vs. `Allopurinol` and contrasting it with `ExpertCorrespondence`).
  - `lib.rs`: `DrugMechPath` (5-node, 4-edge DrugMechDB mechanism graph), `VerifiedCandidate`, `WithheldCandidate`, `Layer3Report`, `verify_case`, and `run_live_case`.
- `crates/cli/src/main.rs`: added `dr layer3 run <case.yaml>` and `dr layer3 direction <compound> --disease <disease> --target <target>` supporting `--format table|csv|json`.

**Verified live against OpenFDA (`/drug/label.json`), PubTator 3, SigCom LINCS, Open Targets v4, GTEx v8, Ensembl Compara, and HGNC:**
- `dr layer3 run cases/adss1.yaml`: emits **`#1 Metformin -> ADSS2 [NCBIGene:159]`** (`1.80x`, `log2FC=+0.85`, `Risk: Low`, `Inferred: false`, `Via: EngineL (Primary wet-lab literature)`) with full 4-slot citations and 5-node DrugMechDB path; withholds `2 4 thiazolidinedione` (`IsoformResolution::Unresolved`), `imeglimin` & `adenylosuccinate` (measured in pancreatic islets, not skeletal muscle -> `MissingSlots([TissueContext])`), `sirolimus` & `fmk` (cancer-line L1000 -> `MissingSlots([TissueContext])`), `D-ribose` & `OXYPURINOL` (`MissingSlots([CompoundToTarget, TissueContext])` + Sekine 2023 `PMID:36642191` counter-evidence on `OXYPURINOL`), and `Penicillamine` (TxGNN #3, `direction_check_passed=false` on live OpenFDA warning matching `"myasthenia"` + `46` PubTator `CAUSE` publications).
- `dr layer3 run cases/cdkl5_n1.yaml`: emits **`#1 Allopurinol -> CDKL2 [NCBIGene:8999]`** (`2.53x`, `log2FC=+1.34`, `Risk: Moderate`, `Inferred: false`, `Via: EngineS (direct_cell_screen)`) with full 4-slot citations and 5-node DrugMechDB path; withholds cancer-line L1000 hits (`pinitol`, `regorafenib`, `BRD-K79410674`, `aminolevulinic-acid` -> `MissingSlots([TissueContext])`), `OXYPURINOL` (`MissingSlots([CompoundToTarget, TissueContext])` + Sekine 2023 `PMID:36642191` counter-evidence), and `Clozapine` (TxGNN #1, `direction_check_passed=false` on live OpenFDA Boxed Warning matching `"seizure"` + `94` PubTator `CAUSE` publications).
- **Test coverage:** 113 unit tests across the workspace; `cargo llvm-cov --workspace` reports **96.13% line coverage**, clippy clean (`0` warnings) under `-D warnings`.

---

## 2026-10-18 (session 4) — Layer 2 (Compound Selection) completed and verified on both anchor cases (`96.22%` line coverage)

**Built.**
- `crates/sources/src/lincs.rs`: `L1000Index` parser over `tahoe_check/GSE92742_Broad_LINCS_gene_info.txt.gz` (12,328 genes; 978 `Landmark`, 9,196 `Bing`, 2,154 `WeaklyImputed`) plus SigCom LINCS REST client (`entity_by_symbol`, `enrich_rank`, `signature_by_id`).
- `crates/sources/src/opentargets.rs`: Layer 2 GraphQL query (`pathway_and_drugs_query_body`, `parse_pathway_and_drugs`) for `pathways`, `interactions`, and `drugAndClinicalCandidates`.
- `crates/layer2` (`dr-layer2`):
  - `literature.rs` (Engine L): Two-step PubTator 3 chemical→gene directional retrieval with `GeneRef::query_symbols()` expansion (`D-008`, `D-014`), inline `@GENE_<id>` isoform checking, and curated primary-paper measurements (Cheng 2022 `PMID:36058289` for `Metformin -> ADSS2` `1.80x`; Inoue 2025 `PMID:40638403` for `imeglimin` / `adenylosuccinate -> ADSS2` `1.68x`).
  - `signature.rs` (Engine S): Mandatory L1000 3-tier gate (`CDKL5` blocked at `WeaklyImputed`; `CDKL2`, `CDKL1`, and `ADSS2` pass at `Bing`), built-in Rarebase NGN2 human glutamatergic neuron screen (`Allopurinol -> CDKL2` `2.53x`, `q=0.059`, `tissue_matched=true`), live SigCom LINCS perturbation lookup (prioritizing `l1000_matched_symbol` and continuing across `target.query_symbols()` when a post-rename entity UUID returns 0 signatures, `D-016`), and `ProposedScreen` fallback when only cancer-line L1000 data exist.
  - `pathway.rs` (Engine P): Open Targets v4 Reactome pathway + protein interactor drug lookup plus curated biochemical cycle partners (`AMPD1 -> D-ribose`, `XDH -> Allopurinol`/`Febuxostat`/`Oxypurinol`).
  - `kg_prior.rs` (Engine K): Demoted `TxGNN` CSV loader with cross-disease promiscuity filter (flags `Nafarelin`, `Histrelin`, `Nilotinib`, `Tretinoin`) and identical-score embedding-collapse detector (flags 2,491 collapsed rows on `ADSS1` and 2,496 on `CDKL5`, including the 9-drug `2.888651` block), structurally barred from filling Slot 2 (`can_fill_compound_to_target_slot() == false`).
- `crates/cli/src/main.rs`: added `dr layer2 run <case.yaml>` and `dr layer2 target <SYMBOL>` supporting `--format table|csv|json`.

**Verified live against PubTator 3, SigCom LINCS, Open Targets v4, and disk `txgnn/` + `GSE92742` artifacts:**
- `dr layer2 run cases/adss1.yaml`: surfaces 6 Slot-2-ready effects on `ADSS2` (`Metformin` `1.80x` `PMID:36058289`, `adenylosuccinate` & `imeglimin` `1.68x` `PMID:40638403`, plus SigCom LINCS `sirolimus` & `fmk` via pre-rename symbol `ADSS`), emits a `ProposedScreen` in `Human iPSC-derived skeletal myotubes / primary myoblasts`, surfaces `D-ribose` (`AMPD1`) and `IMPDH1`/`IMPDH2` modulators in Engine P, and audits `TxGNN` in Engine K (`Metformin` #7,408, `Allopurinol` #5,307, `Oxypurinol` #359).
- `dr layer2 run cases/cdkl5_n1.yaml`: surfaces `Allopurinol` (`+1.34 log2FC`, `2.53x`, `tissue_matched=true`, Rarebase NGN2 human cortical neurons) plus SigCom LINCS L1000 hits (`pinitol`, `regorafenib`, `BRD-K79410674`) on `CDKL2`, surfaces `ALLOPURINOL` / `FEBUXOSTAT` / `OXYPURINOL` on `XDH` in Engine P, and audits `TxGNN` in Engine K (`Allopurinol` #7,077, `Metformin` #5,789, `Oxypurinol` #3,617).
- **Test coverage:** 95 unit tests across the workspace; `cargo llvm-cov --workspace` reports **96.22% line coverage**, clippy clean under `-D warnings`.

---

## 2026-10-18 (session 3) — Layer 1 (Target Selection) completed and verified on both anchor cases (`96.91%` line coverage)

**Built.**
- `crates/sources/src/hgnc.rs`: HGNC REST client (`/fetch/symbol/`, `/fetch/prev_symbol/`, `/fetch/ensembl_gene_id/`) resolving `GeneRef` with `prev_symbol` history (`D-008`), `is_x_linked()` location check (`Xp22.13`), `enzyme_id`, and `gene_group_id`.
- `crates/sources/src/ensembl.rs`: Ensembl Compara human paralog client (`/homology/id/human/<id>?type=paralogues&target_species=homo_sapiens&sequence=none&aligned=0`) returning human paralog pairs and protein alignment `% identity` / `% positivity`.
- `crates/sources/src/gtex.rs`: GTEx Portal v2 client (`/reference/gene` → `/expression/medianGeneExpression?datasetId=gtex_v8`) resolving versioned GENCODE v26 IDs and computing tissue median TPM and pan-tissue `log_tpm_cosine_similarity`.
- `crates/sources/src/opentargets.rs`: Open Targets v4 GraphQL client (`safetyLiabilities`, `hallmarks.cancerHallmarks`, `mousePhenotypes`) and `mouse_phenotype_class_jaccard`, using `Fetcher::post_json`.
- `crates/layer1` (`dr-layer1`):
  - `case.rs`: Layer 1a `CaseInput` YAML loader and `VariantAssessment` gate (`DeletionNoTranscript`, `NonsenseOrFrameshiftWithNmd` + Falcucci 2025 transcriptional adaptation flag, `CanonicalSpliceLoss`, `HypomorphicMissense`, `DominantNegative`, `GainOfFunction`, and X-linked female cellular mosaicism `OQ-2`).
  - `paralog.rs`: Layer 1b 7-dimension paralog scorer (`sequence_similarity`, `structural_similarity`, `substrate_overlap`, `expression_overlap`, `knockout_phenotype_overlap`, `published_compensation`, `functional_redundancy`), distinguishing unexecuted assays (`Unscored`) from queried negative findings (`Scored`, `D-015`).
  - `ceiling.rs`: Layer 1c upregulation ceiling evaluator combining Open Targets `safety_liabilities` / `cancer_hallmarks` and PubTator directional oncogenic `Stimulate` / `Cause` relations.
  - `lib.rs`: `evaluate_case` and `run_live` end-to-end pipeline emitting `Layer1Report` with Slot 1 `Evidence` (`Primary` PMID when co-citation literature exists, `Database` Ensembl Compara otherwise) or `Abstention`.
- `cases/cdkl5_n1.yaml` and `cases/adss1.yaml`: normalized anchor case YAML inputs.
- `crates/cli/src/main.rs`: added `dr layer1 run <case.yaml>` and `dr layer1 gene <symbol> ...` supporting `--format table|csv|json`.

**Verified live against HGNC, Ensembl Compara, GTEx v8, Open Targets v4, and PubTator 3** (all responses cached under `./.dr-cache/*/2026-10-18/`):
- `dr layer1 run cases/adss1.yaml` resolves `ADSS1 [NCBIGene:122622]` (`aliases: ["ADSSL1"]`), flags `NonsenseOrFrameshiftWithNmd` (`endogenous_adaptation_active: true`), and ranks **`#1 ADSS2 [NCBIGene:159]`** (`CompensatingParalog`, `Up`, composite `0.840`, `4/7` scored, `Low` ceiling, `Primary PMID:41117143`).
- `dr layer1 run cases/cdkl5_n1.yaml` resolves `CDKL5 [NCBIGene:6792]` (`aliases: ["STK9"]`), flags `DeletionNoTranscript` (`x_linked: true, mosaic: true, endogenous_adaptation_active: false`), and ranks **`#1 CDKL2 [NCBIGene:8999]`** (`CompensatingParalog`, `Up`, composite `0.615`, `5/7` scored, `Moderate` ceiling on EMT/metastasis, `Primary PMID:38326557` Silvestre 2024) and **`#2 CDKL1 [NCBIGene:8814]`** (`0.552`, `Primary PMID:40088891` Bereshneh 2025) ahead of all 24 other human `CDK`/`CDKL` paralogs.
- **Test coverage:** 77 unit tests across the workspace; `cargo llvm-cov --workspace` reports **96.91% line coverage, 96.30% function coverage, 95.21% region coverage**, clippy clean under `-D warnings`.

---

## 2026-10-18 (session 2) — Engine L week-one falsification test passed; Step-2 `/search/` citation resolver built

**Verified live against NCBI PubTator 3** (`crates/sources/src/http.rs` exercised and caching to `./.dr-cache/pubtator/2026-10-18/`):
- **Cheng et al. 2022 recovered cold, with a catch that proves `D-008`.** Querying `@GENE_ADSS2` alone returns no metformin edge (`--type stimulate` returns 0 rows; `positive_correlate` returns `@CHEMICAL_imeglimin`, `@CHEMICAL_adenylosuccinate`, `@CHEMICAL_alanosine`). Expanding via `GeneRef::query_symbols()` to include `@GENE_ADSS` surfaces `positive_correlate, @CHEMICAL_Metformin, @GENE_ADSS, 1, Up`, and Step 2 (`dr pubtator search --e1 @CHEMICAL_Metformin --e2 @GENE_ADSS --type positive_correlate`) resolves it to **`PMID:36058289`** (Cheng et al. 2022, *Eur J Pharmacol*), with inline gene tags `AMPK [NCBIGene:78975], AMPD1 [NCBIGene:25028], ADSS [NCBIGene:289276]`.
- **New candidate surfaced on `@GENE_ADSS2`:** `@CHEMICAL_imeglimin` (oral antidiabetic approved in Japan, structurally related to metformin) resolves via Step 2 to **`PMID:40638403`** (Inoue et al. 2025 Jul 10, *Diabetes*: *"both the mRNA and protein levels of ADSS were elevated following imeglimin treatment in islets"*), tagged inline by PubTator as human `NCBIGene:159` (`ADSS2`).
- **Silvestre/Khanal 2024 recovered cold.** `@GENE_CDKL2` relations include `interact, @GENE_CDKL5, @GENE_CDKL2, 2`. Step 2 (`dr pubtator search --e1 @GENE_CDKL5 --e2 @GENE_CDKL2`) resolves the 2 publications to **`PMID:38326557`** (Silvestre et al. 2024, *Mol Psychiatry*, Cdkl5/Cdkl2 double-KO mouse brain EB2 phosphorylation) and **`PMID:40088891`** (Bereshneh et al. 2025, *Am J Hum Genet*, CDKL1/CDKL2/CDKL5 rescue in *Drosophila*).

**Built.**
- `crates/sources/src/pubtator.rs`: `SearchResponse`, `SearchHit` (deserializing `pmid` directly into `dr_core::Pmid`, producing `Provenance::Primary`, stripping PubTator inline markup via `clean_snippet()`, and extracting inline `@GENE_<id>` annotations into `Accession::NcbiGene` via `mentioned_ncbi_genes()`), `Relation::other_endpoint()`, and `urls::{search, search_relation, search_pair}`.
- `crates/cli/src/main.rs`: added `dr pubtator search`, fixed the `dr pubtator relations` table formatter to print both `SOURCE` and `TARGET`, and wired `D-008` symbol-history expansion into `dr pubtator relations`.
- Backfilled `D-012` and `D-013` and recorded `D-014` in `docs/decisions.md`. Workspace is now 51 tests, clippy clean under `-D warnings`.

---

## 2026-10-18 — `dr-sources`, `dr-cli`, and the PubTator limit

**Built.** `crates/sources` (provenance-carrying cache, PubTator 3 client, transport) and `crates/cli` (the `dr` binary). Workspace now 46 tests, clippy clean under `-D warnings`, formatted.

**Verified against the live API** (via web fetch; the dev sandbox has no egress to NCBI):
- `/entity/autocomplete/` returns objects keyed `_id, biotype, db_id, db, name, description, match`. CDKL2 → `db: "ncbi_gene"`, `db_id: "8999"` — which independently matches the NCBI gene ID read out of the LINCS `gene_info` file on 2026-10-17. Two sources, same number.
- `/relations` returns objects keyed `type, source, target, publications`, where **`publications` is a count, not a list of PMIDs**: `{"type":"associate","source":"@GENE_CDKL2","target":"@GENE_CD4","publications":24}`.

**What that changed.** Engine L is two calls, not one. Relations surface typed directional claims and their support count; only a follow-up search can supply a citation, and only a citation can fill slot 2. Encoded: `Relation` has no method producing a `Primary` provenance, and `can_fill_compound_to_target_slot()` returns `false` unconditionally. Recorded as D-013.

**Not verified.** `crates/sources/src/http.rs` — no egress from the dev sandbox, so the fetch path has never executed against a real host. Kept deliberately thin for that reason; its cache-hit path is tested against an unreachable URL so a cache bypass fails loudly rather than quietly hitting the network. **First real run is the real test.**

**Also:** D-012 (filesystem cache, not SQLite) recorded. `CLAUDE.md` current-state section refreshed — it had gone stale again.

---

## 2026-10-17 — Documentation into the repo; L1000 tiers resolved; `dr-core` built

**Written into the repo** (previously the architecture lived only in the Claude project): `ARCHITECTURE.md`, `CLAUDE.md`, `README.md`, `docs/decisions.md`, `docs/data-sources.md`, `docs/phase1-status.md`.

**Resolved: L1000 measurement tiers.** The GEO `gene_info` file was already sitting in `tahoe_check/` from the 2026-10-09 download, so this was a grep rather than a pending task. Parse verified at 978/12,328 landmarks.

| gene | `pr_is_lm` | `pr_is_bing` | consequence |
|---|---|---|---|
| CDKL2 | 0 | 1 | usable at inference tier |
| ADSS2 (filed as `ADSS`, gene 159) | 0 | 1 | usable at inference tier |
| XDH | 0 | 1 | usable at inference tier |
| CDKL5 | 0 | 0 | **not screenable via L1000** — constrains Engine B |

`ADSSL1`/`ADSS1` is absent from the L1000 gene space entirely. D-008's alias trap, live, in the first file checked.

**Correction issued.** An earlier claim in this project's notes attributed the ADSS1 cytotoxic-noise result to reading imputed values on a non-landmark gene. That was wrong — ADSS2 is BING. The actual cause was the open Enrichr route returning signature *membership* rather than fold-change and q-values, plus no muscle cell line in the panel. Fixed across all four documents and flagged as a correction inside D-009 rather than silently rewritten.

**Built.** `crates/core` — provenance, gene, evidence and candidate types. 29 tests asserting invariants 1–3 structurally. Three places where the implementation is stricter than the architecture specified are recorded in D-011.

---

## 2026-10-09 — Review, architecture v0.2, Tahoe feasibility

**Reviewed.** All project context documents, plus the TxGNN run in `txgnn/` — scripts, raw summaries, and both ANALYSIS docs.

**Assessment of the TxGNN result.** The code is sound: it scores all 7,957 drugs per disease node rather than using TxGNN's train/test-filtered eval path, and dumps the KG neighborhood so the model's visible context is auditable. The result is a measurement, not a failure — allopurinol #7,077 and metformin #7,408, bottom decile, on two structurally different nodes (CDKL5's fragmented and gene-less, ADSS1's clean with a real gene edge). That rules out "bad node" and makes the miss structural.

Two artifacts in the raw output worth filtering and not previously noted: the identical-score block at 2.888651 (nine 11β-HSD1 compounds collapsed to one embedding) and the promiscuous set — nafarelin, histrelin, nilotinib, tretinoin top-100 for both a distal myopathy and an infantile encephalopathy.

**The pattern that drove the restructure.** Both validated leads came from a measured screen in the right cell type (Rarebase NGN2 neurons, 2.53-fold, q=0.059) or one specific paper (Cheng 2022, antibody-verified to ADSS2). Stage 4's five-tier database mining produced cytotoxic noise both times. v0.1's build order contradicted its own evidence.

**Produced.** Architecture v0.2: target selection separated from compound selection, the four-slot evidence contract, verification rules derived from errors already in the source material, a benchmark harness with negatives.

**Tahoe-100M feasibility.** Allopurinol confirmed present in the `drug_metadata` panel (379 rows — note the dataset card advertises ~1,100 perturbations, so that figure likely counts drug×concentration). `pseudobulk_differential_expression` confirmed to have the needed columns, 4.09B rows, 50 cancer lines. **The query itself was never run** — HuggingFace is unreachable from the dev sandbox shell. Probe scripts written to `tahoe_check/`.

**Landscape research.** Every Cure MATRIX now publishes 39.5M drug×disease scores and 2,780 curated indication pairs under CC-BY. No knowledge graph carries paralog edges. The paralog-upregulation strategy is no longer unoccupied — Falcucci et al. *Nature* 2025 on transcriptional adaptation in human DMD cells, and ERC grant 101248503 building ASO-based paralog upregulation through Feb 2027.

---

## Standing open items

| Item | Status |
|---|---|
| Can you tell a slow run from a hung one? | **yes since 2026-11-06** (`D-052`). Before that a live arm printed one line and then nothing for 1-2 hours, and I diagnosed a healthy run as "stalled" off a mistyped `find`. `bench run --live` prints a line per entry with elapsed time and that entry's cache-hit/live-fetch counts, plus a run total; all on **stderr**, with the offline arm's stdout verified byte-identical. Also answers `D-032`'s other missing figure: how much of a run was live rather than replayed. **Not yet seen on a live run** — the A/B holding the cache was launched with the old binaries |
| Is `tracing` wired? | **no, and two documents said it was the provenance trace** (`D-051`, 2026-11-06). No crate has ever depended on it. The claim is withdrawn and wrong on the concept besides: provenance is `Provenance` on each claim plus the dated cache, and a span is neither attached to a claim nor persisted. A guard test now executes both documents, and it was checked by making it fail. The real gap — seeing a run while it runs — is open as `OQ-21` |
| Can a reader tell why extraction produced no reading? | **yes since 2026-11-06** (`D-050`). It could not when `D-048` shipped: `PairReadings` carried the funnel and `read_retrieved_papers` discarded everything but the readings — twelfth instance of the discarded-outcome class. `ExtractionFunnel` now rides on `TargetCompoundReport`, `why_no_reading()` names the stage that emptied (**only 2 of its 6 causes are claims about the papers**) and `zero_is_about_the_literature()` refuses to license an absence that was not earned |
| Does the extraction route have anything to read on the anchors? | **on ADSS1, yes — 2 magnitude-bearing sentences** (`D-050`, 2026-11-06), from 5 papers across 5 candidate compounds. `D-046`'s zero was for three *named* pairs; these belong to a pair it never tested. **Both unread for want of a credential, so nothing is known about what they say**, and whether `D-049`'s wider vocabulary surfaced them is untested |
| Does extraction select sentences the way the probe does? | **yes since 2026-11-06** (`D-049`). It did not when `D-048` shipped: Engine L used the accession plus `query_symbols()`, the exact pair `D-046` measured as selecting nothing on the one paper with a known answer. One `gene_vocabulary` builder now reads the same HGNC record the probe reads — CDKL5 goes 1 name to 5, UTRN 1 to 5 including `utrophin`. `GeneVocabularyBasis` reports which basis was used, with `NoPapersRead` kept distinct from a thin vocabulary |
| Does extraction reach Slot 2? | **yes since 2026-11-06** (`D-048`), and it is **off by default**. Engine L previously produced a `MeasuredEffect` only from the two compiled-in anchor papers; `VerifiedReading` was consumed by nothing but its own bench scorer. `--extract` turns the join on. A reading that opposes the route is refused rather than re-signed, and several readings of one pair resolve deterministically by measurand. **The route's precision under the new schema is unmeasured** — the two new required fields miss the whole request-body cache, so a figure costs ~$0.61 |
| Does a Slot 2 fill name its experiment? | **yes since 2026-11-06** (`D-048`). `ExperimentalCondition` is a required argument of `MeasuredEffect::new`. Measured over the gold set: **3 of 4 alternate readings carry the same measurand as their row and differ only by condition**, so neither `Measurand` nor `context` separated them. `Unstated` is reported and **not** gated, because both anchors' curated measurements were hand-read without their conditions |
| Do the anchors record which experiment produced their numbers? | **no** (`D-048`, 2026-11-06). Both `CURATED_LITERATURE_MEASUREMENTS` entries carry no dose or duration and neither paper is in the repository. The metformin row carries the ADSS1 emission; the CDKL5 emission rests on the screen row, which states its own condition (`D-057`). Re-reading those two papers is cheap and **not done** |
| Is a cached measurement still reachable tomorrow? | **no, and one documented claim was false** (`D-048`, 2026-11-06). The cache key carries the date and `Cache::get` is one exact path lookup, so the 40-row `D-045` run reported **40 of 40 "not attempted"** on 2026-11-06 with every reading on disk. Fixed narrowly for the extraction source with `extract score --as-of <date>`: read may be dated because a reading is immutable, **write is always today**. The general case is unfixed on purpose — every source keys by `today` and changing that touches invariant 4 |
| Can the abstention breakdown see a Slot 4 failure? | **yes, since 2026-10-30** (`D-037`, fixing `D-035`). A slot is `Unfilled`, `Filled` or `FilledButFailed { failure }`, with a typed `SlotFailure`; the tally counts `unfilled` and `failed` per slot. Chose the slot over a separate rejection list, because a reader of the slot tally would still have seen `slot4 0` |
| Is a per-slot count a statement about evidence? | **only over the eligible population** (`D-037`). 43 of 59 BM-M011 candidates are not approved drugs, so a tally over everything considered is mostly a tally over things that would not be emitted whatever the evidence said. `AllWithheld` now reports the tally twice — `considered` and `eligible` — plus a derived `not_approved()`. **Quote the eligible one when asking what to build next** |
| Why fix the tally before `OQ-13` / `OQ-14`? | **because it is the instrument that chooses between them** (`D-037`). Both are weeks of work; the per-slot tally is the only thing that says which is binding, and it was wrong in three ways at once. Choosing on the undifferentiated figure would be the `D-019` population error a fourth time |
| Did the withheld record itself lie? | **yes, one field** (`D-037`). `WithheldCandidate.direction_check_passed` was `unwrap_or(true)` on an absent verdict, so it reported a **passed** direction check for exactly the case `D-034` existed to catch. Deleted; `slots.safety_direction` answers without a default |
| An empty 200 from SigCom (OQ-17) | **resolved 2026-10-30** (`D-037`). Retried, and `FetchError::EmptyBody` if it never clears; a non-empty unparseable body is still not retried. Stickier than recorded: `Cache::put` writes an empty body and `Cache::get` serves a zero-length file back as a **hit**, so one would have been frozen into that cache date. 0 of 24,092 cached responses are zero-length, so nothing is poisoned today |
| Tahoe tissue-relevance test (OQ-1) | **run and resolved 2026-10-22** (`D-024`) — all four genes expressed in A549; Tahoe is usable as a prior. The limit on paralog screens is the fitness readout, not expression |
| Fitness-screen nulls vs neuronal targets | **rule added 2026-10-22** (`D-024`) — a null may raise dimension 7, never lower it, for brain/muscle/unknown tissue. CDKL5/CDKL2 = +0.92 in A549 is discarded, not scored |
| Engine L week-one falsification test | **passed 2026-10-18** (`D-014`): recovers Cheng 2022 (`PMID:36058289`), Inoue 2025 (`PMID:40638403`), Silvestre 2024 (`PMID:38326557`), Bereshneh 2025 (`PMID:40088891`) |
| `http.rs` transport | **verified 2026-10-18** against live NCBI PubTator 3 endpoints (`/entity/autocomplete/`, `/relations`, `/search/`) |
| Transcriptional adaptation as stratifier (OQ-2) | open; note the X-linked mosaicism wrinkle for het females |
| LGS cohort batch mode (OQ-3) | deferred; cache keyed by gene, not case id, so batch stays cheap |
| Metformin presence in Tahoe's panel | unconfirmed — not on the first page of 379, pagination not completed |
| §7 benchmark harness | **built and verified live 2026-10-22** (`D-018`) |
| Scaling the labeled set (OQ-4) | **resolved 2026-10-22** (`D-019`) — ClinVar supplies a real cited variant per gene, so neither hand-curation nor dropping Layer 1a was needed. `bench/labeled_set_matrix.yaml`: 32 entries, 16 runnable, 26 positives, 66 negatives |
| Specificity measurable at all | **in principle yes, in practice not yet.** First 66 negatives in the repo (zero existed across all three anchor MONDO terms), 19 scored live with 0 false positives — but abstention was 100%, and a system that emits nothing scores a perfect false-positive rate trivially. Informative only once emission is non-zero |
| Generated set, live (2026-10-22) | **16 of 16 runnable entries ran, 0 failed, 0 emissions.** Recall 0% — every scored positive is an ERT / gene-therapy / symptomatic indication unreachable by the paralog route, which `D-007` assigns to the formulary baseline. Measures that the harness works at breadth, not that the science does |
| Safety slot cleared untested compounds (`D-020`) | **fixed 2026-10-22.** An underivable hazard list made Slot 4 report a pass having searched for nothing — sevoflurane came back "Low risk" for malignant hyperthermia. Now fails closed. No benchmark result changed; the anchors are unchanged |
| Paralog scoring dimension 7 | **built 2026-10-22** (`D-022`) — real CRISPR double-knockout data loads via `dr --redundancy`. 403 pairs, `PMID:33059726` |
| A screen covering the anchors (OQ-8) | **resolved 2026-10-22** (`D-023`) — AbbVie 36K screen obtained via browser; 35,108 pairs, both anchors present |
| Paralog assay in a neuronal model (OQ-9) | **open, and it is an experiment, not a download.** Every published paralog screen is a proliferation assay in cancer lines; CDKL5 is expressed in none of them |
| Paralog scoring dimension 2 (structure) | **computed 2026-10-23** (`D-025`, `D-026`) — Foldseek installed and run. ADSS1→ADSS2 TM **0.990**; CDKL5→CDKL2 TM **0.632**, the lowest of its family |
| Does computed evidence support CDKL2? | **Dimension 2 cannot say** (`D-027`, withdrawing `D-026`). Domain-restricted, all nine paralogs score 0.889–0.980 — the measure confirms "same fold" and cannot discriminate within a kinase family. `D-026`'s "CDKL2 is least similar" was an artifact of alignment-length normalisation |
| Structural comparison basis | **domain-restricted since 2026-10-23** (`D-027`). Whole-protein `alntmscore` between multi-domain paralogs reports kinase-fraction, not fold similarity. Every summary now names its basis |
| Dimensions 2 and 7 reaching the pipeline | **fixed 2026-10-23** (`D-028`) — they never did. Layer 2 called a Layer 1 entry point that defaulted both away, so every `layer2`/`layer3`/`bench --live` run scored CDKL5 at 5/7 composite 0.615 while `layer1 run` with the same flags gave 6/7, 0.653. Now one required `Layer1Inputs` argument, guarded by a source-level test. Anchor benchmark metrics unchanged; the Slot 1 evidence statement inside emitted candidates was what had been understated |
| Burst tolerance against REST hosts (OQ-11) | **open** (`D-028`) — `dr_sources::http` has no retry, backoff or concurrency cap. Three live runs of the identical 16-entry generated set on 2026-10-23 ran **0, 14 and 15** entries, every failure at the first HGNC call, against 16 of 16 on 2026-10-22; a single `curl` to a failing URL returns 200 in 1.3 s. **The generated-set result is not reproducible run to run**, which blocks cohort work (`OQ-3`) and any specificity claim resting on a particular negative count |
| Paralog scoring dimension 7, anchors | **ADSS1/ADSS2 scored** (0.35, measured double knockout). **CDKL5/CDKL2 `NotInformative`** — screened, but neither gene expressed in the screened line |
| Phase 2 success criterion | **not decidable on this instrument** (`D-047`, 2026-11-05, superseding in part the `D-030` reading below) — the computed-evidence arm's intervals overlap by **0.346** and its leader is contested by 22 of 25, so the ablation orders almost nothing. Originally recorded 2026-10-23 as **measured and NOT met** (`D-030`) — on computed evidence alone CDKL1 (0.584) outranks CDKL2 (0.542); CDKL2's #1 rank rests on two cited dimensions, the load-bearing one being `substrate_overlap` rather than the co-citation dimension. ADSS1 has exactly one paralog so the criterion is vacuous there. First direct test of a criterion that had stood since v0.2 |
| Unmeasured vs measured-low dimensions (OQ-12) | **resolved 2026-11-05** (`D-047`) — the premise was false: a mean over the scored dimensions is not comparable between candidates, so there was nothing to beat. `CompositeScore` is an **interval** over all seven, both bounds over the whole weight vector; measuring a dimension can only narrow it, and an order is a finding only when the higher floor clears the lower ceiling. Measured: forgetting CDKL2's 0.125 knockout score raised its point estimate 0.5423 → 0.6258 while its floor **fell** 0.3254 → 0.3129 |
| Is CDKL2 the top CDKL5 paralog? | **decided against 24 of 25, contested by CDKL1 alone** (`D-047`, 2026-11-05) — CDKL2 [0.588, 0.688] vs CDKL1 [0.484, 0.684] over 26 paralogs. They differ in coverage on one dimension; measuring CDKL1's knockout phenotype cannot settle it (needs ≤ 0.034, under CDKL2's own 0.125), so it takes `OQ-9`'s assay on both |
| Burst tolerance / retries (OQ-11) | **resolved and verified 2026-10-23** (`D-029`) — 4 attempts, 0.5/1/2 s backoff, `Retry-After` capped, 404 never retried, failures never cached. Four live runs of the same 16-entry set ran **0, 14, 15 (no retry) then 16 of 16, 0 failed (with retry)**. Concurrency cap rejected (requests are sequential); stale-cache fallback rejected (breaks invariant 4's meaning) |
| Why the generated set abstains | **measured 2026-10-23** (`D-031`) — 5 `NoTarget`, 0 `NoCompound`, 11 `AllWithheld`; of 1,242 candidates, **Slot 3 blocked 100%** and Slot 2 96.1%, Slots 1 and 4 zero. The previous explanation (positives are unreachable indications) describes the labels, not the run |
| Effect-size extraction (OQ-13) | **open** (`D-031`) — reopens what `D-021` closed as moot. 1,194 of 1,242 candidates failed Slot 2 for want of a quantitative effect size; Engine L retrieves the relation and PMID but cannot extract the number |
| Tissue identity across the pipeline | **typed since 2026-10-24** (`D-032`, invariant 6) — was six ad-hoc string comparisons with four different rules. GTEx and UBERON share no spelling, so the Slot 3 comparison matched **0 of 156** cached LINCS signatures for **any** of the 18 cases: structurally incapable of returning true. Also found `Kidney_Cortex` classified as brain, heart folded into skeletal muscle, and two fail-opens crediting tissue context to a case with no known target tissue |
| Did the tissue fix change any Slot 3 outcome? | **yes, measured 2026-10-24** (`D-032`) by controlled A/B — pre-fix and post-fix binaries against the *same warm cache*. Abstention **100% → 81.2%**, emissions **0 → 3**. Three entries stopped abstaining (CYP27A1, SLC12A6, PLA2G6), 700 previously Slot-3-blocked candidates between them, all three emitting on `central nervous system` signatures. Every other entry identical across arms |
| Does the tissue bug cost an emission today? | **yes — I predicted no and was wrong.** I claimed Engine S drops `BRD-…` signatures before the tissue gate. It does not; the tissue comparison was the only thing holding them back. The earlier "could not be shown" was a wrong inference, not a cautious one |
| Is the 16-entry run reproducible day to day? | **not without a control.** The post-fix run wrote 1,285 fresh PubTator cache files; BM-M020 went 71 → **764** candidates and BM-M001 99 → 100 **in both arms**, so those are retrieval drift. Any claim comparing runs across dates needs the same-cache control arm, which `D-032` now carries |
| Are the 3 new emissions usable candidates? | **no, and this is the run's real finding.** `BRD-A32241587`, `PD-0325901`, `BRD-K36651625` — two are Broad screening-library IDs naming no drug, against a project premise of already-approved drugs. Opening Slot 3 exposed `D-033` and `D-034` |
| L1000 effect sizes in Slot 2 | **fixed 2026-10-29** (`D-033`). Was a rank artifact: `enrich_rank` is posted a **single gene**, its `zscore` saturates — 348 cached hits, 74 distinct values near ±1.73, one recurring **42 times to 16 decimal places** — and it was exponentiated into a fold change, so **every** L1000 candidate reported ≈3.3x. Now `EnrichmentZ`, and a signature hit carries `EffectEvidence::DirectionOnly`, which cannot fill Slot 2. The original line no longer compiles |
| How many Slot 2 fills were the artifact? | **all of them — 42, not a subset.** After the fix `slot2_missing == considered` in every one of 10 entries; before, 3 or 6 per entry, exactly `--sigcom-limit 3` × targets. So each L1000 signature produced precisely one fake fill, and "Slot 2 has never held a real L1000 effect size" is measured at benchmark level rather than inferred from the cache. BM-M011 spot check: 0 of 59 withheld candidates carry a non-empty `fold_change` |
| Did `D-033` move the headline metrics? | **no, and that is expected** — `D-034` had already taken emissions to 0 and abstention to 100%. The two fixes are independently sufficient to stop all three of `D-032`'s emissions. What `D-033` changes is *attribution*: Engine S candidates were never counted against Slot 2 before, so `D-031`'s 1,194-of-1,242 understated the Slot 2 gap |
| ~~Can the abstention breakdown see a Slot 4 failure?~~ (superseded) | **was no** (`D-035`, found 2026-10-29 while measuring `D-033`; **fixed 2026-10-30** in `D-037`). `missing()` asks whether a verdict exists, `build()` asks whether it passed. Emission *is* blocked; the tally is not. BM-M011: **36 of 59** withheld candidates have `direction_check_passed=false` and **none** lists `SafetyDirection` missing. **This invalidates "Slots 1 and 4 blocked none"** in `CLAUDE.md` and `D-031` — that sentence was read off this counter |
| Real per-gene L1000 fold changes (OQ-16) | **open**, opened 2026-10-29 by `D-033`'s fix — and a code comment referenced it before it existed. Level-5 signatures hold per-gene z-scores but at no endpoint this client speaks to. Engine S can now fill Slot 2 only from a direct screen |
| Approval status of emitted candidates | **fixed 2026-10-29** (`D-036`, closing `D-034` item 2). `Candidate.compound` is a `CompoundRef` carrying a validated accession and a five-state `RegulatoryStatus`; `CandidateBuilder::build` rejects anything but `Approved`. Not a fifth slot — an unapproved compound is not missing evidence |
| Does an FDA label mean a drug is approved? | **no, and this was the finding.** Of 1,705 cached SPL responses: 1,164 approved, 147 OTC monograph, **394 with no application number** — overwhelmingly homeopathic (`LACHESIS MUTA VENOM`, `ARSENICUM`). They carry real labels, so **Slot 4 clears them exactly as it clears allopurinol**. Nothing else was looking |
| Was the identity data really "already in hand"? | **in the payload, not in the struct.** `OpenFdaBlock` parsed `rxcui` and never `unii` or `application_number`. Now resolved off the label Slot 4 already fetches, so no new network call and the two checks cannot disagree |
| Combination labels and `unii[0]` | **a false accession, caught.** Querying `Cholecalciferol` matches a 10-ingredient prenatal multivitamin whose `unii[0]` is `PQ6CK8PD0R` = **ascorbic acid**; cholecalciferol's UNII is at index 1. Would have attached vitamin C's identity and the multivitamin's approval to a vitamin D candidate. `AmbiguousCombination` blocks it. 561 of 1,705 labels (32.9%) are combinations |
| How far does the approval gate reach? | **BM-M011: 43 of 59 candidates (73%) are not approved drugs** — 34 unresolved, 6 ambiguous combination, 3 monograph, 16 approved. Only 19 of 59 carry a resolved accession |
| Did the approval gate move a metric? | **no, on either set, as expected** — Slot 2 and Slot 3 already block every generated-set candidate, so the reach above is latent. Anchors **byte-identical**, allopurinol recovered at rank 1, recall @1 50% / MRR 0.500 unchanged |
| Did my own first cut of `D-036` break the report? | **twice, and the tests did not catch either.** `Display` appends the accession, so bench counted **allopurinol as both a recovered positive and an unlabeled emission**; and using the label's `primary_name()` renamed `Metformin` to `METFORMIN HYDROCHLORIDE` throughout, re-keying it against the labeled set. Both found by diffing the anchor run, which is why that diff is run before any metric is quoted |
| "Approved" means US-approved (OQ-18) | **open**, opened 2026-10-29 by `D-036`. OpenFDA is the only source, so imeglimin (approved in Japan, no SPL label) resolves to `Unresolved`. Nothing regressed today; the unstated scope claim is the issue. Bundled with the undecided OTC-monograph boundary (147 labels) |
| Slot 4 with no FDA label | **fixed 2026-10-29** (`D-034` item 1). Was `if let Some(..)` with **no `else`**, so a missing label left `direction_check_passed = true` and logged nothing; the emitted BM-M011 candidate's four Slot 4 source tags were all PubTator *gene* relations. Now fails closed with a flag naming the missing label. `D-020`'s own rule, one branch over in the same function |
| Did the Slot 4 fix change a benchmark outcome? | **yes, and it is the whole of `D-032`'s emission gain.** Same warm cache, this fix as the only change: abstention **81.2% → 100%**, emissions **3 → 0**. All three were screening-library or tool-compound IDs with no SPL label. Anchors byte-identical — neither ever depended on a missing label |
| A failed direction check still recorded clearance | **fixed 2026-10-29** (`D-034`), found *by* the fix above. The `supporting` back-fill guard omitted `direction_check_passed` despite its own comment naming it, so a failed check wrote a "no adverse event found" record that read as clearance downstream |
| Tissue-matched signatures (OQ-14) | **open** (`D-031`) — the binding constraint on emission. L1000 has no brain or skeletal-muscle line, so Engine S can never satisfy Slot 3 for these diseases. `D-017`'s withholding is correct; do not relax it to make the benchmark emit |
| OQ-6 testability | **the benchmark cannot test it** (`D-031`) — the generator admits only brain/muscle cases, which are exactly the two families the hazard table covers |
| Evidence store (OQ-7) | **open** (`D-021`) — `sqlx` + SQLite never built; file cache covers reproducibility, not retrieval over derived evidence |
| Snapshot tests over engine outputs | **built 2026-10-22** (`D-021`) — gate matrix, paralog scorer, Slot 4; offline and deterministic |
| PaperQA2 sidecar | **moot** (`D-021`), then **reopened** (`D-031`), and as of 2026-10-30 it has a target (`D-041`). Engine L's week-one test ran on two anchors whose papers a human had already read, so it never exercised extraction. Deterministic extraction over real full text is **18/40 (45%)** against a hand-labeled gold set; the sidecar's job is to beat that, scored by deterministic code |
| Are the anchors' Slot 2 numbers in the literature at all? | **no, measured 2026-11-04** (`D-046`). allopurinol → CDKL2, metformin → ADSS2 and metformin → ADSS1 each return papers whose full text was read and whose 65/81/77 magnitude sentences name **0** compound-gene pairs of interest; the control pair nabumetone → UTRN returns 6 on the same code path and cache date. The empty stage is *reporting*, not retrieval or extraction, so the blinded `--no-curated` arm cannot exceed recall @1 0.0% through literature and that figure is explained rather than outstanding |
| Effect-size extraction (OQ-13) | **retrieval half closed 2026-10-30** (`D-041`), **measurand prerequisite built the same day** (`D-043`), extraction half open. `crates/sources/src/bioc.rs` + `dr pubtator fulltext --full` yield **407** candidate effect statements from 666 PMC papers, against 60 from 4,134 by the snippet route. `Measurand` is now a required argument of `MeasuredEffect::new` and `Unspecified` cannot fill Slot 2, which raises the bar a model route must clear from **45% to 80%** — the deterministic route's precision on the 10 of 40 gold rows where it states an eligible measurand. Nothing is wired to Slot 2 and nothing should be until a measured run beats 80%. **Extraction half built 2026-11-03, measured 2026-11-04** (`D-045`): `dr_sources::anthropic` proposes, `dr_layer2::extract::verify` checks the quote against the article, `dr_bench::extract_gold` scores. One run, 40 rows, $0.61: **0 false positives on 22 of 22 wrong rows**, precision **64.3% strict / 92.9% as a true reading of the article**, measurand 5 of 5. **The bar is 60%, not 80%** — the 80% figure is over the quadruple and two of its eight numerator rows carry a wrong measurand. Still **nothing wired to Slot 2**, and one run is a point estimate, not a rate |
| Hazard-keyword coverage outside the anchors (OQ-6) | **open** (`D-020`) — seizure and myopathy only. Slot 4 abstains elsewhere rather than clearing falsely, so the gap is safe but real: cardiac, hepatic, renal, haematologic and ophthalmic hazards are undetectable today |
| Differentiating result vs the best baseline (OQ-5) | **still not demonstrated.** 0 differentiating pairs on the anchors: MATRIX ranks allopurinol #56/1,748 for CDKL5, inside top-100. The generated set widens the search but its positives are curated *indications*, mostly symptomatic, which `D-007` assigns to the formulary baseline rather than the paralog route |
| MATRIX known-negative rows as a negative set | **usable only with a caveat** (`D-019`, amends `D-018`) — all 38,408 are in the unscored residue with no drug name and no rank; they resolve via `drug-list.translator_id` and can never carry a baseline rank |
