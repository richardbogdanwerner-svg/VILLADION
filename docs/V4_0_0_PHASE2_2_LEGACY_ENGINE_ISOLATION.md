# VILLADION 4.0.0 Phase 2.2 - Legacy Engine Isolation

## Purpose

This document records the isolation boundary between the native Macro Studio 2.0
engine and the legacy `villadion-custom-macro` prototype.

The native engine is the only execution engine used by the desktop Macro Studio
page. The legacy crate remains in the workspace for schema compatibility and
reference only.

## Boundary

- Native execution lives in `crates/macro-engine`, `crates/macro-compiler`,
  `crates/macro-studio`, and `crates/automation-controller`.
- Legacy custom-macro execution lives only in `crates/custom-macro`.
- No production crate depends on `villadion-custom-macro`. The desktop app does
  not import it for the studio page.
- Legacy macros use the separate `villadion-custom-macro/v1` schema and the
  separate `custom-macros` storage directory.
- Legacy Python code remains in `legacy-python/` and is not built or executed.

## Legacy Runner Status

The legacy runner is intentionally bounded and honest:

- It implements only `Wait` and `LogMessage`.
- Every other action returns an explicit `Unsupported action '<kind>' at
  position N` failure.
- Unsupported actions are not counted as executed.
- It has its own attempt, success, failure, skip, and cancellation accounting.

The legacy runner is not connected to native node tracking, detection, color
tracking, statistics, recovery, pause/resume, or the native event bus.

## Compatibility

- Legacy macro JSON files can still be imported and validated.
- Legacy storage and history files remain readable.
- Native studio workflows use a separate schema and do not overwrite legacy
  files.

## Removal Plan

The legacy crate can be removed later without changing the native engine:

1. Remove `crates/custom-macro` from the workspace.
2. Remove legacy import and storage compatibility code only after the target
   users no longer need `villadion-custom-macro/v1`.
3. Keep `legacy-python/` as reference until a native Windows run is confirmed.

## Verification

- `cargo build --workspace` builds the legacy crate, but no production crate
  depends on it.
- `cargo test --workspace` covers the legacy runner separately.
- Native studio workflows run through `MacroEngine` and `AutomationController`.
