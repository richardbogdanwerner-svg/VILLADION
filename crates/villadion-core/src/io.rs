//! Atomic JSON file helpers.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::errors::Result;

/// Write JSON through a temporary file in the same folder, then rename.
/// A crash can never leave a half-written settings file.
pub fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let payload = serde_json::to_vec_pretty(value)?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("data");
    let temp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    {
        let mut handle = File::create(&temp)?;
        handle.write_all(&payload)?;
        handle.write_all(b"\n")?;
        handle.sync_all()?;
    }
    fs::rename(&temp, path)?;
    Ok(())
}

/// Read and parse a JSON file. A UTF-8 BOM is accepted.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    Ok(serde_json::from_str(text)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_json() {
        let dir = std::env::temp_dir().join(format!("villadion-io-{}", std::process::id()));
        let path = dir.join("sample.json");
        let value = serde_json::json!({"a": 1, "b": [true, "x"]});
        atomic_write_json(&path, &value).unwrap();
        let back: serde_json::Value = read_json(&path).unwrap();
        assert_eq!(back, value);
        assert!(!dir
            .join(format!(".sample.json.{}.tmp", std::process::id()))
            .exists());
        fs::remove_dir_all(&dir).ok();
    }
}
