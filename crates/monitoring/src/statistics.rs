//! Run history and aggregate statistics persisted as JSON.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use macro_engine::{RunResult, RunStatus};
use serde::{Deserialize, Serialize};
use tracing::warn;
use villadion_core::io::{atomic_write_json, read_json};
use villadion_core::now_unix_secs;

pub const STATS_SCHEMA: &str = "villadion-stats/v1";
pub const MAX_RECORDS: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: u64,
    pub macro_id: String,
    pub macro_name: String,
    pub status: RunStatus,
    pub reason: String,
    pub cycles: u32,
    pub actions_executed: u64,
    pub errors: u64,
    pub duration_seconds: f64,
    pub finished_at_unix: u64,
    #[serde(default)]
    pub attempted_actions: u64,
    #[serde(default)]
    pub completed_actions: u64,
    #[serde(default)]
    pub failed_actions: u64,
    #[serde(default)]
    pub skipped_actions: u64,
    #[serde(default)]
    pub cancelled_actions: u64,
    #[serde(default)]
    pub failure_category: Option<String>,
    #[serde(default)]
    pub recovery_attempts: u64,
    #[serde(default)]
    pub recovery_successes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatsSummary {
    pub total_runs: usize,
    pub completed: usize,
    pub stopped: usize,
    pub emergency_stopped: usize,
    pub cancelled: usize,
    pub timed_out: usize,
    pub failed: usize,
    pub total_actions: u64,
    pub total_attempted_actions: u64,
    pub total_skipped_actions: u64,
    pub total_failed_actions: u64,
    pub total_cancelled_actions: u64,
    pub total_recovery_attempts: u64,
    pub total_recovery_successes: u64,
    pub total_errors: u64,
    pub total_duration_seconds: f64,
    pub average_duration_seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StatsFile {
    schema: String,
    next_id: u64,
    runs: Vec<RunRecord>,
}

impl Default for StatsFile {
    fn default() -> Self {
        Self {
            schema: STATS_SCHEMA.to_string(),
            next_id: 1,
            runs: Vec::new(),
        }
    }
}

pub struct StatisticsStore {
    path: PathBuf,
    inner: Mutex<StatsFile>,
}

impl StatisticsStore {
    /// Open the statistics file. A corrupt file is moved to `<name>.corrupt`
    /// and a fresh history starts; the old file is never deleted.
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut inner = StatsFile::default();
        if path.exists() {
            match read_json::<StatsFile>(&path) {
                Ok(mut loaded) if loaded.schema == STATS_SCHEMA => {
                    if loaded.next_id == 0 {
                        loaded.next_id = loaded.runs.iter().map(|r| r.id).max().unwrap_or(0) + 1;
                    }
                    inner = loaded;
                }
                Ok(loaded) => {
                    warn!(schema = %loaded.schema, "statistics file has an unknown schema; preserved");
                    Self::preserve_corrupt(&path);
                }
                Err(err) => {
                    warn!(%err, "statistics file is unreadable; preserved");
                    Self::preserve_corrupt(&path);
                }
            }
        }
        Self {
            path,
            inner: Mutex::new(inner),
        }
    }

    fn preserve_corrupt(path: &Path) {
        let aside = path.with_extension("json.corrupt");
        if !aside.exists() {
            let _ = fs::rename(path, aside);
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Add a finished run and persist the file.
    pub fn record(&self, result: &RunResult) -> RunRecord {
        let finished_at_unix = now_unix_secs();
        let record = {
            let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            let id = inner.next_id.max(1);
            inner.next_id = id + 1;
            let record = RunRecord {
                id,
                macro_id: result.macro_id.clone(),
                macro_name: result.macro_name.clone(),
                status: result.status,
                reason: result.reason.clone(),
                cycles: result.cycles,
                actions_executed: result.actions_executed,
                errors: result.errors,
                duration_seconds: result.elapsed_seconds,
                finished_at_unix,
                attempted_actions: result.attempted_actions,
                completed_actions: result.completed_actions,
                failed_actions: result.failed_actions,
                skipped_actions: result.skipped_actions,
                cancelled_actions: result.cancelled_actions,
                failure_category: result.failure_category.clone(),
                recovery_attempts: result.recovery_attempts,
                recovery_successes: result.recovery_successes,
            };
            inner.runs.push(record.clone());
            if inner.runs.len() > MAX_RECORDS {
                let excess = inner.runs.len() - MAX_RECORDS;
                inner.runs.drain(..excess);
            }
            if let Err(err) = atomic_write_json(&self.path, &*inner) {
                warn!(%err, path = %self.path.display(), "could not save statistics");
            }
            record
        };
        record
    }

    pub fn records(&self) -> Vec<RunRecord> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .runs
            .clone()
    }

    pub fn summary(&self) -> StatsSummary {
        let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let runs = &inner.runs;
        let count = |status: RunStatus| runs.iter().filter(|r| r.status == status).count();
        let total_duration: f64 = runs.iter().map(|r| r.duration_seconds).sum();
        StatsSummary {
            total_runs: runs.len(),
            completed: count(RunStatus::Completed),
            stopped: count(RunStatus::Stopped),
            emergency_stopped: count(RunStatus::EmergencyStopped),
            cancelled: count(RunStatus::Cancelled),
            timed_out: count(RunStatus::TimedOut),
            failed: count(RunStatus::Failed),
            total_actions: runs.iter().map(|r| r.actions_executed).sum(),
            total_attempted_actions: runs.iter().map(|r| r.attempted_actions).sum(),
            total_skipped_actions: runs.iter().map(|r| r.skipped_actions).sum(),
            total_failed_actions: runs.iter().map(|r| r.failed_actions).sum(),
            total_cancelled_actions: runs.iter().map(|r| r.cancelled_actions).sum(),
            total_recovery_attempts: runs.iter().map(|r| r.recovery_attempts).sum(),
            total_recovery_successes: runs.iter().map(|r| r.recovery_successes).sum(),
            total_errors: runs.iter().map(|r| r.errors).sum(),
            total_duration_seconds: total_duration,
            average_duration_seconds: if runs.is_empty() {
                0.0
            } else {
                total_duration / runs.len() as f64
            },
        }
    }

    /// Remove all records and persist the empty file.
    pub fn clear(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.runs.clear();
        if let Err(err) = atomic_write_json(&self.path, &*inner) {
            warn!(%err, "could not save cleared statistics");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("villadion-stats-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).unwrap();
        dir.join("stats.json")
    }

    fn result(status: RunStatus, duration: f64) -> RunResult {
        RunResult {
            macro_id: "m1".into(),
            macro_name: "Fish".into(),
            status,
            reason: "test".into(),
            cycles: 2,
            actions_executed: 8,
            errors: 0,
            elapsed_seconds: duration,
            attempted_actions: 8,
            completed_actions: 8,
            failed_actions: 0,
            skipped_actions: 0,
            cancelled_actions: 0,
            failure_category: None,
            recovery_attempts: 0,
            recovery_successes: 0,
        }
    }

    #[test]
    fn records_persist_and_summarise() {
        let path = temp_file("persist");
        let store = StatisticsStore::open(&path);
        store.record(&result(RunStatus::Completed, 2.0));
        store.record(&result(RunStatus::Stopped, 4.0));
        let summary = store.summary();
        assert_eq!(summary.total_runs, 2);
        assert_eq!(summary.completed, 1);
        assert_eq!(summary.stopped, 1);
        assert_eq!(summary.cancelled, 0);
        assert_eq!(summary.total_actions, 16);
        assert_eq!(summary.total_attempted_actions, 16);
        assert_eq!(summary.total_skipped_actions, 0);
        assert!((summary.average_duration_seconds - 3.0).abs() < 1e-9);

        let reopened = StatisticsStore::open(&path);
        assert_eq!(reopened.records().len(), 2);
        assert_eq!(reopened.records()[1].id, 2);
        reopened.clear();
        assert!(reopened.records().is_empty());
        fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn corrupt_stats_file_is_preserved() {
        let path = temp_file("corrupt");
        fs::write(&path, b"{bad").unwrap();
        let store = StatisticsStore::open(&path);
        assert!(store.records().is_empty());
        assert!(path.with_extension("json.corrupt").exists());
        fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
