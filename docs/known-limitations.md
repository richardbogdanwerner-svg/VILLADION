# Known limitations

1. **Windows-only platform features.** Screen capture (GDI), input simulation (`keybd_event`/`mouse_event`) and global hotkeys (`RegisterHotKey`) are implemented only for Windows. On Linux and macOS the same functions return explicit `Unsupported` errors. The UI and offline features work on Linux.
2. **No Windows runtime verification in this workspace session.** The VM is Linux and headless. The Windows code compiles under `cargo check --target x86_64-pc-windows-msvc`, but real capture pixels, input delivery and hotkey registration were not executed.
3. **No GUI visual verification.** The egui window could not be opened in the headless VM (no display/OpenGL). Layout, spacing and interaction were checked by code and compile only, not by viewing the rendered pages. Screenshots in `docs/screenshots/` are from the legacy PySide6 app.
4. **No OpenCV.** Template matching uses a pure-Rust normalized cross-correlation implementation (PNG/JPEG/BMP via the `image` crate). It does not implement all OpenCV matchers (no multi-scale pyramid, no rotation invariance) and is slower than optimized C++ OpenCV for large templates. Flat single-colour templates are rejected because NCC variance is zero; use colour profiles for those.
5. **Focus validation.** The desktop binary currently wires `AlwaysFocused` as the focus validator, so focus-loss auto-pause never triggers at runtime even though the setting and the text-based `WindowsFocusValidator` exist. Enabling the Windows validator is a small change in `app/villadion-desktop/src/main.rs`.
6. **Installer.** No new Windows installer or PyInstaller-style single-file packaging is produced. Only the Cargo release binary is built.
7. **Legacy Python kept.** `legacy-python/` stays in the repository as reference. It is not built, imported or executed by the Rust code.
8. **Performance figures.** Only smoke timings on this Linux VM exist. No benchmark against the legacy Python/OpenCV implementation was run.
9. **Automated UI tests.** There are no end-to-end UI tests that drive the egui window.
10. **Colour detection tuning.** Default HSV intervals cover common colours; complex scenes may need custom intervals and thresholds in the profile editor.
11. **Documentation screenshots.** They show the legacy app, not the egui UI.
