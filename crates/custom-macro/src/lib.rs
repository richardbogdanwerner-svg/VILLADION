//! Custom Macro Studio: macro definitions, visual editor data model,
//! validation, statistics hooks and execution integration for VILLADION.

pub mod action;
pub mod conditions;
pub mod definition;
pub mod execution;
pub mod history;
pub mod loops;
pub mod stats;
pub mod templates;
pub mod validation;
pub mod variables;

pub use action::ActionKind;
pub use definition::CustomMacro;
pub use execution::{run as run_custom_macro, spawn_run};
pub use history::{ExecutionHistory, ExecutionRecord, ExecutionReport};
pub use validation::ValidationError;
