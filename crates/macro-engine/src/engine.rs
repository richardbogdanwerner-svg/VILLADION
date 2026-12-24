//! Macro execution engine: a dedicated worker thread that executes a
//! validated `CompiledPlan` with deterministic state transitions, honest
//! action accounting, pause/resume/stop, emergency stop, bounded recovery,
//! detection actions and input cleanup.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use rand::Rng;
use serde::{Deserialize, Serialize};
use tracing::{debug, error, info, warn};
use villadion_events::EventBus;
use vision_engine::{DetectionProvider, DetectionResult};

use input_manager::{InputBackend, InputStateManager};

use crate::errors::{MacroError, MacroResult};
use crate::model::Macro;
use crate::plan::{
    compile_macro, CompiledPlan, ConditionSpec, DetectionTarget, Instruction, MouseAim, Op,
    SourceRef, TerminalStatus,
};
use crate::state::MacroState;

/// Runtime parameters that come from the configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeConfig {
    pub min_input_interval_ms: u64,
    pub max_cycles_per_minute: u32,
    pub detection_poll_interval_ms: u64,
    pub verbose_actions: bool,
    /// Maximum lateness that still counts as an on-time wake-up, in ms.
    /// Also the sleep slice used while waiting for a deadline.
    pub scheduling_precision_ms: u64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            min_input_interval_ms: 120,
            max_cycles_per_minute: 30,
            detection_poll_interval_ms: 250,
            verbose_actions: true,
            scheduling_precision_ms: 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunStatus {
    Completed,
    Stopped,
    Cancelled,
    EmergencyStopped,
    Failed,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    pub macro_id: String,
    pub macro_name: String,
    pub status: RunStatus,
    pub reason: String,
    pub cycles: u32,
    /// Successfully completed actions. Kept for compatibility with old records.
    pub actions_executed: u64,
    pub errors: u64,
    pub elapsed_seconds: f64,
    /// Every action that was started, including failed and cancelled ones.
    pub attempted_actions: u64,
    pub completed_actions: u64,
    pub failed_actions: u64,
    pub skipped_actions: u64,
    pub cancelled_actions: u64,
    /// `None` on success; otherwise a stable category such as `input_error`,
    /// `detection_condition_not_met`, `user_stop` or `emergency_stop`.
    pub failure_category: Option<String>,
    pub recovery_attempts: u64,
    pub recovery_successes: u64,
}

/// Timing record of one executed action. All values come from `Instant`
/// measurements on the worker thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionTiming {
    pub action_index: usize,
    pub action_label: String,
    /// Studio node id when the plan came from a workflow graph.
    pub node_id: Option<String>,
    /// Requested delay for wait and key-hold actions (ms).
    pub requested_delay_ms: Option<f64>,
    /// Measured delay between the start of the wait and wake-up (ms).
    pub actual_delay_ms: Option<f64>,
    /// Time spent inside the action (ms).
    pub execution_ms: f64,
    /// Lateness of the deadline wake-up, never negative (ms).
    pub scheduling_overhead_ms: f64,
    /// True when the wake-up was later than the scheduling tolerance.
    pub missed_deadline: bool,
}

/// One bounded recovery attempt record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecoveryEvent {
    pub node_id: Option<String>,
    pub label: String,
    pub attempt: u32,
    pub max_retries: u32,
    pub success: bool,
    pub message: String,
}

/// Thread-safe view of the engine used by UI and monitoring.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub state: MacroState,
    pub state_reason: String,
    pub macro_id: Option<String>,
    pub macro_name: Option<String>,
    pub cycle: u32,
    pub repeat_count: u32,
    pub action_index: Option<usize>,
    pub action_label: String,
    /// Node id of the action that is running now (studio workflows).
    pub current_node_id: Option<String>,
    /// Node id of the action that failed in the current or last run.
    pub failed_node_id: Option<String>,
    pub elapsed_seconds: f64,
    pub actions_executed: u64,
    pub attempted_actions: u64,
    pub completed_actions: u64,
    pub failed_actions: u64,
    pub skipped_actions: u64,
    pub cancelled_actions: u64,
    pub input_events: u64,
    pub detection_polls: u64,
    pub errors: u64,
    pub failure_category: Option<String>,
    pub last_detection: Option<DetectionResult>,
    pub last_error: Option<String>,
    pub last_result: Option<RunResult>,
    pub total_runs: u64,
    pub total_actions: u64,
    pub average_action_duration_ms: f64,
    pub last_action_timing: Option<ActionTiming>,
    pub missed_deadlines: u64,
    /// "none", "stop requested", "emergency stop" or "cancelled".
    pub cancellation_status: String,
    pub recovery_attempts: u64,
    pub recovery_successes: u64,
    pub recovery_events: Vec<RecoveryEvent>,
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            state: MacroState::Idle,
            state_reason: "Ready".into(),
            macro_id: None,
            macro_name: None,
            cycle: 0,
            repeat_count: 0,
            action_index: None,
            action_label: String::new(),
            current_node_id: None,
            failed_node_id: None,
            elapsed_seconds: 0.0,
            actions_executed: 0,
            attempted_actions: 0,
            completed_actions: 0,
            failed_actions: 0,
            skipped_actions: 0,
            cancelled_actions: 0,
            input_events: 0,
            detection_polls: 0,
            errors: 0,
            failure_category: None,
            last_detection: None,
            last_error: None,
            last_result: None,
            total_runs: 0,
            total_actions: 0,
            average_action_duration_ms: 0.0,
            last_action_timing: None,
            missed_deadlines: 0,
            cancellation_status: "none".into(),
            recovery_attempts: 0,
            recovery_successes: 0,
            recovery_events: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineEvent {
    StateChanged {
        state: MacroState,
        reason: String,
    },
    Action {
        message: String,
    },
    Cycle {
        cycle: u32,
        repeat_count: u32,
    },
    Status {
        level: String,
        message: String,
    },
    Detection {
        result: DetectionResult,
    },
    /// Action result for studio highlighting: `status` is `completed`,
    /// `skipped`, `failed` or `cancelled`.
    Node {
        node_id: Option<String>,
        label: String,
        status: String,
    },
    Recovery {
        node_id: Option<String>,
        label: String,
        attempt: u32,
        max_retries: u32,
        success: bool,
        message: String,
    },
    Finished {
        result: RunResult,
    },
}

impl EngineEvent {
    pub fn message(&self) -> String {
        match self {
            EngineEvent::StateChanged { state, reason } => format!("[{}] {reason}", state.as_str()),
            EngineEvent::Action { message } => message.clone(),
            EngineEvent::Cycle {
                cycle,
                repeat_count,
            } => {
                if *repeat_count == 0 {
                    format!("Cycle {cycle} (unlimited)")
                } else {
                    format!("Cycle {cycle}/{repeat_count}")
                }
            }
            EngineEvent::Status { level, message } => format!("[{level}] {message}"),
            EngineEvent::Detection { result } => format!(
                "Detection {} detected={} quality={:?} {}",
                result.strategy.as_str(),
                result.detected,
                result.quality,
                result.detail
            ),
            EngineEvent::Node {
                node_id,
                label,
                status,
            } => match node_id {
                Some(id) => format!("[{status}] {label} (node {id})"),
                None => format!("[{status}] {label}"),
            },
            EngineEvent::Recovery {
                label,
                attempt,
                max_retries,
                success,
                message,
                ..
            } => {
                if *success {
                    format!("Recovery succeeded after {attempt} attempt(s) for {label}: {message}")
                } else {
                    format!(
                        "Recovery attempt {attempt}/{max_retries} for {label}: {message}"
                    )
                }
            }
            EngineEvent::Finished { result } => format!(
                "Run finished: {:?} - {} (cycles {}, completed {}, skipped {}, failed {}, cancelled {}, {:.2} s)",
                result.status,
                result.reason,
                result.cycles,
                result.completed_actions,
                result.skipped_actions,
                result.failed_actions,
                result.cancelled_actions,
                result.elapsed_seconds
            ),
        }
    }
}

const EVENT_CAPACITY: usize = 1000;
const MAX_RECOVERY_EVENTS: usize = 200;
const MAX_COMMAND_BACKLOG: usize = 8;

struct Job {
    plan: CompiledPlan,
    config: RuntimeConfig,
}

enum Command {
    Run(Box<Job>),
    Shutdown,
}

struct Inner {
    snapshot: EngineSnapshot,
    pause_requested: bool,
    stop_requested: bool,
    emergency: bool,
    stop_reason: String,
    events: EventBus<EngineEvent>,
    run_started: Option<Instant>,
    paused_at: Option<Instant>,
    paused_total: Duration,
    overall_timeout: Option<Duration>,
    timed_out: bool,
}

impl Inner {
    fn new() -> Self {
        Self {
            snapshot: EngineSnapshot::default(),
            pause_requested: false,
            stop_requested: false,
            emergency: false,
            stop_reason: String::new(),
            events: EventBus::new(EVENT_CAPACITY),
            run_started: None,
            paused_at: None,
            paused_total: Duration::ZERO,
            overall_timeout: None,
            timed_out: false,
        }
    }

    fn push_event(&mut self, event: EngineEvent) {
        self.events.publish(event);
    }

    fn live_elapsed(&self, now: Instant) -> f64 {
        let Some(started) = self.run_started else {
            return self.snapshot.elapsed_seconds;
        };
        let mut paused = self.paused_total;
        if let Some(at) = self.paused_at {
            paused += now.saturating_duration_since(at);
        }
        now.saturating_duration_since(started)
            .saturating_sub(paused)
            .as_secs_f64()
    }
}

struct Shared {
    inner: Mutex<Inner>,
    changed: Condvar,
}

impl Shared {
    fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::new()),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Validate and apply a state transition. Emits `StateChanged`.
    fn set_state(&self, next: MacroState, reason: &str) -> MacroResult<()> {
        let mut inner = self.lock();
        let current = inner.snapshot.state;
        current.transition(next)?;
        inner.snapshot.state = next;
        inner.snapshot.state_reason = reason.to_string();
        inner.push_event(EngineEvent::StateChanged {
            state: next,
            reason: reason.to_string(),
        });
        self.changed.notify_all();
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
enum RunEnd {
    Completed(String),
    Stopped(String),
    Cancelled { category: String, reason: String },
    Emergency(String),
    Failed { category: String, reason: String },
    TimedOut(String),
}

impl RunEnd {
    fn status(&self) -> RunStatus {
        match self {
            RunEnd::Completed(_) => RunStatus::Completed,
            RunEnd::Stopped(_) => RunStatus::Stopped,
            RunEnd::Cancelled { .. } => RunStatus::Cancelled,
            RunEnd::Emergency(_) => RunStatus::EmergencyStopped,
            RunEnd::Failed { .. } => RunStatus::Failed,
            RunEnd::TimedOut(_) => RunStatus::TimedOut,
        }
    }

    fn target_state(&self) -> MacroState {
        match self.status() {
            RunStatus::Completed => MacroState::Completed,
            RunStatus::Stopped => MacroState::Stopped,
            RunStatus::Cancelled => MacroState::Cancelled,
            RunStatus::EmergencyStopped => MacroState::EmergencyStopped,
            RunStatus::Failed => MacroState::Failed,
            RunStatus::TimedOut => MacroState::Cancelled,
        }
    }

    fn reason(&self) -> String {
        match self {
            RunEnd::Completed(reason) | RunEnd::Stopped(reason) | RunEnd::Emergency(reason) => {
                reason.clone()
            }
            RunEnd::Cancelled { reason, .. }
            | RunEnd::Failed { reason, .. }
            | RunEnd::TimedOut(reason) => reason.clone(),
        }
    }

    fn failure_category(&self) -> Option<String> {
        match self {
            RunEnd::Completed(_) => None,
            RunEnd::Stopped(_) => Some("user_stop".into()),
            RunEnd::Cancelled { category, .. } => Some(category.clone()),
            RunEnd::Emergency(_) => Some("emergency_stop".into()),
            RunEnd::Failed { category, .. } => Some(category.clone()),
            RunEnd::TimedOut(_) => Some("timeout".into()),
        }
    }
}

/// Result of one action instruction.
enum Flow {
    Next,
    Jump {
        target: usize,
        skipped: bool,
    },
    End(RunEnd),
    Failed {
        category: &'static str,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Check {
    Continue,
    Stop,
}

#[derive(Debug, Clone, Default)]
struct RecoveryPolicy {
    max_retries: u32,
    delay_ms: u64,
}

struct ExecCtx<'a> {
    shared: &'a Shared,
    config: &'a RuntimeConfig,
    input: &'a InputStateManager,
    backend: &'a dyn InputBackend,
    provider: &'a dyn DetectionProvider,
    last_input_at: Option<Instant>,
    attempted_actions: u64,
    completed_actions: u64,
    failed_actions: u64,
    skipped_actions: u64,
    cancelled_actions: u64,
    input_events: u64,
    detection_polls: u64,
    errors: u64,
    /// (display index, label, studio node id)
    current_action: Option<(usize, String, Option<String>)>,
    pending_delay: Option<(f64, f64)>,
    timed_actions: u64,
    total_action_ms: f64,
    missed_deadlines: u64,
    last_action_timing: Option<ActionTiming>,
    has_last_detection: bool,
    last_detection_detected: bool,
    last_detection_center: Option<(i32, i32)>,
    recovery: RecoveryPolicy,
    recovery_attempts: u64,
    recovery_successes: u64,
    recovery_events: VecDeque<RecoveryEvent>,
}

impl ExecCtx<'_> {
    fn sync(&self) {
        let mut inner = self.shared.lock();
        let elapsed = inner.live_elapsed(Instant::now());
        let snapshot = &mut inner.snapshot;
        snapshot.actions_executed = self.completed_actions;
        snapshot.attempted_actions = self.attempted_actions;
        snapshot.completed_actions = self.completed_actions;
        snapshot.failed_actions = self.failed_actions;
        snapshot.skipped_actions = self.skipped_actions;
        snapshot.cancelled_actions = self.cancelled_actions;
        snapshot.input_events = self.input_events;
        snapshot.detection_polls = self.detection_polls;
        snapshot.errors = self.errors;
        snapshot.missed_deadlines = self.missed_deadlines;
        snapshot.recovery_attempts = self.recovery_attempts;
        snapshot.recovery_successes = self.recovery_successes;
        snapshot.average_action_duration_ms = if self.timed_actions > 0 {
            self.total_action_ms / self.timed_actions as f64
        } else {
            0.0
        };
        snapshot.last_action_timing = self.last_action_timing.clone();
        if let Some((index, label, node_id)) = &self.current_action {
            snapshot.action_index = Some(*index);
            snapshot.action_label = label.clone();
            snapshot.current_node_id = node_id.clone();
        }
        snapshot.elapsed_seconds = elapsed;
    }

    /// Store the timing record of one finished action.
    fn record_timing(&mut self, source: &SourceRef, ip: usize, execution_ms: f64) {
        let tolerance = self.config.scheduling_precision_ms as f64;
        let (requested, actual) = match self.pending_delay.take() {
            Some((requested, actual)) => (Some(requested), Some(actual)),
            None => (None, None),
        };
        let overhead = match (requested, actual) {
            (Some(requested), Some(actual)) => (actual - requested).max(0.0),
            _ => 0.0,
        };
        let missed = overhead > tolerance;
        if missed {
            self.missed_deadlines += 1;
        }
        self.timed_actions += 1;
        self.total_action_ms += execution_ms;
        self.last_action_timing = Some(ActionTiming {
            action_index: source.action_index.unwrap_or(ip),
            action_label: source.label.clone(),
            node_id: source.node_id.clone(),
            requested_delay_ms: requested,
            actual_delay_ms: actual,
            execution_ms,
            scheduling_overhead_ms: overhead,
            missed_deadline: missed,
        });
        self.sync();
    }

    fn emit(&self, event: EngineEvent) {
        self.shared.lock().push_event(event);
    }

    fn status(&self, level: &str, message: &str) {
        self.emit(EngineEvent::Status {
            level: level.to_string(),
            message: message.to_string(),
        });
    }

    fn emit_node(&self, source: &SourceRef, status: &str) {
        self.emit(EngineEvent::Node {
            node_id: source.node_id.clone(),
            label: source.label.clone(),
            status: status.to_string(),
        });
    }

    fn push_recovery(&mut self, event: RecoveryEvent) {
        if self.recovery_events.len() >= MAX_RECOVERY_EVENTS {
            self.recovery_events.pop_front();
        }
        self.recovery_events.push_back(event);
    }

    fn record_detection(&mut self, result: &DetectionResult) {
        self.detection_polls += 1;
        self.has_last_detection = true;
        self.last_detection_detected = result.detected;
        self.last_detection_center = if result.detected {
            result.center.map(|point| (point.x, point.y))
        } else {
            None
        };
        let mut inner = self.shared.lock();
        inner.snapshot.last_detection = Some(result.clone());
        inner.push_event(EngineEvent::Detection {
            result: result.clone(),
        });
    }

    fn count_error(&mut self, message: &str) {
        self.errors += 1;
        warn!(error = message, "macro step error");
        let mut inner = self.shared.lock();
        inner.snapshot.last_error = Some(message.to_string());
        inner.push_event(EngineEvent::Status {
            level: "error".into(),
            message: message.to_string(),
        });
    }

    /// Sleep until `deadline`, return false when a stop is requested.
    fn sleep_until(&self, deadline: Instant) -> bool {
        let precision = Duration::from_millis(self.config.scheduling_precision_ms.clamp(1, 50));
        sleep_until(self.shared, deadline, precision) == Check::Continue
    }

    fn pause_checkpoint(&self) -> Check {
        checkpoint(self.shared)
    }

    fn stop_end(&self) -> RunEnd {
        if let Some(reason) = emergency_reason(self.shared) {
            RunEnd::Emergency(reason)
        } else {
            let timed_out = self.shared.lock().timed_out;
            let reason = take_stop_reason(self.shared);
            if timed_out {
                RunEnd::TimedOut(reason)
            } else {
                RunEnd::Stopped(reason)
            }
        }
    }

    /// Respect the minimum interval between two input events.
    fn await_input_slot(&mut self) -> Check {
        let min = Duration::from_millis(self.config.min_input_interval_ms);
        if min.is_zero() {
            return self.pause_checkpoint();
        }
        let Some(last) = self.last_input_at else {
            return self.pause_checkpoint();
        };
        let target = last + min;
        let now = Instant::now();
        if now >= target {
            return self.pause_checkpoint();
        }
        if self.sleep_until(target) {
            self.pause_checkpoint()
        } else {
            Check::Stop
        }
    }

    /// Emit the optional action message and count the input event(s).
    fn note_input(&mut self, label: &str, events: u64) {
        self.last_input_at = Some(Instant::now());
        self.input_events += events;
        if self.config.verbose_actions {
            self.emit(EngineEvent::Action {
                message: label.to_string(),
            });
        }
    }
}

/// Move PAUSING to PAUSED once the worker reaches a safe checkpoint.
fn acknowledge_pause(shared: &Shared, inner: &mut Inner) {
    if inner.pause_requested
        && inner.snapshot.state == MacroState::Pausing
        && inner.snapshot.state.transition(MacroState::Paused).is_ok()
    {
        inner.snapshot.state = MacroState::Paused;
        inner.snapshot.state_reason = "Paused by user".into();
        inner.push_event(EngineEvent::StateChanged {
            state: MacroState::Paused,
            reason: "Paused by user".into(),
        });
        shared.changed.notify_all();
    }
}

fn checkpoint(shared: &Shared) -> Check {
    let mut inner = shared.lock();
    loop {
        if inner.stop_requested {
            return Check::Stop;
        }
        if let Some(timeout) = inner.overall_timeout {
            if inner.timed_out || run_elapsed_seconds(&inner) >= timeout.as_secs_f64() {
                trigger_timeout(shared, &mut inner);
                return Check::Stop;
            }
        }
        if inner.pause_requested {
            acknowledge_pause(shared, &mut inner);
            debug!("macro paused; worker waiting");
            let wait_for = if let Some(timeout) = inner.overall_timeout {
                let remaining = (timeout.as_secs_f64() - run_elapsed_seconds(&inner)).max(0.0);
                Duration::from_secs_f64(remaining)
                    .min(Duration::from_millis(20))
                    .max(Duration::from_millis(1))
            } else {
                Duration::from_millis(20)
            };
            let (guard, _) = shared
                .changed
                .wait_timeout(inner, wait_for)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner = guard;
            continue;
        }
        return Check::Continue;
    }
}

fn sleep_until(shared: &Shared, mut deadline: Instant, precision: Duration) -> Check {
    let mut pause_started: Option<Instant> = None;
    loop {
        // Overall timeout handling: a timed-out run stops even while sleeping.
        {
            let mut inner = shared.lock();
            if inner.stop_requested {
                return Check::Stop;
            }
            if let Some(timeout) = inner.overall_timeout {
                if inner.timed_out || run_elapsed_seconds(&inner) >= timeout.as_secs_f64() {
                    trigger_timeout(shared, &mut inner);
                    return Check::Stop;
                }
            }
        }
        // Pause handling: time spent paused does not consume the wait, so the
        // deadline moves forward by the pause duration.
        {
            let mut inner = shared.lock();
            loop {
                if inner.stop_requested {
                    return Check::Stop;
                }
                if inner.pause_requested {
                    acknowledge_pause(shared, &mut inner);
                    if pause_started.is_none() {
                        pause_started = inner.paused_at.or(Some(Instant::now()));
                        if inner.paused_at.is_none() {
                            inner.paused_at = pause_started;
                        }
                    }
                    let pause_origin = pause_started.unwrap_or_else(Instant::now);
                    if let Some(timeout) = inner.overall_timeout {
                        if inner.timed_out || run_elapsed_seconds(&inner) >= timeout.as_secs_f64() {
                            trigger_timeout(shared, &mut inner);
                            return Check::Stop;
                        }
                    }
                    let wait_for = if let Some(timeout) = inner.overall_timeout {
                        let remaining =
                            (timeout.as_secs_f64() - run_elapsed_seconds(&inner)).max(0.0);
                        Duration::from_secs_f64(remaining)
                            .min(Duration::from_millis(20))
                            .max(Duration::from_millis(1))
                    } else {
                        Duration::from_millis(20)
                    };
                    let (guard, _) = shared
                        .changed
                        .wait_timeout(inner, wait_for)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    let resumed = !guard.pause_requested;
                    inner = guard;
                    if resumed {
                        deadline += pause_origin.elapsed();
                        pause_started = None;
                    }
                    continue;
                }
                break;
            }
        }
        let now = Instant::now();
        if now >= deadline {
            return Check::Continue;
        }
        let remaining = deadline.saturating_duration_since(now);
        let inner = shared.lock();
        if inner.stop_requested || inner.pause_requested {
            continue;
        }
        let _ = shared.changed.wait_timeout(
            inner,
            remaining.min(precision.max(Duration::from_millis(1))),
        );
    }
}

fn random_duration(min_seconds: f64, max_seconds: f64) -> Duration {
    let low = min_seconds.max(0.0);
    let high = max_seconds.max(low);
    let seconds = if (high - low).abs() < f64::EPSILON {
        low
    } else {
        rand::thread_rng().gen_range(low..=high)
    };
    Duration::from_secs_f64(seconds.clamp(0.0, 3600.0))
}

/// Evaluate a detection-backed condition and record the poll.
fn evaluate_condition(ctx: &mut ExecCtx<'_>, condition: &ConditionSpec) -> bool {
    match condition {
        ConditionSpec::LastDetection { expected } => {
            ctx.has_last_detection && ctx.last_detection_detected == *expected
        }
        ConditionSpec::Detection {
            target,
            min_confidence,
        } => match target {
            DetectionTarget::Template { template } => {
                let result = ctx
                    .provider
                    .template_match(template, *min_confidence as f32);
                let _ = evaluate_result(ctx, &result, *min_confidence);
                ctx.record_detection(&result);
                ctx.sync();
                result.detected && result.quality.unwrap_or(1.0) as f64 >= *min_confidence
            }
            DetectionTarget::Color { profile } => {
                let result = ctx.provider.color_detect(profile);
                let _ = evaluate_result(ctx, &result, *min_confidence);
                ctx.record_detection(&result);
                ctx.sync();
                result.detected && result.quality.unwrap_or(1.0) as f64 >= *min_confidence
            }
        },
    }
}

/// Count a detector error and report whether the detection counts as a hit.
fn evaluate_result(ctx: &mut ExecCtx<'_>, result: &DetectionResult, _min_confidence: f64) -> bool {
    if let Some(err) = &result.error {
        ctx.count_error(&format!("Detection failed: {err}"));
        return false;
    }
    result.detected
}

/// Execute one action instruction. Bookkeeping instructions (`Repeat`,
/// `Recovery`) are handled by the VM loop before this is called.
fn execute_op(
    ctx: &mut ExecCtx<'_>,
    instruction: &Instruction,
    _ip: usize,
    repeat_counts: &mut [u32],
) -> Flow {
    let poll_interval = Duration::from_millis(ctx.config.detection_poll_interval_ms.max(10));
    match &instruction.op {
        Op::Key {
            key,
            mode,
            duration_min,
            duration_max,
        } => match mode {
            crate::model::KeyMode::Tap => {
                if ctx.await_input_slot() == Check::Stop {
                    return Flow::End(ctx.stop_end());
                }
                match ctx.input.tap_key(ctx.backend, key) {
                    Ok(()) => {
                        ctx.note_input(&format!("Tap key [{key}]"), 1);
                        Flow::Next
                    }
                    Err(err) => Flow::Failed {
                        category: "input_error",
                        message: format!("Input failed: {err}"),
                    },
                }
            }
            crate::model::KeyMode::Hold => {
                if ctx.await_input_slot() == Check::Stop {
                    return Flow::End(ctx.stop_end());
                }
                if let Err(err) = ctx.input.press_key(ctx.backend, key) {
                    return Flow::Failed {
                        category: "input_error",
                        message: format!("Input failed: {err}"),
                    };
                }
                ctx.last_input_at = Some(Instant::now());
                ctx.input_events += 1;
                if ctx.config.verbose_actions {
                    ctx.emit(EngineEvent::Action {
                        message: format!("Hold key [{key}] for {:.2} s", duration_min),
                    });
                }
                let requested = random_duration(*duration_min, *duration_max);
                let started = Instant::now();
                let deadline = started + requested;
                let completed = ctx.sleep_until(deadline);
                // The key must be released on every path, including stop.
                let _ = ctx.input.release_all(ctx.backend);
                if !completed {
                    return Flow::End(ctx.stop_end());
                }
                ctx.pending_delay = Some((
                    requested.as_secs_f64() * 1000.0,
                    started.elapsed().as_secs_f64() * 1000.0,
                ));
                Flow::Next
            }
        },
        Op::Wait {
            min_seconds,
            max_seconds,
        } => {
            let requested = random_duration(*min_seconds, *max_seconds);
            let started = Instant::now();
            let deadline = started + requested;
            if ctx.config.verbose_actions {
                ctx.emit(EngineEvent::Action {
                    message: format!("Wait {:.2}-{:.2} s", min_seconds, max_seconds),
                });
            }
            if ctx.sleep_until(deadline) {
                ctx.pending_delay = Some((
                    requested.as_secs_f64() * 1000.0,
                    started.elapsed().as_secs_f64() * 1000.0,
                ));
                Flow::Next
            } else {
                Flow::End(ctx.stop_end())
            }
        }
        Op::MouseClick {
            button,
            clicks,
            aim,
        } => {
            let target = match aim {
                MouseAim::Cursor => None,
                MouseAim::LastDetectionCenter => match ctx.last_detection_center {
                    Some(point) => Some(point),
                    None => {
                        return Flow::Failed {
                            category: "mouse_aim_missing",
                            message: "Mouse click aims at the last detection, but no detection position is available".into(),
                        }
                    }
                },
            };
            if ctx.await_input_slot() == Check::Stop {
                return Flow::End(ctx.stop_end());
            }
            let label = match target {
                Some((x, y)) => format!("Mouse click {button} x{clicks} at ({x}, {y})"),
                None => format!("Mouse click {button} x{clicks}"),
            };
            let result = match target {
                Some((x, y)) => ctx
                    .backend
                    .mouse_move(x, y)
                    .and_then(|()| ctx.input.click(ctx.backend, button, *clicks)),
                None => ctx.input.click(ctx.backend, button, *clicks),
            };
            match result {
                Ok(()) => {
                    ctx.note_input(&label, if target.is_some() { 2 } else { 1 });
                    Flow::Next
                }
                Err(err) => Flow::Failed {
                    category: "input_error",
                    message: format!("Input failed: {err}"),
                },
            }
        }
        Op::Repeat {
            count,
            slot,
            body_target,
            done_target,
        } => {
            // Only reachable if the VM forwards Repeat; keep it correct anyway.
            if let Some(counter) = repeat_counts.get_mut(*slot) {
                if *counter >= *count {
                    return Flow::Jump {
                        target: *done_target,
                        skipped: false,
                    };
                }
                *counter += 1;
            }
            Flow::Jump {
                target: *body_target,
                skipped: false,
            }
        }
        Op::Recovery { .. } => Flow::Next,
        Op::Stop {
            status,
            category,
            reason,
        } => Flow::End(match status {
            TerminalStatus::Completed => RunEnd::Completed(reason.clone()),
            TerminalStatus::Cancelled => RunEnd::Cancelled {
                category: category.clone().unwrap_or_else(|| "cancelled".to_string()),
                reason: reason.clone(),
            },
            TerminalStatus::Failed => RunEnd::Failed {
                category: category.clone().unwrap_or_else(|| "failed".to_string()),
                reason: reason.clone(),
            },
        }),
        Op::Unsupported { kind, reason } => Flow::Failed {
            category: "unsupported_action",
            message: format!("Unsupported action '{kind}': {reason}"),
        },
        Op::DetectColor { profile } => {
            let result = ctx.provider.color_detect(profile);
            if let Some(err) = &result.error {
                ctx.count_error(&format!("Color detection failed: {err}"));
            }
            ctx.record_detection(&result);
            ctx.sync();
            Flow::Next
        }
        Op::ImageCondition {
            template,
            threshold,
            timeout_seconds,
            on_found_click,
            not_found_target,
            skip_on_not_found,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return Flow::End(ctx.stop_end());
                }
                let result = ctx.provider.template_match(template, *threshold as f32);
                let detected = evaluate_result(ctx, &result, *threshold);
                let center = result.center.map(|point| (point.x, point.y));
                ctx.record_detection(&result);
                ctx.sync();
                if detected {
                    if *on_found_click {
                        let Some((x, y)) = center else {
                            return Flow::Failed {
                                category: "detection_error",
                                message: "Image match has no click position".into(),
                            };
                        };
                        if ctx.await_input_slot() == Check::Stop {
                            return Flow::End(ctx.stop_end());
                        }
                        let click_result = ctx
                            .backend
                            .mouse_move(x, y)
                            .and_then(|()| ctx.input.click(ctx.backend, "left", 1));
                        match click_result {
                            Ok(()) => {
                                ctx.note_input(&format!("Click image match ({x}, {y})"), 2);
                            }
                            Err(err) => {
                                return Flow::Failed {
                                    category: "input_error",
                                    message: format!("Input failed: {err}"),
                                }
                            }
                        }
                    }
                    return Flow::Next;
                }
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return Flow::End(ctx.stop_end());
                }
            }
            let message =
                format!("Image condition '{template}' not found within {timeout_seconds} s");
            ctx.status("warning", &message);
            Flow::Jump {
                target: *not_found_target,
                skipped: *skip_on_not_found,
            }
        }
        Op::WaitImage {
            template,
            threshold,
            timeout_seconds,
            found_target,
            not_found_target,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return Flow::End(ctx.stop_end());
                }
                let result = ctx.provider.template_match(template, *threshold as f32);
                let detected = evaluate_result(ctx, &result, *threshold);
                ctx.record_detection(&result);
                ctx.sync();
                if detected {
                    return Flow::Jump {
                        target: *found_target,
                        skipped: false,
                    };
                }
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return Flow::End(ctx.stop_end());
                }
            }
            let message =
                format!("Image detection '{template}' not found within {timeout_seconds} s");
            ctx.status("warning", &message);
            Flow::Jump {
                target: *not_found_target,
                skipped: false,
            }
        }
        Op::WaitColorAppears {
            profile,
            timeout_seconds,
            timeout_target,
            skip_on_timeout,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return Flow::End(ctx.stop_end());
                }
                let result = ctx.provider.color_detect(profile);
                let detected = evaluate_result(ctx, &result, 0.0);
                ctx.record_detection(&result);
                ctx.sync();
                if detected {
                    ctx.status("info", &format!("Color profile '{profile}' detected"));
                    return Flow::Next;
                }
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return Flow::End(ctx.stop_end());
                }
            }
            let message =
                format!("Color profile '{profile}' did not appear within {timeout_seconds} s");
            ctx.status("warning", &message);
            Flow::Jump {
                target: *timeout_target,
                skipped: *skip_on_timeout,
            }
        }
        Op::WaitColorDisappears {
            profile,
            timeout_seconds,
            timeout_target,
            skip_on_timeout,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return Flow::End(ctx.stop_end());
                }
                let result = ctx.provider.color_detect(profile);
                let _ = evaluate_result(ctx, &result, 0.0);
                let still_visible = result.detected || result.error.is_some();
                ctx.record_detection(&result);
                ctx.sync();
                if !still_visible {
                    return Flow::Next;
                }
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return Flow::End(ctx.stop_end());
                }
            }
            let message =
                format!("Color profile '{profile}' did not disappear within {timeout_seconds} s");
            ctx.status("warning", &message);
            Flow::Jump {
                target: *timeout_target,
                skipped: *skip_on_timeout,
            }
        }
        Op::WaitColor {
            profile,
            min_confidence,
            timeout_seconds,
            found_target,
            not_found_target,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return Flow::End(ctx.stop_end());
                }
                let result = ctx.provider.color_detect(profile);
                let _ = evaluate_result(ctx, &result, *min_confidence);
                let detected =
                    result.detected && result.quality.unwrap_or(1.0) as f64 >= *min_confidence;
                ctx.record_detection(&result);
                ctx.sync();
                if detected {
                    return Flow::Jump {
                        target: *found_target,
                        skipped: false,
                    };
                }
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return Flow::End(ctx.stop_end());
                }
            }
            let message =
                format!("Color detection '{profile}' not found within {timeout_seconds} s");
            ctx.status("warning", &message);
            Flow::Jump {
                target: *not_found_target,
                skipped: false,
            }
        }
        Op::WaitTrackingId {
            profile,
            tracking_id,
            timeout_seconds,
            timeout_target,
            skip_on_timeout,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return Flow::End(ctx.stop_end());
                }
                let result = ctx.provider.tracking_id_present(profile, *tracking_id);
                let detected = evaluate_result(ctx, &result, 0.0);
                ctx.record_detection(&result);
                ctx.sync();
                if detected {
                    return Flow::Next;
                }
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return Flow::End(ctx.stop_end());
                }
            }
            let message = format!(
                "Tracking id {tracking_id} on '{profile}' was not visible within {timeout_seconds} s"
            );
            ctx.status("warning", &message);
            Flow::Jump {
                target: *timeout_target,
                skipped: *skip_on_timeout,
            }
        }
        Op::CheckDetection {
            target,
            min_confidence,
            detected_target,
            not_detected_target,
            skip_on_detected,
            skip_on_not_detected,
        } => {
            let result = match target {
                DetectionTarget::Template { template } => ctx
                    .provider
                    .template_match(template, *min_confidence as f32),
                DetectionTarget::Color { profile } => ctx.provider.color_detect(profile),
            };
            let detected = evaluate_result(ctx, &result, *min_confidence)
                && result.quality.unwrap_or(1.0) as f64 >= *min_confidence;
            ctx.record_detection(&result);
            ctx.sync();
            if detected {
                Flow::Jump {
                    target: *detected_target,
                    skipped: *skip_on_detected,
                }
            } else {
                Flow::Jump {
                    target: *not_detected_target,
                    skipped: *skip_on_not_detected,
                }
            }
        }
        Op::Condition {
            condition,
            true_target,
            false_target,
        } => {
            let value = evaluate_condition(ctx, condition);
            Flow::Jump {
                target: if value { *true_target } else { *false_target },
                skipped: false,
            }
        }
        Op::Branch {
            cases,
            default_target,
        } => {
            for case in cases {
                if evaluate_condition(ctx, &case.condition) {
                    return Flow::Jump {
                        target: case.target,
                        skipped: false,
                    };
                }
            }
            Flow::Jump {
                target: *default_target,
                skipped: false,
            }
        }
    }
}

struct RunStats {
    attempted_actions: u64,
    completed_actions: u64,
    failed_actions: u64,
    skipped_actions: u64,
    cancelled_actions: u64,
    errors: u64,
    detection_polls: u64,
    recovery_attempts: u64,
    recovery_successes: u64,
    recovery_events: Vec<RecoveryEvent>,
    failed_node_id: Option<String>,
}

fn run_job(
    shared: &Shared,
    job: &Job,
    input: &InputStateManager,
    backend: &dyn InputBackend,
    provider: &dyn DetectionProvider,
) {
    let plan = &job.plan;
    info!(macro = %plan.macro_name, id = %plan.macro_id, "macro run starting");
    provider.reset();

    // STARTING -> RUNNING, unless a stop arrived during initialization.
    if shared.lock().stop_requested {
        finish_run(
            shared,
            plan,
            RunEnd::Stopped("Stopped before the run started".into()),
            0,
            &RunStats {
                attempted_actions: 0,
                completed_actions: 0,
                failed_actions: 0,
                skipped_actions: 0,
                cancelled_actions: 0,
                errors: 0,
                detection_polls: 0,
                recovery_attempts: 0,
                recovery_successes: 0,
                recovery_events: Vec::new(),
                failed_node_id: None,
            },
            input,
            backend,
            provider,
        );
        return;
    }
    if let Err(err) = shared.set_state(MacroState::Running, "Macro started") {
        error!(%err, "could not enter RUNNING");
        finish_run(
            shared,
            plan,
            RunEnd::Failed {
                category: "internal_error".into(),
                reason: err.to_string(),
            },
            0,
            &RunStats {
                attempted_actions: 0,
                completed_actions: 0,
                failed_actions: 0,
                skipped_actions: 0,
                cancelled_actions: 0,
                errors: 0,
                detection_polls: 0,
                recovery_attempts: 0,
                recovery_successes: 0,
                recovery_events: Vec::new(),
                failed_node_id: None,
            },
            input,
            backend,
            provider,
        );
        return;
    }

    let mut ctx = ExecCtx {
        shared,
        config: &job.config,
        input,
        backend,
        provider,
        last_input_at: None,
        attempted_actions: 0,
        completed_actions: 0,
        failed_actions: 0,
        skipped_actions: 0,
        cancelled_actions: 0,
        input_events: 0,
        detection_polls: 0,
        errors: 0,
        current_action: None,
        pending_delay: None,
        timed_actions: 0,
        total_action_ms: 0.0,
        missed_deadlines: 0,
        last_action_timing: None,
        has_last_detection: false,
        last_detection_detected: false,
        last_detection_center: None,
        recovery: RecoveryPolicy::default(),
        recovery_attempts: 0,
        recovery_successes: 0,
        recovery_events: VecDeque::new(),
    };

    let mut cycle: u32 = 0;
    let mut max_cycle_period = Duration::ZERO;
    if job.config.max_cycles_per_minute > 0 {
        max_cycle_period =
            Duration::from_secs_f64(60.0 / f64::from(job.config.max_cycles_per_minute));
    }
    let mut end: Option<RunEnd> = None;
    let mut repeat_counts = vec![0u32; plan.repeat_slots];
    let mut failed_node_id: Option<String> = None;

    'outer: loop {
        if let Some(reason) = emergency_reason(shared) {
            end = Some(RunEnd::Emergency(reason));
            break;
        }
        if timeout_reached(shared) {
            end = Some(RunEnd::TimedOut(take_stop_reason(shared)));
            break;
        }
        if checkpoint(shared) == Check::Stop {
            let stop = if let Some(reason) = emergency_reason(shared) {
                RunEnd::Emergency(reason)
            } else if shared.lock().timed_out {
                RunEnd::TimedOut(take_stop_reason(shared))
            } else {
                RunEnd::Stopped(take_stop_reason(shared))
            };
            end = Some(stop);
            break;
        }
        if plan.repeat_count != 0 && cycle >= plan.repeat_count {
            end = Some(RunEnd::Completed(format!(
                "Completed {} cycle(s)",
                plan.repeat_count
            )));
            break;
        }
        let cycle_started = Instant::now();
        cycle += 1;
        {
            let mut inner = shared.lock();
            inner.snapshot.cycle = cycle;
            inner.snapshot.repeat_count = plan.repeat_count;
            inner.push_event(EngineEvent::Cycle {
                cycle,
                repeat_count: plan.repeat_count,
            });
        }
        repeat_counts.fill(0);
        ctx.current_action = None;
        ctx.sync();

        let mut ip = plan.entry;
        let mut idle_bookkeeping = 0usize;

        'cycle: loop {
            if timeout_reached(shared) {
                end = Some(RunEnd::TimedOut(take_stop_reason(shared)));
                break 'outer;
            }
            let Some(instruction) = plan.instructions.get(ip) else {
                break 'cycle;
            };
            // Bookkeeping instructions are not user-visible actions and do not
            // count as attempted actions.
            match &instruction.op {
                Op::Repeat {
                    count,
                    slot,
                    body_target,
                    done_target,
                } => {
                    idle_bookkeeping += 1;
                    if idle_bookkeeping > plan.instructions.len() + 16 {
                        end = Some(RunEnd::Failed {
                            category: "internal_error".into(),
                            reason: "Plan loop made no progress".into(),
                        });
                        break 'outer;
                    }
                    let mut target = *done_target;
                    if let Some(counter) = repeat_counts.get_mut(*slot) {
                        if *counter < *count {
                            *counter += 1;
                            target = *body_target;
                        }
                    }
                    ip = target;
                    continue;
                }
                Op::Recovery {
                    max_retries,
                    delay_ms,
                } => {
                    idle_bookkeeping += 1;
                    ctx.recovery = RecoveryPolicy {
                        max_retries: *max_retries,
                        delay_ms: *delay_ms,
                    };
                    ip = instruction.next;
                    continue;
                }
                _ => {}
            }

            idle_bookkeeping = 0;
            let source = instruction.source.clone();
            let label = source
                .as_ref()
                .map(|s| s.label.clone())
                .unwrap_or_else(|| "action".into());
            let display_index = source.as_ref().and_then(|s| s.action_index).unwrap_or(ip);

            if let Some(src) = &source {
                ctx.attempted_actions += 1;
                ctx.current_action = Some((display_index, src.label.clone(), src.node_id.clone()));
                ctx.pending_delay = None;
                ctx.sync();
            }

            let action_started = Instant::now();
            let mut interruption: Option<RunEnd> = None;

            // Pause / stop checkpoint before starting the action.
            if ctx.pause_checkpoint() == Check::Stop {
                interruption = Some(ctx.stop_end());
            }

            let flow = if let Some(stop) = interruption {
                Flow::End(stop)
            } else {
                // Bounded recovery loop for this action.
                let policy = ctx.recovery.clone();
                let mut retries = 0u32;
                loop {
                    let flow = execute_op(&mut ctx, instruction, ip, &mut repeat_counts);
                    match flow {
                        Flow::Failed { category, message }
                            if retries < policy.max_retries
                                && matches!(
                                    category,
                                    "input_error" | "detection_error" | "mouse_aim_missing"
                                ) =>
                        {
                            retries += 1;
                            ctx.recovery_attempts += 1;
                            let event = RecoveryEvent {
                                node_id: source.as_ref().and_then(|s| s.node_id.clone()),
                                label: label.clone(),
                                attempt: retries,
                                max_retries: policy.max_retries,
                                success: false,
                                message: message.clone(),
                            };
                            ctx.push_recovery(event.clone());
                            ctx.emit(EngineEvent::Recovery {
                                node_id: event.node_id.clone(),
                                label: event.label.clone(),
                                attempt: retries,
                                max_retries: policy.max_retries,
                                success: false,
                                message: message.clone(),
                            });
                            ctx.status(
                                "warning",
                                &format!(
                                    "Action failed; recovery attempt {retries}/{}: {message}",
                                    policy.max_retries
                                ),
                            );
                            if policy.delay_ms > 0 {
                                let delay = Duration::from_millis(policy.delay_ms.min(60_000));
                                if !ctx.sleep_until(Instant::now() + delay) {
                                    break Flow::End(ctx.stop_end());
                                }
                            }
                        }
                        other => {
                            if retries > 0 && matches!(other, Flow::Next | Flow::Jump { .. }) {
                                ctx.recovery_successes += 1;
                                let event = RecoveryEvent {
                                    node_id: source.as_ref().and_then(|s| s.node_id.clone()),
                                    label: label.clone(),
                                    attempt: retries,
                                    max_retries: policy.max_retries,
                                    success: true,
                                    message: "Action completed after retry".into(),
                                };
                                ctx.push_recovery(event.clone());
                                ctx.emit(EngineEvent::Recovery {
                                    node_id: event.node_id.clone(),
                                    label: event.label.clone(),
                                    attempt: retries,
                                    max_retries: policy.max_retries,
                                    success: true,
                                    message: event.message.clone(),
                                });
                            }
                            break other;
                        }
                    }
                }
            };
            let execution_ms = action_started.elapsed().as_secs_f64() * 1000.0;

            match flow {
                Flow::Next => {
                    if let Some(src) = &source {
                        ctx.completed_actions += 1;
                        ctx.record_timing(src, ip, execution_ms);
                        ctx.emit_node(src, "completed");
                    }
                    ip = instruction.next;
                }
                Flow::Jump { target, skipped } => {
                    if let Some(src) = &source {
                        ctx.completed_actions += 1;
                        ctx.record_timing(src, ip, execution_ms);
                        ctx.emit_node(src, "completed");
                        if skipped {
                            ctx.skipped_actions += 1;
                            ctx.status(
                                "info",
                                &format!("Next action skipped after '{}'", src.label),
                            );
                        }
                    }
                    ip = target;
                }
                Flow::End(run_end) => {
                    if let Some(src) = &source {
                        ctx.record_timing(src, ip, execution_ms);
                        match &run_end {
                            RunEnd::Completed(_) => {
                                ctx.completed_actions += 1;
                                ctx.emit_node(src, "completed");
                            }
                            RunEnd::Stopped(_)
                            | RunEnd::Emergency(_)
                            | RunEnd::Cancelled { .. }
                            | RunEnd::TimedOut(_) => {
                                ctx.cancelled_actions += 1;
                                ctx.emit_node(src, "cancelled");
                            }
                            RunEnd::Failed { .. } => {
                                ctx.failed_actions += 1;
                                ctx.emit_node(src, "failed");
                                if failed_node_id.is_none() {
                                    failed_node_id = src.node_id.clone();
                                }
                            }
                        }
                    }
                    end = Some(run_end);
                    break 'cycle;
                }
                Flow::Failed { category, message } => {
                    if let Some(src) = &source {
                        ctx.failed_actions += 1;
                        ctx.record_timing(src, ip, execution_ms);
                        ctx.emit_node(src, "failed");
                        if failed_node_id.is_none() {
                            failed_node_id = src.node_id.clone();
                        }
                    }
                    end = Some(RunEnd::Failed {
                        category: category.into(),
                        reason: message,
                    });
                    break 'cycle;
                }
            }
        }

        if end.is_some() {
            break 'outer;
        }

        // Pace cycles so the configured maximum cycles per minute is respected.
        if !max_cycle_period.is_zero() {
            let target = cycle_started + max_cycle_period;
            if Instant::now() < target && !ctx.sleep_until(target) {
                end = Some(if let Some(reason) = emergency_reason(shared) {
                    RunEnd::Emergency(reason)
                } else {
                    RunEnd::Stopped(take_stop_reason(shared))
                });
                break;
            }
        }
    }

    let end = end.unwrap_or_else(|| RunEnd::Completed("Macro finished".into()));
    ctx.current_action = None;
    ctx.sync();
    let stats = RunStats {
        attempted_actions: ctx.attempted_actions,
        completed_actions: ctx.completed_actions,
        failed_actions: ctx.failed_actions,
        skipped_actions: ctx.skipped_actions,
        cancelled_actions: ctx.cancelled_actions,
        errors: ctx.errors,
        detection_polls: ctx.detection_polls,
        recovery_attempts: ctx.recovery_attempts,
        recovery_successes: ctx.recovery_successes,
        recovery_events: ctx.recovery_events.iter().cloned().collect(),
        failed_node_id,
    };
    finish_run(shared, plan, end, cycle, &stats, input, backend, provider);
}

fn trigger_timeout(shared: &Shared, inner: &mut Inner) {
    if inner.stop_requested {
        // A manual or emergency stop already owns the final state. Do not let
        // a late timeout overwrite it.
        if inner.timed_out {
            return;
        }
        // Only mark timeout when no other stop has claimed the run.
        return;
    }
    inner.timed_out = true;
    inner.stop_requested = true;
    if inner.stop_reason.is_empty() {
        inner.stop_reason = "Execution timed out".into();
    }
    inner.snapshot.cancellation_status = "timeout".into();
    let state = inner.snapshot.state;
    if state.is_active()
        && state != MacroState::Stopping
        && state.transition(MacroState::Stopping).is_ok()
    {
        inner.snapshot.state = MacroState::Stopping;
        inner.snapshot.state_reason = "Execution timed out".into();
        inner.push_event(EngineEvent::StateChanged {
            state: MacroState::Stopping,
            reason: "Execution timed out".into(),
        });
    }
    shared.changed.notify_all();
}

fn run_elapsed_seconds(inner: &Inner) -> f64 {
    inner
        .run_started
        .map(|started| {
            Instant::now()
                .saturating_duration_since(started)
                .as_secs_f64()
        })
        .unwrap_or(0.0)
}

fn timeout_reached(shared: &Shared) -> bool {
    let mut inner = shared.lock();
    if let Some(timeout) = inner.overall_timeout {
        if inner.timed_out {
            return true;
        }
        if run_elapsed_seconds(&inner) >= timeout.as_secs_f64() {
            // A manual or emergency stop may already own termination. In that
            // case timeout must not claim or relabel the run.
            if inner.stop_requested {
                return false;
            }
            trigger_timeout(shared, &mut inner);
            return true;
        }
    }
    false
}

fn emergency_reason(shared: &Shared) -> Option<String> {
    let inner = shared.lock();
    if inner.emergency && inner.stop_requested {
        Some(if inner.stop_reason.is_empty() {
            "Emergency stop".into()
        } else {
            inner.stop_reason.clone()
        })
    } else {
        None
    }
}

fn take_stop_reason(shared: &Shared) -> String {
    let inner = shared.lock();
    if inner.stop_reason.is_empty() {
        "Stopped".into()
    } else {
        inner.stop_reason.clone()
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_run(
    shared: &Shared,
    plan: &CompiledPlan,
    end: RunEnd,
    cycles: u32,
    stats: &RunStats,
    input: &InputStateManager,
    backend: &dyn InputBackend,
    provider: &dyn DetectionProvider,
) {
    // Cleanup first: no key or button may stay held after a run.
    let released = input.release_all(backend);
    if released > 0 {
        info!(released, "held inputs released at end of run");
    }
    provider.reset();

    debug_assert_eq!(
        stats.attempted_actions,
        stats.completed_actions + stats.failed_actions + stats.cancelled_actions,
        "attempted actions must equal completed + failed + cancelled"
    );
    debug_assert!(
        stats.skipped_actions <= stats.completed_actions,
        "skipped actions cannot exceed completed actions"
    );
    debug_assert!(
        stats.recovery_successes <= stats.recovery_attempts,
        "recovery successes cannot exceed recovery attempts"
    );

    let status = end.status();
    let target_state = end.target_state();
    let reason = end.reason();
    let failure_category = end.failure_category();

    let mut inner = shared.lock();
    let elapsed = inner.live_elapsed(Instant::now());
    // From Running/Paused/Pausing/Starting go through STOPPING; from STOPPING
    // jump directly to the final state.
    if inner.snapshot.state != MacroState::Stopping && inner.snapshot.state.is_active() {
        if let Ok(()) = inner.snapshot.state.transition(MacroState::Stopping) {
            inner.snapshot.state = MacroState::Stopping;
            inner.push_event(EngineEvent::StateChanged {
                state: MacroState::Stopping,
                reason: "Finalizing run".into(),
            });
        }
    }
    if inner.snapshot.state.transition(target_state).is_ok() {
        inner.snapshot.state = target_state;
    } else if inner.snapshot.state != target_state {
        error!(from = ?inner.snapshot.state, to = ?target_state, "invalid final transition");
        inner.snapshot.state = MacroState::Failed;
    }
    let result = RunResult {
        macro_id: plan.macro_id.clone(),
        macro_name: plan.macro_name.clone(),
        status,
        reason: reason.clone(),
        cycles,
        actions_executed: stats.completed_actions,
        errors: stats.errors,
        elapsed_seconds: elapsed,
        attempted_actions: stats.attempted_actions,
        completed_actions: stats.completed_actions,
        failed_actions: stats.failed_actions,
        skipped_actions: stats.skipped_actions,
        cancelled_actions: stats.cancelled_actions,
        failure_category: failure_category.clone(),
        recovery_attempts: stats.recovery_attempts,
        recovery_successes: stats.recovery_successes,
    };
    let snapshot = &mut inner.snapshot;
    snapshot.state_reason = reason.clone();
    snapshot.elapsed_seconds = elapsed;
    snapshot.actions_executed = stats.completed_actions;
    snapshot.attempted_actions = stats.attempted_actions;
    snapshot.completed_actions = stats.completed_actions;
    snapshot.failed_actions = stats.failed_actions;
    snapshot.skipped_actions = stats.skipped_actions;
    snapshot.cancelled_actions = stats.cancelled_actions;
    snapshot.errors = stats.errors;
    snapshot.detection_polls = stats.detection_polls;
    snapshot.recovery_attempts = stats.recovery_attempts;
    snapshot.recovery_successes = stats.recovery_successes;
    snapshot.recovery_events = stats.recovery_events.clone();
    snapshot.failure_category = failure_category;
    snapshot.failed_node_id = stats.failed_node_id.clone();
    snapshot.action_index = None;
    snapshot.action_label = String::new();
    snapshot.current_node_id = None;
    snapshot.total_runs = snapshot.total_runs.saturating_add(1);
    snapshot.total_actions = snapshot
        .total_actions
        .saturating_add(stats.completed_actions);
    snapshot.cancellation_status = match status {
        RunStatus::EmergencyStopped => "emergency stop",
        RunStatus::Stopped => "stop requested",
        RunStatus::Cancelled => "cancelled",
        RunStatus::TimedOut => "timeout",
        RunStatus::Completed | RunStatus::Failed => "none",
    }
    .to_string();
    if matches!(
        status,
        RunStatus::Failed | RunStatus::Cancelled | RunStatus::TimedOut
    ) {
        snapshot.last_error = Some(result.reason.clone());
    }
    snapshot.last_result = Some(result.clone());
    inner.push_event(EngineEvent::StateChanged {
        state: target_state,
        reason: result.reason.clone(),
    });
    inner.push_event(EngineEvent::Finished {
        result: result.clone(),
    });
    // Reset control flags and timers for the next run.
    inner.pause_requested = false;
    inner.stop_requested = false;
    inner.emergency = false;
    inner.stop_reason.clear();
    inner.run_started = None;
    inner.paused_at = None;
    inner.paused_total = Duration::ZERO;
    inner.overall_timeout = None;
    inner.timed_out = false;
    shared.changed.notify_all();
    info!(
        status = ?status,
        cycles,
        completed = stats.completed_actions,
        skipped = stats.skipped_actions,
        failed = stats.failed_actions,
        cancelled = stats.cancelled_actions,
        elapsed,
        "macro run finished"
    );
}

fn validate_overall_timeout(timeout: Duration) -> MacroResult<()> {
    if timeout.is_zero() {
        return Err(MacroError::Validation(
            "overall timeout must be greater than zero".into(),
        ));
    }
    if timeout > Duration::from_secs(3600) {
        return Err(MacroError::Validation(
            "overall timeout must be at most 3600 seconds".into(),
        ));
    }
    Ok(())
}

/// Optional execution options for a single run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExecutionOptions {
    /// Optional overall timeout for the whole run.
    pub overall_timeout: Option<Duration>,
}

/// The macro engine. Cloning the handle is not needed; share it with `Arc`.
pub struct MacroEngine {
    shared: Arc<Shared>,
    tx: Sender<Command>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl MacroEngine {
    pub fn new(backend: Arc<dyn InputBackend>, provider: Arc<dyn DetectionProvider>) -> Self {
        let shared = Arc::new(Shared::new());
        let (tx, rx) = bounded::<Command>(MAX_COMMAND_BACKLOG);
        let input = Arc::new(InputStateManager::new());
        let worker = spawn_worker(shared.clone(), rx, backend, provider, input);
        Self {
            shared,
            tx,
            worker: Mutex::new(Some(worker)),
        }
    }

    /// Validate and compile a legacy macro, then start it.
    pub fn start(&self, macro_model: Macro, config: RuntimeConfig) -> MacroResult<()> {
        self.start_with_timeout(macro_model, config, None)
    }

    /// Validate and compile a legacy macro, then start it with an optional
    /// overall timeout.
    pub fn start_with_timeout(
        &self,
        macro_model: Macro,
        config: RuntimeConfig,
        timeout: Option<Duration>,
    ) -> MacroResult<()> {
        macro_model.validate()?;
        let plan = compile_macro(&macro_model)?;
        self.start_plan_with_timeout(plan, config, timeout)
    }

    /// Start an already compiled plan. The plan is validated first.
    pub fn start_plan(&self, plan: CompiledPlan, config: RuntimeConfig) -> MacroResult<()> {
        self.start_plan_with_timeout(plan, config, None)
    }

    /// Start an already compiled plan with an optional overall timeout.
    pub fn start_plan_with_timeout(
        &self,
        plan: CompiledPlan,
        config: RuntimeConfig,
        timeout: Option<Duration>,
    ) -> MacroResult<()> {
        if let Some(timeout) = timeout {
            validate_overall_timeout(timeout)?;
        }
        plan.validate()?;
        {
            let mut inner = self.shared.lock();
            let current = inner.snapshot.state;
            if !current.can_start() {
                return Err(MacroError::CannotStart(current));
            }
            inner.pause_requested = false;
            inner.stop_requested = false;
            inner.emergency = false;
            inner.stop_reason.clear();
            inner.paused_at = None;
            inner.paused_total = Duration::ZERO;
            inner.run_started = Some(Instant::now());
            inner.overall_timeout = timeout;
            inner.timed_out = false;
            inner.snapshot.macro_id = Some(plan.macro_id.clone());
            inner.snapshot.completed_actions = 0;
            inner.snapshot.attempted_actions = 0;
            inner.snapshot.failed_actions = 0;
            inner.snapshot.skipped_actions = 0;
            inner.snapshot.cancelled_actions = 0;
            inner.snapshot.average_action_duration_ms = 0.0;
            inner.snapshot.last_action_timing = None;
            inner.snapshot.missed_deadlines = 0;
            inner.snapshot.cancellation_status = "none".into();
            inner.snapshot.failure_category = None;
            inner.snapshot.failed_node_id = None;
            inner.snapshot.current_node_id = None;
            inner.snapshot.recovery_attempts = 0;
            inner.snapshot.recovery_successes = 0;
            inner.snapshot.recovery_events.clear();
            inner.snapshot.macro_name = Some(plan.macro_name.clone());
            inner.snapshot.repeat_count = plan.repeat_count;
            inner.snapshot.cycle = 0;
            inner.snapshot.action_index = None;
            inner.snapshot.action_label.clear();
            inner.snapshot.elapsed_seconds = 0.0;
            inner.snapshot.actions_executed = 0;
            inner.snapshot.input_events = 0;
            inner.snapshot.detection_polls = 0;
            inner.snapshot.errors = 0;
            inner.snapshot.last_detection = None;
            inner.snapshot.last_error = None;
            if let Err(err) = inner.snapshot.state.transition(MacroState::Starting) {
                // Restore timers; state is unchanged.
                inner.run_started = None;
                inner.overall_timeout = None;
                inner.timed_out = false;
                return Err(err);
            }
            inner.snapshot.state = MacroState::Starting;
            inner.snapshot.state_reason = "Starting".into();
            inner.push_event(EngineEvent::StateChanged {
                state: MacroState::Starting,
                reason: "Starting".into(),
            });
            self.shared.changed.notify_all();
        }
        let job = Box::new(Job { plan, config });
        match self.tx.try_send(Command::Run(job)) {
            Ok(()) => Ok(()),
            Err(err) => {
                let message = match err {
                    TrySendError::Full(_) => "worker command queue is full",
                    TrySendError::Disconnected(_) => "worker thread is not available",
                };
                let mut inner = self.shared.lock();
                inner.run_started = None;
                inner.overall_timeout = None;
                inner.timed_out = false;
                if inner.snapshot.state.transition(MacroState::Failed).is_ok() {
                    inner.snapshot.state = MacroState::Failed;
                    inner.snapshot.state_reason = message.into();
                    inner.snapshot.failure_category = Some("internal_error".into());
                    inner.push_event(EngineEvent::StateChanged {
                        state: MacroState::Failed,
                        reason: message.into(),
                    });
                }
                self.shared.changed.notify_all();
                Err(MacroError::Io(message.into()))
            }
        }
    }

    /// Start a compiled plan with execution options.
    pub fn start_plan_with_options(
        &self,
        plan: CompiledPlan,
        config: RuntimeConfig,
        options: ExecutionOptions,
    ) -> MacroResult<()> {
        self.start_plan_with_timeout(plan, config, options.overall_timeout)
    }

    /// Validate and compile a legacy macro, then start it with options.
    pub fn start_with_options(
        &self,
        macro_model: Macro,
        config: RuntimeConfig,
        options: ExecutionOptions,
    ) -> MacroResult<()> {
        self.start_with_timeout(macro_model, config, options.overall_timeout)
    }

    /// Request a pause. Returns false when the engine is not RUNNING.
    /// The state goes RUNNING -> PAUSING, then the worker sets PAUSED at the
    /// next safe checkpoint so the current action can finish or stop safely.
    pub fn pause(&self) -> bool {
        let mut inner = self.shared.lock();
        if inner.snapshot.state != MacroState::Running || inner.pause_requested {
            return false;
        }
        if inner
            .snapshot
            .state
            .transition(MacroState::Pausing)
            .is_err()
        {
            return false;
        }
        inner.pause_requested = true;
        inner.paused_at = Some(Instant::now());
        inner.snapshot.state = MacroState::Pausing;
        inner.snapshot.state_reason = "Pause requested".into();
        inner.push_event(EngineEvent::StateChanged {
            state: MacroState::Pausing,
            reason: "Pause requested".into(),
        });
        self.shared.changed.notify_all();
        true
    }

    /// Resume a paused run. Returns false when the engine is not PAUSED or PAUSING.
    pub fn resume(&self) -> bool {
        let mut inner = self.shared.lock();
        if !matches!(
            inner.snapshot.state,
            MacroState::Paused | MacroState::Pausing
        ) || inner.stop_requested
        {
            return false;
        }
        if inner
            .snapshot
            .state
            .transition(MacroState::Running)
            .is_err()
        {
            return false;
        }
        if let Some(at) = inner.paused_at.take() {
            inner.paused_total += at.elapsed();
        }
        inner.pause_requested = false;
        inner.snapshot.state = MacroState::Running;
        inner.snapshot.state_reason = "Resumed".into();
        inner.push_event(EngineEvent::StateChanged {
            state: MacroState::Running,
            reason: "Resumed".into(),
        });
        self.shared.changed.notify_all();
        true
    }

    /// Toggle pause and return the new state label, or None when not possible.
    pub fn toggle_pause(&self) -> Option<MacroState> {
        if self.pause() {
            return Some(self.state());
        }
        if self.resume() {
            return Some(MacroState::Running);
        }
        None
    }

    /// Request a normal stop.
    pub fn stop(&self, reason: &str) -> bool {
        self.request_stop(reason, false)
    }

    /// Emergency stop: immediate stop with priority cleanup.
    pub fn emergency_stop(&self) -> bool {
        self.request_stop("Emergency stop", true)
    }

    fn request_stop(&self, reason: &str, emergency: bool) -> bool {
        let mut inner = self.shared.lock();
        if emergency && inner.snapshot.state == MacroState::Stopping {
            inner.emergency = true;
            inner.stop_requested = true;
            inner.snapshot.cancellation_status = "emergency stop".into();
            return true;
        }
        let state = inner.snapshot.state;
        if !state.is_active() || state == MacroState::Stopping {
            return false;
        }
        if let Some(at) = inner.paused_at.take() {
            inner.paused_total += at.elapsed();
        }
        if state.transition(MacroState::Stopping).is_err() {
            return false;
        }
        inner.pause_requested = false;
        inner.stop_requested = true;
        inner.emergency = emergency;
        inner.stop_reason = reason.to_string();
        inner.snapshot.cancellation_status = if emergency {
            "emergency stop".into()
        } else {
            "stop requested".into()
        };
        inner.snapshot.state = MacroState::Stopping;
        inner.snapshot.state_reason = reason.to_string();
        inner.push_event(EngineEvent::StateChanged {
            state: MacroState::Stopping,
            reason: reason.to_string(),
        });
        self.shared.changed.notify_all();
        true
    }

    pub fn state(&self) -> MacroState {
        self.shared.lock().snapshot.state
    }

    pub fn is_active(&self) -> bool {
        self.state().is_active()
    }

    /// Current snapshot with live elapsed time.
    pub fn snapshot(&self) -> EngineSnapshot {
        let inner = self.shared.lock();
        let mut snapshot = inner.snapshot.clone();
        snapshot.elapsed_seconds = inner.live_elapsed(Instant::now());
        snapshot
    }

    /// Take all events since the last call.
    pub fn drain_events(&self) -> Vec<EngineEvent> {
        self.shared.lock().events.drain()
    }

    /// Wait until the run reaches a non-active state.
    pub fn wait_until_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut inner = self.shared.lock();
        loop {
            if !inner.snapshot.state.is_active() {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let remaining = deadline.saturating_duration_since(now);
            let (guard, _) = self
                .shared
                .changed
                .wait_timeout(inner, remaining.min(Duration::from_millis(20)))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner = guard;
        }
    }

    /// Stop the worker thread and wait for it.
    pub fn shutdown(&self) {
        if self.is_active() {
            self.stop("Application shutdown");
            self.wait_until_idle(Duration::from_secs(3));
        }
        let _ = self.tx.send(Command::Shutdown);
        let handle = self.worker.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }

    pub fn input_events(&self) -> u64 {
        self.shared.lock().snapshot.input_events
    }
}

impl Drop for MacroEngine {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        let handle = self.worker.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

fn spawn_worker(
    shared: Arc<Shared>,
    rx: Receiver<Command>,
    backend: Arc<dyn InputBackend>,
    provider: Arc<dyn DetectionProvider>,
    input: Arc<InputStateManager>,
) -> JoinHandle<()> {
    std::thread::Builder::new()
        .name("villadion-macro-worker".into())
        .spawn(move || {
            while let Ok(command) = rx.recv() {
                match command {
                    Command::Run(job) => {
                        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
                            run_job(&shared, &job, &input, &*backend, &*provider)
                        }));
                        if outcome.is_err() {
                            error!("macro worker caught a panic; run marked as failed");
                            let _ = input.release_all(&*backend);
                            provider.reset();
                            let mut inner = shared.lock();
                            if inner.snapshot.state.is_active()
                                && inner.snapshot.state != MacroState::Stopping
                                && inner
                                    .snapshot
                                    .state
                                    .transition(MacroState::Stopping)
                                    .is_ok()
                            {
                                inner.snapshot.state = MacroState::Stopping;
                            }
                            if inner.snapshot.state.transition(MacroState::Failed).is_ok() {
                                inner.snapshot.state = MacroState::Failed;
                            }
                            let panic_state = inner.snapshot.state;
                            inner.snapshot.state_reason = "Worker panic".into();
                            inner.snapshot.last_error = Some("Worker panic".into());
                            inner.snapshot.failure_category = Some("internal_error".into());
                            inner.snapshot.current_node_id = None;
                            inner.snapshot.action_index = None;
                            inner.snapshot.action_label.clear();
                            inner.push_event(EngineEvent::StateChanged {
                                state: panic_state,
                                reason: "Worker panic".into(),
                            });
                            inner.stop_requested = false;
                            inner.pause_requested = false;
                            inner.emergency = false;
                            inner.run_started = None;
                            inner.overall_timeout = None;
                            inner.timed_out = false;
                            shared.changed.notify_all();
                        }
                    }
                    Command::Shutdown => break,
                }
            }
        })
        .expect("spawn macro worker thread")
}
