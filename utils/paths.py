"""Filesystem locations used by the application."""

from __future__ import annotations

import os
import shutil
import sys
from pathlib import Path

APP_NAME = "VILLADION"
APP_TITLE = "VILLADION"
APP_VERSION = "1.0.0"
APP_PUBLISHER = "VILLADION"
LEGACY_APP_NAME = "FischMacro"
DATA_DIR_ENV = "VILLADION_DATA_DIR"
LEGACY_DATA_DIR_ENV = "FISCH_MACRO_DATA_DIR"
PORTABLE_FLAG = "portable.flag"
PORTABLE_DIR = "VILLADIONData"
LEGACY_PORTABLE_DIR = "FischMacroData"


def _platform_data_dir(app_name: str) -> Path:
    if os.name == "nt":
        base = os.environ.get("APPDATA") or str(Path.home() / "AppData" / "Roaming")
        return Path(base) / app_name
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Application Support" / app_name
    xdg = os.environ.get("XDG_DATA_HOME", "").strip()
    base = Path(xdg).expanduser() if xdg else Path.home() / ".local" / "share"
    return base / app_name


def _copy_legacy_data(legacy: Path, target: Path) -> bool:
    """Copy a folder from an older release into the new data folder.

    The old folder is kept unchanged. If anything fails, the partial new
    folder is removed and the caller can keep using the old folder.
    """
    if target.exists() or not legacy.is_dir():
        return False
    try:
        shutil.copytree(legacy, target)
        return True
    except OSError:
        if target.exists():
            shutil.rmtree(target, ignore_errors=True)
        return False


def _use_with_migration(primary: Path, legacy: Path) -> Path:
    """Return the new folder and copy old data into it once when safe."""
    if not primary.exists() and legacy.is_dir():
        if _copy_legacy_data(legacy, primary):
            return primary
        return legacy
    return primary


def get_app_data_dir() -> Path:
    """Return the folder for settings, macros, templates, logs and backups.

    Priority:
    1. VILLADION_DATA_DIR (or the legacy FISCH_MACRO_DATA_DIR) environment variable.
    2. A ``portable.flag`` file next to a frozen executable -> ``VILLADIONData``.
    3. The normal per-user application data folder of the operating system.

    Data from an older FischMacro folder is copied into the VILLADION folder
    on first use. The old folder is left in place as a backup.
    """
    override = os.environ.get(DATA_DIR_ENV, "").strip() or os.environ.get(LEGACY_DATA_DIR_ENV, "").strip()
    if override:
        return Path(override).expanduser().resolve()

    if getattr(sys, "frozen", False):
        exe_dir = Path(sys.executable).resolve().parent
        if (exe_dir / PORTABLE_FLAG).exists():
            return _use_with_migration(exe_dir / PORTABLE_DIR, exe_dir / LEGACY_PORTABLE_DIR)

    return _use_with_migration(_platform_data_dir(APP_NAME), _platform_data_dir(LEGACY_APP_NAME))
