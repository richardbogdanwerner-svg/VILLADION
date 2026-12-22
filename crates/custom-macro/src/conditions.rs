//! Condition model for custom macro workflows.

use serde::{Deserialize, Serialize};

use super::variables::{Variable, VariableValue};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Condition {
    VariableEquals {
        variable: String,
        value: VariableValue,
    },
    VariableGreaterThan {
        variable: String,
        value: VariableValue,
    },
    VariableLessThan {
        variable: String,
        value: VariableValue,
    },
    VariableIsTrue {
        variable: String,
    },
    DetectionIsTrue,
    DetectionIdAvailable {
        tracking_id: u64,
    },
    TimingDeviationExceeds {
        limit_ms: f64,
    },
    FailedActionsExceeds {
        limit: u64,
    },
    ExecutionStatusIs {
        status: ExecutionStatus,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ExecutionStatus {
    Running,
    Paused,
    Completed,
    Stopped,
    EmergencyStopped,
    Failed,
}

impl Condition {
    pub fn evaluate_placeholder(&self, variables: &[Variable]) -> bool {
        // This is a placeholder evaluation contract. Production condition
        // evaluation uses real execution data and is implemented separately.
        match self {
            Condition::VariableEquals { variable, value } => variables
                .iter()
                .any(|v| v.name == *variable && v.value == *value),
            Condition::VariableIsTrue { variable } => variables
                .iter()
                .any(|v| v.name == *variable && matches!(v.value, VariableValue::Boolean(true))),
            _ => false,
        }
    }
}
