//! Custom macro validation.
//!
//! Validation checks the schema, metadata, action ids/config objects and the
//! execution limits. Unsupported actions are reported as warnings here; the
//! runner fails on them explicitly when execution reaches them.

use crate::action::{ActionKind, ActionSupport};
use crate::definition::{CustomMacro, CUSTOM_MACRO_SCHEMA};

pub const MAX_LOOP_ITERATIONS_LIMIT: u64 = 1_000_000;
pub const MIN_TIMEOUT_SECONDS: f64 = 0.001;
pub const MAX_TIMEOUT_SECONDS: f64 = 3600.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    Critical(String),
    Warning(String),
}

pub fn validate(macro_model: &CustomMacro) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    if macro_model.schema != CUSTOM_MACRO_SCHEMA {
        errors.push(ValidationError::Critical(format!(
            "Unsupported custom macro schema '{}'; expected {CUSTOM_MACRO_SCHEMA}",
            macro_model.schema
        )));
    }
    if macro_model.metadata.name.trim().is_empty() {
        errors.push(ValidationError::Critical("Macro name is required".into()));
    }
    if macro_model.actions.is_empty() {
        errors.push(ValidationError::Critical(
            "Macro needs at least one action".into(),
        ));
    }
    if !(1..=MAX_LOOP_ITERATIONS_LIMIT).contains(&macro_model.execution_config.max_loop_iterations)
    {
        errors.push(ValidationError::Critical(format!(
            "Execution config max_loop_iterations must be between 1 and {MAX_LOOP_ITERATIONS_LIMIT}"
        )));
    }
    let timeout = macro_model.execution_config.default_timeout_seconds;
    if !timeout.is_finite() || !(MIN_TIMEOUT_SECONDS..=MAX_TIMEOUT_SECONDS).contains(&timeout) {
        errors.push(ValidationError::Critical(format!(
            "Execution config default_timeout_seconds must be between {MIN_TIMEOUT_SECONDS} and {MAX_TIMEOUT_SECONDS}"
        )));
    }

    let mut seen = std::collections::BTreeSet::new();
    for (index, node) in macro_model.actions.iter().enumerate() {
        if node.id.trim().is_empty() {
            errors.push(ValidationError::Critical(format!(
                "Action {} has no id",
                index + 1
            )));
        } else if !seen.insert(node.id.clone()) {
            errors.push(ValidationError::Critical(format!(
                "Action {} reuses id '{}'",
                index + 1,
                node.id
            )));
        }
        if !node.config.is_object() {
            errors.push(ValidationError::Critical(format!(
                "Action {} parameters must be a JSON object",
                index + 1
            )));
        }
        if node.enabled {
            if let ActionSupport::Unsupported(reason) = node.kind.support() {
                errors.push(ValidationError::Warning(format!(
                    "Action {} ({}) is not implemented: {reason}",
                    index + 1,
                    kind_label(&node.kind)
                )));
            }
        }
    }
    errors
}

fn kind_label(kind: &ActionKind) -> String {
    format!("{kind:?}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::{
        ActionNode, ErrorConfig, ExecutionConfig, MacroMetadata, StatisticsConfig,
    };
    use serde_json::json;

    fn sample(actions: Vec<ActionNode>) -> CustomMacro {
        CustomMacro {
            schema: CUSTOM_MACRO_SCHEMA.into(),
            metadata: MacroMetadata::new("v".into(), "Test".into(), String::new(), "1".into()),
            execution_config: ExecutionConfig::default(),
            statistics_config: StatisticsConfig::default(),
            error_config: ErrorConfig::default(),
            category: None,
            actions,
        }
    }

    #[test]
    fn validation_rejects_empty_macro_and_bad_limits() {
        let empty = sample(Vec::new());
        assert!(validate(&empty).iter().any(
            |e| matches!(e, ValidationError::Critical(m) if m.contains("at least one action"))
        ));

        let mut bad_limits = sample(vec![ActionNode::new(
            ActionKind::LogMessage,
            json!({"message": "x"}),
        )]);
        bad_limits.execution_config.max_loop_iterations = 0;
        bad_limits.execution_config.default_timeout_seconds = f64::NAN;
        let messages: Vec<String> = validate(&bad_limits)
            .into_iter()
            .filter_map(|e| match e {
                ValidationError::Critical(m) => Some(m),
                ValidationError::Warning(_) => None,
            })
            .collect();
        assert!(messages.iter().any(|m| m.contains("max_loop_iterations")));
        assert!(messages
            .iter()
            .any(|m| m.contains("default_timeout_seconds")));
    }

    #[test]
    fn validation_warns_about_unsupported_actions() {
        let model = sample(vec![ActionNode::new(ActionKind::DetectColor, json!({}))]);
        let issues = validate(&model);
        assert!(issues
            .iter()
            .all(|e| matches!(e, ValidationError::Warning(_))));
        assert!(issues
            .iter()
            .any(|e| matches!(e, ValidationError::Warning(m) if m.contains("vision"))));
    }
}
