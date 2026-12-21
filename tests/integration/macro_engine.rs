//! Integration tests for the macro engine state machine, worker lifecycle,
//! input cleanup and detection actions. All inputs are deterministic.

use std::sync::Arc;
use std::time::{Duration, Instant};

use input_manager::{FailingBackend, InputKind, RecordingBackend};
use macro_engine::{
    Action, Branch, KeyMode, Macro, MacroEngine, MacroState, OnFound, OnNotFound, OnTimeout,
    RunStatus, RuntimeConfig,
};
use villadion_workspace_tests::{quick_macro, ScriptedProvider};

fn fast_config() -> RuntimeConfig {
    RuntimeConfig {
        min_input_interval_ms: 0,
        max_cycles_per_minute: 0,
        detection_poll_interval_ms: 10,
        verbose_actions: false,
        scheduling_precision_ms: 5,
    }
}

fn wait_for_state(engine: &MacroEngine, wanted: MacroState, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if engine.state() == wanted {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    engine.state() == wanted
}

#[test]
fn finite_macro_completes_and_records_statistics() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend.clone(), Arc::new(ScriptedProvider::default()));
    let model = quick_macro("Two cycles", 2);
    engine.start(model.clone(), fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(5)));
    assert_eq!(engine.state(), MacroState::Completed);
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.macro_name.as_deref(), Some("Two cycles"));
    assert_eq!(snapshot.cycle, 2);
    assert_eq!(snapshot.actions_executed, 4);
    let result = snapshot.last_result.expect("run result");
    assert_eq!(result.status, RunStatus::Completed);
    assert_eq!(result.cycles, 2);
    assert_eq!(result.actions_executed, 4);
    let events = engine.drain_events();
    assert!(events
        .iter()
        .any(|e| matches!(e, macro_engine::EngineEvent::Finished { .. })));
    let taps = backend
        .events()
        .iter()
        .filter(|e| e.kind == InputKind::KeyTap && e.key == "1")
        .count();
    assert_eq!(taps, 2);
    engine.shutdown();
}

#[test]
fn start_is_rejected_while_running_and_allowed_after_stop() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let slow = Macro::create(
        "Slow",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 1.0,
            max_seconds: 1.0,
        }],
    )
    .unwrap();
    engine.start(slow.clone(), fast_config()).unwrap();
    assert!(wait_for_state(
        &engine,
        MacroState::Running,
        Duration::from_secs(2)
    ));
    let second = engine.start(slow.clone(), fast_config());
    assert!(
        second.is_err(),
        "a second start must be rejected while active"
    );
    assert!(engine.stop("test stop"));
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(engine.state(), MacroState::Completed);
    // Starting again after STOPPED is valid.
    engine
        .start(quick_macro("After stop", 1), fast_config())
        .unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(
        engine.snapshot().last_result.unwrap().status,
        RunStatus::Completed
    );
    engine.shutdown();
}

#[test]
fn invalid_macro_is_rejected_before_start() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let bad = Macro {
        id: "x".into(),
        name: String::new(),
        description: String::new(),
        repeat_count: 1,
        actions: vec![Action::Stop],
        created_at: String::new(),
        updated_at: String::new(),
    };
    assert!(engine.start(bad, fast_config()).is_err());
    assert_eq!(engine.state(), MacroState::Idle);
    assert!(!engine.pause());
    assert!(!engine.resume());
    assert!(!engine.stop("nothing to stop"));
    assert!(!engine.emergency_stop());
}

#[test]
fn pause_and_resume_exclude_paused_time() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Wait macro",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 0.06,
            max_seconds: 0.06,
        }],
    )
    .unwrap();
    let wall = Instant::now();
    engine.start(model, fast_config()).unwrap();
    assert!(wait_for_state(
        &engine,
        MacroState::Running,
        Duration::from_secs(1)
    ));
    assert!(engine.pause());
    assert!(wait_for_state(
        &engine,
        MacroState::Paused,
        Duration::from_secs(1)
    ));
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        engine.state(),
        MacroState::Paused,
        "worker must stay paused"
    );
    assert!(engine.resume());
    assert_eq!(engine.state(), MacroState::Running);
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let wall_elapsed = wall.elapsed().as_secs_f64();
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Completed);
    assert!(
        wall_elapsed >= 0.29,
        "test must actually pause: wall {wall_elapsed}"
    );
    assert!(
        result.elapsed_seconds < wall_elapsed - 0.18,
        "paused time must not count as run time: run {} wall {}",
        result.elapsed_seconds,
        wall_elapsed
    );
    engine.shutdown();
}

#[test]
fn stop_during_hold_releases_the_key() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend.clone(), Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Hold",
        "",
        1,
        vec![Action::Key {
            key: "w".into(),
            mode: KeyMode::Hold,
            duration_min: 5.0,
            duration_max: 5.0,
        }],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while backend
        .events()
        .iter()
        .all(|e| e.kind != InputKind::KeyDown)
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(backend
        .events()
        .iter()
        .any(|e| e.kind == InputKind::KeyDown && e.key == "w"));
    assert!(engine.stop("stop during hold"));
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let events = backend.events();
    let downs = events
        .iter()
        .filter(|e| e.kind == InputKind::KeyDown && e.key == "w")
        .count();
    let ups = events
        .iter()
        .filter(|e| e.kind == InputKind::KeyUp && e.key == "w")
        .count();
    assert_eq!(downs, 1);
    assert_eq!(ups, 1, "the held key must be released on stop: {events:?}");
    assert_eq!(
        engine.snapshot().last_result.unwrap().status,
        RunStatus::Stopped
    );
    engine.shutdown();
}

#[test]
fn emergency_stop_reports_emergency_status() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let loop_macro = Macro::create(
        "Loop",
        "",
        0,
        vec![Action::Wait {
            min_seconds: 0.03,
            max_seconds: 0.03,
        }],
    )
    .unwrap();
    engine.start(loop_macro, fast_config()).unwrap();
    assert!(wait_for_state(
        &engine,
        MacroState::Running,
        Duration::from_secs(1)
    ));
    std::thread::sleep(Duration::from_millis(50));
    assert!(engine.emergency_stop());
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::EmergencyStopped);
    assert!(result.reason.to_lowercase().contains("emergency"));
    assert_eq!(engine.state(), MacroState::EmergencyStopped);
    assert_eq!(engine.snapshot().cancellation_status, "emergency stop");
    engine.shutdown();
}

#[test]
fn input_failure_moves_engine_to_error_state() {
    let engine = MacroEngine::new(
        Arc::new(FailingBackend),
        Arc::new(ScriptedProvider::default()),
    );
    engine
        .start(quick_macro("Fails", 1), fast_config())
        .unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(engine.state(), MacroState::Failed);
    let snapshot = engine.snapshot();
    let result = snapshot.last_result.unwrap();
    assert_eq!(result.status, RunStatus::Failed);
    assert!(result.reason.contains("Input failed"));
    assert!(snapshot.last_error.unwrap().contains("Input failed"));
    // ERROR can start again (for example after the input problem is solved).
    let again = engine.start(quick_macro("Retry", 1), fast_config());
    assert!(again.is_ok());
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    engine.shutdown();
}

#[test]
fn repeated_start_stop_cycles_are_stable() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend.clone(), Arc::new(ScriptedProvider::default()));
    for i in 0..8 {
        engine
            .start(quick_macro(&format!("Run {i}"), 1), fast_config())
            .unwrap();
        assert!(
            engine.wait_until_idle(Duration::from_secs(3)),
            "run {i} did not finish"
        );
        assert_eq!(engine.state(), MacroState::Completed);
        assert_eq!(
            engine.snapshot().last_result.unwrap().status,
            RunStatus::Completed
        );
    }
    assert_eq!(engine.snapshot().total_runs, 8);
    assert_eq!(
        backend
            .events()
            .iter()
            .filter(|e| e.kind == InputKind::KeyTap)
            .count(),
        8
    );
    engine.shutdown();
}

#[test]
fn image_condition_click_and_skip_next() {
    // Found -> click the match.
    let backend = Arc::new(RecordingBackend::new());
    let provider = Arc::new(ScriptedProvider {
        template_detected: true,
        ..Default::default()
    });
    let engine = MacroEngine::new(backend.clone(), provider);
    let model = Macro::create(
        "Click on found",
        "",
        1,
        vec![
            Action::ImageCondition {
                template: "bite.png".into(),
                threshold: 0.8,
                timeout_seconds: 0.2,
                on_found: OnFound::Click,
                on_not_found: OnNotFound::Stop,
            },
            Action::Stop,
        ],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(
        engine.snapshot().last_result.unwrap().status,
        RunStatus::Completed
    );
    assert!(backend
        .events()
        .iter()
        .any(|e| e.kind == InputKind::MouseClick && e.key == "left"));
    engine.shutdown();

    // Missing -> skip the next (long) wait.
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Skip on missing",
        "",
        1,
        vec![
            Action::ImageCondition {
                template: "bite.png".into(),
                threshold: 0.8,
                timeout_seconds: 0.05,
                on_found: OnFound::Continue,
                on_not_found: OnNotFound::SkipNext,
            },
            Action::Wait {
                min_seconds: 5.0,
                max_seconds: 5.0,
            },
        ],
    )
    .unwrap();
    let started = Instant::now();
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the wait action must be skipped"
    );
    assert_eq!(
        engine.snapshot().last_result.unwrap().status,
        RunStatus::Completed
    );
    engine.shutdown();
}

#[test]
fn detection_errors_never_count_as_detected() {
    let backend = Arc::new(RecordingBackend::new());
    let provider = Arc::new(ScriptedProvider {
        template_detected: true,
        color_detected: true,
        tracking_detected: true,
        force_error: true,
    });
    let engine = MacroEngine::new(backend, provider);
    let model = Macro::create(
        "Error detection",
        "",
        1,
        vec![Action::ImageCondition {
            template: "bite.png".into(),
            threshold: 0.8,
            timeout_seconds: 0.05,
            on_found: OnFound::Click,
            on_not_found: OnNotFound::Stop,
        }],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let snapshot = engine.snapshot();
    assert!(snapshot.last_detection.as_ref().unwrap().error.is_some());
    assert!(!snapshot.last_detection.as_ref().unwrap().detected);
    assert!(snapshot.errors >= 1);
    let result = snapshot.last_result.unwrap();
    assert!(result.reason.contains("not found"));
    engine.shutdown();
}

#[test]
fn color_actions_wait_detect_and_branch() {
    // Color never appears: timeout stops the macro cleanly.
    let engine = MacroEngine::new(
        Arc::new(RecordingBackend::new()),
        Arc::new(ScriptedProvider::default()),
    );
    let model = Macro::create(
        "Color timeout",
        "",
        1,
        vec![Action::WaitColorAppears {
            profile: "Red".into(),
            timeout_seconds: 0.05,
            on_timeout: OnTimeout::Stop,
        }],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Completed);
    assert!(
        result.reason.contains("did not appear"),
        "{}",
        result.reason
    );
    assert_eq!(engine.state(), MacroState::Completed);
    assert!(
        engine.snapshot().detection_polls >= 2,
        "must poll more than once before timeout"
    );
    engine.shutdown();

    // Color present: wait completes and tracking id check passes.
    let engine = MacroEngine::new(
        Arc::new(RecordingBackend::new()),
        Arc::new(ScriptedProvider {
            color_detected: true,
            ..Default::default()
        }),
    );
    let model = Macro::create(
        "Color success",
        "",
        1,
        vec![
            Action::DetectColor {
                profile: "Red".into(),
            },
            Action::WaitColorAppears {
                profile: "Red".into(),
                timeout_seconds: 0.5,
                on_timeout: OnTimeout::Stop,
            },
            Action::WaitTrackingId {
                profile: "Red".into(),
                tracking_id: 42,
                timeout_seconds: 0.5,
                on_timeout: OnTimeout::Stop,
            },
            Action::CheckDetectionStatus {
                template: None,
                profile: Some("Red".into()),
                min_confidence: 0.5,
                on_detected: Branch::Continue,
                on_not_detected: Branch::Stop,
            },
            Action::WaitColorDisappears {
                profile: "Red".into(),
                timeout_seconds: 0.05,
                on_timeout: OnTimeout::SkipNext,
            },
            Action::Wait {
                min_seconds: 5.0,
                max_seconds: 5.0,
            },
        ],
    )
    .unwrap();
    let started = Instant::now();
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Completed);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "skip_next must skip the 5 s wait"
    );
    assert!(engine.snapshot().last_detection.is_some());
    engine.shutdown();
}

#[test]
fn repeat_expands_the_next_action_only() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend.clone(), Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Repeat",
        "",
        1,
        vec![
            Action::Repeat { count: 3 },
            Action::Key {
                key: "q".into(),
                mode: KeyMode::Tap,
                duration_min: 0.0,
                duration_max: 0.0,
            },
            Action::Stop,
        ],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let taps = backend
        .events()
        .iter()
        .filter(|e| e.kind == InputKind::KeyTap && e.key == "q")
        .count();
    assert_eq!(taps, 3);
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Completed);
    assert_eq!(result.actions_executed, 4, "3 keys + 1 stop action");
    engine.shutdown();
}

#[test]
fn reliability_monitor_records_measured_action_timing() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Timed wait",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 0.06,
            max_seconds: 0.06,
        }],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.completed_actions, 1);
    assert_eq!(snapshot.failed_actions, 0);
    assert_eq!(snapshot.cancellation_status, "none");
    assert!(
        snapshot.average_action_duration_ms >= 55.0,
        "average action duration must come from the real wait: {}",
        snapshot.average_action_duration_ms
    );
    let timing = snapshot.last_action_timing.expect("timing record");
    assert_eq!(timing.action_index, 0);
    let requested = timing.requested_delay_ms.expect("requested delay");
    let actual = timing.actual_delay_ms.expect("actual delay");
    assert!((requested - 60.0).abs() < 0.001, "requested {requested}");
    assert!(
        actual >= requested,
        "actual {actual} < requested {requested}"
    );
    assert!(timing.execution_ms >= actual);
    let expected_overhead = (actual - requested).max(0.0);
    assert!((timing.scheduling_overhead_ms - expected_overhead).abs() < 0.001);
    assert_eq!(timing.missed_deadline, expected_overhead > 5.0);
    assert_eq!(snapshot.missed_deadlines, u64::from(timing.missed_deadline));
    assert!(
        timing.action_label.starts_with("Wait - "),
        "label was {}",
        timing.action_label
    );
    engine.shutdown();
}
