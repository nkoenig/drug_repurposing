//! Having a signed-in model read one piece of a paper, and checking what it
//! returns against that piece.
//!
//! The model is shown the topic and one piece: a run of text, a table's
//! columns and first rows, or a figure's legend with its image. It returns
//! interventions and their results. [`check`] keeps a finding only when what
//! the model quoted is in what it was shown, and says per finding what was
//! checked ([`crate::Located`]). A finding read off an image with nothing
//! quoted cannot be checked, and is kept and labelled so.
//!
//! Nothing here is cached under the provenance cache: a reading is stored on
//! the paper's page with the reader and the time, and reading again replaces
//! it.

use crate::{
    CompoundColumn, Content, Effect, Finding, Located, PaperPage, Piece, PieceKind, Reading, Topic,
};
use chrono::Utc;
use dr_sources::anthropic::ModelError;
use dr_sources::http::Fetcher;
use dr_sources::pmc_oa;
use dr_sources::reader::ReaderModel;
use dr_sources::reader::cli::{self, QuestionImage, ToolQuestion};
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;

/// Table rows shown to the model.
pub const SHOWN_ROWS: usize = 40;

/// The shortest quote that can place a finding in running text. Shorter and
/// a quote such as "the" would be found anywhere.
pub const SHORTEST_QUOTE: usize = 12;

const SYSTEM: &str = r#"You read one piece of one biomedical article for a research team surveying the literature on a gene and the disease it causes. The piece is a run of the article's text, one table (its column names and first rows), or one figure (its legend, with the image).

List every result in the piece where this article itself tested an intervention on the gene, on a model of its disease, or on patients with it. An intervention is anything given or done to change the outcome: a compound, a gene or protein therapy, a diet, a device. A knockout or mutation that creates the disease model is not an intervention. A result another paper reported, which this one only cites, is not listed.

For each result give:
- intervention: its name exactly as the piece writes it.
- intervention_is_a_compound: true for a drug or other small molecule or biologic given as a treatment.
- system: the cells, animals or patients it was tested in, as the piece says.
- readout: what was measured.
- effect: improved, worsened, no_effect, changed (it moved, and the piece does not say whether that is better) or not_stated.
- in_a_disease_model: true only when the system tested carries the disease named above: cells from a patient with it, or cells or animals lacking or mutated in the gene. False for healthy cells, for another disease, and when the piece does not say.
- tissue: the tissue the system tested is, as one of: {TISSUES}; or not_stated when it is none of these or the piece does not say. A neuron, organoid or brain slice is brain.
- value: the result as printed, with its unit ("64% recovery", "2.1-fold"), or "" when none is printed.
- quote: words copied exactly from what you were shown that state the result. For a table, the exact text of the cell that names the intervention. For a figure, words from the legend; "" when the result is visible only in the image.
- where: for a figure, the panel; for a table, the row as numbered; otherwise "".

For a table also give compound_column, the exact name of the column that names the compounds or interventions, and result_columns, the exact names of the columns that hold what was measured for each. Give "" and an empty list when the table has no such column, and for a piece that is not a table. For a table's results, leave value "": the program takes it from the result columns of the row you quote. When a table has more rows than you were shown, it is a screen or a list: name its columns, say in describes what it holds, and list no row as a result.

describes: one sentence on what the piece shows.

An empty findings list is a correct and common answer. Do not infer a result the piece does not show."#;

/// The tissue terms the model may answer with.
pub fn tissue_terms() -> Vec<&'static str> {
    let mut terms: Vec<&str> = dr_core::tissue::Tissue::ALL
        .iter()
        .map(|t| t.label())
        .collect();
    terms.push("not_stated");
    terms
}

/// The instructions the model is given.
pub fn system() -> String {
    SYSTEM.replace(
        "{TISSUES}",
        &tissue_terms()[..dr_core::tissue::Tissue::ALL.len()].join(", "),
    )
}

pub fn schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["describes", "compound_column", "result_columns", "findings"],
        "properties": {
            "describes": { "type": "string" },
            "compound_column": { "type": "string" },
            "result_columns": { "type": "array", "items": { "type": "string" } },
            "findings": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["intervention", "intervention_is_a_compound", "system",
                                 "readout", "effect", "in_a_disease_model", "tissue",
                                 "value", "quote", "where"],
                    "properties": {
                        "intervention": { "type": "string" },
                        "intervention_is_a_compound": { "type": "boolean" },
                        "system": { "type": "string" },
                        "readout": { "type": "string" },
                        "in_a_disease_model": { "type": "boolean" },
                        "tissue": { "type": "string", "enum": tissue_terms() },
                        "effect": { "type": "string",
                            "enum": ["improved", "worsened", "no_effect", "changed", "not_stated"] },
                        "value": { "type": "string" },
                        "quote": { "type": "string" },
                        "where": { "type": "string" }
                    }
                }
            }
        }
    })
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RawFinding {
    pub intervention: String,
    pub intervention_is_a_compound: bool,
    pub system: String,
    pub readout: String,
    pub effect: Effect,
    #[serde(default)]
    pub in_a_disease_model: bool,
    #[serde(default)]
    pub tissue: String,
    pub value: String,
    pub quote: String,
    #[serde(rename = "where")]
    pub place: String,
}

/// What the model returns, before any check.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RawReading {
    pub describes: String,
    pub compound_column: String,
    pub result_columns: Vec<String>,
    pub findings: Vec<RawFinding>,
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the model is shown for `piece`, as text. The image, if any, travels
/// beside it.
pub fn message(topic: &Topic, page: &PaperPage, piece: &Piece) -> String {
    let mut out = format!("Gene: {}", topic.gene);
    let others: Vec<&str> = topic.names.iter().skip(1).map(String::as_str).collect();
    if !others.is_empty() {
        out.push_str(&format!(" (also written: {})", others.join(", ")));
    }
    if let Some(d) = &topic.disease {
        out.push_str(&format!("\nDisease: {d}"));
    }
    out.push_str(&format!("\nArticle: {}", page.title));
    out.push_str(&format!(
        "\n\nPiece: {} ({})",
        piece.label,
        piece.kind.label()
    ));
    match &piece.content {
        Content::Text { text } => out.push_str(&format!("\n\n{text}")),
        Content::Image { .. } => {
            out.push_str(&format!(
                "\n\nLegend:\n{}\n\nThe image is attached.",
                piece.caption
            ));
        }
        Content::Grid {
            columns,
            rows,
            total_rows,
        } => {
            if !piece.caption.is_empty() {
                out.push_str(&format!("\nCaption: {}", piece.caption));
            }
            let shown = rows.len().min(SHOWN_ROWS);
            out.push_str(&format!(
                "\nRows shown: {shown} of {total_rows}. Cells are separated by \" | \".\n\ncolumns: {}",
                columns.join(" | ")
            ));
            for (i, row) in rows.iter().take(SHOWN_ROWS).enumerate() {
                out.push_str(&format!("\nrow {}: {}", i + 1, row.join(" | ")));
            }
        }
    }
    out
}

/// Keep what `raw` says only where `piece` bears it out.
pub fn check(raw: RawReading, piece: &Piece, reader: &ReaderModel) -> Reading {
    let mut dropped = Vec::new();
    let mut findings = Vec::new();
    let caption = squash(&piece.caption);
    // The result columns the table really has, by position.
    let mut result_columns: Vec<(usize, String)> = Vec::new();
    if let Content::Grid { columns, .. } = &piece.content {
        for named in raw.result_columns.iter().map(|c| squash(c)) {
            match columns.iter().position(|c| squash(c) == named) {
                Some(at) if !result_columns.iter().any(|(have, _)| *have == at) => {
                    result_columns.push((at, named));
                }
                Some(_) => {}
                None => dropped.push(format!(
                    "result column {named:?}: the table has no such column"
                )),
            }
        }
    }
    for f in raw.findings {
        let intervention = squash(&f.intervention);
        let quote = squash(&f.quote);
        if intervention.is_empty() {
            dropped.push("a result naming no intervention".to_string());
            continue;
        }
        let quoted_in = |shown: &str| quote.len() >= SHORTEST_QUOTE && shown.contains(&quote);
        let mut table_value: Option<String> = None;
        let located = match &piece.content {
            Content::Text { text } => {
                let shown = squash(text);
                if !quoted_in(&shown) {
                    Err(format!("its quote {quote:?} is not in the text shown"))
                } else if !shown.to_lowercase().contains(&intervention.to_lowercase()) {
                    Err("the text shown does not name it".to_string())
                } else {
                    Ok(Located::Quote { quote })
                }
            }
            Content::Grid { rows, .. } => {
                let hit = rows
                    .iter()
                    .take(SHOWN_ROWS)
                    .position(|r| !quote.is_empty() && r.iter().any(|c| squash(c) == quote));
                match hit {
                    Some(i) => {
                        // The value is the table's own, never the model's
                        // rendering of it.
                        table_value = Some(
                            result_columns
                                .iter()
                                .filter_map(|(at, name)| {
                                    let cell = squash(rows[i].get(*at)?);
                                    (!cell.is_empty()).then(|| format!("{name} = {cell}"))
                                })
                                .collect::<Vec<_>>()
                                .join("; "),
                        );
                        Ok(Located::TableRow {
                            row: i + 1,
                            cell: quote,
                        })
                    }
                    None if quoted_in(&caption) => Ok(Located::Quote { quote }),
                    None => Err(format!("no cell shown is exactly {quote:?}")),
                }
            }
            Content::Image { .. } => {
                if quote.is_empty() {
                    Ok(Located::ImageOnly {
                        panel: squash(&f.place),
                    })
                } else if quoted_in(&caption) {
                    Ok(Located::Quote { quote })
                } else {
                    Err(format!("its quote {quote:?} is not in the legend"))
                }
            }
        };
        match located {
            Ok(located) => findings.push(Finding {
                intervention,
                is_compound: f.intervention_is_a_compound,
                system: squash(&f.system),
                readout: squash(&f.readout),
                effect: f.effect,
                value: table_value.unwrap_or_else(|| squash(&f.value)),
                located,
                in_a_disease_model: f.in_a_disease_model,
                // The model answers with one of the project's own category
                // names; anything else names no tissue.
                tissue: dr_core::tissue::Tissue::ALL
                    .into_iter()
                    .find(|t| t.label() == f.tissue.trim()),
            }),
            Err(why) => dropped.push(format!("{intervention}: {why}")),
        }
    }
    let named = squash(&raw.compound_column);
    let compound_column = match &piece.content {
        Content::Grid { columns, rows, .. } if !named.is_empty() => {
            match columns.iter().position(|c| squash(c) == named) {
                Some(at) => {
                    let mut seen: Vec<String> = rows
                        .iter()
                        .filter_map(|r| r.get(at))
                        .map(|c| squash(c).to_lowercase())
                        .filter(|c| !c.is_empty())
                        .collect();
                    seen.sort();
                    seen.dedup();
                    Some(CompoundColumn {
                        column: named,
                        distinct_names: seen.len(),
                    })
                }
                None => {
                    dropped.push(format!(
                        "compound column {named:?}: the table has no such column"
                    ));
                    None
                }
            }
        }
        _ => None,
    };
    Reading {
        reader: reader.to_string(),
        read_at: Utc::now(),
        describes: squash(&raw.describes),
        compound_column,
        result_columns: result_columns.into_iter().map(|(_, name)| name).collect(),
        findings,
        dropped,
    }
}

/// Why a piece is not sent to a model at all, or `None`.
pub fn refusal(piece: &Piece) -> Option<String> {
    match &piece.content {
        Content::Text { text } if text.trim().is_empty() => Some("it holds no text".into()),
        Content::Grid { rows, .. } if rows.is_empty() => Some("it holds no rows".into()),
        _ => None,
    }
}

/// Ask `reader`'s signed-in tool to read piece `index` of `page`, check the
/// answer and store it on the piece. `bin` is the tool, or `None` when it is
/// not installed.
pub async fn read_piece(
    fetcher: &Fetcher,
    reader: &ReaderModel,
    bin: Option<PathBuf>,
    topic: &Topic,
    page: &mut PaperPage,
    index: usize,
) -> Result<(), ModelError> {
    let unavailable = |why: String| ModelError::ToolUnavailable {
        provider: reader.provider.label().to_string(),
        why,
    };
    let piece = page
        .pieces
        .get(index)
        .ok_or_else(|| unavailable(format!("the paper has no piece {index}")))?;
    if let Some(why) = refusal(piece) {
        return Err(unavailable(why));
    }
    let image = match &piece.content {
        Content::Image { url, mime, .. } => {
            let stored = pmc_oa::file_as_of(fetcher, url, page.fetched_on).ok_or_else(|| {
                unavailable(format!(
                    "the image fetched on {} is no longer in the cache; fetch the paper again",
                    page.fetched_on
                ))
            })?;
            Some((mime.clone(), stored.bytes))
        }
        _ => None,
    };
    let shown = message(topic, page, piece);
    let instructions = system();
    let answer = cli::ask_with(
        reader,
        &ToolQuestion {
            system: &instructions,
            schema: schema(),
            user: &shown,
            image: image
                .as_ref()
                .map(|(mime, bytes)| QuestionImage { mime, bytes }),
        },
        bin,
    )
    .await?;
    let raw: RawReading = serde_json::from_value(answer).map_err(|e| ModelError::Unparseable {
        reason: format!("the reading does not have the expected fields: {e}"),
    })?;
    let reading = check(raw, piece, reader);
    page.pieces[index].reading = Some(reading);
    Ok(())
}

/// The pieces of `page` worth a model's time, in page order: every piece that
/// can be sent, except the abstract when the results text is there too.
pub fn readable(page: &PaperPage) -> Vec<usize> {
    let has_results = page
        .pieces
        .iter()
        .any(|p| p.kind == PieceKind::Text && p.label == crate::fetch::RESULTS_LABEL);
    page.pieces
        .iter()
        .enumerate()
        .filter(|(_, p)| refusal(p).is_none())
        .filter(|(_, p)| !(has_results && p.label == crate::fetch::ABSTRACT_LABEL))
        .map(|(i, _)| i)
        .collect()
}
