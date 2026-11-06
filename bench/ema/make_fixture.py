#!/usr/bin/env python3
"""Throwaway: build a minimal EMA-shaped .xlsx fixture for the Rust tests.

`data/` is gitignored, so the real `medicines-output-medicines-report_en.xlsx`
cannot back a test that must pass on a clean clone. This emits a tiny workbook
with EMA's actual layout -- banner rows before the header, `Category` as the
first header cell, `;`-separated INN lists -- covering the four cases the
matcher has to get right.

Not in the pipeline and it produces no score. Re-run only if EMA changes the
report's column names:

    python3 -I bench/ema/make_fixture.py crates/sources/tests/fixtures/ema_fixture.xlsx
"""
import sys
import zipfile
from xml.sax.saxutils import escape

HEADER = [
    "Category", "Name of medicine", "EMA product number", "Medicine status",
    "Opinion status", "Latest procedure affecting product information",
    "International non-proprietary name (INN) / common name", "Active substance",
    "Therapeutic area (MeSH)", "Species\n(veterinary)", "Patient safety",
    "ATC code (human)",
]

# (category, name, number, status, inn, active, atc)
ROWS = [
    # Single-substance authorised: must resolve and be emittable.
    ("Human", "Fixtamol", "EMEA/H/C/000001", "Authorised", "fixtamol", "fixtamol", "N03AX"),
    # Authorised combination only: must never yield one substance's identity.
    ("Human", "Combifix", "EMEA/H/C/000002", "Authorised",
     "fixtagliptin;fixtformin", "fixtagliptin;fixtformin hydrochloride", "A10BD99"),
    # Present and withdrawn: a claim about the compound, not absence.
    ("Human", "Gonefix", "EMEA/H/C/000003", "Withdrawn", "gonefixin", "gonefixin", "L01XX"),
    # Refused, to prove more than one non-authorised status is handled.
    ("Human", "Nopefix", "EMEA/H/C/000004", "Refused", "nopefixin", "nopefixin", "L01XY"),
    # Veterinary single-substance: must never resolve for a human candidate.
    ("Veterinary", "Vetfix", "EMEA/V/C/000005", "Authorised", "vetfixin", "vetfixin", ""),
]


def cell(ref_row, col, value):
    if value == "":
        return ""
    col_letter = ""
    c = col
    while True:
        col_letter = chr(ord("A") + c % 26) + col_letter
        c = c // 26 - 1
        if c < 0:
            break
    return (
        f'<c r="{col_letter}{ref_row}" t="inlineStr">'
        f"<is><t>{escape(value)}</t></is></c>"
    )


def main(out):
    rows_xml = []
    r = 1
    # EMA puts a generation banner above the table; the loader must find the
    # header rather than assume a row number.
    rows_xml.append(
        f'<row r="{r}">'
        + cell(r, 0, "Content type:") + cell(r, 1, "Medicine")
        + cell(r, 2, "Output automatically generated from content on www.ema.europa.eu on:")
        + cell(r, 3, "06/11/2026 - 18:00")
        + "</row>"
    )
    r += 1
    for _ in range(3):
        rows_xml.append(f'<row r="{r}"/>')
        r += 1
    rows_xml.append(
        f'<row r="{r}">' + "".join(cell(r, i, h) for i, h in enumerate(HEADER)) + "</row>"
    )
    r += 1
    for cat, name, num, status, inn, active, atc in ROWS:
        vals = [cat, name, num, status, "", "", inn, active, "", "", "No", atc]
        rows_xml.append(
            f'<row r="{r}">' + "".join(cell(r, i, v) for i, v in enumerate(vals)) + "</row>"
        )
        r += 1

    sheet = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
        "<sheetData>" + "".join(rows_xml) + "</sheetData></worksheet>"
    )
    workbook = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"'
        ' xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">'
        '<sheets><sheet name="Medicines" sheetId="1" r:id="rId1"/></sheets></workbook>'
    )
    wb_rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Target="worksheets/sheet1.xml"'
        ' Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet"/>'
        "</Relationships>"
    )
    root_rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Target="xl/workbook.xml"'
        ' Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"/>'
        "</Relationships>"
    )
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels"'
        ' ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-'
        'officedocument.spreadsheetml.sheet.main+xml"/>'
        '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.'
        'openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
        "</Types>"
    )
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", content_types)
        z.writestr("_rels/.rels", root_rels)
        z.writestr("xl/workbook.xml", workbook)
        z.writestr("xl/_rels/workbook.xml.rels", wb_rels)
        z.writestr("xl/worksheets/sheet1.xml", sheet)
    print(f"wrote {out}")


if __name__ == "__main__":
    main(sys.argv[1])
