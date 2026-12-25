# VILLADION REBORN

<img src="https://raw.githubusercontent.com/richardbogdanwerner-svg/VILLADION/feature/villadion-rust-rewrite/assets/villadion_icon_256.png" alt="VILLADION icon" width="72" align="right">

**Publisher:** VILLADION  
**Version:** 4.0.0  
**Language:** Rust (Cargo workspace)  
**UI:** egui / eframe 0.31 (native desktop window)  
**Platform:** Windows 10/11 (x86_64) is the target for screen capture, input and global hotkeys. Linux builds run the UI and all offline features; capture, input and hotkeys return explicit "unsupported" errors there.

VILLADION REBORN is a complete native Rust rewrite of the VILLADION desktop app for configurable Roblox Fisch automation. It replaces the Python/PySide6/PyAutoGUI/OpenCV implementation with a Cargo workspace of 16 library crates, one desktop binary and one integration-test package. No Python runtime is needed to build or run it.

> **Use automation only where it is allowed.** VILLADION sends normal keyboard and mouse input. It does not read or change game memory, does not touch Roblox accounts, credentials or payment systems, and does not bypass anti-cheat. Third-party macros can conflict with Roblox or Fisch rules. You are responsible for how you use it.

The starter keys (`1` for cast and `1` for reel) and delays are examples. Change them on the **Fishing Macro** page or in the **Macro Editor** to match your setup and the current game controls.

---

## Features

| Area | What you get |
| --- | --- |
| **Dashboard** | Macro state (IDLE, STARTING, RUNNING, PAUSING, PAUSED, STOPPING, COMPLETED, STOPPED, CANCELLED, FAILED, EMERGENCY_STOPPED), active macro, quick controls (Start, Pause/Resume, Stop, Emergency stop), reliability monitor (action timing, missed deadlines, cancellation) and the execution log. |
| **Fishing Macro** | Configurable cast key, reel key, cast wait, reel hold, recover delay, random ranges, repeat count and an optional bite-alert template. Generates a real macro from the recipe and runs it. |
| **Macro Editor** | Create, edit, duplicate, delete, import and export macros. Actions: keyboard (tap or hold), wait, mouse click, repeat, image condition, stop, detect color, wait for color to appear/disappear, check detection status, wait for tracking id. JSON mode for direct editing. |
| **Macro Studio 2.0** | Visual workflow editor with Start, Keyboard, Mouse, Wait, Repeat, Condition, Branch, Image Detection, Color Detection, Recovery and Stop nodes. Canvas with grid, pan, zoom, minimap, multi-selection and typed connections; inspector, palette, undo/redo, copy/paste/duplicate, groups, search and validation; project save/load/import/export; compile and run preview on the native engine with current-node highlight, failure category and failed-node display. |
| **Image Recognition** | Live preview in three modes (original screenshot, colour mask, detection overlay with tracking ids), eyedropper to pick a colour from the frame, template library (PNG/JPEG/BMP), colour profiles with HSV intervals and create/edit/duplicate/delete/import/export JSON, fusion of template + colour results, live test against the current frame, colour tracking with persistent ids. No fixed screen coordinates. |
| **Statistics** | Total cycles, today, sessions, total runtime, cycles by macro and recent sessions, persisted to `stats.json`. |
| **Settings** | Hotkeys, input and cycle rate limits, detection intervals, start countdown, focus guard, theme (Navy, Midnight, Graphite), logging options, backup/restore, export diagnostic logs and the diagnostic console. |
| **Safety** | Explicit start only (no global start hotkey), start countdown, pause releases held inputs, focus-loss auto-pause, emergency-stop hotkey, input fail-safe backend, execution log and rotating log file. |

---

## Build and run

Requirements: Rust 1.80 or newer with Cargo. No Python and no OpenCV libraries are needed. On Linux, the desktop binary also needs the standard X11/Wayland development libraries used by `eframe`/`winit` (for example `libxkbcommon`, `libwayland-dev`, `libx11-dev`).

```sh
cargo check --workspace
cargo test --workspace
cargo build --release --workspace
```

The release binary is `target/release/villadion` (`villadion.exe` on Windows).

### Verification status for 4.0.0

`cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` and `cargo test --workspace` (164 tests) pass on the Linux VM used for development. The GUI, including the new Macro Studio, was not opened because the VM has no display. A native Windows build, Windows capture/input/hotkeys and an installer were not verified here.

Set `VILLADION_DATA_DIR` to use a custom data folder, or place an empty `portable.flag` file next to the executable to store data in `VILLADIONData/` beside it.

### Windows build

The Windows implementation is behind `#[cfg(windows)]` in `crates/platform-windows`. On Windows it uses GDI (`BitBlt`/`GetDIBits`) for capture, `keybd_event`/`mouse_event` for input and `RegisterHotKey` for global hotkeys. Cross-checking the whole workspace for `x86_64-pc-windows-msvc` with `cargo check` passes on Linux; a native Windows build and run must be done on Windows.

---

## Workspace layout

```
Cargo.toml                     workspace manifest (version 4.0.0)
crates/
  villadion-core               errors, geometry, frames, atomic JSON I/O, paths, time
  configuration                settings model + sanitizer, backups, ConfigManager
  vision-engine                pure-Rust template matching (NCC), pixel target, capture pipeline
  color-tracking               HSV profiles, segmentation, blob components, tracker, profile store
  detection-fusion             template + colour + tracker fusion with temporal hysteresis
  macro-engine                 macro model, JSON schema, repository, compiled-plan worker-thread engine
  macro-studio                 workflow graph model, validation, editor state, project store
  macro-compiler               workflow graph to validated engine plan compiler
  events                       bounded event bus used by the engine
  custom-macro                 legacy custom-macro prototype with bounded honest runner (22 implemented actions, 21 explicit unsupported)
  input-manager                input backend trait, recording/failing backends, rate limiting
  hotkey-manager               hotkey actions, registry, local test listener
  monitoring                   metrics hub, run history, statistics store
  diagnostics                  log ring buffer, redaction, rotating file, tracing wiring
  automation-controller        wiring of all subsystems, lifecycle, hotkey handling, backups
  platform-windows             Windows capture/input/hotkeys (cfg(windows)) + explicit fallback
app/villadion-desktop          egui desktop app: Dashboard, Fishing Macro, Macro Editor,
                               Macro Studio 2.0, Image Recognition, Statistics, Settings,
                               diagnostics
tests                          integration, regression and performance tests
examples/                      legacy-compatible macro JSON examples
legacy-python/                 original Python implementation, kept for reference only
docs/                          architecture, configuration, testing, release, limitations, QA
```

See [docs/architecture.md](docs/architecture.md) for the crate dependency graph, threads and data flow.

---

## Data folder

Default: `%APPDATA%\VILLADION` on Windows, `$XDG_DATA_HOME/VILLADION` (or `~/.local/share/VILLADION`) on Linux, `~/Library/Application Support/VILLADION` on macOS.

```
settings.json          validated settings (schema version 1)
stats.json             run history and summary
macros/                one JSON file per macro
workflows/             one JSON workflow project per file (Macro Studio 2.0)
custom-macros/         legacy custom-macro files
templates/             template images for matching
color_profiles/        one JSON file per colour profile
backups/               backup bundles (keep last 10)
logs/                  rotating log files
```

Corrupt JSON files are renamed to `*.json.corrupt` and replaced with defaults or skipped, never silently deleted. See [docs/configuration.md](docs/configuration.md) for every setting and file format.

---

## Documentation

- [Architecture](docs/architecture.md)
- [4.0.0 Phase 0 audit](docs/V4_0_0_PHASE0_AUDIT.md)
- [4.0.0 native macro engine](docs/V4_0_0_MACRO_ENGINE.md)
- [4.0.0 Macro Studio 2.0](docs/V4_0_0_MACRO_STUDIO.md)
- [Macro execution and reliability](docs/macro-execution.md)
- [Color tracking and profile guide](docs/color-tracking.md)
- [Configuration reference](docs/configuration.md)
- [V3 QA report](VILLADION_V3_QA_REPORT.md)
- [Testing](docs/testing.md)
- [Troubleshooting](docs/troubleshooting.md)
- [Release and build](docs/release.md)
- [Known limitations](docs/known-limitations.md)
- [QA: verified vs unverified](docs/qa-verified-vs-unverified.md)
- [Migration status](MIGRATION_STATUS.md)
- [Legacy Python implementation](legacy-python/README.md)
