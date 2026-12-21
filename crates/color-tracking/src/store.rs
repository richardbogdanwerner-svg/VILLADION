//! Persistent color profile storage (one JSON file per profile).

use std::fs;
use std::path::{Path, PathBuf};

use tracing::{info, warn};
use villadion_core::io::{atomic_write_json, read_json};
use villadion_core::Result as CoreResult;

use crate::profile::{new_profile_id, ColorProfile, ProfileError};

pub struct ProfileStore {
    directory: PathBuf,
    /// Files that could not be read during the last `list` call.
    pub warnings: Vec<String>,
}

impl ProfileStore {
    pub fn open(directory: impl Into<PathBuf>) -> CoreResult<Self> {
        let directory = directory.into();
        fs::create_dir_all(&directory)?;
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
            "profile".to_string()
        } else {
            safe
        };
        self.directory.join(format!("{safe}.json"))
    }

    fn files(&self) -> Vec<PathBuf> {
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

    /// List every valid profile. A corrupt file is moved aside, not deleted.
    pub fn list(&mut self) -> Vec<ColorProfile> {
        self.warnings.clear();
        let mut profiles = Vec::new();
        for file in self.files() {
            match read_json::<serde_json::Value>(&file) {
                Ok(value) => match ColorProfile::from_value(value) {
                    Ok(profile) => profiles.push(profile),
                    Err(err) => self.report_corrupt(&file, &err.to_string()),
                },
                Err(err) => self.report_corrupt(&file, &err.to_string()),
            }
        }
        profiles.sort_by_key(|p| p.name.to_lowercase());
        profiles
    }

    fn report_corrupt(&mut self, file: &Path, reason: &str) {
        let message = format!("profile {} skipped: {reason}", file.display());
        warn!("{message}");
        self.warnings.push(message);
        let backup = file.with_extension("json.corrupt");
        if !backup.exists() {
            let _ = fs::rename(file, backup);
        }
    }

    pub fn load(&self, id: &str) -> Result<Option<ColorProfile>, ProfileError> {
        let path = self.path_for(id);
        if !path.exists() {
            return Ok(None);
        }
        let value =
            read_json(&path).map_err(|err| ProfileError::InvalidInterval(err.to_string()))?;
        Ok(Some(ColorProfile::from_value(value)?))
    }

    /// Validate and write a profile atomically.
    pub fn save(&self, profile: &ColorProfile) -> Result<PathBuf, ProfileError> {
        profile.validate()?;
        let target = self.path_for(&profile.id);
        atomic_write_json(&target, &profile.to_value())
            .map_err(|err| ProfileError::InvalidInterval(err.to_string()))?;
        info!(path = %target.display(), name = %profile.name, "color profile saved");
        Ok(target)
    }

    pub fn delete(&self, id: &str) -> std::io::Result<bool> {
        let path = self.path_for(id);
        if path.exists() {
            fs::remove_file(path)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Copy a profile under a new id and a unique name.
    pub fn duplicate(&self, profile: &ColorProfile) -> Result<ColorProfile, ProfileError> {
        let existing: Vec<String> = self
            .clone_names()
            .into_iter()
            .map(|n| n.to_lowercase())
            .collect();
        let mut name = format!("{} copy", profile.name);
        let mut counter = 2;
        while existing.contains(&name.to_lowercase()) || name.len() > 64 {
            name = format!("{} copy {counter}", profile.name);
            counter += 1;
            if counter > 100 {
                name = format!("{} copy", &profile.name[..profile.name.len().min(50)]);
                break;
            }
        }
        let mut clone = profile.clone();
        clone.id = new_profile_id();
        clone.name = name.chars().take(64).collect();
        self.save(&clone)?;
        Ok(clone)
    }

    fn clone_names(&self) -> Vec<String> {
        let mut store = ProfileStore {
            directory: self.directory.clone(),
            warnings: Vec::new(),
        };
        store.list().into_iter().map(|p| p.name).collect()
    }

    /// Import a profile from a JSON file, giving it a fresh id when needed.
    pub fn import_file(&self, path: &Path) -> Result<ColorProfile, ProfileError> {
        let text = fs::read_to_string(path)
            .map_err(|err| ProfileError::InvalidInterval(format!("could not read file: {err}")))?;
        let mut profile = ColorProfile::from_json(&text)?;
        if self.path_for(&profile.id).exists() {
            profile.id = new_profile_id();
        }
        self.save(&profile)?;
        Ok(profile)
    }

    /// Export a profile to a JSON file.
    pub fn export_file(&self, profile: &ColorProfile, path: &Path) -> CoreResult<()> {
        atomic_write_json(path, &profile.to_value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hsv::Rgb;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("villadion-profiles-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn save_list_duplicate_delete() {
        let dir = temp_dir("crud");
        let mut store = ProfileStore::open(&dir).unwrap();
        let profile = ColorProfile::new("Fish", Rgb::new(0, 255, 0)).unwrap();
        store.save(&profile).unwrap();
        let listed = store.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Fish");

        let copy = store.duplicate(&profile).unwrap();
        assert_ne!(copy.id, profile.id);
        assert!(copy.name.starts_with("Fish copy"));
        assert_eq!(store.list().len(), 2);

        assert!(store.delete(&profile.id).unwrap());
        assert_eq!(store.list().len(), 1);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn corrupt_profile_is_moved_aside() {
        let dir = temp_dir("corrupt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("broken.json"), b"{not json").unwrap();
        let mut store = ProfileStore::open(&dir).unwrap();
        assert!(store.list().is_empty());
        assert_eq!(store.warnings.len(), 1);
        assert!(dir.join("broken.json.corrupt").exists());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn export_import_round_trip() {
        let dir = temp_dir("export");
        let store = ProfileStore::open(dir.join("profiles")).unwrap();
        let profile = ColorProfile::new("Gold", Rgb::new(255, 200, 0)).unwrap();
        let export_path = dir.join("gold.json");
        store.export_file(&profile, &export_path).unwrap();
        let imported = store.import_file(&export_path).unwrap();
        assert_eq!(imported.name, "Gold");
        assert_eq!(imported.intervals, profile.intervals);
        fs::remove_dir_all(&dir).ok();
    }
}
