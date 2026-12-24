//! Native execution runner for the legacy custom-macro prototype.
//!
//! The runner is honest and bounded:
//! - every enabled action either executes or fails with an explicit reason;
//! - unsupported actions fail with `unsupported_action` and the dependency;
//! - attempted, successful, failed, skipped and cancelled actions are counted
//!   separately;
//! - execution is bounded by a wall-clock timeout, a loop limit, an action
//!   invocation limit and cooperative cancellation;
//! - control actions use structured `body`/`then`/`else` action arrays, or, for
//!   loops without `body`, repeat the immediately following action.
//!
//! Detection/vision and statistics/metrics actions are not connected to this
//! legacy runner; they return an explicit unsupported-action error.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::Rng;
use serde_json::{json, Map, Value};

use crate::action::{ActionKind, ActionSupport};
use crate::definition::{new_action_id, ActionNode, CustomMacro};
use crate::history::{ActionReceipt, ExecutionHistory, ExecutionReport};
use crate::validation::{MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS};
use crate::variables::{DurationValue, VariableValue};

/// Hard cap on action invocations in one run, independent of loop settings.
pub const MAX_ACTION_INVOCATIONS: u64 = 1_000_000;
/// Hard cap on receipts kept in a report (counters are always complete).
pub const MAX_RECEIPTS: usize = 10_000;
const MAX_CHECKPOINTS: usize = 1_000;
const MAX_RECORDED_RESULTS: usize = 1_000;
const MAX_ERROR_NOTES: usize = 1_000;
const MAX_NESTED_ACTIONS: usize = 1_000;
const MAX_CONTROL_NESTING: u32 = 64;
const MAX_WAIT_SECONDS: f64 = 3600.0;
const SLEEP_SLICE: Duration = Duration::from_millis(5);

/// Cooperative cancellation handle for a running macro.
#[derive(Debug, Clone, Default)]
pub struct ExecutionHandle {
    cancelled: Arc<AtomicBool>,
}

impl ExecutionHandle {
    pub fn new() -> Self {
        Self::default()
    }

    /// Request cancellation. The runner stops at the next checkpoint and
    /// interrupts waits within one sleep slice.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Options for one execution run.
#[derive(Debug, Clone, Default)]
pub struct ExecutionOptions {
    /// Optional timeout override in seconds (0.001..=3600). `None` uses
    /// `execution_config.default_timeout_seconds`.
    pub timeout_override_seconds: Option<f64>,
    /// Optional cancellation handle supplied by the caller.
    pub control: Option<ExecutionHandle>,
}

/// Run a custom macro on a background thread and record the result.
///
/// The returned handle is not connected to this legacy entry point; use
/// [`spawn_run_with_options`] when cancellation is needed.
pub fn spawn_run(
    macro_model: CustomMacro,
    history: Arc<ExecutionHistory>,
    on_finish: impl FnOnce(ExecutionReport) + Send + 'static,
) {
    let (_handle, join) =
        spawn_run_with_options(macro_model, history, ExecutionOptions::default(), on_finish);
    drop(join);
}

/// Run a custom macro on a background thread with options.
///
/// Returns the cancellation handle and the worker join handle. The worker
/// records the report in history, calls `on_finish`, and then exits. Join the
/// worker handle to guarantee that no background thread remains.
pub fn spawn_run_with_options(
    macro_model: CustomMacro,
    history: Arc<ExecutionHistory>,
    options: ExecutionOptions,
    on_finish: impl FnOnce(ExecutionReport) + Send + 'static,
) -> (ExecutionHandle, JoinHandle<()>) {
    let handle = options.control.clone().unwrap_or_default();
    let worker_handle = handle.clone();
    let options_for_thread = ExecutionOptions {
        control: Some(handle.clone()),
        ..options
    };
    let join = thread::spawn(move || {
        let report = run_with_options(macro_model, options_for_thread);
        history.record(&report);
        on_finish(report);
    });
    (worker_handle, join)
}

/// Run a custom macro synchronously with default options and return its report.
///
/// The report is `completed` only when every enabled action ran. Unsupported
/// actions, invalid configurations, timeouts and loop-limit failures produce a
/// `failed` report with an explicit category and reason.
pub fn run(macro_model: CustomMacro) -> ExecutionReport {
    run_with_options(macro_model, ExecutionOptions::default())
}

/// Run a custom macro synchronously with options.
pub fn run_with_options(macro_model: CustomMacro, options: ExecutionOptions) -> ExecutionReport {
    let started = Instant::now();
    let control = options.control.clone().unwrap_or_default();

    if let Some(override_seconds) = options.timeout_override_seconds {
        if !valid_timeout(override_seconds) {
            return simple_report(
                &macro_model,
                "failed",
                "invalid_configuration",
                format!(
                    "Timeout override must be between {MIN_TIMEOUT_SECONDS} and {MAX_TIMEOUT_SECONDS} seconds"
                ),
                0,
                1,
                macro_model.actions.len() as u64,
                0,
                started,
            );
        }
    }

    let issues = crate::validation::validate(&macro_model);
    let critical: Vec<String> = issues
        .into_iter()
        .filter_map(|issue| match issue {
            crate::validation::ValidationError::Critical(message) => Some(message),
            crate::validation::ValidationError::Warning(_) => None,
        })
        .collect();
    if let Some(first) = critical.first() {
        let reason = if critical.len() == 1 {
            first.clone()
        } else {
            format!("{first} (+{} more validation error(s))", critical.len() - 1)
        };
        tracing::error!(macro_id = %macro_model.metadata.id, reason = %reason, "custom macro validation failed");
        let mut receipts = Vec::new();
        for node in macro_model.actions.iter().take(MAX_RECEIPTS) {
            receipts.push(receipt(node, "skipped", "Validation failed", 0.0));
        }
        let mut report = simple_report(
            &macro_model,
            "failed",
            "validation",
            reason,
            0,
            1,
            macro_model.actions.len() as u64,
            0,
            started,
        );
        report.action_receipts = receipts;
        return report;
    }

    let timeout_seconds = options
        .timeout_override_seconds
        .unwrap_or(macro_model.execution_config.default_timeout_seconds);
    let timeout = Duration::from_secs_f64(timeout_seconds);
    let deadline = started
        .checked_add(timeout)
        .unwrap_or_else(|| started + Duration::from_secs(MAX_TIMEOUT_SECONDS as u64));

    let mut state = RunState {
        macro_id: macro_model.metadata.id.clone(),
        macro_name: macro_model.metadata.name.clone(),
        started,
        deadline,
        timeout_seconds,
        control,
        max_loop_iterations: macro_model.execution_config.max_loop_iterations,
        attempted: 0,
        successful: 0,
        failed: 0,
        skipped: 0,
        cancelled: 0,
        receipts: Vec::new(),
        checkpoints: Vec::new(),
        recorded_results: Vec::new(),
        error_notes: Vec::new(),
        variables: BTreeMap::new(),
        timers: HashMap::new(),
        session_started: None,
        max_timing_deviation_ms: 0.0,
    };

    let flow = state.run_list(&macro_model.actions, 0, 0);
    let (status, category, reason) = match flow {
        Flow::Continue => ("completed", None, "Completed".to_string()),
        Flow::Abort(abort) => {
            if abort.cancelled {
                ("cancelled", Some("cancelled".to_string()), abort.reason)
            } else {
                ("failed", Some(abort.category.to_string()), abort.reason)
            }
        }
        Flow::Break | Flow::ContinueLoop => (
            "failed",
            Some("invalid_configuration".to_string()),
            "Loop control action used outside a loop".to_string(),
        ),
    };
    if let Some(category) = &category {
        if status == "cancelled" {
            tracing::info!(macro_id = %state.macro_id, reason = %reason, "custom macro cancelled");
        } else {
            tracing::error!(macro_id = %state.macro_id, category = %category, reason = %reason, "custom macro failed");
        }
    }
    let errors = state.failed
        + if status == "failed" && state.failed == 0 {
            1
        } else {
            0
        };
    let finished_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ExecutionReport {
        macro_id: state.macro_id,
        macro_name: state.macro_name,
        status: status.to_string(),
        reason,
        cycles: 1,
        actions_executed: state.successful,
        errors,
        duration_seconds: started.elapsed().as_secs_f64(),
        finished_at_unix,
        attempted_actions: state.attempted,
        successful_actions: state.successful,
        failed_actions: state.failed,
        skipped_actions: state.skipped,
        cancelled_actions: state.cancelled,
        failure_category: category,
        action_receipts: state.receipts,
        checkpoints: state.checkpoints,
        recorded_results: state.recorded_results,
        error_notes: state.error_notes,
    }
}

#[allow(clippy::too_many_arguments)]
fn simple_report(
    macro_model: &CustomMacro,
    status: &str,
    category: &str,
    reason: String,
    attempted: u64,
    errors: u64,
    skipped: u64,
    cancelled: u64,
    started: Instant,
) -> ExecutionReport {
    let finished_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ExecutionReport {
        macro_id: macro_model.metadata.id.clone(),
        macro_name: macro_model.metadata.name.clone(),
        status: status.to_string(),
        reason,
        cycles: 1,
        actions_executed: 0,
        errors,
        duration_seconds: started.elapsed().as_secs_f64(),
        finished_at_unix,
        attempted_actions: attempted,
        successful_actions: 0,
        failed_actions: 0,
        skipped_actions: skipped,
        cancelled_actions: cancelled,
        failure_category: Some(category.to_string()),
        action_receipts: Vec::new(),
        checkpoints: Vec::new(),
        recorded_results: Vec::new(),
        error_notes: Vec::new(),
    }
}

fn receipt(node: &ActionNode, status: &str, message: &str, duration_ms: f64) -> ActionReceipt {
    ActionReceipt {
        action_id: node.id.clone(),
        kind: kind_name(&node.kind),
        status: status.to_string(),
        message: message.to_string(),
        duration_ms,
    }
}

#[derive(Debug, Clone)]
struct Abort {
    category: &'static str,
    reason: String,
    cancelled: bool,
}

impl Abort {
    fn failed(category: &'static str, reason: impl Into<String>) -> Self {
        Self {
            category,
            reason: reason.into(),
            cancelled: false,
        }
    }

    fn cancelled(reason: impl Into<String>) -> Self {
        Self {
            category: "cancelled",
            reason: reason.into(),
            cancelled: true,
        }
    }
}

#[derive(Debug, Clone)]
enum Flow {
    Continue,
    Break,
    ContinueLoop,
    Abort(Abort),
}

#[derive(Debug, Clone)]
enum LoopKind {
    RepeatN { count: u64 },
    RepeatUntil { condition: ConditionExpr },
    WhileCondition { condition: ConditionExpr },
}

struct PreparedLoop {
    kind: LoopKind,
    body: Vec<ActionNode>,
    consumed: usize,
}

#[derive(Debug, Clone)]
enum ConditionExpr {
    VariableEquals {
        variable: String,
        value: VariableValue,
    },
    VariableGreaterThan {
        variable: String,
        value: VariableValue,
    },
    VariableLessThan {
        variable: String,
        value: VariableValue,
    },
    VariableIsTrue {
        variable: String,
    },
    TimingDeviationExceeds {
        limit_ms: f64,
    },
    FailedActionsExceeds {
        limit: u64,
    },
    ExecutionStatusIs {
        status: String,
    },
    Unsupported {
        kind: String,
        reason: String,
    },
}

enum ConditionFailure {
    Unsupported(String),
    Runtime(String),
}

impl ConditionFailure {
    fn into_abort(self) -> Abort {
        match self {
            ConditionFailure::Unsupported(message) => {
                Abort::failed("unsupported_dependency", message)
            }
            ConditionFailure::Runtime(message) => Abort::failed("runtime_error", message),
        }
    }
}

struct RunState {
    macro_id: String,
    macro_name: String,
    started: Instant,
    deadline: Instant,
    timeout_seconds: f64,
    control: ExecutionHandle,
    max_loop_iterations: u64,
    attempted: u64,
    successful: u64,
    failed: u64,
    skipped: u64,
    cancelled: u64,
    receipts: Vec<ActionReceipt>,
    checkpoints: Vec<String>,
    recorded_results: Vec<String>,
    error_notes: Vec<String>,
    variables: BTreeMap<String, VariableValue>,
    timers: HashMap<String, Instant>,
    session_started: Option<Instant>,
    max_timing_deviation_ms: f64,
}

impl RunState {
    fn check_interrupt(&self) -> Result<(), Abort> {
        if self.control.is_cancelled() {
            return Err(Abort::cancelled("Execution cancelled by user"));
        }
        if Instant::now() >= self.deadline {
            return Err(Abort::failed(
                "timeout",
                format!("Execution timed out after {:.3} s", self.timeout_seconds),
            ));
        }
        Ok(())
    }

    fn push_receipt(&mut self, node: &ActionNode, status: &str, message: &str, duration_ms: f64) {
        if self.receipts.len() < MAX_RECEIPTS {
            self.receipts
                .push(receipt(node, status, message, duration_ms));
        }
    }

    fn record_failed_or_cancelled(&mut self, node: &ActionNode, abort: &Abort, duration_ms: f64) {
        if abort.cancelled {
            self.cancelled += 1;
            self.push_receipt(node, "cancelled", &abort.reason, duration_ms);
        } else {
            self.failed += 1;
            self.push_receipt(node, "failed", &abort.reason, duration_ms);
        }
    }

    fn run_list(&mut self, actions: &[ActionNode], loop_depth: u32, nesting: u32) -> Flow {
        if nesting > MAX_CONTROL_NESTING {
            return Flow::Abort(Abort::failed(
                "invalid_configuration",
                format!("Control nesting exceeds the limit of {MAX_CONTROL_NESTING}"),
            ));
        }
        let mut index = 0usize;
        while index < actions.len() {
            if let Err(abort) = self.check_interrupt() {
                self.skipped += (actions.len() - index) as u64;
                return Flow::Abort(abort);
            }
            let node = &actions[index];
            if !node.enabled {
                self.skipped += 1;
                self.push_receipt(node, "skipped", "Action is disabled", 0.0);
                index += 1;
                continue;
            }
            if self.attempted >= MAX_ACTION_INVOCATIONS {
                let abort = Abort::failed(
                    "execution_limit_exceeded",
                    format!("Action invocation limit ({MAX_ACTION_INVOCATIONS}) exceeded"),
                );
                self.skipped += (actions.len() - index) as u64;
                self.failed += 1;
                self.push_receipt(node, "failed", &abort.reason, 0.0);
                return Flow::Abort(abort);
            }
            let action_started = Instant::now();
            self.attempted += 1;

            match node.kind {
                ActionKind::RepeatN | ActionKind::RepeatUntil | ActionKind::WhileCondition => {
                    let prepared = match self.prepare_loop(node, actions, index) {
                        Ok(prepared) => prepared,
                        Err(abort) => {
                            self.record_failed_or_cancelled(
                                node,
                                &abort,
                                action_started.elapsed().as_secs_f64() * 1000.0,
                            );
                            self.skipped += (actions.len() - index - 1) as u64;
                            return Flow::Abort(abort);
                        }
                    };
                    let consumed = prepared.consumed;
                    let flow = self.execute_loop(node, prepared, loop_depth, nesting);
                    match flow {
                        Flow::Continue => {
                            self.successful += 1;
                            self.push_receipt(
                                node,
                                "completed",
                                "",
                                action_started.elapsed().as_secs_f64() * 1000.0,
                            );
                            index += consumed;
                        }
                        Flow::Abort(abort) => {
                            self.record_failed_or_cancelled(
                                node,
                                &abort,
                                action_started.elapsed().as_secs_f64() * 1000.0,
                            );
                            self.skipped += (actions.len() - index - consumed) as u64;
                            return Flow::Abort(abort);
                        }
                        Flow::Break | Flow::ContinueLoop => {
                            // execute_loop converts break/continue from its body
                            // into normal loop completion, so this cannot happen.
                            self.successful += 1;
                            self.push_receipt(
                                node,
                                "completed",
                                "",
                                action_started.elapsed().as_secs_f64() * 1000.0,
                            );
                            index += consumed;
                        }
                    }
                }
                ActionKind::BreakLoop | ActionKind::ContinueLoop => {
                    if loop_depth == 0 {
                        let abort = Abort::failed(
                            "invalid_configuration",
                            format!(
                                "Action {}: {} used outside a loop",
                                index + 1,
                                kind_name(&node.kind)
                            ),
                        );
                        self.record_failed_or_cancelled(
                            node,
                            &abort,
                            action_started.elapsed().as_secs_f64() * 1000.0,
                        );
                        self.skipped += (actions.len() - index - 1) as u64;
                        return Flow::Abort(abort);
                    }
                    self.successful += 1;
                    self.push_receipt(
                        node,
                        "completed",
                        "",
                        action_started.elapsed().as_secs_f64() * 1000.0,
                    );
                    self.skipped += (actions.len() - index - 1) as u64;
                    return if matches!(node.kind, ActionKind::BreakLoop) {
                        Flow::Break
                    } else {
                        Flow::ContinueLoop
                    };
                }
                ActionKind::If => match self.execute_if(node, index, loop_depth, nesting) {
                    Ok(flow) => {
                        self.successful += 1;
                        self.push_receipt(
                            node,
                            "completed",
                            "",
                            action_started.elapsed().as_secs_f64() * 1000.0,
                        );
                        match flow {
                            Flow::Continue => index += 1,
                            Flow::Break | Flow::ContinueLoop => {
                                self.skipped += (actions.len() - index - 1) as u64;
                                return flow;
                            }
                            Flow::Abort(abort) => {
                                // execute_if reports aborts as errors, not flow.
                                self.failed += 1;
                                self.push_receipt(node, "failed", &abort.reason, 0.0);
                                self.skipped += (actions.len() - index - 1) as u64;
                                return Flow::Abort(abort);
                            }
                        }
                    }
                    Err(abort) => {
                        self.record_failed_or_cancelled(
                            node,
                            &abort,
                            action_started.elapsed().as_secs_f64() * 1000.0,
                        );
                        self.skipped += (actions.len() - index - 1) as u64;
                        return Flow::Abort(abort);
                    }
                },
                _ => match self.execute_leaf(node, index, action_started) {
                    Ok(()) => {
                        self.successful += 1;
                        self.push_receipt(
                            node,
                            "completed",
                            "",
                            action_started.elapsed().as_secs_f64() * 1000.0,
                        );
                        index += 1;
                    }
                    Err(abort) => {
                        self.record_failed_or_cancelled(
                            node,
                            &abort,
                            action_started.elapsed().as_secs_f64() * 1000.0,
                        );
                        self.skipped += (actions.len() - index - 1) as u64;
                        return Flow::Abort(abort);
                    }
                },
            }
        }
        Flow::Continue
    }

    fn prepare_loop(
        &self,
        node: &ActionNode,
        actions: &[ActionNode],
        index: usize,
    ) -> Result<PreparedLoop, Abort> {
        let invalid = |message: String| {
            Abort::failed(
                "invalid_configuration",
                format!("Action {}: {message}", index + 1),
            )
        };
        let config = node
            .config
            .as_object()
            .ok_or_else(|| invalid("parameters must be a JSON object".into()))?;
        let kind = match &node.kind {
            ActionKind::RepeatN => {
                let count = required_u64(config, "count").map_err(&invalid)?;
                if count == 0 {
                    return Err(invalid("RepeatN 'count' must be at least 1".into()));
                }
                if count > self.max_loop_iterations {
                    return Err(Abort::failed(
                        "loop_limit_exceeded",
                        format!(
                            "Action {}: RepeatN count {count} exceeds max_loop_iterations {}",
                            index + 1,
                            self.max_loop_iterations
                        ),
                    ));
                }
                LoopKind::RepeatN { count }
            }
            ActionKind::RepeatUntil => {
                let condition_value = config
                    .get("condition")
                    .ok_or_else(|| invalid("RepeatUntil needs a 'condition' object".into()))?;
                let condition = parse_condition(condition_value).map_err(&invalid)?;
                LoopKind::RepeatUntil { condition }
            }
            ActionKind::WhileCondition => {
                let condition_value = config
                    .get("condition")
                    .ok_or_else(|| invalid("WhileCondition needs a 'condition' object".into()))?;
                let condition = parse_condition(condition_value).map_err(&invalid)?;
                LoopKind::WhileCondition { condition }
            }
            _ => return Err(invalid("not a loop action".into())),
        };
        let (body, consumed) = if let Some(body_value) = config.get("body") {
            let list = parse_action_list(body_value, "body").map_err(&invalid)?;
            (list, 1)
        } else {
            let next = actions.get(index + 1).ok_or_else(|| {
                invalid(format!(
                    "{} needs a 'body' array or a following action to repeat",
                    kind_name(&node.kind)
                ))
            })?;
            (vec![next.clone()], 2)
        };
        Ok(PreparedLoop {
            kind,
            body,
            consumed,
        })
    }

    fn execute_loop(
        &mut self,
        node: &ActionNode,
        prepared: PreparedLoop,
        loop_depth: u32,
        nesting: u32,
    ) -> Flow {
        let limit = self.max_loop_iterations;
        let mut iterations: u64 = 0;
        loop {
            if let Err(abort) = self.check_interrupt() {
                return Flow::Abort(abort);
            }
            match &prepared.kind {
                LoopKind::RepeatN { count } => {
                    if iterations >= *count {
                        return Flow::Continue;
                    }
                }
                LoopKind::RepeatUntil { condition } => {
                    if iterations > 0 {
                        match self.eval_condition(condition) {
                            Ok(true) => return Flow::Continue,
                            Ok(false) => {}
                            Err(err) => return Flow::Abort(err.into_abort()),
                        }
                    }
                }
                LoopKind::WhileCondition { condition } => match self.eval_condition(condition) {
                    Ok(true) => {}
                    Ok(false) => return Flow::Continue,
                    Err(err) => return Flow::Abort(err.into_abort()),
                },
            }
            if iterations >= limit {
                return Flow::Abort(Abort::failed(
                    "loop_limit_exceeded",
                    format!(
                        "Action: loop '{}' exceeded max_loop_iterations ({limit})",
                        kind_name(&node.kind)
                    ),
                ));
            }
            iterations += 1;
            match self.run_list(&prepared.body, loop_depth + 1, nesting + 1) {
                Flow::Continue | Flow::ContinueLoop => {}
                Flow::Break => return Flow::Continue,
                Flow::Abort(abort) => return Flow::Abort(abort),
            }
        }
    }

    fn execute_if(
        &mut self,
        node: &ActionNode,
        position: usize,
        loop_depth: u32,
        nesting: u32,
    ) -> Result<Flow, Abort> {
        let invalid = |message: String| {
            Abort::failed(
                "invalid_configuration",
                format!("Action {}: {message}", position + 1),
            )
        };
        let config = node
            .config
            .as_object()
            .ok_or_else(|| invalid("parameters must be a JSON object".into()))?;
        let condition_value = config
            .get("condition")
            .ok_or_else(|| invalid("If needs a 'condition' object".into()))?;
        let condition = parse_condition(condition_value).map_err(&invalid)?;
        let then_actions = match config.get("then") {
            Some(value) => parse_action_list(value, "then").map_err(&invalid)?,
            None => Vec::new(),
        };
        let else_actions = match config.get("else") {
            Some(value) => parse_action_list(value, "else").map_err(&invalid)?,
            None => Vec::new(),
        };
        if !config.contains_key("then") && !config.contains_key("else") {
            return Err(invalid("If needs a 'then' or 'else' action list".into()));
        }
        let branch = match self.eval_condition(&condition) {
            Ok(true) => then_actions,
            Ok(false) => else_actions,
            Err(err) => return Err(err.into_abort()),
        };
        if branch.is_empty() {
            return Ok(Flow::Continue);
        }
        Ok(self.run_list(&branch, loop_depth, nesting + 1))
    }

    fn eval_condition(&self, condition: &ConditionExpr) -> Result<bool, ConditionFailure> {
        match condition {
            ConditionExpr::Unsupported { kind, reason } => Err(ConditionFailure::Unsupported(
                format!("condition '{kind}' cannot be evaluated: {reason}"),
            )),
            ConditionExpr::VariableEquals { variable, value } => {
                let actual = self.variable(variable)?;
                Ok(values_equal(actual, value))
            }
            ConditionExpr::VariableGreaterThan { variable, value } => {
                let left = numeric(self.variable(variable)?).ok_or_else(|| {
                    ConditionFailure::Runtime(format!(
                        "variable '{variable}' is not a number or duration"
                    ))
                })?;
                let right = numeric(value).ok_or_else(|| {
                    ConditionFailure::Runtime(
                        "comparison value must be a number, integer or duration".into(),
                    )
                })?;
                Ok(left > right)
            }
            ConditionExpr::VariableLessThan { variable, value } => {
                let left = numeric(self.variable(variable)?).ok_or_else(|| {
                    ConditionFailure::Runtime(format!(
                        "variable '{variable}' is not a number or duration"
                    ))
                })?;
                let right = numeric(value).ok_or_else(|| {
                    ConditionFailure::Runtime(
                        "comparison value must be a number, integer or duration".into(),
                    )
                })?;
                Ok(left < right)
            }
            ConditionExpr::VariableIsTrue { variable } => match self.variable(variable)? {
                VariableValue::Boolean(true) => Ok(true),
                VariableValue::Boolean(false) => Ok(false),
                _ => Err(ConditionFailure::Runtime(format!(
                    "variable '{variable}' is not a boolean"
                ))),
            },
            ConditionExpr::TimingDeviationExceeds { limit_ms } => {
                Ok(self.max_timing_deviation_ms > *limit_ms)
            }
            ConditionExpr::FailedActionsExceeds { limit } => Ok(self.failed > *limit),
            ConditionExpr::ExecutionStatusIs { status } => Ok(status == "running"),
        }
    }

    fn variable(&self, name: &str) -> Result<&VariableValue, ConditionFailure> {
        self.variables
            .get(name)
            .ok_or_else(|| ConditionFailure::Runtime(format!("variable '{name}' is not set")))
    }

    fn execute_leaf(
        &mut self,
        node: &ActionNode,
        position: usize,
        _action_started: Instant,
    ) -> Result<(), Abort> {
        let invalid = |message: String| {
            Abort::failed(
                "invalid_configuration",
                format!("Action {}: {message}", position + 1),
            )
        };
        let runtime = |message: String| {
            Abort::failed(
                "runtime_error",
                format!("Action {}: {message}", position + 1),
            )
        };
        let config = node
            .config
            .as_object()
            .ok_or_else(|| invalid("parameters must be a JSON object".into()))?;

        match &node.kind {
            ActionKind::Wait => {
                let min = optional_f64(config, "min_seconds")
                    .map_err(&invalid)?
                    .ok_or_else(|| invalid("Wait needs a numeric 'min_seconds'".into()))?;
                let max = optional_f64(config, "max_seconds")
                    .map_err(&invalid)?
                    .unwrap_or(min);
                if !min.is_finite()
                    || !max.is_finite()
                    || min < 0.0
                    || max < min
                    || max > MAX_WAIT_SECONDS
                {
                    return Err(invalid(format!(
                        "Wait needs 0 <= min_seconds <= max_seconds <= {MAX_WAIT_SECONDS}"
                    )));
                }
                let seconds = if (max - min).abs() < f64::EPSILON {
                    min
                } else if max > min {
                    rand::thread_rng().gen_range(min..=max)
                } else {
                    min
                };
                let requested = Duration::from_secs_f64(seconds);
                let sleep_started = Instant::now();
                match interruptible_sleep(requested, &self.control, self.deadline) {
                    WaitOutcome::Done => {
                        let actual = sleep_started.elapsed().as_secs_f64();
                        let deviation_ms = (actual - seconds).abs() * 1000.0;
                        if deviation_ms > self.max_timing_deviation_ms {
                            self.max_timing_deviation_ms = deviation_ms;
                        }
                        Ok(())
                    }
                    WaitOutcome::Cancelled => Err(Abort::cancelled("Cancelled while waiting")),
                    WaitOutcome::TimedOut => Err(Abort::failed(
                        "timeout",
                        format!(
                            "Execution timed out after {:.3} s while waiting for action {}",
                            self.timeout_seconds,
                            position + 1
                        ),
                    )),
                }
            }
            ActionKind::LogMessage => {
                let message = required_nonempty_string(config, "message").map_err(&invalid)?;
                tracing::info!(
                    macro_id = %self.macro_id,
                    action_index = position,
                    message = %message,
                    "custom macro message"
                );
                Ok(())
            }
            ActionKind::SetVariable => {
                let name = required_nonempty_string(config, "name").map_err(&invalid)?;
                validate_name(&name, "variable name").map_err(&invalid)?;
                let value = config
                    .get("value")
                    .ok_or_else(|| invalid("SetVariable needs a 'value'".into()))?;
                let parsed = parse_literal_value(value).map_err(&invalid)?;
                self.variables.insert(name, parsed);
                Ok(())
            }
            ActionKind::GetVariable => {
                let name = required_nonempty_string(config, "name").map_err(&invalid)?;
                validate_name(&name, "variable name").map_err(&invalid)?;
                if !self.variables.contains_key(&name) {
                    return Err(runtime(format!("variable '{name}' is not set")));
                }
                tracing::info!(
                    macro_id = %self.macro_id,
                    action_index = position,
                    variable = %name,
                    "custom macro variable read"
                );
                Ok(())
            }
            ActionKind::ResetVariable => {
                let name = optional_string(config, "name").map_err(&invalid)?;
                match name {
                    Some(name) => {
                        validate_name(&name, "variable name").map_err(&invalid)?;
                        if self.variables.remove(&name).is_none() {
                            return Err(runtime(format!(
                                "cannot reset variable '{name}': it is not set"
                            )));
                        }
                    }
                    None => self.variables.clear(),
                }
                Ok(())
            }
            ActionKind::StartTimer => {
                let name = optional_string(config, "name")
                    .map_err(&invalid)?
                    .unwrap_or_else(|| "default".into());
                validate_name(&name, "timer name").map_err(&invalid)?;
                if self.timers.contains_key(&name) {
                    return Err(runtime(format!("timer '{name}' is already running")));
                }
                self.timers.insert(name, Instant::now());
                Ok(())
            }
            ActionKind::StopTimer => {
                let name = optional_string(config, "name")
                    .map_err(&invalid)?
                    .unwrap_or_else(|| "default".into());
                validate_name(&name, "timer name").map_err(&invalid)?;
                let started = self
                    .timers
                    .remove(&name)
                    .ok_or_else(|| runtime(format!("timer '{name}' is not running")))?;
                let store = optional_string(config, "store")
                    .map_err(&invalid)?
                    .unwrap_or_else(|| format!("{name}_duration"));
                validate_name(&store, "store variable name").map_err(&invalid)?;
                self.variables.insert(
                    store,
                    VariableValue::Duration(DurationValue {
                        seconds: started.elapsed().as_secs_f64(),
                    }),
                );
                Ok(())
            }
            ActionKind::CreateCheckpoint | ActionKind::CreateExecutionCheckpoint => {
                let name = optional_string(config, "name")
                    .map_err(&invalid)?
                    .unwrap_or_else(|| "checkpoint".into());
                let name = name.trim().to_string();
                if name.is_empty() || name.chars().count() > 100 {
                    return Err(invalid(
                        "checkpoint 'name' must be 1..=100 characters".into(),
                    ));
                }
                if self.checkpoints.len() >= MAX_CHECKPOINTS {
                    return Err(runtime(format!(
                        "checkpoint limit ({MAX_CHECKPOINTS}) exceeded"
                    )));
                }
                tracing::info!(
                    macro_id = %self.macro_id,
                    action_index = position,
                    checkpoint = %name,
                    "custom macro checkpoint"
                );
                self.checkpoints.push(name);
                Ok(())
            }
            ActionKind::CompareVariables => {
                let left = required_nonempty_string(config, "left").map_err(&invalid)?;
                validate_name(&left, "left variable name").map_err(&invalid)?;
                let left_value = self
                    .variables
                    .get(&left)
                    .cloned()
                    .ok_or_else(|| runtime(format!("variable '{left}' is not set")))?;
                let operator = required_nonempty_string(config, "operator").map_err(&invalid)?;
                let right_raw = config
                    .get("right")
                    .ok_or_else(|| invalid("CompareVariables needs a 'right' value".into()))?;
                let right_value = match right_raw.as_object() {
                    Some(object) if object.len() == 1 && object.contains_key("variable") => {
                        let variable = object
                            .get("variable")
                            .and_then(Value::as_str)
                            .ok_or_else(|| invalid("'right.variable' must be a string".into()))?;
                        validate_name(variable, "right variable name").map_err(&invalid)?;
                        self.variables
                            .get(variable)
                            .cloned()
                            .ok_or_else(|| runtime(format!("variable '{variable}' is not set")))?
                    }
                    _ => parse_literal_value(right_raw).map_err(&invalid)?,
                };
                let result = match operator.as_str() {
                    "==" => values_equal(&left_value, &right_value),
                    "!=" => !values_equal(&left_value, &right_value),
                    ">" | ">=" | "<" | "<=" => {
                        let a = numeric(&left_value).ok_or_else(|| {
                            runtime(format!("variable '{left}' is not a number or duration"))
                        })?;
                        let b = numeric(&right_value).ok_or_else(|| {
                            runtime("comparison value must be a number, integer or duration".into())
                        })?;
                        match operator.as_str() {
                            ">" => a > b,
                            ">=" => a >= b,
                            "<" => a < b,
                            _ => a <= b,
                        }
                    }
                    other => return Err(invalid(format!("unknown comparison operator '{other}'"))),
                };
                let store = optional_string(config, "store")
                    .map_err(&invalid)?
                    .unwrap_or_else(|| "last_comparison".into());
                validate_name(&store, "store variable name").map_err(&invalid)?;
                self.variables.insert(store, VariableValue::Boolean(result));
                Ok(())
            }
            ActionKind::CheckExecutionStatus => {
                let status = required_nonempty_string(config, "status").map_err(&invalid)?;
                let normalized = status.trim().to_ascii_lowercase();
                if ![
                    "running",
                    "paused",
                    "completed",
                    "stopped",
                    "emergency_stopped",
                    "failed",
                ]
                .contains(&normalized.as_str())
                {
                    return Err(invalid(format!("unknown execution status '{status}'")));
                }
                if normalized == "running" {
                    Ok(())
                } else {
                    Err(runtime(format!(
                        "expected execution status '{normalized}' but the current status is 'running'"
                    )))
                }
            }
            ActionKind::StartSession => {
                if self.session_started.is_some() {
                    return Err(runtime(
                        "StartSession called while a session is already active".into(),
                    ));
                }
                self.session_started = Some(Instant::now());
                tracing::info!(macro_id = %self.macro_id, "custom macro session started");
                Ok(())
            }
            ActionKind::EndSession => {
                let started = self.session_started.take().ok_or_else(|| {
                    runtime("EndSession called without an active StartSession".into())
                })?;
                tracing::info!(
                    macro_id = %self.macro_id,
                    duration_seconds = started.elapsed().as_secs_f64(),
                    "custom macro session ended"
                );
                Ok(())
            }
            ActionKind::RecordActionResult => {
                let result = required_nonempty_string(config, "result").map_err(&invalid)?;
                if result.chars().count() > 200 {
                    return Err(invalid(
                        "RecordActionResult 'result' must be 200 characters or fewer".into(),
                    ));
                }
                if self.recorded_results.len() >= MAX_RECORDED_RESULTS {
                    return Err(runtime(format!(
                        "recorded results limit ({MAX_RECORDED_RESULTS}) exceeded"
                    )));
                }
                tracing::info!(
                    macro_id = %self.macro_id,
                    action_index = position,
                    result = %result,
                    "custom macro action result recorded"
                );
                self.recorded_results.push(result);
                Ok(())
            }
            ActionKind::RecordError => {
                let message = required_nonempty_string(config, "message").map_err(&invalid)?;
                if message.chars().count() > 500 {
                    return Err(invalid(
                        "RecordError 'message' must be 500 characters or fewer".into(),
                    ));
                }
                if self.error_notes.len() >= MAX_ERROR_NOTES {
                    return Err(runtime(format!(
                        "error notes limit ({MAX_ERROR_NOTES}) exceeded"
                    )));
                }
                tracing::error!(
                    macro_id = %self.macro_id,
                    action_index = position,
                    message = %message,
                    "custom macro recorded error"
                );
                self.error_notes.push(message);
                Ok(())
            }
            ActionKind::ExportExecutionReport => {
                let path = required_nonempty_string(config, "path").map_err(&invalid)?;
                if path.chars().count() > 500 {
                    return Err(invalid(
                        "ExportExecutionReport 'path' must be 500 characters or fewer".into(),
                    ));
                }
                let snapshot = json!({
                    "schema": "villadion-custom-macro-execution-snapshot/v1",
                    "macro_id": self.macro_id,
                    "macro_name": self.macro_name,
                    "status": "in_progress",
                    "attempted_actions": self.attempted,
                    "successful_actions": self.successful,
                    "failed_actions": self.failed,
                    "skipped_actions": self.skipped,
                    "cancelled_actions": self.cancelled,
                    "checkpoints": self.checkpoints,
                    "recorded_results": self.recorded_results,
                    "error_notes": self.error_notes,
                    "elapsed_seconds": self.started.elapsed().as_secs_f64(),
                });
                villadion_core::io::atomic_write_json(Path::new(&path), &snapshot).map_err(
                    |err| {
                        runtime(format!(
                            "could not export execution report to '{path}': {err}"
                        ))
                    },
                )?;
                Ok(())
            }
            other => {
                let reason = match other.support() {
                    ActionSupport::Unsupported(reason) => reason,
                    ActionSupport::Implemented => "action is not wired into the runner",
                };
                Err(Abort::failed(
                    "unsupported_action",
                    format!(
                        "Unsupported action '{}' at position {}: {reason}",
                        kind_name(other),
                        position + 1
                    ),
                ))
            }
        }
    }
}

// ---------------------------------------------------------------- helpers

enum WaitOutcome {
    Done,
    Cancelled,
    TimedOut,
}

fn interruptible_sleep(
    duration: Duration,
    control: &ExecutionHandle,
    deadline: Instant,
) -> WaitOutcome {
    let target = Instant::now() + duration;
    loop {
        if control.is_cancelled() {
            return WaitOutcome::Cancelled;
        }
        let now = Instant::now();
        if now >= target {
            return WaitOutcome::Done;
        }
        if now >= deadline {
            return WaitOutcome::TimedOut;
        }
        let until = target.min(deadline);
        let remaining = until.saturating_duration_since(now);
        let slice = remaining.min(SLEEP_SLICE);
        if !slice.is_zero() {
            thread::sleep(slice);
        }
    }
}

fn valid_timeout(value: f64) -> bool {
    value.is_finite() && (MIN_TIMEOUT_SECONDS..=MAX_TIMEOUT_SECONDS).contains(&value)
}

fn kind_name(kind: &ActionKind) -> String {
    format!("{kind:?}")
}

fn optional_string(config: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match config.get(key) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("'{key}' must be a string")),
    }
}

fn required_nonempty_string(config: &Map<String, Value>, key: &str) -> Result<String, String> {
    match optional_string(config, key)? {
        Some(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(format!(
            "'{key}' is required and must be a non-empty string"
        )),
    }
}

fn optional_f64(config: &Map<String, Value>, key: &str) -> Result<Option<f64>, String> {
    match config.get(key) {
        None => Ok(None),
        Some(Value::Number(number)) => number
            .as_f64()
            .filter(|value| value.is_finite())
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be a finite number")),
        Some(_) => Err(format!("'{key}' must be a number")),
    }
}

fn required_u64(config: &Map<String, Value>, key: &str) -> Result<u64, String> {
    match config.get(key) {
        Some(Value::Number(number)) => number
            .as_u64()
            .ok_or_else(|| format!("'{key}' must be a non-negative integer")),
        Some(_) => Err(format!("'{key}' must be a non-negative integer")),
        None => Err(format!("'{key}' is required")),
    }
}

fn validate_name(name: &str, what: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > 64 {
        return Err(format!("{what} must be 1..=64 characters"));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(format!(
            "{what} may contain only letters, digits, '_', '-' and '.'"
        ));
    }
    Ok(())
}

fn parse_literal_value(value: &Value) -> Result<VariableValue, String> {
    match value {
        Value::Bool(flag) => Ok(VariableValue::Boolean(*flag)),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Ok(VariableValue::Integer(integer))
            } else if let Some(float) = number.as_f64() {
                if float.is_finite() {
                    Ok(VariableValue::Float(float))
                } else {
                    Err("number must be finite".into())
                }
            } else {
                Err("unsupported number".into())
            }
        }
        Value::String(text) => Ok(VariableValue::String(text.clone())),
        Value::Object(object) => {
            if let Some(value) = object.get("bool") {
                return value
                    .as_bool()
                    .map(VariableValue::Boolean)
                    .ok_or_else(|| "'bool' wrapper must contain a boolean".into());
            }
            if let Some(value) = object.get("boolean") {
                return value
                    .as_bool()
                    .map(VariableValue::Boolean)
                    .ok_or_else(|| "'boolean' wrapper must contain a boolean".into());
            }
            if let Some(value) = object.get("integer").or_else(|| object.get("int")) {
                return value
                    .as_i64()
                    .map(VariableValue::Integer)
                    .ok_or_else(|| "'integer' wrapper must contain an integer".into());
            }
            if let Some(value) = object.get("float") {
                return value
                    .as_f64()
                    .filter(|number| number.is_finite())
                    .map(VariableValue::Float)
                    .ok_or_else(|| "'float' wrapper must contain a finite number".into());
            }
            if let Some(value) = object.get("string") {
                return value
                    .as_str()
                    .map(|text| VariableValue::String(text.to_string()))
                    .ok_or_else(|| "'string' wrapper must contain a string".into());
            }
            if let Some(kind) = object.get("type").and_then(Value::as_str) {
                let raw = object.get("value").unwrap_or(&Value::Null);
                return match kind {
                    "bool" | "boolean" => raw
                        .as_bool()
                        .map(VariableValue::Boolean)
                        .ok_or_else(|| "boolean value must be a bool".into()),
                    "int" | "integer" => raw
                        .as_i64()
                        .map(VariableValue::Integer)
                        .ok_or_else(|| "integer value must be an integer".into()),
                    "float" => raw
                        .as_f64()
                        .filter(|number| number.is_finite())
                        .map(VariableValue::Float)
                        .ok_or_else(|| "float value must be a finite number".into()),
                    "string" => raw
                        .as_str()
                        .map(|text| VariableValue::String(text.to_string()))
                        .ok_or_else(|| "string value must be a string".into()),
                    "duration" => {
                        let seconds = object
                            .get("seconds")
                            .or_else(|| raw.get("seconds"))
                            .and_then(Value::as_f64)
                            .filter(|number| number.is_finite() && *number >= 0.0)
                            .ok_or_else(|| {
                                String::from("duration value needs non-negative 'seconds'")
                            })?;
                        Ok(VariableValue::Duration(DurationValue { seconds }))
                    }
                    other => Err(format!("unsupported variable value type '{other}'")),
                };
            }
            Err(
                "unsupported variable value object: expected bool, number, string or typed wrapper"
                    .to_string(),
            )
        }
        Value::Null | Value::Array(_) => {
            Err("unsupported variable value: expected bool, number, string or typed wrapper".into())
        }
    }
}

fn parse_condition(value: &Value) -> Result<ConditionExpr, String> {
    let object = value.as_object().ok_or("condition must be a JSON object")?;
    let kind = object
        .get("type")
        .and_then(Value::as_str)
        .ok_or("condition needs a string 'type'")?;
    match kind {
        "variable_equals" | "variable_greater_than" | "variable_less_than" => {
            let variable = required_nonempty_string(object, "variable")?;
            validate_name(&variable, "condition variable name")?;
            let raw = object.get("value").ok_or("condition needs a 'value'")?;
            let value = parse_literal_value(raw)?;
            Ok(match kind {
                "variable_equals" => ConditionExpr::VariableEquals { variable, value },
                "variable_greater_than" => ConditionExpr::VariableGreaterThan { variable, value },
                _ => ConditionExpr::VariableLessThan { variable, value },
            })
        }
        "variable_is_true" => {
            let variable = required_nonempty_string(object, "variable")?;
            validate_name(&variable, "condition variable name")?;
            Ok(ConditionExpr::VariableIsTrue { variable })
        }
        "detection_is_true" => Ok(ConditionExpr::Unsupported {
            kind: kind.to_string(),
            reason: "vision/detection subsystem is not connected to this legacy runner".into(),
        }),
        "detection_id_available" => {
            if let Some(raw) = object.get("tracking_id") {
                if raw.as_u64().is_none() {
                    return Err("'tracking_id' must be a non-negative integer".into());
                }
            }
            Ok(ConditionExpr::Unsupported {
                kind: kind.to_string(),
                reason: "vision/detection subsystem is not connected to this legacy runner".into(),
            })
        }
        "timing_deviation_exceeds" => {
            let limit = object
                .get("limit_ms")
                .and_then(Value::as_f64)
                .filter(|value| value.is_finite() && *value >= 0.0)
                .ok_or("'limit_ms' must be a finite non-negative number")?;
            Ok(ConditionExpr::TimingDeviationExceeds { limit_ms: limit })
        }
        "failed_actions_exceeds" => {
            let limit = required_u64(object, "limit")?;
            Ok(ConditionExpr::FailedActionsExceeds { limit })
        }
        "execution_status_is" => {
            let status = required_nonempty_string(object, "status")?;
            let normalized = status.trim().to_ascii_lowercase();
            if ![
                "running",
                "paused",
                "completed",
                "stopped",
                "emergency_stopped",
                "failed",
            ]
            .contains(&normalized.as_str())
            {
                return Err(format!("unknown execution status '{status}'"));
            }
            Ok(ConditionExpr::ExecutionStatusIs { status: normalized })
        }
        other => Err(format!("unknown condition type '{other}'")),
    }
}

fn parse_inline_action(value: &Value) -> Result<ActionNode, String> {
    let object = value
        .as_object()
        .ok_or("nested action must be a JSON object")?;
    let enabled = match object.get("enabled") {
        None => true,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err("'enabled' must be a boolean".into()),
    };
    let id = match object.get("id") {
        None => new_action_id(),
        Some(Value::String(id)) if !id.trim().is_empty() => id.clone(),
        Some(_) => return Err("action 'id' must be a non-empty string".into()),
    };
    let kind_name_raw = object
        .get("type")
        .or_else(|| object.get("kind"))
        .and_then(Value::as_str)
        .ok_or("nested action needs a string 'type' or 'kind'")?;
    let kind: ActionKind = serde_json::from_value(Value::String(kind_name_raw.to_string()))
        .map_err(|err| format!("unknown action kind '{kind_name_raw}': {err}"))?;
    if let Some(config) = object.get("config") {
        if !config.is_object() {
            return Err(format!(
                "action '{kind_name_raw}' parameters must be a JSON object"
            ));
        }
        return Ok(ActionNode {
            id,
            kind,
            enabled,
            config: config.clone(),
        });
    }
    let mut config = object.clone();
    config.remove("type");
    config.remove("kind");
    config.remove("enabled");
    config.remove("id");
    Ok(ActionNode {
        id,
        kind,
        enabled,
        config: Value::Object(config),
    })
}

fn parse_action_list(value: &Value, key: &str) -> Result<Vec<ActionNode>, String> {
    let array = value
        .as_array()
        .ok_or_else(|| format!("'{key}' must be an array of actions"))?;
    if array.len() > MAX_NESTED_ACTIONS {
        return Err(format!(
            "'{key}' has more than {MAX_NESTED_ACTIONS} actions"
        ));
    }
    array.iter().map(parse_inline_action).collect()
}

fn numeric(value: &VariableValue) -> Option<f64> {
    match value {
        VariableValue::Integer(integer) => Some(*integer as f64),
        VariableValue::Float(float) => Some(*float),
        VariableValue::Duration(duration) => Some(duration.seconds),
        _ => None,
    }
}

fn values_equal(left: &VariableValue, right: &VariableValue) -> bool {
    if let (Some(a), Some(b)) = (numeric(left), numeric(right)) {
        return (a - b).abs() < 1e-9;
    }
    left == right
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::{
        ActionNode, CustomMacro, ErrorConfig, ExecutionConfig, MacroMetadata, StatisticsConfig,
        CUSTOM_MACRO_SCHEMA,
    };
    use serde_json::json;

    fn sample_with_limits(actions: Vec<ActionNode>, timeout: f64, max_loops: u64) -> CustomMacro {
        CustomMacro {
            schema: CUSTOM_MACRO_SCHEMA.into(),
            metadata: MacroMetadata::new("test".into(), "Test".into(), String::new(), "1".into()),
            execution_config: ExecutionConfig {
                max_loop_iterations: max_loops,
                default_timeout_seconds: timeout,
                pause_on_error: true,
            },
            statistics_config: StatisticsConfig::default(),
            error_config: ErrorConfig::default(),
            category: None,
            actions,
        }
    }

    fn sample(actions: Vec<ActionNode>) -> CustomMacro {
        sample_with_limits(actions, 30.0, 10_000)
    }

    fn action(kind: ActionKind, config: Value) -> ActionNode {
        ActionNode::new(kind, config)
    }

    fn assert_invariant(report: &ExecutionReport) {
        assert_eq!(
            report.attempted_actions,
            report.successful_actions + report.failed_actions + report.cancelled_actions,
            "attempted must equal successful + failed + cancelled: {report:?}"
        );
        assert_eq!(report.actions_executed, report.successful_actions);
    }

    #[test]
    fn wait_and_log_actions_run() {
        let model = sample(vec![
            action(
                ActionKind::Wait,
                json!({"min_seconds": 0.001, "max_seconds": 0.001}),
            ),
            action(ActionKind::LogMessage, json!({"message": "hello"})),
        ]);
        let report = run(model);
        assert_eq!(report.status, "completed");
        assert_eq!(report.actions_executed, 2);
        assert_eq!(report.errors, 0);
        assert_eq!(report.attempted_actions, 2);
        assert_eq!(report.successful_actions, 2);
        assert_eq!(report.failed_actions, 0);
        assert_eq!(report.skipped_actions, 0);
        assert_eq!(report.cancelled_actions, 0);
        assert_eq!(report.failure_category, None);
        assert_invariant(&report);
    }

    #[test]
    fn basic_state_actions_execute_for_real() {
        let dir = std::env::temp_dir().join(format!("villadion-custom-run-{}", new_action_id()));
        let export_path = dir.join("report.json");
        let model = sample(vec![
            action(ActionKind::StartSession, json!({})),
            action(
                ActionKind::SetVariable,
                json!({"name": "counter", "value": 3}),
            ),
            action(ActionKind::GetVariable, json!({"name": "counter"})),
            action(ActionKind::StartTimer, json!({"name": "t"})),
            action(
                ActionKind::StopTimer,
                json!({"name": "t", "store": "elapsed"}),
            ),
            action(ActionKind::GetVariable, json!({"name": "elapsed"})),
            action(ActionKind::CreateCheckpoint, json!({"name": "cp1"})),
            action(
                ActionKind::CreateExecutionCheckpoint,
                json!({"name": "cp2"}),
            ),
            action(ActionKind::RecordActionResult, json!({"result": "cast-ok"})),
            action(ActionKind::RecordError, json!({"message": "note only"})),
            action(
                ActionKind::ExportExecutionReport,
                json!({"path": export_path.to_string_lossy()}),
            ),
            action(ActionKind::EndSession, json!({})),
            action(ActionKind::ResetVariable, json!({"name": "counter"})),
            action(ActionKind::ResetVariable, json!({})),
        ]);
        let report = run(model);
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(report.successful_actions, 14);
        assert_eq!(report.failure_category, None);
        assert_eq!(
            report.checkpoints,
            vec!["cp1".to_string(), "cp2".to_string()]
        );
        assert_eq!(report.recorded_results, vec!["cast-ok".to_string()]);
        assert_eq!(report.error_notes, vec!["note only".to_string()]);
        assert_invariant(&report);
        let exported: Value = villadion_core::io::read_json(&export_path).expect("export file");
        assert_eq!(exported["status"], "in_progress");
        assert_eq!(exported["macro_id"], "test");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn if_else_branch_and_comparisons_work() {
        let true_model = sample(vec![
            action(
                ActionKind::SetVariable,
                json!({"name": "detected", "value": {"bool": true}}),
            ),
            action(
                ActionKind::If,
                json!({
                    "condition": {"type": "variable_is_true", "variable": "detected"},
                    "then": [
                        {"type": "record_action_result", "result": "then-branch"}
                    ],
                    "else": [
                        {"type": "record_action_result", "result": "else-branch"}
                    ]
                }),
            ),
            action(
                ActionKind::SetVariable,
                json!({"name": "level", "value": 7}),
            ),
            action(
                ActionKind::CompareVariables,
                json!({"left": "level", "operator": ">", "right": 5}),
            ),
            action(
                ActionKind::If,
                json!({
                    "condition": {"type": "variable_is_true", "variable": "last_comparison"},
                    "then": [{"type": "record_action_result", "result": "bigger"}]
                }),
            ),
        ]);
        let report = run(true_model);
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(
            report.recorded_results,
            vec!["then-branch".to_string(), "bigger".to_string()]
        );
        // SetVariable, If, nested RecordActionResult, SetVariable,
        // CompareVariables, If, nested RecordActionResult = 7 invocations.
        assert_eq!(report.successful_actions, 7);
        assert_invariant(&report);

        let false_model = sample(vec![action(
            ActionKind::If,
            json!({
                "condition": {"type": "variable_equals", "variable": "missing_ok", "value": true},
                "then": [{"type": "record_action_result", "result": "then"}],
                "else": [{"type": "record_action_result", "result": "else"}]
            }),
        )]);
        let report = run(false_model);
        assert_eq!(report.status, "failed");
        assert_eq!(report.failure_category.as_deref(), Some("runtime_error"));
        assert!(report.reason.contains("missing_ok"));

        let else_model = sample(vec![
            action(
                ActionKind::SetVariable,
                json!({"name": "flag", "value": false}),
            ),
            action(
                ActionKind::If,
                json!({
                    "condition": {"type": "variable_is_true", "variable": "flag"},
                    "then": [{"type": "record_action_result", "result": "then"}],
                    "else": [{"type": "record_action_result", "result": "else"}]
                }),
            ),
        ]);
        let report = run(else_model);
        assert_eq!(report.status, "completed");
        assert_eq!(report.recorded_results, vec!["else".to_string()]);
    }

    #[test]
    fn check_execution_status_reports_real_state() {
        let ok = sample(vec![action(
            ActionKind::CheckExecutionStatus,
            json!({"status": "running"}),
        )]);
        assert_eq!(run(ok).status, "completed");

        let fail = sample(vec![action(
            ActionKind::CheckExecutionStatus,
            json!({"status": "completed"}),
        )]);
        let report = run(fail);
        assert_eq!(report.status, "failed");
        assert_eq!(report.failure_category.as_deref(), Some("runtime_error"));
        assert_invariant(&report);
    }

    #[test]
    fn unsupported_actions_never_complete_and_are_explicit() {
        let mut unsupported = 0;
        for kind in ActionKind::ALL {
            if kind.is_implemented() {
                continue;
            }
            unsupported += 1;
            let label = kind_name(&kind);
            let model = sample(vec![action(kind.clone(), json!({}))]);
            let report = run(model);
            assert_ne!(report.status, "completed", "{label} must not complete");
            assert_eq!(report.status, "failed", "{label}");
            assert_eq!(
                report.failure_category.as_deref(),
                Some("unsupported_action"),
                "{label}: {report:?}"
            );
            assert_eq!(report.successful_actions, 0, "{label}");
            assert_eq!(report.actions_executed, 0, "{label}");
            assert_eq!(report.failed_actions, 1, "{label}");
            assert!(report.reason.contains("Unsupported action"), "{report:?}");
            assert!(report.reason.contains(&label), "{report:?}");
            assert_invariant(&report);
        }
        assert_eq!(unsupported, 21);
        assert_eq!(ActionKind::ALL.len(), 43);
        assert_eq!(
            ActionKind::ALL
                .iter()
                .filter(|k| k.is_implemented())
                .count(),
            22
        );
    }

    #[test]
    fn unsupported_action_after_success_does_not_count_it_as_success() {
        let model = sample(vec![
            action(
                ActionKind::Wait,
                json!({"min_seconds": 0.001, "max_seconds": 0.001}),
            ),
            action(
                ActionKind::RepeatN,
                json!({"count": 1, "body": [{"type": "detect_color"}]}),
            ),
        ]);
        let report = run(model);
        assert_eq!(report.status, "failed");
        assert_eq!(
            report.failure_category.as_deref(),
            Some("unsupported_action")
        );
        assert_eq!(report.successful_actions, 1, "only the wait ran");
        assert_eq!(report.actions_executed, 1);
        assert_eq!(
            report.failed_actions, 2,
            "DetectColor and its RepeatN parent failed"
        );
        assert_eq!(report.attempted_actions, 3);
        assert_eq!(report.errors, 2);
        assert_invariant(&report);
    }

    #[test]
    fn disabled_actions_are_skipped_not_executed() {
        let mut disabled = action(ActionKind::RepeatN, json!({"count": 3}));
        disabled.enabled = false;
        let model = sample(vec![
            action(
                ActionKind::Wait,
                json!({"min_seconds": 0.001, "max_seconds": 0.001}),
            ),
            disabled,
        ]);
        let report = run(model);
        assert_eq!(report.status, "completed");
        assert_eq!(report.successful_actions, 1);
        assert_eq!(report.skipped_actions, 1);
        assert_eq!(report.attempted_actions, 1);
        assert_eq!(report.action_receipts.len(), 2);
        assert_eq!(report.action_receipts[1].status, "skipped");
        assert_invariant(&report);
    }

    #[test]
    fn all_disabled_actions_complete_with_skipped_count() {
        let mut first = action(ActionKind::Wait, json!({"min_seconds": 5.0}));
        first.enabled = false;
        let mut second = action(ActionKind::DetectColor, json!({}));
        second.enabled = false;
        let report = run(sample(vec![first, second]));
        assert_eq!(report.status, "completed");
        assert_eq!(report.attempted_actions, 0);
        assert_eq!(report.successful_actions, 0);
        assert_eq!(report.skipped_actions, 2);
        assert_eq!(report.failure_category, None);
        assert_invariant(&report);
    }

    #[test]
    fn empty_workflow_fails_validation_without_executing() {
        let report = run(sample(Vec::new()));
        assert_eq!(report.status, "failed");
        assert_eq!(report.failure_category.as_deref(), Some("validation"));
        assert!(report.reason.contains("at least one action"));
        assert_eq!(report.attempted_actions, 0);
        assert_eq!(report.successful_actions, 0);
        assert_eq!(report.errors, 1);
        assert_invariant(&report);
    }

    #[test]
    fn invalid_configurations_fail_safely_without_panicking() {
        let cases: Vec<(ActionNode, &str)> = vec![
            (
                action(ActionKind::Wait, json!({"min_seconds": "fast"})),
                "min_seconds",
            ),
            (
                action(
                    ActionKind::Wait,
                    json!({"min_seconds": 2.0, "max_seconds": 1.0}),
                ),
                "min_seconds",
            ),
            (action(ActionKind::LogMessage, json!({})), "message"),
            (
                action(ActionKind::SetVariable, json!({"name": "x"})),
                "value",
            ),
            (
                action(
                    ActionKind::SetVariable,
                    json!({"name": "bad name", "value": 1}),
                ),
                "variable name",
            ),
            (
                action(ActionKind::GetVariable, json!({"name": "absent"})),
                "not set",
            ),
            (
                action(
                    ActionKind::CompareVariables,
                    json!({"left": "a", "operator": "??", "right": 1}),
                ),
                "a",
            ),
            (
                action(
                    ActionKind::If,
                    json!({"condition": {"type": "variable_is_true", "variable": "x"}}),
                ),
                "then",
            ),
            (
                action(
                    ActionKind::If,
                    json!({"condition": {"type": "nope"}, "then": []}),
                ),
                "unknown condition",
            ),
            (action(ActionKind::RepeatN, json!({"count": 0})), "count"),
            (
                action(
                    ActionKind::RepeatN,
                    json!({"count": 1, "body": "not-array"}),
                ),
                "body",
            ),
            (
                action(
                    ActionKind::WhileCondition,
                    json!({"condition": {"type": "variable_is_true", "variable": "x"}}),
                ),
                "following action",
            ),
            (action(ActionKind::ExportExecutionReport, json!({})), "path"),
            (
                action(ActionKind::StartTimer, json!({"name": "bad timer"})),
                "timer name",
            ),
            (
                action(ActionKind::StopTimer, json!({"name": "never"})),
                "not running",
            ),
        ];
        for (node, expected) in cases {
            let kind = kind_name(&node.kind);
            let report = run(sample(vec![node]));
            assert_eq!(report.status, "failed", "{kind}: {report:?}");
            assert!(
                matches!(
                    report.failure_category.as_deref(),
                    Some("invalid_configuration") | Some("runtime_error")
                ),
                "{kind}: {report:?}"
            );
            assert!(
                report.reason.contains(expected),
                "{kind}: expected reason to contain '{expected}', got '{}'",
                report.reason
            );
            assert_eq!(report.successful_actions, 0, "{kind}");
            assert_invariant(&report);
        }
    }

    #[test]
    fn failure_skips_remaining_actions_and_keeps_counts_accurate() {
        let model = sample(vec![
            action(
                ActionKind::Wait,
                json!({"min_seconds": 0.001, "max_seconds": 0.001}),
            ),
            action(ActionKind::SetVariable, json!({"name": "x"})),
            action(ActionKind::LogMessage, json!({"message": "never"})),
        ]);
        let report = run(model);
        assert_eq!(report.status, "failed");
        assert_eq!(
            report.failure_category.as_deref(),
            Some("invalid_configuration")
        );
        assert_eq!(report.attempted_actions, 2);
        assert_eq!(report.successful_actions, 1);
        assert_eq!(report.failed_actions, 1);
        assert_eq!(report.skipped_actions, 1);
        assert_eq!(report.cancelled_actions, 0);
        assert_eq!(report.errors, 1);
        assert_eq!(report.action_receipts.len(), 2);
        assert_eq!(report.action_receipts[0].status, "completed");
        assert_eq!(report.action_receipts[1].status, "failed");
        assert_invariant(&report);
    }

    #[test]
    fn repeat_loops_execute_bodies_and_bounds() {
        // RepeatN with body array.
        let body_loop = sample(vec![action(
            ActionKind::RepeatN,
            json!({"count": 3, "body": [{"type": "record_action_result", "result": "step"}]}),
        )]);
        let report = run(body_loop);
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(report.recorded_results.len(), 3);
        assert_eq!(report.attempted_actions, 4, "loop + 3 body actions");
        assert_eq!(report.successful_actions, 4);
        assert_invariant(&report);

        // RepeatN without body repeats the following action.
        let next_loop = sample(vec![
            action(ActionKind::RepeatN, json!({"count": 3})),
            action(ActionKind::RecordActionResult, json!({"result": "next"})),
            action(ActionKind::RecordActionResult, json!({"result": "after"})),
        ]);
        let report = run(next_loop);
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(
            report.recorded_results,
            vec![
                "next".to_string(),
                "next".to_string(),
                "next".to_string(),
                "after".to_string()
            ]
        );
        assert_eq!(report.attempted_actions, 5, "loop + 3 next + after");
        assert_invariant(&report);

        // RepeatUntil runs the body once before checking the condition.
        let until_loop = sample(vec![
            action(
                ActionKind::SetVariable,
                json!({"name": "done", "value": true}),
            ),
            action(
                ActionKind::RepeatUntil,
                json!({
                    "condition": {"type": "variable_is_true", "variable": "done"},
                    "body": [{"type": "record_action_result", "result": "once"}]
                }),
            ),
        ]);
        let report = run(until_loop);
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(report.recorded_results, vec!["once".to_string()]);

        // WhileCondition rechecks the condition after each iteration.
        let while_loop = sample(vec![
            action(
                ActionKind::SetVariable,
                json!({"name": "keep", "value": true}),
            ),
            action(
                ActionKind::WhileCondition,
                json!({
                    "condition": {"type": "variable_is_true", "variable": "keep"},
                    "body": [
                        {"type": "record_action_result", "result": "iter"},
                        {"type": "set_variable", "name": "keep", "value": false}
                    ]
                }),
            ),
        ]);
        let report = run(while_loop);
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(report.recorded_results, vec!["iter".to_string()]);
    }

    #[test]
    fn break_and_continue_control_loop_bodies() {
        let break_model = sample(vec![action(
            ActionKind::RepeatN,
            json!({
                "count": 5,
                "body": [
                    {"type": "record_action_result", "result": "hit"},
                    {"type": "break_loop"},
                    {"type": "record_action_result", "result": "never"}
                ]
            }),
        )]);
        let report = run(break_model);
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(report.recorded_results, vec!["hit".to_string()]);
        assert_eq!(report.successful_actions, 3, "loop + record + break");
        assert_eq!(report.skipped_actions, 1, "action after BreakLoop skipped");
        assert_invariant(&report);

        let continue_model = sample(vec![action(
            ActionKind::RepeatN,
            json!({
                "count": 3,
                "body": [
                    {"type": "record_action_result", "result": "c"},
                    {"type": "continue_loop"},
                    {"type": "record_action_result", "result": "never"}
                ]
            }),
        )]);
        let report = run(continue_model);
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(report.recorded_results.len(), 3);
        assert_eq!(report.skipped_actions, 3, "one skipped per iteration");
        assert_invariant(&report);

        let outside = sample(vec![action(ActionKind::BreakLoop, json!({}))]);
        let report = run(outside);
        assert_eq!(report.status, "failed");
        assert_eq!(
            report.failure_category.as_deref(),
            Some("invalid_configuration")
        );
        assert!(report.reason.contains("outside a loop"));
    }

    #[test]
    fn loop_limits_prevent_unbounded_execution() {
        let infinite_while = sample_with_limits(
            vec![
                action(
                    ActionKind::SetVariable,
                    json!({"name": "keep", "value": true}),
                ),
                action(
                    ActionKind::WhileCondition,
                    json!({"condition": {"type": "variable_is_true", "variable": "keep"}}),
                ),
                action(ActionKind::RecordActionResult, json!({"result": "spin"})),
            ],
            30.0,
            5,
        );
        let report = run(infinite_while);
        assert_eq!(report.status, "failed");
        assert_eq!(
            report.failure_category.as_deref(),
            Some("loop_limit_exceeded")
        );
        assert!(report.reason.contains("max_loop_iterations"));
        assert_eq!(
            report.recorded_results.len(),
            5,
            "exactly the limit iterations ran"
        );
        assert_eq!(report.failed_actions, 1, "the WhileCondition action failed");
        assert_eq!(report.successful_actions, 1 + 5);
        assert_invariant(&report);

        let repeat_over_limit = sample_with_limits(
            vec![action(
                ActionKind::RepeatN,
                json!({"count": 10, "body": [{"type": "record_action_result", "result": "x"}]}),
            )],
            30.0,
            5,
        );
        let report = run(repeat_over_limit);
        assert_eq!(report.status, "failed");
        assert_eq!(
            report.failure_category.as_deref(),
            Some("loop_limit_exceeded")
        );
        assert_eq!(report.successful_actions, 0);
        assert_eq!(report.attempted_actions, 1);
        assert!(report.recorded_results.is_empty());
        assert_invariant(&report);

        let nested_limit = sample_with_limits(
            vec![action(
                ActionKind::RepeatN,
                json!({
                    "count": 2,
                    "body": [{
                        "type": "repeat_n",
                        "count": 2,
                        "body": [{"type": "record_action_result", "result": "n"}]
                    }]
                }),
            )],
            30.0,
            3,
        );
        // Outer loop runs 2 times; inner loop needs 2 iterations per outer run,
        // but the limit of 3 is checked per loop invocation, so inner loops
        // each run 2 iterations (bounded by count) and finish.
        let report = run(nested_limit);
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(report.recorded_results.len(), 4);
    }

    #[test]
    fn detection_condition_fails_as_unsupported_dependency() {
        let model = sample(vec![action(
            ActionKind::If,
            json!({
                "condition": {"type": "detection_is_true"},
                "then": [{"type": "log_message", "message": "detected"}]
            }),
        )]);
        let report = run(model);
        assert_eq!(report.status, "failed");
        assert_eq!(
            report.failure_category.as_deref(),
            Some("unsupported_dependency")
        );
        assert!(report.reason.contains("vision/detection"));
        assert_eq!(report.successful_actions, 0);
        assert_invariant(&report);
    }

    #[test]
    fn timeout_bounds_execution_and_stops_waits() {
        let model = sample_with_limits(
            vec![
                action(
                    ActionKind::Wait,
                    json!({"min_seconds": 5.0, "max_seconds": 5.0}),
                ),
                action(ActionKind::LogMessage, json!({"message": "never"})),
            ],
            0.05,
            10_000,
        );
        let started = Instant::now();
        let report = run(model);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "runner must stop near the timeout"
        );
        assert_eq!(report.status, "failed");
        assert_eq!(report.failure_category.as_deref(), Some("timeout"));
        assert!(report.reason.contains("timed out"));
        assert_eq!(report.attempted_actions, 1);
        assert_eq!(report.failed_actions, 1);
        assert_eq!(report.skipped_actions, 1);
        assert_eq!(report.successful_actions, 0);
        assert_invariant(&report);

        let override_model = sample_with_limits(
            vec![action(
                ActionKind::Wait,
                json!({"min_seconds": 2.0, "max_seconds": 2.0}),
            )],
            30.0,
            10_000,
        );
        let started = Instant::now();
        let report = run_with_options(
            override_model,
            ExecutionOptions {
                timeout_override_seconds: Some(0.03),
                control: None,
            },
        );
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(report.failure_category.as_deref(), Some("timeout"));
        assert_invariant(&report);

        let bad_override = run_with_options(
            sample(vec![action(
                ActionKind::LogMessage,
                json!({"message": "x"}),
            )]),
            ExecutionOptions {
                timeout_override_seconds: Some(0.0),
                control: None,
            },
        );
        assert_eq!(bad_override.status, "failed");
        assert_eq!(
            bad_override.failure_category.as_deref(),
            Some("invalid_configuration")
        );
        assert_eq!(bad_override.attempted_actions, 0);
    }

    #[test]
    fn cancellation_stops_worker_without_leaks() {
        let history = Arc::new(ExecutionHistory::open(
            std::env::temp_dir().join(format!("villadion-cancel-{}.json", new_action_id())),
        ));
        let (tx, rx) = std::sync::mpsc::channel();
        let model = sample(vec![
            action(
                ActionKind::Wait,
                json!({"min_seconds": 5.0, "max_seconds": 5.0}),
            ),
            action(ActionKind::LogMessage, json!({"message": "never"})),
        ]);
        let started = Instant::now();
        let (handle, join) = spawn_run_with_options(
            model,
            history.clone(),
            ExecutionOptions::default(),
            move |report| {
                let _ = tx.send(report);
            },
        );
        thread::sleep(Duration::from_millis(30));
        handle.cancel();
        join.join().expect("worker thread exits");
        assert!(started.elapsed() < Duration::from_secs(2));
        let report = rx.recv().expect("report callback");
        assert_eq!(report.status, "cancelled");
        assert_eq!(report.failure_category.as_deref(), Some("cancelled"));
        assert_eq!(report.attempted_actions, 1);
        assert_eq!(report.cancelled_actions, 1);
        assert_eq!(report.failed_actions, 0);
        assert_eq!(report.successful_actions, 0);
        assert_eq!(report.skipped_actions, 1);
        assert_eq!(report.errors, 0);
        assert_invariant(&report);

        let records = history.records();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].status, "cancelled");
        assert_eq!(records[0].failure_category.as_deref(), Some("cancelled"));
        assert_eq!(records[0].cancelled_actions, 1);
        assert!(!records[0].is_success());

        // A handle cancelled before the start cancels immediately.
        let pre_cancelled = ExecutionHandle::new();
        pre_cancelled.cancel();
        let report = run_with_options(
            sample(vec![
                action(ActionKind::LogMessage, json!({"message": "x"})),
                action(ActionKind::Wait, json!({"min_seconds": 1.0})),
            ]),
            ExecutionOptions {
                timeout_override_seconds: None,
                control: Some(pre_cancelled),
            },
        );
        assert_eq!(report.status, "cancelled");
        assert_eq!(report.attempted_actions, 0);
        assert_eq!(report.skipped_actions, 2);
        assert_invariant(&report);
        let _ = std::fs::remove_file(history.path());
    }

    #[test]
    fn repeated_sessions_keep_independent_reports_and_history() {
        let path = std::env::temp_dir().join(format!("villadion-repeat-{}.json", new_action_id()));
        let history = ExecutionHistory::open(&path);
        let make_model = || {
            sample(vec![
                action(
                    ActionKind::Wait,
                    json!({"min_seconds": 0.001, "max_seconds": 0.001}),
                ),
                action(ActionKind::LogMessage, json!({"message": "run"})),
            ])
        };
        for _ in 0..3 {
            let report = run(make_model());
            assert_eq!(report.status, "completed");
            assert_eq!(report.successful_actions, 2);
            assert_eq!(report.failure_category, None);
            history.record(&report);
        }
        let failing = run(sample(vec![action(ActionKind::DetectColor, json!({}))]));
        assert_eq!(failing.status, "failed");
        history.record(&failing);

        let records = history.records();
        assert_eq!(records.len(), 4);
        assert_eq!(records[0].id, 1);
        assert_eq!(records[3].id, 4);
        assert!(records[0].is_success());
        assert!(records[2].is_success());
        assert!(!records[3].is_success());
        assert_eq!(
            records[3].failure_category.as_deref(),
            Some("unsupported_action")
        );
        assert_eq!(records[3].failed_actions, 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn all_templates_validate_without_critical_errors() {
        let templates = [
            crate::templates::template_basic(),
            crate::templates::template_statistics_collection(),
            crate::templates::template_vision_monitoring(),
            crate::templates::template_color_detection_workflow(),
            crate::templates::template_execution_reliability_test(),
            crate::templates::template_performance_benchmark(),
            crate::templates::template_conditional_workflow(),
            crate::templates::template_custom_loop_workflow(),
        ];
        for template in templates {
            let issues = crate::validation::validate(&template);
            assert!(
                !issues
                    .iter()
                    .any(|issue| matches!(issue, crate::validation::ValidationError::Critical(_))),
                "template {} has critical validation errors: {issues:?}",
                template.metadata.name
            );
        }
    }

    #[test]
    fn conditional_template_runs_without_sleeping() {
        let report = run(crate::templates::template_conditional_workflow());
        assert_eq!(report.status, "completed", "{report:?}");
        assert_eq!(report.recorded_results.len(), 0);
        assert_eq!(
            report.successful_actions, 3,
            "SetVariable, If, nested LogMessage"
        );
        assert_invariant(&report);
    }
}
