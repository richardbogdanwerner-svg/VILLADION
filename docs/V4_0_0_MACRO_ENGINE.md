# VILLADION 4.0.0 — Phase 2: Native Rust Macro Engine

This document describes the Phase 2 engine changes. All statements here match
the code and tests in this repository.

## Compiled plans

The engine no longer walks the action list directly. Every run executes a
validated `CompiledPlan` (`crates/macro-engine/src/plan.rs`):

- `CompiledPlan`: schema `villadion-macro-plan/v1`, macro id/name, repeat count,
  entry instruction, number of repeat counters and a list of `Instruction`s.
- `Instruction { source: Option<SourceRef>, op: Op, next: usize }`. `source` is
  `None` for compiler bookkeeping (loops, synthetic stop terminals). Studio
  nodes carry `node_id`; legacy actions carry `action_index`.
- `Op` has explicit targets for every branch, so the worker is a small
  deterministic VM. Targets may equal `instructions.len()` (end of a cycle).
- `CompiledPlan::validate()` checks schema, size limits (10,000 instructions,
  1,000 repeat slots), entry/target bounds, parameter ranges, recovery bounds
  and repeat slots before a run starts. Invalid plans return
  `MacroError::Plan`; the engine never indexes out of range.
- `compile_macro(&Macro)` compiles a validated legacy `villadion-macro/v1`
  macro. A `Repeat` plus its next action become a loop instruction with a body
  edge and a done edge. Timeout/skip branches become resolved targets. A
  timeout with `stop` branches to a synthetic terminal that ends the run as
  `CANCELLED` with category `detection_condition_not_met`.
- `MacroEngine::start(model, config)` validates, compiles and runs.
  `MacroEngine::start_plan(plan, config)` runs a precompiled plan (used by the
  Macro Studio compiler and tests). The automation controller exposes
  `start_plan` for the studio preview.

## State machine

States: `IDLE`, `STARTING`, `RUNNING`, `PAUSING`, `PAUSED`, `STOPPING`,
`COMPLETED`, `STOPPED`, `CANCELLED`, `FAILED`, `EMERGENCY_STOPPED`.

```
IDLE              -> STARTING
STARTING          -> RUNNING | STOPPING | COMPLETED | STOPPED | CANCELLED | FAILED | EMERGENCY_STOPPED
RUNNING           -> PAUSING | STOPPING | COMPLETED | STOPPED | CANCELLED | FAILED | EMERGENCY_STOPPED
PAUSING           -> PAUSED | RUNNING | STOPPING | COMPLETED | STOPPED | CANCELLED | FAILED | EMERGENCY_STOPPED
PAUSED            -> RUNNING | STOPPING | COMPLETED | STOPPED | CANCELLED | FAILED | EMERGENCY_STOPPED
STOPPING          -> COMPLETED | STOPPED | CANCELLED | FAILED | EMERGENCY_STOPPED
COMPLETED | STOPPED | CANCELLED | FAILED | EMERGENCY_STOPPED -> STARTING
```

Terminal outcomes and their `RunResult.status` / `MacroState` / failure category:

| End cause | RunStatus | MacroState | failure_category |
| --- | --- | --- | --- |
| All cycles done, or explicit `stop` action / studio Stop node | `COMPLETED` | `COMPLETED` | `None` |
| User stop (`engine.stop`, stop hotkey) | `STOPPED` | `STOPPED` | `user_stop` |
| Condition timeout with stop branch | `CANCELLED` | `CANCELLED` | `detection_condition_not_met` |
| Emergency stop | `EMERGENCY_STOPPED` | `EMERGENCY_STOPPED` | `emergency_stop` |
| Input failure, bad aim, corrupt plan action, worker panic | `FAILED` | `FAILED` | `input_error`, `mouse_aim_missing`, `unsupported_action`, `internal_error` |

A condition timeout with a `stop` branch is never reported as `COMPLETED`.

## Action accounting

`RunResult` and `EngineSnapshot` now report:

- `attempted_actions`: every action instruction that was started.
- `completed_actions` (also `actions_executed`): actions that finished normally.
  A condition check that evaluates and branches counts as completed; a `Stop`
  action counts as completed when it ends the run intentionally.
- `failed_actions`: actions that ended with an error.
- `skipped_actions`: actions skipped by an explicit `skip_next` branch. The
  skipped action is not attempted and not counted as executed.
- `cancelled_actions`: in-progress actions interrupted by stop or emergency
  stop.
- `failure_category`: stable category string or `None`.

Invariant used by tests: `attempted == completed + failed + cancelled`;
skipped actions are separate. `completed_actions` is no longer copied from
`actions_executed`; `actions_executed` is kept as a compatibility alias for
completed actions.

## Bounded recovery

- Studio workflows can insert a `Recovery { max_retries, delay_ms }` node that
  sets the policy for following actions; the legacy compiler emits no recovery
  node, so default policy is zero retries.
- Plan validation caps retries at 100 and delay at 60,000 ms.
- The VM retries only transient categories: `input_error`, `detection_error`,
  `mouse_aim_missing`. `unsupported_action` and `internal_error` are never
  retried.
- Every retry increments `recovery_attempts` and publishes an
  `EngineEvent::Recovery` and a `RecoveryEvent` record (bounded to 200 in the
  snapshot). A recovered action increments `recovery_successes`. After the
  limit, the action fails and the run ends `FAILED` with the original category.
- No unbounded retry loop exists.

## Events and channels

- Engine events use the bounded `villadion_events::EventBus` (capacity 1000,
  oldest event dropped and counted when full) instead of an unbounded queue.
- The worker command channel is `crossbeam_channel::bounded(8)` and start uses
  `try_send`, so the UI thread never blocks on the worker.
- New events: `Node { node_id, label, status }` for studio highlighting and
  error visualization, and `Recovery { .. }`.

## Actions

All legacy actions are supported: key tap/hold, mouse click, wait, repeat,
image condition (with click-on-match), color detect, wait for color
appear/disappear, detection status check, wait for tracking id, stop.

New studio operations in the plan: `Condition`, `Branch`, `WaitImage`,
`WaitColor`, `Recovery`, and `Stop` with terminal status. `Op::Unsupported` is
resolved at runtime to an explicit `unsupported_action` failure.

Fix: `ImageCondition` with `on_found = click` now moves the cursor to the
matched center with `InputBackend::mouse_move` before clicking. The input trait
has a new `mouse_move` method; the recording backend records `MouseMove`, the
Windows backend calls `SetCursorPos`, and non-Windows returns an explicit
unavailable error.

The legacy custom-macro prototype (`crates/custom-macro`) now runs only `Wait`
and `LogMessage`; any other action returns a `failed` report with
`Unsupported action '<kind>' at position N` and is not counted as executed.
`MacroMetadata::now_iso` now uses the real UTC clock.

The legacy `villadion-custom-macro` crate is isolated from this engine. It is
not imported by the desktop app, and its runner is documented in
`docs/V4_0_0_PHASE2_2_LEGACY_ENGINE_ISOLATION.md`.

## Timeout and pause behavior

- The overall timeout is measured as wall-clock time from run start. Time spent
  paused still counts against the deadline.
- Pause waits wake at least every 20 milliseconds so an overall timeout can fire
  while paused.
- A timeout that fires while paused ends the run as `TimedOut` and releases held
  inputs.
- Manual stop, emergency stop, and timeout use one termination path. A later
  timeout cannot overwrite a manual or emergency stop.
- Node-level detection timeouts are separate from the overall execution timeout.

## Tests added in Phase 2

`tests/integration/macro_engine.rs` adds: user stop ends `STOPPED` and counts a
cancelled action; timeout stop ends `CANCELLED`; `skip_next` reports a skipped
action without counting it as executed; bounded recovery succeeds after a
transient failure; bounded recovery stops at the limit and fails; an
unsupported plan action fails explicitly; an unknown legacy action type is
rejected at validation; image click moves the cursor to the match center.
`crates/macro-engine/src/plan.rs` adds compiler/validation unit tests.
`crates/custom-macro/src/execution.rs` adds honest-runner tests.

Run: `cargo test --workspace` (Phase 2: 132 tests passed, 0 failed).
