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
//! The same reading answers a second question (`D-092`): by how much a
//! compound changed the product of one of the genes the run is asking about.
//! Those are [`crate::Amount`]s, kept only where their quote is in the text
//! or legend shown, and `dr_layer2::extract::verify` decides what an amount
//! may become.
//!
//! The model's answer is cached under the whole question, so one piece asked
//! about twice in a day is read once. The checked reading is also stored on
//! the paper's page with the reader and the time.

use crate::{
    Amount, CompoundColumn, Content, Effect, Finding, Located, PaperPage, Piece, PieceKind,
    Reading, Topic,
};
use chrono::Utc;
use dr_sources::anthropic::ModelError;
use dr_sources::anthropic::{MagnitudeKind, ProposedDirection, ProposedMeasurand};
use dr_sources::http::Fetcher;
use dr_sources::pmc_oa;
use dr_sources::reader::ReaderModel;
use dr_sources::reader::cli::{self, QuestionImage, ToolQuestion};
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;

/// What a cached answer is filed under, after the provider's name.
pub const PURPOSE: &str = "literature-reading";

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

An empty findings list is a correct and common answer. Do not infer a result the piece does not show.

Separately, list in amounts every place where the piece states, as this article's own measured result, by how much a compound changed the product of one of the genes listed under "Genes whose amounts are wanted". An amount may also be a finding; list it in both. When no genes are listed, or the piece is a table's rows, amounts is empty. Seven rules decide almost every case.

1. Name the roles before you read the number. The agent is what was administered or applied; the measured entity is what was read out. "AngII increased muscle triglyceride by 78%" has a gene's product as the agent and no gene product measured.
2. The number must belong to this agent. Text often applies two agents, or reports a magnitude for one and its reversal by another.
3. A magnitude is not always an effect size. A residual level ("restored to 83% of control") says where something ended, not how far it moved. A dose, a concentration, an n, a p-value, a dispersion statistic, a time and a percentage of subjects are not effect sizes.
4. The measured entity must be the gene's own product: its transcript, its protein, a reporter driven by its promoter, or its catalytic activity. A muscle mass, a current amplitude, a cell count, a tumour volume and a metabolite level are not, however tightly the article links them.
5. The agent must be a compound. A vehicle or scrambled-siRNA control, a knockout or knockdown, a receptor-class stimulation, a diet and a disease model are not compounds.
6. State the measurand from what the text says was measured, never from a nearby word. When the text does not say, answer unspecified.
7. system is where the measurement was made: the cell line, primary cell, tissue or organism. condition is which experiment produced this number: dose or concentration, duration, and the molecular form or panel where the text distinguishes them. Leave condition "" when none is stated. When the text does not say where the measurement was made, do not list the amount.

For each amount give:
- agent: the compound, as the piece writes it.
- agent_is_a_compound: false when rule 5 says it is not.
- gene: the listed gene whose product was measured, written exactly as the list writes it. A paper may call it by its full name or an older symbol.
- measured_entity: what was read out, as the piece writes it.
- measured_entity_is_the_gene_product: false when rule 4 says it is not.
- magnitude: the number alone, as printed. magnitude_kind: fold, percent_change, residual_level or not_a_magnitude_of_change.
- direction: increase, decrease, no_change or not_stated.
- measurand: transcript, protein, transcript_and_protein, promoter_reporter, activity, not_a_gene_product or unspecified.
- system and condition, by rule 7.
- quote: one span copied character for character from the text or legend shown, long enough to hold the agent, the measured entity and the number. Do not paraphrase, correct typography or join text across an ellipsis.

One sentence can state several amounts: two doses, or transcript and protein. List each. An empty amounts list is the right answer for most pieces."#;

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
        "required": ["describes", "compound_column", "result_columns", "findings", "amounts"],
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
            },
            "amounts": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["agent", "agent_is_a_compound", "gene", "measured_entity",
                                 "measured_entity_is_the_gene_product", "magnitude",
                                 "magnitude_kind", "direction", "measurand", "system",
                                 "condition", "quote"],
                    "properties": {
                        "agent": { "type": "string" },
                        "agent_is_a_compound": { "type": "boolean" },
                        "gene": { "type": "string" },
                        "measured_entity": { "type": "string" },
                        "measured_entity_is_the_gene_product": { "type": "boolean" },
                        "magnitude": { "type": ["number", "null"] },
                        "magnitude_kind": { "type": "string",
                            "enum": ["fold", "percent_change", "residual_level",
                                     "not_a_magnitude_of_change", "none"] },
                        "direction": { "type": "string",
                            "enum": ["increase", "decrease", "no_change", "not_stated"] },
                        "measurand": { "type": "string",
                            "enum": ["transcript", "protein", "transcript_and_protein",
                                     "promoter_reporter", "activity", "not_a_gene_product",
                                     "unspecified"] },
                        "system": { "type": "string" },
                        "condition": { "type": "string" },
                        "quote": { "type": "string" }
                    }
                }
            }
        }
    })
}

/// What decides this reader's answers apart from the piece: the model, the
/// instructions and the answer's shape. A trust score taken under one
/// fingerprint says nothing about another (`D-081`).
pub fn fingerprint(reader: &ReaderModel) -> String {
    // A model on this computer also has weights, an engine build, a window
    // and a thinking cap, and a score under one set says nothing of another.
    let settings = reader
        .local_settings()
        .map_or(String::new(), |s| format!("\n{s}"));
    dr_sources::figures::sha256_hex(
        format!("{reader}\n{}\n{}{settings}", system(), schema()).as_bytes(),
    )
}

/// An amount as the model returns it, before any check.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RawAmount {
    pub agent: String,
    pub agent_is_a_compound: bool,
    pub gene: String,
    pub measured_entity: String,
    pub measured_entity_is_the_gene_product: bool,
    pub magnitude: Option<serde_json::Number>,
    pub magnitude_kind: MagnitudeKind,
    pub direction: ProposedDirection,
    pub measurand: ProposedMeasurand,
    pub system: String,
    pub condition: String,
    pub quote: String,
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
    #[serde(default)]
    pub amounts: Vec<RawAmount>,
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text a quote may come from: a text piece's text, or the legend or
/// caption of a figure or table.
pub fn quotable(piece: &Piece) -> &str {
    match &piece.content {
        Content::Text { text } => text,
        _ => &piece.caption,
    }
}

/// What the model is shown for `piece`, as text. The image, if any, travels
/// beside it. `genes` are the genes whose amounts are wanted; with none, no
/// amount is asked for.
pub fn message(topic: &Topic, genes: &[String], page: &PaperPage, piece: &Piece) -> String {
    let mut out = format!("Gene: {}", topic.gene);
    let others: Vec<&str> = topic.names.iter().skip(1).map(String::as_str).collect();
    if !others.is_empty() {
        out.push_str(&format!(" (also written: {})", others.join(", ")));
    }
    if let Some(d) = &topic.disease {
        out.push_str(&format!("\nDisease: {d}"));
    }
    if !genes.is_empty() {
        out.push_str(&format!(
            "\nGenes whose amounts are wanted: {}",
            genes.join(", ")
        ));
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

/// Keep an amount only when it names one of the genes asked about and its
/// quote and its agent are in the text or legend shown.
fn check_amounts(
    raw: Vec<RawAmount>,
    piece: &Piece,
    genes: &[String],
    dropped: &mut Vec<String>,
) -> Vec<Amount> {
    let shown = squash(quotable(piece));
    let mut kept = Vec::new();
    for a in raw {
        let (agent, quote) = (squash(&a.agent), squash(&a.quote));
        let gene = genes
            .iter()
            .find(|g| g.trim().eq_ignore_ascii_case(a.gene.trim()));
        let refused = if matches!(piece.content, Content::Grid { .. }) {
            Some("an amount is not read from a table's rows".to_string())
        } else if agent.is_empty() {
            Some("an amount naming no agent".to_string())
        } else if gene.is_none() {
            Some(format!(
                "its gene {:?} is not one that was asked about",
                a.gene
            ))
        } else if quote.len() < SHORTEST_QUOTE || !shown.contains(&quote) {
            Some(format!("its quote {quote:?} is not in the text shown"))
        } else if !shown.to_lowercase().contains(&agent.to_lowercase()) {
            Some("the text shown does not name its agent".to_string())
        } else {
            None
        };
        match (refused, gene) {
            (None, Some(gene)) => kept.push(Amount {
                agent,
                agent_is_a_compound: a.agent_is_a_compound,
                gene: gene.clone(),
                measured_entity: squash(&a.measured_entity),
                measured_entity_is_the_gene_product: a.measured_entity_is_the_gene_product,
                magnitude: a.magnitude,
                magnitude_kind: a.magnitude_kind,
                direction: a.direction,
                measurand: a.measurand,
                system: squash(&a.system),
                condition: squash(&a.condition),
                quote,
            }),
            (why, _) => dropped.push(format!(
                "amount for {}: {}",
                if agent.is_empty() { "?" } else { &agent },
                why.unwrap_or_default()
            )),
        }
    }
    kept
}

/// Keep what `raw` says only where `piece` bears it out. `genes` are the
/// genes whose amounts were asked for.
pub fn check(
    mut raw: RawReading,
    piece: &Piece,
    genes: &[String],
    reader: &ReaderModel,
) -> Reading {
    let mut dropped = Vec::new();
    let amounts = check_amounts(std::mem::take(&mut raw.amounts), piece, genes, &mut dropped);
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
        amounts,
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

/// Ask `reader`'s signed-in tool to read piece `index` of `page` and check
/// the answer. `bin` is the tool, or `None` when it is not installed; an
/// answer already cached today is served without it. `genes` are the genes
/// whose amounts are wanted. With `as_of`, only an answer cached on that
/// date is used and the tool is not run.
#[allow(clippy::too_many_arguments)]
pub async fn ask(
    fetcher: &Fetcher,
    reader: &ReaderModel,
    bin: Option<PathBuf>,
    topic: &Topic,
    genes: &[String],
    page: &PaperPage,
    index: usize,
    as_of: Option<chrono::NaiveDate>,
) -> Result<Reading, ModelError> {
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
    let shown = message(topic, genes, page, piece);
    let instructions = system();
    let (answer, _) = cli::ask_cached_as_of(
        fetcher,
        reader,
        &ToolQuestion {
            system: &instructions,
            schema: schema(),
            user: &shown,
            image: image
                .as_ref()
                .map(|(mime, bytes)| QuestionImage { mime, bytes }),
        },
        PURPOSE,
        bin,
        as_of,
        &|answer| shaped(answer).map(|_| ()),
    )
    .await?;
    let raw = shaped(&answer).map_err(|reason| ModelError::Unparseable { reason })?;
    Ok(check(raw, piece, genes, reader))
}

/// The answer as a reading, or why it is not one.
fn shaped(answer: &serde_json::Value) -> Result<RawReading, String> {
    RawReading::deserialize(answer)
        .map_err(|e| format!("the reading does not have the expected fields: {e}"))
}

/// [`ask`], with the checked reading stored on the piece.
pub async fn read_piece(
    fetcher: &Fetcher,
    reader: &ReaderModel,
    bin: Option<PathBuf>,
    topic: &Topic,
    genes: &[String],
    page: &mut PaperPage,
    index: usize,
) -> Result<(), ModelError> {
    let reading = ask(fetcher, reader, bin, topic, genes, page, index, None).await?;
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
