//! Integration tests for the automation controller: subsystem wiring, hotkeys,
//! settings, backups, statistics and emergency stop.

use std::sync::Arc;
use std::time::{Duration, Instant};

use automation_controller::{AutomationController, ControllerDeps};
use hotkey_manager::LocalListener;
use input_manager::{AlwaysFocused, RecordingBackend};
use macro_engine::{Action, MacroState, RunStatus};
use villadion_core::frame::SyntheticSource;
use villadion_core::FrameSource;

fn build_controller(
    tag: &str,
) -> (
    AutomationController,
    Arc<LocalListener>,
    Arc<RecordingBackend>,
    std::path::PathBuf,
) {
    let dir = villadion_workspace_tests::temp_dir(tag);
    let listener = Arc::new(LocalListener::new());
    let backend = Arc::new(RecordingBackend::new());
    let source: Arc<dyn FrameSource> = Arc::new(SyntheticSource::new(64, 48));
    let controller = AutomationController::new(ControllerDeps {
        data_dir: dir.clone(),
        source,
        backend: backend.clone(),
        hotkey_listener: listener.clone(),
        focus: Arc::new(AlwaysFocused),
    })
    .expect("controller starts");
    (controller, listener, backend, dir)
}

fn wait_finished(controller: &AutomationController, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        controller.tick();
        if !controller.core().engine().is_active() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn controller_boots_with_defaults_and_real_status() {
    let (controller, listener, _backend, dir) = build_controller("boot");
    let status = controller.status();
    assert_eq!(status.engine.state, MacroState::Idle);
    assert_eq!(status.source_name, "synthetic");
    assert_eq!(status.source_resolution, Some((64, 48)));
    assert!(status.capture_running);
    assert!(
        status.hotkey_status.contains("registered"),
        "{}",
        status.hotkey_status
    );
    assert!(status.hotkeys.iter().any(|h| h.contains("f8")));
    assert!(controller.data_dir().join("settings.json").exists());
    // Starter macros were seeded into the macro folder.
    let macros = macro_engine::MacroRepository::open(dir.join("macros")).unwrap();
    let mut repo = macros;
    assert!(repo.list().len() >= 2);

    // Sample metrics through a real tick.
    std::thread::sleep(Duration::from_millis(80));
    controller.tick();
    let metrics = controller.status().metrics.expect("metrics sample");
    assert!(
        metrics.frames_captured > 0,
        "the capture thread must push real frames"
    );
    assert_eq!(metrics.worker_status, "idle");

    // Local hotkey injection triggers a registered action (no macro active: no state change).
    assert!(listener.inject_key("f9").is_some());
    assert_eq!(controller.status().engine.state, MacroState::Idle);
    controller.shutdown();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn run_is_recorded_and_emergency_hotkey_stops_it() {
    let (controller, listener, backend, dir) = build_controller("run");
    let core = controller.core();
    let quick = villadion_workspace_tests::quick_macro("Quick", 1);
    core.start_macro(quick).unwrap();
    assert!(wait_finished(&controller, Duration::from_secs(3)));
    controller.tick();
    let status = controller.status();
    assert_eq!(status.engine.state, MacroState::Completed);
    assert_eq!(
        status.engine.last_result.unwrap().status,
        RunStatus::Completed
    );
    assert_eq!(status.stats_summary.total_runs, 1);
    assert_eq!(status.stats_summary.completed, 1);
    assert_eq!(controller.core().statistics().records().len(), 1);
    assert!(!backend.events().is_empty());

    // A long loop macro is ended by the emergency-stop hotkey.
    let looping = macro_engine::Macro::create(
        "Loop",
        "",
        0,
        vec![Action::Wait {
            min_seconds: 0.05,
            max_seconds: 0.05,
        }],
    )
    .unwrap();
    core.start_macro(looping).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while controller.core().engine().state() != MacroState::Running && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(controller.core().engine().state(), MacroState::Running);
    assert_eq!(
        listener.inject_key("f8"),
        Some(hotkey_manager::HotkeyAction::EmergencyStop)
    );
    assert!(wait_finished(&controller, Duration::from_secs(3)));
    controller.tick();
    assert_eq!(
        controller
            .core()
            .engine()
            .snapshot()
            .last_result
            .unwrap()
            .status,
        RunStatus::EmergencyStopped
    );
    assert_eq!(controller.status().stats_summary.emergency_stopped, 1);
    controller.shutdown();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn settings_patch_persists_clamps_and_restore_backup() {
    let (controller, listener, _backend, dir) = build_controller("settings");
    // Invalid values are clamped, not silently dropped.
    let patched = controller
        .patch_settings(&serde_json::json!({
            "theme": "graphite",
            "image_detection": {"threshold": 5.0, "timeout_seconds": -3.0},
            "fishing": {"cast_key": "2", "reel_key": "2", "cast_delay_min": 1.0, "cast_delay_max": 2.0}
        }))
        .unwrap();
    assert_eq!(patched.theme, "graphite");
    assert!((patched.image_detection.threshold - 0.99).abs() < 1e-9);
    assert_eq!(patched.image_detection.timeout_seconds, 0.0);
    assert_eq!(patched.fishing.cast_key, "2");

    // The change is on disk.
    let (reopened, _) = villadion_configuration::ConfigManager::open(&dir).unwrap();
    assert_eq!(reopened.settings().theme, "graphite");

    // Hotkey change re-registers on the local listener.
    controller
        .patch_settings(&serde_json::json!({"hotkeys": {"emergency_stop": "f1", "stop_macro": "f2", "pause_resume": "f3"}}))
        .unwrap();
    assert_eq!(
        listener.inject_key("f1"),
        Some(hotkey_manager::HotkeyAction::EmergencyStop)
    );
    assert_eq!(
        listener.inject_key("f8"),
        None,
        "the old key must be unregistered"
    );

    // Backup then break settings then restore.
    let backup = controller.backup_now("test").unwrap();
    controller
        .patch_settings(&serde_json::json!({"theme": "midnight", "fishing": {"cast_key": "9"}}))
        .unwrap();
    assert_eq!(controller.settings().theme, "midnight");
    controller.restore_backup(&backup).unwrap();
    assert_eq!(controller.settings().theme, "graphite");
    assert_eq!(controller.settings().fishing.cast_key, "2");
    assert!(
        controller.list_backups().len() >= 2,
        "pre_restore backup must exist"
    );

    // A broken backup file is rejected and current data is left intact.
    let broken = dir.join("broken_backup.json");
    std::fs::write(&broken, b"{not json").unwrap();
    assert!(controller.restore_backup(&broken).is_err());
    assert_eq!(controller.settings().theme, "graphite");
    controller.shutdown();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn fishing_macro_generation_uses_settings() {
    let (controller, _listener, _backend, dir) = build_controller("fishing");
    controller
        .patch_settings(&serde_json::json!({
            "fishing": {
                "cast_key": "e",
                "reel_key": "e",
                "cast_delay_min": 1.0,
                "cast_delay_max": 1.5,
                "reel_hold_min": 0.5,
                "reel_hold_max": 0.8,
                "cycle_delay_min": 0.4,
                "cycle_delay_max": 0.6,
                "repeat_count": 4
            }
        }))
        .unwrap();
    let generated = controller
        .generate_fishing_macro(Some("bite_alert.png".into()))
        .unwrap();
    assert_eq!(generated.repeat_count, 4);
    assert_eq!(generated.actions.len(), 5);
    assert!(matches!(
        generated.actions[2],
        Action::ImageCondition { .. }
    ));
    let mut repo = macro_engine::MacroRepository::open(dir.join("macros")).unwrap();
    let found = repo.list().into_iter().find(|m| m.id == generated.id);
    assert!(
        found.is_some(),
        "the generated macro must be saved to the library"
    );
    controller.shutdown();
    std::fs::remove_dir_all(&dir).ok();
}
