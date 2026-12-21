//! Configuration backups stored as JSON bundles.
//!
//! A backup holds settings, statistics, every macro file and every color
//! profile. Files are written atomically. Up to ten backups are kept.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{info, warn};
use villadion_core::io::{atomic_write_json, read_json};

pub const BACKUP_KEEP: usize = 10;
const BACKUP_PREFIX: &str = "villadion_";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupBundle {
    pub schema: String,
    pub created_at_unix: u64,
    pub settings: Option<Value>,
    pub stats: Option<Value>,
    pub macros: Vec<Value>,
    pub color_profiles: Vec<Value>,
}

impl BackupBundle {
    pub fn is_empty(&self) -> bool {
        self.settings.is_none()
            && self.stats.is_none()
            && self.macros.is_empty()
            && self.color_profiles.is_empty()
    }
}

pub fn list_backups(backups_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(backups_dir) else {
        return Vec::new();
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("json"))
                .unwrap_or(false)
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(|name| name.starts_with(BACKUP_PREFIX))
                    .unwrap_or(false)
        })
        .map(|path| {
            let modified = fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            (modified, path)
        })
        .collect();
    files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    files.into_iter().map(|(_, path)| path).collect()
}

pub fn write_backup(
    backups_dir: &Path,
    prefix: &str,
    bundle: &BackupBundle,
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(backups_dir)?;
    let safe: String = prefix
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let safe = if safe.is_empty() {
        "backup".to_string()
    } else {
        safe
    };
    let stamp = bundle.created_at_unix;
    let mut candidate = backups_dir.join(format!("{BACKUP_PREFIX}{safe}_{stamp}.json"));
    let mut counter = 2;
    while candidate.exists() {
        candidate = backups_dir.join(format!("{BACKUP_PREFIX}{safe}_{stamp}_{counter}.json"));
        counter += 1;
    }
    atomic_write_json(&candidate, bundle).map_err(|err| std::io::Error::other(err.to_string()))?;
    prune_backups(backups_dir);
    info!(file = %candidate.display(), "backup created");
    Ok(candidate)
}

pub fn prune_backups(backups_dir: &Path) {
    for old in list_backups(backups_dir).into_iter().skip(BACKUP_KEEP) {
        if let Err(err) = fs::remove_file(&old) {
            warn!(file = %old.display(), %err, "could not prune old backup");
        }
    }
}

pub fn read_backup(path: &Path) -> Result<BackupBundle, String> {
    let bundle: BackupBundle =
        read_json(path).map_err(|err| format!("could not read backup: {err}"))?;
    if bundle.schema != "villadion-backup/v1" {
        return Err(format!("unsupported backup schema: {}", bundle.schema));
    }
    if bundle.is_empty() {
        return Err("the backup does not contain settings, macros or profiles".into());
    }
    Ok(bundle)
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_round_trip_and_prune() {
        let dir = std::env::temp_dir().join(format!("villadion-backups-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        let bundle = BackupBundle {
            schema: "villadion-backup/v1".into(),
            created_at_unix: 100,
            settings: Some(serde_json::json!({"theme": "navy"})),
            stats: None,
            macros: vec![serde_json::json!({"name": "m"})],
            color_profiles: vec![],
        };
        let first = write_backup(&dir, "manual", &bundle).unwrap();
        let loaded = read_backup(&first).unwrap();
        assert_eq!(loaded.macros.len(), 1);
        for i in 0..12 {
            let mut b = bundle.clone();
            b.created_at_unix = 1000 + i;
            write_backup(&dir, "auto", &b).unwrap();
        }
        assert_eq!(list_backups(&dir).len(), BACKUP_KEEP);
        fs::remove_dir_all(&dir).ok();
    }
}
