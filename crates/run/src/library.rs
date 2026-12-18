//! Data a run can be given, identified by what the file contains.
//!
//! A [`SourceRef`] names a file by the SHA-256 of its bytes and the
//! [`Format`] its contents were recognised as, so a run does not depend on
//! where a file is kept or what it is called. A [`Role`] is what the pipeline
//! does with a source; the list is closed, because each role feeds one typed
//! input and an unknown one could only be ignored.

use anyhow::{Context, Result, bail};
use dr_sources::ema::EmaRegister;
use dr_sources::l1000_cells::CellLineRegister;
use dr_sources::lincs::L1000Index;
use dr_sources::paralog_redundancy::ParalogRedundancyLibrary;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// What the pipeline does with a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Layer 1 dimension 7.
    ParalogScreen,
    /// Whether a compound approved outside the US is a drug (`D-056`).
    NonUsApprovals,
    /// Which L1000 cell lines are tumour lines (`D-067`).
    CellLineRegister,
    /// Which genes L1000 measures, and at what tier.
    L1000GeneIndex,
    /// Direct compound-on-gene measurements, which can fill Slot 2.
    CompoundMeasurements,
    /// The Layer 1 weight vector.
    Weights,
}

impl Role {
    pub const ALL: [Role; 6] = [
        Role::ParalogScreen,
        Role::NonUsApprovals,
        Role::CellLineRegister,
        Role::L1000GeneIndex,
        Role::CompoundMeasurements,
        Role::Weights,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ParalogScreen => "paralog screen",
            Self::NonUsApprovals => "non-US approvals",
            Self::CellLineRegister => "cell-line register",
            Self::L1000GeneIndex => "L1000 gene index",
            Self::CompoundMeasurements => "compound measurements",
            Self::Weights => "weights",
        }
    }

    /// What a run does with a source in this role.
    pub fn used_for(self) -> &'static str {
        match self {
            Self::ParalogScreen => {
                "Scores whether a paralog can stand in for the disease gene (dimension 7)."
            }
            Self::NonUsApprovals => {
                "Decides whether a compound approved outside the US counts as a drug."
            }
            Self::CellLineRegister => {
                "Says which L1000 cell lines are tumour lines, for tissue transfer."
            }
            Self::L1000GeneIndex => "Says how well L1000 measures each target gene.",
            Self::CompoundMeasurements => {
                "Measured compound effects on a gene, which can fill Slot 2."
            }
            Self::Weights => "The weights the paralog ranking is computed under.",
        }
    }

    /// What a run reports when it is given no source in this role.
    pub fn when_empty(self) -> &'static str {
        match self {
            Self::ParalogScreen => "Dimension 7 is unscored, so every composite interval is wider.",
            Self::NonUsApprovals => {
                "A drug approved only abroad stays unresolved, which is not evidence that it is unapproved."
            }
            Self::CellLineRegister => {
                "Cell lines are not loaded and no tissue transfer is weighed."
            }
            Self::L1000GeneIndex => "Every target is treated as not measured by L1000.",
            Self::CompoundMeasurements => "Slot 2 can be filled only from papers.",
            Self::Weights => "The designed weight vector is used and named in the report.",
        }
    }

    /// Whether a run may be given more than one source in this role.
    pub fn allows_many(self) -> bool {
        matches!(self, Self::CompoundMeasurements)
    }

    /// The `dr` flag that names one file in this role.
    pub fn flag(self) -> &'static str {
        match self {
            Self::ParalogScreen => "redundancy",
            Self::NonUsApprovals => "ema",
            Self::CellLineRegister => "l1000-cell-info",
            Self::L1000GeneIndex => "l1000-gene-info",
            Self::CompoundMeasurements => "screens",
            Self::Weights => "weights",
        }
    }
}

/// A file layout the pipeline can read, recognised from the file's contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// Flister et al. 2024 Table S2, as `pair gene_a gene_b context diff_z`.
    Flister2024,
    /// Dede et al. 2020 Additional file 3: `GENEA_GENEB` rows by cell line.
    Dede2020,
    /// The EMA medicines report workbook.
    EmaMedicinesReport,
    /// GEO `GSE92742_Broad_LINCS_cell_info`.
    GeoCellInfo,
    /// GEO `GSE92742_Broad_LINCS_gene_info`.
    GeoGeneInfo,
    /// A [`dr_layer2::signature::ScreenLibrary`] in YAML.
    ScreenLibrary,
    /// A [`dr_rank::WeightVector`] in JSON.
    WeightVector,
    /// A table in a layout of its own, read through the
    /// [`crate::table::Mapping`] the source carries.
    MappedTable,
}

impl Format {
    pub fn role(self) -> Role {
        match self {
            Self::Flister2024 | Self::Dede2020 => Role::ParalogScreen,
            Self::EmaMedicinesReport => Role::NonUsApprovals,
            Self::GeoCellInfo => Role::CellLineRegister,
            Self::GeoGeneInfo => Role::L1000GeneIndex,
            Self::ScreenLibrary | Self::MappedTable => Role::CompoundMeasurements,
            Self::WeightVector => Role::Weights,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Flister2024 => "Flister 2024 paralog screen",
            Self::Dede2020 => "Dede 2020 paralog screen",
            Self::EmaMedicinesReport => "EMA medicines report",
            Self::GeoCellInfo => "GEO L1000 cell-line table",
            Self::GeoGeneInfo => "GEO L1000 gene table",
            Self::ScreenLibrary => "compound measurement file",
            Self::WeightVector => "weight vector",
            Self::MappedTable => "table read through a mapping",
        }
    }
}

/// The SHA-256 of a file's bytes, in lower-case hex.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ContentHash(String);

impl ContentHash {
    pub fn of_bytes(bytes: &[u8]) -> Self {
        Self(
            Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        )
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first eight characters, for showing beside a name.
    pub fn short(&self) -> &str {
        &self.0[..self.0.len().min(8)]
    }
}

impl std::fmt::Display for ContentHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One file a run is given.
///
/// `sha256` and `format` are `None` on a spec that has not been loaded yet,
/// and on a run recorded before sources were hashed, where they were not
/// recorded (`D-023`). [`crate::Resolved::load`] fills both, and refuses a
/// file whose contents no longer match a hash the spec states.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceRef {
    pub role: Role,
    pub path: PathBuf,
    #[serde(default)]
    pub sha256: Option<ContentHash>,
    #[serde(default)]
    pub format: Option<Format>,
    /// How to read a table whose layout is its own. Recorded with the run,
    /// so a repeat reads the file the same way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mapping: Option<crate::table::Mapping>,
    /// Whether the data library had this source on trial when the run was
    /// given it, so the run's record says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_trial: bool,
}

impl SourceRef {
    /// A source named by its path alone, to be hashed when the run loads it.
    /// Measurements named this way came through no library entry a person
    /// cleared, so they are on trial.
    pub fn at(role: Role, path: impl Into<PathBuf>) -> Self {
        Self {
            role,
            path: path.into(),
            sha256: None,
            format: None,
            mapping: None,
            on_trial: role == Role::CompoundMeasurements,
        }
    }

    /// A table to be read as compound measurements through `mapping`.
    pub fn mapped(path: impl Into<PathBuf>, mapping: crate::table::Mapping) -> Self {
        Self {
            mapping: Some(mapping),
            ..Self::at(Role::CompoundMeasurements, path)
        }
    }
}

/// What a file was found to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inspection {
    pub sha256: ContentHash,
    pub format: Format,
    /// What it holds, in one line: "35,108 gene pairs".
    pub summary: String,
}

/// A file read into the input its format feeds.
pub enum Loaded {
    ParalogScreen(ParalogRedundancyLibrary),
    NonUsApprovals(EmaRegister),
    CellLineRegister(CellLineRegister),
    L1000GeneIndex(L1000Index),
    CompoundMeasurements(dr_layer2::signature::ScreenLibrary),
    Weights(dr_rank::WeightVector),
}

impl Loaded {
    fn summary(&self) -> String {
        match self {
            Self::ParalogScreen(l) => format!("{} gene pairs", l.len()),
            Self::NonUsApprovals(r) => format!("{} products", r.len()),
            Self::CellLineRegister(r) => format!("{} cell lines", r.len()),
            Self::L1000GeneIndex(i) => format!("{} genes", i.len()),
            Self::CompoundMeasurements(s) => format!("{} measurements", s.entries.len()),
            Self::Weights(w) => w.label(),
        }
    }
}

/// Why a file could not be used.
#[derive(Debug, thiserror::Error)]
pub enum InspectError {
    #[error("reading {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The contents match no format this build reads. Not an error about the
    /// file: it is the case a mapping exists for.
    #[error("{path} is not a format this version reads ({looked_like})")]
    Unrecognised { path: PathBuf, looked_like: String },
    #[error("{path} looks like a {} but could not be read: {reason}", format.label())]
    Unreadable {
        path: PathBuf,
        format: Format,
        reason: String,
    },
}

/// Read a file's bytes, expanding gzip, as text when it is text.
fn text_of(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = String::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_string(&mut out)
            .ok()?;
        Some(out)
    } else {
        String::from_utf8(bytes.to_vec()).ok()
    }
}

/// Whether a workbook's first sheet has the EMA report's header row.
fn is_ema_report(bytes: &[u8]) -> bool {
    use calamine::{Reader, Xlsx};
    let Ok(mut wb) = Xlsx::new(std::io::Cursor::new(bytes)) else {
        return false;
    };
    let Some(name) = wb.sheet_names().first().cloned() else {
        return false;
    };
    let Ok(range) = wb.worksheet_range(&name) else {
        return false;
    };
    range.rows().any(|row| {
        row.first()
            .is_some_and(|c| c.to_string().trim() == "Category")
            && row
                .iter()
                .any(|c| c.to_string().trim().starts_with("EMA product number"))
    })
}

/// The format a file's contents have, from its bytes and never its name.
fn sniff(bytes: &[u8]) -> Result<Format, String> {
    if bytes.starts_with(b"PK\x03\x04") {
        // A workbook is the EMA report only if it reads as one; any other
        // workbook is a table to map.
        return if is_ema_report(bytes) {
            Ok(Format::EmaMedicinesReport)
        } else {
            Err("a workbook that is not the EMA medicines report".into())
        };
    }
    let Some(text) = text_of(bytes) else {
        return Err("a binary file".into());
    };
    let mut lines = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty());
    let Some(first) = lines.next() else {
        return Err("an empty file".into());
    };
    let cols: Vec<&str> = first.split('\t').map(str::trim).collect();
    let has = |name: &str| cols.contains(&name);
    if has("pr_gene_id") && has("pr_is_lm") {
        return Ok(Format::GeoGeneInfo);
    }
    if has("cell_id") && has("sample_type") {
        return Ok(Format::GeoCellInfo);
    }
    if cols.len() >= 5 && cols[..5] == ["pair", "gene_a", "gene_b", "context", "diff_z"] {
        return Ok(Format::Flister2024);
    }
    if let Some(second) = lines.next() {
        let row: Vec<&str> = second.split('\t').map(str::trim).collect();
        let pair = row.first().is_some_and(|p| {
            p.split_once('_')
                .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
        });
        if cols.len() > 1
            && cols[0].is_empty()
            && pair
            && row.len() == cols.len()
            && row[1..].iter().all(|v| v.parse::<f64>().is_ok())
        {
            return Ok(Format::Dede2020);
        }
    }
    let trimmed = text.trim_start();
    // The only JSON object a run reads. Whether it is a valid vector is for
    // the loader to say, with its reason.
    if trimmed.starts_with('{') {
        return Ok(Format::WeightVector);
    }
    if text.lines().any(|l| l.starts_with("entries:")) {
        return Ok(Format::ScreenLibrary);
    }
    Err(if cols.len() > 1 {
        format!("a table with {} tab-separated columns", cols.len())
    } else if first.contains(',') {
        "a comma-separated table".into()
    } else {
        "text".into()
    })
}

fn load_as(path: &Path, format: Format) -> Result<Loaded, String> {
    use ParalogRedundancyLibrary as Lib;
    let e = |e: &dyn std::fmt::Display| e.to_string();
    Ok(match format {
        Format::Flister2024 => {
            Loaded::ParalogScreen(Lib::load_flister_2024_gi(path).map_err(|x| e(&x))?)
        }
        Format::Dede2020 => Loaded::ParalogScreen(
            Lib::load_dede_2020_zdlfc(path, chrono::Utc::now()).map_err(|x| e(&x))?,
        ),
        Format::EmaMedicinesReport => {
            Loaded::NonUsApprovals(EmaRegister::from_xlsx(path).map_err(|x| e(&x))?)
        }
        Format::GeoCellInfo => {
            Loaded::CellLineRegister(CellLineRegister::from_path(path).map_err(|x| e(&x))?)
        }
        Format::GeoGeneInfo => {
            let bytes = std::fs::read(path).map_err(|x| e(&x))?;
            let text = text_of(&bytes).ok_or("not text")?;
            Loaded::L1000GeneIndex(L1000Index::from_tsv_str(&text).map_err(|x| e(&x))?)
        }
        Format::ScreenLibrary => {
            let lib =
                dr_layer2::signature::ScreenLibrary::from_yaml_file(path).map_err(|x| e(&x))?;
            for (i, entry) in lib.entries.iter().enumerate() {
                entry
                    .check()
                    .map_err(|reason| format!("entry {}: {reason}", i + 1))?;
            }
            Loaded::CompoundMeasurements(lib)
        }
        Format::MappedTable => return Err("a mapped table is read through its mapping".into()),
        Format::WeightVector => {
            let text = std::fs::read_to_string(path).map_err(|x| e(&x))?;
            Loaded::Weights(serde_json::from_str(&text).map_err(|x| e(&x))?)
        }
    })
}

/// The file is read once to hash it and once to parse it. This refuses when
/// it changed in between, so the hash recorded is the hash of what was read.
fn unchanged(path: &Path, sha256: &ContentHash) -> Result<(), String> {
    let again = std::fs::read(path).map_err(|e| e.to_string())?;
    if &ContentHash::of_bytes(&again) == sha256 {
        Ok(())
    } else {
        Err("the file changed while it was being read".into())
    }
}

/// Hash a file, recognise its format from its contents, and read it.
pub fn open(path: &Path) -> Result<(Inspection, Loaded), InspectError> {
    let bytes = std::fs::read(path).map_err(|source| InspectError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let sha256 = ContentHash::of_bytes(&bytes);
    let format = sniff(&bytes).map_err(|looked_like| InspectError::Unrecognised {
        path: path.to_path_buf(),
        looked_like,
    })?;
    let loaded = load_as(path, format).map_err(|reason| InspectError::Unreadable {
        path: path.to_path_buf(),
        format,
        reason,
    })?;
    unchanged(path, &sha256).map_err(|reason| InspectError::Unreadable {
        path: path.to_path_buf(),
        format,
        reason,
    })?;
    let summary = loaded.summary();
    Ok((
        Inspection {
            sha256,
            format,
            summary,
        },
        loaded,
    ))
}

/// Hash a table and read it through `mapping`.
pub fn open_mapped(path: &Path, mapping: &crate::table::Mapping) -> Result<(Inspection, Loaded)> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let sha256 = ContentHash::of_bytes(&bytes);
    let table = crate::table::read_table(path, mapping.sheet.as_deref())?;
    let applied = crate::table::apply(&table, mapping, &sha256)
        .with_context(|| format!("reading {} through its mapping", path.display()))?;
    unchanged(path, &sha256).map_err(|reason| anyhow::anyhow!("{}: {reason}", path.display()))?;
    Ok((
        Inspection {
            sha256,
            format: Format::MappedTable,
            summary: applied.summary(),
        },
        Loaded::CompoundMeasurements(applied.library),
    ))
}

/// [`open`] without keeping what was read.
pub fn inspect(path: &Path) -> Result<Inspection, InspectError> {
    open(path).map(|(i, _)| i)
}

/// Load one source a spec names, checking it is the file the spec describes.
///
/// Returns the source as it should be recorded: with the hash and format the
/// file actually has.
pub fn load_source(source: &SourceRef, path: &Path) -> Result<(SourceRef, Loaded, String)> {
    let (found, loaded) = match &source.mapping {
        Some(mapping) => open_mapped(path, mapping),
        None => open(path).map_err(anyhow::Error::from),
    }
    .with_context(|| format!("loading the {}", source.role.label()))?;
    if found.format.role() != source.role {
        bail!(
            "{} is a {}, which cannot be used as the {}",
            path.display(),
            found.format.label(),
            source.role.label()
        );
    }
    if let Some(expected) = &source.sha256
        && *expected != found.sha256
    {
        bail!(
            "{} has changed since it was recorded: its contents hash is {} and the run names {}. \
             Running with it is a new run, not a repeat",
            path.display(),
            found.sha256.short(),
            expected.short()
        );
    }
    let note = format!(
        "{}: {} from {} ({}, sha256 {}){}",
        source.role.label(),
        found.summary,
        path.display(),
        found.format.label(),
        found.sha256.short(),
        if source.on_trial { ", on trial" } else { "" }
    );
    let recorded = SourceRef {
        role: source.role,
        path: source.path.clone(),
        sha256: Some(found.sha256),
        format: Some(found.format),
        mapping: source.mapping.clone(),
        on_trial: source.on_trial,
    };
    Ok((recorded, loaded, note))
}

/// A source that ships inside the program and so needs no file from the
/// user. It is listed with its hash for the same reason a user's file is:
/// so a person can say exactly which contents a run held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShippedSource {
    pub name: &'static str,
    pub sha256: ContentHash,
    pub summary: String,
    /// Which runs read it.
    pub read_by: &'static str,
}

/// The project's own hand-entered measurements (`dr_layer2::project`).
///
/// They ship inside the program as a record of what this project measured and
/// **no run reads them** (`D-099`).
pub fn shipped_project_measurements() -> ShippedSource {
    let held = dr_layer2::project::shipped();
    ShippedSource {
        name: "The project's own measurements",
        sha256: ContentHash::of_bytes(dr_layer2::project::MEASUREMENTS_YAML.as_bytes()),
        summary: format!(
            "{} screen entry and {} paper readings, entered by hand",
            held.screens.len(),
            held.papers.len()
        ),
        read_by: "no run; they are a record, not an input (`D-099`)",
    }
}
