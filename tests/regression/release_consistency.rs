//! Version and configuration-version consistency checks for VILLADION 4.0.0.

use std::fs;
use std::path::PathBuf;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn workspace_version_is_4_0_0_everywhere() {
    assert_eq!(env!("CARGO_PKG_VERSION"), "4.0.0");
    assert_eq!(villadion_core::APP_VERSION, "4.0.0");
    let root = workspace_root();
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains("version = \"4.0.0\""),
        "workspace version must be 4.0.0"
    );
    for entry in fs::read_dir(root.join("crates")).unwrap() {
        let path = entry.unwrap().path().join("Cargo.toml");
        if !path.exists() {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("version.workspace = true") || text.contains("version = \"4.0.0\""),
            "{} must inherit or use version 4.0.0",
            path.display()
        );
    }
    let app_manifest = fs::read_to_string(root.join("app/villadion-desktop/Cargo.toml")).unwrap();
    assert!(app_manifest.contains("version.workspace = true"));
}

#[test]
fn studio_last_page_is_kept_in_settings() {
    for page in [
        "Dashboard",
        "Macro Studio",
        "Custom Macro Studio",
        "CUSTOM MACRO STUDIO",
    ] {
        let (clean, _) = villadion_configuration::sanitize_settings(&serde_json::json!({
            "ui": {"last_page": page}
        }));
        assert_eq!(clean.ui.last_page, page);
    }
    let (fallback, notes) = villadion_configuration::sanitize_settings(&serde_json::json!({
        "ui": {"last_page": "Unknown Page"}
    }));
    assert_eq!(fallback.ui.last_page, "Dashboard");
    assert!(notes.iter().any(|note| note.contains("last page")));
}
