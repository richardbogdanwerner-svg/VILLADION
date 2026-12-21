# Testing

## Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo check --workspace
cargo test --workspace
cargo build --release --workspace
```

Windows type-check (from any OS with the target installed):

```sh
rustup target add x86_64-pc-windows-msvc
cargo check --workspace --target x86_64-pc-windows-msvc
```

## Test layers

| Location | Kind | Covers |
| --- | --- | --- |
| `crates/*/src/*.rs` (`#[cfg(test)]`) | Unit tests | 76 tests inside the crates: HSV/hue math, profile parsing and wrap intervals, segmentation and tracker ids, profile store corrupt recovery, template matching and NCC rejection of flat images, frame buffer stale/dropped counting, fusion confirmation/loss hysteresis and stale-frame rejection, macro model JSON round-trip and validation, macro engine pause/resume/timeout/cancel paths, state machine transitions, settings sanitizing and clamping, backups and restore validation, input rate limiting and release-all, hotkey validation/conflicts, statistics store and corrupt recovery, log ring/redaction/rotation, paths. |
| `tests/integration/macro_engine.rs` | Integration | Engine runs with a recording input backend: key tap/hold, waits, repeat, image/colour conditions, timeout branches, pause (PAUSING -> PAUSED) releases held keys, stop and emergency stop, rate limits, start countdown, event stream, measured action timing and reliability-monitor fields. |
| `tests/integration/vision_pipeline.rs` | Integration | Synthetic frames through capture buffer, template detection, colour detection, fusion confirm/loss hysteresis, stale frame rejection, tracking ids, metrics. |
| `tests/integration/controller_integration.rs` | Integration | Full `AutomationController` with temp data folder: defaults seeded, settings patch, backup/restore, generated fishing macro, statistics recorded, shutdown. |
| `tests/regression/legacy_regression.rs` | Regression | Legacy JSON macro examples parse and validate; default macros match legacy names; settings defaults; profile and backup behaviour. |
| `tests/performance/performance_smoke.rs` | Performance smoke | Timing of template match, colour detection and fusion on synthetic frames; generous debug bounds, prints timings with `--nocapture`. |
| `app/villadion-desktop` | Unit | UI helper tests (page list, theme choice, draft conversion). |

Total on this workspace: 108 tests (76 unit, 32 integration/regression/performance).

Tests use synthetic frames (`SyntheticSource`, generated images), temp data folders, the recording input backend and a scripted detection provider. No test needs a display, a real screen or Windows. Live-game compatibility and GUI rendering are not covered by automated tests.

## Test doubles

- `input_manager::RecordingBackend` records every press/release/tap/click.
- `input_manager::FailingBackend` fails on demand to test error handling.
- `villadion_core::FailingSource` always fails capture.
- `villadion_workspace_tests::ScriptedProvider` returns scripted detection results.
- `hotkey_manager::LocalListener` injects hotkeys without the OS.

## Performance smoke numbers

Run `cargo test -p villadion-workspace-tests --test performance_smoke -- --nocapture` to see timings for your machine. Debug builds are slow; use `--release` for representative numbers. The test only asserts generous upper bounds so it does not fail on loaded machines.

## What tests cannot prove

Unit, integration and regression tests run on Linux without a display. They do not prove that the egui window renders correctly, that Windows GDI capture returns correct pixels, that `keybd_event`/`mouse_event` reach the game, or that `RegisterHotKey` hotkeys fire. Those need a native Windows run with a real display.
