//! Application data folder resolution.

use std::fs;
use std::path::{Path, PathBuf};

use crate::errors::Result;

pub const APP_NAME: &str = "VILLADION";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DATA_DIR_ENV: &str = "VILLADION_DATA_DIR";

/// Resolve the folder for settings, macros, profiles, logs and backups.
///
/// Priority:
/// 1. `VILLADION_DATA_DIR` environment variable.
/// 2. `VILLADIONData` next to the executable when the `portable.flag` file exists.
/// 3. The per-user application data folder of the operating system.
pub fn app_data_dir() -> PathBuf {
    if let Ok(value) = std::env::var(DATA_DIR_ENV) {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable.flag").exists() {
                return dir.join("VILLADIONData");
            }
        }
    }
    platform_data_dir().join(APP_NAME)
}

#[cfg(target_os = "windows")]
fn platform_data_dir() -> PathBuf {
    match std::env::var("APPDATA") {
        Ok(base) if !base.trim().is_empty() => PathBuf::from(base),
        _ => home_dir().join("AppData").join("Roaming"),
    }
}

#[cfg(target_os = "macos")]
fn platform_data_dir() -> PathBuf {
    home_dir().join("Library").join("Application Support")
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_data_dir() -> PathBuf {
    match std::env::var("XDG_DATA_HOME") {
        Ok(base) if !base.trim().is_empty() => PathBuf::from(base),
        _ => home_dir().join(".local").join("share"),
    }
}

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// Create a directory (and parents) when it does not exist yet.
pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_override_wins() {
        let dir = std::env::temp_dir().join("villadion-paths-test");
        // The env var is process-wide; this test only runs in its own binary in
        // practice, so it is safe to set and restore.
        std::env::set_var(DATA_DIR_ENV, &dir);
        assert_eq!(app_data_dir(), dir);
        std::env::remove_var(DATA_DIR_ENV);
    }
}
