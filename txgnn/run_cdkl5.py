#!/usr/bin/env python
"""
Score every drug in PrimeKG against CDKL5 deficiency disorder with pretrained TxGNN.

Usage (after setup.sh):
    source env/bin/activate && export DGLBACKEND=pytorch
    python run_cdkl5.py                      # default: CDKL5
    python run_cdkl5.py --query "Lennox-Gastaut"   # any disease-name substring
    python run_cdkl5.py --query "ADSS1" --watch metformin

Outputs (in ./results/):
    <slug>_<relation>.csv   full ranked drug list per relation (indication / off-label use / contraindication)
    <slug>_summary.txt      where the "watch" drugs land, plus top-25 per relation
    <slug>_kg_neighborhood.csv  the disease node's existing edges in PrimeKG (what TxGNN can "see")

Method: mirrors txgnn.utils.disease_centric_evaluation.get_scores_disease, but scores ALL
drugs (no train/test filtering) so the result is a true all-drug ranking for the disease.
"""
import argparse, os, re, sys, pickle
import numpy as np, pandas as pd, torch

os.environ.setdefault("DGLBACKEND", "pytorch")
import dgl
from txgnn import TxData, TxGNN
from txgnn.utils import convert2str

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_WATCH = ["allopurinol", "oxypurinol", "febuxostat", "ganaxolone", "metformin",
                 "clobazam", "cannabidiol", "valproic acid", "vigabatrin", "levetiracetam",
                 "fenfluramine", "sertraline", "epigallocatechin"]

def parse():
    p = argparse.ArgumentParser()
    p.add_argument("--query", default="CDKL5", help="case-insensitive substring of the disease name in PrimeKG")
    p.add_argument("--gene", default="CDKL5", help="also include every disease node linked to this gene symbol ('' to disable)")
    p.add_argument("--data", default=os.path.join(HERE, "data"))
    p.add_argument("--ckpt", default=os.path.join(HERE, "model_ckpt"))
    p.add_argument("--split", default="complex_disease")
    p.add_argument("--seed", type=int, default=42)
    p.add_argument("--watch", nargs="*", default=DEFAULT_WATCH, help="drug names to report ranks for")
    p.add_argument("--device", default="cpu")
    return p.parse_args()

def slugify(s): return re.sub(r"[^a-z0-9]+", "_", s.lower()).strip("_")

def main():
    a = parse()
    out_dir = os.path.join(HERE, "results"); os.makedirs(out_dir, exist_ok=True)
    slug = slugify(a.query)

    # ---- 1. Find the disease node(s) by name in the raw KG ------------------------------
    print(f"Loading raw KG names from {a.data}/kg.csv (this is ~1.5 GB, give it a minute)...")
    kg = pd.read_csv(os.path.join(a.data, "kg.csv"), low_memory=False)
    for c in ("x_id", "y_id"): kg[c] = kg[c].apply(convert2str)
    dis = pd.concat([kg[kg.x_type == "disease"][["x_id", "x_name"]].rename(columns={"x_id": "id", "x_name": "name"}),
                     kg[kg.y_type == "disease"][["y_id", "y_name"]].rename(columns={"y_id": "id", "y_name": "name"})]).drop_duplicates()
    hits = dis[dis.name.str.contains(a.query, case=False, na=False)].assign(via="name match")
    # Diseases can be split across several PrimeKG nodes (MONDO vs OMIM naming); the gene-disease
    # edges often sit on a differently named node (e.g. 'developmental and epileptic encephalopathy 2'
    # rather than 'CDKL5 disorder'). So also pull every disease linked to the gene itself.
    if a.gene:
        gp = kg[(kg.relation == "disease_protein")]
        via_gene = pd.concat([gp[gp.y_name.str.upper() == a.gene.upper()][["x_id", "x_name"]].set_axis(["id", "name"], axis=1),
                              gp[gp.x_name.str.upper() == a.gene.upper()][["y_id", "y_name"]].set_axis(["id", "name"], axis=1)]).drop_duplicates()
        via_gene = via_gene[~via_gene.id.isin(hits.id)].assign(via=f"linked to gene {a.gene}")
        hits = pd.concat([hits, via_gene], ignore_index=True)
    if hits.empty:
        sys.exit(f"No disease node matches '{a.query}' or gene '{a.gene}'. Try a different substring (e.g. 'epileptic encephalopathy').")
    print("\nDisease nodes to score:")
    print(hits.to_string(index=False))

    # KG neighborhood of the matched disease nodes: what the model actually knows about it
    nb = kg[(kg.x_id.isin(hits.id) & (kg.x_type == "disease")) | (kg.y_id.isin(hits.id) & (kg.y_type == "disease"))]
    nb[["x_type", "x_name", "relation", "y_type", "y_name"]].to_csv(os.path.join(out_dir, f"{slug}_kg_neighborhood.csv"), index=False)
    print(f"\nExisting KG edges touching these nodes: {len(nb)}  (saved to results/{slug}_kg_neighborhood.csv)")
    print(nb.relation.value_counts().to_string())
    known = nb[nb.relation.isin(["indication", "off-label use", "contraindication"])]
    if len(known):
        print("\nDrug-disease edges ALREADY in the KG for this disease (the model has seen these, so they are not zero-shot):")
        print(known[["x_name", "relation", "y_name"]].to_string(index=False))

    # ---- 2. Build the graph the checkpoint expects and load weights -----------------------
    print(f"\nPreparing split '{a.split}' (seed {a.seed}) ...")
    td = TxData(data_folder_path=a.data)
    td.prepare_split(split=a.split, seed=a.seed, no_kg=False)
    model = TxGNN(data=td, weight_bias_track=False, proj_name="TxGNN", exp_name="cdkl5", device=a.device)
    print(f"Loading pretrained checkpoint from {a.ckpt} ...")
    model.load_pretrained(a.ckpt)
    G, net, dev = model.G.to(model.device), model.best_model.eval(), model.device

    df = td.df
    idx2id_drug = dict(df[df.x_type == "drug"][["x_idx", "x_id"]].drop_duplicates().values)
    idx2id_drug.update(dict(df[df.y_type == "drug"][["y_idx", "y_id"]].drop_duplicates().values))
    id2idx_dis = dict(df[df.x_type == "disease"][["x_id", "x_idx"]].drop_duplicates().values)
    id2idx_dis.update(dict(df[df.y_type == "disease"][["y_id", "y_idx"]].drop_duplicates().values))
    id2name_drug = dict(pd.concat([kg[kg.x_type == "drug"][["x_id", "x_name"]].set_axis(["id", "name"], axis=1),
                                   kg[kg.y_type == "drug"][["y_id", "y_name"]].set_axis(["id", "name"], axis=1)]).drop_duplicates().values)
    drug_nodes = G.nodes("drug").cpu().numpy()
    print(f"Scoring {len(drug_nodes)} drugs x {len(hits)} disease node(s) x 3 relations")

    # ---- 3. Score all drugs for each matched disease node and relation --------------------
    summary = []
    for n, (_, h) in enumerate(hits.iterrows(), start=1):
        if h.id not in id2idx_dis:
            print(f"  (disease id {h.id} not in the processed graph; skipping)"); continue
        d_idx = int(id2idx_dis[h.id])
        # PrimeKG "grouped" diseases have ids that are dozens of OMIM/MONDO ids joined by '_',
        # far too long for a filename -> use node<N>_graphidx<idx>; the summary maps it back to the name.
        tag = f"node{n}_idx{d_idx}"
        per_rel = {}
        for rel in ["rev_indication", "rev_off-label use", "rev_contraindication"]:
            src = torch.full((len(drug_nodes),), d_idx, dtype=torch.int64, device=dev)
            dst = torch.tensor(drug_nodes, dtype=torch.int64, device=dev)
            g_eval = dgl.heterograph({("disease", rel, "drug"): (src, dst)},
                                     num_nodes_dict={nt: G.number_of_nodes(nt) for nt in G.ntypes}).to(dev)
            with torch.no_grad():
                _, pred_rel, _, _ = net(G, g_eval)
            score = pred_rel[("disease", rel, "drug")].reshape(-1).cpu().numpy()
            ids = [idx2id_drug[i] for i in g_eval.edges()[1].cpu().numpy()]
            res = pd.DataFrame({"drug_id": ids, "drug": [id2name_drug.get(i, i) for i in ids], "score": score})
            res = res.sort_values("score", ascending=False).reset_index(drop=True)
            res.insert(0, "rank", np.arange(1, len(res) + 1))
            res["percentile"] = 100 * (1 - (res["rank"] - 1) / len(res))
            per_rel[rel] = res
            res.to_csv(os.path.join(out_dir, f"{slug}_{tag}_{slugify(rel[4:])}.csv"), index=False)

        # ---- 4. Report -------------------------------------------------------------------
        short_id = h.id if len(str(h.id)) < 60 else f"{str(h.id)[:40]}... ({str(h.id).count('_')+1} merged ids)"
        lines = [f"Disease: {h['name']}  [{h.via}]  files: {slug}_{tag}_*.csv",
                 f"PrimeKG id: {short_id}   graph idx: {d_idx}", f"Drugs scored: {len(drug_nodes)}", ""]
        for rel, res in per_rel.items():
            lines += [f"=== {rel[4:].upper()} : top 25 ===", res.head(25)[["rank", "drug", "score"]].to_string(index=False), ""]
        lines += ["=== Watch list ===", f"{'drug':28s} {'indication':>16s} {'off-label':>16s} {'contraind.':>16s}"]
        for w in a.watch:
            row = []
            for rel, res in per_rel.items():
                m = res[res.drug.str.lower().str.contains(w.lower(), na=False)]
                row.append(f"#{int(m.iloc[0]['rank'])} ({m.iloc[0]['percentile']:.1f}%)" if len(m) else "not in KG")
            lines.append(f"{w:28s} {row[0]:>16s} {row[1]:>16s} {row[2]:>16s}")
        txt = "\n".join(lines); summary.append(txt); print("\n" + txt)

    with open(os.path.join(out_dir, f"{slug}_summary.txt"), "w") as f:
        f.write("\n\n".join(summary))
    print(f"\nWrote results/{slug}_summary.txt and per-relation CSVs.")

if __name__ == "__main__":
    main()
