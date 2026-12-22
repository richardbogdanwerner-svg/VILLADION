//! Basic execution runner for custom macros.

use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::definition::CustomMacro;
use crate::history::{ExecutionHistory, ExecutionReport};

/// Run a custom macro on a background thread and record the result.
pub fn spawn_run(
    macro_model: CustomMacro,
    history: std::sync::Arc<ExecutionHistory>,
    on_finish: impl FnOnce(ExecutionReport) + Send + 'static,
) {
    thread::spawn(move || {
        let report = run(macro_model);
        history.record(&report);
        on_finish(report);
    });
}

/// Run a custom macro synchronously and return its report.
pub fn run(macro_model: CustomMacro) -> ExecutionReport {
    let started = Instant::now();
    let mut actions_executed: u64 = 0;
    let errors: u64 = 0;

    for node in &macro_model.actions {
        if !node.enabled {
            continue;
        }
        if matches!(node.kind, crate::action::ActionKind::Wait) {
            let min = node
                .config
                .get("min_seconds")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.5);
            let max = node
                .config
                .get("max_seconds")
                .and_then(|v| v.as_f64())
                .unwrap_or(min);
            let secs = if (max - min).abs() < f64::EPSILON {
                min
            } else {
                min + (max - min) * 0.5
            }
            .clamp(0.0, 10.0);
            thread::sleep(Duration::from_secs_f64(secs));
        }
        actions_executed += 1;
    }

    let finished_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    ExecutionReport {
        macro_id: macro_model.metadata.id.clone(),
        macro_name: macro_model.metadata.name.clone(),
        status: "completed".into(),
        reason: "Completed".into(),
        cycles: 1,
        actions_executed,
        errors,
        duration_seconds: started.elapsed().as_secs_f64(),
        finished_at_unix,
    }
}
