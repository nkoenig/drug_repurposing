#!/usr/bin/env bash
# Is CDKL2 / ADSS2 among the 978 directly-measured L1000 landmark genes?
# Everything else in L1000 is inferred -- which is why the ADSS1 LINCS search
# returned cytotoxic noise. ~2 min, mostly download.
#
# NOTE: deliberately no `pipefail`. `zcat | head -1` kills zcat with SIGPIPE
# (exit 141); under pipefail+errexit that aborted the script after the header.
set -eu

F=GSE92742_Broad_LINCS_gene_info.txt.gz
URL=https://ftp.ncbi.nlm.nih.gov/geo/series/GSE92nnn/GSE92742/suppl/$F

[ -f "$F" ] || { echo "downloading $F ..."; curl -sSLO "$URL"; }
echo "file: $(du -h "$F" | cut -f1)"

echo
echo "=== header ==="
zcat "$F" 2>/dev/null | sed -n '1p'

echo
echo "=== genes of interest ==="
# The alias trap: this file is from 2017. HGNC later renamed
#   ADSS -> ADSS2   and   ADSSL1 -> ADSS1
# so the MODERN symbols will not match. Both spellings are checked.
MATCHES=$(zcat "$F" 2>/dev/null | awk -F'\t' '
  BEGIN{IGNORECASE=1}
  $2=="CDKL2"||$2=="CDKL5"||$2=="ADSS"||$2=="ADSS2"||$2=="ADSSL1"||$2=="ADSS1"{print}')

if [ -z "$MATCHES" ]; then
  echo "NO MATCHES -- falling back to a substring scan:"
  zcat "$F" 2>/dev/null | awk -F'\t' '$2 ~ /^(CDKL|ADSS)/ {print}'
else
  { printf 'pr_gene_id\tpr_gene_symbol\tpr_gene_title\tpr_is_lm\tpr_is_bing\n'
    printf '%s\n' "$MATCHES"; } | column -t -s"$(printf '\t')"
fi

echo
echo "pr_is_lm = 1  -> landmark, directly measured (one of 978)"
echo "pr_is_lm = 0  -> inferred from the landmarks; treat z-scores with suspicion"

echo
echo "=== sanity counts ==="
zcat "$F" 2>/dev/null | awk -F'\t' '
  NR>1{t++; if($4==1) lm++; if($5==1) bing++}
  END{printf "total genes: %d\nlandmark (pr_is_lm=1): %d   <- expect 978\nBING (pr_is_bing=1): %d\n", t, lm, bing}'
