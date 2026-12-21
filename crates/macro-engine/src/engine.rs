//! Macro execution engine: a dedicated worker thread, validated state
//! transitions, pause/resume/stop, emergency stop, detection actions, input
//! state cleanup and execution statistics.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use rand::Rng;
use serde::{Deserialize, Serialize};
use tracing::{debug, error, info, warn};
use vision_engine::{DetectionProvider, DetectionResult};

use input_manager::{InputBackend, InputStateManager};

use crate::errors::{MacroError, MacroResult};
use crate::model::{action_label, Action, Branch, KeyMode, Macro, OnFound, OnNotFound, OnTimeout};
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
    EmergencyStopped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    pub macro_id: String,
    pub macro_name: String,
    pub status: RunStatus,
    pub reason: String,
    pub cycles: u32,
    pub actions_executed: u64,
    pub errors: u64,
    pub elapsed_seconds: f64,
}

/// Timing record of one executed action. All values come from `Instant`
/// measurements on the worker thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionTiming {
    pub action_index: usize,
    pub action_label: String,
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
    pub elapsed_seconds: f64,
    pub actions_executed: u64,
    pub input_events: u64,
    pub detection_polls: u64,
    pub errors: u64,
    pub last_detection: Option<DetectionResult>,
    pub last_error: Option<String>,
    pub last_result: Option<RunResult>,
    pub total_runs: u64,
    pub total_actions: u64,
    pub completed_actions: u64,
    pub failed_actions: u64,
    pub average_action_duration_ms: f64,
    pub last_action_timing: Option<ActionTiming>,
    pub missed_deadlines: u64,
    /// "none", "stop requested" or "emergency stop".
    pub cancellation_status: String,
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
            elapsed_seconds: 0.0,
            actions_executed: 0,
            input_events: 0,
            detection_polls: 0,
            errors: 0,
            last_detection: None,
            last_error: None,
            last_result: None,
            total_runs: 0,
            total_actions: 0,
            completed_actions: 0,
            failed_actions: 0,
            average_action_duration_ms: 0.0,
            last_action_timing: None,
            missed_deadlines: 0,
            cancellation_status: "none".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineEvent {
    StateChanged { state: MacroState, reason: String },
    Action { message: String },
    Cycle { cycle: u32, repeat_count: u32 },
    Status { level: String, message: String },
    Detection { result: DetectionResult },
    Finished { result: RunResult },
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
            EngineEvent::Finished { result } => format!(
                "Run finished: {:?} - {} (cycles {}, actions {}, {:.2} s)",
                result.status,
                result.reason,
                result.cycles,
                result.actions_executed,
                result.elapsed_seconds
            ),
        }
    }
}

const MAX_EVENT_LOG: usize = 1000;

struct Job {
    macro_model: Macro,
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
    events: VecDeque<EngineEvent>,
    run_started: Option<Instant>,
    paused_at: Option<Instant>,
    paused_total: Duration,
}

impl Inner {
    fn new() -> Self {
        Self {
            snapshot: EngineSnapshot::default(),
            pause_requested: false,
            stop_requested: false,
            emergency: false,
            stop_reason: String::new(),
            events: VecDeque::new(),
            run_started: None,
            paused_at: None,
            paused_total: Duration::ZERO,
        }
    }

    fn push_event(&mut self, event: EngineEvent) {
        if self.events.len() >= MAX_EVENT_LOG {
            self.events.pop_front();
        }
        self.events.push_back(event);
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

/// Result of one action step.
enum StepOutcome {
    Continue,
    SkipNext,
    /// Stop the run cleanly (not an error).
    StopClean(String),
    /// Fatal error: the run ends in the ERROR state.
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Check {
    Continue,
    Stop,
}

struct ExecCtx<'a> {
    shared: &'a Shared,
    config: &'a RuntimeConfig,
    input: &'a InputStateManager,
    backend: &'a dyn InputBackend,
    provider: &'a dyn DetectionProvider,
    last_input_at: Option<Instant>,
    actions_executed: u64,
    input_events: u64,
    detection_polls: u64,
    errors: u64,
    current_action: Option<(usize, String)>,
    pending_delay: Option<(f64, f64)>,
    failed_actions: u64,
    timed_actions: u64,
    total_action_ms: f64,
    missed_deadlines: u64,
    last_action_timing: Option<ActionTiming>,
}

impl ExecCtx<'_> {
    fn sync(&self) {
        let mut inner = self.shared.lock();
        let elapsed = inner.live_elapsed(Instant::now());
        let snapshot = &mut inner.snapshot;
        snapshot.actions_executed = self.actions_executed;
        snapshot.completed_actions = self.actions_executed;
        snapshot.failed_actions = self.failed_actions;
        snapshot.input_events = self.input_events;
        snapshot.detection_polls = self.detection_polls;
        snapshot.errors = self.errors;
        snapshot.missed_deadlines = self.missed_deadlines;
        snapshot.average_action_duration_ms = if self.timed_actions > 0 {
            self.total_action_ms / self.timed_actions as f64
        } else {
            0.0
        };
        snapshot.last_action_timing = self.last_action_timing.clone();
        if let Some((index, label)) = &self.current_action {
            snapshot.action_index = Some(*index);
            snapshot.action_label = label.clone();
        }
        snapshot.elapsed_seconds = elapsed;
    }

    /// Store the timing record of one finished action.
    fn record_timing(&mut self, index: usize, action: &Action, execution_ms: f64, failed: bool) {
        if failed {
            self.failed_actions += 1;
        }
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
        let (title, detail) = action_label(action);
        self.last_action_timing = Some(ActionTiming {
            action_index: index,
            action_label: format!("{title} - {detail}"),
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

    fn record_detection(&mut self, result: &DetectionResult) {
        self.detection_polls += 1;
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

    fn send_input(
        &mut self,
        label: &str,
        action: impl FnOnce(&dyn InputBackend) -> input_manager::InputResult<()>,
    ) -> StepOutcome {
        if self.await_input_slot() == Check::Stop {
            return StepOutcome::StopClean("Stopped before input".into());
        }
        match action(self.backend) {
            Ok(()) => {
                self.last_input_at = Some(Instant::now());
                self.input_events += 1;
                if self.config.verbose_actions {
                    self.emit(EngineEvent::Action {
                        message: label.to_string(),
                    });
                }
                StepOutcome::Continue
            }
            Err(err) => StepOutcome::Failed(format!("Input failed: {err}")),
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
        if inner.pause_requested {
            acknowledge_pause(shared, &mut inner);
            debug!("macro paused; worker waiting");
            inner = shared
                .changed
                .wait(inner)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            continue;
        }
        return Check::Continue;
    }
}

fn sleep_until(shared: &Shared, mut deadline: Instant, precision: Duration) -> Check {
    loop {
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
                    let paused_at = Instant::now();
                    inner = shared
                        .changed
                        .wait(inner)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    deadline += paused_at.elapsed();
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

fn timeout_branch(branch: OnTimeout, message: &str) -> StepOutcome {
    match branch {
        OnTimeout::Continue => StepOutcome::Continue,
        OnTimeout::SkipNext => StepOutcome::SkipNext,
        OnTimeout::Stop => StepOutcome::StopClean(message.to_string()),
    }
}

fn detection_branch(branch: Branch) -> StepOutcome {
    match branch {
        Branch::Continue => StepOutcome::Continue,
        Branch::SkipNext => StepOutcome::SkipNext,
        Branch::Stop => StepOutcome::StopClean("Detection check requested stop".into()),
    }
}

/// Execute a single action (without `Repeat`, which the list walker handles).
fn execute_single(ctx: &mut ExecCtx<'_>, action: &Action, index: usize) -> StepOutcome {
    let (title, detail) = action_label(action);
    ctx.current_action = Some((index, format!("{title} - {detail}")));
    ctx.sync();
    if ctx.pause_checkpoint() == Check::Stop {
        return StepOutcome::StopClean("Stop requested".into());
    }
    let poll_interval = Duration::from_millis(ctx.config.detection_poll_interval_ms.max(10));

    match action {
        Action::Key {
            key,
            mode,
            duration_min,
            duration_max,
        } => match mode {
            KeyMode::Tap => {
                let key = key.clone();
                ctx.send_input(&format!("Tap key [{key}]"), move |backend| {
                    ctx_input_tap_helper(backend, &key)
                })
            }
            KeyMode::Hold => {
                let key = key.clone();
                if ctx.await_input_slot() == Check::Stop {
                    return StepOutcome::StopClean("Stop requested".into());
                }
                if let Err(err) = ctx.input.press_key(ctx.backend, &key) {
                    return StepOutcome::Failed(format!("Input failed: {err}"));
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
                let released = ctx.input.release_all(ctx.backend);
                let _ = released;
                if !completed {
                    return StepOutcome::StopClean("Stopped during key hold".into());
                }
                ctx.pending_delay = Some((
                    requested.as_secs_f64() * 1000.0,
                    started.elapsed().as_secs_f64() * 1000.0,
                ));
                StepOutcome::Continue
            }
        },
        Action::Wait {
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
                StepOutcome::Continue
            } else {
                StepOutcome::StopClean("Stopped during wait".into())
            }
        }
        Action::MouseClick { button, clicks } => {
            let button = button.clone();
            let clicks = *clicks;
            let label = format!("Mouse click {button} x{clicks}");
            // A click is a complete press/release pair, never a hold.
            ctx.send_input(&label, move |backend| backend.mouse_click(&button, clicks))
        }
        Action::Repeat { .. } => StepOutcome::Continue, // handled by the caller
        Action::Stop => StepOutcome::StopClean("Macro reached a stop action".into()),
        Action::ImageCondition {
            template,
            threshold,
            timeout_seconds,
            on_found,
            on_not_found,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            let mut found: Option<DetectionResult> = None;
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return StepOutcome::StopClean("Stopped during image condition".into());
                }
                let result = ctx.provider.template_match(template, *threshold as f32);
                let detected = result.detected;
                if let Some(err) = &result.error {
                    ctx.count_error(&format!("Template detection failed: {err}"));
                }
                ctx.record_detection(&result);
                ctx.sync();
                if detected {
                    found = Some(result);
                    break;
                }
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return StepOutcome::StopClean("Stopped during image condition".into());
                }
            }
            match found {
                Some(result) => {
                    let outcome = match on_found {
                        OnFound::Continue => StepOutcome::Continue,
                        OnFound::Click => {
                            let label = format!(
                                "Click image match ({})",
                                result
                                    .center
                                    .map(|c| format!("{}, {}", c.x, c.y))
                                    .unwrap_or_else(|| "center".into())
                            );
                            ctx.send_input(&label, |backend| backend.mouse_click("left", 1))
                        }
                    };
                    outcome
                }
                None => {
                    let message = format!(
                        "Image condition '{template}' not found within {timeout_seconds} s"
                    );
                    ctx.status("warning", &message);
                    match on_not_found {
                        OnNotFound::SkipNext => StepOutcome::SkipNext,
                        OnNotFound::Stop => StepOutcome::StopClean(message),
                    }
                }
            }
        }
        Action::DetectColor { profile } => {
            let result = ctx.provider.color_detect(profile);
            if let Some(err) = &result.error {
                ctx.count_error(&format!("Color detection failed: {err}"));
            }
            ctx.record_detection(&result);
            ctx.sync();
            StepOutcome::Continue
        }
        Action::WaitColorAppears {
            profile,
            timeout_seconds,
            on_timeout,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return StepOutcome::StopClean("Stopped during color wait".into());
                }
                let result = ctx.provider.color_detect(profile);
                let detected = result.detected;
                if let Some(err) = &result.error {
                    ctx.count_error(&format!("Color detection failed: {err}"));
                }
                ctx.record_detection(&result);
                ctx.sync();
                if detected {
                    ctx.status("info", &format!("Color profile '{profile}' detected"));
                    return StepOutcome::Continue;
                }
                let now = Instant::now();
                if now >= deadline {
                    let message = format!(
                        "Color profile '{profile}' did not appear within {timeout_seconds} s"
                    );
                    ctx.status("warning", &message);
                    return timeout_branch(*on_timeout, &message);
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return StepOutcome::StopClean("Stopped during color wait".into());
                }
            }
        }
        Action::WaitColorDisappears {
            profile,
            timeout_seconds,
            on_timeout,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return StepOutcome::StopClean("Stopped during color wait".into());
                }
                let result = ctx.provider.color_detect(profile);
                let still_visible = result.detected || result.error.is_some();
                if let Some(err) = &result.error {
                    ctx.count_error(&format!("Color detection failed: {err}"));
                }
                ctx.record_detection(&result);
                ctx.sync();
                if !still_visible {
                    return StepOutcome::Continue;
                }
                let now = Instant::now();
                if now >= deadline {
                    let message = format!(
                        "Color profile '{profile}' did not disappear within {timeout_seconds} s"
                    );
                    ctx.status("warning", &message);
                    return timeout_branch(*on_timeout, &message);
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return StepOutcome::StopClean("Stopped during color wait".into());
                }
            }
        }
        Action::CheckDetectionStatus {
            template,
            profile,
            min_confidence,
            on_detected,
            on_not_detected,
        } => {
            let result = match (template, profile) {
                (Some(name), _) => ctx.provider.template_match(name, *min_confidence as f32),
                (None, Some(name)) => ctx.provider.color_detect(name),
                (None, None) => DetectionResult::failed(
                    vision_engine::StrategyKind::Fusion,
                    "no target configured",
                ),
            };
            if let Some(err) = &result.error {
                ctx.count_error(&format!("Detection check failed: {err}"));
            }
            let quality_ok = f64::from(result.quality.unwrap_or(1.0)) >= *min_confidence;
            let detected = result.detected && quality_ok;
            ctx.record_detection(&result);
            ctx.sync();
            if detected {
                detection_branch(*on_detected)
            } else {
                detection_branch(*on_not_detected)
            }
        }
        Action::WaitTrackingId {
            profile,
            tracking_id,
            timeout_seconds,
            on_timeout,
        } => {
            let deadline = Instant::now() + Duration::from_secs_f64(*timeout_seconds);
            loop {
                if ctx.pause_checkpoint() == Check::Stop {
                    return StepOutcome::StopClean("Stopped during tracking wait".into());
                }
                let result = ctx.provider.tracking_id_present(profile, *tracking_id);
                let detected = result.detected;
                if let Some(err) = &result.error {
                    ctx.count_error(&format!("Tracking check failed: {err}"));
                }
                ctx.record_detection(&result);
                ctx.sync();
                if detected {
                    return StepOutcome::Continue;
                }
                let now = Instant::now();
                if now >= deadline {
                    let message = format!(
                        "Tracking id {tracking_id} on '{profile}' was not visible within {timeout_seconds} s"
                    );
                    ctx.status("warning", &message);
                    return timeout_branch(*on_timeout, &message);
                }
                let next = (now + poll_interval).min(deadline);
                if !ctx.sleep_until(next) {
                    return StepOutcome::StopClean("Stopped during tracking wait".into());
                }
            }
        }
    }
}

fn ctx_input_tap_helper(backend: &dyn InputBackend, key: &str) -> input_manager::InputResult<()> {
    backend.key_tap(key)
}

/// Walk the action list, expanding `Repeat` into repeated executions of the
/// following action.
fn execute_actions(ctx: &mut ExecCtx<'_>, actions: &[Action]) -> StepOutcome {
    let mut index = 0usize;
    while index < actions.len() {
        let repeat_count = match &actions[index] {
            Action::Repeat { count } => {
                // Validation guarantees there is a repeatable action below.
                let count = (*count).max(1);
                index += 1;
                count
            }
            _ => 1,
        };
        let action = &actions[index];
        for _ in 0..repeat_count {
            ctx.pending_delay = None;
            let action_started = Instant::now();
            let outcome = execute_single(ctx, action, index);
            let execution_ms = action_started.elapsed().as_secs_f64() * 1000.0;
            let failed = matches!(&outcome, StepOutcome::Failed(_));
            ctx.record_timing(index, action, execution_ms, failed);
            match outcome {
                StepOutcome::Continue => {
                    ctx.actions_executed += 1;
                }
                StepOutcome::SkipNext => {
                    ctx.actions_executed += 1;
                    ctx.current_action =
                        Some((index, format!("{} (skipped next)", action_label(action).0)));
                    ctx.sync();
                    index += 1;
                    break;
                }
                StepOutcome::StopClean(reason) => {
                    ctx.actions_executed += 1;
                    return StepOutcome::StopClean(reason);
                }
                StepOutcome::Failed(reason) => return StepOutcome::Failed(reason),
            }
            if ctx.pause_checkpoint() == Check::Stop {
                return StepOutcome::StopClean("Stop requested".into());
            }
        }
        index += 1;
    }
    StepOutcome::Continue
}

enum RunEnd {
    Completed(String),
    Stopped(String),
    Emergency(String),
    Failed(String),
}

fn run_job(
    shared: &Shared,
    job: &Job,
    input: &InputStateManager,
    backend: &dyn InputBackend,
    provider: &dyn DetectionProvider,
) {
    let macro_model = &job.macro_model;
    info!(macro = %macro_model.name, id = %macro_model.id, "macro run starting");
    provider.reset();

    // STARTING -> RUNNING, unless a stop arrived during initialization.
    let early_stop = {
        let inner = shared.lock();
        inner.stop_requested
    };
    if early_stop {
        finish_run(
            shared,
            macro_model,
            RunEnd::Stopped("Stopped before the run started".into()),
            0,
            0,
            0,
            0,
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
            macro_model,
            RunEnd::Failed(err.to_string()),
            0,
            0,
            0,
            0,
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
        actions_executed: 0,
        input_events: 0,
        detection_polls: 0,
        errors: 0,
        current_action: None,
        pending_delay: None,
        failed_actions: 0,
        timed_actions: 0,
        total_action_ms: 0.0,
        missed_deadlines: 0,
        last_action_timing: None,
    };

    let mut cycle: u32 = 0;
    let mut max_cycle_period = Duration::ZERO;
    if job.config.max_cycles_per_minute > 0 {
        max_cycle_period =
            Duration::from_secs_f64(60.0 / f64::from(job.config.max_cycles_per_minute));
    }
    let mut end: Option<RunEnd> = None;
    let _ = &end;

    loop {
        if let Some(reason) = emergency_reason(shared) {
            end = Some(RunEnd::Emergency(reason));
            break;
        }
        if checkpoint(shared) == Check::Stop {
            end = Some(RunEnd::Stopped(take_stop_reason(shared)));
            break;
        }
        if macro_model.repeat_count != 0 && cycle >= macro_model.repeat_count {
            end = Some(RunEnd::Completed(format!(
                "Completed {} cycle(s)",
                macro_model.repeat_count
            )));
            break;
        }
        let cycle_started = Instant::now();
        cycle += 1;
        {
            let mut inner = shared.lock();
            inner.snapshot.cycle = cycle;
            inner.snapshot.repeat_count = macro_model.repeat_count;
            inner.push_event(EngineEvent::Cycle {
                cycle,
                repeat_count: macro_model.repeat_count,
            });
        }
        ctx.sync();

        match execute_actions(&mut ctx, &macro_model.actions) {
            StepOutcome::Continue | StepOutcome::SkipNext => {}
            StepOutcome::StopClean(reason) => {
                if let Some(emergency_reason) = emergency_reason(shared) {
                    end = Some(RunEnd::Emergency(emergency_reason));
                } else if shared.lock().stop_requested {
                    end = Some(RunEnd::Stopped(take_stop_reason(shared)));
                } else {
                    end = Some(RunEnd::Completed(reason));
                }
                break;
            }
            StepOutcome::Failed(reason) => {
                end = Some(RunEnd::Failed(reason));
                break;
            }
        }

        // Pace cycles so the configured maximum cycles per minute is respected.
        if !max_cycle_period.is_zero() {
            let target = cycle_started + max_cycle_period;
            if Instant::now() < target && !ctx.sleep_until(target) {
                if let Some(emergency_reason) = emergency_reason(shared) {
                    end = Some(RunEnd::Emergency(emergency_reason));
                } else {
                    end = Some(RunEnd::Stopped(take_stop_reason(shared)));
                }
                break;
            }
        }
    }

    let end = end.unwrap_or_else(|| RunEnd::Completed("Macro finished".into()));
    ctx.current_action = None;
    ctx.sync();
    finish_run(
        shared,
        macro_model,
        end,
        cycle,
        ctx.actions_executed,
        ctx.errors,
        ctx.detection_polls,
        input,
        backend,
        provider,
    );
    let _ = ctx.input_events;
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
    macro_model: &Macro,
    end: RunEnd,
    cycles: u32,
    actions_executed: u64,
    errors: u64,
    detection_polls: u64,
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

    let (status, reason) = match &end {
        RunEnd::Completed(reason) => (RunStatus::Completed, reason.clone()),
        RunEnd::Stopped(reason) => (RunStatus::Stopped, reason.clone()),
        RunEnd::Emergency(reason) => (RunStatus::EmergencyStopped, reason.clone()),
        RunEnd::Failed(reason) => (RunStatus::Failed, reason.clone()),
    };
    let target_state = match status {
        RunStatus::Failed => MacroState::Failed,
        RunStatus::EmergencyStopped => MacroState::EmergencyStopped,
        RunStatus::Completed | RunStatus::Stopped => MacroState::Completed,
    };

    let mut inner = shared.lock();
    let elapsed = inner.live_elapsed(Instant::now());
    // From Running/Paused/Pausing/Starting go through STOPPING; from STOPPING jump directly.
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
        macro_id: macro_model.id.clone(),
        macro_name: macro_model.name.clone(),
        status,
        reason: reason.clone(),
        cycles,
        actions_executed,
        errors,
        elapsed_seconds: elapsed,
    };
    let snapshot = &mut inner.snapshot;
    snapshot.state_reason = reason;
    snapshot.elapsed_seconds = elapsed;
    snapshot.actions_executed = actions_executed;
    snapshot.completed_actions = actions_executed;
    snapshot.errors = errors;
    snapshot.detection_polls = detection_polls;
    snapshot.action_index = None;
    snapshot.action_label = String::new();
    snapshot.total_runs = snapshot.total_runs.saturating_add(1);
    snapshot.total_actions = snapshot.total_actions.saturating_add(actions_executed);
    snapshot.cancellation_status = match status {
        RunStatus::EmergencyStopped => "emergency stop",
        RunStatus::Stopped => "stop requested",
        _ => snapshot.cancellation_status.as_str(),
    }
    .to_string();
    if status == RunStatus::Failed {
        snapshot.last_error = Some(result.reason.clone());
    }
    snapshot.last_result = Some(result.clone());
    inner.push_event(EngineEvent::StateChanged {
        state: target_state,
        reason: result.reason.clone(),
    });
    inner.push_event(EngineEvent::Finished { result });
    // Reset control flags and timers for the next run.
    inner.pause_requested = false;
    inner.stop_requested = false;
    inner.emergency = false;
    inner.stop_reason.clear();
    inner.run_started = None;
    inner.paused_at = None;
    inner.paused_total = Duration::ZERO;
    shared.changed.notify_all();
    info!(status = ?status, cycles, actions_executed, elapsed, "macro run finished");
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
        let (tx, rx) = unbounded::<Command>();
        let input = Arc::new(InputStateManager::new());
        let worker = spawn_worker(shared.clone(), rx, backend.clone(), provider, input);
        Self {
            shared,
            tx,
            worker: Mutex::new(Some(worker)),
        }
    }

    /// Start a macro. Only valid in IDLE, STOPPED or ERROR.
    pub fn start(&self, macro_model: Macro, config: RuntimeConfig) -> MacroResult<()> {
        macro_model.validate()?;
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
            inner.snapshot.macro_id = Some(macro_model.id.clone());
            inner.snapshot.completed_actions = 0;
            inner.snapshot.failed_actions = 0;
            inner.snapshot.average_action_duration_ms = 0.0;
            inner.snapshot.last_action_timing = None;
            inner.snapshot.missed_deadlines = 0;
            inner.snapshot.cancellation_status = "none".into();
            inner.snapshot.macro_name = Some(macro_model.name.clone());
            inner.snapshot.repeat_count = macro_model.repeat_count;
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
        let job = Box::new(Job {
            macro_model,
            config,
        });
        if self.tx.send(Command::Run(job)).is_err() {
            let _ = self
                .shared
                .set_state(MacroState::Failed, "Worker thread is not available");
            return Err(MacroError::Io("worker thread is not available".into()));
        }
        Ok(())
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
        let mut inner = self.shared.lock();
        inner.events.drain(..).collect()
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
                            if inner.snapshot.state.is_active() {
                                let _ = inner.snapshot.state.transition(MacroState::Stopping);
                                inner.snapshot.state = MacroState::Stopping;
                            }
                            if inner.snapshot.state.transition(MacroState::Failed).is_ok() {
                                inner.snapshot.state = MacroState::Failed;
                            }
                            let panic_state = inner.snapshot.state;
                            inner.snapshot.state_reason = "Worker panic".into();
                            inner.push_event(EngineEvent::StateChanged {
                                state: panic_state,
                                reason: "Worker panic".into(),
                            });
                            inner.stop_requested = false;
                            inner.pause_requested = false;
                            inner.emergency = false;
                            inner.run_started = None;
                            shared.changed.notify_all();
                        }
                    }
                    Command::Shutdown => break,
                }
            }
        })
        .expect("spawn macro worker thread")
}
