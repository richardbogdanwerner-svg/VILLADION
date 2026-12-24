//! Custom action kinds for the visual macro editor.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    // Basic
    Wait,
    SetVariable,
    GetVariable,
    ResetVariable,
    LogMessage,
    StartTimer,
    StopTimer,
    CreateCheckpoint,

    // Vision
    DetectColor,
    WaitForColor,
    WaitForColorDisappears,
    CheckDetectionStatus,
    GetDetectionCoordinates,
    GetTrackingId,
    ResetTrackingState,

    // Conditional
    If,
    Else,
    ElseIf,
    CompareVariables,
    CompareStatistics,
    CheckDetectionResult,
    CheckExecutionStatus,

    // Loops
    RepeatN,
    RepeatUntil,
    WhileCondition,
    BreakLoop,
    ContinueLoop,

    // Statistics
    RecordStatistic,
    InsertStatisticsSnapshot,
    CalculateAverage,
    CalculateMinimum,
    CalculateMaximum,
    CalculateTotal,
    CalculateSuccessRate,
    CalculateExecutionDuration,
    CalculateTimingDeviation,
    ResetStatisticsCounter,

    // Execution
    StartSession,
    EndSession,
    CreateExecutionCheckpoint,
    RecordActionResult,
    RecordError,
    ExportExecutionReport,
}

/// Support state of an action kind in the native custom-macro runner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionSupport {
    /// The action has a real native implementation and executes.
    Implemented,
    /// The action fails explicitly with this reason. No fake success is produced.
    Unsupported(&'static str),
}

impl ActionKind {
    /// Every action kind, used by tests to check the support matrix.
    pub const ALL: [ActionKind; 43] = [
        // Basic
        ActionKind::Wait,
        ActionKind::SetVariable,
        ActionKind::GetVariable,
        ActionKind::ResetVariable,
        ActionKind::LogMessage,
        ActionKind::StartTimer,
        ActionKind::StopTimer,
        ActionKind::CreateCheckpoint,
        // Vision
        ActionKind::DetectColor,
        ActionKind::WaitForColor,
        ActionKind::WaitForColorDisappears,
        ActionKind::CheckDetectionStatus,
        ActionKind::GetDetectionCoordinates,
        ActionKind::GetTrackingId,
        ActionKind::ResetTrackingState,
        // Conditional
        ActionKind::If,
        ActionKind::Else,
        ActionKind::ElseIf,
        ActionKind::CompareVariables,
        ActionKind::CompareStatistics,
        ActionKind::CheckDetectionResult,
        ActionKind::CheckExecutionStatus,
        // Loops
        ActionKind::RepeatN,
        ActionKind::RepeatUntil,
        ActionKind::WhileCondition,
        ActionKind::BreakLoop,
        ActionKind::ContinueLoop,
        // Statistics
        ActionKind::RecordStatistic,
        ActionKind::InsertStatisticsSnapshot,
        ActionKind::CalculateAverage,
        ActionKind::CalculateMinimum,
        ActionKind::CalculateMaximum,
        ActionKind::CalculateTotal,
        ActionKind::CalculateSuccessRate,
        ActionKind::CalculateExecutionDuration,
        ActionKind::CalculateTimingDeviation,
        ActionKind::ResetStatisticsCounter,
        // Execution
        ActionKind::StartSession,
        ActionKind::EndSession,
        ActionKind::CreateExecutionCheckpoint,
        ActionKind::RecordActionResult,
        ActionKind::RecordError,
        ActionKind::ExportExecutionReport,
    ];

    /// True when the native runner implements this action kind.
    pub fn is_implemented(&self) -> bool {
        self.support() == ActionSupport::Implemented
    }

    /// Support state and, for unsupported kinds, the explicit dependency reason.
    pub fn support(&self) -> ActionSupport {
        match self {
            ActionKind::Wait
            | ActionKind::SetVariable
            | ActionKind::GetVariable
            | ActionKind::ResetVariable
            | ActionKind::LogMessage
            | ActionKind::StartTimer
            | ActionKind::StopTimer
            | ActionKind::CreateCheckpoint
            | ActionKind::If
            | ActionKind::CompareVariables
            | ActionKind::CheckExecutionStatus
            | ActionKind::RepeatN
            | ActionKind::RepeatUntil
            | ActionKind::WhileCondition
            | ActionKind::BreakLoop
            | ActionKind::ContinueLoop
            | ActionKind::StartSession
            | ActionKind::EndSession
            | ActionKind::CreateExecutionCheckpoint
            | ActionKind::RecordActionResult
            | ActionKind::RecordError
            | ActionKind::ExportExecutionReport => ActionSupport::Implemented,

            ActionKind::DetectColor
            | ActionKind::WaitForColor
            | ActionKind::WaitForColorDisappears
            | ActionKind::CheckDetectionStatus
            | ActionKind::GetDetectionCoordinates
            | ActionKind::GetTrackingId
            | ActionKind::ResetTrackingState
            | ActionKind::CheckDetectionResult => ActionSupport::Unsupported(
                "vision/detection subsystem is not connected to this legacy runner",
            ),

            ActionKind::Else | ActionKind::ElseIf => ActionSupport::Unsupported(
                "the legacy action list has no block delimiters; use an If action with 'then' and 'else' arrays",
            ),

            ActionKind::CompareStatistics
            | ActionKind::RecordStatistic
            | ActionKind::InsertStatisticsSnapshot
            | ActionKind::CalculateAverage
            | ActionKind::CalculateMinimum
            | ActionKind::CalculateMaximum
            | ActionKind::CalculateTotal
            | ActionKind::CalculateSuccessRate
            | ActionKind::CalculateExecutionDuration
            | ActionKind::CalculateTimingDeviation
            | ActionKind::ResetStatisticsCounter => ActionSupport::Unsupported(
                "statistics/metrics store subsystem is not connected to this legacy runner",
            ),
        }
    }

    pub fn group(&self) -> ActionGroup {
        match self {
            ActionKind::Wait
            | ActionKind::SetVariable
            | ActionKind::GetVariable
            | ActionKind::ResetVariable
            | ActionKind::LogMessage
            | ActionKind::StartTimer
            | ActionKind::StopTimer
            | ActionKind::CreateCheckpoint => ActionGroup::Basic,

            ActionKind::DetectColor
            | ActionKind::WaitForColor
            | ActionKind::WaitForColorDisappears
            | ActionKind::CheckDetectionStatus
            | ActionKind::GetDetectionCoordinates
            | ActionKind::GetTrackingId
            | ActionKind::ResetTrackingState => ActionGroup::Vision,

            ActionKind::If
            | ActionKind::Else
            | ActionKind::ElseIf
            | ActionKind::CompareVariables
            | ActionKind::CompareStatistics
            | ActionKind::CheckDetectionResult
            | ActionKind::CheckExecutionStatus => ActionGroup::Conditional,

            ActionKind::RepeatN
            | ActionKind::RepeatUntil
            | ActionKind::WhileCondition
            | ActionKind::BreakLoop
            | ActionKind::ContinueLoop => ActionGroup::Loop,

            ActionKind::RecordStatistic
            | ActionKind::InsertStatisticsSnapshot
            | ActionKind::CalculateAverage
            | ActionKind::CalculateMinimum
            | ActionKind::CalculateMaximum
            | ActionKind::CalculateTotal
            | ActionKind::CalculateSuccessRate
            | ActionKind::CalculateExecutionDuration
            | ActionKind::CalculateTimingDeviation
            | ActionKind::ResetStatisticsCounter => ActionGroup::Statistics,

            ActionKind::StartSession
            | ActionKind::EndSession
            | ActionKind::CreateExecutionCheckpoint
            | ActionKind::RecordActionResult
            | ActionKind::RecordError
            | ActionKind::ExportExecutionReport => ActionGroup::Execution,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionGroup {
    Basic,
    Vision,
    Conditional,
    Loop,
    Statistics,
    Execution,
}

impl std::fmt::Display for ActionGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ActionGroup::Basic => write!(f, "Basic"),
            ActionGroup::Vision => write!(f, "Vision"),
            ActionGroup::Conditional => write!(f, "Conditional"),
            ActionGroup::Loop => write!(f, "Loop"),
            ActionGroup::Statistics => write!(f, "Statistics"),
            ActionGroup::Execution => write!(f, "Execution"),
        }
    }
}
