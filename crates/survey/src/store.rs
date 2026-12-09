//! A survey on disk: one folder per topic, the overview in one file and each
//! fetched paper in its own.
//!
//! Kept under the workspace's private folder, beside the run store. A survey
//! holds published material and model readings of it, and nothing about a
//! patient.

use crate::{PaperPage, PaperRow, Survey};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not a survey this version reads: {why}")]
    Unreadable { path: PathBuf, why: String },
}

/// Every survey under one root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurveyStore {
    root: PathBuf,
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> StoreError + '_ {
    move |source| StoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Write beside the target and rename, so a reader never sees half a file.
fn write(path: &Path, body: &str) -> Result<(), StoreError> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(io(dir))?;
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, body).map_err(io(&tmp))?;
    std::fs::rename(&tmp, path).map_err(io(path))
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, StoreError> {
    let body = match std::fs::read_to_string(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io(path)(e)),
    };
    serde_json::from_str(&body)
        .map(Some)
        .map_err(|e| StoreError::Unreadable {
            path: path.to_path_buf(),
            why: e.to_string(),
        })
}

impl SurveyStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn survey_path(&self, slug: &str) -> PathBuf {
        self.root.join(slug).join("survey.json")
    }

    fn page_path(&self, slug: &str, row: &PaperRow) -> PathBuf {
        self.root
            .join(slug)
            .join("papers")
            .join(format!("{}.json", row.file_stem()))
    }

    /// The slug of every survey kept here, in name order.
    pub fn slugs(&self) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join("survey.json").is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        out.sort();
        out
    }

    pub fn save(&self, survey: &Survey) -> Result<(), StoreError> {
        let body = serde_json::to_string(survey).expect("a survey always serializes");
        write(&self.survey_path(&survey.topic.slug()), &body)
    }

    /// The survey kept under `slug`, or `None` when there is none.
    pub fn load(&self, slug: &str) -> Result<Option<Survey>, StoreError> {
        read(&self.survey_path(slug))
    }

    pub fn save_page(
        &self,
        slug: &str,
        row: &PaperRow,
        page: &PaperPage,
    ) -> Result<(), StoreError> {
        let body = serde_json::to_string(page).expect("a page always serializes");
        write(&self.page_path(slug, row), &body)
    }

    /// The fetched page for `row`, or `None` when it has not been fetched.
    pub fn load_page(&self, slug: &str, row: &PaperRow) -> Result<Option<PaperPage>, StoreError> {
        read(&self.page_path(slug, row))
    }
}
