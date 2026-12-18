//! L1000's cell-line register: which cell lines are tumour lines (`D-067`).
//!
//! `D-063` measured how far a tumour-line signature predicts the same drug's
//! effect in neurons and muscle, with "tumour line" meaning a GEO `cell_info`
//! row whose `sample_type` is `tumor`. A transfer weight applies only to the
//! population it was measured on, so the pipeline uses the same file and the
//! same column. It is loaded from a path (`--l1000-cell-info`), like the EMA
//! register, because GEO publishes it as one file rather than an API; the
//! file is `GSE92742_Broad_LINCS_cell_info.txt.gz`.
//!
//! A cell line is never classed as a tumour line by its name. One the register
//! does not list is [`SampleType::NotListed`], which admits no transfer.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum CellInfoError {
    #[error("reading {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} has no `cell_id` and `sample_type` header columns")]
    MissingColumns { path: PathBuf },
    #[error("{path} lists no cell lines")]
    Empty { path: PathBuf },
}

/// A cell line's `sample_type` in GEO `cell_info`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "sample_type", rename_all = "snake_case")]
pub enum SampleType {
    Tumour,
    /// `normal`, `primary` or another listed value: listed, and not a tumour.
    Other {
        value: String,
    },
    /// The register has no row for this cell line.
    NotListed,
}

const BUILT_IN: &[u8] = include_bytes!("../builtin/GSE92742_Broad_LINCS_cell_info.txt.gz");

/// What a built-in register reports as where it came from.
pub const BUILT_IN_NAME: &str = "the program's own copy of GEO GSE92742 cell_info";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellLineRegister {
    path: PathBuf,
    by_id: BTreeMap<String, String>,
}

impl CellLineRegister {
    /// Load a GEO `cell_info` file, gzip-compressed or plain.
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, CellInfoError> {
        let path = path.as_ref().to_path_buf();
        let io = |source| CellInfoError::Io {
            path: path.clone(),
            source,
        };
        let mut raw = Vec::new();
        std::fs::File::open(&path)
            .map_err(io)?
            .read_to_end(&mut raw)
            .map_err(io)?;
        let text = if raw.starts_with(&[0x1f, 0x8b]) {
            let mut out = String::new();
            flate2::read::GzDecoder::new(raw.as_slice())
                .read_to_string(&mut out)
                .map_err(io)?;
            out
        } else {
            String::from_utf8(raw)
                .map_err(|e| io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?
        };
        Self::from_tsv(&path, &text)
    }

    /// GEO's `GSE92742_Broad_LINCS_cell_info.txt.gz` as fetched on
    /// 2026-11-06, carried in the program. `D-063`'s weights were measured
    /// on this file's tumour lines.
    pub fn built_in() -> Self {
        let mut text = String::new();
        flate2::read::GzDecoder::new(BUILT_IN)
            .read_to_string(&mut text)
            .expect("the built-in cell register decompresses");
        Self::from_tsv(Path::new(BUILT_IN_NAME), &text).expect("the built-in cell register parses")
    }

    fn from_tsv(path: &Path, text: &str) -> Result<Self, CellInfoError> {
        let mut lines = BufReader::new(text.as_bytes())
            .lines()
            .map_while(Result::ok);
        let header = lines.next().unwrap_or_default();
        let cols: Vec<&str> = header.split('\t').collect();
        let (Some(id), Some(st)) = (
            cols.iter().position(|c| *c == "cell_id"),
            cols.iter().position(|c| *c == "sample_type"),
        ) else {
            return Err(CellInfoError::MissingColumns {
                path: path.to_path_buf(),
            });
        };
        let mut by_id = BTreeMap::new();
        for line in lines {
            let f: Vec<&str> = line.split('\t').collect();
            if let (Some(c), Some(t)) = (f.get(id), f.get(st))
                && !c.trim().is_empty()
            {
                by_id.insert(c.trim().to_ascii_uppercase(), t.trim().to_string());
            }
        }
        if by_id.is_empty() {
            return Err(CellInfoError::Empty {
                path: path.to_path_buf(),
            });
        }
        Ok(Self {
            path: path.to_path_buf(),
            by_id,
        })
    }

    pub fn sample_type(&self, cell_line: &str) -> SampleType {
        match self.by_id.get(&cell_line.trim().to_ascii_uppercase()) {
            Some(t) if t == "tumor" => SampleType::Tumour,
            Some(t) => SampleType::Other { value: t.clone() },
            None => SampleType::NotListed,
        }
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    pub fn tumour_lines(&self) -> usize {
        self.by_id.values().filter(|t| *t == "tumor").count()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Whether the run loaded a register. A state, not an `Option`, so that "not
/// a tumour line" and "no register to ask" stay different claims (`D-023`).
#[derive(Debug, Clone, Copy)]
pub enum CellLines<'a> {
    NotLoaded,
    Register(&'a CellLineRegister),
}

impl CellLines<'_> {
    pub fn is_loaded(&self) -> bool {
        matches!(self, Self::Register(_))
    }

    pub fn provenance(&self) -> String {
        match self {
            Self::NotLoaded => "L1000 cell lines: no register loaded (--l1000-cell-info); \
                 tumour-line evidence is not evaluated for tissue transfer"
                .into(),
            Self::Register(r) => format!(
                "L1000 cell lines: {} listed, {} tumour, from {}",
                r.len(),
                r.tumour_lines(),
                r.path().display()
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "cell_id\tcell_type\tbase_cell_id\tprecursor_cell_id\tmodification\tsample_type\tprimary_site\n\
        A549\tcell line\tA549\t-666\t-666\ttumor\tlung\n\
        HA1E\tcell line\tHA1E\t-666\t-666\tnormal\tkidney\n\
        NEU\tprimary cell\tNEU\t-666\t-666\tnormal\tcentral nervous system\n\
        SKL\tprimary cell\tSKL\t-666\t-666\tprimary\tmuscle\n";

    #[test]
    fn sample_type_is_read_from_the_column_and_never_from_the_name() {
        let r = CellLineRegister::from_tsv(Path::new("fixture"), FIXTURE).unwrap();
        assert_eq!(r.len(), 4);
        assert_eq!(r.tumour_lines(), 1);
        assert_eq!(r.sample_type("a549"), SampleType::Tumour);
        assert_eq!(
            r.sample_type("HA1E"),
            SampleType::Other {
                value: "normal".into()
            }
        );
        assert_eq!(r.sample_type("PC3"), SampleType::NotListed);
    }

    #[test]
    fn a_gzipped_register_loads_and_a_file_without_the_columns_is_refused() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let gz = dir.path().join("cell_info.txt.gz");
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(FIXTURE.as_bytes()).unwrap();
        std::fs::write(&gz, enc.finish().unwrap()).unwrap();
        assert_eq!(CellLineRegister::from_path(&gz).unwrap().tumour_lines(), 1);

        let bad = dir.path().join("bad.txt");
        std::fs::write(&bad, "id\ttype\nA549\ttumor\n").unwrap();
        assert!(matches!(
            CellLineRegister::from_path(&bad),
            Err(CellInfoError::MissingColumns { .. })
        ));
    }
}
