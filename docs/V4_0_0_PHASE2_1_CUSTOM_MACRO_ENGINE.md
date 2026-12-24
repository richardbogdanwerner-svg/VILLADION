# VILLADION 4.0.0 — Phase 2.1: Custom Macro Execution Repair

This document records the audit result and the repaired semantics of the
legacy `villadion-custom-macro` execution runner. The Macro Studio 2.0 page
uses `villadion-macro-engine` and `villadion-macro-compiler`, not this crate.

## Audit before the repair

`crates/custom-macro/src/execution.rs` only ran `Wait` and `LogMessage`.
Every other enabled action returned `failed` after earlier actions had run,
with no distinction between attempted, successful, failed, skipped or
cancelled actions. `spawn_run` had no cancellation, there was no overall
timeout or loop handling, `validation.rs` did not check execution limits, and
`history.rs` ignored persistence errors.

## Support matrix (after the repair)

### Implemented (22)

| Group | Actions |
| --- | --- |
| Basic (8) | `Wait`, `SetVariable`, `GetVariable`, `ResetVariable`, `LogMessage`, `StartTimer`, `StopTimer`, `CreateCheckpoint` |
| Conditional (3) | `If`, `CompareVariables`, `CheckExecutionStatus` |
| Loops (5) | `RepeatN`, `RepeatUntil`, `WhileCondition`, `BreakLoop`, `ContinueLoop` |
| Execution (6) | `StartSession`, `EndSession`, `CreateExecutionCheckpoint`, `RecordActionResult`, `RecordError`, `ExportExecutionReport` |

### Unsupported with explicit error (21)

| Group | Actions | Reason reported |
| --- | --- | --- |
| Vision (7) | `DetectColor`, `WaitForColor`, `WaitForColorDisappears`, `CheckDetectionStatus`, `GetDetectionCoordinates`, `GetTrackingId`, `ResetTrackingState` | vision/detection subsystem is not connected to this legacy runner |
| Conditional (4) | `Else`, `ElseIf`, `CompareStatistics`, `CheckDetectionResult` | no block delimiters (use `If` `then`/`else`); statistics or detection subsystem unavailable |
| Statistics (10) | `RecordStatistic`, `InsertStatisticsSnapshot`, `CalculateAverage`, `CalculateMinimum`, `CalculateMaximum`, `CalculateTotal`, `CalculateSuccessRate`, `CalculateExecutionDuration`, `CalculateTimingDeviation`, `ResetStatisticsCounter` | statistics/metrics store subsystem is not connected to this legacy runner |

`ActionKind::support()` in `action.rs` is the source of truth; a test loops
over `ActionKind::ALL` (43 kinds) and checks that every unsupported kind
fails with `unsupported_action` and never completes.

## Execution rules

- Status is `completed`, `failed` or `cancelled`.
- `attempted_actions = successful_actions + failed_actions + cancelled_actions`.
  `actions_executed` equals `successful_actions`. Disabled actions and actions
  not reached because the run stopped early are counted in `skipped_actions`
  and never as successful.
- Failure categories: `validation`, `invalid_configuration`,
  `unsupported_action`, `unsupported_dependency`, `runtime_error`, `timeout`,
  `loop_limit_exceeded`, `execution_limit_exceeded`, `cancelled`.
- Every action invocation produces an `ActionReceipt` (bounded to 10,000
  receipts; counters stay exact).
- Overall timeout comes from `execution_config.default_timeout_seconds`
  (validated to 0.001..=3600 s) or `ExecutionOptions::timeout_override_seconds`.
  Waits sleep in 5 ms slices and stop at the deadline.
- Cancellation uses `ExecutionHandle` (`cancel()`). Waits stop within one
  slice. `spawn_run_with_options` returns the handle and the worker
  `JoinHandle`; joining the handle proves that no background worker remains.
- `execution_config.max_loop_iterations` (validated to 1..=1,000,000) bounds
  every loop. A hard cap of 1,000,000 action invocations and 64 nested control
  levels also applies.
- Control actions:
  - `If`: `condition`, optional `then` and `else` arrays of inline actions
    (`{"type": "log_message", "message": "..."}` or `{kind, config, enabled}`).
  - `RepeatN`: `count`, optional `body` array. Without `body`, it repeats the
    immediately following action.
  - `RepeatUntil`: `condition`, optional `body` (runs the body, then checks).
  - `WhileCondition`: `condition`, optional `body` (checks before each run).
  - `BreakLoop` / `ContinueLoop`: valid only inside a loop body.
- `CompareVariables`: `left` variable, `operator` (`==`, `!=`, `<`, `<=`,
  `>`, `>=`), `right` literal or `{"variable": "name"}`, optional `store`
  (default `last_comparison`).
- `StopTimer` stores a `Duration` variable named by `store` (default
  `<name>_duration`).
- `ExportExecutionReport` atomically writes the current in-progress snapshot
  JSON to `path`.
- History records now include attempt/success/failure/skip/cancel counts,
  `failure_category` and checkpoints. Persistence errors are logged and
  readable through `ExecutionHistory::last_persist_error()`.

## Tests

`crates/custom-macro` has 24 tests: execution rules, every implemented group,
every unsupported kind, invalid configurations, empty workflows, disabled
actions, cancellation with worker join, timeout and override, loop limits,
break/continue, detection condition dependency, repeated sessions, history
persistence round-trip and persistence errors, validation rules and template
validation.
