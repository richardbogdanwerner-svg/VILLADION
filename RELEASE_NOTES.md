# Release notes

## 4.0.0 — THE RUST REBIRTH (Phases 0–3)

- Phase 0: repository and architecture audit in `docs/V4_0_0_PHASE0_AUDIT.md`.
- Phase 1: workspace version 4.0.0, bounded `villadion-events` event bus,
  shared `StorageLayout` (settings, stats, macros, templates, profiles,
  custom-macros, workflows, backups, logs) and release consistency tests.
- Phase 2: compiled-plan macro engine. Explicit jump targets, validated plans,
  new `STOPPED` and `CANCELLED` states, honest accounting
  (attempted/completed/failed/skipped/cancelled), stable failure categories,
  bounded recovery with retry records, explicit unsupported-action errors,
  bounded worker command channel, node-aware events, mouse move before
  click-on-detection, and an honest limited runner in the legacy custom-macro
  prototype. See `docs/V4_0_0_MACRO_ENGINE.md`.
- Phase 3: Macro Studio 2.0. New `villadion-macro-studio` and
  `villadion-macro-compiler` crates and a rebuilt studio page with the 11
  workflow node types, canvas, connections, inspector, palette, undo/redo,
  copy/paste/duplicate, groups, search, validation, project storage and
  execution preview on the native engine. See `docs/V4_0_0_MACRO_STUDIO.md`.
- Checks on Linux (rustc 1.100.1): `cargo test --workspace` passed 164 tests,
  0 failed; `cargo clippy --workspace --all-targets --all-features -- -D
  warnings` passed; `cargo fmt --all` applied.
- Phase 2.1: repaired the legacy custom-macro execution runner: 22 real
  actions, explicit unsupported errors for 21 unconnected vision/statistics
  actions, bounded timeouts, cancellation with worker join, loop limits, and
  attempt/success/fail/skip/cancel accounting. See
  `docs/V4_0_0_PHASE2_1_CUSTOM_MACRO_ENGINE.md`.
- Not verified: GUI was not opened (headless VM); Windows build, native
  Windows input/capture/hotkeys and an installer were not verified.

## 3.1.0

- Added custom macro studio prototype.
- Added statistics analysis.

## 3.0.0

- Reworked macro model.
- Added live metrics page.
- Added statistics pages.
