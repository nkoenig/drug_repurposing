//! The data library: the files a person has given the app, kept per user.
//!
//! An entry points at a file where it is and records the hash of its
//! contents. Nothing here is read by a run directly: a run is given
//! [`SourceRef`]s, and [`Entry::source_ref`] is how a library entry becomes
//! one, carrying the hash so the run refuses a file that has since changed.

use crate::library::{ContentHash, Format, InspectError, Role, SourceRef, inspect, open_mapped};
use crate::table::Mapping;
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What a library entry is used as.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "as", rename_all = "snake_case")]
pub enum Use {
    /// A layout this build reads.
    Known { format: Format },
    /// A table read as compound measurements through a mapping a person
    /// approved.
    Mapped { mapping: Box<Mapping> },
    /// Kept and not used by any run: no role fits it yet.
    Held {
        /// What the file was found to be.
        looked_like: String,
        /// Why it is held, or what it would take to use it.
        note: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The first twelve characters of the contents hash.
    pub id: String,
    pub name: String,
    /// Where the file is, as an absolute path.
    pub path: PathBuf,
    pub sha256: ContentHash,
    pub use_as: Use,
    /// What it holds, in one line.
    pub summary: String,
    pub added: DateTime<Utc>,
    /// Whether runs that use it are marked. Set on any compound measurements
    /// until the person clears it.
    pub on_trial: bool,
}

/// Whether an entry's file is still the file that was added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Ready,
    /// Nothing is at the recorded path.
    Missing,
    /// The file at the path has different contents.
    Changed {
        now: ContentHash,
    },
    Held,
}

impl Entry {
    pub fn role(&self) -> Option<Role> {
        match &self.use_as {
            Use::Known { format } => Some(format.role()),
            Use::Mapped { .. } => Some(Role::CompoundMeasurements),
            Use::Held { .. } => None,
        }
    }

    /// What a run is given for this entry, with its hash; `None` when held.
    pub fn source_ref(&self) -> Option<SourceRef> {
        let (format, mapping) = match &self.use_as {
            Use::Known { format } => (*format, None),
            Use::Mapped { mapping } => (Format::MappedTable, Some((**mapping).clone())),
            Use::Held { .. } => return None,
        };
        Some(SourceRef {
            role: format.role(),
            path: self.path.clone(),
            sha256: Some(self.sha256.clone()),
            format: Some(format),
            mapping,
            on_trial: self.on_trial,
        })
    }

    pub fn status(&self) -> Status {
        if matches!(self.use_as, Use::Held { .. }) {
            return Status::Held;
        }
        match std::fs::read(&self.path) {
            Err(_) => Status::Missing,
            Ok(bytes) => {
                let now = ContentHash::of_bytes(&bytes);
                if now == self.sha256 {
                    Status::Ready
                } else {
                    Status::Changed { now }
                }
            }
        }
    }
}

/// What adding a file found.
#[derive(Debug)]
pub enum Added {
    /// Recognised and added; the entry's id.
    Entry(String),
    /// Its contents are already in the library under this id. The entry now
    /// points at the path just given.
    AlreadyHeld(String),
    /// Not a layout this build reads. It needs a mapping, or to be held.
    NeedsMapping { looked_like: String },
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct DataLibrary {
    #[serde(skip)]
    file: PathBuf,
    /// The file's text when this copy last read or wrote it; `None` when
    /// there was no file. A save over anything else would discard another
    /// program's change.
    #[serde(skip)]
    on_disk: std::cell::RefCell<Option<String>>,
    pub entries: Vec<Entry>,
}

fn default_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).with_context(|| format!("resolving {}", path.display()))
}

impl DataLibrary {
    /// The library file for this user, or `None` when the platform reports
    /// no home directory.
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "dr-console")
            .map(|d| d.data_dir().join("library.json"))
    }

    /// Open the library at `file`. A file that does not exist is an empty
    /// library; one that cannot be read is an error, never an empty library.
    pub fn open(file: impl Into<PathBuf>) -> Result<Self> {
        let file = file.into();
        let text = Self::text_at(&file)?;
        let mut lib = match &text {
            Some(text) => serde_json::from_str::<Self>(text)
                .with_context(|| format!("reading the data library {}", file.display()))?,
            None => Self::default(),
        };
        lib.file = file;
        lib.on_disk = std::cell::RefCell::new(text);
        Ok(lib)
    }

    fn text_at(file: &Path) -> Result<Option<String>> {
        match std::fs::read_to_string(file) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => {
                Err(e).with_context(|| format!("reading the data library {}", file.display()))
            }
        }
    }

    /// Whether another program has written the library file since this copy
    /// read or wrote it.
    pub fn stale(&self) -> bool {
        !self.file.as_os_str().is_empty()
            && Self::text_at(&self.file).is_ok_and(|now| now != *self.on_disk.borrow())
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Write the library, by renaming a finished file into place. Refuses
    /// when another program changed the file since this copy read it.
    pub fn save(&self) -> Result<()> {
        if Self::text_at(&self.file)? != *self.on_disk.borrow() {
            bail!(
                "the data library {} was changed by another program since it was read here, so this change was not saved. Open it again and repeat the change",
                self.file.display()
            );
        }
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(self)?;
        let tmp = self
            .file
            .with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&tmp, &text).with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, &self.file)
            .with_context(|| format!("writing {}", self.file.display()))?;
        *self.on_disk.borrow_mut() = Some(text);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Result<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|e| e.id == id)
            .with_context(|| format!("the library has no entry {id}"))
    }

    pub fn in_role(&self, role: Role) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.role() == Some(role))
    }

    fn insert(&mut self, path: &Path, sha256: ContentHash, use_as: Use, summary: String) -> String {
        let id = sha256.as_str()[..12].to_string();
        // Any measurements a user supplies start on trial, whatever layout
        // they arrive in.
        let on_trial = match &use_as {
            Use::Mapped { .. } => true,
            Use::Known { format } => format.role() == Role::CompoundMeasurements,
            Use::Held { .. } => false,
        };
        self.entries.retain(|e| e.id != id);
        self.entries.push(Entry {
            id: id.clone(),
            name: default_name(path),
            path: path.to_path_buf(),
            sha256,
            use_as,
            summary,
            added: Utc::now(),
            on_trial,
        });
        id
    }

    /// Add a file whose layout this build reads. The file is not copied.
    pub fn add(&mut self, path: &Path) -> Result<Added> {
        let path = absolute(path)?;
        match inspect(&path) {
            Ok(found) => {
                let id = found.sha256.as_str()[..12].to_string();
                if let Some(held) = self.entries.iter_mut().find(|e| e.id == id) {
                    held.path = path;
                    return Ok(Added::AlreadyHeld(id));
                }
                let format = found.format;
                Ok(Added::Entry(self.insert(
                    &path,
                    found.sha256,
                    Use::Known { format },
                    found.summary,
                )))
            }
            Err(InspectError::Unrecognised { looked_like, .. }) => {
                Ok(Added::NeedsMapping { looked_like })
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Add a table to be read through `mapping`, which is applied first: a
    /// mapping that reads nothing is refused. The entry starts on trial.
    pub fn add_mapped(&mut self, path: &Path, mapping: Mapping) -> Result<String> {
        let path = absolute(path)?;
        let (found, _) = open_mapped(&path, &mapping)?;
        Ok(self.insert(
            &path,
            found.sha256,
            Use::Mapped {
                mapping: Box::new(mapping),
            },
            found.summary,
        ))
    }

    /// Keep a file no role fits, with a note. No run reads it.
    pub fn hold(&mut self, path: &Path, looked_like: String, note: String) -> Result<String> {
        let path = absolute(path)?;
        let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let summary = format!("{} bytes", bytes.len());
        Ok(self.insert(
            &path,
            ContentHash::of_bytes(&bytes),
            Use::Held { looked_like, note },
            summary,
        ))
    }

    /// Point an entry at where its file now is. The file must have the
    /// contents the entry recorded.
    pub fn relink(&mut self, id: &str, path: &Path) -> Result<()> {
        let path = absolute(path)?;
        let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let entry = self.get_mut(id)?;
        if ContentHash::of_bytes(&bytes) != entry.sha256 {
            bail!(
                "{} is not the file that was added as {}: its contents differ. \
                 Add it as a new source instead",
                path.display(),
                entry.name
            );
        }
        entry.path = path;
        Ok(())
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            bail!("a source needs a name");
        }
        self.get_mut(id)?.name = name.trim().to_string();
        Ok(())
    }

    /// Stop marking runs that use this entry.
    pub fn clear_trial(&mut self, id: &str) -> Result<()> {
        self.get_mut(id)?.on_trial = false;
        Ok(())
    }

    /// Forget an entry. The file itself is left where it is.
    pub fn remove(&mut self, id: &str) -> Result<Entry> {
        let at = self
            .entries
            .iter()
            .position(|e| e.id == id)
            .with_context(|| format!("the library has no entry {id}"))?;
        Ok(self.entries.remove(at))
    }
}
