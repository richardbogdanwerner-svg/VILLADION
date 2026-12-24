//! Storage layout: one place that defines every file and folder below the
//! application data directory.

use std::path::{Path, PathBuf};

use crate::errors::Result;
use crate::paths::ensure_dir;

/// Paths of all persistent VILLADION data, relative to one data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageLayout {
    root: PathBuf,
}

impl StorageLayout {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn stats_file(&self) -> PathBuf {
        self.root.join("stats.json")
    }

    pub fn custom_history_file(&self) -> PathBuf {
        self.root.join("custom-macro-history.json")
    }

    pub fn macros_dir(&self) -> PathBuf {
        self.root.join("macros")
    }

    pub fn templates_dir(&self) -> PathBuf {
        self.root.join("templates")
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("color_profiles")
    }

    pub fn custom_macros_dir(&self) -> PathBuf {
        self.root.join("custom-macros")
    }

    /// Versioned Macro Studio 2.0 project files.
    pub fn workflows_dir(&self) -> PathBuf {
        self.root.join("workflows")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// Create the root and every managed subfolder.
    pub fn ensure_dirs(&self) -> Result<()> {
        for folder in [
            self.root.clone(),
            self.macros_dir(),
            self.templates_dir(),
            self.profiles_dir(),
            self.custom_macros_dir(),
            self.workflows_dir(),
            self.backups_dir(),
            self.logs_dir(),
        ] {
            ensure_dir(&folder)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_paths_and_directory_creation() {
        let root = std::env::temp_dir().join(format!(
            "villadion-layout-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let layout = StorageLayout::new(&root);
        assert_eq!(layout.settings_file(), root.join("settings.json"));
        assert_eq!(layout.workflows_dir(), root.join("workflows"));
        layout.ensure_dirs().unwrap();
        for folder in [
            layout.root().to_path_buf(),
            layout.macros_dir(),
            layout.templates_dir(),
            layout.profiles_dir(),
            layout.custom_macros_dir(),
            layout.workflows_dir(),
            layout.backups_dir(),
            layout.logs_dir(),
        ] {
            assert!(folder.is_dir(), "{} must exist", folder.display());
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
