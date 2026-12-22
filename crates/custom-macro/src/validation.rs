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
    errors
}
