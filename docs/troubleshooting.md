# Troubleshooting

## The app does not start on Linux

`eframe` needs a display and OpenGL/EGL libraries. On a headless machine (for example a CI container or this VM) there is no display to open, and the binary cannot create a window. Run it on a desktop session with X11 or Wayland and the usual development libraries (`libx11-dev`, `libxkbcommon-dev`, `libwayland-dev`, Mesa/EGL).

If the controller fails at startup, the error names the failing subsystem (data folder, profile folder, logging). Check that the data folder is writable.

## Capture or input fails on Linux

Screen capture, simulated input and global hotkeys are Windows-only in VILLADION REBORN. On Linux these functions return explicit `Unsupported` errors instead of faking results. All offline features still work: macro library, profiles, templates, backups, statistics, log console.

## Hotkeys do not work

- Hotkeys need Windows (`RegisterHotKey`).
- Only `f1`–`f12`, `pause` and `scroll_lock` are allowed. Two actions cannot use the same key; the settings sanitizer replaces conflicts and logs a note.
- Another program may already own the key. Pick a different one in Settings.
- There is no start hotkey by design. Start from the UI.

## Macro goes to ERROR

The Dashboard log shows the engine message. Common causes:

- Missing template file (`image_condition` references a template not in `templates/`).
- Unknown colour profile name in `detect_color` or colour wait actions.
- Input backend failure while sending a key or click.
- Timeout branch set to stop.

Fix the macro in the editor, save, and start again. The engine returns to IDLE after ERROR.

## Macro stops when I switch windows

`pause_on_focus_loss` is enabled by default and checks for a window whose title contains `Roblox`. Clicking another window pauses the macro. Change `target_window_title` or disable the check in Settings.

## Detection is flaky

- Templates must have texture. A flat single-colour template has zero variance, so normalized cross-correlation is undefined; use colour profiles for flat elements.
- Raise or lower `threshold` (default 0.82); check the live test on the Image Recognition page.
- Frames older than `frame_max_age_ms` are rejected; if capture is slow, increase the capture rate or the limit.
- Fusion needs `confirm_frames` (default 2) consecutive matching frames before reporting a detection. For fast single-frame events, reduce it or use a direct colour wait action.
- Make sure the template was captured at the same display scale (DPI) as the game window.

## Settings or macros look reset

A corrupt JSON file is moved to `<file>.json.corrupt` and defaults are used. Look for that file in the data folder, fix it if you need its content, and restore via a backup from Settings. Automatic backups are in `backups/` (last 10 kept).

## Where are the logs

`logs/villadion.log` in the data folder, rotated at `max_file_mb` with `backup_count` files kept. The Settings page has **Export logs** (bundles recent log entries into a file) and the diagnostic console. Log lines redact values that look like tokens or secrets.

## Statistics are missing

`stats.json` holds completed runs only. Paused or stopped runs with no finished cycle may not add a record. If the file is corrupt it is moved aside to `stats.json.corrupt` and a new store starts.

## Build failures

- `cargo fmt` or `cargo clippy` missing: `rustup component add rustfmt clippy`.
- Linker errors for the desktop binary on Linux: install the X11/Wayland/EGL development packages.
- Windows cross-check needs the target: `rustup target add x86_64-pc-windows-msvc`, then `cargo check --workspace --target x86_64-pc-windows-msvc`. This only type-checks; it does not produce a Windows executable without a Windows linker.
- Release build uses thin LTO and `panic = "abort"`; it needs more RAM and time than the debug build.
