//! Integration tests for the macro engine state machine, worker lifecycle,
//! input cleanup and detection actions. All inputs are deterministic.

use std::sync::Arc;
use std::time::{Duration, Instant};

use input_manager::{FailingBackend, InputKind, RecordingBackend};
use macro_engine::{
    Action, Branch, CompiledPlan, Instruction, KeyMode, Macro, MacroEngine, MacroState, OnFound,
    OnNotFound, OnTimeout, Op, RunStatus, RuntimeConfig, SourceRef, TerminalStatus, PLAN_SCHEMA,
};
use villadion_workspace_tests::{quick_macro, FlakyBackend, ScriptedProvider};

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
    assert_eq!(engine.state(), MacroState::Stopped);
    assert_eq!(
        engine.snapshot().last_result.unwrap().status,
        RunStatus::Stopped
    );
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
    // The click must land on the detected match, not on the current cursor.
    assert!(backend
        .events()
        .iter()
        .any(|e| e.kind == InputKind::MouseMove && e.key == "20,20"));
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
    assert_eq!(result.status, RunStatus::Cancelled);
    assert!(
        result.reason.contains("did not appear"),
        "{}",
        result.reason
    );
    assert_eq!(engine.state(), MacroState::Cancelled);
    assert_eq!(
        result.failure_category.as_deref(),
        Some("detection_condition_not_met")
    );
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

fn recovery_plan(max_retries: u32) -> CompiledPlan {
    CompiledPlan {
        schema: PLAN_SCHEMA.into(),
        macro_id: "recovery".into(),
        macro_name: "Recovery".into(),
        repeat_count: 1,
        entry: 0,
        repeat_slots: 0,
        instructions: vec![
            Instruction {
                source: None,
                op: Op::Recovery {
                    max_retries,
                    delay_ms: 0,
                },
                next: 1,
            },
            Instruction {
                source: Some(SourceRef {
                    node_id: Some("n1".into()),
                    action_index: None,
                    label: "Tap".into(),
                }),
                op: Op::Key {
                    key: "1".into(),
                    mode: KeyMode::Tap,
                    duration_min: 0.0,
                    duration_max: 0.0,
                },
                next: 2,
            },
            Instruction {
                source: Some(SourceRef {
                    node_id: Some("n2".into()),
                    action_index: None,
                    label: "Stop".into(),
                }),
                op: Op::Stop {
                    status: TerminalStatus::Completed,
                    category: None,
                    reason: "done".into(),
                },
                next: 3,
            },
        ],
    }
}

#[test]
fn user_stop_reports_stopped_and_counts_a_cancelled_action() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Long wait",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 5.0,
            max_seconds: 5.0,
        }],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    assert!(wait_for_state(
        &engine,
        MacroState::Running,
        Duration::from_secs(1)
    ));
    std::thread::sleep(Duration::from_millis(25));
    assert!(engine.stop("test stop"));
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(engine.state(), MacroState::Stopped);
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Stopped);
    assert_eq!(result.failure_category.as_deref(), Some("user_stop"));
    assert_eq!(result.attempted_actions, 1);
    assert_eq!(result.completed_actions, 0);
    assert_eq!(result.cancelled_actions, 1);
    assert_eq!(result.failed_actions, 0);
    engine.shutdown();
}

#[test]
fn timeout_stop_is_cancelled_and_never_completed() {
    let engine = MacroEngine::new(
        Arc::new(RecordingBackend::new()),
        Arc::new(ScriptedProvider::default()),
    );
    let model = Macro::create(
        "Missing image",
        "",
        1,
        vec![Action::ImageCondition {
            template: "bite.png".into(),
            threshold: 0.8,
            timeout_seconds: 0.02,
            on_found: OnFound::Continue,
            on_not_found: OnNotFound::Stop,
        }],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(engine.state(), MacroState::Cancelled);
    let snapshot = engine.snapshot();
    let result = snapshot.last_result.unwrap();
    assert_eq!(result.status, RunStatus::Cancelled);
    assert_eq!(
        result.failure_category.as_deref(),
        Some("detection_condition_not_met")
    );
    assert!(result.reason.contains("not found"));
    assert_eq!(result.attempted_actions, 1);
    assert_eq!(result.completed_actions, 1, "the condition check completed");
    assert_eq!(result.cancelled_actions, 0);
    assert_eq!(
        snapshot.failure_category.as_deref(),
        Some("detection_condition_not_met")
    );
    engine.shutdown();
}

#[test]
fn skip_next_reports_the_skipped_action_without_counting_it_as_executed() {
    let engine = MacroEngine::new(
        Arc::new(RecordingBackend::new()),
        Arc::new(ScriptedProvider::default()),
    );
    let model = Macro::create(
        "Skip next",
        "",
        1,
        vec![
            Action::ImageCondition {
                template: "bite.png".into(),
                threshold: 0.8,
                timeout_seconds: 0.02,
                on_found: OnFound::Continue,
                on_not_found: OnNotFound::SkipNext,
            },
            Action::Wait {
                min_seconds: 5.0,
                max_seconds: 5.0,
            },
            Action::Stop,
        ],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Completed);
    assert_eq!(result.attempted_actions, 2, "condition + stop only");
    assert_eq!(result.completed_actions, 2);
    assert_eq!(result.skipped_actions, 1);
    assert_eq!(
        result.attempted_actions,
        result.completed_actions + result.failed_actions + result.cancelled_actions
    );
    engine.shutdown();
}

#[test]
fn bounded_recovery_succeeds_after_transient_failure() {
    let backend = Arc::new(FlakyBackend::new(1));
    let engine = MacroEngine::new(backend.clone(), Arc::new(ScriptedProvider::default()));
    engine.start_plan(recovery_plan(2), fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(engine.state(), MacroState::Completed);
    let snapshot = engine.snapshot();
    let result = snapshot.last_result.unwrap();
    assert_eq!(result.status, RunStatus::Completed);
    assert_eq!(result.recovery_attempts, 1);
    assert_eq!(result.recovery_successes, 1);
    assert_eq!(result.failed_actions, 0);
    assert_eq!(result.attempted_actions, 2);
    assert_eq!(result.completed_actions, 2);
    assert_eq!(snapshot.recovery_events.len(), 2);
    assert!(snapshot.recovery_events.last().unwrap().success);
    let events = engine.drain_events();
    assert!(events
        .iter()
        .any(|e| matches!(e, macro_engine::EngineEvent::Recovery { success: true, .. })));
    engine.shutdown();
}

#[test]
fn bounded_recovery_stops_after_the_limit_and_fails() {
    let engine = MacroEngine::new(
        Arc::new(FailingBackend),
        Arc::new(ScriptedProvider::default()),
    );
    engine.start_plan(recovery_plan(2), fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(engine.state(), MacroState::Failed);
    let snapshot = engine.snapshot();
    let result = snapshot.last_result.unwrap();
    assert_eq!(result.status, RunStatus::Failed);
    assert_eq!(result.failure_category.as_deref(), Some("input_error"));
    assert_eq!(result.recovery_attempts, 2, "exactly the configured limit");
    assert_eq!(result.recovery_successes, 0);
    assert_eq!(result.attempted_actions, 1);
    assert_eq!(result.failed_actions, 1);
    assert_eq!(result.completed_actions, 0);
    assert_eq!(snapshot.failed_node_id.as_deref(), Some("n1"));
    assert!(result.reason.contains("Input failed"));
    engine.shutdown();
}

#[test]
fn unsupported_plan_action_fails_explicitly() {
    let engine = MacroEngine::new(
        Arc::new(RecordingBackend::new()),
        Arc::new(ScriptedProvider::default()),
    );
    let plan = CompiledPlan {
        schema: PLAN_SCHEMA.into(),
        macro_id: "unsupported".into(),
        macro_name: "Unsupported".into(),
        repeat_count: 1,
        entry: 0,
        repeat_slots: 0,
        instructions: vec![Instruction {
            source: Some(SourceRef {
                node_id: Some("legacy-node".into()),
                action_index: None,
                label: "Legacy unknown action".into(),
            }),
            op: Op::Unsupported {
                kind: "teleport".into(),
                reason: "no native implementation".into(),
            },
            next: 1,
        }],
    };
    engine.start_plan(plan, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(engine.state(), MacroState::Failed);
    let snapshot = engine.snapshot();
    let result = snapshot.last_result.unwrap();
    assert_eq!(result.status, RunStatus::Failed);
    assert_eq!(
        result.failure_category.as_deref(),
        Some("unsupported_action")
    );
    assert_eq!(result.failed_actions, 1);
    assert_eq!(result.completed_actions, 0);
    assert!(snapshot
        .last_error
        .as_deref()
        .unwrap_or("")
        .contains("Unsupported action 'teleport'"));
    engine.shutdown();
}

#[test]
fn unknown_legacy_action_type_is_rejected_at_validation() {
    let value = serde_json::json!({
        "name": "Bad macro",
        "actions": [{"type": "teleport", "params": {}}]
    });
    let error = Macro::from_value(value).unwrap_err().to_string();
    assert!(error.contains("unknown action type 'teleport'"), "{error}");
}

#[test]
fn overall_timeout_stops_a_long_running_macro() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Long wait",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 5.0,
            max_seconds: 5.0,
        }],
    )
    .unwrap();

    let started = Instant::now();
    engine
        .start_with_timeout(model, fast_config(), Some(Duration::from_millis(50)))
        .unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert!(started.elapsed() < Duration::from_secs(2));

    let snapshot = engine.snapshot();
    assert_eq!(snapshot.state, MacroState::Cancelled);
    let result = snapshot.last_result.expect("run result");
    assert_eq!(result.status, RunStatus::TimedOut);
    assert_eq!(result.failure_category.as_deref(), Some("timeout"));
    assert_eq!(result.cancelled_actions, 1);
}

#[test]
fn overall_timeout_can_be_passed_through_execution_options() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Long wait",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 5.0,
            max_seconds: 5.0,
        }],
    )
    .unwrap();

    engine
        .start_with_options(
            model,
            fast_config(),
            macro_engine::ExecutionOptions {
                overall_timeout: Some(Duration::from_millis(50)),
            },
        )
        .unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(
        engine.snapshot().last_result.unwrap().status,
        RunStatus::TimedOut
    );
}

#[test]
fn invalid_overall_timeout_is_rejected() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = quick_macro("Quick", 1);

    let zero = engine.start_with_timeout(model.clone(), fast_config(), Some(Duration::ZERO));
    assert!(zero.is_err());
    assert!(zero.unwrap_err().to_string().contains("greater than zero"));

    let too_long = engine.start_with_timeout(model, fast_config(), Some(Duration::from_secs(3601)));
    assert!(too_long.is_err());
    assert!(too_long.unwrap_err().to_string().contains("at most 3600"));
}

#[test]
fn macro_without_timeout_behaves_as_before() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = quick_macro("Quick", 1);
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_eq!(
        engine.snapshot().last_result.unwrap().status,
        RunStatus::Completed
    );
}

fn assert_engine_accounting(result: &macro_engine::RunResult) {
    assert_eq!(
        result.attempted_actions,
        result.completed_actions + result.failed_actions + result.cancelled_actions,
        "attempted actions must equal completed + failed + cancelled"
    );
    assert_eq!(result.actions_executed, result.completed_actions);
    assert!(
        result.skipped_actions <= result.completed_actions,
        "skipped actions cannot exceed completed actions"
    );
    assert!(
        result.recovery_successes <= result.recovery_attempts,
        "recovery successes cannot exceed recovery attempts"
    );
}

#[test]
fn accounting_stays_consistent_for_failed_runs() {
    let engine = MacroEngine::new(
        Arc::new(FailingBackend),
        Arc::new(ScriptedProvider::default()),
    );
    engine
        .start(quick_macro("Fails", 1), fast_config())
        .unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Failed);
    assert_eq!(result.attempted_actions, 1);
    assert_eq!(result.completed_actions, 0);
    assert_eq!(result.failed_actions, 1);
    assert_eq!(result.cancelled_actions, 0);
    assert_engine_accounting(&result);
    engine.shutdown();
}

#[test]
fn accounting_stays_consistent_for_emergency_runs() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Loop",
        "",
        0,
        vec![Action::Wait {
            min_seconds: 0.1,
            max_seconds: 0.1,
        }],
    )
    .unwrap();
    engine.start(model, fast_config()).unwrap();
    assert!(wait_for_state(
        &engine,
        MacroState::Running,
        Duration::from_secs(1)
    ));
    std::thread::sleep(Duration::from_millis(20));
    assert!(engine.emergency_stop());
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::EmergencyStopped);
    assert_eq!(result.attempted_actions, 1);
    assert_eq!(result.completed_actions, 0);
    assert_eq!(result.cancelled_actions, 1);
    assert_engine_accounting(&result);
    engine.shutdown();
}

#[test]
fn accounting_stays_consistent_for_timed_out_runs() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Long wait",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 5.0,
            max_seconds: 5.0,
        }],
    )
    .unwrap();
    engine
        .start_with_timeout(model, fast_config(), Some(Duration::from_millis(50)))
        .unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::TimedOut);
    assert_eq!(result.attempted_actions, 1);
    assert_eq!(result.completed_actions, 0);
    assert_eq!(result.cancelled_actions, 1);
    assert_engine_accounting(&result);
    engine.shutdown();
}

#[test]
fn accounting_stays_consistent_for_skipped_runs() {
    let engine = MacroEngine::new(
        Arc::new(RecordingBackend::new()),
        Arc::new(ScriptedProvider::default()),
    );
    let model = Macro::create(
        "Skip on missing",
        "",
        1,
        vec![
            Action::ImageCondition {
                template: "bite.png".into(),
                threshold: 0.8,
                timeout_seconds: 0.02,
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
    engine.start(model, fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.attempted_actions, 1);
    assert_eq!(result.completed_actions, 1);
    assert_eq!(result.skipped_actions, 1);
    assert_engine_accounting(&result);
    engine.shutdown();
}

#[test]
fn accounting_stays_consistent_for_recovery_runs() {
    let backend = Arc::new(FlakyBackend::new(1));
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    engine.start_plan(recovery_plan(2), fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Completed);
    assert_eq!(result.recovery_attempts, 1);
    assert_eq!(result.recovery_successes, 1);
    assert_eq!(result.attempted_actions, 2);
    assert_eq!(result.completed_actions, 2);
    assert_eq!(result.failed_actions, 0);
    assert_engine_accounting(&result);
    engine.shutdown();

    let engine = MacroEngine::new(
        Arc::new(FailingBackend),
        Arc::new(ScriptedProvider::default()),
    );
    engine.start_plan(recovery_plan(2), fast_config()).unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Failed);
    assert_eq!(result.recovery_attempts, 2);
    assert_eq!(result.recovery_successes, 0);
    assert_eq!(result.attempted_actions, 1);
    assert_eq!(result.completed_actions, 0);
    assert_eq!(result.failed_actions, 1);
    assert_engine_accounting(&result);
    engine.shutdown();
}

#[test]
fn accounting_stays_consistent_across_sequential_runs() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    engine
        .start(quick_macro("First", 1), fast_config())
        .unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    assert_engine_accounting(&engine.snapshot().last_result.unwrap());

    engine
        .start(quick_macro("Second", 1), fast_config())
        .unwrap();
    assert!(engine.wait_until_idle(Duration::from_secs(3)));
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.total_runs, 2);
    assert_eq!(snapshot.total_actions, 4);
    assert_engine_accounting(&snapshot.last_result.unwrap());
    engine.shutdown();
}

#[test]
fn overall_timeout_fires_while_paused() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Long wait",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 5.0,
            max_seconds: 5.0,
        }],
    )
    .unwrap();
    engine
        .start_with_timeout(model, fast_config(), Some(Duration::from_millis(200)))
        .unwrap();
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
    assert!(engine.wait_until_idle(Duration::from_secs(2)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::TimedOut);
    assert_eq!(engine.state(), MacroState::Cancelled);
    engine.shutdown();
}

#[test]
fn overall_timeout_resume_before_deadline_completes() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Short wait",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 0.05,
            max_seconds: 0.05,
        }],
    )
    .unwrap();
    engine
        .start_with_timeout(model, fast_config(), Some(Duration::from_secs(1)))
        .unwrap();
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
    std::thread::sleep(Duration::from_millis(20));
    assert!(engine.resume());
    assert!(engine.wait_until_idle(Duration::from_secs(2)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Completed);
    engine.shutdown();
}

#[test]
fn overall_timeout_after_manual_stop_preserves_stopped() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Long wait",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 5.0,
            max_seconds: 5.0,
        }],
    )
    .unwrap();
    engine
        .start_with_timeout(model, fast_config(), Some(Duration::from_millis(50)))
        .unwrap();
    assert!(wait_for_state(
        &engine,
        MacroState::Running,
        Duration::from_secs(1)
    ));
    std::thread::sleep(Duration::from_millis(10));
    assert!(engine.stop("manual stop"));
    // Wait long enough for the overall timeout to have expired too.
    assert!(engine.wait_until_idle(Duration::from_secs(1)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Stopped);
    assert_eq!(result.failure_category.as_deref(), Some("user_stop"));
    engine.shutdown();
}

#[test]
fn overall_timeout_after_emergency_stop_preserves_emergency() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Loop",
        "",
        0,
        vec![Action::Wait {
            min_seconds: 0.1,
            max_seconds: 0.1,
        }],
    )
    .unwrap();
    engine
        .start_with_timeout(model, fast_config(), Some(Duration::from_millis(50)))
        .unwrap();
    assert!(wait_for_state(
        &engine,
        MacroState::Running,
        Duration::from_secs(1)
    ));
    std::thread::sleep(Duration::from_millis(10));
    assert!(engine.emergency_stop());
    assert!(engine.wait_until_idle(Duration::from_secs(1)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::EmergencyStopped);
    engine.shutdown();
}

#[test]
fn paused_timeout_releases_held_key() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend.clone(), Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Hold key",
        "",
        1,
        vec![Action::Key {
            key: "1".into(),
            mode: KeyMode::Hold,
            duration_min: 5.0,
            duration_max: 5.0,
        }],
    )
    .unwrap();
    engine
        .start_with_timeout(model, fast_config(), Some(Duration::from_millis(100)))
        .unwrap();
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
    assert!(engine.wait_until_idle(Duration::from_secs(2)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::TimedOut);
    let events = backend.events();
    assert!(events
        .iter()
        .any(|e| { e.kind == input_manager::InputKind::KeyDown && e.key == "1" }));
    assert!(events
        .iter()
        .any(|e| { e.kind == input_manager::InputKind::KeyUp && e.key == "1" }));
    engine.shutdown();
}

#[test]
fn repeated_pause_resume_with_overall_timeout() {
    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    let model = Macro::create(
        "Short wait",
        "",
        1,
        vec![Action::Wait {
            min_seconds: 0.2,
            max_seconds: 0.2,
        }],
    )
    .unwrap();
    engine
        .start_with_timeout(model, fast_config(), Some(Duration::from_secs(1)))
        .unwrap();
    for _ in 0..3 {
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
        std::thread::sleep(Duration::from_millis(10));
        assert!(engine.resume());
    }
    assert!(engine.wait_until_idle(Duration::from_secs(2)));
    let result = engine.snapshot().last_result.unwrap();
    assert_eq!(result.status, RunStatus::Completed);
    engine.shutdown();
}
