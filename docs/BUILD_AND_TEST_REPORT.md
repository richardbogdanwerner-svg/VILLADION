# Historical Build and Test Report — VILLADION 1.0.0

> **Historical record:** This report documents the 1.0.0 build only. It is not evidence that VILLADION 3.0.0 has been built or tested.


**Report date:** December 21, 2026  
**Build target:** Windows 10 / Windows 11, 64-bit  
**Build environment used for this report:** Linux sandbox (headless), Python 3.12, PySide6 offscreen  
**Publisher:** VILLADION

## 1. Build status

| Deliverable | Status | Notes |
| --- | --- | --- |
| `dist\VILLADION\VILLADION.exe` | **Not built** | Windows-only PyInstaller output. This sandbox is Linux. |
| `dist\VILLADION\_internal\` | **Not built** | Produced together with the executable on Windows. |
| `dist\VILLADION\assets\` | **Not built** | Copied from `assets\` by `build\build_exe.bat` after PyInstaller runs. |
| `dist\VILLADION_Setup_x64.exe` | **Not built** | Windows-only Inno Setup output. Inno Setup is not available in this sandbox. |
| `villadion.spec` | Ready | One-folder PyInstaller spec with icon, version metadata and assets. |
| `build\build_exe.bat` | Ready | Not executed here. Static checks passed. Needs Windows. |
| `build\build_installer.bat` | Ready | Not executed here. Static checks passed. Needs Windows. |
| `build\clean.bat` | Ready | Not executed here. Static checks passed. Needs Windows. |
| `build_windows.bat` | Ready | One-step clean build wrapper. Not executed here. |
| `installer\villadion_installer.iss` | Ready | Not compiled here because Inno Setup is unavailable. Static checks passed. |
| `assets\app.ico` | Verified | Multi-resolution ICO with 7 sizes. |
| Installer artwork | Verified | Two RGB BMP files at 2x size. |
| `assets\version_info.txt` | Verified | VILLADION company, product, description, version, copyright and `VILLADION.exe` name. |
| `README.md`, `RELEASE_NOTES.md` | Verified | Updated for the new package and installer. |

**Important:** No Windows `.exe` or setup file exists in this workspace. The complete pipeline is prepared and must be run on a Windows 10/11 64-bit machine.

## 2. What was verified in this environment

### 2.1 Source and tests

| Check | Result |
| --- | --- |
| `python -m compileall` for `main.py`, packages, `tests`, `tools` | Exit code 0 |
| `python -m py_compile villadion.spec tools/generate_brand_assets.py` | Exit code 0 |
| `python -m unittest tests.test_core` | 44 tests passed |
| `python -m unittest tests.test_ui_smoke` | 7 tests passed (Qt offscreen) |
| `main.main([])` offscreen startup and quit | Exit code 0 |

The tests cover settings repair, macro validation, the macro library, backup and restore, legacy schema import, legacy data-folder migration, statistics, OpenCV template matching, engine pause and stop behavior, all six pages, the macro editor, settings save and reload, and a live image detection test with a synthetic screen. Global hotkey registration is replaced with a stub in tests. No real keyboard or mouse input is sent.

### 2.2 Startup metadata

A real startup through `main.py` was checked with the legacy environment variable set:

- Window title: `VILLADION`
- Application name and display name: `VILLADION`
- Organization name: `VILLADION`
- Application version: `1.0.0`
- Data folder used from the override
- Log file: `logs/villadion.log`
- Backups: `backups/villadion_launch_*.zip` and `backups/villadion_exit_*.zip`
- Log entries start with `VILLADION 1.0.0 starting`

### 2.3 Assets

`tools/generate_brand_assets.py` ran successfully and wrote:

| File | Result |
| --- | --- |
| `assets\app.ico` | Valid ICO container, 7 frames: 16, 24, 32, 48, 64, 128, 256 px |
| `assets\villadion.ico` | Identical copy kept for older references |
| `assets\villadion_icon_256.png` | 256 x 256 PNG |
| `assets\installer_wizard.bmp` | 328 x 628 RGB BMP (2x of 164:314) |
| `assets\installer_wizard_small.bmp` | 110 x 110 RGB BMP (2x of 55 x 55) |

The icon and installer artwork were viewed and match the dark navy and cyan VILLADION identity.

### 2.4 Installer script static checks

`installer\villadion_installer.iss` passed these checks:

- Stable application ID defined once and used as `AppId`.
- Application name `VILLADION`, version `1.0.0`, publisher `VILLADION`.
- `DefaultDirName={autopf}\VILLADION`.
- `DefaultGroupName` and Start Menu folder `VILLADION`.
- Desktop shortcut `VILLADION` tied to optional `desktopicon` task, selected by default.
- Start Menu shortcuts for VILLADION and the uninstaller.
- Finish-screen run entry `Launch VILLADION`.
- Source files copied from `..\dist\VILLADION\*` with subdirectories.
- Icon and both installer artwork files referenced and present.
- `Uninstallable=yes` and `CreateUninstallRegKey=yes`.
- Welcome page and directory page enabled.
- No `LicenseFile` entry because no license file is included.
- No `[UninstallDelete]` section and no other step that removes `%APPDATA%\VILLADION`.
- `[InstallDelete]` only removes old bundled `_internal` and `assets` folders inside the install directory on upgrade.
- File uses CRLF line endings.

The script was **not** compiled with Inno Setup in this environment.

### 2.5 Batch script checks

`build\build_exe.bat`, `build\build_installer.bat`, `build\clean.bat`, `build_windows.bat`, `build_installer.bat` and `run_windows.bat` were checked:

- CRLF line endings on every file.
- Every `goto` target used by a script exists.
- Scripts change to the project root with `cd /d "%~dp0.."`.
- `build_exe.bat` checks Python 3.11+, `.venv`, `requirements-build.txt`, PyInstaller, runtime imports, spec and required assets.
- `build_installer.bat` checks the built application folder, assets and `ISCC.exe`, then checks the final setup file.
- `clean.bat` removes only `.build`, `dist` and `__pycache__`, and stops if a folder cannot be removed.
- All scripts return a non-zero exit code and print an error on failure.

The scripts were **not** executed because this sandbox is Linux.

### 2.6 PyInstaller check on Linux

PyInstaller 6.22.3 was installed into the sandbox and the spec was tried with temporary output paths outside the workspace. The trial stopped before building because this sandbox Python does not include the shared library `libpython3.12.so.1.0`. No project error was reported in the spec. This was **not** a Windows build and produced no output in `dist\`.

## 3. What must be verified on Windows

Run these steps on a Windows 10 or Windows 11 64-bit machine. Use a clean virtual machine or test user account for the installation checks.

### 3.1 Build

1. Install 64-bit Python 3.11 or newer.
2. Install Inno Setup 6.3 or newer from <https://jrsoftware.org/isdl.php>.
3. Open a terminal in the project folder.
4. Run:

   ```bat
   build_windows.bat
   ```

5. Confirm both files exist:

   ```text
   dist\VILLADION\VILLADION.exe
   dist\VILLADION\_internal\
   dist\VILLADION\assets\
   dist\VILLADION_Setup_x64.exe
   ```

6. Confirm `dist\VILLADION\_internal\` contains PySide6 Qt platform plugins and OpenCV files. Confirm `dist\VILLADION\assets\app.ico` exists.

### 3.2 Packaged executable

Run `dist\VILLADION\VILLADION.exe` from a folder outside the project and with no Python in `PATH`, or on a clean Windows test machine. Check:

- [ ] The window opens with the VILLADION title and V icon.
- [ ] Dashboard, Fishing Macro, Macro Editor, Image Recognition, Statistics and Settings open and work.
- [ ] The data folder `%APPDATA%\VILLADION` is created. No settings are written inside `Program Files` or the application folder.
- [ ] A macro can be created or edited, saved, closed and loaded again after a restart.
- [ ] Settings such as theme and start countdown persist after a restart.
- [ ] Import a template image and run a live image test. OpenCV image recognition works in the packaged app.
- [ ] Logs are written to `%APPDATA%\VILLADION\logs\villadion.log` and backups to `%APPDATA%\VILLADION\backups\`.
- [ ] File Properties on `VILLADION.exe` shows product name `VILLADION`, company `VILLADION`, version `1.0.0` and the V icon.
- [ ] A short test macro runs with real input, and the emergency stop key works.

### 3.3 Installer on a clean machine

- [ ] `VILLADION_Setup_x64.exe` opens with the VILLADION artwork, Welcome page and folder selection page.
- [ ] No license page is shown.
- [ ] Default folder is `C:\Program Files\VILLADION` (`{autopf}\VILLADION`). Another folder can be selected.
- [ ] Installation progress page appears, then the Finish page with a **Launch VILLADION** checkbox.
- [ ] The checkbox starts the installed `VILLADION.exe`.
- [ ] The desktop shortcut `VILLADION` is created when **Additional icons** stays selected, and is skipped when it is cleared.
- [ ] Start Menu folder `VILLADION` contains VILLADION and Uninstall VILLADION.
- [ ] Start Menu and desktop shortcuts launch the app and show the V icon.
- [ ] Windows **Installed apps** shows `VILLADION`, version `1.0.0`, publisher `VILLADION`, the V icon and an uninstall entry.
- [ ] File Properties on `VILLADION_Setup_x64.exe` shows the VILLADION publisher and product metadata.

### 3.4 Upgrade and data preservation

- [ ] Use the installed app to create a macro, change a setting, import a template and run a short session, so `%APPDATA%\VILLADION` has `settings.json`, `stats.json`, `macros\`, `templates\` and `backups\`.
- [ ] Run `VILLADION_Setup_x64.exe` again, or a build with a higher version number.
- [ ] The installer detects the existing installation and offers the same folder. No second `VILLADION` entry appears in **Installed apps**.
- [ ] After the upgrade, the macro, setting, template, statistics and backups are still present.
- [ ] The version shown in **Installed apps** and in the executable properties is updated.
- [ ] Optional: add a dummy file inside `{app}\_internal`, run an upgrade, and confirm the old `_internal` folder was replaced.

### 3.5 Migration from the earlier FISCH MACRO build

- [ ] On a test account, create a sample old data folder at `%APPDATA%\FischMacro` with a `settings.json`, one macro and one backup. Do not create `%APPDATA%\VILLADION`.
- [ ] Start the installed VILLADION app.
- [ ] Confirm `%APPDATA%\VILLADION` now contains a copy of the old data.
- [ ] Confirm `%APPDATA%\FischMacro` is still present and unchanged.
- [ ] Confirm the old macro appears in the Macro Editor and the old backup is listed when restoring.
- [ ] Run the app a second time and confirm existing new data is not overwritten.

### 3.6 Uninstall

- [ ] Uninstall from **Installed apps** or from Start Menu.
- [ ] Program files under `C:\Program Files\VILLADION` and the shortcuts are removed.
- [ ] `%APPDATA%\VILLADION` still contains settings, macros, statistics, logs and backups.
- [ ] Reinstall: the user data is picked up again.

## 4. Known limits of this report

- Windows executable build, installer compilation, installation, upgrades, shortcuts and uninstaller were **not** tested here.
- Real PyAutoGUI keyboard and mouse input, global hotkeys and the Windows focus guard were not tested here.
- The executable and installer are unsigned. Windows SmartScreen may show a warning. Code signing requires a certificate and is not configured.
- No license file is bundled, so the installer intentionally has no license page.
- There is no automatic updater. Upgrades are installed by running a newer `VILLADION_Setup_x64.exe`.
