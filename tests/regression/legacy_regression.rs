//! Regression tests: compatibility with the legacy Python-era data files,
//! configuration recovery, backup restore and diagnostics behaviour.

use std::fs;

use macro_engine::{Action, Macro, MacroRepository, MacroState, OnNotFound, OnTimeout};
use villadion_configuration::{sanitize_settings, AppSettings, ConfigManager};
use villadion_core::frame::SyntheticSource;
use villadion_core::FrameSource;

fn workspace_root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn legacy_example_macros_still_parse_and_validate() {
    let root = workspace_root();
    for name in ["cast_and_reel.json", "wait_for_bite_alert.json"] {
        let path = root.join("examples").join(name);
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
        let model = Macro::from_json(&text).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert!(!model.name.is_empty());
        assert!(!model.actions.is_empty());
        // Round trip through JSON keeps every action and parameter.
        let again = Macro::from_value(model.to_value()).unwrap();
        assert_eq!(model.actions, again.actions);
        assert_eq!(model.repeat_count, again.repeat_count);
        assert_eq!(model.id, again.id);
    }
    let bite = Macro::from_json(
        &fs::read_to_string(root.join("examples/wait_for_bite_alert.json")).unwrap(),
    )
    .unwrap();
    match &bite.actions[2] {
        Action::ImageCondition {
            template,
            on_not_found,
            on_found,
            ..
        } => {
            assert_eq!(template, "bite_alert.png");
            assert_eq!(*on_not_found, OnNotFound::Stop);
            assert_eq!(*on_found, macro_engine::OnFound::Click);
        }
        other => panic!("unexpected action: {other:?}"),
    }
}

#[test]
fn legacy_settings_shapes_are_accepted_and_clamped() {
    // A minimal legacy settings object without the newer sections.
    let legacy = serde_json::json!({
        "version": 1,
        "theme": "navy",
        "ui": {"last_page": "Fishing Macro", "page_transitions": true},
        "hotkeys": {"emergency_stop": "<F8>", "stop_macro": "f9", "pause_resume": "f10"},
        "automation": {"min_input_interval_ms": 120, "max_cycles_per_minute": 30, "detection_poll_interval_ms": 250},
        "safety": {"start_countdown_seconds": 3, "pause_on_focus_loss": true, "target_window_title": "Roblox"},
        "fishing": {"cast_key": "1", "reel_key": "1", "cast_delay_min": 2.5, "cast_delay_max": 1.5},
        "image_detection": {"threshold": 0.82, "timeout_seconds": 5.0},
        "logging": {"level": "info"},
        "startup": {"backup_on_launch": true}
    });
    let (clean, notes) = sanitize_settings(&legacy);
    assert!(notes.is_empty(), "legacy notes: {notes:?}");
    assert_eq!(clean.ui.last_page, "Fishing Macro");
    assert_eq!(clean.hotkeys.emergency_stop, "f8");
    assert_eq!(clean.fishing.cast_delay_min, 1.5, "ranges are ordered");
    assert_eq!(clean.fishing.cast_delay_max, 2.5);
    assert_eq!(clean.logging.level, "INFO");
    assert_eq!(
        clean.image_detection.color_fps, 10.0,
        "new fields get defaults"
    );
    // Defaults themselves must not produce notes.
    let (_, default_notes) =
        sanitize_settings(&serde_json::to_value(AppSettings::default()).unwrap());
    assert!(default_notes.is_empty(), "{default_notes:?}");
}

#[test]
fn corrupt_data_files_are_preserved_not_deleted() {
    let dir = villadion_workspace_tests::temp_dir("recovery");
    // Corrupt settings.
    fs::write(dir.join("settings.json"), b"\xff\xfe broken").unwrap();
    let (manager, report) = ConfigManager::open(&dir).unwrap();
    assert!(report.recovered);
    let copy = report.corrupt_copy.expect("corrupt copy path");
    assert!(copy.exists(), "the broken file must be kept");
    assert_eq!(manager.settings(), AppSettings::default());

    // Corrupt macro file is moved aside and listed as a warning.
    fs::create_dir_all(dir.join("macros")).unwrap();
    fs::write(dir.join("macros/broken.json"), b"{oops").unwrap();
    let mut repo = MacroRepository::open(dir.join("macros")).unwrap();
    assert!(repo.list().is_empty());
    assert_eq!(repo.warnings.len(), 1);
    assert!(dir.join("macros/broken.json.corrupt").exists());

    // Corrupt statistics file is preserved.
    fs::write(dir.join("stats.json"), b"not json").unwrap();
    let stats = monitoring::StatisticsStore::open(dir.join("stats.json"));
    assert!(stats.records().is_empty());
    assert!(dir.join("stats.json.corrupt").exists());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn backup_restore_round_trip_through_config_manager() {
    let dir = villadion_workspace_tests::temp_dir("backup");
    let (manager, _) = ConfigManager::open(&dir).unwrap();
    let mut settings = manager.settings();
    settings.theme = "graphite".into();
    manager.save_settings(&settings).unwrap();

    let mut macros = MacroRepository::open(dir.join("macros")).unwrap();
    macros.seed_defaults().unwrap();
    let original_names: Vec<String> = macros.list().into_iter().map(|m| m.name).collect();
    let store = color_tracking::ProfileStore::open(dir.join("color_profiles")).unwrap();
    let profile =
        color_tracking::ColorProfile::new("Gold", color_tracking::Rgb::new(255, 200, 0)).unwrap();
    store.save(&profile).unwrap();

    let backup = manager.create_backup("regression").unwrap();
    assert!(backup.exists());

    // Change everything.
    settings.theme = "midnight".into();
    manager.save_settings(&settings).unwrap();
    for name in &original_names {
        let model = macros.list().into_iter().find(|m| &m.name == name).unwrap();
        macros.delete(&model.id).unwrap();
    }
    let store = color_tracking::ProfileStore::open(dir.join("color_profiles")).unwrap();
    assert!(store.delete(&profile.id).unwrap());

    manager.restore_backup(&backup).unwrap();
    let (reopened, _) = ConfigManager::open(&dir).unwrap();
    assert_eq!(reopened.settings().theme, "graphite");
    let mut repo = MacroRepository::open(dir.join("macros")).unwrap();
    let names: Vec<String> = repo.list().into_iter().map(|m| m.name).collect();
    assert_eq!(names.len(), original_names.len());
    let mut store = color_tracking::ProfileStore::open(dir.join("color_profiles")).unwrap();
    let profiles = store.list();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].name, "Gold");
    // A pre-restore backup was written.
    assert!(manager.list_backups().len() >= 2);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn vision_actions_json_shape_is_stable() {
    // Guard against accidental schema changes of the new color actions.
    let text = r#"{
        "schema": "villadion-macro/v1",
        "name": "Color regression",
        "repeat_count": 0,
        "actions": [
            {"type": "wait_color_appears", "params": {"profile": "Red", "timeout_seconds": 8.0, "on_timeout": "stop"}},
            {"type": "wait_color_disappears", "params": {"profile": "Red", "timeout_seconds": 3.0, "on_timeout": "skip_next"}},
            {"type": "check_detection_status", "params": {"profile": "Red", "min_confidence": 0.6, "on_detected": "continue", "on_not_detected": "stop"}},
            {"type": "wait_tracking_id", "params": {"profile": "Red", "tracking_id": 5, "timeout_seconds": 2.0, "on_timeout": "continue"}},
            {"type": "stop", "params": {}}
        ]
    }"#;
    let model = Macro::from_json(text).unwrap();
    assert_eq!(model.actions.len(), 5);
    match &model.actions[0] {
        Action::WaitColorAppears { on_timeout, .. } => assert_eq!(*on_timeout, OnTimeout::Stop),
        other => panic!("unexpected {other:?}"),
    }
    let value = model.to_value();
    assert_eq!(value["actions"][3]["params"]["tracking_id"], 5);
    assert_eq!(value["schema"], "villadion-macro/v1");
    // The state machine labels stay stable for logs and the UI.
    assert_eq!(MacroState::Idle.as_str(), "IDLE");
    assert_eq!(MacroState::Stopped.as_str(), "STOPPED");
    assert_eq!(MacroState::Cancelled.as_str(), "CANCELLED");
    assert_eq!(MacroState::Failed.as_str(), "FAILED");
    assert_eq!(MacroState::EmergencyStopped.as_str(), "EMERGENCY_STOPPED");
}

#[test]
fn diagnostics_mask_credentials_and_source_stubs_fail_honestly() {
    assert_eq!(
        diagnostics::redact("token=abc123 user=bob"),
        "token=*** user=bob"
    );
    assert_eq!(diagnostics::redact("password: hunter2"), "password: ***");
    // A failing frame source reports an error instead of a fake frame.
    let source = villadion_core::frame::FailingSource;
    assert!(source.capture().is_err());
    let ok = SyntheticSource::new(8, 8).capture().unwrap();
    assert_eq!((ok.width, ok.height), (8, 8));
}
