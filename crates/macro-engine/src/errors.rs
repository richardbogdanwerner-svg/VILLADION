//! Typed errors of the macro engine.

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MacroError {
    #[error("macro validation failed: {0}")]
    Validation(String),
    #[error("macro '{0}' was not found")]
    NotFound(String),
    #[error("invalid state transition: {from:?} -> {to:?}")]
    InvalidTransition {
        from: crate::state::MacroState,
        to: crate::state::MacroState,
    },
    #[error("macro cannot start in state {0:?}")]
    CannotStart(crate::state::MacroState),
    #[error("macro I/O error: {0}")]
    Io(String),
    #[error("macro JSON error: {0}")]
    Json(String),
    #[error("invalid compiled plan: {0}")]
    Plan(String),
}

pub type MacroResult<T> = std::result::Result<T, MacroError>;

/// Validation helper to keep the error construction short.
pub fn invalid(message: impl Into<String>) -> MacroError {
    MacroError::Validation(message.into())
}
