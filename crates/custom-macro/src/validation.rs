//! Macro validation.

use crate::definition::CustomMacro;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    Critical(String),
    Warning(String),
}

pub fn validate(macro_model: &CustomMacro) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    if macro_model.metadata.name.trim().is_empty() {
        errors.push(ValidationError::Critical("Macro name is required".into()));
    }
    if macro_model.actions.is_empty() {
        errors.push(ValidationError::Critical(
            "Macro needs at least one action".into(),
        ));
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
    }
    errors
}
