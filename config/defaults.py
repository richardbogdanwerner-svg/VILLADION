"""Default settings, validation and starter macros."""

from __future__ import annotations

import copy
import re
import uuid
from datetime import datetime, timezone
from typing import Any

from utils.hotkeys import ALLOWED_HOTKEYS, normalize_hotkey

THEMES = ("navy", "midnight", "graphite")
LOG_LEVELS = ("DEBUG", "INFO", "WARNING", "ERROR")
KEY_NAME_RE = re.compile(r"^[A-Za-z0-9_+\-]{1,24}$")

DEFAULT_SETTINGS: dict[str, Any] = {
    "version": 1,
    "theme": "navy",
    "ui": {
        "page_transitions": True,
        "last_page": "Dashboard",
    },
    "hotkeys": {
        "emergency_stop": "f8",
        "stop_macro": "f9",
        "pause_resume": "f10",
    },
    "automation": {
        "min_input_interval_ms": 120,
        "max_cycles_per_minute": 30,
        "detection_poll_interval_ms": 250,
    },
    "safety": {
        "start_countdown_seconds": 3,
        "pause_on_focus_loss": True,
        "target_window_title": "Roblox",
    },
    "fishing": {
        "cast_key": "1",
        "reel_key": "1",
        "cast_delay_min": 1.5,
        "cast_delay_max": 2.5,
        "reel_hold_min": 0.8,
        "reel_hold_max": 1.5,
        "cycle_delay_min": 0.8,
        "cycle_delay_max": 1.4,
        "randomize": True,
        "repeat_count": 0,
    },
    "image_detection": {
        "threshold": 0.82,
        "timeout_seconds": 5.0,
        "show_preview": True,
        "test_poll_interval_ms": 250,
    },
    "logging": {
        "level": "INFO",
        "file_logging": True,
        "max_file_mb": 2,
        "backup_count": 3,
        "verbose_actions": True,
    },
    "startup": {
        "backup_on_launch": True,
        "backup_on_exit": True,
        "keep_last_page": True,
    },
}

VALID_LAST_PAGES = ("Dashboard", "Fishing Macro", "Macro Editor", "Image Recognition", "Statistics", "Settings")


def default_settings() -> dict[str, Any]:
    """Return a fresh copy of the default settings."""
    return copy.deepcopy(DEFAULT_SETTINGS)


def utc_now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _to_float(value: Any, default: float, low: float, high: float) -> float:
    try:
        if isinstance(value, bool):
            raise TypeError
        number = float(value)
        if number != number:  # NaN
            raise ValueError
    except (TypeError, ValueError):
        number = default
    return round(min(high, max(low, number)), 3)


def _to_int(value: Any, default: int, low: int, high: int) -> int:
    try:
        if isinstance(value, bool):
            raise TypeError
        number = int(value)
    except (TypeError, ValueError):
        number = default
    return min(high, max(low, number))


def _to_bool(value: Any, default: bool) -> bool:
    if isinstance(value, bool):
        return value
    if isinstance(value, (int, float)):
        return bool(value)
    if isinstance(value, str):
        lowered = value.strip().lower()
        if lowered in ("1", "true", "yes", "on"):
            return True
        if lowered in ("0", "false", "no", "off"):
            return False
    return default


def _to_choice(value: Any, default: str, choices: tuple[str, ...]) -> str:
    text = str(value).strip().lower() if value is not None else ""
    return text if text in choices else default


def _clean_key(value: Any, fallback: str) -> str:
    text = str(value).strip() if value is not None else ""
    return text if KEY_NAME_RE.match(text) else fallback


def _key_range(block: dict[str, Any], low_key: str, high_key: str, defaults: dict[str, Any], low: float, high: float) -> tuple[float, float]:
    a = _to_float(block.get(low_key), defaults[low_key], low, high)
    b = _to_float(block.get(high_key), defaults[high_key], low, high)
    return (a, b) if a <= b else (b, a)


def sanitize_settings(raw: Any) -> dict[str, Any]:
    """Merge raw JSON with defaults and coerce every value into a safe range.

    Unknown keys are dropped. This keeps old or hand-edited settings files
    usable and prevents bad values from reaching the automation engine.
    """
    data = raw if isinstance(raw, dict) else {}
    defaults = DEFAULT_SETTINGS
    out = default_settings()

    out["theme"] = _to_choice(data.get("theme"), defaults["theme"], THEMES)

    ui = data.get("ui") if isinstance(data.get("ui"), dict) else {}
    out["ui"]["page_transitions"] = _to_bool(ui.get("page_transitions"), defaults["ui"]["page_transitions"])
    last_page = str(ui.get("last_page", defaults["ui"]["last_page"]))
    out["ui"]["last_page"] = last_page if last_page in VALID_LAST_PAGES else defaults["ui"]["last_page"]

    # Hotkeys: validate, fall back to defaults, and guarantee unique keys.
    raw_hotkeys = data.get("hotkeys") if isinstance(data.get("hotkeys"), dict) else {}
    used: set[str] = set()
    for slot in ("emergency_stop", "stop_macro", "pause_resume"):
        candidate = normalize_hotkey(str(raw_hotkeys.get(slot, "")))
        if candidate not in ALLOWED_HOTKEYS or candidate in used:
            candidate = defaults["hotkeys"][slot]
            if candidate in used:
                candidate = next((k for k in ALLOWED_HOTKEYS if k not in used), candidate)
        used.add(candidate)
        out["hotkeys"][slot] = candidate

    automation = data.get("automation") if isinstance(data.get("automation"), dict) else {}
    out["automation"]["min_input_interval_ms"] = _to_int(
        automation.get("min_input_interval_ms"), defaults["automation"]["min_input_interval_ms"], 0, 5000
    )
    out["automation"]["max_cycles_per_minute"] = _to_int(
        automation.get("max_cycles_per_minute"), defaults["automation"]["max_cycles_per_minute"], 0, 3600
    )
    out["automation"]["detection_poll_interval_ms"] = _to_int(
        automation.get("detection_poll_interval_ms"), defaults["automation"]["detection_poll_interval_ms"], 50, 5000
    )

    safety = data.get("safety") if isinstance(data.get("safety"), dict) else {}
    out["safety"]["start_countdown_seconds"] = _to_int(
        safety.get("start_countdown_seconds"), defaults["safety"]["start_countdown_seconds"], 0, 10
    )
    out["safety"]["pause_on_focus_loss"] = _to_bool(
        safety.get("pause_on_focus_loss"), defaults["safety"]["pause_on_focus_loss"]
    )
    target = safety.get("target_window_title", defaults["safety"]["target_window_title"])
    out["safety"]["target_window_title"] = str(target).strip()[:80] if target is not None else "Roblox"

    fishing = data.get("fishing") if isinstance(data.get("fishing"), dict) else {}
    fd = defaults["fishing"]
    out["fishing"]["cast_key"] = _clean_key(fishing.get("cast_key"), fd["cast_key"])
    out["fishing"]["reel_key"] = _clean_key(fishing.get("reel_key"), fd["reel_key"])
    out["fishing"]["cast_delay_min"], out["fishing"]["cast_delay_max"] = _key_range(
        fishing, "cast_delay_min", "cast_delay_max", fd, 0.0, 600.0
    )
    out["fishing"]["reel_hold_min"], out["fishing"]["reel_hold_max"] = _key_range(
        fishing, "reel_hold_min", "reel_hold_max", fd, 0.01, 600.0
    )
    out["fishing"]["cycle_delay_min"], out["fishing"]["cycle_delay_max"] = _key_range(
        fishing, "cycle_delay_min", "cycle_delay_max", fd, 0.0, 600.0
    )
    out["fishing"]["randomize"] = _to_bool(fishing.get("randomize"), fd["randomize"])
    out["fishing"]["repeat_count"] = _to_int(fishing.get("repeat_count"), fd["repeat_count"], 0, 100000)

    image = data.get("image_detection") if isinstance(data.get("image_detection"), dict) else {}
    out["image_detection"]["threshold"] = _to_float(
        image.get("threshold"), defaults["image_detection"]["threshold"], 0.30, 0.99
    )
    out["image_detection"]["timeout_seconds"] = _to_float(
        image.get("timeout_seconds"), defaults["image_detection"]["timeout_seconds"], 0.0, 120.0
    )
    out["image_detection"]["show_preview"] = _to_bool(
        image.get("show_preview"), defaults["image_detection"]["show_preview"]
    )
    out["image_detection"]["test_poll_interval_ms"] = _to_int(
        image.get("test_poll_interval_ms"), defaults["image_detection"]["test_poll_interval_ms"], 50, 2000
    )

    logging_in = data.get("logging") if isinstance(data.get("logging"), dict) else {}
    level = str(logging_in.get("level", defaults["logging"]["level"])).upper()
    out["logging"]["level"] = level if level in LOG_LEVELS else defaults["logging"]["level"]
    out["logging"]["file_logging"] = _to_bool(
        logging_in.get("file_logging"), defaults["logging"]["file_logging"]
    )
    out["logging"]["max_file_mb"] = _to_int(
        logging_in.get("max_file_mb"), defaults["logging"]["max_file_mb"], 1, 50
    )
    out["logging"]["backup_count"] = _to_int(
        logging_in.get("backup_count"), defaults["logging"]["backup_count"], 1, 20
    )
    out["logging"]["verbose_actions"] = _to_bool(
        logging_in.get("verbose_actions"), defaults["logging"]["verbose_actions"]
    )

    startup = data.get("startup") if isinstance(data.get("startup"), dict) else {}
    for key in ("backup_on_launch", "backup_on_exit", "keep_last_page"):
        out["startup"][key] = _to_bool(startup.get(key), defaults["startup"][key])

    return out


def make_default_macros() -> list[dict[str, Any]]:
    """Return fresh starter macros for a new installation."""
    now = utc_now_iso()

    def macro(name: str, description: str, repeat_count: int, actions: list[dict[str, Any]]) -> dict[str, Any]:
        return {
            "schema": "villadion-macro/v1",
            "id": uuid.uuid4().hex,
            "name": name,
            "description": description,
            "repeat_count": repeat_count,
            "actions": actions,
            "created_at": now,
            "updated_at": now,
        }

    return [
        macro(
            "VILLADION: Cast & Reel Loop",
            "Starter example. Edit the keys and delays on the Fishing Macro page or in the editor.",
            0,
            [
                {"type": "key", "params": {"key": "1", "mode": "tap"}},
                {"type": "wait", "params": {"min_seconds": 1.5, "max_seconds": 2.5}},
                {"type": "key", "params": {"key": "1", "mode": "hold", "duration_min": 0.8, "duration_max": 1.5}},
                {"type": "wait", "params": {"min_seconds": 0.8, "max_seconds": 1.4}},
            ],
        ),
        macro(
            "Example: Three Casts",
            "A short finite macro. Runs three cycles and stops by itself.",
            3,
            [
                {"type": "key", "params": {"key": "1", "mode": "tap"}},
                {"type": "wait", "params": {"min_seconds": 0.8, "max_seconds": 1.2}},
            ],
        ),
    ]
