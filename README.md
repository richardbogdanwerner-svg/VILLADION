# VILLADION

<img src="assets/villadion_icon_256.png" alt="VILLADION icon" width="72" align="right">

**Publisher:** VILLADION  
**Version:** 3.0.0  
**Platform:** Windows 10/11 (64-bit recommended)

A lightweight, dark-themed Windows desktop app for configurable Roblox Fisch automation. VILLADION runs keyboard, mouse, delay and OpenCV image-check workflows. It uses PySide6 for the interface, PyAutoGUI for input, pynput for global hotkeys, OpenCV for template matching and plain JSON for every setting and macro.

![VILLADION dashboard](docs/screenshots/dashboard.png)

> **Use automation only where it is allowed.** VILLADION sends normal keyboard and mouse input. It does not read or change game memory, does not touch Roblox accounts, credentials or payment systems, and does not bypass anti-cheat. Third-party macros can conflict with Roblox or Fisch rules. You are responsible for how you use it.

The starter keys (`1` for cast and `1` for reel) and delays are examples. Change them on the **Fishing Macro** page or in the **Macro Editor** to match your setup and the current game controls.

---

## Features

| Area | What you get |
| --- | --- |
| **Dashboard** | Macro status, active macro, session duration, completed cycles, last execution status, live CPU and RAM figures, quick controls and the execution log. |
| **Fishing Macro** | Configurable cast key, reel key, bite wait, reel hold, recover delay, random ranges, fixed or unlimited repeat count, Start / Pause / Resume / Stop controls, a live cycle blueprint and safety status. |
| **Macro Editor** | Create, edit, duplicate, delete, import and export macros. Actions: keyboard input (tap or hold), mouse click, wait, repeat next action, conditional image detection and stop. |
| **Image Recognition** | Template library with preview, configurable confidence threshold, timeout and poll interval, optional screenshot preview and an asynchronous live test. No fixed screen coordinates are stored. |
| **Statistics** | Total cycles, today, sessions, total runtime, cycles by macro, a 14-day bar chart and the 25 most recent sessions. Data persists between launches. |
| **Settings** | Global hotkeys, input and cycle rate limits, start countdown, focus guard, themes, page transitions, startup behaviour, logging preferences and configuration backup, restore and folders. |
| **Safety** | Global emergency stop, explicit start only (no global start hotkey), start countdown, pause releases held keys, focus-loss auto-pause on Windows, PyAutoGUI fail-safe, execution log and rotating log file. |

### Screenshots

All screenshots in this README show the real application running with test data and a synthetic screen for the image test. They were rendered with Qt's offscreen platform in a Linux environment, so Windows may use a different system font.

| Fishing Macro (paused) | Macro Editor |
| --- | --- |
| ![Fishing Macro page](docs/screenshots/fishing_macro.png) | ![Macro Editor page](docs/screenshots/macro_editor.png) |

| Image Recognition live test | Statistics |
| --- | --- |
| ![Image Recognition page](docs/screenshots/image_recognition.png) | ![Statistics page](docs/screenshots/statistics.png) |

![Settings page](docs/screenshots/settings.png)

---

## Architecture

VILLADION keeps the interface, automation logic, image handling and configuration in separate packages. The engine has no Qt imports, so it can be tested on its own.

```text
.
├── main.py                     Entry point, logging setup, global error dialog
├── requirements.txt            Runtime dependencies
├── requirements-build.txt      Runtime dependencies + PyInstaller
├── villadion.spec              PyInstaller one-folder, windowed build
├── build/
│   ├── build_exe.bat           Check dependencies, build dist\VILLADION
│   ├── build_installer.bat     Build dist\VILLADION_Setup_x64.exe with Inno Setup
│   └── clean.bat               Remove .build, dist and __pycache__ safely
├── build_windows.bat           One-step clean build: clean + exe + installer
├── build_installer.bat         Wrapper for build\build_installer.bat
├── run_windows.bat             Create the venv, install and run on Windows
├── installer/
│   └── villadion_installer.iss Inno Setup script for VILLADION_Setup_x64.exe
├── assets/
│   ├── app.ico                 Multi-size application and installer icon
│   ├── villadion.ico           Copy of app.ico for older references
│   ├── villadion_icon_256.png  Large icon for documentation
│   ├── installer_wizard.bmp    Installer side artwork (328 x 628, 2x)
│   ├── installer_wizard_small.bmp  Installer header artwork (110 x 110, 2x)
│   └── version_info.txt        Windows version metadata for VILLADION.exe
├── tools/
│   └── generate_brand_assets.py  Rebuilds the icon and installer artwork
├── examples/
│   ├── cast_and_reel.json                Unlimited cast, wait, reel, wait example
│   └── wait_for_bite_alert.json          Image condition example
├── config/
│   ├── defaults.py             Defaults, ranges, sanitizers, starter macros
│   └── manager.py              settings.json, backup zip, safe restore
├── macro_engine/
│   ├── models.py               Macro/action validation, labels, JSON shape
│   ├── repository.py           Per-macro JSON files, seed, import, export
│   ├── engine.py               Worker thread, states, events, waits, rate limits
│   └── errors.py               Macro exceptions
├── automation/
│   ├── backend.py              PyAutoGUI input backend + recording backend
│   └── fishing.py              Builds the macro for the Fishing Macro page
├── image_detection/
│   └── detector.py             Template import, cache, screen capture, OpenCV match
├── analytics/
│   └── stats.py                Thread-safe cycle, session and daily statistics
├── ui/
│   ├── theme.py                Three dark palettes and the QSS stylesheet
│   ├── widgets.py              Glass cards, navigation buttons, toggles, hotkey input
│   ├── controller.py           Qt signal bridge around the engine
│   ├── dialogs.py              Action editor dialog and template import helper
│   ├── main_window.py          Sidebar, header, navigation, hotkeys, close handling
│   └── pages/                  Six pages, one module per sidebar entry
├── utils/
│   ├── paths.py                App data folder and version constants
│   ├── io.py                   Atomic JSON writes
│   ├── logging_setup.py        Rotating file log and console warnings
│   ├── hotkeys.py              pynput global hotkeys, allowed keys
│   ├── focus.py                Windows foreground-window guard
│   ├── ratelimit.py            Minimum gap between inputs
│   └── formatting.py           Time and text helpers
├── tests/
│   ├── test_core.py            44 tests for settings, macros, storage, stats, vision, engine
│   └── test_ui_smoke.py        7 headless UI tests with real pages and a synthetic screen
├── docs/
│   ├── BUILD_AND_TEST_REPORT.md  Build and test report with verified and unverified items
│   └── screenshots/            Images used in this README
└── RELEASE_NOTES.md            Historical release notes for VILLADION 1.0.0
```

### How a run flows

```text
Fishing page / Dashboard / Macro Editor
        │  explicit click on Start or Run
        ▼
MainWindow ──► EngineController ──► MacroEngine.start(macro)
                                         │
                              one worker thread
                                         │
                    ┌────────────────────┴────────────────────┐
                    ▼                                         ▼
            InputBackend (PyAutoGUI)                 ImageDetector (OpenCV)
              keys, hold, click                       capture, match template
                    │                                         │
                    └──────────────► EngineListener ◄─────────┘
                                         │  state, status, action, cycle, finish
                                         ▼
                              Qt signals (queued to UI thread)
                                         │
                      pages, execution log, statistics, log file
```

* **UI thread:** only draws widgets and handles clicks. No waits or image checks run here.
* **Worker thread:** one macro at a time. Every wait goes through one interruptible sleep, so Pause and Stop react within milliseconds even during a held key or an image poll.
* **Configuration:** `ConfigManager` owns the data folder; every page reads and saves through it. Files are written atomically (temp file + replace).
* **Statistics:** `StatsStore` is thread-safe and shares one JSON file. It is updated from the worker at the end of each completed cycle and at the end of a session.

---

## Installation

### Windows installer (recommended for users)

Run **`VILLADION_Setup_x64.exe`** and follow the wizard.

| Item | Value |
| --- | --- |
| Installer file | `VILLADION_Setup_x64.exe` |
| Installed program | `VILLADION.exe` |
| Default installation folder | `{autopf}\VILLADION` (normally `C:\Program Files\VILLADION`) |
| Start Menu folder | `VILLADION` |
| Desktop shortcut | `VILLADION` (selected by default in **Additional icons**; you can clear the checkbox) |
| Publisher | `VILLADION` |
| Uninstaller | Windows **Installed apps** → **VILLADION** → **Uninstall**, or the Start Menu shortcut |
| License agreement | None is shown because no license file is bundled with this release |

The wizard has a Welcome screen, an installation folder page, a progress page and a Finish screen with a **Launch VILLADION** checkbox. The desktop shortcut is optional and selected by default in **Additional icons**. The Start Menu folder is always created.

Settings, macros and backups are kept in `%APPDATA%\VILLADION`. The uninstaller does not remove this user data. The installer and the app are unsigned, so Windows SmartScreen may ask for confirmation on first launch. Choose **More info → Run anyway** only if you trust the file.

### Requirements for running from source

* Python **3.11 or newer** (64-bit recommended; developed and tested on Python 3.12).
* A normal desktop session. PyAutoGUI and pynput need a display and, on Windows, an unlocked interactive desktop.
* Windows 10/11 is the recommended platform. The UI, editor, storage, statistics and tests also run on Linux and macOS, but the focus guard is Windows-only and global hotkeys depend on the desktop session.

### Windows (PowerShell or Command Prompt)

```powershell
cd path\to\villadion
py -3.11 -m venv .venv
.\.venv\Scripts\Activate.ps1
python -m pip install --upgrade pip
pip install -r requirements.txt
python main.py
```

If PowerShell blocks the activation script, run `.\.venv\Scripts\python.exe main.py` directly instead of activating. You can also double-click `run_windows.bat`; it creates the environment, installs the requirements on first use and starts the app.

### Linux

```bash
python3 -m venv .venv
source .venv/bin/activate
python -m pip install --upgrade pip
pip install -r requirements.txt
python main.py
```

pynput may need to compile its Linux input backend. If pip fails while building `evdev`, install your distribution's Python headers and libevdev development package first (for example `sudo apt install python3-dev libevdev-dev build-essential`). A desktop session with the usual OpenGL, X11/xkbcommon and font packages is also required. The focus guard reports itself as unavailable on Linux and macOS; everything else works.

### Why `opencv-python-headless`?

`requirements.txt` uses `opencv-python-headless`. It is the full OpenCV library for reading images and template matching, but without OpenCV's own Qt window plugin, which can conflict with PySide6 on Windows. VILLADION draws all previews with Qt, so the headless package is the safer choice. Do not install `opencv-python` and `opencv-python-headless` at the same time in one environment.

---

## How to use VILLADION

This guide covers the normal user workflow: opening the app, configuring the built-in fishing workflow, creating custom macros, using image recognition, controlling a run and keeping your settings safe. You do not need to edit Python files to use the desktop application.

> **Before you begin:** Open Roblox and Fisch normally, set the game to the resolution and UI scale you intend to use, and check the current in-game controls. VILLADION sends ordinary keyboard and mouse input to the active desktop. It does not understand the game state or guarantee that a workflow will work. Use automation only where it is permitted by the applicable game rules.

### 1. Open VILLADION

**If you installed the Windows version:**

1. Open **VILLADION** from the desktop shortcut or Start Menu.
2. Wait for the Dashboard to load.
3. If Windows displays a security warning, only continue if you trust the installer you obtained.

**If you are running from source:** install the requirements as described in [Installation](#installation), then run `python main.py` from the project folder. On Windows, `run_windows.bat` can create the virtual environment, install the requirements and start the app for you.

The sidebar contains six pages:

- **Dashboard** — current status, quick controls, system usage and execution log.
- **Fishing Macro** — configure and run the built-in cast/wait/reel workflow.
- **Macro Editor** — create and manage your own action sequences.
- **Image Recognition** — import and test screen-image templates.
- **Statistics** — review completed cycles and previous sessions.
- **Settings** — hotkeys, safety limits, appearance, logs and backups.

### 2. Configure the Fishing Macro

1. Select **Fishing Macro** in the sidebar.
2. Enter the **Cast key** and **Reel key** that match your current game controls. Examples of valid key names include `1`, `e`, `space`, `enter`, `shift` and `f1`.
3. Set the timing ranges:
   - **Bite wait** — how long VILLADION waits after casting.
   - **Reel hold** — how long the reel key is held.
   - **Recover delay** — how long it waits before the next cycle.
4. Choose the **Repeat count**:
   - `0` means unlimited cycles, until you stop the macro.
   - `1` means one cycle.
   - Any positive number sets that many cycles.
5. Leave **Randomize delays within each range** enabled if you want VILLADION to choose a time inside each minimum/maximum range. Turn it off if you want consistent timing.
6. Press **Save Settings** to save the configuration. You can also press **Start Macro**; the current form is validated and saved when starting.

The built-in workflow performs the configured cast input, waits for the bite interval, holds the reel input for the configured duration, waits for the recovery interval, and repeats according to the repeat count. The starter keys and timings are examples, not universal Fisch settings.

### 3. Start, pause, resume and stop a run

You can start the built-in fishing workflow from **Dashboard → Start Fishing** or **Fishing Macro → Start Macro**.

1. Make sure the intended game window is ready.
2. Press the Start button in VILLADION.
3. Use the start countdown (3 seconds by default) to switch to the game window.
4. Watch the status on the Dashboard or Fishing Macro page and check the execution log if something unexpected happens.

During a run:

- **Pause** temporarily freezes the workflow. Held keys are released while paused.
- **Resume** continues a paused workflow.
- **Stop** ends the current run normally.
- **Stop Everything** in the sidebar, or the emergency-stop hotkey, immediately stops automation.

Default global hotkeys:

| Key | Action |
| --- | --- |
| `F8` | Emergency stop |
| `F9` | Stop macro |
| `F10` | Pause / Resume |

These hotkeys can work while VILLADION is in the background, provided the operating system allows the global keyboard listener. There is intentionally **no global Start hotkey**. If hotkeys are unavailable, use the buttons inside the app.

**Focus guard on Windows:** With the default safety setting enabled, VILLADION pauses if the foreground window title no longer contains `Roblox`. Return to the game and press Resume. This helps prevent input being sent to another window. The focus guard is Windows-only.

### 4. Create a custom macro

Use **Macro Editor** when you need a sequence other than the built-in fishing workflow.

1. Open **Macro Editor**.
2. Select **New** to create a macro, or select an existing macro from the library.
3. Enter a name and, optionally, a description.
4. Set the repeat count. As with the Fishing Macro page, `0` means unlimited.
5. Select **Add Action** and choose an action type.
6. Configure the action, then add more actions in the order you want them to run.
7. Select an action and use **Up** or **Down** to change its position. Use **Edit** to change it or **Remove** to delete it from the macro.
8. Press **Save Macro** before leaving the editor.
9. Press **Run Macro** to run the saved macro with the normal safety countdown.

Available action types:

- **Keyboard input** — tap a key once or hold it for a configured duration.
- **Mouse click** — click the current cursor position with the selected mouse button.
- **Wait / Delay** — wait for a fixed or randomized duration.
- **Repeat next action** — repeat the single action immediately below it.
- **Image condition** — check whether an imported template appears on screen, then continue, click the detected match, skip the next action or stop according to the condition settings.
- **Stop macro** — end the current run.

Use **Duplicate** to make a copy before experimenting with an existing macro. **Import JSON** and **Export JSON** let you move macro definitions between installations. The built-in examples in the `examples/` folder can also be imported.

### 5. Set up Image Recognition

Image Recognition lets a macro look for a visual element on the screen. It uses OpenCV template matching; it is not general object or text recognition.

1. Open **Image Recognition**.
2. Press **Import Image** and choose a clear crop of the visual element you want to detect. PNG, JPG, JPEG, BMP and WEBP are supported.
3. Select the imported template to preview it.
4. Adjust the **Confidence threshold** and **Detection timeout** if necessary, then press **Save Settings**.
5. Select the template and press **Test Detection**. Switch to the target window during the one-second start delay.
6. Review the result and screenshot preview, if enabled. Use **Cancel** to stop a test.
7. In **Macro Editor**, add an **Image condition** action and select the same template. Configure its threshold, timeout and what should happen when the image is or is not found.

Practical tips:

- Use a small, sharp crop rather than a full-screen image.
- Capture the template at the same game resolution and UI scale you will use during the macro.
- If the template is missed, try a slightly lower confidence threshold or a longer timeout.
- If the wrong element is matched, use a more distinctive crop or raise the threshold.
- Do not remove a template that a saved macro depends on unless you intend to replace or edit that condition.

### 6. Read the Dashboard and Statistics

The **Dashboard** is the live overview:

- **Macro status** shows whether the workflow is stopped, starting, running or paused.
- **Active macro** identifies the current or most recently used macro.
- **Session duration** shows active time and excludes pauses.
- **Cycles** shows completed passes.
- **Last execution status** reports the latest event or error.
- **CPU and RAM** show the app's resource usage while the Dashboard is visible.
- **Execution Log** records actions, status changes and errors. **Clear view** clears only the on-screen log; it does not delete log files. Use **Open log file** to inspect the saved log.

Open **Statistics** to review total cycles, today's cycles, recorded sessions, total active runtime, cycles by macro, the 14-day chart and recent sessions. Statistics are stored locally and persist between launches.

### 7. Configure safety, hotkeys and appearance

Open **Settings** and review these sections before running a macro:

- **Global Hotkeys:** change Emergency stop, Stop macro and Pause / Resume. Click a hotkey field and press an allowed key (F1–F12, Pause or Scroll Lock). The three hotkeys must be different. Press **Save Settings**.
- **Automation & Safety:** adjust the minimum interval between inputs, maximum cycles per minute, start countdown, focus-loss pause and target window title. Keep sensible limits; `0` disables the corresponding cycle-rate limit.
- **Appearance & Startup:** select a dark theme, control page transitions, reopen the last page and choose whether to create backups on launch or exit.
- **Logging:** select the log level and whether file logging and individual action logging are enabled.
- **Configuration Backup:** create a backup, restore a previous backup or open the data, logs and backups folders.

Press **Save Settings** to apply changes. Press **Revert** to reload the last saved settings. Do not restore a backup while a macro is running; stop the macro first.

### 8. Back up or restore your data

VILLADION stores settings, macros, templates, statistics, logs and backups in your user data folder. On a standard Windows installation this is:

`%APPDATA%\\VILLADION`

1. Open **Settings → Configuration Backup**.
2. Press **Create Backup Now** before making major changes.
3. To restore, press **Restore Backup…** and select a VILLADION backup archive.
4. VILLADION validates the archive and creates a pre-restore backup before replacing the saved configuration.

The uninstaller does not remove this user data. Keep a separate copy of important macros and templates if you are moving to another PC.

### 9. If something does not work

- **The macro does nothing:** wait for the countdown, check that the game window is focused, then read the execution log.
- **The macro pauses automatically:** on Windows, the focus guard may have detected that Roblox is no longer the foreground window. Return to the game and press Resume.
- **A hotkey does not respond:** check the Global Hotkeys status in Settings. If global hotkeys are unavailable, use the in-app controls.
- **An image condition fails:** confirm the template is still in the library and matches the current resolution and UI scale.
- **Inputs go to the wrong window:** stop the macro immediately. Check the target-window title and focus-guard setting before trying again.
- **The app cannot capture the screen:** check that it is running in an unlocked desktop session and that screen-capture permissions are available.

For additional technical details, see [Troubleshooting](#troubleshooting), [Safety and reliability](#safety-and-reliability), and [Scope and limitations](#scope-and-limitations).

---

## Macro format

A macro is a small JSON document. The same structure is used in `macros/<id>.json`, in the Macro Editor and in exported files. Exports wrap one or more macros in `{"schema": "villadion-macro-export/v1", "macros": [...]}`; imports accept an export, a single macro object, a `{"macro": {...}}` wrapper or a raw list. Macro files from earlier releases load and import normally, and are saved with the current schema on the next save.

```json
{
  "schema": "villadion-macro/v1",
  "id": "example-cast-reel",
  "name": "Example: Cast & Reel (Unlimited)",
  "description": "Tap cast, wait, hold reel, wait, repeat.",
  "repeat_count": 0,
  "actions": [
    { "type": "key", "params": { "key": "1", "mode": "tap" } },
    { "type": "wait", "params": { "min_seconds": 1.5, "max_seconds": 2.5 } },
    { "type": "key", "params": { "key": "1", "mode": "hold", "duration_min": 0.8, "duration_max": 1.5 } },
    { "type": "wait", "params": { "min_seconds": 0.8, "max_seconds": 1.4 } }
  ],
  "created_at": "2026-01-01T00:00:00+00:00",
  "updated_at": "2026-01-01T00:00:00+00:00"
}
```

* **`repeat_count`** is the number of complete passes: `0` = unlimited, `1` = run once, `2` = run twice, up to `100000`.
* **A cycle is counted when a pass completes.** A Stop action or an image condition that ends the run does not count as a completed cycle. A session is always recorded when the run ends.
* **`name`** is required (1–80 characters). At least one action is required. IDs and timestamps are filled in when missing.
* **Repeat is simple by design:** `repeat` repeats the single action directly below it. That following action must be a keyboard input, mouse click, wait or stop action. To repeat a whole workflow, use `repeat_count`.
* **`skip_next`** in an image condition skips the single action directly below it. It cannot be the last action. `repeat` cannot directly follow `image_condition` as its target; image condition followed by `repeat` is allowed, and skipping skips the repeat block.

### Actions

| Type | Parameters | Behaviour |
| --- | --- | --- |
| `key` | `key` (string), `mode` (`tap` or `hold`), `duration_min`, `duration_max` in seconds (hold only, 0.01–600) | Tap presses and releases. Hold keeps the key down for a random time in the range. Pause freezes the hold time; Stop, emergency stop and errors always release the key. |
| `mouse_click` | `button` (`left`, `right`, `middle`), `clicks` (1–5) | Clicks at the **current cursor position**. No coordinates are stored. Use an image condition with `on_found: click` to click a detected element. |
| `wait` | `min_seconds`, `max_seconds` (0–3600) | Waits a random time in the range, or exactly `min_seconds` when both are equal. Paused time does not count. |
| `repeat` | `count` (1–10000) | Repeats the next action `count` times. |
| `image_condition` | `template`, `threshold` (0.30–0.99), `timeout_seconds` (0–600), `on_found` (`continue` or `click`), `on_not_found` (`stop` or `skip_next`) | Searches the current screen at each poll interval until the template is found or the timeout ends. `click` clicks the centre of the best match, then continues. Missing → `stop` ends the run with status "Stopped: image condition not met."; `skip_next` skips the next action. A timeout of 0 checks once. |
| `stop` | none | Ends the run cleanly with status "Stopped by Stop action." |

Invalid actions are rejected with a clear message in the editor before anything is saved. Two more examples are in [`examples/cast_and_reel.json`](examples/cast_and_reel.json) and [`examples/wait_for_bite_alert.json`](examples/wait_for_bite_alert.json). Import them from the Macro Editor with **Import JSON**.

---

## Image Recognition

OpenCV compares a template image with the **current screen** using normalized correlation (`TM_CCOEFF_NORMED`) on grayscale images. There are no fixed coordinates in settings, macros or the database.

1. Open **Image Recognition** and press **Import Image**.
2. Choose a small, clear crop of the element to find, for example a bite alert or a button. PNG, JPG, JPEG, BMP and WEBP are supported. PNG images without transparency work best; transparent pixels are not masked.
3. Select a template to see its thumbnail and size.
4. Set **Confidence threshold** (default 0.82), **Detection timeout** (default 5 s) and **Test poll interval** (default 250 ms) and press **Save Settings**. These are the defaults for new Image condition actions and for live tests. Each image condition stores its own threshold and timeout, so changing defaults never rewrites saved macros.
5. To test, select a template and press **Test Detection**. The test waits 1 second so you can switch windows, captures the screen, and repeats at the poll interval until it finds the template or the timeout ends. **Cancel** stops it. With **Show screenshot preview** on, the screenshot appears with the match outlined and its confidence shown. The test runs in its own thread and never blocks the window.
6. Use **Image condition** in the Macro Editor to place a template check in a macro. On Windows, if the start countdown is 0, switch to the target window before pressing Test.

Tips:

* Make the template from the **same game resolution and UI scale** you will run the macro at. Template matching is sensitive to scaling and HDR/colour changes.
* Keep templates small (one button, icon or text region), not the whole screen.
* Raise the threshold to reduce false positives; lower it if a match is missed because of animation or glow.
* Template names must be plain file names, not paths. Imported names are sanitized, so `../../evil.png` becomes `evil.png` inside the template folder.
* Removing a template that a macro uses makes that macro stop with a clear error until the template is imported again.
* Template images are cached in memory by name and modification time, so polling does not re-read the file every time.

---

## Dashboard values

* **Macro status:** Stopped, Starting, Running or Paused, also shown as a pill in the page header.
* **Active macro:** the macro name, description and last run note. When stopped, the card shows the last macro and its last status.
* **Session duration:** active time since Start, excluding paused time and time spent stopped.
* **Automation cycles:** completed cycles in the current or last run, with the all-time count from statistics underneath.
* **Last execution status:** the latest engine message, for example "Paused by user.", "Completed." or "Error: …".
* **CPU and RAM:** refreshed every two seconds while the Dashboard is visible. The memory row shows system memory in use and the app's own RAM use in MB. Timers for all pages stop when the page is hidden.

---

## Settings

| Section | Options |
| --- | --- |
| **Global Hotkeys** | Emergency stop, Stop macro, Pause / Resume. Click a hotkey button and press F1–F12, Pause or Scroll Lock. Esc cancels. Only those keys are accepted because a global letter key would fire while typing elsewhere. All three keys must differ. There is no start hotkey. |
| **Automation & Safety** | Minimum input interval (0–5000 ms, default 120), maximum cycles per minute (0–3600, 0 = no limit, default 30), start countdown (0–10 s, default 3), pause on focus loss, target window title (default `Roblox`), detection poll interval (50–5000 ms, default 250). |
| **Appearance & Startup** | UI theme (Deep Navy, Midnight Blue, Graphite Teal), smooth page transitions, reopen the last page, backup on launch, backup on exit. |
| **Logging** | Log level (DEBUG, INFO, WARNING, ERROR), write a log file, log individual actions, maximum log file size (1–50 MB), old log files to keep (1–20). |
| **Configuration Backup** | Create Backup Now, Restore Backup…, Open Data Folder, Open Logs Folder, Open Backups Folder. |

Press **Save Settings** at the top of the Settings page to apply changes. **Revert** reloads the saved values. Hotkeys, theme and logging change immediately after saving.

### Focus guard (Windows only)

When **Pause when the game window loses focus** is on and the target title is not empty, the engine checks the foreground window title right before every key press, mouse click, image-match click and hold. If the title does not contain the target text, the macro pauses with a message such as:

`Paused: the 'Roblox' window is not in focus.`

It does not auto-resume. Return to the game and press Resume or the pause hotkey. The check runs only on Windows. On other systems, or if the title is empty, inputs are not limited to a target window and a warning is written to the log at the start of a run.

The **start countdown** gives you time to switch to the game before the first focus check. Without it, a macro started from the app would pause immediately because the app itself has focus.

---

## Safety and reliability

* **Explicit activation only.** Automation starts only from the Start Fishing button, the Start Macro button, the editor's Run Macro button or the Start button on an already-loaded form. No hotkey or startup option starts a macro. Loading the app or restoring a backup never starts one.
* **Global emergency stop.** The default key is F8, with **F9** to stop cleanly and **F10** to pause or resume. A **Stop Everything** button is always in the sidebar. Hotkeys do nothing when no macro is running; emergency stop logs that fact.
* **Always released keys.** Hold actions release the key in a `finally` block, including after Stop, emergency stop, focus-loss pause, a PyAutoGUI fail-safe or an input error.
* **PyAutoGUI fail-safe is on.** Move the cursor to the top-left corner of the screen during a run to trigger PyAutoGUI's fail-safe. The macro stops with an error status and the key is released.
* **Pause is real.** Delays and holds freeze, image polls wait, and no input is sent while paused. Stop wakes a paused run immediately.
* **Rate limits.** A minimum gap is kept between inputs, and a maximum cycles-per-minute option adds a gap between passes. The defaults are deliberately calm.
* **No account or payment access.** The app never asks for Roblox credentials, reads game memory, injects code, or touches payment systems. It only sends keyboard and mouse events and reads screen pixels for template matching.
* **No hidden execution.** The header pill, page controls, sidebar button state, log and statistics always show what is running. Closing the window while a macro is active asks for confirmation and stops the macro first.
* **Unexpected focus changes.** With the Windows focus guard on, focus loss pauses the macro before the next input. This is a pause, not a silent stop, so you can decide whether to continue.
* **Backup safety.** Restoring validates the archive paths and contents before changing anything, creates a `pre_restore` backup, then replaces settings, macros, templates and statistics. A corrupt `settings.json` or `stats.json` is copied aside instead of being overwritten without a trace.

---

## Logging and error handling

* The **Execution Log** on the Dashboard shows recent events with timestamps and levels: `DEBUG`, `INFO`, `ACTION`, `OK`, `WARN` and `ERROR`. It keeps the newest 500 entries in memory. **Clear view** clears only the in-app view.
* File logs go to `<data folder>/logs/villadion.log` when **Write a log file** is on. They rotate at the configured size and keep the configured number of old files. **Open log file** on the Dashboard opens it, or the logs folder if no file exists yet.
* `Log individual actions` controls the `ACTION` lines (each tap, click, wait, hold and image check). Turn it off for a shorter log. Cycle summaries remain at `DEBUG`.
* Unreadable or hand-edited settings are merged with defaults and clamped to safe ranges. Startup repairs the file and keeps going.
* Invalid macro files in the macros folder are skipped with a log warning and do not stop the app. Import reports the exact validation problem.
* Engine errors such as an unavailable desktop session, missing template, invalid key name or PyAutoGUI fail-safe become `Error: …` in the log and do not crash the UI.
* Unexpected UI exceptions go to the log through a global exception hook and show an error dialog.

---

## Data folder

Default locations:

| Platform | Folder |
| --- | --- |
| Windows | `%APPDATA%\VILLADION` |
| Windows portable | `VILLADIONData` next to `VILLADION.exe`, when an empty file named `portable.flag` sits beside the exe |
| Linux | `$XDG_DATA_HOME/VILLADION` or `~/.local/share/VILLADION` |
| macOS | `~/Library/Application Support/VILLADION` |

Set the environment variable `VILLADION_DATA_DIR` to use another folder. The previous data-folder environment variable is still read as a fallback. The Settings page shows the active path.

```text
<data folder>/
├── settings.json          All settings, validated on load
├── stats.json             Lifetime totals, recent sessions, daily counts
├── macros/<id>.json       One file per macro
├── templates/             Template images
├── backups/               villadion_<kind>_<timestamp>.zip, newest 10 kept
└── logs/villadion.log     Rotating log file
```

Backups contain `settings.json`, `stats.json`, `macros/*.json` and `templates/*`. A backup is made on launch and on exit by default, and on demand from Settings. The newest 10 backups are kept.

**Upgrading from an earlier release:** if the old data folder exists and the new `VILLADION` folder does not, VILLADION copies the old folder into the new one on first start. Settings, macros, templates, statistics, backups and logs are kept. The old folder is left in place unchanged as a fallback. Existing backups remain visible and can still be restored. When the new folder already exists, nothing is copied over it.

---

## Performance

VILLADION targets low-end computers and keeps idle work small:

* **One worker thread** runs a macro; the interface never sleeps, polls screenshots or sends input on the UI thread.
* **No busy loops.** Delays use a condition wait that is woken by Pause, Resume and Stop, not a spin loop.
* **Timers only while visible.** The Dashboard's one-second timer and the Fishing page's 500 ms session timer start when their page is shown and stop when it is hidden. Resource figures update every two seconds.
* **Grayscale template cache.** Templates are decoded once and reused until the file changes. Matching runs on grayscale images.
* **No background work when stopped.** With no macro running, there is no worker thread, screenshot polling or automation input. Global hotkeys use pynput's event listener.
* **Lazy imports.** PyAutoGUI and pynput are imported only when input or hotkey registration is needed, so startup and general navigation stay light.

Exact CPU and RAM figures depend on the system, screen resolution, Qt and the number of templates. The Dashboard shows live values for the running app.

---

## Windows executable and installer

VILLADION uses **PyInstaller** in one-folder mode for the application and **Inno Setup 6** for the installer. The target is 64-bit Windows 10 and Windows 11. Users do not need Python.

Build on Windows 10/11 with 64-bit Python 3.11+ and **Inno Setup 6.3 or newer** (<https://jrsoftware.org/isdl.php>). The final `.exe` files cannot be built on Linux or macOS.

### Build scripts

| Script | What it does |
| --- | --- |
| `build\clean.bat` | Removes `.build`, `dist` and `__pycache__` folders. It stops with an error if a folder is locked. It does not touch source files, `.venv` or user data. |
| `build\build_exe.bat` | Checks Python 3.11+ and `assets` files. Creates `.venv` if needed. Installs `requirements-build.txt`. Cleans old build outputs. Runs PyInstaller with `villadion.spec`. Checks `dist\VILLADION\VILLADION.exe` and `_internal`. Copies `assets` beside the executable. |
| `build\build_installer.bat` | Checks the built application folder and the `assets` files. Finds `ISCC.exe` on `PATH` or in the standard Inno Setup 6 folders. Runs `installer\villadion_installer.iss`. Checks `dist\VILLADION_Setup_x64.exe`. |
| `build_windows.bat` | Runs clean, executable build and installer build in order. Stops on the first error. |
| `build_installer.bat` | Wrapper for `build\build_installer.bat`. |

Every script prints `BUILD SUCCESS` or `BUILD FAILED` and returns a non-zero exit code on failure. Errors are never ignored.

### One-step build

Double-click `build_windows.bat`, or run it from a terminal in the project folder:

```bat
build_windows.bat
```

The outputs are:

```text
dist\
├── VILLADION\
│   ├── VILLADION.exe        Windowed application, no console window
│   ├── _internal\           Python runtime, PySide6, Qt plugins, OpenCV, NumPy, Pillow and other libraries
│   └── assets\              app.ico, villadion_icon_256.png, installer artwork and version metadata
└── VILLADION_Setup_x64.exe  Inno Setup installer
```

### Manual build

```powershell
py -3.11 -m venv .venv
.\.venv\Scripts\Activate.ps1
python -m pip install --upgrade pip
pip install -r requirements-build.txt
python -m PyInstaller --noconfirm --clean --distpath dist --workpath .build\pyinstaller villadion.spec
xcopy assets dist\VILLADION\assets\ /E /I /Y
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" .\installer\villadion_installer.iss
```

### Installer details

The Inno Setup script is [`installer/villadion_installer.iss`](installer/villadion_installer.iss).

| Item | Value |
| --- | --- |
| Installer output | `dist\VILLADION_Setup_x64.exe` |
| Executable in the package | `dist\VILLADION\VILLADION.exe` |
| Application name in Add/Remove Programs | `VILLADION` |
| Version | `3.0.0` |
| Publisher / company | `VILLADION` |
| Stable application ID | `{{8F3C2D71-6A4B-4E9D-BC25-7E1A9D4F6C38}` |
| Default installation directory | `{autopf}\VILLADION` |
| Start Menu folder | `VILLADION` |
| Desktop shortcut | `VILLADION`, optional and selected by default |
| Uninstaller | `unins000.exe` in the install folder, also in the Start Menu and **Installed apps** |
| App icon | `assets\app.ico` (multi-size 16 to 256 px; also used for the installer and shortcuts) |
| Installer artwork | `assets\installer_wizard.bmp` (328 x 628) and `assets\installer_wizard_small.bmp` (110 x 110), drawn at twice the standard size for high-DPI screens |
| Executable version metadata | `assets\version_info.txt` |
| Architecture | 64-bit (`x64compatible`) |
| License agreement | None. No license file is bundled with this release. |

Installer pages and options:

* Welcome screen, installation folder selection, progress page and Finish screen.
* **Launch VILLADION** checkbox on the Finish screen.
* Optional desktop shortcut and always-created Start Menu shortcuts for VILLADION and the uninstaller.
* Add/Remove Programs entry with name, version, publisher, icon and uninstaller.
* File version details on both `VILLADION.exe` and the setup file.

### Upgrades and old data

* The installer uses one stable `AppId` for all VILLADION releases. Inno Setup detects the installed copy and upgrades it in place. There is one Add/Remove Programs entry, not two. The previous install folder and shortcut choices are reused by default (`UsePreviousAppDir`, `UsePreviousGroup`, `UsePreviousTasks`).
* On upgrade, the old bundled `_internal` and `assets` folders in the install folder are removed before the new files are copied. No stale library files stay behind. Program files are not user data.
* User settings, macros, templates, statistics, logs and backups live in `%APPDATA%\VILLADION`, not in `Program Files`. Upgrades and the uninstaller do not remove them. There is no uninstall step that deletes this folder.
* **From the earlier FISCH MACRO release:** that release had no Inno Setup installer, so there is no old `AppId` to replace. On first launch, VILLADION copies `%APPDATA%\FischMacro` (or `FischMacroData` beside a portable exe) into the new VILLADION data folder and leaves the old folder unchanged as a fallback. Existing backups remain visible. Old macro files are imported and saved with the new schema. The old program files are not deleted by this installer; remove them manually if you no longer need them.

To change the icon or installer artwork, edit `ui/widgets.py` (`paint_brand_tile`) and run:

```powershell
python tools\generate_brand_assets.py
```

The script needs PySide6 and Pillow, which are already in `requirements.txt`. It rewrites `assets\app.ico`, `assets\villadion.ico`, `assets\villadion_icon_256.png`, `assets\installer_wizard.bmp` and `assets\installer_wizard_small.bmp`.

### Notes

* The spec uses one-folder mode, `console=False` (no console window) and no UPX. One-folder mode starts faster than one-file mode and keeps OpenCV, Qt plugins and other libraries visible in `_internal`.
* Hidden imports cover the lazily imported PyAutoGUI, pynput, Pillow and psutil modules. PyInstaller's hooks collect the PySide6 platform plugins, Qt image plugins and the OpenCV binaries and data files. `assets` is bundled inside `_internal\assets` and also copied beside `VILLADION.exe` as `assets\`.
* `VILLADION.exe` and the installer are unsigned, so Windows SmartScreen may show a warning the first time. Use "More info → Run anyway" if you trust the build you made.
* The packaged application needs the whole `dist\VILLADION` folder. Do not copy only `VILLADION.exe`.
* For a portable copy, copy the `dist\VILLADION` folder to a writable location and create an empty file named `portable.flag` beside `VILLADION.exe`. Data then goes to `VILLADIONData` inside that folder. Without the flag, data goes to `%APPDATA%\VILLADION`. Never create `portable.flag` in `Program Files`.
* Release notes are in [`RELEASE_NOTES.md`](RELEASE_NOTES.md). The build and test status, including what was not tested on Windows, is in [`docs/BUILD_AND_TEST_REPORT.md`](docs/BUILD_AND_TEST_REPORT.md).

`run_windows.bat` is a separate convenience script for running from source; it is not used by the build.

---

## Tests

The repository includes 44 core tests and 7 UI smoke tests.

```powershell
# Core: settings, macro validation, repository, backups, statistics, OpenCV, engine
python -m unittest tests.test_core -v

# UI: real MainWindow and pages on Qt's offscreen platform
python -m unittest tests.test_ui_smoke -v
```

On a machine without a display (CI or a headless Linux server), Qt needs the offscreen platform plugin and its system libraries (OpenGL, X11/xkbcommon, fontconfig and a font). For example:

```bash
QT_QPA_PLATFORM=offscreen python -m unittest tests.test_ui_smoke -v
```

What the tests cover:

* `test_core.py`: settings clamping and repair; macro and action validation; legacy macro schema import; repository seeding, CRUD, duplicate, export, import and the example files; config backup, restore, pruning, legacy backup visibility and unsafe archives; corrupt file recovery; legacy data-folder migration and data-folder environment overrides; statistics; template import rules and matching with a synthetic screen; engine passes, Repeat, image conditions (found/click, skip, stop), pause freezing, emergency stop releasing a held key, countdown stop, focus-loss auto-pause, input and cycle rate limits, backend errors and the unsupported-focus fallback.
* `test_ui_smoke.py`: navigation and live dashboard values; a real one-cycle run with a recording backend through the Fishing page; pause, resume and emergency stop; statistics tables; execution log clearing; saving settings, switching theme, reverting and manual backup; new/save/duplicate/revert in the Macro Editor; ActionDialog validation; a live image test with a synthetic screenshot, preview and detection defaults save; and a VILLADION branding check that the window title, sidebar name and all page labels and buttons contain no old brand text. Global hotkey registration is replaced with a stub because headless sessions have no global keyboard. No test sends real keyboard or mouse input.

The tests do not need Roblox, Fisch or network access.

---

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| "Desktop input is not available" when a macro starts | Run the app in a normal, unlocked desktop session. On Linux, make sure a display is set (`DISPLAY`). Remote sessions can block simulated input on Windows. |
| Global hotkeys are not active | The message under Global Hotkeys gives the reason. Headless or remote sessions can block the global keyboard listener. Use the in-app buttons; everything else still works. On Windows, avoid running the exe as administrator while Roblox runs at a lower integrity level: hotkeys and input may not cross that boundary. |
| The macro pauses with "the 'Roblox' window is not in focus" | The Windows focus guard found another foreground window. Return to the game and press Resume. Increase the start countdown if you start from the app. To turn the guard off, clear the target title or disable the toggle in Settings. |
| The macro sends keys to the wrong window | The focus guard only works on Windows. On other systems, make sure the target window has focus before the countdown ends. |
| An image condition says a template was not found | Import the template with the exact name used by the macro. Capture it at the same resolution and UI scale. Try a lower threshold, a longer timeout or a tighter crop. |
| Image test says "Screen capture is not available" | PyAutoGUI could not capture the screen. Check the desktop session and screen-recording permissions (macOS requires Screen Recording permission). |
| Nothing happens after Start | Check the execution log. A 3-second countdown is normal. A focus-loss pause, an invalid template or an input error is logged with its reason. |
| Roblox does not react to inputs | Run VILLADION and Roblox at the same privilege level (do not start only one of them as administrator). Try windowed or borderless mode, and make sure the focus guard sees `Roblox` in the foreground window title. |
| Hotkeys do not change | Click the hotkey button and press F1–F12, Pause or Scroll Lock. Esc cancels. All three hotkeys must be different. Press Save Settings. |
| The portable build is missing a module | Rebuild with the provided spec. Do not run `pyinstaller main.py` without the spec, because PyAutoGUI and pynput are imported lazily. |
| Restore fails | The archive must be a backup made by VILLADION or by an earlier release. The error explains whether the zip was unreadable, unsafe or contained invalid settings/macros. Your current data is left in place unless validation succeeds. |

---

## Scope and limitations

* VILLADION is a configurable input macro and template-matching tool. It does not know Fisch's rules, fish types, minigame state or economy. Reliable automation depends on the workflow you configure and on whether automation is allowed.
* The starter macros are editable examples, not guaranteed game bindings. Update the keys and delays for the current game.
* Template matching is not object recognition. It finds similar pixels. Scaling, HDR, motion and transparency can change results. Screen capture covers the primary display; on multi-monitor setups, keep the game on the primary display for image conditions.
* The focus guard checks the foreground window title only, and only on Windows.
* The UI is intentionally dark. Three dark themes are provided.
* No auto-update, cloud sync, Roblox login or multi-account features exist, by design.

## Version

3.0.0 — local-only desktop application by VILLADION. Python 3.11+, PySide6, PyAutoGUI, pynput, OpenCV, JSON, PyInstaller 6, Inno Setup 6.
