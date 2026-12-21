# Macro execution and reliability

## States

`MacroState` is a typed enum in `crates/macro-engine/src/state.rs`:

`IDLE`, `STARTING`, `RUNNING`, `PAUSING`, `PAUSED`, `STOPPING`, `COMPLETED`, `FAILED`, `EMERGENCY_STOPPED`.

Valid transitions:

```
IDLE              -> STARTING
STARTING          -> RUNNING | STOPPING | COMPLETED | FAILED | EMERGENCY_STOPPED
RUNNING           -> PAUSING | STOPPING | COMPLETED | FAILED | EMERGENCY_STOPPED
PAUSING           -> PAUSED | RUNNING | STOPPING | COMPLETED | FAILED | EMERGENCY_STOPPED
PAUSED            -> RUNNING | STOPPING | COMPLETED | FAILED | EMERGENCY_STOPPED
STOPPING          -> COMPLETED | FAILED | EMERGENCY_STOPPED
COMPLETED         -> STARTING
FAILED            -> STARTING
EMERGENCY_STOPPED -> STARTING
```

- `start` is accepted only from `IDLE`, `COMPLETED`, `FAILED` and `EMERGENCY_STOPPED`. Only one run can own the worker.
- `pause()` moves `RUNNING -> PAUSING`. The worker moves `PAUSING -> PAUSED` at the next safe checkpoint and emits the state event. `resume()` works from `PAUSED` (and cancels a pending pause from `PAUSING`).
- `stop(reason)` and `emergency_stop()` move to `STOPPING`, signal cancellation, release held inputs and end the run.
- A clean finish or user stop ends in `COMPLETED`; a failed action or worker panic ends in `FAILED`; an emergency stop ends in `EMERGENCY_STOPPED`.
- `RunStatus` in the run result keeps the finer result: `Completed`, `Stopped`, `EmergencyStopped`, `Failed`.

All state changes go through a mutex-protected snapshot and a condition variable; invalid transitions return `MacroError::InvalidTransition`.

## Worker and scheduling

- One worker thread (`villadion-macro-worker`) receives `Run` and `Shutdown` commands through a crossbeam channel. Panics are caught, inputs are released and the run is marked `FAILED`.
- Waits use monotonic `Instant` deadlines (`sleep_until`) instead of fixed sleeps. Paused time is added back to the deadline so a pause does not consume the wait.
- The wait wakes at most every `scheduling_precision_ms` (default 5 ms, clamped 1-50 ms) so pause and stop are handled quickly.
- `max_cycles_per_minute` paces whole cycles by their start deadline.
- `min_input_interval_ms` limits the rate of input events.
- Windows is not a real-time operating system. Timing is measured and reported; exact delays are not guaranteed.

## Pause, stop, emergency stop

- Pause keeps the action index, repeat counter, cycle counter and macro variables (the run state lives on the worker stack). Completed actions are not replayed.
- Pause does not interrupt a held key mid-hold: the hold's wait returns when paused, the key is released, and the run continues after resume. Held inputs are never left down while paused.
- Stop and emergency stop set a cancellation flag in shared state and notify the condition variable. The worker stops at the next check, which is inside every wait slice and around every input.
- `InputStateManager::release_all` runs on every exit path: normal finish, stop, emergency stop, input error and worker panic.
- Emergency stop while already `STOPPING` raises the emergency flag so the result is `EMERGENCY_STOPPED`.

## Actions

Typed actions (`crates/macro-engine/src/model.rs`): key tap/hold, wait, mouse click, repeat, image condition, stop, detect color, wait until color appears, wait until color disappears, check detection status (conditional branch `continue` / `skip_next` / `stop` for detected and not detected), wait for a specific tracking id.

- Each action has typed inputs, a timeout where relevant, a timeout/branch policy and a log event. Validation happens on load, save, import and before start.
- Detection actions poll at `detection_poll_interval_ms`. Timeouts use deadlines and do not block the UI. A detection error is recorded as an error and never counts as "detected" (colour-disappear waits treat an error as still visible).
- `skip_next` is validated: there must be a following action.
- Input failure returns `Failed`; the run ends in `FAILED` and inputs are released.

## Reliability monitor

For every action the worker stores an `ActionTiming`:

| Field | Meaning |
| --- | --- |
| `action_index`, `action_label` | Which action ran. |
| `requested_delay_ms` | Delay requested by a wait or key hold (ms). |
| `actual_delay_ms` | Measured time from wait start to wake-up (ms). |
| `execution_ms` | Time spent inside the action (ms). |
| `scheduling_overhead_ms` | `max(0, actual - requested)` for waits, else 0. |
| `missed_deadline` | True when overhead is above `scheduling_precision_ms`. |

`EngineSnapshot` and `MetricsSnapshot` expose: current state and action, completed actions (`actions_executed` / `completed_actions`), failed actions, total cycles, average action duration, last requested and actual delay, timing deviation (`actual - requested`), missed deadline count, cancellation status (`none`, `stop requested`, `emergency stop`), last execution error and last run result. The Dashboard shows these values; they are measured from real engine counters.

## Tests

- `crates/macro-engine` unit tests: state transitions, macro JSON round-trip and validation, repository, action labels.
- `tests/integration/macro_engine.rs`: action order, repeat, pauses and paused-time exclusion, stop during hold releases the key, emergency stop status and final state, input failure -> FAILED, repeated start/stop, detection timeouts and errors, timing monitor values.
- `tests/integration/controller_integration.rs`: controller start/stop, statistics, shutdown.
