# VILLADION 4.0.0 — Phase 0: Rust Migration Audit

Date: 2026-12-24
Branch created for this work: `feature/villadion-rust-rewrite`

## 0. Branch and baseline decision

| Branch | HEAD | Content |
| --- | --- | --- |
| `origin/main` | `8d7dfd1` | Python 1.0.0-era application. Not touched. |
| `origin/fix/restore-python` | `1bd9d56` | Python branch with 3.0.0 metadata. |
| `development/3.1.0` | `cc5ea06` | Python 3.1.0 application (70 Python files, PySide6 UI, analytics v2). |
| `release/3.1.0-rc1` | `cc5ea06` | Local release candidate of Python 3.1.0. |
| `origin/migration/villadion-reborn` | `d35a943` | First Rust rewrite, VILLADION REBORN 3.0.0. |
| `origin/feature/villadion-macro-reliability` | `6149c28` | `migration/villadion-reborn` plus V3 color tracking, QA fixes and a stub custom-macro studio. |

**Baseline chosen:** `origin/feature/villadion-macro-reliability` @ `6149c28`.
It contains every commit of `migration/villadion-reborn` and adds V3 work. It is
the newest Rust codebase. Python 3.1.0 (`development/3.1.0`) stays intact on its
branch and is used as a behavioral reference only. No branch was merged or
deleted, and `main` was not changed.

`feature/villadion-rust-rewrite` was created from this baseline. No implementation
was started in Phase 0. Existing Rust tests were run before any change.

### Baseline test run (actual)

Command: `cargo test --workspace` (rustc/cargo 1.100.1, Ubuntu 24.04 headless).

Result: **108 tests passed, 0 failed, 0 ignored** (exit 0): 76 unit tests, 32
integration/regression/performance tests. No GUI, Windows capture or installer
checks were run.

## 1. Current architecture map

### 1.1 Python 3.1.0 (`development/3.1.0`)

```
main.py
  ui/ (PySide6) main_window, controller, dialogs, widgets, theme, pages/*
  macro_engine/ workflow, workflow_compiler, workflow_editor, engine, models, repository, errors
  automation/ backend (PyAutoGUI/pynput), fishing
  image_detection/ detector, matching, preprocessing, screen_capture, diagnostics, result
  color_tracking/ engine, hsv/segmentation, profiles, state
  analytics/ stats (schema v2), metrics, export (CSV/JSON/diagnostic)
  projects/ manager, storage, migrations (versioned macro projects)
  config/ manager, defaults, profiles
  utils/ paths, io, logging_setup, focus, hotkeys, formatting, ratelimit
  tests/ unittest suite (123 tests at release; 3 skipped because PySide6/numpy were absent)
```

Python runtime dependencies: PySide6, PyAutoGUI, pynput, opencv-python-headless,
numpy, Pillow, psutil. Build dependencies: PyInstaller. SQLite is not used.
All 70 `.py` files under `development/3.1.0` depend on the Python runtime.

### 1.2 Rust baseline (`feature/villadion-rust-rewrite` @ `6149c28`)

One Cargo workspace: 13 library crates, one egui/eframe desktop binary and one
test package. `legacy-python/` holds the Python 1.0.0 reference copy and is not
built, imported or started by any Rust code.

Threads: egui UI thread, capture thread (`CaptureThread`), macro worker thread
(`villadion-macro-worker`), hotkey listener thread. The engine is independent of
the GUI. The UI polls `AutomationController::tick()` and `status()`; it never
waits on the worker.

### 1.3 Rust feature status at baseline

| Area | Rust baseline | Assessment |
| --- | --- | --- |
| Config / storage | `configuration` + `villadion-core::io` (atomic JSON, corrupt-file copy) | Sound, versioned (`version: 1`), tests present |
| Logging / diagnostics | `diagnostics` ring buffer, redaction, rotation | Sound |
| Vision | pure-Rust NCC template matching, HSV segmentation, tracking, fusion with hysteresis | Sound; OpenCV crate not used; documented |
| Input | `input-manager` backend trait, held-key cleanup, recording/failing backends | Sound; no mouse-move capability |
| Macro engine | worker thread, validated state machine, pause/resume/stop/emergency, timings | Good base; reporting and recovery gaps (below) |
| Macro Studio | `custom-macro` crate + `pages_studio.rs` | **Prototype**: flat action list, no canvas, no connections, no undo/redo |
| Custom macro execution | `custom_macro::execution::run` | **Non-functional**: only `Wait` sleeps, every other action is counted as executed without doing anything |
| Windows layer | GDI capture, `keybd_event`/`mouse_event`, `RegisterHotKey` behind `cfg(windows)` | Implemented, type-check claim only, not run on Windows |

## 2. Rust workspace map

| Crate / package | Path | Responsibility |
| --- | --- | --- |
| `villadion-core` | `crates/villadion-core` | Typed core error, `Point`/`Rect`, `Frame`/`FrameSource`, atomic JSON, data-folder paths, UTC time |
| `villadion-configuration` | `crates/configuration` | `AppSettings` model, sanitizer/clamping, backup bundles, `ConfigManager` |
| `villadion-diagnostics` | `crates/diagnostics` | Log ring, redaction, rotating file, tracing wiring |
| `villadion-vision-engine` | `crates/vision-engine` | `DetectionResult`/`DetectionProvider`, NCC template matching, pixel target, capture thread/frame buffer |
| `villadion-color-tracking` | `crates/color-tracking` | HSV conversion, profiles, segmentation, tracker, profile store |
| `villadion-detection-fusion` | `crates/detection-fusion` | Template/color/tracker fusion, temporal hysteresis, frame-age checks |
| `villadion-macro-engine` | `crates/macro-engine` | Legacy macro model, validation, repository, state machine, worker-thread engine, events, timings |
| `villadion-input-manager` | `crates/input-manager` | `InputBackend` trait, `InputStateManager`, recording/failing backends, focus trait |
| `villadion-hotkey-manager` | `crates/hotkey-manager` | Hotkey registry, validation/conflicts, local listener, manager thread |
| `villadion-monitoring` | `crates/monitoring` | Metrics hub, run statistics store (`stats.json`) |
| `villadion-automation-controller` | `crates/automation-controller` | Subsystem wiring, lifecycle, settings apply, backups, fishing macro generation, shutdown |
| `villadion-platform-windows` | `crates/platform-windows` | Windows capture/input/hotkeys/focus behind `cfg(windows)`; explicit unsupported errors elsewhere |
| `villadion-custom-macro` | `crates/custom-macro` | Prototype studio model: flat nodes, templates, variables, stub execution/history |
| `villadion-desktop` | `app/villadion-desktop` | egui app: 7 pages (6 classic + custom macro studio), theme, diagnostic console |
| `villadion-workspace-tests` | `tests` | Shared helpers, integration, regression and performance tests |

Dependency direction is acyclic: core at the bottom, controller above the
subsystems, desktop binary at the top. `platform-windows` implements traits from
`input-manager`, `hotkey-manager` and `villadion-core`.

## 3. Python dependency inventory

Present in `legacy-python/requirements.txt` and in `development/3.1.0/requirements.txt`
(the dependency sets are the same):

| Package | Used by Python for | Rust replacement / status |
| --- | --- | --- |
| PySide6 | Whole UI | egui/eframe in `villadion-desktop` |
| PyAutoGUI | Keyboard/mouse input and screenshot capture | `villadion-input-manager`, `platform-windows` |
| pynput | Global hotkeys and hooks | `villadion-hotkey-manager`, `platform-windows` |
| opencv-python-headless | Template matching, HSV, morphology | pure-Rust `vision-engine` and `color-tracking` |
| numpy | Frame arrays for vision | Rust buffers (`Vec<u8>`) |
| Pillow | Template image loading | `image` crate |
| psutil | Process/memory metrics | Not ported; metrics are not fabricated (CPU/RAM fields are `None`/absent) |
| PyInstaller | Windows packaging | Not used by Rust; Windows cargo build + installer is the target path |

No Rust crate imports Python, ships a Python interpreter or runs `.py` files.
`legacy-python/` is reference data only and can be removed without touching the
Rust build.

## 4. Feature parity matrix

Status: **Yes** = exists in Rust baseline; **Partial** = exists with gaps;
**No** = missing.

| Feature | Python 3.1.0 | Rust baseline | Gap for 4.0.0 (Phase 1-3) |
| --- | --- | --- | --- |
| Native Rust core/config/storage/logging | No (Python) | Yes | Harden events, storage layout, version 4.0.0 |
| Legacy macro model + JSON v1 | Yes | Yes | Keep compatibility |
| Workflow model/compiler | Python `workflow.py`, `workflow_compiler.py` | No (linear macro only) | Add compiled plan + graph compiler |
| Macro engine state machine | Yes (with CANCELLED) | Partial (no STOPPED/CANCELLED states) | Add honest terminal states |
| Action accounting | attempted / executed / failed / skipped / cancelled | Partial (skipped not tracked, skips/cancel counted as executed) | Add separate counters |
| Recovery handling | Yes (bounded recovery, events) | No | Add bounded retry policy + recovery events |
| Error classification | Yes (failure category) | No | Add category to results and events |
| Image click on match | Python moves cursor | No (clicks current cursor position while log says center) | Add mouse move to backend, aim at match |
| Macro Studio canvas (nodes, ports, connections) | No (Python has wizards/editor) | No (flat list) | Build in Phase 3 |
| Undo/redo, copy/paste, duplicate, groups | Python 3.1.0 project editor has workflow editing | No | Build in Phase 3 |
| Workflow validation + search | Partial | Minimal (name/non-empty) | Full graph validation in Phase 3 |
| Workflow import/export/versioning | Yes | No | Versioned workflow JSON in Phase 3 |
| Compiled preview + current node highlight | Partial | No | Plan + engine snapshot node id + UI highlight |
| Color tracking / template / fusion | Yes (OpenCV) | Yes (pure Rust) | Keep; OpenCV not required |
| Fishing automation + recipe | Yes | Yes | Keep |
| Analytics / statistics | Yes (schema v2, exports) | Partial (summary, one file) | Not in Phase 1-3 scope except run fields; extend record with new counters |
| Configuration profiles | Yes | Partial (settings only) | Not required by Phase 1-3; note in debt |
| Windows capture/input/hotkeys | Yes (via libraries) | Implemented, unverified on Windows | Keep; add mouse move |
| Native Windows build/installer | PyInstaller + Inno Setup | Spec/installer exist from earlier branch, unverified | Not verified here; document |
| Python runtime required | Yes | No | Keep zero Python runtime |

## 5. Reusable implementation inventory

Reuse without redesign:

- `villadion-core`: errors, geometry, frame/source abstraction, atomic JSON, paths.
- `configuration`: sanitizer, corrupt-file recovery, backup/restore, `ConfigManager`.
- `diagnostics`: log ring, redaction, rotation, tracing.
- `vision-engine`, `color-tracking`, `detection-fusion`: tested pure-Rust pipeline.
- `input-manager`: backend trait, state cleanup; extend with `mouse_move`.
- `hotkey-manager`, `platform-windows`: keep; extend Windows input backend.
- `monitoring`: metrics and statistics (extend fields for new run result data).
- `automation-controller`: wiring and lifecycle (add compiled-plan start path).
- `villadion-macro-engine`: model/JSON validation, repository, worker thread pattern, event log, pause/stop semantics and timing measurements. The execution loop will be replaced by a compiled-plan virtual machine with honest accounting.

Replace or retire:

- `custom-macro::execution` and `custom-macro` studio model: replace usage with a
  real graph studio (`macro-studio`) and compiler (`macro-compiler`). The old crate
  remains for reference but stops reporting fake successes.
- `app/pages_studio.rs`: replace with the Macro Studio 2.0 UI.

## 6. Technical debt report

Critical (must fix before Phase 3 is meaningful):

1. **Fake custom macro execution** (`crates/custom-macro/src/execution.rs`): every
   enabled node except `Wait` is counted as executed and the run reports
   `completed`. This is the exact failure mode the project forbids.
2. **Incorrect run reporting** (`macro-engine/src/engine.rs`):
   - `StepOutcome::StopClean` (for example a detection timeout with `on_timeout=stop`)
     increments `actions_executed` and ends as `RunStatus::Completed` / `MacroState::Completed`.
   - A user stop ends in `MacroState::Completed` while `RunResult.status` is `Stopped`.
   - `SkipNext` is not counted as a skipped action anywhere.
   - `completed_actions` is set equal to `actions_executed`.
   - No `attempted` or `cancelled` counters exist.
3. **Image condition "click" does not move the cursor** to the matched center even
   though the event text claims the center coordinates.
4. **No workflow compiler** and no node graph model. The studio prototype stores
   only a flat list with unvalidated `serde_json::Value` parameters.
5. **No recovery handling** and no error classification in the engine.

High:

6. `crossbeam_channel::unbounded` command channel in the engine (require bounded
   channel).
7. Studio UI: no canvas, no connections, no zoom/pan/minimap, no inspector, no
   undo/redo, no groups, no copy/paste, no validation beyond name/empty, no search,
   no project import/export.
8. `custom-macro` has 0 tests; templates contain action shapes (`If` with embedded
   lists) that nothing executes.
9. Custom macro store in `VilladionApp::save_custom_macro` uses `std::fs::write`
   instead of atomic writes and silently ignores corrupt files on load.
10. `Legacy Python` baseline is 1.0.0 copy, not the newer 3.1.0 Python; its docs
    claim 3.0.0. No test coverage for any custom-macro path.

Medium:

11. Monitoring `RunRecord` does not store failure category, skipped/cancelled
    counts or recovery events.
12. Settings `VALID_LAST_PAGES` has 6 entries; the seventh page (`CUSTOM MACRO STUDIO`)
    is saved as `last_page` and sanitized back to `Dashboard` on the next launch.
13. `MacroRepository::get` reads a file without moving corrupt data aside like `list()`.
14. No `Cargo.lock` verification/version bump procedure for 4.0.0.
15. Documentation describes the prototype studio as a feature; must be updated to
    match the real implementation.

## 7. Security and reliability assessment

Strengths:

- No credential handling, no memory access, no injection, no anti-cheat bypass.
- Explicit start only; no global start hotkey; pause/stop/emergency stop available.
- Held keys are released on pause, stop, error and shutdown; tests cover this.
- Corrupt settings/macro/stats files are preserved, not deleted.
- Input values are validated and clamped (settings, macro JSON, profiles).
- No unbounded retry loops exist today (because no recovery exists yet).
- Logs redact token/password patterns.
- Windows code is isolated behind `cfg(windows)` with explicit unsupported errors elsewhere.

Risks to address in Phase 2/3:

- New recovery must be bounded (hard cap on retries and delay) and must emit events.
- Studio parameters must be validated before compile; compile must reject invalid
  graphs; runtime must never execute an unvalidated plan.
- Compiler must bound graph sizes and reject cycles that are not bounded by a
  `Repeat` node, to avoid infinite loops.
- Plan execution must enforce instruction index bounds (no panic on bad plan).
- Mouse move/click must be released on cancellation like keys; add mouse move to
  input-state cleanup path where applicable.
- UI must not block the egui thread: compile is cheap and synchronous; execution
  runs on the existing worker thread and is observed by polling snapshots.
- UI must not use `unwrap()` on shared state; replace where found.

No new unsafe Rust is planned. Existing Windows `unsafe` blocks are isolated in
`platform-windows` and documented by their API calls.

## 8. Migration strategy

1. Keep the Rust workspace baseline. Do not merge Python branches.
2. Phase 1: harden the shared core (version 4.0.0, bounded event queue, storage
   layout, tests) without breaking existing behavior.
3. Phase 2: replace the engine execution loop with a validated compiled-plan VM:
   explicit counters (`attempted`, `completed`, `failed`, `skipped`, `cancelled`),
   honest terminal states (`COMPLETED`, `STOPPED`, `CANCELLED`, `FAILED`,
   `EMERGENCY_STOPPED`), failure categories, bounded recovery with events, real
   mouse positioning for image clicks, bounded channels. Compile legacy macros to
   the same plan. Fix `custom-macro::execution` to report unsupported actions
   explicitly instead of faking success. Add deterministic tests for every state
   transition and supported action.
4. Phase 3: add `macro-studio` (graph model, editing operations, undo/redo,
   clipboard, groups, validation, search, versioned serialization) and
   `macro-compiler` (graph to compiled plan), then rebuild the desktop studio page
   around them with a canvas, palette, inspector, minimap, execution preview and
   error highlighting. Use the real engine for preview.
5. Keep Python compatibility for `villadion-macro/v1` JSON and legacy data files.
   New studio workflows use a new versioned schema and do not overwrite legacy
   macro files.
6. Bump version metadata and docs in the phase where behavior changes; do not
   claim Windows/installer/UI-runtime verification that was not executed.

## 9. Proposed Cargo workspace

Kept from the baseline (already have clear responsibilities):

`villadion-core`, `configuration`, `diagnostics`, `vision-engine`, `color-tracking`,
`detection-fusion`, `macro-engine`, `input-manager`, `hotkey-manager`, `monitoring`,
`automation-controller`, `platform-windows`, `app/villadion-desktop`, `tests`.

New in Phases 1-3:

| Crate | Responsibility |
| --- | --- |
| `villadion-events` | Bounded, typed event queue (`EventBus<T>`) with dropped-event counter; used by the engine and available to the app |
| `macro-studio` | Workflow graph model, ports/connections, groups, editor state (undo/redo, copy/paste, duplicate, search), validation, versioned JSON project files |
| `macro-compiler` | Validates a studio workflow and compiles it to a `macro_engine::CompiledPlan` with resolved targets; rejects unbounded cycles and dangling outputs |

Dependency direction:

```
villadion-core -> configuration, diagnostics, events, input-manager, vision-engine
vision-engine + color-tracking -> detection-fusion
villadion-core + input-manager + vision-engine + events -> macro-engine
macro-studio (graph/editor) -> macro-compiler -> macro-engine
everything -> automation-controller -> app/villadion-desktop
```

`macro-engine` does not depend on `macro-studio` or `macro-compiler`. The UI does
not contain execution logic. `custom-macro` stays in the workspace only until its
replacement is wired; it must be honest in the meantime.

Naming follows the existing repository (`villadion-*` package names, short crate
directory names). Empty crates are not created.

## 10. Testing strategy

- Unit tests in each crate for pure logic (state machine transitions, plan
  validation, accounting, recovery, graph editing, validation, serialization).
- Integration tests (`tests/integration/`) with `RecordingBackend`,
  `ScriptedProvider`, `FailingBackend` and synthetic frames: no display, no
  Windows, no real input.
- New Phase 2 tests: every supported action through the engine; attempted vs
  completed vs failed vs skipped vs cancelled counts; timeout-stop ends CANCELLED
  with category; user stop ends STOPPED; unsupported/corrupt plan fails with
  `unsupported_action`; bounded recovery succeeds and exhausts without looping;
  image click moves to match center; emergency stop; pause timing.
- New Phase 3 tests: graph serialization round trip and schema version; port and
  connection validation; undo/redo depth and redo invalidation; copy/paste ID
  remap; duplicate/groups; search; invalid graphs rejected by compiler; compiled
  workflow executes through the real engine with node highlight events; a large
  workflow (hundreds of nodes) validates/compiles within a generous bound.
- Regression tests for legacy macro JSON, settings, corrupt files and workspace
  version consistency.
- Checks: `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`,
  `cargo test --workspace`, `cargo check --workspace`, release build of the
  workspace if time allows. Windows target check requires the target installed;
  otherwise state that it was not run.
- Not verifiable here: egui rendering, Windows GDI/input/hotkey behavior, real
  game use, installer execution, Python 3.1.0 parity tests (no Python runtime
  dependencies installed). These are reported as unverified, not as passed.
