//! What the console remembers between launches, in the user's config folder
//! (`%APPDATA%\dr-console` on Windows). Never inside a workspace, so it can
//! never be committed with one.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    /// Halyard's default when the system says nothing.
    #[default]
    Dark,
    Light,
}

impl ThemeChoice {
    pub fn egui(self) -> egui::Theme {
        match self {
            Self::Dark => egui::Theme::Dark,
            Self::Light => egui::Theme::Light,
        }
    }
    pub fn of(theme: egui::Theme) -> Self {
        match theme {
            egui::Theme::Dark => Self::Dark,
            egui::Theme::Light => Self::Light,
        }
    }
    pub fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Config {
    /// The last workspace chosen in wizard step 1.
    pub workspace: Option<PathBuf>,
    /// The theme the user chose. `None` until they choose one, and then the
    /// operating system's preference is followed: Halyard's rule is that a
    /// manual choice always wins and persists, and only when nothing is
    /// stored does the system's setting decide.
    #[serde(default)]
    pub theme: Option<ThemeChoice>,
    /// The model chosen for reading papers (`D-081`). The console holds no
    /// key: it reads through a signed-in command-line tool.
    #[serde(default)]
    pub reader: Option<dr_sources::reader::ReaderModel>,
}

impl Config {
    pub fn theme_preference(&self) -> egui::ThemePreference {
        match self.theme {
            Some(t) => t.egui().into(),
            None => egui::ThemePreference::System,
        }
    }

    /// Where the config file lives, or `None` when the platform reports no
    /// home directory (then nothing is remembered, which is stated in the UI).
    pub fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "dr-console")
            .map(|d| d.config_dir().join("config.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    /// A missing or unreadable file is the default configuration: the worst
    /// case is being asked for the workspace again.
    pub fn load_from(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Save, reporting failure rather than hiding it: a workspace the app
    /// says it will remember and then does not is a small lie.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("no configuration folder on this machine")?;
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(
            path,
            serde_json::to_string_pretty(self).expect("config serializes"),
        )
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_config_reads_back_and_a_bad_one_is_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/config.json");
        let c = Config {
            workspace: Some("/w".into()),
            theme: Some(ThemeChoice::Light),
            reader: Some(dr_sources::reader::ReaderModel::scored_default()),
        };
        c.save_to(&path).unwrap();
        assert_eq!(Config::load_from(&path), c);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Config::load_from(&path), Config::default());
        assert_eq!(
            Config::load_from(&dir.path().join("absent.json")),
            Config::default()
        );
        // Nothing stored: the system's preference decides (Halyard's rule).
        assert_eq!(Config::default().theme, None);
        assert_eq!(
            Config::default().theme_preference(),
            egui::ThemePreference::System
        );
        // A file written before the choice became optional still reads.
        std::fs::write(&path, r#"{"workspace":null,"theme":"dark"}"#).unwrap();
        assert_eq!(Config::load_from(&path).theme, Some(ThemeChoice::Dark));
        assert!(Config::path().is_some_and(|p| p.ends_with("config.json")));
    }
}
