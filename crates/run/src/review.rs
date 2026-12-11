//! A model's proposal for how to read a table the software has not seen
//! (`D-082`, `OQ-39`).
//!
//! The model is shown the table's profile and, when the person allows it, a
//! few rows. It answers with which column is which and what the table itself
//! says about the experiment. That answer is a **draft**: [`check`] keeps
//! only what can be found in the table, a person edits and approves the
//! mapping, and the rows are then read by [`crate::table::apply`], which the
//! model never touches. The model writes no value a run reads (invariant 5).

use dr_core::evidence::Measurand;
use dr_core::tissue::Tissue;
use dr_sources::anthropic::ModelError;
use dr_sources::reader::ReaderModel;
use dr_sources::reader::cli::{self, ToolQuestion};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::table::{ColumnKind, EffectUnit, GeneNaming, Table, TableProfile};

/// How many rows a model is shown at most.
pub const SAMPLE_ROWS: usize = 20;

/// How much of the table leaves this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sharing {
    /// Column names, types, counts, example values and the first
    /// [`SAMPLE_ROWS`] rows.
    SampleRows,
    /// Column names, types and counts. No cell value. For a file that may
    /// hold patient information.
    NamesOnly,
}

pub const SYSTEM: &str = "You are shown a description of a data table. Decide whether it can be read as compound measurements: one row per compound and gene, with a number saying by how much the compound changed that gene.\n\
\n\
Rules.\n\
1. Name columns exactly as they are written in the description. Use an empty string when no column fits.\n\
2. The effect column must hold a fold change (treated over control) or its log2. A z-score, rank, p-value, FDR, enrichment score, viability or raw count is not a fold change: answer effect_unit \"not_a_fold_change\" and say what the column is in `reason`.\n\
3. padj_column is the column of adjusted p-values or FDR for that effect, or empty.\n\
4. measurand, cell_model, tissues, dose and timepoint describe the experiment. State one only when the description itself shows it. The matching `_basis` field must then hold ONLY a short piece of the description copied character for character, such as a column name or a cell value, with no explanation, no quotation marks and no words of your own: for a cell line shown as HepG2 the basis is HepG2; for a column named log2FC (RNA-seq) the basis is log2FC (RNA-seq). A basis that is not found verbatim in the description is discarded along with its field. If the description does not show it, or it differs from row to row, leave it empty (measurand \"not_stated\", tissues []). Never use outside knowledge of a dataset, and never guess.\n\
5. Set fits to false when the table is not compound measurements, and say why in `reason`.\n\
6. `reason` is one or two plain sentences for the person who supplied the file.";

fn tissue_slug(t: Tissue) -> String {
    serde_json::to_value(t)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// The answer's shape. Every property is required and none is nullable, so
/// both signed-in tools accept it.
pub fn schema() -> serde_json::Value {
    let text = json!({ "type": "string" });
    let tissues: Vec<String> = Tissue::ALL.iter().map(|t| tissue_slug(*t)).collect();
    let props = json!({
        "fits": { "type": "boolean" },
        "reason": text,
        "compound_column": text,
        "gene_column": text,
        "gene_naming": { "type": "string", "enum": ["symbol", "ncbi_gene_id"] },
        "effect_column": text,
        "effect_unit": { "type": "string", "enum": ["log2_fold_change", "fold_change", "not_a_fold_change"] },
        "padj_column": text,
        "measurand": { "type": "string", "enum": ["transcript", "protein", "transcript_and_protein", "activity", "not_stated"] },
        "measurand_basis": text,
        "cell_model": text,
        "cell_model_basis": text,
        "tissues": { "type": "array", "items": { "type": "string", "enum": tissues } },
        "tissues_basis": text,
        "dose": text,
        "dose_basis": text,
        "timepoint": text,
        "timepoint_basis": text,
    });
    let required: Vec<&String> = props.as_object().expect("an object").keys().collect();
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": required,
        "properties": props,
    })
}

/// Exactly what the model is shown. The file's name and path are never part
/// of it.
pub fn message(table: &Table, profile: &TableProfile, sharing: Sharing) -> String {
    let mut out = format!(
        "A table with {} rows and {} columns.\n\nColumns:\n",
        profile.rows,
        profile.columns.len()
    );
    for c in &profile.columns {
        let kind = match c.kind {
            ColumnKind::Number => "numbers",
            ColumnKind::Text => "text",
            ColumnKind::Mixed => "numbers and text",
            ColumnKind::Empty => "empty",
        };
        out.push_str(&format!(
            "- {:?}: {kind}, {} filled, {} distinct",
            c.name, c.filled, c.distinct
        ));
        if sharing == Sharing::SampleRows {
            if let Some((lo, hi)) = c.range {
                out.push_str(&format!(", from {lo} to {hi}"));
            }
            if !c.examples.is_empty() {
                out.push_str(&format!(", for example {}", c.examples.join(" | ")));
            }
        }
        out.push('\n');
    }
    match sharing {
        Sharing::SampleRows => {
            out.push_str(&format!(
                "\nThe first {} rows, tab-separated, under the header:\n{}\n",
                table.rows.len().min(SAMPLE_ROWS),
                table.columns.join("\t")
            ));
            for row in table.rows.iter().take(SAMPLE_ROWS) {
                out.push_str(&row.join("\t"));
                out.push('\n');
            }
        }
        Sharing::NamesOnly => out.push_str(
            "\nNo cell value is shown. Answer from the column names alone, and leave the experiment fields empty unless a column name shows them.\n",
        ),
    }
    out
}

/// Why `table` may not be shared this way, when it may not.
///
/// Names-only sharing sends the first row as the column names. A first row
/// that holds a number is a row of data in a file with no header, and sending
/// it would send cell values under a promise that none is sent.
pub fn refusal(table: &Table, sharing: Sharing) -> Option<String> {
    if sharing != Sharing::NamesOnly {
        return None;
    }
    let data = table
        .columns
        .iter()
        .find(|c| c.trim().parse::<f64>().is_ok())?;
    Some(format!(
        "the first row holds {data:?}, so it looks like a row of data and not column names. \
         Sharing names only would send that row. Give the file a header row first"
    ))
}

/// The pieces of the table a model was shown: every column name, and with
/// [`Sharing::SampleRows`] the example values and the cells of the sampled
/// rows. A basis has to be found in one of these, so the wording around them
/// in [`message`] cannot stand in for the table.
fn shown_pieces<'a>(table: &'a Table, profile: &'a TableProfile, sharing: Sharing) -> Vec<&'a str> {
    let mut pieces: Vec<&str> = table.columns.iter().map(String::as_str).collect();
    if sharing == Sharing::SampleRows {
        pieces.extend(
            profile
                .columns
                .iter()
                .flat_map(|c| c.examples.iter().map(String::as_str)),
        );
        pieces.extend(
            table
                .rows
                .iter()
                .take(SAMPLE_ROWS)
                .flat_map(|r| r.iter().map(String::as_str)),
        );
    }
    pieces
}

/// A basis shorter than this must be a whole column name or cell.
const SHORT_BASIS: usize = 3;

/// The model's answer, as it wrote it. Not trusted; see [`check`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawProposal {
    pub fits: bool,
    pub reason: String,
    pub compound_column: String,
    pub gene_column: String,
    pub gene_naming: String,
    pub effect_column: String,
    pub effect_unit: String,
    pub padj_column: String,
    pub measurand: String,
    pub measurand_basis: String,
    pub cell_model: String,
    pub cell_model_basis: String,
    pub tissues: Vec<String>,
    pub tissues_basis: String,
    pub dose: String,
    pub dose_basis: String,
    pub timepoint: String,
    pub timepoint_basis: String,
}

/// A stated fact about the experiment and the text of the table it rests on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stated<T> {
    pub value: T,
    /// Text found, character for character, in what the model was shown.
    pub basis: String,
}

/// What survives of a proposal once it is checked against the table.
///
/// Every column is an index into the table; every experiment field carries
/// the text of the table it rests on. Anything else the model said is in
/// `dropped`, with the reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    pub reader: String,
    pub sharing: Sharing,
    pub fits: bool,
    pub reason: String,
    pub compound: Option<usize>,
    pub gene: Option<usize>,
    pub gene_naming: Option<GeneNaming>,
    pub effect: Option<usize>,
    pub effect_unit: Option<EffectUnit>,
    pub padj: Option<usize>,
    pub measurand: Option<Stated<Measurand>>,
    pub cell_model: Option<Stated<String>>,
    pub tissues: Option<Stated<Vec<Tissue>>>,
    pub dose: Option<Stated<String>>,
    pub timepoint: Option<Stated<String>>,
    /// What the model proposed that was not kept, and why.
    pub dropped: Vec<String>,
}

/// Keep what the table bears out.
///
/// `shown` is the message the model was given. A column must be one of the
/// table's. An experiment field must come with text that is in `shown`; a
/// claim with no such text is the model's own knowledge or a guess, and
/// neither belongs in a mapping.
pub fn check(
    raw: RawProposal,
    table: &Table,
    profile: &TableProfile,
    reader: &ReaderModel,
    sharing: Sharing,
) -> Proposal {
    let dropped = std::cell::RefCell::new(Vec::new());
    let pieces = shown_pieces(table, profile, sharing);
    let column = |name: &str, what: &str| -> Option<usize> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let found = table.columns.iter().position(|c| c == name);
        if found.is_none() {
            dropped.borrow_mut().push(format!(
                "{what} column {name:?}: the table has no column with that name"
            ));
        }
        found
    };
    let compound = column(&raw.compound_column, "compound");
    let gene = column(&raw.gene_column, "gene");
    let mut effect = column(&raw.effect_column, "fold-change");
    let mut padj = column(&raw.padj_column, "adjusted p-value");
    // `Mixed` is allowed: real tables write NA in some cells, and those
    // rows are skipped and reported when the table is read.
    let is_number = |i: usize| {
        profile
            .columns
            .get(i)
            .is_some_and(|c| matches!(c.kind, ColumnKind::Number | ColumnKind::Mixed))
    };
    if let Some(i) = effect
        && !is_number(i)
    {
        effect = None;
        dropped.borrow_mut().push(format!(
            "fold-change column {:?}: it holds no numbers",
            table.columns[i]
        ));
    }
    if let Some(i) = padj
        && !is_number(i)
    {
        padj = None;
        dropped.borrow_mut().push(format!(
            "adjusted p-value column {:?}: it holds no numbers",
            table.columns[i]
        ));
    }
    // One column cannot be two things. The later claim is the one dropped.
    let mut taken: Vec<usize> = Vec::new();
    let mut once = |slot: Option<usize>, what: &str| -> Option<usize> {
        let i = slot?;
        if taken.contains(&i) {
            dropped.borrow_mut().push(format!(
                "{what} column {:?}: already named for something else",
                table.columns[i]
            ));
            None
        } else {
            taken.push(i);
            Some(i)
        }
    };
    let compound = once(compound, "compound");
    let gene = once(gene, "gene");
    let mut effect = once(effect, "fold-change");
    let padj = once(padj, "adjusted p-value");

    let effect_unit = match raw.effect_unit.as_str() {
        "log2_fold_change" => Some(EffectUnit::Log2FoldChange),
        "fold_change" => Some(EffectUnit::FoldChange),
        other => {
            if effect.take().is_some() {
                dropped.borrow_mut().push(if other == "not_a_fold_change" {
                    format!(
                        "fold-change column {:?}: the model says it is not a fold change",
                        raw.effect_column.trim()
                    )
                } else {
                    format!(
                        "fold-change column {:?}: unit {other:?} is not one this software reads",
                        raw.effect_column.trim()
                    )
                });
            }
            None
        }
    };
    let gene_naming = match (gene, raw.gene_naming.as_str()) {
        (None, _) => None,
        (Some(_), "symbol") => Some(GeneNaming::Symbol),
        (Some(_), "ncbi_gene_id") => Some(GeneNaming::NcbiGeneId),
        (Some(_), other) => {
            dropped
                .borrow_mut()
                .push(format!("gene naming {other:?}: not symbol or NCBI gene id"));
            None
        }
    };

    let based = |what: &str, basis: &str| -> Option<String> {
        let basis = basis.trim();
        if basis.is_empty() {
            dropped.borrow_mut().push(format!(
                "{what}: the model gave no text from the table for it"
            ));
            None
        } else if !pieces
            .iter()
            .any(|p| *p == basis || (basis.chars().count() >= SHORT_BASIS && p.contains(basis)))
        {
            dropped.borrow_mut().push(format!(
                "{what}: the text it rests on, {basis:?}, is not a column name or a cell the model was shown"
            ));
            None
        } else {
            Some(basis.to_string())
        }
    };
    let measurand = match raw.measurand.as_str() {
        "transcript" => Some(Measurand::Transcript),
        "protein" => Some(Measurand::Protein),
        "transcript_and_protein" => Some(Measurand::TranscriptAndProtein),
        "activity" => Some(Measurand::Activity),
        _ => None,
    }
    .and_then(|value| {
        based("what was measured", &raw.measurand_basis).map(|basis| Stated { value, basis })
    });
    let text = |what: &str, value: &str, basis: &str| -> Option<Stated<String>> {
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        // With names only, no cell was shown: a value can only have come
        // from a column name, so it has to be written in one. A column
        // merely called "cells" does not say which cells.
        if sharing == Sharing::NamesOnly && !table.columns.iter().any(|c| c.contains(value)) {
            dropped.borrow_mut().push(format!(
                "{what}: {value:?} is in no column name, and no cell was shown"
            ));
            return None;
        }
        based(what, basis).map(|basis| Stated {
            value: value.to_string(),
            basis,
        })
    };
    let cell_model = text(
        "cells or tissue measured",
        &raw.cell_model,
        &raw.cell_model_basis,
    );
    let dose = text("dose", &raw.dose, &raw.dose_basis);
    let timepoint = text("timepoint", &raw.timepoint, &raw.timepoint_basis);
    let tissues = {
        let mut named = Vec::new();
        for slug in &raw.tissues {
            match Tissue::ALL.iter().find(|t| &tissue_slug(**t) == slug) {
                Some(t) if !named.contains(t) => named.push(*t),
                Some(_) => {}
                None => dropped
                    .borrow_mut()
                    .push(format!("tissue {slug:?}: not a tissue category")),
            }
        }
        if named.is_empty() {
            None
        } else {
            based("tissue", &raw.tissues_basis).map(|basis| Stated {
                value: named,
                basis,
            })
        }
    };

    Proposal {
        reader: reader.to_string(),
        sharing,
        fits: raw.fits,
        reason: raw.reason.trim().to_string(),
        compound,
        gene,
        gene_naming,
        effect,
        effect_unit,
        padj,
        measurand,
        cell_model,
        tissues,
        dose,
        timepoint,
        dropped: dropped.into_inner(),
    }
}

/// Ask `reader`'s signed-in tool how to read `table`, and check the answer.
pub async fn propose(
    reader: &ReaderModel,
    table: &Table,
    profile: &TableProfile,
    sharing: Sharing,
) -> Result<Proposal, ModelError> {
    propose_with(reader, table, profile, sharing, cli::find(reader.provider)).await
}

/// [`propose`] with the tool at `bin`, or none installed.
pub async fn propose_with(
    reader: &ReaderModel,
    table: &Table,
    profile: &TableProfile,
    sharing: Sharing,
    bin: Option<std::path::PathBuf>,
) -> Result<Proposal, ModelError> {
    if let Some(why) = refusal(table, sharing) {
        return Err(ModelError::ToolUnavailable {
            provider: reader.provider.label().to_string(),
            why,
        });
    }
    let shown = message(table, profile, sharing);
    let answer = cli::ask_with(
        reader,
        &ToolQuestion {
            system: SYSTEM,
            schema: schema(),
            user: &shown,
            image: None,
        },
        bin,
    )
    .await?;
    let raw: RawProposal = serde_json::from_value(answer).map_err(|e| ModelError::Unparseable {
        reason: format!("the proposal does not have the expected fields: {e}"),
    })?;
    Ok(check(raw, table, profile, reader, sharing))
}
