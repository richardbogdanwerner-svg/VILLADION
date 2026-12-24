//! End-to-end tests for Macro Studio projects: graph editing, validation,
//! compilation and execution on the native macro engine.

use std::sync::Arc;
use std::time::{Duration, Instant};

use input_manager::{FailingBackend, InputBackend, InputEvent, InputKind, RecordingBackend};
use macro_compiler::compile;
use macro_engine::{EngineEvent, MacroEngine, MacroState, RunStatus, RuntimeConfig};
use macro_studio::{EditorState, NodeKind, NodeType, Port, Position, Workflow, WorkflowStore};
use villadion_workspace_tests::{FlakyBackend, ScriptedProvider};

fn fast_config() -> RuntimeConfig {
    RuntimeConfig {
        min_input_interval_ms: 0,
        max_cycles_per_minute: 0,
        detection_poll_interval_ms: 5,
        verbose_actions: false,
        scheduling_precision_ms: 5,
    }
}

fn new_editor() -> EditorState {
    EditorState::new(Workflow::new("Studio test"))
}

fn start_and_stop(editor: &EditorState) -> (String, String) {
    let start = editor
        .workflow()
        .start_node()
        .expect("start node")
        .id
        .clone();
    let stop = editor
        .workflow()
        .nodes
        .iter()
        .find(|node| matches!(node.kind, NodeKind::Stop { .. }))
        .expect("stop node")
        .id
        .clone();
    (start, stop)
}

fn add_node(editor: &mut EditorState, kind: NodeKind, x: f32, y: f32) -> String {
    editor
        .add_node(kind, Position::new(x, y))
        .expect("add node")
}

fn key_taps(events: &[InputEvent], key: &str) -> usize {
    events
        .iter()
        .filter(|event| event.kind == InputKind::KeyTap && event.key == key)
        .count()
}

fn wait_idle(engine: &MacroEngine, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if engine.wait_until_idle(Duration::from_millis(20)) {
            return true;
        }
    }
    engine.state() == MacroState::Completed
        || matches!(
            engine.state(),
            MacroState::Failed
                | MacroState::Stopped
                | MacroState::Cancelled
                | MacroState::EmergencyStopped
        )
}

fn assert_accounting(result: &macro_engine::RunResult) {
    assert_eq!(
        result.attempted_actions,
        result.completed_actions + result.failed_actions + result.cancelled_actions,
        "attempted actions must equal completed + failed + cancelled"
    );
    assert_eq!(result.actions_executed, result.completed_actions);
}

#[test]
fn linear_workflow_runs_on_the_native_engine_with_node_tracking() {
    let mut editor = new_editor();
    let (start, stop) = start_and_stop(&editor);
    let key = add_node(&mut editor, NodeType::Key.default_kind(), 220.0, 120.0);
    let wait = add_node(
        &mut editor,
        NodeKind::Wait {
            min_seconds: 0.01,
            max_seconds: 0.01,
        },
        440.0,
        120.0,
    );
    editor.connect(&start, Port::Next, &key).expect("connect");
    editor.connect(&key, Port::Next, &wait).expect("connect");
    editor.connect(&wait, Port::Next, &stop).expect("connect");

    let plan = compile(editor.workflow()).expect("compile");
    assert_eq!(plan.instructions.len(), 3);

    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend.clone(), Arc::new(ScriptedProvider::default()));
    engine.start_plan(plan, fast_config()).expect("start plan");
    assert!(wait_idle(&engine, Duration::from_secs(5)));
    assert_eq!(engine.state(), MacroState::Completed);

    let snapshot = engine.snapshot();
    let result = snapshot.last_result.clone().expect("run result");
    assert_eq!(result.status, RunStatus::Completed);
    assert_eq!(result.failure_category, None);
    assert_eq!(result.failed_actions, 0);
    assert_eq!(result.skipped_actions, 0);
    assert_eq!(result.cancelled_actions, 0);
    assert_eq!(result.completed_actions, 3, "Key, Wait and Stop completed");
    assert_eq!(result.attempted_actions, 3);
    assert_accounting(&result);
    assert_eq!(key_taps(&backend.events(), "1"), 1);

    let events = engine.drain_events();
    assert!(events.iter().any(|event| matches!(
        event,
        EngineEvent::Node { node_id: Some(id), status, .. }
            if id == &key && status == "completed"
    )));
    assert!(events
        .iter()
        .any(|event| matches!(event, EngineEvent::Finished { .. })));
    engine.shutdown();
}

#[test]
fn condition_routes_to_true_and_false_branches() {
    let mut editor = new_editor();
    let (start, stop) = start_and_stop(&editor);
    let condition = add_node(
        &mut editor,
        NodeKind::Condition {
            condition: macro_studio::ConditionSpec::Detection {
                target: macro_studio::DetectionTarget::Template {
                    template: "fish.png".into(),
                },
                min_confidence: 0.5,
            },
        },
        220.0,
        120.0,
    );
    let on_true = add_node(
        &mut editor,
        NodeKind::Key {
            key: "1".into(),
            mode: macro_studio::KeyMode::Tap,
            duration_min: 0.0,
            duration_max: 0.0,
        },
        440.0,
        40.0,
    );
    let on_false = add_node(
        &mut editor,
        NodeKind::Key {
            key: "q".into(),
            mode: macro_studio::KeyMode::Tap,
            duration_min: 0.0,
            duration_max: 0.0,
        },
        440.0,
        200.0,
    );
    editor
        .connect(&start, Port::Next, &condition)
        .expect("start -> condition");
    editor
        .connect(&condition, Port::True, &on_true)
        .expect("true");
    editor
        .connect(&condition, Port::False, &on_false)
        .expect("false");
    editor
        .connect(&on_true, Port::Next, &stop)
        .expect("true -> stop");
    editor
        .connect(&on_false, Port::Next, &stop)
        .expect("false -> stop");
    let plan = compile(editor.workflow()).expect("compile");

    let true_backend = Arc::new(RecordingBackend::new());
    let true_engine = MacroEngine::new(
        true_backend.clone(),
        Arc::new(ScriptedProvider {
            template_detected: true,
            ..Default::default()
        }),
    );
    true_engine
        .start_plan(plan.clone(), fast_config())
        .expect("start true");
    assert!(wait_idle(&true_engine, Duration::from_secs(5)));
    assert_eq!(true_engine.state(), MacroState::Completed);
    let events = true_backend.events();
    assert_eq!(key_taps(&events, "1"), 1);
    assert_eq!(key_taps(&events, "q"), 0);
    let result = true_engine.snapshot().last_result.expect("result");
    assert_eq!(result.failure_category, None);
    assert_accounting(&result);
    true_engine.shutdown();

    let false_backend = Arc::new(RecordingBackend::new());
    let false_engine = MacroEngine::new(
        false_backend.clone(),
        Arc::new(ScriptedProvider {
            template_detected: false,
            ..Default::default()
        }),
    );
    false_engine
        .start_plan(plan, fast_config())
        .expect("start false");
    assert!(wait_idle(&false_engine, Duration::from_secs(5)));
    assert_eq!(false_engine.state(), MacroState::Completed);
    let events = false_backend.events();
    assert_eq!(key_taps(&events, "q"), 1);
    assert_eq!(key_taps(&events, "1"), 0);
    false_engine.shutdown();
}

#[test]
fn image_detection_found_branch_clicks_the_detection_center() {
    let mut editor = new_editor();
    let (start, stop) = start_and_stop(&editor);
    let image = add_node(
        &mut editor,
        NodeKind::ImageDetection {
            template: "fish.png".into(),
            threshold: 0.8,
            timeout_seconds: 1.0,
        },
        220.0,
        120.0,
    );
    let mouse = add_node(
        &mut editor,
        NodeKind::Mouse {
            button: "left".into(),
            clicks: 1,
            aim: macro_studio::Aim::LastDetectionCenter,
        },
        440.0,
        40.0,
    );
    editor.connect(&start, Port::Next, &image).expect("connect");
    editor.connect(&image, Port::Found, &mouse).expect("found");
    editor
        .connect(&image, Port::NotFound, &stop)
        .expect("not found");
    editor
        .connect(&mouse, Port::Next, &stop)
        .expect("mouse -> stop");
    let plan = compile(editor.workflow()).expect("compile");

    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(
        backend.clone(),
        Arc::new(ScriptedProvider {
            template_detected: true,
            ..Default::default()
        }),
    );
    engine.start_plan(plan, fast_config()).expect("start");
    assert!(wait_idle(&engine, Duration::from_secs(5)));
    assert_eq!(engine.state(), MacroState::Completed);
    let events = backend.events();
    assert!(
        events
            .iter()
            .any(|event| event.kind == InputKind::MouseMove && event.key == "20,20"),
        "mouse must move to the matched detection center: {events:?}"
    );
    assert!(events
        .iter()
        .any(|event| event.kind == InputKind::MouseClick && event.key == "left"));
    let result = engine.snapshot().last_result.expect("result");
    assert_eq!(result.status, RunStatus::Completed);
    assert_accounting(&result);
    let engine_events = engine.drain_events();
    assert!(engine_events.iter().any(|event| matches!(
        event,
        EngineEvent::Node { node_id: Some(id), status, .. }
            if id == &mouse && status == "completed"
    )));
    engine.shutdown();
}

#[test]
fn image_detection_not_found_branch_skips_the_found_action() {
    let mut editor = new_editor();
    let (start, stop) = start_and_stop(&editor);
    let image = add_node(
        &mut editor,
        NodeKind::ImageDetection {
            template: "fish.png".into(),
            threshold: 0.8,
            timeout_seconds: 0.05,
        },
        220.0,
        120.0,
    );
    let key = add_node(
        &mut editor,
        NodeKind::Key {
            key: "1".into(),
            mode: macro_studio::KeyMode::Tap,
            duration_min: 0.0,
            duration_max: 0.0,
        },
        440.0,
        40.0,
    );
    editor.connect(&start, Port::Next, &image).expect("connect");
    editor.connect(&image, Port::Found, &key).expect("found");
    editor
        .connect(&image, Port::NotFound, &stop)
        .expect("not found");
    editor
        .connect(&key, Port::Next, &stop)
        .expect("key -> stop");
    let plan = compile(editor.workflow()).expect("compile");

    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(
        backend.clone(),
        Arc::new(ScriptedProvider {
            template_detected: false,
            ..Default::default()
        }),
    );
    engine.start_plan(plan, fast_config()).expect("start");
    assert!(wait_idle(&engine, Duration::from_secs(5)));
    assert_eq!(engine.state(), MacroState::Completed);
    assert_eq!(key_taps(&backend.events(), "1"), 0);
    engine.shutdown();
}

#[test]
fn repeat_node_executes_its_body_exactly_count_times() {
    let mut editor = new_editor();
    let (start, stop) = start_and_stop(&editor);
    let repeat = add_node(&mut editor, NodeKind::Repeat { count: 3 }, 220.0, 120.0);
    let key = add_node(
        &mut editor,
        NodeKind::Key {
            key: "1".into(),
            mode: macro_studio::KeyMode::Tap,
            duration_min: 0.0,
            duration_max: 0.0,
        },
        440.0,
        120.0,
    );
    editor.connect(&start, Port::Next, &repeat).expect("start");
    editor.connect(&repeat, Port::Body, &key).expect("body");
    editor
        .connect(&key, Port::Next, &repeat)
        .expect("loop back");
    editor.connect(&repeat, Port::Done, &stop).expect("done");
    let plan = compile(editor.workflow()).expect("compile");

    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend.clone(), Arc::new(ScriptedProvider::default()));
    engine.start_plan(plan, fast_config()).expect("start");
    assert!(wait_idle(&engine, Duration::from_secs(5)));
    assert_eq!(engine.state(), MacroState::Completed);
    assert_eq!(key_taps(&backend.events(), "1"), 3);
    let result = engine.snapshot().last_result.expect("result");
    assert_eq!(result.status, RunStatus::Completed);
    assert_accounting(&result);
    assert!(result.completed_actions >= 4, "3 keys + stop: {result:?}");
    engine.shutdown();
}

#[test]
fn recovery_node_recovers_a_transient_input_failure() {
    let mut editor = new_editor();
    let (start, stop) = start_and_stop(&editor);
    let recovery = add_node(
        &mut editor,
        NodeKind::Recovery {
            max_retries: 1,
            delay_ms: 0,
        },
        220.0,
        120.0,
    );
    let key = add_node(&mut editor, NodeType::Key.default_kind(), 440.0, 120.0);
    editor
        .connect(&start, Port::Next, &recovery)
        .expect("start");
    editor
        .connect(&recovery, Port::Next, &key)
        .expect("recovery");
    editor.connect(&key, Port::Next, &stop).expect("key");
    let plan = compile(editor.workflow()).expect("compile");

    let backend = Arc::new(FlakyBackend::new(1));
    let engine = MacroEngine::new(backend.clone(), Arc::new(ScriptedProvider::default()));
    engine.start_plan(plan, fast_config()).expect("start");
    assert!(wait_idle(&engine, Duration::from_secs(5)));
    assert_eq!(engine.state(), MacroState::Completed);
    let result = engine.snapshot().last_result.expect("result");
    assert_eq!(result.status, RunStatus::Completed);
    assert_eq!(result.failed_actions, 0);
    assert!(result.recovery_attempts >= 1, "{result:?}");
    assert!(result.recovery_successes >= 1, "{result:?}");
    assert!(result.failure_category.is_none());
    assert_accounting(&result);
    engine.shutdown();
}

#[test]
fn failed_node_is_reported_for_error_visualization() {
    let mut editor = new_editor();
    let (start, stop) = start_and_stop(&editor);
    let key = add_node(&mut editor, NodeType::Key.default_kind(), 220.0, 120.0);
    editor.connect(&start, Port::Next, &key).expect("start");
    editor.connect(&key, Port::Next, &stop).expect("key");
    let plan = compile(editor.workflow()).expect("compile");

    let backend: Arc<dyn InputBackend> = Arc::new(FailingBackend);
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    engine.start_plan(plan, fast_config()).expect("start");
    assert!(wait_idle(&engine, Duration::from_secs(5)));
    assert_eq!(engine.state(), MacroState::Failed);
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.failed_node_id.as_deref(), Some(key.as_str()));
    let result = snapshot.last_result.expect("result");
    assert_eq!(result.status, RunStatus::Failed);
    assert_eq!(result.failure_category.as_deref(), Some("input_error"));
    assert_eq!(result.failed_actions, 1);
    assert_accounting(&result);
    let events = engine.drain_events();
    assert!(events.iter().any(|event| matches!(
        event,
        EngineEvent::Node { node_id: Some(id), status, .. }
            if id == &key && status == "failed"
    )));
    engine.shutdown();
}

#[test]
fn large_workflow_validates_compiles_and_runs() {
    let mut editor = new_editor();
    let (start, stop) = start_and_stop(&editor);
    let mut previous = start.clone();
    let mut wait_ids = Vec::new();
    for index in 0..300 {
        let id = editor
            .add_node(
                NodeKind::Wait {
                    min_seconds: 0.0,
                    max_seconds: 0.0,
                },
                Position::new((index % 10) as f32 * 220.0, (index / 10) as f32 * 110.0),
            )
            .expect("add wait");
        editor
            .connect(&previous, Port::Next, &id)
            .expect("chain connect");
        wait_ids.push(id.clone());
        previous = id;
    }
    editor
        .connect(&previous, Port::Next, &stop)
        .expect("stop connect");

    let issues = editor.validate();
    assert!(
        issues.iter().all(|issue| !issue.is_error()),
        "unexpected validation errors: {issues:?}"
    );
    let plan = compile(editor.workflow()).expect("compile large workflow");
    assert_eq!(plan.instructions.len(), 301);
    assert_eq!(plan.entry, 0);
    for (index, wait_id) in wait_ids.iter().enumerate() {
        assert_eq!(
            plan.instructions[index]
                .source
                .as_ref()
                .and_then(|source| source.node_id.as_deref()),
            Some(wait_id.as_str())
        );
        assert_eq!(plan.instructions[index].next, index + 1);
    }

    let backend = Arc::new(RecordingBackend::new());
    let engine = MacroEngine::new(backend, Arc::new(ScriptedProvider::default()));
    engine.start_plan(plan, fast_config()).expect("start");
    assert!(wait_idle(&engine, Duration::from_secs(10)));
    assert_eq!(engine.state(), MacroState::Completed);
    let result = engine.snapshot().last_result.expect("result");
    assert_eq!(result.status, RunStatus::Completed);
    assert_eq!(result.failure_category, None);
    assert!(
        result.completed_actions >= 301,
        "all 300 waits and the stop must complete: {result:?}"
    );
    assert_accounting(&result);
    engine.shutdown();
}

#[test]
fn edited_project_round_trips_through_the_store_and_compiles() {
    let mut editor = new_editor();
    let (start, stop) = start_and_stop(&editor);
    let key = add_node(&mut editor, NodeType::Key.default_kind(), 220.0, 120.0);
    let wait = add_node(&mut editor, NodeType::Wait.default_kind(), 440.0, 120.0);
    editor.connect(&start, Port::Next, &key).expect("start");
    editor.connect(&key, Port::Next, &wait).expect("key");
    editor.connect(&wait, Port::Next, &stop).expect("wait");
    editor.select_only(&wait);
    editor.copy_selected();
    editor
        .paste(Position::new(0.0, 130.0))
        .expect("paste draft");
    assert!(editor.undo(), "undo the paste before saving");
    editor.mark_saved();
    assert!(!editor.is_dirty());

    let dir = villadion_workspace_tests::temp_dir("studio-store");
    let store = WorkflowStore::open(&dir).expect("store");
    store.save(editor.workflow()).expect("save");
    let mut reader = WorkflowStore::open(&dir).expect("reader");
    let listed = reader.list();
    assert_eq!(listed.len(), 1);
    let loaded = reader.load(&editor.workflow().id).expect("load");
    assert_eq!(&loaded, editor.workflow());
    let reopened = EditorState::new(loaded);
    let plan = compile(reopened.workflow()).expect("compile reopened project");
    assert_eq!(plan.instructions.len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn automation_controller_starts_a_compiled_studio_plan() {
    use automation_controller::{AutomationController, ControllerDeps};
    use hotkey_manager::LocalListener;
    use input_manager::AlwaysFocused;
    use macro_studio::Workflow;
    use villadion_core::frame::SyntheticSource;
    use villadion_core::FrameSource;

    let mut editor = EditorState::new(Workflow::new("Controller studio"));
    let (start, stop) = start_and_stop(&editor);
    let key = add_node(&mut editor, NodeType::Key.default_kind(), 220.0, 120.0);
    editor.connect(&start, Port::Next, &key).expect("start");
    editor.connect(&key, Port::Next, &stop).expect("key");
    let plan = compile(editor.workflow()).expect("compile");

    let dir = villadion_workspace_tests::temp_dir("studio-controller");
    let listener = Arc::new(LocalListener::new());
    let backend = Arc::new(RecordingBackend::new());
    let source: Arc<dyn FrameSource> = Arc::new(SyntheticSource::new(64, 48));
    let controller = AutomationController::new(ControllerDeps {
        data_dir: dir.clone(),
        source,
        backend: backend.clone(),
        hotkey_listener: listener,
        focus: Arc::new(AlwaysFocused),
    })
    .expect("controller starts");

    controller
        .core()
        .start_plan(plan)
        .expect("studio plan accepted");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        controller.tick();
        if !controller.core().engine().is_active() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    controller.tick();
    let status = controller.status();
    assert_eq!(status.engine.state, MacroState::Completed);
    assert_eq!(
        status.engine.last_result.as_ref().map(|r| r.status),
        Some(RunStatus::Completed)
    );
    assert_eq!(status.stats_summary.completed, 1);
    assert_eq!(key_taps(&backend.events(), "1"), 1);
    controller.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
