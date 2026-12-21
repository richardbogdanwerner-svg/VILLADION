# Configuration reference

## Data folder

Resolution order (in `villadion_core::paths::app_data_dir`):

1. `VILLADION_DATA_DIR` environment variable when set and not blank.
2. `VILLADIONData` next to the executable when `portable.flag` exists there.
3. Operating system user data folder:
   - Windows: `%APPDATA%\VILLADION`
   - Linux: `$XDG_DATA_HOME/VILLADION` or `~/.local/share/VILLADION`
   - macOS: `~/Library/Application Support/VILLADION`

Layout:

```
settings.json      validated settings
stats.json         run records and summary
macros/            <macro id>.json
templates/         template images (.png, .jpg, .jpeg, .bmp)
color_profiles/    <profile name>.json
backups/           backup-<timestamp>.json bundles
logs/              villadion.log and rotated backups
```

Corrupt files: `settings.json`, macro files, profile files and `stats.json` are moved to `<name>.json.corrupt` and defaults or empty data are used. Loading notes are shown in the UI and logged.

## settings.json (schema version 1)

All fields are optional on load. Missing values use defaults; out-of-range values are clamped and reported.

### Top level

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `version` | integer | `1` | Settings schema version. |
| `theme` | string | `"navy"` | One of `navy`, `midnight`, `graphite`. |

### `ui`

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `page_transitions` | bool | `true` | Animate page change. |
| `last_page` | string | `"Dashboard"` | One of the six page names. |
| `dark_theme` | bool | `true` | Dark base visuals. |
| `preview_max_width` | integer | `720` | Preview image width limit. |

### `hotkeys`

Allowed key names: `f1`–`f12`, `pause`, `scroll_lock`. Values are normalised (`<F8>` → `f8`). Two actions cannot share a key.

| Key | Default | Action |
| --- | --- | --- |
| `emergency_stop` | `"f8"` | Stop the macro immediately and release held inputs. |
| `stop_macro` | `"f9"` | Stop the macro cleanly. |
| `pause_resume` | `"f10"` | Toggle pause and resume. |

There is no start hotkey: a macro starts only from the UI.

### `automation`

| Key | Default | Notes |
| --- | --- | --- |
| `min_input_interval_ms` | `120` | Minimum delay between simulated inputs. |
| `max_cycles_per_minute` | `30` | Cycle rate limit. `0` disables. |
| `detection_poll_interval_ms` | `250` | Poll interval for detection waits. |
| `scheduling_precision_ms` | `5` | Worker sleep slice. |

### `safety`

| Key | Default | Notes |
| --- | --- | --- |
| `start_countdown_seconds` | `3` | Delay between Start and first input. |
| `pause_on_focus_loss` | `true` | Pause the running macro when the target window loses focus. |
| `target_window_title` | `"Roblox"` | Window title fragment used by the focus check. |

### `fishing`

| Key | Default | Notes |
| --- | --- | --- |
| `cast_key` | `"1"` | Key sent to cast. |
| `reel_key` | `"1"` | Key held to reel. |
| `cast_delay_min` / `cast_delay_max` | `1.5` / `2.5` | Wait after cast (seconds). |
| `reel_hold_min` / `reel_hold_max` | `0.8` / `1.5` | Reel hold time (seconds). |
| `cycle_delay_min` / `cycle_delay_max` | `0.8` / `1.4` | Wait after reel (seconds). |
| `randomize` | `true` | Use random values within the ranges. |
| `repeat_count` | `0` | `0` = unlimited. |

### `image_detection`

| Key | Default | Notes |
| --- | --- | --- |
| `threshold` | `0.82` | Default template confidence threshold. |
| `timeout_seconds` | `5.0` | Default detection timeout. |
| `show_preview` | `true` | Show capture preview. |
| `test_poll_interval_ms` | `250` | Poll interval for live tests. |
| `frame_max_age_ms` | `500` | Frames older than this are rejected. |
| `color_fps` | `10.0` | Colour detection rate. |

### `logging`

| Key | Default | Notes |
| --- | --- | --- |
| `level` | `"INFO"` | One of `DEBUG`, `INFO`, `WARNING`, `ERROR`. |
| `file_logging` | `true` | Write log file. |
| `max_file_mb` | `2` | Rotate above this size. |
| `backup_count` | `3` | Rotated files to keep. |
| `verbose_actions` | `true` | Log each macro action. |

### `startup`

| Key | Default | Notes |
| --- | --- | --- |
| `backup_on_launch` | `true` | Backup before a run starts. |
| `backup_on_exit` | `true` | Backup when the app exits. |
| `keep_last_page` | `true` | Reopen the last page. |

## Macro format (`villadion-macro/v1`)

A macro file is one JSON object:

```json
{
  "schema": "villadion-macro/v1",
  "id": "example-bite-alert",
  "name": "Example: Wait for Bite Alert (Image)",
  "description": "...",
  "repeat_count": 0,
  "actions": [
    { "type": "key", "params": { "key": "1", "mode": "tap" } },
    { "type": "wait", "params": { "min_seconds": 1.2, "max_seconds": 2.0 } },
    { "type": "image_condition", "params": {
        "template": "bite_alert.png", "threshold": 0.82, "timeout_seconds": 8.0,
        "on_found": "click", "on_not_found": "stop" } }
  ],
  "created_at": "2026-01-01T00:00:00+00:00",
  "updated_at": "2026-01-01T00:00:00+00:00"
}
```

`repeat_count` `0` means unlimited. Default macros seeded into an empty data folder: `VILLADION: Cast & Reel Loop`, `Example: Three Casts`.

Action types (`type` + `params`):

| Type | Params |
| --- | --- |
| `key` | `key`, `mode` (`tap` or `hold`), `duration_min`, `duration_max` (hold only) |
| `wait` | `min_seconds`, `max_seconds` |
| `mouse_click` | `button` (`left`, `right`, `middle`), `clicks` |
| `repeat` | `count` |
| `image_condition` | `template`, `threshold`, `timeout_seconds`, `on_found`, `on_not_found` |
| `stop` | none |
| `detect_color` | `profile` |
| `wait_color_appears` | `profile`, `timeout_seconds`, `on_timeout` |
| `wait_color_disappears` | `profile`, `timeout_seconds`, `on_timeout` |
| `check_detection_status` | fusion check parameters |
| `wait_tracking_id` | `profile`, `tracking_id`, `timeout_seconds`, `on_timeout` |

Legacy action names from VILLADION 1.0 (`key`, `wait`, `mouse_click`, `repeat`, `image_condition`, `stop`) parse unchanged. Every macro is validated on load and save; invalid macros are rejected with an error.

## Colour profile format

Stored in `color_profiles/<name>.json`:

- `name`, `description`
- `intervals`: list of HSV hue intervals (`hue_min`, `hue_max`, optional saturation/value bounds); an interval with `hue_min > hue_max` wraps through red (`wraps()`).
- `min_saturation`, `min_value`, `min_area` (pixels), morphology kernel, tracker settings.

Hue values are degrees 0–360. Default intervals for common colours are provided by `default_intervals_for`. See `crates/color-tracking/src/profile.rs`.

## Fusion settings

`FusionConfig` defaults: `min_confidence` 0.55, template weight 0.5, colour weight 0.5, consistency IoU 0.1 with centre tolerance, `confirm_frames` 2, `loss_frames` 3, `max_frame_age_ms` 250 in the fusion check (settings value 500 for the UI preview). Adjustable from the Image Recognition page.

## Backups

`backups/` holds JSON bundles with settings, macros, profiles and statistics metadata. The last 10 are kept. Restore validates every macro before touching current files and writes a `pre_restore` backup first. Restore sources: Settings page buttons or `ConfigManager::restore_backup`.
