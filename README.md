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

## What exists

- `txgnn/` — completed evaluation of Harvard's TxGNN against both anchor cases. **Do not modify**; pinned to Python 3.10 / torch 1.13 / DGL 0.9.1 against a removed DGL API. Results in `txgnn/results/` and `txgnn/results-initial/`.
- `tahoe_check/` — one-off probes for the open tissue-relevance question. Run on a workstation, not in a sandbox; they need bulk network access.
- `data/` — source documents.

No platform code yet. Phase 1 begins with the `core` crate's provenance and four-slot types, which everything else compiles against.

## The one-sentence version of the design

Separate **which gene to perturb and in which direction** (Layer 1, where paralog scoring lives) from **which approved compound measurably moves it** (Layer 2, where literature and signature engines live), verify adversarially (Layer 3), and refuse to emit a candidate whose four evidence slots are not all filled with a source.
