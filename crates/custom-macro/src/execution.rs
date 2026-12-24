//! Honest execution runner for the legacy custom-macro prototype.
//!
//! Only actions with a real native implementation run here (`Wait` and
//! `LogMessage`). Any other action kind returns an explicit
//! "unsupported action" failure. The runner never counts unsupported or
//! disabled actions as executed. New workflows use the Macro Studio 2.0 graph
//! and compiler instead of this crate.

use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::Rng;

use crate::action::ActionKind;
use crate::definition::CustomMacro;
use crate::history::{ExecutionHistory, ExecutionReport};
use crate::validation::ValidationError;

/// Run a custom macro on a background thread and record the result.
pub fn spawn_run(
    macro_model: CustomMacro,
    history: std::sync::Arc<ExecutionHistory>,
    on_finish: impl FnOnce(ExecutionReport) + Send + 'static,
) {
    thread::spawn(move || {
        let report = run(macro_model);
        history.record(&report);
        on_finish(report);
    });
}

fn report(
    macro_model: &CustomMacro,
    status: &str,
    reason: &str,
    actions_executed: u64,
    errors: u64,
    started: Instant,
) -> ExecutionReport {
    let finished_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ExecutionReport {
        macro_id: macro_model.metadata.id.clone(),
        macro_name: macro_model.metadata.name.clone(),
        status: status.into(),
        reason: reason.into(),
        cycles: 1,
        actions_executed,
        errors,
        duration_seconds: started.elapsed().as_secs_f64(),
        finished_at_unix,
    }
}

/// Run a custom macro synchronously and return its report.
///
/// The report is `completed` only when every enabled action ran. Unsupported
/// actions produce a `failed` report with an explicit reason.
pub fn run(macro_model: CustomMacro) -> ExecutionReport {
    let started = Instant::now();
    let mut actions_executed: u64 = 0;

    for issue in crate::validation::validate(&macro_model) {
        if let ValidationError::Critical(message) = issue {
            return report(&macro_model, "failed", &message, 0, 1, started);
        }
    }

    for (index, node) in macro_model.actions.iter().enumerate() {
        if !node.enabled {
            // A disabled action is skipped, never counted as executed.
            continue;
        }
        match &node.kind {
            ActionKind::Wait => {
                let Some(min) = node.config.get("min_seconds").and_then(|v| v.as_f64()) else {
                    return report(
                        &macro_model,
                        "failed",
                        &format!("Action {}: Wait needs a numeric 'min_seconds'", index + 1),
                        actions_executed,
                        1,
                        started,
                    );
                };
                let max = match node.config.get("max_seconds") {
                    Some(value) => match value.as_f64() {
                        Some(number) => number,
                        None => {
                            return report(
                                &macro_model,
                                "failed",
                                &format!(
                                    "Action {}: Wait 'max_seconds' must be a number",
                                    index + 1
                                ),
                                actions_executed,
                                1,
                                started,
                            )
                        }
                    },
                    None => min,
                };
                if !min.is_finite() || !max.is_finite() || min < 0.0 || max < min || max > 3600.0 {
                    return report(
                        &macro_model,
                        "failed",
                        &format!(
                            "Action {}: Wait needs 0 <= min_seconds <= max_seconds <= 3600",
                            index + 1
                        ),
                        actions_executed,
                        1,
                        started,
                    );
                }
                let seconds = if (max - min).abs() < f64::EPSILON {
                    min
                } else {
                    rand::thread_rng().gen_range(min..=max)
                };
                thread::sleep(Duration::from_secs_f64(seconds));
                actions_executed += 1;
            }
            ActionKind::LogMessage => {
                let message = node
                    .config
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                tracing::info!(action_index = index, message, "custom macro message");
                actions_executed += 1;
            }
            other => {
                let message = format!(
                    "Unsupported action '{}' at position {}: this legacy action has no native implementation",
                    kind_name(other),
                    index + 1
                );
                return report(
                    &macro_model,
                    "failed",
                    &message,
                    actions_executed,
                    1,
                    started,
                );
            }
        }
    }

    report(
        &macro_model,
        "completed",
        "Completed",
        actions_executed,
        0,
        started,
    )
}

fn kind_name(kind: &ActionKind) -> String {
    format!("{kind:?}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::{
        ActionNode, CustomMacro, ErrorConfig, ExecutionConfig, MacroMetadata, StatisticsConfig,
    };
    use serde_json::json;

    fn sample(actions: Vec<ActionNode>) -> CustomMacro {
        CustomMacro {
            schema: crate::definition::CUSTOM_MACRO_SCHEMA.into(),
            metadata: MacroMetadata::new("test".into(), "Test".into(), String::new(), "1".into()),
            execution_config: ExecutionConfig::default(),
            statistics_config: StatisticsConfig::default(),
            error_config: ErrorConfig::default(),
            category: None,
            actions,
        }
    }

    #[test]
    fn wait_and_log_actions_run() {
        let model = sample(vec![
            ActionNode::new(
                ActionKind::Wait,
                json!({"min_seconds": 0.001, "max_seconds": 0.001}),
            ),
            ActionNode::new(ActionKind::LogMessage, json!({"message": "hello"})),
        ]);
        let report = run(model);
        assert_eq!(report.status, "completed");
        assert_eq!(report.actions_executed, 2);
        assert_eq!(report.errors, 0);
    }

    #[test]
    fn unsupported_action_fails_explicitly_and_is_not_counted() {
        let model = sample(vec![
            ActionNode::new(
                ActionKind::Wait,
                json!({"min_seconds": 0.001, "max_seconds": 0.001}),
            ),
            ActionNode::new(ActionKind::RepeatN, json!({"count": 3})),
        ]);
        let report = run(model);
        assert_eq!(report.status, "failed");
        assert_eq!(report.actions_executed, 1, "only the wait ran");
        assert_eq!(report.errors, 1);
        assert!(report.reason.contains("Unsupported action 'RepeatN'"));
        assert!(report.reason.contains("position 2"));
    }

    #[test]
    fn disabled_unsupported_action_is_skipped_not_executed() {
        let mut disabled = ActionNode::new(ActionKind::RepeatN, json!({"count": 3}));
        disabled.enabled = false;
        let model = sample(vec![
            ActionNode::new(
                ActionKind::Wait,
                json!({"min_seconds": 0.001, "max_seconds": 0.001}),
            ),
            disabled,
        ]);
        let report = run(model);
        assert_eq!(report.status, "completed");
        assert_eq!(report.actions_executed, 1);
    }

    #[test]
    fn invalid_wait_configuration_fails() {
        let model = sample(vec![ActionNode::new(
            ActionKind::Wait,
            json!({"min_seconds": 2.0, "max_seconds": 1.0}),
        )]);
        let report = run(model);
        assert_eq!(report.status, "failed");
        assert!(report.reason.contains("min_seconds"));
        assert_eq!(report.actions_executed, 0);
    }
}
