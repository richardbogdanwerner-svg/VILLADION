//! Loop model for custom macro workflows.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Loop {
    RepeatN {
        count: u64,
    },
    RepeatUntil {
        condition: crate::conditions::Condition,
    },
    WhileCondition {
        condition: crate::conditions::Condition,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LoopConfig {
    pub max_iterations: u64,
    pub cancellation_allowed: bool,
}

impl Default for LoopConfig {
    fn default() -> Self {
        Self {
            max_iterations: 10_000,
            cancellation_allowed: true,
        }
    }
}
