//! A spreadsheet or delimited file as plain rows of text (`D-083`).
//!
//! For showing a supplementary table to a person and to a model. Every cell is
//! kept as the text it displays; nothing is typed, computed or renamed.

use calamine::{Data, Reader, open_workbook_auto_from_rs};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

/// One sheet: every row, every cell as text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, thiserror::Error)]
pub enum SheetError {
    #[error("not a workbook this program can open: {0}")]
    Workbook(String),
    #[error("not text: the file is not UTF-8")]
    NotText,
}

fn cell(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        // 12.0 is written 12, as the sheet shows it.
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{f:.0}"),
        other => other.to_string(),
    }
}

/// Drop rows and trailing cells that hold nothing.
fn trimmed(rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    rows.into_iter()
        .map(|mut r| {
            while r.last().is_some_and(|c| c.is_empty()) {
                r.pop();
            }
            r
        })
        .filter(|r| !r.is_empty())
        .collect()
}

/// Every sheet of a workbook (`.xlsx`, `.xls`, `.xlsb`, `.ods`), in order.
pub fn read_workbook(bytes: &[u8]) -> Result<Vec<Sheet>, SheetError> {
    let mut book = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|e| SheetError::Workbook(e.to_string()))?;
    let mut out = Vec::new();
    for name in book.sheet_names() {
        let range = book
            .worksheet_range(&name)
            .map_err(|e| SheetError::Workbook(format!("sheet {name:?}: {e}")))?;
        let rows = range.rows().map(|r| r.iter().map(cell).collect()).collect();
        out.push(Sheet {
            name,
            rows: trimmed(rows),
        });
    }
    Ok(out)
}

/// A comma- or tab-separated file as one sheet. The delimiter is the one the
/// first line holds more of; a quoted field may hold the delimiter, a line
/// break and a doubled quote.
pub fn read_delimited(bytes: &[u8], name: &str) -> Result<Sheet, SheetError> {
    let text = std::str::from_utf8(bytes).map_err(|_| SheetError::NotText)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.lines().next().unwrap_or("");
    let delimiter = if first.matches('\t').count() >= first.matches(',').count().max(1) {
        '\t'
    } else {
        ','
    };
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' if quoted || field.is_empty() => quoted = !quoted,
            c if c == delimiter && !quoted => {
                row.push(std::mem::take(&mut field).trim().to_string())
            }
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field).trim().to_string());
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c => field.push(c),
        }
    }
    row.push(field.trim().to_string());
    rows.push(row);
    Ok(Sheet {
        name: name.to_string(),
        rows: trimmed(rows),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delimited_file_keeps_quoted_fields_whole() {
        let s = read_delimited(
            b"\xef\xbb\xbfDrug,Note,Recovery\r\n\"Ivabradine\",\"a, \"\"b\"\"\nc\",64\n,,\nX,,\n",
            "t.csv",
        )
        .unwrap();
        assert_eq!(s.name, "t.csv");
        assert_eq!(
            s.rows,
            [
                vec!["Drug", "Note", "Recovery"],
                vec!["Ivabradine", "a, \"b\"\nc", "64"],
                vec!["X"],
            ]
        );
        let t = read_delimited(b"a\tb,c\n1\t2\n", "t.tsv").unwrap();
        assert_eq!(t.rows, [["a", "b,c"], ["1", "2"]]);
        assert!(matches!(
            read_delimited(&[0xff, 0xfe], "x"),
            Err(SheetError::NotText)
        ));
        assert!(read_delimited(b"", "x").unwrap().rows.is_empty());
    }

    #[test]
    fn what_is_not_a_workbook_is_an_error() {
        let err = read_workbook(b"not a workbook").unwrap_err();
        assert!(err.to_string().contains("not a workbook"), "{err}");
    }

    #[test]
    fn a_cell_is_the_text_it_shows() {
        assert_eq!(cell(&Data::Float(12.0)), "12");
        assert_eq!(cell(&Data::Float(0.5)), "0.5");
        assert_eq!(cell(&Data::String(" a \n b ".into())), "a b");
        assert_eq!(cell(&Data::Empty), "");
        assert_eq!(cell(&Data::Bool(true)), "true");
    }
}
