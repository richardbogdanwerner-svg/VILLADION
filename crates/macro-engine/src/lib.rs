//! Macro Engine: validated macro model, file repository, state machine and
//! the multi-threaded execution worker.

pub mod engine;
pub mod errors;
pub mod model;
pub mod plan;
pub mod repository;
pub mod state;

pub use engine::{
    ActionTiming, EngineEvent, EngineSnapshot, ExecutionOptions, MacroEngine, RecoveryEvent,
    RunResult, RunStatus, RuntimeConfig,
};
pub use errors::{MacroError, MacroResult};
pub use model::{
    action_label, default_macros, fishing_macro, format_action_line, new_macro_id, Action, Branch,
    FishingRecipe, KeyMode, Macro, OnFound, OnNotFound, OnTimeout, ACTION_TYPES, MOUSE_BUTTONS,
    SCHEMA,
};
pub use plan::{
    compile_macro, BranchCase, CompiledPlan, ConditionSpec, DetectionTarget, Instruction, MouseAim,
    Op, SourceRef, TerminalStatus, PLAN_SCHEMA,
};
pub use repository::MacroRepository;
pub use state::MacroState;
