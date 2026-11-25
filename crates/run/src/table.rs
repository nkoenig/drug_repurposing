//! A table in a layout the pipeline has not seen, and the mapping that says
//! how to read it as compound measurements.
//!
//! Three steps, each deterministic. [`read_table`] reads a delimited text
//! file or a workbook sheet into strings. [`profile`] says what the columns
//! hold, which is what a person or a model looks at to write a [`Mapping`].
//! [`apply`] reads every row through the mapping and reports each row it
//! could not use, with the reason.
//!
//! A mapping only points at columns and states what the file does not say.
//! It cannot compute a value, so every measurement a run reads is a number
//! that is in the file, in a row the entry names.

use crate::library::ContentHash;
use chrono::{DateTime, Utc};
use dr_core::evidence::{Levels, Measurand};
use dr_core::tissue::Tissue;
use dr_layer2::signature::{ScreenEntry, ScreenLibrary, ScreenSource, SignatureSourceKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum TableError {
    #[error("reading {path}: {reason}")]
    Unreadable { path: String, reason: String },
    #[error("{path} holds no table: {reason}")]
    NoTable { path: String, reason: String },
    #[error("the workbook has no sheet named {sheet:?}; it has {found:?}")]
    NoSuchSheet { sheet: String, found: Vec<String> },
}

/// How the table was stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TableKind {
    Delimited { delimiter: char },
    Workbook { sheet: String, sheets: Vec<String> },
}

/// A table as text: a header row and the rows under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub kind: TableKind,
    pub columns: Vec<String>,
    /// Each row padded or cut to the header's width.
    pub rows: Vec<Vec<String>>,
    /// Where each row is in the file: its line in a text file, its row in a
    /// sheet. Blank and comment lines are counted, so a citation by row
    /// number names the row a person finds there.
    pub row_numbers: Vec<usize>,
}

impl Table {
    /// The column called `name`. An unnamed column cannot be asked for.
    fn column(&self, name: &str) -> Option<usize> {
        if name.is_empty() {
            return None;
        }
        self.columns.iter().position(|c| c == name)
    }
}

/// Split delimited text into records, honouring double-quoted fields. Each
/// record carries the line it starts on, counted from 1.
fn parse_delimited(text: &str, delimiter: char) -> Vec<(usize, Vec<String>)> {
    let mut records = Vec::new();
    let mut line = 1;
    let mut start = 1;
    let mut record = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
        }
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == delimiter {
            record.push(std::mem::take(&mut field));
        } else if c == '\n' {
            record.push(std::mem::take(&mut field));
            records.push((start, std::mem::take(&mut record)));
            start = line;
        } else if c != '\r' {
            field.push(c);
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push((start, record));
    }
    records
}

fn from_records(
    path: &Path,
    kind: TableKind,
    records: Vec<(usize, Vec<String>)>,
) -> Result<Table, TableError> {
    let mut records = records.into_iter().filter(|(_, r)| {
        r.iter().any(|c| !c.trim().is_empty()) && !r.first().is_some_and(|c| c.starts_with('#'))
    });
    let no_table = |reason: &str| TableError::NoTable {
        path: path.display().to_string(),
        reason: reason.into(),
    };
    let columns: Vec<String> = records
        .next()
        .ok_or_else(|| no_table("it is empty"))?
        .1
        .iter()
        .map(|c| c.trim().to_string())
        .collect();
    if columns.len() < 2 {
        return Err(no_table("its first row has fewer than two columns"));
    }
    let named: BTreeSet<&String> = columns.iter().filter(|c| !c.is_empty()).collect();
    if named.len() != columns.iter().filter(|c| !c.is_empty()).count() {
        return Err(no_table("two columns have the same name"));
    }
    let width = columns.len();
    let (row_numbers, rows) = records
        .map(|(number, mut r)| {
            r.resize(width, String::new());
            (
                number,
                r.into_iter().map(|c| c.trim().to_string()).collect(),
            )
        })
        .unzip();
    Ok(Table {
        kind,
        columns,
        rows,
        row_numbers,
    })
}

/// Read a delimited text file (plain or gzip) or one sheet of a workbook.
/// `sheet` names the sheet; without it the first is read.
pub fn read_table(path: &Path, sheet: Option<&str>) -> Result<Table, TableError> {
    let unreadable = |reason: String| TableError::Unreadable {
        path: path.display().to_string(),
        reason,
    };
    let bytes = std::fs::read(path).map_err(|e| unreadable(e.to_string()))?;
    if bytes.starts_with(b"PK\x03\x04") {
        use calamine::{Reader, Xlsx};
        let mut wb: Xlsx<_> =
            Xlsx::new(std::io::Cursor::new(bytes)).map_err(|e| unreadable(e.to_string()))?;
        let sheets = wb.sheet_names().to_vec();
        let name = match sheet {
            Some(s) if sheets.iter().any(|n| n == s) => s.to_string(),
            Some(s) => {
                return Err(TableError::NoSuchSheet {
                    sheet: s.into(),
                    found: sheets,
                });
            }
            None => sheets.first().cloned().ok_or_else(|| TableError::NoTable {
                path: path.display().to_string(),
                reason: "the workbook has no sheets".into(),
            })?,
        };
        let range = wb
            .worksheet_range(&name)
            .map_err(|e| unreadable(e.to_string()))?;
        // A sheet's used range can start below its first row.
        let first = range.start().map_or(0, |(row, _)| row as usize);
        let records = range
            .rows()
            .enumerate()
            .map(|(i, r)| (first + i + 1, r.iter().map(|c| c.to_string()).collect()))
            .collect();
        return from_records(
            path,
            TableKind::Workbook {
                sheet: name,
                sheets,
            },
            records,
        );
    }
    let text = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = String::new();
        flate2::read::GzDecoder::new(bytes.as_slice())
            .read_to_string(&mut out)
            .map_err(|e| unreadable(e.to_string()))?;
        out
    } else {
        String::from_utf8(bytes).map_err(|_| unreadable("it is not text".into()))?
    };
    let text = text.trim_start_matches('\u{feff}');
    let header = text
        .lines()
        .find(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .unwrap_or_default();
    let delimiter = ['\t', ',', ';']
        .into_iter()
        .max_by_key(|d| header.matches(*d).count())
        .filter(|d| header.contains(*d))
        .ok_or_else(|| TableError::NoTable {
            path: path.display().to_string(),
            reason: "its first row has no tab, comma or semicolon".into(),
        })?;
    from_records(
        path,
        TableKind::Delimited { delimiter },
        parse_delimited(text, delimiter),
    )
}

/// What a column's filled cells are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnKind {
    Number,
    Text,
    /// Some cells are numbers and some are not.
    Mixed,
    Empty,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnProfile {
    pub name: String,
    pub kind: ColumnKind,
    pub filled: usize,
    pub distinct: usize,
    /// The first few distinct values, as written.
    pub examples: Vec<String>,
    /// Smallest and largest value, when every filled cell is a number.
    pub range: Option<(f64, f64)>,
}

/// What a table holds, for whoever writes its mapping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableProfile {
    pub kind: TableKind,
    pub rows: usize,
    pub columns: Vec<ColumnProfile>,
}

pub fn profile(table: &Table) -> TableProfile {
    let columns = table
        .columns
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let cells: Vec<&str> = table
                .rows
                .iter()
                .map(|r| r[i].as_str())
                .filter(|c| !c.is_empty())
                .collect();
            let numbers: Vec<f64> = cells
                .iter()
                .filter_map(|c| c.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .collect();
            let kind = if cells.is_empty() {
                ColumnKind::Empty
            } else if numbers.len() == cells.len() {
                ColumnKind::Number
            } else if numbers.is_empty() {
                ColumnKind::Text
            } else {
                ColumnKind::Mixed
            };
            let mut seen = BTreeSet::new();
            let mut examples = Vec::new();
            for c in &cells {
                if seen.insert(*c) && examples.len() < 3 {
                    examples.push((*c).to_string());
                }
            }
            let range = (kind == ColumnKind::Number).then(|| {
                numbers
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        (lo.min(*v), hi.max(*v))
                    })
            });
            ColumnProfile {
                name: name.clone(),
                kind,
                filled: cells.len(),
                distinct: seen.len(),
                examples,
                range,
            }
        })
        .collect();
    TableProfile {
        kind: table.kind.clone(),
        rows: table.rows.len(),
        columns,
    }
}

/// How the gene column names a gene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneNaming {
    /// A symbol. An entry then reaches a target only through that target's
    /// own resolved symbols, current and retired (invariant 3).
    Symbol,
    NcbiGeneId,
}

/// What the effect column's numbers are. A closed list: a z-score, a rank, a
/// p-value or an enrichment score is not an effect size and has no entry
/// here (`D-033`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectUnit {
    Log2FoldChange,
    /// A ratio of treated to control, greater than zero.
    FoldChange,
}

/// Who wrote a mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Proposer {
    Person,
    /// A model proposed it and a person approved it.
    Model {
        reader: String,
    },
}

/// How to read a table as compound measurements.
///
/// The column fields name columns of the file. Everything else is **stated
/// by whoever supplied the file**, because the file does not say it, and it
/// applies to every row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    /// The workbook sheet; `None` for a text file or the first sheet.
    #[serde(default)]
    pub sheet: Option<String>,
    pub compound: String,
    pub gene: String,
    pub gene_naming: GeneNaming,
    pub effect: String,
    pub effect_unit: EffectUnit,
    #[serde(default)]
    pub padj: Option<String>,
    /// What every row's number measures. `Unspecified` is allowed and means
    /// the rows cannot fill Slot 2 (`D-043`).
    pub measurand: Measurand,
    pub cell_model: String,
    pub tissues: Vec<Tissue>,
    #[serde(default)]
    pub dose: Option<String>,
    #[serde(default)]
    pub timepoint: Option<String>,
    /// How a report should cite the source.
    pub citation: String,
    /// When the source was given to this system.
    pub as_of: DateTime<Utc>,
    pub proposed_by: Proposer,
}

impl Mapping {
    pub fn from_yaml(text: &str) -> Result<Self, MappingError> {
        serde_yml::from_str(text).map_err(|e| MappingError::Invalid(e.to_string()))
    }

    pub fn to_yaml(&self) -> String {
        serde_yml::to_string(self).expect("a mapping always serializes")
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum MappingError {
    #[error("the mapping names a column the table does not have: {0:?}")]
    NoSuchColumn(String),
    #[error("the mapping states no {0}")]
    NotStated(&'static str),
    #[error("{0}")]
    Invalid(String),
}

/// A row the mapping could not read, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedRow {
    /// The row's place in the file, counted from 1.
    pub row: usize,
    pub reason: String,
}

/// A table read through a mapping.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub library: ScreenLibrary,
    /// The table row each entry in `library` came from, in the same order.
    pub rows: Vec<usize>,
    pub skipped: Vec<SkippedRow>,
}

impl Applied {
    pub fn summary(&self) -> String {
        format!(
            "{} measurements read, {} rows skipped",
            self.library.entries.len(),
            self.skipped.len()
        )
    }
}

/// Read every row of `table` through `mapping`. `contents` is the file's
/// hash, which each entry's accession carries with its row number.
pub fn apply(
    table: &Table,
    mapping: &Mapping,
    contents: &ContentHash,
) -> Result<Applied, MappingError> {
    let col = |name: &str| {
        table
            .column(name)
            .ok_or_else(|| MappingError::NoSuchColumn(name.into()))
    };
    let (compound, gene, effect) = (
        col(&mapping.compound)?,
        col(&mapping.gene)?,
        col(&mapping.effect)?,
    );
    let padj = mapping.padj.as_deref().map(col).transpose()?;
    // One column cannot be two things: a p-value column read as the fold
    // change is `D-033`'s substitution.
    let mut used = vec![compound, gene, effect];
    used.extend(padj);
    used.sort_unstable();
    if used.windows(2).any(|w| w[0] == w[1]) {
        return Err(MappingError::Invalid(
            "one column is named for two things; the compound, gene, fold change and adjusted p-value are four different columns".into(),
        ));
    }
    if mapping.cell_model.trim().is_empty() {
        return Err(MappingError::NotStated("cell model"));
    }
    if mapping.citation.trim().is_empty() {
        return Err(MappingError::NotStated("citation"));
    }
    let mut out = Applied {
        library: ScreenLibrary::default(),
        rows: Vec::new(),
        skipped: Vec::new(),
    };
    for (i, row) in table.rows.iter().enumerate() {
        let number = table.row_numbers[i];
        let mut skip = |reason: String| {
            out.skipped.push(SkippedRow {
                row: number,
                reason,
            })
        };
        let value = match row[effect].parse::<f64>() {
            Ok(v) if v.is_finite() => v,
            _ => {
                skip(format!("{:?} is not a number", row[effect]));
                continue;
            }
        };
        let log2_fold_change = match mapping.effect_unit {
            EffectUnit::Log2FoldChange => value,
            EffectUnit::FoldChange if value > 0.0 => value.log2(),
            EffectUnit::FoldChange => {
                skip(format!("a fold change of {value} is not greater than zero"));
                continue;
            }
        };
        let (target_symbol, target_ncbi_gene_id) = match mapping.gene_naming {
            GeneNaming::Symbol => (row[gene].clone(), None),
            GeneNaming::NcbiGeneId => match row[gene].parse::<u32>() {
                Ok(id) if id > 0 => (String::new(), Some(id)),
                _ => {
                    skip(format!("{:?} is not an NCBI gene id", row[gene]));
                    continue;
                }
            },
        };
        let padj_value = match padj.map(|c| row[c].as_str()) {
            None | Some("") => None,
            Some(text) => match text.parse::<f64>() {
                Ok(p) if (0.0..=1.0).contains(&p) => Some(p),
                _ => {
                    skip(format!("{text:?} is not a p-value between 0 and 1"));
                    continue;
                }
            },
        };
        let entry = ScreenEntry {
            compound: row[compound].clone(),
            target_symbol,
            target_ncbi_gene_id,
            log2_fold_change,
            measurand: mapping.measurand.clone(),
            levels: Levels::NotAvailable,
            padj: padj_value,
            cell_model: mapping.cell_model.trim().to_string(),
            dose: mapping.dose.clone(),
            timepoint: mapping.timepoint.clone(),
            tissues: mapping.tissues.clone(),
            source_kind: SignatureSourceKind::DirectCellScreen,
            pmid: None,
            dataset_accession: format!("file:{}:row{number}", contents.short()),
            source: Some(ScreenSource {
                name: mapping.citation.trim().to_string(),
                as_of: mapping.as_of,
            }),
        };
        match entry.check() {
            Ok(()) => {
                out.library.entries.push(entry);
                out.rows.push(number);
            }
            Err(reason) => skip(reason),
        }
    }
    if out.library.entries.is_empty() {
        return Err(MappingError::Invalid(format!(
            "no row could be read; the first reason was: {}",
            out.skipped
                .first()
                .map_or("the table has no rows", |s| s.reason.as_str())
        )));
    }
    Ok(out)
}
