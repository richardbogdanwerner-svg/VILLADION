# Architecture

VILLADION REBORN is one Cargo workspace. Every feature is implemented in Rust. There are no Python bindings, no OpenCV bindings and no hidden subprocess. Vision is pure Rust: HSV segmentation for colour tracking and normalized cross-correlation for template matching.

## Crate dependency graph

```
                    villadion-core
                   /   |    |    \
        configuration  |  input-manager  diagnostics
           |    \      |      |            |
           |     \  vision-engine  hotkey-manager
           |      \     |               |
           |   color-tracking           |
           |        \   |               |
           |     detection-fusion       |
           |           |                |
           |      macro-engine          |
           |        /    |              |
           +--- automation-controller --+
                        |
                app/villadion-desktop (binary `villadion`)

platform-windows implements input-manager, vision-engine frame source and
hotkey-manager listener traits on Windows.
```

- `villadion-core`: error type, `Point`/`Rect`, `Frame`/`FrameSource`/`SyntheticSource`/`FailingSource`, atomic JSON read/write, data-folder resolution, UTC timestamps.
- `configuration`: `AppSettings` and sub-structs, `sanitize_settings` (merge with defaults, clamp, report notes), backup bundles (`BackupBundle`, keep 10), `ConfigManager` (load with recovery of corrupt files, save, patch, backup, restore with validation).
- `vision-engine`: `DetectionResult`, `StrategyKind`, `DetectionProvider` trait, `TemplateLibrary` with normalized cross-correlation (`match_template`, `detect_template`), `PixelTarget`/`detect_pixel`, `FrameBuffer` (bounded, latest-wins, counts stale frames), `CaptureThread`.
- `color-tracking`: HSV conversion and `HueInterval` (wrap-around support), `ColorProfile` (JSON, validation, default intervals), segmentation (mask, morphology, connected components, `detect_blobs`), `Tracker` (persistent ids, lost/reacquire), `ProfileStore` (corrupt files moved to `*.json.corrupt`), `ColorTracker`.
- `detection-fusion`: `FusionEngine` combines template, colour and tracker results from one fresh frame; weights, `min_confidence`, consistency check (IoU or centre tolerance), temporal confirmation (`confirm_frames`) and loss hysteresis (`loss_frames`); rejects frames older than `max_frame_age_ms`; keeps diagnostics and processing statistics.
- `macro-engine`: `MacroState` with validated transitions (IDLE, STARTING, RUNNING, PAUSING, PAUSED, STOPPING, COMPLETED, FAILED, EMERGENCY_STOPPED), `Action` enum with legacy JSON compatibility plus V3 detection/colour/tracking actions, `ActionTiming` (requested vs actual delay, execution time, scheduling overhead, missed deadline), `Macro::validate`, `MacroRepository` (JSON files, duplicate), `MacroEngine` worker thread with `RuntimeConfig` (input interval, cycle rate limit, poll interval, scheduling precision, fail-safe release), pause/resume/stop/emergency stop, event channel and snapshot.
- `input-manager`: `InputBackend` trait, `RecordingBackend` (tests), `FailingBackend` (verifies error paths), `FocusValidator`, `InputStateManager` (tracks held inputs, releases all on pause/stop/error).
- `hotkey-manager`: `HotkeyAction` (emergency_stop, stop_macro, pause_resume), `HotkeyRegistry` (validation, conflict detection), `LocalListener` (test injection), `HotkeyManager` background thread.
- `monitoring`: `MetricsHub` / `MetricsSnapshot` (real counters: fps, frame age, dropped frames, processing time, detection success, plus the macro reliability monitor: completed/failed actions, average action duration, requested vs actual delay, timing deviation, missed deadlines, cancellation status, last error), `StatisticsStore` (`RunRecord`, `StatsSummary`, `stats.json`).
- `diagnostics`: `LogRing` (bounded in-memory entries, queries, export), `redact()` for secrets, `RotatingFile` (size-based rotation with backup count), `init_logging` (combined file + ring writer for tracing).
- `platform-windows`: `#[cfg(windows)]` real GDI capture (`capture_primary`, monitor list, DPI), `WindowsInputBackend`, `WindowsScreenSource`, `WindowsHotkeyListener` (`RegisterHotKey` + message poll thread), foreground window focus validator. On non-Windows builds every function returns `PlatformError::Unsupported`.
- `automation-controller`: builds every subsystem from the data folder and platform dependencies; exposes status, tick, settings patch, backup/restore, fishing-macro generation, log export and shutdown. `Drop` stops engine, capture and hotkeys.

## Threads

| Thread | Owner | Purpose |
| --- | --- | --- |
| UI thread | `eframe` | Draws the six pages and diagnostic console; calls controller methods. |
| Capture thread | `vision-engine::CaptureThread` | Polls `FrameSource`, writes newest frame into `FrameBuffer`. |
| Macro worker | `macro-engine::MacroEngine` | Executes actions, polls fusion detections, handles pause/stop events. |
| Hotkey thread | `hotkey-manager::HotkeyManager` | Receives hotkey events from the platform listener and dispatches actions. |

Workers communicate through crossbeam channels and shared atomics. The UI polls `controller.core().tick()`, which drains engine events, applies focus-loss auto-pause, updates metrics and returns new events for the execution log.

## Macro state machine

Allowed transitions:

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

`MacroState::transition` rejects everything else. The engine starts in `IDLE`. `start` enters `STARTING`, the worker enters `RUNNING`, and every run ends in `COMPLETED`, `FAILED` or `EMERGENCY_STOPPED`. A new run is accepted from those three states. `pause()` moves `RUNNING -> PAUSING`; the worker sets `PAUSED` at the next safe checkpoint (it finishes the current action or wait slice first). `resume()` works from `PAUSED` or `PAUSING`. Emergency stop uses the same `STOPPING` cleanup path, then ends in `EMERGENCY_STOPPED`.

## Macro reliability monitor

The worker records one `ActionTiming` per action from `Instant` measurements: requested delay (wait and key-hold actions), actual delay, execution time, scheduling overhead and a missed-deadline flag. A wake-up counts as missed when the lateness is above `scheduling_precision_ms` (default 5 ms). `EngineSnapshot` exposes completed and failed actions, average action duration, the last timing record, missed deadlines, cancellation status and the last error. `MetricsSnapshot` copies these values and the Dashboard shows them in the Live telemetry card. Values are measured, never simulated.

## Detection pipeline

1. Capture thread grabs frames at its configured interval and keeps only the newest in `FrameBuffer`.
2. A detection request takes one frame and rejects it when older than `max_frame_age_ms`.
3. Colour profiles are evaluated on that frame (HSV mask, morphology, components, tracker ids).
4. Template matching runs NCC search for requested templates.
5. `FusionEngine` normalises candidates, checks consistency between template and colour, applies temporal hysteresis and returns `DetectionResult` with source, confidence, rectangle and tracking id.
6. The macro engine maps the result to `on_found`/`on_not_found`/timeout branches.

Fusion requires a template candidate or a colour candidate above `min_confidence` (default 0.55, weights 0.5/0.5). Template matching on a flat single-colour image has zero variance and is rejected, so templates need texture.

## UI pages

- **Dashboard**: state, active macro, quick controls, execution log.
- **Fishing Macro**: recipe editor, generated macro preview, run controls.
- **Macro Editor**: macro list, action list, new-action form, JSON mode, import/export.
- **Image Recognition**: live preview (original screenshot, colour mask, detection overlay) with eyedropper click, template library, colour profiles (create, edit, duplicate, delete, import/export JSON), fusion test against the current frame.
- **Statistics**: summary cards, cycles by macro, recent sessions.
- **Settings**: theme, hotkeys, automation, safety, logging, backups, diagnostic console.

Themes: Navy, Midnight, Graphite (all dark) and Light, defined in `app/villadion-desktop/src/theme.rs`.
