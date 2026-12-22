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

impl ActionKind {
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
