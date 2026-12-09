//! The project folder: where the cache, the evidence store and the cases
//! live (wizard step 1). Any local folder will do; nothing is expected to be
//! in it. Data files are not kept here: they are in the data library.
//!
//! Every path the console uses resolves from here and never from the current
//! directory. A desktop shortcut starts the app in its own folder, and the
//! command line's cache default is `./.dr-cache`, relative to wherever it was
//! started: launched from an icon, it would create an empty cache beside the
//! executable and quietly re-fetch everything live (`D-080`).

use std::path::{Path, PathBuf};

/// Where a checkout of the project keeps the hand-read gold set a reader is
/// scored on (`D-041`, `D-081`). The console carries its own copy, so a
/// project folder needs no such file; see [`Workspace::gold_set`].
pub const EXTRACTION_GOLD: &str = "bench/extract/effect_size_gold.yaml";
const SHIPPED_GOLD: &[u8] = include_bytes!("../../../bench/extract/effect_size_gold.yaml");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub root: PathBuf,
}

/// Whether a folder is safe to keep a SQLite store in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    Local,
    /// A network path. SQLite file locking is unreliable over a share and a
    /// store there can be corrupted.
    Network,
    /// Inside a folder a sync client rewrites (OneDrive, Dropbox, ...).
    Synced(String),
}

impl Location {
    pub fn of(root: &Path) -> Self {
        let s = root.to_string_lossy();
        // `\\?\UNC\server\share` is a network path in verbatim form; `\\?\C:\`
        // and `\\.\C:\` are local disks, and used to be refused as network.
        if s.starts_with(r"\\?\UNC\") {
            return Self::Network;
        }
        let verbatim_local = s.starts_with(r"\\?\") || s.starts_with(r"\\.\");
        if !verbatim_local && (s.starts_with(r"\\") || s.starts_with("//")) {
            return Self::Network;
        }
        for var in ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"] {
            if let Some(dir) = std::env::var_os(var).filter(|v| !v.is_empty())
                && root.starts_with(Path::new(&dir))
            {
                return Self::Synced("OneDrive".into());
            }
        }
        for c in root.components() {
            let name = c.as_os_str().to_string_lossy().to_ascii_lowercase();
            for client in ["dropbox", "google drive", "icloud drive", "onedrive"] {
                if name.starts_with(client) {
                    return Self::Synced(client.into());
                }
            }
        }
        Self::Local
    }

    pub fn is_safe_for_a_store(&self) -> bool {
        matches!(self, Self::Local)
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Local => "a local folder".into(),
            Self::Network => "a network path, where SQLite can corrupt its file".into(),
            Self::Synced(c) => format!("inside {c}, which rewrites files SQLite has open"),
        }
    }
}

/// One thing a run can or cannot do on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability {
    pub name: &'static str,
    pub available: bool,
    pub detail: String,
}

/// What wizard step 1 found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceCheck {
    pub exists: bool,
    pub location: Location,
    pub cache_dates: usize,
    pub cache_responses: usize,
    pub store_exists: bool,
    pub capabilities: Vec<Capability>,
}

impl WorkspaceCheck {
    /// Step 1 lets the user continue only from a folder that exists and can
    /// hold a store.
    pub fn blocks(&self) -> Option<String> {
        if !self.exists {
            return Some("That folder does not exist.".into());
        }
        if !self.location.is_safe_for_a_store() {
            return Some(format!(
                "This folder is {}. Choose a folder on a local disk.",
                self.location.describe()
            ));
        }
        None
    }
}

impl Workspace {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join(".dr-cache")
    }

    /// The console's own folder. Gitignored, because the cases saved into it
    /// can hold a real patient's details.
    pub fn console_dir(&self) -> PathBuf {
        self.root.join(".dr-console")
    }

    pub fn store_path(&self) -> PathBuf {
        self.console_dir().join("evidence.sqlite")
    }

    /// Cases entered in the console. Never the repository's `cases/`, which is
    /// committed.
    pub fn private_cases_dir(&self) -> PathBuf {
        self.console_dir().join("cases")
    }

    pub fn shared_cases_dir(&self) -> PathBuf {
        self.root.join("cases")
    }

    /// Where a reader's gold-set score is kept, one file per reader. Under
    /// `.dr-console/`, so it is never committed with the workspace.
    pub fn reader_trust_path(&self, reader: &dr_sources::reader::ReaderModel) -> PathBuf {
        let safe: String = reader
            .model
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.console_dir()
            .join("reader-trust")
            .join(format!("{}__{safe}.json", reader.provider.slug()))
    }

    /// Where a reader's score on the survey gold set is kept (`D-084`), as
    /// written by `dr literature score --write-trust`.
    pub fn survey_trust_path(&self, reader: &dr_sources::reader::ReaderModel) -> PathBuf {
        let file = self.reader_trust_path(reader);
        self.console_dir()
            .join("survey-trust")
            .join(file.file_name().unwrap_or_default())
    }

    /// The trust a reader has earned in this workspace: `Unmeasured` without
    /// a score file, and an error for a file that is unreadable or belongs to
    /// another reader or request, which is never treated as no file.
    pub fn reading_trust(
        &self,
        reader: &dr_sources::reader::ReaderModel,
    ) -> Result<dr_layer2::extract::ReadingTrust, String> {
        let path = self.reader_trust_path(reader);
        if !path.is_file() {
            return Ok(dr_layer2::extract::ReadingTrust::Unmeasured);
        }
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let score: dr_layer2::extract::ReadingTrustScore =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        dr_layer2::extract::ReadingTrust::measured(score, reader).map_err(|e| e.to_string())
    }

    /// Accepted and rejected readings from the paper review screen.
    pub fn reviews_path(&self) -> PathBuf {
        self.console_dir().join("reviews").join("readings.jsonl")
    }

    pub fn structures_dir(&self) -> PathBuf {
        self.console_dir().join("structures")
    }

    /// The gold set a reader is scored on: the copy shipped in the program.
    /// A project folder that is a checkout holds its own copy, and that one
    /// is read instead, so an edited copy is refused by the score's hash
    /// check and never silently passed over.
    pub fn gold_set(&self) -> Result<Vec<u8>, String> {
        let own = self.root.join(EXTRACTION_GOLD);
        if own.is_file() {
            std::fs::read(&own).map_err(|e| format!("{}: {e}", own.display()))
        } else {
            Ok(SHIPPED_GOLD.to_vec())
        }
    }

    /// Every `.yaml` case file in `cases/` and the console's private folder.
    pub fn case_files(&self) -> Vec<CaseFile> {
        let mut out = Vec::new();
        for (dir, private) in [
            (self.shared_cases_dir(), false),
            (self.private_cases_dir(), true),
        ] {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("yaml"))
                .collect();
            files.sort();
            out.extend(files.into_iter().map(|path| CaseFile { path, private }));
        }
        out
    }

    pub fn check(&self) -> WorkspaceCheck {
        let exists = self.root.is_dir();
        let (cache_dates, cache_responses) = if exists {
            count_cache(&self.cache_dir())
        } else {
            (0, 0)
        };
        let foldseek = dr_sources::foldseek::is_available();
        let pdftotext = dr_sources::pdftotext::PdfToText::default();
        let capabilities = vec![
            Capability {
                name: "Foldseek (protein structures)",
                available: foldseek,
                detail: if foldseek {
                    "on PATH; dimension 2 can be computed".into()
                } else if cfg!(windows) {
                    "Foldseek publishes no Windows build, so dimension 2 cannot be computed \
                     here. Run on Linux or under WSL2 to compute it."
                        .into()
                } else {
                    "not on PATH, so dimension 2 cannot be computed".into()
                },
            },
            Capability {
                name: "pdftotext",
                available: pdftotext.is_available(),
                detail: if pdftotext.is_available() {
                    format!("at {}", pdftotext.binary.display())
                } else {
                    "not found; reading free PDF copies is unavailable (command line only)".into()
                },
            },
        ];
        WorkspaceCheck {
            exists,
            location: Location::of(&self.root),
            cache_dates,
            cache_responses,
            store_exists: self.store_path().is_file(),
            capabilities,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseFile {
    pub path: PathBuf,
    /// Saved from the console, in the workspace's private folder.
    pub private: bool,
}

impl CaseFile {
    pub fn label(&self) -> String {
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if self.private {
            format!("{name}  (entered here)")
        } else {
            format!("cases/{name}")
        }
    }
}

/// `(date folders, responses)` under `.dr-cache/<source>/<date>/`.
fn count_cache(dir: &Path) -> (usize, usize) {
    let mut dates = std::collections::BTreeSet::new();
    let mut responses = 0;
    let Ok(sources) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    for source in sources.flatten() {
        let Ok(days) = std::fs::read_dir(source.path()) else {
            continue;
        };
        for day in days.flatten() {
            if day.path().is_dir() {
                dates.insert(day.file_name());
                responses += std::fs::read_dir(day.path())
                    .map(|f| f.count())
                    .unwrap_or(0);
            }
        }
    }
    (dates.len(), responses)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_or_synced_folder_cannot_hold_the_store() {
        assert_eq!(
            Location::of(Path::new(r"\\lab-nas\research")),
            Location::Network
        );
        assert_eq!(
            Location::of(Path::new("//lab-nas/research")),
            Location::Network
        );
        assert!(matches!(
            Location::of(Path::new("/home/a/Dropbox/dr")),
            Location::Synced(_)
        ));
        assert_eq!(Location::of(Path::new("/home/a/work/dr")), Location::Local);
        assert_eq!(Location::of(Path::new(r"\\?\C:\work\dr")), Location::Local);
        assert_eq!(
            Location::of(Path::new(r"\\?\UNC\nas\research")),
            Location::Network
        );
    }

    #[test]
    fn paths_resolve_from_the_workspace_and_private_cases_stay_out_of_cases() {
        let ws = Workspace::new("/w");
        assert_eq!(ws.cache_dir(), PathBuf::from("/w/.dr-cache"));
        assert_eq!(
            ws.private_cases_dir(),
            PathBuf::from("/w/.dr-console/cases")
        );
        assert!(!ws.private_cases_dir().starts_with(ws.shared_cases_dir()));
    }

    #[test]
    fn a_missing_folder_blocks_step_one() {
        let c = Workspace::new("/definitely/not/here").check();
        assert!(!c.exists);
        assert!(c.blocks().is_some());
    }
}
