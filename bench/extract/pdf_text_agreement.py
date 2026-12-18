#!/usr/bin/env python3
"""How far the built-in PDF reader's text differs from Poppler's (`D-098`).

Throwaway probe. It writes nothing to `.dr-cache` and produces no score the
pipeline consumes: it answers one question a human has to decide, which is
whether swapping `/usr/bin/pdftotext` for an extractor inside the program
changes the text a model is shown enough to matter.

It reports two figures per article, because they say different things:

- **word-occurrence agreement** -- how much of the text is the same words in
  the same numbers, a claim about content. A word Poppler rejoins across a
  line break (`dose-` + `response`) counts against this, which is why it is
  not 1.000 even where nothing is missing.
- **word-sequence agreement** -- the same comparison in order, a claim about
  reading order. It is much the lower of the two because blocks come out in a
  different order (an abstract after an introduction), not because words are
  wrong. **Do not read a low sequence figure as lost text**; read the
  occurrence figure for that.

It also says whether each article's figure legends and tables survived, since
those are what `D-068` and the table route read.

    cargo build --release -p dr-sources --example pdftext
    DR_PDF_PROBE=target/release/examples/pdftext \
      python3 -I bench/extract/pdf_text_agreement.py <dir of PDFs>

Needs `/usr/bin/pdftotext` installed to compare against -- the program itself
no longer needs it -- and `DR_PDF_PROBE` naming that example binary, which
prints what this program reads. Measured 2026-12-18 over four open-access
articles: word occurrences agreeing 0.9900-0.9973, word sequence 0.7118-0.8148,
every figure legend and table present in both.
"""

import collections
import difflib
import os
import pathlib
import re
import subprocess
import sys

POPPLER = "/usr/bin/pdftotext"


def words(text):
    return re.findall(r"[A-Za-z0-9.]+", text)


def poppler_text(path):
    out = subprocess.run(
        [POPPLER, "-enc", "UTF-8", "-nopgbrk", "-q", str(path), "-"],
        capture_output=True,
    )
    return out.stdout.decode("utf8", "replace")


def built_in_text(path):
    probe = os.environ.get("DR_PDF_PROBE")
    if not probe:
        sys.exit("set DR_PDF_PROBE to a binary that prints the built-in reader's text")
    out = subprocess.run([probe, str(path)], capture_output=True)
    return out.stdout.decode("utf8", "replace")


def main(argv):
    if len(argv) != 2:
        sys.exit(__doc__)
    if not pathlib.Path(POPPLER).is_file():
        sys.exit(f"{POPPLER} is not installed; there is nothing to compare against")
    pdfs = sorted(pathlib.Path(argv[1]).glob("*.pdf"))
    if not pdfs:
        sys.exit(f"no PDFs in {argv[1]}")
    for pdf in pdfs:
        a_text, b_text = poppler_text(pdf), built_in_text(pdf)
        a, b = words(a_text), words(b_text)
        if not a:
            print(f"{pdf.name}: Poppler read nothing; not a comparison")
            continue
        ca, cb = collections.Counter(a), collections.Counter(b)
        shared = sum((ca & cb).values())
        occurrence = shared / sum(ca.values())
        sequence = difflib.SequenceMatcher(None, a, b, autojunk=False).ratio()
        print(
            f"\n{pdf.name}: {len(a)} words (Poppler), {len(b)} (built in)\n"
            f"  word occurrences agreeing: {occurrence:.4f}\n"
            f"  word sequence agreeing:    {sequence:.4f}  "
            f"(reading order, not content)"
        )
        for probe in ("Figure 1.", "Figure 2.", "Table 1"):
            in_a, in_b = probe in a_text, probe in b_text
            if in_a or in_b:
                verdict = "both" if in_a and in_b else ("Poppler only" if in_a else "built in only")
                print(f"  {probe!r}: {verdict}")
        missing = (ca - cb).most_common(6)
        if missing:
            print(f"  most common words Poppler has and this does not: {missing}")


if __name__ == "__main__":
    main(sys.argv)
