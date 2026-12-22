//! Persistent execution history for custom macros.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use villadion_core::io::{atomic_write_json, read_json};

pub const HISTORY_SCHEMA: &str = "villadion-custom-macro-history/v1";
pub const MAX_RECORDS: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionReport {
    pub macro_id: String,
    pub macro_name: String,
    pub status: String,
    pub reason: String,
    pub cycles: u64,
    pub actions_executed: u64,
    pub errors: u64,
    pub duration_seconds: f64,
    pub finished_at_unix: u64,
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
}

impl ExecutionHistory {
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut inner = HistoryFile::default();
        if path.exists() {
            if let Ok(loaded) = read_json::<HistoryFile>(&path) {
                if loaded.schema == HISTORY_SCHEMA {
                    inner = loaded;
                    if inner.next_id == 0 {
                        inner.next_id = inner.records.iter().map(|r| r.id).max().unwrap_or(0) + 1;
                    }
                }
            }
        }
        Self {
            path,
            inner: Mutex::new(inner),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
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
        let record = {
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
            };
            inner.records.push(record.clone());
            if inner.records.len() > MAX_RECORDS {
                let excess = inner.records.len() - MAX_RECORDS;
                inner.records.drain(..excess);
            }
            if let Err(_err) = atomic_write_json(&self.path, &*inner) {
                // Persist failure is non-fatal for in-memory history.
            }
            record
        };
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
        let _ = atomic_write_json(&self.path, &*inner);
    }
}
