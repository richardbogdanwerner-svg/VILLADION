# Release notes

## 3.0.0 — VILLADION REBORN (Rust rewrite)

Complete native Rust rewrite of VILLADION as a Cargo workspace. No Python runtime, no OpenCV bindings.

### New

- Cargo workspace (12 library crates + `villadion` desktop binary + test package).
- egui/eframe desktop UI with six pages: Dashboard, Fishing Macro, Macro Editor, Image Recognition, Statistics, Settings, plus the diagnostic console.
- Macro engine worker thread with states IDLE, INITIALIZING, RUNNING, PAUSED, STOPPING, STOPPED, ERROR; start countdown, input rate limit, cycle limit, pause releasing held inputs, emergency stop.
- Macro actions: key tap/hold, wait, mouse click, repeat, image condition, stop, detect color, wait for color appear/disappear, check detection status, wait for tracking id.
- Pure-Rust vision: NCC template matching, pixel target, pixel buffers, capture pipeline with stale-frame rejection.
- Colour tracking: HSV profiles with wrap-around hue intervals, morphology, connected components, persistent tracker ids, profile store with corrupt-file recovery.
- Detection fusion: template + colour + tracker with confidence weights, consistency check and temporal confirmation/loss hysteresis.
- Settings with sanitizer and notes, backup bundles (keep 10), validated restore.
- Monitoring: metrics hub and persisted statistics with corrupt-file recovery.
- Diagnostics: log ring buffer, redaction, rotating file logging, export.
- Windows platform crate: GDI capture, `keybd_event`/`mouse_event` input, `RegisterHotKey` hotkeys, foreground window focus validator.
- Macro JSON schema `villadion-macro/v1`, backward compatible with legacy 1.0 macros.
- Integration, regression and performance smoke tests.

### Changed

- Original Python implementation moved to `legacy-python/` for reference only.
- Data folder layout matches the previous version (`settings.json`, `stats.json`, `macros/`, `templates/`, `color_profiles/`, `backups/`, `logs/`).

### Known limits

See `docs/known-limitations.md`. Windows capture/input/hotkeys and the GUI were not executed in the Linux build environment.
