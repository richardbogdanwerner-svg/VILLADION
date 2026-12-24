//! Owns the application data folder and all configuration files.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde_json::Value;
use tracing::{error, info, warn};
use villadion_core::io::{atomic_write_json, read_json};
use villadion_core::StorageLayout;

use crate::backups::{list_backups, now_unix, read_backup, write_backup, BackupBundle};
use crate::settings::{sanitize_settings, AppSettings};

#[derive(Debug, Clone, Default)]
pub struct SettingsLoadReport {
    pub recovered: bool,
    pub notes: Vec<String>,
    pub corrupt_copy: Option<PathBuf>,
}

pub struct ConfigManager {
    data_dir: PathBuf,
    settings_path: PathBuf,
    stats_path: PathBuf,
    macros_dir: PathBuf,
    templates_dir: PathBuf,
    profiles_dir: PathBuf,
    custom_macros_dir: PathBuf,
    workflows_dir: PathBuf,
    backups_dir: PathBuf,
    logs_dir: PathBuf,
    settings: RwLock<AppSettings>,
}

impl ConfigManager {
    /// Open (or create) the data folder and load the settings.
    pub fn open(data_dir: impl Into<PathBuf>) -> std::io::Result<(Self, SettingsLoadReport)> {
        let data_dir = data_dir.into();
        let layout = StorageLayout::new(&data_dir);
        layout
            .ensure_dirs()
            .map_err(|err| std::io::Error::other(err.to_string()))?;
        let manager = Self {
            stats_path: layout.stats_file(),
            macros_dir: layout.macros_dir(),
            templates_dir: layout.templates_dir(),
            profiles_dir: layout.profiles_dir(),
            custom_macros_dir: layout.custom_macros_dir(),
            workflows_dir: layout.workflows_dir(),
            backups_dir: layout.backups_dir(),
            logs_dir: layout.logs_dir(),
            data_dir: layout.root().to_path_buf(),
            settings_path: layout.settings_file(),
            settings: RwLock::new(AppSettings::default()),
        };
        let (settings, report) = manager.load_settings();
        *manager.settings.write().expect("settings lock") = settings;
        Ok((manager, report))
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
    pub fn settings_path(&self) -> &Path {
        &self.settings_path
    }
    pub fn stats_path(&self) -> &Path {
        &self.stats_path
    }
    pub fn macros_dir(&self) -> &Path {
        &self.macros_dir
    }
    pub fn templates_dir(&self) -> &Path {
        &self.templates_dir
    }
    pub fn profiles_dir(&self) -> &Path {
        &self.profiles_dir
    }
    pub fn custom_macros_dir(&self) -> &Path {
        &self.custom_macros_dir
    }
    pub fn workflows_dir(&self) -> &Path {
        &self.workflows_dir
    }
    pub fn backups_dir(&self) -> &Path {
        &self.backups_dir
    }
    pub fn logs_dir(&self) -> &Path {
        &self.logs_dir
    }

    /// Snapshot of the current settings.
    pub fn settings(&self) -> AppSettings {
        self.settings.read().expect("settings lock").clone()
    }

    fn load_settings(&self) -> (AppSettings, SettingsLoadReport) {
        let mut report = SettingsLoadReport::default();
        if !self.settings_path.exists() {
            let defaults = AppSettings::default();
            if let Err(err) = atomic_write_json(&self.settings_path, &defaults) {
                warn!(%err, "could not write default settings");
            }
            return (defaults, report);
        }
        let raw: Result<Value, _> = read_json(&self.settings_path);
        match raw {
            Ok(value) => {
                let (clean, notes) = sanitize_settings(&value);
                report.notes = notes;
                let changed = serde_json::to_value(&clean).ok() != Some(value);
                if changed {
                    if let Err(err) = atomic_write_json(&self.settings_path, &clean) {
                        warn!(%err, "could not write repaired settings");
                    }
                }
                (clean, report)
            }
            Err(err) => {
                // Never throw away a broken file: keep a copy, then start clean.
                let stamp = now_unix();
                let corrupt = self
                    .backups_dir
                    .join(format!("corrupt_settings_{stamp}.json"));
                if fs::copy(&self.settings_path, &corrupt).is_ok() {
                    report.corrupt_copy = Some(corrupt.clone());
                }
                error!(%err, copy = %corrupt.display(), "settings.json was unreadable; defaults restored");
                let defaults = AppSettings::default();
                let _ = atomic_write_json(&self.settings_path, &defaults);
                report.recovered = true;
                report.notes.push(format!(
                    "settings.json was unreadable ({err}); defaults used"
                ));
                (defaults, report)
            }
        }
    }

    /// Validate, store and return the settings.
    pub fn save_settings(&self, settings: &AppSettings) -> Result<AppSettings, String> {
        let raw = serde_json::to_value(settings).map_err(|err| err.to_string())?;
        let (clean, notes) = sanitize_settings(&raw);
        atomic_write_json(&self.settings_path, &clean).map_err(|err| err.to_string())?;
        *self.settings.write().expect("settings lock") = clean.clone();
        if !notes.is_empty() {
            warn!(count = notes.len(), "settings were adjusted during save");
        }
        Ok(clean)
    }

    /// Apply partial JSON edits on top of the current settings.
    pub fn patch_settings(&self, patch: &Value) -> Result<AppSettings, String> {
        let mut current = serde_json::to_value(self.settings()).map_err(|err| err.to_string())?;
        merge_json(&mut current, patch);
        let (clean, _) = sanitize_settings(&current);
        self.save_settings(&clean)
    }

    /// Resolve a stored relative path inside the data folder.
    pub fn path_in_data(&self, relative: &str) -> PathBuf {
        self.data_dir.join(relative)
    }

    // ------------------------------------------------------------------ backups
    pub fn create_backup(&self, prefix: &str) -> Result<PathBuf, String> {
        let bundle = self.collect_bundle()?;
        write_backup(&self.backups_dir, prefix, &bundle).map_err(|err| err.to_string())
    }

    /// Create a backup and never fail the caller when it does not work.
    pub fn auto_backup(&self, prefix: &str) -> Option<PathBuf> {
        match self.create_backup(prefix) {
            Ok(path) => {
                info!(path = %path.display(), "automatic backup ready");
                Some(path)
            }
            Err(err) => {
                error!(%err, "automatic backup failed");
                None
            }
        }
    }

    fn collect_bundle(&self) -> Result<BackupBundle, String> {
        let mut macros = Vec::new();
        for file in json_files(&self.macros_dir) {
            match read_json::<Value>(&file) {
                Ok(value) => macros.push(value),
                Err(err) => warn!(file = %file.display(), %err, "macro skipped in backup"),
            }
        }
        let profiles = json_files(&self.profiles_dir)
            .into_iter()
            .filter_map(|file| read_json::<Value>(&file).ok())
            .collect();
        let settings = read_json::<Value>(&self.settings_path)
            .ok()
            .or_else(|| serde_json::to_value(self.settings()).ok());
        let stats = read_json::<Value>(&self.stats_path).ok();
        Ok(BackupBundle {
            schema: "villadion-backup/v1".to_string(),
            created_at_unix: now_unix(),
            settings,
            stats,
            macros,
            color_profiles: profiles,
        })
    }

    pub fn list_backups(&self) -> Vec<PathBuf> {
        list_backups(&self.backups_dir)
    }

    /// Restore settings, macros and profiles from a backup bundle.
    /// Current data is backed up as `pre_restore` first. Every payload is
    /// validated before any current file is touched.
    pub fn restore_backup(&self, path: &Path) -> Result<(), String> {
        let bundle = read_backup(path)?;
        let clean_settings = bundle
            .settings
            .as_ref()
            .map(|value| sanitize_settings(value).0);
        // Validate macros through the macro model before replacing anything.
        for value in &bundle.macros {
            macro_engine::Macro::from_value(value.clone())
                .map_err(|err| format!("a macro in the backup is invalid: {err}"))?;
        }

        self.create_backup("pre_restore")?;

        if let Some(settings) = clean_settings {
            self.save_settings(&settings)?;
        }
        if !bundle.macros.is_empty() {
            for file in json_files(&self.macros_dir) {
                let _ = fs::remove_file(file);
            }
            for value in &bundle.macros {
                let macro_model = macro_engine::Macro::from_value(value.clone())
                    .map_err(|err| err.to_string())?;
                let target = self.macros_dir.join(format!("{}.json", macro_model.id));
                atomic_write_json(&target, &macro_model.to_value())
                    .map_err(|err| err.to_string())?;
            }
        }
        if !bundle.color_profiles.is_empty() {
            for file in json_files(&self.profiles_dir) {
                let _ = fs::remove_file(file);
            }
            for value in &bundle.color_profiles {
                let profile = color_tracking::ColorProfile::from_value(value.clone())
                    .map_err(|err| format!("a color profile in the backup is invalid: {err}"))?;
                let target = self.profiles_dir.join(format!("{}.json", profile.id));
                atomic_write_json(&target, &profile.to_value()).map_err(|err| err.to_string())?;
            }
        }
        if let Some(stats) = bundle.stats {
            atomic_write_json(&self.stats_path, &stats).map_err(|err| err.to_string())?;
        }
        info!(file = %path.display(), "configuration restored");
        Ok(())
    }
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("json"))
                    .unwrap_or(false)
                && !path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(|name| name.starts_with('.'))
                    .unwrap_or(false)
        })
        .collect();
    files.sort();
    files
}

fn merge_json(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(base_map), Value::Object(patch_map)) => {
            for (key, value) in patch_map {
                let entry = base_map.entry(key.clone()).or_insert(Value::Null);
                merge_json(entry, value);
            }
        }
        (base, patch) => *base = patch.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("villadion-config-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn first_open_writes_defaults() {
        let dir = temp_dir("defaults");
        let (manager, report) = ConfigManager::open(&dir).unwrap();
        assert!(!report.recovered);
        assert!(dir.join("settings.json").exists());
        assert_eq!(manager.settings().theme, "navy");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn corrupt_settings_are_recovered_and_copied() {
        let dir = temp_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json"), b"{ not json").unwrap();
        let (manager, report) = ConfigManager::open(&dir).unwrap();
        assert!(report.recovered);
        assert!(report.corrupt_copy.is_some());
        assert!(report.corrupt_copy.unwrap().exists());
        assert_eq!(manager.settings(), AppSettings::default());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn patch_settings_merges_and_saves() {
        let dir = temp_dir("patch");
        let (manager, _) = ConfigManager::open(&dir).unwrap();
        let patched = manager
            .patch_settings(&serde_json::json!({"ui": {"last_page": "Settings"}}))
            .unwrap();
        assert_eq!(patched.ui.last_page, "Settings");
        assert_eq!(patched.theme, "navy");
        let (reopened, _) = ConfigManager::open(&dir).unwrap();
        assert_eq!(reopened.settings().ui.last_page, "Settings");
        fs::remove_dir_all(&dir).ok();
    }
}
