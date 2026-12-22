//! Typed variable system for custom macros.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VariableValue {
    Boolean(bool),
    Integer(i64),
    Float(f64),
    String(String),
    Duration(DurationValue),
    DetectionResult(DetectionResultValue),
    StatisticsSnapshot(Box<StatisticsSnapshotValue>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DurationValue {
    pub seconds: f64,
}

impl From<bool> for VariableValue {
    fn from(value: bool) -> Self {
        VariableValue::Boolean(value)
    }
}

impl From<i64> for VariableValue {
    fn from(value: i64) -> Self {
        VariableValue::Integer(value)
    }
}

impl From<f64> for VariableValue {
    fn from(value: f64) -> Self {
        VariableValue::Float(value)
    }
}

impl From<String> for VariableValue {
    fn from(value: String) -> Self {
        VariableValue::String(value)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DetectionResultValue {
    pub detected: bool,
    pub confidence: Option<f64>,
    pub tracking_id: Option<u64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StatisticsSnapshotValue {
    pub macro_cycles: u64,
    pub completed_actions: u64,
    pub failed_actions: u64,
    pub current_action: Option<String>,
    pub avg_action_duration_ms: f64,
    pub max_action_duration_ms: f64,
    pub min_action_duration_ms: f64,
    pub requested_delay_ms: Option<f64>,
    pub actual_delay_ms: Option<f64>,
    pub timing_deviation_ms: Option<f64>,
    pub missed_deadlines: u64,
    pub session_duration_seconds: f64,
    pub detection_fps: f64,
    pub processing_latency_ms: f64,
    pub detection_count: u64,
    pub detection_success_rate: f64,
    pub tracking_id: Option<u64>,
    pub lost_target_events: u64,
    pub reacquisition_events: u64,
    pub frame_processing_duration_ms: f64,
    pub stale_frame_count: u64,
    pub memory_usage_bytes: Option<u64>,
    pub cpu_usage_percent: Option<f64>,
    pub worker_status: String,
    pub queue_utilization: Option<f64>,
    pub frame_queue_drops: u64,
}

impl From<StatisticsSnapshotValue> for VariableValue {
    fn from(value: StatisticsSnapshotValue) -> Self {
        VariableValue::StatisticsSnapshot(Box::new(value))
    }
}

impl From<&MetricsView> for StatisticsSnapshotValue {
    fn from(metrics: &MetricsView) -> Self {
        Self {
            macro_cycles: metrics.macro_cycles,
            completed_actions: metrics.completed_actions,
            failed_actions: metrics.failed_actions,
            current_action: metrics.current_action.clone(),
            avg_action_duration_ms: metrics.avg_action_duration_ms,
            max_action_duration_ms: metrics.max_action_duration_ms,
            min_action_duration_ms: metrics.min_action_duration_ms,
            requested_delay_ms: metrics.requested_delay_ms,
            actual_delay_ms: metrics.actual_delay_ms,
            timing_deviation_ms: metrics.timing_deviation_ms,
            missed_deadlines: metrics.missed_deadlines,
            session_duration_seconds: metrics.session_duration_seconds,
            detection_fps: metrics.detection_fps,
            processing_latency_ms: metrics.processing_latency_ms,
            detection_count: metrics.detection_count,
            detection_success_rate: metrics.detection_success_rate,
            tracking_id: metrics.tracking_id,
            lost_target_events: metrics.lost_target_events,
            reacquisition_events: metrics.reacquisition_events,
            frame_processing_duration_ms: metrics.frame_processing_duration_ms,
            stale_frame_count: metrics.stale_frame_count,
            memory_usage_bytes: metrics.memory_usage_bytes,
            cpu_usage_percent: metrics.cpu_usage_percent,
            worker_status: metrics.worker_status.clone(),
            queue_utilization: metrics.queue_utilization,
            frame_queue_drops: metrics.frame_queue_drops,
        }
    }
}

impl StatisticsSnapshotValue {
    pub fn empty() -> Self {
        Self::from(&MetricsView::default())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Variable {
    pub name: String,
    pub value: VariableValue,
    pub scope: VariableScope,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VariableScope {
    Global,
    MacroSession,
    LocalAction,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VariableError {
    pub kind: VariableErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum VariableErrorKind {
    NotFound,
    TypeMismatch,
    InvalidScope,
    InvalidConversion,
}

impl Variable {
    pub fn new(
        name: &str,
        value: VariableValue,
        scope: VariableScope,
    ) -> Result<Self, VariableError> {
        if name.is_empty() {
            return Err(VariableError {
                kind: VariableErrorKind::InvalidScope,
                message: "variable name must not be empty".into(),
            });
        }
        Ok(Self {
            name: name.to_string(),
            value,
            scope,
        })
    }
}

pub fn promote_to_snapshot(metrics: &MetricsView) -> VariableValue {
    let value = StatisticsSnapshotValue::from(metrics);
    VariableValue::StatisticsSnapshot(Box::new(value))
}

/// Lightweight view of available metrics used by the statistics snapshot action.
/// Missing metrics are represented explicitly rather than fabricated.
#[derive(Debug, Clone, Default)]
pub struct MetricsView {
    pub macro_cycles: u64,
    pub completed_actions: u64,
    pub failed_actions: u64,
    pub current_action: Option<String>,
    pub avg_action_duration_ms: f64,
    pub max_action_duration_ms: f64,
    pub min_action_duration_ms: f64,
    pub requested_delay_ms: Option<f64>,
    pub actual_delay_ms: Option<f64>,
    pub timing_deviation_ms: Option<f64>,
    pub missed_deadlines: u64,
    pub session_duration_seconds: f64,
    pub detection_fps: f64,
    pub processing_latency_ms: f64,
    pub detection_count: u64,
    pub detection_success_rate: f64,
    pub tracking_id: Option<u64>,
    pub lost_target_events: u64,
    pub reacquisition_events: u64,
    pub frame_processing_duration_ms: f64,
    pub stale_frame_count: u64,
    pub memory_usage_bytes: Option<u64>,
    pub cpu_usage_percent: Option<f64>,
    pub worker_status: String,
    pub queue_utilization: Option<f64>,
    pub frame_queue_drops: u64,
}
