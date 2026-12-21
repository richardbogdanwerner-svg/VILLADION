"""Logging configuration for VILLADION."""

from __future__ import annotations

import logging
import sys
from logging.handlers import RotatingFileHandler
from pathlib import Path

LOGGER_NAME = "villadion"
_LOG_FORMAT = "%(asctime)s | %(levelname)-7s | %(name)s | %(message)s"
_DATE_FORMAT = "%Y-%m-%d %H:%M:%S"


def get_logger(name: str = "") -> logging.Logger:
    """Return a logger below the application logger."""
    if not name or name == LOGGER_NAME:
        return logging.getLogger(LOGGER_NAME)
    if name.startswith(LOGGER_NAME + "."):
        return logging.getLogger(name)
    return logging.getLogger(f"{LOGGER_NAME}.{name}")


def log_file_path(log_dir: str | Path) -> Path:
    return Path(log_dir) / "villadion.log"


def configure_logging(log_dir: str | Path, settings: dict, *, force: bool = False) -> logging.Logger:
    """(Re)configure the application logger from the ``logging`` settings block."""
    logger = logging.getLogger(LOGGER_NAME)
    logger.setLevel(logging.DEBUG)
    logger.propagate = False

    for handler in list(logger.handlers):
        if getattr(handler, "_villadion_handler", False):
            logger.removeHandler(handler)
            try:
                handler.close()
            except Exception:
                pass

    log_cfg = settings.get("logging", {}) if isinstance(settings, dict) else {}
    level_name = str(log_cfg.get("level", "INFO")).upper()
    level = getattr(logging, level_name, logging.INFO)
    formatter = logging.Formatter(_LOG_FORMAT, datefmt=_DATE_FORMAT)

    # Console output only at WARNING and above. A windowed Windows build has no
    # console stream, so this handler is skipped there.
    stream = sys.stderr
    if stream is not None:
        try:
            stream.write("")
            console = logging.StreamHandler(stream)
            console.setLevel(logging.WARNING)
            console.setFormatter(formatter)
            console._villadion_handler = True  # type: ignore[attr-defined]
            logger.addHandler(console)
        except Exception:
            pass

    if log_cfg.get("file_logging", True):
        try:
            directory = Path(log_dir)
            directory.mkdir(parents=True, exist_ok=True)
            max_bytes = max(1, int(log_cfg.get("max_file_mb", 2))) * 1024 * 1024
            backup_count = max(1, int(log_cfg.get("backup_count", 3)))
            file_handler = RotatingFileHandler(
                directory / "villadion.log",
                maxBytes=max_bytes,
                backupCount=backup_count,
                encoding="utf-8",
                delay=True,
            )
            file_handler.setLevel(level)
            file_handler.setFormatter(formatter)
            file_handler._villadion_handler = True  # type: ignore[attr-defined]
            logger.addHandler(file_handler)
        except Exception as exc:  # pragma: no cover - depends on filesystem
            if stream is not None:
                try:
                    stream.write(f"VILLADION: could not open the log file: {exc}\n")
                except Exception:
                    pass

    return logger
