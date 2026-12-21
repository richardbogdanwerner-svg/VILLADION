# VILLADION 1.0.0 — Release Notes

**Release date:** December 21, 2026  
**Publisher:** VILLADION  
**Platform:** Windows 10 and Windows 11, 64-bit  
**Installer:** `VILLADION_Setup_x64.exe`  
**Application:** `VILLADION.exe`

## Overview

VILLADION is a premium, local-only gaming automation utility for Roblox Fisch. It combines a dark navy interface, cyan accents, configurable keyboard, mouse and delay actions, OpenCV screen matching, a macro editor, statistics and safety controls in one Windows desktop application.

Version 1.0.0 introduces the VILLADION name and icon, a folder-based Windows package, and a branded Inno Setup installer. All features from the earlier build remain.

## Highlights

### Interface

- Dark navy theme with cyan accents and glass-style cards. Midnight Blue and Graphite Teal themes are also included.
- Six pages: **Dashboard**, **Fishing Macro**, **Macro Editor**, **Image Recognition**, **Statistics** and **Settings**.
- New VILLADION V-monogram icon in the title bar, sidebar, executable, shortcuts and installer.
- Minimalist typography and a consistent premium gaming utility look.

### Automation

- Configurable fishing workflow: cast key, reel key, bite wait, reel hold, recover delay, random ranges and repeat count.
- Macro actions: keyboard tap and hold, mouse click, wait, repeat next action, OpenCV image condition and stop.
- Macro library with create, edit, duplicate, delete, import and export.
- Global emergency stop (F8 by default), stop macro (F9), pause and resume (F10).
- Explicit start only. No global start hotkey.
- Start countdown, rate limits, fail-safe key release and pause on focus loss on Windows.

### Image recognition

- Template library with preview, confidence threshold, timeout and poll interval.
- Live detection test with optional screenshot preview.
- OpenCV template matching without fixed screen coordinates.
- Templates and cached resources are bundled in the installed application.

### Data and safety

- Settings, macros, templates, statistics, logs and backups are stored in `%APPDATA%\VILLADION`.
- Mutable user data is never stored inside `Program Files`.
- Configuration backup and restore, including a pre-restore backup.
- Rotating log file `villadion.log`.
- No access to Roblox accounts, credentials, memory or payment systems.

## Packaging and installer

- New one-folder application package:

  ```text
  dist\VILLADION\
  ├── VILLADION.exe
  ├── _internal\
  └── assets\
  ```

- New Inno Setup installer: `dist\VILLADION_Setup_x64.exe`.
- Default installation folder: `{autopf}\VILLADION`.
- Start Menu folder: `VILLADION`.
- Optional desktop shortcut: `VILLADION` (selected by default).
- Welcome, folder selection, progress and Finish pages.
- Launch VILLADION checkbox on the Finish screen.
- Uninstaller registered in Windows **Installed apps** and the Start Menu.
- Publisher, version, icon and file metadata set to VILLADION / 1.0.0.
- No license page, because no license file is included in this release.

## Upgrades and migration

- One stable application ID is used for all VILLADION releases. A newer installer upgrades the existing installation in place and keeps one uninstall entry.
- Old program libraries in `_internal` and `assets` are removed during an upgrade. New files replace them.
- User data stays in `%APPDATA%\VILLADION` during upgrades and after uninstall.
- Users of the earlier FISCH MACRO build keep their data:
  - On first launch, VILLADION copies the old data folder into the new VILLADION data folder.
  - The old folder stays unchanged as a fallback.
  - Existing macros load and are saved with the new schema.
  - Existing backups stay visible and can be restored.
- The old FISCH MACRO program files are not deleted by this installer. Remove them manually if they are no longer needed.

## Build scripts

- `build\clean.bat` removes temporary build folders safely.
- `build\build_exe.bat` checks dependencies and builds `dist\VILLADION`.
- `build\build_installer.bat` builds `dist\VILLADION_Setup_x64.exe`.
- `build_windows.bat` runs a clean full build in one step.

## Notes and limits

- The application and installer are unsigned. Windows SmartScreen may show a warning on first run.
- Windows 10/11 64-bit is required for the packaged build.
- Global hotkeys and the focus guard depend on a normal interactive Windows desktop.
- Automation must be used only where the game and platform rules allow it.

## Installation

Run `VILLADION_Setup_x64.exe`, choose a folder, and finish the wizard. For source runs and full build steps, see `README.md`.
