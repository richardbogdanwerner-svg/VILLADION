//! Persistent execution history for custom macros.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use villadion_core::io::{atomic_write_json, read_json};

pub const HISTORY_SCHEMA: &str = "villadion-custom-macro-history/v1";
pub const MAX_RECORDS: usize = 500;

/// One executed (or skipped) action invocation in an execution report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionReceipt {
    pub action_id: String,
    pub kind: String,
    /// `completed`, `failed`, `skipped` or `cancelled`.
    pub status: String,
    pub message: String,
    pub duration_ms: f64,
}

/// Result of one custom-macro execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionReport {
    pub macro_id: String,
    pub macro_name: String,
    /// `completed`, `failed` or `cancelled`.
    pub status: String,
    pub reason: String,
    pub cycles: u64,
    /// Successfully completed action invocations (compatibility alias for
    /// `successful_actions`). Unexecuted actions are never counted here.
    pub actions_executed: u64,
    pub errors: u64,
    pub duration_seconds: f64,
    pub finished_at_unix: u64,
    /// Every action invocation that was started.
    #[serde(default)]
    pub attempted_actions: u64,
    /// Action invocations that completed normally.
    #[serde(default)]
    pub successful_actions: u64,
    /// Action invocations that failed (including control actions whose body failed).
    #[serde(default)]
    pub failed_actions: u64,
    /// Disabled actions and actions not started because the run stopped early.
    #[serde(default)]
    pub skipped_actions: u64,
    /// Action invocations interrupted by user cancellation.
    #[serde(default)]
    pub cancelled_actions: u64,
    /// Stable category such as `validation`, `unsupported_action`, `timeout`,
    /// `loop_limit_exceeded`, `invalid_configuration`, `runtime_error`,
    /// `unsupported_dependency` or `cancelled`. `None` on success.
    #[serde(default)]
    pub failure_category: Option<String>,
    #[serde(default)]
    pub action_receipts: Vec<ActionReceipt>,
    #[serde(default)]
    pub checkpoints: Vec<String>,
    #[serde(default)]
    pub recorded_results: Vec<String>,
    #[serde(default)]
    pub error_notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionRecord {
    pub id: u64,
    pub macro_id: String,
    pub macro_name: String,
    pub status: String,
    pub reason: String,
    pub cycles: u64,
    pub actions_executed: u64,
    pub errors: u64,
    pub duration_seconds: f64,
    pub finished_at_unix: u64,
    #[serde(default)]
    pub attempted_actions: u64,
    #[serde(default)]
    pub successful_actions: u64,
    #[serde(default)]
    pub failed_actions: u64,
    #[serde(default)]
    pub skipped_actions: u64,
    #[serde(default)]
    pub cancelled_actions: u64,
    #[serde(default)]
    pub failure_category: Option<String>,
    #[serde(default)]
    pub checkpoints: Vec<String>,
}

impl ExecutionRecord {
    /// True only when the run completed without failing or being cancelled.
    pub fn is_success(&self) -> bool {
        self.status == "completed" && self.failure_category.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HistoryFile {
    schema: String,
    next_id: u64,
    records: Vec<ExecutionRecord>,
}

impl Default for HistoryFile {
    fn default() -> Self {
        Self {
            schema: HISTORY_SCHEMA.to_string(),
            next_id: 1,
            records: Vec::new(),
        }
    }
}

pub struct ExecutionHistory {
    path: PathBuf,
    inner: Mutex<HistoryFile>,
    last_persist_error: Mutex<Option<String>>,
}

impl ExecutionHistory {
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut inner = HistoryFile::default();
        let mut last_persist_error = None;
        if path.exists() {
            match read_json::<HistoryFile>(&path) {
                Ok(loaded) => {
                    if loaded.schema == HISTORY_SCHEMA {
                        inner = loaded;
                        if inner.next_id == 0 {
                            inner.next_id =
                                inner.records.iter().map(|r| r.id).max().unwrap_or(0) + 1;
                        }
                    } else {
                        last_persist_error = Some(format!(
                            "history file {} has unsupported schema '{}'",
                            path.display(),
                            loaded.schema
                        ));
                    }
                }
                Err(err) => {
                    last_persist_error = Some(format!(
                        "could not read history file {}: {err}",
                        path.display()
                    ));
                }
            }
        }
        Self {
            path,
            inner: Mutex::new(inner),
            last_persist_error: Mutex::new(last_persist_error),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Last history persistence error, if writing or reading the history file failed.
    pub fn last_persist_error(&self) -> Option<String> {
        self.last_persist_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn persist(&self, inner: &HistoryFile) {
        match atomic_write_json(&self.path, inner) {
            Ok(()) => {
                let mut guard = self
                    .last_persist_error
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *guard = None;
            }
            Err(err) => {
                let message = format!(
                    "could not write custom-macro history {}: {err}",
                    self.path.display()
                );
                tracing::error!(path = %self.path.display(), error = %err, "custom macro history write failed");
                let mut guard = self
                    .last_persist_error
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *guard = Some(message);
            }
        }
    }

    pub fn record(&self, report: &ExecutionReport) -> ExecutionRecord {
        let finished_at_unix = if report.finished_at_unix == 0 {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        } else {
            report.finished_at_unix
        };
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let id = inner.next_id.max(1);
        inner.next_id = id + 1;
        let record = ExecutionRecord {
            id,
            macro_id: report.macro_id.clone(),
            macro_name: report.macro_name.clone(),
            status: report.status.clone(),
            reason: report.reason.clone(),
            cycles: report.cycles,
            actions_executed: report.actions_executed,
            errors: report.errors,
            duration_seconds: report.duration_seconds,
            finished_at_unix,
            attempted_actions: report.attempted_actions,
            successful_actions: report.successful_actions,
            failed_actions: report.failed_actions,
            skipped_actions: report.skipped_actions,
            cancelled_actions: report.cancelled_actions,
            failure_category: report.failure_category.clone(),
            checkpoints: report.checkpoints.clone(),
        };
        inner.records.push(record.clone());
        if inner.records.len() > MAX_RECORDS {
            let excess = inner.records.len() - MAX_RECORDS;
            inner.records.drain(..excess);
        }
        self.persist(&inner);
        record
    }

    pub fn records(&self) -> Vec<ExecutionRecord> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .records
            .clone()
    }

    pub fn clear(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.records.clear();
        self.persist(&inner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report() -> ExecutionReport {
        ExecutionReport {
            macro_id: "m1".into(),
            macro_name: "Sample".into(),
            status: "failed".into(),
            reason: "Unsupported action".into(),
            cycles: 1,
            actions_executed: 1,
            errors: 1,
            duration_seconds: 0.01,
            finished_at_unix: 123,
            attempted_actions: 2,
            successful_actions: 1,
            failed_actions: 1,
            skipped_actions: 0,
            cancelled_actions: 0,
            failure_category: Some("unsupported_action".into()),
            action_receipts: Vec::new(),
            checkpoints: vec!["cp".into()],
            recorded_results: Vec::new(),
            error_notes: Vec::new(),
        }
    }

    #[test]
    fn history_round_trip_keeps_failure_details() {
        let dir = std::env::temp_dir().join(format!(
            "villadion-custom-history-{}",
            crate::definition::new_action_id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("history.json");
        let history = ExecutionHistory::open(&path);
        let record = history.record(&sample_report());
        assert_eq!(
            record.failure_category.as_deref(),
            Some("unsupported_action")
        );
        assert_eq!(record.failed_actions, 1);
        assert_eq!(record.checkpoints, vec!["cp".to_string()]);
        assert!(history.last_persist_error().is_none());

        let reopened = ExecutionHistory::open(&path);
        let records = reopened.records();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0], record);
        assert!(!records[0].is_success());

        reopened.clear();
        assert!(reopened.records().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn history_reports_persist_errors() {
        let dir = std::env::temp_dir().join(format!(
            "villadion-custom-history-err-{}",
            crate::definition::new_action_id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        // A directory at the target path makes the atomic write fail.
        let path = dir.join("history.json");
        std::fs::create_dir_all(&path).expect("blocking directory");
        let history = ExecutionHistory::open(&path);
        let record = history.record(&sample_report());
        assert_eq!(record.id, 1);
        assert!(history.last_persist_error().is_some());
        let _ = std::fs::remove_dir_all(dir);
    }
}
