# Migration status: VILLADION Python → VILLADION REBORN (Rust)

Branch: `feature/villadion-rust-rewrite` (created from `feature/villadion-macro-reliability` @ `6149c28`, which contains `migration/villadion-reborn` @ `d35a943`)  
Workspace version: 4.0.0

## Summary

The full application is implemented as a native Rust Cargo workspace: 16 library crates, the `villadion` egui desktop binary and an integration/regression/performance test package. The Python implementation was moved to `legacy-python/` for reference and is not used by the Rust build or runtime. Phase 0–3 of the 4.0.0 rewrite are complete on this branch.

## Feature mapping

| Legacy Python | Rust replacement | Status |
| --- | --- | --- |
| `utils/paths.py`, `utils/io.py`, `utils/logging_setup.py` | `crates/villadion-core`, `crates/diagnostics` | Done |
| `config/defaults.py`, `config/manager.py` | `crates/configuration` (settings, sanitize, backups, ConfigManager) | Done |
| `macro_engine/models.py`, `engine.py`, `repository.py` | `crates/macro-engine` (model, repository, compiled-plan worker-thread engine, state machine) | Done |
| Custom macro studio prototype | `crates/macro-studio`, `crates/macro-compiler`, Macro Studio 2.0 page | Done (compiles; UI not viewed) |
| Engine event queue | `crates/events` (bounded event bus) | Done |
| `image_detection/detector.py` | `crates/vision-engine` (pure-Rust NCC template matching, pixel target, capture pipeline) | Done |
| `color_tracking/` (new in V3) | `crates/color-tracking` (HSV profiles, segmentation, tracker, store) | Done |
| — (new) | `crates/detection-fusion` (template + colour + tracker fusion, temporal hysteresis) | Done |
| `automation/backend.py`, `fishing.py` | `crates/input-manager`, `crates/automation-controller` | Done |
| `utils/hotkeys.py`, `utils/focus.py` | `crates/hotkey-manager`, `crates/platform-windows` | Done |
| `analytics/stats.py` | `crates/monitoring` (metrics hub, statistics store) | Done |
| `ui/*` (PySide6) | `app/villadion-desktop` (egui, 6 pages + diagnostic console) | Done (compiles; runtime UI not viewed) |
| `tests/test_core.py`, `test_ui_smoke.py` | `tests/` (integration, regression, performance) + unit tests in crates | Done |
| Windows capture/input/hotkeys (PyAutoGUI/pynput) | `crates/platform-windows` (GDI, keybd_event/mouse_event, RegisterHotKey) | Implemented; type-checked for Windows; not run on Windows here |

## V4.0.0 delta (Phases 0–3)

- Phase 0 audit: `docs/V4_0_0_PHASE0_AUDIT.md`.
- Phase 1: version 4.0.0, bounded event bus, `StorageLayout`, workflows folder.
- Phase 2: plan-based macro VM, `STOPPED`/`CANCELLED`, honest action accounting, bounded recovery, unsupported-action errors, node events. See `docs/V4_0_0_MACRO_ENGINE.md`.
- Phase 3: workflow graph model/editor/validation/store, compiler to `CompiledPlan`, rebuilt Macro Studio 2.0 page using the real engine. See `docs/V4_0_0_MACRO_STUDIO.md`.
- Legacy custom-macro crate (Phase 2.1): repaired bounded runner with 22 implemented actions, explicit unsupported errors for 21 vision/statistics/block-marker actions, cancellation, timeout, loop limits and full attempt/success/fail/skip/cancel accounting. See `docs/V4_0_0_PHASE2_1_CUSTOM_MACRO_ENGINE.md`.

## V3 delta on this branch

- States renamed and extended: IDLE, STARTING, RUNNING, PAUSING, PAUSED, STOPPING, COMPLETED, FAILED, EMERGENCY_STOPPED; pause passes through PAUSING.
- Per-action timing (`ActionTiming`) and reliability-monitor fields in `EngineSnapshot`, `MetricsSnapshot` and the Dashboard.
- `scheduling_precision_ms` is passed from settings to the engine and used as the wait slice and missed-deadline tolerance.
- Image Recognition page: live preview (original / mask / overlay), eyedropper, profile duplicate/import/export.
- Color tracking stays pure Rust; OpenCV is not installed and cannot be built here (see `docs/known-limitations.md` item 4 and `VILLADION_V3_QA_REPORT.md`).
- See [VILLADION_V3_QA_REPORT.md](VILLADION_V3_QA_REPORT.md) for the full V3 report.

## Checks run on Linux (Ubuntu 24.04, rustc 1.100.1)

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo check --workspace` | Pass |
| `cargo test --workspace` | Pass (164 tests; 132 after Phase 2) |
| `cargo check --workspace --target x86_64-pc-windows-msvc` | Pass (type-check only) |


The exact commands and outcomes are in [docs/qa-verified-vs-unverified.md](docs/qa-verified-vs-unverified.md).

## Not verified here

- GUI runtime on a real display (the VM is headless; no window was opened or viewed, including Macro Studio 2.0).
- Real Windows screen capture, simulated input and global hotkeys on Windows.
- Performance numbers on Windows hardware; the smoke timings are from this Linux VM.

## Legacy removal policy

The Python engine is not a runtime dependency and is not built. It stays in `legacy-python/` only as reference until a native Windows run is confirmed. Deleting `legacy-python/` later requires no Rust changes.
