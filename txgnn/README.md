# TxGNN — local setup and CDKL5 run

Purpose: run Harvard's pretrained TxGNN (zero-shot drug–disease prediction on PrimeKG) against
CDKL5 deficiency disorder and see where allopurinol lands. This is the "knowledge-graph prior"
detective (Engine E) from the architecture doc, run as a standalone experiment.

## Quick start

```bash
bash setup.sh                     # ~10-20 min: installs uv if needed, Python 3.10 env, deps, TxGNN, PrimeKG (~1.5 GB), checkpoint
source env/bin/activate
export DGLBACKEND=pytorch
python run_cdkl5.py               # scores all ~7,900 drugs vs CDKL5; ~5-15 min on CPU
```

Results land in `results/`:

| file | contents |
|---|---|
| `cdkl5_summary.txt` | top-25 drugs per relation + where the watch-list drugs rank |
| `cdkl5_<id>_indication.csv` | every drug ranked for *indication* (score, rank, percentile) |
| `cdkl5_<id>_off_label_use.csv` | same for *off-label use* |
| `cdkl5_<id>_contraindication.csv` | same for *contraindication* |
| `cdkl5_kg_neighborhood.csv` | every existing PrimeKG edge touching the CDKL5 node — i.e. what the model can "see" |

Other diseases: `python run_cdkl5.py --query "ADSS1" --watch metformin`, or `--query "Lennox"`.

## What's pinned and why

TxGNN's code targets the pre-1.0 DGL API (`dgl.dataloading.EdgeDataLoader`, removed in DGL 1.0)
and uses `DataFrame.append` (removed in pandas 2.0). So the environment is:

- Python 3.10, torch 1.13.1 (CPU), DGL 0.9.1, numpy < 2, pandas < 2

This exact combination was verified end to end (data split → model init → finetune → save →
load → all-drug scoring) on a synthetic PrimeKG-format graph, because the real PrimeKG and
checkpoint hosts (Harvard Dataverse, Google Drive) were not reachable from the sandbox used to
build this. The only untested step is the download itself; if `setup.sh` fails there, fetch the
files by hand:

- PrimeKG: `kg.csv`, `node.csv`, `edges.csv` → https://dataverse.harvard.edu/dataset.xhtml?persistentId=doi:10.7910/DVN/IXA7BM → put in `data/`
- Checkpoint: link in the TxGNN README (`model.pt` + `config.pkl`) → put in `model_ckpt/`
  (alternate link in `TxGNN/reproduce/README.md`)

## How to read the result

The interesting question is not "is allopurinol #1" — it almost certainly won't be. It is:

1. **What does PrimeKG know about CDKL5?** Open `cdkl5_kg_neighborhood.csv`. If the node has only
   gene and phenotype edges and no drug edges, TxGNN is doing true zero-shot inference from
   neighborhood similarity to other epilepsies.
2. **Where does allopurinol land, and why?** A high rank would mean the KG already links
   allopurinol's targets/pathways to epilepsy-like diseases (plausible via the old anticonvulsant
   trials and gout/uric-acid biology). A low rank is the expected outcome, and it is the cleaner
   result for us: it demonstrates that the CDKL5→CDKL2→allopurinol chain is invisible to
   knowledge-graph methods because no KG contains a "paralog compensation" edge — exactly the
   gap the paralog engine fills.
3. **What does TxGNN rank highly?** Those top-25 lists are candidates our mechanism-based engines
   would never propose; they go on the evidence board as tier-4 (computational prediction) leads.

## Caveats

- The pretrained checkpoint was trained on the `complex_disease` split (seed 42). If the CDKL5
  node's drug edges fell in the training fold, its scores are not zero-shot — the summary prints
  any pre-existing drug edges so you can tell.
- PrimeKG was assembled in 2022. Ganaxolone (approved for CDD March 2022) may or may not be
  linked; the neighborhood file will show.
- Scores are raw link-prediction logits; compare ranks/percentiles across drugs, not absolute values.
- Explanation paths (GraphMask) are not run here; that needs the separate graphmask checkpoint.
