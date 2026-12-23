"""Settings, configuration backups and restore."""

from __future__ import annotations

import copy
import json
import logging
import shutil
import tempfile
import zipfile
from datetime import datetime
from pathlib import Path
from typing import Any

from config.defaults import DEFAULT_SETTINGS, default_settings, sanitize_settings
from macro_engine.errors import MacroValidationError
from macro_engine.models import Macro
from macro_engine.repository import MacroRepository
from utils.io import atomic_write_json, read_json
from utils.logging_setup import log_file_path
from utils.paths import get_app_data_dir

log = logging.getLogger("villadion.config")

_TEMPLATE_SUFFIXES = {".png", ".jpg", ".jpeg", ".bmp", ".webp"}
_MAX_BACKUP_BYTES = 200 * 1024 * 1024
_KEEP_BACKUPS = 10
_BACKUP_PREFIX = "villadion_"
_LEGACY_BACKUP_PREFIX = "fisch_macro_"


class ConfigManager:
    """Own the application data folder and all JSON configuration files."""

    def __init__(self, data_dir: str | Path | None = None) -> None:
        self.data_dir = Path(data_dir).expanduser().resolve() if data_dir else get_app_data_dir()
        self.settings_path = self.data_dir / "settings.json"
        self.stats_path = self.data_dir / "stats.json"
        self.macros_dir = self.data_dir / "macros"
        self.templates_dir = self.data_dir / "templates"
        self.backups_dir = self.data_dir / "backups"
        self.logs_dir = self.data_dir / "logs"
        for folder in (self.data_dir, self.macros_dir, self.templates_dir, self.backups_dir, self.logs_dir):
            folder.mkdir(parents=True, exist_ok=True)
        self.settings: dict[str, Any] = self.load_settings()
        self.macros = MacroRepository(self.macros_dir, seed=True)

    # ------------------------------------------------------------------ settings
    def load_settings(self) -> dict[str, Any]:
        if not self.settings_path.exists():
            settings = default_settings()
            self.save_settings(settings)
            return copy.deepcopy(settings)
        try:
            raw = read_json(self.settings_path)
            settings = sanitize_settings(raw)
        except Exception as exc:
            stamp = datetime.now().strftime("%Y%m%d_%H%M%S")
            bad_copy = self.backups_dir / f"corrupt_settings_{stamp}.json"
            try:
                shutil.copy2(self.settings_path, bad_copy)
            except OSError:
                pass
            log.error("settings.json was unreadable (%s). A copy was saved as %s.", exc, bad_copy.name)
            settings = default_settings()
            self.save_settings(settings)
            return copy.deepcopy(settings)
        if settings != raw:
            self.settings = settings
            self.save_settings(settings)
        return copy.deepcopy(settings)

    def save_settings(self, settings: dict[str, Any]) -> dict[str, Any]:
        clean = sanitize_settings(settings)
        atomic_write_json(self.settings_path, clean)
        self.settings = clean
        return copy.deepcopy(clean)

    # ------------------------------------------------------------------ backup
    def _backup_path(self, prefix: str) -> Path:
        safe_prefix = "".join(ch for ch in prefix if ch.isalnum() or ch == "_") or "backup"
        stamp = datetime.now().strftime("%Y%m%d_%H%M%S")
        candidate = self.backups_dir / f"{_BACKUP_PREFIX}{safe_prefix}_{stamp}.zip"
        counter = 2
        while candidate.exists():
            candidate = self.backups_dir / f"{_BACKUP_PREFIX}{safe_prefix}_{stamp}_{counter}.zip"
            counter += 1
        return candidate

    def create_backup(self, prefix: str = "manual") -> Path:
        """Write settings, macros, statistics and templates into one zip file."""
        path = self._backup_path(prefix)
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            for name, source in (("settings.json", self.settings_path), ("stats.json", self.stats_path)):
                if source.exists():
                    archive.write(source, name)
            for macro_file in sorted(self.macros_dir.glob("*.json")):
                if not macro_file.name.startswith("."):
                    archive.write(macro_file, f"macros/{macro_file.name}")
            if self.templates_dir.exists():
                for template in sorted(self.templates_dir.iterdir()):
                    if template.is_file() and template.suffix.lower() in _TEMPLATE_SUFFIXES:
                        archive.write(template, f"templates/{template.name}")
        self._prune_backups()
        log.info("Backup created: %s", path.name)
        return path

    def auto_backup(self, prefix: str = "auto") -> Path | None:
        """Create a backup, but never let a backup problem stop the app."""
        try:
            return self.create_backup(prefix)
        except Exception:
            log.exception("Automatic backup failed")
            return None

    def list_backups(self) -> list[Path]:
        if not self.backups_dir.exists():
            return []
        files = list(self.backups_dir.glob(f"{_BACKUP_PREFIX}*.zip"))
        # Backups copied from a FischMacro data folder stay visible and prunable.
        files += list(self.backups_dir.glob(f"{_LEGACY_BACKUP_PREFIX}*.zip"))
        return sorted(files, key=lambda p: p.stat().st_mtime, reverse=True)

    def _prune_backups(self) -> None:
        for old in self.list_backups()[_KEEP_BACKUPS:]:
            try:
                old.unlink()
            except OSError:
                pass

    def restore_backup(self, zip_path: str | Path) -> dict[str, Any]:
        """Restore a backup made by :meth:`create_backup`.

        The current configuration is backed up first (prefix ``pre_restore``).
        All paths inside the zip are validated before anything is replaced.
        """
        source = Path(zip_path)
        if not source.exists():
            raise FileNotFoundError(f"Backup not found: {source}")

        try:
            archive = zipfile.ZipFile(source, "r")
        except zipfile.BadZipFile:
            raise ValueError("The selected file is not a valid backup archive.") from None

        with archive, tempfile.TemporaryDirectory(dir=self.backups_dir, prefix=".restore_") as tmp_name:
            tmp = Path(tmp_name)
            total_size = 0
            settings_data: dict[str, Any] | None = None
            macro_payloads: list[dict[str, Any]] = []
            template_names: list[str] = []
            has_stats = False

            for info in archive.infolist():
                if info.is_dir():
                    continue
                name = info.filename.replace("\\", "/")
                parts = Path(name).parts
                if name.startswith("/") or ".." in parts or ":" in name:
                    raise ValueError("The backup contains an unsafe path.")
                total_size += info.file_size
                if total_size > _MAX_BACKUP_BYTES:
                    raise ValueError("The backup is too large to restore.")

                if name == "settings.json":
                    raw = json.loads(archive.read(info).decode("utf-8-sig"))
                    if not isinstance(raw, dict):
                        raise ValueError("The backup settings file is not valid.")
                    settings_data = sanitize_settings(raw)
                elif name == "stats.json":
                    raw = json.loads(archive.read(info).decode("utf-8-sig"))
                    if isinstance(raw, dict):
                        (tmp / "stats.json").write_bytes(archive.read(info))
                        has_stats = True
                elif len(parts) == 2 and parts[0] == "macros" and name.endswith(".json"):
                    raw = json.loads(archive.read(info).decode("utf-8-sig"))
                    try:
                        macro_payloads.append(Macro.from_dict(raw).to_dict())
                    except MacroValidationError as exc:
                        raise ValueError(f"A macro in the backup is invalid: {exc}") from None
                elif len(parts) == 2 and parts[0] == "templates" and Path(name).suffix.lower() in _TEMPLATE_SUFFIXES:
                    safe_template = Path(name).name
                    if safe_template and safe_template not in template_names:
                        data = archive.read(info)
                        (tmp / safe_template).write_bytes(data)
                        template_names.append(safe_template)

            if settings_data is None and not macro_payloads:
                raise ValueError("The backup does not contain settings or macros.")

            # Validate before touching current data.
            for payload in macro_payloads:
                Macro.from_dict(payload)

            self.create_backup("pre_restore")

            if settings_data is not None:
                atomic_write_json(self.settings_path, settings_data)
            for existing in list(self.macros_dir.glob("*.json")):
                try:
                    existing.unlink()
                except OSError:
                    pass
            for payload in macro_payloads:
                atomic_write_json(self.macros_dir / f"{payload['id']}.json", payload)
            if template_names:
                for existing in list(self.templates_dir.iterdir()):
                    if existing.is_file() and existing.suffix.lower() in _TEMPLATE_SUFFIXES:
                        try:
                            existing.unlink()
                        except OSError:
                            pass
                for template_name in template_names:
                    shutil.copy2(tmp / template_name, self.templates_dir / template_name)
            if has_stats:
                shutil.copy2(tmp / "stats.json", self.stats_path)

        new_settings = self.load_settings()
        self.settings = copy.deepcopy(new_settings)
        log.info("Configuration restored from %s", source.name)
        return new_settings

    # ------------------------------------------------------------------ helpers
    def log_file(self) -> Path:
        return log_file_path(self.logs_dir)
