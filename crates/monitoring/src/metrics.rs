//! Monitoring: derives real metrics from the engine, fusion and capture
//! counters. Nothing here is simulated: every number comes from a subsystem.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Instant;

use detection_fusion::FusionSnapshot;
use macro_engine::{EngineSnapshot, MacroState};
use serde::{Deserialize, Serialize};
use vision_engine::{now_unix_ms, BufferStats};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    pub timestamp_unix_ms: u64,
    pub macro_state: MacroState,
    pub macro_name: Option<String>,
    pub cycle: u32,
    pub repeat_count: u32,
    pub execution_duration_seconds: f64,
    pub actions_executed: u64,
    pub run_errors: u64,
    pub total_runs: u64,
    pub detection_evaluations: u64,
    pub detection_success_rate: f64,
    pub avg_processing_time_ms: f64,
    pub last_confidence: Option<f32>,
    pub last_processing_time_ms: Option<f64>,
    pub frames_captured: u64,
    pub frames_dropped: u64,
    pub frame_acquisition_fps: f64,
    pub rejected_stale_frames: u64,
    /// "active" while a run owns the worker, else "idle".
    pub worker_status: String,
    // --- Macro reliability monitor (all values come from the engine) ---
    pub completed_actions: u64,
    pub failed_actions: u64,
    pub skipped_actions: u64,
    pub cancelled_actions: u64,
    pub attempted_actions: u64,
    pub failure_category: Option<String>,
    pub recovery_attempts: u64,
    pub recovery_successes: u64,
    pub average_action_duration_ms: f64,
    pub last_requested_delay_ms: Option<f64>,
    pub last_actual_delay_ms: Option<f64>,
    /// actual delay minus requested delay (ms); negative when early.
    pub last_timing_deviation_ms: Option<f64>,
    pub missed_deadlines: u64,
    pub cancellation_status: String,
    pub last_error: Option<String>,
}

/// Compact sample for charts. Real measurements only.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MetricSample {
    pub elapsed_seconds: f64,
    pub frame_acquisition_fps: f64,
    pub avg_processing_time_ms: f64,
    pub detection_success_rate: f64,
}

struct HubInner {
    latest: Option<MetricsSnapshot>,
    history: VecDeque<MetricSample>,
    last_sample_at: Option<Instant>,
    last_frames_captured: u64,
    total_samples: u64,
}

pub struct MetricsHub {
    inner: Mutex<HubInner>,
    started: Instant,
    history_capacity: usize,
}

impl Default for MetricsHub {
    fn default() -> Self {
        Self::new(120)
    }
}

impl MetricsHub {
    pub fn new(history_capacity: usize) -> Self {
        Self {
            inner: Mutex::new(HubInner {
                latest: None,
                history: VecDeque::new(),
                last_sample_at: None,
                last_frames_captured: 0,
                total_samples: 0,
            }),
            started: Instant::now(),
            history_capacity: history_capacity.max(2),
        }
    }

    /// Take one sample from the live subsystem counters.
    pub fn sample(
        &self,
        engine: &EngineSnapshot,
        fusion: &FusionSnapshot,
        buffer: BufferStats,
    ) -> MetricsSnapshot {
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let fps = match inner.last_sample_at {
            Some(last) => {
                let dt = now.saturating_duration_since(last).as_secs_f64();
                let delta = buffer.pushed.saturating_sub(inner.last_frames_captured);
                // Counter resets (capture restart) produce no negative rate.
                if dt > 0.001 && buffer.pushed >= inner.last_frames_captured {
                    delta as f64 / dt
                } else {
                    0.0
                }
            }
            None => 0.0,
        };
        inner.last_sample_at = Some(now);
        inner.last_frames_captured = buffer.pushed;
        inner.total_samples += 1;

        let last_detection = engine.last_detection.as_ref();
        let snapshot = MetricsSnapshot {
            timestamp_unix_ms: now_unix_ms(),
            macro_state: engine.state,
            macro_name: engine.macro_name.clone(),
            cycle: engine.cycle,
            repeat_count: engine.repeat_count,
            execution_duration_seconds: engine.elapsed_seconds,
            actions_executed: engine.actions_executed,
            run_errors: engine.errors,
            total_runs: engine.total_runs,
            detection_evaluations: fusion.evaluations,
            detection_success_rate: fusion.detection_success_rate,
            avg_processing_time_ms: fusion.avg_processing_time_ms,
            last_confidence: last_detection.and_then(|d| d.quality),
            last_processing_time_ms: last_detection.map(|d| d.processing_time_ms),
            frames_captured: buffer.pushed,
            frames_dropped: buffer.dropped,
            frame_acquisition_fps: fps,
            rejected_stale_frames: fusion.rejected_stale,
            worker_status: if engine.state.is_active() {
                "active"
            } else {
                "idle"
            }
            .to_string(),
            completed_actions: engine.completed_actions,
            failed_actions: engine.failed_actions,
            skipped_actions: engine.skipped_actions,
            cancelled_actions: engine.cancelled_actions,
            attempted_actions: engine.attempted_actions,
            failure_category: engine.failure_category.clone(),
            recovery_attempts: engine.recovery_attempts,
            recovery_successes: engine.recovery_successes,
            average_action_duration_ms: engine.average_action_duration_ms,
            last_requested_delay_ms: engine
                .last_action_timing
                .as_ref()
                .and_then(|t| t.requested_delay_ms),
            last_actual_delay_ms: engine
                .last_action_timing
                .as_ref()
                .and_then(|t| t.actual_delay_ms),
            last_timing_deviation_ms: engine.last_action_timing.as_ref().and_then(|t| {
                match (t.requested_delay_ms, t.actual_delay_ms) {
                    (Some(requested), Some(actual)) => Some(actual - requested),
                    _ => None,
                }
            }),
            missed_deadlines: engine.missed_deadlines,
            cancellation_status: engine.cancellation_status.clone(),
            last_error: engine.last_error.clone(),
        };
        inner.latest = Some(snapshot.clone());
        if inner.history.len() >= self.history_capacity {
            inner.history.pop_front();
        }
        inner.history.push_back(MetricSample {
            elapsed_seconds: now.saturating_duration_since(self.started).as_secs_f64(),
            frame_acquisition_fps: fps,
            avg_processing_time_ms: fusion.avg_processing_time_ms,
            detection_success_rate: fusion.detection_success_rate,
        });
        snapshot
    }

    pub fn latest(&self) -> Option<MetricsSnapshot> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .latest
            .clone()
    }

    pub fn history(&self) -> Vec<MetricSample> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .history
            .iter()
            .copied()
            .collect()
    }

    pub fn sample_count(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .total_samples
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macro_engine::EngineSnapshot;
    use std::thread;
    use std::time::Duration;

    fn engine(state: MacroState) -> EngineSnapshot {
        EngineSnapshot {
            state,
            macro_name: Some("Fish".into()),
            cycle: 2,
            repeat_count: 0,
            elapsed_seconds: 1.5,
            actions_executed: 7,
            completed_actions: 7,
            failed_actions: 1,
            average_action_duration_ms: 12.5,
            last_action_timing: Some(macro_engine::ActionTiming {
                action_index: 2,
                action_label: "Wait - 0.10-0.10 s".into(),
                node_id: None,
                requested_delay_ms: Some(100.0),
                actual_delay_ms: Some(104.0),
                execution_ms: 104.1,
                scheduling_overhead_ms: 4.0,
                missed_deadline: false,
            }),
            missed_deadlines: 2,
            cancellation_status: "none".into(),
            last_error: Some("none yet".into()),
            ..EngineSnapshot::default()
        }
    }

    #[test]
    fn sample_reports_real_inputs() {
        let hub = MetricsHub::new(10);
        let mut fusion = FusionSnapshot {
            config: detection_fusion::FusionConfig::default(),
            last: None,
            evaluations: 10,
            accepted: 8,
            rejected_stale: 1,
            rejected_inconsistent: 0,
            rejected_low_confidence: 1,
            avg_processing_time_ms: 4.5,
            detection_success_rate: 0.8,
        };
        let metrics = hub.sample(
            &engine(MacroState::Running),
            &fusion,
            BufferStats {
                pushed: 100,
                dropped: 3,
            },
        );
        assert_eq!(metrics.macro_state, MacroState::Running);
        assert_eq!(metrics.detection_success_rate, 0.8);
        assert_eq!(metrics.worker_status, "active");
        assert_eq!(metrics.frames_captured, 100);
        assert_eq!(metrics.completed_actions, 7);
        assert_eq!(metrics.failed_actions, 1);
        assert_eq!(metrics.skipped_actions, 0);
        assert_eq!(metrics.attempted_actions, 0);
        assert_eq!(metrics.average_action_duration_ms, 12.5);
        assert_eq!(metrics.last_requested_delay_ms, Some(100.0));
        assert_eq!(metrics.last_actual_delay_ms, Some(104.0));
        assert_eq!(metrics.last_timing_deviation_ms, Some(4.0));
        assert_eq!(metrics.missed_deadlines, 2);
        assert_eq!(metrics.cancellation_status, "none");
        assert_eq!(metrics.last_error.as_deref(), Some("none yet"));
        assert_eq!(
            metrics.frame_acquisition_fps, 0.0,
            "first sample has no time base yet"
        );

        thread::sleep(Duration::from_millis(60));
        let next = hub.sample(
            &engine(MacroState::Completed),
            &fusion,
            BufferStats {
                pushed: 160,
                dropped: 4,
            },
        );
        assert!(
            next.frame_acquisition_fps > 0.0,
            "fps must be measured from real deltas"
        );
        assert!(next.frame_acquisition_fps < 10_000.0);
        assert_eq!(next.worker_status, "idle");
        assert_eq!(hub.history().len(), 2);
        assert_eq!(hub.sample_count(), 2);
        fusion.accepted = 8;
        assert_eq!(hub.latest().unwrap().rejected_stale_frames, 1);
    }
}
