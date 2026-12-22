//! Custom Macro Studio: macro definitions, visual editor data model,
//! validation, statistics hooks and execution integration for VILLADION.

pub mod action;
pub mod conditions;
pub mod definition;
pub mod loops;
pub mod stats;
pub mod templates;
pub mod validation;
pub mod variables;

pub use action::ActionKind;
pub use definition::CustomMacro;
