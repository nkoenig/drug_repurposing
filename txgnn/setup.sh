#!/usr/bin/env bash
# One-shot local setup for TxGNN (CPU). Run from the folder this script lives in:
#   bash setup.sh
#
# What it does:
#   1. Creates a Python 3.10 virtualenv in ./env (uses `uv` if present, else python3.10 -m venv)
#   2. Installs pinned deps (torch 1.13.1 CPU, DGL 0.9.1, ...)
#   3. Clones mims-harvard/TxGNN into ./TxGNN and installs it in editable mode
#   4. Downloads PrimeKG (kg.csv / node.csv / edges.csv, ~1.5 GB) from Harvard Dataverse into ./data
#   5. Downloads the pretrained checkpoint from Google Drive into ./model_ckpt
#
# Re-running is safe: every step skips work that is already done.
set -euo pipefail
cd "$(dirname "$0")"

echo "== [1/5] Python 3.10 environment"
# uv (https://docs.astral.sh/uv/) is a single static binary that can download a managed
# Python 3.10 for us, so no system Python 3.10 / conda / sudo is needed. Installed to ~/.local/bin.
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
if ! command -v uv >/dev/null 2>&1 && ! command -v python3.10 >/dev/null 2>&1; then
  echo "  neither uv nor python3.10 found -> installing uv into ~/.local/bin"
  curl -LsSf https://astral.sh/uv/install.sh | sh
  export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
  command -v uv >/dev/null 2>&1 || { echo "uv install failed; see https://docs.astral.sh/uv/getting-started/installation/" >&2; exit 1; }
fi
if [ ! -d env ]; then
  if command -v uv >/dev/null 2>&1; then
    uv python install 3.10
    uv venv --python 3.10 env
  else
    python3.10 -m venv env
  fi
fi
# shellcheck disable=SC1091
source env/bin/activate
python -V

echo "== [2/5] Dependencies"
if command -v uv >/dev/null 2>&1; then
  uv pip install -r requirements.txt
else
  pip install --upgrade pip
  pip install -r requirements.txt
fi

echo "== [3/5] TxGNN source"
if [ ! -d TxGNN ]; then
  git clone --depth 1 https://github.com/mims-harvard/TxGNN.git
fi
if command -v uv >/dev/null 2>&1; then
  uv pip install -e ./TxGNN --no-deps
else
  pip install -e ./TxGNN --no-deps
fi
export DGLBACKEND=pytorch
python -c "import torch, dgl; from txgnn import TxData, TxGNN, TxEval; print('torch', torch.__version__, '| dgl', dgl.__version__, '| txgnn import OK')"

echo "== [4/5] PrimeKG data (Harvard Dataverse)"
mkdir -p data
dl () { # url, dest
  if [ -s "$2" ]; then echo "  have $2"; else echo "  fetching $2 ..."; curl -L --fail --retry 3 -o "$2" "$1"; fi
}
dl "https://dataverse.harvard.edu/api/access/datafile/7144484" data/kg.csv
dl "https://dataverse.harvard.edu/api/access/datafile/7144482" data/node.csv
dl "https://dataverse.harvard.edu/api/access/datafile/7144483" data/edges.csv

echo "== [5/5] Pretrained checkpoint (Google Drive)"
python get_checkpoint.py || echo "!! Checkpoint not fetched automatically -- follow the manual steps printed above, then run: python run_cdkl5.py"
ls -la model_ckpt || true

echo
echo "Setup complete. Next:"
echo "  source env/bin/activate && export DGLBACKEND=pytorch"
echo "  python run_cdkl5.py"
