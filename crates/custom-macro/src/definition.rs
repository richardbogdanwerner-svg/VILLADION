//! Custom macro definition model.

use serde::{Deserialize, Serialize};

pub use crate::action::ActionKind;

/// Versioned schema identifier for custom macros.
pub const CUSTOM_MACRO_SCHEMA: &str = "villadion-custom-macro/v1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MacroMetadata {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub created_at: String,
    pub updated_at: String,
}

impl MacroMetadata {
    pub fn now_iso() -> String {
        villadion_core::utc_now_iso()
    }

    pub fn new(id: String, name: String, description: String, version: String) -> Self {
        let now = Self::now_iso();
        Self {
            id,
            name,
            description,
            version,
            created_at: now.clone(),
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CustomMacro {
    pub schema: String,
    pub metadata: MacroMetadata,
    pub execution_config: ExecutionConfig,
    pub statistics_config: StatisticsConfig,
    pub error_config: ErrorConfig,
    pub category: Option<String>,
    pub actions: Vec<ActionNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecutionConfig {
    pub max_loop_iterations: u64,
    pub default_timeout_seconds: f64,
    pub pause_on_error: bool,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            max_loop_iterations: 10_000,
            default_timeout_seconds: 30.0,
            pause_on_error: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StatisticsConfig {
    pub collect_snapshots: bool,
    pub snapshot_interval_seconds: f64,
}

impl Default for StatisticsConfig {
    fn default() -> Self {
        Self {
            collect_snapshots: true,
            snapshot_interval_seconds: 5.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ErrorConfig {
    pub on_error: ErrorBehavior,
    pub max_consecutive_errors: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ErrorBehavior {
    Continue,
    Pause,
    Stop,
}

impl Default for ErrorConfig {
    fn default() -> Self {
        Self {
            on_error: ErrorBehavior::Pause,
            max_consecutive_errors: 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActionNode {
    pub id: String,
    pub kind: ActionKind,
    pub enabled: bool,
    pub config: serde_json::Value,
}

impl ActionNode {
    pub fn new(kind: ActionKind, config: serde_json::Value) -> Self {
        Self {
            id: new_action_id(),
            kind,
            enabled: true,
            config,
        }
    }
}

pub fn new_action_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(
        "{:016x}{:016x}",
        nanos ^ (seq << 17),
        nanos.rotate_left(23) ^ seq
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub description: String,
}

impl Category {
    pub fn new(name: &str, description: &str) -> Self {
        Self {
            id: new_action_id(),
            name: name.to_string(),
            description: description.to_string(),
        }
    }
}
