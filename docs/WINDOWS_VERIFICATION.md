# Windows Verification Readiness

This checklist prepares the VILLADION Rust rewrite for verification on a real
Windows machine. It does not claim that any Windows behavior has been verified.

## Prerequisites

- Windows 10 or Windows 11.
- Rust stable toolchain.
- MSVC build tools and Windows SDK.
- A display session for the desktop UI.

## Build Commands

Run these commands in the repository root:

```bat
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo build --release --workspace
```

Expected result: all commands exit with status 0.

## Manual Application Checks

- Start `target\release\villadion.exe`.
- Open each desktop page.
- Create, edit, validate, compile, and run a Macro Studio workflow.
- Confirm node highlighting and failed-node highlighting.
- Confirm pause, resume, stop, and emergency stop behavior.
- Confirm held keys and mouse buttons are released after stop or failure.
- Confirm global hotkeys F8, F9, and F10 work on Windows.
- Confirm screen capture preview matches the real screen.
- Run a macro that sends keyboard and mouse input to a test window.
- Confirm focus-loss handling behaves as documented.

## Performance Checks

- Run `cargo test --workspace --release` on the target hardware.
- Run `performance_smoke` in release mode.
- Record idle CPU, active CPU, RAM, and long-session stability.
- Compare detection FPS with the legacy Python/OpenCV implementation if needed.

## Evidence To Collect

- Command exit statuses and test counts.
- Build time and binary size.
- Screenshots of the running desktop UI.
- Notes for any Windows-only failure or limitation.

## Exit Criteria

The Windows verification stage is complete when:

- All build, lint, format, and test commands pass on Windows.
- The desktop application opens and all pages are usable.
- Input, capture, hotkey, and focus handling pass manual checks.
- Any remaining limitation is documented in `docs/known-limitations.md`.
