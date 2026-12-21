# QA report: verified vs unverified

Environment: Ubuntu 24.04 (headless), 2 cores, 4 GB RAM, rustc/cargo 1.100.1, branch `feature/villadion-macro-reliability`. This file covers the initial Rust rewrite; the V3 update is in `VILLADION_V3_QA_REPORT.md`.

## Verified by running commands

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | Pass (exit 0) |
| Lint | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | Pass (exit 0), after fixing the warnings found on the first runs |
| Compile (Linux) | `cargo check --workspace` | Pass (exit 0) |
| Tests | `cargo test --workspace` | Pass (exit 0); 107 tests in the first rewrite, 108 after the V3 update (see V3 QA report) |
| Windows type-check | `cargo check --workspace --target x86_64-pc-windows-msvc` | Pass (exit 0); type-check only, no linking |
| Release build | `cargo build --release --workspace` | Pass (exit 0, 4m 28s); `target/release/villadion` 8.8 MB |
| Release binary start | `./target/release/villadion` (no display) | Exits with `UI error: winit EventLoopError: ... neither WAYLAND_DISPLAY nor WAYLAND_SOCKET nor DISPLAY is set` — expected in the headless VM |

Test results from the last `cargo test --workspace` run (all ok, 0 failed):

- `villadion-core`: 7
- `villadion-configuration`: 7
- `villadion-color-tracking`: 20
- `villadion-vision-engine`: 9
- `villadion-detection-fusion`: 4
- `villadion-macro-engine`: 14
- `villadion-input-manager`: 4
- `villadion-hotkey-manager`: 3
- `villadion-monitoring`: 3
- `villadion-diagnostics`: 3
- `villadion-platform-windows`: 2
- `villadion-automation-controller`: 0 (covered by integration tests)
- `villadion-desktop`: 0 unit tests (binary)
- `villadion-workspace-tests` lib: 0 (helpers)

Total: 107 tests, all ok.

## Not verified (not run here)

| Item | Why | What would verify it |
| --- | --- | --- |
| egui window opens, renders and responds | Headless VM has no display/OpenGL; running the binary exits with a winit error before opening a window | Run `target/release/villadion` on a desktop session and click through the six pages |
| Windows GDI screen capture correctness | Linux VM; Windows path only type-checked | Run on Windows 10/11, compare preview with the screen |
| Windows input delivery (`keybd_event`/`mouse_event`) | Same | Run a macro against a test window on Windows |
| Windows global hotkeys (`RegisterHotKey`) | Same | Press F8/F9/F10 on Windows |
| Focus-loss auto-pause at runtime | Desktop binary wires `AlwaysFocused` (see known limitations) | Wire `WindowsFocusValidator` and test on Windows |
| Real performance vs legacy Python or on Windows hardware | No Windows machine; only smoke bounds on this VM | Run performance_smoke in `--release` on target hardware |
| Windows release `.exe` link | No Windows linker/MSVC SDK in VM | `cargo build --release --workspace` on Windows |

## Blocked

- **GitHub push:** the first push needed a project secret (`TOKEN`). It was later pushed and verified on `migration/villadion-reborn` @ `d35a943`. V3 push status is in `VILLADION_V3_QA_REPORT.md`.

## Notes on honesty

- No test result in this report is estimated. Every "Pass" above came from the command exit status in this session.
- The legacy Python code was not executed here and is not part of the Rust runtime.
- Clippy warnings were fixed by changing code, not by adding `#[allow]` attributes or disabling lints.
