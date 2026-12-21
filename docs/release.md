# Release and build

## Toolchain

- Rust 1.80 or newer (developed and checked with rustc/cargo 1.100.1).
- Components: `rustfmt`, `clippy` (`rustup component add rustfmt clippy`).
- Workspace version: `3.0.0` in the root `Cargo.toml` (`[workspace.package]`); crates inherit it.

## Release profile

Root `Cargo.toml`:

```toml
[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "abort"
strip = true
```

## Build commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo build --release --workspace
```

Artifacts:

- `target/release/villadion` on Linux
- `target/release/villadion.exe` on Windows

The binary is self-contained. Runtime data goes to the user data folder (see [configuration.md](configuration.md)), not next to the binary, unless `portable.flag` exists or `VILLADION_DATA_DIR` is set.

## Windows build

On a Windows machine with the MSVC toolchain (Visual Studio Build Tools, Windows SDK) and Rust installed:

```powershell
cargo test --workspace
cargo build --release --workspace
```

That produces the real Windows executable with GDI capture, `keybd_event`/`mouse_event` input and `RegisterHotKey` hotkeys enabled by `#[cfg(windows)]`.

Cross-check without a Windows machine:

```sh
rustup target add x86_64-pc-windows-msvc
cargo check --workspace --target x86_64-pc-windows-msvc
```

This type-checks the Windows code paths, including `platform-windows`, but does not link an `.exe`.

## Versioning

- App and workspace version: `3.0.0`.
- Settings schema: `version: 1`.
- Macro schema string: `villadion-macro/v1`.

Update the version in the root `Cargo.toml` (`[workspace.package]`) and note the change in `RELEASE_NOTES.md`.

## Packaging notes

No installer is built by the Cargo workspace. The legacy Inno Setup script remains in `legacy-python/installer/` for reference only. If you need an installer, package the release binary together with `assets/villadion_icon_256.png` (icon) in your preferred tool.

New installer files:

- `installer/villadion_installer.iss`: Inno Setup 6 script for the Rust release binary.
- `build_installer.bat`: builds the release binary and the installer on Windows.
- `.github/workflows/windows-installer.yml`: builds the installer in GitHub Actions.

To build locally on Windows:

```powershell
.\build_installer.bat
```

To build in GitHub Actions, open the repository, go to **Actions**, select **Windows installer**, and run it manually. Download `villadion-installer` from the run artifacts.
