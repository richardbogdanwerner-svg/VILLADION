//! Macro Studio 2.0 workflow model, validation, editor state and project store.
//!
//! The crate is UI-independent and has no dependency on the execution engine.
//! `villadion-macro-compiler` turns a validated [`model::Workflow`] into a
//! `villadion_macro_engine::plan::CompiledPlan`.

pub mod editor;
pub mod model;
pub mod store;
pub mod validation;

pub use editor::{Clipboard, EditorState, MAX_UNDO, MAX_ZOOM, MIN_ZOOM};
pub use model::{
    new_id, Aim, BranchCase, ConditionSpec, Connection, DetectionTarget, Group, KeyMode, Node,
    NodeKind, NodeType, Port, Position, Workflow, WORKFLOW_SCHEMA,
};
pub use store::WorkflowStore;
pub use validation::{is_valid, validate, Severity, ValidationIssue};
