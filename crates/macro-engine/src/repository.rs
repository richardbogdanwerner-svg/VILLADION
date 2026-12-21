//! File-based macro repository. One JSON file per macro, atomic writes.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tracing::{info, warn};
use villadion_core::io::{atomic_write_json, read_json};

use crate::errors::{MacroError, MacroResult};
use crate::model::{default_macros, new_macro_id, Macro};

pub struct MacroRepository {
    directory: PathBuf,
    /// Problems found during the last load (corrupt files are moved aside).
    pub warnings: Vec<String>,
}

impl MacroRepository {
    pub fn open(directory: impl Into<PathBuf>) -> MacroResult<Self> {
        let directory = directory.into();
        fs::create_dir_all(&directory).map_err(io_err)?;
        Ok(Self {
            directory,
            warnings: Vec::new(),
        })
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn path_for(&self, id: &str) -> PathBuf {
        let safe: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(64)
            .collect();
        let safe = if safe.is_empty() {
            "macro".to_string()
        } else {
            safe
        };
        self.directory.join(format!("{safe}.json"))
    }

    fn json_files(&self) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(&self.directory) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("json"))
                        .unwrap_or(false)
                    && !path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with('.'))
                        .unwrap_or(false)
            })
            .collect();
        files.sort();
        files
    }

    /// List every valid macro. Corrupt files are moved aside, never deleted.
    pub fn list(&mut self) -> Vec<Macro> {
        self.warnings.clear();
        let mut macros = Vec::new();
        for file in self.json_files() {
            match read_json::<Value>(&file) {
                Ok(value) => match Macro::from_value(value) {
                    Ok(macro_model) => macros.push(macro_model),
                    Err(err) => self.report_corrupt(&file, &err.to_string()),
                },
                Err(err) => self.report_corrupt(&file, &err.to_string()),
            }
        }
        macros.sort_by_key(|m| m.name.to_lowercase());
        macros
    }

    fn report_corrupt(&mut self, file: &Path, reason: &str) {
        let message = format!("macro {} skipped: {reason}", file.display());
        warn!("{message}");
        self.warnings.push(message);
        let aside = file.with_extension("json.corrupt");
        if !aside.exists() {
            let _ = fs::rename(file, &aside);
        }
    }

    pub fn get(&self, id: &str) -> MacroResult<Option<Macro>> {
        let path = self.path_for(id);
        if !path.exists() {
            return Ok(None);
        }
        let value: Value = read_json(&path).map_err(|err| MacroError::Io(err.to_string()))?;
        Ok(Some(Macro::from_value(value)?))
    }

    /// Validate and write a macro atomically. Returns the saved file path.
    pub fn save(&self, macro_model: &Macro) -> MacroResult<PathBuf> {
        macro_model.validate()?;
        let target = self.path_for(&macro_model.id);
        // A macro moved from another id must not leave a stale duplicate.
        atomic_write_json(&target, &macro_model.to_value()).map_err(io_err)?;
        info!(path = %target.display(), name = %macro_model.name, "macro saved");
        Ok(target)
    }

    pub fn delete(&self, id: &str) -> MacroResult<bool> {
        let path = self.path_for(id);
        if path.exists() {
            fs::remove_file(path).map_err(io_err)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Copy a macro with a new id and a unique name.
    pub fn duplicate(&mut self, id: &str) -> MacroResult<Macro> {
        let Some(original) = self.get(id)? else {
            return Err(MacroError::NotFound(id.to_string()));
        };
        let existing: Vec<String> = self
            .list()
            .into_iter()
            .map(|m| m.name.to_lowercase())
            .collect();
        let base: String = original.name.chars().take(60).collect();
        let mut name = format!("{base} (copy)");
        let mut counter = 2;
        while existing.contains(&name.to_lowercase()) && counter < 200 {
            name = format!("{base} (copy {counter})");
            counter += 1;
        }
        let mut copy = original.copy_with_new_id();
        copy.name = name.chars().take(80).collect();
        self.save(&copy)?;
        Ok(copy)
    }

    /// Import a macro from a JSON file, giving it a fresh id when the id exists.
    pub fn import_file(&self, path: &Path) -> MacroResult<Macro> {
        let text = fs::read_to_string(path).map_err(io_err)?;
        let mut macro_model = Macro::from_json(&text)?;
        if self.path_for(&macro_model.id).exists() {
            macro_model.id = new_macro_id();
        }
        self.save(&macro_model)?;
        Ok(macro_model)
    }

    pub fn export_file(&self, id: &str, path: &Path) -> MacroResult<()> {
        let Some(macro_model) = self.get(id)? else {
            return Err(MacroError::NotFound(id.to_string()));
        };
        atomic_write_json(path, &macro_model.to_value()).map_err(io_err)
    }

    /// Write the starter macros only when the folder has no macro files yet.
    pub fn seed_defaults(&self) -> MacroResult<usize> {
        if !self.json_files().is_empty() {
            return Ok(0);
        }
        let defaults = default_macros();
        let mut written = 0;
        for macro_model in &defaults {
            self.save(macro_model)?;
            written += 1;
        }
        Ok(written)
    }
}

fn io_err(err: impl ToString) -> MacroError {
    MacroError::Io(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Action;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "villadion-macro-repo-{name}-{}",
            std::process::id()
        ));
        fs::remove_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn save_list_get_delete() {
        let dir = temp_dir("crud");
        let repo = MacroRepository::open(&dir).unwrap();
        let model = Macro::create("Test", "desc", 1, vec![Action::Stop]).unwrap();
        repo.save(&model).unwrap();
        let mut repo = repo;
        let listed = repo.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(repo.get(&model.id).unwrap().unwrap(), model);
        assert!(repo.delete(&model.id).unwrap());
        assert!(!repo.delete(&model.id).unwrap());
        assert!(repo.get(&model.id).unwrap().is_none());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn corrupt_file_is_moved_aside() {
        let dir = temp_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("broken.json"), b"{oops").unwrap();
        let mut repo = MacroRepository::open(&dir).unwrap();
        assert!(repo.list().is_empty());
        assert_eq!(repo.warnings.len(), 1);
        assert!(dir.join("broken.json.corrupt").exists());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn seed_defaults_only_when_empty() {
        let dir = temp_dir("seed");
        let repo = MacroRepository::open(&dir).unwrap();
        assert_eq!(repo.seed_defaults().unwrap(), 2);
        assert_eq!(repo.seed_defaults().unwrap(), 0);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn duplicate_and_import() {
        let dir = temp_dir("dup");
        let mut repo = MacroRepository::open(&dir).unwrap();
        repo.seed_defaults().unwrap();
        let first = repo.list().remove(0);
        let copy = repo.duplicate(&first.id).unwrap();
        assert_ne!(copy.id, first.id);
        assert!(copy.name.contains("copy"));

        let export = dir.join("exported.json");
        repo.export_file(&first.id, &export).unwrap();
        let imported = repo.import_file(&export).unwrap();
        assert_ne!(imported.id, first.id, "an existing id gets a fresh one");
        assert!(repo.import_file(&dir.join("missing.json")).is_err());
        fs::remove_dir_all(&dir).ok();
    }
}
